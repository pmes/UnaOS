// SPDX-License-Identifier: LGPL-3.0-or-later
//! NLE-FROM-MEDIA-AT (LEDGER SR1529): the editor CLI's EDL argument. A media file is laid through its source (stria's
//! `Sources::from_media_at`, the reels' door: its equality with the bytes door is stria tests/media_at.rs); anything else
//! is read whole as an EDL only within `EDL_MAX` (16 MiB): a larger file that is not media by its head is refused by
//! name and never read.

use std::path::PathBuf;
use std::process::Command;

fn nle(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nle")).args(args).output().expect("the built nle runs");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}
fn scratch(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("nle-media-edl-{}", std::process::id())).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_large_file_that_is_not_media_is_refused_unread() {
    let d = scratch("big");
    let p = d.join("big.edl");
    let f = std::fs::File::create(&p).unwrap();
    f.set_len((16 << 20) + 1).unwrap(); // sparse zeros: not media by its head, one byte over the EDL bound
    let ps = p.to_str().unwrap();
    let (code, _, err) = nle(&["schedule", ps]);
    assert_ne!(code, 0, "{err}");
    assert!(err.contains(&format!("{ps}: neither media by its head nor an EDL within 16777216 B (16777217 B): not read")), "{err}");
    // at the bound it is read as an EDL (and refused by the EDL parser, by its own words, not by size)
    f.set_len(16 << 20).unwrap();
    let (code, _, err) = nle(&["schedule", ps]);
    assert_ne!(code, 0);
    assert!(!err.contains("neither media"), "{err}");
}

#[test]
fn a_media_file_is_its_own_timeline_through_its_source() {
    let d = scratch("media");
    let p = d.join("in.mp4");
    std::fs::write(&p, stria::nle::synth_source(0, 50, 25)).unwrap();
    let (code, out, err) = nle(&["schedule", p.to_str().unwrap()]);
    assert_eq!(code, 0, "{err}");
    assert!(out.lines().count() > 1, "{out}");
}
