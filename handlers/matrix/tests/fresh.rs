// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BROWSER-FRESH (LEDGER SR1832; Peter: "creating and keeping thumbnails up to date is something all OSes struggle with"): real files
//! changed under a window that shows them. Pictures made and things looked at are counted; no time is asserted.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bandy::SMessage;
use matrix::face::FinderFace;
use matrix::thumbs::{Config, ThumbService, open_regular, service};
use thumb_core::{Cache, Class, Identity, Store, Thumb};
use usage_core::browse::{Mode, visible};
use usage_core::card::{Ask, Preview, PreviewKind, Previews};
use usage_core::grid::Cell;
use usage_core::model::Config as Sizes;

const LONG: Duration = Duration::from_secs(120);

/// One window at a time: the service, and so its count of what was made, is the process's.
static ONE: Mutex<()> = Mutex::new(());
fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
fn png(w: u32, h: u32, v: u8) -> Vec<u8> {
    gneiss_pal::dsp::image::encode_rgba(w, h, &[v, v, v, 255].repeat((w * h) as usize)).unwrap()
}
fn open(d: &Path) -> FinderFace {
    let mut f = FinderFace::open(d.to_path_buf(), Sizes { now: 2_000_000_000, old_days: None, old_min_blocks: 0, whole_volume: false }, 900, 600).unwrap();
    f.on(&SMessage::BrowserKey("g".into()));
    f
}
fn until(f: &mut FinderFace, what: &str, ok: impl Fn(&FinderFace) -> bool) {
    let t = Instant::now();
    while !ok(f) {
        f.frame();
        assert!(t.elapsed() < LONG, "{what}");
        std::thread::sleep(Duration::from_millis(3));
    }
}
fn full(f: &FinderFace) -> bool {
    let p = f.window.list();
    visible(Mode::Grid, p.view(), p.rows().len()).all(|i| matches!(p.cell(i), Cell::Picture(..))) && !f.waits()
}
fn grey(f: &FinderFace, name: &str) -> Option<u8> {
    let p = f.window.list();
    let i = p.rows().iter().position(|r| r.name == name)?;
    match p.cell(i) {
        Cell::Picture(s, _) => Some(s.rgba[0]),
        _ => None,
    }
}
fn made() -> u64 {
    service().stats().runs
}
fn names(f: &FinderFace) -> usize {
    f.window.list().rows().len()
}
/// Let it look `n` times more (at least).
fn looks(f: &mut FinderFace, n: u64) -> u64 {
    let was = f.looks();
    let step = visible(Mode::Grid, f.window.list().view(), names(f)).len() as u64 + 1;
    until(f, "it looks", |f| f.looks() >= was + n * step);
    f.looks() - was
}

#[test]
fn freshgrid_one_of_5000_changed_is_one_picture_made() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let small = png(64, 48, 90);
    (0..5000).for_each(|i| std::fs::write(t.path().join(format!("p{i:04}.png")), &small).unwrap());
    std::thread::sleep(Duration::from_millis(50)); // a folder written to this very moment is listed once more
    let mut f = open(t.path());
    until(&mut f, "the first screen", full);
    // Nothing changes: 48 files and the folder, each time it looks; nothing is made and nothing listed.
    let was = made();
    let n = looks(&mut f, 2);
    assert_eq!((n % 49, made()), (0, was), "{n}");
    // One on the screen is saved over, in place.
    std::fs::write(t.path().join("p0010.png"), png(64, 48, 200)).unwrap();
    let before = f.looks();
    until(&mut f, "the new picture", |f| grey(f, "p0010.png") == Some(200));
    let looked = f.looks() - before;
    until(&mut f, "at rest", full);
    looks(&mut f, 2);
    assert_eq!(made(), was + 1, "one, of 5,000");
    assert!(looked <= 3 * 49, "the folder was not read for it: {looked}");
    println!("MEASURE one of 5,000 saved over in place: 1 picture made, {looked} things looked at until it was seen");
    // One far off the screen: nothing, until a person goes there.
    std::fs::write(t.path().join("p4000.png"), png(64, 48, 210)).unwrap();
    looks(&mut f, 2);
    assert_eq!(made(), was + 1);
    f.on(&SMessage::BrowserScroll(0.0, 500.0 * 112.0, 0));
    until(&mut f, "there", full);
    assert_eq!(grey(&f, "p4000.png"), Some(210));
    // One that was made ready below the screen, and changed before it came on.
    let ahead = "p4050.png";
    assert!(!f.window.list().on_screen().contains(&ahead));
    std::fs::write(t.path().join(ahead), png(64, 48, 220)).unwrap();
    f.on(&SMessage::BrowserScroll(0.0, 336.0, 0));
    until(&mut f, "it is looked at once it is on", |f| grey(f, ahead) == Some(220));
    // Saved the way most programs do: another file put in its place by its name. The folder moved, so it is listed; still one.
    until(&mut f, "at rest", full);
    let was = made();
    std::fs::write(t.path().join(".new"), png(64, 48, 230)).unwrap();
    std::fs::rename(t.path().join(".new"), t.path().join(ahead)).unwrap();
    let before = f.looks();
    until(&mut f, "the one put in its place", |f| grey(f, ahead) == Some(230));
    until(&mut f, "at rest", full);
    looks(&mut f, 1);
    println!("MEASURE one of 5,000 put in the place of another: {} made, {} looked at", made() - was, f.looks() - before);
    assert_eq!((made(), names(&f)), (was + 1, 5000));
}

