// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGFACECORE3 (LEDGER SR1328): the heap a small document needs on the face core, measured on the host with a counting
//! allocator (THIS test binary's global allocator; the library itself stays forbid(unsafe_code)). The UnaOS face (F2,
//! user-vug) sizes its ring-3 heap from these numbers. Both cases run in ONE test so no other test's allocations land
//! inside a measurement.
//!
//! Case 1, the cube MESH: the 20 mm cube model, `View::new`, one frame at 160 x 120 (the PNG guard's) and one at
//! 800 x 600 (the host window's default). Case 2, the cube DOCUMENT: a 20 x 20 sketch extruded 20 (made by events, then
//! written to text), read back by doc_core, loaded by the journal (replay, regenerate, tessellate) over the ground quad
//! the host face opens a document over, the camera homed, one 800 x 600 frame: what opening a .vug costs.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use vugface_core::model::Model;
use vugface_core::raster;
use vugface_core::view::{Button, Input, Preset, View};

struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let n = NOW.fetch_add(l.size(), Ordering::SeqCst) + l.size();
            PEAK.fetch_max(n, Ordering::SeqCst);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        NOW.fetch_sub(l.size(), Ordering::SeqCst);
    }
}

#[global_allocator]
static A: Counting = Counting;

/// Peak bytes above the live heap at the call, for what `f` allocates (and keeps or frees).
fn peak_of<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let base = NOW.load(Ordering::SeqCst);
    PEAK.store(base, Ordering::SeqCst);
    let r = f();
    (r, PEAK.load(Ordering::SeqCst) - base)
}

fn cube() -> Model {
    let s = 10.0;
    let p = [[-s, -s, -s], [s, -s, -s], [s, s, -s], [-s, s, -s], [-s, -s, s], [s, -s, s], [s, s, s], [-s, s, s]];
    let t = [[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [3, 7, 6], [3, 6, 2], [0, 4, 7], [0, 7, 3], [1, 2, 6], [1, 6, 5]];
    Model::from_triangles(&p, &t).expect("cube")
}

/// The 20 mm cube as a document, made by the face's own events (the line tool, the dimension tool, a typed pull).
fn cube_document_text() -> String {
    let m = cube();
    let mut v: View = View::new(&m, (400, 300), Preset::Una);
    let k = |v: &mut View, k: &str| v.input(&m, Input::Key(k));
    let screen = |v: &View, q: (f64, f64)| v.design.face.as_ref().unwrap().to_screen(v, sketch_core::Vec2::new(q.0, q.1)).unwrap();
    k(&mut v, "7");
    k(&mut v, "l");
    let sq = [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)];
    for i in 0..4 {
        let (a, b) = (sq[i], sq[(i + 1) % 4]);
        let (sa, sb, mid) = (screen(&v, a), screen(&v, b), screen(&v, (0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1))));
        v.input(&m, Input::Press { button: Button::Left, mods: 0, x: sa.0, y: sa.1 });
        v.input(&m, Input::Move { x: mid.0, y: mid.1 });
        v.input(&m, Input::Move { x: sb.0, y: sb.1 });
        v.input(&m, Input::Release { x: sb.0, y: sb.1 });
    }
    k(&mut v, "d");
    for (q, val) in [((10.0, 0.0), "20"), ((20.0, 10.0), "20")] {
        let p = screen(&v, q);
        v.input(&m, Input::Press { button: Button::Left, mods: 0, x: p.0, y: p.1 });
        v.input(&m, Input::Release { x: p.0, y: p.1 });
        for c in val.chars() {
            k(&mut v, &c.to_string());
        }
        k(&mut v, "Return");
    }
    assert_eq!(v.design.face.as_ref().unwrap().dof, 0, "the square is exact");
    for key in ["h", "e", "2", "0", "Return"] {
        k(&mut v, key);
    }
    let vol = v.design.body.as_ref().expect("a body").volume().unwrap();
    assert!((vol - 8000.0).abs() < 1e-4, "20 x 20 x 20 = 8000 mm^3: {vol}");
    doc_core::write(&v.design.journal.doc)
}

