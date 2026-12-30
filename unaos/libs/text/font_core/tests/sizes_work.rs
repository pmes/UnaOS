// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! FONTSIZE (LEDGER SR10610): a hostile font held to the WORK it was charged for. A budget holds only what is paid into it, so each
//! test builds a font whose work is known by its counts and asks that the steps paid are no fewer: a loop that does not pay is red
//! here on any host. The times are docs/dev/evidence/fontsize/softfloat's.

mod sizes_kit;
use font_core::raster::Rasterizer;
use font_core::trust::STRIKES;
use font_core::ui::{Engine, Role, Style};
use font_core::{counted, Direction, Font, GlyphCache, ShapeOptions};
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
/// F2: the font's box is 2,046 units of an em of 16; the glyph asked for at 16 px has the pixels of 48 square ems and no more, its
/// budget is that of any glyph of 16 px, and 33,000 edges of the full height are the missing glyph.
#[test]
fn a_glyph_costs_by_the_size_asked_for() {
    let of = |name: &str| costly_glyphs().into_iter().find(|f| f.0 == name).unwrap().1;
    let (g, (paid, had)) = counted::glyph(&Font::parse(&of("tall-edges-few")).unwrap(), 1, 16.0);
    let g = g.unwrap();
    assert!(g.data.len() <= 48 * 16 * 16 + 4096, "{} x {}, paid {paid} of {had}", g.width, g.height);
    let (g, (_, same)) = counted::glyph(&Font::parse(&of("tall-edges")).unwrap(), 1, 16.0);
    assert!(had == same && had < 3_500_000 + 100_000 * 16, "{had} and {same}");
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
    assert_eq!(fill(Rasterizer::new(100, 1000).unwrap(), 100), (true, true));
    assert_eq!(fill(Rasterizer::new(100, 1000).unwrap(), 2000), (false, false));
    assert_eq!(fill(Rasterizer::with_budget(100, 1000, 1 << 20).unwrap(), 20), (false, false));
    assert_eq!(fill(Rasterizer::with_budget(100, 1000, 1 << 30).unwrap(), 2000), (true, true));
    assert_eq!(fill(Rasterizer::for_glyph(100, 100, 16.0).unwrap(), 20), (true, true));
    assert_eq!(fill(Rasterizer::for_glyph(100, 100, 16.0).unwrap(), 2000), (false, false));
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

const INK: Style = Style::new(Role::Sans, false, 26.0);
/// Draws `text` as the kernel does, in a panel `wide` px across: the steps each face paid, the pixels covered.
fn draw(e: &mut Engine, text: &str, style: Style, wide: f32) -> ([u64; 2], usize) {
    let (before, mut n) = ([0, 1].map(|i| e.steps(i)), 0);
    e.draw_with(text.as_bytes(), style, 0.0, 200.0, Some(wide), None, 0, &mut |_, _, _| n += 1);
    ([0, 1].map(|i| e.steps(i) - before[i]), n)
}
fn plain() -> Vec<u8> {
    std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../fonts/noto-sans/NotoSans-Variable.ttf")).unwrap()
}
/// A hostile font pays once: glyphs past their budget, glyphs too large to stay in the cache, texts past theirs. The second draw of the
/// same text, and every one after it, charges the face less than a hundredth of the first one's work. The next face of the chain draws
/// the text from then on, and pays for its glyphs as ever.
#[test]
fn a_hostile_line_is_paid_for_once() {
    let good = plain();
    let line: String = (0..1000u32).map(|k| char::from(33 + (k * 7 % 90) as u8)).collect();
    let mut all: Vec<(String, Vec<u8>, String, f32)> = Vec::new();
    // Boxes past any glyph's, vast ones, ones a real glyph may have: with few edges, and with the most there is a budget for.
    for (x, y) in [(159, 79), (75, 37), (54, 27), (38, 19), (16, 12)] {
        for (px, edges) in [(26.0, 12), (26.0, 40), (26.0, 160), (64.0, 4), (64.0, 60)] {
            all.push((format!("{x} x {y} of {edges} at {px}"), boxed(edges, x, y), line.clone(), px));
        }
    }
    all.extend(costly_glyphs().into_iter().map(|(n, b)| (n.to_string(), b, "A".repeat(100), 26.0)));
    all.extend(costly_shaping().into_iter().map(|(n, b, t)| (n.to_string(), b, t.chars().cycle().take(1000).collect(), 26.0)));
    let mut bad = Vec::new();
    for (name, b, text, px) in &all {
        for cap in [512 << 10, 2 << 20] {
            let st = Style { size: *px, ..INK };
            let mut e = Engine::new(cap);
            e.add_face("good", Role::Fallback, false, Font::parse(&good).unwrap());
            draw(&mut e, text, st, f32::MAX);
            e.add_face("bad", Role::Sans, false, Font::parse(b).unwrap());
            let d: Vec<[u64; 2]> = (0..12).map(|_| draw(&mut e, text, st, f32::MAX).0).collect();
            println!("{name:24} cache {:4} KiB: first {:9}, then {:?}, the next face {:?}, trusted {}", cap >> 10, d[0][1], d[1..].iter().map(|d| d[1]).max(), d[1..].iter().map(|d| d[0]).max(), e.trusted(1));
            if d[1..].iter().any(|&n| n[1] > d[0][1] / 100) {
                bad.push(format!("{name} {d:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A face past its count of strikes is not asked again, whatever it is asked: the next face serves, and without one there is nothing.
#[test]
fn a_face_with_too_many_strikes_is_out() {
    let (hostile, good) = (costly_glyphs().into_iter().find(|f| f.0 == "tall-edges").unwrap().1, plain());
    let mut e = Engine::new(2 << 20);
    e.add_face("bad", Role::Sans, false, Font::parse(&hostile).unwrap());
    let sizes = |k: usize| Style { size: 20.0 + k as f32, ..INK };
    for k in 0..STRIKES {
        assert!(e.trusted(0), "after {k}");
        draw(&mut e, "A", sizes(k), 1e6);
    }
    assert!(!e.trusted(0));
    let before = e.steps(0);
    for k in 0..100 {
        let t = format!("A{k}");
        assert!(draw(&mut e, &t, sizes(k), 1e6) == ([0, 0], 0) && e.measure(t.as_bytes(), INK) == 0.0 && e.resolve(t.as_bytes(), INK).is_empty());
        assert_eq!(e.draw_char_with('A', sizes(k), 0.0, 100.0, 0, &mut |_, _, _| ()), 0.0);
    }
    assert_eq!(e.steps(0), before);
    // A face put before it moves its record with it, and takes over.
    e.insert_face(0, "good", Role::Fallback, false, Font::parse(&good).unwrap());
    assert!(e.trusted(0) && !e.trusted(1));
    assert!(draw(&mut e, "A", INK, 1e6).1 > 50 && e.resolve(b"A", INK).iter().all(|g| g.face == 0));

    let mut c = GlyphCache::new(4);
    let f = Font::parse(&hostile).unwrap();
    for k in 0..STRIKES {
        c.get(7, &f, 1, 20.0 + k as f32, 0, 0);
    }
    assert!(c.get(7, &f, 0, 99.0, 0, 0).is_none() && c.get(8, &f, 0, 99.0, 0, 0).is_some());
}
/// A sound face is not struck by a cache too small for the screen: a dense page, large titles, a strip painter's rows.
#[test]
fn a_sound_face_keeps_its_trust() {
    let good = plain();
    let f = Font::parse(&good).unwrap();
    let all: Vec<char> = f.unicode_map().iter().filter_map(|e| char::from_u32(e.0)).filter(|c| !c.is_control()).collect();
    for cap in [4096, 512 << 10, 2 << 20] {
        let mut e = Engine::new(cap);
        e.add_face("good", Role::Sans, false, f);
        for px in [9.0, 26.0, 64.0, 200.0, 400.0] {
            for page in 0..3 {
                for l in all.chunks(60).skip(page * 7).take(if px < 100.0 { 40 } else { 4 }) {
                    draw(&mut e, &l.iter().collect::<String>(), Style { size: px, ..INK }, 5120.0);
                }
            }
        }
        let title: String = all[40..100].iter().collect();
        for _ in 0..2 {
            for row in 0..300 {
                e.draw_with(title.as_bytes(), Style { size: 200.0, ..INK }, 0.0, 200.0, Some(5120.0), Some(row), 0, &mut |_, _, _| ());
            }
        }
        assert!(e.trusted(0), "cache of {cap}");
    }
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
    for (px, edges, x, y) in [(26, 12, 75, 37), (26, 160, 75, 37), (26, 250, 75, 37), (26, 250, 38, 19), (26, 250, 16, 12), (64, 160, 75, 37), (64, 160, 16, 12)] {
        let b = boxed(edges, x, y);
        let (g, (spent, had)) = counted::glyph(&Font::parse(&b).unwrap(), 1, px as f32);
        println!("{x} x {y} of {edges} edges {px} px spent {spent} of {had}, {:?} bytes", g.map(|g| g.data.len()));
        let p = put(&format!("boxed{edges}-{x}x{y}"), &b);
        let text: String = (0..1000u32).map(|k| char::from(33 + (k * 7 % 90) as u8)).collect();
        for n in [100, 1000] {
            std::fs::write(format!("{dir}/letters.{n}.txt"), &text[..n]).unwrap();
            for op in ["draw", "twice", "rows"] {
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
/// The glyphs that cost the most to draw (Noto Sans Cuneiform), so every size has them.
const HEAVY: [u16; 3] = [53, 968, 1048];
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
        let at = |up: f32| base.instance(&base.axes().iter().map(|a| if up < 0.0 { a.min } else { a.default + (a.max - a.default) * up }).collect::<Vec<f32>>());
        let faces = if base.is_variable() { vec![base, at(0.7), at(1.0), at(-1.0)] } else { vec![base] };
        for f in &faces {
            let mut lines = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
            for g in 0..f.num_glyphs {
                let (_, components, steps) = counted::outline(f, g);
                note("components", components, format!("glyph {g}"));
                note("outline", steps, format!("glyph {g}"));
                note("advance", counted::advance(f, g).1, format!("glyph {g}"));
                for (k, px) in [13.0, 26.0, 64.0, 200.0, 6.0, 9.0, 18.0, 32.0, 40.0, 100.0, 400.0, 1000.0, 2000.0].into_iter().enumerate() {
                    if px < 300.0 || g % 4 == 0 && px < 1000.0 || g % 32 == 0 || HEAVY.contains(&g) {
                        let (b, (a, had)) = counted::glyph(f, g, px);
                        let (o, out) = steps;
                        let em2 = b.map_or(0.0, |b| b.data.len() as f32 / (px * px));
                        if px >= 64.0 {
                            note("box, 1/100 square em", ((em2 * 100.0) as u64, 4800), format!("glyph {g} at {px}"));
                        }
                        note(&format!("raster {px} px"), (a.saturating_sub(o), had - out), format!("glyph {g}"));
                        if let Some(l) = lines.get_mut(k) {
                            l.push(a);
                        }
                    }
                }
            }
            // Neighbouring glyphs, every one new to the cache, as one line.
            for (l, px) in lines.iter().zip([13.0, 26.0, 64.0, 200.0]) {
                for n in [6, 60, 1000, 4000] {
                    let most = l.windows(n.min(l.len())).map(|w| w.iter().sum::<u64>()).max().unwrap_or(0);
                    note(&format!("line of {n:4} at {px} px"), (most, counted::line(px, n.min(l.len()))), String::new());
                }
            }
            // Pages of the face's own characters on a wide panel, from a cache that cannot hold them: it keeps its trust.
            let own: Vec<char> = f.unicode_map().iter().filter_map(|e| char::from_u32(e.0)).collect();
            let mut e = Engine::new(512 << 10);
            e.add_face("own", Role::Sans, false, *f);
            for px in [13.0, 26.0, 64.0, 200.0] {
                for _ in 0..2 {
                    for l in own.chunks(60).step_by(1 + own.len() / 2400) {
                        draw(&mut e, &l.iter().collect::<String>(), Style { size: px, ..INK }, 5120.0);
                    }
                }
            }
            assert!(e.trusted(0) && e.strikes(0) == 0, "{name}: {} strikes", e.strikes(0));
            // Text of the face's own characters: neighbours in its map, as words, as lines, and one by one.
            let m: Vec<char> = f.unicode_map().iter().filter_map(|e| char::from_u32(e.0)).collect();
            let mut x = 12_345u32;
            let mut any = |n: usize| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (x >> 8) as usize % n.max(1)
            };
            for chars in [1usize, 6, 40, 200, 1000, 4000, 10_000] {
                for _ in 0..[600, 300, 120, 40, 16, 6, 3][[1, 6, 40, 200, 1000, 4000, 10_000].iter().position(|&c| c == chars).unwrap()] {
                    let at = any(m.len());
                    let t: String = (0..chars).filter_map(|k| if k % 7 == 6 { Some(' ') } else { m.get((at + any(90)).min(m.len() - 1)).copied() }).collect();
                    let c = counted::shape(f, &t).1;
                    note("glyphs added", counted::growth(f, &t), format!("in {chars} characters"));
                    note(&format!("shaping {chars:5} characters"), c, format!("{:?}", t.chars().take(6).collect::<String>()));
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
