# STRIAUNITEDK (SR10259): the mutations, each red, each restored by copying the kept file back (cmp equal)

## M1 (/home/pmes/src/github.com/pmes/exec/scratch/striaunitedk/mut1.log)
thread 'face::perform::perform_tests::perform_release_every_arm' (1905575) panicked at unaos/libs/media/timeline_core/src/face/perform.rs:186:13:
  left: Plan { repaint: true, save: false, seek: Some(7), sound: None }
 right: Plan { repaint: true, save: true, seek: Some(7), sound: None }
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 796 filtered out; finished in 0.00s
error: test failed, to rerun pass `-p timeline_core --lib`

## M2 (/home/pmes/src/github.com/pmes/exec/scratch/striaunitedk/mut2.log)
thread 'face::perform::perform_tests::perform_release_every_arm' (1905933) panicked at unaos/libs/media/timeline_core/src/face/perform.rs:186:13:
  left: Plan { repaint: true, save: true, seek: None, sound: None }
 right: Plan { repaint: true, save: true, seek: Some(7), sound: None }
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 796 filtered out; finished in 0.00s
error: test failed, to rerun pass `-p timeline_core --lib`

## M3b (/home/pmes/src/github.com/pmes/exec/scratch/striaunitedk/mut3b.log)
error[E0004]: non-exhaustive patterns: `&drag::ReleaseArm::Toggled` not covered
error: could not compile `timeline_core` (lib test) due to 1 previous error; 4 warnings emitted

## M4 (/home/pmes/src/github.com/pmes/exec/scratch/striaunitedk/mut4.log)
thread 'face::perform::perform_tests::perform_ms_tick_is_out_ms_inverse' (1913423) panicked at unaos/libs/media/timeline_core/src/face/perform.rs:258:17:
  left: 0
 right: 1
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 796 filtered out; finished in 0.01s
error: test failed, to rerun pass `-p timeline_core --lib`

## M3 (kernel cargo check, the Toggled arm deleted from vplay.rs release_arm)
error[E0004]: non-exhaustive patterns: `&ReleaseArm::Toggled` not covered
    --> crates/kernel/src/video/vplay.rs:2524:38
     |
2524 |     let line: Option<String> = match &arm {
--

M1: perform.rs released() EnvDel save=false; M2: EnvDel seek=None; M3b: core released() Toggled arm deleted; M4: ms_tick as the old floor.

## Review round (STRIAUNITEDK, the FAIL of 7e53fb323): the four go-reds in QEMU, each restored by copying the kept file back (cmp equal)

Kept copy: scratch/striaunitedk/vplay.rs.keep (= vplay.rs at 597e80796). Same knobs as the lane (UNAOS_WC=1, kepler takeover,
one QEMU, CARGO_BUILD_JOBS=4).

Run A (scratch/striaunitedk/mutA.diff, serial-mutA.log, sidecar completion=complete): three mutations, each read on its own leg.
- A1, `scrub_pass();` at the head of `present` commented out (review A5a: "deleting line 516 stays green"):
  `[nleplan] scrub present: restart_ms=-1 job_ended=1` and `scrub=0`.
- A2, `edit_line`'s `face::help_search` replaced by `None` (review A5c):
  `[nleplan] entry select=0,0:1 help sp: shown=0 query=- return: closed=1` and `entry=0`.
- A3, the press's `Pressed::Verb(w) => press_word_post(*w)` replaced by `{}` (review A6):
  `[nleplan] badge press: taken=1 posted=0 snap_off=1 release: snap_on=0` and `badge=0`.
- Verdict: `:: NLEPLAN: help=1 seek=1 shuttle=1 scrub=0 point=1 entry=0 history=1 badge=0 -> FAIL ::`.

Run B (scratch/striaunitedk/mutB.diff, serial-mutB.log, sidecar completion=complete, sha=5b1e3a63 + the mutation):
- B, `edit_typing` answers `false` (review A5b: the TYPING door reached by no fixture):
  `[nleplan] help door t: quiet=1 taken=0 query=-` and `help=0`. The entry and history legs go red with it (their
  non-word bytes no longer pass the door: `tab=spl_ ... clips=2->2`), and the seek leg too (not traced: a knock-on
  of the help leg's state).
- Verdict: `:: NLEPLAN: help=0 seek=0 shuttle=1 scrub=1 point=1 entry=0 history=0 badge=1 -> FAIL ::`.
- Restored: vplay.rs copied back from vplay.rs.keep; `git status` clean.

Lane on the clean tip 5b1e3a63f (2026-12-03; scratch/striaunitedk/serial-tip3.log, sidecar completion=complete,
sha=5b1e3a63): `:: NLEPLAN: help=1 seek=1 shuttle=1 scrub=1 point=1 entry=1 history=1 badge=1 -> PASS ::`; rc=1 from 26 FAIL
families. Against the part-2 base capture (serial-p2.log, 27 families): DESKTOPCRAFT and DOCK no longer fail; STARFIELD now
fails. Its fields are equal to the base's except `gen_ms` (base 348 PASS; this round's four runs 456-593 FAIL), a time bound;
the machine was shared with other jobs' builds and QEMU. Not shown to be load; nothing in this round touches the starfield.

## Part 3 (STRIAFACENOTES adopted, the typing door, 2026-12-14): the nleplan runs and the go-reds

Same knobs as the lane (UNAOS_WC=1 UNAOS_VIDEO=1 UNAOS_QUARRY=1 UNAOS_KEPLER=1 UNAOS_KEPLER_TAKEOVER=1 UNAOS_QEMU_FULL=1,
`./arroyo test 480`, one QEMU, CARGO_BUILD_JOBS=4). Logs in scratch/striaunitedk/serial-<tag>.log with their `.run` sidecars.

First run on 82aba3f20 (the typing door; serial-p3a.log, completion=complete):
`:: NLEPLAN: help=1 seek=1 shuttle=0 scrub=1 point=1 entry=1 history=0 notes=1 badge=1 -> FAIL ::`. With (d) `tests nle` runs
on the root before nleplan (it SKIPped before) and closes its Players by `stop`; `stop` bumps GEN so the exited jid never
releases LIVE, `finished()` stays false, and `shuttle_hold` held every `l` ("restart in flight: no frame shown yet"): rate
1x in the shuttle and history legs; the scrub leg SKIPped as busy. a71820aa2 settles the job at the fixture's start (QUEUE
NLE-KERNEL-LIVE-AFTER-STOP for the road).

