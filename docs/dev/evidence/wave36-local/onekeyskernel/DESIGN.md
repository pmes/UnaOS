# ONEKEYSKERNEL (LEDGER SR10254) — the kernel reads Stria's ONE key table (design, measured at 83c08902e)

Branch exec-onekeys-kernel. Base: 99a98dab6 + merge 059fe8f5e (striakeyrulings, SR1301 + SR1305) + merge 83c08902e
(striafacecore, SR1302 + SR1304, resolve: face::route's editor arm carries R134's `prev 10` / `next 10`).

## ALIGN

(a) CODEX handler: **Stria** (A/V; "Premiere, VLC"; docs/CODEX.md:41). The editor is Stria's (BP-handlers-14). It is FOR
cutting and playing a timeline; Stria is ONE UnaOS app, and its key behaviour has one home.

(b) BP-shape-2 / BP-handlers-4 / R104: the capability is "a key press on the editor -> the word it fires, and the help
that lists the keys". Its ONE no_std core is **`unaos/libs/media/timeline_core`** (module `keys`, ROWS; module `face`, the
key road). Callers: (1) the host handler `handlers/stria/src/nle_face.rs` (`KEYS` = `timeline_core::face::KEYS` =
`keys::HOST_KEYS`; `Face::key` over `face::word` / `face::route`; help through `face::help_rows`); (2) the on-UnaOS face,
today the kernel Player's EDL mode `unaos/crates/kernel/src/video/vplay.rs` (later STRIA.ELF, plan step 6): after this
arc it runs the SAME key road the host runs: `face::word` (its existing `KeyIn::Ring` arm, the ONE ring door) for a byte,
`face::route` for the help toggle / dismiss, and `face::ring_help_rows` (over the existing `keys::help_rows`) for its help
rows. No key table, key->word map, phrase or help row is declared in the kernel. NOT in scope and still decided in the
kernel by its own word literals (named, not hidden): `edit_key`'s roads on "roll-tool", shuttle / "stop", "target",
"snap", "meters-reset", zoom / fit, `edit_undo_word`, AUDIO_WORDS, the `edit_*_note` family, and the help painter's
numbers (HELP_PAD .. HELP_PITCH, the host's copied): FACECORE 4b-4e and ONENOTES (plan steps 3-4).

Lines that remain in the kernel, each face-only (a platform arm), and why:
- `edit_verb(b)` (kept by name: player.rs `edit_post` / `edit_pass` call it and player.rs is not edited): ONE line,
  `timeline_core::face::word(&Input::Key(KeyIn::Ring(b)), &Keymap::default(), timeline_core::face::KEYS)`. The input source (a `pal::Event::Key` byte) is the platform's.
- `ring_help()`: the bytes that reach the editor on THIS face: the kernel's ONE keyboard fold
  (`drivers::xhci::hid_key_ascii`, asked over every usage x {none, Shift, Ctrl, Ctrl+Shift}; nothing copied) minus
  `PLAYER_SEEK` (below); handed to the core as `arrives`. Limit, stated in the code: the US fold; on another layout the
  layout seam (`hid_layout_events`) may not send a printable byte (a dead key: `~` `^` backquote) the help then lists. It decides no
  word and no phrase. Why kernel-side: which bytes a UnaOS keyboard path sends is a fact of that path (Home / End send
  none yet, NLE-JUMP-ENDS-KERNEL-BYTES), not of the table.
- `PLAYER_SEEK: [u8; 2] = [una_abi::KEY_LEFT, una_abi::KEY_RIGHT]`: the two bytes player.rs `key_route` takes BEFORE
  `edit_post` for its own 5 s seek (player.rs:693-697). Not a key table: it names no word; it only keeps the help from
  promising the table's `prev` / `next` on a key the Player's door eats. player.rs may not be edited here, so R134's arrows
  cannot reach the editor on UnaOS in this arc (stated, owed, below). Its comment names the coupling: when player.rs hands
  Left / Right to `edit_post` (owed R134 ARROWS), this const goes in the same change. Space is also taken by that door, as
  `Act::Toggle`; the kernel judges that equal to the table's `play` (one stated equivalence) and keeps Space listed.
- `help_taken(verb)`: performs `timeline_core::face::route(verb, HELP_SHOWN)`'s two help answers: `Route::Verb("help")`
  flips HELP_SHOWN, marks BAND_DIRTY, prints the wire; `Route::Dismiss` hides it and drops the key (the host's SR744 rule,
  now decided in the core, not by a kernel `if`). Effect performer only (the flag, the band repaint, the serial line).
  Wire change: `?` while the help shows is a Dismiss in the core's order, so it prints `[nle] edit help not applied (help
  hidden)` where it printed `[nle] edit help shown=0` (nothing in the tree asserts the old line).
- The help painter (`help_cols`, `help_over`, `help_w`, HELP_PAD / HELP_KEY_GAP / HELP_COL_GAP / HELP_PITCH) stays: it is
  the kernel's pixels through its text seam; FACECORE 4c (help overlay) moves the layout, not this arc.
- A const block ties `keys::NAMED`'s ring bytes for Left / Right / Up / Down / Escape / Page_Up / Page_Down to una_abi's
  `KEY_*` (timeline_core does not link una_abi; the kernel does): a compile-time check, replacing the old CUT_JUMP_KEYS tie.

Every other road in `edit_key` (roll tool, shuttle, target, zoom, fit, snap, meters, history line, the notes) is untouched:
those are FACECORE 4b-4e and ONENOTES (plan steps 3-4), not this arc.

(c) Blueprint rows kept, checked against the diff:
- BP-shape-2 (shape.md:14): kept — the key table is in timeline_core, linked by the kernel (already) and the host.
- BP-handlers-4 (handlers.md:16): kept — no new core; timeline_core is the shared core both faces link.
- BP-handlers-14 (handlers.md:26): CHANGED in place — its clause "(bindings per face: the host's `KEYS`, the kernel's
  `EDIT_KEYS` bytes s / x / ... )" becomes "(bindings: ONE table, `timeline_core::keys` ROWS: the host face reads its
  spellings, the kernel Player its ring bytes through `face::word` (the ring door), its help through `face::ring_help_rows`)".
- BP-gates-* (gates.md): kept; no gate row added; oneface.baseline shrinks (below), which the sheet does not count.
- BP-input-15 / -19 (input.md): kept — keymap.rs, xhci/mod.rs and the layout seam are read, not edited.

(d) LAWS: §3 (one arc; commit on the executor branch; blueprint front gate; folds by row id; braces after a .rs union),
§5 (verification from execution: go-red by mutation; a pipe launders the verdict; the artifact proves presence: the video
path proven reachable with `LC_ALL=C grep -a -o -F`; a truncated run is never a pass), §8 (measure twice: this design and
its MEASURE before the first edit; report outcomes; no claim words), §4 rule R131.

## What is deleted from vplay.rs (measured at 83c08902e)

| item | lines (approx) | why |
|---|---|---|
| `EDIT_KEYS` (75 rows) + its doc | 1988-2042 (55) | the ONE table holds every row (81 of the 82 bytes with a word keep it; h, H, 1..6 move per R134) |
| `help_verb`, `HELP_KEY`, `help_key` | 3471-3510 parts | `?` is a ROWS row; the toggle / dismiss decision is `face::route` |
| `help_rows` (kernel) | 3512-3535 (24) | `face::ring_help_rows` |
| `TRANSPORT_KEYS`, `help_transport` + block comment | 4938-4969 (32) | the Player's door words are not editor rows; see PLAYER_SEEK |
| `HIST_ARMED`, `JUMP_WORDS`, `jump_key` (kernel) | 2965-2978 | R134: no "H then a digit" count undo |
| `ctrl_letter`, `help_key_readable`, the const label block | 5355-5392 (38) | labels come from `keys::ring_label` |
| the CUT_JUMP_KEYS const tie | 4465 | replaced by the NAMED / una_abi tie |
| `edit_verb`'s fallbacks (`jump_key`, `help_verb`, `editor::jump_key`) | 2066 | ROWS holds `;` `'` Up Down Home End `?` |

