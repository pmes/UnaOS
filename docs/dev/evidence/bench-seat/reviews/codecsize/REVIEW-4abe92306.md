# Review: budget_core at c9e7128f0, and exec-codecsize 764f0baf5..4abe92306

Independent review, by reading only, by sha only. Nothing was built or run. Times are reckoned from counts, never measured.
`unaos/libs/sys/budget_core` is the same at c9e7128f0 and at 4abe92306 (`git diff --stat` prints nothing).
Findings go on from C41. Paths: `bc` = `unaos/libs/sys/budget_core/src/lib.rs`, `us` = `unaos/crates/user-stria/src`.

## Verdicts

- **A. budget_core: adopt after these exact changes** (the list below). Only change 1 breaks adopters if it is made later. The
  allocation road is sound by reading.
- **B. Merge 4abe92306 into the tree that boots on real hardware: yes, on last round's condition.** The merge also moves
  `pixel_core/src/webp.rs:348-349` from `decode_key_frame_strict` and `to_rgba` to the `_within` forms, with a live room (C21, open).
  I found no new halt or panic in kernel code. The one kernel file in the round is `video/facet.rs`.
- **C. Push the branch: yes.**
- For a person: look at C48 (an edit's picture can stand still while its sound goes on) before the editor is called good.

## A. budget_core

### The exact changes

| # | Change | Breaks adopters if made later |
|---|---|---|
| 1 | Rename `Meter::left` (:424) to `left_work`. `left` is work here, while `Account::left` (:150) and `Meter::left_bytes` (:534) are bytes. | **yes** |
| 2 | C41: `ask` (:596) calls `hold_total(sum)`, without `.max(self.allowed)`. | no |
| 3 | C42: a charge refused inside a `lap` ends the lap and not the job, or the doc says that it can end the job. | no, but behaviour changes |
| 4 | C43: say at `charge` and `steps` that a row's cost may come from the file, and that a row over STEP must be split. | no |
| 5 | C44: the worked example gives its room back at the end and after an error, and shows `begin` for an item larger than a byte. | no |
| 6 | C45: widen the gate test. | no, but it may turn an adopter's build red |
| 7 | C46: six sentences of doc, below. | no |

Decide now, as it breaks later: `stop` is a bare `fn() -> bool` with no context. Every caller needs a static or a thread-local to
say who is to stop. user-stria and Aether both do it that way, so I would keep it, and say so in the doc.

If anything is to be cut, now is the time: `zeroed` (= `filled(n, 0)`), and `less` (one use, gneiss_pal's image.rs). I would not
hold adoption for either.

### 1. The seven changes, the ten additions, C30-C32

All present and right by reading. The seven: `hold_total` before the count; the undo after a refusal; `begin(held)`; the
debug_assert in `charge`; units for XML, font and PDF; the nesting note; `max_output` with the gate test. The ten: `on_live` with a
cap, `left_bytes`, `held` and `most_held`, `left`, `lap` and `restart`, `fits`, `hold_more` and `let_go`, `back_to`, `.max(4)`,
`Display`. C30, C31 and C32 are closed, each with a test.

### 2. Soundness

- **Growth.** One road, `ask` then `grow`: max_bytes, then the account, then the live heap, then `try_reserve_exact`. `push`,
  `extend_from_slice` and `resize` run only inside room already reserved. I found no aborting allocation in shipped code.
- **Two gaps, both by design.** Up to 4,095 bytes a meter pass without the live-heap ask. `hold_total` does not ask the live heap.
  In both cases `try_reserve_exact` is still the backstop.
- **Arithmetic** saturates or is checked. `Allowance` multiplies in u128.
- **`Held`** is not Clone and gives back in `Drop` only, so once.
- **`Account`**: the draw is a compare-and-swap loop (`try_update`). Relaxed is enough for a counter that guards no other memory.
  `refill` (:133) is not atomic with a draw and counts bytes set aside but not yet allocated. The live-heap ask covers it. LOW.
- **`Meter`** is Send and not Sync (Cells). A decoder cannot share one across threads; each thread needs its own on one account.
- **Panics**: none in release. One debug_assert is reachable from a file (C43).
- **no_std**, `forbid(unsafe_code)`, no dependencies. The one feature is `std` (for_host).

### 3. The public surface

| Item | One line | Mark |
|---|---|---|
| `STEP` | 10^7 units: the longest work between two stop checks | keep |
| `Budget { .. }`, `new` | the limits; three bare u64s in a row are easy to swap | keep; name them in the doc's example |
| `Budget::on_live` | the kernel's rule: a live heap with a cap | keep |
| `Budget::for_host_of`, `for_host`, `available`, `meminfo` | the host's rule, from what memory is free | keep; `meminfo` could be private |
| `with_output, with_bytes, with_work, with_live, with_stop` | one field changed | keep |
| `less` | bytes less n | could go |
| `Live` | what is free, and what to keep | keep |
| `Account::new, refill, refill_idle, out, left, hold` | one room for many meters | keep |
| `Held` | a part of the account, given back on drop | keep |
| `Allowance::new, packet, spent, SHARE, BURST, RATE` | a film's work per packet | film policy, not a font's; keep, say so |
| `Refused`, `words`, `Display` | the five refusals | keep; `words` beside `Display` is two ways |
| `Meter::new, budget, set` | made; read; a new budget | keep |
| `spent, left, widest` | work done; work left; the largest single charge | rename `left` |
| `begin, restart, lap` | a new job; the same without bytes; a step's own limit | keep; three names to tell apart in one paragraph |
| `charge, prepay, steps, output` | work after; work before; work by rows; the output limit | keep |
| `hold_total, hold_more, let_go, back_to, release_to` | bytes the meter did not allocate | keep; needs the one paragraph |
| `held, most_held, left_bytes, fits` | what is held; its peak; what is left; a question without a draw | keep |
| `room, filled, zeroed, copied, append, push, give_back` | the allocations | keep; `zeroed` could go |

- **No use outside the crate in this tree yet:** `left_bytes`, `hold_more`, `let_go`, `back_to`, `lap`, `most_held`, `on_live`.
  Their shape has been tried only by the crate's own tests.
- **A no-limit budget by accident: no.** There is no `Default`. A caller must write u64::MAX by hand.
- **Constructors:** the kernel's rule is `on_live`; a ring-3 account is `new` with the account and `with_live`; the host is
  `for_host`. All three exist.
- **The unit of work** is given for a font, XML and a PDF. A font shaper has one trap: work refused stands until `set`, so a font that
  lives for the whole program needs `lap` or `set` for each glyph (C46).
- Public fields and exhaustive enums: a later field or refusal breaks struct literals and matches in every adopter.

## Findings, section A

**C41. LOW. bc:596.** `ask` holds the larger of what is needed and what was already allowed. Case: 100 bytes allowed, 10 made, then
`set` to a budget of 50, then an ask for 5. It is refused as `Bytes`, although 15 would be held. Cure: `hold_total(sum)`.

**C42. LOW. bc:486-494.** The doc says a step that ran out ends alone. Case: a job of 100 with 80 spent, `lap(10)`, `charge(50)`.
The charge passes the job's limit too, so the whole job is marked spent, and one bad glyph ends the font.

**C43. LOW, a panic in debug builds only. bc:470.** The debug_assert on a charge above STEP can be reached from a file. Case:
`steps(h, w * cost)` with w = 2^27 and cost 3. A debug build panics; a release build runs past the stop rule without a word. The
last review asked for this assert, so this is its other side. Cure: change 4, and an adopter's test on `widest` with a wide file.

**C44. MEDIUM, because it is what six cores will copy. bc:21-41.** The worked example never gives its room back at the end of a
call, nor after an error. Case: a reader fails on a large file and then sits idle. It keeps its part of the shared account until its
next `begin` or its drop, and other readers are refused. The four codecs do release, so the example is behind them. And
`begin(self.kept.capacity())` is right for bytes only: a `Vec<u32>` is counted at a quarter of its size. Cure: end with
`release_to`, on both roads, and make the private `size` helper public (`bytes_of(&Vec<T>)`).

**C45. MEDIUM. bc:1032-1076.** The gate test is what keeps adopters honest, and it has holes.
- It stops reading a file at the first `#[cfg(test)]` in column 0. Code after an early `#[cfg(test)] use` is never read.
- It does not look for `resize`, `extend`, `push`, `format!`, `to_string`, `to_owned`, `Box::new`, `clone`, or a collect into a
  `Result`.
- It reads `unaos/libs/*/*` only. The other team's cores are outside it unless they lie there.
- hevc_core has 69 lines on its list of allowed ones: open work, stated.

**C46. LOW. Docs owed**, one sentence each:
1. Put the meter last in a struct. Fields drop in order, and a meter dropped first gives room back while its buffers still stand.
2. Only `Vec` has a metered road. A String is a metered byte Vec and then `from_utf8`. A map, an Rc or a Box is counted with
   `hold_more`, and its allocation still aborts when the heap is empty.
3. `give_back` counts the outer Vec only.
4. `Meter` is not Sync.
5. `hold_total` does not ask the live heap.
6. Refused work stands until `set`; use `lap` for each glyph or object.

## B. The round

### 4. The editor's worker: C33 and C34 are closed

- **Cancel.** Dropping a seat marks its place gone and, if the worker is at it, sets the cancel under the board's lock. The worker
  clears it under the same lock when it takes a job. I found no way to lose a cancel.
- **Longest stretch between two stop checks:** 10^7 units, about 10 ms at 10^9 units a second, and 13-40 ms by my guess on a Pi 4.
  Clearing one buffer counts as one step. Numbered picture files (PNG and others) have no stop at all; that is queued as
  CODECSIZE-SCRUB.
- **An act answers** within the 8 ms pass plus the conversion of one picture on the window's thread (tens to hundreds of ms for a
  4K or a 64 Mpx picture).
- **Pointer moves.** An absolute move is merged only with the one directly before it. Presses, releases and keys keep their order.
- **Locking.** The board's lock is never held across a decode, a read or a drop. I found no cycle.
- **A dead worker.** A panic ends the program by `leave_if_ended`. What the kernel does when the worker faults I did not read.
- **Memory** goes through the account. **Shared with the film's worker:** the lock, the thread, the cancel flags, the decoders. The
  loop itself (wait, stop, join) is written twice.

### 5. Host Aether's page images: C35 and C36 are closed as built

- Workers hand pictures back by message; the tab's own thread takes them in `tick` and lays out again at most four times a second.
- **An old page's picture in the new page:** I found no way. The gone check, the leave and the hand-over are all under one lock.
- **Duplicates** are merged by address.
- **Security checks are the same on both roads:** content policy, mixed content, partition, service worker and file: reach are asked
  before the queue. `read_part` (`handlers/aether/src/chrome/host.rs:1219`), now called on a worker, reads no thread-local state.
- **Canvas.** `js/canvas.rs` has no cross-origin mark at all: `drawImage` of another site's picture and then `getImageData`
  (:852) gives its pixels to the page. By its place this is older than the branch and is not a finding on it, but it should have a
  queue row. I did not look for a check outside canvas.rs and webgl.rs.

### 6. The test's first two runs

By reading, they wrote to `$XDG_DATA_HOME/aether/http-cache`, else `~/.local/share/aether/http-cache`: one file for each cached
answer, for addresses at `127.0.0.1:<random port>`, holding test bytes. The cache has a size limit. Harmless to leave. The folder
exists on this machine and is the real browser's cache too, so do not clear it for this. The test now names its own folder.

### 7. C37-C40

| | State |
|---|---|
| C37 | closed for the limits. Other kernel errors still show a hyphenated token to a person, and the kernel matches on the start of a string. LOW |
| C38 | closed for VP9, AV1 and H.264; VP8 has no kinds |
| C39 | closed: a packet too heavy is left out, the last picture stands (grey if it is the first), and the next has its own share |
| C40 | closed as reckoned |

**The `host` feature.** Only `libs/gneiss_pal/Cargo.toml` turns it on. arroyo builds the kernel from `crates/kernel`, in a workspace
that leaves `libs` out, and the kernel's one path to gneiss_pal is unafs's `std` feature, which it turns off. So by reading the
kernel is built without `host`. No gate asserts it (C53).

### 9. The rest

- **Fixture hashes:** no `fixtures_same.rs` or `speed_pins.rs` changed in this round. The VP8, VP9, AV1 and H.264 ones still
  assert. hevc_core has no such file.
- **New panics:** an `expect` in timeline_core's `refill`, and lock unwraps in Aether in the house style. None in kernel code.
- **Real `unsafe`:** the lock's two sites, moved out of ahead.rs and now asking `T: Send`, and one new site in `us/desk.rs` `work()`,
  sound because the desk joins its worker before its shared part is dropped.
- **Guarded files** (player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs): none is in the name list of
  48f9cd707..4abe92306.
- **handlers/matrix:** the same files stand at 48f9cd707, where `usage_core/src/unafs_walk.rs` reads `superblock` and
  `unafs/src/fs.rs:480` has it `pub(crate)`. The failure is not from this branch.

## Findings, section B

**C47. MEDIUM. `libs/gneiss_pal/src/dsp/room.rs:25, 118`.** The 30 s a page may wait for memory is the sum over its workers. Eight
waiting workers use it up in under 4 s. Time spent waiting while another worker decodes counts too: one decode of 5 s with seven
waiting is 35 s. After that every picture of the page that finds no memory fails at once, later ones too. So "slower on a small
machine, and whole" (:96) does not hold. Cure: count wall time once for the page, and start again whenever a picture gets done.

**C48. MEDIUM. `us/edl/play.rs:734`, `timeline_core/src/render.rs:804, 816`.** An edit that decodes a little slower than real time
shows a frozen picture while its sound goes on. The renderer goes through the missed steps in order, every one is decoded, the clock
moves on, and the worker decodes nothing ahead. Case: a 4K clip at 90% of real time, or any clip at 4x. The old road showed one
picture a tick, at the price of a window that did not answer. Cure: after some 200 ms of waiting show the newest picture there is,
and let the worker decode one ahead.

**C49. MEDIUM. `handlers/aether/src/images/mod.rs:42`.** A `data:` picture is decoded on the tab's own thread, with no wait and no
stop. An AVIF of 64 Mpx has a budget of some 75 x 10^9 units: over a minute of a dead tab. And a picture that fails is not
remembered (`?` returns before the insert), so every layout or paint decodes it again. The first half is queued as
CODECSIZE-DATA-IMAGE; the repeat is not in that row. Cure now, one line: remember the failure.

**C50. MEDIUM, older than the branch. `unaos/libs/media/pixel_core/src/jpeg.rs`, the 0xDA arm and `decode_scan`.** A progressive JPEG
has no limit on the number of its scans. A scan of empty runs costs some 80 bytes and visits every block: a million of them for a
64 Mpx grey picture. A file of 10 MB holds over 100,000 such scans: minutes at the least. After a tab closes, AVIF stops, PNG and
WebP end in 1-3 s each by my reckoning, and this one goes on. The kernel's Facet uses the same decoder. Cure: work metering when
pixel_core adopts budget_core; it belongs in that core's first tests.

**C51. MEDIUM. Sentences that can be false** (`us/main.rs:657, 667, 700`; `us/edl/source.rs:55-57, 241, 254`;
`us/edl/play.rs:202`). See the table.
- A disk that fails while the tables are read says that the file is damaged. So does a header above the memory cap (`TooBig`).
- `render_refusal` says "A clip in this edit cannot be played." for every other error, no memory included.
- The count of damaged packets lasts for the edit's life and is shared with the thumbnails. A clean play can end with "Some parts of
  this edit are damaged and were not shown or heard."

**C52. LOW. `us/input.rs:16, 63`.** During an export the window's thread waits for one picture and only stores events. A held key
fills the store of 64 and then the kernel's ring, and Escape can be lost while one heavy picture decodes. Cure: `left()` drops what
an export ignores.

**C53. LOW.** Nothing asserts that the kernel is built without vp8_core's `host`. In the root workspace the feature is on for all, so
the test `a_kernel_still_is_a_second_of_work` is compiled out there without a word. Cure: one line in arroyo's check that reads
`cargo tree -e features`.

**C54. LOW. `handlers/aether/src/ledger/mod.rs:7`.** The ledger is per thread. A failure recorded while a page picture is decoded on
a worker is lost to the tab's ledger. New for page pictures.

## 8. The sentences (`us/budget.rs:129-171`)

| Name | Mark |
|---|---|
| FILM_WORK | true; plain |
| FILM_ROOM | true; "stand in for the picture" where the others say "are shown instead": use one form |
| FILM_LARGE, FILM_NONE, FILM_MUTE | true; plain |
| FILM_KIND | true; "part of" can be all of it |
| FILM_THREAD | the advice is wrong where the kernel refuses a thread for another reason than room. Better: "This film cannot be played now. Close another program, then open the film again." |
| EDIT_THREAD | the same, with "edit" |
| OPEN_ROOM, OPEN_LARGE, OPEN_LONG | true; OPEN_LONG and OPEN_ROOM are near, but have two causes |
| OPEN_EMPTY, OPEN_READ, OPEN_NOTHING | true; plain |
| **OPEN_KIND** | **can be false** (C51): ask for a read fault first and say OPEN_READ; for `TooBig` say OPEN_ROOM |
| EDIT_ROOM, EDIT_SIZE, EDIT_TEXT | true; plain |
| **EDIT_CLIP** | **can be false** (C51): `Room` should say EDIT_ROOM |
| **EDIT_DAMAGED, EDIT_LARGE, EDIT_MIXED** | **can be false** (C51): count for each play, and leave the thumbnails out |

No two of the 22 say the same thing of the same case. "Heavy" in FILM_WORK and EDIT_LARGE is the one word a person may stop at;
"take too long to decode" is no better, so I would keep it.

Text that is still technical, and a plain form:

| Now | Plain |
|---|---|
| "This edit cannot be read: line 3: bad timecode." | "Line 3 of this edit has a time that Stria cannot read." |
| "… line 3: not an EDL line." | "Stria does not understand line 3 of this edit." |
| "… line 3: unknown channel" / "unknown FCM …" | "Line 3 of this edit asks for something Stria does not know." |
| "… record span differs from source span" | "On line 3 of this edit the two lengths do not match." |
| "This edit cannot be played: {the scheduler's words}." | clip past the end: "A clip runs past the end of its file."; all others: "This edit uses clips in a way that Stria cannot play." |
| "Could not read it (code -5)." (`us/poster.rs:158`) | "This file could not be read." |
| the export's "could not write (…)" and "its files could not be removed (code N)" | "The export could not be saved." and "Some files of the export could not be removed." |
| "Reel A: its rate is too fine for this edit." | "The frame rate of reel A does not fit this edit." |

The code and the core's own words stay on the wire, where the builder needs them. `stop_words` (`us/edl/play.rs:207`) is plain now.

## Not read

- The four codecs beyond the round's diff; hevc_core beyond names; pixel_core beyond webp.rs's call and jpeg.rs's marker and scan
  loops (the refinement of a progressive scan I did not read to its end).
- The kernel's thread, fault and heap code; what a fault in the worker does.
- poster.rs beyond its messages; face/selftest.rs; the shell beyond the load and tick road.
- `handlers/stria/tests/stria_desk.rs` I read; the other new tests only in the diff.
- LEDGER and QUEUE beyond the changed lines; Cargo.lock.
- No test or build output was seen. The builder's claims of green runs are not judged here.
