# MOVEWIN — the two-names window of `move_entry` and `rename_lfn_in_dir`: ONE design (R15, for measurement)

Status: DESIGN ONLY for the cross-sector case. Not built. An independent measurer reads it before any code.
This replaces the three-option note of 90e7db0a1.

What is built (c77dfff2f, 1bdb6fe2d), so the design only covers what is left:
- Same sector: when both short entries sit in one directory sector, `move_entry` names the chain at the
  destination and retires the source in ONE sector write. `rename_lfn_in_dir` does the same when the new run's
  last sector is the old short entry's sector (the `fold` case).
- A failed destination head+size write withdraws the destination stub (`movewin` leg `stub=withdrawn`).
- Since f54755190 (R16), `move_entry` answers Stale only when the source changed and the stub's withdraw landed
  (nothing of the move left); every other error after its first step answers Io with ONE live name: a hold that
  never wrote or a failed same-sector write withdraws the stub; a failed destination write withdraws the
  destination; a failed source retire re-reads the source (still live on the head: the destination is withdrawn;
  gone: it is kept). One case keeps both names: the source retire failed AND the re-read of the source failed.
  `rename_lfn_in_dir` (480d5645d): Busy or Stale only before its first write; after it, Io, and the new short entry
  is withdrawn when the old one still reads as located.
- The cut between the two steps in the cross-sector case is left in place. The lane asserts it plainly as
  `movewin=…,dup` (QUEUE MOVEWIN).

## The rule (requirements a-e from the seat)

**Rule.** A move or rename never changes which chain a live name holds by writing two sectors. Two cases:

- **By reference.** Both short entries are in one sector. The commit is one write. This case is built.
- **By copy.** Every other case. The destination gets a NEW chain holding a copy of the bytes. It is named in one
  sector write, then the source is retired in one sector write. The old chain is freed only after a read-back
  shows that no live name holds it.

This is the replace rule (FATREPLACE) applied to a name change, with no journal.

Why not by reference across two sectors:
- Every two-write order between two directory sectors passes through one of two states:
  - both names live on ONE chain, or
  - no name holds the chain.
- Both names live breaks (a) and (b). Another OS deleting either name frees the chain the other still names.
- No name holding the chain also breaks (b). The chain is a lost chain, and:
  - a foreign checker may free it (what macOS's checker does could not be established, see below);
  - a foreign create may reuse the slot carrying the head, after which nothing anywhere names the data.
- A reserved bit can mark an entry, but it cannot make another OS treat a live entry as not live. So no marker
  closes this.
- The copy is the only journal-free way found that meets (a) and (b) at every cut.

### Which case applies

- `move_entry` across directories: always by copy. The two short entries are in different directories, so they
  are never in one sector.
- `move_entry` within one directory: by reference when the destination slot lands in the source's sector (built);
  otherwise by copy.
- `rename_lfn_in_dir` (e):
  - By reference when the new run can END in the old short entry's sector. The new LFN slots may sit in earlier
    sectors: an LFN run with no matching short entry is an orphan that every reader below ignores. Only the short
    entry names a chain.
  - The slot chooser therefore PREFERS a run that ends in the old short entry's sector, counting that sector's
    slots that the commit itself frees (the old short entry and its in-sector LFN slots).
  - Otherwise: by copy.

### The by-copy sequence

1. Validate: locate the source; the destination is absent; the source is a file. Directories keep today's refusal.
2. Mark FSInfo unknown (1bdb6fe2d, `fsinfo_unknown`).
   - On a removable volume, FAT[1]'s clean bit is cleared at the first write of the mount (UNPLUG B703; built).
3. Claim a new chain sized to the source (`claim_run` path).
   - Not enough free clusters: answer NoSpace before any directory write. Nothing named; claimed runs are freed.
4. Copy the bytes, cluster by cluster, from the source's chain into the new chain. No size cap other than free
   space.
5. If the destination directory must grow, extend it with a zeroed cluster. This is today's `create_in_dir` path:
   zero, then link.
6. Write the destination's LFN slots that lie in sectors BEFORE its short entry's sector (an LFN name only).
7. COMMIT-1 (one sector write, under DIR). The destination short entry, live, names the new chain and the size, with
   any in-sector LFN slots. Before writing, under the same hold, re-check:
   - the source slot still names the head, size and 11 name bytes it was copied from;
   - the destination slots are still free;
   - no live entry in the destination directory carries the destination's 11 short bytes (as in `publish_staged`
     since 1bdb6fe2d).
   On a mismatch: write nothing, free the new chain, answer Stale.
8. Read the destination slot back under DIR. If it does not name the new chain, the commit is unknown:
   - do not retire the source;
   - keep the new chain (leaked);
   - answer Io.
9. COMMIT-2 (one sector write, under DIR, with compare). The source short entry becomes `0xE5`, with its in-sector
   LFN slots (`mark_dir_deleted_if` with the name and head).
   - On a compare miss (the source changed after the copy), withdraw the destination with
     `mark_dir_deleted_if(dest, new head)`, then free the new chain only after a read-back shows the destination
     no longer names it. Answer Stale; if the withdraw fails, answer Io.
