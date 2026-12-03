//! VUGVOLGRADED (SR1336): every unsupported size field refuses by name (never a wrong mesh, never a panic), and the
//! refusal's Display is the text a face shows.

mod common;
use brep_core::{Name, OpKind, Role};
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::f64::consts::TAU;
use std::sync::atomic::{AtomicUsize, Ordering};
use volmesh_core::{Entity, FaceSize, MeshParams, Refusal, SizeField, mesh_sweep_sized};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let now = LIVE.fetch_add(l.size(), Ordering::SeqCst) + l.size();
            PEAK.fetch_max(now, Ordering::SeqCst);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        LIVE.fetch_sub(l.size(), Ordering::SeqCst);
    }
}

#[global_allocator]
static A: Counting = Counting;

fn peak_of<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let base = LIVE.load(Ordering::SeqCst);
    PEAK.store(base, Ordering::SeqCst);
    let r = f();
    (r, PEAK.load(Ordering::SeqCst) - base)
}

fn sized(n: Option<u32>, faces: Vec<FaceSize>, grade: f64) -> SizeField {
    SizeField { per_quarter_turn: n, faces, grade }
}

fn params(h: f64) -> MeshParams {
    MeshParams { h, max_elements: 2_000_000 }
}

#[test]
fn bad_parameters_refuse_by_name() {
    let p = quarter_plate();
    let s = extrude_z(&p, 2.0);
    for n in [0, 1] {
        let r = mesh_sweep_sized(&s, &params(10.0), &sized(Some(n), vec![], 1.3), T);
        assert_eq!(r.unwrap_err(), Refusal::BadParam("per_quarter_turn"), "n {n}");
    }
    for g in [1.0, 0.7, f64::NAN, f64::INFINITY] {
        let r = mesh_sweep_sized(&s, &params(10.0), &sized(Some(4), vec![], g), T);
        assert_eq!(r.unwrap_err(), Refusal::BadParam("grade"), "grade {g}");
    }
    // The grade is checked on a field with no source too (one road).
    assert_eq!(mesh_sweep_sized(&s, &params(10.0), &sized(None, vec![], 1.0), T).unwrap_err(), Refusal::BadParam("grade"));
    let e = Refusal::BadParam("per_quarter_turn");
    println!("{e}");
    assert_eq!(e.to_string(), "BadParam: per_quarter_turn is outside its domain");
}

#[test]
fn a_face_the_body_does_not_carry_refuses_no_such_face() {
    let p = quarter_plate();
    let s = extrude_z(&p, 2.0);
    let missing = Name { op: OpKind::Extrude, role: Role::Side, a: 0, b: 99 };
    let r = mesh_sweep_sized(&s, &params(10.0), &sized(None, vec![FaceSize { name: missing, h: 1.0 }], 1.3), T);
    assert_eq!(r.clone().unwrap_err(), Refusal::NoSuchFace { name: missing });
    let text = r.unwrap_err().to_string();
    println!("{text}");
    assert!(text.contains("NoSuchFace") && text.contains("Side") && text.contains("99"));
    // A full revolve has no cap.
    let w = wall();
    let cap = Name { op: OpKind::Revolve, role: Role::CapEnd, a: 0, b: 0 };
    let r = mesh_sweep_sized(&revolve_y(&w, TAU), &params(8.0), &sized(Some(4), vec![FaceSize { name: cap, h: 1.0 }], 1.3), T);
    assert_eq!(r.unwrap_err(), Refusal::NoSuchFace { name: cap });
    // A name of another operation.
    let other = Name { op: OpKind::Revolve, role: Role::Side, a: 0, b: 1 };
    let r = mesh_sweep_sized(&s, &params(10.0), &sized(None, vec![FaceSize { name: other, h: 1.0 }], 1.3), T);
    assert_eq!(r.unwrap_err(), Refusal::NoSuchFace { name: other });
}

#[test]
fn a_size_at_or_below_tol_lin_refuses() {
    let p = quarter_plate();
    let s = extrude_z(&p, 2.0);
    let hole = Name { op: OpKind::Extrude, role: Role::Side, a: 0, b: 4 };
    let r = mesh_sweep_sized(&s, &params(10.0), &sized(None, vec![FaceSize { name: hole, h: 5e-7 }], 1.3), T);
    assert_eq!(r.unwrap_err(), Refusal::SizeBelowTol { size: 5e-7 });
    let r = mesh_sweep_sized(&s, &params(1e-7), &sized(Some(4), vec![], 1.3), T);
    assert_eq!(r.unwrap_err(), Refusal::SizeBelowTol { size: 1e-7 });
    // per_quarter_turn so large that the r 10 arc's size r (pi / 2) / n falls under tol.lin (1e-6).
    let n = 20_000_000u32;
    let r = mesh_sweep_sized(&s, &params(10.0), &sized(Some(n), vec![], 1.3), T);
    let Err(Refusal::SizeBelowTol { size }) = r else { panic!("{r:?}") };
    assert!((size - 10.0 * std::f64::consts::FRAC_PI_2 / n as f64).abs() < 1e-18);
    println!("{}", Refusal::SizeBelowTol { size });
    // A non-finite face size is a bad parameter.
    let r = mesh_sweep_sized(&s, &params(10.0), &sized(None, vec![FaceSize { name: hole, h: f64::NAN }], 1.3), T);
    assert_eq!(r.unwrap_err(), Refusal::BadParam("face size"));
}

