// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! FONTSIZE (LEDGER SR10610): a hostile font held to the WORK it was charged for. A budget holds only what is paid into it, so each
//! test builds a font whose work is known by its counts and asks that the steps paid are no fewer: a loop that does not pay is red
//! here on any host. The times are docs/dev/evidence/fontsize/softfloat's.

mod sizes_kit;
use font_core::raster::{Rasterizer, Refused};
use font_core::trust::{Answer, Book, CELLS, FORGET_ASKED, FORGET_MS, STRIKES};
use font_core::ui::{Engine, Role, Style};
use font_core::{counted, Allowance, Direction, Font, FrameBudget, GlyphCache, ShapeOptions};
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
        (r.finish().is_ok(), !r.signed_area().is_empty())
    };
    assert_eq!(fill(Rasterizer::new(100, 1000), 100), (true, true));
    assert_eq!(fill(Rasterizer::new(100, 1000), 2000), (false, false));
    assert_eq!(fill(Rasterizer::with_budget(100, 1000, 1 << 20).unwrap(), 20), (false, false));
    assert_eq!(fill(Rasterizer::with_budget(100, 1000, 1 << 30).unwrap(), 2000), (true, true));
    assert_eq!(fill(Rasterizer::for_glyph(100, 100, 16.0).unwrap(), 20), (true, true));
    assert_eq!(fill(Rasterizer::for_glyph(100, 100, 16.0).unwrap(), 2000), (false, false));
    // One that cannot be had is blank, and takes edges.
    assert_eq!(fill(Rasterizer::new(1 << 20, 1 << 20), 9), (false, false));
    assert_eq!(fill(Rasterizer::new(usize::MAX, 2), 9), (false, false));
    assert_eq!(Rasterizer::with_budget(1 << 20, 1 << 20, 1 << 40).err(), Some(Refused::Over));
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
/// A hostile font is not paid for at every redraw: glyphs past their budget, glyphs too large to stay in the cache, texts past theirs. The second draw of the
/// same text, and every one after it, charges the face less than a hundredth of the first one's work. The next face of the chain draws
/// the text from then on, and pays for its glyphs as ever.
#[test]
fn a_hostile_line_is_not_paid_for_again() {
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

// ---- Round 4: every road, time, frames, long runs, dense glyphs.

fn costly(name: &str) -> Vec<u8> {
    costly_glyphs().into_iter().find(|f| f.0 == name).unwrap().1
}
/// F12: the console asks for an advance at every cell. One past its budget is a strike, and not read again; nor is one inside it.
#[test]
fn a_console_does_not_read_an_advance_again() {
    for (name, b, struck) in [("past the budget", costly("slow-advance"), true), ("inside it", costly("advance"), false), ("inside it, 94 of them", dense(false), false)] {
        let mut e = Engine::new(2 << 20);
        e.add_face("mono", Role::Mono, false, Font::parse(&b).unwrap());
        e.set_now(1);
        let st = Style { bold: true, size: 14.0, role: Role::Mono, ..INK };
        let mut redraw = |cells: usize| {
            let before = e.steps(0);
            for k in 0..cells {
                e.draw_char_with(char::from(33 + (k % 94) as u8), st, (k % 200) as f32 * 7.0, 14.0, 0, &mut |_, _, _| ());
            }
            e.fit_size_mean(Role::Mono, true, 7.0, 16.0);
            e.line_metrics(Role::Mono, 14.0);
            e.steps(0) - before
        };
        let d = [redraw(20_000), redraw(20_000), redraw(20_000)];
        println!("console of 20,000 cells, an advance {name}: steps {d:?}, strikes {}", e.strikes(0));
        assert!(d[0] > 0 && d[0] < 80_000_000 && d[1] == 0 && d[2] == 0, "{d:?}");
        assert_eq!(e.strikes(0) > 0, struck);
        // Nobody tells the time, as in the kernel: a cell is a 64th of a question, so what was struck is back after
        // three or four screens of them, then seven.
        let mut e = Engine::new(2 << 20);
        e.add_face("mono", Role::Mono, false, Font::parse(&b).unwrap());
        let mut d = Vec::new();
        for _ in 0..12 {
            let before = e.steps(0);
            for k in 0..20_000 {
                e.draw_char_with(char::from(33 + (k % 94) as u8), st, (k % 200) as f32 * 7.0, 14.0, 0, &mut |_, _, _| ());
            }
            d.push(e.steps(0) - before);
        }
        println!("  with no clock: {d:?}");
        assert!(d[1..].iter().filter(|&&n| n > 0).count() <= 2, "cells bring it back too often: {d:?}");
    }
}
/// F13: what is drawn from the cache does not pay for what is made again: 70 texts, more than the cache of runs holds, each shaped at
/// half its budget or more and drawn by rows.
#[test]
fn hits_do_not_pay_back() {
    let st = [w(&[1, 6, 0]), cover(1, 199)].concat();
    let b = sfnt(200, &[letters(), layout(b"GSUB", b"DFLT", b"ccmp", 5000, 1, 0, 1, &st)]);
    let mut e = Engine::new(2 << 20);
    e.add_face("bad", Role::Sans, false, Font::parse(&b).unwrap());
    e.set_now(1);
    let mut redraw = || {
        let before = e.steps(0);
        for k in 0..70 {
            let t = format!("{}{}", "abcdefghij".repeat(2), char::from(b'a' + k as u8 % 26).to_string().repeat(1 + k / 26));
            for row in 0..20 {
                e.draw_with(t.as_bytes(), Style { size: 14.0, ..INK }, 0.0, 16.0, None, Some(row), 0, &mut |_, _, _| ());
            }
        }
        e.steps(0) - before
    };
    let d: Vec<u64> = (0..6).map(|_| redraw()).collect();
    println!("70 dear texts by rows: {d:?}");
    assert!(d[0] > 70 * 1_250_000 && d[5] == 0, "{d:?}");
}
/// F16: a full heap says nothing of the font: no strike, nothing kept, and the glyph is there when the heap has room again.
#[test]
fn no_room_is_not_a_strike() {
    within("no_room_is_not_a_strike", 20, 24, plain, |b| {
        let mut e = Engine::new(8 << 20);
        e.add_face("good", Role::Sans, false, Font::parse(b).unwrap());
        let mut cache = GlyphCache::new(64);
        draw(&mut e, "warm", INK, 1e6);
        let mut full: Vec<Vec<u8>> = Vec::with_capacity(4096);
        loop {
            let mut v = Vec::new();
            if v.try_reserve_exact(32 << 10).is_err() {
                break;
            }
            full.push(v);
        }
        full.truncate(full.len() - 2);
        let big = Style { size: 400.0, ..INK };
        for _ in 0..20 {
            draw(&mut e, "HAMBURG", big, 1e6);
            cache.get(0, &Font::parse(b).unwrap(), 40, 400.0, 0, 0);
        }
        let (none, strikes, kept) = (e.stats.no_room, e.strikes(0), cache.len());
        drop(full);
        assert!(none >= 100 && strikes == 0 && e.trusted(0) && kept == 0 && cache.no_room == 20, "{none} {strikes} {kept}");
        assert!(draw(&mut e, "HAMBURG", big, 1e6).1 > 10_000);
        assert!(cache.get(0, &Font::parse(b).unwrap(), 40, 400.0, 0, 0).is_some());
    });
}
/// A record ages out, after twice the time when the face is put out again; without a clock the questions asked are one.
#[test]
fn a_record_ages_out() {
    let b = costly("tall-edges");
    let mut e = Engine::new(2 << 20);
    e.add_face("bad", Role::Sans, false, Font::parse(&b).unwrap());
    let put_out = |e: &mut Engine| {
        for k in 0..STRIKES {
            draw(e, "A", Style { size: 20.0 + k as f32, ..INK }, 1e6);
        }
        assert!(!e.trusted(0));
    };
    e.set_now(5000);
    put_out(&mut e);
    e.set_now(5000 + FORGET_MS - 1);
    assert!(!e.trusted(0));
    e.set_now(5000 + FORGET_MS + 1000);
    assert!(e.trusted(0) && e.strikes(0) == 0);
    let at = 6000 + FORGET_MS;
    put_out(&mut e);
    e.set_now(at + FORGET_MS + 2000);
    assert!(!e.trusted(0));
    e.set_now(at + 2 * FORGET_MS + 4000);
    assert!(e.trusted(0));

    // Struck now and then, never out: each wait is twice the last.
    let mut e = Engine::new(2 << 20);
    e.add_face("bad", Role::Sans, false, Font::parse(&b).unwrap());
    let mut now = 1;
    for round in 0..4 {
        e.set_now(now);
        draw(&mut e, "A", Style { size: 20.0, ..INK }, 1e6);
        assert_eq!(e.strikes(0), 1);
        e.set_now(now + (FORGET_MS << round) - 1);
        assert_eq!(e.strikes(0), 1, "{round}");
        now += (FORGET_MS << round) + 2000;
        e.set_now(now);
        assert_eq!(e.strikes(0), 0, "{round}");
    }
}
/// F29: a program that never tells the time, or tells one that stands still, gets a struck face back too: after so many questions.
/// Three hostile faces and no other, as the kernel's could be.
#[test]
fn nobody_tells_the_time() {
    let b = costly("tall-edges");
    for told in [false, true] {
        let mut e = Engine::new(2 << 20);
        for (n, role) in [("sans", Role::Sans), ("fallback", Role::Fallback), ("dejavu", Role::Fallback)] {
            e.add_face(n, role, false, Font::parse(&b).unwrap());
        }
        if told {
            e.set_now(777);
        }
        let mut k = 0;
        while (0..3).any(|i| e.trusted(i)) {
            draw(&mut e, "A", Style { size: 20.0 + k as f32, ..INK }, 1e6);
            k += 1;
            assert!(k < 100);
        }
        let mut waits = Vec::new();
        for _ in 0..3 {
            let mut asked = 0u64;
            while !e.trusted(0) {
                if told {
                    e.set_now(777);
                }
                e.measure(b"AA", INK);
                asked += 1;
                assert!(asked < 1 << 20, "until restart");
            }
            waits.push(asked);
            for k in 0..STRIKES {
                draw(&mut e, "A", Style { size: 20.0 + k as f32, ..INK }, 1e6);
            }
        }
        println!("time told {told}: a face is back after {waits:?} questions");
        assert!(told || waits[0] <= FORGET_ASKED && waits[1] <= 2 * FORGET_ASKED + 2 && waits[2] <= 4 * FORGET_ASKED + 2);
    }
}
/// F32, F39: a console's cell, and a text of one character (the kernel's shell in a window draws its lines so), ages a hostile face's
/// record by a 64th of a question, and a text by a whole one: neither brings it back at every few lines, and each alone does in the end.
#[test]
fn a_cell_is_a_64th_of_a_question() {
    let b = costly("tall-edges");
    let good = plain();
    let mono = Style { role: Role::Mono, ..INK };
    for (name, weight) in [("cells", CELLS as u64), ("texts of one character", CELLS as u64), ("texts of one long character", CELLS as u64), ("texts", 1)] {
        let mut e = Engine::new(2 << 20);
        e.add_face("bad", Role::Sans, false, Font::parse(&b).unwrap());
        e.add_face("good", Role::Mono, false, Font::parse(&good).unwrap());
        let mut k = 0;
        while e.trusted(0) {
            draw(&mut e, "AA", Style { size: 20.0 + k as f32, ..INK }, 1e6);
            k += 1;
        }
        let before = e.steps(0);
        let mut asked = 0u64;
        while !e.trusted(0) {
            let c = char::from(33 + (asked % 94) as u8);
            let _ = match name {
                "cells" => e.draw_char_with(c, mono, 0.0, 14.0, 0, &mut |_, _, _| ()),
                "texts of one character" => e.draw_with(c.encode_utf8(&mut [0; 4]).as_bytes(), mono, 0.0, 14.0, None, None, 0, &mut |_, _, _| ()),
                "texts of one long character" => e.measure("\u{416}".as_bytes(), mono),
                _ => e.measure(b"AA", mono),
            };
            asked += 1;
            assert!(asked <= FORGET_ASKED * weight, "{name}: until restart");
        }
        println!("{name}: back after {asked}");
        assert!(asked > (FORGET_ASKED - 16) * weight && e.steps(0) == before, "{name}: {asked}");
    }
}
/// F34: another `bold_weight` is another width, of a text measured before too.
#[test]
fn a_kept_width_knows_the_bold_weight() {
    let b = plain();
    let engine = |w| {
        let mut e = Engine::new(2 << 20);
        e.add_face("noto", Role::Sans, false, Font::parse(&b).unwrap());
        e.bold_weight = w;
        e
    };
    let st = Style { bold: true, size: 20.0, ..INK };
    let of = |e: &mut Engine| e.measure(b"Hamburgefonts", st);
    let (six, nine) = (of(&mut engine(600)), of(&mut engine(900)));
    assert!(nine > six);
    let mut e = engine(600);
    assert_eq!(of(&mut e), six);
    e.bold_weight = 900;
    assert_eq!(of(&mut e), nine);
    e.bold_weight = 600;
    assert_eq!(of(&mut e), six);
}
/// F15: fifty costly new lines over frames. No frame does more than its budget and the one thing at its edge, each gets on, the
/// caller is told, and it ends. A sound face's page comes out as without frames.
#[test]
fn a_frame_ends_on_its_budget() {
    let lines: Vec<String> = (0..50u32).map(|l| (0..60u32).map(|k| char::from(33 + ((k * 7 + l * 13) % 90) as u8)).collect()).collect();
    let bad = boxed(160, 16, 12);
    let good = plain();
    for (name, b, budget) in [("hostile", &bad, FrameBudget::frame()), ("sound", &good, FrameBudget::new(1 << 22))] {
        let page = |e: &mut Engine| -> Vec<(usize, i32, i32, u8)> {
            let mut px = Vec::new();
            for (k, l) in lines.iter().enumerate() {
                e.draw_with(l.as_bytes(), Style { size: 14.0 + (k % 5) as f32, ..INK }, 0.0, 20.0, None, None, 0, &mut |x, y, a| px.push((k, x, y, a)));
            }
            px
        };
        let engine = || {
            let mut e = Engine::new(8 << 20);
            e.add_face(name_of(name), Role::Sans, false, Font::parse(b).unwrap());
            e
        };
        let (mut e, mut f) = (engine(), budget);
        let (mut paid, mut last);
        let mut frames = Vec::new();
        loop {
            let before = e.steps(0);
            e.begin_frame(f);
            last = page(&mut e);
            f = e.end_frame().unwrap();
            paid = e.steps(0) - before;
            frames.push(paid);
            // One glyph or one text more than the budget.
            assert!(f.paid() <= (1 << 27 + 4) && paid <= f.paid() + 12_000_000, "{paid}");
            if !f.again() {
                break;
            }
            f = f.next();
            assert!(frames.len() < 40);
        }
        println!("{name}: steps of each frame {frames:?}, put off at the end {}, trusted {}", f.put_off(), e.trusted(0));
        assert!(frames.len() > 1 && frames[0] <= (1 << 27) + 12_000_000);
        if name == "sound" {
            assert!(!f.put_off() && last == page(&mut engine()), "drawn otherwise");
        }
    }
}
fn name_of(n: &'static str) -> &'static str {
    n
}
/// F17: each mark given its new ligature after a ligature is paid for.
#[test]
fn relabelled_marks_are_paid_for() {
    // `ccmp` makes one ligature of the base and the first mark, again and again: a ligature of one component over the base.
    let n = 5000;
    let lig = |set: &[u16]| [w(&[1, 8, 1, 14]), w(&[1, 1, 1]), w(&[1, 4]), w(set)].concat();
    let classes = (b"GDEF", [w(&[1, 0, 12, 0, 0, 0]), w(&[2, 2, 1, 1, 2, 2, 60, 3])].concat()) as Table;
    let b = sfnt(200, &[letters(), classes, layout(b"GSUB", b"DFLT", b"ccmp", 40, 4, 8, 1, &lig(&[1, 1]))]);
    let f = Font::parse(&b).unwrap();
    let marks = |k: usize| counted::shape(&f, &format!("A{}", "B".repeat(k))).1 .0;
    let (few, many) = (marks(10), marks(n));
    println!("40 ligatures of one component before {n} marks: {many} steps, before 10: {few}");
    assert!(many - few >= 39 * n as u64, "{many} after {few}");
}
/// F18: a long run of marks on one base is a line's work, not its square, and no strike.
#[test]
fn a_long_run_of_marks_is_no_strike() {
    let b = plain();
    let f = Font::parse(&b).unwrap();
    let mut e = Engine::new(2 << 20);
    e.add_face("good", Role::Sans, false, f);
    for marks in [&['\u{301}'][..], &['\u{301}', '\u{323}'], &['\u{300}', '\u{308}', '\u{327}', '\u{35C}']] {
        for n in [1000, 5000, 20_000] {
            let t: String = std::iter::once('e').chain(marks.iter().copied().cycle().take(n)).collect();
            let (g, (paid, had)) = counted::shape(&f, &t);
            println!("{n:6} marks of {} kinds: {} glyphs, {paid} of {had}, {:.1} %", marks.len(), g.len(), 100.0 * paid as f64 / had as f64);
            assert!(paid <= had / 4, "{n} marks: {paid} of {had}");
            e.measure(t.as_bytes(), INK);
        }
    }
    assert_eq!(e.strikes(0), 0);
}
/// F21: lines of dense CJK, every glyph new: thirty strokes of 22 points in a box of one em, three tuples of `gvar` moving them all,
/// each character its own glyph. A synthetic set, as no CJK face is on the build host.
#[test]
fn a_line_of_dense_glyphs_has_four_times_its_need() {
    let b = dense(true);
    let base = Font::parse(&b).unwrap();
    let f = base.with_variations(&[(*b"wght", 700.0)]);
    let mut e = Engine::new(512 << 10);
    e.add_face("dense", Role::Sans, false, base);
    let text: String = (33..=126u8).map(char::from).collect();
    for px in [6.0, 9.0, 13.0, 16.0, 20.0, 26.0, 32.0, 40.0, 64.0, 100.0] {
        let glyph = |g: u16| counted::glyph(&f, g, px).1;
        let ((one, had), line) = (glyph(1), (1..=94).map(|g| glyph(g).0).sum::<u64>());
        // The four positions of one em each: a long line of a page makes them all.
        let share = [(one, had), (line, counted::line(px, 94)), (one, counted::line(px, 1))].map(|(a, b)| 100.0 * a as f64 / b as f64);
        println!("dense at {px:3} px: a glyph {one}, {:.1} % of its budget; 94 new ones {:.1} % of the line's", share[0], share[1]);
        assert!(share.iter().all(|&s| s <= 25.0), "{px}: {share:?}");
        for _ in 0..3 {
            draw(&mut e, &text, Style { size: px, bold: true, ..INK }, 1e6);
        }
    }
    assert!(e.trusted(0) && e.strikes(0) == 0);
}
/// F27: the same faces with no `HVAR`, so that every advance comes out of `gvar`: sound text in ordinary sizes, shaped and drawn from
/// its first time on, without a strike, and an advance is worked out one time for a glyph and an instance.
#[test]
fn a_dense_face_without_hvar_is_no_strike() {
    let b = dense(false);
    let f = Font::parse(&b).unwrap();
    let text: String = (33..=126u8).map(char::from).collect();
    let bold = f.with_variations(&[(*b"wght", 700.0)]);
    let (one, (paid, had)) = counted::advance(&bold, 1);
    let shaped = counted::shape(&bold, &text).1;
    println!("dense without HVAR: an advance {paid} of {had} steps, 94 characters shaped {} of {}", shaped.0, shaped.1);
    assert!(one > 0 && paid <= had / 100 && shaped.0 <= shaped.1 / 20);
    let mut e = Engine::new(2 << 20);
    e.add_face("dense", Role::Sans, false, f);
    e.set_now(1);
    for px in [9.0, 13.0, 16.0, 20.0, 26.0, 40.0] {
        let st = Style { size: px, bold: true, ..INK };
        for k in 0..STRIKES * 2 {
            // Different texts, or the second would come from the cache.
            let t = text.chars().cycle().skip(k).take(94).collect::<String>();
            let g = e.resolve(t.as_bytes(), st);
            assert!(g.len() == 94 && g.iter().all(|g| g.glyph != 0 && g.adv > 0.9 * px), "{px}");
            assert!(draw(&mut e, &t, st, 1e6).1 > 94 * 20, "{px}");
        }
    }
    assert!(e.trusted(0) && e.strikes(0) == 0);
}
/// What only a struck face has is drawn from it character by character while it is trusted, and not as boxes from the next one.
#[test]
fn a_struck_face_still_gives_its_own_characters() {
    let bad = costly_shaping().into_iter().find(|f| f.0 == "reverse-subtables").unwrap().1;
    let other = sfnt(200, &[cmap12(&[[0x900, 0x97F, 60]])]);
    let mut e = Engine::new(2 << 20);
    e.add_face("bad", Role::Sans, false, Font::parse(&bad).unwrap());
    e.add_face("script", Role::Script, false, Font::parse(&other).unwrap());
    for _ in 0..2 {
        let g = e.resolve("abc\u{915}".as_bytes(), INK);
        assert_eq!(g.iter().map(|g| (g.face, g.glyph != 0)).collect::<Vec<_>>(), [(0, true), (0, true), (0, true), (1, true)]);
    }
    assert_eq!(e.strikes(0), 1);
}
/// F14: a caller that looks for how much of a text fits measures every prefix, at every redraw: worked out one time.
#[test]
fn prefixes_are_measured_one_time() {
    let b = plain();
    let mut e = Engine::new(2 << 20);
    e.add_face("sans", Role::Sans, false, Font::parse(&b).unwrap());
    e.set_now(1);
    let name = "abcdefghijklmnopqrstuvwxyz".repeat(4);
    let mut fit = |px: f32| {
        let before = e.steps(0);
        let mut n = name.len();
        while e.measure(&name.as_bytes()[..n], Style { size: px, ..INK }) > 100.0 {
            n -= 1;
        }
        (n, e.steps(0) - before)
    };
    let d: Vec<_> = (0..4).map(|_| fit(14.0)).collect();
    println!("how much of 104 letters fits, asked again: {d:?}");
    assert!(d[0].0 < 40 && d[0].1 > 0 && d[1..].iter().all(|x| *x == (d[0].0, 0)));
    assert!(fit(15.0).1 > 0);
}
/// F24: an engine's own allowance, for a caller with no frames: over any time the new work is what it held and what time gave back,
/// and one thing at the edge; what was put off is said, and is drawn in the end as it is without a bound.
#[test]
fn an_allowance_is_filled_by_time() {
    let b = boxed(160, 16, 12);
    let good = plain();
    let (holds, per_ms) = (1u64 << 24, 1u64 << 14);
    for (name, b) in [("hostile", &b), ("sound", &good)] {
        let mut e = Engine::new(8 << 20);
        e.add_face("face", Role::Sans, false, Font::parse(b).unwrap());
        e.set_allowance(Some(FrameBudget::standing_of(holds, per_ms)));
        e.set_now(1000);
        let page = |e: &mut Engine| -> usize {
            (0..50usize)
                .map(|l| {
                    let t: String = (0..60).map(|k| char::from(33 + ((k * 7 + l * 13) % 90) as u8)).collect();
                    draw(e, &t, Style { size: 14.0 + (l % 5) as f32, ..INK }, 1e6).1
                })
                .sum()
        };
        let (start, mut ms, mut ink, mut redraws) = (e.steps(0), 0u64, page(&mut e), 0);
        while redraws < 2000 && ms < 1_000_000 {
            ms += 16;
            e.set_now(1000 + ms);
            if e.owed() {
                ink = page(&mut e);
                redraws += 1;
            }
            let paid = e.steps(0) - start;
            assert!(paid <= holds + per_ms * ms + 12_000_000, "{name}: {paid} in {ms} ms");
        }
        let mut free = Engine::new(8 << 20);
        free.add_face("face", Role::Sans, false, Font::parse(b).unwrap());
        println!("{name}: {} steps, {redraws} redraws, ink {ink}, without a bound {}", e.steps(0) - start, page(&mut free));
        assert!(redraws > 0 && (name == "hostile" || ink == page(&mut free)), "{name}");
    }
}
/// F28: a budget that grew goes back when nothing is put off, and one that is at its largest is asked for again at a slow rate.
#[test]
fn a_frame_grows_and_shrinks() {
    let b = plain();
    let mut e = Engine::new(2 << 20);
    e.add_face("good", Role::Sans, false, Font::parse(&b).unwrap());
    let (mut a, mut now, mut k) = (Allowance::new(FrameBudget::new(1 << 16)), 0u64, 0);
    let mut frame = |a: &mut Allowance, texts: usize, now: u64| {
        e.begin_frame(a.frame());
        for _ in 0..texts {
            k += 1;
            e.measure(format!("text {k}").as_bytes(), INK);
        }
        let f = e.end_frame().unwrap();
        a.done(&f, now);
        f.wait_ms()
    };
    assert_eq!(frame(&mut a, 1, now), None);
    assert!(!a.owed(now));
    for _ in 0..4 {
        assert_eq!(frame(&mut a, 1000, now), Some(0));
        assert!(a.owed(now) && !a.owed(now));
    }
    // 2^20 steps, the most: then not at once, but again.
    now = 5;
    assert_eq!(frame(&mut a, 1000, now), Some(16));
    assert!(!a.owed(now + 15) && a.owed(now + 16));
    assert_eq!(frame(&mut a, 0, now), None);
    assert_eq!(frame(&mut a, 1000, now), Some(0), "not of the first size again");
}
/// F26: a bitmap in a box no real glyph has is not copied into every cell of a console.
#[test]
fn a_vast_glyph_is_not_copied_into_cells() {
    let mono = |b: &[u8]| {
        let mut e = Engine::new(2 << 20);
        e.add_face("mono", Role::Mono, false, Font::parse(b).unwrap());
        let mut n = 0;
        for k in 0..940 {
            e.draw_char_with(char::from(33 + (k % 94) as u8), Style { size: 14.0, role: Role::Mono, ..INK }, 0.0, 400.0, 0, &mut |_, _, _| n += 1);
        }
        n
    };
    assert_eq!(mono(&boxed(4, 75, 37)), 0);
    assert!(mono(&plain()) > 10_000);
}
/// F19: whether the faces that are trusted can draw Latin, for UI text and for a console.
#[test]
fn whether_latin_can_be_drawn() {
    let (good, bad) = (plain(), costly("tall-edges"));
    let script = sfnt(200, &[cmap12(&[[0x900, 0x97F, 60]])]);
    let ask = |faces: &[(Role, bool, &[u8])]| {
        let mut e = Engine::new(2 << 20);
        for &(role, bold, b) in faces {
            e.add_face("face", role, bold, Font::parse(b).unwrap());
        }
        (e.can_draw_ui_text(), e.can_draw_console_text())
    };
    assert_eq!(ask(&[]), (false, false));
    assert_eq!(ask(&[(Role::Script, false, &script)]), (false, false));
    assert_eq!(ask(&[(Role::Sans, false, &script)]), (false, false));
    assert_eq!(ask(&[(Role::Sans, true, &good)]), (false, false));
    assert_eq!(ask(&[(Role::Mono, false, &good)]), (false, true));
    assert_eq!(ask(&[(Role::Script, false, &script), (Role::Fallback, false, &good)]), (true, true));
    assert_eq!(ask(&[(Role::Sans, false, &good)]), (true, true));
    // A sans that has Latin and is put out: what is left are boxes from the script face.
    let latin = {
        // All of ASCII to glyph 1 of a face that costs too much.
        let at = bad.windows(4).position(|t| t == b"cmap").unwrap();
        let o = u32::from_be_bytes(bad[at + 8..at + 12].try_into().unwrap()) as usize;
        let mut b = bad.clone();
        let groups: Vec<u32> = [[33, 33, 1], [34, 126, 1]].concat();
        b[o + 28..o + 52].copy_from_slice(&l(&groups));
        b
    };
    let mut e = Engine::new(2 << 20);
    e.add_face("script", Role::Script, false, Font::parse(&script).unwrap());
    e.add_face("bad", Role::Sans, false, Font::parse(&latin).unwrap());
    let had = e.can_draw_ui_text();
    for k in 0..STRIKES {
        draw(&mut e, "!", Style { size: 20.0 + k as f32, ..INK }, 1e6);
    }
    assert!(!e.trusted(1) && !e.can_draw_ui_text() && !e.chain_names(&INK).is_empty(), "{had}");
    e.insert_face(0, "mono", Role::Mono, false, Font::parse(&good).unwrap());
    assert!(!e.can_draw_ui_text() && e.can_draw_console_text());
}
/// The record a host program keeps: texts, advances, frames.
#[test]
fn a_book_remembers() {
    let (bad, good) = (costly_shaping().into_iter().find(|f| f.0 == "reverse-subtables").unwrap().1, plain());
    let (bad, good) = (Font::parse(&bad).unwrap(), Font::parse(&good).unwrap());
    let mut b = Book::default();
    b.set_now(1);
    let shape = |b: &mut Book, t: &str| b.shape(&[7, 9], &[&bad, &good], t, &ShapeOptions::default(), Direction::Ltr, &[], &|_, _| true);
    let (g, how) = shape(&mut b, "abc");
    assert!(how == Answer::Whole && g.len() == 3 && g.iter().all(|g| g.0 == 1));
    for k in 0..STRIKES {
        shape(&mut b, &"abc".repeat(k + 1));
    }
    assert!(!b.trusted(7) && b.trusted(9));
    // Alone, a face known to go over on a text is laid out character by character; one that is out gives nothing.
    let one = |b: &mut Book, t: &str| b.shape(&[8], &[&bad], t, &ShapeOptions::default(), Direction::Ltr, &[], &|_, _| true);
    one(&mut b, "abc");
    assert!(matches!(one(&mut b, "abc"), (g, Answer::Plain) if g.len() == 3 && g[0].1.glyph == bad.glyph_index('a')));
    b.begin_frame(FrameBudget::new(1000));
    assert_eq!(shape(&mut b, "one").1, Answer::Whole);
    assert_eq!(shape(&mut b, "two").1, Answer::PutOff);
    assert!(b.put_off());
    let f = b.end_frame().unwrap();
    assert!(f.again());
    b.begin_frame(f.next());
    assert_eq!(shape(&mut b, "two").1, Answer::Whole);
    b.end_frame();
    assert!(b.set_now(2 * FORGET_MS) && b.trusted(7));
    let t = costly("slow-advance");
    let v = Font::parse(&t).unwrap().with_variations(&[(*b"wght", 700.0)]);
    assert_eq!(b.advance(3, &v, 1), b.advance(3, &v, 1));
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
    for (n, b) in [("slow-advance", costly("slow-advance")), ("dense-no-hvar", dense(false)), ("NotoSans", plain())] {
        let p = put(n, &b);
        drawn += &format!("console {p} 20000 1\nconsole {p} 20000 2\nconsole {p} 20000 11\n");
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
