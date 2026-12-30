# Review: exec-codecsize 24890970f..90e728f4a (round 8)

Independent review, by reading only, by sha only. Nothing was built and no test or gate was run. One count was made: the checker's own size
function over the text of budget_core's two files, in memory. The builder's reds and greens are the builder's.
Paths: `us` = `unaos/crates/user-stria/src`, `kw` = `unaos/scripts/kernelwall-check.py`.

## Verdict

- **Push 90e728f4a in place of 28548a608: yes.**
- **Merge into the tree that boots on real hardware: yes, on the carried condition C21** (`pixel_core/src/webp.rs` moves to the `_within` forms
  with a live room). It still stands: `decode_lossy` calls `decode_key_frame_strict` and `to_rgba` at this tip. The delta touches no kernel file.
- **user-stria settled enough to merge with exec-demuxsize now: yes.** What is left (C72 to C78) is LOW and sits in `edl/pace.rs`, `edl/play.rs` and one
  document. The merge itself is work, and has one trap (C79).
- GATE-KERNELWALL stays red until the seat writes a row (section 3).

## 1. The freeze and the moved tests

- `git diff ee738cd63 90e728f4a -- unaos/libs/sys/budget_core/src` is empty (0 bytes).
- **Dropped tests: none.** Round 7's changes to the two gate tests, with every C55 case, are in `tests/buffers.rs`. It reads files and needs no item of
  the crate, private or public. The other tests in `src` were not changed between ee738cd63 and 24890970f.
- "Moved" is not quite the word: `src` has its OLD copies of the two tests back. See C76.

## 2. C62 to C71

| | State | Where |
|---|---|---|
| C62 | closed | `us/edl/play.rs:774-779`: a refusal clears `roomy` in both cases; `:742` then asks for the clock's picture only, so a late one is owed and both stand |
| C63 | closed for a heap that shrank; open for an account that was filled when the heap was short | `pace.rs:212-230`, `play.rs:724, 923`. Left: C74 |
| C64 | closed | `pace.rs:83, 94`: `Pause` only when `soon` |
| C65 | closed | `us/export.rs` `whole = silent == 0 && word == "none"`; `us/main.rs:1316`. See C79 for the merge |
| C66 | closed: what the row says of the checker is so, by reading | `docs/dev/QUEUE.md`, CODECSIZE-WALL-ROWS. Section 3 |
| C67 | closed | `us/edl/source.rs:625-630, 646, 685`. A clip given up as damaged is no longer also called "cannot play" |
| C68 | closed | `unaos/scripts/buffers-check.sh`, `tests/buffers.rs:49-59`. Section 4 |
| C69 | closed for the sentence; the cost on the window's thread is larger than before | C73, C75 |
| C70 | closed | `play.rs:752-755, 786` |
| C71 | closed | `us/budget/words.rs` |

### The playback states

`roomy`: a second of pictures has room. `soon`: this stand came less than 10 s after the last one ended.

| State | Leaves by | To |
|---|---|---|
| START (stands, `ahead` false) | first picture shown | PLAY |
| PLAY (nothing made ahead) | a picture 200 ms late | STAND; `make_room` asks |
| STAND, picture owed | the picture comes (straight to the window) | STAND, making |
| STAND, making, `roomy` | the next second is made, or the edit has no more | PLAY AHEAD |
| STAND, making | `fit` refused at a quarter | STAND, not `roomy` |
| STAND, not `roomy`, not `soon` | the picture is there | PLAY BARE |
| STAND, not `roomy`, `soon` | the picture is there | PAUSED FOR MEMORY, with its sentence |
| PLAY AHEAD | 200 ms late | STAND; the store is kept |
| PLAY AHEAD | `fit` refused at a quarter | PLAY BARE; what is stored is still shown |
| PLAY BARE (`ahead`, not `roomy`) | 200 ms late | STAND; `make_room` asks again |
| PAUSED FOR MEMORY | play; seek or step; an edit | START; still picture; still picture |
| any that plays | last picture and sound out | ENDED |
| any | a fault | STOPPED, with its sentence |

