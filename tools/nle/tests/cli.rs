// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria (CODEX §2 A/V; BP-handlers-14) — the command-line harness of the host tool `tools/nle` (NLECLITESTS,
//! LEDGER SR799): runs the BUILT binary (`CARGO_BIN_EXE_nle`) and pins the surface people type against: the usage, the
//! refusals (every one by name, NLECLIREFUSALSBYNAME SR801), the help roads (stdout, exit 0), a green raw
//! export of SR718's table timeline, the two-pass stderr lines, and every flag arm's word in the usage. Every pinned string
//! is one the tool prints today. Fixtures live under `CARGO_TARGET_TMPDIR` through ONE helper ([`scratch`]), never /tmp.

use std::path::{Path, PathBuf};
use std::process::Command;

use stria::nle::SYNTH_RATE;
use stria::nle_export::{AUDIO_NAMES, VIDEO_NAMES};

/// The first line `usage()` prints (main.rs `usage`), byte-exact.
const USAGE_FIRST: &str = "usage: nle schedule <edl|media> [--fps N] --src REEL=<media> ... [--all] [--range IN..OUT]"; // STRIACLIRANGE (SR9172): schedule takes the range flags

/// SR718's table timeline (stria tests/common `timeline()`: A[13,23)@0, B[0,10)@10, gap 20..25, A[23,33)@25 on V1 and A1)
/// as CMX 3600 text; reels A (ordinals 0..) and B (1000..), 50 frames at 25 fps each.
const EDL: &str = "TITLE: NLECLI
FCM: NON-DROP FRAME
* UNA FPS 25
* UNA SOURCE A 00:00:02:00
* UNA SOURCE B 00:00:02:00

001  A        V     C        00:00:00:13 00:00:00:23 00:00:00:00 00:00:00:10
002  A        A     C        00:00:00:13 00:00:00:23 00:00:00:00 00:00:00:10
003  B        V     C        00:00:00:00 00:00:00:10 00:00:00:10 00:00:00:20
004  B        A     C        00:00:00:00 00:00:00:10 00:00:00:10 00:00:00:20
005  A        V     C        00:00:00:23 00:00:01:08 00:00:01:00 00:00:01:10
006  A        A     C        00:00:00:23 00:00:01:08 00:00:01:00 00:00:01:10
";

/// The timeline's length in ticks (= exported frames) and the synthetic reel's frame size.
const TICKS: usize = 35;
const W: usize = 64;
const H: usize = 48;

/// The flag arms of `main`'s option loop (`"--x" =>`), measured at 96dd422ec. A removed arm reds
/// [`cli_usage_lists_every_flag`]; a new arm is caught by the source scan there (its usage word must exist).
const ARMS: [&str; 22] = [
    "--fps", "--out", "--video", "--audio", "--aac", "--png", "--qp", "--gop", "--bitrate", "--mkv", "--crf", "--scenecut",
    "--min-keyint", "--two-pass", "--pass", "--stats", "--aq", "--hrd", "--qcomp", "--cplxblur", "--qblur", "--src",
];

