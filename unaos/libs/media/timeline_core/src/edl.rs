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
    /// The timeline's time base is not `1/fps` or an NTSC `1001/(fps*1000)` (write), or the FPS comment is malformed or zero (parse).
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
    let mut out = String::new(); timecode_in(&mut out, t, fps); out // STRIAPERFTHREE (SR9037): the one grammar is `timecode_in` (file tail)
}

/// Ticks for `HH:MM:SS:FF` at `fps`.
pub fn parse_tc(s: &str, fps: u32, line: usize) -> Result<i64, EdlError> { // STRIAPLAYAROUNDTC (SR9465): pub, the stria face reads a play-around timecode through it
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

pub(crate) fn channel(s: &str) -> Option<(Kind, usize)> { // STRIATRACKGAINKEYSNEXT (SR983): pub(crate), `Timeline::track_named` reads it; STRIACLIPSTOTRACK (SR9381): the editor's `clips-to <label>` reads its label here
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

pub fn reel_ok(r: &str) -> bool { // STRIASEQIMPORT (SR9122): the face's `seq` word checks a new reel's name by this one CMX rule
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
    let mut sizes: Vec<(&str, SizePolicy, usize)> = Vec::new(); let mut srcmarks: Vec<(&str, (Option<i64>, Option<i64>), usize)> = Vec::new(); // STRIASOURCEMARKSDOC (SR9180): each `* UNA SRCMARK` read, applied once every source exists (file tail)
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
            thrumarks_comment(l, line, &mut tl)?; // STRIACLIPTHROUGHMARKSAVE (SR9913): `* UNA THROUGHMARKS` (file tail)
            mediapath_comment(l, line, &mut tl)?; // STRIAWATCHRELINKSAVE (SR9931): `* UNA MEDIAPATH` (file tail)
            title_comment(l, line, &mut tl)?; titlestyle_comment(l, line, &mut tl)?; seqrate_comment(l, line, &mut tl)?; seqholes_comment(l, line, &mut tl)?; seqpath_comment(l, line, &mut tl)?; sourcemon_comment(l, line, &mut tl)?; srcmark_comment(l, line, &mut srcmarks)?; mark_comment(l, line, &mut tl)?; if let Some(r) = l.strip_prefix("* UNA SIZE ") { // STRIASOURCEMARKSDOC (SR9180): `* UNA SRCMARK` (file tail); STRIASOURCEKEPT (SR9206): `* UNA SOURCEMON` (file tail)
                sizes.push(size_comment(r, line)?);
            }
            want_comment(l, line, last_trans.and_then(|i| trans.get_mut(i)).filter(|x| x.0 == Kind::Video).map(|x| &mut x.2))?; if let Some(r) = l.strip_prefix("* UNA EASE ") {
                ease_comment(r, line, last_trans.and_then(|i| trans.get_mut(i)).map(|x| &mut x.2))?; // NLEWIPES (SR679)
            }
            xease_comment(l, line, cur.and_then(|i| events.get_mut(i)).filter(|e| e.1 == Kind::Video).map(|e| &mut e.3))?; xkey_comment(l, line, cur.and_then(|i| events.get_mut(i)).filter(|e| e.1 == Kind::Video).map(|e| &mut e.3))?; xform_comment(l, line, cur.and_then(|i| events.get_mut(i)).filter(|e| e.1 == Kind::Video).map(|e| &mut e.3))?; crop_comment(l, line, cur.and_then(|i| events.get_mut(i)).filter(|e| e.1 == Kind::Video).map(|e| &mut e.3))?; group_comment(l, line, cur.and_then(|i| events.get_mut(i)).map(|e| &mut e.3))?; pan_comment(l, line, cur.and_then(|i| events.get_mut(i)).map(|e| &mut e.3))?; pankeys_comment(l, fps, line, cur.and_then(|i| events.get_mut(i)).map(|e| &mut e.3))?; if l.starts_with("* UNA GAIN ") || l.starts_with("* UNA FADE ") { // STRIACLIPLINK (SR863): `* UNA GROUP` (file tail) // STRIAPAN (SR861): the `* UNA PAN` line (file tail)
                audio_comment(l, fps, line, cur.and_then(|i| events.get_mut(i)).map(|e| &mut e.3))?;
            }
            pitch_comment(l, line, cur.and_then(|i| events.get_mut(i)).map(|e| &mut e.3))?; // STRIASPEEDPITCHPRESERVE (SR9921): `* UNA PITCH` (file tail)
            export_knob_comment(l, line, &mut tl)?; // STRIAEXPORTPRESETOPTS (SR9917): `* UNA EXPORTKNOB` after its preset's `* UNA EXPORT` line (file tail)
            marker_comment(l, fps, line, &mut tl)?; marker_style_comment(l, fps, line, &mut tl)?; off_comment(l, line, cur.and_then(|i| events.get_mut(i)).map(|e| &mut e.3))?; label_comment(l, line, cur.and_then(|i| events.get_mut(i)).map(|e| &mut e.3))?; alpha_comment(l, line, cur.and_then(|i| events.get_mut(i)).map(|e| &mut e.3))?; grade_comment(l, line, cur.and_then(|i| events.get_mut(i)).map(|e| &mut e.3))?; alpha_keys_comment(l, line, cur.and_then(|i| events.get_mut(i)).map(|e| &mut e.3))?; genv_comment(l, fps, line, cur.and_then(|i| events.get_mut(i)).map(|e| &mut e.3))?; export_comment(l, line, &mut tl)?; name_comment(l, line, cur.and_then(|i| events.get_mut(i)).map(|e| &mut e.3))?; if l.starts_with("* UNA XFADE") { // STRIACOLORLIFT (SR869): `* UNA COLOR` (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `* UNA MCOLOUR` / `* UNA MRANGE` (file tail); STRIAEXPORTPRESET (SR9198): `* UNA EXPORT` (file tail)
                xfade_comment(l, line, xq.map(|k| trans[k].5), &mut eq)?; // NLEXFADEPOWER (SR678)
            }
            continue;
        }
        if l.starts_with("M2 ") { m2_comment(text, i, l, fps, line, cur.and_then(|k| events.get_mut(k)).map(|e| &mut e.3))?; continue; } let w: Vec<&str> = l.split_whitespace().collect(); // STRIACLIPSPEED (SR829): the CMX M2 speed line under its event (file tail)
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
        if tc[3] - tc[2] != tc[1] - tc[0] && !m2_next(text, i) { // STRIACLIPSPEED (SR829): a rated event's spans differ; its M2 line checks them (file tail)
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
    let nv = events.iter().filter(|e| e.1 == Kind::Video).map(|e| e.2).max().unwrap_or(0).max(track_counts(text)?.0); // STRIATRACKADDREMOVE (SR856): `* UNA TRACKS` is a floor (file tail)
    let na = events.iter().filter(|e| e.1 == Kind::Audio).map(|e| e.2).max().unwrap_or(0).max(track_counts(text)?.1); // STRIATRACKADDREMOVE (SR856)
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
    track_flags(text, &mut tl)?; // STRIATRACKMUTESOLO (SR837): the `* UNA MUTE` / `* UNA SOLO` lines, once the tracks exist (file tail)
    track_gains(text, &mut tl)?; // STRIATRACKGAIN (SR864): the `* UNA TGAIN` lines, once the tracks exist (file tail)
    if dropped.is_some() || ntsc_read(text)? { tl.tb = ntsc_tb(fps); } tl = srcmark_apply(tl, &srcmarks)?; track_locks(text, &mut tl)?; tl.validate().map_err(EdlError::Edit)?; // STRIATCTHREE (SR9030): the drop-frame document's NTSC base (file tail); STRIATCNTSC24EDL (SR9966): or a `* UNA NTSC` document's (file tail); STRIASOURCEMARKSDOC (SR9180): each reel's own marks (file tail); STRIATRACKLOCK (SR9200): the `* UNA LOCK` lines, once the tracks exist (file tail)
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
    let fps = tl.fps().or(ntsc_nominal(tl.tb)).ok_or(EdlError::Fps)?; // STRIATCTHREE (SR9030): an NTSC 30 / 60 base writes at its nominal (file tail); STRIATCNTSC24EDL (SR9966): any NTSC base does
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
        s.push_str(&title_line(src)); s.push_str(&titlestyle_line(src)); s.push_str(&seqrate_line(src)); s.push_str(&seqholes_line(src)); s.push_str(&seqpath_line(src)); // STRIATITLECLIP (SR828): a title source's `* UNA TITLE` line, right after its SOURCE (file tail); STRIAFREEZETHREE (SR9029): its `* UNA TITLESTYLE` line after it (file tail); STRIASEQRATEEDL (SR9053): a sequence reel's `* UNA SEQRATE` line after its TITLE line; STRIASEQHOLES (SR9137): a sequence reel's `* UNA SEQHOLES` line after its SEQRATE line; STRIASEQPATH (SR9144): a sequence reel's `* UNA SEQPATH` line after SEQRATE (file tail)
        s.push_str(&mediapath_line(src)); // STRIAWATCHRELINKSAVE (SR9931): a relinked movie reel's `* UNA MEDIAPATH` line after its SEQPATH line (file tail)
    }
    s.push_str(&mark_line(tl)); s.push_str(&srcmark_lines(tl)); s.push_str(&marker_lines(tl, fps)); s.push_str(&marker_style_lines(tl, fps)); s.push_str(&export_lines(tl)); s.push_str(&sourcemon_line(tl)); s.push('\n'); s.insert_str(s.len() - 1, &tracks_line(tl)); s.insert_str(s.len() - 1, &lock_lines(tl)); // NLE5DRANGESAVE (SR723): the document's `* UNA MARK` line, last in the header (file tail); STRIASOURCEMARKSDOC (SR9180): then each marked reel's `* UNA SRCMARK` (file tail); STRIAEXPORTPRESET (SR9198): one `* UNA EXPORT` line per preset after the marker lines (file tail); STRIASOURCEKEPT (SR9206): then the `* UNA SOURCEMON` line (file tail); STRIATRACKLOCK (SR9200): the locked tracks' `* UNA LOCK` lines before the header's blank line (file tail)
    s.insert_str(s.len() - 1, &thrumarks_line(tl)); // STRIACLIPTHROUGHMARKSAVE (SR9913): the `* UNA THROUGHMARKS` line before the header's blank line (file tail)
    s.insert_str(s.len() - 1, &flag_lines(tl, "MUTE", |t| t.muted)); // STRIATRACKMUTESOLO (SR837): the muted tracks' `* UNA MUTE` lines, before the header's blank line (file tail)
    s.insert_str(s.len() - 1, &flag_lines(tl, "SOLO", |t| t.solo)); // STRIATRACKMUTESOLO (SR837): the soloed tracks' `* UNA SOLO` lines (file tail); STRIAMARKERS (SR835): one `* UNA MARKER` line per marker after it (file tail); STRIATRACKADDREMOVE (SR856): `* UNA TRACKS` when a kind has an empty trailing track (file tail)
    s.insert_str(s.len() - 1, &tgain_lines(tl)); // STRIATRACKGAIN (SR864): the gained tracks' `* UNA TGAIN` lines, last in the header (file tail)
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
        let ch = if num == 1 { String::from(k) } else { tl.track_label(*ti) }; // STRIATRACKLABEL (SR9248): the numbered channel is the one track label (lib.rs tail); track one keeps CMX's bare letter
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
        s.push_str(&m2_line(reel, c, fps)); s.push_str(&ease_line(tl.tracks[*ti].transitions.iter().find(|x| x.at == c.at))); s.push_str(&want_line(tl.tracks[*ti].transitions.iter().find(|x| x.at == c.at))); // NLEWIPES (SR679)
        s.push_str(&crop_line(c)); s.push_str(&xform_line(c)); s.push_str(&xkey_lines(c)); s.push_str(&xease_line(c)); if c.gain_cdb != 0 {
            s.push_str(&format!("* UNA GAIN {}\n", c.gain_cdb));
        }
        if c.fade_in != 0 || c.fade_out != 0 {
            s.push_str(&format!("* UNA FADE {} {}\n", timecode(c.fade_in, fps), timecode(c.fade_out, fps)));
        }
        s.push_str(&grade_line(c)); s.push_str(&pan_line(c)); s.push_str(&pankeys_line(c, fps)); s.push_str(xfade_line(tl, *ti, c.at)); s.push_str(&alpha_line(c)); s.push_str(&group_line(c)); s.push_str(&alpha_keys_line(c)); s.push_str(&genv_line(c, fps)); s.push_str(off_line(c)); s.push_str(&label_line(c)); s.push_str(&name_line(c)); // STRIACLIPLINK (SR863): `* UNA GROUP` (file tail); STRIACOLORLIFT (SR869): the clip's `* UNA COLOR` line (file tail); NLEXFADEPOWER (SR678); STRIAOPACITY (SR868): `* UNA ALPHA` (file tail); STRIAPAN (SR861): `* UNA PAN` (file tail); STRIAOPACITYKEYS (SR9048): `* UNA ALPHAKEYS` (file tail); STRIAGAINENVELOPE (SR9047): the clip's `* UNA GENV` line (file tail); STRIACLIPDISABLE (SR9199): `* UNA OFF` (file tail); STRIACLIPLABEL (SR9203): `* UNA LABEL` (file tail); STRIACLIPNAME (SR9221): `* UNA NAME` (file tail)
        s.push_str(pitch_line(c)); // STRIASPEEDPITCHPRESERVE (SR9921): `* UNA PITCH` (file tail)
    }
    Ok(ntsc_write(drop_write(s, tl), tl)) // STRIATCTHREE (SR9030): an NTSC 30 / 60 timeline's labels become drop-frame (file tail); STRIATCNTSC24EDL (SR9966): any other NTSC base gains `* UNA NTSC` (file tail)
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
    format!("{:<4} {:03}", kind_code(x.kind), x.dur) // STRIAHISTORYNAMES (SR9106): the code text is the one `kind_code` (file tail)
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

// ---- STRIATITLECLIP (LEDGER SR828): the `* UNA TITLE` line (named tail block) ----
// `* UNA TITLE <reel> "<text>"` is a generated title source's text ([`crate::Source::title`]), written right after that
// reel's `* UNA SOURCE` (and SIZE) line and only for a titled source, so an EDL with no title writes as before. The text is
// quoted: `\` -> `\\`, `"` -> `\"`, LF -> `\n`, CR -> `\r`. A TITLE line naming a reel no SOURCE line above it declared, a
// second TITLE for one reel, or a malformed quote (an unknown escape, no closing quote, words after it) is a syntax error.

/// STRIATITLECLIP: a `* UNA TITLE` line applied to its (already declared) source; any other line is left alone.
fn title_comment(l: &str, line: usize, tl: &mut Timeline) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA TITLE ") else { return Ok(()) };
    let (reel, q) = r.split_once(' ').ok_or(EdlError::Syntax { line })?;
    let text = unquote(q).ok_or(EdlError::Syntax { line })?;
    let src = tl.sources.iter_mut().find(|s| s.reel == reel).filter(|s| s.title.is_none()).ok_or(EdlError::Syntax { line })?;
    src.title = Some(text);
    Ok(())
}

/// STRIATITLECLIP: a source's `* UNA TITLE` line (empty for a media reel).
fn title_line(src: &crate::Source) -> String {
    match &src.title {
        Some(t) => format!("* UNA TITLE {} {}\n", src.reel, quote(t)),
        None => String::new(),
    }
}

/// STRIATITLECLIP: `text` in double quotes, `\`, `"`, LF and CR escaped (the one inverse of [`unquote`]).
fn quote(text: &str) -> String {
    let mut q = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => q.push_str("\\\\"),
            '"' => q.push_str("\\\""),
            '\n' => q.push_str("\\n"),
            '\r' => q.push_str("\\r"),
            c => q.push(c),
        }
    }
    q.push('"');
    q
}

