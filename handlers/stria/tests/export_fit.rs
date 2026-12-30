// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT-FIT (LEDGER SR1460): the editor face asks the one space question before the directory exists, on every
//! start (the verb's and a queued one's); a synthetic volume is handed through the library (`Face::with_room`), never
//! through an environment seam. The host's reader (`HostRoom`) finds the nearest existing ancestor without creating
//! anything and reads the volume a symlink leads to.
#[path = "../../../unaos/libs/test_fetch.rs"]
mod test_fetch;

use std::cell::Cell;
use std::path::{Path, PathBuf};

use stria::nle_export::fit::Room;
use stria::nle_export::{AudioOut, H264Opts, HostRoom, export_size};
use stria::nle_face::{EditorState, Face, PixelOrder, synth_fixture};

thread_local! {
    /// The synthetic volume's free bytes for this test's thread (the face asks on the calling thread).
    static FREE: Cell<Option<u64>> = const { Cell::new(Some(u64::MAX / 4)) };
}

struct Vol;

impl Room for Vol {
    fn free(&self) -> Option<u64> {
        FREE.with(|f| f.get())
    }
    fn costs(&self) -> fit_core::Costs {
        fit_core::Costs { unit: 1, per_file_blocks: 0, write_margin: 0 }
    }
    fn place(&self) -> String {
        String::from("/media/card")
    }
}

fn vol(_: &Path) -> Box<dyn Room> {
    Box::new(Vol)
}

fn dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("export-fit-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn face() -> Face {
    let (tl, src) = synth_fixture();
    Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_room(vol)
}

/// The fixture's default export (`h264 + wav`, qp): its firm need (the WAV, exact) and its loose need (+ the H.264 bound).
fn need() -> (u64, u64) {
    let (tl, src) = synth_fixture();
    let end = tl.end_playing();
    let s = export_size(&tl, 0..end, &src, "h264", &H264Opts::default(), AudioOut::Wav, 1).expect("the fixture renders");
    let firm = s.exact + s.likely.unwrap_or(0);
    (firm, firm + s.at_most.unwrap_or(0))
}

/// Short: refused by its sentence, nothing written, the directory not even made; no job.
#[test]
fn striaexportfit_face_short_writes_nothing() {
    let d = dir("short");
    let (firm, _) = need();
    FREE.with(|f| f.set(Some(firm - 1)));
    let mut f = face();
    assert!(f.verb(&format!("export {}", d.display())));
    let e = f.notes.error.take().expect("the refusal");
    assert!(e.starts_with("export: not enough space: this needs "), "{e}");
    assert!(e.ends_with(". To see what uses the space: amber usage /media/card. To start anyway: add skip-space-check"), "{e}");
    assert!(!f.exporting() && !d.exists(), "nothing started, no directory");
    println!("striaexportfit face short: {e}");
}

/// `skip-space-check`: the same shortfall starts, the pre-run line says so.
#[test]
fn striaexportfit_face_skip_starts() {
    let d = dir("skip");
    let (firm, _) = need();
    FREE.with(|f| f.set(Some(firm - 1)));
    let mut f = face();
    assert!(f.verb(&format!("export {} skip-space-check", d.display())));
    assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
    let note = f.notes.note.clone().expect("the pre-run line");
    assert!(note.starts_with("export: h264 + wav skip-space-check; not enough space (skip-space-check): this needs "), "{note}");
    assert!(note.ends_with(" is free in /media/card; starting"), "{note}");
    assert!(f.wait_export());
    assert!(f.notes.error.take().is_some_and(|l| l.starts_with("export: 35 frames, ")));
    let _ = std::fs::remove_dir_all(&d);
}

