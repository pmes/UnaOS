// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT-WORDS (LEDGER SR1418): THE export word table and its ONE parse. The words a person types or picks to
//! choose an export (the picture, the sound, the container, `crash-safe`, the H.264 rate and plan words, a preset, the
//! size, the range) live here once. The host's CLI (`nle export`), the host editor face's `export` verb and STRIA.ELF
//! all call [`parse`]; timeline_core keeps only the word's NAME and class (`face::words`).
//!
//! **One grammar on both roads.** A word is one of its row's spellings, followed by its value when the row takes one.
//! - The face also takes the positional words it always took: a lone format word is the picture, the last audio word is
//!   the sound, a lone other word is the directory, and `<dir> <format>`.
//! - The CLI takes only the `--` spellings; any other word is unknown ([`Refusal::Unknown`]), and the tool names its
//!   nearest flag.
//!
//! **Last written wins.** A preset is a starting point: it sets its row's picture, sound, qp, crf, scenecut, aq and
//! scale, and clears the bitrate. A word written after it changes that one value (a `bitrate` after a crf preset drops
//! the crf, SR948's rule). A preset written after a word replaces that word's value. [`Choice::words`] states the
//! effective choice and names each override once.
//!
//! **Refusals are named in the spelling the person typed.** A word another one needs is spelled in the same road's
//! style: `two-pass needs bitrate` on the face, `--two-pass needs --bitrate` on the CLI.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use demux_core::Timebase;
use timeline_core::export_presets::{AAC_KBPS, ExportPreset, preset_in, preset_words_in};

use crate::{AudioOut, Container, H264Opts, Options};

/// Which road a word list came from: the face's (positional words too) or the CLI's (`--` spellings only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Road {
    Face,
    Cli,
}

/// What a row's word takes after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arg {
    /// Nothing: a switch.
    None,
    /// An optional whole number 0..=255: the next word when it is one, else this default.
    Opt(u8),
    /// A whole number 0..=255.
    U8,
    /// A whole number 0..=4294967295 (the text every other whole-number knob shows).
    U32,
    /// A whole number above 0.
    Pos,
    /// A fraction within 0..=1.
    Frac01,
    /// A number within 0..=[`QBLUR_MAX`].
    QBlur,
    /// An integer within 0..=51.
    QpStep,
    /// A whole number within 0..=4.
    Bframes,
    /// One of [`VIDEO_NAMES`].
    Video,
    /// An audio word ([`audio_named`]).
    Audio,
    /// A preset name.
    Preset,
    /// `k=v,...` over [`PASS2_KEYS`].
    Pass2,
    /// Any text, checked by its user (`range`, `--pass`, `--stats`).
    Text,
}

/// One word of the table.
#[derive(Debug, Clone, Copy)]
pub struct Word {
    /// The row's name (its face spelling).
    pub name: &'static str,
    /// Every spelling a person may type, the face's first.
    pub spell: &'static [&'static str],
    pub arg: Arg,
    /// The value's word as help shows it (`N`, `F`, `<kbps>`, ...), empty for none.
    pub value: &'static str,
    /// Which roads take it: (face, cli).
    pub roads: (bool, bool),
    /// One line for help, in a person's words.
    pub help: &'static str,
}

/// The video words (`--video`'s values, the face's format words).
pub const VIDEO_NAMES: [&str; 5] = ["h264", "png", "i420", "y4m", "raw"];
/// The audio words (`--audio`'s values, the face's audio words); `aac` also as `aac:KBPS`.
pub const AUDIO_NAMES: [&str; 4] = ["wav", "aac", "mp4", "none"];
/// The keys of `pass2 k=v,...`, x264's names.
pub const PASS2_KEYS: [&str; 4] = ["qcomp", "cplxblur", "qblur", "qpstep"];
/// The largest `qblur` taken (x264 takes any non-negative; 16 keeps the blur window at 65 pictures).
pub const QBLUR_MAX: f64 = 16.0;
/// The AAC-LC rate of the bare `aac` word, kb/s.
pub const DEFAULT_AAC_KBPS: u32 = AAC_KBPS;
/// The `crash-safe` word's help, exactly.
pub const CRASH_SAFE_HELP: &str = "can be played while it is being written; safe if interrupted";

