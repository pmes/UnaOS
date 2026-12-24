// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The map of a scan that does not lie on its design: the coarse road, the view road and parts that look alike when
//! turned. Moved whole out of tests/deviation.rs, which keeps the map itself.

mod deviation_common;

use std::f64::consts::PI;
use std::sync::OnceLock;
use scan_core::fixture::{self, Noise, Scene};
use scan_core::{DepthScale, DeviationError, ScanMesh, Tol, Transform, Tsdf, Vec3, extract};
use vug_view::deviation::{BAND_MM, corner};
use vug_view::view::Preset; // VUGFACEDEVIATIONPICK (SR543): Button for the click
use vug_view::Viewer;

use deviation_common::{CENTRE, DEG, DOC, SIZE, scan};

// ---- VUGSCANDEVIATIONCOARSE (LEDGER SR615): a scan with no starting pose opens through the coarse road ----

/// The known pose the scan is carried by: a rigid transform with a rotation far outside the fine basin
/// (scan_core `fixture::orbit`'s camera frame, off a centre the part is not on).
fn known_pose() -> Transform {
    fixture::orbit(Vec3::new(100.0, -50.0, 30.0), 400.0, 25.0 * DEG, 70.0 * DEG)
}

/// `s` with only the vertices `keep` holds (normals and confidence carried, the triangles whose three vertices are kept
/// remapped), each carried by `pose`.
fn fragment(s: &ScanMesh, keep: impl Fn(Vec3) -> bool, pose: Transform) -> ScanMesh {
    let mut out = s.clone();
    let mut index = vec![u32::MAX; s.mesh.positions.len()];
    out.mesh.positions.clear();
    out.normals.clear();
    out.confidence.clear();
    for (i, &p) in s.mesh.positions.iter().enumerate() {
        if keep(p) {
            index[i] = out.mesh.positions.len() as u32;
            out.mesh.positions.push(pose.apply_point(p));
            out.normals.push(pose.apply_vector(s.normals.get(i).copied().unwrap_or(Vec3::ZERO)));
            out.confidence.push(s.confidence.get(i).copied().unwrap_or(1.0));
        }
    }
    out.mesh.triangles = s
        .mesh
        .triangles
        .iter()
        .filter_map(|t| {
            let m = [index[t[0] as usize], index[t[1] as usize], index[t[2] as usize]];
            if m.contains(&u32::MAX) { None } else { Some(m) }
        })
        .collect();
    out
}

#[test]
fn a_rotated_orbit_scan_opens_through_coarse_and_fine() {
    let doc = doc_core::read(DOC).expect("the document reads");
    let p = known_pose();
    let moved = fragment(scan(), |_| true, p);
    let (_, fine) = vug_view::deviation::open(&moved, &doc, BAND_MM, vug_view::deviation::GDT_MARGIN_MM).expect("the design builds");
    assert!(matches!(fine.result, Err(DeviationError::NoAlignment { .. })), "the identity road cannot reach it: {:?}", fine.result.as_ref().err());
    let (_, map) = vug_view::deviation::open_coarse(&moved, &doc, BAND_MM, vug_view::deviation::GDT_MARGIN_MM).expect("the design builds");
    let lines = corner(&map);
    println!("{}", lines.join("\n"));
    let trimmed = match map.road {
        scan_core::deviation::Road::CoarseFine { rms_mm } => rms_mm,
        other => panic!("expected the coarse start kept, got {other:?} ({:?})", map.result.as_ref().err()),
    };
    let d = map.result.as_ref().expect("coarse + fine aligns the rotated scan");
    let (_, home) = vug_view::deviation::open(scan(), &doc, BAND_MM, vug_view::deviation::GDT_MARGIN_MM).expect("the design builds");
    let h = home.result.as_ref().expect("the scan aligns from the identity");
    // The recovered pose carried back through P is the identity road's pose.
    let back = d.aligned.pose.compose(p);
    let err_deg = 2.0 * back.rot.dot(h.aligned.pose.rot).abs().min(1.0).acos() / DEG;
    let err_mm = [Vec3::new(-230.0, -100.0, 0.0), Vec3::new(70.0, 100.0, 100.0), Vec3::new(160.0, 0.0, 150.0)]
        .iter()
        .map(|&x| (back.apply_point(x) - h.aligned.pose.apply_point(x)).mag())
        .fold(0.0, f64::max);
    println!("coarse: rotated trimmed={trimmed:.3} rms={:.3} stats_rms={:.3} err_deg={err_deg:.4} err_mm={err_mm:.4}", d.aligned.rms_mm, d.stats.rms_mm);
    assert!(d.aligned.rms_mm < 1.0 && d.stats.rms_mm < 1.0, "the SR510 floor: aligned {} stats {}", d.aligned.rms_mm, d.stats.rms_mm);
    assert!(err_deg < 0.5 && err_mm < 1.0, "pose error {err_deg} deg {err_mm} mm");
    assert!(lines.contains(&format!("align=coarse+fine rms={trimmed:.3}")), "{lines:?}");
    assert!(map.on, "the map opens on");
}

#[test]
fn a_half_scan_fragment_refuses_coarse() {
    let doc = doc_core::read(DOC).expect("the document reads");
    let half = fragment(scan(), |v| v.y > 0.0, known_pose());
    let (_, map) = vug_view::deviation::open_coarse(&half, &doc, BAND_MM, vug_view::deviation::GDT_MARGIN_MM).expect("the design builds");
    let lines = corner(&map);
    println!("{}", lines.join("\n"));
    let rms = match map.road {
        scan_core::deviation::Road::CoarseRefused { rms_mm } => rms_mm,
        other => panic!("expected the coarse start refused, got {other:?}"),
    };
    println!("coarse: fragment refused rms={rms:.3}");
    assert!(rms > scan_core::AlignParams::DEFAULT.gate(2), "the floor: {rms}");
    assert!(matches!(map.result, Err(DeviationError::NoAlignment { pairs: 0, .. })), "{:?}", map.result.as_ref().err());
    assert!(!map.on && map.vertex.is_empty());
    assert_eq!(lines[0], "refused: the scan is nowhere near the design; check that it is this part, or start with the two nearer each other");
    assert!(lines.contains(&format!("align=coarse refused rms={rms:.3}")), "{lines:?}");
}

// ---- VUGFACEDEVIATIONPRBPOSES (LEDGER SR621): a tracked .prb opens on the coarse road ----
// Twelve D435i frames of the bench from the orbit's azimuths 0°..11° (1° a frame: the tracker's regime and span, tools/scan
// tests/scan.rs `a_tracked_prb_recording_fuses_without_poses`) written as a .prb through probe_core's writer: fuse_prb
// tracks them, so the mesh's world is frame 0's camera, and the face opens it through `open_road`'s coarse road against
// the UNMOVED document (the world frame). SR621 MEASURED the near-single-view scan's four principal-axis starts above the
// floor (four frames over 3° 18.668, twelve over 11° 19.144, gate(2) 9); VUGSCANDEVIATIONCOARSEVIEW (SR626) turned the
// refusal into the acceptance: the scan is a view of frame 0's camera, so scan_core `coarse_view`'s yaw sweep with its
// translation re-solved starts it and it opens `align=coarse+fine` at frame 0's true pose. The refusal witness of the
// coarse floor is SR615's `a_half_scan_fragment_refuses_coarse` (not a view, its road unchanged). A one-frame .prb stays
// on the identity road (no `align=` line).

/// VUGSCANDEVIATIONCOARSEVIEW (SR626): `frames` D435i frames of the bench at the orbit's azimuths 0°, 1°, .. written as
/// `<name>/track.prb` beside the document `<name>/part.vug` (and frame 0 alone as `one.prb`): the paths and frame 0's
/// true camera → world pose.
fn tracked_prb(name: &str, frames: u32) -> (String, String, String, Transform) {
    use scan_core::fuse::recording::{self, Record};
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).expect("the fixture dir");
    let b = fixture::bench_intrinsics();
    let k4 = [b.fx, b.fy, b.ppx, b.ppy];
    let intr = scan_core::Intrinsics::from_rect_params(b.width, b.height, k4); // what the record reads back
    let scale = DepthScale::from_micrometres(1000); // what the record's units read back
    let truth = |k: u32| fixture::orbit(CENTRE, 600.0, 40.0 * DEG, k as f64 * DEG);
    let rec = |k: u32| {
        let f = fixture::render_depth(&Scene::bench(), &intr, scale, &truth(k), &Noise::D435I, k as u64);
        Record::new(f, "replay:d435i", 1000, Some(k4)).expect("the record")
    };
    let (track, one, part) = (dir.join("track.prb"), dir.join("one.prb"), dir.join("part.vug"));
    std::fs::write(&track, recording::write(&(0..frames).map(&rec).collect::<Vec<_>>()).expect("the recording")).expect("the .prb is written");
    std::fs::write(&one, recording::write(&[rec(0)]).expect("the recording")).expect("the .prb is written");
    std::fs::write(&part, DOC).expect("the part is written");
    let s = |p: std::path::PathBuf| p.to_str().unwrap().to_string();
    (s(track), s(one), s(part), truth(0))
}

