# Review of exec-readers 5ee63d501 (four merges onto 48f9cd707, and what was written after them)

Everything here is by reading, by SHA. Nothing was built, run or tested. One count was made by a script of mine, `size.py` beside this file:
it takes `lex2` and `size_of` out of kernelwall-check.py at 5ee63d501 and applies them to blobs from `git show`. It is not the gate.

## Verdict

- **May 5ee63d501 be pushed?** Yes, as code. GATE-KERNELWALL is red on it for more than the one reason the branch names (R1): say so with the push, or add the rows first.
- **May it be merged into the tree that boots on a real MacBook Pro?** Yes, with the join notes below done by hand. No panic, no failed infallible allocation and no new deadlock found in the kernel's differences. Taking git's result and curing only the marked conflicts does NOT give a right tree: two kernel lines with no marker name a function that is gone (J1), and a page of the web could read a file again if `resolve` is brought back to make Aether build (J2).
- **On a real Pi 4?** Yes, the same. As I read its image line it has Quarry and not Facet, so the viewer's part is not in it; Quick Look, the columns and the wallpaper are.

No HIGH. One MEDIUM (process). The rest LOW.

## Findings

**R1, MEDIUM (gate, not code). Six kernel-wall ceilings are passed and no row or record says so.** `unaos/scripts/kernelwall.registry`:555, 578, 602, 607, 629, 1295.
At 78c29b02d each size is its ceiling to the byte. C21, P41 to P43, the demux branch and the plain words then added code; the registry got only font_core's row.

| | ceiling | 5ee63d501 | over |
|---|---|---|---|
| video/facet.rs | 48177 | 48179 | 2 |
| video/wallpaper.rs | 25300 | 25608 | 308 |
| video/quarry/quicklook.rs | 14079 | 14494 | 415 |
| video/quarry/millercols.rs | 17586 | 17922 | 336 |
| fs/filetype.rs | 15893 | 15934 | 41 |
| crate pixel_core | 332914 | 333817 | 903 |

Case: whoever reads "red for budget_core, vp8_core, yuv_core" (QUEUE CODECSIZE-WALL-ROWS) takes the red as known, and these six go by unseen. Cure: raise the six, each with a ledger row, or make the code smaller. Do not count twice: do it on the joined tree (J7). fs/filetype.rs came over with the demux branch, before the merge.

**R2, LOW. A picture that was decoded can be refused for memory it already has.** `unaos/libs/media/pixel_core/src/webp.rs`, `planes`: after `decode_key_frame_within`, `budget.take(held(&yuv))` asks the live heap for bytes that are allocated already. Case: a 3400x2500 lossy WebP on the Pi 4 (keep 16 MiB): its planes are about 12.8 MB, so about 42 MiB must be free and not 29. Between the two the person reads that there is not enough memory. No crash; better than before. Cure: count them without asking the heap.

**R3, LOW. A caption about the end stays over pictures that play.** `user-stria/src/main.rs`:1596 and `seek` (about 1086): `seek` does not clear `telling`. Case: "The film ends here. ..." comes up, the person seeks back at once, and for the rest of 6 s it is drawn into each picture. Cure: `self.telling = None` in `seek`, for the sentences about a stop or an end.

**R4, LOW. "The pictures stopped" can stand beside a film whose pictures go on.** `user-stria/src/ahead.rs`:252-271 (`jump`) clears `top` and `ahead`, not `n.said` and `n.cut`. Case: the look-ahead (line 170) meets an error, and a late jump then succeeds. Cure: clear both when the jump succeeds.

**R5, LOW. An edit does not say that a file ends before its end.** `edl/source.rs`:388 (`passed_over`) asks `Damage::any()`, and a cut before a recording of another kind sets only `other_kind()` (demux_core mkv.rs:1186-1203). Case: two recordings of different sizes joined in one file that states no length; a clip runs over the joint. A clip that starts behind it stops with "A clip runs past the end of its file."; one that straddles it holds the last picture (timeline_core render/video.rs `show`), nothing is said, and an export ends with 0. The film's own window says it rightly. I did not trace what length such a file is given; where the first recording states one, the clip is refused earlier. Cure: `left()` asks `other_kind()` too, with a sentence of its own.

