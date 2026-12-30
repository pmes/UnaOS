# Review of exec-aetherload 7088ddadc (delta d82556baa..7088ddadc)

All of this is by reading, by sha. Nothing was built or run. `aether/` is `unaos/crates/user-aether/src/`. Line numbers are those at 7088ddadc
unless another tree is named.

## Verdict

1. **May 7088ddadc be pushed as the branch's final tip? YES.** No finding below needs a change to this branch first.
2. **May it be merged into the tree that boots on a real MacBook Pro? YES, WITH CONDITIONS.** The merge is not mechanical. Taking git's result and
   curing only the marked conflicts can bring back a closed hole (L33). Before the image goes on the machine:
   - `resolve` is gone from Aether's main.rs, and every caller asks `net::link`, `picture`, `icon` or `given` (join notes below);
   - if exec-readers is in the same tree, its `static mut SPOOL` and its use of the one `DEADLINE` are cured (L37);
   - on the merged tree: `./arroyo check`, the kernel wall gate, host tests `elf_text` and `elf_chrome`, `test-sockclose`, and `test-aether-pages`. Run the
     pages lane once more with the trust files on the volume, so that the trust store and four workers are in memory together (L35);
   - the first run on the machine is attended: one https page with several pictures. Read the `:: AETHER: worker stack used=` lines, the `tls=` field
     of the net lines, and `sockets used=0` at the end. **TLS in a worker has not run anywhere yet.**
   - The conditions of REVIEW-78fdd7c90.md stand (K9 to K16; the per-program lookup limit, K12, is not in this merge).

## Findings

**L32, LOW. The sentence for -11 is wrong.** `aether/net.rs:449-452` turns -11 from a lookup into -23, and `why()` (242-251) then says that every network
connection this computer has is taken. From a lookup, -11 means that the four lookup places, shared by all programs, stayed taken for about 2 s a
try. Many sockets may be free.
Case: another program has four lookups out to a DNS server that does not answer. Aether opens `una.example`. The page tells the person that all
connections are taken; closing things that hold connections does not help.
Cure: a sentence of its own ("too many names are being looked up, try again").
Note: -24 can also mean that the program's handle table is full (7 usable). "Aether's own connections" is then not exact. No case found where Aether gets there.

**L33, MEDIUM, FOR THE JOIN. A file rule can be lost in silence.** The hole is old on this branch and closed in the boot tree (SR10590). `aether/main.rs:514-525`
(`resolve`), 754 and 899, and `aether/parts.rs:259`, `296`, `446`: a web page names `file:` and it is read.
Case: `http://a.test/` holds `<img src="file:///home/u/x.png">`. `parts::begin` resolves it to a volume path and `one()` reads it with `read_volume`.
In the trial merge with exec-join, parts.rs has no conflict and still calls `crate::resolve` at 259 and 296. If whoever merges keeps `resolve` to make it
build, it builds, and the hole is back. Remove `resolve` and the compiler names every caller.

**L34, LOW. The fourth permit was never out in QEMU.** runs.txt: `permits_most=3`, and at most 3 connections at the server. The fourth is kept for the document
(`aether/sockets.rs`, SOCKETS=4, PARTS=3). Only the host test `a_socket_is_kept_for_the_page` covers it.
Case not run: three pictures stall, the person opens another page, and it must load at once.
Cure: a lane step that does this and wants `permits_most=4`.

**L35, LOW to MEDIUM, by arithmetic. Memory with four workers.** The limits in `aether/parts.rs` (24 MiB of pictures, 32 MiB of decoding, 12 MiB of trust room) sit in
a 64 MiB heap with page, fonts and 1 MiB of worker stacks. Bodies in flight are up to 4 MiB each, more while they grow. `extend_from_slice` at
`aether/net.rs:324-329` ends the program when memory is out. Decoding gzip or br has no size limit (QUEUE AETHERLOAD-DECODE) and can now happen in four threads.
Case: an https page with three 4 MiB pictures, one of them a small gzip body that grows very large.
Result: the browser ends; the kernel should not. The runs with trust files had a cap of 2, and the cap-4 run had none, so the sum was never tried.
exec-readers' bounded bodies and `decode_within` cure most of it at the join.