/// STRIATITLECLIP: the text of a [`quote`]d string that is the whole of `q`; `None` for anything else.
fn unquote(q: &str) -> Option<String> {
    let mut it = q.strip_prefix('"')?.chars();
    let mut out = String::new();
    loop {
        match it.next()? {
            '"' => return it.next().is_none().then_some(out),
            '\\' => out.push(match it.next()? {
                '\\' => '\\',
                '"' => '"',
                'n' => '\n',
                'r' => '\r',
                _ => return None,
            }),
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod striatitleclip_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    fn titled(text: &str) -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let t = tl.add_source("T1", 125);
        tl.sources[1].title = Some(String::from(text));
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(t, 0, 20, 10)];
        tl
    }

    #[test]
    fn striatitleclip_title_round_trips_with_quote_and_backslash() {
        let text = "He said \"hi\" \\ back\\slash";
        let tl = titled(text);
        let s = write(&tl, "TITLES").unwrap();
        assert!(s.contains("* UNA SOURCE T1 00:00:05:00\n* UNA TITLE T1 \"He said \\\"hi\\\" \\\\ back\\\\slash\"\n"), "{s}");
        let back = parse(&s, 25).unwrap();
        assert_eq!(back, tl);
        assert_eq!(back.sources[1].title.as_deref(), Some(text));
        assert_eq!(write(&back, "TITLES").unwrap(), s, "write(parse(write)) byte-identical");
    }

    #[test]
    fn striatitleclip_quote_pair_and_malformed() {
        for t in ["", "plain", "a\"b", "c\\d", "line\nbreak\rcr", "  spaced  ", "\u{00e9}t\u{00e9}"] {
            assert_eq!(unquote(&quote(t)).as_deref(), Some(t), "{t:?}");
        }
        for bad in ["", "plain", "\"open", "\"x\" tail", "\"bad\\q\"", "\"end\\\"", "x\"y\""] {
            assert_eq!(unquote(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn striatitleclip_bad_title_lines_are_syntax() {
        let good = write(&titled("Hello"), "T").unwrap();
        let unknown = good.replace("* UNA TITLE T1", "* UNA TITLE T9");
        assert!(matches!(parse(&unknown, 25), Err(EdlError::Syntax { .. })), "unknown reel");
        let twice = good.replace("* UNA TITLE T1 \"Hello\"\n", "* UNA TITLE T1 \"Hello\"\n* UNA TITLE T1 \"Again\"\n");
        assert!(matches!(parse(&twice, 25), Err(EdlError::Syntax { .. })), "second title");
        let bad = good.replace("\"Hello\"", "\"Hello");
        assert!(matches!(parse(&bad, 25), Err(EdlError::Syntax { .. })), "bad quote");
        let first = good.replace("* UNA SOURCE T1 00:00:05:00\n* UNA TITLE T1 \"Hello\"\n", "* UNA TITLE T1 \"Hello\"\n* UNA SOURCE T1 00:00:05:00\n");
        assert!(matches!(parse(&first, 25), Err(EdlError::Syntax { .. })), "title before its source");
    }

    #[test]
    fn striatitleclip_no_title_writes_no_title_line() {
        let mut tl = titled("x");
        tl.sources[1].title = None;
        let s = write(&tl, "T").unwrap();
        assert!(!s.contains("UNA TITLE"), "{s}");
        assert_eq!(parse(&s, 25).unwrap().sources[1].title, None);
    }
}

// ---- STRIATRACKMUTESOLO (LEDGER SR837): the `* UNA MUTE` / `* UNA SOLO` lines (named tail block) ----
// `* UNA MUTE <ch>` / `* UNA SOLO <ch>` set a track's [`crate::Track::muted`] / [`crate::Track::solo`]; `<ch>` is the
// event channel word (`V`, `V2`..`V9`, `A`, `A2`..`A9`; `V1` / `A1` read too). One line per flagged track, MUTE lines then
// SOLO lines, written last in the header (after `* UNA MARK`, before the blank line) and only when a flag is set, so an
// EDL with no flag writes as before. A flag is written only for a track the EDL carries (a track of its kind at or after it
// holds a clip, or any track once `* UNA TRACKS` is written: SR9946's `recreated`), so `write(parse(write(tl)))` stays
// byte-identical. Read once the tracks exist; refused as a syntax error: not exactly one word, an unknown channel, a channel
// naming no track, the same word twice for one track.

/// STRIATRACKMUTESOLO: the header's lines for every carried track `pick` flags: `* UNA <word> <ch>\n` each.
fn flag_lines(tl: &Timeline, word: &str, pick: fn(&crate::Track) -> bool) -> String {
    let mut s = String::new();
    for (ti, t) in tl.tracks.iter().enumerate() {
        if let Some(ch) = carried_ch(tl, ti).filter(|_| pick(t)) {
            s.push_str(&format!("* UNA {word} {ch}\n"));
        }
    }
    s
}

/// STRIATRACKMUTESOLO / STRIATRACKGAIN (SR864, lifted here so both header writers share it): track `ti`'s event channel
/// word (`V`, `V2`, `A`, `A2` ...) when the EDL carries the track (a track of its kind at or after it holds a clip: the
/// reader makes tracks up to the highest channel an event names, and every track once `* UNA TRACKS` is written: [`recreated`]); `None` for a track the reader would not re-create.
fn carried_ch(tl: &Timeline, ti: usize) -> Option<String> {
    let t = tl.tracks.get(ti)?;
    if !recreated(tl, ti) { // STRIATRACKLOCKEMPTY (SR9946): NLE-TRACKS-FLAGS, an empty trailing track's MUTE / SOLO / TGAIN is written (file tail)
        return None;
    }
    let num = tl.track_number(ti).unwrap_or(1);
    let k = if t.kind == Kind::Video { "V" } else { "A" };
    Some(if num == 1 { String::from(k) } else { format!("{k}{num}") })
}

/// STRIATRACKMUTESOLO: the post-pass over `text` applying every `* UNA MUTE` / `* UNA SOLO` line to `tl` (its two arms).
fn track_flags(text: &str, tl: &mut Timeline) -> Result<(), EdlError> {
    let mut seen: Vec<(bool, usize)> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let l = raw.trim();
        let (solo, r) = match (l.strip_prefix("* UNA MUTE "), l.strip_prefix("* UNA SOLO ")) {
            (Some(r), _) => (false, r),
            (_, Some(r)) => (true, r),
            _ => continue,
        };
        let w: Vec<&str> = r.split_whitespace().collect();
        if w.len() != 1 {
            return Err(EdlError::Syntax { line });
        }
        let ti = tl.track_named(w[0]).ok_or(EdlError::Syntax { line })?; // STRIATRACKGAINTHREE (SR9024): THE named-track lookup
        if seen.contains(&(solo, ti)) {
            return Err(EdlError::Syntax { line });
        }
        seen.push((solo, ti));
        let t = &tl.tracks[ti];
        let (m, s) = if solo { (t.muted, true) } else { (true, t.solo) };
        *tl = tl.set_track_flags(ti, m, s).map_err(|_| EdlError::Syntax { line })?;
    }
    Ok(())
}

#[cfg(test)]
mod striatrackmutesolo_tests {
    use super::*;

    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        for k in [Kind::Video, Kind::Video, Kind::Audio, Kind::Audio] {
            let t = tl.add_track(k);
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        }
        tl
    }

    /// M3: a muted A2 and a soloed V round trip; the lines sit last in the header; write(parse(write)) is byte-identical;
    /// a timeline with no flag writes no line (the goldens' bytes).
    #[test]
    fn striatrackmutesolo_edl_round_trip() {
        let plain = write(&tl(), "T").unwrap();
        assert!(!plain.contains("* UNA MUTE") && !plain.contains("* UNA SOLO"));
        let f = tl().set_track_flags(3, true, false).unwrap().set_track_flags(0, false, true).unwrap();
        let text = write(&f, "T").unwrap();
        assert!(text.contains("* UNA SOURCE A 00:00:02:00\n* UNA MUTE A2\n* UNA SOLO V\n\n001"), "{text}");
        let back = parse(&text, 25).unwrap();
        assert_eq!(back, f);
        assert_eq!(write(&back, "T").unwrap(), text);
        assert_eq!(plain.replace("\n\n001", "\n* UNA MUTE A2\n* UNA SOLO V\n\n001"), text, "only the two lines differ");
    }

    /// M3: each refusal names its line; an empty trailing track's flag is written after `* UNA TRACKS` (SR9946: the reader re-creates it).
    #[test]
    fn striatrackmutesolo_edl_refusals() {
        let text = write(&tl(), "T").unwrap();
        let with = |extra: &str| parse(&text.replace("\n\n001", &format!("\n{extra}\n\n001")), 25);
        let at = text.lines().position(|l| l.is_empty()).unwrap() + 1;
        assert_eq!(with("* UNA MUTE"), Ok(tl()), "no space after the word: not this line (a comment)");
        assert_eq!(with("* UNA MUTE A A2"), Err(EdlError::Syntax { line: at }));
        assert_eq!(with("* UNA SOLO X"), Err(EdlError::Syntax { line: at }));
        assert_eq!(with("* UNA MUTE A3"), Err(EdlError::Syntax { line: at }));
        assert_eq!(with("* UNA MUTE V2\n* UNA MUTE V2"), Err(EdlError::Syntax { line: at + 1 }));
        assert_eq!(with("* UNA MUTE V1\n* UNA SOLO V1").map(|t| (t.tracks[0].muted, t.tracks[0].solo)), Ok((true, true)));
        let mut empty = tl();
        let t = empty.add_track(Kind::Audio);
        empty = empty.set_track_flags(t, true, false).unwrap();
        { let body = |s: String| s.lines().filter(|l| !l.starts_with("* UNA TRACKS")).map(alloc::string::String::from).collect::<Vec<_>>(); assert_eq!(body(write(&empty, "T").unwrap()), body(write(&tl(), "T").unwrap().replace("\n\n001", "\n* UNA TRACKS 2 3\n* UNA MUTE A3\n\n001"))); } // SR9837 (b): the fold's writer names the empty track's layout on `* UNA TRACKS` (SR856 STRIATRACKADDREMOVE); the flags / gain are still not written; was: assert_eq!(write(&empty, "T").unwrap(), write(&tl(), "T").unwrap()); // STRIATRACKLOCKEMPTY (SR9946): moved in place, the empty A3's MUTE is now written
    }
}

// ---- STRIACLIPSPEED (LEDGER SR829): the CMX 3600 `M2` motion-memory line (named tail block) ----
// A clip at a rate other than 1x writes ONE line directly under its event line: `M2   <reel> <speed> <source in>`, the
// speed being fps x rate written EXACTLY (`{:03}` integer part, then every decimal digit the 2^-16 fraction needs, at least
// one: `050.0` is 2x at 25 fps, `037.5` 1.5x, `012.5` 0.5x), so `write(parse(write))` stays byte-identical; a 1x clip writes
// none, so every 1x EDL writes as before. The event line keeps source in / out = the source and record in / out = the
// timeline (`at`, `end()`), so a rated event's spans differ: that is accepted only when an M2 line follows it directly, and
// the M2 line checks `len()` at its rate against the record span (`Duration`, at the event's line). Refused by name: an M2
// line not directly under an event that made a clip (none, a `BL`, a transition's zero-length outgoing line), another reel,
// a source in other than the event's, or an unreadable speed (`Syntax`); a `-` or zero speed (`Edit(Rate)`: no reverse, no
// dwell). A hand-written speed is read exactly and rounded once to Q16.16 (`crate::speed_q16`).

/// STRIACLIPSPEED: line `i + 1` of `text` (0-based) is an M2 line.
fn m2_next(text: &str, i: usize) -> bool {
    text.lines().nth(i + 1).is_some_and(|n| n.trim().starts_with("M2 "))
}

/// STRIACLIPSPEED: apply the M2 line `l` (0-based line `i` of `text`, 1-based `line`) to the clip of the event line directly
/// above it (`clip`: `None` when that event made no clip).
fn m2_comment(text: &str, i: usize, l: &str, fps: u32, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let c = clip.ok_or(EdlError::Syntax { line })?;
    let prev = i.checked_sub(1).and_then(|k| text.lines().nth(k)).map(str::trim).ok_or(EdlError::Syntax { line })?;
    let e: Vec<&str> = prev.split_whitespace().collect();
    if e.len() < 8 || !e[0].bytes().all(|b| b.is_ascii_digit()) {
        return Err(EdlError::Syntax { line });
    }
    let w: Vec<&str> = l.split_whitespace().collect();
    if w.len() != 4 || w[0] != "M2" || w[1] != e[1] || parse_tc(w[3], fps, line)? != c.src_in {
        return Err(EdlError::Syntax { line });
    }
    let (rev, sp) = w[2].strip_prefix('-').map_or((false, w[2]), |s| (true, s)); if sp.starts_with('-') { // STRIASPEEDREVERSE (SR9067): ONE leading `-` is a reversed clip (CMX: a negative speed plays backwards)
        return Err(EdlError::Edit(EditError::Rate));
    }
    let q = crate::speed_q16(sp, fps).ok_or(EdlError::Syntax { line })?; // STRIASPEEDREVERSE (SR9067): the magnitude
    if q == 0 {
        return Err(EdlError::Edit(EditError::Rate));
    }
    let n = e.len();
    let span = parse_tc(e[n - 1], fps, line - 1)? - parse_tc(e[n - 2], fps, line - 1)?;
    c.rate_q16 = q; c.reverse = rev; // STRIASPEEDREVERSE (SR9067)
    if c.len() != span {
        return Err(EdlError::Duration { line: line - 1 });
    }
    Ok(())
}

/// STRIACLIPSPEED: clip `c`'s M2 line (empty at 1x).
fn m2_line(reel: &str, c: &Clip, fps: u32) -> String {
    if c.rate_q16 == 0x1_0000 && !c.reverse { // STRIASPEEDREVERSE (SR9067): a reversed clip writes M2 at 1x too
        return String::new();
    }
    format!("M2   {:<8} {}{} {}\n", reel, if c.reverse { "-" } else { "" }, m2_speed(c.rate_q16, fps), timecode(c.src_in, fps)) // STRIASPEEDREVERSE (SR9067): the sign
}

/// STRIACLIPSPEED: `rate_q16 * fps / 0x1_0000` as an exact decimal: `{:03}` integer part, every needed decimal digit (>= 1).
fn m2_speed(rate_q16: u32, fps: u32) -> String {
    let v = rate_q16 as u64 * fps as u64;
    let mut s = format!("{:03}.", v >> 16);
    let mut r = v & 0xFFFF;
    loop {
        r *= 10;
        s.push((b'0' + (r >> 16) as u8) as char);
        r &= 0xFFFF;
        if r == 0 {
            break;
        }
    }
    s
}

#[cfg(test)]
mod striaclipspeed_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// V1 A[13,23)@0 at `rate`, A[30,40)@25; A1 A[13,23)@0 at `rate`.
    fn rated(rate: u32) -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 13, 23, 0).at_rate(rate), Clip::new(a, 30, 40, 25)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 13, 23, 0).at_rate(rate)];
        tl
    }

    #[test]
    fn striaclipspeed_m2_round_trip() {
        let tl = rated(0x2_0000);
        let s = write(&tl, "SPEED").unwrap();
        assert!(s.contains("001  A        V     C        00:00:00:13 00:00:00:23 00:00:00:00 00:00:00:05\nM2   A        050.0 00:00:00:13\n"), "{s}");
        assert_eq!(s.matches("M2 ").count(), 2, "{s}");
        let back = parse(&s, 25).unwrap();
        assert_eq!(back, tl);
        assert_eq!(write(&back, "SPEED").unwrap(), s, "write(parse(write)) byte-identical");
        for (q, word) in [(0x1_8000, "037.5"), (0x8000, "012.5"), (0x1_5555, "033.3332061767578125")] {
            let t = rated(q);
            let s = write(&t, "SPEED").unwrap();
            assert!(s.contains(&format!("M2   A        {word} 00:00:00:13\n")), "{s}");
            assert_eq!(parse(&s, 25).unwrap(), t, "{word}");
        }
        assert!(!write(&rated(0x1_0000), "SPEED").unwrap().contains("M2"), "a 1x EDL writes no M2");
        std::println!("striaclipspeed: M2 050.0 / 037.5 / 012.5 round trip byte-identical; 1x writes none");
    }

    #[test]
    fn striaclipspeed_m2_refusals_by_name() {
        let s = write(&rated(0x2_0000), "SPEED").unwrap();
        let m2 = "M2   A        050.0 00:00:00:13\n";
        let lost = s.replacen(m2, "", 1);
        assert!(matches!(parse(&lost, 25), Err(EdlError::Duration { .. })), "spans differ with no M2");
        let stray = s.replacen("* UNA SOURCE A 00:00:02:00\n", &format!("* UNA SOURCE A 00:00:02:00\n{m2}"), 1);
        assert!(matches!(parse(&stray, 25), Err(EdlError::Syntax { .. })), "an M2 under no event");
        let reel = s.replacen(m2, "M2   B        050.0 00:00:00:13\n", 1);
        assert!(matches!(parse(&reel, 25), Err(EdlError::Syntax { .. })), "another reel");
        let tc = s.replacen(m2, "M2   A        050.0 00:00:00:14\n", 1);
        assert!(matches!(parse(&tc, 25), Err(EdlError::Syntax { .. })), "another source in");
        let slow = s.replacen(m2, "M2   A        025.0 00:00:00:13\n", 1);
        assert!(matches!(parse(&slow, 25), Err(EdlError::Duration { .. })), "a speed that does not fit the record span");
        for bad in ["--050.0", "000.0", "-000.0"] { // STRIASPEEDREVERSE (SR9067): was ["-050.0", "000.0"]; `-050.0` is now a reversed 2x
            let t = s.replacen(m2, &format!("M2   A        {bad} 00:00:00:13\n"), 1);
            assert!(matches!(parse(&t, 25), Err(EdlError::Edit(EditError::Rate))), "{bad}");
        }
        let junk = s.replacen(m2, "M2   A        fast 00:00:00:13\n", 1);
        assert!(matches!(parse(&junk, 25), Err(EdlError::Syntax { .. })), "unreadable speed");
        std::println!("striaclipspeed: M2 refusals: stray/reel/tc/junk Syntax, wrong speed Duration, -/0 Rate");
    }
}

// ---- STRIAMARKERS (LEDGER SR835): the `* UNA MARKER` lines (named tail block) ----
// `* UNA MARKER <HH:MM:SS:FF> "<name>"` is one named marker ([`crate::Timeline::markers`]), one line per marker in tick order,
// written in the header right after the `* UNA MARK` line and only when markers exist, so an EDL with none writes as before
// and a CMX reader skips them as comments. The name is quoted by STRIATITLECLIP's [`quote`] / [`unquote`] (the one quote
// grammar). A bad timecode is `Timecode`; a missing or malformed quote (an unknown escape, no closing quote, words after it)
// or a second marker at one tick ([`crate::Timeline::mark`] refuses) is a syntax error.

