# STRIAEXPORT-FIT: notes for the bench (the bench seat is shut; nothing here was flown)

Ring 3, host only. The rows are `fixed-unflown`. There is no kernel line: the kernel shell's own export
(unaos/crates/kernel/src/video/export.rs) asks nothing. Owed: STRIAEXPORT-FIT-KERNEL, which retires with the kernel's
export onto export_core.

## What a bench run would check

- **A nearly full USB stick or SD card** (removable, often FAT32 or exFAT):
  - `nle export cut.edl ... --out /media/<stick>/out --video h264 --bitrate 8000` on a stick with less room than the
    estimate: refused, with no `out` folder made.
  - The same with `--skip-space-check`: it starts, and when the stick fills, the refusal says "<size> had been written
    and was removed; nothing was left", and the stick holds nothing of it.
  - FAT32's 4 GiB file limit is not seen by the check. Owed: EXPORT-FIT-FILE-LIMIT.
- **A destination under a symlink to another volume:** the free space read is the landing volume's, as the tmpfs pin
  shows on the host.
- **A network volume (NFS / SMB):** statvfs reports the server's figures. They may be stale, and another writer can
  race. The check says them as read, and the stop rule is the backstop.
- **A quota:** not seen by statvfs. Owed: EXPORT-FIT-QUOTA.
- **The face:** `export <dir>` toward a nearly full volume names `amber usage <place>`. Opening Amber's view from the
  message row is owed as STRIAEXPORT-FIT-OPEN-USAGE.

## The call table (ring 3)

| Caller | Calls | Road |
| --- | --- | --- |
| nle_face.rs `start_export` (every start: verb, queue, marker, replay) | `nle_export::export_size`, then `room_check` with `Face::room_of` (HostRoom) | face |
| tools/nle `export_verb` / `export_room` | `export_size`, then `room_check` with `&dyn Room` (main: HostRoom) | CLI |
| nle_export `room_check` | `export_core::fit::{check, words, refuses}` | both |
| export_core `fit::check` | `fit_core::verdict` (the leaf usage_core's fit calls too) | both |
| nle_export `pass1_stats` | `export_core::Discard` (no pass1 folder) | both |
