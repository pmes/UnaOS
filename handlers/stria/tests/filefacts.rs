// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FILEFACTS (LEDGER SR1416): the editor's host Source opens a bare audio file (MP3, FLAC, Ogg, ADTS, AIFF) through the
//! Player's own decoder (audio_core), the door `audio_core::bare_format` names. Fixtures: FLAC, AIFF and MP3 are built
//! here (no encoder for them in the tree: FLAC verbatim frames, MP3 count1 frames); ADTS and Ogg Vorbis are the repo's own
//! (audio_core tests/data). Nothing is fetched.

use gneiss_pal::dsp::audio::{self as ac, AudioDecoder};
use stria::nle::{render, RenderSink, Sources};
use timeline_core::{Clip, Kind, SourceId, SourceIndex, Timebase, Timeline};

// ---- the oracle: the Player's decode, and the render's one quantisation ----

/// The Player's decode of `b` (media.rs `open_audio_file`: `Decoder::open_bytes`), whole: (rate, channels, interleaved).
fn player(b: &[u8]) -> (u32, usize, Vec<f32>) {
    let mut d = ac::Decoder::open_bytes(b.to_vec()).expect("the Player opens it");
    let i = d.info();
    let ch = i.channels as usize;
    let mut buf = vec![0f32; 4096 * ch];
    let mut out = Vec::new();
    loop {
        let n = d.next(&mut buf).expect("decodes");
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n * ch]);
    }
    (i.rate, ch, out)
}

/// One layer at unity through the mix: `to_i16` (round half away, clamped), then back over 32768.
fn qd(x: f32) -> f32 {
    ((x as f64 * 32768.0).round().clamp(-32768.0, 32767.0) / 32768.0) as f32
}

#[derive(Default)]
struct Pcm {
    rate: u32,
    ch: u16,
    pcm: Vec<f32>,
}
impl RenderSink for Pcm {
    fn frame(&mut self, _: i64, _: u32, _: u32, _: &[u8]) {}
    fn pcm(&mut self, _out_t: i64, rate: u32, ch: u16, s: &[f32]) {
        (self.rate, self.ch) = (rate, ch);
        self.pcm.extend_from_slice(s);
    }
}

/// `b` as one audio clip on a timeline whose tick is ONE SAMPLE (every sample addressable), rendered over `range`.
fn render_samples(b: &[u8], range: Option<std::ops::Range<i64>>) -> (i64, Pcm) {
    let rate = ac::Decoder::open_bytes(b.to_vec()).unwrap().info().rate;
    let mut tl = Timeline::new(25);
    tl.tb = Timebase { num: 1, den: rate as u64 };
    let mut src = Sources::new(&tl);
    src.add(SourceId(0), b.to_vec()).expect("a bare audio file is a reel");
    let d = src.duration(SourceId(0)).expect("a length");
    let s = tl.add_source("B", d);
    let t = tl.add_track(Kind::Audio);
    tl.tracks[t].clips = vec![Clip::new(s, 0, d, 0)];
    let mut sink = Pcm::default();
    render(&tl, range.unwrap_or(0..d), &src, &mut sink).expect("renders");
    (d, sink)
}

// ---- builders ----

struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}
impl Bits {
    fn new() -> Bits {
        Bits { out: Vec::new(), acc: 0, n: 0 }
    }
    fn put(&mut self, v: u64, bits: u32) {
        for k in (0..bits).rev() {
            self.acc = (self.acc << 1) | ((v >> k) & 1);
            self.n += 1;
            if self.n == 8 {
                self.out.push(self.acc as u8);
                (self.acc, self.n) = (0, 0);
            }
        }
    }
    fn bytes(mut self) -> Vec<u8> {
        if self.n > 0 {
            let pad = 8 - self.n;
            self.put(0, pad);
        }
        self.out
    }
}

fn lcg(s: &mut u32) -> u32 {
    *s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    *s >> 8
}

/// A test signal: `frames` x `ch` 16-bit samples, a slow sweep plus noise (every value differs).
fn signal(frames: usize, ch: usize, seed: u32) -> Vec<i16> {
    let mut s = seed;
    (0..frames * ch).map(|i| (((i / ch) as f64 * 0.013 * (1 + i % ch) as f64).sin() * 20_000.0) as i16 ^ (lcg(&mut s) as i16 & 0xFF)).collect()
}

