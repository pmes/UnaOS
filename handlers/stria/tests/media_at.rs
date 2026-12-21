// SPDX-License-Identifier: LGPL-3.0-or-later
//! NLE-FROM-MEDIA-AT (LEDGER SR1529): a media file given to the editor CLI as its EDL opens through its source
//! (`Sources::from_media_at`, the reels' own door) instead of being read whole (`Sources::from_media` over bytes). The
//! two doors give the same timeline, the same schedule and the same exported bytes on an MP4 (with `chpl` chapters), a
//! Matroska with Cues, a Matroska without Cues (with Chapters), a WAV and a bare ADTS file; demux_core's `chapters_at`
//! answers a read fault as the fault (never "no chapters") and a Busy asked again; and the held bytes are measured on
//! the 2-hour testkit film through both doors (a counting allocator of this binary, counted per thread).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use gneiss_pal::dsp::demux::build::{self, Container, MkvOptions, Mp4Extras, Mp4Options};
use gneiss_pal::dsp::demux::{Error, ReadAt, ReadFault, facts};
use stria::nle::Sources;
use stria::nle_export::{AudioOut, RawSequence, export};
use timeline_core::schedule::schedule;

struct Count;
thread_local! {
    static NOW: Cell<usize> = const { Cell::new(1 << 40) };
    static PEAK: Cell<usize> = const { Cell::new(1 << 40) };
}
fn add(n: usize) {
    let _ = NOW.try_with(|c| {
        c.set(c.get().wrapping_add(n));
        let _ = PEAK.try_with(|p| p.set(p.get().max(c.get())));
    });
}
fn sub(n: usize) {
    let _ = NOW.try_with(|c| c.set(c.get().wrapping_sub(n)));
}
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        add(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        sub(l.size());
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        add(n);
        let r = unsafe { System.realloc(p, l, n) };
        sub(l.size());
        r
    }
}
#[global_allocator]
static A: Count = Count;
fn now() -> usize {
    NOW.with(|c| c.get())
}
fn mark() -> usize {
    let n = now();
    PEAK.with(|p| p.set(n));
    n
}

fn tone(n: usize) -> Vec<i16> {
    (0..n).map(|i| ((i as f64 * 0.02).sin() * 9000.0) as i16).collect()
}
fn tracks() -> Vec<build::MediaTrack> {
    vec![build::test_pattern_track(1, 64, 48, 25, 50, 10), build::pcm16_track(2, 48_000, 1, &tone(96_000), 960)]
}
fn chapters() -> Vec<(i64, String, Option<i64>)> {
    vec![(0, String::from("Intro"), None), (800_000_000, String::from("Act 1"), Some(1_600_000_000))]
}
fn wav() -> Vec<u8> {
    let frames = 44_100usize;
    let mut w = stria::nle_export::wav_header(44_100, 2, frames as u64).to_vec();
    for i in 0..frames {
        for c in 0..2 {
            w.extend_from_slice(&((((i * (3 + c)) as f64 * 0.01).sin() * 15000.0) as i16).to_le_bytes());
        }
    }
    w
}
fn adts() -> Vec<u8> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../unaos/libs/media/audio_core/tests/data/aac/a01.aac");
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The five shapes the condition names: (name, file). The cue-less Matroska twice: the pattern video (the one-shot
/// writer, no Cues) and a sound-only file carrying Chapters (`build::mux`, which writes avc1 / sowt / mp4a only).
fn fixtures() -> Vec<(&'static str, Vec<u8>)> {
    let x = Mp4Extras { chapters: chapters(), ..Mp4Extras::default() };
    vec![
        ("mp4 with chpl chapters", build::mp4_with(&tracks(), &Mp4Options::default(), &x)),
        ("matroska with Cues", build::mkv(&tracks(), &MkvOptions { cues: true, ..MkvOptions::default() })),
        ("matroska without Cues, with Chapters", build::mux(&[build::pcm16_track(1, 48_000, 1, &tone(96_000), 960)], Container::Mkv, &x).unwrap()),
        ("matroska without Cues (pattern video)", build::mkv(&tracks(), &MkvOptions::default())),
        ("wav stereo 44.1k", wav()),
        ("bare adts a01.aac", adts()),
    ]
}

/// An MP4 whose moov (12,000 avc1 frames of varying size: an stsz of about 48 KB) is larger than one read window, with
/// the two `chpl` chapters: the moov's own region read reaches the source (and its fault).
fn big_moov() -> Vec<u8> {
    let tb = gneiss_pal::dsp::demux::Timebase { num: 1, den: 25 };
    let units = (0..12_000).map(|k| (k % 25 == 0, vec![k as u8; 40 + k % 30], k as i64, k as i64));
    let v = build::coded_video_track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28], 64, 48, tb), tb, units);
    build::mp4_with(&[v], &Mp4Options::default(), &Mp4Extras { chapters: chapters(), ..Mp4Extras::default() })
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("media_at").join(name.replace(' ', "_"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Every file an export wrote, by name, with its bytes.
fn files(d: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<_> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap()).map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())).collect();
    v.sort();
    v
}

