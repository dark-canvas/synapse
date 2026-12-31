mod address_space;
mod on_demand_array;
mod on_demand_stack;
mod pager;
mod physical_address;
mod virtual_address;
#[cfg(test)]
pub mod test_helpers;

pub use self::address_space::AddressSpace;
pub use self::physical_address::PhysicalAddress;
pub use self::virtual_address::VirtualAddress;
pub use self::pager::Pager;
pub use self::pager::PagerError;
pub use self::pager::PageCreationFlags;
#[cfg(test)]
pub use self::pager::TestAddressSpace;
pub use self::on_demand_array::OnDemandArray;
pub use self::on_demand_stack::OnDemandStack;

#[cfg(test)]
pub use self::pager::MockPager;