use x86_64::PrivilegeLevel;

use crate::types::CpuId;
use crate::pager::{PageCreationFlags, VirtualAddress};
use crate::pager::Pager as _;
use crate::arch::x86_64::gdt::ExceptionStackIndex;
use crate::arch::x86_64::gdt::GDT_SIZE;
use crate::arch::x86_64::X86_PAGER;

/// Per-CPU Data
///
/// Each CPU (the BSP and each AP) has a well known region of memory allocated to it which 
/// contains it's stack, as well as a region of state unique to it (data which the CPU can 
/// use to determine which CPU number it is, and where it's scheduler structures are).
///
/// Each CPU core is provided 1MB of space.
///
/// The extents of this region can be calculated based on the CpuID of the executing core.
/// Because the core doesn't know it's CpuID when it initially boots, the gs register is 
/// pre-configured (via the trampoline) to point to the CpuState structure for that 
/// specific core (and the CpuState includes the CpuID).
///
/// The region of memory looks like (higher addresses on top):
///
///  PerCpuData
/// |-----------|   <----- Stack Base, expanding down
/// |           |                   |
/// | Cpu Stack |                   |
/// |           |                   V
/// |           |
/// |-----------|   <----- Top of stack
///
///    Unmapped     <----- Allows for page fault on stack overflow
///
/// |-----------|
/// |  CpuState |
/// |-----------|

// This becomes awkward to visualize... rather than a top, and subtracting from it... probably we want a base and add to it...
// from 0xFFFFFFF000000000 to the top of the virtual address range there is 64GB of space, which is enough room for 32k CPU state regions
pub const ALLOCATION_BASE: VirtualAddress = VirtualAddress(0xFFFFFFF000000000);

// 2MB per-cpu data
// 1MB stack and then 1mb of per-cpu state?
// 1MB stack and intentionally unmapped page and then per-cpu state?
pub const ALLOCATION_SIZE: usize = 1*1024*1024;
pub const PER_CPU_STATE_ALLOCATION: usize = 4096;
pub const GDT_TSS_ALLOCATION: usize = 4096;
pub const STACK_SIZE: usize = ALLOCATION_SIZE - 20 * 4096;

const EXCEPTION_STACK_SIZE: usize = 16384; 

pub fn get_base(id: CpuId) -> VirtualAddress {
    ALLOCATION_BASE + (id as usize * ALLOCATION_SIZE)
}

// stack starts at the top of the per-cpu allocation, and 
// expands down
pub fn get_stack_base(id: CpuId) -> VirtualAddress {
    get_base(id) + ALLOCATION_SIZE
}

pub fn get_privilege_stack_base(id: CpuId, privilege_level: u8) -> VirtualAddress {
    get_exception_stack_base(id, ExceptionStackIndex::ExceptionStackIndexCount) + (privilege_level as usize * EXCEPTION_STACK_SIZE)
}

pub fn get_exception_stack_base(id: CpuId, which: ExceptionStackIndex) -> VirtualAddress {
    get_base(id) + PER_CPU_STATE_ALLOCATION + GDT_TSS_ALLOCATION + (which as usize * EXCEPTION_STACK_SIZE)
}

pub fn get_exception_stack_top(id: CpuId, which: ExceptionStackIndex) -> VirtualAddress {
    get_exception_stack_base(id, which) + EXCEPTION_STACK_SIZE
}

pub fn get_tss_base(id: CpuId) -> VirtualAddress {
    get_gdt_base(id) + GDT_SIZE
}

pub fn get_tss(id: CpuId) -> &'static mut x86_64::structures::tss::TaskStateSegment {
    let tss_base = get_tss_base(id);
    unsafe { &mut *(tss_base.0 as *mut x86_64::structures::tss::TaskStateSegment) }
}

pub fn get_gdt_base(id: CpuId) -> VirtualAddress {
    get_base(id) + PER_CPU_STATE_ALLOCATION
}

