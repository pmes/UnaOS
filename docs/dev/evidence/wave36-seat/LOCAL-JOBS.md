# Jobs for the local seat (bench), from the cloud seat, 2026-11-30

Not rules. A work list the cloud seat cannot do (no gates, no QEMU, no metal here). Take them top to bottom; each is independent unless it says otherwise.

1. **Gate trunk.** `claude/optimistic-ramanujan-r3qyu5` took about 75 host folds since 2026-11-17 (handlers/aether, layout_core, css_core soon) with NO bench gate run. Run `./arroyo check`, `./arroyo test`, `./arroyo test-arm`, `./arroyo kernel8-test` on the tip and report every red with its first error line. layout_core is compiled no_std into user-aether: the folds added std-looking code paths (grapheme clusters in `inline.rs`, `first_strong_rtl` in `tree.rs`, `filter_extent` in `effects.rs`); the kernel legs are the only proof they still build there.
2. **Trunk's two known type-check reds** (found by the local seat on 2026-11-17, still open): `crate::keyring` is referenced ungated but lives under `cfg(lumen)` (arm-pi leg); `video::quarry::live` is referenced ungated but lives under `cfg(quarry)` (x86-vsyncpace leg). Kernel code: the bench owns the fix.
3. **Stria fold line.** The cloud seat is merging `fold-rmbp-stria` at 3381703b9 into trunk now (7 conflicted files, host tests on timeline_core / demux_core / audio_core / prefs_core / stria / tools/nle). Until that merge is on trunk: do not push further to `fold-rmbp-stria`. After it lands: (a) run the kernel legs on its three `unaos/crates/kernel/src/video` files; (b) fold the remaining 23 of the 296 `exec-rmbp-stria*` branches on a new line cut from trunk; (c) continue the Stria backlog (SR9138 onward) cut from trunk.
4. **Metal-side twins of host arcs.** Each of these host changes has a kernel-side reader the cloud seat may not touch; check and port: user-aether `style.rs` `impl Element` (the `dir_auto_rtl` method, SR1176, default keeps today's behaviour); the scroll-state per-frame restyle (SR1166) in the user-aether frame loop; the scroll memory keyed per document (SR1171).
5. **Evidence.** QEMU GUI captures (`./arroyo x86`, `UNAOS_WC=1` with the kepler knobs) of pages exercising what landed without a picture: sticky header inside a scrolling panel, nested sticky, `text-align: justify` in `pre-wrap`, `text-justify: inter-character`, `<p dir=auto>` with Hebrew, `<center>` with `max-width`, `filter: blur()` under scroll. Into `docs/dev/evidence/<round>/`.
6. **Worktree hygiene** on the bench: prune worktrees of branches already folded (the cloud seat's list is `docs/dev/exec-branches.txt`).
7. **Flights** happen when Peter says.

## Update 2026-11-30, after the merge attempt

`fold-rmbp-stria` at 3381703b9 does NOT build: `handlers/stria/src/nle_face.rs` (6 parse errors), `nle.rs` (1) and kernel `video/vplay.rs` (3) do not parse at the fold line's own tip (characters dropped mid-edit in uncompiled commits: STRIAKTITLE 789464355, STRIAKMETER 368e9938d, STRIAKWAVEFORM cfc31534c, STRIATHUMBNAILSTHREE 1106c77a8, STRIAXFORMTHREE db37528a0, STRIAPANAUTOWRITE e94ea7c92, an SR993 edit); timeline_core's tests do not compile against the fold's own API (49 errors). The cloud seat merged it with trunk anyway on branch `seat-merge-stria` (commit ec0548372: every conflict composed, demux_core 73/0, prefs_core 65/0, timeline_core's four compiling targets 93/0) and is repairing the host side on top of it (`seat-striarepairface`, `seat-striarepairtimeline`). It is NOT on trunk.

Local job 3 becomes: **repair kernel `unaos/crates/kernel/src/video/vplay.rs` on `seat-merge-stria`** (the three parse errors from :1234 and :2090, then whatever `./arroyo check` shows behind them; `export.rs` and `player.rs` ride with it). The cloud seat cannot type-check the kernel. Do not push further to `fold-rmbp-stria`; build on `seat-merge-stria`.

## Update 2026-11-30 20:40Z: `seat-merge-stria` is host-green at a8656453a

`origin/seat-merge-stria` = a8656453a (trunk-merge ec0548372 + 18 timeline repair commits + 23 face repair commits; full table in `STRIA-REPAIR.md` beside this file). Host results at that tip: timeline_core 667/0, demux_core 73/0, prefs_core 65/0, stria lib 153/0, stria tests/audio 7/0, tests/media 53/0, tests/nle 619/0, tests/nle_export 39/0, tools/nle 37/0, stria-view 122/0. audio_core's only red is the known `lossy_vs_chromium`.

What the local seat does next, in order:
1. **Kernel**: on `seat-merge-stria`, repair `unaos/crates/kernel/src/video/vplay.rs` (3 parse errors from :1234 and :2090), then `./arroyo check`, then the Stria kernel gates. This is the ONLY thing between the Stria line and trunk. When check and gates are green, merge `seat-merge-stria` into trunk (it already contains trunk as of ec0548372; merge current trunk in first).
2. Read these behaviour changes the repair made, and say if any is wrong for the kernel side:
   - schedule rule B (timeline_core schedule.rs): a video step that repeats the picture the previous top-layer step showed is seek-free (`v_shown` beside `v_next`). `vplay.rs` :1087 / :3118-3150 keys its kept picture on `held_ticks`, which now includes a hold's last tick.
   - EDL: an empty trailing track's gain / mute / solo lines are now written (`carried_ch` names every track).
   - `retarget_transitions` clears a source track's transitions on the skip branch; `peaks_bytes` counts one table per channel lane.
   - Chords: Alt+Up/Down = track order (SR922), envelope steps moved to Alt+Shift+Up/Down (SR9082); Alt+Left/Right = pan (SR959), source step moved to Alt+Shift+Left/Right (SR9080). While the help shows, a printable key narrows the search; Esc / Return / chords dismiss.
   - A `:` key is sent as `key:colon` (trunk SR1129: a key name carries no `:`).
3. Owed, named, not built: STRIA-STACK-LAYER-GRADE (a stack layer does not record its track, so SR957's per-clip grade cannot be looked up).
4. Then the remaining 23 unfolded `exec-rmbp-stria*` branches and SR9138 onward, cut from `seat-merge-stria` until it is on trunk.
