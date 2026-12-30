// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BREP-MESH-STOP (LEDGER SR1991) on the kept parts: what meshing them takes, counted, against what was forecast; the longest stretch between two questions; the stop.

use brep_core::meshwork::QUIET;
use brep_core::{Brep, Tol, mesh_forecast, tessellate, tessellate_counted, tessellate_watched};
use doc_core::{read, replay};
use std::path::{Path, PathBuf};

fn evidence() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat")
}
fn bodies(p: &Path) -> Vec<Brep> {
    let Ok(d) = read(&std::fs::read_to_string(p).unwrap()) else { return vec![] };
    replay(&d, d.tol).bodies.into_iter().map(|b| b.brep).collect()
}
fn parts(d: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            parts(&p, out);
        } else if p.extension().is_some_and(|x| x == "vug") && p.parent().is_some_and(|x| x.ends_with("parts")) {
            out.push(p);
        }
    }
}

/// About a fifth of a second where a look takes 70 ns: under it nobody waits.
const WAIT: u64 = 3_000_000;

/// Every kept part, and the web that leans on an upright post, at 0.1, 0.05 and 0.02 mm: where the work is over [`WAIT`], the forecast is within three times of it, either
/// way; and nowhere is a stretch between two questions longer than the counter's own and one ear's, one row of triangles' over.
#[test]
#[ignore = "every kept part at three chords: run in release"]
fn the_forecast_of_every_kept_part() {
    let mut fs = Vec::new();
    parts(&evidence(), &mut fs);
    fs.sort();
    fs.insert(0, evidence().join("vugfifth/tried/n-leaning-web-upright-boss.vug.txt"));
    let (mut n, mut least, mut most, mut quiet) = (0, f64::MAX, 0.0f64, 0);
    for p in &fs {
        for b in bodies(p) {
            for chord in [0.1, 0.05, 0.02] {
                let t = std::time::Instant::now();
                let said = mesh_forecast(&b, chord, Tol::DEFAULT).unwrap();
                let (asked, t) = (t.elapsed().as_secs_f64(), std::time::Instant::now());
                let (_, work) = tessellate_counted(&b, chord, Tol::DEFAULT).unwrap();
                let took = t.elapsed().as_secs_f64();
                quiet = quiet.max(work.quiet);
                if work.looks < WAIT {
                    assert!(said < 3 * WAIT, "{} at {chord}: {said} for {}", p.display(), work.looks);
                    continue;
                }
                let k = said as f64 / work.looks as f64;
                println!("{} at {chord}: {said} looks for {}, {k:.2}; forecast in {asked:.4} s, made in {took:.2} s, {:.0} ns a look, the longest silence {} looks", p.file_name().unwrap().display(), work.looks, took * 1e9 / work.looks as f64, work.quiet);
                assert!((1.0 / 3.0..=3.0).contains(&k), "{} at {chord}: {k}", p.display());
                (n, least, most) = (n + 1, least.min(k), most.max(k));
            }
        }
    }
    println!("{n} meshings over {WAIT} looks: the forecast {least:.2} to {most:.2} of the count; the longest silence {quiet} looks");
    assert!(n >= 20 && quiet < QUIET + 10_000, "{n} {quiet}");
}

/// Stopped at any question, there is nothing; the next run is the one that was never stopped, and the body is as it was. The share told rises, under one.
#[test]
fn stopped_anywhere() {
    let b = bodies(&evidence().join("vugfifth/parts/08-pump-impeller-vane-feet.vug")).remove(0);
    let (was, whole) = (b.clone(), tessellate(&b, 0.1, Tol::DEFAULT).unwrap());
    let mut shares = Vec::new();
    assert_eq!(tessellate_watched(&b, 0.1, Tol::DEFAULT, &mut |f| { shares.push(f); true }).unwrap().as_ref(), Some(&whole));
    println!("{} questions over {} faces, the last at {:.2}", shares.len(), b.faces.len(), shares[shares.len() - 1]);
    assert!(shares.len() >= b.faces.len() && shares.windows(2).all(|w| w[0] <= w[1]) && shares[shares.len() - 1] < 1.0 && shares[shares.len() - 1] > 0.2);
    for k in (0..shares.len()).step_by(shares.len() / 12) {
        let mut asked = 0;
        assert_eq!(tessellate_watched(&b, 0.1, Tol::DEFAULT, &mut |_| { asked += 1; asked <= k }), Ok(None), "at question {k}");
        assert_eq!(asked, k + 1, "it asks no more after a no");
        assert_eq!(tessellate(&b, 0.1, Tol::DEFAULT).as_ref(), Ok(&whole));
    }
    assert!(b == was);
}

/// Inside one face too: the hand wheel's ring, cut by its spokes, is most of the work, and most of the questions are asked in it.
#[test]
#[ignore = "the hand wheel at the machining chord: run in release"]
fn stopped_inside_one_face() {
    let b = bodies(&evidence().join("vugparts/parts/10-hand-wheel.vug")).remove(0);
    let whole = tessellate(&b, 0.02, Tol::DEFAULT).unwrap();
    let (mut gaps, mut last, mut n) = (0.0f64, std::time::Instant::now(), 0);
    assert_eq!(tessellate_watched(&b, 0.02, Tol::DEFAULT, &mut |_| { gaps = gaps.max(last.elapsed().as_secs_f64()); last = std::time::Instant::now(); n += 1; true }).unwrap().as_ref(), Some(&whole));
    println!("{n} questions over {} faces; the longest silence {gaps:.3} s", b.faces.len());
    assert!(n > b.faces.len() + 30);
    let mut asked = 0;
    let t = std::time::Instant::now();
    assert_eq!(tessellate_watched(&b, 0.02, Tol::DEFAULT, &mut |_| { asked += 1; asked < n / 2 }), Ok(None));
    println!("stopped half way in {:.2} s", t.elapsed().as_secs_f64());
}
