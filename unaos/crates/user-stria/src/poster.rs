// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (LEDGER SR10301): Quick Look's run of this program: `stria poster <file> <w>x<h>`, with no window. The first picture
// of a film by THE poster rule (thumb_core `poster::rule`, lifted from the kernel's vplay.rs `poster_task`), decoded by this
// program's own decoders straight to the size asked for, and the facts of a film or a sound (vplay.rs `fact_lines`). The kernel
// starts it, ends it after 10 s, and takes one record at PATH (video/quarry/poster.rs says its layout; HAND-KEPT PAIR).
//
// Nothing larger than the player admits is decoded: the same budget (budget.rs, media.rs `state`), and a film over it, or one no
// decoder here fits, answers with its facts alone. A Matroska is opened by its head, so a long film costs its first Cluster.
//
// `stria facts <file>` is the same run for the index (the kernel's fs/attrfacts.rs opens no media container): no picture, and a text of
// `facts` and then `<attribute>=<value>` a line; `unread` when this person may not read the file or the disk failed.
//
// Wire: `:: STRIA: poster path=<p> picture=<w>x<h>|none lines=<n> ms=<n> ::`, `:: STRIA: facts path=<p> lines=<n> ms=<n> ::`, or `… refused code=<n>` when the record was not taken.

use alloc::string::String;
use alloc::vec::Vec;

use demux_core::{Demuxer, Packet, Track};
use thumb_core::{FirstPicture, Rgba};

use crate::media::{self, Dst, Out, Sound, VDec};
use crate::reader::{self, Found, Src};
use crate::sys::{append, attr_int, attrs, now_ms, sleep_ms, stat};
use crate::budget::words;
use crate::{budget, Line};

const PATH: &str = "/dev/quicklook/poster";
const LINES_MAX: usize = 1024;
/// The packets a head-opened film's frame rate is read from (its table is not walked, so it states no count).
const RATE_PACKETS: usize = 24;
/// The bytes of the film read for them at most.
const RATE_READ: u64 = 2 << 20;

/// `stria poster <file> <w>x<h>`: the file and the box; `stria facts <file>`: the file.
fn asked() -> Option<(String, Option<(usize, usize)>)> {
    let a = una_abi::args()?;
    let word = |i: usize| a.get(i).and_then(|b| core::str::from_utf8(b).ok());
    let size = match word(1)? {
        "facts" => None,
        "poster" => {
            let (w, h) = word(3)?.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        }
        _ => return None,
    };
    Some((String::from(word(2)?), size))
}

/// The whole run when this is one: `true`, and the program ends.
pub fn ran() -> bool {
    let Some((path, size)) = asked() else { return false };
    let t0 = now_ms();
    let (mut lines, pic) = match size {
        Some((w, h)) => look(&path, w, h),
        None => (facts(&path).unwrap_or(String::from("unread")), None),
    };
    let mut end = lines.len().min(LINES_MAX);
    while !lines.is_char_boundary(end) {
        end -= 1;
    }
    lines.truncate(end);
    let (pw, ph, px) = pic.unwrap_or_default();
    let mut rec: Vec<u8> = Vec::with_capacity(16 + lines.len() + px.len() * 4);
    rec.extend_from_slice(b"UNAP");
    rec.extend_from_slice(&(pw as u16).to_le_bytes());
    rec.extend_from_slice(&(ph as u16).to_le_bytes());
    rec.extend_from_slice(&(lines.len() as u32).to_le_bytes());
    rec.extend_from_slice(&[0; 4]);
    rec.extend_from_slice(lines.as_bytes());
    rec.extend(px.iter().flat_map(|p| p.to_le_bytes()));
    let mut r = append(PATH.as_bytes(), 0, &rec);
    // the kernel may still be writing down which program it started
    for _ in 0..50 {
        if r != Err(una_abi::EAGAIN) {
            break;
        }
        sleep_ms(20);
        r = append(PATH.as_bytes(), 0, &rec);
    }
    let mut l = Line::new(if size.is_some() { b":: STRIA: poster path=" } else { b":: STRIA: facts path=" });
    l.put(path.as_bytes());
    if let Err(e) = r {
        l.put(b" refused code=").dec(e);
    }
    match size {
        None => {}
        Some(_) if px.is_empty() => {
            l.put(b" picture=none");
        }
        Some(_) => {
            l.put(b" picture=").dec(pw as i64).put(b"x").dec(ph as i64);
        }
    }
    l.put(b" lines=").dec(lines.lines().count() as i64).put(b" ms=").dec(now_ms().saturating_sub(t0) as i64).put(b" ::").wire();
    true
}

type Picture = (usize, usize, Vec<u32>);

