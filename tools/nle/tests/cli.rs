// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria (CODEX §2 A/V; BP-handlers-14) — the command-line harness of the host tool `tools/nle` (NLECLITESTS,
//! LEDGER SR799): runs the BUILT binary (`CARGO_BIN_EXE_nle`) and pins the surface people type against: the usage, the
//! refusals (every one by name, NLECLIREFUSALSBYNAME SR801), the help roads (stdout, exit 0), a green raw
//! export of SR718's table timeline, the two-pass stderr lines, and every flag arm's word in the usage. Every pinned string
//! is one the tool prints today. Fixtures live under `CARGO_TARGET_TMPDIR` through ONE helper ([`scratch`]), never /tmp.

#[path = "../../../unaos/libs/test_fetch.rs"]
mod test_fetch;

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
        (&["--pass", "1", "--stats", st, "--bitrate", "40", "--video", "png"], "nle: --pass needs --video h264"), // STRIAEXPORTWORDS (SR1419, F1): the picture defaults to h264 now, so the refusal names png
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

/// STRIAEXPORT-FIT (SR1460): `--skip-space-check` is a word of the table; with room to spare the pre-run line only names it
/// (the check is silent when it fits, C4).
#[test]
fn striaexportfit_cli_skip_word_is_taken() {
    let (dir, edl, srcs) = fixture("skipspace");
    let (code, _, err) = export(&edl, &srcs, &dir.join("out"), &["--video", "raw", "--skip-space-check"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(err, "nle: export raw + wav skip-space-check\n");
}

#[test]
fn cli_export_raw_writes_the_frames() {
    let (dir, edl, srcs) = fixture("raw");
    let out = dir.join("out");
    let (code, stdout, err) = export(&edl, &srcs, &out, &["--video", "raw", "--fps", "25"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(err, "nle: export raw + wav\n", "the raw arm prints nothing on stderr but the pre-run line (STRIAEXPORTWORDS SR1419)");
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
    let table = stria::nle_export::words::cli_flags(); // STRIAEXPORTWORDS (SR1419): an export word is a table row, not an arm
    for a in ARMS {
        assert!(scanned.contains(&a) || table.contains(&a), "{a}: an arm of main's option loop or a word of THE export table");
    }
    for a in scanned.iter().chain(table.iter()) {
        assert!(has_word(&usage, a), "{a}: an arm with no word in the usage");
    }
    let (mut f, mut sc) = (table_flags(), scanned.clone()); sc.retain(|w| !const_words("COMPLETIONS_FLAGS").contains(w)); /* SR1011 */ sc.extend(stria::nle_export::words::cli_flags()); f.sort(); sc.sort(); sc.dedup(); /* `what`'s "--crf" / "--pass" arms are not the loop's */ assert_eq!(f, sc, "NLECLIDIDYOUMEAN (SR816): main.rs flags() is the option loop's arms plus THE export table's words (STRIAEXPORTWORDS SR1419)");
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
    let roads: [&[&str]; 2] = [&["help"], &["--help"]]; // NLECLIHELPVERB (SR1041): `export --help` is the export section now (cli_help_verb_sections)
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
/// STRIAEXPORTWORDS (SR1419): main.rs `flags()`: its own arms `--fps` `--out`, THE export table's `--` words in table order,
/// then `--src` `--all` `--range`.
fn table_flags() -> Vec<&'static str> {
    let mut v = vec!["--fps", "--out"];
    v.extend(stria::nle_export::words::cli_flags());
    v.extend(["--src", "--all", "--range"]);
    v
}

/// The words of main.rs `const <name>: [...]` (FLAGS / VERBS), read from the source as SR816's FLAGS pin reads them.
fn const_words(name: &str) -> Vec<&'static str> {
    if name == "FLAGS" {
        return table_flags(); // STRIAEXPORTWORDS (SR1419): main.rs `flags()` is the tool's arms around THE export table's words
    }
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
    // bash: the `_nle` fn naming every word, then ONE `complete -F` line (NLECLICOMPLETIONSVALUES SR847).
    let bash = script("bash");
    assert!(bash.starts_with("_nle() {\n"), "{bash}"); /* SR847 */
    assert!(bash.ends_with("\ncomplete -o default -F _nle nle\n"), "{bash}"); /* SR847 */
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
    assert_eq!(fish.lines().count(), words.len() + 5, "{fish}"); /* SR847 */ /* SR1019 */ /* SR1025 */ /* SR1033 */ // + the size policy line + the --install / --uninstall dir lines + the shells line + --force
    for w in &words {
        let line = match w.strip_prefix("--") {
            Some(l) => format!("complete -c nle{} -l {l}", fish_n(w)), /* SR1033 */
            None => format!("complete -c nle -n __fish_use_subcommand -a {w}"),
        };
        assert!(fish.lines().any(|x| x == line || x.starts_with(&format!("{line} -xa ")) || x == format!("{line} -x") || x == format!("{line} -r -F")), "fish: {line:?} in {fish}"); /* SR847 */ /* SR1005 */ /* SR1019 */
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
    assert_eq!(lines[7], "       nle completions bash|zsh|fish [--install [<dir>] | --uninstall [<dir>]] [--force]"); // STRIATIMELINEINFO (SR9228): `nle stats` sits before it; SR1011 / SR1025: the install words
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

/// `nle frame --help` is SR801's help road: exit 0 on stdout, nothing on stderr. Keeper fold SR10233: with trunk's per-verb
/// help (NLECLIHELPVERB SR1041) every verb's `--help` prints its own section, so frame's opens with [`FRAME_LINE`] as
/// `usage: <line>` (the full usage's last line is still FRAME_LINE).
#[test]
fn striaframecliverb_frame_help_is_the_usage() {
    let (code, out, err) = nle(&["frame", "--help"]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert_eq!(out.lines().next(), Some(format!("usage: {}", FRAME_LINE.trim_start()).as_str()), "frame's own section: {out}");
    assert_eq!(usage_text().lines().last(), Some(FRAME_LINE), "the full usage ends with the frame line");
    println!("striaframecliverb: nle frame --help -> the usage on stdout, exit 0");
}

// ---- NLECLICOMPLETIONSVALUES (LEDGER SR847): the words a flag's value takes in every completion script (named tail block) ----
/// NLECLICOMPLETIONSVALUES (SR847): the value table built from the OWNERS' tables (stria's `VIDEO_NAMES` / `AUDIO_NAMES` +
/// `aac:` / `PASS2_KEYS` as `k=`), never from literals: a new word in a table must reach every script.
fn completion_values() -> Vec<(&'static str, String)> {
    let audio: Vec<String> = AUDIO_NAMES.iter().map(|w| w.to_string()).chain(["aac:".to_string()]).collect();
    vec![
        ("--video", VIDEO_NAMES.join(" ")),
        ("--audio", audio.join(" ")),
        ("--pass2", stria::nle_export::PASS2_KEYS.iter().map(|k| format!("{k}=")).collect::<Vec<_>>().join(" ")),
        ("--pass", const_words("PASS_WORDS").join(" ")), /* SR1019 */ // main.rs PASS_WORDS, two_pass_of's own table
    ]
}

#[test]
fn cli_completions_values() {
    let flags = const_words("FLAGS");
    let table = completion_values();
    let size = timeline_core::SizePolicy::ALL.map(timeline_core::SizePolicy::name).join(" ");
    let script = |shell: &str| {
        let (code, out, err) = nle(&["completions", shell]);
        assert_eq!((code, err.as_str()), (0, ""), "completions {shell}");
        out
    };
    let (bash, zsh, fish) = (script("bash"), script("zsh"), script("fish"));
    for (f, words) in &table {
        assert!(flags.contains(f), "{f}: a valued flag is in main.rs FLAGS {flags:?}");
        let l = f.trim_start_matches('-');
        assert!(bash.contains(&format!("        {f}) w=\"{words}\" ;;\n")), "bash: {f} -> {words} in {bash}");
        assert!(zsh.contains(&format!(" '*{f}:{l}:({words})'")), "zsh: {f} -> {words} in {zsh}");
        let fl = format!("complete -c nle{} -l {l} -xa \"{words}\"", fish_n(f)); /* SR1033 */
        assert!(fish.lines().any(|x| x == fl), "fish: {fl:?} in {fish}");
    }
    // Exactly the table's flags carry values (no word list the owners' tables do not hold).
    assert_eq!(bash.matches(") w=\"").count() - bash.matches(") w=\"\" ;;").count(), table.len(), "{bash}"); /* SR1005 */
    assert_eq!(zsh.matches(":(").count(), table.len() + 1, "{zsh}"); // + SR821's `1:verb:(..)`
    assert_eq!(fish.lines().filter(|x| x.contains(" -xa ")).count(), table.len() + 2, "{fish}"); /* SR1033 */ // + the size line + the shells line
    // The size policies, timeline_core's `SizePolicy::ALL`, at `nle size <edl> <reel> _` in each shell.
    assert!(bash.contains(&format!("[[ ${{COMP_WORDS[1]}} == size && $COMP_CWORD == 4 ]] && w=\"{size}\"\n")), "{bash}");
    assert!(zsh.contains(&format!(" '4:policy:{{if [[ $words[2] == size ]]; then compadd -- {size}; else if [[ $words[CURRENT-1] == (--install|--uninstall) ]]; then _files -/; else _files; fi; fi}}'")), "{zsh}"); /* SR1019 */ /* SR1025 */
    assert!(fish.contains(&format!("__fish_seen_subcommand_from size; and test (count (commandline -opc)) -eq 4\" -xa \"{size}\"\n")), "{fish}");
    // Each script parses in its own shell (`-n`: read, not run); zsh / fish skipped by name when the binary is absent.
    let dir = scratch("completions");
    for (shell, text) in [("bash", &bash), ("zsh", &zsh), ("fish", &fish)] {
        let p = dir.join(format!("nle.{shell}"));
        std::fs::write(&p, text).unwrap();
        match Command::new(shell).arg("-n").arg(&p).output() {
            Ok(o) => assert!(o.status.success(), "{shell} -n: {}\n{text}", String::from_utf8_lossy(&o.stderr)),
            Err(e) if shell != "bash" => test_fetch::skipped(&format!("{shell} is not here to read its completions ({e})")),
            Err(e) => panic!("bash -n: {e}"),
        }
    }
}

// ---- NLECLICOMPLETIONSFREE (LEDGER SR1005): FLAG_ARG pinned to the arms' reads, and what each shell offers after a flag (named tail block) ----
/// NLECLICOMPLETIONSFREE (SR1005): main.rs `const FLAG_ARG: [Arg; N] = [..]`'s kinds, read from the source (`Arg::` stripped).
fn flag_arg_src() -> Vec<&'static str> {
    // STRIAEXPORTWORDS (SR1419): FLAG_ARG is gone; main.rs `arg_of` reads each word's kind from its arm or its table row,
    // which `arm_kinds` reads the same way, so the kind is derived here as `arg_of` derives it.
    let valued: Vec<&str> = completion_values().iter().map(|(f, _)| *f).collect();
    arm_kinds()
        .into_iter()
        .map(|(f, k)| match k {
            "Required" if valued.contains(&f) => "Words",
            "Required" if const_words("PATH_FLAGS").contains(&f) => "Path",
            "Required" => "Free",
            k => k,
        })
        .collect()
}

/// NLECLICOMPLETIONSFREE (SR1005): each [`const_words`]`("FLAGS")` word with what its arm reads — the arm's body is the span
/// from its `"--x" =>` to the next FLAGS word's (the last to `_ => die(unknown_flag`); SR816's pin holds FLAGS == the arms,
/// so this rides SR799's scan rather than walking the source again. `Opt` a peek (`it.clone().next()`), `Required` a
/// `value(&mut it, "--x")` / `num(&mut it, "--x")`, else `Bare`.
fn arm_kinds() -> Vec<(&'static str, &'static str)> {
    use stria::nle_export::words::{Arg, Road, row};
    let src: &'static str = include_str!("../src/main.rs");
    let end = src.find("_ => die(unknown_flag").expect("the loop's unknown-flag arm");
    let mut kinds = Vec::new();
    for f in const_words("FLAGS") {
        let kind = match row(f, Road::Cli).map(|r| r.arg) {
            // STRIAEXPORTWORDS (SR1419): an export word reads what its table row takes (main.rs `table_word`)
            Some(Arg::None) => "Bare",
            Some(Arg::Opt(_)) => "Opt",
            Some(_) => "Required",
            None => {
                let at = src.find(&format!("\"{f}\" =>")).unwrap_or_else(|| panic!("{f}: an arm of the option loop"));
                assert!(at < end, "{f}: an arm of main's option loop");
                let from = at + f.len() + 4;
                let stop = src[from..].find("\" =>").map_or(end, |e| (from + e).min(end));
                let body = &src[at..stop];
                if body.contains("it.clone().next()") {
                    "Opt"
                } else if body.contains(&format!("value(&mut it, \"{f}\")")) || body.contains(&format!("num(&mut it, \"{f}\")")) {
                    "Required"
                } else {
                    "Bare"
                }
            }
        };
        kinds.push((f, kind));
    }
    kinds
}

#[test]
fn cli_completions_free() {
    let kinds = arm_kinds();
    let arg = flag_arg_src();
    assert_eq!(arg.len(), kinds.len(), "FLAG_ARG {arg:?} parallel to FLAGS");
    let valued: Vec<&str> = completion_values().iter().map(|(f, _)| *f).collect();
    // FLAG_ARG is exactly what each arm reads: a required value is Words iff SR847's owners' table holds it, else Free.
    for ((f, kind), a) in kinds.iter().zip(&arg) {
        let want = match *kind {
            "Required" if valued.contains(f) => "Words",
            "Required" if const_words("PATH_FLAGS").contains(f) => "Path", /* SR1019 */
            "Required" => "Free",
            k => k,
        };
        assert_eq!(*a, want, "{f}: FLAG_ARG vs its arm ({kind})");
    }
    let of = |k: &str| kinds.iter().zip(&arg).filter(|(_, a)| **a == k).map(|((f, _), _)| *f).collect::<Vec<&str>>();
    let (free, opt, bare) = (of("Free"), of("Opt"), of("Bare"));
    assert_eq!(
        free,
        ["--fps", "--preset", "--bitrate", "--crf", "--qp", "--gop", "--min-keyint", "--bframes", "--qcomp", "--cplxblur", "--qblur", "--qpstep", "--scale", "--range"], /* SR1019 */ /* fold3-trunk: FOLD3's three value flags */ /* STRIAEXPORTWORDS (SR1419): THE table's order, + --bframes */
        "the free-value flags"
    );
    assert_eq!(opt, ["--scenecut", "--aq"], "the optional-K flags");
    let script = |shell: &str| {
        let (code, out, err) = nle(&["completions", shell]);
        assert_eq!((code, err.as_str()), (0, ""), "completions {shell}");
        out
    };
    let (bash, zsh, fish) = (script("bash"), script("zsh"), script("fish"));
    // bash: ONE empty arm naming every Free flag; no arm for an Opt or Bare flag (they fall through to the verb / flag words).
    assert_eq!(bash.matches(") w=\"\" ;;").count(), 1, "{bash}");
    assert!(bash.contains(&format!("        {}) compopt +o default; w=\"\" ;;\n", free.join("|"))), "bash: the Free arm in {bash}"); /* SR1019 */
    for f in opt.iter().chain(&bare) {
        assert!(!bash.contains(&format!("{f})")) && !bash.contains(&format!("{f}|")), "bash: no arm for {f} in {bash}");
    }
    // zsh: Free `:<name>: ` (message, no matches), Opt `::<name>: ` (optional), Bare a plain spec.
    for f in &free {
        let l = f.trim_start_matches('-');
        assert!(zsh.contains(&format!(" '*{f}:{l}: '")), "zsh: {f} free in {zsh}");
    }
    for f in &opt {
        let l = f.trim_start_matches('-');
        assert!(zsh.contains(&format!(" '*{f}::{l}: '")), "zsh: {f} optional in {zsh}");
    }
    for f in &bare {
        assert!(zsh.contains(&format!(" '*{f}' ")), "zsh: {f} bare in {zsh}");
    }
    // fish: Free `-x` (a value required, no files, no words); Opt and Bare a plain `-l` line.
    for f in &free {
        let line = format!("complete -c nle{} -l {} -x", fish_n(f), f.trim_start_matches('-')); /* SR1033 */
        assert!(fish.lines().any(|x| x == line), "fish: {line:?} in {fish}");
    }
    for f in opt.iter().chain(&bare) {
        let line = format!("complete -c nle{} -l {}", fish_n(f), f.trim_start_matches('-')); /* SR1033 */
        assert!(fish.lines().any(|x| x == line), "fish: {line:?} in {fish}");
    }
}

// ---- NLECLICOMPLETIONSINSTALL (LEDGER SR1011): `nle completions <shell> --install [<dir>] [--force]` (named tail block) ----
/// NLECLICOMPLETIONSINSTALL (SR1011): run the built `nle` with HOME / XDG_DATA_HOME / XDG_CONFIG_HOME REMOVED from its env and
/// only the scratch values given set (the real HOME is never read or written), from `CARGO_TARGET_TMPDIR` (a relative
/// path resolves there, never in the tree): (exit code, stdout, stderr).
fn nle_env(args: &[&str], home: Option<&Path>, xdg: &[(&str, &Path)]) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_nle"));
    c.args(args).current_dir(env!("CARGO_TARGET_TMPDIR")).env_remove("HOME").env_remove("XDG_DATA_HOME").env_remove("XDG_CONFIG_HOME");
    if let Some(h) = home {
        c.env("HOME", h);
    }
    for (k, v) in xdg {
        c.env(k, v);
    }
    let out = c.output().expect("the built nle runs");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// NLECLICOMPLETIONSINSTALL (SR1011): `nle completions <shell>`'s stdout, the bytes `--install` must write.
fn completion_script(shell: &str) -> String {
    let (code, out, err) = nle(&["completions", shell]);
    assert_eq!((code, err.as_str()), (0, ""), "completions {shell}");
    out
}

/// NLECLICOMPLETIONSINSTALL (SR1011): the zsh fpath line for the file at `path` (empty for another shell).
fn fpath_line(shell: &str, path: &Path) -> String {
    if shell != "zsh" {
        return String::new();
    }
    let d = path.parent().unwrap().display().to_string();
    format!("zsh: add {d} to fpath before compinit, e.g. fpath=({d} $fpath) in ~/.zshrc\n")
}

#[test]
fn cli_completions_install_paths() {
    let dir = scratch("install-paths");
    let home = dir.join("home");
    let want = [("bash", ".local/share/bash-completion/completions/nle"), ("zsh", ".local/share/zsh/site-functions/_nle"), ("fish", ".config/fish/completions/nle.fish")];
    for (shell, rel) in want {
        let path = home.join(rel);
        let script = completion_script(shell);
        let args = ["completions", shell, "--install"];
        let (code, out, err) = nle_env(&args, Some(&home), &[]);
        assert_eq!((code, err.as_str()), (0, ""), "{shell}");
        assert_eq!(out, format!("installed {}\n{}", path.display(), fpath_line(shell, &path)), "{shell}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), script, "{shell}: the file is `nle completions {shell}`'s stdout");
        let mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
        // Idempotent: the same bytes are found, not rewritten.
        let (code, out, err) = nle_env(&args, Some(&home), &[]);
        assert_eq!((code, err.as_str()), (0, ""), "{shell} again");
        assert_eq!(out, format!("installed {} (unchanged)\n{}", path.display(), fpath_line(shell, &path)), "{shell} again");
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), mtime, "{shell}: unchanged keeps the mtime");
    }
    // XDG_DATA_HOME / XDG_CONFIG_HOME (absolute) win over HOME.
    let (data, config) = (dir.join("data"), dir.join("config"));
    for (shell, base, rel) in [("bash", &data, "bash-completion/completions/nle"), ("zsh", &data, "zsh/site-functions/_nle"), ("fish", &config, "fish/completions/nle.fish")] {
        let path = base.join(rel);
        let (code, out, err) = nle_env(&["completions", shell, "--install"], Some(&home), &[("XDG_DATA_HOME", data.as_path()), ("XDG_CONFIG_HOME", config.as_path())]);
        assert_eq!((code, err.as_str()), (0, ""), "{shell} xdg");
        assert_eq!(out, format!("installed {}\n{}", path.display(), fpath_line(shell, &path)), "{shell} xdg");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), completion_script(shell), "{shell} xdg");
    }
    // A relative XDG value is ignored (the XDG spec): HOME's path, already installed.
    let (code, out, err) = nle_env(&["completions", "bash", "--install"], Some(&home), &[("XDG_DATA_HOME", Path::new("rel-data"))]);
    assert_eq!((code, err.as_str()), (0, ""), "relative xdg");
    assert_eq!(out, format!("installed {} (unchanged)\n", home.join(want[0].1).display()), "relative xdg");
}

#[test]
fn cli_completions_install_force() {
    let dir = scratch("install-force");
    let home = dir.join("home");
    let path = home.join(".config/fish/completions/nle.fish");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "# mine\n").unwrap();
    // A differing file (a hand-edited script) is refused without --force, untouched.
    let (code, out, err) = nle_env(&["completions", "fish", "--install"], Some(&home), &[]);
    assert_eq!((code, out.as_str(), err), (1, "", format!("nle: exists {} (differs; --force to overwrite)\n", path.display())));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# mine\n", "refused: the file is untouched");
    // --force replaces it (`--install --force`: the flag is not taken as a dir).
    let (code, out, err) = nle_env(&["completions", "fish", "--install", "--force"], Some(&home), &[]);
    assert_eq!((code, err.as_str(), out), (0, "", format!("installed {}\n", path.display())));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), completion_script("fish"), "--force: replaced by the script");
}

