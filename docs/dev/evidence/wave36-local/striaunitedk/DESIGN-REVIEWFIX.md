# STRIAUNITEDK, review round (LEDGER SR10259): the FAIL of exec-striaunited-kernel 7e53fb323, the seat's decisions 1-7

Branch `exec-striaunited-kernel` at 7e53fb323. The review: scratch/striaunitedk-review.md (A1-A9). Line numbers are vplay.rs at
7e53fb323 unless named. The premise, the seat's: vplay.rs is only a caller; anything it decides is a defect.

## ALIGN

(a) CODEX handler: **Stria** (A/V, docs/CODEX.md:41); the editor face is Stria's (handlers.md:26), ONE app (R104).

(b) Capability: "what Stria's editor face does with a typed line, a press's word, and a scrub's sound". The ONE `no_std` core is
**`unaos/libs/media/timeline_core`**: `face::help_search`, `face::entry_input` / `Entered::Accept`, `face::not_a_word_note`,
`face::press` / `Pressed::Verb`, `face::release` / `ReleaseArm::Badge`, `face::perform` (`Plan`, `Effect::Scrub`). The callers:
the host `handlers/stria/src/nle_face.rs` (read only) and the kernel Player's EDL band `unaos/crates/kernel/src/video/vplay.rs`
(this round changes only this caller, its fixture and the docs). Nothing moves into the core; nothing in the core or host is edited.

(c) The host's road for each, and what vplay.rs does now:

