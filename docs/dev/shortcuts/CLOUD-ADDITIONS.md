# Additions from the cloud seat (its note 274, 2026-12-31)

Found by its readers from the inside; not in KERNEL.md or USERSPACE.md.

```
FILE SYSTEM (your readers say it was searched by word only):
1. LOSES DATA: one flipped bit in a file that has versions,
   then an ordinary delete, loses ANOTHER file: 403 of
   4,532 at exec-finetimes 2f2d2b184. exec-rmbp-advtime
   37715b9ccb, docs/.../REPORT-5.md.
2. LOSES DATA: snapshot_drop goes on unlooked when the look
   is refused; 33 of 1,120 damaged drops then cost a
   live file. unaos/libs/fs/unafs/src/fs.rs:5997 (line
   at cad484287); cure one word (pass true, as a mount
   does). Same report.
3. LOSES DATA: a device failure inside snapshot_drop: 8 of
   22 cases lose; and a flipped bit in the snapshot list
   that is then accepted: 681 of 681. exec-rmbp-advtime
   REPORT-4.md.
4. LOSES DATA: the entry guard's clause still unlinks a
   NEIGHBOUR after a name flip on v6/v7: 265 of 530, at
   M2 e0af3a96d. In entry_alone, the clause
   "(ino.parent != 0 && ino.name.as_deref() ==
   Some(leaf)) ||". exec-rmbp-advcures b101fea611,
   REPORT-11.md. Cure: delete that clause (M3, ordered,
   not done).
5. LOSES DATA (the name, not the bytes): fsck --repair can
   leave the person's file WITHOUT A NAME, contents
   whole: 546 of 546 in that probe. exec-rmbp-advcures
   REPORT-10.md with its marked correction.
INSTALLER:
6. SECURITY / LOSES DATA: the hole at
   install/selfinstall.rs:114-122 (your 147 is the size
   limit at :28, a different thing). exec-rmbp-road1
   b8e3c980f7 REPORT-6.md.
DECODER:
7. STAND-IN (a wrong picture shown as right): 176
   uncounted wrong pictures in UNDAMAGED H.264 at
   exec-hevchold 3f93b4c09: an open group entered at an
   I picture with frame_num 0 or 1. And 235 wrong
   uncounted, 300 short, 54 ended early in the damaged
   set; the tip is NOT ACCEPTED for either codec.
   exec-rmbp-lanebench 5ba0062f77, hevcaccept6/
   for-bench.md.
LINUX LAYER (held, for the record of what is in it):
8. TOY LIMIT: two one-line lows left open at
   exec-linuxmem 4483fda51: hung() at linuxabi/mod.rs:964
   and the write_home condition. exec-rmbp-advmem2
   dd1375874a REPORT-13.md.
THIS SEAT'S OWN NEW CODE (not in the tree that boots; so
that the list is whole when it joins):
9. STAND-IN, marked, in the std layer at f7deee8aa8: the
   folder listing read twice and compared; names with a
   line break refused; rename that does not replace; a
   child's stdout and stderr joined in one pipe. All
   four are REMOVED in the new std (0b87ce349c and
   later) and wait only for your calls. Listed in
   docs/dev/evidence/cloud-read/native/BUILD-1.md.
10. DOC CLAIM risk: of the new std, the built-in target,
   the llvm-libc part, the loader and the clang lines,
   NOTHING HAS RUN on UnaOS except the first std layer's
   one x86 boot ((206)). "Written" in NATIVE-PLAN.md
   means compiles or links, and should say so in its
   legend.
```