**L36, LOW, text only.** Stale: `aether/main.rs:89` ("two at most"); LEDGER SR10735 and SR10736 ("no worker has run in ring 3 yet"); QUEUE RING3THREAD
("takes 2 ... and a third") and AETHERLOAD-DECODE ("three threads").

**L37, MEDIUM, FOR THE JOIN WITH exec-readers. Its code counts on one thread.** At 2dd21cac8:
- `aether/spool.rs:62-67` is `static mut SPOOL` with `state() -> &'static mut`, and its SAFETY line says "AETHER.ELF is single-threaded". Here the document is
  fetched in a worker, while the window thread drops the old page and its file.
  Case: a long PDF is open and another long PDF is loading. Both threads hold `&mut` to the same lists. That is undefined behaviour. spool.rs is new, so git marks nothing.
- `Body::add` in its net.rs stores into the one `DEADLINE`. Here the time belongs to each worker. Kept as it is, one PDF moves the end of other loads.
Cure: put `SPOOL` behind this branch's `Lock` (`aether/thread.rs`), not held across a disk write or a bus call; move the deadline into the worker's own `end()`.

**Notes, no change asked.**
- A tab label still shows a title that looks like an address (`aether/chrome.rs:1890-1896`). Bidi controls are removed. L31 asked only for the two lists.
- In the narrowest field with the keys in it, the not-secure mark is not drawn (`aether/chrome.rs:535-537`). Old.

## The points asked

1. **L26 to L31: answered, by reading.** Tried on paper: many labels, a domain longer than the field, IPv4 and IPv6, one label, public and wildcard suffixes, ports,
   trailing dots, xn-- names, user-info, `file:`, and typing then deleting. The registrable domain is whole in view or the field shows "…". User-info from a page is
   removed; what the person typed shows as typed until commit. Enter on an untouched field follows the page's address and never searches.
2. **Merge afd0686fa: nothing found lost.** No conflict marker is left in arroyo, LEDGER or QUEUE. Both lanes are there with their `case` arms. Both refuse the network
   overrides, use `restrict=on` with no fallback, check the running QEMU's arguments before the guest starts, and set `UNAOS_TESTF=0`. LEDGER has both sides' rows. The
   kernel is byte for byte that of 78fdd7c90 (empty diff).
3. **Cap of 4 under the kernel's 6: holds.** One table counts. A lookup needs a permit as well. Every error path I followed gives the socket back.
4. **Error codes and removed work-arounds.** The sentences for -24, -23 and -19 fit their codes; -11 does not (L32). Nothing found that still leans on the removed work-arounds.
5. **Run record.** One whole run: 70 steps, 200 of 200 reloads, 8 pictures each, `used=0` at the end and no connection left at the server. Everything was plain http.
   "No trust files" means that the certificate store was not on the volume, so no TLS connection could be made and no store was in memory.
   TLS in a worker, by reading: state belongs to the connection, there is no session cache, each worker has its own provider, and the trust store is read-only once loaded under
   a lock. What is left is stack depth: the most seen is 23,936 of 262,144 bytes, over http. The stacks have no guard, so an overflow would write into the heap
   and be seen only at the end of the worker. The damage stays inside the browser.
   The record itself lists as not run: the -23, -24 and -19 sentences in QEMU, TLS in a worker, aarch64, metal, `./arroyo check`, and `test-sockclose` on the merged tree.
6. **Guarded files, a0e53bda7..7088ddadc.** Only vein_ring3's heap.rs changed, and it is as the earlier review saw it. No new `unsafe` outside the kernel in the delta.

## Join notes (trial with `git merge-tree`; no branch or working file was changed)

