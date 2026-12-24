// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FILE-NOTE-NAMES (LEDGER SR1812): what the screen says of a scan, a picture or a tolerance it refuses: a sentence, whole, wrapped where the sheet is
//! narrower. The sentences are the cores' (scan_core and photo_core tests/words.rs list them all); here is where they stand.

mod deviation_common;
mod photo_common;

use photo_common::{opened, ph};
use photo_core::fixture::{PART_T, PART_W, Spec, side_png};
use scan_core::{Transform, Vec3};
use vug_view::deviation::{LINE_PX, corner, corner_origin, corner_rows, line_at};
use vug_view::{Viewer, photo, raster, view::Preset};

/// The scan of the box and its post, half a metre to one side of its design.
fn apart() -> Viewer {
    let t = Transform::from_translation(Vec3::new(500.0, 0.0, 0.0));
    let mut far = deviation_common::scan().clone();
    far.mesh.positions.iter_mut().for_each(|p| *p = t.apply_point(*p));
    let doc = doc_core::read(deviation_common::DOC).expect("reads");
    Viewer::open_deviation(far, &doc, "fixture", (640, 480), Preset::Una, None).expect("opens")
}

/// Whether `rows` stand painted in `col` where `at` puts each: painting them again changes nothing.
fn stand(fr: &raster::Frame, rows: &[String], col: u32, at: impl Fn(usize) -> (f32, f32)) -> bool {
    let mut again = raster::Frame { width: fr.width, height: fr.height, rgba: fr.rgba.clone(), inv_z: fr.inv_z.clone(), id: fr.id.clone() };
    for (k, r) in rows.iter().enumerate() {
        raster::text(&mut again, r, at(k).0, at(k).1, raster::rgba(col));
    }
    again.rgba == fr.rgba
}

fn write(v: &Viewer, name: &str) {
    let fr = raster::render(&v.model, &v.view);
    let png = pixel_core::png::encode::encode_rgba(fr.width, fr.height, &fr.rgba).expect("png");
    std::fs::write(format!("{}/../../docs/dev/evidence/wave36-seat/vugcross/frames/{name}.png", env!("CARGO_MANIFEST_DIR")), png).expect("write");
}

const APART: &str = "refused: the scan is nowhere near the design; check that it is this part, or start with the two nearer each other";
const NO_LINES: &str = "refused side: the paper's lines were not found; lay the part on squared paper, with its lines showing on every side, in even light";

#[test]
fn a_scan_that_does_not_lie_on_its_design_says_so_whole() {
    let v = apart();
    let m = v.view.deviation.as_ref().expect("a map");
    let lines = corner(m);
    assert_eq!(lines[0], APART);
    let w = corner_origin(&v.view, 640);
    let rows: Vec<String> = corner_rows(&lines, w).into_iter().filter(|r| r.0 == 0).map(|r| r.1).collect();
    assert!(rows.len() == 2 && rows.join(" ") == APART.to_uppercase() && rows.iter().all(|r| 12 + 8 * r.chars().count() <= 640), "{rows:?}");
    assert!(stand(&raster::render(&v.model, &v.view), &rows, palette_core::STATUS_CRITICAL, |k| line_at(w, &rows[k], k)), "painted");
    assert!(LINE_PX > 8.0, "one row under the other");
}

#[test]
fn a_side_photo_without_the_papers_lines_says_so_whole() {
    let mut v = opened();
    let e = photo::side(&mut v.view, &side_png(&Spec { grid: false, ..Spec::side() }, PART_W, PART_T), "side.png").unwrap_err();
    assert_eq!((e.as_str(), ph(&v).note.as_deref()), (NO_LINES, Some(NO_LINES)));
    let rows = photo::refusal_rows(&v.view);
    assert!(rows.len() == 2 && rows.join(" ") == NO_LINES.to_uppercase(), "{rows:?}");
    assert!(stand(&raster::render(&v.model, &v.view), &rows, vug_view::sketch::REFUSED, |k| (6.0, 480.0 - 30.0 - 12.0 * (2 - k) as f32)), "painted");
    // A file that is no picture, and a picture cut short.
    for (bytes, want) in [(&b"no picture at all"[..], "refused side: the file is no picture that is read here; save it as a PNG or a JPEG"),
        (&photo_core::fixture::photo_png()[..400], "refused side: the picture file is cut short; copy it again")] {
        assert_eq!(photo::side(&mut v.view, bytes, "x.png").unwrap_err(), want);
    }
}

/// A typed line's refusal stands whole over the line, its last row where the one row always was.
#[test]
fn a_typed_lines_refusal_stands_whole() {
    let doc = doc_core::read(deviation_common::DOC).expect("reads");
    let mut v = Viewer::open_deviation(deviation_common::scan().clone(), &doc, "fixture", (640, 480), Preset::Una, None).expect("opens");
    for (line, want, n) in [
        ("gdt a face of a name too long to stand in one row with what is said=flatness:1",
            "the design has no face called a face of a name too long to stand in one row with what is said; give a name as the report lists it", 2),
        ("gdt lid=roundness:1", "usage: gdt <face>=<kind>:<tol> | gdt clear; there is no tolerance called roundness; there are flatness, cylindricity, position and profile", 2),
        ("gdt lid=flatness:0", "usage: gdt <face>=<kind>:<tol> | gdt clear; a tolerance is a length above 0 mm, and this is 0; write one, as 0.2", 2),
    ] {
        assert!(v.key(":") && v.input(&bandy::SMessage::BrowserText(line.into())) && v.key("Return"));
        assert_eq!(v.view.entry.refused.as_deref(), Some(want));
        let rows = vugface_core::study::wrap(&want.to_uppercase(), (640 - 12) / 8);
        assert_eq!((rows.len(), rows.join(" ")), (n, want.to_uppercase()));
        let row = vug_view::journal::ROW_PX;
        assert!(stand(&raster::render(&v.model, &v.view), &rows, palette_core::STATUS_CRITICAL, |k| (6.0, 480.0 - 3.0 * row - row * (n - 1 - k) as f32)), "{rows:?}");
        assert!(v.key("Escape"));
    }
}

#[test]
#[ignore = "writes frames"]
fn frames_of_two_refusals() {
    write(&apart(), "scan-apart");
    let mut v = opened();
    let _ = photo::side(&mut v.view, &side_png(&Spec { grid: false, ..Spec::side() }, PART_W, PART_T), "side.png");
    write(&v, "side-no-lines");
}