#[test]
fn cli_completions_install_dir() {
    let dir = scratch("install-dir");
    let target = dir.join("a").join("b");
    let t = s(&target);
    // An explicit dir: created, HOME not needed.
    for (shell, file) in [("bash", "nle"), ("fish", "nle.fish")] {
        let (code, out, err) = nle_env(&["completions", shell, "--install", &t], None, &[]);
        assert_eq!((code, err.as_str(), out), (0, "", format!("installed {}\n", target.join(file).display())), "{shell}");
        assert_eq!(std::fs::read_to_string(target.join(file)).unwrap(), completion_script(shell), "{shell}");
    }
}

#[test]
fn cli_completions_install_refusals() {
    let dir = scratch("install-refuse");
    let home = dir.join("home");
    let refused: [(&[&str], &str); 4] = [
        (&["completions", "nosuch", "--install"], "nle: completions nosuch: one of bash|zsh|fish\n"),
        (&["completions", "bash", "--instal"], "nle: completions bash --instal: unknown flag; did you mean --install?\n"),
        (&["completions", "bash", "--bogus"], "nle: completions bash --bogus: unknown flag (--install [<dir>], --uninstall [<dir>] or --force)\n"), /* SR1025 */
        (&["completions", "bash", "--force"], "nle: completions bash: --force needs --install\n"),
    ];
    for (args, want) in refused {
        let (code, out, err) = nle_env(args, Some(&home), &[]);
        assert_eq!((code, out.as_str(), err.as_str()), (1, "", want), "{args:?}");
    }
    let (code, out, err) = nle_env(&["completions", "zsh", "--install"], None, &[]);
    assert_eq!((code, out.as_str(), err.as_str()), (1, "", "nle: completions zsh --install: HOME is not set (give --install <dir>)\n"));
    assert!(!home.exists(), "refused: nothing written under HOME");
}