`edit_history` keeps its line on the wire and stops arming; `edit_key` / `edit_close` lose their HIST_ARMED stores.
Comments that cite `[`EDIT_KEYS`]` are rewritten to cite `timeline_core::keys` ROWS (24 links + 14 mentions).

## What changes in the core (timeline_core, additions plus ONE door made consistent)

ROWS, HELP, NAMED, ring_byte / ring_key / ring_row are unchanged.
- face.rs `word`'s `KeyIn::Ring` arm: today `keys::ring_row(b).map(|r| r.verb)`, which fires the host-only rows too (20
  bytes that do arrive on UnaOS: Escape `cancel`, Ctrl+s `save`, Ctrl+z `undo`, I / O / X, `<` `>`, `t`, Ctrl+c / x / v,
  Ctrl+l, `A`, Ctrl+g, Ctrl+k, Ctrl+d, Ctrl+f, Ctrl+t, `E`), contradicting the table's own `Faces::Host` ("the host face
  alone"). It becomes the ONE ring door: a private `ring_word_row(b)` = `ring_row(b)` unless the row is `Faces::Host`; `word`
  and `ring_help_rows` both read it. No caller of the Ring arm exists before this arc (the kernel is its first), so no
  behaviour moves for anyone but the kernel. The test facecore_ring_word_every_row's two assertions (word == ring_row's verb, and word is_some
  for every row with a ring byte) is changed to the door's rule (Host rows: None; the rest: their verb), and the keys.rs
  module doc "`Faces` ... DATA ONLY in this arc: no caller branches on them" gains "until ONEKEYSKERNEL (SR10254): the ring
  door reads `Faces::Host`". Both edits are listed for the table's owner in the hand-back (their test, their doc).
