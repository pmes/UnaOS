# REVIEW 764f0baf5 (exec-codecsize, round 4)

Fourth reviewer; did not write the code or the earlier reviews. Read by sha only, in the clone UnaOS-rmbp: delta
`1a038686e..764f0baf5`; the file list of `48f9cd707..764f0baf5`. Nothing was built, run or tested. Everything is "by reading".
Times are arithmetic at an assumed 10^9 units a second on a desktop. Nobody has measured that rate on our machines.

## Verdicts

- **budget_core as the house type: ADOPT AFTER THESE EXACT CHANGES** (section A, 1 to 7). The design is right. None is large.
- **Merge into the tree that boots on real hardware: yes, on the same condition as last round.** The merge also moves pixel_core
  `webp.rs` to `decode_key_frame_within` and `to_rgba_within` with a live room. Without it a large WebP can still halt the kernel
  (C21, older than this branch). I found no new halt or panic in kernel code.
- **Push the branch: yes.**
- **STRIA.ELF for a person:** films, yes, after one run on metal. The editor, not before C33.

## A. budget_core

### The nine changes

| # | State | Note |
|---|---|---|
| 1 every growth asks | done, but in the wrong order | all five roads go through one `grow` (lib.rs:464); see C30 |
| 2 `draw`, `give` private; guard | done | `Held` has private fields and no Clone |
| 3 `T: Copy` | done | `room` and `push` take any T, and make no clone |
| 4 work is a count | done | `STILL_WORK`, `STEP_WORK`, `KEEP`, `CAP` are gone |
| 5 stop every 10^7 units | done by each core's discipline and tests | the type does not enforce it; see below |
| 6 caller's clock | done | |
| 7 `Error::Refused` | done in h264, vp9, av1, hevc | vp8 waits for webp.rs, as reported |
| 8 names and example | done | the example teaches two faults: C31 |
| 9 rule tests | done | missing: which limit is named for a huge buffer; what stays drawn after a refusal |

### C30 MEDIUM (API): a buffer that is far too large is called "work", and the reader is then dead
`budget_core/src/lib.rs:471` (`count` before `hold_total`), `:417-419`

- `grow` charges `new / 8` units first and asks the bytes second. A work refusal sets `spent_out`, which stands until `set`.
- **Case:** `Meter::new(Budget::new(0, 1 << 20, 1 << 20))`, then `room::<u8>(1 << 30)`. The answer is `Refused::Work`, not `Bytes`.
  Every later call, `begin` included, is refused.
- `Refused` promises to say which limit. A font core would tell a person "too much work" for a table that is too large, and a
  long-lived reader stays refused.
- The four cores ask `hold_total` first, so they are not hit. The next adopter will be.

### C31 MEDIUM (API): after an error the dropped buffers stay counted, and the worked example shows that
`lib.rs:29-43`, `:388-394`

- `?` drops the buffers, but the meter still counts them. `begin` clears work and not bytes.
- **Case:** a reader kept for many calls. Each damaged call adds its dropped buffers to `made`. After enough of them every good call
  is `Refused::Bytes`. It fails toward refusing, so it is safe and wrong.
- The four cores avoid it by `release_to(held_bytes())` after the result, error or not. The example calls `release_to` on the good
  path alone.
- The example also reads `file[0]`, `file[1]`, `file[2]` unchecked. It is the template for readers of strangers' files, and a file of
  two bytes panics it.

### C32 LOW: when the third ask refuses, the first two are not rolled back
`lib.rs:474-487`

- Order in `grow`: work, `max_bytes`, account, live heap, allocator. If the heap or the allocator refuses, the account keeps the whole
  peak drawn until `release_to` or drop.
- **Case:** a decoder asks 1 GB, the account gives it, the allocator refuses. Other decoders are 1 GB short until this one settles.
- It leaks toward safety. The four cores settle at the end of the call or at the start of the next one.

### Is there any other way to hold bytes without asking?

- **In the type:** no `Deref`, no `&mut Vec` returned, no closure, no `take`. `append` and `push` take the caller's own `&mut Vec`. A
  vector not made by this meter is then under-counted by its old size (`:488`). Say so in the doc.
