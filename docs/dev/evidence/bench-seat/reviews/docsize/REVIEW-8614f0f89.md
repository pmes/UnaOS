# REVIEW 8614f0f89 (exec-docsize round 5, delta e71bba235..8614f0f89)

All of this is by reading. Nothing was built, run or timed. "Estimate" marks my own figures.
Paths: `ua/` = unaos/crates/user-aether/src, `pdf/` = unaos/libs/web/pdf_core/src, `http/` = unaos/libs/net/http_core/src, `k/` = unaos/crates/kernel/src.

## Verdict
- **Push 8614f0f89 as a branch: yes.**
- **Merge into the tree that boots (exec-pixelsize, exec-fontsize and `after-pixelsize.patch` in the same merge, UNAOS_SVG off): yes, on two conditions.**
  1. The spool is run once in QEMU before a real machine: open a PDF over 4 MB, read pages, close the tab; close the window; Log Out with it open and start Aether again. Look at the folder after each. `spool.rs` has only been type-checked.
  2. In the hand merge of ua/main.rs, both picture decodes keep exec-pixelsize's budget (S35 below).
- I found no HIGH and no MEDIUM in the delta. S43-S50 are LOW. S43 and S44 are wrong sentences and worth curing in the same round.

## 1. The sealing
| question | answer, by reading |
|---|---|
| Whose ChaCha20 | the tree's own `crypto_core` (unaos/libs/sys/crypto_core/src/chacha20.rs), in since commit 823e91714 and under the TLS ChaCha20-Poly1305 suite, the volume key slot and the DRBG. RFC 8439, OpenSSL, BoringSSL and Wycheproof vectors are in `kat/m2.rs`. It is written in this project, not an outside reviewed library. The block function was not touched. |
| New in it | `ChaCha20::at`, six lines: block = offset / 64, then drop offset % 64 bytes. Right. A host test compares seven offsets. |
| Key | 32 bytes of SYS_GETRANDOM, once per process (ua/spool.rs:108-112). A failure gives no file. The kernel's DRBG (k/rand.rs) mixes RDSEED or RDRAND with timing jitter. The Pi 4 and the Orin have no such instruction, so there it is jitter alone, "NOT quantified" in the kernel's own words. It is drawn only when a long PDF loads, not at early boot. |
| Nonce | the file's count, from 1, never used twice in a process (:115, :125). The block counter is the file offset. 512 MB is far below the 256 GiB limit. |
| Keystream used twice for different data | I found no road. A file is only appended to. A busy write is repeated with the same sealed bytes. After a failed write the load ends and the file goes. Each redirect hop makes a new file. A leftover of the same name is under another key. |
| Where the key goes | only memory. No log line, file or argument has it. I found no core dump or hibernation in the kernel (by search). |
| Wiped | not by the program: the static and the stack copy at :109 stay until the kernel scrubs the memory for its next user. |
| No authentication | does not matter here. The reader treats the file as hostile whatever is in it, and only the same person's programs can write it. |

**Plain verdict:** it does what it is for. A file left by Log Out, a crash or a power cut can be read by nobody later. Everything else stays visible: that a PDF was open, its size, its time. It is about 20 lines and simple enough to trust. Keep it. Curing Log Out (QUEUE SPOOLLOGOUT) is still right, for the disk space, but it cannot replace the cipher: it does nothing for a power cut, a fault, or the blocks UnaFS frees without wiping.

## 2. The sweep
- **Dead or alive.** Aether registers bus tags 224..231. The kernel drops a program's registrations when it ends (k/bus_route.rs:339) and refuses a tag somebody holds (:190). Asking again for one's own tag is answered 0. So a tag that can be had has no living owner. Both PC image lines set UNAOS_BUSREG (scripts/image-line.env:45, image-line-zenbook.env:39).
- **Can a live file be swept?** Not with the registry, but for S45. Without it, yes: S46. The reader then says "This page could not be read from the disk."
- **Outside the folder?** No. The names come from a listing of `<home>/.cache/aether/open` alone. The kernel refuses `.`, `..` and empty parts, refuses to unlink a folder, and UnaFS unlinks a link itself, not its target. Nothing recurses. No page can choose any part of a name. Any file that somebody puts into that folder is deleted; that is the folder's purpose.
- **Folder.** Made by the kernel as the caller, with the first write. The home's owner row covers it. The person's other programs can read and delete in it, and find only sealed bytes.