/// VUGSCANDEVIATIONCOARSEVIEW (SR626): the tracked .prb at `track` opened against `part` on the view road: SR615's four
/// starts above the floor (printed), the road kept under gate(2), the corner's `align=coarse+fine`, the fine alignment
/// under SR615's 1.0 mm floor and its pose frame 0's camera `truth0`. The corner lines.
fn opens_on_the_view_road(tag: &str, track: &str, part: &str, truth0: Transform) -> Vec<String> {
    let p = Viewer::open_against(track, part, SIZE, Preset::Una).expect("the .prb fuses and measures");
    let map = p.view.deviation.as_ref().expect("a map");
    let lp = corner(map);
    println!("{}", lp.join("\n"));
    let ap = scan_core::AlignParams::DEFAULT;
    let (s, design) = &*map.basis;
    let bvh = mesh_core::bvh::Bvh::build(&design.mesh);
    let four: Vec<f64> = scan_core::deviation::coarse(s, design, &bvh, &ap, Tol::DEFAULT).expect("four starts").iter().map(|x| x.1).collect();
    println!("{tag}: four-start rms={four:.3?} gate2={:.3}", ap.gate(2));
    assert!(four.iter().all(|r| *r > ap.gate(2)), "SR615's four starts refuse a near-single view: {four:?}");
    let rms = match map.road {
        scan_core::deviation::Road::CoarseFine { rms_mm } => rms_mm,
        other => panic!("expected the view road kept, got {other:?} ({:?})", map.result.as_ref().err()),
    };
    let d = map.result.as_ref().expect("the view road aligns the tracked scan");
    let back = truth0.invert().expect("a rigid pose");
    let err_deg = 2.0 * d.aligned.pose.rot.dot(truth0.rot).abs().min(1.0).acos() / DEG;
    let err_mm = [Vec3::new(-230.0, -100.0, 0.0), Vec3::new(70.0, 100.0, 100.0), Vec3::new(160.0, 0.0, 150.0)]
        .iter()
        .map(|&x| (d.aligned.pose.apply_point(back.apply_point(x)) - x).mag())
        .fold(0.0, f64::max);
    println!("{tag}: road=CoarseFine rms={rms:.3} aligned={:.3} stats_rms={:.3} err_deg={err_deg:.4} err_mm={err_mm:.4}", d.aligned.rms_mm, d.stats.rms_mm);
    assert!(rms <= ap.gate(2), "the floor: {rms}");
    assert!(d.aligned.rms_mm < 1.0 && d.stats.rms_mm < 1.0, "the SR510 floor: aligned {} stats {}", d.aligned.rms_mm, d.stats.rms_mm);
    assert!(err_deg < 1.0 && err_mm < 2.0, "pose error against frame 0's camera {err_deg} deg {err_mm} mm");
    assert!(lp.contains(&format!("align=coarse+fine rms={rms:.3}")), "{lp:?}");
    assert!(map.on, "the map opens on");
    lp
}

#[test]
fn a_tracked_prb_opens_on_the_coarse_road() {
    let (track, one, part, truth0) = tracked_prb("vugfacedeviationprbposes", 12);
    let (track, one, part) = (track.as_str(), one.as_str(), part.as_str());

    // The tracked .prb: the coarse road, SR615's starts refused, the view road's start kept and aligned.
    let lp = opens_on_the_view_road("prbposes", track, part, truth0);

    // The part opened as the journal with the tracked .prb: the same road, the same corner but the source line.
    let j = Viewer::open_scan(part, track, SIZE, Preset::Una).expect("the part opens with the tracked scan on the coarse road");
    let jm = j.view.deviation.as_ref().expect("a journal map");
    assert!(matches!(jm.road, scan_core::deviation::Road::CoarseFine { .. }), "{:?}", jm.road);
    let lj = corner(jm);
    assert_eq!(lj[..lj.len() - 1], lp[..], "the journal measures the tracked scan as the path road does");

    // The one-frame .prb: the identity road, no align line (against the world-frame document it reads NoAlignment).
    let o = Viewer::open_against(one, part, SIZE, Preset::Una).expect("the one-frame .prb fuses and measures");
    let om = o.view.deviation.as_ref().expect("a map");
    assert_eq!(om.road, scan_core::deviation::Road::Fine);
    let lo = corner(om);
    assert!(!lo.iter().any(|l| l.starts_with("align=")), "{lo:?}");
    assert!(matches!(om.result, Err(DeviationError::NoAlignment { .. })), "{:?}", om.result.as_ref().err());
    println!("prbposes: one-frame road=Fine");
}

// ---- VUGSCANDEVIATIONCOARSEVIEW (LEDGER SR626): the near-single-view start ----

#[test]
fn a_four_frame_tracked_prb_opens_on_the_view_road() {
    let (track, _, part, truth0) = tracked_prb("vugscandeviationcoarseview", 4);
    opens_on_the_view_road("coarseview", &track, &part, truth0);
}

// ---- VUGSCANROADWORDMARGIN (LEDGER SR637): the road's one word; a fused scan's margin is its volume's truncation ----
// The corner's `align=` and tools/scan's `road: ` lines spell scan_core's `Road::word` (the SR615 / SR626 / SR627 tests
// read the same bytes). A .prb opened by path (`open_against`) or as the journal's scan (`open_scan`) carries the fused
// volume's own `Tsdf::trunc_mm()` (scan_core `fuse::fuse_prb_volume`) as the map's gdt margin; no knob sets it today
// (VOXEL_MM x TRUNC_VOXELS = 12), so it reads EQUAL to the `GDT_MARGIN_MM` fallback, said so.

#[test]
fn a_fused_scan_opens_at_its_volumes_truncation() {
    use scan_core::deviation::Road;
    assert_eq!(Road::Fine.word(), None);
    assert_eq!(Road::CoarseFine { rms_mm: 1.25 }.word().as_deref(), Some("coarse+fine rms=1.250"));
    assert_eq!(Road::CoarseRefused { rms_mm: 9.5 }.word().as_deref(), Some("coarse refused rms=9.500"));

    let (_, one, part, _) = tracked_prb("vugscanroadwordmargin", 1);
    let bytes = std::fs::read(&one).expect("the .prb reads");
    let (_, tracked, trunc) = scan_core::fuse::fuse_prb_volume(&bytes, scan_core::tsdf::Knobs::OFF).expect("the .prb fuses");
    assert!(!tracked, "one frame fuses at the identity");
    let p = Viewer::open_against(&one, &part, SIZE, Preset::Una).expect("the .prb fuses and measures");
    let j = Viewer::open_scan(&part, &one, SIZE, Preset::Una).expect("the part opens with the .prb");
    let (pm, jm) = (p.view.deviation.as_ref().expect("a map"), j.view.deviation.as_ref().expect("a journal map"));
    println!("margin: fused trunc={trunc:.3} fallback={:.3} path={:.3} journal={:.3} equal today", vug_view::deviation::GDT_MARGIN_MM, pm.margin_mm, jm.margin_mm);
    assert_eq!(pm.margin_mm, trunc, "the path map's margin is the fused volume's truncation");
    assert_eq!(jm.margin_mm, trunc, "the journal map's margin is the fused volume's truncation");
    assert_eq!(trunc, vug_view::deviation::GDT_MARGIN_MM, "equal to the fallback today: no knob sets the face's truncation");
}

// ---- VUGSCANDEVIATIONCOARSESYM (LEDGER SR636): a design with near-equal principal moments starts from its pivot ----
// The bench's box made near-square (150 x 156 x 100) with a post r20 h60 on its top at (35, 40), on a 480 x 400 ground
// (the part ~35% of the scan, SR615's bench 36%): the design's middle and largest moments pair (0.671 / 0.880 against
// scan_core's COARSE_SYM_RATIO 0.83), so its in-plane axes are the post's, not the box's, and SR615's four signs land far
// from the truth (modelled 177 / 165 / 119 / 63°, its road accepting the 180° turn). scan_core `sym_or` hands
// `measure_coarse` SR626's sweep about the pivot (the smallest axis) and the scan carried by a known pose opens
// `align=coarse+fine` at the identity road's pose.

