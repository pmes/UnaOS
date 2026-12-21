// SPDX-License-Identifier: LGPL-3.0-or-later
//! DEMUX-READ-SPANS (LEDGER SR1423-SR1425): the equivalence proof. Every container fixture in the tree, opened over its
//! bytes and over a source that never offers them as one slice, answers the same: the tracks, the table, the index, the
//! edit lists, the survey, the editor's reads and every span window — with reads of any length (1 byte, 32 KiB) — and a
//! fault at any call refuses the whole operation, by name, nothing partially returned as whole.

mod spans_src;

use demux_core::build::{self, Lacing, MkvOptions, Mp4Extras, Mp4Options};
use demux_core::colour::{Colour, Light, Mastering};
use demux_core::{Demuxer, Error, ReadFault, Timebase};
use spans_src::{KINDS, Kind, Src, answer, open_src, open_vec};

fn video() -> build::MediaTrack {
    build::test_pattern_track(1, 32, 24, 25, 60, 12)
}
fn audio() -> build::MediaTrack {
    let pcm: Vec<i16> = (0..96_000).map(|i| (i % 300) as i16 - 150).collect();
    build::pcm16_track(2, 48_000, 1, &pcm, 960)
}
fn reordered() -> build::MediaTrack {
    let tb = Timebase { num: 1, den: 25 };
    let units = (0..40).map(|k| (k % 10 == 0, vec![k as u8; 30 + k % 7], k as i64, k as i64 + if k % 2 == 1 { 2 } else { 0 }));
    build::coded_video_track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28], 64, 48, tb), tb, units)
}
/// An HEVC open GOP: a CRA key presented after its RASL and RADL leading pictures (LEADSKIP reads each NAL type from
/// the sample's own bytes: over a source, a read).
fn hevc() -> build::MediaTrack {
    let tb = Timebase { num: 1, den: 25 };
    let mut cfg = vec![1u8; 23];
    cfg[21] = 3; // lengthSizeMinusOne: 4-byte NAL lengths
    let nal = |ty: u8, k: usize| {
        let mut v = vec![0, 0, 0, 6, ty << 1, 1];
        v.extend_from_slice(&[k as u8; 4]);
        v
    };
    let mut units = Vec::new();
    for g in 0..4i64 {
        let b = g * 6;
        units.push((true, nal(21, 0), b, b + 2)); // CRA
        units.push((false, nal(8, 1), b + 1, b)); // RASL: skipped from this start
        units.push((false, nal(6, 2), b + 2, b + 1)); // RADL: kept
        units.push((false, nal(1, 3), b + 3, b + 3));
        units.push((false, nal(1, 4), b + 4, b + 4));
        units.push((false, nal(1, 5), b + 5, b + 5));
    }
    build::coded_video_track(build::coded_video_spec(1, *b"hvc1", Some(*b"hvcC"), cfg, 64, 48, tb), tb, units)
}

fn extras() -> Mp4Extras {
    let colour = Colour {
        primaries: 9,
        transfer: 16,
        matrix: 9,
        full_range: Some(false),
        mastering: Some(Mastering { primaries: [[34000, 16000], [13250, 34500], [7500, 3000]], white: [15635, 16450], max_lum: 10_000_000, min_lum: 50 }),
        light: Some(Light { max_cll: 1000, max_fall: 400 }),
    };
    Mp4Extras {
        edit_lists: vec![(1, vec![(1000, 0, 0x10000), (500, -1, 0x10000), (1000, 2, 0)])],
        sdtp: vec![(1, (0..60).map(|k| if k % 12 == 0 { 0x20 } else { 0x10 }).collect())],
        colour: vec![(1, colour)],
        btrt: vec![(1, (1000, 2000, 1500))],
        chapters: vec![(0, "One".into(), None), (1_000_000_000, "Two".into(), None)],
        ..Default::default()
    }
}

