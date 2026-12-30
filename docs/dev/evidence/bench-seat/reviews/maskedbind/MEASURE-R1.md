MEASURE: PASS WITH CONDITIONS

Measured: `exec/scratch/maskedbind/DESIGN.md`, against `exec/stackfix` at `22dd6f347` (tree clean).
Read only. Nothing was built, booted or edited in the repo. I disassembled ELFs already on disk.
Paths are under `unaos/crates/kernel/src/` unless they start with `libs/` or `crates/`.

The main idea holds as I read it: reload in place, and refuse a masked bind. The conditions are about the
edges: which word `/` gets, what counts as "busy", three figures, and a fixture that can miss.

## Conditions

### Before commit 3 (the refusal)

**1. The census of `with_unafs` callers is a required first step, not advice.** The design lists three harms.
I found these as well. My own list is a text search plus reading, not a full census.

| Site | What a refusal does there |
|---|---|
| `fs/bootdisk.rs:1292` (`unafs_state`, AHCI and NVMe arms) | See condition 2. `/` becomes FAT |
| `fs/bootdisk.rs:3126` (`keyheld_unafs`) | See condition 3. The word is kept until the unlock |
| `arch/aarch64/syscall.rs:9163`, `:22749`, `:22893` | `let _ = native_persist_create(..)`. The create succeeds and the owner row is lost. The file is public after the next boot |
| `arch/aarch64/syscall.rs:7388`, `:9517`, `:22898` | Same shape for grow and grants. Fixing `.unwrap_or(true)` changes nothing here, because the result is thrown away |
| `arch/aarch64/syscall.rs:9335`, `:9565` | Unlink and revoke answer `-EIO`, not `-EAGAIN`. They fail closed, but the errno is wrong for a passing refusal |
| `fs/unafs.rs:1232`, `:1293` | `native_acl_read` turns any error into "no row"; `native_acl_list` turns it into an empty list. The production caller I found is the boot rebuild (`syscall.rs:18036`), so this matters only if that ever runs masked and unbound |
| `prefs.rs:1287` (`store_mt`) | If `/` is absent or FAT for that one call, `STORE_KIND` latches 2 for the boot. Kind 2 builds the full table each time, so later answers are right but slower |

Smallest fix: the census as its own commit before commit 3. For the thrown-away results, print one line that
names the file when the persist fails.

**2. On x86 with an SSD or NVMe root, `/` can still become the FAT volume.** `unafs_state` (`:1292`) asks
`bind_root_on` first. If that says false, the code goes on to the disk the kernel came from. A USB stick with
no UnaFS answers `absent` at `:1294`, and `bind_root` (`:1515`) mounts FAT at `/`. The design adds `busy` only
at the last arm, so this path never reaches it. That breaks answer 5 (fail closed).
Smallest fix: when a root grant exists and its bind was refused, return `busy` there and then.
Same function: `locate_on(handle).is_err()` reads every error as `absent`, including a busy device. Only the
no-volume errors should mean `absent`.

**3. `busy` must never be held, and "key required" must not become `busy`.** While the root is locked,
`keyheld_unafs` stores the first word it gets and gives it to everyone until the unlock. A stored `busy` would
take `/` away for the whole login. Today that word gives FAT.
Smallest fix: do not store `busy`; when the standing verdict is "key required", keep today's word.

**4. The standing verdict must be cleared by every install, not only by `bind_mount`.** `kb_bind_root`
(`fs/unafs.rs:3603`) installs a mount without calling `bind_mount`. After an unlock, a later unbind would
answer "key required" from the old verdict. Smallest fix: clear the verdict and set the last handle wherever
`note_bound` is called.
Also, a standing `NoStorage` or `NoVolume` makes `native_acl_clear` answer "nothing to clear" for up to 2
seconds after a disk appears. Today the masked caller would have looked. An unlink in that window leaves a
stale owner row. Return `Busy` instead if the set of present disks changed since the verdict.

**5. A masked caller must not unbind either.** `bind_root_on` (`fs/unafs.rs:5103`) calls `force_remount()` when
another disk is bound. From a syscall that now means: drop the mount, then refuse. If the rebind lands on the
other disk again, every path call repeats it. Smallest fix: a masked caller there only asks for the rebind.

**6. Bound the refusal line and the rebind.**
- The design prints one line per refusal. A program that spins on `-EAGAIN` floods the serial port from a
  masked syscall. Print the first, then a count at most once a second.