/// The near-square box and its post, built to the scene's dimensions (the post's sketch on the box's top).
const SYM_DOC: &str = r#"vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point p1 sketch=s1 x=-75 y=-78
point p2 sketch=s1 x=75 y=-78
point p3 sketch=s1 x=75 y=78
point p4 sketch=s1 x=-75 y=78
line l1 sketch=s1 a=p1 b=p2
line l2 sketch=s1 a=p2 b=p3
line l3 sketch=s1 a=p3 b=p4
line l4 sketch=s1 a=p4 b=p1
fix f1 sketch=s1 p=p1 at=[-75 -78]
fix f2 sketch=s1 p=p2 at=[75 -78]
fix f3 sketch=s1 p=p3 at=[75 78]
fix f4 sketch=s1 p=p4 at=[-75 78]
sketch s2 o=[0 0 100] z=[0 0 1] x=[1 0 0]
point c0 sketch=s2 x=35 y=40
circle c1 sketch=s2 centre=c0 r=20
fix g1 sketch=s2 p=c0 at=[35 40]
radius r1 sketch=s2 circle=c1 r=20
extrude body sketch=s1 outer=l1 dir=[0 0 1] length=100
extrude post sketch=s2 outer=c1 dir=[0 0 1] length=60
"#;

/// The near-square box's orbit scan (12 frames at 600 mm, 40° up, D435i noise), fused once in the design's world.
fn sym_scan() -> &'static ScanMesh {
    static S: OnceLock<ScanMesh> = OnceLock::new();
    S.get_or_init(|| {
        let scene = Scene {
            ground_centre: Vec3::ZERO,
            ground: [240.0, 200.0],
            boxes: vec![fixture::BoxPrim { min: Vec3::new(-75.0, -78.0, 0.0), max: Vec3::new(75.0, 78.0, 100.0) }],
            cylinders: vec![fixture::CylPrim { base: Vec3::new(35.0, 40.0, 100.0), radius: 20.0, height: 60.0 }],
        };
        let (intr, scale) = (fixture::bench_intrinsics(), DepthScale::D400_DEFAULT);
        let mut t = Tsdf::new(4.0, 12.0, Tol::DEFAULT).expect("volume");
        for k in 0..12u32 {
            let p = fixture::orbit(Vec3::new(0.0, 0.0, 50.0), 600.0, 40.0 * DEG, k as f64 * 2.0 * PI / 12.0);
            let f = fixture::render_depth(&scene, &intr, scale, &p, &Noise::D435I, k as u64);
            t.integrate(&f, scale, &intr, &p).expect("frame integrates");
        }
        extract(&t).expect("surface")
    })
}

#[test]
fn a_near_square_box_opens_on_the_sym_road() {
    let doc = doc_core::read(SYM_DOC).expect("the document reads");
    // SR615's known pose with a 50° turn about the box's z (the free yaw of its near-equal pair) first.
    let (s, c) = (50.0 * DEG).sin_cos();
    let yaw = fixture::from_axes(Vec3::new(c, s, 0.0), Vec3::new(-s, c, 0.0), Vec3::new(0.0, 0.0, 1.0), Vec3::ZERO);
    let p = known_pose().compose(yaw);
    let moved = fragment(sym_scan(), |_| true, p);
    let truth = p.invert().expect("a rigid pose");

    // Before: SR615's four sign starts do not span the truth.
    let (_, home) = vug_view::deviation::open(sym_scan(), &doc, BAND_MM, vug_view::deviation::GDT_MARGIN_MM).expect("the design builds");
    let h = home.result.as_ref().expect("the scan aligns from the identity");
    let (_, design) = &*home.basis;
    let ap = scan_core::AlignParams::DEFAULT;
    let bvh = mesh_core::bvh::Bvh::build(&design.mesh);
    let four: Vec<f64> = scan_core::deviation::coarse(&moved, design, &bvh, &ap, Tol::DEFAULT)
        .expect("four starts")
        .iter()
        .map(|x| 2.0 * x.0.rot.dot(truth.rot).abs().min(1.0).acos() / DEG)
        .collect();
    println!("coarsesym: four-start err_deg={four:.1?}");
    assert!(four.iter().all(|e| *e > 20.0), "SR615's four signs miss the near-square box's truth: {four:?}");

    // After: the pivot sweep starts it and the fine alignment lands on the identity road's pose.
    let (_, map) = vug_view::deviation::open_coarse(&moved, &doc, BAND_MM, vug_view::deviation::GDT_MARGIN_MM).expect("the design builds");
    let lines = corner(&map);
    println!("{}", lines.join("\n"));
    let rms = match map.road {
        scan_core::deviation::Road::CoarseFine { rms_mm } => rms_mm,
        other => panic!("expected the sym road kept, got {other:?} ({:?})", map.result.as_ref().err()),
    };
    let d = map.result.as_ref().expect("the sym road aligns the near-square box");
    let back = d.aligned.pose.compose(p);
    let err_deg = 2.0 * back.rot.dot(h.aligned.pose.rot).abs().min(1.0).acos() / DEG;
    let err_mm = [Vec3::new(-75.0, -78.0, 0.0), Vec3::new(75.0, 78.0, 100.0), Vec3::new(35.0, 40.0, 160.0)]
        .iter()
        .map(|&x| (back.apply_point(x) - h.aligned.pose.apply_point(x)).mag())
        .fold(0.0, f64::max);
    println!("coarsesym: road=CoarseFine rms={rms:.3} aligned={:.3} stats_rms={:.3} err_deg={err_deg:.4} err_mm={err_mm:.4}", d.aligned.rms_mm, d.stats.rms_mm);
    assert!(rms <= ap.gate(2), "the floor: {rms}");
    assert!(d.aligned.rms_mm < 1.0 && d.stats.rms_mm < 1.0, "the SR510 floor: aligned {} stats {}", d.aligned.rms_mm, d.stats.rms_mm);
    assert!(err_deg < 1.0 && err_mm < 2.0, "pose error {err_deg} deg {err_mm} mm");
    assert!(lines.contains(&format!("align=coarse+fine rms={rms:.3}")), "{lines:?}");
    assert!(map.on, "the map opens on");
}

// ---- VUGSCANCOARSESYMPIVOT (LEDGER SR642): the scan's own unique axis takes the design's pivot ----
// The bench's post r40 h150 with four pins r10 h40 at radius 75 (C4: the design's lateral moments equal, so its pivot
// is the LARGEST axis, the post's; a bare cylinder's spin is unconstrained in `align`) on a 360 x 310 ground (modelled
// 66% of the scan): the scan's unique axis is its SMALLEST, the ground normal, so SR636's same-index pairing laid the
// post on the ground's long axis (modelled every kept start 90° off, the road refused). scan_core `partner` picks the
// scan's own unique end and the sweep about the post's axis opens `align=coarse+fine` at the identity road's pose,
// compared modulo the pins' four 90° turns.

/// The post and its four pins, one sketch each, built to the scene's dimensions.
const PIVOT_DOC: &str = r#"vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point c1 sketch=s1 x=0 y=0
circle k1 sketch=s1 centre=c1 r=40
fix g1 sketch=s1 p=c1 at=[0 0]
radius r1 sketch=s1 circle=k1 r=40
extrude post sketch=s1 outer=k1 dir=[0 0 1] length=150
sketch s2 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point c2 sketch=s2 x=75 y=0
circle k2 sketch=s2 centre=c2 r=10
fix g2 sketch=s2 p=c2 at=[75 0]
radius r2 sketch=s2 circle=k2 r=10
extrude pin1 sketch=s2 outer=k2 dir=[0 0 1] length=40
sketch s3 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point c3 sketch=s3 x=0 y=75
circle k3 sketch=s3 centre=c3 r=10
fix g3 sketch=s3 p=c3 at=[0 75]
radius r3 sketch=s3 circle=k3 r=10
extrude pin2 sketch=s3 outer=k3 dir=[0 0 1] length=40
sketch s4 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point c4 sketch=s4 x=-75 y=0
circle k4 sketch=s4 centre=c4 r=10
fix g4 sketch=s4 p=c4 at=[-75 0]
radius r4 sketch=s4 circle=k4 r=10
extrude pin3 sketch=s4 outer=k4 dir=[0 0 1] length=40
sketch s5 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point c5 sketch=s5 x=0 y=-75
circle k5 sketch=s5 centre=c5 r=10
fix g5 sketch=s5 p=c5 at=[0 -75]
radius r5 sketch=s5 circle=k5 r=10
extrude pin4 sketch=s5 outer=k5 dir=[0 0 1] length=40
"#;

