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
}

impl<P: Pager, K: Ord + Copy + 'static, V: Copy + 'static>
    RedBlackTree<P, K, V, true>
{
    fn move_red_left(mut h: &'static mut RedBlackNode<K, V>) -> &'static mut RedBlackNode<K, V> {
        RedBlackNode::flip_colours(h);
        if h.right.as_deref().is_some_and(|right| {
            RedBlackNode::is_red(right.left.as_deref())
        }) {
            let right = h.right.take().expect("move_red_left requires right child");
            h.right = Some(RedBlackNode::rotate_right(right));
            h = RedBlackNode::rotate_left(h);
            RedBlackNode::flip_colours(h);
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

        if !RedBlackNode::is_red(h.left.as_deref())
            && !h.left.as_deref().is_some_and(|left| {
                RedBlackNode::is_red(left.left.as_deref())
            })
        {
            h = Self::move_red_left(h);
        }

        let left = h.left.take().expect("delete_min_at requires left child");
        let (new_left, removed) = Self::delete_min_at(left);
        h.left = new_left;
        (Some(RedBlackNode::balance(h, BalanceMode::Delete)), removed)
    }

    pub fn pop_front(&mut self) -> Result<(K, V), ErrCode> {
        let Some(mut root) = self.root.take() else {
            return Err(ErrCode::OutOfBounds);
        };

        if !RedBlackNode::is_red(root.left.as_deref())
            && !RedBlackNode::is_red(root.right.as_deref())
        {
            root.colour = Colour::Red;
        }

        let (mut new_root, removed) = Self::delete_min_at(root);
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