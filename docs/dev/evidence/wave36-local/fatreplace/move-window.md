# FATREPLACE R14 addendum: the move window (fat.rs `move_entry`, `rename_lfn_in_dir`). Design only, no code.

Found by a reviewer on another branch: a move that stops between publishing the destination and deleting the source
leaves two live entries on one chain, and a later delete of either name frees the chain the other still names.

## The failure table, `move_entry` (fat.rs ~3795-3845, at 9a7300fc9)

| step | the write | on disk if it stops after this step (cut, or an error answered) | what mount does today |
|---|---|---|---|
| 0 | locate the source; refuse if the destination name exists | nothing written | nothing |
| 1 | `create_in_dir(dst_parent, new_leaf, attr)`: may grow the destination directory (claim, zero, link a cluster), then ONE slot write: the new 8.3 name, `attr`, first cluster 0, size 0 | source live and intact; destination is a 0-length file under the new name (a stub). No chain is shared | nothing: the stub stays |
| 2 | `write_dir_entry_fields_if(dest, 0 -> head, size)` (inside the R14 hold, after the source re-check) | **source and destination are both live and both name `head`: two names on one chain.** A later delete of either (`delete_located` frees the chain) leaves the other naming freed clusters, which the next allocation reuses | nothing: no scan, no record |
| 3 | `mark_dir_deleted_if(src)`: the short entry 0xE5 in its sector, then the long-name slots of earlier sectors (`lfn_retire_prior`) | done. If it stops between the short entry and an earlier-sector long-name slot: orphan long-name slots, which readers skip (checksum mismatch) | nothing (harmless) |

Errors without a cut:
- step 2 answers an error: `move_entry` returns Err, and the step-1 stub stays. The caller is not told that a
  0-length file now exists under the new name.
- step 3 answers an error: `move_entry` returns Err with two live names on one chain, the step-2 hazard.
- An R14 Busy re-run of the hold after step 2 answers Stale with the same two names.

The comment at fat.rs:3667-3674 calls step 2's state a "benign DUPLICATE" that the operator clears with `rm OLDNAME`.
That is false: `rm` of either name frees the chain the other still names.

## `rename_lfn_in_dir` (fat.rs ~6528-6575)

- In place (the new run fits the old run's slots, all in the short entry's sector): `write_lfn_run` rewrites that
  sector, then `lfn_tombstone_slots` marks the old run's extra slots. Stopped between them: orphan long-name slots,
  harmless. No second name.
- Relocating: `write_lfn_run` writes a NEW run with a new short entry naming the chain, then `mark_dir_deleted_if`
  marks the old short entry. Stopped between them, or an error at the mark: two live names on one chain, the same
  hazard as move step 2. When the new run and the old short entry are in different sectors, no single write commits
  it.

## Why this does not fit the replace rule's journal

FATREPLACE has no journal. The replace is recoverable for another reason. Every write before the commit goes to
clusters that no entry names. The commit is ONE sector write: the slot names old or new, never both. The old chain
is freed only after that write, and since R14 only after reading the slot back. There is no record for a mount to
replay, and nothing to extend.

A move's commit changes two directory entries: name the chain at the destination, stop naming it at the source.
- When both entries sit in ONE sector (a move within one directory sector, or a relocating LFN rename whose new run
  ends in the old short entry's sector), steps 2 and 3 can be one read-modify-write of that sector. That is the
  replace rule's one-sector commit, and it closes the window for that case.
- Across sectors (every move between two parents, and most relocating renames) no single write commits it. Closing
  that needs something FAT does not have today. Each option below is a format or policy decision, not mine:
  - (i) A journal record (for example a reserved file at the volume root holding {source slot, destination slot,
    head}), written before step 2 and cleared after step 3, replayed at mount: both live and naming `head` ->
    finish (0xE5 the source). On every FAT device here the barrier is IssueOrderOnly, so after a power cut on a
    volatile cache the record itself may not have landed before step 2 did. That is the replace's own caveat (FOR-S3
    §1), now on a two-write commit.
  - (ii) A "move pending" mark in the destination entry (a reserved bit of byte 12), with a mount-time walk of every
    directory to resolve the marked entries. This is an on-disk format extension that other systems' checkers may
    clear, and it adds a full directory walk to every mount.
  - (iii) Guard the delete instead: `delete_located` frees a chain only when no other live entry names its first
    cluster. Without a record of where the other name lives, that needs a walk of the whole volume per delete.

What is in reach without a format decision, as a design for the next round (not built here):
- The same-sector case of move and of a relocating rename as one RMW (one-sector commit).
- Step-2 error: withdraw the stub (`mark_dir_deleted_if(dest, new name, first 0)`) before answering Err. This is an
  in-memory fix and needs no cut.
- Correct the fat.rs:3667-3674 comment.
- A red-first leg: the fixture's write hook (`fx::after`, which carries the write's LBA) refuses the source-sector
  write of step 3, then asks "how many live entries name `head`?". On today's code the answer is 2, so the leg is
  red. With the same-sector fix it reads 1, but only for the same-sector case. The cross-sector case stays red
  until (i), (ii) or (iii) is chosen.

Per the coordinator's instruction ("if it does not fit the journal, say why and stop at the design"), no test and no
code were added for this.
