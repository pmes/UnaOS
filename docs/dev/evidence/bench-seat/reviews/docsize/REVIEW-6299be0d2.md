# REVIEW 6299be0d2 (exec-docsize rounds 2 and 3, delta 7d3682635..6299be0d2)

All of this is by reading. Nothing was built, run or timed. Times are the builder's figures or estimates and say which.
Paths: `pdf/` = unaos/libs/web/pdf_core/src, `svg/` = unaos/libs/media/svg_core/src, `ua/` = unaos/crates/user-aether/src.

## Verdict
- **Push 6299be0d2 as a branch: yes.**
- **Merge into the tree that boots (UNAOS_SVG off, with exec-pixelsize and exec-fontsize): not as it stands. Yes once two things are in the same merge:**
  1. `after-pixelsize.patch` is applied. Without it progressive JPEGs over ~2.2 Mpx stay grey boxes, the 12 megapixel test runs and by reading fails, and svg_core's and pdf_core's work is not on pixel_core's budget. `jpeg::decode_scaled` still exists there, so by reading the programs may build without the patch; only svg_core's tests, which call the removed `decode_first_frame`, would not.
  2. S21 is cured. It is a few lines in `svg/raster.rs`, it is in neither the patch nor a git conflict, and it blanks good drawings silently.
- With SVG off I found no new panic, hang or unbounded allocation that reaches the kernel. No kernel file is changed by this branch.
- UNAOS_SVG must stay off (section 8).

