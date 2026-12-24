// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! What tests/deviation.rs, tests/deviation_report.rs and tests/deviation_coarse.rs share: the SR510 fixture scan, its
//! document and how both are opened.

#![allow(dead_code)] // each test file takes what it needs

use std::f64::consts::PI;
use std::sync::OnceLock;
use scan_core::fixture::{self, Noise, Scene};
use scan_core::{DepthScale, ScanMesh, Tol, Tsdf, Vec3, extract};
use vug_view::view::Preset; // VUGFACEDEVIATIONPICK (SR543): Button for the click
use vug_view::Viewer;

pub const DEG: f64 = PI / 180.0;

pub const CENTRE: Vec3 = Vec3::new(-20.0, 0.0, 50.0);

pub const SIZE: (u32, u32) = (320, 240);

/// tools/scan's SR510 document: the fixture's box and post, built to the scene's dimensions.
pub const DOC: &str = r#"vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point p1 sketch=s1 x=-230 y=-100
point p2 sketch=s1 x=70 y=-100
point p3 sketch=s1 x=70 y=100
point p4 sketch=s1 x=-230 y=100
line l1 sketch=s1 a=p1 b=p2
line l2 sketch=s1 a=p2 b=p3
line l3 sketch=s1 a=p3 b=p4
line l4 sketch=s1 a=p4 b=p1
fix f1 sketch=s1 p=p1 at=[-230 -100]
fix f2 sketch=s1 p=p2 at=[70 -100]
fix f3 sketch=s1 p=p3 at=[70 100]
fix f4 sketch=s1 p=p4 at=[-230 100]
sketch s2 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point c0 sketch=s2 x=160 y=0
circle c1 sketch=s2 centre=c0 r=40
fix g1 sketch=s2 p=c0 at=[160 0]
radius r1 sketch=s2 circle=c1 r=40
extrude body sketch=s1 outer=l1 dir=[0 0 1] length=100
extrude post sketch=s2 outer=c1 dir=[0 0 1] length=150
"#;

/// The SR510 fixture scan, fused once.
pub fn scan() -> &'static ScanMesh {
    static S: OnceLock<ScanMesh> = OnceLock::new();
    S.get_or_init(|| {
        let (scene, intr, scale) = (Scene::bench(), fixture::bench_intrinsics(), DepthScale::D400_DEFAULT);
        let mut t = Tsdf::new(4.0, 12.0, Tol::DEFAULT).expect("volume");
        for k in 0..12u32 {
            let p = fixture::orbit(CENTRE, 600.0, 40.0 * DEG, k as f64 * 2.0 * PI / 12.0);
            let f = fixture::render_depth(&scene, &intr, scale, &p, &Noise::D435I, k as u64);
            t.integrate(&f, scale, &intr, &p).expect("frame integrates");
        }
        extract(&t).expect("surface")
    })
}

pub fn open(s: ScanMesh) -> Viewer {
    let doc = doc_core::read(DOC).expect("the document reads");
    Viewer::open_deviation(s, &doc, "fixture", SIZE, Preset::Una, None).expect("the design builds") // VUGFACEGDTREMEASURE (SR560): the fallback margin
}

// VUGFACEDEVIATIONJOURNAL (LEDGER SR550): the scan measured against the document the tree holds reads as the same
// document read from a path; an edit of the journal re-measures, and its undo measures as before.

/// The SR510 document opened as the face's journal, the fixture scan measured against it.
pub fn journal_viewer() -> Viewer {
    let doc = doc_core::read(DOC).expect("the document reads");
    let mut v = Viewer::open_doc(doc, "fixture", SIZE, Preset::Una).expect("the document opens");
    v.against_journal(scan().clone()).expect("the journal measures");
    v
}

// VUGFACEGDT (LEDGER SR553): a gdt callout on the plate top reads scan_core's flatness and its verdict on the corner;
// a FAIL tints the face's scan vertices in the band ramp's over colour; `gdt clear` removes the line and the tint.

/// The box's top: the `body/` face whose nominal (scan_core `gdt`) is a plane facing +z — `(face, name)`.
pub fn plate_top(map: &vug_view::deviation::Map) -> (u32, String) {
    let f = map
        .gdt
        .iter()
        .find(|f| map.names[f.face as usize].starts_with("body/") && matches!(f.nominal, scan_core::Nominal::Plane(p) if p.normal.z > 0.99))
        .expect("the plate top is a plane");
    (f.face, map.names[f.face as usize].clone())
}

// VUGFACEDEVIATIONSOLIDFAULT (LEDGER SR565): a replay failure no solid reads (an Op with no machine, a conflicting
// stroke in an unnamed sketch) is counted on the corner and the map still measures; a failure in a solid's sketch still
// refuses by line. `Viewer::open_scan` (`vug-view part.vug --scan scan.ply`) opens the part as the journal.

/// An Op on the post with no machine in the document: replay's `NoMachine`, no solid reads it.
pub const DRILL: &str = "drill o1 on=post points=[[160 0]] top=150 depth=10 peck=0 tool=1 feed=300 plunge=100 rpm=10000\n";

// VUGFACEGDTREMEASURE (LEDGER SR560): a callout and the datum frame survive a journal re-measure (re-read, re-tinted);
// the box datum frame A|B|C (the faces SR552's own test uses) moves the post's position line to scan_core's
// `position_in`; the margin argument changes the plate top's kept form vertices, and None is the constant.

/// The first `body/` plane face whose outward normal is within 8° of `n` (unit) — its name.
pub fn body_plane(map: &vug_view::deviation::Map, n: [f64; 3]) -> String {
    let f = map
        .gdt
        .iter()
        .find(|f| {
            map.names[f.face as usize].starts_with("body/")
                && matches!(f.nominal, scan_core::Nominal::Plane(p) if p.normal.x * n[0] + p.normal.y * n[1] + p.normal.z * n[2] > 0.99)
        })
        .unwrap_or_else(|| panic!("no body plane along {n:?}"));
    map.names[f.face as usize].clone()
}

/// The post's side: the `post/` face whose nominal is a cylinder — `(face, name)`.
pub fn post_side(map: &vug_view::deviation::Map) -> (u32, String) {
    let f = map
        .gdt
        .iter()
        .find(|f| map.names[f.face as usize].starts_with("post/") && matches!(f.nominal, scan_core::Nominal::Cylinder(_)))
        .expect("the post's side is a cylinder");
    (f.face, map.names[f.face as usize].clone())
}

/// The box datums: A the top (+z), B the -x side, C the -y side.
pub fn box_datums(map: &vug_view::deviation::Map) -> (String, String, String) {
    (body_plane(map, [0.0, 0.0, 1.0]), body_plane(map, [-1.0, 0.0, 0.0]), body_plane(map, [0.0, -1.0, 0.0]))
}
