// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT-WORDS (LEDGER SR1418): the editor face's export words as they answer TODAY, pinned before the words move
//! into export_core's one table (measured on 33fc0ac51, committed alone). Each line is typed on a face over the synthetic
//! fixture (no document path); `pick <p> |` first picks a preset. Its record is the face's message and note after the
//! verb, then (when a job started) the result line up to its wall time and every file written with its FNV-1a. A record
//! that moves is a word whose answer moved: the move lists each old -> new.

use std::path::{Path, PathBuf};
use stria::nle_face::{EditorState, Face, PixelOrder, synth_fixture};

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

/// The face lines (`<D>`: the line's own output directory).
pub const LINES: &[&str] = &[
    "export <D>", "export <D> h264", "export <D> png", "export <D> i420", "export <D> y4m", "export <D> raw", "export <D> bogus", "export png", "export aac", "export",
    "export <D> wav", "export <D> aac", "export <D> aac:96", "export <D> mp4", "export <D> none", "export <D> aac:0", "export <D> aac:+96", "export <D> aac:", "export <D> aac:2000", "export <D> png bogus", "export <D> png wav extra", "export <D> h264 aac",
    "export <D> mkv", "export <D> crash-safe", "export --all <D>",
    "export <D> qp 30", "export <D> qp x", "export <D> qp 300", "export <D> gop 12", "export <D> gop x",
    "export <D> bitrate 400", "export <D> bitrate 0", "export <D> bitrate x", "export <D> crf 23", "export <D> crf x", "export <D> bitrate 400 crf 23",
    "export <D> scenecut", "export <D> scenecut 30", "export <D> aq", "export <D> aq 5",
    "export <D> min-keyint 5", "export <D> scenecut min-keyint 5", "export <D> hrd", "export <D> bitrate 400 hrd",
    "export <D> two-pass", "export <D> bitrate 400 two-pass", "export <D> png bitrate 400", "export <D> png qp 30", "export <D> png bitrate 400 two-pass",
    "export <D> qcomp 0.5", "export <D> bitrate 400 two-pass qcomp 0.5", "export <D> bitrate 400 two-pass qcomp 2", "export <D> bitrate 400 two-pass qblur 20", "export <D> bitrate 400 two-pass qpstep 60", "export <D> bitrate 400 two-pass cplxblur x", "export <D> qp",
    "export <D> --preset web", "export <D> --preset archive", "export <D> --preset proxy", "export <D> --preset bogus", "export <D> --preset", "export <D> png --preset web", "export <D> --preset web png", "export <D> --preset web bitrate 400", "export <D> --preset web scenecut",
    "pick web | export <D>", "pick web | export <D> aq", "pick web | export <D> png wav", "pick proxy | export <D> bitrate 400", "pick web | export aac", "pick web | export <D> --preset archive",
];

/// One line's record on a fresh face.
fn record(root: &Path, i: usize, line: &str) -> String {
    let d = root.join(format!("l{i}"));
    let ds = d.display().to_string();
    let (tl, src) = synth_fixture();
    let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
    let (pick, typed) = match line.split_once(" | ") {
        Some((p, t)) => (p.strip_prefix("pick ").map(str::to_string), t),
        None => (None, line),
    };
    if let Some(p) = pick {
        assert!(face.verb(&format!("preset {p}")));
        let _ = (face.notes.error.take(), face.notes.note.take());
    }
    let v = typed.replace("<D>", &ds);
    let took = face.verb(&v);
    let (err, note) = (face.notes.error.take(), face.notes.note.take());
    let n = |s: Option<String>| s.map(|s| s.replace(&ds, "<D>"));
    let mut result = None;
    if face.exporting() {
        assert!(face.wait_export(), "{line}: the job ends");
        result = face.notes.error.take().map(|l| l.rsplit_once(" in ").map_or(l.as_str(), |(a, _)| a).replace(&ds, "<D>")); // STRIAEXPORTWORDS (SR1419): the last " in " (the wall time); a choice's words may say "in place of"
    }
    format!("took={took} err={:?} note={:?} result={:?} files=[{}]", n(err), n(note), result, files(&d))
}

