use x86_64::VirtAddr;

use super::Task;
use super::TaskMap;
use super::TaskList;
use super::TASK_MAP_BASE_ADDRESS;
use super::super::GlobalData;
use super::super::smp::CpuState;
use crate::arch::x86_64::X86_PAGER;
use crate::arch::x86_64::gdt::RING_0_CODE_SELECTOR;
use crate::arch::x86_64::gdt::RING_0_DATA_SELECTOR;
use crate::arch::x86_64::gdt::RING_3_CODE_SELECTOR;
use crate::arch::x86_64::gdt::RING_3_DATA_SELECTOR;
use crate::arch::x86_64::scheduler::TaskHandle;
use crate::arch::x86_64::scheduler::interrupt::scheduler_restore_task;
use crate::arch::x86_64::smp::per_cpu_data;
use crate::arch::x86_64::util::registers::set_cr3;
use crate::errors::ErrCode;
use crate::pager::Pager;
use crate::pager::PAGER;
use crate::scheduler::Scheduler as SchedulerInterface;
use crate::scheduler::Task as TaskInterface;
use crate::scheduler::TaskMap as _;

//use volatile;::Volatile; // need to add the create

use core::arch::global_asm;

unsafe extern "C" {
    /// Voluntarily called by a task to yield control to the scheduler, which will select the next task to run.
    pub fn yield_task_asm();
}

