// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT-WORDS (LEDGER SR1418): the CLI's export words as they answer TODAY, pinned before the words move into
//! export_core's one table (measured on 33fc0ac51, committed alone). Each line is `nle export <edl> --src .. --out <D>`
//! plus its words; its record is the exit code, stderr and stdout (the output directory written `<D>`), and every file
//! written with its FNV-1a. A record that moves is a word whose answer moved: the move lists each old -> new.

use std::path::{Path, PathBuf};
use std::process::Command;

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

fn nle(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nle")).args(args).output().expect("the built nle runs");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Every file under `dir` (recursively) as `path:fnv`, sorted.
fn files(dir: &Path) -> String {
    fn walk(root: &Path, d: &Path, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                out.push(format!("{}:{:016x}", p.strip_prefix(root).unwrap().display(), fnv(&std::fs::read(&p).unwrap())));
            }
        }
    }
    let mut v = Vec::new();
    walk(dir, dir, &mut v);
    v.sort();
    v.join(",")
}

/// The CLI lines: the words after `--out <D>` (`<D>` in a word is the output directory); `NOOUT` drops `--out`.
pub const LINES: &[&str] = &[
    "", "--video h264", "--video png", "--video i420", "--video y4m", "--video raw", "--video bogus", "--png",
    "--audio wav", "--audio aac", "--audio aac:96", "--audio mp4", "--audio none", "--audio aac:0", "--audio aac:+96", "--audio aac:", "--audio bogus", "--aac", "--audio aac:2000",
    "--mkv --video h264", "--mkv --video h264 --audio aac", "--mkv",
    "--video h264 --qp 30", "--video h264 --qp x", "--video h264 --qp 300", "--video h264 --gop 12", "--video h264 --gop x",
    "--video h264 --bitrate 400", "--video h264 --bitrate 0", "--video h264 --bitrate x", "--video h264 --crf 23", "--video h264 --crf x", "--video h264 --bitrate 400 --crf 23",
    "--video h264 --scenecut", "--video h264 --scenecut 30", "--video h264 --aq", "--video h264 --aq 5",
    "--video h264 --min-keyint 5", "--video h264 --scenecut --min-keyint 5", "--video h264 --hrd", "--video h264 --bitrate 400 --hrd",
    "--video h264 --two-pass", "--video h264 --bitrate 400 --two-pass", "--video png --bitrate 400", "--video png --qp 30", "--video png --bitrate 400 --two-pass",
    "--video h264 --qcomp 0.5", "--video h264 --bitrate 400 --two-pass --qcomp 0.5", "--video h264 --qcomp 2", "--video h264 --qblur 20", "--video h264 --qpstep 60", "--video h264 --cplxblur x",
    "--video h264 --pass2 qcomp=0.5", "--video h264 --bitrate 400 --two-pass --pass2 qcomp=0.5,qpstep=3", "--video h264 --pass2 bogus=1", "--video h264 --qp",
    "--preset web", "--preset archive", "--preset proxy", "--preset bogus", "--preset", "--preset web --video png", "--video png --preset web", "--preset web --bitrate 400", "--preset web --crf 20 --bitrate 800", "--preset proxy --scale 1",
    "--video h264 --scale 2", "--video h264 --scale x", "--video raw --range 0..5", "--video raw --all", "--video raw --range 9..2",
    "--video h264 --bitrate 400 --pass 1 --stats <D>.stats", "--video h264 --pass 3 --stats x --bitrate 40", "--video h264 --stats x", "--video h264 --two-pass --pass 1 --stats x --bitrate 40", "--video png --pass 1 --stats x --bitrate 40",
    "--bogus", "--qpp 3", "NOOUT",
];

/// One line's record.
fn record(root: &Path, srcs: &[String], edl: &str, i: usize, line: &str) -> String {
    let d = root.join(format!("l{i}"));
    let ds = d.display().to_string();
    let mut args: Vec<String> = vec!["export".into(), edl.into()];
    args.extend(srcs.iter().cloned());
    let words: Vec<String> = line.split_whitespace().filter(|w| *w != "NOOUT").map(|w| w.replace("<D>", &ds)).collect();
    if !line.contains("NOOUT") {
        args.extend(["--out".to_string(), ds.clone()]);
    }
    args.extend(words);
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, out, err) = nle(&a);
    let n = |s: &str| s.replace(&ds, "<D>").replace(&root.display().to_string(), "<R>");
    let stats = std::fs::read(format!("{ds}.stats")).map(|b| format!(" stats:{:016x}", fnv(&b))).unwrap_or_default();
    format!("code={code} err={:?} out={:?} files=[{}]{stats}", n(&err), n(&out), files(&d))
}

