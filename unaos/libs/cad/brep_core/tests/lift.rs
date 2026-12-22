// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGSTUDYLIFT (LEDGER SR1386): a face word written before a boolean still names its face after it. A boolean wraps
//! every kept face's source in its operand; the resolver tries the word strictly first (so every word that resolved
//! before resolves to the same face), then peels the OUTER `[operand 0 ..]` wrappers off both sides (operand 0 is the
//! body the boolean combined into), never `[operand 1 ..]`. An index word several faces share is the body's own
//! lineage. A face a boolean split is named apart by its piece word, which never names the other piece. One test per
//! row of the rule table in src/names.rs:
//!
//! | word | what happened | asserted |
//! |---|---|---|
//! | source word | body became operand 0, then more booleans (a cut, a pocket, a join) | the same face, by where it is |
//! | source word | split / removed | `Ambiguous` 2 / `SourceGone` naming it |
//! | source word | a tool face carries the same sketch entity | the body's face, never the tool's |
//! | `[operand 0 ..]` | a further boolean; the boolean removed | resolves; resolves |
//! | `[operand 1 ..]` | a further boolean; the boolean removed | resolves; `SourceGone` |
//! | index word | a tool shares it; a split shares it; nothing carries it | the body's face; `Ambiguous` 2; `NoSuch` |
//! | piece word | minted on each piece of a split face | distinct, round trip, each resolves to its own piece |
//! | piece word | an unrelated pocket, the groove moved, a second groove, the groove removed | the same piece, or a refusal; NEVER the other piece |
//! | piece word | two pieces with one source and one ring | neither mints |
//!
//! Every position below is the closed form of the boxes' numbers; every other assertion is equality of slots.

use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use brep_core::{
    Brep, EntityId, Frame, Name, NameRefusal, OpKind, Profile, Ref, RefKind, Role, Source, Tol, Vec2, Vec3, answers, difference, extrude,
    union,
};

const T: Tol = Tol::DEFAULT;

fn line(a: (f64, f64), b: (f64, f64), id: u32) -> PEdge {
    PEdge::Line { from: Vec2::new(a.0, a.1), to: Vec2::new(b.0, b.1), src: EntityId(id) }
}

/// The box [x0, x1] x [y0, y1] x [z0, z1], extruded up from its rectangle: sketch entities e (y = y0), e+1 (x = x1),
/// e+2 (y = y1), e+3 (x = x0).
fn bx(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64, e: u32) -> Brep {
    let (w, h) = (x1 - x0, y1 - y0);
    let edges = vec![line((0.0, 0.0), (w, 0.0), e), line((w, 0.0), (w, h), e + 1), line((w, h), (0.0, h), e + 2), line((0.0, h), (0.0, 0.0), e + 3)];
    let p = Profile { outer: PLoop { edges, area: w * h }, holes: vec![] };
    extrude(&p, &Frame::WORLD.moved(Vec3::new(x0, y0, z0)), Vec3::Z, z1 - z0, T).expect("extrude")
}

/// The plate 40 x 20 x 4: entity 10 its y = 0 side (A), 11 its x = 40 end (B), 12 its y = 20 side (C), 13 its x = 0
/// end (D).
fn plate() -> Brep {
    bx(0.0, 0.0, 0.0, 40.0, 20.0, 4.0, 10)
}

/// A groove 2 deep across the top, x in [a, b]: it splits the top into two pieces (entities e.., its x = a wall e+3,
/// its x = b wall e+1).
fn groove(a: f64, b: f64, e: u32) -> Brep {
    bx(a, -1.0, 2.0, b, 21.0, 6.0, e)
}

fn swept(entity: u32) -> Source {
    Source::Swept { op: OpKind::Extrude, entity: EntityId(entity) }
}

fn op(k: u8, s: Source) -> Source {
    Source::Operand { k, of: Box::new(s) }
}

fn cap_end() -> Source {
    Source::Name(Name { op: OpKind::Extrude, role: Role::CapEnd, a: 0, b: 0 })
}