/// The post's orbit scan (12 frames at 600 mm, 40° up, D435i noise), fused once in the design's world.
fn pivot_scan() -> &'static ScanMesh {
    static S: OnceLock<ScanMesh> = OnceLock::new();
    S.get_or_init(|| post_scan([180.0, 155.0])) // VUGSCANCOARSESYMBOTHENDS (SR647): the scene lifted, the same floats
}

#[test]
fn a_post_on_its_ground_pivots_on_the_scan_s_own_axis() {
    post_pivots("coarsesympivot", pivot_scan()); // VUGSCANCOARSESYMBOTHENDS (SR647): the body lifted, its lines and asserts unchanged
}

// ---- VUGSCANCOARSESYMBOTHENDS (LEDGER SR647): a scan degenerate at both ends tries all three axes ----
// SR642's post with its four pins on a 240 x 220 ground: the fused scan is near-isotropic (measured 2610.1 / 2655.3 /
// 3076.3, ratios 0.983 / 0.863, both above scan_core's COARSE_SYM_RATIO 0.83) and its ground normal is its MIDDLE axis
// (4.1°), which neither end holds. scan_core `partner` hands `coarse_view` all three axes, one sweep each, the best
// four of the union into the refine loop, and the post opens `align=coarse+fine` as on SR642's ground.

/// The post and its pins on a ground of half-extents `ground` (12 frames at 600 mm, 40° up, D435i noise), fused in the
/// design's world (SR642's scene, lifted by SR647).
fn post_scan(ground: [f64; 2]) -> ScanMesh {
    let cyl = |x: f64, y: f64, radius: f64, height: f64| fixture::CylPrim { base: Vec3::new(x, y, 0.0), radius, height };
    let scene = Scene {
        ground_centre: Vec3::ZERO,
        ground,
        boxes: Vec::new(),
        cylinders: vec![cyl(0.0, 0.0, 40.0, 150.0), cyl(75.0, 0.0, 10.0, 40.0), cyl(0.0, 75.0, 10.0, 40.0), cyl(-75.0, 0.0, 10.0, 40.0), cyl(0.0, -75.0, 10.0, 40.0)],
    };
    let (intr, scale) = (fixture::bench_intrinsics(), DepthScale::D400_DEFAULT);
    let mut t = Tsdf::new(4.0, 12.0, Tol::DEFAULT).expect("volume");
    for k in 0..12u32 {
        let p = fixture::orbit(Vec3::new(0.0, 0.0, 75.0), 600.0, 40.0 * DEG, k as f64 * 2.0 * PI / 12.0);
        let f = fixture::render_depth(&scene, &intr, scale, &p, &Noise::D435I, k as u64);
        t.integrate(&f, scale, &intr, &p).expect("frame integrates");
    }
    extract(&t).expect("surface")
}

/// SR642's road check on `scan` (the post and its pins), its lines prefixed `tag`: the pivot sweep's best start within
/// 15° of the post's axis, then `align=coarse+fine` at the identity road's pose modulo the pins' four 90° turns.
fn post_pivots(tag: &str, scan: &ScanMesh) {
    let doc = doc_core::read(PIVOT_DOC).expect("the document reads");
    let p = known_pose();
    let moved = fragment(scan, |_| true, p);
    let up = Vec3::new(0.0, 0.0, 1.0);
    let axis_deg = |t: Transform, u: Vec3| t.apply_vector(up).dot(u).clamp(-1.0, 1.0).acos() / DEG;

    // The partner: the sweep about the post's axis (the design's largest, index 0) puts it on the scan's ground normal.
    let (_, home) = vug_view::deviation::open(scan, &doc, BAND_MM, vug_view::deviation::GDT_MARGIN_MM).expect("the design builds");
    let h = home.result.as_ref().expect("the scan aligns from the identity");
    let (_, design) = &*home.basis;
    let ap = scan_core::AlignParams::DEFAULT;
    let bvh = mesh_core::bvh::Bvh::build(&design.mesh);
    let starts = scan_core::deviation::coarse_view(&moved, design, &bvh, &ap, Tol::DEFAULT, scan_core::deviation::Sweep::About(0)).expect("the pivot sweep");
    let first = axis_deg(starts[0].0.compose(p), up);
    println!("{tag}: sweep-start axis_deg={first:.2} score={:.3}", starts[0].1);
    assert!(first < 15.0, "the sweep's best start carries the post's axis onto the ground normal: {first}");

    // The road: coarse + fine lands on the identity road's pose, modulo the pins' four 90° turns about the post.
    let (_, map) = vug_view::deviation::open_coarse(&moved, &doc, BAND_MM, vug_view::deviation::GDT_MARGIN_MM).expect("the design builds");
    let lines = corner(&map);
    println!("{}", lines.join("\n"));
    let rms = match map.road {
        scan_core::deviation::Road::CoarseFine { rms_mm } => rms_mm,
        other => panic!("expected the sym road kept, got {other:?} ({:?})", map.result.as_ref().err()),
    };
    let d = map.result.as_ref().expect("the sym road aligns the post");
    let back = d.aligned.pose.compose(p);
    let axis = axis_deg(back, h.aligned.pose.apply_vector(up));
    let (err_deg, err_mm) = (0..4)
        .map(|k| {
            let (s, c) = (k as f64 * PI / 2.0).sin_cos();
            let turn = fixture::from_axes(Vec3::new(c, s, 0.0), Vec3::new(-s, c, 0.0), up, Vec3::ZERO).compose(h.aligned.pose);
            let deg = 2.0 * back.rot.dot(turn.rot).abs().min(1.0).acos() / DEG;
            let mm = [Vec3::ZERO, Vec3::new(0.0, 0.0, 150.0), Vec3::new(75.0, 0.0, 40.0)]
                .iter()
                .map(|&x| (back.apply_point(x) - turn.apply_point(x)).mag())
                .fold(0.0, f64::max);
            (deg, mm)
        })
        .fold((f64::INFINITY, f64::INFINITY), |a, b| if b.0 < a.0 { b } else { a });
    println!("{tag}: road=CoarseFine rms={rms:.3} aligned={:.3} stats_rms={:.3} identity aligned={:.3} stats_rms={:.3} axis_deg={axis:.4} err_deg={err_deg:.4} err_mm={err_mm:.4}", d.aligned.rms_mm, d.stats.rms_mm, h.aligned.rms_mm, h.stats.rms_mm);
    assert!(rms <= ap.gate(2), "the floor: {rms}");
    // VUGSCANCOARSESYMBOTHENDS (SR647): the witness is the identity road's own map (a smaller ground's scan reads 1.08 at the
    // right pose); SR642's SR510 bound of 1.0 stays implied by its identity rms.
    assert!(d.aligned.rms_mm <= h.aligned.rms_mm + 0.05 && d.stats.rms_mm <= h.stats.rms_mm + 0.05, "the identity road's floor: aligned {} / {} stats {} / {}", d.aligned.rms_mm, h.aligned.rms_mm, d.stats.rms_mm, h.stats.rms_mm);
    assert!(axis < 1.0 && err_deg < 1.0 && err_mm < 2.0, "pose error: axis {axis} deg, {err_deg} deg {err_mm} mm modulo C4");
    assert!(lines.contains(&format!("align=coarse+fine rms={rms:.3}")), "{lines:?}");
    assert!(map.on, "the map opens on");
}

// ---- VUGSCANCOARSEVIEWORIGIN (LEDGER SR643): the view road's front test reads the carried camera ----
// A tracked .prb's mesh carries frame 0's camera (scan_core `fuse::camera`, read from the loop's poses: [0,0,0] in the
// tracked world) and keeps SR626's view road; the same mesh with its camera removed is refused that road (SR615's four
// starts, their refusal), and a mesh file (`scan_mesh`) carries none.

