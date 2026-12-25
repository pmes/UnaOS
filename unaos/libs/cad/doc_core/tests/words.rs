// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DEBUG-NAMES (LEDGER SR1758): every refusal a document can meet is a sentence. Each variant is said once here; the list below is held to the enum
//! by a match with no `_` arm, so a new one is added here or this file does not compile.

use doc_core::{Failure, Fault, Reason, Refusal, Target, Term, What, read};

fn s(x: &str) -> String {
    x.into()
}

/// What no sentence may hold: the variant's own name, a brace, a path, an id or a name_with_underscores. (`u{..}` is what a person types, MPa a unit.)
fn plain(name: &str, said: &str) {
    let t = said.replace("u{..}", "").replace("MPa", "");
    // The words a person knows may stand before a sentence: "Hole: ...".
    let known = ["Pattern", "Hole", "Thread", "Material"].contains(&name);
    assert!((known || !t.contains(name)) && !["{", "}", "::", "Id("].iter().any(|x| t.contains(x)), "{name}: {said}");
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
        What::ThreadKeys("no such size in the table"), What::ModesOnStatic { study: s("t1") }, What::KindOfSeveral { study: s("t1"), kind: s("modal"), contact: s("c1") },
        What::ContactBodies { contact: s("c1"), found: 3 }, What::ContactFit { contact: s("c1") },
        What::CycleOnKind { study: s("t1"), kind: s("modal") }, What::ContactOnCycle { study: s("t1"), contact: s("c1") }, What::SwingOnStill { study: s("t1"), load: s("l") },
        What::HeatKeys { heat: s("w"), found: vec![s("held"), s("power")] }, What::HeatOnKind { study: s("t1"), kind: s("modal") },
        What::HeatAndTemperature { study: s("t1"), load: s("l") }, What::TimeAndReach { study: s("t1") }, What::TimeOnOther { study: s("t1"), with: s("cycle=") },
        What::HeatRest { heat: s("w") }, What::SwingOnFixed { support: s("f") }, What::SwingOnStillSupport { study: s("t1"), support: s("f") },
        What::SlidesWithFriction { contact: s("c1") }, What::StepOnFixed { support: s("f") }, What::SwingInSteps { study: s("t1"), item: s("load l") },
        What::StepOnKind { study: s("t1"), kind: s("modal"), item: s("load l") }, What::HeatSteps { heat: s("w"), step: 1, other: 2 },
        What::AtWithoutConductance { contact: s("c1") }, What::SecondSetup, What::SideKeys("put the setup line before the first side"),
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
        What::CycleOnKind { .. } => 47, What::ContactOnCycle { .. } => 48, What::SwingOnStill { .. } => 49, What::HeatKeys { .. } => 50, What::HeatOnKind { .. } => 51,
        What::HeatAndTemperature { .. } => 52, What::TimeAndReach { .. } => 53, What::TimeOnOther { .. } => 54, What::HeatRest { .. } => 55, What::SwingOnFixed { .. } => 56,
        What::SwingOnStillSupport { .. } => 57, What::SlidesWithFriction { .. } => 58, What::StepOnFixed { .. } => 59, What::SwingInSteps { .. } => 60, What::StepOnKind { .. } => 61, What::HeatSteps { .. } => 62, What::AtWithoutConductance { .. } => 63,
        What::SecondSetup => 64, What::SideKeys(_) => 65,
    };
    let mut got: Vec<i32> = all.iter().map(kinds).collect();
    got.sort();
    got.dedup();
    assert_eq!(got, (0..=65).collect::<Vec<_>>(), "one of each is said");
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

// ---- B: a line that reads and cannot be made ----