10. Retire the source's LFN slots in earlier sectors (`lfn_retire_prior`).
11. Read the source slot back under DIR. When it no longer names the old head, free the old chain.
    - If the old chain is held by an open aarch64 EL0 descriptor, it goes to that descriptor's last close: the
      same defer as the replace.
    - If the read-back fails, keep the old chain (leaked) and answer Io (the move itself stands).

Locks:
- The by-copy move holds the FAT volume lock (`vol_lock`) from step 1 to step 11.
- On the aarch64 EL0 volume it takes NAMESPACE only around steps 7-11, not across the copy. Holding NAMESPACE
  masks IRQs, and a long copy must not run masked.
- This is narrower than the whole-body NAMESPACE hold that `FatBackend::rename` takes today (1bdb6fe2d, review
  item 1). When this lands, rename's NAMESPACE hold moves to the commit span.
- Steps 7 and 9 each run inside one DIR hold. The FAT writes in steps 3 and 11 take the FAT lock.

Cost: a cross-directory move, and a rename that cannot end in its old sector, become a copy:
- I/O proportional to the file;
- free space for a second copy;
- other mount-table writers on that volume answer busy for the copy's span (the volume lock's waiters give up
  after 4 x `hw_wait_budget()`).
A move inside one sector costs one write, as today.

## Failure table (by copy)

"Foreign" means Windows, macOS or Linux mounting the stick after the cut.

