# REVIEW e71bba235 (exec-docsize round 4, delta 6299be0d2..e71bba235)

All of this is by reading. Nothing was built, run or timed. Times and capacities marked "estimate" are mine; other figures are the builder's or are sums of constants in the code.
Paths: `pdf/` = unaos/libs/web/pdf_core/src, `svg/` = unaos/libs/media/svg_core/src, `ua/` = unaos/crates/user-aether/src.

## Verdict
- **Push e71bba235 as a branch: yes.**
- **Merge into the tree that boots (with exec-pixelsize and exec-fontsize, `after-pixelsize.patch` in the same merge, UNAOS_SVG off): not yet. Yes once S31, S32 and S33 are cured.** All three are small and all are in AETHER.ELF or pdf_core.
- Nothing I found in this branch reaches the kernel with SVG off. No kernel file is changed. The three conditions are about a person's private files left on the disk, a sentence that is always wrong, and a page that is blank without a word.
- UNAOS_SVG stays off (the conditions of REVIEW-6299be0d2 section 8 are not all met: soft floats untimed, stack unmeasured).

## 1. S21-S30
| | state | where |
|---|---|---|
| S21 | closed | svg/raster.rs:338 `canvas_for` always states the budget; :308 an empty area notes `Stop::Work` and the shape is refused by name. The band is held to 2^26 pixels at :269, which is font_core's own limit. In exec-fontsize `with_budget` is an inherent function, so it is taken before the local trait's. |
| S22 | closed for the cap and the second copy | ua/pdf.rs `View::open`; a named XObject that cannot be read is a grey box, pdf/render/mod.rs:436. The rest is S36. |
| S23 | closed | svg/render.rs:1773 `raster_image`: a picture of a known kind is always drawn, grey when it cannot be shown. The grey box is not noted on the meter; that is the design. |
| S24 | closed | ua/net.rs:209 `is_pdf` (content type or first bytes); ua/pdf.rs `take` |
| S25 | closed | raw, Flate, LZW, RunLength: pdf/render/image.rs:506; fax: filters/ccitt.rs:353, :390; JBIG2 `page_in`; JPX, but see S41. A cut-off JPEG is refused by pixel_core, so it is a grey box. |
| S26 | closed as asked (named) | image.rs:126, :194, :203; QUEUE PDFIMGMASK |
| S27 | **not closed** | the new test for "short of memory" is always true: S32 |
| S28 | closed | the `said!` macro; the feature `joined-pixelsize` replaces the file probe and the patch removes it |
| S29 | closed | pdf/tree.rs:109, :134 |
| S30 | closed | svg/budget.rs:266 `has` asks the heap only for 4 KiB or more |

## 2. The range reader (pdf/source.rs, read whole)
**Sound, by reading:**
- Offsets. The length must fit `isize`. Every offset from the file is compared with the length before it is used (doc.rs:451, xref.rs `section`, `startxref`, /Prev, /XRefStm; /Length against what is left, object.rs:419 on). A block index is only computed for a byte inside the file, so nothing overflows near 2^64.
- Reads across blocks: the loop in `read` (:144). Reads over 16 KiB go past the cache, 32 KiB at a time.
- Short read or a file that shrank: `Volume::read_at` wants every byte, else `Error::Read`. The buffer is not kept, so a zero-filled block is never served as data.
- /Prev and hybrid files: a visited set and 4096 sections. Object streams: once, held, counted.
- /Length that names a stream: it gives no number, so the search for `endstream` runs. /Length that names itself: the `busy` set. Depth is bounded.
- The search for `endstream`: 7 units a byte (4 to read, 3 to look) plus 20,000 a read. The work of one call is 250,000,000 units, so one call reads some 35 MB at most, whatever the file says. That is where "33.4 MB" comes from.
- Linearised files need nothing special: the last `startxref` and /Prev are used. Incremental updates: the newest entry wins.
- AES and RC4 are undone piece by piece, with the one-block hold-back that padding needs.
- Whole files in memory take the old road (`whole()`). One intended change for hosted callers: `pages()` now keeps damaged pages in their place.

