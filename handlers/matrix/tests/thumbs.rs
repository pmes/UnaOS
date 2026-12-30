// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AMBERTHUMBS (LEDGER SR1485; Peter, R144: "images could show thumbnails or maybe better everything hovered over
//! could have something pop up to give user context"): the host's answer to the by-size view's preview hook. One
//! worker over thumb_core, the one checked open, the host's deadline, a memory-only cache; the face never waits. Real
//! files in a temporary folder; the film and the sound are the tree's committed vectors.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

use matrix::thumbs::{Config, Refused, Thumbs, metered, open_checked, open_regular};
use matrix::usage::UsageView;
use thumb_core::{Caps, ReadAt, ReadFault};
use usage_core::card::{Ask, Preview, PreviewKind, Previews};
use usage_core::face::{Input, Target};
use usage_core::model::Config as UsageConfig;

fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(rel)
}

fn ask(path: &str, kind: PreviewKind, w: u32, h: u32) -> Ask {
    Ask { path: path.into(), kind, max_w: w, max_h: h, max_bytes: 2048, max_lines: 6 }
}

/// A `w x h` PNG, a gradient.
fn png(w: u32, h: u32) -> Vec<u8> {
    let rgba: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| [(x * 255 / w) as u8, (y * 255 / h) as u8, 90, 255])).collect();
    gneiss_pal::dsp::image::encode_rgba(w, h, &rgba).unwrap()
}

/// A PNG of noise (slow to decode in a debug build: the cancellation's work in progress).
fn noise_png(w: u32, h: u32) -> Vec<u8> {
    let mut s = 0x9e37_79b9u32;
    let rgba: Vec<u8> = (0..w * h * 4)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s >> 24) as u8
        })
        .collect();
    gneiss_pal::dsp::image::encode_rgba(w, h, &rgba).unwrap()
}

fn fifo(p: &Path) {
    rustix::fs::mknodat(rustix::fs::CWD, p, rustix::fs::FileType::Fifo, rustix::fs::Mode::from_raw_mode(0o644), 0).unwrap();
}

