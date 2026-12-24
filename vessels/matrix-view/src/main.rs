// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! `matrix-view` — Matrix's file window (BROWSER-CARD-WINDOW, LEDGER SR1829): a folder as a list or by size, a card for
//! whatever the pointer rests on.
//!
//! Like every vessel this binary is wiring and lifecycle only: the window (ONE Quartzite Surface, on AppKit and, with
//! `--features gtk`, on GTK), the loop between it and [`matrix::face::FinderFace`], and the command line. Everything the
//! window shows and does is usage_core's `Window`. What it can do to a file: Delete moves what is selected to the Trash, Ctrl+Z puts it
//! back (MATRIX-VIEW-TRASH, LEDGER SR1855), and in the Trash's own place (`t`) a person can put things back or have them removed for
//! good, after a question that says how many and how much (MATRIX-TRASH-EMPTY, SR1858). F2 gives a thing another name and Ctrl+Shift+N makes a
//! folder (MATRIX-RENAME, SR1917), over nothing. Nothing else in it removes anything.
//!
//! ```text
//! matrix-view [<folder>] [--size WxH]
//! ```

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bandy::{SMessage, Synapse};
use matrix::bin::HostTrash;
use matrix::face::{FinderFace, SURFACE};
use matrix::hands::HostHands;
use tokio::sync::broadcast::{Receiver, error::RecvError};
use usage_core::model::Config;

const USAGE: &str = "usage: matrix-view [<folder>] [--size WxH]";

fn die(msg: &str) -> ! {
    eprintln!("matrix-view: {msg}");
    std::process::exit(2)
}

fn main() {
    let (mut folder, mut size) = (String::from("."), (900, 600));
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                return;
            }
            "--size" => {
                let v = args.next().unwrap_or_default();
                let wh = v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                size = wh.filter(|&(w, h)| (100..=8192).contains(&w) && (100..=8192).contains(&h)).unwrap_or_else(|| die(USAGE));
            }
            _ if a.starts_with('-') => die(USAGE),
            _ => folder = a,
        }
    }
    let root = std::fs::canonicalize(&folder).unwrap_or_else(|e| die(&format!("{folder}: {e}")));
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let config = Config { now, old_days: Some(365), old_min_blocks: 2048, whole_volume: false };
    let mut face = FinderFace::open(root.clone(), config, size.0, size.1).unwrap_or_else(|e| die(&format!("{folder}: {e}")));
    face.trash_in(Box::new(HostTrash::of_person(root.clone())));
    face.hands_in(Box::new(HostHands::new(root.clone())));
    window(face, &root.display().to_string(), size);
}

/// The loop: every message in, and while the window waits for something a frame every 16 ms; what changed goes out.
#[allow(dead_code)]
async fn serve(bus: Synapse, rx: &mut Receiver<SMessage>, face: &mut FinderFace) {
    let mut clock = tokio::time::interval(Duration::from_millis(16));
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut slow = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            m = rx.recv() => match m {
                Ok(m) => {
                    face.on(&m);
                    face.says().into_iter().for_each(|m| bus.fire(m));
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
            // Whether it waits is asked anew: a file on the screen may have changed.
            _ = slow.tick() => {}
            _ = clock.tick(), if face.waits() => {
                if let Some(blit) = face.frame() {
                    bus.fire(blit);
                }
            }
        }
    }
}

#[cfg(any(target_os = "macos", all(target_os = "linux", feature = "gtk")))]
fn window(mut face: FinderFace, title: &str, size: (i32, i32)) {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().expect("tokio runtime");
    let bus = Synapse::new();
    let (b, mut rx) = (bus.clone(), bus.subscribe());
    rt.spawn(async move { serve(b, &mut rx, &mut face).await });
    let tree = quartzite::tetra::TetraNode::Surface { id: SURFACE.into() };
    quartzite::Backend::new_tetra_vessel("org.unaos.matrix", title, (size.0 as f64, size.1 as f64), tree, bus).run();
    rt.shutdown_background();
}

#[cfg(not(any(target_os = "macos", all(target_os = "linux", feature = "gtk"))))]
fn window(_: FinderFace, _: &str, _: (i32, i32)) {
    die(&format!("this build has no window for {SURFACE}; build it with --features gtk"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bandy::TabulaCommand;

    /// What the window has to say reaches the bus, once (MATRIX-VIEW-OPEN, LEDGER SR1833).
    #[tokio::test(flavor = "multi_thread")]
    async fn what_a_person_opens_is_asked_for_on_the_bus() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("notes.txt"), "x").unwrap();
        let config = Config { now: 1, old_days: None, old_min_blocks: 0, whole_volume: false };
        let (bus, mut face) = (Synapse::new(), FinderFace::open(d.path().to_path_buf(), config, 300, 200).unwrap());
        let mut hears = bus.subscribe();
        let (b, mut rx) = (bus.clone(), bus.subscribe());
        let loops = tokio::spawn(async move { serve(b, &mut rx, &mut face).await });
        ["Down", "Return"].iter().for_each(|k| bus.fire(SMessage::BrowserKey((*k).into())));
        let mut asked = 0;
        while let Ok(Ok(m)) = tokio::time::timeout(Duration::from_secs(4), hears.recv()).await {
            asked += matches!(m, SMessage::Tabula(TabulaCommand::EditorOpen { ref path, .. }) if path.ends_with("/notes.txt")) as u32;
        }
        loops.abort();
        assert_eq!(asked, 1);
    }

    /// A Surface is made after the loop began: it asks, as Quartzite's does when it begins to listen (SURFACE-RESEND, LEDGER
    /// SR1835), and gets the window's picture, once, though nobody touches anything. Nothing is sent to nobody meanwhile.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_surface_that_listens_late_is_not_left_blank() {
        let d = tempfile::tempdir().unwrap();
        let config = Config { now: 1, old_days: None, old_min_blocks: 0, whole_volume: false };
        let (bus, mut face) = (Synapse::new(), FinderFace::open(d.path().to_path_buf(), config, 300, 200).unwrap());
        let mut hears = bus.subscribe();
        let (b, mut rx) = (bus.clone(), bus.subscribe());
        let loops = tokio::spawn(async move { serve(b, &mut rx, &mut face).await });
        // How many pictures go out until none has for three seconds; more than four are too many already.
        let mut pictures = async || {
            let mut n = 0;
            while n < 5 && let Ok(Ok(m)) = tokio::time::timeout(Duration::from_secs(3), hears.recv()).await {
                n += matches!(m, SMessage::SurfaceBlit { url, .. } if url == SURFACE) as u32;
            }
            n
        };
        let first = pictures().await;
        bus.fire(SMessage::SurfaceResend { url: SURFACE.into() });
        let late = pictures().await;
        loops.abort();
        assert_eq!((first, late), (1, 1));
    }
}

#[cfg(test)]
mod programs;
