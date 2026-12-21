// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT-FIT (LEDGER SR1459, C1 / C9): the measure behind the fit check's margin, kept as `#[ignore]`d tests (slow;
//! run them in release: `cargo test --release -p export_core --test fitmeasure -- --ignored --nocapture`). The figures
//! they printed are pinned in docs/dev/evidence/wave36-seat/striaexportfit/ (margin.md, choices.md) and the margin's
//! rows in tests/fit.rs `OVER`. The kit (`fitmeasure_kit`) is tests/common's at a runtime picture size and a textured,
//! panning, grainy picture with a scene cut every 4 s (or a flat one). Set FITMEASURE_OUT to also append each row to
//! `<that>.rows` as it is measured.
#[path = "fitmeasure_kit/mod.rs"]
mod kit;
use kit::*;
use export_core::words::{self, Road};
use timeline_core::{Clip, Kind, Timeline};

fn tl_of(ticks: i64) -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100_000);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for ti in 0..2 {
        tl.tracks[ti].clips = vec![Clip::new(a, 0, ticks, 0)];
    }
    tl
}

fn measure(line: &str, ticks: i64, flat: bool) -> String {
    FLAT.store(flat, std::sync::atomic::Ordering::Relaxed);
    let tl = tl_of(ticks);
    let w: Vec<&str> = line.split_whitespace().collect();
    let mut c = words::parse(&w, &timeline_core::export_presets::PRESETS, Road::Face, None).unwrap();
    let est = c.estimate(ticks as u64, tl.tb, Some((RATE, 2)));
    let mut stats_bytes = 0usize;
    if c.two_pass != words::TwoPass::Off {
        let k = c.h264.bitrate.unwrap();
        let enc = export_core::H264Encoder::new(c.h264.qp, 25).with_bitrate(k, 25, 1);
        let st = enc.stats();
        let mut src = Synth::default();
        let mut r = renderer(&tl, &src);
        let mut x = export_core::Export::new(export_core::Discard, opts(Box::new(enc), export_core::AudioOut::None, export_core::Container::Mp4), tl.tb);
        export_core::drive(&mut r, &mut src, &mut x, &mut |_, _| true).unwrap();
        x.finish().unwrap();
        let pics = st.borrow().clone();
        let mut text = String::new();
        h264enc_core::rc::write_stats(&pics, (25, 1), &mut text).unwrap();
        stats_bytes = text.len();
        c.h264.two_pass_stats = Some(pics);
    }
    let mut o = c.options(tl.tb);
    o.audio_fmt = Some((RATE, 2));
    let (files, _rep, _) = run(&tl, &mut Synth::default(), o);
    let names = files.names();
    let total: usize = names.iter().map(|n| files.get(n).len()).sum();
    let detail: Vec<String> = names.iter().filter(|n| !n.ends_with(".png") || n.as_str() == "000000.png").map(|n| format!("{n}={}", files.get(n).len())).collect();
    let miss = est.map(|e| format!("{:+.1}%", (total as f64 - e as f64) * 100.0 / e as f64)).unwrap_or_else(|| "-".into());
    format!("| {line} | {} | {} s | {} | {total} | {miss} | {} files{} | {} |", if flat { "flat" } else { "textured" }, ticks / 25, est.map_or("None".into(), |e| e.to_string()), names.len(), if stats_bytes > 0 { format!("; stats file {stats_bytes} B") } else { String::new() }, detail.join(" "))
}

fn row_out(r: &str) {
    use std::io::Write;
    println!("{r}");
    if let Ok(p) = std::env::var("FITMEASURE_OUT") {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(format!("{p}.rows")).unwrap();
        writeln!(f, "{r}").unwrap();
    }
}

