// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGFACECORE (LEDGER SR1326): the face core's leaves without any face — the preset tables, the camera basis, the f32
//! look-at, the model seam's pick and refusals, a file's bytes to a mesh, the raster primitives, the extrude road's Body.
//! Each reference is closed form (named in the comment) or the host test the row was moved from
//! (vessels/vug-view/tests/view.rs `presets_keep_menu_and_orbit_apart`, `files_open_through_mesh_core`).

use vugface_core::extrude::Body;
use vugface_core::math::{Mat4, Vec3};
use vugface_core::model::{Model, mesh_from_bytes};
use vugface_core::raster::{self, Frame, rgba};
use vugface_core::keys::{ALT as MOD_ALT, SHIFT as MOD_SHIFT}; // VUGFACE-KEYNAMES (SR1467): the bits are keyname_core's
use vugface_core::view::{Action, Button, Camera, PRESETS, Preset};

/// A 20 mm cube centred on the origin, counter-clockwise outward triangles (the host view tests' fixture).
fn cube() -> Model {
    let s = 10.0;
    let p = [[-s, -s, -s], [s, -s, -s], [s, s, -s], [-s, s, -s], [-s, -s, s], [s, -s, s], [s, s, s], [-s, s, s]];
    let t = [[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [3, 7, 6], [3, 6, 2], [0, 4, 7], [0, 7, 3], [1, 2, 6], [1, 6, 5]];
    Model::from_triangles(&p, &t).expect("cube")
}

/// The host test `presets_keep_menu_and_orbit_apart`'s rows, unchanged: menu and orbit never share a button except
/// Onshape's click-menu, a bare left press picks, Alt+Left is the middle button.
#[test]
fn preset_tables_resolve_as_the_host_face_did() {
    for p in PRESETS {
        let t = p.table();
        let orbit_on = |b: Button| t.iter().any(|&(bb, _, a)| bb == b && a == Action::Orbit);
        for &(b, _, a) in t {
            if a == Action::Menu && p.click_menu() != Some(b) {
                assert!(!orbit_on(b), "{} puts menu and orbit on {b:?}", p.name());
            }
        }
        assert_eq!(p.resolve(Button::Left, 0), Action::Pick, "{}: a bare left click picks", p.name());
        assert_eq!(Preset::parse(&p.name().to_uppercase()), Some(p));
    }
    assert_eq!(Preset::Onshape.click_menu(), Some(Button::Right));
    assert_eq!(Preset::Onshape.resolve(Button::Right, 0), Action::Orbit);
    assert_eq!(Preset::Una.resolve(Button::Left, MOD_ALT), Action::Orbit);
    assert_eq!(Preset::Una.resolve(Button::Left, MOD_ALT | MOD_SHIFT), Action::Pan);
    assert_eq!(Preset::Fusion.resolve(Button::Left, MOD_ALT | MOD_SHIFT), Action::Orbit);
    assert_eq!(Preset::Fusion.resolve(Button::Middle, 0), Action::Pan);
    assert_eq!(Preset::SolidWorks.resolve(Button::Middle, 0), Action::Orbit);
    assert_eq!(Preset::parse("nope"), None);
    assert_eq!(Preset::Onshape.next(), Preset::Una);
    // The wire numbers (the host face asserts bandy's equal these at compile time).
    assert_eq!((Button::from_wire(0), Button::from_wire(1), Button::from_wire(2), Button::from_wire(3)), (Some(Button::Left), Some(Button::Right), Some(Button::Middle), None));
}

/// The camera basis is orthonormal with r = f x up and u = r x f, so u x r = f (closed form: (r x f) x r = f for unit
/// r perpendicular to f): the worst deviation over a yaw / pitch sweep is pinned at 1e-6 (f32 carries about 6e-8 per
/// unit component; the measured worst is printed by the failure message).
#[test]
fn camera_basis_is_orthonormal() {
    let mut worst = 0.0f32;
    for i in 0..36 {
        for j in -8..=8 {
            let c = Camera { eye: Vec3::zero(), yaw: i as f32 * 0.17453292, pitch: j as f32 * 0.17, fov_y: 0.5235988 };
            let (r, u, f) = c.basis();
            for d in [r.dot(r) - 1.0, u.dot(u) - 1.0, f.dot(f) - 1.0, r.dot(u), r.dot(f), u.dot(f)] {
                worst = worst.max(d.abs());
            }
            let h = u.cross(r) - f;
            worst = worst.max(h.magnitude());
        }
    }
    assert!(worst < 1e-6, "basis deviation {worst:e}");
}

/// euclase's look-at (transcribed): the eye maps to the camera-space origin and a point 5 mm ahead to (0, 0, -5)
/// (camera space looks down -Z), exactly for these axis-aligned inputs.
#[test]
fn look_at_puts_the_eye_at_the_origin_looking_down_minus_z() {
    let eye = Vec3::new(0.0, -50.0, 0.0);
    let m = Mat4::look_at_rh(eye, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0));
    assert_eq!(m.transform_point3(eye), Vec3::new(0.0, 0.0, 0.0));
    assert_eq!(m.transform_point3(Vec3::new(0.0, -45.0, 0.0)), Vec3::new(0.0, 0.0, -5.0));
    assert_eq!(Vec3::zero().normalize(), Vec3::zero(), "euclase's normalize gives zero for zero");
}

