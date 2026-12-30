# VUGF2 part 1 code review at d6fe2af3c — REVIEW: FAIL (one blocker, K2). Recorded by the seat 2026-12-15, with seat decisions.
B1. K2 (x86 syscall.rs:30302-30306) calls dialog::blocks_owner(owner) which reads only ST.cur (video/dialog.rs:214-216). dialog::post (dialog.rs:189-201) queues a new dialog in `pend` while another owner's is up; bus_fulfil (dialog.rs:766) answers 0; vugcad takes 0 as "sheet is up" (user-vug/src/cad/main.rs:260-267). Two apps with unsaved edits, Cmd-Q on A then on Vug: Vug's sheet is queued, blocks_owner(vug) is false, at 3000 ms Vug is killed, edits lost.
 SEAT DECISION: add `dialog::asks_owner(owner)` = true when cur OR pend belongs to the owner; K2 calls it. (Kernel lines: the dialog queue is kernel today.)
1. No owner-exit cleanup of dialogs. SEAT DECISION: do both now. Kernel: on process teardown (wc_close_click, Activity act_kill, normal exit: one function called from the common teardown) drop that owner's cur and pend dialog. App: salt vugcad's first token with pid or clock (main.rs:256).
2. QUEUE note: K2 also counts a kernel refusal alert carrying the app's owner (refused_by, dialog.rs:944-980) as "asked".
3. The K2 gate's order check: implement the awk in the runner or reword the spec; REQUIRE lines pin the owner; say K2 has not run on any build.
4. Remove docs/dev/evidence/wave36-local/vugf2/c6-vugcad-typist.log (its line 5 holds the LOGINST fixture's login pair) in a new commit; do not copy typist transcripts with login lines into evidence.
5. vein_ring3::files::read_whole (files.rs:356-363) returns Err(EIO) unless r as u64 == size.
6. S3 win.rs:110-123: reject rows with w or h above WIN_LEGACY_MAX_EDGE, or with off + h*stride above 0x1000 + 4*0x51000, before present_rgba/present_xrgb (win.rs:146, :162).
7. aarch64 room() (main.rs:98-102): use una_abi::USER_XWIN_VA_ARM for the ELF-window top.
8. Loop (main.rs:593): on a negative SYS_INPUT_WAIT answer, sleep_ms before looping.
9. Sheet body: size the buffer from BUS_FRAME_MAX and cut the name to fit (main.rs:259-263); LEDGER: a refused sheet means the bound kills.
10. LEDGER SR row sentences: (a) C1 changed View click pick (vugface_core/src/view.rs:431) to design.shown(): a fix, changes the GTK face too; (b) S2 lets 8-32 MiB requests reach SYS_SBRK; on x86 past the APPFAULT ceiling the kernel terminates instead of null: affects user-lumen, user-una, user-midden, user-diag, user-holocron, user-net.
11. -EIO sentence: record the seat's wording in DESIGN's table ("<name> could not be written. It is unchanged.").
12. LEDGER: the plain-build C6 spec has never passed; the save-refusal leg has never run.
13. Design text: the title-bar close box of a ring-3 window kills at once (x86 syscall.rs:7566-7569); correct §C-K2; QUEUE row CLOSEBOXASK.
Not checked by reviewer: no build/test; crystal ELF size with alloc in build-std (169-byte headroom); 256 KiB stack on deep regenerate.
