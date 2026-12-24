// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-CARD-MEDIA (LEDGER SR1922; R144 "something pop up to give user context"): what a film or a sound file says of itself, for a card beside its
//! picture: the codecs, a sound's rate and channels, its title. Nothing is decoded. A container's tracks are demux_core's, opened as
//! [`crate::poster`] opens them; a bare sound's are audio_core's `facts_of`, over the first [`HEAD`] and the last [`TAIL`] bytes. All of it
//! within [`Caps::about_bytes`], through the counted door, which hears the face's flag before each read. What cannot be read says nothing.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::AtomicBool;

use demux_core::at::read_exact;
use demux_core::facts::codec_token;
use demux_core::{Codec, Demuxer, Format, OpenOptions, ReadAt};

use crate::read::Counted;
use crate::{Caps, Kind};

/// The first and the last bytes of a bare sound that are read.
pub const HEAD: u64 = 256 << 10;
pub const TAIL: u64 = 64 << 10;

/// What a film or a sound says of itself; what it does not say is empty. The codecs by demux_core's short names ("avc", "aac", "mp3").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub picture: Option<String>,
    pub sound: Option<String>,
    /// The sound's samples a second and channels; 0: not said.
    pub rate: u32,
    pub channels: u16,
    /// The title as the file has it, whatever is in it.
    pub title: Option<String>,
}

/// What the `kind` file `src` says of itself.
pub fn about(kind: Kind, src: Arc<dyn ReadAt>, caps: &Caps, cancel: &Arc<AtomicBool>) -> About {
    if !matches!(kind, Kind::Film | Kind::Sound) {
        return About::default();
    }
    let src = Counted::new(src, caps.about_bytes, cancel.clone());
    let mut head = [0u8; 8];
    let Ok(n) = src.read_at(0, &mut head) else { return About::default() };
    match demux_core::probe(&head[..n]) {
        Some(f) => tracks(&src, f, caps),
        None if kind == Kind::Sound => bare(&src),
        None => None,
    }
    .unwrap_or_default()
}

fn tracks(src: &Arc<Counted>, format: Format, caps: &Caps) -> Option<About> {
    let opts = OpenOptions { head_max: caps.about_bytes, ..OpenOptions::default() };
    let d = match format {
        Format::Matroska => Demuxer::open_indexed_at(src.clone(), OpenOptions { cueless_lazy: true, ..opts }),
        _ => Demuxer::open_at(src.clone(), opts),
    }
    .ok()?;
    // A codec the container names in its own way only is not a name for a person.
    let named = |c: &Codec| (!matches!(c, Codec::Other(_) | Codec::TestPattern)).then(|| String::from(codec_token(c)));
    let a = d.audio_track();
    Some(About {
        picture: d.video_track().and_then(|t| named(&t.codec)),
        sound: a.and_then(|t| named(&t.codec)),
        rate: a.map_or(0, |t| t.sample_rate),
        channels: a.map_or(0, |t| t.channels),
        title: None,
    })
}

fn bare(src: &Arc<Counted>) -> Option<About> {
    let len = src.len();
    let read = |at: u64, n: u64| -> Option<Vec<u8>> {
        let mut b = vec![0u8; n.min(len - at) as usize];
        read_exact(&**src, at, &mut b).ok()?;
        Some(b)
    };
    let mut head = read(0, HEAD)?;
    // A tag with the record's cover in it is often longer than the head, and the sound begins behind it: the tag's end is cut out, and
    // the sound's first bytes put there.
    let tag = tag(&head);
    let mut of = len;
    if tag > head.len() as u64 && tag < len {
        let sound = read(tag, TAIL)?;
        // Four zero bytes end the tag, and a title that is cut by its end.
        let cut = head.len();
        head[cut - 4..].fill(0);
        head[5] &= !0x10; // no footer
        let size = cut as u32 - 10;
        (6..10).for_each(|i| head[i] = (size >> (7 * (9 - i))) as u8 & 0x7f);
        head.extend_from_slice(&sound);
        of = len - tag + cut as u64;
    }
    let tail = if of == len && len <= HEAD { head.clone() } else { read(len.saturating_sub(TAIL), TAIL)? };
    let f = audio_core::facts::facts_of(&head, of, &tail)?;
    Some(About { picture: None, sound: Some(String::from(f.codec)), rate: f.rate, channels: f.channels, title: f.title })
}

/// The bytes of the ID3v2 tag a sound begins with, its header and footer among them; 0: none.
fn tag(b: &[u8]) -> u64 {
    if b.len() < 10 || !b.starts_with(b"ID3") {
        return 0;
    }
    let size = b[6..10].iter().fold(0u64, |a, &c| a << 7 | (c & 0x7f) as u64);
    10 + size + if b[5] & 0x10 != 0 { 10 } else { 0 }
}