#[test]
fn striaexportwords_cli_corpus() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("export-words-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let (a, b) = (root.join("a.mp4"), root.join("b.mp4"));
    for (p, base) in [(&a, "0"), (&b, "1000")] {
        let (code, _, err) = nle(&["--make-src", &p.display().to_string(), base, "50", "25"]);
        assert_eq!(code, 0, "--make-src {base}: {err}");
    }
    let edl = root.join("cut.edl");
    std::fs::write(&edl, EDL).unwrap();
    let srcs = vec!["--src".to_string(), format!("A={}", a.display()), "--src".to_string(), format!("B={}", b.display())];
    let got: Vec<(String, String)> = LINES.iter().enumerate().map(|(i, l)| (l.to_string(), record(&root, &srcs, &edl.display().to_string(), i, l))).collect();
    for (l, r) in &got {
        println!("    ({l:?}, {r:?}),");
    }
    assert_eq!(got.len(), PINS.len(), "every line pinned");
    let bad: Vec<String> = got.iter().zip(PINS.iter()).filter(|((l, r), (pl, pr))| l != pl || r != pr).map(|((l, r), (_, pr))| format!("{l:?}\n  now: {r}\n  was: {pr}")).collect();
    assert!(bad.is_empty(), "{} lines moved:\n{}", bad.len(), bad.join("\n"));
}

