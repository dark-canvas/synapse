use crate::arch::x86_64::syscall::handler::syscall_handler;
use super::constants::{STAR, LSTAR, SFMASK, IA32_EFER};

pub fn init() {

    let mut efer = x86_64::registers::model_specific::Msr::new(IA32_EFER);
    unsafe {
        let mut value = efer.read();
        value |= 1;
        efer.write(value);
    }

    let mut syscall_entry_msr = x86_64::registers::model_specific::Msr::new(LSTAR);
    let syscall_entry : u64 = syscall_handler as usize as u64;
    unsafe {
        syscall_entry_msr.write(syscall_entry);
    }

    let mut syscall_flag_mask_msr = x86_64::registers::model_specific::Msr::new(SFMASK);
    unsafe {
        syscall_flag_mask_msr.write(0x200); // clear IF on syscall entry
    }

    // sysret  base (bits 63:48) = 0x18
    //   therefore:
    //     - user CS = 0x18 + 16 = 0x28
    //     - user SS = 0x18 +  8 = 0x20
    // syscall base (bits 47:32) = 0x8
    //   therefore:
    //     - kernel CS = 0x8
    //     - kernel SS = 0x8 + 8 = 0x10
    let sysret_base = 0x18;
    let syscall_base = 0x8;
    let mut syscall_selectors_msg = x86_64::registers::model_specific::Msr::new(STAR);
    let selector_bases : u64 = 
        (syscall_base << 32) +
        (sysret_base << 48);

    unsafe {
        syscall_selectors_msg.write(selector_bases);
    }
}
