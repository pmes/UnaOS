// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGFACECORE3 (LEDGER SR1328): the face core's OWN suite. The moved state machines driven only by the core's input
//! vocabulary (`View::input` over `Input`) on `View<()>`, the UnaOS face: no host crate, no window, no bandy, no file.
//! Every number is the host test's it was transcribed from (vessels/vug-view/tests/<file>.rs `<name>`, named on each
//! test) with that test's tolerance, and each closed form is stated where the host test states one.

use std::f64::consts::PI;

use brep_core::primitives::box_;
use brep_core::Tol;
use doc_core::{Cons, Stmt};
use sketch_core::{Constraint, ConstraintId, Entity, PointRef, Vec2};
use vugface_core::extrude::Body;
use vugface_core::fillet::Mode;
use vugface_core::model::Model;
use vugface_core::raster::{self, rgba, ACCENT, BACKGROUND};
use vugface_core::sketch::{SketchFace, Tool};
use vugface_core::keys::{ALT as MOD_ALT, SHIFT as MOD_SHIFT}; // VUGFACE-KEYNAMES (SR1467): the bits are keyname_core's
use vugface_core::view::{Button, Input, Preset, View};

/// The 20 mm cube the host tests open (centred on the origin, counter-clockwise outward triangles).
fn cube() -> Model {
    let s = 10.0;
    let p = [[-s, -s, -s], [s, -s, -s], [s, s, -s], [-s, s, -s], [-s, -s, s], [s, -s, s], [s, s, s], [-s, s, s]];
    let t = [[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [3, 7, 6], [3, 6, 2], [0, 4, 7], [0, 7, 3], [1, 2, 6], [1, 6, 5]];
    Model::from_triangles(&p, &t).expect("cube")
}

/// The face: the opened model and the core's View over it with no face state (`View<()>`).
struct Face {
    m: Model,
    v: View,
}

impl Face {
    fn new(w: u32, h: u32, preset: Preset) -> Face {
        let m = cube();
        let v = View::new(&m, (w, h), preset);
        Face { m, v }
    }
    fn input(&mut self, i: Input) -> bool {
        self.v.input(&self.m, i)
    }
    /// A key (the host's BrowserKey).
    fn key(&mut self, k: &str) -> bool {
        self.input(Input::Key(k))
    }
    /// Typed text, one key per character (the host's BrowserText).
    fn typed(&mut self, t: &str) -> bool {
        t.chars().fold(false, |acc, c| self.input(Input::Key(&c.to_string())) | acc)
    }
    fn press(&mut self, button: Button, mods: u8, p: (f64, f64)) -> bool {
        self.input(Input::Press { button, mods, x: p.0, y: p.1 })
    }
    fn release(&mut self, p: (f64, f64)) -> bool {
        self.input(Input::Release { x: p.0, y: p.1 })
    }
    fn move_to(&mut self, p: (f64, f64)) -> bool {
        self.input(Input::Move { x: p.0, y: p.1 })
    }
    fn sketch(&self) -> &SketchFace {
        self.v.design.face.as_ref().expect("a sketch is open")
    }
    fn screen(&self, q: (f64, f64)) -> (f64, f64) {
        self.sketch().to_screen(&self.v, Vec2::new(q.0, q.1)).expect("on screen")
    }
    /// One line by press-drag-release from plane point `a` to `b` through their midpoint (the host's `stroke`).
    fn stroke(&mut self, a: (f64, f64), b: (f64, f64)) {
        let (sa, sb) = (self.screen(a), self.screen(b));
        let mid = self.screen((0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1)));
        self.press(Button::Left, 0, sa);
        assert!(self.move_to(mid));
        assert!(self.move_to(sb));
        assert!(self.release(sb));
    }
    fn click(&mut self, q: (f64, f64)) {
        let p = self.screen(q);
        assert!(self.press(Button::Left, 0, p));
        self.release(p);
    }
    fn volume(&self) -> f64 {
        self.v.design.body.as_ref().expect("a body").volume().expect("volume")
    }
}

// ---- the camera, the raster and the pick (host tests/view.rs, 160 x 120) ----

/// A 64-bit FNV-1a over the frame's RGBA: the frame `cube_front_view_pixels_and_png` encodes as its PNG (sha256
/// ca3c101e...fa1b2 on the host face, byte-identical at the cut and after the move).
fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0100_0000_01b3))
}

