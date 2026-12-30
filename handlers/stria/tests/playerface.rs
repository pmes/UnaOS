// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PLAYERFACE stage 1 (LEDGER SR1453): THE GOLDEN. What the OLD Player does on every fixture this file can build, recorded
//! once at a named commit into tests/golden/playerface.txt (small text: md5s, counts, the open line, the meters, the tick
//! sequence), and compared on every later run. The cut-over stages (SR1454-SR1458) must reproduce it, or name and explain
//! each difference in their own evidence; a golden is NEVER regenerated from the new path.
//!
//! Record (only from the old Player): `PLAYERFACE_RECORD=1 cargo test -p stria --test playerface`. Compare: the same
//! without the variable.
//!
//! The harness is deterministic: a 50 Hz display (one `tick` per 20 ms of a `ManualTime`), and a capture device that
//! accepts up to half a second, plays exactly rate/50 frames per tick (no frames while paused), drops what it holds on
//! `flush`, and keeps what it played. "Heard" PCM is what the device played.
#[path = "../../../unaos/libs/test_fetch.rs"]
mod test_fetch;

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use gneiss_pal::dsp::audio::md5::md5;
use gneiss_pal::dsp::audio::AudioDecoder as _;
use gneiss_pal::dsp::avsync::ManualTime;
use gneiss_pal::dsp::demux::build::{self, Mp4Options};
use stria::media::{open_line, AudioOut, Player, Tick};
use timeline_core::render::{FrameSink, Planes};
mod common;
use common::*;

const DISPLAY_HZ: u32 = 50;
const PERIOD_NS: u64 = 1_000_000_000 / DISPLAY_HZ as u64;

fn hex(d: [u8; 16]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

// ---- the capture device ----

#[derive(Default)]
struct Dev {
    held: Vec<f32>,
    heard: Vec<f32>,
    consumed: u64,
    paused: bool,
    cap_frames: usize,
}
#[derive(Clone)]
struct Cap(Arc<Mutex<Dev>>);
impl AudioOut for Cap {
    fn push(&mut self, stereo: &[f32]) -> usize {
        let mut d = self.0.lock().unwrap();
        let room = (d.cap_frames * 2).saturating_sub(d.held.len());
        let n = stereo.len().min(room) / 2 * 2;
        d.held.extend_from_slice(&stereo[..n]);
        n
    }
    fn consumed(&self) -> u64 {
        self.0.lock().unwrap().consumed
    }
    fn flush(&mut self) {
        self.0.lock().unwrap().held.clear();
    }
    fn set_paused(&mut self, paused: bool) {
        self.0.lock().unwrap().paused = paused;
    }
}
impl Cap {
    fn new(rate: u32) -> Cap {
        Cap(Arc::new(Mutex::new(Dev { cap_frames: rate as usize / 2, ..Default::default() })))
    }
    /// One display period of playing: rate / 50 frames, or what is held.
    fn play(&self, rate: u32) {
        let mut d = self.0.lock().unwrap();
        if d.paused {
            return;
        }
        let n = (rate / DISPLAY_HZ) as usize * 2;
        let k = n.min(d.held.len());
        let played: Vec<f32> = d.held.drain(..k).collect();
        d.heard.extend(played);
        d.consumed += (k / 2) as u64;
    }
}

// ---- the sinks ----

struct Rgba<'a>(&'a mut Vec<String>);
impl FrameSink for Rgba<'_> {
    fn present(&mut self, pts_ns: i64, w: u32, h: u32, rgba: &[u8]) {
        self.0.push(format!("{pts_ns} {w}x{h} {}", hex(md5(rgba))));
    }
}
struct Plane<'a>(&'a mut Vec<String>);
impl FrameSink for Plane<'_> {
    fn present(&mut self, pts_ns: i64, w: u32, h: u32, rgba: &[u8]) {
        self.0.push(format!("{pts_ns} {w}x{h} rgba {}", hex(md5(rgba))));
    }
    fn takes_planes(&self) -> bool {
        true
    }
    fn present_planes(&mut self, out_t: i64, p: &Planes) -> bool {
        let (cw, ch) = (p.w.div_ceil(2) as usize, p.h.div_ceil(2) as usize);
        let mut b = Vec::new();
        for y in 0..p.h as usize {
            b.extend_from_slice(&p.y[y * p.y_stride..y * p.y_stride + p.w as usize]);
        }
        for pl in [p.u, p.v] {
            for y in 0..ch {
                b.extend_from_slice(&pl[y * p.uv_stride..y * p.uv_stride + cw]);
            }
        }
        self.0.push(format!("{out_t} {}x{} planes {}", p.w, p.h, hex(md5(&b))));
        true
    }
}

// ---- one scenario ----

