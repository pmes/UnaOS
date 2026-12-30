// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10655): what the hostile documents of `tests/hostile` cost in AETHER.ELF's room, each call timed: the
//! figures behind `budget::cost`. `cargo run --release -p pdf_core --example pdfcost [name or file]`; DUMP=<folder>
//! writes them there.

#[path = "../tests/hostile/mod.rs"]
mod hostile;

use pdf_core::font::{Fallback, GlyphSink};
use pdf_core::Document;
use std::time::Instant;

fn main() {
    let only = std::env::args().nth(1);
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    if let Some(b) = only.as_deref().and_then(|p| std::fs::read(p).ok()) {
        files.push((only.clone().unwrap(), b));
    } else {
        files.extend(hostile::cases().into_iter().chain(hostile::heavy()).filter(|c| only.as_deref().is_none_or(|o| c.0.contains(o))).map(|c| (c.0.into(), c.1())));
    }
    let mut worst = [(0u128, String::new()), (0, String::new())];
    for (name, b) in files {
        if let Ok(dir) = std::env::var("DUMP") {
            std::fs::write(format!("{dir}/{name}.pdf"), &b).unwrap();
        }
        let mut say = vec![format!("{:>9} B", b.len())];
        let mut top = 0;
        let mut timed = |what: &str, d: Option<&Document>, f: &mut dyn FnMut()| {
            let t = Instant::now();
            f();
            let ms = t.elapsed().as_millis();
            top = top.max(ms);
            if ms >= 20 {
                say.push(format!("{what} {ms} ms ({} M)", d.map_or(0, |d| d.used().0 / 1_000_000)));
            }
        };
        let mut doc = None;
        timed("parse", None, &mut || doc = Document::parse_within(&b, b"", &hostile::open::ROOM).ok());
        if let Some(d) = &doc {
            let mut pages = None;
            timed("pages", doc.as_ref(), &mut || pages = d.pages().ok());
            for p in pages.iter().flatten().take(1) {
                timed("render", doc.as_ref(), &mut || {
                    let r = p.render(d, 72.0, &mut GlyphSink::new(d, Fallback::default()));
                    if std::env::var_os("WHY").is_some() {
                        eprintln!("{name}: {:?}", r.map(|r| r.refused));
                    }
                });
                timed("text", doc.as_ref(), &mut || drop(p.text(d, &Fallback::default())));
                timed("annots", doc.as_ref(), &mut || drop(p.annots(d)));
            }
            timed("outlines", doc.as_ref(), &mut || drop(d.outlines()));
            timed("form", doc.as_ref(), &mut || drop(d.form()));
            timed("signatures", doc.as_ref(), &mut || drop(d.signatures(&b)));
        }
        println!("{name}: {}", say.join(", "));
        if top > worst[0].0 {
            worst = [(top, name), std::mem::take(&mut worst[0])];
        }
    }
    println!("worst: {worst:?}");
}
