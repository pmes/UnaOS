# FOLD3 ROUND ELEVEN (SR10232) — redflake, redlast and redreview joined on the keeper line

Branch `exec-fold3-r11` cut at `76d9f9ea1` (exec-fold3-r10, round ten's tip; exec-fold3-r10 itself not moved).
Host only. Written by the round eleven compile fold executor, 2026-12-01.

## Join (each `git merge --no-ff` at the branch tip, with its own message body and trailer, in this order)

| # | branch | tip | merge | regions | resolution |
|---|---|---|---|---|---|
| 1 | exec-rmbp-redflake (SR10229) | 7e17770bf | 03ea3f080 | 0 | first merge onto the base |
| 2 | exec-rmbp-redlast (SR10228) | c72d4b0e3 | 2e0dac988 | 1 | LEDGER rows by SR id at the table end |
| 3 | exec-rmbp-redreview (SR10230) | 792c2ced9 | 72b576904 | 2 | LEDGER; handlers.md line 104 at word grain (git merge-file, one word per line) |

Join total 3 regions, all doc. Every code file merged clean: nle_face.rs and tests/nle.rs met (redlast, redreview);
timeline_core view.rs and stria-view main.rs are redlast only; nle.rs, timeline_core editor.rs, lib.rs and tests/ops.rs
are redreview only; av1_core tests/common/mod.rs is redflake only. After each merge: `{ } ( ) [ ]`, `fn `, `#[test]`
counts of every touched .rs file equal parent1 + parent2 - base; every non-blank added line of each branch's diff
against 76d9f9ea1 is present in the tip (redflake 133, redlast 176, redreview 412, 0 missing; handlers.md checked by
word diff instead). Line 104 word check: the words redreview changed against the base (26 added, 6 removed) are
exactly the words the merged line differs from redlast's line by, and the same for redlast (97 added, 10 removed)
against redreview's line. handlers.md 119 lines, line 104 paren balance +9 (1720 open, 1711 close), one `;;`, after
every merge. LEDGER: 1733 rows after this round's row (1729 at the base + 3 branch rows + SR10232); the table ends
SR10227, SR10228, SR10229, SR10230, SR10232, each 7 real columns (pipes counted outside CommonMark code spans), no
pipe inside a code span. redreview's in-place correction of SR10038 merged clean; SR10038 appears once. No kernel
file and no refused file changed (diff 76d9f9ea1..tip names none of player.rs, keymap.rs, una-abi, xhci/mod.rs,
quartzite, bandy, text.rs, audio_core, unaos/crates/kernel).

The meetings named in the brief, as met:
- Strings and chords: no redlast test asserts a chord redreview moved (clip-off, track-lock) or a NoMarks text, and
  no redreview test asserts a drag note or an undo / redo line redlast changed (both branches' added lines searched;
  redreview's added drag words are comments about SR836's drag-only snap targets). No edit was needed.
- EditError::NoMarks: every use outside timeline_core already takes the new shape (`NoMarks(_)` in the three
  marker-*-marks arms of nle_face.rs, `NoMarks(Unmarked::Both)` in tests/nle.rs), all from redreview; redlast adds
  none. No kernel file names NoMarks.
- save_noted / last_error: redlast's undo-length line reads `last_error.is_none()` before joining the length;
  redreview's save path clears only the error it wrote. Separate hunks; the tests of both pass on the join.
- handlers.md line 104: redlast's drag-note family and undo clause and redreview's Ctrl+e / Meta+e, Ctrl / Cmd+k and
  the two SR10230 notes, each present once. The old chords appear on the line only inside the SR10230 notes that say
  why they moved.

## Compile

`cargo test --no-run -p timeline_core -p stria -p stria-view -p nle -p demux_core -p av1_core`: 0 errors. Warning
kinds and counts identical to round ten's build log (ENTRY_ELLIPSIS never used, from SR10169, still there; not
repaired).

## Tests (runner scratch/fold3r11/r11.t1.sh = round ten's r10.t1.sh with this worktree's paths, plus `stria --doc`
and `-p av1_core`; `--no-fail-fast`, target dir target-fold3r9 reused, warm)

Every target ran to its end: `running N` equals the count of test lines in each log (WHOLE on all eleven).