/// Every MP4 fixture: the writer's shapes, the torn ones, and the four committed `.m4a` files.
pub fn mp4_fixtures() -> Vec<(String, Vec<u8>)> {
    let o = Mp4Options::default;
    let frag = || Mp4Options { fragment: 12, ..Default::default() };
    let mut out: Vec<(String, Vec<u8>)> = vec![
        ("prog".into(), build::mp4(&[video(), audio()], &o())),
        ("prog-chunk3-co64".into(), build::mp4(&[video(), audio()], &Mp4Options { chunk: 3, co64: true, ..Default::default() })),
        ("prog-edits".into(), build::mp4(&[video(), audio()], &Mp4Options { edits: vec![(1, 500, 0), (2, 0, 960)], ..Default::default() })),
        ("prog-extras".into(), build::mp4_with(&[video(), audio()], &o(), &extras())),
        ("prog-reordered".into(), build::mp4(&[reordered()], &o())),
        ("frag".into(), build::mp4(&[video(), audio()], &frag())),
        ("frag-sidx".into(), build::mp4_with(&[video(), audio()], &frag(), &Mp4Extras { sidx: true, ..Default::default() })),
        ("frag-mfra".into(), build::mp4_with(&[video(), audio()], &frag(), &Mp4Extras { mfra: true, ..Default::default() })),
        ("frag-reordered-mfra".into(), build::mp4_with(&[reordered()], &frag(), &Mp4Extras { mfra: true, ..Default::default() })),
        ("prog-hevc-open-gop".into(), build::mp4(&[hevc(), audio()], &o())),
        ("frag-hevc-open-gop-mfra".into(), build::mp4_with(&[hevc()], &Mp4Options { fragment: 6, ..Default::default() }, &Mp4Extras { mfra: true, ..Default::default() })),
    ];
    // torn: the fragmented files cut inside their last fragment and their tail; the progressive one cut halfway
    for (name, cuts) in [("frag", [9usize, 100, 300]), ("frag-mfra", [8, 120, 700])] {
        let whole = out.iter().find(|f| f.0 == name).unwrap().1.clone();
        for c in cuts {
            out.push((format!("{name}-torn-{c}"), whole[..whole.len() - c].to_vec()));
        }
    }
    let prog = out[0].1.clone();
    out.push(("prog-cut-half".into(), prog[..prog.len() / 2].to_vec()));
    let mut zeros = out.iter().find(|f| f.0 == "frag").unwrap().1.clone();
    zeros.extend(std::iter::repeat_n(0u8, 70_000));
    out.push(("frag-zero-tail".into(), zeros));
    for n in ["m01", "m04", "m07", "m10"] {
        let p = format!("{}/../audio_core/tests/data/aac/{n}.m4a", env!("CARGO_MANIFEST_DIR"));
        out.push((format!("{n}.m4a"), std::fs::read(&p).unwrap_or_else(|e| panic!("{p}: {e}"))));
    }
    out
}

/// Every Matroska / WebM fixture: the writer's shapes (lacing three ways, block groups, unknown sizes, Cues, Colour,
/// DiscardPadding, no Duration, another TimestampScale, the streamed writer with Chapters) and the torn ones.
pub fn mkv_fixtures() -> Vec<(String, Vec<u8>)> {
    let t = || vec![video(), audio()];
    let o = MkvOptions::default;
    let colour = Colour { primaries: 1, transfer: 1, matrix: 1, full_range: Some(true), mastering: None, light: Some(Light { max_cll: 300, max_fall: 100 }) };
    let mut out: Vec<(String, Vec<u8>)> = vec![
        ("mkv".into(), build::mkv(&t(), &o())),
        ("mkv-matroska-scale".into(), build::mkv(&t(), &MkvOptions { webm: false, timestamp_scale: 100_000, cluster_blocks: 7, ..o() })),
        ("mkv-unknown-sizes".into(), build::mkv(&t(), &MkvOptions { unknown_size_segment: true, unknown_size_cluster: true, ..o() })),
        ("mkv-block-groups".into(), build::mkv(&t(), &MkvOptions { block_groups: true, discard_last_ns: 2_000_000, ..o() })),
        ("mkv-xiph".into(), build::mkv(&t(), &MkvOptions { lace: 4, lacing: Lacing::Xiph, ..o() })),
        ("mkv-fixed".into(), build::mkv(&t(), &MkvOptions { lace: 4, lacing: Lacing::Fixed, ..o() })),
        ("mkv-ebml".into(), build::mkv(&t(), &MkvOptions { lace: 5, lacing: Lacing::Ebml, duration: false, ..o() })),
        ("mkv-cues".into(), build::mkv(&t(), &MkvOptions { cues: true, cluster_blocks: 10, colour: vec![(1, colour)], ..o() })),
        ("mkv-streamed-chapters".into(), build::mux(&[reordered(), audio()], build::Container::Mkv, &Mp4Extras { chapters: vec![(0, "A".into(), Some(500_000_000)), (1_000_000_000, "B".into(), None)], ..Default::default() }).unwrap()),
    ];
    let cues = out.iter().find(|f| f.0 == "mkv-cues").unwrap().1.clone();
    for c in [5usize, 200, 2000] {
        out.push((format!("mkv-cues-cut-{c}"), cues[..cues.len() - c].to_vec()));
    }
    out
}

