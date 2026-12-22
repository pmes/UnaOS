//! VUGPATTERN (LEDGER SR1350): `pattern` repeats a tool into a target through THE boolean, and a reference to an
//! instance survives a change of count. Every volume is a closed form named beside it: a plate l w h less n cylinders
//! pi r^2 h; a stadium slot of straight length s and width 2r has area 2 r s + pi r^2; two discs of radius r at centre
//! distance d < 2r overlap in the lens 2 r^2 acos(d / 2r) - (d / 2) sqrt(4 r^2 - d^2) (the circle-circle intersection
//! area, e.g. Weisstein, "Circle-Circle Intersection", MathWorld, eq. 14 with R = r). The relative error each meets was
//! MEASURED on the first run (printed by `check`) and is pinned in PIN.

mod common;
use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use brep_core::{
    Arc2, Brep, EntityId, Frame, InstanceFault, Layout, NameRefusal, Op, PatternRefusal, Plane, Profile, Ref, Refusal,
    Source, Step, Surface, Tol, Vec2, Vec3, combine, extrude, pattern, properties, tessellate, validate,
};
use common::manifold_chi;
use std::f64::consts::{PI, TAU};
use std::time::Instant;

const T: Tol = Tol::DEFAULT;
/// MEASURED on the first run: every volume below within 5.7e-15 relative of its closed form (the 96-hole plate; the
/// rest 2.6e-15 or less); pinned at the crate's 1e-14.
const PIN: f64 = 1e-14;

fn rel(a: f64, b: f64) -> f64 {
    ((a - b) / b).abs()
}

fn poly(pts: &[(f64, f64)]) -> PLoop {
    let n = pts.len();
    let mut area = 0.0;
    let edges = (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            area += (a.0 * b.1 - b.0 * a.1) / 2.0;
            PEdge::Line { from: Vec2::new(a.0, a.1), to: Vec2::new(b.0, b.1), src: EntityId(i as u32) }
        })
        .collect();
    PLoop { edges, area }
}

fn at_z(z: f64) -> Frame {
    Frame::WORLD.moved(Vec3::new(0.0, 0.0, z))
}

fn plate(l: f64, w: f64, h: f64) -> Brep {
    extrude(&Profile { outer: poly(&[(0.0, 0.0), (l, 0.0), (l, w), (0.0, w)]), holes: Vec::new() }, &at_z(0.0), Vec3::Z, h, T).unwrap()
}

/// The hole tool: an r disc about (cx, cy) swept from z0 by h; its side face's source is `swept extrude 9`.
fn cyl(cx: f64, cy: f64, r: f64, z0: f64, h: f64) -> Brep {
    let arc = Arc2 { centre: Vec2::new(cx, cy), radius: r, start: 0.0, sweep: TAU };
    let p = Profile { outer: PLoop { edges: vec![PEdge::Arc { arc, src: EntityId(9) }], area: PI * r * r }, holes: Vec::new() };
    extrude(&p, &at_z(z0), Vec3::Z, h, T).unwrap()
}

/// A stadium slot: straight length s along x from (x0, y0), half width r, from z0 by h.
fn slot(x0: f64, y0: f64, s: f64, r: f64, z0: f64, h: f64) -> Brep {
    let l = |a: (f64, f64), b: (f64, f64), k: u32| PEdge::Line { from: Vec2::new(a.0, a.1), to: Vec2::new(b.0, b.1), src: EntityId(k) };
    let arc = |c: (f64, f64), start: f64, k: u32| PEdge::Arc { arc: Arc2 { centre: Vec2::new(c.0, c.1), radius: r, start, sweep: PI }, src: EntityId(k) };
    let edges = vec![
        l((x0, y0 - r), (x0 + s, y0 - r), 0),
        arc((x0 + s, y0), -PI / 2.0, 1),
        l((x0 + s, y0 + r), (x0, y0 + r), 2),
        arc((x0, y0), PI / 2.0, 3),
    ];
    let p = Profile { outer: PLoop { edges, area: 2.0 * r * s + PI * r * r }, holes: Vec::new() };
    extrude(&p, &at_z(z0), Vec3::Z, h, T).unwrap()
}

