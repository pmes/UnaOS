# REVIEW ee475f916 (exec-docsize round 6 and its closing step, delta 8614f0f89..ee475f916)

All of this is by reading, except the few measurements listed under "What I ran". No build, no test, no QEMU. "Estimate" marks my own figures.
Paths: `ua/` = unaos/crates/user-aether/src, `pdf/` = unaos/libs/web/pdf_core, `k/` = unaos/crates/kernel/src.

## Verdict
- **Push ee475f916 as the branch's final tip: yes.** No HIGH and no MEDIUM in the branch itself.
- **Merge into exec-readers (tip now 6e5f47bd9, UNAOS_SVG off): yes, with `after-pixelsize.patch` in the same merge and these three things done in it:**
  1. S51: add `"body-memory"` to exec-readers' list of failures that do not mark a host as silent.
  2. S52: measure two wall rows again, svg_core and pixel_core. MERGE.md names only svg_core.
  3. The hand merge as in point 6.
- One question for the seat, not a defect: the svg_core `raise` row (point 1).

## 1. The kernel and the wall
- `git diff --name-only 48f9cd707 ee475f916 -- unaos/crates/kernel` is **empty**. pathauth.rs is the same blob at both (daee67159). The edit lives only in the history (b3caa04f9, fc09fb2fc, f2b862ae9, undone by 6a1131702).
- Registry against 48f9cd707: **one line added, nothing else**: `raise crate:svg_core ceiling=304964 ledger=SR10650`.
- pathauth.rs's row says `size=42941`. I measured the restored file with the checker's own lexer: 42941. Not stale.
- **Is svg_core linked into the kernel?** Only through `pixel_core`'s feature `svg`, which the kernel feature `svg` turns on (k/../Cargo.toml:3908), which UNAOS_SVG sets (unaos/arroyo:1373, :13128). Neither PC image line sets it. The checker counts the crate anyway (registry:71, `via svg_core ... APP-DEBT`).
- **What a `raise` row does.** For an APP-DEBT crate the limit becomes the larger of the row's `size=` and the raise's `ceiling=` (kernelwall-check.py:1391-1404). The size must equal it: larger is red, smaller is red too. It needs a ledger row that names the crate, and it is printed for the merge review (:1620).
- **Is it a loosening? By the letter, yes:** the limit goes from 227573 to 304964, +77391, bytes without comments and white space. It is the form LAWS §0 (R142) gives for the growth of app debt with an owner other than Stria, and SR10650 names the crate and the figure. It does not touch a KERNEL file or a KERNEL limit. An earlier review estimated 34,000 of it as library and 43,000 as tests.
- The library part is the bound that stops a small hostile SVG from hanging a kernel built with UNAOS_SVG. I read that as kernel business. The tests are counted only because the checker counts the whole crate folder. **The seat should say yes or no to this row knowingly.** The strict way out is to move svg_core's tests out of its folder.
- **Earlier reviews saw it:** REVIEW-7d3682635 (:190, 289636), REVIEW-6299be0d2 (:106, 301008), REVIEW-e71bba235 (:79-80, 304964, "honest"). REVIEW-8614f0f89 did not mention it. It has not changed since e71bba235, and svg_core has not either.

## 2. The QEMU record against the claims
| claim | in the record | reading |
|---|---|---|
| sealed while open | hexdump of the first 64 bytes, no `25 50 44 46` | backed, for 64 bytes. It was copied from the screen; it is not a log line and does not say which file |
| tab close removes | b: unlink ok, `spool removed files=0 left=0`, `ls` 0 files | backed |
| menu Quit removes | c1: `close-request`, `removed-all files=1 left=0`, `answer=closed after_ms=50`, `ls` 0 files | backed |
| the close button does not | c2: `settle=killed`, the file is still there, next start sweeps it | backed, said openly |
| Log Out leaves it, next start sweeps | d in two halves | backed. Between them the shell refused to start Aether (`-EAGAIN`); said openly |
| power cut | e: guest killed, file there at the next boot, then swept | backed for a killed guest. With `cache=unsafe` on a living host that is not a real power cut: no block was lost |
| a second Aether leaves the first's file | f: `swept files=0 left=1`, `ls` 1 file | backed, by bus tag only |

- **Whole?** Each case ends in its own `ls` line. It is a selection by awk; no raw log is in the tree and no line marks the end of a run, so I cannot say more.
- **Not of the tip.** It ran with the kernel edit that was undone. The code of AETHER.ELF and of every library is the same as at the tip; pathauth.rs alone differs. The record says so. What it cannot show is the speed with a line for each write (S53).
- **Never run:** the road without a registry (tag 0, window number), a removal that meets a busy disk, a load that ends at the time limit after the cures, aarch64.

