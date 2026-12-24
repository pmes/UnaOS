// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-CARD-MEDIA (LEDGER SR1922; R144 "something pop up to give user context"): the words of a film's and a sound's card, on the lines it has; a
//! title that means harm.

use std::time::Instant;

use usage_core::about::{About, TITLE_CHARS, title};
use usage_core::card::{self, Ask, Content, Open, Preview, Previews, kind_of};
use usage_core::face::Text;
use usage_core::treemap::Rect;
use usage_core::{NodeKind, words};

fn it(picture: &str, sound: &str, rate: u32, channels: u16, title: &str) -> About {
    let s = |s: &str| (!s.is_empty()).then(|| s.to_string());
    About { picture: s(picture), sound: s(sound), rate, channels, title: s(title) }
}

struct Said(Vec<String>);
impl Text for Said {
    fn text(&mut self, _: &mut [u8], _: u32, _: u32, s: &str, _: i32, _: i32, _: [u8; 4], _: (i32, i32)) {
        self.0.push(s.into());
    }
}
struct Hook {
    is: Preview,
    about: Option<About>,
    asked: Vec<String>,
}
impl Previews for Hook {
    fn preview(&mut self, _: &Ask) -> Preview {
        self.is.clone()
    }
    fn about(&mut self, a: &Ask) -> Option<About> {
        self.asked.push(a.path.clone());
        self.about.clone()
    }
}
fn open(name: &str) -> Open<usize> {
    let c = Content { title: name.into(), facts: vec![words::kind_line(name, NodeKind::File), "In Music".into()], kind: kind_of(name), path: Some(name.into()) };
    Open::new(0, c, 400, (0, 0), Rect::new(0, 0, 9, 9), Rect::new(0, 0, 900, 600), false)
}
fn lines(c: &Open<usize>) -> Vec<String> {
    let mut t = Said(vec![]);
    c.paint(false, Some(&mut t));
    t.0
}

#[test]
fn about_the_words_on_the_lines_there_are() {
    let len = 201_000_000_000;
    let song = || Hook { is: Preview::Strip { peaks: vec![9; 40], length_ns: len }, about: None, asked: vec![] };
    let mut c = open("song.mp3");
    let (mut h, rect) = (song(), c.rect);
    assert_eq!(lines(&c), ["song.mp3", "Sound (MP3)", "In Music", "Length \u{2026}"]);
    // The strip and the length are there before the file has said anything of itself.
    assert!(c.poll(&mut h));
    assert_eq!(lines(&c), ["song.mp3", "Sound (MP3)", "In Music", "Length 3:21"]);
    assert!(!c.poll(&mut h), "nothing new");
    h.about = Some(it("", "mp3", 44_100, 2, "Blue in Green"));
    assert!(c.poll(&mut h));
    assert_eq!(lines(&c), ["song.mp3", "Sound (MP3), \u{201c}Blue in Green\u{201d}", "In Music", "Length 3:21 \u{b7} MP3, 44.1 kHz, stereo"]);
    assert_eq!((c.rect, c.layout.h), (rect, rect.h), "where it was, as large as it was");
    // All was said: it is not asked again.
    let n = h.asked.len();
    assert!(!c.poll(&mut h) && h.asked.len() == n);
    // A film: both codecs, and no rate; one whose length is not known, one that says nothing.
    let mut film = |about: About, is: Preview| {
        let mut c = open("film.mkv");
        c.poll(&mut Hook { is, about: Some(about), asked: vec![] });
        lines(&c)[3..].to_vec()
    };
    assert_eq!(film(it("avc", "aac", 48_000, 6, ""), Preview::Length(len)), ["Length 3:21 \u{b7} H.264, AAC"]);
    assert_eq!(film(it("hevc", "", 0, 0, ""), Preview::None), ["HEVC"]);
    assert_eq!(film(About::default(), Preview::None), Vec::<String>::new());
    assert_eq!(film(About::default(), Preview::Length(len)), ["Length 3:21"]);
    // A picture and a text are not asked.
    let mut h = song();
    open("a.png").poll(&mut h);
    open("a.txt").poll(&mut h);
    assert!(h.asked.is_empty());
    // A face that says nothing of this is asked for nothing: its card is as it was.
    struct Old;
    impl Previews for Old {
        fn preview(&mut self, _: &Ask) -> Preview {
            Preview::Pending
        }
    }
    let mut c = open("song.mp3");
    c.poll(&mut Old);
    assert!(!c.poll(&mut Old));
}

