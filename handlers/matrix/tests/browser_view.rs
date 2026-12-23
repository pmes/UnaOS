// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BROWSER-CARD (LEDGER SR1786; Peter, R144): the host's browser folder ([`matrix::browser::BrowserView`]) over real files:
//! listed by the Finder, its sizes walked on a thread, its pictures by the service. Rested on a picture, a folder, a
//! text, a film and a file of unknown kind, the ONE card says what it says and never moves. No window shows this browser
//! today: `browsercard_frames` draws its rows and its card with usage_core's own painters, into `CARD_FRAMES`.

#[path = "../../../unaos/libs/media/pixel_core/tests/common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use matrix::Finder;
use matrix::browser::BrowserView;
use usage_core::browse::{self, DWELL_MS, Mode, ROW_H, View};
use usage_core::card::{Open, Preview, facts_with};
use usage_core::model::Config;
use usage_core::treemap::Rect;

const LONG: Duration = Duration::from_secs(120);
const LIST: View = View { w: 260, h: 11 * ROW_H, scroll: 0 };
const WINDOW: Rect = Rect { x: 0, y: 0, w: 600, h: 11 * ROW_H };

/// A folder a person might have: a portrait photo (stored on its side), a film, notes, a folder, and two files of no known kind.
fn folder(d: &Path) {
    use jpeg_synth::*;
    let vector = |rel: &str| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(rel);
    std::fs::write(d.join("portrait.jpg"), write(&Spec { orientation: Some(6), ..Spec::new(1600, 1200, S420, photo) })).unwrap();
    std::fs::copy(vector("unaos/libs/media/demux_core/tests/data/wpt/vp9.mp4"), d.join("film.mp4")).unwrap();
    std::fs::write(d.join("notes.txt"), "Thursday\n- call about the tap\n- book the train for the 14th\n\nThe holiday photos are in Trip.\n").unwrap();
    std::fs::write(d.join("not-text.txt"), [0u8, 159, 146, 150].repeat(300)).unwrap();
    std::fs::write(d.join("model.zzz"), vec![3u8; 48_000]).unwrap();
    std::fs::create_dir(d.join("Trip")).unwrap();
    for (n, len) in [("beach.jpg", 900_000), ("hill.jpg", 600_000), ("list.txt", 200), ("map.pdf", 90_000)] {
        std::fs::write(d.join("Trip").join(n), vec![7u8; len]).unwrap();
    }
    std::os::unix::fs::symlink(d.join("portrait.jpg"), d.join("shortcut.jpg")).unwrap();
}

fn config() -> Config {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    Config { now, old_days: None, old_min_blocks: 0, whole_volume: true }
}

fn view(d: &Path) -> BrowserView {
    BrowserView::open(&Finder::new(d.to_path_buf()), "", config(), Mode::List, LIST, WINDOW).unwrap()
}

fn index(v: &BrowserView, name: &str) -> usize {
    v.pane.rows().iter().position(|r| r.name == name).unwrap_or_else(|| panic!("no {name}"))
}

