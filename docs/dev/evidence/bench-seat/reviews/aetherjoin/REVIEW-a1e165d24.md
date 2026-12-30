# Review of exec-aetherjoin 98b645264..a1e165d24

All of this is by reading, by sha. Nothing was built or run. `git merge-tree --write-tree` was used twice (it writes objects, no branch and no file).
`ua/` = unaos/crates/user-aether/src. Line numbers are those at a1e165d24. Results of runs are the builder's, from runs.txt.

## Verdict

1. **Push a1e165d24 as the final tip: YES.** No HIGH and no MEDIUM. M1 to M6 are answered. M9 to M15 are LOW and can go to the queue.
2. **Merge into the tree that boots on a real MacBook Pro: YES, WITH CONDITIONS.**
   - The seven conflicts are resolved by JOIN.md's table, which is right for today's exec-join (part 7).
   - The registry is counted again on the merged tree and the kernel wall is green. It was red at 98b645264 and was not run after.
   - Then `./arroyo check`, elf_text, elf_chrome, the aether lib tests, `test-sockclose`, `test-aether-pages`.
   - The first run on the machine is attended: one https page with several pictures. TLS in a worker has still run nowhere.

## Findings

**M9, LOW. A mark that a picture made way can stay, and then no picture makes way.** ua/parts.rs:625, 497, 494.
`yields[slot]` is cleared only when that slot takes its next job. A worker that made way and then finds nothing leaves (497) with the mark still set.
`may_wait` lets a picture make way for want of a worker only if NO slot has the mark, the slots without a thread included.
With all five workers running this does no harm: each cleared its mark when it took its job. It matters when the kernel refuses a thread (`again`, 230), because then a slot stays free.
Case: aarch64, other programs hold five of the eight threads, so Aether has three. Earlier, slot 3 made way and left. Now three pictures stall in the three workers and the person clicks a link.
No picture makes way. The click waits until the pictures' 20 s are over, not one tick.
Cure: clear the mark where the slot becomes `Leaving`; or count only the marks of busy slots.

**M10, LOW. "Waiting for other tabs..." can stand there with one tab open.** ua/main.rs:915; ua/parts.rs:229-231, 258-261.
`full` asks whether every worker has a job or the kernel refused a thread. It does not ask whose the jobs are.
Case A (both machines): one tab, a name server that does not answer. The person clicks five links within two seconds. Each click drops the last load, but its worker is inside the kernel's lookup, up to 2 s
for each wait, and asks nothing meanwhile. The fifth or sixth click says "Waiting for other tabs...". It goes away after a few seconds.
Case B (aarch64): the kernel refuses a thread because of other programs, and the one tab's own pictures hold the workers it has.
Cure: say "Waiting to load..." or say "other tabs" only when another tab has a page with a worker.

**M11, LOW, aarch64 only. Five threads of eight, for all programs.** ua/thread.rs:17; kernel arch/aarch64/syscall.rs `NTHREAD`.
While Aether loads with five workers three threads are left. VUG takes two and STRIA one: that is all eight. The workers leave when nothing loads, so it lasts as long as the loads do.
A refused start is an ordinary error, never a panic: Aether says it on the wire and asks again after 1 s, STRIA gets `None`, and VUG draws on its own thread.
Two things follow. (a) A second Aether that gets no thread at all fails its page at once (parts.rs:391) with -11, and the person reads "Not found ... could not be read from the network (code -11)" (main.rs:625).
That heading is wrong and there is a code in it. The sentence is older than this delta; the fifth thread makes it likelier.
(b) If Aether gets only four, no worker is kept: four back pages hold all four and a click waits, two minutes at most behind PDFs.
On x86_64 the table has 24 and neither is likely.
Cure for (a): give "no thread" its own sentence in `net::why`.

**M12, LOW, stated in the ledger. Pictures of the tab on view wait for pages of tabs in the back.** ua/parts.rs:218-223, 482-489.
Case: four long PDFs load in back tabs and the person reads a page in a fifth. Its pictures do not begin for up to two minutes, though the kept worker and its socket are idle, and nothing on the screen says why.
A queued back page also goes before those pictures each time a worker is free. It ends, because each load has its end.
Cure, later: let one picture of the tab on view use the kept worker. It already makes way for a click.

**M13, LOW. A PDF that says a size and sends little keeps others out for two minutes at most.** ua/net.rs:373, 386-391; ua/spool.rs:284.
A claim needs 4 MB received that begin as a PDF. Then a server that said 512 MB holds the whole room while it sends a byte now and then. Each byte gives 30 s more, never past 120 s from the start.
Another long PDF meanwhile gets "does not fit beside those that are open or loading", which is true. It needs a page the person opened; a part of a page can never do it. So the 512 MB cannot be pinned without an end.
Also: a closed file that still waits to be removed is counted by nobody (`others` leaves it out, 273), so on a busy disk the files can pass 512 MB together for a while. UnaFS's own reserve holds.

**M14, LOW. One lane step looks too late, and one message names the wrong log.** unaos/scripts/aether-pages.py:399; unaos/arroyo:10931.
"A file was removed that was never there" searches only what comes after the line `sockets used=0`. A removal written before that line is not seen, and the step passes. Cure: search from before the load.
When the FAT part fails, the red line names serial-aether-pages.log; the log to read is serial-aether-pages-fat.log.