| target | round ten (r10.f2 / r10.f1) | round eleven r11.f1 (join) |
|---|---|---|
| timeline_core | 1612 passed / 0 failed | 1613 / 0 |
| stria --test nle | 1367 / 5 | 1377 / 0 |
| stria-view | 380 / 0 | 380 / 0 |
| stria --lib | 301 / 0 | 305 / 0 |
| tools/nle | 39 / 0 | 39 / 0 |
| stria --test nle_export | 41 / 0 | 41 / 0 |
| demux_core | 78 / 0 | 78 / 0 |
| stria --test media | 53 / 0 | 54 / 0 |
| stria --test audio | 7 / 0 | 7 / 0 |
| stria --doc | not run | 0 / 0 (no doc tests) |
| av1_core (lib + m1_headers, m3_decode, m5_inter) | not run | 50 / 0 |

New tests run, by name against round ten's logs: timeline_core
`editor::striaplayheadsnap_tests::striaplayheadsnap_tick_zero_and_marks_are_not_edges` (redreview); nle
`av1_vectors::fetch_into_write_then_rename` (redflake), `redreview_keys_avoid_desktop_chords`,
`redreview_mark_refusal_names_the_missing_mark`, `redreview_save_clears_a_moot_autosave_error`,
`redreview_save_keeps_an_unrelated_error` (redreview); lib `redreview_gap_tick_forward_once`,
`redreview_gap_tick_reverse_once`, `redreview_pictureless_reel_said_once` (redreview),
`striadragnote_transition_edge_clamped_names_the_real_move` (redlast); media `av1_vectors::fetch_into_write_then_rename`
(redflake). No test name was lost.

Download-based tests: none failed; no sha256 mismatch or HTTP error in any log, and no skip message. The vector cache
was warm, so this run does not exercise redflake's race fix on a fresh cache (redflake's own eight wiped-cache rounds
are its evidence).

Failing names: 5 -> 0.

### Newly green at the join (5; all redlast's, each in its own report)
- `striaclipdurnoteall_note_after_a_length_word`: the undo line now carries the restored length after `; `.
- `striadragnotetc_face_transition_note`, `striakdragnotes_face_trim_note`, `striatransitionkernel_edge_drag_note`: the
  one drag-note family.
- `striadragshowncost_shown_built_once_per_change`: a drag that reads no playhead is not rebuilt on a seek.

### Red at any point
None. No name was red in the join run; the five above were red only at the base (round ten).

### Newly red (0)

## Repairs

None. No compile error from the join and no test newly red, so no repair commit was made.

## Judgement calls
- `stria --doc` and `-p av1_core` added to the runner (the brief names stria all targets and av1_core); round ten did
  not run them, so they have no round ten count.
- The brief names round ten's count for stria nle as the after-repair run (1367 / 5); round ten's join run was
  1365 / 7.

## ledger-check.sh (run standalone on the tip before the commit, exit 1)
The findings that name this round's rows are of the classes rounds nine and ten met: the owner column not in `orin ·
pi · rmbp · shared-gate · zenbook` once per row SR10228, SR10229, SR10230, SR10232 (the same finding stands on hundreds
of earlier Stria rows), and GATE-BRANCH `UNREGISTERED` for exec-fold3-r11 and the three merged branch refs (reachable
only from exec-fold3-r11, which is on no track; registering them in docs/dev/exec-branches.txt is not this round's job).

## What changed for a user since bc930d641

Read from the LEDGER rows SR10164 to SR10232 on this tip (38 rows of that range are on the tip; SR10168, SR10178,
SR10182, SR10187 and SR10193 to SR10217 are not rows on this line, and SR10231 is another line's work). One line per
change a person using the Stria editor or the `nle` command can see, hear or type. Rows that changed only code shape,
tests or documents (SR10164 to SR10167, SR10169 to SR10172, SR10185, SR10186, SR10189 to SR10192, SR10222, SR10227,
SR10229) change nothing a user meets and are not listed.

### Keys moved (old chord, new chord)
- Envelope step down / up (`env-` / `env+`): Alt+Down / Alt+Up (dead: track-down / track-up held them) -> Alt+Shift+Down / Alt+Shift+Up (SR10218).
- Previous / next source (`src-prev` / `src-next`): Alt+Left / Alt+Right (dead: pan held them) -> Alt+Shift+Left / Alt+Shift+Right (SR10218).
- Target (`target`): A (dead: ripple-all held it) -> Alt+Shift+A (SR10223).
- Clip on / off (`clip-off`): E (dead: export-skip held it) -> Ctrl+Shift+E / Meta+Shift+E (SR10223) -> Ctrl+e / Meta+e (SR10230; Ctrl+Shift+E is an emoji chord on some Linux desktops). E is export-skip.
- Track lock (`track-lock`): Ctrl+Shift+L / Cmd+Shift+L (dead: unlink-all held them) -> Ctrl+Alt+l (SR10223) -> Ctrl+k / Meta+k (SR10230; Ctrl+Alt+l locks the screen on KDE and Xfce). Typed `F` still works.
- Split at marks (`split-marks`): Ctrl+Shift+M / Cmd+Shift+M (dead: meters-reset held them) -> Alt+Shift+M (SR10223). Typed `` ` `` still works.
- The keys help lists the new chords (it reads the key table). No chord is bound to two actions any more (SR10223 test).

