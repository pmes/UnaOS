# STRIAHOME — map for moving the timeline editor into STRIA.ELF and retiring the kernel Player

Read-only map. Source: worktree `exec/striaunitedk`, branch `exec-striaunited-kernel` @ `aa5dcc04a`.
Paths below are relative to `unaos/crates/` unless they start with `docs/` or `unaos/`.
Line numbers are from that HEAD. Nothing was built or run.

---

## 1. Inventory

Classes: EDITOR (timeline face, keys, help, entry line, notes, drags, band paint, EDL save, export, and the EDL
render engine the face plays through), PLAYER (decode, clock, present, audio feed, transport), KERNEL-PROPER
(must be kernel), TEST (`tests nle`, `tests nleplan`, `tests player`, `tests videoplayer` and fixtures).

### 1a. `kernel/src/video/vplay.rs` (6,151 lines). Ranges are the file's own `// ──` / `// ----` blocks.

| lines | group | n | class |
|---|---|---|---|
| 1-151 | header, `Frame`, `Facts`, `tok`, `facts_of`, `read_all` (:133, VFS whole-file read, `FILE_CAP` 96 MiB :57) | 151 | PLAYER |
| 152-360 | picture decoders `Pic` (VP8, AV1, utp1 only; :190-193 refuse every other codec), `blit_fit`, `blit_place` | 209 | PLAYER |
| 361-735 | the job: `spawn` on a worker CPU (:419 `job_cpu`, :435), `start`/`start_at`/`stop`/`pause`, `present` (:515), `job_task` (:580), stack paint | 375 | PLAYER |
| 736-795 | container sound door for `hda_play` (`shared_audio` :762, `container_audio` :788) | 60 | PLAYER |
| 796-883 | Quick Look poster job (`poster` :813) | 88 | PLAYER (Quarry consumer) |
| 884-1128 | EDL mode: `is_edl` :906, `Reels`, `edl_task` :1007, `edl_run` :1044 | 245 | EDITOR (render) |
| 1129-1292 | transition mix: `edl_frame`, `edl_take`, `edl_mix`, `slot_room`, `unpack` | 164 | EDITOR (render) |
| 1293-1354 | colour pick and picture -> RGBA | 62 | PLAYER |
| 1355-1933 | `mod snd`: one kernel-mixer source per audio track, crossfade, rated / reversed sound, pan | 579 | EDITOR (render) |
| 1934-1960 | face transition preview | 27 | EDITOR |
| 1961-2431 | NLE6KEYS: `edit_live`, `edit_verb`, `face_walk`, `edit_key` :2182, `edit_line`, entry line, word road, `view_band` :2348 | 471 | EDITOR |
| 2432-2539 | `Px` planes, `rows`, `rows_in` (convert only the shown rows) | 108 | PLAYER |
| 2540-2559 | AV1 in-band colour switch | 20 | PLAYER |
| 2560-2583 | `export_frame` (planes to the encoder) | 24 | EDITOR (export) |
| 2584-2974 | drags: `band_layout`, `edit_save` :2627, `press_mods` :2656, `edit_press` :2672, drag move/end, `release_arm` | 391 | EDITOR |
| 2975-3114 | present cost, queue depth knob, area filter, `sampled` | 140 | PLAYER |
| 3115-3141 | `band_repaint` :3129 | 27 | EDITOR |
| 3142-3155 | AV1 in-band size switch | 14 | PLAYER |
| 3156-3209 | export size scale, `place_rgba`, size key | 54 | EDITOR |
| 3210-3299 | `present_policy`, `present_fit`, `place_frame`, `adopt_rows` | 90 | PLAYER |
| 3300-5707 | 60+ STRIAK* tail blocks: fit, grade, markers, roll, undo history, crop, tracks, pan, freeze, mute, gain, multisel, timecode, speed, thumbs, help (:3878), refit, insert, snap, scrub, shuttle, title card, meters, opacity, waveform, image sequences, stack, cut jumps, notes, reverse, lock, labels | 2,408 | EDITOR |
| 5708-6151 | `tests nleplan`: `register` :5727, `nleplan_fixture` :5734, `fixture_door` :6149 | 444 | TEST |

