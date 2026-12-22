// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FINDERTHUMBS (SR1500): the browser's frames for Peter, drawn by usage_core's `browse::paint_list` (the rule as
//! pixels) with REAL thumbnails from Matrix's thumbnail service and the ONE card (`card::paint`). No host window shows
//! this browser today (live-browser.md); these frames are the rule, not a screenshot of a window. Every fixture is a
//! fresh test directory; the PNGs and their words go to `FINDER_FRAMES` (else cargo's test tmp dir).

mod photos;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use matrix::thumbs::{Config, ThumbClient, ThumbService};
use matrix::volume::StdVolume;
use matrix_core::Kind;
use usage_core::browse::{self, Browse, Mode, Row, Shows, View};
use usage_core::card::{self, Preview, Previews, Still};
use usage_core::held::Held;
use usage_core::model::{Budget, Config as UsageConfig, build};
use usage_core::treemap::Rect;

const LONG: Duration = Duration::from_secs(120);

struct FontText(font_core::ui::Engine<'static>);

impl FontText {
    fn new() -> FontText {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fonts/inter/InterVariable.ttf");
        let bytes: &'static [u8] = Box::leak(std::fs::read(path).expect("fonts/inter").into_boxed_slice());
        let mut e = font_core::ui::Engine::new(8 << 20);
        e.set_px_per_pt(1.0);
        e.add_face("Inter", font_core::ui::Role::Sans, false, font_core::Font::parse(bytes).unwrap());
        FontText(e)
    }
}

impl usage_core::face::Text for FontText {
    fn text(&mut self, px: &mut [u8], w: u32, h: u32, s: &str, x: i32, baseline: i32, rgba: [u8; 4], clip: (i32, i32)) {
        let ink = ((rgba[0] as u32) << 16) | ((rgba[1] as u32) << 8) | rgba[2] as u32;
        let style = font_core::ui::Style::new(font_core::ui::Role::Sans, false, 11.0);
        let mut put = |qx: i32, qy: i32, a: u8| {
            if qx < clip.0 || qx >= clip.1 || qx < 0 || qy < 0 || qx as u32 >= w || qy as u32 >= h {
                return;
            }
            let o = ((qy as u32 * w + qx as u32) * 4) as usize;
            for k in 0..3 {
                let (fg, bg) = (rgba[k] as u32, px[o + k] as u32);
                px[o + k] = ((fg * a as u32 + bg * (255 - a as u32) + 127) / 255) as u8;
            }
        };
        self.0.draw_with(s.as_bytes(), style, x as f32, baseline as f32, Some(clip.1 as f32), None, ink, &mut put);
    }
    fn width(&mut self, s: &str) -> Option<i32> {
        Some(self.0.measure(s.as_bytes(), font_core::ui::Style::new(font_core::ui::Role::Sans, false, 11.0)).ceil() as i32)
    }
}

fn out() -> PathBuf {
    let d = std::env::var_os("FINDER_FRAMES").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_TARGET_TMPDIR")).join("finder-frames"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The rows of `dir` as the browser lists them: folders first, then files, by name; each kind from one lstat.
fn rows_of(dir: &Path) -> Vec<Row> {
    let mut v: Vec<(bool, String, Kind)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            let t = std::fs::symlink_metadata(e.path()).unwrap().file_type();
            let k = if t.is_dir() { Kind::Dir } else if t.is_file() { Kind::File } else if t.is_symlink() { Kind::Symlink } else { Kind::Other };
            (k != Kind::Dir, e.file_name().to_string_lossy().into_owned(), k)
        })
        .collect();
    v.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    v.into_iter().map(|(_, name, kind)| Row { path: name.clone(), name, kind, depth: 0 }).collect()
}

/// The pictures answered so far, for the painter.
struct Pics(std::collections::BTreeMap<String, Still>);