- **A state with no exit:** none found. STAND with a picture owed waits for the worker, as before this branch.
- **Sound and picture apart:** no more than 200 ms and a pass, but for one long pass (C75).
- **A pause with no sentence:** none. PAUSED FOR MEMORY is said by `say` (drawn by `main.rs:1504-1507`) and kept in `over` for a resize. A short stand is silent by design.
- **Memory asked before it is taken:** yes. `make_room` weighs it; `put` asks the cap and then the account and the heap (`budget::held`) before the pieces, and each piece is a `try_reserve`.
  `whole` is reserved fallibly in `try_keep`; `fit` fills it infallibly at `pace.rs:223`, but only when pictures are stored, and then its room is there already.
- **A person's act:** play, pause, seek, step, shuttle, an edit and an export are answered in every state, on the next pass. Pause, restart and stop each clear the store. Close is the main loop's.

### `from_store`, line by line

The loop ends: each turn moves `made` on, or breaks on waiting, refusal, nothing wanted, or 8 ms (`MAKE_MS`). A direct picture drops the older stored
ones only once it is shown. The second `due` shows a stored one while the clock's is waited for. Its answer (`Waiting`, `End`, `NotDue`) follows from the
next step and the store. A refused picture is counted once. No fault found in it beyond C72 and C75.

## 3. The wall row (C66)

The row proposed in QUEUE:

> `via budget_core path:unaos/libs/sys/budget_core parent=vp8_core size=34487 features=default seat:SR<n> -- <reason>`, with SR<n> a new ledger row that says `budget_core: APP-DEBT ceiling=34487 cure: <text>`