- A rebind that ends in Busy lets the next refusal spawn another at once. Put a short gap between spawns.
- `REBIND_LIVE` is set by the caller, but the task records its own id later. If the task dies between those
  two points, nothing clears the flag and no syscall asks again. Let the flag expire after two
  `BIND_BOUND_MS` (1,500 ms each). `BIND_LIVE` has the same gap today.

**7. `-EAGAIN` needs its words fixed.** `errno_name` (`fs/attrsys.rs:36`) has no arm for it, so the log would
say `-EIO`. In midden, `errno_text` (`crates/user-midden/src/main.rs:245`) says "the loader refused: process
table or memory's limit". That would be untrue for a busy disk. See answer 2 below.

### Before commit 2 (the reload)

**8. Correct the stack figures, and give the reload a frame budget.** The design counts direct calls only. The
mount table reaches UnaFS through trait calls, so the deepest path is missing. I added those edges by method
name, on the same aarch64 ELF:

| aarch64, 32,768 B stack | Design | Measured here |
|---|---|---|
| Worst handler chain with no bind, plus the 816 B vector | 22,624 | 25,552 |
| Room left | 10,144 | 7,216 (the floor in the design is 6,144) |
| Reload under the deepest hold | "about 19 to 20 KB" | 10,624 + 10,960 + 816 = 22,400, plus the reload's own frames |

The deepest chain is `spawn_path_checked` -> `appres::sight` -> `MountTable::query`. Its hold starts at 10,624 B
and it uses 14,112 B below that. `load_committed` uses 10,960 B. So the reload is not a new worst on that chain
only if `mount_refresh` plus `reload` stay under **3,152 B**. That looks reachable: `txn_unwind`, which does
most of the same work, has a 736 B frame. Write the limit down and read it from the ELF at commit 2.
IRQ frames, other trait calls and closures are still not counted.

**9. The x86 figure can be read now, and the static number does not settle it.** The design says no x86 ELF with
UnaFS was on disk. `exec/readside` has one, from another branch (`892f9e637`, with one uncommitted change). In
it, `load_committed` is 22,880 B deep statically, on a 16 KiB stack. Most of that is the shared tail: SD to FAT
to USB rescue to print to compositor. Every UnaFS read has that tail today. Up to the block read, the reload
uses 2,064 B plus its own frames; a truncate uses about 6,500 B. So the reload adds no new worst if its own
frames stay under about 4 KB. A high-water reading from `test-zenbook` is owed before commit 2 lands.

### The fixture (commit 4)

**10. Leg 2: hold off `BIND_LIVE`, on both arches.** The Pi leg holds the latch and the x86 leg holds only the
rebind task. On x86 any other kernel task could then bind first, and the leg would fail at random. Setting
`BIND_LIVE` keeps every bind-task binder out, leaves the ticket free, and is what `bind_dead_run` (`:5011`)
already does. The masked probe still reaches the refusal, because that comes earlier in `prebind`.

**11. Leg 2 must be judged by the refusal counter, not by `first=-11`.** With mutation 2 on the Pi, the latch is
held, so the probe restarts 8 times and also gets Busy. `first` is `-11` either way. Only `refusals >= 1`, and
the masked bind after the release, turn it red. `unbound=refused` must come from the counter.

**12. Two counters do not count what the row says.** `BIND_GEN` rises only for binds on the task
(`fs/unafs.rs:4812`), so `rebinds=0` cannot see a bind on the caller. And once the masked arm is deleted,
nothing is left to raise `masked_binds`. Count both inside `bind_mount`: all binds, and binds with interrupts
masked and a current task.

With 10 to 12, a ring-3 probe can force the case on both arches. `SYS_STAT` goes `do_stat` -> `open_read` ->
`with_unafs`, and syscalls run masked on both. Mutation 1 goes red as designed, through `reloads=0`.

**13. Lanes.** `pi4-regression.spec` and `x86-zenbook.spec` are the right homes. `test-zenbook` carries UnaFS and
`wc`, has a native root, and types `tests unafs`. The row at `x86-default.spec:541` cannot fire, as the design
says: that ELF has no UnaFS code.

### Text to correct

**14.** Three statements are not true as written.
- Invariant 1, "a masked task never runs `bind_mount`": one with 64 KiB of room still would. Refuse on masked
  alone.
- Invariant 5, "a refused caller holds no ticket": a masked writer on x86 `wc` takes the ticket in
  `with_unafs_write` before it reaches `prebind`. It gives it back on return, so no harm follows.