#[test]
fn freshgrid_things_come_go_and_are_renamed() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    (0..30).for_each(|i| std::fs::write(t.path().join(format!("p{i:02}.png")), png(64, 48, 100 + i)).unwrap());
    let mut f = open(t.path());
    until(&mut f, "the first screen", full);
    let chosen = |f: &FinderFace| f.window.list().selected().map(|i| f.window.list().rows()[i].name.clone());
    for k in ["Down", "Right", "Right", "Down"] {
        f.on(&SMessage::BrowserKey(k.into()));
    }
    assert_eq!(chosen(&f).as_deref(), Some("p10.png"));
    std::fs::write(t.path().join("a.png"), png(64, 48, 50)).unwrap();
    until(&mut f, "one came", |f| names(f) == 31);
    assert_eq!(chosen(&f).as_deref(), Some("p10.png"));
    // Renamed by another program: still the chosen one, by what the volume knows of it.
    std::fs::rename(t.path().join("p10.png"), t.path().join("the best one.png")).unwrap();
    until(&mut f, "renamed", |f| f.window.list().rows().iter().any(|r| r.name == "the best one.png"));
    assert_eq!(chosen(&f).as_deref(), Some("the best one.png"));
    until(&mut f, "its picture", |f| grey(f, "the best one.png") == Some(110));
    // Removed: the one before it, there being none after.
    std::fs::remove_file(t.path().join("the best one.png")).unwrap();
    until(&mut f, "gone", |f| names(f) == 30);
    assert_eq!(chosen(&f).as_deref(), Some("p29.png"));
    // A card: what it says of a file is what the file is.
    let i = f.window.list().rows().iter().position(|r| r.name == "p05.png").unwrap();
    let r = f.window.list().row_rect(i);
    f.on(&SMessage::BrowserMouseMove(r.x as f64 + 50.0, r.y as f64 + 60.0, 0));
    let size = |f: &FinderFace| f.window.list().card().and_then(|c| match &c.answer { Some(Preview::Still { still, .. }) => still.of, _ => None });
    until(&mut f, "its card", |f| size(f) == Some((64, 48)));
    std::fs::write(t.path().join("p05.png"), png(300, 200, 77)).unwrap();
    until(&mut f, "the card of what it is now", |f| size(f) == Some((300, 200)));
}

/// A store that says what it was given.
struct Told(Cache, Arc<Mutex<Vec<Identity>>>);
impl Store for Told {
    fn get(&mut self, id: &Identity, class: Class) -> Option<Thumb> {
        self.0.get(id, class)
    }
    fn put(&mut self, id: &Identity, class: Class, t: Thumb) {
        self.1.lock().unwrap().push(*id);
        self.0.put(id, class, t);
    }
    fn holds(&self, id: &Identity) -> bool {
        self.0.holds(id)
    }
    fn forget(&mut self, id: &Identity) {
        self.0.forget(id);
    }
    fn set_cap(&mut self, cap: usize) {
        self.0.set_cap(cap);
    }
    fn used(&self) -> (usize, usize) {
        self.0.used()
    }
}

fn identity(p: &Path) -> Identity {
    use std::os::unix::fs::MetadataExt;
    let (_, m) = open_regular(p).unwrap();
    Identity { volume: m.dev(), object: m.ino(), len: m.len(), mtime_ns: matrix::thumbs::mtime_ns(&m), change: matrix::thumbs::change_of(&m) }
}

