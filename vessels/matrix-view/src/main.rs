// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! `matrix-view` — Matrix's file window (BROWSER-CARD-WINDOW, LEDGER SR1829): a folder as a list or by size, a card for
//! whatever the pointer rests on.
//!
//! Like every vessel this binary is wiring and lifecycle only: the window (ONE Quartzite Surface, on AppKit and, with
//! `--features gtk`, on GTK), the loop between it and [`matrix::face::FinderFace`], and the command line. Everything the
//! window shows and does is usage_core's `Window`. It changes no file.
//!
//! ```text
//! matrix-view [<folder>] [--size WxH]
//! ```

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bandy::{SMessage, Synapse};
use matrix::face::{FinderFace, SURFACE};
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
    let face = FinderFace::open(root.clone(), config, size.0, size.1).unwrap_or_else(|e| die(&format!("{folder}: {e}")));
    window(face, &root.display().to_string(), size);
}

/// The loop: every message in, and while the window waits for something a frame every 16 ms; what changed goes out.
#[allow(dead_code)]
async fn serve(bus: Synapse, mut rx: Receiver<SMessage>, mut face: FinderFace) {
    let mut clock = tokio::time::interval(Duration::from_millis(16));
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut slow = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            m = rx.recv() => match m {
                Ok(m) => face.on(&m),
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
            _ = slow.tick() => {} // whether it waits is asked anew: a file on the screen may have changed
            _ = clock.tick(), if face.waits() => {
                if let Some(blit) = face.frame() {
                    bus.fire(blit);
                }
            }
        }
    }
}

#[cfg(any(target_os = "macos", all(target_os = "linux", feature = "gtk")))]
fn window(face: FinderFace, title: &str, size: (i32, i32)) {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().expect("tokio runtime");
    let bus = Synapse::new();
    rt.spawn(serve(bus.clone(), bus.subscribe(), face));
    let tree = quartzite::tetra::TetraNode::Surface { id: SURFACE.into() };
    quartzite::Backend::new_tetra_vessel("org.unaos.matrix", title, (size.0 as f64, size.1 as f64), tree, bus).run();
    rt.shutdown_background();
}

#[cfg(not(any(target_os = "macos", all(target_os = "linux", feature = "gtk"))))]
fn window(_: FinderFace, _: &str, _: (i32, i32)) {
    die(&format!("this build has no window for {SURFACE}; build it with --features gtk"));
}
