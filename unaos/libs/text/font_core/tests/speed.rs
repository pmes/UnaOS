// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERFACES-VARSPEED (LEDGER SR10255): the text layout speed of the UnaOS browser's engine calls, on the real
// vendored faces. The workload is the welcome page's text (`unaos/crates/user-aether/doc/welcome.html`, tags stripped,
// one paragraph per block) laid out the way layout_core's line breaker asks font_core (`lines.rs`): every word measured
// (`Engine::measure`), the space measured, the line filled greedily to 600 px, every line measured as one run, then
// every line painted (`Engine::draw_with`). Body 16 px wght 400, the h1 22 px wght 700, the h2 15 px wght 700, the
// pre 11 px mono — what welcome.html's style asks — on a FRESH engine per pass (a page load: cold run cache, cold
// atlases), px per pt 1 (AETHER.ELF's engine), so Inter's `opsz` is the size and no run is at the default instance.
//
// Run: `cargo test --release -p font_core --test speed -- --ignored --nocapture`; the numbers go to the evidence.
// The DejaVu-era comparison runs the same passes with the host's DejaVu Sans / Sans Mono (read from
// /usr/share/fonts when present; never fetched) in the Sans / Mono roles.

use font_core::ui::{Engine, Role, Style};
use font_core::Font;
use std::path::PathBuf;
use std::time::Instant;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

/// The welcome page's text, one entry per block element, with the role / size / weight its style asks.
pub fn welcome_blocks() -> Vec<(Role, f32, u16, String)> {
    let html = std::fs::read_to_string(repo().join("unaos/crates/user-aether/doc/welcome.html")).unwrap();
    let body = &html[html.find("<body>").unwrap()..];
    let mut out = Vec::new();
    let mut i = 0;
    let b = body.as_bytes();
    let mut cur = String::new();
    let mut tag_stack: Vec<String> = Vec::new();
    let flush = |cur: &mut String, tags: &[String], out: &mut Vec<(Role, f32, u16, String)>| {
        let t: String = cur.split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.is_empty() {
            let (role, size, w) = if tags.iter().any(|t| t == "pre") {
                (Role::Mono, 11.0, 400)
            } else if tags.iter().any(|t| t == "h1") {
                (Role::Sans, 22.0, 700)
            } else if tags.iter().any(|t| t == "h2") {
                (Role::Sans, 15.0, 700)
            } else {
                (Role::Sans, 16.0, 400)
            };
            out.push((role, size, w, t.replace("&mdash;", "\u{2014}").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">")));
        }
        cur.clear();
    };
    while i < b.len() {
        if b[i] == b'<' {
            let end = body[i..].find('>').map(|e| i + e).unwrap_or(b.len() - 1);
            let tag = &body[i + 1..end];
            let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
            let block = matches!(name.as_str(), "p" | "h1" | "h2" | "li" | "pre" | "blockquote" | "div" | "ul" | "ol" | "body" | "br");
            if block {
                flush(&mut cur, &tag_stack, &mut out);
            }
            if tag.starts_with('/') {
                if let Some(p) = tag_stack.iter().rposition(|t| *t == name) {
                    tag_stack.truncate(p);
                }
            } else if !tag.ends_with('/') {
                tag_stack.push(name);
            }
            i = end + 1;
        } else {
            let c = body[i..].chars().next().unwrap();
            cur.push(c);
            i += c.len_utf8();
        }
    }
    flush(&mut cur, &tag_stack, &mut out);
    out
}

/// One page load on `eng`: (glyphs measured, glyphs painted, lines).
pub fn lay_out_and_paint(eng: &mut Engine<'_>, blocks: &[(Role, f32, u16, String)], buf: &mut [u32]) -> (usize, usize, usize) {
    let (mut gm, mut gp, mut nl) = (0, 0, 0);
    for (role, size, w, text) in blocks {
        let st = probe(Style::new(eng.draw_role(*role), *w >= 600, *size).with_weight(*w));
        let space = eng.measure(b" ", st);
        let mut lines: Vec<String> = Vec::new();
        let (mut line, mut lw) = (String::new(), 0f32);
        for word in text.split(' ') {
            let ww = eng.measure(word.as_bytes(), st);
            gm += word.chars().count();
            if !line.is_empty() && lw + space + ww > 600.0 {
                lines.push(core::mem::take(&mut line));
                lw = 0.0;
            }
            if !line.is_empty() {
                line.push(' ');
                lw += space;
            }
            line.push_str(word);
            lw += ww;
        }
        lines.push(line);
        for (k, l) in lines.iter().enumerate() {
            let _ = eng.measure(l.as_bytes(), st);
            gm += l.chars().count();
            eng.draw_0rgb(buf, 640, 640, 480, 4.0, 20.0 + 18.0 * k as f32, l.as_bytes(), st, 0x222222);
            gp += l.chars().count();
            nl += 1;
        }
    }
    (gm, gp, nl)
}