// Inline assembly function directly into the binary
// It's important to note the convention that's used when calling this method:
//   The call instruction: It decrements the Stack Pointer (RSP) by 8 bytes, 
//   copies the address of the next sequential instruction (the return address) into that new memory location, 
//   and then jumps to the target function.
global_asm!(
    ".global yield_task_asm",
    ".text",
    "yield_task_asm:",

    // called from syscall_yeild with stack as:
    // 8(rsp) - userland rip
    //  (rsp) - userland rflags

    // Before saving off the context of the current task, we should check whether there's even another 
    // task that's waiting to be resumed.  To do that, we need to call into rust code, which is done via an 
    // extern "C" function, which requires the caller to save registers to ensure they aren't clobbered
    // (%rax, %rcx, %rdx, %rsi, %rdi, %r8, %r9, %r10, %r11, %rflags need to be saved).
    // Typically you would save them to the stack, but it makes more sense to just save them into the 
    // Task structure (if there is a waiting task, they need to be there anyway).

    "    push %rdi",
    //"    pushfq",

    // calculate the current task pointer by querying the current taskID from the cpu state, 
    // multiply by the size of a Task, and add the task map base address to it.
    "    xorq %rdi, %rdi",
    "    movl %gs:{CURRENT_TASK_OFFSET}, %edi",
    "    push %rdi",                 // save off the current task ID for comparison later
    "    subl $1, %edi",             // subtract 1 to get the task index
    "    imulq ${TASK_SIZE}, %rdi, %rdi",
    "    push %rax",
    "    movq ${TASK_MAP_BASE}, %rax",
    "    addq %rax, %rdi",           // add the base of the task map
    "    pop %rax",

    // save all the x86-64 ABI clobbered/scratch registers first (note rdi and rflags are pushed on the stack)
    "    movq %rax,  0(%rdi)",
    "    movq %rcx, 16(%rdi)",
    "    movq %rdx, 24(%rdi)",
    "    movq %rsi, 32(%rdi)",
    "    movq %r8,  64(%rdi)",
    "    movq %r9,  72(%rdi)",
    "    movq %r10, 80(%rdi)",
    "    movq %r11, 88(%rdi)",
    // original (task's) rdi is already on the stack, but we also need to save the current rdi, as it 
    // points to the current Task structure which (depending on the output of scheduler_get_next_task) 
    // we either need to keep saving state to, or restore the scratch registers from...
    "    push %rdi",

    // TODO/REVISIT: Is there a way to harmonize this stack with the stack 
    // that's in the interrupt handler in order to re-use mode code?
    // stack at this point is:
    // rsp + 32: current task's ring3 rip 
    // rsp + 24: current task's ring3 flags
    // THERE"S SOMETHING HERE... what is it? 0xffffff8000009364
    // rsp + 16: current task's rdi register
    // rsp +  8: current task ID (from gs)
    // rsp +  0: current task pointer

    // check if there's another task waiting to run.  If there is, the current task ID will be set.
    // If it's the same as it was before, then restore the previous registers and return to the 
    // same task, otherwise keep saving the context of the current task in preparation to switch 
    // to the next one
    // TODO: use the same scheduler call done in the interrupt handler...
    "    call scheduler_get_next_task", // call into rust to get the next task to run
    "    movl %gs:{CURRENT_TASK_OFFSET}, %edi", // current task id, possibly changed by the previous call
    "    cmpl %edi, 8(%rsp)",
    "    pop %rdi",                     // restore the previous Task struct
    "    jne 1f",

    // no task switch!!! Restore the registers we just saved, and return back to the task...
    "    addq $8, %rsp", // we don't need the previous task ID
    //"    popf",          // NOTE: possibly causes an interrupt
    "    movq  0(%rdi), %rax",
    "    movq 16(%rdi), %rcx",
    "    movq 24(%rdi), %rdx",
    "    movq 32(%rdi), %rsi",
    "    movq 64(%rdi), %r8",
    "    movq 72(%rdi), %r9",
    "    movq 80(%rdi), %r10",
    "    movq 88(%rdi), %r11",
    "    popq %rdi",
    //"    ret",  // returning back to a task which yielded may not be useful if its blocked
    "    sysretq",

    // if we reached this label, then there *is* a task to switch to, so keep saving the current task's state
    // note that the previous task ID is still at rsp; we don't need it anymore, so skip past it
    "1:",
    "    addq $8, %rsp",

    // handle rdi
    "    pop %rax",
    "    movq %rax, 40(%rdi)", // RDI

    // ring3 flags from the sysctl
    "    popq %rax",
    "    movq %rax, 136(%rdi)", // RFLAGS

    // ring3 rip from the sysctl
    "    popq %rax",
    "    movq %rax, 128(%rdi)",

    // save off cs and ss (these should be the ring3 ones, since the rip we're saving is ring3)
    "    movw ${RING3_CS}, {CS_OFFSET}(%rdi)",
    "    movw ${RING3_SS}, {SS_OFFSET}(%rdi)",

    // save rsp into the previous task struct, but remember to add 8 to skip over the push of 
    // rdi we did to start this assembly.  By doing this, we save the stack position such that a pop will
    // return to the return address of this yield_task call)
    // TODO: Nope, save the stack without the return address, and save rip separately
    // there save 16(%rsp) not 8(%rsp)
    //"    leaq 16(%rsp), %rax",  // RSP 
    //"    movq %rax, 56(%rdi)",  // RSP 
    // copy the ring3 rsp from the task state
    "    movq %gs:{user_rsp_offset}, %rax",
    "    movq %rax, 56(%rdi)", // RSP

    "    movq %rbx, 8(%rdi)",
    "    movq %rbp, 48(%rdi)",

    "    movq %r12, 96(%rdi)",
    "    movq %r13, 104(%rdi)",
    "    movq %r14, 112(%rdi)",
    "    movq %r15, 120(%rdi)",
    
    // TODO: is this correct?
    //"    movq 8(%rsp), %rax",   // RIP is on the stack at the return address, which is at RBP (after the push above)
    //"    movq %rax, 128(%rdi)", // RIP (need to get return address from stack)
    

    // This code (resolving a task_id to a Task*) is exactly the same as above.
    // Might be good to have a function (or maybe it can be emitted by a macro)
    "    xorq %rdi, %rdi",
    "    movl %gs:{CURRENT_TASK_OFFSET}, %edi",
    "    subl $1, %edi",
    "    imulq ${TASK_SIZE}, %rdi, %rdi",
    "    movq ${TASK_MAP_BASE}, %rax",
    "    addq %rax, %rdi", // add the base of the task map

    "    jmp {scheduler_restore_task}",
    //"    movq ${scheduler_restore_task}, %rax",
    //"    jmp *%rax",
    //"   push ${scheduler_restore_task}",
    //"   ret",
 
    /* 
    // REVISIT: if we want this yield to be atomic, cli first, and 
    // then build an iretq frame regardless of whether we're returning to 
    // ring 0 or ring 3.
    "    movq 136(%rdi), %rax", // RFLAGS
    "    push %rax", 
    "    popfq",

    //"    movq 0(%rdi), %rax",
    "    movq 8(%rdi), %rbx",
    "    movq 16(%rdi), %rcx",
    "    movq 24(%rdi), %rdx",
    "    movq 32(%rdi), %rsi",
    "    movq 48(%rdi), %rbp",
    "    movq 56(%rdi), %rsp",
    "    movq 64(%rdi), %r8",
    "    movq 72(%rdi), %r9",
    "    movq 80(%rdi), %r10",
    "    movq 88(%rdi), %r11",
    "    movq 96(%rdi), %r12",
    "    movq 104(%rdi), %r13",
    "    movq 112(%rdi), %r14",
    "    movq 120(%rdi), %r15",
    //"    movq  40(%rdi), %rdi",

    // check saved cs (is this always done?)
    // we don't save cs here...
    "   movw {CS_OFFSET}(%rdi), %ax",
    "   cmpw ${RING0_CS}, %ax",
    "   jne 2f", // if not ring 0, then we need to

    // ring 0, so we can just return...
    "   movq 128(%rdi), %rax", // RIP
    "   push %rax",
    "    movq 0(%rdi), %rax",
    "    movq  40(%rdi), %rdi",
    "   ret",

    "2:",
    // ring 3, we must create an iretq frame
    /* The stack constructed upon this call from ring 3::
     * rsp + 32: return stack selector (padded to 8 bytes),  } one if interrupt is 
     * rsp + 24: return rsp                                  } spawned from user space
     * rsp + 16: return rflags
     * rsp +  8: return code segment
     * rsp +  0: return instruction pointer
     */
    "xorq %rax, %rax",
    "movw {SS_OFFSET}(%rdi), %ax",
    "push %rax", // push ss
    "movq 56(%rdi), %rax", // push rsp
    "push %rax",
    "movq 136(%rdi), %rax", // push rflags
    "push %rax",
    "movw {CS_OFFSET}(%rdi), %ax", // push cs
    "push %rax",
    "movq 128(%rdi), %rax", // push rip
    "push %rax",
    "    movq 0(%rdi), %rax",
    "    movq  40(%rdi), %rdi",
    "    swapgs",
    "    iretq",
    */
    scheduler_restore_task = sym scheduler_restore_task,
    user_rsp_offset = const core::mem::offset_of!(CpuState, current_user_stack_pointer),
    TASK_SIZE = const core::mem::size_of::<Task>(),
    TASK_MAP_BASE = const TASK_MAP_BASE_ADDRESS.0,
    CURRENT_TASK_OFFSET = const core::mem::offset_of!(CpuState, current_tid),
    CS_OFFSET = const core::mem::offset_of!(Task, cs),
    SS_OFFSET = const core::mem::offset_of!(Task, ss),
    //RING0_CS = const RING_0_CODE_SELECTOR,
    RING3_CS = const RING_3_CODE_SELECTOR,
    RING3_SS = const RING_3_DATA_SELECTOR,
    options(att_syntax)
);

