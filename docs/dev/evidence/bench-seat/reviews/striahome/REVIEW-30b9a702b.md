REVIEW: FAIL

Round 2 of exec-striahome, tip 30b9a702b. I read by sha only: `git diff 01e6ca631..30b9a702b` over user-stria, builder, arroyo and scripts; the merge ad18cfd3b with `--cc`; the cloud's channel-map page and the core's `project_channels`; and the run15 and run16 logs with awk. I ran nothing.

B1 and B2 from round 1 are closed at every site I named (one leftover exit is condition A). Conditions 1-10 are done. Two new blockers came in with this round. Each is a one-line fix.

NEW BLOCKERS

B3. A 5.1-only edit plays without its centre channel (wrong output).
- Where: edl/play.rs. The `Options` literal (`channels: None`) and `AudioOut::write` ("a wider one gives its first two").
- What the core does: with `channels: None`, a range whose reels all share one count keeps that count. This is timeline_core render.rs:695-708 `project_channels`: "lo == hi => hi", "today's rule, any count".
- So an edit whose reels are all 5.1 renders 6 channels. AudioOut writes only FL and FR. The centre (dialogue), LFE and surrounds are dropped.
- What the cloud's page says (docs/dev/evidence/wave36-seat/striachmap/bench-audiorun-channels.md and design.md:23-27, :51): the RENDER CORE maps every reel into the project's count. 5.1 to stereo is ITU-R BS.775. Every sink is mono or stereo. The way to ask for that is `Options.channels = Some(1|2)` (render.rs:695-697).
- Answer to your question: dropping channels 3+ in the app is not what the page asks for. The renderer's map should produce the stereo, and the app does not ask it to.
- Before this round the same edit failed to open the 6-channel device, so it played silent. Now it plays FL and FR only.
- Fix: `Options { …, channels: Some(OUT_CH as u16) }` in Player::open. That one Options value also reaches `renderer()`, restarts and the self-test's offline leg. The fixture is stereo, so its hashes do not move. AudioOut's mono duplication then never runs; it is harmless and can stay.

