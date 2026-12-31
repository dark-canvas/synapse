use crate::errors::ErrCode;
use crate::pager::Pager;

use super::node_allocator::NodeAllocator;

use core::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Colour {
    Red,
    Black,
}

#[derive(Clone, Copy)]
enum BalanceMode {
    Insert,
    Delete,
}

struct RedBlackNode<K: Ord + Copy + 'static, V: Copy + 'static> {
    key: K,
    value: V,
    // TODO: would be ideal if this wasn't its own word for 1 bit of information
    colour: Colour,
    left: Option<&'static mut RedBlackNode<K, V>>,
    right: Option<&'static mut RedBlackNode<K, V>>,
}

struct DeleteMinResult<K: Ord + Copy + 'static, V: Copy + 'static> {
    new_root: Option<&'static mut RedBlackNode<K, V>>,
    removed_node: &'static mut RedBlackNode<K, V>,
}

struct DeleteResult<K: Ord + Copy + 'static, V: Copy + 'static> {
    new_root: Option<&'static mut RedBlackNode<K, V>>,
    removed_entry: Option<(V, &'static mut RedBlackNode<K, V>)>,
}

/// A left-leaning red-black tree.
///
/// With `ALLOW_DUPLICATE_KEYS = false`, inserting an existing key replaces its value.
/// With it set to `true`, every insertion is retained; `get` and `remove` may select
/// any one of the matching entries, and iteration only guarantees key ordering.
pub struct RedBlackTree<
    P,
    K: Ord + Copy + 'static,
    V: Copy + 'static,
    const ALLOW_DUPLICATE_KEYS: bool = false,
> {
    root: Option<&'static mut RedBlackNode<K, V>>,
    allocator: NodeAllocator<P, RedBlackNode<K, V>>,
}

// A red-black tree's height is bounded by twice log2(nodes + 1), and the address space bounds nodes.
const ITER_STACK_CAPACITY: usize = 2 * usize::BITS as usize + 2;

pub struct Iter<'a, K: Ord + Copy + 'static, V: Copy + 'static> {
    stack: [Option<&'a RedBlackNode<K, V>>; ITER_STACK_CAPACITY],
    stack_len: usize,
}

impl<'a, K: Ord + Copy + 'static, V: Copy + 'static> Iter<'a, K, V> {
    fn new(root: Option<&'a RedBlackNode<K, V>>) -> Self {
        let mut iter = Self {
            stack: [None; ITER_STACK_CAPACITY],
            stack_len: 0,
        };
        iter.push_left_spine(root);
        iter
    }

    fn push_left_spine(&mut self, mut node: Option<&'a RedBlackNode<K, V>>) {
        while let Some(current) = node {
            assert!(
                self.stack_len < ITER_STACK_CAPACITY,
                "red-black tree exceeds iterator stack capacity"
            );
            self.stack[self.stack_len] = Some(current);
            self.stack_len += 1;
            node = current.left.as_deref();
        }
    }
}

impl<'a, K: Ord + Copy + 'static, V: Copy + 'static> Iterator for Iter<'a, K, V> {
    type Item = (&'a K, &'a V);

    fn next(&mut self) -> Option<Self::Item> {
        if self.stack_len == 0 {
            return None;
        }

        self.stack_len -= 1;
        let node = self.stack[self.stack_len]
            .take()
            .expect("iterator stack slot must contain a node");
        self.push_left_spine(node.right.as_deref());
        Some((&node.key, &node.value))
    }
}

impl<K: Ord + Copy + 'static, V: Copy + 'static> core::iter::FusedIterator for Iter<'_, K, V> {}

impl<'a, P, K: Ord + Copy + 'static, V: Copy + 'static, const ALLOW_DUPLICATE_KEYS: bool>
    IntoIterator for &'a RedBlackTree<P, K, V, ALLOW_DUPLICATE_KEYS>
{
    type Item = (&'a K, &'a V);
    type IntoIter = Iter<'a, K, V>;

    fn into_iter(self) -> Self::IntoIter {
        Iter::new(self.root.as_deref())
    }
}

impl<K: Ord + Copy, V: Copy> RedBlackNode<K, V> {

