// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The text EDL (NLE1, LEDGER SR194): **CMX 3600**, non-drop frame — the edit decision list every editor exports.
//!
//! ```text
//! TITLE: CUT ONE
//! FCM: NON-DROP FRAME
//! * UNA FPS 25
//! * UNA SOURCE A 00:00:02:00
//! * UNA SOURCE B 00:00:02:00
//!
//! 001  A        V     C        00:00:00:13 00:00:00:23 00:00:00:00 00:00:00:10
//! 002  B        V2    C        00:00:00:00 00:00:00:10 00:00:00:10 00:00:00:20
//! 003  A        A     C        00:00:00:13 00:00:00:23 00:00:00:00 00:00:00:10
//! ```
//!
//! One event per line: number, reel (at most 8 characters), channel, transition, source in, source out, record in,
//! record out (`HH:MM:SS:FF`, out points exclusive). Channels: `V` (V1), `V2`..`V9`, `A` (A1), `A2`..`A9` (`V1` and
//! `A1` read too). Lines starting `*` are comments; two carry what CMX has no field for, and other readers skip them:
//! `* UNA FPS <n>` (the frame rate; else the caller's) and `* UNA SOURCE <reel> <duration>` (a reel's length; else the
//! furthest source out point that cites it). Reel `BL` (black) is a gap and makes no clip.
//!
//! NLE4 (LEDGER SR203): two more belong to the event line just above them, written only when not the default:
//! `* UNA GAIN <centi-dB>` (the clip's audio gain; absent = 0) and `* UNA FADE <in> <out>` (fade lengths as
//! `HH:MM:SS:FF`; absent = none). One with no event above it (or under a `BL` event) is a syntax error.
//!
//! Refused, each by name: `FCM: DROP FRAME` off nominal 30 / 60 or a `;` timecode in a non-drop file (drop-frame; STRIATCTHREE SR9030 reads the rest at the file tail), any other FCM, a transition other than
//! `C`, `D` or a `W<nnn>` that [`WipeDir::from_code`] names (or one not shaped as below), an unknown channel, a record span unequal to its source span,
//! a malformed timecode, and any line that is none of the above. Tracks come back canonical: V1..Vn, then A1..An.
//!
//! Transitions (NLE3, LEDGER SR202) are CMX 3600 two-line events with one event number: the outgoing line (its reel,
//! `C`, source in = out = the outgoing clip's out point, record in = out = the cut), then the incoming clip's line
//! with `D` (dissolve) or `W<nnn>` (wipe) and the duration in frames. The transition starts at the cut:
//!
//! ```text
//! 002  A        V     C        00:00:00:20 00:00:00:20 00:00:00:20 00:00:00:20
//! 002  B        V     D    009 00:00:00:00 00:00:00:20 00:00:00:20 00:00:01:15
//! ```
//!
//! NLE3c (LEDGER SR209): wipe codes `W041` (diagonal), `W101` (box) and `W201` (clock) read and write too, and the
//! outgoing line may be reel `BL` (source in = out = `00:00:00:00`): a transition FROM black
//! ([`crate::Transition::from_black`]). A zero-length `BL` line with no `D` / `W` line after it is a gap. NLE3cBLACK
//! (LEDGER SR323): `BL` as the incoming line is a transition TO black ([`crate::Transition::to_black`]; record span
//! `at..at + dur`, source from `00:00:00:00`, no clip; `BL` on both lines is refused); NLE3cBLACK's wipe codes too.
//!
//! ```text
//! 001  BL       V     C        00:00:00:00 00:00:00:00 00:00:00:00 00:00:00:00
//! 001  A        V     D    010 00:00:00:00 00:00:00:20 00:00:00:00 00:00:00:20
//! ```
//!
//! NLESIZEPOLICY (LEDGER SR394): `* UNA SIZE <reel> <policy>` is the reel's [`crate::SizePolicy`] (`letterbox`, `fill`,
//! `stretch`, `adopt`; absent = letterbox), written right after that reel's `* UNA SOURCE` line and only when not letterbox,
//! so an EDL with no policy writes as before. A SIZE line may sit anywhere (it applies once every reel exists); one naming a
//! reel nothing cites, an unknown policy, or a second SIZE line for one reel is a syntax error.
//!
//! NLEWIPES (LEDGER SR679): `* UNA EASE <in|out|inout>` is the transition's [`crate::Ease`], written right after its
//! INCOMING line (the `D` / `W` line, or a to-black's `BL` line) and only when not linear, so an EDL with no ease writes as
//! before. One with no transition's incoming line above it, an unknown word, or a second EASE for one transition is a
//! syntax error. Wipe codes gain W007, W023-W026, W043-W047, W102, W119, W205-W207, W211-W214; the rest of the SMPTE table
//! is refused, each by name in [`WipeDir::REFUSED`].
//! NLEXFADEPOWER (LEDGER SR678): a `D` event on an AUDIO channel (`A`, `A2`..`A9`; `AA` / `AA/V` stay refused as
//! channels) is an explicit audio crossfade ([`crate::AudioXfade`]), two lines like a video dissolve; `* UNA XFADE EQUAL`
//! under its incoming line makes it equal-power ([`crate::Curve::EqualPower`]; absent = linear, so a linear one writes no
//! comment). A wipe or `BL` on an audio channel is refused (`Transition`), as is an XFADE line with no audio `D` line above
//! it, under a video one, twice, or with another word (`Syntax`).
//!
//! [`write`] produces exactly what [`parse`] reads back: `write(parse(write(tl)))` is byte-identical.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{Clip, Ease, EditError, Kind, SizePolicy, Timeline, Transition, TransitionKind, WipeDir};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EdlError {
    /// Drop-frame timecode off nominal 30 / 60, or a `;` separator in a non-drop file (STRIATCTHREE SR9030 reads the rest).
    DropFrame { line: usize },
    /// An FCM other than `NON-DROP FRAME`.
    Fcm { line: usize },
    /// A transition other than `C`, `D`, a `W<nnn>` `WipeDir::from_code` names, a `D`/`W` line without its outgoing line, or (write: line 0)
    /// a duration past 999 frames.
    Transition { line: usize },
    /// An unknown channel (parse), or a track past V9 / A9 (write: line 0).
    Channel { line: usize },
    /// A malformed timecode (or a field past its range).
    Timecode { line: usize },
    /// Record out - record in differs from source out - source in.
    Duration { line: usize },
    /// A line that is no header, comment or event.
    Syntax { line: usize },
    /// The timeline's time base is not `1/fps` (write), or the FPS comment is malformed or zero (parse).
    Fps,
    /// A reel name is empty, longer than 8 characters or holds whitespace (write).
    Reel,
    /// The events break a timeline invariant.
    Edit(EditError),
}