#[test]
fn a_scan_without_a_camera_is_refused_the_view_road() {
    use scan_core::deviation::{Road, Sweep, coarse, coarse_view, measure_coarse};
    let (track, _, part, _) = tracked_prb("vugscancoarsevieworigin", 4);
    let p = Viewer::open_against(&track, &part, SIZE, Preset::Una).expect("the .prb fuses and measures");
    let map = p.view.deviation.as_ref().expect("a map");
    let (s, design) = &*map.basis;
    assert_eq!(s.camera, Some(Vec3::ZERO), "the tracked world's frame-0 camera, read from the fuse's poses");
    let kept = match map.road {
        Road::CoarseFine { rms_mm } => rms_mm,
        other => panic!("expected the view road kept with the camera carried, got {other:?}"),
    };

    let ap = scan_core::AlignParams::DEFAULT;
    let bvh = mesh_core::bvh::Bvh::build(&design.mesh);
    let none = ScanMesh { camera: None, ..s.clone() };
    assert!(coarse_view(&none, design, &bvh, &ap, Tol::DEFAULT, Sweep::View).is_none(), "no camera, no view road");
    let least = coarse(&none, design, &bvh, &ap, Tol::DEFAULT).expect("four starts").iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
    let (road, r) = measure_coarse(&none, design, &ap, BAND_MM, Tol::DEFAULT);
    println!("vieworigin: camera={:?} road=CoarseFine rms={kept:.3} | camera=None view=None road={road:?} least-four={least:.3}", s.camera);
    assert_eq!(road, Road::CoarseRefused { rms_mm: least }, "SR615's road alone: its four starts' refusal");
    assert!(matches!(r, Err(DeviationError::NoAlignment { .. })), "{:?}", r.as_ref().err());

    assert_eq!(vug_view::deviation::scan_mesh(s.mesh.clone()).camera, None, "a mesh file carries no camera");
}

/// The post and its pins on a 240 x 220 ground, fused once.
fn ends_scan() -> &'static ScanMesh {
    static S: OnceLock<ScanMesh> = OnceLock::new();
    S.get_or_init(|| post_scan([120.0, 110.0]))
}

#[test]
fn a_post_on_a_near_isotropic_ground_tries_both_ends() {
    // The diagnostic (SR647's measure): the scan's spectrum, the ground normal's angle to each axis, the candidate list
    // partner's rule implies, and the kept starts of the union with their axis and score.
    let scan = ends_scan();
    let p = known_pose();
    let moved = fragment(scan, |_| true, p);
    let up = Vec3::new(0.0, 0.0, 1.0);
    let g = p.apply_vector(up);
    let (w, v) = scan_core::deviation::scan_spectrum(&moved.mesh).expect("a spectrum");
    let deg = |e: Vec3| e.dot(g).abs().min(1.0).acos() / DEG;
    println!("coarsesymbothends: spectrum w={w:.1?} ratios w0/w1={:.3} w1/w2={:.3} w0w2/w1^2={:.3} ground-normal deg to asc axes={:.1?}", w[0] / w[1], w[1] / w[2], w[0] * w[2] / (w[1] * w[1]), [deg(v[0]), deg(v[1]), deg(v[2])]);
    let r = scan_core::deviation::COARSE_SYM_RATIO;
    let both = w[0] >= r * w[1] && w[1] >= r * w[2];
    let one: usize = if w[0] * w[2] < w[1] * w[1] { 2 } else { 0 };
    let list: Vec<usize> = if both { vec![one, 2 - one, 1] } else { vec![one] };
    println!("coarsesymbothends: both-degenerate={both} candidates (frame index: 0 largest, 2 smallest)={list:?}");
    let doc = doc_core::read(PIVOT_DOC).expect("the document reads");
    let (_, home) = vug_view::deviation::open(scan, &doc, BAND_MM, vug_view::deviation::GDT_MARGIN_MM).expect("the design builds");
    let (_, design) = &*home.basis;
    let ap = scan_core::AlignParams::DEFAULT;
    let bvh = mesh_core::bvh::Bvh::build(&design.mesh);
    let starts = scan_core::deviation::coarse_view(&moved, design, &bvh, &ap, Tol::DEFAULT, scan_core::deviation::Sweep::About(0)).expect("the pivot sweep");
    for (k, s) in starts.iter().enumerate() {
        let a = s.0.compose(p).apply_vector(up).dot(up).clamp(-1.0, 1.0).acos() / DEG;
        println!("coarsesymbothends: kept[{k}] axis_deg={a:.2} score={:.3}", s.1);
    }
    post_pivots("coarsesymbothends", ends_scan());
}

// ---- VUGSCANCOARSESYMTHREE (LEDGER SR657): a near-cube's 24 basins scored ----
// A 200 x 210 x 220 box (z up) with ONE pin r15 h40 on its top at (55, 60) (off both centre lines: no box symmetry keeps
// it): the design's three moments are near-equal (both adjacent ratios above scan_core's COARSE_SYM_RATIO 0.83), so
// `pivot` is None and the road is SR615's four. The test scores the cube group's 24 basins (each a turn of the truth
// about the box centre) at the start and after SR615's wide refine under three scores: (1) the trimmed rms at keep 0.3
// (the start rank at gate(0), SR615's select at gate(2)), (2) the coverage of the design's surface points by the scan
// within BAND_MM, (3) that coverage over the design's non-symmetric points (found from the design's own moment frame,
// and with the box's frame as a hint for comparison); then the road's own candidates (`coarse_view` about each design
// axis) through the refine and each select. Every score goes through scan_core's public `align` / `deviations`.
// MEASURED (SR657, the refusal): every score ranks the true basin first at the basin and refined (trimmed 0.0543 against
// 0.0599 mm, coverage 0.8378 against 0.8213), the mark region is not found without the hint (the moment frame 8-13° off
// the box's), and the road's twelve kept starts hold the truth's three 180° twins but not the truth: the KEEP is owed
// (VUG-SCAN-DEVIATION-COARSE-SYM-THREE-KEEP), not a start score.

/// The near-cube and its pin, built to the scene's dimensions (the pin's sketch on the box's top).
const CUBE_DOC: &str = r#"vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point p1 sketch=s1 x=-100 y=-105
point p2 sketch=s1 x=100 y=-105
point p3 sketch=s1 x=100 y=105
point p4 sketch=s1 x=-100 y=105
line l1 sketch=s1 a=p1 b=p2
line l2 sketch=s1 a=p2 b=p3
line l3 sketch=s1 a=p3 b=p4
line l4 sketch=s1 a=p4 b=p1
fix f1 sketch=s1 p=p1 at=[-100 -105]
fix f2 sketch=s1 p=p2 at=[100 -105]
fix f3 sketch=s1 p=p3 at=[100 105]
fix f4 sketch=s1 p=p4 at=[-100 105]
sketch s2 o=[0 0 220] z=[0 0 1] x=[1 0 0]
point c0 sketch=s2 x=55 y=60
circle c1 sketch=s2 centre=c0 r=15
fix g1 sketch=s2 p=c0 at=[55 60]
radius r1 sketch=s2 circle=c1 r=15
extrude body sketch=s1 outer=l1 dir=[0 0 1] length=220
extrude pin sketch=s2 outer=c1 dir=[0 0 1] length=40
"#;

/// The near-cube's orbit scan (12 frames at 600 mm, 40° up, D435i noise), fused once in the design's world.
fn cube_scan() -> &'static ScanMesh {
    static S: OnceLock<ScanMesh> = OnceLock::new();
    S.get_or_init(|| {
        let scene = Scene {
            ground_centre: Vec3::ZERO,
            ground: [240.0, 200.0],
            boxes: vec![fixture::BoxPrim { min: Vec3::new(-100.0, -105.0, 0.0), max: Vec3::new(100.0, 105.0, 220.0) }],
            cylinders: vec![fixture::CylPrim { base: Vec3::new(55.0, 60.0, 220.0), radius: 15.0, height: 40.0 }],
        };
        let (intr, scale) = (fixture::bench_intrinsics(), DepthScale::D400_DEFAULT);
        let mut t = Tsdf::new(4.0, 12.0, Tol::DEFAULT).expect("volume");
        for k in 0..12u32 {
            let p = fixture::orbit(Vec3::new(0.0, 0.0, 110.0), 600.0, 40.0 * DEG, k as f64 * 2.0 * PI / 12.0);
            let f = fixture::render_depth(&scene, &intr, scale, &p, &Noise::D435I, k as u64);
            t.integrate(&f, scale, &intr, &p).expect("frame integrates");
        }
        extract(&t).expect("surface")
    })
}