/// The front FNV of the 160 x 120 cube front view, measured on the core and pinned (the same render the host blits).
const FRONT_FNV: u64 = 0xae15_ffee_02e5_a7cc;

/// Host `cube_front_view_pixels_and_png`: the pixel at (86, 62) on the front face is the lit colour of exactly the
/// triangle the pick finds there (4 or 5, the -Y face); the top corners are the background; the frame is pinned.
#[test]
fn cube_front_view_pixel_is_the_picked_triangles_lit_colour() {
    let mut f = Face::new(160, 120, Preset::Una);
    assert!(f.key("1"));
    let fr = raster::render(&f.m, &f.v);
    assert_eq!((fr.width, fr.height, fr.rgba.len()), (160, 120, 160 * 120 * 4));
    let (o, d) = f.v.ray(86.5, 62.5);
    let (_, tri) = f.m.pick([o.x, o.y, o.z], [d.x, d.y, d.z]).expect("the ray hits the cube");
    assert!(tri == 4 || tri == 5, "the front face (-Y) is triangles 4 and 5, got {tri}");
    let lit = raster::tri_colour(&f.m, &f.v, tri).expect("a lit face");
    assert_eq!(fr.pixel(86, 62), lit);
    assert_ne!(lit, rgba(BACKGROUND));
    assert_eq!(fr.pixel(0, 0), rgba(BACKGROUND));
    assert_eq!(fr.pixel(159, 0), rgba(BACKGROUND));
    let h = fnv(&fr.rgba);
    assert_eq!(h, FRONT_FNV, "the front frame's FNV-1a is {h:#018x}");
}

/// Host `click_picks_and_highlights`: a bare left click picks the front face and paints it in the accent; a click
/// on the sky clears it.
#[test]
fn click_picks_and_highlights() {
    let mut f = Face::new(160, 120, Preset::Una);
    assert!(f.key("1"));
    f.press(Button::Left, 0, (86.5, 62.5));
    assert!(f.release((87.0, 62.5)), "a click picks");
    let tri = f.v.picked.expect("picked");
    assert!(tri == 4 || tri == 5);
    assert_eq!(raster::render(&f.m, &f.v).pixel(86, 62), rgba(ACCENT));
    f.press(Button::Left, 0, (2.0, 2.0));
    assert!(f.release((2.0, 2.0)));
    assert_eq!(f.v.picked, None);
}

/// Host `orbit_keeps_the_pivot_under_the_cursor`: Alt+Left is the middle button (orbit in the una preset); after two
/// moves the pivot projects within 0.5 px of the press.
#[test]
fn orbit_keeps_the_pivot_under_the_cursor() {
    let mut f = Face::new(160, 120, Preset::Una);
    assert!(f.key("1"));
    let (x, y) = (100.0, 50.0);
    let (pivot, _) = f.v.hit(&f.m, x, y).expect("the press hits the cube");
    let before = f.v.camera;
    f.press(Button::Left, MOD_ALT, (x, y));
    assert!(f.move_to((130.0, 70.0)));
    assert!(f.move_to((60.0, 90.0)));
    assert_ne!(f.v.camera, before, "the camera moved");
    let (sx, sy) = f.v.project(pivot).expect("in front");
    assert!((sx - x as f32).abs() < 0.5 && (sy - y as f32).abs() < 0.5, "pivot at ({sx}, {sy})");
    f.release((60.0, 90.0));
}

/// Host `zoom_keeps_the_cursor_point_under_the_cursor`: a negative wheel zooms in toward the point under the cursor,
/// which stays within 0.5 px; Alt+Shift+Left pans it 1:1 with the cursor.
#[test]
fn zoom_keeps_the_cursor_point_and_pan_follows_it() {
    let mut f = Face::new(160, 120, Preset::Una);
    assert!(f.key("1"));
    let (x, y) = (100.0, 50.0);
    f.move_to((x, y));
    let (p, _) = f.v.hit(&f.m, x, y).expect("hit");
    let d0 = (p - f.v.camera.eye).magnitude();
    assert!(f.input(Input::Wheel { dy: -60.0 }));
    let d1 = (p - f.v.camera.eye).magnitude();
    assert!(d1 < d0, "a negative wheel zooms in ({d0} -> {d1})");
    let (sx, sy) = f.v.project(p).expect("in front");
    assert!((sx - x as f32).abs() < 0.5 && (sy - y as f32).abs() < 0.5, "({sx}, {sy})");
    f.press(Button::Left, MOD_ALT | MOD_SHIFT, (x, y));
    assert!(f.move_to((x + 20.0, y + 10.0)));
    let (sx, sy) = f.v.project(p).expect("in front");
    assert!((sx - 120.0).abs() < 0.5 && (sy - 60.0).abs() < 0.5, "pan ({sx}, {sy})");
}