/// One of each `Fault`, held to the enum by a match with no `_` arm.
fn every_fault() -> Vec<Fault> {
    use brep_core::Refusal as B;
    let face = |w: Option<&str>| doc_core::FaceChoice { word: w.map(s), area: 12.0, touches: vec![s("swept extrude l1")] };
    let all = vec![
        Fault::BadRef { id: s("p1"), kind: doc_core::RefKind::Line }, Fault::Conflicting, Fault::Diverged, Fault::NoProfile { loops: vec![] },
        Fault::NoProfile { loops: vec![s("l1"), s("c2")] }, Fault::Upstream(s("f1")), Fault::Brep(B::RadiusTooLarge { edge: brep_core::Id(3), max: 9.9995 }),
        Fault::Brep(B::Unsupported("trimmed curved face")), Fault::InTheWay { by: Some(s("extrude cap_end 0 0")) }, Fault::Make(make_core::Refusal::DepthAboveTop),
        Fault::NoMachine, Fault::NoSuchEdge { name: s("extrude side 0 9"), edges: vec![] }, Fault::AmbiguousEdge { name: s("extrude side 0 1"), edges: vec![], count: 2, fits: vec![] },
        Fault::AmbiguousEdge { name: s("extrude side 0 1"), edges: vec![], count: 2, fits: vec![Some(s("edge [..]")), None] },
        Fault::EmptyBody, Fault::MultipleSolids { solids: 2 }, Fault::EditPast { on: s("plate"), now: s("hole") },
        Fault::NoEffect(doc_core::NoEffect { op: brep_core::Op::Difference, body: s("plate") }), Fault::NotSweep,
        Fault::SourceGone { name: s("swept extrude l2"), source: s("swept extrude l2"), entity: Some(s("l2")) },
        Fault::WrongKind { name: s("vertex [..]"), want: brep_core::RefKind::Edge, got: brep_core::RefKind::Vertex }, Fault::NotManifold { name: s("edge [..]"), vertex: brep_core::Id(1) },
        Fault::BadEdgeWord { name: s("rim 0"), what: "arity" }, Fault::Instance { k: 1, fault: Box::new(Fault::Missed) }, Fault::Instance { k: 2, fault: Box::new(Fault::NoMachine) },
        Fault::Missed, Fault::FullTurn { max: 7 }, Fault::Material(material_core::MaterialError::UnknownMaterial { id: s("steel-x") }),
        Fault::NoSuchFace { name: s("extrude cap_end 0 0"), faces: vec![s("extrude cap_start 0 0")], unsplit: None },
        Fault::NoSuchFace { name: s("piece [..]"), faces: vec![], unsplit: Some(s("extrude cap_start 0 0")) },
        Fault::AmbiguousFace { name: s("extrude cap_end 0 0"), faces: vec![], count: 2, choices: vec![] },
        Fault::AmbiguousFace { name: s("extrude cap_end 0 0"), faces: vec![], count: 2, choices: vec![face(Some("piece [..]")), face(None)] },
        Fault::BadFaceWord { name: s("cap"), what: "arity" }, Fault::Hole(doc_core::hole::HoleFault::OffFace { face: s("extrude cap_end 0 0") }),
        Fault::FaceOnSeveral { name: s("extrude cap_end 0 0"), bodies: vec![s("a"), s("b")] }, Fault::FaceOnNone { name: s("extrude cap_end 0 0"), bodies: vec![s("a")] },
        Fault::NotInStudy { body: s("pin"), study: s("t1") }, Fault::Thread(s("M10 has no pitch of 1.1 mm; it has 1.5, 1.25, 1 and 0.75")),
        Fault::Follow(s("h is not a hole; drill a hole or a pattern of one")),
    ];
    let kinds = |f: &Fault| match f {
        Fault::BadRef { .. } => 0, Fault::Conflicting => 1, Fault::Diverged => 2, Fault::NoProfile { .. } => 3, Fault::Upstream(_) => 4, Fault::Brep(_) => 5, Fault::InTheWay { .. } => 6,
        Fault::Make(_) => 7, Fault::NoMachine => 8, Fault::NoSuchEdge { .. } => 9, Fault::AmbiguousEdge { .. } => 10, Fault::EmptyBody => 11, Fault::MultipleSolids { .. } => 12,
        Fault::EditPast { .. } => 13, Fault::NoEffect(_) => 14, Fault::NotSweep => 15, Fault::SourceGone { .. } => 16, Fault::WrongKind { .. } => 17, Fault::NotManifold { .. } => 18,
        Fault::BadEdgeWord { .. } => 19, Fault::Instance { .. } => 20, Fault::Missed => 21, Fault::FullTurn { .. } => 22, Fault::Material(_) => 23, Fault::NoSuchFace { .. } => 24,
        Fault::AmbiguousFace { .. } => 25, Fault::BadFaceWord { .. } => 26, Fault::Hole(_) => 27, Fault::FaceOnSeveral { .. } => 28, Fault::FaceOnNone { .. } => 29,
        Fault::NotInStudy { .. } => 30, Fault::Thread(_) => 31, Fault::Follow(_) => 32,
    };
    let mut got: Vec<i32> = all.iter().map(kinds).collect();
    got.sort();
    got.dedup();
    assert_eq!(got, (0..=32).collect::<Vec<_>>(), "one of each is said");
    all
}

