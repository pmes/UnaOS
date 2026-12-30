// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT-WORDS (LEDGER SR1418): export_core's ONE export word table and parse.
//! - Every row parses on its roads, with its default and its value's edges.
//! - Every refusal is named in the spelling typed (the face's and the CLI's sentences).
//! - Last written wins around a preset, and the effective words name every override and every replaced word.
//! - A choice's words read back to the same choice.
//! - The fit seam (`Choice::estimate`) is the export's own `estimate`.
//! - `crash-safe` is the fragmented MP4, needs mp4, and a full volume's refusal never says "safe".
#[path = "../../../test_fetch.rs"]
mod test_fetch;

mod common;
use common::*;

use demux_core::Timebase;
use export_core::words::{self, Choice, Refusal, Road, TwoPass};
use export_core::{AudioOut, Container, DriveFail, Export, H264Encoder, Why};
use timeline_core::export_presets::{ExportPreset, PRESETS};

fn face(s: &str) -> Result<Choice, Refusal> {
    words::parse(&s.split_whitespace().collect::<Vec<_>>(), &PRESETS, Road::Face, None)
}

fn cli(s: &str) -> Result<Choice, Refusal> {
    words::parse(&s.split_whitespace().collect::<Vec<_>>(), &PRESETS, Road::Cli, None)
}

fn said(r: Result<Choice, Refusal>) -> String {
    match r {
        Err(Refusal::Said(s)) => s,
        other => panic!("not a refusal: {other:?}"),
    }
}

const TB: Timebase = Timebase { num: 1, den: 25 };

/// No word: h264 + wav into an MP4, QP 26, the timeline's size; on both roads.
#[test]
fn striaexportwords_defaults() {
    for c in [face("").unwrap(), cli("").unwrap()] {
        assert_eq!((c.video, c.audio, c.container, c.fragmented, c.scale, c.two_pass.clone()), ("h264", AudioOut::Wav, Container::Mp4, false, 1, TwoPass::Off));
        assert_eq!(c.h264, export_core::H264Opts::default());
        assert_eq!(c.words(), "h264 + wav");
    }
}

/// Each row's value lands in its field, on the face (its spelling) and the CLI (`--`).
#[test]
fn striaexportwords_rows_set_their_fields() {
    let rows: [(&str, fn(&Choice) -> String); 19] = [
        ("video png", |c| c.video.into()),
        ("audio aac:96", |c| format!("{:?}", c.audio)),
        ("mkv", |c| format!("{:?}", c.container)),
        ("crash-safe", |c| c.fragmented.to_string()),
        ("fragmented", |c| c.fragmented.to_string()),
        ("bitrate 400", |c| format!("{:?}", c.h264.bitrate)),
        ("crf 23", |c| format!("{:?}", c.h264.crf)),
        ("qp 30", |c| c.h264.qp.to_string()),
        ("gop 12", |c| format!("{:?}", c.h264.gop)),
        ("scenecut", |c| format!("{:?}", c.h264.scenecut)),
        ("scenecut 30 min-keyint 5", |c| format!("{:?} {:?}", c.h264.scenecut, c.h264.min_keyint)),
        ("aq", |c| format!("{:?}", c.h264.aq)),
        ("aq 5", |c| format!("{:?}", c.h264.aq)),
        ("bframes 2", |c| format!("{:?}", c.h264.bframes)),
        ("bitrate 400 hrd", |c| c.h264.hrd.to_string()),
        ("bitrate 400 two-pass qcomp 0.5 cplxblur 10 qblur 2 qpstep 3", |c| format!("{:?} {:?} {:?} {:?} {:?}", c.two_pass, c.h264.qcomp, c.h264.cplxblur, c.h264.qblur_q8, c.h264.qpstep)),
        ("bitrate 400 two-pass pass2 qcomp=0.5,qpstep=3", |c| format!("{:?} {:?}", c.h264.qcomp, c.h264.qpstep)),
        ("scale 2", |c| c.scale.to_string()),
        ("--preset proxy", |c| format!("{} {:?} {:?} {}", c.video, c.audio, c.h264.crf, c.scale)),
    ];
    let want = [
        "png", "Aac(96)", "Mkv", "true", "true", "Some(400)", "Some(23)", "30", "Some(12)", "Some(40)", "Some(30) Some(5)", "Some(10)", "Some(5)", "Some(2)", "true",
        "InProcess Some((50, 100)) Some(10) Some(512) Some(3)", "Some((50, 100)) Some(3)", "2", "h264 Aac(64) Some(32) 2",
    ];
    for ((line, get), want) in rows.iter().zip(want) {
        let f = face(line).unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(get(&f), want, "face: {line}");
        let dashed: String = line.split_whitespace().map(|w| if words::row(w, Road::Face).is_some() && !w.starts_with("--") && words::row(&format!("--{w}"), Road::Cli).is_some() { format!("--{w}") } else { w.to_string() }).collect::<Vec<_>>().join(" ");
        let c = cli(&dashed).unwrap_or_else(|e| panic!("{dashed}: {e}"));
        assert_eq!(get(&c), want, "cli: {dashed}");
    }
    assert_eq!(cli("--png").unwrap().video, "png");
    assert_eq!(cli("--aac").unwrap().audio, AudioOut::Aac(128));
    assert_eq!(face("range 0..5 --all").unwrap().range.as_deref(), Some("0..5"));
}