impl core::fmt::Display for EdlError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            EdlError::DropFrame { line } => write!(f, "line {line}: drop-frame timecode is read only at 30 or 60 fps under FCM: DROP FRAME"),
            EdlError::Fcm { line } => write!(f, "line {line}: unknown FCM (only NON-DROP FRAME)"),
            EdlError::Transition { line } => write!(f, "line {line}: transition is not a cut, a dissolve or a known SMPTE W<nnn> wipe event"),
            EdlError::Channel { line } => write!(f, "line {line}: unknown channel"),
            EdlError::Timecode { line } => write!(f, "line {line}: bad timecode"),
            EdlError::Duration { line } => write!(f, "line {line}: record span differs from source span"),
            EdlError::Syntax { line } => write!(f, "line {line}: not an EDL line"),
            EdlError::Fps => f.write_str("frame rate is not an integer fps"),
            EdlError::Reel => f.write_str("reel name is not CMX (1-8 characters, no whitespace)"),
            EdlError::Edit(e) => write!(f, "invalid timeline: {e}"),
        }
    }
}

/// `HH:MM:SS:FF` for tick `t` at `fps`.
pub fn timecode(t: i64, fps: u32) -> String {
    let fps = fps.max(1) as i64;
    let t = t.max(0);
    let (ff, s) = (t % fps, t / fps);
    format!("{:02}:{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60, ff)
}

/// Ticks for `HH:MM:SS:FF` at `fps`.
fn parse_tc(s: &str, fps: u32, line: usize) -> Result<i64, EdlError> {
    if s.contains(';') {
        return Err(EdlError::DropFrame { line });
    }
    let p: Vec<&str> = s.split(':').collect();
    if p.len() != 4 || p.iter().any(|x| x.is_empty() || !x.bytes().all(|b| b.is_ascii_digit()) || x.len() > 4) {
        return Err(EdlError::Timecode { line });
    }
    let n: Vec<i64> = p.iter().map(|x| x.parse::<i64>().unwrap_or(-1)).collect();
    if n[1] >= 60 || n[2] >= 60 || n[3] >= fps as i64 || n.iter().any(|&x| x < 0) {
        return Err(EdlError::Timecode { line });
    }
    Ok(((n[0] * 60 + n[1]) * 60 + n[2]) * fps as i64 + n[3])
}

fn channel(s: &str) -> Option<(Kind, usize)> {
    let (k, rest) = match s.as_bytes().first()? {
        b'V' => (Kind::Video, &s[1..]),
        b'A' => (Kind::Audio, &s[1..]),
        _ => return None,
    };
    let n = match rest {
        "" => 1,
        r if r.len() == 1 && (b'1'..=b'9').contains(&r.as_bytes()[0]) => (r.as_bytes()[0] - b'0') as usize,
        _ => return None,
    };
    Some((k, n))
}

fn reel_ok(r: &str) -> bool {
    !r.is_empty() && r.len() <= 8 && !r.chars().any(|c| c.is_whitespace())
}

/// Read a CMX 3600 EDL. `fps_if_absent` is the frame rate when no `* UNA FPS` comment names one.
pub fn parse(text: &str, fps_if_absent: u32) -> Result<Timeline, EdlError> {
    // Pass 1: the frame rate (it governs every timecode, wherever the comment sits).
    let dropped = drop_read(text, fps_if_absent)?; let text = dropped.as_ref().map_or(text, |d| d.0.as_str()); let mut fps = dropped.as_ref().map_or(fps_if_absent, |d| d.1); // STRIATCTHREE (SR9030): a drop-frame text is read as its non-drop twin at its nominal (file tail)
    for l in text.lines() {
        if let Some(r) = l.trim().strip_prefix("* UNA FPS ") {
            fps = r.trim().parse().map_err(|_| EdlError::Fps)?;
        }
    }
    if fps == 0 {
        return Err(EdlError::Fps);
    }
    let mut tl = Timeline::new(fps);
    let mut events: Vec<(&str, Kind, usize, Clip)> = Vec::new();
    // NLE4: the event a `* UNA GAIN` / `* UNA FADE` line belongs to (the event line just above it).
    let mut cur: Option<usize> = None;
    // NLE3: a zero-length `C` line waiting for its `D`/`W` line: (event number, kind, track number, reel, clip).
    let mut from: Option<(&str, Kind, usize, &str, Clip)> = None;
    // NLE3: each transition read: (kind, track number, transition, outgoing reel, outgoing out point, line).
    let mut trans: Vec<(Kind, usize, Transition, &str, i64, usize)> = Vec::new();
    // NLESIZEPOLICY (SR394): each `* UNA SIZE` read: (reel, policy, line), applied once every source exists.
    let mut sizes: Vec<(&str, SizePolicy, usize)> = Vec::new();
    // NLEWIPES (SR679): the transition (index into `trans`) whose incoming line is the event line just above.
    let mut last_trans: Option<usize> = None;
    // NLEXFADEPOWER (SR678): the `trans` index of the D/W line just read, and each XFADE line read: (its D line, its line).
    let (mut xq, mut eq): (Option<usize>, Vec<(usize, usize)>) = (None, Vec::new());
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let l = raw.trim();
        if l.is_empty() || l.starts_with("TITLE:") {
            continue;
        }
        if let Some(r) = l.strip_prefix("FCM:") {
            match r.trim() {
                "NON-DROP FRAME" => continue,
                "DROP FRAME" => return Err(EdlError::DropFrame { line }),
                _ => return Err(EdlError::Fcm { line }),
            }
        }
        if l.starts_with('*') {
            if let Some(r) = l.strip_prefix("* UNA SOURCE ") {
                let w: Vec<&str> = r.split_whitespace().collect();
                if w.len() != 2 || !reel_ok(w[0]) {
                    return Err(EdlError::Syntax { line });
                }
                let d = parse_tc(w[1], fps, line)?;
                if tl.source_by_reel(w[0]).is_none() {
                    tl.add_source(w[0], d);
                }
            }
            mark_comment(l, line, &mut tl)?; if let Some(r) = l.strip_prefix("* UNA SIZE ") {
                sizes.push(size_comment(r, line)?);
            }
            want_comment(l, line, last_trans.and_then(|i| trans.get_mut(i)).filter(|x| x.0 == Kind::Video).map(|x| &mut x.2))?; if let Some(r) = l.strip_prefix("* UNA EASE ") {
                ease_comment(r, line, last_trans.and_then(|i| trans.get_mut(i)).map(|x| &mut x.2))?; // NLEWIPES (SR679)
            }
            if l.starts_with("* UNA GAIN ") || l.starts_with("* UNA FADE ") {
                audio_comment(l, fps, line, cur.and_then(|i| events.get_mut(i)).map(|e| &mut e.3))?;
            }
            if l.starts_with("* UNA XFADE") {
                xfade_comment(l, line, xq.map(|k| trans[k].5), &mut eq)?; // NLEXFADEPOWER (SR678)
            }
            continue;
        }
        let w: Vec<&str> = l.split_whitespace().collect();
        xq = None; // NLEXFADEPOWER: an XFADE line belongs to the event line just above it
        if w.is_empty() || !w[0].bytes().all(|b| b.is_ascii_digit()) {
            return Err(EdlError::Syntax { line });
        }
        let tk = if w.len() >= 4 { transition_kind(w[3]).ok_or(EdlError::Transition { line })? } else { None };
        let n_words = if tk.is_some() { 9 } else { 8 };
        if w.len() != n_words {
            return Err(EdlError::Syntax { line });
        }
        let (kind, num) = channel(w[2]).ok_or(EdlError::Channel { line })?;
        let tc: Vec<i64> = w[n_words - 4..n_words].iter().map(|s| parse_tc(s, fps, line)).collect::<Result<_, _>>()?;
        if tc[3] - tc[2] != tc[1] - tc[0] {
            return Err(EdlError::Duration { line });
        }
        let clip = Clip::new(crate::SourceId(0), tc[0], tc[1], tc[2]);
        last_trans = None; // NLEWIPES (SR679): set again below by a transition's incoming line
        if let Some(tk) = tk {
            // The incoming line of a transition: it needs its outgoing line (same number, channel and record point).
            let dur = edl_frames(w[4]).ok_or(EdlError::Transition { line })?;
            match from.take() {
                Some((n, k, c, reel, o)) if n == w[0] && (k, c) == (kind, num) && o.at == clip.at && !(reel == "BL" && w[1] == "BL") => {
                    let x = Transition { at: clip.at, kind: tk, dur, from_black: reel == "BL", to_black: w[1] == "BL", ease: Ease::Linear, want: None };
                    xq = Some(trans.len());
                    trans.push((kind, num, x, reel, o.src_in, line));
                    last_trans = Some(trans.len() - 1); // NLEWIPES (SR679)
                }
                _ => return Err(EdlError::Transition { line }),
            }
            if w[1] == "BL" {
                // NLE3cBLACK: a transition TO black: the black is the track's gap and makes no clip; it spans `dur` at least.
                if clip.len() < dur {
                    return Err(EdlError::Transition { line });
                }
                cur = None;
                continue;
            }
            events.push((w[1], kind, num, clip));
            cur = Some(events.len() - 1);
            continue;
        }
        if let Some((_, k, c, reel, o)) = from.take().filter(|f| f.3 != "BL") {
            events.push((reel, k, c, o)); // not followed by its D/W line: an empty clip, refused by validate
        }
        if w[1] == "BL" && clip.src_in != clip.src_out {
            cur = None;
            continue;
        }
        if clip.src_in == clip.src_out {
            from = Some((w[0], kind, num, w[1], clip));
            cur = None;
            continue;
        }
        events.push((w[1], kind, num, clip));
        cur = Some(events.len() - 1);
    }
    if let Some((_, k, c, reel, o)) = from.take().filter(|f| f.3 != "BL") {
        events.push((reel, k, c, o));
    }
    // Reels cited without a SOURCE line: their length is the furthest out point that cites them.
    for (reel, _, _, c) in &events {
        if !reel_ok(reel) {
            return Err(EdlError::Reel);
        }
        if tl.source_by_reel(reel).is_none() {
            let handles = trans.iter().filter(|x| x.3 == *reel).map(|x| x.4 + x.2.dur);
            let d = events.iter().filter(|e| e.0 == *reel).map(|e| e.3.src_out).chain(handles).max().unwrap_or(c.src_out);
            tl.add_source(reel, d);
        }
    }
    let nv = events.iter().filter(|e| e.1 == Kind::Video).map(|e| e.2).max().unwrap_or(0);
    let na = events.iter().filter(|e| e.1 == Kind::Audio).map(|e| e.2).max().unwrap_or(0);
    for _ in 0..nv {
        tl.add_track(Kind::Video);
    }
    for _ in 0..na {
        tl.add_track(Kind::Audio);
    }
    for (reel, kind, num, mut c) in events {
        c.src = tl.source_by_reel(reel).map(|s| s.id).ok_or(EdlError::Reel)?;
        let ti = if kind == Kind::Video { num - 1 } else { nv + num - 1 };
        tl.tracks[ti].clips.push(c);
    }
    for t in tl.tracks.iter_mut() {
        t.clips.sort_by_key(|c| c.at);
    }
    // NLE3: the clip ending at each transition's cut is the one its outgoing line names.
    for (kind, num, x, reel, out_point, line) in trans {
        let ti = if kind == Kind::Video { num - 1 } else { nv + num - 1 };
        audio_transition_ok(kind, &x, line, &eq)?; // NLEXFADEPOWER (SR678)
        if x.from_black {
            // NLE3c: no outgoing clip to name; validate checks the incoming clip and that nothing ends at the cut.
            tl.tracks[ti].transitions.push(x);
            tl.tracks[ti].transitions.sort_by_key(|x| x.at);
            continue;
        }
        let rid = tl.source_by_reel(reel).map(|s| s.id).ok_or(EdlError::Transition { line })?;
        let t = &mut tl.tracks[ti];
        if !t.clips.iter().any(|c| c.end() == x.at && c.src == rid && c.src_out == out_point) {
            return Err(EdlError::Transition { line });
        }
        if kind == Kind::Audio {
            // NLEXFADEPOWER: an audio D event is an explicit audio crossfade (validate checks its incoming clip).
            let curve = if eq.iter().any(|e| e.0 == line) { crate::Curve::EqualPower } else { crate::Curve::Linear };
            tl.audio_xfades.push(crate::AudioXfade { track: ti, at: x.at, dur: x.dur, curve });
            tl.audio_xfades.sort_by_key(|x| (x.track, x.at));
            continue;
        }
        t.transitions.push(x);
        t.transitions.sort_by_key(|x| x.at);
    }
    for (n, &(reel, p, line)) in sizes.iter().enumerate() {
        if sizes[..n].iter().any(|s| s.0 == reel) {
            return Err(EdlError::Syntax { line });
        }
        let id = tl.source_by_reel(reel).map(|s| s.id).ok_or(EdlError::Syntax { line })?;
        tl = tl.set_size_policy(id, p).map_err(EdlError::Edit)?;
    }
    if dropped.is_some() { tl.tb = ntsc_tb(fps); } tl.validate().map_err(EdlError::Edit)?; // STRIATCTHREE (SR9030): the drop-frame document's NTSC base (file tail)
    Ok(tl)
}

