//! SHELL (LEDGER SR1552): `shell` against closed forms. Each body's INSIDE solid is written by hand (prisms, and Pappus
//! for a chain fillet) and the shell's volume must be the body's minus it to rounding; every result validates with
//! genus 0 and 2 F - 1 faces. Then each refusal by name, and the names: every outside face's word before the shell
//! names the same face after it, an inside face's word is `[inner ..]`, an index word names the outside face.

mod common;
use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use brep_core::{Arc2, Brep, EntityId, Frame, Id, Profile, Ref, Refusal, Surface, Tol, Vec2, Vec3};
use std::f64::consts::{FRAC_PI_2, PI};

const T: Tol = Tol::DEFAULT;

fn rounded(x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> PLoop {
    let c = [(x1 - r, y0 + r), (x1 - r, y1 - r), (x0 + r, y1 - r), (x0 + r, y0 + r)];
    let s = [(x0 + r, y0), (x1, y0 + r), (x1 - r, y1), (x0, y1 - r)];
    let e = [(x1 - r, y0), (x1, y1 - r), (x0 + r, y1), (x0, y0 + r)];
    let mut edges = Vec::new();
    for k in 0..4 {
        edges.push(PEdge::Line { from: Vec2::new(s[k].0, s[k].1), to: Vec2::new(e[k].0, e[k].1), src: EntityId(2 * k as u32) });
        let start = -FRAC_PI_2 + FRAC_PI_2 * k as f64;
        edges.push(PEdge::Arc { arc: Arc2 { centre: Vec2::new(c[k].0, c[k].1), radius: r, start, sweep: FRAC_PI_2 }, src: EntityId(2 * k as u32 + 1) });
    }
    PLoop { edges, area: (x1 - x0) * (y1 - y0) - (4.0 - PI) * r * r }
}

fn poly(p: &[(f64, f64)], base: u32) -> PLoop {
    let n = p.len();
    let edges = (0..n).map(|i| PEdge::Line { from: Vec2::new(p[i].0, p[i].1), to: Vec2::new(p[(i + 1) % n].0, p[(i + 1) % n].1), src: EntityId(base + i as u32) }).collect();
    let mut a = 0.0;
    for i in 0..n {
        a += 0.5 * (p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1);
    }
    PLoop { edges, area: a }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> PLoop {
    poly(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], 10)
}

fn circle(cx: f64, cy: f64, r: f64) -> PLoop {
    PLoop { edges: vec![PEdge::Arc { arc: Arc2 { centre: Vec2::new(cx, cy), radius: r, start: 0.0, sweep: 2.0 * PI }, src: EntityId(20) }], area: PI * r * r }
}

fn prism(l: PLoop, z0: f64, z1: f64) -> Brep {
    let f = Frame::new(Vec3::new(0.0, 0.0, z0), Vec3::Z, Vec3::X).unwrap();
    brep_core::extrude(&Profile { outer: l, holes: vec![] }, &f, Vec3::Z, z1 - z0, T).unwrap()
}

/// The area of a rounded rectangle w x d with corner radius r.
fn a_rr(w: f64, d: f64, r: f64) -> f64 {
    w * d - (4.0 - PI) * r * r
}

/// The planar face at height `z` whose outward normal is `+Z` (up) or `-Z`.
fn flat(b: &Brep, z: f64, up: bool) -> Id {
    let hit: Vec<Id> = b
        .faces
        .iter()
        .filter(|f| match f.surface {
            Surface::Plane { f: pf } => {
                let n = pf.z * if f.reversed { -1.0 } else { 1.0 };
                (pf.o.z - z).abs() < 1e-9 && (n.z - if up { 1.0 } else { -1.0 }).abs() < 1e-12
            }
            _ => false,
        })
        .map(|f| f.id)
        .collect();
    assert_eq!(hit.len(), 1, "one flat face at z {z}");
    hit[0]
}

fn check(name: &str, b: &Brep, open: Id, t: f64, inner: f64) -> Brep {
    let v0 = brep_core::properties(b, T).unwrap().volume;
    let s = brep_core::shell(b, open, t, T).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let rep = brep_core::validate(&s, T).unwrap();
    let v = brep_core::properties(&s, T).unwrap().volume;
    let want = v0 - inner;
    let rel = ((v - want) / want).abs();
    println!("{name}: body {v0:.9} mm3, inside {inner:.9}, shell {v:.9} (closed form {want:.9}, rel {rel:.1e}), faces {} -> {}, genus {:?}", b.faces.len(), rep.faces, rep.genus);
    assert!(rel <= 1e-12, "{name}: {v} against {want}");
    assert_eq!(rep.genus, vec![0], "{name}: genus");
    assert_eq!(rep.faces, 2 * b.faces.len() - 1, "{name}: faces");
    s
}

#[test]
fn a_shell_is_the_body_minus_its_inside_by_closed_form() {
    let bx = prism(rect(0.0, 0.0, 40.0, 30.0), 0.0, 20.0);
    check("box 40x30x20 t 2, top open", &bx, flat(&bx, 20.0, true), 2.0, 36.0 * 26.0 * 18.0);

    let rb = prism(rounded(0.0, 0.0, 80.0, 50.0, 5.0), 0.0, 30.0);
    check("rounded box 80x50x30 R 5 t 2, top open", &rb, flat(&rb, 30.0, true), 2.0, a_rr(76.0, 46.0, 3.0) * 28.0);

    let cy = prism(circle(0.0, 0.0, 10.0), 0.0, 20.0);
    check("cylinder r 10 h 20 t 2, top open", &cy, flat(&cy, 20.0, true), 2.0, PI * 64.0 * 18.0);

    let pk = brep_core::difference(&bx, &prism(circle(20.0, 15.0, 5.0), 15.0, 21.0), T).unwrap();
    check("box with a round pocket r 5 depth 5 t 2, bottom open", &pk, flat(&pk, 0.0, false), 2.0, 36.0 * 26.0 * 18.0 - PI * 49.0 * 5.0);

    let bo = brep_core::union(&bx, &prism(circle(20.0, 15.0, 5.0), 20.0, 30.0), T).unwrap();
    check("box with a boss r 5 h 10 t 2, bottom open", &bo, flat(&bo, 0.0, false), 2.0, 36.0 * 26.0 * 18.0 + PI * 9.0 * 10.0);

    // SR1524's rounded block, its base chain filleted r 2, shelled t 1: the inside is the rounded block (1, 1)-(39, 29)
    // R 4 from z 1 to 10 with its base chain filleted r 1 (Pappus: the spandrel's area times its centroid's path).
    let blk = prism(rounded(0.0, 0.0, 40.0, 30.0, 5.0), 0.0, 10.0);
    let chain: Vec<Id> = blk.edges.iter().filter(|e| blk.vertices[e.v[0] as usize].p.z == 0.0 && blk.vertices[e.v[1] as usize].p.z == 0.0).map(|e| e.id).collect();
    assert_eq!(chain.len(), 8);
    let fb = brep_core::fillet(&blk, &chain, 2.0, T).unwrap();
    let (rf, rr) = (1.0, 4.0);
    let (a, d) = (rf * rf * (1.0 - PI / 4.0), rf * (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI)));
    let inner = a_rr(38.0, 28.0, rr) * 9.0 - a * (100.0 + 2.0 * PI * (rr - d));
    check("SR1524 rounded block, base chain r 2, t 1, top open", &fb, flat(&fb, 10.0, true), 1.0, inner);
}