fn circular(n: u32) -> Layout {
    Layout::Circular { axis_o: Vec3::new(50.0, 50.0, 0.0), axis_d: Vec3::Z, step: Step::Full, count: n }
}

fn run(target: &Brep, tool: &Brep, op: Op, layout: &Layout) -> Brep {
    pattern(target, tool, op, layout, 0, T).unwrap_or_else(|e| panic!("pattern: {e:?}")).brep
}

fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: validate {e:?}"));
    let v = properties(b, T).unwrap().volume;
    println!("{what}: V {v} want {want} rel {:e}", rel(v, want));
    assert!(rel(v, want) <= PIN, "{what}: V {v} vs {want}");
    let t = tessellate(b, 0.05, T).unwrap();
    manifold_chi(&t.mesh).unwrap_or_else(|e| panic!("{what}: mesh {e}"));
}

/// The bolt-circle tool: an r 3 hole at (65, 50), radius 15 about (50, 50) (a 30 mm bolt circle), through z -1 .. 11.
fn bolt_tool() -> Brep {
    cyl(65.0, 50.0, 3.0, -1.0, 12.0)
}

fn swept9() -> Source {
    Source::Swept { op: brep_core::OpKind::Extrude, entity: EntityId(9) }
}

/// The source of instance k's hole wall: `[operand 1 [instance k [swept extrude 9]]]` (instance 0 unwrapped).
fn wall(k: u32) -> Source {
    let inner = if k == 0 { swept9() } else { Source::Instance { k, of: Box::new(swept9()) } };
    Source::Operand { k: 1, of: Box::new(inner) }
}

/// The axis point (x, y) of a cylinder face.
fn axis_xy(b: &Brep, f: u32) -> (f64, f64) {
    match b.faces[f as usize].surface {
        Surface::Cylinder { f, .. } => (f.o.x, f.o.y),
        _ => panic!("not a cylinder"),
    }
}

// ---- P-a: the bolt circle ----

#[test]
fn six_then_eight_holes_on_a_bolt_circle_have_the_closed_form_volume_and_a_pattern_of_one_is_the_plain_cut() {
    let p = plate(100.0, 100.0, 10.0);
    for n in [6u32, 8] {
        let b = run(&p, &bolt_tool(), Op::Difference, &circular(n));
        check(&format!("{n} holes"), &b, 100000.0 - n as f64 * PI * 9.0 * 10.0);
        assert_eq!(b.faces.len(), 6 + n as usize, "the plate's six faces and one wall per hole");
        for k in 0..n {
            let a = TAU * k as f64 / n as f64;
            let f = b.resolve_face(&Ref::Face(wall(k))).unwrap_or_else(|e| panic!("instance {k}: {e:?}"));
            let (x, y) = axis_xy(&b, f);
            let (wx, wy) = (50.0 + 15.0 * a.cos(), 50.0 + 15.0 * a.sin());
            assert!((x - wx).hypot(y - wy) <= 1e-12, "instance {k} at ({x}, {y}), want ({wx}, {wy})");
        }
    }
    let one = run(&p, &bolt_tool(), Op::Difference, &circular(1));
    assert_eq!(one, combine(&p, &bolt_tool(), Op::Difference, T).unwrap().0, "a pattern of one is the plain cut, bit for bit");
}

// ---- PATTERN-GRID (SR1630) ----