/// STRIAMARKERS: a `* UNA MARKER` line applied to the timeline being read; any other line is left alone.
fn marker_comment(l: &str, fps: u32, line: usize, tl: &mut Timeline) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA MARKER ") else { return Ok(()) };
    let (tc, q) = r.split_once(' ').ok_or(EdlError::Syntax { line })?;
    let at = parse_tc(tc, fps, line)?;
    let name = unquote(q).ok_or(EdlError::Syntax { line })?;
    *tl = tl.mark(at, &name).map_err(|_| EdlError::Syntax { line })?;
    Ok(())
}

/// STRIAMARKERS: the header's `* UNA MARKER` lines (empty with no marker).
fn marker_lines(tl: &Timeline, fps: u32) -> String {
    tl.markers.iter().map(|m| format!("* UNA MARKER {} {}\n", timecode(m.at, fps), quote(&m.name))).collect()
}

#[cfg(test)]
mod striamarkers_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    fn cut() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl
    }

    /// STRIAMARKERS M3: two markers (one name with a quote and a backslash) round-trip byte for byte, right after the
    /// `* UNA MARK` line; a timeline with none writes no MARKER line.
    #[test]
    fn striamarkers_markers_round_trip_after_the_mark_line() {
        let plain = write(&cut(), "T").unwrap();
        assert!(!plain.contains("UNA MARKER"), "{plain}");
        assert_eq!(write(&parse(&plain, 25).unwrap(), "T").unwrap(), plain);
        let tl = cut().set_marks((Some(2), Some(18))).unwrap().mark(37, "say \"hi\" \\ there").unwrap().mark(12, "M1").unwrap();
        let s = write(&tl, "T").unwrap();
        let want = "* UNA MARK 2 18\n* UNA MARKER 00:00:00:12 \"M1\"\n* UNA MARKER 00:00:01:12 \"say \\\"hi\\\" \\\\ there\"\n\n";
        assert!(s.contains(want), "{s}");
        let back = parse(&s, 25).unwrap();
        assert_eq!(back, tl);
        assert_eq!(back.markers[1].name, "say \"hi\" \\ there");
        assert_eq!(write(&back, "T").unwrap(), s);
    }

    /// STRIAMARKERS M3: a malformed MARKER line is refused by name.
    #[test]
    fn striamarkers_malformed_marker_lines_refused() {
        let head = write(&cut(), "T").unwrap();
        let with = |l: &str| head.replacen("* UNA FPS 25\n", &format!("* UNA FPS 25\n{l}\n"), 1);
        assert_eq!(parse(&with("* UNA MARKER 00:00:00:12 M1"), 25), Err(EdlError::Syntax { line: 4 }));
        assert_eq!(parse(&with("* UNA MARKER 00:00:00:12 \"M1"), 25), Err(EdlError::Syntax { line: 4 }));
        assert_eq!(parse(&with("* UNA MARKER 00:00:00:12 \"M1\" x"), 25), Err(EdlError::Syntax { line: 4 }));
        assert_eq!(parse(&with("* UNA MARKER 00:00:00:12"), 25), Err(EdlError::Syntax { line: 4 }));
        assert_eq!(parse(&with("* UNA MARKER 00:00:0x:12 \"M1\""), 25), Err(EdlError::Timecode { line: 4 }));
        let twice = head.replacen("* UNA FPS 25\n", "* UNA FPS 25\n* UNA MARKER 00:00:00:12 \"a\"\n* UNA MARKER 00:00:00:12 \"b\"\n", 1);
        assert_eq!(parse(&twice, 25), Err(EdlError::Syntax { line: 5 }));
        let ok = parse(&with("* UNA MARKER 00:00:00:12 \"M1\""), 25).unwrap();
        assert_eq!(ok.markers, alloc::vec![crate::Marker { at: 12, name: "M1".into(), colour: 0, len: 0 }]);
    }
}

// ---- STRIAMARKERJUMPKEYSNEXT (LEDGER SR984): the `* UNA MCOLOUR` / `* UNA MRANGE` lines (named tail block) ----
// A marker's non-default colour and range length ([`crate::Marker::colour`] / `len`) are kept as their own header lines,
// written after every `* UNA MARKER` line in tick order and only when not the default, so an EDL whose markers carry
// neither writes as before: `* UNA MCOLOUR <HH:MM:SS:FF> <colour name>` and `* UNA MRANGE <HH:MM:SS:FF> <end HH:MM:SS:FF>`.
// Read after the MARKER lines they belong to. A bad timecode is `Timecode`; no marker at the tick, an unknown colour, an
// end at or before the tick, or the field already set (a second line for one marker) is a syntax error.

/// STRIAMARKERJUMPKEYSNEXT: a `* UNA MCOLOUR` / `* UNA MRANGE` line applied to the timeline being read; any other line is
/// left alone.
fn marker_style_comment(l: &str, fps: u32, line: usize, tl: &mut Timeline) -> Result<(), EdlError> {
    let (colour, r) = match (l.strip_prefix("* UNA MCOLOUR "), l.strip_prefix("* UNA MRANGE ")) {
        (Some(r), _) => (true, r),
        (None, Some(r)) => (false, r),
        (None, None) => return Ok(()),
    };
    let w: Vec<&str> = r.split_whitespace().collect();
    if w.len() != 2 {
        return Err(EdlError::Syntax { line });
    }
    let at = parse_tc(w[0], fps, line)?;
    let m = tl.marker_at(at).ok_or(EdlError::Syntax { line })?;
    let next = if colour {
        let c = crate::marker_colour(w[1]).filter(|_| m.colour == 0).ok_or(EdlError::Syntax { line })?;
        tl.colour_marker(at, c)
    } else {
        let end = parse_tc(w[1], fps, line)?;
        if m.len != 0 || end <= at {
            return Err(EdlError::Syntax { line });
        }
        tl.range_marker(at, end - at)
    };
    *tl = next.ok_or(EdlError::Syntax { line })?;
    Ok(())
}

/// STRIAMARKERJUMPKEYSNEXT: the header's `* UNA MCOLOUR` / `* UNA MRANGE` lines (empty when every marker is a plain
/// orange point).
fn marker_style_lines(tl: &Timeline, fps: u32) -> String {
    let mut s = String::new();
    for m in &tl.markers {
        if m.colour != 0 {
            s.push_str(&format!("* UNA MCOLOUR {} {}\n", timecode(m.at, fps), crate::MARKER_COLOURS[usize::from(m.colour)]));
        }
        if m.len != 0 {
            s.push_str(&format!("* UNA MRANGE {} {}\n", timecode(m.at, fps), timecode(m.at + m.len, fps)));
        }
    }
    s
}

#[cfg(test)]
mod striamarkerjumpkeysnext_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    fn cut() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.mark(12, "M1").unwrap().mark(15, "M2").unwrap()
    }

    /// STRIAMARKERJUMPKEYSNEXT M3: plain markers write no style line; a red ranged marker writes MCOLOUR then MRANGE right
    /// after the MARKER lines and round-trips byte for byte.
    #[test]
    fn striamarkerjumpkeysnext_style_lines_round_trip() {
        let plain = write(&cut(), "T").unwrap();
        assert!(!plain.contains("UNA MCOLOUR") && !plain.contains("UNA MRANGE"), "{plain}");
        let tl = cut().colour_marker(12, 1).unwrap().range_marker(12, 8).unwrap().colour_marker(15, 5).unwrap();
        let s = write(&tl, "T").unwrap();
        let want = "* UNA MARKER 00:00:00:15 \"M2\"\n* UNA MCOLOUR 00:00:00:12 red\n* UNA MRANGE 00:00:00:12 00:00:00:20\n* UNA MCOLOUR 00:00:00:15 blue\n\n";
        assert!(s.contains(want), "{s}");
        let back = parse(&s, 25).unwrap();
        assert_eq!(back, tl);
        assert_eq!(write(&back, "T").unwrap(), s);
    }

    /// STRIAMARKERJUMPKEYSNEXT M3: a malformed or orphan style line is refused by name.
    #[test]
    fn striamarkerjumpkeysnext_malformed_style_lines_refused() {
        let head = write(&cut(), "T").unwrap();
        let after = "* UNA MARKER 00:00:00:15 \"M2\"\n";
        let at = head.find(after).expect("the MARKER lines") + after.len();
        let n = head[..at].lines().count() + 1;
        let with = |l: &str| alloc::format!("{}{l}\n{}", &head[..at], &head[at..]);
        for bad in ["* UNA MCOLOUR 00:00:00:13 red", "* UNA MCOLOUR 00:00:00:12 mauve", "* UNA MCOLOUR 00:00:00:12", "* UNA MCOLOUR 00:00:00:12 red x",
                    "* UNA MRANGE 00:00:00:12 00:00:00:12", "* UNA MRANGE 00:00:00:12 00:00:00:10", "* UNA MRANGE 00:00:00:13 00:00:00:20",
                    "* UNA MCOLOUR 00:00:00:12 red\n* UNA MCOLOUR 00:00:00:12 blue", "* UNA MRANGE 00:00:00:12 00:00:00:20\n* UNA MRANGE 00:00:00:12 00:00:00:22"] {
            let line = n + bad.matches('\n').count();
            assert_eq!(parse(&with(bad), 25), Err(EdlError::Syntax { line }), "{bad}");
        }
        assert_eq!(parse(&with("* UNA MRANGE 00:00:0x:12 00:00:00:20"), 25), Err(EdlError::Timecode { line: n }));
        let ok = parse(&with("* UNA MCOLOUR 00:00:00:12 green"), 25).unwrap();
        assert_eq!(ok.marker_at(12).map(|m| (m.colour, m.len)), Some((3, 0)));
    }
}

// ---- STRIATRACKADDREMOVE (LEDGER SR856): the `* UNA TRACKS` line (named tail block) ----
// `* UNA TRACKS <nv> <na>` is the timeline's video and audio track counts. The events alone carry a kind's tracks only up
// to the highest channel an event names, so an EMPTY TRAILING track would be dropped by a save; the line is written (last
// in the header, before the blank line) ONLY when a count exceeds what the events carry, so every EDL without such a track
// writes as before. The reader takes the counts as a floor for the tracks it makes (V first, then A). Refused as a syntax
// error: not two integers, a count above `TRACKS_MAX`, a second TRACKS line.

/// STRIATRACKADDREMOVE: the `(video, audio)` floor of every `* UNA TRACKS` line in `text` (`(0, 0)` without one).
fn track_counts(text: &str) -> Result<(usize, usize), EdlError> {
    let mut got: Option<(usize, usize)> = None;
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let Some(r) = raw.trim().strip_prefix("* UNA TRACKS ") else { continue };
        let w: Vec<&str> = r.split_whitespace().collect();
        let n = |s: &str| s.parse::<usize>().ok().filter(|&n| n <= crate::TRACKS_MAX);
        let (Some(v), Some(a), 2, None) = (w.first().and_then(|s| n(s)), w.get(1).and_then(|s| n(s)), w.len(), got) else {
            return Err(EdlError::Syntax { line });
        };
        got = Some((v, a));
    }
    Ok(got.unwrap_or((0, 0)))
}

/// STRIATRACKADDREMOVE: the header's `* UNA TRACKS` line, only when a kind holds more tracks than its events carry.
fn tracks_line(tl: &Timeline) -> String {
    let count = |k: Kind| tl.tracks.iter().filter(|t| t.kind == k).count();
    let carried = |k: Kind| (0..tl.tracks.len()).filter(|&i| tl.tracks[i].kind == k && !tl.tracks[i].clips.is_empty()).filter_map(|i| tl.track_number(i)).max().unwrap_or(0);
    let (nv, na) = (count(Kind::Video), count(Kind::Audio));
    if (nv, na) == (carried(Kind::Video), carried(Kind::Audio)) {
        return String::new();
    }
    format!("* UNA TRACKS {nv} {na}\n")
}

// ---- STRIATRACKGAIN (LEDGER SR864): the `* UNA TGAIN` line (named tail block) ----
// `* UNA TGAIN <ch> <cdb>` sets a track's [`crate::Track::gain_cdb`] (centi-dB, like `* UNA GAIN`); `<ch>` is the event
// channel word (SR837's shape: `carried_ch` writes it, `channel` reads it). One line per carried track whose gain is not
// 0, in track order, written last in the header (after the MUTE / SOLO lines, before the blank line), so an EDL with no
// track gain writes as before and `write(parse(write(tl)))` stays byte-identical. Read once the tracks exist; refused as a
// syntax error: not exactly two words, an unknown channel, a channel naming no track, a gain that is not an integer or is
// outside the clip range, the same track twice.

/// STRIATRACKGAIN: the header's `* UNA TGAIN <ch> <cdb>\n` lines.
fn tgain_lines(tl: &Timeline) -> String {
    let mut s = String::new();
    for (ti, t) in tl.tracks.iter().enumerate() {
        if let Some(ch) = carried_ch(tl, ti).filter(|_| t.gain_cdb != 0) {
            s.push_str(&format!("* UNA TGAIN {ch} {}\n", t.gain_cdb));
        }
    }
    s
}

/// STRIATRACKGAIN: the post-pass over `text` applying every `* UNA TGAIN` line to `tl`.
fn track_gains(text: &str, tl: &mut Timeline) -> Result<(), EdlError> {
    let mut seen: Vec<usize> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let Some(r) = raw.trim().strip_prefix("* UNA TGAIN ") else { continue };
        let w: Vec<&str> = r.split_whitespace().collect();
        if w.len() != 2 {
            return Err(EdlError::Syntax { line });
        }
        let ti = tl.track_named(w[0]).ok_or(EdlError::Syntax { line })?; // STRIATRACKGAINTHREE (SR9024): THE named-track lookup
        let cdb: i32 = w[1].parse().map_err(|_| EdlError::Syntax { line })?;
        if seen.contains(&ti) {
            return Err(EdlError::Syntax { line });
        }
        seen.push(ti);
        *tl = tl.set_track_gain(ti, cdb).map_err(|_| EdlError::Syntax { line })?;
    }
    Ok(())
}

#[cfg(test)]
mod striatrackgain_tests {
    use super::*;

    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        for k in [Kind::Video, Kind::Audio, Kind::Audio] {
            let t = tl.add_track(k);
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        }
        tl
    }

    /// M3: A2 at -6.02 dB and A at +3 dB round trip; the lines sit last in the header (after SR837's MUTE); the second
    /// write is byte-identical; a timeline with no track gain writes no line (the goldens' bytes).
    #[test]
    fn striatrackgain_edl_round_trip() {
        let plain = write(&tl(), "T").unwrap();
        assert!(!plain.contains("* UNA TGAIN"));
        let g = tl().set_track_gain(2, -602).unwrap().set_track_gain(1, 300).unwrap().set_track_flags(2, true, false).unwrap();
        let text = write(&g, "T").unwrap();
        assert!(text.contains("* UNA MUTE A2\n* UNA TGAIN A 300\n* UNA TGAIN A2 -602\n\n001"), "{text}");
        let back = parse(&text, 25).unwrap();
        assert_eq!(back, g);
        assert_eq!(write(&back, "T").unwrap(), text);
        let only = tl().set_track_gain(2, -602).unwrap();
        assert_eq!(plain.replace("\n\n001", "\n* UNA TGAIN A2 -602\n\n001"), write(&only, "T").unwrap(), "only the one line differs");
    }

    /// M3: each refusal names its line; an empty trailing track's gain is written after `* UNA TRACKS` (SR9946: the reader re-creates it).
    #[test]
    fn striatrackgain_edl_refusals() {
        let text = write(&tl(), "T").unwrap();
        let with = |extra: &str| parse(&text.replace("\n\n001", &format!("\n{extra}\n\n001")), 25);
        let at = text.lines().position(|l| l.is_empty()).unwrap() + 1;
        assert_eq!(with("* UNA TGAIN"), Ok(tl()), "no space after the word: not this line (a comment)");
        assert_eq!(with("* UNA TGAIN A"), Err(EdlError::Syntax { line: at }));
        assert_eq!(with("* UNA TGAIN A -600 1"), Err(EdlError::Syntax { line: at }));
        assert_eq!(with("* UNA TGAIN X -600"), Err(EdlError::Syntax { line: at }));
        assert_eq!(with("* UNA TGAIN A3 -600"), Err(EdlError::Syntax { line: at }));
        assert_eq!(with("* UNA TGAIN A -6.0"), Err(EdlError::Syntax { line: at }));
        assert_eq!(with("* UNA TGAIN A 2401"), Err(EdlError::Syntax { line: at }));
        assert_eq!(with("* UNA TGAIN A2 -600\n* UNA TGAIN A2 -300"), Err(EdlError::Syntax { line: at + 1 }));
        assert_eq!(with("* UNA TGAIN A1 -600").map(|t| t.tracks[1].gain_cdb), Ok(-600));
        let mut empty = tl();
        let t = empty.add_track(Kind::Audio);
        empty = empty.set_track_gain(t, -600).unwrap();
        { let body = |s: String| s.lines().filter(|l| !l.starts_with("* UNA TRACKS")).map(alloc::string::String::from).collect::<Vec<_>>(); assert_eq!(body(write(&empty, "T").unwrap()), body(write(&tl(), "T").unwrap().replace("\n\n001", "\n* UNA TRACKS 1 3\n* UNA TGAIN A3 -600\n\n001"))); } // SR9837 (b): the fold's writer names the empty track's layout on `* UNA TRACKS` (SR856 STRIATRACKADDREMOVE); the flags / gain are still not written; was: assert_eq!(write(&empty, "T").unwrap(), write(&tl(), "T").unwrap()); // STRIATRACKLOCKEMPTY (SR9946): moved in place, the empty A3's TGAIN is now written
    }
}

