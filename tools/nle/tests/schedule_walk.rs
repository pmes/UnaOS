// SPDX-License-Identifier: LGPL-3.0-or-later
//! SCHEDULE-NOT-YET (LEDGER SR1548): `nle schedule` reads no picture times (`schedule::schedule` is `Cadence::Grid`, one
//! step per output tick), so over a cue-less Matroska nobody walked it prints byte for byte what the same pictures print
//! opened by their Cues (every time known at open), and it walks nothing. The print shows grid times for a variable-rate
//! reel on EVERY open: that is the grid cadence, not a lazy-open matter.

use std::path::PathBuf;
use std::process::Command;

use demux_core::build::{self, MkvOptions};

fn nle(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nle")).args(args).output().expect("the built nle runs");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}
fn scratch(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("nle-schedule-walk-{}", std::process::id())).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// 10 s of the test pattern at 24 fps with pictures 100..150 dropped (a variable-rate stretch: the walked pictures are
/// not any grid; the stretch holds picture 99), each picture lasting to the next.
fn film(cues: bool) -> Vec<u8> {
    let mut t = build::test_pattern_track(1, 64, 48, 24, 240, 12);
    let step = t.samples[1].pts - t.samples[0].pts;
    t.samples.retain(|s| !(100 * step..150 * step).contains(&s.pts));
    for i in 0..t.samples.len() - 1 {
        t.samples[i].duration = (t.samples[i + 1].pts - t.samples[i].pts) as u32;
    }
    build::mkv(&[t], &MkvOptions { cues, ..MkvOptions::default() })
}
fn print(name: &str, f: &[u8]) -> (i32, String, String) {
    let p = scratch(name).join("in.mkv");
    std::fs::write(&p, f).unwrap();
    nle(&["schedule", p.to_str().unwrap()])
}

#[test]
fn a_cueless_reels_schedule_prints_as_the_cues_open_and_walks_nothing() {
    let (code, lazy, err) = print("lazy", &film(false));
    let (code_c, cued, err_c) = print("cued", &film(true));
    assert_eq!((code, code_c), (0, 0), "{err} {err_c}");
    assert!(lazy.lines().count() > 240, "a step per tick: {}", lazy.lines().count());
    assert_eq!(lazy, cued, "stdout: byte for byte the Cues open's print");
    assert!(!err.contains("walking") && !err_c.contains("walking"), "nothing walks: {err} {err_c}");
    println!("SCHEDULE-PIN: {} stdout lines equal (unwalked cue-less vs Cues); stderr {:?}", lazy.lines().count(), err.lines().collect::<Vec<_>>());
}
