use crate::pager::Pager;

use super::node_allocator::NodeAllocator;

use core::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Colour {
    Red,
    Black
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

    fn is_red( val: &Option<&'static mut RedBlackNode<K, V> > ) -> bool {
        if let Some(node) = val {
            return node.colour == Colour::Red;
        }
        false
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
        h.colour = Colour::Red;
        if let Some(ref mut left) = h.left {
            left.colour = Colour::Black;
        }
        if let Some(ref mut right) = h.right {
            right.colour = Colour::Black;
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

        // Fix LLRB invariants on the way up
        if RedBlackNode::is_red(&h.right) && !RedBlackNode::is_red(&h.left) {
            h = RedBlackNode::rotate_left(h);
        }
        if RedBlackNode::is_red(&h.left) && RedBlackNode::is_red(&h.left.as_ref().unwrap().left) {
            h = RedBlackNode::rotate_right(h);
        }
        if RedBlackNode::is_red(&h.left) && RedBlackNode::is_red(&h.right) {
            RedBlackNode::flip_colours(h);
        }

        h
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