#[test]
fn cli_completions_flags_pin() {
    // COMPLETIONS_FLAGS is the completions verb's own arms: each an arm of main.rs, none in FLAGS (the export loop's words;
    // SR816's pin subtracts these by name), each a word of the usage's completions line.
    let src = include_str!("../src/main.rs");
    let (own, flags) = (const_words("COMPLETIONS_FLAGS"), const_words("FLAGS"));
    assert_eq!(own, ["--install", "--force", "--uninstall"], "main.rs COMPLETIONS_FLAGS"); /* SR1025 */
    let usage = usage_text();
    let line = usage.lines().find(|l| l.contains("nle completions ")).expect("the completions usage line");
    for w in &own {
        assert!(src.contains(&format!("\"{w}\" =>")), "{w}: an arm in main.rs");
        assert!(!flags.contains(w), "{w}: not in FLAGS {flags:?}");
        assert!(has_word(line, w), "{w}: in the usage line {line:?}");
    }
}

// ---- NLECLICOMPLETIONSPASSWORDSFILES (LEDGER SR1019): --pass's words from PASS_WORDS; Path / Dir completion in every shell (named tail block) ----
/// NLECLICOMPLETIONSPASSWORDSFILES (SR1019): `nle completions <shell>`'s stdout.
fn script_of(shell: &str) -> String {
    let (code, out, err) = nle(&["completions", shell]);
    assert_eq!((code, err.as_str()), (0, ""), "completions {shell}");
    out
}

