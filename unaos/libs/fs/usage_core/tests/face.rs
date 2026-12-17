// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE INTERACTIVE VIEW (T6, R140) on the UnaFS fixture: a scripted person (point, go in, select in the map and in
//! the list, open the outdated-first list, pick, ask to remove, come back out), the state asserted after EVERY
//! event, every effect asserted (nothing is removed by the view: it only asks). The frames are the evidence of
//! scripted input -> state -> pixels: they are written as PNGs to `USAGE_FRAMES=<dir>` (else under cargo's test tmp
//! dir), label-free plus one labelled set drawn by font_core with the repo's Inter; frame 01's sha256 is pinned (T9).

mod common;
mod pins;
use common::*;

use usage_core::candidates::{CandidateKind, Returns, freed};
use usage_core::face::{Effect, Face, Input, Key, Level, Mode, Mods, Panel, Target, Text, paint};
use usage_core::treemap::Show;

const W: i32 = 960;
const H: i32 = 600;

fn png(px: &[u8], w: i32, h: i32) -> Vec<u8> {
    let mut e = pixel_core::png::encode::PngEncoder::new_rgba(w as u32, h as u32).unwrap();
    let mut out = Vec::new();
    let mut piece = Vec::new();
    for row in px.chunks(w as usize * 4) {
        e.push_row(row).unwrap();
        while e.next_piece(&mut piece) {
            out.extend_from_slice(&piece);
        }
    }
    e.finish().unwrap();
    while e.next_piece(&mut piece) {
        out.extend_from_slice(&piece);
    }
    out
}