#[test]
fn a_grid_of_holes_has_the_closed_form_volume_and_each_keeps_its_number_when_either_count_changes() {
    let p = plate(100.0, 100.0, 10.0);
    let tool = cyl(15.0, 20.0, 3.0, -1.0, 12.0);
    let grid = |count, count2| Layout::Grid { dir: Vec3::X, spacing: 18.0, count, dir2: Vec3::Y * 2.0, spacing2: 25.0, count2 };
    for (nx, ny) in [(4u32, 3u32), (2, 3), (4, 2), (1, 3), (5, 1)] {
        let b = run(&p, &tool, Op::Difference, &grid(nx, ny));
        check(&format!("{nx} x {ny}"), &b, 100000.0 - (nx * ny) as f64 * PI * 90.0);
        for j in 0..4u32 {
            for i in 0..5u32 {
                let f = b.resolve_face(&Ref::Face(wall(1000 * j + i)));
                if i < nx && j < ny {
                    let (x, y) = axis_xy(&b, f.unwrap());
                    assert!((x - 15.0 - 18.0 * i as f64).hypot(y - 20.0 - 25.0 * j as f64) <= 1e-12, "column {i} row {j} of {nx} x {ny}");
                } else {
                    assert_eq!(f, Err(NameRefusal::SourceGone { src: wall(1000 * j + i) }));
                }
            }
        }
    }
    // One row is the plain linear pattern, bit for bit.
    assert_eq!(run(&p, &tool, Op::Difference, &grid(5, 1)), run(&p, &tool, Op::Difference, &Layout::Linear { dir: Vec3::X, spacing: 18.0, count: 5 }));
    // The hole that misses the plate is named by its row and column.
    match pattern(&p, &tool, Op::Difference, &grid(2, 6), 0, T) {
        Err(PatternRefusal::Instance { k: 4000, .. }) => {}
        r => panic!("row 4 runs off the plate: {:?}", r.map(|_| ())),
    }
    for (spacing2, dir2) in [(0.0, Vec3::Y), (f64::NAN, Vec3::Y), (5.0, Vec3::ZERO)] {
        let l = Layout::Grid { dir: Vec3::X, spacing: 18.0, count: 2, dir2, spacing2, count2: 2 };
        assert!(matches!(pattern(&p, &tool, Op::Difference, &l, 0, T), Err(PatternRefusal::Layout(_))), "{spacing2} {dir2:?}");
    }
    assert!(matches!(pattern(&p, &tool, Op::Difference, &grid(1000, 1), 0, T), Err(PatternRefusal::Layout(_))), "a row holds under 1000");
}

// ---- P-b: a row of slots ----

#[test]
fn a_row_of_five_slots_has_the_closed_form_volume() {
    let p = plate(100.0, 100.0, 10.0);
    // Each slot spans 8 + 2 x 3 = 14 mm in x; 18 apart they stay 4 mm clear (x 7 .. 21, 25 .. 39, ..., 79 .. 93).
    let layout = Layout::Linear { dir: Vec3::X, spacing: 18.0, count: 5 };
    let b = run(&p, &slot(10.0, 50.0, 8.0, 3.0, -1.0, 12.0), Op::Difference, &layout);
    check("five slots", &b, 100000.0 - 5.0 * (2.0 * 3.0 * 8.0 + PI * 9.0) * 10.0);
}

// ---- P-c: instances that touch and overlap (condition 1: today's refusals pinned so the day they build they flip) ----

fn lens(r: f64, d: f64) -> f64 {
    2.0 * r * r * (d / (2.0 * r)).acos() - d / 2.0 * (4.0 * r * r - d * d).sqrt()
}

