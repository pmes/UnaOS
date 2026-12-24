//! VUGDOCNAMES (LEDGER SR1339, plan arc D2 names half, decision RD-2): the design document uses brep_core's persistent
//! names. A fillet / chamfer edge is named by brep_core's word: the four-word index form `[op role a b]` (resolved by
//! today's exact rule) or the SOURCE form (`[edge [swept extrude l1] [swept extrude l2]]`, the document's own entity
//! ids), read by `Ref::from_word_with`, resolved at replay by `Brep::resolve_edge`, refused by name; `upgrade` writes the
//! index words as source words.
//!
//! References (closed forms): a w x h x t plate has V = w h t; a corner cut by the line from (0, c) to (c, 0) removes
//! c^2 / 2 of the profile; a fillet of radius r on a convex right-angle edge of length L removes (1 - pi/4) r^2 L (the
//! square r x r minus the quarter disc); a 1 x 1 chamfer there removes L / 2; a cylinder hole V = pi R^2 t; a fillet r
//! of the concave rim of a hole of radius R removes, by Pappus, 2 pi (R + r (10 - 3 pi) / (12 - 3 pi)) (1 - pi/4) r^2
//! (the centroid of the square-minus-quarter-disc region sits r (10 - 3 pi) / (12 - 3 pi) from the corner), a 1 x 1
//! chamfer there 2 pi (R + 1/3) / 2. Tolerances are the ones the code MEETS, measured on the first run and pinned.

use brep_core::{Brep, Curve, Name, RefKind, Source, Vec3};
use doc_core::{Doc, Fault, Stmt, What, diff, edge_word, read, replay, replay_with, upgrade, write};
use std::f64::consts::PI;

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

/// The worst relative volume error: MEASURED 4.873e-16 (T3, the rim fillet) and 4.412e-16 (T1) on the first run,
/// pinned at 1e-14.
const VOL_PIN: f64 = 1e-14;

// ---- fixtures ----

/// T1's plate: params w, h; points a (0, 0), b (w, 0), c (w, h), d (0, h); lines l1 a-b, l2 b-c, l3 c-d, l4 d-a;
/// extrude e1 by 10. `cut` = Some(c): the corner at a cut by line l5 from e (0, c) to g (c, 0), inserted in the text
/// BEFORE l1 (and a removed): every index of the loop shifts.
fn plate(cut: Option<f64>, tail: &str) -> String {
    let mut t = format!("{HEAD}param w value=40\nparam h value=30\nsketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\n");
    match cut {
        None => t.push_str("point a sketch=s1 x=0 y=0\n"),
        Some(c) => t.push_str(&format!("point e sketch=s1 x=0 y={c}\npoint g sketch=s1 x={c} y=0\n")),
    }
    t.push_str("point b sketch=s1 x=(w) y=0\npoint c sketch=s1 x=(w) y=(h)\npoint d sketch=s1 x=0 y=(h)\n");
    match cut {
        None => t.push_str("line l1 sketch=s1 a=a b=b\n"),
        Some(_) => t.push_str("line l5 sketch=s1 a=e b=g\nline l1 sketch=s1 a=g b=b\n"),
    }
    t.push_str("line l2 sketch=s1 a=b b=c\nline l3 sketch=s1 a=c b=d\n");
    t.push_str(match cut {
        None => "line l4 sketch=s1 a=d b=a\n",
        Some(_) => "line l4 sketch=s1 a=d b=e\n",
    });
    t.push_str("extrude e1 sketch=s1 outer=l1 dir=[0 0 1] length=10\n");
    t.push_str(tail);
    t
}

/// The source word of the vertical edge at (w, 0): between the faces swept from l1 and l2.
const W12: &str = "[edge [swept extrude l1] [swept extrude l2]]";

/// SR1332's through hole: the 40 x 30 x 10 plate (s1, lines s1l1..s1l4) cut by the r = 5 circle s2o about (20, 15).
fn through_hole(tail: &str) -> String {
    format!(
        "{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\n\
         point s1a sketch=s1 x=0 y=0\npoint s1b sketch=s1 x=40 y=0\npoint s1c sketch=s1 x=40 y=30\npoint s1d sketch=s1 x=0 y=30\n\
         line s1l1 sketch=s1 a=s1a b=s1b\nline s1l2 sketch=s1 a=s1b b=s1c\nline s1l3 sketch=s1 a=s1c b=s1d\nline s1l4 sketch=s1 a=s1d b=s1a\n\
         extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=10\n\
         sketch s2 o=[0 0 -1] z=[0 0 1] x=[1 0 0]\npoint s2p sketch=s2 x=20 y=15\ncircle s2o sketch=s2 centre=s2p r=5\n\
         extrude hole sketch=s2 outer=s2o dir=[0 0 1] length=12 as=cut into=plate\n{tail}"
    )
}

fn p3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// The worst distance of edge `e`'s ends from `want`, in either order.
fn ends_off(b: &Brep, e: usize, want: [Vec3; 2]) -> f64 {
    let ed = &b.edges[e];
    let (p, q) = (b.vertices[ed.v[0] as usize].p, b.vertices[ed.v[1] as usize].p);
    let d = |a: Vec3, b: Vec3| (a - b).mag();
    d(p, want[0]).max(d(q, want[1])).min(d(p, want[1]).max(d(q, want[0])))
}

/// The one edge slot of `b` with ends `want` (to 1e-9).
fn edge_at(b: &Brep, want: [Vec3; 2]) -> usize {
    let hits: Vec<usize> = (0..b.edges.len()).filter(|&e| ends_off(b, e, want) < 1e-9).collect();
    assert_eq!(hits.len(), 1, "one edge at {want:?}");
    hits[0]
}

fn solid<'a>(r: &'a doc_core::Replay, id: &str) -> &'a Brep {
    &r.solids.iter().find(|s| s.id == id).unwrap_or_else(|| panic!("solid {id}: {:?}", r.failures)).brep
}