/// What the old Player did: the open line, the frames (ordinal, pts, size, md5), the heard PCM (md5 per second of
/// stereo f32 LE, and its length), the meters, and the tick sequence (run-length).
fn scenario(out: &mut String, name: &str, file: &[u8], rate: Option<u32>, seek_ns: Option<i64>, planes: bool, door: Door) {
    let time = ManualTime::new();
    let cap = rate.map(Cap::new);
    let aout: Option<Box<dyn AudioOut>> = cap.clone().map(|c| Box::new(c) as Box<dyn AudioOut>);
    let mut p = door.open(name, file, Arc::new(time.clone()), aout);
    writeln!(out, "== {name}{}{}", seek_ns.map_or(String::new(), |s| format!(" seek {s}")), if planes { " planes" } else { "" }).unwrap();
    writeln!(out, "info {}", open_line(p.info())).unwrap();
    if let Some(s) = seek_ns {
        p.seek(s);
    }
    p.play();
    let limit = (p.info().duration_ns / PERIOD_NS) as usize * 3 + 400;
    let mut ticks: Vec<(Tick, u32)> = Vec::new();
    let mut frames: Vec<String> = Vec::new();
    let mut levels = 0usize;
    let mut level_lines = String::new();
    for _ in 0..limit {
        let mut shown = Vec::new();
        let t = if planes { p.tick(&mut Plane(&mut shown)) } else { p.tick(&mut Rgba(&mut shown)) };
        for s in shown {
            frames.push(format!("f {} {s}", p.ordinal().map_or("-".into(), |o| o.to_string())));
        }
        for (t0, peaks, rms) in p.take_levels() {
            for (i, (pk, r)) in peaks.iter().zip(&rms).enumerate() {
                writeln!(level_lines, "l {} {:?} {:?} {:?} {:?}", t0 + i as i64 * 50_000_000, pk[0], pk[1], r[0], r[1]).unwrap();
                levels += 1;
            }
        }
        match ticks.last_mut() {
            Some((k, n)) if *k == t => *n += 1,
            _ => ticks.push((t, 1)),
        }
        if t == Tick::Ended {
            break;
        }
        if let (Some(c), Some(r)) = (&cap, rate) {
            c.play(r);
        }
        time.advance(PERIOD_NS);
    }
    writeln!(out, "frames {}", frames.len()).unwrap();
    for f in &frames {
        writeln!(out, "{f}").unwrap();
    }
    if let (Some(c), Some(r)) = (&cap, rate) {
        let d = c.0.lock().unwrap();
        let sec = r as usize * 2;
        writeln!(out, "heard {} frames", d.heard.len() / 2).unwrap();
        for (k, chunk) in d.heard.chunks(sec).enumerate() {
            let b: Vec<u8> = chunk.iter().flat_map(|x| x.to_le_bytes()).collect();
            writeln!(out, "p {k} {}", hex(md5(&b))).unwrap();
        }
    }
    writeln!(out, "levels {levels}").unwrap();
    out.push_str(&level_lines);
    writeln!(out, "ticks {}", ticks.iter().map(|(t, n)| format!("{t:?}x{n}")).collect::<Vec<_>>().join(" ")).unwrap();
}

// ---- the fixtures ----

fn tone(n: usize) -> Vec<i16> {
    (0..n).map(|i| ((i as f64 * 0.05).sin() * 12000.0) as i16).collect()
}

fn wav_stereo(rate: u32, frames: usize) -> Vec<u8> {
    let mut w = stria::nle_export::wav_header(rate, 2, frames as u64).to_vec();
    for i in 0..frames {
        for c in 0..2 {
            let v = (((i * (3 + c)) as f64 * 0.01).sin() * 15000.0) as i16;
            w.extend_from_slice(&v.to_le_bytes());
        }
    }
    w
}

fn ext80(r: u32) -> [u8; 10] {
    let mut o = [0u8; 10];
    let e = 31 - r.leading_zeros();
    o[..2].copy_from_slice(&((16383 + e) as u16).to_be_bytes());
    o[2..].copy_from_slice(&((r as u64) << (63 - e)).to_be_bytes());
    o
}

fn aiff_mono(rate: u32, frames: usize) -> Vec<u8> {
    let data = frames * 2;
    let mut f = b"FORM".to_vec();
    f.extend_from_slice(&((4 + 26 + 16 + data) as u32).to_be_bytes());
    f.extend_from_slice(b"AIFFCOMM");
    f.extend_from_slice(&18u32.to_be_bytes());
    f.extend_from_slice(&1u16.to_be_bytes());
    f.extend_from_slice(&(frames as u32).to_be_bytes());
    f.extend_from_slice(&16u16.to_be_bytes());
    f.extend_from_slice(&ext80(rate));
    f.extend_from_slice(b"SSND");
    f.extend_from_slice(&((8 + data) as u32).to_be_bytes());
    f.extend_from_slice(&[0; 8]);
    for i in 0..frames {
        f.extend_from_slice(&(((i as f64 * 0.02).sin() * 9000.0) as i16).to_be_bytes());
    }
    f
}

fn audio_core_fixture(rel: &str) -> Vec<u8> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../unaos/libs/media/audio_core/tests/data").join(rel);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn stand_in_mp4() -> Vec<u8> {
    let mut t = build::test_pattern_track(1, 320, 240, 10, 10, 10);
    t.spec.fourcc = *b"mp4v";
    t.spec.config_box = None;
    t.spec.config = Vec::new();
    build::mp4(&[t], &Mp4Options::default())
}

/// The golden's fixtures: (name, file, the device rate when it has sound).
fn cases() -> Vec<(&'static str, Vec<u8>, Option<u32>)> {
    let av = Fixture::pattern(320, 240, 25, 50, 25).pcm16(48_000, 1, &tone(96_000));
    let video = pattern_mp4(320, 240, 25, 50, 10);
    vec![
        ("pattern+pcm mp4", av.mp4(), Some(48_000)),
        ("pattern+pcm mkv", av.mkv(), Some(48_000)),
        ("pattern mp4 (video only)", video, None),
        ("mp4v stand-in", stand_in_mp4(), None),
        ("wav stereo 44.1k", wav_stereo(44_100, 88_200), Some(44_100)),
        ("aiff mono 22.05k (bare)", aiff_mono(22_050, 33_075), Some(22_050)),
        ("ogg vorbis v01 (bare)", audio_core_fixture("vorbis/v01.ogg"), Some(44_100)),
        ("adts aac a01 (bare)", audio_core_fixture("aac/a01.aac"), Some(44_100)),
    ]
}

fn fixtures() -> Vec<(&'static str, Vec<u8>)> {
    cases().into_iter().map(|(n, f, _)| (n, f)).collect()
}