/// NLE3: a CMX transition code: `C` (a cut: `None`), `D`, or `W001` / `W002`; `None` outside for any other.
pub(crate) fn transition_kind(s: &str) -> Option<Option<TransitionKind>> {
    match s {
        "C" => Some(None),
        DISSOLVE_CODE => Some(Some(TransitionKind::Dissolve)), // STRIAENTRYWORDS (SR9169): the one code consts (file tail)
        _ => {
            let code = s.strip_prefix(WIPE_PREFIX).filter(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_digit()))?;
            WipeDir::from_code(code.parse().ok()?).map(|d| Some(TransitionKind::Wipe(d)))
        }
    }
}

/// NLE3: a transition's duration field (frames, digits only).
fn edl_frames(s: &str) -> Option<i64> {
    if s.is_empty() || s.len() > 4 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// NLE3: the outgoing line of the transition on clip `c`'s cut (if any) and the incoming line's transition field.
fn transition_lines(tl: &Timeline, ti: usize, c: &Clip, num: usize, ch: &str, fps: u32) -> Result<(String, String), EdlError> {
    let t = &tl.tracks[ti];
    let Some(x) = t.transitions.iter().find(|x| x.at == c.at) else { return Ok((String::new(), String::from("C"))) };
    if x.dur > 999 {
        return Err(EdlError::Transition { line: 0 });
    }
    let (reel, p) = if x.from_black {
        (String::from("BL"), timecode(0, fps))
    } else {
        let o = t.clips.iter().find(|o| o.end() == x.at).ok_or(EdlError::Edit(EditError::Transition))?;
        (tl.source(o.src).ok_or(EdlError::Edit(EditError::NoSource))?.reel.clone(), timecode(o.src_out, fps))
    };
    let r = timecode(x.at, fps);
    let out = format!("{:03}  {:<8} {:<5} {:<8} {p} {p} {r} {r}\n", num, reel, ch, "C");
    Ok((out, code_field(x)))
}

/// Write `tl` as a CMX 3600 EDL: the header, the FPS and SOURCE comments, then one event per clip in record order
/// (ties: track order), numbered from 001.
pub fn write(tl: &Timeline, title: &str) -> Result<String, EdlError> {
    let fps = tl.fps().or(drop_nominal(tl.tb)).ok_or(EdlError::Fps)?; // STRIATCTHREE (SR9030): an NTSC 30 / 60 base writes at its nominal (file tail)
    tl.validate().map_err(EdlError::Edit)?;
    let mut s = String::new();
    s.push_str(&format!("TITLE: {title}\nFCM: NON-DROP FRAME\n* UNA FPS {fps}\n"));
    for src in &tl.sources {
        if !reel_ok(&src.reel) || src.reel == "BL" {
            return Err(EdlError::Reel);
        }
        s.push_str(&format!("* UNA SOURCE {} {}\n", src.reel, timecode(src.duration, fps)));
        if src.size_policy != SizePolicy::Letterbox {
            s.push_str(&format!("* UNA SIZE {} {}\n", src.reel, src.size_policy.name())); // NLESIZEPOLICY (SR394)
        }
    }
    s.push_str(&mark_line(tl)); s.push('\n'); // NLE5DRANGESAVE (SR723): the document's `* UNA MARK` line, last in the header (file tail)
    // NLE3cBLACK: `Err` = a transition TO black, an event at its `at` (no clip).
    let mut ev: Vec<(i64, usize, Result<Clip, Transition>)> = Vec::new();
    for (ti, t) in tl.tracks.iter().enumerate() {
        for c in &t.clips {
            ev.push((c.at, ti, Ok(*c)));
        }
        for x in t.transitions.iter().filter(|x| x.to_black) {
            ev.push((x.at, ti, Err(*x)));
        }
    }
    ev.sort_by_key(|e| (e.0, e.1));
    for (n, (_, ti, e)) in ev.iter().enumerate() {
        let num = tl.track_number(*ti).unwrap_or(1);
        let k = if tl.tracks[*ti].kind == Kind::Video { "V" } else { "A" };
        if num > 9 {
            return Err(EdlError::Channel { line: 0 });
        }
        let ch = if num == 1 { String::from(k) } else { format!("{k}{num}") };
        let c = match e {
            Ok(c) => c,
            Err(x) => {
                s.push_str(&to_black_lines(tl, *ti, x, n + 1, &ch, fps)?);
                continue;
            }
        };
        let reel = &tl.source(c.src).ok_or(EdlError::Edit(EditError::NoSource))?.reel;
        let (out_line, code) = match audio_xfade_lines(tl, *ti, c, n + 1, &ch, fps) { Some(r) => r?, None => transition_lines(tl, *ti, c, n + 1, &ch, fps)? }; // NLEXFADEPOWER (SR678)
        s.push_str(&out_line);
        s.push_str(&format!(
            "{:03}  {:<8} {:<5} {:<8} {} {} {} {}\n",
            n + 1,
            reel,
            ch,
            code,
            timecode(c.src_in, fps),
            timecode(c.src_out, fps),
            timecode(c.at, fps),
            timecode(c.end(), fps)
        ));
        s.push_str(&ease_line(tl.tracks[*ti].transitions.iter().find(|x| x.at == c.at))); s.push_str(&want_line(tl.tracks[*ti].transitions.iter().find(|x| x.at == c.at))); // NLEWIPES (SR679)
        if c.gain_cdb != 0 {
            s.push_str(&format!("* UNA GAIN {}\n", c.gain_cdb));
        }
        if c.fade_in != 0 || c.fade_out != 0 {
            s.push_str(&format!("* UNA FADE {} {}\n", timecode(c.fade_in, fps), timecode(c.fade_out, fps)));
        }
        s.push_str(xfade_line(tl, *ti, c.at)); // NLEXFADEPOWER (SR678)
    }
    Ok(drop_write(s, tl)) // STRIATCTHREE (SR9030): an NTSC 30 / 60 timeline's labels become drop-frame (file tail)
}

/// NLE4: apply a `* UNA GAIN <cdb>` or `* UNA FADE <in> <out>` line to the event above it (`None`: no event).
fn audio_comment(l: &str, fps: u32, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let c = clip.ok_or(EdlError::Syntax { line })?;
    if let Some(r) = l.strip_prefix("* UNA GAIN ") {
        c.gain_cdb = r.trim().parse().map_err(|_| EdlError::Syntax { line })?;
    } else if let Some(r) = l.strip_prefix("* UNA FADE ") {
        let w: Vec<&str> = r.split_whitespace().collect();
        if w.len() != 2 {
            return Err(EdlError::Syntax { line });
        }
        (c.fade_in, c.fade_out) = (parse_tc(w[0], fps, line)?, parse_tc(w[1], fps, line)?);
    }
    Ok(())
}

/// NLE3: a transition's CMX transition field: `D    ddd` or `Wnnn ddd`.
fn code_field(x: &Transition) -> String {
    match x.kind {
        TransitionKind::Dissolve => format!("{:<5}{:03}", DISSOLVE_CODE, x.dur), // STRIAENTRYWORDS (SR9169): the writer reads the parser's code consts (file tail)
        TransitionKind::Wipe(d) => format!("{}{:03} {:03}", WIPE_PREFIX, d.code(), x.dur), // STRIAENTRYWORDS (SR9169)
    }
}

/// NLE3cBLACK (LEDGER SR323): a transition TO black as its two-line event: the outgoing's zero-length `C` line at its
/// out point and the cut, then reel `BL` with the transition field over record `at..at + dur` (source from 0).
fn to_black_lines(tl: &Timeline, ti: usize, x: &Transition, num: usize, ch: &str, fps: u32) -> Result<String, EdlError> {
    if x.dur > 999 {
        return Err(EdlError::Transition { line: 0 });
    }
    let o = tl.tracks[ti].clips.iter().find(|o| o.end() == x.at).ok_or(EdlError::Edit(EditError::Transition))?;
    let reel = &tl.source(o.src).ok_or(EdlError::Edit(EditError::NoSource))?.reel;
    let (p, r) = (timecode(o.src_out, fps), timecode(x.at, fps));
    let (z, d, e) = (timecode(0, fps), timecode(x.dur, fps), timecode(x.at + x.dur, fps));
    let mut s = format!("{:03}  {:<8} {:<5} {:<8} {p} {p} {r} {r}\n", num, reel, ch, "C");
    s.push_str(&format!("{:03}  {:<8} {:<5} {:<8} {z} {d} {r} {e}\n", num, "BL", ch, code_field(x)));
    s.push_str(&ease_line(Some(x))); s.push_str(&want_line(Some(x))); // NLEWIPES (SR679)
    Ok(s)
}

/// NLESIZEPOLICY (LEDGER SR394): the words after `* UNA SIZE `: a reel name and a policy word.
fn size_comment(r: &str, line: usize) -> Result<(&str, SizePolicy, usize), EdlError> {
    let w: Vec<&str> = r.split_whitespace().collect();
    if w.len() != 2 || !reel_ok(w[0]) {
        return Err(EdlError::Syntax { line });
    }
    let p = SizePolicy::from_name(w[1]).ok_or(EdlError::Syntax { line })?;
    Ok((w[0], p, line))
}

// ---- NLEWIPES (LEDGER SR679): the `* UNA EASE` line (named tail block) ----

/// NLEWIPES: the words after `* UNA EASE ` applied to the transition whose incoming line is just above (`None`: no such
/// line). `in` / `out` / `inout` only (linear is the absence of the line); a second EASE for one transition is refused.
fn ease_comment(r: &str, line: usize, x: Option<&mut Transition>) -> Result<(), EdlError> {
    let x = x.ok_or(EdlError::Syntax { line })?;
    let e = Ease::from_name(r.trim()).filter(|e| *e != Ease::Linear).ok_or(EdlError::Syntax { line })?;
    if x.ease != Ease::Linear {
        return Err(EdlError::Syntax { line });
    }
    x.ease = e;
    Ok(())
}

/// NLEWIPES: the `* UNA EASE` line of the transition on an incoming line (empty for none or a linear one).
fn ease_line(x: Option<&Transition>) -> String {
    match x.map(|x| x.ease) {
        Some(e) if e != Ease::Linear => format!("* UNA EASE {}\n", e.name()),
        _ => String::new(),
    }
}

// ---- NLEXFADEPOWER (LEDGER SR678): the A-only `D` event and `* UNA XFADE EQUAL` (named tail block) ----

/// A `* UNA XFADE ...` line: only `EQUAL`, under a D/W line (`d_line`, the line just above), once per event; else `Syntax`.
fn xfade_comment(l: &str, line: usize, d_line: Option<usize>, eq: &mut Vec<(usize, usize)>) -> Result<(), EdlError> {
    let d = d_line.ok_or(EdlError::Syntax { line })?;
    if l != "* UNA XFADE EQUAL" || eq.iter().any(|e| e.0 == d) {
        return Err(EdlError::Syntax { line });
    }
    eq.push((d, line));
    Ok(())
}

/// A transition read on an audio channel is a plain dissolve between two clips (a wipe or `BL`: `Transition` at its line);
/// an XFADE line under a video transition's line is `Syntax` at the XFADE line.
fn audio_transition_ok(kind: Kind, x: &Transition, line: usize, eq: &[(usize, usize)]) -> Result<(), EdlError> {
    if kind == Kind::Audio && (x.from_black || x.to_black || x.kind != TransitionKind::Dissolve) {
        return Err(EdlError::Transition { line });
    }
    match eq.iter().find(|e| e.0 == line) {
        Some(&(_, xl)) if kind == Kind::Video => Err(EdlError::Syntax { line: xl }),
        _ => Ok(()),
    }
}

/// The two-line event of the explicit audio crossfade on clip `c`'s cut, if one sits there: the outgoing's zero-length
/// `C` line (as [`transition_lines`] writes it) and the incoming line's field `D    ddd` (a duration past 999: `Transition`).
fn audio_xfade_lines(tl: &Timeline, ti: usize, c: &Clip, num: usize, ch: &str, fps: u32) -> Option<Result<(String, String), EdlError>> {
    let x = tl.audio_xfades.iter().find(|x| x.track == ti && x.at == c.at)?;
    Some((|| {
        if x.dur > 999 {
            return Err(EdlError::Transition { line: 0 });
        }
        let o = tl.tracks[ti].clips.iter().find(|o| o.end() == x.at).ok_or(EdlError::Edit(EditError::Transition))?;
        let reel = &tl.source(o.src).ok_or(EdlError::Edit(EditError::NoSource))?.reel;
        let (p, r) = (timecode(o.src_out, fps), timecode(x.at, fps));
        Ok((format!("{:03}  {:<8} {:<5} {:<8} {p} {p} {r} {r}\n", num, reel, ch, "C"), format!("D    {:03}", x.dur)))
    })())
}

/// `* UNA XFADE EQUAL\n` under the incoming line of an equal-power explicit audio crossfade at `(ti, at)`; else nothing.
fn xfade_line(tl: &Timeline, ti: usize, at: i64) -> &'static str {
    if tl.audio_xfades.iter().any(|x| x.track == ti && x.at == at && x.curve == crate::Curve::EqualPower) { "* UNA XFADE EQUAL\n" } else { "" }
}