fn vol(b: &Brep) -> f64 {
    brep_core::volume(b).expect("volume")
}

fn rel(got: f64, want: f64) -> f64 {
    ((got - want) / want).abs()
}

/// Read, assert the canonical bytes both ways, return the Doc.
fn canonical(text: &str) -> Doc {
    let d = read(text).unwrap_or_else(|r| panic!("read: {r:?}\n{text}"));
    assert_eq!(write(&d), text, "write(read(text)) == text");
    assert_eq!(read(&write(&d)).expect("re-read"), d, "read(write(doc)) == doc");
    d
}

/// The source word the edge at `want` of solid `on` mints, spelled with the document's ids.
fn word_at(d: &Doc, r: &doc_core::Replay, on: &str, want: [Vec3; 2]) -> String {
    let b = solid(r, on);
    let e = edge_at(b, want);
    edge_word(d, &b.edge_ref(e as u32).expect("the edge mints")).expect("spelled")
}

fn vertical(x: f64, y: f64) -> [Vec3; 2] {
    [p3(x, y, 0.0), p3(x, y, 10.0)]
}

// ---- T1: the one that matters ----

#[test]
fn a_fillet_stays_on_its_edge_through_an_inserted_line_and_a_width_change_and_the_index_word_does_not() {
    let r2 = 2.0;
    let t = 10.0;
    let fil = |w: &str| format!("fillet f1 on=e1 edges=[{w}] r=2\n");
    let mut worst: f64 = 0.0;
    // (cut, override w, h): the base, edit A (l5 inserted before l1), edit B (w = 55), both.
    for (cut, wv) in [(None, 40.0), (Some(5.0), 40.0), (None, 55.0), (Some(5.0), 55.0)] {
        let d = canonical(&plate(cut, &fil(W12)));
        assert!(matches!(d.stmts.last(), Some(Stmt::Referenced { .. })), "the source form reads as Referenced");
        let r = if wv == 40.0 { replay(&d, d.tol) } else { replay_with(&d, d.tol, &[("w", wv)]).expect("override") };
        assert!(r.failures.is_empty(), "{cut:?} w={wv}: {:?}", r.failures);
        // The SAME physical edge: the word the corner (w, 0) mints on this body IS the stored word (a minted
        // reference resolves back to its own edge), so the stored word names it.
        assert_eq!(word_at(&d, &r, "e1", vertical(wv, 0.0)), W12, "{cut:?} w={wv}: the word names the (w, 0) edge");
        let c = cut.unwrap_or(0.0);
        let want = (wv * 30.0 - c * c / 2.0) * t - (4.0 - PI) * r2 * r2 * t / 4.0;
        let e = rel(vol(solid(&r, "f1")), want);
        worst = worst.max(e);
        assert!(e <= VOL_PIN, "{cut:?} w={wv}: volume rel {e:e}");
    }
    // The index word of the same edge, minted on the base body, then the edited document holding it.
    let base = read(&plate(None, "")).unwrap();
    let rb = replay(&base, base.tol);
    let name: Name = solid(&rb, "e1").edges[edge_at(solid(&rb, "e1"), vertical(40.0, 0.0))].name;
    let old = canonical(&plate(Some(5.0), &fil(&format!("[{}]", name.to_word()))));
    assert!(matches!(old.stmts.last(), Some(Stmt::Fillet { .. })), "the index form reads as today's Fillet");
    let ro = replay(&old, old.tol);
    let e1 = solid(&ro, "e1");
    let hits: Vec<usize> = e1.edges_named(name).map(|e| e as usize).collect();
    // MEASURED: after the inserted line the index word names exactly one edge, and it is NOT the (w, 0) corner: the
    // fillet silently moves (the defect this arc closes).
    assert_eq!(hits.len(), 1, "{:?}", ro.failures);
    let off = ends_off(e1, hits[0], vertical(40.0, 0.0));
    assert!(off > 1.0, "the index word {} now names an edge {off} mm from the (w, 0) corner", name.to_word());
    assert!(ro.failures.is_empty(), "and replays without a word: {:?}", ro.failures);
    println!("VUGDOCNAMES T1: index word {} moved {off} mm; source word volume worst rel {worst:e} (pinned {VOL_PIN:e})", name.to_word());
}

// ---- T2: a deleted source; condition 3: a typo ----

#[test]
fn a_deleted_sketch_line_refuses_source_gone_naming_it_at_the_fillets_line() {
    let fil = format!("fillet f1 on=e1 edges=[{W12}] r=2\n");
    let text = plate(None, &fil).replace("line l2 sketch=s1 a=b b=c\n", "line l9 sketch=s1 a=b b=c\n");
    let d = read(&text).expect("the delete is not a read refusal");
    let r = replay(&d, d.tol);
    let at = d.line(d.stmts.len() - 1);
    assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
    let f = &r.failures[0];
    assert_eq!((f.line, f.id.as_str()), (at, "f1"));
    assert_eq!(
        f.fault,
        Fault::SourceGone { name: "edge [swept extrude l1] [swept extrude l2]".into(), source: "swept extrude l2".into(), entity: Some("l2".into()) }
    );
    assert_eq!(format!("{:?}", f.fault), "SourceGone(\"swept extrude l2\")");
}

#[test]
fn a_misspelt_entity_reads_refuses_source_gone_by_its_spelling_and_is_never_upgraded() {
    let typo = "[edge [swept extrude l1] [swept extrude l22]]";
    let text = plate(None, &format!("fillet f1 on=e1 edges=[{typo}] r=2\n"));
    let d = canonical(&text);
    let r = replay(&d, d.tol);
    assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
    assert_eq!((r.failures[0].line, r.failures[0].id.as_str()), (d.line(d.stmts.len() - 1), "f1"));
    assert!(matches!(&r.failures[0].fault, Fault::SourceGone { entity: Some(e), source, .. } if e == "l22" && source == "swept extrude l22"), "{:?}", r.failures[0].fault);
    let u = upgrade(&d, d.tol);
    assert_eq!(u, d, "upgrade leaves the word as written");
    assert_eq!(write(&u), text);
}

