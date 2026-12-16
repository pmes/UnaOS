// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STREAM-FMP4 (LEDGER SR1404): the streamed fragmented MP4 (`build::MuxStream::begin_fragmented`) parsed back by
//! demux_core's reader: the same tracks, times, sizes, keyframes, data, chapters and colour as the PROGRESSIVE stream of
//! the same units. Also covered:
//! - a cut at every fragment boundary reads exactly the fragments before it;
//! - an append-only sink takes the whole file;
//! - a track declared after the first fragment is refused by name;
//! - the hard cap's non-sync fragments read across;
//! - the `mfra` opens the file by its index.

use demux_core::build::{self, FragRule, MediaTrack, Mp4Extras, Mp4Options, MuxStream, Sink};
use demux_core::colour::Colour;
use demux_core::{Demuxer, Timebase};

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

/// avc1 at 1/25: `n` units in decode order, an IDR every `gop`, B pictures when `b` (pts = dts + 1 / - 1 between IDRs).
fn video(n: usize, gop: usize, b: bool) -> MediaTrack {
    let tb = Timebase { num: 1, den: 25 };
    let units = (0..n).map(move |k| {
        let pts = if !b || k % gop == 0 || k + 1 == n { k } else if k % 2 == 1 { k + 1 } else { k - 1 };
        (k % gop == 0, vec![(k * 7) as u8; 30 + (k * 13) % 50], k as i64, pts as i64)
    });
    build::coded_video_track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28], 64, 48, tb), tb, units)
}

/// The audio for `frames` video frames at 25 fps: AAC units of 1024 frames, or PCM16 stereo packets of 1024 frames.
fn audio(id: u32, frames: usize, aac: bool) -> MediaTrack {
    let n = frames * 1920 / 1024;
    if aac {
        MediaTrack { spec: build::mp4a_spec(id, 48_000, 2, &[0x11, 0x90], 200, 128_000), samples: (0..n).map(|a| build::mp4a_sample(a as u64, vec![a as u8; 10 + (a * 37) % 190])).collect() }
    } else {
        let pcm: Vec<i16> = (0..n * 1024 * 2).map(|i| (i % 1777) as i16 - 888).collect();
        build::pcm16_track(id, 48_000, 2, &pcm, 1024)
    }
}

/// Push `ts` into `st` in the export's order: video unit k, then the audio due by its end; audio alone in time order.
fn feed<S: Sink>(st: &mut MuxStream<S>, ts: &[MediaTrack]) -> Vec<usize> {
    let ids: Vec<usize> = ts.iter().map(|t| st.track(t.spec.clone()).unwrap()).collect();
    let video = ts[0].spec.kind == demux_core::TrackKind::Video;
    let mut a = 0usize;
    if video {
        for (k, s) in ts[0].samples.iter().enumerate() {
            st.push(ids[0], s.clone()).map_err(|_| ()).unwrap();
            if ts.len() > 1 {
                while a < ts[1].samples.len() && (a + 1) * 1024 <= (k + 1) * 1920 {
                    st.push(ids[1], ts[1].samples[a].clone()).map_err(|_| ()).unwrap();
                    a += 1;
                }
            }
        }
    }
    let rest = if video { 1 } else { 0 };
    for t in rest..ts.len() {
        let from = if video { a } else { 0 };
        for s in &ts[t].samples[from.min(ts[t].samples.len())..] {
            st.push(ids[t], s.clone()).map_err(|_| ()).unwrap();
        }
    }
    ids
}

fn colour() -> Colour {
    Colour { primaries: 1, transfer: 1, matrix: 1, full_range: Some(false), mastering: None, light: None }
}

/// The progressive and the fragmented file of `ts`. `x` is the progressive extras; the fragmented moov gets the same with
/// the AAC edit list's duration 0 (the length is not known when the moov goes out).
fn both(ts: &[MediaTrack], x: &Mp4Extras, rule: FragRule) -> (Vec<u8>, Vec<u8>) {
    let mut p: MuxStream<V> = MuxStream::begin(build::Container::Mp4, V(Vec::new())).unwrap();
    feed(&mut p, ts);
    let prog = p.finish(&Mp4Options::default(), x).unwrap().0 .0;
    let mut fx = x.clone();
    for (_, l) in fx.edit_lists.iter_mut() {
        for e in l.iter_mut() {
            e.0 = 0;
        }
    }
    let mut f: MuxStream<V> = MuxStream::begin_fragmented(V(Vec::new()), rule).unwrap();
    f.extras_first(&fx).unwrap();
    feed(&mut f, ts);
    let frag = f.finish(&Mp4Options::default(), &fx).unwrap().0 .0;
    (prog, frag)
}