/// Rest on `name` and let frames pass until its card has its last answer: the card's lines, and its rectangle all along.
fn rest(v: &mut BrowserView, name: &str, t: &mut u64) -> (Vec<String>, Option<Preview>) {
    let i = index(v, name);
    let q = v.pane.row_rect(i);
    v.pane.pointer(Some(q.centre()), *t);
    *t += DWELL_MS;
    v.pane.tick(*t);
    let (s, mut rect) = (Instant::now(), None);
    loop {
        v.frame();
        if let Some(c) = v.pane.card() {
            assert_eq!((c.item, c.rect), (i, *rect.get_or_insert(c.rect)), "it never moves");
            let last = c.ask().is_none_or(|_| !matches!(c.answer, None | Some(Preview::Pending)));
            if last && v.thumbs.idle() {
                return (facts_with(&c.content, &c.layout, c.answer.as_ref()), c.answer.clone());
            }
        }
        assert!(s.elapsed() < LONG, "{name}: {:?}", v.pane.card());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn browsercard_says_what_each_thing_is() {
    let d = tempfile::tempdir().unwrap();
    folder(d.path());
    let mut v = view(d.path());
    let t = &mut 1_000;
    let (says, a) = rest(&mut v, "portrait.jpg", t);
    assert_eq!(says[0], "Picture (JPG), 1200 \u{d7} 1600", "as it is shown, not as it is stored");
    assert!(matches!(a, Some(Preview::Still { still, .. }) if (still.w, still.h) == (90, 120)));
    let (says, a) = rest(&mut v, "film.mp4", t);
    assert!(says[0].starts_with("Film (MP4), ") && says[0].contains(" \u{d7} "), "{says:?}");
    assert!(matches!(a, Some(Preview::Still { length_ns: Some(_), .. })));
    let (says, a) = rest(&mut v, "notes.txt", t);
    assert_eq!(says[0], "Text (TXT)");
    let Some(Preview::Lines(l)) = a else { panic!("{a:?}") };
    assert_eq!((l.len(), l[0].as_str(), l[3].as_str()), (5, "Thursday", ""));
    assert_eq!(rest(&mut v, "not-text.txt", t).1, Some(Preview::None), "a text by its name only");
    let (says, a) = rest(&mut v, "Trip", t);
    assert_eq!((says[0].as_str(), a), ("Folder", None));
    assert!(says.iter().any(|l| l == "4 items") && says.iter().any(|l| l.starts_with("Largest: beach.jpg")), "{says:?}");
    let (says, a) = rest(&mut v, "model.zzz", t);
    assert_eq!((says[0].as_str(), a), ("A kind of file UnaOS does not know (ZZZ)", None));
    let (says, a) = rest(&mut v, "shortcut.jpg", t);
    assert_eq!((says[0].as_str(), a), ("Link", None));
    // The rows' own pictures came beside it.
    v.pane.tick(*t + 10_000);
    let s = Instant::now();
    while v.pane.picture("portrait.jpg").is_none() || v.pane.picture("film.mp4").is_none() {
        v.frame();
        assert!(s.elapsed() < LONG);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(v.pane.picture("shortcut.jpg").is_none());
}

#[test]
fn browsercard_revealed_from_the_by_size_view() {
    // The by-size view's `r` opens the browser on the file: the row is selected and its card opens by itself.
    let d = tempfile::tempdir().unwrap();
    folder(d.path());
    let f = Finder::new(d.path().to_path_buf());
    let r = f.reveal("Trip/hill.jpg", Mode::List, LIST).unwrap();
    let mut v = BrowserView::of(&f, r.listing, config(), Mode::List, LIST, WINDOW);
    v.pane.reveal(r.at, 1_000);
    v.pane.tick(1_000 + DWELL_MS);
    let s = Instant::now();
    while v.pane.card().is_none() {
        v.frame();
        assert!(s.elapsed() < LONG);
        std::thread::sleep(Duration::from_millis(5));
    }
    let c = v.pane.card().unwrap();
    assert_eq!((c.content.title.as_str(), c.by_key, v.pane.selected()), ("hill.jpg", true, Some(r.at.row)));
    // Nothing pointed at: nothing is walked, and a folder that is not there is refused.
    let mut idle = view(d.path());
    idle.pane.tick(9_000);
    idle.frame();
    assert!(!idle.walking());
    assert!(BrowserView::open(&f, "no such", config(), Mode::List, LIST, WINDOW).is_err());
}

/// BROWSER-CARD-BIG (LEDGER SR1828) over a real tree: `CARD_TREE`'s folder `big`, from the end of the rest to the first
/// card and to the full one, a frame every 16 ms; the longest frame.
#[test]
#[ignore = "rests on CARD_TREE/big and prints how long its card took"]
fn browsercard_big_measure() {
    let root = PathBuf::from(std::env::var("CARD_TREE").expect("CARD_TREE: a folder that holds `big`"));
    let mut v = view(&root);
    let q = v.pane.row_rect(index(&v, "big"));
    let start = Instant::now();
    let ms = |t: Instant| t.elapsed().as_millis() as u64;
    v.pane.pointer(Some(q.centre()), 0);
    let (mut first, mut longest, mut said) = (None, Duration::ZERO, Vec::new());
    loop {
        v.pane.tick(ms(start));
        let f = Instant::now();
        let new = v.frame();
        longest = longest.max(f.elapsed());
        if let Some(c) = v.pane.card() {
            let at = ms(start) - DWELL_MS;
            if first.is_none() || (new && said.last().is_none_or(|l: &(u64, String)| at > l.0 + 4_000)) {
                said.push((at, c.layout.facts.join(" / ")));
            }
            first.get_or_insert(at);
            if !v.walking() {
                println!("MEASURE first_ms={} full_ms={at} longest_frame_us={}", first.unwrap(), longest.as_micros());
                said.push((at, c.layout.facts.join(" / ")));
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    for (at, s) in said {
        println!("  {at} ms: {s}");
    }
}

struct FontText(font_core::ui::Engine<'static>);

impl usage_core::face::Text for FontText {
    fn text(&mut self, px: &mut [u8], w: u32, h: u32, s: &str, x: i32, baseline: i32, rgba: [u8; 4], clip: (i32, i32)) {
        let ink = ((rgba[0] as u32) << 16) | ((rgba[1] as u32) << 8) | rgba[2] as u32;
        let mut put = |qx: i32, qy: i32, a: u8| {
            if qx < clip.0.max(0) || qx >= clip.1.min(w as i32) || qy < 0 || qy >= h as i32 {
                return;
            }
            let o = ((qy as u32 * w + qx as u32) * 4) as usize;
            for k in 0..3 {
                px[o + k] = ((rgba[k] as u32 * a as u32 + px[o + k] as u32 * (255 - a as u32) + 127) / 255) as u8;
            }
        };
        self.0.draw_with(s.as_bytes(), font_core::ui::Style::new(font_core::ui::Role::Sans, false, 11.0), x as f32, baseline as f32, Some(clip.1 as f32), None, ink, &mut put);
    }
}

/// The repo's Inter as the frames draw their words with it.
fn inter() -> FontText {
    let font: &'static [u8] = Box::leak(std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fonts/inter/InterVariable.ttf")).unwrap().into_boxed_slice());
    let mut e = font_core::ui::Engine::new(8 << 20);
    e.set_px_per_pt(1.0);
    e.add_face("Inter", font_core::ui::Role::Sans, false, font_core::Font::parse(font).unwrap());
    FontText(e)
}

/// `list` (LIST's size) and the card over it, at twice their size.
fn frame(out: &Path, name: &str, list: &[u8], c: &Open<usize>, text: &mut FontText) {
    let (w, h) = (WINDOW.w, WINDOW.h.max(c.rect.y + c.rect.h + 8));
    let mut px = [236u8, 236, 240, 255].repeat((w * h) as usize);
    browse::compose(&mut px, w, h, Rect::new(0, 0, LIST.w, LIST.h), list);
    browse::compose(&mut px, w, h, c.rect, &c.paint(false, Some(text)));
    let at = |i: i32| ((i / (w * 2) / 2 * w + i % (w * 2) / 2) * 4) as usize;
    let big: Vec<u8> = (0..w * h * 4).flat_map(|i| px[at(i)..at(i) + 4].to_vec()).collect();
    std::fs::write(out.join(name), gneiss_pal::dsp::image::encode_rgba(w as u32 * 2, h as u32 * 2, &big).unwrap()).unwrap();
}

/// BROWSER-CARD-BIG (LEDGER SR1828): one very large folder's card as it opens, while it is counted, once it is, and when
/// there is too much in it. The folder is made up in memory; the walk and the card are the browser's own.
#[test]
#[ignore = "writes the frames for Peter into CARD_FRAMES"]
fn browsercard_big_frames() {
    use usage_core::browse::{Known, Pane, Row};
    use usage_core::held::{Costs, Held, MemHeld};
    use usage_core::model::{Budget, Count, build_watched};
    let out = PathBuf::from(std::env::var("CARD_FRAMES").expect("CARD_FRAMES: a folder"));
    let (now, day) = (1_790_000_000u64, 86_400u64);
    let mut m = MemHeld::new(Costs { unit: 512, per_file_blocks: 0, write_margin: 0 });
    for i in 0..300_000u64 {
        let blocks = 2_000 + (i * 7919) % 9_000;
        m.counted(&format!("/Home/Camera backup/IMG_{i:06}.jpg"), blocks, blocks * 512, now - day * (3 + i % 900));
    }
    m.counted("/Home/Letters/to the bank.txt", 9, 4_000, now - day);
    m.counted("/Home/plan.pdf", 700, 350_000, now - day * 3);
    m.facts_mut("/Home/Camera backup").unwrap().mtime = now - 3 * day;
    let config = Config { now, old_days: None, old_min_blocks: 0, whole_volume: false };
    let rows: Vec<Row> = [("Camera backup", matrix_core::Kind::Dir), ("Letters", matrix_core::Kind::Dir), ("plan.pdf", matrix_core::Kind::File)]
        .iter()
        .map(|(n, kind)| Row { path: format!("/Home/{n}"), name: n.to_string(), kind: *kind, depth: 0 })
        .collect();
    let mut text = inter();
    let list = browse::paint_list(&rows, LIST, Some(0), &|_| None, false, Some(&mut text));
    struct NoPictures;
    impl usage_core::card::Previews for NoPictures {
        fn preview(&mut self, _: &usage_core::card::Ask) -> Preview {
            Preview::None
        }
    }
    let facts = m.facts("/Home/Camera backup");
    let mut count = Count::new(m.costs, config);
    let mut p = Pane::new(rows, Mode::List, LIST, WINDOW);
    p.pointer(Some((40, 9)), 0);
    p.tick(DWELL_MS);
    let mut words = String::from("What a very large folder's card says, from its opening to its end. It never moves.\n");
    let mut shot = |p: &Pane, name: &str| {
        let c = p.card().unwrap();
        frame(&out, name, &list, c, &mut text);
        words += &format!("\n{name} ({} x {})\n  {}\n", c.rect.w, c.rect.h, c.layout.facts.join("\n  ").trim_end());
    };
    p.poll(Known::SoFar(&count), &mut |_| facts.clone(), &mut NoPictures);
    shot(&p, "6-big-opens.png");
    let mut said = 0;
    let u = build_watched(&mut m, "/Home", &Budget::default(), config, &mut |path, t| {
        count.note(path, t);
        said += 1;
        if said == 120 {
            p.poll(Known::SoFar(&count), &mut |_| None, &mut NoPictures);
            shot(&p, "7-big-counting.png");
            count.stopped = true;
            p.poll(Known::SoFar(&count), &mut |_| None, &mut NoPictures);
            shot(&p, "9-big-too-much.png");
            count.stopped = false;
        }
    })
    .unwrap();
    p.poll(Known::Whole(&u), &mut |_| None, &mut NoPictures);
    shot(&p, "8-big-whole.png");
    std::fs::write(out.join("words-big.txt"), words).unwrap();
}

/// The five cards for Peter, each beside its row at twice its size, and what each says in words.
#[test]
#[ignore = "writes the frames for Peter into CARD_FRAMES"]
fn browsercard_frames() {
    let out = PathBuf::from(std::env::var("CARD_FRAMES").expect("CARD_FRAMES: a folder"));
    let d = tempfile::tempdir().unwrap();
    folder(d.path());
    let photos = std::env::var("CARD_PHOTO").ok();
    if let Some(p) = &photos {
        std::fs::copy(p, d.path().join("portrait.jpg")).unwrap();
    }
    if let Ok(p) = std::env::var("CARD_FILM") {
        std::fs::copy(p, d.path().join("film.mp4")).unwrap();
    }
    let mut text = inter();
    let mut v = view(d.path());
    let (mut t, mut words) = (1_000, String::from("What each card says (its picture apart).\n"));
    for (k, name) in ["portrait.jpg", "Trip", "notes.txt", "film.mp4", "model.zzz"].into_iter().enumerate() {
        let (says, a) = rest(&mut v, name, &mut t);
        while !v.frame() && (v.pane.picture("portrait.jpg").is_none() || v.pane.picture("film.mp4").is_none()) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let c = v.pane.card().unwrap();
        let list = browse::paint_list(v.pane.rows(), LIST, Some(c.item), &|p| v.pane.picture(p).cloned(), false, Some(&mut text));
        frame(&out, &format!("{}-{}.png", k + 1, ["picture", "folder", "text", "film", "unknown"][k]), &list, c, &mut text);
        words += &format!("\n{name}\n  {}\n", says.join("\n  "));
        if let Some(Preview::Lines(l)) = a {
            words += &format!("  {}\n", l.join("\n  "));
        }
    }
    std::fs::write(out.join("words.txt"), words).unwrap();
}
