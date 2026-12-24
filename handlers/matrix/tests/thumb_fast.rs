// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THUMB-FIRST-SCREEN (LEDGER SR1608), THUMB-EXIF-SMALL (SR1609) and THUMB-CACHE (SR1611) through the service: several
//! makers within the memory of one; what needs no making never waits behind what does; a photo's own small picture shows
//! first and the real one always takes its place; a file changed under the same length and date is a new picture; a
//! window of any size fills. Counts, orders and pictures are asserted, never the box's clock.

#[path = "../../../unaos/libs/media/thumb_core/tests/common/embed.rs"]
#[allow(dead_code)]
mod embed;
#[path = "../../../unaos/libs/media/pixel_core/tests/common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use jpeg_synth::{S420, Spec, photo, write};
use matrix::thumbs::{Config, Gate, KEEP_SCREENS, ThumbClient, ThumbService};
use usage_core::browse::{self, Mode, Row, View};
use usage_core::card::{Ask, Preview, PreviewKind, Previews, Still};

struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let n = NOW.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(n, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

/// One at a time: the peak is the process's.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

const LONG: Duration = Duration::from_secs(300);
fn config(workers: usize) -> Config {
    Config { workers, deadline: LONG, ..Config::default() }
}
fn ask(path: &str, w: u32, h: u32) -> Ask {
    Ask { path: path.into(), kind: PreviewKind::Picture, max_w: w, max_h: h, max_bytes: 2048, max_lines: 6 }
}
fn noise(w: u32, h: u32, seed: u32) -> Vec<u8> {
    let mut s = 0x9e37_79b9u32 ^ seed;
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
fn flat(w: u32, h: u32, v: u8) -> Vec<u8> {
    gneiss_pal::dsp::image::encode_rgba(w, h, &[v, v, v, 255].repeat((w * h) as usize)).unwrap()
}
fn wait(mut f: impl FnMut() -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < LONG {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    false
}
fn still(p: Preview) -> Still {
    match p {
        Preview::Still { still, .. } => still,
        o => panic!("{o:?}"),
    }
}
/// Ask for all of `asks` a pass at a time until every answer is final.
fn all(c: &mut ThumbClient, asks: &[Ask]) -> Vec<Preview> {
    let mut got = Vec::new();
    assert!(wait(|| {
        c.pass();
        got = asks.iter().map(|a| c.preview(a)).collect();
        got.iter().all(|p| *p != Preview::Pending) && !asks.iter().any(|a| c.more(a))
    }));
    got
}
/// `n` files of their own (a hard link would be the same file, and so the same picture: SR1787).
fn copies(dir: &Path, from: &str, n: usize) -> Vec<Row> {
    (0..n)
        .map(|i| {
            let name = format!("n{i:04}.png");
            std::fs::copy(dir.join(from), dir.join(&name)).unwrap();
            Row { path: format!("/{name}"), name, kind: matrix_core::Kind::File, depth: 0 }
        })
        .collect()
}

// ---- the budget ----

#[test]
fn thumbbudget_three_makers_hold_what_one_might() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let asks: Vec<Ask> = (0..6)
        .map(|i| {
            std::fs::write(t.path().join(format!("n{i}.png")), noise(900, 900, i)).unwrap();
            ask(&format!("/n{i}.png"), 96, 72)
        })
        .collect();
    let file = std::fs::metadata(t.path().join("n0.png")).unwrap().len();
    // What thumb_core says a PNG holds: twice its file and twice its pixels, and half a megabyte beside.
    let job = 2 * file + 900 * 900 * 8 + (512 << 10);
    let head = Config::default().caps.head;
    let mut peaks = Vec::new();
    // Room for all three; for two of them; for one; for less than one (each then runs alone).
    for (what, budget) in [("three", 3 * job), ("two", 2 * job + job / 2), ("one", job + job / 2), ("less than one", job / 2)] {
        let base = NOW.load(Relaxed);
        PEAK.store(base, Relaxed);
        let svc = ThumbService::new(Config { hold_bytes: budget + 3 * head, ..config(3) });
        let mut c = svc.client(t.path().to_path_buf());
        assert!(all(&mut c, &asks).iter().all(|p| matches!(p, Preview::Still { .. })), "{what}: every picture made");
        let (most, may) = svc.held();
        let peak = (PEAK.load(Relaxed) - base) as u64;
        println!("MEASURE budget {what}: a job {job} B, the budget {may} B; most held {most} B; the process's peak {peak} B; most making at once {}", svc.stats().max_running);
        assert_eq!(may, budget);
        assert!(most <= may);
        // The process: the heads and the six pictures kept (76.8 KB each, and their answers) are beside the budget.
        assert!(peak <= budget.max(job) + 3 * head + 6 * 3 * 76_800, "{what}: {peak}");
        peaks.push(peak);
    }
    assert!(peaks[3] < 2 * job && peaks[2] < 2 * job, "a job over the budget runs alone: {peaks:?}");
}

#[test]
fn thumbbudget_the_gate_is_fair_and_lets_go() {
    let g = Arc::new(Gate::new(100));
    let no = AtomicBool::new(false);
    let (mut a, mut b) = (0, 0);
    g.take(&mut a, 60, &no);
    g.take(&mut b, 30, &no);
    assert_eq!((a, b, g.most()), (60, 30, 90));
    // Said again: the new figure replaces the last (never both at once, so it cannot wait on itself).
    g.take(&mut a, 70, &no);
    assert_eq!(a, 70);
    // A large job waits; a small one behind it that would fit does not pass it.
    let order = Arc::new(std::sync::Mutex::new(Vec::new()));
    let go = |name: &'static str, n: u64| {
        let (g, order) = (g.clone(), order.clone());
        std::thread::spawn(move || {
            let mut h = 0;
            g.take(&mut h, n, &AtomicBool::new(false));
            order.lock().unwrap().push((name, h));
            g.give(&mut h);
        })
    };
    let big = go("big", 1000);
    std::thread::sleep(Duration::from_millis(60));
    let small = go("small", 1);
    std::thread::sleep(Duration::from_millis(60));
    assert!(order.lock().unwrap().is_empty(), "nothing passed");
    // One that is let go of while it waits leaves the line holding nothing.
    let (g2, stop) = (g.clone(), Arc::new(AtomicBool::new(false)));
    let s2 = stop.clone();
    let gone = std::thread::spawn(move || { let mut h = 0; g2.take(&mut h, 1000, &s2); h });
    stop.store(true, Relaxed);
    assert_eq!(gone.join().unwrap(), 0);
    g.give(&mut a);
    g.give(&mut b);
    big.join().unwrap();
    small.join().unwrap();
    assert_eq!(*order.lock().unwrap(), [("big", 100), ("small", 1)], "in turn; the one over the budget had all of it");
    assert_eq!(g.most(), 100);
}

// ---- what needs no making ----

/// A service with one maker, busy with a large picture from now until it is done.
fn busy(dir: &Path) -> (Arc<ThumbService>, ThumbClient, Ask) {
    std::fs::write(dir.join("slow.png"), noise(2600, 2600, 1)).unwrap();
    let svc = ThumbService::new(config(1));
    let mut other = svc.client(dir.to_path_buf());
    let slow = ask("/slow.png", 96, 72);
    other.pass();
    other.preview(&slow);
    assert!(wait(|| svc.started().len() == 1));
    (svc, other, slow)
}

#[test]
fn thumblooker_a_cached_picture_never_waits_behind_a_making() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("kept.png"), flat(640, 480, 90)).unwrap();
    std::fs::write(t.path().join("slow.png"), noise(2600, 2600, 1)).unwrap();
    std::fs::write(t.path().join("notes.txt"), "one\ntwo\n").unwrap();
    let svc = ThumbService::new(config(1));
    let mut c = svc.client(t.path().to_path_buf());
    all(&mut c, &[ask("/kept.png", 96, 72)]);
    let mut other = svc.client(t.path().to_path_buf());
    other.pass();
    other.preview(&ask("/slow.png", 96, 72));
    assert!(wait(|| svc.started().len() == 2));
    // The one maker is busy: what is kept (at another size), a text and a file that is gone are answered all the same.
    let text = Ask { kind: PreviewKind::Text, ..ask("/notes.txt", 96, 72) };
    let got = all(&mut c, &[ask("/kept.png", 24, 18), text, ask("/gone.png", 24, 18)]);
    assert!(matches!(got[0], Preview::Still { .. }) && got[1] == Preview::Lines(vec!["one".into(), "two".into()]) && got[2] == Preview::None, "{got:?}");
    assert!(!other.idle(), "the making was still running");
    assert_eq!((svc.stats().cache_hits, svc.started().len()), (1, 2));
}