fn crc8(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |mut c, &x| {
        c ^= x;
        for _ in 0..8 {
            c = if c & 0x80 != 0 { (c << 1) ^ 0x07 } else { c << 1 };
        }
        c
    })
}
fn crc16(b: &[u8]) -> u16 {
    b.iter().fold(0u16, |mut c, &x| {
        c ^= (x as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x8005 } else { c << 1 };
        }
        c
    })
}
fn utf8_num(n: u64) -> Vec<u8> {
    if n < 0x80 {
        return vec![n as u8];
    }
    let mut tail = Vec::new();
    let mut v = n;
    let mut room = 6u32; // bits the lead byte holds, shrinking as continuation bytes are added
    while v >= (1 << (room - 1)).min(1 << 6) || tail.is_empty() {
        tail.push(0x80 | (v & 0x3F) as u8);
        v >>= 6;
        room -= 1;
        if v < (1 << (room - 1)) {
            break;
        }
    }
    let k = tail.len() + 1;
    let lead = (0xFF00u16 >> k) as u8 | v as u8;
    let mut out = vec![lead];
    out.extend(tail.iter().rev());
    out
}

/// A FLAC file of 16-bit `pcm` (interleaved, `ch` channels) at `rate`, VERBATIM subframes, `block` frames a frame.
fn flac16(rate: u32, ch: usize, pcm: &[i16], block: usize) -> Vec<u8> {
    let frames = pcm.len() / ch;
    let mut f = b"fLaC".to_vec();
    f.push(0x80); // last metadata block, STREAMINFO
    f.extend_from_slice(&[0, 0, 34]);
    f.extend_from_slice(&(block as u16).to_be_bytes());
    f.extend_from_slice(&(block as u16).to_be_bytes());
    f.extend_from_slice(&[0; 6]);
    let packed: u64 = ((rate as u64) << 44) | (((ch - 1) as u64) << 41) | (15u64 << 36) | frames as u64;
    f.extend_from_slice(&packed.to_be_bytes());
    f.extend_from_slice(&[0; 16]);
    for (k, chunk) in pcm.chunks(block * ch).enumerate() {
        let n = chunk.len() / ch;
        let mut h = vec![0xFF, 0xF8, 0x70, (((ch - 1) as u8) << 4) | (4 << 1)];
        h.extend(utf8_num(k as u64));
        h.extend_from_slice(&((n - 1) as u16).to_be_bytes());
        h.push(crc8(&h));
        for c in 0..ch {
            h.push(0x02); // VERBATIM, no wasted bits
            for j in 0..n {
                h.extend_from_slice(&chunk[j * ch + c].to_be_bytes());
            }
        }
        let crc = crc16(&h);
        h.extend_from_slice(&crc.to_be_bytes());
        f.extend(h);
    }
    f
}

/// IEEE 754 80-bit extended of an integer rate (0: zeros).
fn ext80(r: u32) -> [u8; 10] {
    let mut o = [0u8; 10];
    if r == 0 {
        return o;
    }
    let e = 31 - r.leading_zeros();
    o[..2].copy_from_slice(&((16383 + e) as u16).to_be_bytes());
    o[2..].copy_from_slice(&((r as u64) << (63 - e)).to_be_bytes());
    o
}

/// An AIFF of 16-bit `pcm` at `rate` x `ch`, its COMM stating `stated` frames.
fn aiff16(rate: u32, ch: u16, stated: u32, pcm: &[i16]) -> Vec<u8> {
    let data = pcm.len() * 2;
    let mut f = b"FORM".to_vec();
    f.extend_from_slice(&((4 + 26 + 16 + data) as u32).to_be_bytes());
    f.extend_from_slice(b"AIFFCOMM");
    f.extend_from_slice(&18u32.to_be_bytes());
    f.extend_from_slice(&ch.to_be_bytes());
    f.extend_from_slice(&stated.to_be_bytes());
    f.extend_from_slice(&16u16.to_be_bytes());
    f.extend_from_slice(&ext80(rate));
    f.extend_from_slice(b"SSND");
    f.extend_from_slice(&((8 + data) as u32).to_be_bytes());
    f.extend_from_slice(&[0; 8]);
    for s in pcm {
        f.extend_from_slice(&s.to_be_bytes());
    }
    f
}

const MP3_LEN: usize = 417; // MPEG-1 Layer III, 128 kbit/s, 44.1 kHz, no padding