/// The path door and the bytes door: one timeline, one schedule, one export, byte for byte.
#[test]
fn a_media_edl_through_its_source_is_the_bytes_door_exactly() {
    for (name, f) in fixtures() {
        let path = dir(&format!("{name}-file")).join("in.media");
        std::fs::write(&path, &f).unwrap();
        let (tl_b, src_b) = Sources::from_media("AX", &f, 25).unwrap().unwrap_or_else(|| panic!("{name}: media over bytes"));
        let src = stria::file_at::open(&path).unwrap();
        let (tl_p, src_p) = Sources::from_media_at("AX", src, 25).unwrap().unwrap_or_else(|| panic!("{name}: media over its source"));
        assert_eq!(tl_p, tl_b, "{name}: the timeline (clips, edit list, chapters as markers)");
        let range = 0..tl_b.end();
        assert!(range.end > 0, "{name}: something to schedule");
        let (sb, sp) = (schedule(&tl_b, range.clone(), &src_b).unwrap(), schedule(&tl_p, range.clone(), &src_p).unwrap());
        assert_eq!(format!("{sp:?}"), format!("{sb:?}"), "{name}: the schedule");
        let (db, dp) = (dir(&format!("{name}-bytes")), dir(&format!("{name}-path")));
        let rb = export(&tl_b, range.clone(), &src_b, &db, Box::new(RawSequence), AudioOut::Wav).unwrap();
        let rp = export(&tl_p, range.clone(), &src_p, &dp, Box::new(RawSequence), AudioOut::Wav).unwrap();
        assert_eq!(format!("{rp:?}"), format!("{rb:?}"), "{name}: the export's report");
        let (fb, fp) = (files(&db), files(&dp));
        assert!(!fb.is_empty(), "{name}: the export wrote files");
        assert!(fp == fb, "{name}: the exported files, byte for byte");
        println!("MEDIA-AT {name}: {} B, {} steps, {} files exported, equal through both doors; markers {}", f.len(), sb.len(), fb.len(), tl_b.markers.len());
    }
}

/// Not media by its head: nothing laid, the face reads it as an EDL.
#[test]
fn an_edl_is_not_media_by_its_head() {
    assert!(Sources::from_media_at("AX", Arc::new(b"TITLE: x\n".to_vec()), 25).unwrap().is_none());
}

/// A source that answers `fault` at call `at` (and every later call when `sticky`).
struct Faulty {
    b: Vec<u8>,
    at: u64,
    busy: bool,
    calls: AtomicU64,
}
impl ReadAt for Faulty {
    fn len(&self) -> u64 {
        self.b.len() as u64
    }
    fn read_at(&self, o: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let k = self.calls.fetch_add(1, Relaxed);
        if k == self.at {
            return Err(if self.busy { ReadFault::Busy(format!("busy at {k}")) } else { ReadFault::Gone(format!("gone at {k}")) });
        }
        let n = buf.len().min(4096).min(self.b.len().saturating_sub(o as usize));
        buf[..n].copy_from_slice(&self.b[o as usize..o as usize + n]);
        Ok(n)
    }
}

