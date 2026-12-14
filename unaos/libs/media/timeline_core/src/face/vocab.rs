// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The entry line's ARGUMENT VOCABULARY (STRIAWORDROAD B, LEDGER SR1346): which word takes what, the values each argument
//! completes to, and the usage lines; moved whole from stria nle_face.rs (STRIAENTRYARGS SR9141, STRIAENTRYWORDS SR9169,
//! STRIAENTRYHINT SR9193, STRIAENTRYUSAGE SR9210, STRIAENTRYARGTRACK SR9906, STRIAENTRYARGAACRATE SR9907) at 6c5b1b124.
//!
//! CHARTER: Stria — shared-core. The entry line's argument vocabulary and usage text; the face's platform lists enter
//! through [`EntryFacts`]. A child of [`super`] (the face core both Stria faces run). Every list but one reads the model:
//! the timeline's reels and tracks, `SizePolicy::ALL`, `Ease::ALL`, `TcUnit::ALL` and [`TC_OFF`], the EDL's transition codes,
//! the editor's mark and edge words. The one platform list is the exporter's ([`EntryFacts::export_words`]: its video
//! formats, audio words and `--all`; [`EntryFacts::aac_rates`]; [`EntryFacts::export_usage`]): a face with no exporter
//! (the kernel Player's band today, [`super::NoVocab`]) offers none and says no export usage.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::EntryFacts;
use crate::view::TcUnit;
use crate::Timeline;

/// STRIAENTRYARGS (SR9141): what an argument of a face word names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgKind {
    /// A source's reel name (`Timeline.sources`, in order).
    Reel,
    /// A size policy word (`SizePolicy::ALL`).
    Policy,
    /// An ease word (`Ease::ALL`).
    Ease,
    /// STRIAENTRYWORDS (SR9169): one of a fixed argument word list.
    Word(WordList),
    /// STRIAENTRYARGTRACK (SR9906): a track label, `Timeline::track_label` in track order.
    Track,
}

/// STRIAENTRYWORDS (SR9169): which fixed word list an argument takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordList {
    /// `tc`'s units and `off`.
    Tc,
    /// `export`'s formats, audio words and `--all`: the face's exporter's ([`EntryFacts::export_words`]).
    Export,
    /// `kind`'s transition codes.
    Kind,
    /// `mark`'s words.
    Mark,
    /// `rtrim`'s edges.
    Edge,
}

/// STRIAENTRYWORDS (SR9169): `tc off`'s word (the host's `tc_unit_of` reads it).
pub const TC_OFF: &str = "off";

/// STRIAENTRYARGS (SR9141): THE table of which verb takes what, one kind per argument position.
pub const ENTRY_ARGS: [(&str, &[ArgKind]); 15] = [("size", &[ArgKind::Reel, ArgKind::Policy]), ("ease", &[ArgKind::Ease]), ("kind", &[ArgKind::Word(WordList::Kind)]), ("tc", &[ArgKind::Word(WordList::Tc)]), ("export", &[ArgKind::Word(WordList::Export); 4]), ("mark", &[ArgKind::Word(WordList::Mark)]), ("rtrim", &[ArgKind::Word(WordList::Edge)]), ("mute", &[ArgKind::Track]), ("solo", &[ArgKind::Track]), ("track-", &[ArgKind::Track]), ("track-gain", &[ArgKind::Track]), ("track-gain-", &[ArgKind::Track]), ("track-gain+", &[ArgKind::Track]), ("track-lock", &[ArgKind::Track]), ("clips-to", &[ArgKind::Track])];

/// STRIAENTRYARGAACRATE (SR9907): what argument `k` (0: the first after the verb) of `verb` names in [`ENTRY_ARGS`].
pub fn arg_kind(verb: &str, k: usize) -> Option<ArgKind> {
    ENTRY_ARGS.iter().find(|(v, _)| *v == verb).and_then(|(_, a)| a.get(k).copied())
}

