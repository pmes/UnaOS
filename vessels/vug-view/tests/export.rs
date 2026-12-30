// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! EXPORT (LEDGER SR1523): the host face's witness, typed as a person types it: `:` over a design with a body, then
//! `export <path>`, Return.
//! - `part.stl` / `part.step` are written beside the opened document; the corner says the format and millimetres; the
//!   STL reads back closed (mesh_core), the STEP reads back to the same volume (step_core); no `.part` is left.
//! - An existing file is refused once by name ("export again overwrites") and its bytes are untouched; the same export
//!   again overwrites it. The arming is for that exact path: any other `:` command clears it, and so does an export of
//!   another path (each refused again).
//! - A write that fails is refused naming the path and the cause, the target untouched and no `.part` file left:
//!   a destination folder that does not exist; an existing target whose `.part` name is taken by a folder.
//! - Refused by name through the face: another extension, nothing selected among two bodies.

use bandy::SMessage;
use vug_view::Viewer;
use vug_view::view::Preset;

fn key(vw: &mut Viewer, k: &str) -> bool {
    vw.input(&SMessage::BrowserKey(k.into()))
}

fn typed(vw: &mut Viewer, t: &str) -> bool {
    vw.input(&SMessage::BrowserText(t.into()))
}

/// A fresh folder under cargo's per-test scratch dir (the private target).
fn folder(name: &str) -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The SR1520 L bracket opened from `dir/bracket.vug`.
fn bracket(dir: &std::path::Path) -> Viewer {
    let p = dir.join("bracket.vug");
    std::fs::write(&p, include_str!("../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure/bracket-full.vug")).unwrap();
    Viewer::open(p.to_str().unwrap(), (640, 480), Preset::Una).unwrap()
}

/// `:`, the line, Return: the line's refusal (None when it ran).
fn line(vw: &mut Viewer, text: &str) -> Option<String> {
    assert!(typed(vw, ":"), "the line opens over the design");
    assert!(vw.view.ext.entry.open);
    typed(vw, text);
    key(vw, "Return");
    let r = vw.view.ext.entry.refused.clone();
    if r.is_some() {
        key(vw, "Escape");
    }
    r
}

fn corner(vw: &Viewer) -> String {
    match &vw.view.design.journal.disk {
        Some(Ok(s)) => s.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_part_leaves_as_stl_and_step_beside_its_document() {
    let d = folder("export-written");
    let mut vw = bracket(&d);
    assert_eq!(line(&mut vw, "export part.stl"), None);
    println!("{}", corner(&vw));
    assert!(corner(&vw).starts_with("exported part.stl: STL binary, millimetres"));
    let stl = mesh_core::stl::read(&std::fs::read(d.join("part.stl")).unwrap()).unwrap();
    let w = stl.to_mesh().weld(geom_core::Tol { lin: 1e-4, ..geom_core::Tol::DEFAULT });
    assert!(w.mesh.boundary_loops().unwrap().is_empty() && w.mesh.euler_characteristic() == -2);
    assert_eq!(line(&mut vw, "export part.step"), None);
    println!("{}", corner(&vw));
    assert!(corner(&vw).starts_with("exported part.step: STEP AP214, millimetres"));
    let back = step_core::read(&std::fs::read_to_string(d.join("part.step")).unwrap(), brep_core::Tol::DEFAULT, &step_core::Budget::for_host()).unwrap();
    let v = brep_core::properties(&back[0], brep_core::Tol::DEFAULT).unwrap().volume;
    assert!((v - 20795.225735).abs() < 1e-5, "{v}");
    assert!(!d.join("part.stl.part").exists() && !d.join("part.step.part").exists());
}

#[test]
fn an_existing_file_is_refused_once_for_that_path_only() {
    let d = folder("export-overwrite");
    let mut vw = bracket(&d);
    std::fs::write(d.join("a.stl"), b"keep").unwrap();
    std::fs::write(d.join("b.stl"), b"keep").unwrap();
    let r = line(&mut vw, "export a.stl").unwrap();
    println!("{r}");
    assert!(r.ends_with("a.stl exists: export again overwrites"), "{r}");
    assert_eq!(std::fs::read(d.join("a.stl")).unwrap(), b"keep");
    // Another command clears the arming: refused again.
    let other = line(&mut vw, "report");
    println!("another command: {other:?}");
    assert!(line(&mut vw, "export a.stl").unwrap().ends_with("exists: export again overwrites"));
    // Another path clears it too: b is refused, and a again.
    assert!(line(&mut vw, "export b.stl").unwrap().ends_with("b.stl exists: export again overwrites"));
    assert!(line(&mut vw, "export a.stl").unwrap().ends_with("a.stl exists: export again overwrites"));
    assert_eq!(std::fs::read(d.join("a.stl")).unwrap(), b"keep");
    // The same export again overwrites.
    assert_eq!(line(&mut vw, "export a.stl"), None);
    assert_ne!(std::fs::read(d.join("a.stl")).unwrap(), b"keep");
    assert_eq!(std::fs::read(d.join("b.stl")).unwrap(), b"keep");
}

#[test]
fn a_write_that_fails_leaves_nothing() {
    let d = folder("export-fails");
    let mut vw = bracket(&d);
    let r = line(&mut vw, "export missing/part.stl").unwrap();
    println!("{r}");
    assert!(r.contains("missing/part.stl") && r.ends_with("nothing written"), "{r}");
    assert!(!d.join("missing").exists());
    std::fs::write(d.join("held.stl"), b"keep").unwrap();
    std::fs::create_dir(d.join("held.stl.part")).unwrap();
    let r = line(&mut vw, "export held.stl").unwrap();
    assert!(r.ends_with("exists: export again overwrites"));
    let r = line(&mut vw, "export held.stl").unwrap();
    println!("{r}");
    assert!(r.contains("held.stl") && r.ends_with("nothing written"), "{r}");
    assert_eq!(std::fs::read(d.join("held.stl")).unwrap(), b"keep", "the target is untouched");
    assert!(d.join("held.stl.part").is_dir(), "no .part file was left (the folder is the test's own)");
}

#[test]
fn refusals_are_named_through_the_face() {
    let d = folder("export-refused");
    let mut vw = bracket(&d);
    let r = line(&mut vw, "export part.obj").unwrap();
    println!("{r}");
    assert_eq!(r, "export part.obj: the name must end .step, .stp or .stl");
    // Two bodies: the bracket and a separate block, nothing picked.
    let p = d.join("two.vug");
    let text = format!(
        "{}sketch s9 o=[100 0 0] z=[0 0 1] x=[1 0 0]\npoint q1 sketch=s9 x=0 y=0\npoint q2 sketch=s9 x=10 y=0\npoint q3 sketch=s9 x=10 y=10\npoint q4 sketch=s9 x=0 y=10\nline m1 sketch=s9 a=q1 b=q2\nline m2 sketch=s9 a=q2 b=q3\nline m3 sketch=s9 a=q3 b=q4\nline m4 sketch=s9 a=q4 b=q1\nextrude blk sketch=s9 outer=m1 dir=[0 0 1] length=10\n",
        include_str!("../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure/bracket.vug")
    );
    std::fs::write(&p, text).unwrap();
    let mut two = Viewer::open(p.to_str().unwrap(), (640, 480), Preset::Una).unwrap();
    let r = line(&mut two, "export part.stl").unwrap();
    println!("{r}");
    assert_eq!(r, "export: nothing selected: click one of the 2 bodies first");
    assert!(!d.join("part.stl").exists());
}