// ---- T3: the cut body (SR1332's flipped case), fillets and chamfers by source word ----

#[test]
fn edges_of_a_cut_body_fillet_and_chamfer_by_their_source_words_to_the_closed_form() {
    let v0 = 12000.0 - 250.0 * PI;
    let d0 = read(&through_hole("")).unwrap();
    let r0 = replay(&d0, d0.tol);
    let corner = word_at(&d0, &r0, "hole", vertical(0.0, 0.0));
    assert_eq!(corner, "[edge [operand 0 [swept extrude s1l1]] [operand 0 [swept extrude s1l4]]]");
    let rim = "[edge [operand 0 [extrude cap_end 0 0]] [operand 1 [swept extrude s2o]]]";
    let b = solid(&r0, "hole");
    let ri = (0..b.edges.len()).find(|&e| matches!(b.edges[e].curve, Curve::Circle { .. }) && (b.vertices[b.edges[e].v[0] as usize].p.z - 10.0).abs() < 1e-9).unwrap();
    assert_eq!(edge_word(&d0, &b.edge_ref(ri as u32).unwrap()).unwrap(), rim, "the hole's top rim");
    let k = (10.0 - 3.0 * PI) / (12.0 - 3.0 * PI);
    let cases = [
        ("fillet x on=hole edges=[W] r=1", corner.as_str(), v0 - 10.0 * (1.0 - PI / 4.0)),
        ("chamfer x on=hole edges=[W] d1=1 d2=1", corner.as_str(), v0 - 5.0),
        ("fillet x on=hole edges=[W] r=1", rim, v0 - 2.0 * PI * (5.0 + k) * (1.0 - PI / 4.0)),
        ("chamfer x on=hole edges=[W] d1=1 d2=1", rim, v0 - 2.0 * PI * (5.0 + 1.0 / 3.0) / 2.0),
    ];
    let mut worst: f64 = 0.0;
    for (stmt, w, want) in cases {
        let d = canonical(&through_hole(&format!("{}\n", stmt.replace('W', w))));
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{stmt} {w}: {:?}", r.failures);
        let e = rel(vol(solid(&r, "x")), want);
        worst = worst.max(e);
        assert!(e <= VOL_PIN, "{stmt} {w}: rel {e:e}");
        assert_eq!(r.bodies.len(), 1);
        assert_eq!(r.bodies[0].at, "x", "the edit stands in the body");
    }
    println!("VUGDOCNAMES T3: worst rel {worst:e}");
}

// ---- T4 / condition 1: old documents, the restamp ----

fn doc_literals(src: &str) -> Vec<String> {
    // bool.rs's extractor (tests/bool.rs `doc_literals`): every string literal of a test file, escapes resolved.
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i] == b'\'' && b.get(i + 2) == Some(&b'\'') {
            i += 3;
        } else if b[i] == b'\'' && b.get(i + 1) == Some(&b'\\') && b.get(i + 3) == Some(&b'\'') {
            i += 4;
        } else if src[i..].starts_with("r#\"") {
            let st = i + 3;
            let end = src[st..].find("\"#").expect("raw string closes") + st;
            out.push(src[st..end].to_string());
            i = end + 2;
        } else if b[i] == b'"' {
            let mut s = String::new();
            i += 1;
            while b[i] != b'"' {
                if b[i] == b'\\' {
                    match b[i + 1] {
                        b'n' => s.push('\n'),
                        b't' => s.push('\t'),
                        b'r' => s.push('\r'),
                        b'0' => s.push('\0'),
                        b'\\' => s.push('\\'),
                        b'"' => s.push('"'),
                        b'\'' => s.push('\''),
                        b'u' => {
                            let close = src[i..].find('}').unwrap() + i;
                            s.push(char::from_u32(u32::from_str_radix(&src[i + 3..close], 16).unwrap()).unwrap());
                            i = close - 1;
                        }
                        b'\n' => {
                            i += 2;
                            while matches!(b[i], b' ' | b'\t' | b'\n' | b'\r') {
                                i += 1;
                            }
                            continue;
                        }
                        c => panic!("escape {}", c as char),
                    }
                    i += 2;
                } else {
                    let c = src[i..].chars().next().unwrap();
                    s.push(c);
                    i += c.len_utf8();
                }
            }
            i += 1;
            out.push(s);
        } else {
            i += 1;
        }
    }
    out.into_iter().filter(|s| s.starts_with("vug-doc version=1")).collect()
}

/// Every fixture literal of the doc_core suites at the cut that reads, plus this suite's documents (the revolve, the
/// combine, the boolean and the driven cases are among them).
fn fixtures() -> Vec<String> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/");
    let mut out = Vec::new();
    for f in ["bool.rs", "diff.rs", "doc.rs", "from_sketch.rs", "intent.rs", "intent_scan.rs", "param.rs"] {
        let src = std::fs::read_to_string(format!("{dir}{f}")).expect(f);
        out.extend(doc_literals(&src).into_iter().filter(|t| read(t).is_ok()));
    }
    out.push(plate(Some(5.0), &format!("fillet f1 on=e1 edges=[{W12}] r=2\n")));
    out.push(through_hole("fillet x on=hole edges=[[edge [operand 0 [extrude cap_end 0 0]] [operand 1 [swept extrude s2o]]]] r=1\n"));
    out.push(through_hole("extrude top sketch=s1 outer=s1l1 dir=[0 0 -1] length=3\nboolean u op=union a=plate b=top\n"));
    out
}

