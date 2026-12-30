// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FINDERTHUMBS (SR1499): ONE thumbnail service per process, a client per screen. Two clients never cancel each
//! other's asks; the service takes the newest pass's asks first (what just came into view), nearest first within a
//! pass; a busy client never starves another (round robin, stated on `ThumbService`); a client keeps at most
//! CLIENT_ASKS wanted; the by-size view's client is the process's service; and a browser scrolling a 5,000-photo
//! folder under usage_core's settle asks nothing while it moves, drops what scrolled away, runs at most `workers` jobs and
//! fills the bottom once it stops. Every fixture lives in a fresh test directory.

mod photos;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use matrix::thumbs::{CLIENT_ASKS, Config, ThumbClient, ThumbService, service};
use matrix::usage::UsageView;
use usage_core::browse::{self, Browse, Mode, Row, View};
use usage_core::card::{Ask, Preview, PreviewKind, Previews};
use usage_core::model::Config as UsageConfig;

const LONG: Duration = Duration::from_secs(120);

/// This binary's tests run one at a time: each makes its own service (its own worker), and the scroll test measures
/// the face's frame time, which another test's debug-build decode on the same cores would only add noise to.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

fn ask(path: &str) -> Ask {
    Ask { path: path.into(), kind: PreviewKind::Picture, max_w: 24, max_h: 18, max_bytes: 2048, max_lines: 6 }
}

fn png(w: u32, h: u32, seed: u8) -> Vec<u8> {
    let rgba: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| [(x * 255 / w) as u8, (y * 255 / h) as u8, seed, 255])).collect();
    gneiss_pal::dsp::image::encode_rgba(w, h, &rgba).unwrap()
}

/// A PNG of noise: slow to decode in a debug build (a job that is still running when the test acts).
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

fn pictures(dir: &Path, n: usize) {
    for i in 0..n {
        std::fs::write(dir.join(format!("p{i:03}.png")), png(64, 48, i as u8)).unwrap();
    }
}

fn wait(max: Duration, mut f: impl FnMut() -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < max {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    f()
}

fn name_of(p: &str) -> String {
    Path::new(p).file_name().unwrap().to_string_lossy().into_owned()
}

/// Ask until answered (a pass each round, as a face does).
fn answer(c: &mut ThumbClient, a: &Ask) -> Preview {
    let t = Instant::now();
    loop {
        c.pass();
        let p = c.preview(a);
        if p != Preview::Pending || t.elapsed() > LONG {
            return p;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
}

#[test]
fn finderthumbs_two_clients_never_cancel_each_other() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("slow.png"), noise_png(1400, 1400)).unwrap();
    pictures(t.path(), 4);
    let svc = ThumbService::new(Config { deadline: LONG, ..Config::default() });
    let mut map = svc.client(t.path().to_path_buf());
    let mut browser = svc.client(t.path().to_path_buf());
    // The map wants a slow picture; it starts.
    map.pass();
    assert_eq!(map.preview(&ask("/slow.png")), Preview::Pending);
    assert!(wait(LONG, || svc.started().len() == 1));
    // The browser asks, scrolls away (its asks go stale) and asks nothing: none of it touches the map's ask.
    browser.pass();
    browser.preview(&ask("/p000.png"));
    browser.pass();
    browser.pass();
    assert_eq!(browser.wanted(), 0, "the browser's own stale ask is gone");
    match answer(&mut map, &ask("/slow.png")) {
        Preview::Still { .. } => {}
        p => panic!("the map's picture: {p:?}"),
    }
    // The browser's own may have been begun before it scrolled away.
    assert_eq!(svc.stats().dropped, browser.stats().dropped, "nothing the map wanted was stopped by the browser's pass");
    assert_eq!(map.stats().dropped, 0);
    // A queued ask likewise: the map's waits while the browser's passes come and go.
    svc.pause(true);
    map.pass();
    map.preview(&ask("/p001.png"));
    browser.pass();
    browser.preview(&ask("/p002.png"));
    browser.pass();
    browser.pass();
    assert_eq!((map.wanted(), browser.wanted()), (1, 0));
    svc.pause(false);
    assert!(matches!(answer(&mut map, &ask("/p001.png")), Preview::Still { .. }));
    // Both want one file: one job, both answered.
    let before = svc.stats().opens;
    svc.pause(true);
    map.pass();
    map.preview(&ask("/p003.png"));
    browser.pass();
    browser.preview(&ask("/p003.png"));
    svc.pause(false);
    assert!(matches!(answer(&mut map, &ask("/p003.png")), Preview::Still { .. }));
    assert!(matches!(answer(&mut browser, &ask("/p003.png")), Preview::Still { .. }));
    assert_eq!(svc.stats().opens - before, 1, "one open for two clients");
    assert!(svc.stats().max_running as usize <= Config::default().workers);
}

#[test]
fn finderthumbs_newest_pass_first_nearest_first_within() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    pictures(t.path(), 6);
    let svc = ThumbService::new(Config::default());
    let mut c = svc.client(t.path().to_path_buf());
    svc.pause(true);
    // Pass 1 asks p000, p001 (nearest first); pass 2 asks them again and two that just came into view.
    c.pass();
    c.preview(&ask("/p000.png"));
    c.preview(&ask("/p001.png"));
    c.pass();
    c.preview(&ask("/p002.png"));
    c.preview(&ask("/p000.png"));
    c.preview(&ask("/p001.png"));
    c.preview(&ask("/p003.png"));
    svc.pause(false);
    assert!(c.settle(LONG));
    let order: Vec<String> = svc.started().iter().map(|p| name_of(p)).collect();
    assert_eq!(order, ["p002.png", "p003.png", "p000.png", "p001.png"], "the newest pass first (LIFO), nearest first within it");
}

