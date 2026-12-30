REVIEW: FAIL

exec-striahome, `ed8ec9601..f70829d30` (code tip d5a205a6e). Read by sha; logs x86-run19..23 read with awk. Nothing built or
run. "Inference" marks what I conclude rather than read.
Paths: US = unaos/crates/user-stria/src, K = unaos/crates/kernel/src.

One blocker, a few lines in US/main.rs. The pacing fix works, B2 is closed, and conditions 1 to 6 are carried.

## Blocker

B1 (part still open). The underrun floor cannot fail when a film plays to its end.
    Run21, the forced red, shows it. The kernel's close line says `underruns=42`; the end line of the same film says
    `film_underruns=0` and `audio=ok`.
    Cause: when the ended stream has played out, the mixer removes it (K/audio/mixer.rs `reap`, "drained"). After that
    SYS_AUDIO_POS answers -EBADF (`r3_pos`), and US/main.rs:597 `underruns()` turns that into 0 with `.max(0)`.
    `end_fields` and `audio_stop` both ask after the drain. So `reason=underruns` and `audio=gaps` are out of reach in a
    normal end, and run19's 42 gaps would still pass. Runs 20, 22 and 23 read 0 on the kernel's line too, so their zeros
    are right.
    Fix: keep the last good answer while the stream lives.
      - new field `live_under: i64`, 0 at start and in `audio_start`;
      - `fn underruns(&mut self)`: if `handle > 0`, ask; if the answer is >= 0, store it; return `live_under`;
      - call it at the top of `clock()` when `handle > 0`, before the PLAYED query;
      - `audio_stop`: `let u = self.underruns(); self.under += u; self.live_under = 0;`.
    An ended stream counts no more underruns (mixer.rs `live()`), and the ring takes several passes to play out, so the
    last sample is the full count.
    Red to show: repeat run21's mutation. `film_underruns` must equal the kernel's `[audio] close handle=1 pid=<stria>`
    figure, and `audio=gaps`. `film_reason` stays `gap`, which is judged first.

## What is closed

- Pacing (B1a). A pass lasts one frame time or one packet, the clock is read after each packet, and a picture is drawn at
  least every 250 ms of film. With the same 40 ms added per packet: old player 2/82, gap 2536, 42 underruns; new player
  11/82, gap 267, 0 underruns.
- Gap and ratio floors, as specified. The gap includes the pictures after the last one shown. Hole: condition 2.
- B2. The second prefix and its buffer are gone. tests/stripped.rs builds a header-stripped file and checks both stores and
  both packet roads; it fails if demux_core adds the prefix twice or not at all. It does not run user-stria's side.
