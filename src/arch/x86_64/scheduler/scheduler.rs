use core::time::Duration;

use x86_64::VirtAddr;

use super::Task;
use super::TaskMap;
use super::TaskList;
use super::super::GlobalData;
use super::super::smp::CpuState;
use crate::arch::x86_64::X86_PAGER;
use crate::arch::x86_64::gdt::RING_0_CODE_SELECTOR;
use crate::arch::x86_64::gdt::RING_0_DATA_SELECTOR;
use crate::arch::x86_64::interrupts::DisableGuard;
use crate::arch::x86_64::scheduler::TaskHandle;
use crate::arch::x86_64::smp::per_cpu_data;
use crate::arch::x86_64::tsc::TscReading;
use crate::arch::x86_64::util::registers::set_cr3;
use crate::arch::x86_64::pager::Pager;
use crate::arch::x86_64::pager::X86AddressSpace;
use crate::arch::x86_64::rdtsc;
use crate::errors::ErrCode;
use crate::page_based::SortedList;
use crate::pager::{PageCreationFlags, Pager as _};
use crate::pager::VirtualAddress;
use crate::scheduler::Scheduler as SchedulerInterface;
use crate::scheduler::Task as TaskInterface;
use crate::scheduler::TaskMap as _;
use crate::scheduler::TaskState;

const USERSPACE_STACK_TOP: VirtualAddress = VirtualAddress(0x0000_7FFF_FFFF_F000);

// TODO: implement a yield_task() function that can be called from ring0
// It would probably be another ContextSwitchSource (KernelYield) and 
// would probably share a lot from SyscallYield

#[unsafe(no_mangle)]
pub extern "C" fn scheduler_get_next_task() {
    let cpu_state = CpuState::get_local_cpu_state();
    let scheduler = &mut cpu_state.scheduler;

    scheduler.context_switch();
}

#[used]
static SCHEDULER_GET_NEXT_TASK_REF: unsafe extern "C" fn() = scheduler_get_next_task;

pub struct Scheduler {
    tasks: TaskList<&'static Pager>,
    blocked_tasks: SortedList<&'static Pager, TscReading, TaskHandle>,
    pager: &'static Pager,
}

#[allow(dead_code)]
impl Scheduler {
    // REVISIT: pass in the taskmap?  Or continue to get it from GlobalData?
    pub fn new() -> Result<Self, ErrCode> {
        let pager = X86_PAGER.get().unwrap();
        let scheduler = Scheduler {
            tasks: TaskList::new(pager),
            blocked_tasks: SortedList::new(pager)?,
            pager: pager,
        };
        // Create a task for what is running right now (i.e., the kernel).  We don't need to initialize 
        // the registers here, as the first time we yield, we'll save off the current state of the kernel.
        // This also means the rsp will be pointing to the stack we allocated per CPU when configuring SMP.
        // That means this task will be the only one that *isn't* making use of the Task::kernel_stack array.
        let mut task_map = GlobalData::get().task_map.lock().unwrap();
        let task = task_map.allocate().unwrap();
        task.cr3 = X86_PAGER.get().unwrap().get_kernel_cr3();
        task.cs = RING_0_CODE_SELECTOR;
        task.ss = RING_0_DATA_SELECTOR;
        task.rflags = 0x202;
        task.state = TaskState::Ready;

        let cpu_state = CpuState::get_local_cpu_state();
        cpu_state.current_tid = task.get_handle();
        println!("Set current task ID to {} for CPU {}", cpu_state.current_tid, cpu_state.get_cpu_id());

        Ok(scheduler)
    }
}

impl SchedulerInterface for Scheduler {
    type Ticks = TscReading;
    type Task = Task;
    type TaskHandle = TaskHandle;
    type TaskMap = TaskMap<&'static Pager>;
    type TaskList = TaskList<&'static Pager>;
    type AddressSpace = X86AddressSpace;
    type BlockedTaskList = SortedList<&'static Pager, TscReading, Self::TaskHandle>;

    fn new_kernel_task(&mut self, func: fn()) -> Result<Self::TaskHandle, ErrCode> {
        // TODO... need a better way to handle this:
        let _disable_interrupts = DisableGuard::new();
        // NOTE: holds a global lock... as long as this is held.
        // scheduler::switch_to_task also tries to get this lock, which will then be blocked
        let mut task_map: crate::sync::cpu_mutex::CpuMutexGuard<'_, TaskMap<&'static Pager>> = GlobalData::get().task_map.lock().unwrap();
        let task: &mut Task = task_map.allocate().unwrap();
        drop(task_map);
        task.initialize_kernel_task(func);
        // pager.create_address_space(task);  // sets cr3
        self.tasks.enqueue(task.get_handle()).unwrap();
        Ok(task.get_handle())
    }

