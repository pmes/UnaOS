# STRIAUNITEDK (LEDGER SR10259) — the kernel side of Stria on the united line: one order, one tick-to-ms, one shuttle top, the scrub performed, one plan for every answer

Branch `exec-striaunited-kernel` from `origin/exec-rmbp-striaunited` 30b243bcb. Line numbers below are at 30b243bcb.

## ALIGN

(a) CODEX handler: **Stria** (A/V, "Premiere, VLC", docs/CODEX.md:41). The editor is Stria's (BP-handlers-14, handlers.md:26). It is FOR cutting
and playing a timeline. Stria is ONE app (ONE-STRIA-PLAN premise; R104).

(b) BP-shape-2 (shape.md), BP-handlers-4 (handlers.md:16), R104 (RULINGS.md:135): the capability is "what Stria does with a key, a press, a move
and a release, and what the face must then perform". Its ONE `no_std` core is **`unaos/libs/media/timeline_core`** (modules `face`, `keys`,
`editor`, `view`). Its two callers: (1) the host handler `handlers/stria/src/nle_face.rs` (`Face::key` / `press` / `release` / `hover` / `clicked`
adapters over `face::word` / `route` / `press` / `drag_move` / `release`); (2) the on-UnaOS face, today the kernel Player's EDL mode
`unaos/crates/kernel/src/video/vplay.rs` (later STRIA.ELF, plan step 6). This arc moves into the core, as additions:
- `timeline_core::face::perform` (new child module, `face/perform.rs`, one `pub mod perform;` line in face.rs): `Plan` (what a caller must do
  after an answer: repaint, save the document, show the picture at a tick, sound an effect) and ONE function per answer family:
  `perform::pressed(&Pressed, &EditorState)`, `perform::moved(&Moved, &EditorState)`, `perform::released(&ReleaseArm, &EditorState, changed)`,
  `perform::clicked(&Option<Clicked>, &EditorState)`, `perform::verb(&Option<Result<(), EditError>>, &EditorState, at, changed)`; and the ONE
  tick <-> Player-ms pair `perform::out_ms(tb, t)` / `perform::ms_tick(tb, ms)`; and `perform::snap_word(&Drag, playhead)`.