#[test]
fn cli_completions_pass_words() {
    let words = const_words("PASS_WORDS");
    assert_eq!(words, ["1", "2"], "main.rs PASS_WORDS");
    let w = words.join(" ");
    let (bash, zsh, fish) = (script_of("bash"), script_of("zsh"), script_of("fish"));
    assert!(bash.contains(&format!("        --pass) w=\"{w}\" ;;\n")), "bash: --pass words in {bash}");
    assert!(zsh.contains(&format!(" '*--pass:pass:({w})'")), "zsh: --pass words in {zsh}");
    let fl = format!("complete -c nle{} -l pass -xa \"{w}\"", fish_n("--pass")); /* SR1033 */
    assert!(fish.lines().any(|x| x == fl), "fish: {fl:?} in {fish}");
    // The refusals name the same words (two_pass_of's and what("--pass")'s texts are built from PASS_WORDS).
    let (dir, edl, srcs) = fixture("pass-words");
    let st = s(&dir.join("pass.stats"));
    let or = words.join(" or ");
    let refused: [(Vec<&str>, String); 2] = [
        (vec!["--pass", "x"], format!("nle: --pass x: not {or}")),
        (vec!["--pass", "3", "--stats", st.as_str(), "--bitrate", "40", "--video", "h264"], format!("nle: --pass takes {or}")),
    ];
    for (i, (extra, want)) in refused.iter().enumerate() {
        let (code, out, err) = export(&edl, &srcs, &dir.join(format!("refused{i}")), extra);
        assert_eq!((code, err, out.as_str()), (1, format!("{want}\n"), ""), "{extra:?}");
    }
    // Each word is a pass two_pass_of takes: past the word check, refused only for the missing --bitrate.
    for p in &words {
        let (code, out, err) = export(&edl, &srcs, &dir.join(format!("accepted{p}")), &["--pass", *p, "--stats", st.as_str()]);
        assert_eq!((code, err.as_str(), out.as_str()), (1, "nle: --pass needs --bitrate\n", ""), "--pass {p}");
    }
}

#[test]
fn cli_completions_files() {
    // PATH_FLAGS is exactly FLAG_ARG's Path words, each a required value by SR1005's arm scan.
    let paths = const_words("PATH_FLAGS");
    assert_eq!(paths, ["--out", "--stats", "--src"], "main.rs PATH_FLAGS");
    let tagged: Vec<&str> = arm_kinds().iter().zip(flag_arg_src()).filter(|(_, a)| *a == "Path").map(|((f, k), _)| {
        assert_eq!(*k, "Required", "{f}: a Path flag reads a required value");
        *f
    }).collect();
    assert_eq!(tagged, paths, "FLAG_ARG's Path words == PATH_FLAGS");
    let (bash, zsh, fish) = (script_of("bash"), script_of("zsh"), script_of("fish"));
    // bash: the numeric Free arm turns readline's filenames off; the Path arm keeps them (-o default); --install directories.
    let free = bash.lines().find(|l| l.ends_with(") compopt +o default; w=\"\" ;;")).expect("bash: the Free arm");
    assert!(free.contains("--fps|") && !paths.iter().any(|p| free.contains(&format!("{p}|")) || free.contains(&format!("{p})"))), "bash: Free arm {free:?}");
    let path_arm = format!("        {}) w=\"\" ;;\n", paths.join("|"));
    assert!(bash.contains(&path_arm), "bash: {path_arm:?} in {bash}");
    assert!(bash.contains("        --install|--uninstall) compopt -o dirnames +o default; w=\"\" ;;\n"), "bash: the --install arm in {bash}"); /* SR1025 */
    assert!(bash.contains("    [[ $COMP_CWORD == 2 && ${COMP_WORDS[1]} != completions && $cur != -* ]] && w=\"\"\n"), "bash: position 2 in {bash}");
    assert!(bash.contains("    [[ $prev == = || $cur == = ]] && w=\"\"\n"), "bash: after REEL= in {bash}");
    assert!(bash.ends_with("\ncomplete -o default -F _nle nle\n"), "{bash}");
    // zsh: the path after the last `=` (else the word) on each Path flag; directories after --install; files at position 2+.
    for p in &paths {
        let l = p.trim_start_matches('-');
        let spec = format!(" '*{p}:{l}:{{compset -P \"*=\"; _files}}'");
        assert!(zsh.contains(&spec), "zsh: {spec:?} in {zsh}");
    }
    let file = "if [[ $words[CURRENT-1] == (--install|--uninstall) ]]; then _files -/; else _files; fi"; /* SR1025 */
    assert!(zsh.contains(&format!(" '*:file:{{{file}}}'\n")), "zsh: the rest spec in {zsh}");
    assert!(zsh.contains(&format!("else {file}; fi}}'")), "zsh: the size spec's else in {zsh}");
    // fish: a Path flag's value is files; --install's directories under the completions verb only.
    for p in &paths {
        let line = format!("complete -c nle{} -l {} -r -F", fish_n(p), p.trim_start_matches('-')); /* SR1033 */
        assert!(fish.lines().any(|x| x == line), "fish: {line:?} in {fish}");
    }
    let install = "complete -c nle -n \"__fish_seen_subcommand_from completions\" -l install -x -a \"(__fish_complete_directories)\"";
    assert_eq!(fish.lines().filter(|x| *x == install).count(), 1, "fish: {install:?} in {fish}");
    // bash parses the script (`-n`: read, not run).
    let dir = scratch("completions-files");
    let p = dir.join("nle.bash");
    std::fs::write(&p, &bash).unwrap();
    let o = Command::new("bash").arg("-n").arg(&p).output().expect("bash runs");
    assert!(o.status.success(), "bash -n: {}\n{bash}", String::from_utf8_lossy(&o.stderr));
}

// ---- NLECLICOMPLETIONSUNINSTALL (LEDGER SR1025): `nle completions <shell> --uninstall [<dir>] [--force]` (named tail block) ----
#[test]
fn cli_completions_uninstall() {
    let dir = scratch("uninstall");
    let home = dir.join("home");
    let want = [("bash", ".local/share/bash-completion/completions/nle"), ("zsh", ".local/share/zsh/site-functions/_nle"), ("fish", ".config/fish/completions/nle.fish")];
    for (shell, rel) in want {
        let path = home.join(rel);
        let (code, _, err) = nle_env(&["completions", shell, "--install"], Some(&home), &[]);
        assert_eq!((code, err.as_str()), (0, ""), "{shell} install");
        assert!(path.exists(), "{shell}: installed at {}", path.display());
        // The SAME path --install wrote: removed, then absent (idempotent, exit 0 both).
        let (code, out, err) = nle_env(&["completions", shell, "--uninstall"], Some(&home), &[]);
        assert_eq!((code, err.as_str(), out), (0, "", format!("removed {}\n", path.display())), "{shell} uninstall");
        assert!(!path.exists(), "{shell}: the file is gone");
        let (code, out, err) = nle_env(&["completions", shell, "--uninstall"], Some(&home), &[]);
        assert_eq!((code, err.as_str(), out), (0, "", format!("removed {} (absent)\n", path.display())), "{shell} again");
    }
    // An explicit dir: --uninstall <dir> removes what --install <dir> wrote, HOME not needed.
    let target = dir.join("a").join("b");
    let t = s(&target);
    let (code, _, err) = nle_env(&["completions", "bash", "--install", &t], None, &[]);
    assert_eq!((code, err.as_str()), (0, ""), "install <dir>");
    let (code, out, err) = nle_env(&["completions", "bash", "--uninstall", &t], None, &[]);
    assert_eq!((code, err.as_str(), out), (0, "", format!("removed {}\n", target.join("nle").display())), "uninstall <dir>");
    assert!(!target.join("nle").exists() && target.exists(), "the file is gone, the dir kept");
    // A file that is not ours (a hand-written _nle) is refused by name and left intact; --force removes it.
    let path = home.join(want[1].1);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "#compdef nle\n# mine\n").unwrap();
    let (code, out, err) = nle_env(&["completions", "zsh", "--uninstall"], Some(&home), &[]);
    assert_eq!((code, out.as_str(), err), (1, "", format!("nle: {}: not nle's completion script (use --force)\n", path.display())));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "#compdef nle\n# mine\n", "refused: the file is intact");
    let (code, out, err) = nle_env(&["completions", "zsh", "--uninstall", "--force"], Some(&home), &[]);
    assert_eq!((code, err.as_str(), out), (0, "", format!("removed {}\n", path.display())), "--force");
    assert!(!path.exists(), "--force: removed");
    // --install with --uninstall is refused by name, nothing written.
    let other = dir.join("other");
    let (code, out, err) = nle_env(&["completions", "fish", "--install", "--uninstall"], Some(&other), &[]);
    assert_eq!((code, out.as_str(), err.as_str()), (1, "", "nle: completions fish: --install and --uninstall together (one at a time)\n"));
    assert!(!other.exists(), "refused: nothing written");
}

#[test]
fn cli_completions_uninstall_words() {
    // --uninstall [<dir>] completes like --install in every shell (COMPLETIONS_ARG's Dir: SR1019's generators, no new road).
    let (bash, zsh, fish) = (script_of("bash"), script_of("zsh"), script_of("fish"));
    assert!(bash.contains("        --install|--uninstall) compopt -o dirnames +o default; w=\"\" ;;\n"), "bash: {bash}");
    assert!(zsh.contains("if [[ $words[CURRENT-1] == (--install|--uninstall) ]]; then _files -/;"), "zsh: {zsh}");
    let line = "complete -c nle -n \"__fish_seen_subcommand_from completions\" -l uninstall -x -a \"(__fish_complete_directories)\"";
    assert_eq!(fish.lines().filter(|x| *x == line).count(), 1, "fish: {line:?} in {fish}");
}

