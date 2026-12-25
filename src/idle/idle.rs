use crate::arch::get_cpu_id;

pub fn idle_task() {
    println!("Idle task for cpu {}", get_cpu_id().unwrap());
    loop {
        // What to do in the idle task?
        core::hint::spin_loop();
    }
}