/// The index's facts of the file (demux_core and audio_core `facts`, as the kernel took them until STRIACUT). `None`: unread.
fn facts(path: &str) -> Option<String> {
    use una_abi::attr_keys as key;
    let src = Found::new(path).and_then(|f| f.open()).ok()?;
    let mut out = String::from("facts");
    let mut put = |k: &str, v: &dyn core::fmt::Display| out.push_str(&alloc::format!("\n{}={}", k, v));
    if demux_core::probe(&src.head(16).ok()?).is_some() {
        let d = match src.demux(budget::room(), false) {
            Ok(d) => Some(d),
            Err(demux_core::Error::Read(_)) => return None,
            Err(_) => None,
        };
        if let Some(f) = d.and_then(|d| demux_core::facts::facts_in(&d)) {
            if f.video && f.width > 0 {
                put(key::MEDIA_WIDTH, &f.width);
                put(key::MEDIA_HEIGHT, &f.height);
            }
            put(key::MEDIA_DURATION_MS, &f.duration_ms);
            put(key::MEDIA_CODEC, &one_line(&f.codec));
        }
    } else if let Some(f) = sound_facts(&src, FACTS_WHOLE).ok()? {
        if let Some(ms) = f.duration_ms {
            put(key::MEDIA_DURATION_MS, &ms);
        }
        put(key::MEDIA_CODEC, &f.codec);
        if let Some(t) = f.title {
            put(key::DOC_TITLE, &one_line(&t));
        }
    }
    Some(out)
}

/// A bare sound's headers: the file whole up to `whole` bytes, else its head and its tail (an Ogg's length is in its last page).
fn sound_facts(src: &Src, whole: usize) -> Result<Option<audio_core::AudioFacts>, String> {
    let len = src.at.len();
    if len <= whole as u64 {
        let b = src.head(whole)?;
        return Ok(audio_core::facts_of(&b, len, &b));
    }
    Ok(audio_core::facts_of(&src.head(HEAD_LONG)?, len, &src.part(len.saturating_sub(TAIL_LONG as u64), TAIL_LONG)?))
}
const FACTS_WHOLE: usize = 4 << 20;
const HEAD_LONG: usize = 256 << 10;
const TAIL_LONG: usize = 64 << 10;

/// Without its control characters, at most 256 bytes (the kernel keeps no more).
fn one_line(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars().filter(|c| !c.is_control()) {
        if o.len() + c.len_utf8() > 256 {
            break;
        }
        o.push(c);
    }
    o
}

/// The facts (one a line) and the picture of the file at `path`.
fn look(path: &str, w: usize, h: usize) -> (String, Option<Picture>) {
    // what a person reads; the reason goes on the wire
    let no = |say: &str, why: String| {
        Line::new(b":: STRIA: poster unopened why=").put(crate::ui::fit(&why, 120).as_bytes()).put(b" ::").wire();
        (String::from(say), None)
    };
    let room = budget::room();
    let src = match Found::new(path).and_then(|f| f.open()) {
        Ok(s) => s,
        Err(e) => return no(if e == una_abi::E2BIG { words::OPEN_LONG } else { words::OPEN_READ }, alloc::format!("code {}", e)),
    };
    let head = match src.head(16) {
        Ok(h) => h,
        Err(e) => return no(words::OPEN_READ, e),
    };
    let file = src.file.as_deref();
    if demux_core::probe(&head).is_none() {
        let snd = match src.sound().map_err(|e| (audio_core::container::why(&e), alloc::format!("{:?}", e))).and_then(|d| Sound::new(d).map_err(|e| (demux_core::Why::Kind, e))) {
            Ok(s) => s,
            Err((w, e)) => return no(reader::say_bare(file, w), e),
        };
        return (sound_lines(&snd, sound_ms(path, &src, &snd)), None);
    }
    let mut d = match src.demux(room, false) {
        Ok(d) => d,
        Err(e) => return no(reader::say(file, &e), alloc::format!("{}", e)),
    };
    let Some(vt) = d.video_track().cloned() else {
        if d.audio_track().is_none() {
            return no(reader::say_alone(file, words::OPEN_NOTHING), String::from("no-tracks"));
        }
        return match audio_core::container::open_demuxed(d.share()).map(audio_core::Decoder::from_source) {
            Ok(s) => Sound::new(s).map_or_else(|e| no(reader::say_alone(file, words::FILM_MUTE), e), |s| (sound_lines(&s, d.duration_ns() / 1_000_000), None)),
            Err(e) => no(reader::say_alone(file, reader::say_sound(&e)), alloc::format!("{:?}", e)),
        };
    };
    let sound = d.audio_track().map_or("none", |a| media::tok(&a.codec));
    let fps = match rate(&mut d, &vt) {
        0 => String::new(),
        n => alloc::format!("  {} fps", (n + 50) / 100),
    };
    let ms = d.duration_ns() / 1_000_000;
    let mut lines = alloc::format!("Video: {}  {}x{}{}\n{}.{} s, sound: {}", media::tok(&vt.codec).to_ascii_uppercase(), vt.width, vt.height, fps, ms / 1000, ms % 1000 / 100, sound);
    let need = media::state(&vt.codec, vt.width, vt.height).and_then(|n| budget::add(n, budget::SIDE + budget::CURSOR + w * h * 8)).and_then(|n| budget::add(n, reader::table_cost(&d, 2, 0)));
    if need.is_none_or(|n| n > room) {
        return (lines, None);
    }
    let _ = media::open_colour(&mut d);
    let mut one = First { dec: match VDec::new(&d.video_track().cloned().unwrap_or(vt)) {
        Ok(d) => d,
        Err(e) => {
            lines.push('\n');
            lines.push_str(words::FILM_NONE_STILL);
            Line::new(b":: STRIA: look no decoder why=").put(crate::ui::fit(&e, 120).as_bytes()).put(b" ::").wire();
            return (lines, None);
        }
    }, w, h, pic: None, lost: false };
    let _ = thumb_core::poster::rule(&mut d, &mut one);
    (lines, one.pic)
}

