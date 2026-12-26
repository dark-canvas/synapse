/// This is an implementation of a separate memory address space.
/// There currently are no trait methods on it, so the concrete, architecture 
/// specific implementation is expected to contain anything required to 
/// define an address space (eg. a pointer to a top level page table).
pub trait AddressSpace {

}