/// The mean of a face's outer-loop vertices (a planar polygon here: the side of a groove it is on).
fn centre(b: &Brep, f: u32) -> Vec3 {
    let l = &b.loops[b.faces[f as usize].outer as usize];
    let mut s = Vec3::ZERO;
    for &c in &l.coedges {
        s = s + b.vertices[b.edges[b.coedges[c as usize].edge as usize].v[0] as usize].p;
    }
    s * (1.0 / l.coedges.len() as f64)
}

/// The one face whose every outer vertex satisfies `at`.
fn face_where(b: &Brep, at: impl Fn(Vec3) -> bool) -> u32 {
    let hits: Vec<u32> = (0..b.faces.len() as u32)
        .filter(|&f| {
            let l = &b.loops[b.faces[f as usize].outer as usize];
            l.coedges.iter().all(|&c| at(b.vertices[b.edges[b.coedges[c as usize].edge as usize].v[0] as usize].p))
        })
        .collect();
    assert_eq!(hits.len(), 1, "one face there: {hits:?}");
    hits[0]
}

/// The two pieces of the plate's top (z = 4) after a groove: (left, right) by centre.
fn tops(b: &Brep) -> (u32, u32) {
    let mut t: Vec<u32> = (0..b.faces.len() as u32).filter(|&f| (centre(b, f).z - 4.0).abs() < 1e-12 && answers_peeled(b, f, &cap_end())).collect();
    assert_eq!(t.len(), 2, "the top is two pieces");
    t.sort_by(|a, c| centre(b, *a).x.total_cmp(&centre(b, *c).x));
    (t[0], t[1])
}

fn answers_peeled(b: &Brep, f: u32, s: &Source) -> bool {
    brep_core::strip0(&b.faces[f as usize].src) == s
}

#[test]
fn a_source_word_written_before_a_boolean_names_its_face_through_later_booleans() {
    let d = Ref::Face(swept(13));
    let at_d = |b: &Brep| face_where(b, |p| p.x == 0.0);
    assert_eq!(plate().resolve_face(&d), Ok(at_d(&plate())));
    let cut = difference(&plate(), &groove(15.0, 25.0, 20), T).expect("groove");
    assert!(!cut.faces.iter().any(|f| answers(f, &swept(13))), "strictly, no face carries the plain word any more");
    assert_eq!(cut.resolve_face(&d), Ok(at_d(&cut)), "after the groove");
    let pocket = difference(&cut, &bx(30.0, 5.0, -1.0, 35.0, 10.0, 1.0, 30), T).expect("pocket");
    assert_eq!(pocket.resolve_face(&d), Ok(at_d(&pocket)), "after a second cut (two operand-0 wrappers)");
    let boss = union(&pocket, &bx(30.0, 5.0, 3.0, 35.0, 10.0, 8.0, 40), T).expect("boss");
    assert_eq!(boss.resolve_face(&d), Ok(at_d(&boss)), "after a join");
    // The word as minted after the first cut, resolved after the later ones (its operand-0 wrapper peeled too).
    let minted = cut.face_ref(at_d(&cut)).unwrap();
    assert_eq!(minted, Ref::Face(op(0, swept(13))));
    assert_eq!(boss.resolve_face(&minted), Ok(at_d(&boss)));
}

#[test]
fn a_split_or_removed_source_still_refuses_by_name() {
    let slot = difference(&plate(), &bx(15.0, -1.0, -1.0, 25.0, 21.0, 6.0, 20), T).expect("slot");
    assert_eq!(slot.resolve_face(&Ref::Face(swept(12))), Err(NameRefusal::Ambiguous { kind: RefKind::Face, count: 2 }), "C is split in two");
    assert_eq!(slot.face_matches(&Ref::Face(swept(12))).unwrap().len(), 2);
    let trimmed = difference(&plate(), &bx(-1.0, -1.0, -1.0, 5.0, 21.0, 6.0, 50), T).expect("trim");
    assert_eq!(trimmed.resolve_face(&Ref::Face(swept(13))), Err(NameRefusal::SourceGone { src: swept(13) }), "D is cut away");
    assert_eq!(trimmed.resolve_face(&Ref::Face(op(0, swept(13)))), Err(NameRefusal::SourceGone { src: op(0, swept(13)) }));
}