/// Every scenario, in order: the golden's whole text.
fn record() -> String {
    record_through(Door::Bytes)
}

/// PLAYERFACE-FILE-DOOR (LEDGER SR1533): which door the scenarios open by. `Bytes`: bytes in hand (`Player::open`, a
/// memory open), the door the golden was recorded through. `File`: the door a user's file takes (media_bus `open`): the
/// file written to disk, `file_at::open`, `Opened::from_source` (the source open: a paged table, the bare door over the
/// same source), `Player::open_opened`.
#[derive(Clone, Copy)]
enum Door {
    Bytes,
    File,
}

impl Door {
    fn open(self, name: &str, file: &[u8], time: Arc<ManualTime>, aout: Option<Box<dyn AudioOut>>) -> Player {
        match self {
            Door::Bytes => Player::open(file.to_vec(), time, aout, DISPLAY_HZ).expect("the old Player opens it"),
            Door::File => {
                let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("playerface-file-door");
                std::fs::create_dir_all(&dir).unwrap();
                let path = dir.join(name.replace(|c: char| !c.is_ascii_alphanumeric(), "_"));
                std::fs::write(&path, file).unwrap();
                let src = stria::file_at::open(&path).expect("the file opens");
                let o = stria::media_open::Opened::from_source(src).expect("the file door opens it");
                Player::open_opened(o, time, aout, DISPLAY_HZ).expect("the Player plays the file door's open")
            }
        }
    }
}

/// SR1533: every scenario through `door`, the golden's whole text.
fn record_through(door: Door) -> String {
    let mut out = String::new();
    writeln!(out, "# PLAYERFACE golden (LEDGER SR1453): the OLD Player, recorded at the commit named in the evidence (docs/dev/evidence/wave36-seat/playerface/). Never regenerated from the new path.").unwrap();
    writeln!(out, "# Not recorded here (vectors absent from the tree, or a road of its own): Opus in WebM (audio.rs builds it from audio_core's opus .bit KATs), the HEVC KAT and AV1 reels (vectors not in the tree), MSE live (stage 5 records its own golden).").unwrap();
    let cases = cases();
    for (name, file, rate) in &cases {
        scenario(&mut out, name, file, *rate, None, false, door);
        scenario(&mut out, name, file, *rate, Some(700_007_000), false, door);
    }
    for (name, file, rate) in cases.iter().filter(|c| c.0.starts_with("pattern")) {
        scenario(&mut out, name, file, *rate, None, true, door);
    }
    out
}

fn golden_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/playerface.txt")
}

#[test]
fn playerface_golden_old_player() {
    let got = record();
    let path = golden_path();
    if std::env::var("PLAYERFACE_RECORD").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &got).unwrap();
        println!("PLAYERFACE golden recorded: {} lines, {} bytes", got.lines().count(), got.len());
        test_fetch::skipped("it was told to write its record, not to judge by it");
        return;
    }
    let want = std::fs::read_to_string(&path).expect("tests/golden/playerface.txt (record it from the OLD Player: PLAYERFACE_RECORD=1)");
    if got != want {
        let first = got.lines().zip(want.lines()).position(|(a, b)| a != b);
        panic!("the Player differs from its golden at line {:?}:\n got: {:?}\nwant: {:?}", first.map(|i| i + 1), first.and_then(|i| got.lines().nth(i)), first.and_then(|i| want.lines().nth(i)));
    }
}

/// PLAYERFACE-FILE-DOOR (LEDGER SR1533): the same scenarios opened from a file on disk through the door a user's file
/// takes (`file_at::open` -> `Opened::from_source` -> `Player::open_opened`, media_bus's own), compared line for line
/// against the SAME golden file. Never records: the golden is the old Player's, written once (SR1453).
#[test]
fn playerface_golden_through_the_file_door() {
    let got = record_through(Door::File);
    let want = std::fs::read_to_string(golden_path()).expect("tests/golden/playerface.txt");
    if got != want {
        let first = got.lines().zip(want.lines()).position(|(a, b)| a != b);
        panic!("the file door differs from the golden at line {:?}:\n got: {:?}\nwant: {:?}", first.map(|i| i + 1), first.and_then(|i| got.lines().nth(i)), first.and_then(|i| want.lines().nth(i)));
    }
    assert_eq!(got.lines().count(), want.lines().count(), "as many lines");
}

// ---- SR1453, the SOURCE half: the Player's ONE open handed to the editor's Sources ----

/// Every golden fixture: the host Sources over the Player's open hold what the Player plays (a video stream when it has
/// a picture, an audio stream when it has sound), its whole length laid on a one-clip ns timeline, and the file's size.
#[test]
fn playerface_host_sources_over_the_one_open() {
    for (name, file) in fixtures() {
        let p = Player::open(file.clone(), Arc::new(ManualTime::new()), None, DISPLAY_HZ).expect("opens");
        let (tl, src) = p.host().unwrap_or_else(|e| panic!("{name}: the host Sources refused: {e}"));
        let id = timeline_core::SourceId(0);
        let i = p.info();
        assert_eq!(src.holds(id, timeline_core::Kind::Video), i.has_video, "{name}: video");
        assert_eq!(src.holds(id, timeline_core::Kind::Audio), i.sample_rate > 0, "{name}: audio");
        assert_eq!(tl.tb, timeline_core::Timebase::NANOS, "{name}: ns ticks");
        assert_eq!(src.byte_len(id), Some(file.len() as u64), "{name}: the file's size");
        let kinds: Vec<timeline_core::Kind> = tl.tracks.iter().map(|t| t.kind).collect();
        let d = timeline_core::SourceIndex::duration(src, id).unwrap_or(0);
        println!("PLAYERFACE host {name}: tracks {kinds:?}, clips {:?}, host {} ns, Player {} ns", tl.tracks.iter().map(|t| t.clips.len()).collect::<Vec<_>>(), d, i.duration_ns);
    }
}