**R6, LOW. An export is called damaged for damage it does not have.** C79, `export.rs`:187-189. The mark goes back to the opening of the edit and to any reader of it, the small pictures too. Case: export 10 s of a film damaged an hour later, after scrolling the editor: "That part is skipped.", exit code 2. The branch's docs say so (QUEUE EXPORT-SKIP-PLACE), but the person's sentence claims more than is known. Wording below.

**R7, LOW. "Damaged" for a file with 32 MiB before its first Cluster.** demux_core lib.rs, `open_indexed_store`: a read past `open_read` becomes `Invalid("no Cluster near the beginning")`, so the person reads "This file is damaged, so it cannot be played." Needs 32 MiB of tables READ, not skipped, so it is rare. Cure: an error whose `why()` is `TooLarge`.

**R8, LOW, older. A memory refusal of the sound probe is hidden.** `edl/source.rs`:299-303, `unwrap_or((t.sample_rate, t.channels))`. Case: a reel in HE-AAC opened when memory is short may play at the wrong rate. Cure: pass a memory refusal on.

**R9, LOW. Two tasks in Facet's `service` can lose keys (P43).** `video/facet.rs` `service`, `wallpaper.rs` `while_waiting`: while one holds the road, the other sees it busy with nothing waiting and returns with the zoom, fit or info keys it had taken off the queue. A key press lost, nothing worse.

**R10, nit.** `main.rs`:20-22 still says a film without room "is decoded here"; ahead.rs says no picture ever is. `edl/source.rs`:160: the comment "Why a reel did not open" stands on `FILES`.

**R11, process.** exec-demuxsize was reviewed at eb5fe3ca9 and merged at 07c8fa0ac. I read the demux_core at.rs, lib.rs and audio_core part of that difference: the read limit is taken off again on every path I followed, a read past it is never told as a disk fault, and the tracks' beginnings are kept in one record for all shares. Its mkv.rs part I read only in places.

## 1. The merges

- 277a4e165 and 1914bb150: plain joins; the second had a conflict in the LEDGER only.
- b3e2055d0: the kernel is the pixel side's to the byte. Facet's source.rs asks for memory first, then the budget, HEIF work and size: right. aether main.rs keeps both the bounded fetch and the budgeted decode. The other files joined from both sides show no hunk that differs from both.
- 73b1f906a: both sides' work is there. The budget is charged before the work; the slow-edit states are the video side's and each has an exit and a sentence; opens are bounded; joined parts end at a head of another kind; late sound is kept; `Film::open`, `pull` and `open_audio` tell memory apart (D42).
- No sentence constant that the code names is gone, and none stands unused. No duplicate function or check in the wrong order found.

## 2. The kernel against 78c29b02d

Six files' worth of difference, all with a reason: filetype.rs (sums that cannot wrap), facet.rs (P43), quicklook.rs (P41, P42), millercols.rs (P42), wallpaper.rs (`while_waiting`, plainer words). `show_message`, `close`, `close_begin`, `close_end`, `closed_free` and `seat` are whole. No caller of FacetError's `say()` is left; `says()` has words for every case.

## 4. After the merges

C21 right (R2 aside). P41 right: the order is panel, pictures, road; I found no path that takes them the other way. P42 right: it asks again only while the card is looked at, so no endless round. P43 right (R9). P47 is tests. C74 and C75 right: one refused picture makes two others smaller at most, `bytes` is given back before the smaller copy is asked for, and the order is kept. C79 small and right in code (R6 is its words). 5ee63d501 is a test, and it goes through the demuxer the program opens.

## 5. Byte checks