/// THE table, in help order.
pub const WORDS: &[Word] = &[
    Word { name: "video", spell: &["video", "--video"], arg: Arg::Video, value: "h264|png|i420|y4m|raw", roads: (true, true), help: "the picture: an H.264 movie (the default), a PNG per frame, or raw frames (i420, y4m, raw)" },
    Word { name: "png", spell: &["--png"], arg: Arg::None, value: "", roads: (false, true), help: "the same as video png" },
    Word { name: "audio", spell: &["audio", "--audio"], arg: Arg::Audio, value: "wav|aac|mp4|none|aac:KBPS", roads: (true, true), help: "the sound: a WAV file beside it (the default), AAC in the movie at 128 kb/s or at KBPS, PCM in the movie, or none" },
    Word { name: "aac", spell: &["--aac"], arg: Arg::None, value: "", roads: (false, true), help: "the same as audio aac" },
    Word { name: "mkv", spell: &["mkv", "--mkv"], arg: Arg::None, value: "", roads: (true, true), help: "a Matroska file instead of MP4" },
    Word { name: "crash-safe", spell: &["crash-safe", "fragmented", "--crash-safe", "--fragmented"], arg: Arg::None, value: "", roads: (true, true), help: CRASH_SAFE_HELP },
    Word { name: "preset", spell: &["--preset"], arg: Arg::Preset, value: "NAME", roads: (true, true), help: "a ready mix of the words here (web, archive, proxy, or your own); a word after it changes one of its values" },
    Word { name: "bitrate", spell: &["bitrate", "--bitrate"], arg: Arg::Pos, value: "KBPS", roads: (true, true), help: "aim at KBPS kilobits a second" },
    Word { name: "crf", spell: &["crf", "--crf"], arg: Arg::U8, value: "N", roads: (true, true), help: "aim at a quality instead of a bitrate (lower is better; 23 is good)" },
    Word { name: "qp", spell: &["qp", "--qp"], arg: Arg::U8, value: "N", roads: (true, true), help: "a fixed quality step when no bitrate or crf is given (26)" },
    Word { name: "gop", spell: &["gop", "--gop"], arg: Arg::U32, value: "N", roads: (true, true), help: "a full picture every N frames (one a second by default)" },
    Word { name: "scenecut", spell: &["scenecut", "--scenecut"], arg: Arg::Opt(40), value: "[K]", roads: (true, true), help: "start a full picture at a cut (K: how different, 40 by default)" },
    Word { name: "min-keyint", spell: &["min-keyint", "--min-keyint"], arg: Arg::U32, value: "N", roads: (true, true), help: "no cut's full picture sooner than N frames after the last (needs scenecut)" },
    Word { name: "aq", spell: &["aq", "--aq"], arg: Arg::Opt(10), value: "[K]", roads: (true, true), help: "give flat areas more care (K in tenths, 10 by default)" },
    Word { name: "bframes", spell: &["bframes", "--bframes"], arg: Arg::Bframes, value: "N", roads: (true, true), help: "let up to N pictures borrow from the next one (smaller files)" },
    Word { name: "hrd", spell: &["hrd", "--hrd"], arg: Arg::None, value: "", roads: (true, true), help: "keep the stream within a player's buffer (needs bitrate)" },
    Word { name: "two-pass", spell: &["two-pass", "--two-pass"], arg: Arg::None, value: "", roads: (true, true), help: "look at the whole range first, then spend the bitrate where it is needed (needs bitrate)" },
    Word { name: "qcomp", spell: &["qcomp", "--qcomp"], arg: Arg::Frac01, value: "F", roads: (true, true), help: "two-pass: how much the bitrate follows the picture's complexity (0.6)" },
    Word { name: "cplxblur", spell: &["cplxblur", "--cplxblur"], arg: Arg::U32, value: "N", roads: (true, true), help: "two-pass: smooth the complexity over N pictures (20)" },
    Word { name: "qblur", spell: &["qblur", "--qblur"], arg: Arg::QBlur, value: "F", roads: (true, true), help: "two-pass: smooth the quality steps (0.5)" },
    Word { name: "qpstep", spell: &["qpstep", "--qpstep"], arg: Arg::QpStep, value: "N", roads: (true, true), help: "two-pass: the largest quality step from one picture to the next (4)" },
    Word { name: "pass2", spell: &["pass2", "--pass2"], arg: Arg::Pass2, value: "k=v,...", roads: (true, true), help: "two-pass: any of qcomp, cplxblur, qblur, qpstep in one word" },
    Word { name: "pass", spell: &["--pass"], arg: Arg::Text, value: "1|2", roads: (false, true), help: "run one pass of a two-pass export, its records in the --stats file" },
    Word { name: "stats", spell: &["--stats"], arg: Arg::Text, value: "<file>", roads: (false, true), help: "the two-pass records' file for --pass" },
    Word { name: "scale", spell: &["scale", "--scale"], arg: Arg::U32, value: "N", roads: (true, true), help: "make the picture N times smaller" },
    Word { name: "skip-space-check", spell: &["skip-space-check", "--skip-space-check"], arg: Arg::None, value: "", roads: (true, true), help: "start even when the space check says it will not fit" },
    Word { name: "range", spell: &["range"], arg: Arg::Text, value: "IN..OUT", roads: (true, false), help: "export these frames or timecodes instead of the marked range" },
    Word { name: "all", spell: &["--all"], arg: Arg::None, value: "", roads: (true, false), help: "export the whole timeline, not the marked range" },
];

/// The row a typed word names on `road`.
pub fn row(w: &str, road: Road) -> Option<&'static Word> {
    WORDS.iter().find(|r| r.spell.contains(&w) && if road == Road::Face { r.roads.0 } else { r.roads.1 && w.starts_with("--") })
}

/// Whether the row takes a value after it (`Opt` takes one when the next word is a number).
pub fn takes_value(r: &Word) -> bool {
    !matches!(r.arg, Arg::None | Arg::Opt(_))
}

/// THE audio table by name: `wav`, `mp4`, `none`, `aac` at [`DEFAULT_AAC_KBPS`], `aac:K` at K kb/s (K in digits, above
/// 0). None for any other word.
pub fn audio_named(word: &str) -> Option<AudioOut> {
    Some(match word.split_once(':') {
        None => match word {
            "wav" => AudioOut::Wav,
            "mp4" => AudioOut::Mp4,
            "aac" => AudioOut::Aac(DEFAULT_AAC_KBPS),
            "none" => AudioOut::None,
            _ => return None,
        },
        Some(("aac", k)) => AudioOut::Aac(timeline_core::aac_kbps_word(k)?),
        Some(_) => return None,
    })
}

/// The word [`audio_named`] takes for `audio` (its inverse).
pub fn audio_word(audio: &AudioOut) -> String {
    match *audio {
        AudioOut::Wav => "wav".to_string(),
        AudioOut::Mp4 => "mp4".to_string(),
        AudioOut::None => "none".to_string(),
        AudioOut::Aac(DEFAULT_AAC_KBPS) => "aac".to_string(),
        AudioOut::Aac(k) => format!("aac:{k}"),
    }
}