- **Beside the type:** nothing stops a plain `Vec::with_capacity`. There is no lint, no gate and no doc rule. Change 6 asks for one.
- **In the four cores** I judged every hit of the grep:
  - No unmetered buffer sized by a frame is left on a road the kernel's future call or STRIA.ELF uses.
  - Fixed or block-sized scratch: av1 `inter.rs`, `transform.rs`, `filmgrain.rs:55-85`; vp9 `inter.rs`.
  - Bounded lists: av1 tile groups (each moves the tile count on); h264 HRD notes (4,096); vp9 superframe list (8).
  - h264 `unescape` reserves into a buffer already asked for (`decoder.rs:238`).
  - Still infallible and frame-sized: vp8 `yuv::to_rgba` (the kernel's today, C21), `Yuv420::from_picture`, `to_i420`; h264 `i420`.
    These are host or test helpers apart from the first.
  - Sized by the container's record, so by the file: av1 `avif.rs:44`, h264 `nal.rs:141`.

### `Held` and `Account`

- Drop gives back exactly `n`, once; a move does not drop. `mem::forget` only shrinks the room. `Held` can go to another thread.
- `Account` is two atomics, so it is Sync. `left` saturates. `draw` uses a checked add against a size read just before.
- `give` is a plain `fetch_sub` with a debug check. By reading, nobody can give too much. If it did happen in a release build, the
  count would wrap high and refuse everything: the safe direction.
- `refill_idle` never refreshes while anything is out. A film open for hours keeps the size of its first minute.
- `hold` asks the account only, not the live heap. STRIA's own `held` adds that ask.
- A cloned `Meter` counts nothing until its next ask. AV1's decoder is `Clone`; its pictures are shared, so this is harmless there.

### Work

- `charge`: saturates upward, so it refuses. Work is asked before it is done. Overflow is safe.
- `steps`: each step is paid before it is handed out, and the stop is asked each time.
- `prepay`: counts, asks the stop once, and is **not** seen by `widest`. A core that prepays everything passes its own stop test. hevc
  does this for a whole picture's output and hash (`decoder.rs:590`): for 64 Mpx in 4:4:4 that is up to about 4 x 10^9 units.
- `charge` above `STEP` is accepted and only recorded. So the guarantee is each core's discipline plus its test.
- "A buffer made is one step however long": clearing 1 GiB is 1.3 x 10^8 units with no stop. Stated; acceptable.
- **The unit** is clear for pictures. A font shaper, an XML parser or a PDF interpreter cannot yet say what one step is.

### `Allowance`

- A clock that stands still adds nothing; after 64 pictures' work every packet is refused. A clock that goes back adds nothing once.
- No overflow (u128 and saturating). The cap is 64 pictures.
- At 480 pictures a second it never binds on a 1080p AV1 film, because no machine here does that. The bound that acts is 16 pictures a packet.

### Public surface

| Item | Judgement |
|---|---|
| `STEP` | keep |
| `Budget { max_pixels, max_bytes, max_work, live, stop }` | keep; `max_pixels` is the wrong word for a font or XML (change 5) |
| `Budget::new, with_pixels, with_bytes, with_work, with_live, with_stop, less` | keep |
| `Budget::of_free` | replace by the live constructor in change 7: it computes a promise and does not attach the heap |
| `Budget::for_host_of`, `for_host` | keep; its work figure is AV1's own and says so |
| `Live { free, keep, account }` | keep |
| `Account::new, refill, refill_idle, out, left, hold` | keep |
| `Held` | keep |
| `Allowance::new, packet, spent, SHARE, BURST, RATE` | film policy; keep, but no other core needs it |
| `Refused` (5 kinds), `words` | keep; add `Display` |
| `Meter::new, budget, set, begin, spent, widest` | keep |
| `Meter::charge, prepay, steps, pixels` | keep |
| `Meter::hold_total, release_to, give_back` | keep |
| `Meter::room, filled, copied, append, push` | keep |

`no_std`, `alloc`, no dependency, `#![forbid(unsafe_code)]`: all there. `try_update` needs a recent compiler; the repo's one pin has it.
The doc is short enough for another builder to follow, and by reading its example compiles.

`words` still reaches a person: see C37.

### The exact changes

1. In `grow`, ask `hold_total` before `count`. Test: a 1 GiB `room` on a 1 MiB budget is `Bytes`, and the next `begin` is Ok.
2. When the heap or the allocator refuses, put `allowed` back to what it was and give the difference to the account.
3. Give the end of a call one form that errors cannot skip. Suggested: `begin(held)`, which does `release_to(held)` itself. Fix the
   example to use it, and to read the file with `get`.
4. `debug_assert!(units <= STEP)` in `charge`. Say in the doc of `prepay` that `widest` does not see it, and that asks must follow it.
5. In the unit's doc, give one line for each of three other cores (a byte of XML read; a point of an outline moved; an operand of a PDF
   operator read). Say what `max_pixels` means where there are none. Better, rename it `max_output` now, while four cores use it.
   Say too that the budget does **not** bound nesting: XML, PDF and composite glyphs need a depth limit of their own, or the stack ends.