B4. The room leg no longer tests the edit's admission (a test that lost its subject).
- C4 (condition 4) added a per-reel check in `Reels::load`. The room leg calls `open_edl(win, path, Some(4096), None)` with `given = None`, so the reel's 256 KiB class is refused at load, before `sums` and the `budget::admit(need, room)` at play.rs:246.
- run16 shows it: `-> REFUSED reason=over-room reel=STRIAREL need_kib=256 room_kib=4`. run15 said `reason=over-room need_kib=6666` (the edit's own sum).
- selftest.rs accepts any reason starting `over-room`, and x86-stria.spec requires only `REFUSED reason=over-room`.
- So a build whose Player::open admission is deleted or broken still prints `edl_room=shown`. The dims leg does not cover this: it calls `sums` directly, not Player::open.
- Fix, either of:
  - Pass the self-test's reel as `given` (the reel is still open at that point; it is dropped later). Then load admits nothing and the refusal must come from the edit's sum.
  - Or set the override between the reel's class and `need` (e.g. 1 MiB).
- Then require that the reason does NOT contain `reel=`, both in the selftest and in the spec REQUIRE.

ROUND-1 BLOCKERS: B1 AND B2 CLOSED, EXCEPT CONDITION A

B1, site by site at the tip:
- budget.rs:62-82: `class` saturates; `class_checked`, `mul`, `add`; DIM_MAX is 16384.
- media.rs:143-157: `pic_cost` is fully checked and gives `usize::MAX` on overflow.
- edl/play.rs:106-149: `sums` / `sums_raw`. Every product and sum is checked. DIM_MAX is applied to each video track, the programme size and the raster. `files` uses try_fold with checked adds. `budget_b` uses saturating_sub; I read its no-underflow argument and it holds.
- main.rs:442-454: DIM_MAX, then checked mul and add with `unwrap_or(MAX)`. :416 saturating_add.
- source.rs:179-184: DIM_MAX on the reel's video track, after both the read path and the `given` path.
- No other unchecked product left on a path a file controls:
  - `Planes::grey` and the title card are bounded by DIM_MAX, and admission refuses their worst case.
  - ARun's `n*ch` is bounded by what the codec hands out.
  - The remaining file-sized allocations end in a named oom, not a wrap or an unnamed panic: `Sound::new`'s `2048*step*ch` (queued STRIASOUNDALLOC) and the decoders' bitstream dimensions (queued STRIADECDIMS). heap.rs:166 now notes the oom (condition 1).
- The dims leg (selftest.rs:166-190) can go red. If `sums` loses the cap, `capped` is false. If `sums_raw` wraps instead of returning None, `raw` is false. On its input both the `dec_state` product and `2*runs*pic` (pic_cost = MAX) overflow.
  - Its reach: it tests the arithmetic functions, not that Player::open, main.rs and source.rs call them. After the B4 fix the room leg covers the Player::open call.

B2 (sys.rs:110-155): every exit of the PATH_READ loop now gives Err or the full file.
- A refusal is Err at once, and only EIO, EBUSY or EAGAIN are retried.
- A short chunk reads on from where it stopped.
- EOF before the stat size gives Err(EIO).
- One exit still returns a short file as Ok (condition A).

CONDITIONS FROM ROUND 1, EACH CHECKED
1. heap.rs:166 and :198 call `note_oom` when the size is over the top class. Both calls are outside the lock (`usage()` takes it, and is called before `with`). The panic handler prints `end -> FAIL edl_reason=panic` when ARMED. Done.
2. budget.rs `room()` on aarch64 is now min(cap − live, cap − (brk − brk0)). Done.
3. main.rs admits `class(len)+SIDE` before the probe, so sound-only and audio-only files are admitted. Done.
4. `Reels::load` admits each reel's class against the room, summed, before reading it. Done, but it caused B4.
5. `.get(c)` / `.get(i)` now turn a short block into Error::Decode. Done.
6. (a) and (b) are tagged STRIAHOME-PCMF32 and STRIAHOME-SRCINDEX, with QUEUE rows STRIAPCMF32 and STRIASRCINDEX. (c) media.rs now uses budget::class. TOI16 is gone (the core's pub `to_i16`). Done.
7. Both comments are in place, and the builder test asserts rows 003/004. Done.
8. test-arm now warns when a fixture file is absent. x86-stria.spec REQUIREs `edl=PASS`. Done. The spec is NOT wired into arroyo; that is queued as STRIAHOME-LANE.
9. The live leg now reports `live_late_ms` (min/max), and does not judge it. Done.
10. Both `now_ms` subtractions use saturating_sub, and read retries are limited to EIO/EBUSY/EAGAIN. Done.
11. Queued: STRIASOUNDALLOC, STRIADECDIMS, X86ROOMBOUND. Also queued: LEAKKATNOSCHED (item 9) and STRIARENDERGUARD.

NEW CONDITIONS (the builder can carry these without a new decision)
A. sys.rs `read_open`, the ENOSYS fallback for kernels without PATH_READ, still returns `Ok` with a short file when SYS_READ returns <0 or try_reserve fails. When `stat_size` gave an exact size, pass it in and return Err if fewer bytes arrive; return Err on k<0.
B. Run16 pacing (edl_live=4/4, live_late_ms=-10/267, against round 2's 7/7). The code does not point to a pacing regression from this round's fixes. My read is machine load, but run16 alone cannot rule out the merged core's sound-path cost. Repeat the x86 lane twice and record shown, dropped and c_ms in runs-cut1.txt; if the merged core's cost is the cause, the shown count stays low at an unchanged c_ms. Evidence:
   - None of the round's fixes is on the per-tick path: per-reel admission and the retries run only at open, `sums` only once.
   - The per-tick changes are small: AudioOut's second `gained` pass and Vec for the tap (taken only under the self-test), the `at_ms` push and the channel loop.
   - The merged core changed its sound path (sound.rs +87, the channel map) and added a `takes_planes()` check per video step (default false). I did not measure their cost.
   - run16's `c_ms=15` against run15's `c_ms=11` is the strongest evidence. c_ms comes from the ref leg, whose code is the same in both runs apart from `to_i16`, which moved into the core with the same formula. So that machine was about 36% slower in run16.
   - The film leg points the other way (frames 37 vs 31).
   - The shown count is reported, not judged.

KERNEL AND GUARDED FILES
- `git diff ad18cfd3b^2 30b9a702b` touches unaos/crates/kernel/src/video/player.rs and vplay.rs.
- Both differences are already in e4632af20^1 (3d1312b3c), the striahome base. Trunk commits made them: aa5dcc04a, 3d50cc4ed, 4d05e3395, a71820aa2, 82aba3f20 and others in `git log 3b85b8414..e4632af20^1`.
- `git diff e4632af20 30b9a702b -- unaos/crates/kernel` is empty, and `git diff ad18cfd3b 30b9a702b` over kernel, una-abi and audio_core is empty.
- Neither the cut nor the merge resolution carries a kernel or guarded-file change. The difference from the cloud's side is the branch's own trunk base, which predates the cut.
- The merge's `--cc` shows conflict resolutions only in docs/dev/LEDGER.md and docs/dev/blueprint/handlers.md (SR1386 renumbered to SR10270), as its message says.
- No change to keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs or audio_core comes from the cut, the cloud side or the merge.

NOT CHECKED
- I did not build or run anything.
- The merged core's sound-path cost; nothing measured.
- aarch64 is still unrun.
- Whether audio_core's 5.1 decoders hand WAVE order to the core's BS.775 map (the cloud's claim, design.md:54).
- The x86-stria.spec regexes, replayed against run16.
- Docs commit 30b9a702b beyond the one comment.
