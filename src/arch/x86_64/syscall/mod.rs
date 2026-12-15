mod syscall;

pub use syscall::init;
pub use syscall::syscall_test_task;
pub use syscall::perform_syscall_test;
pub use syscall::create_syscall_test_task;