/// Every fixture the three container opens read (WAV has its own door: [`wav_fixtures`]).
fn fixtures() -> Vec<(String, Vec<u8>)> {
    let mut v = mp4_fixtures();
    v.extend(mkv_fixtures());
    v
}

fn le16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn le32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// A RIFF / RF64 WAVE by hand: `fmt ` (plain or EXTENSIBLE), an odd-sized `LIST` (its pad byte), then `data`.
fn wav(tag: u16, bits: u16, ch: u16, rate: u32, frames: u32, ext: bool, rf64: bool, streamed: bool) -> Vec<u8> {
    let align = ch * bits / 8;
    let mut fmt = Vec::new();
    le16(&mut fmt, if ext { 0xFFFE } else { tag });
    le16(&mut fmt, ch);
    le32(&mut fmt, rate);
    le32(&mut fmt, rate * align as u32);
    le16(&mut fmt, align);
    le16(&mut fmt, bits);
    if ext {
        le16(&mut fmt, 22);
        le16(&mut fmt, bits);
        le32(&mut fmt, 0);
        le16(&mut fmt, tag);
        fmt.extend_from_slice(&[0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71]);
    }
    let payload: Vec<u8> = (0..frames as usize * align as usize).map(|i| (i * 7 % 251) as u8).collect();
    let mut body = Vec::new();
    if rf64 {
        body.extend_from_slice(b"ds64");
        le32(&mut body, 28);
        body.extend_from_slice(&0u64.to_le_bytes());
        body.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        body.extend_from_slice(&(frames as u64).to_le_bytes());
        le32(&mut body, 0);
    }
    body.extend_from_slice(b"fmt ");
    le32(&mut body, fmt.len() as u32);
    body.extend_from_slice(&fmt);
    body.extend_from_slice(b"LIST");
    le32(&mut body, 5);
    body.extend_from_slice(b"INFOx\0");
    body.extend_from_slice(b"data");
    le32(&mut body, if rf64 { 0xFFFF_FFFF } else if streamed { 0 } else { payload.len() as u32 });
    body.extend_from_slice(&payload);
    let mut out = Vec::new();
    out.extend_from_slice(if rf64 { b"RF64" } else { b"RIFF" });
    le32(&mut out, if rf64 { 0xFFFF_FFFF } else { body.len() as u32 + 4 });
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(&body);
    out
}

pub fn wav_fixtures() -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = vec![
        ("wav-pcm16".into(), wav(1, 16, 2, 48_000, 5_000, false, false, false)),
        ("wav-pcm24".into(), wav(1, 24, 1, 44_100, 3_000, false, false, false)),
        ("wav-float32".into(), wav(3, 32, 2, 48_000, 2_500, false, false, false)),
        ("wav-extensible".into(), wav(1, 16, 6, 48_000, 2_048, true, false, false)),
        ("wav-rf64".into(), wav(3, 64, 1, 96_000, 3_000, false, true, false)),
        ("wav-streamed".into(), wav(1, 8, 1, 8_000, 4_000, false, false, true)),
    ];
    let cut = v[0].1.clone();
    v.push(("wav-pcm16-cut".into(), cut[..cut.len() - 333].to_vec()));
    v
}