impl WordList {
    /// The list's words, in its parser's order (the exporter's from `facts`).
    pub fn words(self, tl: &Timeline, facts: &dyn EntryFacts) -> Vec<String> {
        match self {
            WordList::Tc => TcUnit::ALL.iter().map(|u| u.word()).chain([TC_OFF]).map(String::from).collect(),
            WordList::Export => facts.export_words(tl),
            WordList::Kind => crate::edl::kind_codes(),
            WordList::Mark => crate::editor::MARK_WORDS.iter().map(|w| w.to_string()).collect(),
            WordList::Edge => crate::editor::EDGE_WORDS.iter().map(|w| w.to_string()).collect(),
        }
    }
}

/// The values argument `k` (0: the first after the verb) of `verb` takes, in the model's order; empty when the table names none.
pub fn arg_values(tl: &Timeline, facts: &dyn EntryFacts, verb: &str, k: usize) -> Vec<String> {
    let Some(kind) = arg_kind(verb, k) else { return Vec::new() };
    match kind {
        ArgKind::Reel => tl.sources.iter().map(|s| s.reel.clone()).collect(),
        ArgKind::Policy => crate::SizePolicy::ALL.iter().map(|p| p.name().to_string()).collect(),
        ArgKind::Ease => crate::Ease::ALL.iter().map(|e| e.name().to_string()).collect(),
        ArgKind::Word(w) => w.words(tl, facts),
        ArgKind::Track => super::notes::track_labels(tl),
    }
}

/// STRIAENTRYARGAACRATE (SR9907): the values argument `k` of `verb` takes that start with `prefix` ([`arg_values`]), then at
/// an Export position with a prefix starting `aac` the face's matching AAC rates ([`EntryFacts::aac_rates`]).
pub fn arg_matches(tl: &Timeline, facts: &dyn EntryFacts, verb: &str, k: usize, prefix: &str) -> Vec<String> {
    let mut m: Vec<String> = arg_values(tl, facts, verb, k).into_iter().filter(|v| v.starts_with(prefix)).collect();
    if arg_kind(verb, k) == Some(ArgKind::Word(WordList::Export)) && prefix.starts_with("aac") {
        m.extend(facts.aac_rates(tl).into_iter().filter(|v| v.starts_with(prefix)));
    }
    m
}

/// STRIAENTRYARGAACRATE (SR9907): THE rule of an `aac:<k>` rate as the refusal and the entry hint spell it.
pub const AAC_RATE_RULE: &str = "aac:KBPS takes a whole number of kb/s above 0";

/// STRIAENTRYARGAACRATE (SR9907): at an Export position with a prefix starting `aac:` (reached only when no candidate
/// matched), the rate rule and the bare word's rate (the face's exporter default): `<rule> (aac alone: 128)`. `None`
/// elsewhere, and on a face with no exporter.
pub fn aac_rate_hint(facts: &dyn EntryFacts, verb: &str, k: usize, prefix: &str) -> Option<String> {
    let kbps = facts.default_aac_kbps()?;
    (arg_kind(verb, k) == Some(ArgKind::Word(WordList::Export)) && prefix.starts_with("aac:")).then(|| format!("{AAC_RATE_RULE} (aac alone: {kbps})"))
}

/// STRIAENTRYUSAGE (SR9210): `in`'s usage (bare `in` marks at the playhead, again clears).
pub const IN_USAGE: &str = "in [<timecode|frames>]";
/// STRIAENTRYUSAGE (SR9210): `out`'s usage (bare `out` marks at the playhead, again clears).
pub const OUT_USAGE: &str = "out [<timecode|frames>]";

/// STRIAENTRYHINT (SR9193): the tc unit words as the usage and the refusal spell them (`timecode / frames / seconds / off`).
pub fn tc_units() -> String {
    TcUnit::ALL.iter().map(|u| u.word()).chain([TC_OFF]).collect::<Vec<&str>>().join(" / ")
}