/// A source that counts what is read from it.
struct Counted {
    b: Vec<u8>,
    bytes: std::sync::atomic::AtomicU64,
    /// TABLE-DEFAULT (SR1509): every read (offset, bytes), so a pin can tell a parse's reads from a paged table's.
    log: std::sync::Mutex<Vec<(u64, u64)>>,
}
impl gneiss_pal::dsp::demux::ReadAt for Counted {
    fn len(&self) -> u64 {
        self.b.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, gneiss_pal::dsp::demux::ReadFault> {
        let o = (offset as usize).min(self.b.len());
        let n = buf.len().min(self.b.len() - o);
        buf[..n].copy_from_slice(&self.b[o..o + n]);
        self.bytes.fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
        self.log.lock().unwrap().push((offset, n as u64));
        Ok(n)
    }
}

fn counted(file: &[u8]) -> Arc<Counted> {
    Arc::new(Counted { b: file.to_vec(), bytes: Default::default(), log: Default::default() })
}

/// NOCUES-PLAYER (LEDGER SR1535): a Matroska's top-level Clusters (start, end), found by walking the EBML elements: where a
/// cue-less open's walk and its runs read. Empty for any other container.
fn mkv_clusters(f: &[u8]) -> Vec<(u64, u64)> {
    fn vint(f: &[u8], at: usize, keep_marker: bool) -> Option<(u64, usize)> {
        let b = *f.get(at)?;
        let n = b.leading_zeros() as usize + 1;
        if n > 8 || at + n > f.len() {
            return None;
        }
        let mut v = if keep_marker { b as u64 } else { (b as u64) & (0xFF >> n) };
        for k in 1..n {
            v = (v << 8) | f[at + k] as u64;
        }
        Some((v, n))
    }
    let mut out = Vec::new();
    let mut at = 0usize;
    while let (Some((id, a)), Some((size, b))) = (vint(f, at, true), vint(f, at + vint(f, at, true).map_or(0, |x| x.1), false)) {
        let body = at + a + b;
        if id == 0x1853_8067 {
            at = body; // the Segment: its children are the walk's level
            continue;
        }
        let end = if size == (1u64 << (7 * b)) - 1 { f.len() } else { body + size as usize };
        if id == 0x1F43_B675 {
            out.push((at as u64, end.min(f.len()) as u64));
        }
        if end <= at || end > f.len() {
            break;
        }
        at = end;
    }
    out
}

/// TABLE-DEFAULT (SR1509): an MP4's sample-table list bodies (where a paged table reads its pages): (start, end, the
/// trak's ordinal, the list's type), found by walking the boxes. Empty for any other container.
fn list_bodies(f: &[u8]) -> Vec<(u64, u64, usize, [u8; 4])> {
    fn walk(f: &[u8], from: usize, to: usize, trak: &mut usize, cur: usize, out: &mut Vec<(u64, u64, usize, [u8; 4])>) {
        let mut at = from;
        while at + 8 <= to {
            let size = u32::from_be_bytes(f[at..at + 4].try_into().unwrap()) as usize;
            let kind: [u8; 4] = f[at + 4..at + 8].try_into().unwrap();
            let (head, size) = if size == 1 && at + 16 <= to { (16, u64::from_be_bytes(f[at + 8..at + 16].try_into().unwrap()) as usize) } else { (8, if size == 0 { to - at } else { size }) };
            if size < head || at + size > to {
                return;
            }
            match &kind {
                b"moov" | b"mdia" | b"minf" | b"stbl" | b"edts" => walk(f, at + head, at + size, trak, cur, out),
                b"trak" => {
                    *trak += 1;
                    let me = *trak;
                    walk(f, at + head, at + size, trak, me, out);
                }
                b"stsz" | b"stz2" | b"stco" | b"co64" | b"ctts" | b"sdtp" | b"stss" | b"stts" | b"stsc" => out.push(((at + head) as u64, (at + size) as u64, cur, kind)),
                _ => {}
            }
            at += size;
        }
    }
    let mut out = Vec::new();
    walk(f, 0, f.len(), &mut 0, 0, &mut out);
    out
}

/// ONE open, one parse: the bytes `Player::open_opened` reads after `Opened::from_source` are exactly what the old Player's
/// own open work reads (a bare file's length: MP3-FAST's walk or the count), so handing the open to the editor's Sources
/// reads nothing more. Go-red: a second parse there (gored.txt).
#[test]
fn playerface_one_open_one_parse_by_the_reads() {
    use stria::media_open::Opened;
    for (name, file) in fixtures() {
        // the old Player's open work alone, on one source
        let a = counted(&file);
        let mut o = Opened::from_source(a.clone()).expect("opens");
        let at_open = a.bytes.load(std::sync::atomic::Ordering::Relaxed);
        if let Opened::Bare { src, dec, .. } = &mut o {
            if dec.length(u64::MAX).ok().flatten().is_none() {
                let (mut d, _) = src.open_at_sample(0).unwrap();
                let mut b = vec![0f32; 4096 * 8];
                while d.next(&mut b).map(|k| k > 0).unwrap_or(false) {}
            }
        }
        // + the door's own fact read: an ADTS file's first 3 bytes (its header's rate, the HE-AAC check `adts_rate` makes,
        // as `BareSrc::open_at_sample` does): a head read, not a parse
        let adts = matches!(&o, Opened::Bare { info, .. } if info.format == gneiss_pal::dsp::audio::Format::Adts);
        let want = a.bytes.load(std::sync::atomic::Ordering::Relaxed) - at_open + if adts { 3 } else { 0 };
        // the Player with the host Sources built over the same open
        let b = counted(&file);
        let o = Opened::from_source(b.clone()).expect("opens");
        let before = b.log.lock().unwrap().len();
        let p = Player::open_opened(o, Arc::new(ManualTime::new()), None, DISPLAY_HZ).expect("plays");
        assert!(p.host().is_ok(), "{name}");
        // TABLE-DEFAULT (SR1509; the seat's ruling): told apart by WHAT was read: a read inside a sample-table list's body
        // is a paged table's page, any other read is the parse's (or the door's own) work
        let lists = list_bodies(&file);
        let video = p.video_track().map(|t| t.id as usize);
        let (mut parse, mut pages, mut per_list) = (0u64, 0u64, vec![0u64; lists.len()]);
        // NOCUES-PLAYER (SR1535): a cue-less Matroska opens by its head; what the Player reads after it is its Clusters (the
        // first stretch walked, the first run's Cluster): told apart by WHERE, as an MP4's pages are
        let clusters = mkv_clusters(&file);
        let (mut walked, mut walk_calls, mut per_cluster) = (0u64, 0u64, vec![0u64; clusters.len()]);
        for &(off, n) in &b.log.lock().unwrap()[before..] {
            if let Some(k) = clusters.iter().position(|&(a, z)| off >= a && off < z) {
                walked += n;
                walk_calls += 1;
                per_cluster[k] += n;
                continue;
            }
            match lists.iter().position(|&(a, z, ..)| off >= a && off + n <= z) {
                Some(k) => {
                    pages += n;
                    per_list[k] += n;
                }
                None => parse += n,
            }
        }
        println!("PLAYERFACE clusters {name}: {} Clusters {:?}, read {walk_calls} calls {walked} B, per Cluster {per_cluster:?}", clusters.len(), clusters);
        println!("PLAYERFACE reads {name}: open {at_open} B, then parse {parse} B (the old Player's own work: {want} B), table pages {pages} B");
        // (1) ONE open, one parse: the parse reads after the open are the old Player's own work
        assert_eq!(parse, want, "{name}: the Player's open parsed {parse} B after the open, its own work alone {want} B");
        // (2) the pages read at open are the video track's: its lists only, each body read at most three times (the
        // Player's picture list, the road's picture times, the first run's set index); a whole-table read (every track's
        // pages) is red
        for (k, &(a, z, trak, kind)) in lists.iter().enumerate() {
            let body = z - a;
            if Some(trak) != video {
                assert_eq!(per_list[k], 0, "{name}: trak {trak}'s {} pages read at open", String::from_utf8_lossy(&kind));
            }
            assert!(per_list[k] <= 3 * body, "{name}: trak {trak}'s {} read {} B at open, its body {body} B", String::from_utf8_lossy(&kind), per_list[k]);
        }
        if name == "pattern+pcm mp4" {
            assert_eq!(pages, 1_200, "{name}: the picture list's pages at open (pinned)");
        }
        if name == "pattern+pcm mkv" {
            // NOCUES-PLAYER (SR1535): a cue-less Matroska opens by its head; after it the Player reads only Clusters (the head's
            // first for the reel's origin, DEMUX-NOCUES-LOADMIN; the first stretch walked, media/walkgate.rs FIRST_WALK_NS),
            // through the core's fetch windows, small after a jump and growing (SR1681; 48 calls, 673,056 B before it): pinned exactly
            assert_eq!((walk_calls, walked), (57, 552_224), "{name}: the Clusters read at open (pinned)");
        }
    }
}

// ---- RENDER-PASSTHROUGH (LEDGER SR1465): THE PROFILE, the old Player against the renderer's road (#[ignore]: run by name,
// dev and release; the table goes in the evidence whichever way it ends) ----

struct NoteRgba(u64);
impl FrameSink for NoteRgba {
    fn present(&mut self, _: i64, _: u32, _: u32, rgba: &[u8]) {
        self.0 += rgba[0] as u64;
    }
}
struct NotePlanes(u64, u64);
impl FrameSink for NotePlanes {
    fn present(&mut self, _: i64, _: u32, _: u32, rgba: &[u8]) {
        self.0 += rgba[0] as u64;
    }
    fn takes_planes(&self) -> bool {
        true
    }
    fn present_planes(&mut self, _: i64, p: &Planes) -> bool {
        self.1 += p.y[0] as u64;
        true
    }
}

/// ms per frame of the old Player (a manual 25 fps clock, no audio) into `sink`.
fn old_player(file: &[u8], sink: &mut dyn FrameSink) -> (f64, f64, u32) {
    let (time, t0) = (ManualTime::new(), std::time::Instant::now()); // the open timed on both roads (each opens its decoder)
    let mut p = Player::open(file.to_vec(), Arc::new(time.clone()), None, 25).unwrap();
    p.play();
    let (mut n, mut t1) = (0u32, t0);
    for _ in 0..10_000 {
        match p.tick(sink) {
            Tick::Presented => {
                n += 1;
                if n == 1 {
                    t1 = std::time::Instant::now();
                }
            }
            Tick::Ended => break,
            _ => {}
        }
        time.advance(40_000_000);
    }
    // (open to the first frame shown, ms; then ms per frame after it: the steady play the budget is about)
    ((t1 - t0).as_secs_f64() * 1e3, t1.elapsed().as_secs_f64() * 1e3 / n.saturating_sub(1).max(1) as f64, n)
}

/// ms per frame of the renderer's road (the Player's one-clip timeline, source cadence, windowed) into `sink`.
fn road(file: &[u8], sink: &mut dyn FrameSink) -> (f64, f64, u32) {
    let t0 = std::time::Instant::now();
    let mut o = stria::media_open::Opened::from_bytes(file.to_vec()).expect("opens");
    let parts = stria::nle::Sources::from_opened("P", &mut o).expect("the host");
    let mut r = stria::nle::PlayerRoad::open(parts, 0).map_err(|(_, e)| e).expect("the road");
    let (mut n, mut t1) = (0u32, t0);
    loop {
        match r.video(None, sink).unwrap() {
            timeline_core::render::Video::Shown(_) => {
                n += 1;
                if n == 1 {
                    t1 = std::time::Instant::now();
                }
            }
            timeline_core::render::Video::End => break,
            _ => {}
        }
    }
    // (open to the first frame shown, ms; then ms per frame after it: the steady play the budget is about)
    ((t1 - t0).as_secs_f64() * 1e3, t1.elapsed().as_secs_f64() * 1e3 / n.saturating_sub(1).max(1) as f64, n)
}

fn h264_fixture(w: u16, h: u16, frames: u32) -> Vec<u8> {
    use stria::nle_export::{export, AudioOut, H264Encoder};
    let file = pattern_mp4(w, h, 25, frames, 25);
    let mut tl = timeline_core::Timeline::new(25);
    let mut src = stria::nle::Sources::new(&tl);
    src.add(timeline_core::SourceId(0), file).unwrap();
    let d = timeline_core::SourceIndex::duration(&src, timeline_core::SourceId(0)).unwrap();
    let s = tl.add_source("P", d);
    let t = tl.add_track(timeline_core::Kind::Video);
    tl.tracks[t].clips = vec![timeline_core::Clip::new(s, 0, d, 0)];
    let dir = fresh_dir("playerface", &format!("h264-{w}x{h}"));
    export(&tl, 0..d, &src, &dir, Box::new(H264Encoder::new(26, 25)), AudioOut::None).unwrap();
    ["video.mp4", "movie.mp4"].iter().find_map(|n| std::fs::read(dir.join(n)).ok()).expect("the exported mp4")
}

#[test]
#[ignore]
fn playerface_profile() {
    let profile = if cfg!(debug_assertions) { "dev" } else { "release" };
    let cases: Vec<(String, Vec<u8>)> = vec![
        ("test pattern 1280x720 (RGBA codec)".into(), pattern_mp4(1280, 720, 25, 50, 25)),
        ("test pattern 1920x1080 (RGBA codec)".into(), pattern_mp4(1920, 1080, 25, 50, 25)),
        ("H.264 1280x720 (I420)".into(), h264_fixture(1280, 720, 50)),
        ("H.264 1920x1080 (I420)".into(), h264_fixture(1920, 1080, 50)),
    ];
    for (name, file) in &cases {
        // best of three, the roads interleaved (one machine's noise falls on both); [open to first frame, per frame after]
        let best = |a: &mut [f64; 2], (o, f, _): (f64, f64, u32)| *a = [a[0].min(o), a[1].min(f)];
        let (mut or, mut op, mut rr, mut rp) = ([f64::MAX; 2], [f64::MAX; 2], [f64::MAX; 2], [f64::MAX; 2]);
        let (n1, n2) = (old_player(file, &mut NoteRgba(0)).2, road(file, &mut NoteRgba(0)).2);
        for _ in 0..3 {
            best(&mut or, old_player(file, &mut NoteRgba(0)));
            best(&mut op, old_player(file, &mut NotePlanes(0, 0)));
            best(&mut rp, road(file, &mut NotePlanes(0, 0)));
            best(&mut rr, road(file, &mut NoteRgba(0)));
        }
        let p = Player::open(file.clone(), Arc::new(ManualTime::new()), None, 25).unwrap();
        let (w, h) = (p.info().width as usize, p.info().height as usize);
        let t0 = std::time::Instant::now();
        for _ in 0..50 {
            let v = vec![0u8; w * h * 4];
            std::hint::black_box(&v);
        }
        let fill = t0.elapsed().as_secs_f64() * 1e3 / 50.0;
        println!("PROFILE {profile} {name}: frames old {n1} road {n2}; ms/frame after the first: old RGBA {:.3}, old planes {:.3}, road RGBA {:.3}, road planes {:.3}; fill alone {fill:.3}; road RGBA / old RGBA {:.2}x, road planes / old planes {:.2}x; open to first frame ms: old {:.2}/{:.2}, road {:.2}/{:.2}", or[1], op[1], rr[1], rp[1], rr[1] / or[1], rp[1] / op[1], or[0], op[0], rr[0], rp[0]);
    }
}

/// SR1465's dev term, located under callgrind: one old Player and one road over the 720p test pattern (their inclusive
/// costs side by side; `valgrind --tool=callgrind <the test binary> --ignored --exact playerface_profile_one_each`).
#[test]
#[ignore]
fn playerface_profile_one_each() {
    let file = pattern_mp4(1280, 720, 25, 50, 25);
    let (old, _, _) = old_player(&file, &mut NoteRgba(0));
    let (new, _, _) = road(&file, &mut NoteRgba(0));
    assert!(old > 0.0 && new > 0.0);
}

// ---- PLAYERFACE stage 1 (LEDGER SR1454): the Player's pictures from the editor's renderer ----

/// A sink that keeps each shown picture's test-pattern counter (what a person reads off it) and its pts.
struct Counters(Vec<(i64, Option<u32>)>);
impl FrameSink for Counters {
    fn present(&mut self, pts: i64, w: u32, h: u32, rgba: &[u8]) {
        self.0.push((pts, gneiss_pal::dsp::video::TestPattern::read_counter(rgba, w, h)));
    }
}

/// Every picture a Player shows, played to its end on a 50 Hz display.
fn play_all(file: Vec<u8>) -> (Player, Vec<(i64, Option<u32>)>) {
    let time = ManualTime::new();
    let mut p = Player::open(file, Arc::new(time.clone()), None, DISPLAY_HZ).expect("opens");
    p.play();
    let mut c = Counters(Vec::new());
    for k in 0..2000 {
        if p.tick(&mut c) == Tick::Ended {
            break;
        }
        assert!(k > 0 || c.0.len() == 1, "SR1455: the programme's first picture on the first refresh (no lead-in)");
        time.advance(PERIOD_NS);
    }
    (p, c.0)
}

/// `editmap_file` (tests/nle.rs): two edits (25 ms..., then 5...) at `rate` (Q16; negative: reversed).
fn edit_list_file(rate: i32) -> Vec<u8> {
    let x = build::Mp4Extras { edit_lists: vec![(1, vec![(400, 25_000, rate), (400, 5_000, rate)]), (2, vec![(400, 48_000, rate), (400, 9_600, rate)])], ..Default::default() };
    stria::nle::synth_source_with(0, 50, 25, &x)
}

/// PLAYERFACE (SR1454, D5 + the coordinator's ruling): the Player plays a file's WHOLE edit list (the old Player followed
/// its first media edit only). At 1x the list plays on SOURCE cadence; where source cadence refuses it (a 2x or reversed
/// edit) the Player falls back to GRID cadence at the stream's own frame rate rather than refusing a playable file. What a
/// person sees (the test pattern's counter on each picture): 1x, frames 25-34 then 5-14; 2x, every other frame (25, 27 ...
/// 43, then 5 ... 23) at the file's 25 fps; reversed, each segment backwards (34 ... 25, then 14 ... 5). Each picture's
/// pts is its programme time on the Player's clock (0, 40 ms ... 760 ms: the list plays as one 0.8 s programme, the
/// demuxer's edit shift putting its start at 0). MediaInfo keeps the source's duration (2 s), not the list's (0.8 s).
#[test]
fn playerface_edit_list_plays_whole_and_falls_back_to_the_grid() {
    use timeline_core::render::Cadence;
    let seg = |a: u32, step: i32| -> Vec<u32> { (0..10).map(|k| (a as i32 + step * k) as u32).collect() };
    for (rate, cadence, want) in [
        (0x1_0000, Cadence::Source, [seg(25, 1), seg(5, 1)].concat()),
        (0x2_0000, Cadence::Grid, [seg(25, 2), seg(5, 2)].concat()),
        (-0x1_0000, Cadence::Grid, [seg(34, -1), seg(14, -1)].concat()),
    ] {
        let (p, shown) = play_all(edit_list_file(rate));
        assert_eq!(p.cadence(), Some(cadence), "rate {rate:#x}");
        assert_eq!(shown.iter().map(|x| x.1.expect("a counter")).collect::<Vec<_>>(), want, "rate {rate:#x}");
        let pts: Vec<i64> = shown.iter().map(|x| x.0).collect();
        assert_eq!(pts, (0..20).map(|k| k * 40_000_000).collect::<Vec<_>>(), "rate {rate:#x}: each picture at its programme time");
        assert_eq!(p.info().duration_ns, 2_000_000_000, "rate {rate:#x}: the source's duration");
    }
}

/// PLAYERFACE (SR1454, the coordinator's ruling): the road's one-clip timeline holds the source in WHOLE ticks (ns,
/// rounded up: 2 s of pictures is 2.000001 s of programme); the Player reports the SOURCE's duration, unchanged, and
/// plays every picture once to Ended.
#[test]
fn playerface_reports_the_source_duration_not_the_whole_ticks() {
    let (p, shown) = play_all(pattern_mp4(320, 240, 25, 50, 25));
    assert_eq!(p.host().expect("the host").0.end_playing(), 2_000_001_000, "the programme: whole ticks");
    assert_eq!(p.info().duration_ns, 2_000_000_000, "MediaInfo: the source's");
    assert_eq!(shown.len(), 50);
}

/// PLAYERFACE (SR1454, D6): EARLY is the ONE time bend: a picture at pts P is shown on the first refresh whose clock is at
/// or after P - EARLY (half a display period: 10 ms at 50 Hz), never a nanosecond before.
#[test]
fn playerface_early_is_the_only_time_bend() {
    let time = ManualTime::new();
    let mut p = Player::open(pattern_mp4(320, 240, 25, 50, 25), Arc::new(time.clone()), None, DISPLAY_HZ).unwrap();
    p.play();
    let mut c = Counters(Vec::new());
    assert_eq!(p.tick(&mut c), Tick::Presented, "frame 0 at 0");
    let early = 500_000_000 / DISPLAY_HZ as u64;
    for k in 1..5u64 {
        time.set(k * 40_000_000 - early - 1);
        assert_ne!(p.tick(&mut c), Tick::Presented, "frame {k}: one ns before P - EARLY");
        time.set(k * 40_000_000 - early);
        assert_eq!(p.tick(&mut c), Tick::Presented, "frame {k}: at P - EARLY");
        assert_eq!(c.0.last().unwrap().1, Some(k as u32));
    }
}

// ---- PLAYERFACE stage 2 (LEDGER SR1455): the Player's sound from the editor's renderer ----

/// A 48 kHz stereo IEEE-float WAV (WAVE_FORMAT_IEEE_FLOAT, 32-bit) of `frames` frames, left `l(i)` and right `r(i)`.
fn wav_float(frames: usize, l: impl Fn(usize) -> f32, r: impl Fn(usize) -> f32) -> Vec<u8> {
    let data: Vec<u8> = (0..frames).flat_map(|i| [l(i).to_le_bytes(), r(i).to_le_bytes()]).flatten().collect();
    let mut w = Vec::new();
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&48_000u32.to_le_bytes());
    w.extend_from_slice(&(48_000u32 * 8).to_le_bytes());
    w.extend_from_slice(&8u16.to_le_bytes());
    w.extend_from_slice(&32u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(data.len() as u32).to_le_bytes());
    w.extend_from_slice(&data);
    w
}