6. A gate: in every crate that links budget_core, `vec![`, `with_capacity`, `to_vec`, `collect` into a Vec in `src` need a
   `// bounded: <why>` on the line. Put the rule in the crate's doc.
7. The additions below, so that pixel_core can drop its copy.

Changes 1 to 5 come before another core adopts it. 6 and 7 may follow at once after.

### What pixel_core needs that budget_core lacks

1. `cap` on the heap's promise: `Budget::on_live(max_pixels, live, cap, work)`, bytes = least of half, over `keep`, and `cap`.
2. `Meter::left_bytes()`: bytes that may still be taken (`room()` there; the name is taken here).
3. `Meter::held()` and `most_held()`.
4. `Meter::left()`: work that may still be done.
5. `Meter::lap(n)` and `restart()`: a step's own limit inside the whole job's. `begin` forgets the job's total.
6. `Meter::fits(n)`: would `n` more fit, without drawing.
7. `Meter::hold_more(n)` and `let_go(n)`: for an allocation made by someone else's code.
8. `Meter::back_to(held)`: its `give_to`.
9. A list grows to four items at least (`.max(4)`); here a pushed list goes 1, 2, 4.
10. `impl Display for Refused`.

Not to be brought over: `of_output`, `of_bytes`, `of_work` and its fixed `for_host`. They are defaults by another name. `zeroed(n)` is
`filled(n, 0)`. Its `filled` takes `Clone`; I did not check that each of its callers has a `Copy` type.

## B. The player and hosts

### 8. The worker: the locking, by reading

- Two locks. `pics` is held by the worker for its whole life and nobody else takes it. `q` is held for moments: never across a decode,
  a read or a draw. The heap's lock is taken inside `q`, never the other way. I found no cycle.
- Lending the window: `At` -> `Lent` -> `Drawing` -> `None`, each change under `q`. The window waits for one draw, not for a decode. A
  `Lent` surface is always taken before the worker looks at a seek or the end, so the window cannot be left waiting by those.
- Seek: the flag and the wish are set under `q` and cleared under `q`, so a later seek is not lost.
- Resize: no join. A picture made for the old size is thrown away.
- Close of a film: `exit(0)` at once, no join. Opening another film joins, which waits for the next stop check, one draw, or a disk
  read (up to some seconds on a busy disk).
- A panic in the worker sets `ENDED`; the main loop, both waits and the file reader look at it. So the window learns of it. If the
  kernel ends the thread for a fault, no panic runs. I did not read what the kernel does then.
- One worker at a time (`STACK` and `BODY` are single statics); the player holds one film. Memory over the account across threads is sound.
- **500 ms is not a film's figure.** A film's seek is answered at the next stop check. `LONG_MS` (`input.rs:18`) is for edits alone.

### C33 HIGH (ring 3, the editor): a person's act is forgotten at every packet
`user-stria/src/input.rs:46-49`; `media.rs:626`; `edl/source.rs:378-387`; `timeline_core/src/render/video.rs` `show`

- `packet()` clears `ACT` and restarts the 500 ms. A step to a new place decodes every packet from the keyframe in **one** call.
- **Case:** 250 heavy packets from a keyframe. The person presses a key in the first. That packet ends at 500 ms. The second begins with
  the act forgotten and runs its full share, and so on. The key is answered after the last packet.
- By the constants, one packet's full share at 1080p: AV1 12 s, VP9 1.9 s, H.264 1.8 s, VP8 0.4 s. If nobody acts, it always runs in full.
- A packet of 450 ms is never stopped at all: 250 of them are 112 s.
- **Cure now:** clear `ACT` when the main loop has taken the events, not at each packet; time the 500 ms from the act or from the start
  of the pass; once it is reached, return the held picture for the rest of that pass. 100 ms would then do.
- **Cure proper:** the renderer on a worker (QUEUE CODECSIZE-EDIT-WORKER).
- After such a stop the pictures up to the next keyframe are decoded over a missing one. No sentence says so.

### C34 MEDIUM (ring 3, the editor): moving the pointer hides the close and every other act
`input.rs:16`, `:61-70`; kernel `INPUT_RING_CAP` 32, "full: drop the newest"

- `look` keeps 64 events and then stops reading. Pointer moves are kept, are no act, and are not merged. The kernel pushes two events for
  each report of a relative mouse.
- **Case:** a mouse at 125 reports a second fills the 64 in about a quarter of a second, and the kernel's 32 soon after. Then Escape,
  a click or a close is not seen until the packet ends. A person moves the pointer in order to close.