// ---- NLECLIUSAGEVERBSPIN (LEDGER SR1032): the usage's table words and VERBS pinned to main's dispatch (named tail block) ----
/// NLECLIUSAGEVERBSPIN (SR1032): the words of `line`'s `[<flag> a|b|c]` group, split on `|`; empty when the group is absent.
fn usage_group<'a>(line: &'a str, flag: &str) -> Vec<&'a str> {
    let open = format!("[{flag} ");
    line.split_once(open.as_str()).and_then(|(_, r)| r.split_once(']')).map(|(g, _)| g.split('|').collect()).unwrap_or_default()
}

/// NLECLIUSAGEVERBSPIN (SR1032, NLE5D-CLI-USAGE-TEST): `nle help`'s `--video` / `--audio` groups are exactly stria's tables (the
/// owners' consts, imported: main.rs holds no copy for SR821's `const_words` to read), so a table change reaches the usage.
#[test]
fn cli_usage_names_the_tables() {
    let (code, out, err) = nle(&["help"]);
    assert_eq!((code, err.as_str()), (0, ""), "nle help");
    let audio: Vec<&str> = AUDIO_NAMES.iter().copied().chain(["aac:KBPS"]).collect();
    for (flag, want) in [("--video", VIDEO_NAMES.to_vec()), ("--audio", audio)] {
        let open = format!("[{flag} ");
        let lines: Vec<&str> = out.lines().filter(|l| l.contains(&open)).collect();
        assert_eq!(lines.len(), 1, "{flag}: one usage line carries the group: {out}");
        assert_eq!(lines[0].matches(&open).count(), 1, "{flag}: the group once: {}", lines[0]);
        let group = usage_group(lines[0], flag);
        assert_eq!(group, want, "{flag}: the usage's words are the table's, in order, no extra and none missing");
        let mut d = group.clone();
        d.sort();
        d.dedup();
        assert_eq!(d.len(), group.len(), "{flag}: no word twice: {group:?}");
    }
    assert_eq!(out, usage_text(), "the help road and the stderr usage are one text");
}

/// NLECLIUSAGEVERBSPIN (SR1032, NLE-CLI-VERBS-PIN): the first words `main` dispatches on, read from main.rs in its three shapes —
/// every `args.first().map(String::as_str) == Some("<w>")`, the first slot of each slice pattern in `help_asked`'s `matches!`,
/// and every arm word of `match verb.as_str() {` (8-space indent, up to its `_ => usage(),`). Sorted, deduped.
fn dispatch_verbs() -> Vec<&'static str> {
    let src: &'static str = include_str!("../src/main.rs");
    let unq = |t: &'static str| t.trim().trim_matches('"');
    let mut verbs: Vec<&'static str> = Vec::new();
    let first = "args.first().map(String::as_str) == Some(\"";
    for (i, _) in src.match_indices(first) {
        let rest = &src[i + first.len()..];
        if let Some(e) = rest.find('"') {
            verbs.push(&rest[..e]);
        }
    }
    let help = src.split_once("fn help_asked(").and_then(|(_, r)| r.split_once("matches!(")).and_then(|(_, r)| r.split_once(")\n")).map(|(b, _)| b).expect("help_asked's matches!");
    for pat in help.split('[').skip(1) {
        let slot = pat.split(',').next().unwrap_or("");
        verbs.extend(slot.split('|').map(unq));
    }
    let arms = src.split_once("match verb.as_str() {").and_then(|(_, r)| r.split_once("_ => usage(),")).map(|(b, _)| b).expect("main's `match verb.as_str()`");
    for line in arms.lines() {
        if line.starts_with("        \"") {
            if let Some((words, _)) = line.split_once("=>") {
                verbs.extend(words.split('|').map(unq));
            }
        }
    }
    verbs.sort();
    verbs.dedup();
    verbs
}

/// NLECLIUSAGEVERBSPIN (SR1032, NLE-CLI-VERBS-PIN): main.rs `VERBS` == the dispatch's first words, both ways (a new verb without
/// its VERBS word reds, so SR821's completion scripts, built from VERBS, cannot miss one); each verb in the bash script; each
/// bare `nle <verb>` pinned as measured at 976d8ffbf.
#[test]
fn cli_verbs_pinned_to_dispatch() {
    let scanned = dispatch_verbs();
    for w in ["schedule", "render", "export", "size", "--make-src", "completions", "help", "--help"] {
        assert!(scanned.contains(&w), "{w}: the scan finds the measured verb: {scanned:?}");
    }
    let verbs = const_words("VERBS");
    assert!(!verbs.is_empty(), "VERBS read from main.rs");
    let mut sorted = verbs.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), verbs.len(), "no word twice in VERBS: {verbs:?}");
    assert_eq!(sorted, scanned, "main.rs VERBS is main's dispatch words");
    let (code, bash, err) = nle(&["completions", "bash"]);
    assert_eq!((code, err.as_str()), (0, ""), "completions bash");
    let usage = usage_text();
    for v in &verbs {
        assert!(has_word(&bash, v), "{v}: in the bash completion script");
        let (code, out, err) = nle(&[*v]);
        let want: (i32, &str, &str) = match *v {
            "schedule" | "render" | "export" | "size" | "--make-src" | "stats" | "marks" | "frame" => (2, "", usage.as_str()), // keeper fold SR10233: stats / marks / frame with no EDL: the usage, exit 2
            "completions" => (1, "", "nle: completions: a value is required\n"),
            "help" | "--help" => (0, usage.as_str(), ""),
            _ => panic!("{v}: a VERBS word with no bare-call row here: measure `nle {v}` and add it"),
        };
        assert_eq!((code, out.as_str(), err.as_str()), want, "nle {v}");
    }
}

// ---- NLECLICOMPLETIONSVERBFLAGS (LEDGER SR1033): each verb's own flag words in every completion script (named tail block) ----
/// NLECLICOMPLETIONSVERBFLAGS (SR1033): main.rs `const VERB_FLAGS`'s rows read from the source — a `&["--x", ..]` list by its
/// words, a `&NAME` list through [`const_words`] (FLAGS / COMPLETIONS_FLAGS).
fn verb_flags() -> Vec<(&'static str, Vec<&'static str>)> {
    let src: &'static str = include_str!("../src/main.rs");
    let body = src.split_once("fn verb_flags() -> ").and_then(|(_, r)| r.split_once("vec![\n")).and_then(|(_, r)| r.split_once("\n    ]\n}")).map(|(b, _)| b).expect("main.rs verb_flags");
    body.split("(\"")
        .skip(1)
        .map(|e| {
            let (verb, rest) = e.split_once('"').expect("a verb word");
            let rest = rest.trim_start_matches(", ");
            let rest = &rest[..rest.find("),").expect("a row's end")];
            let words = match rest.strip_prefix("vec![") {
                Some(l) => l.split('"').skip(1).step_by(2).collect(),
                None if rest == "flags()" => const_words("FLAGS"), // STRIAEXPORTWORDS (SR1419)
                None => const_words(rest.trim_end_matches(".to_vec()")),
            };
            (verb, words)
        })
        .collect()
}

/// NLECLICOMPLETIONSVERBFLAGS (SR1033): fish's ` -n "__fish_seen_subcommand_from <verbs>"` token of `flag`'s `-l` line —
/// the [`verb_flags`] verbs that take it, in VERBS order.
fn fish_n(flag: &str) -> String {
    let verbs: Vec<&str> = verb_flags().into_iter().filter(|(_, f)| f.contains(&flag)).map(|(v, _)| v).collect();
    format!(" -n \"__fish_seen_subcommand_from {}\"", verbs.join(" "))
}

/// NLECLICOMPLETIONSVERBFLAGS (SR1033): `s` with every string literal's contents removed (the quotes kept), so a word inside
/// a printed text (`"out={} .."`) is not read as the variable.
fn code_only(s: &str) -> String {
    let (mut out, mut in_str, mut esc) = (String::new(), false, false);
    for c in s.chars() {
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
                out.push(c);
            }
            continue;
        }
        if c == '"' {
            in_str = true;
        }
        out.push(c);
    }
    out
}

/// NLECLICOMPLETIONSVERBFLAGS (SR1033): `var` appears in `code` as a whole identifier (`out` is not found in `out_t`).
fn reads_var(code: &str, var: &str) -> bool {
    let id = |c: char| c.is_ascii_alphanumeric() || c == '_';
    code.match_indices(var).any(|(i, _)| code[..i].chars().next_back().is_none_or(|c| !id(c)) && code[i + var.len()..].chars().next().is_none_or(|c| !id(c)))
}

