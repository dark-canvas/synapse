use thiserror::Error;
use crate::Address;
use crate::errors::ErrCode;
use crate::pager::{PhysicalAddress, VirtualAddress};

#[cfg(test)]
use mockall::*;

#[allow(dead_code)]
#[derive(Error, Debug, PartialEq)]
pub enum PagerError {
    #[error("physical address not found")]
    PhysicalAddressNotFound(PhysicalAddress),
    #[error("virtual address not found")]
    VirtualAddressNotFound(VirtualAddress),
    #[error("unmapped virtual address")]
    UnmappedVirtualAddress(VirtualAddress),
    #[error("virtual address already mapped")]
    VirtualAddressAlreadyMapped(VirtualAddress),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PageCreationFlags {
    /// Supervisor-only, read-only, executable page.
    KernelCode,
    /// Supervisor-only, writable, non-executable page.
    KernelData,
    /// User-accessible, read-only, executable page.
    UserspaceCode,
    /// User-accessible, writable, non-executable page.
    UserspaceData,
}

use super::AddressSpace;

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TestAddressSpace;

#[cfg(test)]
impl AddressSpace for TestAddressSpace {}

// Defines a generic cross-platform pager implementation usable by pager-backed primitives.
// Implementations translate PageCreationFlags into architecture-specific mapping permissions.
#[allow(dead_code)]
#[cfg_attr(test, automock(type AddressSpace = TestAddressSpace;))]
pub trait Pager: Sync {
    type AddressSpace: AddressSpace + Copy;

    fn get_page_size(&self) -> usize;

    fn kernel_address_space(&self) -> Self::AddressSpace;

    fn get_page_mask(&self) -> Address {
        (self.get_page_size() - 1) as Address
    }

    /// Implementations will likely want to override this, as the result is a static number
    fn get_page_size_log2(&self) -> usize {
        let page_size = self.get_page_size();
        let mut log2 = 0;
        let mut size = page_size;
        while size > 1 {
            size >>= 1;
            log2 += 1;
        }
        log2
    }

    fn create_address_space(&self) -> Result<Self::AddressSpace, ErrCode>;

    fn allocate_physical(&self) -> Result<PhysicalAddress, ErrCode>;
    // Or just use the UEFI crate?
    //fn allocate_physical_if<F>(&self, page_cond: F) -> Result<PhysicalAddress, ErrCode>
    //  where F: Fn(PhysicalAddress) -> bool;
    fn free_physical(&self, addr: PhysicalAddress) -> Result<(), ErrCode>;

    fn allocate_virtual(&self, addr_space: &Self::AddressSpace, page_creation_flags: PageCreationFlags, num: usize, to_addr: VirtualAddress) -> Result<VirtualAddress, ErrCode>;
    fn free_virtual(&self, addr_space: &Self::AddressSpace, page_creation_flags: PageCreationFlags, num: usize, base_addr: VirtualAddress) -> Result<(), ErrCode>;

    fn map_physical_to_virtual(&self, addr_space: &Self::AddressSpace, page_creation_flags: PageCreationFlags, phys: PhysicalAddress, virt: VirtualAddress) -> Result<(), ErrCode>;

    fn get_virtual_address(&self, addr_space: &Self::AddressSpace, page_creation_flags: PageCreationFlags, addr: PhysicalAddress) -> Result<VirtualAddress, ErrCode>;
    fn get_physical_address(&self, addr_space: &Self::AddressSpace, page_creation_flags: PageCreationFlags, addr: VirtualAddress) -> Result<PhysicalAddress, ErrCode>;

    fn ensure_mapped(&self, addr_space: &Self::AddressSpace, page_creation_flags: PageCreationFlags, virtual_addr: VirtualAddress) -> Result<bool, ErrCode> {
        match self.allocate_virtual(addr_space, page_creation_flags, 1, virtual_addr) {
            Ok(_) => Ok(true),
            Err(ErrCode::Pager(PagerError::VirtualAddressAlreadyMapped(_))) => Ok(false),
            Err(e) => Err(e),
        }
    }