/// The 2-cube minus a 1-cube pocket from its top: body and cutter swept from profiles with the SAME entities 1..4.
fn pocketed() -> (Brep, Brep) {
    let body = bx(0.0, 0.0, 0.0, 2.0, 2.0, 2.0, 1);
    let r = difference(&body, &bx(0.5, 0.5, 1.0, 1.5, 1.5, 3.0, 1), T).expect("pocket");
    (body, r)
}

#[test]
fn operand_zero_is_peeled_and_operand_one_never_is() {
    let (body, r) = pocketed();
    let side = |b: &Brep| face_where(b, |p| p.y == 0.0);
    let wall = |b: &Brep| face_where(b, |p| p.y == 0.5);
    // The body's word and the pocket wall's word carry one entity: the plain word is the body's face, never the wall.
    assert_eq!(r.resolve_face(&Ref::Face(swept(1))), Ok(side(&r)));
    assert_eq!(r.faces[side(&r) as usize].src, op(0, swept(1)));
    assert_eq!(r.faces[wall(&r) as usize].src, op(1, swept(1)));
    // A further boolean (a join beside it): both operand words resolve, each to its own face.
    let more = union(&r, &bx(2.0, 0.0, 0.0, 3.0, 2.0, 2.0, 60), T).expect("join");
    assert_eq!(more.resolve_face(&Ref::Face(op(0, swept(1)))), Ok(side(&more)), "[operand 0 ..] after a further boolean");
    assert_eq!(more.resolve_face(&Ref::Face(op(1, swept(1)))), Ok(wall(&more)), "[operand 1 ..] after a further boolean");
    assert_eq!(more.resolve_face(&Ref::Face(swept(1))), Ok(side(&more)));
    // The boolean removed: the body's operand word is its own face again; the tool's is gone, by name.
    assert_eq!(body.resolve_face(&Ref::Face(op(0, swept(1)))), Ok(side(&body)), "[operand 0 ..] after the boolean is removed");
    assert_eq!(body.resolve_face(&Ref::Face(op(1, swept(1)))), Err(NameRefusal::SourceGone { src: op(1, swept(1)) }), "[operand 1 ..] never peeled");
    assert_eq!(body.resolve_face(&Ref::Face(op(0, op(0, swept(1))))), Ok(side(&body)), "any depth of operand 0");
}

#[test]
fn an_index_word_a_tool_shares_is_the_bodys_face_and_a_split_one_refuses() {
    let (_, r) = pocketed();
    let shared = Ref::Name(Name { op: OpKind::Extrude, role: Role::Side, a: 0, b: 0 });
    assert_eq!(r.faces.iter().filter(|f| f.name == Name { op: OpKind::Extrude, role: Role::Side, a: 0, b: 0 }).count(), 2, "body side and pocket wall");
    assert_eq!(r.resolve_face(&shared), Ok(face_where(&r, |p| p.y == 0.0)), "the body's own lineage");
    let slot = difference(&plate(), &bx(15.0, -1.0, -1.0, 25.0, 21.0, 6.0, 20), T).expect("slot");
    let top = Ref::Name(Name { op: OpKind::Extrude, role: Role::CapEnd, a: 0, b: 0 });
    assert_eq!(slot.resolve_face(&top), Err(NameRefusal::Ambiguous { kind: RefKind::Face, count: 2 }), "the plate's top, split (the slot's own top is gone)");
    let side1 = Ref::Name(Name { op: OpKind::Extrude, role: Role::Side, a: 0, b: 1 });
    assert_eq!(slot.face_matches(&side1).unwrap().len(), 1, "B alone: the slot's x = 25 wall is operand 1");
    assert_eq!(slot.resolve_face(&Ref::Name(Name { op: OpKind::Extrude, role: Role::Side, a: 0, b: 99 })), Err(NameRefusal::NoSuch { kind: RefKind::Face }));
}

