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

struct Nothing;
impl stria::nle::RenderSink for Nothing {
    fn frame(&mut self, _: i64, _: u32, _: u32, _: &[u8]) {}
    fn pcm(&mut self, _: i64, _: u32, _: u16, _: &[f32]) {}
}

/// The seat's Q3 condition: a read fault met while the reel states its picture times (`SourceIndex::picture_times`,
/// an `Option` the kernel's face implements too) is refused BY NAME and never read as "this reel has no pictures": the
/// grid is answered, the fault is kept on the reel, and a render of the reel refuses by the fault's words. The kit's
/// source fails ONE call, so a render that forgot the fault would play.
#[test]
fn a_picture_times_fault_is_refused_by_name_never_read_as_no_pictures() {
    use timeline_core::{Kind, SourceIndex, Timeline};
    // 250 pictures of the registry's own test pattern (every one decodes), a keyframe every 25
    let f = build::mp4(&[build::test_pattern_track(1, 64, 48, 25, 250, 25)], &Mp4Options::default());
    let build = |src: std::sync::Arc<Src>| {
        let mut tl = Timeline::new(25);
        let id = tl.add_source("A", 250);
        let mut s = stria::nle::Sources::new(&tl);
        s.add_at(id, src).expect("adds");
        let v = tl.add_track(Kind::Video);
        let tl = tl.lay_edit_list(v, id, &[], Timebase { num: 1, den: 25 }, 0).expect("lays");
        (tl, s, id)
    };
    let counted = Src::new(f.clone(), 32 * 1024);
    let (tl, s, id) = build(counted.clone());
    let times = s.picture_times(id, 0, 10_000_000_000).expect("an intact reel states its pictures");
    assert_eq!(times.len(), 250);
    stria::nle::render(&tl, 0..25, &s, &mut Nothing).expect("the intact reel renders");
    // the same reel, its source failing the first call after the open: the picture times' table read
    let n = {
        let c = Src::new(f.clone(), 32 * 1024);
        let _ = build(c.clone());
        c.calls()
    };
    let (tl, s, id) = build(Src::failing(f, 32 * 1024, n, false));
    assert_eq!(s.picture_times(id, 0, 10_000_000_000), None, "the grid, not an empty list of pictures");
    let e = stria::nle::render(&tl, 0..25, &s, &mut Nothing).err().map(|e| e.to_string());
    assert!(e.as_deref().is_some_and(|w| w.contains(&format!("gone at call {n}"))), "the render refuses by the fault's words: {e:?}");
}

/// The seat's condition on the Busy rule (SR1435: Busy is "ask again"): a table read that answers Busy is asked again, at
/// most `file_at::BUSY_RETRIES` more times; it never surfaces as a fault while an ask succeeds, and never loops past the
/// bound (then the Busy itself is the named refusal). Through Stria: a Busy met while a reel states its picture times
/// answers them, and keeps no fault.
#[test]
fn a_busy_table_read_is_asked_again_within_the_bound_never_a_fault() {
    use demux_core::{Error, ReadFault};
    use stria::file_at::BUSY_RETRIES;
    let busy = || Err::<u32, Error>(Error::Read(ReadFault::Busy("busy".into())));
    for k in [1, BUSY_RETRIES] {
        let mut calls = 0;
        let r = stria::nle::busy_again(|| {
            calls += 1;
            if calls <= k { busy() } else { Ok(7) }
        });
        assert_eq!((r.ok(), calls), (Some(7), k + 1), "{k} Busy answers then the read");
    }
    let mut calls = 0;
    let r = stria::nle::busy_again(|| {
        calls += 1;
        busy()
    });
    assert!(matches!(r, Err(Error::Read(ReadFault::Busy(_)))), "past the bound the Busy is the refusal");
    assert_eq!(calls, BUSY_RETRIES + 1, "asked once and BUSY_RETRIES times again, never more");
    // through Stria: the reel's picture times over a source Busy once right after the open
    use timeline_core::{Kind, SourceIndex, Timeline};
    let f = build::mp4(&[build::test_pattern_track(1, 64, 48, 25, 250, 25)], &Mp4Options::default());
    let open = |src: std::sync::Arc<Src>| {
        let mut tl = Timeline::new(25);
        let id = tl.add_source("A", 250);
        let mut s = stria::nle::Sources::new(&tl);
        s.add_at(id, src).expect("adds");
        let v = tl.add_track(Kind::Video);
        (tl.lay_edit_list(v, id, &[], Timebase { num: 1, den: 25 }, 0).expect("lays"), s, id)
    };
    let c = Src::new(f.clone(), 32 * 1024);
    let _ = open(c.clone());
    let n = c.calls();
    let (tl, s, id) = open(Src::failing(f, 32 * 1024, n, true));
    assert_eq!(s.picture_times(id, 0, 10_000_000_000).map(|t| t.len()), Some(250), "a Busy is asked again: the times");
    stria::nle::render(&tl, 0..25, &s, &mut Nothing).expect("no fault kept: the reel renders");
}
