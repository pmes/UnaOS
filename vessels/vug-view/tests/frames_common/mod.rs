// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUG-FRAMES-TRACKED (LEDGER SR1579): where a frame test's picture and words go. A plain `cargo test` writes NOTHING
//! under docs/: [`keep`] writes both under cargo's per-test scratch dir (`CARGO_TARGET_TMPDIR`/frames/<arc>/) and compares the
//! words with the tracked docs/dev/evidence/wave36-seat/<arc>/frames/<name>.txt, the wall-clock seconds of
//! "SOLVED IN <n> S" masked on both sides ([`masked`]; the screen itself keeps showing them).
//!
//! The tracked frames are re-made on purpose only, by the switch `VUG_FRAMES_REMAKE=1`:
//! `VUG_FRAMES_REMAKE=1 cargo test -p vug-view --test study_frames`.

use std::path::{Path, PathBuf};

/// The switch that re-makes the tracked frames (any other value, or none, compares).
const REMAKE: &str = "VUG_FRAMES_REMAKE";

fn tracked(arc: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/evidence/wave36-seat").join(arc).join("frames")
}

/// `words` with every number between "SOLVED IN " and " S" (either case) replaced by `<n>`: the one wall-clock figure the
/// study screen paints.
fn masked(words: &str) -> String {
    const LEAD: &str = "SOLVED IN ";
    words
        .lines()
        .map(|l| {
            let Some(at) = l.to_ascii_uppercase().find(LEAD).map(|i| i + LEAD.len()) else { return format!("{l}\n") };
            let n = l[at..].find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(l.len() - at);
            let tail = &l[at + n..];
            if n == 0 || !tail.to_ascii_uppercase().starts_with(" S") { format!("{l}\n") } else { format!("{}<n>{tail}\n", &l[..at]) }
        })
        .collect()
}

/// Keep a frame of `arc`: written under the target dir and its words held to the tracked ones, or (under the switch) the
/// tracked frame re-made.
pub fn keep(arc: &str, name: &str, png: &[u8], words: &str) {
    let remake = std::env::var(REMAKE).is_ok_and(|v| v == "1");
    let dir = if remake { tracked(arc) } else { Path::new(env!("CARGO_TARGET_TMPDIR")).join("frames").join(arc) };
    std::fs::create_dir_all(&dir).expect("the frames folder");
    std::fs::write(dir.join(format!("{name}.png")), png).expect("write png");
    let txt = dir.join(format!("{name}.txt"));
    std::fs::write(&txt, words).expect("write words");
    if remake {
        return;
    }
    let path = tracked(arc).join(format!("{name}.txt"));
    let want = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e} (a new frame is made with {REMAKE}=1)", path.display()));
    let (got, want) = (masked(words), masked(&want));
    if got != want {
        let first = got.lines().chain(std::iter::repeat("<end>")).zip(want.lines().chain(std::iter::repeat("<end>"))).enumerate();
        let (i, (g, w)) = first.take(got.lines().count().max(want.lines().count())).find(|(_, (g, w))| g != w).expect("a differing line");
        panic!("{name}: line {} of the frame's words changed\n  drawn:   {g}\n  tracked: {w}\n{} against {}; if the change is meant, re-make it with {REMAKE}=1", i + 1, txt.display(), path.display());
    }
}