/// The seat's condition (2): a read fault in `chapters_at` is carried and named (never read as "no chapters"), and a
/// Busy is asked again (stria's `busy_again`, BUSY_RETRIES): every call of the walk faulted in turn.
#[test]
fn a_chapters_read_fault_is_the_answer_and_busy_is_asked_again() {
    let mut cases: Vec<(&'static str, Vec<u8>)> = fixtures().into_iter().take(4).collect();
    cases.push(("mp4 with chpl, its moov past one window", big_moov()));
    for (name, f) in cases {
        let want = facts::chapters_of(&f);
        assert_eq!(want.len(), if name.contains("chpl") || name.contains("Chapters") { 2 } else { 0 }, "{name}: the chapters written");
        let clean = Faulty { b: f.clone(), at: u64::MAX, busy: false, calls: AtomicU64::new(0) };
        // CHAPTERS-AT-SCAN (SR1546): the cue-less pattern video (no SeekHead, no Cues) answers "not yet" at its first Cluster
        let answer = facts::chapters_at(&clean, None).unwrap();
        assert!(matches!(answer, facts::Chapters::NotYet { .. }) == name.contains("pattern video"), "{name}: not yet only there");
        if !name.contains("pattern video") {
            assert_eq!(answer, facts::Chapters::Read(want.clone()), "{name}: over a source, the bytes' chapters");
        }
        let calls = clean.calls.load(Relaxed);
        for k in 0..calls {
            let gone = Faulty { b: f.clone(), at: k, busy: false, calls: AtomicU64::new(0) };
            match facts::chapters_at(&gone, None) {
                Err(Error::Read(ReadFault::Gone(m))) => assert_eq!(m, format!("gone at {k}"), "{name}: the fault by name"),
                r => panic!("{name} call {k} of {calls}: a fault must be the answer, got {r:?}"),
            }
            let busy = Faulty { b: f.clone(), at: k, busy: true, calls: AtomicU64::new(0) };
            assert_eq!(stria::nle::busy_again(|| facts::chapters_at(&busy, None)).unwrap(), answer, "{name} call {k}: Busy asked again");
        }
        println!("MEDIA-AT chapters {name}: {} chapters in {calls} calls; each call faulted: named; each call Busy: asked again", want.len());
    }
}

/// The seat's condition (4): what the editor CLI holds after it laid a media EDL, the 2-hour testkit film (180,000
/// avc1 frames, 337,500 AAC units, generated), through the old door (the file read whole, `from_media` over it) and the
/// new one (`from_media_at` over its source). Held = live bytes after the open with its result alive and the read
/// bytes dropped (as `load` returns); peak = the most during it.
#[test]
fn a_two_hour_film_as_the_edl_held_before_and_after() {
    use demux_core::testkit::film;
    let src = film(false);
    let len = src.len();
    let base = mark();
    let before = {
        let mut bytes = vec![0u8; len as usize];
        stria::file_at::read_exact(&*src, 0, &mut bytes).unwrap();
        let opened = Sources::from_media("AX", &bytes, 25).unwrap().unwrap();
        drop(bytes);
        opened
    };
    let (held_b, peak_b) = (now() - base, PEAK.with(|p| p.get()) - base);
    drop(before);
    let src = film(false);
    let base = mark();
    let (c0, r0) = src.at();
    let after = Sources::from_media_at("AX", src.clone(), 25).unwrap().unwrap();
    let (held_a, peak_a) = (now() - base, PEAK.with(|p| p.get()) - base);
    let (c1, r1) = src.at();
    println!("MEDIA-AT 2-hour film {len} B: before (read whole, from_media) held {held_b} B peak {peak_b} B; after (from_media_at) held {held_a} B peak {peak_a} B, {} calls {} B read", c1 - c0, r1 - r0);
    assert_eq!(after.0.tracks.len(), 2, "both streams laid");
    assert!(held_b as u64 > len, "before: the file is held ({held_b} B for a {len} B file)");
    assert!((held_a as u64) < len / 100, "after: {held_a} B held for a {len} B file");
}

// ---- CHAPTERS-AT-SCAN (LEDGER SR1546): chapters read only where they can lie (named tail block) ----

/// A source that counts the calls and bytes a reader asks of it.
struct Counted<'a> {
    inner: &'a dyn ReadAt,
    calls: AtomicU64,
    bytes: AtomicU64,
}
impl ReadAt for Counted<'_> {
    fn len(&self) -> u64 {
        self.inner.len()
    }
    fn read_at(&self, o: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let n = self.inner.read_at(o, buf)?;
        self.calls.fetch_add(1, Relaxed);
        self.bytes.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}
