// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AMBERUSAGE (SR1358): the Finder's by-size view. The host walk is this handler's own `StdVolume` (a hard link
//! counted once, the sums the host's own `st_blocks`); the view's Delete goes through the Finder's interlock
//! (`NeedsConfirm` first) and, confirmed, lands in trash_core's Trash on a vault THIS TEST built — the only removal.

use std::sync::{Arc, Mutex};

use bandy::state::FsOutcome;
use matrix::Finder;
use matrix::trash::{TrashItem, TrashStore, VaultTrash};
use matrix::usage::{Routed, UsageView};
use unafs::{MemDevice, UnaFS};
use usage_core::face::{Input, Key, Mods, Target};
use usage_core::model::Config;

const NOW: u64 = 1_800_000_000;

fn cfg() -> Config {
    Config { now: NOW, old_days: None, old_min_blocks: 0, whole_volume: false }
}

fn centre(v: &UsageView, path: &str) -> (i32, i32) {
    let f = &v.face;
    f.cells()
        .iter()
        .filter(|c| matches!(c.item.target, Target::Node(_)) && f.path_of(c.item.target) == Some(path))
        .max_by_key(|c| c.cell.depth)
        .unwrap_or_else(|| panic!("no cell {path}"))
        .cell
        .rect
        .centre()
}

#[cfg(unix)]
fn st_blocks(p: &std::path::Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(p).unwrap().blocks()
}

#[cfg(unix)]
#[test]
fn the_host_walk_counts_a_hard_link_once() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    std::fs::create_dir_all(r.join("a")).unwrap();
    std::fs::create_dir_all(r.join("b")).unwrap();
    std::fs::write(r.join("a/one.txt"), vec![1u8; 40_000]).unwrap();
    std::fs::hard_link(r.join("a/one.txt"), r.join("b/same.txt")).unwrap();
    std::fs::write(r.join("big.bin"), vec![2u8; 300_000]).unwrap();
    let v = UsageView::of_folder(r.to_path_buf(), "", cfg(), 800, 500).unwrap();
    let u = &v.face.usage;
    let want = st_blocks(r) + st_blocks(&r.join("a")) + st_blocks(&r.join("b")) + st_blocks(&r.join("a/one.txt")) + st_blocks(&r.join("big.bin"));
    assert_eq!(u.nodes[u.root].blocks, want, "the link's blocks once");
    assert!(u.parts.is_none(), "a host folder states only the folder");
    assert_eq!(v.face.crumbs(), "This folder");
    assert!(v.face.status().ends_with("This computer's free space was not read."), "{}", v.face.status());
}

/// A TrashStore the test can look into after the Finder holds it.
struct Shared(Arc<Mutex<VaultTrash<MemDevice>>>);

impl TrashStore for Shared {
    fn trash(&mut self, path: &str) -> Result<String, String> {
        self.0.lock().unwrap().trash(path)
    }
    fn restore(&mut self, name: &str) -> Result<String, String> {
        self.0.lock().unwrap().restore(name)
    }
    fn empty(&mut self) -> Result<usize, String> {
        self.0.lock().unwrap().empty()
    }
    fn items(&mut self) -> Result<Vec<TrashItem>, String> {
        self.0.lock().unwrap().items()
    }
}

#[test]
fn the_views_delete_goes_through_the_finders_interlock() {
    let mut fs = UnaFS::format(MemDevice::new(), 8).unwrap();
    let root = fs.resolve_path("/").unwrap();
    let h = fs.mkdir(root, "home".into()).unwrap();
    let u = fs.mkdir(h, "una".into()).unwrap();
    let big = fs.create_file(u, "old-film.mp4".into()).unwrap();
    fs.write_data(big, 0, &vec![7u8; 40 * 4096]).unwrap();
    let note = fs.create_file(u, "note.txt".into()).unwrap();
    fs.write_data(note, 0, b"keep me").unwrap();
    let shared = Arc::new(Mutex::new(VaultTrash::new(fs, "una")));
    let mut view = {
        let mut g = shared.lock().unwrap();
        UsageView::of_vault(g.fs(), cfg(), 960, 600).unwrap()
    };
    let t = tempfile::tempdir().unwrap();
    let finder = Finder::with_trash(t.path().to_path_buf(), Box::new(Shared(shared.clone())));
    // Into /home/una, select the film in the map.
    for p in ["/home", "/home/una"] {
        let (x, y) = centre(&view, p);
        assert!(view.input(&finder, Input::Press { x, y, clicks: 2, mods: Mods::default() }, false).is_empty());
    }
    let (x, y) = centre(&view, "/home/una/old-film.mp4");
    view.input(&finder, Input::Press { x, y, clicks: 1, mods: Mods::default() }, false);
    // Delete: the Finder asks first; nothing has moved.
    let asked = view.input(&finder, Input::Key(Key::Delete, Mods::default()), false);
    assert_eq!(asked, vec![Routed::Delete { path: "/home/una/old-film.mp4".into(), outcome: FsOutcome::NeedsConfirm }]);
    assert!(shared.lock().unwrap().items().unwrap().is_empty());
    assert!(shared.lock().unwrap().fs().resolve_path("/home/una/old-film.mp4").is_ok());
    // The person confirms: the ONE Trash, by trash_core.
    let done = view.input(&finder, Input::Key(Key::Delete, Mods::default()), true);
    assert_eq!(done, vec![Routed::Delete { path: "/home/una/old-film.mp4".into(), outcome: FsOutcome::Ok { path: "old-film.mp4".into() } }]);
    let items = shared.lock().unwrap().items().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].origin, "/home/una/old-film.mp4");
    // Reveal names the folder the item is in.
    let r = view.input(&finder, Input::Key(Key::Char('r'), Mods::default()), false);
    assert_eq!(r, vec![Routed::Reveal { path: "/home/una/old-film.mp4".into(), folder: "/home/una".into() }]);
}

