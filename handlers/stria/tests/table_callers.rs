// SPDX-License-Identifier: GPL-3.0-or-later
//! TABLE-CALLERS (LEDGER SR1508): Stria's readers of a sample table on a PAGED open (demux_core
//! `OpenOptions::paged_table`, whose `track_samples` is EMPTY): a read fault is carried by name, never read as an empty
//! table. The seat's conditions: a table fault is not shown as a rate (Q2); a damaged file's set index is a named refusal,
//! no longer an index built without the keyframes that did not read.

use demux_core::build::{self, Mp4Options};
use demux_core::testkit::Src;
use demux_core::{Demuxer, OpenOptions, Timebase, TrackKind};

fn paged() -> OpenOptions {
    OpenOptions { paged_table: true, ..OpenOptions::default() }
}

/// An AAC track that states no average rate (so the rule reads its sizes), sizes varied (a paged `stsz`).
fn aac_film() -> Vec<u8> {
    let spec = build::mp4a_spec(1, 48_000, 2, &[0x11, 0x90], 400, 0);
    let samples = (0..4000u64).map(|k| build::mp4a_sample(k, vec![0u8; 100 + (k % 7) as usize * 40])).collect();
    build::mp4(&[build::MediaTrack { spec, samples }], &Mp4Options::default())
}

/// How many calls the paged open of `f` makes (its next call is the first read after the open).
fn open_calls(f: &[u8]) -> u64 {
    let s = Src::new(f.to_vec(), 32 * 1024);
    let d = Demuxer::open_at(s.clone(), paged()).unwrap();
    assert!(d.paged());
    s.calls()
}

#[test]
fn a_table_fault_shows_a_question_mark_never_a_rate() {
    let f = aac_film();
    let whole = Demuxer::open(f.clone()).unwrap();
    let t = whole.tracks().iter().find(|t| t.kind == TrackKind::Audio).unwrap().clone();
    let want = stria::media::track_audio_bitrate(&t, Some(&whole));
    assert!(want.starts_with('~') && want.ends_with(" kb/s"), "the measured rate over the whole table: {want}");
    // paged, no fault: the same words
    let p = Demuxer::open_at(Src::new(f.clone(), 32 * 1024), paged()).unwrap();
    assert!(p.paged() && p.samples().is_empty());
    assert_eq!(stria::media::track_audio_bitrate(&t, Some(&p)), want, "paged == whole");
    // paged, the first read after the open fails (the sizes' page): `?`, the refusal by its words, never 0 or a rate
    let n = open_calls(&f);
    let d = Demuxer::open_at(Src::failing(f.clone(), 32 * 1024, n, false), paged()).unwrap();
    assert_eq!(stria::media::track_audio_bitrate(&t, Some(&d)), stria::media::UNREAD_RATE);
    let d = Demuxer::open_at(Src::failing(f, 32 * 1024, n, false), paged()).unwrap();
    let e = stria::media::track_audio_bitrate_read(&t, Some(&d)).unwrap_err().to_string();
    assert!(!e.is_empty() && !e.contains("kb/s"), "named: {e}");
}

/// An H.264 track whose every keyframe carries its parameter sets in band (SPS + PPS ahead of the slice).
fn h264_film() -> Vec<u8> {
    let tb = Timebase { num: 1, den: 25 };
    let sps = [0x67u8, 0x64, 0x00, 0x1f, 0xac, 0xd9, 0x40, 0x50, 0x05, 0xbb, 0x01, 0x10];
    let pps = [0x68u8, 0xeb, 0xe3, 0xcb, 0x22, 0xc0];
    let nal = |b: &[u8]| {
        let mut v = (b.len() as u32).to_be_bytes().to_vec();
        v.extend_from_slice(b);
        v
    };
    let units = (0..250i64).map(move |k| {
        let key = k % 25 == 0;
        let mut u = Vec::new();
        if key {
            u.extend(nal(&sps));
            u.extend(nal(&pps));
        }
        u.extend(nal(&[if key { 0x65 } else { 0x41 }, 0x88, 0x84, 0x00, 0x10]));
        u.extend(std::iter::repeat_n(0u8, 600));
        (key, u, k, k)
    });
    let mut avcc = vec![1, 0x64, 0x00, 0x1f, 0xff, 0xe1];
    avcc.extend((sps.len() as u16).to_be_bytes());
    avcc.extend(sps);
    avcc.extend([1]);
    avcc.extend((pps.len() as u16).to_be_bytes());
    avcc.extend(pps);
    let video = build::coded_video_track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), avcc, 320, 240, tb), tb, units);
    build::mp4(&[video], &Mp4Options::default())
}

/// Old -> new (the seat's condition): before SR1508 `SetIndex::of` read each keyframe through `try_packet_at` and a fault
/// gave "no sets from it", the index built without them; a run's reseed then replayed the wrong sets. Now the fault is the
/// index's refusal, by its words, on a whole open and on a paged one.
#[test]
fn a_damaged_file_s_set_index_is_a_named_refusal() {
    let f = h264_film();
    let whole = Demuxer::open(f.clone()).unwrap();
    let track = whole.video_track().unwrap().clone();
    assert!(stria::decode_swap::SetIndex::of(&track, &whole).is_ok(), "the intact film indexes");
    for opts in [OpenOptions { paged_table: false, ..OpenOptions::default() }, paged()] {
        // the same film over a source that faults once the open is done: a keyframe's (or a table page's) read fails
        let s = Src::new(f.clone(), 32 * 1024);
        let d = Demuxer::open_at(s.clone(), opts).unwrap();
        let n = s.calls();
        drop(d);
        let d = Demuxer::open_at(Src::failing(f.clone(), 32 * 1024, n, false), opts).unwrap();
        let track = d.video_track().unwrap().clone();
        let e = stria::decode_swap::SetIndex::of(&track, &d).err().map(|e| e.to_string());
        assert!(e.as_deref().is_some_and(|w| !w.is_empty()), "paged={}: a named refusal, got {e:?}", d.paged());
    }
    // a truncated vector: the file cut inside its last GOP; its keyframes past the cut are refused by name
    let cut = f.len() * 19 / 20;
    // paged: its open checks the last chunk against the length and refuses by name
    let e = Demuxer::open_at(Src::new(f[..cut].to_vec(), 32 * 1024), paged()).err().map(|e| e.to_string());
    assert!(e.as_deref().is_some_and(|w| w.contains("past the end")), "the paged open refuses a truncated film: {e:?}");
    // the whole table refuses it at open too: a film cut AT REST never reaches the set index; one cut (or rewritten) UNDER
    // the open is the source faulting after it, the loop above
    let whole = OpenOptions { paged_table: false, ..OpenOptions::default() };
    let e = Demuxer::open_at(Src::new(f[..cut].to_vec(), 32 * 1024), whole).err().map(|e| e.to_string());
    assert!(e.as_deref().is_some_and(|w| !w.is_empty()), "the whole open refuses a truncated film by name: {e:?}");
}