/// Host `onshape_right_click_does_not_orbit`: under the click threshold (CLICK_PX) nothing moves; a drag orbits.
#[test]
fn onshape_right_click_does_not_orbit() {
    let mut f = Face::new(160, 120, Preset::Onshape);
    let before = f.v.camera;
    f.press(Button::Right, 0, (80.0, 60.0));
    assert!(!f.move_to((82.0, 61.0)), "under the click threshold nothing moves");
    f.release((82.0, 61.0));
    assert_eq!(f.v.camera, before);
    f.press(Button::Right, 0, (80.0, 60.0));
    assert!(f.move_to((100.0, 60.0)), "a drag orbits");
    assert_ne!(f.v.camera, before);
}

/// A resize is the face's size; the help opens on `?` and the key Escape closes it (help_key before the view's keys).
#[test]
fn resize_and_the_help_overlay_by_input() {
    let mut f = Face::new(160, 120, Preset::Una);
    assert!(f.input(Input::Resize { w: 400, h: 300 }));
    assert_eq!(f.v.size, (400, 300));
    assert!(!f.input(Input::Resize { w: 400, h: 300 }), "an unchanged size is no new frame");
    assert!(f.key("?"));
    assert!(f.v.help.is_some());
    assert!(f.key("Escape"));
    assert!(f.v.help.is_none());
}

// ---- the sketch tools, inference, the dimension tool, the pull (host tests/sketch.rs and journal.rs, 400 x 300) ----

/// The SR485 rectangle: 16 mm by 10 mm from the origin, counter-clockwise.
const RECT: [(f64, f64); 4] = [(0.0, 0.0), (16.0, 0.0), (16.0, 10.0), (0.0, 10.0)];

/// The top view, the line tool, the four sides of RECT by press-drag-release (host `rectangle`).
fn rectangle() -> Face {
    let mut f = Face::new(400, 300, Preset::Una);
    assert!(f.typed("7"));
    assert!(f.typed("l"));
    for i in 0..4 {
        f.stroke(RECT[i], RECT[(i + 1) % 4]);
    }
    f
}

/// Host `rectangle_by_events_infers_h_v_and_coincident`: two Horizontal, two Vertical, five Coincident inferred, two
/// DOF left (width and height), every corner where it was drawn to 1e-5 mm.
#[test]
fn rectangle_by_events_infers_h_v_and_coincident() {
    let f = rectangle();
    let s = f.sketch();
    assert_eq!(s.tool, Tool::Line);
    assert!(s.plane.z.z > 0.999, "the top view opens the XY plane");
    let (mut h, mut v, mut c) = (0, 0, 0);
    for i in 0..64 {
        match s.sketch.constraint(ConstraintId(i)) {
            Some(Constraint::Horizontal(_)) => h += 1,
            Some(Constraint::Vertical(_)) => v += 1,
            Some(Constraint::Coincident(..)) => c += 1,
            _ => {}
        }
    }
    assert_eq!((h, v, c), (2, 2, 5), "H / V / coincident inferred");
    assert_eq!(f.v.design.refusal, None);
    assert_eq!(s.dof, 2);
    for (i, e) in s.sketch.entities().iter().enumerate() {
        if let Entity::Point { .. } = e {
            let p = s.sketch.point(PointRef::Point(sketch_core::EntityId(i as u32))).unwrap();
            assert!(RECT.iter().any(|q| (p.x - q.0).hypot(p.y - q.1) < 1e-5), "a point off the corners: {p:?}");
        }
    }
}