vplay.rs totals: EDITOR 4,390 · PLAYER 1,317 · KERNEL-PROPER 0 · TEST 444.

### 1b. `kernel/src/video/player.rs` (2,492 lines)

| lines | group | n | class |
|---|---|---|---|
| 1-122 | header, geometry (`W_L` 480, `H_L` 172, `VH_L` 270), statics, `post` | 122 | PLAYER |
| 123-156 | `mod hw` over `drivers/hda_play` (x86 + `hda-tone` only; else stubs) | 34 | PLAYER |
| 157-230 | `is_open`, `shown`, `request_open` :170, `media_key` :175, `attr_facts`, `learn` | 74 | PLAYER |
| 231-355 | `open` :231 (kernel window via `wm::create_at_native`), `close` :304, `service` :327 | 125 | PLAYER |
| 356-705 | media keys, `tick`, `toggle`, `seek`, volume, `press_route` :545, scrub / volume drags, `key_route` :684 | 350 | PLAYER |
| 706-823 | paint (fill, disc, wedge, text, slider, `paint`) | 118 | PLAYER |
| 824-835, 936-948 | `ensure_registered`, `media_take`, `is_video` | 25 | PLAYER |
| 836-935 | `tests player` fixture | 100 | TEST |
| 949-1134 | `mod vid`: `wants` :967 (an `.edl` plays here), `start`, `toggle`, `seek`, `tick` | 186 | PLAYER |
| 1135-1197 | `vid::fixture`, `run_one` (`tests videoplayer`) | 63 | TEST |
| 1198-1267 | `coded_tables`, `open_flag_agrees` (read by `smallfix5.rs:44`) | 70 | TEST |
| 1268-2291 | `mod nle_fx` (`tests nle`, registered `register_root` :978) | 1,024 | TEST |
| 2292-2472 | editor door: `EDIT_Q`, `edit_post` :2306, `edit_pass` :2323, `nle_title`, `nle_tab`, press / motion / release | 181 | EDITOR |
| 2473-2492 | `vid` shell verb (queue / filter knobs) | 20 | PLAYER |

player.rs totals: EDITOR 181 · PLAYER 1,054 · KERNEL-PROPER 0 · TEST 1,257.

### 1c. Same move, outside the two files

- `kernel/src/video/export.rs` (872 lines, all EDITOR): `nle export`, h264enc_core + `demux_core::build`, the offline mix
  (`bus`, :351+), `shell_verb` :318. It rides vplay's EDL job (`start` :153 calls `vplay::start`).
- `kernel/src/audio/mixer.rs` `#[cfg(feature = "videoplayer")]` parts (ramps, tap, `align`; :85, :123, :1093-1205): EDITOR support.
- `kernel/src/drivers/hda_play.rs` the Player's sound tail (`open_player`, `seek_to`, `position_ms`, `facts`, `pump_until`;
  vplay doors at :707, :715, :1531): PLAYER.

### 1d. Class totals (vplay.rs + player.rs)

| class | vplay.rs | player.rs | total |
|---|---|---|---|
| EDITOR | 4,390 | 181 | **4,571** (+872 export.rs) |
| PLAYER | 1,317 | 1,054 | **2,371** |
| KERNEL-PROPER | 0 | 0 | **0** |
| TEST | 444 | 1,257 | **1,701** |

KERNEL-PROPER is 0 inside both files. The kernel-proper pieces they call live elsewhere (compositor, mixer sink, HDA, VFS).

---

## 2. Kernel internals the EDITOR and PLAYER groups call, and the ring-3 equivalent today

Numbers are `una-abi/src/lib.rs` constants. x86 dispatch: `kernel/src/arch/x86_64/syscall.rs:2597-2624`; aarch64: `kernel/src/arch/aarch64/syscall.rs:6874-6894`.