#[test]
fn striaexportwords_face_corpus() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("export-words-face-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let got: Vec<(String, String)> = LINES.iter().enumerate().map(|(i, l)| (l.to_string(), record(&root, i, l))).collect();
    for (l, r) in &got {
        println!("    ({l:?}, {r:?}),");
    }
    assert_eq!(got.len(), PINS.len(), "every line pinned");
    let bad: Vec<String> = got.iter().zip(PINS.iter()).filter(|((l, r), (pl, pr))| l != pl || r != pr).map(|((l, r), (_, pr))| format!("{l:?}\n  now: {r}\n  was: {pr}")).collect();
    assert!(bad.is_empty(), "{} lines moved:\n{}", bad.len(), bad.join("\n"));
}

/// Measured on 33fc0ac51 (the base), then re-pinned at SR1419 (STRIAEXPORT-WORDS: both roads on THE table); every line
/// that moved is listed old -> new in docs/dev/evidence/wave36-seat/striaexportwords/sr1419-moved-face.txt. (line, record).
const PINS: &[(&str, &str)] = &[
    ("export <D>", "took=true err=None note=Some(\"export: h264 + wav\") result=Some(\"export: 35 frames, 138057 bytes, h264 + wav\") files=[audio.wav:4c9f9b95a1208827,video.mp4:9aa5e8b6463c2b96]"),
    ("export <D> h264", "took=true err=None note=Some(\"export: h264 + wav\") result=Some(\"export: 35 frames, 138057 bytes, h264 + wav\") files=[audio.wav:4c9f9b95a1208827,video.mp4:9aa5e8b6463c2b96]"),
    ("export <D> png", "took=true err=None note=Some(\"export: png + wav\") result=Some(\"export: 35 frames, 145891 bytes, png + wav\") files=[000000.png:75706e064637efca,000001.png:d3b2026c8fa6f34c,000002.png:5738c5f383760d80,000003.png:4197fb1d43fe8aec,000004.png:1e2f21baad7c0089,000005.png:bdfbb5220079e9c6,000006.png:6df86189d7009156,000007.png:66b59dbdfc04420b,000008.png:69dee959379c4fce,000009.png:4063c097bae68021,000010.png:b29fc75f0e6100f3,000011.png:871e10fa17e5d245,000012.png:872749febde0ce2f,000013.png:483f6161e65cca57,000014.png:7f001e1c86c14859,000015.png:12a51440654227cf,000016.png:2048144677bdd0f6,000017.png:02d8e55d03157a8f,000018.png:650f5011efacb99d,000019.png:05d62a3c364f952b,000020.png:75ec43e81f769726,000021.png:75ec43e81f769726,000022.png:75ec43e81f769726,000023.png:75ec43e81f769726,000024.png:75ec43e81f769726,000025.png:2e111f28ac4ee11b,000026.png:f5c3b65081b43516,000027.png:3b6401dafcbab099,000028.png:cf842098326e9e90,000029.png:5e8cd1cb3a295522,000030.png:44cad7d1974f892f,000031.png:960f27cf962a5fd4,000032.png:dfd59bdd599787a0,000033.png:2b98bea554993f40,000034.png:ea46c9731fdfa1ee,audio.wav:4c9f9b95a1208827]"),
    ("export <D> i420", "took=true err=None note=Some(\"export: i420 + wav\") result=Some(\"export: 35 frames, 295809 bytes, i420 + wav\") files=[audio.wav:4c9f9b95a1208827,video.i420:18c86d1a307ba907,video.json:63c99a8437c7b5d2]"),
    ("export <D> y4m", "took=true err=None note=Some(\"export: y4m + wav\") result=Some(\"export: 35 frames, 296059 bytes, y4m + wav\") files=[audio.wav:4c9f9b95a1208827,video.json:56587a4b9dce3627,video.y4m:4149206639c5f233]"),
    ("export <D> raw", "took=true err=None note=Some(\"export: raw + wav\") result=Some(\"export: 35 frames, 564609 bytes, raw + wav\") files=[audio.wav:4c9f9b95a1208827,video.json:f92969ff8188db1e,video.rgba:06dd12d03507be3d]"),
    ("export <D> bogus", "took=true err=Some(\"export: unknown format bogus (h264|png|i420|y4m|raw)\") note=None result=None files=[]"),
    ("export png", "took=true err=Some(\"export: no directory (no document path)\") note=None result=None files=[]"),
    ("export aac", "took=true err=Some(\"export: no directory (no document path)\") note=None result=None files=[]"),
    ("export", "took=true err=Some(\"export: no directory (no document path)\") note=None result=None files=[]"),
    ("export <D> wav", "took=true err=None note=Some(\"export: h264 + wav\") result=Some(\"export: 35 frames, 138057 bytes, h264 + wav\") files=[audio.wav:4c9f9b95a1208827,video.mp4:9aa5e8b6463c2b96]"),
    ("export <D> aac", "took=true err=None note=Some(\"export: h264 + aac\") result=Some(\"export: 35 frames, 12983 bytes, h264 + aac\") files=[movie.mp4:81dbd228cfb15a03]"),
    ("export <D> aac:96", "took=true err=None note=Some(\"export: h264 + aac:96\") result=Some(\"export: 35 frames, 12888 bytes, h264 + aac:96\") files=[movie.mp4:4aef69d378f4c4e0]"),
    ("export <D> mp4", "took=true err=None note=Some(\"export: h264 + mp4\") result=Some(\"export: 35 frames, 138935 bytes, h264 + mp4\") files=[movie.mp4:157687e32d1df072]"),
    ("export <D> none", "took=true err=None note=Some(\"export: h264 + none\") result=Some(\"export: 35 frames, 3613 bytes, h264, no audio\") files=[video.mp4:9aa5e8b6463c2b96]"),
    ("export <D> aac:0", "took=true err=Some(\"export: aac rate \\\"0\\\": aac:KBPS takes a whole number of kb/s above 0; the words are export [--all] [<dir>] [h264|png|i420|y4m|raw] [wav|aac[:KBPS]|mp4|none] [--preset web|archive|proxy] [mkv] [crash-safe] [bitrate KBPS] [crf N] [qp N] [gop N] [scenecut [K]] [min-keyint N] [aq [K]] [bframes N] [hrd] [two-pass] [qcomp F] [cplxblur N] [qblur F] [qpstep N] [pass2 k=v,...] [scale N] [skip-space-check] [range IN..OUT]\") note=None result=None files=[]"),
    ("export <D> aac:+96", "took=true err=Some(\"export: aac rate \\\"+96\\\": aac:KBPS takes a whole number of kb/s above 0; the words are export [--all] [<dir>] [h264|png|i420|y4m|raw] [wav|aac[:KBPS]|mp4|none] [--preset web|archive|proxy] [mkv] [crash-safe] [bitrate KBPS] [crf N] [qp N] [gop N] [scenecut [K]] [min-keyint N] [aq [K]] [bframes N] [hrd] [two-pass] [qcomp F] [cplxblur N] [qblur F] [qpstep N] [pass2 k=v,...] [scale N] [skip-space-check] [range IN..OUT]\") note=None result=None files=[]"),
    ("export <D> aac:", "took=true err=Some(\"export: aac rate \\\"\\\": aac:KBPS takes a whole number of kb/s above 0; the words are export [--all] [<dir>] [h264|png|i420|y4m|raw] [wav|aac[:KBPS]|mp4|none] [--preset web|archive|proxy] [mkv] [crash-safe] [bitrate KBPS] [crf N] [qp N] [gop N] [scenecut [K]] [min-keyint N] [aq [K]] [bframes N] [hrd] [two-pass] [qcomp F] [cplxblur N] [qblur F] [qpstep N] [pass2 k=v,...] [scale N] [skip-space-check] [range IN..OUT]\") note=None result=None files=[]"),
    ("export <D> aac:2000", "took=true err=Some(\"export: aac rate \\\"2000\\\": above the AAC-LC ceiling of 1138 kb/s (2 channels at 96000 Hz); the words are export [--all] [<dir>] [h264|png|i420|y4m|raw] [wav|aac[:KBPS]|mp4|none] [--preset web|archive|proxy] [mkv] [crash-safe] [bitrate KBPS] [crf N] [qp N] [gop N] [scenecut [K]] [min-keyint N] [aq [K]] [bframes N] [hrd] [two-pass] [qcomp F] [cplxblur N] [qblur F] [qpstep N] [pass2 k=v,...] [scale N] [skip-space-check] [range IN..OUT]\") note=None result=None files=[]"),
    ("export <D> png bogus", "took=true err=Some(\"export: unknown audio bogus; the words are export [--all] [<dir>] [h264|png|i420|y4m|raw] [wav|aac[:KBPS]|mp4|none] [--preset web|archive|proxy] [mkv] [crash-safe] [bitrate KBPS] [crf N] [qp N] [gop N] [scenecut [K]] [min-keyint N] [aq [K]] [bframes N] [hrd] [two-pass] [qcomp F] [cplxblur N] [qblur F] [qpstep N] [pass2 k=v,...] [scale N] [skip-space-check] [range IN..OUT]\") note=None result=None files=[]"),
    ("export <D> png wav extra", "took=true err=Some(\"export: usage: export [--all] [<dir>] [h264|png|i420|y4m|raw] [wav|aac[:KBPS]|mp4|none] [--preset web|archive|proxy] [mkv] [crash-safe] [bitrate KBPS] [crf N] [qp N] [gop N] [scenecut [K]] [min-keyint N] [aq [K]] [bframes N] [hrd] [two-pass] [qcomp F] [cplxblur N] [qblur F] [qpstep N] [pass2 k=v,...] [scale N] [skip-space-check] [range IN..OUT]\") note=None result=None files=[]"),
    ("export <D> h264 aac", "took=true err=None note=Some(\"export: h264 + aac\") result=Some(\"export: 35 frames, 12983 bytes, h264 + aac\") files=[movie.mp4:81dbd228cfb15a03]"),
    ("export <D> mkv", "took=true err=None note=Some(\"export: h264 + wav mkv\") result=Some(\"export: 35 frames, 138532 bytes, h264 + wav mkv\") files=[audio.wav:4c9f9b95a1208827,video.mkv:291604f1c5b515f4]"),
    ("export <D> crash-safe", "took=true err=None note=Some(\"export: h264 + wav crash-safe\") result=Some(\"export: 35 frames, 138185 bytes, h264 + wav crash-safe\") files=[audio.wav:4c9f9b95a1208827,video.mp4:d8bec146c5311d47]"),
    ("export --all <D>", "took=true err=None note=Some(\"export: h264 + wav\") result=Some(\"export: 35 frames, 138057 bytes, h264 + wav\") files=[audio.wav:4c9f9b95a1208827,video.mp4:9aa5e8b6463c2b96]"),
    ("export <D> qp 30", "took=true err=None note=Some(\"export: h264 + wav qp=30\") result=Some(\"export: 35 frames, 137736 bytes, h264 + wav qp=30\") files=[audio.wav:4c9f9b95a1208827,video.mp4:1a10e568a3ba2fc0]"),
    ("export <D> qp x", "took=true err=Some(\"export: qp x: not a whole number within 0..=255\") note=None result=None files=[]"),
    ("export <D> qp 300", "took=true err=Some(\"export: qp 300: not a whole number within 0..=255\") note=None result=None files=[]"),
    ("export <D> gop 12", "took=true err=None note=Some(\"export: h264 + wav gop=12\") result=Some(\"export: 35 frames, 138479 bytes, h264 + wav gop=12\") files=[audio.wav:4c9f9b95a1208827,video.mp4:c097a81a96f9d38e]"),
    ("export <D> gop x", "took=true err=Some(\"export: gop x: not a whole number within 0..=4294967295\") note=None result=None files=[]"),
    ("export <D> bitrate 400", "took=true err=None note=Some(\"export: h264 + wav bitrate=400\") result=Some(\"export: 35 frames, 139115 bytes, h264 + wav bitrate=400\") files=[audio.wav:4c9f9b95a1208827,video.mp4:da8f47da2a837cb6]"),
    ("export <D> bitrate 0", "took=true err=Some(\"export: bitrate 0: not a positive integer\") note=None result=None files=[]"),
    ("export <D> bitrate x", "took=true err=Some(\"export: bitrate x: not a positive integer\") note=None result=None files=[]"),
    ("export <D> crf 23", "took=true err=None note=Some(\"export: h264 + wav crf=23\") result=Some(\"export: 35 frames, 138379 bytes, h264 + wav crf=23\") files=[audio.wav:4c9f9b95a1208827,video.mp4:cd956c241e22b52b]"),
    ("export <D> crf x", "took=true err=Some(\"export: crf x: not a whole number within 0..=255\") note=None result=None files=[]"),
    ("export <D> bitrate 400 crf 23", "took=true err=Some(\"export: bitrate and crf are exclusive\") note=None result=None files=[]"),
    ("export <D> scenecut", "took=true err=None note=Some(\"export: h264 + wav scenecut=40\") result=Some(\"export: 35 frames, 138056 bytes, h264 + wav scenecut=40\") files=[audio.wav:4c9f9b95a1208827,video.mp4:0b94a9a6c289c66b]"),
    ("export <D> scenecut 30", "took=true err=None note=Some(\"export: h264 + wav scenecut=30\") result=Some(\"export: 35 frames, 138056 bytes, h264 + wav scenecut=30\") files=[audio.wav:4c9f9b95a1208827,video.mp4:0b94a9a6c289c66b]"),
    ("export <D> aq", "took=true err=None note=Some(\"export: h264 + wav aq=10\") result=Some(\"export: 35 frames, 137897 bytes, h264 + wav aq=10\") files=[audio.wav:4c9f9b95a1208827,video.mp4:daa306107d0027de]"),
    ("export <D> aq 5", "took=true err=None note=Some(\"export: h264 + wav aq=5\") result=Some(\"export: 35 frames, 137974 bytes, h264 + wav aq=5\") files=[audio.wav:4c9f9b95a1208827,video.mp4:ad9c7ee2d37fd256]"),
    ("export <D> min-keyint 5", "took=true err=Some(\"export: min-keyint needs scenecut\") note=None result=None files=[]"),
    ("export <D> scenecut min-keyint 5", "took=true err=None note=Some(\"export: h264 + wav min-keyint=5 scenecut=40\") result=Some(\"export: 35 frames, 138056 bytes, h264 + wav min-keyint=5 scenecut=40\") files=[audio.wav:4c9f9b95a1208827,video.mp4:0b94a9a6c289c66b]"),
    ("export <D> hrd", "took=true err=Some(\"export: hrd needs bitrate\") note=None result=None files=[]"),
    ("export <D> bitrate 400 hrd", "took=true err=None note=Some(\"export: h264 + wav bitrate=400 hrd\") result=Some(\"export: 35 frames, 180740 bytes, h264 + wav bitrate=400 hrd\") files=[audio.wav:4c9f9b95a1208827,video.mp4:b8d4ae6560f47a72]"),
    ("export <D> two-pass", "took=true err=Some(\"export: two-pass needs bitrate\") note=None result=None files=[]"),
    ("export <D> bitrate 400 two-pass", "took=true err=None note=Some(\"export: h264 + wav bitrate=400 two-pass\") result=Some(\"export: 35 frames, 139117 bytes, h264 + wav bitrate=400 two-pass\") files=[audio.wav:4c9f9b95a1208827,video.mp4:62290ffb37541ecb]"),
    ("export <D> png bitrate 400", "took=true err=Some(\"export: bitrate needs h264\") note=None result=None files=[]"),
    ("export <D> png qp 30", "took=true err=Some(\"export: qp needs h264\") note=None result=None files=[]"),
    ("export <D> png bitrate 400 two-pass", "took=true err=Some(\"export: two-pass needs h264\") note=None result=None files=[]"),
    ("export <D> qcomp 0.5", "took=true err=Some(\"export: qcomp needs two-pass\") note=None result=None files=[]"),
    ("export <D> bitrate 400 two-pass qcomp 0.5", "took=true err=None note=Some(\"export: h264 + wav bitrate=400 two-pass\") result=Some(\"export: 35 frames, 139117 bytes, h264 + wav bitrate=400 two-pass\") files=[audio.wav:4c9f9b95a1208827,video.mp4:62290ffb37541ecb]"),
    ("export <D> bitrate 400 two-pass qcomp 2", "took=true err=Some(\"export: qcomp 2: not a fraction within 0..=1\") note=None result=None files=[]"),
    ("export <D> bitrate 400 two-pass qblur 20", "took=true err=Some(\"export: qblur 20: not a number within 0..=16\") note=None result=None files=[]"),
    ("export <D> bitrate 400 two-pass qpstep 60", "took=true err=Some(\"export: qpstep 60: not an integer within 0..=51\") note=None result=None files=[]"),
    ("export <D> bitrate 400 two-pass cplxblur x", "took=true err=Some(\"export: cplxblur x: not a whole number within 0..=4294967295\") note=None result=None files=[]"),
    ("export <D> qp", "took=true err=Some(\"export: qp: a value is required\") note=None result=None files=[]"),
    ("export <D> --preset web", "took=true err=None note=Some(\"export: preset web: h264 + aac crf=23 aq=10 scenecut=40\") result=Some(\"export: 35 frames, 13026 bytes, preset web: h264 + aac crf=23 aq=10 scenecut=40\") files=[movie.mp4:65e27e84de4d752c]"),
    ("export <D> --preset archive", "took=true err=None note=Some(\"export: preset archive: png + wav\") result=Some(\"export: 35 frames, 145891 bytes, preset archive: png + wav\") files=[000000.png:75706e064637efca,000001.png:d3b2026c8fa6f34c,000002.png:5738c5f383760d80,000003.png:4197fb1d43fe8aec,000004.png:1e2f21baad7c0089,000005.png:bdfbb5220079e9c6,000006.png:6df86189d7009156,000007.png:66b59dbdfc04420b,000008.png:69dee959379c4fce,000009.png:4063c097bae68021,000010.png:b29fc75f0e6100f3,000011.png:871e10fa17e5d245,000012.png:872749febde0ce2f,000013.png:483f6161e65cca57,000014.png:7f001e1c86c14859,000015.png:12a51440654227cf,000016.png:2048144677bdd0f6,000017.png:02d8e55d03157a8f,000018.png:650f5011efacb99d,000019.png:05d62a3c364f952b,000020.png:75ec43e81f769726,000021.png:75ec43e81f769726,000022.png:75ec43e81f769726,000023.png:75ec43e81f769726,000024.png:75ec43e81f769726,000025.png:2e111f28ac4ee11b,000026.png:f5c3b65081b43516,000027.png:3b6401dafcbab099,000028.png:cf842098326e9e90,000029.png:5e8cd1cb3a295522,000030.png:44cad7d1974f892f,000031.png:960f27cf962a5fd4,000032.png:dfd59bdd599787a0,000033.png:2b98bea554993f40,000034.png:ea46c9731fdfa1ee,audio.wav:4c9f9b95a1208827]"),
    ("export <D> --preset proxy", "took=true err=None note=Some(\"export: preset proxy: h264 + aac:64 crf=32 scale=1/2\") result=Some(\"export: 35 frames, 11409 bytes, preset proxy: h264 + aac:64 crf=32 scale=1/2\") files=[movie.mp4:2bcdc5d46d008d55]"),
    ("export <D> --preset bogus", "took=true err=Some(\"export: --preset bogus: one of web|archive|proxy\") note=None result=None files=[]"),
    ("export <D> --preset", "took=true err=Some(\"export: --preset: a value is required\") note=None result=None files=[]"),
    ("export <D> png --preset web", "took=true err=None note=Some(\"export: preset web (it replaces png, written before it): h264 + aac crf=23 aq=10 scenecut=40\") result=Some(\"export: 35 frames, 13026 bytes, preset web (it replaces png, written before it): h264 + aac crf=23 aq=10 scenecut=40\") files=[movie.mp4:65e27e84de4d752c]"),
    ("export <D> --preset web png", "took=true err=None note=Some(\"export: preset web, with png in place of its h264: png + aac\") result=Some(\"export: 35 frames, 20981 bytes, preset web, with png in place of its h264: png + aac\") files=[000000.png:75706e064637efca,000001.png:d3b2026c8fa6f34c,000002.png:5738c5f383760d80,000003.png:4197fb1d43fe8aec,000004.png:1e2f21baad7c0089,000005.png:bdfbb5220079e9c6,000006.png:6df86189d7009156,000007.png:66b59dbdfc04420b,000008.png:69dee959379c4fce,000009.png:4063c097bae68021,000010.png:b29fc75f0e6100f3,000011.png:871e10fa17e5d245,000012.png:872749febde0ce2f,000013.png:483f6161e65cca57,000014.png:7f001e1c86c14859,000015.png:12a51440654227cf,000016.png:2048144677bdd0f6,000017.png:02d8e55d03157a8f,000018.png:650f5011efacb99d,000019.png:05d62a3c364f952b,000020.png:75ec43e81f769726,000021.png:75ec43e81f769726,000022.png:75ec43e81f769726,000023.png:75ec43e81f769726,000024.png:75ec43e81f769726,000025.png:2e111f28ac4ee11b,000026.png:f5c3b65081b43516,000027.png:3b6401dafcbab099,000028.png:cf842098326e9e90,000029.png:5e8cd1cb3a295522,000030.png:44cad7d1974f892f,000031.png:960f27cf962a5fd4,000032.png:dfd59bdd599787a0,000033.png:2b98bea554993f40,000034.png:ea46c9731fdfa1ee,audio.mp4:7dc86aacdbf60926]"),
    ("export <D> --preset web bitrate 400", "took=true err=None note=Some(\"export: preset web, with bitrate 400 in place of its crf: h264 + aac bitrate=400 aq=10 scenecut=40\") result=Some(\"export: 35 frames, 13686 bytes, preset web, with bitrate 400 in place of its crf: h264 + aac bitrate=400 aq=10 scenecut=40\") files=[movie.mp4:d058a4487f09c5d3]"),
    ("export <D> --preset web scenecut", "took=true err=None note=Some(\"export: preset web, with scenecut in place of its scenecut: h264 + aac crf=23 aq=10 scenecut=40\") result=Some(\"export: 35 frames, 13026 bytes, preset web, with scenecut in place of its scenecut: h264 + aac crf=23 aq=10 scenecut=40\") files=[movie.mp4:65e27e84de4d752c]"),
    ("pick web | export <D>", "took=true err=None note=Some(\"export: preset web: h264 + aac crf=23 aq=10 scenecut=40\") result=Some(\"export: 35 frames, 13026 bytes, preset web: h264 + aac crf=23 aq=10 scenecut=40\") files=[movie.mp4:65e27e84de4d752c]"),
    ("pick web | export <D> aq", "took=true err=None note=Some(\"export: h264 + wav aq=10\") result=Some(\"export: 35 frames, 137897 bytes, h264 + wav aq=10\") files=[audio.wav:4c9f9b95a1208827,video.mp4:daa306107d0027de]"),
    ("pick web | export <D> png wav", "took=true err=None note=Some(\"export: png + wav\") result=Some(\"export: 35 frames, 145891 bytes, png + wav\") files=[000000.png:75706e064637efca,000001.png:d3b2026c8fa6f34c,000002.png:5738c5f383760d80,000003.png:4197fb1d43fe8aec,000004.png:1e2f21baad7c0089,000005.png:bdfbb5220079e9c6,000006.png:6df86189d7009156,000007.png:66b59dbdfc04420b,000008.png:69dee959379c4fce,000009.png:4063c097bae68021,000010.png:b29fc75f0e6100f3,000011.png:871e10fa17e5d245,000012.png:872749febde0ce2f,000013.png:483f6161e65cca57,000014.png:7f001e1c86c14859,000015.png:12a51440654227cf,000016.png:2048144677bdd0f6,000017.png:02d8e55d03157a8f,000018.png:650f5011efacb99d,000019.png:05d62a3c364f952b,000020.png:75ec43e81f769726,000021.png:75ec43e81f769726,000022.png:75ec43e81f769726,000023.png:75ec43e81f769726,000024.png:75ec43e81f769726,000025.png:2e111f28ac4ee11b,000026.png:f5c3b65081b43516,000027.png:3b6401dafcbab099,000028.png:cf842098326e9e90,000029.png:5e8cd1cb3a295522,000030.png:44cad7d1974f892f,000031.png:960f27cf962a5fd4,000032.png:dfd59bdd599787a0,000033.png:2b98bea554993f40,000034.png:ea46c9731fdfa1ee,audio.wav:4c9f9b95a1208827]"),
    ("pick proxy | export <D> bitrate 400", "took=true err=None note=Some(\"export: h264 + wav bitrate=400\") result=Some(\"export: 35 frames, 139115 bytes, h264 + wav bitrate=400\") files=[audio.wav:4c9f9b95a1208827,video.mp4:da8f47da2a837cb6]"),
    ("pick web | export aac", "took=true err=Some(\"export: no directory (no document path)\") note=None result=None files=[]"),
    ("pick web | export <D> --preset archive", "took=true err=None note=Some(\"export: preset archive: png + wav\") result=Some(\"export: 35 frames, 145891 bytes, preset archive: png + wav\") files=[000000.png:75706e064637efca,000001.png:d3b2026c8fa6f34c,000002.png:5738c5f383760d80,000003.png:4197fb1d43fe8aec,000004.png:1e2f21baad7c0089,000005.png:bdfbb5220079e9c6,000006.png:6df86189d7009156,000007.png:66b59dbdfc04420b,000008.png:69dee959379c4fce,000009.png:4063c097bae68021,000010.png:b29fc75f0e6100f3,000011.png:871e10fa17e5d245,000012.png:872749febde0ce2f,000013.png:483f6161e65cca57,000014.png:7f001e1c86c14859,000015.png:12a51440654227cf,000016.png:2048144677bdd0f6,000017.png:02d8e55d03157a8f,000018.png:650f5011efacb99d,000019.png:05d62a3c364f952b,000020.png:75ec43e81f769726,000021.png:75ec43e81f769726,000022.png:75ec43e81f769726,000023.png:75ec43e81f769726,000024.png:75ec43e81f769726,000025.png:2e111f28ac4ee11b,000026.png:f5c3b65081b43516,000027.png:3b6401dafcbab099,000028.png:cf842098326e9e90,000029.png:5e8cd1cb3a295522,000030.png:44cad7d1974f892f,000031.png:960f27cf962a5fd4,000032.png:dfd59bdd599787a0,000033.png:2b98bea554993f40,000034.png:ea46c9731fdfa1ee,audio.wav:4c9f9b95a1208827]"),
];