/// `qcomp F`: a finite fraction within 0..=1 as (round(F x 100), 100).
pub fn qcomp_of(s: &str) -> Option<(i64, i64)> {
    let f: f64 = s.trim().parse().ok()?;
    if !f.is_finite() || !(0.0..=1.0).contains(&f) {
        return None;
    }
    Some(((f * 100.0 + 0.5) as i64, 100)) // round half away from zero for f >= 0, without std's `round`
}

/// `qblur F`: a finite number within 0..=[`QBLUR_MAX`] as Q8.
pub fn qblur_of(s: &str) -> Option<u32> {
    let f: f64 = s.trim().parse().ok()?;
    if !f.is_finite() || !(0.0..=QBLUR_MAX).contains(&f) {
        return None;
    }
    Some((f * 256.0 + 0.5) as u32) // round, f >= 0
}

/// `qpstep N`: an integer within 0..=51.
pub fn qpstep_of(s: &str) -> Option<u8> {
    s.trim().parse::<u8>().ok().filter(|&q| i32::from(q) <= h264enc_core::rc::QP_MAX)
}

/// What a whole-number knob takes, as its refusal says it: `qp` / `crf` a u8, every other a u32.
pub fn knob_what(flag: &str) -> String {
    match flag.trim_start_matches('-') {
        "qp" | "crf" => format!("not a whole number within 0..={}", u8::MAX),
        _ => format!("not a whole number within 0..={}", u32::MAX),
    }
}

/// A refusal: the sentence (in the spelling typed), or a word no row takes on the CLI (the tool names its nearest flag).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Said(String),
    Unknown(String),
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Refusal::Said(s) => f.write_str(s),
            Refusal::Unknown(w) => write!(f, "{w}: unknown word"),
        }
    }
}

fn said<T>(s: String) -> Result<T, Refusal> {
    Err(Refusal::Said(s))
}

/// The two-pass mode a choice asks for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum TwoPass {
    #[default]
    Off,
    /// `two-pass`: a first pass in this run.
    InProcess,
    /// `--pass 1 --stats FILE` (CLI).
    Pass1(String),
    /// `--pass 2 --stats FILE` (CLI).
    Pass2(String),
}

/// What a parse asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// A [`VIDEO_NAMES`] word.
    pub video: &'static str,
    /// The H.264 options (`two_pass_stats` is the run's to fill).
    pub h264: H264Opts,
    pub audio: AudioOut,
    pub container: Container,
    /// `crash-safe`: the MP4 written fragmented ([`Options::fragmented`]).
    pub fragmented: bool,
    /// The picture's divisor (1 = the timeline's size).
    pub scale: u8,
    pub two_pass: TwoPass,
    /// `--all`: the whole timeline.
    pub all: bool,
    /// `range IN..OUT` as typed ([`range_ticks`] reads it).
    pub range: Option<String>,
    /// The face's directory word.
    pub dir: Option<String>,
    /// The preset in the words (typed or picked), the last one written.
    pub preset: Option<&'static str>,
    /// Each word that changed a value of the preset, as `with bitrate 400 in place of its crf`.
    pub overrides: Vec<String>,
    /// Each word the preset replaced (written before it).
    pub replaced: Vec<String>,
    /// STRIAEXPORT-FIT (SR1459): `skip-space-check`: start even when the space check refuses.
    pub skip_space: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Choice { video: "h264", h264: H264Opts::default(), audio: AudioOut::Wav, container: Container::Mp4, fragmented: false, scale: 1, two_pass: TwoPass::Off, all: false, range: None, dir: None, preset: None, overrides: Vec::new(), replaced: Vec::new(), skip_space: false }
    }
}

/// Who set a value last.
#[derive(Debug, Clone, PartialEq, Eq)]
enum By {
    Default,
    Preset,
    Typed(String),
}

/// A value the preset sets: its slot in [`Parse::by`], its name in an override sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Video,
    Audio,
    Qp,
    Crf,
    Bitrate,
    Scenecut,
    Aq,
    Scale,
}

const SLOTS: [Slot; 8] = [Slot::Video, Slot::Audio, Slot::Qp, Slot::Crf, Slot::Bitrate, Slot::Scenecut, Slot::Aq, Slot::Scale];

struct Parse {
    c: Choice,
    by: [By; 8],
    /// The typed spellings of the words that need others (for the refusals), in the order typed.
    typed: Vec<(&'static str, String)>,
    /// Whether the crf is the preset's (a later `bitrate` drops it).
    preset_crf: bool,
    /// The two-pass plan's knobs were typed (needs two-pass).
    plan: Option<String>,
    pass: Option<String>,
    stats: Option<String>,
}

fn slot_i(s: Slot) -> usize {
    SLOTS.iter().position(|x| *x == s).unwrap_or(0)
}

impl Parse {
    /// The preset's value `s` as an override's tail (`its crf`, `its h264`).
    fn preset_value(&self, s: Slot) -> String {
        match s {
            Slot::Video => self.c.video.to_string(),
            Slot::Audio => audio_word(&self.c.audio),
            Slot::Qp => "qp".to_string(),
            Slot::Crf => "crf".to_string(),
            Slot::Bitrate => "bitrate".to_string(),
            Slot::Scenecut => "scenecut".to_string(),
            Slot::Aq => "aq".to_string(),
            Slot::Scale => "scale".to_string(),
        }
    }

    /// A typed word `said` sets slot `s`: an override when the preset set it.
    fn set(&mut self, s: Slot, said: &str) {
        let i = slot_i(s);
        if self.by[i] == By::Preset {
            let its = self.preset_value(s);
            self.c.overrides.push(format!("with {said} in place of its {its}"));
        }
        self.by[i] = By::Typed(said.to_string());
    }