#[test]
fn touching_instances_refuse_tangent_faces_by_instance_and_overlapping_ones_merge_or_refuse_by_name() {
    let p = plate(100.0, 100.0, 10.0);
    let row = |d: f64| Layout::Linear { dir: Vec3::X, spacing: d, count: 2 };
    let tangent = |e: Result<_, PatternRefusal>| {
        matches!(e, Err(PatternRefusal::Instance { k: 1, why: InstanceFault::Boolean(Refusal::Contact { what: "tangent faces", .. }) }))
    };
    // TODAY: two r 3 holes 6 apart (spacing = diameter) touch along a line; the boolean refuses tangency by name.
    assert!(tangent(pattern(&p, &cyl(40.0, 50.0, 3.0, -1.0, 12.0), Op::Difference, &row(6.0), 0, T)), "touching holes");
    assert!(tangent(pattern(&p, &cyl(40.0, 50.0, 3.0, 0.0, 10.0), Op::Difference, &row(6.0), 0, T)), "touching flush holes");
    assert!(tangent(pattern(&p, &cyl(40.0, 50.0, 3.0, 10.0, 5.0), Op::Union, &row(6.0), 0, T)), "touching bosses");
    // Overlapping THROUGH cutters (longer than the plate): refused "partial cut across a curved face" until CUT-CURVED
    // (SR1559) cut the first hole's wall part way; they flip to the same closed form as the flush holes below.
    let b = run(&p, &cyl(40.0, 50.0, 3.0, -1.0, 12.0), Op::Difference, &row(4.0));
    check("overlapping through holes", &b, 100000.0 - (2.0 * PI * 9.0 - lens(3.0, 4.0)) * 10.0);
    // Overlapping FLUSH cutters (z 0 .. 10) and overlapping bosses merge: the union of two discs is 2 pi r^2 - lens.
    let b = run(&p, &cyl(40.0, 50.0, 3.0, 0.0, 10.0), Op::Difference, &row(4.0));
    check("overlapping flush holes", &b, 100000.0 - (2.0 * PI * 9.0 - lens(3.0, 4.0)) * 10.0);
    let b = run(&p, &cyl(40.0, 50.0, 3.0, 10.0, 5.0), Op::Union, &row(4.0));
    check("overlapping bosses", &b, 100000.0 + (2.0 * PI * 9.0 - lens(3.0, 4.0)) * 5.0);
}

// ---- P-d: an instance that misses, splits or empties; the layout refusals ----

#[test]
fn an_instance_that_misses_splits_or_empties_refuses_with_its_index() {
    let p = plate(100.0, 100.0, 10.0);
    // A row of holes 30 apart from x = 20: instance 3 is at x = 110, off the plate.
    let off = pattern(&p, &cyl(20.0, 50.0, 3.0, -1.0, 12.0), Op::Difference, &Layout::Linear { dir: Vec3::X, spacing: 30.0, count: 4 }, 0, T);
    assert_eq!(off, Err(PatternRefusal::Instance { k: 3, why: InstanceFault::Missed }));
    // A boss inside a taller body changes nothing either.
    let tall = plate(100.0, 100.0, 30.0);
    let inside = pattern(&tall, &cyl(20.0, 50.0, 3.0, 5.0, 5.0), Op::Union, &Layout::Linear { dir: Vec3::X, spacing: 30.0, count: 2 }, 0, T);
    assert_eq!(inside, Err(PatternRefusal::Instance { k: 0, why: InstanceFault::Missed }));
    // Bars across the plate's width (y -1 .. 101): the second cut, 40 further along x, halves the plate.
    let bar = extrude(&Profile { outer: poly(&[(10.0, -1.0), (20.0, -1.0), (20.0, 101.0), (10.0, 101.0)]), holes: Vec::new() }, &at_z(-1.0), Vec3::Z, 12.0, T).unwrap();
    let split = pattern(&p, &bar, Op::Difference, &Layout::Linear { dir: Vec3::X, spacing: 40.0, count: 2 }, 0, T);
    assert_eq!(split, Err(PatternRefusal::Instance { k: 0, why: InstanceFault::Split { solids: 2 } }));
    // A common with a second instance outside the plate: nothing is left.
    let empty = pattern(&p, &cyl(90.0, 50.0, 3.0, -1.0, 12.0), Op::Intersection, &Layout::Linear { dir: Vec3::X, spacing: 30.0, count: 2 }, 0, T);
    assert_eq!(empty, Err(PatternRefusal::Instance { k: 1, why: InstanceFault::Empty }));
    // The layout's own refusals.
    let tool = bolt_tool();
    let layout = |l: Layout| pattern(&p, &tool, Op::Difference, &l, 0, T);
    assert_eq!(layout(circular(0)), Err(PatternRefusal::Layout(Refusal::BadParam("pattern count 0"))));
    assert!(matches!(layout(Layout::Linear { dir: Vec3::ZERO, spacing: 5.0, count: 2 }), Err(PatternRefusal::Layout(Refusal::Degenerate(_)))));
    assert_eq!(layout(Layout::Linear { dir: Vec3::X, spacing: 0.0, count: 2 }), Err(PatternRefusal::Layout(Refusal::BadParam("pattern spacing"))));
    let ang = |a: f64, n: u32| layout(Layout::Circular { axis_o: Vec3::new(50.0, 50.0, 0.0), axis_d: Vec3::Z, step: Step::Angle(a), count: n });
    assert_eq!(ang(0.0, 2), Err(PatternRefusal::Layout(Refusal::BadParam("pattern angle"))));
    // 60 degrees between instances: six fit (300 degrees); a seventh would sit on the first. The refusal names six.
    assert_eq!(ang(PI / 3.0, 7), Err(PatternRefusal::FullTurn { max: 6 }));
    // 0.5 rad: 12 steps are 6.0 rad < TAU, 13 steps 6.5 > TAU, so 13 instances fit and 14 refuse naming 13.
    assert_eq!(ang(0.5, 14), Err(PatternRefusal::FullTurn { max: 13 }));
    assert!(matches!(layout(Layout::Circular { axis_o: Vec3::new(50.0, 50.0, 0.0), axis_d: Vec3::ZERO, step: Step::Full, count: 2 }), Err(PatternRefusal::Layout(Refusal::Degenerate(_)))));
}

