MEASURE: PASS

Nothing still blocks. Every remaining defect has a stated correction an executor can carry, and each is either seen in a number the first run prints or is a few lines with an exact shape. Measured read-only at 5613f4bcf (code identical to 3b06dbf7f), with seat decisions A, B, S-6 and S-9 applied. Conditions, most severe first:

1. **Item 4 — SYS_QUERY is still sized by stored data (round 3's open point S-4, now read; the answer is "not bounded").**
   - UnaFS `query` (unafs/src/fs.rs:3610) calls `query_matches` (unafs/src/fs.rs, below `query`). That builds `Vec<(Inode, f32)>` of EVERY match, infallibly, before the kernel's `VfsBackend::query` (vfs.rs:2170) or any visitor sees one.
   - On a volume without parent pointers (v3-v5), `path_map()` also builds the whole name tree, whatever the match count.
   - A program can tag tens of thousands of its own files through `SYS_ATTR_SET` and then query for them. On the Pi that is MiBs to tens of MiB of heap, so the halt.
   - Correction: add `query_limited(expr, limit)` in unafs. It stops collecting at `limit` hits, where `limit` = `min(cap, ATTR_OUT_MAX)` / the shortest possible hit line; its results use `try_reserve`, refused as -ENOMEM.
   - D3's `query_visit` must call it. Say `[mem] REFUSED what=query` when the cap is reached.
   - Add a leg (h) beside (g): a test backend yields 100k hits, and the heap high-water must rise by less than 2 × cap + 64 KiB.
   - D2 (attributes are bounded by the codec's 4 MiB record, codec.rs:92) and D4 are right as designed.

2. **Item 7 — `kdf_take`'s single waiter leaks if the waiting task is killed.**
   - Calling `yield_now` inside a syscall on aarch64 is legal: `SYS_YIELD` (syscall.rs:7450-7456) and the poll loops (:6395-6412) already do it. But `yield_now` runs `kill_check_current()` (aarch64 sched.rs:4470-4475), and a killed task never returns.
   - A waiter killed there leaves `KDF_WAITER` set forever. Every later `SYS_KDF` then gets -EBUSY, and the kernel's login / unlock / rekey callers, which "loop on EBUSY and never give up", spin for the rest of the boot. That is a hang at the login screen.
   - Correction: make the waiter word the waiter's task id, not a bool. `kdf_take` clears it whenever that task is no longer alive. Alternatively, clear it from the release path the kill runs (`crate::sync::release_task`'s hook).
   - Also: the kernel's own callers must run on a scheduled task. Outside one, `yield_now` does nothing and a same-core holder deadlocks it. Name the task `ring_login` runs on.

3. **Item 3 — leg (e) cannot run as written.** `CapOn::Heap` covers sbrk asks too. With `cap_next(64 KiB)` the fixture cannot `SYS_SBRK` the 1 MiB buffer it reads into, so the `SYS_READ` returns -EFAULT through `user_range_ok` (`sys_read`, syscall.rs:9196-9198), not a short read.
   - Correction: add a third kind, `CapOn::Read` (read and write staging asks only), and use it in leg (e).
   - The first run's `read=fail` shows the problem either way.

4. **Item 3 — the other legs.**

   | leg | named mutation | goes red? | halts the lane? |
   |---|---|---|---|
   | (a) cap | drop the cap term | yes | no |
   | (b) global | drop the global term | yes | no (frames lanes) |
   | (c) second program | drop the global term | yes | no |
   | (f) exit status | drop the `EXIT_OOM` read, or restore round 2's inference | yes | no |
   | (g) listing | route back through `list_as` | yes | no |
   | (d) KDF charge | drop the charge | only if the heap can hold m; see below | possibly |

   - **(b)/(c) arithmetic:** with `pool_limit_next`, `f_eff = min(f, bytes − H − P)` and the term subtracts H + P again. That models a pool of `bytes`, so A stops at (16 MiB − K)/2, as the PASS condition says.
   - **(b)/(c) condition:** the virtual pool is global. Any other ring-3 program alive during tests-at-boot (a pre-login Principia or Holocron fulfiller, bus_route.rs:783) shares it. Arm it at `16 MiB + H_at_arm`, or the legs are red unmutated.
   - **(d) condition:**
     - Use a fixed `m` = `KDF_M_KIB_MIN` (19 MiB) with `pool_limit_next(Heap, 19 MiB)`, not `max(19 MiB, heap_free × 3/4)`.
     - The current formula's mutation leaves the aarch64 kernel about 7 MiB of heap for the whole Argon2 run; any burst in that window halts the lane.
     - And where the heap cannot hold `m`, the mutation's `try_reserve` fails, no key comes back, and the leg stays green under its mutation.

5. **Item 5 — "closed by memory" still misattributes; corrections are cheap.**
   - **The ring-3 flag is set at the wrong moment.** `LAST_GROW_REFUSED` is set on a refused grow and cleared only by a later granted grow. A size-class heap rarely grows again, so the flag is sticky: a handled `try_reserve` failure (Aether's or Stria's `read_open`) followed by an unrelated panic exits `EXIT_OOM`.
     - Correction: set the flag when the heap's `alloc` returns null; clear it on the next non-null `alloc`.
   - **The kernel trusts the status alone, so a program can fake the card** by exiting 0x0C. Correction: oom only when status == `EXIT_OOM` AND the slot has an open refusal burst.
   - **The per-slot `REFUSED_RET` mixes threads.** "One thread per slot today" is wrong: `SYS_THREAD_SPAWN` (aarch64 syscall.rs:11020) and x86's ELF-2 siblings share a slot. One thread's fault can be blamed on another thread's refusal, and one thread's syscall can clear another's flag. Correction: keep the flag per task.
   - **0x0C collides with nothing:** `EXIT_STATUS_K2` 0x82 and `EXIT_STATUS_MIDDEN` 0xB5 (una-abi:672-674); the kernel's own statuses are `i32::MIN` and `i32::MIN + 1`; no ring-3 crate exits 12.

6. **Items 1-2 and S-6 — the frames KDF run is sound; the S-6 premise is slightly off.**
   - The login-time growth before `after_login` is placed right: users.rs:896 runs `ring_login` and then `after_login`.
   - "No app holds frames at the login screen" is not strictly true. Pre-login Principia/Holocron fulfillers may be alive until `end_prelogin_fulfillers` runs at login (bus_route.rs:783). A program whose kill was not confirmed at logout (PORPHANED) keeps its slot.
   - Both hold a few MiB of split granules. A run of 10-32 contiguous granules is still available in practice on any pool of hundreds of MiB, and the refusal is said if it is not.
   - Condition: return the run and take it again inside logout's tail, right after `arch_session_logout` (users.rs:998), before the login screen accepts input. Not "at the login screen".
   - The 64 MiB ring opens on every board with a frames pool, as the round 3 table says.
   - The on-glass words go through `notify::post_full`; whether the login and lock screens draw toasts is still unread (round 3's S-2). Condition: put the words on the login/lock surface's own status line too.
   - Round 3's §S2 dropped "kernel-reserve" wording; good.

7. **Item 6 — the files.rs before/after (vein_ring3/src/files.rs:150-159 and the `Files::Path` arm at :129) is correct.** A short count keeps looping; a later -errno returns the error. The served short read no longer prints a refusal or posts a card (§S6).

8. **Foreign backends (round 3's open point S-5) are not bounded by the heap.** The default `list_window` body calls `read_dir_kinds`, which builds the whole directory. exFAT allows directories up to 256 MiB, so a crafted removable medium listed by a ring-3 program is a halt.
   - Correction: the default body charges `ask(Heap, <the directory's on-disk size> × 3, What::List)` before reading, or exFAT gets the same streaming override as FAT. PTP's size was not read.

9. **una-abi (guarded): the exact added lines, 12 lines of code plus 2 blank separators.**
   - The assert in the design must change. Commit M lands BEFORE BIGWIN's C2, so `SYS_WIN_RESURFACE` does not exist yet and the design's `assert!(SYS_MEM_ROOM == SYS_WIN_RESURFACE + 1)` does not compile.
   - The lines, appended after the current last line (the `BUS_VERB_R3PREF_UNSET` assert):
     ```
     /// MEMROOM: `SYS_MEM_ROOM(which) -> bytes >= 0 / -EINVAL` — the bytes the caller may still take NOW, rounded down to 1 MiB:
     /// `which` = MEM_ROOM_HEAP (its SYS_SBRK) or MEM_ROOM_SURFACE (a new window surface). The lesser of what its window has left and
     /// what all programs together may still take; a snapshot (a later ask can still answer ENOMEM). The caller's own room only.
     pub const SYS_MEM_ROOM: u64 = 79; // after SYS_AUDIO_POS (76); 77 and 78 are BIGWIN's CREATE2 / RESURFACE
     pub const MEM_ROOM_HEAP: u64 = 0;
     pub const MEM_ROOM_SURFACE: u64 = 1;
     const _: () = assert!(SYS_MEM_ROOM == SYS_AUDIO_POS + 3);
     /// MEMROOM: the `SYS_EXIT` status a ring-3 program uses when it ends because an allocation failed (its heap could not grow).
     /// The kernel reads it as "closed by memory" only when the program's last ask was refused; any other status is an ordinary
     /// exit. 12 = ENOMEM's magnitude.
     pub const EXIT_OOM: u64 = 0x0C;
     const _: () = assert!(EXIT_OOM != EXIT_STATUS_K2 && EXIT_OOM != EXIT_STATUS_MIDDEN);
     ```
   - BIGWIN's C2 adds its 77/78 between and may then tighten the assert. No other una-abi line is touched; I found no table of syscall numbers that a gap would break.

10. **Landing order (decision B) is workable**: BIGWIN F1 with the Pi discovery and the fuller exclusion list (S-9), then M.
    - QEMU raspi4b answers tag 0x00010005 with its first GiB.
    - Confirm the mailbox driver is up before `frames::init`, and that the exclusion of `[0, 96 MiB)` plus the `L2_USER` block (boot.rs:285-293) is applied before the first ring-3 spawn.
    - Still on the 48 MiB heap after M: the kernel and desktop; slot records (Pi ~1.3 MiB each, including the legacy verb-29 surfaces); wm rows; thread kernel stacks; the transient charged asks (launcher copy, read/write staging, non-fulfiller `SYS_KDF`); bus mailboxes; the class-B sites.
    - wincap's limits are unchanged, since the KDF buffer is a frames run.
    - Under frames-none: program pages, plus the KDF's `m` held back in K.

11. **`SYS_MEM_ROOM` = 79** is acceptable as coarsened: the caller's own room, rounded down to 1 MiB, cached per tick. It still shows another program's 1 MiB-scale activity over time. Say so in the round-3 §S9 doc or the sheet.

12. **Kernel line count:** round 3's §S11 total (~795 with §S13) matches my reading, file by file within ±10 each. Items 1, 2 and 4 above add about 10 kernel lines and about 15 in unafs `query_limited`, and leg (h) adds about 40 test lines. Outside the kernel crate, unafs grows by about 85 (`ls_visit` plus `query_limited`).

**Not read:** whether the login and lock screens draw toasts; PTP's directory bounds; UnaFS `expr_candidates`' own candidate set (a list of ids, 8 B per inode, sized by the volume; small relative to the hit set); x86 `ring3_fault_kill`'s exact site.

---

## From the round-2 measure: the Pi pool exclusions and the per-file table

**Pi pool exclusions and limits (round 2):**
- exclude the kernel image, `.bss` with the classic-window 2 MiB anchors, the 32-96 MiB heap region (boot.rs:1223-1230), the DTB blob, the armstub and spin table, and `/reserved-memory`;
- clip to the identity map's 0-3 GiB (boot.rs:285-296);
- confirm the mailbox driver is up before frames initialise;
- never hand a frame to DMA (`dma_bus` answers None outside the heap).

Seat decision S-9 takes the fuller list, which adds to the above the remapped `L2_USER` 2 MiB block (boot.rs:285-293), the VideoCore carve-out by tag 0x00010006 when it answers, and the firmware's framebuffer range if it falls inside ARM memory; it cuts the whole `[0, 96 MiB)`.

**Line count per file (round-2 scope, my estimate, not the design's):**

| file | lines |
|---|---|
| `usermem.rs` | ~220 new |
| `allocator.rs` | ~12 |
| `keyring.rs` (frames run sized from the header) | ~50 |
| aarch64 `syscall.rs` | ~65 |
| x86 `syscall.rs` | ~55 |
| aarch64 `xwin.rs` (budget + frames) | ~45 |
| x86 `memory.rs` | ~45 added, ~35 removed (APPFAULT block) |
| `elf.rs` | ~3 |
| `exceptions.rs` | ~1 |
| x86 `sched.rs` | ~4 |
| `linuxabi/vm.rs` | ~8 |
| `selfdiag.rs` / `vfs.rs` (listing) | ~10 |
| `textedit.rs` | ~2 |
| `lib.rs` | ~2 |

That is about 520 kernel lines for the round-2 scope, plus the test-only pool-limit hook (~8) and the larger tests (~280). BIGWIN's `frames.rs` and the Pi discovery are not counted here. Round 3's scope (listing paging, D2-D4, login notice, the KDF run) brings the total to the ~795 of condition 12.