fn counted(src: &dyn ReadAt) -> Counted<'_> {
    Counted { inner: src, calls: AtomicU64::new(0), bytes: AtomicU64::new(0) }
}

/// The Chapters element of `file` (its bytes as written).
fn chapters_element(file: &[u8]) -> Vec<u8> {
    let at = file.windows(4).position(|w| w == [0x10, 0x43, 0xA7, 0x70]).expect("a Chapters element");
    let first = file[at + 4];
    let n = first.leading_zeros() as usize + 1;
    let mut size = (first as u64) & (0xFF >> n);
    for b in &file[at + 5..at + 4 + n] {
        size = size << 8 | *b as u64;
    }
    file[at..at + 4 + n + size as usize].to_vec()
}

/// A Matroska (Segment of unknown size, `cues` or none) with the two chapters written AFTER its Clusters.
fn chapters_after_clusters(cues: bool) -> Vec<u8> {
    let x = Mp4Extras { chapters: chapters(), ..Mp4Extras::default() };
    let with = build::mux(&[build::pcm16_track(1, 48_000, 1, &tone(96_000), 960)], Container::Mkv, &x).unwrap();
    let mut f = build::mkv(&tracks(), &MkvOptions { cues, unknown_size_segment: true, ..MkvOptions::default() });
    f.extend_from_slice(&chapters_element(&with));
    f
}

