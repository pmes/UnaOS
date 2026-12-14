# STRIAEXPORT — design (executor striaexport, cut 848a7708c, branch exec-rmbp-striaexport)

## ALIGN

(a) CODEX handler: **Stria** (CODEX §2 A/V, "Premiere, VLC"). The export is how Stria's editor turns a timeline into files.
Seam: `shared-core`. The new crate's first doc line is `CHARTER: Stria — shared-core`.

(b) BP-shape-2 / BP-handlers-4 / R104. The capability becomes ONE no_std + alloc core, **`unaos/libs/media/export_core`**
(a sibling of timeline_core, so timeline_core names no encoder). It implements `timeline_core::render::{FrameSink, PcmSink}`.
It names h264enc_core (`rgba::RgbaEncoder`), demux_core `build` (`MuxStream` / `mux`, `coded_video_*`, `pcm16_*`,
`mp4a_*`, `Mp4Extras`, `Container`, `Sink`), audio_core (`aac::enc::Encoder`), pixel_core (`encode_rgba`), yuv_core
(`pick`, `kr_kb`) and timeline_core (`render`, `view::Canvas`, `export_presets`).
Two callers:
1. the host, `handlers/stria/src/nle_export.rs`, switched in this arc;
2. the UnaOS ring-3 app STRIA.ELF (`unaos/crates/user-stria`), wired by the bench (call table in §7).