#[test]
fn each_piece_of_a_split_face_has_its_own_word() {
    let g = difference(&plate(), &groove(15.0, 25.0, 20), T).expect("groove");
    let (l, r) = tops(&g);
    assert_eq!(g.face_ref(l), Err(NameRefusal::Ambiguous { kind: RefKind::Face, count: 2 }), "a split piece mints no source word (unchanged)");
    let (wl, wr) = (g.piece_ref(l).unwrap(), g.piece_ref(r).unwrap());
    assert_ne!(wl, wr);
    for (w, f) in [(&wl, l), (&wr, r)] {
        let text = w.to_word();
        println!("piece at x {:.1}: {text}", centre(&g, f).x);
        assert_eq!(Ref::from_word(&text).as_ref(), Ok(w), "the word round-trips");
        assert_eq!(g.resolve_face(w), Ok(f));
    }
    assert_eq!(
        wl.to_word(),
        "[piece [operand 0 [extrude cap_end 0 0]] [touch [operand 0 [swept extrude 10]] [operand 0 [swept extrude 12]] [operand 0 [swept extrude 13]] [operand 1 [swept extrude 23]]]]"
    );
    assert_eq!(Ref::from_word("[piece [swept extrude 1] [touch]]"), Err(brep_core::WordRefusal { at: 25, what: "empty ring" }));
    assert!(Ref::from_word("[operand 0 [piece [swept extrude 1] [touch [swept extrude 2]]]]").is_err(), "a piece is no source");
}

#[test]
fn a_piece_word_never_names_the_other_piece() {
    let g = difference(&plate(), &groove(15.0, 25.0, 20), T).expect("groove");
    let (l, r) = tops(&g);
    let (wl, wr) = (g.piece_ref(l).unwrap(), g.piece_ref(r).unwrap());
    let left = |b: &Brep, f: u32| centre(b, f).x < 15.0;
    // Every later edit: a piece word resolves to a face on its own side of the groove, or refuses; never the other.
    let edits: Vec<(&str, Brep, [bool; 2])> = vec![
        ("an unrelated pocket in the bottom", difference(&g, &bx(30.0, 5.0, -1.0, 35.0, 10.0, 1.0, 30), T).unwrap(), [true, true]),
        ("the groove moved to x 18..28", difference(&plate(), &groove(18.0, 28.0, 20), T).unwrap(), [true, true]),
        ("a second groove splits the left piece", difference(&g, &groove(5.0, 8.0, 40), T).unwrap(), [false, true]),
        ("a second groove splits the right piece", difference(&g, &groove(30.0, 33.0, 40), T).unwrap(), [true, false]),
        ("the groove removed", plate(), [false, false]),
    ];
    for (what, b, want) in &edits {
        for (k, (w, is_left)) in [(&wl, true), (&wr, false)].into_iter().enumerate() {
            match b.resolve_face(w) {
                Ok(f) => {
                    assert!(want[k], "{what}: piece {k} must refuse, got face {f}");
                    assert_eq!(left(b, f), is_left, "{what}: piece {k} named the OTHER piece");
                    assert!((centre(b, f).z - 4.0).abs() < 1e-12, "{what}: a top face");
                }
                Err(e) => {
                    assert!(!want[k], "{what}: piece {k} must resolve: {e:?}");
                    assert!(matches!(e, NameRefusal::NoSuch { .. } | NameRefusal::Ambiguous { .. }), "{what}: {e:?}");
                    println!("{what}: piece {k} refuses {e:?}");
                }
            }
        }
    }
    // The groove removed: the piece's source is one face again (what a fix card offers in its place).
    let Ref::Piece { of, .. } = &wl else { panic!() };
    assert_eq!(plate().face_matches(&Ref::Face(of.clone())).unwrap().len(), 1);
}