// ---- P-e: bosses joined ----

#[test]
fn a_bolt_circle_of_bosses_joined_has_the_closed_form_volume() {
    let p = plate(100.0, 100.0, 10.0);
    let b = run(&p, &cyl(65.0, 50.0, 3.0, 10.0, 5.0), Op::Union, &circular(6));
    check("six bosses", &b, 100000.0 + 6.0 * PI * 9.0 * 5.0);
}

// ---- P-f: names through a change of count (condition 2) ----

#[test]
fn a_reference_to_an_instance_survives_the_count_going_up_and_down_and_the_angle_changing() {
    let p = plate(100.0, 100.0, 10.0);
    let refs: Vec<(u32, Ref)> = {
        let b6 = run(&p, &bolt_tool(), Op::Difference, &circular(6));
        [0u32, 2, 5]
            .iter()
            .map(|&k| {
                let f = b6.resolve_face(&Ref::Face(wall(k))).unwrap();
                (k, b6.face_ref(f).unwrap())
            })
            .collect()
    };
    for (_, r) in &refs {
        assert!(matches!(r, Ref::Face(_)), "minted as a source reference");
    }
    let top = |b: &Brep| b.faces.iter().position(|f| matches!(f.surface, Surface::Plane { f } if f.o.z == 10.0)).unwrap() as u32;
    let b6 = run(&p, &bolt_tool(), Op::Difference, &circular(6));
    let top_ref = b6.face_ref(top(&b6)).unwrap();
    for n in [6u32, 8, 4, 6] {
        let b = run(&p, &bolt_tool(), Op::Difference, &circular(n));
        assert_eq!(b.resolve_face(&top_ref), Ok(top(&b)), "the plate's top at count {n}");
        for (k, r) in &refs {
            match b.resolve_face(r) {
                Ok(f) => {
                    // The same instance index, at its place for THIS count (TAU k / n about the circle's centre).
                    let a = TAU * *k as f64 / n as f64;
                    let (x, y) = axis_xy(&b, f);
                    assert!((x - 50.0 - 15.0 * a.cos()).hypot(y - 50.0 - 15.0 * a.sin()) <= 1e-12, "count {n}: instance {k}");
                    assert!(*k < n);
                }
                Err(e) => {
                    assert!(*k >= n, "count {n}: instance {k} must resolve");
                    assert_eq!(e, NameRefusal::SourceGone { src: wall(*k) }, "count {n}: instance {k} is gone and named");
                }
            }
        }
    }
    // The count fixed at 6, the step changed from a full turn (60 degrees) to 40 degrees: instance 2 is still instance
    // 2 and its reference still resolves, but the hole has MOVED to 80 degrees: that is what the person asked for.
    let b = run(&p, &bolt_tool(), Op::Difference, &Layout::Circular { axis_o: Vec3::new(50.0, 50.0, 0.0), axis_d: Vec3::Z, step: Step::Angle(40f64.to_radians()), count: 6 });
    let f = b.resolve_face(&refs[1].1).unwrap();
    let (x, y) = axis_xy(&b, f);
    let a = 80f64.to_radians();
    assert!((x - 50.0 - 15.0 * a.cos()).hypot(y - 50.0 - 15.0 * a.sin()) <= 1e-12, "instance 2 at 80 degrees");
}