// ---- NLE3ETRIMGROW (LEDGER SR712): the `* UNA WANT` line (named tail block) ----
// `* UNA WANT <n>` is the asked length (ticks) of a transition a trim fitted below it ([`crate::Transition::want`]),
// written right after its incoming line's EASE line and only when the transition is a fit, so an EDL with no fitted
// transition writes as before and an older EDL reads unchanged. One with no video transition's incoming line above it,
// a word that is not an integer, a second WANT for one transition, or a length not above the transition's own is a
// syntax error.

/// NLE3ETRIMGROW: a `* UNA WANT <n>` line applied to the video transition whose incoming line is just above (`None`: no
/// such line); any other line is left alone.
fn want_comment(l: &str, line: usize, x: Option<&mut Transition>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA WANT ") else { return Ok(()) };
    let x = x.ok_or(EdlError::Syntax { line })?;
    let w: i64 = r.trim().parse().map_err(|_| EdlError::Syntax { line })?;
    if x.want.is_some() || w <= x.dur {
        return Err(EdlError::Syntax { line });
    }
    x.want = Some(w);
    Ok(())
}

/// NLE3ETRIMGROW: the `* UNA WANT` line of the transition on an incoming line (empty for none or one at its ask).
fn want_line(x: Option<&Transition>) -> String {
    match x.and_then(|x| x.want.filter(|&w| w != x.dur)) {
        Some(w) => format!("* UNA WANT {w}\n"),
        None => String::new(),
    }
}

