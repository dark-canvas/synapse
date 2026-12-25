//! Address Aggregator
//!
//! Tracks pages allocated/available from larger page sizes.
//! 
//! This struct is used to determine when all the pages from a larger page have been returned,
//! so the larger page can be returned to the larger stack.

use crate::types::Address;
use super::page_stack::ADDRESSES_PER_PAGE;

#[derive(Copy, Clone)]
pub struct PageBucket {
    pub allocated: u16,
    pub available: u16,
}

#[allow(dead_code)]
pub trait AddressAggregator {
    // this should be renamed to give() ?
    fn mark_available(&mut self, page_addr: Address) -> Option<Address>;

    // optimization... instead of giving and then allocatng, just mark as allocated
    fn mark_allocated(&mut self, page_addr: Address);
    fn take(&mut self, page_addr: Address);
    // give...?
    fn allocate(&mut self, page_addr: Address);
    fn deallocate(&mut self, page_addr: Address) -> Option<Address>;
}

/// PageAggregator tracks the pages which have been allocated from a larger page, and how many are still available.
/// This allows us to determine when all the pages from a larger page have been returned, and we can return 
/// the larger page to the larger stack.
/// The aggregate map is indexed by the next largest page size, so for 4kb pages, it's indexed by 2mb pages, 
/// and for 2mb pages, it's indexed by 1gb pages.
/// The accounting of allocated and available pages must follow a specific pattern to ensure that taking 
/// from one stack and providing to another always keeps an accurate count.
/// Allocating a page:
///   - allocate += 1
///   - available -= 1
/// Freeing a page:
///   - allocated -= 1 
///   - available += 1
/// Having a page taken page:
///   - available -= 1
/// Being given a page:
///   - available += 1
pub struct PageAggregator<const PAGE_SIZE: usize> {
    pub aggregate_map: &'static mut [PageBucket],
}

impl<const PAGE_SIZE: usize>  PageAggregator<PAGE_SIZE> {
    pub fn new(aggregate_map_base: Address, num_buckets: usize) -> Self {
        assert!(PAGE_SIZE > 0, "aggregate page size must be nonzero");
        unsafe {
            core::ptr::write_bytes(aggregate_map_base as *mut u8, 0, core::mem::size_of::<PageBucket>() * num_buckets);
        }
        PageAggregator {
            aggregate_map: unsafe { core::slice::from_raw_parts_mut(aggregate_map_base as *mut PageBucket, num_buckets) }
        }
    }

    fn bucket_index(&self, page_addr: Address) -> usize {
        let index = (page_addr / PAGE_SIZE as Address) as usize;
        assert!(
            index < self.aggregate_map.len(),
            "page address {:#x} exceeds aggregate map capacity of {} buckets",
            page_addr,
            self.aggregate_map.len()
        );
        index
    }

    fn assert_bucket_counts(bucket: &PageBucket) {
        assert!(
            bucket.allocated as usize + bucket.available as usize <= ADDRESSES_PER_PAGE,
            "aggregate bucket counts exceed {} pages",
            ADDRESSES_PER_PAGE
        );
    }

    fn handle_aggregation(&mut self, agg_index: usize) -> Option<Address> {
        assert!(agg_index < self.aggregate_map.len());
        let bucket = &mut self.aggregate_map[agg_index];
        Self::assert_bucket_counts(bucket);
        if bucket.available as usize == ADDRESSES_PER_PAGE {
            assert_eq!(bucket.allocated, 0);
            // we hvae all the pages which make up a larger page
            // remove them all from our stack 
            bucket.available = 0;
            // and indicate the can be returned to the larger stack
            let agg_page_addr = (agg_index as Address) * PAGE_SIZE as Address;
            return Some(agg_page_addr);
        }
        None
    }
}

impl <const PAGE_SIZE: usize> AddressAggregator for PageAggregator<PAGE_SIZE> {

    fn mark_available(&mut self, page_addr: Address) -> Option<Address> {
        let agg_index = self.bucket_index(page_addr);
        let bucket = &mut self.aggregate_map[agg_index];
        Self::assert_bucket_counts(bucket);
        assert!(
            bucket.allocated as usize + (bucket.available as usize) < ADDRESSES_PER_PAGE,
            "aggregate bucket already accounts for all pages"
        );
        bucket.available += 1;

        self.handle_aggregation(agg_index)
    }

    fn mark_allocated(&mut self, page_addr: Address) {
        let agg_index = self.bucket_index(page_addr);
        let bucket = &mut self.aggregate_map[agg_index];
        Self::assert_bucket_counts(bucket);
        assert!(
            bucket.allocated as usize + (bucket.available as usize) < ADDRESSES_PER_PAGE,
            "aggregate bucket already accounts for all pages"
        );
        bucket.allocated += 1;
    }