/// The cube group: the 24 signed permutations of determinant +1 (the axis map k → s[k]·axis p[k]), the identity first.
fn cube_group() -> Vec<([usize; 3], [f64; 3])> {
    let perms: [([usize; 3], f64); 6] = [([0, 1, 2], 1.0), ([1, 2, 0], 1.0), ([2, 0, 1], 1.0), ([0, 2, 1], -1.0), ([2, 1, 0], -1.0), ([1, 0, 2], -1.0)];
    let signs: [[f64; 3]; 8] = [
        [1.0, 1.0, 1.0],
        [1.0, -1.0, -1.0],
        [-1.0, 1.0, -1.0],
        [-1.0, -1.0, 1.0],
        [-1.0, -1.0, -1.0],
        [-1.0, 1.0, 1.0],
        [1.0, -1.0, 1.0],
        [1.0, 1.0, -1.0],
    ];
    let mut out = Vec::new();
    for (p, parity) in perms {
        for s in signs {
            if parity * s[0] * s[1] * s[2] > 0.0 {
                out.push((p, s));
            }
        }
    }
    out
}

/// The turn of the frame (`u` right-handed, at `c`) by the group element `g`: c + Σ x_k u_k → c + Σ x_k s_k u_{p[k]}.
fn turn(u: [Vec3; 3], c: Vec3, g: ([usize; 3], [f64; 3])) -> Transform {
    let (p, s) = g;
    let f = fixture::from_axes(u[0], u[1], u[2], c);
    let to = fixture::from_axes(u[p[0]] * s[0], u[p[1]] * s[1], u[p[2]] * s[2], c);
    to.compose(f.invert().expect("a rigid frame"))
}

/// An area-stratified lattice over `mesh`'s triangles (m² cell centroids a triangle, m = ceil(√area / spacing)), each
/// point with its triangle's normal, as a ScanMesh with no triangles; and each point's area weight.
fn surface_points(mesh: &mesh_core::Mesh, spacing: f64, like: &ScanMesh) -> (ScanMesh, Vec<f64>) {
    let normals = mesh.normals_face(Tol::DEFAULT);
    let (mut pos, mut nrm, mut w) = (Vec::new(), Vec::new(), Vec::new());
    for t in 0..mesh.triangles.len() {
        let Some([a, b, c]) = mesh.corners(t) else { continue };
        let n = normals[t];
        let area = (b - a).cross(c - a).mag() * 0.5;
        if !(area > 0.0) || n.mag_sq() == 0.0 {
            continue;
        }
        let m = ((area.sqrt() / spacing).ceil() as usize).max(1);
        let (mf, each) = (m as f64, area / (m * m) as f64);
        for i in 0..m {
            for j in 0..m - i {
                for (d, ok) in [(1.0 / 3.0, true), (2.0 / 3.0, i + j + 1 < m)] {
                    if !ok {
                        continue;
                    }
                    let (u, v) = ((i as f64 + d) / mf, (j as f64 + d) / mf);
                    pos.push(a + (b - a) * u + (c - a) * v);
                    nrm.push(n);
                    w.push(each);
                }
            }
        }
    }
    let n = pos.len();
    let mut s = like.clone();
    s.mesh = mesh_core::Mesh { positions: pos, triangles: Vec::new() };
    s.normals = nrm;
    s.confidence = vec![1.0; n];
    s.frames = 1;
    s.camera = None;
    (s, w)
}

/// Which of `pts` (carried by `to_target`) lie within BAND_MM of `target` with agreeing normals (cosine `cos`):
/// scan_core `deviations` with the points as the scan.
fn covered(pts: &ScanMesh, target: &scan_core::Design, tbvh: &mesh_core::bvh::Bvh, to_target: Transform, cos: f64) -> Vec<bool> {
    let ap = scan_core::AlignParams { normal_cos: cos, ..scan_core::AlignParams::DEFAULT };
    let a = scan_core::Aligned { pose: to_target, rms_mm: 0.0, pairs: 0, iters: 0 };
    scan_core::deviations(pts, target, tbvh, a, &ap, BAND_MM, Tol::DEFAULT)
        .per_vertex
        .iter()
        .map(|d| matches!(d, Some(x) if x.abs() <= BAND_MM))
        .collect()
}

/// The area-weighted fraction of `hit` over `region` (all points when None); NaN on an empty region.
fn frac(w: &[f64], hit: &[bool], region: Option<&[bool]>) -> f64 {
    let (mut s, mut t) = (0.0, 0.0);
    for k in 0..w.len() {
        if region.map_or(true, |r| r[k]) {
            t += w[k];
            if hit[k] {
                s += w[k];
            }
        }
    }
    if t > 0.0 { s / t } else { f64::NAN }
}

/// The trimmed rms of the scan at `pose` from `deviations` at `gate` (σ = gate / 6): an unpaired vertex at the gate,
/// the RMS of the best ceil(`keep`·n).
fn trim(scan: &ScanMesh, design: &scan_core::Design, bvh: &mesh_core::bvh::Bvh, pose: Transform, gate: f64, keep: f64) -> f64 {
    let ap = scan_core::AlignParams { sigma_mm: gate / 6.0, ..scan_core::AlignParams::DEFAULT };
    let a = scan_core::Aligned { pose, rms_mm: 0.0, pairs: 0, iters: 0 };
    let mut r: Vec<f64> = scan_core::deviations(scan, design, bvh, a, &ap, BAND_MM, Tol::DEFAULT).per_vertex.iter().map(|d| d.map_or(gate, f64::abs)).collect();
    if r.is_empty() {
        return f64::INFINITY;
    }
    r.sort_by(|a, b| a.total_cmp(b));
    let k = ((r.len() as f64 * keep).ceil() as usize).clamp(1, r.len());
    (r[..k].iter().map(|x| x * x).sum::<f64>() / k as f64).sqrt()
}

/// The weighted principal frame of `pts` (x the largest axis, y the middle, x × y), its centroid and the eigenvalues
/// ascending (geom_core `jacobi_sym`, the moment road's).
fn frame_of(pts: &[Vec3], w: &[f64]) -> ([Vec3; 3], Vec3, [f64; 3]) {
    let tw: f64 = w.iter().sum();
    let mut c = Vec3::ZERO;
    for (q, &wk) in pts.iter().zip(w) {
        c = c + *q * (wk / tw);
    }
    let mut m = [0.0f64; 9];
    for (q, &wk) in pts.iter().zip(w) {
        let d = *q - c;
        let x = [d.x, d.y, d.z];
        for r in 0..3 {
            for k in 0..3 {
                m[r * 3 + k] += wk / tw * x[r] * x[k];
            }
        }
    }
    let (ev, v) = geom_core::linalg::jacobi_sym(&m, 3);
    let col = |j: usize| Vec3::new(v[j], v[3 + j], v[6 + j]).normalize().unwrap_or(Vec3::ZERO);
    let (x, y) = (col(2), col(1));
    ([x, y, x.cross(y)], c, [ev[0], ev[1], ev[2]])
}

/// The design's non-symmetric points from the frame (`u`, `c`): every group element but the identity whose self-coverage
/// f(R) (the design's points turned onto the design within the band) is at least 0.9 is a found symmetry; the region is
/// the points some found symmetry leaves uncovered. None when no symmetry is found.
fn mark_region(pts: &ScanMesh, w: &[f64], design: &scan_core::Design, bvh: &mesh_core::bvh::Bvh, u: [Vec3; 3], c: Vec3, tag: &str) -> Option<Vec<bool>> {
    let mut region = vec![false; w.len()];
    let (mut found, mut fs) = (0u32, Vec::new());
    for (k, g) in cube_group().into_iter().enumerate().skip(1) {
        let hit = covered(pts, design, bvh, turn(u, c, g), 0.5);
        let f = frac(w, &hit, None);
        fs.push(format!("{k}:{f:.3}"));
        if f >= 0.9 {
            found += 1;
            for (r, h) in region.iter_mut().zip(&hit) {
                if !*h {
                    *r = true;
                }
            }
        }
    }
    println!("coarsesymthree: self-symmetry {tag}: f(R)=[{}] found={found} region_area_frac={:.4}", fs.join(" "), frac(w, &region, None));
    if found > 0 { Some(region) } else { None }
}