| kernel thing (caller) | ring-3 today | status |
|---|---|---|
| `crate::sync::Mutex` (17 statics in vplay) | in-process spin lock (user-stria `heap.rs` shape); `SYS_FUTEX` 26 | have |
| worker job: `arch::sched::spawn_stack`, `CPU_AUTO`, `smp::worker_cpu` (vplay :419-445) | `SYS_THREAD_SPAWN` 21 (`place` 1 = sibling core), `SYS_THREAD_JOIN` 23; both arches. user-stria is one thread. | have |
| `arch::ms`, `sleep_ms`, `yield_now` | `SYS_GETINFO` 7 (ms), `SYS_SLEEP_MS` 5, `SYS_YIELD` 4 | have |
| `hidstall::now_us`, `arch::now_cycles` (present cost in us, vplay :2997-3006) | no microsecond clock verb | MISSING (minor) |
| compositor window: `wm::create_at_native`, `wm::present`, any size (player.rs :231-300; logical 480 x 442) | `SYS_WIN_CREATE` 29 / `SYS_WIN_PRESENT` 30 / `SYS_WIN_PRESENT_ROWS` 33, surface at most **288 x 288** (`kernel/src/arch/x86_64/memory.rs:538-539`, aarch64 `boot.rs:101-102`, `mmu_tegra_el0.rs:200-201`; `sys_win_create` refuses larger, syscall.rs:3573) | **MISSING** |
| window title `NLE - <stem>`, window-list row (`nle_tab` :2404) | title = the program's name (kernel-stamped) | MISSING (minor) |
| key router `quarry/live.rs:2129` -> `player::key_route` -> `edit_post` byte queue | `SYS_INPUT_POLL` 27, `INPUT_EV_KEY_DOWN` 1 (same `u8` bytes as `pal::Event::Key`), `INPUT_EV_CHAR` 13 | have |
| modifier state: `keymap::shift_held` / `option_held` (`press_mods` vplay :2656) | key payload "carries no modifier field" (una-abi :399); no modifier event | **MISSING** |
| Home / End bytes (vplay :5066-5071, owed NLE-JUMP-ENDS-KERNEL-BYTES) | no `KEY_HOME` / `KEY_END` | MISSING (owed on both sides) |
| help table's sent-byte set: `drivers::xhci::hid_key_ascii` (vplay :3933-3944) | none | MISSING (app-side workaround) |
| pointer: `press_route`, `capture::begin` | `INPUT_EV_MOUSE_ABS` 4 (window px, not clamped: a drag past the edge reads negative / past w), `INPUT_EV_BUTTON` 5, `INPUT_EV_WHEEL` 6, `SYS_CURSOR_SHAPE` 69 | have |
| text: `video::text::Face`, `draw_with`, `advance` (font_core::ui) | link `font_core` and read the TTFs off the volume (user-lumen `txt.rs:17-24`) | have (pattern) |
| VFS read: `shell::vfs_mount_table`, `read_all` | `SYS_STAT` 55, `SYS_PATH_READ` 59 (32 KiB per call), `SYS_OPEN`/`SYS_READ` 11/12 (user-stria `sys.rs`) | have |
| VFS write: EDL save (`edit_save` :2627 -> `export::write_file`), export file (`put_file` / `write_all_at`, kernel principal) | `SYS_PATH_WRITE` 60 with `PATH_W_TRUNC`/`MKDIRS`/`UNLINK`, 32 KiB per call, as the session user | have |
| attrs for the info line (`fs::attrfacts`, player.rs :191) | `SYS_ATTR_GET` 52 | have |
| `fs::users::whoami`, `home_unwritable` (fixtures) | `SYS_WHOAMI` 61 | have |
| audio sink: `audio::mixer::open_fmt` x N sources, `write`, `state`, `close`, `set_gain_ramp`, `align` (vplay `snd` :1488, :1717) | `SYS_AUDIO_OPEN/WRITE/CLOSE/POS` 73-76: **one** stream per process (`mixer.rs:150-152` `already-open`), no ramp, no align; aarch64 refuses (`no-aarch64-sink`) | **MISSING** (multi-source mix) |
| offline mix for export (`export::bus` over `audio::mixer::Mix`, export.rs :351+) | the `Mix` engine is kernel code (`audio/mixer.rs:117-260`) | **MISSING** (as a shared crate) |
| encoder sink: h264enc_core, `demux_core::build` (export.rs) | both are no_std libs; link them | have (link) |
| Player sound for a single file: `hda_play` `play-dec` job, its clock `position_ms` | `SYS_AUDIO_POS` 76 `AUDIO_POS_PLAYED` (user-stria `clock` :414) | have |
| system volume: `status::volume`/`set_volume`, `hda::vol_readback`, `bezel::arm_transport` | none; user-stria keeps an in-process gain (`gain` :885) | MISSING (minor) |
| media keys F7/F8/F9 (`fnrow.rs:89`) and BT AVRCP (`drivers/bt/avctp.rs:312`) -> `player::media_key` | no delivery to a ring-3 player | **MISSING** |
| opener: `quarry/openers.rs:104-127` `player::request_open` | mailbox `BUS_VERB_NOTICE` 10 (user-stria `notice_path` :734); `fs/assoc.rs:84` `stria_first` under `stria` | have for media; .edl has no type |
| running instance's new argument | `BUS_VERB_OPEN_ARG` 27 exists; user-stria ignores it (:756) | have (unread) |
| bus | `SYS_MSEND`/`SYS_MRECV` 19/20, `vein_ring3::bus` (user-stria links it) | have |
| serial logging `serial_println!` | `SYS_WRITE` 1 fd 1 -> serial (user-stria `Line::wire`) | have |
| tests-at-boot registry `tests::register_root` | kernel spawner fixture: `striaapp.rs:52-110` spawns STRIA.ELF with argv (`spawn_user_image_bg_argv`) and watches one `::` line | have (pattern) |
| `fs::volumes::testf_find` (fixtures) | user-stria's `TESTF` list (main.rs) | have |
| kernel heap 256 MiB x86 / 48 MiB aarch64 (`allocator.rs:40-42`), `heap_room` (vplay :5216) | ELF window 64 MiB per program, image + stack + heap (`USER_WINDOW_BYTES` una-abi :1205) | **MISSING** (room) |