/// NLECLICOMPLETIONSVERBFLAGS (SR1033): the `"--x"` literals of `text` in order, each once, whose opening quote follows
/// `before` and whose closing quote is followed by `after` (`== "--x"`: before `== `; an arm `"--x" =>`: after ` =>`).
fn literals(text: &'static str, before: &str, after: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for (i, _) in text.match_indices("\"--") {
        let Some(end) = text[i + 1..].find('"') else { continue };
        let lit = &text[i + 1..i + 1 + end];
        if text[..i].ends_with(before) && text[i + 2 + end..].starts_with(after) && !out.contains(&lit) {
            out.push(lit);
        }
    }
    out
}

/// NLECLICOMPLETIONSVERBFLAGS (SR1033): what each verb READS, measured from main.rs. The option loop (schedule / render /
/// export: ONE loop) gives each FLAGS arm's target variable (the first identifier after `=>`; a block arm's `X.push(`); a
/// verb takes the flags whose variable the shared `load(` line or that verb's `match verb` arm reads. `size` is
/// `size_verb`'s `== "--x"` literals, `--make-src` its block's `"--x"` literals but its own name, `completions`
/// `completions_out`'s `"--x" =>` arms (in COMPLETIONS_FLAGS order), `help` / `--help` none.
fn measured_verb_flags() -> Vec<(&'static str, Vec<&'static str>)> {
    let src: &'static str = include_str!("../src/main.rs");
    let flags = const_words("FLAGS");
    let span = |from: &str, to: &str| -> &'static str {
        let a = src.find(from).unwrap_or_else(|| panic!("main.rs: {from:?}"));
        let b = src[a..].find(to).unwrap_or_else(|| panic!("main.rs: {to:?} after {from:?}"));
        &src[a..a + b]
    };
    let ident_end = |s: &str| s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(s.len());
    // The option loop's arms and the variable each sets.
    let lp = span("let mut it = args[2..].iter();", "_ => die(unknown_flag(a))");
    let table = |f: &str| stria::nle_export::words::row(f, stria::nle_export::words::Road::Cli).is_some(); // STRIAEXPORTWORDS (SR1419): a table word goes to `ew`, read by export alone (`export_choice`)
    let mut at: Vec<(usize, &str)> = flags.iter().filter(|f| !table(f)).map(|f| (lp.find(&format!("\"{f}\" =>")).unwrap_or_else(|| panic!("{f}: an arm of the option loop")), *f)).collect();
    at.sort();
    let var_of = |f: &str| -> &'static str {
        let i = at.iter().position(|(_, g)| *g == f).unwrap();
        let start = at[i].0 + f.len() + 5;
        let body = lp[start..at.get(i + 1).map_or(lp.len(), |n| n.0)].trim_start();
        if body.starts_with('{') {
            let head = &body[..body.find(".push(").unwrap_or_else(|| panic!("{f}: a block arm pushes"))];
            &head[head.rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).map_or(0, |j| j + 1)..]
        } else {
            &body[..ident_end(body)]
        }
    };
    let common = code_only(span("let (tl, sources) = load(", "\n"));
    let arms = span("match verb.as_str() {", "_ => usage(),");
    let arm = |v: &str| -> String {
        let a = arms.find(&format!("\"{v}\" =>")).unwrap_or_else(|| panic!("{v}: an arm of match verb"));
        let next = ["\"schedule\" =>", "\"render\" =>", "\"export\" =>"].iter().filter_map(|p| arms[a + 1..].find(*p).map(|j| a + 1 + j)).min().unwrap_or(arms.len());
        code_only(&arms[a..next])
    };
    let mut out: Vec<(&'static str, Vec<&'static str>)> = Vec::new();
    for v in ["schedule", "render", "export"] {
        let code = arm(v);
        out.push((v, flags.iter().copied().filter(|f| if table(f) { v == "export" && src.contains("let choice = (verb == \"export\").then(|| export_choice(&ew));") } else { let x = var_of(*f); reads_var(&common, x) || reads_var(&code, x) }).collect()));
    }
    out.push(("size", literals(span("fn size_verb(", "\n}\n"), "== ", "")));
    out.push(("stats", literals(span("fn stats_verb(", "\n}\n"), "== ", ""))); // keeper fold SR10233: the keeper line's three verbs, measured as size is
    out.push(("marks", literals(span("fn marks_verb(", "\n}\n"), "== ", "")));
    out.push(("frame", literals(span("fn frame_verb(", "\n}\n"), "", " =>")));
    out.push(("--make-src", literals(span("Some(\"--make-src\") {", "return;"), "", "").into_iter().filter(|w| *w != "--make-src").collect()));
    let own = literals(span("fn completions_out(", "_ => die("), "", " =>");
    let cf: Vec<&'static str> = const_words("COMPLETIONS_FLAGS").into_iter().filter(|w| own.contains(w)).collect();
    assert_eq!(cf.len(), own.len(), "completions_out's arms {own:?} are COMPLETIONS_FLAGS words");
    out.push(("completions", cf));
    out.push(("help", Vec::new()));
    out.push(("--help", Vec::new()));
    out
}

#[test]
fn cli_completions_verb_flags_scan() {
    // VERB_FLAGS: one row per VERBS word, in order; each row exactly what that verb reads (both directions).
    let table = verb_flags();
    assert_eq!(table.iter().map(|(v, _)| *v).collect::<Vec<_>>(), const_words("VERBS"), "main.rs VERB_FLAGS in VERBS order");
    let measured = measured_verb_flags();
    for (v, flags) in &table {
        let want = &measured.iter().find(|(m, _)| m == v).unwrap_or_else(|| panic!("{v}: a verb the scan measures")).1;
        assert_eq!(flags, want, "{v}: VERB_FLAGS vs what main.rs reads for it");
    }
    // The GOAL's cases by name: export takes FLAGS; completions its own words, no export flag; size only --fps.
    let of = |v: &str| table.iter().find(|(w, _)| *w == v).map(|(_, f)| f.clone()).unwrap();
    assert_eq!(of("export"), const_words("FLAGS"));
    assert_eq!(of("completions"), ["--install", "--force", "--uninstall"]);
    assert_eq!(of("size"), ["--fps"]);
    assert_eq!(of("schedule"), ["--fps", "--src", "--all", "--range"]); // keeper fold SR10233: the keeper line's schedule / render read --all (SR9154) and --range (SR9172)
    assert_eq!(of("render"), ["--fps", "--out", "--src", "--all", "--range"]);
    // Every FLAGS word is some verb's.
    for f in const_words("FLAGS") {
        assert!(table.iter().any(|(_, w)| w.contains(&f)), "{f}: in a VERB_FLAGS row");
    }
}