## 3. The sealing and the sweep
**The sealing holds.**
- `Volume::append` (ua/pdf.rs:135) seals the buffer once, before the loop. The busy loop (:147-152) sends the same `part` at the same offset. No second seal, no other bytes at that position.
- `self.len` moves only by a whole written part. A short write or an error returns `Err`; the buffer was taken out of `kept` (ua/net.rs:257), `done` skips its last write, and the file is dropped. Nothing more is sealed under that number.
- The rest that is not a whole 32 KiB is kept in clear in memory and sealed once, when it is written.
- Each redirect hop and each new connection makes a new `Own` with a new number (ua/spool.rs:198). Two files made in the same millisecond can have one name but never one nonce.
- 512 MB is far below the counter's 256 GiB.

**Can a live instance's file be removed? I found no road.**
- With a registry: only status 0 counts as "nobody's" (spool.rs:72). A living owner gives EEXIST, a full table ENOSPC, no memory ENOMEM: the file stays.
- EINVAL counts as "no registry" (:77). In k/bus_route.rs:168-180 REGISTER gives EINVAL only for an empty, too long or doubled list; one tag is none of these.
- Without a tag: `SYS_WIN_SET_TITLE` with no text answers EBADF only for a free row, EACCES for another's (x86 syscall.rs:33492, aarch64 :30611), before it changes anything. A living Aether keeps its window, so its number is never free.
- The time in the name comes from the kernel's one tick, so a living file is never "later than now".

## 4. The three test figures
- **64 MiB: restored for three of the seven lying files, not for all** (pdf/tests/ranges.rs:415-421). The other four are held to 164.2 MB (156.6 MiB; it was 160 MiB), derived from the prices in the code. The builder measured 163.8 MB. That is honest and written down in sites.txt, but "restored" alone says too much. See S55.
- **14: restored everywhere in tests/scans.rs, with a real cure.** pdf/src/render/image.rs:339-352: a reduced picture may take up to three quarters of the free room, less one byte for each pixel painted, where it was half. So a 200 dpi A4 scan keeps one sample for each pixel of the page. Measured by the builder: 6.3 to 13.6. The guard for 8 x 8 blocks is still 40.
- **The screenshot: honestly marked, not weakened.** It is 1920 x 1080 again. In the program's room the test asserts the refusal by name (`["budget"]`, scans.rs:234) and judges the picture at 14 in 32 MiB (:235). Three smaller sizes are still judged in the program's room. QUEUE PDFWIDECANVAS has it. The program's window is 288 px at most.

## 5. S43-S50 and the two conditions
| | state | where |
|---|---|---|
| S43 | closed | ua/pdf.rs:99-107, three sentences. A pulled stick answers ENODEV (k/fs/attrsys.rs:22, k/fs/vfs.rs:673) |
| S44 | closed | http_core encoding.rs:181-190, :717; ua/net.rs:522-532. It opens S51 at the merge |
| S45 | closed | ua/spool.rs:71-80 |
| S46 | closed, not run | ua/spool.rs:83, :98, :193 |
| S47 | closed but for some 16 MB for each Aether that loads | ua/spool.rs:167, :212 |
| S48 | closed | pdf/src/tree.rs:138-146, :222; test ranges.rs:251 |
| S49 | **open, queued** (PATHWRITE-LINE-RATE): the cure was the kernel edit that was undone | k/fs/pathauth.rs:42 |
| S50 | closed for the program's own ends | ua/spool.rs:139, :187. Not where the kernel kills it |
| condition 1, QEMU | met, with the limits of point 2 | |
| condition 2, picture decodes | named with both call sites in MERGE.md; git already gives the right result at both (point 6) | |

**sentences.md, only the marked rows**
| sentence | mark | proposed |
|---|---|---|
| "... this one does not fit beside those that are open. Close one of them and try again." | **FALSE-POSSIBLE**, rare: what fills the folder can be a dead Aether's file that is kept because its window number is in use, or one a busy disk did not let go. Then nothing is open to close | "... does not fit beside those already there. Close other PDFs, or try again later." |
| "This PDF took too long to load." | sentence true; its **row is UNCLEAR**: it also shows when the disk stays busy for 30 s | add to the row: "or the disk was busy for 30 s" |

## 6. The merge into exec-readers
- exec-readers has moved from 5ee63d501 to **6e5f47bd9**. It holds exec-pixelsize 78c29b02d and exec-fontsize a0e53bda7. The same five files conflict against either tip.
- After the trial merge `after-pixelsize.patch` applies to all 14 files (dry run on copies).
- **Both picture decodes come out right without a hand:** `decode_first_frame_within` with `still_of(PICTURES ...)` and `subresource`, in `favicon` and `image_inputs`. No plain `pixel_core::decode` is left in user-aether.