// ---- AMBERHOVER (SR1380): the host answers the card's preview hook over the bus roads that exist ----

use bandy::{FacetCommand, FacetImageInfo, FacetZoom, Origin, SMessage};
use matrix::usage::{BusPreviews, Outgoing};
use usage_core::card::{self, Ask, Preview, PreviewKind, Previews};

fn ask(path: &str, kind: PreviewKind) -> Ask {
    Ask { path: path.into(), kind, max_w: 160, max_h: 120, max_bytes: 2048, max_lines: 6 }
}

fn info() -> FacetImageInfo {
    FacetImageInfo {
        path: String::new(),
        format: "png".into(),
        source_width: 800,
        source_height: 600,
        width: 800,
        height: 600,
        orientation: 1,
        colour: String::new(),
        bit_depth: 8,
        has_alpha: true,
        frames: 1,
        bytes: 0,
        edits: 0,
    }
}

fn who() -> Origin {
    Origin::LocalUser("una".to_string())
}

#[test]
fn a_picture_through_facet() {
    let t = tempfile::tempdir().unwrap();
    let mut b = BusPreviews::new(t.path().to_path_buf(), who());
    let a = ask("Pictures/beach.png", PreviewKind::Picture);
    assert_eq!(b.preview(&a), Preview::Pending);
    let out = b.take_outgoing();
    let receipt = match out.as_slice() {
        [Outgoing::Facet(FacetCommand::ImageOpen { receipt_id, path, principal })] => {
            assert_eq!(path, &t.path().join("Pictures/beach.png").to_string_lossy());
            assert_eq!(principal, &who());
            *receipt_id
        }
        other => panic!("{other:?}"),
    };
    // Asked again while Facet works: still Pending, nothing new on the bus.
    assert_eq!(b.preview(&a), Preview::Pending);
    assert!(b.take_outgoing().is_empty());
    b.on_facet(&FacetCommand::ImageOpened { receipt_id: receipt, handle: 7, info: info() });
    match b.take_outgoing().as_slice() {
        [Outgoing::Facet(FacetCommand::ImageRender { handle: 7, width: 160, height: 120, view, .. })] => assert_eq!(view.zoom, FacetZoom::Fit),
        other => panic!("{other:?}"),
    }
    b.on_facet(&FacetCommand::ImageRendered { receipt_id: receipt, handle: 7, width: 160, height: 120, rgba: vec![9; 160 * 120 * 4] });
    assert!(matches!(b.take_outgoing().as_slice(), [Outgoing::Facet(FacetCommand::ImageClose { handle: 7 })]));
    match b.preview(&a) {
        Preview::Still { still, length_ns: None } => assert_eq!((still.w, still.h), (160, 120)),
        other => panic!("{other:?}"),
    }
    // Someone else's answer changes nothing.
    b.on_facet(&FacetCommand::ImageError { receipt_id: receipt + 1, handle: None, message: "x".into() });
    assert!(matches!(b.preview(&a), Preview::Still { .. }));
}

