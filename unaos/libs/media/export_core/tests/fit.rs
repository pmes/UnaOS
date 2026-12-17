// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT-FIT (LEDGER SR1459): the one question before the first byte. The closed form on a synthetic volume, each
//! choice's size against what it writes, the H.264 bound against the encoder on noise, the margin against the
//! measured matrix (docs/dev/evidence/wave36-seat/striaexportfit/), and a full volume's words.

mod common;
use common::*;

use export_core::fit::{self, Answer, Room, Size};
use export_core::words::{self, Road};
use export_core::{AudioOut, Encoder, H264Encoder};

struct Vol {
    free: Option<u64>,
    costs: fit_core::Costs,
}

impl Room for Vol {
    fn free(&self) -> Option<u64> {
        self.free
    }
    fn costs(&self) -> fit_core::Costs {
        self.costs
    }
    fn place(&self) -> String {
        String::from("/media/card")
    }
}

const BYTE: fit_core::Costs = fit_core::Costs { unit: 1, per_file_blocks: 0, write_margin: 0 };

fn vol(free: Option<u64>) -> Vol {
    Vol { free, costs: BYTE }
}

/// The closed form: fits with room, tight, exactly equal, short by ONE byte, not read, and a loose bound that never
/// refuses; each answer's sentence pinned.
#[test]
fn striaexportfit_closed_form() {
    let need = 100_000_000u64;
    let s = Size { exact: need, likely: None, at_most: None, files: 2 };
    assert_eq!(fit::check(&s, &vol(Some(10 * need))), Answer::Room);
    assert_eq!(fit::check(&s, &vol(None)), Answer::NotRead);
    assert_eq!(fit::check(&s, &vol(Some(need))), Answer::Tight { need, free: need }, "exactly equal fits, tightly");
    assert_eq!(fit::check(&s, &vol(Some(need - 1))), Answer::Short { need, free: need - 1, short_by: 1 }, "short by one byte");
    assert_eq!(fit::check(&s, &vol(Some(need + fit::TIGHT_LEFT))), Answer::Room, "64 MiB left over 100 MB: room");
    assert_eq!(fit::check(&s, &vol(Some(need + fit::TIGHT_LEFT - 1))), Answer::Tight { need, free: need + fit::TIGHT_LEFT - 1 });
    // A loose bound never refuses: exact fits, the bound does not.
    let loose = Size { exact: 1000, likely: None, at_most: Some(need), files: 251 };
    assert_eq!(fit::check(&loose, &vol(Some(5000))), Answer::MayNotFit { at_most: need + 1000, free: 5000 });
    assert!(!fit::refuses(fit::check(&loose, &vol(Some(5000))), false));
    // The file system's charges: a block of 4096, a file's own block, the write margin.
    let v = Vol { free: Some(10 * 4096), costs: fit_core::Costs { unit: 4096, per_file_blocks: 1, write_margin: 1 } };
    let one = Size { exact: 4096 * 8, likely: None, at_most: None, files: 1 };
    assert_eq!(fit::check(&one, &v), Answer::Tight { need: 4096 * 10, free: 4096 * 10 }, "8 blocks + 1 for the file + 1 margin");
    let two = Size { files: 2, ..one };
    assert_eq!(fit::check(&two, &v), Answer::Short { need: 4096 * 11, free: 4096 * 10, short_by: 4096 });
    // The sentences, in fit_core's units (the words Amber shows).
    let w = |a, about, skip, word| fit::words(a, "/media/card", about, skip, word);
    assert_eq!(w(Answer::Room, true, false, "skip-space-check"), None);
    assert_eq!(w(Answer::NotRead, true, false, "skip-space-check"), None);
    assert_eq!(w(Answer::Tight { need: 3_200_000, free: 3_400_000 }, true, false, "skip-space-check").as_deref(), Some("tight on space: about 3.2 MB needed, 3.4 MB free in /media/card; starting"));
    assert_eq!(
        w(Answer::MayNotFit { at_most: 28_800_000, free: 10_000_000 }, false, false, "skip-space-check").as_deref(),
        Some("may not fit: up to 29 MB needed, 10 MB free in /media/card; if the space runs out the export stops and removes what it wrote")
    );
    assert_eq!(
        w(Answer::Short { need: 3_200_000, free: 1_100_000, short_by: 2_100_000 }, true, false, "--skip-space-check").as_deref(),
        Some("not enough space: this needs about 3.2 MB and 1.1 MB is free in /media/card (2.1 MB more is needed); nothing was written. To see what uses the space: amber usage /media/card. To start anyway: add --skip-space-check")
    );
    assert_eq!(
        w(Answer::Short { need: 3_200_000, free: 1_100_000, short_by: 2_100_000 }, false, true, "skip-space-check").as_deref(),
        Some("not enough space (skip-space-check): this needs 3.2 MB and 1.1 MB is free in /media/card; starting")
    );
    assert!(fit::refuses(Answer::Short { need: 2, free: 1, short_by: 1 }, false) && !fit::refuses(Answer::Short { need: 2, free: 1, short_by: 1 }, true));
    assert_eq!(fit::paste("/Volumes/My Card/out"), "'/Volumes/My Card/out'");
    assert_eq!(fit::paste("/home/me/it's"), "'/home/me/it'\\''s'");
    assert_eq!(fit::paste("/media/card"), "/media/card");
}