| file | what each side did | the result must keep |
|---|---|---|
| docs/dev/LEDGER.md | both added rows at one place | every row of both |
| ua/main.rs, `load` | readers keeps a copy of the page's bytes for Save (`source`); docsize drops the old PDF first and fetches through `pdf::fetch` | `page.pdf = None` first, then `pdf::fetch`, then `source` only from `Got::Bytes` of a network page |
| ua/main.rs, drawing | readers clears `app.dirty` **before** drawing, so that glyphs put off set it again; docsize sets it from `more` **after** | clear before, `let mut more = false`, and after it `app.dirty \|= more`. A plain `=` loses the text that was put off |
| ua/main.rs, panic handler | readers put `#[cfg(not(test))]` on it; docsize put `quit` before it | `quit`, then the attribute directly on the panic handler |
| ua/net.rs, `Elf` | readers added `sub`, `dead`, `asking` and `connecting`; docsize added `long` | all fields and functions |
| ua/net.rs, `go` / `fetch_by` | readers: a part of a page is its own kind of fetch; docsize: a long PDF may go to the disk | one `go(url, may, sub)`; only `fetch_page` says `may = true`; readers' test stand; hosts are noted, the site is put back, then `Long` is taken out. **And S51** |
| ua/pdf.rs, refused page | readers shows the address through `elide::address_text`; docsize moved the page into `refused_page` | `refused_page`, with `address_text` in it |
| kernelwall.registry | one `raise` row each (font_core, svg_core) | both, and the figures of S52 |

## 7. Guarded files, crates, unsafe
- player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs: no change across 48f9cd707..ee475f916.
- Cargo.lock: one line, `crypto_core`, a crate of this tree. Nothing from outside.
- One `unsafe` in the added lines of user-aether and pdf_core's sources, spool.rs:66, the one the last review saw.

## Findings (all LOW; S51 and S52 must be done in the merge)

**S51. LOW here, a merge condition. After the merge, one picture without memory stops all pictures of its host.**
docsize gives a new failure, `"body-memory"` (ua/net.rs:229, :251), while the answer is still coming in. exec-readers notes a host as silent for every failure but five it lists (its net.rs:451), and `body-memory` is not among them. At that point `asking` is still set: it is cleared only after a whole exchange.
Case: a page with 20 pictures from one host, the third is 3.5 MB and there is no room for it. The other 17 are refused unasked and show as failed.
git reports a conflict beside this line, not in it, and MERGE.md does not name it. Cure: add `"body-memory"` to that `matches!`.

**S52. LOW, a merge condition. Two wall rows will be wrong after the merge; MERGE.md names one.**
Measured with the checker's own lexer on copies (it gives the registered figures for svg_core, pixel_core and pathauth.rs at ee475f916 exactly):

| crate | row after the merge | measured after merge and patch |
|---|---|---|
| svg_core | 304964 | 305125 |
| pixel_core | 332914 | 335373 |

pixel_core is already 334594 on exec-readers itself, over its row (SR10625), before docsize comes in. By reading, the gate is red there today for that. The patch adds 779 more through pixel_core/src/svg.rs. The ledger rows SR10650 and SR10625 carry figures too. Measure again after the hand merge.

**S53. LOW, a limit to know, not a regression. The 120 s end a load long before 512 MB.**
In the record 202 writes of 32 KiB took 33 to 53 s, so 0.16 to 0.26 s each; 8.0 MB took 103 s in all. At that writing speed some 15 to 20 MB is the most, with a fast network (estimate). 512 MB in 120 s needs under 7.3 ms for each write. The record's disk ran without flushes and without the line for each write, so the tip is slower on a real port.
Case: a 40 MB manual: two minutes without an answer, then "This PDF took too long to load."
Before this branch every PDF over 4 MB from the network was refused, so nobody loses by it. QUEUE PDFNETPROGRESS and PATHWRITE-LINE-RATE have the parts. Say to the owner "PDFs of some 10 MB", not "512 MB", until it is timed on metal.

**S54. LOW. `seal` without a key writes in clear.**
ua/spool.rs:205 returns without a word when the key is gone, and `append` then writes the bare bytes. By reading nothing writes after `remove_all`, which only `quit` and the panic handler call, and both end the program. A later caller of `remove_all` would put a bank statement on the disk in clear. Cure when the file is next touched: `seal` returns `bool`, and `append` fails.

**S55. LOW, words. "The 64 MiB limit is restored" is true for three of seven files.**
pdf/tests/ranges.rs:415. The other four may read 156.6 MiB, by a derived figure. The test's comment and sites.txt say it right; a summary should too.

## Not read
The TLS road; conn, h2, hpack and cookies of http_core; the decoders of pixel_core; crypto_core beyond `at`; svg_core (unchanged since e71bba235); the bodies of the hostile and digest tests; handlers/aether; UnaFS below `write_as`; the kernel's kill path on aarch64; `stand.rs` of exec-readers and its tests; exec-readers' own changes beyond user-aether, the registry and pixel_core's size; the rest of LAWS.md past its first part. That the merged tree compiles was not tried.

## What I ran
Git reads; `git merge-tree --write-tree` twice; `patch` on copies in this folder; the size function of kernelwall-check.py on copies in this folder (a count of bytes, not the gate). The copies are removed. No branch, index or working file was changed.