/// PLAYERFACE (SR1455, RENDER-PCM-FLOAT (b)): a source sample past full scale reaches the device UNCLAMPED: the road's
/// float mix never clamps, and the Player's device stage (gain, mute, stretch, `AudioOut::push`) has no clamp of its own;
/// the device (cpal's F32 output) is where a sample past 1.0 is clipped, by the OS. Every sample heard is the file's.
#[test]
fn playerface_a_sample_past_full_scale_reaches_the_device_unclamped() {
    let frames = 24_000;
    let (l, r) = (|i: usize| if (i / 24) % 2 == 0 { 1.5f32 } else { -1.5 }, |i: usize| 0.25 * (i % 100) as f32 / 10.0 - 1.25);
    let file = wav_float(frames, l, r);
    let time = ManualTime::new();
    let cap = Cap::new(48_000);
    let mut p = Player::open(file, Arc::new(time.clone()), Some(Box::new(cap.clone())), DISPLAY_HZ).expect("a float WAV opens");
    p.play();
    for _ in 0..200 {
        if p.tick(&mut Counters(Vec::new())) == Tick::Ended {
            break;
        }
        cap.play(48_000);
        time.advance(PERIOD_NS);
    }
    let heard = cap.0.lock().unwrap().heard.clone();
    assert_eq!(heard.len() / 2, frames, "every frame heard");
    assert!(heard.iter().any(|x| x.abs() > 1.0), "past full scale reaches the device");
    let want: Vec<f32> = (0..frames).flat_map(|i| [l(i), r(i)]).collect();
    assert!(heard == want, "every sample the file's own, none clamped");
}

