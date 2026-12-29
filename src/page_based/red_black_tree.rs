use crate::errors::ErrCode;
use crate::pager::Pager;

use super::node_allocator::NodeAllocator;

use core::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Colour {
    Red,
    Black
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

    fn rotate_left(h: &'static mut RedBlackNode<K, V>) -> &'static mut RedBlackNode<K, V> {
        let mut x = h.right.take().expect("rotate_left requires right child");
        h.right = x.left.take();
        x.colour = h.colour;
        h.colour = Colour::Red;
        x.left = Some(h);
        x
    }

    fn rotate_right(h: &'static mut RedBlackNode<K, V>) -> &'static mut RedBlackNode<K, V> {
        let mut x = h.left.take().expect("rotate_right requires left child");
        h.left = x.right.take();
        x.colour = h.colour;
        h.colour = Colour::Red;
        x.right = Some(h);
        x
    }

    fn flip_colours(h: &mut RedBlackNode<K, V>) {
        h.colour = match h.colour {
            Colour::Red => Colour::Black,
            Colour::Black => Colour::Red,
        };
        if let Some(ref mut left) = h.left {
            left.colour = match left.colour {
                Colour::Red => Colour::Black,
                Colour::Black => Colour::Red,
            };
        }
        if let Some(ref mut right) = h.right {
            right.colour = match right.colour {
                Colour::Red => Colour::Black,
                Colour::Black => Colour::Red,
            };
        }
    }

    fn balance(
        mut h: &'static mut RedBlackNode<K, V>,
        mode: BalanceMode,
    ) -> &'static mut RedBlackNode<K, V> {
        if Self::is_red(h.right.as_deref())
            && (matches!(mode, BalanceMode::Delete)
                || !Self::is_red(h.left.as_deref()))
        {
            h = Self::rotate_left(h);
        }
        if Self::is_red(h.left.as_deref())
            && h.left.as_deref().is_some_and(|left| {
                Self::is_red(left.left.as_deref())
            })
        {
            h = Self::rotate_right(h);
        }
        if Self::is_red(h.left.as_deref()) && Self::is_red(h.right.as_deref()) {
            Self::flip_colours(h);
        }
        h
    }

    fn move_red_left(mut h: &'static mut RedBlackNode<K, V>) -> &'static mut RedBlackNode<K, V> {
        Self::flip_colours(h);
        if h.right.as_deref().is_some_and(|right| Self::is_red(right.left.as_deref())) {
            let right = h.right.take().expect("move_red_left requires right child");
            h.right = Some(Self::rotate_right(right));
            h = Self::rotate_left(h);
            Self::flip_colours(h);
        }
        h
    }

    fn move_red_right(mut h: &'static mut RedBlackNode<K, V>) -> &'static mut RedBlackNode<K, V> {
        Self::flip_colours(h);
        if h.left.as_deref().is_some_and(|left| Self::is_red(left.left.as_deref())) {
            h = Self::rotate_right(h);
            Self::flip_colours(h);
        }
        h
    }

    fn delete_min_at(
        mut h: &'static mut RedBlackNode<K, V>,
    ) -> (
        Option<&'static mut RedBlackNode<K, V>>,
        &'static mut RedBlackNode<K, V>,
    ) {
        if h.left.is_none() {
            return (h.right.take(), h);
        }

        if !Self::is_red(h.left.as_deref())
            && !h.left.as_deref().is_some_and(|left| Self::is_red(left.left.as_deref()))
        {
            h = Self::move_red_left(h);
        }

        let left = h.left.take().expect("delete_min_at requires left child");
        let (new_left, removed) = Self::delete_min_at(left);
        h.left = new_left;
        (Some(Self::balance(h, BalanceMode::Delete)), removed)
    }

    fn delete_at(
        mut h: &'static mut RedBlackNode<K, V>,
        key: K,
    ) -> (
        Option<&'static mut RedBlackNode<K, V>>,
        Option<(V, &'static mut RedBlackNode<K, V>)>,
    ) {
        let removed;
        if key < h.key {
            if h.left.is_none() {
                return (Some(h), None);
            }
            if !Self::is_red(h.left.as_deref())
                && !h.left.as_deref().is_some_and(|left| Self::is_red(left.left.as_deref()))
            {
                h = Self::move_red_left(h);
            }

            let left = h.left.take().expect("delete_at requires left child");
            let (new_left, found) = Self::delete_at(left, key);
            h.left = new_left;
            removed = found;
        } else {
            if Self::is_red(h.left.as_deref()) {
                h = Self::rotate_right(h);
            }

            if key == h.key && h.right.is_none() {
                return (h.left.take(), Some((h.value, h)));
            }

            if h.right.is_none() {
                return (Some(Self::balance(h, BalanceMode::Delete)), None);
            }
            if !Self::is_red(h.right.as_deref())
                && !h.right.as_deref().is_some_and(|right| Self::is_red(right.left.as_deref()))
            {
                h = Self::move_red_right(h);
            }

            if key == h.key {
                let removed_value = h.value;
                let right = h.right.take().expect("delete_at requires right child");
                let (new_right, successor) = Self::delete_min_at(right);
                h.key = successor.key;
                h.value = successor.value;
                h.right = new_right;
                removed = Some((removed_value, successor));
            } else {
                let right = h.right.take().expect("delete_at requires right child");
                let (new_right, found) = Self::delete_at(right, key);
                h.right = new_right;
                removed = found;
            }
        }

        (Some(Self::balance(h, BalanceMode::Delete)), removed)
    }
}


impl<
        P: Pager,
        K: Ord + Copy + 'static,
        V: Copy + 'static,
        const ALLOW_DUPLICATE_KEYS: bool,
    > RedBlackTree<P, K, V, ALLOW_DUPLICATE_KEYS>
{
    pub fn new(pager: P) -> Self {
        let phys_page = pager.allocate_physical().unwrap();
        let mut tree = Self {
            root: None,
            allocator: NodeAllocator::new(pager),
        };
        tree.allocator.use_page(phys_page, core::mem::size_of::<Self>()).unwrap();
        tree
    }

    fn new_node(&mut self, key: K, value: V, colour: Colour) -> &'static mut RedBlackNode<K, V> {
        let node = self.allocator.allocate().unwrap();
        node.key = key;
        node.value = value;
        node.colour = colour;
        node.left = None;
        node.right = None;
        node
    }

    pub fn insert(&mut self, key: K, value: V) {
        let old_root = self.root.take();
        let new_root = self.insert_at(old_root, key, value);
        new_root.colour = Colour::Black; // Root must always remain black
        self.root = Some(new_root);
    }

    fn insert_at(&mut self, node: Option<&'static mut RedBlackNode<K, V> >, key: K, value: V) -> &'static mut RedBlackNode<K, V> {
        let Some(mut h) = node else {
            // New nodes are always inserted with a red link
            return self.new_node(key, value, Colour::Red);
        };

        match key.cmp(&h.key) {
            Ordering::Less => h.left = Some(self.insert_at(h.left.take(), key, value)),
            Ordering::Greater => h.right = Some(self.insert_at(h.right.take(), key, value)),
            Ordering::Equal if ALLOW_DUPLICATE_KEYS => {
                h.right = Some(self.insert_at(h.right.take(), key, value));
            }
            Ordering::Equal => h.value = value,
        }

        RedBlackNode::balance(h, BalanceMode::Insert)
    }

    pub fn get(&self, key: &K) -> Option<&V> {
        let mut curr = &self.root;
        while let Some(node) = curr {
            match key.cmp(&node.key) {
                Ordering::Less => curr = &node.left,
                Ordering::Greater => curr = &node.right,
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

    pub fn remove(&mut self, key: &K) -> Result<Option<V>, ErrCode> {
        let Some(mut root) = self.root.take() else {
            return Ok(None);
        };
        if !RedBlackNode::is_red(root.left.as_deref())
            && !RedBlackNode::is_red(root.right.as_deref())
        {
            root.colour = Colour::Red;
        }

        let (mut new_root, removed) = RedBlackNode::delete_at(root, *key);
        if let Some(root) = new_root.as_deref_mut() {
            root.colour = Colour::Black;
        }
        self.root = new_root;

        let Some((value, removed_node)) = removed else {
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
        let Some(mut root) = self.root.take() else {
            return Err(ErrCode::OutOfBounds);
        };

        if !RedBlackNode::is_red(root.left.as_deref())
            && !RedBlackNode::is_red(root.right.as_deref())
        {
            root.colour = Colour::Red;
        }

        let (mut new_root, removed) = RedBlackNode::delete_min_at(root);
        if let Some(root) = new_root.as_deref_mut() {
            root.colour = Colour::Black;
        }
        self.root = new_root;

        let key = removed.key;
        let value = removed.value;
        self.allocator.free(removed)?;
        Ok((key, value))
    }
}