#[test]
fn finderthumbs_a_busy_client_never_starves_another() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    pictures(t.path(), 70);
    let svc = ThumbService::new(Config::default());
    let mut browser = svc.client(t.path().to_path_buf());
    let mut map = svc.client(t.path().to_path_buf());
    svc.pause(true);
    browser.pass();
    for i in 0..70 {
        browser.preview(&ask(&format!("/p{i:03}.png")));
    }
    assert_eq!(browser.wanted(), 70, "all a window shows is wanted (SR1608: at a ceiling of 64 the rest never came)");
    map.pass();
    map.preview(&ask("/p069.png"));
    map.preview(&ask("/p068.png"));
    svc.pause(false);
    assert!(browser.settle(LONG) && map.settle(LONG));
    let order: Vec<String> = svc.started().iter().map(|p| name_of(p)).collect();
    let k = order.iter().position(|p| p == "p069.png").unwrap();
    assert!(k < 2, "the map's newest ask starts within two jobs of a busy browser: {:?}", &order[..4]);
    let k2 = order.iter().position(|p| p == "p068.png").unwrap();
    assert!(k2 < 4, "and its next within the next two: {:?}", &order[..6]);
}

#[test]
fn finderthumbs_the_views_share_the_process_service() {
    let _alone = alone();
    assert!(Arc::ptr_eq(&service(), &service()));
    let t = tempfile::tempdir().unwrap();
    pictures(t.path(), 1);
    let v = UsageView::of_folder(t.path().to_path_buf(), "", UsageConfig { now: 1_800_000_000, old_days: None, old_min_blocks: 0, whole_volume: false }, 480, 320).unwrap();
    assert!(Arc::ptr_eq(v.thumbs.as_ref().unwrap().service(), &service()), "the by-size view asks the process's one service");
    let browser = service().client(t.path().to_path_buf());
    assert!(Arc::ptr_eq(browser.service(), &service()));
}

#[test]
fn finderthumbs_a_client_keeps_at_most_client_asks_wanted() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let svc = ThumbService::new(Config::default());
    let mut c = svc.client(t.path().to_path_buf());
    svc.pause(true);
    c.pass();
    for i in 0..CLIENT_ASKS + 50 {
        c.preview(&ask(&format!("/p{i:04}.png")));
    }
    assert_eq!((c.wanted(), CLIENT_ASKS), (CLIENT_ASKS, 1024));
}

