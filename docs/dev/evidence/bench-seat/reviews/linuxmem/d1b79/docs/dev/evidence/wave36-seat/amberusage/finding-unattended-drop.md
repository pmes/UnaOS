# Finding for the bench (R141 point 1): an unattended write on a full volume removes another file's kept version

Measured by executor amberusage at 99a98dab6 (exec-rmbp-amberusage), 2026-12-14, with a scratch probe crate that
path-depends on `unaos/libs/fs/unafs` at that sha (host, std, `MemDevice`). Not changed in this arc: unafs/src is the
bench's (held). The probe source is `probe1.rs` below; its output is `probe1.log.txt` in this directory.

## What happens

`write_data` -> `write_data_staged` (`unaos/libs/fs/unafs/src/fs.rs:2107`) runs its write inside `nospace_room`
(`fs.rs:2175`). On an autocommit, versioning mount, a write that finds the volume full (`NoSpace`) unwinds, drops the
OLDEST version anywhere (`version_drop_oldest`, versions.rs) in its own committed transaction and retries, up to
`RING_MAX` times. Nothing asks who the writer is: an appending fill by a job with no person at the controls spent a
version of a different file.

## The probe (8 MiB volume, 2048 blocks of 4096, versioning on)

1. `c` written with 4 blocks, then 2 blocks rewritten at offset 0: `c` keeps one version (`kept_blocks: 2`).
2. A new file `fill` appended one block at a time until `write_data` returned `Err(NoSpace)`.
3. Output: `fill stop NoSpace free=0` then `c versions=[] free=0` — `c`'s version is gone. The fill (not a person's
   save, not `c`) removed it.

With versioning switched OFF for the fill (probe2), `c` kept both its versions through the fill:
`filled free=0 versions=[VersionInfo { n: 0, seq: 2, .. kept_blocks: 1 }, VersionInfo { n: 1, seq: 1, .. kept_blocks: 2 }]`.

## Why it matters

R141: "(1) an unattended writer never removes kept versions: out of room, it stops and says the volume is full".
Today every writer on a versioned mount is treated as R138's person. The answer a person is asked with is
`usage_core::fullsave::full_save(.., Who::Person)`; an unattended job asks `usage_core::fit::fit(.., Who::Unattended)`
before it starts, which never offers a version.

## probe1.rs (the part that shows it)

```rust
let c = fs.create_file(d, "c".into()).unwrap();
fs.write_data(c, 0, &vec![5u8; 4 * BLOCK_SIZE as usize]).unwrap();
fs.write_data(c, 0, &vec![6u8; 2 * BLOCK_SIZE as usize]).unwrap(); // version kept=2
let g = fs.create_file(d, "fill".into()).unwrap();
let mut off = 0u64;
loop { match fs.write_data(g, off, &vec![7u8; BLOCK_SIZE as usize]) { Ok(()) => off += BLOCK_SIZE, Err(e) => { println!("fill stop {:?} free={}", e, fs.free_blocks()); break; } } }
println!("c versions={:?} free={}", fs.versions(c).unwrap(), fs.free_blocks());
```