/// A ray from (0, -100, 0) along +Y hits the cube's front face (y = -10, triangles 4 and 5) at t = 90 (closed form),
/// measured exact in f32; the bounds and radius are the cube's (radius = 10 sqrt 3 = 17.320509 mm).
#[test]
fn the_model_seam_picks_and_bounds_the_cube() {
    let m = cube();
    let (t, tri) = m.pick([0.5, -100.0, 0.25], [0.0, 1.0, 0.0]).expect("the ray hits the cube");
    assert_eq!(t, 90.0);
    assert!(tri == 4 || tri == 5, "front face triangle, got {tri}");
    assert!(m.pick([50.0, -100.0, 0.0], [0.0, 1.0, 0.0]).is_none(), "a ray beside the cube misses");
    assert_eq!(m.bounds(), ([-10.0; 3], [10.0; 3]));
    assert_eq!(m.centre(), [0.0; 3]);
    assert!((m.radius() - 17.320509).abs() < 2e-6, "radius {}", m.radius());
    assert_eq!((m.triangle_count(), m.positions().len() / 3, m.indices().len()), (12, 8, 36));
}

/// Every refusal names what and where, never a panic.
#[test]
fn the_model_seam_refuses_by_name() {
    assert_eq!(Model::from_triangles(&[[0.0; 3]], &[]).err().as_deref(), Some("no triangles"));
    assert_eq!(Model::from_triangles(&[[0.0; 3]; 3], &[[0, 1, 9]]).err().as_deref(), Some("triangle 0 names vertex 9 of 3"));
    assert_eq!(Model::from_triangles(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, f64::NAN, 0.0]], &[[0, 1, 2]]).err().as_deref(), Some("a position is not finite"));
    let e = mesh_from_bytes("x.stl", "stl", b"not a mesh").err().expect("refused");
    assert_eq!(e, "x.stl: the file is cut short, or is no STL file; export it again");
    let e = mesh_from_bytes("x.ply", "", b"ply\nnonsense").err().expect("refused");
    assert_eq!(e, "x.ply: line 2 of the file's header does not read; export it again", "the PLY magic routes to the PLY reader");
}

/// A file's bytes to a mesh: an OBJ by its extension (one triangle), the same bytes with no extension fall back to OBJ.
#[test]
fn file_bytes_become_a_mesh() {
    let obj = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
    let m = mesh_from_bytes("t.obj", "obj", obj).expect("obj");
    assert_eq!((m.positions.len(), m.triangles.len()), (3, 1));
    let m = mesh_from_bytes("t", "", obj).expect("the OBJ fallback");
    assert_eq!(m.triangles.len(), 1);
    assert_eq!(Model::from_mesh(m).expect("model").triangle_count(), 1);
}

fn blank(w: u32, h: u32) -> Frame {
    let n = (w * h) as usize;
    Frame { width: w, height: h, rgba: [0, 0, 0, 255].repeat(n), inv_z: vec![0.0; n], id: vec![u32::MAX; n] }
}

/// The 1-pixel DDA line inks exactly its pixels and clips; a glyph of the 3x5 font is 2x2 blocks (`1` is rows 2 6 2 2 7).
#[test]
fn raster_primitives_ink_their_pixels() {
    let mut fr = blank(8, 12);
    let ink = rgba(raster::ACCENT);
    raster::line(&mut fr, (1.0, 1.0), (4.0, 1.0), ink);
    let row: Vec<bool> = (0..8).map(|x| fr.pixel(x, 1) == ink).collect();
    assert_eq!(row, [false, true, true, true, true, false, false, false]);
    raster::line(&mut fr, (-5.0, 3.0), (20.0, 3.0), ink); // clipped, no panic
    assert!((0..8).all(|x| fr.pixel(x, 3) == ink));
    let mut g = blank(8, 12);
    assert_eq!(raster::glyph(&mut g, '1', 0.0, 0.0, ink), 8.0);
    // Row 0 of `1` is 0b010: the middle column's 2x2 block (x 2..4).
    let r0: Vec<bool> = (0..6).map(|x| g.pixel(x, 0) == ink).collect();
    assert_eq!(r0, [false, false, true, true, false, false]);
    // Row 4 of `1` is 0b111: x 0..6 at y 8 and 9.
    assert!((0..6).all(|x| g.pixel(x, 8) == ink && g.pixel(x, 9) == ink));
    assert_eq!(rgba(0x00123456), [0x12, 0x34, 0x56, 255]);
}

/// The extrude road's Body: a 10 x 20 x 30 mm box tessellated into one model has the closed-form volume 6000 mm^3
/// (brep_core's divergence-theorem volume, exact to 1e-9 here) and its planar faces give outward sketch frames.
#[test]
fn a_body_tessellates_and_keeps_its_volume() {
    let b = brep_core::primitives::box_(10.0, 20.0, 30.0, brep_core::Tol::DEFAULT).expect("box");
    let body = Body::from_breps(vec![b], brep_core::Tol::DEFAULT).expect("body");
    assert!((body.volume().expect("volume") - 6000.0).abs() < 1e-9);
    assert_eq!(body.model.triangle_count(), body.face_of.len());
    assert!((0..body.face_of.len() as u32).all(|t| body.face_frame(t).is_some()), "every box face is planar");
}
