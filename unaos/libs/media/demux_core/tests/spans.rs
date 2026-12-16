// SPDX-License-Identifier: LGPL-3.0-or-later
//! DEMUX-READ-SPANS (LEDGER SR1423-SR1425): the equivalence proof. Every container fixture in the tree, opened over its
//! bytes and over a source that never offers them as one slice, answers the same: the tracks, the table, the index, the
//! edit lists, the survey, the editor's reads and every span window — with reads of any length (1 byte, 32 KiB) — and a
//! fault at any call refuses the whole operation, by name, nothing partially returned as whole.

mod spans_src;

use demux_core::build::{self, Mp4Extras, Mp4Options};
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

/// Every fixture this commit's reader walks over a source.
fn fixtures() -> Vec<(String, Vec<u8>)> {
    mp4_fixtures()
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
            let want = answer(&open_src(k, clean.clone()));
            let calls = clean.calls();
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
    let r = Demuxer::open_at(Src::new(f.clone(), 32 * 1024), demux_core::OpenOptions { head_max: 1024 });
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