### MISSING, with the smallest honest addition

1. **Window larger than 288 x 288.** The 288 cap is Peter's signed number (memory.rs:528-536) and the surfaces are a
   static `.bss` pool (12 slots x 4 x 0x51000). Smallest additive verb: `SYS_WIN_CREATE_HEAP(w, h)` (next number, 77)
   whose surface the kernel allocates on its heap (as player.rs `open` does with `surf: Vec<u32>`), filled by a
   copy verb `SYS_WIN_BLIT(win, src_ptr, stride, y0, y1)` (78). Needs a ruling. Workaround today: none; user-stria
   and user-lumen both draw into 288 x 288 (user-stria main.rs:81, user-lumen main.rs:183).
2. **Modifier state.** Additive event `INPUT_EV_MODS` (15): payload = HID modifier byte, sent on change and at focus
   arrival. Touches `keymap.rs` / `drivers/xhci/mod.rs` (guarded) and both `pack_input`s. Workaround: none in either app.
3. **More than one audio source per program, with ramps.** Smallest: move the `Mix` engine (`audio/mixer.rs:117-260`,
   plus the videoplayer ramp / align parts :1093-1205) into `audio_core` as `audio_core::mix` (guarded, additive
   module); the kernel mixer and STRIA.ELF both run it; STRIA mixes its tracks and writes ONE `SYS_AUDIO_WRITE` stream.
   The same engine serves the export's offline mix. No new syscall. Workaround: user-stria plays one track.
4. **Memory room.** 64 MiB ELF window vs the kernel Player's 96 MiB per-file cap on a 256 MiB heap. Smallest:
   raise `USER_WINDOW_BYTES` (a value change in una-abi, not additive; also arroyo and `unaos/scripts/window-parity.sh`),
   or an additive per-image window note. Workaround: user-stria refuses by name over 52 MiB (`HEAP_BUDGET` :91).