- budget_core/src against ee738cd63: no difference. demux_core/src against 07c8fa0ac: no difference.
- player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs: not touched since 48f9cd707.
- Gates: two more (`buffers`, `kernelhost`), none less. HOST_ONLY has `pixel_core:host` for `vp8_core:host`, whose feature is gone. Not a loosening. Every ceiling lower than a parent's is a stricter one; every higher one is a parent's own, with its ledger row. See R1 for what is missing.

## 6. The sentences

| Row | Mark | Better |
|---|---|---|
| Some parts of this edit are damaged and were not shown or heard. | FALSE-POSSIBLE: the damage may lie outside the edit's part (R6) | where only `skipped` is so: "A file this edit uses is damaged in places. Parts of this edit may be missing." |
| Part of a file this edit uses is damaged. That part is skipped. (export) | FALSE-POSSIBLE, the same | "A file this edit uses is damaged in places. Parts of the export may be missing." |
| A clip runs past the end of its file. | FALSE-POSSIBLE at a joint of two kinds (R5) | there: "A clip uses a part of its file that is a recording of another kind." |
| This file is damaged, so it cannot be played. | FALSE-POSSIBLE (R7) | there: "This file is too large for Stria." |
| The film ends here. ... / The pictures stopped: ... | FALSE-POSSIBLE for up to 6 s after a seek (R3), or after a late jump (R4) | the words are good; cure the code |
| Stria found nothing in this file that it can play. | FALSE-POSSIBLE: also said of a sound with no packet "where Stria looked" | "Stria found no picture or sound in this file that it can play." |
| This file has more parts than Stria can open. / The pictures (The sound) stopped: what comes next has more parts than Stria can play. | UNCLEAR: "parts" means nothing to a person | "This file is too long or too complex for Stria." / "... what comes next is too complex for Stria." |
| Some pictures of this film take too much work for Stria and are skipped. ... | UNCLEAR: "work" | "Some pictures of this film are too complex for Stria and are skipped. The picture may look wrong for a while." |
| This edit uses clips in a way that Stria cannot play. | UNCLEAR: nothing to do about it | add the line or the clip's name, where it is known |
| Not saved: a transition is longer than 999 frames. | UNCLEAR: whose limit | "Not saved: an EDL file cannot hold a transition longer than 999 frames." |
| This film (edit) needs more memory than Stria has. / This file needs more memory than Stria has. | DUPLICATE-MEANING, harmless | keep; each names its thing |
| The export could not be made. / The export could not be saved. | DUPLICATE-MEANING to a person | "Stria could not make this kind of export from this edit." for the first |

The other rows: no mark.

The twelve a person will meet most:

1. This file could not be read.
2. This file is damaged, or of a kind Stria cannot play.
3. This file is damaged, so it cannot be played.
4. This file needs more memory than Stria has.
5. Stria cannot play the sound of this film.
6. Stria cannot show the picture of this film. Colour bars are shown instead.
7. Part of this file is damaged. That part is skipped.
8. This computer is too slow to show every picture of this film.
9. Some pictures of this film take too much work for Stria and are skipped. The picture may look wrong for a while.
10. This edit had to pause, because its pictures were not ready in time. It may pause again.
11. Some parts of this edit are damaged and were not shown or heard.
12. Exported N frames to PLACE.

## 7. The next merge: 281b69eda ("join") with 5ee63d501 ("readers")

`git merge-tree` gives tree 99452c03e and the eight conflicts expected. First what git does NOT mark:

