use super::TaskHandle;

#[repr(u8)]
#[derive(Clone, Copy, PartialEq)]
pub enum TaskType {
    KernelTask,
    UserTask,
}

#[repr(u8)]
#[derive(Clone, Copy, PartialEq)]
pub enum TaskState {
    Ready,
    Running,
    Blocked,
    Terminated,
}

pub trait Task {
    type TaskHandle : TaskHandle;

    fn get_handle(&self) -> Self::TaskHandle;
}