// ---- P-g: the mirror-join of a half bracket (condition 3: and a half hole on the seam) ----

/// The half bracket: an L (base x 0 .. 40, z 0 .. 5; upright x 35 .. 40, z 5 .. 25) in the xz plane, swept 30 along y.
fn half_bracket() -> Brep {
    let frame = Frame::new(Vec3::ZERO, Vec3::new(0.0, -1.0, 0.0), Vec3::X).unwrap();
    let l = poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 25.0), (35.0, 25.0), (35.0, 5.0), (0.0, 5.0)]);
    extrude(&Profile { outer: l, holes: Vec::new() }, &frame, Vec3::Y, 30.0, T).unwrap()
}

fn on_seam(b: &Brep) -> usize {
    b.faces.iter().filter(|f| matches!(f.surface, Surface::Plane { f } if f.z.x.abs() == 1.0 && f.o.x.abs() <= 1e-12)).count()
}

#[test]
fn a_half_bracket_joined_with_its_mirror_has_no_seam_face_and_twice_the_volume() {
    let seam = Plane { normal: Vec3::X, d: 0.0 };
    let half = combine(&half_bracket(), &cyl(20.0, 15.0, 3.0, -1.0, 7.0), Op::Difference, T).unwrap().0;
    let hv = 300.0 * 30.0 - PI * 9.0 * 5.0;
    check("half bracket", &half, hv);
    assert_eq!(on_seam(&half), 1, "the half has its face on x = 0");
    let (whole, reg) = combine(&half, &half.mirrored(&seam).unwrap(), Op::Union, T).unwrap();
    println!("whole: {} faces, regularised {reg:?}", whole.faces.len());
    check("whole bracket", &whole, 2.0 * hv);
    assert_eq!(on_seam(&whole), 0, "no seam face");
    // The U profile's 8 sides and 2 caps, and the two hole walls: 12 faces.
    assert_eq!(whole.faces.len(), 12);
    let hole = Source::Operand { k: 1, of: Box::new(swept9()) };
    let a = Source::Operand { k: 0, of: Box::new(hole.clone()) };
    let b = Source::Operand { k: 1, of: Box::new(Source::Mirror { of: Box::new(hole) }) };
    let (fa, fb) = (whole.resolve_face(&Ref::Face(a)).unwrap(), whole.resolve_face(&Ref::Face(b)).unwrap());
    assert_ne!(fa, fb);
    assert_eq!((axis_xy(&whole, fa), axis_xy(&whole, fb)), ((20.0, 15.0), (-20.0, 15.0)), "the hole and its mirror");
}