    fn new_user_task(
        &mut self,
        entry: VirtualAddress,
        address_space: Self::AddressSpace,
    ) -> Result<Self::TaskHandle, ErrCode> {
        let _disable_interrupts = DisableGuard::new();
        let mut task_map: crate::sync::cpu_mutex::CpuMutexGuard<'_, TaskMap<&'static Pager>> = GlobalData::get().task_map.lock().unwrap();
        let task: &mut Task = task_map.allocate().unwrap();
        drop(task_map);
        // create an initial stack for this task
        let stack_base = USERSPACE_STACK_TOP - self.pager.get_page_size();
        self.pager.allocate_virtual(&address_space, PageCreationFlags::UserspaceData, 1, stack_base)?;
        task.initialize_user_task(address_space, entry, USERSPACE_STACK_TOP);
        self.tasks.enqueue(task.get_handle()).unwrap();
        Ok(task.get_handle())
    }
    
    fn get_task_map(&self) -> &crate::sync::cpu_mutex::CpuMutex< Self::TaskMap > {
        &GlobalData::get().task_map
    } 
    
    fn get_active_tasks(&mut self) -> &mut Self::TaskList {
        &mut self.tasks
    }

    fn get_blocked_tasks(&mut self) -> &mut Self::BlockedTaskList {
        &mut self.blocked_tasks
    }

    // REVISIT: if the scheduler trait contained a method to create a time n the future (using the same units at get_now())
    // Then the sleep_task and wake_task functions could be made portable and included in the trait.
    // Would also require a set_state() function on the Task trait (and would then start to actually require the task map 
    // to be visible in the scheduler trait, or require a get_task(handle) function in the scheduler trait)
    fn sleep_task(&mut self, task_handle: TaskHandle, dur: Duration) {
        let current = rdtsc!();
        let rdtsc_value = current + TscReading::from_duration(dur);

        let global_data = GlobalData::get();
        let task_map = global_data.task_map.lock().unwrap();
        let task = task_map.get_mut(task_handle).unwrap();
        drop(task_map);
        task.state = TaskState::Blocked;

        println!("putting {} to sleep for {}ms", task_handle, dur.as_millis());
        self.blocked_tasks
            .insert(rdtsc_value, task_handle)
            .expect("failed to insert blocked task");
    }

    fn wake_task(&mut self, task_handle: TaskHandle) {
        let global_data = GlobalData::get();
        let task_map = global_data.task_map.lock().unwrap();
        let task = task_map.get_mut(task_handle).unwrap();
        drop(task_map);
        task.state = TaskState::Ready;

        println!("waking {} at {} tsc ticks", task_handle, rdtsc!().as_u64());
    }

    fn get_now() -> TscReading {
        rdtsc!()
    }
    
    fn switch_to_task(&mut self, task_handle: Self::TaskHandle) {
        let cpu_state = CpuState::get_local_cpu_state();
        let cpu_id = cpu_state.get_cpu_id();

        // Add the former current task back to the end if still able to run
            let global_data = GlobalData::get();
        let task_map = global_data.task_map.lock().unwrap();
        let task = task_map.get(cpu_state.current_tid).unwrap();
        drop(task_map);
        if task.state == TaskState::Ready {
            self.tasks.enqueue(cpu_state.current_tid).unwrap();
        }

        // Locks the same global mutex...
        let task_map = GlobalData::get().task_map.lock().unwrap();
        let task = task_map.get(task_handle).unwrap();
        drop(task_map); // drop the lock as soon as possible

        // update the kernel stack
        let tss = per_cpu_data::get_tss(cpu_id);
        tss.privilege_stack_table[0] = VirtAddr::new(task.kernel_stack_pointer.0);
        cpu_state.current_kernel_stack_pointer = task.kernel_stack_pointer.0;
        //cpu_state.current_user_stack_pointer will be set on the first task switch or exception

        // update the address space (via cr3)
        set_cr3(task.cr3);

        // TODO: we've already saved off all the registers via the timer interrupt (or yield_task)
        // but if a task switch is actually happening, then other state should be saved here
        // - floating point state (FPU/SSE/AVX)
        // - anything else?

        // also, at this point, we should probably:
        // - restore the new task's thread-local storage (gs/fs base)

        cpu_state.current_tid = task_handle;
    }
}