// ---- PLAYERFACE stage 5 (LEDGER SR1457, the cut): ONE engine ----

/// PLAYERFACE (SR1457): with the old decode road gone, a file the player's engine refuses is refused AT OPEN by the engine's
/// own words, never half-played: a 9-channel WAV (no downmix maps 9 channels; SR1463 maps 1 to 8).
#[test]
fn playerface_a_file_the_engine_refuses_is_refused_at_open_by_name() {
    let mut w = stria::nle_export::wav_header(48_000, 9, 4800).to_vec();
    w.extend(std::iter::repeat_n(0u8, 4800 * 9 * 2));
    let e = Player::open(w, Arc::new(ManualTime::new()), None, DISPLAY_HZ).err().expect("refused");
    let words = e.to_string();
    assert!(words.starts_with("no playable track: the player's engine refuses it: "), "{words}");
    assert!(words.contains("9 channels"), "the engine's own reason: {words}");
}

// ---- PLAYERFACE stage 6 (LEDGER SR1458, the cut): R104's check, as a test (C7) ----

/// PLAYERFACE (SR1458, C7): the R104 check. The Player plays through ONE engine, the editor's renderer
/// (`timeline_core::render` through `nle::PlayerRoad`). Read in the Player's own source (media.rs, the `AudioSwap` block
/// set aside: it is the ONE audio decoder-or-stand-in that the ENGINE's runs open, `nle::Aud::open_own_said`, and its
/// `decode` is theirs):
/// - no packet read, no decode, no schedule and no mix of its own: no `try_next_packet` / `next_packet`, no `.decode(`, no
///   `.decide(`, no `to_stereo(` call (its definition stays: the editor's device path uses it), no `schedule::`, no
///   frame queue;
/// - every picture and every sample comes from the road: `road.video(` and `road.sound(`, once each;
/// - the two named exceptions, counted: the open's one length count of a bare file that states none (`.next(&mut`, SR1439
///   / SR1453: a count, played by nobody), and the open asking each stream's decoder for the names `MediaInfo` states
///   (`decode_swap::open`, `AudioSwap::open`, once each, dropped at the open).
/// R104's other half holds by construction: this host face STAYS; the engine is the core inserted beside it.
#[test]
fn playerface_r104_one_engine_no_player_decode_schedule_or_mix_path() {
    let src: &str = &[include_str!("../src/media/mod.rs"), include_str!("../src/media/info.rs"), include_str!("../src/media/road.rs")].concat(); // STRIA-FILE-CAP (SR1530): media.rs as its module directory
    let a = src.find("// ---- NLESTANDINAUDIO (LEDGER SR703)").expect("the AudioSwap block");
    let b = a + 1 + src[a + 1..].find("\n// ---- ").expect("the block after it");
    let player = format!("{}{}", &src[..a], &src[b..]);
    let code: String = player
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .map(|l| l.split(" // ").next().unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n");
    let count = |w: &str| code.matches(w).count();
    for banned in ["try_next_packet", "next_packet(", ".decode(", ".decide(", "schedule::", "VecDeque<Frame>", "insert_frame", "fn route("] {
        assert_eq!(count(banned), 0, "R104: the Player keeps a path of its own: `{banned}`");
    }
    assert_eq!(count("to_stereo("), 1, "to_stereo: its definition only (the editor's device path), no call");
    assert_eq!(count("road.video("), 1, "every picture from the road");
    assert_eq!(count("road.sound("), 1, "every sample from the road");
    assert_eq!(count(".next(&mut"), 1, "one decode-shaped call: the open's length count of a bare file");
    assert_eq!((count("decode_swap::open"), count("AudioSwap::open(")), (1, 1), "the open asks each stream's decoder for its names, once");
}