/// Every swept entity a source names (through operands, blends and corners).
fn swept(s: &Source, out: &mut Vec<u32>) {
    match s {
        Source::Name(_) => {}
        Source::Swept { entity, .. } => out.push(entity.0),
        Source::Operand { of, .. } => swept(of, out),
        Source::Instance { of, .. } | Source::Mirror { of } => swept(of, out), // VUGPATTERN (SR1350): the appended sources
        Source::Inner { of } => swept(of, out), // SHELL (SR1552)
        Source::Blend { edge, .. } => {
            for f in &edge.faces {
                swept(f, out);
            }
            for v in edge.ends.iter().flatten() {
                for f in &v.ring {
                    swept(f, out);
                }
            }
        }
        Source::Corner { vertex, .. } => {
            for f in &vertex.ring {
                swept(f, out);
            }
        }
    }
}

#[test]
fn every_swept_source_names_an_entity_statement_of_its_document() {
    let mut bodies = 0;
    let mut entities = 0;
    let mut kinds = std::collections::BTreeSet::new();
    for text in fixtures() {
        let d = read(&text).unwrap();
        let r = replay(&d, d.tol);
        let rw = replay_with(&d, d.tol, &[]).expect("no override");
        for (a, b) in r.solids.iter().zip(&rw.solids) {
            assert_eq!(a.brep.faces.iter().map(|f| &f.src).collect::<Vec<_>>(), b.brep.faces.iter().map(|f| &f.src).collect::<Vec<_>>(), "replay_with gives replay's sources");
        }
        for s in &r.solids {
            bodies += 1;
            let mut es = Vec::new();
            for f in &s.brep.faces {
                swept(&f.src, &mut es);
            }
            for e in es {
                entities += 1;
                let st = d.stmts.get(e as usize).unwrap_or_else(|| panic!("{}: entity {e} is no statement\n{text}", s.id)).plain();
                assert!(matches!(st, Stmt::Line { .. } | Stmt::Circle { .. } | Stmt::Arc { .. }), "{}: entity {e} is {st:?}", s.id);
            }
        }
        for st in &d.stmts {
            kinds.insert(match st {
                Stmt::Revolve { .. } => "revolve",
                Stmt::Combined { .. } => "combined",
                Stmt::Boolean { .. } => "boolean",
                Stmt::Driven { .. } => "driven",
                Stmt::Referenced { .. } => "referenced",
                _ => "",
            });
        }
    }
    for k in ["revolve", "combined", "boolean", "driven", "referenced"] {
        assert!(kinds.contains(k), "the fixtures cover {k}");
    }
    println!("VUGDOCNAMES restamp: {bodies} solids, {entities} swept sources, every one an entity statement");
}

/// Geometry and Names of a solid, bit for bit (the vertices' coordinates, every Name, the volume).
fn shape(b: &Brep) -> (Vec<[u64; 3]>, Vec<Name>, Vec<Name>, Vec<Name>, u64) {
    (
        b.vertices.iter().map(|v| [v.p.x.to_bits(), v.p.y.to_bits(), v.p.z.to_bits()]).collect(),
        b.vertices.iter().map(|v| v.name).collect(),
        b.edges.iter().map(|e| e.name).collect(),
        b.faces.iter().map(|f| f.name).collect(),
        vol(b).to_bits(),
    )
}

#[test]
fn old_documents_read_replay_and_write_unchanged_and_upgrade_to_the_same_bodies() {
    let cube = format!(
        "{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint p1 sketch=s1 x=0 y=0\npoint p2 sketch=s1 x=10 y=0\npoint p3 sketch=s1 x=10 y=10\npoint p4 sketch=s1 x=0 y=10\n\
         line l1 sketch=s1 a=p1 b=p2\nline l2 sketch=s1 a=p2 b=p3\nline l3 sketch=s1 a=p3 b=p4\nline l4 sketch=s1 a=p4 b=p1\nextrude e1 sketch=s1 outer=l1 dir=[0 0 1] length=10\n"
    );
    let mut docs = fixtures();
    docs.push(format!("{cube}fillet f1 on=e1 edges=[[extrude cap_end 0 0] [extrude sweep 0 1]] r=1\n"));
    docs.push(format!("{cube}chamfer c1 on=e1 edges=[[extrude cap_end 0 0]] d1=1 d2=2\n"));
    let mut upgraded = 0;
    for text in docs {
        let d = read(&text).unwrap();
        let r = replay(&d, d.tol);
        assert_eq!(write(&d), write(&read(&write(&d)).unwrap()), "stable text");
        let u = upgrade(&d, d.tol);
        if u == d {
            continue;
        }
        upgraded += 1;
        let back = read(&write(&u)).expect("the upgraded text reads");
        assert_eq!(back, u);
        let ru = replay(&back, back.tol);
        assert_eq!(ru.failures, r.failures, "{text}");
        assert_eq!(ru.solids.len(), r.solids.len());
        for (a, b) in r.solids.iter().zip(&ru.solids) {
            assert_eq!(a.id, b.id);
            assert_eq!(shape(&a.brep), shape(&b.brep), "{}: the upgraded document builds the same solid", a.id);
        }
        // Condition 4: idempotent, stable, and a source word survives an unrelated upstream edit.
        assert_eq!(upgrade(&u, u.tol), u, "upgrade(upgrade(d)) == upgrade(d)");
        let t2 = write(&u);
        assert_eq!(write(&upgrade(&read(&t2).unwrap(), u.tol)), t2, "written, read and upgraded again: byte-identical");
    }
    // MEASURED: the cube's two index-form edits upgrade; the one fixture literal of the cut holding index words (param.rs,
    // `fillet f1 on=x1`) stands on an extrude with no closed profile, so its `on` solid never replays (Upstream) and
    // upgrade writes its words unchanged, as it must.
    assert_eq!(upgraded, 2);
    // An old document only read and replayed (and written) is byte-identical.
    let t = format!("{cube}fillet f1 on=e1 edges=[[extrude cap_end 0 0] [extrude sweep 0 1]] r=1\n");
    let d = read(&t).unwrap();
    let _ = replay(&d, d.tol);
    assert_eq!(write(&d), t);
    // What the cube's upgrade writes.
    let u = write(&upgrade(&d, d.tol));
    assert!(u.ends_with("fillet f1 on=e1 edges=[[edge [extrude cap_end 0 0] [swept extrude l1]] [edge [swept extrude l1] [swept extrude l2]]] r=1\n"), "{u}");
    println!("VUGDOCNAMES upgrade: {upgraded} documents upgraded; cube -> {}", u.lines().last().unwrap());
}