## 3. Cap and full disk
- Counted as the sum of file sizes in the folder when a new file starts (spool.rs:113). Loads block the program, so two tabs cannot race. Two Aethers can: S47.
- The stated length is looked at before the first write, and `%PDF-` must be in the first KB (net.rs:229-240).
- On any failure `Body::done` drops the file, and Drop unlinks it at once, asking a busy disk again for 2 s. The person reads "This PDF could not be saved to the disk while it was loading. The disk may be full."
- On a nearly full disk one load can fill it to UnaFS's reserve (2 %, 256 KiB to 16 MiB on volumes over 2 MiB). Until it ends, two minutes at most, other programs' saves fail with "the disk is full". Deletes still work at the reserve, so the space comes back at once. Known: QUEUE SPOOLFREE.

## 4. S31-S42
| | state | where |
|---|---|---|
| S31 | closed for every road the program sees | main.rs:902, :1023, :1107, panic handler; load :479; Drop. Log Out and kills: sealed, swept at the next start (pdf.rs `begin`) |
| S32 | closed | pdf.rs:236 compares with the room at the start; "may" in the wording |
| S33 | closed for pages, words and pictures | pdf/render/mod.rs:195, pdf/tree.rs `all_read`. Rest: S43, S48 |
| S34 | partly | cap, stated length and `%PDF-` closed; free space open (SPOOLFREE) |
| S35 | closed for coded answers | table below |
| S36 | closed only with the patch | `Placed` reads the JPEG by ranges. Without the patch: a named grey box |
| S37 | closed up to some 90 MB | pdf/doc.rs:333. Longer files show what one pass found |
| S38 | closed | pdf.rs:98 |
| S39 | closed | net.rs:216, the deadline moves from the first PDF byte |
| S40 | open, queued | PDFNETPROGRESS; see S49 |
| S41 | closed | pdf/filters/jpx.rs:1218, 64 bytes |
| S42 | closed | pdf/crypt.rs:524 |

**S35, every place AETHER.ELF decodes something it fetched**
| site | bound |
|---|---|
| net.rs:496 gzip, deflate, br; the only body decoding | 4 MiB for each stage, memory asked for first (http/encoding.rs:191). Brotli's window grows by asking (:708) |
| main.rs:554 favicon and :1165 page pictures, `pixel_core::decode` | **here: 2^26 pixels, 256 MB as RGBA, no budget** |
| the same two on exec-pixelsize c6291cf98 | `decode_first_frame_within`, 32 MiB for all of a page's pictures |
| pdf_core filters | the document's budget |

So the other review's finding: **a small compressed picture can still end the browser at 8614f0f89 alone. exec-pixelsize bounds it.** exec-fontsize a0e53bda7 (main.rs:609, :1215) still has the unbounded call at the same two places, and git shows a conflict there. The merge must take the budget from one side and `subresource` from the other. On exec-pixelsize `decode` exists only for tests and the feature `host`, so a wrong choice should fail to compile.

## 5. The tolerance, 14 to 17
- **What it is.** tests/scans.rs `like`: a scanned page drawn in the browser's room is compared with the scan's own mean. 14, now 17, is the allowed average difference of a pixel, out of 255.
- **Why.** The test's room was 32 MiB, which the program never had. It is now 24, near the real one. Less room means fewer samples a pixel. So a real change made the figure worse, and the new room is the honest one.
- **But** 17 itself is set to fit the result, not derived. The stricter guard did not move: 40 for any 8 x 8 block.
- **My reading: justified by what changed.** The builder should write down the measured figures beside 17.
- **Not in the report to you:** the screenshot case went from a 1920 x 1080 to a 1600 x 900 canvas. The commit message says so. The window is 288 px at most (main.rs:112), so nobody loses by it today; it matters when windows grow.
- **Also not in the report:** the limit on reading a lying 300 MB file went from 64 to 160 MiB (tests/ranges.rs:384). It is the price of S37's pass and is in sites.txt. The comment at :311 says "half of it at most"; it is 53 %.
- tests/budget.rs: a file without a table and with no work left is now "missing", not "too large". That follows S37.

## 6. Panics, unsafe, crates, guarded files
- One new `unsafe`: spool.rs:51, a `&'static mut` to a static. The program has one thread. I followed the callers and found no two borrows used across each other. The panic handler reads the same list; no allocation on that road.
- No new `unwrap`, `expect` or `panic!` outside tests. One compile-time assertion.
- Cargo.lock across 48f9cd707..8614f0f89: one line, `crypto_core`, a crate of this tree. Nothing fetched.
- player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs and unaos/crates/kernel: no change across 48f9cd707..8614f0f89.
- `after-pixelsize.patch`: a dry run on copies (pixel_core from c6291cf98, the rest from 8614f0f89) applies to all 14 files. exec-fontsize was not in that dry run.