#[test]
fn every_wav_answers_alike_over_bytes_and_over_a_source() {
    let o = demux_core::OpenOptions::default;
    for (name, bytes) in wav_fixtures() {
        for partial in [false, true] {
            let want = answer(&if partial { Demuxer::open_wav_partial(bytes.clone()) } else { Demuxer::open_wav(bytes.clone()) });
            for max in [usize::MAX, 32 * 1024, 1] {
                let src = Src::new(bytes.clone(), max);
                let got = if partial { Demuxer::open_wav_partial_at(src, o()) } else { Demuxer::open_wav_at(src, o()) };
                assert_eq!(answer(&got), want, "{name} partial={partial} max={max}");
            }
            let calls = {
                let s = Src::new(bytes.clone(), 32 * 1024);
                let _ = if partial { Demuxer::open_wav_partial_at(s.clone(), o()) } else { Demuxer::open_wav_at(s.clone(), o()) };
                s.calls()
            };
            for at in 0..calls {
                let s = Src::failing(bytes.clone(), 32 * 1024, at, false);
                let r = if partial { Demuxer::open_wav_partial_at(s, o()) } else { Demuxer::open_wav_at(s, o()) };
                assert!(matches!(r, Err(Error::Read(ReadFault::Gone(_)))), "{name} partial={partial}: fault at {at} gave {}", answer(&r));
            }
        }
    }
    assert_eq!(demux_core::wav::is_wav_at(&*Src::new(b"RIFF\0\0\0\0WAVE".to_vec(), 1)), Ok(true));
    assert_eq!(demux_core::wav::is_wav_at(&*Src::new(b"RIFF".to_vec(), 1)), Ok(false));
}

#[test]
fn the_lazy_cue_rule_refuses_the_bad_span_by_name_where_the_eager_one_opens_whole() {
    let bytes = mkv_fixtures().into_iter().find(|f| f.0 == "mkv-cues").unwrap().1;
    let whole = Demuxer::open_indexed(bytes.clone()).unwrap();
    assert!(whole.indexed());
    // a CueClusterPosition in the middle moved one byte: no Cluster begins there
    let d = Demuxer::open_indexed(bytes.clone()).unwrap();
    let positions: Vec<u64> = { let mut v: Vec<u64> = d.index().iter().map(|x| x.pos).collect(); v.sort(); v.dedup(); v };
    assert!(positions.len() >= 4, "{positions:?}");
    let seg_body = {
        let k = bytes.windows(4).position(|w| w == [0x18, 0x53, 0x80, 0x67]).unwrap();
        let len = (bytes[k + 4].leading_zeros() + 1) as usize;
        k + 4 + len
    };
    let target = positions[positions.len() / 2] - seg_body as u64;
    // CueClusterPosition 0xF1, a uint holding `target` in the writer's width
    let mut bad = bytes.clone();
    let mut hit = 0;
    for k in 0..bad.len() - 3 {
        if bad[k] == 0xF1 && bad[k + 1] & 0x80 != 0 {
            let n = (bad[k + 1] & 0x7F) as usize;
            if n == 0 || n > 8 || k + 2 + n > bad.len() {
                continue;
            }
            let v = bad[k + 2..k + 2 + n].iter().fold(0u64, |a, &b| a << 8 | b as u64);
            if v == target {
                let w = (v + 1).to_be_bytes();
                bad[k + 2..k + 2 + n].copy_from_slice(&w[8 - n..]);
                hit += 1;
            }
        }
    }
    assert!(hit >= 1, "the cue position {target} written");
    let eager = Demuxer::open_indexed(bad.clone()).unwrap();
    assert!(!eager.indexed(), "over bytes the eager check opens the file whole, as before");
    let src = Src::new(bad.clone(), 32 * 1024);
    let mut lazy = Demuxer::open_indexed_at(src, demux_core::OpenOptions::default()).unwrap();
    assert!(lazy.indexed());
    let mut played = 0;
    while lazy.next_packet().is_some() {
        played += 1;
    }
    assert!(played > 0 && played < eager.samples().len(), "played {played} of {}", eager.samples().len());
    assert!(!lazy.index_trusted());
    let bad_t = lazy.index().iter().find(|x| x.pos == positions[positions.len() / 2] + 1).unwrap().pts_ns;
    assert_eq!(lazy.load_at(0, bad_t), Err(Error::Invalid("the index names a position that holds no Cluster")));
}


/// An indexed open's windows: `load_at` on its first track at a sweep of times, each window's table.
fn windows(r: &mut Result<Demuxer, Error>) -> String {
    let Ok(d) = r else { return String::new() };
    let mut s = String::new();
    for t in [i64::MIN, 0, 480_000_000, 1_000_000_000, 2_000_000_000, i64::MAX] {
        let l = d.load_at(0, t);
        s += &format!("load {t} {l:?} {:?}\n", d.samples());
    }
    while d.next_packet().is_some() {} // the rest of the stream, span by span (load_next)
    s + &format!("{:?} trusted={}", d.samples().len(), d.index_trusted())
}