/// An MPEG-1 Layer III stream of `frames` frames at 44.1 kHz, `ch` 1 or 2: long blocks, no scale factors, each granule
/// and channel a run of count1 quadruples (table B) with signs, so the PCM is a real, frame-varying signal. `lame`:
/// an Info frame first stating the frame count and a LAME tag's encoder delay and padding.
fn mp3(ch: usize, frames: usize, seed: u32, lame: Option<(u16, u16)>) -> Vec<u8> {
    let mode = if ch == 1 { 0xC0 } else { 0x00 };
    let side = if ch == 1 { 17 } else { 32 };
    let head = [0xFF, 0xFB, 0x90, mode];
    let mut out = Vec::with_capacity((frames + 1) * MP3_LEN);
    if let Some((delay, pad)) = lame {
        let mut f = head.to_vec();
        f.resize(4 + side, 0);
        f.extend_from_slice(b"Info");
        f.extend_from_slice(&1u32.to_be_bytes());
        f.extend_from_slice(&(frames as u32).to_be_bytes());
        let q = f.len();
        f.extend_from_slice(b"LAME3.100");
        f.resize(q + 21, 0);
        f.push((delay >> 4) as u8);
        f.push((((delay & 15) << 4) | (pad >> 8)) as u8);
        f.push(pad as u8);
        f.resize(MP3_LEN, 0);
        out.extend(f);
    }
    let mut s = seed;
    for _ in 0..frames {
        // the main data of each granule x channel, and its bit length
        let mut parts = Vec::new();
        for _ in 0..2 * ch {
            let mut b = Bits::new();
            let mut len = 0u64;
            for _ in 0..24 {
                let r = lcg(&mut s);
                if r % 3 == 0 {
                    b.put(15, 4);
                    len += 4;
                } else {
                    let pos = (r >> 4) % 4; // which of v w x y is 1
                    b.put(15 - (8 >> pos) as u64, 4);
                    b.put(((r >> 7) & 1) as u64, 1);
                    len += 5;
                }
            }
            parts.push((b.bytes(), len));
        }
        let mut si = Bits::new();
        si.put(0, 9); // main_data_begin: no reservoir
        si.put(0, if ch == 1 { 5 } else { 3 });
        si.put(0, 4 * ch as u32); // scfsi
        for (_, len) in &parts {
            si.put(*len, 12); // part2_3_length
            si.put(0, 9); // big_values
            si.put(180 + (lcg(&mut s) % 12) as u64, 8); // global_gain
            si.put(0, 4); // scalefac_compress: no scale factors
            si.put(0, 1); // window_switching_flag
            si.put(0, 15); // table_select x 3
            si.put(0, 4);
            si.put(0, 3);
            si.put(0, 1); // preflag
            si.put(0, 1); // scalefac_scale
            si.put(1, 1); // count1table_select: table B
        }
        let mut f = head.to_vec();
        f.extend(si.bytes());
        assert_eq!(f.len(), 4 + side);
        let mut md = Bits::new();
        for (bytes, len) in &parts {
            for k in 0..*len {
                md.put(((bytes[(k / 8) as usize] >> (7 - k % 8)) & 1) as u64, 1);
            }
        }
        f.extend(md.bytes());
        f.resize(MP3_LEN, 0);
        out.extend(f);
    }
    out
}

fn fixture(rel: &str) -> Vec<u8> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../unaos/libs/media/audio_core/tests/data").join(rel);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The five formats, one file each: (name, bytes).
fn five() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("flac", flac16(44_100, 2, &signal(30_000, 2, 1), 4096)),
        ("aiff", aiff16(22_050, 1, 20_000, &signal(20_000, 1, 2))),
        ("mp3", mp3(2, 40, 3, Some((576, 1000)))),
        ("ogg", fixture("vorbis/v01.ogg")),
        ("adts", fixture("aac/a01.aac")),
    ]
}

// ---- C1: the one predicate ----

