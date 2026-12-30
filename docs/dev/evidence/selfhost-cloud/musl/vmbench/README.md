# The maps of one rustc: the recording

`rustc-core-2026-10-26.stream.xz`: every `mmap`, `munmap` and `mprotect` of the musl rustc that builds `core`, in order.
473,200 bytes; unpacked 8,641,622 bytes, 426,185 lines, sha256 `7c3ea565681b2465d3bb45fd142c62e9f189279c5125f2dcaa8e96d45863d77d`.

**A line:** a letter, the address in hex without `0x`, the length in bytes, decimal, as it was passed (1,274 are no multiple of a page: round up).

| letter | call | lines |
|---|---|---|
| `m` | `mmap` that let the kernel choose; the address is the one Linux answered, a name for the later lines and not a wish | 213,112 |
| `u` | `munmap`, sometimes of a part of a map | 213,053 |
| `p` | `mprotect`, here always to read and write | 20 |

- The rights are not in the file. Of the `m` lines 212,737 are anonymous, private, read and write; 331 are `mremap`, written as a `u` and an `m`; 20 are `PROT_NONE` thread stacks, which a `p` opens in part; 19 are files, read only;
  the first 5 are `ldrun`'s own start-up. The replay takes all of them for read-write memory.
- Left out: 8 `MAP_FIXED` maps, and the rest of what `ldrun` does to load rustc.
- Nothing but these lines was in it: no path, no name, no environment. Nothing had to be taken out.

**Where from.** rustc 1.101.0-nightly (76456a688 2026-10-25), host x86_64-unknown-linux-musl, of the nightly 2026-10-26, under `ldrun`, recorded 2026-12-30 with strace 6.8 on Linux 6.18.44. The run is `abiprobe` of `tools/trace.sh 2026-10-26`: in
`unaos/crates/user-abiprobe`, `cargo build --offline --locked --release -Z json-target-spec --target unaos/x86_64-unknown-none.json`, two jobs; of its 11 rustcs the one with most maps, `--crate-name core`, `-C opt-level=s -C panic=abort`.

**Make it again** from a trace (`tools/trace.sh 2026-10-26` writes it, 91 MB, not kept here): the same bytes from the same trace; another run differs in addresses and a little in order.

    python3 -I tools/maps.py 2026-10-26-abiprobe.trace stream.txt

**Replay it** through the lines of this tree's `linuxabi/vm.rs` (`Vma`, `Vm`), cut out at each run:

    tools/vmbench.sh vmbench/rustc-core-2026-10-26.stream.xz

It times `gap` and `insert` for an `m`; for a `u` the look for a shared file map (`writeback`) and `remove`. One window, 0x100_4000_0000 to 0x17f_0000_0000, first fit from its start. No page, no fault, no CR3. Built with `-O`.

**What it says of this file**, three runs, Xeon at 2.10 GHz, load about 4 on 4 cores:

| | entries at the most | 213,112 `mmap` | 213,053 `munmap` | both |
|---|---|---|---|---|
| as `vm.rs` keeps them | 43,627 | 5.0, 5.2, 5.2 s | 4.4, 4.5, 4.6 s | 9.4 to 9.8 s |
| joined to a like neighbour (`insert_joined`) | 3,859 | under 0.05 s | 0.4, 0.4, 0.4 s | 0.4 s |

The figures given before (10.7 to 13.9 s, and 0.6 s) are the same file under more load. The time is the machine's; the entries are not. `munmap` stays the larger half when joined because `remove` still walks the whole list (`retain`).