5. **Media keys to a ring-3 player.** Additive: append play/pause/next/prev discriminants to `INPUT_EV_ACTION` 7
   (values are append-only by the ABI's own rule), delivered to the media-type owner (assoc's first registrant).
   Workaround: none.
6. **.edl file type.** Not an ABI item: a type for `.edl` in `fs/filetype.rs` (no `edl` string there today) and the
   doctype in `user-stria/res/app.res`. Today no user door opens an EDL at all; only `tests nle` / `tests nleplan`.
7. Minor: microsecond clock (present cost), window title, system volume verb, Home / End bytes, the help table's
   sent-byte set (STRIA can carry it as a const predicate over una-abi `KEY_*` and printable ASCII).

---

## 3. Overlap: user-stria vs the kernel Player

| | user-stria (STRIA.ELF, 1,857 lines) | kernel Player (vplay PLAYER + player.rs) |
|---|---|---|
| decode loop | one thread, `PACKETS_PER_TICK` 8 (:97), decode-to-due in `pull_video` :492 | job task on a worker CPU (vplay :419-445, :580), queue depth 3 (knob, :3014) |
| codecs | VP8, VP9, AV1, H.264 (Cargo.toml) | VP8, AV1, utp1 only (vplay :190-193) |
| sound | audio_core in-process, `SYS_AUDIO_*` one stream | `hda_play` `play-dec` job via the mixer; x86 + `hda-tone` only |
| clock | audio frames played (`SYS_AUDIO_POS`), wall fallback, pause-aware (:414) | hda position (`hw::position_ms`); the EDL mode runs on the wall (vplay :1369) |
| drops | a frame past its slot is decoded, counted, never converted (:526) | newest due frame wins, older ones count as drops (`present` :515) |
| colour | `yuv_core::pick` of the container's colour (media.rs:76) | container then bitstream colour (`bitstream_colour` :1319), AV1 in-band switch (:2548) |
| scaling | `yuv_core::scale::nearest_rows`, into 288 x 260 (media.rs:71-81) | same nearest + opt-in area filter (:3101), Fill / Stretch / Letterbox policies (:3242-3299), present into ~480 x 270 logical |
| transport | play/pause, time, seek bar, mute, 5 volume steps, keys Space/Left/Right/Up/Down/m/Esc (bar.rs, main.rs :885-) | same set plus drag scrub with capture, the system volume model, media keys, bezel glyph |
| seek | demux keyframe seek + decode unseen to target; audio_core's own seek table (:623) | job restart at ms (`start_at` :452); sound through `seek_to` tables |
| formats in | MP4/MKV/WebM + bare WAV/FLAC/Ogg/MP3/AAC/AIFF | same containers; bare audio via hda_play |
| export | none | `nle export` (export.rs), H.264 in MP4/MKV, PCM or AAC |
| arches | x86_64 and aarch64 (ELF 1,023,224 / 909,744 B, STRIAMETAL.md:89-94); aarch64 audio refused, wall clock | video x86_64 only (`video/mod.rs:1281` `target_arch = "x86_64"`); player.rs on aarch64 builds with stubs |

**Base for the one player: user-stria.** Reasons from the code:
- It is the ring-3 program already (window, input, mailbox open, audio stream, fixture `tests stria`), on both arches.
- It decodes four codecs; the kernel Player two.
- Its clock is the sound's played-frame count; the kernel EDL mode has no audio clock.
- Colour and scaling are the same `yuv_core` calls on both sides (rmbp-ledger B965), so nothing is lost there.
- What it must take from the kernel side: the worker-thread decode job and queue (for 1080p), the area filter and
  size policies, the bitstream / in-band colour, the export, the drag scrub, and a window larger than 288.

---

## 4. Doors that reach the kernel Player today, and the change so STRIA.ELF receives them