### Bugs fixed
- While the keys help shows, Enter or a Ctrl / Alt / Meta / Super chord closes it and does not run (SR10219).
- After a freeze frame the playback no longer stalls re-seeking to the first keyframe (SR10220).
- A 5.1 reel's waveform cache is counted right and stays under its cap (SR10220).
- Slip drag: the first / last frame pair no longer flickers under the playhead frame (SR10221).
- A face with no decode worker no longer drops a thumbnail it is still showing (SR10173).
- Bin: a range drag past the strip ends no longer repaints for nothing (SR10174).
- Scrolled track band: a hidden muted / soloed row no longer dims the ruler or paints its M / S or gain badge there (SR10175, SR10176).
- After a crash, `recover` opens a recovered image-sequence reel, so its picture shows at once (SR10177).
- `delete` or `lift` of one clip of a linked pair (after `alone`) unlinks the mate left alone (SR10179).
- `select-invert`, `select-under`, `select-same`, `select-marks` skip locked and muted tracks (SR10180).
- Per-track meters follow a track header drag and `undo <n>` / `redo <n>` while playing (SR10181).
- `paste-insert` before a cut with a transition keeps the transition on the original cut; inserting into a transitioned cut is now refused by name (SR10183).
- QuickTime chapters with UTF-16 titles import with the right names; chapters in a fragmented file import (SR10184).
- `nle frame` is in the command's word list: did-you-mean, shell completion and `nle frame --help` work (SR10188).
- At the end of a plain play the last queued pictures are shown before it stops (SR10226).
- A play over a gap in the video plays that tick's sound and no longer leaves `meters: no video source to size the frame` (SR10226; tests SR10230).
- A clip on a video track whose file has no picture plays its sound and says `play: <reel> has no picture` once, instead of losing the sound and erroring every tick (SR10230).
- A save that kept an older autosave says so on its own line (`save: ...; autosave: kept the older autosave as ...`) (SR10224).
- A successful save clears a standing save or autosave failure, and only that; other messages stay (SR10224, SR10230).
- Clicking a button no longer wipes the note the click itself wrote (SR10224).
- A source drag released after its source was unloaded says `drag: no such source` instead of nothing (SR10224).
- `playhead-snap` on an empty timeline says `no clip edge or marker to snap to`; tick 0 and the export marks no longer count as edges, so a playhead at 0 snaps to the first clip (SR10225, SR10230).
- `lift-marks` / `extract-marks` that would leave a locked dissolve's paired audio too short refuses: `a locked track's transition needs more of an audio clip than the edit leaves; unlock that track` (SR10225).
- During a drag the preview is not rebuilt on a seek when the drag does not depend on the playhead (move, trim, slip, slide, transition edges, track gain); drags that do still rebuild (SR10228).

### Wording changed
- Mark refusals name the missing mark: `no in mark is set`, `no out mark is set`, `no in or out mark is set` (was `no in / out marks set`, then `no in or out mark is set` for every case) (SR10225, SR10230).
- Drag notes are one family, with ` ..` while dragging: `trim: B out by -00:00:00:02, duration 00:00:00:08`, `transition: out by +00:00:00:03, duration 00:00:00:07`, `slip: B by +00:00:00:05, source in 00:00:00:05`, `slide: B by +00:00:00:05, at 00:00:00:15`, `move: 1 clip by +00:00:00:05, at 00:00:00:05` (was `trim-out: 20 -> 18`, `transition: 00:00:00:07 long`) (SR10228). The kernel Player's serial note still says `trim-out: <from> -> <to>`.
- An undo or redo that changes the selected clip's length says both: `undo: 0 back, 1 forward; duration: 10 (00:00:00:10)` (SR10228).
- A paste-insert into a transitioned cut reads `paste-insert: transition is not on a cut of a video track` (SR10183).

## Not run
No kernel leg (`./arroyo check` not run; timeline_core and demux_core link into the kernel Player, the line's vplay.rs
repair SR10217 is separate work, and the kernel Player's drag note still reads `trim-out: <from> -> <to>`, owed
NLE-DRAG-NOTE-KERNEL-WORDING), no QEMU, no metal. Host cargo only.
