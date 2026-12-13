use super::TaskHandle;

#[derive(Clone, Copy, PartialEq)]
pub enum TaskType {
    KernelTask,
    UserTask,
}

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