/// STRIAENTRYHINT (SR9193): THE table of the face words' usage lines, one row per face word that prints one (the editor's
/// words answer through `editor::usage_of`; no word has a row in both); `export` is the face's exporter's.
pub const ENTRY_USAGE: [(&str, fn(&dyn EntryFacts) -> Option<String>); 5] = [
    ("goto", |_| Some(super::notes::goto_usage())),
    ("export", |f| f.export_usage()),
    ("tc", |_| Some(super::notes::tc_usage(&tc_units()))),
    ("in", |_| Some(String::from(IN_USAGE))),
    ("out", |_| Some(String::from(OUT_USAGE))),
];

/// The usage line of `verb`: its [`ENTRY_USAGE`] row, else the editor's (`editor::usage_of`); `None` for a verb with neither.
pub fn entry_usage(facts: &dyn EntryFacts, verb: &str) -> Option<String> {
    match ENTRY_USAGE.iter().find(|(v, _)| *v == verb) {
        Some((_, f)) => f(facts),
        None => crate::editor::usage_of(verb).map(String::from),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::face::NoVocab;
    use crate::{Clip, Kind};

    /// stria nle_face.rs `synth_fixture`'s reels and tracks (A, B; V1, A1).
    fn synth() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10)];
        tl
    }

    /// A face with an exporter: a fixed list in the host's shape (formats, audio words, `--all`), rates and a default.
    struct Exporter;
    impl EntryFacts for Exporter {
        fn export_words(&self, _tl: &Timeline) -> Vec<String> {
            ["h264", "png", "wav", "aac", "none", "--all"].iter().map(|w| w.to_string()).collect()
        }
        fn aac_rates(&self, _tl: &Timeline) -> Vec<String> {
            ["aac:64", "aac:128"].iter().map(|w| w.to_string()).collect()
        }
        fn default_aac_kbps(&self) -> Option<u32> {
            Some(128)
        }
        fn export_usage(&self) -> Option<String> {
            Some("export [<dir>] [h264|png] [wav|aac[:KBPS]|none]".into())
        }
    }

    /// Transcribed from stria nle_face.rs `striaentryargs_table_and_word` (its `arg_values` lines).
    #[test]
    fn striaentryargs_table_and_word() {
        let tl = synth();
        assert_eq!(arg_values(&tl, &NoVocab, "size", 0), ["A", "B"]);
        let pol: Vec<String> = crate::SizePolicy::ALL.iter().map(|p| p.name().to_string()).collect();
        assert_eq!(arg_values(&tl, &NoVocab, "size", 1), pol);
        let ease: Vec<String> = crate::Ease::ALL.iter().map(|e| e.name().to_string()).collect();
        assert_eq!(arg_values(&tl, &NoVocab, "ease", 0), ease);
        assert!(arg_values(&tl, &NoVocab, "size", 2).is_empty());
        assert!(arg_values(&tl, &NoVocab, "goto", 0).is_empty());
    }

    /// Transcribed from `striaentrywords_rows_read_the_parsers_lists` (the core lists; the export list is the face's).
    #[test]
    fn striaentrywords_rows_read_the_parsers_lists() {
        let tl = synth();
        assert_eq!(arg_values(&tl, &NoVocab, "tc", 0), ["timecode", "frames", "seconds", "off"]);
        assert_eq!(arg_values(&tl, &NoVocab, "kind", 0), crate::edl::kind_codes());
        assert_eq!(arg_values(&tl, &NoVocab, "kind", 0).first().map(String::as_str), Some("D"));
        assert_eq!(arg_values(&tl, &NoVocab, "mark", 0), ["in", "out", "clear"]);
        assert_eq!(arg_values(&tl, &NoVocab, "rtrim", 0), ["in", "out"]);
        assert!(arg_values(&tl, &NoVocab, "rtrim", 1).is_empty());
        assert!(arg_values(&tl, &NoVocab, "export", 0).is_empty(), "no exporter: no export words");
        let ex = arg_values(&tl, &Exporter, "export", 0);
        assert_eq!(ex, Exporter.export_words(&tl));
        assert_eq!(arg_values(&tl, &Exporter, "export", 3), ex);
        assert!(arg_values(&tl, &Exporter, "export", 4).is_empty());
    }

    /// Transcribed from `striaentryargtrack_rows_read_track_label`.
    #[test]
    fn striaentryargtrack_rows_read_track_label() {
        let tl = synth();
        for w in ["mute", "solo", "track-", "track-gain", "track-gain-", "track-gain+", "track-lock", "clips-to"] {
            assert_eq!(arg_values(&tl, &NoVocab, w, 0), ["V1", "A1"], "{w}");
            assert!(arg_values(&tl, &NoVocab, w, 1).is_empty(), "{w}");
        }
        assert!(arg_values(&tl, &NoVocab, "copy-here", 0).is_empty());
    }

    /// Transcribed from `striaentryargaacrate_rates_and_rule` over a face with an exporter.
    #[test]
    fn striaentryargaacrate_rates_and_rule() {
        let tl = synth();
        assert_eq!(arg_matches(&tl, &Exporter, "export", 0, "aac"), ["aac", "aac:64", "aac:128"]);
        assert_eq!(arg_matches(&tl, &Exporter, "export", 0, "aac:"), ["aac:64", "aac:128"]);
        assert_eq!(arg_matches(&tl, &Exporter, "export", 2, "aac:1"), ["aac:128"]);
        assert!(arg_matches(&tl, &Exporter, "export", 0, "aac:9").is_empty());
        assert_eq!(arg_matches(&tl, &Exporter, "export", 0, "w"), ["wav"]);
        assert_eq!(arg_matches(&tl, &Exporter, "export", 0, ""), arg_values(&tl, &Exporter, "export", 0));
        assert!(arg_matches(&tl, &Exporter, "tc", 0, "aac").is_empty());
        assert_eq!(aac_rate_hint(&Exporter, "export", 0, "aac:9").as_deref(), Some("aac:KBPS takes a whole number of kb/s above 0 (aac alone: 128)"));
        assert_eq!(aac_rate_hint(&Exporter, "export", 0, "aac"), None);
        assert_eq!(aac_rate_hint(&Exporter, "tc", 0, "aac:9"), None);
        assert_eq!(aac_rate_hint(&NoVocab, "export", 0, "aac:9"), None, "no exporter: no rate hint");
    }

    /// Transcribed from `striaentryusagekernel_one_table`'s table lines: no word in both tables; the editor's words through
    /// `usage_of`, the face's through ENTRY_USAGE; `export` is the exporter's.
    #[test]
    fn striaentryusagekernel_one_table() {
        use crate::editor::usage_of;
        assert!(ENTRY_USAGE.iter().all(|(v, _)| usage_of(v).is_none()));
        for w in ["size", "kind", "ease", "mark", "rtrim", "slip", "slide"] {
            assert!(usage_of(w).is_some(), "{w}");
            assert_eq!(entry_usage(&NoVocab, w).as_deref(), usage_of(w), "{w}");
        }
        for w in ["goto", "tc", "in", "out"] {
            assert!(entry_usage(&NoVocab, w).is_some_and(|u| u.starts_with(w)), "{w}");
        }
        assert_eq!(entry_usage(&NoVocab, "export"), None, "no exporter: no export usage");
        assert!(entry_usage(&Exporter, "export").is_some_and(|u| u.starts_with("export")));
        assert_eq!(entry_usage(&NoVocab, "tc").as_deref(), Some("tc [timecode / frames / seconds / off]"));
        assert_eq!(entry_usage(&NoVocab, "goto").as_deref(), Some("goto <timecode|frames>"));
        assert_eq!(entry_usage(&NoVocab, "in").as_deref(), Some(IN_USAGE));
    }

    /// The kernel's face (NoVocab) now completes and hints every core argument through the entry line.
    #[test]
    fn vocab_novocab_core_vocabulary() {
        use crate::face::{entry_hint, EntryState};
        let tl = synth();
        let mut es = EntryState::default();
        for (line, hint) in [("size ", "2: A B"), ("tc f", "1: frames"), ("mute ", "2: V1 A1"), ("goto 12", "goto <timecode|frames>"), ("mark ", "3: in out clear")] {
            es.text = Some(line.into());
            assert_eq!(entry_hint(&es, &NoVocab, &tl).as_deref(), Some(hint), "{line}");
        }
    }
}
