//! Every property `ucd` answers, for every code point from U+0000 to U+10FFFF (surrogates are no `char`), as one digest each.
//! The digests were taken with the tables of d1cd395c1 (Unicode 18, three words for a row), before they were packed (LEDGER SR10836).
//! A new Unicode version changes them: read each change against the new files, then write the digest this test prints.
use font_core::{bidi, grapheme, linebreak, normalize, script, ucd};
use std::fmt::Write;
#[test]
fn every_code_point_has_its_pinned_properties() {
    let want = [
        ("General_Category", 0x789eb5a5b93d9de4u64),
        ("Default_Ignorable", 0x2c33f146c5ea41cfu64),
        ("Joining_Type", 0xbeb98deac46b28f9u64),
        ("Indic_Syllabic", 0x981561512e85d950u64),
        ("Indic_Positional", 0x2f2103a949634807u64),
        ("Bidi_Class", 0xd8069929a0a7718eu64),
        ("Bidi_Mirroring", 0x59b9602d2a71485du64),
        ("Bidi_Paired_Bracket", 0x8589e0a8100f3156u64),
        ("Grapheme_Cluster_Break", 0x0ba80a4838205f78u64),
        ("Indic_Conjunct_Break", 0xd4e0427df284dec1u64),
        ("Extended_Pictographic", 0x689217991e689d6bu64),
        ("Line_Break", 0x959f5e70aa88c219u64),
        ("East_Asian_Width F W H", 0x43fd8a7900eed15eu64),
        ("Script", 0x3e95510d81814f0eu64),
        ("Script_Extensions", 0xbd8eb086727e5a05u64),
        ("Canonical_Combining_Class", 0x307c1551c0272c6au64),
        ("decomposition", 0x827d3b73751ab9ebu64),
        ("composition", 0x70d36207b7cf3b6bu64),
    ];
    let mut names = want.map(|(n, _)| (n, 0xcbf29ce484222325u64));
    let mut s = String::new();
    for c in '\0'..=char::MAX {
        for (i, (_, h)) in names.iter_mut().enumerate() {
            s.clear();
            match i {
                0 => write!(s, "{:?}", ucd::general_category(c)), 1 => write!(s, "{:?}", ucd::is_default_ignorable(c)), 2 => write!(s, "{:?}", ucd::joining_type(c)),
                3 => write!(s, "{:?}", ucd::indic_syllabic_category(c)), 4 => write!(s, "{:?}", ucd::indic_positional_category(c)), 5 => write!(s, "{:?}", bidi::bidi_class(c)),
                6 => write!(s, "{:?}", bidi::mirrored(c)), 7 => write!(s, "{:?}{:?}", bidi::paired_bracket(c), bidi::bracket_of(c)), 8 => write!(s, "{:?}", grapheme::grapheme_break_property(c)),
                9 => write!(s, "{:?}", grapheme::indic_conjunct_break(c)), 10 => write!(s, "{:?}", grapheme::is_extended_pictographic(c)), 11 => write!(s, "{:?}", linebreak::class(c)),
                12 => write!(s, "{:?}", linebreak::east_asian(c)), 13 => write!(s, "{:?}", script::script(c)), 14 => write!(s, "{:?}", script::script_extensions(c)),
                15 => write!(s, "{:?}", normalize::ccc(c)), 16 => write!(s, "{:?}", normalize::decomposition(c)),
                _ => match normalize::decomposition(c) { Some(&[a, b]) => write!(s, "{:?}", normalize::compose_pair(char::from_u32(a).unwrap(), char::from_u32(b).unwrap())), _ => write!(s, "{:?}", normalize::compose_pair(c, '\u{301}')) },
            }.unwrap();
            for b in s.bytes() { *h = (*h ^ b as u64).wrapping_mul(0x100000001b3); }
        }
    }
    let wrong: Vec<_> = names.iter().zip(want).filter(|(got, want)| **got != *want).map(|(got, _)| format!("{}: 0x{:016x}", got.0, got.1)).collect();
    assert!(wrong.is_empty(), "not the pinned answers: {wrong:#?}");
}
