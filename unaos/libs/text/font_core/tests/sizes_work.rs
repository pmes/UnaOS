// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! FONTSIZE (LEDGER SR10610): a hostile font held to the WORK it was charged for. A budget holds only what is paid into it, so each
//! test builds a font whose work is known by its counts and asks that the steps paid are no fewer: a loop that does not pay is red
//! here on any host. The times are docs/dev/evidence/fontsize/softfloat's.

mod sizes_kit;
use font_core::raster::Rasterizer;
use font_core::{counted, Direction, Font, ShapeOptions};
use sizes_kit::{make::*, within};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

fn single(from: u16, to: u16, by: u16) -> Vec<u8> {
    [w(&[1, 6, by]), cover(from, to)].concat()
}

/// F1: a reverse chaining lookup of 3,000 subtables, none for the letters, over 20 letters: 60,000 passed over.
#[test]
fn reverse_chaining_pays_for_each_subtable() {
    let st = [w(&[1, 10, 0, 0, 0]), cover(120, 199)].concat();
    let b = sfnt(200, &[letters(), layout(b"GSUB", b"DFLT", b"ccmp", 1, 8, 0, 3000, &st)]);
    let (g, (paid, had)) = counted::shape(&Font::parse(&b).unwrap(), &"a".repeat(20));
    assert!(g.len() == 20 && paid >= 60_000, "paid {paid} of {had}");
}
/// F1, the review's font: 32,000 subtables a lookup, 200 lookups, 100 letters. It ends on its budget.
#[test]
fn reverse_chaining_ends_on_its_budget() {
    let st = [w(&[1, 10, 0, 0, 0]), cover(120, 199)].concat();
    let b = sfnt(200, &[letters(), layout(b"GSUB", b"DFLT", b"ccmp", 200, 8, 0, 32_000, &st)]);
    let (g, (paid, had)) = counted::shape(&Font::parse(&b).unwrap(), &"a".repeat(100));
    assert!(g.len() == 100 && paid == had, "paid {paid} of {had}");
}
/// F2: the font's box is 2,046 units of an em of 16; the glyph asked for at 16 px has the pixels of 20 ems by 10 and no more, its
/// budget is that of any glyph of 16 px, and 33,000 edges of the full height are the missing glyph.
#[test]
fn a_glyph_costs_by_the_size_asked_for() {
    let of = |name: &str| costly_glyphs().into_iter().find(|f| f.0 == name).unwrap().1;
    let (g, (paid, had)) = counted::glyph(&Font::parse(&of("tall-edges-few")).unwrap(), 1, 16.0);
    let g = g.unwrap();
    assert!(g.data.len() <= (20 * 16 + 4) * (10 * 16 + 4), "{} x {}, paid {paid} of {had}", g.width, g.height);
    let (g, (_, same)) = counted::glyph(&Font::parse(&of("tall-edges")).unwrap(), 1, 16.0);
    assert!(had == same && had < 1_000_000 + 40_000 * 16, "{had} and {same}");
    assert_eq!(g, counted::glyph(&Font::parse(&of("tall-edges")).unwrap(), 0, 16.0).0, "the missing glyph");
}
/// F3: a feature of 64,536 lookups that are not there, asked for each consonant.
#[test]
fn a_consonant_pays_for_lookups_that_are_not_there() {
    let gone: Vec<u16> = (1000..=u16::MAX).collect();
    let b = sfnt(200, &[letters(), layout_ids(b"GSUB", b"dev2", b"blwf", &gone, 1, 1, 0, 1, &single(1, 199, 0))]);
    let (_, (paid, had)) = counted::shape(&Font::parse(&b).unwrap(), &"\u{915}\u{94D}\u{937}".repeat(20));
    // Forty consonants ask: 2,600,000 looks at the least, past the budget of so short a text.
    assert!(paid == had, "paid {paid} of {had}");
}
/// F4: 700,000 component records in one glyph, on a heap of 4 MiB more: no list of them is made.
#[test]
fn component_records_are_paid_for_before_they_are_listed() {
    let make = || costly_glyphs().into_iter().find(|f| f.0 == "component-list").unwrap().1;
    within("component_records_are_paid_for_before_they_are_listed", 2, 4, make, |b| {
        let f = Font::parse(b).unwrap();
        let (is, (records, had), _) = counted::outline(&f, 1);
        assert!(!is && records == had && had <= 1024, "{records} of {had}");
        counted::advance(&f.with_variations(&[(*b"wght", 700.0)]), 1);
    });
}
/// F5: there is no canvas without a budget, the caller's own or a glyph's; past it there is no drawing.
#[test]
fn a_canvas_ends_on_its_budget() {
    let fill = |mut r: Rasterizer, edges: usize| {
        for k in 0..edges {
            let x = (k % 100) as f32;
            r.line((x, if k % 2 == 0 { 0.0 } else { 1e6 }), (x, if k % 2 == 0 { 1e6 } else { 0.0 }));
        }
        (r.finish().is_some(), r.signed_area().is_some())
    };
    assert_eq!(fill(Rasterizer::new(100, 1000).unwrap(), 1000), (true, true));
    assert_eq!(fill(Rasterizer::new(100, 1000).unwrap(), 100_000), (false, false));
    assert_eq!(fill(Rasterizer::for_glyph(100, 100, 16.0).unwrap(), 20), (true, true));
    assert_eq!(fill(Rasterizer::for_glyph(100, 100, 16.0).unwrap(), 1000), (false, false));
    assert!(Rasterizer::new(1 << 20, 1 << 20).is_none() && Rasterizer::new(usize::MAX, 2).is_none());
}
/// F6: `gvar`'s shared point numbers are read for a glyph that has no tuple too.
#[test]
fn shared_point_numbers_are_paid_for() {
    let b = costly_glyphs().into_iter().find(|f| f.0 == "shared-numbers").unwrap().1;
    let f = Font::parse(&b).unwrap().with_variations(&[(*b"wght", 700.0)]);
    let (_, _, (paid, had)) = counted::outline(&f, 1);
    assert!(paid >= 32_767, "paid {paid} of {had}");
}
/// F7: 1,800 curves that lie flat cross no pixel row and are cut into pieces all the same.
#[test]
fn flat_curves_pay() {
    let b = costly_glyphs().into_iter().find(|f| f.0 == "flat-curves").unwrap().1;
    let f = Font::parse(&b).unwrap();
    let (paid, had) = counted::glyph(&f, 1, 16.0).1;
    let outline = counted::outline(&f, 1).2 .0;
    assert!(paid - outline >= 1800 * 200, "paid {paid} of {had}, {outline} of them the outline's");
}
/// F10: a face that spends its budget leaves the next face of the list its own.
#[test]
fn a_face_does_not_starve_the_next() {
    let st = [w(&[1, 10, 0, 0, 0]), cover(120, 199)].concat();
    let bad = sfnt(200, &[cmap12(&[[97, 109, 1]]), layout(b"GSUB", b"DFLT", b"ccmp", 200, 8, 0, 32_000, &st)]);
    let good = sfnt(200, &[cmap12(&[[110, 122, 1]]), layout(b"GSUB", b"DFLT", b"ccmp", 1, 1, 0, 1, &single(1, 50, 100))]);
    let (bad, good) = (Font::parse(&bad).unwrap(), Font::parse(&good).unwrap());
    let got = font_core::shape_fallback(&[&bad, &good], "abnoabno", &ShapeOptions::default(), Direction::Ltr);
    let got: Vec<_> = got.iter().map(|(f, g)| (*f, g.glyph)).collect();
    assert_eq!(got, [(0, 1), (0, 2), (1, 101), (1, 102), (0, 1), (0, 2), (1, 101), (1, 102)]);
}