// ---- NLE5DRANGESAVE (LEDGER SR723): the `* UNA MARK` line (named tail block) ----
// `* UNA MARK <in> <out>` is the document's export range ([`crate::Timeline::marks`]): each word a tick or `-` for an unset
// mark, written ONCE as the header's last line (after the FPS / SOURCE / SIZE lines, before the first event) and only when
// a mark is set, so an EDL with no marks writes as before and a CMX reader skips it as a comment. Wrong word count, a word
// that is neither an integer nor `-`, both `-`, a second MARK line, or marks [`crate::Timeline::set_marks`] refuses (a
// negative tick, in >= out) are a syntax error.

/// NLE5DRANGESAVE: a `* UNA MARK` line applied to the timeline being read; any other line is left alone.
fn mark_comment(l: &str, line: usize, tl: &mut Timeline) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA MARK ") else { return Ok(()) };
    let w: Vec<&str> = r.split_whitespace().collect();
    if w.len() != 2 || tl.marks != (None, None) {
        return Err(EdlError::Syntax { line });
    }
    let tick = |s: &str| -> Result<Option<i64>, EdlError> {
        if s == "-" { Ok(None) } else { s.parse::<i64>().map(Some).map_err(|_| EdlError::Syntax { line }) }
    };
    let m = (tick(w[0])?, tick(w[1])?);
    if m == (None, None) {
        return Err(EdlError::Syntax { line });
    }
    *tl = tl.set_marks(m).map_err(|_| EdlError::Syntax { line })?;
    Ok(())
}

