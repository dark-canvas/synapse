use crate::arch::x86_64::pager::{InvalidatePageRequest, Pager};
use crate::pager::{PageCreationFlags, VirtualAddress};
use crate::pager::Pager as _;

use crate::sync::cpu_mutex::CpuMutex;
use super::scheduler::TaskMap;
use super::X86_PAGER;

const KERNEL_GLOBAL_DATA_BASE: VirtualAddress = VirtualAddress(0xFFFFFF9000000000);

pub struct GlobalData {
    pub task_map: CpuMutex<TaskMap<&'static Pager>>,
    pub invalidate_page_request: InvalidatePageRequest,
}

impl GlobalData {
    pub fn init() {
        let pager = X86_PAGER.get().unwrap();
        let num_pages = core::mem::size_of::<GlobalData>() + 4095 / 4096;
        pager.allocate_virtual(&pager.kernel_address_space(), PageCreationFlags::KernelData, num_pages, KERNEL_GLOBAL_DATA_BASE).unwrap();
        unsafe { core::ptr::write_bytes(KERNEL_GLOBAL_DATA_BASE.0 as *mut u8, 0x0, num_pages * 4096); }
    }

    pub fn get() -> &'static mut GlobalData {
        unsafe { &mut *(KERNEL_GLOBAL_DATA_BASE.0 as *mut GlobalData) }
    }
}