The kernel's `video/export.rs` is a third copy of the same behaviour. It is NOT a caller: it stays untouched (read at
a764e87ca) until the bench's landing deletes it. Lines that stay outside the core, each face-only:
- host: the `RenderSink` adapter over `nle::render` (its f32 PCM quantised by `pcm16`, the host render's own type);
  `std::fs` files under a directory; `export_png`'s read-back; `pass1_stats`'s `pass1/` directory; the CLI and face word
  parsers (`qcomp_of` … `rate_word_into`, `audio_named`, `audio_word`, `VIDEO_NAMES`, `AUDIO_NAMES`). These are text
  tables, not the sink: owed STRIAEXPORT-WORDS, moved when the ring-3 face reads them.
- ring 3: a `Files` impl over `SYS_PATH_WRITE` (file access), the progress band, and the Esc stop (input).

(c) Rows, each checked against the planned diff:
- KEPT BP-shape-1: no una-abi line; ring 3 uses `SYS_PATH_WRITE` as it stands (offset writes, 32 KiB per call, `una-abi/src/lib.rs:1294-1307`).
- KEPT BP-shape-2: one core in `unaos/libs/media`; both callers link it.
- KEPT BP-shape-10: no third-party crate. The deps are in-tree cores; `libm` is already in the tree's graph.
- KEPT BP-handlers-6: no read path is touched.
- KEPT BP-ring3-9 and the BP-ring3 §7 `SYS_PATH_WRITE` row: no kernel line changes.
- CHANGED in place, BP-handlers-4: Stria's core list gains `export_core`, one clause in the existing row.
- CHANGED in place, BP-handlers-14: the NLE5 export clause becomes "the sink is `export_core` (both faces);
  `nle_export.rs` is its host face". It is anchored at `unaos/libs/media/export_core/src/lib.rs`.
- handlers.md is at 119 lines: both edits are in place; no row is added.

(d) LAWS that govern the arc:
- §0: charter before code; invent nothing.
- §3: one arc on my branch; ledger rows at the table's end; never stash; dependencies in-tree first; the blueprint is
  the front gate.
- §4: the executor proves its own fixture, Opus.
- §5: go-red by mutation; `cmd > log 2>&1; echo rc`, never a pipe on a verdict; counts carry the sha.
- §8 R131: measure twice.
- TESTING is R143 as quoted in the brief. RULINGS.md at 848a7708c ends at R136, so I cite the brief's text.

## 1. Measured inventory (host at 848a7708c; kernel at a764e87ca, read only)

### 1a. Host `handlers/stria/src/nle_export.rs` -> core
| host item (line) | becomes |
|---|---|
| `Access`, `VideoConfig`, `Layout` (56-82), `VideoEncoder` (91-109) | core `Access`, `VideoConfig`, `Layout`, `Encoder`; the host re-exports `export_core::Encoder as VideoEncoder` |
| `PngSequence`, `RawSequence` (111-142) | core `enc.rs`, same names and behaviour, re-exported |
| `H264Encoder` + `new`/`with_*`/`h264_units`/`stats`/`keep_stats`/`with_two_pass`/`with_pass2_opts`/`with_hrd`/`with_scenecut`/`with_aq`/`with_min_keyint` (144-208, 579-586, 701-709, 780-810, 886-894, 953-960) | core `enc.rs`. The stats handle stays `Rc<RefCell<Vec<PicStat>>>` (alloc's Rc: the same type to callers). |
| `I420Raw`, `fit_into`, `Y4m` (588-699), `Scaled`/`scaled`, `HalfSize`/`half_size` (1067-1156) | core `enc.rs` (they already sit on timeline_core's `Canvas`) |
| `AudioOut` (210-221), `ExportReport` (223-234) | core `AudioOut`, `Report` (re-exported as `ExportReport`) |
| `wav_header` (273-292), `Wav` | core `sink.rs` |
| `ExportSink` fields, `store`, `frame_inner`, `pcm_inner`, `finish`, `video_track`, `btrt` (302-482, 813-829) | core `Export<F: Files>` (`sink.rs`), the `Mux::AtFinish` arm byte for byte |
| `aac_track` (530-538), `RGBA_COLOUR` (544) | core |
| `aac_max_bitrate`, `aac_ceiling`, `striaaacratecap_check` + its three consts (1158-1196) | core (it is the sink's check) |
| `H264Opts`, `h264_with`, `video_named`, `video_named_with`, `pass2_of` (765-902, 1198-1211) | core `options.rs` (options -> encoder); re-exported |
| `ExportError` (236-266) | STAYS host (`std::io::Error`); gains `From<export_core::Fail<std::io::Error>>`, each arm onto today's variant, so `Display` is unchanged |
| `pcm16` (269), `impl RenderSink for ExportSink` (484-499), `Ticked` (735-763) | STAY host: the adapter from `nle::render`'s f32 `RenderSink` |
| `export`, `export_as`, `export_as_with`, `export_png`, `pass1_stats`, `export_total` | STAY host: the doors. Bodies re-pointed; signatures unchanged. |
| the CLI and face word parsers (904-1037, 1230-1266), `PresetOpts` | STAY host (STRIAEXPORT-WORDS owed) |

### 1b. Kernel `unaos/crates/kernel/src/video/export.rs` @ a764e87ca -> core (the kernel file is not edited)
| kernel fn (line) | becomes |
|---|---|
| `Opts` (60) | core `Options` (H264Opts + `bframes` + `AudioOut` + container + chapters + reels) |
| `start`, `sink`, `arm_audio`, `sound_tail`, `finish`, `report`, `ENC`, `LAST`, `shell_verb`, `apply_preset`, `write_file` | stays face (the kernel job and its shell; retired by the bench) |
| `frame` (185) | `Export::present` / `present_planes` |
| `Exp::write`, `write_inner` (257-282) | `Export::finish` (`Mux::Stream` arm) |
| `stream_units` (286) | `Export::store` (`Mux::Stream` arm: tracks declared at `begin`, the avcC restated by `respec` at the first unit) |
| `abandon` (303) | `Export::abandon` (`Files::remove`); the host never calls it, as today |
| `bus` (359-489), the offline Mix | gone: the render core's ONE stream is the sound |
| `VfsOut` (492) | face (ring 3: `PathOut` over `SYS_PATH_WRITE`) |
| `ExpColour`, `RGBA_COLOUR`, `file_colour`, `with_pair`, `Exp::push`, `colour_entry`, `set_reels` (517-594) | core `colour.rs` `FileColour` (the planes path) |
| `ExpSound`, `stream_sound`, `sound_feed`, `sound_push`, `sound_close` (606-727) | core `sound.rs`: PCM16 1024-frame packets and the streamed AAC units, the biggest unit tracked, `respec` + priming edit at finish. NOT moved: the cut/pad to the video's length. That rule exists for the kernel's capture mixer, which runs past the picture; the render core's stream already has the range's length, and the host never cut or padded. |
| `sized`, `push_sized`, `SWITCHED`, `preset_scaled`, `preset_fit` (750-851) | not moved. The render fits every frame into the programme raster (STRIARENDER D-V2), so only Adopt hands the encoder a second size, and the host refuses that by the encoder's name (`nlesizepolicy`). The preset scale is the host's `Scaled` (moved). |
| `set_extras` (860) | `Options::chapters` |

### 1c. The core's additive lines in timeline_core (for the warning to STRIARENDER C3/C4)
These are inserts and new tail items only; no existing line changes.
- `render.rs`, trait `Picture` after line 46: one method `fn planes(&self) -> Option<Planes<'_>> { None }`.
- `render.rs`, trait `FrameSink` after line 175: two methods, `fn takes_planes(&self) -> bool { false }` and
  `fn present_planes(&mut self, _out_t: i64, _p: &Planes) -> bool { false }`.
- `render.rs` `video()`, one line inserted before line 348:
  `if sink.takes_planes() && self.plain_step(src, &s, sink)? { self.report.frames += 1; return Ok(Video::Shown(s.out_t)); }`.
- `render.rs` `render_all()`, one line inserted before line 402, the same shape with `continue`.
- `render.rs` file tail, a STRIAEXPORT block:
  - `pub struct Planes<'a> { w, h, y, u, v, y_stride, uv_stride, colour: Option<demux_core::colour::Colour> }`: 8-bit
    4:2:0 only.
  - `impl<S: Source> Renderer<S> { fn plain_step(..) }`. It returns false, touching nothing, unless the step shows its
    own source picture untouched: `s.vmix` None, `s.src` a media reel (no title, no sequence), `grade_at` IDENTITY, and
    `crop_at` NONE or an Xform. Otherwise it does `runs.hand(s)` once and calls `video::own_planes`.
- `render/video.rs` file tail: `pub(crate) fn own_planes(..)`. It is `own`'s body with one hook: the same budget check
  and `frame()`; then, when the Shot is a `Pic` at the raster size, the run's `size` is recorded (as `reel_rgba` would)
  and the picture is offered to the sink. If the sink takes it, nothing is converted. Otherwise the existing
  `reel_rgba` + `cropped` make the RGBA and `present` is called.
- An existing sink (`takes_planes` false) never enters the new code, so every existing output is unchanged by
  construction.

## 2. The traits and types (core; every refusal by name)
```rust
pub trait Files {                                  // the face's directory: each file IS a demux_core build::Sink
    type File: demux_core::build::Sink<Error = Self::Error>;
    type Error;
    fn create(&mut self, name: &str) -> Result<Self::File, Self::Error>;  // create or truncate
    fn remove(&mut self, name: &str) -> Result<(), Self::Error> { Ok(()) }
}
pub trait Encoder {                                // the host's VideoEncoder, moved; one added method
    fn encode(&mut self, w: u32, h: u32, rgba: &[u8]) -> Result<Vec<Access>, Codec>;
    fn encode_planes(&mut self, _p: &Planes, _file: &FileColour) -> Option<Result<Vec<Access>, Codec>> { None } // None: RGBA only
    fn flush, config, layout, colour(reels), bitrate_hint, out_size, coded_size   // unchanged defaults
}
pub enum Codec { Png(PngError), H264(h264enc_core::Error), Aac(audio_core::Error), AacCap { kbps, cap_kbps, rate, channels } }
pub enum Fail<E> { Write(E), Codec(Codec), Mux(String) /* demux_core's own words: an MKV codec, an MKV edit list */ }
pub enum Mux { AtFinish, Stream }                  // see §5's decision
pub struct Options { video: Box<dyn Encoder>, audio: AudioOut, container: Container, mux: Mux, chapters: Vec<(i64, String, Option<i64>)>, reels: (u8, u8) }
pub struct Export<F: Files> { .. }                 // impl FrameSink + PcmSink; finish(tb) -> Result<Report, Fail<F::Error>>
pub fn drive<S: Source, F: Files>(r: &mut Renderer<S>, src: &mut S, x: &mut Export<F>,
    progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<(), DriveFail<F::Error>>   // DriveFail = Render(render::Error) | Export(Fail)
```
- Errors are latched: the first `Fail` stops the render through `FrameSink::stop()`, as `ExportSink.err` does today.
- `drive` (ring 3's road) walks the renderer in TIME order with bounded memory: `video(src, None, x)` per step, then
  `sound(src, &mut Due(x, due))`, where `Due` takes frames only up to the END of the frame just shown (the kernel's
  interleave rule, `stream_sound`). After `Video::End`, sound runs to `End`.
- `Renderer::sound` keeps whatever the sink did not take (render.rs:466-507), so the PCM is the same stream
  `render_all` makes (test D below). `progress` false = stop.

## 3. Memory (the streamed road, `Mux::Stream`)
Peak held by the SINK for a 1080p H.264 + AAC export of any length (render core's own peak: STRIARENDER memory.md,
47.5 MiB for its 3-track worst case):
| item | bytes | grows with length? |
|---|---|---|
| h264enc_core `Encoder` planes `src`/`rec`/`refp`/`fwd` (lib.rs:442-448) at 1920x1088 4:2:0 | 4 x 3,133,440 = 12.5 MB | no |
| + `crop` planes, per-MB grids (8160 MBs) | about 4 MB | no |
| + B pictures held (`bframes` b) | b x 3.13 MB | no |
| the RGBA path's one I420 (`from_rgba_in`); 0 on the planes path | 3.13 MB transient | no |
| AAC: `pend` < 1024 x ch, one held frame, MDCT state | < 64 KiB | no |
| PCM16 packet carry | <= 4 KiB | no |
| coded units | 0: each pushed to the file as it comes out (`MuxStream::push`) | no |
| MP4 index: `Mp4Stream`'s per-sample entry (`SampleSpec` with its data emptied + size u32 + offset u64, about 68 B) | 2 h at 25 fps + 48 kHz AAC: 180,000 + 337,500 samples, about 35 MB | YES: the moov must list every sample |
| Matroska index: one cue per video keyframe (24 B) | 2 h, 1 s GOP: about 173 KiB | yes, small |
| encoder's per-picture `PicStat` (rc.rs:544, about 32 B) | 2 h: 5.8 MB | yes |

So no coded unit is held, and the frame-sized state is fixed. The two index terms grow with the film because the
container needs them. The MP4 one is the large term: owed DEMUX-STREAM-TABLE, a compact per-sample entry in
demux_core, which is not in this arc's files.

Two-pass without holding the film:
1. Pass 1 is `drive` into an `Export` whose `Files` writes nothing (`Discard`, in the core). It keeps only the
   encoder's `PicStat` records, 32 B per picture.
2. Pass 2 plans from them (`with_two_pass`) and streams as above.

The cost is two renders. The host's `pass1_stats` keeps its `pass1/` directory, so its bytes and refusals are unchanged.

## 4. The planes path
- `Export::present_planes` applies the kernel's rule (`Exp::push`, export.rs:550-566). The file colour is fixed at the
  first frame by `yuv_core::pick` (the kernel's `file_colour`) and `with_pair(reels)`.
- Planes whose (Kr/Kb, range) equal the file's go to `RgbaEncoder::push_planes` with no RGBA round trip. Anything else
  answers false, and the renderer then sends the RGBA, which goes through `push_rgba_in` at the file's matrix.
- Only `H264` takes planes. PNG, raw, I420 and Y4M answer `takes_planes` false, so their bytes stay the RGBA path's.
- The host never offers planes: its render is `nle::render` through the `RenderSink` adapter. So its H.264 stays
  `push_rgba` with `RGBA_COLOUR` + the reels pair. That is today's stream, the `H264ENCCOLOURHOST` and `nle5dclitable` pins.

## 5. DECISION FOR THE SEAT: the host's mux-at-finish bytes vs a streamed mux (the STOP the brief asks for)
They necessarily differ. I have not chosen; the design carries both arms as `Mux`. The layouts, from the code:

**MP4 one-shot** (host today; `build::mux` -> `mp4_with`, build.rs:611-659):
`ftyp`(32 B) | `moov` (mvhd, trak v, trak a, udta/chpl when chapters) | `mdat` (8-byte header).
- Samples are interleaved BY INDEX, one sample per chunk (build.rs:646-657): v0 a0 v1 a1 … v34 a34 a35 … a65 for
  NLE1's movie.
- `stco` = those offsets, past the moov.

**MP4 stream** (kernel today; `Mp4Stream`, build.rs:1438-1508):
`ftyp`(32 B) | `mdat` with size 1 + a 64-bit largesize (16-byte header) | samples in PUSH order | `moov` at the end.
- The `stsz`, `stts`, `ctts`, `stss`, `stsc`(1,1,1) and the sample entries are the same tables.
- `stco` holds the push offsets (`co64` past 4 GiB).
- **No `udta/chpl`**: `Mp4Stream::finish` (build.rs:1503) never writes `x.chapters`. That is a defect in the kernel's
  MP4 chapters too.

**MKV**:
- One-shot (`mux`, build.rs:2041-2052) = `MkvStream` fed in dts order across tracks (`decode_order`, :953), Chapters
  before the first Cluster.
- Stream = the same writer fed in PUSH order.
- The host's render delivers each audio run WHOLE at its schedule step (nle.rs `render`, one `pcm` call per run). A
  stream of that order puts a run's audio ahead of its video; Clusters go back in time; the bytes differ.
- Matching dts order needs a hold that grows with the run (an hour-long clip = an hour of audio held). Only a
  time-ordered driver (`drive`, §2) avoids it, and the host cannot use `drive` until its `Sources` implements
  `render::Source` (STRIARENDER C3, nle.rs, not my file).

**What the pins see.** Measured by reading every reader of an exported file in `handlers/stria/tests/{nle_export,nle}.rs`,
`tools/nle/tests/cli.rs`, `vessels/stria-view`:
- No test pins a muxed file's bytes or its length as a number.
- The pins are encoder-unit FNVs (`NLE5DCLITABLE_BEFORE`, `H264ENCTWOPASSQBLURCLI_QBLUR2`, nle_export.rs:680-768/987)
  and fixture FNVs (`NLE6UTP1_NLE_EXPORT_PIN`, nle_export.rs:918; `NLE6UTP1_NLE_PIN`). None of them reads the mux.
- File tests parse back through `Demuxer`, or check `r.bytes == file.len()`.
- `striachaptersmp4_export_mp4_carries_chpl` (nle.rs:14198) needs `udta/chpl` inside the moov.

**Options:**
- **H1 (my recommendation).** The core carries both arms as one option. Ring 3 is `Mux::Stream` (bounded, through
  `drive`). The host is `Mux::AtFinish`, which holds the units and makes ONE `build::mux` call exactly as today: every
  host byte is unchanged, MP4 and MKV. Both writers are demux_core's; the sink logic around them (encoders, colour,
  AAC, WAV, raw, chapters, btrt, the AAC cap) is one copy. Owed: STRIAEXPORT-HOSTSTREAM, the host onto `drive` +
  `Mux::Stream` once STRIARENDER C3 gives `Sources` a `render::Source` impl. Its MP4 becomes the stream layout, which
  no pin reads.
- **H2.** The host streams now, in `nle::render`'s delivery order. MP4: the layout above changes, and every test
  still passes once the chpl line below lands. MKV: audio runs land ahead of their video (non-monotonic clusters).
  Bounded memory on the host today, with a worse Matroska.

**GRANT ASKED (needed by the streamed MP4 under either arm):** one line-neutral fold in
`unaos/libs/media/demux_core/src/build.rs:1503`, making `let moov = bx(b"moov", &m);` read
`m.extend_from_slice(&udta_chpl(&x.chapters)); let moov = bx(b"moov", &m);` (`mp4_with`'s own call, :638).
- Without it, ring 3's MP4 drops chapters, as the kernel's does today.
- The kernel links demux_core, so a kernel MP4 export with markers gains its `chpl`. That is a fix; with no markers
  the kernel's bytes are unchanged.
- A KAT in export_core covers it (stream and one-shot both carry the same `chpl`). If refused, the core states the gap,
  owed STREAM-CHPL.

## 6. Proof plan (all in `unaos/libs/media/export_core/tests/`, plus the host suites unchanged)
Synthetic inputs are built in the tests:
- a `render::Source` of flat 64x48 pictures: Y = 16 + 8·t, U/V constant, `planes()` Some with colour BT.601 limited;
- PCM sample i = `synth_sample`;
- a `MemFiles` (`Files` over `Vec<u8>` sinks).

| test | expected (closed form / structural) | go-red (one-line mutation) |
|---|---|---|
| A stream_parses | `Mux::Stream` MP4 and MKV parsed by `Demuxer`: frames = ticks, each sample's dts/pts/duration/keyframe = the encoder's units, the audio track's rate/channels and total frames = ticks·rate/fps, `colr` = the file colour, chapters equal (MKV; MP4 with the grant) | push the video sample with dts = pts |
| B stream_vs_atfinish | the same units through both arms parse to equal tracks (sample data, times, flags, sample entries) | AtFinish drops the last audio packet |
| C planes_eq_rgba | for a frame exactly representable (the test picks flat (Y,U,V) for which `from_rgba_in(to_rgba(p)) == p` through yuv_core itself, asserted first), the coded units through `present_planes` equal those through `present` byte for byte, and the planes count = frames | swap U and V in the Planes -> Yuv420 map |
| D drive_eq_render_all | `drive` hands the sink the same RGBA frames and the byte-equal PCM stream that `render_all` makes (into a collector), for three PCM sink take patterns | `Due` rounds the frame end down by one tick |
| E colour_rule | first frame planes 709 limited -> file 1/1/1 limited, a later 601 frame enters by RGBA; first frame RGBA -> `RGBA_COLOUR` + reels pair | `with_pair` ignores reels |
| F aac_stream | streamed AAC units = one-shot `aac_track` units (encode in 1024·k pieces vs whole), the respec'd `esds` equal, the priming edit equal | flush omitted |
| G wav_raw_png | WAV header patched (frames), `video.json` text, PNG per frame through `MemFiles` = host's names and bytes | header written before the patch |
| H two_pass_discard | pass 1 into `Discard` writes 0 bytes and yields N `PicStat`; pass 2's units = `with_two_pass` over a held-film run | stats cleared at flush |
| I aac_cap | `aac:600` at 48 kHz stereo refused `AacCap{600, 569, ..}` | cap off by one channel |
| J no_std | `cargo build -p export_core` for the host target with no std feature (the crate is `#![no_std]`); go-red: a planted `use std::vec::Vec;` fails to build | that line |
| K memory | after 300 streamed frames the `MemFiles` hold the bytes and `Export` holds no unit (`held_units() == 0`), the carry < one packet | AtFinish arm used |

Host byte identity, NO test file edited (run once at the last commit, R143):
- `cargo test -p stria --test nle_export`: 41 tests, including `NLE6UTP1_NLE_EXPORT_PIN` 0xe1498435238bff8e,
  `NLE5DCLITABLE_BEFORE[0..8]`, `H264ENCTWOPASSQBLURCLI_QBLUR2` 0x5686ea89b7b03ec3, the HRD btrt pair, the colour
  checks, the MKV round trip;
- `--test nle` (the export, face-export, chapters, size-policy tests among its pins);
- `cargo test -p nle` (cli.rs's export tests);
- `cargo test -p timeline_core`;
- `cargo test -p export_core`.

Host go-red, by name: mutate the core's `wav_header` data field (`raw_sequence_and_wav` red), then revert; mutate the
AtFinish track order (`h264_movie_round_trip` red), then revert. Both are run and quoted.

## 7. Ring-3 call table (STRIA.ELF; `export_core` + `timeline_core { default-features = false, features = ["render"] }` + alloc)
| when | call |
|---|---|
| export asked | `Renderer::new(&tl, range, &src, &src, Budget::bytes(B), Options { rate: Some(48000), proxy: false })` |
| the file | `PathOut` = `Files`: `create(name)` = `SYS_PATH_WRITE(dir/name, PATH_W_TRUNC \| PATH_W_MKDIRS, offset 0, [])`; `write_at(off, b)` = `SYS_PATH_WRITE(path, 0, off + k, chunk)` for 32 KiB chunks (offset <= size holds: the writers append or patch inside); `remove` = `PATH_W_UNLINK` |
| options | `export_core::Options { video: video_named_with("h264", tb, H264Opts{..}), audio: AudioOut::Aac(128), container: Container::of(out_name), mux: Mux::Stream, chapters: tl.chapter_starts(range), reels: tl.reels_colour(..) }` |
| run | `export_core::drive(&mut r, &mut src, &mut x, &mut \|done, total\| { band(done, total); !esc_pressed() })`, then `x.finish(tl.tb)` |
| two-pass | `drive` into `Export::new(Discard, ..)`, the `H264Encoder::stats()` handle, then `with_two_pass(kbps, den, num, stats)` and a second `drive` |
| refusal | `DriveFail::Render(e)` (the renderer's words) / `Fail::{Write, Codec, Mux}` on the band and serial; a failed export calls `x.abandon()` (unlinks what it created) |
| picture | `impl Picture for` user-stria's frame: `planes()` Some for an 8-bit 4:2:0 decoder picture with the track's colour |

## 8. Files and commit split (ids per the coordinator's correction: SR1365, then SR1375-SR1379 in order; SR1366-SR1374 unused)
**C1 SR1365 `export_core: STRIAEXPORT — the one export sink`**
- New crate `unaos/libs/media/export_core`: `Cargo.toml`, `src/{lib.rs, enc.rs, options.rs, sink.rs, sound.rs, colour.rs, drive.rs}`,
  and `tests/{stream.rs, planes.rs, drive.rs, kat.rs}` (A-K). Every file is under 1,500 lines.
- The root `Cargo.toml` member line; `Cargo.lock` as cargo writes it. Only the root lock changes: no unaos/ or user-*
  manifest names the crate.
- timeline_core: the §1c additive lines.
- With the grant: the demux_core line-neutral fold.

**C2 SR1375 `stria: STRIAEXPORT — the host export onto export_core`**
- `nle_export.rs`: the moved items deleted and re-exported under their names; `ExportSink` becomes the `RenderSink`
  adapter over `export_core::Export<HostFiles>` (`HostFiles` = `std::fs` under the dir; its `write_at` seeks only when
  the offset is not the current end, so the WAV patch is the one seek, as today).
- `handlers/stria/Cargo.toml`: the `export_core` dep.
- `docs/dev/blueprint/handlers.md`: BP-handlers-4 and -14 in place.
- Evidence under `docs/dev/evidence/wave36-seat/striaexport/`: this design, gates.log, the cargo logs.
- Full suites once (R143).

Each commit carries one ledger row at the END of `docs/dev/LEDGER.md` (7 cells, `rmbp (Stria)`, `fixed-unflown`) and
the MEASURE line. `./arroyo gates` and `ledger-check.sh` (RED count before and after) run per commit. While building,
tests run by name only, plus `cargo test --no-run` and the no_std build.

## 9. NOT moved, and why
- The kernel's `export.rs`, `vplay.rs` and `mixer.rs`: read only; the bench deletes them after this core lands.
- `nle_face.rs`, `nle.rs`, `face*.rs`: not touched. The host door signatures are unchanged, so the face needs no line.
- The CLI and face word parsers: text tables (STRIAEXPORT-WORDS owed).
- The kernel's cut/pad to the video's length: its own capture's rule (see §1b).
- The kernel's mid-stream letterbox for H.264: the host rule stands (§1b).
- `pcm16`: the host adapter's quantiser for `nle::render`'s f32; the core takes i16.
- demux_core beyond the one granted line. DEMUX-STREAM-TABLE (the MP4 index entry size) is owed.