/// Ask until the answer is not Pending (each round a frame pass, as the face does), within `max`.
fn answer(t: &mut Thumbs, a: &Ask, max: Duration) -> Preview {
    let start = Instant::now();
    loop {
        t.pass();
        let p = t.preview(a);
        if p != Preview::Pending || start.elapsed() > max {
            return p;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

const LONG: Duration = Duration::from_secs(60);

#[path = "../../../unaos/libs/test_fetch.rs"]
mod test_fetch;

/// audio_core's own tests fetch these; without them the test is NOT RUN by name (SR10581).
fn sounds_are_here() -> bool {
    let missing = ["lossy/chromium-bear-audio-10s-CBR-has-TOC.mp3"].into_iter().find(|f| !std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../unaos/libs/media/audio_core/tests/vectors").join(f).is_file());
    if let Some(f) = missing {
        test_fetch::skipped(&format!("audio_core's vector {f} is not here"));
    }
    missing.is_none()
}

// ---- what each kind shows, through the worker ----

#[test]
fn amberthumbs_host_picture_film_sound_text() {
    if !sounds_are_here() {
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    std::fs::write(r.join("photo.png"), png(800, 600)).unwrap();
    std::fs::copy(repo("unaos/libs/media/demux_core/tests/data/wpt/vp9.mp4"), r.join("film.mp4")).unwrap();
    std::fs::copy(repo("unaos/libs/media/audio_core/tests/vectors/lossy/chromium-bear-audio-10s-CBR-has-TOC.mp3"), r.join("song.mp3")).unwrap();
    std::fs::write(r.join("notes.txt"), (0..500).map(|i| format!("line {i:03}\tof the notes\n")).collect::<String>()).unwrap();
    let mut th = Thumbs::new(r.to_path_buf(), Config::default());
    match answer(&mut th, &ask("/photo.png", PreviewKind::Picture, 160, 120), LONG) {
        Preview::Still { still, length_ns: None } => assert_eq!((still.w, still.h), (160, 120)),
        o => panic!("{o:?}"),
    }
    match answer(&mut th, &ask("/film.mp4", PreviewKind::Film, 160, 120), LONG) {
        Preview::Still { still, length_ns: Some(n) } => {
            assert!(still.w <= 160 && still.h <= 120 && still.rgba.len() == (still.w * still.h * 4) as usize);
            assert!(n > 0);
        }
        o => panic!("{o:?}"),
    }
    match answer(&mut th, &ask("/song.mp3", PreviewKind::Sound, 160, 120), LONG) {
        Preview::Strip { peaks, length_ns } => {
            assert_eq!(peaks.len(), 40);
            assert!((9..=11).contains(&(length_ns / 1_000_000_000)), "{length_ns}");
        }
        o => panic!("{o:?}"),
    }
    match answer(&mut th, &ask("/notes.txt", PreviewKind::Text, 160, 120), LONG) {
        Preview::Lines(l) => {
            assert_eq!(l.len(), 6);
            assert_eq!(l[0], "line 000    of the notes");
        }
        o => panic!("{o:?}"),
    }
    let s = th.stats();
    assert_eq!((s.runs, s.opens, s.max_running), (3, 4, 1), "{s:?}");
}

#[test]
fn amberthumbs_host_cell_size_comes_from_the_cache() {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("photo.png"), png(800, 600)).unwrap();
    let mut th = Thumbs::new(t.path().to_path_buf(), Config::default());
    assert!(matches!(answer(&mut th, &ask("/photo.png", PreviewKind::Picture, 160, 120), LONG), Preview::Still { .. }));
    match answer(&mut th, &ask("/photo.png", PreviewKind::Picture, 90, 53), LONG) {
        Preview::Still { still, .. } => assert!(still.w <= 90 && still.h <= 53, "{}x{}", still.w, still.h),
        o => panic!("{o:?}"),
    }
    let s = th.stats();
    assert_eq!((s.runs, s.opens, s.cache_hits), (1, 1, 1), "the cell's picture is the card's, scaled: {s:?}");
    let (used, cap) = th.cache_bytes();
    assert!(used <= cap && cap == 32 << 20);
}

// ---- C5: never opened ----

#[test]
fn amberthumbs_host_never_opens_what_is_not_a_file() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    fifo(&r.join("trap.png"));
    fifo(&r.join("trap.txt"));
    std::os::unix::fs::symlink("/dev/zero", r.join("zero.png")).unwrap();
    std::os::unix::fs::symlink("/dev/null", r.join("null.txt")).unwrap();
    std::fs::create_dir(r.join("folder.mp4")).unwrap();
    let mut th = Thumbs::new(r.to_path_buf(), Config::default());
    let start = Instant::now();
    for (p, k) in [("/trap.png", PreviewKind::Picture), ("/trap.txt", PreviewKind::Text), ("/zero.png", PreviewKind::Picture), ("/null.txt", PreviewKind::Text), ("/folder.mp4", PreviewKind::Film)] {
        assert_eq!(answer(&mut th, &ask(p, k, 160, 120), Duration::from_secs(10)), Preview::None, "{p}");
    }
    assert!(start.elapsed() < Duration::from_secs(5), "nothing blocked");
    let s = th.stats();
    assert_eq!((s.opens, s.unopened), (0, 5), "{s:?}");
    // The one open refuses each by itself.
    for p in ["trap.png", "zero.png", "folder.mp4"] {
        assert_eq!(open_regular(&r.join(p)).err(), Some(Refused::NotRegular), "{p}");
    }
    assert_eq!(open_regular(&r.join("missing.png")).err(), Some(Refused::Gone));
}

#[test]
fn amberthumbs_open_races_are_refused() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let p = r.join("photo.png");
    std::fs::write(&p, png(40, 30)).unwrap();
    // Seen, then a different file renamed over it: another inode.
    let seen = std::fs::symlink_metadata(&p).unwrap();
    std::fs::write(r.join("other.png"), png(40, 30)).unwrap();
    std::fs::rename(r.join("other.png"), &p).unwrap();
    assert_eq!(open_checked(&p, &seen).err(), Some(Refused::Changed));
    // Seen, then a pipe swapped in: the open does not block, and the pipe is refused.
    let seen = std::fs::symlink_metadata(&p).unwrap();
    fifo(&r.join("pipe"));
    std::fs::rename(r.join("pipe"), &p).unwrap();
    let start = Instant::now();
    assert_eq!(open_checked(&p, &seen).err(), Some(Refused::NotRegular));
    assert!(start.elapsed() < Duration::from_secs(2));
    // Seen, then a link swapped in: never followed.
    std::fs::remove_file(&p).unwrap();
    std::fs::write(&p, png(40, 30)).unwrap();
    let seen = std::fs::symlink_metadata(&p).unwrap();
    std::fs::remove_file(&p).unwrap();
    std::os::unix::fs::symlink(r.join("elsewhere.png"), &p).unwrap();
    assert_eq!(open_checked(&p, &seen).err(), Some(Refused::NotRegular));
    // Seen, then rewritten in place (same inode, new length): refused, not read as a mixed file.
    std::fs::remove_file(&p).unwrap();
    std::fs::write(&p, png(40, 30)).unwrap();
    let seen = std::fs::symlink_metadata(&p).unwrap();
    std::fs::OpenOptions::new().append(true).open(&p).unwrap();
    use std::io::Write;
    std::fs::OpenOptions::new().append(true).open(&p).unwrap().write_all(b"more").unwrap();
    assert_eq!(open_checked(&p, &seen).err(), Some(Refused::Changed));
    // And the plain case opens.
    assert!(open_regular(&p).is_ok());
}

// ---- C2: the deadline is the host's, and counts what the job spends (SR1613) ----

/// A source whose every read takes `wait` on the disk.
struct SlowDisk(Duration);
impl ReadAt for SlowDisk {
    fn len(&self) -> u64 {
        1 << 20
    }
    fn read_at(&self, _: u64, b: &mut [u8]) -> Result<usize, ReadFault> {
        std::thread::sleep(self.0);
        Ok(b.len())
    }
}

/// THUMB-DEADLINE-OWN-TIME (LEDGER SR1613; until then a wall clock, `Watchdog`): processor time and waits on the disk
/// count; time the thread was not running for any other reason does not. No figure here depends on the box's load: the
/// job's own costs are at least what is asserted, and the pause is not a cost however long it lasts.
#[test]
fn amberthumbs_deadline_counts_what_the_job_spends() {
    let mut b = [0u8; 16];
    // Off the processor and not reading (as when other programs hold it) for six times the limit: not stopped.
    let f = Arc::new(AtomicBool::new(false));
    let m = metered(Arc::new(vec![0u8; 64]), f.clone(), Duration::from_millis(50));
    std::thread::sleep(Duration::from_millis(300));
    m.read_at(0, &mut b).unwrap();
    assert!(!f.load(Relaxed) && !m.fired(), "a starved job is not a slow one: spent {:?}", m.spent());
    // Waiting on the disk: stopped once its reads have waited that long.
    let f = Arc::new(AtomicBool::new(false));
    let m = metered(Arc::new(SlowDisk(Duration::from_millis(30))), f.clone(), Duration::from_millis(50));
    m.read_at(0, &mut b).unwrap();
    m.read_at(0, &mut b).unwrap();
    assert!(f.load(Relaxed) && m.fired(), "spent {:?}", m.spent());
    // Working: stopped at the first read after.
    let f = Arc::new(AtomicBool::new(false));
    let m = metered(Arc::new(vec![0u8; 64]), f.clone(), Duration::from_millis(20));
    let mut x = 1u64;
    while m.spent() <= Duration::from_millis(20) {
        x = std::hint::black_box(x.wrapping_mul(31));
    }
    m.read_at(0, &mut b).unwrap();
    assert!(m.fired());
    // Let go of by the face: the flag is up, and it is not the deadline's.
    let f = Arc::new(AtomicBool::new(true));
    let m = metered(Arc::new(vec![0u8; 64]), f, Duration::ZERO);
    m.read_at(0, &mut b).unwrap();
    assert!(!m.fired());
}

#[test]
fn amberthumbs_host_out_of_time_is_words_only_and_kept() {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("big.png"), noise_png(1600, 1200)).unwrap();
    let mut th = Thumbs::new(t.path().to_path_buf(), Config { deadline: Duration::from_millis(1), ..Config::default() });
    assert_eq!(answer(&mut th, &ask("/big.png", PreviewKind::Picture, 160, 120), LONG), Preview::None);
    let s = th.stats();
    assert_eq!((s.timed_out, s.runs), (1, 1), "{s:?}");
    // Kept as no picture: asked again (another size), not made again.
    assert_eq!(answer(&mut th, &ask("/big.png", PreviewKind::Picture, 90, 60), LONG), Preview::None);
    assert_eq!(th.stats().runs, 1);
}

// ---- the queue: what a pass no longer asks is stopped; one at a time ----

#[test]
fn amberthumbs_host_pass_stops_what_is_no_longer_wanted() {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("big.png"), noise_png(2400, 1800)).unwrap();
    std::fs::write(t.path().join("small.png"), png(64, 48)).unwrap();
    let mut th = Thumbs::new(t.path().to_path_buf(), Config::default());
    let big = ask("/big.png", PreviewKind::Picture, 160, 120);
    th.pass();
    assert_eq!(th.preview(&big), Preview::Pending);
    // Its making has begun (waited for, not slept for: a loaded box starts it when it can).
    while th.service().started().is_empty() {
        std::thread::sleep(Duration::from_millis(1));
    }
    // The pointer moves on: the next pass asks only for the small one.
    th.pass();
    let small = ask("/small.png", PreviewKind::Picture, 160, 120);
    assert_eq!(th.preview(&small), Preview::Pending);
    th.pass();
    assert!(th.settle(LONG));
    let s = th.stats();
    assert_eq!(s.dropped, 1, "the big one stopped and thrown away: {s:?}");
    assert!(s.max_running as usize <= Config::default().workers);
    assert!(matches!(answer(&mut th, &small, LONG), Preview::Still { .. }));
}