| door | today | change |
|---|---|---|
| Quarry double-click on media | `fs/assoc.rs:84` puts STRIA.ELF first under `stria`; otherwise `openers.rs:104-127` -> `player::request_open` | drop the `player` / `play` registrants (`unaos/res/player/app.res`) and the two opener arms; STRIA.ELF gets every media type via the mailbox |
| Quarry double-click on .edl | no type; opens as text | add the type in `fs/filetype.rs`, add it to `user-stria/res/app.res` doctypes |
| second open into a running Stria | `BUS_VERB_NOTICE` read each pass (:734); `BUS_VERB_OPEN_ARG` ignored (:756) | read `BUS_VERB_OPEN_ARG` too |
| keys | `quarry/live.rs:2129` -> `player::key_route` :684 -> `edit_post` :2306 (16-byte queue) | none needed: the focused window's input ring carries the same bytes; delete the chain entry |
| typing door (help query, entry line) | `edit_text_up` / `EDIT_Q` in player.rs (QUEUE NLE-KERNEL-TYPING-DOOR, NLE-KERNEL-TYPED-LOSS) | gone: the ring is a queue; STRIA's face reads every `INPUT_EV_KEY_DOWN` / `INPUT_EV_CHAR` |
| pointer | `quarry/live.rs:2358` -> `player::press_route` | none needed |
| media keys | `fnrow.rs:89`, `bt/avctp.rs:312` -> `player::media_key` | MISSING item 5 |
| `nle export` shell verb | `shell.rs:5992` -> `export::shell_verb` | `stria export <edl> <out> [--qp ...]` as an exec (STRIA.ELF argv), shell verb deleted |
| `vid` shell verb | `shell.rs:5992` -> `player::shell_verb` :2474 | STRIA argv flags or a pref key |
| `tests nle` | player.rs :978 `register_root("nle", nle_fx::fixture)` | STRIA.ELF self-test mode (`stria --selftest nle`), a kernel spawner fixture in the `striaapp.rs` shape reads `:: NLE: ... ::` |
| `tests nleplan` | vplay :5727, registered from `quarry/live.rs:3121` | same: inside STRIA.ELF, driven through its own face functions, spawner fixture outside |
| `tests player`, `tests videoplayer` | player.rs :827, :977 | `tests stria` (exists) plus a sound-file leg (TEST.WAV) |
| boot fixtures that name `player` | `smallfix5.rs:44`, `smallfix6.rs:81`, `tests.rs:5423-7646` (`fixture_source("player")`), `soundopeners.rs:79` | rename or retire with the Player |
| Quick Look poster | `quarry/quicklook.rs:266` -> `vplay::poster` | keep in kernel (Quarry is kernel furniture) as a small `video/poster.rs` |

---

## 5. Memory and performance facts

- Ring-3 heap: power-of-two size classes 16 B .. 32 MiB (`heap.rs:19-20`, `MAX_SHIFT` 25), never returned to the
  kernel. A 1080p 0RGB frame (8,294,400 B) takes the 16 MiB class; a 24 MiB file takes the 32 MiB class.
- user-stria caps: file 24 MiB (`FILE_CAP` :89), heap budget 52 MiB (`HEAP_BUDGET` :91), work 4 MiB.
  STRIAMETAL.md:75-77: 1080p VP8 under 8 MiB fits; VP9 / AV1 1080p is refused; 720p of every codec fits.
- ELF window 64 MiB holds image + stack + heap (una-abi :1201-1205). Adding timeline_core (58,054 source lines,
  `unaos/libs/media/timeline_core/src`), h264enc_core and font_core grows the image inside that 64 MiB. aarch64 loader file cap 12 MiB (STRIAMETAL.md:96).
- Kernel side: heap 256 MiB x86, 48 MiB aarch64 (`allocator.rs:40-42`); vplay `FILE_CAP` 96 MiB (:57); every EDL reel's
  file is read whole (`read_all` :133; `demux_core::Demuxer::open(Vec<u8>)`, `demux_core/src/lib.rs:306`), so an EDL's
  memory is the sum of its reels.
