// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10650): the calls that take no budget (`Svg::parse`, `Svg::render_rgba`, `Renderer::new`,
//! `apply_css_filter`, `xml::Document::parse` and `parse_qualified`) are for the crates that other branches held when the
//! budget came. A new caller states its room; a caller that has gone is taken off the list, and when it is empty the calls go.

use std::path::Path;

/// QUEUE row SVGCALLERBUDGET.
const STILL: &[&str] = &[
    "unaos/libs/cad/mesh_core/src/threemf.rs",
    "unaos/libs/cad/photo_core/src/lib.rs",
    "unaos/libs/media/pixel_core/src/svg.rs",
    "unaos/libs/web/layout_core/src/effects.rs",
];
const DOORS: &[&str] = &["Svg::parse(", ".render_rgba(", "Renderer::new(", "apply_css_filter(", "Document::parse(", "Document::parse_qualified("];

fn walk(dir: &Path, found: &mut Vec<String>, root: &Path) {
    for e in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
        let name = e.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with('.') || name.starts_with("target") || e.is_symlink() || e.ends_with("unaos/libs/media/svg_core") {
            continue;
        }
        if e.is_dir() {
            walk(&e, found, root);
        } else if name.ends_with(".rs") {
            let Ok(s) = std::fs::read_to_string(&e) else { continue };
            // `Document::parse` is pdf_core's name too.
            if s.contains("svg_core") && DOORS.iter().any(|d| s.contains(d) && (!d.starts_with("Document") || s.contains("svg_core::xml"))) {
                found.push(e.strip_prefix(root).unwrap().to_string_lossy().into_owned());
            }
        }
    }
}

#[test]
fn no_new_caller_goes_without_a_budget() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../.."));
    let mut found = Vec::new();
    walk(root, &mut found, root);
    found.sort();
    assert_eq!(found, STILL, "callers of svg_core without a budget");
}
