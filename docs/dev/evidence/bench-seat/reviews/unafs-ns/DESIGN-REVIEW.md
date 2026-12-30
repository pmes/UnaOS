# UnaFS nanosecond trailer: design review

Read at `exec-selfhost` = 13118e225f242d592183bed9bf656715878a2740, by sha only. Everything here is by reading; nothing was built or run.
Paths: `U/` = `unaos/libs/fs/unafs/src/`, `K/` = `unaos/crates/kernel/src/`, `L/` = `K/arch/x86_64/linuxabi/`.

## Verdict: BUILD WITH THESE CHANGES

1. **Fallback when the block is full.** If the inode cannot be written with the 24 bytes, write it without them (0 ns). Decide by
   arithmetic before allocating, in `encode_inode_block` (U/fs.rs:3067-3116) and `encode_spilled_inode_block` (U/fs.rs:3133-3146).
   Without this, some existing inodes refuse every later write (question 2).
2. **Omit the trailer when all three ns are 0, and on v3-v5 volumes.** Same gate as the meta trailer (U/fs.rs:3070). Volumes written
   under a whole-second clock then keep their bytes, which the byte-identity tests look at (tests/codec_volume.rs:139-157).
3. **Make the trailer extensible.** Replace `reserved u32 = 0, else refuse` by `len u32` = trailer length: 24 now, refuse below 24 or
   past the block, skip what is beyond the known fields. As proposed, any later use of the reserved word makes this build refuse the
   whole inode (BadMeta reaches `read_inode`, U/fs.rs:2975).
4. **`apply_versions` must return its length.** It returns a bool (U/inode.rs:258, :299), and `decode_block` drops it
   (U/inode.rs:427-429). Length: form 0 = 24 + len; form 1 = 32 + 24n.
5. **One clock read gives seconds and nanoseconds.** The hook is `fn() -> u64` seconds (U/clock.rs:34, :46). Two reads can straddle a
   second. The kernel's contended path must also return a pair: today it answers the last second (K/fs/unafstime.rs:29-37).
6. **Highest stamp on the volume**, in the root sector's unused tail, not the superblock (section b), replacing the per-mount counter.
7. **`set_times` needs an ns form, and in-tree callers move to it.** The seconds form must set the ns to 0. `utimensat` reads the old
   seconds for UTIME_OMIT and stamps whole-second "now" (L/meta.rs:71-77); left alone it erases ns.
8. **Reserve the 24 bytes in the replace estimate too** (U/fs.rs:4107-4108).

## 1. Older readers and writers

True. There is no refusal, no damage report and no repair caused by the new bytes.
- `decode_block` reads record, meta, spill, then calls `apply_versions` on the rest (U/inode.rs:411-431).
- Versions trailer present: it is parsed and nothing after it is looked at. Absent: the new magic is not the versions magic, so
  `Ok(false)` (U/inode.rs:259-261). A reader from before FILEVERSIONS stops after the spill check (tests/versions.rs:196-209).
- An older writer rebuilds the block from zeros (U/fs.rs:3082, :3179), so the trailer goes and the seconds stay.
- `fsck` compares reachable blocks, refcounts, parent links, name index and version ledger (U/fsck.rs:138-193). None looks at trailing
  inode bytes. The installer copies sectors, then runs that `fsck` (K/install/unafsmirror.rs:102-152). amber_bytes runs it too
  (handlers/amber_bytes/src/ops.rs:206). geode goes through the crate's API (handlers/geode/src/lib.rs:226).
- I found no checksum or length over an inode block. The commit-doubt digest hashes whole blocks the same build just wrote
  (U/fs.rs:1149-1161), so it is indifferent to content.
- `tools/unafs dump` stops after the spill trailer (tools/unafs/src/dump.rs:257-268): it prints neither versions nor this. Add a line.

The proposal's precedent is incomplete: versions did not move the stamp, but later needed a ROCOMPAT root bit (U/root.rs:56-66),
because an older repair would free blocks only a ring names. Nanoseconds name no blocks, so no bit is needed here.

## 2 and (d). Room