- On x86 the kernel's own bound covers the close box: it ends the program after 3 s, or at once when the ring is full. I found no such
  bound for aarch64. So "a close is answered at the next stop check" does not hold.
- **Cure:** keep only the last of a run of moves; drop relative moves, which Stria does not use.

### 9. The sentences

| Sentence | When | True? | Suggested |
|---|---|---|---|
| FILM_WORK "Some pictures of this film are too heavy for Stria and are skipped. The picture may look wrong for a moment." | a packet passed its work share; until a keyframe decodes | first half yes; "a moment" can be the rest of a film with one keyframe | "Some pictures of this film are too heavy for Stria and are skipped. The picture may look wrong for a while." |
| FILM_ROOM "This film needs more memory than Stria has. Colour bars stand in for the picture." | account, heap or byte limit refused | yes | keep |
| FILM_LARGE "The pictures of this film are larger than Stria can decode. Colour bars stand in for them." | over 2^26 pixels | yes | "The pictures of this film are too large for Stria. Colour bars are shown instead." |
| FILM_KIND "Stria cannot decode part of this film. Colour bars stand in for the picture." | AV1 changed to a kind we lack | yes, but never shown for H.264 or VP9: C38 | "Stria cannot show part of this film. Colour bars are shown instead." |
| FILM_NONE "Stria cannot decode the picture of this film. Colour bars stand in for it." | no decoder at open | yes; lost if the sound also has no decoder, which writes over the same note (main.rs:713-718) | "Stria cannot show the picture of this film. Colour bars are shown instead." |
| FILM_THREAD "Stria could not start this film: there is no memory or no thread left for it. Close something and open it again." | no stack or the kernel refused a thread | cause yes; the advice is wrong where the kernel has no such call | "The computer has no room to play this film now. Close another program, then open the film again." |
| EDIT_DAMAGED "Some parts of this edit could not be decoded, and were not shown or heard." | end of an edit with damaged packets | yes | "Some parts of this edit are damaged and were not shown or heard." |
| EDIT_LARGE "Some pictures of this edit need more memory or work than Stria has for them, and were not shown." | the same, all refused for size | yes | "Some pictures of this edit are too large or too heavy for Stria and were not shown." |

"packet" and "stack" do not appear. "thread" appears once. "decode" appears in five; most people will not know it.
Other text a person sees at open is older and still technical, for example `audio: {:?}` (main.rs:715).

### C35 MEDIUM (host, Aether): images fetched with the page still hold the page, and the Stop button
`handlers/aether/src/net/mod.rs:1103-1106`; `vessels/aether-shell/src/main.rs:441-458`

- They decode one at a time on the tab's own thread, inside `fetch_page`. The page is shown only after the last one.
- The Stop button is looked at only between two of them, because a decode does not yield. A closed tab waits too.
- **Case:** a page with eight AVIFs that state 64 Mpx and cost their full limit: 8 x 75 s, ten minutes of an empty tab. An image that
  finds no memory adds up to 30 s of sleep on the same thread.
- The shell reads its window on another thread, so by reading the window and other tabs still answer.
- **Cure:** decode them off this thread as the lazy ones are, under `room::until`, with a flag that Stop and leaving the page set.

**Lazy images** decode on their own threads: the page scrolls and closes meanwhile. There is no limit on how many threads run. The
one account bounds their memory. A tab that is closed, not navigated, never sets the flag, so its images run to their end.

### C36 MEDIUM (host): "half a minute at most" is not the most
`libs/gneiss_pal/src/dsp/room.rs:51-75`

- The clock starts after the lock is taken, and the lock is held through the wait and the whole decode.
- **Case:** a film holds the room and ten images find none. They wait one after another: up to 30 s each, five minutes for the last.
  Behind one that decodes, each waits for that too, up to 75 s.
- A thread waiting for the lock does not look at `stopped()`. Leaving the page does not free it until its turn comes.
- **Cure:** take the time before the lock; use `try_lock` with the same 20 ms sleep and the same stop.

### C37 MEDIUM (kernel, a person's window): "over the decode budget: work" is shown to a person
`pixel_core/src/webp.rs` `vp8_err`; `kernel/src/video/facet.rs` `open_path`

- vp8_core carries `Refused::words` as `Malformed(words)`, pixel_core passes them on, and the kernel's Facet shows its reason in a
  message window. The crate says "never for a person".
- Host Facet shows "heif: too much work for its size" in the same way (`handlers/facet/src/source.rs:241`).
- It goes when webp.rs moves and maps the limit (the QUEUE entry says so). Facet needs its own sentence: "This picture is too large to
  open here."

