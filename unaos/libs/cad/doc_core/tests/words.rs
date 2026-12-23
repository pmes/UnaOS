// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DEBUG-NAMES (LEDGER SR1758): every refusal a document can meet is a sentence. Each variant is said once here; the list below is held to the enum
//! by a match with no `_` arm, so a new one is added here or this file does not compile.

use doc_core::{Refusal, Target, What, read};

fn s(x: &str) -> String {
    x.into()
}

/// What no sentence may hold: the variant's own name, a brace, a path, an id or a name_with_underscores. (`u{..}` is what a person types.)
fn plain(name: &str, said: &str) {
    let t = said.replace("u{..}", "");
    assert!(!t.contains(name) && !["{", "}", "::", "Id("].iter().any(|x| t.contains(x)), "{name}: {said}");
    assert!(!t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|w| w.len() > 1 && w.contains('_') && !w.starts_with('_') && !w.ends_with('_')), "{name}, snake case: {said}");
    assert!(!t.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && w.chars().skip(1).any(|c| c.is_ascii_uppercase()) && w.chars().any(|c| c.is_ascii_lowercase())), "{name}, a program's name: {said}");
    assert!(!said.ends_with('.') && said.len() > 12, "{name}: {said}");
}

fn name(d: &str) -> String {
    d.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap().into()
}

fn every_what() -> Vec<What> {
    let at = Box::new(Refusal { line: 3, col: 7, what: What::UnknownKey(s("dq")) });
    let all = vec![
        What::NoHeader, What::Version(2), What::BadVerb, What::UnknownVerb(s("frob")), What::BadId, What::DuplicateId(s("a")), What::UnknownRef(s("p0")),
        What::CrossSketch(s("p1")), What::WrongTarget(Target { id: s("s1"), is: "a sketch", want: "a body" }), What::Unterminated, What::BadEscape, What::BadNumber,
        What::NonFinite, What::BadValue { key: s("at") }, What::BadValue { key: s("zeta") }, What::UnknownKey(s("zz")), What::DuplicateKey(s("x")), What::MissingKey("y"),
        What::SecondMachine, What::SecondStock, What::Orphan, What::Trailing, What::UnknownLib(s("shop")), What::BadLib { name: s("shop"), at }, What::NotLibrary,
        What::SecondPhoto, What::IntoOnNew, What::SameBody(s("plate")), What::Consumed { body: s("pin"), by: s("b1") }, What::DivisionByZero, What::Domain("sqrt"),
        What::Domain("asin"), What::Domain("acos"), What::BadExpr, What::UnknownFunction(s("foo")), What::ArgCount { func: "min", want: 2, got: 1 },
        What::NotPatternable(s("f0")), What::NotAnInteger { key: s("count"), value: 5.5 }, What::TooManyInstances { count: 6000, max: 100 },
        What::SecondMaterial { body: s("plate"), first: s("m1") }, What::NoMaterial { study: s("t1"), body: s("plate"), near: vec![] },
        What::NoMaterial { study: s("t1"), body: s("u"), near: vec![(s("plate"), s("steel"))] }, What::LoadKind { load: s("l"), found: vec![s("force"), s("pressure")] },
        What::Modes { study: s("t1"), asked: 40 }, What::UnknownStd(s("M7")), What::HoleKeys("a hole takes a counterbore or a countersink, not both"),
        What::ThreadKeys("no such size in the table"), What::ModesOnStatic { study: s("t1") }, What::KindOfSeveral { study: s("t1"), kind: s("modal") },
        What::ContactBodies { contact: s("c1"), found: 3 }, What::ContactFit { contact: s("c1") },
    ];
    // One of each: a variant that is not in the list above does not get past this match, or past the count.
    let kinds = |w: &What| match w {
        What::NoHeader => 0, What::Version(_) => 1, What::BadVerb => 2, What::UnknownVerb(_) => 3, What::BadId => 4, What::DuplicateId(_) => 5, What::UnknownRef(_) => 6,
        What::CrossSketch(_) => 7, What::WrongTarget(_) => 8, What::Unterminated => 9, What::BadEscape => 10, What::BadNumber => 11, What::NonFinite => 12,
        What::BadValue { .. } => 13, What::UnknownKey(_) => 14, What::DuplicateKey(_) => 15, What::MissingKey(_) => 16, What::SecondMachine => 17, What::SecondStock => 18,
        What::Orphan => 19, What::Trailing => 20, What::UnknownLib(_) => 21, What::BadLib { .. } => 22, What::NotLibrary => 23, What::SecondPhoto => 24, What::IntoOnNew => 25,
        What::SameBody(_) => 26, What::Consumed { .. } => 27, What::DivisionByZero => 28, What::Domain(_) => 29, What::BadExpr => 30, What::UnknownFunction(_) => 31,
        What::ArgCount { .. } => 32, What::NotPatternable(_) => 33, What::NotAnInteger { .. } => 34, What::TooManyInstances { .. } => 35, What::SecondMaterial { .. } => 36,
        What::NoMaterial { .. } => 37, What::LoadKind { .. } => 38, What::Modes { .. } => 39, What::UnknownStd(_) => 40, What::HoleKeys(_) => 41, What::ThreadKeys(_) => 42,
        What::ModesOnStatic { .. } => 43, What::KindOfSeveral { .. } => 44, What::ContactBodies { .. } => 45, What::ContactFit { .. } => 46,
    };
    let mut got: Vec<i32> = all.iter().map(kinds).collect();
    got.sort();
    got.dedup();
    assert_eq!(got, (0..=46).collect::<Vec<_>>(), "one of each is said");
    all
}