/// The scroll probe of the design, as a test: a 30-row list over 5,000 photos moving 10 rows a frame at 60 fps,
/// resting once half way, then to the bottom, through usage_core's `Browse` (the settle) and one client.
/// MATRIX-SCROLL-BOUND (LEDGER SR1545): what a frame of asks must be is pinned by COUNTS, never by the box's clock: it asks
/// at most the viewport's rows, and it decodes nothing itself (with the worker paused, a rested frame's asks are made and
/// the service has run nothing). Its wall-clock time is printed as a measure (it was a 2 ms assert that went red under a
/// loaded run: 2.049 ms).
#[test]
fn finderthumbs_scroll_5000_photos() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let names = photos::folder(t.path(), 5000, 1600, 1200);
    let rows: Vec<Row> = names.iter().map(|n| Row { path: format!("/{n}"), name: n.clone(), kind: matrix_core::Kind::File, depth: 0 }).collect();
    let svc = ThumbService::new(Config::default());
    let mut c = svc.client(t.path().to_path_buf());
    let mut b = Browse::new();
    let clock = Instant::now();
    let ms = || clock.elapsed().as_millis() as u64;
    let mut view = View { w: 280, h: 30 * browse::ROW_H, scroll: 0 };
    let mut worst = Duration::ZERO;
    let mut most_asks = 0usize;
    let visible = (view.h / browse::ROW_H) as usize;
    let mut frame = |b: &mut Browse, c: &mut ThumbClient, view: View, moved: bool| -> usize {
        let f0 = Instant::now();
        if moved {
            b.scrolled(ms());
        }
        b.tick(ms());
        c.pass();
        let mut shown = 0;
        let asks = b.asks(&rows, Mode::List, view);
        most_asks = most_asks.max(asks.len());
        for a in asks {
            if matches!(c.preview(&a), Preview::Still { .. }) {
                shown += 1;
            }
        }
        worst = worst.max(f0.elapsed());
        std::thread::sleep(Duration::from_millis(16).saturating_sub(f0.elapsed()));
        shown
    };
    let last_top = (5000 - 30) * browse::ROW_H;
    // The fling to half way: nothing asked, nothing made.
    while view.scroll < 2500 * browse::ROW_H {
        view.scroll += 10 * browse::ROW_H;
        assert_eq!(frame(&mut b, &mut c, view, true), 0);
    }
    assert_eq!(svc.stats().runs, 0, "a fling makes nothing");
    assert_eq!(svc.started().len(), 0);
    // A rest of 150 ms: the visible pictures are asked and the worker starts on them. SR1545: first with the worker paused,
    // so a frame that made a thumb itself would show here: the asks are made, the service has run nothing
    svc.pause(true);
    let rest = Instant::now();
    while rest.elapsed() < Duration::from_millis(150) {
        assert_eq!(frame(&mut b, &mut c, view, false), 0, "a frame shows only what the worker made");
    }
    assert!(c.wanted() > 0, "the rested frames asked");
    assert_eq!((svc.stats().runs, svc.started().len()), (0, 0), "a frame of asks decodes nothing itself");
    svc.pause(false);
    let rest = Instant::now();
    while rest.elapsed() < Duration::from_millis(150) {
        frame(&mut b, &mut c, view, false);
    }
    let asked_at_rest = c.wanted() + svc.started().len();
    assert!(asked_at_rest > 0, "the rested viewport asked");
    // Scrolling on: what scrolled away is no longer wanted after the next pass.
    view.scroll += 10 * browse::ROW_H;
    frame(&mut b, &mut c, view, true);
    frame(&mut b, &mut c, view, true);
    assert_eq!(c.wanted(), 0, "the stale asks were dropped");
    while view.scroll < last_top {
        view.scroll = (view.scroll + 10 * browse::ROW_H).min(last_top);
        frame(&mut b, &mut c, view, true);
    }
    let runs_scrolling = svc.stats().runs;
    // The bottom fills once it stops.
    let stop = Instant::now();
    let mut filled = 0;
    while stop.elapsed() < LONG && filled < 30 {
        filled = frame(&mut b, &mut c, view, false);
    }
    let fill_time = stop.elapsed();
    let s = svc.stats();
    println!(
        "FINDERTHUMBS scroll: 5000 rows, longest frame of asks {worst:?} (a measure, not asserted), most asks a frame {most_asks} of {visible} rows; asked at the rest {asked_at_rest}; runs while scrolling {runs_scrolling}; bottom 30 filled in {fill_time:?} after stopping; worker runs {} dropped {} max_running {}",
        s.runs, s.dropped, s.max_running
    );
    assert_eq!(filled, 30, "the bottom filled");
    assert!(most_asks <= visible, "a frame asks at most the viewport's {visible} rows: {most_asks}");
    assert!(s.max_running as usize <= Config::default().workers);
    assert!(runs_scrolling <= asked_at_rest as u64, "nothing made while moving beyond what the rest asked");
}

