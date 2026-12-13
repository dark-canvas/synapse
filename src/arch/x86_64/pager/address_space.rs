use crate::pager::AddressSpace;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct X86AddressSpace(u64);

impl X86AddressSpace {
    pub const fn from_cr3(cr3: u64) -> Self {
        Self(cr3)
    }

    pub const fn cr3(self) -> u64 {
        self.0
    }
}

impl AddressSpace for X86AddressSpace {}