/// SR1546: `chapters_at` over the six files of SR1529's equality test answers the chapters it answered before (the
/// bytes' chapters; the cue-less pattern video, no SeekHead and no Cues, "not yet" where it said none), in the calls
/// and bytes pinned; over the 2-hour cue-less WebM it stops at the first Cluster (was 7,200 calls, 3,718,656 B). Chapters
/// after the Clusters: "not yet" with neither Cues nor a walk; read where the Cues' last Cluster or the walk record
/// (`Demuxer::walked_past`) says the Clusters end.
#[test]
fn chapters_at_reads_only_where_chapters_can_lie() {
    use facts::Chapters::{NotYet, Read};
    // (name, calls, bytes) at 42323701e: mp4 1 / 32,768; mkv with Cues 6 / 163,921; mkv with Chapters 1 / 32,768;
    // pattern video 5 / 163,840; wav 1 / 32,768; adts 1 / 13,292.
    let pins: Vec<(u64, u64)> = vec![(1, 32_768), (4, 33_442), (1, 32_768), (1, 32_768), (1, 32_768), (1, 13_292)];
    let mut seen = Vec::new();
    for (name, f) in fixtures() {
        let c = counted(&f);
        let got = facts::chapters_at(&c, None).unwrap();
        let (n, b) = (c.calls.load(Relaxed), c.bytes.load(Relaxed));
        println!("CHAPTERS-AT {name}: {} B, {got:?}, {n} calls, {b} B read", f.len());
        match got {
            Read(v) => assert_eq!(v, facts::chapters_of(&f), "{name}: the bytes' chapters"),
            NotYet { .. } => assert!(name.contains("pattern video") && facts::chapters_of(&f).is_empty(), "{name}: not yet only where none were found"),
        }
        seen.push((n, b));
    }
    assert_eq!(seen, pins, "the six files: the calls and bytes pinned");
    let film = demux_core::testkit::Webm::new(8);
    let c = counted(&*film);
    let got = facts::chapters_at(&c, None).unwrap();
    let (n, b) = (c.calls.load(Relaxed), c.bytes.load(Relaxed));
    println!("CHAPTERS-AT 2-hour cue-less WebM: {} B, {got:?}, {n} calls, {b} B read (was 7,200 calls, 3,718,656 B)", film.len());
    assert_eq!(got, NotYet { from: film.head.len() as u64 }, "the 2-hour film: not yet, at its first Cluster");
    assert_eq!((n, b), (1, 32_768), "the 2-hour film: the head only");
    // the two MP4 2-hour films: the top level walked to the moov only
    let frag = demux_core::testkit::Fmp4::new(8);
    let prog = demux_core::testkit::film(false);
    for (what, src, pin) in [("fragmented (mfra)", &*frag as &dyn ReadAt, (1, 32_768)), ("progressive, moov last", &*prog as &dyn ReadAt, (130, 4_203_101))] {
        let c = counted(src);
        let got = facts::chapters_at(&c, None).unwrap();
        println!("CHAPTERS-AT 2-hour MP4 {what}: {} B, {got:?}, {} calls, {} B read", src.len(), c.calls.load(Relaxed), c.bytes.load(Relaxed));
        assert_eq!(got, Read(Vec::new()), "{what}: no chapters");
        assert_eq!((c.calls.load(Relaxed), c.bytes.load(Relaxed)), pin, "{what}: the calls and bytes pinned");
    }

    for cues in [false, true] {
        let f = chapters_after_clusters(cues);
        assert_eq!(facts::chapters_of(&f), chapters(), "bytes in hand: every Cluster walked, the chapters after them");
        let got = facts::chapters_at(&f, None).unwrap();
        println!("CHAPTERS-AT chapters after the Clusters, cues {cues}: {got:?}");
        if cues {
            assert_eq!(got, Read(chapters()), "the Cues' last Cluster says where the Clusters end");
            continue;
        }
        let NotYet { from } = got else { panic!("no Cues, no walk: not yet, never none; got {got:?}") };
        let src: Arc<dyn ReadAt> = Arc::new(f.clone());
        let mut d = gneiss_pal::dsp::demux::Demuxer::open_indexed_at(src, gneiss_pal::dsp::demux::OpenOptions { cueless_lazy: true, ..Default::default() }).unwrap();
        assert_eq!(d.walked_past(), None, "the walk has not reached the Segment's end");
        while d.walk(i64::MAX, 4).unwrap() != gneiss_pal::dsp::demux::walk::Walked::Whole {}
        let past = d.walked_past().expect("walked to the end");
        assert!(past > from, "the Clusters end past the first");
        assert_eq!(facts::chapters_at(&f, Some(past)).unwrap(), Read(chapters()), "the walk record says where the Clusters end");
    }
}

// ---- CHAPTERS-AFTER-WALK (LEDGER SR1556): a "not yet" reel's chapters laid once its walk reaches the end (named tail block) ----

/// A source over bytes that counts its calls and, once `armed`, faults every read below `head_end` (the first Cluster's
/// offset): the walk reads only Clusters, `chapters_at` starts at the file's head.
struct Tally {
    b: Vec<u8>,
    calls: Arc<AtomicU64>,
    armed: Arc<std::sync::atomic::AtomicBool>,
    head_end: u64,
}
impl ReadAt for Tally {
    fn len(&self) -> u64 {
        self.b.len() as u64
    }
    fn read_at(&self, o: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        self.calls.fetch_add(1, Relaxed);
        if self.armed.load(Relaxed) && o < self.head_end {
            return Err(ReadFault::Gone(format!("gone at {o}")));
        }
        let n = buf.len().min(self.b.len().saturating_sub(o as usize));
        buf[..n].copy_from_slice(&self.b[o as usize..o as usize + n]);
        Ok(n)
    }
}
fn tally(b: &[u8], head_end: u64) -> (Arc<dyn ReadAt>, Arc<AtomicU64>, Arc<std::sync::atomic::AtomicBool>) {
    let (calls, armed) = (Arc::new(AtomicU64::new(0)), Arc::new(std::sync::atomic::AtomicBool::new(false)));
    (Arc::new(Tally { b: b.to_vec(), calls: calls.clone(), armed: armed.clone(), head_end }), calls, armed)
}