### C38 LOW (ring 3): an H.264 or VP9 film of a kind we lack plays black, with no words
`user-stria/src/media.rs:468-470`, `:666`, `:676`, `:706`

- `unsupported` is set from the limit alone. Only AV1 adds its own `Unsupported`.
- **Case:** a VP9 profile 1 film, or H.264 that turns to 4:2:2 in mid-film. Every packet is an error. No bars, no sentence. The sound plays.
- Older than this branch. The variant now makes the cure one line in each arm.

### C39 LOW (host Stria): one heavy packet now replaces a VP8 film by the stand-in
`gneiss_pal/src/dsp/video/vp8.rs:39`; `handlers/stria/src/decode_swap.rs`

- A work refusal is `DecodeError::Unsupported`, which swaps in the test pattern until the next keyframe. The other codecs did this
  already; VP8 was `Corrupt` before. STRIA.ELF keeps the last picture instead. The two should agree.

### 11. C26 and the kernel's WebP (C40 LOW)

- **The figure 3.5 x 10^9 is never reached.** pixel_core refuses more than 64 Mpx first and Facet refuses a file over 16 MiB. One frame
  of 64 Mpx is 7.3 x 10^8 units, its bytes at most 2.7 x 10^8, its painting 4 x 10^8 (not counted today). So about **1.4 x 10^9** is the
  most one still can cost.
- VP8 is whole-number work, so soft floats matter little; the missing SIMD does. If a unit costs 2 to 6 cycles, a Pi 4 at 1.5 GHz does
  0.25 to 0.75 x 10^9 a second. That is **2 to 6 s** for the worst still, not minutes. Slow memory could double it. It is a guess until
  QUEUE CODECSIZE-KERNEL-RATE is done.
- **For about one second on a Pi 4:** 5 x 10^8 units, painting included.
- **Would good ones decode?** A 12 Mpx still is 1.3 x 10^8 for the blocks, about 0.5 x 10^8 for 3 MB, 0.7 x 10^8 for painting: 2.5 x 10^8.
  It passes twice over. 24 Mpx just passes. 64 Mpx does not.
- I agree with the QUEUE entry: measure first, and give Facet a stop rather than refuse good large pictures. Opening is a direct call
  from the caller; I did not trace which task that is.
- An animated WebP has a new budget for each frame.

### 12. The earlier findings

| Finding | State by reading |
|---|---|
| C20 | closed; C30 to C32 are what is left |
| C21 | open; the merge condition |
| C22 | closed for films; open for edits (C33, C34) |
| C23 | closed. The allowance runs on the wall clock. Restarted times go on at the next keyframe; one wrong time moves nothing |
| C24 | memory closed (one account). Time and stop closed for lazy images; open for fetched ones (C35, C36) |
| C25 | closed in size and work. hevc_core's buffers are infallible after the ask, as stated |
| C26 | the constants are gone from the crate; the rate is not measured |
| C27 | closed |
| C28 | closed. Bars are drawn in place; a black window is no longer possible there |
| C29 | closed: `ready`, the test, the overflow, cgroup limits. Open: demux_core's packet buffer is infallible |

A cgroup's own limit is read, not its parents'. Small.

**Tests.** The `fixtures_same.rs` files and `speed_pins.rs` are untouched in this delta. Each still has its assertions (counted by grep; I read vp8's, which asserts its hash).
hevc's tests changed in how the decoder is made, plus one new test. `stria_ahead.rs` runs the real `ahead.rs`
over real threads with a stand-in decoder: it tests the hand-over, not the four cores' stop, not a worker's death, not the edit road.

**New panics.** None in kernel or ring-3 code by reading. Aether has three new `lock().unwrap()`, in its house style.

**`unsafe`.** Two sites in shipped code, both in `ahead.rs`: `Send for Lent` and the slice made from it. By reading the borrow outlives
the wait. The rest is in tests.

**Guarded files.** player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs and every kernel crate file are not in the
file list of `48f9cd707..764f0baf5`.

## Not read, or only skimmed

- the four codecs beyond the delta, the charge sites and the grep hits; no cost constant was checked against a machine
- hevc_core beyond its diff; its infallible buffers one by one
- user-stria: export, selftest, scan and poster beyond the lines quoted; how the sound follows a film whose times restart
- the kernel's thread code (what a faulting worker does to its program); the aarch64 close road; which task opens a picture in Facet
- vessels/aether-shell beyond the load road; Aether's PNG, JPEG and WebP roads, which this branch does not stop
- LEDGER and QUEUE beyond the changed lines; Cargo.lock; pixel_core at 8983a7ade beyond budget.rs
- the hand-built STRIA.ELF files and their sizes