#[test]
fn filefacts_one_predicate_five_formats_no_mp3_guess() {
    let want = [("flac", ac::Format::Flac), ("aiff", ac::Format::Aiff), ("mp3", ac::Format::Mp3), ("ogg", ac::Format::Ogg), ("adts", ac::Format::Adts)];
    for ((name, b), (n2, f)) in five().iter().zip(want) {
        assert_eq!(*name, n2);
        assert_eq!(ac::bare_format(b), Some(f), "{name}");
    }
    // a text EDL, unknown bytes, a WAV (its own door) and an MP4 (a demuxer's) are not bare audio
    assert_eq!(ac::bare_format(b"TITLE: x\n001  AX V C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n"), None);
    assert_eq!(ac::bare_format(&[0x12, 0x34, 0x56, 0x78, 0x9A]), None);
    assert_eq!(ac::bare_format(&stria::nle_export::wav_header(48_000, 2, 0)), None);
    assert_eq!(ac::bare_format(&stria::nle::synth_source(0, 5, 25)), None);
    // the import: unknown bytes still go to the EDL reader; a bare file is its own one-track audio timeline
    assert!(Sources::from_media("AX", b"TITLE: x\n", 25).unwrap().is_none());
    for (name, b) in five() {
        let (tl, src) = Sources::from_media("AX", &b, 25).unwrap().unwrap_or_else(|| panic!("{name}: media"));
        assert_eq!(tl.tracks.len(), 1, "{name}");
        assert_eq!(tl.tracks[0].kind, Kind::Audio, "{name}");
        assert_eq!(tl.tracks[0].clips.len(), 1, "{name}");
        assert_eq!(tl.tracks[0].clips[0].src_out, src.duration(SourceId(0)).unwrap(), "{name}: the whole file");
    }
}

// ---- C3: first sample and length agree with the Player ----

#[test]
fn filefacts_length_first_and_last_samples_are_the_players() {
    for (name, b) in five() {
        let (rate, ch, dec) = player(&b);
        let (d, s) = render_samples(&b, None);
        assert_eq!(d as usize, dec.len() / ch, "{name}: the length is the Player's decode, in samples");
        assert_eq!((s.rate, s.ch as usize), (rate, ch), "{name}");
        assert_eq!(s.pcm.len(), dec.len(), "{name}");
        let k = 64 * ch;
        let q: Vec<f32> = dec.iter().map(|&x| qd(x)).collect();
        assert_eq!(&s.pcm[..k], &q[..k], "{name}: the first 64 samples");
        assert_eq!(&s.pcm[s.pcm.len() - k..], &q[q.len() - k..], "{name}: the last 64 samples");
        assert_eq!(s.pcm, q, "{name}: every sample");
        println!("FILEFACTS {name}: {} Hz x{ch}, {} samples, first and last 64 the Player's", rate, d);
    }
}

// ---- C2: a render from any point is the same samples as the render from 0 ----

#[test]
fn filefacts_render_from_any_point_equals_the_whole_render() {
    for (name, b) in five() {
        let (d, whole) = render_samples(&b, None);
        let ch = whole.ch as usize;
        for t in [1, 7, 1151, 1152 * 3 + 7, 4097, d / 2, d - 100] {
            let (_, part) = render_samples(&b, Some(t..d));
            assert_eq!(part.pcm.len(), (d - t) as usize * ch, "{name} from {t}");
            assert!(part.pcm == whole.pcm[t as usize * ch..], "{name}: the render from sample {t} differs from the whole render's");
        }
        println!("FILEFACTS {name}: renders from 7 points equal the whole render");
    }
}

/// C2's measure: where each format's own seek lands (the decoder's table, and whether the point is exact). The door
/// seeks only for PCM, FLAC, Vorbis and AAC-LC and only on an exact point; MP3 decodes from the top.
#[test]
fn filefacts_seek_points_measured() {
    for (name, b) in five() {
        let mut d = ac::Decoder::open_bytes(b.clone()).unwrap();
        let p = d.seek(300).unwrap();
        println!("FILEFACTS seek {name}: {:?}", p.map(|p| (p.table, p.exact, p.sample, p.landed)));
        if name == "mp3" {
            // MP3-FAST (SR1440): was ("cbr", false, 12719, 13230), an estimate; now the walk's table, exact
            assert_eq!(p.map(|p| (p.table, p.exact, p.landed)), Some(("frames", true, 13230)));
        }
    }
}