// ---- STRIACROP (LEDGER SR867): the clip's `* UNA CROP` line (named tail block) ----
// `* UNA CROP <l> <t> <r> <b>` belongs to the VIDEO event line just above it (the per-clip comment shape of `* UNA GAIN`),
// four integers in 1/1000 of the frame ([`crate::Crop`]), written only when the clip has a crop, so an EDL with no crop
// writes as before. One with no video event above it (none, a `BL` event, an audio event), not four integers, a crop
// keeping no picture, or a second CROP for one event is a syntax error.

/// STRIACROP: apply a `* UNA CROP` line to the video event above it (`None`: none there); any other line is not this one.
fn crop_comment(l: &str, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA CROP ") else { return Ok(()) };
    let c = clip.ok_or(EdlError::Syntax { line })?;
    let n: Vec<Option<u16>> = r.split_whitespace().map(|x| x.parse().ok()).collect();
    let crop = match n.as_slice() {
        [Some(l), Some(t), Some(r), Some(b)] => crate::Crop { l: *l, t: *t, r: *r, b: *b },
        _ => return Err(EdlError::Syntax { line }),
    };
    if !crop.ok() || crop == crate::Crop::NONE || c.crop != crate::Crop::NONE {
        return Err(EdlError::Syntax { line });
    }
    c.crop = crop;
    Ok(())
}

/// STRIACROP: the clip's `* UNA CROP` line, or nothing when it has no crop.
fn crop_line(c: &Clip) -> String {
    if c.crop == crate::Crop::NONE {
        return String::new();
    }
    format!("* UNA CROP {} {} {} {}\n", c.crop.l, c.crop.t, c.crop.r, c.crop.b)
}

// ---- STRIAOPACITY (LEDGER SR868): the `* UNA ALPHA` line (named tail block) ----
// `* UNA ALPHA <pct>` is the event line just above's opacity ([`crate::Clip::opacity`], percent 0..=100), written after
// its GAIN / FADE / XFADE lines and only when not opaque (an opaque timeline writes what it always wrote). One with no
// event above it (or under a `BL` event), or a word that is not 0..=100, is a syntax error; on an audio event `validate`
// refuses it (`EditError::Opacity`).

/// STRIAOPACITY: a `* UNA ALPHA <pct>` line applied to the event above (`None`: no event); any other line is left alone.
fn alpha_comment(l: &str, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA ALPHA ") else { return Ok(()) };
    let c = clip.ok_or(EdlError::Syntax { line })?;
    c.opacity = r.trim().parse::<u8>().ok().filter(|&p| p <= crate::OPAQUE).ok_or(EdlError::Syntax { line })?;
    Ok(())
}

/// STRIAOPACITY: the event's `* UNA ALPHA` line (empty for an opaque clip).
fn alpha_line(c: &Clip) -> String {
    if c.opacity == crate::OPAQUE { String::new() } else { format!("* UNA ALPHA {}\n", c.opacity) }
}

// ---- STRIACLIPLINK (LEDGER SR863): the `* UNA GROUP` line (named tail block) ----
// `* UNA GROUP <n>` (n a u32 > 0) is the event's link group ([`Clip::group`]), written after the event's other UNA lines and
// only when linked (an unlinked document's text is unchanged); no event above it or a bad word is `EdlError::Syntax`.

/// STRIACLIPLINK: a `* UNA GROUP <n>` line applied to the event above it (any other line: nothing).
fn group_comment(l: &str, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA GROUP ") else { return Ok(()) };
    let c = clip.ok_or(EdlError::Syntax { line })?;
    c.group = r.trim().parse::<u32>().ok().filter(|&g| g > 0).ok_or(EdlError::Syntax { line })?;
    Ok(())
}

/// STRIACLIPLINK: the `* UNA GROUP` line of a linked clip (empty for group 0).
fn group_line(c: &Clip) -> String {
    if c.group == 0 { String::new() } else { format!("* UNA GROUP {}\n", c.group) }
}

// ---- STRIACOLORLIFT (LEDGER SR869): the `* UNA COLOR` line (named tail block) ----
// `* UNA COLOR <b> <c> <s>` is the clip's [`crate::Grade`] (three integers in 1/1000), the per-clip comment shape of
// `* UNA GAIN`: it belongs to the event line just above, is written only when not identity (every pinned EDL unchanged) and
// a later one overwrites. No event above it (or under a `BL` event) or misshapen words: `Syntax`; a value out of range or a
// graded audio event is refused by `validate` (`Edit(Grade)` / `Edit(Kind)`).

/// STRIACOLORLIFT: a `* UNA COLOR` line applied to the event above it (`None`: no event); any other line is left alone.
fn grade_comment(l: &str, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA COLOR ") else { return Ok(()) };
    let c = clip.ok_or(EdlError::Syntax { line })?;
    let w: Vec<i16> = r.split_whitespace().map(|x| x.parse::<i16>()).collect::<Result<_, _>>().map_err(|_| EdlError::Syntax { line })?;
    let [b, k, s] = w[..] else { return Err(EdlError::Syntax { line }) };
    c.grade = crate::Grade { brightness: b, contrast: k, saturation: s };
    Ok(())
}

/// STRIACOLORLIFT: the clip's `* UNA COLOR` line (empty at identity).
fn grade_line(c: &Clip) -> String {
    let g = c.grade;
    if g == crate::Grade::IDENTITY { String::new() } else { format!("* UNA COLOR {} {} {}\n", g.brightness, g.contrast, g.saturation) }
}

// ---- STRIAPAN (LEDGER SR861): the `* UNA PAN` line (named tail block) ----
// `* UNA PAN <cq8>` is the event's [`Clip::pan_cq8`] (an integer -128..=127; absent = 0, so a centred clip writes no line),
// written after `* UNA GAIN` / `* UNA FADE` and read like them onto the event line just above it.

/// STRIAPAN: a `* UNA PAN <cq8>` line applied to the event above it; any other line is not this one (`Ok`). No event
/// above, or a value that is not one i8: `Syntax`.
fn pan_comment(l: &str, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA PAN ") else { return Ok(()) };
    clip.ok_or(EdlError::Syntax { line })?.pan_cq8 = r.trim().parse().map_err(|_| EdlError::Syntax { line })?;
    Ok(())
}

/// STRIAPAN: the `* UNA PAN` line of clip `c` (empty when centred).
fn pan_line(c: &Clip) -> String {
    if c.pan_cq8 != 0 { format!("* UNA PAN {}\n", c.pan_cq8) } else { String::new() }
}

// ---- STRIAPOSITIONSCALE (LEDGER SR879): the clip's `* UNA XFORM` line (named tail block) ----
// `* UNA XFORM <x> <y> <s>` belongs to the VIDEO event line just above it (the per-clip comment shape of `* UNA CROP`),
// three integers in 1/1000 of the frame ([`crate::Xform`]), written right after the clip's CROP line and only when it is
// placed, so an EDL with no placement writes as before. One with no video event above it (none, a `BL` event, an audio
// event), not three integers, a rect off the frame, the whole frame, or a second XFORM for one event is a syntax error.

/// STRIAPOSITIONSCALE: apply a `* UNA XFORM` line to the video event above it (`None`: none there); any other line is not this one.
fn xform_comment(l: &str, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA XFORM ") else { return Ok(()) };
    let c = clip.ok_or(EdlError::Syntax { line })?;
    let n: Vec<Option<u16>> = r.split_whitespace().map(|x| x.parse().ok()).collect();
    let xf = match n.as_slice() {
        [Some(x), Some(y), Some(s)] => crate::Xform { x: *x, y: *y, s: *s },
        _ => return Err(EdlError::Syntax { line }),
    };
    if !xf.ok() || xf == crate::Xform::NONE || c.xform != crate::Xform::NONE {
        return Err(EdlError::Syntax { line });
    }
    c.xform = xf;
    Ok(())
}

/// STRIAPOSITIONSCALE: the clip's `* UNA XFORM` line, or nothing when it is not placed.
fn xform_line(c: &Clip) -> String {
    if c.xform == crate::Xform::NONE {
        return String::new();
    }
    format!("* UNA XFORM {} {} {}\n", c.xform.x, c.xform.y, c.xform.s)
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
// `Timecode`. NLE-TC-NTSC24-EDL BUILT by SR9966 (`* UNA NTSC`, file tail); NLE-TC-NTSC-NEW BUILT by SR9992 (`ntsc_media_tb`, file tail); NLE-TC-NTSC24-NEW BUILT by SR10103 (24 in `ntsc_media_tb`); NLE-TC-NTSC48-NEW BUILT by SR10153 (48 and 120 in `ntsc_media_tb`).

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
        if t.starts_with("TITLE:") || t.starts_with(SNAPSHOT_LINE) { // STRIASNAPSHOTEDL (SR9918): a kept version's line is its own text, never relabelled (file tail)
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
// ---- STRIAPERFTHREE (LEDGER SR9037): the timecode written into a caller's buffer (named tail block) ----
/// `HH:MM:SS:FF` for `t` at `fps` written into `out` (cleared first), returned as a str: THE timecode grammar ([`timecode`]
/// wraps it), so the ruler's paint reuses one buffer for every second mark instead of a String each.
pub fn timecode_in(out: &mut String, t: i64, fps: u32) -> &str {
    use core::fmt::Write;
    let fps = fps.max(1) as i64;
    let t = t.max(0);
    let (ff, s) = (t % fps, t / fps);
    out.clear();
    let _ = write!(out, "{:02}:{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60, ff);
    out.as_str()
}
// ---- STRIAFREEZETHREE (LEDGER SR9029): the `* UNA TITLESTYLE` line (named tail block) ----
// `* UNA TITLESTYLE <reel> <size> <align> <RRGGBB>` is a title source's non-default style ([`crate::TitleStyle::words`]),
// written right after its `* UNA TITLE` line and only when the style is not [`crate::TitleStyle::DEFAULT`], so every EDL
// written before SR9029 writes the same. A TITLESTYLE line naming a reel no TITLE line above it titled, a second
// TITLESTYLE for one reel, or words `TitleStyle::from_words` cannot read is a syntax error. (`* UNA TITLE ` with its space
// never matches this word.)

/// STRIAFREEZETHREE: a `* UNA TITLESTYLE` line applied to its (already titled) source; any other line is left alone.
fn titlestyle_comment(l: &str, line: usize, tl: &mut Timeline) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA TITLESTYLE ") else { return Ok(()) };
    let (reel, words) = r.split_once(' ').ok_or(EdlError::Syntax { line })?;
    let style = crate::TitleStyle::from_words(words).ok_or(EdlError::Syntax { line })?;
    let src = tl
        .sources
        .iter_mut()
        .find(|s| s.reel == reel)
        .filter(|s| s.title.is_some() && s.title_style == crate::TitleStyle::DEFAULT)
        .ok_or(EdlError::Syntax { line })?;
    src.title_style = style;
    Ok(())
}

/// STRIAFREEZETHREE: a title source's `* UNA TITLESTYLE` line (empty for a media reel or the default style).
fn titlestyle_line(src: &crate::Source) -> String {
    if src.title.is_none() || src.title_style == crate::TitleStyle::DEFAULT {
        return String::new();
    }
    format!("* UNA TITLESTYLE {} {}\n", src.reel, src.title_style.words())
}

#[cfg(test)]
mod striafreezethree_tests {
    use super::*;
    use crate::{Clip, Kind, TitleAlign, TitleStyle, Timeline};

    fn titled(text: &str, style: TitleStyle) -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let t = tl.add_source("T1", 125);
        tl.sources[1].title = Some(String::from(text));
        tl.sources[1].title_style = style;
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(t, 0, 20, 10)];
        tl
    }

    /// A two-line title with a style round-trips byte-identical; the line sits right after its TITLE line.
    #[test]
    fn striafreezethree_titlestyle_round_trips() {
        let style = TitleStyle { size: 15, align: TitleAlign::Left, ink: [0xFF, 0xCC, 0x00] };
        let tl = titled("Top\nBottom", style);
        let s = write(&tl, "TITLES").unwrap();
        assert!(s.contains("* UNA TITLE T1 \"Top\\nBottom\"\n* UNA TITLESTYLE T1 15 left FFCC00\n"), "{s}");
        let back = parse(&s, 25).unwrap();
        assert_eq!(back.sources[1].title.as_deref(), Some("Top\nBottom"));
        assert_eq!(back.sources[1].title_style, style);
        assert_eq!(write(&back, "TITLES").unwrap(), s, "write(parse(write)) byte-identical");
    }

    /// The default style writes no line (every pinned EDL unchanged) and reads back as the default.
    #[test]
    fn striafreezethree_default_style_writes_no_line() {
        let s = write(&titled("Hello", TitleStyle::DEFAULT), "T").unwrap();
        assert!(!s.contains("TITLESTYLE"), "{s}");
        assert_eq!(parse(&s, 25).unwrap().sources[1].title_style, TitleStyle::DEFAULT);
    }

    /// An unknown reel, an untitled reel, a second line, or unreadable words are syntax errors.
    #[test]
    fn striafreezethree_bad_titlestyle_lines_are_syntax() {
        let good = write(&titled("Hello", TitleStyle { size: 20, ..TitleStyle::DEFAULT }), "T").unwrap();
        let line = "* UNA TITLESTYLE T1 20 centre FFFFFF\n";
        assert!(good.contains(line), "{good}");
        for (bad, why) in [
            (good.replace(line, "* UNA TITLESTYLE T9 20 centre FFFFFF\n"), "unknown reel"),
            (good.replace(line, "* UNA TITLESTYLE A 20 centre FFFFFF\n"), "a media reel"),
            (good.replace(line, &alloc::format!("{line}* UNA TITLESTYLE T1 30 left 000000\n")), "second line"),
            (good.replace(line, "* UNA TITLESTYLE T1 99 centre FFFFFF\n"), "size past 50"),
            (good.replace(line, "* UNA TITLESTYLE T1 20 middle FFFFFF\n"), "unknown align"),
            (good.replace(line, "* UNA TITLESTYLE T1 20 centre\n"), "two words"),
        ] {
            assert!(matches!(parse(&bad, 25), Err(EdlError::Syntax { .. })), "{why}");
        }
    }
}

// ---- STRIAXFORMKEYS (LEDGER SR9049): the clip's `* UNA XKEY` lines (named tail block) ----
// `* UNA XKEY <src_tick> <x> <y> <s>` is one placement point ([`crate::XKeys`]) of the VIDEO event line above it: its
// source tick and its rect in 1/1000 of the frame, written right after the clip's XFORM line, one line per point, only
// when the clip is keyed, so an EDL with no points writes as before. One with no video event above it, not four integers
// (a negative tick), a rect off the frame, a second point at one tick, or a point past [`crate::XKeys::MAX`] is a syntax error.

/// STRIAXFORMKEYS: apply a `* UNA XKEY` line to the video event above it (`None`: none there); any other line is not this one.
fn xkey_comment(l: &str, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA XKEY ") else { return Ok(()) };
    let c = clip.ok_or(EdlError::Syntax { line })?;
    let w: Vec<&str> = r.split_whitespace().collect();
    let (t, xf) = match w.as_slice() {
        [t, x, y, s] => match (t.parse::<i64>(), x.parse::<u16>(), y.parse::<u16>(), s.parse::<u16>()) {
            (Ok(t), Ok(x), Ok(y), Ok(s)) if t >= 0 => (t, crate::Xform { x, y, s }),
            _ => return Err(EdlError::Syntax { line }),
        },
        _ => return Err(EdlError::Syntax { line }),
    };
    if !xf.ok() || c.xkeys.get(t).is_some() {
        return Err(EdlError::Syntax { line });
    }
    c.xkeys = c.xkeys.with(t, xf).ok_or(EdlError::Syntax { line })?;
    Ok(())
}

/// STRIAXFORMKEYS: the clip's `* UNA XKEY` lines, or nothing when it has no points.
fn xkey_lines(c: &Clip) -> String {
    c.xkeys.iter().map(|(t, xf)| format!("* UNA XKEY {} {} {} {}\n", t, xf.x, xf.y, xf.s)).collect()
}
// ---- STRIAOPACITYKEYS (LEDGER SR9048): the `* UNA ALPHAKEYS` line (named tail block) ----
// `* UNA ALPHAKEYS <tick>:<pct> ...` is the event line just above's opacity points ([`crate::Clip::opacity_keys`]: source
// ticks, percents 0..=100), ONE line written after its `* UNA ALPHA` line and only when the clip has points (every other
// EDL writes what it always wrote). A syntax error: no event above, a second line on one event, a malformed pair, a
// percent above 100, ticks not strictly ascending, more than [`crate::OPACITY_KEYS_MAX`] points. On an audio event
// `validate` refuses it (`EditError::Opacity`).