**M15, LOW. JOIN.md names exec-join 853a465c8; today's is b5ab3bf13.** docs/dev/evidence/aetherload/JOIN.md:46, 57. The table still fits (part 7). Only the sha is old.

## 1. The queue and the kept worker (M1)

- **Can a back load take the kept worker?** Not by beginning. `next` (477) and `room` (218) run under one lock, and `room` counts every job the tab on view does not wait for, files and the store included.
  Four at most begin. A fifth is there only when the tab on view was left while its page loaded. That is the stated case: five tabs left while they load.
- **Races of a tab switch.** `FRONT` is set once a frame. A page chosen or clicked counts as a back page for that frame at most; it is then taken as one or waits a frame. A load that goes to the back keeps its worker and
  counts there. A queued one that comes on view goes first (482).
- **First come, first served.** Records are pushed at the end and the first page in the list is taken. A page never makes way, so none is put back. Kept.
- **A queued load whose tab closes.** `forget` takes the record with its queue. No later start, nothing left behind.
- **Starvation.** Pages: none, each load ends (30 s; 120 s for a PDF). Files to remove wait behind pages; they go at the program's end in any case. Parts: M12.
- **A worker that dies.** A panic ends the program, as before. No slot is lost quietly.
- **Sockets.** A worker holds one permit at most and gives the lookup's back before it connects. The worst moment is 5 permits, parked connections included, and those are closed for whoever needs one. The kernel gives 6, and a
  closed socket leaves its count at once. Lookups stand beside the 6.
  So the kernel's own limit for a program is not met by reading. The machine's limit (24 for all programs) can be: it is asked again for 5 s, then "No connection is free".
- **Lookups.** All back loads and parts have one together; the tab on view needs no turn. A page that began its lookup on view and was then left holds a second one, so a third can wait. One lookup lasts about 2 s and the wait is
  asked again for 10 s. No refusal in the middle of a page was found.

## 2. Reserved room (M4)

| what the server says | what happens |
|---|---|
| nothing, or no number | claim 0; it grows with what comes |
| too small | the claim grows with what comes (`room`) |
| too large | the claim stands until the end, then `whole` sets the true length, or the load fails and the claim goes |
| over 512 MB | refused before a file is made |

Sums saturate. The claim leaves `live` with the file on every end: error, Esc, tab closed, page left, program end. Of two that do not fit the second is told and the first goes on.

## 3. Removal (M3)

- A tab closed while its load writes: the next `has_time` is false, the write fails, the same worker puts the name in `left`. No write comes after it.
- Exit while a removal is queued or under way: `remove_all` takes `left` too. A second removal of the same file gets "not there", which counts as gone.
- A load that ends after `remove_all`: its name is no longer in `live`, so it removes the file itself.
- A crash, Log Out, power: the file stays, sealed under a key that only memory had. The next Aether sweeps it.
- The window's thread asks the disk for nothing here except at the program's end, or when there is no memory for a name.

## 4. Sentences (M2)

| sentence | where | true in its case |
|---|---|---|
| "... Aether must keep it in your home folder for a while, and Aether is not allowed to write there." | ua/pdf.rs:317, from net.rs `write` on -13 | yes |
| "... does not fit beside those that are open or loading. Close one of them and try again." | ua/pdf.rs:314 | yes |
| "Waiting for other tabs..." | ua/main.rs:915; status line and tab name | yes, but for M10 |

No code stands in any of the three. The address after "Waiting" is drawn by the same road as after "Loading", never raw.

## 5. The lane (M5)

- `UNAOS_TESTF=0` is on both entries, exported, and on the builder's line for both boots. cargo runs `--offline`. Nothing is fetched.
- Both boots have `UNAOS_NET=isolated`. The script looks at the running QEMU's arguments before its first instruction and refuses one without `restrict=on`.
- The disk step fails on no bytes and on no names. By the builder's word it was not seen to fail.
- The FAT part checks that the root is FAT, then wants both the -13 and the sentence. One step in it looks too late: M14.

## 6. Guarded files

player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs, all kernel source, kernelwall.registry, budget_core/src: not in the delta. No new `unsafe`: the word is in no added line of code.

## 7. JOIN.md against exec-join b5ab3bf13

The trial merge gives the same seven conflicted files as with 853a465c8, with the same number of conflicts in each. The four commits since change kernel files, una-abi, the ledger and the registry, and nothing of Aether.
spool.rs and pdf.rs come out as this branch's, byte for byte. fetchseq.rs merges by itself and keeps `may_name` beside `twin`. The table's row for each file fits what git marks.
In wiring.rs git marks one conflict of some 1,500 lines: exec-join's side is only `a_page_of_the_web_holds_no_file`; everything else in it is this branch's and stays.

## Not read

vein_ring3 beyond the calls named; smoltcp; the kernel's socket code beyond the limits, close and lookup; aarch64's handover of a killed program's threads; tls_core, http_core (what its readers allocate while five bodies come in at once,
in a heap of 64 MiB, was not counted); the reader cores; layout; the builder's main.rs (how it makes the FAT boot's kernel); most of the older lane steps; the event loop conflict in main.rs beyond its first lines;
screens and raw serial logs; LAWS.md.
