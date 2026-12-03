# STRIAKEYSDEFAULT (LEDGER SR1312) — the ONE default key table of Stria, true of the keys that reach the editor on UnaOS

Worktree /home/user/exec/striakeysdefault, branch exec-rmbp-striakeysdefault, cut 30b243bcb (0 dirty at the first command).
Code read at 30b243bcb; every line number below is at that cut.

## ALIGN

(a) CODEX handler: **Stria** (A/V, "Premiere, VLC", docs/CODEX.md:41). The editor is Stria's (BP-handlers-14). Stria is ONE
app; its keys have one home and one DEFAULT table (the ruling recorded below as R135: a default table, user key preferences a
later layer over it).

(b) BP-shape-2 (shape.md:14) / BP-handlers-4 (handlers.md:16) / R104: the capability is "a key -> its word, and the help that
lists the keys". Its ONE no_std core is **`unaos/libs/media/timeline_core`** (`keys`: ROWS, the ring-key-name map, HELP;
`face`: the key road `word` / `route`, the help rows). Callers: (1) the host handler `handlers/stria/src/nle_face.rs`
(`Face::key` over `face::word` / `face::route`; its help paint); (2) the on-UnaOS face, the kernel Player's EDL mode
`unaos/crates/kernel/src/video/vplay.rs` (`edit_verb` = `face::word` on a ring byte, vplay.rs:2012; `ring_help` ->
`face::ring_help_rows`, vplay.rs:3531-3541). Every change of this arc lands IN the core except two host-face lines, each a
platform arm: (i) nle_face.rs holds the host's cached `face::HelpTable` beside its `face::State` and rebuilds it where its own
key table is replaced (the keys file and the session carry are host features: a file read, a document reopen); (ii) host
tests that pinned the old absence of keys. NO kernel file changes: the kernel's behaviour moves with the data it already reads
(the table below says what a person on UnaOS sees change); its adoption of the cached help table is the bench's.

(c) Blueprint rows, each checked against the diff:
- BP-shape-2 (shape.md:14): KEPT. No capability is added in a face; HelpTable, the reasons and the fold-true ring map are core.
- BP-handlers-4 (handlers.md:16): KEPT. timeline_core stays the one Stria core both faces link; no new crate, no new dep.
- BP-handlers-14 (handlers.md:26): KEPT. Its clause names `keys.rs` (`ROWS`, `HOST_KEYS`, `parse_host`, `ring_byte`,
  `ring_row`) and "the kernel Player its ring bytes through face::word's ring door and its help through
  face::ring_help_rows": every name stays (ring_help_rows becomes a read of HelpTable, signature unchanged). No sheet edit.
- BP-gates-1 / -7 / -10 (gates.md): KEPT: `./arroyo gates` before the commit, one ledger row, evidence in the tree.

(d) LAWS: §3 (one arc; commit on the executor branch; the blueprint front gate), §5 (verification by execution: every new
test table gets a go-red by mutation; a pipe launders the verdict; scope a count to its sha), §8 (R131: this design before
any edit; report outcomes), §4 (Opus executor).

## Measured at the cut (scratch program `measure/`, outside the tree, linking timeline_core by path; logs before/)

Host suites before any edit (CARGO_TARGET_DIR tgt-striafacepress, 2 jobs): timeline_core rc 0 (1676 passed: 788 unit +
9/69/51/612/45/31/71); stria --no-fail-fast rc 101 (lib 308, audio 7, media 54, nle 1393 passed / 1 failed =
`striaentryusage_bare_word_refused_with_usage`, nle_export 41, onekeys 1); stria-view rc 0 (391); nle rc 0 (3 + 57).