- Frame buffers: ring-3 surface 288 x 288 x 4 = 331,776 B (memory.rs:536). Kernel Player surface `px(480) x px(442)` u32.
- Real time in ring 3, recorded: rMBP metal flight 36, 320x240 VP8 + Vorbis, `frames=81 audio=ok drift_ms=2
  late_max_ms=27 dropped=1 clock=audio` (`docs/dev/evidence/rmbp-0915/flight36/f36-boot3.log:2770`, again :3486 with
  drift 3, late_max 28). No ring-3 record above 320x240 was found.
- Kernel Player recorded: 320x240 VP8 (`docs/dev/evidence/rmbp-1005/videoplayer.md:43-47`); the 1080p present cost on
  metal is owed (rmbp-ledger B978 "Owed: the present cost on metal").
- aarch64: user-stria builds and runs (audio refused by name, wall clock). The kernel Player's video is x86_64 only;
  its audio arm is x86 + `hda-tone` only (player.rs :123-153).

---

## 6. Proposed order of cuts

Rule kept: every landed image has ONE editor. The kernel face stays the only editor until the landing that both adds
the ring-3 face and deletes the kernel face.

**Cut 0 — platform (no editor moves).** Three independent pieces, each bootable alone.
- 0a window: `SYS_WIN_CREATE_HEAP` / `SYS_WIN_BLIT` (MISSING 1). Needs Peter's ruling on the 288 cap.
  Files: una-abi (guarded, append), both `syscall.rs`, `video/wm.rs`. user-stria asks for 640 x 400 and falls back to
  288 on -ENOSYS. Test: `tests stria` with a `window=<w>x<h>` token on the `:: STRIAAPP:` line (x86 `arroyo test`, `kernel8-test`). Size: ~150-250 added.
- 0b input: `INPUT_EV_MODS` (MISSING 2) and `KEY_HOME`/`KEY_END`. Files: una-abi, `video/keymap.rs`,
  `drivers/xhci/mod.rs` (all guarded), both `pack_input`s. Test: an abiprobe-style ring-3 leg via `scripts/qmp_type.py`. Size: ~80.
- 0c mixer engine to `audio_core::mix` (MISSING 3). Files: audio_core (guarded), `audio/mixer.rs` (uses it).
  Test: `cargo test -p audio_core` + the existing sink / mixer fixtures (`tests.rs` sinkall) byte-identical wire. Size: ~400 moved.
- 0d memory: window size ruling (MISSING 4). Files: una-abi, arroyo, `window-parity.sh`, `memory.rs`. Size: tens of lines.

**Cut 1 — STRIA.ELF links timeline_core and plays an EDL (no face).** Port the EDL render engine (vplay 884-1933,
3445-3711, 4278-4329, 4641-4892, 5117-5262, 5538-5657: reels, schedule walk, transition mix, stack, crop, grade,
rated, reverse, sequences, title cards) into `user-stria/src/edl.rs`; sound through `audio_core::mix` into one
stream; picture through the existing present. `stria x.edl` by argv. Paint the read-only band (`timeline_core::view`)
under the picture. The kernel is untouched; Quarry does not route .edl yet. Test: new spawner fixture
`tests striaedl` (striaapp.rs shape) on the `nle_fx` reels written to the root, verdict
`:: STRIA: edl frames= agree=<n>/<n> counter=frame-ord -> PASS ::`. Size: ~2,500 lines added to user-stria;
measure the ELF against 12 MiB (aarch64) and the 64 MiB window.

**Cut 2+3 — one landing: the face moves in, the kernel face and export go out.**
- In: vplay's face groups (1934-2431, 2584-3209 EDITOR parts, 3300-5707 face parts: keys, help, entry line, notes,
  drags, snap, shuttle, scrub, meters, waveforms, thumbs, save) into `user-stria/src/face.rs`; text via font_core
  (user-lumen `txt.rs` shape); export.rs's encode path into `user-stria/src/export.rs` (`stria export ...`).
  `tests nle` and `tests nleplan` ported into STRIA's self-test mode.