**What the checker's vocabulary gives.** Two classes only, KERNEL and APP-DEBT (`kw:1282`). They are given in two ways:
- `dep` row (the kernel's own Cargo.toml names the crate): the class is WRITTEN in the row.
- `via` row (it comes through another crate): the class is WORKED OUT. It is KERNEL only if a KERNEL crate brings it in (`classes_of`, `kw:1127-1139`). No word in the row can change it.

budget_core comes through vp8_core only, which is reached through pixel_core (APP-DEBT). So today the tree says APP-DEBT, and a ledger row that says KERNEL is red (`kw:1237`).
The class says who brings the crate in, not what it is for. The size is right: 26,696 in `src` and 7,791 in `tests`.

**Who writes it.** LAWS.md:39-47 holds each crate to KERNEL or APP-DEBT and asks a later ruling for a new one; it does not mention `seat:`. SR10309 does: a new crate's class is the seat's
call, in a `seat:SR<n>` row. So the seat writes both rows and an executor does not. LAWS.md should say so.

**The right row, today.** The builder's, with one change: a ceiling with some air, because the size counts `tests/buffers.rs` too, so one new form in the buffers gate's list would turn the wall red.

```
via budget_core path:unaos/libs/sys/budget_core parent=vp8_core size=34487 features=default seat:SR<n> -- the memory bound of vp8_core (APP-DEBT through vp8_core)
ledger SR<n>: budget_core: APP-DEBT ceiling=40000 cure: it leaves with vp8_core, or becomes a KERNEL dep row when a kernel file hands a reader its room
```

**The right row, if the seat holds that it is kernel business.** The class for that exists: KERNEL, on a `dep` row. It needs a true fact first: the kernel names the crate itself. C21 can bring that fact:
if the kernel hands WebP its live room, a kernel file writes `budget_core::Live` or `Budget`, with budget_core in the kernel's Cargo.toml. (`vp8_core` re-exports both names; going through that re-export would keep it APP-DEBT.) Then:

```
dep budget_core path:unaos/libs/sys/budget_core KERNEL size=34487 seat:SR<n> ledger=SR<n> cite=<kernel file>:<line> features=default -- the bound on what a reader of a stranger's file may take from the kernel's heap
ledger SR<n>: budget_core: KERNEL because it bounds the memory every reader in the kernel may take
```

A KERNEL crate under an APP-DEBT one is not red; only the other way round is (`kw:1322`). This is the road I would take. **No new class is needed.**

**If the seat wants the name before the kernel links it,** the smallest honest addition is one class for `via` rows, SUPPORT, written as `<crate>: SUPPORT because <reason>` in a `seat:` ledger row.
The checker should require of such a crate: in-repo path; `#![no_std]` and `#![forbid(unsafe_code)]`; no dependency and no build script; no feature on but `default`; no `extern`, `asm!`, `include!` or
`static mut`; it names no APP-DEBT crate; a hard size ceiling with no `raise`; and it goes red as stale when its last parent goes. It must not pass its parent: vp8_core and yuv_core stay red. It loosens the wall by one
kind of crate, so it needs a ruling and plants in the self-test.

## 4. The `buffers` gate: a raise

- Where: a line `# raise: <reason>` in the crate's own Cargo.toml, new against the parent commit (`buffers-check.sh`, `rose`, `raises`). It is checked for the working tree and for every commit of the file.
- **Any text with one letter or digit passes, so it is a speed bump.** STRUCTURAL_GATES.md says so. Fine: it is printed on each run.
- One late line excuses every earlier raise that had none (it is looked for in the file as it is now). Stated in the document. Removing the line turns the old commit red for good.
- A shallow clone or an export of the tree gives NO VERDICT, not green.

## 5. Sentences changed in this round

| Sentence | Mark | Better |
|---|---|---|
| This edit had to pause, because its pictures were not ready in time. It may pause again. | true where it shows | |
| Some pictures of this edit are shown less sharp, because there is not enough memory to prepare them at full size. | FALSE-POSSIBLE (C72); its "6 s" in sentences.md is not so (C73) | keep the words, cure the condition |
| This edit is paused, because there is not enough memory … Close another program, then open the edit again. | FALSE-POSSIBLE in one case (C74); the advice helps there too | |
| Not saved: a reel's name must be 1 to 8 letters or digits without spaces, and not BL. | true (`A-1` is taken as well; harmless) | |
| The sound of one or more clips stops early, because it is damaged. | true where it shows | |
| This edit's frame rate takes no times here. Set marks, or give the range as two frame numbers, like 250..500. | true: numbers are taken with no whole frame rate (`export_core/src/words.rs:722-726`) | |

## Findings

**C72. LOW. "Less sharp" can be said when no picture was.** `play.rs:938`, `pace.rs:217-219`.
- `fit` leaves `shrink` at 4 when a quarter was refused too. The test for the sentence is only `shrink() > 1`.
- Case: another program takes the heap between `make_room` and the first picture kept. Nothing is stored, the edit goes on with whole pictures straight to the window, and the sentence is shown.
- Cure: say it when a picture kept smaller is shown (a flag set where `due` presents one), not from the setting.

**C73. LOW. The "less sharp" sentence is usually replaced after a second or two and never comes back.** `play.rs:938-948`.
- It waits for the "had to pause" sentence, but that one does not wait for it. Case: first stand under 2 s, pictures at a half: "less sharp" shows as play goes on; the second stand, one or two seconds later, writes over it. `soft_said` is set, so it is not said again.
- `sentences.md` says "once an edit, 6 s". Cure: let the second wait for the first, or say both in one line.

**C74. LOW. It can shrink, or pause, for want of memory that is there.** `play.rs:724`, `us/budget.rs:106, 112`.
- `make_room` asks the heap as it is now. `held` also asks the account ROOM, which is filled only when a decoder opens.
- Case: a browser holds the memory when a long clip's decoder opens, and is closed after. The heap has room, the account has not: each picture is refused, and the second stand pauses the edit "because there is not enough memory".
- Cure: `ROOM.refill(room() - SIDE)` in `make_room`; `refill` counts what is out already. Beside it: `spare` is read before the old store is emptied, so the buffer it still holds is counted as taken.

**C75. LOW. Making the stored pictures smaller is one long step on the window's thread.** `pace.rs:218-228`.
- Up to 25 pictures are each written out whole and shrunk again, pixel by pixel, in one call, perhaps twice (half, then quarter). `MAKE_MS` is asked only after it.
- Case: a 2880x1800 window, play from the store, the heap goes short. That is 25 times 5 million pixels. The picture and the keys stand; the sound runs on for what its stream still holds, then is silent. Not measured.
- Cure: at a refusal keep what is stored as it is, each with its own `shrink`, and keep only the new ones smaller.

**C76. LOW. Two copies of the buffers gate, and they disagree.** `budget_core/src/lib.rs` `mod tests` (the old one: "it only goes down", a shorter list, one line fewer is green) and `tests/buffers.rs` (the gate).
The freeze explains it. Someone who mends the one in `src` changes nothing. Delete the old two when the freeze ends; a QUEUE line until then.

**C77. LOW. A picture paused on stays soft.** `play.rs:1003-1007`. Pause from the store at a half or a quarter: the still picture is the small one, enlarged, until a step or a resize. A person pauses to look.
Cure: `self.still |= self.store.shrink() > 1` before the clear.

**C78. LOW. No test joins the parts.** `from_store`, C65's exit code and C67's counting are in none, as the builder says. `stria_pace.rs` has its own copy of the loop, so a fault in `play.rs` alone passes it. C72 to C74 are all of that kind.

**C79. MEDIUM, for the merge and not for this tip. After the merge, `stria export` can end with 0 on damage that the demuxer passed over.**
- exec-demuxsize adds `Reels::passed_over()` and asks it at the end of play only. This branch's `whole` and `LeftOut` know nothing of it.
- Case: a reel with a damaged stretch the demuxer skips. The export says "Exported N frames", `left_out=0 why=none`, code 0.
- Cure in the merge: `passed_over()` goes into `Damaged::left()` (or into `whole`, the sentence and the wire), and the end of play asks `left().played()` alone.

## 6. The merge with exec-demuxsize (2784ecb04, base 48f9cd707)

A three-way comparison that writes nothing gives conflicts in `main.rs` (23), `play.rs` (7), `source.rs` (7), `poster.rs` (5), `ahead.rs` (2) and LEDGER.md (1).
In `play.rs` its changes are the refusal sentences, the room's sentences and the end's sentence; none is in the pacing. Its `us/words.rs` and this branch's `us/budget/words.rs` are one table twice: keep this branch's.
Merge first, then cure C72 to C77: waiting only makes `main.rs` harder. I did not review exec-demuxsize.

## 7. The rest

- **Guarded files:** player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy and video/text.rs are not in the name list of 48f9cd707..90e728f4a. The one kernel file there is `video/facet.rs`, from an earlier round.
- **Wall files:** kernelwall-check.py, kernelwall.registry, kernelwall.seed and the glassauth and nonet lists are not in 24890970f..90e728f4a.
- **New panics and `unsafe`:** none in shipped lines. The new `unwrap` and `assert` are in tests. The slice at `pace.rs:148` is moved code.

## Not read

- Any output of a test, gate or build; whether the checker takes the rows above was read from its code and not tried. hevc_core's 156 was not counted.
- `edl/seq.rs`, `desk.rs`, `face/` beyond the transport, the pass and the save; `main.rs` beyond the edit's pass, the caption and the exit code.
- `Renderer::video` in timeline_core: what it answers was taken from its callers and the last reviews.
- `buffers-check.sh` was read, its git walk not tried on a merge. The kernel's sound stream. pixel_core beyond `decode_lossy`. exec-demuxsize beyond its diff of `play.rs` and `source.rs`.
