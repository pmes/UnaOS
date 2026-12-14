# STRIAHOME — design for Cut 0 and Cut 1 (STRIA.ELF plays an EDL through timeline_core::render)

Designer's document. No code was written, built or run. Read at:
- this tree, branch `exec-striahome` @ `7fd88b63d` (kernel, user-stria, una-abi, demux_core, type_core, prefs_core);
- the cloud render core, `origin/exec-rmbp-striarender` @ `848a7708c` (read with `git show`; not an ancestor of
  `7fd88b63d`; merge base `672feab4d`). [R2: the core is COMPLETE at `ae22e8e9d` on the same branch (two commits past
  `848a7708c`: the step API and the host sound road); ROUND 2 below is written against `ae22e8e9d`, and every
  `render.rs` citation in ROUND 2 is at that tip. `ae22e8e9d` is not an ancestor of `3b06dbf7f`.]
- MAP.md (this directory), whose counts were taken at `aa5dcc04a`. `git diff aa5dcc04a 7fd88b63d` over `vplay.rs`,
  `player.rs`, `export.rs`, `audio/mixer.rs` and `crates/user-stria` is empty, so MAP's counts hold at `7fd88b63d`.

Paths are relative to `unaos/crates/` unless they start with `unaos/` or `docs/`. `render.rs` means
`unaos/libs/media/timeline_core/src/render.rs` at `848a7708c`.

---

## ALIGN

**CODEX handler and seam.** Stria (CODEX §2, A/V: playback and the non-linear editor). The ring-3 face is
`APPS/STRIA.ELF` (`user-stria`, the LUMENAPP shape, BP-ring3-10/-13); the engine is the shared core
`timeline_core::render` (seam `shared-core`, BP-shape-2, BP-handlers-4/-14), which the host face already drives.
R142 as relayed by the seat ("only kernel stuff goes in the kernel"; not yet a row in `docs/dev/RULINGS.md` at
`7fd88b63d`, nor on `origin/main`) and R104 (one core per capability, both faces link it).

**Existing mechanisms extended, by name.**
| mechanism | file:line | how Cut 1 extends it |
|---|---|---|
| `open` (the program's one open door) | `user-stria/src/main.rs:696` | a `.edl` path (vplay's `is_edl` rule, `kernel/src/video/vplay.rs:906`) goes to `edl::open`; every other path to `Session::open` unchanged |
| `first_path`, `notice_path` (argv and the Quarry mailbox) | `user-stria/src/main.rs:724`, `:734` | unchanged; an EDL path rides both |
| `Session::clock` (played frames, else the wall, pause-aware) | `user-stria/src/main.rs:414-444` | factored into one `Clock` the media session and the EDL player both call; no second clock rule |
| `Session::feed_audio`'s write loop (`SYS_AUDIO_WRITE` until `-EAGAIN`) | `user-stria/src/main.rs:447-489` | its body becomes `AudioOut::write` (the renderer's `PcmSink`) |
| `Win::present`, `show_due` | `user-stria/src/main.rs:180-185`, `:541-561` | the renderer's `FrameSink` writes the video rect the same way, then presents |
| `media::VDec` (the one per-codec decoder dispatch) | `user-stria/src/media.rs:103-245` | gains an owned-planes output beside the scaled one; the codec match is shared, not copied |
| `media::bytes_per_px` (the decoder reserve per pixel) | `user-stria/src/media.rs:48-56` | the source reserve in the budget arithmetic |
| `media::planes`, `scale_then_convert` (yuv_core `pick`, `to_rgba`) | `user-stria/src/media.rs:61`, `:71` | `Picture::rgba_into` converts full size through the same `planes` + `pick` [R2: `planes` is a private fn of `media.rs`; ROUND 2 keeps the conversion inside `media.rs` so it stays private] |
| `media::Sound::new` / `audio_core::container::open_demuxed` | `user-stria/src/media.rs:286`, `main.rs:343` | `AudioRun` opens the reel's sound through the same door |
| `sys::read_file`, `sys::stat_size` | `user-stria/src/sys.rs:100`, `:72` | reels, sequence files and fonts are read by them |
| `heap::Heap::usage` | `user-stria/src/heap.rs:101` | the wire's `heap_peak_kib=` |
| vplay's reel rule (`dir/<reel>` + `.MP4/.WEBM/.MKV/.WAV`, a WAV by `Demuxer::open_wav`) and `origin` | `kernel/src/video/vplay.rs:1054`, `:1057`, `:920` | ported into `user-stria/src/edl/source.rs`; the kernel copy is deleted at Cut 2+3 |
| `EditorState::open(text, 25)` | `timeline_core/src/editor.rs:65`; the kernel call `vplay.rs:1048` | the same call |
| `Renderer::new` / `video` / `sound` / `render_all`, `Budget::bytes` | `render.rs:273`, `:325`, `:468`, `:383`; `render/budget.rs:16` [R2: at `ae22e8e9d` `sound` is `:523`; `new` `:273`, `video` `:325`, `render_all` `:383` unchanged; the step API `next_step` `:411`, `frame` `:424`, `audio_run` `:431`, `run_pcm` `:437`, `format_of` `:610` is new] | driven as `ring3-call-table.md` states |
| `striaapp::ensure` / `selftest` (the spawner fixture) | `kernel/src/striaapp.rs:44`, `:52-131` | its spawn-wait-tail body becomes `run(argv, report, verdict)`; `tests stria` and the new `tests striaedl` both call it [R2: SUPERSEDED — zero kernel lines; the existing `tests stria` launch carries the EDL legs, ROUND 2 §R2.7] |
| Principia's `system.audio.volume` (ring 3 may set it) | `unaos/libs/sys/prefs_core/src/cap.rs:114`, `schema.rs:287` | named for the later volume verb (no new ABI) |
| `INPUT_EV_ACTION` 15 / 16 (Home / End bound as `CursorLineStart` / `CursorLineEnd`) | `kernel/src/video/theme.rs:419-420`, `:501-502`; `kernel/src/video/clipboard.rs:399-400` | the later face reads them; no new key byte |

**Not duplicated.** No second mixer (the renderer's sound road is the mix, `r3-audio-core-mix.md`; STRIA writes ONE
`SYS_AUDIO_*` stream, BP-ring3-17). No second scaler or colour conversion (yuv_core). No second EDL parser
(`EditorState::open`). No second clock rule. No second decoder dispatch. No new syscall, bus verb or input type in
Cut 1. No kernel EDL code is touched in Cut 1 (the kernel keeps its editor until Cut 2+3 deletes it: one editor per
image, MAP §6).

**Data that moves and its lock.** One thread, as today. The `Renderer`, the `Reels` source, the sinks and the clock are
values owned by the loop in `_start`; no static, no lock beyond the heap's existing spin flag (`heap.rs:51`).

