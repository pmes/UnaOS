// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DEBUG-NAMES (LEDGER SR1758), the screen's own: every refusal vugface_core says itself is a sentence that says what to change and holds no
//! program's name. doc_core tests/words.rs has the document's.

use mesh_core::{obj::ObjError as O, ply::PlyError as P, stl::StlError as T};
use vugface_core::words;

fn plain(d: String, said: String) {
    println!("{d}\n    -> {said}");
    let name = d.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap();
    assert!(!said.contains(name) && !["{", "}", "::", "Id(", "_"].iter().any(|x| said.contains(x)), "{name}: {said}");
    assert!((said.contains(';')) && !said.ends_with('.'), "{name} says what to do: {said}");
}

#[test]
fn what_the_screen_refuses_it_says() {
    let s = String::from;
    let id = sketch_core::ConstraintId;
    for e in [sketch_core::Refusal::Conflicting(vec![id(3)]), sketch_core::Refusal::Redundant(vec![id(3)]), sketch_core::Refusal::Diverged] {
        plain(format!("{e:?}"), words::sketch(&e));
    }
    for (d, w) in [("Invalid", words::NO_LENGTH), ("Invalid", words::NO_FIGURE), ("Invalid", words::NOTHING_TO_MEASURE)] {
        plain(d.into(), w.into());
    }
    use brep_core::{NameRefusal as N, RefKind as K};
    for e in [N::Ambiguous { kind: K::Edge, count: 2 }, N::NotManifold { vertex: brep_core::Id(3) }, N::NoSuch { kind: K::Edge }, N::WrongKind { want: K::Edge, got: K::Face }] {
        plain(format!("{e:?}"), words::by_number(&e).into());
    }
    for e in [T::TooShort { len: 3 }, T::CountMismatch { count: 9, len: 84 }, T::Ascii { line: 4, expected: "facet" }, T::Number { line: 4 }, T::NotStl] {
        plain(format!("{e:?}"), words::stl(&e));
    }
    for e in [P::NotPly, P::Header { line: 2 }, P::Format(s("binary_middle").replace('_', " ")), P::Type(s("half")), P::NoVertexXyz, P::NoFaceList, P::Truncated { element: s("face"), index: 3 },
        P::Number { line: 9 }, P::IndexOutOfRange { face: 0, index: -1 }, P::ShortFace { face: 0 }] {
        plain(format!("{e:?}"), words::ply(&e));
    }
    assert!(words::ply(&P::ShortFace { face: 0 }).starts_with("face 1 "), "counted from 1");
    for e in [O::Number { line: 3 }, O::ZeroIndex { line: 3 }, O::IndexOutOfRange { line: 3, index: 8 }, O::ShortFace { line: 3, corners: 2 }, O::Utf8] {
        plain(format!("{e:?}"), words::obj(&e));
    }
    use step_core::Refusal as S;
    for e in [S::Unwritable { what: "solid with a void shell" }, S::Unwritable { what: "edge out of range" }, S::NoShape, S::Units { instance: 3, what: "length" }, S::Over(step_core::Over::Faces), S::Over(step_core::Over::Bytes), S::Over(step_core::Over::Work)] {
        plain(format!("{e:?}"), words::step(&e));
    }
}
