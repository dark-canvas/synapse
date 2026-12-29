pub trait Queue {
    type Type;
    
    fn dequeue(&mut self) -> Option<Self::Type>;
    fn enqueue(&mut self, handle: Self::Type);
}