    fn is_red(node: Option<&RedBlackNode<K, V>>) -> bool {
        node.is_some_and(|node| node.colour == Colour::Red)
    }

    fn rotate_left(
        subtree_root: &'static mut RedBlackNode<K, V>,
    ) -> &'static mut RedBlackNode<K, V> {
        let pivot = subtree_root
            .right
            .take()
            .expect("rotate_left requires right child");
        subtree_root.right = pivot.left.take();
        pivot.colour = subtree_root.colour;
        subtree_root.colour = Colour::Red;
        pivot.left = Some(subtree_root);
        pivot
    }

    fn rotate_right(
        subtree_root: &'static mut RedBlackNode<K, V>,
    ) -> &'static mut RedBlackNode<K, V> {
        let pivot = subtree_root
            .left
            .take()
            .expect("rotate_right requires left child");
        subtree_root.left = pivot.right.take();
        pivot.colour = subtree_root.colour;
        subtree_root.colour = Colour::Red;
        pivot.right = Some(subtree_root);
        pivot
    }

    fn flip_colours(subtree_root: &mut RedBlackNode<K, V>) {
        fn toggle(colour: &mut Colour) {
            *colour = match colour {
                Colour::Red => Colour::Black,
                Colour::Black => Colour::Red,
            };
        }

        toggle(&mut subtree_root.colour);
        if let Some(left) = subtree_root.left.as_deref_mut() {
            toggle(&mut left.colour);
        }
        if let Some(right) = subtree_root.right.as_deref_mut() {
            toggle(&mut right.colour);
        }
    }

    fn balance(
        mut subtree_root: &'static mut RedBlackNode<K, V>,
        mode: BalanceMode,
    ) -> &'static mut RedBlackNode<K, V> {
        if Self::is_red(subtree_root.right.as_deref())
            && (matches!(mode, BalanceMode::Delete)
                || !Self::is_red(subtree_root.left.as_deref()))
        {
            subtree_root = Self::rotate_left(subtree_root);
        }
        if Self::is_red(subtree_root.left.as_deref())
            && subtree_root
                .left
                .as_deref()
                .is_some_and(|left| Self::is_red(left.left.as_deref()))
        {
            subtree_root = Self::rotate_right(subtree_root);
        }
        if Self::is_red(subtree_root.left.as_deref())
            && Self::is_red(subtree_root.right.as_deref())
        {
            Self::flip_colours(subtree_root);
        }
        subtree_root
    }

    fn move_red_left(
        mut subtree_root: &'static mut RedBlackNode<K, V>,
    ) -> &'static mut RedBlackNode<K, V> {
        Self::flip_colours(subtree_root);
        if subtree_root
            .right
            .as_deref()
            .is_some_and(|right| Self::is_red(right.left.as_deref()))
        {
            let right = subtree_root
                .right
                .take()
                .expect("move_red_left requires right child");
            subtree_root.right = Some(Self::rotate_right(right));
            subtree_root = Self::rotate_left(subtree_root);
            Self::flip_colours(subtree_root);
        }
        subtree_root
    }

    fn move_red_right(
        mut subtree_root: &'static mut RedBlackNode<K, V>,
    ) -> &'static mut RedBlackNode<K, V> {
        Self::flip_colours(subtree_root);
        if subtree_root
            .left
            .as_deref()
            .is_some_and(|left| Self::is_red(left.left.as_deref()))
        {
            subtree_root = Self::rotate_right(subtree_root);
            Self::flip_colours(subtree_root);
        }
        subtree_root
    }

    fn delete_min_at(
        mut subtree_root: &'static mut RedBlackNode<K, V>,
    ) -> DeleteMinResult<K, V> {
        if subtree_root.left.is_none() {
            return DeleteMinResult {
                new_root: subtree_root.right.take(),
                removed_node: subtree_root,
            };
        }

        if !Self::is_red(subtree_root.left.as_deref())
            && !subtree_root
                .left
                .as_deref()
                .is_some_and(|left| Self::is_red(left.left.as_deref()))
        {
            subtree_root = Self::move_red_left(subtree_root);
        }

        let left = subtree_root
            .left
            .take()
            .expect("delete_min_at requires left child");
        let DeleteMinResult {
            new_root,
            removed_node,
        } = Self::delete_min_at(left);
        subtree_root.left = new_root;
        DeleteMinResult {
            new_root: Some(Self::balance(subtree_root, BalanceMode::Delete)),
            removed_node,
        }
    }

    fn delete_at(
        mut subtree_root: &'static mut RedBlackNode<K, V>,
        key: K,
    ) -> DeleteResult<K, V> {
        let removed_entry;
        if key < subtree_root.key {
            if subtree_root.left.is_none() {
                return DeleteResult {
                    new_root: Some(subtree_root),
                    removed_entry: None,
                };
            }
            if !Self::is_red(subtree_root.left.as_deref())
                && !subtree_root
                    .left
                    .as_deref()
                    .is_some_and(|left| Self::is_red(left.left.as_deref()))
            {
                subtree_root = Self::move_red_left(subtree_root);
            }

            let left = subtree_root
                .left
                .take()
                .expect("delete_at requires left child");
            let result = Self::delete_at(left, key);
            subtree_root.left = result.new_root;
            removed_entry = result.removed_entry;
        } else {
            if Self::is_red(subtree_root.left.as_deref()) {
                subtree_root = Self::rotate_right(subtree_root);
            }

            if key == subtree_root.key && subtree_root.right.is_none() {
                return DeleteResult {
                    new_root: subtree_root.left.take(),
                    removed_entry: Some((subtree_root.value, subtree_root)),
                };
            }

            if subtree_root.right.is_none() {
                return DeleteResult {
                    new_root: Some(Self::balance(subtree_root, BalanceMode::Delete)),
                    removed_entry: None,
                };
            }
            if !Self::is_red(subtree_root.right.as_deref())
                && !subtree_root
                    .right
                    .as_deref()
                    .is_some_and(|right| Self::is_red(right.left.as_deref()))
            {
                subtree_root = Self::move_red_right(subtree_root);
            }

            if key == subtree_root.key {
                let removed_value = subtree_root.value;
                let right = subtree_root
                    .right
                    .take()
                    .expect("delete_at requires right child");
                let DeleteMinResult {
                    new_root,
                    removed_node: successor,
                } = Self::delete_min_at(right);
                subtree_root.key = successor.key;
                subtree_root.value = successor.value;
                subtree_root.right = new_root;
                removed_entry = Some((removed_value, successor));
            } else {
                let right = subtree_root
                    .right
                    .take()
                    .expect("delete_at requires right child");
                let result = Self::delete_at(right, key);
                subtree_root.right = result.new_root;
                removed_entry = result.removed_entry;
            }
        }

        DeleteResult {
            new_root: Some(Self::balance(subtree_root, BalanceMode::Delete)),
            removed_entry,
        }
    }
}