/// STRIAOPACITYKEYS: a `* UNA ALPHAKEYS` line applied to the event above (`None`: no event); any other line is left alone.
fn alpha_keys_comment(l: &str, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA ALPHAKEYS ") else { return Ok(()) };
    let c = clip.ok_or(EdlError::Syntax { line })?;
    if !c.opacity_keys.is_empty() {
        return Err(EdlError::Syntax { line });
    }
    let mut keys = crate::OpacityKeys::NONE;
    let mut last: Option<i64> = None;
    for w in r.split_whitespace() {
        let (t, p) = w.split_once(':').ok_or(EdlError::Syntax { line })?;
        let t = t.parse::<i64>().ok().filter(|&t| t >= 0 && last.is_none_or(|l| t > l)).ok_or(EdlError::Syntax { line })?;
        let (p, lv) = leave_split(p, line)?; let p = p.parse::<u8>().ok().filter(|&p| p <= crate::OPAQUE).ok_or(EdlError::Syntax { line })?; // STRIAOPACITYEASE (SR9192): an optional `:<leave>` field (file tail)
        keys = keys.with(t, p).ok_or(EdlError::Syntax { line })?; keys = keys.with_leave(t, lv).ok_or(EdlError::Syntax { line })?; // STRIAOPACITYEASE (SR9192): the point's leave
        last = Some(t);
    }
    if keys.is_empty() {
        return Err(EdlError::Syntax { line });
    }
    c.opacity_keys = keys;
    Ok(())
}

/// STRIAOPACITYKEYS: the event's `* UNA ALPHAKEYS` line (empty for a clip with no points).
fn alpha_keys_line(c: &Clip) -> String {
    if c.opacity_keys.is_empty() {
        return String::new();
    }
    let pairs: Vec<String> = c.opacity_keys.iter().map(|(t, p)| format!("{t}:{p}{}", leave_token(c.opacity_keys.leave_of(t)))).collect(); // STRIAOPACITYEASE (SR9192): `:<leave>` only when not linear (file tail)
    format!("* UNA ALPHAKEYS {}\n", pairs.join(" "))
}
// ---- STRIAPANAUTOMATION (LEDGER SR9050): the `* UNA PANKEYS` line (named tail block) ----
// `* UNA PANKEYS <tc>=<cq8> ...` is the event's [`crate::PanKeys`]: every point, its SOURCE tick as timecode and its pan
// as an integer, in tick order; written only when the clip has points (after `* UNA PAN`), read onto the event line just
// above it. `* UNA PAN ` (with its space) never matches this line.

/// STRIAPANAUTOMATION: a `* UNA PANKEYS` line applied to the event above it; any other line is not this one (`Ok`). No
/// event above, an empty list, a token not `<tc>=<i8>`, ticks not strictly rising, or more than [`crate::PAN_KEYS_MAX`]
/// points: `Syntax` (a bad timecode is its own `Timecode` / `DropFrame`).
fn pankeys_comment(l: &str, fps: u32, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA PANKEYS ") else { return Ok(()) };
    let clip = clip.ok_or(EdlError::Syntax { line })?;
    let mut k = crate::PanKeys::EMPTY;
    for w in r.split_whitespace() {
        let (tc, p) = w.split_once('=').ok_or(EdlError::Syntax { line })?;
        let s = parse_tc(tc, fps, line)?;
        let p: i8 = p.parse().map_err(|_| EdlError::Syntax { line })?;
        if k.points().last().is_some_and(|q| q.0 >= s) {
            return Err(EdlError::Syntax { line });
        }
        k = k.with(s, p).ok_or(EdlError::Syntax { line })?;
    }
    if k.n == 0 {
        return Err(EdlError::Syntax { line });
    }
    clip.pan_keys = k;
    Ok(())
}

/// STRIAPANAUTOMATION: the `* UNA PANKEYS` line of clip `c` (empty when it has no points).
fn pankeys_line(c: &Clip, fps: u32) -> String {
    if c.pan_keys.n == 0 {
        return String::new();
    }
    let w: Vec<String> = c.pan_keys.points().iter().map(|&(s, p)| format!("{}={}", timecode(s, fps), p)).collect();
    format!("* UNA PANKEYS {}\n", w.join(" "))
}
// ---- STRIASEQRATEEDL (LEDGER SR9053): the `* UNA SEQRATE` line (named tail block) ----
// `* UNA SEQRATE <reel> <n>[/<d>]` is an image-sequence reel's own rate in frames a second ([`crate::Source::seq_rate`],
// reduced), written right after that reel's SOURCE (SIZE, TITLE) lines and only when set, so an EDL with no sequence rate
// writes as before. Wrong word count, a reel no SOURCE line above it declared, a second SEQRATE for one reel, a titled reel
// (a title has no file), or a rate that is not `N` / `N/D` digits above 0 is a syntax error.

/// STRIASEQRATEEDL: a `* UNA SEQRATE` line applied to its (already declared) source; any other line is left alone.
fn seqrate_comment(l: &str, line: usize, tl: &mut Timeline) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA SEQRATE ") else { return Ok(()) };
    let w: Vec<&str> = r.split_whitespace().collect();
    if w.len() != 2 {
        return Err(EdlError::Syntax { line });
    }
    let rate = seqrate_q(w[1]).ok_or(EdlError::Syntax { line })?;
    let src = tl.sources.iter_mut().find(|s| s.reel == w[0]).filter(|s| s.seq_rate.is_none() && s.title.is_none()).ok_or(EdlError::Syntax { line })?;
    src.seq_rate = Some(rate);
    Ok(())
}

/// STRIASEQRATEEDL: a source's `* UNA SEQRATE` line: `n` for a whole rate, `n/d` otherwise (empty when unset).
fn seqrate_line(src: &crate::Source) -> String {
    match src.seq_rate {
        Some((n, 1)) => format!("* UNA SEQRATE {} {n}\n", src.reel),
        Some((n, d)) => format!("* UNA SEQRATE {} {n}/{d}\n", src.reel),
        None => String::new(),
    }
}

/// STRIASEQRATEEDL: a rate word `N` or `N/D` (digits only, both above 0) as reduced `(n, d)`; `None` for anything else.
fn seqrate_q(r: &str) -> Option<(u64, u64)> {
    let num = |t: &str| if !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()) { t.parse::<u64>().ok() } else { None };
    let (n, d) = match r.split_once('/') {
        Some((a, b)) => (num(a)?, num(b)?),
        None => (num(r)?, 1),
    };
    if n == 0 || d == 0 {
        return None;
    }
    let (mut x, mut y) = (n, d);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    Some((n / x, d / x))
}
// ---- STRIAGAINENVELOPE (LEDGER SR9047): the `* UNA GENV` line (named tail block) ----
// `* UNA GENV <tc> <cdb> [<tc> <cdb> ...]` is the event's gain envelope ([`crate::Clip::gain_env`]): each pair a SOURCE
// timecode and a centi-dB offset, in tick order. Written under the event (after its GAIN / FADE / XFADE lines) only when
// the envelope has a point, so a timeline without one writes as before. A bad timecode is `parse_tc`'s refusal; refused as a
// syntax error: no event above, no pair or an odd word count, a bad integer, ticks not strictly increasing, more than
// [`crate::GAIN_ENV_MAX`] points or an offset out of range, a second GENV line on one event.

/// STRIAGAINENVELOPE: apply a `* UNA GENV` line to the event above it; any other line is left alone.
fn genv_comment(l: &str, fps: u32, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA GENV ") else { return Ok(()) };
    let bad = EdlError::Syntax { line };
    let c = clip.ok_or(bad.clone())?;
    let (curve, r) = genv_curve_word(r); let w: Vec<&str> = r.split_whitespace().collect(); // STRIAGAINENVCURVE (SR9083): a leading EQUAL (file tail)
    if w.is_empty() || w.len() % 2 != 0 || !c.gain_env.is_empty() {
        return Err(bad);
    }
    let mut env = crate::GainEnv::EMPTY;
    let mut last: Option<i64> = None;
    for p in w.chunks(2) {
        let t = parse_tc(p[0], fps, line)?;
        let v: i32 = p[1].parse().map_err(|_| bad.clone())?;
        if last.is_some_and(|x| t <= x) {
            return Err(bad);
        }
        last = Some(t);
        env = env.with(t, v).map_err(|_| bad.clone())?;
    }
    c.gain_env = env.curved(curve); // STRIAGAINENVCURVE (SR9083)
    Ok(())
}

/// STRIAGAINENVELOPE: the event's `* UNA GENV` line (empty for no point).
fn genv_line(c: &Clip, fps: u32) -> String {
    if c.gain_env.is_empty() {
        return String::new();
    }
    let mut s = String::from(genv_head(&c.gain_env)); // STRIAGAINENVCURVE (SR9083): `* UNA GENV EQUAL` for an equal-power envelope (file tail)
    for (t, v) in c.gain_env.points() {
        s.push_str(&format!(" {} {v}", timecode(*t, fps)));
    }
    s.push('\n');
    s
}

#[cfg(test)]
mod striagainenvelope_tests {
    use super::*;

    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let t = tl.add_track(Kind::Audio);
        tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl
    }

    /// M3: an envelope round trips as ONE line under its event; write(parse(write)) is byte-identical; a timeline with
    /// no point writes no line.
    #[test]
    fn striagainenvelope_edl_round_trip() {
        let plain = write(&tl(), "T").unwrap();
        assert!(!plain.contains("* UNA GENV"));
        let e = crate::GainEnv::EMPTY.with(5, -600).unwrap().with(30, 150).unwrap();
        let g = tl().set_gain_env(0, 0, e).unwrap();
        let text = write(&g, "T").unwrap();
        assert!(text.ends_with("\n* UNA GENV 00:00:00:05 -600 00:00:01:05 150\n"), "{text}");
        let back = parse(&text, 25).unwrap();
        assert_eq!(back, g);
        assert_eq!(write(&back, "T").unwrap(), text);
        assert_eq!(plain + "* UNA GENV 00:00:00:05 -600 00:00:01:05 150\n", text, "only the one line differs");
    }

    /// M3: each refusal names its line.
    #[test]
    fn striagainenvelope_edl_refusals() {
        let text = write(&tl(), "T").unwrap();
        let n = text.lines().count();
        let with = |extra: &str| parse(&format!("{text}{extra}\n"), 25);
        let at = n + 1;
        assert_eq!(with("* UNA GENV"), Ok(tl()), "no space after the word: not this line (a comment)");
        assert_eq!(with("* UNA GENV 00:00:00:05"), Err(EdlError::Syntax { line: at }));
        assert_eq!(with("* UNA GENV 00:00:00:05 -6.0"), Err(EdlError::Syntax { line: at }));
        assert_eq!(with("* UNA GENV 00:00:00:05 2401"), Err(EdlError::Syntax { line: at }));
        assert_eq!(with("* UNA GENV 00:00:00:05 0 00:00:00:05 0"), Err(EdlError::Syntax { line: at }));
        assert_eq!(with("* UNA GENV 00:00:00:09 0 00:00:00:05 0"), Err(EdlError::Syntax { line: at }));
        assert!(with("* UNA GENV 0 0 1 0 2 0 3 0 4 0 5 0 6 0 7 0 8 0").is_err());
        assert_eq!(with("* UNA GENV 00:00:00:05 0\n* UNA GENV 00:00:00:06 0"), Err(EdlError::Syntax { line: at + 1 }));
        let head = text.replace("\n\n001", "\n* UNA GENV 00:00:00:05 0\n\n001");
        let hl = text.lines().position(|l| l.is_empty()).unwrap() + 1;
        assert_eq!(parse(&head, 25), Err(EdlError::Syntax { line: hl }), "no event above");
        assert_eq!(with("* UNA GENV 00:00:00:05 -300").map(|t| t.tracks[0].clips[0].gain_env.points().to_vec()), Ok(alloc::vec![(5, -300)]));
    }
}

// ---- STRIAXFORMKEYSEASE (LEDGER SR9070): the clip's `* UNA XEASE` line (named tail block) ----
// `* UNA XEASE <in|out|inout>` is the curve ([`crate::XKeys::ease`]) between the placement points of the VIDEO event line
// above it, written right after the clip's XKEY lines and only when the clip is keyed and its curve is not linear, so an
// EDL with no ease writes as before. One with no video event above it, no XKEY point above it on that event, `linear` or
// an unknown word, or a second XEASE for one clip is a syntax error.

/// STRIAXFORMKEYSEASE: apply a `* UNA XEASE` line to the video event above it (`None`: none there); any other line is not this one.
fn xease_comment(l: &str, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA XEASE ") else { return Ok(()) };
    let c = clip.ok_or(EdlError::Syntax { line })?;
    let e = Ease::from_name(r.trim()).filter(|e| *e != Ease::Linear).ok_or(EdlError::Syntax { line })?;
    if c.xkeys.ease() != Ease::Linear {
        return Err(EdlError::Syntax { line });
    }
    c.xkeys = c.xkeys.eased(e).ok_or(EdlError::Syntax { line })?;
    Ok(())
}

/// STRIAXFORMKEYSEASE: the clip's `* UNA XEASE` line, or nothing when it is unkeyed or linear.
fn xease_line(c: &Clip) -> String {
    match c.xkeys.ease() {
        Ease::Linear => String::new(),
        e => format!("* UNA XEASE {}\n", e.name()),
    }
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
// ---- STRIASPEEDREVERSE (LEDGER SR9067): the M2 sign — a reversed clip (named tail block) ----
// A reversed clip writes its M2 line at any rate (1x included) with the speed negated (`-025.0` at 25 fps 1x); the reader
// takes ONE leading `-` as `reverse`, a second sign or a zero speed stays `Rate`. A forward 1x clip writes no M2 (unchanged).

#[cfg(test)]
mod striaspeedreverse_tests {
    extern crate std;
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// V1 A[13,23)@0 at `rate` reversed, A[30,40)@25.
    fn rev(rate: u32) -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 13, 23, 0).at_rate(rate).reversed(true), Clip::new(a, 30, 40, 25)];
        tl
    }

    #[test]
    fn striaspeedreverse_m2_sign_round_trips() {
        let one = write(&rev(0x1_0000), "REV").unwrap();
        assert!(one.contains("M2   A        -025.0 00:00:00:13\n"), "{one}");
        assert_eq!(one.matches("M2 ").count(), 1, "only the reversed clip writes M2");
        assert_eq!(parse(&one, 25).unwrap(), rev(0x1_0000), "1x reversed round trips");
        let two = write(&rev(0x2_0000), "REV").unwrap();
        assert!(two.contains("M2   A        -050.0 00:00:00:13\n"), "{two}");
        assert_eq!(parse(&two, 25).unwrap(), rev(0x2_0000));
        assert_eq!(write(&parse(&two, 25).unwrap(), "REV").unwrap(), two, "byte-identical");
        let mut fwd = rev(0x1_0000);
        fwd.tracks[0].clips[0].reverse = false;
        assert!(!write(&fwd, "REV").unwrap().contains("M2"), "a forward 1x EDL writes no M2");
        let twice = one.replacen("-025.0", "--025.0", 1);
        assert!(matches!(parse(&twice, 25), Err(EdlError::Edit(EditError::Rate))), "two signs");
        std::println!("striaspeedreverse: M2 -025.0 / -050.0 round trip byte-identical; forward 1x writes none");
    }
}
// ---- STRIAGAINENVCURVE (LEDGER SR9083): the GENV line's curve word (named tail block) ----
// `* UNA GENV EQUAL <tc> <cdb> ...` is an equal-power envelope ([`crate::Curve::EqualPower`], the `* UNA XFADE EQUAL`
// precedent); absent = linear, so a linear envelope writes as before. `EQUAL` with no pair is refused as GENV refuses any
// line without a pair.

/// STRIAGAINENVCURVE: the GENV payload's curve and the rest after a leading `EQUAL ` word.
fn genv_curve_word(r: &str) -> (crate::Curve, &str) {
    match r.strip_prefix("EQUAL ") {
        Some(rest) => (crate::Curve::EqualPower, rest),
        None => (crate::Curve::Linear, r),
    }
}

/// STRIAGAINENVCURVE: the GENV line's head for envelope `e`.
fn genv_head(e: &crate::GainEnv) -> &'static str {
    if e.curve() == crate::Curve::EqualPower { "* UNA GENV EQUAL" } else { "* UNA GENV" }
}

#[cfg(test)]
mod striagainenvcurve_tests {
    use super::*;

    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let t = tl.add_track(Kind::Audio);
        tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl
    }

    /// M3: an equal-power envelope round trips as `* UNA GENV EQUAL ...` byte for byte; a linear one writes no word;
    /// `EQUAL` with no pair is refused by line.
    #[test]
    fn striagainenvcurve_edl() {
        let e = crate::GainEnv::EMPTY.with(5, -600).unwrap().with(30, 150).unwrap();
        let lin = write(&tl().set_gain_env(0, 0, e).unwrap(), "T").unwrap();
        assert!(lin.ends_with("\n* UNA GENV 00:00:00:05 -600 00:00:01:05 150\n"), "{lin}");
        let g = tl().set_gain_env(0, 0, e.curved(crate::Curve::EqualPower)).unwrap();
        let text = write(&g, "T").unwrap();
        assert_eq!(text, lin.replace("* UNA GENV ", "* UNA GENV EQUAL "));
        let back = parse(&text, 25).unwrap();
        assert_eq!(back, g);
        assert_eq!(back.tracks[0].clips[0].gain_env.curve(), crate::Curve::EqualPower);
        assert_eq!(write(&back, "T").unwrap(), text);
        let plain = write(&tl(), "T").unwrap();
        let at = plain.lines().count() + 1;
        assert_eq!(parse(&format!("{plain}* UNA GENV EQUAL\n"), 25), Err(EdlError::Syntax { line: at }));
        assert_eq!(parse(&format!("{plain}* UNA GENV EQUAL \n"), 25), Err(EdlError::Syntax { line: at }));
    }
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
// ---- STRIAHISTORYNAMES (LEDGER SR9106): a transition kind's code text, ONE fn (named tail block) ----
// The CMX transition field's code (`code_field`) and the editor's `kind <code>` undo word read the same text.