## 1. S1-S20
| | state | where |
|---|---|---|
| S1 | closed | svg/xml.rs `internal_subset`, `entity`: at most 4096 entities, each expansion paid, total capped, depth 8. A SYSTEM/PUBLIC entity has no value and using it is an error. Parameter entities are ignored. A DOCTYPE SYSTEM id is skipped as text. The crate has no I/O, so nothing is fetched. |
| S2 | partly | `parse_with`/`render_with` share one Meter. pixel_core/src/svg.rs still uses `Svg::parse` + `render_rgba` until the patch. |
| S3, S4 | closed | svg/render.rs `kids`, `passes` |
| S5 | open here | moved to exec-pixelsize |
| S6 | closed | pdf/lexer.rs:68 `word_at`. The fallback `find` in pdf/object.rs (`parse_indirect_in`) still searches first and pays after; one search is at most the file. |
| S7 | closed by the merge | here an empty fixed block is underpaid about 7 times (700 units a byte against the builder's 6 us). 8983a7ade inflate.rs:412 builds the tables once a stream. |
| S8 | closed | pdf/render/mod.rs:290 `resource`; `Type3::proc_` |
| S9 | mostly closed | table in section 3 |
| S10 | closed in AETHER.ELF, open hosted | pdf/tree.rs; QUEUE PDFHOSTPAGES |
| S11 | needs exec-fontsize | QUEUE GLYPHSTEPS |
| S12 | closed per frame | ua/pdf.rs `frame`; no sum for the document |
| S13 | partly | live heap asked, large buffers fallible; BTreeMaps and some `collect`/`vec!` still infallible |
| S14 | open | QUEUE SVGSOFTFLOAT |
| S15 | open here | closed by the patch |
| S16, S18, S19, S20 | closed | |
| S17 | partly | `Budget::unstated` remains behind `Svg::parse`, `render_rgba`, `Renderer::new`, `apply_css_filter`, `Document::parse` |

## 2. The 8 MB cap
- **Where:** ua/pdf.rs `MAX_BYTES = 8 << 20` for a disk; ua/net.rs:90 `BODY_MAX` = 4 MiB for the network. Hosted Aether: 64 MiB (handlers/aether/src/pdf/mod.rs:77).
- **Old or new:** old. At 48f9cd707 both were 4 MiB. This branch doubles the disk one.
- **Why:** the whole file is read into a Vec, and pdf/doc.rs:167 makes a second whole copy, inside a 64 MiB window that also holds the program, the stack and the page's memory.
- **It is partly nominal: see S22.**
- **To lift it:** six groups of public entry points take the whole file: `Document::parse`/`parse_within`; `xref::find_startxref`/`load_in`/`reconstruct_in`; `object::parse_indirect`/`parse_indirect_in`; `Document::signatures`/`Signature::verify`/`probe_line`; `Document::sign`; `Edit::save_update`/`save_update_encrypted`. After opening, `self.buf` is read for objects at only two places, pdf/doc.rs:414 and :418.
- **Can a windowed reader stand behind the same API? Yes for reading.** Everything above `resolve` and `decode` never sees the file. Needed: a `read_at(offset, buf)` trait; a small block cache; retry with a larger window when an object runs past it; `Stream.data` as a file range that feeds the filters piece by piece. The recovery scan and signature hashing run front to back, so they can stream. JPEG, JPX, JBIG2 and CCITT still need their coded bytes in one piece. The positional read already exists (`vein_ring3::files::read`). A network file must first be spooled to a volume, or fetched by ranges.
- **Cheap first step:** let `Document` own the Vec it is given. That removes one whole copy.
- The object table (about 147,000 objects, QUEUE XREFCOMPACT) is the next wall. QUEUE has PDFLARGEFILE.

## 3. PDF pictures: what a person sees
| kind | seen | full picture held? | bound |
|---|---|---|---|
| Flate, LZW, RunLength, raw; 1/2/4/8/16 bits; PNG and TIFF predictors | full, or the mean of k x k | no, row by row (earlier filters of a chain are held, 8 MiB at most) | samples x 10 units, 1.4e9 a page |
| JPEG baseline | full, or 1/2, 1/4, 1/8 | not when reduced | room and work |
| JPEG progressive over ~2.2 Mpx | **grey box now**; smaller after merge and patch | its coefficients | room |
| JPEG in Separation/Indexed/DeviceN, or with /Decode | **wrong colours, unnamed** (old) | | |
| CCITT G3, G4 | full or reduced; uncompressed mode is a named grey box | no | row work |
| JBIG2 generic, symbol, text, halftone, refinement | full or reduced; some features a named grey box; **may be a partial page (S25)** | yes, 1 bit a pixel | room, 65,536 symbols |
| JPX | fewer resolution levels; grey box if there are none to drop | at that level | room |
| inline | as its filter | | |
| image mask, stencil | reduced to partial alpha | no | as above |
| /SMask | reduced, nearest sample; **ignored if it is damaged (S26)** | no | as above |
| /Mask (stencil or colour key), /Matte | **ignored, drawn opaque, unnamed (S26, old)** | | |
| Indexed, ICC, CMYK (simple formula), Separation, DeviceN up to 64 | shown | | |
| Lab | **grey (old, owed)** | | |
| width x height over 2^28 | grey box "image size" | | |

**"1.4e9 extra units a page":** a unit is meant to be about 1 ns of the bench host. The builder measured 0.7 to 1.5 s for one such page. A Pi core may take 5 to 10 times that (my estimate). It is spent in one frame, during which Aether does nothing else. At most one such page is drawn a frame. A page more than one away from the window is dropped and paid for again when scrolled back. There is no sum for the document. QUEUE PDFSCANWORK.

## 4. The NOT RUN test
`pdf_core/tests/scans.rs:300` asks at run time whether `pixel_core/src/jpeg/reduced.rs` exists. The file is in 8983a7ade, so **the test will run and judge after the merge**. But it is a probe of the code under test: rename that file and the test says NOT RUN for ever. The patch does not remove it. It should. See S28.

## 5. after-pixelsize.patch
- It applies to 8983a7ade with this tip's svg_core and pdf_core: all 9 files, fuzz 0 (dry run on copies). exec-pixelsize is being revised, so check again at its final sha.
- **Refusing the outer SVG is half right.** Not showing a picture with a hole and calling it whole is right. Refusing a good file is not: the rule is "shown smaller, never dropped". The outer canvas shrinks at each step but `raster` decodes the inner picture at full size each time, so every step fails the same way. The inner hook should decode at the shown size (`decode_reduced_within`), or draw a grey box and name it.
- The refusal also has a gap: S23.

## 6. The sentences (ua/pdf.rs:130-144, :216)
| sentence | true where shown? | plainer |
|---|---|---|
| page: "needs more memory or time than Aether has for one page here" | yes | "This page is too large or complex for Aether to show here." |
| page: "the file is damaged here" | not always: also unsupported, too deep, loop, missing | "Aether cannot read this page." |
| "too large a file: ... up to 8 MB from a disk and 4 MB from the network" | yes, when it is reached (S24) | "This PDF is too large. Aether opens PDFs up to 8 MB from a disk and 4 MB from the network." |
| "not enough free memory ... Close something and try again" | **often false**: also the fixed 32 MiB room, the work limit and the object limit. Closing things then changes nothing | "This PDF is too large or complex for Aether to open." Keep "Close something" for a truly short heap |
| "locked with a password, and Aether cannot ask for one here" | true. `parse_within(bytes, password, ..)` exists; only the prompt is missing | "This PDF needs a password. Aether cannot open password-protected PDFs yet." I found no QUEUE row for the prompt; add one |
| "locked in a way that Aether cannot open" | yes | "This PDF uses a kind of protection that Aether does not support." |
| "This PDF has no pages." | yes | keep |
| "damaged: Aether can find no page in it" | not always: also unsupported, too deep, loop, inflate | "Aether cannot read this PDF. It may be damaged." |
| "This PDF could not be read." | true; in practice only for an empty body | keep |
| status: "parts of it could not be drawn" | understated when the whole page is missing | "this page could not be drawn" |

A page box too short for one line of text shows no sentence at all.

## 7. Hosted Aether
forms.rs, mod.rs, sign.rs and tests.rs only pass `Budget::for_host()`. The changes in sign.rs are inside `#[cfg(test)]`. `pdf/sig.rs` swaps `pages()` for `page_refs()` when placing a widget. No signature verdict changes.

## 8. Before UNAOS_SVG goes on for a real machine
1. The patch is in, and S21 and S23 are cured.
2. One live-heap Meter covers file, parse and drawing. No kernel caller is left on `Budget::unstated`.
3. `stopped()` is an error at every caller.
4. The hostile set is timed in a kernel build. Work was measured with hardware floats; the kernel uses soft floats.
5. Stack is measured: `wall-probe` has 48 KiB and svg_core's allowance is 32 KiB, with the frames above it unmeasured.
6. SVGs are drawn on a worker task, never in the desktop pass.
7. The remaining infallible allocations (S13) are gone or bounded: in the kernel they abort the machine.

## 9. Digests
Yes. `svg_core/tests/tree_digests.rs` and `pdf_core/tests/digests.rs` judge files in the tree, offline. The downloaded SVG vectors are a separate test that says NOT RUN. See S28 for how those lines are lost.

## 10. Panics, unsafe, guarded files
- No new `unsafe` in library code. New `unsafe` is only in test allocators. pdf_core forbids it.
- I found no new reachable panic. Checked: `ccitt::Bits::peek` shifts by `32 - n`, and every caller passes n >= 1; raster.rs `(1 << 26) / cw` has cw >= 1.
- kernelwall.registry against 48f9cd707: one line added, `raise crate:svg_core ceiling=301008 ledger=SR10650`.
- player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs and unaos/crates/kernel are unchanged.
- Trial merges: with 8983a7ade, a text conflict in LEDGER.md only; with 0c13c27ba, in LEDGER.md, ua/main.rs and kernelwall.registry.

## Findings

**S21 HIGH, merge condition. After exec-fontsize joins, large good shapes vanish without a word.**
svg/raster.rs:280 calls `font_core::Rasterizer::new(cw, bh)`. In 0c13c27ba `new` carries its own budget: 2^25 steps plus 24 a pixel, 200 or more an edge (font_core budget.rs:242, :304). When it is spent, `signed_area()` returns an empty Vec, the `zip` in raster.rs copies nothing, and no stop is noted. Every band also pays for every edge.
Input: a PDF or SVG map or CAD drawing with one path of roughly 150,000 edges or more. The path is absent, the page says PASS. The digest files are too small to notice.
Git reports no conflict and the patch does not touch it. Both QUEUE files mention the join (GLYPHSTEPS here, RASTERDIRECT there), but no code does it.
Cure: `with_budget(cw, bh, ..)` from the Meter's remainder (24 font steps to one unit), and note the stop on an error or an empty area. Add a test with such a path.

**S22 MEDIUM. The 8 MB cap is not really 8 MB.**
ua/pdf.rs `budget` takes the file's length off the room, and halves what is free while the first copy is still held. pdf/object.rs then needs the whole stream inside 3/8 of that.
Input: a 7 MB PDF that is one 6.8 MB JPEG. By estimate the read room is about 5 to 6 MiB, so the picture object does not load, `Do` (pdf/render/mod.rs, `b"Do"`) matches nothing, and the page is white with no grey box. Only the status line says a part is missing.
The hostile tests use a flat 32 MiB (tests/hostile/open.rs:10), a room no real file gets.
Cure: one copy, budget taken after the first is dropped, a grey box when a named XObject cannot be loaded, and a good-file test at 8 MB with the program's own budget.

**S23 MEDIUM (SVG on, with the patch). A picture inside an SVG can still be left out silently.**
svg/render.rs:1743 `raster_image` notes a stop only when 12 bytes a pixel do not fit. The hook then gets the spare rounded down to a power of two, so as little as 6 bytes a pixel. A progressive JPEG needs more (coefficients, planes and pixels). `dec(data)?` returns None, nothing is noted, and the SVG is returned as whole.
Input: an SVG holding a progressive JPEG whose pixels x 12 just fits the spare.
Cure: the hook reports "too large" apart from "damaged", and the former notes a stop.

**S24 MEDIUM. A large network PDF says "Not found".**
ua/pdf.rs `says_pdf` looks only at the name. Input: a 5 MB PDF at `https://example.org/pdf/2101.00001` or `x.pdf?dl=1`. The person reads "Not found ... could not be read from the network (code 4194304)". The same for a volume PDF without `.pdf`.
Cure: use the content type or the first five bytes, which are there when the limit is hit.

**S25 MEDIUM. Part of a picture is shown as the picture.**
image.rs:17 promises this never happens.
(a) pdf/filters.rs:527: truncated Flate is Ok, and `Reduce::end` (image.rs:481) fills the missing rows with 0: black, or painted for a stencil. LZW and RunLength end the same way.
(b) pdf/filters/ccitt.rs, the row loop's `Err(_) if nrows > 0 => break`: a bad code after row one leaves the rest white.
(c) pdf/filters/jbig2.rs:965: TooLarge returns the page as far as drawn. Limits such as the symbol count (:468) note nothing.
Input: a scan cut off at half its data. Half a page, PASS.
Showing the part is good. Saying nothing is not. Cure: note "picture incomplete".

**S26 MEDIUM, old. Masks are dropped without a word.**
image.rs:11: /Mask and /Matte are not read. image.rs, `if masks`, last arm `_ => {}`: a damaged /SMask draws the picture opaque. Input: a scanned book page with a masked foreground layer; the text is covered. The page says PASS. Name it until PDF-IMGMASK is done; I found no QUEUE row of that name.

**S27 MEDIUM. The wrong sentence.** "Close something and try again" and "damaged" are shown for causes they do not describe. See section 6.

**S28 LOW. NOT RUN lines that nobody sees.**
pdf_core/tests/digests.rs:22 and :48, svg_core/tests/digests.rs:17 and :61 and tree_digests.rs:58 use `println!`/`eprintln!`, which the harness hides when a test passes. scans.rs writes to stdout directly and says why. Use that everywhere, and remove the scans.rs probe in the patch. The runs that write or print digests (`SVGCORE_DIGESTS_WRITE`, `PDF_DIGESTS`) should say NOT RUN too.

**S29 LOW.** `page_refs` skips lost pages and `page(i)` counts them, so links and `sign` can point at the wrong page in a damaged file (QUEUE PDFHOSTPAGES names part of it).

**S30 LOW.** `Meter::spare()` asks the kernel for its room on every cached object, unpaid.

## Not read
jpx.rs, halftone.rs and refine.rs beyond the diff; most of jbig2/huffman.rs; mq.rs; cms.rs; crypt.rs; most of annots, write and font; the bodies of most hostile and size tests; pixel_core's decoders; layout_core effects.rs; most of 8983a7ade and 0c13c27ba.

## What I ran
Only git reads and `patch --dry-run` on copies in this folder, now removed. Two `git merge-tree --write-tree` calls left loose, unreferenced objects in the repository's object store. No branch, index or working file was changed.