fn same(prog: &[u8], frag: &[u8]) {
    let (a, b) = (Demuxer::open(prog.to_vec()).unwrap(), Demuxer::open(frag.to_vec()).unwrap());
    assert_eq!(a.tracks().len(), b.tracks().len());
    for i in 0..a.tracks().len() {
        let (ta, tb) = (&a.tracks()[i], &b.tracks()[i]);
        let key = |t: &demux_core::Track| format!("{} {:?} {:?} {:?} {:?} {} {} {} {}", t.id, t.kind, t.codec, t.config, t.timebase, t.width, t.height, t.sample_rate, t.channels);
        assert_eq!(key(ta), key(tb));
        assert_eq!((ta.colour.as_ref().map(|c| c.primaries), ta.duration_ns, ta.sample_count), (tb.colour.as_ref().map(|c| c.primaries), tb.duration_ns, tb.sample_count), "track {i}");
        let (sa, sb): (Vec<_>, Vec<_>) = (a.track_samples(i).collect(), b.track_samples(i).collect());
        assert_eq!(sa.len(), sb.len());
        for (x, y) in sa.iter().zip(sb.iter()) {
            assert_eq!((x.size, x.dts, x.pts, x.duration, x.keyframe), (y.size, y.dts, y.pts, y.duration, y.keyframe), "track {i}");
            assert_eq!(a.sample_data(x), b.sample_data(y));
        }
    }
    assert_eq!(demux_core::facts::chapters_of(prog), demux_core::facts::chapters_of(frag));
    assert!(b.declared_duration_ns().is_none(), "no mehd, mvhd duration 0: the length is the fragments'");
}

/// The top-level boxes (offset, kind).
fn tops(f: &[u8]) -> Vec<(usize, [u8; 4])> {
    let mut p = 0;
    let mut v = Vec::new();
    while p + 8 <= f.len() {
        let n = u32::from_be_bytes(f[p..p + 4].try_into().unwrap()) as usize;
        v.push((p, f[p + 4..p + 8].try_into().unwrap()));
        p += n.max(8);
    }
    v
}

fn shapes() -> Vec<(&'static str, Vec<MediaTrack>, Mp4Extras)> {
    let x = Mp4Extras {
        edit_lists: vec![build::mp4a_edit_list(2, 48_000, 1024, 200 * 1920 - 1024)],
        colour: vec![(1, colour())],
        btrt: vec![(1, (5_000, 40_000, 39_000))],
        chapters: vec![(0, String::from("Intro"), None), (3_000_000_000, String::from("Act 1"), None)],
        ..Mp4Extras::default()
    };
    vec![
        ("b_aac_extras", vec![video(200, 25, true), audio(2, 200, true)], x),
        ("no_b_pcm", vec![video(200, 25, false), audio(2, 200, false)], Mp4Extras::default()),
        ("video_only", vec![video(200, 25, false)], Mp4Extras::default()),
        ("aac_only", vec![audio(1, 200, true)], Mp4Extras::default()),
        ("pcm_only", vec![audio(1, 200, false)], Mp4Extras::default()),
    ]
}

#[test]
fn streamfmp4_parses_back_as_the_progressive_stream() {
    for (name, ts, x) in shapes() {
        let (prog, frag) = both(&ts, &x, FragRule::default());
        let moofs = tops(&frag).iter().filter(|b| &b.1 == b"moof").count();
        println!("{name}: progressive {} B, fragmented {} B, {moofs} fragments", prog.len(), frag.len());
        assert_eq!(moofs, 8, "{name}: 8 s in 1 s fragments");
        same(&prog, &frag);
    }
}

/// Cut at every fragment boundary (each `moof`'s offset, and the `mfra`'s): `Demuxer::open` reads exactly the samples
/// whose bytes lie before the cut, all of them whole.
#[test]
fn streamfmp4_cut_at_each_fragment_boundary_reads_the_fragments_before() {
    for (name, ts, x) in shapes() {
        let (_, frag) = both(&ts, &x, FragRule::default());
        let whole = Demuxer::open(frag.clone()).unwrap();
        let all: Vec<_> = (0..whole.tracks().len()).flat_map(|i| whole.track_samples(i).copied().collect::<Vec<_>>()).collect();
        for (p, kind) in tops(&frag).into_iter().filter(|b| &b.1 == b"moof" || &b.1 == b"mfra").skip(1) {
            let d = Demuxer::open(frag[..p].to_vec()).unwrap_or_else(|e| panic!("{name}: cut at {p} ({}): {e:?}", String::from_utf8_lossy(&kind)));
            let n: usize = (0..d.tracks().len()).map(|i| d.track_samples(i).count()).sum();
            assert_eq!(n, all.iter().filter(|s| s.offset + s.size as u64 <= p as u64).count(), "{name}: cut at {p}");
        }
    }
}

/// A Vec sink whose error is a String (MuxStream::finish's refusals are Strings).
struct V(Vec<u8>);

impl Sink for V {
    type Error = String;
    fn write_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), String> {
        self.0.write_at(off, bytes).map_err(|e| match e {})
    }
}

/// A sink that refuses any write below its end.
struct AppendOnly(Vec<u8>);

impl Sink for AppendOnly {
    type Error = String;
    fn write_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), String> {
        if off != self.0.len() as u64 {
            return Err(format!("write at {off} below the end {}", self.0.len()));
        }
        self.0.extend_from_slice(bytes);
        Ok(())
    }
}

