use super::red_black_tree::RedBlackTree;

pub type SortedList<P, K, V> = RedBlackTree<P, K, V, true>;

#[cfg(test)]
mod tests {
    use super::SortedList;
    use crate::errors::ErrCode;
    use crate::pager::test_helpers::TestPager;
    use crate::pager::{PhysicalAddress, VirtualAddress};

    #[test]
    fn pop_front_returns_keys_in_order_and_keeps_duplicates() {
        let mut test_pager = TestPager::new();
        let phys_addr = PhysicalAddress(0x1000);
        test_pager.allow_allocate_physical(phys_addr);

        let backing_store = std::boxed::Box::new([0u8; 4096]);
        let virt_addr = VirtualAddress(backing_store.as_ptr() as usize as crate::Address);
        test_pager.add_mapping(phys_addr, virt_addr);
        test_pager.allow_get_virtual_address();
        test_pager.allow_get_physical_address();

        let mut list = SortedList::<_, i32, i32>::new(test_pager.get_mock());
        for (key, value) in [(5, 50), (1, 10), (3, 30), (1, 11), (2, 20), (5, 51), (0, 0)] {
            list.insert(key, value);
        }

        let expected_keys = [0, 1, 1, 2, 3, 5, 5];
        let mut index = 0;
        let mut value_sum = 0;
        for (key, value) in &list {
            assert_eq!(*key, expected_keys[index]);
            value_sum += *value;
            index += 1;
        }
        assert_eq!(index, expected_keys.len());
        assert_eq!(value_sum, 172);

        assert_eq!(list.pop_front(), Ok((0, 0)));
        assert_eq!(list.pop_front().unwrap().0, 1);
        assert_eq!(list.pop_front().unwrap().0, 1);
        assert_eq!(list.pop_front(), Ok((2, 20)));
        assert_eq!(list.pop_front(), Ok((3, 30)));
        assert_eq!(list.pop_front().unwrap().0, 5);
        assert_eq!(list.pop_front().unwrap().0, 5);
        assert_eq!(list.pop_front(), Err(ErrCode::OutOfBounds));
    }
}