/// Run the built `nle` with `args`: (exit code, stdout, stderr).
fn nle(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nle")).args(args).output().expect("the built nle runs");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// THE scratch helper: `CARGO_TARGET_TMPDIR/nle-cli-<pid>/<name>`, removed then created empty (the per-process subdir keeps
/// two worktrees' runs on one shared target dir apart, SR739's shape).
fn scratch(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("nle-cli-{}", std::process::id())).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn s(p: &Path) -> String {
    p.to_str().expect("a UTF-8 scratch path").to_string()
}

/// The fixture: reels A and B written by the binary's own `--make-src`, [`EDL`] beside them. Returns (dir, edl path,
/// the `--src` arguments).
fn fixture(name: &str) -> (PathBuf, String, Vec<String>) {
    let dir = scratch(name);
    let (a, b) = (dir.join("a.mp4"), dir.join("b.mp4"));
    for (p, base) in [(&a, "0"), (&b, "1000")] {
        let (code, _, err) = nle(&["--make-src", &s(p), base, "50", "25"]);
        assert_eq!(code, 0, "--make-src {base}: {err}");
    }
    let edl = dir.join("cut.edl");
    std::fs::write(&edl, EDL).unwrap();
    (dir.clone(), s(&edl), vec!["--src".into(), format!("A={}", s(&a)), "--src".into(), format!("B={}", s(&b))])
}

/// `nle export <edl> <srcs> --out <out> <extra>`.
fn export(edl: &str, srcs: &[String], out: &Path, extra: &[&str]) -> (i32, String, String) {
    let o = s(out);
    let mut args: Vec<&str> = vec!["export", edl];
    args.extend(srcs.iter().map(String::as_str));
    args.extend(["--out", o.as_str()]);
    args.extend_from_slice(extra);
    nle(&args)
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

/// What `nle` with no verb prints on stderr: the usage.
fn usage_text() -> String {
    nle(&[]).2
}

/// `w` appears in `text` as a whole word (not inside a longer flag: `--pass` is not found in `--pass2`).
fn has_word(text: &str, w: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '-';
    text.match_indices(w).any(|(i, _)| {
        let before = text[..i].chars().next_back().is_none_or(|c| !word(c));
        let after = text[i + w.len()..].chars().next().is_none_or(|c| !word(c));
        before && after
    })
}

#[test]
fn cli_no_verb_prints_usage() {
    let roads: [&[&str]; 3] = [&[], &["bogus"], &["export"]]; // NLECLIREFUSALSBYNAME (SR801): the help roads moved to cli_help_exits_zero_on_stdout
    for road in roads {
        let (code, out, err) = nle(road);
        assert_eq!(code, 2, "{road:?}: usage exits 2");
        assert_eq!(out, "", "{road:?}: nothing on stdout");
        let lines: Vec<&str> = err.lines().collect();
        assert_eq!(lines.len(), 9, "{road:?}: nine usage lines: {err}"); // STRIACLIRANGETC (SR9186): + `nle marks`; NLECLIPASS2VALUE (SR821): + `nle completions`; STRIATIMELINEINFO (SR9228): + `nle stats`; STRIAEXPORTFRAMEUSAGE (SR10160): + `nle frame`
        assert_eq!(lines[0], USAGE_FIRST, "{road:?}");
        for (l, head) in lines[1..].iter().zip(["       nle render ", "       nle export ", "       nle --make-src ", "       nle size ", "       nle stats ", "       nle completions ", "       nle marks ", "       nle frame "]) { // STRIATIMELINEINFO (SR9228): `nle stats`; STRIAEXPORTFRAMEUSAGE (SR10160): + `nle frame`
            assert!(l.starts_with(head), "{road:?}: {l:?} starts {head:?}");
        }
    }
}

#[test]
fn cli_export_refuses_by_name() {
    let (dir, edl, srcs) = fixture("refuse");
    let stats = s(&dir.join("pass.stats"));
    let st = stats.as_str();
    // Refused BY NAME: `nle: <msg>` on stderr, exit 1 (NLECLIREFUSALSBYNAME SR801: every refusal; the table words from stria's).
    let video_want = format!("nle: --video bogus: one of {}", VIDEO_NAMES.join("|"));
    let audio_want = format!("nle: --audio bogus: one of {}|aac:KBPS", AUDIO_NAMES.join("|"));
    let named: [(&[&str], &str); 24] = [
        (&["--qblur", "17"], "nle: --qblur 17: not a number within 0..=16"),
        (&["--qblur", "x"], "nle: --qblur x: not a number within 0..=16"),
        (&["--qcomp", "2"], "nle: --qcomp 2: not a fraction within 0..=1"),
        (&["--bitrate", "100", "--crf", "20"], "nle: --bitrate and --crf are exclusive"),
        (&["--two-pass"], "nle: --two-pass needs --bitrate"),
        (&["--two-pass", "--pass", "1"], "nle: --two-pass and --pass are exclusive"),
        (&["--pass", "3", "--stats", st, "--bitrate", "40", "--video", "h264"], "nle: --pass takes 1 or 2"),
        (&["--pass", "1", "--stats", st], "nle: --pass needs --bitrate"),
        (&["--pass", "1", "--stats", st, "--bitrate", "40"], "nle: --pass needs --video h264"),
        (&["--stats", st], "nle: --stats needs --pass 1|2"),
        (&["--pass", "1", "--bitrate", "40", "--video", "h264"], "nle: --pass needs --stats <file>"),
        (&["--video", "bogus"], video_want.as_str()),
        (&["--audio", "bogus"], audio_want.as_str()),
        (&["--qp", "x"], "nle: --qp x: not a whole number within 0..=255"),
        (&["--min-keyint", "x"], "nle: --min-keyint x: not a whole number within 0..=4294967295"),
        (&["--cplxblur", "x"], "nle: --cplxblur x: not a whole number within 0..=4294967295"),
        (&["--bogus"], "nle: --bogus: unknown flag (nle export --help lists them)"),
        (&["--src", "AX"], "nle: --src AX: REEL=<media> expected"),
        (&["--pass", "x"], "nle: --pass x: not 1 or 2"),
        (&["--out"], "nle: --out: a value is required"),
        (&["--qpstep"], "nle: --qpstep: a value is required"), // NLECLIREFUSALSREST (SR814): SR773's arm through `value`
        (&["--qpstep", "x"], "nle: --qpstep x: not an integer within 0..=51"),
        (&["--pass2"], "nle: --pass2: a value is required"), // NLECLIPASS2VALUE (SR821): SR790's arm through `value`
        (&["--pass2", "qpstep=52"], "nle: --pass2 qpstep 52: not an integer within 0..=51"), // NLECLIPASS2VALUE (SR821): pass2_cli_of's own text by name
    ];
    for (i, (extra, want)) in named.iter().enumerate() {
        let out = dir.join(format!("named{i}"));
        let (code, stdout, err) = export(&edl, &srcs, &out, extra);
        assert_eq!((code, err.as_str(), stdout.as_str()), (1, format!("{want}\n").as_str(), ""), "{extra:?}");
        assert!(!out.exists(), "{extra:?}: refused before the output dir is made");
    }
    // A reel the EDL cites with no --src: refused by name.
    let (code, _, err) = export(&edl, &srcs[..2], &dir.join("nosrc"), &[]);
    assert_eq!((code, err.as_str()), (1, "nle: no --src for reel B\n"));
}

#[test]
fn cli_export_raw_writes_the_frames() {
    let (dir, edl, srcs) = fixture("raw");
    let out = dir.join("out");
    let (code, stdout, err) = export(&edl, &srcs, &out, &["--video", "raw", "--fps", "25"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(err, "", "the raw arm prints nothing on stderr");
    let rgba = std::fs::read(out.join("video.rgba")).unwrap();
    assert_eq!(rgba.len(), TICKS * W * H * 4);
    let json = std::fs::read_to_string(out.join("video.json")).unwrap();
    assert_eq!(json, "{\"format\":\"rgba\",\"fourcc\":\"raw \",\"w\":64,\"h\":48,\"fps_num\":25,\"fps_den\":1,\"frames\":35}\n");
    let pcm_frames = TICKS * (SYNTH_RATE / 25) as usize;
    let wav = std::fs::read(out.join("audio.wav")).unwrap();
    assert_eq!(wav.len(), 44 + pcm_frames * 2, "mono PCM16 at SYNTH_RATE");
    assert_eq!((&wav[0..4], &wav[8..12]), (&b"RIFF"[..], &b"WAVE"[..]));
    let bytes = rgba.len() + json.len() + wav.len();
    let want = format!(
        "{{\"codec\":\"raw\",\"frames\":{TICKS},\"files\":3,\"bytes\":{bytes},\"fnv\":\"{:016x}\",\"pcm_frames\":{pcm_frames}}}\n",
        fnv1a(&rgba)
    );
    assert_eq!(stdout, want, "the one JSON line; its fnv is video.rgba's");
}

#[test]
fn cli_export_two_pass_plan_words() {
    let (dir, edl, srcs) = fixture("twopass");
    let out = dir.join("out");
    let (code, _, err) = export(&edl, &srcs, &out, &["--video", "h264", "--audio", "none", "--bitrate", "40", "--two-pass", "--qblur", "2"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.lines().any(|l| l.starts_with("nle: two-pass pass1 pictures=35 bytes=")), "the first pass's line: {err}");
    assert!(std::fs::metadata(out.join("video.mp4")).unwrap().len() > 0, "video.mp4 written");
    assert!(!out.join("pass1").exists(), "the first pass's dir is removed");
    if has_word(&usage_text(), "--pass2") {
        // H264ENCTWOPASSCLITABLE (SR790): the planned pass's four knobs on stderr.
        assert!(err.lines().any(|l| l == "nle: two-pass plan qcomp=0.6 cplxblur=20 qblur=2 qpstep=4"), "the plan line: {err}");
    } else {
        assert!(!err.contains("nle: two-pass plan"), "{err}");
        eprintln!("cli_export_two_pass_plan_words: SR790 (--pass2) not on this tree: plan line skipped by name");
    }
}

#[test]
fn cli_usage_lists_every_flag() {
    let usage = usage_text();
    // The arms in main.rs's option loop: every `"--x" =>` literal.
    let src = include_str!("../src/main.rs");
    let mut scanned: Vec<&str> = Vec::new();
    for (i, _) in src.match_indices("\"--") {
        let rest = &src[i + 1..];
        let Some(end) = rest.find('"') else { continue };
        if rest[end..].starts_with("\" =>") && !scanned.contains(&&rest[..end]) {
            scanned.push(&rest[..end]);
        }
    }
    for a in ARMS {
        assert!(scanned.contains(&a), "{a}: an arm of main's option loop");
    }
    for a in &scanned {
        assert!(has_word(&usage, a), "{a}: an arm with no word in the usage");
    }
    let flags: Vec<&str> = src.split_once("const FLAGS: ").and_then(|(_, r)| r.split_once("];")).map(|(b, _)| b.split('"').skip(1).step_by(2).collect()).unwrap_or_default(); let (mut f, mut sc) = (flags.clone(), scanned.clone()); f.sort(); sc.sort(); assert_eq!(f, sc, "NLECLIDIDYOUMEAN (SR816): main.rs FLAGS is the option loop's arms"); // NLECLIDIDYOUMEAN (SR816): the did-you-mean list cannot drift from the arms
    for w in ["--make-src", "nle schedule", "nle render", "nle export", "nle size"] {
        assert!(usage.contains(w), "{w} in the usage");
    }
    let line3 = usage.lines().nth(2).unwrap();
    assert!(line3.contains(&format!("[--video {}]", VIDEO_NAMES.join("|"))), "the video table's words: {line3}");
    assert!(line3.contains(&format!("[--audio {}|aac:KBPS]", AUDIO_NAMES.join("|"))), "the audio table's words: {line3}");
}

// ---- NLECLIREFUSALSBYNAME (LEDGER SR801): NLE-CLI-HELP, the usage asked for (named tail block) ----
#[test]
fn cli_help_exits_zero_on_stdout() {
    let usage = usage_text();
    assert_eq!(usage.lines().next(), Some(USAGE_FIRST), "the stderr usage of `nle`");
    let roads: [&[&str]; 3] = [&["help"], &["--help"], &["export", "--help"]];
    for road in roads {
        let (code, out, err) = nle(road);
        assert_eq!(code, 0, "{road:?}: a person asked for it, exit 0");
        assert_eq!(err, "", "{road:?}: nothing on stderr");
        assert_eq!(out.lines().count(), 9, "{road:?}: nine usage lines: {out}"); // STRIACLIRANGETC (SR9186): + `nle marks`; NLECLIPASS2VALUE (SR821): + `nle completions`; STRIATIMELINEINFO (SR9228): + `nle stats`; STRIAEXPORTFRAMEUSAGE (SR10160): + `nle frame`
        assert_eq!(out.lines().next(), Some(USAGE_FIRST), "{road:?}");
        assert_eq!(out, usage, "{road:?}: stdout carries the same usage `nle` prints on stderr");
    }
}

// ---- NLECLIREFUSALSREST (LEDGER SR814): the positional numbers and the missing --out by name (named tail block) ----
#[test]
fn cli_positional_refusals() {
    let (dir, edl, srcs) = fixture("positional");
    // `--make-src`'s numbers: a bad one is refused by name, exit 1, and nothing is written.
    let made = dir.join("made.mp4");
    let m = s(&made);
    let bad_nums: [(&[&str], &str); 2] = [
        (&["--make-src", &m, "x", "50", "25"], "nle: --make-src x: not a whole number within 0..=4294967295"),
        (&["--make-src", &m, "0", "y", "25"], "nle: --make-src y: not a whole number within 0..=4294967295"),
    ];
    for (args, want) in bad_nums {
        let (code, out, err) = nle(args);
        assert_eq!((code, err.as_str(), out.as_str()), (1, format!("{want}\n").as_str(), ""), "{args:?}");
        assert!(!made.exists(), "{args:?}: refused before the file is written");
    }
    // `size --fps`: refused by name before the EDL is read or written.
    let before = std::fs::read(&edl).unwrap();
    let (code, out, err) = nle(&["size", &edl, "A", "fill", "--fps", "x"]);
    assert_eq!((code, err.as_str(), out.as_str()), (1, "nle: --fps x: not a whole number within 0..=4294967295\n", ""));
    assert_eq!(std::fs::read(&edl).unwrap(), before, "the EDL is untouched");
    // The missing `--out` of render / export: named by verb with the usage's placeholder.
    for (verb, want) in [("render", "nle: render: --out <stem> is required"), ("export", "nle: export: --out <dir> is required")] {
        let mut args: Vec<&str> = vec![verb, edl.as_str()];
        args.extend(srcs.iter().map(String::as_str));
        let (code, out, err) = nle(&args);
        assert_eq!((code, err.as_str(), out.as_str()), (1, format!("{want}\n").as_str(), ""), "{verb}");
    }
}

// ---- NLECLIDIDYOUMEAN (LEDGER SR816): an unknown flag or verb names the nearest within 2 (named tail block) ----
#[test]
fn cli_unknown_word_did_you_mean() {
    let (dir, edl, srcs) = fixture("didyoumean");
    let near: [(&[&str], &str); 3] = [
        (&["--qbulr", "2"], "nle: --qbulr: unknown flag; did you mean --qblur?"),
        (&["--qp5"], "nle: --qp5: unknown flag; did you mean --qp?"),
        (&["--zzzzzz"], "nle: --zzzzzz: unknown flag (nle export --help lists them)"), // none within 2: SR801's text unchanged
    ];
    for (i, (extra, want)) in near.iter().enumerate() {
        let out = dir.join(format!("near{i}"));
        let (code, stdout, err) = export(&edl, &srcs, &out, extra);
        assert_eq!((code, err.as_str(), stdout.as_str()), (1, format!("{want}\n").as_str(), ""), "{extra:?}");
        assert!(!out.exists(), "{extra:?}: refused before the output dir is made");
    }
    // An unknown verb near one: the hint, then the usage, exit 2 — before the EDL is read.
    let out = dir.join("verb");
    let o = s(&out);
    let mut full: Vec<&str> = vec!["exprot", edl.as_str()];
    full.extend(srcs.iter().map(String::as_str));
    full.extend(["--out", o.as_str()]);
    let roads: [&[&str]; 2] = [&["exprot"], &full];
    for road in roads {
        let (code, stdout, err) = nle(road);
        assert_eq!((code, stdout.as_str()), (2, ""), "{road:?}");
        let lines: Vec<&str> = err.lines().collect();
        assert_eq!(lines.len(), 10, "{road:?}: the hint and nine usage lines: {err}"); // STRIACLIRANGETC (SR9186): + `nle marks`; NLECLIPASS2VALUE (SR821): + `nle completions`; STRIATIMELINEINFO (SR9228): + `nle stats`; STRIAEXPORTFRAMEUSAGE (SR10160): + `nle frame`
        assert_eq!(lines[0], "nle: exprot: unknown verb; did you mean export?", "{road:?}");
        assert_eq!(lines[1], USAGE_FIRST, "{road:?}");
        assert!(!out.exists(), "{road:?}: nothing written");
    }
}

// ---- NLECLIPASS2VALUE (LEDGER SR821): `nle completions bash|zsh|fish` from main.rs FLAGS / VERBS (named tail block) ----
/// The words of main.rs `const <name>: [...]` (FLAGS / VERBS), read from the source as SR816's FLAGS pin reads them.
fn const_words(name: &str) -> Vec<&'static str> {
    let src: &'static str = include_str!("../src/main.rs");
    src.split_once(&format!("const {name}: ")).and_then(|(_, r)| r.split_once("];")).map(|(b, _)| b.split('"').skip(1).step_by(2).collect()).unwrap_or_default()
}

#[test]
fn cli_completions_scripts() {
    let (flags, verbs) = (const_words("FLAGS"), const_words("VERBS"));
    assert!(!flags.is_empty() && !verbs.is_empty(), "FLAGS / VERBS read from main.rs");
    assert!(verbs.contains(&"completions"), "the verb is in VERBS: {verbs:?}");
    let words: Vec<&str> = verbs.iter().chain(flags.iter()).copied().collect();
    let script = |shell: &str| {
        let (code, out, err) = nle(&["completions", shell]);
        assert_eq!((code, err.as_str()), (0, ""), "completions {shell}");
        out
    };
    // bash: ONE `complete` line naming every word.
    let bash = script("bash");
    assert_eq!(bash.lines().count(), 1, "{bash}");
    assert!(bash.starts_with("complete ") && bash.ends_with(" nle\n"), "{bash}");
    // zsh: `#compdef nle` first, every word in the script.
    let zsh = script("zsh");
    assert_eq!(zsh.lines().next(), Some("#compdef nle"), "{zsh}");
    for (shell, text) in [("bash", &bash), ("zsh", &zsh)] {
        for w in &words {
            assert!(has_word(text, w), "{shell}: {w} in {text}");
        }
    }
    // fish: one line per word, a `--name` word as `-l name`, a verb as `-a` at the first word.
    let fish = script("fish");
    assert_eq!(fish.lines().count(), words.len(), "{fish}");
    for w in &words {
        let line = match w.strip_prefix("--") {
            Some(l) => format!("complete -c nle -l {l}"),
            None => format!("complete -c nle -n __fish_use_subcommand -a {w}"),
        };
        assert!(fish.lines().any(|x| x == line), "fish: {line:?} in {fish}");
    }
    // Refusals by SR801's grammar, exit 1, nothing on stdout.
    let refused: [(&[&str], &str); 2] = [
        (&["completions", "tcsh"], "nle: completions tcsh: one of bash|zsh|fish\n"),
        (&["completions"], "nle: completions: a value is required\n"),
    ];
    for (args, want) in refused {
        let (code, out, err) = nle(args);
        assert_eq!((code, err.as_str(), out.as_str()), (1, want, ""), "{args:?}");
    }
    // A misspelt verb: SR816's hint names it, then the usage, exit 2.
    let (code, out, err) = nle(&["completoins", "bash"]);
    assert_eq!((code, out.as_str()), (2, ""));
    let lines: Vec<&str> = err.lines().collect();
    assert_eq!(lines.len(), 10, "the hint and nine usage lines: {err}"); // STRIACLIRANGETC (SR9186): + `nle marks`; STRIATIMELINEINFO (SR9228): + `nle stats`; STRIAEXPORTFRAMEUSAGE (SR10160): + `nle frame`
    assert_eq!(lines[0], "nle: completoins: unknown verb; did you mean completions?");
    assert_eq!(lines[1], USAGE_FIRST);
    assert_eq!(lines[7], "       nle completions bash|zsh|fish"); // STRIATIMELINEINFO (SR9228): `nle stats` sits before it
}

// ---- STRIATIMELINEINFO (LEDGER SR9228): `nle stats <edl>`, the document's facts as one JSON line (named tail block) ----
/// `nle stats` over [`EDL`] (no `--src`: no media is read) prints ONE JSON line: V1 + A1, six clips, end 35 =
/// 00:00:01:10 at 25 fps, no transitions, A in four clips, B in two, nothing unused; rc 0, nothing on stderr. A missing
/// file is refused by name (rc 1); a misspelt `stsats` names `stats`; the completions carry the word.
#[test]
fn cli_stats_prints_the_facts() {
    let dir = scratch("stats");
    let edl = dir.join("cut.edl");
    std::fs::write(&edl, EDL).unwrap();
    let (code, line, err) = nle(&["stats", &s(&edl)]);
    assert_eq!((code, err.as_str()), (0, ""), "{line}");
    assert_eq!(
        line,
        "{\"tracks\":2,\"video\":1,\"audio\":1,\"clips\":6,\"end\":35,\"timecode\":\"00:00:01:10\",\"transitions\":0,\"xfades\":0,\"reels\":[{\"reel\":\"A\",\"clips\":4},{\"reel\":\"B\",\"clips\":2}],\"unused\":[]}\n"
    );
    let (code, _, err) = nle(&["stats", &s(&dir.join("missing.edl"))]);
    assert_eq!(code, 1, "{err}");
    assert!(err.starts_with("nle: ") && err.contains("missing.edl"), "{err}");
    let (code, _, err) = nle(&["stsats", &s(&edl)]);
    assert_eq!(code, 2, "{err}");
    assert_eq!(err.lines().next(), Some("nle: stsats: unknown verb; did you mean stats?"));
    let (code, out, _) = nle(&["completions", "bash"]);
    assert_eq!(code, 0);
    assert!(out.split(|c: char| c == ' ' || c == '"').any(|w| w == "stats"), "{out}");
    println!("striatimelineinfo: nle stats -> {}", line.trim());
}

// ---- STRIAEXPORTPRESETS (LEDGER SR871): `nle export --preset web|archive|proxy` through stria's ONE preset table (named tail block) ----
#[test]
fn cli_export_preset_proxy_is_its_knobs() {
    let (dir, edl, srcs) = fixture("preset");
    let (code, preset, err) = export(&edl, &srcs, &dir.join("preset"), &["--preset", "proxy"]);
    assert_eq!(code, 0, "{err}");
    let (code, knobs, err) = export(&edl, &srcs, &dir.join("knobs"), &["--video", "h264", "--crf", "32", "--audio", "aac:64", "--scale", "2"]); // STRIAEXPORTPRESETSNEXT (SR989): proxy halves the frame
    assert_eq!(code, 0, "{err}");
    assert_eq!(preset, knobs, "the preset is its knobs, byte-exact");
    assert!(preset.starts_with("{\"codec\":\"h264\",\"frames\":35,"), "{preset}");
    assert_eq!(std::fs::read(dir.join("preset/movie.mp4")).unwrap(), std::fs::read(dir.join("knobs/movie.mp4")).unwrap(), "the same movie");
    // The last flag written wins: a knob after the preset overrides it.
    let (code, over, err) = export(&edl, &srcs, &dir.join("over"), &["--preset", "proxy", "--video", "png"]);
    assert_eq!(code, 0, "{err}");
    assert!(over.starts_with("{\"codec\":\"png\","), "{over}");
    assert!(usage_text().lines().nth(2).unwrap().contains(&format!("[--preset {}]", stria::nle_export::preset_words())), "the usage names the presets");
    println!("cli_export_preset: {preset}");
}

#[test]
fn cli_export_preset_refused_by_name() {
    let (dir, edl, srcs) = fixture("preset-refused");
    for (i, (extra, want)) in [(&["--preset", "gif"][..], "nle: --preset gif: one of web|archive|proxy"), (&["--preset"][..], "nle: --preset: a value is required")].iter().enumerate() {
        let out = dir.join(format!("refused{i}"));
        let (code, stdout, err) = export(&edl, &srcs, &out, extra);
        assert_eq!((code, err.as_str(), stdout.as_str()), (1, format!("{want}\n").as_str(), ""), "{extra:?}");
        assert!(!out.exists(), "{extra:?}: refused before the output dir is made");
    }
}

// ---- STRIAEXPORTPRESETSMORE (LEDGER SR948): a `--bitrate` after a crf preset drops the preset's crf (named tail block) ----
#[test]
fn cli_export_preset_bitrate_overrides_its_crf() {
    let (dir, edl, srcs) = fixture("preset-bitrate");
    let (code, preset, err) = export(&edl, &srcs, &dir.join("preset"), &["--preset", "web", "--bitrate", "800"]);
    assert_eq!(code, 0, "{err}");
    let (code, knobs, err) = export(&edl, &srcs, &dir.join("knobs"), &["--video", "h264", "--aq", "10", "--scenecut", "40", "--audio", "aac", "--bitrate", "800"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(preset, knobs, "web's aq / scenecut kept, its crf dropped for the explicit bitrate, byte-exact");
    assert_eq!(std::fs::read(dir.join("preset/movie.mp4")).unwrap(), std::fs::read(dir.join("knobs/movie.mp4")).unwrap(), "the same movie");
    println!("cli_export_preset_bitrate: {preset}");
}

#[test]
fn cli_export_explicit_crf_bitrate_still_exclusive() {
    let (dir, edl, srcs) = fixture("preset-crf-bitrate");
    let out = dir.join("refused");
    let (code, stdout, err) = export(&edl, &srcs, &out, &["--preset", "web", "--crf", "20", "--bitrate", "800"]);
    assert_eq!((code, err.as_str(), stdout.as_str()), (1, "nle: --bitrate and --crf are exclusive\n", ""));
    assert!(!out.exists(), "refused before the output dir is made");
}

// ---- STRIAEXPORTPRESETSNEXT (LEDGER SR989): `nle export --scale N`, the knob a preset's scale assigns (named tail block) ----
#[test]
fn striaexportpresetsnext_cli_scale_one_is_the_bare_export() {
    let (dir, edl, srcs) = fixture("scale-one");
    let (code, bare, err) = export(&edl, &srcs, &dir.join("bare"), &["--video", "h264"]);
    assert_eq!(code, 0, "{err}");
    let (code, one, err) = export(&edl, &srcs, &dir.join("one"), &["--video", "h264", "--scale", "1"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(bare, one, "--scale 1 is no scale");
    assert_eq!(std::fs::read(dir.join("bare/video.mp4")).unwrap(), std::fs::read(dir.join("one/video.mp4")).unwrap(), "byte-identical");
}

#[test]
fn striaexportpresetsnext_cli_preset_scale_then_knob_wins() {
    let (dir, edl, srcs) = fixture("scale-over");
    let (code, half, err) = export(&edl, &srcs, &dir.join("half"), &["--preset", "proxy"]);
    assert_eq!(code, 0, "{err}");
    let (code, full, err) = export(&edl, &srcs, &dir.join("full"), &["--preset", "proxy", "--scale", "1"]);
    assert_eq!(code, 0, "{err}");
    let (code, knobs, err) = export(&edl, &srcs, &dir.join("knobs"), &["--video", "h264", "--crf", "32", "--audio", "aac:64"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(full, knobs, "a --scale after the preset wins (the last flag written)");
    assert_ne!(std::fs::read(dir.join("half/movie.mp4")).unwrap(), std::fs::read(dir.join("full/movie.mp4")).unwrap(), "proxy's own scale halves the frame");
    assert!(usage_text().lines().nth(2).unwrap().contains("[--scale N]"), "the usage names --scale");
    println!("striaexportpresetsnext cli: {half}");
}
// ---- STRIASTACKTOOL (LEDGER SR9093): `schedule` prints a stack step's layers (named tail block) ----

/// STRIASTACK's three layers as CMX text: V1 A opaque, V2 B at 40 %, V3 C[0,10)@10 at 50 % (`* UNA ALPHA`), 30 ticks.
const STACK_EDL: &str = "TITLE: NLESTACK
FCM: NON-DROP FRAME
* UNA FPS 25
* UNA SOURCE A 00:00:02:00
* UNA SOURCE B 00:00:02:00
* UNA SOURCE C 00:00:02:00

001  A        V     C        00:00:00:00 00:00:01:05 00:00:00:00 00:00:01:05
002  B        V2    C        00:00:00:00 00:00:01:05 00:00:00:00 00:00:01:05
* UNA ALPHA 40
003  C        V3    C        00:00:00:00 00:00:00:10 00:00:00:10 00:00:00:20
* UNA ALPHA 50
";

/// A stack step's line ends ` layers=3 stack=A:<t>@40/100 vmix=B:<t>@50/100` (bottom to top); a two-layer step's line ends ` layers=2 vmix=<e>`.
#[test]
fn striastacktool_schedule_prints_the_stack() {
    let dir = scratch("stack");
    let mut srcs = Vec::new();
    for (reel, base) in [("A", "0"), ("B", "1000"), ("C", "2000")] {
        let p = dir.join(format!("{reel}.mp4"));
        let (code, _, err) = nle(&["--make-src", &s(&p), base, "50", "25"]);
        assert_eq!(code, 0, "--make-src {base}: {err}");
        srcs.push("--src".to_string());
        srcs.push(format!("{reel}={}", s(&p)));
    }
    let edl = dir.join("stack.edl");
    std::fs::write(&edl, STACK_EDL).unwrap();
    let e = s(&edl);
    let mut args: Vec<&str> = vec!["schedule", e.as_str()];
    args.extend(srcs.iter().map(String::as_str));
    let (code, out, err) = nle(&args);
    assert_eq!(code, 0, "{err}");
    let at = |t: i64| out.lines().find(|l| l.starts_with(&format!("out={t} "))).unwrap_or_else(|| panic!("no step {t}: {out}")).to_string();
    let l12 = at(12);
    assert!(l12.starts_with("out=12 kind=V track=V3 src=C src_t=2 len=1 "), "{l12}");
    assert!(l12.ends_with(" layers=3 stack=A:12@40/100 vmix=B:12@50/100"), "{l12}"); // STRIAKSTACKPAINT (SR9143): the vmix layer (NLE-STACK-VMIX-ON-STACK)
    let l5 = at(5);
    assert!(l5.starts_with("out=5 kind=V track=V2 src=B src_t=5 len=1 seek_ns="), "{l5}");
    assert!(l5.ends_with(" layers=2 vmix=A:5@40/100"), "a two-layer step names its vmix layer: {l5}"); // STRIASTACKPAINT (SR9119): the vmix layer (NLE-STACK-VMIX-PRINT)
}

// ---- STRIAEXPORTCHAPTERSCLI (LEDGER SR9136): `nle export` writes the face's chapters sidecar (named tail block) ----

/// The markers inside the exported range (the whole timeline, 35 ticks) become `<out>/chapters.txt` through the face's ONE
/// writer (`stria::nle_face::chapters_done`), named on stderr as `nle: chapters.txt <n> chapters`; stdout's one JSON line is
/// unchanged. No marker: no file, no line.
#[test]
fn striaexportchapterscli_export_writes_chapters() {
    let (dir, edl, srcs) = fixture("striaexportchapterscli");
    let marked = dir.join("marked.edl");
    let text = EDL.replacen("* UNA SOURCE B 00:00:02:00\n", "* UNA SOURCE B 00:00:02:00\n* UNA MARKER 00:00:00:05 \"Intro\"\n* UNA MARKER 00:00:01:00 \"End\"\n", 1);
    assert_ne!(text, EDL, "the marker lines went in");
    std::fs::write(&marked, text).unwrap();
    let out = dir.join("out");
    let (code, stdout, err) = export(&s(&marked), &srcs, &out, &["--video", "raw", "--fps", "25"]);
    assert_eq!(code, 0, "{err}");
    assert!(stdout.starts_with("{\"codec\":\"raw\","), "{stdout}");
    assert!(err.lines().any(|l| l == "nle: chapters.txt 2 chapters"), "{err}");
    let chapters = std::fs::read_to_string(out.join(stria::nle_face::CHAPTERS_FILE)).unwrap();
    assert_eq!(
        chapters,
        ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000000000\nSTART=200000000\nEND=1000000000\ntitle=Intro\n[CHAPTER]\nTIMEBASE=1/1000000000\nSTART=1000000000\nEND=1400000000\ntitle=End\n"
    );

    let none = dir.join("none");
    let (code, _, err) = export(&edl, &srcs, &none, &["--video", "raw", "--fps", "25"]);
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("chapters.txt"), "{err}");
    assert!(!none.join(stria::nle_face::CHAPTERS_FILE).exists(), "no markers, no file");
    println!("striaexportchapterscli: {} bytes, 2 chapters", chapters.len());
}

// ---- STRIACHAPTERSCLIRANGE (LEDGER SR9154): `nle export` renders the document's marked range unless --all (named tail block) ----

/// The fixture EDL with `* UNA MARK <mark>` and SR9136's two markers (ticks 5 and 25) after the SOURCE lines.
fn marked_edl(dir: &Path, name: &str, mark: &str) -> String {
    let p = dir.join(name);
    let text = EDL.replacen("* UNA SOURCE B 00:00:02:00\n", &format!("* UNA SOURCE B 00:00:02:00\n* UNA MARK {mark}\n* UNA MARKER 00:00:00:05 \"Intro\"\n* UNA MARKER 00:00:01:00 \"End\"\n"), 1);
    assert_ne!(text, EDL, "the mark lines went in");
    std::fs::write(&p, text).unwrap();
    s(&p)
}

/// A document marked 10..30 exports those 20 ticks (`nle: export ticks 10..30` on stderr) and its chapters follow the
/// range: only "End" (tick 25) is inside, 15 ticks from the range start, ending at the range's end. `--all` exports the
/// whole 35 ticks with both chapters and no ticks line.
#[test]
fn striachaptersclirange_export_renders_the_marked_range() {
    let (dir, _, srcs) = fixture("striachaptersclirange");
    let marked = marked_edl(&dir, "marked.edl", "10 30");
    let out = dir.join("out");
    let (code, stdout, err) = export(&marked, &srcs, &out, &["--video", "raw", "--fps", "25"]);
    assert_eq!(code, 0, "{err}");
    assert!(stdout.starts_with("{\"codec\":\"raw\",\"frames\":20,"), "{stdout}");
    assert!(err.lines().any(|l| l == "nle: export ticks 10..30"), "{err}");
    assert!(err.lines().any(|l| l == "nle: chapters.txt 1 chapter"), "{err}");
    let chapters = std::fs::read_to_string(out.join(stria::nle_face::CHAPTERS_FILE)).unwrap();
    assert_eq!(chapters, ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000000000\nSTART=600000000\nEND=800000000\ntitle=End\n");
    assert_eq!(std::fs::read(out.join("video.rgba")).unwrap().len(), 20 * W * H * 4);

    let all = dir.join("all");
    let (code, stdout, err) = export(&marked, &srcs, &all, &["--video", "raw", "--fps", "25", "--all"]);
    assert_eq!(code, 0, "{err}");
    assert!(stdout.starts_with(&format!("{{\"codec\":\"raw\",\"frames\":{TICKS},")), "{stdout}");
    assert!(!err.contains("nle: export ticks"), "{err}");
    assert!(err.lines().any(|l| l == "nle: chapters.txt 2 chapters"), "{err}");
    println!("striachaptersclirange: marked 20 frames 1 chapter, --all {TICKS} frames 2 chapters");
}

/// Marks past the timeline's end (40..50 on 35 ticks) hold no tick: refused by the face's own words, exit 1, before the
/// output dir is made; `--all` exports the whole timeline.
#[test]
fn striachaptersclirange_empty_marked_range_refused() {
    let (dir, _, srcs) = fixture("striachaptersclirange-empty");
    let marked = marked_edl(&dir, "past.edl", "40 50");
    let out = dir.join("out");
    let (code, stdout, err) = export(&marked, &srcs, &out, &["--video", "raw", "--fps", "25"]);
    assert_eq!((code, err.as_str(), stdout.as_str()), (1, "nle: export: the marks 40..50 are past the timeline's end 35\n", ""));
    assert!(!out.exists(), "refused before the output dir is made");
    let all = dir.join("all");
    let (code, stdout, err) = export(&marked, &srcs, &all, &["--video", "raw", "--fps", "25", "--all"]);
    assert_eq!(code, 0, "{err}");
    assert!(stdout.starts_with(&format!("{{\"codec\":\"raw\",\"frames\":{TICKS},")), "{stdout}");
    assert!(!err.contains("nle: export ticks"), "{err}");
    assert!(err.lines().any(|l| l == "nle: chapters.txt 2 chapters"), "{err}");
    println!("striachaptersclirange: marked 20 frames 1 chapter, --all {TICKS} frames 2 chapters");
}
// ---- STRIACLIRANGE (LEDGER SR9172): schedule / render take the marked range; an explicit --range wins (named tail block) ----

/// `nle <verb> <edl> <srcs> <extra>`.
fn run(verb: &str, edl: &str, srcs: &[String], extra: &[&str]) -> (i32, String, String) {
    let mut args: Vec<&str> = vec![verb, edl];
    args.extend(srcs.iter().map(String::as_str));
    args.extend_from_slice(extra);
    nle(&args)
}

/// The `kind=V` step lines of a schedule's stdout.
fn v_lines(stdout: &str) -> Vec<&str> {
    stdout.lines().filter(|l| l.contains(" kind=V ")).collect()
}

/// A document marked 10..30: `schedule` prints 20 video steps from `out=10` and `render` writes 20 frames, each naming
/// `nle: <verb> ticks 10..30` on stderr; `--all` is the whole 35 ticks with no ticks line.
#[test]
fn striaclirange_schedule_and_render_take_the_marked_range() {
    let (dir, _, srcs) = fixture("striaclirange-marked");
    let marked = marked_edl(&dir, "marked.edl", "10 30");
    let (code, stdout, err) = run("schedule", &marked, &srcs, &[]);
    assert_eq!(code, 0, "{err}");
    let v = v_lines(&stdout);
    assert_eq!(v.len(), 20, "{stdout}");
    assert!(v[0].starts_with("out=10 "), "{stdout}");
    assert!(err.lines().any(|l| l == "nle: schedule ticks 10..30"), "{err}");
    let (code, stdout, err) = run("schedule", &marked, &srcs, &["--all"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(v_lines(&stdout).len(), TICKS, "{stdout}");
    assert!(!err.contains("nle: schedule ticks"), "{err}");

    let stem = s(&dir.join("r"));
    let (code, stdout, err) = run("render", &marked, &srcs, &["--out", &stem]);
    assert_eq!(code, 0, "{err}");
    assert!(stdout.starts_with("{\"frames\":20,"), "{stdout}");
    assert!(err.lines().any(|l| l == "nle: render ticks 10..30"), "{err}");
    assert_eq!(std::fs::read(format!("{stem}.rgba")).unwrap().len(), 20 * W * H * 4);
    let (code, stdout, err) = run("render", &marked, &srcs, &["--out", &stem, "--all"]);
    assert_eq!(code, 0, "{err}");
    assert!(stdout.starts_with(&format!("{{\"frames\":{TICKS},")), "{stdout}");
    assert!(!err.contains("nle: render ticks"), "{err}");
    println!("striaclirange: marked schedule 20 steps, render 20 frames; --all {TICKS}");
}

/// `--range` wins over the document's marks and over `--all`; an out past the end is clipped as the marks' is.
#[test]
fn striaclirange_explicit_range_wins() {
    let (dir, edl, srcs) = fixture("striaclirange-explicit");
    let marked = marked_edl(&dir, "marked.edl", "10 30");
    let out = dir.join("out");
    let (code, stdout, err) = export(&marked, &srcs, &out, &["--video", "raw", "--range", "0..5"]);
    assert_eq!(code, 0, "{err}");
    assert!(stdout.starts_with("{\"codec\":\"raw\",\"frames\":5,"), "{stdout}");
    assert!(err.lines().any(|l| l == "nle: export ticks 0..5"), "{err}");
    let (code, stdout, err) = run("schedule", &marked, &srcs, &["--range", "5..8", "--all"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(v_lines(&stdout).len(), 3, "{stdout}");
    assert!(err.lines().any(|l| l == "nle: schedule ticks 5..8"), "{err}");
    let (code, stdout, err) = run("schedule", &edl, &srcs, &["--range", "30..90"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(v_lines(&stdout).len(), 5, "{stdout}");
    assert!(err.lines().any(|l| l == "nle: schedule ticks 30..35"), "{err}");
}

/// Every bad range is refused by name, exit 1, before render's files or export's dir are made.
#[test]
fn striaclirange_range_refused_by_name() {
    let (dir, edl, srcs) = fixture("striaclirange-refused");
    let refusals: [(&str, &str); 5] = [
        ("40..50", "nle: --range 40..50: the marks 40..50 are past the timeline's end 35"),
        ("30..10", "nle: --range 30..10: the in mark is not before the out mark"),
        ("10..10", "nle: --range 10..10: the in mark is not before the out mark"),
        ("-5..10", "nle: --range -5..10: negative time"),
        ("x", "nle: --range x: IN..OUT in ticks or HH:MM:SS:FF expected"), // STRIACLIRANGETC (SR9186): the timecode form named
    ];
    for (i, (v, want)) in refusals.into_iter().enumerate() {
        let out = dir.join(format!("out{i}"));
        let (code, stdout, err) = export(&edl, &srcs, &out, &["--video", "raw", "--range", v]);
        assert_eq!((code, err.as_str(), stdout.as_str()), (1, format!("{want}\n").as_str(), ""), "{v}");
        assert!(!out.exists(), "{v}: refused before the output dir is made");
    }
    let past = marked_edl(&dir, "past.edl", "40 50");
    let stem = dir.join("r");
    let st = s(&stem);
    let (code, stdout, err) = run("render", &past, &srcs, &["--out", &st]);
    assert_eq!((code, err.as_str(), stdout.as_str()), (1, "nle: render: the marks 40..50 are past the timeline's end 35\n", ""));
    assert!(!dir.join("r.rgba").exists(), "refused before the files are made");
}

// ---- STRIACLIRANGETC (LEDGER SR9186): --range timecodes and `nle marks` (named tail block) ----

/// `--range` takes a pair of `HH:MM:SS:FF` timecodes at the timeline's 25 fps: `00:00:00:10..00:00:01:05` is ticks 10..30
/// (20 frames, `nle: export ticks 10..30`), `00:00:00:05..00:00:00:08` schedules 3 video steps, as the tick pairs do.
#[test]
fn striaclirangetc_range_takes_timecodes() {
    let (dir, edl, srcs) = fixture("striaclirangetc-tc");
    let out = dir.join("out");
    let (code, stdout, err) = export(&edl, &srcs, &out, &["--video", "raw", "--range", "00:00:00:10..00:00:01:05"]);
    assert_eq!(code, 0, "{err}");
    assert!(stdout.starts_with("{\"codec\":\"raw\",\"frames\":20,"), "{stdout}");
    assert!(err.lines().any(|l| l == "nle: export ticks 10..30"), "{err}");
    let (code, stdout, err) = run("schedule", &edl, &srcs, &["--range", "00:00:00:05..00:00:00:08"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(v_lines(&stdout).len(), 3, "{stdout}");
    assert!(err.lines().any(|l| l == "nle: schedule ticks 5..8"), "{err}");
}

/// A mixed pair, a frame field at or past the fps, and a drop-frame side are each refused by name, exit 1, before the
/// output dir is made.
#[test]
fn striaclirangetc_tc_refused_by_name() {
    let (dir, edl, srcs) = fixture("striaclirangetc-refused");
    let refusals: [(&str, &str); 4] = [
        ("10..00:00:01:05", "nle: --range 10..00:00:01:05: a mixed pair: both ticks or both HH:MM:SS:FF"),
        ("00:00:00:10..30", "nle: --range 00:00:00:10..30: a mixed pair: both ticks or both HH:MM:SS:FF"),
        ("00:00:00:30..00:00:01:00", "nle: --range 00:00:00:30..00:00:01:00: 00:00:00:30: not HH:MM:SS:FF at 25 fps"),
        ("00:00:00;10..00:00:01:00", "nle: --range 00:00:00;10..00:00:01:00: 00:00:00;10: drop-frame timecode is not supported"),
    ];
    for (i, (v, want)) in refusals.into_iter().enumerate() {
        let out = dir.join(format!("out{i}"));
        let (code, stdout, err) = export(&edl, &srcs, &out, &["--video", "raw", "--range", v]);
        assert_eq!((code, err.as_str(), stdout.as_str()), (1, format!("{want}\n").as_str(), ""), "{v}");
        assert!(!out.exists(), "{v}: refused before the output dir is made");
    }
}

/// `nle marks` prints ONE JSON line, exit 0, nothing on stderr: a document marked 10..30 with markers at 5 and 25; an
/// unmarked one (null marks, the whole 0..35); marks past the end (the range refused by the face's words, still exit 0).
/// The verb is in the usage, and a near miss names it.
#[test]
fn striaclirangetc_marks_prints_json() {
    let (dir, edl, _) = fixture("striaclirangetc-marks");
    let marked = marked_edl(&dir, "marked.edl", "10 30");
    let (code, stdout, err) = nle(&["marks", &marked]);
    assert_eq!((code, err.as_str()), (0, ""), "{stdout}");
    assert_eq!(
        stdout,
        "{\"fps\":25,\"end\":35,\"marks\":{\"in\":10,\"out\":30,\"in_tc\":\"00:00:00:10\",\"out_tc\":\"00:00:01:05\"},\"range\":{\"in\":10,\"out\":30,\"in_tc\":\"00:00:00:10\",\"out_tc\":\"00:00:01:05\",\"whole\":false},\"markers\":[{\"t\":5,\"tc\":\"00:00:00:05\",\"name\":\"Intro\"},{\"t\":25,\"tc\":\"00:00:01:00\",\"name\":\"End\"}]}\n"
    );
    let (code, stdout, err) = nle(&["marks", &edl]);
    assert_eq!((code, err.as_str()), (0, ""), "{stdout}");
    assert_eq!(
        stdout,
        "{\"fps\":25,\"end\":35,\"marks\":{\"in\":null,\"out\":null,\"in_tc\":null,\"out_tc\":null},\"range\":{\"in\":0,\"out\":35,\"in_tc\":\"00:00:00:00\",\"out_tc\":\"00:00:01:10\",\"whole\":true},\"markers\":[]}\n"
    );
    let past = marked_edl(&dir, "past.edl", "40 50");
    let (code, stdout, err) = nle(&["marks", &past]);
    assert_eq!((code, err.as_str()), (0, ""), "{stdout}");
    assert!(stdout.contains("\"range\":{\"in\":40,\"out\":40,\"in_tc\":\"00:00:01:15\",\"out_tc\":\"00:00:01:15\",\"whole\":false,\"refused\":\"the marks 40..50 are past the timeline's end 35\"}"), "{stdout}");
    let (code, out, err) = nle(&["marks", &edl, "--fps", "x"]);
    assert_eq!((code, err.as_str(), out.as_str()), (1, "nle: --fps x: not a whole number within 0..=4294967295\n", ""));
    assert_eq!(usage_text().lines().nth(7), Some("       nle marks <edl> [--fps N]")); // STRIAEXPORTFRAMEUSAGE (SR10160): the eighth line; `nle frame` is last
    let (code, _, err) = nle(&["mark", &edl]);
    assert_eq!(code, 2);
    assert_eq!(err.lines().next(), Some("nle: mark: unknown verb; did you mean marks?"), "{err}");
    println!("striaclirangetc: marks marked / unmarked / past printed");
}
// ---- STRIAWITNESSJSONESCFACE (LEDGER SR10088): `nle marks` names through the one JSON escape (named tail block) ----

/// Two markers whose EDL names are `"a\\b\"c"` (a backslash and a quote) and `"x\ny"` (a real LF once read): `nle marks`
/// prints ONE line holding `"name":"a\\b\"c"` and `"name":"x\ny"` (hand-worked), as the witness's `"markers"` does.
#[test]
fn striawitnessjsonescface_marks_names_escaped() {
    let dir = scratch("striawitnessjsonescface-marks");
    let edl = dir.join("named.edl");
    let text = EDL.replacen("* UNA SOURCE B 00:00:02:00\n", "* UNA SOURCE B 00:00:02:00\n* UNA MARKER 00:00:00:05 \"a\\\\b\\\"c\"\n* UNA MARKER 00:00:01:00 \"x\\ny\"\n", 1);
    assert_ne!(text, EDL, "the marker lines went in");
    std::fs::write(&edl, text).unwrap();
    let (code, stdout, err) = nle(&["marks", &s(&edl)]);
    assert_eq!((code, err.as_str()), (0, ""), "{stdout}");
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    assert!(stdout.contains(r#"{"t":5,"tc":"00:00:00:05","name":"a\\b\"c"}"#), "{stdout}");
    assert!(stdout.contains(r#"{"t":25,"tc":"00:00:01:00","name":"x\ny"}"#), "{stdout}");
    println!("striawitnessjsonescface: {stdout}");
}

// ---- STRIAEXPORTFRAMEFORMATCLITEST (LEDGER SR10115): `nle frame` refuses a non-png path at the binary (named tail block) ----
/// `nle frame <edl> 7 <out>`: a `.jpg` / `.jpeg` / `.webp` / `.JPG` out is refused through `save_frame`'s `frame_format`
/// as `nle: frame: <out>: <FRAME_FORMATS>`, exit 1, nothing on stdout, no file; `.png` and `.PNG` write the 64x48 frame.
#[test]
fn striaexportframeformatclitest_frame_refuses_non_png() {
    use stria::nle_face::FRAME_FORMATS;
    let (dir, edl, srcs) = fixture("striaexportframeformatclitest");
    let frame = |out: &Path| {
        let o = s(out);
        let mut args: Vec<&str> = vec!["frame", edl.as_str(), "7", o.as_str()];
        args.extend(srcs.iter().map(String::as_str));
        nle(&args)
    };
    for name in ["x.jpg", "x.jpeg", "x.webp", "x.JPG"] {
        let out = dir.join(name);
        let (code, stdout, err) = frame(&out);
        let want = format!("nle: frame: {}: {FRAME_FORMATS}\n", out.display());
        assert_eq!((code, err.as_str(), stdout.as_str()), (1, want.as_str(), ""), "{name}");
        assert!(!out.exists(), "{name}: nothing written");
    }
    for name in ["x.png", "x.PNG"] {
        let out = dir.join(name);
        let (code, stdout, err) = frame(&out);
        let want = format!("nle: frame 7 {W}x{H} -> {}\n", out.display());
        assert_eq!((code, err.as_str(), stdout.as_str()), (0, "", want.as_str()), "{name}");
        assert!(std::fs::read(&out).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"), "{name}: a PNG");
    }
    println!("striaexportframeformatclitest: jpg jpeg webp JPG refused exit 1, png PNG written 64x48");
}

// ---- STRIATCNTSCNEWCLI (LEDGER SR10106): the `--fps` doc names NTSC media (named tail block) ----
/// STRIATCNTSCNEWCLI: main.rs's module doc (`//!` lines) says a 23.976 / 29.97 / 47.952 / 59.94 / 119.88 media file in the
/// `<edl>` place takes its NTSC base over `--fps` (SR9992's `Sources::from_media`; 47.952 / 119.88 by SR10153).
/// A doc pin only; the behavioural test is owed (NLE-TC-NTSC-NEW-CLI-TEST).
#[test]
fn striatcntscnewcli_fps_doc_names_ntsc() {
    let src = include_str!("../src/main.rs");
    let doc: String = src.lines().filter(|l| l.starts_with("//!")).collect::<Vec<_>>().join("\n");
    assert!(doc.contains("23.976 / 29.97 / 47.952 / 59.94 / 119.88 (that file's NTSC base wins"), "the --fps doc names the NTSC override");
    println!("striatcntscnewcli: the --fps doc names 23.976 / 29.97 / 47.952 / 59.94 / 119.88 media");
}

// ---- STRIAEXPORTFRAMETCCLITEST (LEDGER SR10159): `nle frame` takes HH:MM:SS:FF at the binary (named tail block) ----
/// `nle frame <edl> 00:00:00:07 <out>` saves the same frame as `nle frame <edl> 7 <out>` (SR10117's `tc_word` at the
/// fixture's 25 fps): both print `nle: frame 7 64x48 -> <out>`, exit 0, and the two files hold the same bytes. With no out,
/// `00:00:01:05` is tick 30 (hand-worked: 1 s * 25 + 5) and lands beside the EDL as `cut-00-00-01-05.png` (`frame_path`).
#[test]
fn striaexportframetcclitest_timecode_is_its_tick() {
    let (dir, edl, srcs) = fixture("striaexportframetcclitest-tc");
    let frame = |at: &str, out: Option<&Path>| {
        let o = out.map(s);
        let mut args: Vec<&str> = vec!["frame", edl.as_str(), at];
        args.extend(o.as_deref());
        args.extend(srcs.iter().map(String::as_str));
        nle(&args)
    };
    let (tick, tc) = (dir.join("tick.png"), dir.join("tc.png"));
    for (at, out) in [("7", &tick), ("00:00:00:07", &tc)] {
        let (code, stdout, err) = frame(at, Some(out.as_path()));
        let want = format!("nle: frame 7 {W}x{H} -> {}\n", out.display());
        assert_eq!((code, err.as_str(), stdout.as_str()), (0, "", want.as_str()), "{at}");
    }
    assert_eq!(std::fs::read(&tc).unwrap(), std::fs::read(&tick).unwrap(), "the timecode's frame is the tick's frame");
    let named = dir.join("cut-00-00-01-05.png");
    let (code, stdout, err) = frame("00:00:01:05", None);
    let want = format!("nle: frame 30 {W}x{H} -> {}\n", named.display());
    assert_eq!((code, err.as_str(), stdout.as_str()), (0, "", want.as_str()));
    assert!(std::fs::read(&named).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"), "the default name holds a PNG");
    println!("striaexportframetcclitest: 00:00:00:07 = tick 7 byte for byte; 00:00:01:05 = tick 30 -> cut-00-00-01-05.png");
}

/// A bad timecode is refused by name after the load, exit 1, nothing on stdout, no file: a frame field at the fps
/// (`00:00:00:30` at 25), a drop-frame word, a three-field word, and a timeline with no integer fps (a header-only
/// `* UNA FPS 24` + `* UNA NTSC` document, 1001/24000). A word with no ':' is a tick word (SR10117's detection rule), so
/// the all-';' `00;00;00;07` is `not a whole tick`, refused before the load.
#[test]
fn striaexportframetcclitest_timecode_refused_by_name() {
    let (dir, edl, srcs) = fixture("striaexportframetcclitest-refused");
    let refusals: [(&str, &str); 4] = [
        ("00:00:00:30", "nle: frame: 00:00:00:30: not HH:MM:SS:FF at 25 fps"),
        ("00:00:00;07", "nle: frame: 00:00:00;07: drop-frame timecode is not supported"),
        ("00:00:07", "nle: frame: 00:00:07: not HH:MM:SS:FF at 25 fps"),
        ("00;00;00;07", "nle: frame 00;00;00;07: not a whole tick"),
    ];
    for (i, (at, want)) in refusals.into_iter().enumerate() {
        let out = dir.join(format!("r{i}.png"));
        let o = s(&out);
        let mut args: Vec<&str> = vec!["frame", edl.as_str(), at, o.as_str()];
        args.extend(srcs.iter().map(String::as_str));
        let (code, stdout, err) = nle(&args);
        assert_eq!((code, err.as_str(), stdout.as_str()), (1, format!("{want}\n").as_str(), ""), "{at}");
        assert!(!out.exists(), "{at}: nothing written");
    }
    let ntsc = dir.join("ntsc.edl");
    std::fs::write(&ntsc, "* UNA FPS 24\n* UNA NTSC\n").unwrap();
    let out = dir.join("n.png");
    let (n, o) = (s(&ntsc), s(&out));
    let (code, stdout, err) = nle(&["frame", n.as_str(), "00:00:00:07", o.as_str()]);
    assert_eq!((code, err.as_str(), stdout.as_str()), (1, "nle: frame: a timecode needs an integer-fps timeline\n", ""));
    assert!(!out.exists(), "ntsc: nothing written");
    println!("striaexportframetcclitest: four timecode refusals and the no-integer-fps refusal, exit 1, nothing written");
}

// ---- STRIAEXPORTFRAMEUSAGE (LEDGER SR10160): the usage names `nle frame` (named tail block) ----
/// `nle frame`'s usage line, byte-exact (main.rs `usage_to`'s last writeln).
const FRAME_LINE: &str = "       nle frame <edl|media> <tick|HH:MM:SS:FF> [<out.png>] [--fps N] [--src REEL=<media> ...]";

/// The usage (stderr of `nle`, stdout of `nle help`) ends with [`FRAME_LINE`], nine lines in all (hand-worked: schedule,
/// render, export, --make-src, size, stats, completions, marks, frame); `frame_verb`'s doc carries the same words.
#[test]
fn striaexportframeusage_usage_names_frame() {
    let usage = usage_text();
    assert_eq!(usage.lines().count(), 9, "{usage}");
    assert_eq!(usage.lines().last(), Some(FRAME_LINE), "{usage}");
    let (code, out, err) = nle(&["help"]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert_eq!(out.lines().last(), Some(FRAME_LINE), "{out}");
    let src = include_str!("../src/main.rs");
    assert!(src.lines().any(|l| l.starts_with("///") && l.contains(FRAME_LINE.trim_start())), "frame_verb's doc spells the usage line");
    println!("striaexportframeusage: nine usage lines, the last {FRAME_LINE:?}");
}

// ---- STRIAFRAMERANGECLITEST (LEDGER SR10185): `nle export --video png` over the document's marks (named tail block) ----
/// A document marked 10..30 exported `--video png` writes 000000.png to 000019.png (20 frames) and `audio.wav`: 21 files
/// (hand-worked: FilePerFrame stores one file per frame, the wav adds one, no video.json). stderr names the ticks, each
/// frame, `nle: export png frames=20 sizes=1` and the one chapter inside (End, tick 25). The stdout fnv is FNV over the
/// rendered RGBA before the encoder, so the raw export of the same marks prints the same one. An explicit `--range 10..30`
/// on the unmarked document writes the same first and last files; `--all` writes all 35 frames (36 files). Written, not run.
#[test]
fn striaframerangeclitest_png_writes_the_marked_frames() {
    let (dir, edl, srcs) = fixture("striaframerangeclitest");
    let marked = marked_edl(&dir, "marked.edl", "10 30");
    let fnv = |o: &str| o.split("\"fnv\":\"").nth(1).and_then(|r| r.split('"').next()).map(str::to_string);
    let out = dir.join("png");
    let (code, stdout, err) = export(&marked, &srcs, &out, &["--video", "png", "--fps", "25"]);
    assert_eq!(code, 0, "{err}");
    assert!(stdout.starts_with("{\"codec\":\"png\",\"frames\":20,\"files\":21,"), "{stdout}");
    assert!(err.lines().any(|l| l == "nle: export ticks 10..30"), "{err}");
    for n in 0..20 {
        let want = format!("nle: frame {n} {W}x{H} {}", out.join(format!("{n:06}.png")).display());
        assert!(err.lines().any(|l| l == want), "{want}: {err}");
        assert!(std::fs::read(out.join(format!("{n:06}.png"))).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"), "frame {n} is a PNG");
    }
    assert!(err.lines().any(|l| l == "nle: export png frames=20 sizes=1"), "{err}");
    assert!(err.lines().any(|l| l == "nle: chapters.txt 1 chapter"), "{err}");
    assert!(!out.join("000020.png").exists(), "no frame past the out mark");

    let raw = dir.join("raw");
    let (code, raw_stdout, err) = export(&marked, &srcs, &raw, &["--video", "raw", "--fps", "25"]);
    assert_eq!(code, 0, "{err}");
    assert!(fnv(&stdout).is_some(), "{stdout}");
    assert_eq!(fnv(&stdout), fnv(&raw_stdout), "the png export renders the raw export's RGBA");

    let ranged = dir.join("ranged");
    let (code, _, err) = export(&edl, &srcs, &ranged, &["--video", "png", "--fps", "25", "--range", "10..30"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.lines().any(|l| l == "nle: export ticks 10..30"), "{err}");
    for f in ["000000.png", "000019.png"] {
        assert_eq!(std::fs::read(ranged.join(f)).unwrap(), std::fs::read(out.join(f)).unwrap(), "{f}: the marks are the explicit range");
    }

    let all = dir.join("all");
    let (code, stdout, err) = export(&marked, &srcs, &all, &["--video", "png", "--fps", "25", "--all"]);
    assert_eq!(code, 0, "{err}");
    assert!(stdout.starts_with(&format!("{{\"codec\":\"png\",\"frames\":{TICKS},\"files\":36,")), "{stdout}");
    assert!(all.join("000034.png").is_file(), "the last tick's frame");
    assert!(!err.contains("nle: export ticks"), "{err}");
    println!("striaframerangeclitest: marked png 20 frames 21 files, fnv = raw's, --range 10..30 the same files, --all {TICKS} frames");
}

/// Marks past the end (40..50 on 35 ticks) under `--video png` are refused by the face's words in `export_span`, exit 1,
/// nothing on stdout, before the output dir is made. Written, not run.
#[test]
fn striaframerangeclitest_png_empty_marks_refused() {
    let (dir, _, srcs) = fixture("striaframerangeclitest-empty");
    let past = marked_edl(&dir, "past.edl", "40 50");
    let out = dir.join("out");
    let (code, stdout, err) = export(&past, &srcs, &out, &["--video", "png", "--fps", "25"]);
    assert_eq!((code, err.as_str(), stdout.as_str()), (1, "nle: export: the marks 40..50 are past the timeline's end 35\n", ""));
    assert!(!out.exists(), "refused before the output dir is made");
    println!("striaframerangeclitest: png marks 40..50 refused exit 1, no dir");
}

// ---- STRIAFRAMECLIVERB (LEDGER SR10188): `frame` in main.rs's CLI word list; `nle frame --help` is the help road (named tail block) ----
/// `frame` is in main.rs's CLI `VERBS`: `nle frmae cut.edl 7` names it before any file is read (hand-worked: `frmae` ->
/// `frame` is one neighbour swap, every other word is three or more away; the hint and nine usage lines, exit 2), and
/// each completion script carries the word. Written, not run.
#[test]
fn striaframecliverb_frame_is_a_cli_word() {
    assert!(const_words("VERBS").contains(&"frame"), "frame in VERBS: {:?}", const_words("VERBS"));
    let (code, out, err) = nle(&["frmae", "cut.edl", "7"]);
    assert_eq!((code, out.as_str()), (2, ""), "{err}");
    let lines: Vec<&str> = err.lines().collect();
    assert_eq!(lines.len(), 10, "the hint and nine usage lines: {err}");
    assert_eq!(lines[0], "nle: frmae: unknown verb; did you mean frame?");
    assert_eq!(lines[1], USAGE_FIRST);
    for shell in ["bash", "zsh"] {
        let (code, text, err) = nle(&["completions", shell]);
        assert_eq!((code, err.as_str()), (0, ""), "completions {shell}");
        assert!(has_word(&text, "frame"), "{shell}: frame in {text}");
    }
    let (code, fish, err) = nle(&["completions", "fish"]);
    assert_eq!((code, err.as_str()), (0, ""), "completions fish");
    assert!(fish.lines().any(|l| l == "complete -c nle -n __fish_use_subcommand -a frame"), "{fish}");
    println!("striaframecliverb: frmae names frame; the three scripts carry it");
}

/// `nle frame --help` is SR801's help road: the usage on stdout, exit 0, nothing on stderr; its last line is
/// [`FRAME_LINE`]. Written, not run.
#[test]
fn striaframecliverb_frame_help_is_the_usage() {
    let (code, out, err) = nle(&["frame", "--help"]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert_eq!(out, usage_text(), "stdout carries the usage `nle` prints on stderr");
    assert_eq!(out.lines().last(), Some(FRAME_LINE), "{out}");
    println!("striaframecliverb: nle frame --help -> the usage on stdout, exit 0");
}