| | host | vplay.rs at 7e53fb323 | this round |
|---|---|---|---|
| an accepted line | `self.verb(&line)`, else `not_a_word_note` (nle_face.rs:11259-11262); `help <q>` is `help_search_verb` inside the word road | `help_search`, then a `face::VERBS ∪ keys::ROWS` lookup that sends a found word through `face::route` (2203-2206) | `help_search`, then the word road `edit_word_road(path, line, ms, true)` always. The lookup goes. |
| bare `help` as a word | `verb_unnamed` `"help" => self.help.toggle()` (nle_face.rs:305) | reached only through the lookup's `Route::Verb("help")` | the word road's face-state words gain `"help"` -> `help_toggled` (the host's own word-road arm; `face::help_search` answers `None` for bare `help`, help.rs:86-90) |
| a press's word | `Pressed::Verb(w) => self.verb(w)` for any `w` (nle_face.rs:470) | performs only `*w == "snap"` (2659-2664) | any `w` is posted (`PRESS_WORD`) at router depth and run through the word road on the pass by `edit_drag_end`, after the release's arm |
| the scrub / click sound | `scrub_burst(from)` / `click_burst` | `Effect::Scrub(_) => {}` (2868) | NOT performed: `snd` streams from a seek point (`snd::open(reels, tl, seek_ms)`) and has no bounded mode; a burst would be a second engine. Docs say so (decision 3) |
| a press the help takes | n/a (the host repaints every answered input) | `band_note_clear` (no repaint) then `return true` before `edit_router` (2639-2641) | `band_note_clear` returns whether a note was there; `edit_press` marks `BAND_DIRTY` when it was. The comment at 2639 says that. |

What I will NOT duplicate:
- no word lookup of a line in VERBS / ROWS, no `face::route` for a line (a line is not a key);
- no list of press words: every `Pressed::Verb` word takes the one word road;
- no second sound engine and no burst renderer in vplay.rs.

The core LACKS a shared face word road. The host's `Face::verb` (nle_face.rs:5119) and the kernel's `edit_word_road` each decide
which words are face state (`help`, `roll-tool`, `target`, `snap`, `meters-reset`, `zoom*`, `point `, `seqrate`); `self.verb` is
host `std` code, unreachable from `no_std`. This round does not write a second road: the line goes to the kernel's EXISTING
word road, and the one new arm (`help`) is the host word road's own arm. The lack is reported to the seat by name.

(d) Data and locks:
- New `static PRESS_WORD: Mutex<Option<&'static str>>` (vplay.rs, next to `SCRUB_WANT`). `edit_press` (router depth, EDIT held by
  `try_lock`) stores the word with `try_lock` (busy: the word is dropped and the wire says so). `edit_drag_end` (the pass) takes
  it after `face::release` and runs `edit_word_road` with EDIT dropped first. A press clears a stale word before the walk;
  `edit_close` clears it. Lock order: EDIT -> PRESS_WORD; PRESS_WORD is never held while EDIT is taken.
- `band_note_clear() -> bool` (was `()`); the other callers ignore the bool.
- No new state in `Edit`. Router depth still only try-locks EDIT.

(e) The shape of each change (one commit each, each builds):
1. **edit_line** (2179-2207): delete the VERBS/ROWS match; the tail is `edit_word_road(path, line, ms, true)`. In
   `edit_word_road` the first line gains `if verb == "help" { return help_toggled(path); }` beside `roll-tool`. The doc comment
   says the line takes the host's road. `edit_route`'s `line` parameter is then always false: it goes.
2. **Pressed::Verb** (2659-2664): `Pressed::Verb(w) => press_word_post(w)`, no literal. `edit_drag_end`: after the release's arm,
   `press_word_take()` runs the word road at the playhead. The snap badge's `snap` then toggles on the pass, at the release, not at
   the press (the host toggles at the press). Named in NOTES.
3. **A9**: `band_note_clear` returns a bool; `edit_press` marks `BAND_DIRTY` when a note was cleared; the comment says so.
4. **edit_effect** comment (2868): names NLE-SCRUB-KERNEL-SOUND and the new NLE-KERNEL-CLICK-SOUND.
5. **tests nleplan** (vplay.rs tail):
   - every typed byte goes through `fixture_door(path, b, ms)`: `edit_verb(b).is_some() && edit_live(path)` then `edit_key`,
     the half of player.rs `edit_post` / `edit_pass` after `key_route` (player.rs:2291-2306). The help leg types `t` (no ring
     row: `edit_verb(b't')` is `None` with nothing up) and reads the query `t`; red if `edit_typing` answers false.
   - the scrub leg: after the move, a parked `Job` (no task, `eos`) for the fixture's path, then `present()` on a small buffer:
     its `scrub_pass` (516) takes the posted step and `start_at` restarts the job at the step's ms; the leg reads `JOB.seek_ms`
     == `seek_ms(tb, 20)`, then `stop()` and `JOB` cleared. A live job at entry SKIPs the leg as busy (`finished()` false).
     Red if line 516 goes.
   - the entry leg selects the video clip (0,0) first, so `split` acts on the selection the core reads, not on the
     re-targeting; the leg also accepts `help sp` and reads `hs.shown`, `hs.query == "sp"`. Red if the `help_search` arm goes.
   - a `badge` leg: snap off, a press in `view::snap_badge_rect` and its release turn snap on. Red if the Verb arm posts nothing.
   - verdict gains `badge=`.
6. **Docs**: QUEUE (NLE-KERNEL-TYPING-DOOR rewritten: NO key opens the entry line on UnaOS; new NLE-KERNEL-ENTRY-OPENER,
   NLE-KERNEL-ESC-HELP, NLE-KERNEL-ENTRY-VOCAB, NLE-KERNEL-TYPED-LOSS, NLE-KERNEL-CLICK-SOUND; NLE-FIXTURE-ROOT names the
   `reason=fixture-write` SKIP); LEDGER SR10259 (the scrub's picture shows, its sound and the click's do not; the entry line is
   unreachable on metal; aarch64 compiles none of the editor code); NOTES (the same; part-1 row (a) marked superseded).
7. **DESIGN-TYPINGDOOR.md**: design only, player.rs verbatim before / after; not applied (player.rs guarded).

(f) Evidence: the x86 kernel cargo check per commit; the five go-reds as temporary mutations (each built, run in QEMU or argued
from the check where it is a build error, then restored; listed in mutations.md); the QEMU lane on the final tip; one whole
`./arroyo check`. Anything shown only by compile or host test is said to be so.

## MEASURE

`MEASURE: PASS` (measurer ab760ddcd249d334d, opus, read-only, at 7e53fb323). Its points, taken in the cut:
- The host's press arm is nle_face.rs:462 (not 470; 470 is `scrub_burst`). The docs use 462.
- The scrub leg's `start_at` spawns a real `play-vedl` task on the fixture's EDL (it refuses `reel-missing`: no reel is written).
  The leg waits for `finished()` (bounded) before it clears `JOB`, so no late task re-seeds `EDIT` after `edit_close`. The
  fixture's header no longer says "no job".
- The scrub leg's direct `edit_scrub_step` call goes (it would set `SCRUB_SOUGHT` and make `scrub_pass` return early); the
  parked `Job`'s `seek_ms` is `u64::MAX`, never the step's ms.
- Entry leg wording: selecting (0,0) does not stop the re-targeting; (0,0) is the clip it would pick, so the leg passes with
  or without it. Said that way.
- No Space is typed through the fixture's door (player.rs takes Space in `key_route` on metal): `help sp` and `history 0` are
  seeded with the core's `enter <text>` (`face::entry_text`), then Return goes through the door.
- After `help sp` the help is closed (Return through the door) before the next sub-leg.
- `edit_route`'s `Route::Verb("help") => help_toggled` arm goes: `Route::Verb(w)` reaches the word road, whose `help` arm answers.
- QUEUE names the felt cost of dropping the lookup: a typed `play`, `stop`, `shuttle+` or `enter` gets the not-a-word note on
  UnaOS; the host runs `play` (nle_face.rs:300).
- QUEUE names the snap badge toggling at the release (host: at the press).
- Four go-reds (TYPING, line 516, the `help_search` arm, the badge's word). `edit_drag_end` takes the posted word whether or
  not the release answers an arm.
