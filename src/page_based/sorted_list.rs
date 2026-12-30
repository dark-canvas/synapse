use super::red_black_tree::RedBlackTree;
use crate::traits::Peekable;
use crate::pager::Pager;

pub type SortedList<P, K, V> = RedBlackTree<P, K, V, true>;

impl<P: Pager, K: Ord + Copy + 'static, V: Copy + 'static> Peekable for SortedList<P, K, V> {
    type Type = (K, V);
    
    fn peek(&self) -> Option<Self::Type> {
        self.peek_front()
    }
}

#[cfg(test)]
mod tests {
    use super::SortedList;
    use crate::errors::ErrCode;
    use crate::page_based::RedBlackTree;
    use crate::pager::test_helpers::TestPager;
    use crate::pager::{PhysicalAddress, VirtualAddress};
    use crate::traits::Peekable as _;

    #[test]
    fn peek_is_stable_and_tracks_pop_front_across_empty_transitions() {
        let mut test_pager = TestPager::new();
        let phys_addr = PhysicalAddress(0x1000);
        test_pager.allow_allocate_physical(phys_addr);

        let backing_store = std::boxed::Box::new([0u8; 4096]);
        let virt_addr = VirtualAddress(backing_store.as_ptr() as usize as crate::Address);
        test_pager.add_mapping(phys_addr, virt_addr);
        test_pager.allow_get_virtual_address();
        test_pager.allow_get_physical_address();

        let mut list = SortedList::<_, i32, i32>::new(test_pager.get_mock()).unwrap();
        assert_eq!(list.peek(), None);

        list.insert(2, 20).unwrap();
        list.insert(1, 10).unwrap();
        list.insert(1, 11).unwrap();

        let first = list.peek().unwrap();
        assert_eq!(first.0, 1);
        assert_eq!(list.peek(), Some(first));
        assert_eq!(list.pop_front(), Ok(first));

        let next = list.peek().unwrap();
        assert_eq!(next.0, 1);
        assert_eq!(list.peek(), Some(next));
        assert_eq!(list.pop_front(), Ok(next));

        assert_eq!(list.peek(), Some((2, 20)));
        assert_eq!(list.pop_front(), Ok((2, 20)));
        assert_eq!(list.peek(), None);
        assert_eq!(list.pop_front(), Err(ErrCode::OutOfBounds));

        list.insert(3, 30).unwrap();
        assert_eq!(list.peek(), Some((3, 30)));
        assert_eq!(list.pop_front(), Ok((3, 30)));
        assert_eq!(list.peek(), None);
    }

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

        let mut list = SortedList::<_, i32, i32>::new(test_pager.get_mock()).unwrap();
        assert_eq!(list.peek_front(), None);
        for (key, value) in [(5, 50), (1, 10), (3, 30), (1, 11), (2, 20), (5, 51), (0, 0)] {
            list.insert(key, value).unwrap();
        }
        assert_eq!(list.peek_front(), Some((0, 0)));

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

        let removed_duplicate = list.remove(&1).unwrap().unwrap();
        assert!(removed_duplicate == 10 || removed_duplicate == 11);
        assert!(list.remove(&1).unwrap().is_some());
        assert_eq!(list.remove(&1), Ok(None));
        assert_eq!(list.remove(&3), Ok(Some(30)));

        assert_eq!(list.pop_front(), Ok((0, 0)));
        assert_eq!(list.pop_front(), Ok((2, 20)));
        assert_eq!(list.pop_front().unwrap().0, 5);
        assert_eq!(list.pop_front().unwrap().0, 5);
        assert_eq!(list.pop_front(), Err(ErrCode::OutOfBounds));
    }

    #[test]
    fn remove_preserves_unique_key_tree_behavior() {
        let mut test_pager = TestPager::new();
        let phys_addr = PhysicalAddress(0x1000);
        test_pager.allow_allocate_physical(phys_addr);

        let backing_store = std::boxed::Box::new([0u8; 4096]);
        let virt_addr = VirtualAddress(backing_store.as_ptr() as usize as crate::Address);
        test_pager.add_mapping(phys_addr, virt_addr);
        test_pager.allow_get_virtual_address();
        test_pager.allow_get_physical_address();

        let mut tree = RedBlackTree::<_, i32, i32>::new(test_pager.get_mock()).unwrap();
        for (key, value) in [(4, 40), (2, 20), (6, 60), (1, 10), (3, 30), (5, 50), (7, 70)] {
            tree.insert(key, value).unwrap();
        }
        tree.insert(4, 41).unwrap();

        assert_eq!(tree.remove(&4), Ok(Some(41)));
        assert_eq!(tree.remove(&4), Ok(None));

        let expected = [(1, 10), (2, 20), (3, 30), (5, 50), (6, 60), (7, 70)];
        assert_eq!(tree.iter().count(), expected.len());
        for (entry, expected_entry) in tree.iter().zip(expected) {
            assert_eq!((*entry.0, *entry.1), expected_entry);
        }
        assert_eq!(tree.remove(&7), Ok(Some(70)));
        assert_eq!(tree.remove(&1), Ok(Some(10)));
    }
}