impl<
        P: Pager,
        K: Ord + Copy + 'static,
        V: Copy + 'static,
        const ALLOW_DUPLICATE_KEYS: bool,
    > RedBlackTree<P, K, V, ALLOW_DUPLICATE_KEYS>
{
    /// Creates a tree, returning pager allocation or mapping failures.
    ///
    /// # Errors
    /// Returns an error if the pager cannot allocate or map the initial node page.
    pub fn new(pager: P) -> Result<Self, ErrCode> {
        let phys_page = pager.allocate_physical()?;
        let mut tree = Self {
            root: None,
            allocator: NodeAllocator::new(pager),
        };
        tree.allocator
            .use_page(phys_page, core::mem::size_of::<Self>())?;
        Ok(tree)
    }

    /// Inserts a key/value pair, replacing an existing value when duplicates are disabled.
    ///
    /// # Errors
    /// Returns an error if allocating a new node fails. The tree is unchanged on failure.
    pub fn insert(&mut self, key: K, value: V) -> Result<(), ErrCode> {
        Self::insert_at(&mut self.root, &mut self.allocator, key, value)?;
        if let Some(root) = self.root.as_deref_mut() {
            root.colour = Colour::Black;
        }
        Ok(())
    }

    fn insert_at(
        subtree: &mut Option<&'static mut RedBlackNode<K, V>>,
        allocator: &mut NodeAllocator<P, RedBlackNode<K, V>>,
        key: K,
        value: V,
    ) -> Result<(), ErrCode> {
        if subtree.is_none() {
            let node = allocator.allocate()?;
            node.key = key;
            node.value = value;
            node.colour = Colour::Red;
            node.left = None;
            node.right = None;
            *subtree = Some(node);
            return Ok(());
        }

        {
            let subtree_root = subtree
                .as_deref_mut()
                .expect("subtree was checked as non-empty");
            match key.cmp(&subtree_root.key) {
                Ordering::Less => {
                    Self::insert_at(&mut subtree_root.left, allocator, key, value)?;
                }
                Ordering::Greater => {
                    Self::insert_at(&mut subtree_root.right, allocator, key, value)?;
                }
                Ordering::Equal if ALLOW_DUPLICATE_KEYS => {
                    Self::insert_at(&mut subtree_root.right, allocator, key, value)?;
                }
                Ordering::Equal => {
                    subtree_root.value = value;
                    return Ok(());
                }
            }
        }

        let subtree_root = subtree
            .take()
            .expect("subtree root remains present after insertion");
        *subtree = Some(RedBlackNode::balance(
            subtree_root,
            BalanceMode::Insert,
        ));
        Ok(())
    }

    pub fn get(&self, key: &K) -> Option<&V> {
        let mut current = self.root.as_deref();
        while let Some(node) = current {
            match key.cmp(&node.key) {
                Ordering::Less => current = node.left.as_deref(),
                Ordering::Greater => current = node.right.as_deref(),
                Ordering::Equal => return Some(&node.value),
            }
        }
        None
    }

    pub fn iter(&self) -> Iter<'_, K, V> {
        Iter::new(self.root.as_deref())
    }

    pub fn peek_front(&self) -> Option<(K, V)> {
        let mut current = self.root.as_deref();
        while let Some(node) = current {
            match node.left.as_deref() {
                Some(left) => current = Some(left),
                None => return Some((node.key, node.value)),
            }
        }
        None
    }

    fn take_root_for_delete(&mut self) -> Option<&'static mut RedBlackNode<K, V>> {
        let root = self.root.take()?;
        if !RedBlackNode::is_red(root.left.as_deref())
            && !RedBlackNode::is_red(root.right.as_deref())
        {
            root.colour = Colour::Red;
        }
        Some(root)
    }

    fn restore_root_after_delete(
        &mut self,
        mut new_root: Option<&'static mut RedBlackNode<K, V>>,
    ) {
        if let Some(root) = new_root.as_deref_mut() {
            root.colour = Colour::Black;
        }
        self.root = new_root;
    }

    pub fn remove(&mut self, key: &K) -> Result<Option<V>, ErrCode> {
        let Some(root) = self.take_root_for_delete() else {
            return Ok(None);
        };

        let DeleteResult {
            new_root,
            removed_entry,
        } = RedBlackNode::delete_at(root, *key);
        self.restore_root_after_delete(new_root);

        let Some((value, removed_node)) = removed_entry else {
            return Ok(None);
        };
        self.allocator.free(removed_node)?;
        Ok(Some(value))
    }
}