/// The rectangle dimensioned by the tool: `d`, a click on the bottom line, 16 Enter, a click on the right line, 10
/// Enter (host journal.rs `dimensioned`).
fn dimensioned() -> Face {
    let mut f = rectangle();
    assert!(f.typed("d"));
    f.click((8.0, 0.0));
    assert!(f.typed("16"));
    assert!(f.key("Return"));
    f.click((16.0, 5.0));
    assert!(f.typed("10"));
    assert!(f.key("Return"));
    assert_eq!(f.v.design.refusal, None);
    f
}

/// Host `dimension_tool_makes_the_rectangle_exact` / `dimensioned_rectangle_is_dof_zero_with_one_profile`: DOF 0, one
/// profile of four edges and no hole, area 16 x 10 = 160 mm^2 (closed form) to 1e-5.
#[test]
fn the_dimension_tool_makes_the_rectangle_exact() {
    let f = dimensioned();
    let s = f.sketch();
    assert_eq!(s.dof, 0);
    assert_eq!(s.profiles.len(), 1);
    assert!(s.profiles[0].holes.is_empty());
    assert_eq!(s.profiles[0].outer.edges.len(), 4);
    assert!((s.profiles[0].outer.area - 160.0).abs() < 1e-5, "area {}", s.profiles[0].outer.area);
}

/// The dimensioned rectangle pulled by a typed 10 (host journal.rs `extruded`): a 16 x 10 x 10 body.
fn extruded() -> Face {
    let mut f = dimensioned();
    assert!(f.typed("h"));
    assert!(f.typed("e"));
    assert!(f.typed("10"));
    assert!(f.key("Return"));
    f
}

/// Host `a_typed_pull_gives_the_box_volume`: 16 x 10 x 10 = 1600 mm^3 (closed form) to 1e-4; the sketch closes and
/// every triangle of the shown body names a planar face.
#[test]
fn a_typed_pull_gives_the_box_volume() {
    let f = extruded();
    assert!((f.volume() - 1600.0).abs() < 1e-4, "volume {}", f.volume());
    assert!(f.v.design.face.is_none() && f.v.design.pull.is_none());
    let body = f.v.design.body.as_ref().unwrap();
    let shown = f.v.design.shown().expect("the body is shown");
    assert_eq!(body.face_of.len(), shown.triangle_count());
    assert!((0..shown.triangle_count() as u32).all(|t| body.face_frame(t).is_some()));
}

/// Host `undo_and_redo_step_the_snapshots_and_the_face_regenerates`: u u U U steps DOF 0 -> 1 -> 2 -> 1 -> 0 and the
/// document returns to itself.
#[test]
fn undo_and_redo_step_the_snapshots() {
    let mut f = dimensioned();
    let full = f.v.design.journal.doc.clone();
    let rows = f.v.design.journal.rows().len();
    assert!(f.typed("u"));
    assert_eq!(f.sketch().dof, 1, "one dimension undone");
    assert_eq!(f.v.design.journal.rows().len(), rows - 1);
    assert!(f.typed("u"));
    assert_eq!(f.sketch().dof, 2, "both dimensions undone");
    assert!(f.typed("U"));
    assert_eq!(f.sketch().dof, 1);
    assert!(f.typed("U"));
    assert_eq!(f.sketch().dof, 0);
    assert_eq!(f.v.design.journal.doc, full);
    assert_eq!(f.sketch().dims.len(), 2, "the dimensions are drawn again");
}

/// Host `editing_the_width_row_regenerates_the_body`: the 16 row edited to 20 in the panel regenerates 20 x 10 x 10 =
/// 2000 mm^3 (closed form) to 1e-6 relative.
#[test]
fn editing_the_width_row_regenerates_the_body() {
    let mut f = extruded();
    assert!(f.typed("t"));
    let i = f.v.design.journal.doc.stmts.iter().position(|s| matches!(s, Stmt::Constraint { c: Cons::Distance(_, _, v), .. } if *v == 16.0)).expect("the width row");
    f.v.design.journal.cursor = i;
    assert!(f.key("Return"));
    assert_eq!(f.v.design.journal.edit.as_deref(), Some(""));
    assert!(f.typed("20"));
    assert!(f.key("Return"));
    assert_eq!(f.v.design.journal.note, None);
    assert!((f.volume() - 2000.0).abs() <= 1e-6 * 2000.0, "volume {}", f.volume());
}

