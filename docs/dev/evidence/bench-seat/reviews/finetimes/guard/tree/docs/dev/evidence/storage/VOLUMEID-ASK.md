# An id for a UnaFS volume — the need, for a design review. Nothing is built.

1. A UnaFS volume has no id. The installer copies the volume block for block, so the installed disk and the stick are twins:
   the same accounts, the same key slot, the same words, and nothing in either says which it is.
2. Until there is one, the root is the volume on the disk the computer was started from (TWINROOT, SR11118). That is a rule about
   disks. It says nothing about a volume that is mounted later, moved to another computer, or cloned with another tool.
3. What needs it: which volume a saved setting, a trash entry or a recent file belongs to; a notice that names the right disk;
   refusing to mount one volume twice; and telling a copy of a disk from the disk.
4. The need: 16 random bytes, made when the volume is formatted, and made AGAIN by the installer in the copy before its last write.
5. Where it can live: the superblock has room only by a version step; or a second record beside the key slot in block 0, which an
   older kernel would not read and, on its next superblock write, might not keep. The review has to settle which.
6. The key slot and the id must not depend on each other: the copy keeps the slot, so the same password opens both.
7. The copy is compared with the source after it is written (READBACK). The new id is one more place where they differ on
   purpose, as the grow is, and has to be written after that comparison and compared by itself.
8. Volumes made before it have no id: "none" is an answer, and never equal to another "none".
9. An id is not proof of anything: anybody can copy one. It must not decide who may open or change something.
10. Touches: `libs/fs/unafs` (superblock, format, fsck), `docs/dev/OS/09_FILESYSTEM/unafs-records.md`, the installer, `tools/unafs`.