    fn take(&mut self, page_addr: Address) {
        let agg_index = self.bucket_index(page_addr);
        let bucket = &mut self.aggregate_map[agg_index];
        Self::assert_bucket_counts(bucket);
        assert!(bucket.available > 0, "cannot take an unavailable page");
        bucket.available -= 1;
    }

    fn allocate(&mut self, page_addr: Address) {
        let agg_index = self.bucket_index(page_addr);
        let bucket = &mut self.aggregate_map[agg_index];
        Self::assert_bucket_counts(bucket);
        assert!(bucket.available > 0, "cannot allocate an unavailable page");
        bucket.allocated += 1;
        bucket.available -= 1;
    }

    fn deallocate(&mut self, page_addr: Address) -> Option<Address> {
        let agg_index = self.bucket_index(page_addr);
        let bucket = &mut self.aggregate_map[agg_index];
        Self::assert_bucket_counts(bucket);
        assert!(bucket.allocated > 0, "cannot deallocate an unallocated page");
        bucket.allocated -= 1;
        bucket.available += 1;

        self.handle_aggregation(agg_index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_aggregator() {
        let mut agg_data = [PageBucket{ allocated:0, available:0 }; 10];
        let mut aggregator = PageAggregator::<1000>::new(agg_data.as_mut_ptr() as Address, agg_data.len());

        // Creating the aggregator will clear the memory... fill up buckets
        for i in 0..agg_data.len() {
            aggregator.aggregate_map[i].allocated = 0;
            aggregator.aggregate_map[i].available = 512;
        }

        aggregator.allocate(0);
        assert_eq!(aggregator.aggregate_map[0].allocated, 1);
        assert_eq!(aggregator.aggregate_map[0].available, 511);

        aggregator.allocate(100);
        assert_eq!(aggregator.aggregate_map[0].allocated, 2);
        assert_eq!(aggregator.aggregate_map[0].available, 510);

        aggregator.allocate(5123);
        assert_eq!(aggregator.aggregate_map[5].allocated, 1);
        assert_eq!(aggregator.aggregate_map[5].available, 511);

        let result = aggregator.deallocate(5999);
        assert_eq!(aggregator.aggregate_map[5].allocated, 0);
        assert_eq!(aggregator.aggregate_map[5].available, 0);
        assert_eq!(result, Some(5000));
    }

    #[test]
    fn test_zero_available_but_not_aggregatable() {
        // that that deallocating all the pages doesn't unconditionally aggregate into a page, as we may not actually 
        // have enough physical pages to create an aggregate page

        let mut agg_data = [PageBucket{ allocated:0, available:0 }; 10];
        let mut aggregator = PageAggregator::<1000>::new(agg_data.as_mut_ptr() as Address, agg_data.len());

        aggregator.aggregate_map[0].allocated = 5;
        aggregator.aggregate_map[0].available = 0;

        assert_eq!(aggregator.deallocate(10), None);
        assert_eq!(aggregator.deallocate(10), None);
        assert_eq!(aggregator.deallocate(10), None);
        assert_eq!(aggregator.deallocate(10), None);
        assert_eq!(aggregator.deallocate(10), None);

        assert_eq!(aggregator.aggregate_map[0].allocated, 0);
        assert_eq!(aggregator.aggregate_map[0].available, 5);
    }

    #[test]
    #[should_panic(expected = "exceeds aggregate map capacity")]
    fn test_reject_page_outside_aggregate_map() {
        let mut agg_data = [PageBucket{ allocated: 0, available: 0 }; 1];
        let mut aggregator = PageAggregator::<1000>::new(agg_data.as_mut_ptr() as Address, agg_data.len());

        aggregator.mark_available(1000);
    }

    #[test]
    #[should_panic(expected = "cannot deallocate an unallocated page")]
    fn test_reject_deallocating_unallocated_page() {
        let mut agg_data = [PageBucket{ allocated: 0, available: 0 }; 1];
        let mut aggregator = PageAggregator::<1000>::new(agg_data.as_mut_ptr() as Address, agg_data.len());

        aggregator.deallocate(0);
    }

    #[test]
    #[should_panic(expected = "aggregate bucket already accounts for all pages")]
    fn test_reject_bucket_overcount() {
        let mut agg_data = [PageBucket{ allocated: 0, available: 512 }; 1];
        let mut aggregator = PageAggregator::<1000>::new(agg_data.as_mut_ptr() as Address, agg_data.len());
        aggregator.aggregate_map[0].available = 512;

        aggregator.mark_available(0);
    }
}