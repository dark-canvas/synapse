//! Page Stack
//!
//! A structure for managing allocation/freeing of various different page sizes.
//!
//! == Overview ==
//!
//! Implements a page management structure for each of the different page sizes, whereby 
//! smaller page sizes can borrow a page from a larger allocator if/when it runs out.
//!
//! An example of the relationship appears below, whereby the 2mb stack was previously 
//! empty, so it "borrowed" a page from the next allocator up in size (the 1gb allocated) 
//! which allocated a 1gb page, and distributed it as 512 2mb pages to the 2mb allocator.
//!
//! In this example, the 4kb allocator has a few pages allocated, likely to form page 
//! tables, and is otherwise empty.  If someone were to request a 4kb page, the allocator 
//! would need to borrow a page from the 2mb allocator and, in return, would acquire 512 
//! 4kb pages.
//!
//! ```
//! --------------    --------------    --------------
//! 4kb Page stack    2mb Page Stack    1gb Page Stack
//! --------------    --------------    --------------
//!  Allocated 0        Aloocated 0     - Allocated 0
//!  Allocated 1                       |
//!     ...                            |
//!  Allocated N                       |
//!                                    |
//!                                    |
//!                                    |
//!                     Available N \  |
//!                         ,,,     |  /
//!                     Available 2 |/
//!                     Available 1 |
//!                     Available 0 /
//! ```
//!
//! NOTE: Most modern AMD64 processors support a 48-bit or 43-bit physical address space.
//! This would mean that, in order to support the full address space:
//!  - the 4kb page stack would occupy 2^48 / 2^12 * 8 == 549755813888 (512GB)
//!  - the 2mb page stack would occupy 2^48 / 2^21 * 8 == 1073741824   (  1GB)
//!  - the 1gb page stack would occupy 2^48 / 2^30 * 8 == 2097152      (  2MB)
//! That's over 1.5GB overhead just to account for every possible way that memory could be 
//! allocated.
//! This value grows even more if a processor supports the fully 52-bit address space 
//! which is possible.
//!
//! Rather than outright allocating space for memory allocation possibilities which are 
//! unlikely to happen, we can fill the most efficient page stack (the 1gb stack) and map 
//! only the minimum pages required to represent it.
//! The 2mb stack could be completed empty (except, perhaps, for the actual kernel code 
//! and data which has been loaded).
//! The 4kb stack would also be largely empty, holding only the allocated pages used to 
//! build the page tables.
//! All un-used memory (i.e., between the tops of the used and allocated stacks) would 
//! remain unmapped, and only mapped into place when required (although the pages can 
//! be intelligently mapped, rather than requiring the overhead of a page fault)

//! Instead of using an allocated stack, have an array indexes by the next largest page size.
//! The array contains the count of pages allocated/freed from that largest page size.
//!
//! 4kb page index == page / 2mb  == 512GB / 2MB == 262144 possible indexes
//!    array contains:
//!      u16 count of 4kb pages allocated from each 2mb page
//!      u16 count of 4kb pages available from each 2mb page
//!      total of both should always be 512 (and can be regularly asserted), and if the count of allocated pages goes to 0, 
//!      then the 2mb page can be returned to the 2mb stack and all the 4kb pages can be removed from the 4kb stack 
//!    if struct uses 4 byte entries == 256 pages, but only need to allocate enough for the actual total memory available
//!
//! 2mb page index == page / 1gb (512 possible 2mb pages in 512GB)
//! 1gb page stack doesn't have this array
//!
//! This means the page stack needs to know the highest physical address to create the above structs.


#[cfg(test)]
use mockall::*;
#[cfg(test)]
use mockall::predicate::*;

use crate::stack::{Stack, SimpleStack, EXPAND_UP};
use crate::types::Address;
use crate::pager::{PhysicalAddress, VirtualAddress};

use super::address_aggregator::{AddressAggregator, PageAggregator};
use super::PAGE_SIZE_1GB;
pub const ADDRESSES_PER_PAGE: usize = 512; // make this a const in pager?

#[derive(PartialEq, PartialOrd)]
enum Search {
    Continue(usize),
    Match(usize),
}

// TODO: extract this into separate file (and also harmonize with the other ensure_mapped[_range] functions)
#[allow(dead_code)]
#[cfg_attr(test, automock)]
pub trait PageMapper {
    /// Ensure that all virtual memory between base and end has physical pages mapped to them.
    /// The function has freedom over which pages are used for this purpose.  It will prefer 
    /// to use larger pages if they will fit.
    ///
    /// Ok(b) -> address is mapped, b == true means the page was mapped, otherwise it was already mapped
    /// Err -> couldn't map the page..
    fn ensure_mapped(&self, base: VirtualAddress, end: VirtualAddress) -> Result<bool, &'static str>;
}

