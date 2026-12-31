//! The x86-64 specific implementation code.
//! 
//! Everything here is intentionally private by default.  The portable layer should 
//! not be able to call into this layer, except for a few, very specific, exported 
//! APIs
mod cpu;
mod gdt;
mod global_data;
mod interrupts;
mod pager;
mod pit;
mod scheduler;
mod smp;
mod syscall;
mod tsc;
#[macro_use]
mod util;
mod x2apic;

use crate::arch::x86_64::cpu::CpuFeature;
pub(crate) use crate::arch::x86_64::tsc::rdtsc;
use crate::arch::x86_64::x2apic::timer::timer_init;
use crate::idle::idle_task;
use crate::pager::PageCreationFlags;
use crate::pager::Pager as _;
use crate::pager::VirtualAddress;
use crate::scheduler::Scheduler as SchedulerInterface;

use satus_struct::config::Config;
use self::pager::{Pager, KERNEL_ADDRESS_SPACE, X86AddressSpace};
use self::scheduler::Scheduler;
use self::smp::{CpuState, State};
use spin::Once;
use crate::types::CpuId;
use self::scheduler::TaskMap;
use global_data::GlobalData;
use crate::sync::cpu_mutex::CpuMutex;

// Re-export only a few very specific things to the portable layer
pub use smp::get_cpu_id;

static X86_PAGER: Once<Pager> = Once::new();

// TODO: find a way to share this with the APs... create the CpuState for the BSP here 
// and then call a init_core() method which passes in the CpuState.
// BSP-only functions (eg. smp::init()) can be called only if CpuId == 0.
pub fn init(config: &Config) {
    println!("Initializing x86_64 architecture-specific components...");

    init_core(0, config);
}

pub fn init_core(cpu_id: CpuId, config: &Config) {

    //let config = Config::from_page(state.config);
    let is_bsp = cpu_id == 0;

    gdt::init(cpu_id); // setups up the TSS, so needs to be initialized before scheduler and interrupts
    interrupts::init_idt();   // sets up all the execption handlers, so should be done early

    println!("CPU {}", cpu_id);
    for (feature, name) in 
        [ (CpuFeature::NoExecute, "NX"), (CpuFeature::SMAP, "SMAP"), (CpuFeature::SMEP, "SMEP") ] {
        if cpu::supports(feature) {
            println!("  Enabling {}", name);
            cpu::enable(feature);
        }
    }
    cpu::enable_write_protect();

    // pager needs to be one of the first things created as nearly anything which requires any 
    // of the following will require it:
    // - virtual <-> physical address translation
    // - memory allocations (only per-page is supported in the kernel)
    if is_bsp {
        println!("Creating pager...");
        X86_PAGER.call_once(|| { Pager::new(&config) });
        
        // TODO: rename to GlobalState to align with CpuState?
        println!("Creating global data");
        GlobalData::init();
        GlobalData::get().task_map = CpuMutex::new(
            TaskMap::new(X86_PAGER.get().unwrap()).unwrap()
        );
    }
    // TODO: enable SMAP and SMEP
    // Enable Cr0: WP (bit 16) - prevent kernel from accidentally overwriting read-only kernel pages
    // Set NX in IA32_EFER bit 11 (bit 0 is system call extensions; already enabled)

    interrupts::enable();


    if is_bsp {
        // the per-cpu-state is created here (for all CPUs), it needs to have a unique scheduler
        // SMP requires pager to be initialized first
        // SMP also requires the timer interrupt setup (for delays) -- TODO: switch to someting else for delays!!!
        // the x2apic needs cpu-state created first in order to save off the lapic struct
        smp::init(&config); // TODO: pass in scheduler and taskmap? (need to set in per-state data)
    }
    syscall::init(); // depends on cpu id (for now; debug)
    x2apic::init();
    tsc::init(); // depends on cpu-state


    let cpu_state = CpuState::get_local_cpu_state();

    // must be initialized after smp::init() as it uses cpu_mutex (to access the task map)
    cpu_state.scheduler = Scheduler::new(/*&GlobalData::get().task_map*/)
        .expect("failed to create scheduler");
    // todo: scheduler::init() instead

    timer_init();

    // start a new task for each of the tests?
    // allocate a couple pages for the stack
    // create a task struction
    // add it to the scheduler

    cpu_state.state = State::Initialized;

    cpu_state.scheduler.new_kernel_task(idle_task).unwrap();

    if is_bsp {
        cpu_state.wait_for_others();
        println!("All APs fully initialized");
        
        let cpu_config = cpu_state.get_bootloader_config().get_cpu_config();
        X86_PAGER.get().unwrap().free_virtual(
            &X86_PAGER.get().unwrap().kernel_address_space(),
            PageCreationFlags::KernelCode,
            1, VirtualAddress(cpu_config.trampoline_address)).unwrap();

        X86_PAGER.get().unwrap().secure_kernel_memory()
            .expect("Unable to secure kernel memory permissions");

        syscall::create_syscall_test_task();

        pager::run_time_tests(X86_PAGER.get().unwrap());
    } else {
        loop {
            println!("Hello from CPU {}", cpu_id);
            core::hint::spin_loop();
        }
    }
}