/// BROWSER-GRID (LEDGER SR1831): what no screen shows yet is made while no screen waits, by all makers but one; what is on the
/// screen, or comes on it, is taken first, however slow the others are.
#[test]
fn browsergrid_what_is_ahead_never_delays_the_screen() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    // Large enough that one takes longer than the tenth of a second below in an optimised build too (`./arroyo host-tests`).
    let slow = noise_png(2800, 2800);
    (0..6).for_each(|i| std::fs::write(t.path().join(format!("slow{i}.png")), &slow).unwrap());
    pictures(t.path(), 4);
    let slows: Vec<Ask> = (0..6).map(|i| ask(&format!("/slow{i}.png"))).collect();
    let seen: Vec<Ask> = (0..4).map(|i| ask(&format!("/p00{i}.png"))).collect();
    let pass = |c: &mut ThumbClient, now: &[Ask], next: &[Ask]| {
        c.pass();
        now.iter().for_each(|a| drop(c.preview(a)));
        c.ahead();
        next.iter().for_each(|a| drop(c.preview(a)));
    };
    let order = |s: &ThumbService| -> Vec<String> { s.started().iter().map(|p| name_of(p)).collect() };
    let service = |workers| ThumbService::new(Config { deadline: LONG, workers, ..Config::default() });
    let svc = service(3);
    let mut c = svc.client(t.path().to_path_buf());
    // Nothing on the screen waits: two of the three makers are at what comes next, the third stays free.
    pass(&mut c, &[], &slows);
    assert!(wait(LONG, || svc.started().len() == 2));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(svc.started().len(), 2, "one maker stays free");
    // The screen asks: all of it is made while the slow ones are still at it or waiting.
    assert!(wait(LONG, || {
        pass(&mut c, &seen, &slows);
        seen.iter().all(|a| c.preview(a) != Preview::Pending)
    }));
    assert_eq!(order(&svc)[..2], ["slow0.png", "slow1.png"]);
    assert_eq!(order(&svc)[2..6].iter().filter(|n| n.starts_with('p')).count(), 4, "{:?}", order(&svc));
    // Turned away from: those not begun are let go of, and those begun are stopped.
    c.pass();
    c.pass();
    assert_eq!(c.wanted(), 0);
    assert!(wait(LONG, || svc.idle()) && svc.started().len() < 10, "{:?}", order(&svc));
    // One that comes on the screen is taken before all that are still ahead, whoever's they are; and with one maker only
    // what is ahead is made too, after everything else.
    for workers in [3, 1] {
        let svc = service(workers);
        let (mut c, mut d) = (svc.client(t.path().to_path_buf()), svc.client(t.path().to_path_buf()));
        svc.pause(true);
        pass(&mut c, &[], &slows);
        pass(&mut c, &slows[5..], &slows[..5]);
        pass(&mut d, &seen[..1], &seen[1..]);
        svc.pause(false);
        assert!(wait(LONG, || svc.started().len() >= 3));
        let first: std::collections::BTreeSet<String> = order(&svc)[..2].iter().cloned().collect();
        assert_eq!(first, ["p000.png".to_string(), "slow5.png".into()].into(), "{workers}");
    }
    // Two are being made for what comes next: one that comes on the screen now has the maker that was kept free.
    let svc = service(3);
    let mut c = svc.client(t.path().to_path_buf());
    pass(&mut c, &[], &slows);
    assert!(wait(LONG, || svc.started().len() == 2) && svc.stats().max_running == 2);
    pass(&mut c, &slows[5..], &slows[..5]);
    assert!(wait(LONG, || svc.started().len() == 3));
    assert_eq!((order(&svc)[2].as_str(), svc.stats().max_running), ("slow5.png", 3));
}

/// MAKERS (LEDGER SR1921): one less than the cores, one to four; and of two, three or four, one stays free of what no screen shows yet.
#[test]
fn makers_by_the_cores_and_one_of_them_free() {
    assert_eq!([1, 2, 4, 8, 16].map(matrix::thumbs::makers), [1, 1, 3, 4, 4]);
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let slow = noise_png(1400, 1400);
    (0..8).for_each(|i| std::fs::write(t.path().join(format!("slow{i}.png")), &slow).unwrap());
    for workers in [2, 3, 4] {
        let svc = ThumbService::new(Config { deadline: LONG, workers, ..Config::default() });
        let mut c = svc.client(t.path().to_path_buf());
        c.pass();
        c.ahead();
        (0..8).for_each(|i| drop(c.preview(&ask(&format!("/slow{i}.png")))));
        assert!(wait(LONG, || svc.started().len() == workers - 1), "{workers}");
        std::thread::sleep(Duration::from_millis(100));
        // Those begun at first may be done by now and others at it: never all of them at once.
        assert_eq!(svc.stats().max_running as usize, workers - 1, "{workers}");
    }
}