#[test]
fn a_film_and_a_sound_through_stria() {
    let t = tempfile::tempdir().unwrap();
    let mut b = BusPreviews::new(t.path().to_path_buf(), who());
    let a = ask("Films/holiday.mkv", PreviewKind::Film);
    assert_eq!(b.preview(&a), Preview::Pending);
    let url = format!("file://{}", t.path().join("Films/holiday.mkv").display());
    assert!(matches!(b.take_outgoing().as_slice(), [Outgoing::Media(SMessage::MediaPoster { url: u })] if *u == url));
    b.on_media(&SMessage::MediaOpened { url: url.clone(), duration_ns: 125_000_000_000, width: 1920, height: 1080, video: "h264".into(), audio: "aac".into(), real_video: true, audio_clock: false, info: String::new() });
    assert_eq!(b.preview(&a), Preview::Pending, "the length alone is not the poster");
    // A full-size frame is fitted into the box with yuv_core's resampler, aspect kept.
    let (fw, fh) = (1920u32, 1080u32);
    let rgba: Vec<u8> = (0..fw * fh).flat_map(|i| if (i % fw) < fw / 2 { [200, 0, 0, 255] } else { [0, 0, 200, 255] }).collect();
    b.on_media(&SMessage::MediaFrame { url: url.clone(), pts_ns: 0, width: fw, height: fh, rgba, levels: vec![] });
    assert!(matches!(b.take_outgoing().as_slice(), [Outgoing::Media(SMessage::MediaStop { url: u })] if *u == url));
    let got = b.preview(&a);
    match &got {
        Preview::Still { still, length_ns: Some(125_000_000_000) } => {
            assert_eq!((still.w, still.h), (160, 90));
            assert_eq!(&still.rgba[..4], &[200, 0, 0, 255]);
            assert_eq!(&still.rgba[(159 * 4)..(160 * 4)], &[0, 0, 200, 255]);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(card::accept(&a, got.clone()), got, "the card keeps it: it fits the box");
    // A sound: its length, then the session is stopped.
    let s = ask("Music/song.flac", PreviewKind::Sound);
    assert_eq!(b.preview(&s), Preview::Pending);
    let url = format!("file://{}", t.path().join("Music/song.flac").display());
    assert!(matches!(b.take_outgoing().as_slice(), [Outgoing::Media(SMessage::MediaPoster { url: u })] if *u == url));
    b.on_media(&SMessage::MediaOpened { url: url.clone(), duration_ns: 203_000_000_000, width: 0, height: 0, video: String::new(), audio: "flac".into(), real_video: false, audio_clock: true, info: String::new() });
    assert!(matches!(b.take_outgoing().as_slice(), [Outgoing::Media(SMessage::MediaStop { url: u })] if *u == url));
    assert_eq!(b.preview(&s), Preview::Length(203_000_000_000));
}

#[test]
fn a_text_head_is_capped() {
    let t = tempfile::tempdir().unwrap();
    let body: String = (0..500).map(|i| format!("line {i:03} of the notes\n")).collect();
    std::fs::write(t.path().join("notes.txt"), &body).unwrap();
    let mut b = BusPreviews::new(t.path().to_path_buf(), who());
    match b.preview(&ask("notes.txt", PreviewKind::Text)) {
        Preview::Lines(l) => {
            assert_eq!(l.len(), 6);
            assert_eq!(l[0], "line 000 of the notes");
        }
        other => panic!("{other:?}"),
    }
    let vol = matrix::StdVolume::new(t.path().to_path_buf());
    assert_eq!(vol.head("notes.txt", 2048).unwrap().len(), 2048, "never more than the cap");
    assert!(b.take_outgoing().is_empty(), "a text head needs no bus");
    assert_eq!(b.preview(&ask("missing.txt", PreviewKind::Text)), Preview::None);
}

#[test]
fn an_answer_that_never_comes_never_blocks() {
    let t = tempfile::tempdir().unwrap();
    let mut b = BusPreviews::new(t.path().to_path_buf(), who());
    let a = ask("Pictures/slow.png", PreviewKind::Picture);
    let start = std::time::Instant::now();
    for _ in 0..10_000 {
        assert_eq!(b.preview(&a), Preview::Pending);
    }
    assert!(start.elapsed().as_secs() < 5);
    assert_eq!(b.take_outgoing().len(), 1, "one request, however often it is asked");
    // Another item: the first is let go, a new request goes out.
    assert_eq!(b.preview(&ask("Films/f.mkv", PreviewKind::Film)), Preview::Pending);
    assert_eq!(b.take_outgoing().len(), 1);
}

#[test]
fn a_refusal_is_no_preview_and_the_card_keeps_its_facts() {
    let t = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(t.path().join("Pictures")).unwrap();
    std::fs::write(t.path().join("Pictures/broken.png"), vec![0u8; 300_000]).unwrap();
    std::fs::write(t.path().join("Pictures/other.png"), vec![0u8; 9_000]).unwrap();
    let mut v = UsageView::of_folder(t.path().to_path_buf(), "", cfg(), 960, 600).unwrap();
    let mut b = BusPreviews::new(t.path().to_path_buf(), who());
    let (x, y) = centre(&v, "Pictures/broken.png");
    v.face.input(Input::Move { x, y });
    v.face.input(Input::Tick { ms: 10_000 });
    let facts = v.face.card.as_ref().expect("a card").content.facts.clone();
    v.face.poll(&mut b);
    let receipt = match b.take_outgoing().as_slice() {
        [Outgoing::Facet(FacetCommand::ImageOpen { receipt_id, .. })] => *receipt_id,
        other => panic!("{other:?}"),
    };
    b.on_facet(&FacetCommand::ImageError { receipt_id: receipt, handle: None, message: "not a PNG: bad signature".into() });
    v.face.poll(&mut b);
    let c = v.face.card.as_ref().unwrap();
    assert_eq!(c.answer, Some(Preview::None));
    assert_eq!(c.content.facts, facts, "the facts stand");
    assert!(c.content.facts.iter().all(|f| !f.contains("PNG") && !f.contains("signature")), "no error words on the card");
    // Stria's refusal the same way.
    let a = ask("Films/x.mkv", PreviewKind::Film);
    b.preview(&a);
    let url = format!("file://{}", t.path().join("Films/x.mkv").display());
    b.on_media(&SMessage::MediaError { url, error: "no such file".into() });
    assert_eq!(b.preview(&a), Preview::None);
}