/// C7: what a person gets for a bare MP3, before this door and after. Before: the import read it as an EDL
/// (`tools/nle`: `<path>: <String::from_utf8's error>`), and as an EDL's reel `Sources::add` refused it.
#[test]
fn filefacts_before_and_after_sentence() {
    let b = mp3(2, 10, 12, None);
    println!("FILEFACTS the EDL reader's sentence for these bytes: {}", String::from_utf8(b.clone()).unwrap_err());
    assert!(Sources::from_media("AX", &b, 25).unwrap().is_some(), "after: a bare MP3 is media");
    let tl = Timeline::new(25);
    let mut src = Sources::new(&tl);
    match src.add(SourceId(0), b) {
        Ok(()) => println!("FILEFACTS after: Sources::add opens it: {}", src.summary(SourceId(0)).unwrap_or_default()),
        Err(e) => panic!("before: Sources::add refuses a bare MP3: {e}"),
    }
}

// ---- C5: channels and rate under the existing rules ----

/// A mono MP3 on a timeline that also holds a stereo reel: the project is stereo, the map puts the mono layer on both sides
/// at unity (STRIA-CHANNEL-MAP).
#[test]
fn filefacts_mono_mp3_maps_to_both_sides() {
    let m = mp3(1, 20, 9, None);
    let (rate, ch, dec) = player(&m);
    assert_eq!((rate, ch), (44_100, 1));
    let st = flac16(44_100, 2, &signal(2_000, 2, 4), 1024);
    let mut tl = Timeline::new(25);
    tl.tb = Timebase { num: 1, den: rate as u64 };
    let mut src = Sources::new(&tl);
    src.add(SourceId(0), m).unwrap();
    src.add(SourceId(1), st).unwrap();
    let (dm, ds) = (src.duration(SourceId(0)).unwrap(), src.duration(SourceId(1)).unwrap());
    let (a, b) = (tl.add_source("M", dm), tl.add_source("S", ds));
    let t = tl.add_track(Kind::Audio);
    tl.tracks[t].clips = vec![Clip::new(a, 0, dm, 0), Clip::new(b, 0, ds, dm)];
    let mut sink = Pcm::default();
    render(&tl, 0..dm + ds, &src, &mut sink).unwrap();
    assert_eq!(sink.ch, 2, "a stereo reel in the range: the project is stereo");
    assert_eq!(sink.pcm.len(), (dec.len() + ds as usize) * 2);
    for (j, x) in dec.iter().enumerate() {
        assert_eq!((sink.pcm[2 * j], sink.pcm[2 * j + 1]), (qd(*x), qd(*x)), "frame {j}");
    }
}