impl<P: Pager, K: Ord + Copy + 'static, V: Copy + 'static>
    RedBlackTree<P, K, V, true>
{
    pub fn pop_front(&mut self) -> Result<(K, V), ErrCode> {
        let Some(root) = self.take_root_for_delete() else {
            return Err(ErrCode::OutOfBounds);
        };

        let DeleteMinResult {
            new_root,
            removed_node,
        } = RedBlackNode::delete_min_at(root);
        self.restore_root_after_delete(new_root);

        let key = removed_node.key;
        let value = removed_node.value;
        self.allocator.free(removed_node)?;
        Ok((key, value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pager::test_helpers::TestPager;
    use crate::pager::{MockPager, PhysicalAddress, VirtualAddress};
    use std::boxed::Box;
    use std::collections::BTreeMap;
    use std::vec;
    use std::vec::Vec;

    static KEY_COMPARISONS: core::sync::atomic::AtomicUsize =
        core::sync::atomic::AtomicUsize::new(0);

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    struct CountedKey(i32);

    impl Ord for CountedKey {
        fn cmp(&self, other: &Self) -> Ordering {
            KEY_COMPARISONS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            self.0.cmp(&other.0)
        }
    }

    impl PartialOrd for CountedKey {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    fn test_pager() -> (TestPager, Box<[u8; 4096]>) {
        let mut pager = TestPager::new();
        let page = Box::new([0u8; 4096]);
        let virtual_address = VirtualAddress(page.as_ptr() as usize as crate::Address);
        pager.allow_allocate_physical(PhysicalAddress(0x1000));
        pager.add_mapping(PhysicalAddress(0x1000), virtual_address);
        pager.allow_get_virtual_address();
        pager.allow_get_physical_address();
        (pager, page)
    }

    fn assert_invariants<const ALLOW_DUPLICATE_KEYS: bool>(
        tree: &RedBlackTree<&MockPager, i32, i32, ALLOW_DUPLICATE_KEYS>,
        expected: &BTreeMap<i32, Vec<i32>>,
    ) {
        fn check_subtree(
            node: Option<&RedBlackNode<i32, i32>>,
            lower_bound: Option<i32>,
            upper_bound: Option<i32>,
            allow_duplicates: bool,
        ) -> usize {
            let Some(node) = node else {
                return 1;
            };

            if let Some(lower_bound) = lower_bound {
                assert!(
                    if allow_duplicates {
                        node.key >= lower_bound
                    } else {
                        node.key > lower_bound
                    }
                );
            }
            if let Some(upper_bound) = upper_bound {
                assert!(
                    if allow_duplicates {
                        node.key <= upper_bound
                    } else {
                        node.key < upper_bound
                    }
                );
            }

            let left = node.left.as_deref();
            let right = node.right.as_deref();
            assert!(!RedBlackNode::is_red(right), "red links must lean left");
            if node.colour == Colour::Red {
                assert!(!RedBlackNode::is_red(left));
                assert!(!RedBlackNode::is_red(right));
            }

            let left_black_height =
                check_subtree(left, lower_bound, Some(node.key), allow_duplicates);
            let right_black_height =
                check_subtree(right, Some(node.key), upper_bound, allow_duplicates);
            assert_eq!(left_black_height, right_black_height);
            left_black_height + usize::from(node.colour == Colour::Black)
        }

        if let Some(root) = tree.root.as_deref() {
            assert_eq!(root.colour, Colour::Black);
        }
        check_subtree(tree.root.as_deref(), None, None, ALLOW_DUPLICATE_KEYS);

        let mut actual = BTreeMap::<i32, Vec<i32>>::new();
        let mut iterated_keys = Vec::new();
        for (key, value) in tree {
            actual.entry(*key).or_default().push(*value);
            iterated_keys.push(*key);
        }
        for values in actual.values_mut() {
            values.sort_unstable();
        }
        let mut expected = expected.clone();
        for values in expected.values_mut() {
            values.sort_unstable();
        }
        assert!(iterated_keys.windows(2).all(|pair| pair[0] <= pair[1]));
        assert_eq!(actual, expected);
    }

    fn exercise_insert_remove<const ALLOW_DUPLICATE_KEYS: bool>(
        tree: &mut RedBlackTree<&MockPager, i32, i32, ALLOW_DUPLICATE_KEYS>,
    ) {
        let mut expected = BTreeMap::<i32, Vec<i32>>::new();
        let mut state = 0x1234_5678u32;

        for step in 0..120 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let key = (state % 17) as i32 - 8;

            if step % 4 == 0 {
                let removed = tree.remove(&key).unwrap();
                match (expected.get_mut(&key), removed) {
                    (Some(values), Some(value)) => {
                        let index = values
                            .iter()
                            .position(|expected_value| *expected_value == value)
                            .expect("removed value must be present in the reference map");
                        values.remove(index);
                    }
                    (None, None) => {}
                    _ => panic!("tree removal disagrees with reference map"),
                }
                if expected.get(&key).is_some_and(Vec::is_empty) {
                    expected.remove(&key);
                }
            } else {
                let value = step;
                tree.insert(key, value).unwrap();
                if ALLOW_DUPLICATE_KEYS {
                    expected.entry(key).or_default().push(value);
                } else {
                    expected.insert(key, vec![value]);
                }
            }

            assert_invariants(tree, &expected);
        }
    }

    #[test]
    fn unique_insertions_and_deletions_preserve_invariants() {
        let (pager, _page) = test_pager();
        let mut tree = RedBlackTree::<_, i32, i32>::new(pager.get_mock()).unwrap();
        exercise_insert_remove(&mut tree);
    }

    #[test]
    fn duplicate_insertions_deletions_and_pop_preserve_invariants() {
        let (pager, _page) = test_pager();
        let mut tree = RedBlackTree::<_, i32, i32, true>::new(pager.get_mock()).unwrap();
        let mut expected = BTreeMap::<i32, Vec<i32>>::new();
        let mut state = 0x8765_4321u32;

        for step in 0..120 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let key = (state % 17) as i32 - 8;

            if step % 4 == 0 {
                let removed = tree.remove(&key).unwrap();
                match (expected.get_mut(&key), removed) {
                    (Some(values), Some(value)) => {
                        let index = values
                            .iter()
                            .position(|expected_value| *expected_value == value)
                            .expect("removed value must be present in the reference map");
                        values.remove(index);
                    }
                    (None, None) => {}
                    _ => panic!("tree removal disagrees with reference map"),
                }
                if expected.get(&key).is_some_and(Vec::is_empty) {
                    expected.remove(&key);
                }
            } else {
                tree.insert(key, step).unwrap();
                expected.entry(key).or_default().push(step);
            }

            assert_invariants(&tree, &expected);
        }

        while let Some((&minimum_key, _)) = expected.first_key_value() {
            let (key, value) = tree.pop_front().unwrap();
            assert_eq!(key, minimum_key);
            let values = expected.get_mut(&key).unwrap();
            let index = values
                .iter()
                .position(|expected_value| *expected_value == value)
                .expect("popped value must be present in the reference map");
            values.remove(index);
            if values.is_empty() {
                expected.remove(&key);
            }
            assert_invariants(&tree, &expected);
        }

        assert_eq!(tree.pop_front(), Err(ErrCode::OutOfBounds));
    }

    #[test]
    fn new_propagates_pager_allocation_errors() {
        let mut pager = MockPager::new();
        pager
            .expect_allocate_physical()
            .returning(|| Err(ErrCode::OutOfMemory));

        assert!(matches!(
            RedBlackTree::<_, i32, i32>::new(&pager),
            Err(ErrCode::OutOfMemory)
        ));
    }

    #[test]
    fn failed_insert_leaves_the_tree_unchanged() {
        let mut pager = MockPager::new();
        let mut allocation_calls = 0;
        pager
            .expect_allocate_physical()
            .times(2)
            .returning(move || {
                allocation_calls += 1;
                if allocation_calls == 1 {
                    Ok(PhysicalAddress(0x1000))
                } else {
                    Err(ErrCode::OutOfMemory)
                }
            });
        pager.expect_get_page_size().return_const(0usize);
        pager.expect_get_page_mask().return_const(0u64);
        pager
            .expect_kernel_address_space()
            .return_const(crate::pager::TestAddressSpace);
        pager
            .expect_get_virtual_address()
            .returning(|_, _, _| Ok(VirtualAddress(0x2000)));

        let mut tree = RedBlackTree::<_, i32, i32>::new(&pager).unwrap();
        assert_eq!(tree.insert(1, 10), Err(ErrCode::OutOfMemory));
        assert!(tree.iter().next().is_none());
    }

    #[test]
    fn inserting_a_missing_unique_key_compares_once_per_visited_node() {
        let (pager, _page) = test_pager();
        let mut tree = RedBlackTree::<_, CountedKey, i32>::new(pager.get_mock()).unwrap();
        for key in 0..31 {
            tree.insert(CountedKey(key), key).unwrap();
        }

        let key = CountedKey(100);
        let mut expected_comparisons = 0;
        let mut current = tree.root.as_deref();
        while let Some(node) = current {
            expected_comparisons += 1;
            current = if key.0 < node.key.0 {
                node.left.as_deref()
            } else {
                node.right.as_deref()
            };
        }

        KEY_COMPARISONS.store(0, core::sync::atomic::Ordering::Relaxed);
        tree.insert(key, 100).unwrap();

        assert_eq!(
            KEY_COMPARISONS.load(core::sync::atomic::Ordering::Relaxed),
            expected_comparisons
        );
    }
}