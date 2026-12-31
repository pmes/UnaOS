pub struct VirtAddr(pub u64);
impl VirtAddr { pub fn new_truncate(v: u64) -> Self { VirtAddr(v) } }
pub mod instructions { pub mod interrupts { pub fn without_interrupts<R>(f: impl FnOnce() -> R) -> R { f() } } pub mod tlb { pub fn flush(_: crate::VirtAddr) {} } }
