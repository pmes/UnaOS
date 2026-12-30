// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! EXPORT (LEDGER SR1523): a part leaves as STEP or binary STL, bytes only, against what each format must hold:
//! - the three SR1520 parts (the L bracket with two holes and a fillet, the enclosure with its lip, the stepped shaft
//!   with its chamfer and shoulder fillet; docs/dev/evidence/wave36-seat/vugnext/sr1520-measure/), each through doc_core's
//!   replay: STEP written then read by step_core gives back one solid with the same volume to the last bit; the STL
//!   read back by mesh_core and welded is closed (no boundary loop, no collapsed triangle) with Euler characteristic
//!   2 - 2 genus (the bracket's two holes: -2), its volume within the chord's bound of the solid's;
//! - every refusal by name: another extension, no body, nothing selected among several, an open body;
//! - the kernel face's call: every function takes and returns only core / alloc / CAD-core types (bound to fn pointers
//!   here; the crate builds `--no-default-features`, sr1523 evidence).

use brep_core::{Brep, Tol};
use vugface_core::export::{Exported, Format, Refusal, chosen, export, format_of};
use vugface_core::extrude::Body;

const T: Tol = Tol::DEFAULT;

fn part(text: &str) -> Brep {
    let doc = doc_core::read(text).unwrap();
    let r = doc_core::replay(&doc, T);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert_eq!(r.bodies.len(), 1);
    r.bodies[0].brep.clone()
}

/// (name, document, genus).
fn parts() -> Vec<(&'static str, Brep, i64)> {
    vec![
        ("L bracket", part(include_str!("../../../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure/bracket-full.vug")), 2),
        ("enclosure", part(include_str!("../../../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure/encl-lip.vug")), 0),
        ("stepped shaft", part(include_str!("../../../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure/shaft-cf.vug")), 0),
    ]
}

#[test]
fn every_part_leaves_as_step_and_comes_back_the_same() {
    for (name, b, _) in parts() {
        let v = brep_core::properties(&b, T).unwrap().volume;
        let e = export(&b, Format::Step, name, "2026-12-17T00:00:00", T).unwrap();
        let back = step_core::read(core::str::from_utf8(&e.bytes).unwrap(), T, &step_core::Budget::for_host()).unwrap();
        assert_eq!(back.len(), 1);
        let w = brep_core::properties(&back[0], T).unwrap().volume;
        println!("{name}: {} -> {w} mm3; \"{}\"", v, e.words);
        assert_eq!(v.to_bits(), w.to_bits(), "{name}");
        assert!(e.words.contains("millimetres") && e.words.contains(&format!("{} bytes", e.bytes.len())));
    }
}

/// Measured (sr1523 evidence): the STL volume's gap from the solid's at the face's chord rule.
const PIN_STL_VOLUME: f64 = 5e-3;

#[test]
fn every_part_leaves_as_a_closed_stl() {
    for (name, b, genus) in parts() {
        let v = brep_core::properties(&b, T).unwrap().volume;
        let e = export(&b, Format::Stl, name, "", T).unwrap();
        assert_eq!(e.bytes.len(), 84 + 50 * u32::from_le_bytes(e.bytes[80..84].try_into().unwrap()) as usize, "binary layout");
        let stl = mesh_core::stl::read(&e.bytes).unwrap();
        let w = stl.to_mesh().weld(Tol { lin: 1e-4, ..T });
        let loops = w.mesh.boundary_loops().unwrap();
        let chi = w.mesh.euler_characteristic();
        let mv = w.mesh.volume(Tol { lin: 1e-4, ..T }).unwrap();
        let rel = ((mv - v) / v).abs();
        println!("{name}: {} triangles, boundary loops {}, collapsed {}, Euler {chi}, volume {mv} against {v} (rel {rel:.2e}); \"{}\"", stl.facets.len(), loops.len(), w.collapsed.len(), e.words);
        assert!(loops.is_empty() && w.collapsed.is_empty(), "{name}: not closed");
        assert_eq!(chi, 2 - 2 * genus, "{name}");
        assert!(rel < PIN_STL_VOLUME, "{name}: {rel:e}");
        assert!(e.words.starts_with("STL binary, millimetres"));
    }
}

#[test]
fn every_refusal_is_named() {
    for p in ["part.obj", "part", "part.", ".stl", "dir/.step"] {
        let r = format_of(p);
        assert_eq!(r, Err(Refusal::Extension { path: p.to_string() }), "{p}");
    }
    assert_eq!(format_of("Part.STEP"), Ok(Format::Step));
    assert_eq!(format_of("a/part.stp"), Ok(Format::Step));
    assert_eq!(format_of("part.Stl"), Ok(Format::Stl));
    assert_eq!(chosen(None, None).unwrap_err(), Refusal::NoBody);
    let (a, b) = (brep_core::primitives::box_(10.0, 10.0, 10.0, T).unwrap(), brep_core::primitives::cylinder(5.0, 10.0, T).unwrap());
    let two = Body::from_breps(vec![a.clone(), b], T).unwrap();
    assert_eq!(chosen(Some(&two), None).unwrap_err(), Refusal::NothingSelected { bodies: 2 });
    let last = two.face_of.len() as u32 - 1;
    assert!(core::ptr::eq(chosen(Some(&two), Some(last)).unwrap(), &two.breps[two.face_of[last as usize].0 as usize]));
    let one = Body::from_breps(vec![a.clone()], T).unwrap();
    assert!(core::ptr::eq(chosen(Some(&one), None).unwrap(), &one.breps[0]));
    // An open body: the box with one face's loop dropped from its shell.
    let mut open = a;
    let sh = open.solids[0].shells[0] as usize;
    open.shells[sh].faces.pop();
    let r = export(&open, Format::Stl, "open", "", T);
    println!("{}", r.as_ref().unwrap_err());
    assert!(matches!(r, Err(Refusal::Invalid { .. })));
    for e in [Refusal::Extension { path: "p.obj".into() }, Refusal::NoBody, Refusal::NothingSelected { bodies: 2 }] {
        println!("{e}");
    }
}

/// The kernel face's call: nothing host-typed crosses (no std::path, no std::fs, no String path in or Vec out beyond
/// alloc's), bound to fn pointers so a changed signature reds here.
#[test]
fn the_kernel_face_calls_the_same_functions() {
    let _: fn(&str) -> Result<Format, Refusal> = format_of;
    let _: for<'a> fn(Option<&'a Body>, Option<u32>) -> Result<&'a Brep, Refusal> = chosen;
    let _: fn(&Brep, Format, &str, &str, Tol) -> Result<Exported, Refusal> = export;
}
