// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! USAGE-REVEAL (LEDGER SR1595; Peter, R140: the by-size view "should integrate with the file browser and be fully
//! interactive"): from the thing pointed at to its row in the file browser. The whole road, as a person takes it: rest
//! on a file, `r`, and the browser stands on its folder with the row selected and on screen, 4,321 rows down a folder
//! of 5,000; the card there is the card here. What is no longer there is refused in words and the by-size view says it
//! is out of date; what the browser leaves out, a link and a vault's file each answer for what they are. The ignored
//! test draws the frames for Peter into `REVEAL_FRAMES`.

mod photos;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use matrix::Finder;
use matrix::finder::{NotRevealed, Revealed};
use matrix::usage::{Routed, UsageView};
use usage_core::browse::{self, Browse, Mode, View};
use usage_core::card::{self, Preview, Previews};
use usage_core::face::{Input, Key, Mods, Target, paint};
use usage_core::held::Held;
use usage_core::model::Config;
use usage_core::treemap::Rect;

const NONE: Mods = Mods { shift: false, cmd: false };
const LIST: View = View { w: 280, h: 600, scroll: 0 };
const GRID: View = View { w: 960, h: 600, scroll: 0 };
const LONG: Duration = Duration::from_secs(120);

fn cfg() -> Config {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    Config { now, old_days: None, old_min_blocks: 0, whole_volume: false }
}

fn view(root: &Path) -> (UsageView, Finder) {
    (UsageView::of_folder(root.to_path_buf(), "", cfg(), 960, 600).unwrap(), Finder::new(root.to_path_buf()))
}

/// Rest the pointer on the cell of `name` until its card shows, then press `r`.
fn rest_and_reveal(v: &mut UsageView, f: &Finder, name: &str, t: &mut u64) -> String {
    let c = v.face.cells().iter().filter(|c| matches!(c.item.target, Target::Node(_)) && c.item.label == name).max_by_key(|c| c.cell.depth).unwrap_or_else(|| panic!("no cell {name}"));
    let (x, y) = c.cell.rect.centre();
    v.input(f, Input::Move { x: 1, y: 5 }, false);
    v.input(f, Input::Move { x, y }, false);
    *t += 1_000;
    v.input(f, Input::Tick { ms: *t }, false);
    assert_eq!(v.face.card.as_ref().expect("a card").content.title, name);
    match v.input(f, Input::Key(Key::Char('r'), NONE), false).as_slice() {
        [Routed::Reveal { path, .. }] => path.clone(),
        o => panic!("{o:?}"),
    }
}

fn on_screen(r: &Revealed, mode: Mode, view: View) -> bool {
    let q = browse::item_rect(mode, view.w, r.at.row);
    q.y >= r.at.scroll && q.y + q.h <= r.at.scroll + view.h
}

/// 5,000 files in `Many`, number 4,321 by far the largest.
fn many(root: &Path) {
    let d = root.join("Many");
    std::fs::create_dir(&d).unwrap();
    for i in 0..5000 {
        std::fs::write(d.join(format!("item-{i:04}.txt")), if i == 4321 { vec![b'x'; 4_000_000] } else { vec![b'x'; 10] }).unwrap();
    }
}

#[test]
fn usagereveal_from_the_card_to_a_row_far_down_a_folder_of_5000() {
    let d = tempfile::tempdir().unwrap();
    many(d.path());
    let (mut v, f) = view(d.path());
    let mut t = 0;
    let path = rest_and_reveal(&mut v, &f, "item-4321.txt", &mut t);
    for (mode, w) in [(Mode::List, LIST), (Mode::Grid, GRID)] {
        let r = v.reveal(&f, &path, mode, w).unwrap();
        assert_eq!((r.listing.path.as_str(), r.rows.len()), ("Many", 5000));
        assert_eq!((r.at.row, r.rows[r.at.row].name.as_str()), (4321, "item-4321.txt"));
        assert!(r.at.scroll > 10 * w.h && on_screen(&r, mode, w), "{mode:?}: far past the first screen, and on it: {:?}", r.at);
        // The browser takes it: the row selected, its card by the same dwell, saying what the by-size view's says.
        let mut b = Browse::new();
        b.reveal(r.at.row, 1_000);
        b.tick(1_000 + browse::DWELL_MS);
        assert_eq!((b.selected(), b.card()), (Some(4321), Some((4321, true))));
        let facts = matrix::StdVolume::new(d.path()).facts(&path).unwrap();
        let (c, _) = browse::row_card(&v.face.usage, &facts, &path);
        assert_eq!((&c.title, &c.facts[0]), (&"item-4321.txt".to_string(), &"Text (TXT)".to_string()));
        assert_eq!(c.path, v.face.card.as_ref().unwrap().content.path);
        // Drawn: the selected row's band is on the screen where the rule put it.
        if mode == Mode::List {
            let px = browse::paint_list(&r.rows, View { scroll: r.at.scroll, ..w }, b.selected(), &|_| None, false, None);
            let q = browse::item_rect(mode, w.w, 4321);
            let at = |y: i32| px[(((y - r.at.scroll + 13) * w.w + 1) * 4) as usize..][..3].to_vec();
            assert_ne!(at(q.y), at(q.y - browse::ROW_H), "the band");
            assert_eq!(at(q.y - browse::ROW_H), at(q.y + browse::ROW_H));
        }
    }
    // By the keyboard alone, the same place: into the folder, down to the row ("Everything else" is
    // the first, the 4,936 small ones together being larger), `r`.
    let (mut k, _) = view(d.path());
    for key in [Key::Down, Key::Enter, Key::Down, Key::Down] {
        k.input(&f, Input::Key(key, NONE), false);
    }
    assert_eq!(k.input(&f, Input::Key(Key::Char('r'), NONE), false), vec![Routed::Reveal { path, folder: "Many".into() }]);
}