// How to prevent double frees?
// How to prevent asymmetric free i.e., 
//   - allocate a 2mb page, but free it as a 4kb page?  Leaks memory)
//   - allocate a 4kb page, but free it as a 2mb page?  (frees memory that could be in use)
//     - iterate the page tables to ensure that the page in question is of the corret size before freeing
pub(crate) struct PageStack<const PAGE_SIZE: usize> 
where [(); PAGE_SIZE * ADDRESSES_PER_PAGE]: {
    pub(crate) available_pages: Stack<'static, PhysicalAddress, EXPAND_UP>,
    pub(crate) aggregate_map: PageAggregator< {PAGE_SIZE*ADDRESSES_PER_PAGE} >,
}

#[allow(dead_code)]
impl<const PAGE_SIZE: usize> PageStack<PAGE_SIZE> 
where [(); PAGE_SIZE * ADDRESSES_PER_PAGE] : {

    fn assert_page_aligned(page: PhysicalAddress) {
        assert_eq!(
            page.0 & (PAGE_SIZE as Address - 1),
            0,
            "page address {:#x} is not aligned to {} bytes",
            page.0,
            PAGE_SIZE
        );
    }

    pub fn new<I: Iterator< Item = PhysicalAddress> > (
        stack_base: Address,
        stack_capacity: usize,
        aggregator_base: Address,
        aggregator_bucket_count: usize,
        pages: I,
    ) -> Self
    where [(); PAGE_SIZE * ADDRESSES_PER_PAGE] : {
        let mut available_pages = Stack::<PhysicalAddress, EXPAND_UP>::new(stack_base, stack_capacity);
        let mut aggregate_map = PageAggregator::<{PAGE_SIZE * ADDRESSES_PER_PAGE}>::new(
                aggregator_base,
                aggregator_bucket_count);

        for page in pages {
            Self::assert_page_aligned(page);
            assert!(
                available_pages.len() < stack_capacity,
                "initial pages exceed mapped page-stack capacity of {} entries",
                stack_capacity
            );
            available_pages.push(page);
            aggregate_map.mark_available(page.0);
        }
        PageStack {
            available_pages,
            aggregate_map,
        }
    }

    pub fn len(&self) -> usize {
        self.available_pages.len()
    }

    pub fn top(&self) -> Address {
        self.available_pages.top()
    }

    pub fn give(&mut self, page: PhysicalAddress) -> Option<PhysicalAddress> {
        self.deallocate_helper(page, true)
    }

    pub fn take(&mut self) -> Option<PhysicalAddress> {
        self.allocate_helper(false)
    }

    pub fn mark_allocated(&mut self, page_addr: PhysicalAddress) {
        Self::assert_page_aligned(page_addr);
        self.aggregate_map.mark_allocated(page_addr.0);
    }

    pub fn allocate_page(&mut self) -> Option<PhysicalAddress>  {
        self.allocate_helper(true)
    }

    pub fn deallocate_page(&mut self, page_addr: PhysicalAddress) -> Option<PhysicalAddress> {
        self.deallocate_helper(page_addr, false)
    }

    fn allocate_helper(&mut self, track_page: bool) -> Option<PhysicalAddress> {
        if self.available_pages.is_empty() {
            None
        } else {
            let page = self.available_pages.pop().unwrap();
            if track_page {
                self.aggregate_map.allocate(page.0);
            } else {
                self.aggregate_map.take(page.0);
            }
            Some(page)
        }
    }

    // NOTE: it is up to the caller to ensure this page has been previously allocated and is the 
    // proper size for this page stack.
    fn deallocate_helper(&mut self, page_addr: PhysicalAddress, new_addr: bool) -> Option<PhysicalAddress>
    where [(); PAGE_SIZE * ADDRESSES_PER_PAGE] : {

        Self::assert_page_aligned(page_addr);

        self.available_pages.push(page_addr);

        let mut result = None;
        if PAGE_SIZE != PAGE_SIZE_1GB {
            result = match new_addr {
                true  => self.aggregate_map.mark_available(page_addr.0),
                false => self.aggregate_map.deallocate(page_addr.0),
            }.map(PhysicalAddress);

            if let Some(bigger_page) = result {
                let bigger_page_size = (PAGE_SIZE * ADDRESSES_PER_PAGE) as Address;

                let is_within = |addr: PhysicalAddress| -> bool {
                    addr.0 >= bigger_page.0 && addr.0 < bigger_page.0 + bigger_page_size
                };

                // we hvae all the pages which make up a larger page
                // remove them all from our stack
                // iterate the page stack from top and from bottom
                // from bottom seearches for pages to remove
                // from top searches for pages that belong (to swap with the ones from the bottom)
                let mut from_bottom_index = Search::Continue(0);
                let mut from_top_index = Search::Continue(self.available_pages.len() - 1);
                // We use get_unchecked() since we know the index is within range
                while from_bottom_index < from_top_index {
                    from_bottom_index = match from_bottom_index {
                        Search::Continue(i) => {
                            if is_within(self.available_pages.get_unchecked(i)) {
                                Search::Match(i)
                            } else {
                                Search::Continue(i+1)
                            }
                        },
                        Search::Match(i) => Search::Match(i)
                    };

                    from_top_index = match from_top_index {
                        Search::Continue(i) => {
                            if !is_within(self.available_pages.get_unchecked(i)) {
                                Search::Match(i)
                            } else {
                                Search::Continue(i-1)
                            }
                        },
                        Search::Match(i) => Search::Match(i)
                    };

                    if let Search::Match(i) = from_bottom_index &&
                       let Search::Match(j) = from_top_index {
                        self.available_pages.swap_absolute(i, j);
                        from_bottom_index = Search::Continue(i+1);
                        from_top_index = Search::Continue(j-1);
                    }
                }
                self.available_pages.truncate(self.available_pages.len() - ADDRESSES_PER_PAGE);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pager::PhysicalAddress;
    use std::vec;
    use std::vec::Vec;
    use std::collections::HashSet;
    use crate::arch::x86_64::pager::{PAGE_SIZE_2MB, PAGE_SIZE_4KB};
    use crate::arch::x86_64::pager::address_aggregator::PageBucket;

    #[test]
    fn test_create_stack() {
        let mut address_stack = [PhysicalAddress(0); 10];
        let mut address_aggregator = [PageBucket{allocated: 0, available: 0}; 4096];

        let addresses = vec![PhysicalAddress(0x3000), PhysicalAddress(0x4000), PhysicalAddress(0x5000)];

        let _ps = PageStack::<4096>::new(
            address_stack.as_mut_ptr() as Address,
            address_stack.len(),
            address_aggregator.as_mut_ptr() as Address,
            address_aggregator.len(),
            addresses.iter().copied());

        assert_eq!(address_stack[0], PhysicalAddress(0x3000));
        assert_eq!(address_stack[1], PhysicalAddress(0x4000));
        assert_eq!(address_stack[2], PhysicalAddress(0x5000));
        assert_eq!(address_aggregator[0].available, 3);
    }

    #[test]
    fn test_allocate_page() {
        let mut address_stack = [PhysicalAddress(0); 10];
        let mut address_aggregator = [PageBucket{allocated: 0, available: 0}; 4096];

        let address1 = PhysicalAddress(0x1234000);
        let address2 = PhysicalAddress(0x5678000);

        let addresses = vec![ address1, address2 ];

        let mut ps = PageStack::<4096>::new(
            address_stack.as_mut_ptr() as Address,
            address_stack.len(),
            address_aggregator.as_mut_ptr() as Address,
            address_aggregator.len(),
            addresses.iter().copied());

        assert_eq!(ps.allocate_page(), Some(address2));
        assert_eq!(ps.allocate_page(), Some(address1));
        assert_eq!(ps.allocate_page(), None);
    }

    #[test]
    fn test_deallocate_page() {
        let mut address_stack = [PhysicalAddress(0); 10];
        let mut address_aggregator = [PageBucket{allocated: 0, available: 0}; 4096];

        let addresses = vec![ ];

        let address1 = PhysicalAddress(0x1234000);
        let address2 = PhysicalAddress(0x5678000);

        let mut ps = PageStack::<4096>::new(
            address_stack.as_mut_ptr() as Address,
            address_stack.len(),
            address_aggregator.as_mut_ptr() as Address,
            address_aggregator.len(),
            addresses.iter().copied());

        address_aggregator[address1.0 as usize / PAGE_SIZE_2MB].allocated = 5;
        address_aggregator[address2.0 as usize / PAGE_SIZE_2MB].allocated = 10;

        assert_eq!(ps.deallocate_page(address1), None);
        assert_eq!(ps.deallocate_page(address2), None);

        assert_eq!(address_stack[0], address1);
        assert_eq!(address_stack[1], address2);
        assert_eq!(address_aggregator[address1.0 as usize / PAGE_SIZE_2MB].allocated, 4);
        assert_eq!(address_aggregator[address1.0 as usize / PAGE_SIZE_2MB].available, 1);
        assert_eq!(address_aggregator[address2.0 as usize / PAGE_SIZE_2MB].allocated, 9);
        assert_eq!(address_aggregator[address2.0 as usize / PAGE_SIZE_2MB].available, 1);
    }
    
    // test that returning/deallocating all pages back to the stack results in them being 
    // aggregated back to a larger page
    #[test]
    fn test_deallocation_aggregation() {
        let mut address_stack = [PhysicalAddress(0); 512]; // just enough space to hold them all
        let mut address_aggregator = [PageBucket{allocated: 0, available: 0}; 4096];

        // Start off with all 4kb addresses which comprise the 2mb page from 10MB to 2MB
        // i.e., the 5th 2mb page (first being the 0th)
        let mut addresses = Vec::<PhysicalAddress>::new();
        let base_address = (PAGE_SIZE_2MB*5) as Address;
        let top_of_stack = PhysicalAddress(base_address + (PAGE_SIZE_2MB - PAGE_SIZE_4KB) as Address);
        for i in (0..PAGE_SIZE_2MB).step_by(PAGE_SIZE_4KB) {
            addresses.push(PhysicalAddress(base_address + i as Address))
        }
        // no sense continuing if this isn't true...
        assert_eq!(addresses.len(), ADDRESSES_PER_PAGE);

        let mut ps = PageStack::<4096>::new(
            address_stack.as_mut_ptr() as Address,
            address_stack.len(),
            address_aggregator.as_mut_ptr() as Address,
            address_aggregator.len(),
            addresses.iter().copied());

        address_aggregator[base_address as usize / PAGE_SIZE_2MB].allocated = 0;
        address_aggregator[base_address as usize / PAGE_SIZE_2MB].available = 512;
        let _ = address_aggregator[base_address as usize / PAGE_SIZE_2MB].available;

        // we expect the stack to be constructed with all the addresses...
        assert_eq!(address_stack[0], PhysicalAddress(base_address));
        assert_eq!(address_stack[511], top_of_stack);
        assert_eq!(ps.len(), ADDRESSES_PER_PAGE);

        // now if we allocate a page, and return it back (deallocate it) the stack should realize it has 
        // enough pages to aggregate into a single 2mb page, and should tell us that...
        assert_eq!(ps.allocate_page(), Some(top_of_stack));
        assert_eq!(ps.deallocate_page(top_of_stack), Some(PhysicalAddress(base_address)));
        assert_eq!(ps.len(), 0);
    }

    // test that the stack has all pages removed that belong to the aggregated page
    #[test]
    fn test_deallocation_aggregation_stack_cleanup() {
        let mut address_stack = [PhysicalAddress(0); 1024]; // just enough space to hold them all
        let mut address_aggregator = [PageBucket{allocated: 0, available: 0}; 4096];

        // intersperse 4kb pages belonging to two different 2mb pages
        let mut addresses = Vec::<PhysicalAddress>::new();
        let base_address_aggregate_page = (PAGE_SIZE_2MB*5) as Address;
        let base_address_other_page = (PAGE_SIZE_2MB*2) as Address;
        let top_of_stack = PhysicalAddress(base_address_aggregate_page + (PAGE_SIZE_2MB - PAGE_SIZE_4KB) as Address);

        for i in 0..512 {
            addresses.push(PhysicalAddress(base_address_other_page + (i* PAGE_SIZE_4KB) as Address));
            addresses.push(PhysicalAddress(base_address_aggregate_page + (i * PAGE_SIZE_4KB) as Address));
        }

        // no sense continuing if this isn't true...
        assert_eq!(addresses.len(), ADDRESSES_PER_PAGE*2);

        let mut ps = PageStack::<4096>::new(
            address_stack.as_mut_ptr() as Address,
            address_stack.len(),
            address_aggregator.as_mut_ptr() as Address,
            address_aggregator.len(),
            addresses.iter().copied());

        address_aggregator[base_address_aggregate_page as usize / PAGE_SIZE_2MB].allocated = 0;
        address_aggregator[base_address_aggregate_page as usize / PAGE_SIZE_2MB].available = 512;
        let _ = address_aggregator[base_address_aggregate_page as usize / PAGE_SIZE_2MB].available;
        address_aggregator[base_address_other_page as usize / PAGE_SIZE_2MB].allocated = 0;
        address_aggregator[base_address_other_page as usize / PAGE_SIZE_2MB].available = 512;
        let _ = address_aggregator[base_address_other_page as usize / PAGE_SIZE_2MB].available;

        // we expect the stack to be constructed with all the addresses...
        assert_eq!(ps.len(), addresses.len());

        // now if we allocate a page, and return it back (deallocate it) the stack should realize it has 
        // enough pages to aggregate into a single 2mb page, and should tell us that...
        assert_eq!(ps.allocate_page(), Some(top_of_stack));
        assert_eq!(ps.deallocate_page(top_of_stack), Some(PhysicalAddress(base_address_aggregate_page)));
        assert_eq!(ps.len(), 512);

        // Now allocate pages and ensure they're all within range of the un-aggregated 
        // page and that they're all unique
        let mut address_set = HashSet::new();
        while ps.len() > 0 {
            if let Some(page) = ps.allocate_page() {
                address_set.insert(page.0);
            } else {
                assert!(false);
            }
        }
        let expected_addresses: HashSet<_> = (0..512)
            .map(|i| base_address_other_page + (i * PAGE_SIZE_4KB) as Address)
            .collect();
        assert_eq!(address_set, expected_addresses);
    }

    #[test]
    #[should_panic(expected = "not aligned to 4096 bytes")]
    fn test_reject_unaligned_initial_page() {
        let mut address_stack = [PhysicalAddress(0); 1];
        let mut address_aggregator = [PageBucket{allocated: 0, available: 0}; 1];

        let _ = PageStack::<PAGE_SIZE_4KB>::new(
            address_stack.as_mut_ptr() as Address,
            1,
            address_aggregator.as_mut_ptr() as Address,
            address_aggregator.len(),
            [PhysicalAddress(1)].into_iter(),
        );
    }

    #[test]
    #[should_panic(expected = "initial pages exceed mapped page-stack capacity")]
    fn test_reject_initial_pages_beyond_storage() {
        let mut address_stack = [PhysicalAddress(0); 1];
        let mut address_aggregator = [PageBucket{allocated: 0, available: 0}; 1];

        let _ = PageStack::<PAGE_SIZE_4KB>::new(
            address_stack.as_mut_ptr() as Address,
            1,
            address_aggregator.as_mut_ptr() as Address,
            address_aggregator.len(),
            [PhysicalAddress(0), PhysicalAddress(PAGE_SIZE_4KB as Address)].into_iter(),
        );
    }

    #[test]
    #[should_panic(expected = "exceeds aggregate map capacity")]
    fn test_reject_initial_page_outside_aggregator_range() {
        let mut address_stack = [PhysicalAddress(0); 1];
        let mut address_aggregator = [PageBucket{allocated: 0, available: 0}; 1];

        let _ = PageStack::<PAGE_SIZE_4KB>::new(
            address_stack.as_mut_ptr() as Address,
            ADDRESSES_PER_PAGE,
            address_aggregator.as_mut_ptr() as Address,
            address_aggregator.len(),
            [PhysicalAddress(PAGE_SIZE_2MB as Address)].into_iter(),
        );
    }

    #[test]
    #[should_panic(expected = "not aligned to 4096 bytes")]
    fn test_reject_unaligned_deallocation() {
        let mut address_stack = [PhysicalAddress(0); 1];
        let mut address_aggregator = [PageBucket{allocated: 0, available: 0}; 1];
        let mut page_stack = PageStack::<PAGE_SIZE_4KB>::new(
            address_stack.as_mut_ptr() as Address,
            1,
            address_aggregator.as_mut_ptr() as Address,
            address_aggregator.len(),
            core::iter::empty(),
        );

        page_stack.give(PhysicalAddress(1));
    }

    #[test]
    #[should_panic(expected = "cannot deallocate an unallocated page")]
    fn test_reject_deallocation_without_allocation() {
        let mut address_stack = [PhysicalAddress(0); 1];
        let mut address_aggregator = [PageBucket{allocated: 0, available: 0}; 1];
        let mut page_stack = PageStack::<PAGE_SIZE_4KB>::new(
            address_stack.as_mut_ptr() as Address,
            1,
            address_aggregator.as_mut_ptr() as Address,
            address_aggregator.len(),
            core::iter::empty(),
        );

        page_stack.deallocate_page(PhysicalAddress(PAGE_SIZE_4KB as Address));
    }
}