**Cost of a page.** Linear. A content stream that decodes to more than 8 MiB is not drawn, and the page says parts are missing: named, but nothing of the text is shown. A cache miss costs 52,768 units, so one call has some 4,700 of them. See S40 for the real disk.

## 3. The spool
| question | answer, by reading |
|---|---|
| Where | `<home>/.cache/aether/pdf-<ms since boot, hex>-<count>` (ua/pdf.rs:99-111). The page cannot choose any part of it. No path traversal. |
| Who makes the folder | the kernel, as the caller (`PATH_W_MKDIRS`), with the first append |
| Who can read it | the home's owner row covers it: another user is refused. Every program running as the same person can read it. |
| How many at once | one for each tab: an inactive tab keeps its page (chrome.rs:668). While a new page loads the old one still holds its file. No total cap: **S34** |
| Freed | on navigation and on closing the tab (Drop). **Not when the browser closes: S31.** After a crash: only at the next long network PDF, and only if a day old. |
| Run, thumbnailed | I found no road that runs it or draws a thumbnail. It has no extension. Its name is in the file system's name index, so a search for "pdf" shows it to its owner. |
| Private mode | AETHER.ELF has none |
| `no-store`, pages behind a login | written in clear. Headers are not looked at. |
| After deletion | UnaFS frees the blocks and does not wipe them (unafs fs.rs:4906 `release_inode`). On a volume with the XTS key slot they are ciphertext on the disk. |
| Compressed answers | the 4 MB limit is on the bytes as sent. **The decoded bytes have no limit: S35** |
| Clock | milliseconds since boot, so setting the time does not move the timers. The sweep uses file time against the wall clock, and does nothing when there is no wall clock. |

## 4. The sentences (14 in `refusal`, 3 in `sorry`, 2 in the status line)
Not marked = true where shown.

| sentence | mark | proposed |
|---|---|---|
| "There is not enough free memory to open this PDF. Closing other programs may help." (too-large) | **FALSE-POSSIBLE**, in fact shown for every too-large PDF (S32) | keep it only for a real shortage; else "This PDF is too large or complex for Aether to open." |
| "There is not enough free memory to show this page. Closing other programs may help." | **FALSE-POSSIBLE**, same | "This page is too large or complex for Aether to show." |
| "Aether saves such PDFs in your home folder while they are open, and there is none now." | **UNCLEAR** | "This PDF is larger than 4 MB. To open it, Aether must keep it in your home folder for a while, and nobody is signed in." |
| "The connection was lost while this PDF was loading." | **FALSE-POSSIBLE**: every other failure lands here, a malformed answer too (net.rs:253) | "This PDF did not arrive completely. Try again." |
| "The server's answer is larger than 4 MB and is not a complete PDF." | **UNCLEAR**: shown when the status is not 200 | "The server did not send the PDF you asked for." |
| "The disk may be full." (net-disk) | true, hedged; also shown when a buffer could not be had | keep |
| status "parts of it could not be drawn" | true when shown; missing after a disk error (S33) | |

"Closing other programs may help." is true only when the kernel's shared pool, not Aether's own 64 MiB window, is what is short.

## 5. after-pixelsize.patch
- Dry run on copies: all 12 files apply, no fuzz, with pixel_core/svg.rs from c6291cf98 and the rest from e71bba235. exec-pixelsize does not touch svg_core or pdf_core.
- font_core did not change between 194500eb5 and 67d152181 (`git diff --stat` is empty). What QUEUE says about the join holds for the new tip. chrome.rs, main.rs and pdf.rs of user-aether did change there; do the three hand conflicts afresh.
- The patch's `jpeg_at` uses the reader that wants all coded bytes in memory: S36.