- Out: vplay.rs EDITOR (4,390) and TEST (444); player.rs EDITOR door (181) and `nle_fx` (1,024); export.rs (872);
  `vid::wants` loses `is_edl`; mixer `videoplayer` ramps / tap; kernel `Cargo.toml` drops `timeline_core` and
  `h264enc_core` from `videoplayer` (:3907); `shell.rs` `nle` verb.
- Doors: `.edl` type in `fs/filetype.rs`, STRIA doctype; `BUS_VERB_OPEN_ARG` read.
- Guarded: player.rs, keymap.rs (if 0b not yet), text.rs (callers removed only), audio_core (if 0c not yet).
- Test: `tests stria`, `tests striaedl`, the ported `tests nle` / `tests nleplan` via spawner fixtures in `x86-wc.spec`
  (replace the OPTIONAL `:: NLE:` row at :1007). Size: ~5,500 lines moved, ~7,000 deleted from the kernel.
- Why one landing: the kernel export rides vplay's EDL job (export.rs :153), and a face in both places is two editors.

**Cut 4 — retire the kernel Player.**
- Openers: `openers.rs` `play` / `player` arms and `unaos/res/player/` removed; assoc routes every media type to STRIA.ELF.
- Media keys: `fnrow.rs`, `bt/avctp.rs` to the new delivery (MISSING 5).
- Delete player.rs (1,287 lines left after Cut 2+3: PLAYER 1,054 + TEST 233), vplay.rs PLAYER
  except the poster path (~1,000 deleted); hda_play.rs Player tail; `smallfix5/6`, `soundopeners.rs`, `tests.rs`
  "player" source names; `quarry/live.rs` chain entries (:2129, :2358, :3121).
- Move `poster` + `Pic` + colour (~350 lines) to `video/poster.rs` for Quick Look.
- Guarded: player.rs (deleted), xhci/mod.rs only if media keys route there.
- Test: `tests stria` (video + a TEST.WAV leg), Quick Look poster fixture, `arroyo test` and `kernel8-test` boot clean.
  Size: ~3,500 deleted.

**What stays in the kernel at the end:** the compositor and WM (one owner of the glass), the mixer + `SYS_AUDIO_*`
and the HDA / USB / BT sinks (devices), the VFS and `SYS_PATH_*`, the input ring and its HID fold, the opener /
assoc routing that hands a path to STRIA.ELF, the Quick Look poster while Quarry is kernel furniture, and the
spawner fixtures that read STRIA's `::` lines.

Guarded files not touched by any cut: `libs/quartzite`, `libs/bandy` (host-side; not referenced by vplay.rs, player.rs or user-stria).

---

## 7. Risks and unknowns

- The 288 x 288 cap is Peter's signed number; Cut 0a cannot start without his ruling.
- STRIA.ELF size with timeline_core + h264enc_core + font_core is not measured; the image eats the 64 MiB window.
- Whether ring-3 decode keeps real time above 320x240 is not recorded on any arch.
- Whether one ring-3 thread can decode and paint the band at 1080p, or a second `SYS_THREAD_SPAWN` worker is needed, is not measured.
- Multi-reel EDL memory in a 64 MiB window with whole-file reads is not measured; demux_core has no streaming open.
- Whether ring 3 may read the TSC / CNTVCT for microsecond timing is not read.
- aarch64 has no audio sink; the EDL's sound and export audio on Pi / Orin stay silent or wall-clock.
- `tests nle` legs NLE-FIXTURE-EXPORT and NLE-FIXTURE-DRAG3 (QUEUE.md:146) FAIL or flap today; a port inherits them.
- The host face (handlers/stria nle_face.rs) and the kernel face differ (QUEUE.md:59-150); which one the ring-3 face follows is open.
- Export writes as the session user through `SYS_PATH_WRITE` instead of the kernel principal; ACL outcomes may differ.
- Media-key ownership rule (which ring-3 app gets play/pause) is not designed.
- The kernel mixer's EBUSY / `already-open` rule (mixer.rs:150-152) and STRIA's one stream: export and live play at once is unclear.
- The help table's ring bytes come from `hid_key_ascii` (US fold); a ring-3 copy can drift from the kernel's fold.