// ---- a photo's own small picture ----

#[test]
fn thumbexif_first_then_always_the_real_one() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let small = write(&Spec::new(160, 120, S420, |_, _, _, _, _| 220));
    let real = write(&Spec::new(800, 600, S420, photo));
    let whole = embed::exif(&real, 1, Some(&small));
    std::fs::write(t.path().join("photo.jpg"), &whole).unwrap();
    std::fs::write(t.path().join("plain.jpg"), &real).unwrap();
    // The photo cut short after its header: its own small picture is whole, the photo shows nothing.
    std::fs::write(t.path().join("cut.jpg"), &whole[..whole.len() - real.len() / 2]).unwrap();
    // The small one of another shape, as an edited photo's can be: never shown.
    let wide = write(&Spec::new(160, 90, S420, |_, _, _, _, _| 220));
    std::fs::write(t.path().join("shape.jpg"), embed::exif(&real, 1, Some(&wide))).unwrap();
    std::fs::write(t.path().join("blank.png"), flat(320, 240, 30)).unwrap();
    let (svc, _other, _) = busy(t.path());
    let mut c = svc.client(t.path().to_path_buf());
    let a: Vec<Ask> = ["/photo.jpg", "/cut.jpg", "/shape.jpg", "/blank.png"].iter().map(|p| ask(p, 96, 72)).collect();
    let mut firsts = Vec::new();
    assert!(wait(|| {
        c.pass();
        firsts = a.iter().map(|a| (c.preview(a), c.more(a))).collect::<Vec<_>>();
        firsts[0].1 && firsts[1].1
    }));
    assert_eq!(svc.started().len(), 1, "shown while the one maker was still at another file");
    for f in &firsts[..2] {
        let s = still(f.0.clone());
        assert_eq!((s.w, s.h, s.of), (96, 72, Some((800, 600))), "the photo's size is said already (CARD-SIZE-QUICK SR1825)");
        assert!(s.rgba[0] > 200, "the small picture, not the photo: {}", s.rgba[0]);
    }
    assert_eq!((&firsts[2], &firsts[3]), (&(Preview::Pending, false), &(Preview::Pending, false)), "another shape is never shown; a picture with none waits");
    // The real ones: the photo's is exactly what the same photo without a small one shows; the cut one shows nothing.
    let got = all(&mut c, &a);
    let plain = all(&mut svc.client(t.path().to_path_buf()), &[ask("/plain.jpg", 96, 72)]);
    assert_eq!(got[0], plain[0], "the real picture took its place");
    assert_eq!(got[1], Preview::None, "a photo that shows nothing does not keep its small one");
    assert_eq!(got[2], plain[0], "the wrong-shaped one left no trace");
    assert_eq!((c.stats().firsts, c.stats().runs), (2, 4));
    // With nothing on the screen before with a first picture, though the photo was asked first.
    let order: Vec<String> = svc.started().iter().map(|p| p.rsplit('/').next().unwrap().to_string()).collect();
    assert_eq!(order[..5], ["slow.png", "shape.jpg", "blank.png", "photo.jpg", "cut.jpg"]);
    // Asked again it is the real one at once, from the cache.
    let mut d = svc.client(t.path().to_path_buf());
    assert_eq!(all(&mut d, &a[..1])[0], plain[0]);
    assert_eq!(d.stats().firsts, 0);
}

