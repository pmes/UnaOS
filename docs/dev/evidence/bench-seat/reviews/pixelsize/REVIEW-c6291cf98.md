# Review of exec-pixelsize c6291cf98 (delta 8983a7ade..c6291cf98, round 4)

By reading only, by SHA. Nothing was built or run. "By reading" stands behind every sentence here.
K = unaos/crates/kernel/src, PC = unaos/libs/media/pixel_core/src.

## Verdict

| Question | Answer |
|---|---|
| May c6291cf98 be pushed | Yes |
| Merge into the tree that boots on the MacBook Pro (x86) | Not as it stands. Yes once P33 is cured (a few lines). P34 should follow soon |
| Merge into the tree that boots on a Pi 4 | Yes, before the heap is enlarged. The Pi image has no Facet, so P33, P35 and P36 are not compiled there. Do not arm Facet on a Pi before P35 is cured and the heap is larger |

Does merging make a Pi 4 more likely to halt? No. For the shipped image it is about the same: the only paths of this branch it has are the dock icons
and the camera frame, and both now have a limit. For an image with Facet it is less likely than the base. The panic seen in QEMU is an older fault
outside this branch (see "The Pi finding"), and it is still open.

## P21 to P32

| No | State | Where |
|---|---|---|
| P21 | closed | timeline_core/src/seq.rs `decode_frames`; handlers/stria/src/nle/mod.rs:1356 calls it |
| P22 | closed | `panel_wh_held`, K/video/facet.rs:1282, 1483 |
| P23 | closed where a core exists | Settings, shell and wallpaper go through `Road`. In place: only fixtures (fs/glasswit.rs:304, shotmask.rs:598/604). See P36 for no core |
| P24 | closed for stills | PC/cost.rs:58-64. Animated WebP, some APNG and SVG at screen size are still halved on aarch64 (queued) |
| P25 | closed | `Scatter`, PC/reduce.rs:174-233; `png::interlaced` |
| P26 | closed for Facet | sign after 0.3 s, stop flag, facet.rs:1325-1340. Not for Quick Look: P37 |
| P27 | closed | one standing task, facet_anim.rs:380 |
| P28 | closed | ranges, MAX_FILE 1 GiB. The 4 MB wallpaper limit stands by the owner's brief. New cost: P34 |
| P29 | text changed | QUEUE.md:631 now says a porting job, not a swap. I read only its first lines and did not compare it with vp8_core again |
| P30 | closed | lowest 2x2 coefficients and a "seen" bit, PC/jpeg.rs, jpeg/reduced.rs |
| P31 | closed for the kernel | `host` feature; kernel, AETHER, STRIA and timeline_core take `default-features = false`. One user left in pdf_core |
| P32 | partly | panel-size buffer is in the budget. Veil, gamma mean and EXIF turn remain, queued |

## New findings

**P33, HIGH in effect, narrow in time (Facet armed). A late close can free the next window's pixels.**
K/video/facet.rs:1130-1141: `close()` takes the id, calls `wm::close` (which can wait up to seconds), then calls `closed_free()` with no check. The open now
runs on another core. Case: the person closes the window; while `wm::close` waits, the worker finishes a second picture and stores the new SURF
(facet.rs:1501, or :1362 for a message). Then either
(a) the new row is minted first and `closed_free` frees the pixels it names, so the compositor reads freed heap; or
(b) SURF is emptied before `mint` reads it. `mint` (:1291-1295) takes `as_ptr()` of an empty Vec, which is 4, and passes `vw*vh*4` as the length.
`wm::create_inner` refuses only `surf == 0`, so the row is made and the compositor reads address 4: a likely fault, and the machine stops.
`close_hook` (:2368) already checks whose surface it is; `close()` does not.
Cure: `close()` notes the surface pointer before `wm::close` and frees only that one; `mint` refuses unless `SURF.len() == vw * vh`.