    fn apply_preset(&mut self, p: &ExportPreset) {
        for (i, s) in SLOTS.iter().enumerate() {
            if let By::Typed(w) = &self.by[i] {
                if !self.c.replaced.contains(w) {
                    self.c.replaced.push(w.clone());
                }
            }
            if *s != Slot::Bitrate || self.c.h264.bitrate.is_some() {
                self.by[i] = By::Preset;
            }
        }
        self.c.video = VIDEO_NAMES.iter().copied().find(|v| *v == p.video).unwrap_or("h264");
        self.c.audio = audio_named(p.audio).unwrap_or(AudioOut::Wav);
        self.c.h264.qp = p.qp;
        self.c.h264.crf = p.crf;
        self.c.h264.bitrate = None;
        self.c.h264.scenecut = p.scenecut;
        self.c.h264.aq = p.aq;
        self.c.scale = p.scale;
        self.c.preset = Some(p.name);
        self.preset_crf = p.crf.is_some();
        self.c.overrides.clear();
    }

    /// The first typed word of row `name` (its spelling).
    fn typed(&self, name: &str) -> Option<&str> {
        self.typed.iter().find(|(n, _)| *n == name).map(|(_, w)| w.as_str())
    }
}

/// `name` spelled in the style of `like` (`--` before it when `like` has it).
fn styled(like: &str, name: &str) -> String {
    if like.starts_with("--") { format!("--{name}") } else { name.to_string() }
}

/// The positional words' kinds (the face's grammar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pos {
    Dir,
    Video,
    Audio,
}