/// A transition kind's code: `D` or `Wnnn` (the inverse of [`transition_kind`]'s `D` / `W` arms).
pub fn kind_code(k: TransitionKind) -> String { // STRIATRANSITIONINFO (SR9442): pub (its copy folded here)
    match k {
        TransitionKind::Dissolve => String::from("D"),
        TransitionKind::Wipe(d) => format!("W{:03}", d.code()),
    }
}
// ---- STRIASEQHOLES (LEDGER SR9137): the `* UNA SEQHOLES` line (named tail block) ----
// `* UNA SEQHOLES <reel> hold` says an image-sequence reel plays through a missing file by holding the last present one
// ([`crate::Source::seq_holes`]), written right after that reel's SEQRATE line and only when set, so an EDL whose reels refuse
// their holes (the default) writes as before. A word other than `hold`, a wrong word count, a reel no SOURCE line above it
// declared, a second SEQHOLES for one reel, or a titled reel (a title has no files) is a syntax error.

/// STRIASEQHOLES: a `* UNA SEQHOLES` line applied to its (already declared) source; any other line is left alone.
fn seqholes_comment(l: &str, line: usize, tl: &mut Timeline) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA SEQHOLES ") else { return Ok(()) };
    let w: Vec<&str> = r.split_whitespace().collect();
    if w.len() != 2 || w[1] != "hold" {
        return Err(EdlError::Syntax { line });
    }
    let src = tl.sources.iter_mut().find(|s| s.reel == w[0]).filter(|s| !s.seq_holes && s.title.is_none()).ok_or(EdlError::Syntax { line })?;
    src.seq_holes = true;
    Ok(())
}

/// STRIASEQHOLES: a source's `* UNA SEQHOLES` line (empty while its holes are refused).
fn seqholes_line(src: &crate::Source) -> String {
    if src.seq_holes { format!("* UNA SEQHOLES {} hold\n", src.reel) } else { String::new() }
}
// ---- STRIASEQPATH (LEDGER SR9144): the `* UNA SEQPATH` line (named tail block) ----
// `* UNA SEQPATH <reel> "<pattern>"` is an image-sequence reel's printf pattern ([`crate::Source::seq_path`], quoted by
// [`quote`] so a space or a `"` survives), written right after that reel's SOURCE (SIZE, TITLE, SEQRATE) lines and only
// when set, so an EDL with no sequence pattern writes as before; the host opens the reel from it when no `--src` names it.
// The rate rides SEQRATE, never the pattern. A reel no SOURCE line above it declared, a second SEQPATH for one reel, a
// titled reel (a title has no file) or a pattern that is not one quoted word is a syntax error.

/// STRIASEQPATH: a `* UNA SEQPATH` line applied to its (already declared) source; any other line is left alone.
fn seqpath_comment(l: &str, line: usize, tl: &mut Timeline) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA SEQPATH ") else { return Ok(()) };
    let (reel, q) = r.split_once(' ').ok_or(EdlError::Syntax { line })?;
    let (pattern, size) = seqpath_words(q.trim()).ok_or(EdlError::Syntax { line })?; // STRIASEQRELINKUNDO (SR9196): the quoted pattern and an optional `WxH` (file tail)
    let src = tl.sources.iter_mut().find(|s| s.reel == reel).filter(|s| s.seq_path.is_none() && s.title.is_none() && s.media_path.is_none()).ok_or(EdlError::Syntax { line })?;
    src.seq_path = Some(pattern); src.seq_size = size; // STRIASEQRELINKUNDO (SR9196): the frame size the line carries, `None` without one
    Ok(())
}

/// STRIASEQPATH: a source's `* UNA SEQPATH` line (empty when unset).
fn seqpath_line(src: &crate::Source) -> String {
    match &src.seq_path {
        Some(p) => format!("* UNA SEQPATH {} {}{}\n", src.reel, quote(p), seqpath_size(src)), // STRIASEQRELINKUNDO (SR9196): ` WxH` when the size is known (file tail)
        None => String::new(),
    }
}

// ---- STRIASEQRELINKUNDO (LEDGER SR9196): the sequence frame size on the `* UNA SEQPATH` line (named tail block) ----
// `* UNA SEQPATH <reel> "<pattern>" [<W>x<H>]`: the optional last word is the reel's frame size
// ([`crate::Source::seq_size`]), written only when known, so a relink of a lost reel can be checked against it. A line
// without it (an older document) still reads, with no size. A size word that is not digits `x` digits, both above 0, is
// a syntax error.

/// STRIASEQRELINKUNDO: the rest of a SEQPATH line after the reel as (pattern, size): the whole of it one quoted non-empty
/// word (no size), else a quoted word, one space and a [`seq_size_word`]; `None` for anything else.
fn seqpath_words(q: &str) -> Option<(String, Option<(u32, u32)>)> {
    if let Some(p) = unquote(q) {
        return (!p.is_empty()).then_some((p, None));
    }
    let (head, size) = q.rsplit_once(' ')?;
    let p = unquote(head).filter(|p| !p.is_empty())?;
    Some((p, Some(seq_size_word(size)?)))
}

/// STRIASEQRELINKUNDO: a `WxH` word (ASCII digits, lower-case `x`, both above 0) as `(w, h)`; `None` for anything else.
fn seq_size_word(w: &str) -> Option<(u32, u32)> {
    let (a, b) = w.split_once('x')?;
    let num = |s: &str| (!s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())).then(|| s.parse::<u32>().ok()).flatten().filter(|&n| n > 0);
    Some((num(a)?, num(b)?))
}

/// STRIASEQRELINKUNDO: a source's size word on its SEQPATH line, ` WxH` (empty when unknown).
fn seqpath_size(src: &crate::Source) -> String {
    match src.seq_size {
        Some((w, h)) => format!(" {w}x{h}"),
        None => String::new(),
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
// ---- STRIACLIRANGETC (LEDGER SR9186): THE timecode parser for a caller outside the document text (named tail block) ----
/// STRIACLIRANGETC (SR9186): ticks for `HH:MM:SS:FF` at `fps` through the ONE parser [`parse_tc`] (line 0: no document
/// line); `nle --range` reads its timecode pairs here. Refused: drop-frame `;` ([`EdlError::DropFrame`]), anything else
/// that is not a non-drop timecode at `fps` ([`EdlError::Timecode`]).
pub fn tc_ticks(s: &str, fps: u32) -> Result<i64, EdlError> {
    parse_tc(s, fps, 0)
}

#[cfg(test)]
mod striaclirangetc_tests {
    use super::*;

    /// STRIACLIRANGETC M3: `tc_ticks` inverts `timecode`; a drop-frame or out-of-range field is refused by name.
    #[test]
    fn striaclirangetc_tc_ticks_round_trips() {
        for t in [0, 1, 24, 25, 30, 1499, 90_000] {
            assert_eq!(tc_ticks(&timecode(t, 25), 25), Ok(t), "{t}");
        }
        assert_eq!(tc_ticks("00:00:01:05", 25), Ok(30));
        assert_eq!(tc_ticks("00:00:00;10", 25), Err(EdlError::DropFrame { line: 0 }));
        assert_eq!(tc_ticks("00:00:00:25", 25), Err(EdlError::Timecode { line: 0 }));
        assert_eq!(tc_ticks("00:00:10", 25), Err(EdlError::Timecode { line: 0 }));
    }
}
// ---- STRIASOURCEMARKSDOC (LEDGER SR9180): the `* UNA SRCMARK` line, a reel's own source in / out (named tail block) ----
// `* UNA SRCMARK <reel> <in> <out>` is that reel's own source marks ([`crate::Source::marks`]): each tick word an integer or
// `-` for an unset edge, written after the `* UNA MARK` line, one per reel in source order and only for a reel with a mark,
// so an EDL with no source marks writes as before and a CMX reader skips it as a comment. Read once every source exists:
// a wrong word count, a bad reel name, a word neither an integer nor `-`, both `-`, an unknown reel, a second line for one
// reel, or marks [`crate::Timeline::set_source_marks`] refuses are a syntax error at that line.

/// STRIASOURCEMARKSDOC: a `* UNA SRCMARK` line's words pushed onto `out` as (reel, marks, line); any other line is left alone.
fn srcmark_comment<'a>(l: &'a str, line: usize, out: &mut Vec<(&'a str, (Option<i64>, Option<i64>), usize)>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA SRCMARK ") else { return Ok(()) };
    let w: Vec<&str> = r.split_whitespace().collect();
    if w.len() != 3 || !reel_ok(w[0]) {
        return Err(EdlError::Syntax { line });
    }
    let tick = |s: &str| -> Result<Option<i64>, EdlError> {
        if s == "-" { Ok(None) } else { s.parse::<i64>().map(Some).map_err(|_| EdlError::Syntax { line }) }
    };
    let m = (tick(w[1])?, tick(w[2])?);
    if m == (None, None) {
        return Err(EdlError::Syntax { line });
    }
    out.push((w[0], m, line));
    Ok(())
}

/// STRIASOURCEMARKSDOC: every `* UNA SRCMARK` read applied to its reel through the one validator.
fn srcmark_apply(mut tl: Timeline, marks: &[(&str, (Option<i64>, Option<i64>), usize)]) -> Result<Timeline, EdlError> {
    for (n, &(reel, m, line)) in marks.iter().enumerate() {
        if marks[..n].iter().any(|x| x.0 == reel) {
            return Err(EdlError::Syntax { line });
        }
        let id = tl.source_by_reel(reel).map(|s| s.id).ok_or(EdlError::Syntax { line })?;
        tl = tl.set_source_marks(id, m).map_err(|_| EdlError::Syntax { line })?;
    }
    Ok(tl)
}

/// STRIASOURCEMARKSDOC: one `* UNA SRCMARK` line per reel with a mark, in source order (empty when none has one).
fn srcmark_lines(tl: &Timeline) -> String {
    let word = |m: Option<i64>| m.map_or_else(|| String::from("-"), |t| format!("{t}"));
    let mut s = String::new();
    for src in tl.sources.iter().filter(|s| s.marks != (None, None)) {
        s.push_str(&format!("* UNA SRCMARK {} {} {}\n", src.reel, word(src.marks.0), word(src.marks.1)));
    }
    s
}
// ---- STRIAOPACITYEASE (LEDGER SR9192): the `:<leave>` field of an ALPHAKEYS token (named tail block) ----
// A `* UNA ALPHAKEYS` token is `<tick>:<pct>[:<leave>]`: the third field ([`crate::leave_name`]: hold, in, out, inout) is
// how the curve leaves that point, written ONLY when it is not linear, so every existing EDL writes and reads as before.
// An older reader refuses such a line (`<pct>:<leave>` is no percent) rather than misreading it. `linear` written
// explicitly, an empty field or an unknown word is a syntax error.

/// STRIAOPACITYEASE: a token's `<pct>[:<leave>]` split into the percent text and its leave (linear when absent).
fn leave_split(p: &str, line: usize) -> Result<(&str, Option<Ease>), EdlError> {
    match p.split_once(':') {
        None => Ok((p, Some(Ease::Linear))),
        Some((q, w)) => crate::leave_from_name(w).filter(|l| *l != Some(Ease::Linear)).map(|l| (q, l)).ok_or(EdlError::Syntax { line }),
    }
}

/// STRIAOPACITYEASE: a point's `:<leave>` field, or nothing when it leaves linear.
fn leave_token(leave: Option<Ease>) -> String {
    if leave == Some(Ease::Linear) { String::new() } else { format!(":{}", crate::leave_name(leave)) }
}
// ---- STRIAEXPORTPRESET (LEDGER SR9198): the `* UNA EXPORT` lines (named tail block) ----
// `* UNA EXPORT "<name>" <fmt> <audio> <range> "<dir>"` is one named export preset ([`crate::Timeline::export_presets`]),
// one line per preset in stored order, written in the header after the marker lines and only when presets exist, so an
// EDL with none writes as before and a CMX reader skips them as comments. `<range>` is `all`, `marks <a> <b>` (the ticks
// the saved export took) or `marker "<marker name>"`. Every quoted field is STRIATITLECLIP's [`quote`] / [`unquote`]
// grammar ([`unquote_head`] only finds where a leading quoted field ends). A malformed quote, a missing or empty field,
// marks that are negative or not ascending, an unknown range word, or a second preset of one name is a syntax error.
// The fmt / audio words are kept as written: the face's tables judge them when the preset runs.

/// STRIAEXPORTPRESET: the leading [`quote`]d field of `q` and the text after its closing quote; `None` when `q` does not
/// start with a well-formed quoted field.
fn unquote_head(q: &str) -> Option<(String, &str)> {
    let mut it = q.strip_prefix('"')?.char_indices();
    loop {
        match it.next()? {
            (_, '\\') => {
                it.next()?;
            }
            (i, '"') => return Some((unquote(&q[..i + 2])?, &q[i + 2..])),
            _ => {}
        }
    }
}

/// STRIAEXPORTPRESET: a `* UNA EXPORT` line applied to the timeline being read; any other line is left alone.
fn export_comment(l: &str, line: usize, tl: &mut Timeline) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA EXPORT ") else { return Ok(()) };
    let bad = || EdlError::Syntax { line };
    let (name, rest) = unquote_head(r).ok_or_else(bad)?;
    let rest = rest.strip_prefix(' ').ok_or_else(bad)?;
    let (fmt, rest) = rest.split_once(' ').ok_or_else(bad)?;
    let (audio, rest) = rest.split_once(' ').ok_or_else(bad)?;
    let (kind, rest) = rest.split_once(' ').ok_or_else(bad)?;
    let (range, q) = match kind {
        "all" => (crate::PresetRange::Whole, rest),
        "marks" => {
            let (a, rest) = rest.split_once(' ').ok_or_else(bad)?;
            let (b, rest) = rest.split_once(' ').ok_or_else(bad)?;
            let (a, b) = (a.parse::<i64>().map_err(|_| bad())?, b.parse::<i64>().map_err(|_| bad())?);
            if a < 0 || a >= b {
                return Err(bad());
            }
            (crate::PresetRange::Marks(a, b), rest)
        }
        "marker" => {
            let (m, rest) = unquote_head(rest).ok_or_else(bad)?;
            (crate::PresetRange::Marker(m), rest.strip_prefix(' ').ok_or_else(bad)?)
        }
        _ => return Err(bad()),
    };
    let dir = unquote(q).ok_or_else(bad)?;
    if name.is_empty() || fmt.is_empty() || audio.is_empty() || dir.is_empty() || tl.export_preset(&name).is_some() {
        return Err(bad());
    }
    let p = crate::ExportPreset { name, dir, fmt: String::from(fmt), audio: String::from(audio), range, knob: None }; // STRIAEXPORTPRESETOPTS (SR9917): the word arrives on its own `* UNA EXPORTKNOB` line
    *tl = tl.put_export_preset(p).ok_or_else(bad)?;
    Ok(())
}

/// STRIAEXPORTPRESET: the header's `* UNA EXPORT` lines (empty with no preset).
fn export_lines(tl: &Timeline) -> String {
    tl.export_presets
        .iter()
        .map(|p| {
            let range = match &p.range {
                crate::PresetRange::Whole => String::from("all"),
                crate::PresetRange::Marks(a, b) => format!("marks {a} {b}"),
                crate::PresetRange::Marker(m) => format!("marker {}", quote(m)),
            };
            format!("* UNA EXPORT {} {} {} {range} {}\n", quote(&p.name), p.fmt, p.audio, quote(&p.dir))
                + &export_knob_line(p) // STRIAEXPORTPRESETOPTS (SR9917): the preset's `* UNA EXPORTKNOB` line, empty with no word (file tail)
        })
        .collect()
}

#[cfg(test)]
mod striaexportpreset_tests {
    use super::*;
    use crate::{Clip, ExportPreset, Kind, PresetRange, Timeline};

    fn cut() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.mark(12, "M1").unwrap()
    }

    fn preset(name: &str, range: PresetRange) -> ExportPreset {
        ExportPreset { name: String::from(name), dir: String::from("/out/say \"x\""), fmt: String::from("png"), audio: String::from("aac:96"), range, knob: None }
    }

    /// STRIAEXPORTPRESET M3: no preset writes no EXPORT line; three presets (one per range kind, quotes in the names and
    /// the directory) write after the marker lines in stored order and round-trip byte for byte.
    #[test]
    fn striaexportpreset_lines_round_trip() {
        let plain = write(&cut(), "T").unwrap();
        assert!(!plain.contains("UNA EXPORT"), "{plain}");
        let tl = cut()
            .put_export_preset(preset("Whole \"1\"", PresetRange::Whole)).unwrap()
            .put_export_preset(preset("Marks", PresetRange::Marks(5, 20))).unwrap()
            .put_export_preset(preset("Mk", PresetRange::Marker(String::from("M \"1\"")))).unwrap();
        let s = write(&tl, "T").unwrap();
        let want = "* UNA MARKER 00:00:00:12 \"M1\"\n* UNA EXPORT \"Whole \\\"1\\\"\" png aac:96 all \"/out/say \\\"x\\\"\"\n* UNA EXPORT \"Marks\" png aac:96 marks 5 20 \"/out/say \\\"x\\\"\"\n* UNA EXPORT \"Mk\" png aac:96 marker \"M \\\"1\\\"\" \"/out/say \\\"x\\\"\"\n\n";
        assert!(s.contains(want), "{s}");
        let back = parse(&s, 25).unwrap();
        assert_eq!(back, tl);
        assert_eq!(write(&back, "T").unwrap(), s);
    }

    /// STRIAEXPORTPRESET M3: `unquote_head` takes exactly the leading quoted field.
    #[test]
    fn striaexportpreset_unquote_head() {
        assert_eq!(unquote_head("\"a\\\"b\" rest"), Some((String::from("a\"b"), " rest")));
        assert_eq!(unquote_head("\"\""), Some((String::new(), "")));
        assert_eq!(unquote_head("\"open"), None);
        assert_eq!(unquote_head("plain"), None);
        assert_eq!(unquote_head("\"bad\\q\" x"), None);
    }

    /// STRIAEXPORTPRESET M3: a malformed EXPORT line is refused by name.
    #[test]
    fn striaexportpreset_malformed_lines_refused() {
        let head = write(&cut(), "T").unwrap();
        let with = |l: &str| head.replacen("* UNA FPS 25\n", &format!("* UNA FPS 25\n{l}\n"), 1);
        for bad in ["* UNA EXPORT A png wav all \"/d\"", "* UNA EXPORT \"A\" png wav all /d", "* UNA EXPORT \"A\" png wav \"/d\"",
                    "* UNA EXPORT \"A\" png wav some \"/d\"", "* UNA EXPORT \"A\" png wav marks 5 \"/d\"", "* UNA EXPORT \"A\" png wav marks 9 5 \"/d\"",
                    "* UNA EXPORT \"A\" png wav marks -1 5 \"/d\"", "* UNA EXPORT \"A\" png wav marker M1 \"/d\"", "* UNA EXPORT \"\" png wav all \"/d\"",
                    "* UNA EXPORT \"A\" png wav all \"\"", "* UNA EXPORT \"A\" png wav all \"/d\" x", "* UNA EXPORT \"A\"  wav all \"/d\""] {
            assert_eq!(parse(&with(bad), 25), Err(EdlError::Syntax { line: 4 }), "{bad}");
        }
        let twice = head.replacen("* UNA FPS 25\n", "* UNA FPS 25\n* UNA EXPORT \"A\" png wav all \"/d\"\n* UNA EXPORT \"A\" h264 wav all \"/e\"\n", 1);
        assert_eq!(parse(&twice, 25), Err(EdlError::Syntax { line: 5 }));
        let ok = parse(&with("* UNA EXPORT \"A\" png wav all \"/d\""), 25).unwrap();
        assert_eq!(ok.export_preset("A").map(|p| (p.dir.as_str(), &p.range)), Some(("/d", &PresetRange::Whole)));
    }
}
// ---- STRIACLIPDISABLE (LEDGER SR9199): the `* UNA OFF` line (named tail block) ----
// `* UNA OFF` (no words) is the event line just above's switch ([`crate::Clip::off`]), written after its `* UNA ALPHAKEYS`
// line and only when the clip is off (every other EDL writes what it always wrote). A syntax error: no event above, a
// second line on one event, any word after it.