**P34, MEDIUM. A good BMP is read about 20 times over; a hostile TIFF about 17 GB, and neither is charged.**
PC/source.rs `Feed::turn` always reads 256 KiB forward from the byte asked for. Two consequences:
- BMP rows are stored bottom up, and PC/bmp.rs `Dib::at` walks them downward. Each row begins before the window, so each row reads 256 KiB. A usual
  4000x3000 24-bit file is 36 MB and costs 3000 x 256 KiB = 786 MB of reading. The base read it once. At 30 MB/s that is about 26 s against
  about 1 s. On FAT each window also resolves the path and collects the cluster chain from the start again.
- TIFF (PC/tiff.rs:104-120): strips may lie anywhere. 1 x 65,535 with far strips costs 65,535 x 256 KiB = 17 GB. The work charged is one pixel a row.
  Quick Look starts it on mere selection and cannot stop it (P37).
Cure: for a row before the window, place the window so that it ENDS at the row's end; and charge the bytes read to the budget in `turn`.
`Feed` would then need the budget at each `get`, or a count which the row loop charges.

**P35, MEDIUM (aarch64 with Facet). A used desktop refuses every picture, 64x64 too, where the base showed it.**
K/allocator.rs `ROOM` keeps 16 MiB; PC/budget.rs `Heap::share` = min(free/2, free-keep, cap). With 6.1 MB free the share is 0, so the first small
allocation fails. A file which is no picture at all then also says "over budget: memory", which is wrong. Rule proposed below.

**P36, MEDIUM. With no core apart, a picture never comes and nothing says so.**
- No secondary core (x86), or two or fewer (aarch64): `apart` answers false for ever (wallpaper.rs:355-361). `Road::pass` tries again each pass. No window,
  no word, no serial line, because "Opening" is put up only from inside the decode (facet.rs:1325). `facet::service` returns while the road is busy
  (:1091) after it has drained its commands, so zoom, pan and animation of an open picture are dead too. The base decoded in place: slow, but shown.
- One secondary core (x86): arch/x86_64/smp.rs:305-344 answers the RENDER core. The decode then shares the desktop's core, against the comment.
  `VIEW`, `SURF`, `PICS` and `want` are raw spinlocks. If the worker is preempted while it holds one and the render task spins on it, that core stands
  still. smp.rs:346-358 warns of exactly this.
- "All cores busy" is not a case: the test is placement, not load. The MacBook Pro and a four-core Pi are not affected.
Cure: say "Cannot show <name>: no core free" after a short time, and never drop commands while waiting. On the render core, mask preemption for these holds.

**P37, MEDIUM to LOW. Quick Look cannot give up a picture.** K/video/quarry/quicklook.rs:565: the stop flag is only a change of session. Move the
selection from a slow file to a small one, or close the panel: the slow decode goes on, and the small one waits behind it. A picture finished after
the panel closed stays held in memory. Cure: stop when the wanted path changes or the panel closes.

**P38, MEDIUM to LOW. The PNG chunk walk is not charged.** K/video/facet.rs:813-861 reads one 8-byte header a chunk. A 1 GiB file of empty chunks is about
89 million reads. Only the stop flag ends it, and Quick Look has none in practice. Cure: a limit on the number of chunks, or a charge for each read.

**P39, MEDIUM, OLDER THAN THIS BRANCH. A FAT read allocates infallibly and doubles.** K/fs/fat.rs `read_span`: `out.resize` and :3140
`extend_from_slice`. A read of n bytes with a partial last sector asks up to 2n. Facet's windows go through it, so up to 512 KiB may
abort inside a road which is otherwise fallible. Cure: `out.try_reserve_exact(want)` in `read_at` (:2937) before `read_span`.

**P40, LOW. Small ones.**
- wallpaper.rs:253-254: `poll` may put a `Probe` over a waiting `Chosen` if an ask lands between the two lines; the person's choice is lost.
- facet.rs:1336-1337: a sign closed between `mint` and `SIGN.store` does not stop the decode.
- PC/reduce.rs: a compressed, tiled or planar TIFF is refused by name in tiff.rs, but `Unsupported` falls through to raw_core, whose error is the one shown.
- Reason strings are code words to a person: "pixel_core-over-budget:-memory".
- Rows of facet, Quick Look, wallpaper, `quarry-facts` and `facet-play` all go to one core. "One at a time" holds for each road, not for all.