    // NOTE: this function does not handle multiple mapping ranges
    fn ensure_mapped_range(&self, addr_space: &Self::AddressSpace, page_creation_flags: PageCreationFlags, virtual_addr: VirtualAddress, length: usize) -> Result<Option<(VirtualAddress, VirtualAddress)>, ErrCode> {
        if length == 0 {
            return Ok(None);
        }

        let page_size = self.get_page_size();
        let page_mask = self.get_page_mask();
        let start_page = VirtualAddress(virtual_addr.0 & !page_mask);
        let page_offset = virtual_addr.0 & page_mask;
        let num_pages = (((page_offset + length as Address + page_size as Address - 1) / page_size as Address) as usize).max(1);

        let mut mapped_begin: Option<VirtualAddress> = None;
        let mut mapped_end: Option<VirtualAddress> = None;
        for i in 0..num_pages {
            let addr = start_page + (i * page_size);
            if let Ok(true) = self.ensure_mapped(addr_space, page_creation_flags, addr) {
                if mapped_begin.is_none() {
                    mapped_begin = Some(addr);
                }
                mapped_end = Some(addr + page_size);
            }
        }

        if mapped_begin.is_some() {
            return Ok( Some( (mapped_begin.unwrap(), mapped_end.unwrap() ) ))
        } else {
            return Ok( None );
        }
    }
}

impl<T> Pager for &T
where
    T: Pager + ?Sized,
{
    type AddressSpace = T::AddressSpace;

    fn get_page_size(&self) -> usize {
        (*self).get_page_size()
    }

    fn get_page_mask(&self) -> Address {
        (*self).get_page_mask()
    }

    fn kernel_address_space(&self) -> Self::AddressSpace {
        (*self).kernel_address_space()
    }

    fn create_address_space(&self) -> Result<Self::AddressSpace, ErrCode> {
        (*self).create_address_space()
    }

    fn allocate_physical(&self) -> Result<PhysicalAddress, ErrCode> {
        (*self).allocate_physical()
    }

    fn free_physical(&self, addr: PhysicalAddress) -> Result<(), ErrCode> {
        (*self).free_physical(addr)
    }

    fn allocate_virtual(&self, addr_space: &Self::AddressSpace, page_creation_flags: PageCreationFlags, num: usize, to_addr: VirtualAddress) -> Result<VirtualAddress, ErrCode> {
        (*self).allocate_virtual(addr_space, page_creation_flags, num, to_addr)
    }

    fn free_virtual(&self, addr_space: &Self::AddressSpace, page_creation_flags: PageCreationFlags, num: usize, base_addr: VirtualAddress) -> Result<(), ErrCode> {
        (*self).free_virtual(addr_space, page_creation_flags, num, base_addr)
    }

    fn map_physical_to_virtual(&self, addr_space: &Self::AddressSpace, page_creation_flags: PageCreationFlags, phys: PhysicalAddress, virt: VirtualAddress) -> Result<(), ErrCode> {
        (*self).map_physical_to_virtual(addr_space, page_creation_flags, phys, virt)
    }

    fn get_virtual_address(&self, addr_space: &Self::AddressSpace, page_creation_flags: PageCreationFlags, addr: PhysicalAddress) -> Result<VirtualAddress, ErrCode> {
        (*self).get_virtual_address(addr_space, page_creation_flags, addr)
    }

    fn get_physical_address(&self, addr_space: &Self::AddressSpace, page_creation_flags: PageCreationFlags, addr: VirtualAddress) -> Result<PhysicalAddress, ErrCode> {
        (*self).get_physical_address(addr_space, page_creation_flags, addr)
    }

    fn ensure_mapped(&self, addr_space: &Self::AddressSpace, page_creation_flags: PageCreationFlags, virtual_addr: VirtualAddress) -> Result<bool, ErrCode> {
        (*self).ensure_mapped(addr_space, page_creation_flags, virtual_addr)
    }

    fn ensure_mapped_range(&self, addr_space: &Self::AddressSpace, page_creation_flags: PageCreationFlags, virtual_addr: VirtualAddress, length: usize) -> Result<Option<(VirtualAddress, VirtualAddress)>, ErrCode> {
        (*self).ensure_mapped_range(addr_space, page_creation_flags, virtual_addr, length)
    }
}