Counts at the cut: host help rows 236; ring help rows 84 (83 keyed rows + `164 more actions have no key here ...`, with the
kernel's predicate: the fold minus Left / Right); unreached pin measures 143 (247 distinct words); Faces::Host rows whose
ring byte the fold sends: 20 (the bench's 20, re-derived, list below).

### The kernel's keyboard fold (READ-ONLY, unaos/crates/kernel/src/drivers/xhci/mod.rs)

`hid_key_ascii(keycode, modifiers, caps)` (:222-245) over `HID_SCANCODE_TO_ASCII` (:57-165, 104 usages); callers: the xHCI
and EHCI decoders (drivers/hidboot.rs:382, the release fold :281-283), vplay.rs `ring_help` (:3539). Rules: GUI or Alt
held -> 0 (no event, :227-229). Ctrl + letter -> letter - 0x60 (C0 0x01..0x1A) EXCEPT the four folds landing on 0x08 / 0x09 /
0x0A / 0x0D (Ctrl+h / i / j / m) -> 0 (:236-241); Ctrl + Shift + letter is the same byte (Shift ignored under Ctrl). Ctrl +
non-letter -> 0 except main-row digit -> 0x80 | d (Ctrl+0 0x80 .. Ctrl+9 0x89), Tab 0x8A, Shift+Tab 0x8B, `=` (Shift or not)
0x8C, `-` 0x8D, Return (0x28 only, not keypad Enter) 0x8E (:232-234). Otherwise the table's (unshifted, shifted) by Shift
(xor Caps for letters, :242-244). Per key:

| key | byte | table line |
|---|---|---|
| a..z / A..Z, digits, every printable ASCII 0x20..0x7E (US) | the character | :62-119, :161 (`#` also via 0x32 :113) |
| Return, keypad Enter | 0x0A | :98, :145 |
| Escape | 0x1B | :99 |
| BackSpace | 0x08 | :100 |
| Tab | 0x09 | :101 |
| Delete | 0x7F | :129 |
| Right / Left / Down / Up | 0x1C / 0x1D / 0x1E / 0x1F (Shift unchanged) | :136-139 |
| Page_Up / Page_Down | 0x8F / 0x90 (Shift unchanged) | :128, :131 |
| Home, End, Insert, F1..F12, keypad Delete | NONE (0, 0) | :127, :130, :126, :121-122 |
| Ctrl+a..z but h i j m | 0x01..0x1A (Ctrl+j would be 0x0A = Return: suppressed) | :236-241 |
| Ctrl+0..9 / Ctrl+= / Ctrl+- / Ctrl+Return | 0x80..0x89 / 0x8C / 0x8D / 0x8E | :233 |
| Ctrl+Tab / Ctrl+Shift+Tab | 0x8A / 0x8B | :233 |
| any Alt or Cmd chord; Shift+named key | none of its own (Shift+arrow = the arrow's byte) | :227, :136 |

Before the Player's editor: player.rs `key_route` (:684-702) takes Space (Act::Toggle) and Left / Right (the 5 s seek) and
hands every other byte to `edit_post` (:2291), which posts it only when `vplay::edit_verb(b)` names a word. Ahead of the
Player in quarry/live.rs:2129 sit dnd, the wheel, fileview (each only while its own window holds focus) and, in the three
routers, `strip::key_escape` (Esc while a menu is down). The kernel's own predicate (vplay.rs `ring_help`, PLAYER_SEEK
:3527) is the fold minus 0x1C / 0x1D: this arc's tests use exactly that predicate for the UnaOS help numbers.

What the core's map gets wrong today, each against the fold (keys.rs:440-551): NAMED Return 0x0D (the fold sends 0x0A, which
`ring_key` names Ctrl+j); Home / End 0x91 / 0x92 (editor.rs:6013-6015 "PROPOSED": the fold sends nothing); CTRL_SHARED
h / i / m misses j; `ring_byte` names none of 0x80..0x89, 0x8C, 0x8D, 0x8E.

## The changes (the mechanism extended: keys::ROWS / NAMED / ring_byte / ring_key, face::word's existing ring door, face::route,
## keys::help_rows; nothing duplicated: no second table, no second door, no second help builder)

### 1. The ring map matches the fold (keys.rs)
- NAMED: Return `Some(0x0A)`; Home / End `None` (NLE-JUMP-ENDS-KERNEL-BYTES owed, the bench's fold change); the import of
  editor.rs `KEY_HOME_BYTE` / `KEY_END_BYTE` goes.
- `CTRL_SHARED = ['h', 'i', 'j', 'm']` (derived, and a test derives it from the fold copy: the letters whose Ctrl fold is 0).
- `ring_byte`: `Ctrl` + digit -> `0x80 | d`; `Ctrl` + `=` -> 0x8C; `Ctrl` + `-` -> 0x8D; `Ctrl` + Return -> 0x8E (una_abi
  KEY_CTRL_ENTER; timeline_core does not link una_abi, the comment names it). `ring_key`: the inverse for each.
  `ring_key(0x0A)` = Return; `ring_key(0x0D)` = None.
- Of the table's rows only Ctrl+Return (`enter`, Host) gains a byte; Home / End rows lose theirs.
- NEW test `keysdefault_ring_map_is_the_fold` (keys.rs, named tail test module `keysdefault_tests`): a const copy of
  `HID_SCANCODE_TO_ASCII` and the fold rule (comment: drivers/xhci/mod.rs:57-165 and :222-245 at 30b243bcb, so a reviewer
  diffs it); over usages 0..=0x67 x {none, Shift, Ctrl, Ctrl+Shift} it builds the sent set, then for every byte 0..=255:
  `ring_key(b) = Some(k, m)` => `ring_byte(k, m) == Some(b)` and b is sent; every `(key, mods)` of every ROWS row and of
  NAMED with a ring byte has its byte sent; every sent byte has a `ring_key` except a listed set {0x09 Tab, 0x8A, 0x8B} (no
  `Key` names Tab); CTRL_SHARED == the letters whose fold is 0. Go-red: put 0x91 back on Home -> red.

### 2. Every row whose byte arrives is on both faces (data)
Re-derived from the fold (measure, host-row-arrives): 20 Faces::Host rows send a byte that arrives (+ Ctrl+Return after step 1
= 21). Rule (data-checked by a test): a row is Both iff its word is answered by `EditorState::verb` (Answer::Editor: the
core performs it; `face::route` gives Route::Editor or the word road Route::Verb, and the kernel's `edit_key` reaches the
same `EditorState::verb` through `edit_word`, vplay.rs:5005); an Answer::Face word needs a face performer and stays Host.
- Become Both (13): Ctrl+z undo, I mark in, O mark out, X mark clear, `<` slide-, `>` slide+, Ctrl+c copy, Ctrl+x cut,
  Ctrl+v paste, Ctrl+l link, Ctrl+k track-lock, Ctrl+d dup, Ctrl+t trim-marks.
- Stay Host (8), each with its performer (the reason data of 7b) and the plan step that moves it: Escape `cancel` (the
  cancel road: drag / export / loudness / proxy / normalize / find, Route::Cancel's performers: WORDROADS), Ctrl+s `save`
  (the save: WORDROADS), `t` `tc` (the timecode readout cycle: WORDROADS), `A` `ripple-all` (the ripple-all tool toggle:
  WORDROADS), Ctrl+g `enter goto` and Ctrl+Return `enter` (the entry line: 4c), Ctrl+f `find-next` (the find: WORDROADS),
  `E` `export-skip` (the export queue: WORDROADS). Listed in the ledger row.
- The ring door in `face::word` (face.rs:181, ring_word_row :1259) is NOT changed.

### 3. The 15 ring-only rows get their host spelling (data) — the host proven free, per row
Rows (key -> word): s split, x delete, u undo, z undo, `{` {, `}` }, 0 zoom0, f size, M unmark, g gap, G close-gaps sync,
T track+ video, R track-, e freeze, ~ target. Each gets `host: &["<char>"]` and Faces::Both.
Proof the host is free, per row (all 15 identical in form):
- no other row holds that key with no modifiers, and no row holds that host spelling (`onekeys_rows_unique` asserts both;
  measured: the only plain-key row of each of the 15 keys is the ring row itself);
- the desktop-reserved test `redreview_keys_avoid_desktop_chords` (tests/nle.rs:36042) compares chords only (`k.chars().count()
  > 1`): a one-character key cannot hit it;
- when a plain character reaches the table on the host: `Face::on` walks `face::ORDER` (face/route.rs:99); every row before
  `Road::Rest` takes pointer input, a resize, or Escape only (face/preview.rs:194), and `history_pick` clears its note and
  re-offers the key (nle_face.rs:7713-7715); in `Road::Rest`, `help_type_input` (nle_face.rs:6774) takes every printable
  one-character BrowserText but `?` WHILE THE HELP SHOWS, `entry_input` (:11329) takes every BrowserText WHILE THE ENTRY LINE IS
  OPEN, `clipboard_key` takes only BrowserCopy / BrowserPaste. So a plain letter reaches `Face::key` exactly when it arrives
  as BrowserText, no entry line is open and the keys help is hidden; then `face::word` reads the overlay (a person's map), then
  the table. None of the 15 is taken earlier. No collision: no STOP.
- `face::route` must answer the two words it does not today (route returns None for them, face.rs:202-207): `zoom0` joins the
  Route::Editor arm (EditorState::verb answers it, Answer::Editor; the host's fit memory keys on the scale, so it is cleared
  as by zoom+/zoom-), `close-gaps sync` joins the Route::Verb test (the host's word road writes its note, nle_face.rs:7758-7780).
  facecore_route_every_row's mirrored formula gains the same word (one token). The kernel calls `route` only for the help.
- Placement: the 15 rows move from the table's end to just above the `?` row (the export rows stay last), so
  nle_face.rs:15005 (`?` at KEYS.len() - 7) holds unchanged; the ring help order moves those words above `help` only.
- Faces::Ring then has no row: THE VARIANT GOES. One app has one set of keys (the seat's ruling); a key only one face answers
  is Host with its reason (7b); a ring-only row would be the host lacking a key UnaOS has, and with the variant gone the
  compiler refuses a new one. `onekeys_ring_key_name_map_total`'s tie `host.is_empty() == (faces == Ring)` becomes
  `!host.is_empty()` for every row. The doc of `Faces` is rewritten.

### 4. Help phrases (keys.rs HELP), in the neighbours' style, each read from the editor's own code
- `unmark` "remove the marker at the playhead" (editor.rs:885/915, beside `mark` "drop a marker at the playhead")
- `gap` "open one second of gap at the playhead on the clip's track" (editor.rs:1460, :1475)
- `close-gaps sync` "close the spans empty on every track, every track moving alike" (editor.rs:3437-3442; distinct from
  `gap-close-sync`'s phrase: SR941 inverts phrase -> word)
- `track+ video` "add a video track" (editor.rs:1517, :1555)
- `track-` "remove the selected clip's track" (editor.rs:1533-1538)
- `freeze` "hold the frame at the playhead (freeze frame)" (editor.rs:2191-2196)
Every other row that now shows on a face it did not (split, {, }, zoom0, size, target on the host; the 13 of step 2 on the
ring) has a phrase already. Pins (new test `keysdefault_help_counts`): host help rows 236 -> 247 (+11: split, {, }, zoom0,
size, unmark, gap, close-gaps sync, track+ video, track-, freeze; delete / undo / target rows gain keys); UnaOS help (kernel
predicate) keyed rows 83 -> 91 (+10 step 2 words: mark in / out / clear, slide- / +, copy, cut, paste, link, trim-marks; -2
home / end), the one count row -> one count row per reason present (step 7b). Exact numbers are pinned at the tip and both
deltas listed in the hand-back.

### 5. editor.rs jump tables go
Delete `JUMP_KEYS`, `jump_key`, `CUT_JUMP_KEYS`, `cut_jump_key`, `KEY_HOME_BYTE`, `KEY_END_BYTE`, `END_JUMP_KEYS`,
`end_jump_key` (no caller outside these tests: grep over unaos/crates, handlers, vessels, tools at the cut). `seek_word` (the
kernel's caller, vplay.rs:2032) keeps its contract: body `jump_word(v).is_some() || matches!(v.trim(), "home" | "end")`.
Their block comments are rewritten to say ROWS holds the keys. The tests MOVE to keys::ROWS, same names, same expectations
(`jump_key(b)` -> `keys::ring_row(b).map(|r| r.verb)`, a "names no jump" expectation -> the byte's ROWS word is no jump word):
editor.rs `striakmarkerjump_keys_name_the_marker_jump_words`, `striakmarkerjump_key_word_jumps_through_the_one_dispatch`,
`striakcutjump_arrow_bytes_name_the_cut_words`, `striakcutjump_arrow_key_jumps_through_the_one_dispatch`,
`striakcutjumpmore_bytes_name_home_and_end`, `striakcutjumpmore_home_end_move_the_playhead_only`; keys.rs
`onekeys_jump_tables_agree`; tests/nle.rs `striakmarkerjump_host_keys_match_the_shared_jump_keys`,
`striakcutjump_host_keys_match_the_shared_cut_jump_keys`, `striakcutjumpmore_host_keys_match_the_shared_end_jump_keys`.
ONE EXPECTATION CANNOT MOVE UNCHANGED, BY STEP 1's MANDATE, named here for the measurer: "byte 0x91 / 0x92 names home /
end" (editor.rs:6038-6039, :6059, keys.rs:951-953, tests/nle.rs:15643). It becomes: Home / End's host spellings name home /
end (unchanged), and `ring_byte(Home, 0) == ring_byte(End, 0) == None`, `ring_key(0x91) == ring_key(0x92) == None`
(NLE-JUMP-ENDS-KERNEL-BYTES). Every other moved expectation is identical. Any other changed one: STOP.

### 6. The unreached pin
143 -> 144: +2 `home` / `end` (their only rows are Home / End, which have no byte), -1 `enter` (Ctrl+Return now has 0x8E).
Steps 2 and 3 change faces, not bytes. `RING_UNREACHED_PIN` and its comment say this.

### 7. The bench's four items
(a) NEW test `keysdefault_rows_pin` (keys.rs): a const table of every row `(Key, mods, Faces, verb, ring byte)`, generated
once from ROWS at the tip by a scratch script and committed as a literal; compared order-free (multiset equality, both
directions, every row exactly once). The compare is one fn; the test also feeds it a copy of ROWS with g's and G's verbs
swapped and asserts it refuses (in-test go-red), and the commit evidence has the real mutation (swap the two rows' verbs in
keys.rs -> red). No existing pin covers verbs per key (HELP_REST_FNV pins help text, onekeys_host_keys_are_the_rows is
self-referential), so this is new, with the ring byte as a column.
(b) Reasons as DATA (keys.rs): `pub enum NoRingKey { Chord, Taken, Performer(Performer) }`, `pub enum Performer { Cancel,
Save, Timecode, RippleAll, EntryLine, Find, ExportQueue }` with `fn reason(self) -> &'static str` (names the performer and
its plan step) and `HOST_PERFORMERS: [(&str word, Performer); 8]` (cancel, save, tc, ripple-all, enter goto, enter,
find-next, export-skip). `pub fn no_ring_key(r: &KeyRow, arrives: &dyn Fn(u8) -> bool) -> Option<NoRingKey>`: None when
the ring door answers the row and its byte arrives; `Chord` when `ring_byte` is None (no byte names this key + modifiers: the
fold-true map); `Performer(p)` when the byte exists but the row is Host (p from HOST_PERFORMERS); `Taken` when the byte exists
but the face's predicate refuses it (the kernel: Left / Right, the Player's seek). A closed set of three; the brief's two plus
`Taken`, which is the true reason for `prev` / `next` on UnaOS today (they would otherwise be called "never arrives"). The one
`RING_NO_KEY` sentence goes; the ring help ends in one count row per reason present, `Chord` then `Taken` then each
performer in HOST_PERFORMERS order, a word counted under its strongest reason (Performer > Taken > Chord). NEW test
`keysdefault_no_ring_reasons_are_the_fold`: for every row with no ring key, against the fold copy: Chord => no fold output
`b` (any usage, any of the 4 modifier sets) has `ring_key(b) == (key, mods)`; Performer => the byte is sent, the row is Host,
its answer is Face; Taken => the byte is sent and the predicate refuses it; and every Answer::Editor row whose byte is sent
is not Host (step 2's rule), every Host row whose byte is sent has a performer. Go-red: Faces::Host on the Ctrl+z row.
(c) Stale docs rewritten to the code: face.rs:165-169 (`word`'s doc: the ring door skips Host rows; the key map still does not
reach the ring, FACECORE-RING-KEYMAP), face.rs:742-743 (the test's doc), keys.rs:8-9 (the on-UnaOS face reads `face::word`,
not `ring_row`), :11-16 (Faces at SR1301's cut, the ring-only rows), :24-26 (`Faces` is read by the ring door; the
reasons), :97-99 (`Faces` doc), :563 (`ring_row` is the map's row, the door is `face::word`), :437-439 (NAMED's doc).
(d) ONE cached help table: `pub struct face::HelpTable { rows: Vec<(String, &'static str)> }` (Clone, Default, PartialEq),
built by `HelpTable::host(keys: &[(S, &'static str)])` (= `keys::help_rows(keys)`, the existing builder) or
`HelpTable::ring(arrives: &dyn Fn(u8) -> bool)` (today's `ring_help_rows` body + the reason rows), read by `rows(&self)`.
`face::help_rows()` / `help_rows_with` stay as they are; `ring_help_rows(arrives)` = `HelpTable::ring(arrives).rows` (the
kernel's current call keeps compiling). MEASURED: the host rebuilds the rows on EVERY help paint today (`paint_help`
nle_face.rs:2666 -> `help_rows_shown` :4409-4413 -> `help_rows_in(self.keys())`, the label alloc and position scan per
paint). Host adoption: `Face` gains `help_table: HelpTable` beside `core` (struct :204, init in the literal :226 from the
initial `keys`), rebuilt ONLY where the key table is replaced: `with_keys` (:13302), the keys-file load (:13544), and carried
with `keys` in `carry_session` (:21408); `help_rows_shown` and `paint_help` read `help_table.rows()` (filtered by the
query when one is set, the existing filter); `help_search_verb` / `help_type_input`'s no-match checks read the same rows. New
host test `keysdefault_host_help_cached`: after construction, `with_keys`, a `keys-load` and a reopen, `help_rows_shown()`
equals a fresh `keys::help_rows(face.keys())`. The kernel's adoption (bench): hold `HelpTable::ring(&pred)` built once per
open EDL in `vplay::Edit` beside `face`, `help_over` / `help_taken` read `.rows()`: the fn it calls is
`timeline_core::face::HelpTable::ring`.

### 8. Which clip a key acts on (answer for the bench, measured; no code)
The one rule is `EditorState::verb` (editor.rs:2145) on the SELECTION; the host calls it with no re-targeting
(`Face::key`'s Route::Editor arm nle_face.rs:569, the word road through `Face::verb` :5130). Measured over all 198
Answer::Editor words with nothing selected (playhead over V1's clip): 95 refuse `NoClip`, 6 refuse `NoTrack` (track-gain-/+,
mute, solo, track-lock, track-), every other is a playhead / marks / whole-timeline word that needs no selection or refuses
with its own named error; NONE acts on the clip under the playhead. The host shows the refusal through
`editor::refusal_note` (editor.rs:6471). The host face has no per-word fallback (searched: the only `selection.is_none()`
read is the hover info line :17177). So the kernel's `edit_target` / `shown_clip` / `flag_target` / `edit_pan_target` /
`off_clip` / `gap_select` re-selection (vplay.rs:2034-2040) has no core twin to call: deleting it makes UnaOS refuse with
NoClip where it now acts on the shown clip. The full per-word table goes in the evidence.

## Host test expectations that change BY STEP 3 (they asserted a now-bound key unbound) — listed, each flipped to the binding
nle_face.rs:992 (`!on(BrowserText("x"))` -> `q`, still unbound); nle_face.rs:14976 (`!on(BrowserText("f"))` after unload ->
the row is asserted instead: `f` is `size`, no input sent, as :14977 did for F at SR10223); tests/nle.rs:4554 and :8803 (`M
stays unbound` -> KEYS holds ("M", "unmark")); tests/nle.rs:11953 (STRIAKMARKERS: "the host leaves M unbound" -> the host's
M names the kernel's word, unmark: the test's purpose, agreement, kept); tests/nle.rs:15286 (`g` not a KEYS row -> ("g",
"gap")); tests/nle.rs:24463 (`!on(BrowserText("R"))` -> R is `track-` in KEYS, no input sent); keys.rs
`keyrulings_host_help_rest_unchanged`: HELP_REST_FNV keeps its value, the excluded words grow by the 14 words whose host help
row changes (the 11 new + delete, undo, target). Pins that move with the data, listed: onekeyskernel host-only count 20 -> 8;
onekeyskernel_help_rows' count arithmetic -> the reason rows; RING_UNREACHED_PIN 143 -> 144. Any OTHER test that turns red
is a STOP-and-report.

## Files and the shape of each change
- unaos/libs/media/timeline_core/src/keys.rs: NAMED / CTRL_SHARED / ring_byte / ring_key (step 1); ROWS faces + 15 host
  spellings + the 15 rows moved above `?` (2, 3); Faces::Ring removed; HELP +6 (4); NoRingKey / Performer / HOST_PERFORMERS /
  no_ring_key (7b); docs (7c); tests: the moved jump test, the pin, the FNV exclusion, the new `keysdefault_tests` module
  (fold map, reasons, rows pin with go-red, help counts).
- unaos/libs/media/timeline_core/src/face.rs: `route` +2 words (3); HelpTable, ring_help_rows over it, the reason rows,
  RING_NO_KEY removed (7b, 7d); docs (7c); facecore / onekeyskernel tests as listed; HelpTable tests.
- unaos/libs/media/timeline_core/src/editor.rs: the deletions and seek_word's body (5); the three test modules moved.
- handlers/stria/src/nle_face.rs: the help_table field, its init, the three rebuild sites, the two reads (7d); the two test
  lines; the cache test.
- handlers/stria/tests/nle.rs: the three moved jump tests; the five flipped lines above.
- handlers/stria/tests/face_goldens.txt: expected unchanged (`keys-tracks` is unpinned at every size); any change: STOP.
- docs/dev/RULINGS.md: R135 (Peter 2026-12-03, verbatim, heard by the cloud seat, live): "quality software will allow user to
  select their key preferences but we do need a default so that is good".
- docs/dev/LEDGER.md: SR1312 at the table's end (owner `rmbp (Stria)`, status `fixed-unflown — ...`, 7 cells).
- docs/dev/evidence/wave36-seat/striakeysdefault/: design.md, the measure output before / after, the per-word nosel table,
  the UnaOS change table, the suite and gates logs (as .txt / .md).
- unaos/scripts/oneface.baseline: no change expected (no new word in a scope file; HelpTable is the core's).
No kernel file. No user-stria file.

## What a person on UnaOS will see change (predicted; the hand-back carries the table derived by running both maps over every
## byte 0..=255 before and after)
Ctrl+z undo, I / O / X the export marks, `<` `>` slide, Ctrl+c / x / v copy / cut / paste, Ctrl+l link, Ctrl+k track lock,
Ctrl+d duplicate, Ctrl+t trim to marks: nothing -> the editor word (13 bytes). Home / End: no byte, unchanged. Return: no
editor word before or after. The help: +10 action rows, -2 (home / end, which no key reaches), and the count row split by
reason. On the host: s x u z { } 0 f M g G T R e ~ gain their UnaOS meanings.

## Owed (named in the ledger row, NOT built)
USERKEYMAP (user key preferences over the default: a prefs domain read into `face::Keymap` on both faces, an editor for it,
conflict rules; R135); FACECORE-RING-KEYMAP; NLE-JUMP-ENDS-KERNEL-BYTES (bench); the Player taking Left / Right and the wheel
before the editor (bench, player.rs / keymap.rs); the kernel's HelpTable adoption (`face::HelpTable::ring`, bench); WORDROADS
and 4c for the 8 Host rows above.

## Tests / guards run
Before (done, above) and after: cargo test -p timeline_core; -p stria --no-fail-fast; -p stria-view; -p nle; name sets
identical apart from the added tests (listed) and none removed (the moved tests keep their names). no_std: `cargo build -p
timeline_core --no-default-features` rc 0, go-red a `use std::vec::Vec;` planted in keys.rs -> rc != 0. One go-red per new
test table (fold map, reasons, rows pin, help counts). `./arroyo gates` (deps the known red; oneface may only go down);
`bash unaos/scripts/ledger-check.sh` RED count before / after.

## Also settled (report only): striaentryusage_bare_word_refused_with_usage
Red at this cut on this seat (row 49, the row just outside the message row, gets glyph ink: tests/nle.rs:19881). The labelled
face asks text_host for `sans` at 11 px (nle_face.rs:225); text_host resolves families through fontconfig (libs/text_host/src/
db.rs:4-21); here `fc-match sans-serif` = Inter-Regular.otf (then DejaVu Sans). A face whose ascent / descent differs from the
bench's puts antialiased ink one row outside the message row. To be proven before the hand-back by running the one test with a
FONTCONFIG_FILE that prefers DejaVu Sans (expected green) and with the default (red), no tree change.