**BP-ids.**
- Kept by Cut 1: BP-shape-2, BP-shape-10 (no third-party crate: timeline_core, pixel_core, yuv_core, audio_core,
  demux_core, font_core are in-tree; `libm` is already in timeline_core's closure), BP-handlers-4, BP-handlers-6
  (reels read through demux_core only), BP-handlers-14, BP-ring3-1, BP-ring3-9 (the window stays at most 288 x 288),
  BP-ring3-10, BP-ring3-13, BP-ring3-17 (one stream per program), BP-audio-14, BP-input-9 (no event renumbered),
  BP-video-8.
- Changed by Cut 1: none.
- Changed by the later Cut 0 items (each needs its line in the sheet in the same arc): BP-video-8 and BP-ring3-9
  (0-A, the surface cap), BP-input-9 text (0-C, the KEY payload's `[15:8]`), BP-ring3-17 is unaffected. 0-A cites R90;
  the 288 note at `kernel/src/arch/x86_64/memory.rs:528-530` calls 288 "Peter's signed number (2026-08-18)", so
  whether that signature needs his word before 0-A is the seat's call (LAWS §8: engineering is the seat's).

---

## CUT 1 — STRIA.ELF opens an `.edl` and plays it read-only through `timeline_core::render`

### 1.1 What the program does

`stria /home/X.EDL` (argv) or a mailbox notice carrying an `.edl` path reaches `open` (`main.rs:696`), which calls
`edl::open(path)`:
1. `sys::read_file` the EDL (text, UTF-8), `EditorState::open(text, 25)`; `tl = &st.timeline`.
2. For every `tl.sources`: a title is kept as a title source; a reel resolves to `<dir>/<reel>` + the first of
   `.MP4 .WEBM .MKV .WAV` that `sys::stat_size` finds (vplay.rs:1054's rule); a reel with no file and a directory of
   numbered frames is a sequence (`timeline_core::seq::dir_runs`); else the open refuses by name
   (`reason=reel-missing reel=<r>`). A movie reel is read whole (`sys::read_file`, `FILE_CAP` 24 MiB, `main.rs:89`) and
   demuxed once (`Demuxer::open_wav` for a WAV, else `Demuxer::open`); every run takes a `Demuxer::share()` of it.
3. The budget (1.4) is computed; a timeline whose estimate does not fit is refused before any decoder exists.
4. `Renderer::new(tl, 0..tl.end_playing(), &reels, &reels, Budget::bytes(B), Options { rate: Some(48_000), proxy: false })`.
   [R2: superseded — `rate: None` (the first audio reel's own rate), ROUND 2 §R2.4.]
5. `r.format()`: `Some((rate, ch))` with `ch <= 2` opens `SYS_AUDIO_OPEN(rate, ch, 16)` once; `None`, a refusal
   (aarch64 `no-aarch64-sink`, x86 without `UNAOS_HDATONE`, `-EBUSY`), or `ch > 2` hands the clock to the wall.

The loop (`_start`, `main.rs:789-869`) gains one arm: drain input (Space play/pause, Left/Right 5 s, Esc quit — the
keys `Transport::key` already reads, `main.rs:898-927`); `r.sound(&mut reels, &mut AudioOut)` while a stream is open;
`now` from the clock; `r.video(&mut reels, Some(now), &mut WinOut)`; the bar; sleep. Pause closes the stream (today's
rule, `main.rs:646-664`); resume, a seek and a key that moves the playhead build a NEW `Renderer::new` from the
playhead (`ring3-call-table.md`, "seek / edit").

The clock (R2): `now_ticks = ticks_of_frame(first_at + played)` where `played = SYS_AUDIO_POS(h, AUDIO_POS_PLAYED)` and
`first_at` is the `at` of the first `PcmSink::write` after the open (so the stream's frame 0 is wherever the run
started, whatever `render.rs:538` `span` counts from); with no stream, `now_ticks = t0 + elapsed_ms * tb.den /
(1000 * tb.num)`, pause-aware, `elapsed_ms` from `SYS_GETINFO` (1 ms on x86, 4 ms on aarch64: `una-abi/src/lib.rs:572-575`).

### 1.2 The source (the renderer's `Source`, `render.rs:137-163`)

`user-stria/src/edl/source.rs`, one type `Reels`:
- `SourceIndex::duration` / `keyframe_ns`: the kernel's arithmetic (`vplay.rs:939-960`), `Demuxer::keyframe_before`
  (`demux_core/src/lib.rs:563`).
- `facts`: per reel `VideoFacts { w, h, origin_ns, pic_bytes = w*h*3/2 }`, `AudioFacts { rate, channels, origin_ns,
  preroll }` (`preroll` = audio_core's decoder pre-roll; 0 for PCM), `SeqFacts` for a sequence.
  [R2: WRONG for three of four codecs — `w*h*3/2` holds for 8-bit 4:2:0 only. vp9_core's planes are `[Vec<u16>; 3]`
  (`vp9_core/src/lib.rs:106`), av1_core's picture is `yuv_core::Picture<'_, u16>` (`av1_core/src/image.rs:532`) and
  h264_core carries `planes16` for high bit depth (`h264_core/src/lib.rs:117`), so those cost `w*h*3`. And audio_core
  exposes no single pre-roll value. Both are restated in ROUND 2 §R2.2.]
- `open_video(src, key_ns, _)`: a `Demuxer::share()` seeked to `key_ns + origin` (`Demuxer::seek_track`), a fresh
  `VDec::new(track)`; `pull` reads packets of that track forward only, decodes, and returns a `Pic`.
- `Pic: Picture + Clone` = `Rc<Planes>` (I420 or 4:4:4 / 16-bit as the decoder gives, plus the track colour):
  `pts_ns` the packet's presentation time on the reel clock, `size`, `bytes` = the plane bytes (counted per holder,
  so a shared `Rc` is over-counted, never under), `rgba_into` = `media::planes` + `yuv_core::pick` + `to_rgba` at full
  size into the renderer's buffer. The `Rc` keeps `peeked` / `last` clones from copying planes.
- `open_audio(src, key_ns, channels)`: `audio_core::container::open_demuxed(share)` (or the WAV's PCM track) from the
  keyframe at or before `key_ns`; a reel of another channel count is `Error::Format` (the host refusal kept, STRIA-
  CHANNEL-MAP owed upstream); `read` decodes forward into the renderer's `&mut [f32]`.
- `title(text, style, w, h)`: a `w x h` opaque card drawn with `font_core::ui` over DejaVu read by `sys::read_file`
  from `/system/fonts/` then `/boot/system/fonts/` (user-lumen's `txt.rs:1-30` pattern); no face = the font8x8 grid
  the bar already links, and the wire says `title_font=font8x8 why=<w>`.
- `seq_*`: `sys::stat_size` for presence, `sys::read_file` + `timeline_core::seq::decode` (`seq.rs:55` at `848a7708c`)
  for a file, a `Vec` kept set and skipped set owned by `Reels`.
- `event`: `StandIn` and `Size` print one wire line each.

`media.rs` change, the only one outside `edl/`: `VDec::decode` keeps its signature and its scaled output for the
media Player; a sibling `VDec::decode_pic(&mut self, data) -> Result<Option<Planes>, String>` shares the per-codec match
by moving each arm's "decode, get the picture" half into one private fn both call. `tests stria`'s wire is the
check that the Player path did not move.

### 1.3 The sinks

- `AudioOut: PcmSink` — `write(at, pcm)`: the bytes of `pcm` (whole frames, at most `AUDIO_WRITE_MAX` 16 KiB,
  `una-abi:2727`) to `SYS_AUDIO_WRITE(h, ptr, len)`; returns `bytes_taken / (2 * ch)`, 0 on `-EAGAIN`; `-EIO` closes
  the stream and hands the clock to the wall (`audio_fail`, `main.rs:403`). Records `first_at`.
- `CountOut: PcmSink` — no stream (refused): takes `min(pcm.len()/ch, frames due by the wall)` and discards them, so
  the sound road runs and `pcm_frames` is counted on both arches.
- `WinOut: FrameSink` — `present(out_t, w, h, rgba)`: `yuv_core::scale::fit` of `(w, h)` into the video rect
  `VID_W x VID_H` (288 x 260, `main.rs:86-87`), `nearest_rows` of the straight RGBA into `win.fb` as 0RGB, then
  `SYS_WIN_PRESENT_ROWS(win, 0, VID_H)`, and `SYS_WIN_PRESENT` on `-ENOSYS` (user-vug's fallback). The tap the
  self-test uses wraps it.
  [R2: as written, the rows would land only in `win.fb`, a heap `Vec` (`main.rs:175`, `:780`); only `Win::present`
  copies to the shared surface (`main.rs:180-185`). And `una-abi:258-266` documents `SYS_WIN_PRESENT_ROWS` as x86 only,
  while the aarch64 dispatcher serves it (`kernel/src/arch/aarch64/syscall.rs:6894`), so the una-abi text is stale.
  ROUND 2 §R2.3 copies rows to the surface before the verb and keeps the `-ENOSYS` fallback.]

### 1.4 The budget (derived; no new cap)

[R2: SUPERSEDED by ROUND 2 §R2.5 (one rule for both open paths; per-codec, per-bit-depth picture cost; the aarch64
bound). Facts corrected in place below: the utp1 fixture row cannot run (user-stria builds decoders for VP8, VP9, AV1
and H.264 only, `media.rs:119-133`; utp1 answers `no-decoder`), and `Session::open` already refuses by a second rule
(`HEAP_BUDGET` 52 MiB, `main.rs:91`, `:320-326`), which on aarch64 can reach the 48 MiB kernel heap.]

`room = USER_XWIN_VA + USER_WINDOW_BYTES - stack - 4096 - SYS_SBRK(0)`, taken after the reels are read, where
`USER_XWIN_VA` is `una_abi::USER_XWIN_VA_X86` (`una-abi:1200`) or the aarch64 link base `0x7840200000`
(`user-stria.ld`), `USER_WINDOW_BYTES` = 64 MiB (`una-abi:1205`), the stack 0x40000 (`unaos/arroyo:4561`) and the
guard page (`una-abi:1214`). `SYS_SBRK(0)` returns the break (`kernel/src/arch/x86_64/memory.rs:4366`,
`arch/aarch64/xwin.rs:379`).

`reserve = sum over the 4 largest video reels of w*h*bytes_per_px(codec)` — 4 is the renderer's run cap at
`848a7708c` (`SLOTS` 2 + `STACK_UNDER` 2, `memory.md`); `bytes_per_px` is `media.rs:48`.

`need = 2 x (8 x I420(raster) + 4 x RGBA(raster) + reserve)` — eight pictures (4 runs x peeked + last), three working
RGBA buffers (`memory.md`) plus the `black` raster the renderer allocates outside its count (`render.rs:294`), and the
factor 2 because the heap rounds every block up to its power-of-two class (`heap.rs:68-79`), so a block of r bytes
costs under 2r.

`need > room` refuses before play: `:: STRIA: edl open path=<p> -> FAIL reason=over-room need_kib=<n> room_kib=<r> ::`
and the window says it. Else `B = room / 2 - reserve - RGBA(raster)` (the `black` raster is outside the renderer's own
count) is the renderer's `Budget::bytes(B)`, and every live drop the
renderer makes is a named `Refusal` on the band text line and the wire (`:: STRIA: edl refusal out_t= what= need= free= ::`).

The arithmetic, at `848a7708c`'s run cap, VP8 reserve 6 B/px, before files:

| case | pictures (8) | rasters (4) | decoders (4 runs) | raw sum | x2 (class bound) | fits 64 MiB? |
|---|---|---|---|---|---|---|
| fixture, 64x48 utp1 (reserve 8 B/px) | 36,864 | 49,152 | 98,304 | 184,320 B (0.18 MiB) | 0.35 MiB | yes |
| 640x360 VP8, 3 tracks | 2,764,800 | 3,686,400 | 5,529,600 | 11,980,800 B (11.4 MiB) | 22.9 MiB | yes, with reel files up to ~40 MiB of classes minus the image |
| 1920x1080 VP8, 3 tracks | 24,883,200 | 33,177,600 | 49,766,400 | 107,827,200 B (102.8 MiB) | 205.7 MiB | no, raw already over |
| 1920x1080 VP8, 1 track (2 pictures, 2 rasters, 1 decoder) | 6,220,800 | 16,588,800 | 12,441,600 | 35,251,200 B (33.6 MiB) | 67.2 MiB | no by the x2 rule; by classes 8 + 32 + >= 12 MiB plus the file, at the edge |
| 1920x1080 AV1, 1 track (28 B/px) | 6,220,800 | 16,588,800 | 58,060,800 | 80,870,400 B (77.1 MiB) | — | no, raw already over |

Measured case (the program at `848a7708c` on any arch) is owed: the self-test prints `heap_peak_kib=` from
`Heap::usage`. The image span with timeline_core, font_core and pixel_core linked is not measured; today's ELF is
1,023,224 B x86 / 909,744 B aarch64 (MAP §3 from STRIAMETAL.md:89-94); the aarch64 loader caps the image at
`IMAGE_CAP` = min(64 MiB, 48 MiB / 4) = 12 MiB (`kernel/src/arch/aarch64/xwin.rs:54`, `allocator.rs:42`).

So Cut 1 plays the fixture and EDLs whose reels are about 640x360 or smaller, and refuses 1080p by name. 1080p
needs 0-B (and, for more than one 1080p track, decoders whose reserve is less than 6 B/px or fewer of them).

### 1.5 Every call, and what serves it today

From `ring3-call-table.md` at `848a7708c`, plus the source's reads.

| call | served by | x86 | aarch64 |
|---|---|---|---|
| `EditorState::open`, `Renderer::*`, `Budget::bytes` | timeline_core (linked) | in-process | in-process |
| read the EDL, a reel, a sequence file, a font | `SYS_STAT` 55 + `SYS_PATH_READ` 59 (`sys.rs:72`, `:88-131`) | `kernel/src/arch/x86_64/syscall.rs:2624-2625` (59: `sys_pathio` under `selfdiag`, else `sys_pathread`) | `arch/aarch64/syscall.rs:6873-6874` (59 under `selfdiag` only; `stria` implies `selfdiag`, `unaos/arroyo:1341`) |
| heap growth / the break for `room` | `SYS_SBRK` 58 | `syscall.rs:2624` -> `memory.rs:4366` | `syscall.rs:6873` -> `xwin.rs:379` |
| `SYS_AUDIO_OPEN(rate, ch, 16)` | 73 | `syscall.rs:2624` -> `sys_audio_open` `:31476` -> `audio::mixer::r3_open` (`audio/mixer.rs:700`, `ch <= 2`, `bits <= 16`) | `syscall.rs:6874` -> refused by name `no-aarch64-sink` |
| `AudioOut::write` = `SYS_AUDIO_WRITE` | 74 | `syscall.rs:2624` | `syscall.rs:6874` `sys_audio_nostream` (never reached: no handle) |
| clock = `SYS_AUDIO_POS(h, PLAYED)` | 76 | `syscall.rs:2624` | `syscall.rs:6874` (never reached) |
| pause / seek = `SYS_AUDIO_CLOSE` | 75 | `syscall.rs:2624` | `syscall.rs:6874` (never reached) |
| wall clock = `SYS_GETINFO` | 7 | `syscall.rs:2588` -> `:3085` | `syscall.rs:6866` -> `:7430` |
| `WinOut::present` = `SYS_WIN_PRESENT_ROWS` | 33 | `syscall.rs:2597` | `syscall.rs:6894` -> `:12606` |
| fallback `SYS_WIN_PRESENT` | 30 | `syscall.rs:2593` | `syscall.rs:6889` |
| the window | `SYS_WIN_CREATE` 29, 288 x 288 | `syscall.rs:2592` -> `:3567` | `syscall.rs:6888` -> `:12398` |
| keys, close | `SYS_INPUT_POLL` 27 | `syscall.rs:2610` | `syscall.rs:6886` |
| the Quarry open | `SYS_MRECV` 20 via `vein_ring3::bus::keep` | `syscall.rs:2626` | `syscall.rs:6879` |
| `sleep` | `SYS_SLEEP_MS` 5 | `syscall.rs:2587` | `syscall.rs:6864` |
| the wire | `SYS_WRITE` 1 fd 1 | served | served |
| export: `render_all` into an encoder sink + `SYS_PATH_WRITE` | not in Cut 1 | — | — |

**Calls with no server today:**
- the sound sink on aarch64 (`SYS_AUDIO_*` refused by name, BP-ring3-17): Cut 1 runs on the wall clock there and
  counts the PCM through `CountOut`;
- the program's memory room as the kernel sees it: x86's APPFAULT ceiling (half the free kernel heap at launch,
  `memory.rs:4728-4737`, crossing it TERMINATES the program, `:4375`) and aarch64's kernel-heap frames (`xwin.rs:379`
  answers `-ENOMEM`, which the ring-3 heap turns into an allocation failure and the panic handler). Ring 3 can derive
  its window room (1.4), not these. Cut 1 needs none for the fixture; 0-B2 below;
  [R2: incomplete. aarch64 `sys_sbrk` maps each page at once from the KERNEL heap (`arch/aarch64/xwin.rs:377-418`,
  `alloc_zeroed` at `:275-280`), and there is no per-program ceiling (x86 has `xwin_ceil_arm`, `memory.rs:4728-4737`).
  The kernel heap is 48 MiB (`allocator.rs:42`). A program that takes it near empty leaves the NEXT kernel allocation
  to fail, which is `handle_alloc_error` and a kernel panic (`main.rs:2330`'s comment), not a ring-3 refusal. Today's
  `HEAP_BUDGET` of 52 MiB (`user-stria/src/main.rs:91`) can reach that. The missing ceiling is the seat's KERNEL
  finding AARCH64-SBRK-CEILING; ROUND 2 §R2.5 bounds Cut 1 below it.]
- the export's encoder sink (`STRIARENDER-EXPORTSINK`, owed upstream; Cut 2+3).

### 1.6 What Cut 1 does not cover

The editing face, keys beyond play/pause/seek/quit, the band, the export, the Quarry `.edl` door (0-E), 1080p (1.4),
reverse playback at depth on a tight budget (the renderer refuses it by name), sequences and title cards (the
fixture has neither; they compile and are not exercised), sound on aarch64, any metal run, real-time decode cost above
the fixture's 64x48, a second Stria thread, and the APPFAULT ceiling (0-B2).

---

## CUT 0 — what Cut 1 needs, then what the full editor needs

### 0.0 What Cut 1 cannot work without

1. **The render core on the executor's base.** `git merge-base --is-ancestor 848a7708c HEAD` must be true before the
   first commit (the seat lands or merges `origin/exec-rmbp-striarender`). Not an executor commit.
2. **The user-stria lock gains timeline_core's closure** (timeline_core, pixel_core, libm; audio_core, yuv_core and
   demux_core are already in it). `user-stria/Cargo.lock` is the program's own (its `[workspace]` table,
   `Cargo.toml:14`); `cargo metadata --locked` from `user-stria/` and the root and `unaos/` locks unchanged are the check.

[R2: both items corrected. Item 1: the precondition is `git merge-base --is-ancestor ae22e8e9d HEAD`. Item 2: libm is
already in the lock (`user-stria/Cargo.lock:40`); the additions are timeline_core, pixel_core and raw_core (pixel_core's
non-optional dependency, `pixel_core/Cargo.toml`), plus font_core as a direct dependency for title cards. pixel_core's
`svg` feature is off by default, so svg_core is not pulled in.]

Nothing in the kernel. Every item 0-A..0-J below is NOT needed by Cut 1; each says so with the reason.

### 0.1 For the full editor (later; each marked)

**0-A — the window surface over 288 x 288.** LATER (Cut 1 scales into 288 x 260).
- Present:
  - x86 `kernel/src/arch/x86_64/memory.rs:538-539` `pub const FB_WIN_MAX_W: u32 = 288;` / `pub const FB_WIN_MAX_H: u32 = 288;`,
    the assert `:561`, `win_pages_for` `syscall.rs:3298-3304`, the check in `sys_win_create` `:3573`, `WinEntry.pages: u8`
    `:3258`, `map_slot_fb_win`'s `debug_assert!(... pages <= FB_WIN_SLOT_SIZE / 4096)` `memory.rs:799`. WINDOWCAP3's band
    (`memory.rs:4601-4694`): region slots 4.. get one zeroed heap surface each at `OVF_OFF + k * FB_WIN_SLOT_SIZE`,
    VA-contiguous, `FB_WIN_ROWS` = (0x1000 - 0x40) / 0x20 = 126 rows (`:4615`).
  - aarch64 `arch/aarch64/boot.rs:101-102` (Pi) and `mmu_tegra_el0.rs:200-201` (Orin), their asserts `boot.rs:127`,
    `mmu_tegra_el0.rs:216`, `win_pages_for` `syscall.rs:12289-12295`, `sys_win_create` `:12407`, `WinEntry.pages: u8`
    `:12240`, the `debug_assert`s `boot.rs:852`, `:889`, `mmu_tegra_el0.rs:909`, `:943`. aarch64 has NO band: region slots
    stop at `FB_WIN_SLOTS` 4 inside one 2 MiB L3 (`boot.rs:94`, `:115-124`).
  - `video/wincap.rs:45` `const SURFACE_MAX: usize = 288 * 288 * 4;` and `:52` `WIN_COST = 2 * SURFACE_MAX + 4096`
    (the pacer's shadow and mirror, `video/wm.rs:2050-2051`, are sized per window by `surf_len`).
- Proposed: keep 288 as the SLOT geometry (the record's four slots at base + 0x5000 are what every shipped program maps).
  A window over one slot takes a RUN of `n = ceil(w*h*4 / FB_WIN_SLOT_SIZE)` consecutive band rows, backed by ONE
  contiguous heap surface of `n * FB_WIN_SLOT_SIZE` (the band is VA-contiguous already); the info row of the run's first
  slot carries its offset and `pages`; the other rows of the run are marked taken. The edge limit is the panel's, not a
  literal (R90): `w <= work_w`, `h <= work_h` in device px (`wm::work_h`, used by `place_scale` `video/wm.rs:23818`), and
  memory is wincap's (`WIN_COST` per window from its own `surf_len`).
  - `syscall.rs:3298-3304` before:
    ```
    fn win_pages_for(w: u32, h: u32) -> Option<usize> {
        use crate::arch::x86_64::memory::{FB_WIN_MAX_H, FB_WIN_MAX_W};
        if w == 0 || h == 0 || w > FB_WIN_MAX_W || h > FB_WIN_MAX_H {
            return None;
        }
    ```
    after:
    ```
    fn win_pages_for(w: u32, h: u32) -> Option<usize> {
        let (mw, mh) = crate::video::wm::surface_edge_max(); // the work area in device px (R90): no literal edge
        if w == 0 || h == 0 || w > mw || h > mh {
            return None;
        }
    ```
    and `:3573` the same pair; `sys_win_create` chooses `fb_win_ensure_run(slot, n)` (new, beside `fb_win_ensure`
    `memory.rs:4642`) when `pages > FB_WIN_SLOT_SIZE / 4096`.
  - `WinEntry { pages: u8 }` -> `pages: u32` (both arches): a 2880 x 1800 surface is 5,063 pages.
  - `wincap.rs:52` before `pub const WIN_COST: usize = 2 * SURFACE_MAX + 4096;` after
    `pub fn win_cost(surf_len: usize) -> usize { 2 * surf_len + 4096 }`, with `SURFACE_MAX` kept as the admission floor.
  - aarch64: port WINDOWCAP3's band into the extension GiB above the ELF window (`xwin.rs`, `EXT_BASE + USER_XWIN_OFF +
    USER_WINDOW_BYTES`), its own arc; `win_pages_for` / `sys_win_create` as x86.
- Breaks for other programs: nothing that asks for <= 288 (same slot, same VA, same info row). A program that today
  asks for more gets a window instead of `-EINVAL`; the `tests ring3win` / abiprobe leg `create(289,10) -> -EINVAL`
  (`arch/aarch64/syscall.rs:15114`, `:15310`) changes meaning and must move to an edge past the work area. Kernel heap
  cost grows only for large windows (2 x surface for the pacer).
- Guarded files: none (una-abi does not state 288, `una-abi:230-232`).

**0-B — the ELF window (64 MiB) against the renderer and the decoders.** LATER (1.4: Cut 1 fits at 640x360 and below).
- Present: `una-abi/src/lib.rs:1205` `pub const USER_WINDOW_BYTES: u64 = 64 << 20;`, its test `:1224`
  `assert_eq!(USER_WINDOW_BYTES, 67_108_864);`, `XWIN_BYTES` x86 `memory.rs:4156`, aarch64 `xwin.rs:49`, arroyo's copy and
  `unaos/scripts/window-parity.sh`. The live limit on x86 is already derived: APPFAULT's ceiling = half the free kernel heap
  at launch, never above the window (`memory.rs:4728-4737`). The kernel heap itself is a constant (`allocator.rs:40` 256 MiB,
  `:42` 48 MiB), and ring-3 frames come from it (`xwin_map_page`), which is the R90 question under this one (open point 3).
- Proposed: the window is address space, not a resource: size it from the slot's layout and let the ceiling govern.
  x86: the window, the band and the classic 2 MiB share one PD (1 GiB, `memory.rs:4619`). Before:
  `pub const USER_WINDOW_BYTES: u64 = 64 << 20;` after:
  `pub const USER_WINDOW_BYTES: u64 = (1 << 30) - USER_XWIN_OFF - USER_BAND_BYTES;` with
  `pub const USER_BAND_BYTES: u64 = ((FB_WIN_ROWS_ABI - 4) * 0x5_1000).next_multiple_of(2 << 20)` (WINDOWCAP3's band,
  published so the kernel asserts against it), test `:1224` updated, arroyo and `window-parity.sh` follow. aarch64: the
  extension GiB has the same shape; `IMAGE_CAP` keeps `min(window, heap / 4)`.
- 0-B2 (needed by 0-B): publish the room. A program whose heap crosses the x86 ceiling is terminated, so a window larger
  than the ceiling is only usable with the ceiling known. Additive, una-abi tail: `SYS_MEM_ROOM() -> bytes` = min(ceiling,
  window) minus the heap, x86 from `XWIN_CEIL` (`memory.rs:4724`), aarch64 from `heap_census` free / 2 (the x86 rule) until
  aarch64 arms a ceiling of its own. Number: the next free at the executor's base (77 at `7fd88b63d`) [R3: 79, the number the seat's kernel memory job reserves]. STRIA's budget
  (1.4) then reads `room = min(window room, SYS_MEM_ROOM())`.
- Also LATER, user-stria only: the heap's power-of-two classes double a raster's cost (8,294,400 B takes 16 MiB [R2:
  WRONG — 8,294,400 B rounds up to the 8 MiB class (2^23 = 8,388,608), less than 2 %; a 1280x720 raster, 3,686,400 B,
  takes 4 MiB; the class cost per size is in ROUND 2 §R2.5]) and top
  out at 32 MiB (`heap.rs:19-20`); a page-run path for blocks over 1 MiB (exact pages, a free list by page count) is the
  user-side half.
- Breaks: a larger window costs nothing until used (page tables are taken on touch, `una-abi:1201-1204`). Every
  program's `room` grows; the ceiling still bounds each one. `tests ring3win`'s past-cap probe moves with the value.
- Guarded: una-abi (value change and one appended verb). Listed in GUARDED EDITS.

**0-C — modifier state in the key payload.** LATER (read-only play binds no modifier).
- Present: `una-abi:397-401` (the KEY payload is `[7:0]`, "carries no modifier field"); x86 `pack_input`
  `syscall.rs:5617` `Event::Key(b) => (INPUT_EV_KEY_DOWN, b as u64),`; aarch64 `:13171` the same. The kernel face reads
  `keymap::shift_held` / `option_held` (`video/keymap.rs:488`, `:514`), and `command_held` (`:520`) exists.
- Proposed (no keymap.rs or xhci edit): the payload's `[15:8]` carries the ROLES held at the press, built in both
  `pack_input`s from the three public readers:
  before `Event::Key(b) => (INPUT_EV_KEY_DOWN, b as u64),`
  after `Event::Key(b) => (INPUT_EV_KEY_DOWN, b as u64 | (crate::video::keymap::roles_byte() as u64) << 8),`
  where `roles_byte()` is a NEW fn outside keymap.rs (in `video/clipboard.rs`, the file that already owns the ring's
  action values): `shift_held() as u8 | (option_held() as u8) << 1 | (command_held() as u8) << 2`. KEY_UP keeps `[7:0]`
  only (a release cannot know the press's modifiers, una-abi:499's rule).
- Breaks: none read. Every KEY reader at `7fd88b63d` takes the low byte: user-stria `main.rs:804`, user-aether
  `chrome.rs:1184-1196` and `main.rs:861/883`, user-lumen `main.rs:751/2880`, user-una `main.rs:1073-1074`, user-midden
  `main.rs:963-964/1888`, user-vug `main.rs:2441/2491` (`& 0xFF`), user-pulse `main.rs:786` (`& 0xFF`). The roles are
  sampled at pack time, not at the HID report (the same timing the kernel face's `press_mods` has).
- Guarded: una-abi doc + two consts + one helper. Listed.

**0-D — media keys to a ring-3 player.** LATER.
- Present: `video/fnrow.rs:89` `FnAct::Media(k) => super::player::media_key(k),`, `drivers/bt/avctp.rs:312`
  `crate::video::player::media_key(k);`, the door `video/player.rs:175-179`; `fnrow.rs:143`'s witness reads
  `player::media_take`.
- Proposed (no player.rs edit): both call sites call a new `video::mediakeys::press(k)` that posts
  `INPUT_EV_ACTION` 54 / 55 / 56 (media-previous / play-pause / next; appended after Help 53, `clipboard.rs:421`) to the
  slot owning the window of the first registrant of `video/*` (`fs/assoc.rs:84`'s order), and calls `player::media_key(k)`
  when no ring-3 owner runs, until Cut 4 deletes the Player. The owner rule is a seat decision (open point 5).
- Breaks: the fnrow witness keeps passing while the Player is the fallback; at Cut 4 it reads the ring.
- Guarded: una-abi doc (the action list, `una-abi:436-441`). Listed.

**0-E — an `.edl` file type and its opener.** LATER (Cut 1 opens by argv and by a mailbox path; the type would also
route a Quarry double-click while the kernel Player still plays `.edl`, `video/player.rs:967` `vid::wants`, which is
two players of one file).
- Present: `unaos/libs/sys/type_core/src/lib.rs:62-120` `EXT_TABLE` has no `edl`; the sniff runs first and an EDL is
  text, so `sniff_text` (`:212-222`) answers `text/plain` before any extension row (`kernel/src/fs/filetype.rs:8-12`).
  `user-stria/res/app.res` `doctypes` lists no EDL type.
- Proposed: type_core gains `pub const TEXT_EDL: &str = "text/x-cmx3600-edl";`, `looks_edl(b)` (the first non-blank line
  starts `TITLE:`, the CMX 3600 head timeline_core writes, `timeline_core/src/edl.rs:393`), `sniff_text` tests it before
  Markdown, and `("edl", TEXT_EDL)` in `EXT_TABLE`; `app.res` doctypes append `text/x-cmx3600-edl`; under `stria`,
  `stria_first` (`fs/assoc.rs:1264`) already puts STRIA.ELF first for a type it declares. Lands with Cut 2+3 (the kernel
  Player's `.edl` arm goes in the same landing).
- Breaks: a file whose first line starts `TITLE:` types as an EDL, not text/plain; Tabula's text opener no longer gets it
  by default.
- Guarded: none (type_core is shared but not on the list; bandy reads type_core and needs no edit).

**0-F — demux_core's window for piecewise reads.** LATER (Cut 1 reads each reel whole, under `FILE_CAP` 24 MiB).
- Present: `Demuxer::open(data: Vec<u8>)` `demux_core/src/lib.rs:306` and `open_indexed(data: Vec<u8>)` `:729` both hold
  the whole file (`data: Arc::new(data)`, `:745`); `read_span` reads `&self.data` (`:823-843`); an indexed window only grows
  (`load_next`, `:798-821`; DEMUXSEEK-WINDOW, handlers.md §5).
- Proposed: a byte source trait in demux_core, `pub trait ReadAt { fn len(&self) -> u64; fn read_at(&mut self, off: u64,
  out: &mut [u8]) -> Result<usize, Error>; }`, an `open_indexed_from(r: Box<dyn ReadAt>)` that reads the headers and the
  index only and each span on demand, packets copied out of the span's bytes, and eviction of spans behind the cursor.
  Ring 3's `ReadAt` is `sys::path_read` at an offset (`sys.rs:88`, 32 KiB a call, `PATH_IO_MAX` `una-abi:1307`).
  `open` / `open_indexed(Vec)` stay for the host and the kernel.
- Breaks: none (additive).
- Guarded: none.

**0-G — a microsecond clock.** LATER (the renderer's steps are frame ticks; ms is enough to play).
- Present: `SYS_GETINFO` ticks at 1000 Hz x86 / 250 Hz aarch64 (`una-abi:572-575`). x86 never sets CR4.TSD
  (`kernel/src/arch/x86_64/mod.rs:152-153`), so ring 3 may `rdtsc`, but the TSC rate is not published. aarch64:
  `CNTKCTL_EL1` is not written anywhere under `arch/aarch64` (grep at `7fd88b63d`), so EL0 access to `CNTVCT_EL0` is the
  firmware's state, not read.
- Proposed: none until the present-cost measure is owed in ring 3; then one additive word (the counter rate) beside 0-B2.

**0-H — the window title.** LATER.
- Present: the title is the program's launch name, stamped by the kernel (`striaapp.rs:78`
  `wm::app_name_arm_launch`); no ring-3 door to set it was found.
- Proposed: not designed here; a title verb is una-abi (guarded) and is for the face, which names the EDL in its band.

**0-I — the system volume verb.** LATER. No new ABI: `system.audio.volume` (0..16, `prefs_core/src/schema.rs:287`) is a
`system` row ring 3 may set (`prefs_core/src/cap.rs:114`) through `BUS_VERB_PREF_SET` over `vein_ring3`. Whether a set
moves the mixer's master live (`video::status::set_volume`) is not read (open point 6).

**0-J — Home / End.** LATER, and no ABI is missing: Home and End are bound with no modifier to `CursorLineStart` /
`CursorLineEnd` (`video/theme.rs:419-420` and `:501-502`, both tables), which reach ring 3 as `INPUT_EV_ACTION` 15 / 16
(`video/clipboard.rs:399-400`, both `pack_input`s). The HID byte table keeps `(0, 0)` for 0x4A / 0x4D
(`drivers/xhci/mod.rs:127`, `:130`). The face reads the two actions. Delivery to a focused ring-3 window was not run.

---

## GUARDED EDITS

**Cut 1: none.** Cut 1 edits `user-stria/` (not guarded), `kernel/src/striaapp.rs` (not guarded), the ledger and this
evidence directory. It does not touch una-abi, keymap.rs, xhci/mod.rs, player.rs, quartzite, bandy, text.rs or
audio_core (audio_core is linked unchanged; `r3-audio-core-mix.md`).

The later items, every changed line:

1. una-abi (0-C), `una-abi/src/lib.rs:397-399`. Before:
   ```
   /// A key PRESS. Payload `[7:0]` = ASCII, or one of the `KEY_*` C0 arrow codes, or a [`KEY_CTRL_DIGIT`] / [`KEY_CTRL_TAB`] /
   /// [`KEY_CTRL_ENTER`] chord byte or [`KEY_PGUP`] / [`KEY_PGDN`] (`0x80..=0x90`: the payload carries no modifier field, so a modified key the ring must tell apart presses as
   /// a byte of its own).
   ```
   After:
   ```
   /// A key PRESS. Payload `[7:0]` = ASCII, or one of the `KEY_*` C0 arrow codes, or a [`KEY_CTRL_DIGIT`] / [`KEY_CTRL_TAB`] /
   /// [`KEY_CTRL_ENTER`] chord byte or [`KEY_PGUP`] / [`KEY_PGDN`] (`0x80..=0x90`: a modified key the ring must tell apart presses as
   /// a byte of its own). `[15:8]` = the modifier ROLES held at the press ([`KEY_MOD_SHIFT`], [`KEY_MOD_OPTION`],
   /// [`KEY_MOD_COMMAND`]; read with [`input_ev_key_mods`]); a reader of `[7:0]` alone sees the byte it always saw.
   ```
   Appended after `una-abi/src/lib.rs:528` (the `KEY_PGDN` assert):
   ```
   /// STRIAHOME 0-C: the role bits of an `INPUT_EV_KEY_DOWN` payload's `[15:8]`.
   pub const KEY_MOD_SHIFT: u8 = 1;
   pub const KEY_MOD_OPTION: u8 = 2;
   pub const KEY_MOD_COMMAND: u8 = 4;
   /// The roles of a KEY_DOWN payload (0 on a KEY_UP).
   pub const fn input_ev_key_mods(payload: u64) -> u8 {
       (payload >> 8) as u8
   }
   ```
2. una-abi (0-D), the `INPUT_EV_ACTION` doc, the line ending `` `50` start (WINKEY B665, appended 2026-10-19: the Windows
   key alone — reserved for ring-3 delivery, not emitted by the kernel yet). `` (`una-abi:439`). After: the same line
   followed by `` `51` undo, `52` redo, `53` help; `54` media-previous, `55` media-play-pause, `56` media-next (STRIAHOME 0-D,
   delivered to the media owner). `` (51..53 are in `clipboard.rs:421` and missing from the doc today.)
3. una-abi (0-B), `una-abi/src/lib.rs:1205` before `pub const USER_WINDOW_BYTES: u64 = 64 << 20;` after
   `pub const USER_WINDOW_BYTES: u64 = (1 << 30) - USER_XWIN_OFF - USER_BAND_BYTES;` plus the `USER_BAND_BYTES` const
   above it; `:1224` before `assert_eq!(USER_WINDOW_BYTES, 67_108_864); // WINDOW2 (B361): 64 MiB` after
   `assert_eq!(USER_WINDOW_BYTES + USER_XWIN_OFF + USER_BAND_BYTES, 1 << 30); // STRIAHOME 0-B: the slot's PD, less the band`.
4. una-abi (0-B2), appended at the tail: `/// STRIAHOME 0-B2: SYS_MEM_ROOM() -> bytes the caller's heap may still grow
   (its ceiling or its window, the lower) / -errno.` and `pub const SYS_MEM_ROOM: u64 = 77;` [R3: 79] (the next free number at the
   executor's base), with the number added to the syscall list the uniqueness assert reads if one exists at that base.

keymap.rs, xhci/mod.rs, player.rs, quartzite, bandy, text.rs, audio_core: no line in any item. 0-C reads keymap's three
public readers from outside the file; 0-D calls `player::media_key` unchanged; 0-J needs no xhci row.

---

## Order of commits (Cut 1; each type-checks on both arches by `./arroyo check`, whose `USER_CHECK_MATRIX` carries
user-stria x86_64 and aarch64, `unaos/arroyo:6405` and `:6420`)

[R2: SUPERSEDED, whole, by ROUND 2 §R2.8. In round 1, C3 adds `edl/` files but `mod edl;` lands only in C4, and
`media::planes` stays private while C3 would need it, so those commits would not type-check as listed.]

Precondition: `git merge-base --is-ancestor 848a7708c HEAD` (0.0 item 1).
1. `user-stria: STRIAHOME C1 — link timeline_core's render core` — `Cargo.toml` dep `timeline_core = { path =
   "../../libs/media/timeline_core", default-features = false, features = ["render"] }` and `font_core = { path =
   "../../libs/text/font_core" }`; `Cargo.lock`. No code uses them yet. Record the two ELF sizes against 12 MiB.
2. `user-stria: STRIAHOME C2 — VDec hands owned planes beside the scaled picture` — `media.rs` only (1.2). `tests stria`'s
   wire unchanged is its check at the end.
3. `user-stria: STRIAHOME C3 — the EDL source over demux_core reels` — `src/edl/mod.rs`, `src/edl/source.rs` (1.2).
4. `user-stria: STRIAHOME C4 — play an .edl through the renderer` — `src/edl/play.rs` (sinks 1.3, clock, budget 1.4),
   `main.rs` (`open`'s `.edl` arm, the loop arm, `Clock` factored out of `Session::clock`).
5. `stria: STRIAHOME C5 — tests striaedl` — `main.rs` `--selftest edl` (below), `kernel/src/striaapp.rs` (`run` shared,
   `register("striaedl", ...)` in `ensure`), the ledger row at the end of `docs/dev/LEDGER.md`, BP-handlers-14's clause
   naming the ring-3 face, evidence beside this file.

Size: about 1,000-1,400 lines added to user-stria (source ~500, play ~300, self-test ~300, media.rs refactor ~80) and
~40 to striaapp.rs. Not measured.

## The test

[R2: SUPERSEDED, whole, by ROUND 2 §R2.7. Facts that were wrong: user-stria has no utp1 decoder (`media.rs:119-133`);
utp1's timescale is fps x 1000 (`demux_core/src/build.rs:227`, `:286-287`), so `pts + 1` is 40 µs, inside the
renderer's half-tick tolerance (`tol = tl.tb.to_ns(1) / 2`, `render.rs:361`; the pick `render/video.rs:269-287`),
and that mutation could not turn the test red; `render_all` loops until a sink takes everything (`render.rs:486-489`),
so a wall-paced `CountOut` would busy-wait; `Report::pcm_frames` sums run spans whatever the sink took (`render.rs:492`,
`:537`); `shown + dropped == steps` is an identity of the walk itself (`render.rs:338-351`), true whatever the source does; and `Budget::bytes(1)` tests the core's
check (`render/video.rs:137-139`), not Stria's.]

**`tests striaedl`** (kernel spawner in `striaapp.rs`, registered in `ensure`; run at boot by
`UNAOS_STRIA=1 ./arroyo test`; read with `awk 'index($0,":: STRIAEDL:")' target/serial*.log`).

STRIA.ELF `--selftest edl`:
1. Writes two utp1 reels with sound (`demux_core::build`, the kernel fixture's shape `video/player.rs:1300-1320`:
   64x48, 40 frames at 25 fps, keyframe every 10, ordinals from 1000 / 2000, 48 kHz stereo PCM16 squares) and one EDL
   (a cut A -> B and a dissolve) to `/home`, else `/` (nle_fx's order, `player.rs:1362`), through `SYS_PATH_WRITE`.
2. Opens the EDL through the same `edl::open`.
3. Offline leg: `render_all` into a tap that decodes the utp1 ordinal from the presented pixel at (0, 0) (`Picture::rgba_into`
   for utp1 writes `[ord & 0xFF, ord >> 8, src, 255]` on every pixel) and a `CountOut`; expected per cut step is the
   closed form from the numbers the self-test wrote (`base + in + (out_t - rec_in)`), per dissolve step pixel_core's
   blend of the two at weight (k+1)/(d+1), written out in the test; `pcm` expected = `end_ticks * 48000 / 25`.
4. Live leg: the same EDL under the clock (1.1): every shown frame agrees, `shown + dropped == video steps`.
5. Room leg: `Budget::bytes(1)` -> `Error::Room { what: "picture" }` named.
6. Wire: `:: STRIA: edl end -> PASS steps=<n> offline=<a>/<n> live=<a>/<s> dropped=<d> pcm=<p>/<want> clock=<audio|wall> room=picture heap_peak_kib=<k> ::`.
The kernel prints `:: STRIAEDL: image=/apps/STRIA.ELF window=elf steps=<n> offline=<a>/<n> live=<a>/<s> pcm=<p>/<want> -> PASS|FAIL|SKIP ::`.

**Mutation that turns it red** (run once by the executor, then reverted): in `user-stria/src/edl/source.rs`, the video
run's `pull`, `pts_ns = track.to_ns(p.pts)` -> `track.to_ns(p.pts + 1)`. Every picture is one tick late, the
renderer's pts pick holds the previous frame, `offline=` falls below `n` and the line reads FAIL.

Owners (R39): x86 `arroyo test` by the x86 seat; `kernel8-test` and the virt legs by the Pi seat; the Orin `check`
compiles only.

## What the kernel loses at the later landing

Counts at `7fd88b63d` (equal to MAP's at `aa5dcc04a`):
- Cut 2+3: `video/vplay.rs` EDITOR 4,390 + TEST 444; `video/player.rs` EDITOR door 181 + `nle_fx` 1,024;
  `video/export.rs` 872 (whole file); `audio/mixer.rs` `videoplayer` parts at `:85`, `:123`, `:1093-1205` (115 lines);
  the `shell.rs` `nle` verb arm. About 7,026 lines.
- Cut 4: the rest of `player.rs` (2,492 - 181 - 1,024 = 1,287) and of `vplay.rs` (PLAYER 1,317, of which ~350 move to a
  new `video/poster.rs` for Quick Look); `drivers/hda_play.rs`'s Player tail (not counted). About 2,254 lines net.
- Together: `vplay.rs` 6,151 + `player.rs` 2,492 + `export.rs` 872 + mixer 115 = 9,630 lines leave; ~350 come back as
  `poster.rs`; ~9,280 net, before hda_play and the fixtures that name `player` (MAP §4).
Cut 1 removes nothing from the kernel and adds ~40 lines (the fixture). [R2: zero kernel lines; ROUND 2 §R2.7.]

## Open points not settled from the code

1. `design.md` §2 and §6 at `848a7708c` name `Options { raster }` and `Renderer::new(.., &mut Cache)`; the built
   `render.rs:238-243` has `Options { rate, proxy }` and no cache argument, and the raster is the first video reel's size
   (`render.rs:273-293`). `memory.md`'s 640x360 preview row is therefore reached only with reels of that size or by a source
   that reports a smaller `VideoFacts` and scales its own pictures. Whether Stria should do the latter (a window-sized
   preview raster) is the seat's decision; it lowers rasters and pictures, not decoder reserves.
   [R2: at `ae22e8e9d` `Options` is still `{ rate, proxy }` (`render.rs:237-243`) and `Renderer::new` takes no cache and
   takes the schedule's index on its own (`:273`). The cloud seat reports a later C5 (SR1385, not on origin) that adds
   `Options.raster`. ROUND 2 does not design on it; §R2.5 names it as the later road.]
2. The `black` raster (`render.rs:294`) and the presented `Vec` are outside the renderer's `Budget`; 1.4 counts them.
3. Ring-3 frames come from the kernel heap, itself a constant (`allocator.rs:40-42`); R90's reading for user memory
   (frames from physical memory beyond the kernel heap) is not designed here.
4. The x86 APPFAULT ceiling is not readable from ring 3 (0-B2). Cut 1 sizes its budget from the window; if the kernel heap
   has less than about 2 x (break + budget) free at launch, a large EDL crosses the ceiling and is terminated. The fixture
   does not reach it.
5. Media-key ownership (which ring-3 program receives play/pause when none is focused).
6. Whether `system.audio.volume` set over the bus moves the mixer's master live.
7. Whether `INPUT_EV_ACTION` 15 / 16 reach a focused ring-3 window on both arches (bindings read; not run).
8. The aarch64 window band (0-A) has no design of its own here; it is its own arc.
9. The ELF size with timeline_core + font_core + pixel_core against aarch64's 12 MiB `IMAGE_CAP`: not measured (C1 records it).
10. R142 is not a row in RULINGS.md at `7fd88b63d` or `origin/main`; its quote here is as the seat relayed it.

---

# ROUND 2 (after MEASURE: FAIL of `3b06dbf7f`)

Read at: this tree `exec-striahome` @ `3b06dbf7f` (user-stria, kernel, una-abi, audio_core, demux_core, builder), and
the COMPLETE render core `origin/exec-rmbp-striarender` @ `ae22e8e9d` (read with `git show`). Here `render.rs` and
`render/*.rs` mean that tip, and `ring3-call-table.md` means
`docs/dev/evidence/wave36-seat/striarender/ring3-call-table.md` at `ae22e8e9d`. Nothing was built or run. The
fixture's numbers come from reading the pinned sample (`TEST.WEBM`, sha256 `834dbada…ed59`, 219,229 B) with a
read-only EBML walk in the designer's scratch.

ROUND 2 supersedes round 1's §1.1 steps 4-5, §1.2, §1.3, §1.4, §1.6, "Order of commits", "The test" and the
"Mutation" paragraph. §1.5 stands as corrected in place. The ALIGN table and Cut 0 stand as corrected in place. Seat
decisions 1-11 and the coordinator's later additions are folded in below; each section names the decision it serves.

## R2.1 The render core at `ae22e8e9d`: what STRIA.ELF implements and calls

| item | at `ae22e8e9d` | Stria's answer (where) |
|---|---|---|
| `Picture` (`pts_ns`, `size`, `bytes`, `rgba_into`) | `render.rs:38-47` | `media::Pic = Rc<media::Planes>` (R2.2) |
| `VideoRun` (`pull`, `track_size`, `origin_ns`, default `proxied` / `stood_in`) | `:50-66` | `edl::source::VRun` (R2.2) |
| `AudioRun` (`rate`, `origin_ns`, `read -> Result<Option<(Option<i64>, usize)>, Error>`, default `stood_in`) | `:69-82` | `edl::source::ARun` (R2.2) |
| `VideoFacts { w, h, origin_ns, pic_bytes }`, `AudioFacts { rate, channels, origin_ns, preroll }`, `SeqFacts`, `Facts` | `:84-124` | `Reels::facts` (R2.2) |
| `Source: SourceIndex` (`facts`, `open_video`, `open_audio`, `title`, `seq_usable` / `seq_exists` / `seq_skipped` / `seq_skip` / `seq_kept` / `seq_read`, `event`) | `:137-163` | `edl::source::Reels` (R2.2) |
| `FrameSink` (`present`, `wanted`, `stop`), `PcmSink` (`write`, `taps`, `track`) | `:166-188` | `WinOut`, `AudioOut`, `CountOut` (R2.3) |
| `Error` (`Schedule`, `NoSource`, `NoStream`, `Demux`, `Decode`, `Format`, `Short`, `NoSize`, `Room`) | `:191-203` | the source returns the core's `Error`; VDec's `String` maps to `Error::Decode(s)` |
| `Options { rate, proxy }`; `Renderer::new(tl, range, &S, &dyn SourceIndex, Budget, Options)` (no cache; the index is its own argument) | `:237-243`, `:273` | `Renderer::new(&tl, t..end, &reels, &reels, Budget::bytes(b), Options { rate, proxy: false })` |
| `size`, `format`, `report`, `refusals`, `steps` | `:300-320` | the band, the wire, the self-test |
| `video(&mut S, Option<now>, &mut dyn FrameSink) -> Video` | `:325-352` | the live pass |
| `render_all` | `:383-407` | not called by Stria in Cut 1 (it loops until a sink takes everything, `:486-489`); the export is Cut 2+3 |
| step API: `next_step() -> Option<Next>`, `Next::Video(Step)` / `Next::Audio(Step, ri)`, `frame(&mut S, &Step)`, `audio_run(ri)`, `run_pcm(&mut S, ri, taps)`, `report_mut()` | `:411-462`, `:566-571` | the self-test's offline leg (R2.7) |
| `sound(&mut S, &mut dyn PcmSink) -> Sound { Wrote, Full, End }` | `:523-562`, `:574-579` | the live pass |
| `format_of(tl, steps, &S, rate)` | `:610-612` | not needed: Stria reads `r.format()` after `new` |
| the audio open rule: the keyframe at or before `t - preroll` (or the schedule's `seek` when `preroll == 0`) | `render/sound.rs:173-186` | `Reels::keyframe_ns` + `open_audio` |
| the pick: first picture within `tol = tl.tb.to_ns(1) / 2` of the target, earlier ones run up, a later one holds the last | `render.rs:361`; `render/video.rs:267-287` | the self-test's expected table (R2.7) |
| the picture admission (`Room { what: "picture" }`, live or not) | `render/video.rs:136-139` | a stop on the window and the wire (R2.4) |
| `Budget::bytes` / `fits` / `free` | `render/budget.rs:16-32` | R2.5 |

The ring-3 calls are as listed in `ring3-call-table.md` at `ae22e8e9d`, with the servers named in round 1's §1.5
(corrected in place). Two of its cells differ in Cut 1. "open EDL": `Options.rate` is `None` here (R2.4), not
`Some(48000)`. "source": `seq_read` is not reached, because Cut 1 refuses image sequences (R2.2). The cells "export"
and "refusals" are unchanged.

## R2.2 The source: `user-stria/src/edl/source.rs` (decision 6, the coordinator's VideoRun/AudioRun/pre-roll additions)

**Reels.** `edl::open` reads the EDL (`sys::read_file`, `FILE_CAP`), then `EditorState::open(text, 25)`
(`timeline_core/src/editor.rs:65`). It resolves each reel by vplay's rule (round 1 §1.2 item 2): a title stays a
title, and a reel becomes `<dir>/<reel>` + the first of `.MP4 .WEBM .MKV .WAV` that `sys::stat_size` finds.
- **Image sequences are REFUSED BY NAME in Cut 1:** `:: STRIA: open path=<p> -> FAIL reason=sequence-unsupported
  reel=<r> ::`, and the window says it. A sequence needs a directory listing, and ring 3 has no readdir syscall; its
  one listing door is `BUS_VERB_LS` over the bus (`una-abi:645`). Cut 1 does not add that client. So `Reels::seq_*`
  answer `false` / `None` / `Err(Error::Decode("image sequences are not read in Cut 1"))`, and `facts` never reports
  `seq`, so the renderer never calls them.
- **Reading and the run budget.** Each movie reel is read whole once (`FILE_CAP` 24 MiB, `main.rs:89`) and demuxed
  once (`Demuxer::open_wav` for `.WAV`, else `Demuxer::open`, `demux_core/src/lib.rs:306`). Every run takes a
  `Demuxer::share()` (`:367`), which COPIES the track and packet-order tables (`:367-376`). That copy is one of the
  costs not counted in R2.5.

**SourceIndex** (the host's arithmetic, `handlers/stria/src/nle.rs:277-292` at `ae22e8e9d`):
- `duration(src)` = the longest track's `duration_ns`, in whole ticks of `tl.tb` with 1 µs of slack.
- `keyframe_ns(src, kind, t_ns)` = `demux.keyframe_before(i, origin + t_ns)` (`lib.rs:563`) minus `origin`, where
  `origin` is that track's first pts in ns. Cut 1 reels are whole files, never `indexed()`, so no `load_at`.
- A container that marks audio sync points sparsely makes the reach back grow. That is the seat's DEMUXSEEK-WINDOW
  item and is not designed here.

**facts(src):**
- `VideoFacts { w, h, origin_ns, pic_bytes }`:
  - `w`, `h`: the track's size.
  - `origin_ns`: the min pts of `track_samples`, in ns (`Session`'s `vpts0` rule, `main.rs:329`).
  - `pic_bytes` is what one held picture costs IN THIS HEAP: the class cost of its three plane allocations plus the
    `Rc` box. VP8 and 8-bit H.264 (`u8` I420): `class(w*h) + 2*class(w*h/4)`. VP9, AV1, and H.264 whose avcC
    `profile_idc >= 110` (`u16` planes): `class(2*w*h) + 2*class(w*h/2)`. A 4:4:4 VP9 stream is learnt only at its
    first picture, and `Picture::bytes` then reports the real cost.
- `AudioFacts { rate, channels, origin_ns, preroll }`:
  - `rate` and `channels` come from `Source::info()` of one probe `audio_core::container::open_demuxed(share)`
    (`container.rs:58`), made at load and dropped.
  - `origin_ns` is the audio track's first pts in ns.
  - `preroll` is in FRAMES at `rate`: the codec's worst case, read from its header by audio_core's public parsers.
    Table below.

| codec (container) | `preroll` frames | where Stria reads the figure |
|---|---|---|
| Vorbis (WebM / Matroska) | the long block size / 2 = `(1 << (id[28] >> 4)) / 2` | `audio_core::container::xiph_split(&track.config)` (`container.rs:251`) gives the identification header; byte 28 holds both block-size exponents (Vorbis I identification header). TEST.WEBM: byte `0xb8`, long block 2048, **1,024 frames** |
| Opus (WebM / Matroska) | `3840 + pre_skip` at 48 kHz (80 ms + the header's pre-skip), converted to `rate` | `audio_core::opus::OpusHead::parse(&track.config)` (`opus/mod.rs:28`; `pre_skip` `:21`); the 80 ms is opus's own seek pre-roll (`opus/mod.rs:130-135`) |
| AAC (MP4) | 1024; 2048 when SBR is decoded at the doubled rate | `audio_core::aac::Asc::parse(&track.config)` (`aac/mod.rs:62`; `sbr` `:43`); one unit primes the MDCT (`aac/mod.rs:265-271`, `:395-401`) |
| MP3 (MP4) | 2 × samples per frame: 2 × 1152, or 2 × 576 for MPEG-2 / 2.5 layer III | `audio_core::mp3::Header::parse` of the first access unit's four bytes (`mp3/mod.rs:40`), `Header::samples` (`:60`); two frames (`mp3/mod.rs:1005-1008`) |
| PCM (WAV, Matroska, MP4) | 0 | — |

Too large costs a little decode; too small gives wrong samples.

**Why a wrong `preroll` changes no sample here.** Stria opens a run with audio_core's own seek, which primes the
decoder by itself:
- Vorbis: "a fresh decoder decodes packet k − 1 as the overlap pre-roll … bit-exact with the full decode",
  `container.rs:301-314`.
- MP3: two frames back, `mp3/mod.rs:1005-1009`.
- AAC: one unit, `aac/mod.rs:395-401`.
- Opus: 80 ms, `opus/mod.rs:130-135`.

So the decoder's inexact frames always lie before the key the renderer asked for. A wrong `preroll` value moves the
renderer's open by that many frames, and the frames past the key are the same either way. The fixture still holds
one reel with a non-zero pre-roll and a seek into it (R2.7, event 004 at 1.2 s). The fault the sound leg catches is
a misplaced landing (its mutation is in R2.7), not the `preroll` field.

**`open_video(src, key_ns, proxy)` → `VRun`:**
- Errors: `Error::NoSource(src)` for an unknown reel; `Error::NoStream(src, Video)` for a reel with no video.
- `proxy` is ignored: Cut 1 attaches no proxies.
- The open: `dmx = reel.demux.share()`, then `dmx.seek_track(i, origin + key_ns)` (`lib.rs:513`), then a fresh
  `VDec::new(&track)` (`media.rs:118`).
- If `VDec::new` refuses (`no-decoder codec=…`, `media.rs:133`; for example HEVC), the run is a STAND-IN. It returns
  one flat mid-grey 8-bit I420 picture at the track size per packet of the track, at that packet's pts, and
  `stood_in()` is true. So the core fires `Event::StandIn` (`render/video.rs:251-253`), and Stria prints
  `:: STRIA: edl standin reel=<r> why=<VDec's words> ::` once per reel.

**`VRun` as `VideoRun`:**
- `pull()`:
  - Reads `dmx.next_packet()` (`lib.rs:425`) for the track only. It prepends `track.frame_prefix` when there is one
    (`main.rs:508-515`'s rule) and calls `VDec::decode_pic(data, track.to_ns(p.pts))`.
  - `Ok(Some(planes))` returns `Some(Rc::new(planes))`. Pictures from H.264's reorder queue carry their own tag as
    `pts_ns`.
  - `Ok(None)` reads the next packet.
  - `Err(s)` returns `Err(Error::Decode(s))`.
  - At the track's end, one empty call (`decode_pic(&[], 0)`) drains H.264's queue, then `Ok(None)`.
- `track_size()` = `(track.width, track.height)`.
- `origin_ns()` = the reel's video `origin_ns` (the same value `facts` gives).
- `proxied()` = false (the default).
- `stood_in()` = true for a stand-in run, else false.

**`Pic = Rc<media::Planes>` as `Picture`.**
- `pts_ns` is on the reel clock: origin not subtracted (`render.rs:39`).
- `size()` is the picture's own.
- `bytes()` is the class cost of its three plane `Vec`s plus the `Rc` box. That is the truthful cost in this heap: a
  `u16` plane costs double. A picture held in two slots is counted twice: over, never under.
- `rgba_into(out)` = `media::Planes::rgba_into`. It is the SAME `yuv_core::scale::nearest_rows` + `yuv_core::to_rgba`
  (`Chroma::Nearest`, the `yuv_core::pick` of `Track::colour`) that `scale_then_convert` runs (`media.rs:71-90`),
  here at the picture's own size, written as straight RGBA. It lives in `media.rs`, so the private `planes` fn
  (`media.rs:61`) stays private.

**`media.rs` change** (C2, R2.8). The four codec arms of `VDec::decode` (`media.rs:160-243`) move into ONE private
`fn each(&mut self, data, pts_ns, f: &mut dyn FnMut(PicRef<'_>, i64) -> R) -> Result<Option<R>, String>`.
- `PicRef` is `U8(yuv_core::Picture<u8>)` or `U16(yuv_core::Picture<u16>)`, borrowed from the decoder.
- `decode` (the Player's scaled path) calls it with `want` + `scale_then_convert`, so it gains no copy.
- `decode_pic` calls it with `Planes::from_ref`, which copies VP8's borrowed planes; VP9, AV1 and H.264 frames are
  owned and are moved where the core API allows, else copied.
- One codec match, two callers.
- `gained(x: i64, gain: i32) -> i16` = `((x * gain as i64) >> 8).clamp(-32768, 32767)`. It is the one Q8 gain stage
  that `Sound::block` (`media.rs:365-366`) and `AudioOut` both call.

**`open_audio(src, key_ns, channels)` → `ARun`:**
- Errors: `NoSource`; `NoStream(src, Audio)` when the reel has no audio track that `audio_core::container::plays`
  accepts (`container.rs:48`); `Error::Format { src, rate, channels: reel_channels }` when the reel's channel count is
  not `channels` (the host's refusal; STRIA-CHANNEL-MAP is owed upstream).
- The open: `s = open_demuxed(reel.demux.share())` (an error becomes `Error::Decode(format!("{e:?}"))`), then
  `s.seek(samples(key_ns, rate) as u64)` (audio_core `Source::seek`, `lib.rs:199-207`):
  - `Ok(Some(p))` sets the first block's pts to `origin + ns(p.sample)`, where `ns(k) = k * 1e9 / rate`.
  - `Ok(None)` (no table) decodes from the top, and the first pts is `origin`.
  - `Err` becomes `Error::Decode`.
- Stria does NOT use `Decoder::seek`, which drops the residual to a ms target (`lib.rs:273-288`). The renderer places
  samples by pts, and its own `seat` discards what lies before the frame it wants (`render/sound.rs:121-131`).
- A reel whose sound audio_core does not play opens as a stand-in instead: `read` returns silence with `pts = origin`
  first, `stood_in()` is true, and the core counts it (`render.rs:512-517`).

**`ARun` as `AudioRun`:**
- `rate()` = `s.info().rate`; `origin_ns()` = the reel's audio origin.
- `read(out)`:
  - If a remainder is held, it copies `min(out.len() / ch, rest frames)` frames and returns `Some((None, k))`: a
    continuation with no gap.
  - Otherwise it calls `s.block(&mut pcm)` (`lib.rs:202`); `Ok(false)` returns `Ok(None)` and a zero-frame block reads
    the next. The planar block becomes interleaved `f32` at the decoder's own rate and `ch` channels: `pcm.flt[c][i]`
    when `pcm.float`, else `pcm.int[c][i] as f32 / (1u64 << (pcm.bits - 1)) as f32`. That is audio_core's own
    `get_f32` (`lib.rs:180-182`); it is private, and the fields are public (`lib.rs:155-161`). It copies what fits,
    keeps the rest, and returns `Some((first_pts.take(), k))`: `Some(pts)` for the run's first block, `None` after.
  - audio_core's blocks are contiguous, so `None` is the right continuation. There is one exception: a corrupt Vorbis
    packet "decodes to nothing" (`container.rs:289`), and everything after it plays early by that packet's length.
    That case is not covered.
- `stood_in()` as above.

**`title(text, style, w, h)`:** a `w x h` opaque card drawn by `font_core::ui` over DejaVu, read on the FIRST title
card only from `/system/fonts/`, then `/boot/system/fonts/` (user-lumen's `txt.rs:1-30` pattern). If no face is
found, the font8x8 grid the bar links draws it, and the wire says `title_font=font8x8`. The fixture has no title, so
the self-test reads no font.

**`event(e)`:**
- `StandIn` prints the line above.
- `Size { src, from, to, fit, adopted, switch }` prints
  `:: STRIA: edl size reel=<r> <W>x<H>-><w>x<h> fit=<name>|adopted switch=<0|1> ::` (the host's words,
  `nle.rs:2822-2829`).

## R2.3 The sinks and the surface (decision 5)

**`WinOut: FrameSink` (`edl/play.rs`).**
- `present(out_t, w, h, rgba)`:
  1. A `timeline_core::view::Canvas` of `VID_W x VID_H` (288 x 260), made ONCE per player (`view.rs:221`), is cleared
     to black and gets `blit_fit(&Still { w, h, rgba }, 0, 0, 288, 260)` (`view.rs:246`): the one letterbox fit over
     `yuv_core::scale::fit`, not a second scaler.
  2. The canvas is packed as 0RGB into `win.fb`'s video rect.
  3. `win.present_rows(0, VID_H)` runs.
- `wanted()` and `stop()` are the defaults.
- The tap the self-test uses records `(out_t, fnv1a64(rgba))` before the fit.

**`Win::present_rows(y0, y1)` (new, `main.rs` beside `Win::present` `:180-185`).**
1. Copy rows `y0..y1` of `fb` to the surface (`surf`, base + 0x5000) with `0xFF00_0000 |`, as `present` does.
2. THEN, only if `win.visible()` (`main.rs:187-189`), call `SYS_WIN_PRESENT_ROWS(id, y0, y1)` (`una-abi:266`). On
   `-ENOSYS` (`una-abi:708`), fall back to `SYS_WIN_PRESENT(id)` (user-vug's rule).

The rows reach the shared surface whether or not the window is visible, which the self-test's surface check needs.

**`AudioOut: PcmSink`** (a stream is open: x86 with a sink; `r3_open`'s limits are at `audio/mixer.rs:700-703`).
- `write(at, pcm)`:
  1. On the first call after an open, record `first_at = at`.
  2. Take at most `AUDIO_WRITE_MAX` (16 KiB, `una-abi:2727`) of whole frames.
  3. Pass each sample through `media::gained(x, gain)`. Gain and mute use the same Q8 stage as `Sound::block`, and a
     new gain reaches the next write.
  4. Call `SYS_AUDIO_WRITE(h, ptr, len)`.
- Results: `r > 0` adds to `fed` and returns `r / (2 * ch)` frames. `EAGAIN` returns 0. Any other code closes the
  stream and marks it dead (`Session::audio_fail`'s rule, `main.rs:403-406`); the wall takes the clock.
- The tap counts the frames taken and folds the bytes taken into an FNV-1a 64.

**`CountOut: PcmSink`** (no stream: aarch64's `refused=no-aarch64-sink`, x86 with no sink, a dead stream).
- `write` takes `min(pcm.len() / ch, due - taken)` frames, where `due = samples(elapsed wall ns since the renderer
  started, rate)`, and discards them.
- It counts and hashes exactly as `AudioOut`'s tap. So the live sound road runs, at the wall's pace, on both arches.

**The end of the sound.**
- After `r.sound()` answers `Sound::End` (`render.rs:530-531`), `AudioOut` writes the end mark once:
  `SYS_AUDIO_WRITE(h, 0, 0)` returning 0 sets `finished = Some(now)` (`main.rs:460-463`'s rule).
- The clock keeps reading `SYS_AUDIO_POS(PLAYED)` until `played >= fed` or `DRAIN_MS` passes (`main.rs:569-574`'s rule).
- Then the wall carries on from there.

## R2.4 The player in the program (decision 11's gaps)

**`main.rs`:**
- `cur: Option<Session>` (`:781`) becomes `cur: Option<Cur>`, where `enum Cur { Film(Session), Edl(edl::Player) }`.
- `open` (`:696-721`) sends a path whose extension is `.edl` (any case; vplay's `is_edl` rule, `vplay.rs:906`) to
  `edl::Player::open(&mut win, path, None)`, and every other path to `Session::open` as today. The `.edl` arm's wire
  lines:
  - `:: STRIA: open path=<p> edl=1 tracks=v<n>a<m> reels=<k> dur_ms=<d> size=<w>x<h> rate=<r|none> need_kib=<n> room_kib=<r> ::`
  - or `:: STRIA: open path=<p> -> FAIL reason=<r> ::`
- `trait Play { fn pos(&self) -> bar::Pos; fn set_playing(&mut self, on: bool); fn seek(&mut self, ms: u64); fn set_gain(&mut self, g: i32); }`
  is implemented by `Session` (delegating to `set_playing` `:646`, `seek` `:623`, `gain`) and by `edl::Player`.
- `Transport::key` / `click` / `said` (`:890-955`) take `&mut dyn Play` instead of `&mut Session`.
- `bar::paint` / `hit` / `over_control` (`bar.rs:44`, `:92`, `:116`) take `&bar::Pos { media_ms, dur_ms, playing }`.
  Those are the only three `Session` fields bar reads (`bar.rs:48`, `:58-68`, `:100-104`).
- The loop (`:840-869`) gets one `match` on `Cur`:
  - The `Film` arm is today's body.
  - The `Edl` arm calls `p.tick(now, &mut win)`, then paints the bar and sleeps as the film arm does.
- Esc, close, the mailbox and Up/Down/`m` (volume and mute through `set_gain`) are unchanged. A mailbox path opened
  while an EDL plays closes its stream first, as the film arm does (`:830-839`).

**`edl::Player` (`edl/play.rs`):**
- It owns the `EditorState`, the `Reels`, `r: Renderer<Reels>`, `t0` (the tick this renderer starts at), `end`
  (`tl.end_playing()`), the sinks, `playing`, `ended`, the clock state `wall0` and `paused`, and `budget_b` (R2.5).
- `tick(now_ms, win)` runs in this order, once per pass:
  1. If `playing` and `r.format()` is `Some((rate, ch))` and no stream is open and the stream is not dead, open one:
     `SYS_AUDIO_OPEN(rate, ch, 16)` once per renderer. A refusal or `h <= 0` marks it dead and uses `CountOut`.
  2. `r.sound(&mut reels, sink)` until `Sound::Full` or `Sound::End`.
  3. Compute `now` (the clock, below).
  4. `r.video(&mut reels, Some(now), &mut winout)`.
  5. Every new `r.refusals()` entry prints `:: STRIA: edl refusal out_t=<t> what=<w> need=<n> free=<f> ::` and goes
     on the band's text line.
  6. Done = `Video::End` and the sound drained (or no stream): set `ended`, `playing = false`, close the stream, print
     `:: STRIA: edl end shown=<n> dropped=<d> refusals=<r> clock=<audio|wall> ::`. That is NOT the `:: STRIA: end`
     line, so the kernel's watch prefix (`striaapp.rs:39`) never latches an EDL play; the watch prefix is unchanged.
  7. Any `Err(e)` from `sound` or `video` stops play: `:: STRIA: edl stop out_t=<t> error=<e:?> ::`, and the window
     says it (`say`). A `Room { what: "picture" }` from `render/video.rs:137-139` arrives here, live or not.
- **Options.** `rate: None`: the project rate is the first audio reel's own, so a one-rate EDL is not resampled. If
  that rate is outside `[AUDIO_RATE_MIN, AUDIO_RATE_MAX]` (`una-abi:2724-2725`), the renderer is rebuilt once with
  `Some(rate.clamp(..))`. `proxy: false`.
- **The clock** (R2's ticks; floor, never `Timebase::from_ns`, which rounds to nearest, `demux_core/src/lib.rs:155`):
  - With a live stream and `played = SYS_AUDIO_POS(h, PLAYED) > 0`:
    `now = floor((first_at + played) * tb.den / (rate * tb.num))` ticks. `first_at` is the stream frame of the first
    accepted write, an absolute frame of the renderer's stream (`span`'s `s0`, `render.rs:600-605`).
  - Played 0 and less than `AUDIO_WAIT_MS` since the open: `now = t0`, so the first picture holds.
  - Otherwise, the wall: `now = t0 + floor((now_ms - wall0 - paused_ms) * 1e6 * tb.den / (1e9 * tb.num))`.
- **Which seek opens audio.** Each of these builds a NEW renderer: Left / Right (±5 s), a bar click, resume after
  pause, and Space after the end (which restarts at 0, `Session::set_playing`'s rule `:651-655`). Each one:
  1. Closes the stream (`SYS_AUDIO_CLOSE`).
  2. Calls `Renderer::new(&tl, t..end, …)` with `t = floor(ms * tb.den / (1000 * tb.num))`, clamped to `0..end`.
  3. Sets `t0 = t`, `wall0 = now_ms`, `paused_ms = 0`, `first_at = None`, `fed = 0`, `finished = None`.

  The renderer opens its audio decoders at its first `sound()` call by the open rule (`render/sound.rs:173-186`), and
  the stream reopens at step 1 of the next pass. Pause closes the stream and stops the wall (`paused_ms` counts).
- `pos()` = `{ media_ms: now * 1000 * tb.num / tb.den, dur_ms: end in ms, playing }`.

## R2.5 ONE budget rule; the envelope per codec per arch (decisions 3, 4, 6, 7)

**The rule** (`user-stria/src/budget.rs`, new; used by `Session::open` AND `edl::Player::open`):
- `class(n)` = `n.next_power_of_two().max(16)`: the heap's class rounding (`heap.rs:68-79`).
- `cost(parts)` = Σ `class(part)` for each single allocation, plus the raw sum of the aggregated estimates.
- `admit(cost) -> Result<(), (need, room)>`: refuse when `cost > room()`.

`room()`, recomputed at each open:
- `top - SYS_SBRK(0)` (`kernel/src/arch/x86_64/memory.rs:4366`, `arch/aarch64/xwin.rs:379`), where
  `top = window_base + USER_WINDOW_BYTES - USER_STACK_MAX - 4096` (`una-abi:1205`, `:1209`; the largest stack a
  program may declare, and the guard page).
  - x86: `window_base = una_abi::USER_XWIN_VA_X86` (`una-abi:1200`).
  - aarch64: `window_base` is the link base `0x7840200000` (`user-stria.ld`).
- **aarch64 only**, further capped: `min(that, RING_KDF_M_KIB * 1024 - (SYS_SBRK(0) - brk0))`. [R3: SUPERSEDED — the cap is
  Stria's own named constant, not the KDF constant; ROUND 3 §R3.5.]
  - `brk0` is the break `budget::init()` reads as `_start`'s first statement, before any allocation.
  - `una_abi::RING_KDF_M_KIB` on aarch64 is 19 MiB (`una-abi:2460`). It is the one figure the ABI publishes for how
    much of the 48 MiB kernel heap one ring-3 program is lent (HOLOCRONARM, `una-abi:2446-2451`).
  - The app can learn nothing at run time: no syscall reports the kernel heap's free count, and `SYS_SBRK` answers
    `-ENOMEM` only when a frame is already missing (`arch/aarch64/xwin.rs:396-406`). So this cap is the bound.
  - **The stated aarch64 envelope of Cut 1 is the fixture alone** (R2.7). It stays so until the seat's KERNEL
    finding AARCH64-SBRK-CEILING gives aarch64 a per-program ceiling; Cut 1 does not design that ceiling.
- `HEAP_BUDGET` (`main.rs:91`) is DELETED.

`Session::open` keeps its need parts:
- `[len (class), w*h*bytes_per_px (raw), WORK (raw)]` (`main.rs:320`).
- It refuses through `admit` with today's reason word: `frame-over-heap … heap_kib=` becomes `room_kib=`.

`edl::Player::open`'s parts:
- Each reel file (class).
- `R` runs of decoder state: `w*h*bytes_per_px(codec)` raw (`media.rs:48-56`), with `R = min(video tracks, 4)` [R4: WRONG when the timeline has a mix or a stack: then R = 4, ROUND 4 §R4.3] (the
  core's live + mix + `STACK_UNDER` 2 slots).
- `WORK` (raw, `main.rs:93`).
- The core's need: `2 * R * pic_bytes` plus four `class(4*w*h)` (three working rasters and the `black` raster
  outside the core's count, `render.rs:294`).
- `b = room() - (files + decoder state + WORK) - class(4*w*h) - 3*(class(4*w*h) - 4*w*h)` is passed as
  `Budget::bytes(b)`. It is the same rule's remainder: the core counts its rasters raw (`render/video.rs:109-111`), so
  the class slack is taken off before handing it over.

**What is NOT counted.** That is why the table below is an ESTIMATE, not a bound; `WORK` (4 MiB) is the allowance
for these and is not measured:
- the order tables `Demuxer::share()` copies per run (`demux_core/src/lib.rs:367-376`);
- audio decoder state (Vorbis setup and codebooks, Opus/AAC state) and the sinc's tables;
- `run_pcm` / `sound` chunk buffers (`render.rs:440`, `render/sound.rs:211`);
- fonts (DejaVu, ~760 KB) and font_core's glyph cache after the first title card;
- `Shot::rgba`'s per-step `Vec` (`render/video.rs:80-90`) beyond the one raster the core counts;
- the presented `Vec` handed to `WinOut`;
- the heap's own waste. Classes never split, merge or return to the kernel; one free list per class
  (`heap.rs:9-12`, `:105-139`); a non-contiguous growth abandons the old tail (`heap.rs:120-123`); and a block over
  32 MiB cannot be allocated at all (`MAX_SHIFT` 25, `heap.rs:20`).

**The envelope** (designer's arithmetic, `class()` as above; no reel file included).
- "need" is the core's pictures and four rasters (classes), plus the app's decoder references (raw
  `bytes_per_px`, its own column, since that memory is the app's and not the renderer's), plus `WORK` 4 MiB.
- "left" is what remains for the reel files.
- room x86 ≈ 60.5 MiB: 64 MiB − 1 MiB stack − 4 KiB guard − 2 MiB image (not measured) − the 512 KiB `fb`.
- room aarch64 ≈ 18.5 MiB: 19 MiB − `fb`.

| codec, size, video tracks | pictures (2 per run) | decoder refs (app) | rasters (4) | need | x86: left | aarch64: left |
|---|---|---|---|---|---|---|
| VP8 320x240, 1 (the fixture) | 0.4 MiB | 0.4 | 2.0 | 6.8 | 53.7 | 11.7 |
| VP8 640x360, 1 / 3 | 0.8 / 2.2 | 1.3 / 4.0 | 4.0 | 10.1 / 14.2 | 50.4 / 46.3 | 8.4 / 4.3 |
| VP8 1280x720, 1 / 3 | 3.0 / 9.0 | 5.3 / 15.8 | 16.0 | 28.3 / 44.8 | 32.2 / 15.7 | refused / refused |
| VP8 1920x1080, 1 / 3 | 6.0 / 18.0 | 11.9 / 35.6 | 32.0 | 53.9 / 89.6 | 6.6 / **refused** | refused / refused |
| VP9 (u16) 320x240, 1 / 3 | 0.8 / 2.2 | 2.2 / 6.6 | 2.0 | 8.9 / 14.8 | 51.5 / 45.7 | 9.6 / 3.7 |
| VP9 640x360, 1 / 3 | 1.5 / 4.5 | 6.6 / 19.8 | 4.0 | 16.1 / 32.3 | 44.4 / 28.2 | 2.4 / refused |
| VP9 1280x720, 1 / 3 | 6.0 / 18.0 | 26.4 / 79.1 | 16.0 | 52.4 / 117.1 | 8.1 / **refused** | refused / refused |
| VP9 1920x1080, 1 / 3 | 12.0 / 36.0 | 59.3 / 178.0 | 32.0 | 107.3 / 250.0 | **refused** / **refused** | refused / refused |
| AV1 (u16) 320x240, 1 / 3 | 0.8 / 2.2 | 2.1 / 6.2 | 2.0 | 8.8 / 14.4 | 51.7 / 46.1 | 9.7 / 4.1 |
| AV1 640x360, 1 / 3 | 1.5 / 4.5 | 6.2 / 18.5 | 4.0 | 15.7 / 31.0 | 44.8 / 29.5 | 2.8 / refused |
| AV1 1280x720, 1 / 3 | 6.0 / 18.0 | 24.6 / 73.8 | 16.0 | 50.6 / 111.8 | 9.9 / **refused** | refused / refused |
| AV1 1920x1080, 1 / 3 | 12.0 / 36.0 | 55.4 / 166.1 | 32.0 | 103.4 / 238.1 | **refused** / **refused** | refused / refused |
| H.264 8-bit 320x240, 1 / 3 | 0.4 / 1.1 | 1.9 / 5.7 | 2.0 | 8.3 / 12.8 | 52.2 / 47.7 | 10.2 / 5.7 |
| H.264 8-bit 640x360, 1 / 3 | 0.8 / 2.2 | 5.7 / 17.1 | 4.0 | 14.5 / 27.4 | 46.0 / 33.1 | 4.0 / refused |
| H.264 8-bit 1280x720, 1 / 3 | 3.0 / 9.0 | 22.9 / 68.6 | 16.0 | 45.9 / 97.6 | 14.6 / **refused** | refused / refused |
| H.264 8-bit 1920x1080, 1 / 3 | 6.0 / 18.0 | 51.4 / 154.2 | 32.0 | 93.4 / 208.2 | **refused** / **refused** | refused / refused |

The decoder-refs column is `bytes_per_px`, the app's existing estimate (`media.rs:46-56`: VP8 four I420 references,
VP9 nine 16-bit frames plus the 8-bit view, AV1 nine 16-bit frames, H.264 a 16-frame DPB plus the current one). For a
live H.264 1080p run the cloud seat counts about 5 x 3.1 MB of references, and for VP8 4 x 3.1 MB. `bytes_per_px` is
the larger figure for H.264; it is kept, because a smaller one is not read from h264_core.

[R3: the 1080p rows and this list are restated in ROUND 3 §R3.4.]

**Refused by name today on x86** (`reason=over-room need_kib= room_kib=`, before any decoder exists):
- VP8 at 1920x1080 with 3 tracks;
- VP9, AV1 and 8-bit H.264 at 1280x720 with 3 tracks, and at 1920x1080 with 1 or 3 tracks.

A row marked "left" is refused once its reel files no longer fit in that figure. VP8 1920x1080 with one track leaves
6.6 MiB for files.

**On aarch64,** the rule would admit the rows with a figure in the aarch64 column. The stated envelope is the fixture
only (above).

**The later road** (not designed on). The cloud seat's C5 (SR1385, not on origin) adds `Options.raster: Option<(u32,
u32)>`. The core then fits each picture as it is pulled and holds the fitted one, so the app writes no scaling code.
That removes the full-size rasters and pictures, but NOT the decoders' reference frames (the "decoder refs" column).
Four runs of 1080p I420 are about 24.9 MiB. Cut 1 refuses three-track 1080p by name.

## R2.6 What STRIA.ELF does on `tests stria` (decision 8: zero kernel lines)

**The spawner, unchanged.**
- `selftest()` (`striaapp.rs:52-131`) spawns `["STRIA.ELF", <clip>]` (`:76`). `<clip>` is `testf_find`'s
  `/system/test-f/TEST.WEBM`, else `/boot/system/test-f/TEST.WEBM` (`:66`; `fs/volumes.rs:155-157`).
- It waits up to `WAIT_MS` 45 s (`:41`) for the first line that starts `:: STRIA: end` (`:39`, `:73`).
- It reads the verdict tail: the text after the line's LAST `-> `, up to ` ::`, at most `TAIL_MAX` 120 bytes
  (`serial_line.rs:414`, `:433-438`).
- It judges `PASS` when that tail starts `PASS` and `frames=` reads above 0 (`:115-130`). `frames=` and `drift_ms=`
  are found by `find`, so the FIRST occurrence counts; `audio=ok` is found by `contains` (`:121`).
- Its argv is fixed at two entries, so **a `--selftest` flag cannot arrive with zero kernel change**. The program
  gets no environment, and at spawn its mailbox holds nothing.

[R3: SUPERSEDED — tightened in ROUND 3 §R3.3.]

**The condition chosen (the least-bad one).** STRIA.ELF runs its self-test only when all of these hold:
1. `argv[1]` is present. A Quarry mailbox open never qualifies, and neither does `first_path`'s `TESTF` fallback
   (`main.rs:724-731`).
2. `<dir of argv[1]>/STRIA.SELFTEST` reads, through `sys::read_file`.
3. That manifest's `film` row names `argv[1]`'s file name.

The manifest is a builder-staged text file:

```
# STRIAHOME: STRIA.ELF's self-test, read only when argv[1] is this directory's `film` row
film TEST.WEBM
edl STRIAEDL.EDL
```

Why this one:
- The app has no magic path. It holds one constant file NAME and looks for it only beside the file it was asked to
  open.
- The kernel stays unchanged.
- Only the builder stages the manifest, and only into `system/test-f`.

Its cost: a person who types `stria /system/test-f/TEST.WEBM` gets the self-test's end line on the wire as well. The
self-test writes no file and changes no state, so that costs one line and a few seconds. The check is made in
`_start` before the first `open` (`main.rs:781`), so it is parsed ahead of `first_path`'s use.

**The builder** (`unaos/builder/src/main.rs`, not a kernel file):
- `builder/testf.list` gains two generated rows: `STRIA.SELFTEST - CC0-1.0 generated:stria-selftest` and
  `STRIAEDL.EDL - CC0-1.0 generated:stria-edl`.
- `testf_generated` (`:251-286`) gains the two text arms (the manifest above, the EDL in R2.7).
- `stage_testf` (`:293-330`) stages them beside `TEST.WEBM` into `system/test-f` on the ESP (`:1593`) and the DATA
  volume (`:1705`), with `MANIFEST.txt` rows.
- The builder test `testf_generated_rows_stage` (`:2918-2932`) lists both names.
- `tests testf` counts only `TESTF_CLAIMED` (`fs/volumes.rs:221-239`), so the two extra files change no kernel
  verdict.
- [R3: WRONG — reel `TEST` resolves by vplay's rule, `.MP4` first (`kernel/src/video/vplay.rs:1054`), to `TEST.MP4`, the AV1
  film `testf.list` also stages; ROUND 3 §R3.1 names a reel of its own.] The REELS are not new media. The fixture EDL plays the already-pinned `TEST.WEBM` (`testf.list`, sha256
  `834dbada…ed59`; Chromium's `bear-320x240.webm`, BSD-3-Clause): VP8 320x240, 82 frames, and Vorbis 44.1 kHz stereo.

**Not reusing the kernel's 64x48 VP8 keyframe (decision 1).** `NLEFXC_KEY` (`kernel/src/video/player.rs:1286-1296`)
is ONE picture. A reel made of it repeats one image, so a whole-frame shift is invisible in its pixels. Reaching it
without the kernel also needs a host tool to wrap it in a container. `TEST.WEBM` is VP8 with a distinct picture per
frame and a Vorbis track (non-zero pre-roll), it is already staged and pinned, and it goes through the app's real
`VDec::decode_pic` and planes-to-RGBA path.

**SKIP on the QEMU lane, never read as PASS.** `tests stria` SKIPs when:
- there is no program volume (`striaapp.rs:137-139`);
- STRIA.ELF is not on it (`:155-157`);
- the clip is not staged (`:66-68`; e.g. an offline build whose cache misses the pin).

Each prints `-> SKIP` with its reason. **Today's `tests stria` has PASS evidence on metal only**
(`docs/dev/evidence/rmbp-0915/flight36/f36-boot3.log`, `flight37/f37-boot3.log`, `flight39/f39-boot1.log`); no QEMU
lane has a PASS line.

When the clip is staged but `STRIA.SELFTEST` is not (`UNAOS_TESTF=0` stages nothing at all; an old volume might hold
the clip without the manifest), the app plays the film alone. The kernel may then print PASS, and the app's end line
carries no `edl=`. **A `tests stria` PASS whose app end line lacks `edl=PASS` is the film's alone, never the EDL
test's.** The gate reads `edl=` from the app's own `:: STRIA: end` line in the serial log
(`awk 'index($0,":: STRIA: end")'`).

## R2.7 THE TEST (rewritten whole, for the executor)

**Name.** `tests stria` (unchanged registration, `striaapp.rs:44-50`), run at boot by `UNAOS_STRIA=1 ./arroyo test`
(x86) and by the Pi lane's `UNAOS_STRIA=1 ./arroyo test-arm` / `kernel8-test`. Read it with
`awk 'index($0,":: STRIA: end")' target/serial*.log` and `awk 'index($0,":: STRIAAPP:")' target/serial*.log`.

[R4: event 002 becomes a 4-frame dissolve, ROUND 4 §R4.3.] [R3: the reel name `TEST` below is SUPERSEDED by `STRIAREL` (ROUND 3 §R3.1); the times and the expected table are unchanged.]

**The fixture EDL** (`STRIAEDL.EDL`, generated by the builder; 25 fps, so one tick is 40 ms and `tol` is 20 ms):

```
TITLE: STRIAEDL
FCM: NON-DROP FRAME
* UNA FPS 25
* UNA SOURCE TEST 00:00:02:17

001  TEST     V     C        00:00:00:12 00:00:00:22 00:00:00:00 00:00:00:10
002  TEST     V     C        00:00:01:05 00:00:01:15 00:00:00:10 00:00:00:20
003  TEST     A     C        00:00:00:12 00:00:00:22 00:00:00:00 00:00:00:10
004  TEST     A     C        00:00:01:05 00:00:01:15 00:00:00:10 00:00:00:20
```

The film's facts behind it, read from the pinned file:
- The video pts (ms) step by 33 or 34 (`defdur` 33,366,666 ns).
- Keyframes at 0, 400, 801, 1201, 1602, 2002 and 2402 ms.
- Vorbis: 44,100 Hz, 2 channels, long block 2048, so `preroll` = 1,024 frames (23.2 ms).
- Event 002's source in (1,200 ms) sits 1 ms BEFORE the keyframe at 1,201. So `keyframe_ns(1200 ms)` is 801 and its
  run decodes up from frame k24.
- Event 004 seeks the Vorbis reel to 1.2 s. The open targets `1200 − 23.2 = 1176.8 ms`, so the key is the 1,174 ms
  block. Event 003's key is the 456 ms block.

**Expected picture per video step** (k = the frame's index in the film's presentation order; the rule is
`render/video.rs:267-287`'s: the first frame whose `pts − origin ≥ T − 20 ms`, taken when it is `≤ T + 20 ms`):

| out_t | T (ms) | run key | expected | | out_t | T (ms) | run key | expected |
|---|---|---|---|---|---|---|---|---|
| 0 | 480 | 400 | k14 (467) | | 10 | 1200 | 801 | k36 (1201) |
| 1 | 520 | 400 | k15 (501) | | 11 | 1240 | 801 | k37 (1235) |
| 2 | 560 | 400 | k17 (567) | | 12 | 1280 | 801 | k38 (1268) |
| 3 | 600 | 400 | k18 (601) | | 13 | 1320 | 801 | k39 (1301) |
| 4 | 640 | 400 | k19 (634) | | 14 | 1360 | 801 | k41 (1368) |
| 5 | 680 | 400 | k20 (667) | | 15 | 1400 | 801 | k42 (1401) |
| 6 | 720 | 400 | k21 (701) | | 16 | 1440 | 801 | k43 (1435) |
| 7 | 760 | 400 | k23 (767) | | 17 | 1480 | 801 | k44 (1468) |
| 8 | 800 | 400 | k24 (801) | | 18 | 1520 | 801 | k45 (1502) |
| 9 | 840 | 400 | k25 (834) | | 19 | 1560 | 801 | k47 (1568) |

The self-test does not hard-code this table. It computes it at run time from the reference decode's pts list by the
same rule, and the table is what that rule gives on the pinned file.

**How the expected picture is known (decision 1's tolerance).**
- **The reference decode.** The self-test reads `TEST.WEBM` itself (`sys::read_file`, `Demuxer::open`). It decodes
  the video track from packet 0 with a fresh `media::VDec` through `decode_pic`, and keeps `(pts_ms, fnv1a64 of
  Planes::rgba_into)` per frame. That is 82 entries; no picture is kept. It does not go through `edl::source`, so a
  fault in the source under test does not reach the reference.
- **The renderer's picture.** For a step with no mix, grade, crop or placement, at the programme size (320x240, the
  first video reel's, `render.rs:278`), it is `Picture::rgba_into`'s output unchanged (`render/video.rs:368-374`).
- **Tolerance: 0 (FNV-1a 64 equality).** Both sides are the same VP8 decoder bits through the same conversion. A VP8
  key frame resets the decoder's references and probabilities, so a run decoding from k12 or k24 gives the same
  pictures as one decoding from k0.
- **Fitness checks.** Before comparing, the self-test checks that the reference frames the table uses differ from
  their neighbours (hash k ≠ hash k±1), and that the largest pts step is at most `2 * tol` (34 ≤ 40 ms). If either
  fails, the result is `edl=FAIL edl_reason=unfit-video`, never a quiet pass.

**Expected sound per run.**
- Two audio runs, [0, 10) and [10, 20) ticks. Each is `n = samples(400 ms, 44100) = 17,640` frames.
  - Run 0 plays reference frames `samples(480 ms) = 21,168 ..+ 17,640`.
  - Run 1 plays reference frames `samples(1200 ms) = 52,920 ..+ 17,640`.
  - Total 35,280 frames.
- The reference is the Vorbis track decoded from the top by audio_core: `open_demuxed(Demuxer::open(bytes))` +
  `Decoder::next` (`lib.rs:314`), each sample `to_i16`'d. It also does not go through `edl::source`.
- **The layer must be unity.** The self-test checks `r.audio_run(ri)`: one layer with `gain_cdb == 0`, `pan_cq8 == 0`,
  `pan_to == 0` and `env == [0x1_0000; 2]`. Otherwise the result is `edl=FAIL edl_reason=unfit-layer`. With a unity
  layer, `mix_into` gives `(to_i16(x) * (65536 * 65536 >> 16) * 65536) >> 32 = to_i16(x)` (`render/sound.rs:248-259`;
  `gain_q16(0) = 65536`, `audio_core/src/ramp.rs:18-23`; `pan_mix_q16` at centre is 65536, `schedule.rs:623-629`).
- **Tolerance: 0 LSB.** Seeking a Vorbis decode is bit-exact with the full decode (`container.rs:301-302`), and the
  project rate is the reel's (no sinc, `render/sound.rs:143-146`).
- **Fitness check.** Each reference span differs from itself shifted by 44 frames; otherwise
  `edl_reason=unfit-sound`. This is what lets the sound mutation below show.

**The legs** (after the film leg; one thread; nothing written to any file):

0. **Film.** Today's play of `TEST.WEBM`, unchanged. In self-test mode `end_line` (`main.rs:584-605`) returns its
   fields instead of printing them. `film=PASS` is today's `pass` (`:590`).
1. **Offline, on the step API.**
   - Build `edl::Player::open(&mut win, "<dir>/STRIAEDL.EDL", None)` the normal way (the room rule included), then a
     second `Renderer::new` over `0..end` for this leg.
   - Loop on `r.next_step()` (`render.rs:411`):
     - `Next::Video(s)`: call `r.frame(&mut reels, &s)` (`:424`). It must give `(320, 240, rgba)`, and
       `fnv1a64(rgba)` must equal the reference hash of `expected(s.out_t)`.
     - `Next::Audio(s, ri)`: call `r.run_pcm(&mut reels, ri, false)` (`:437`). It must give `Some((n, pcm, None))` with
       `n == 17,640` and `pcm.len() == n * 2`, and every sample must equal the reference span's.
   - Counts: `edl_pics=<equal>/<20>` and `edl_pcm=<runs equal>/<2> pcm_n=<Σ pcm.len()/2>/<35280>`. `pcm_n` counts the
     frames in the returned buffers, not `Report::pcm_frames`.
   - Nothing here waits on a wall-limited sink.
2. **Live.** [R3: the bound and its failure word are in ROUND 3 §R3.6.]
   - Before the leg, fill the surface's video rect with a sentinel (`0xFF00FF00`, through `win.fb` and
     `present_rows`).
   - Play the EDL from 0 through the SAME `edl::Player::tick` the main loop calls, with the real `WinOut` and
     `AudioOut`, or `CountOut` where there is no stream. Run until the player ends or 3 × the EDL's wall length
     passes (2.4 s).
   - Checks:
     - Every `(out_t, hash)` the `WinOut` tap saw equals the reference hash of `expected(out_t)`, and at least one was
       shown: `edl_live=<equal>/<shown>`.
     - The sink's tap took `35,280` frames, and its FNV-1a 64 over the bytes taken equals the hash of the offline
       runs' PCM concatenated: `live_pcm=<taken>/35280 live_hash=<same|differs>`.
     - After the last present, the surface's video rect equals `win.fb`'s rows with alpha, and no sentinel pixel
       remains inside the fitted rect: `edl_surface=<ok|stale>`. This fails if nothing reached the surface.
   - `shown`, `dropped` and `edl_clock=<audio|wall>` are reported, not judged.
3. **Room (Stria's own refusal).**
   - Fill the surface with the sentinel. Call `edl::Player::open(&mut win, path, Some(4096))`: the room rule's
     override, which is a value, not a second rule.
   - It must return the refusal `over-room`, and its window path must paint (`say`, `main.rs:670-681`) and present
     the refusal text.
   - The check: the surface rows 40..80 hold at least one `0xFF000000 | DIM` pixel (`DIM`, `main.rs:106`):
     `edl_room=<shown|missing>`.
   - In self-test mode the open-failure path does NOT print `:: STRIA: end -> FAIL reason=open …` (`main.rs:716`). It
     prints its `:: STRIA: open … -> FAIL reason=over-room …` line only, so the kernel's watch latches the ONE end line.

**The end line** (ONE line, printed after the last leg; `Line`'s buffer grows from 320 to 512 bytes, `main.rs:110-112`):

```
:: STRIA: end -> PASS film=PASS edl=PASS frames=<n> audio=<ok|none> drift_ms=<n> late_max_ms=<n> dropped=<n> clock=<audio|wall> edl_pics=20/20 edl_pcm=2/2 pcm_n=35280/35280 edl_live=<a>/<s> live_pcm=<t>/35280 live_hash=same edl_surface=ok edl_room=shown edl_clock=<audio|wall> edl_heap_peak_kib=<k> ::
```

- The first word is PASS only if `film=PASS` and `edl=PASS`.
- On a failure the line carries `edl=FAIL edl_reason=<the first failing check>`.
- `film=` and `edl=` come right after the verdict word, so they sit inside the kernel's 120-byte tail.
- The film's `frames=` and `drift_ms=` come before every EDL field. No EDL field contains `frames=`, `drift_ms=`,
  `audio=ok` or `-> `, so the kernel's `find`, `contains` and `rfind` (`striaapp.rs:116-126`,
  `serial_line.rs:433-438`) read the film's numbers as today.
- `edl_heap_peak_kib` is `Heap::usage().1 / 1024` (`heap.rs:101`). The fixture's figure is the measured counterpart of
  the R2.5 estimate.

**The mutation that turns it red** (the executor runs it once, then reverts it; decision 2). In
`user-stria/src/edl/source.rs`, `VRun::origin_ns()`: `self.origin` → `self.origin - 40_000_000` (one 25 fps tick =
2 × `tol`). The arithmetic:
- Every picture's `rel = pts − origin` grows by 40 ms. The pick becomes the first frame with `pts ≥ T − 60 ms`.
- The film's frame step is at most 34 ms < 40 ms, so a frame always lies in `[T − 60, T − 20)`. The pick therefore
  moves to an EARLIER frame at every step whose run holds that frame.
- Here that is all 20 steps: k14→k13, k15→k14, k17→k15, … k36→k35, … k47→k45 (each run's first target is at least
  80 ms past its key, 480 vs 400 and 1200 vs 801).
- The fitness check makes adjacent reference frames differ, so `edl_pics` falls to 0/20 and `edl_live` to 0/`shown`.
- The line reads `FAIL … edl=FAIL edl_reason=pics`, and the kernel prints
  `:: STRIAAPP: reason=program-said-fail ::` and `-> FAIL` (`striaapp.rs:126-130`).

**The sound leg's own mutation** (run once too). `ARun::origin_ns()`: `self.origin` → `self.origin - 1_000_000`. Every
sample lands `samples(1 ms, 44100) = 44` frames late: `render/sound.rs:98-100` places a block at
`samples(p − origin, rate)`. The 44-frame fitness check makes the shifted span differ, so `edl_pcm` falls to 0/2.

**Owners (R39).** x86 `arroyo test` by the x86 seat. `test-arm` / `kernel8-test` by the Pi seat: there the sound runs
through `CountOut` (no aarch64 sink), and `edl_clock=wall`. The Orin `check` compiles only. Metal flights add the
evidence; a QEMU SKIP is not evidence.

## R2.8 ORDER OF COMMITS (rewritten whole; each type-checks on x86_64 and aarch64 by `./arroyo check`, user-stria rows `unaos/arroyo:6405`, `:6420`)

**Precondition** (not an executor commit): `git merge-base --is-ancestor ae22e8e9d HEAD`. Merging the render branch
also adds ONE ungated function, `seq::frame_in` (`timeline_core/src/seq.rs:167-172` at `ae22e8e9d`), to the
timeline_core the kernel compiles with `default-features = false`. That line belongs to the cloud, and it stays
outside the wall's ratchet as long as no kernel file names it. Cut 1 adds no kernel file that names it.

1. **C1 `user-stria: STRIAHOME C1 — link timeline_core's render core and font_core`.**
   - `Cargo.toml`: `timeline_core = { path = "../../libs/media/timeline_core", default-features = false, features =
     ["render"] }` and `font_core = { path = "../../libs/text/font_core" }`.
   - `Cargo.lock` gains timeline_core, pixel_core, raw_core and font_core (libm is already at `Cargo.lock:40`).
   - No code uses them yet. An unused dependency is not a lint error.
   - Record both ELF sizes against aarch64's 12 MiB `IMAGE_CAP`.
2. **C2 `user-stria: STRIAHOME C2 — one codec match, two outputs; one gain stage`.**
   - `media.rs` only: `PicRef`, `each`, `decode` re-expressed on `each`, `decode_pic`, `Planes` + `Planes::rgba_into`,
     and `gained`, which `Sound::block` calls.
   - `decode_pic` and `Planes` have no caller until C4. The executor adds `#[allow(dead_code)]` on the two items in
     C2 and removes it in C4. `planes` stays private.
3. **C3 `user-stria: STRIAHOME C3 — one budget rule`.**
   - `src/budget.rs` (`init`, `class`, `admit`, `room`); `mod budget;`; `budget::init()` as `_start`'s first statement.
   - `Session::open` through `admit`; `HEAP_BUDGET` deleted; `Line` to 512 bytes.
   - `tests stria`'s film leg is its behavioural check at the end (the room it computes is printed in the `open` line).
4. **C4 `user-stria: STRIAHOME C4 — play an .edl through timeline_core::render`.**
   - `src/edl/mod.rs`, `src/edl/source.rs` and `src/edl/play.rs`, with `mod edl;` in `main.rs` IN THE SAME COMMIT.
   - `main.rs`: `Cur`, `Play`, `Win::present_rows`, the `.edl` arm of `open`, the loop's `Edl` arm, `Transport` on
     `&mut dyn Play`.
   - `bar.rs` on `&bar::Pos`.
   - The C2 `allow`s removed.
5. **C5 `stria: STRIAHOME C5 — the EDL legs ride tests stria`.**
   - `user-stria/src/selftest.rs` (the manifest condition, the reference decodes, legs 1-3, the end line) and the
     `main.rs` hooks (the condition in `_start`, `end_line` returning fields, no end line from the `open`-failure path
     in self-test mode).
   - `unaos/builder/testf.list` (two rows) and `unaos/builder/src/main.rs` (two `testf_generated` arms, the builder test).
   - The LEDGER row at the end of `docs/dev/LEDGER.md`, BP-handlers-14's clause naming the ring-3 face, and the
     evidence beside this file.

**Zero lines in any kernel file in C1-C5.** Size is not measured. The estimate is about 1,300-1,700 lines added in
user-stria (source ~550, play ~350, budget ~80, selftest ~400, `media.rs` ~120, `main.rs` and `bar.rs` ~150), plus
~40 in the builder.

## R2.9 NOT COVERED by Cut 1 or its test (rewritten whole)

- **Sources.** Image sequences (refused by name); title cards and fonts (compiled, not in the fixture); proxies;
  reverse play; speed-changed and kept-pitch clips; transitions, opacity, stacks, crops, grades and placements.
  Those are the core's own tests' (`render/tests.rs`); the fixture is cuts only.
- **Formats.** More than one sample rate in one EDL (the sinc path); channel counts other than the first audio reel's
  (`Error::Format`); Opus, AAC and MP3 reels (only Vorbis is exercised); VP9, AV1 and H.264 reels (only VP8 is
  exercised); a stand-in run (no reel without a decoder in the fixture); a corrupt Vorbis packet shifting later sound
  (R2.2).
- **Memory.** Every row of R2.5's table but the fixture. The table is an estimate, and the measured peak exists for
  the fixture only. On aarch64, anything beyond the fixture, until AARCH64-SBRK-CEILING. x86's APPFAULT ceiling is
  still unreadable from ring 3 (0-B2), so a large EDL can still be terminated if the kernel heap is low at launch.
- **Timing.** Real-time decode cost above 320x240. The whole self-test's wall time against `WAIT_MS` 45 s under QEMU
  TCG is not measured.
- **Audio paths.** Sound on aarch64 (no sink); `AudioOut` on a QEMU lane with no HDA (it falls back to `CountOut`).
- **Transport.** Pause, seek and volume during an EDL. They compile and are not driven by the test, because no input
  is injected.
- **Out of Cut 1.** The editing face; the band; export (`render_all` + an encoder sink, STRIARENDER-EXPORTSINK); the
  Quarry `.edl` type (0-E); 1080p beyond VP8 with one track.
- **Evidence.** Any metal run of the new legs. On QEMU the test SKIPs unless the lane stages a program volume and the
  sample.
- **Reading.** The una-abi text that calls `SYS_WIN_PRESENT_ROWS` x86-only (`una-abi:258-266`) while aarch64 serves
  it (`syscall.rs:6894`) is stale. It is a guarded file and is left as found.

## R2.10 GUARDED EDITS (round 2)

**Cut 1: none.** C1-C5 touch `user-stria/`, `unaos/builder/`, `docs/dev/LEDGER.md` and this directory. They do not
touch una-abi, keymap.rs, xhci/mod.rs, player.rs, quartzite, bandy or text.rs. audio_core is linked and read through
its public API only: `container::open_demuxed`, `container::plays`, `container::xiph_split`, `Source`, `Pcm`,
`opus::OpusHead::parse`, `aac::Asc::parse` and `mp3::Header`. The later Cut 0 items' guarded lines are as round 1 lists.

## R2.11 Open points after round 2

1. **The aarch64 bound** borrows `RING_KDF_M_KIB` (19 MiB, HOLOCRONARM's share of the 48 MiB heap). It is the only
   published figure, but it was published for a KDF and not for a media program. If HOLOCRON's ring is opened at the
   same time, both borrow from the same heap. The real answer is AARCH64-SBRK-CEILING (the seat's KERNEL job).
2. **H.264's decoder references.** `bytes_per_px` (26) is larger than the cloud's count (about 5 frames). Whether to
   lower it needs h264_core's own figure, which is not read here.
3. **The x86 APPFAULT ceiling** is unreadable from ring 3 (round 1 open point 4 stands).
4. **Vorbis bit-exactness** across audio_core's seek rests on its own doc line (`container.rs:301-302`). If it does
   not hold on metal, `edl_pcm` reads below 2/2 and the leg is FAIL by name; it does not pass quietly.
5. **The VP8 key-frame reset** (the same pictures from k12 / k24 as from k0) is the decoder's specified behaviour. If
   vp8_core differs, `edl_pics` reads below 20/20 by name.
6. **The self-test's wall time** (film ~2.7 s + the reference decodes + 0.8 s live + bring-up) against `WAIT_MS` 45 s
   on a QEMU TCG lane is not measured. On metal, `report_ms=` in the `[striaapp]` line (`striaapp.rs:107-110`) is the
   figure.
7. **The una-abi text for `SYS_WIN_PRESENT_ROWS`** (x86 only) is stale against aarch64's dispatcher. The seat decides
   whether the guarded doc line moves.
8. Round 1's open points 2, 3, 5, 6, 7, 8, 9 and 10 stand. Point 1 is updated in place.

---

# ROUND 3 (after the re-measure of `6a105b0ef`)

The measure closed most of round 2. This section supersedes only the parts named below; anything not named stands.
Wrong facts in round 2 are marked `[R3]` in place. Read at the same commits as round 2, plus `unaos/arroyo`,
`kernel/src/shell.rs`, `kernel/src/video/dock.rs` and `timeline_core/src/edl.rs` at `ae22e8e9d`. Nothing was built
or run.

## R3.1 A reel that resolves to the WEBM only (decision 1)

**The fault.** vplay's reel rule tries `.MP4` first (`kernel/src/video/vplay.rs:1054`). `builder/testf.list` stages
`TEST.MP4` (the AV1 bear film) beside `TEST.WEBM`, so reel `TEST` resolves to the AV1 film, not the VP8 one.

**The fix.** The fixture gets a reel of its own:
- **testf.list.** Add one fetched row with `TEST.WEBM`'s pin and URL:
  `STRIAREL.WEBM 834dbadab368d6dbdeaf973d8f2398a36d6fe584965781877ee46ffcc570ed59 BSD-3-Clause(Chromium) https://raw.githubusercontent.com/chromium/chromium/main/media/test/data/bear-320x240.webm`
- **The name is `STRIAREL`, not `STRIAREEL`.** CMX reel names are 1-8 characters (`timeline_core/src/edl.rs:18`;
  `EdlError::Reel` refuses a longer one on write, `:95`, `:112`), and `STRIAREEL` has nine. No `STRIAREL.MP4`, `.MKV`
  or `.WAV` is staged anywhere, so the rule's first hit is the WEBM.
- **The EDL.** It is round 2's fixture EDL with `TEST` replaced by `STRIAREL` in the `* UNA SOURCE` line and in events
  001-004. The times, the expected picture table and the sound spans are unchanged, because the file is the same
  bytes.
- **The check.** After `edl::Player::open`, the self-test reads the path the source resolved for the EDL's one reel.
  If it is not exactly `<dir of argv[1]>/STRIAREL.WEBM`, the result is `edl=FAIL edl_reason=reel-path`. The reference
  decodes read that same fixed path.

## R3.2 Staging on the aarch64 lanes (decision 2)

**The builder.** It writes the two generated rows also to its cache, the known path `target/testf-cache/`, where the
fetched rows (`TEST.WEBM`, `STRIAREL.WEBM`) already land. In `stage_testf` (`unaos/builder/src/main.rs:293-330`), the
`pin == "-"` arm gains `std::fs::create_dir_all(cache).unwrap(); std::fs::write(cache.join(name), &b).unwrap();` for
the generated bytes `b`. So all four fixture files sit in `target/testf-cache/` after any builder run, and x86's
ESP/DATA staging is unchanged (it stages every row).

**arroyo** (not a kernel file); three places, exact text:

1. `stage_jetson_el0_images`, `unaos/arroyo:10984-10985`. Before:
   ```
               if [ -s "${WORKSPACE_DIR}/target/testf-cache/TEST.WEBM" ]; then
                   mkdir -p "${ESP_DIR_ARM}/system/test-f" && cp "${WORKSPACE_DIR}/target/testf-cache/TEST.WEBM" "${ESP_DIR_ARM}/system/test-f/TEST.WEBM"
   ```
   After (two lines kept, three added after them):
   ```
               if [ -s "${WORKSPACE_DIR}/target/testf-cache/TEST.WEBM" ]; then
                   mkdir -p "${ESP_DIR_ARM}/system/test-f" && cp "${WORKSPACE_DIR}/target/testf-cache/TEST.WEBM" "${ESP_DIR_ARM}/system/test-f/TEST.WEBM"
                   for _f in STRIAREL.WEBM STRIA.SELFTEST STRIAEDL.EDL; do  # STRIAHOME C5: the EDL legs' reel, manifest and EDL (the builder's testf-cache)
                       if [ -s "${WORKSPACE_DIR}/target/testf-cache/${_f}" ]; then cp "${WORKSPACE_DIR}/target/testf-cache/${_f}" "${ESP_DIR_ARM}/system/test-f/${_f}"; else echo -e "${COLOR_YELLOW}  ⚠ STRIAHOME: target/testf-cache/${_f} absent — tests stria plays the film alone (no edl=) on this card${COLOR_RESET}"; fi
                   done
   ```
2. kernel8, `unaos/arroyo:13067-13068`. The same three lines after `:13068`, with `"$KERNEL8_DIR/system/test-f/${_f}"`
   as the destination.
3. The virt app stick, `unaos/arroyo:5356`. In that line's `then` branch, after
   `mcopy -o -i "$_apps" "${WORKSPACE_DIR}/target/testf-cache/TEST.WEBM" ::/system/test-f/ || return 2;`, insert:
   `for _f in STRIAREL.WEBM STRIA.SELFTEST STRIAEDL.EDL; do if [ -s "${WORKSPACE_DIR}/target/testf-cache/${_f}" ]; then mcopy -o -i "$_apps" "${WORKSPACE_DIR}/target/testf-cache/${_f}" ::/system/test-f/ || return 2; fi; done;`

The `_f` loop variable follows the stick line's own `_p` / `_apps` style. A missing file warns as the clip's line does,
and never turns a SKIP into a PASS: without the manifest, the app plays the film alone and prints no `edl=` (round 2
§R2.6's reading rule).

## R3.3 The self-test trigger, tightened (decision 3; zero kernel lines)

STRIA.ELF runs the EDL legs only when ALL of these hold:
1. **`argv[0]` is exactly `STRIA.ELF`.** The kernel fixture passes that (`striaapp.rs:76`). The shell passes the
   typed path (`kernel/src/shell.rs:6940`), and the dock passes the app's path (`kernel/src/video/dock.rs:5258`), so
   neither satisfies it.
2. **`argv[1]` equals one of the app's own sample paths,** `TESTF` (`user-stria/src/main.rs:102`:
   `/system/test-f/TEST.WEBM`, `/boot/system/test-f/TEST.WEBM`). No user folder can satisfy this.
3. **`<dir of argv[1]>/STRIA.SELFTEST` reads, and its `film` row is `TEST.WEBM`.**

The manifest is round 2's plus a `reel STRIAREL.WEBM` row. The EDL path is FIXED at `<dir>/STRIAEDL.EDL`. The
manifest's `edl` and `reel` rows are read only to be compared with the fixed names; a mismatch is
`edl=FAIL edl_reason=manifest`. The check runs in `_start` before the first `open` (`main.rs:781`).

## R3.4 The envelope's 1080p rows (decision 4): the arithmetic, and one disagreement

The rule is `class(n) = n.next_power_of_two().max(16)` (`heap.rs:68-79`, `class_of`).

**A 1080p RGBA raster.** `4 × 1920 × 1080 = 8,294,400 B`. `2^23 = 8,388,608 ≥ 8,294,400`, so the class is
**8 MiB**, not 16 MiB. Four rasters cost 32 MiB.

The decision's figure (16 MiB a raster, 64 MiB for four) is what the class rule gives for a raster OVER 8,388,608 B,
e.g. 1920x1093 and up. The 1080p raster is under that line by 94,208 B. The design does not adopt the 16 MiB figure,
because the rule the decision asks for does not give it.

**A 1080p VP8 picture.**
- `Planes` is copied TIGHT (`decode_pic` writes planes at `width × height`, strides = width; R2.2 now says so
  explicitly). That is `class(2,073,600) + 2 × class(518,400) = 2,097,152 + 2 × 524,288 =` **3 MiB**.
- If it were copied at the decoder's bordered stride (MB-aligned 1920x1088 plus a 32-pixel border:
  `1984 × 1152 = 2,285,568` luma → 4 MiB; chroma `992 × 576` → 1 MiB each), it would be 6 MiB.
- Neither is 5 MiB. The tight copy is the design.

**The 1080p rows, restated** (x86 room ≈ 60.5 MiB, unmeasured image 2 MiB; reel files not included):

| codec, video tracks | pictures | decoder refs (app) | rasters | WORK | need | x86 left for files |
|---|---|---|---|---|---|---|
| VP8, 1 | 2 × 3 = 6 MiB | 11.9 | 32 | 4 | 53.9 | 6.6 |
| VP8, 1, bordered-stride copy (not the design) | 12 | 11.9 | 32 | 4 | 59.9 | 0.6 |
| VP8, 3 | 18 | 35.6 | 32 | 4 | 89.6 | refused |
| VP9 / AV1, 1 | 12 | 59.3 / 55.4 | 32 | 4 | 107.3 / 103.4 | refused |
| H.264 8-bit, 1 | 6 | 51.4 | 32 | 4 | 93.4 | refused |

**Refused by name on x86** (corrected list):
- **VP8 at 1920x1080 with one track:** admitted ONLY when the EDL's reel files fit in about 6.6 MiB of classes. A
  single file over 4 MiB takes the 8 MiB class and is refused. So any realistic 1080p clip is refused; a 1080p EDL
  of very short reels is not.
- VP8 at 1080p with 3 tracks.
- VP9, AV1 and 8-bit H.264 at 1280x720 with 3 tracks, and at 1920x1080 with 1 or 3 tracks.

**The aarch64 column** under R3.5's 16 MiB cap (room ≈ 15.5 MiB; left for files):

| codec | 320x240, 1 track | 320x240, 3 | 640x360, 1 | 640x360, 3 |
|---|---|---|---|---|
| VP8 | 8.7 | 7.1 | 5.4 | 1.3 |
| VP9 | 6.6 | 0.7 | refused | refused |
| AV1 | 6.7 | 1.1 | refused | refused |
| H.264 8-bit | 7.2 | 2.7 | 1.0 | refused |

Everything at 1280x720 and above is refused on aarch64. The stated aarch64 envelope is still the fixture alone.

## R3.5 The aarch64 interim cap is Stria's own constant (decision 5)

`user-stria/src/budget.rs`:

```rust
/// STRIAHOME: the most heap Stria lets itself take on aarch64, INTERIM. aarch64 has no per-program ceiling:
/// SYS_SBRK maps every page at once from the 48 MiB kernel heap (allocator.rs:42; arch/aarch64/xwin.rs:377-418),
/// which also holds the image's frames and every other program's, and a kernel heap run dry panics the kernel
/// (handle_alloc_error, main.rs:2330), not this program. 16 MiB is a third of that heap: the fixture's estimate
/// (~8 MiB, DESIGN-CUT0-CUT1.md R3.4) with room for the self-test's reference data. It goes when the kernel answers
/// the room itself: the seat's KERNEL finding AARCH64-SBRK-CEILING and SYS_MEM_ROOM (79, the kernel memory job).
#[cfg(target_arch = "aarch64")]
const AARCH64_INTERIM_ROOM: usize = 16 << 20;
```

On aarch64, `room()` = `min(window room, AARCH64_INTERIM_ROOM - (SYS_SBRK(0) - brk0))`. [R4: the cap is also ENFORCED in `Sbrk::grow`, ROUND 4 §R4.2.] Stria does not read
`RING_KDF_M_KIB`. This replaces R2.5's cap; the rest of R2.5's rule stands.

## R3.6 The live leg's bound and its failure word (decision 6)

**The bound.** The leg's wall work is:
- the EDL's own length, 0.8 s;
- the decodes the two runs need (k12..k25 is 14 frames, k24..k47 is 24 frames: 38 VP8 decodes);
- 20 full-size conversions and 20 fits.

With `c` as the cost of one such operation under QEMU TCG (not measured; 250 ms is taken as the upper figure), the
leg needs at most `0.8 s + 78 × c = 20.3 s`. **The bound is 21 s.** [R4: with the dissolve the bound is `800 ms + 87 × c`, ROUND 4 §R4.1.] Late steps under a slow clock are DROPPED by the
renderer, not failed, so a slow lane loses shown frames, not correctness.

**The words.**
- A correctness failure is `edl=FAIL edl_reason=live` (a shown frame differs), `live-pcm` (the count or the hash
  differs), or `surface`. These reasons outrank a timeout.
- If the bound passes before the player ends, and nothing shown so far differs, the result is
  `edl=FAIL edl_reason=live-timeout`. `edl_live=<equal>/<shown>` is still printed, so the reader sees a wall-only
  failure as one.
- The offline leg and the room leg have no wall of their own.
- **A leg that exceeds its bound is FAIL with a `-timeout` reason, never SKIP and never PASS.**

[R4: a slow lane now ends as `edl=UNSHOWN` before the kernel's wait runs out, ROUND 4 §R4.1.] **The whole run against the kernel's 45 s** (`striaapp.rs:41`) is NOT measured. At the same `c`:
- film leg ≈ 82 × c ≈ 20.5 s;
- reference decode ≈ 48 decodes + 36 conversions ≈ 21 s;
- offline ≈ 58 × c ≈ 14.5 s;
- live ≤ 21 s.

That is over 45 s. On such a lane the kernel prints `reason=no-end-line` and FAIL (`striaapp.rs:111-113`), which is
the kernel's wall word, distinct from the app's. On metal, `c` is a few ms. The `[striaapp]` line's `report_ms=`
(`striaapp.rs:107-110`) is the figure to record.

## R3.7 Pre-roll is contract-only (decision 7)

No leg tests the pre-roll VALUE, on either arch. audio_core's seeks prime themselves: Vorbis decodes packet k − 1 as
the overlap (`audio_core/src/container.rs:301-312`), MP3 backs two frames, AAC one unit, and Opus 80 ms. So no sample
the renderer asks for depends on `AudioFacts::preroll`. The per-codec table in R2.2 is CONTRACT-ONLY: it tells the
renderer the truth about the codecs; the self-test does not exercise it.

The C5 LEDGER row's text says so in these words: "The per-codec pre-roll table is contract-only; no leg tests the
value on either arch (audio_core's seeks prime themselves, audio_core/src/container.rs:301-312)."

## R3.8 The executor's remaining gaps (decision 8)

**Who drives the film leg.**
- The main loop, unchanged: `cur = Some(Cur::Film(session))` from `open(&mut win, argv[1])`.
- In self-test mode, the end branch (`main.rs:848-854`) calls `end_fields()` (today's `end_line` body, `:584-605`,
  returning the fields) instead of printing them.
- [R5: the film session is DROPPED (`cur = None`) BEFORE `after_film`, not after; ROUND 5 §R5.1(b).] It then calls `selftest::after_film(&mut win, film_fields)`. That runs legs 1-3 synchronously; the live leg's
  mini-loop calls `edl::Player::tick` and drains input so Esc and close still quit.
- `after_film` prints the ONE end line, and sets `cur = None`.
- The program then sits in the loop's idle arm (`main.rs:840-843`, `sleep_ms(50)`), its window showing the room leg's
  refusal, until the kernel's `bg_kill` (`striaapp.rs:106`).
- A film that fails to open gives `film=FAIL` (no `:: STRIA: end` line from `open`'s failure path in self-test mode,
  R2.7); `after_film` runs the EDL legs all the same.

**The i16 rounding rule.** `timeline_core` `render/sound.rs:44` `to_i16` is `pub(crate)`. **The ask to the cloud
seat, `STRIAHOME-TOI16`** [R5: the cloud makes it `pub` as `timeline_core::render::to_i16` in STRIAEXPORT C1; ROUND 5 §R5.3] (the seat files it in `docs/dev/QUEUE.md`):
- make it `pub`;
- re-export it beside `samples` (`render.rs:35`: `pub use sound::{played_src, samples, to_i16, CHUNK};`).

Until that line lands, `user-stria/src/selftest.rs` holds a copy:
`// STRIAHOME-TOI16: copy of timeline_core render/sound.rs:44-46 until the cloud makes it pub; delete then.`
The body is `libm::round(x as f64 * 32768.0).clamp(-32768.0, 32767.0) as i64`, and libm is already in the lock.

**The manifest's `edl` row.** Not used as a path. The path is fixed (R3.3), and the row is compared only.

**The fall-back verdict word when a leg exceeds its bound.** `edl=FAIL edl_reason=<leg>-timeout` (R3.6). The overall
first word is then FAIL; it is never SKIP.

## R3.9 Supersessions in short

- **R2.6:** its condition → R3.3; its "plays `TEST.WEBM`" → R3.1.
- **R2.7:** the reel → `STRIAREL`; the live leg's bound → R3.6. Its pre-roll sentence stands and is restated as
  contract-only (R3.7).
- **R2.5:** its aarch64 cap → R3.5. Its 1080p rows and refused list → R3.4.
- **R2.8:**
  - C5 also touches `unaos/arroyo` at three places (R3.2), plus the builder's cache write.
  - The LEDGER text carries R3.7's sentence.
  - The design still has zero lines in any kernel file.
- **R2.11:** open point 1 (the KDF borrow) is CLOSED by R3.5.

**Open after round 3:**
- The 16 MiB raster class in decision 4 does not follow from the class rule (R3.4). The seat decides whether VP8
  1080p single-track is refused outright (a policy choice) or by the rule as above.
- `c` under TCG is unmeasured, and with it whether a QEMU lane can finish inside 45 s.

# ROUND 4

Three items. The seat adopts the measurer's fixes as written. The base is unchanged: HEAD `f4d63089d` on
exec-striahome, render core `ae22e8e9d`. Where an earlier line is now wrong, it carries an `[R4: ...]` pointer to the
item below. No GUARDED file is edited by any item here. The files touched are `user-stria/src/heap.rs`, `main.rs`,
`budget.rs` (new in R3.5) and `selftest.rs` (new).

## R4.1 A slow lane ends as UNSHOWN, inside the kernel's wait

**Why.** The kernel reads one word: the tail is PASS only if it starts `PASS` and frames > 0 (`striaapp.rs:126`).
Otherwise it is FAIL. The kernel waits `WAIT_MS` = 45 s (`striaapp.rs:41`). R3.6 left the whole run unbounded
against that wait: about 21 + 14.5 + 21 s after the film leg. So the app itself must print its end line in time.

**The constant** (`user-stria/src/selftest.rs`):
```rust
/// The app's own wall for the self-test. COPIED from the kernel's `WAIT_MS` (45 s, kernel striaapp.rs:41), less 5 s
/// for the spawn, the film open and the serial write. If that number changes, this one changes with it.
const SELFTEST_DEADLINE_MS: u64 = 40_000;
```
Elapsed time is `sys::now_ms()` (`user-stria/src/sys.rs:58`), counted from a `T0` that `_start` reads as its second
statement, right after `budget::init()`.

**The per-frame cost `c`.**
- [R5: the reference decode now also decodes k26..k30 and blends 4 pictures for the dissolve oracle, so its work is 97, not 84: `c_ms = ref_ms / 97` and the `ref` row is `97 × c_film`; ROUND 5 §R5.1(b).] `c` is measured on the lane: `c_ms = ref_ms / 84`, where `ref_ms` is the reference decode's own wall time, and 84
  is its work (48 decodes + 36 conversions, R3.6).
- Before the reference decode, only the film leg's figure exists: `c_film = film_ms / 82`. It is used once, to decide
  whether to start the reference decode at all.

**The legs and their projected cost** (after the R4.3 dissolve; the counts are for `834dbada…ed59`):

| leg | projected cost | where the count comes from |
|---|---|---|
| `ref` | 84 × c_film | 48 decodes + 36 conversions (R3.6) |
| `offline` | 67 × c | R3.6's 58, plus 5 outgoing decodes (k26..k30) and 4 blends for the dissolve |
| `live` | 800 ms + 87 × c | R3.6's bound, with the same 9 added; this is also the live leg's own bound now |
| `room` | 0 | one `Budget::bytes(1)` open, no decode |

**The rule, before each leg in `after_film`:**
```rust
let e = sys::now_ms() - T0;
if e + projected(leg, c) > SELFTEST_DEADLINE_MS {
    // do not start the leg; legs not yet run are not run either
    return end_unshown(leg, c, e);
}
```
`end_unshown` prints the ONE end line, with first word `UNSHOWN` (never `PASS`):
```
:: STRIA: end -> UNSHOWN film=<w> ... edl=UNSHOWN edl_reason=deadline leg=<name> c_ms=<c> elapsed_ms=<e> ::
```
The fields of legs already run keep their values; a leg that already FAILED makes the first word `FAIL` and keeps
`edl=FAIL` with its own reason, because a shown failure outranks a deadline. The film leg itself is never cut. If
the film leg alone passes 45 s, the kernel prints `reason=no-end-line` (`striaapp.rs:111-113`), as today.

**What UNSHOWN means.** UNSHOWN is "not shown": the lane did not run the leg, so the leg says nothing either way. It
is neither PASS nor a correctness FAIL. The kernel's own `[striaapp]` line will still read program-said-fail,
because its only words are PASS and FAIL (`striaapp.rs:126`). That kernel word is NOT the verdict for the EDL legs.

**How the gate and the spec read it.** The reader is the app's line, not the kernel's:
`awk 'index($0,":: STRIA: end")' target/serial*.log`, then the `edl=` field.
- `edl=PASS` counts as a pass.
- `edl=FAIL` counts as a fail, with its `edl_reason` (a correctness reason or a `-timeout`).
- `edl=UNSHOWN` is reported on its own row, "UNSHOWN leg=<name> c_ms=<c>", and is NEVER counted as a pass. A
  round whose stria row is UNSHOWN is not green; it is also not a regression in the code under test. The lane
  needs a faster `c`, or the leg moves to a lane that has one.
- The kernel's `program-said-fail` on the same run is read as "the app's line says something other than PASS". The
  reader then takes the app's word to tell FAIL and UNSHOWN apart.

**`-timeout` stays narrow.** `edl_reason=live-timeout` (R3.6) is only for a leg that STARTED and overran its own
bound. A leg that was not started because of the deadline is `edl_reason=deadline`, never `-timeout`.

**Coverage does not depend on lane speed.** The range is NOT shortened: every lane runs all 20 steps (out_t 0..19)
in every leg it starts. A lane that cannot fit a leg runs none of that leg; it does not run part of it. All 20 steps
turn red under the `VRun::origin_ns − 40,000,000` mutation:
- the 16 cut steps, per R3's table (k14→k13 … k47→k45);
- the 4 dissolve steps, on both sides (R4.3).
So a lane either shows the full 20-step check or shows UNSHOWN. It never shows a smaller PASS.

## R4.2 The aarch64 interim cap is ENFORCED in ring 3

**Why.** `room()` (R3.5) only keeps the RENDERER's admission under `AARCH64_INTERIM_ROOM`. Any other allocation in
Stria could still grow the break past it, and on aarch64 each `SYS_SBRK` maps frames out of the 48 MiB kernel heap
(`xwin.rs:377-418`, `allocator.rs:42`). Exhaustion is a kernel panic (`main.rs:2330`). The cap therefore lives at
the one place Stria's heap grows: `Sbrk::grow`.

**`user-stria/src/budget.rs`** (new in R3.5). `brk0` becomes one shared value:
```rust
use core::sync::atomic::{AtomicUsize, Ordering};
static BRK0: AtomicUsize = AtomicUsize::new(0);
/// The out-of-memory note: the request and the use when the last grow was refused (0 = none).
pub static OOM_NEED: AtomicUsize = AtomicUsize::new(0);
pub static OOM_USED: AtomicUsize = AtomicUsize::new(0);

pub fn init() { BRK0.store(crate::sys::sys(una_abi::SYS_SBRK, 0, 0, 0, 0) as usize, Ordering::Relaxed); }
pub fn brk0() -> usize { BRK0.load(Ordering::Relaxed) }
pub fn note_oom(need: usize, used: usize) {
    OOM_NEED.store(need, Ordering::Relaxed);
    OOM_USED.store(used, Ordering::Relaxed);
}
```
`room()` on aarch64 reads `brk0()` from here (it no longer keeps its own copy).

**`user-stria/src/heap.rs:31-39`, before:**
```rust
/// SYS_SBRK: the kernel extends the program's heap inside its ELF window.
pub struct Sbrk;

impl Grow for Sbrk {
    fn grow(&self, bytes: usize) -> *mut u8 {
        let r = crate::sys::sys(una_abi::SYS_SBRK, bytes as u64, 0, 0, 0);
        if r < 0 { null_mut() } else { r as usize as *mut u8 }
    }
}
```
**After:**
```rust
/// SYS_SBRK: the kernel extends the program's heap inside its ELF window. On aarch64 the kernel backs it from its own
/// heap, so Stria refuses, in ring 3, any grow that would take its use past AARCH64_INTERIM_ROOM (budget.rs).
pub struct Sbrk;

impl Grow for Sbrk {
    fn grow(&self, bytes: usize) -> *mut u8 {
        #[cfg(target_arch = "aarch64")]
        {
            let cur = crate::sys::sys(una_abi::SYS_SBRK, 0, 0, 0, 0);
            let b0 = crate::budget::brk0();
            if cur < 0 || b0 == 0 {
                crate::budget::note_oom(bytes, 0);
                return null_mut();
            }
            let used = (cur as usize).saturating_sub(b0);
            if used.checked_add(bytes).map_or(true, |n| n > crate::budget::AARCH64_INTERIM_ROOM) {
                crate::budget::note_oom(bytes, used);
                return null_mut();
            }
        }
        let r = crate::sys::sys(una_abi::SYS_SBRK, bytes as u64, 0, 0, 0);
        if r < 0 {
            crate::budget::note_oom(bytes, 0);
            null_mut()
        } else {
            r as usize as *mut u8
        }
    }
}
```
- `b0 == 0` means `budget::init()` has not run. Then the grow is refused, never let through uncapped. `init()` is
  `_start`'s first statement, so this happens only if that order is broken.
- On x86 the cfg block is absent. The only change there is the note on a kernel refusal.

**The named out-of-memory end.** A null from `grow` makes `take()` (`heap.rs` about :115-118) return null; the
allocator returns null; the alloc error path panics. So the panic handler is where the name goes.
`user-stria/src/main.rs:958-962`, before:
```rust
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    write(b":: STRIA: panic ::\n");
    exit(3)
}
```
After:
```rust
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    let need = budget::OOM_NEED.load(Ordering::Relaxed);
    if need != 0 {
        // no allocation from here on: a fixed stack buffer and integer formatting only
        let mut l = StackLine::<200>::new();
        l.s(":: STRIA: oom need=").u(need).s(" used=").u(budget::OOM_USED.load(Ordering::Relaxed));
        #[cfg(target_arch = "aarch64")]
        l.s(" cap=").u(budget::AARCH64_INTERIM_ROOM);
        l.s(" ::\n");
        write(l.bytes());
        if selftest::ARMED.load(Ordering::Relaxed) {
            write(b":: STRIA: end -> FAIL edl=FAIL edl_reason=oom ::\n");
        }
        exit(4)
    }
    write(b":: STRIA: panic ::\n");
    exit(3)
}
```
- `StackLine` is a new 30-line, no-alloc formatter in `main.rs` (a `[u8; N]` and a length; `s` appends bytes, `u`
  appends a decimal `usize`; it truncates at N, never panics).
- `selftest::ARMED` is a static `AtomicBool`, set where the trigger (R3.3) matches.
- The out-of-memory end is the app's own named end, with exit code 4, apart from a plain panic's 3. In self-test
  mode the kernel's tail check sees `FAIL` with `edl_reason=oom`.
- Stria cannot drain the kernel heap past `AARCH64_INTERIM_ROOM` (16 MiB) plus the one grow's page rounding. That
  rounding is up to 4 KiB, because the check counts `bytes` before the kernel rounds them.

## R4.3 The run count R is the decoders the core really holds

**The rule.** `render/video.rs:41-45` holds `live`, `mix` and `stack[STACK_UNDER = 2]` (`ae22e8e9d`), so up to 4 open
video runs. A dissolve or an opacity keeps a `mix` run open beside `live`, and a stack keeps up to 2 more. So:
- **R = 4** whenever the timeline has any mix (a dissolve, a wipe, or an opacity below 100) or any stack;
- otherwise **R = min(video tracks, 4)**.
R2.5's `R = min(video tracks, 4)` is wrong for any mixed or stacked timeline (pointer added there). The open-time
admission uses this R. One track with a dissolve costs the same as 4 tracks.

**The envelope, restated** (MiB). Same formula as R2.5/R3.4: pictures 2 × R × picture class; decoder refs
R × bytes_per_px × w × h; rasters 4 × class(4wh); WORK 4. Room: x86 60.5, aarch64 15.5 (AARCH64_INTERIM_ROOM less
the 512 KiB framebuffer class) [R5: was misprinted 15.7; the figures below were computed with 15.5]. [R5: WORK 4 MiB is
replaced by a named 1 MiB side allowance and room is taken from LIVE bytes; this table and the refused list are
restated in ROUND 5 §R5.1.] "left" is room − need; `—` is refused.

| codec, size | cuts only, 1 track: need | x86 left | a64 left | any mix or stack (R=4): need | x86 left | a64 left |
|---|---|---|---|---|---|---|
| VP8 320x240 | 6.8 | 53.7 | 8.7 | 9.3 | 51.2 | 6.2 |
| VP8 640x360 | 10.1 | 50.4 | 5.4 | 16.3 | 44.2 | — |
| VP8 1280x720 | 28.3 | 32.2 | — | 53.1 | 7.4 | — |
| VP8 1920x1080 | 53.9 | 6.6 | — | 107.5 | — | — |
| VP9 320x240 | 8.9 | 51.5 | 6.6 | 17.8 | 42.7 | — |
| VP9 640x360 | 16.1 | 44.4 | — | 40.4 | 20.1 | — |
| VP9 1280x720 | 52.4 | 8.1 | — | 149.5 | — | — |
| VP9 1920x1080 | 107.3 | — | — | 321.3 | — | — |
| AV1 320x240 | 8.8 | 51.7 | 6.7 | 17.2 | 43.3 | — |
| AV1 640x360 | 15.7 | 44.8 | — | 38.6 | 21.9 | — |
| AV1 1280x720 | 50.6 | 9.9 | — | 142.4 | — | — |
| AV1 1920x1080 | 103.4 | — | — | 305.5 | — | — |
| H.264 8-bit 320x240 | 8.3 | 52.2 | 7.2 | 15.1 | 45.4 | 0.4 |
| H.264 8-bit 640x360 | 14.5 | 46.0 | 1.0 | 33.9 | 26.6 | — |
| H.264 8-bit 1280x720 | 45.9 | 14.6 | — | 123.4 | — | — |
| H.264 8-bit 1920x1080 | 93.4 | — | — | 265.7 | — | — |

The figures come from `scratch/striahome/envelope.py` with R as above. The "cuts only, 1 track" column is R3.4's
single-track column, unchanged.

**Refused by name at open** (`reason=over-room need_kib= room_kib=`, before any decoder exists; never an allocation
panic mid-play). This list replaces R2.5's and R3.4's:
- **x86:**
  - VP8 1920x1080 with any mix or stack, **including a single track with one dissolve** (need 107.5 > 60.5);
  - VP9, AV1 and H.264 at 1280x720 with any mix or stack;
  - VP9, AV1 and H.264 at 1920x1080, even cuts only.
- **aarch64:**
  - VP8 640x360 with any mix or stack;
  - VP9 and AV1 320x240 with any mix or stack;
  - H.264 640x360 with any mix or stack;
  - every codec at 1280x720 and above;
  - VP9 and AV1 at 640x360, even cuts only.

**The fixture gets a dissolve.** The R3 fixture is cuts only, so R > 1 was not exercised. Event 002 becomes a
4-frame dissolve at the cut (the CMX two-line form, `timeline_core/src/edl.rs:32-39` at `ae22e8e9d`):
```
001  STRIAREL V     C        00:00:00:12 00:00:00:22 00:00:00:00 00:00:00:10
002  STRIAREL V     C        00:00:00:22 00:00:00:22 00:00:00:10 00:00:00:10
002  STRIAREL V     D    004 00:00:01:05 00:00:01:15 00:00:00:10 00:00:00:20
003  STRIAREL A     C        00:00:00:12 00:00:00:22 00:00:00:00 00:00:00:10
004  STRIAREL A     C        00:00:01:05 00:00:01:15 00:00:00:10 00:00:00:20
```
- The audio events stay cuts. The audio expectations (2 × 17,640 frames, 35,280 in all) are unchanged.
- The step count stays 20. The fixture's R is now 4 (one mix). Its need is 9.3 MiB: 6.2 MiB left on aarch64,
  51.2 on x86.
- Steps out_t 10..13 are dissolve steps:
  - the outgoing side reads source frame 22 + j (j = 0..3, 880..1000 ms), from the run keyed at 400 ms, past 001's
    out point (the handle);
  - the incoming side reads event 002's frames, unchanged from R3's table.

**Dissolve steps, expected** (read from `834dbada…ed59` by `scratch/striahome/p2.py` with the same show rule):

| out_t | outgoing pick (mutated) | incoming pick (mutated) | weight t |
|---|---|---|---|
| 10 | k26 (k25) | k36 (k35) | 1/5 |
| 11 | k27 (k26) | k37 (k36) | 2/5 |
| 12 | k29 (k27) | k38 (k37) | 3/5 |
| 13 | k30 (k29) | k39 (k38) | 4/5 |

Under the origin mutation, both sides of every dissolve step change, so all 4 steps turn red (R4.1's 20-of-20).

**The expected picture for a dissolve step** is built by the test, not read from the renderer:
- [R5: when these pictures are kept and freed: ROUND 5 §R5.1(b).] the reference decode's RGBA of the outgoing pick is `out`, and of the incoming pick is `b`;
- the weight is written in the test as `Frac { num: j + 1, den: 4 + 1 }`. That is the schedule's formula
  (`schedule.rs:437`, linear ease). The test does NOT take it from `Step::vmix`;
- the blend is `timeline_core::vmix::mix_step(TransitionKind::Dissolve, t, out, b, 320, 240)` (`vmix.rs:22`).
  This is the one piece of arithmetic the oracle shares with the renderer.
  - What the step checks: which frames are picked on BOTH runs, and the weight at each step.
  - What it does not check: the blend formula itself. That stays covered by `timeline_core`'s and `pixel_core`'s
    host tests, which the R2 test section names.
- Each comparison is exact (tolerance 0), and is hashed and compared like the cut steps.

**The test section gains one line** (the round-2 test list, offline leg): "One fixture event (002) is a 4-frame
dissolve, so R = 4 and the mix run is exercised; its 4 steps compare against `mix_step` of the two reference
pictures at weight (j+1)/5."

# ROUND 5

The measurer's read of round 4 (`5613f4bcf`) held the panic path, the BRK0 startup order, the dissolve fixture
under both mutations, the UNSHOWN deadline and R = 4. This round fixes the one blocker (R5.1) and takes two
conditions (R5.2) and the cloud's C5 (R5.3). The seat adopts the fixes as written.

## R5.1 Room is counted from LIVE bytes, and the self-test's resident set is stated

**The flaw.** R3.5's `room()` subtracts `SYS_SBRK(0) − brk0`. That is the break's HIGH-WATER mark, and the heap
never gives memory back (`heap.rs:12`). After the film leg and the reference decode, the break stays where they
pushed it. Memory they freed sits on the class free lists, and later legs can reuse it, but `room()` counts it as
spent. So later opens were checked against memory the self-test had already used and freed.

**(a) The rule.**
```rust
/// What a new open may still take: the capacity less the bytes handed out NOW (freed blocks are reusable).
pub fn room() -> usize {
    let live = crate::HEAP.usage().0;                      // heap.rs:101, live bytes by class size
    capacity().saturating_sub(live)
}
#[cfg(target_arch = "aarch64")]
fn capacity() -> usize { AARCH64_INTERIM_ROOM.min(window_capacity()) }
#[cfg(not(target_arch = "aarch64"))]
fn capacity() -> usize { window_capacity() }
/// window top (window_base + USER_WINDOW_BYTES − USER_STACK_MAX − 4096) less brk0: fixed for the program's life.
fn window_capacity() -> usize { /* R3.5's window top */ window_top().saturating_sub(brk0()) }
```
- **x86 had the same flaw:** its room was `window top − SYS_SBRK(0)`, also a high-water figure. The live-bytes rule
  replaces it on both arches. It is one function, with only `capacity()` depending on the arch.
- **The hard backstop is R4.2.** Live bytes credit a freed block as reusable, but a freed block serves only its own
  size class (the heap never splits or merges, `heap.rs:120-123`). So an admission can pass while the break still
  has to grow. On aarch64 a grow past `AARCH64_INTERIM_ROOM` is refused by `Sbrk::grow`, and the end is the named
  `:: STRIA: oom` line of R4.2. [EXECUTOR, measurer's condition 2: the x86 sentence that stood here, "On x86 the window
  refuses it", was FALSE.] On x86 `sys_sbrk` TERMINATES the caller past its APPFAULT ceiling (half the free kernel heap
  at launch; `kernel/src/arch/x86_64/memory.rs` `sys_sbrk`'s ceiling check and `xwin_oom` / `xwin_ceil_arm`), with the
  kernel's `[task] oom slot= heap_kb= ceiling_kb= reason=ceiling` line and no Stria line at all; only a grow past the
  window cap itself answers `-ENOMEM` (then Stria's `:: STRIA: oom` line). So x86's `capacity()` is an UPPER BOUND, not
  the room the kernel grants (`budget.rs` says so). Neither end is a kernel panic. The figures that show how far the
  two figures drift apart are on the end line, (c).

**(b) The self-test's resident set.** All figures are class-sized (live bytes count classes), at 320x240 VP8,
against aarch64's 16 MiB.

What changes in the code:
- **The film session is DROPPED before the EDL legs.** The end branch (`main.rs:848-854`) no longer calls
  `after_film` while `cur` is borrowed. It sets `pending = Some(end_fields())` and calls `s.audio_stop()`. At the
  loop's top level, after the last use of `s`:
  ```rust
  if let Some(f) = pending.take() { cur = None; selftest::after_film(&mut win, f); }
  ```
  So `cur = None` runs BEFORE the legs. R3.8's "sets `cur = None`" after them is superseded.
- **The reference decode keeps 4 pictures, not 8.**
  - Kept: the 4 OUTGOING picks (k26, k27, k29, k30), as RGBA. Each is 307,200 B, in the 512 KiB class, so 2 MiB
    in all.
  - Why 4 is enough: the reference decode reads the 400 ms run (to k30) before the 801 ms run, so all the outgoing
    picks exist before any incoming one. When incoming pick k36+j is converted, the test blends it with outgoing
    j at weight (j+1)/5 (R4.3), hashes the result as expected step 10+j, and frees outgoing j.
  - All 4 are freed by the time k39 is converted. The ref leg ends holding only the 20 expected hashes. No picture
    outlives the ref leg.
  - The ref leg's work is now 48 + 5 decodes, 36 + 4 conversions and 4 blends, so 97 units. R4.1's divisor and the
    `ref` row are corrected in place.
- **The offline leg's state is freed before the live leg opens.** The `Renderer`, its `Runs` and the leg's
  `SourceIndex` runs are dropped at the offline leg's end. The reel's bytes (one 256 KiB class) are read once and
  shared by the ref, offline and live legs; they are freed after the live leg.

**The arithmetic at each open** (aarch64; room = 16 MiB − live at that open). Decoder state is R × 460,800 B raw.
"side" is the 1 MiB allowance of (d). These are estimates until the first run prints (c).

| open | live before it (MiB) | room (MiB) | need (MiB) | left (MiB) |
|---|---|---|---|---|
| film (`Session::open`) | FB 0.50 + manifest and EDL text ≤ 0.06 = 0.56 | 15.44 | file 0.25 + refs 0.44 + side 1.00 = 1.69 | 13.75 |
| ref (after the film drop) | 0.56 | 15.44 | file 0.25 + refs 0.44 + 1 picture 0.19 + 1 RGBA 0.50 + 4 kept RGBA 2.00 + side 1.00 = 4.38 | 11.06 |
| offline (R = 4) | 0.56 + reel 0.25 = 0.81 | 15.19 | pictures 2×4×0.1875 = 1.50 + refs 4×0.44 = 1.76 + rasters 4×0.50 = 2.00 + side 1.00 = 6.26 | 8.93 |
| live (R = 4, offline freed) | 0.81 | 15.19 | 6.26, as offline | 8.93 |
| room (`Budget::bytes(1)`) | 0.81 | 15.19 | 0, refused as `picture` before any decoder | — |

The expected high-water mark: the ref leg's five 512 KiB blocks (one RGBA, four kept) are reused by the offline
leg's four 512 KiB rasters. The offline leg's decoder and picture classes are reused by the live leg, which has the
same codec, size and R. So the break should top out near 0.81 + 6.26 + the ref leg's 512 KiB-class surplus, about
7.6 MiB. With no reuse at all, the sum of the legs is about 18.6 MiB. That is over 16, and R4.2's refusal names it.
The end line's figures (c) tell which case the lane is in.

**(c) The end line carries the figures.** Two fields are added to the ONE end line (R3.8/R4.1). Each is sampled at
the end of each leg, after that leg's frees:
```
brk_kib=<film>/<ref>/<offline>/<live>/<room> live_kib=<film>/<ref>/<offline>/<live>/<room>
```
- `brk_kib` is `(SYS_SBRK(0) − brk0) / 1024`.
- `live_kib` is `HEAP.usage().0 / 1024`.
- A leg not run (UNSHOWN, or after a FAIL that stops the legs) prints `-` in its slot.
- `edl_heap_peak_kib` stays as it is.

**(d) WORK goes.** `WORK` = 4 MiB (`main.rs:93`) was demanded at admission but nothing ever allocates against it
by name. It is DELETED from both admissions (`Session::open`, `main.rs:320`; `edl::Player::open`). In its place is
`SIDE = 1 << 20`, with named uses. These are the things R2.5 listed as not counted, which ARE allocated after
admission:
- the demuxer's order tables, one copy per run (`demux_core/src/lib.rs:367-376`);
- the audio decoder's state (Vorbis setup and codebooks), at most 2 audio runs open, and the sinc's tables;
- the `run_pcm` / `sound` chunk buffers (`render.rs:440`, `render/sound.rs:211`) and the live leg's sound ring.

`SIDE`'s size is an estimate, stated as one. Its doc comment names those uses. The first run's `live_kib` and
`edl_heap_peak_kib` give the measured figure, and an under-estimate ends in the named oom of R4.2.

**The envelope, restated** with `SIDE` 1 MiB for `WORK` 4 MiB. It supersedes R4.3's table. Room is x86 60.5 and
aarch64 15.5, i.e. capacity less the framebuffer's 512 KiB live; "left" is what remains for the reel files, and `—`
means refused. The figures come from `scratch/striahome/envelope.py`.

| codec, size | cuts, 1 track: need | x86 left | a64 left | any mix or stack (R=4): need | x86 left | a64 left |
|---|---|---|---|---|---|---|
| VP8 320x240 | 3.8 | 56.7 | 11.7 | 6.3 | 54.2 | 9.2 |
| VP8 640x360 | 7.1 | 53.4 | 8.4 | 13.3 | 47.2 | 2.2 |
| VP8 1280x720 | 25.3 | 35.2 | — | 50.1 | 10.4 | — |
| VP8 1920x1080 | 50.9 | 9.6 | — | 104.5 | — | — |
| VP9 320x240 | 5.9 | 54.5 | 9.6 | 14.8 | 45.7 | 0.7 |
| VP9 640x360 | 13.1 | 47.4 | 2.4 | 37.4 | 23.1 | — |
| VP9 1280x720 | 49.4 | 11.1 | — | 146.5 | — | — |
| VP9 1920x1080 | 104.3 | — | — | 318.3 | — | — |
| AV1 320x240 | 5.8 | 54.7 | 9.7 | 14.2 | 46.3 | 1.3 |
| AV1 640x360 | 12.7 | 47.8 | 2.8 | 35.6 | 24.9 | — |
| AV1 1280x720 | 47.6 | 12.9 | — | 139.4 | — | — |
| AV1 1920x1080 | 100.4 | — | — | 302.5 | — | — |
| H.264 8-bit 320x240 | 5.3 | 55.2 | 10.2 | 12.1 | 48.4 | 3.4 |
| H.264 8-bit 640x360 | 11.5 | 49.0 | 4.0 | 30.9 | 29.6 | — |
| H.264 8-bit 1280x720 | 42.9 | 17.6 | — | 120.4 | — | — |
| H.264 8-bit 1920x1080 | 90.4 | — | — | 262.7 | — | — |

**Refused by name at open** (this replaces R4.3's list; a row with "left" smaller than its reel files is refused
too):
- **x86:** unchanged from R4.3:
  - VP8 1920x1080 with any mix or stack, including a single track with one dissolve (104.5 > 60.5);
  - VP9, AV1 and H.264 at 1280x720 with any mix or stack;
  - VP9, AV1 and H.264 at 1920x1080, even cuts only.
- **aarch64:**
  - every codec at 1280x720 and above;
  - VP9, AV1 and H.264 at 640x360 with any mix or stack.
  - VP8 640x360 mixed, VP9/AV1 320x240 mixed and VP9/AV1 640x360 cuts now fit. They have 0.7 to 2.8 MiB left for
    files, so they are admitted only with small reels.

## R5.2 Conditions

**`AARCH64_INTERIM_ROOM` is `pub(crate)`** in `user-stria/src/budget.rs`: `pub(crate) const AARCH64_INTERIM_ROOM:
usize = 16 << 20;`. Only `budget.rs`, `heap.rs` (R4.2) and `main.rs`'s panic handler read it.

**`OOM_NEED` is cleared on every graceful refusal path,** so a later, unrelated panic is not named oom:
- `budget.rs` gains `pub fn clear_oom() { OOM_NEED.store(0, Ordering::Relaxed); }`.
- `user-stria/src/sys.rs:109-111`, before:
  ```rust
      if v.try_reserve_exact(size).is_err() {
          return Err(una_abi::ENOMEM);
      }
  ```
  after:
  ```rust
      if v.try_reserve_exact(size).is_err() {
          crate::budget::clear_oom(); // a refusal handled here, not an oom end
          return Err(una_abi::ENOMEM);
      }
  ```
- `user-stria/src/sys.rs:149-151`, the same: `crate::budget::clear_oom();` before the `break`.
- Library paths that refuse gracefully (`try_reserve` in pixel_core and raw_core: `gif.rs`, `jpeg.rs`, `lib.rs`,
  `png/decode.rs`, `png/encode.rs`, `svg.rs`, `webp.rs`; `cr2.rs`, `decode.rs`, `lib.rs`, `nef.rs`, `tiff.rs`,
  `wb.rs`) cannot call into Stria. For them, and for any path not listed, the heap clears the note on the next
  successful allocation. `heap.rs:143-152`, in `alloc`, after `i.peak = i.peak.max(i.live);`:
  ```rust
              if crate::budget::OOM_NEED.load(Ordering::Relaxed) != 0 {
                  crate::budget::OOM_NEED.store(0, Ordering::Relaxed);
              }
  ```
  A real oom goes from the null grow, through `handle_alloc_error`, to the panic with no allocation in between, so
  its note is still set. A graceful refusal followed by any successful allocation is cleared. The only case left
  open is a library refusal followed by an unrelated panic with no allocation in between; that is stated here as
  a residual.

**For the executor: the dissolve's incoming side.**
- The incoming side goes through `own` (`render/video.rs:135-146` at `ae22e8e9d`), with
  `tl.reel_fit(id, false)`: `s.vmix.is_none()` is false on a dissolve step.
- The outgoing side goes through `reel_fit(o, false)` (`:169`).
- `place_step` (`:178`) returns `None` for a plain dissolve.
- All three are identity for a 320x240 reel into a 320x240 programme. So the oracle's `out` and `b` are the
  reference decode's RGBA as it is, with no fit, crop or placement applied.

## R5.3 The cloud's C5: the new base and `Options.raster`

**The base moves to `origin/exec-rmbp-striarender` `3b85b8414`.** This designer did not read `3b85b8414`: it is not
in this worktree's object store, and fetching is outside this brief. **Every line number cited at `ae22e8e9d` in
this file must be re-checked by the executor at `3b85b8414`** before it is used. This covers render.rs, render/video.rs,
render/sound.rs, schedule.rs, vmix.rs and edl.rs.

**Where Stria passes `Options.raster`.** C5 gives `Options { rate, proxy, raster }`, where
`raster: Option<(u32, u32)>` and `None` is today's behaviour (the programme's own size).
- Stria builds `Options` in one place: `edl::Player::open`, as the last argument to `Renderer::new`
  (`render.rs:273` at `ae22e8e9d`, re-checked at `3b85b8414`).
- Stria passes `None` for every reel at or above 1920x1080, and whenever the window's picture area is not smaller
  than the source size.
- It passes `Some((w, h))`, the window's picture area, ONLY when that area is below the source size in both
  dimensions.
- The admission (R5.1) computes its raster term at the size the core will really use: `class(4·w·h)` of the
  `Some`, or of the programme size for `None`.
- The self-test fixture (320x240 into a larger window) passes `None`, so its figures above are unchanged.
- The offline leg of a `Some` render does not compare against the reference decode's pictures. Cut 1's self-test
  passes only `None`.

**`to_i16`.** The cloud makes it `pub` as `timeline_core::render::to_i16` in STRIAEXPORT C1. That supersedes the ask
STRIAHOME-TOI16 (R3.8, pointer added). `selftest.rs`'s copy is deleted in the commit that moves Stria onto C1.

# EXECUTOR NOTES (Cut 1, exec-striahome, base 3b85b8414)

Where this design and the code at the base disagree, the code was followed:
- **R2.2 VRun pull, "prepend `track.frame_prefix`":** demux_core `packet_at` already prepends it (`lib.rs:417-423`), so
  `next_packet` data carries it. `VRun` does NOT prepend again. main.rs `Session::pull_video` prepends it a second time
  (pre-existing; harmless only for tracks with an empty prefix); left as found.
- **R2.2 "VP9, AV1 and H.264 frames are moved where the core API allows":** `each` lends a borrowed picture to both
  callers, so `Planes` copies every codec's planes tight.
- **R5.1 table, room row "refused as `picture`":** the room leg's open (room 4096) is refused by Stria's own admission,
  `over-room`, before any renderer exists (R2.7's word). The `picture` refusal is the core's and is not reached.
- **R5.1(a) x86 sentence:** corrected in place (measurer's condition 2).
- **Line numbers at 3b85b8414:** `Renderer::new` render.rs:280, `video` :343, `step` :374, `render_all` :401,
  `next_step` :429, `frame` :442, `audio_run` :449, `run_pcm` :455, `report_mut` :478, `sound` :541, `format_of` :628,
  Options :238-247; `to_i16` render/sound.rs:44 (still `pub(crate)`; the self-test's copy is marked STRIAHOME-TOI16).
- **Condition 7 (dissolve table, from the file):** read from the cached TEST.WEBM (sha 834dbada…ed59) by its Matroska
  blocks: 82 video frames, keys 0/400/801/1201/1602/2002/2402 ms. The rule gives cuts k14 k15 k17 k18 k19 k20 k21 k23
  k24 k25, incoming k36 k37 k38 k39 k41 k42 k43 k44 k45 k47, outgoing k26 k27 k29 k30; mutated (+40 ms) k13…k24,
  k35…k45, k25 k26 k27 k29. The tables in R2.7 and R4.3 stand unchanged.
- **Condition 1 (brk_kib / live_kib against 16 MiB):** NOT measured — no run showed the app's end line
  (`runs-cut1.txt`). The table's figures stay estimates.
- **ELF sizes (C1's record):** x86 2,087,336 B, aarch64 2,007,888 B, against aarch64's 12 MiB IMAGE_CAP.
- **The lanes:** `arroyo test` (x86) stages no program volume and no `system/test-f`, so `tests stria` SKIPs there
  (R2.9 said so); `kernel8-test` was red at banner-cert before boot. Neither showed the app. See `runs-cut1.txt`.
- **The live leg's bound (R3.6/R4.1: 800 ms + 87 c)** does not count `AUDIO_WAIT_MS` (2 s): a lane whose stream opens
  but is slow to play holds the first picture up to 2 s and may end `live-timeout`. Not changed; to be read on the first
  run that shows the app.


### Executor notes, round 2 (the lane that starts STRIA.ELF; `runs-cut1.txt` ROUND 2)

- **R4.3's sound cut (DESIGN vs CODE):** timeline_core `Timeline::crossfade_of` (lib.rs:799, NLE3b / STRIAXFADEPAIRTOP)
  turns an audio cut that sits at a same-source video dissolve into an audio crossfade of the dissolve's length, so the
  fixture's sound was three runs, the middle one two layers (`:: STRIA: unfit-layer run=1 out_t=10 len=4 layers=2 …`).
  The code wins: the EDL's audio rows now cut at out 14 (003 src 12..26 at 0..14, 004 src 34..40 at 14..20), the
  reference takes per-run lengths (`A_RUNS`), pcm_n stays 35280. The video rows and R4.3's dissolve table are unchanged.
- **The lanes, corrected:** the default `arroyo test` stick DOES carry APPS/STRIA.ELF and the three test-f files; the
  at-boot battery runs before x86 QEMU's deferred SCSI bring-up binds it (~130 s). The x86 lane that shows the app is the
  deferred battery (`UNAOS_TESTS_AT_BOOT=`, honoured by the builder since 5449a8800) with `tests stria` typed once the
  stick binds, plus `UNAOS_HDA=1 UNAOS_HDATONE=1` for a sink.
- **Condition 1:** measured on x86 only — brk_kib peaks 7784, live_kib peaks 2058 (KiB), under 16 MiB. aarch64 NOT measured.
- **The live leg's bound:** x86 ended `edl_live=7/7` on the audio clock; no `live-timeout`; AUDIO_WAIT_MS not touched.
- **Reads:** sys.rs asks a refused read/stat chunk again (8 times, 20..160 ms apart); x86 QEMU's stick answered −EIO
  mid-file. The room leg's refusal is said `-> REFUSED` (it is the leg's subject, not a fault).