/// A file changed while its picture is made, and one changed again and again between two looks: the picture of the LAST
/// contents is what stays, and the store is never given one of contents the file no longer has.
#[test]
fn freshgrid_the_last_contents_win() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("p.png");
    let noise = |n: u32, seed: u32| {
        let mut s = 0x9e37_79b9u32 ^ seed;
        let px: Vec<u8> = (0..n * n * 4).map(|_| { s ^= s << 13; s ^= s >> 17; s ^= s << 5; (s >> 24) as u8 }).collect();
        gneiss_pal::dsp::image::encode_rgba(n, n, &px).unwrap()
    };
    std::fs::write(&p, noise(1400, 1)).unwrap();
    let kept = Arc::new(Mutex::new(Vec::new()));
    let svc = ThumbService::over(Config { deadline: LONG, ..Config::default() }, Box::new(Told(Cache::new(1 << 20), kept.clone())));
    let mut c = svc.client(t.path().to_path_buf());
    let ask = Ask { path: "p.png".into(), kind: PreviewKind::Picture, max_w: 96, max_h: 72, max_bytes: 2048, max_lines: 6 };
    let answer = |c: &mut matrix::thumbs::ThumbClient| {
        let t = Instant::now();
        loop {
            c.pass();
            match c.preview(&ask) {
                Preview::Pending => assert!(t.elapsed() < LONG),
                Preview::Still { still, .. } => return Some(still.rgba[0]),
                _ => return None,
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    c.pass();
    c.preview(&ask);
    while svc.started().is_empty() {
        std::thread::yield_now();
    }
    let slow = identity(&p);
    std::fs::write(&p, png(64, 48, 40)).unwrap();
    answer(&mut c); // whatever it is: of a file that was changing
    assert!(kept.lock().unwrap().is_empty(), "nothing of a file that changed meanwhile is kept");
    let w = c.watch();
    assert_eq!(w.identity("p.png"), Some(slow));
    assert_eq!(w.overtaken(&[("p.png".into(), identity(&p))]), ["p.png"]);
    assert_eq!(answer(&mut c), Some(40));
    assert_eq!((w.overtaken(&[("p.png".into(), identity(&p))]).len(), kept.lock().unwrap().as_slice()), (0, &[identity(&p)][..]));
    // Again and again, of one length, its date put back each time, as fast as they can be written.
    let (old, len) = (std::fs::metadata(&p).unwrap().modified().unwrap(), png(64, 48, 40).len());
    for round in 0..20u8 {
        for v in [120, 121 + round] {
            let mut b = png(64, 48, v);
            b.resize(b.len().max(len), 0);
            std::fs::write(&p, b).unwrap();
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(old).unwrap();
            if v == 120 && round % 2 == 0 {
                w.overtaken(&[("p.png".into(), identity(&p))]);
                c.pass();
                c.preview(&ask); // asked for between the two
            }
        }
        // As the window goes about it: looked at, asked for again while anything is new.
        while { answer(&mut c); !w.overtaken(&[("p.png".into(), identity(&p))]).is_empty() } {}
        assert_eq!(answer(&mut c), Some(121 + round));
    }
    assert!(kept.lock().unwrap().iter().filter(|i| **i == identity(&p)).count() == 1);
}

/// A file on the screen at two sizes (its cell, then its card), changed between the two: the older one is still found out.
#[test]
fn freshgrid_the_older_of_two_pictures_of_one_file_is_found() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("p.png");
    std::fs::write(&p, png(64, 48, 40)).unwrap();
    let mut c = ThumbService::new(Config { deadline: LONG, ..Config::default() }).client(t.path().to_path_buf());
    let ask = |w, h| Ask { path: "p.png".into(), kind: PreviewKind::Picture, max_w: w, max_h: h, max_bytes: 2048, max_lines: 6 };
    let (cell, card) = (ask(24, 18), ask(160, 120));
    let mut get = |a: &Ask| {
        let t = Instant::now();
        loop {
            c.pass();
            if let Preview::Still { still, .. } = c.preview(a) {
                return (still.rgba[0], c.watch());
            }
            assert!(t.elapsed() < LONG);
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    assert_eq!(get(&cell).0, 40);
    std::fs::write(&p, png(64, 48, 90)).unwrap();
    let (v, w) = get(&card);
    let now = [("p.png".to_string(), identity(&p))];
    assert_eq!((v, w.overtaken(&now)), (90, vec!["p.png".to_string()]), "the cell still shows the old one");
    assert_eq!((get(&cell).0, get(&card).0, w.overtaken(&now).len()), (90, 90, 0));
}

/// A picture kept by the rule before this one is made again; one kept by this one is not (HEIF-STREAM-COLOUR, LEDGER SR1834).
#[test]
fn freshgrid_a_picture_made_by_an_older_rule_is_made_again() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("p.png");
    std::fs::write(&p, png(64, 48, 40)).unwrap();
    let now = Config::default().caps.class();
    for (rule, runs, shows) in [(now.rule - 1, 1, 40), (now.rule, 0, 200)] {
        let mut kept = Cache::new(1 << 20);
        let pic = thumb_core::Rgba { w: 64, h: 48, rgba: [200, 200, 200, 255].repeat(64 * 48) };
        kept.put(&identity(&p), Class { rule, ..now }, Thumb::Still { pic, length_ns: None, of: None });
        let svc = ThumbService::over(Config { deadline: LONG, ..Config::default() }, Box::new(kept));
        let mut c = svc.client(t.path().to_path_buf());
        let ask = Ask { path: "p.png".into(), kind: PreviewKind::Picture, max_w: 96, max_h: 72, max_bytes: 2048, max_lines: 6 };
        let t0 = Instant::now();
        let v = loop {
            c.pass();
            if let Preview::Still { still, .. } = c.preview(&ask) {
                break still.rgba[0];
            }
            assert!(t0.elapsed() < LONG);
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!((svc.stats().runs, v), (runs, shows), "rule {rule}");
    }
}

/// FILMS (LEDGER SR1860): the rule of films moved and that of photos did not. A photo kept before it is served as it is, to the byte; a film kept
/// before it is made again, once; a black film was looked through once and is not looked through again.
#[test]
fn films_only_a_films_kept_picture_is_made_again() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("p.png"), png(64, 48, 40)).unwrap();
    let film = concat!(env!("CARGO_MANIFEST_DIR"), "/../../unaos/libs/media/demux_core/tests/data/wpt/vp9.mp4");
    std::fs::copy(film, t.path().join("f.mp4")).unwrap();
    let mut kept = Cache::new(1 << 20);
    let pic: Vec<u8> = (0..64 * 48).flat_map(|i| [i as u8, 1, 2, 255]).collect();
    // As 44651ab56 kept both: by rule 3.
    let old = Class { box_w: 160, box_h: 120, rule: 3 };
    for f in ["p.png", "f.mp4"] {
        let pic = thumb_core::Rgba { w: 64, h: 48, rgba: pic.clone() };
        kept.put(&identity(&t.path().join(f)), old, Thumb::Still { pic, length_ns: None, of: None });
    }
    let svc = ThumbService::over(Config { deadline: LONG, ..Config::default() }, Box::new(kept));
    let get = |f: &str| {
        // Another window each time: nothing but the store remembers.
        let mut c = svc.client(t.path().to_path_buf());
        let ask = Ask { path: f.into(), kind: usage_core::card::kind_of(f).unwrap(), max_w: 160, max_h: 120, max_bytes: 0, max_lines: 0 };
        let t0 = Instant::now();
        loop {
            c.pass();
            if let Preview::Still { still, .. } = c.preview(&ask) {
                break still.rgba;
            }
            assert!(t0.elapsed() < LONG);
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    assert!(get("p.png") == pic && get("p.png") == pic);
    assert_eq!(svc.stats().runs, 0, "the photo is not made again");
    let made = get("f.mp4");
    assert!(made != pic && get("f.mp4") == made);
    assert_eq!(svc.stats().runs, 1, "the film once");
    // A black film: `BLACK`'s every picture is dark.
    std::fs::write(t.path().join("dark.mp4"), black()).unwrap();
    let dark = get("dark.mp4");
    assert!(dark.iter().enumerate().all(|(i, &v)| i % 4 == 3 || v <= 32) && get("dark.mp4") == dark);
    assert_eq!(svc.stats().runs, 2, "looked through once, and that is kept");
}

/// A dark film that is let go of while it is being looked through is not kept as its dark first picture: asked again, it is made whole.
#[test]
fn films_a_search_broken_off_is_not_kept() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    // 4 seconds, 640 x 480, black up to its half, a keyframe twice a second (ffmpeg's testsrc2, as `black.mp4`).
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/dark-then-light.mp4"), t.path().join("f.mp4")).unwrap();
    let ask = Ask { path: "f.mp4".into(), kind: PreviewKind::Film, max_w: 160, max_h: 120, max_bytes: 0, max_lines: 0 };
    // Let go of at every 30th part of the time it takes whole (measured by the first).
    let (mut stopped, mut whole) = (0, Duration::ZERO);
    for step in 0..=30u32 {
        let svc = ThumbService::new(Config { workers: 1, deadline: LONG, ..Config::default() });
        let mut c = svc.client(t.path().to_path_buf());
        c.pass();
        c.preview(&ask);
        while svc.started().is_empty() {
            std::thread::yield_now();
        }
        if whole.is_zero() {
            let t0 = Instant::now();
            while !svc.idle() {
                c.pass();
                c.preview(&ask);
                std::thread::sleep(Duration::from_millis(1));
            }
            whole = t0.elapsed();
            continue;
        }
        std::thread::sleep(whole * step / 30);
        c.pass();
        c.pass(); // nobody wants it
        while !svc.idle() {
            std::thread::yield_now();
        }
        stopped += svc.stats().dropped.min(1);
        let t0 = Instant::now();
        let light = loop {
            c.pass();
            if let Preview::Still { still, .. } = c.preview(&ask) {
                break still.rgba.iter().map(|&v| v as u64).sum::<u64>() / still.rgba.len() as u64;
            }
            assert!(t0.elapsed() < LONG);
            std::thread::sleep(Duration::from_millis(1));
        };
        assert!(light > 100, "let go of at {step} of 30: light {light}");
    }
    assert!(stopped >= 10, "{stopped} were still being made");
}

/// 2 seconds of black, 64 x 48, a keyframe twice a second (made with ffmpeg: `-f lavfi -i color=black:s=64x48:r=10:d=2 -c:v libx264 -g 5`).
fn black() -> Vec<u8> {
    std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/black.mp4")).unwrap()
}

/// What looking costs a window left alone: the process's processor time over `FRESH_SECS` with 48 pictures on the screen.
#[test]
#[ignore = "a measurement: a window left alone"]
fn freshgrid_idle_measure() {
    let _alone = alone();
    let secs: f64 = std::env::var("FRESH_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(60.0);
    let t = tempfile::tempdir().unwrap();
    let small = png(64, 48, 90);
    (0..5000).for_each(|i| std::fs::write(t.path().join(format!("p{i:04}.png")), &small).unwrap());
    std::thread::sleep(Duration::from_millis(50)); // a folder written to this very moment is listed once more
    let cpu = || {
        let t = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
        t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
    };
    let mut f = open(t.path());
    until(&mut f, "the first screen", full);
    let (c, n, t0) = (cpu(), f.looks(), Instant::now());
    while t0.elapsed().as_secs_f64() < secs {
        // As the vessel's loop does with nothing going on.
        if f.waits() {
            f.frame();
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    let (c, n) = (cpu() - c, f.looks() - n);
    println!("MEASURE left alone for {secs} s with 48 pictures of 5,000 on the screen: {:.1} lstat every 2 s, {:.2} ms of processor every 2 s, {:.4} % of one core", n as f64 * 2.0 / secs, c * 2000.0 / secs, c / secs * 100.0);
}

/// FRESH-NO-PICTURE (LEDGER SR1915): "no picture" is an answer of something too. A file that was not there, or was being saved at the very
/// moment it was opened, is looked at again because it is another now; before, that answer was of nothing and stood for ever.
#[test]
fn freshgrid_no_picture_is_not_for_ever() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("p.png");
    let svc = ThumbService::new(Config { deadline: LONG, ..Config::default() });
    let mut c = svc.client(t.path().to_path_buf());
    let w = c.watch();
    let ask = Ask { path: "p.png".into(), kind: PreviewKind::Picture, max_w: 96, max_h: 72, max_bytes: 2048, max_lines: 6 };
    let answer = |c: &mut matrix::thumbs::ThumbClient| {
        let t = Instant::now();
        loop {
            c.pass();
            match c.preview(&ask) {
                Preview::Pending => assert!(t.elapsed() < LONG),
                Preview::Still { still, .. } => return Some(still.rgba[0]),
                _ => return None,
            }
            std::thread::yield_now();
        }
    };
    let now = || {
        use std::os::unix::fs::MetadataExt;
        let m = std::fs::symlink_metadata(&p).unwrap(); // as the window's looker does: [`identity`] opens it, and may be refused in the middle of a save
        vec![("p.png".to_string(), Identity { volume: m.dev(), object: m.ino(), len: m.len(), mtime_ns: matrix::thumbs::mtime_ns(&m), change: matrix::thumbs::change_of(&m) })]
    };
    assert_eq!(answer(&mut c), None, "it is not there");
    std::fs::write(&p, png(64, 48, 40)).unwrap();
    assert_eq!(w.overtaken(&now()), ["p.png"], "it is there now");
    assert_eq!((answer(&mut c), w.overtaken(&now()).len()), (Some(40), 0));
    // Saved without a pause while it is asked for: whatever the answer, it is known of what.
    let done = std::sync::atomic::AtomicBool::new(false);
    let known = std::thread::scope(|s| {
        s.spawn(|| {
            let (a, b) = (png(64, 48, 50), png(65, 48, 60));
            for _ in 0..400 {
                std::fs::write(&p, &a).unwrap();
                std::fs::write(&p, &b).unwrap();
            }
            done.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        let mut known = true;
        while !done.load(std::sync::atomic::Ordering::Relaxed) {
            answer(&mut c);
            known &= w.identity("p.png").is_some();
            w.overtaken(&now());
        }
        known
    });
    assert!(known, "an answer of nothing");
    while { answer(&mut c); !w.overtaken(&now()).is_empty() } {}
    assert_eq!(answer(&mut c), Some(60));
}

/// SURFACE-LEAVE (LEDGER SR1836): a window nobody can see looks at nothing, whatever happens to its folder; when it can be seen again it
/// looks, and shows what changed. One that can be seen and has not the keyboard goes on as before.
#[test]
fn surfaceleave_a_hidden_window_does_not_look() {
    let _alone = alone();
    let d = tempfile::tempdir().unwrap();
    (0..30).for_each(|i| std::fs::write(d.path().join(format!("p{i:02}.png")), png(64, 48, 100 + i)).unwrap());
    std::thread::sleep(Duration::from_millis(50)); // a folder written to this very moment is listed once more
    let mut f = open(d.path());
    let had = |shown, focused, pointer| SMessage::SurfaceState { url: matrix::face::SURFACE.into(), shown, focused, pointer };
    let wait = |f: &mut FinderFace, s| {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(s) {
            if f.waits() {
                f.frame();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    until(&mut f, "the first screen", full);
    f.on(&had(true, false, false));
    assert!(!f.waits(), "nothing on the screen moved for it");
    looks(&mut f, 2);
    f.on(&had(false, false, false));
    wait(&mut f, 1); // a look that was under way
    let (was, looked) = (made(), f.looks());
    std::fs::write(d.path().join("p03.png"), png(64, 48, 250)).unwrap();
    std::fs::write(d.path().join("p99.png"), png(64, 48, 251)).unwrap();
    // Another window's state is not this one's.
    f.on(&SMessage::SurfaceState { url: "other".into(), shown: true, focused: true, pointer: true });
    wait(&mut f, 7);
    assert_eq!((f.looks() - looked, made() - was, names(&f)), (0, 0, 30));
    f.on(&had(true, true, true));
    let t = Instant::now();
    until(&mut f, "what changed meanwhile", |f| names(f) == 31 && grey(f, "p03.png") == Some(250) && grey(f, "p99.png") == Some(251));
    println!("MEASURE hidden 8 s: 0 things looked at; seen again, {} ms until both changes were on the screen, {} looked at", t.elapsed().as_millis(), f.looks() - looked);
    assert_eq!(made() - was, 2);
    // Another folder shown while nobody sees it is not looked at either.
    std::fs::create_dir(d.path().join("sub")).unwrap();
    until(&mut f, "the folder in it", |f| names(f) == 32);
    f.on(&had(false, false, false));
    wait(&mut f, 1);
    let looked = f.looks();
    f.on(&SMessage::BrowserKey("Home".into()));
    f.on(&SMessage::BrowserKey("Return".into()));
    assert_eq!(f.window.folder(), "sub");
    wait(&mut f, 5);
    assert_eq!(f.looks(), looked);
}