/// The face's positional words, as it always took them.
#[test]
fn striaexportwords_face_positional_words() {
    let c = face("out png aac:96").unwrap();
    assert_eq!((c.dir.as_deref(), c.video, c.audio), (Some("out"), "png", AudioOut::Aac(96)));
    assert_eq!(face("png").unwrap().video, "png");
    assert_eq!(face("aac").unwrap().audio, AudioOut::Aac(128));
    assert_eq!(face("out").unwrap().dir.as_deref(), Some("out"));
    assert_eq!(said(face("out bogus")), "unknown format bogus (h264|png|i420|y4m|raw)");
    let u = words::usage(&PRESETS);
    assert_eq!(said(face("out png bogus")), format!("unknown audio bogus; the words are {u}"));
    assert_eq!(said(face("out png wav extra")), format!("usage: {u}"));
    assert_eq!(said(face("out aac:0")), format!("aac rate \"0\": aac:KBPS takes a whole number of kb/s above 0; the words are {u}"));
    assert!(said(face("out aac:2000")).starts_with("aac rate \"2000\": above the AAC-LC ceiling of "));
    assert_eq!(cli("png"), Err(Refusal::Unknown("png".into())), "the CLI takes no positional word");
}

/// Every refusal, named in the spelling the person typed (face | CLI).
#[test]
fn striaexportwords_refusals_in_the_typed_spelling() {
    let pairs = [
        ("qp x", "qp x: not a whole number within 0..=255"),
        ("qp 300", "qp 300: not a whole number within 0..=255"),
        ("gop x", "gop x: not a whole number within 0..=4294967295"),
        ("bitrate 0", "bitrate 0: not a positive integer"),
        ("bitrate x", "bitrate x: not a positive integer"),
        ("crf x", "crf x: not a whole number within 0..=255"),
        ("bitrate 400 crf 23", "bitrate and crf are exclusive"),
        ("min-keyint 5", "min-keyint needs scenecut"),
        ("hrd", "hrd needs bitrate"),
        ("two-pass", "two-pass needs bitrate"),
        ("qcomp 0.5", "qcomp needs two-pass"),
        ("bitrate 400 two-pass qcomp 2", "qcomp 2: not a fraction within 0..=1"),
        ("bitrate 400 two-pass qblur 20", "qblur 20: not a number within 0..=16"),
        ("bitrate 400 two-pass qpstep 60", "qpstep 60: not an integer within 0..=51"),
        ("bitrate 400 two-pass cplxblur x", "cplxblur x: not a whole number within 0..=4294967295"),
        ("bitrate 400 two-pass pass2 bogus=1", "pass2 unknown pass2 key bogus (qcomp|cplxblur|qblur|qpstep)"),
        ("bitrate 400 two-pass pass2 qpstep=52", "pass2 qpstep 52: not an integer within 0..=51"),
        ("pass2 qcomp=0.5", "pass2 needs two-pass"),
        ("qp", "qp: a value is required"),
        ("bframes 5", "bframes 5: not a whole number within 0..=4"),
        ("scale x", "scale x: not a whole number within 0..=4294967295"),
        ("video bogus", "video bogus: one of h264|png|i420|y4m|raw"),
        ("audio aac:0", "audio aac:0: one of wav|aac|mp4|none|aac:KBPS"),
        ("--preset bogus", "--preset bogus: one of web|archive|proxy"),
        ("--preset", "--preset: a value is required"),
        ("crash-safe mkv", "crash-safe needs mp4"),
        ("audio aac:2000", "audio aac:2000: above the AAC-LC ceiling of 1138 kb/s (2 channels at 96000 Hz)"), // SR1419: the ceiling at the parse, before any file
        ("mkv audio aac", "mkv with aac sound: a Matroska file cannot hold AAC's start delay yet (owed MKV-AAC-PRIMING); export mp4, or the sound as wav"), // SR1419: worded for a person
        ("video png bitrate 400", "bitrate needs h264"),
        ("video png qp 30", "qp needs h264"),
        ("video png bitrate 400 two-pass", "two-pass needs h264"),
        ("video png bframes 2", "bframes needs h264"),
    ];
    for (line, want) in pairs {
        assert_eq!(said(face(line)), want, "face: {line}");
        let dashed: String = line.split_whitespace().map(|w| if words::row(w, Road::Face).is_some() && words::row(&format!("--{w}"), Road::Cli).is_some() { format!("--{w}") } else { w.to_string() }).collect::<Vec<_>>().join(" ");
        // The CLI's sentence: the typed word (first) and the word another needs (after `needs` / `and`) with `--`.
        let toks: Vec<&str> = want.split(' ').collect();
        let want_cli = toks
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let dash = (i == 0 || matches!(toks[i - 1], "needs" | "and")) && !w.starts_with("--") && words::row(&format!("--{}", w.trim_end_matches(':')), Road::Cli).is_some();
                if dash { format!("--{w}") } else { w.to_string() }
            })
            .collect::<Vec<_>>()
            .join(" ")
            .replace("needs h264", "needs --video h264");
        assert_eq!(said(cli(&dashed)), want_cli, "cli: {dashed}");
    }
    for (line, want) in [
        ("--video h264 --bitrate 400 --pass 1", "--pass needs --stats <file>"),
        ("--video h264 --stats x", "--stats needs --pass 1|2"),
        ("--video h264 --pass 3 --stats x --bitrate 40", "--pass takes 1 or 2"),
        ("--video h264 --pass 1 --stats x", "--pass needs --bitrate"),
        ("--video png --pass 1 --stats x --bitrate 40", "--pass needs --video h264"),
        ("--video h264 --two-pass --pass 1 --stats x --bitrate 40", "--two-pass and --pass are exclusive"),
    ] {
        assert_eq!(said(cli(line)), want, "{line}");
    }
    assert_eq!(cli("--video h264 --bitrate 40 --pass 2 --stats f").unwrap().two_pass, TwoPass::Pass2("f".into()));
    assert_eq!(cli("--bogus"), Err(Refusal::Unknown("--bogus".into())));
}