/// A 48 kHz FLAC on a 44.1 kHz project is resampled by the render's own rule: the same output as the WAV door's reel of
/// the same samples.
#[test]
fn filefacts_flac_48k_resamples_as_a_wav_does() {
    let pcm = signal(48_000, 2, 5);
    let mut wav = stria::nle_export::wav_header(48_000, 2, 48_000).to_vec();
    for s in &pcm {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    let out = |bytes: Vec<u8>| {
        let mut tl = Timeline::new(25);
        let mut src = Sources::new(&tl);
        src.set_audio_rate(44_100);
        src.add(SourceId(0), bytes).unwrap();
        let d = src.duration(SourceId(0)).unwrap();
        let s = tl.add_source("R", d);
        let t = tl.add_track(Kind::Audio);
        tl.tracks[t].clips = vec![Clip::new(s, 0, d, 0)];
        let mut sink = Pcm::default();
        render(&tl, 0..d, &src, &mut sink).unwrap();
        (d, sink)
    };
    let (df, f) = out(flac16(48_000, 2, &pcm, 4096));
    let (dw, w) = out(wav);
    assert_eq!(df, dw);
    assert_eq!((f.rate, f.ch), (44_100, 2));
    assert_eq!(f.pcm.len(), 25 * 1764 * 2);
    assert!(f.pcm == w.pcm, "the bare FLAC resamples exactly as the WAV of its samples");
}

/// More than two channels: whatever the map says today (pinned): a 4-channel reel has no layout, refused by name.
/// More than two channels (RENDER-CHANNEL-MAP-ALL, SR1463): an AIFF's order is WAVE's only at 3 channels (AIFF 1.3: L R
/// C); at 4 (quad OR L C R S) to 8 the order cannot be proven, so the door refuses it by name rather than map it wrongly.
/// Was (SR1416): a 4-channel AIFF played alone at x4 and was refused beside a stereo reel ("no downmix for that many
/// channels"). A 3-channel AIFF beside a stereo reel now downmixes (L R C -> L + c C, R + c C).
#[test]
fn filefacts_four_channels_pinned_to_the_map() {
    let tl = Timeline::new(25);
    let mut src = Sources::new(&tl);
    let e = src.add(SourceId(0), aiff16(48_000, 4, 4_800, &signal(4_800, 4, 6))).expect_err("refused").to_string();
    assert_eq!(e, "demux: bare audio (aiff): 4 channels: an AIFF's order for that count is not WAVE's (AIFF 1.3), so it is not mapped");
    let mut tl = Timeline::new(25);
    let mut src = Sources::new(&tl);
    src.add(SourceId(0), aiff16(48_000, 3, 4_800, &signal(4_800, 3, 6))).unwrap();
    src.add(SourceId(1), flac16(48_000, 2, &signal(4_800, 2, 4), 1024)).unwrap();
    let (a, b) = (tl.add_source("T", 2), tl.add_source("S", 2));
    let (t, t2) = (tl.add_track(Kind::Audio), tl.add_track(Kind::Audio));
    tl.tracks[t].clips = vec![Clip::new(a, 0, 2, 0)];
    tl.tracks[t2].clips = vec![Clip::new(b, 0, 2, 0)];
    let mut sink = Pcm::default();
    render(&tl, 0..2, &src, &mut sink).expect("3 -> 2 maps");
    assert_eq!(sink.ch, 2);
}

/// RENDER-CHANNEL-MAP-ALL (SR1463), condition (a): the map reads WAVE order, so each decoder that can hand more than 2
/// channels here must hand WAVE order, BY PROOF: a one-hot file per channel (only channel k carries a signal) rendered at
/// its own count must put it at index k. WAV (WAVE order by definition), FLAC (its spec's 3-8-channel assignment IS
/// WAVE's) and AIFF at 3 (L R C) are built here. Vorbis is remapped from its own order by `vorbis::wave_order` /
/// audio_track (and v07's LFE agrees with Chromium at 137.9 dB on index 3, SR1452); AAC hands WAVE order from its
/// channelConfiguration (aac/mod.rs); Opus refuses more than 2 channels (multistream owed); AIFF 4-8 are refused above.
#[test]
fn filefacts_wave_order_one_hot_per_decoder() {
    let onehot = |n: usize, k: usize, frames: usize| -> Vec<i16> { (0..frames * n).map(|i| if i % n == k { ((i / n) as i16 % 200 + 100) * 50 } else { 0 }).collect() };
    let wav = |n: usize, pcm: &[i16]| { let mut w = stria::nle_export::wav_header(48_000, n as u16, (pcm.len() / n) as u64).to_vec(); for v in pcm { w.extend_from_slice(&v.to_le_bytes()); } w };
    let cases: Vec<(&str, usize, Box<dyn Fn(&[i16]) -> Vec<u8>>)> = vec![
        ("wav 6", 6, Box::new(move |p: &[i16]| wav(6, p))),
        ("flac 6", 6, Box::new(|p: &[i16]| flac16(48_000, 6, p, 1024))),
        ("flac 8", 8, Box::new(|p: &[i16]| flac16(48_000, 8, p, 1024))),
        ("aiff 3", 3, Box::new(|p: &[i16]| aiff16(48_000, 3, (p.len() / 3) as u32, p))),
    ];
    for (name, n, mk) in &cases {
        for k in 0..*n {
            let bytes = mk(&onehot(*n, k, 3840));
            let mut tl = Timeline::new(25);
            let mut src = Sources::new(&tl);
            src.add(SourceId(0), bytes).unwrap();
            let s = tl.add_source("H", 2);
            let t = tl.add_track(Kind::Audio);
            tl.tracks[t].clips = vec![Clip::new(s, 0, 2, 0)];
            let mut sink = Pcm::default();
            render(&tl, 0..2, &src, &mut sink).unwrap();
            assert_eq!(sink.ch as usize, *n, "{name}");
            let lit: Vec<usize> = (0..*n).filter(|&c| sink.pcm.iter().skip(c).step_by(*n).any(|&v| v != 0.0)).collect();
            assert_eq!(lit, vec![k], "{name}: channel {k} must come out at index {k}");
        }
    }
}

// ---- C4: hostile input and the length limit ----

fn refusal(b: Vec<u8>, max_secs: Option<u64>) -> String {
    let tl = Timeline::new(25);
    let mut src = Sources::new(&tl);
    if let Some(m) = max_secs {
        src.set_bare_max_secs(m);
    }
    src.add(SourceId(0), b).expect_err("refused").to_string()
}

#[test]
fn filefacts_hostile_rate_refused_by_name() {
    let e = refusal(aiff16(1_000_000, 1, 100, &signal(100, 1, 7)), None);
    assert_eq!(e, "demux: bare audio (aiff): 1000000 Hz, outside 1..=768000 Hz");
}

#[test]
fn filefacts_hostile_channels_refused_by_name() {
    let e = refusal(aiff16(8_000, 9, 10, &signal(10, 9, 8)), None);
    assert_eq!(e, "demux: bare audio (aiff): 9 channels, outside 1..=8");
}

#[test]
fn filefacts_hostile_stated_length_refused_by_name() {
    // COMM states 2^32 - 1 frames at 8 kHz (149 hours) over 100 real ones
    let e = refusal(aiff16(8_000, 1, u32::MAX, &signal(100, 1, 9)), None);
    assert_eq!(e, "demux: bare audio (aiff): at least 4294967295 frames (536870 s), more than the limit of 86400 s");
}

#[test]
fn filefacts_counted_length_stops_at_the_callers_limit() {
    // an MP3 with no Info frame states no length: counted by a decode, which stops past the caller's 1 s
    let e = refusal(mp3(2, 60, 10, None), Some(1));
    assert!(e.starts_with("demux: bare audio (mp3): at least ") && e.ends_with(" s), more than the limit of 1 s"), "{e}");
}

// ---- C4: the cost of an open that counts, on a 2-hour file ----

fn vm_hwm_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmHWM:")).and_then(|l| l.split_whitespace().nth(1)?.parse().ok())).unwrap_or(0)
}

