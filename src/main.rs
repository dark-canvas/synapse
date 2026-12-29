#![no_std]
#![cfg_attr(not(test), no_main)]
#![feature(abi_x86_interrupt)]
#![feature(core_intrinsics)]
//#![feature(return_address)]
#![feature(generic_const_exprs)]
#![allow(incomplete_features)]
#![allow(internal_features)]
#![allow(unused_features)]

#[cfg(test)]
extern crate std;

#[macro_use]
mod logger;

mod arch;
mod idle;
mod errors;
mod page_based;
mod page_based_list;
mod pager;
mod scheduler;
mod smp;
mod stack;
mod sync;
mod traits;
mod types;

pub use types::{Address, CpuId};

use core::arch::asm;
use core::panic::PanicInfo;

extern crate satus_struct;
use satus_struct::config::Config;
use satus_struct::module_list::ModuleList;

const KERNEL_START: u64 = 0xFFFFFF8000000000;

#[cfg(not(test))]
#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    // TODO: this should possibly use a printf macro that doesn't require the cpu_mutex
    // If the cpu_mutex panics, it'll call into this function, which calls printf, which tries 
    // to lock the same mutex that just panic'd, and will create an infinite, recursive loop, 
    // until it consumes all the stack and crashes
    println!("Panic: {}", info);
    loop {}
}

#[cfg(not(test))]
#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {

    let config_addr: Address;
    unsafe {
        asm!(
            "mov {var}, rax",
            var = out(reg) config_addr,
        );
    }

    logger::init();
    println!("Starting Synapse...");

    let config = Config::from_page(config_addr);

    if config.get_version() != Config::get_supported_version() {
        panic!("Found config version {}, expected version {}",
            config.get_version(), Config::get_supported_version())
    }

    let module_list = ModuleList::from_page(config.get_module_list_address());

    println!("Module list:");
    let num_modules = module_list.get_num_modules();
    for i in 0..num_modules {
        let module = module_list.get_module_info(i).unwrap();
        let start = module.get_start_address();
        let size = module.get_size() as Address;

        println!("module {} -> 0x{:016x} - 0x{:016x} ({} bytes)", i, start, start+size, size);
    }

    //let kernel_info = module_list.get_module_info(0).expect("No kernel module found");
    //let kernel_start = kernel_info.get_start_address();
    //let kernel_size = kernel_info.get_size();

    let framebuffer = config.get_framebuffer_address() as *mut u8;
    for i in 0..(config.get_framebuffer_size() as usize) {
        unsafe {
            *framebuffer.add(i) = 0xFF;
        }
    }

    arch::init(&config);

    let framebuffer = config.get_framebuffer_address() as *mut u8;
    for i in 0..(config.get_framebuffer_size() as usize) {
        unsafe {
            *framebuffer.add(i) = 0x80;
        }
    }

    loop {}
}