/// Last written wins around a preset, and the words say what happened (F4, the accepted pin list).
#[test]
fn striaexportwords_last_written_wins_and_says_so() {
    let w = |s: &str| face(s).unwrap_or_else(|e| panic!("{s}: {e}")).words();
    assert_eq!(w("--preset web"), "preset web: h264 + aac crf=23 aq=10 scenecut=40");
    assert_eq!(w("--preset web bitrate 400"), "preset web, with bitrate 400 in place of its crf: h264 + aac bitrate=400 aq=10 scenecut=40");
    assert_eq!(w("png --preset web"), "preset web (it replaces png, written before it): h264 + aac crf=23 aq=10 scenecut=40");
    assert_eq!(w("--preset web png"), "preset web, with png in place of its h264: png + aac");
    assert_eq!(w("--preset web none"), "preset web, with none in place of its aac: h264 + none crf=23 aq=10 scenecut=40");
    assert_eq!(w("--preset web scenecut 30"), "preset web, with scenecut 30 in place of its scenecut: h264 + aac crf=23 aq=10 scenecut=30");
    assert_eq!(said(face("--preset web crf 20 bitrate 800")), "bitrate and crf are exclusive", "an explicit crf stays exclusive (SR948)");
    let c = cli("--preset web --bitrate 400").unwrap();
    assert_eq!((c.h264.crf, c.h264.bitrate), (None, Some(400)), "the CLI's SR948 rule, the same parse");
    // The picked preset: the starting point, when in force (SR10234's rule).
    let web: &'static ExportPreset = &PRESETS[0];
    let picked = |s: &str| words::parse(&s.split_whitespace().collect::<Vec<_>>(), &PRESETS, Road::Face, Some(web)).unwrap();
    assert_eq!(picked("").words(), "preset web: h264 + aac crf=23 aq=10 scenecut=40");
    assert_eq!(picked("aq").words(), "preset web, with aq in place of its aq: h264 + aac crf=23 aq=10 scenecut=40", "a bare `export aq` under the pick: the pick, then aq");
    assert_eq!(picked("aq 5").words(), "h264 + wav aq=5", "two words: the pick is not in force (SR10234's rule, unchanged)");
    assert_eq!(picked("out png wav").words(), "png + wav", "two or more words: the pick is not in force");
    assert!(words::picked_preset_in_force(&["aq"]) && !words::picked_preset_in_force(&["png"]) && !words::picked_preset_in_force(&["out", "aq"]));
}