#[test]
fn what_a_shell_cannot_make_is_refused_by_name() {
    let rb = prism(rounded(0.0, 0.0, 80.0, 50.0, 5.0), 0.0, 30.0);
    let r = brep_core::shell(&rb, flat(&rb, 30.0, true), 5.0, T);
    println!("R 5 box, t 5: {r:?}");
    assert!(matches!(r, Err(Refusal::ShellBlend { r, t, .. }) if r == 5.0 && t == 5.0));

    // A 3 mm rib on a plate, t 2: its two sides are parallel planes 3 mm apart (exact).
    let rib = brep_core::union(&prism(rect(0.0, 0.0, 40.0, 30.0), 0.0, 5.0), &prism(rect(18.5, 0.0, 21.5, 30.0), 5.0, 15.0), T).unwrap();
    let r = brep_core::shell(&rib, flat(&rib, 0.0, false), 2.0, T);
    println!("3 mm rib, t 2: {r:?}");
    assert!(matches!(r, Err(Refusal::ShellNarrow { wall, .. }) if (wall - 3.0).abs() < 1e-12), "exact: the wall is 3");

    // A ridge whose sloped sides meet a 1 mm top, t 2: no parallel pair, the top's inside edge collapses.
    let ridge = brep_core::union(&prism(rect(0.0, 0.0, 40.0, 30.0), 0.0, 5.0), &{
        // The sketch frame with normal +Y has y = -Z: the ridge's section is drawn at y = -z.
        let f = Frame::new(Vec3::new(0.0, 0.0, 0.0), Vec3::Y, Vec3::X).unwrap();
        brep_core::extrude(&Profile { outer: poly(&[(14.0, -5.0), (19.5, -10.0), (20.5, -10.0), (26.0, -5.0)], 30), holes: vec![] }, &f, Vec3::Y, 30.0, T).unwrap()
    }, T);
    if let Ok(ridge) = ridge {
        let r = brep_core::shell(&ridge, flat(&ridge, 0.0, false), 2.0, T);
        println!("ridge with a 1 mm top, t 2: {r:?}");
        assert!(matches!(r, Err(Refusal::ShellCollapse { .. })));
    }

    // A round pocket 3 mm from an outside wall, t 2: a cylinder beside a plane, no closed form: the sampled check.
    let near = brep_core::difference(&prism(rect(0.0, 0.0, 40.0, 30.0), 0.0, 20.0), &prism(circle(8.0, 15.0, 5.0), 10.0, 21.0), T).unwrap();
    let r = brep_core::shell(&near, flat(&near, 0.0, false), 2.0, T);
    println!("pocket 3 mm from the wall, t 2: {r:?}");
    match r {
        Err(Refusal::ShellNarrow { wall, t, .. }) => assert!(wall < 2.0 * t && wall > 3.0 - 0.25 - 1e-9, "the sampled wall {wall} is the 3 mm wall within the chord"),
        other => panic!("sampled narrow: {other:?}"),
    }

    let cy = prism(circle(0.0, 0.0, 10.0), 0.0, 20.0);
    let side = cy.faces.iter().find(|f| matches!(f.surface, Surface::Cylinder { .. })).unwrap().id;
    assert!(matches!(brep_core::shell(&cy, side, 2.0, T), Err(Refusal::ShellOpen { why: "not planar", .. })));

    let holed = brep_core::difference(&prism(rect(0.0, 0.0, 40.0, 30.0), 0.0, 20.0), &prism(circle(20.0, 15.0, 3.0), -1.0, 21.0), T).unwrap();
    assert!(matches!(brep_core::shell(&holed, flat(&holed, 20.0, true), 2.0, T), Err(Refusal::ShellOpen { why: "has a hole", .. })));

    // A hemisphere on its flat base: the sphere face.
    let half = {
        let l = PLoop {
            edges: vec![
                PEdge::Line { from: Vec2::new(0.0, 0.0), to: Vec2::new(10.0, 0.0), src: EntityId(1) },
                PEdge::Arc { arc: Arc2 { centre: Vec2::new(0.0, 0.0), radius: 10.0, start: 0.0, sweep: FRAC_PI_2 }, src: EntityId(2) },
                PEdge::Line { from: Vec2::new(0.0, 10.0), to: Vec2::new(0.0, 0.0), src: EntityId(3) },
            ],
            area: 25.0 * PI,
        };
        brep_core::revolve(&Profile { outer: l, holes: vec![] }, &Frame::new(Vec3::ZERO, Vec3::Y, Vec3::X).unwrap(), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), 2.0 * PI, T).unwrap()
    };
    let base = half.faces.iter().find(|f| matches!(f.surface, Surface::Plane { .. })).unwrap().id;
    let r = brep_core::shell(&half, base, 2.0, T);
    println!("hemisphere: {r:?}");
    assert!(matches!(r, Err(Refusal::ShellFace { kind: brep_core::SurfaceKind::Sphere, .. })));

    assert!(matches!(brep_core::shell(&rb, Id(999_999), 2.0, T), Err(Refusal::ShellOpen { why: "not a face of the body", .. })));
    assert!(matches!(brep_core::shell(&rb, flat(&rb, 30.0, true), 0.0, T), Err(Refusal::BadParam("shell t"))));
}

