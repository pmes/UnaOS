REVIEW: PASS WITH CONDITIONS

exec-striahome, `924cffdd7..b5d2208f1` (code tip ad6a93755). Read by sha; no build, no QEMU. US = unaos/crates/user-stria/src, TC = unaos/libs/media/timeline_core/src/render.

BLOCKERS: none. No memory fault, no picture from another clip, no words in a decoder's or an exported buffer. One wrong output (a false "too slow" after seeking) is condition 1.

CONDITIONS 1-4 OF THE LAST REVIEW: carried
- 1: main.rs:853 is strict only when `ARMED`; `errs=` and `lost` unchanged.
- 2: run26 log: `FAIL film_reason=pace film_shown=12/82 late_max_ms=2824 c_ms=16`, STRIAAPP program-said-fail. run27 log: PASS as you quoted, kernel underruns=0. Both ran at 6d4223a14 (docs over ad6a93755). The kernel check is now stamped with the tree: b5d2208f1, dirty=0, x86-image rc=0, arm-pi-image rc=0.
- 3 and 4: the rows are in QUEUE; two were built instead.

(2a) THE EDIT GOES ON (2c66a8caa)
- Stale memory: no. `held` is an `Rc<Planes>` of owned plane copies (US/media.rs `from_ref`), not a view into the decoder.
- Another clip's picture: no. `held` lives in the `VRun` and starts as `None` at every `open_video`; a run is one source. A run that continues over a cut in the same source shows that source's last decoded picture.
- Time order: with H.264 reordering, a damaged packet's time can be ahead of pictures that come after it. TC/video.rs `show` handles times that go back (decoded unseen, then held), so the result is a hold of a few pictures, not a stop.
- Self-test numbers: the tap hashes the renderer's RGBA; a clean reel never reaches `hold`; run27 has 20/20, 12/12, `live_hash=same`. With damage the self-test does fail, but its reason will be `pics`: `res.fail("pics")` comes before the `damaged` check and the first reason is kept.
- Extra picture: admitted before it is allocated. `sums` adds `runs * pic` to `outside` under a fitted raster. With no fitted raster, `held` is the same `Rc` the core already counts as `peeked` or `last`. The grey picture is made once per run.
- Sound, "silent to the end of the clip": too much as a rule, but rare. In audio_core, AAC, MP3, Opus and Vorbis conceal or skip one bad packet and never reach this arm for it. What reaches it: Opus when concealing also fails, a PCM unit that cannot be cut out, an MP3 file cut short, and a block with too few channels or frames. Better rule: condition 2.
- Pictures that never decode: grey (or one still picture) to the end, and the window says nothing. It should say so: condition 3.