/// A choice's words (`argv`) parse back to the same choice.
#[test]
fn striaexportwords_argv_round_trips() {
    for line in ["", "png none", "mkv bitrate 400 two-pass qcomp 0.5 qblur 2 qpstep 3 cplxblur 10 hrd", "crf 20 scenecut 30 min-keyint 5 aq 5 bframes 2 gop 12", "qp 30 scale 2 crash-safe", "--preset proxy", "range 0..5 --all"] {
        let c = face(line).unwrap();
        let back = words::parse(&c.argv().iter().map(String::as_str).collect::<Vec<_>>(), &PRESETS, Road::Face, None).unwrap();
        assert_eq!((back.video, back.audio, &back.h264, back.container, back.fragmented, back.scale, &back.two_pass, back.all, &back.range), (c.video, c.audio, &c.h264, c.container, c.fragmented, c.scale, &c.two_pass, c.all, &c.range), "{line}");
    }
}

/// The fit seam: `Choice::estimate` is export_core's `estimate` over the built options, before any run.
#[test]
fn striaexportwords_estimate_is_the_exports() {
    for line in ["bitrate 400", "bitrate 400 aac", "bitrate 800 aac:96 crash-safe", "bitrate 400 mp4 mkv", "bitrate 400 none", "crf 23", "png", "qp 30"] {
        let c = face(line).unwrap();
        for fmt in [Some((48_000, 2)), None] {
            let mut o = c.options(TB);
            o.audio_fmt = fmt;
            assert_eq!(c.estimate(250, TB, fmt), export_core::estimate(&o, 250, TB), "{line} {fmt:?}");
        }
    }
    assert_eq!(face("bitrate 400 none").unwrap().estimate(250, TB, None), Some(500_000), "400 kb/s for 10 s");
}