#[test]
fn two_pieces_with_one_source_and_one_ring_are_not_named() {
    // No document road builds it (a groove's two walls are two sketch entities, and the plate's two ends are two
    // more; a round groove across a disc, whose walls and rim are one entity each, needs a cylinder crossing a cylinder,
    // which brep_core refuses NotClosedForm), so the sources are set by hand: the B end takes D's source and the groove's
    // x = 25 wall the x = 15 wall's. The two top pieces then touch the same sources.
    let mut g = difference(&plate(), &groove(15.0, 25.0, 20), T).expect("groove");
    for f in g.faces.iter_mut() {
        if f.src == op(0, swept(11)) {
            f.src = op(0, swept(13));
        }
        if f.src == op(1, swept(21)) {
            f.src = op(1, swept(23));
        }
    }
    let (l, r) = tops(&g);
    let amb = Err(NameRefusal::Ambiguous { kind: RefKind::Face, count: 2 });
    assert_eq!(g.piece_ref(l), amb);
    assert_eq!(g.piece_ref(r), amb);
}

// ---- EDGE-LIFT (SR1631) ----

/// The edges whose two ends satisfy `at`.
fn edges_where(b: &Brep, at: impl Fn(Vec3) -> bool) -> Vec<u32> {
    (0..b.edges.len() as u32).filter(|&e| b.edges[e as usize].v.iter().all(|&v| at(b.vertices[v as usize].p))).collect()
}

fn edge(a: Source, b: Source) -> Ref {
    Ref::Edge(brep_core::EdgeRef { faces: [a, b], ends: None })
}

#[test]
fn an_edge_word_written_before_a_boolean_names_its_edge_after_it() {
    let d_top = |b: &Brep| edges_where(b, |p| p.x == 0.0 && p.z == 4.0);
    let word = edge(cap_end(), swept(13));
    assert_eq!(plate().resolve_edge(&word), Ok(d_top(&plate())[0]));
    let mut b = plate();
    for (what, tool, join) in [("pocket", bx(30.0, 5.0, 2.0, 35.0, 10.0, 6.0, 10), false), ("boss", bx(10.0, 5.0, 3.0, 15.0, 10.0, 8.0, 10), true)] {
        b = if join { union(&b, &tool, T).unwrap() } else { difference(&b, &tool, T).unwrap() };
        // Both tools carry the plate's own entities: an edge of theirs is never the answer.
        let want = d_top(&b);
        assert_eq!(want.len(), 1);
        assert_eq!(b.resolve_edge(&word), Ok(want[0]), "after the {what}");
        // The word the edge has now, read on the plate without the boolean.
        let now = b.edge_ref(want[0]).unwrap();
        assert_eq!(plate().resolve_edge(&now), Ok(d_top(&plate())[0]), "without the {what}");
    }
}

#[test]
fn an_edge_cut_in_two_is_counted_and_a_tool_s_edge_never_stands_in() {
    // The groove cuts the top's edge along y = 0 in two.
    let g = difference(&plate(), &groove(15.0, 25.0, 20), T).unwrap();
    assert_eq!(g.resolve_edge(&edge(cap_end(), swept(10))), Err(NameRefusal::Ambiguous { kind: RefKind::Edge, count: 2 }));
    // Its end word, minted on one half, names that half after a boolean elsewhere.
    let left = edges_where(&g, |p| p.y == 0.0 && p.z == 4.0 && p.x < 20.0);
    let word = g.edge_ref(left[0]).unwrap();
    assert!(matches!(&word, Ref::Edge(e) if e.ends.is_some()), "{word:?}");
    let more = difference(&g, &bx(30.0, 5.0, 2.0, 35.0, 10.0, 6.0, 40), T).unwrap();
    assert_eq!(more.resolve_edge(&word), Ok(edges_where(&more, |p| p.y == 0.0 && p.z == 4.0 && p.x < 20.0)[0]));
    // A groove wall's edge by the tool's plain word: no body edge has it, and the tool's is not offered.
    assert_eq!(g.resolve_edge(&edge(swept(23), swept(20))), Err(NameRefusal::SourceGone { src: swept(20) }));
    // Cut away: the face that is gone is the one named, not the top the boolean renamed.
    let trimmed = difference(&plate(), &bx(-1.0, -1.0, -1.0, 5.0, 21.0, 6.0, 50), T).unwrap();
    assert_eq!(trimmed.resolve_edge(&edge(cap_end(), swept(13))), Err(NameRefusal::SourceGone { src: swept(13) }));
}
