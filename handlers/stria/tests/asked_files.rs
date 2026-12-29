// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! STRIA-ASKED-FILES (LEDGER SR2018): what the media bus opens. A text is a file's name to Stria only as `file://` and a whole path,
//! which is how the programs that open the person's files say it (matrix `open_with`, Aether's fetched films); a `mediasource:` key
//! names a journal in the one folder the program around the browser gave. All else is refused in words, whoever asks. This is the
//! second wall: the first is Aether's (`media/mod.rs` `for_player`).

use bandy::{SMessage, Synapse};
use gneiss_pal::dsp::demux::build::{self, MkvOptions};
use std::time::{Duration, Instant};
use gneiss_pal::dsp::demux::fragment::Op;
use stria::media_bus::{local_path, MediaService};
use stria::media_source::MediaSourceFeed;

/// Asks for `url` by `poster` or play, and gives the first answer.
fn answer(url: &str, poster: bool) -> String {
    let bus = Synapse::new();
    let mut rx = bus.subscribe();
    let _svc = MediaService::spawn(bus.clone(), 120, false);
    bus.fire(if poster { SMessage::MediaPoster { url: url.into() } } else { SMessage::PlayMedia { url: url.into(), title: String::new(), mime: String::new() } });
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        match rx.try_recv() {
            Ok(SMessage::MediaOpened { .. }) => return "opened".into(),
            Ok(SMessage::MediaError { error, .. }) => return error,
            Ok(_) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    "no answer".into()
}

#[test]
fn what_is_no_file_address_is_refused_in_words() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("asked_files");
    let (mse, beside) = (dir.join("mse"), dir.join("mse-beside"));
    std::fs::create_dir_all(&mse).unwrap();
    std::fs::create_dir_all(&beside).unwrap();
    let film = build::mkv(&[build::test_pattern_track(1, 160, 120, 25, 5, 5)], &MkvOptions::default());
    for f in [dir.join("film.webm"), mse.join("film.webm"), beside.join("1.umse")] {
        std::fs::write(f, &film).unwrap();
    }
    stria::media_source::journals_in(&mse);
    let (d, m) = (dir.display(), mse.display());
    // The person's own road, as Matrix says it and as Aether says a film it fetched.
    // What it names is the person's own choice: `..` and links in it are followed.
    #[cfg(unix)]
    for (to, at) in [(dir.join("film.webm"), mse.join("link.umse")), (dir.join("film.webm"), beside.join("link.webm")), (dir.clone(), mse.join("out"))] {
        let _ = std::os::unix::fs::symlink(to, at);
    }
    for poster in [false, true] {
        for own in ["film.webm", "mse/../film.webm", "mse-beside/link.webm", "mse/out/film.webm"] {
            assert_eq!(answer(&format!("file://{d}/{own}"), poster), "opened", "{own}");
        }
    }
    for url in [
        format!("{d}/film.webm"),
        format!("/{d}/film.webm"),
        "Cargo.toml".into(),
        String::new(),
        "file://".into(),
        "file://Cargo.toml".into(),
        format!("mediasource:{m}/link.umse"),
        format!("mediasource:{m}/out/film.webm"),
        format!("mediasource:{m}/sub/1.umse"),
        format!("file:{d}/film.webm"),
        format!("https://h{d}/film.webm"),
        "data:audio/wav;base64,UklGRg==".into(),
        // Journals out of the folder, by every way out of it.
        format!("mediasource:{d}/film.webm"),
        format!("mediasource:file://{d}/film.webm"),
        format!("mediasource:{m}/../film.webm"),
        format!("mediasource:{m}/../mse-beside/1.umse"),
        format!("mediasource:{m}/.."),
        format!("mediasource:{m}"),
        "mediasource:".into(),
        "mediasource:Cargo.toml".into(),
        "mediasource:/etc/passwd".into(),
        "mediasource:/none".into(),
    ] {
        for poster in [false, true] {
            assert_eq!(answer(&url, poster), "only local files (file://) are opened by Stria", "{url}");
        }
    }
    // A journal that is one is read; one that a link took the place of meanwhile is not.
    let mut record = Vec::new();
    Op::AddSourceBuffer { mime: "video/mp4".into() }.encode(&mut record);
    std::fs::write(mse.join("2.umse"), &record).unwrap();
    std::fs::write(mse.join("3.umse"), "").unwrap();
    let feed = |name: &str| MediaSourceFeed::for_url(&format!("mediasource:{m}/{name}")).unwrap();
    let mut late = feed("3.umse");
    #[cfg(unix)]
    {
        std::fs::remove_file(mse.join("3.umse")).unwrap();
        std::os::unix::fs::symlink(mse.join("2.umse"), mse.join("3.umse")).unwrap();
    }
    assert_eq!([feed("2.umse").poll(), late.poll()], [true, false]);
    let _ = std::fs::remove_file(mse.join("3.umse"));
    assert_eq!(local_path("file:///a b/%20.webm").as_deref(), Some(std::path::Path::new("/a b/%20.webm")));
}

