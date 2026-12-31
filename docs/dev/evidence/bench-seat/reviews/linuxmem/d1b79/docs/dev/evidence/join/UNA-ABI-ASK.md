# Six key names for una-abi (exec-join, r42)

**For approval:** append six names to the shared list of file labels, so that the labels UnaOS already writes on a home
folder it has set aside are spelled in one place and cannot drift apart. Nothing on a disk changes: the six are the
spellings in use today.

`una-abi` is a guarded file, so nothing was changed there. Lines to append at the very end of
`unaos/crates/una-abi/src/lib.rs`, after the `SYS_WIN_SET_TITLE` assert:

```rust

// =================================================================================================
// HELDHOME (LEDGER SR10305) — what a home folder that was set aside remembers. The spellings are on disks already.
// =================================================================================================
pub mod attr_keys_held {
    /// What every key below starts with.
    pub const PREFIX: &str = "una:held-";
    /// The name the folder had.
    pub const NAME: &str = "una:held-name";
    /// The owner row the seal replaced (`none` for a folder without one).
    pub const ROW: &str = "una:held-row";
    /// The account it belonged to.
    pub const UID: &str = "una:held-uid";
    /// The accounts store that account was in.
    pub const STORE: &str = "una:held-store";
    /// When it was set aside, unix seconds.
    pub const TIME: &str = "una:held-time";
}
```

It is a module of its own because `attr_keys` ends in the middle of the file; an addition at the tail moves no existing line.

After it is in, exec-join changes two of its own files to use the names, and `gate=attrkeys` goes from `new=7` to `new=0`:
`crates/kernel/src/fs/heldhome.rs` (the five `KEY_*` constants) and `libs/sys/pathauth_core/src/lib.rs` (the prefix in the
rule, the name in its test).