/// FIRST-NEVER-LAST (LEDGER SR1925): what a view hears is of what it was GIVEN. The maker finishes while nobody asks, as between two frames of a
/// window: the first picture is still known to be a first one, and the window is told that something waits for it.
#[test]
fn firstneverlast_done_between_two_frames() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let small = write(&Spec::new(160, 120, S420, |_, _, _, _, _| 220));
    let real = write(&Spec::new(800, 600, S420, photo));
    let whole = embed::exif(&real, 1, Some(&small));
    std::fs::write(t.path().join("photo.jpg"), &whole).unwrap();
    std::fs::write(t.path().join("cut.jpg"), &whole[..whole.len() - real.len() / 2]).unwrap();
    std::fs::write(t.path().join("blank.png"), flat(320, 240, 30)).unwrap();
    let (svc, _other, _) = busy(t.path());
    let mut c = svc.client(t.path().to_path_buf());
    let a: Vec<Ask> = ["/photo.jpg", "/cut.jpg", "/blank.png"].iter().map(|p| ask(p, 96, 72)).collect();
    // The slow one holds the only maker: two first pictures, and one with nothing yet.
    let mut got = Vec::new();
    assert!(wait(|| {
        c.pass();
        got = a.iter().map(|a| c.preview(a)).collect();
        matches!((&got[0], &got[1]), (Preview::Still { .. }, Preview::Still { .. }))
    }));
    assert_eq!((got[2].clone(), c.waits(), c.firsts()), (Preview::Pending, true, 2));
    // All of it is made, and nobody comes.
    assert!(c.settle(LONG));
    assert!(c.more(&a[0]) && c.more(&a[1]) && !c.more(&a[2]), "what was given were first ones");
    assert!(c.waits(), "a frame is wanted for what is there now");
    // The view moves meanwhile and asks nothing: it still shows them.
    let mut moving = svc.client(t.path().to_path_buf());
    moving.pass();
    moving.preview(&a[0]);
    assert!(wait(|| moving.idle()));
    c.pass();
    c.pass();
    assert!(c.more(&a[0]) && !c.waits(), "nothing asked for: no frame is wanted");
    // Asked at the next frame, each is what it is, and that was the last of it.
    let last = all(&mut c, &a);
    assert!(last[0] != got[0] && last[1] == Preview::None && matches!(last[2], Preview::Still { .. }));
    assert!(!a.iter().any(|a| c.more(a)) && !c.waits() && c.firsts() == 0);
}

