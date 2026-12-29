use core::arch::asm;

use x86_64::structures::paging::PageTableFlags;

use crate::{
    arch::x86_64::{
        X86_PAGER, 
        pager::{
            PageType, 
            physical_mirror
        }, 
        smp::{
            self, 
            CpuState
        }
    }, 
    pager::{
        Pager as _, 
        VirtualAddress
    }, 
    scheduler::Scheduler as _
};

pub fn perform_syscall_test() {
    unsafe {
        asm!(
            "jmp *{target}",
            target = in(reg) 0x400000usize,
            options(att_syntax, noreturn)
        )
    }
}

// this will get copied to 0x400000 which is called from perform_syscall_test() 
// above
pub extern "C" fn syscall_test_task() {
    unsafe {
        asm!(
            "1:",
            // invoke syscall w/ id == 0 (exit, but doesn't currently exit)
            "mov $0, %eax",
            "movq $5150, %rdi",
            "syscall",
            // invoke syscall w/ id == 1 (yield)
            "mov $1, %eax",
            "syscall",
            // invoke syscall w/ id == 2 (sleep for nanos)
            "mov $2, %eax",
            "movq $1000000000, %rdi",
            "syscall",
            "jmp 1b",

            options(att_syntax)
        )
    }
}

pub fn create_syscall_test_task() {

    // The rest of this we only want to do once...
    let cpu_id = smp::get_cpu_id().unwrap();
    if cpu_id != 0 {
        println!("Skipping syscall copy on cpu {}", cpu_id);
        return;
    }

    println!("Copying syscall test task to 0x400000");

    // copy the syscall task into a userspace accessible memory region
    // TODO: allocate a new address space for this task!
    let syscall_task_addr = syscall_test_task as usize;
    let target_address = 4*1024*1024;

    let pager = X86_PAGER.get().unwrap();
    
    let address_space = pager.create_address_space().unwrap();
    let page = pager.allocate_4kb_page().unwrap();
    let target_address_mirror = physical_mirror(page.0);

    pager.map_physical_to_virtual(
        &address_space,
        page,
        VirtualAddress(target_address), 
        PageType::Page4KB, 
        PageTableFlags::WRITABLE | PageTableFlags::USER_ACCESSIBLE).unwrap();
    
    // clear the page for debug purposes
    unsafe { core::ptr::write_bytes(target_address_mirror as *mut u8, 0x0, 4096); }

    // TODO: need to find exactly how long this is... using 4096 bytes overwrites the zero'ing above
    let syscall_task_size = 1024;

    let syscall_task_slice = unsafe { core::slice::from_raw_parts(syscall_task_addr as *const u8, syscall_task_size) };
    let target_slice = unsafe { core::slice::from_raw_parts_mut(target_address_mirror as *mut u8, syscall_task_size) };
    target_slice.copy_from_slice(syscall_task_slice);

    let cpu_state = CpuState::get_local_cpu_state();
    cpu_state.scheduler.new_user_task(
        VirtualAddress(0x400000),
        address_space,
    ).unwrap();
}