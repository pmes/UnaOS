# Review of exec-readers fc202fdde (delta 5ee63d501..fc202fdde)

All of this is by reading, by SHA. Nothing was built, run or tested; the gate was not run. One count was made by `size-fc202fdde.py` beside
this file: `lex2` and `size_of` of kernelwall-check.py, applied to blobs from `git show`. `git merge-tree --write-tree` was used twice.
The first review already has an R10 and an R11, so the new findings here begin at **R12**.
`ua/` = unaos/crates/user-aether/src, `dx/` = unaos/libs/media/demux_core/src, `k/` = unaos/crates/kernel/src.

## Verdict

- **May fc202fdde be pushed? Yes.** No HIGH. The one MEDIUM (R12) is a question about the wall for the seat, not a fault in code.
- **May it be merged into the tree that boots on a real MacBook Pro? Yes, with JOIN.md done by hand (J1, J2, J3 and the conflicts), and R12 answered in the same merge.** In what changed in the kernel, and on the kernel's road through demux_core, I found no new panic, no new allocation and no new deadlock.
- Do not ship fc202fdde by itself as a browser: see R15.

## 1. The kernel's road through demux_core

The kernel's direct callers: `k/fs/filetype.rs`:81, 97 (`mime::mime_of`), 468 (`mime::iso_box_header`), 488 (`mime::iso_mime`), 534 (`probe`).
Indirect: `audio_core::mime_of` and `route` ask `demux_core::probe` (audio_core lib.rs:496). type_core names only the four type strings of `mime`.
pixel_core does not depend on demux_core. The kernel does not name `Demuxer`, `open*`, `Damage` or `audio_core::container`.

Reached from there: `probe` (lib.rs:374), all of mime.rs, `mkv::read_id`, `mkv::read_vint`, `read::Reader`, `mp4::each`, `mp4::first`.
**None of them is changed.** mime.rs, mp4.rs and read.rs are the same as at 07c8fa0ac, and no hunk in mkv.rs or lib.rs touches the functions named.
`Format` and `TrackKind` are unchanged. So the sniff gives the same answer for every file, and no success became an error.

Every changed line, all off that road:

| place | what | arithmetic, loops, memory, panic |
|---|---|---|
| dx/at.rs:498, 502, 532, 543 | `went` after a packet, or at the end | none; does nothing unless the open is by Cluster |
| dx/lib.rs `share`, `Lazy::shared`, `Lazy::hurt` | a share gets a way of its own | one `Arc::new` of some 150 bytes, infallible, ring 3 only |
| dx/lib.rs `rewind`, `load_at_probed`: `sought` | the way begins anew | none. Every by-Cluster seek goes through one of the two |
| dx/lib.rs:941 | a read past `open_read`: `TooBig`, was `Invalid` | none. Needs a metered open, which is by Cluster only (:926) |
| dx/mkv.rs `Damage`, `Here`, `goes_by`, `add`, `note` | 16 places, atomics | loops of 16; the index is `% HERE`; `p + 1` and `from + 1` are places in a file, so they cannot wrap |

The two commit messages say the kernel's road is untouched. By reading that is right.
Nit: dx/mkv.rs:1096 still says `hurt` is "one record for every reader"; the way in it is each reader's own now.

## 2. R1 to R9

| | state | where |
|---|---|---|
| R1 | answered by a decision, not by raises: LEDGER SR10750, SR10751, QUEUE KWALL-PICTURE-DEBT | see R12 |
| R2 | **closed.** pixel_core webp.rs:385 `budget.made`, budget.rs:251. The heap is asked once, by vp8_core at each buffer. The work is still charged before the decode (`budget.work`), and the decoder gets `budget.room()` and the live heap. The same fault stands in svg.rs: R13 | |
| R3 | closed: user-stria main.rs `seek` and `news` call `untell` | |
| R4 | closed: ahead.rs `jump` clears `said` and `cut` | |
| R5 | closed: edl/play.rs `refusal`, source.rs `ends_early`. The branch says a clip over the joint stops with `Short` and does not hold its last picture. timeline_core render/video.rs:426 says the same; the first review was wrong there | |
| R6 | closed: source.rs `went` after each packet and each block; `anew` counts again; the sentences claim less | |
| R7 | closed: `TooBig` gives `TooLarge`, "This file is too large for Stria." | |
| R8 | closed: source.rs:309 passes a memory refusal on | |
| R9 | closed: k/video/facet.rs:1125-1130, k/video/wallpaper.rs `owes` | |
| R10 (nits) | closed: main.rs head comment, source.rs:171 | |