fn time_open(name: &str, b: Vec<u8>) {
    let bytes = b.len();
    let before = vm_hwm_kb();
    let t = std::time::Instant::now();
    let tl = Timeline::new(25);
    let mut src = Sources::new(&tl);
    src.add(SourceId(0), b).expect("opens");
    let el = t.elapsed();
    let d = src.duration(SourceId(0)).unwrap();
    println!("FILEFACTS cost {name}: {bytes} bytes, {} s of audio, open {:.2} s, peak RSS {} -> {} kB", d / 25, el.as_secs_f64(), before, vm_hwm_kb());
}

/// 2 h of untagged MP3 (no stated length: counted by a decode). Over 60 s in a dev build: run by name, figure in cost.md.
#[test]
#[ignore]
fn filefacts_cost_two_hours_mp3_counted() {
    let one = mp3(2, 1000, 11, None);
    let mut b = Vec::with_capacity(276 * one.len());
    while b.len() / MP3_LEN * 1152 < 2 * 3600 * 44_100 {
        b.extend_from_slice(&one);
    }
    time_open("mp3 2 h (header walk, MP3-FAST)", b.clone());
    // MP3-FAST (SR1441): a run from 1 h in, through the render (the door's exact seek)
    let tl0 = Timeline::new(25);
    let mut src = Sources::new(&tl0);
    src.add(SourceId(0), b).unwrap();
    let d = src.duration(SourceId(0)).unwrap();
    let mut tl = Timeline::new(25);
    let s = tl.add_source("M", d);
    let t = tl.add_track(Kind::Audio);
    tl.tracks[t].clips = vec![Clip::new(s, 0, d, 0)];
    let at = 3600 * 25;
    let t0 = std::time::Instant::now();
    let mut sink = Pcm::default();
    render(&tl, at..at + 1, &src, &mut sink).unwrap();
    println!("FILEFACTS cost mp3 2 h: a run from 1 h in (one tick rendered) {:.3} s, {} samples", t0.elapsed().as_secs_f64(), sink.pcm.len());
}

/// 2 h of ADTS (no stated length: learnt by the decoder's header walk).
#[test]
#[ignore]
fn filefacts_cost_two_hours_adts_walked() {
    let one = fixture("aac/a01.aac");
    let (rate, ch, dec) = player(&one);
    let secs = dec.len() as f64 / ch as f64 / rate as f64;
    let reps = (2.0 * 3600.0 / secs).ceil() as usize;
    let mut b = Vec::with_capacity(reps * one.len());
    for _ in 0..reps {
        b.extend_from_slice(&one);
    }
    time_open("adts 2 h (header walk)", b);
}