/// The scores of the scan at `pose` (scan → design), gate `gate`: [(1) trimmed keep 0.3, trimmed keep 1.0, (2) coverage
/// cos 0.5, coverage unchecked, (3) mark coverage found, mark coverage hinted].
fn cube_scores(scan: &ScanMesh, design: &scan_core::Design, bvh: &mesh_core::bvh::Bvh, pts: &ScanMesh, w: &[f64], target: &scan_core::Design, tbvh: &mesh_core::bvh::Bvh, found: Option<&[bool]>, hint: Option<&[bool]>, pose: Transform, gate: f64) -> [f64; 6] {
    let inv = pose.invert().expect("a rigid pose");
    let c5 = covered(pts, target, tbvh, inv, 0.5);
    let cu = covered(pts, target, tbvh, inv, -2.0);
    let m = |r: Option<&[bool]>| r.map_or(f64::NAN, |r| frac(w, &c5, Some(r)));
    [trim(scan, design, bvh, pose, gate, 0.3), trim(scan, design, bvh, pose, gate, 1.0), frac(w, &c5, None), frac(w, &cu, None), m(found), m(hint)]
}

/// The true basin's (row 0) rank in column `col` (1 = best; lower or higher better), and the best other row's value.
fn true_rank(rows: &[[f64; 12]], col: usize, lower: bool) -> (usize, f64) {
    let v0 = rows[0][col];
    let others = rows.iter().skip(1).map(|r| r[col]).filter(|x| x.is_finite());
    let best = others.clone().fold(if lower { f64::INFINITY } else { f64::NEG_INFINITY }, |b, x| if lower { b.min(x) } else { b.max(x) });
    if !v0.is_finite() {
        return (rows.len(), best);
    }
    (1 + others.filter(|&x| if lower { x < v0 } else { x > v0 }).count(), best)
}

#[test]
fn a_near_cube_s_basins_scored() {
    let doc = doc_core::read(CUBE_DOC).expect("the document reads");
    // SR615's known pose with a 35° turn about the box's z first.
    let (s, c) = (35.0 * DEG).sin_cos();
    let yaw = fixture::from_axes(Vec3::new(c, s, 0.0), Vec3::new(-s, c, 0.0), Vec3::new(0.0, 0.0, 1.0), Vec3::ZERO);
    let p = known_pose().compose(yaw);
    let moved = fragment(cube_scan(), |_| true, p);
    let truth = p.invert().expect("a rigid pose");
    let tol = Tol::DEFAULT;
    let ang = |a: Transform, b: Transform| 2.0 * a.rot.dot(b.rot).abs().min(1.0).acos() / DEG;
    let err = |pose: Transform| {
        let back = pose.compose(p);
        let mm = [Vec3::new(-100.0, -105.0, 0.0), Vec3::new(100.0, 105.0, 220.0), Vec3::new(55.0, 60.0, 260.0)]
            .iter()
            .map(|&x| (back.apply_point(x) - x).mag())
            .fold(0.0, f64::max);
        (ang(back, Transform::IDENTITY), mm)
    };

    let (_, home) = vug_view::deviation::open(cube_scan(), &doc, BAND_MM, vug_view::deviation::GDT_MARGIN_MM).expect("the design builds");
    match home.result.as_ref() {
        Ok(h) => println!("coarsesymthree: identity road rms={:.3} off_identity_deg={:.4}", h.aligned.rms_mm, ang(h.aligned.pose, Transform::IDENTITY)),
        Err(e) => println!("coarsesymthree: identity road refused {e:?}"),
    }
    let (_, design) = &*home.basis;
    let ap = scan_core::AlignParams::DEFAULT;
    let wide = scan_core::AlignParams { sigma_mm: ap.sigma_mm * scan_core::deviation::COARSE_WIDEN, max_points: ap.max_points.min(scan_core::deviation::COARSE_POINTS), ..ap };
    let bvh = mesh_core::bvh::Bvh::build(&design.mesh);
    let (pts, w) = surface_points(&design.mesh, 4.0, &moved);
    let target = scan_core::Design::new(moved.mesh.clone(), vec![0; moved.mesh.triangles.len()], 1).expect("the scan as a one-face design");
    let tbvh = mesh_core::bvh::Bvh::build(&target.mesh);
    let group = cube_group();
    let ex = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0)];
    let centre = Vec3::new(0.0, 0.0, 110.0);

    // The design is three-equal; its own moment frame against the box's.
    let (mu, mc, mw) = frame_of(&pts.mesh.positions, &w);
    let tilt: Vec<f64> = mu.iter().map(|a| ex.iter().map(|e| a.dot(*e).abs()).fold(0.0, f64::max).min(1.0).acos() / DEG).collect();
    let ones = vec![1.0; moved.mesh.positions.len()];
    let (_, _, sw) = frame_of(&moved.mesh.positions, &ones);
    println!(
        "coarsesymthree: design points={} eig={:.1?} ratios={:.3}/{:.3} axis_tilt_deg={tilt:.2?} centroid={:.2?} | scan vertices={} ratios={:.3}/{:.3}",
        w.len(),
        mw,
        mw[0] / mw[1],
        mw[1] / mw[2],
        [mc.x, mc.y, mc.z],
        moved.mesh.positions.len(),
        sw[0] / sw[1],
        sw[1] / sw[2]
    );
    let r = scan_core::deviation::COARSE_SYM_RATIO;
    assert!(mw[0] >= r * mw[1] && mw[1] >= r * mw[2], "the near-cube is three-equal: {mw:?}");
    assert_eq!(group.len(), 24, "the cube group");
    let found = mark_region(&pts, &w, design, &bvh, mu, mc, "moment-frame");
    let hint = mark_region(&pts, &w, design, &bvh, ex, centre, "box-hint");

    // T1: the 24 basins, at the start and refined.
    let basins: Vec<Transform> = group.iter().map(|&g| turn(ex, centre, g).compose(truth)).collect();
    let mut rows: Vec<[f64; 12]> = Vec::new();
    println!("coarsesymthree: T1 basin perm signs turn_deg | start: t30@g0 t100@g0 cov cov_unc mark_found mark_hint | refined: drift_deg t30@g2 t100@g2 cov cov_unc mark_found mark_hint");
    for (k, (&g, &start)) in group.iter().zip(&basins).enumerate() {
        let a = cube_scores(&moved, design, &bvh, &pts, &w, &target, &tbvh, found.as_deref(), hint.as_deref(), start, ap.gate(0));
        let (b, drift) = match scan_core::align(&moved, design, &bvh, start, &wide, tol) {
            Ok(x) => (cube_scores(&moved, design, &bvh, &pts, &w, &target, &tbvh, found.as_deref(), hint.as_deref(), x.pose, ap.gate(2)), ang(x.pose, start)),
            Err(_) => ([f64::NAN; 6], f64::NAN),
        };
        println!(
            "coarsesymthree: T1 {k:2} {:?} {:?} {:6.1} | {:7.3} {:7.3} {:.4} {:.4} {:.4} {:.4} | {:6.2} {:7.3} {:7.3} {:.4} {:.4} {:.4} {:.4}",
            g.0,
            g.1,
            ang(basins[k], truth),
            a[0], a[1], a[2], a[3], a[4], a[5],
            drift,
            b[0], b[1], b[2], b[3], b[4], b[5]
        );
        let mut row = [0.0; 12];
        row[..6].copy_from_slice(&a);
        row[6..].copy_from_slice(&b);
        rows.push(row);
    }
    let names = ["start t30@g0", "start t100@g0", "start cov", "start cov_unc", "start mark_found", "start mark_hint", "refined t30@g2", "refined t100@g2", "refined cov", "refined cov_unc", "refined mark_found", "refined mark_hint"];
    for (col, name) in names.iter().enumerate() {
        let lower = col % 6 < 2;
        let (rank, best) = true_rank(&rows, col, lower);
        println!("coarsesymthree: true-rank {name}: {rank} of 24 (true {:.4}, best other {:.4})", rows[0][col], best);
    }

    // T2: the road's own candidates (each design axis on the scan's partner end), refined and selected.
    let nearest = |t: Transform| basins.iter().enumerate().map(|(k, b)| (k, ang(t, *b))).fold((0usize, f64::INFINITY), |m, x| if x.1 < m.1 { x } else { m });
    let mut refined: Vec<(Transform, [f64; 6])> = Vec::new();
    for i in 0..3usize {
        let starts = scan_core::deviation::coarse_view(&moved, design, &bvh, &ap, tol, scan_core::deviation::Sweep::About(i)).unwrap_or_default();
        for (t, score) in starts {
            let (k, a) = nearest(t);
            match scan_core::align(&moved, design, &bvh, t, &wide, tol) {
                Ok(x) => {
                    let sc = cube_scores(&moved, design, &bvh, &pts, &w, &target, &tbvh, found.as_deref(), hint.as_deref(), x.pose, ap.gate(2));
                    let (kr, ar) = nearest(x.pose);
                    println!("coarsesymthree: T2 about={i} start basin={k} off={a:.1} score={score:.3} -> refined basin={kr} off={ar:.2} t30={:.3} t100={:.3} cov={:.4} cov_unc={:.4} mark_found={:.4} mark_hint={:.4}", sc[0], sc[1], sc[2], sc[3], sc[4], sc[5]);
                    refined.push((x.pose, sc));
                }
                Err(e) => println!("coarsesymthree: T2 about={i} start basin={k} off={a:.1} score={score:.3} -> refused {e:?}"),
            }
        }
    }
    for (name, col, lower) in [("(1) t30@g2", 0usize, true), ("(2) cov", 2, false), ("(2u) cov_unc", 3, false), ("(3h) mark_hint", 5, false)] {
        let mut best: Option<(Transform, f64)> = None;
        for &(pose, sc) in &refined {
            let v = sc[col];
            if v.is_finite() && best.map_or(true, |(_, b)| if lower { v < b } else { v > b }) {
                best = Some((pose, v));
            }
        }
        match best {
            Some((pose, v)) => match scan_core::align(&moved, design, &bvh, pose, &ap, tol) {
                Ok(f) => {
                    let (deg, mm) = err(f.pose);
                    println!("coarsesymthree: T2 select {name}: value={v:.4} basin={} -> aligned rms={:.3} err_deg={deg:.3} err_mm={mm:.3}", nearest(pose).0, f.rms_mm);
                }
                Err(e) => println!("coarsesymthree: T2 select {name}: value={v:.4} basin={} -> refused {e:?}", nearest(pose).0),
            },
            None => println!("coarsesymthree: T2 select {name}: no candidate"),
        }
    }

    // Today: SR615's four starts on the coarse road.
    let (_, map) = vug_view::deviation::open_coarse(&moved, &doc, BAND_MM, vug_view::deviation::GDT_MARGIN_MM).expect("the design builds");
    match map.result.as_ref() {
        Ok(d) => {
            let (deg, mm) = err(d.aligned.pose);
            println!("coarsesymthree: today road={:?} aligned={:.3} err_deg={deg:.3} err_mm={mm:.3} basin={}", map.road, d.aligned.rms_mm, nearest(d.aligned.pose).0);
        }
        Err(e) => println!("coarsesymthree: today road={:?} refused {e:?}", map.road),
    }
}