/// `skip-space-check` is a word of the table on both roads, and the choice's words say it.
#[test]
fn striaexportfit_skip_word() {
    let face = words::parse(&["out", "skip-space-check"], &timeline_core::export_presets::PRESETS, Road::Face, None).unwrap();
    assert!(face.skip_space && face.words().ends_with(" skip-space-check"));
    let cli = words::parse(&["--skip-space-check"], &timeline_core::export_presets::PRESETS, Road::Cli, None).unwrap();
    assert!(cli.skip_space);
    assert!(words::cli_flags().contains(&"--skip-space-check"));
}

fn parse(line: &str) -> words::Choice {
    let w: Vec<&str> = line.split_whitespace().collect();
    words::parse(&w, &timeline_core::export_presets::PRESETS, Road::Face, None).unwrap()
}

/// Each choice's size against what it writes (the 64x48 kit, 30 pictures, stereo 48 kHz): an exact part is never
/// exceeded and within its stated bounds' slack; a likely part with its margin covers the run; an at-most bound holds.
#[test]
fn striaexportfit_size_against_written() {
    let tl = timeline();
    let ticks = tl.end_playing() as u64;
    for line in [
        "h264", "crf 23", "qp 16", "bitrate 400", "bitrate 1000 aac", "bitrate 1000 mp4", "bitrate 1000 none", "bitrate 1000 hrd", "bitrate 1000 crash-safe", "bitrate 1000 mkv", "bitrate 1000 bframes 3", "png", "png none", "i420", "y4m", "raw", "--preset web", "--preset proxy", "--preset archive",
    ] {
        let c = parse(line);
        let size = c.size(ticks, (W, H), ticks, tl.tb, Some((RATE, 2)));
        let mut o = c.options(tl.tb);
        o.audio_fmt = Some((RATE, 2));
        let (files, _, _) = run(&tl, &mut Synth::default(), o);
        let written: u64 = files.names().iter().map(|n| files.get(n).len() as u64).sum();
        let all = size.exact + size.likely.unwrap_or(0) + size.at_most.unwrap_or(0);
        assert!(written <= all, "{line}: written {written} > size {all} ({size:?})");
        assert_eq!(size.files, files.names().len() as u64, "{line}: the files counted ({:?})", files.names());
        if size.likely.is_none() && size.at_most.is_none() {
            let slack = fit::JSON_BOUND + fit::Y4M_HEADER_BOUND + fit::MOVIE_EXTRA;
            assert!(written + slack >= size.exact, "{line}: an exact size is close: {written} vs {}", size.exact);
        }
        println!("striaexportfit size {line}: exact {} likely {:?} at_most {:?} written {written}", size.exact, size.likely, size.at_most);
    }
}

/// C5: the qp / crf bound holds against the encoder itself on noise at the lowest QP it takes, every picture an IDR.
#[test]
fn striaexportfit_h264_bound_holds_on_noise() {
    for (w, h) in [(64u32, 48u32), (176, 144), (320, 240)] {
        let mut seed = 0x1234_5678_9abc_def0u64;
        let mut worst = 0u64;
        let mut enc = H264Encoder::new(16, 1);
        for _ in 0..4 {
            let px: Vec<u8> = (0..w * h * 4)
                .map(|_| {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    (seed >> 33) as u8
                })
                .collect();
            let n: u64 = enc.encode(w, h, &px).unwrap().iter().map(|a| a.data.len() as u64).sum();
            worst = worst.max(n);
        }
        let bound = fit::h264_frame_bound(w, h);
        assert!(worst <= bound, "{w}x{h}: a noise IDR at QP 16 is {worst} bytes > bound {bound}");
        println!("striaexportfit h264 bound {w}x{h}: worst {worst}, bound {bound}, {:.3} of it; i420 {}", worst as f64 / bound as f64, fit::i420_bytes(w, h));
    }
}