/// C4: with room to spare nothing new is said (the SR1419 pre-run line, byte for byte); free not read: silent too.
#[test]
fn striaexportfit_face_room_and_not_read_are_silent() {
    for free in [Some(u64::MAX / 4), None] {
        let d = dir(&format!("room-{}", free.is_some()));
        FREE.with(|f| f.set(free));
        let mut f = face();
        assert!(f.verb(&format!("export {}", d.display())));
        assert_eq!(f.notes.note.as_deref(), Some("export: h264 + wav"), "{free:?}");
        assert!(f.wait_export());
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// Tight (fits, little left) and may-not-fit (only the loose bound short): one line each, and the export starts.
#[test]
fn striaexportfit_face_tight_and_may_not_fit_start() {
    let (firm, loose) = need();
    for (free, head) in [(loose + 1000, "export: h264 + wav; tight on space: "), (firm + 1, "export: h264 + wav; may not fit: up to ")] {
        let d = dir(&format!("tight-{free}"));
        FREE.with(|f| f.set(Some(free)));
        let mut f = face();
        assert!(f.verb(&format!("export {}", d.display())));
        let note = f.notes.note.clone().expect("the pre-run line");
        assert!(note.starts_with(head), "{free}: {note}");
        assert!(f.exporting() && d.exists(), "it starts");
        assert!(f.wait_export());
        let _ = std::fs::remove_dir_all(&d);
        println!("striaexportfit face: {note}");
    }
}

/// C7: a request that fitted when queued and does not when it starts is refused by the same sentence, its directory
/// not made, and the queue moves on to the next one, which starts.
#[test]
fn striaexportfit_face_queued_recheck_moves_on() {
    let (a, b, c) = (dir("q-a"), dir("q-b"), dir("q-c"));
    FREE.with(|f| f.set(Some(u64::MAX / 4)));
    let mut f = face();
    assert!(f.verb(&format!("export {} png", a.display())));
    assert!(f.exporting(), "A runs");
    assert!(f.verb(&format!("export {} raw", b.display())));
    assert!(f.verb(&format!("export {} h264 none", c.display())));
    assert_eq!(f.export_queued(), 2);
    let _ = f.notes.error.take();
    FREE.with(|fr| fr.set(Some(200_000))); // raw + wav no longer fits; h264 with no sound does (its firm need is the movie's boxes)
    // A ends by itself (Esc would drop the queue, SR881); the clock tick reports it and starts the queue.
    let t0 = std::time::Instant::now();
    while !f.notes.error.as_deref().is_some_and(|l| l.contains("; queued ")) {
        f.export_tick();
        assert!(t0.elapsed() < std::time::Duration::from_secs(120), "A reports within two minutes");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let line = f.notes.error.take().expect("A's line and B's refusal");
    assert!(line.contains(&format!("; queued {}: not enough space: this needs ", b.display())), "{line}");
    assert!(!b.exists(), "B's directory is not made");
    assert!(f.exporting() && c.exists(), "the queue moved on: C started");
    assert!(f.wait_export());
    for d in [a, b, c] {
        let _ = std::fs::remove_dir_all(&d);
    }
    println!("striaexportfit face queued: {line}");
}

/// C3: the nearest existing ancestor is read without creating anything; through a symlink the volume read is the one
/// the bytes land on (here a tmpfs); a destination that resolves to nothing is free space not read.
#[test]
fn striaexportfit_host_room_reads_the_landing_volume() {
    let root = dir("hostroom");
    std::fs::create_dir_all(&root).unwrap();
    let dest = root.join("not").join("yet").join("out");
    let r = HostRoom::of(&dest);
    assert_eq!(r.place(), root.display().to_string(), "the nearest existing ancestor");
    assert!(r.free().is_some_and(|b| b > 0));
    assert!(!root.join("not").exists(), "nothing created");
    if Path::new("/dev/shm").is_dir() {
        let link = root.join("shm");
        std::os::unix::fs::symlink("/dev/shm", &link).unwrap();
        let via = HostRoom::of(&link.join("new"));
        let shm = HostRoom::of(Path::new("/dev/shm"));
        assert_eq!(via.place(), link.display().to_string(), "the path as the person named it");
        let (a, b) = (via.free().unwrap(), shm.free().unwrap());
        assert!(a.abs_diff(b) < 16 * 1024 * 1024, "read on the link's volume: {a} vs /dev/shm {b}");
        assert_ne!(via.costs(), fit_core::Costs { unit: 0, per_file_blocks: 0, write_margin: 0 });
    } else {
        test_fetch::skipped("there is no /dev/shm here");
    }
    std::fs::write(root.join("file"), b"x").unwrap();
    let under_file = HostRoom::of(&root.join("file").join("sub"));
    assert_eq!(under_file.free(), None, "under a file: not read, never a refusal");
    let _ = std::fs::remove_dir_all(&root);
}

/// C6 (SR1461): pass 1 writes nothing: held mid first pass, the export's folder holds no `pass1`; the second pass's bytes are
/// unchanged (the corpus pins every two-pass line's files and the `--pass 1` stats file, byte for byte).
#[test]
fn striaexportfit_pass1_makes_no_folder() {
    let d = dir("pass1");
    FREE.with(|f| f.set(Some(u64::MAX / 4)));
    let mut f = face();
    f.export_paused_plan(&d, "h264", 5, stria::nle_face::export_plan_of("bitrate 400 two-pass").unwrap()).unwrap();
    let t0 = std::time::Instant::now();
    while f.export_progress().is_none_or(|(n, _)| n < 5) {
        assert!(t0.elapsed() < std::time::Duration::from_secs(60), "pass 1 reaches its hold");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(d.exists() && !d.join("pass1").exists(), "held in pass 1: no pass1 folder ({:?})", std::fs::read_dir(&d).map(|r| r.flatten().map(|e| e.file_name()).collect::<Vec<_>>()));
    assert!(f.cancel_export());
    assert!(f.wait_export());
    let _ = std::fs::remove_dir_all(&d);
}