/// NLE5DRANGESAVE: the header's `* UNA MARK` line (empty when no mark is set).
fn mark_line(tl: &Timeline) -> String {
    let word = |m: Option<i64>| m.map_or_else(|| String::from("-"), |t| format!("{t}"));
    match tl.marks {
        (None, None) => String::new(),
        (a, b) => format!("* UNA MARK {} {}\n", word(a), word(b)),
    }
}

// ---- STRIATCMORE (LEDGER SR964): drop-frame timecode text (named tail block) ----
// SMPTE drop-frame labels for the NTSC rates (30000/1001 at nominal 30, 60000/1001 at nominal 60): `drop` = nominal / 15
// frame NUMBERS (2 or 4) are skipped at the start of every minute except each tenth, so the label keeps wall-clock time.
// The tick is renumbered and formatted through `timecode` (ONE formatter), the frame separator `;`. The EDL still refuses
// drop-frame (`parse_tc`): this is the readout's text. Owed: NLE-TC-DROPFRAME-MODEL, NLE-TC-KERNEL.

/// STRIATCMORE (SR964): `HH:MM:SS;FF` drop-frame for tick `t` at `nominal` 30 or 60; any other nominal is [`timecode`].
pub fn timecode_drop(t: i64, nominal: u32) -> String {
    if nominal != 30 && nominal != 60 {
        return timecode(t, nominal);
    }
    let n = drop_number(t, nominal); // STRIATCTHREE (SR9030): the one renumbering (file tail)
    let mut s = timecode(n, nominal);
    if let Some(i) = s.rfind(':') {
        s.replace_range(i..i + 1, ";");
    }
    s
}