/// The markers as a person sees them: (tick, name, len), in order.
fn markers(tl: &timeline_core::Timeline) -> Vec<(i64, String, i64)> {
    tl.markers.iter().map(|m| (m.at, m.name.clone(), m.len)).collect()
}

/// SR1556: a cue-less Matroska with its Chapters after its Clusters opens with no markers and nothing claimed ("not
/// yet"); the editor's walk ticks lay them when the walk reaches the end: the SAME markers (ticks, names, order, ranged
/// lengths) and the same timeline as the Cues open of the same media, which reads them at once. `chapters_at` is asked
/// ONCE, at that tick (0 asks before it; 1 after it and after 20 more ticks, which read nothing more). Laying twice is
/// the same timeline.
#[test]
fn chapters_after_the_clusters_are_laid_once_the_walk_ends_as_the_cues_open_lays_them() {
    use stria::nle::{Walking, FACE_WALK_LOADS};
    let (with_cues, f) = (chapters_after_clusters(true), chapters_after_clusters(false));
    let (tl_c, src_c) = Sources::from_media_at("AX", Arc::new(with_cues), 25).unwrap().unwrap();
    assert_eq!(markers(&tl_c), vec![(0, "Intro".into(), 0), (20, "Act 1".into(), 20)], "the Cues open: the two chapters at once");
    assert!(!src_c.chapters_waiting() && src_c.with_walked_chapters(&tl_c).unwrap() == tl_c, "the Cues open waits for nothing");

    let (src, calls, _) = tally(&f, 0);
    let (tl, s) = Sources::from_media_at("AX", src, 25).unwrap().unwrap();
    assert!(tl.markers.is_empty(), "not yet: no markers laid at the open");
    assert!(s.chapters_waiting(), "the reel's chapters wait for its walk");
    let mut ticks = 0;
    loop {
        assert_eq!(s.with_walked_chapters(&tl).unwrap(), tl, "tick {ticks}: nothing laid before the walk ends");
        assert_eq!(s.chapter_asks(), 0, "tick {ticks}: not asked before the walk ends");
        ticks += 1;
        let w = s.walk_tick(&tl, 1); // one Cluster a tick: the ask's moment is seen among several ticks
        if w == Walking::Done {
            break;
        }
        assert!(matches!(w, Walking::Walking { .. }), "tick {ticks}: {w:?}");
        assert!(ticks < 100, "the walk ends");
    }
    assert_eq!(s.chapter_asks(), 1, "asked once, at the tick the walk reached the end");
    let n = calls.load(Relaxed);
    for _ in 0..20 {
        assert_eq!(s.walk_tick(&tl, FACE_WALK_LOADS), Walking::Done);
    }
    assert_eq!((s.chapter_asks(), calls.load(Relaxed)), (1, n), "20 more ticks: no second ask, no read");
    assert!(!s.chapters_waiting(), "answered");
    let laid = s.with_walked_chapters(&tl).unwrap();
    assert_eq!(markers(&laid), markers(&tl_c), "the Cues open's markers: ticks, names, order, lengths");
    assert_eq!(laid, tl_c, "the Cues open's timeline");
    assert_eq!(s.with_walked_chapters(&laid).unwrap(), laid, "laid twice: the same");
    println!("CHAPTERS-AFTER-WALK {} B: {ticks} ticks of 1 Cluster to the end, 1 ask, markers {:?}; 20 more ticks: 0 reads", f.len(), markers(&laid));
}