| Stop after | On-disk state | UnaOS next | What a foreign OS sees |
|---|---|---|---|
| 1 validate | unchanged | answer the error | the source only |
| 2 FSInfo / clean bit | free count `0xFFFFFFFF`; FAT[1] clean bit clear (removable) | nothing to undo | the source only. A free count of "unknown" is recomputed. A clear clean bit is "not cleanly unmounted": Linux warns, Windows offers a check, macOS checks before a read-write mount (detail not established) |
| 3 claim (partial or whole) | new clusters allocated in the FAT, named by nothing | free the claimed runs. If a free fails, they are a leak, reclaimed by the mount scan (below) | source intact. The new clusters are a lost chain: a checker frees it or saves it as a file. Either way nothing is lost, because the source holds every byte |
| 4 copy | as 3, new chain partly written | as 3 | as 3 |
| 5 dir grow | an extra zeroed cluster linked to the destination directory, plus 3's lost chain | the empty directory cluster stays (valid). The lost chain as 3 | the directory has more empty slots; as 3 |
| 6 dest LFN slots | orphan LFN slots in the destination directory, plus 3's lost chain | ignored: `LfnBuf::attach` drops a run whose checksum does not match a following short entry. Reused by the next create | orphan LFN slots: Windows ignores them, Linux's `vfat` ignores a run whose checksum does not match, `fsck.fat` reports and removes them. macOS ignores them on read (its checker's action not established); as 3 |
| 7 COMMIT-1 failed, unknown whether it landed | either 6's state, or 8's state | read back (step 8). Named: go on. Not named: free the new chain, answer Io. Unreadable: keep the chain, answer Io | 6 or 8 |
| 7 COMMIT-1 landed (cut before 9) | TWO live names on TWO chains with identical bytes | the move answered Io (cut) or never answered. The mount scan does not delete either name (see recovery) | two files with the same content. Deleting, reading or checking either touches only its own chain. A checker finds nothing wrong (two valid files) |
| 9 COMMIT-2 failed, unknown | as above, or the source retired | read back. Retired: go on to 10. Still live: answer Io with both names standing (the duplicate). Unreadable: answer Io, keep both chains | two files, or the destination alone |
| 9 COMMIT-2 landed (cut before 10) | destination live on the new chain. Source short entry `0xE5`. Its earlier LFN slots are orphans. Old chain named by nothing | the old chain is a leak (mount scan); orphan LFN slots as 6 | the destination file; orphan LFN as 6; the old chain is a lost chain. A checker may free it or save it. Nothing lost: the destination holds every byte |
| 10 prior LFN retire | as 9 without orphans | as 9 | as 9 |
| 11 free of the old chain (partial) | old chain partly freed, the rest lost | leak, reclaimed by the mount scan | lost clusters, as 9 |
| 11 done | the destination only | answer Ok | the destination only |

Requirement check:
- **(a)** No row has two live names on one chain, and no row has a live name on a freed chain. The table's only
  frees run after a read-back shows that no live name holds the chain.
- **(b)** Every row is a valid FAT volume. In every row the bytes exist under at least one live name. A lost chain
  exists only while a live name holds a full copy.

The by-reference (same-sector) case has one write and two states:
- before: source live;
- after: destination live, source `0xE5`.
Its earlier-sector LFN slots are retired afterwards (the orphan row above). A write that fails and may have landed
answers Io (1bdb6fe2d). The next listing shows which state stands.

## Recovery (c)

What a cut can leave, and what UnaOS does with each:
- **Lost chains** (rows 3-6, 9-11) are clusters allocated in the FAT and named by nothing.
  - They are reclaimed by a reachability scan at MOUNT. The scan runs only when the volume arrived with its clean
    bit clear (`removable.rs` computes `came_dirty` at mount today).
  - The scan:
    - reads the FAT once;
    - walks every directory from the root, marking each chain a live short entry names;
    - frees allocated clusters that no chain reaches.
  - It frees NOTHING if any read fails, or if a chain is cross-linked, loops, or runs past the volume. Those are
    left to a checker and logged.
  - Cost:
    - FAT reads: the FAT size, `4 x clusters` bytes on FAT32. Example: a 32 GiB stick with 32 KiB clusters is
      about 4 MiB.
    - Directory reads: every directory sector once.
    - Memory: one bit per cluster (128 KiB for 1 Mi clusters).
    - No data clusters are read.
    - Bounded by the volume's size, not by the number of cuts.
  - The scan runs in the mount task before the volume is offered for writes. Reads stay available.
  - On the non-removable writable FAT mounts (the aarch64 EL0 SD volume, x86 Default/Sdhc), the clean bit is not
    managed today. This design extends the first-write clean-bit clear and the eject/shutdown set to them, so the
    same scan applies. Until then their leaks wait for a checker.
- **Orphan LFN slots** need no recovery. They are ignored on read and reused on the next create.
- **The duplicate** (COMMIT-1 landed, COMMIT-2 did not) is NOT resolved automatically:
  - Both names hold full copies, so nothing is lost. A person sees two files.
  - Deleting one of them automatically would need a durable record pairing the two names. A file the person made
    by copying is otherwise indistinguishable.
  - That record would be a journal (d). Requirement (d) allows one only if it is the only way, and it is not the
    only way to meet (a) and (b).
  - The move's answer at the time of the cut (if any) was Io, and the wire says which two paths stand:
    `[fat] move cut src=<path> dst=<path> -> both-standing`.
  - The measurer is asked to rule whether this outcome meets (c). If it does not, the smallest addition is a
    hidden+system fixed record in the volume root (see (d)), and the design would grow by that record.

## (d) No journal file

None is used. The only on-disk effects outside the file's own entries and chains are:
- the FSInfo free count set to `0xFFFFFFFF`, a value the FAT specification defines as "unknown";
- FAT[1]'s clean-shutdown bit, the standard flag every FAT implementation reads.
No reserved bit or reserved field is written.

## (b) What each foreign OS does with what is used

| Thing used | Windows | Linux (`vfat`, `fsck.fat`) | macOS (`msdosfs`, `fsck_msdos`) |
|---|---|---|---|
| FSI_Free_Count = `0xFFFFFFFF` | recomputes the free count (the FAT specification's meaning of the value) | `vfat` recomputes when it needs it; `fsck.fat` accepts it | not established |
| FAT[1] clean bit clear | offers to scan the drive at insert; `chkdsk` treats the volume as dirty | `vfat` logs "Volume was not properly unmounted"; `fsck.fat` reports it and repairs (with -a) | runs `fsck_msdos` before mounting read-write (exact flags and prompts not established) |
| lost chain (allocated, unnamed) | `chkdsk /f` saves it as `FOUND.nnn\FILEnnnn.CHK` | `fsck.fat` frees it, or saves it with `-f`. In auto mode (-a) the man page says unused chains are salvaged (exact wording not re-checked here) | not established (frees or reconnects) |
| orphan LFN slots | ignored on read; `chkdsk` removes them | ignored on read (checksum); `fsck.fat` removes them | ignored on read; checker action not established |
| `0xE5` entries | deleted entry (standard) | deleted entry | deleted entry |

Not established from published material in this session (no network fetch was made):
- macOS `fsck_msdos`'s handling of lost chains and orphan LFNs;
- macOS's exact behaviour on a dirty clean bit;
- the exact wording of Linux `fsck.fat` for lost chains in auto mode.

The by-copy design's argument for (b) does not depend on any of them. In every row where a lost chain or an orphan
exists, a live name holds every byte, so free, save and ignore all keep the data.

## Tests (when built; red-first per the rule)

- `movewin` cross leg: today it asserts `dup` (two names, ONE chain). When built, it asserts `copy`: two names on
  two chains at the COMMIT-1 cut, and the source alone at earlier cuts. One red-first commit flips it.
- New leg `movewin` scan: leave a lost chain (cut at step 4), remount with the clean bit clear, and expect the scan
  to free exactly the claimed clusters (`scan=freed:<n>`).
- New leg: a rename whose new run cannot end in the old sector goes by copy (`rename=copy`). One that can goes by
  reference (`rename=fold`).
- Both arches compile; x86 lane `test-fat sf` runs the legs; aarch64 is compile-only (stated).