#[test]
fn every_line_that_does_not_read_says_what_to_change() {
    for w in every_what() {
        println!("{w:?}\n    -> {}", w.words());
        plain(&name(&format!("{w:?}")), &w.words());
    }
}

/// Typed as a person would get them wrong: the whole line as shown, its place with it.
#[test]
fn a_line_as_typed_and_what_is_said() {
    let h = "vug-doc version=1 lin=1e-6 ang=1e-9\nsketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint p1 sketch=s1 x=0 y=0\ncircle c1 sketch=s1 centre=p1 r=20\n";
    let body = format!("{h}extrude pl sketch=s1 outer=c1 dir=[0 0 1] length=8\n");
    let said = |t: &str| read(t).unwrap_err().to_string();
    for (line, want) in [
        ("extrude e sketch=pl outer=c1 dir=[0 0 1] length=8", "line 6, column 18: pl is a body, and a sketch goes here; name one"),
        ("hole h1 on=s1 face=[extrude cap_end 0 0] at=[1 1] d=6 depth=thru", "line 6, column 12: s1 is a sketch, and a body goes here; name one"),
        ("hole h1 on=pl face=[extrude cap_end 0 0] at=[1] d=6 depth=thru", "line 6, column 45: at= takes two numbers in brackets, as [40 25]; a thread's and a point support's takes three"),
        ("param w value=(sqrt(-1))", "line 6, column 16: sqrt takes 0 or more; change the figure inside it"),
        ("param w value=(4/0)", "line 6, column 17: this divides by zero; change what stands after the /"),
        ("line l1 sketch=s1 a=p1 b=pl", "line 6, column 26: pl is a body, and a point, a line, a circle or an arc goes here; name one"),
        ("extrude e sketch=s1 outer=c1 dir=[0 0 1] length=8 as=glue into=pl", "line 6, column 54: as= takes one of new, join, cut and common; a mirror takes new or join"),
    ] {
        assert_eq!(said(&format!("{body}{line}\n")), want);
    }
    // The column is the editor's: a letter of two bytes is one place.
    assert_eq!(said(&format!("{h}photo path=\"Lüftergehäuse.jpg\" pitch=no\n")), "line 5, column 38: this is not a number that goes here; write one like 12.5, and a count as a whole number from 0 up");
    // A name's kinds are for the sentence alone.
    assert_eq!(What::WrongTarget("s1".into()), What::WrongTarget(Target { id: s("s1"), is: "a sketch", want: "a body" }));
}