/// C1: the measured matrix (evidence: margin.md): (pixels, estimate, written) of every bitrate run whose written size
/// exceeded the estimate, 320x240 and 1280x720, 0.2 s .. 60 s, bframes 0..3, with and without AAC.
const OVER: &[(u64, u64, u64)] = &[
    (76_800, 25_000, 41_185),
    (76_800, 28_200, 45_173),
    (76_800, 25_000, 42_370),
    (76_800, 28_200, 46_358),
    (76_800, 25_000, 54_737),
    (76_800, 28_200, 58_725),
    (76_800, 25_000, 55_433),
    (76_800, 28_200, 59_421),
    (76_800, 125_000, 139_174),
    (76_800, 141_000, 156_319),
    (76_800, 125_000, 140_697),
    (76_800, 141_000, 157_842),
    (76_800, 1_410_000, 1_414_432),
    (76_800, 1_250_000, 1_253_500),
    (76_800, 1_410_000, 1_417_950),
    (76_800, 1_250_000, 1_251_140),
    (76_800, 1_410_000, 1_415_590),
    (76_800, 1_250_000, 1_253_098),
    (76_800, 1_410_000, 1_417_548),
    (76_800, 7_500_000, 7_517_420),
    (76_800, 8_460_000, 8_500_717),
    (76_800, 7_500_000, 7_530_657),
    (76_800, 8_460_000, 8_513_954),
    (76_800, 7_500_000, 7_525_137),
    (76_800, 8_460_000, 8_508_434),
    (76_800, 7_500_000, 7_526_338),
    (76_800, 8_460_000, 8_509_635),
    (921_600, 100_000, 293_428),
    (921_600, 103_200, 297_416),
    (921_600, 100_000, 285_613),
    (921_600, 103_200, 289_601),
    (921_600, 100_000, 468_926),
    (921_600, 103_200, 472_914),
    (921_600, 100_000, 478_704),
    (921_600, 103_200, 482_692),
    (921_600, 500_000, 670_019),
    (921_600, 516_000, 687_164),
    (921_600, 500_000, 676_876),
    (921_600, 516_000, 694_021),
    (921_600, 5_000_000, 5_015_400),
    (921_600, 5_160_000, 5_179_850),
];

/// The margin covers every measured run; one step narrower on either figure does not (the go-reds).
#[test]
fn striaexportfit_margin_covers_the_matrix() {
    for &(px, est, written) in OVER {
        assert!(fit::margin(est, px) >= written, "{px} px, estimate {est}: margin {} < written {written}", fit::margin(est, px));
    }
    let narrower_floor = OVER.iter().any(|&(px, est, w)| fit::margin_rule(est, px, fit::MARGIN_PERMILLE, fit::MARGIN_TENTHS_PER_PIXEL - 1, fit::MARGIN_FLOOR) < w);
    assert!(narrower_floor, "go-red: 0.4 byte a pixel leaves a measured run uncovered");
    let no_permille = OVER.iter().any(|&(px, est, w)| fit::margin_rule(est, px, 0, fit::MARGIN_TENTHS_PER_PIXEL, fit::MARGIN_FLOOR) < w);
    assert!(no_permille, "go-red: no proportional margin leaves a long run uncovered");
}

/// (c) R139: a full volume removes what the export wrote, crash-safe included, and the refusal says how much.
#[test]
fn striaexportfit_full_volume_says_what_it_removed() {
    let tl = timeline();
    for line in ["bitrate 400 aac", "bitrate 400 aac crash-safe", "png"] {
        let c = parse(line);
        let files = MemFiles::default();
        files.1.set(Some(9_000));
        let mut o = c.options(tl.tb);
        o.audio_fmt = Some((RATE, 2));
        let mut src = Synth::default();
        let mut r = renderer(&tl, &src);
        let mut x = export_core::Export::new(files.clone(), o, tl.tb);
        let e = match export_core::drive(&mut r, &mut src, &mut x, &mut |_, _| true) {
            Err(e) => e,
            Ok(()) => export_core::DriveFail::Export(x.finish().expect_err("the volume fills")),
        };
        assert_eq!(e.why(), export_core::Why::WriteFailed, "{line}: {e}");
        let left = x.stop(e.why()).unwrap();
        let words = left.words();
        assert!(files.names().is_empty(), "{line}: everything removed ({:?})", files.names());
        assert!(words.ends_with("had been written and was removed; nothing was left"), "{line}: {words}");
        assert!(!words.contains("safe"), "{line}: a full volume's words never say safe: {words}");
        println!("striaexportfit full volume {line}: {words}");
    }
    assert!(words::help_lines(Road::Face).iter().any(|l| l.contains("safe if interrupted")), "the crash-safe help promises interruption only");
}

/// The kit's AudioOut is unused by some lines above; keep the import honest.
#[allow(dead_code)]
fn _audio(_: AudioOut) {}
