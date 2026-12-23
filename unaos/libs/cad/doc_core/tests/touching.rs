// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! TOUCHING-BANDS (LEDGER SR1669) in the document: two rods of one width typed end to end, their sketches a quarter turn apart, are one rod; and
//! every statement that takes a face's or an edge's word refuses, by name, the words that went with the ring between them.

use doc_core::{read, replay};

const DOC: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point p1 sketch=s1 x=0 y=0
circle c1 sketch=s1 centre=p1 r=10
extrude a sketch=s1 outer=c1 dir=[0 0 1] length=20
sketch s2 o=[0 0 20] z=[0 0 1] x=[0 1 0]
point p2 sketch=s2 x=0 y=0
circle c2 sketch=s2 centre=p2 r=10
extrude b sketch=s2 outer=c2 dir=[0 0 1] length=15 as=join into=a
";

fn said(line: &str) -> String {
    let t = format!("{DOC}{line}\n");
    match read(&t) {
        Err(e) => format!("READ {e}"),
        Ok(d) => {
            let r = replay(&d, d.tol);
            r.failures.first().map_or_else(|| format!("built {} faces", r.bodies[0].brep.faces.len()), |f| f.to_string())
        }
    }
}

#[test]
fn two_rods_typed_end_to_end_are_one() {
    assert_eq!(said(""), "built 3 faces");
    let (lo, hi, cap) = ("[operand 0 [swept extrude c1]]", "[operand 1 [swept extrude c2]]", "[operand 1 [extrude cap_end 0 0]]");
    let study = |l: &str| format!("material m of=a lib=steel-s235\nstudy t of=a h=5\n{l}");
    // Every statement kind with a word in it (lex.rs: `edge_words` and `face_word`'s callers): the ring's two corner points and the turned
    // seam's end are vertices, and no kind takes one.
    let kinds = |w: &str| {
        [
            format!("fillet f on=b edges=[{w}] r=1"),
            format!("chamfer f on=b edges=[{w}] d1=1 d2=1"),
            format!("shell f on=b t=1 open={w}"),
            format!("hole f on=a face={w} at=[0 0] d=3 depth=thru"),
            format!("thread f on=a face={w} std=M20"),
            study(&format!("support f study=t kind=fixed face={w}")),
            study(&format!("load f study=t face={w} force=[0 0 1]")),
        ]
    };
    for w in [format!("[vertex {lo} {lo} {hi}]"), format!("[vertex {lo} {hi} {hi}]"), format!("[vertex {cap} {hi} {hi}]")] {
        for l in kinds(&w) {
            assert!(said(&l).contains("] names a corner, and "), "{l}: {}", said(&l));
        }
    }
    // Inside a face's word: a corner's round, a rounding of the ring.
    for w in [format!("[corner fillet [vertex {lo} {hi} {hi}]]"), format!("[blend fillet [edge {lo} {hi}]]")] {
        for l in &kinds(&w)[2..] {
            assert!(said(l).contains(" on no face of the body"), "{l}: {}", said(l));
        }
    }
    // The ring's own word named two edges and was refused; it is the seam's now, and a seam is not rounded.
    let ring = format!("[edge {lo} {hi}]");
    for l in &kinds(&ring)[..2] {
        assert!(said(l).ends_with(": a round face and a round face cut into each other there along an edge that is not built; keep them apart, or change the size or the place of one"), "{l}: {}", said(l));
    }
    for l in &kinds(&ring)[2..] {
        assert!(said(l).contains("] names an edge, and a face goes here; pick a face"), "{l}: {}", said(l));
    }
}