/// A field past max_elements refuses TooLarge naming the count it needs, from the estimate, with a peak of live heap
/// bytes below the budget's worth of element connectivity (budget x size_of [u32; 10]), as SR1329's budget.rs does.
#[test]
fn a_field_past_the_budget_refuses_too_large_before_allocating() {
    let p = quarter_plate();
    let s = extrude_z(&p, 2.0);
    let budget = 100_000u64;
    let per = std::mem::size_of::<[u32; 10]>();
    let (r, peak) = peak_of(|| mesh_sweep_sized(&s, &MeshParams { h: 10.0, max_elements: budget }, &sized(Some(4096), vec![], 1.3), T));
    let Err(Refusal::TooLarge { elements, budget: b }) = r else { panic!("{r:?}") };
    println!("per_quarter_turn 4096: needs {elements} elements against {b}; peak {peak} bytes against {} bytes", budget as usize * per);
    assert_eq!(b, budget);
    assert!(elements > budget);
    assert!(peak < budget as usize * per);
    println!("{}", Refusal::TooLarge { elements, budget: b });
}

/// A thin plate (the 10 x 10 section extruded 0.2) under a coarse field (30, the side face sized 30 too): flat
/// elements refuse Aspect with the element, its worst angle, its centroid and what to change; a finer field (1) meshes.
#[test]
fn a_flat_element_refuses_aspect() {
    let p = bar();
    let s = extrude_z(&p, 0.2);
    let face = |h: f64| vec![FaceSize { name: Name { op: OpKind::Extrude, role: Role::Side, a: 0, b: 0 }, h }];
    let r = mesh_sweep_sized(&s, &params(30.0), &sized(None, face(30.0), 1.3), T);
    let Err(e @ Refusal::Aspect { degrees, centroid, .. }) = r else { panic!("{r:?}") };
    let text = e.to_string();
    println!("{text}");
    assert!(degrees < volmesh_core::MIN_DIHEDRAL_DEG);
    assert!(centroid.z > 0.0 && centroid.z < 0.2 && centroid.x >= 0.0 && centroid.y >= 0.0);
    assert!(text.contains("finer far field") && text.contains("more layers"));
    let ok = mesh_sweep_sized(&s, &params(1.0), &sized(None, face(1.0), 1.3), T).unwrap();
    println!("the finer field: {}", ok.stats());
}

/// A revolve sized only by a face (no per_quarter_turn) keeps the uniform layer rule and its MeshTooCoarse.
#[test]
fn a_revolve_without_the_curvature_rule_keeps_mesh_too_coarse() {
    let w = wall();
    let face = Name { op: OpKind::Revolve, role: Role::Side, a: 0, b: 1 };
    let r = mesh_sweep_sized(&revolve_y(&w, TAU), &params(20.0), &sized(None, vec![FaceSize { name: face, h: 2.0 }], 1.3), T);
    let Err(Refusal::MeshTooCoarse { entity: Entity::Sweep, .. }) = r else { panic!("{r:?}") };
}

/// Many thin revolve layers, refused by name: the stepped shaft (r 10 / 6, its last side ON the axis, no arc, so the
/// 2D mesh is at the far field) at 16 per quarter turn gets 64 or more layers: the tangential edge rho alpha / m is
/// about 0.6 at r 6 under 8 mm in-plane elements, and it shrinks toward zero beside the axis whatever the in-plane
/// size (a far field of 2 still refuses, at r 1.9: measured). Aspect names the first flat element. 8 per quarter turn
/// at far field 8 meshes. Owed: VOLMESH-AXIS-GRADE (an in-plane size source on the axis, h ~ rho alpha / m, so a fine
/// revolve that reaches the axis keeps its elements inside the band).
#[test]
fn thin_revolve_layers_refuse_aspect() {
    let p = shaft();
    let s = revolve_y(&p, TAU);
    for h in [8.0, 2.0] {
        let r = mesh_sweep_sized(&s, &params(h), &sized(Some(16), vec![], 1.3), T);
        let Err(e @ Refusal::Aspect { degrees, centroid, .. }) = r else { panic!("{r:?}") };
        let radius = (centroid.x * centroid.x + centroid.z * centroid.z).sqrt();
        println!("far field {h}: {e} (radius {radius:.3})");
        assert!(degrees < volmesh_core::MIN_DIHEDRAL_DEG);
    }
    assert!(mesh_sweep_sized(&s, &params(8.0), &sized(Some(8), vec![], 1.3), T).is_ok());
}
