use core::time::Duration;

/// The scheduler is the manager of all the tasks (also called processes, threads) on the system.
/// It manages both running (of which there is only ever one per CPU) and waiting tasks.  Waiting 
/// tasks can be in a "ready to run" state, or a blocked state (waiting on a resource to become 
/// available).
/// 
/// A separate Scheduler instance will run on each available CPU, which will allow for parallel 
/// execution of code.  Each scheduler will also regularly be asked (typically via a separate timer) 
/// for decisions on how long the current task should run, and which task should run next, which allows 
/// for pre-emptive multitasking (effectively simulating parallel execution within a single CPU)
/// 
/// A task structure contains all the data necessary to run a piece of code on the target platform.
/// The task will differ per platform and could contain stacks or other large pieces of data, and so 
/// the TaskHandle exists as a short-form method of referencing the task, and is provided to the 
/// various scheduling algorithms in order to prevent requiring Task pointers to be passed around 
/// (potentially through different memory address spaces).
/// 
/// The TaskMap exists to convert a TaskHandle into a concrete Task structure.  The TaskMap is global 
/// to all CPUs (all Tasks in the system will exist in a single TaskMap) and therefore access to it must 
/// be synchronized 
/// 
/// In order to support latency requirements (such as from drivers for hardware with strict timing 
/// requirement) Task execution will be prioritized.  Each task is set to a specific priority, and 
/// the scheduler consults the various priorities when making it's decision on which Task to run next, 
/// and for how long.  The scheduling algorithm itself is defined within the trait and inherited by 
/// each implementation, ensuring that the scheduler on each platform behaves similarly.  The per-platform 
/// scheduler only needs to be concerned with the per-platform logistics of starting and stopping a 
/// task on the current CPU.
use crate::errors::ErrCode;
use crate::pager::AddressSpace;
use crate::pager::VirtualAddress;
use crate::sync::cpu_mutex::CpuMutex;
use crate::traits::Peekable;
use crate::traits::Queue;
use super::Task;
use super::TaskHandle;
use super::TaskMap;
use super::TaskList;

// REVISIT: does this interface need to know about the TaskMap at all?
pub trait Scheduler {
    type Task: Task;
    type TaskHandle: TaskHandle;
    type TaskMap: TaskMap;
    // TODO: move these to generic list traits?
    type TaskList: TaskList<TaskHandle = Self::TaskHandle>;
    type BlockedTaskList: 
        Queue<Type = (Self::Ticks, Self::TaskHandle)> + 
        Peekable<Type = (Self::Ticks, Self::TaskHandle)>;
    type AddressSpace: AddressSpace;
    type Ticks: PartialOrd;

    // REVISIT: do we really want to expose this?  Do we want to impose that it must be wrapped in a 
    // CpuMutex?
    fn get_task_map(&self) -> &CpuMutex< Self::TaskMap >;

    fn new_kernel_task(&mut self, func: fn()) -> Result<Self::TaskHandle, ErrCode>;

    fn new_user_task(
        &mut self,
        entry: VirtualAddress,
        address_space: Self::AddressSpace,
    ) -> Result<Self::TaskHandle, ErrCode>;

    fn get_active_tasks(&mut self) -> &mut Self::TaskList;

    fn get_blocked_tasks(&mut self) -> &mut Self::BlockedTaskList;

    // TODO: can these really be made portable?  Or do they restrict the platform 
    // implementations too much?
    fn sleep_task(&mut self, task: Self::TaskHandle, dur: Duration);

    fn wake_task(&mut self, task: Self::TaskHandle);

    fn switch_to_task(&mut self, task: Self::TaskHandle);

    fn get_now() -> Self::Ticks;

    fn context_switch(&mut self) {
        // unblock tasks that have waited their timeouts
        let now = Self::get_now();
        while let Some((ticks, blocked_task_handle)) = self.get_blocked_tasks().peek() {
            if ticks > now {
                break;
            }
            // TODO: need to ensure nothing has modified the list between the 
            // peek and this dequeue... 
            // If adding to the block list is only ever done in the kernel as a result of 
            // a syscall or this timer interrupt then I believe synchronization is good (as long 
            // as the kernel can't be preempted) but if there are future ways, this may 
            // not be guaranteed.
            let dequeued_handle = self.get_blocked_tasks().dequeue().unwrap();
            assert_eq!(dequeued_handle.1, blocked_task_handle);
            drop(dequeued_handle);
            self.wake_task(blocked_task_handle);

            self.get_active_tasks().enqueue(blocked_task_handle);
        }

        let active_tasks = self.get_active_tasks();
        if let Some(task_handle) = active_tasks.dequeue() {
            self.switch_to_task(task_handle);
        }
    }
}