/// GRID-ONE-MAKER (LEDGER SR1839): a single maker at something no screen shows yet leaves it for what is on the screen, and comes
/// back to it. What it is at that comes on the screen itself is not left.
#[test]
fn onemaker_the_screen_is_not_kept_waiting_by_what_is_ahead() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let slow = noise_png(800, 800);
    (0..2).for_each(|i| std::fs::write(t.path().join(format!("slow{i}.png")), &slow).unwrap());
    pictures(t.path(), 1);
    let (slow, seen) = ([ask("/slow0.png"), ask("/slow1.png")], ask("/p000.png"));
    let order = |s: &ThumbService| -> Vec<String> { s.started().iter().map(|p| name_of(p)).collect() };
    let service = || ThumbService::new(Config { deadline: LONG, workers: 1, ..Config::default() });
    let pass = |c: &mut ThumbClient, now: &[&Ask]| {
        c.pass();
        now.iter().for_each(|a| drop(c.preview(a)));
        c.ahead();
        slow.iter().filter(|a| !now.contains(a)).for_each(|a| drop(c.preview(a)));
    };
    let svc = service();
    let mut c = svc.client(t.path().to_path_buf());
    pass(&mut c, &[]);
    assert!(wait(LONG, || svc.started().len() == 1));
    pass(&mut c, &[&seen]);
    // Nobody asks again: what was stopped comes back by itself.
    assert!(wait(LONG, || svc.idle()));
    assert_eq!(order(&svc), ["slow0.png", "p000.png", "slow0.png", "slow1.png"]);
    assert!([&slow[0], &slow[1], &seen].iter().all(|a| matches!(c.preview(a), Preview::Still { .. })));
    assert_eq!(svc.stats().dropped, 0);
    // It came on the screen while it was being made, and then another did.
    let svc = service();
    let mut c = svc.client(t.path().to_path_buf());
    pass(&mut c, &[]);
    assert!(wait(LONG, || svc.started().len() == 1));
    pass(&mut c, &[&slow[0]]);
    pass(&mut c, &[&slow[0], &seen]);
    assert!(wait(LONG, || svc.idle()));
    assert_eq!(order(&svc), ["slow0.png", "p000.png", "slow1.png"]);
}

/// The place left for a picture is the size of the picture that then comes (condition of BROWSER-GRID SR1831), for every road
/// a photo takes and at any size of ask.
#[test]
fn browsergrid_the_size_said_is_the_pictures() {
    let _alone = alone();
    let t = tempfile::tempdir().unwrap();
    let names = photos::folder(t.path(), 8, 640, 427);
    std::fs::write(t.path().join("tall.png"), png(90, 700, 4)).unwrap();
    std::fs::write(t.path().join("dot.png"), png(12, 9, 4)).unwrap();
    let svc = ThumbService::new(Config { deadline: LONG, ..Config::default() });
    let mut c = svc.client(t.path().to_path_buf());
    for (w, h) in [(96, 72), (24, 18), (160, 120)] {
        let asks: Vec<Ask> = names.iter().map(String::as_str).chain(["tall.png", "dot.png"]).map(|n| Ask { max_w: w, max_h: h, ..ask(&format!("/{n}")) }).collect();
        let mut c2 = ThumbService::new(Config { deadline: LONG, ..Config::default() }).client(t.path().to_path_buf());
        let mut said = vec![None; asks.len()];
        assert!(wait(LONG, || {
            c2.pass();
            for (a, s) in asks.iter().zip(&mut said) {
                c2.preview(a);
                *s = c2.size(a).or(*s);
            }
            said.iter().all(Option::is_some)
        }));
        for (a, s) in asks.iter().zip(said) {
            let Preview::Still { still, .. } = answer(&mut c, a) else { panic!("{}", a.path) };
            assert_eq!(s, Some((still.w, still.h)), "{} {w}x{h}", a.path);
        }
    }
}