**Which side has what.** `net::link`, `picture`, `icon` and `given` are in exec-join only (`handlers/aether/src/net/pageaddr.rs`, `security/reach.rs`). This branch has
`resolve`. exec-readers has `resolve` and `subresource`; its own docs/dev/evidence/readers/JOIN.md (J2) says the same as L33.

**So that worker loading keeps the safe functions:**
- `parts.rs:259` asks `net::picture(&page.path, s)`; `parts.rs:296` asks `net::icon` and keeps exec-join's `file-refused` line.
- The address is judged on the window thread before it is queued. Workers get only an address already let through. `one()` keeps `fetch_sub`, with its https rule.
- Links: `net::link`. This includes `leads_to` (this branch's main.rs:899; line 1078 of the trial tree), which is **outside every conflict marker**.
- Address field, command line and second launch: `net::given`. The look beside the page (chrome.rs) is `net::given` and then `read_volume`, so typing makes no request.
- fetchseq.rs merges by itself. Look that the refusal of a redirect to `file:` is still there.
- Afterwards `resolve(` is found nowhere in main.rs, parts.rs, chrome.rs or the tests (wiring.rs calls it too).
- Add a test: a web page with a `file:` picture and a `file:` icon goes through `parts::begin` and nothing is queued.

### With exec-join 5cd39ea6f

| Conflicted file | What must be kept |
|---|---|
| docs/dev/LEDGER.md | Every row of both. |
| aether/chrome.rs | This branch's field and Enter logic; exec-join's `net::given` in it. |
| aether/main.rs | This branch's workers, cancel, stop and `begin_parts`; exec-join's `reach`, `follow_link`, `open_given`, `go_to` and `stack_bytes`. Its `image_inputs` and `favicon`, which fetch on the window thread, go. `go_to` must carry who asked (page or person). |
| aether/net.rs | This branch's permits, per-worker time and shared trust; exec-join's `pageaddr` exports. One `is_net` only. |
| aether/style.rs | This branch's `IMAGES` lock and sizes; exec-join's `MAX_BOX_DEPTH` and `NEED_STACK`. |
| scripts/kernelwall.registry | exec-join's rows plus the sockclose rows (SR10744, SR10745, SR10747, SR10749). Count the sizes again on the merged tree. |

The program's own stack stays 1 MiB in exec-join. Layout must stay on that stack and not move into a 256 KiB worker.

### With exec-readers 2dd21cac8

| Conflicted file | What must be kept |
|---|---|
| docs/dev/LEDGER.md | Every row of both. |
| handlers/aether/tests/elf_chrome/stand.rs | All stand-in hosts of both (`stalls`, `slow`, `long`). |
| aether/main.rs | This branch's worker road. Move into it: `page.pdf = None` before another long read, and a PDF that comes as a file (`Got::File`). `subresource` and `resolve` go. |
| aether/net.rs | This branch's permits and per-worker time; exec-readers' `Body`, `Long`, `decode_within`, and `body-memory` as not the host's fault. No single `DEADLINE` (L37). |
| aether/pdf.rs | exec-readers' `Got` and `Volume`; this branch's content type passed as an argument, not a global. |
| aether/style.rs | This branch's lock; exec-readers' byte count, taken under that lock. One picture budget, not two. |
| scripts/kernelwall.registry | Both; count again. The shell.rs limits differ between the branches. |

Merges with no marker, to be read by hand: vein_ring3's heap.rs (both changed it; exec-readers adds a reserve) and spool.rs (L37).

## Not read

smoltcp; the kernel beyond its socket and lookup answers; the code that saves the FPU registers of each thread (only a comment in sched.rs that says it is per task); tls_core and
crypto_core beyond a search for shared state; html_core's URL parser; layout and bidi; http_core; the raw serial logs and screens (not in git); the middle of the merge's arroyo diff (searched,
not read line by line); exec-join's and exec-readers' own changes beyond what the merge touches; LAWS.md.