#[test]
fn every_fixture_answers_alike_over_bytes_and_over_a_source() {
    let fx = fixtures();
    assert!(fx.len() >= 20, "{} fixtures", fx.len());
    for (name, bytes) in &fx {
        for k in KINDS {
            let mut want = open_vec(k, bytes.clone());
            let want_s = answer(&want);
            let want_w = windows(&mut want);
            for max in [usize::MAX, 32 * 1024, 1] {
                let src = Src::new(bytes.clone(), max);
                let mut got = open_src(k, src.clone());
                assert_eq!(answer(&got), want_s, "{name} {k:?} max={max}");
                assert_eq!(windows(&mut got), want_w, "{name} {k:?} max={max}: span windows");
                assert!(src.biggest_ask.load(std::sync::atomic::Ordering::Relaxed) <= 32 * 1024, "{name}: one ask above 32 KiB");
            }
        }
    }
}

#[test]
fn a_fault_at_any_call_refuses_the_whole_open_and_busy_reads_again() {
    for (name, bytes) in fixtures() {
        for k in KINDS {
            let clean = Src::new(bytes.clone(), 32 * 1024);
            let opened = open_src(k, clean.clone());
            let calls = clean.calls(); // the open's own reads (the dump's HEVC NAL peeks read later)
            let want = answer(&opened);
            assert!(calls > 0, "{name} {k:?}: no read");
            for at in 0..calls {
                let gone = Src::failing(bytes.clone(), 32 * 1024, at, false);
                match open_src(k, gone) {
                    Err(Error::Read(ReadFault::Gone(w))) => assert_eq!(w, format!("gone at call {at}")),
                    other => panic!("{name} {k:?}: a fault at call {at}/{calls} gave {}", answer(&other)),
                }
                let busy = Src::failing(bytes.clone(), 32 * 1024, at, true);
                assert!(matches!(open_src(k, busy.clone()), Err(Error::Read(ReadFault::Busy(_)))), "{name} {k:?} busy at {at}");
                assert_eq!(answer(&open_src(k, busy)), want, "{name} {k:?}: asked again after Busy at {at}");
            }
        }
    }
}

/// The `tfra` of `track` inside an `mfra`: each entry's (byte position of its moof_offset field, its time, its offset,
/// the field width).
fn tfra_entries(file: &[u8], track: u32) -> Vec<(usize, u64, u64, usize)> {
    let len = file.len();
    let size = u32::from_be_bytes(file[len - 4..].try_into().unwrap()) as usize;
    let mfra = len - size;
    let mut p = mfra + 8;
    while p < len - 16 {
        let bsize = u32::from_be_bytes(file[p..p + 4].try_into().unwrap()) as usize;
        if &file[p + 4..p + 8] == b"tfra" && u32::from_be_bytes(file[p + 12..p + 16].try_into().unwrap()) == track {
            let v = file[p + 8];
            let sizes = u32::from_be_bytes(file[p + 16..p + 20].try_into().unwrap());
            let skip = ((sizes >> 4) & 3) as usize + ((sizes >> 2) & 3) as usize + (sizes & 3) as usize + 3;
            let n = u32::from_be_bytes(file[p + 20..p + 24].try_into().unwrap()) as usize;
            let w = if v == 1 { 8 } else { 4 };
            let rd = |q: usize| if w == 8 { u64::from_be_bytes(file[q..q + 8].try_into().unwrap()) } else { u32::from_be_bytes(file[q..q + 4].try_into().unwrap()) as u64 };
            let mut q = p + 24;
            let mut out = Vec::new();
            for _ in 0..n {
                out.push((q + w, rd(q), rd(q + w), w));
                q += 2 * w + skip;
            }
            return out;
        }
        p += bsize;
    }
    panic!("no tfra for track {track}");
}