- face.rs, new: `pub fn ring_label(r: &KeyRow) -> Option<String>` (Space, the character, `Ctrl+<letter>`, NAMED's GTK name:
  the host help's spellings; None when the ring cannot deliver the row), `pub const RING_NO_KEY: &str`, and
  `pub fn ring_help_rows(arrives: &dyn Fn(u8) -> bool) -> Vec<(String, &'static str)>`: `(ring_label, verb)` of every ROWS
  row the ring door answers for its byte and whose byte `arrives`, in ROWS order, fed to the EXISTING `keys::help_rows` (no
  second builder); then `(<n>, RING_NO_KEY)` for the n words of ROWS with no such row.
- Tests (face.rs, a named tail module): the door = ring_row minus Host rows over 0..=255; every help row from ROWS through
  help_rows; the count row = the measured unanswered words; with `arrives` all-true the R134 rows (h, 1..6, b / B, Left /
  Right) are in it and `H` in none; refusing a byte drops its row and raises the count; `word` on the kernel's witness
  bytes s ] u f gives split ] undo size.

## Data, locks

No new state. HELP_SHOWN / BAND_DIRTY (AtomicBool, existing) as before; HIST_ARMED goes. `ring_help()` allocates a
[bool; 256] on the stack per call (416 fold calls); called by `help_taken` (once per toggle) and `help_over` (per band
paint while shown), as the kernel `help_rows` was.

## Keys that change for a person using Stria on UnaOS (the EDL editor in the Player; measured on the host by running
both maps over every byte 0..=255; the measurer re-derived it: 82 bytes had a word before, 81 keep it)