/// The fragmented file needs no write below its end (no size written back, no mehd): an append-only sink takes it whole,
/// and its bytes are the Vec sink's.
#[test]
fn streamfmp4_append_only() {
    for (name, ts, x) in shapes() {
        let (_, frag) = both(&ts, &x, FragRule::default());
        let mut fx = x.clone();
        for (_, l) in fx.edit_lists.iter_mut() {
            for e in l.iter_mut() {
                e.0 = 0;
            }
        }
        let mut f: MuxStream<AppendOnly> = MuxStream::begin_fragmented(AppendOnly(Vec::new()), FragRule::default()).unwrap();
        f.extras_first(&fx).unwrap();
        feed(&mut f, &ts);
        let (sink, len) = f.finish(&Mp4Options::default(), &fx).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!((sink.0.len() as u64, &sink.0), (len, &frag), "{name}");
    }
}

/// A track, a respec or the extras after the first fragment: refused by name (the moov is out).
#[test]
fn streamfmp4_late_track_refused_by_name() {
    let v = video(60, 25, false);
    let mut f: MuxStream<V> = MuxStream::begin_fragmented(V(Vec::new()), FragRule::default()).unwrap();
    let i = f.track(v.spec.clone()).unwrap();
    for s in v.samples.iter().take(26).cloned() {
        f.push(i, s).unwrap();
    }
    assert_eq!(f.fragments(), 1);
    let late = f.track(audio(2, 10, true).spec).unwrap_err();
    assert!(late.contains("track 2 declared after the first fragment"), "{late}");
    assert!(f.respec(i, v.spec.clone()).unwrap_err().contains("restated after the first fragment"));
    assert!(f.extras_first(&Mp4Extras::default()).unwrap_err().contains("after the first fragment"));
    let changed = Mp4Extras { colour: vec![(1, colour())], ..Mp4Extras::default() };
    assert!(f.finish(&Mp4Options::default(), &changed).map(|_| ()).unwrap_err().contains("differ from those the moov carries"));
}

/// The hard cap: an IDR every 400 frames (16 s) is cut at 10 s on a non-sync frame. The reader reads across those
/// fragments (every sample the progressive file's), and the `mfra` lists only the fragments that hold a sync sample.
#[test]
fn streamfmp4_cap_cut_non_sync_reads_across() {
    let ts = vec![video(1000, 400, true), audio(2, 1000, true)];
    let (prog, frag) = both(&ts, &Mp4Extras::default(), FragRule::default());
    same(&prog, &frag);
    let d = Demuxer::open(frag.clone()).unwrap();
    let v: Vec<_> = d.track_samples(0).collect();
    let moofs: Vec<usize> = tops(&frag).iter().filter(|b| &b.1 == b"moof").map(|b| b.0).collect();
    let first_of: Vec<bool> = moofs.iter().map(|&m| v.iter().find(|s| s.offset as usize > m).unwrap().keyframe).collect();
    println!("cap: {} fragments, opening on a keyframe: {:?}", moofs.len(), first_of);
    // 0-10 s cap, 10-16 s cut at the IDR at 16 s, 16-26 cap, 26-32 IDR, 32-40 end.
    assert_eq!(first_of, vec![true, false, true, false, true]);
    let ix = Demuxer::open_indexed(frag).unwrap();
    assert!(ix.indexed());
    assert_eq!(ix.index().len(), 3, "the mfra: the fragments holding a sync sample");
}

/// The `mfra` (on by default) opens the file by its index; off, there is none.
#[test]
fn streamfmp4_mfra_opens_indexed() {
    let ts = vec![video(200, 25, true), audio(2, 200, true)];
    let (_, on) = both(&ts, &Mp4Extras::default(), FragRule::default());
    let (_, off) = both(&ts, &Mp4Extras::default(), FragRule { mfra: false, ..FragRule::default() });
    assert_eq!(tops(&on).last().unwrap().1, *b"mfra");
    assert!(tops(&off).iter().all(|b| &b.1 != b"mfra"));
    let ix = Demuxer::open_indexed(on).unwrap();
    assert!(ix.indexed());
    assert_eq!(ix.index().len(), 8);
    assert!(!Demuxer::open_indexed(off).unwrap().indexed());
}

/// The streamed fragmented bytes, measured at SR1404 (a change to the layout shows here first).
#[test]
fn streamfmp4_stream_bytes_pin() {
    let got: Vec<(&str, u64)> = shapes().into_iter().map(|(n, ts, x)| (n, fnv(&both(&ts, &x, FragRule::default()).1))).collect();
    for g in &got {
        println!("(\"{}\", {:#018x}),", g.0, g.1);
    }
    assert_eq!(got, STREAM_FMP4.to_vec());
}

const STREAM_FMP4: [(&str, u64); 5] = [("b_aac_extras", 0x1da6_819c_d36f_125c), ("no_b_pcm", 0x81a6_90bd_91e3_2332), ("video_only", 0xf3a5_510c_06bf_227d), ("aac_only", 0xfd35_4fd6_10cb_2117), ("pcm_only", 0x42a3_34f5_97ee_f864)];