#[test]
fn amberthumbs_host_face_never_waits() {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("big.png"), noise_png(2400, 1800)).unwrap();
    // A deadline long enough for a debug build: this measures the face's wait, not the clock.
    let mut th = Thumbs::new(t.path().to_path_buf(), Config { deadline: LONG, ..Config::default() });
    let a = ask("/big.png", PreviewKind::Picture, 160, 120);
    let mut worst = Duration::ZERO;
    let start = Instant::now();
    let mut got = Preview::Pending;
    while got == Preview::Pending && start.elapsed() < LONG {
        let t0 = Instant::now();
        th.pass();
        got = th.preview(&a);
        worst = worst.max(t0.elapsed());
        std::thread::sleep(Duration::from_millis(2));
    }
    println!("MEASURE the face's longest ask while a 2400x1800 picture was made: {worst:?} (made in {:?})", start.elapsed());
    assert!(matches!(got, Preview::Still { .. }));
    assert!(worst < Duration::from_millis(50), "{worst:?}");
}

// ---- C6: a changed or deleted file never shows an old picture ----

#[test]
fn amberthumbs_host_changed_and_deleted_files() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("photo.png");
    std::fs::write(&p, png(800, 600)).unwrap();
    let mut th = Thumbs::new(t.path().to_path_buf(), Config::default());
    let a = ask("/photo.png", PreviewKind::Picture, 160, 120);
    let first = answer(&mut th, &a, LONG);
    assert!(matches!(first, Preview::Still { ref still, .. } if (still.w, still.h) == (160, 120)));
    // Edited in place (a new shape): the next ask is a new key, a new picture.
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&p, png(300, 600)).unwrap();
    th.pass();
    th.pass();
    let second = answer(&mut th, &a, LONG);
    assert!(matches!(second, Preview::Still { ref still, .. } if (still.w, still.h) == (60, 120)), "{second:?}");
    assert_eq!(th.stats().runs, 2);
    // Deleted: no picture (the lstat fails), never the old one from the cache.
    std::fs::remove_file(&p).unwrap();
    th.pass();
    th.pass();
    assert_eq!(answer(&mut th, &a, LONG), Preview::None);
    // A rescan forgets what it no longer has.
    let v = UsageView::of_folder(t.path().to_path_buf(), "", UsageConfig { now: 1_800_000_000, old_days: None, old_min_blocks: 0, whole_volume: false }, 960, 600).unwrap();
    th.rescanned(&v.face.usage);
    assert_eq!(th.cache_bytes().0, 0);
}