#[test]
fn usagereveal_what_is_gone_is_refused_in_words_and_the_view_says_it_is_out_of_date() {
    let gone = "\u{201c}big.txt\u{201d} is no longer there: it was moved or removed after this view was made.";
    // Deleted; moved to another folder; its whole folder gone.
    let ways: [fn(&Path); 3] = [
        |r| std::fs::remove_file(r.join("A/big.txt")).unwrap(),
        |r| std::fs::rename(r.join("A/big.txt"), r.join("B/big.txt")).unwrap(),
        |r| std::fs::remove_dir_all(r.join("A")).unwrap(),
    ];
    for way in ways {
        let d = tempfile::tempdir().unwrap();
        for p in ["A", "B"] {
            std::fs::create_dir(d.path().join(p)).unwrap();
        }
        std::fs::write(d.path().join("A/big.txt"), vec![b'x'; 2_000_000]).unwrap();
        std::fs::write(d.path().join("A/big.txu"), b"a neighbour").unwrap();
        let (mut v, f) = view(d.path());
        let path = rest_and_reveal(&mut v, &f, "big.txt", &mut 0);
        assert!(v.face.stale.is_none());
        way(d.path());
        assert_eq!(v.reveal(&f, &path, Mode::List, LIST), Err(NotRevealed::Gone(gone.into())));
        assert_eq!(v.face.stale.as_deref(), Some(gone));
        assert!(v.face.crumbs().ends_with("out of date; open it again"));
    }
}

#[test]
fn usagereveal_hidden_linked_and_vault_items_answer_for_what_they_are() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    // Build output: there, and never in the browser's list. Not gone, so the view is not out of date.
    std::fs::create_dir(r.join("target")).unwrap();
    std::fs::write(r.join("target/out.bin"), vec![b'x'; 3_000_000]).unwrap();
    std::fs::write(r.join("a.txt"), b"a").unwrap();
    std::os::unix::fs::symlink("a.txt", r.join("z-link.txt")).unwrap();
    let (mut v, f) = view(r);
    match v.reveal(&f, "target", Mode::List, LIST) {
        Err(NotRevealed::Hidden(w)) => assert!(w.contains("does not show \u{201c}target\u{201d}"), "{w}"),
        o => panic!("{o:?}"),
    }
    assert!(v.face.stale.is_none());
    // A link is shown as the row it is, never followed.
    let l = v.reveal(&f, "z-link.txt", Mode::List, LIST).unwrap();
    assert_eq!((l.rows[l.at.row].name.as_str(), l.rows[l.at.row].kind), ("z-link.txt", matrix_core::Kind::Symlink));
    // Out of the browser's root: refused, not looked up.
    assert!(matches!(v.reveal(&f, "../etc/passwd", Mode::List, LIST), Err(NotRevealed::Refused(_))));
    assert!(v.face.stale.is_none());
    // Another root's browser, and a vault's view: this browser cannot open that disk.
    let other = tempfile::tempdir().unwrap();
    std::fs::write(other.path().join("a.txt"), b"not the same file").unwrap();
    assert!(matches!(v.reveal(&Finder::new(other.path().to_path_buf()), "a.txt", Mode::List, LIST), Err(NotRevealed::Refused(_))));
    let mut fs = unafs::UnaFS::format(unafs::MemDevice::new(), 8).unwrap();
    let mut vault = UsageView::of_vault(&mut fs, Config { whole_volume: true, ..cfg() }, 960, 600).unwrap();
    match vault.reveal(&f, "/a.txt", Mode::List, LIST) {
        Err(e @ NotRevealed::Refused(_)) => assert_eq!(e.words(), "The file browser cannot open this disk yet; the by-size view shows its files."),
        o => panic!("{o:?}"),
    }
    assert!(vault.face.stale.is_none());
}

// ---- the frames for Peter (ignored: release, by name) ----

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


fn save(dir: &Path, name: &str, w: i32, h: i32, px: &[u8], words: &str) {
    std::fs::write(dir.join(format!("{name}.png")), gneiss_pal::dsp::image::encode_rgba(w as u32, h as u32, px).unwrap()).unwrap();
    std::fs::write(dir.join(format!("{name}.words.md")), format!("# {name}.png ({w} x {h})\n\n{words}\n")).unwrap();
}

