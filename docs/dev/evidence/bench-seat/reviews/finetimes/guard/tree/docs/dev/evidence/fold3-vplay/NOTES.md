# fold3-vplay — vplay.rs rebuilt on the Stria compile line (SR10217)

Branch `exec-fold3-vplay`, base bc930d641. One source file changed: `unaos/crates/kernel/src/video/vplay.rs`.
Scratch (method, scripts, per-step log, resolutions): `~/src/github.com/pmes/exec/scratch/vplayfix/`
(`replay.py`, `replay.log`, `res/`, `regions.md`, `judgements.md`, `audit.py`, `check2.log`).

## What was wrong (measured on bc930d641)

- `./arroyo check`: `GATE-BRACES: .../video/vplay.rs: {=1082 }=1075` (as the earlier reader measured).
- `rustfmt --check` (parse): mismatched closing delimiter at :1237 (the graded outgoing arm) and :2098 (the edit-note arm).
- History: vplay.rs on this line is a chain of cherry-picks, each naming its arc's own commit. All of those
  originals and their parents parse; the chain first stops parsing at 88b086487 (STRIAGRADENEXT, chain step 54).

## What was done

Steps 50..152 of the file's history were replayed from 075643fd1's file: each arc's own diff (its parent to itself)
3-way merged onto the rebuilt file, step by step; every step's output parsed (rustfmt, 0 errors, 103 steps). The nine
`fold:` repair commits were read, not replayed (they restore lone braces and tails the arcs' own text carries; 469ede736's
`drag_word` rename and 9064656bc's `else if live` are in the rebuild). The tail blocks were then put back in bc930d641's
order and blank lines matched, so `git diff bc930d641 -- vplay.rs` shows only repairs (79 insertions, 76 deletions).

An audit searched every code fragment each arc added (comments stripped, 12+ chars) in the rebuilt file: 27 not found,
each one superseded by a later arc's own diff or recomposed by a call below; none of the 27 is in bc930d641 either.

## Judgement calls (two arcs changed one statement)

- 60_3: STRIAKUNDOHIST HIST_ARMED reset placed after STRIAKROLL's roll-tool early return (the chain's order); a roll-tool key does not disarm the history jump.
- 64_1: STRIAKCROP removes the crop refusal; the title refusal (same line) and the grade comment kept.
- 64_4: graded outgoing arm = edl_graded(og, unpack(crop_rgb(..).unwrap_or(px.rgb()))) — crop first, then grade (STRIAKCROP crops "before the size policy", grade is on the source frame); the chain had lost one `)` here.
- 69_3: STRIAKMUTE flag_target and STRIAKTRACKGAIN edit_target both replaced the same `shown_clip` call; composed as `match verb { "mute" | "solo" => flag_target, _ => edit_target }`, the seat line's own form (6622c3d66); neither fn body changed.
- 69_4: edit notes in order size, track, audio (the chain's order).
- 69_5: shown_clip body: STRIAKMUTE's schedule::top kept (mute-aware) over STRIAKTRACKGAIN's top_clip(Video) refactor (mute-blind); the later LEDGER/HEAD keeps schedule::top. top_clip stays for the audio target.
- 72_1: STRIAKSPEED retires the SR829 rate refusal that STRIAKFREEZE had narrowed to rated_unheld; SPEED's speed_note line kept, the refusal dropped (SPEED plays every rated clip).
- 105_2/105_post: STRIAKGAINENV's edit_begin replaced begin_with on the press line and hard-coded shift=false / nosnap=false, dropping STRIAKMULTISEL's Shift, STRIAKSNAP's Option/snap default and STRIAKROLL's .rolled(); edit_begin takes shift and nosnap (as 6622c3d66 on the seat line) and the press line keeps .rolled and the Pan filter as a match guard.
- 120_2/120_post: STRIAKOPACITYDRAG (opacity point, then begin_with) and STRIAKGAINENV (begin_grab, then begin_with) both replaced the press's begin; composed opacity point first, then edit_begin; edit_begin_opacity now returns edit_begin's Result and takes shift / nosnap. Order between the two grabs is my pick (both arcs say only 'before begin_with').
- 121_4: STRIAKPANPOINT removes SR994's Pan-drag refusal; STRIAPANDRAGPT's PanPoint refusal is kept (PANPOINT's base had no PanPoint kind and its commit names only the Pan refusal).
- 129_3/129_post: STRIAKSEQRATEFACE's edit_word replaced the dispatch call that the jump arcs had made edit_verb_or_jump; edit_word's non-seqrate branch now returns edit_verb_or_jump(st, verb) instead of st.verb(verb).
- 134_1: STRIAKDRAGNOTES replaced drag_word's match with k.word(); timeline_core on this line names that fn DragKind::drag_word (fold 469ede736), so the body is k.drag_word(). The match arms other arcs added (Pan, Xfade, Source, GainEnv, PanPoint) live in timeline_core's drag_word now.
- 84_3: STRIAKTITLE retires the title refusal and its NLE-TITLE-KERNEL comment; the grade comment line kept.
- EDIT_KEYS length: the table holds 75 entries (the same 75 tuples as bc930d641); the per-step o+t-b sum and bc930d641 both said 69 (some arcs' bases miscounted); set to 75, the count the compiler reported. `(` and `)` are bound twice (STRIANUDGENEXT nudge- / nudge+ and STRIAKROLL roll- / roll+); left as is per the brief; the lookup (`find`) takes the first, nudge.
- 85_5 / 94_3 / 99_1 / 126_1: the band paint wrappers nest in bc930d641's order: help_over(band_meters(band_note_paint(paint_snap_badge(paint_drag(band_tc(view_stack(paint_in(..)))))))).
- 84_4 / 86_2: title_card before the held / rated decode; layer_refused_line before refuse_words' line (bc930d641's order for both).
- 140_3: STRIAKPANKEYS' edit_pan_target wraps the mute / gain target composition (unwrap_or_else).
- after the replay (final fixes, each named in a `fold3-vplay:` comment where code changed): STRIAKTARGET's `edit_target(path)` renamed `edit_target_key` (it collided with STRIAKTRACKGAIN's `edit_target`); UNDOHIST's `st.jump(verb)` written `st.undo_jump_word(verb)` (timeline_core's name on this line, as bc930d641 already had); seat_rev passes STRIAKSPEED's `q` to the six-argument seat (6622c3d66's form); kpeaks_new fills `chans` / `lod` (timeline_core's Peaks fields, 6622c3d66's form).
- rule used throughout: where two arcs insert at one point and the order is free, the earlier cherry-pick's text comes first, code before any trailing `//` comment, comments concatenated.