/// A FLUSH hole (z 0 .. 5) centred ON the seam (0, 15): the half carries a half hole (a cylinder face of u-range pi).
/// MEASURED on the first run: the join REFUSES Contact "partial overlap of coincident cylinder faces". The two half
/// walls are co-cylinder pieces adjacent across a LINE (u-adjacent): the row of SR1348's not-merged table (bool.rs
/// module doc) "co-cylinder pieces adjacent across a LINE (u-adjacent); today refused upstream ... owed
/// VUG-BREP-MERGE-UCYL". Pinned here so the day it builds this test flips: the whole then has one hole on the seam,
/// V = 2 (9000 - 45 pi / 2), and its wall one cylinder face only if the seams allow (VUG-BREP-MERGE-SEAMS).
#[test]
fn a_half_hole_on_the_seam_joined_with_its_mirror_is_pinned() {
    let seam = Plane { normal: Vec3::X, d: 0.0 };
    let half = combine(&half_bracket(), &cyl(0.0, 15.0, 3.0, 0.0, 5.0), Op::Difference, T).unwrap().0;
    let hv = 300.0 * 30.0 - PI * 9.0 * 5.0 / 2.0;
    check("half bracket, half hole", &half, hv);
    let got = combine(&half, &half.mirrored(&seam).unwrap(), Op::Union, T);
    assert!(
        matches!(got, Err(Refusal::Contact { what: "partial overlap of coincident cylinder faces", .. })),
        "pinned (VUG-BREP-MERGE-UCYL): {got:?}"
    );
}

// ---- P-h: the cost ----

#[test]
fn the_cost_of_6_24_and_96_holes_is_printed() {
    // 200 x 200 x 10, r 2 holes on a radius-80 circle about (100, 100) (the probe at the cut, P1 of the design).
    let p = plate(200.0, 200.0, 10.0);
    let tool = cyl(180.0, 100.0, 2.0, -1.0, 12.0);
    for n in [6u32, 24, 96] {
        let t0 = Instant::now();
        let b = run(&p, &tool, Op::Difference, &Layout::Circular { axis_o: Vec3::new(100.0, 100.0, 0.0), axis_d: Vec3::Z, step: Step::Full, count: n });
        let wall = t0.elapsed().as_secs_f64();
        let v = properties(&b, T).unwrap().volume;
        let want = 400000.0 - n as f64 * PI * 4.0 * 10.0;
        println!("TIMING {n} holes: {wall:.3} s, V rel {:e}", rel(v, want));
        assert!(rel(v, want) <= PIN);
    }
}

// ---- the word forms (src/names.rs) ----

/// `[instance k s]` and `[mirror s]` written and read back by brep_core's one grammar; an instance word with k = 0
/// refuses (instance 0 carries no wrapper), a non-decimal k refuses as a bad number, a mirror with two items refuses
/// its arity; the words of every face of a 6-hole pattern and of a mirrored body round-trip.
#[test]
fn the_instance_and_mirror_words_round_trip_and_refuse_by_name() {
    let r = Ref::Face(wall(2));
    assert_eq!(r.to_word(), "[operand 1 [instance 2 [swept extrude 9]]]");
    assert_eq!(Ref::from_word(&r.to_word()), Ok(r));
    let m = Ref::Face(Source::Mirror { of: Box::new(wall(0)) });
    assert_eq!(m.to_word(), "[mirror [operand 1 [swept extrude 9]]]");
    assert_eq!(Ref::from_word(&m.to_word()), Ok(m));
    let bad = |w: &str| Ref::from_word(w).unwrap_err().what;
    assert_eq!(bad("[instance 0 [swept extrude 9]]"), "instance index");
    assert_eq!(bad("[instance x [swept extrude 9]]"), "bad number");
    assert_eq!(bad("[mirror [swept extrude 9] [swept extrude 9]]"), "arity");
    let b = run(&plate(100.0, 100.0, 10.0), &bolt_tool(), Op::Difference, &circular(6));
    let mb = b.mirrored(&Plane { normal: Vec3::Y, d: 0.0 }).unwrap();
    for body in [&b, &mb] {
        for e in 0..body.edges.len() as u32 {
            let r = body.edge_ref(e).unwrap();
            assert_eq!(Ref::from_word(&r.to_word()), Ok(r.clone()));
            assert_eq!(body.resolve_edge(&r), Ok(e));
        }
    }
}
