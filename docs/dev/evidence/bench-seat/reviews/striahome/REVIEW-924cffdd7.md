REVIEW: PASS WITH CONDITIONS

exec-striahome, `f70829d30..924cffdd7` (code tip b5aef9322). Read by sha; no build, no QEMU. US = unaos/crates/user-stria/src, K = unaos/crates/kernel/src.

BLOCKERS: none.

THE BLOCKER FROM f70829d30 IS CLOSED
- US/main.rs (dca945304): `underruns()` keeps the last good answer in `live_under`, `clock()` asks while the stream is live, `audio_stop` adds it to `under` and zeroes it, `audio_start` zeroes it. This is the fix I gave.
- run24 (red) log: the kernel close line says `underruns=43`; the end line says `audio=gaps film_underruns=43 film_shown=2/82`, `FAIL film_reason=gap`; STRIAAPP says `reason=program-said-fail`. The two counts agree; in run21 they were 42 and 0.
- run25 (clean) log: kernel `underruns=0`, end line PASS with the figures you quoted, STRIAAPP PASS.

CONDITIONS 1-6 OF THE LAST ROUND: all carried
1. Late floor: `FLOOR_LATE_MS = 500`, reason `late`; QUEUE row STRIALATEJUMP added.
2. Decode errors: counted in `errs`, printed, and from `skip` on added to the total and the gap.
3. UNSHOWN: decided in US/selftest.rs:666 only, for `pace` or `late`, when the ref leg's `c` is over `frame_ms`. No ref leg gives FAIL. Picture and sound costs are printed apart.
4. Kernel: `serial_line.rs` has the `UNSHOWN` line and its comment, `striaapp.rs` has the `why(...)` line. Exactly the lines I gave, nothing else.
5, 6. Records: runs-cut1.txt ROUND 7 corrects run21 and run22; STRIALIVEPACE carries the rMBP flight 36 figures.
No guarded file is in the range.

(a) ONE DECODE ERROR
- Film, playing: it does NOT stop. The `Err` arm of `pull_packet` (US/main.rs about :762-772) counts the error and returns `true`; the next packet is decoded. This is right.
- Film, verdict: WRONG for a person's play. `end_line()` (:824) uses the same `end_fields()` as the self-test, and :853 is `errs > 0`. So one damaged packet in a two-hour film ends `:: STRIA: end -> FAIL reason=decode` on the wire. It is also judged before gap, underruns, pace and late, so it hides them, and it counts a packet refused before the seek target. Nothing is said on the window. Fix: condition 1.
- Edit (`.edl`): it DOES stop. US/edl/source.rs:284 returns `Error::Decode`, and US/edl/play.rs:340-346 `stop_on` stops playing and closes the sound. The reason goes to the wire only; `stopped` is read by selftest.rs and nowhere else in the crate, so the person sees a frozen picture without words. This is not from this range. Queue it: condition 3.

(b) A MACHINE TOO SLOW FOR THE FILM
The person sees fewer, later pictures while the sound goes on, and NO words. `s.note` is painted only for a file without pictures (`paint_sound_only`), and is set at open. The wire says `FAIL reason=pace` or `late`. Acceptable to land; it needs a QUEUE row: condition 3. The word FAIL there is acceptable because it is wire only, and an ordinary play has no ref leg to tell a slow machine from a slow player.

THE UNRUN LIST
- Before landing: run22's mutation, once (condition 2). 2e6b0b7ee changed exactly that outcome, and the old run gave the wrong word. Reading alone was the method that missed it.
- May be queued: reasons `underruns`, `late`, `decode`, `read-fault`; UNSHOWN with `program-said-unshown`. Each can only turn a run red or name it differently, and x86-stria.spec:23 forbids both FAIL and UNSHOWN. `pace` is covered by condition 2.

CONDITIONS
1. BEFORE LANDING. Make the decode strictness the self-test's only. In US/main.rs:853 change the test to `self.errs > 0 && selftest::ARMED.load(core::sync::atomic::Ordering::Relaxed)` (the same flag `open_film` already reads). Keep `errs=` printed and `lost` in the total and the gap for every play, so a film with many bad packets still fails by gap or pace.
2. BEFORE LANDING, at the tip that holds condition 1: one x86 run of run22's mutation (+40 ms per packet, new pull kept). Expect `FAIL`, `film_reason=pace` (another floor reason is acceptable if the figures support it), `c_ms` under 33, and not UNSHOWN. Then one clean run at the same tip, since condition 1 changes the code. Record both.
3. QUEUE rows, no code now:
   - STRIASLOWWORDS: when a film misses the pace or late floor in ordinary play, one sentence on the window, for example "This computer is too slow to show every picture of this film."
   - STRIAEDLBADPKT: an edit stops at one damaged packet and the window says nothing. It should hold the last picture and go on, as a film does, or at least say why it stopped.
   - STRIAUNRUNENDS: the queued ends listed above, each with the mutation that would show it.
4. Optional, cosmetic: K/striaapp.rs prints `audio=none` in its verdict line for the program's `audio=gaps` (seen in run24), because it tests only `audio=ok`. Add it to a QUEUE row.

WHAT I DID NOT CHECK
- No run or build by me. Run figures are from the builder's logs.
- `kchk.out` (x86-image rc=0, arm-pi-image rc=0) is stamped 17:51:02; b5aef9322, which holds the two kernel lines, was committed at 17:53:29. The file does not say which tree it checked. x86 is covered by run24 and run25; for arm I found no image check stamped after that commit. Run it with condition 2.
- `oneface-b5aef9322.out` (PASS, new=0) and `stripped-b5aef9322.out` (1 passed) were read, not re-run.
- The rMBP flight figures against their source log; aarch64 behaviour; metal.