/// SR1556: the export of the cue-less media walks first, then takes its chapters: the exported file is the Cues open's
/// export byte for byte (the chapters in it), and the editor CLI's sidecar text names them.
#[test]
fn an_export_of_the_cue_less_media_carries_the_chapters_its_walk_found() {
    use stria::nle_export::{export_as, Container, H264Encoder};
    let (tl_c, src_c) = Sources::from_media_at("AX", Arc::new(chapters_after_clusters(true)), 25).unwrap().unwrap();
    let (tl, s) = Sources::from_media_at("AX", Arc::new(chapters_after_clusters(false)), 25).unwrap().unwrap();
    let (dc, dl) = (dir("sr1556-export-cues"), dir("sr1556-export-cueless"));
    export_as(&tl_c, 0..tl_c.end(), &src_c, &dc, Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mp4).unwrap();
    export_as(&tl, 0..tl.end(), &s, &dl, Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mp4).unwrap();
    let (fc, fl) = (files(&dc), files(&dl));
    assert!(fl == fc, "the exported files, byte for byte");
    let mp4 = &fl.iter().find(|x| x.0.ends_with(".mp4")).expect("an mp4").1;
    let back: Vec<String> = facts::chapters_of(mp4).into_iter().map(|c| c.1).collect();
    assert_eq!(back, vec!["Intro", "Act 1"], "the chapters in the exported file");
    assert_eq!(s.chapter_asks(), 1, "the export's walk asked once");
    assert_eq!(s.with_walked_chapters(&tl).unwrap().chapters(0..tl.end()), tl_c.chapters(0..tl_c.end()), "the CLI's sidecar text");
    println!("CHAPTERS-AFTER-WALK export: {} files equal to the Cues open's, chapters {back:?}", fl.len());
}

/// SR1556: a document saved before the walk ended holds the clips and NO markers (none were laid: the EDL has no marker
/// line); reopened as that EDL it has none either (an EDL's markers are its own lines). Reopening the MEDIA lays the
/// Cues open's markers once its walk ends.
#[test]
fn a_document_saved_before_the_walk_ended_holds_no_markers_and_the_media_reopened_lays_them() {
    let (tl_c, _) = Sources::from_media_at("AX", Arc::new(chapters_after_clusters(true)), 25).unwrap().unwrap();
    let f = chapters_after_clusters(false);
    let (tl, _s) = Sources::from_media_at("AX", Arc::new(f.clone()), 25).unwrap().unwrap();
    let saved = timeline_core::edl::write(&tl, "AX").unwrap();
    let back = timeline_core::edl::parse(&saved, 25).unwrap();
    assert!(back.markers.is_empty(), "the saved document: no markers");
    assert_eq!(back.tracks.iter().map(|t| t.clips.len()).sum::<usize>(), tl.tracks.iter().map(|t| t.clips.len()).sum::<usize>(), "the saved document: the clips");
    let (tl2, s2) = Sources::from_media_at("AX", Arc::new(f), 25).unwrap().unwrap();
    let range = 0..tl2.end();
    assert!(s2.walk_range(&tl2, &range, &mut |_| false).unwrap(), "walked");
    assert_eq!(markers(&s2.with_walked_chapters(&tl2).unwrap()), markers(&tl_c), "the media reopened and walked: the Cues open's markers");
    println!("CHAPTERS-AFTER-WALK saved early: {} B of EDL, 0 markers; the media reopened and walked: {:?}", saved.len(), markers(&tl_c));
}

/// SR1556: a read fault when the chapters are asked after the walk is named where the file's other faults go: the lay
/// refuses with the fault's words (never "no chapters"), and an export refuses by them before any file.
#[test]
fn a_read_fault_at_the_late_ask_is_named_never_no_chapters() {
    use stria::nle_export::{export_as, Container, H264Encoder};
    let f = chapters_after_clusters(false);
    let facts::Chapters::NotYet { from } = facts::chapters_at(&f, None).unwrap() else { panic!("not yet") };
    let (src, _, armed) = tally(&f, from);
    let (tl, s) = Sources::from_media_at("AX", src, 25).unwrap().unwrap();
    armed.store(true, Relaxed); // after the open: the head reads fault from here on
    let d = dir("sr1556-fault");
    let e = export_as(&tl, 0..tl.end(), &s, &d, Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mp4).expect_err("refused");
    let words = e.to_string();
    assert!(words.contains("gone at"), "the export refuses by the fault's words: {words}");
    assert!(files(&d).is_empty(), "no file written");
    assert_eq!(s.chapter_asks(), 1);
    let lay = s.with_walked_chapters(&tl).expect_err("the lay refuses");
    assert!(lay.to_string().contains("gone at"), "named: {lay}");
    println!("CHAPTERS-AFTER-WALK fault: export refused '{words}', lay refused '{lay}'");
}