fn says(c: &card::Content) -> String {
    format!("The card:\n\n- {}\n{}", c.title, c.facts.iter().map(|f| format!("- {f}\n")).collect::<String>())
}

#[test]
#[ignore]
fn usagereveal_frames() {
    let out = PathBuf::from(std::env::var("REVEAL_FRAMES").expect("REVEAL_FRAMES: where the frames go"));
    std::fs::create_dir_all(&out).unwrap();
    let d = tempfile::tempdir().unwrap();
    let trip = d.path().join("Trip");
    std::fs::create_dir(&trip).unwrap();
    photos::folder(&trip, 400, 1600, 1200);
    // One photo of the 400 is much larger than the rest, three quarters down the list.
    let big = tempfile::tempdir().unwrap();
    photos::folder(big.path(), 3, 4000, 3000);
    std::fs::remove_file(trip.join("IMG_0300.jpg")).unwrap();
    std::fs::copy(big.path().join("IMG_0002.jpg"), trip.join("IMG_0300.jpg")).unwrap();
    std::fs::write(d.path().join("letter.odt"), vec![7u8; 900_000]).unwrap();
    std::fs::write(d.path().join("notes.txt"), "Notes for Thursday\n- call the plumber\n".repeat(9000)).unwrap();
    let (mut v, f) = view(d.path());
    let mut text = FontText::new();
    let mut t = 0;
    let wait = |v: &mut UsageView| {
        let s = Instant::now();
        while s.elapsed() < LONG {
            v.frame();
            if v.thumbs.as_ref().unwrap().idle() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        v.frame();
    };
    // 1. Resting on the photo: its kind, its share of its own folder, its picture.
    let path = rest_and_reveal(&mut v, &f, "IMG_0300.jpg", &mut t);
    wait(&mut v);
    let c = v.face.card.clone().unwrap();
    save(&out, "1-rest-on-a-photo", 960, 600, &paint(&v.face, Some(&mut text)), &format!("Rested on a photo inside the folder Trip.\n\n{}", says(&c.content)));
    // 2. `r`: the browser stands on its folder, its row selected and on screen, its card beside it.
    let r = v.reveal(&f, &path, Mode::List, View { w: 280, ..LIST }).unwrap();
    let mut b = Browse::new();
    b.reveal(r.at.row, 0);
    b.tick(browse::DWELL_MS);
    let bv = View { scroll: r.at.scroll, ..LIST };
    let mut th = matrix::thumbs::service().client(d.path().to_path_buf());
    let facts = matrix::StdVolume::new(d.path()).facts(&path).unwrap();
    let (cc, l) = browse::row_card(&v.face.usage, &facts, &path);
    let ca = browse::card_ask(&cc, &l).unwrap();
    let asks = b.asks(&r.rows, Mode::List, bv);
    let mut got = std::collections::BTreeMap::new();
    let mut answer = Preview::Pending;
    let s = Instant::now();
    while (got.len() < asks.len() || answer == Preview::Pending) && s.elapsed() < LONG {
        th.pass();
        answer = th.preview(&ca);
        for a in &asks {
            if let Preview::Still { still, .. } = th.preview(a) {
                got.insert(a.path.clone(), still);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let (w, h) = (640, 600);
    let list = browse::paint_list(&r.rows, bv, b.selected(), &|p| got.get(p).cloned(), false, Some(&mut text));
    let mut px = vec![255u8; (w * h * 4) as usize];
    browse::compose(&mut px, w, h, Rect::new(0, 0, LIST.w, h), &list);
    let mut row = browse::item_rect(Mode::List, LIST.w, r.at.row);
    row.y -= r.at.scroll;
    let at = browse::card_rect(row, l.w, l.h, Rect::new(0, 0, w, h));
    browse::compose(&mut px, w, h, at, &card::paint(&cc, &l, Some(&answer), false, Some(&mut text)));
    save(&out, "2-shown-in-the-browser", w, h, &px, &format!("Pressed r: the browser's list opened on Trip, row {} of {}, selected.\n\n{}", r.at.row + 1, r.rows.len(), says(&cc)));
    // 3. A kind the table does not know says so.
    rest_and_reveal(&mut v, &f, "letter.odt", &mut t);
    let c = v.face.card.clone().unwrap();
    save(&out, "3-a-kind-not-known", 960, 600, &paint(&v.face, Some(&mut text)), &format!("Rested on a file of a kind UnaOS does not know.\n\n{}", says(&c.content)));
    // 4. The photo was deleted meanwhile: refused in words, the view out of date.
    std::fs::remove_file(trip.join("IMG_0300.jpg")).unwrap();
    let e = v.reveal(&f, &path, Mode::List, LIST).unwrap_err();
    save(&out, "4-no-longer-there", 960, 600, &paint(&v.face, Some(&mut text)), &format!("Pressed r on a photo that was deleted meanwhile.\n\nThe status line: {}\n\nThe top bar: {}", e.words(), v.face.crumbs()));
}