// ---- THUMB-STORE-TRAIT (LEDGER SR1787): what is kept is a file's contents, not its path ----

/// A store that counts what it is asked, over the memory one.
struct Counted(thumb_core::Cache, std::sync::Arc<std::sync::Mutex<(u32, u32)>>);
impl thumb_core::Store for Counted {
    fn get(&mut self, id: &thumb_core::Identity, class: thumb_core::Class) -> Option<thumb_core::Thumb> {
        let t = self.0.get(id, class);
        self.1.lock().unwrap().0 += t.is_some() as u32;
        t
    }
    fn put(&mut self, id: &thumb_core::Identity, class: thumb_core::Class, t: thumb_core::Thumb) {
        assert_eq!(class, Caps::HOST.class());
        self.1.lock().unwrap().1 += 1;
        self.0.put(id, class, t)
    }
    fn holds(&self, id: &thumb_core::Identity) -> bool {
        self.0.holds(id)
    }
    fn forget(&mut self, id: &thumb_core::Identity) {
        self.0.forget(id)
    }
    fn set_cap(&mut self, cap: usize) {
        self.0.set_cap(cap)
    }
    fn used(&self) -> (usize, usize) {
        self.0.used()
    }
}

#[test]
fn thumbstore_the_service_keeps_contents_not_paths() {
    let t = tempfile::tempdir().unwrap();
    let p = |n: &str| t.path().join(n);
    std::fs::write(p("a.png"), png(300, 600)).unwrap();
    std::fs::hard_link(p("a.png"), p("b.png")).unwrap();
    let n = std::sync::Arc::new(std::sync::Mutex::new((0, 0)));
    let svc = matrix::thumbs::ThumbService::over(Config::default(), Box::new(Counted(thumb_core::Cache::new(1 << 20), n.clone())));
    let mut th = svc.client(t.path().to_path_buf());
    let mut size = |name: &str| {
        th.pass();
        th.pass(); // the last answers are let go: what comes is the store's or made
        match answer(&mut th, &ask(&format!("/{name}"), PreviewKind::Picture, 160, 120), LONG) {
            Preview::Still { still, .. } => ((still.w, still.h), still.of),
            p => panic!("{p:?}"),
        }
    };
    let tall = ((60, 120), Some((300, 600)));
    assert_eq!(size("a.png"), tall);
    assert_eq!(*n.lock().unwrap(), (0, 1), "made once and kept");
    assert_eq!(size("b.png"), tall);
    assert_eq!(*n.lock().unwrap(), (1, 1), "another name of the same file: the same picture");
    // The same path, its contents changed: never the old one.
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(p("a.png"), png(600, 300)).unwrap();
    assert_eq!(size("a.png"), ((160, 80), Some((600, 300))));
    assert_eq!(*n.lock().unwrap(), (1, 2));
    // Renamed: right, and on a host made again (its ctime moved; on UnaFS a rename will not move the contents' number).
    std::thread::sleep(Duration::from_millis(20));
    std::fs::rename(p("a.png"), p("c.png")).unwrap();
    assert_eq!(size("c.png"), ((160, 80), Some((600, 300))));
    assert_eq!(*n.lock().unwrap(), (1, 3));
}