/// What is remembered of it is what two passes ask for at most, over a fling through 5,000 photos, and nothing once they are left.
#[test]
fn firstneverlast_a_fling_leaves_nothing_behind() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let small = write(&Spec::new(160, 120, S420, |_, _, _, _, _| 220));
    let one = embed::exif(&write(&Spec::new(320, 240, S420, photo)), 1, Some(&small));
    (0..5000).for_each(|i| std::fs::write(t.path().join(format!("p{i:04}.jpg")), &one).unwrap());
    let (svc, _other, _) = busy(t.path());
    let mut c = svc.client(t.path().to_path_buf());
    let (screen, mut most, mut seen) = (40, 0, 0);
    for top in (0..5000 - screen).step_by(20) {
        c.pass();
        let asks: Vec<Ask> = (top..top + screen).map(|i| ask(&format!("/p{i:04}.jpg"), 96, 72)).collect();
        asks.iter().for_each(|a| drop(c.preview(a)));
        // Some screens are looked at for as long as the first pictures take.
        if top % 400 == 0 {
            assert!(wait(|| asks.iter().all(|a| c.preview(a) != Preview::Pending)));
            seen += 1;
        }
        most = most.max(c.firsts());
    }
    assert!(seen > 10 && most >= screen && most <= 2 * screen, "{most} remembered at most, {screen} on a screen");
    // Another folder is shown: all of it is forgotten.
    let other = [ask("/none.jpg", 96, 72)];
    c.pass();
    c.preview(&other[0]);
    c.pass();
    assert_eq!(c.firsts(), 0);
    println!("MEASURE a fling through 5,000 photos, {screen} on a screen: {most} remembered at most");
}

// ---- the cache ----