- Earlier condition 1: any read fault met while loading refuses the reel (edl/source.rs, end of `Reels::load`).
- 2: every copy of the table is counted (film 3 and one sound; an edit's runs and sounds).
- 3: 56 B a sample is counted for each sound on paged opens too. The first table is still allocated before admission;
  STRIATABLECAP and STRIAFILECAP say so.
- 4: `over-file-cap reel=` with the film's words. 5 and 6: records and QUEUE rows are there.
- ONEFACE row: present, right reason. I found no gate output for this tip in the scratch.
- Guarded files: none changed. K/striaapp.rs is the only kernel file.

## Your questions

1. UNSHOWN. The comparison is not honest as coded, but it cannot turn a regression green.
   `film_cost_ms` is wall time in `feed_audio` + `pull_video` over pictures decoded. It holds sound decode, reads,
   conversion and any time another task or the host took. It leaves out painting the bar and presenting.
   Run22 shows the flaw: its slowness was a spin put in the player's code, and it was labelled "the machine". In the same
   run the ref leg, same codec and size, took c_ms=15 of a 33 ms frame.
   The spec forbids UNSHOWN and the kernel says FAIL, so the lane is red either way; only the label misleads. Condition 3.

2. The 1 ms sleep. No starvation found.
   `sleep_ms` blocks the task in the kernel scheduler (K/arch/x86_64/syscall.rs `sys_sleep_ms`), so it is not a spin. The
   wait is 1 ms when no picture is waiting: while behind, and once after each picture shown. The core is then busy because
   the decoder needs it. The sound is fed every pass, so the 200 ms ring empties only if one packet takes about that
   long. Runs 22 and 23 had 0 underruns on the kernel's line.

3. "A picture at least every 250 ms, even if late."
   - Order: safe. The late rule needs pts >= last shown + 250, and decoders hand pictures out in presentation order. Only
     a file whose own timestamps run backwards could show one out of order, as before.
   - Sync: this is the cost of my advice. Nothing bounds how late the pictures get. In run22 they ran 1401 ms late on
     average and 2408 ms at worst, on a 2744 ms film. On a long film a slow decoder falls further behind for as long as it
     plays, and the pictures then run on after the sound ends.
   - The floor does not judge lateness. A film on time for its first half and seconds late after that could pass all three
     figures. Condition 1.
   - In run23 the mean lateness is 55 ms (18 in run20) and the worst 84. Sound that far ahead is near where people start to
     notice (about 45 ms by ITU-R BT.1359, from memory). It comes with the loaded guest, not with the rule: the largest gap
     was 167 ms, so the 250 ms rule never applied.

4. K/striaapp.rs:126. Right and harmless: the fields fall inside the 120 bytes the reader keeps. Two notes:
   - it repeats the program's 500 and 10, so the numbers now live in two places;
   - if only those tests failed, the reason printed would be `no-frame`. Say `floor` there.

5. The UNSHOWN word: the smallest change. K/serial_line.rs `verdict_tail`, last line:
   `if rest.starts_with("PASS") || rest.starts_with("FAIL") || rest.starts_with("SKIP") || rest.starts_with("UNSHOWN") { Some(rest) } else { None }`
   and add UNSHOWN to its comment. Then K/striaapp.rs:
   `why(if t.starts_with("UNSHOWN") { "program-said-unshown" } else if !t.starts_with("PASS") { "program-said-fail" } else { "floor" });`
   The verdict stays FAIL. serial_line.rs is shared, but no kernel line ends `-> UNSHOWN` today, so no other reader moves.
   It fixes more than a label: in run22 the reader took another line's `PASS` as Stria's tail, because the UNSHOWN line
   was never pinned. It was red only because that stray tail had no `frames=`.

6. Is the decoder at the edge, and will real hardware hold?
   The film is TEST.WEBM: 320x240 VP8, 82 pictures in 2744 ms (29.9 a second), 0.64 Mb/s, Vorbis stereo at 44.1 kHz.
   Known:
   - In this guest, yes, at the edge. 82 x 32 ms = 2.6 s of work in a 2.7 s film, before any present.
   - The guest is emulated: the x86 lane runs qemu64 with no accelerator named (unaos/arroyo:10469). The builder's load
     was 6 to 8 even with no other QEMU. The decoder alone is about 14 ms (c_ms); I cannot split the other 18.
   - On metal this film held. rMBP flight 36: `frames=81 audio=ok drift_ms=2 late_max_ms=27 dropped=1`, and again with
     drift_ms=3; the sound closed with 0 underruns (docs/dev/evidence/rmbp-0915/flight36/). That was the older player, with
     the file held in memory. Flight 37 showed 82 of 82, but with no sound and on the wall clock.
   Only a quiet run can tell:
   - whether the merged cores cost more per picture than before: 049159467 and this tip back to back.
   Only metal can tell:
   - that THIS tip holds there, with the read-at reader and the merged cores;
   - anything larger. 1280x720 is 12 times these pixels, 1920x1080 is 27 times. Nothing I read measures them in STRIA.ELF.
   - the Pi and the Orin: aarch64 is not shown at all.
   The end line now carries the figure needed: read `film_cost_ms` on the rMBP for this film, then for a 720p one.

## Conditions the builder can carry without a new decision

1. Bound the lateness. Floor: `late_max_ms` over 500 is not a PASS; treat it like the ratio (reason `late`). Then, or as a
   QUEUE row if not in this cut: when the picture is more than 1 s behind the clock, seek the picture's demuxer to the last
   keyframe at or before the clock, if that is ahead of the cursor, and reset the decoder.
2. Count pictures that fail to decode. In `pull_packet` the `Err` arm raises `errs` only: not `seen_ms`, not `dropped`. A
   film whose last 80 % does not decode ends PASS with a small gap. Set `seen_ms` to the packet's pts there (from `skip`
   on), count errors in `film_shown`'s total, and print `errs`.
3. Make UNSHOWN honest: allow it only when the decoder alone misses the frame time. In the self-test, `end()` has the ref
   leg's c: if c <= the film's frame time, the film is FAIL `pace`, not UNSHOWN. Print the film's cost in two parts,
   pictures and sound. Run22's mutation should then read FAIL.
4. Make the two changes of question 5 and close QUEUE STRIAUNSHOWNWORD.
5. runs-cut1.txt, run21: note that the kernel's line said 42 underruns while the end line said 0.
6. Add the flight 36 figures to STRIALIVEPACE, so nobody reads the QEMU figures as the hardware's.

## Not checked

- No build, no run. The fixes above are by reading.
- Whether stripped.rs or the ONEFACE gate was run at this tip.
- The UNSHOWN, `pace` and `read-fault` ends on an unmutated player; the builder lists them as unrun.
- aarch64: its sleep verb is described in the source as a cooperative yield under QEMU, so question 2 is answered for x86.
- Time lost to the host in run23, beyond the recorded load.
