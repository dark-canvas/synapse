pub struct DisableGuard {
}

impl DisableGuard {
    pub fn new() -> Self {
        super::disable();
        DisableGuard{}
    }
}

impl Drop for DisableGuard {
    fn drop(&mut self) {
        super::enable();
    }
}