// ---- STRIATCTHREE (LEDGER SR9030): drop-frame documents (named tail block) ----
// A `FCM: DROP FRAME` EDL is translated at the text edge around the unchanged parser and writer. Read: every 11-char
// `HH:MM:SS[:;]FF` token is taken as a drop-frame label and rewritten as the non-drop label of the same tick at the nominal
// rate (`* UNA FPS`, else 30: CMX drop-frame is 29.97), the FCM line as `NON-DROP FRAME`, the line count kept; the parser
// runs at the nominal and the timeline's base becomes `1001/(nominal*1000)`. Write: a 30000/1001 or 60000/1001 timeline
// writes at its nominal and every label is relabelled through `timecode_drop`, the FCM line `DROP FRAME`. `drop_number`
// is SR964's renumbering (moved, one rule) and `drop_tick` its inverse. Other nominals keep `DropFrame`; a skipped label is
// `Timecode`. Owed: NLE-TC-NTSC24-EDL (24000/1001 has no drop-frame and no time-base line), NLE-TC-NTSC-NEW.

/// STRIATCTHREE (SR9030): `k` for an NTSC base `1001/(k*1000)`, else `None`.
pub fn ntsc_nominal(tb: crate::Timebase) -> Option<u32> {
    let k = tb.den / 1000;
    if tb.num != 1001 || tb.den % 1000 != 0 || k == 0 || k > u32::MAX as u64 { None } else { Some(k as u32) }
}

/// STRIATCTHREE (SR9030): the nominal of a drop-frame base (30000/1001 or 60000/1001), else `None`.
fn drop_nominal(tb: crate::Timebase) -> Option<u32> {
    ntsc_nominal(tb).filter(|k| *k == 30 || *k == 60)
}

/// STRIATCTHREE (SR9030): the NTSC base at nominal `k`.
fn ntsc_tb(k: u32) -> crate::Timebase {
    crate::Timebase { num: 1001, den: k as u64 * 1000 }
}

/// STRIATCTHREE (SR9030): the drop-frame label's frame number (non-drop count at `nominal`) for tick `t` (SMPTE: `nominal / 15`
/// numbers skipped each minute but every tenth); any nominal but 30 / 60 is `t`. SR964's renumbering, moved here.
pub fn drop_number(t: i64, nominal: u32) -> i64 {
    let t = t.max(0);
    if nominal != 30 && nominal != 60 {
        return t;
    }
    let nom = nominal as i64;
    let drop = nom / 15;
    let (per10, per1) = (nom * 600 - 9 * drop, nom * 60 - drop);
    let (d, m) = (t / per10, t % per10);
    t + 9 * drop * d + if m >= drop { drop * ((m - drop) / per1) } else { 0 }
}

/// STRIATCTHREE (SR9030): the tick a drop-frame label's frame number `n` names ([`drop_number`]'s inverse); `None` for a
/// skipped label (`;00` / `;01` at 30 off a tenth minute) or a negative `n`. Any nominal but 30 / 60 is `n`.
pub fn drop_tick(n: i64, nominal: u32) -> Option<i64> {
    if n < 0 {
        return None;
    }
    if nominal != 30 && nominal != 60 {
        return Some(n);
    }
    let nom = nominal as i64;
    let drop = nom / 15;
    let (mins, f) = (n / (nom * 60), n % (nom * 60));
    if mins % 10 != 0 && f < drop {
        return None;
    }
    Some(n - drop * (mins - mins / 10))
}

/// STRIATCTHREE (SR9030): the one token walker: every line but `TITLE:` split on ' ' (runs kept), each 11-char
/// `HH:MM:SS[:;]FF` token through `f` (its 1-based line), the `FCM:` line through `fcm`; the line count is kept.
fn relabel(text: &str, fcm: &str, mut f: impl FnMut(&str, usize) -> Result<String, EdlError>) -> Result<String, EdlError> {
    let shaped = |w: &str| {
        let b = w.as_bytes();
        b.len() == 11 && b[2] == b':' && b[5] == b':' && (b[8] == b':' || b[8] == b';') && [0, 1, 3, 4, 6, 7, 9, 10].iter().all(|&i| b[i].is_ascii_digit())
    };
    let mut out = String::with_capacity(text.len());
    for (i, l) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let l = l.strip_suffix('\r').unwrap_or(l);
        let t = l.trim();
        if t.starts_with("FCM:") {
            out.push_str(fcm);
            continue;
        }
        if t.starts_with("TITLE:") {
            out.push_str(l);
            continue;
        }
        let mut words: Vec<String> = Vec::new();
        for w in l.split(' ') {
            words.push(if shaped(w) { f(w, i + 1)? } else { String::from(w) });
        }
        out.push_str(&words.join(" "));
    }
    Ok(out)
}

/// STRIATCTHREE (SR9030): a `FCM: DROP FRAME` text as its non-drop twin and the nominal it is read at (`* UNA FPS`, else 30);
/// `None` for any other text. A nominal but 30 / 60 is `DropFrame` (the FCM line); a skipped or malformed label is `Timecode`.
fn drop_read(text: &str, _fps_if_absent: u32) -> Result<Option<(String, u32)>, EdlError> {
    let Some(fl) = text.lines().position(|l| l.trim().strip_prefix("FCM:").map(str::trim) == Some("DROP FRAME")) else { return Ok(None) };
    let mut nominal = 30u32;
    for l in text.lines() {
        if let Some(r) = l.trim().strip_prefix("* UNA FPS ") {
            nominal = r.trim().parse().map_err(|_| EdlError::Fps)?;
        }
    }
    if nominal != 30 && nominal != 60 {
        return Err(EdlError::DropFrame { line: fl + 1 });
    }
    let nom = nominal as i64;
    relabel(text, "FCM: NON-DROP FRAME", |w, line| {
        let b = w.as_bytes();
        let num = |i: usize| ((b[i] - b'0') * 10 + (b[i + 1] - b'0')) as i64;
        let (hh, mm, ss, ff) = (num(0), num(3), num(6), num(9));
        if mm >= 60 || ss >= 60 || ff >= nom {
            return Err(EdlError::Timecode { line });
        }
        let t = drop_tick(((hh * 60 + mm) * 60 + ss) * nom + ff, nominal).ok_or(EdlError::Timecode { line })?;
        Ok(timecode(t, nominal))
    })
    .map(|s| Some((s, nominal)))
}

