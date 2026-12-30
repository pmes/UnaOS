REVIEW: FAIL

Both blockers are small mechanical fixes. Everything else is conditions. I read the shas only; copies of the files at 01e6ca631 are in /home/pmes/src/github.com/pmes/exec/scratch/reviews/striahome/.

BLOCKERS

B1. A crafted media file can get past admission and then panic Stria, and the person sees no sentence.
- Release builds have overflow-checks off (user-stria Cargo.toml [profile.release]).
- Matroska PixelWidth/PixelHeight are any u32 (demux_core mkv.rs:331-332).
- The admission sums use plain `*`, `+` and `next_power_of_two`, so they wrap:
  - edl/play.rs:148 `w*h*bytes_per_px`, :155-156 and :162-163 `4*pw*ph`, `2*runs*pic`, `4*c`, :166 `need`, :173 `budget_b`
  - media.rs:156 `pic_cost`
  - budget.rs:65 `class`
  - main.rs:434 (the film's `need`)
- A worked case: track 2^31 x 3·2^30 with a codec Stria has no decoder for (bytes_per_px 8, so it stands in grey), in an EDL that has a dissolve (runs=4).
  - `dec_state` wraps to 0, `8*pic` to a few bytes and `4*c` to 0, so `need` is about files+SIDE and the open is admitted.
  - `budget_b` underflows to a huge budget.
  - Renderer::new, or `Planes::grey` (media.rs:162-164, reached from source.rs:227), then allocates from the real sizes. That ends in a capacity-overflow or alloc-failure panic: `:: STRIA: panic ::`, exit 3.
- The fix: do all admission arithmetic with checked_mul / checked_add / checked_next_power_of_two. Refuse by name (`over-room`, or `size-unsupported`) on overflow, or when either track dimension is above a stated cap (e.g. 16384). Apply the same at main.rs:434.

B2. `sys::read_file` (sys.rs:135-149) still returns a short file as `Ok`. That is lost output.
- After 8 failed retries with n>0 it does `break`, then `truncate(n)`, then `Ok(v)`.
- Any short chunk (`r < step`) before `size` also breaks out silently.
- C6's own message says this was the bug ("a mid-file refusal truncated the file silently"). The retries narrow it but do not close it. A reel past PATH_IO_MAX can demux shorter and play a shorter edit with no sentence.
- The fix: once `size` is known from stat, `n < size` after the loop is `Err(r)` (or `Err(EIO)`), never `Ok`.

CONDITIONS (the builder can carry these without a new decision)

1. Bound the panics the heap does not name.
   - heap.rs:166: an allocation over the 32 MiB class (`class_of` None) returns null without `note_oom`, so the panic handler prints plain `:: STRIA: panic ::`. Call `note_oom(l.size(), live)` there.
   - main.rs panic handler, non-oom path: when `selftest::ARMED` is set, also print `:: STRIA: end -> FAIL edl=FAIL edl_reason=panic ::`. Without it the kernel waits its full 45 s.
2. aarch64 room. `budget::room()` (budget.rs:98-101) is cap minus LIVE bytes, but `Sbrk::grow` (heap.rs:47-51) enforces the cap on BREAK growth. Freed blocks in other size classes and abandoned region tails count against the break but not against `room()`. So an open can be admitted and then end in the oom exit. On aarch64, compute room as `cap - (brk - brk0)` (plus nothing for the free lists), or the minimum of the two.
3. One budget rule for every open. The sound-only branch of `Session::open` (main.rs:420-428) and an audio-only container never call `budget::admit`. Admit `class(len) + SIDE` there too.
4. Reels are read before admission. `Reels::load` reads every reel whole before `admit` (source.rs:150, play.rs:130-167). Admit each reel's `class(stat size)` against the room before reading it, so a multi-reel EDL is refused by name rather than meeting x86's APPFAULT kill or an oom.
5. Bounds in `ARun::read` (source.rs:303). `p.flt[c][i]` / `p.int[c][i]` index `ch` channels taken at load time. A stream whose block has fewer channels panics. Use `.get(c)` and return `Error::Decode` instead.
6. Duplicated behaviour: tag each copy like STRIAHOME-TOI16 and queue its removal into the core.
   - (a) source.rs:297-305 re-implements audio_core `Pcm::get_f32` (audio_core lib.rs:181, private). It already differs (`bits.max(1)`).
   - (b) source.rs:192-205, `SourceIndex::duration` / `keyframe_ns`, is a fourth copy, beside handlers/stria/src/nle.rs:278-299 and :1213 and kernel video/vplay.rs:940-953. The host copy already handles `demux.indexed()` (`load_at`); the ring-3 copy does not, so drift is already present.
   - (c) media.rs:123 `class` duplicates budget.rs:64 `class` in the same crate. Use budget::class.
7. Hand-kept fixture values. The EDL rows (builder/src/main.rs, the `STRIAEDL.EDL` text) and selftest.rs `A_RUNS` / `CUT_SRC` / `IN_SRC` are kept by hand in two places. Add a comment at each naming the other, or a builder unit assert on rows 003/004 (src 00:00:00:12-00:00:01:01 at 0-14, 00:00:01:09-00:00:01:15 at 14-20).
8. A lane can pass with the EDL legs never run. With the fixture files absent, `trigger()` returns None and the film-only end line can be PASS. arroyo's test-arm staging (arroyo:5356) skips the three files silently, unlike kernel8 / jetson, which warn. Add the warning there. The lane spec that judges STRIAHOME must REQUIRE `edl=PASS`, not only `-> PASS`.
9. Live A/V sync is not judged. The live leg checks that each shown picture is the right picture for its out_t, but not when it was shown: edl_live was 7/7 with 13 of 20 dropped. A clock running fast or slow passes. Report a lateness or drift figure per shown frame (as the film leg's `drift_ms`), even if it is reported only.
10. Small items.
    - selftest.rs:358 `(now_ms() - t_ref)` and :463 `now_ms() - t_live`: use saturating_sub (`now_ms` returns 0 on a refused GETINFO).
    - sys.rs:130 retries every negative code except ENOSYS, including ENOENT and EINVAL. Retry only EIO / EBUSY / EAGAIN, as `stat_size` does.
11. Pre-existing, outside the cut's diff, to queue.
    - media.rs:439 `Sound::new` allocates `2048*step*ch` from a file-controlled rate and channel count (a huge rate gives a huge step), so it panics on a crafted header.
    - The decoders allocate from bitstream dimensions, which are not the container dimensions that were admitted.
    - x86 `room()` is an upper bound over the APPFAULT ceiling. Until SYS_MEM_ROOM exists, an admitted open can still be killed with `[task] oom` and no sentence.

ANSWERS BY ITEM

1. What the selftest measures.
   - The picture `pick` is an independent re-implementation of the core's show rule (selftest.rs:149). The dissolve weight (j+1)/5 and the per-run sound spans are computed outside `edl::source`. These are what caught both mutations.
   - Invisible, because both sides share the code: decoding and the RGBA conversion (VDec::decode_pic + Planes::rgba_into + `tight`), vmix::mix_step, `render::samples` rounding, audio_core decoding, `to_i16` (a copy, so the same formula), and origin = min pts (the reference and source.rs compute it the same way).
   - The live leg's PCM is compared only with the offline hash. The mutA run shows a common shift is invisible there (`live_hash=same`); offline against the reference catches it.
   - The gain stage is exercised only at unity (gain 256).
   - The design accepts the shared decoder and converter (R2.7, "tolerance 0, same bits").
   - Expected values are computed at run time from the pinned reel (STRIAREL.WEBM = TEST.WEBM sha 834dbada…). There are no hard-coded hashes.
   - The C6 fixture change is not bending: the design's table was wrong. timeline_core lib.rs:799-810 `crossfade_of` pairs an audio cut with a video transition at the same `at` whose incoming and outgoing clips have the same sources. R4.3's cut at out 10 sits under a same-reel dissolve, so it is a crossfade by the core's NLE3b rule. Moving the cut to 14 keeps both runs unity and A/V-consistent: run 0 continues the outgoing handle, src 22..26, under the dissolve. The cost: the audio crossfade is no longer exercised.
2. The room leg cannot be skipped silently. The end line requires `refused && dim` (selftest.rs:514-529, else `fail("room")`, so FAIL). A build whose admission admits returns Ok, so refused=false and the line is FAIL. The only early exits before it set UNSHOWN or FAIL, and the kernel judges anything not starting with PASS as FAIL (striaapp.rs:126). `REFUSED` (main.rs:839) is printed only when `room.is_some()`, which happens only in the room leg.
3. The retries.
   - A retry reads the same offset into the same slice, so it cannot duplicate a chunk.
   - It can still return a short file as success (B2).
   - After 8 failures: if n==0, the person sees "Could not read it (code -5)" or "reel-read …". If n>0, they see either nothing (truncated Ok) or a later demux error.
   - Worst case per file: stat 720 ms plus one chunk 720 ms, plus 18 syscall times. Only one chunk is retried before the break, so the delay does not scale with file size. The UI stalls during it.
4. budget and heap.
   - `checked_add` in grow is correct.
   - `class` and the admission sums wrap (B1).
   - The 16 MiB cap counts break growth (condition 2).
   - On the fixture: brk peaked at 7784 KiB and need was 6666 KiB.
   - A film too large: a video film gets "frame-over-heap …" on the window. Sound-only gets no admission (condition 3).
   - The oom note is cleared inside the lock (heap.rs:174-176).
   - The panic handler does not allocate (StackLine).
   - An oom gives a wire line only; the window gets no sentence (exit 4 closes it).
5. Media and timing.
   - Unbounded or wrapping allocation from file sizes: B1, condition 11.
   - Indexing: condition 5.
   - origin_ns arithmetic is i64 adds of demuxer ns. In release they wrap rather than panic; ns_of and duration use i128.
   - With no audio device: SYS_AUDIO_OPEN refuses, `dead` is set, CountOut paces at wall time, clock=wall. A stream that never runs holds the picture 2 s (AUDIO_WAIT_MS) and then falls to wall time. Gaps are runs in the schedule, so the audio clock stays correct across them.
6. Duplicates beyond TOI16: condition 6 (a), (b), (c).
7. Build scripts.
   - builder/src/main.rs:862: the feats list goes to the kernel's `--features` (:1236-1237). Before this change an EMPTY knob compiled `tests-at-boot` IN while arroyo (:739, `[ -n ]`) said off.
   - The only empty-value caller is scripts/boot-leg.sh:56 (`UNAOS_TESTS_AT_BOOT=`). Its comment (:11) intends the metal path (OFF). So nothing relies on the old meaning, and boot-leg now gets the kernel it asked for. Its earlier PASSes were on a kernel with tests-at-boot compiled in.
   - Other uses (arroyo:77 `${…-1}`, :10276, :10566 `env -u`, :11973, :13159) read `:-`/`-n` or unset the knob, so they are unaffected.
   - arroyo:5353/:5356 `|| true` on mmd: a real mmd failure still surfaces at the following `mcopy … || return 2` into the same directory (APPS, system/doc, system/test-f). It hides no staging failure that matters.
8. `git diff --stat e4632af20..01e6ca631` lists no file under unaos/crates/kernel. No changed path matches player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs or audio_core.

ITEM 9
No: the refused spawn does not panic. The virt log (a64-virt2.serial.log) shows striaapp printing `spawn-refused … -> FAIL` cleanly, then WXAUDIT and HWREPORT running. The panic comes afterwards, inside a different kernel self-test (the preempt-off leak KAT): sched.rs:11503, which is `leaker.join()` in `leak_kat`, called from sched.rs:11363, hits the assertion at sched.rs:4193 "JoinHandle::join() must be called from a scheduled task". That fault should be queued: that test needs to SKIP when there is no scheduled-task context or EL1 core, as striaapp does. It is not a Stria fault, and nothing I read suggests a refused ring-3 spawn panics by itself.

NOT CHECKED
- I ran nothing and built nothing. The aarch64 behaviour is unrun anywhere.
- The merged render core's internals (render.rs, video.rs, sound.rs) beyond the `sound()`/`span`/`PcmSink` contract the cut relies on, and whether Renderer::new checks its own raster arithmetic.
- demux_core's validation of timebases and pts.
- Whether `SYS_WIN_PRESENT_ROWS` exists on aarch64.
- The pinned reel's frame facts and the x86 run logs beyond the end, REFUSED and edl-end lines (I read those with awk for run15, mutV and mutA).
- Whether the decoders bound their own bitstream dimensions.
- Docs commits 974840f69 / 01e6ca631 text beyond the design's R2.7.