// Safe wrapper around the assembly function
#[inline(always)]
pub fn yield_task() {
    unsafe { yield_task_asm() }
}

#[unsafe(no_mangle)]
pub extern "C" fn scheduler_get_next_task() {
    let cpu_state = CpuState::get_local_cpu_state();
    let scheduler = &mut cpu_state.scheduler;

    scheduler.context_switch();
}

#[used]
static SCHEDULER_GET_NEXT_TASK_REF: unsafe extern "C" fn() = scheduler_get_next_task;

pub struct Scheduler {
    tasks: TaskList,
    //pager: &Pager,
}

// why?
impl Default for Scheduler {
    fn default() -> Self {
        Self {
            tasks: TaskList::new(crate::pager::get_pager()),
        }
    }
}

#[allow(dead_code)]
impl Scheduler {
    // REVISIT: pass in the taskmap?  Or continue to get it from GlobalData?
    pub fn new() -> Self {
        let scheduler = Scheduler {
            tasks: TaskList::new(*PAGER.borrow()),
        };
        // Create a task for what is running right now (i.e., the kernel).  We don't need to initialize 
        // the registers here, as the first time we yield, we'll save off the current state of the kernel.
        let mut task_map = GlobalData::get().task_map.lock().unwrap();
        let task = task_map.allocate().unwrap();
        // TODO: need to initialize cr3, kernel_stack_pointer, rflags, cs and ss here!!!
        task.cr3 = X86_PAGER.get().unwrap().get_kernel_cr3();
        task.cs = RING_0_CODE_SELECTOR;
        task.ss = RING_0_DATA_SELECTOR;
        task.rflags = 0x202;
        // do we need to set kernel_stack_pointer for a kernel task?
        let cpu_state = CpuState::get_local_cpu_state();
        cpu_state.current_tid = task.get_handle();
        println!("Set current task ID to {} for CPU {}", cpu_state.current_tid, cpu_state.get_cpu_id());

        scheduler
    }

    pub fn new_task<F>(&mut self, f: F) -> Result<(), ErrCode>
    where
        F: FnOnce() + Send + 'static,
    {
        let mut task_map: crate::sync::cpu_mutex::CpuMutexGuard<'_, TaskMap<&(dyn Pager + 'static)>> = GlobalData::get().task_map.lock().unwrap();
        let task: &mut Task = task_map.allocate().unwrap();
        task.initialize(f);
        // pager.create_address_space(task);  // sets cr3
        self.tasks.enqueue(task.get_handle()).unwrap();
        Ok(())
    }
}

impl SchedulerInterface for Scheduler {
    type Task = Task;
    type TaskHandle = TaskHandle;
    type TaskMap = TaskMap<&'static dyn Pager>;
    type TaskList = TaskList;

    fn add_task(&mut self, task: &Self::Task) -> Result<(), ErrCode> {
        self.tasks.enqueue(task.get_handle()).unwrap();
        Ok(())
    }
    
    fn get_task_map(&self) -> &crate::sync::cpu_mutex::CpuMutex< Self::TaskMap > {
        &GlobalData::get().task_map
    } 
    
    fn get_active_tasks(&mut self) -> &mut Self::TaskList {
        &mut self.tasks
    }
    
    fn switch_to_task(&mut self, task_handle: Self::TaskHandle) {
        let cpu_state = CpuState::get_local_cpu_state();
        let cpu_id = cpu_state.get_cpu_id();

        // Add the former current task back to the end (TODO: if still able to run)
        self.tasks.enqueue(cpu_state.current_tid).unwrap();

        let task_map = GlobalData::get().task_map.lock().unwrap();
        let task = task_map.get(task_handle).unwrap();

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