- **J1, will not compile.** join took `video::notify(...)` the function away (`video::notify` is a module there) and gave `crate::callout::post`, same arguments. readers calls the function at two lines with no marker: facet.rs `go()` (merged line 1804) and wallpaper.rs `cannot()` (301). Both become `crate::callout::post(...)`.
- **J2, SECURITY.** join took `resolve` out of user-aether main.rs; the file rule (SR10590) is in `net::picture`, `net::icon`, `net::link`, `net::given`. readers' `subresource` (merged line 539) still calls `resolve`. Do not bring `resolve` back: a page of the web could then show the person's files. Let `subresource` take the address already resolved, or the road; `image_inputs` uses `net::picture`, `favicon` uses `net::icon`.
- **J3, privacy, LOW.** join's `LISTED` keeps a folder's names and is emptied by `close()`. In readers the folder is listed on the opening task, so a listing under way at Log Out can fill it again after `close()`; and a window closed by its own button goes through `closed_free`, not `close()`. The next person sees those names only if the same folder is busy. Keep `ERA` with the listing and use it only in the same era; empty it in `closed_free` too.

The conflicts:

- **LEDGER.md**: both add rows at one place. Keep all; no row number is used twice by the join.
- **QUEUE.md**: readers adds rows and closes one after WCVERIFY's row; join changed WCVERIFY's row. Keep join's WCVERIFY row and all of readers' rows.
- **video/facet.rs**, three places. `close()`: join empties `LISTED`, readers splits the close: `LISTED.lock().take()`, then `if let Some(c) = close_begin() { close_end(c); }`. `apply()`: join changed only the notice; keep readers' empty arm for Next, Prev and Delete, and put `callout::post` in `go()` (J1). `imgview_selftest`: readers' `ok` with `late_ok`, and join's line that prints the parts, `late` added. `while_waiting` (P43) is in no conflict; see that it is still there.
- **video/wmcap.rs**: join moved the program's life to deskprog.rs; readers changed one line of the part that left. Take join's file whole, and carry that line to **deskprog.rs:474**: a `mt.read` refused with `FatError::NoMemory` answers `"memory"`, any other `"unreadable"`. deskprog's `start` has the arm that tries `"memory"` again. Without it one moment of short memory turns notifications off for the session.
- **user-aether/chrome.rs**: join resolves the typed address with `net::given`; readers looks with `read_volume`, so typing makes no request. Keep both: `crate::net::given(...)` and `crate::read_volume(p).is_ok()`.
- **user-aether/main.rs**, two places. The icon: join's `net::icon` with its `file-refused` line, then readers' fetch by `fetch_sub` or `read_volume`. The pictures: `net::picture`, then the same fetch, then `decode_first_frame_within(&bytes, &room)`. `pixel_core::decode` with no budget must not come back.
- **user-aether/net.rs**: join adds `pageaddr` and exports `is_net` from it; readers adds the test's `stand`. Keep both. Keep `is_net_scheme` exported only if something still uses it. The test under `elf_chrome` may need `reach` and `pageaddr` as well.
- **kernelwall.registry (J7)**: no side's numbers are right for the joined tree. Take join's rows and its stricter checker, then count again: facet, wallpaper, quicklook, millercols, filetype, settings, shell, fat, allocator, pixel_core, font_core. join's rows for vp8_core (54568) and yuv_core stand on ruling R142, but vp8_core is 74585 by my count at 5ee63d501: a raise. **budget_core: join's SR10696 has no seat form for new app debt, so OWED.md's row with `ceiling=40000` no longer serves: it needs the owner's ruling.** The features of pixel_core are `svg`, not `default,svg`.

## Not read

- demux_core mkv.rs between eb5fe3ca9 and 07c8fa0ac as a whole; font_core, vp8, vp9, av1 and h264 sources; raw_core; pixel_core beyond webp.rs, budget.rs and lib.rs's errors.
- user-stria: selftest.rs beyond the differences, desk.rs, lock.rs, the face; the host's stria and facet beyond the differences; timeline_core beyond the lines named.
- The kernel's older code around the differences, such as sched.rs `aside`, which belongs to the pixel review.
- docs commits 279f2cd47, abfd833a3 and a52b68fd9 beyond the files named; the tests' bodies, except 5ee63d501 and the words' test.
- Whether anything builds or passes: not tried.