#[test]
fn the_lazy_index_rule_refuses_the_bad_span_by_name_where_the_eager_one_opens_whole() {
    let tracks = [build::test_pattern_track(1, 32, 24, 25, 500, 25)];
    let mut file = build::mp4_with(&tracks, &Mp4Options { fragment: 25, ..Default::default() }, &Mp4Extras { mfra: true, ..Default::default() });
    let e = tfra_entries(&file, 1);
    assert_eq!(e.len(), 20);
    let (field, _, off, w) = e[10];
    let bad = off + 8; // inside the moof: no box header there
    if w == 8 { file[field..field + 8].copy_from_slice(&bad.to_be_bytes()) } else { file[field..field + 4].copy_from_slice(&(bad as u32).to_be_bytes()) }

    let whole = Demuxer::open_indexed(file.clone()).unwrap();
    assert!(!whole.indexed(), "over bytes the eager check opens the file whole, as before");
    assert_eq!(whole.samples().len(), 500);

    let src = Src::new(file.clone(), 32 * 1024);
    let mut d = Demuxer::open_indexed_at(src.clone(), demux_core::OpenOptions::default()).unwrap();
    assert!(d.indexed() && d.index_trusted());
    let open_calls = src.calls();
    let mut played = 0;
    while d.next_packet().is_some() {
        played += 1;
    }
    // the span before the bad position runs up to it, so it still holds the 11th moof (8 bytes before it): 11 x 25
    assert_eq!(played, 275, "plays every whole span before the bad one, then stops");
    assert!(!d.index_trusted(), "the bad span marks the index untrusted");
    let bad_t = d.index().iter().find(|x| x.pos == bad).unwrap().pts_ns;
    assert_eq!(d.load_at(0, bad_t), Err(Error::Invalid("the index names a position that holds no moof")));
    let again = Demuxer::open_at(Src::new(file, 32 * 1024), demux_core::OpenOptions::default()).unwrap();
    assert_eq!(again.samples().len(), 500, "the caller's recourse: reopen whole");
    assert!(open_calls <= 4, "the index open reads a constant: {open_calls} calls");
}

#[test]
fn the_index_open_reads_a_constant_whatever_the_number_of_fragments() {
    let calls = |frames: u32| {
        // 1.5 KB units: a fragment of 25 is 37.5 KB, so every moof is a jump past a payload, never in the open's window
        let tb = Timebase { num: 1, den: 25 };
        let units = (0..frames as usize).map(|k| (k % 25 == 0, vec![k as u8; 1500], k as i64, k as i64));
        let t = [build::coded_video_track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28], 64, 48, tb), tb, units)];
        let f = build::mp4_with(&t, &Mp4Options { fragment: 25, ..Default::default() }, &Mp4Extras { mfra: true, ..Default::default() });
        let src = Src::new(f, 32 * 1024);
        let d = Demuxer::open_indexed_at(src.clone(), demux_core::OpenOptions::default()).unwrap();
        assert!(d.indexed());
        (src.calls(), d.index().len())
    };
    // 100 and 400 fragments: the mfra (2.2 KB, 8.8 KB) is one region read either way (between PEEK and READ_AHEAD)
    let (small, n_small) = calls(2_500);
    let (big, n_big) = calls(10_000);
    assert_eq!((n_small, n_big), (100, 400));
    assert_eq!(small, big, "100 and 400 fragments: the same reads at open");
    assert!(big <= 8, "{big} reads at open");
}

#[test]
fn an_element_above_the_cap_is_refused_naming_its_size_and_the_cap() {
    let f = build::mp4(&[video(), audio()], &Mp4Options::default());
    // TABLE-DEFAULT (SR1509) opt-out: the cap is on an element read WHOLE; a paged open reads the moov box by box (its big
    // lists as pages), so the moov read whole is the whole table's
    let r = Demuxer::open_at(Src::new(f.clone(), 32 * 1024), demux_core::OpenOptions { head_max: 1024, paged_table: false, ..Default::default() });
    match r {
        Err(Error::TooBig { what: "moov", asked, cap: 1024 }) => assert!(asked > 1024),
        other => panic!("{}", answer(&other)),
    }
    assert!(Demuxer::open(f).is_ok(), "bytes in hand are never capped");
    let _ = Kind::Open;
}

#[test]
fn a_source_that_breaks_the_contract_is_refused_as_gone() {
    for (name, bytes) in fixtures().into_iter().take(9) {
        let calls = {
            let s = Src::new(bytes.clone(), usize::MAX);
            let _ = open_src(Kind::Open, s.clone());
            s.calls()
        };
        for at in 0..calls {
            for (over, words) in [(false, "the source returned no bytes inside its length"), (true, "the source claimed more bytes than asked")] {
                match open_src(Kind::Open, Src::lying(bytes.clone(), at, over)) {
                    Err(Error::Read(ReadFault::Gone(w))) => assert_eq!(w, words, "{name} at {at}"),
                    other => panic!("{name}: a lie at call {at} (over={over}) gave {}", answer(&other)),
                }
            }
        }
    }
}

