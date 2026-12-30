// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10655): what is drawn does not change. Every page of the documents the tree has or its tests make, at two
//! sizes, against `digests.txt`: `name page dpi`, the picture under a hosted program's budget, the picture in AETHER.ELF's
//! room. The hosted column was compared with 48f9cd707's, before there were budgets: equal but for the lines named in
//! docs/dev/evidence/docsize/sites.txt. PDF_DIGESTS=1 prints the lines, PDF_DUMP=<folder> writes the documents.

mod common;
mod hostile;

use hostile::Contents;
use hostile::open::ROOM;
use pdf_core::font::{Fallback, GlyphSink};
use pdf_core::{Budget, Document};
use std::fmt::Write;

fn documents() -> Vec<(String, Vec<u8>)> {
    let mut v = Vec::new();
    match std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../crates/user-aether/doc/fixture.pdf")) {
        Ok(b) => v.push(("fixture".into(), b)),
        Err(e) => println!("NOT RUN pdf_core::digests::fixture: {e}"),
    }
    let b = common::everything();
    v.extend([("everything, a table", b.classic()), ("everything, a stream", b.compressed()), ("everything, both", b.hybrid())].map(|(n, b)| (n.into(), b)));
    for (name, make) in hostile::heavy() {
        let content: &[u8] = match name {
            "rgb" | "cmyk_16" | "lab" | "a_program_a_pixel" | "flate_rgb" | "predicted" | "masked" | "jpeg_scans" | "jpeg_noise" | "jbig2_generic" | "jbig2_refined"
            | "fax_noise" | "fax_white" | "jpx_one_tile" | "jpx_many_tiles" => b"400 90 -90 400 95 5 cm /a Do",
            "shadings" => b"/a sh",
            "glyphs" | "type_3_glyphs" => b"BT /f 40 Tf 1 0 0 1 9 300 Tm (Hamburgefonstiv aa@) Tj 1 Tr 90 9 -9 90 9 90 Tm (agQ) Tj ET",
            _ => continue,
        };
        let s = [format!("<</Length {}>>stream\n", content.len()).as_bytes(), content, b"\nendstream "].concat();
        v.push((name.into(), make().replace_contents(&s)));
    }
    v
}

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325u64, |h, &c| (h ^ c as u64).wrapping_mul(0x100000001b3))
}

#[test]
fn every_page_is_drawn_as_it_was() {
    let face = |n: &str| std::fs::read(format!("{}/../../../../fonts/{n}", env!("CARGO_MANIFEST_DIR")));
    let (Ok(sans), Ok(mono)) = (face("noto-sans/NotoSans-Variable.ttf"), face("jetbrains-mono/JetBrainsMono-Variable.ttf")) else {
        println!("NOT RUN pdf_core::every_page_is_drawn_as_it_was: the tree's fonts are not there");
        return;
    };
    let fb = Fallback { sans: Some(&sans), mono: Some(&mono), serif: None };
    let mut have = String::new();
    for (name, b) in documents() {
        if let Ok(dir) = std::env::var("PDF_DUMP") {
            std::fs::write(format!("{dir}/{}.pdf", name.replace([' ', ','], "_")), &b).unwrap();
        }
        let docs = [Budget::for_host(), ROOM].map(|limit| Document::parse(&b, &limit).unwrap_or_else(|e| panic!("{name}, {} bytes: {e}", b.len())));
        for page in 0..docs[0].page_count().unwrap() {
            for dpi in [72, 131] {
                write!(have, "{name} {page} {dpi}").unwrap();
                for d in &docs {
                    match d.page(page).unwrap().render(d, dpi as f64, &mut GlyphSink::new(d, fb)) {
                        Ok(r) => write!(have, " {:016x}{}", fnv(&r.pixmap.data), r.refused.iter().map(|r| format!("({r})")).collect::<String>()),
                        Err(e) => write!(have, " {e:?}"),
                    }
                    .unwrap();
                }
                have.push('\n');
            }
        }
    }
    if std::env::var_os("PDF_DIGESTS").is_some() {
        print!("{have}");
        return;
    }
    let want = include_str!("digests.txt");
    for (h, w) in have.lines().zip(want.lines()) {
        assert_eq!(h, w);
    }
    assert_eq!(have.lines().count(), want.lines().count());
}