## 3. The merge 0cdc3a76c

Compared with git's own trial merge of the two parents, only the conflicts, after-pixelsize.patch, the S51 word and its test, the docs and the registry differ. I found nothing dropped from either side in user-aether.

- **Picture decodes:** both have the pixel branch's budget: ua/main.rs:614 (icon) and :1227, :1243 (pictures). No plain `pixel_core::decode` in user-aether.
- **Decoded bytes:** one place, ua/net.rs:635, `decode_within(.., BODY_MAX)`. All bodies pass `go`. Raw bodies are held to `BODY_MAX` in `Body::add`.
- **S51:** `"body-memory"` is in the list in ua/net.rs `go`, with a test. A memory refusal while decoding comes after `asking` is taken, so it marks no host either.
- **main.rs:** `page.pdf = None` first, `source` only from bytes of a network page, `dirty` cleared before and `|= more` after, `quit` before the panic handler. Right.
- **net.rs:** one `go(url, may, sub)`; only `fetch_page` may write to the disk; a page's part never does. The site is put back before `Long` is taken out. Right.
- **pdf.rs:** `refused_page` with `address_text`. Right.
- **S54:** closed. `seal` answers, `append` fails before it writes, `read_at` gives nothing. One caller each.
- **S52:** measured again: see part 4.
- **`resolve`:** this tree has only the old one (ua/main.rs:466). exec-join's rule is not in it, and neither parent had it, so nothing came back. See R15.

## 4. The wall

- `git diff 5ee63d501 fc202fdde -- unaos/scripts` is **empty**. No registry line changed. The row `raise crate:svg_core` is gone; svg_core stands at 227573.
- My counts at fc202fdde, against the rows:

| | ceiling | size | over |
|---|---|---|---|
| fs/filetype.rs | 15893 | 15934 | 41 |
| video/facet.rs | 48177 | 48287 | 110 |
| video/wallpaper.rs | 25300 | 25665 | 365 |
| video/quarry/quicklook.rs | 14079 | 14494 | 415 |
| video/quarry/millercols.rs | 17586 | 17922 | 336 |
| pixel_core | 332914 | 335373 | 2459 |
| svg_core | 227573 | 305125 | 77552 |

These are the seven the builder reports, to the byte. budget_core, vp8_core and yuv_core are red too, with no row (CODECSIZE-WALL-ROWS). That is ten lines.
**The 42 I cannot judge from the registry:** no document in the delta lists the other 32. Whoever pushes should keep the gate's whole output.

## 5. The kernel

Two files, eight added lines, one commit (6e5f47bd9).
- wallpaper.rs `owes`: one atomic load.
- facet.rs `service`: keys other than Next, Prev and Delete go back on the queue while a request is owed. `push_cmd` takes one lock, holds at most 16, and no other lock is held there. The queue is drained each pass, so it does not grow. The branch is left when a job takes the request.
- pathauth.rs is the base's blob (daee67159).

## 6. Bytes

- budget_core/src (unaos/libs/sys): the same tree, 30e178d2f, at ee738cd63 and fc202fdde.
- player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs: no change across 48f9cd707..fc202fdde.

## 7. JOIN.md

J1, J2, J3, the "memory" read error and every conflict note of the first review are in it. The boot tree's tip 5cd39ea6f has two commits more than 281b69eda (comments and LEDGER only), so the notes hold; deskprog.rs:474 is still the line. No ledger id is newly used by both sides.

`git merge-tree` of 5cd39ea6f and fc202fdde: tree 449693728, eight conflicts, the same eight files:

| file | the result must keep |
|---|---|
| docs/dev/LEDGER.md | every row of both |
| docs/dev/QUEUE.md | exec-join's WCVERIFY row, all rows of exec-readers |
| k/video/facet.rs (3) | `LISTED` emptied, then `close_begin`/`close_end`; the empty arm for Next, Prev, Delete; `ok` with `late_ok` and exec-join's print |
| k/video/wmcap.rs | exec-join's file; the `"memory"` answer carried to deskprog.rs:474 |
| ua/chrome.rs | `net::given`, then `read_volume(p).is_ok()` |
| ua/main.rs (3 markers, 2 places) | `net::icon` with `file-refused`, `net::picture`; then `fetch_sub` or `read_volume`; both budgeted decodes |
| ua/net.rs | `pageaddr` and its exports, and `stand` for the test |
| kernelwall.registry | see R12 |

Not marked by git, seen in the merged tree: facet.rs:1808 and wallpaper.rs:301 call `crate::video::notify(..)` (J1); ua/main.rs:540, `subresource`, calls `resolve` (J2). Both are in JOIN.md. What it misses: R12 (second part) and R14.

