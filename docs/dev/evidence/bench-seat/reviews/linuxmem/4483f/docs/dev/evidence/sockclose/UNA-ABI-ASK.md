# Lines asked of una-abi (a guarded crate; not edited here), LEDGER SR10747

`unaos/crates/una-abi/src/lib.rs`, beside `pub const ENODEV: i64 = -19;` (which `SYS_SOCKET` already answers for no network):

```rust
/// The machine has no socket left for programs (`SYS_SOCKET`, `SYS_ACCEPT`).
pub const ENFILE: i64 = -23;
/// The caller is at its own limit: its sockets, or its handle table.
pub const EMFILE: i64 = -24;
```

Until then the kernel answers these numbers from constants of its own, and a program must write them out.