## The road, short answers

| Question | By reading |
|---|---|
| Held across a decode or a file read | None of the road's own locks. `want` is held only to move the request |
| What the desktop's draw can wait on | short holds of `want`, VIEW, SURF, PICS. Safe on another core; see P36 for the same core |
| Lost wake-up | none found: `ask` sets `owed` under the lock, the worker clears it under the lock, `pass` looks again (wallpaper.rs:292-361) |
| Request replaced while taken | the running job sees `now` changed and stops; the new one is taken next |
| Old result in a new window, or after Log Out | ERA is read before the request and checked before and after `WIN.store` (facet.rs:1272-1314): sound. Quick Look keys carry the session |
| Longest stretch between stop checks | about 1 ms of work (2^20 units) or one 256 KiB read. Not asked in: one VFS read, the colour profile pass, `veil_gen` |
| Stack | 64 KiB against 13.0 KB measured by the branch. No recursion seen in the parts read. SVG groups recurse and svg_core was not read |
| A panic in the worker | takes the machine, as before |
| Dock icon on the desktop's thread | 2^20 pixels, 6 MiB, 2^27 work: about 0.13 s of the build host at worst, perhaps 0.4 to 0.7 s on a Pi (my estimate). A failed icon is tried again once a minute |

## The Pi finding

**(a) Is refusing a 64x64 picture right?** No. The 16 MiB kept is there against large jobs. The rule should be:

    room = max( min(free/2, free - 16 MiB, 16 MiB),  min(1 MiB, free - 4 MiB) )     each difference not below 0

and the job which got the second term keeps 4 MiB, not 16, when `take` asks the heap again. A 64x64 picture needs 16 KiB for its pixels plus its decoder.
At 6.1 MB free it gets 1 MiB. Below 4 MiB free it is refused. The caller can do this by choosing `(keep, cap)` = (4 MiB, 1 MiB) when free is under
17 MiB, so the frozen crate need not change. Fallible allocation covers a broken-up heap.

**(b) The 1,491,968 bytes.** The likely owner is the FAT read of the desktop program (P39), not a picture:
- The run's own log lists /apps/ELESSAR.ELF at 746,200 bytes. Its whole sectors are 1,457 x 512 = 745,984 bytes. Twice that is 1,491,968, exactly.
- `read_span` first resizes the Vec to 745,984 and then appends the last 216 bytes, so the Vec doubles. `wmcap::image()` reads the whole file so.
- The largest free block printed earlier in that run was 2,211,840 bytes. The doubling needs the old and the new block at once.
- This is a match of numbers and code. The log has no backtrace, so I did not trace the call.
No code this branch changed makes this allocation. No picture was held then: all had been refused. So the branch did not cause it, by reading, and it
makes it less likely, since it leaves 16 MiB alone. The base can meet it in the same way. A larger heap hides it; the one-line cure of P39 turns it
into an error and halves the need. `wmcap` already treats "memory" as "try again later", though a failed read arrives there as "unreadable", so the
word must be carried through.

**(c) The old fault** (a good 4000x3000 WebP halts aarch64): closed at this tip in the budgeted paths. It is now refused with words, not shown.

## budget_core at c9e7128f0

| Needed | State |
|---|---|
| running count of what is held | present: `Meter::held()` :521, `most_held()` :524 |
| work left | present: `Meter::left()` :424 (named `left_work` later, at 28548a608) |
| a work refusal that does not stick | MISSING. A refusal latches until `lap` or `set` (:486-497), which breaks `each_denom`'s next try |
| a limit for one step | present: `lap(n)` :457, `restart()` :449 |
| heap cap and share | present: `Budget::on_live` :192, `with_output` |
| ask to stop without a charge | only as `charge(0, 0)` :467, which answers Work when latched. A name is MISSING |
| asks under 4 KiB | present: :362, :597-606; all bytes are counted |