#[test]
fn the_words_say_what_to_do() {
    let w = |id: Id| format!("face {}", id.0);
    let at = Vec3::new(1.0, 2.0, 3.0);
    let cases = [
        (Refusal::ShellBlend { face: Id(7), r: 5.0, t: 5.0 }, "the rounded face [face 7] has radius 5.000 mm; a 5.000 mm wall leaves nothing inside it: use a wall under 5.000 mm"),
        (Refusal::ShellNarrow { a: Id(3), b: Id(4), wall: 3.0, t: 2.0, at }, "the wall between [face 3] and [face 4] is 3.000 mm thick at (1.000, 2.000, 3.000); a 2.000 mm shell needs more than 4.000 mm there: use a wall under 1.500 mm or thicken it"),
        (Refusal::ShellOpen { face: Id(2), why: "not planar" }, "the face [face 2] cannot be the open face: it is not flat; open a flat face"),
    ];
    for (r, want) in cases {
        assert_eq!(brep_core::shell_words(&r, &w).as_deref(), Some(want));
    }
    assert_eq!(brep_core::shell_words(&Refusal::Undecidable, &w), None);
}

#[test]
fn every_outside_face_keeps_its_word_and_the_inside_faces_say_inner() {
    let rb = prism(rounded(0.0, 0.0, 80.0, 50.0, 5.0), 0.0, 30.0);
    let s = brep_core::shell(&rb, flat(&rb, 30.0, true), 2.0, T).unwrap();
    for (i, f) in rb.faces.iter().enumerate() {
        let r = rb.face_ref(i as u32).unwrap();
        let k = s.resolve_face(&r).unwrap_or_else(|e| panic!("{}: {e:?}", r.to_word()));
        assert_eq!(s.faces[k as usize].src, f.src, "{} names the same face after the shell", r.to_word());
        assert_eq!(k as usize, i, "at its own slot");
    }
    let mut inner = 0;
    for i in rb.faces.len()..s.faces.len() {
        let w = s.face_ref(i as u32).unwrap().to_word();
        assert!(w.starts_with("[inner "), "{w}");
        assert_eq!(s.resolve_face(&Ref::from_word(&w).unwrap()), Ok(i as u32));
        inner += 1;
    }
    assert_eq!(inner, rb.faces.len() - 1);
    // An index word names the outside face, never its inside copy.
    let bot = rb.faces.iter().position(|f| f.id == flat(&rb, 0.0, false)).unwrap();
    assert_eq!(s.resolve_face(&Ref::Name(rb.faces[bot].name)), Ok(bot as u32));
}
