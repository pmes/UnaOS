// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-CARD-MEDIA (LEDGER SR1922; R144 "something pop up to give user context"): what a film's or a sound's card says beside its length: how it is
//! coded, a sound's rate and channels, its title. The face reads it ([`crate::card::Previews::about`]); the words are here, for every face, on
//! lines the card has already: it never grows or moves for them. What there is no room for goes unsaid, whole, the last first.
//!
//! **A title is a stranger's text.** It is shown as text and nothing else: a line's end, a tab and every other control character is one space; what
//! would turn the reading order round or is not seen at all is left out; it is cut to [`TITLE_CHARS`] letters with an ellipsis, and to its line's room.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::words;

/// The most letters of a title a card says, the ellipsis among them.
pub const TITLE_CHARS: usize = 60;
/// A title with room for fewer letters than this goes unsaid.
const FEWEST: usize = 8;

/// What a film or a sound says of itself; what it does not say is empty. The codecs by their short names ("avc", "aac").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub picture: Option<String>,
    pub sound: Option<String>,
    /// The sound's samples a second and channels; 0: not said.
    pub rate: u32,
    pub channels: u16,
    pub title: Option<String>,
}

/// A codec as people know it; None: this window has no name for it.
fn codec(token: &str) -> Option<&'static str> {
    Some(match token {
        "avc" => "H.264",
        "hevc" => "HEVC",
        "av1" => "AV1",
        "vp8" => "VP8",
        "vp9" => "VP9",
        "aac" => "AAC",
        "opus" => "Opus",
        "vorbis" => "Vorbis",
        "flac" => "FLAC",
        "mp3" => "MP3",
        "mp2" => "MP2",
        "mp1" => "MP1",
        "pcm" | "pcm-float" => "not compressed",
        _ => return None,
    })
}

/// "44.1 kHz".
fn rate(hz: u32) -> String {
    let (k, part) = (hz / 1000, format!("{:03}", hz % 1000));
    match part.trim_end_matches('0') {
        "" => format!("{k} kHz"),
        p => format!("{k}.{p} kHz"),
    }
}

fn channels(n: u16) -> String {
    match n {
        1 => "mono".into(),
        2 => "stereo".into(),
        n => format!("{n} channels"),
    }
}

impl About {
    /// How it is coded, the parts in the order they are said: a film's picture and sound; a sound alone with its rate and channels.
    fn parts(&self) -> Vec<String> {
        let name = |c: &Option<String>| c.as_deref().and_then(codec).map(String::from);
        let mut v: Vec<String> = [name(&self.picture), name(&self.sound)].into_iter().flatten().collect();
        // A slow AAC's header says half the rate and the channels where the sound is made up to the whole by its decoder: neither is said.
        let half = self.sound.as_deref() == Some("aac") && self.rate <= 24_000;
        if self.picture.is_none() && !half {
            v.extend((self.rate > 0).then(|| rate(self.rate)));
            v.extend((self.channels > 0).then(|| channels(self.channels)));
        }
        v
    }

    /// The length's line, `length` ("Length 3:21", or nothing), with how it is coded behind it, within `chars` letters.
    pub fn beside(&self, length: Option<String>, chars: usize) -> Option<String> {
        let mut parts = self.parts();
        while !parts.is_empty() {
            let coded = parts.join(", ");
            let line = match &length {
                Some(l) => format!("{l} \u{b7} {coded}"),
                None => coded,
            };
            if line.chars().count() <= chars {
                return Some(line);
            }
            parts.pop();
        }
        length
    }

    /// The kind line `kind` with the title behind it, within `chars` letters; None: there is no title, or no room for one.
    pub fn titled(&self, kind: &str, chars: usize) -> Option<String> {
        let room = chars.checked_sub(kind.chars().count() + 4).filter(|&r| r >= FEWEST)?;
        let t = title(self.title.as_deref()?)?;
        Some(format!("{kind}, \u{201c}{}\u{201d}", words::shorten_end(&t, room)))
    }
}

/// `s` as a card says a title; None: nothing of it can be seen. A title of a megabyte costs what its first letters cost.
pub fn title(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut n = 0;
    // What is not seen has a bound of its own, or a title of nothing else would be gone through whole.
    for c in s.chars().take(16 * TITLE_CHARS) {
        match c {
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' => continue,
            c if c.is_control() || c.is_whitespace() => {
                if out.is_empty() || out.ends_with(' ') {
                    continue;
                }
                out.push(' ');
            }
            c => out.push(c),
        }
        n += 1;
        if n > TITLE_CHARS {
            break;
        }
    }
    let t = out.trim_end();
    (!t.is_empty()).then(|| words::shorten_end(t, TITLE_CHARS))
}
