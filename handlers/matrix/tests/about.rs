// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-CARD-MEDIA (LEDGER SR1922): the host's reading of what a film or a sound says of itself, over real files and the real service; a slow file, a
//! broken one, and what is no file.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use matrix::thumbs::{Config, ThumbClient, metered};
use thumb_core::{Caps, Kind, ReadAt, ReadFault};
use usage_core::About;
use usage_core::card::{Ask, Preview, PreviewKind, Previews};

const LONG: Duration = Duration::from_secs(60);

#[path = "../../../unaos/libs/test_fetch.rs"]
mod test_fetch;

/// audio_core's own tests fetch these; without them the test is NOT RUN by name (SR10581).
fn sounds_are_here() -> bool {
    let missing = ["lossy/chromium-bear-audio-10s-CBR-has-TOC.mp3", "gen/f32-stereo-44100.wav"].into_iter().find(|f| !std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../unaos/libs/media/audio_core/tests/vectors").join(f).is_file());
    if let Some(f) = missing {
        test_fetch::skipped(&format!("audio_core's vector {f} is not here"));
    }
    missing.is_none()
}

fn vector(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../unaos/libs/media").join(rel)
}
fn ask(path: &str, kind: PreviewKind) -> Ask {
    Ask { path: path.into(), kind, max_w: 160, max_h: 120, max_bytes: 2048, max_lines: 6 }
}
fn until(c: &mut ThumbClient, a: &Ask) -> About {
    let t = Instant::now();
    loop {
        if let Some(is) = c.about(a) {
            return is;
        }
        assert!(t.elapsed() < LONG, "{}", a.path);
        assert!(!c.idle(), "a card that waits keeps its window awake");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn about_over_real_files() {
    if !sounds_are_here() {
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let at = |n: &str| t.path().join(n);
    std::fs::copy(vector("demux_core/tests/data/wpt/vp9.mp4"), at("film.mp4")).unwrap();
    std::fs::copy(vector("audio_core/tests/vectors/lossy/chromium-bear-audio-10s-CBR-has-TOC.mp3"), at("song.mp3")).unwrap();
    std::fs::write(at("broken.mp4"), b"\0\0\0\x18ftypisom not a film").unwrap();
    std::fs::write(at("empty.mp3"), b"").unwrap();
    std::os::unix::fs::symlink(at("song.mp3"), at("link.mp3")).unwrap();
    rustix::fs::mkfifoat(rustix::fs::CWD, at("pipe.mp3"), rustix::fs::Mode::RWXU).unwrap();
    let mut c = ThumbClient::new(t.path().to_path_buf(), Config::default());
    assert_eq!(until(&mut c, &ask("/film.mp4", PreviewKind::Film)).picture.as_deref(), Some("vp9"));
    let song = until(&mut c, &ask("/song.mp3", PreviewKind::Sound));
    assert_eq!((song.sound.as_deref(), song.rate, song.channels), (Some("mp3"), 44_100, 2));
    // Broken, empty, a link, a pipe nobody writes to, nothing at all: said to say nothing, and soon.
    for (n, k) in [("/broken.mp4", PreviewKind::Film), ("/empty.mp3", PreviewKind::Sound), ("/link.mp3", PreviewKind::Sound), ("/pipe.mp3", PreviewKind::Sound), ("/gone.mp3", PreviewKind::Sound)] {
        assert_eq!(until(&mut c, &ask(n, k)), About::default(), "{n}");
    }
    // What it said is not kept: another file at the same path is read anew.
    std::fs::copy(vector("audio_core/tests/vectors/gen/f32-stereo-44100.wav"), at("song.mp3")).unwrap();
    assert_eq!(until(&mut c, &ask("/song.mp3", PreviewKind::Sound)).sound.as_deref(), Some("pcm-float"));
    // Two windows with a card each, both asking all the time: both are answered; a great many asked for and left: the last is.
    let mut d = c.service().client(t.path().to_path_buf());
    let (a, b) = (ask("/song.mp3", PreviewKind::Sound), ask("/film.mp4", PreviewKind::Film));
    let (mut x, mut y, began) = (None, None, Instant::now());
    while (x.is_none() || y.is_none()) && began.elapsed() < LONG {
        x = x.or_else(|| c.about(&a));
        y = y.or_else(|| d.about(&b));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(x.is_some() && y.is_some());
    for i in 0..500 {
        c.about(&ask(&format!("/none{i}.mp3"), PreviewKind::Sound));
    }
    assert_eq!(until(&mut c, &b).picture.as_deref(), Some("vp9"));
    // The picture beside it is asked for as ever.
    let began = Instant::now();
    while c.preview(&a) == Preview::Pending && began.elapsed() < LONG {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(c.preview(&a), Preview::Strip { .. } | Preview::Length(_)));
}

/// A disk that takes a fifth of a second for each read: the reading ends when its time is spent, and says nothing.
#[test]
fn about_a_slow_file_says_nothing_and_ends() {
    if !sounds_are_here() {
        return;
    }
    struct Slow(Vec<u8>);
    impl ReadAt for Slow {
        fn len(&self) -> u64 {
            self.0.len() as u64
        }
        fn read_at(&self, o: u64, b: &mut [u8]) -> Result<usize, ReadFault> {
            std::thread::sleep(Duration::from_millis(200));
            // As a slow disk does: a little at a time.
            let n = b.len().min(512);
            self.0.read_at(o, &mut b[..n])
        }
    }
    let film = std::fs::read(vector("audio_core/tests/vectors/lossy/chromium-bear-audio-10s-CBR-has-TOC.mp3")).unwrap();
    let flag = Arc::new(AtomicBool::new(false));
    let t = Instant::now();
    let src = metered(Arc::new(Slow(film)), flag.clone(), Duration::from_secs(1));
    let a = thumb_core::about::about(Kind::Sound, src.clone(), &Caps::HOST, &flag);
    assert_eq!(a, thumb_core::about::About::default());
    assert!(src.fired() && t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
}

/// The file window itself, by keys alone: the card in the list, of a file saved over since, by size and in the Trash.
#[test]
fn about_in_the_window_by_keys_alone() {
    if !sounds_are_here() {
        return;
    }
    use bandy::SMessage;
    use matrix::face::FinderFace;
    let t = tempfile::tempdir().unwrap();
    let at = |n: &str| t.path().join(n);
    std::fs::copy(vector("demux_core/tests/data/wpt/vp9.mp4"), at("a film.mp4")).unwrap();
    std::fs::copy(vector("audio_core/tests/vectors/lossy/chromium-bear-audio-10s-CBR-has-TOC.mp3"), at("song.mp3")).unwrap();
    let mut f = FinderFace::open(t.path().to_path_buf(), usage_core::Config { now: 2_000_000_000, old_days: None, old_min_blocks: 0, whole_volume: false }, 900, 600).unwrap();
    f.trash_in(Box::new(matrix::bin::HostTrash::new(t.path().to_path_buf(), Some(t.path().to_path_buf()))));
    let key = |f: &mut FinderFace, k: &str| f.on(&SMessage::BrowserKey(k.into()));
    let until = |f: &mut FinderFace, what: &str, is: &dyn Fn(&FinderFace) -> Option<About>, picture: Option<&str>, sound: Option<&str>| {
        let began = Instant::now();
        while is(f).is_none_or(|a| (a.picture.as_deref(), a.sound.as_deref()) != (picture, sound)) {
            assert!(began.elapsed() < LONG, "{what}: {:?}", is(f));
            f.frame();
            std::thread::sleep(Duration::from_millis(3));
        }
    };
    let list = |f: &FinderFace| f.window.list().card().map(|c| c.about.clone());
    key(&mut f, "Down");
    until(&mut f, "the film", &list, Some("vp9"), None);
    key(&mut f, "Down");
    until(&mut f, "the song", &list, None, Some("mp3"));
    std::fs::copy(vector("audio_core/tests/vectors/gen/f32-stereo-44100.wav"), at("song.mp3")).unwrap();
    until(&mut f, "what the song is now", &list, None, Some("pcm-float"));
    key(&mut f, "u");
    let began = Instant::now();
    while f.window.by_size().is_none() {
        f.frame();
        assert!(began.elapsed() < LONG);
    }
    ["Home", "i"].into_iter().for_each(|k| key(&mut f, k));
    // The largest is first there: the song.
    until(&mut f, "by size", &|f| f.window.by_size()?.card.as_ref().map(|c| c.about.clone()), None, Some("pcm-float"));
    ["u", "Home", "Delete", "t", "Home"].into_iter().for_each(|k| key(&mut f, k));
    until(&mut f, "in the Trash", &|f| f.window.place()?.pane().card().map(|c| c.about.clone()), Some("vp9"), None);
}