/// `crash-safe` builds the fragmented MP4; with mkv it is refused; and a full volume's refusal says plainly that nothing
/// was left, without the word "safe".
#[test]
fn striaexportwords_crash_safe() {
    let c = face("crash-safe aac").unwrap();
    assert!(c.options(TB).fragmented && c.words().ends_with(" crash-safe"));
    assert_eq!(said(face("mkv crash-safe")), "crash-safe needs mp4");
    assert_eq!(said(cli("--crash-safe --mkv")), "--crash-safe needs mp4");
    let tl = timeline();
    let files = MemFiles::default();
    files.1.set(Some(3_000));
    let mut src = Synth::default();
    let mut r = renderer(&tl, &src);
    let o = export_core::Options { fragmented: true, ..opts(Box::new(H264Encoder::new(26, 10)), AudioOut::Aac(128), Container::Mp4) };
    let mut x = Export::new(files.clone(), o, tl.tb);
    let e = match export_core::drive(&mut r, &mut src, &mut x, &mut |_, _| true) {
        Err(e) => e,
        Ok(()) => DriveFail::Export(x.finish().expect_err("the volume is full")),
    };
    assert_eq!(e.why(), Why::WriteFailed);
    let words = x.stop(Why::WriteFailed).unwrap().words();
    assert_eq!(words, "1 KB had been written and was removed; nothing was left", "STRIAEXPORT-FIT (SR1459, ruling (c)): the crash-safe movie is removed with the rest, and the words say how much");
    assert!(!words.contains("safe"), "the full volume's words never promise safety");
}

/// The table is the one list: the CLI's flags are its `--` spellings; every row has help; for-peter.md's lines are the
/// table's own help strings.
#[test]
fn striaexportwords_one_table() {
    let flags = words::cli_flags();
    for f in ["--video", "--png", "--audio", "--aac", "--mkv", "--crash-safe", "--preset", "--bitrate", "--bframes", "--pass", "--stats", "--pass2", "--scale"] {
        assert!(flags.contains(&f), "{f}");
    }
    assert!(!flags.contains(&"--all") && !flags.contains(&"--range"), "the CLI's range flags are the tool's (schedule / render take them too)");
    assert!(words::WORDS.iter().all(|r| !r.help.is_empty()));
    assert!(words::help_lines(Road::Face).iter().any(|l| l == "crash-safe / fragmented: can be played while it is being written; safe if interrupted"));
    assert_eq!(words::WORDS.iter().find(|r| r.name == "crash-safe").unwrap().help, "can be played while it is being written; safe if interrupted");
}

/// STRIAEXPORT-WORDS (SR1420): for-peter.md's help lines are the table's own `help_lines`, generated, never retyped. With
/// `STRIAEXPORTWORDS_WRITE=1` the test writes them between the file's markers; otherwise any drift is red.
#[test]
fn striaexportwords_for_peter_is_the_table() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat/striaexportwords/for-peter.md");
    let text = std::fs::read_to_string(&path).expect("for-peter.md");
    let mut want = text.clone();
    for (tag, road) in [("face", Road::Face), ("cli", Road::Cli)] {
        let open = format!("<!-- help:{tag} -->\n");
        let a = want.find(&open).expect("the open marker") + open.len();
        let b = a + want[a..].find("<!-- /help -->").expect("the close marker");
        let block: String = words::help_lines(road).iter().map(|l| format!("- `{}\n", l.replacen(": ", "`: ", 1))).collect();
        want.replace_range(a..b, &block);
    }
    if std::env::var("STRIAEXPORTWORDS_WRITE").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &want).expect("write for-peter.md");
        test_fetch::skipped("it was told to write its record, not to judge by it");
        return;
    }
    assert_eq!(text, want, "for-peter.md's help lines are the table's (run with STRIAEXPORTWORDS_WRITE=1 to write them)");
}