// ---- VUGSCANCOARSESYMTHREEKEEP (LEDGER SR659): a near-cube keeps every near-tie start and aligns ----
// SR657's near-cube, carried by SR657's pose (SR615's known pose after a 35° yaw), opened on the coarse road: the design
// is three-equal, so `measure_coarse` takes scan_core's `three_or` (every start of the three About sweeps whose keep-0.3
// rank is within gate(2) of the best). The test prints all 72 swept starts (pivot axis, rank, score, nearest cube-group
// basin and its angle, kept), then the road; the decision rule, fixed before the run: the truth basin (0) has a kept
// start and the road aligns within 1° and 2 mm of the truth.

#[test]
fn a_near_cube_aligns_on_the_three_equal_road() {
    use scan_core::deviation::{COARSE_VIEW_KEEP, Road, Sweep, first_refine, swept}; // VUGSCANCOARSESYMTHREECOST (SR667): the first refine's seam
    let doc = doc_core::read(CUBE_DOC).expect("the document reads");
    let (s, c) = (35.0 * DEG).sin_cos();
    let yaw = fixture::from_axes(Vec3::new(c, s, 0.0), Vec3::new(-s, c, 0.0), Vec3::new(0.0, 0.0, 1.0), Vec3::ZERO);
    let p = known_pose().compose(yaw);
    let moved = fragment(cube_scan(), |_| true, p);
    let truth = p.invert().expect("a rigid pose");
    let ang = |a: Transform, b: Transform| 2.0 * a.rot.dot(b.rot).abs().min(1.0).acos() / DEG;
    let err = |pose: Transform| {
        let back = pose.compose(p);
        let mm = [Vec3::new(-100.0, -105.0, 0.0), Vec3::new(100.0, 105.0, 220.0), Vec3::new(55.0, 60.0, 260.0)]
            .iter()
            .map(|&x| (back.apply_point(x) - x).mag())
            .fold(0.0, f64::max);
        (ang(back, Transform::IDENTITY), mm)
    };
    let ex = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0)];
    let basins: Vec<Transform> = cube_group().into_iter().map(|g| turn(ex, Vec3::new(0.0, 0.0, 110.0), g).compose(truth)).collect();
    let nearest = |t: Transform| basins.iter().enumerate().map(|(k, b)| (k, ang(t, *b))).fold((0usize, f64::INFINITY), |m, x| if x.1 < m.1 { x } else { m });

    // The diagnostic: the 72 swept starts and the near-tie window, as `three_or` reads them.
    let (_, home) = vug_view::deviation::open(cube_scan(), &doc, BAND_MM, vug_view::deviation::GDT_MARGIN_MM).expect("the design builds");
    let (_, design) = &*home.basis;
    let ap = scan_core::AlignParams::DEFAULT;
    let bvh = mesh_core::bvh::Bvh::build(&design.mesh);
    let mut all: Vec<(usize, f64, Transform, f64)> = Vec::new();
    for i in 0..3usize {
        for (rank, t, score) in swept(&moved, design, &bvh, &ap, Tol::DEFAULT, Sweep::About(i)).unwrap_or_default() {
            all.push((i, rank, t, score));
        }
    }
    let best = all.iter().map(|s| s.1).fold(f64::INFINITY, f64::min);
    let k = ap.gate(2);
    let mut kept_truth = false;
    let mut kept = 0usize;
    for &(i, rank, t, score) in &all {
        let (b, off) = nearest(t);
        let keep = rank <= best + k;
        kept += keep as usize;
        kept_truth |= keep && b == 0;
        println!("coarsesymthreekeep: start axis={i} rank={rank:.3} score={score:.3} basin={b} off={off:.1} kept={keep}");
    }

    // VUGSCANCOARSESYMTHREECOST (SR667): `three_or`'s window (the 72 by rank, the first on a tie, within best + gate(2))
    // through the cheap first refine; the best COARSE_VIEW_KEEP distinct go into the full refine. The decision rule,
    // fixed before the run: the truth basin among them, the full count at most COARSE_VIEW_KEEP, the road below within
    // 1° / 2 mm.
    let mut window: Vec<(f64, Transform, f64)> = all.iter().map(|&(_, rank, t, score)| (rank, t, score)).collect();
    window.sort_by(|a, b| a.0.total_cmp(&b.0));
    let window: Vec<(Transform, f64)> = window.into_iter().filter(|s| s.0 <= best + k).map(|(_, t, s)| (t, s)).collect();
    let first = first_refine(&moved, design, &bvh, &ap, Tol::DEFAULT, &window);
    let mut full = 0usize;
    let mut full_truth = false;
    for (n, &(select, t, _)) in first.iter().enumerate() {
        let (b, off) = nearest(t);
        let into = n < COARSE_VIEW_KEEP;
        full += into as usize;
        full_truth |= into && b == 0;
        println!("coarsesymthreecost: first select={select:.4} basin={b} off={off:.2} full={into}");
    }

    // The road.
    let (_, map) = vug_view::deviation::open_coarse(&moved, &doc, BAND_MM, vug_view::deviation::GDT_MARGIN_MM).expect("the design builds");
    let d = map.result.as_ref().expect("the three-equal road aligns");
    let (deg, mm) = err(d.aligned.pose);
    println!(
        "coarsesymthreekeep: kept={kept} of {} best={best:.3} K={k:.3} first={} full={full} road={:?} aligned={:.3} err_deg={deg:.3} err_mm={mm:.3} basin={}",
        all.len(),
        first.len(),
        map.road,
        d.aligned.rms_mm,
        nearest(d.aligned.pose).0
    );
    assert_eq!(all.len(), 72, "three sweeps of 2 x 12 starts");
    assert!(kept_truth, "the truth basin has a kept start");
    assert!(full_truth, "the truth basin is among the full refines"); // VUGSCANCOARSESYMTHREECOST (SR667)
    assert!(full >= 1 && full <= COARSE_VIEW_KEEP, "full refines {full}"); // VUGSCANCOARSESYMTHREECOST (SR667)
    assert!(matches!(map.road, Road::CoarseFine { .. }), "{:?}", map.road);
    assert!(deg <= 1.0 && mm <= 2.0, "pose error {deg} deg {mm} mm");
}