| key | before | after |
|---|---|---|
| h | nothing | history (the undo list line) |
| H | history, and arms the next digit as "undo N" | nothing (R134) |
| 1 .. 6 | nothing (undo 1..6 only right after H) | bright- / bright+ / contrast- / contrast+ / sat- / sat+ (R134) |
| 7 | nothing (undo 7 only right after H) | nothing |
| 8 / 9 | opacity- / opacity+ (undo 8 / 9 right after H) | opacity- / opacity+ always |
| Left / Right | the Player's 5 s seek | the Player's 5 s seek (UNCHANGED: player.rs takes them first; R134's one-frame step on UnaOS is owed to a player.rs change) |
| Home / End | no byte sent | no byte sent (unchanged; NLE-JUMP-ENDS-KERNEL-BYTES) |

Help (`?`) before: 3 transport rows (Space play, Left / Right seek) + the EDIT_KEYS rows. After: the table's answered,
deliverable rows (Space play, h, 1..6 added; H, Left / Right gone; Delete / BackSpace spelled as the host spells them),
then one line counting the actions with no key here.

## Gate

oneface.baseline loses the 8 vplay rows (EDIT_KEYS, HELP_KEY, JUMP_WORDS, TRANSPORT_KEYS, help_key, help_rows,
help_transport, help_verb): 29 -> 21, `./arroyo gates` row oneface green. The registry keeps the words (they forbid a return).

## Owed (named, not built)
- R134 ARROWS ON UNAOS: player.rs `key_route` must hand Left / Right to `edit_post` when `vplay::edit_live(&shown())`,
  and the step words (`prev` / `next`, `prev 10` / `next 10`) need the seek door like `seek_word` (they move the playhead,
  commit nothing). player.rs is outside this arc.
- Shift / Alt chords: `pal::Event::Key` carries no modifier; hid_key_ascii suppresses Alt / GUI and folds Ctrl+letter only
  (plan A1). keymap.rs needs no change for this arc; the rows on those chords simply have no key here, and the help says so.
- For the table's owner: editor.rs `JUMP_KEYS`, `CUT_JUMP_KEYS`, `END_JUMP_KEYS` and `jump_key` are a second byte->word
  table in the core (kept in agreement with ROWS by onekeys_jump_tables_agree); after this arc no kernel caller reads them.
- For the table's owner (timeline_core keys.rs), defects, not worked around: NAMED gives Home / End ring bytes 0x91 / 0x92
  and Return 0x0D that the fold never sends (Return sends 0x0A, which `ring_key` names Ctrl+j; Ctrl+h / i / j / m are all
  suppressed but CTRL_SHARED lists h / i / m); the fold DOES send Ctrl+digit 0x80..=0x89, Ctrl+= 0x8C, Ctrl+- 0x8D,
  Ctrl+Return 0x8E, which ring_byte maps to none.

## Files and the shape of each change
- unaos/libs/media/timeline_core/src/face.rs: the Ring arm through `ring_word_row`; ring_label, RING_NO_KEY,
  ring_help_rows; the facecore test's one assertion; a named test module.
- unaos/libs/media/timeline_core/src/keys.rs: one doc sentence (the Faces line).
- unaos/crates/kernel/src/video/vplay.rs: the deletions above; edit_verb one line; help_taken; ring_help; PLAYER_SEEK; the
  NAMED tie; edit_history without the arm; comments re-pointed.
- unaos/scripts/oneface.baseline: 8 rows out.
- docs/dev/blueprint/handlers.md: BP-handlers-14's bindings clause in place.
- docs/dev/LEDGER.md: SR10254 (owner rmbp, 7 cells).
- docs/dev/evidence/wave36-local/onekeyskernel/NOTES.md: the evidence.

MEASURE: PASS (second round, measurer aa7c654ee25da6653) — the kernel goes through the shared key road: face::word's KeyIn::Ring arm is the one ring door, face::route answers the help, ring_help_rows feeds the existing keys::help_rows; the kernel declares no key table, key->word map or help row of its own; the word roads it keeps are named and out of scope.
First round: MEASURE: FAIL — a second ring door (keys::ring_answer) beside face::word's Ring arm; fixed by making the Ring arm the one door.

---------------------------------------------------------------------------------------------------------------------

# PART B (re-cut 2026-12-02): base moved to origin/exec-rmbp-striafacedrag d1e73a210; the press and drag roads

The coordinator moved the base: ONE tip, d1e73a210 (SR1301, SR1302, SR1304, SR1306 STRIAFACEPRESS, SR1305 composed in
f29e69c2a, SR1308 STRIAFACEDRAG). Branch `exec-onekeys-kernel2` from it, worktree exec/onekeyskernel2; Part A (keys and
help) is carried over unchanged (the face.rs Ring arm conflict resolved: ring_word_row + the new pointer inputs answer None).
Part B makes the kernel's press / move / release run timeline_core::face's roads (4b-i, 4b-ii) and deletes the kernel's copies.

## ALIGN (B)
(a) Stria (CODEX:41). (b) The ONE core is timeline_core::face (`press`, `click`, `drag_move`, `release`, `scroll`, `State`,
`At`); callers: the host face nle_face.rs (Face::press / release / hover / scroll are adapters since SR1306 / SR1308) and the
kernel Player's EDL band (vplay.rs edit_press / edit_drag_move / edit_drag_end, this arc). Lines that stay in the kernel,
each face-only: the band hit test (is the press inside the painted band, its top row y0: the kernel's surface geometry);
the modifier assembly `Mods::Known(SHIFT if keymap::shift_held | ALT if keymap::option_held)` (the kernel's HID report
state; keymap.rs has no Control reader and the kernel passed no slip before, so Ctrl / Cmd slip stays absent, named); the
peaks handed in `At` (the band's thumbs cache KThumbs when it holds the live EDL, else a zero-size `NoPeaks` whose
gain_q16 is audio_core's ONE curve); the performers of each answer: BAND_DIRTY only when the answer says changed, the
wire lines, `edit_save`, the seek door's ms, `edit_snap`'s flip; the Commit arm's text (drag line, finish_note, refusal,
snapped word: 4c's) around ONE `Drag::finish`. (c) BP-shape-2, BP-handlers-4, BP-handlers-14 kept (no sheet clause
names the kernel's press copy; checked). (d) LAWS §3, §5, §8, R131.

## State moves into ONE face::State per open EDL
`Edit` gains `face: timeline_core::face::State` and `y0: usize` (the band's top row at the press). Deleted: the `DRAG`
static (the live drag is `face.drag`), the `ROLL_TOOL` static (`face.roll_tool`), `Edit::snap_off` (`face.snap_off`).
Readers re-pointed: view_band (paint_drag, Drag::shown, paint_snap_badge read `e.face`), edit_roll_tool (flips
`e.face.roll_tool`, drops `e.face.drag`), edit_snap (flips `e.face.snap_off`), edit_drag_take, edit_scrubbing /
edit_scrub_step (read `e.face.drag` under EDIT.try_lock; still uncalled: their pass call is player.rs's, owed),
edit_close (the state goes with `EDIT`).

## The roads
- edit_press(path, x, y): band hit (kernel) -> EDIT.try_lock -> `face::press(&Input::Press { x, y - y0, mods }, &mut
  e.face, &mut e.st, &At { layout, peaks, split: true, meter: None })` (split true: the Player paints no source band;
  meter None: the kernel's meters take no press, as before). Answers performed: `Verb("snap")` -> edit_snap; `Taken(r)` /
  `Refused(e)` / `Began(b)` -> BAND_DIRTY when the answer repaints (`r`, Refused, `b.repaint`), the press line when a drag
  began (`[nle] drag press <kind> ...`), the transition line when `e.st.transition` is set by the press (`selected`) and the refusal line on `Refused(e)`;
  SCRUB_SOUGHT reset at every taken press (kept); return taken =
  a drag began, or the answer was Taken / Refused / Verb, or Began with a repaint; a Began with nothing (off everything)
  returns false (play / pause, as before). `Began::effect` (the ruler scrub's sound) is NOT performed: the kernel has no
  one-frame sound performer (owed NLE-SCRUB-KERNEL-SOUND, as before).
- edit_drag_move(x, y): `face::drag_move(&Input::Move { x: x as f64, y: y as f64 - y0 as f64 }, ...)` (f64: the pointer may
  go above the band during a drag) with the band layout (BAND); BAND_DIRTY only on
  Header(was != now), Grade(Some), Hover(true), Drag { changed: true } (the seat's ruling: repaint on a change, not on
  every motion). Router depth: try-locks only, no I/O (unchanged). The scrub step's seek happens in the editor state (the
  core's); the job's seek is edit_scrub_step's (uncalled, player.rs owed); its sound is not performed (owed, above).
- edit_drag_end(path): `face::release(&Input::Release { x, y })` at `e.face.pointer` (player.rs edit_release_at calls the
  motion with the release point first, so the pointer is the release point) under EDIT.lock on the pass, with the layout from BAND.lock() (blocking is safe on the pass: no path holds BAND while
  waiting on EDIT); no band layout -> the drag is dropped (`e.face.drag = None`), None, so no drag outlives its capture. Arms performed:
  Commit(d): the kernel's existing commit body (word, from / to, snapped, finish_note read before, ONE `d.finish(st)`,
  unchanged / refused / saved lines, Marquee: its selection line and no save) -> save + seek door ms (a commit's
  playhead); Scrubbed -> the scrub line + seek door ms(playhead); Click(Some(Seeked)) -> `[nle] drag click at=<tick>`
  + seek door ms(playhead) (THE ONE BEHAVIOUR: a still release is a click); Click(other) -> BAND_DIRTY, None; Toggled ->
  the toggle line, None; EnvDel / OpacityDel -> on Ok the save AND the seek door ms(playhead) (a document change: the job
  picks up the edited timeline only when it restarts, as every other saving road), the removal line; Err the refusal line,
  None; Track / Graded / Badge
  -> BAND_DIRTY, None (the kernel holds no header column and arms no slider; Badge after the snap press).
- The wheel: player.rs routes no wheel to vplay; `face::scroll` is not called from the kernel (owed: a player.rs
  wheel arm). Stated, not built.

## Deleted from vplay.rs (Part B)
edit_begin, edit_begin_opacity (and their two tail-block comments' "press order" text), still_toggle's logic (its wire line
stays in the Toggled arm), the DRAG / ROLL_TOOL statics, Edit::snap_off, the kernel's own press order in edit_press, the
`update` + per-motion BAND_DIRTY in edit_drag_move, the Scrub / Marquee / still special cases in edit_drag_end.

## What a person on UnaOS notices (Part B; each pinned by the host test the core fn names)
| action | before (kernel) | after (core) |
| a press on an audio crossfade bracket's edge | a clip move / nothing | drags the crossfade (striaxfadethree_face_drags_the_xfade_bracket) |
| a snapping drag near an audio onset | snaps to clip edges and the playhead only | also snaps to audio onsets (striasnapmagnetaudio_face_press_fills_and_drag_snaps) |
| a ruler press | the playhead moved at the release | the band's playhead moves at the press, to the snapped tick (striarulerpresssnap_press_seeks_snapped); the picture follows at the release (the pass seek door) |
| a ruler drag | the picture moved at the release | the band playhead follows per tick; picture per tick owed to player.rs (edit_scrub_step uncalled), no scrub sound (owed) |
| a press released without moving | `drag <kind> ... unchanged` | a click: the playhead seeks there, the clip is selected (nle2b_esc_cancels_and_click_stays_click) |
| the band repaint during a drag | every motion | only when the drag changed |
| Shift-click on a point of the selected clip's gain envelope or opacity curve | `drag move ... unchanged` | removes the point (one undo step, saved, the job restarts there) (face/drag.rs release EnvDel / OpacityDel) |
| a still release on an empty track spot | `drag marquee ... selected=0` | a click: the playhead seeks there and the selection clears |
| `r` (roll tool) pressed mid-drag, then the release | nothing | the release is a click (seek, select) |
| Shift-click on a clip outside the set | `unchanged` | the toggle line (the core's additive still release) |

## Data, locks
Cost named: `press` now runs `view::magnets_of` (allocates, walks every audio clip's ticks) and `Began` clones the set
at router depth. EDIT (Mutex<Option<Edit>>) is the one lock for the editor state AND the face state (before: a separate DRAG lock). Router
depth (press, move) uses EDIT.try_lock as before (a held lock skips one motion / refuses one press, as the DRAG try did);
the pass uses EDIT.lock. THUMBS.try_lock under EDIT (view_band's order) for the press's peaks.

MEASURE (Part B): PASS (second round, measurer a91363edda1615389) — the press, move and release order and region decisions come only from timeline_core::face; every ReleaseArm and Pressed answer is performed against the core contract; EnvDel / OpacityDel save and return the seek-door ms. First round FAIL: EnvDel / OpacityDel saved with no seek and missing from the table. Nit taken: e.y0 written at every taken press.