"It always fits" is **false** for some existing inodes. An unchanged inode does read as 0 ns; that part is true.
- Many extents: true. The list is laid out again and spills (U/fs.rs:3106-3112).
- Few extents, block full of small attributes: false. Values up to 256 bytes stay inline (U/fs.rs:4759-4773). Let F = record without
  extents + meta trailer.
  - No extents (an empty file or directory) and F > 4072: `k >= chunks.len()`, so `InodeTooLarge` (U/fs.rs:3140-3145).
  - One to three extents and F above about 4016: the 56-byte spill trailer does not fit where the extents were (U/fs.rs:3167-3176).
  - These inodes can be written today. After the change every touch, write, rename and attribute change on them would fail. A
    directory in this state could take no new entry. Rare (long access lists), but permanent. Change 1 closes it.
- Crash safety of a spill: safe by the existing rule. Indirect blocks and the inode go to fresh blocks (U/fs.rs:3047-3049, :3153) and
  become visible at the one 512-byte root write (U/fs.rs:2561-2579).
- Full volume: a touch already needs a new inode block plus map blocks. It uses `alloc_block`, which may spend the metadata reserve
  (U/fs.rs:2798-2807; 64 to 4096 blocks, less on toy volumes, U/refmap.rs:76-83). The trailer adds one block for a new spill and one
  more if inline versions move to storage. `set_times` has no room pre-check (U/fs.rs:7034-7045), so with the reserve spent it answers
  NoSpace and unwinds. That failure exists today; the trailer only brings it slightly nearer.

## 3 and (c). Ordering

True. Seconds and nanoseconds sit in one block, written fresh and published by one root flip. A crash gives both old or both new.
The one way to get a mixed pair is two clock reads (change 5).

## 4 and (b). The counter

**As proposed it is not enough.** cargo compares a source with outputs, which are different files. After a remount with a clock that
went back, the edited source is above its own old stamp but can be below the outputs: silently not rebuilt. x86 seeds from an RTC with
whole seconds (K/clock.rs:477-483), so a quick reboot can lose up to a second. The Pi has no RTC (K/clock.rs:485-491), and the hook
answers 0 until something sets the clock (K/fs/unafstime.rs:11-14). The Linux personality is x86 only at this sha
(K/arch/x86_64/mod.rs:347), so the Pi case is for later.

**Yes, a per-volume highest stamp closes it at no extra write, in the root sector.**
- `write_slot` always writes a full 512-byte sector: 80 bytes of record, the rest zeros (U/root.rs:240-248).
- `from_sector` reads only the first 80 bytes and checksums the first 72 (U/root.rs:183-209). An older reader ignores a tail; an older
  writer zeroes it, which must read as "no mark".
- Put it at byte 80 with its own magic and checksum. Do not grow the 80-byte record.
- Not the superblock: block 0 is static, so that would be an extra write outside the atomic flip.
- Carry the mark in `RootRecord`: the settle path rewrites the OLD record through `write_slot` (U/fs.rs:5696, :5716) and would
  otherwise erase it. Set it where the new root is built (U/fs.rs:2546-2555).
- In memory it lives in `UnaFS`, under the mount hold every write already takes (K/fs/unafs.rs:589). Cost: one comparison per stamp.
  `stamp_*` are free functions (U/fs.rs:6485-6503) and become methods. An unwind or `adopt` (U/fs.rs:5789) must keep the larger value.

**The 2-second window is the weak point; neither fixed choice is right.** "Always above" lets one bad clock (2099) hold every stamp in
2099. "Only within 2 s" gives up exactly when the battery is dead. The kernel knows who set the clock (K/clock.rs:295-301), so:
- clock above the mark: use the clock;
- clock at or below the mark, by less than 2 s, or source is Unset or Rtc: mark + 1 ns;
- clock 2 s or more below the mark, and source is Sntp or Manual: use the clock, lower the mark, and say so once in the log. Builds
  whose outputs are older than that moment need a clean.
- no mark and no clock: 0, unknown, as today.
Keep the per-file rule only where there is no mark (after an older writer). Times set by a program (`utimensat`, geode) are stored as
given and never raise the mark. For the owner: with an unset clock this writes a lower bound of the date, not "unknown", which departs
from the comment at K/fs/unafstime.rs:11-14.