/// The ceilings the bench sizes user-vug's heap from: the measured peak plus 25 % headroom, rounded up to 64 KiB.
/// Measured on the host (x86_64, this test): cube mesh 160 x 120 231,728 B; cube mesh 800 x 600 5,761,328 B; cube
/// document 800 x 600 5,775,389 B. A frame's three buffers are 12 B a pixel (5,760,000 B at 800 x 600) and dominate.
const MESH_CEILING: usize = 7208960; // 5,761,328 x 1.25 -> 7208960 B (110 x 64 KiB)
const DOC_CEILING: usize = 7274496; // 5,775,389 x 1.25 -> 7274496 B (111 x 64 KiB)
/// VUGFACEBODIES (SR1340): the param plate (SR1334's `PLATE`: three params, two sketches, a driven extrude, a driven cut)
/// opened and drawn at 800 x 600, the face now drawing doc_core's body table. MEASURED on the first run; pinned x 1.25.
const PLATE_CEILING: usize = 7274496; // 5,794,015 x 1.25 -> 7274496 B (111 x 64 KiB); the cube document re-measured 5,775,485 B (was 5,775,389), under its pin

/// VUGFACECUT (SR1343): the pocket a face pull writes (a circle r 5 sketched ON the plate's top face, `as=cut into=plate`
/// 4 deep, exact: SR1337's flush booleans) opened and drawn at 800 x 600, plus one regenerate of it (the pull's preview
/// is one candidate document's replay a motion). MEASURED on the first run; pinned x 1.25.
const POCKET_CEILING: usize = 7340032; // 5,854,165 x 1.25 -> 7340032 B (112 x 64 KiB)
const POCKET: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point s1a sketch=s1 x=0 y=0
point s1b sketch=s1 x=40 y=0
point s1c sketch=s1 x=40 y=30
point s1d sketch=s1 x=0 y=30
line s1l1 sketch=s1 a=s1a b=s1b
line s1l2 sketch=s1 a=s1b b=s1c
line s1l3 sketch=s1 a=s1c b=s1d
line s1l4 sketch=s1 a=s1d b=s1a
extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=10
sketch s o=[0 0 10] z=[0 0 1] x=[1 0 0]
point e0 sketch=s x=20 y=15
circle e1 sketch=s centre=e0 r=5
extrude x0 sketch=s outer=e1 dir=[0 0 -1] length=4 as=cut into=plate
";

const PLATE: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
param w value=40
param h value=(w*0.75)
param t value=10
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point s1a sketch=s1 x=0 y=0
point s1b sketch=s1 x=(w) y=0
point s1c sketch=s1 x=(w) y=(h)
point s1d sketch=s1 x=0 y=(h)
line s1l1 sketch=s1 a=s1a b=s1b
line s1l2 sketch=s1 a=s1b b=s1c
line s1l3 sketch=s1 a=s1c b=s1d
line s1l4 sketch=s1 a=s1d b=s1a
extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=(t)
sketch s2 o=[0 0 -1] z=[0 0 1] x=[1 0 0]
point s2p sketch=s2 x=(w/2) y=(h/2)
circle s2o sketch=s2 centre=s2p r=(min(w,h)/8)
extrude hole sketch=s2 outer=s2o dir=[0 0 1] length=(t+2) as=cut into=plate
";

