use core::default::Default;
use crate::Address;
use crate::pager::PageCreationFlags;
use crate::pager::Pager;
use crate::pager::VirtualAddress;

// TODO: return Result
// TODO: ensure sizeof<T> is < PAGE_SIZE
#[allow(dead_code)]
pub fn new<P: Pager, T: Default>(pager: &P) -> &'static mut T {
    let phys_address = pager.allocate_physical().unwrap();
    let result : &'static mut T = unsafe { &mut *(pager.get_virtual_address(&pager.kernel_address_space(), PageCreationFlags::KernelData, phys_address).unwrap().0 as *mut T) };

    *result = T::default();
    result
}

#[allow(dead_code)]
pub fn new_at<P: Pager, T: Default>(pager: &P, addr: VirtualAddress) -> &'static mut T {
    let virt_address = pager.allocate_virtual(&pager.kernel_address_space(), PageCreationFlags::KernelData, 1, addr).unwrap();
    let result : &'static mut T = unsafe { &mut *(virt_address.0 as *mut T) };

    *result = T::default();
    result
}

#[allow(dead_code)]
#[allow(dead_code)]
pub fn delete<P: Pager, T: Default>(pager: &P, page: &T) {
    let page_ptr = page as *const T as Address;
    let _ = pager.free_virtual(&pager.kernel_address_space(), PageCreationFlags::KernelData, 1, VirtualAddress(page_ptr));
}