## 5 and (a). Shape, and the change number

u64 seconds + u32 ns beside it is right. A second full copy of the seconds could disagree with the first after an older writer. Dates
before 1970 are clamped today (L/meta.rs:57); that is a separate question.

**Agree: keep the change number in memory.** The builder's reason holds: an older writer drops the trailer, so an on-disk number would
restart. The change-number work is not committed at this sha; my searches found none. On "every change passes `imap_touch`":
- `write_inode` (U/fs.rs:3058-3060) and `imap_clear` (U/fs.rs:2082-2088) do.
- **Two paths do not:** the map is replaced whole in `read_gate` (U/fs.rs:1991) and in `adopt` after an unwind (U/fs.rs:5792). Both must
  give the whole tree a new number, or a page read from a staged, then discarded, change could survive.
- Until then L/pages.rs compares extents, size and whole-second stamps (:46-53). Add the ns there; keep its 3-second settling rule.
If a number on disk is ever wanted, change 3 leaves room for it.

## 6 and (e). Encoders and consumers

**One encoder of the inode block in the tree:** `encode_inode_block` with its spilled half (U/fs.rs:3067, :3133), called only from
`write_inode` (U/fs.rs:3047). The builder's line numbers do not match this sha: 3113 is the end of that function's spill arm, and the
size estimate is at 4107-4108, not 4149. I searched the kernel, tools, handlers and libs for the encoder's functions and found no other
non-test caller. geode, vaire, amber_bytes and the installer use the crate or copy sectors. `tools/unafs/src/dump.rs:208` is a second,
read-only decoder.

Every read-change-write inside the crate goes through `Inode`, so ns fields in that struct survive renames, attributes and versions.

Would lose or hide ns if left alone:
- L/meta.rs:57 (drops the caller's ns), :71-77 (omit and now).
- K/fs/geodew.rs:170, :285-291 and handlers/geode/src/lib.rs:158-160, :226. `.geode` v1 holds seconds only (lib.rs:14-22). Restoring
  with 0 ns is honest; say it in the format text, or plan a v2.
- K/fs/vfs.rs:105-116 `Stat`, :2228, :2257, :5865-5868; K/fs/openobj.rs:305.
- L/sys.rs:217-232 and :377-389; L/sys3.rs:202-260; L/names.rs:18. stat and statx also give mtime as atime and ctime
  (sys.rs:385, sys3.rs:258).

Seconds are enough: directory listings and the Files window (`VfsTime`, vfs.rs:124), the versions list (U/versions.rs:67), vaire's own
`vaire.mtime` attribute.

Worth a follow-up: a program's trust is bound to `mtime:size` (K/fs/apptrust.rs:153-154). A same-size replacement within the same second
keeps the grant. Add the ns there. Existing stamps change form, so check whether any are stored.

## 7. FAT

Warn, do not refuse. But warn at the first **write**, not only at create: editing an existing source is the case that fails. FAT steps
are 2 seconds (K/clock.rs:24). Name the volume and the consequence: "times on <volume> move in 2-second steps; a build here can miss an
edit". Do not invent nanoseconds. `utimensat` on FAT already answers EPERM (L/meta.rs:64).

## Tests to ask for

- An inode with F at 4072, 4073 and 4096 and no extents, and one with one extent and F near 4016: touch, write, rename.
- Old decoder over new blocks: plain, spilled, inline versions, stored versions.
- Mark: older writer zeroes the tail; failed root write then settle; remount with the clock back 1 s and back 20 years, from Rtc and Sntp.
- UTIME_OMIT keeps ns. A discarded staged write ends kept pages.

## Not read

- Kernel mount code beyond the lines cited; the staged-commit driver; most of U/refmap.rs and U/keyslot.rs.
- vaire, usage_core and matrix beyond searches; amber_core's own writers beyond a search for UnaFS uses.
- The FAT driver's write path; the aarch64 SD code; the settle code around U/fs.rs:5696 beyond the two calls.
- cargo's source: its comparison rule is from general knowledge.
- The builder's uncommitted work, and the change-number builder's tree.
