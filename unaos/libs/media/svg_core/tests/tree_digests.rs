// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10654): the pixels of every SVG in this tree and of the fixtures, pinned by CRC-32 in
//! `tests/tree_digests.txt`, drawn within aarch64's share of the kernel's heap. A budget that takes a line off a good
//! picture fails here. Offline and without fonts, so text is not judged. The CRCs are of 48f9cd707's renders, before there
//! was a budget; `SVGCORE_DIGESTS_WRITE=1` rewrites them after an intended change.
/// To the terminal itself: the harness keeps `println!` to itself when nothing fails.
macro_rules! said {
    ($($a:tt)*) => {{ let _ = std::io::Write::write_all(&mut std::io::stdout(), format!("{}\n", format_args!($($a)*)).as_bytes()); }};
}

mod common;
#[path = "hostile/fixtures.rs"]
mod fixtures;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use svg_core::{Budget, Meter, Options, Svg};

/// Every `.svg` under `dir`, but for what is built or fetched.
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
        let name = e.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with('.') || name.starts_with("target") || e.is_symlink() {
            continue;
        }
        if e.is_dir() {
            walk(&e, out);
        } else if name.ends_with(".svg") {
            out.push(e);
        }
    }
}

#[test]
fn every_svg_in_the_tree_is_drawn_as_it_was() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../.."));
    let mut files = Vec::new();
    walk(root, &mut files);
    let mut all: BTreeMap<String, Vec<u8>> = files.iter().map(|p| (p.strip_prefix(root).unwrap().to_string_lossy().into_owned(), std::fs::read(p).unwrap())).collect();
    all.extend(fixtures::FIXTURES.iter().map(|(n, b)| (format!("fixture:{n}"), fixtures::picture(b))));
    let opts = Options { fonts: None, image_decoder: Some(common::decoder), languages: vec!["en"] };
    let mut now = String::from("# picture\tsize\tcrc32(rgba)\n");
    for (name, b) in &all {
        let m = Meter::new(Budget::of_bytes(16 << 20, Budget::PICTURE_WORK));
        assert!(m.hold(b.len()));
        let s = Svg::parse_with(b, &m).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let (w, h) = s.size();
        let p = s.render_with(w, h, &opts, &m).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(m.stopped(), None, "{name}");
        now += &format!("{name}\t{w}x{h}\t{:08x}\n", common::crc32_of(&p.into_straight()));
    }
    let at = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/tree_digests.txt");
    if std::env::var("SVGCORE_DIGESTS_WRITE").is_ok() {
        std::fs::write(at, now).unwrap();
        said!("NOT RUN svg_core::every_svg_in_the_tree_is_drawn_as_it_was: the digests were written, not compared");
        return;
    }
    let pinned = std::fs::read_to_string(at).unwrap();
    // One that was added since is not judged, and is said; one that is gone or differs is a failure.
    let known = |l: &&str| pinned.lines().any(|p| p.split('\t').next() == l.split('\t').next());
    for l in now.lines().filter(|l| !known(l)) {
        said!("NOT RUN svg_core::every_svg_in_the_tree_is_drawn_as_it_was: {l} is not pinned");
    }
    let wrong: Vec<&str> = pinned.lines().filter(|p| !now.lines().any(|l| l == *p)).collect();
    assert!(wrong.is_empty() && pinned.lines().count() > 24, "not as pinned:\n{}", wrong.join("\n"));
}