#[test]
fn an_unrelated_upstream_edit_does_not_change_an_upgraded_word() {
    let old = read(&plate(None, "fillet f1 on=e1 edges=[[extrude cap_end 0 0]] r=2\n")).unwrap();
    let u = upgrade(&old, old.tol);
    let word = write(&u).lines().last().unwrap().to_string();
    assert!(word.contains("[edge [extrude cap_end 0 0] [swept extrude l1]]"), "{word}");
    let edited = read(&write(&u).replace("param h value=30", "param h value=35")).unwrap();
    let again = write(&upgrade(&edited, edited.tol));
    assert_eq!(again.lines().last().unwrap(), word);
}

// ---- condition 2: one sketch, two features ----

#[test]
fn one_sketch_in_two_features_resolves_per_body_or_refuses_by_name() {
    // (a) The same profile as two NEW bodies (a pad and a taller pad): the word names an edge of the `on` body; each
    // body carries the same swept sources, and a word is read against its own `on` solid, so each resolves to its own
    // (w, 0) edge, never the other body's.
    let two = plate(None, &format!("extrude e2 sketch=s1 outer=l1 dir=[0 0 1] length=20\nfillet f1 on=e1 edges=[{W12}] r=2\nfillet f2 on=e2 edges=[{W12}] r=2\n"));
    let d = canonical(&two);
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let fl = |l: f64| (40.0 * 30.0) * l - (4.0 - PI) * 4.0 * l / 4.0;
    assert!(rel(vol(solid(&r, "f1")), fl(10.0)) <= VOL_PIN);
    assert!(rel(vol(solid(&r, "f2")), fl(20.0)) <= VOL_PIN);
    // (b) The same profile again as a join / cut INTO the pad: every face of the second operand that lies on the first's
    // (the start caps on the sketch plane, the side planes) is coincident. Until VUGFLUSHFOLD (SR1344) the combine
    // refused `Flush` at its own line and the fillet was `Upstream`; brep_core now settles coincident faces (SR1337), so
    // the combine succeeds and the fillet's word is resolved against the combined body. MEASURED per case:
    // - both: join V = 40 30 10 (4.2e-16), cut V = 40 30 5 (1.5e-16); the word a face mints for the edge at (40, 0)
    //   (edge_word of brep_core's edge_ref) is OP0, operand 0's. The bare W12 is OP0's edge too (EDGE-LIFT, SR1631; it
    //   refused `SourceGone("swept extrude l1")` before), never operand 1's, though both operands carry l1 and l2.
    // - CUT: OP0 RESOLVES to the intended edge (z 5..10) and the r 2 fillet removes (1 - pi/4) 2^2 5 (rel 0).
    // - JOIN: VUGMERGEEDGE (SR1348) re-merges the edge the union split at the pad's corner (40, 0, 5) (a vertex only
    //   its two faces meet at): the joined body is the pad itself (6 faces, 12 edges, 8 vertices), the face mints OP0
    //   for the edge at (40, 0) and OP0 RESOLVES; the r 2 fillet removes (1 - pi/4) 2^2 10 (12000 - (4 - pi) 10).
    //   BEFORE SR1348: OP0 refused `AmbiguousEdge` count 2 (the halves z 0..5 and 5..10), and a fillet on either half
    //   refused "fillet end vertex where more than three faces meet". AFTER: those half words (each with its end rings)
    //   name a vertex ring that no longer exists, so each refuses `NoSuchEdge` by name at the fillet's line.
    const OP0: &str = "[edge [operand 0 [swept extrude l1]] [operand 0 [swept extrude l2]]]";
    // EDIT-SIDE-BRANCH (SR1654): a join of the pad's own lower half (length 5) adds nothing and is refused now
    // (`NoEffect`, tests/silent.rs), so the join is 15 long: the same corner edge split at the pad's top (z 10), V 18000.
    for (tail, z0, len, want) in [(" as=join into=e1", 0.0, 15.0, 18000.0), (" as=cut into=e1", 5.0, 5.0, 6000.0)] {
        let e2 = format!("extrude e2 sketch=s1 outer=l1 dir=[0 0 1] length={len}{tail}\n");
        let d = canonical(&plate(None, &e2));
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{tail}: {:?}", r.failures);
        assert!(rel(vol(solid(&r, "e2")), want) <= VOL_PIN, "{tail}");
        let fillet = |word: &str| {
            let d = canonical(&plate(None, &format!("{e2}fillet f1 on=e2 edges=[{word}] r=2\n")));
            let r = replay(&d, d.tol);
            (d, r)
        };
        let (_, fr) = fillet(W12);
        let (od, or) = fillet(OP0);
        assert!(fr.failures.is_empty(), "{tail}: {:?}", fr.failures);
        assert_eq!(solid(&fr, "f1"), solid(&or, "f1"), "{tail}: the bare word is operand 0's edge");
        // A source no face carries is still refused at the fillet's line, by name.
        let (gd, gr) = fillet("[edge [swept extrude l2] [swept revolve l1]]");
        assert_eq!(gr.failures.len(), 1, "{tail}: {:?}", gr.failures);
        assert_eq!((gr.failures[0].line, gr.failures[0].id.as_str()), (gd.line(gd.stmts.len() - 1), "f1"), "{tail}");
        assert!(matches!(&gr.failures[0].fault, Fault::SourceGone { source, .. } if source == "swept revolve l1"), "{tail}: {:?}", gr.failures);
        if z0 == 5.0 {
            assert_eq!(word_at(&d, &r, "e2", [p3(40.0, 0.0, 5.0), p3(40.0, 0.0, 10.0)]), OP0);
            assert!(or.failures.is_empty(), "{:?}", or.failures);
            assert!(rel(vol(solid(&or, "f1")), 6000.0 - (4.0 - PI) * 5.0) <= VOL_PIN);
            continue;
        }
        let b = solid(&r, "e2");
        assert_eq!((b.faces.len(), b.edges.len(), b.vertices.len()), (6, 12, 8), "the joined pad is one pad");
        assert!(b.vertices.iter().all(|v| (v.p - p3(40.0, 0.0, 10.0)).mag() > 1e-9), "no vertex at (40, 0, 10)");
        assert_eq!(word_at(&d, &r, "e2", [p3(40.0, 0.0, 0.0), p3(40.0, 0.0, 15.0)]), OP0, "the face mints OP0 for the whole edge");
        assert!(or.failures.is_empty(), "{:?}", or.failures);
        assert!(write(&od).ends_with(&format!("fillet f1 on=e2 edges=[{OP0}] r=2\n")), "the document carries OP0");
        assert!(rel(vol(solid(&or, "f1")), 18000.0 - (4.0 - PI) * 15.0) <= VOL_PIN);
        let ring = |cap: &str, a: &str, b: &str| {
            format!("[edge [operand 0 [swept extrude l1]] [operand 0 [swept extrude l2]] [vertex [operand 0 [extrude {cap} 0 0]] [operand 0 [swept extrude {a}]] [operand 0 [swept extrude {b}]]] [vertex [operand 0 [swept extrude l1]] [operand 0 [swept extrude l2]]]]")
        };
        // The half under the pad's old top names that top, which the longer join buried: its source is gone (SR1654's fixture).
        for (h, buried) in [(ring("cap_start", "l1", "l2"), false), (ring("cap_end", "l2", "l1"), true)] {
            let (hd, hr) = fillet(&h);
            assert_eq!(hr.failures.len(), 1, "{:?}", hr.failures);
            assert_eq!(hr.failures[0].line, hd.line(hd.stmts.len() - 1));
            assert!(if buried { matches!(&hr.failures[0].fault, Fault::SourceGone { source, .. } if source == "operand 0 [extrude cap_end 0 0]") } else { matches!(&hr.failures[0].fault, Fault::NoSuchEdge { .. }) }, "{h}: {:?}", hr.failures);
        }
    }
}

