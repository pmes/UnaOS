// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AMBERUSAGE (SR1358): `amber usage` and `amber fit` on a UnaFS image THIS TEST builds (and on a folder it makes):
//! the parts add up to the disk, the outdated-first list and the plan print, the fit check speaks plainly, the
//! picture of the view is a PNG, and the image is byte-for-byte unchanged after every command (nothing is removed).

use std::path::PathBuf;
use std::process::Command;

use matrix::trash::{TrashStore, VaultTrash};
use sha2::{Digest, Sha256};
use unafs::{MemDevice, UnaFS};

fn dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("amber_usage").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn amber(args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_amber")).args(args).output().unwrap();
    (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

fn sha(p: &std::path::Path) -> String {
    hex::encode(Sha256::digest(std::fs::read(p).unwrap()))
}

/// An 8 MiB UnaFS image: a home with a film, a document with a kept version, an old scan in the Trash.
fn image(d: &std::path::Path) -> PathBuf {
    let mut fs = UnaFS::format(MemDevice::new(), 8).unwrap();
    fs.set_versioning(true);
    let root = fs.resolve_path("/").unwrap();
    let h = fs.mkdir(root, "home".into()).unwrap();
    let u = fs.mkdir(h, "una".into()).unwrap();
    let film = fs.create_file(u, "film.mkv".into()).unwrap();
    fs.write_data(film, 0, &vec![1u8; 300 * 4096]).unwrap();
    let doc = fs.create_file(u, "letter.txt".into()).unwrap();
    fs.write_data(doc, 0, &vec![2u8; 4 * 4096]).unwrap();
    fs.write_data(doc, 0, &vec![3u8; 2 * 4096]).unwrap(); // a kept version of the first two blocks
    let scan = fs.create_file(u, "scan.png".into()).unwrap();
    fs.write_data(scan, 0, &vec![4u8; 20 * 4096]).unwrap();
    let mut v = VaultTrash::new(fs, "una");
    v.trash("/home/una/scan.png").unwrap();
    let p = d.join("disk.unafs");
    std::fs::write(&p, v.fs().device.as_bytes()).unwrap();
    p
}

#[test]
fn usage_prints_the_parts_the_tree_and_the_outdated_first_list() {
    let d = dir("usage");
    let img = image(&d);
    let before = sha(&img);
    let (rc, out, err) = amber(&["usage", img.to_str().unwrap()]);
    assert_eq!(rc, 0, "{err}");
    assert!(out.starts_with("This disk: 8.4 MB, "), "{out}");
    assert!(out.contains("Where the space is (the parts add up to the disk):"), "{out}");
    let together = out.lines().find(|l| l.trim_start().starts_with("Together")).unwrap();
    assert!(together.contains("8.4 MB") && together.ends_with("(exactly)"), "{together}");
    assert!(out.contains("Kept versions"), "{out}");
    assert!(out.contains("film.mkv"), "{out}");
    assert!(out.contains("(and 1 kept versions: 8 KB)"), "{out}");
    assert!(out.contains("[1] Empty the Trash \u{b7} frees 86 KB \u{b7} cannot be undone"), "{out}");
    assert!(out.contains("Nothing was removed."), "{out}");
    for bad in ["inode", "overhead", "reserve "] {
        assert!(!out.to_lowercase().contains(bad), "{bad} in {out}");
    }
    // The plan: nothing removed, each figure cumulative.
    let (rc, out, err) = amber(&["usage", img.to_str().unwrap(), "--plan", "1,3"]);
    assert_eq!(rc, 0, "{err}");
    assert!(out.contains("The plan (nothing is removed; each figure includes the steps before it):"), "{out}");
    assert!(out.contains("  Together: 94 KB."), "{out}");
    assert!(out.contains("  Cannot be undone: step 1, 2."), "{out}");
    let (rc, _, err) = amber(&["usage", img.to_str().unwrap(), "--plan", "9"]);
    assert_eq!(rc, 2, "an unknown candidate is refused: {err}");
    // --blocks shows the counts.
    let (_, out, _) = amber(&["usage", img.to_str().unwrap(), "--blocks"]);
    assert!(out.contains("(2048 blocks)"), "{out}");
    assert_eq!(sha(&img), before, "the image is unchanged");
}

#[test]
fn the_picture_of_the_view() {
    let d = dir("png");
    let img = image(&d);
    let before = sha(&img);
    let png = d.join("view.png");
    let (rc, out, err) = amber(&["usage", img.to_str().unwrap(), "--png", png.to_str().unwrap(), "--script", "open:/home;open:/home/una;select:/home/una/film.mkv"]);
    assert_eq!(rc, 0, "{err}");
    assert!(out.ends_with(&format!("The view is in {}.\n", png.display())), "{out}");
    let bytes = std::fs::read(&png).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(hex::encode(Sha256::digest(&bytes)), PINNED_VIEW);
    let (rc, _, err) = amber(&["usage", img.to_str().unwrap(), "--png", png.to_str().unwrap(), "--script", "open:/nowhere"]);
    assert_eq!(rc, 2);
    assert!(err.contains("/nowhere: not on screen"), "{err}");
    assert_eq!(sha(&img), before);
}

/// The view inside una with the film selected: measured at authoring.
const PINNED_VIEW: &str = "d27315f9d8419711aff37b11ec92542356c7821ca8c028f173c0cf8b9172bbda";

#[test]
fn fit_speaks_plainly() {
    let d = dir("fit");
    let img = image(&d);
    let before = sha(&img);
    let (rc, out, err) = amber(&["fit", img.to_str().unwrap(), "--need", "1000000"]);
    assert_eq!(rc, 0, "{err}");
    assert!(out.starts_with("There is room for this.\nThis needs 1 MB."), "{out}");
    let (_, out, _) = amber(&["fit", img.to_str().unwrap(), "--need", "8000000"]);
    assert!(out.starts_with("There is not enough room for this.\n"), "{out}");
    assert!(out.contains("  - Empty the Trash: frees 86 KB. This cannot be undone."), "{out}");
    assert!(out.contains("Nothing here frees enough:"), "{out}");
    let (_, out, _) = amber(&["fit", img.to_str().unwrap(), "--need", "8000000", "--unattended"]);
    assert!(!out.contains("Remove the"), "{out}");
    assert!(out.contains("  - Kept versions hold 8 KB; a person can free them."), "{out}");
    assert_eq!(sha(&img), before);
}

#[test]
fn a_host_folder() {
    let d = dir("folder");
    std::fs::create_dir_all(d.join("a")).unwrap();
    std::fs::write(d.join("a/x.bin"), vec![0u8; 50_000]).unwrap();
    let (rc, out, err) = amber(&["usage", d.to_str().unwrap()]);
    assert_eq!(rc, 0, "{err}");
    assert!(out.starts_with("This folder: "), "{out}");
    assert!(out.lines().next().unwrap().ends_with("This computer's free space was not read."), "{out}");
    assert!(out.contains("x.bin"), "{out}");
    let (_, out, _) = amber(&["fit", d.to_str().unwrap(), "--need", "1000"]);
    assert!(out.contains("This computer's free space was not read."), "{out}");
}