(2b) THE SLOW SENTENCE AND THE STOP SENTENCE (ad6a93755, 2c66a8caa)
- Buffer: `caption` writes only to `win.fb`, the window's back buffer. The film's pictures are copied there from `pend`, the edit's from `canvas`; neither the decoder nor the renderer reads `win.fb`. No reference frame is touched.
- Export: STRIA.ELF has no export road; its only writes are the serial line and the sound stream. A screenshot of the window shows the words, as it shows the bar. That is right.
- Self-test: `armed.is_none()` guards the slow sentence.
- Lateness ignored for 2 s: right. But only lateness is ignored; the RATIO is not. After a seek, `pull_packet` counts every picture passed while catching up as `dropped`, and shows about one in 250 ms. `shown` and `dropped` are never reset. A person who seeks several times, or opens a film and seeks near its end (where one picture is enough to judge), can be told a good computer is too slow. Condition 1.
- 60 pictures, and damaged pictures left out: right.
- Edits say nothing when slow: acceptable, but the open work is inside a row marked DONE. Condition 5.
- The five stop reasons are plain, and true for the roads that print them: Demux (packet or sound read), Decode (only opening or seeking a clip's sound, so "could not be opened" is right), Short, Room, and the rest. One rare exception: if H.264's last drain fails, the pictures still waiting are lost and the edit may stop with "a clip runs past the end of its file". Not worth code now.

CONDITIONS
1. BEFORE LANDING. Judge the ratio only on pictures after the settle time. In `Session` add `base: (u64, u64)`. Make `too_slow` take `&mut self` and begin with: if `now_ms() - self.since <= SLOW_SETTLE_MS`, set `self.base = (self.shown, self.dropped)` and return `self.behind`. After that use `shown - base.0` and `dropped - base.1` for both the count and the ratio. Call it on every pass, before the `win.visible()` test, so a hidden window does not keep an old base.
2. BEFORE LANDING, small. In `ARun::read`:
   - On an `Err` that is not `Io`: count it, hand silence as long as the last good block (1024 frames if none yet), keep `src`, and try the next block on the next read. After 8 errors in a row, silence to the clip's end as now. The limit is needed because the PCM reader does not move past a unit that fails.
   - On a `short` block: count it and hand the block already built, with zeros where samples are missing. Do not drop the source.
   - If you prefer not to change it now, a QUEUE row is acceptable; the present rule is safe.
3. BEFORE LANDING, small. When an edit ends with `damaged > 0`, set `self.say` in the end block of `Player::tick`: "Parts of this edit are damaged and could not be shown or heard." main.rs already draws `say` over the last picture. QUEUE the same words during play, for an edit that is grey from its start.
4. BEFORE LANDING, two x86 runs at the final code tip.
   RED, one image with two mutations:
   - US/edl/source.rs `VRun::pull`: cut the payload of the run's 5th packet to 2 bytes before `decode_pic`.
   - US/main.rs: run26's 40 ms per packet.
   Type three commands, each after the one before has ended:
   - `tests stria`. Expect `:: STRIA: edl decode error half=picture src_ms=<n> vp8: ...`, NO `:: STRIA: edl stop`, and an end line with `edl=FAIL` and `edl_pics` under 20/20.
   - `bg /apps/STRIA.ELF /system/test-f/STRIAEDL.EDL` (an ordinary edit). Expect `:: STRIA: edl end ... damaged=<1 or more> ...` and condition 3's sentence on the window.
   - `bg /apps/STRIA.ELF` (no path: the sample film, not the self-test). Expect one `:: STRIA: slow frames=<s>/<n> late_max_ms=<n> ::`, then `:: STRIA: end -> FAIL reason=pace`, and the slow sentence on the window.
   Take a QEMU screen dump of the last two windows and keep them with the evidence. Use the boot path (`/boot/system/...`) if the root is UnaFS.
   CLEAN: `tests stria` PASS, then `bg /apps/STRIA.ELF` with no `:: STRIA: slow` line. During that play press Right and Left a few times; still no slow line. If the host is too loaded for the film to PASS, the second half says nothing: run it again.
5. Records. STRIAEDLBADPKT and STRIASLOWWORDS are marked DONE and "NOT RUN": mark them done after condition 4. Give "an edit that drops pictures says nothing" its own open row.
6. Optional. In US/selftest.rs move the first `damaged.count()` check above the `pics` check, so the reason says `decode`.

MAY BE QUEUED (not needed before landing)
- The stop sentence for a read fault, no memory, a short clip; sound damaged past concealing; a damaged packet under a fitted raster (the self-test's edit has none, so the extra admitted picture is not exercised); H.264 reordering with damage; the STRIAUNRUNENDS list; aarch64.
- Not from this range: container Vorbis drops a bad packet's time (audio_core container.rs:312-314), so an edit's sound runs a little early after it until the next seek or cut.

WHAT I DID NOT CHECK
- No run or build by me; run figures are from the builder's logs. Neither new behaviour has been seen by anyone.
- The three command lines were not tried. Read: `bg <path> a b` passes its arguments (kernel shell.rs `bg_program`), and the app-trust gate there may refuse or ask first. A 2-byte VP8 packet is `Truncated` (vp8_core decoder.rs:118 `parse_tag`), so the mutation gives an error.
- How the words look on the window; metal.