// ---- VUGMERGEEDGE (SR1348): a fillet on a merged face's edge while the second body overlaps, touches, parts ----

/// Two 40 x 30 x 10 pads: e1 at x 0..40 and e2 at x dx..dx + 20 joined into it (sketch s2's lines m1 front, m2 far
/// side, m3 back, m4 near side), then `fillet f1 on=e2 edges=[word] r=2`.
fn two_pads(word: &str) -> String {
    format!(
        "{HEAD}param dx value=40\nsketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint a sketch=s1 x=0 y=0\npoint b sketch=s1 x=40 y=0\n\
         point c sketch=s1 x=40 y=30\npoint d sketch=s1 x=0 y=30\nline l1 sketch=s1 a=a b=b\nline l2 sketch=s1 a=b b=c\n\
         line l3 sketch=s1 a=c b=d\nline l4 sketch=s1 a=d b=a\nextrude e1 sketch=s1 outer=l1 dir=[0 0 1] length=10\n\
         sketch s2 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint e sketch=s2 x=(dx) y=0\npoint f sketch=s2 x=(dx+20) y=0\n\
         point g sketch=s2 x=(dx+20) y=30\npoint h sketch=s2 x=(dx) y=30\nline m1 sketch=s2 a=e b=f\nline m2 sketch=s2 a=f b=g\n\
         line m3 sketch=s2 a=g b=h\nline m4 sketch=s2 a=h b=e\n\
         extrude e2 sketch=s2 outer=m1 dir=[0 0 1] length=10 as=join into=e1\nfillet f1 on=e2 edges=[{word}] r=2\n"
    )
}