// ---- the edge tool (host tests/fillet.rs, 400 x 300) ----

/// The box [0, 10]^3 as the body, the Home view, the cursor 0.2 mm onto the top face beside the top-front edge's
/// midpoint (5, 0, 10) (host `boxed`).
fn boxed() -> Face {
    let mut f = Face::new(400, 300, Preset::Una);
    let b = box_(10.0, 10.0, 10.0, Tol::DEFAULT).expect("box");
    f.v.design.body = Some(Body::from_breps(vec![b], Tol::DEFAULT).expect("body"));
    assert!(f.typed("h"));
    let (x, y) = f.v.project_f64([5.0, 0.2, 10.0]).expect("on screen");
    f.move_to((x, y));
    f
}

/// The top-front edge (both ends at y = 0, z = 10) is the one the tool picked.
fn picked(f: &mut Face, k: &str, mode: Mode) {
    let b = &f.v.design.body.as_ref().unwrap().breps[0];
    let near = |a: f64, x: f64| (a - x).abs() < 1e-9;
    let want: Vec<_> = b.edges.iter().filter(|e| e.v.iter().all(|&v| near(b.vertices[v as usize].p.y, 0.0) && near(b.vertices[v as usize].p.z, 10.0))).map(|e| e.name).collect();
    assert_eq!(want.len(), 1);
    assert!(f.typed(k), "{k} opens the edge tool");
    let tool = f.v.fillet.as_ref().expect("the tool is open");
    assert_eq!(tool.mode, mode);
    assert_eq!(tool.edge.as_ref().expect("an edge under the cursor").name, want[0]);
}

/// Host `f_two_enter_fillets_the_top_front_edge_to_the_sr502_volume`: a radius-2 fillet of one 10 mm edge of the box
/// removes (r^2 - pi r^2 / 4) L = (4 - pi) x 10 mm^3 (closed form, r = 2, L = 10): 1000 - (4 - pi) x 10 to 1e-9
/// relative; the Brep has 7 faces; Enter closes the tool.
#[test]
fn f_two_enter_fillets_the_top_front_edge() {
    let mut f = boxed();
    picked(&mut f, "f", Mode::Fillet);
    assert!(f.typed("2"));
    assert!(f.key("Return"));
    assert!(f.v.fillet.is_none(), "Enter commits and closes the tool");
    assert_eq!(f.v.design.body.as_ref().unwrap().breps[0].faces.len(), 7);
    let want = 1000.0 - (4.0 - PI) * 10.0;
    assert!((f.volume() - want).abs() <= 1e-9 * want, "volume {} vs {want}", f.volume());
}

/// Host `shift_f_two_comma_three_chamfers_to_970`: a 2 x 3 chamfer of the 10 mm edge removes 2 x 3 / 2 x 10 = 30 mm^3
/// (closed form): 970 to 1e-9 relative, the Brep 7 faces.
#[test]
fn shift_f_two_comma_three_chamfers_to_970() {
    let mut f = boxed();
    picked(&mut f, "F", Mode::Chamfer);
    assert!(f.typed("2,3"));
    assert_eq!(f.v.fillet.as_ref().unwrap().buffer, "2,3");
    assert!(f.key("Return"));
    assert!(f.v.fillet.is_none());
    assert_eq!(f.v.design.body.as_ref().unwrap().breps[0].faces.len(), 7);
    assert!((f.volume() - 970.0).abs() <= 1e-9 * 970.0, "volume {}", f.volume());
}

/// Host `a_radius_too_large_is_named_at_the_edge_and_the_body_is_unchanged`: r = 12 refuses by name at the edge,
/// in the sentence a document says it in (SR1694), the body unchanged (1000).
#[test]
fn a_radius_too_large_is_refused_by_name() {
    let mut f = boxed();
    picked(&mut f, "f", Mode::Fillet);
    assert!(f.typed("12"));
    assert!(f.key("Return"));
    assert_eq!(f.v.fillet.as_ref().expect("the tool stays open").note.as_ref().expect("a note").text, "RadiusTooLarge: the rounding or chamfer runs into another edge there; keep it under 10 mm");
    assert!((f.volume() - 1000.0).abs() < 1e-9);
}