/// Cause isolation (SPEED_PROBE=default-opsz): every run at Inter's default `opsz` (14), so a wght-400 run is at the
/// default instance and takes no variation path; the difference to the plain run is the variation arithmetic's cost.
fn probe(st: Style) -> Style {
    match std::env::var("SPEED_PROBE").as_deref() {
        Ok("default-opsz") => st.with_opsz(14.0),
        _ => st,
    }
}

/// The run cache AETHER.ELF sizes its engine with (`unaos/crates/user-aether/src/txt.rs` RUNS).
const RUN_CAP_PAGE: usize = 1024;

fn faces(sans: &str, mono: &str, fallback: Option<&str>) -> Option<Vec<(&'static str, Role, &'static [u8])>> {
    let rd = |p: &str| std::fs::read(p).ok().map(|v| &*Box::leak(v.into_boxed_slice()));
    let mut v = vec![("sans", Role::Sans, rd(sans)?), ("mono", Role::Mono, rd(mono)?)];
    if let Some(f) = fallback {
        v.push(("fallback", Role::Fallback, rd(f)?));
    }
    Some(v)
}

fn bench(label: &str, faces: &[(&'static str, Role, &'static [u8])], passes: usize) {
    let blocks = welcome_blocks();
    let fonts: Vec<(&'static str, Role, Font<'static>)> = faces.iter().map(|&(n, r, b)| (n, r, Font::parse(b).unwrap())).collect();
    let mut buf = vec![0u32; 640 * 480];
    let mk = || {
        let mut e = Engine::new(1024 * 1024);
        e.set_run_cap(RUN_CAP_PAGE); // AETHER.ELF's run cache (txt.rs)
        for &(n, r, f) in &fonts {
            e.add_face(n, r, false, f);
        }
        e
    };
    // warm the allocator / page cache once
    let _ = lay_out_and_paint(&mut mk(), &blocks, &mut buf);
    // the FASTEST pass of each kind: the box is shared with other builds, and load only ever adds time
    let (mut tm, mut tp) = (u128::MAX, u128::MAX);
    let (mut gm, mut gp, mut nl) = (0, 0, 0);
    for _ in 0..passes {
        let mut e = mk();
        let t0 = Instant::now();
        // layout only: every word and the space measured, no line runs, no paint
        for (role, size, w, text) in &blocks {
            let st = probe(Style::new(e.draw_role(*role), *w >= 600, *size).with_weight(*w));
            let _ = e.measure(b" ", st);
            for word in text.split(' ') {
                let _ = e.measure(word.as_bytes(), st);
            }
        }
        tm = tm.min(t0.elapsed().as_nanos());
        let mut e = mk();
        let t1 = Instant::now();
        let (m2, p2, l2) = lay_out_and_paint(&mut e, &blocks, &mut buf);
        tp = tp.min(t1.elapsed().as_nanos());
        gm = m2;
        gp = p2;
        nl = l2;
    }
    let words: usize = blocks.iter().map(|b| b.3.split(' ').count()).sum();
    let wglyphs: usize = blocks.iter().map(|b| b.3.split(' ').map(|w| w.chars().count()).sum::<usize>()).sum();
    let per_measure = tm as f64;
    let per_load = tp as f64;
    println!(
        "SPEED {label}: blocks={} words={} lines={nl} | words-measure {:.0} us/page {:.1} ns/glyph | page load (measure+lines+paint) {:.0} us {:.1} ns/glyph ({gm} measured + {gp} painted) {:.0} ns/paragraph | passes={passes}",
        blocks.len(),
        words,
        per_measure / 1000.0,
        per_measure / wglyphs as f64,
        per_load / 1000.0,
        per_load / (gm + gp) as f64,
        per_load / blocks.len() as f64
    );
}