To add before the freeze, on `Meter`:

    /// Would `n` units at `cost` each fit? Takes nothing, latches nothing.
    pub fn fits_work(&self, n: usize, cost: u64) -> Result<(), Refused>;
    /// Is the job still wanted? Charges nothing, and answers only for the stop flag.
    pub fn go_on(&self) -> Result<(), Refused>;

Also: `charge` has a debug limit of 10,000,000 a step, so whole-picture charges must use `prepay`.

## Good files, what a person sees (by arithmetic and the branch's own account)

| File | x86 | aarch64 with 32 MiB free |
|---|---|---|
| 24 Mpx baseline JPEG | 1/3 or 1/4, by the panel | the same |
| 24 Mpx progressive JPEG | 1/4 | 1/4, a little soft |
| 108 Mpx PNG | 1/8 | 1/8 |
| 12 Mpx lossy WebP | shown | REFUSED, over budget: memory (queued: WEBP-LOSSY-ROWS). The base could halt on it |
| compressed, tiled, planar or palette TIFF | refused, raw_core's words | the same; the base refused TIFF too |
| animated WebP or APNG of the screen's size | whole | halved |
| 20 MiB JPEG | shown | shown |
| 36 MB BMP | shown, much slower than the base (P34) | the same |

With under 32 MiB free on aarch64 the room shrinks, and at 16 MiB free it is nothing. Small pictures the base showed are then refused (P35).

## The words a person reads

| Words | When |
|---|---|
| "Opening <name>..." | Facet window, after 0.3 s of decoding (facet.rs:1336). Never while waiting for a core |
| "Cannot show <name>" and "reason: ..." | Facet, on refusal (:1431; it existed) |
| "Cannot use this picture as the wallpaper" with the path and reason | a notification, when a chosen wallpaper fails (wallpaper.rs:278) |
| "wallpaper: opening <path>" | shell, at once (:517) |
| "Reading the picture..." | Quick Look card, while it waits (quicklook.rs:278) |
| "Facet: <reason>" | Quick Look card, on refusal |

## Digests, panics, unsafe, guards, registry

- Digests: tests/shipped_pictures.rs compares one digest a picture with a kept file. The older digest files (anim, oracle, vectors) are unchanged against the base.
- New `unsafe` in the kernel, against the base: one, wallpaper.rs:631 `fits_panel`. It reads a published `Snap` after a null check, and those are never freed.
  It breaks the "no new unsafe" rule by the letter; no fault found. One more in user-aether/src/style.rs, and the test allocator.
- New panics outside tests: `expect` in PC/lib.rs:277 `orient_rgba` (infallible by its own words, for small pictures) and a `debug_assert!` in budget.rs.
  No new `unwrap` or `expect` in kernel files.
- Guarded files (player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs): unchanged across 48f9cd707..c6291cf98.
- Registry: raised for facet.rs, facet_raw.rs, facet_anim.rs, wallpaper.rs, quicklook.rs, attrcols.rs and appres.rs, each with matching code; lowered for shell.rs,
  settings.rs and millercols.rs. `crate:raw_core` 80494 is new because pixel_core links it. `crate:pixel_core` 199302 to 326465 is the large one; it counts tests too.

## Not read

- svg_core, raw_core, vp8_core; the callers of `orient_rgba` in thumb_core.
- wallpaper.rs after line 954 except `fits_panel`; most of wm.rs (only `create_inner`'s head, the drain constants and the stage buffers).
- The bodies of the tests: names only for sizes_round4.rs, the head only of shipped_pictures.rs.
- In sites.txt, all but a few lines. red.txt and pictures-before.txt.
- Context lines of the jpeg.rs, webp.rs, gif.rs, qoi.rs, raw.rs and png diffs: I read the added lines, not each whole file.
- exec-codecsize after c9e7128f0, except the list of its public functions at 28548a608.
- The unafs read path, for infallible allocation.