pub fn get_stack_top(id: CpuId) -> VirtualAddress {
    get_stack_base(id) - STACK_SIZE
}

// between the stack and the CpuState struct, there's an section 
// of unmapped pages (which will therefore result in a page fault if 
// the kernel stack overflows)

// cpu state is at the bottom of the per-cpu allocation
pub fn get_cpu_state_base(id: CpuId) -> VirtualAddress {
    get_base(id)
}

// TODO: a version of this is duplicated in the bootloader for the BSP (create_kernel_cpu_state)
// Would be nice to share it somehow
pub fn create_all(id: CpuId) {
    let pager = X86_PAGER.get().unwrap();

    let page_size = pager.get_page_size();
    let num_pages = ALLOCATION_SIZE / page_size;
    let per_cpu_base = get_base(id);
    pager.allocate_virtual(&pager.kernel_address_space(), PageCreationFlags::KernelData, num_pages, per_cpu_base).unwrap();

    let non_stack_pages = 2;
    let stack_pages = num_pages - non_stack_pages;
    let stack_base = per_cpu_base + non_stack_pages * page_size;

    // zero out the CpuState and GDT, and write sentinel values to all the stacks
    unsafe { core::ptr::write_bytes(per_cpu_base.0 as *mut u8, 0x0, non_stack_pages*page_size); }
    unsafe { core::ptr::write_bytes(stack_base.0 as *mut u8, 0xa5, stack_pages*page_size); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_bsp_pointers() {
        let bsp : CpuId = 0;
        assert_eq!(get_stack_base(bsp), VirtualAddress(0xFFFFFFF000100000));
        assert_eq!(get_exception_stack_base(bsp, ExceptionStackIndex::DoubleFaultStackIndex), VirtualAddress(0xFFFFFFF000002000));
        assert_eq!(get_exception_stack_base(bsp, ExceptionStackIndex::NmiStackIndex), VirtualAddress(0xFFFFFFF000006000));
        assert_eq!(get_exception_stack_base(bsp, ExceptionStackIndex::DebugStackIndex), VirtualAddress(0xFFFFFFF00000a000));
        assert_eq!(get_exception_stack_base(bsp, ExceptionStackIndex::MceStackIndex), VirtualAddress(0xFFFFFFF00000e000));
        assert_eq!(get_privilege_stack_base(bsp, 0), VirtualAddress(0xFFFFFFF000012000));
        assert_eq!(get_tss_base(bsp), VirtualAddress(0xFFFFFFF000001040));
        assert_eq!(get_gdt_base(bsp), VirtualAddress(0xFFFFFFF000001000));
        assert_eq!(get_cpu_state_base(bsp), VirtualAddress(0xFFFFFFF000000000));
    }

    #[test]
    fn test_get_cpu_n_pointers() {
        let cpu : CpuId = 3;
        assert_eq!(get_stack_base(cpu), VirtualAddress(0xFFFFFFF000400000));
        assert_eq!(get_exception_stack_base(cpu, ExceptionStackIndex::DoubleFaultStackIndex), VirtualAddress(0xFFFFFFF000302000));
        assert_eq!(get_exception_stack_base(cpu, ExceptionStackIndex::NmiStackIndex), VirtualAddress(0xFFFFFFF000306000));
        assert_eq!(get_exception_stack_base(cpu, ExceptionStackIndex::DebugStackIndex), VirtualAddress(0xFFFFFFF00030a000));
        assert_eq!(get_exception_stack_base(cpu, ExceptionStackIndex::MceStackIndex), VirtualAddress(0xFFFFFFF00030e000));
        assert_eq!(get_privilege_stack_base(cpu, 0), VirtualAddress(0xFFFFFFF000312000));
        assert_eq!(get_tss_base(cpu), VirtualAddress(0xFFFFFFF000301040));
        assert_eq!(get_gdt_base(cpu), VirtualAddress(0xFFFFFFF000301000));
        assert_eq!(get_cpu_state_base(cpu), VirtualAddress(0xFFFFFFF000300000));
    }
}