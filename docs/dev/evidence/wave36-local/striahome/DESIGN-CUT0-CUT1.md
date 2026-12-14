# STRIAHOME — design for Cut 0 and Cut 1 (STRIA.ELF plays an EDL through timeline_core::render)

Designer's document. No code was written, built or run. Read at:
- this tree, branch `exec-striahome` @ `7fd88b63d` (kernel, user-stria, una-abi, demux_core, type_core, prefs_core);
- the cloud render core, `origin/exec-rmbp-striarender` @ `848a7708c` (read with `git show`; not an ancestor of
  `7fd88b63d`; merge base `672feab4d`);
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
| `media::planes`, `scale_then_convert` (yuv_core `pick`, `to_rgba`) | `user-stria/src/media.rs:61`, `:71` | `Picture::rgba_into` converts full size through the same `planes` + `pick` |
| `media::Sound::new` / `audio_core::container::open_demuxed` | `user-stria/src/media.rs:286`, `main.rs:343` | `AudioRun` opens the reel's sound through the same door |
| `sys::read_file`, `sys::stat_size` | `user-stria/src/sys.rs:100`, `:72` | reels, sequence files and fonts are read by them |
| `heap::Heap::usage` | `user-stria/src/heap.rs:101` | the wire's `heap_peak_kib=` |
| vplay's reel rule (`dir/<reel>` + `.MP4/.WEBM/.MKV/.WAV`, a WAV by `Demuxer::open_wav`) and `origin` | `kernel/src/video/vplay.rs:1054`, `:1057`, `:920` | ported into `user-stria/src/edl/source.rs`; the kernel copy is deleted at Cut 2+3 |
| `EditorState::open(text, 25)` | `timeline_core/src/editor.rs:65`; the kernel call `vplay.rs:1048` | the same call |
| `Renderer::new` / `video` / `sound` / `render_all`, `Budget::bytes` | `render.rs:273`, `:325`, `:468`, `:383`; `render/budget.rs:16` | driven as `ring3-call-table.md` states |
| `striaapp::ensure` / `selftest` (the spawner fixture) | `kernel/src/striaapp.rs:44`, `:52-131` | its spawn-wait-tail body becomes `run(argv, report, verdict)`; `tests stria` and the new `tests striaedl` both call it |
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

### 1.4 The budget (derived; no new cap)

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
  aarch64 arms a ceiling of its own. Number: the next free at the executor's base (77 at `7fd88b63d`). STRIA's budget
  (1.4) then reads `room = min(window room, SYS_MEM_ROOM())`.
- Also LATER, user-stria only: the heap's power-of-two classes double a raster's cost (8,294,400 B takes 16 MiB) and top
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
   (its ceiling or its window, the lower) / -errno.` and `pub const SYS_MEM_ROOM: u64 = 77;` (the next free number at the
   executor's base), with the number added to the syscall list the uniqueness assert reads if one exists at that base.

keymap.rs, xhci/mod.rs, player.rs, quartzite, bandy, text.rs, audio_core: no line in any item. 0-C reads keymap's three
public readers from outside the file; 0-D calls `player::media_key` unchanged; 0-J needs no xhci row.

---

## Order of commits (Cut 1; each type-checks on both arches by `./arroyo check`, whose `USER_CHECK_MATRIX` carries
user-stria x86_64 and aarch64, `unaos/arroyo:6405` and `:6420`)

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
Cut 1 removes nothing from the kernel and adds ~40 lines (the fixture).

## Open points not settled from the code

1. `design.md` §2 and §6 at `848a7708c` name `Options { raster }` and `Renderer::new(.., &mut Cache)`; the built
   `render.rs:238-243` has `Options { rate, proxy }` and no cache argument, and the raster is the first video reel's size
   (`render.rs:273-293`). `memory.md`'s 640x360 preview row is therefore reached only with reels of that size or by a source
   that reports a smaller `VideoFacts` and scales its own pictures. Whether Stria should do the latter (a window-sized
   preview raster) is the seat's decision; it lowers rasters and pictures, not decoder reserves.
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