#[test]
fn thumbcache_same_length_and_date_restored_is_a_new_picture() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("photo.png");
    let (one, two) = (flat(200, 150, 40), flat(200, 150, 210));
    // Two files of one length (a PNG chunk nothing reads pads the shorter).
    let n = one.len().max(two.len()) + 16;
    let pad = |mut b: Vec<u8>| {
        let k = n - b.len() - 12;
        let mut chunk = (k as u32).to_be_bytes().to_vec();
        chunk.extend(b"paDd");
        chunk.extend(vec![0u8; k]);
        let crc = pixel_core::crc::crc32(&chunk[4..]);
        chunk.extend(crc.to_be_bytes());
        let at = b.len() - 12;
        b.splice(at..at, chunk);
        b
    };
    let (one, two) = (pad(one), pad(two));
    assert_eq!(one.len(), two.len());
    std::fs::write(&p, &one).unwrap();
    let old = std::fs::metadata(&p).unwrap().modified().unwrap();
    let svc = ThumbService::new(config(1));
    let mut c = svc.client(t.path().to_path_buf());
    let a = [ask("/photo.png", 96, 72)];
    assert_eq!(still(all(&mut c, &a)[0].clone()).rgba[0], 40);
    // Rewritten in place, its date put back (as a copy or a sync tool does): length and date say nothing.
    std::fs::write(&p, &two).unwrap();
    std::fs::File::options().write(true).open(&p).unwrap().set_modified(old).unwrap();
    let md = std::fs::metadata(&p).unwrap();
    assert_eq!((md.len() as usize, md.modified().unwrap()), (one.len(), old));
    c.pass();
    c.pass();
    assert_eq!(still(all(&mut c, &a)[0].clone()).rgba[0], 210, "never the old picture");
    assert_eq!(c.stats().runs, 2);
    // Untouched: from the cache.
    c.pass();
    c.pass();
    all(&mut c, &a);
    assert_eq!((c.stats().runs, c.stats().cache_hits), (2, 1));
}

#[test]
fn thumbcache_the_face_sets_its_room() {
    let svc = ThumbService::new(Config { cache_bytes: 1 << 20, cache_max: 20 << 20, ..config(1) });
    let (small, large) = (svc.client("/".into()), svc.client("/".into()));
    assert_eq!(small.cache_bytes().1, 1 << 20, "until a screen says");
    let cells = |w, h| browse::visible(Mode::Grid, View { w, h, scroll: 0 }, 5000).len();
    small.room(cells(224, 224));
    assert_eq!(small.cache_bytes().1, 4 * KEEP_SCREENS * 76_800);
    large.room(cells(960, 600));
    assert_eq!(large.cache_bytes().1, 20 << 20, "never over the most it may take");
    large.room(2);
    assert_eq!(small.cache_bytes().1, 4 * KEEP_SCREENS * 76_800, "the largest screen's");
}

// ---- a large window ----

#[test]
fn thumbscreen_a_window_of_any_size_fills() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("one.png"), flat(64, 48, 120)).unwrap();
    let rows = copies(t.path(), "one.png", 700);
    for (w, h, cells) in [(1920, 1000, 153), (3840, 2160, 680)] {
        let svc = ThumbService::new(config(3));
        let mut c = svc.client(t.path().to_path_buf());
        let asks = browse::asks(&rows, Mode::Grid, View { w, h, scroll: 0 });
        assert_eq!(asks.len(), cells);
        let base = NOW.load(Relaxed);
        let got = all(&mut c, &asks);
        assert!(got.iter().all(|p| matches!(p, Preview::Still { .. })), "{w}x{h}: every cell has its picture");
        drop(got);
        println!("MEASURE a {w}x{h} grid: {cells} asks answered, {} B held for them beside the cache's {} B", NOW.load(Relaxed) - base - c.cache_bytes().0, c.cache_bytes().0);
    }
    // What a thousand asks cost while they are wanted: words, not pictures.
    let svc = ThumbService::new(config(1));
    svc.pause(true);
    let mut c = svc.client(t.path().to_path_buf());
    let asks: Vec<Ask> = (0..1024).map(|i| ask(&format!("/holiday/IMG_{i:05}.jpg"), 96, 72)).collect();
    let base = NOW.load(Relaxed);
    c.pass();
    asks.iter().for_each(|a| assert_eq!(c.preview(a), Preview::Pending));
    let held = NOW.load(Relaxed) - base;
    println!("MEASURE 1024 asks wanted hold {held} B");
    assert!(held < 1 << 20);
}
