# File times finer than a second in UnaFS: an adversarial read

Tree read: e565e58a3 (the bench seat's `exec-selfhost`). Nothing in the tree was changed. Nothing was booted.

**RUN** = made to happen in a host test: 22 probes in `adv_probe.rs.txt` (its `Cargo.toml` beside it), output in
`adv_probe_run.txt`. The probes link the real `unafs` crate, built without its `std` feature, with a clock the probe sets. The
repository's own workspace was not resolved; a one-crate scratch workspace with the tree's lock was, offline. The probes
a07, c01, c02 and d01 show that something holds, and a12 what a copy tool does; every other passing probe shows a fault.
**READ** = by reading alone. All kernel files are READ: no kernel code was run here.

Short names: `fs.rs`, `inode.rs`, `root.rs`, `fsck.rs` are in `unaos/libs/fs/unafs/src/`; `kernel/` is `unaos/crates/kernel/src/`.
"The mark" is the volume's highest given time (R12a). "No room" is an inode whose record cannot take the 24-byte times trailer.
"Missed edit" means: a build tool compares two files' times, finds the edited source not newer than the output, and does not build.
T is the probe's zero second.

## Findings, worst first

### 1. Emptying a file that is already empty does not change its time (RUN for the crate, READ for the kernel)
A program opens an existing empty file for writing with "truncate" and closes it: `: > stamp` in a shell, `File::create("stamp")` in
a build script. Linux sets the file's time to now. Here nothing happens.
* `fs.rs:3986`: `truncate_data_once` returns at once when the new size equals the old one, before any stamp.
* The kernel stops even earlier: `kernel/arch/x86_64/linuxabi/sys.rs:394-399` (O_TRUNC) goes to the native `truncate`, which returns at
  `kernel/fs/vfs.rs:2071` when `size == ino.size`; `kernel/fs/vfs.rs:5918` is the same for an open object.
* Probe b05: 100 s later the empty file still has its first time.

Cost: a missed edit in an ordinary state, with no clock trouble, no full inode and no old build. Whatever depends on a stamp file kept
empty is not built again. If the stamp is the output, it is built every time. (`touch` uses `utimensat` and is not affected.) The early
return is probably older than the finer times; the promise of R7a rests on it all the same.
Missing check: a truncate asked for by an open must stamp even when the size does not change.

### 2. `touch` of a file without room moves its time back below files made before it (RUN; the kernel's caller READ)
`utimensat` with "now" takes a fresh stamp from the volume and hands it to `set_stamps` as if the program had chosen it
(`kernel/arch/x86_64/linuxabi/meta.rs:106-112`). For an inode without room, `set_stamps` cuts the part below the second
(`fs.rs:7274-7278`). Every other change of such a file is rounded UP (`fs.rs:3237-3248`).
* Probe a02: an output is written at T+10.2. The source, without room, is touched at T+10.9. Stored: T+10.0, older than the output.
  The edit is missed, though the volume itself gave the time.
* The record's change time is cut the same way (a02c), including when only the access time is set. It then need not move at all.
* The cut is also silent. The nanoseconds are zero before `write_inode` looks, so `note_no_room` (`fs.rs:3239-3242`) never runs: no
  log line, and `no_room_under` answers "no" (a02c), so the terminal warning tied to `statfs` does not come either.

R7a rule 4 says a change of such a file gets the next whole second; the cut is meant for times a PROGRAM set.
Missing check: tell "now" from a given time, and round the first.

### 3. Setting an attribute can move a file's contents time forward, past a later edit (RUN)
`set_attribute` should change only the record's change time (`fs.rs:5009`, `stamp_meta`). But when the new attribute takes the last
room, `write_inode` rounds ALL THREE times up to a whole second (`fs.rs:3244-3246`). The contents time goes with them.
* Probe a01: output written at T+0.3, source edited at T+0.5: a build is due. At T+30 somebody puts an attribute on the output. Its
  contents time becomes T+1.0, newer than the source. The edit is missed.
* The other way round, a source that gets an attribute looks changed, and is compiled again.
* Probe a01b: a time a program gave (T-5000.000000001) became T-4999. R7a says such times are "stored exactly as given, never raised".

The error is under one second, and needs about 3.6 KB of attributes, or less, see 11.
Missing check: only the times this change gives may be rounded up.

### 4. After one commit by an older UnaOS the order can be wrong, not only coarser (RUN; the older build was imitated)
An older build knows neither the trailer nor the mark. When it rewrites a file's inode the nanoseconds go. With any commit at all, the
new root sector has no mark. I imitated this by zeroing exactly those bytes; I did not run an old build.

a. **A lost trailer moves a file back** (a03). Output at T+0.5, source edited at T+0.9. The older build only renames the source, or
   sets an attribute on it. Its time reads T+0.0 afterwards, older than the output: missed edit. R7a says an older reader "reads the same
   seconds". True, but the order against files that kept their nanoseconds is reversed.
b. **The stand-in for the lost mark asks the wrong file** (`stamp_after`, `fs.rs:2182-2191`). It takes the changed file's OWN old
   time, but the times to stay above are those of the other files. Probe a04: outputs at T+100, clock at T+99 (one second behind,
   inside the 2 s the code allows for). The edited source gets T+99.0, older than the output.
c. **It works only for the first file changed.** Any create or write of another file sets the mark from the clock first. Then even the
   file's own time can go back: a04c, T+100 to T+99.
d. **`touch` never uses it**: `fs.stamp()` goes past it (`fs.rs:2150`): a04d.
e. **With no clock running** (see 8) the edited file is dated 0, that is 1970, "unknown" (a04e), where it had a good date.
f. A time a program set, less than 2 s ahead, becomes the mark (a11, through `fs.rs:2185-2188`). R7a and R12a say such times never do.

Note: the volume may still hold a mark in the other root slot, written by the last new build. `read_active` (`root.rs:238-257`)
ignores it.
Missing check: with no mark in the active root, look at the other slot's mark and at more than one file before trusting the clock.

### 5. One bad bit in a nanosecond field makes a whole file, or the whole volume, unusable (RUN)
A nanosecond value of 1,000,000,000 or more is refused as damage of the inode (`inode.rs:242-244`). Inode blocks carry no checksum, so a
single flipped bit is enough. Times are advice; the refusal costs the data. Probe b03 flips one bit of one file's ACCESS time:
* the file cannot be read, written, asked for its times, have its times set, or be deleted;
* `fsck` and `fsck --repair` both stop with that error for the WHOLE volume (`fsck.rs:307`), so nothing else on it can be repaired;
* by reading: `snapshot_reach` (`fs.rs:5731`) decodes every inode too, so no snapshot can be made or dropped;
* the same bit in inode 4 (the reclaim queue): the volume does NOT MOUNT (b03b), since the mount reads that inode.

A hostile disk gets the same effect; what is lost there is only its own. The older trailers (R7, R8, R17) refuse in the same way, but
they carry things the file needs.
Missing check: treat an impossible nanosecond value as "whole seconds" and report it.

### 6. The mark is not tied to the root it stands beside, and its loss is silent (RUN)
The root record's checksum covers bytes 0..72. The mark at 80 has its own (`root.rs:151-159`, `244-276`) and holds nothing that says
which commit it belongs to.

a. **A stale mark is trusted.** The crate's device contract says a write that returns an error may leave ANY bytes in the sector.
   Probe b04, cut after byte 80: the new record, valid, beside the mark of two commits before, also valid. The next mount takes both:
   files at T+100, mark at T+0. With the clock behind, the next edit is dated below existing files (b01b).
b. **A lost mark is silent** (b01). A bad magic, checksum or value reads as "none" (`root.rs:155`). No log line, and `fsck` calls the
   volume clean. `fsck` compares the mark with nothing, neither when it is missing nor when it lies below the times on the volume.
c. **A landed save is now left in doubt.** `Doubt::look` compares whole root records (`fs.rs:1143`), and the mark is a field of the
   record. When the 80 bytes landed and only the mark was torn, the answer is `Unknown`, `Neither`, however often it is resolved; the
   mount closes to writes. The new contents ARE on the disk, as the next mount shows (b04, cuts at 80 and at 96). The answer is not false,
   but it can never be settled, for the sake of an advisory field.

A plain power cut does not do this if a sector lands whole or not at all, as the text assumes.
Missing check: put the generation into the mark's checksum, have `fsck` compare the mark with the times it walks past, and compare
roots in `look` without the mark.

### 7. After a wrong clock is corrected, a busy clock lock can bring the wrong date back (crate part RUN with a copy of the hook; hook READ)
`kernel_now` answers `LAST_SECS`, the last second it saw, when another core holds the clock's lock (`kernel/fs/unafstime.rs:43`).
`LAST_SECS` is only ever raised (`fetch_max`, line 40).
Order of events: the clock is a day or more ahead; files are written; a time server or a person corrects it. The volume follows the clock
down, as R7a rule 3 says. `LAST_SECS` stays at the wrong date until the machine restarts. The next stamp taken while the lock is held
gets that date, which is "past the mark", so it is given and becomes the mark. The stamp after it goes back down, with one warning more.
* Probe a08: the source is dated T, the output written in the busy moment is dated three years ahead, and later edits are at T+5.

Cost: that one file keeps the wrong date. If it is an output, no later edit is ever seen as newer until the file is written again. How often
the lock is busy I could not measure; it is held for very short times, but by any core that reads the clock.
Missing check: a reading that is not from the clock must not move the mark up.

### 8. A fresh volume on a machine whose clock is not set has no order at all (RUN; hook READ)
With no clock the hook answers second 0, "fine" (`unafstime.rs:43`). On a volume with no mark `stamp_at` does nothing with that
(`fs.rs:2158-2161`) and returns 0. Probe a05: source and output, written in order, both have time 0 and the mark stays "none". No
warning. The aarch64 build has no battery clock (`kernel/clock.rs`, `rtc_boot`), so this is its state from the first boot until the network
answers. The comment in `unafstime.rs:13-15` says it for the date. R7a states that times "rise strictly" with two exceptions, and
this is a third.
Missing check: with no mark and no clock, start the mark at one nanosecond.

### 9. A mark far ahead stays for ever when nobody sets the clock; at the end of the range time runs backwards (RUN)
Only a clock set by a person or a time server takes a volume back (`fs.rs:2167`).
* **One wild reading** (a09): a battery clock that answers 73 years ahead once dates every later file on the volume 73 years ahead,
  across restarts, also when the clock is right again. It is logged once a mount. R7a rule 3 does say a battery clock never takes the time
  back; it does not say that this makes one bad reading permanent.
* **A hostile volume** (b02) with mark 2^64-1 and a right checksum: every file made on it is dated 18446744073709551615 s. A Linux
  program reads that as -1, one second before 1970 (`sys.rs:436-438` copies the 64 bits). With a clock somebody set, the volume recovers at
  the first write. With a mark up to 86,399 s ahead it never does by itself: every new file there is up to a day in the future.
* **At the end of the range** (b02b) `saturating_add` keeps the second and sets the nanoseconds to 0 (`fs.rs:2174`), so the next time
  is LOWER than the last.

Only that volume is harmed. No panic, loop or large allocation was found on this way.
Missing check: an upper bound for a mark read from a disk.

### 10. Two bounds of R7a can be passed with ordinary steps (RUN)
a. **"Twice at most" is per mount.** The count of round-ups is in RAM and starts at 0 with each mount (`fs.rs:1641`); the mark is on the disk.
   Probe a06: with the clock standing, 50 mounts and three writes of a file without room in each put the volume 100 s ahead. The text
   promises under 2 s. In practice this needs a clock that is behind or not set over many restarts (see 8).
b. **The day exception can be set off by the volume's own round-ups.** The clock is set back 86,399 s, less than a day, so by rule 3 no edit
   is ever missed. An output is written, then a file without room three times. The two round-ups push the mark past 86,400 s ahead, and
   `fs.rs:2167` takes that for a clock that lies a day behind. The volume goes back a day and the next file is older than the output
   (a10). The window is only the last 2 s before a day.

Missing check: keep the count with the mark; measure the day without the volume's own round-ups.

### 11. A file in pieces runs out of room at about 3 KB of attributes, not 3.6 (RUN)
R7a says "only attributes take the room: extents go to blocks of their own". When they do, the test for room keeps 1,024 bytes free for the
spill record (`inode.rs:264`). Probe b06: a file with a record of 3,119 bytes has room, is written in 38 pieces, and has none any more.
The state behind findings 2 and 3 is so a little easier to reach than the text says, and simply writing data can cause it.

### 12. Small things
* **Repeated warning** (b07, RUN): after the volume followed the clock down, an abandoned change reloads the old, higher mark (`adopt`,
  `fs.rs:6026`, takes the larger one). The next stamp follows down again and warns again, once for each abandoned change, though the text and the
  comment say it happens once.
* **`reload` keeps the old mark** (READ): it takes the larger of the RAM mark and the one read (`fs.rs:6026`) though it is documented as "a
  new mount in every other respect", and may adopt another superblock. If the disk beneath were changed, the old disk's mark would pass to the
  new one. The kernel has a check of the disk's identity elsewhere; I did not follow it to the end.
* **Archives lose the nanoseconds** (READ): `kernel/fs/geodew.rs:285-291` and `handlers/geode/src/lib.rs:226` restore times with
  `set_times`, whole seconds. A source edited at .9 and an output of .5 in the same second come back equal, and the edit is missed.
* **Order is per volume only** (READ): a source on one volume and the build folder on another, whose mark is up to a day ahead after a
  clock was set back, gives missed edits until the clock has caught up. R7a names this for files brought in with their own dates, not for two volumes.
* **Self-tests plant clocks marked as set by a person or a server** (READ): `kernel/arch/aarch64/syscall.rs:20289` (2020) and
  `kernel/net_sntp_client.rs:453` (2026-07-22). A file written by another task in that moment takes the volume back to that date.
  I did not check which images contain these tests or what else runs beside them.
* **A trailer is read on any version** (READ): `decode_block` does not know the superblock version, so a v3 to v5 volume with a times trailer
  is believed, although the format says there is none. Only a prepared disk has one; the next write drops it.

## Tried and held

* **Reading the trailer** (c01, RUN): every length of tail from 0 to 79 bytes with eleven claimed lengths, and 2,000,000 random mutations of
  a block with a versions trailer and a times trailer. No panic, and no accepted nanosecond value over the second. A length past the block, or
  under 24, is refused; a longer one is read and its tail passed over.
* **Two trailers, wrong order** (READ): the first is taken, the second is never looked at. A times trailer in front of a versions trailer hides
  the versions, and only a prepared disk has that. The rest of the block is written as zeros, so an old trailer cannot be left behind.
* **Order with room** (c02, RUN): 40 runs of 150 random steps (writes, attributes, touches, remounts) with a clock that jumps both ways by
  less than a day in all: every time given was above the one before, the carry at 999,999,999 included.
* **Arithmetic** (READ and b02): differences are made in 128 bits and capped; additions saturate. No overflow found.
  `civil_from_unix`, which every folder listing calls on the stored seconds, does not overflow for any 64-bit value; the year it shows is cut to 16 bits.
* **Power cut** (READ): the mark travels in the commit's single sector write. If the sector lands whole or not at all, the next mount sees the old
  tree with the old mark or the new tree with the new one; the mark cannot be lost alone. A split commit takes the mark at its stage, and no other
  writer can come between it and the flip.
* **Grow, the v6 to v7 migration, enciphering** (READ): all carry the mark. The tool that copies a volume into a new one (`migrate`) does
  not keep times (a12, RUN), but `tools/unafs` refuses a source that has any.
* **A longer versions ring, a spilled inode, both together** (READ and the tree's own tests): `ns_fits` and the writer agree. I looked for a
  case where the test says "room" and the write then fails for the 24 bytes, and found none.
* **The cap inside one mount** (a07, RUN): three saves of files without room in one second get S+1, S+2, S+2, as the text says.
* **Memory**: the list of folders without room is bounded at 64, the walk up from them at 64 steps.

### The folder lookup (`find_via`, `resolve_path_via`, `Reader::text`): no fault found in it
Probe d01, RUN:
* 20,000 damaged versions of a folder, four names each: the lookup agrees with the full listing in all 80,000 cases, errors included.
* A name of 100,000 bytes, a NUL, `é` in both normal forms, `A` and `a`: all found, all told apart byte for byte. Text that is not UTF-8 is refused.
* A folder that contains itself, followed 3,000 deep: ends, since the path given bounds the work. An entry naming an inode that does not exist, or
  number 2^64-1: reported as damage, not as absence. Two entries of one name: the first is taken, as the other operations do.
* Not faults of the lookup, but seen on the way. The crate itself creates files named `""`, `a/b`, `.` and `..`; the first two can then
  never be reached by a path (`/Dir/` answers the folder itself). A trailing `/` after a FILE's name still finds the file. A prepared folder can
  name system inode 2 and the lookup returns it. A folder's whole list is read into memory before its 4 MiB limit is applied; the reservation can fail
  cleanly, but it can be as large as the volume. All of this was so before the new lookup, as far as the listing beside it shows.

## Not read, not done

* `fs.rs`: read by hand except for the version-permit code (about 3750 to 3960), the query engine (6360 to 7140) and parts of the replace and
  snapshot wrappers. `versions.rs`: only the writers. `btree`, `index`, `nameindex`, `maptree`, `refmap`, `keyslot`, `readahead`, `query`: not read.
* `kernel/fs/unafs.rs` was NOT read whole (8,784 lines). Read: the mount, the hold and its restart, the reload, the split commit; searched for every use
  of a time. Its self-tests, disk binding, access rows and read paths were not read.
* The FAT, exFAT and PTP sides, and the kept-pages cache's use of times, were not read.
* No older UnaOS was built. Finding 4 rests on the bytes the format text says an older build leaves.
* Nothing was run on a kernel, so 1, 2, 7 and 8 are shown in the crate and only read in the kernel.
* Of the tests in the tree I read `fine_times.rs` and did not run it.