/// STRIACLIPDISABLE: a `* UNA OFF` line applied to the event above (`None`: no event); any other line is left alone.
fn off_comment(l: &str, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA OFF") else { return Ok(()) };
    if !r.is_empty() && !r.starts_with(char::is_whitespace) {
        return Ok(()); // another word that begins with OFF
    }
    let c = clip.ok_or(EdlError::Syntax { line })?;
    if !r.trim().is_empty() || c.off {
        return Err(EdlError::Syntax { line });
    }
    c.off = true;
    Ok(())
}

/// STRIACLIPDISABLE: the event's `* UNA OFF` line (empty for a clip that is on).
fn off_line(c: &Clip) -> &'static str {
    if c.off { "* UNA OFF\n" } else { "" }
}

// ---- STRIASOURCEKEPT (LEDGER SR9206): the `* UNA SOURCEMON` line, the saved source monitor (named tail block) ----
// `* UNA SOURCEMON <reel> <tick>` is the source monitor the host face had loaded at its last save: the reel name and its
// source playhead ([`crate::Timeline::source_mon`]). Written after the `* UNA SRCMARK` lines, last in the header, and only
// when set, so an EDL without it writes as before and a CMX reader skips it as a comment. Kept VERBATIM: an unknown reel
// or a tick past the reel parses (the host face's open refuses it by name and opens with nothing loaded, editor.rs tail),
// so the kernel Player, which loads no monitor, keeps the line across its own save. A wrong word count, a bad reel name, a
// tick not a non-negative integer, or a second line is a syntax error at that line.

/// STRIASOURCEKEPT: a `* UNA SOURCEMON` line read onto `tl.source_mon`; any other line is left alone.
fn sourcemon_comment(l: &str, line: usize, tl: &mut Timeline) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA SOURCEMON ") else { return Ok(()) };
    let w: Vec<&str> = r.split_whitespace().collect();
    if w.len() != 2 || !reel_ok(w[0]) || tl.source_mon.is_some() {
        return Err(EdlError::Syntax { line });
    }
    let t = w[1].parse::<i64>().map_err(|_| EdlError::Syntax { line })?;
    if t < 0 {
        return Err(EdlError::Syntax { line });
    }
    tl.source_mon = Some((String::from(w[0]), t));
    Ok(())
}

/// STRIASOURCEKEPT: the `* UNA SOURCEMON` line (empty when no monitor was saved).
fn sourcemon_line(tl: &Timeline) -> String {
    match &tl.source_mon {
        Some((reel, t)) => format!("* UNA SOURCEMON {reel} {t}\n"),
        None => String::new(),
    }
}
// ---- STRIATRACKLOCK (LEDGER SR9200): the `* UNA LOCK` lines and the channel word's track (named tail block) ----
// `* UNA LOCK <ch>` sets a track's [`crate::Track::locked`]; `<ch>` is the event channel word (`V`, `V2`..`V9`, `A`,
// `A2`..`A9`; `V1` / `A1` read too). One line per locked track, written last in the header (after `* UNA MARK`, before
// the blank line) and only when a track is locked, so an EDL with no lock writes as before. A lock is written only for a
// track the EDL carries (a track of its kind at or after it holds a clip, or any track once `* UNA TRACKS` is written: SR9946's `recreated`; the reader makes tracks up to the highest channel
// an event names), so `write(parse(write(tl)))` stays byte-identical. Read once the tracks exist; a syntax error: not
// exactly one word, an unknown channel, a channel naming no track, the same track twice. [`track_of`] is the editor's
// `track-lock <label>` resolver too (one channel parser).

/// STRIATRACKLOCK: the track a channel word names (the `n`th track of its kind); `None` for no such word or track.
pub(crate) fn track_of(tl: &Timeline, word: &str) -> Option<usize> {
    let (kind, num) = channel(word)?;
    (0..tl.tracks.len()).filter(|&t| tl.tracks[t].kind == kind).nth(num - 1)
}

/// STRIATRACKLOCK: the header's `* UNA LOCK <ch>\n` line for every carried locked track (empty when none).
fn lock_lines(tl: &Timeline) -> String {
    let mut s = String::new();
    for (ti, t) in tl.tracks.iter().enumerate() {
        let carried = recreated(tl, ti); // STRIATRACKLOCKEMPTY (SR9946): NLE-TRACK-LOCK-EMPTY, an empty trailing track's lock is written (file tail)
        if !t.locked || !carried {
            continue;
        }
        let num = tl.track_number(ti).unwrap_or(1);
        let k = if t.kind == Kind::Video { "V" } else { "A" };
        if num == 1 {
            s.push_str(&format!("* UNA LOCK {k}\n"));
        } else {
            s.push_str(&format!("* UNA LOCK {k}{num}\n"));
        }
    }
    s
}

/// STRIATRACKLOCK: the post-pass over `text` applying every `* UNA LOCK` line to `tl`.
fn track_locks(text: &str, tl: &mut Timeline) -> Result<(), EdlError> {
    let mut seen: Vec<usize> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let Some(r) = raw.trim().strip_prefix("* UNA LOCK ") else { continue };
        let w: Vec<&str> = r.split_whitespace().collect();
        if w.len() != 1 {
            return Err(EdlError::Syntax { line });
        }
        let ti = track_of(tl, w[0]).ok_or(EdlError::Syntax { line })?;
        if seen.contains(&ti) {
            return Err(EdlError::Syntax { line });
        }
        seen.push(ti);
        *tl = tl.set_track_lock(ti, true).map_err(|_| EdlError::Syntax { line })?;
    }
    Ok(())
}
// ---- STRIACLIPLABEL (LEDGER SR9203): the `* UNA LABEL` line (named tail block) ----
// `* UNA LABEL <name>` is the event line just above's colour label ([`crate::Clip::label`], a [`crate::CLIP_LABELS`] name),
// written after its `* UNA ALPHAKEYS` line and only when the clip has a label (an unlabelled timeline writes what it
// always wrote). One with no event above it, or a word that names no colour (`none` and digits included), is a syntax
// error.

/// STRIACLIPLABEL: a `* UNA LABEL <name>` line applied to the event above (`None`: no event); any other line is left alone.
fn label_comment(l: &str, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA LABEL ") else { return Ok(()) };
    let c = clip.ok_or(EdlError::Syntax { line })?;
    let name = r.trim();
    c.label = crate::CLIP_LABELS.iter().position(|n| n.eq_ignore_ascii_case(name)).map(|i| i as u8 + 1).ok_or(EdlError::Syntax { line })?;
    Ok(())
}

/// STRIACLIPLABEL: the event's `* UNA LABEL` line (empty for an unlabelled clip).
fn label_line(c: &Clip) -> String {
    match usize::from(c.label).checked_sub(1).and_then(|i| crate::CLIP_LABELS.get(i)) {
        Some(name) => format!("* UNA LABEL {name}\n"),
        None => String::new(),
    }
}
// ---- STRIACLIPNAME (LEDGER SR9221): the `* UNA NAME` line (named tail block) ----
// `* UNA NAME "<text>"` is the event line just above's own name ([`crate::Clip::name`]), quoted, ONE line written after its
// `* UNA ALPHAKEYS` line and only when the clip is named (every other EDL writes what it always wrote). A syntax error:
// no event above, a second line on one event, a malformed quote, an empty name, a name `crate::ClipName::new` refuses.
// The quote is STRIATITLECLIP (SR828)'s one `quote` / `unquote` pair above (the fold kept ONE: NLE-CLIP-NAME-QUOTE-FOLD).

/// STRIACLIPNAME: a `* UNA NAME` line applied to the event above (`None`: no event); any other line is left alone.
fn name_comment(l: &str, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA NAME ") else { return Ok(()) };
    let c = clip.ok_or(EdlError::Syntax { line })?;
    if !c.name.is_empty() {
        return Err(EdlError::Syntax { line });
    }
    let text = unquote(r.trim()).ok_or(EdlError::Syntax { line })?;
    c.name = crate::ClipName::new(&text).filter(|n| !n.is_empty()).ok_or(EdlError::Syntax { line })?;
    Ok(())
}

/// STRIACLIPNAME: the event's `* UNA NAME` line (empty for an unnamed clip).
fn name_line(c: &Clip) -> String {
    if c.name.is_empty() { String::new() } else { format!("* UNA NAME {}\n", quote(c.name.as_str())) }
}

// ---- STRIATRANSITIONINFO (LEDGER SR9439): a transition kind's word (named tail block) ----
// The inverse of `transition_kind` over the ONE `WipeDir::code` table: the word the `kind <code>` parser takes and the EDL's
// transition field spells (owed NLE-TRANSITION-KIND-WORD-SWAP: `code_field` and stria-view's `transition_json` onto it).

// fold: `kind_code` is STRIAHISTORYNAMES' (SR9106, same body), kept ONCE and made pub for this block.

// ---- STRIATCNTSCNEW (LEDGER SR9992): a media cadence's NTSC base (named tail block) ----
// A new timeline from media (stria's `Sources::from_media`) asks this rule for its base: a video track of `frames` samples
// spanning `duration_ns` whose MEAN frame time sits within 0.05 % of 1001/24000, 1001/30000, 1001/48000, 1001/60000 or 1001/120000 s takes SR9030's NTSC base
// (`ntsc_tb` at 24, 30, 48, 60 or 120: 23.976 / 47.952 / 119.88 write since SR9966, NLE-TC-NTSC24-NEW BUILT by SR10103, NLE-TC-NTSC48-NEW BUILT by SR10153); 0.05 % is half the 0.1 % gap to the integer
// rate, the seat's accepted choice with no run behind it. The rule reads the mean only, so a variable-frame-rate file whose
// mean frame time falls inside that band gets the NTSC base, and one whose mean falls outside it gets `None`.

/// STRIATCNTSCNEW: the NTSC base (24000/1001, 30000/1001, 48000/1001, 60000/1001 or 120000/1001) of video whose mean frame time (`duration_ns / frames`) is within
/// 0.05 % of 1001/24000, 1001/30000, 1001/48000, 1001/60000 or 1001/120000 s, else `None` (integer rates, fewer than two frames).
pub fn ntsc_media_tb(duration_ns: u64, frames: u64) -> Option<crate::Timebase> {
    if frames < 2 {
        return None;
    }
    let want = frames as u128 * 1_001_000_000_000;
    [24u32, 30, 48, 60, 120].into_iter().find(|k| (duration_ns as u128 * *k as u128 * 1000).abs_diff(want) * 2000 < want).map(ntsc_tb)
}

// ---- STRIATCNTSC24EDL (LEDGER SR9966): the `* UNA NTSC` line (named tail block) ----
// `* UNA NTSC` (no argument) says the `* UNA FPS` rate n is NTSC: the timeline's base is `1001/(n*1000)` (SR9030's
// `ntsc_tb`). `write` spells an NTSC base with no drop-frame form (24000/1001, any `1001/(k*1000)` but 30 / 60) as a
// NON-DROP document at its nominal with this line right after `* UNA FPS`; 1/n and drop-frame texts are written as before.
// Read at any rate: with `* UNA FPS 30` / `60` under NON-DROP it reads 30000/1001 / 60000/1001, which writes back as
// drop-frame (same ticks, other labels; owed NLE-TC-NTSC-NDF30). An older build skips the line as a comment and opens the
// document at 1/n (0.1 % fast); its save drops the line. A `* UNA NTSC` line with anything after it is a syntax error.

/// STRIATCNTSC24EDL (SR9966): whether `text` carries the `* UNA NTSC` line; one with anything after the word is `Syntax`.
fn ntsc_read(text: &str) -> Result<bool, EdlError> {
    let mut found = false;
    for (i, l) in text.lines().enumerate() {
        let Some(r) = l.trim().strip_prefix("* UNA NTSC") else { continue };
        if !r.is_empty() {
            return Err(EdlError::Syntax { line: i + 1 });
        }
        found = true;
    }
    Ok(found)
}

/// STRIATCNTSC24EDL (SR9966): `write`'s text for `tl` with `* UNA NTSC` after its `* UNA FPS` line when the base is NTSC
/// with no drop-frame form; any other text unchanged.
fn ntsc_write(mut s: String, tl: &Timeline) -> String {
    if tl.fps().is_some() || ntsc_nominal(tl.tb).is_none() || drop_nominal(tl.tb).is_some() {
        return s;
    }
    let Some(at) = s.find("\n* UNA FPS ") else { return s };
    let Some(end) = s[at + 1..].find('\n').map(|e| at + 1 + e + 1) else { return s };
    s.insert_str(end, "* UNA NTSC\n");
    s
}
// ---- STRIAEXPORTPRESETEDLCOLON (LEDGER SR9970): a `:` / `,` preset name still reads (named tail block) ----
// The `* UNA EXPORT` grammar is unchanged: a name the witness cannot carry (`crate::preset_name_unreachable`) still parses,
// so the document opens; the host face names such presets at open (`stria::nle_face` `Face::with_doc`).
#[cfg(test)]
mod striaexportpresetedlcolon_tests {
    use super::*;
    use crate::{Clip, ExportPreset, Kind, PresetRange};

    /// STRIAEXPORTPRESETEDLCOLON M3: presets named `a:b` and `x,y` write and read back unchanged.
    #[test]
    fn striaexportpresetedlcolon_colon_name_still_parses() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let p = |name: &str| ExportPreset { name: String::from(name), dir: String::from("/out"), fmt: String::from("png"), audio: String::from("wav"), range: PresetRange::Whole, knob: None }; // fold3 round three: SR9917 added the knob field
        let tl = tl.put_export_preset(p("a:b")).unwrap().put_export_preset(p("x,y")).unwrap();
        let text = write(&tl, "T").unwrap();
        assert!(text.contains("* UNA EXPORT \"a:b\" png wav all \"/out\"\n"), "{text}");
        let back = parse(&text, 25).unwrap();
        assert_eq!(back.export_presets, tl.export_presets);
        assert!(crate::preset_name_unreachable(&back.export_presets[0].name));
    }
}

// ---- STRIASPEEDPITCHPRESERVE (LEDGER SR9921): the `* UNA PITCH` line (named tail block) ----
// `* UNA PITCH` (no words) is the event line just above's kept pitch ([`crate::Clip::keep_pitch`]), written after its
// `* UNA NAME` line and only when the clip keeps its pitch (every other EDL writes what it always wrote). A syntax error: no
// event above, a second line on one event, any word after it. A kept pitch on a reversed or out-of-range clip is refused
// by `validate` (`EditError::Pitch`).