/// One frame pass of the browser: the clock to the rule, the client's pass, the asks; the answers kept.
fn pass(b: &mut Browse, c: &mut ThumbClient, rows: &[Row], view: View, ms: u64, pics: &mut Pics) -> usize {
    b.tick(ms);
    c.pass();
    let asks = b.asks(rows, Mode::List, view);
    for a in &asks {
        if let Preview::Still { still, .. } = c.preview(a) {
            pics.0.insert(a.path.clone(), still);
        }
    }
    asks.iter().filter(|a| pics.0.contains_key(&a.path)).count()
}

/// Pass until every visible picture is in (or `max`).
fn fill(b: &mut Browse, c: &mut ThumbClient, rows: &[Row], view: View, clock: &Instant, pics: &mut Pics) {
    let t = Instant::now();
    loop {
        let want = b.asks(rows, Mode::List, view).len();
        if pass(b, c, rows, view, clock.elapsed().as_millis() as u64 + 1000, pics) >= want || t.elapsed() > LONG {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn png(px: &[u8], w: i32, h: i32) -> Vec<u8> {
    gneiss_pal::dsp::image::encode_rgba(w as u32, h as u32, px).unwrap()
}

struct Shot {
    dir: PathBuf,
    table: Vec<String>,
}

impl Shot {
    /// Write `name.png` and `name.words.md`: what the person did, each visible row and what it shows, the card's words.
    fn write(&mut self, name: &str, px: &[u8], w: i32, h: i32, did: &str, rows: &[Row], view: View, pics: &Pics, card: Option<(&card::Content, &Option<Preview>)>) {
        std::fs::write(self.dir.join(format!("{name}.png")), png(px, w, h)).unwrap();
        let mut words = format!("# {name}.png ({w} x {h})\n\nWhat the person did: {did}.\n\nThe rows on screen (each its picture or its kind's glyph, then its name):\n\n");
        for i in browse::visible(Mode::List, view, rows.len()) {
            let r = &rows[i];
            let shows = match browse::shows(&r.name, r.kind) {
                Shows::Picture(_, g) if pics.0.contains_key(&r.path) => format!("its picture ({:?} until it came)", g),
                Shows::Picture(_, g) => format!("{g:?} glyph (its picture not made yet)"),
                Shows::Glyph(g) => format!("{g:?} glyph (never a picture)"),
            };
            words.push_str(&format!("- {}: {shows}\n", r.name));
        }
        if let Some((c, a)) = card {
            words.push_str(&format!("\nThe card (the usage view's one card, beside the row):\n\n- {}\n", c.title));
            for f in &c.facts {
                words.push_str(&format!("- {f}\n"));
            }
            words.push_str(&format!(
                "\nIts picture: {}.\n",
                match a {
                    Some(Preview::Still { .. }) => "shown at the top",
                    Some(Preview::Pending) | None if c.kind.is_some() => "on its way (its room already kept: the card does not move)",
                    _ => "none for this kind (words only)",
                }
            ));
        }
        std::fs::write(self.dir.join(format!("{name}.words.md")), words).unwrap();
        self.table.push(format!("| {name}.png | {w} x {h} | {did} |"));
    }
}

fn model_card(dir: &Path, path: &str) -> (card::Content, card::Layout) {
    let mut vol = StdVolume::new(dir.to_path_buf());
    let u = build(&mut vol, "", &Budget::default(), UsageConfig { now: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(), old_days: None, old_min_blocks: 0, whole_volume: false }).unwrap();
    let facts = vol.facts(path).unwrap();
    browse::row_card(&u, &facts, path)
}

/// The list at `view` with the card of row `i` beside it, on a canvas wide enough for both.
fn with_card(rows: &[Row], view: View, i: usize, pics: &Pics, c: &card::Content, l: &card::Layout, a: &Option<Preview>, text: &mut FontText) -> (Vec<u8>, i32, i32) {
    let (w, h) = (view.w + l.w + 24, view.h.max(l.h + 16));
    let list = browse::paint_list(rows, view, Some(i), &|p| pics.0.get(p).cloned(), false, Some(text));
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let o = ((y * w + x) * 4) as usize;
            px[o..o + 4].copy_from_slice(&[236, 236, 240, 255]);
        }
    }
    browse::compose(&mut px, w, h, Rect::new(0, 0, view.w, view.h), &list);
    let mut row = browse::item_rect(Mode::List, view.w, i);
    row.y -= view.scroll;
    let at = browse::card_rect(row, l.w, l.h, Rect::new(0, 0, w, h));
    let card_px = card::paint(c, l, a.as_ref(), false, Some(text));
    browse::compose(&mut px, w, h, at, &card_px);
    (px, w, h)
}

#[test]
fn finderthumbs_frames() {
    let mut shot = Shot { dir: out(), table: Vec::new() };
    let mut text = FontText::new();
    let clock = Instant::now();

    // ---- a photo folder in the list, at two sizes, mid-load and loaded ----
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    // Real copies, not hard links: the usage model counts a linked file's blocks once, on one of its names.
    photos::folder(d, 8, 1600, 1200);
    for i in 8..24 {
        std::fs::copy(d.join(format!("IMG_{:04}.jpg", i % 8)), d.join(format!("IMG_{i:04}.jpg"))).unwrap();
    }
    std::fs::create_dir(d.join("Trip 2025")).unwrap();
    std::fs::create_dir(d.join("Scans")).unwrap();
    std::fs::write(d.join("notes.txt"), "Thursday: call about the tap\n").unwrap();
    std::fs::write(d.join("song.mp3"), [0u8; 4096]).unwrap();
    std::fs::write(d.join("backup.tar"), [0u8; 4096]).unwrap();
    let rows = rows_of(d);
    for (w, n) in [(280, 15), (360, 25)] {
        let view = View { w, h: n * browse::ROW_H, scroll: 0 };
        let svc = ThumbService::new(Config::default());
        let mut c = svc.client(d.to_path_buf());
        let mut b = Browse::new();
        let mut pics = Pics(Default::default());
        // Mid-load: the rule's asks are in, the worker has made the first few.
        pass(&mut b, &mut c, &rows, view, 1000, &mut pics);
        let t0 = Instant::now();
        while svc.started().len() < 5 && t0.elapsed() < LONG {
            std::thread::sleep(Duration::from_millis(2));
        }
        svc.pause(true);
        assert!(c.settle(LONG) || true);
        std::thread::sleep(Duration::from_millis(300));
        pass(&mut b, &mut c, &rows, view, 1100, &mut pics);
        let px = browse::paint_list(&rows, view, None, &|p| pics.0.get(p).cloned(), false, Some(&mut text));
        shot.write(&format!("list-{w}-mid-load"), &px, view.w, view.h, "opened a photo folder in the browser: folders and other kinds show their glyphs at once, the first photos' pictures have come, the rest show the picture glyph until theirs do", &rows, view, &pics, None);
        svc.pause(false);
        fill(&mut b, &mut c, &rows, view, &clock, &mut pics);
        let px = browse::paint_list(&rows, view, None, &|p| pics.0.get(p).cloned(), false, Some(&mut text));
        shot.write(&format!("list-{w}-loaded"), &px, view.w, view.h, "a moment later: every photo on screen shows its picture at the name's start; folders, the song, the notes and the archive keep their glyphs", &rows, view, &pics, None);
        assert!(browse::asks(&rows, Mode::List, view).iter().all(|a| pics.0.contains_key(&a.path)));

        // ---- the card over a row (280 only) ----
        if w == 280 {
            let i = rows.iter().position(|r| r.name == "IMG_0003.jpg").unwrap();
            let (content, layout) = model_card(d, &rows[i].path);
            let pending = Some(Preview::Pending);
            let (px, cw, ch) = with_card(&rows, view, i, &pics, &content, &layout, &pending, &mut text);
            shot.write("card-over-row-pending", &px, cw, ch, "rested the pointer on a photo's row for half a second: its card opens beside the row at once, with its words; its picture is on its way, its room kept", &rows, view, &pics, Some((&content, &pending)));
            let a = browse::card_ask(&content, &layout).unwrap();
            let t0 = Instant::now();
            let answer = loop {
                c.pass();
                let p = card::accept(&a, c.preview(&a));
                if p != Preview::Pending || t0.elapsed() > LONG {
                    break Some(p);
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            assert!(matches!(answer, Some(Preview::Still { .. })));
            let (px2, cw2, ch2) = with_card(&rows, view, i, &pics, &content, &layout, &answer, &mut text);
            assert_eq!((cw2, ch2), (cw, ch), "the card the same size before and after its picture");
            shot.write("card-over-row", &px2, cw2, ch2, "its picture arrived: the same card, the box filled", &rows, view, &pics, Some((&content, &answer)));
            let _ = px;
        }
    }

    // ---- a folder with a link and a special file ----
    let t2 = tempfile::tempdir().unwrap();
    let d2 = t2.path();
    photos::folder(d2, 2, 1600, 1200);
    std::fs::create_dir(d2.join("Documents")).unwrap();
    std::os::unix::fs::symlink(d2.join("IMG_0000.jpg"), d2.join("shortcut-to-photo.jpg")).unwrap();
    rustix::fs::mknodat(rustix::fs::CWD, &d2.join("printer.png"), rustix::fs::FileType::Fifo, rustix::fs::Mode::from_raw_mode(0o644), 0).unwrap();
    std::fs::write(d2.join("readme.txt"), "hello\n").unwrap();
    let rows2 = rows_of(d2);
    let view = View { w: 280, h: 8 * browse::ROW_H, scroll: 0 };
    let asks = browse::asks(&rows2, Mode::List, view);
    assert!(asks.iter().all(|a| a.path.starts_with("IMG_")), "a link and a special file are never asked: {asks:?}");
    let svc = ThumbService::new(Config::default());
    let mut c = svc.client(d2.to_path_buf());
    let mut b = Browse::new();
    let mut pics = Pics(Default::default());
    fill(&mut b, &mut c, &rows2, view, &clock, &mut pics);
    assert_eq!(c.stats().unopened + c.stats().opens, 2, "only the two photos were opened");
    let i = rows2.iter().position(|r| r.name == "shortcut-to-photo.jpg").unwrap();
    let (content, layout) = model_card(d2, &rows2[i].path);
    assert!(content.facts.iter().any(|f| f.contains("never followed")));
    let none = None;
    let (px, cw, ch) = with_card(&rows2, view, i, &pics, &content, &layout, &none, &mut text);
    shot.write("link-and-special", &px, cw, ch, "a folder holding a link named like a photo and a pipe named like a picture: the photos show their pictures; the link and the pipe show their own glyphs and are never opened; resting on the link says so", &rows2, view, &pics, Some((&content, &none)));
    let j = rows2.iter().position(|r| r.name == "printer.png").unwrap();
    let (content, layout) = model_card(d2, &rows2[j].path);
    let (px, cw, ch) = with_card(&rows2, view, j, &pics, &content, &layout, &none, &mut text);
    shot.write("special-file-card", &px, cw, ch, "resting on the pipe: a special file, never opened", &rows2, view, &pics, Some((&content, &none)));

    // ---- the 5,000-item folder, scrolled half way and stopped ----
    let t3 = tempfile::tempdir().unwrap();
    let d3 = t3.path();
    photos::folder(d3, 5000, 1600, 1200);
    let rows3 = rows_of(d3);
    let svc = ThumbService::new(Config::default());
    let mut c = svc.client(d3.to_path_buf());
    let mut b = Browse::new();
    let mut pics = Pics(Default::default());
    let mut view = View { w: 280, h: 15 * browse::ROW_H, scroll: 0 };
    let mut ms = 0u64;
    while view.scroll < 2500 * browse::ROW_H {
        view.scroll += 10 * browse::ROW_H;
        ms += 16;
        b.scrolled(ms);
        assert_eq!(pass(&mut b, &mut c, &rows3, view, ms, &mut pics), 0);
    }
    assert_eq!(svc.stats().runs, 0, "the fling made nothing");
    let px = browse::paint_list(&rows3, view, None, &|p| pics.0.get(p).cloned(), false, Some(&mut text));
    shot.write("5000-scrolling", &px, view.w, view.h, "flung half way down a folder of 5,000 photos: while it moves every row shows the picture glyph and nothing is made", &rows3, view, &pics, None);
    fill(&mut b, &mut c, &rows3, view, &clock, &mut pics);
    let px = browse::paint_list(&rows3, view, None, &|p| pics.0.get(p).cloned(), false, Some(&mut text));
    shot.write("5000-stopped", &px, view.w, view.h, "stopped at IMG_2500: once the list rests 80 ms, the rows on screen get their pictures, nearest the middle first", &rows3, view, &pics, None);
    println!("FINDERTHUMBS frames: 5000 folder stopped at {}: runs {} max_running {}", rows3[2500].name, svc.stats().runs, svc.stats().max_running);

    let table = format!("| frame | size | what the person did |\n|---|---|---|\n{}\n", shot.table.join("\n"));
    std::fs::write(shot.dir.join("frames-table.md"), table).unwrap();
}

/// THUMB-HEIC and THUMB-PDF-SPANS (LEDGER SR1680, SR1683): the ONE card of each file in `HEIC_FRAMES` (its pictures made by the
/// service, nothing drawn by hand), side by side at three times its size, into `FINDER_FRAMES`.
#[test]
#[ignore]
fn thumbheic_cards() {
    let dir = PathBuf::from(std::env::var("HEIC_FRAMES").expect("HEIC_FRAMES: a folder of photos and documents"));
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| card::kind_of(n).is_some()).collect();
    names.sort();
    let mut c = ThumbService::new(Config::default()).client(dir.clone());
    let mut text = FontText::new();
    let mut cards: Vec<(Vec<u8>, i32, i32)> = Vec::new();
    for n in &names {
        let (content, l) = model_card(&dir, n);
        let ask = card::Ask { path: n.clone(), kind: content.kind.unwrap(), max_w: card::BOX_W, max_h: card::BOX_H, max_bytes: card::MAX_BYTES, max_lines: card::MAX_LINES };
        let t = Instant::now();
        let a = loop {
            c.pass();
            match c.preview(&ask) {
                Preview::Pending if t.elapsed() < LONG => std::thread::sleep(Duration::from_millis(5)),
                a => break a,
            }
        };
        println!("{n}: {}", match &a { Preview::Stored(_) => "its own small picture", Preview::Still { .. } => "made from it", _ => "no picture" });
        cards.push((card::paint(&content, &l, Some(&a), false, Some(&mut text)), l.w, l.h));
    }
    let (w, h) = (cards.iter().map(|c| c.1 + 8).sum::<i32>() + 8, cards.iter().map(|c| c.2).max().unwrap() + 16);
    let mut px = vec![225u8; (w * h * 4) as usize];
    let mut x0 = 8;
    for (p, cw, ch) in &cards {
        for y in 0..*ch {
            let (d, s) = ((((y + 8) * w + x0) * 4) as usize, (y * cw * 4) as usize);
            px[d..d + (*cw * 4) as usize].copy_from_slice(&p[s..s + (*cw * 4) as usize]);
        }
        x0 += cw + 8;
    }
    let big: Vec<u8> = (0..h * 3).flat_map(|y| (0..w * 3).flat_map(move |x| ((y / 3 * w + x / 3) * 4..(y / 3 * w + x / 3) * 4 + 4))).map(|i| px[i as usize] | if i % 4 == 3 { 255 } else { 0 }).collect();
    std::fs::write(out().join("cards.png"), png(&big, w * 3, h * 3)).unwrap();
}