Run on a71820aa2 (serial-p3b.log, completion=complete, sha=a71820aa): `[nleplan] settle stale_job=1`,
`:: NLEPLAN: help=1 seek=1 shuttle=1 scrub=1 point=1 entry=1 history=1 notes=1 badge=1 -> PASS ::`.
`tests nle` in the same runs: p3a `export=FAIL keys=ok drag=FAIL` (drags=2/3), p3b `export=FAIL keys=ok drag=ok`
(QUEUE NLE-FIXTURE-EXPORT / NLE-FIXTURE-DRAG3).

Run A (scratch/striaunitedk/mutA4.diff on a71820aa2; the first try, serial-mutA4-trunc.log, truncated at line 734 in the lock
tests and is not read; the second, serial-mutA4b.log, completion=complete):
- A1 `scrub_pass();` commented out: `[nleplan] scrub present: restart_ms=-1 job_ended=1`, scrub=0.
- A2 `help_search` -> `None`: `[nleplan] entry select=0,0:1 help sp: shown=0 query=-`, entry=0; history=0 with it (its
  note read is the row, and the row's error line holds `help sp: not a face word`).
- A3 `Pressed::Verb(w)` -> `{}`: `[nleplan] badge press: taken=1 posted=0 snap_off=1 release: snap_on=0`, badge=0.
- A4 `n.clear_on(..)` in face_walk's Road::Rest arm commented out: notes stayed 1. The leg's `l` followed `h`, and the
  history road's `Picked::Clear` clears that note before Road::Rest. The leg did not reach `clear_on`; 4d05e3395 adds
  `l` after the gain note, which no other road clears.
- Verdict: `:: NLEPLAN: help=1 seek=1 shuttle=1 scrub=0 point=1 entry=0 history=0 notes=1 badge=0 -> FAIL ::`.

Run C (mutC.diff on 4d05e3395: A4 alone; serial-mutC.log, completion=truncated, the nleplan verdict printed before the cut):
`[nleplan] notes gain: ... key=l: note=gain -1.0 dB ...` and
`:: NLEPLAN: help=1 seek=1 shuttle=1 scrub=1 point=1 entry=1 history=1 notes=0 badge=1 -> FAIL ::`.

Run B, restated (edit_typing is gone with the typing door; the mutation is `edit_text_up` answering false, mutB2.diff on
4d05e3395). Expected: the help leg's `t` is not taken (help=0); bytes that are no ring word (`qz`, the entry text) no longer
pass the door, so entry and notes go red with it.
- The first try (serial-mutB2.log, completion=complete) read `:: NLEPLAN: reason=busy (an EDL is open in the Player) -> SKIP ::`:
  the editor state was still held after `tests nle` closed its last Player (QUEUE NLE-FIXTURE-EDIT-AFTER-CLOSE). Not read.
- The second (serial-mutB3.log, completion=complete, sha=4d05e339 + the mutation):
  `[nleplan] help door t: quiet=1 taken=0 query=-`, `[nleplan] entry door: up=0 ...`,
  `[nleplan] entry open=_ typed=spl_ ... tab=spl_ return: restart=0 closed=0 clips=2->2`, `[nleplan] notes gain: error=- note=- ...`.
  Verdict: `:: NLEPLAN: help=0 seek=0 shuttle=1 scrub=1 point=1 entry=0 history=0 notes=0 badge=1 -> FAIL ::`. help, entry and
  notes red as expected; seek and history red with them (the help leg's and the entry leg's state carried on; not traced).
- Restored: vplay.rs copied back from vplay.rs.keep5 (= 4d05e3395); `git diff` on unaos empty.

NOT TESTED (owed, needs player.rs beyond the approved design): Space and Left reaching the line while it is up (and play / seek
when it is not) and a 3-byte burst between two passes arriving in order. Both live in player.rs (`key_route`'s arm, `EDIT_Q`,
`edit_pass`); `tests nleplan` (vplay.rs) cannot reach them, and `tests nle` is in player.rs. Only the vplay half is shown (the
entry door leg: `edit_text_up` up while the line is open, down after Escape; typed `a`, Space, `b`, Left through the door).