## 6. Panics, unsafe, digests, guarded files, registry
- No new `unsafe`, `unwrap` or `panic!` in library or program code. New ones are in tests only (a counting allocator).
- `tree_digests.rs` and pdf_core's `digests.rs` assert offline. Ten lines of digests.txt changed, and sites.txt says why.
- player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs and unaos/crates/kernel: no change across 48f9cd707..e71bba235.
- kernelwall.registry: one line, `raise crate:svg_core ceiling=304964`. The unit is bytes without comments and white space. By my rough count the library grew about 34,000 (budget.rs 8,000, render.rs 5,700, filter.rs 3,500, stroke.rs 3,200, raster.rs 2,800, small checks elsewhere). The other 43,000 or so are tests.
- Is the raise honest? Yes: the row names the cause and says tests are in it, and the kernel links the crate only with UNAOS_SVG. It would read better as "library +34k, tests +43k". The patch adds more, so it must be measured again at the merge, as QUEUE says.

## Findings

**S31 HIGH, merge condition. The saved copy of a network PDF stays on the disk when the browser is closed.**
ua/main.rs:899 (Esc) and :1020 (the window's close button) call `exit(0)`, and :1106 (panic) exits too. `Drop` does not run, so `Volume::drop` (ua/pdf.rs:132) never unlinks. The sweep (:148) runs only when this program first saves another long PDF, and only takes files a day old (:88).
Input: open a 300 MB bank or medical PDF behind a login, close the window. 300 MB stay in `.cache/aether` in clear, perhaps for ever. This is the ordinary way to leave, not a crash.
The unlink itself is asked once and its answer is ignored, so a busy disk leaves the file too.
Cure: one `quit()` that unlinks the live and the parked tabs' files; sweep at every start (all of them if no other Aether of this person runs); ask again on a busy answer.

**S32 MEDIUM, merge condition. "Closing other programs may help" is shown for every too-large PDF.**
ua/pdf.rs:208 `short()` is `(free - 4 MiB) / 2 < 32 MiB`, true below 68 MiB free. `free()` is the program's own heap plus what its own window has left, and the window is 64 MiB with the program and stack in it (una-abi `USER_WINDOW_BYTES`; `sys_mem_room` never answers more). So `short()` is always true and both "too large or complex" sentences can never appear.
Input: on an idle machine, a PDF whose catalog stands past 147,000 objects. The person closes everything and nothing changes.
For the same reason a document gets less than 30 MiB, never the 32 the tests use (tests/hostile/open.rs).
Cure: compare with what an empty Aether would have, or ask which limit was met (`Stop::Work`, `Stop::Pixels` and the budget's own bytes are never "short"). Test with the program's own numbers.

**S33 MEDIUM, merge condition. A disk error after opening gives a blank page and no word.**
`File::failed()` is asked only in pdf/doc.rs:135, at opening. Later `Error::Read` is dropped: a content stream (doc.rs:600 `Err(_) => {}`), anything through `get` (:523, null), /Resources (:785).
Input: a PDF on a USB stick, the stick pulled out or one bad sector, then scroll to page 40. The page is white, `refused` is empty, the status line says "Page 40 / 90". It is kept like that. With a font it is a silent change of typeface. Only a picture is named.
Cure: `Document::page` and `draw` compare `failed` before and after, and name "file not read" or return `Error::Read`; do not keep such a page.

**S34 MEDIUM. Network PDFs can fill the disk.**
Each tab may hold 512 MB, with no sum over tabs, no look at the free space, and no look at Content-Length: a server that announces 600 MB is read to 512 MB before it is refused (ua/net.rs:230). A type of `application/pdf` is enough; the first bytes are not checked.
Input: eight links to 500 MB PDFs opened in eight tabs: 4 GB in the home. Each one needs a person's click, so it is not a page's attack by itself.
Cure: one cap for all of Aether's saved files, a share of the free space left alone, refuse by Content-Length first, and ask for `%PDF-` near the start before the first write.

**S35 MEDIUM, old. A compressed answer has no limit on what it becomes.**
ua/net.rs:474 calls http_core `encoding::decode` (encoding.rs:154), which pushes into a Vec without a bound and without a fallible allocation. The comment at net.rs:90 says 4 MB holds for the decoded bytes too; it does not.
Input: 100 KB of gzip that unpack to 100 MB, any content type. Aether ends, with every tab (and, by S31, leaves its files).
Cure: a sink that stops at `BODY_MAX`.

**S36 MEDIUM. "A PDF of any size" stops at one JPEG of some 14 MB.**
pdf/source.rs:420 `coded` brings a picture's coded bytes into the drawing memory in one piece, and that memory is under 14 MiB. A larger one is a grey box; one a little smaller leaves little room to decode in. The test's scans are 0.77 MB each and its largest JPEG is under 8 MB.
Input: an A4 colour page scanned at 600 dpi at high quality, or a 48 megapixel photo, 15 to 25 MB (estimate). Rule: shown smaller, never refused.
Cure: exec-pixelsize already has `decode_reduced_from`, which reads a JPEG a window at a time. Give it a `Source` over `Far`. I found no QUEUE row for it.

**S37 MEDIUM. A damaged large PDF is refused as "too large".**
The recovery pass has three quarters of one call's work (doc.rs:315) and no allowance like `FIRST_LOOK`. In that pass an indirect /Length is not followed, so such streams are read through: 10 units a byte, about 18 MB. With direct lengths each object costs at least one far read: a few thousand objects (estimate).
Input: a 100 MB PDF whose download was cut off, from a writer that uses indirect lengths. It has all its first pages and shows none.
Cure: an allowance for one pass over the file, over several frames, or show the pages found so far and say the file is damaged.

**S38 LOW. A file changed while it is open is not noticed.**
Every read names the path again (ua/pdf.rs:143). If the file is saved anew at the same or a greater length, old offsets meet new bytes: pages go blank or say "cannot read". Cure: compare size, time and id with `stat` when a page is drawn, and reopen.

**S39 LOW. The two minutes are not there for a slow line.**
The deadline is moved only when bytes go to the disk (net.rs:237). The first 4 MB must come within 30 s, with name lookup and TLS. Under about 1.1 Mbit/s every long PDF ends as "took too long to load", though bytes never stopped.

**S40 LOW. The real price of a read is not measured.**
A miss is one system call that looks the path up again and reads 8 KiB. It is charged as 20 microseconds plus the bytes. If a USB stick takes 1 ms (estimate), one call may take 5 s, and the first look at a document, with some 19,000 misses, 20 s, with the window frozen. A good file of more pages than that, each far from the next, loses its last pages to "too large". Appends of 32 KiB are not measured either: at 8 ms each 512 MB would not fit in two minutes.

**S41 LOW. A complete JPEG 2000 picture can be marked as cut off.**
filters/jpx.rs:501: with Psot 0, data that does not end exactly in FFD9 is "part". Input: a good codestream followed by a line end inside /Length. A grey bar covers its lowest 1/32 and the page says parts are missing. Cure: search back over a few trailing bytes.

**S42 LOW.** pdf/crypt.rs:521 and :531 grow buffers without asking (some 32 KiB, a little over what was reserved, so the block doubles). Neither is counted.

## Not read
jbig2.rs, halftone.rs, refine.rs, huffman.rs and mq.rs beyond the diff; most of jpx.rs; annots, font, sig.rs, most of write; colour and function code; svg_core beyond the diff; hostile test bodies; una-res and pdfprobe; pixel_core's decoders on c6291cf98 beyond budget.rs and reduce.rs; the brotli decoder; the kernel's write path below `write_in`; the aarch64 loader; whether the image viewer or another program walks dot folders.

## What I ran
Git reads, one `patch --dry-run` on copies in this folder (removed), and a small count of file sizes. No branch, index or working file was changed.