## Findings

**R12, MEDIUM (process, the seat's decision). The row `raise crate:pixel_core ceiling=332914 ledger=SR10625` IS the same kind of loosening the seat now forbids.**
unaos/scripts/kernelwall.registry:607. It came from exec-pixelsize: begun in c5c2eb2e8, at this figure since 78c29b02d, and here since merge b3e2055d0. The pixelsize review saw it (REVIEW-78c29b02d.md, "199302 to 332914, tests counted") and did not object; the first readers review and the docsize review saw it too.
It lifts the limit by 133,612 bytes for picture decoders, which are not kernel business: more than the 77,391 of the svg_core row that was refused. It has the form LAWS.md:39-41 allows (an owner other than Stria, a ledger row that names it), and so had svg_core's.
It is not alone. Against 48f9cd707 this tree also raises facet.rs (43405 to 48177), wallpaper.rs (21769 to 25300), quicklook.rs (11229 to 14079), attrcols.rs, millercols.rs, facet_raw.rs, facet_anim.rs, raw_core (new row) and font_core (new row, 1097447). appres.rs and fat.rs are raised too; fat.rs is file system work.
Case: someone reads SR10750, "no ceiling is raised", and takes pixel_core's debt as 2,459 bytes. Against the wall before this work it is 136,071.
JOIN.md adds to it: it says "exec-join's rows" and "no ceiling is raised", but git marks only facet and wallpaper as conflicts there. The raises of quicklook, millercols, pixel_core and font_core come through unmarked. Taking exec-join's side gives a mix of old and new limits, and SR10750's figures then fit neither.
Cure: the seat says one of two things and it is written in SR10750 and JOIN.md: the older picture raises stay as they are, or they go back to 48f9cd707's figures and stay red.

**R13, LOW. An SVG that was drawn can be refused for memory it already has: R2 again, in new code.** unaos/libs/media/pixel_core/src/svg.rs, `render`, last lines: `budget.take(rgba.len())` after svg_core made the picture. `take` asks the live heap for the same bytes a second time.
Case: a kernel built with UNAOS_SVG, a 2000 x 2000 SVG: 16 MB are made, and 16 MB more over `keep` must be free, or the person reads that there is not enough memory. No PC image sets UNAOS_SVG, and a hosted caller has no live heap, so nobody meets it today. Cure: `budget.made(..)`.

**R14, LOW (join). The host test `elf_chrome` may not link after the join.** handlers/aether/Cargo.toml:75 builds ua/main.rs itself as a test. exec-join's `_start` calls `stack_bytes()` (merged main.rs:205, :862), whose assembly names `__una_stack_bytes`, a symbol only arroyo's linker line defines.
Case: `cargo test --test elf_chrome` on the joined tree ends with an undefined symbol, if the compiler keeps `_start` in the test. I did not try it. JOIN.md speaks only of `reach` and `pageaddr`, which come in through main.rs. Cure: under `cfg(test)`, `stack_bytes` answers `style::NEED_STACK as u64`.

**R15, LOW here, older than the branch; a condition for shipping. In fc202fdde alone a page of the web can still name the person's files.** ua/main.rs:466 `resolve`, used at :515 (pictures, icon) and :635 (links).
Case: a page on http has `<img src="file:///home/u/x.png">`; the file is read and shown in the page. Aether runs no script, so I saw no way for the page to send it out. 48f9cd707 does the same. exec-join cures it (SR10590); J2 is what keeps it cured.

**R16, nit. A zoom key can outlive Log Out.** k/video/facet.rs:1127: a pass on another task can put its keys back after `session_end` cleared the queue. Case: the next person's first picture opens zoomed one step. Cure: put back only when `ERA` is still `era`.

## Not read

- svg_core and pdf_core as a whole: reviewed at ee475f916. Here only what the merge and the patch changed in them (jpeg_at, `Placed`, `WHOLE_ONLY`, svg.rs of pixel_core). Whether the time a picture takes changed was not looked at.
- The bodies of the tests, except the ones named; the digest files; the rest of demux_core (mkv.rs between eb5fe3ca9 and 07c8fa0ac, as the first review says).
- By-Cluster damage at more than 16 places between two packets: the record keeps the last 16, and I did not trace what is said then.
- exec-join's own changes beyond the conflicts, main.rs, net.rs, pageaddr.rs and the lines named; the kernel's code around facet's `service`.
- LEDGER and QUEUE text beyond the rows named; LAWS.md beyond the lines named.
- Whether this tree or the joined one builds: not tried.