/// Every packet of the cursor, the payload of every sample of the table, and the two injected opens' results: over bytes
/// through the memory forms, over a source through the fallible ones.
fn payload(d: &mut Demuxer, mem: bool) -> String {
    let n = d.tracks().len();
    let mut out = String::new();
    let mut buf = Vec::new();
    for s in d.samples().to_vec() {
        d.read_sample(&s, &mut buf).unwrap();
        if mem {
            assert_eq!(buf, d.sample_data(&s), "read_sample == sample_data over bytes");
        }
        out += &format!("{} {:?}\n", s.offset, buf);
    }
    let depth = |t: &demux_core::Track| (t.kind == demux_core::TrackKind::Video).then_some(1);
    out += &format!("derived {}\n", d.derive_dts(depth));
    let colour = |_: &demux_core::Track, b: &[u8]| Some(Colour { primaries: (b.len() % 200) as u8, transfer: b.first().copied().unwrap_or(7), matrix: 1, full_range: None, mastering: None, light: None });
    out += &format!("coloured {:?}\n{:?}\n", d.try_fill_colour(colour), d.tracks());
    d.rewind();
    for ti in 0..n {
        out += &format!("reads {ti} {:?}\n", d.samples_from(ti, 100_000_000).collect::<Vec<_>>());
    }
    loop {
        let p = if mem { d.next_packet() } else { d.try_next_packet().unwrap() };
        let Some(p) = p else { break };
        out += &format!("{p:?}\n");
    }
    out
}

#[test]
fn every_packet_and_payload_answers_alike_over_bytes_and_over_a_source() {
    for (name, bytes) in fixtures() {
        for k in [Kind::Open, Kind::Indexed] {
            let Ok(mut d) = open_vec(k, bytes.clone()) else { continue };
            let want = payload(&mut d, true);
            for max in [32 * 1024, 1] {
                let mut got = open_src(k, Src::new(bytes.clone(), max)).unwrap();
                assert_eq!(payload(&mut got, false), want, "{name} {k:?} max={max}");
            }
        }
    }
    for (name, bytes) in wav_fixtures() {
        let Ok(mut d) = Demuxer::open_wav(bytes.clone()) else { continue };
        let want = payload(&mut d, true);
        let mut got = Demuxer::open_wav_at(Src::new(bytes, 32 * 1024), demux_core::OpenOptions::default()).unwrap();
        assert_eq!(payload(&mut got, false), want, "{name}");
    }
}

#[test]
fn a_fault_during_playback_moves_nothing_and_reads_again() {
    let all: Vec<(String, Vec<u8>)> = fixtures().into_iter().filter(|f| ["prog", "frag-mfra", "mkv-cues", "frag-hevc-open-gop-mfra", "m07.m4a"].contains(&f.0.as_str())).collect();
    assert_eq!(all.len(), 5);
    for (name, bytes) in all {
        for k in [Kind::Open, Kind::Indexed] {
            let clean = Src::new(bytes.clone(), 32 * 1024);
            let mut d = open_src(k, clean.clone()).unwrap();
            let opened = clean.calls();
            let mut want = Vec::new();
            while let Some(p) = d.try_next_packet().unwrap() {
                want.push(p);
            }
            let total = clean.calls();
            for at in opened..total {
                for busy in [false, true] {
                    let s = Src::failing(bytes.clone(), 32 * 1024, at, busy);
                    let mut d = open_src(k, s).unwrap();
                    let (mut got, mut faults) = (Vec::new(), 0);
                    loop {
                        let before = d.position();
                        match d.try_next_packet() {
                            Ok(Some(p)) => got.push(p),
                            Ok(None) => break,
                            Err(Error::Read(f)) => {
                                assert_eq!(d.position(), before, "{name} {k:?}: a fault moved the cursor");
                                assert_eq!(matches!(f, ReadFault::Busy(_)), busy);
                                faults += 1;
                            }
                            Err(e) => panic!("{name} {k:?}: {e}"),
                        }
                    }
                    assert_eq!(faults, 1, "{name} {k:?}: the fault at call {at} named once");
                    assert_eq!(got, want, "{name} {k:?}: asked again after the fault at call {at}");
                }
            }
            // the memory form over a source: a fault answers None without moving, and the next ask reads
            let s = Src::failing(bytes.clone(), 32 * 1024, opened, true);
            let mut d = open_src(k, s).unwrap();
            assert_eq!(d.next_packet(), None);
            assert_eq!(d.position(), 0);
            assert_eq!(d.next_packet().as_ref(), want.first());
        }
    }
}