#[test]
#[ignore = "slow: the STRIAEXPORT-FIT measure; figures pinned in docs/dev/evidence/wave36-seat/striaexportfit/"]
fn fitmeasure_table() {
    let mut out = vec!["| choice | picture | length | estimate (B) | written (B) | written vs estimate | files | detail |".to_string(), "|---|---|---|---|---|---|---|---|".to_string()];
    let lines = ["h264", "crf 23", "bitrate 400", "bitrate 1000", "bitrate 2500", "bitrate 1000 aac", "bitrate 1000 aac:96", "bitrate 1000 mp4", "bitrate 1000 none", "bitrate 1000 hrd", "bitrate 1000 two-pass", "bitrate 1000 crash-safe", "bitrate 1000 mkv", "bitrate 1000 bframes 2", "png", "i420", "y4m", "raw", "--preset web", "--preset proxy", "--preset archive", "--preset web bitrate 1000"];
    for secs in [10i64, 1] {
        for l in lines {
            if secs == 1 && matches!(l, "png" | "i420" | "y4m" | "raw" | "--preset archive") { continue; }
            let row = measure(l, secs * 25, false);
            row_out(&row);
            out.push(row);
        }
    }
    for l in ["bitrate 400", "bitrate 1000", "bitrate 2500", "bitrate 1000 hrd", "bitrate 1000 two-pass", "bitrate 1000 crash-safe"] {
        let row = measure(l, 250, true);
        row_out(&row);
        out.push(row);
    }
    println!("{}", out.join("\n"));
}

/// C1: the bitrate estimate's miss over lengths x bframes x sizes x sound. One row: written - estimate, in bytes and %.
fn margin_row(size: (u32, u32), ticks: i64, bframes: u8, sound: bool, kbps: u32) -> (String, i64, f64) {
    SIZE.store(((size.0 as u64) << 32) | size.1 as u64, std::sync::atomic::Ordering::Relaxed);
    FLAT.store(false, std::sync::atomic::Ordering::Relaxed);
    let tl = tl_of(ticks);
    let line = format!("bitrate {kbps} bframes {bframes} {}", if sound { "aac" } else { "none" });
    let w: Vec<&str> = line.split_whitespace().collect();
    let c = words::parse(&w, &timeline_core::export_presets::PRESETS, Road::Face, None).unwrap();
    let est = c.estimate(ticks as u64, tl.tb, Some((RATE, 2))).unwrap() as i64;
    let mut o = c.options(tl.tb);
    o.audio_fmt = Some((RATE, 2));
    let (files, _, _) = run(&tl, &mut Synth::default(), o);
    let total: i64 = files.names().iter().map(|n| files.get(n).len() as i64).sum();
    let miss = total - est;
    let pct = miss as f64 * 100.0 / est as f64;
    (format!("| {}x{} | {:.1} s | {kbps} | {bframes} | {} | {est} | {total} | {miss:+} | {pct:+.2}% |", size.0, size.1, ticks as f64 / 25.0, if sound { "aac" } else { "none" }), miss, pct)
}

#[test]
#[ignore = "slow: the STRIAEXPORT-FIT margin matrix (C1); figures pinned in docs/dev/evidence/wave36-seat/striaexportfit/"]
fn fitmeasure_margin_matrix() {
    let mut out = vec!["| size | length | kb/s | bframes | sound | estimate (B) | written (B) | miss (B) | miss |".to_string(), "|---|---|---|---|---|---|---|---|---|".to_string()];
    row_out(&out[0]);
    let mut worst = (0i64, 0f64);
    for (size, kbps, lens) in [((320u32, 240u32), 1000u32, &[5i64, 25, 250, 1500][..]), ((1280, 720), 4000, &[5, 25, 250][..])] {
        for &ticks in lens {
            for bframes in 0u8..=3 {
                for sound in [false, true] {
                    let (row, miss, pct) = margin_row(size, ticks, bframes, sound, kbps);
                    worst = (worst.0.max(miss), worst.1.max(pct));
                    row_out(&row);
                    out.push(row);
                }
            }
        }
    }
    let tail = format!("worst over: {} B, {:+.2}%", worst.0, worst.1);
    row_out(&tail);
    out.push(tail);
    println!("{}", out.join("\n"));
}