/// Writes the costly fonts to `FONT_COSTLY_DIR`, for the soft-float build to time (docs/dev/evidence/fontsize/softfloat).
#[test]
#[ignore = "writes files for docs/dev/evidence/fontsize/softfloat"]
fn the_costly_fonts_written() {
    let Ok(dir) = std::env::var("FONT_COSTLY_DIR") else { return println!("NOT RUN font_core::the_costly_fonts_written: FONT_COSTLY_DIR unset") };
    let (mut jobs, mut drawn) = (String::new(), String::new());
    let put = |name: &str, b: &[u8]| {
        let p = format!("{dir}/{name}.ttf");
        std::fs::write(&p, b).unwrap();
        p
    };
    for (n, b) in costly_glyphs() {
        let f = Font::parse(&b).unwrap();
        let var = f.is_variable();
        let i = if var { f.with_variations(&[(*b"wght", 700.0)]) } else { f };
        for px in [16, 26, 64, 100] {
            let (_, (spent, had)) = counted::glyph(&i, 1, px as f32);
            println!("{n:22} {px} px spent {spent} of {had}");
            jobs += &format!("glyph {} {} 1 {px}\n", put(n, &b), if var { 700 } else { 0 });
        }
    }
    for (n, b, t) in costly_shaping() {
        let f = Font::parse(&b).unwrap();
        for (many, chars) in [("1", 1), ("8", 8), ("1000", 1000)] {
            let text: String = t.chars().cycle().take(chars).collect();
            let tf = format!("{dir}/{n}.{many}.txt");
            std::fs::write(&tf, &text).unwrap();
            let var = f.is_variable();
            let i = if var { f.with_variations(&[(*b"wght", 700.0)]) } else { f };
            let (g, (spent, had)) = counted::shape(&i, &text);
            println!("{n:22} {chars:4} chars {:5} glyphs spent {spent} of {had}", g.len());
            jobs += &format!("shape {} {} {tf}\n", put(n, &b), if var { 700 } else { 0 });
        }
    }
    let tf = format!("{dir}/A.1000.txt");
    std::fs::write(&tf, "A".repeat(1000)).unwrap();
    for n in ["tuples", "shared-numbers", "components", "component-list"] {
        jobs += &format!("shape {dir}/{n}.ttf 700 {tf}\n");
    }
    for (px, edges) in [(13, 20), (26, 12), (64, 4)] {
        let b = uncached(edges);
        let (g, (spent, had)) = counted::glyph(&Font::parse(&b).unwrap(), 1, px as f32);
        println!("uncached {edges} edges {px} px spent {spent} of {had}, {:?} bytes", g.map(|g| g.data.len()));
        let p = put(&format!("uncached{edges}"), &b);
        let text: String = (0..1000u32).map(|k| char::from(33 + (k * 7 % 90) as u8)).collect();
        for n in [100, 1000] {
            std::fs::write(format!("{dir}/letters.{n}.txt"), &text[..n]).unwrap();
            for op in ["draw", "rows"] {
                drawn += &format!("{op} {p} {dir}/letters.{n}.txt {px}\n");
            }
        }
    }
    std::fs::write(format!("{dir}/drawn"), drawn).unwrap();
    for (n, b) in costly_faces() {
        println!("{n:22} opens {}", Font::parse(&b).is_ok());
        jobs += &format!("open {}\n", put(n, &b));
    }
    std::fs::write(format!("{dir}/jobs"), jobs).unwrap();
}
/// The largest need of the faces under `FONT_SAME_DIR`: what no budget may come near.
#[test]
#[ignore = "a measurement over FONT_SAME_DIR"]
fn the_largest_real_use() {
    let Ok(dirs) = std::env::var("FONT_SAME_DIR") else { return println!("NOT RUN font_core::the_largest_real_use: FONT_SAME_DIR unset") };
    let (mut todo, mut files): (Vec<std::path::PathBuf>, Vec<_>) = (dirs.split(':').map(Into::into).collect(), Vec::new());
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if p.extension().is_some_and(|x| ["ttf", "otf", "ttc"].iter().any(|k| x.eq_ignore_ascii_case(k))) {
                files.push(p);
            }
        }
    }
    files.sort();
    type Most = std::collections::BTreeMap<String, (f64, String)>;
    let most = std::sync::Mutex::new(Most::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let one = |p: &std::path::Path| {
        let data = std::fs::read(p).unwrap();
        let Ok(base) = Font::parse(&data) else { return };
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let mut mine = Most::new();
        let mut note = |what: &str, (spent, had): counted::Count, at: String| {
            let r = spent as f64 / had as f64;
            let e = mine.entry(what.into()).or_insert((-1.0, String::new()));
            if r > e.0 {
                *e = (r, format!("{:5.1} % ({spent} of {had}) {name} {at}", 100.0 * r));
            }
        };
        let hi: Vec<f32> = base.axes().iter().map(|a| a.max - (a.max - a.default) * 0.3).collect();
        let faces = if base.is_variable() { vec![base, base.instance(&hi)] } else { vec![base] };
        for f in &faces {
            let mut lines = [Vec::new(), Vec::new(), Vec::new()];
            for g in 0..f.num_glyphs {
                let (_, components, steps) = counted::outline(f, g);
                note("components", components, format!("glyph {g}"));
                note("outline", steps, format!("glyph {g}"));
                note("advance", counted::advance(f, g).1, format!("glyph {g}"));
                for (k, px) in [13.0, 26.0, 64.0, 200.0, 1000.0].into_iter().enumerate() {
                    if px < 100.0 || g % 8 == 0 {
                        let ((a, had), (o, out)) = (counted::glyph(f, g, px).1, steps);
                        note(&format!("raster {px} px"), (a.saturating_sub(o), had - out), format!("glyph {g}"));
                        if let Some(l) = lines.get_mut(k) {
                            l.push(a);
                        }
                    }
                }
            }
            // Neighbouring glyphs, every one new to the cache, as one line.
            for (l, px) in lines.iter().zip([13.0, 26.0, 64.0]) {
                for n in [6, 60, 1000] {
                    let most = l.windows(n.min(l.len())).map(|w| w.iter().sum::<u64>()).max().unwrap_or(0);
                    note(&format!("line of {n:4} at {px} px"), (most, counted::line(px, n.min(l.len()))), String::new());
                }
            }
            // Text of the face's own characters: neighbours in its map, as words, as lines, and one by one.
            let m: Vec<char> = f.unicode_map().iter().filter_map(|e| char::from_u32(e.0)).collect();
            let mut x = 12_345u32;
            let mut any = |n: usize| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (x >> 8) as usize % n.max(1)
            };
            for chars in [1usize, 6, 40, 1000] {
                for _ in 0..[300, 150, 60, 12][[1, 6, 40, 1000].iter().position(|&c| c == chars).unwrap()] {
                    let at = any(m.len());
                    let t: String = (0..chars).filter_map(|k| if k % 7 == 6 { Some(' ') } else { m.get((at + any(90)).min(m.len() - 1)).copied() }).collect();
                    let c = counted::shape(f, &t).1;
                    note(&format!("shaping {chars:4} characters"), c, format!("{:?}", t.chars().take(6).collect::<String>()));
                    if let (1000, true, Ok(d)) = (chars, c.0 > 3_000_000, std::env::var("FONT_COSTLY_DIR")) {
                        std::fs::write(format!("{d}/real.{name}.{}.txt", c.0), &t).unwrap();
                    }
                }
            }
        }
        let mut most = most.lock().unwrap();
        for (k, v) in mine {
            let e = most.entry(k).or_insert((-1.0, String::new()));
            if v.0 > e.0 {
                *e = v;
            }
        }
    };
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| while let Some(p) = files.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) { one(p) });
        }
    });
    println!("largest real use over {} files", files.len());
    for (k, v) in most.into_inner().unwrap() {
        println!("  {k:26} {}", v.1);
    }
}
