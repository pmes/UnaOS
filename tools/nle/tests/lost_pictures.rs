// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SR10964: what `nle` prints of a film whose 14th picture is torn, and of the whole one: words on stderr, a count in the JSON line.

use std::process::Command;

#[path = "../../../handlers/stria/tests/common/hevc_film.rs"]
mod hevc_film;

#[test]
fn a_run_that_met_a_loss_says_so_in_words_and_in_its_json() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("nle-lost-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let at = |name: &str| dir.join(name).to_str().unwrap().to_string();
    for torn in [99, 13] {
        std::fs::write(at("film.mp4"), hevc_film::film(30, &|k| k == torn)).unwrap();
        for (verb, more) in [("render", vec![]), ("export", vec!["--video", "raw", "--audio", "wav"])] {
            let (film, out) = (at("film.mp4"), at(verb));
            let mut args = vec![verb, film.as_str(), "--out", out.as_str()];
            args.extend(more);
            let o = Command::new(env!("CARGO_BIN_EXE_nle")).args(&args).output().unwrap();
            let (json, said) = (String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap());
            assert_eq!(o.status.code(), Some(0), "{said}");
            let words = format!("nle: {verb}; 7 frames stand for lost pictures of the film\n");
            assert_eq!((json.ends_with(",\"lost\":7}\n"), said.contains(&words)), (torn == 13, torn == 13), "{verb} {torn}: {json}{said}");
            assert_eq!((json.contains("lost"), said.contains("lost")), (torn == 13, torn == 13), "{verb} {torn}: {json}{said}");
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