#[test]
#[ignore]
fn speed_welcome_page() {
    let r = repo();
    let p = |s: &str| r.join(s).to_string_lossy().into_owned();
    let passes = std::env::var("SPEED_PASSES").ok().and_then(|v| v.parse().ok()).unwrap_or(40);
    let v = faces(&p("fonts/inter/InterVariable.ttf"), &p("fonts/jetbrains-mono/JetBrainsMono-Variable.ttf"), Some(&p("fonts/noto-sans/NotoSans-Variable.ttf"))).unwrap();
    bench("vendored inter+jetbrains-mono+noto-sans", &v, passes);
    if let Some(d) = faces("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf", None) {
        bench("dejavu-era dejavu-sans+dejavu-mono (host files)", &d, passes);
    }
}

#[test]
#[ignore]
fn speed_probe_parts() {
    use font_core::shape::{shape, ShapeOptions};
    let r = repo();
    let blocks = welcome_blocks();
    let words: Vec<&str> = blocks.iter().flat_map(|b| b.3.split(' ')).collect();
    let all: String = words.join(" ");
    for (label, path) in [("inter", r.join("fonts/inter/InterVariable.ttf")), ("dejavu", PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"))] {
        let Ok(b) = std::fs::read(&path) else { continue };
        let f0 = Font::parse(&b).unwrap();
        for (inst, f) in [("default", f0), ("opsz16", f0.with_variations(&[(*b"opsz", 16.0)]))] {
            let o = ShapeOptions::default();
            let n = 200;
            let t = Instant::now();
            for _ in 0..n { for w in &words { std::hint::black_box(shape(&f, w, &o)); } }
            let tw = t.elapsed().as_nanos() as f64 / n as f64;
            let t = Instant::now();
            for _ in 0..n { std::hint::black_box(shape(&f, &all, &o)); }
            let ta = t.elapsed().as_nanos() as f64 / n as f64;
            let t = Instant::now();
            for _ in 0..n { for c in all.chars() { std::hint::black_box(f.advance(f.glyph_index(c))); } }
            let tadv = t.elapsed().as_nanos() as f64 / n as f64;
            let uniq: std::collections::BTreeSet<u16> = all.chars().map(|c| f.glyph_index(c)).collect();
            let t = Instant::now();
            for _ in 0..20 { for &gid in &uniq { std::hint::black_box(font_core::rasterize_glyph_mode(&f, gid, 16.0, 0.25, 0.0, font_core::RenderMode::SkiaAaa)); } }
            let tr = t.elapsed().as_nanos() as f64 / 20.0 / uniq.len() as f64;
            println!("PROBE {label}/{inst}: raster {tr:.0} ns/glyph ({} unique)", uniq.len());
            let g = all.chars().count() as f64;
            println!("PROBE {label}/{inst}: per-word shape {:.0} ns/glyph ({:.0} ns/word) | one-run shape {:.0} ns/glyph | cmap+advance {:.1} ns/glyph", tw / g, tw / words.len() as f64, ta / g, tadv / g);
        }
    }
}

#[test]
#[ignore]
fn speed_probe_engine() {
    let r = repo();
    let blocks = welcome_blocks();
    let words: Vec<&str> = blocks.iter().flat_map(|b| b.3.split(' ')).collect();
    let all: String = words.join(" ");
    for (label, path) in [("inter", r.join("fonts/inter/InterVariable.ttf")), ("dejavu", PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"))] {
        let Ok(b) = std::fs::read(&path) else { continue };
        let b: &'static [u8] = Box::leak(b.into_boxed_slice());
        let mut e = Engine::new(1 << 20);
        e.add_face("x", Role::Sans, false, Font::parse(b).unwrap());
        let st = probe(Style::new(Role::Sans, false, 16.0));
        let n = 200;
        let _ = e.resolve(all.as_bytes(), st);
        let t = Instant::now();
        for _ in 0..n { for w in &words { std::hint::black_box(e.resolve(w.as_bytes(), st)); } }
        let tw = t.elapsed().as_nanos() as f64 / n as f64;
        let t = Instant::now();
        for _ in 0..n { std::hint::black_box(e.resolve(all.as_bytes(), st)); }
        let ta = t.elapsed().as_nanos() as f64 / n as f64;
        let g = all.chars().count() as f64;
        println!("PROBE-ENGINE {label}: per-word resolve {:.0} ns/glyph ({:.0} ns/word) | one-run resolve {:.0} ns/glyph", tw / g, tw / words.len() as f64, ta / g);
    }
}