/// HEAD-LINES (LEDGER SR1785): a file whose name says text and whose bytes do not shows no lines.
#[test]
fn headlines_a_text_by_name_only() {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("a.txt"), [b"PK\x03\x04\0\0".as_slice(), &[0xD8; 600]].concat()).unwrap();
    // 2,048 bytes are read: the last letter is cut in half there.
    std::fs::write(t.path().join("b.txt"), "\u{e9}".repeat(1_000) + "\n1" + &"\u{e9}".repeat(1_000)).unwrap();
    let mut th = Thumbs::new(t.path().to_path_buf(), Config::default());
    th.pass();
    assert_eq!(answer(&mut th, &ask("/a.txt", PreviewKind::Text, 160, 120), LONG), Preview::None);
    let want = vec!["\u{e9}".repeat(1_000), "1".to_string() + &"\u{e9}".repeat(23)];
    assert_eq!(answer(&mut th, &ask("/b.txt", PreviewKind::Text, 160, 120), LONG), Preview::Lines(want));
}

// ---- the live view ----

#[test]
fn amberthumbs_live_view_frames_fill_the_card_and_cells() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    std::fs::create_dir(r.join("Pictures")).unwrap();
    std::fs::write(r.join("Pictures/beach.png"), png(1200, 900)).unwrap();
    std::fs::write(r.join("Pictures/hill.png"), png(900, 1200)).unwrap();
    std::fs::write(r.join("notes.txt"), "one\ntwo\n").unwrap();
    let mut v = UsageView::of_folder(r.to_path_buf(), "Pictures", UsageConfig { now: 1_800_000_000, old_days: None, old_min_blocks: 0, whole_volume: false }, 960, 600).unwrap();
    let start = Instant::now();
    while start.elapsed() < LONG {
        v.frame();
        if v.face.cell_asks().iter().all(|a| v.face.cell_picture(&a.path).is_some()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let asks = v.face.cell_asks();
    assert!(!asks.is_empty());
    assert!(asks.iter().all(|a| v.face.cell_picture(&a.path).is_some()), "every pictured cell filled");
    // Rest on one: the card fills from the same cache.
    let c = v.face.cells().iter().find(|c| matches!(c.item.target, Target::Node(_)) && v.face.path_of(c.item.target).is_some_and(|p| p.ends_with("beach.png"))).unwrap().cell.rect;
    let (x, y) = c.centre();
    v.face.input(Input::Move { x, y });
    v.face.input(Input::Tick { ms: 10_000 });
    let start = Instant::now();
    while start.elapsed() < LONG {
        v.frame();
        if matches!(v.face.card.as_ref().and_then(|c| c.answer.clone()), Some(Preview::Still { .. })) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(v.face.card.as_ref().unwrap().answer, Some(Preview::Still { .. })));
    let s = v.thumbs.as_ref().unwrap().stats();
    assert!(s.max_running as usize <= Config::default().workers);
    assert!(s.opens <= asks.len() as u64 + 1, "each picture made once: {s:?}");
    let _ = Caps::HOST;
}