/// How long a bare sound file plays, in ms (0: not known). Its decoder says so from the headers; an Ogg's says nothing until it
/// has played, so the length stored with the file (`media:duration_ms`, when it is of this mtime), and with none stored, or on a
/// volume without attributes, its last page.
pub fn sound_ms(path: &str, src: &Src, s: &Sound) -> u64 {
    use una_abi::attr_keys::{FACTS_MTIME, MEDIA_DURATION_MS};
    if let Some(f) = audio_core::AudioDecoder::info(&s.dec).frames.filter(|f| *f > 0) {
        return f * 1000 / s.rate.max(1) as u64;
    }
    let stored = attrs(path.as_bytes()).ok().and_then(|rows| {
        let now = stat(path.as_bytes()).ok()?.mtime as i64;
        attr_int(&rows, MEDIA_DURATION_MS).filter(|ms| *ms > 0 && attr_int(&rows, FACTS_MTIME) == Some(now))
    });
    stored.map(|ms| ms as u64).or_else(|| sound_facts(src, 0).ok()??.duration_ms).unwrap_or(0)
}

fn sound_lines(s: &Sound, ms: u64) -> String {
    let len = if ms > 0 { alloc::format!("\nLength: {}", crate::ui::clock_text(ms)) } else { String::new() };
    alloc::format!("Audio: {}  {}{}", s.codec.to_ascii_uppercase(), s.words(), len)
}

/// Frames per 100 s: the table's count over the track's length, else read off the first packets' times.
pub fn rate(d: &mut Demuxer, vt: &Track) -> u64 {
    let ns = if vt.duration_ns > 0 { vt.duration_ns } else { d.duration_ns() };
    if vt.sample_count > 0 && ns > 0 {
        return (vt.sample_count as u128 * 100_000_000_000 / ns as u128) as u64;
    }
    let (mut d, mut t) = (d.share(), Vec::new());
    let _limit = d.limit_reads(RATE_READ);
    let Some(i) = d.track_index(vt.id) else { return 0 };
    while t.len() < RATE_PACKETS {
        let Ok(Some(s)) = d.try_next_of(i) else { break };
        t.push(vt.to_ns(s.pts));
    }
    t.sort_unstable();
    // presentation times out of order at the end of the run read: the first half stands
    let n = t.len() / 2;
    if n == 0 || t[n] <= t[0] { 0 } else { (n as u128 * 100_000_000_000 / t[n].saturating_sub(t[0]) as u128) as u64 }
}

/// The rule's decoder: the picture goes straight to the box; a stand-in is no picture.
struct First {
    dec: VDec,
    w: usize,
    h: usize,
    pic: Option<Picture>,
    /// The last picture is lost (SR10877): the next keyframe is the next that may be shown.
    lost: bool,
}

impl FirstPicture for First {
    fn decode(&mut self, p: &Packet) -> Result<Option<Rgba>, ()> {
        let (tw, th) = self.dec.track_size();
        let fr = yuv_core::scale::fit(tw.max(1), th.max(1), self.w.max(1), self.h.max(1));
        let mut px = alloc::vec![crate::ui::OPAQUE; fr.w * fr.h];
        let mut show = |_, draw: &mut dyn FnMut(&mut Dst)| {
            draw(&mut Dst { px: &mut px, stride: fr.w, w: fr.w, h: fr.h });
            true
        };
        self.dec.packet(p.keyframe);
        let r = self.dec.decode(&p.data, p.keyframe, 0, &|_| 0, &|_| true, &mut show);
        self.lost = self.dec.take_loss().is_some();
        match r {
            Ok(Out::Shown(_)) if !self.dec.stood_in() => {
                self.pic = Some((fr.w, fr.h, px));
                Ok(Some(Rgba { w: 1, h: 1, rgba: Vec::new() })) // found: it is in `pic`
            }
            Ok(Out::None) => Ok(None),
            _ => Err(()),
        }
    }

    fn lost(&self) -> bool {
        self.lost
    }
}