/// The faces' and edges' own words, which a person picks and the document keeps, stand in brackets: `[extrude cap_end 0 0]`.
fn unworded(t: &str) -> String {
    let (mut out, mut deep) = (String::new(), 0);
    for c in t.chars() {
        match c {
            '[' => deep += 1,
            ']' => deep -= 1,
            _ if deep == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

#[test]
fn every_line_that_cannot_be_made_says_what_to_change() {
    for f in every_fault() {
        println!("{f:?}\n    -> {}", f.words());
        plain(&name(&format!("{f:?}")), &unworded(&f.words()));
    }
}

/// A name that fits several (SR1872): two are both named, five are the first four and one more; a face's choices keep their areas and what they touch.
#[test]
fn a_name_that_fits_several_names_them() {
    let five = |n: usize| (1..=n).map(|k| Some(format!("edge [e{k}]"))).collect::<Vec<_>>();
    let edge = |n: usize| Fault::AmbiguousEdge { name: "edge [a]".into(), edges: vec![], count: n as u32, fits: five(n) }.words();
    assert_eq!(edge(2), "the edge name [edge [a]] fits 2 edges of the body: [edge [e1]] and [edge [e2]]; write the whole name of the one you mean");
    assert_eq!(edge(4), "the edge name [edge [a]] fits 4 edges of the body: [edge [e1]], [edge [e2]], [edge [e3]] and [edge [e4]]; write the whole name of the one you mean");
    assert_eq!(edge(6), "the edge name [edge [a]] fits 6 edges of the body: [edge [e1]], [edge [e2]], [edge [e3]], [edge [e4]] and 2 more; write the whole name of the one you mean");
    let one = |k: u32| doc_core::FaceChoice { word: Some(format!("piece {k}")), area: 10.0 * k as f64, touches: vec![format!("side {k}")] };
    assert_eq!(Fault::AmbiguousFace { name: "a".into(), faces: vec!["other".into()], count: 5, choices: (1..=5).map(one).collect() }.words(),
        "the face [a] is 5 faces of the body: [piece 1] (10.0 mm^2, touches [side 1]), [piece 2] (20.0 mm^2, touches [side 2]), [piece 3] (30.0 mm^2, touches [side 3]), \
         [piece 4] (40.0 mm^2, touches [side 4]) and 1 more; write the whole name of the one you mean");
}

/// The 25 of make_core, moves, places and layers counted from 1, lengths in mm.
#[test]
fn every_machining_step_that_gives_no_program_says_what_to_change() {
    use make_core::Refusal as M;
    let u = make_core::machine::Units::Mm;
    let mut all = vec![
        M::OutsideEnvelope { at: 11, x: 210.0, y: 40.0, z: -5.00001 }, M::FeedAboveMax { at: 0, feed: 9000.0, max: 5000.0 }, M::BadFeed { at: 2, feed: 0.0 }, M::RapidIntoStock { at: 4 },
        M::FixtureCollision { at: 5, fixture: s("vise") }, M::UnknownTool { at: 0, tool: 3 }, M::UnitsMismatch { program: u, machine: u }, M::MachineInvalid { what: "safe_z outside envelope" },
        M::OpOwed { op: "LaserCut", owed: "VUG-MAKE-LASER" }, M::ContourDegenerate { what: "zero area" }, M::ContourSelfIntersects, M::ToolTooLarge { tool: 2 }, M::DepthAboveTop,
        M::Unsayable { dialect: make_core::gcode::Dialect::Marlin, at: 6, what: "arc" }, M::Unsupported { line: 4, word: s("G5") }, M::Parse { line: 4, what: "R arc with equal ends" },
        M::IslandOutsideOutline { island: 0 }, M::OutlineSelfIntersects, M::NoRings, M::NoEntry { tool: 1 }, M::BadParameter { what: "chord not positive" }, M::OpenLoop { layer: 0, gap: 0.25 },
        M::SliceInvalid { what: "part thinner than the first layer" }, M::LayerNotFilled { z: 12.4 }, M::StepoverLeavesCore { tool: 1 }, M::RestNoEntry { region: 0, tool: 2 },
        M::BelowFloor { at: 3, past: 1.8026, under: 0.0 }, M::BelowFloor { at: 3, past: 1.8026, under: 1.0 }, M::BesideStock { at: 3, past: 0.5 }, M::TooDeepForTool { at: 3, tool: 2, deep: 41.0, lf: 40.0 },
        M::PlungeInMetal { at: 3, tool: 1 }, M::RapidCuts { at: 3, tool: 1 }, M::Gouge { at: 3, deep: 0.2, x: 1.0, y: 2.0, z: 3.0 }, M::PartOutsideStock { by: 0.5 },
        M::CheckTooLarge { needs: 9, max: 8 }, M::Stopped, M::NotCheckable { what: "no stock" }, M::NotCheckable { what: "no program" }, M::NotCheckable { what: "several parts" },
        M::NotCheckable { what: "part not closed" }, M::NotCheckable { what: "a move that cuts nothing" },
        M::NotThisMachine { at: 0, lathe: true }, M::NotThisMachine { at: 0, lathe: false }, M::ChuckNotSaid, M::InChuck { at: 3, past: 0.5 }, M::PastCentre { at: 3, past: 0.5 },
        M::WallTooSteep { z: -20.0, wall: 90.0, edge: 32.0, back: true }, M::WallTooSteep { z: -20.0, wall: 90.0, edge: 72.5, back: false }, M::GrooveTooNarrow { z: -20.0, nose: 0.4 },
        M::BarTooThin { by: 0.5 }, M::BarTooShort { by: 0.5 }, M::CutTooDeep { at: 3, tool: 1, deep: 3.0, max: 2.0 },
        M::HoleTooNarrow { tool: 3, hole: 8.0, dmin: 11.0 }, M::BarTooWide { at: 3, tool: 3, across: 9.0, dmin: 11.0 }, M::Undercut { z: -20.0 }, M::PartedOff { at: 3 }, M::ThreadToolNarrow { tool: 5, wide: 1.0, needs: 1.24 }, M::ThreadTooFast { rpm: 3000.0, most: 1714.0 }, M::ThreadRunIn { has: 1.0, needs: 3.5 },
        M::ThreadRunOut { has: 1.0, needs: 1.75, room: false }, M::ThreadRunOut { has: 1.0, needs: 3.25, room: true }, M::ThreadOffIndex { at: 3 }, M::NotCheckable { what: "a drill off the centre" },
        M::Hangs { z: 12.4, area: 35.0, of: 210.0 }, M::PlasticOff { z: 12.4, laid: 3.0, holds: 9.0 }, M::PlasticOutside { at: 3, z: 12.4 }, M::NotCheckable { what: "no printing figures" },
    ];
    let n = all.len();
    for w in ["stock size not positive", "stepover outside (0, DC]", "stepover not positive", "tool radius not positive", "rest tool not smaller than the first", "ramp angle outside (0, 90) degrees",
        "face rectangle min above max", "cell not positive", "non-finite vertex", "machine is not an FDM printer", "empty triangle soup", "tool number repeated", "envelope outside axis travel",
        "envelope min above max", "axis min above max", "axis limit not positive", "fewer than 3 points", "edge reverses", "no round bar", "not a turning tool", "not a boring tool", "not a drill", "not a parting tool", "not a threading tool", "a thread's size", "a threading tool's pass", "no Z axis", "the stub", "past the centre", "nothing to bore", "the stretch to turn", "where the stretch starts", "feed or speed not positive", "overhang outside [0, 90)", "air negative", "something new"] {
        all.push(M::BadParameter { what: w });
    }
    for (i, m) in all.into_iter().enumerate() {
        let (d, said) = (format!("{m:?}"), Fault::Make(m).words());
        println!("{d}\n    -> {said}");
        plain(&name(&d), &said);
        assert!(i < n || !said.contains(d.split('"').nth(1).unwrap()), "{said}");
    }
}

#[test]
fn every_material_that_is_refused_says_what_to_change() {
    use material_core::{Field, MaterialError as E, Unit};
    let id = || s("al-x");
    for e in [E::MaterialField { id: id(), field: Field::YoungXy }, E::FieldNotInModel { id: id(), field: Field::UltimateZ }, E::NonPhysical { id: id(), field: Field::Density, value: -1.0 },
        E::PoissonBounds { id: id(), field: Field::Poisson, value: 0.7 }, E::UltimateBelowYield { id: id(), yield_mpa: 200.0, ultimate_mpa: 100.0 }, E::NotPositiveDefinite { id: id(), min_eigen: -1.0 },
        E::NotReciprocal { id: id(), i: 0, j: 1 }, E::UnitKind { id: id(), field: Field::Density, unit: Unit::MPa }, E::EmptySource { what: "by" }, E::NonFinite { value: f64::NAN },
        E::InfillBelowSolid { density: 0.4 }, E::InfillOutOfRange { density: 1.4 }, E::Duplicate { id: id() }, E::UnknownMaterial { id: id() }] {
        let (d, said) = (format!("{e:?}"), Fault::Material(e).words());
        println!("{d}\n    -> {said}");
        plain(&name(&d), &said);
    }
}

/// What is counted is counted from 1, and a length is in mm, to a ten thousandth.
#[test]
fn moves_layers_and_places_are_counted_from_one() {
    use make_core::Refusal as M;
    for (m, want) in [
        (M::OutsideEnvelope { at: 0, x: 210.0, y: 40.125, z: -5.00001 }, "the tool leaves the machine's reach at move 1, at 210 40.125 -5 mm; move the part, or use a larger machine"),
        (M::FeedAboveMax { at: 1, feed: 9000.0, max: 5000.0 }, "move 2 asks for 9000 mm/min, and the machine does 5000 at most; lower the feed"),
        (M::BadFeed { at: 2, feed: 0.0 }, "move 3 has no feed; give a feed greater than 0 mm/min"),
        (M::RapidIntoStock { at: 3 }, "the fast move 4 runs through the stock; raise the safe height, or start the cut higher"),
        (M::FixtureCollision { at: 4, fixture: s("vise") }, "move 5 runs into the fixture vise; move the fixture, or the part"),
        (M::IslandOutsideOutline { island: 0 }, "island 1 is not wholly inside the outline; move it in"),
        (M::OpenLoop { layer: 0, gap: 0.25 }, "the body is open at layer 1: its outline has a gap of 0.25 mm; mend the body there"),
        (M::RestNoEntry { region: 0, tool: 2 }, "tool 2 has no way into what is left at place 1; use a narrower tool, or one with cc=yes"),
    ] {
        assert_eq!(Fault::Make(m).words(), want);
    }
    assert!(Fault::Make(M::Unsayable { dialect: make_core::gcode::Dialect::Marlin, at: 6, what: "arc" }).words().contains("move 7"));
}

// ---- C: a proposed line that is not taken ----

#[test]
fn every_proposal_that_is_refused_says_what_to_change() {
    let all = vec![
        Reason::NotOneLine, Reason::Lex(Refusal { line: 3, col: 7, what: What::UnknownRef(s("p0")) }),
        Reason::Replay(vec![Failure { line: 9, id: s("c1"), fault: Fault::Conflicting }, Failure { line: 12, id: s("p1"), fault: Fault::Upstream(s("e2")) }]), Reason::Redundant,
        Reason::BadMeasurement, Reason::NoGeometry, Reason::Tess(brep_core::Refusal::Unsupported("trimmed curved face")),
        Reason::Residual { max_mm: 0.4, limit_mm: 0.1, term: Term::Outline }, Reason::Worse { rms_mm: 0.3, before_mm: 0.1, sigma_mm: 0.05 },
        Reason::UnmatchedLoop { replayed: 2, measured: 1 }, Reason::UnmatchedShape { index: 0, kind: "sphere" }, Reason::UnmatchedShape { index: 0, kind: "thickness" },
    ];
    let kinds = |r: &Reason| match r {
        Reason::NotOneLine => 0, Reason::Lex(_) => 1, Reason::Replay(_) => 2, Reason::Redundant => 3, Reason::BadMeasurement => 4, Reason::NoGeometry => 5, Reason::Tess(_) => 6,
        Reason::Residual { .. } => 7, Reason::Worse { .. } => 8, Reason::UnmatchedLoop { .. } => 9, Reason::UnmatchedShape { .. } => 10,
    };
    let mut got: Vec<i32> = all.iter().map(kinds).collect();
    got.dedup();
    assert_eq!(got, (0..=10).collect::<Vec<_>>(), "one of each is said");
    for r in &all {
        println!("{r:?}\n    -> {}", r.text());
        plain(&name(&format!("{r:?}")), &r.text());
    }
    assert_eq!(all[7].text(), "it lies 0.4 mm off the measured outline, and 0.1 mm is allowed; change its figure, or measure again");
    assert_eq!(all[10].text(), "the measured sphere, number 1, has no face of its kind on the body; draw it first", "counted from 1");
}
