use x86_64::structures::paging::PageTable;

use crate::{arch::x86_64::pager::physical_mirror, pager::AddressSpace};

// REVISIT: should the address space have some indication of whether this is a userspace or kernel address space?
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct X86AddressSpace(u64);

impl X86AddressSpace {
    pub const fn from_cr3(cr3: u64) -> Self {
        Self(cr3)
    }

    pub const fn cr3(self) -> u64 {
        self.0
    }

    fn flags(&self) -> u64 {
        self.0 & 0xfff
    }

    fn pl4_addr(&self) -> u64 {
        self.0 & 0xfffffffffffff000
    }

    pub fn get_pl4_table(&self) -> &'static mut PageTable {
        unsafe {
            &mut *(physical_mirror(self.pl4_addr()) as *mut PageTable)
        }
    }
}

impl AddressSpace for X86AddressSpace {}