/// NLECLICOMPLETIONSVERBFLAGS (SR1033): bash's `_nle` run on `words` (COMP_WORDS; COMP_CWORD the last), the script sourced
/// from `script`: COMPREPLY, one word each.
fn bash_complete(script: &Path, words: &[&str]) -> Vec<String> {
    let o = Command::new("bash")
        .arg("-c")
        .arg("source \"$1\"; shift; COMP_WORDS=(\"$@\"); COMP_CWORD=$((${#COMP_WORDS[@]} - 1)); _nle; printf '%s\\n' \"${COMPREPLY[@]}\"")
        .arg("nle-complete")
        .arg(script)
        .args(words)
        .output()
        .expect("bash runs");
    assert!(o.status.success(), "{words:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.is_empty()).map(str::to_string).collect()
}

#[test]
fn cli_completions_verb_flags_bash() {
    let bash = script_of("bash");
    assert!(bash.contains("    local f=\"\"\n    case ${COMP_WORDS[1]} in\n"), "bash: the verb case in {bash}");
    assert!(bash.contains("    (( COMP_CWORD > 1 )) && w=$f\n"), "bash: the verb's words past word 1 in {bash}");
    let p = scratch("verb-flags-bash").join("nle.bash");
    std::fs::write(&p, &bash).unwrap();
    let o = Command::new("bash").arg("-n").arg(&p).output().expect("bash runs");
    assert!(o.status.success(), "bash -n: {}\n{bash}", String::from_utf8_lossy(&o.stderr));
    let table = verb_flags();
    let of = |v: &str| table.iter().find(|(w, _)| *w == v).map(|(_, f)| f.iter().map(|x| x.to_string()).collect::<Vec<String>>()).unwrap();
    // `nle <verb> <edl> --<TAB>`: exactly that verb's flags (no `--qp` after completions, no `--video` after size).
    let got = bash_complete(&p, &["nle", "completions", "bash", "--"]);
    assert_eq!(got, of("completions"), "nle completions bash --<TAB>");
    assert!(!got.iter().any(|w| w == "--qp"), "{got:?}");
    assert_eq!(bash_complete(&p, &["nle", "export", "x.edl", "--"]), of("export"), "nle export x.edl --<TAB>");
    assert_eq!(bash_complete(&p, &["nle", "size", "x.edl", "--"]), ["--fps"], "nle size x.edl --<TAB>");
    assert_eq!(bash_complete(&p, &["nle", "schedule", "x.edl", "--"]), of("schedule"), "nle schedule x.edl --<TAB>");
    assert_eq!(bash_complete(&p, &["nle", "render", "x.edl", "--"]), of("render"), "nle render x.edl --<TAB>");
    // `nle completions <TAB>`: the shells.
    let shells = const_words("SHELLS");
    assert_eq!(shells, ["bash", "zsh", "fish"], "main.rs SHELLS");
    assert_eq!(bash_complete(&p, &["nle", "completions", ""]), shells, "nle completions <TAB>");
    assert_eq!(bash_complete(&p, &["nle", "completions", "z"]), ["zsh"], "nle completions z<TAB>");
}

#[test]
fn cli_completions_verb_flags_text() {
    let (zsh, fish) = (script_of("zsh"), script_of("fish"));
    let shells = const_words("SHELLS").join(" ");
    // zsh: ONE `case $words[2]`, each verb's `flags=(` arm naming exactly its specs; `_arguments` reads `$flags`.
    assert!(zsh.starts_with("#compdef nle\nlocal -a flags\ncase $words[2] in\n"), "{zsh}");
    assert!(zsh.contains("esac\n_arguments '1:verb:("), "{zsh}");
    assert!(zsh.contains("' $flags '2:shell:"), "{zsh}");
    for (v, flags) in verb_flags() {
        let head = format!("    {v}) flags=(");
        let line = zsh.lines().find(|l| l.starts_with(&head)).unwrap_or_else(|| panic!("zsh: {head:?} in {zsh}"));
        assert!(line.ends_with(" ) ;;"), "zsh: {line:?}");
        let named: Vec<&str> = line.match_indices(" '*--").map(|(i, _)| { let w = &line[i + 3..]; &w[..w.find([':', '\'']).unwrap()] }).collect();
        assert_eq!(named, flags, "zsh: {v}'s specs in {line:?}");
    }
    let comp = zsh.lines().find(|l| l.starts_with("    completions) flags=(")).unwrap();
    assert!(!comp.contains("'*--qp"), "zsh: no export flag after completions: {comp:?}");
    assert!(zsh.contains(&format!(" '2:shell:{{if [[ $words[2] == completions ]]; then compadd -- {shells}; else ")), "zsh: the shells in {zsh}");
    // fish: every `-l` line is under the verbs that take it; the shells line; --force under completions.
    for f in const_words("FLAGS") {
        let line = format!("complete -c nle{} -l {}", fish_n(f), f.trim_start_matches('-'));
        assert_eq!(fish.lines().filter(|x| *x == line || x.starts_with(&format!("{line} "))).count(), 1, "fish: {line:?} in {fish}");
    }
    for l in fish.lines().filter(|l| l.contains(" -l ")) {
        assert!(l.starts_with("complete -c nle -n \"__fish_seen_subcommand_from "), "fish: an unconditioned flag line {l:?}");
    }
    let sh = format!("complete -c nle -n \"__fish_seen_subcommand_from completions; and test (count (commandline -opc)) -eq 2\" -xa \"{shells}\"");
    assert!(fish.lines().any(|x| x == sh), "fish: {sh:?} in {fish}");
    assert!(fish.lines().any(|x| x == "complete -c nle -n \"__fish_seen_subcommand_from completions\" -l force"), "fish: --force in {fish}");
    // The dispatch refusal names SHELLS, bytes unchanged.
    let (code, out, err) = nle(&["completions", "tcsh"]);
    assert_eq!((code, out.as_str(), err), (1, "", format!("nle: completions tcsh: one of {}\n", const_words("SHELLS").join("|"))));
}

// ---- NLECLIHELPVERB (LEDGER SR1041): `nle <verb> --help` prints that verb's section; the full usage frozen (named tail block) ----
/// NLECLIHELPVERB (SR1041): the full usage as main.rs `usage_to` printed it BEFORE this arc (frozen at 5995ad1cf from its six
/// writelns, pinned once here): `{video}` / `{audio}` are stria's tables joined `|` (they may grow; the rest may not move).
const USAGE_FROZEN: [&str; 9] = [ // fold3-trunk: the composed USAGE_LINES (FOLD3's eight lines, trunk's completions line); keeper fold SR10233: + the frame line (STRIAEXPORTFRAMEUSAGE SR10160)
    "usage: nle schedule <edl|media> [--fps N] --src REEL=<media> ... [--all] [--range IN..OUT]\n",
    "       nle render <edl|media> [--fps N] --src REEL=<media> ... --out <stem> [--all] [--range IN..OUT]\n",
    "       nle export <edl|media> [--fps N] --src REEL=<media> ... --out <dir> [--video {video}] [--png] [--audio wav|aac|mp4|none|aac:KBPS] [--aac] [--mkv] [--crash-safe] [--fragmented] [--preset {preset}] [--bitrate KBPS] [--crf N] [--qp N] [--gop N] [--scenecut [K]] [--min-keyint N] [--aq [K]] [--bframes N] [--hrd] [--two-pass] [--qcomp F] [--cplxblur N] [--qblur F] [--qpstep N] [--pass2 k=v,...] [--pass 1|2] [--stats <file>] [--scale N] [--skip-space-check] [--all] [--range IN..OUT]\n", // STRIAEXPORT-FIT (SR1460): + [--skip-space-check]; STRIAEXPORTWORDS (SR1419): THE table's words, in table order (the line before: sr1419-moved-cli-usage.txt)
    "       nle --make-src <out.mp4> <base> [frames] [fps]\n",
    "       nle size <edl> <reel> <letterbox|fill|stretch|adopt> [--fps N]\n",
    "       nle stats <edl> [--fps N]\n",
    "       nle completions bash|zsh|fish [--install [<dir>] | --uninstall [<dir>]] [--force]\n",
    "       nle marks <edl> [--fps N]\n",
    "       nle frame <edl|media> <tick|HH:MM:SS:FF> [<out.png>] [--fps N] [--src REEL=<media> ...]\n",
];

/// NLECLIHELPVERB (SR1041): [`USAGE_FROZEN`] with stria's tables filled, one text.
fn usage_frozen() -> String {
    USAGE_FROZEN.concat().replace("{video}", &VIDEO_NAMES.join("|")).replace("{audio}", &AUDIO_NAMES.join("|")).replace("{preset}", &stria::nle_export::preset_words()) // fold3-trunk: SR871's preset words
}

/// NLECLIHELPVERB (SR1041): `nle help` / `nle --help` (stdout, 0) and bare `nle` (stderr, 2) are the frozen usage byte for byte.
#[test]
fn cli_help_full_usage_frozen() {
    let want = usage_frozen();
    for road in [&["help"][..], &["--help"][..]] {
        let (code, out, err) = nle(road);
        assert_eq!((code, out.as_str(), err.as_str()), (0, want.as_str(), ""), "nle {road:?}");
    }
    assert_eq!(usage_text(), want, "nle (no verb): the stderr usage");
}

/// NLECLIHELPVERB (SR1041): `nle <verb> --help` for each verb with a usage line: exit 0 on stdout, line 0 `usage: ` + that
/// verb's line of the full usage, then exactly SR1033's `VERB_FLAGS` row in order, one `  <flag>[ <word>]` per line, the
/// word cut from the verb's own line (FLAG_ARG `Bare` <=> no word; the table flags' words are the owners' tables).
#[test]
fn cli_help_verb_sections() {
    let full = usage_frozen();
    let table = verb_flags();
    let flags = const_words("FLAGS");
    let kinds = flag_arg_src();
    assert_eq!(flags.len(), kinds.len(), "FLAG_ARG parallel to FLAGS");
    let audio: Vec<&str> = AUDIO_NAMES.iter().copied().chain(["aac:KBPS"]).collect();
    let mut seen = Vec::new();
    for v in ["schedule", "render", "export", "size", "--make-src", "completions"] {
        let (code, out, err) = nle(&[v, "--help"]);
        assert_eq!((code, err.as_str()), (0, ""), "nle {v} --help");
        let lines: Vec<&str> = out.lines().filter(|l| !l.starts_with("example: ")).collect(); /* SR1049 */ // NLECLIHELPUNKNOWNEXAMPLES (SR1049): the trailing example line is cli_help_examples_end_sections'
        let line = full.lines().map(|l| l.trim_start_matches("usage: ").trim_start()).find(|l| l.starts_with(&format!("nle {v} "))).unwrap_or_else(|| panic!("{v}: a line of the full usage"));
        assert_eq!(lines[0], format!("usage: {line}"), "nle {v} --help: the verb's own usage line");
        let want = &table.iter().find(|(w, _)| *w == v).unwrap_or_else(|| panic!("{v}: a VERB_FLAGS row")).1;
        let got: Vec<&str> = lines[1..].iter().map(|l| { assert!(l.starts_with("  --"), "{v}: {l:?}"); l[2..].split(' ').next().unwrap() }).collect();
        assert_eq!(&got, want, "nle {v} --help: VERB_FLAGS' row in order");
        for l in &lines[1..] {
            let (f, word) = l[2..].split_once(' ').unwrap_or((&l[2..], ""));
            if !word.is_empty() {
                assert!(line.contains(&format!("{f} {word}")), "{v}: {f} {word:?} cut from {line:?}");
            }
            if let Some(k) = flags.iter().position(|x| *x == f).map(|i| kinds[i]) {
                assert_eq!(k == "Bare", word.is_empty(), "{v}: {f} is {k}, word {word:?}");
            }
            let joined = |t: &[&str]| t.join("|");
            match f {
                "--video" => assert_eq!(word, joined(&VIDEO_NAMES[..]), "--video's word"),
                "--audio" => assert_eq!(word, joined(&audio), "--audio's word"),
                "--pass" => assert_eq!(word, joined(&const_words("PASS_WORDS")), "--pass's word"),
                _ => {}
            }
            seen.push(format!("{v} {}", &l[2..]));
        }
    }
    for want in ["size --fps N", "export --fps N", "export --out <dir>", "render --out <stem>", "export --scenecut [K]", "export --stats <file>", "export --src REEL=<media>", "export --pass2 k=v,...", "export --two-pass", "completions --install [<dir>]", "completions --force", "completions --uninstall [<dir>]"] {
        assert!(seen.iter().any(|x| x == want), "{want:?} in {seen:?}");
    }
    let section = |v: &str| nle(&[v, "--help"]).1.lines().filter(|l| !l.starts_with("example: ")).map(|l| format!("{l}\n")).collect::<String>(); /* SR1049 */ // NLECLIHELPUNKNOWNEXAMPLES (SR1049): minus the example line
    assert_eq!(section("size").lines().count(), 2, "size: the line + --fps");
    assert_eq!(section("completions").lines().count(), 4, "completions: the line + its three flags");
    assert_eq!(section("export").lines().count(), 1 + flags.len(), "export: the line + every FLAGS word");
    let ms = section("--make-src");
    assert_eq!(ms, format!("usage: {}\n", USAGE_FROZEN[3].trim_start().trim_end_matches('\n')), "--make-src: the line alone");
    assert!(!Path::new(env!("CARGO_MANIFEST_DIR")).join("--help").exists(), "--make-src --help writes no file");
}

/// NLECLIHELPVERB (SR1041), flipped by NLECLIHELPUNKNOWNEXAMPLES (SR1049, NLE-CLI-HELP-UNKNOWN-VERB): an unknown verb with
/// `--help` is the usage on stderr, exit 2 (main.rs `verb_hint`), never `load` reading `--help` as the EDL path (exit 1
/// before SR1049); a word near a verb keeps SR816's hint first.
#[test]
fn cli_help_unknown_verb_as_today() {
    let usage = usage_frozen(); /* SR1049 */
    let (code, out, err) = nle(&["bogus", "--help"]);
    assert_eq!((code, out.as_str(), err.as_str()), (2, "", usage.as_str()), "nle bogus --help"); /* SR1049 */
    let (code, out, err) = nle(&["expot", "--help"]);
    assert_eq!((code, out.as_str(), err), (2, "", format!("nle: expot: unknown verb; did you mean export?\n{usage}")), "nle expot --help"); /* SR1049 */
    assert!(!Path::new(env!("CARGO_MANIFEST_DIR")).join("--help").exists(), "no file named --help"); /* SR1049 */
}

// ---- NLECLIHELPUNKNOWNEXAMPLES (LEDGER SR1049): each verb's `--help` ends with its example; every example runs (named tail block) ----
/// NLECLIHELPUNKNOWNEXAMPLES (SR1049): main.rs `USAGE_EXAMPLES` as (verb, line) pairs, read from the source.
fn examples() -> Vec<(&'static str, &'static str)> {
    let w = const_words("USAGE_EXAMPLES");
    assert!(!w.is_empty() && w.len() % 2 == 0, "USAGE_EXAMPLES read from main.rs: {w:?}");
    w.chunks(2).map(|p| (p[0], p[1])).collect()
}

/// NLECLIHELPUNKNOWNEXAMPLES (SR1049): USAGE_EXAMPLES is keyed like USAGE_LINES (same verbs, same order); `nle <verb> --help`
/// (stdout, 0) ends with exactly one `example: <line>`, the line opens `nle <verb> `; the full usage carries none.
#[test]
fn cli_help_examples_end_sections() {
    let ex = examples();
    let keys: Vec<&str> = const_words("USAGE_LINES").chunks(2).map(|p| p[0]).collect();
    assert_eq!(ex.iter().map(|(v, _)| *v).collect::<Vec<_>>(), keys, "USAGE_EXAMPLES keys == USAGE_LINES keys, in order");
    for (v, e) in &ex {
        let (code, out, err) = nle(&[*v, "--help"]);
        assert_eq!((code, err.as_str()), (0, ""), "nle {v} --help");
        assert_eq!(out.lines().last(), Some(format!("example: {e}").as_str()), "nle {v} --help: the example last");
        assert_eq!(out.lines().filter(|l| l.starts_with("example: ")).count(), 1, "nle {v} --help: one example");
        assert!(e.starts_with(&format!("nle {v} ")), "{v}: the example is the verb's: {e}");
    }
    let (code, out, _) = nle(&["help"]);
    assert_eq!((code, out.as_str()), (0, usage_frozen().as_str()), "nle help: the frozen usage");
    assert!(!out.contains("example: "), "nle help: no example");
}

/// NLECLIHELPUNKNOWNEXAMPLES (SR1049): every example RUNS — its words (the leading `nle` dropped) in a fresh [`fixture`] dir as
/// cwd and HOME (XDG unset): exit 0, no usage / unknown-word refusal on stderr, and the verb's artefact.
#[test]
fn cli_help_examples_run() {
    for (v, e) in examples() {
        let name = format!("example-{}", v.trim_start_matches('-'));
        let (dir, _, _) = fixture(&name);
        let words: Vec<&str> = e.split(' ').collect();
        assert_eq!(words[0], "nle", "{v}: {e}");
        let edl_before = std::fs::read(dir.join("cut.edl")).unwrap();
        let o = Command::new(env!("CARGO_BIN_EXE_nle")).args(&words[1..]).current_dir(&dir).env("HOME", &dir).env_remove("XDG_DATA_HOME").env_remove("XDG_CONFIG_HOME").output().expect("the built nle runs");
        let (code, out, err) = (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned());
        assert_eq!(code, 0, "{e}: {err}");
        assert!(!err.lines().any(|l| l.starts_with("usage:") || l.contains("unknown flag") || l.contains("unknown verb")), "{e}: refused: {err}");
        match v {
            "schedule" => assert!(out.lines().any(|l| l.starts_with("out=")), "{e}: the steps: {out}"),
            "render" => assert!(std::fs::metadata(dir.join("frame.rgba")).unwrap().len() > 0, "{e}: frame.rgba"),
            "export" => assert!(std::fs::metadata(dir.join("out").join("video.mp4")).unwrap().len() > 0, "{e}: out/video.mp4"),
            "--make-src" => assert!(std::fs::metadata(dir.join("a.mp4")).unwrap().len() > 0, "{e}: a.mp4"),
            "size" => {
                assert!(out.starts_with("nle: size A letterbox -> "), "{e}: {out}");
                assert_ne!(std::fs::read(dir.join("cut.edl")).unwrap(), edl_before, "{e}: cut.edl rewritten");
            }
            "completions" => {
                let p = dir.join(".local/share/bash-completion/completions/nle");
                assert_eq!(std::fs::read_to_string(&p).unwrap_or_default(), completion_script("bash"), "{e}: {}", p.display());
            }
            "stats" => assert!(out.starts_with("{\"tracks\":"), "{e}: the facts line: {out}"), // keeper fold SR10233: the keeper line's three verbs
            "marks" => assert!(out.starts_with('{') && out.contains("\"markers\""), "{e}: the marks line: {out}"),
            "frame" => assert!(std::fs::metadata(dir.join("frame.png")).unwrap().len() > 0 && out.starts_with("nle: frame 0 "), "{e}: frame.png: {out}"),
            _ => panic!("{v}: an example with no artefact row here: measure it and add one"),
        }
    }
}