/// STRIATCTHREE (SR9030): `write`'s text for `tl`: unchanged for a `1/n` base; for a drop-frame base every label (a tick at the
/// nominal) relabelled through [`timecode_drop`] and the FCM line `FCM: DROP FRAME`.
fn drop_write(s: String, tl: &Timeline) -> String {
    let Some(nominal) = drop_nominal(tl.tb).filter(|_| tl.fps().is_none()) else { return s };
    let nom = nominal as i64;
    relabel(&s, "FCM: DROP FRAME", |w, _| {
        let b = w.as_bytes();
        let num = |i: usize| ((b[i] - b'0') * 10 + (b[i + 1] - b'0')) as i64;
        Ok(timecode_drop(((num(0) * 60 + num(3)) * 60 + num(6)) * nom + num(9), nominal))
    })
    .unwrap_or(s)
}

// ---- STRIADROPFRAMEFACE (LEDGER SR9078): typed timecode entry (named tail block) ----
// THE reader of a timecode a person types (the face's `in` / `out <tc>` and `goto <tc>`): a bare integer is a tick count;
// on a 30000/1001 or 60000/1001 base `HH:MM:SS[:;]FF` is the drop-frame label (either separator, as `drop_read`) through
// `drop_tick`, a dropped number refused by name; on any other base a `;` is refused by name and `parse_tc` reads at the
// ruler's rate (`fps`, an NTSC base's nominal, else 25). Owed: NLE-TC-ENTRY-SIBLINGS (typed lengths that call `parse_tc`).

/// STRIADROPFRAMEFACE (SR9078): the tick a typed `s` names on `tl` (`HH:MM:SS:FF`, drop-frame `HH:MM:SS;FF` on a drop-frame
/// base, or a frame count); the refusal's text names why.
pub fn tc_entry(s: &str, tl: &Timeline) -> Result<i64, String> {
    let s = s.trim();
    let shape = || format!("{s} is not HH:MM:SS:FF or a frame count");
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
        return s.parse::<i64>().map_err(|_| shape());
    }
    if let Some(k) = drop_nominal(tl.tb).filter(|_| tl.fps().is_none()) {
        let last = s.rfind(|c: char| c == ':' || c == ';');
        if s.find(';').is_some_and(|i| Some(i) != last) {
            return Err(shape());
        }
        let p: Vec<&str> = s.split(|c: char| c == ':' || c == ';').collect();
        if p.len() != 4 || p.iter().any(|x| x.is_empty() || x.len() > 4 || !x.bytes().all(|b| b.is_ascii_digit())) {
            return Err(shape());
        }
        let n: Vec<i64> = p.iter().map(|x| x.parse::<i64>().unwrap_or(-1)).collect();
        let nom = k as i64;
        if n[1] >= 60 || n[2] >= 60 || n[3] >= nom || n.iter().any(|&x| x < 0) {
            return Err(shape());
        }
        let skipped = nom / 15 - 1;
        return drop_tick(((n[0] * 60 + n[1]) * 60 + n[2]) * nom + n[3], k)
            .ok_or_else(|| format!("{s} is a dropped drop-frame number (no frame carries it: ;00-;{skipped:02} are skipped each minute but every tenth)"));
    }
    if s.contains(';') {
        return Err(format!("{s}: `;` is drop-frame timecode, read only on a 29.97 / 59.94 timeline"));
    }
    let rate = tl.fps().or(ntsc_nominal(tl.tb)).unwrap_or(25).max(1);
    parse_tc(s, rate, 0).map_err(|_| shape())
}

// ---- STRIAGOTOMORE (LEDGER SR9097): the signed typed timecode (named tail block) ----
// `tc_delta` is `tc_entry` with an optional leading sign: a relative `goto +<tc>` / `goto -<tc>` and the face's timecode
// amounts (`slip` / `slide <tc>`, `rtrim in|out <tc>`) read through it. One sign only; the rest is `tc_entry`'s, refusals and all.

/// STRIAGOTOMORE (SR9097): the signed tick count a typed `s` names on `tl` (`+<tc>`, `-<tc>` or a bare `tc_entry` text).
pub fn tc_delta(s: &str, tl: &Timeline) -> Result<i64, String> {
    let s = s.trim();
    match s.as_bytes().first() {
        Some(b'+') => tc_entry(&s[1..], tl),
        Some(b'-') => tc_entry(&s[1..], tl).map(|t| -t),
        _ => tc_entry(s, tl),
    }
}

// ---- STRIAENTRYWORDS (LEDGER SR9169): the transition codes as consts, and every code the parser takes (named tail block) ----
// `transition_kind` (the parser) and `code_field` (the writer) read `DISSOLVE_CODE` / `WIPE_PREFIX`; `kind_codes` lists every
// code a `kind <code>` word takes by filtering candidates through `transition_kind` itself (no copied wipe list): `D`, then
// each built wipe in ascending SMPTE code (the order `EditorState::cycle_transition_kind` steps). The host face's Tab
// completion (`stria::nle_face` `WordList::Kind`) reads it.

/// STRIAENTRYWORDS (SR9169): the CMX dissolve code.
pub const DISSOLVE_CODE: &str = "D";
/// STRIAENTRYWORDS (SR9169): the CMX wipe code's prefix (followed by the three-digit SMPTE code).
pub const WIPE_PREFIX: char = 'W';

/// STRIAENTRYWORDS (SR9169): every transition code `kind <code>` takes, in the cycle's order.
pub fn kind_codes() -> Vec<String> {
    core::iter::once(String::from(DISSOLVE_CODE))
        .chain((1..=999u16).map(|c| format!("{}{:03}", WIPE_PREFIX, c)))
        .filter(|s| matches!(transition_kind(s), Some(Some(_))))
        .collect()
}

#[cfg(test)]
mod striaentrywords_tests {
    use super::*;

    /// Each code parses to a kind; `D` first, then one per built wipe in ascending code; `C` (a cut) is not one.
    #[test]
    fn striaentrywords_kind_codes_parse() {
        let codes = kind_codes();
        assert_eq!(codes.first().map(String::as_str), Some("D"));
        assert!(codes.iter().all(|c| matches!(transition_kind(c), Some(Some(_)))));
        let built = (1..=999u16).filter_map(WipeDir::from_code).count();
        assert_eq!(codes.len(), 1 + built);
        assert!(codes.contains(&String::from("W001")) && !codes.contains(&String::from("C")));
    }
}