fn hex(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// The labelled frames' words: font_core (the one no_std text engine the kernel's own text draws with) over the
/// repo's Inter, blended onto the frame. Test-only; the pinned frames carry no words.
struct FontText(font_core::ui::Engine<'static>);

impl FontText {
    fn new() -> FontText {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../fonts/inter/InterVariable.ttf");
        let bytes: &'static [u8] = Box::leak(std::fs::read(path).expect("fonts/inter").into_boxed_slice());
        let mut e = font_core::ui::Engine::new(8 << 20);
        e.set_px_per_pt(1.0);
        e.add_face("Inter", font_core::ui::Role::Sans, false, font_core::Font::parse(bytes).unwrap());
        FontText(e)
    }
}

impl Text for FontText {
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

struct Frames {
    text: FontText,
    dir: Option<std::path::PathBuf>,
    lines: Vec<String>,
    n: usize,
}

impl Frames {
    fn new() -> Frames {
        let dir = Some(std::env::var_os("USAGE_FRAMES").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("usage-frames")));
        if let Some(d) = &dir {
            std::fs::create_dir_all(d).unwrap();
        }
        Frames { dir, lines: Vec::new(), n: 0, text: FontText::new() }
    }
    fn shot(&mut self, f: &Face, name: &str, did: &str) -> Vec<u8> {
        self.n += 1;
        let bare = png(&paint(f, None), f.w, f.h);
        if let Some(d) = &self.dir {
            let file = format!("frame-{:02}-{name}.png", self.n);
            pins::pin(&format!("usage/{file}"), &bare);
            std::fs::write(d.join(&file), &bare).unwrap();
            let labelled = format!("labelled-{:02}-{name}.png", self.n);
            let bytes = png(&paint(f, Some(&mut self.text)), f.w, f.h);
            pins::pin(&format!("usage/{labelled}"), &bytes);
            std::fs::write(d.join(labelled), bytes).unwrap();
            self.lines.push(format!("| {file} | {did} | {} | {} |", f.crumbs(), f.status()));
        }
        bare
    }
    fn variant(&mut self, f: &Face, name: &str, what: &str) {
        if let Some(d) = &self.dir {
            for (file, bytes) in [(format!("variant-{name}.png"), png(&paint(f, None), f.w, f.h)), (format!("variant-{name}-labelled.png"), png(&paint(f, Some(&mut self.text)), f.w, f.h))] {
                pins::pin(&format!("usage/{file}"), &bytes);
                std::fs::write(d.join(file), bytes).unwrap();
            }
            self.lines.push(format!("| variant-{name}.png | {what} | {} | {} |", f.crumbs(), f.status()));
        }
    }
    fn done(&self) {
        if let Some(d) = &self.dir {
            std::fs::write(d.join("frames-table.md"), self.lines.join("\n") + "\n").unwrap();
        }
    }
}

fn centre_of(f: &Face, path: &str) -> (i32, i32) {
    let c = f
        .cells()
        .iter()
        .filter(|c| matches!(c.item.target, Target::Node(_)) && f.path_of(c.item.target) == Some(path))
        .max_by_key(|c| c.cell.depth)
        .unwrap_or_else(|| panic!("no cell for {path}"));
    c.cell.rect.centre()
}

fn row_y(f: &Face, path: &str) -> i32 {
    let i = f.rows().iter().position(|r| f.path_of(r.target) == Some(path)).unwrap_or_else(|| panic!("no row {path}"));
    f.pane_rect().y + i as i32 * 18 + 9
}

fn press(f: &mut Face, (x, y): (i32, i32), clicks: u8, mods: Mods) -> Vec<Effect> {
    let mut fx = f.input(Input::Press { x, y, clicks, mods });
    fx.extend(f.input(Input::Release { x, y }));
    fx
}

fn click(f: &mut Face, path: &str, clicks: u8, mods: Mods) -> Vec<Effect> {
    let p = centre_of(f, path);
    press(f, p, clicks, mods)
}

const CMD: Mods = Mods { shift: false, cmd: true };
const NONE: Mods = Mods { shift: false, cmd: false };

#[test]
fn a_person_explores_the_volume() {
    let mut fs = volume();
    let u = usage_of(&mut fs);
    let total = u.parts.unwrap().block_count;
    let mut f = Face::new(u, W, H);
    let mut fr = Frames::new();

    // 01: the volume, by kind; the hidden parts drawn where they live.
    assert_eq!(f.level(), Level::Node(0));
    let sum: u64 = f.rows().iter().map(|r| r.weight).sum();
    assert_eq!(sum, total, "the view's level-0 cells are the whole volume");
    assert_eq!(f.crumbs(), "This disk");
    assert_eq!(f.status(), "6.1 MB used of 8.4 MB \u{b7} 2 MB free");
    let frame1 = fr.shot(&f, "open", "opened the by-size view of the disk: every part of it, the free space included");
    assert_eq!(hex(&crypto_core::sha2::sha256(&frame1)), PINNED_FRAME1);

    // 02: into /home, then into una (double clicks).
    assert!(click(&mut f, "/home", 2, NONE).is_empty());
    assert_eq!(f.crumbs(), "This disk \u{203a} home");
    assert!(click(&mut f, "/home/una", 2, NONE).is_empty());
    assert_eq!(f.crumbs(), "This disk \u{203a} home \u{203a} una");
    fr.shot(&f, "home", "went into home, then into una (double click)");

    // 03: point at the old film inside Media: what it is, what it holds, how old.
    let (x, y) = centre_of(&f, "/home/una/Media/holiday-2019.mp4");
    assert!(f.input(Input::Move { x, y }).is_empty());
    assert!(f.status().starts_with("holiday-2019.mp4 \u{b7} 250 KB \u{b7} "), "{}", f.status());
    assert!(f.status().ends_with("changed 3 years ago"), "{}", f.status());
    fr.shot(&f, "hover-film", "pointed at the old holiday film: its size, its share, how long since it changed");

    // 04: into Media.
    press(&mut f, (x, y), 2, NONE);
    assert_eq!(f.crumbs(), "This disk \u{203a} home \u{203a} una \u{203a} Media");
    assert_eq!(f.rows().iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), ["holiday-2019.mp4", "song.mp3", "photo.jpg"]);
    fr.shot(&f, "media", "went into Media: the map and the list show the same three files, largest first");

    // 05: select two in the MAP: the LIST shows both selected.
    click(&mut f, "/home/una/Media/holiday-2019.mp4", 1, NONE);
    click(&mut f, "/home/una/Media/song.mp3", 1, CMD);
    let both: Vec<&str> = f.selected.iter().map(String::as_str).collect();
    assert_eq!(both, ["/home/una/Media/holiday-2019.mp4", "/home/una/Media/song.mp3"]);
    f.input(Input::Move { x: 0, y: H - 1 });
    assert_eq!(f.status(), "2 selected \u{b7} 295 KB");
    fr.shot(&f, "select-two", "clicked the film, Cmd-clicked the song in the map: both are selected in the list too");

    // 06: toggle the song off in the LIST: the map follows.
    let y = row_y(&f, "/home/una/Media/song.mp3");
    let x = f.pane_rect().x + 20;
    press(&mut f, (x, y), 1, CMD);
    assert_eq!(f.selected.len(), 1);
    assert!(f.selected.contains("/home/una/Media/holiday-2019.mp4"));
    fr.shot(&f, "list-toggle", "Cmd-clicked the song in the list: only the film stays selected, in both");

    // Delete ASKS for the Trash (the Finder's interlocked road confirms; nothing is removed here).
    let fx = f.input(Input::Key(Key::Delete, NONE));
    assert_eq!(fx, vec![Effect::Trash(vec!["/home/una/Media/holiday-2019.mp4".into()])]);
    assert_eq!(f.input(Input::Key(Key::Char('r'), NONE)), vec![Effect::Reveal("/home/una/Media/holiday-2019.mp4".into())]);

    // 07: the outdated-first list; pick the Trash and the oldest kept version.
    f.input(Input::Key(Key::Char('c'), NONE));
    assert_eq!(f.panel, Panel::Candidates);
    let lines = f.pane_lines();
    assert_eq!(lines[0], "57 KB \u{b7} Empty the Trash \u{b7} cannot be undone");
    let v = f.cands.iter().position(|c| matches!(c.kind, CandidateKind::Version { seq: 1, .. })).unwrap();
    assert_eq!(lines[v], "4 KB \u{b7} \u{201c}notes.txt\u{201d} \u{b7} a kept version, replaced 3 months ago \u{b7} cannot be undone");
    let pr = f.pane_rect();
    press(&mut f, (pr.x + 20, pr.y + 9), 1, NONE);
    press(&mut f, (pr.x + 20, pr.y + v as i32 * 18 + 9), 1, NONE);
    assert_eq!(f.picked, vec![0, v]);
    let want = freed(&f.usage, &f.cands, &[0, v]);
    assert!(matches!(f.cands[0].returns, Returns::Exact(14))); // old-scan 6 + old-project 8 (two files, two records, its folder and listing)
    assert_eq!(want, 15);
    assert_eq!(f.status(), "2 picked: frees 61 KB. Nothing is removed until you confirm.");
    fr.shot(&f, "candidates", "opened the outdated-first list and picked the Trash and the oldest kept version");
    match f.input(Input::Key(Key::Delete, NONE)).as_slice() {
        [Effect::Plan(p)] => {
            assert_eq!(p.total, want);
            assert_eq!(p.irreversible, vec![0, v]);
        }
        other => panic!("{other:?}"),
    }

    // 08: Esc closes the list, Back comes out of Media.
    f.input(Input::Key(Key::Esc, NONE));
    assert_eq!(f.panel, Panel::List);
    f.input(Input::Key(Key::Back, NONE));
    assert_eq!(f.crumbs(), "This disk \u{203a} home \u{203a} una");
    fr.shot(&f, "back", "pressed Esc to close the list, Back to come out of Media");

    // The variants at the volume's own level.
    press(&mut f, (10, 5), 1, NONE);
    press(&mut f, (10, 5), 1, NONE);
    assert_eq!(f.stack.len(), 1);
    f.selected.clear();
    f.input(Input::Move { x: 0, y: H - 1 });
    fr.variant(&f, "kind", "by kind, the hidden parts where they live (Trash inside the home, versions inside their files)");
    f.input(Input::Key(Key::Char('m'), NONE));
    assert_eq!(f.mode, Mode::Age);
    fr.variant(&f, "age", "by age: changed this week / month / year / longer ago");
    f.input(Input::Key(Key::Char('m'), NONE));
    f.input(Input::Key(Key::Char('h'), NONE));
    assert_eq!(f.show, Show::Separate);
    let labels: Vec<&str> = f.rows().iter().map(|r| r.label.as_str()).collect();
    for part in ["Kept versions", "Trash", "The file system's own share", "Held back for safety", "Free"] {
        assert!(labels.contains(&part), "{part} in {labels:?}");
    }
    assert_eq!(f.rows().iter().map(|r| r.weight).sum::<u64>(), total);
    fr.variant(&f, "hidden-separate", "the hidden parts as their own cells of the disk");
    // Into the kept versions: by file.
    let (x, y) = f.cells().iter().find(|c| c.item.label == "Kept versions").unwrap().cell.rect.centre();
    press(&mut f, (x, y), 2, NONE);
    assert_eq!(f.level(), Level::Versions);
    assert_eq!(f.rows().iter().map(|r| (r.label.as_str(), r.weight)).collect::<Vec<_>>(), [("draft.odt", 2), ("notes.txt", 2)]);
    fr.variant(&f, "versions", "went into Kept versions: which files keep them, and how much");
    f.input(Input::Key(Key::Back, NONE));
    f.input(Input::Key(Key::Char('h'), NONE));
    assert_eq!(f.show, Show::Off);
    fr.variant(&f, "hidden-off", "only the files");
    fr.done();
}

#[test]
fn versions_panel_and_resize() {
    let mut fs = volume();
    let u = usage_of(&mut fs);
    let mut f = Face::new(u, W, H);
    let i = f.usage.find("/home/una/Documents/notes.txt").unwrap();
    f.stack.push(Level::Node(f.usage.find("/home/una/Documents").unwrap()));
    f.relayout();
    click(&mut f, "/home/una/Documents/notes.txt", 1, NONE);
    assert_eq!(f.input(Input::Key(Key::Char('v'), NONE)), vec![Effect::Versions("/home/una/Documents/notes.txt".into())]);
    assert_eq!(f.panel, Panel::Versions(i));
    assert_eq!(f.pane_lines(), ["frees 4 KB \u{b7} replaced 30 days ago \u{b7} was 16 KB", "frees 4 KB \u{b7} replaced 3 months ago \u{b7} was 16 KB"]);
    f.input(Input::Resize { w: 400, h: 300 });
    assert_eq!(f.pane_rect().w, 0, "a narrow face drops the list");
    let a: i64 = f.cells().iter().filter(|c| c.cell.depth == 0).map(|c| c.cell.rect.area()).sum();
    assert_eq!(a, f.map_rect().area());
    // Up / Down walk the list selection.
    f.input(Input::Resize { w: W, h: H });
    f.selected.clear();
    f.input(Input::Key(Key::Down, NONE));
    assert_eq!(f.selected.len(), 1);
}

/// frame-01-open.png, label-free, measured at authoring.
const PINNED_FRAME1: &str = "8ede9d0c2962f24b094ea64029f5a154d92d7e19610d901d7405a3474ac27867";