- `timeline_core::editor::SHUTTLE_MAX: i64 = 8` beside `shuttle_rate`; `timeline_core::editor::gain_step_word(v)`.
- `timeline_core::view::PeakSource::generation(&self) -> Option<u64>` (a defaulted trait method, `None`), and `face::State.magnets_at` (the
  key the press's magnet list was filled under), so `face::press` refills `ed.magnets` only when the document or the peaks changed.
Both callers consume `perform`: the kernel's press / move / release / key arms shrink to "match the answer exhaustively, write the wire line,
execute the plan"; the host face reads `plan.sound` and `plan.repaint` in `press` (Began), `moved` (Drag), `clicked` (Seeked) and `released`
(Badge / Toggled / Scrubbed) where it reads `b.effect()` / `m.effect()` / a literal `true` / its own `click_burst` call today (same values,
pinned by the host suites staying at their counts). The host's save is its dirty flag over the same document change (autosave clock) and its
picture is painted at the playhead, so `plan.save` / `plan.seek` cost it nothing; the kernel's document is a file the job re-reads and its
picture is a job restarted at a tick, so it performs both.

Lines that stay in vplay.rs, each face-only (a platform arm), and why:
- `edit_verb` (the ring byte through `face::word`'s ring door): the input source is the kernel's keyboard ring.
- the band hit test and `y0` in `edit_press` (vplay.rs:2402-2405, 2438): the Player's surface geometry.
- `press_mods` (2384-2393): the kernel's HID modifier state (keymap.rs is guarded; Control has no reader, named owed).
- `NoPeaks` / the KThumbs peaks hand-in (2369-2380, 2409-2415): the kernel's peak tables; KThumbs gains `gen` (bumped where its tables change)
  and answers `generation()`.
- the wire lines (`[nle] drag ...`, `[nle] edit ...`) and the band notes (`edit_say`, `drag_refused`, `edit_unchanged`): the kernel's serial
  and band text, built from the core's answer and the plan (formatting only; 4c / ONENOTES own the text).
- `edit_save` (2355-2363): the platform's file write of the core's `edl::write` text.
- the plan executor (new, one fn): `plan.save` -> `edit_save` after the EDIT lock drops; `plan.repaint` -> `BAND_DIRTY`; `plan.seek` -> the pass
  seek door's ms (`perform::out_ms`) or, at router depth, the posted scrub step; `plan.sound` -> the effect performer (below).
- the effect performer (new, one exhaustive `match` over `face::Effect`): `Sound` -> nothing more (the seek door's restarted job reopens the
  EDL's sound at 1x and refuses it by name at Nx, `shuttle_sound`); `Scrub(_)` -> not performed: the kernel's sound is a job-time stream
  (`snd::open` / `snd::tick` inside `edl_run`), a one-frame burst has no performer (owed NLE-SCRUB-KERNEL-SOUND, QUEUE row, below);
  `SourceScrub(_)` -> never on this face (it has no source monitor). A new `Effect` variant is a build error here.
- `shuttle_key` / `shuttle_hold` / `shuttle_latch` / `shuttle_mul` / `shuttle_sound` / `shuttle_play` / `shuttle_close`: the Player's job clock
  and restart at a rate (the platform's playback engine); the RATE comes from `editor::shuttle_rate(verb, playing, rate, editor::SHUTTLE_MAX)`,
  the host's call with the core's constant.
- `scrub_pass` (new) and `edit_scrub_step`: the Player's job restarted at the posted scrub tick on the pass (`start_at`), one in flight.
- the help painter (`help_cols`, `help_over`, HELP_*), `ring_help`, `PLAYER_SEEK`: unchanged (the other seat's cached help table replaces the
  per-paint rebuild; `help_over` is left alone, as the brief says).
- the targeting block (`edit_target`, `shown_clip`, `flag_target`, `edit_pan_target`, `off_clip`, `gap_select` call, `edit_undo_word`,
  `AUDIO_WORDS`' targeting use) STAYS in this arc by the brief's NOT YET; the exact deletion is written below and is not cut.

(c) Blueprint rows kept, checked against the diff:
- BP-shape-2 (shape.md): kept and extended: the plan, the tick-to-ms pair, the shuttle top, the snap word and the gain step word move INTO
  timeline_core; both rings link it already.
- BP-handlers-4 (handlers.md:16): kept: no new core; timeline_core's `face` gains a child module.
- BP-handlers-14 (handlers.md:26): kept; its text names no shuttle top, no tick-to-ms rule, no press plan (checked by reading the row: the
  bindings clause and the model clause only). No sheet edit.
- BP-ring3-*: not touched (no ABI change; una-abi guarded and unread for writes).
- BP-gates-*: kept; `oneface` must stay 21/21 or shrink (no new key / help table, the new core fns are not key or help words).

(d) LAWS: §3 (one arc on the executor branch; no stash; commit with a body; a shared-file change named by its files), §4 R131 (this design and
its MEASURE before the first edit), §5 (verification from execution: each new host test made to fail by mutation; a pipe never scores a gate;
the artifact proves presence with `LC_ALL=C grep -a -o -F`; a truncated run is never a pass; serial logs read with awk), §8 (report outcomes;
no claim words). HEAD rule 5 (knob-off line neutrality for the one quarry/live.rs fold), rule 7 (one LEDGER row), rule 19 (gates before every
commit).

## STEP 1 (done before this design): the kernel leg at 30b243bcb

`cargo check --release --target ../../x86_64-unaos.json -Z build-std=core,compiler_builtins,alloc -Z build-std-features=compiler-builtins-mem
-Z json-target-spec --features wc,videoplayer,quarry,nvidia-kepler,nvidia-kepler-takeover` in `unaos/crates/kernel`: rc=0, no error. The merge
30b243bcb already carries `Input::Release { x: px, y: py, mods: press_mods() }` (vplay.rs:2491); no other call site in vplay.rs touches
`Surfaces`, `face::ORDER`, `face::dispatch` or `face::Event`. Control: a planted `const _ZZ_PLANT: u8 = "x";` at the tail of vplay.rs made the
same command rc=101 (`E0308 ... vplay.rs:5317`), so vplay.rs is in that check. Nothing to commit for step 1 (the whole `./arroyo check` runs at
the end on the committed tip).

## The items

### (a) the key order: route first (vplay.rs:2025 `edit_key`)
Today: `edit_verb(b)?`, then `verb == "roll-tool"` (2025) BEFORE `help_taken` (3502), so `r` under an open help toggles the roll tool and leaves
the help up. The host (nle_face.rs:547): `face::route(act, self.help)` first, then the road. After: `edit_key` = `edit_verb(b)?` then
`face::route(verb, HELP_SHOWN)?` (`None`: not taken, as the host's `return false`), then ONE exhaustive `match` on `Route`: `Dismiss` -> hide
the help (help_taken's Dismiss body, wire unchanged `[nle] edit <w> not applied (help hidden)`); `Verb("help")` -> show it (help_taken's show
body, wire unchanged); `Shuttle(w)` -> `shuttle_key(path, w, ms)` and `Stop` -> `shuttle_key(path, "stop", ms)` (then `route.effects()` through
the effect performer: `Sound`); `Entry(_)` / `Cancel` -> `None` (this face has no entry line; the ring door answers no `enter` or Escape row, the
rows are `Faces::Host`); `Verb(w)` / `Editor(w)` -> the word roads below in their existing order (roll-tool, target, seek words, fit, snap,
meters-reset, zoom, history, editor verb). `help_taken` is folded into that match (deleted as a fn). A person sees: with the help open, any key
the ring door answers, `r` and `j` / `k` / `l` included, only dismisses it. Still different (player.rs, guarded): Space, Left, Right are taken by
player.rs `key_route` before `edit_post` (player.rs:689-698), so under the help they play / seek and the help stays (owed: player.rs
`key_route` hands Space / Left / Right to `edit_post` while `vplay::edit_live`; the line to add is in the QUEUE row).

### (b) one tick <-> Player-ms conversion that cannot land a frame early
Measured cause (30000/1001): the job stamps frame `t` with `pts_ms = floor(to_ns(t) / 1e6)` (vplay.rs:1079 `out_ms`, `to_ns` rounding to
nearest); `edit_key` and `view_band` read the tick back with `tick_of(ms) = floor(ms * den / (num * 1000))` (2017): tick 1 -> 33 ms -> tick 0.
So the Click(Seeked) arm (2503), the Scrubbed arm (2499), EnvDel / OpacityDel (2512), the commit (2547), the key restart (2056), edit_zoom (2117),
edit_fit (2914), edit_scrub_step (3727) all land one frame early on the next key; edit_jump (3663, `div_ceil`) and edit_seekpt (5091, `+ 999_999`)
round UP, which makes the job skip frame `t` (its `pts_ms < seek_ms` filter, 1111) and show `t + 1` while the key reads `t`.
The core has no such conversion (searched timeline_core for `1_000_000` / `div_ceil`; demux_core's `Timebase` has `to_ns` / `from_ns` only).
After: `perform::out_ms(tb, t) = floor(tb.to_ns(t).max(0) / 1e6)` (the job's own stamp, so the job's first frame at a seek is exactly `t`) and
`perform::ms_tick(tb, ms)` = the LARGEST tick whose `out_ms` is `<= ms` (the frame shown at `ms`; its exact inverse whenever a frame is >= 1 ms,
and never earlier than the frame when frames are shorter). EVERY arm returns `perform::out_ms(tb, plan.seek)`; `tick_of` (2017) and its three
callers (`edit_key` 2031, `view_band` 2090, `present_policy` 2838 with its `+ 1`) use `perform::ms_tick`; `edl_run`'s `out_ms` closure (1079) is
`perform::out_ms`; edit_jump's `div_ceil` and edit_seekpt's `+ 999_999` go (their comments with them). Host tests: for tb in {1/25, 1/24,
1/30, 1001/30000, 1001/24000, 1001/60000, 1/60, 1/1000}: `ms_tick(out_ms(t)) == t` for t in 0..200_000; for every ms in a range, `ms_tick(ms)` is
the frame `t` with `out_ms(t) <= ms < out_ms(t + 1)`; for 1/90000 (sub-ms frames) `ms_tick(out_ms(t)) >= t`. Go-red: `ms_tick` as the old floor
fails the 1001/30000 case.

### (c) shuttle top
`editor::SHUTTLE_MAX: i64 = 8` beside `shuttle_rate` (editor.rs:5176). vplay.rs: `KSHUTTLE_MAX` (3780), `KSHUTTLE_TOP` (4562), `shuttle_top`
(4582-4599), `SHUTTLE_MARK` / `shuttle_shown` / `shuttle_since` (4565-4578, read only by `shuttle_top` and written by `shuttle_hold`) go;
`shuttle_key` calls `shuttle_rate(verb, playing, rate, timeline_core::editor::SHUTTLE_MAX)` (the host's call, nle_face.rs:560). The host's own
`SHUTTLE_MAX` (nle_face.rs:426) is the other seat's to point at the constant (not edited here). A person sees: `l` climbs 1x, 2x, 4x, 8x as on the
host (today 4x, 8x only after 12 frames shown at 4x within the lag rule). At 8x the Player's decode may not keep up: frames it cannot decode in
time are passed over and counted (`dropped=`), as at every rate today. `editor::shuttle_ceiling` / `SHUTTLE_KEEP_SHOWN` lose their only caller;
they stay in the core (the other seat's file; named for them). Still different, named: `j` (shuttle-) is refused by name (the platform's engine:
the job decodes forward only, vplay.rs:3795); Nx plays without sound (`shuttle_sound`: the snd has no stretch); and the PLAY STATE: on the host
`l` sets `playing = true` and `k` sets `playing = false` (nle_face.rs:559-568); on the kernel a paused `l` is `unchanged` (vplay.rs:3803
`play && !playing`) and `k` at 1x while playing is `unchanged` (play goes on), `k` at Nx goes to 1x and keeps playing, because player.rs
`edit_pass` (player.rs:2315 `if !playing { vid::toggle(); }`) never asks `vplay::shuttle_play` (guarded file; the one-line change
`if !playing {` -> `if !crate::video::vplay::shuttle_play(playing) {` with the `(play && !playing)` refusal at vplay.rs:3803 dropped in the
same change goes in the QUEUE row NLE-SHUTTLE-KERNEL-PASS). This arc keeps 3803's refusal (without the player.rs line a paused `l` from Nx
would restart the job at 1x, `shuttle_rate` from paused, and edit_pass would pause it again).

### (d) the scrub performed
Why `edit_scrub_step` has no caller: its comment (3699) puts the call in player.rs `edit_pass` (guarded). Measured: for an EDL the Player's
sound is the job's own (`edl_run` opens `snd` at its `seek_ms`, vplay.rs:1072; `facts.audio_ok` is false for an EDL, 1081, so player.rs's
`hw::seek` is not used), and player.rs's `shown_ms` follows `present`'s clock every pass (player.rs:1118-1122). So the job can be restarted at
a scrub tick from vplay's own pass entry without player.rs: `present` (514, the pass, called with STATE held: `start_at` takes JOB, PLAY, SHUTTLE (`shuttle_latch`),
atomics, and spawns the job, never STATE; the precedent is player.rs `seek` calling `start_at` under STATE) first calls `scrub_pass()`: when a scrub step is posted and none is in flight,
`start_at(job path, out_ms(tick))` with the Player's pause kept (`PAUSED` saved and restored around it). The step is POSTED by the plan
executor at router depth: `perform::pressed` / `perform::moved` give `seek: Some(ed.playhead)` for a ruler-scrub press (`Began.scrub`) and for
every tick-changing scrub step (`Moved::Drag { scrub: Some(_) }`); the executor stores it in `SCRUB_WANT` (AtomicI64); `edit_scrub_step` reads
`SCRUB_WANT` (not the drag) and keeps its one-in-flight rule (`SCRUB_SOUGHT`, `scrub_in_flight`). Playing vs paused, as the host: paused, the
picture shows each step's frame (the restarted job presents its first frame at its clock; the Player stays paused); playing, the playhead jumps to
the step and play continues from there (the host's `tick` nudges on from the scrubbed playhead; the kernel's job plays on from its restart,
`view_band` follows the presented frames as it does today; the host also moves on between steps). The release keeps its seek (Scrubbed:
`ed.seek(origin + delta)`, nle_face/host the same playhead) through the pass seek door. Still different, named: the scrub SOUND. Host, paused: one frame of the mix per
step (`scrub_burst`), then silence. Kernel (read from the code, not run): the EDL's `snd` is the job's and nothing gates it on the Player's pause
(player.rs:1003-1006 pauses `hw` and calls `vplay::pause`; `PAUSED` is read only at vplay.rs:686 / 3409 / 3799 / 3976; `room` keeps calling
`snd::tick` while the queue is full, 689, and `snd` feeds until the mixer ring is full, 1579-1624), so a paused EDL's sound runs on today after
every key restart (edit_pass seeks, then toggles back to pause), and after this arc each paused scrub step's restart (`snd::open` at the step's
tick, 1071-1072) sounds ON from that step instead of one frame. `Effect::Scrub` is therefore not performed as the host performs it: owed
NLE-SCRUB-KERNEL-SOUND, QUEUE row: (1) `snd::tick` / `snd::pass` write nothing while `PAUSED` (the pause silences the EDL, as the host's
`sync_audio` does); (2) a burst mode in vplay.rs's `snd` (not audio_core, not guarded) that renders `[t, t + 1)` of `schedule::audio_runs` into
the mixer once for a paused step and stops; a restart costs a keyframe decode, so a playing scrub on the kernel stalls per step where
the host does not; after the programme ENDED (player.rs `st.ended`), a scrub restarts the picture but player.rs keeps its end position until play
(its `seek` door clears `ended`; the scrub restart does not): owed to player.rs, QUEUE row with the line. Not new, named: player.rs `seek`
clamps to `dur_ms - 1` (player.rs:1026), so a plan seek to the programme's end shows the last frame and reads back end - 1 where the host's
playhead sits at the end. Escape (the host's `cancel`, which on the host also dismisses the help) is a `Faces::Host` row (keys.rs:141): no ring
byte on this face sends it (the table's owner decides Faces; keymap.rs guarded).

### (e) second copies
- `snap_word` (2726-2732): decides `none` / `playhead` / `edge` from the drag's guide. Moves to `perform::snap_word(&Drag, playhead)` (same
  rule), host test; vplay calls it.
- `AUDIO_WORDS` (3201): two readers: `edit_target` (targeting, NOT YET) and `edit_audio_note` (which words print the gain line). The core's
  dispatch already knows the four gain step words (editor.rs `track_gain_step_verb`, the clip gain step). New `editor::gain_step_word(v)` (the
  four words, with or without spaces trimmed as `verb` parses them), host test that it is true exactly for the words whose `verb` steps a clip or
  track gain by `GAIN_STEP_CDB` over every `face::VERBS` word; both vplay readers call it; `AUDIO_WORDS` goes.
- `edit_undo_word` (3023): ONE reader, the re-selection gate (2033 `if !edit_undo_word(verb)`). It is part of the targeting road the ruling
  deletes; moving it into the core would put a targeting rule in the core, which the ruling forbids. It goes with that deletion (listed below);
  not moved.

### (f) one plan for every answer, consumed by both callers
`face/perform.rs`:
```
pub struct Plan { pub repaint: bool, pub save: bool, pub seek: Option<i64>, pub sound: Option<Effect> }
pressed(Taken(r)) = {repaint: r}; pressed(Verb(_)) = {repaint: true} (the word road runs the word and its own plan);
pressed(Refused(_)) = {repaint: true}; pressed(Began(b)) = {repaint: b.repaint(ed), sound: b.effect(), seek: b.scrub.then(ed.playhead)}
moved(Header{was,now}) = {repaint: was != now}; moved(Grade(g)) = {repaint: g.is_some()}; moved(Hover(h)) = {repaint: h};
moved(Drag{changed, scrub}) = {repaint: changed, sound: m.effect(), seek: scrub.map(|_| ed.playhead)}
released(Track{result,..} | Graded{result,..} | EnvDel{result,..} | OpacityDel{result,..}) = ok: {repaint, save, seek: ed.playhead}; err: {repaint}
released(Badge | Toggled) = {repaint}; released(Scrubbed) = {repaint, seek: ed.playhead}; released(Click(c)) = clicked(c)
released(Commit(_)) with `changed` (the timeline after the ONE finish differs from before it) = {repaint, save: changed, seek: changed.then(ed.playhead)}
clicked(Some(Seeked)) = {repaint, seek: ed.playhead, sound: Some(Scrub(i64::MIN))} (Clicked::effect); clicked(Some(Target|Picked|Meter)) = {repaint};
clicked(Some(Missed) | None) = {}
verb(Some(Ok), changed, at) = {repaint, save: changed, seek: (changed || ed.playhead != at).then(ed.playhead)}; verb(Some(Err)) = {repaint}; verb(None) = {}
```
`pressed` and `moved` never save (a press and a move change no document: asserted by test over every variant). The kernel's arms:
`edit_press` / `edit_drag_move` (router depth): exhaustive `match` for the wire line, then `exec_router(plan)` (repaint -> BAND_DIRTY, seek ->
SCRUB_WANT, sound -> the effect performer; a plan with `save` at router depth is impossible by the core's test and refused with a wire line if it
ever arrives). `edit_drag_end` (the pass): `face::release`, then `release_arm(path, guard, arm)` (new fn, the fixture calls it too): an
exhaustive `match r.arm` with NO wildcard (today's `_ => return None` at 2524 goes; Track / Graded / Badge / Click(other) get their own arms)
computes the plan and the wire line; then `exec_pass(path, plan, tl, line)`: save (after the EDIT lock drops) -> `saved=` on the line, repaint,
sound, return `plan.seek.map(out_ms)`. `edit_key`'s editor arm: `perform::verb` replaces the `lays(verb) ? playhead : at` restart (2056) and
the "Some(Ok) unchanged -> None" arm (2045): a word that only moved the playhead now seeks there (the host's playhead moves; today the kernel
dropped it: e.g. `next` / `prev` would, were they delivered), a word that changed only the selection repaints the band (today a paused band kept
the old selection until the next paint). The line `[nle] edit <w> at=<t> unchanged` stays for a word that changed nothing; a word that only
moved prints `[nle] edit <w> at=<t> to=<t>`.
Mutations to show (each red, then restored): (1) `released`'s EnvDel arm with `save: false` -> host test `perform_release_every_arm` red;
(2) its `seek: None` -> the same test red; (3) a `ReleaseArm` arm deleted from vplay.rs's `release_arm` match -> the kernel `cargo check` E0004;
and (3b) a variant added to `ReleaseArm` without a plan arm -> timeline_core build E0004 (shown on the core's match).

### (g) cost
`view::magnets_of` measured on the host (scratch crate `magbench`, release, `Instant` over 20 calls, timeline_core at 30b243bcb): 1 audio track x
10 min at 30000/1001 (60 clips, 1200 onsets): 359 us; 2 x 30 min: 1,671 us; 4 x 60 min: 6,676 us; 8 x 120 min: 27,911 us per press. The kernel
pays it at router depth under the EDIT and THUMBS try-locks on every press. Cache: `face::press` (face.rs:555 and :1041) refills `ed.magnets`
only when `(ed.commits(), peaks.generation())` differs from `st.magnets_at` (and the press snaps); a no-snap press clears both. `commits()` counts
every timeline change (commit, undo, redo; editor.rs:57 field doc). `PeakSource::generation` defaults to `None` = never cached (the host face's
WavePeaks and every test source keep today's per-press fill, no behaviour moves); KThumbs answers `Some(gen)`, `gen` bumped at each of its five
table writes (vplay.rs:4118 extend / finish, 4175 / 4179 / 4186 insert, 4649 evict) and a fresh `KThumbs` per EDL; `NoPeaks` answers `None`.
Host tests: a cached second press does not call the source (a counting PeakSource), a commit or a generation change refills, a `None` source
fills every press. `help_over`'s per-paint rebuild: left alone (the other seat's cached table).

## `tests nle` and the QEMU witness
`tests nle` is registered by player.rs:977 `crate::tests::register("nle", super::nle_fx::fixture)`; under `tests-at-boot` `register` runs the
fixture at registration, before the root pass. The existing root signal is `tests::register_root` (ROOTHOLD SR9860, tests.rs:8726): the
fixture is held until `root_release`. The fix is ONE word on player.rs:977 (`register` -> `register_root`), and player.rs is guarded: NOT done
here; written in the QUEUE row with that line.
So the changed roads get their QEMU witness from a fixture of their own in vplay.rs: `tests nleplan`, registered by `vplay::register()` through
`tests::register_root` (held to the root pass's verdict), called on the desktop pass from quarry/live.rs:3121 (folded onto that line, cfg-gated
`all(target_arch = "x86_64", feature = "wc", feature = "videoplayer")`, line-neutral). It seeds EDIT with a 30000/1001 timeline at
`/home/NLEPLAN.EDL` (else `/NLEPLAN.EDL`), sets BAND's layout as `view_band` would, and drives the real kernel roads: (1) help shown, `r` through
`edit_key` -> help hidden, roll tool unchanged; (2) a still press / release at tick 1 through `edit_press` / `edit_drag_end` -> the returned ms
reads back tick 1 through `perform::ms_tick`, then a key through `edit_key` at that ms acts at tick 1; (3) `l` four times through `edit_key` ->
`rate=8x`; (4) a ruler press and a move through `edit_press` / `edit_drag_move` -> `edit_scrub_step` gives the step's ms (`[nle] drag scrub step
at= ms=`), no job started; (5) an envelope point removed by the core (`set_selected_gain_env`) handed to `release_arm` as `EnvDel` -> saved bytes
and the seek ms. Verdict `:: NLEPLAN: route=.. seek=.. shuttle=.. scrub=.. point=.. -> PASS|FAIL ::`. EDIT is cleared at the end (`edit_close`).

## Targeting (NOT YET: written, not cut)
Lines that go when the other seat's table arrives (vplay.rs at 30b243bcb): 2033's `if !edit_undo_word(verb) {` through 2041 (the reselect
block: `edit_pan_target` / `flag_target` / `edit_target` / `off_clip`, `st.select`, `st.gap_select`); `shown_clip` (2827-2829) stays (the present's
policy reads it, 2838: not targeting); `edit_target` (3206-3213), `flag_target` (3181-3191), `edit_pan_target` (5210-5216), `off_clip` (5301-5303),
`edit_undo_word` (3023-3025) go; `AUDIO_WORDS` is gone by (e). After it a key is `face::route` then `EditorState::verb` on the selection, as on the
host. `editor::EditorState::gap_select(verb, at)` (editor.rs:5622) is then uncalled in the tree (a targeting helper in the core today; for the
core's owner).
Per word (scratch harness `tgt`, timeline_core at 30b243bcb: 25 fps, V1 A 10..30 @0, B 10..30 @20, A 40..60 @40 with a 4-tick dissolve at 20,
V2 B 50..60 @10, A1 A 10..30 @0, B 10..30 @20, playhead 14 where V2 shows; "today" = vplay's re-selection then the verb; "after" = nothing
selected; "clicked" = the V1 clip under the playhead selected first): 66 words reach the verb; 39 that change the timeline today are refused
with nothing selected (NoClip / NoTrack). Full table in the evidence; the lost words: `clip-off` (Ctrl+e), `delete` (BackSpace), `track-gain+`
`"`, `track-gain-` `:`, `pan-` `$`, `pan+` `%`, `pan-key` `^`, `slip-` `,`, `slip+` `.`, `bright-` .. `sat+` `1`..`6`, `opacity-` `8`, `nudge-` `b`,
`nudge+` `B`, `track-lock` `F`, `dup` `J`, `label` `N`, `mute` `Q`, `solo` `S`, `track-` `R`, `gain-` `v`, `gain+` `V`, `[` `]` `{` `}`, `reverse` `a`,
`overwrite` `d`, `insert` `w`, `size` `f`, `gap` `g`, `mark-in` `i`, `mark-out` `o`, `pip key` `p`, `split` `s`. With a clip clicked first they act
on THAT clip (which can differ from today's: e.g. `[` / `{` / `}` / `delete` / `nudge-` refused on the V1 clip where today they edited the V2
clip shown).

## Files and the shape of each change
- unaos/libs/media/timeline_core/src/face/perform.rs (new): Plan, pressed / moved / released / clicked / verb, out_ms / ms_tick, snap_word, tests.
- unaos/libs/media/timeline_core/src/face.rs: `pub mod perform;` (one line); `State.magnets_at`; the two magnets fills through one helper.
- unaos/libs/media/timeline_core/src/editor.rs: `SHUTTLE_MAX`, `gain_step_word` + test (tail block).
- unaos/libs/media/timeline_core/src/view.rs: `PeakSource::generation` default method (one fn in the trait).
- handlers/stria/src/nle_face.rs: press Began / moved Drag / clicked Seeked / released Badge-Toggled-Scrubbed read the plan (four arms).
- unaos/crates/kernel/src/video/vplay.rs: (a) .. (g), the executor, the effect performer, scrub_pass, release_arm, KThumbs gen, `tests nleplan`.
- unaos/crates/kernel/src/video/quarry/live.rs:3121: `vplay::register()` folded on, cfg-gated.
- docs/dev/QUEUE.md: rows for the owed player.rs lines and the scrub sound; docs/dev/LEDGER.md: SR10259; evidence under
  docs/dev/evidence/wave36-local/striaunitedk/.

MEASURE: PASS (second round, measurer a213a2a03d19a4a49) — no behaviour a person sees differs between the two callers that the design misses or misstates; the eleven remaining differences are each named with a platform or guarded-file reason. First round: MEASURE: FAIL — the shuttle play state (`k` / paused `l`, player.rs:2315) was not named; also the paused scrub sound was misstated as silent.