#[test]
fn peak_heap_for_the_cube_mesh_and_the_cube_document() {
    // Case 1: the cube mesh, the view, a 160 x 120 frame and an 800 x 600 frame.
    let (_, mesh160) = peak_of(|| {
        let m = cube();
        let v: View = View::new(&m, (160, 120), Preset::Una);
        let f = raster::render(&m, &v);
        f.rgba.len()
    });
    let (_, mesh800) = peak_of(|| {
        let m = cube();
        let v: View = View::new(&m, (800, 600), Preset::Una);
        let f = raster::render(&m, &v);
        f.rgba.len()
    });
    // Case 2: the cube document opened from its text, as a face opens a .vug, and one 800 x 600 frame.
    let text = cube_document_text();
    let (vol, doc800) = peak_of(|| {
        let doc = doc_core::read(&text).expect("the written document reads");
        let g = 50.0;
        let ground = Model::from_triangles(&[[-g, -g, 0.0], [g, -g, 0.0], [g, g, 0.0], [-g, g, 0.0]], &[[0, 1, 2], [0, 2, 3]]).unwrap();
        let mut v: View = View::new(&ground, (800, 600), Preset::Una);
        let r = v.design.journal.load(doc).expect("the journal loads it");
        v.design.face = r.face;
        v.design.body = r.body;
        let shown = v.design.shown().expect("the body");
        v.home(&shown);
        let f = raster::render(&ground, &v);
        assert_eq!(f.rgba.len(), 800 * 600 * 4);
        v.design.body.as_ref().unwrap().volume().unwrap()
    });
    assert!((vol - 8000.0).abs() < 1e-4);
    // Case 3 (VUGFACEBODIES, SR1340): the param plate opened from its text and one 800 x 600 frame.
    let (pvol, plate800) = peak_of(|| {
        let doc = doc_core::read(PLATE).expect("PLATE reads");
        let g = 50.0;
        let ground = Model::from_triangles(&[[-g, -g, 0.0], [g, -g, 0.0], [g, g, 0.0], [-g, g, 0.0]], &[[0, 1, 2], [0, 2, 3]]).unwrap();
        let mut v: View = View::new(&ground, (800, 600), Preset::Una);
        let r = v.design.journal.load(doc).expect("the journal loads it");
        v.design.face = r.face;
        v.design.body = r.body;
        let shown = v.design.shown().expect("the body");
        v.home(&shown);
        let f = raster::render(&ground, &v);
        assert_eq!(f.rgba.len(), 800 * 600 * 4);
        v.design.body.as_ref().unwrap().volume().unwrap()
    });
    let pwant = 40.0 * 30.0 * 10.0 - std::f64::consts::PI * 3.75 * 3.75 * 10.0;
    assert!((pvol - pwant).abs() <= 1e-14 * pwant, "PLATE volume {pvol}");
    println!("VUGFACE HEAP: param plate 800x600 peak={plate800} B (cube document before this arc 5,775,389 B, now {doc800} B)");
    assert!(plate800 <= PLATE_CEILING, "param plate at 800x600: {plate800} B over the ceiling {PLATE_CEILING} B");
    // Case 4 (VUGFACECUT, SR1343): the face-made pocket opened, drawn at 800 x 600, and one regenerate (a preview's work).
    let (kvol, pocket800) = peak_of(|| {
        let doc = doc_core::read(POCKET).expect("POCKET reads");
        let g = 50.0;
        let ground = Model::from_triangles(&[[-g, -g, 0.0], [g, -g, 0.0], [g, g, 0.0], [-g, g, 0.0]], &[[0, 1, 2], [0, 2, 3]]).unwrap();
        let mut v: View = View::new(&ground, (800, 600), Preset::Una);
        let r = v.design.journal.load(doc.clone()).expect("the journal loads it");
        v.design.face = r.face;
        v.design.body = r.body;
        let shown = v.design.shown().expect("the body");
        v.home(&shown);
        let f = raster::render(&ground, &v);
        assert_eq!(f.rgba.len(), 800 * 600 * 4);
        let again = vugface_core::journal::regenerate(&doc).expect("regenerates");
        again.body.unwrap().volume().unwrap()
    });
    let kwant = 12000.0 - std::f64::consts::PI * 25.0 * 4.0;
    assert!((kvol - kwant).abs() <= 1e-14 * kwant, "POCKET volume {kvol}");
    println!("VUGFACE HEAP: face-made pocket 800x600 + one regenerate peak={pocket800} B");
    assert!(pocket800 <= POCKET_CEILING, "pocket at 800x600: {pocket800} B over the ceiling {POCKET_CEILING} B");
    println!("VUGFACE HEAP: cube mesh 160x120 peak={mesh160} B; cube mesh 800x600 peak={mesh800} B; cube document 800x600 peak={doc800} B (text {} B)", text.len());
    // The frame alone is w * h * 12 bytes (RGBA + the f32 1/z buffer + the u32 id buffer): 800 x 600 -> 5,760,000 B.
    assert!(mesh800 >= 800 * 600 * 12 && doc800 >= 800 * 600 * 12, "a frame's three buffers are counted");
    assert!(mesh160 < mesh800, "a smaller frame needs less");
    assert!(mesh800 <= MESH_CEILING, "cube mesh at 800x600: {mesh800} B over the ceiling {MESH_CEILING} B");
    assert!(doc800 <= DOC_CEILING, "cube document at 800x600: {doc800} B over the ceiling {DOC_CEILING} B");
}