#[test]
fn about_what_has_no_room_goes_unsaid() {
    let a = it("", "flac", 192_000, 6, "A Long Name for a Short Song");
    let l = || Some("Length 1:03:21".to_string());
    assert_eq!(a.beside(l(), 60).unwrap(), "Length 1:03:21 \u{b7} FLAC, 192 kHz, 6 channels");
    assert_eq!(a.beside(l(), 40).unwrap(), "Length 1:03:21 \u{b7} FLAC, 192 kHz");
    assert_eq!(a.beside(l(), 22).unwrap(), "Length 1:03:21 \u{b7} FLAC");
    assert_eq!(a.beside(l(), 16).unwrap(), "Length 1:03:21");
    for chars in 0..60 {
        for t in [a.beside(None, chars), a.titled("Sound (FLAC)", chars)].into_iter().flatten() {
            assert!(t.chars().count() <= chars, "{t}");
        }
    }
    assert_eq!(a.titled("Sound (FLAC)", 30).unwrap(), "Sound (FLAC), \u{201c}A Long Name f\u{2026}\u{201d}");
    assert_eq!(a.titled("Sound (FLAC)", 23), None);
    // A codec this window has no name for; a rate that is not round; the low AAC rates, which may be half of what is heard.
    assert_eq!(it("avc", "aifc", 0, 0, "").beside(None, 60).unwrap(), "H.264");
    assert_eq!(it("", "pcm", 11_025, 1, "").beside(None, 60).unwrap(), "not compressed, 11.025 kHz, mono");
    assert_eq!(it("", "aac", 24_000, 1, "").beside(None, 60).unwrap(), "AAC");
    assert_eq!(it("", "aac", 48_000, 2, "").beside(None, 60).unwrap(), "AAC, 48 kHz, stereo");
}

#[test]
fn about_a_title_is_text_and_short() {
    assert_eq!(title("Blue\r\nin\tGreen\u{0}").unwrap(), "Blue in Green");
    assert_eq!(title("\u{1b}[31mred\u{7}").unwrap(), "[31mred");
    assert_eq!(title("safe\u{202e}gpj.exe\u{2066}\u{200b}").unwrap(), "safegpj.exe");
    assert_eq!((title(""), title(" \n\u{200b}")), (None, None));
    let sixty = "x".repeat(TITLE_CHARS);
    assert_eq!(title(&sixty).unwrap(), sixty);
    let cut = title(&format!("{sixty}y")).unwrap();
    assert!(cut.chars().count() == TITLE_CHARS && cut.ends_with('\u{2026}'));
    // A megabyte, of letters, of what is not seen, of lines: at once, and one line that fits.
    for big in ["\u{e9}".repeat(1 << 19), "\u{200b}".repeat(1 << 19), "a\n".repeat(1 << 19)] {
        let t = Instant::now();
        let a = About { title: Some(big), sound: Some("mp3".into()), ..About::default() };
        let mut c = open("song.mp3");
        c.poll(&mut Hook { is: Preview::Length(1), about: Some(a), asked: vec![] });
        let l = lines(&c);
        assert!(l.len() == 4 && l[1].chars().count() <= c.layout.chars && !l[1].contains('\n'), "{l:?}");
        assert!(t.elapsed().as_millis() < 500);
    }
    let _ = card::CARD_W;
}