#[test]
fn a_fillet_on_a_merged_face_edge_follows_its_edge_while_the_second_pad_overlaps_touches_and_parts() {
    // Closed forms: for dx in [20, 40] the joined body is the box x 0..dx + 20, y 0..30, z 0..10, V = 300 (dx + 20); an
    // r 2 fillet on a convex right-angle edge of length L removes (4 - pi) L (the 2 x 2 square less the quarter disc).
    // FAR: the top edge over e2's far side (x = dx + 20, length 30), named by the merged top (operand 0's source) and
    // that side. FRONT: the whole top front edge (y = 0), named by the merged top and the merged front; the face mints
    // operand 0's sources (FRONT0) and the word naming e2's part of the front (FRONT1) lifts to the same edge.
    const FAR: &str = "[edge [operand 0 [extrude cap_end 0 0]] [operand 1 [swept extrude m2]]]";
    const FRONT0: &str = "[edge [operand 0 [extrude cap_end 0 0]] [operand 0 [swept extrude l1]]]";
    const FRONT1: &str = "[edge [operand 0 [extrude cap_end 0 0]] [operand 1 [swept extrude m1]]]";
    // The words the face mints, read on the flush body.
    let d = canonical(&two_pads(FAR));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let b = solid(&r, "e2");
    assert_eq!((b.faces.len(), b.edges.len(), b.vertices.len()), (6, 12, 8), "flush: one 60 x 30 x 10 box");
    assert_eq!(word_at(&d, &r, "e2", [p3(60.0, 0.0, 10.0), p3(60.0, 30.0, 10.0)]), FAR);
    assert_eq!(word_at(&d, &r, "e2", [p3(0.0, 0.0, 10.0), p3(60.0, 0.0, 10.0)]), FRONT0);
    // Per state: (dx, what the person sees). Every fillet that applies rounds the SAME physical edge to its closed
    // form; a state with no body refuses by name, never another edge.
    for word in [FAR, FRONT0, FRONT1] {
        let d = canonical(&two_pads(word));
        for dx in [30.0, 35.0, 40.0, 50.0] {
            let r = replay_with(&d, d.tol, &[("dx", dx)]).expect("override");
            if dx > 40.0 {
                // PARTED: e2 no longer touches e1, so the join has two solids: the join refuses `MultipleSolids` at its
                // own line and the fillet waits on it (`Upstream("e2")`). A person sees that the join is the thing to
                // fix; no edge of either pad is rounded.
                assert_eq!(r.failures.len(), 2, "{word} dx {dx}: {:?}", r.failures);
                assert!(matches!(r.failures[0].fault, Fault::MultipleSolids { solids: 2 }), "{:?}", r.failures);
                assert_eq!(r.failures[0].id, "e2");
                assert_eq!((r.failures[1].id.as_str(), &r.failures[1].fault), ("f1", &Fault::Upstream("e2".into())));
                continue;
            }
            // OVERLAPPING (dx 30, 35) or FLUSH (dx 40): one box x 0..dx + 20 (e2 reaches past e1's x = 40 face), its
            // top, front and back each ONE face; FAR is the far top edge, FRONT the whole front top edge.
            assert!(r.failures.is_empty(), "{word} dx {dx}: {:?}", r.failures);
            let len = dx + 20.0;
            let body = solid(&r, "e2");
            assert_eq!((body.faces.len(), body.edges.len(), body.vertices.len()), (6, 12, 8), "dx {dx}: a box");
            let removed = if word == FAR { (4.0 - PI) * 30.0 } else { (4.0 - PI) * len };
            let got = vol(solid(&r, "f1"));
            assert!(rel(got, 300.0 * len - removed) <= VOL_PIN, "{word} dx {dx}: {got}");
        }
    }
}

// ---- T5: the split face ----

#[test]
fn an_edge_word_on_a_split_face_pair_refuses_ambiguous_with_its_count() {
    // SR1331's split face as a document: a 40 x 20 x 4 plate with a groove x in [15, 25] cut 2 deep across its whole
    // width (a slot through the whole depth too would split the BODY, which the document refuses MultipleSolids): the
    // top face is split in two pieces carrying one source, so its edge against the y = 0 side is two edges.
    let slot = format!(
        "{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint a sketch=s1 x=0 y=0\npoint b sketch=s1 x=40 y=0\npoint c sketch=s1 x=40 y=20\npoint d sketch=s1 x=0 y=20\n\
         line l1 sketch=s1 a=a b=b\nline l2 sketch=s1 a=b b=c\nline l3 sketch=s1 a=c b=d\nline l4 sketch=s1 a=d b=a\nextrude plate sketch=s1 outer=l1 dir=[0 0 1] length=4\n\
         sketch s2 o=[0 0 2] z=[0 0 1] x=[1 0 0]\npoint e sketch=s2 x=15 y=-1\npoint f sketch=s2 x=25 y=-1\npoint g sketch=s2 x=25 y=21\npoint h sketch=s2 x=15 y=21\n\
         line m1 sketch=s2 a=e b=f\nline m2 sketch=s2 a=f b=g\nline m3 sketch=s2 a=g b=h\nline m4 sketch=s2 a=h b=e\n\
         extrude slot sketch=s2 outer=m1 dir=[0 0 1] length=6 as=cut into=plate\n\
         fillet f1 on=slot edges=[[edge [operand 0 [extrude cap_end 0 0]] [operand 0 [swept extrude l1]]]] r=1\n"
    );
    let d = canonical(&slot);
    let r = replay(&d, d.tol);
    assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
    let f = &r.failures[0];
    assert_eq!((f.line, f.id.as_str()), (d.line(d.stmts.len() - 1), "f1"));
    let Fault::AmbiguousEdge { name, edges, count, .. } = &f.fault else { panic!("{:?}", f.fault) };
    assert_eq!(*count, 2, "the top front edge is split in two by the slot");
    assert_eq!(name, "edge [operand 0 [extrude cap_end 0 0]] [operand 0 [swept extrude l1]]");
    // The candidates are source words (outer brackets off), the two halves among them, each with its end rings.
    let halves = edges.iter().filter(|e| e.starts_with("edge [operand 0 [extrude cap_end 0 0]] [operand 0 [swept extrude l1]] [vertex")).count();
    assert_eq!(halves, 2, "{edges:?}");
    // The index form fills the count from edges_named.
    let b = solid(&r, "slot");
    let n = b.edges.iter().map(|e| e.name).find(|n| b.edges_named(*n).count() > 1).expect("an index word two edges carry");
    let mut d2 = d.clone();
    *d2.stmts.last_mut().unwrap() = Stmt::Fillet { id: "f1".into(), on: "slot".into(), edges: vec![n], r: 1.0 };
    let r2 = replay(&d2, d2.tol);
    assert!(matches!(&r2.failures[0].fault, Fault::AmbiguousEdge { count, .. } if *count as usize == b.edges_named(n).count()), "{:?}", r2.failures);
}

// ---- T6: replay_with ----