## Region table

| region (bc930d641 lines) | cause commit(s) | arcs composed | what is written now | unsure |
|---|---|---|---|---|
| :1050-1051 Reels init, two lines | 366fa084e STRIAKSPEED over 93d869ab3 STRIAKFREEZE | SPEED, FREEZE, TITLE, SEQ | one line: speed_note + Reels{titles, seqs}; the SR829 rate refusal (FREEZE-narrowed) gone as SPEED says | no |
| :1065-1068 title refusal + two schedule lines | d4b5b33e8/99cdee4e3 STRIAKTITLE over the crop/grade lines | TITLE, CROP, GRADENEXT, CLIPOFFMORE, STACKJOB | grade comment + one schedule line (end_playing, job_sched); title refusal gone (TITLE draws cards) | no |
| :1090, :1096, :1111, :1160 edl_run lines | char-level unions | CROP, FREEZE, STACK, XFORM, RATED | same statements, comment separators and operand order from the replay | no |
| :1236-1237 graded outgoing arm one `)` short | 265b4944b STRIAKCROP over 88b086487 STRIAGRADENEXT | GRADENEXT, CROP | `edl_graded(og, unpack(crop_rgb(..).unwrap_or(px.rgb())))` | no |
| :1456 Slot init | field order | PAN, METER, REVERSE, PANPOINT | same fields | no |
| :1851 / :1931 mod snd: a `}` pair and `true` | e40cab51f / folds | REVERSE, SPEED | seat_rev's body closed where its arc closes it | no |
| :1883 seat_rev calls the 6-arg seat with 5 | ee278ba33 STRIAKREVERSE (base before SPEED's `q`) | REVERSE, SPEED | passes `self.q.get(ri)..unwrap_or(0x1_0000)` (6622c3d66's form) | no |
| :1994 / :2012 EDIT_KEYS head and `f` row | count unions (bc930d641: 69) | 20+ key arcs | length 75: the table's 75 tuples, the same set as bc930d641 (o+t-b gave 69 like the chain; rustc E0308 named 75) | `(` / `)` bound twice (nudge, roll): left, listed |
| :2067 edit_verb or_else chain | char union | HELPTHREE, MARKERJUMP | unchanged meaning | no |
| :2079 edit_key head | STRIAKTARGET | ROLL, UNDOHIST, HELPTHREE, SHUTTLE, INSERTALL, TARGET | same statements; `edit_target_key` (see rename) | no |
| :2088 `flag_targetedit_target(.., verb)` | 0086da286 STRIAKTRACKGAIN over 93d869ab3 STRIAKMUTE | MUTE, TRACKGAIN, PANKEYS, CLIPON | `edit_pan_target(..).unwrap_or_else(\|\| match verb { "mute" \| "solo" => flag_target, _ => edit_target }).or_else(clip-off)` | the match is 6622c3d66's form |
| :2096-2098 the edit-note arm mash | 6fcbb557b STRIATRANSITIONKERNEL onward | TRACKADD, TRACKGAIN, TRANSITIONKERNEL, OPACITY, SEQRATEFACE, PANKEYS, TRACKLOCK, CLIPLABEL, KCUTJUMP/MARKERJUMP | `match edit_word(st, verb, path)` and one arm `{ dur; size; track; audio; opacity; pan; lock; label }` notes, each with its own args | note order (each prints one line) |
| :2124 edit_close | char union | ROLL, UNDOHIST, HELPTHREE, THUMBS, SHUTTLE, METER | same stores | no |
| :2151 band paint | wraps | TC, THUMBS, HELPTHREE, METER, INSERTALL, SNAPSHOW, STACKPAINT | help_over(band_meters(band_note_paint(paint_snap_badge(paint_drag(band_tc(view_stack(paint_in)))))) | no |
| :2211 a `}` | union | — | restored | no |
| :2420-2421 drag_word: old match arms + `k.drag_word()` | ec6dd44e2 STRIAKDRAGNOTES, fold 469ede736 rename | DRAGNOTES and the arm arcs | `k.drag_word()` only (the arms live in timeline_core) | no |
| :2434-2435 press line: `f64crate`, `stROLL_TOOL`, two begin lines | 01adf1364 STRIAKOPACITYDRAG over ccadabbc4 STRIAKGAINENV | ROLL, PANNEXT, MULTISEL, SNAP, SNAPSHOW, GAINENV, OPACITYDRAG, PANDRAGPT, PANPOINT | one `let d = match edit_begin_opacity(.., shift_held(), press_nosnap(..)).map(rolled) { Ok(d) if kind != PanPoint => d, Ok(_) => return false, Err(picked) => return picked }` | grab order; PanPoint refusal kept |
| :2458 drag end note | comment union | ROLL, OPACITYNOTE | same | no |
| :2778 shown_clip second body line `top_clip(..)` | 0086da286 | MUTE, TRACKGAIN | schedule::top only (mute-aware) | no |
| :4053-4217 KScanRun / KScan / kpeaks_new / peaks_step / peaks_open, the 18-`}` staircase, two KScanRun tails | 1e437f69e..fbd2df5b8 WAVEFORM/WAVEPARTIAL unions, e40cab51f staircase, 1d47592ea stale tails | WAVEFORM, WAVEPARTIAL, lost.log line 9064656bc | WAVEPARTIAL's own struct/fn bodies (KScan gains `said`, KScanRun has no `p`), one tail; the stale `t.peaks.insert(r.src, .. r.p)` block dropped (r.p no longer exists); kpeaks_new fills chans / lod | no |
| :4693-4707 edit_begin hard-codes shift / nosnap false | ccadabbc4 STRIAKGAINENV (base before MULTISEL / SNAP) | GAINENV, MULTISEL, SNAP | edit_begin(.., shift, nosnap) (6622c3d66's form) | no |
| :4926-4928 edit_begin_opacity | 01adf1364 | OPACITYDRAG, GAINENV | returns Result, falls back to edit_begin(.., shift, nosnap) | order of the two grabs |
| :5056 edit_word's fallback `st.verb` | de58633ca STRIAKSEQRATEFACE (base before the jump arcs) | SEQRATEFACE, MARKERJUMP, CUTJUMP | `edit_verb_or_jump(st, verb)` | no |
| :3001 (`st.undo_jump_word`) | HEAD already right | UNDOHIST + timeline_core rename | replay produced UNDOHIST's `st.jump(verb)`; set back to `undo_jump_word` (timeline_core's `jump` now takes (Jump, bool)) | no |
| :5164 two fns named `edit_target` | 6a3764e8c STRIAKTARGET beside 0086da286 STRIAKTRACKGAIN | TARGET, TRACKGAIN | TARGET's renamed `edit_target_key` (def, call, doc link) | the name is mine |
| :5179-5237 seq_hold_pick / seq_hold_frame / seq_file_frame / seq_hold_bad lost `}` lines, a second `Some(m)` | 6cff26cf6 STRIAKSEQHOLDDECODE union | SEQHOLD, SEQHOLDDECODE | the arc's own bodies; edl_out_slow sits after them (moved within the block) | no |
| :4236 SeqReel `hold, bad` fields | SEQHOLD, SEQHOLDDECODE | both | `hold: bool, bad: Mutex<Vec<u64>>` | no |
| :5302, :5318 lost `}` | unions | tail fns | restored | no |

## `./arroyo check` on this tree (one full run, finished: the log ends in its own verdict line)

`cd unaos && ./arroyo check > check2.log 2>&1; echo rc=$?` printed **rc=1**. The run went to its end (98 of 98 cfg legs
reported, the userspace, host-test and `./arroyo gates` sections ran). A first run on an earlier form of the file was
stopped by me (kill by pid, cwd read first) once a standalone leg showed EDIT_KEYS' length wrong; it is not quoted.

Green:
- shell syntax; GATE-BRACES `516 .rs file(s) balance`.
- `✅ x86_64 OK`, `✅ aarch64 OK` (the two default kernel legs), `✅ bootloader OK`.
- 80 of 98 kernel cfg legs rc=0, among them x86-mix-0, which compiles vplay.rs (its log carries vplay.rs warnings).
- userspace x86_64 (14 crates) and aarch64 (11 crates); midden_core; foreman / mbench agreement; replay / follow / truncation controls.
- `./arroyo gates`: 18 of 25 green.

Red, none pointing into vplay.rs (every `error` location across the 18 red legs, deduplicated):
- crates/kernel/src/tests.rs:4193:9: error[E0432]: unresolved import `crate::arch::aarch64::syscall`  [legs: arm-desk-noel0]
- crates/kernel/src/video/quarry/openers.rs:192:80: error[E0433]: cannot find `syscall` in `arch`  [legs: arm-desk-noel0]
- crates/kernel/src/prefs_client.rs:737:31: error[E0433]: cannot find `syscall` in `arch`  [legs: arm-desk-noel0]
- crates/kernel/src/video/wm.rs:31081:38: error[E0425]: cannot find function `current_slot` in module `crate::arch::memory`  [legs: arm-desk-noel0]
- crates/kernel/src/fs/users.rs:3945:42: error[E0433]: cannot find `keyring` in the crate root  [legs: arm-pi-sdw-ro arm-pi arm-tegra-render x86-mix-1]
- crates/kernel/src/tests.rs:6922:12: error[E0433]: cannot find `keyring` in the crate root  [legs: arm-pi-sdw-ro arm-pi arm-tegra-render arm-virt-el0 x86-mix-1 x86-mix-6 x86-mix-8]
- crates/kernel/src/tests.rs:6950:41: error[E0433]: cannot find `keyring` in the crate root  [legs: arm-pi-sdw-ro arm-pi arm-tegra-render x86-mix-1]
- crates/kernel/src/tests.rs:176:433: error[E0425]: cannot find value `mtpphone_selftest` in this scope  [legs: arm-tegra-supstate-el0-desk]
- crates/kernel/src/tests.rs:176:1633: error[E0425]: cannot find value `sinkall_selftest` in this scope  [legs: arm-tegra-supstate-el0-desk x86-mix-3 x86-mix-4 x86-mix-9]
- crates/kernel/src/tests.rs:7198:55: error[E0425]: cannot find function `session_gen_reads` in module `crate::fs::users`  [legs: arm-virt-apps-min arm-virt-apps-nosd x86-mix-2]
- crates/kernel/src/video/wcpar.rs:149:18: error[E0433]: cannot find `wcg` in `super`  [legs: x86-all-nowitness x86-mix-2]
- crates/kernel/src/wifi/verb.rs:402:49: error[E0425]: cannot find function `route_view` in module `crate::smolnet`  [legs: x86-all-nowitness x86-mix-4]
- crates/kernel/src/tests.rs:192:1759: error[E0433]: cannot find `live` in `quarry`  [legs: x86-mix-1 x86-vsyncpace]
- crates/kernel/src/video/a11y.rs:199:42: error[E0433]: cannot find `live` in `quarry`  [legs: x86-mix-1 x86-mix-2 x86-vsyncpace]
- crates/kernel/src/video/a11y.rs:203:35: error[E0433]: cannot find `live` in `quarry`  [legs: x86-mix-1 x86-mix-2 x86-vsyncpace]
- crates/kernel/src/video/a11y.rs:305:97: error[E0433]: cannot find `live` in `quarry`  [legs: x86-mix-1 x86-vsyncpace]
- crates/kernel/src/video/a11y.rs:319:38: error[E0433]: cannot find `live` in `quarry`  [legs: x86-mix-1 x86-mix-2 x86-vsyncpace]
- crates/kernel/src/fs/unafs.rs:5141:20: error[E0599]: no method named `read_block` found for struct `unafs::BlockAdapter<S>` in the current scope  [legs: x86-mix-2 x86-zenbook-image]
- crates/kernel/src/drivers/ehci/../bt/avctp.rs:293:26: error[E0433]: cannot find `status` in `video`  [legs: x86-mix-4 x86-mix-6 x86-mix-8]
- crates/kernel/src/audio/mod.rs:719:40: error[E0433]: cannot find `status` in `video`  [legs: x86-mix-4 x86-mix-6 x86-mix-8]
- crates/kernel/src/audio/mod.rs:720:23: error[E0433]: cannot find `status` in `video`  [legs: x86-mix-4 x86-mix-6 x86-mix-8]
- crates/kernel/src/audio/mod.rs:722:62: error[E0433]: cannot find `status` in `video`  [legs: x86-mix-4 x86-mix-6 x86-mix-8]
- crates/kernel/src/tests.rs:6351:19: error[E0433]: cannot find `lidsleep` in `video`  [legs: x86-mix-4 x86-mix-9]
- crates/kernel/src/tests.rs:5940:9: error[E0432]: unresolved import `crate::video::status`  [legs: x86-mix-6 x86-mix-8]
- crates/kernel/src/tests.rs:6183:13: error[E0432]: unresolved import `crate::video::status`  [legs: x86-mix-6 x86-mix-8]
- crates/kernel/src/audio/mixer.rs:937:37: error[E0433]: cannot find `status` in `video`  [legs: x86-mix-6 x86-mix-8]
- crates/kernel/src/fs/unafs.rs:5141:20: error[E0599]: no method named `read_block` found for struct `BlockAdapter<S>` in the current scope  [legs: x86-mix-6]
- host tests: `gneiss_pal` lib, 1 of 110 failed: `api::claudecode::tests::a_refused_credential_does_not_wait_out_the_cli_retries` (`could not start claude: Text file busy`).
- gates red: charter (hidboot.rs, nvme.rs declare no owner; `.prb` dotfile in sonde.rs), arch (`new parser|fs/unafs.rs|elf`), attrkeys (new=2), status, appearance (literals_outside_theme=1), deps (24 failing), verbs (`nle vid` arm with no HOST_VERBS entry).

The leg that compiles vplay.rs with `videoplayer` is x86-zenbook-image; in the run it is red on
`crates/kernel/src/fs/unafs.rs:5141:20: error[E0599]: no method named read_block` only. rustc stops before borrow checking
when a type error is pending anywhere, so that leg's cargo line (same target, flags and feature list, separate target dir)
was also run in a throwaway worktree of this tree with that one unafs.rs line written as
`<_ as ::unafs::BlockDevice>::read_block(&mut adapter, 0, &mut b)`: it printed **rc=0**, with two vplay.rs warnings
(`made`, `note` assigned and never read). The throwaway worktree was removed; unafs.rs is not changed on this branch.

Per-leg list (from the run):
    x86-all (slot 0) 56.7s rc=0
    arm-pi (slot 0) 47.8s rc=101
    arm-tegra (slot 0) 41.4s rc=0
    x86-vsyncpace (slot 0) 58.8s rc=101
    x86-ioapic (slot 0) 45.8s rc=0
    x86-netring3 (slot 0) 46.9s rc=0
    x86-selfdiag (slot 0) 46.0s rc=0
    arm-tegra-el0 (slot 0) 62.5s rc=0
    arm-tegra-net6 (slot 0) 45.8s rc=0
    arm-tegra-el1ap (slot 0) 45.4s rc=0
    arm-tegra-apsrun (slot 0) 45.4s rc=0
    arm-tegra-simmer (slot 0) 26.9s rc=0
    arm-tegra-xusbfw (slot 0) 27.0s rc=0
    arm-tegra-smpmark (slot 0) 27.2s rc=0
    arm-tegra-orindesk (slot 0) 36.7s rc=0
    arm-tegra-jd1dc (slot 0) 28.8s rc=0
    arm-tegra-jd1dc-beam (slot 0) 44.2s rc=0
    arm-tegra-desk (slot 0) 59.9s rc=0
    arm-tegra-seam (slot 0) 56.1s rc=0
    arm-tegra-orinclick (slot 0) 63.3s rc=0
    arm-tegra-conwin (slot 0) 51.4s rc=0
    arm-tegra-render (slot 0) 59.1s rc=101
    arm-tegra-selfup (slot 0) 29.8s rc=0
    arm-tegra-orinwdt (slot 0) 29.9s rc=0
    arm-tegra-orinrx (slot 0) 29.7s rc=0
    arm-tegra-tcuprobe (slot 0) 28.1s rc=0
    arm-tegra-tcurx (slot 0) 28.3s rc=0
    arm-tegra-bsptick (slot 0) 28.1s rc=0
    arm-tegra-conwin-tenant (slot 0) 55.5s rc=0
    arm-tegra-tenant (slot 0) 72.4s rc=0
    arm-tegra-conwin-tenant-input (slot 0) 62.2s rc=0
    arm-tegra-bsprun (slot 0) 37.1s rc=0
    arm-tegra-bsprun-el0 (slot 0) 60.1s rc=0
    arm-tegra-supstate (slot 0) 46.9s rc=0
    arm-tegra-supstate-el0 (slot 0) 96.6s rc=0
    arm-tegra-supstate-el0-click (slot 0) 64.9s rc=0
    arm-tegra-supstate-el0-desk (slot 0) 80.8s rc=101
    arm-tegra-ga10bprobe1 (slot 0) 42.5s rc=0
    arm-tegra-ga10bprobe2 (slot 0) 51.1s rc=0
    arm-tegra-ga10bprobe3 (slot 0) 34.0s rc=0
    arm-tegra-ga10bprobe3b (slot 0) 31.2s rc=0
    arm-tegra-ga10bprobe4a (slot 0) 29.4s rc=0
    arm-tegra-ga10bprobe4b (slot 0) 27.9s rc=0
    arm-tegra-ga10bprobe4c (slot 0) 28.5s rc=0
    arm-tegra-ga10bprobe4d (slot 0) 29.1s rc=0
    arm-tegra-ga10bprobe4e (slot 0) 42.7s rc=0
    arm-tegra-ga10bprobe4f (slot 0) 34.5s rc=0
    arm-ga10bprobe5 (slot 0) 27.4s rc=0
    arm-tegra-ga10bprobe5a (slot 0) 27.6s rc=0
    arm-tegra-ga10bprobe5e (slot 0) 26.7s rc=0
    arm-tegra-ga10bprobe5b (slot 0) 27.8s rc=0
    arm-tegra-ga10bprobe5d (slot 0) 26.0s rc=0
    arm-tegra-ga10bprobe5s (slot 0) 25.8s rc=0
    arm-tegra-ga10bprobe5m (slot 0) 27.9s rc=0
    arm-tegra-ga10bprobe5g (slot 0) 25.9s rc=0
    arm-tegra-ladder (slot 0) 47.9s rc=0
    arm-tegra-furn (slot 0) 47.7s rc=0
    arm-tegra-fbconpar (slot 0) 25.2s rc=0
    arm-tegra-fbconpar-cross (slot 0) 49.5s rc=0
    arm-desk-noel0 (slot 0) 46.9s rc=101
    arm-virt-el0 (slot 0) 45.0s rc=101
    arm-virt-apps-min (slot 0) 46.8s rc=101
    arm-virt-apps-nosd (slot 0) 44.1s rc=101
    arm-virt-net6 (slot 0) 46.3s rc=0
    arm-virt-net6-ring3 (slot 0) 46.8s rc=0
    arm-virt-sntp6 (slot 0) 51.5s rc=0
    arm-virt-tick (slot 0) 48.1s rc=0
    arm-tegra-furn-vpar-smpmark (slot 0) 53.3s rc=0
    arm-tegra-supstate-el0-smpmark (slot 0) 46.5s rc=0
    arm-tegra-el0-jd1dc (slot 0) 50.5s rc=0
    arm-tegra-sdmmcwrite (slot 0) 28.8s rc=0
    arm-tegra-sdwrite (slot 0) 26.6s rc=0
    arm-tegra-sdwritefx (slot 0) 27.3s rc=0
    arm-virt-sdwrite (slot 0) 30.8s rc=0
    x86-sdw-ro (slot 0) 63.2s rc=0
    arm-tegra-sdw-ro (slot 0) 25.0s rc=0
    arm-pi-sdw-ro (slot 0) 47.2s rc=101
    arm-tegra-bsprun-nowitness (slot 0) 28.7s rc=0
    arm-tegra-bsprun-el0-nowitness (slot 0) 47.8s rc=0
    arm-pi-nowitness (slot 0) 51.1s rc=0
    arm-net5-virt (slot 0) 33.5s rc=0
    x86-nousblun (slot 0) 53.1s rc=0
    x86-all-nowitness (slot 0) 71.7s rc=101
    arm-tegra-image (slot 0) 65.0s rc=0
    arm-pi-image (slot 0) 61.5s rc=0
    x86-image (slot 0) 50.3s rc=0
    arm-tegra-image-supstate (slot 0) 55.4s rc=0
    x86-zenbook-image (slot 0) 64.9s rc=101
    x86-mix-0 (slot 0) 66.7s rc=0
    x86-mix-1 (slot 0) 55.8s rc=101
    x86-mix-2 (slot 0) 58.1s rc=101
    x86-mix-3 (slot 0) 54.8s rc=101
    x86-mix-4 (slot 0) 50.4s rc=101
    x86-mix-5 (slot 0) 58.2s rc=0
    x86-mix-6 (slot 0) 51.7s rc=101
    x86-mix-7 (slot 0) 59.9s rc=0
    x86-mix-8 (slot 0) 51.2s rc=101
    x86-mix-9 (slot 0) 46.1s rc=101

Last lines of the run:

    gate=speccov rc=0 SPEC-COVERAGE: lanes=2 unscored=0 -> PASS
    GATES: 25 run 18 green -> FAIL  (logs: target/gates/)
    ❌ check FAILED — a host gate is red or missing (./arroyo gates rc=1; see target/gates/<name>.log)
    rc=1

## Not run

No QEMU run (`arroyo test`, `test-arm`, `x86`, `arm`, `kernel8-run`, `kernel8-test`), no metal, no serial port, no card.
The Player's behaviour is not exercised by anything above: this is a compile repair.