/// Measured on 33fc0ac51 (the base), then re-pinned at SR1419 (STRIAEXPORT-WORDS: both roads on THE table); every line
/// that moved is listed old -> new in docs/dev/evidence/wave36-seat/striaexportwords/sr1419-moved-cli.txt. (line, record).
const PINS: &[(&str, &str)] = &[
    ("", "code=0 err=\"nle: export h264 + wav\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":138057,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:9aa5e8b6463c2b96]"),
    ("--video h264", "code=0 err=\"nle: export h264 + wav\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":138057,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:9aa5e8b6463c2b96]"),
    ("--video png", "code=0 err=\"nle: export png + wav\\nnle: frame 0 64x48 <D>/000000.png\\nnle: frame 1 64x48 <D>/000001.png\\nnle: frame 2 64x48 <D>/000002.png\\nnle: frame 3 64x48 <D>/000003.png\\nnle: frame 4 64x48 <D>/000004.png\\nnle: frame 5 64x48 <D>/000005.png\\nnle: frame 6 64x48 <D>/000006.png\\nnle: frame 7 64x48 <D>/000007.png\\nnle: frame 8 64x48 <D>/000008.png\\nnle: frame 9 64x48 <D>/000009.png\\nnle: frame 10 64x48 <D>/000010.png\\nnle: frame 11 64x48 <D>/000011.png\\nnle: frame 12 64x48 <D>/000012.png\\nnle: frame 13 64x48 <D>/000013.png\\nnle: frame 14 64x48 <D>/000014.png\\nnle: frame 15 64x48 <D>/000015.png\\nnle: frame 16 64x48 <D>/000016.png\\nnle: frame 17 64x48 <D>/000017.png\\nnle: frame 18 64x48 <D>/000018.png\\nnle: frame 19 64x48 <D>/000019.png\\nnle: frame 20 64x48 <D>/000020.png\\nnle: frame 21 64x48 <D>/000021.png\\nnle: frame 22 64x48 <D>/000022.png\\nnle: frame 23 64x48 <D>/000023.png\\nnle: frame 24 64x48 <D>/000024.png\\nnle: frame 25 64x48 <D>/000025.png\\nnle: frame 26 64x48 <D>/000026.png\\nnle: frame 27 64x48 <D>/000027.png\\nnle: frame 28 64x48 <D>/000028.png\\nnle: frame 29 64x48 <D>/000029.png\\nnle: frame 30 64x48 <D>/000030.png\\nnle: frame 31 64x48 <D>/000031.png\\nnle: frame 32 64x48 <D>/000032.png\\nnle: frame 33 64x48 <D>/000033.png\\nnle: frame 34 64x48 <D>/000034.png\\nnle: export png frames=35 sizes=1\\n\" out=\"{\\\"codec\\\":\\\"png\\\",\\\"frames\\\":35,\\\"files\\\":36,\\\"bytes\\\":145891,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[000000.png:75706e064637efca,000001.png:d3b2026c8fa6f34c,000002.png:5738c5f383760d80,000003.png:4197fb1d43fe8aec,000004.png:1e2f21baad7c0089,000005.png:bdfbb5220079e9c6,000006.png:6df86189d7009156,000007.png:66b59dbdfc04420b,000008.png:69dee959379c4fce,000009.png:4063c097bae68021,000010.png:b29fc75f0e6100f3,000011.png:871e10fa17e5d245,000012.png:872749febde0ce2f,000013.png:483f6161e65cca57,000014.png:7f001e1c86c14859,000015.png:12a51440654227cf,000016.png:2048144677bdd0f6,000017.png:02d8e55d03157a8f,000018.png:650f5011efacb99d,000019.png:05d62a3c364f952b,000020.png:75ec43e81f769726,000021.png:75ec43e81f769726,000022.png:75ec43e81f769726,000023.png:75ec43e81f769726,000024.png:75ec43e81f769726,000025.png:2e111f28ac4ee11b,000026.png:f5c3b65081b43516,000027.png:3b6401dafcbab099,000028.png:cf842098326e9e90,000029.png:5e8cd1cb3a295522,000030.png:44cad7d1974f892f,000031.png:960f27cf962a5fd4,000032.png:dfd59bdd599787a0,000033.png:2b98bea554993f40,000034.png:ea46c9731fdfa1ee,audio.wav:4c9f9b95a1208827]"),
    ("--video i420", "code=0 err=\"nle: export i420 + wav\\nnle: export i420 frames=35 64x48\\n\" out=\"{\\\"codec\\\":\\\"i420\\\",\\\"frames\\\":35,\\\"files\\\":3,\\\"bytes\\\":295809,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.i420:18c86d1a307ba907,video.json:63c99a8437c7b5d2]"),
    ("--video y4m", "code=0 err=\"nle: export y4m + wav\\nnle: export y4m frames=35 64x48\\n\" out=\"{\\\"codec\\\":\\\"y4m\\\",\\\"frames\\\":35,\\\"files\\\":3,\\\"bytes\\\":296059,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.json:56587a4b9dce3627,video.y4m:4149206639c5f233]"),
    ("--video raw", "code=0 err=\"nle: export raw + wav\\n\" out=\"{\\\"codec\\\":\\\"raw\\\",\\\"frames\\\":35,\\\"files\\\":3,\\\"bytes\\\":564609,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.json:f92969ff8188db1e,video.rgba:06dd12d03507be3d]"),
    ("--video bogus", "code=1 err=\"nle: --video bogus: one of h264|png|i420|y4m|raw\\n\" out=\"\" files=[]"),
    ("--png", "code=0 err=\"nle: export png + wav\\nnle: frame 0 64x48 <D>/000000.png\\nnle: frame 1 64x48 <D>/000001.png\\nnle: frame 2 64x48 <D>/000002.png\\nnle: frame 3 64x48 <D>/000003.png\\nnle: frame 4 64x48 <D>/000004.png\\nnle: frame 5 64x48 <D>/000005.png\\nnle: frame 6 64x48 <D>/000006.png\\nnle: frame 7 64x48 <D>/000007.png\\nnle: frame 8 64x48 <D>/000008.png\\nnle: frame 9 64x48 <D>/000009.png\\nnle: frame 10 64x48 <D>/000010.png\\nnle: frame 11 64x48 <D>/000011.png\\nnle: frame 12 64x48 <D>/000012.png\\nnle: frame 13 64x48 <D>/000013.png\\nnle: frame 14 64x48 <D>/000014.png\\nnle: frame 15 64x48 <D>/000015.png\\nnle: frame 16 64x48 <D>/000016.png\\nnle: frame 17 64x48 <D>/000017.png\\nnle: frame 18 64x48 <D>/000018.png\\nnle: frame 19 64x48 <D>/000019.png\\nnle: frame 20 64x48 <D>/000020.png\\nnle: frame 21 64x48 <D>/000021.png\\nnle: frame 22 64x48 <D>/000022.png\\nnle: frame 23 64x48 <D>/000023.png\\nnle: frame 24 64x48 <D>/000024.png\\nnle: frame 25 64x48 <D>/000025.png\\nnle: frame 26 64x48 <D>/000026.png\\nnle: frame 27 64x48 <D>/000027.png\\nnle: frame 28 64x48 <D>/000028.png\\nnle: frame 29 64x48 <D>/000029.png\\nnle: frame 30 64x48 <D>/000030.png\\nnle: frame 31 64x48 <D>/000031.png\\nnle: frame 32 64x48 <D>/000032.png\\nnle: frame 33 64x48 <D>/000033.png\\nnle: frame 34 64x48 <D>/000034.png\\nnle: export png frames=35 sizes=1\\n\" out=\"{\\\"codec\\\":\\\"png\\\",\\\"frames\\\":35,\\\"files\\\":36,\\\"bytes\\\":145891,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[000000.png:75706e064637efca,000001.png:d3b2026c8fa6f34c,000002.png:5738c5f383760d80,000003.png:4197fb1d43fe8aec,000004.png:1e2f21baad7c0089,000005.png:bdfbb5220079e9c6,000006.png:6df86189d7009156,000007.png:66b59dbdfc04420b,000008.png:69dee959379c4fce,000009.png:4063c097bae68021,000010.png:b29fc75f0e6100f3,000011.png:871e10fa17e5d245,000012.png:872749febde0ce2f,000013.png:483f6161e65cca57,000014.png:7f001e1c86c14859,000015.png:12a51440654227cf,000016.png:2048144677bdd0f6,000017.png:02d8e55d03157a8f,000018.png:650f5011efacb99d,000019.png:05d62a3c364f952b,000020.png:75ec43e81f769726,000021.png:75ec43e81f769726,000022.png:75ec43e81f769726,000023.png:75ec43e81f769726,000024.png:75ec43e81f769726,000025.png:2e111f28ac4ee11b,000026.png:f5c3b65081b43516,000027.png:3b6401dafcbab099,000028.png:cf842098326e9e90,000029.png:5e8cd1cb3a295522,000030.png:44cad7d1974f892f,000031.png:960f27cf962a5fd4,000032.png:dfd59bdd599787a0,000033.png:2b98bea554993f40,000034.png:ea46c9731fdfa1ee,audio.wav:4c9f9b95a1208827]"),
    ("--audio wav", "code=0 err=\"nle: export h264 + wav\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":138057,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:9aa5e8b6463c2b96]"),
    ("--audio aac", "code=0 err=\"nle: export h264 + aac\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":1,\\\"bytes\\\":12983,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[movie.mp4:81dbd228cfb15a03]"),
    ("--audio aac:96", "code=0 err=\"nle: export h264 + aac:96\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":1,\\\"bytes\\\":12888,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[movie.mp4:4aef69d378f4c4e0]"),
    ("--audio mp4", "code=0 err=\"nle: export h264 + mp4\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":1,\\\"bytes\\\":138935,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[movie.mp4:157687e32d1df072]"),
    ("--audio none", "code=0 err=\"nle: export h264 + none\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":1,\\\"bytes\\\":3613,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[video.mp4:9aa5e8b6463c2b96]"),
    ("--audio aac:0", "code=1 err=\"nle: --audio aac:0: one of wav|aac|mp4|none|aac:KBPS\\n\" out=\"\" files=[]"),
    ("--audio aac:+96", "code=1 err=\"nle: --audio aac:+96: one of wav|aac|mp4|none|aac:KBPS\\n\" out=\"\" files=[]"),
    ("--audio aac:", "code=1 err=\"nle: --audio aac:: one of wav|aac|mp4|none|aac:KBPS\\n\" out=\"\" files=[]"),
    ("--audio bogus", "code=1 err=\"nle: --audio bogus: one of wav|aac|mp4|none|aac:KBPS\\n\" out=\"\" files=[]"),
    ("--aac", "code=0 err=\"nle: export h264 + aac\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":1,\\\"bytes\\\":12983,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[movie.mp4:81dbd228cfb15a03]"),
    ("--audio aac:2000", "code=1 err=\"nle: --audio aac:2000: above the AAC-LC ceiling of 1138 kb/s (2 channels at 96000 Hz)\\n\" out=\"\" files=[]"),
    ("--mkv --video h264", "code=0 err=\"nle: export h264 + wav mkv\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":138532,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mkv:291604f1c5b515f4]"),
    ("--mkv --video h264 --audio aac", "code=1 err=\"nle: --mkv with aac sound: a Matroska file cannot hold AAC's start delay yet (owed MKV-AAC-PRIMING); export mp4, or the sound as wav\\n\" out=\"\" files=[]"),
    ("--mkv", "code=0 err=\"nle: export h264 + wav mkv\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":138532,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mkv:291604f1c5b515f4]"),
    ("--video h264 --qp 30", "code=0 err=\"nle: export h264 + wav qp=30\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":137736,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:1a10e568a3ba2fc0]"),
    ("--video h264 --qp x", "code=1 err=\"nle: --qp x: not a whole number within 0..=255\\n\" out=\"\" files=[]"),
    ("--video h264 --qp 300", "code=1 err=\"nle: --qp 300: not a whole number within 0..=255\\n\" out=\"\" files=[]"),
    ("--video h264 --gop 12", "code=0 err=\"nle: export h264 + wav gop=12\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":138479,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:c097a81a96f9d38e]"),
    ("--video h264 --gop x", "code=1 err=\"nle: --gop x: not a whole number within 0..=4294967295\\n\" out=\"\" files=[]"),
    ("--video h264 --bitrate 400", "code=0 err=\"nle: export h264 + wav bitrate=400\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":139115,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:da8f47da2a837cb6]"),
    ("--video h264 --bitrate 0", "code=1 err=\"nle: --bitrate 0: not a positive integer\\n\" out=\"\" files=[]"),
    ("--video h264 --bitrate x", "code=1 err=\"nle: --bitrate x: not a positive integer\\n\" out=\"\" files=[]"),
    ("--video h264 --crf 23", "code=0 err=\"nle: export h264 + wav crf=23\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":138379,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:cd956c241e22b52b]"),
    ("--video h264 --crf x", "code=1 err=\"nle: --crf x: not a whole number within 0..=255\\n\" out=\"\" files=[]"),
    ("--video h264 --bitrate 400 --crf 23", "code=1 err=\"nle: --bitrate and --crf are exclusive\\n\" out=\"\" files=[]"),
    ("--video h264 --scenecut", "code=0 err=\"nle: export h264 + wav scenecut=40\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":138056,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:0b94a9a6c289c66b]"),
    ("--video h264 --scenecut 30", "code=0 err=\"nle: export h264 + wav scenecut=30\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":138056,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:0b94a9a6c289c66b]"),
    ("--video h264 --aq", "code=0 err=\"nle: export h264 + wav aq=10\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":137897,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:daa306107d0027de]"),
    ("--video h264 --aq 5", "code=0 err=\"nle: export h264 + wav aq=5\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":137974,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:ad9c7ee2d37fd256]"),
    ("--video h264 --min-keyint 5", "code=1 err=\"nle: --min-keyint needs --scenecut\\n\" out=\"\" files=[]"),
    ("--video h264 --scenecut --min-keyint 5", "code=0 err=\"nle: export h264 + wav min-keyint=5 scenecut=40\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":138056,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:0b94a9a6c289c66b]"),
    ("--video h264 --hrd", "code=1 err=\"nle: --hrd needs --bitrate\\n\" out=\"\" files=[]"),
    ("--video h264 --bitrate 400 --hrd", "code=0 err=\"nle: export h264 + wav bitrate=400 hrd\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":180740,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:b8d4ae6560f47a72]"),
    ("--video h264 --two-pass", "code=1 err=\"nle: --two-pass needs --bitrate\\n\" out=\"\" files=[]"),
    ("--video h264 --bitrate 400 --two-pass", "code=0 err=\"nle: export h264 + wav bitrate=400 two-pass\\nnle: two-pass pass1 pictures=35 bytes=3585\\nnle: two-pass plan qcomp=0.6 cplxblur=20 qblur=0.5 qpstep=4\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":139117,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:62290ffb37541ecb]"),
    ("--video png --bitrate 400", "code=1 err=\"nle: --bitrate needs --video h264\\n\" out=\"\" files=[]"),
    ("--video png --qp 30", "code=1 err=\"nle: --qp needs --video h264\\n\" out=\"\" files=[]"),
    ("--video png --bitrate 400 --two-pass", "code=1 err=\"nle: --two-pass needs --video h264\\n\" out=\"\" files=[]"),
    ("--video h264 --qcomp 0.5", "code=1 err=\"nle: --qcomp needs --two-pass\\n\" out=\"\" files=[]"),
    ("--video h264 --bitrate 400 --two-pass --qcomp 0.5", "code=0 err=\"nle: export h264 + wav bitrate=400 two-pass\\nnle: two-pass pass1 pictures=35 bytes=3585\\nnle: two-pass plan qcomp=0.5 cplxblur=20 qblur=0.5 qpstep=4\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":139117,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:62290ffb37541ecb]"),
    ("--video h264 --qcomp 2", "code=1 err=\"nle: --qcomp 2: not a fraction within 0..=1\\n\" out=\"\" files=[]"),
    ("--video h264 --qblur 20", "code=1 err=\"nle: --qblur 20: not a number within 0..=16\\n\" out=\"\" files=[]"),
    ("--video h264 --qpstep 60", "code=1 err=\"nle: --qpstep 60: not an integer within 0..=51\\n\" out=\"\" files=[]"),
    ("--video h264 --cplxblur x", "code=1 err=\"nle: --cplxblur x: not a whole number within 0..=4294967295\\n\" out=\"\" files=[]"),
    ("--video h264 --pass2 qcomp=0.5", "code=1 err=\"nle: --pass2 needs --two-pass\\n\" out=\"\" files=[]"),
    ("--video h264 --bitrate 400 --two-pass --pass2 qcomp=0.5,qpstep=3", "code=0 err=\"nle: export h264 + wav bitrate=400 two-pass\\nnle: two-pass pass1 pictures=35 bytes=3585\\nnle: two-pass plan qcomp=0.5 cplxblur=20 qblur=0.5 qpstep=3\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":139117,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:62290ffb37541ecb]"),
    ("--video h264 --pass2 bogus=1", "code=1 err=\"nle: --pass2 unknown pass2 key bogus (qcomp|cplxblur|qblur|qpstep)\\n\" out=\"\" files=[]"),
    ("--video h264 --qp", "code=1 err=\"nle: --qp: a value is required\\n\" out=\"\" files=[]"),
    ("--preset web", "code=0 err=\"nle: export preset web: h264 + aac crf=23 aq=10 scenecut=40\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":1,\\\"bytes\\\":13026,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[movie.mp4:65e27e84de4d752c]"),
    ("--preset archive", "code=0 err=\"nle: export preset archive: png + wav\\nnle: frame 0 64x48 <D>/000000.png\\nnle: frame 1 64x48 <D>/000001.png\\nnle: frame 2 64x48 <D>/000002.png\\nnle: frame 3 64x48 <D>/000003.png\\nnle: frame 4 64x48 <D>/000004.png\\nnle: frame 5 64x48 <D>/000005.png\\nnle: frame 6 64x48 <D>/000006.png\\nnle: frame 7 64x48 <D>/000007.png\\nnle: frame 8 64x48 <D>/000008.png\\nnle: frame 9 64x48 <D>/000009.png\\nnle: frame 10 64x48 <D>/000010.png\\nnle: frame 11 64x48 <D>/000011.png\\nnle: frame 12 64x48 <D>/000012.png\\nnle: frame 13 64x48 <D>/000013.png\\nnle: frame 14 64x48 <D>/000014.png\\nnle: frame 15 64x48 <D>/000015.png\\nnle: frame 16 64x48 <D>/000016.png\\nnle: frame 17 64x48 <D>/000017.png\\nnle: frame 18 64x48 <D>/000018.png\\nnle: frame 19 64x48 <D>/000019.png\\nnle: frame 20 64x48 <D>/000020.png\\nnle: frame 21 64x48 <D>/000021.png\\nnle: frame 22 64x48 <D>/000022.png\\nnle: frame 23 64x48 <D>/000023.png\\nnle: frame 24 64x48 <D>/000024.png\\nnle: frame 25 64x48 <D>/000025.png\\nnle: frame 26 64x48 <D>/000026.png\\nnle: frame 27 64x48 <D>/000027.png\\nnle: frame 28 64x48 <D>/000028.png\\nnle: frame 29 64x48 <D>/000029.png\\nnle: frame 30 64x48 <D>/000030.png\\nnle: frame 31 64x48 <D>/000031.png\\nnle: frame 32 64x48 <D>/000032.png\\nnle: frame 33 64x48 <D>/000033.png\\nnle: frame 34 64x48 <D>/000034.png\\nnle: export png frames=35 sizes=1\\n\" out=\"{\\\"codec\\\":\\\"png\\\",\\\"frames\\\":35,\\\"files\\\":36,\\\"bytes\\\":145891,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[000000.png:75706e064637efca,000001.png:d3b2026c8fa6f34c,000002.png:5738c5f383760d80,000003.png:4197fb1d43fe8aec,000004.png:1e2f21baad7c0089,000005.png:bdfbb5220079e9c6,000006.png:6df86189d7009156,000007.png:66b59dbdfc04420b,000008.png:69dee959379c4fce,000009.png:4063c097bae68021,000010.png:b29fc75f0e6100f3,000011.png:871e10fa17e5d245,000012.png:872749febde0ce2f,000013.png:483f6161e65cca57,000014.png:7f001e1c86c14859,000015.png:12a51440654227cf,000016.png:2048144677bdd0f6,000017.png:02d8e55d03157a8f,000018.png:650f5011efacb99d,000019.png:05d62a3c364f952b,000020.png:75ec43e81f769726,000021.png:75ec43e81f769726,000022.png:75ec43e81f769726,000023.png:75ec43e81f769726,000024.png:75ec43e81f769726,000025.png:2e111f28ac4ee11b,000026.png:f5c3b65081b43516,000027.png:3b6401dafcbab099,000028.png:cf842098326e9e90,000029.png:5e8cd1cb3a295522,000030.png:44cad7d1974f892f,000031.png:960f27cf962a5fd4,000032.png:dfd59bdd599787a0,000033.png:2b98bea554993f40,000034.png:ea46c9731fdfa1ee,audio.wav:4c9f9b95a1208827]"),
    ("--preset proxy", "code=0 err=\"nle: export preset proxy: h264 + aac:64 crf=32 scale=1/2\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":1,\\\"bytes\\\":11409,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[movie.mp4:2bcdc5d46d008d55]"),
    ("--preset bogus", "code=1 err=\"nle: --preset bogus: one of web|archive|proxy\\n\" out=\"\" files=[]"),
    ("--preset", "code=1 err=\"nle: --preset: a value is required\\n\" out=\"\" files=[]"),
    ("--preset web --video png", "code=0 err=\"nle: export preset web, with png in place of its h264: png + aac\\nnle: frame 0 64x48 <D>/000000.png\\nnle: frame 1 64x48 <D>/000001.png\\nnle: frame 2 64x48 <D>/000002.png\\nnle: frame 3 64x48 <D>/000003.png\\nnle: frame 4 64x48 <D>/000004.png\\nnle: frame 5 64x48 <D>/000005.png\\nnle: frame 6 64x48 <D>/000006.png\\nnle: frame 7 64x48 <D>/000007.png\\nnle: frame 8 64x48 <D>/000008.png\\nnle: frame 9 64x48 <D>/000009.png\\nnle: frame 10 64x48 <D>/000010.png\\nnle: frame 11 64x48 <D>/000011.png\\nnle: frame 12 64x48 <D>/000012.png\\nnle: frame 13 64x48 <D>/000013.png\\nnle: frame 14 64x48 <D>/000014.png\\nnle: frame 15 64x48 <D>/000015.png\\nnle: frame 16 64x48 <D>/000016.png\\nnle: frame 17 64x48 <D>/000017.png\\nnle: frame 18 64x48 <D>/000018.png\\nnle: frame 19 64x48 <D>/000019.png\\nnle: frame 20 64x48 <D>/000020.png\\nnle: frame 21 64x48 <D>/000021.png\\nnle: frame 22 64x48 <D>/000022.png\\nnle: frame 23 64x48 <D>/000023.png\\nnle: frame 24 64x48 <D>/000024.png\\nnle: frame 25 64x48 <D>/000025.png\\nnle: frame 26 64x48 <D>/000026.png\\nnle: frame 27 64x48 <D>/000027.png\\nnle: frame 28 64x48 <D>/000028.png\\nnle: frame 29 64x48 <D>/000029.png\\nnle: frame 30 64x48 <D>/000030.png\\nnle: frame 31 64x48 <D>/000031.png\\nnle: frame 32 64x48 <D>/000032.png\\nnle: frame 33 64x48 <D>/000033.png\\nnle: frame 34 64x48 <D>/000034.png\\nnle: export png frames=35 sizes=1\\n\" out=\"{\\\"codec\\\":\\\"png\\\",\\\"frames\\\":35,\\\"files\\\":36,\\\"bytes\\\":20981,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[000000.png:75706e064637efca,000001.png:d3b2026c8fa6f34c,000002.png:5738c5f383760d80,000003.png:4197fb1d43fe8aec,000004.png:1e2f21baad7c0089,000005.png:bdfbb5220079e9c6,000006.png:6df86189d7009156,000007.png:66b59dbdfc04420b,000008.png:69dee959379c4fce,000009.png:4063c097bae68021,000010.png:b29fc75f0e6100f3,000011.png:871e10fa17e5d245,000012.png:872749febde0ce2f,000013.png:483f6161e65cca57,000014.png:7f001e1c86c14859,000015.png:12a51440654227cf,000016.png:2048144677bdd0f6,000017.png:02d8e55d03157a8f,000018.png:650f5011efacb99d,000019.png:05d62a3c364f952b,000020.png:75ec43e81f769726,000021.png:75ec43e81f769726,000022.png:75ec43e81f769726,000023.png:75ec43e81f769726,000024.png:75ec43e81f769726,000025.png:2e111f28ac4ee11b,000026.png:f5c3b65081b43516,000027.png:3b6401dafcbab099,000028.png:cf842098326e9e90,000029.png:5e8cd1cb3a295522,000030.png:44cad7d1974f892f,000031.png:960f27cf962a5fd4,000032.png:dfd59bdd599787a0,000033.png:2b98bea554993f40,000034.png:ea46c9731fdfa1ee,audio.mp4:7dc86aacdbf60926]"),
    ("--video png --preset web", "code=0 err=\"nle: export preset web (it replaces png, written before it): h264 + aac crf=23 aq=10 scenecut=40\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":1,\\\"bytes\\\":13026,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[movie.mp4:65e27e84de4d752c]"),
    ("--preset web --bitrate 400", "code=0 err=\"nle: export preset web, with bitrate 400 in place of its crf: h264 + aac bitrate=400 aq=10 scenecut=40\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":1,\\\"bytes\\\":13686,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[movie.mp4:d058a4487f09c5d3]"),
    ("--preset web --crf 20 --bitrate 800", "code=1 err=\"nle: --bitrate and --crf are exclusive\\n\" out=\"\" files=[]"),
    ("--preset proxy --scale 1", "code=0 err=\"nle: export preset proxy, with scale 1 in place of its scale: h264 + aac:64 crf=32\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":1,\\\"bytes\\\":12019,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[movie.mp4:1ee91f72849b32b3]"),
    ("--video h264 --scale 2", "code=0 err=\"nle: export h264 + wav scale=1/2\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":137353,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:bdfb1c93dc15f362]"),
    ("--video h264 --scale x", "code=1 err=\"nle: --scale x: not a whole number within 0..=4294967295\\n\" out=\"\" files=[]"),
    ("--video raw --range 0..5", "code=0 err=\"nle: export ticks 0..5\\nnle: export raw + wav\\n\" out=\"{\\\"codec\\\":\\\"raw\\\",\\\"frames\\\":5,\\\"files\\\":3,\\\"bytes\\\":80768,\\\"fnv\\\":\\\"0875352b88ba310c\\\",\\\"pcm_frames\\\":9600}\\n\" files=[audio.wav:661822bcb8786bbf,video.json:72e063a5d681d35f,video.rgba:0875352b88ba310c]"),
    ("--video raw --all", "code=0 err=\"nle: export raw + wav\\n\" out=\"{\\\"codec\\\":\\\"raw\\\",\\\"frames\\\":35,\\\"files\\\":3,\\\"bytes\\\":564609,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.json:f92969ff8188db1e,video.rgba:06dd12d03507be3d]"),
    ("--video raw --range 9..2", "code=1 err=\"nle: --range 9..2: the in mark is not before the out mark\\n\" out=\"\" files=[]"),
    ("--video h264 --bitrate 400 --pass 1 --stats <D>.stats", "code=0 err=\"nle: export h264 + wav bitrate=400 pass 1\\nnle: two-pass pass1 pictures=35 bytes=3585 stats=<D>.stats\\n\" out=\"{\\\"codec\\\":\\\"h264\\\",\\\"frames\\\":35,\\\"files\\\":2,\\\"bytes\\\":139115,\\\"fnv\\\":\\\"06dd12d03507be3d\\\",\\\"pcm_frames\\\":67200}\\n\" files=[audio.wav:4c9f9b95a1208827,video.mp4:da8f47da2a837cb6] stats:a5683f7e84a12e9a"),
    ("--video h264 --pass 3 --stats x --bitrate 40", "code=1 err=\"nle: --pass takes 1 or 2\\n\" out=\"\" files=[]"),
    ("--video h264 --stats x", "code=1 err=\"nle: --stats needs --pass 1|2\\n\" out=\"\" files=[]"),
    ("--video h264 --two-pass --pass 1 --stats x --bitrate 40", "code=1 err=\"nle: --two-pass and --pass are exclusive\\n\" out=\"\" files=[]"),
    ("--video png --pass 1 --stats x --bitrate 40", "code=1 err=\"nle: --pass needs --video h264\\n\" out=\"\" files=[]"),
    ("--bogus", "code=1 err=\"nle: --bogus: unknown flag (nle export --help lists them)\\n\" out=\"\" files=[]"),
    ("--qpp 3", "code=1 err=\"nle: --qpp: unknown flag; did you mean --qp?\\n\" out=\"\" files=[]"),
    ("NOOUT", "code=1 err=\"nle: export: --out <dir> is required\\n\" out=\"\" files=[]"),
];