## 7. Sentences (marks only)
| sentence | mark | proposed |
|---|---|---|
| "This PDF was changed or removed after you opened it. Open it again." | **FALSE-POSSIBLE** when its stick is pulled out (S43); "Open it again" cannot be done when it was removed | "This PDF is no longer there as you opened it. It was changed or removed, or its disk was." |
| "This PDF is larger than 4 MB and the server sent it compressed. ..." | **FALSE-POSSIBLE** when memory ran out while decoding (S44) | use the "too little free memory" sentence there |
| "This PDF did not arrive completely. Try again." | **FALSE-POSSIBLE** in the same case with brotli (S44) | the same |
| "... and nobody is signed in." | **FALSE-POSSIBLE** in the root session, which has no home (k/ring3abi.rs:22) | "... and this session has none." |
| "This PDF could not be read from the disk." / "This page could not be read from the disk." | **UNCLEAR** for a PDF from the network: the person never put it on a disk | "Aether could not read back its copy of this PDF. Load it again." |

## Findings (all LOW)

**S43. A pulled stick is reported as a changed file.** ua/pdf.rs:98-103. When a disk is taken out its mount leaves the table (k/fs/removable.rs:330), so `stat` should answer "not there", and `changed` takes that for "removed". Case: a PDF on a USB stick, the stick pulled, scroll to page 40: "changed or removed ... Open it again", not the disk sentence. This is S33's own example. I did not trace SYS_STAT's answer to its end. Cure: the wording above.

**S44. Too little memory is called "compressed" or "did not arrive".** http/encoding.rs:178-183 sets one flag for "over the limit" and "no memory"; :708 reports brotli's as a broken source. Case: a 2 MB PDF sent with gzip while other tabs hold the memory: "This PDF is larger than 4 MB ...". Cure: a second reason, shown as `net-memory`.

**S45. An unexpected answer counts as "the tag is mine".** ua/spool.rs:58 lists five refusals and takes every other error as yes, ENOMEM from the send included. Case: the kernel is short of memory while a second Aether starts: it sweeps the first one's open file. Cure: yes only on success, or on the exact answer of a kernel without the registry.

**S46. Without UNAOS_BUSREG two Aethers use the same file name.** Both are 224 and both count from 1. Case, on an image without the knob: a second window (Shift-click in the dock) opens a long PDF. Its start removes the first one's file and its first write makes the same name anew, under another key. The first window shows errors, and closing it deletes the second's file. Nothing private is shown. QUEUE SPOOLTAGS has it. Cure: a few random digits in the name.

**S47. Two Aethers can pass 512 MB together.** `most` is fixed when a file starts. Case: two windows start loading a 500 MB PDF at the same time: 1 GB. Also, a program that registers all eight tags stops every long PDF with "The disk may be full." Bounded, and only the same person's programs can do it.

**S48. One bad read while the page list is made lasts.** pdf/tree.rs:213 drops a failed list, but keeps one that was made with some pages lost to a read error. Case: one read fails while a 900-page file opens: that page says "could not be read from the disk" until the file is opened again, though sentences.md says it is tried again. Cure: do not keep a list during which `failures` moved.

**S49. Every 32 KB written prints a line on the serial console.** k/fs/pathauth.rs:42. A 512 MB PDF is 16,384 lines. Where the console is a real 115,200 baud port that takes some 10 ms a line (estimate), 160 s in all, past the 120 s limit: such a PDF would always end as "took too long to load". Old kernel code, new load on it. Measure with the first run.

**S50. The key is not wiped by the program.** ua/spool.rs:109 (stack copy) and the static. Matters only to somebody who reads the memory of a running machine. Cure: `zeroize` the copy, and the static in `remove_all`.

## Not read
The TLS road and most of http_core (conn, h2, hpack, cookies); pixel_core's decoders on either branch beyond their entry points; crypto_core beyond chacha20.rs and the head of kat/m2.rs; svg_core; the exec-fontsize side of the hand conflicts beyond the two picture sites; the kernel's SYS_STAT, FAT and UnaFS write paths beyond what is cited; aarch64's kill path; whether the Pi and Orin image lines set UNAOS_BUSREG; the bodies of digests and hostile tests.

## What I ran
Git reads and one `patch --dry-run` on copies in this folder (removed). No branch, index or working file was changed.