/// STRIASPEEDPITCHPRESERVE: a `* UNA PITCH` line applied to the event above (`None`: no event); any other line is left alone.
fn pitch_comment(l: &str, line: usize, clip: Option<&mut Clip>) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA PITCH") else { return Ok(()) };
    if !r.is_empty() && !r.starts_with(char::is_whitespace) {
        return Ok(()); // another word that begins with PITCH
    }
    let c = clip.ok_or(EdlError::Syntax { line })?;
    if !r.trim().is_empty() || c.keep_pitch {
        return Err(EdlError::Syntax { line });
    }
    c.keep_pitch = true;
    Ok(())
}

/// STRIASPEEDPITCHPRESERVE: the event's `* UNA PITCH` line (empty for a clip at tape pitch).
fn pitch_line(c: &Clip) -> &'static str {
    if c.keep_pitch { "* UNA PITCH\n" } else { "" }
}

// ---- STRIACLIPTHROUGHMARKSAVE (LEDGER SR9913): the `* UNA THROUGHMARKS` line, the face's through-marks flag (named tail block) ----
// `* UNA THROUGHMARKS` (a bare line) says the host face had its `through-marks` view word on at its last save
// ([`crate::Timeline::through_marks`]). The ticks themselves are derived from [`crate::Timeline::through`] and never
// stored. Written after `* UNA SOURCEMON` (and any `* UNA TRACKS` / `* UNA LOCK` line), before the header's blank line, and
// only when on, so an EDL without it writes as before and a CMX reader skips it as a comment. The kernel Player keeps it
// across its own save (parse then write). A trailing word or a second line is a syntax error at that line.

/// STRIACLIPTHROUGHMARKSAVE: a `* UNA THROUGHMARKS` line read onto `tl.through_marks`; any other line is left alone.
fn thrumarks_comment(l: &str, line: usize, tl: &mut Timeline) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA THROUGHMARKS") else { return Ok(()) };
    if !r.trim().is_empty() || tl.through_marks {
        return Err(EdlError::Syntax { line });
    }
    tl.through_marks = true;
    Ok(())
}

/// STRIACLIPTHROUGHMARKSAVE: the `* UNA THROUGHMARKS` line (empty when the flag is off).
fn thrumarks_line(tl: &Timeline) -> String {
    if tl.through_marks {
        String::from("* UNA THROUGHMARKS\n")
    } else {
        String::new()
    }
}
// ---- STRIAWATCHRELINKSAVE (LEDGER SR9931): the * UNA MEDIAPATH line (named tail block) ----
// `* UNA MEDIAPATH <reel> "<path>"` is a movie reel's file after the host face's `relink` ([`crate::Source::media_path`],
// quoted by [`quote`]), written right after that reel's SOURCE (SIZE, TITLE, SEQRATE, SEQHOLES, SEQPATH) lines and only
// when set, so an EDL with no relinked reel writes as before; the host opens the reel from it when no `--src` names it (a
// relative path against the EDL's folder). A build without this block skips the line as an unknown `*` comment. A reel no
// SOURCE line above it declared, a second MEDIAPATH for one reel, a titled reel, a sequence reel (SEQPATH) or a path that
// is not one quoted non-empty word is a syntax error.

/// STRIAWATCHRELINKSAVE: a `* UNA MEDIAPATH` line applied to its (already declared) source; any other line is left alone.
fn mediapath_comment(l: &str, line: usize, tl: &mut Timeline) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA MEDIAPATH ") else { return Ok(()) };
    let (reel, q) = r.split_once(' ').ok_or(EdlError::Syntax { line })?;
    let path = unquote(q.trim()).filter(|p| !p.is_empty()).ok_or(EdlError::Syntax { line })?;
    let src = tl.sources.iter_mut().find(|s| s.reel == reel).filter(|s| s.media_path.is_none() && s.seq_path.is_none() && s.title.is_none()).ok_or(EdlError::Syntax { line })?;
    src.media_path = Some(path);
    Ok(())
}

/// STRIAWATCHRELINKSAVE: a source's `* UNA MEDIAPATH` line (empty when unset).
fn mediapath_line(src: &crate::Source) -> String {
    match &src.media_path {
        Some(p) => format!("* UNA MEDIAPATH {} {}\n", src.reel, quote(p)),
        None => String::new(),
    }
}

#[cfg(test)]
mod striawatchrelinksave_tests {
    use super::*;
    use crate::{Clip, Kind, Timeline};

    /// A (a movie reel) and B on V1.
    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
        tl
    }

    /// No path: the text carries no MEDIAPATH line. A's path (a space and a `"` in it) writes ONE line right after A's
    /// SOURCE line and reads back to the same timeline.
    #[test]
    fn striawatchrelinksave_mediapath_round_trip() {
        let plain = tl();
        assert!(!write(&plain, "t").unwrap().contains("MEDIAPATH"));
        let mut moved = tl();
        moved.sources[0].media_path = Some(String::from("/media/new dir/A \"take 2\".mp4"));
        let text = write(&moved, "t").unwrap();
        assert_eq!(text.matches("* UNA MEDIAPATH ").count(), 1);
        assert!(text.contains("* UNA MEDIAPATH A \"/media/new dir/A \\\"take 2\\\".mp4\"\n"), "{text}");
        assert_eq!(parse(&text, 25).unwrap(), moved);
        moved.sources[1].media_path = Some(String::from("B.mov"));
        assert_eq!(parse(&write(&moved, "t").unwrap(), 25).unwrap(), moved, "a relative path is the document's text");
    }

    /// Refused as syntax: an undeclared reel, a second line for one reel, an unquoted or empty path, a titled reel, a
    /// sequence reel, and a SEQPATH after a MEDIAPATH.
    #[test]
    fn striawatchrelinksave_mediapath_refusals() {
        let mut moved = tl();
        moved.sources[0].media_path = Some(String::from("/m/A.mp4"));
        let text = write(&moved, "t").unwrap();
        let line = "* UNA MEDIAPATH A \"/m/A.mp4\"\n";
        let n = text.lines().position(|l| l == line.trim_end()).unwrap() + 1;
        let with = |extra: &str| text.replacen(line, &format!("{line}{extra}"), 1);
        assert_eq!(parse(&with("* UNA MEDIAPATH A \"/m/B.mp4\"\n"), 25), Err(EdlError::Syntax { line: n + 1 }), "a second line");
        assert_eq!(parse(&with("* UNA MEDIAPATH Z \"/m/Z.mp4\"\n"), 25), Err(EdlError::Syntax { line: n + 1 }), "no such reel");
        assert_eq!(parse(&with("* UNA MEDIAPATH B /m/B.mp4\n"), 25), Err(EdlError::Syntax { line: n + 1 }), "unquoted");
        assert_eq!(parse(&with("* UNA MEDIAPATH B \"\"\n"), 25), Err(EdlError::Syntax { line: n + 1 }), "empty");
        assert_eq!(parse(&with("* UNA SEQPATH A \"/m/a_%04d.png\"\n"), 25), Err(EdlError::Syntax { line: n + 1 }), "SEQPATH on a MEDIAPATH reel");
        let mut seq = tl();
        seq.sources[1].seq_path = Some(String::from("/m/b_%04d.png"));
        let st = write(&seq, "t").unwrap();
        let sl = "* UNA SEQPATH B \"/m/b_%04d.png\"\n";
        let sn = st.lines().position(|l| l == sl.trim_end()).unwrap() + 1;
        assert_eq!(parse(&st.replacen(sl, &format!("{sl}* UNA MEDIAPATH B \"/m/B.mp4\"\n"), 1), 25), Err(EdlError::Syntax { line: sn + 1 }), "a sequence reel");
        let mut titled = tl();
        titled.sources[1].title = Some(String::from("Hello"));
        let tt = write(&titled, "t").unwrap();
        let tn = tt.lines().position(|l| l.starts_with("* UNA TITLE B ")).unwrap() + 1;
        let tline = tt.lines().nth(tn - 1).unwrap();
        assert_eq!(parse(&tt.replacen(&format!("{tline}\n"), &format!("{tline}\n* UNA MEDIAPATH B \"/m/B.mp4\"\n"), 1), 25), Err(EdlError::Syntax { line: tn + 1 }), "a titled reel");
    }
}

// ---- STRIASNAPSHOTEDL (LEDGER SR9918): the `* UNA SNAPSHOT` lines (named tail block) ----
// The editor's kept versions (`EditorState::snapshots_kept`) ride the document: after THE writer's own text, each version's
// own `write(t, "snapshot")` text, every non-empty line prefixed `* UNA SNAPSHOT "<name>" `, oldest first. Reading
// collects each name's lines and hands the body to THE parser. `parse` skips the lines (every `* UNA` arm matches its own
// prefix) and `relabel` leaves them (a drop-frame document never rewrites a version's own timecodes). `write` never emits
// the prefix itself (every comment it writes starts with its own word), so a version's body never holds a version.

/// STRIASNAPSHOTEDL: the prefix of every line of a kept version carried in the document.
pub const SNAPSHOT_LINE: &str = "* UNA SNAPSHOT ";

/// STRIASNAPSHOTEDL: `write(tl, title)` followed by each kept version's own text (see the block comment); with nothing kept,
/// `write`'s bytes.
pub fn write_kept(tl: &Timeline, title: &str, kept: &[(String, Timeline)]) -> Result<String, EdlError> {
    let mut s = write(tl, title)?;
    for (name, t) in kept {
        let q = quote(name);
        for l in write(t, "snapshot")?.lines().filter(|l| !l.trim().is_empty()) {
            s.push_str(SNAPSHOT_LINE);
            s.push_str(&q);
            s.push(' ');
            s.push_str(l);
            s.push('\n');
        }
    }
    Ok(s)
}

/// STRIASNAPSHOTEDL: the kept versions a document carries, in file order, each body read by [`parse`]. A malformed quoted
/// name, no text after it, or a name seen again after another version's lines is `Syntax` at that line; a body's own error
/// passes through, its line counted inside that version's text.
pub fn parse_kept(text: &str, fps_if_absent: u32) -> Result<Vec<(String, Timeline)>, EdlError> {
    let mut groups: Vec<(String, String)> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let Some(r) = raw.trim().strip_prefix(SNAPSHOT_LINE) else { continue };
        let bad = || EdlError::Syntax { line };
        let (name, rest) = unquote_head(r).ok_or_else(bad)?;
        let rest = rest.strip_prefix(' ').filter(|x| !x.trim().is_empty()).ok_or_else(bad)?;
        if groups.last().is_some_and(|(n, _)| *n == name) {
            if let Some((_, body)) = groups.last_mut() {
                body.push_str(rest);
                body.push('\n');
            }
        } else if groups.iter().any(|(n, _)| *n == name) {
            return Err(bad());
        } else {
            groups.push((name, format!("{rest}\n")));
        }
    }
    groups.into_iter().map(|(n, body)| parse(&body, fps_if_absent).map(|t| (n, t))).collect()
}
// ---- STRIATRACKLOCKEMPTY (LEDGER SR9946): an empty trailing track's LOCK / MUTE / SOLO / TGAIN lines are written (named tail block) ----
// The header writers (SR9200's `lock_lines`, SR837 / SR864's `carried_ch`) wrote a track's line only when a track of its
// kind at or after it holds a clip, because the reader once made tracks only up to the highest channel an event names.
// Since SR856 the `* UNA TRACKS` line is written exactly when a kind has an empty trailing track and the reader takes it as
// a floor, so EVERY track is re-created; this is the one predicate both writers read (NLE-TRACK-LOCK-EMPTY,
// NLE-TRACKS-FLAGS). `tracks_line` is SR856's own test, called, not copied.

/// STRIATRACKLOCKEMPTY: the reader re-creates track `ti` (a track of its kind at or after it holds a clip, or the header
/// carries `* UNA TRACKS`); `false` for no such track.
fn recreated(tl: &Timeline, ti: usize) -> bool {
    let Some(t) = tl.tracks.get(ti) else { return false };
    tl.tracks[ti..].iter().any(|u| u.kind == t.kind && !u.clips.is_empty()) || !tracks_line(tl).is_empty()
}

// ---- STRIAEXPORTPRESETOPTS (LEDGER SR9917): the knob preset's word on its own `* UNA EXPORTKNOB` line (named tail block) ----
// `* UNA EXPORTKNOB "<name>" <word>` is the knob preset's word ([`crate::ExportPreset::knob`], a name of
// [`crate::export_presets::PRESETS`]) the saved export ran with, written directly after that preset's `* UNA EXPORT` line
// and only when a word is kept, so every document without one writes byte for byte as before (the `* UNA EXPORT` line and
// its parser are unchanged). The name is read by the one quote reader [`unquote_head`], the word by the one lookup
// [`crate::export_presets::preset_named`]. A syntax error: a name no `* UNA EXPORT` line has named yet, an unknown or
// missing word, trailing text, or a second knob line for one name. An older build skips the line as an unknown comment
// and runs the preset at the default encoder settings.

/// STRIAEXPORTPRESETOPTS: a `* UNA EXPORTKNOB` line applied to the preset of its name; any other line is left alone.
fn export_knob_comment(l: &str, line: usize, tl: &mut Timeline) -> Result<(), EdlError> {
    let Some(r) = l.strip_prefix("* UNA EXPORTKNOB ") else { return Ok(()) };
    let bad = || EdlError::Syntax { line };
    let (name, rest) = unquote_head(r).ok_or_else(bad)?;
    let word = rest.strip_prefix(' ').ok_or_else(bad)?;
    let knob = crate::export_presets::preset_named(word).ok_or_else(bad)?;
    let p = tl.export_presets.iter_mut().find(|p| p.name == name).ok_or_else(bad)?;
    if p.knob.is_some() {
        return Err(bad());
    }
    p.knob = Some(String::from(knob.name));
    Ok(())
}

/// STRIAEXPORTPRESETOPTS: the preset's `* UNA EXPORTKNOB` line (empty with no word kept).
fn export_knob_line(p: &crate::ExportPreset) -> String {
    p.knob.as_ref().map(|w| format!("* UNA EXPORTKNOB {} {w}\n", quote(&p.name))).unwrap_or_default()
}

#[cfg(test)]
mod striaexportpresetopts_tests {
    use super::*;
    use crate::{Clip, ExportPreset, Kind, PresetRange, Timeline};

    fn cut() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl
    }

    fn preset(name: &str, knob: Option<&str>) -> ExportPreset {
        ExportPreset { name: String::from(name), dir: String::from("/d"), fmt: String::from("h264"), audio: String::from("aac:64"), range: PresetRange::Whole, knob: knob.map(String::from) }
    }

    /// STRIAEXPORTPRESETOPTS M3: two presets, one with a knob word and one without: the knob line follows its own preset's
    /// EXPORT line only, the document parses back equal and rewrites byte-equal; with no word kept no knob line is written
    /// and the text is the same as the plain preset's (byte-identical to the documents before this line existed).
    #[test]
    fn striaexportpresetopts_knob_round_trip() {
        let tl = cut().put_export_preset(preset("P \"x\"", Some("proxy"))).unwrap().put_export_preset(preset("Q", None)).unwrap();
        let s = write(&tl, "T").unwrap();
        let want = "* UNA EXPORT \"P \\\"x\\\"\" h264 aac:64 all \"/d\"\n* UNA EXPORTKNOB \"P \\\"x\\\"\" proxy\n* UNA EXPORT \"Q\" h264 aac:64 all \"/d\"\n";
        assert!(s.contains(want), "{s}");
        let back = parse(&s, 25).unwrap();
        assert_eq!(back, tl);
        assert_eq!(write(&back, "T").unwrap(), s);
        let plain = cut().put_export_preset(preset("Q", None)).unwrap();
        let p = write(&plain, "T").unwrap();
        assert!(!p.contains("EXPORTKNOB"), "{p}");
        assert!(p.contains("* UNA EXPORT \"Q\" h264 aac:64 all \"/d\"\n"), "{p}");
        assert_eq!(parse(&p, 25).unwrap(), plain);
    }

    /// STRIAEXPORTPRESETOPTS M3: a malformed knob line is refused by name at its own line.
    #[test]
    fn striaexportpresetopts_bad_knob_lines_refused() {
        let head = write(&cut(), "T").unwrap();
        let with = |l: &str| head.replacen("* UNA FPS 25\n", &format!("* UNA FPS 25\n* UNA EXPORT \"A\" png wav all \"/d\"\n{l}\n"), 1);
        for bad in ["* UNA EXPORTKNOB \"B\" proxy", "* UNA EXPORTKNOB \"A\" fast", "* UNA EXPORTKNOB \"A\" proxy x", "* UNA EXPORTKNOB \"A\" ",
                    "* UNA EXPORTKNOB \"A\"", "* UNA EXPORTKNOB A proxy"] {
            assert_eq!(parse(&with(bad), 25), Err(EdlError::Syntax { line: 5 }), "{bad}");
        }
        let twice = with("* UNA EXPORTKNOB \"A\" web\n* UNA EXPORTKNOB \"A\" proxy");
        assert_eq!(parse(&twice, 25), Err(EdlError::Syntax { line: 6 }));
        let before = head.replacen("* UNA FPS 25\n", "* UNA FPS 25\n* UNA EXPORTKNOB \"A\" web\n* UNA EXPORT \"A\" png wav all \"/d\"\n", 1);
        assert_eq!(parse(&before, 25), Err(EdlError::Syntax { line: 4 }), "a name no EXPORT line has named yet");
        let ok = parse(&with("* UNA EXPORTKNOB \"A\" web"), 25).unwrap();
        assert_eq!(ok.export_preset("A").and_then(|p| p.knob.as_deref()), Some("web"));
    }
}
