use core::fmt::Debug;

pub trait TaskHandle : Copy + Debug + PartialEq {
    fn is_null(&self) -> bool;
    fn set_null(&mut self);
}