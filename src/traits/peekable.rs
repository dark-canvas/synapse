pub trait Peekable {
    type Type;

    fn peek(&self) -> Option<Self::Type>;
}