/// THE parse: `words` (after the verb; on the CLI, after the tool's own `--fps` / `--src` / `--out` / `--all` /
/// `--range`), `presets` the road's preset table, `picked` the face's picked preset (None on the CLI). The picked preset
/// applies when it is in force ([`picked_preset_in_force`]), FIRST, as the starting point.
pub fn parse(words: &[&str], presets: &'static [ExportPreset], road: Road, picked: Option<&'static ExportPreset>) -> Result<Choice, Refusal> {
    let mut p = Parse { c: Choice::default(), by: core::array::from_fn(|_| By::Default), typed: Vec::new(), preset_crf: false, plan: None, pass: None, stats: None };
    // The tokens: named words with their values, and the face's positional words.
    let mut named: Vec<(usize, &'static Word, &str, Option<&str>)> = Vec::new();
    let mut pos: Vec<(usize, &str)> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        match row(w, road) {
            Some(r) => {
                let v = match r.arg {
                    Arg::None => None,
                    Arg::Opt(_) => match words.get(i + 1).filter(|n| n.parse::<u8>().is_ok()) {
                        Some(n) => {
                            i += 1;
                            Some(*n)
                        }
                        None => None,
                    },
                    _ => match words.get(i + 1) {
                        Some(n) => {
                            i += 1;
                            Some(*n)
                        }
                        None => return said(format!("{w}: a value is required")),
                    },
                };
                named.push((i, r, w, v));
            }
            None if road == Road::Face => pos.push((i, w)),
            None => return Err(Refusal::Unknown(w.to_string())),
        }
        i += 1;
    }
    // The face's positional words (its grammar, unchanged): the last audio word of one to three, then `[<dir>] [<fmt>]`.
    let mut kinds: Vec<(usize, Pos, &str)> = Vec::new();
    if road == Road::Face {
        let n = pos.len();
        let usage = || usage(presets);
        if let Some(&(_, last)) = pos.last() {
            if (1..=3).contains(&n) && audio_named(last).is_none() {
                if let Some(k) = last.strip_prefix("aac:") {
                    return said(format!("aac rate \"{k}\": {}; the words are {}", timeline_core::face::vocab::AAC_RATE_RULE, usage()));
                }
            }
            if let Some(AudioOut::Aac(k)) = audio_named(last).filter(|_| (2..=3).contains(&n)) {
                let (c, rate) = crate::aac_ceiling();
                if k > c {
                    return said(format!("aac rate \"{k}\": above the AAC-LC ceiling of {c} kb/s (2 channels at {rate} Hz); the words are {}", usage()));
                }
            }
        }
        let mut rest = pos.clone();
        match (n, pos.last().and_then(|(_, w)| audio_named(w))) {
            (1..=3, Some(_)) => {
                let (at, w) = rest.pop().unwrap_or((0, ""));
                kinds.push((at, Pos::Audio, w));
            }
            (3, None) => {
                let w = rest.last().map_or("", |x| x.1);
                return said(format!("unknown audio {w}; the words are {}", usage()));
            }
            _ => {}
        }
        match rest.as_slice() {
            [] => {}
            [(at, f)] if VIDEO_NAMES.contains(f) => kinds.push((*at, Pos::Video, f)),
            [(at, d)] => kinds.push((*at, Pos::Dir, d)),
            [(a, d), (b, f)] => {
                if !VIDEO_NAMES.contains(f) {
                    return said(format!("unknown format {f} ({})", VIDEO_NAMES.join("|")));
                }
                kinds.push((*a, Pos::Dir, d));
                kinds.push((*b, Pos::Video, f));
            }
            _ => return said(format!("usage: {}", usage())),
        }
    }
    // The picked preset (face): the starting point, when in force.
    if let Some(pk) = picked.filter(|_| road == Road::Face && picked_preset_in_force(words)) {
        p.apply_preset(pk);
        p.c.replaced.clear();
    }
    // Apply in the order written.
    enum Tok<'a> {
        N(&'static Word, &'a str, Option<&'a str>),
        P(Pos, &'a str),
    }
    let mut toks: Vec<(usize, Tok)> = named.into_iter().map(|(at, r, w, v)| (at, Tok::N(r, w, v))).collect();
    toks.extend(kinds.into_iter().map(|(at, k, w)| (at, Tok::P(k, w))));
    toks.sort_by_key(|t| t.0);
    for (_, t) in toks {
        match t {
            Tok::P(Pos::Dir, d) => p.c.dir = Some(d.to_string()),
            Tok::P(Pos::Video, f) => {
                p.set(Slot::Video, f);
                p.c.video = VIDEO_NAMES.iter().copied().find(|v| *v == f).unwrap_or("h264");
            }
            Tok::P(Pos::Audio, a) => {
                p.set(Slot::Audio, a);
                p.c.audio = audio_named(a).unwrap_or(AudioOut::Wav);
            }
            Tok::N(r, w, v) => apply(&mut p, r, w, v, presets)?,
        }
    }
    check(&mut p, road)?;
    Ok(p.c)
}

/// One named word onto the parse.
fn apply(p: &mut Parse, r: &'static Word, w: &str, v: Option<&str>, presets: &'static [ExportPreset]) -> Result<(), Refusal> {
    let val = v.unwrap_or("");
    let said_as = |v: &str| if v.is_empty() { w.to_string() } else { format!("{} {v}", w.trim_start_matches('-')) };
    p.typed.push((r.name, w.to_string()));
    let u8_of = |s: &str| s.parse::<u8>().map_err(|_| Refusal::Said(format!("{w} {s}: {}", knob_what(w))));
    let u32_of = |s: &str| s.parse::<u32>().map_err(|_| Refusal::Said(format!("{w} {s}: {}", knob_what(w))));
    match r.name {
        "video" => {
            let Some(f) = VIDEO_NAMES.iter().copied().find(|f| *f == val) else { return said(format!("{w} {val}: one of {}", VIDEO_NAMES.join("|"))) };
            p.set(Slot::Video, val);
            p.c.video = f;
        }
        "png" => {
            p.set(Slot::Video, "png");
            p.c.video = "png";
        }
        "audio" => {
            let Some(a) = audio_named(val) else { return said(format!("{w} {val}: one of {}|aac:KBPS", AUDIO_NAMES.join("|"))) };
            if let AudioOut::Aac(k) = a {
                let (c, rate) = crate::aac_ceiling();
                if k > c {
                    return said(format!("{w} {val}: above the AAC-LC ceiling of {c} kb/s (2 channels at {rate} Hz)")); // SR1419: the ceiling no mix lifts, at the parse, before any file
                }
            }
            p.set(Slot::Audio, val);
            p.c.audio = a;
        }
        "aac" => {
            p.set(Slot::Audio, "aac");
            p.c.audio = AudioOut::Aac(DEFAULT_AAC_KBPS);
        }
        "mkv" => p.c.container = Container::Mkv,
        "crash-safe" => p.c.fragmented = true,
        "preset" => {
            let Some(pr) = preset_in(presets, val) else { return said(format!("{w} {val}: one of {}", preset_words_in(presets))) };
            p.apply_preset(pr);
        }
        "bitrate" => {
            let b = val.parse::<u32>().ok().filter(|&b| b > 0).ok_or_else(|| Refusal::Said(format!("{w} {val}: not a positive integer")))?;
            if p.preset_crf {
                p.preset_crf = false;
                p.c.h264.crf = None;
                if p.by[slot_i(Slot::Crf)] == By::Preset {
                    p.c.overrides.push(format!("with {} in place of its crf", said_as(val)));
                    p.by[slot_i(Slot::Crf)] = By::Default;
                }
                p.by[slot_i(Slot::Bitrate)] = By::Typed(said_as(val));
            } else {
                p.set(Slot::Bitrate, &said_as(val));
            }
            p.c.h264.bitrate = Some(b);
        }
        "crf" => {
            let c = u8_of(val)?;
            p.preset_crf = false;
            p.set(Slot::Crf, &said_as(val));
            p.c.h264.crf = Some(c);
        }
        "qp" => {
            let q = u8_of(val)?;
            p.set(Slot::Qp, &said_as(val));
            p.c.h264.qp = q;
        }
        "gop" => p.c.h264.gop = Some(u32_of(val)?),
        "min-keyint" => p.c.h264.min_keyint = Some(u32_of(val)?),
        "scenecut" | "aq" => {
            let k = match (v, r.arg) {
                (Some(n), _) => n.parse::<u8>().unwrap_or(0),
                (None, Arg::Opt(d)) => d,
                _ => 0,
            };
            let s = if r.name == "aq" { Slot::Aq } else { Slot::Scenecut };
            p.set(s, &said_as(val));
            if r.name == "aq" { p.c.h264.aq = Some(k) } else { p.c.h264.scenecut = Some(k) }
        }
        "bframes" => {
            let n = val.parse::<u8>().ok().filter(|&n| n <= 4).ok_or_else(|| Refusal::Said(format!("{w} {val}: not a whole number within 0..=4")))?;
            p.c.h264.bframes = Some(n);
        }
        "hrd" => p.c.h264.hrd = true,
        "two-pass" => p.c.two_pass = TwoPass::InProcess,
        "qcomp" => {
            p.c.h264.qcomp = Some(qcomp_of(val).ok_or_else(|| Refusal::Said(format!("{w} {val}: not a fraction within 0..=1")))?);
            p.plan.get_or_insert_with(|| w.to_string());
        }
        "cplxblur" => {
            p.c.h264.cplxblur = Some(u32_of(val)?);
            p.plan.get_or_insert_with(|| w.to_string());
        }
        "qblur" => {
            p.c.h264.qblur_q8 = Some(qblur_of(val).ok_or_else(|| Refusal::Said(format!("{w} {val}: not a number within 0..={QBLUR_MAX}")))?);
            p.plan.get_or_insert_with(|| w.to_string());
        }
        "qpstep" => {
            p.c.h264.qpstep = Some(qpstep_of(val).ok_or_else(|| Refusal::Said(format!("{w} {val}: not an integer within 0..={}", h264enc_core::rc::QP_MAX)))?);
            p.plan.get_or_insert_with(|| w.to_string());
        }
        "pass2" => {
            pass2_into(val, &mut p.c.h264).map_err(|e| Refusal::Said(format!("{w} {e}")))?;
            p.plan.get_or_insert_with(|| w.to_string());
        }
        "pass" => p.pass = Some(val.to_string()),
        "stats" => p.stats = Some(val.to_string()),
        "scale" => {
            let s = val.parse::<u8>().map_err(|_| Refusal::Said(format!("{w} {val}: {}", knob_what(w))))?;
            p.set(Slot::Scale, &said_as(val));
            p.c.scale = s;
        }
        "range" => p.c.range = Some(val.to_string()),
        "all" => p.c.all = true,
        "skip-space-check" => p.c.skip_space = true,
        _ => {}
    }
    Ok(())
}

/// `pass2 k=v,...`'s items onto `o` (each knob's own parse and text; the later of a key written twice wins).
pub fn pass2_into(s: &str, o: &mut H264Opts) -> Result<(), String> {
    for item in s.split(',') {
        let (k, v) = item.split_once('=').ok_or_else(|| format!("{item}: not k=v"))?;
        match k.trim() {
            "qcomp" => o.qcomp = Some(qcomp_of(v).ok_or_else(|| format!("qcomp {v}: not a fraction within 0..=1"))?),
            "cplxblur" => o.cplxblur = Some(v.trim().parse().map_err(|_| format!("cplxblur {v}: {}", knob_what("cplxblur")))?),
            "qblur" => o.qblur_q8 = Some(qblur_of(v).ok_or_else(|| format!("qblur {v}: not a number within 0..={QBLUR_MAX}"))?),
            "qpstep" => o.qpstep = Some(qpstep_of(v).ok_or_else(|| format!("qpstep {v}: not an integer within 0..={}", h264enc_core::rc::QP_MAX))?),
            k => return Err(format!("unknown pass2 key {k} ({})", PASS2_KEYS.join("|"))),
        }
    }
    Ok(())
}

/// The words against each other, after all are read (the face's order: two-pass, the plan, the rate words; then the
/// CLI's pass file, as the CLI checked it first; then the picture and the container).
fn check(p: &mut Parse, road: Road) -> Result<(), Refusal> {
    if road == Road::Cli {
        // The CLI's order before the table (`nle export`'s option checks, then `two_pass_of`'s mode): kept so a refusal it
        // named first is still named first.
        if let (Some(b), Some(c)) = (p.typed("bitrate").filter(|_| p.c.h264.bitrate.is_some()), p.typed("crf").filter(|_| p.c.h264.crf.is_some())) {
            return said(format!("{b} and {c} are exclusive"));
        }
        p.c.two_pass = match (core::mem::take(&mut p.c.two_pass), p.pass.take(), p.stats.take()) {
            (TwoPass::InProcess, Some(_), _) => return said("--two-pass and --pass are exclusive".into()),
            (TwoPass::InProcess, None, Some(_)) => return said("--stats needs --pass 1|2".into()),
            (_, Some(n), _) if n.parse::<u8>().is_err() => return said(format!("--pass {n}: not 1 or 2")),
            (m, None, None) => m,
            (_, None, Some(_)) => return said("--stats needs --pass 1|2".into()),
            (_, Some(_), None) => return said("--pass needs --stats <file>".into()),
            (_, Some(n), Some(f)) if n == "1" => TwoPass::Pass1(f),
            (_, Some(n), Some(f)) if n == "2" => TwoPass::Pass2(f),
            (_, Some(n), Some(_)) if n.parse::<u8>().is_err() => return said(format!("--pass {n}: not 1 or 2")),
            (_, Some(_), Some(_)) => return said("--pass takes 1 or 2".into()),
        };
    }
    let o = &p.c.h264;
    let tp = p.typed("two-pass").map(str::to_owned);
    if let Some(t) = &tp {
        if o.bitrate.is_none() {
            return said(format!("{t} needs {}", styled(t, "bitrate")));
        }
    }
    if let (None, Some(k)) = (&tp, &p.plan) {
        if !matches!(p.c.two_pass, TwoPass::Pass1(_) | TwoPass::Pass2(_)) {
            return said(format!("{k} needs {}", styled(k, "two-pass")));
        }
    }
    if let (Some(b), Some(c)) = (p.typed("bitrate").filter(|_| o.bitrate.is_some()), p.typed("crf").filter(|_| o.crf.is_some())) {
        return said(format!("{b} and {c} are exclusive"));
    }
    if let Some(h) = p.typed("hrd").filter(|_| o.bitrate.is_none()) {
        return said(format!("{h} needs {}", styled(h, "bitrate")));
    }
    if let Some(m) = p.typed("min-keyint").filter(|_| o.scenecut.is_none()) {
        return said(format!("{m} needs {}", styled(m, "scenecut")));
    }
    if road == Road::Cli {
        if matches!(p.c.two_pass, TwoPass::Pass1(_) | TwoPass::Pass2(_)) {
            if p.c.h264.bitrate.is_none() {
                return said("--pass needs --bitrate".into());
            }
            if p.c.video != "h264" {
                return said("--pass needs --video h264".into());
            }
        }
    }
    if p.c.video != "h264" {
        let h264 = |w: &str| if w.starts_with("--") { "--video h264".to_string() } else { "h264".to_string() };
        if let Some(t) = &tp {
            return said(format!("{t} needs {}", h264(t)));
        }
        // A rate word the person typed (a preset's own values ride along unread, as the picture ignores them).
        for name in ["bitrate", "qp", "gop", "crf", "scenecut", "min-keyint", "aq", "hrd", "bframes"] {
            let typed = p.typed.iter().rev().find(|(n, _)| *n == name).map(|(_, w)| w.clone());
            let live = match name {
                "bitrate" | "crf" | "qp" | "scenecut" | "aq" => {
                    let s = match name {
                        "bitrate" => Slot::Bitrate,
                        "crf" => Slot::Crf,
                        "qp" => Slot::Qp,
                        "scenecut" => Slot::Scenecut,
                        _ => Slot::Aq,
                    };
                    matches!(p.by[slot_i(s)], By::Typed(_))
                }
                _ => true,
            };
            if let (Some(w), true) = (typed, live) {
                return said(format!("{w} needs {}", h264(&w)));
            }
        }
    }
    if let (Some(m), AudioOut::Aac(_)) = (p.typed("mkv"), p.c.audio) {
        return said(format!("{m} with aac sound: a Matroska file cannot hold AAC's start delay yet (owed MKV-AAC-PRIMING); export mp4, or the sound as wav")); // SR1419: refused at the parse, before any file
    }
    if let Some(cs) = p.typed("crash-safe").filter(|_| p.c.container == Container::Mkv) {
        return said(format!("{cs} needs mp4"));
    }
    Ok(())
}

/// Whether the face's picked preset is in force for `words` (`--all` taken out): no `--preset`, at most one word, and
/// that word neither a format nor a lone audio word (`export`, `export <dir>`, `export aq`). SR10234's rule, unchanged.
pub fn picked_preset_in_force(words: &[&str]) -> bool {
    let args: Vec<&&str> = words.iter().filter(|w| **w != "--all").collect();
    !args.iter().any(|w| **w == "--preset") && args.len() <= 1 && !args.first().is_some_and(|w| VIDEO_NAMES.contains(w) || audio_named(w).is_some() || w.starts_with("aac:"))
}

/// `IN..OUT` in ticks, or two `HH:MM:SS:FF` timecodes at `fps` (None: a timeline with no integer rate). The refusal
/// text is the CLI's `--range` one.
pub fn range_ticks(v: &str, fps: Option<u32>) -> Result<(i64, i64), String> {
    let Some((a, b)) = v.split_once("..") else { return Err(String::from("IN..OUT in ticks or HH:MM:SS:FF expected")) };
    let tick = |t: &str| -> Result<i64, String> {
        if !t.contains(':') {
            return t.parse::<i64>().map_err(|_| String::from("IN..OUT in ticks or HH:MM:SS:FF expected"));
        }
        let Some(fps) = fps else { return Err(String::from("a timecode needs an integer-fps timeline")) };
        match timeline_core::edl::tc_ticks(t, fps) {
            Ok(n) => Ok(n),
            Err(timeline_core::edl::EdlError::DropFrame { .. }) => Err(format!("{t}: drop-frame timecode is not supported")),
            Err(_) => Err(format!("{t}: not HH:MM:SS:FF at {fps} fps")),
        }
    };
    if a.contains(':') != b.contains(':') {
        return Err(String::from("a mixed pair: both ticks or both HH:MM:SS:FF"));
    }
    Ok((tick(a)?, tick(b)?))
}

impl Choice {
    /// The export's [`Options`] at `tb` (the encoder built and scaled; no chapters, reels (2, 2); the two-pass records
    /// are the run's: set `h264.two_pass_stats` first).
    pub fn options(&self, tb: Timebase) -> Options {
        let video = crate::scaled(crate::video_named_with(self.video, tb, self.h264.clone()).expect("a VIDEO_NAMES word"), self.scale);
        Options { container: self.container, fragmented: self.fragmented, ..Options::new(video, self.audio) }
    }

    /// The bytes the export will write, known before the run (SR1365's `estimate`): the video's kb/s when it is a
    /// bitrate-driven H.264 stream, plus the sound; None for a quality, QP or still stream (or PCM with no format).
    pub fn estimate(&self, ticks: u64, tb: Timebase, audio_fmt: Option<(u32, u16)>) -> Option<u64> {
        let kbps = (self.video == "h264").then_some(self.h264.bitrate).flatten()?;
        let ns = tb.to_ns(ticks as i64).max(0) as u128;
        let bytes = |k: u32| (k as u128 * 1000 * ns / 8 / 1_000_000_000) as u64;
        let audio = match self.audio {
            AudioOut::None => 0,
            AudioOut::Aac(k) => bytes(k),
            AudioOut::Wav | AudioOut::Mp4 => {
                let (rate, ch) = audio_fmt?;
                (rate as u128 * ch as u128 * 2 * ns / 1_000_000_000) as u64
            }
        };
        Some(bytes(kbps) + audio)
    }

    /// STRIAEXPORT-FIT (SR1459): what this choice will write: `frames` pictures at `raster` over `ticks` of `tb`, the mix
    /// `audio_fmt` ([`crate::fit::Size::of`]).
    pub fn size(&self, frames: u64, raster: (u32, u32), ticks: u64, tb: Timebase, audio_fmt: Option<(u32, u16)>) -> crate::fit::Size {
        crate::fit::Size::of(self.video, &self.h264, self.audio, self.scale, frames, raster, ticks, tb, audio_fmt)
    }

    /// The choice as the face's words (no preset: its values spelled out), which [`parse`] reads back to the same values.
    pub fn argv(&self) -> Vec<String> {
        let o = &self.h264;
        let mut v = alloc::vec![String::from("video"), self.video.to_string(), String::from("audio"), audio_word(&self.audio)];
        let mut kv = |k: &str, x: String| {
            v.push(k.to_string());
            v.push(x);
        };
        if o.qp != H264Opts::default().qp {
            kv("qp", o.qp.to_string());
        }
        for (k, x) in [("bitrate", o.bitrate), ("gop", o.gop), ("min-keyint", o.min_keyint), ("cplxblur", o.cplxblur)] {
            if let Some(x) = x {
                kv(k, x.to_string());
            }
        }
        for (k, x) in [("crf", o.crf), ("scenecut", o.scenecut), ("aq", o.aq), ("bframes", o.bframes), ("qpstep", o.qpstep)] {
            if let Some(x) = x {
                kv(k, x.to_string());
            }
        }
        if let Some((n, d)) = o.qcomp {
            kv("qcomp", format!("{}", n as f64 / d as f64));
        }
        if let Some(q) = o.qblur_q8 {
            kv("qblur", format!("{}", q as f64 / 256.0));
        }
        if self.scale != 1 {
            kv("scale", self.scale.to_string());
        }
        for (on, w) in [(o.hrd, "hrd"), (self.two_pass != TwoPass::Off, "two-pass"), (self.container == Container::Mkv, "mkv"), (self.fragmented, "crash-safe"), (self.skip_space, "skip-space-check"), (self.all, "--all")] {
            if on {
                v.push(w.to_string());
            }
        }
        if let Some(r) = &self.range {
            v.push(String::from("range"));
            v.push(r.clone());
        }
        v
    }

    /// The effective choice in words: `[preset <p>[ (it replaces <w>, written before it)][, with <w> in place of its
    /// <v>]...: ]<video> + <audio>[ knob=value]...[ mkv][ crash-safe]`.
    pub fn words(&self) -> String {
        let o = &self.h264;
        let mut s = format!("{} + {}", self.video, audio_word(&self.audio));
        if self.video == "h264" {
            let d = H264Opts::default();
            if o.qp != d.qp && o.bitrate.is_none() && o.crf.is_none() {
                s += &format!(" qp={}", o.qp);
            }
            for (k, v) in [("bitrate", o.bitrate), ("gop", o.gop), ("min-keyint", o.min_keyint)] {
                if let Some(v) = v {
                    s += &format!(" {k}={v}");
                }
            }
            for (k, v) in [("crf", o.crf), ("aq", o.aq), ("scenecut", o.scenecut), ("bframes", o.bframes)] {
                if let Some(v) = v {
                    s += &format!(" {k}={v}");
                }
            }
            if o.hrd {
                s += " hrd";
            }
            s += match self.two_pass {
                TwoPass::Off => "",
                TwoPass::InProcess => " two-pass",
                TwoPass::Pass1(_) => " pass 1",
                TwoPass::Pass2(_) => " pass 2",
            };
        }
        if self.scale > 1 {
            s += &format!(" scale=1/{}", self.scale);
        }
        if self.container == Container::Mkv {
            s += " mkv";
        }
        if self.fragmented {
            s += " crash-safe";
        }
        if self.skip_space {
            s += " skip-space-check";
        }
        match self.preset {
            None => s,
            Some(p) => {
                let mut head = format!("preset {p}");
                if !self.replaced.is_empty() {
                    head += &format!(" (it replaces {}, written before it)", self.replaced.join(", "));
                }
                for o in &self.overrides {
                    head += &format!(", {o}");
                }
                format!("{head}: {s}")
            }
        }
    }
}

/// The face's `export` usage, from the table: `export [--all] [<dir>] [<video>] [<audio>] [--preset NAME] [<word>]...`.
pub fn usage(presets: &[ExportPreset]) -> String {
    let audio: Vec<&str> = AUDIO_NAMES.iter().map(|w| if *w == "aac" { "aac[:KBPS]" } else { *w }).collect();
    let mut s = format!("export [--all] [<dir>] [{}] [{}] [--preset {}]", VIDEO_NAMES.join("|"), audio.join("|"), preset_words_in(presets));
    for r in WORDS.iter().filter(|r| r.roads.0 && !matches!(r.name, "video" | "audio" | "preset" | "all")) {
        s += &if r.value.is_empty() { format!(" [{}]", r.spell[0]) } else if r.value.starts_with('[') { format!(" [{} {}]", r.spell[0], r.value) } else { format!(" [{} {}]", r.spell[0], r.value) };
    }
    s
}

/// One help line per row on `road`: `<spellings> <value>: <help>`.
pub fn help_lines(road: Road) -> Vec<String> {
    WORDS
        .iter()
        .filter(|r| if road == Road::Face { r.roads.0 } else { r.roads.1 })
        .map(|r| {
            let sp: Vec<&str> = r.spell.iter().copied().filter(|w| if road == Road::Cli { w.starts_with("--") } else { !w.starts_with("--") || r.spell.iter().all(|x| x.starts_with("--")) }).collect();
            let v = if r.value.is_empty() { String::new() } else { format!(" {}", r.value) };
            format!("{}{v}: {}", sp.join(" / "), r.help)
        })
        .collect()
}

/// The CLI's flags the table holds (`--` spellings), in table order.
pub fn cli_flags() -> Vec<&'static str> {
    WORDS.iter().filter(|r| r.roads.1).flat_map(|r| r.spell.iter().copied().filter(|w| w.starts_with("--"))).collect()
}

/// The words the face's entry line completes for `export`: the formats, the audio words, then every face word of the
/// table (`--all` first, as the face listed it).
pub fn completions() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = VIDEO_NAMES.iter().chain(AUDIO_NAMES.iter()).copied().collect();
    v.push("--all");
    v
}