#[test]
fn replay_with_overrides_that_change_the_profile_keep_every_reference_resolved() {
    let d = read(&plate(Some(5.0), &format!("fillet f1 on=e1 edges=[{W12}] r=2\nchamfer c1 on=f1 edges=[[edge [swept extrude l3] [swept extrude l4]]] d1=1 d2=1\n"))).unwrap();
    for (w, h) in [(40.0, 30.0), (55.0, 30.0), (40.0, 45.0), (70.0, 12.0)] {
        let r = replay_with(&d, d.tol, &[("w", w), ("h", h)]).expect("overrides");
        assert!(r.failures.is_empty(), "w={w} h={h}: {:?}", r.failures);
        assert_eq!(word_at(&d, &r, "e1", vertical(w, 0.0)), W12);
        let want = (w * h - 12.5) * 10.0 - (4.0 - PI) * 4.0 * 10.0 / 4.0 - 10.0 * 0.5;
        assert!(rel(vol(solid(&r, "c1")), want) <= VOL_PIN, "w={w} h={h}");
    }
}

// ---- T7: the text ----

#[test]
fn the_words_round_trip_refuse_by_name_and_column_and_diff_sees_through_an_upgrade() {
    // Both forms, a mixed statement and a driven one, byte for byte.
    for tail in [
        format!("fillet f1 on=e1 edges=[{W12}] r=2\n"),
        format!("fillet f1 on=e1 edges=[[extrude sweep 0 1] {W12}] r=(w/20)\n"),
        "chamfer c1 on=e1 edges=[[extrude cap_end 0 0]] d1=1 d2=2\n".to_string(),
    ] {
        canonical(&plate(None, &tail));
    }
    // A non-canonical spelling reads to the canonical word (the face pair sorted).
    let d = read(&plate(None, "fillet f1 on=e1 edges=[[edge   [swept extrude l2] [swept extrude l1]]] r=2\n")).unwrap();
    assert!(write(&d).ends_with(&format!("edges=[{W12}] r=2\n")));
    // Refusals by name and column.
    let refused = |tail: &str| {
        let t = plate(None, tail);
        let r = read(&t).unwrap_err();
        let line = t.lines().nth(r.line as usize - 1).unwrap().to_string();
        (r.what, line[r.col as usize - 1..].chars().take(6).collect::<String>())
    };
    assert_eq!(refused("fillet f1 on=e1 edges=[[edge [swept extrude s1] [swept extrude l2]]] r=2\n"), (What::WrongTarget("s1".into()), "s1] [s".into()));
    assert_eq!(refused("fillet f1 on=e1 edges=[[rim 0 0 0]] r=2\n"), (What::BadValue { key: "edges".into() }, "rim 0 ".into()));
    assert_eq!(refused("fillet f1 on=e1 edges=[[extrude sweep x 1]] r=2\n"), (What::BadNumber, "x 1]] ".into()));
    assert_eq!(refused("fillet f1 on=e1 edges=[[edge [swept extrude l1]]] r=2\n").0, What::BadValue { key: "edges".into() });
    assert_eq!(refused("fillet f1 on=e1 edges=[[edge [swept extrude \"l1\"] [swept extrude l2]]] r=2\n").0, What::BadValue { key: "edges".into() });
    // Diff: an upgrade-only rewrite is no change; another edge is named.
    let old = read(&plate(None, "fillet f1 on=e1 edges=[[extrude cap_end 0 0]] r=2\n")).unwrap();
    let up = upgrade(&old, old.tol);
    assert_ne!(write(&up), write(&old), "the upgrade rewrote the word");
    assert!(diff(&old, &up).is_empty(), "{}", diff(&old, &up).text());
    let moved = read(&write(&up).replace("[edge [extrude cap_end 0 0] [swept extrude l1]]", "[edge [extrude cap_end 0 0] [swept extrude l3]]")).unwrap();
    let t = diff(&old, &moved).text();
    assert_eq!(t, "~ fillet f1 edges: [[extrude cap_end 0 0]] -> [[edge [extrude cap_end 0 0] [swept extrude l3]]]\n");
}

// ---- T8: the other refusals; the text storage under an index shift ----

#[test]
fn a_face_word_refuses_wrong_kind_a_bad_stored_word_refuses_by_name_and_an_index_shift_keeps_the_word() {
    let d = canonical(&plate(None, "fillet f1 on=e1 edges=[[swept extrude l1]] r=2\n"));
    let r = replay(&d, d.tol);
    assert_eq!(r.failures[0].fault, Fault::WrongKind { name: "swept extrude l1".into(), want: RefKind::Edge, got: RefKind::Face });
    let mut bad = d.clone();
    let Some(Stmt::Referenced { edges, .. }) = bad.stmts.last_mut() else { panic!() };
    edges[0] = "[edge [swept extrude l1]".into();
    let r = replay(&bad, bad.tol);
    assert_eq!(r.failures[0].fault, Fault::BadEdgeWord { name: "edge [swept extrude l1".into(), what: "unclosed [" });
    // A statement inserted at the top of a Doc built in code shifts every statement index; the word is text, so it
    // still names l1 / l2 and resolves to the same edge.
    let base = read(&plate(None, &format!("fillet f1 on=e1 edges=[{W12}] r=2\n"))).unwrap();
    let mut shifted = base.clone();
    shifted.stmts.insert(0, Stmt::Param { id: "z".into(), value: 1.0, expr: None });
    shifted.lines.clear();
    let r = replay(&shifted, shifted.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert_eq!(word_at(&shifted, &r, "e1", vertical(40.0, 0.0)), W12);
    // And an applied proposal (intent's one road into the document) keeps it resolved.
    let p = doc_core::Proposal { stmt: "horizontal k1 sketch=s1 line=l1".into(), confidence: 0.9, why: "test".into(), shapes: vec![] };
    let applied = doc_core::apply(&base, &p).expect("applies");
    let r = replay(&applied, applied.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert_eq!(word_at(&applied, &r, "e1", vertical(40.0, 0.0)), W12);
}