- "No x86 ELF with UnaFS on disk": see condition 9.

## The reload, invariant by invariant

| Question | What I read |
|---|---|
| Is committed state always the right source? | Yes. Mount and `txn_unwind` both use `load_committed`. A discard or a Busy abort happens only with no root flip, or after a flip that is itself the committed state |
| Journal replay | There is none. The format is copy-on-write with two root slots; `read_active` picks one |
| Key and cipher | Kept in the device. Block 0 is read as plain text before the cipher at mount; the shared helper must read it the same way |
| Allocator | Rebuilt from the medium. Blocks from the dead transaction are free again, and no committed block pointed at them |
| Failed grow or migration | The superblock is taken into RAM only after its write (`libs/.../fs.rs:4625`, `:1168`). Reading block 0 again covers both |
| Split-write ticket | `unwinds + 1` makes a staged commit answer `Lost`, and `run` repeats the operation. Same result as today |
| Split reads in flight | The check compares the generation and the epoch in a later hold. The refresh comes first there and raises the epoch, so the plan is stale and is retried |
| Open handles | I found none that keep UnaFS state outside the hold. The native backend resolves the path each time |
| Versions and snapshots | `versioning` is kept and `rocompat` is taken from the root. The snapshot index and reclaim queue are files, read when needed |
| Window between "stale" and the reload | Closed. Only `with_unafs_attempt` runs a closure on the mount. The other `MOUNT` users look at the handle, or install, drop or leak it |

`mount_unbound` and `mount_state` will call a stale mount "bound". That is right for this design.

## The seat's answers

1. **`-EAGAIN`: yes**, with conditions 1 and 7. The ACL paths will still say `-EIO`.
2. **Yes, a refusal can reach a person with no retry.** A program started by path from midden is one attempt and
   one printed error. Lumen's move to trash stops at the first error that is not "exists". The font loaders
   treat any error as "absent" and use the small built-in font until the program restarts. All of this happens
   with `-EIO` today, and it should be rare.
   Sentence: **"The disk is busy. Try again."** In midden, `-EAGAIN` from a launch also means a full process
   table or no memory, so the line there should be: **"EAGAIN (busy: the disk, the process table or memory. Try again)"**.
3. **Measure masked reload on metal first: yes.** Nothing I read gives a time for a real card.
4. **Skipping the drain: yes. Delayed, not lost.** The queue is on disk and still holds its blocks. The next
   mount or the next snapshot drop drains it. The cost is that the space stays used, possibly until reboot, so
   a nearly full disk can say "full" sooner.
5. **`/` absent, never FAT: yes, but the design does not yet do it everywhere.** See conditions 2 and 3.
   `el0_resolve` is safe with `/` absent: a relative name gives the same answer as with a native `/`.
6. **Guard pages as a separate job: yes.** With 7,216 B left rather than 10,144, it is worth more than the
   design suggests.

## The other questions

- **`-EAGAIN` storm on QEMU raspi4b.** A spinning program holds its own core. The rebind task is unpinned and
  can be stolen by another core, and the raspi4b machine has 4. It is stuck only if every core is held by a program that
  never yields, and that already stops all kernel tasks there today. Condition 6 covers the flood.
- **Rebind task dies.** `bind_release_dead` is called on both arches at this commit. The gap is in condition 6.
- **Two cores.** One `REBIND_LIVE`, one latch or ticket, and a mount already in place wins. I found no double bind.
- **Argon2.** The design is right: it is on no bind path. My 41,808 B in the earlier review counted it.
- **A simpler design?** Refusal and rebind alone would turn every discard and every failed write into a refusal
  for the next syscall, and would hit every site in condition 1 far more often. Moving frames to the heap still
  leaves a masked bind. The reload earns its place. Nothing should be cut.
- **Guarded files.** None needed, as I read it.

## What I did not check

- No run and no build. Every stack figure is static.
- The trait-call edges were matched by method name. Closures and other indirect calls are missing.
- The x86 ELF is from another branch, not this tree.
- Not every `with_unafs` caller: see condition 1. The x86 Linux ABI file calls were not read.
- The locks held at each refusal site.
- The kill rule for the read arm with interrupts on, during a reload. The design gives this to the executor.
- What `LAWS.md`, `PLAYBOOK.md` and `RULINGS.md` require of this work.
- The size of section 10 (guard pages), and the first-bind order on Orin and virt.
- Whether a real card has ever produced a Busy abort.
