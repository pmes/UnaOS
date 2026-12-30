// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10618): the faces the tree ships, and small CFF and Type 1 ones, with bytes changed inside one table, read
//! through every entry point. A fixed seed, so a case number names a case. Each test runs in a child under a memory ceiling, on
//! a clock; within it a case may take two seconds ([`CASE_MS`]). A panic, an abort or a slow case is a red test that names the case.
//!
//! `FONT_FUZZ_CASES` sets the cases a face (300 by default). Cases the clock leaves over are printed as NOT RUN.

mod sizes_kit;
use font_core::hint::autofit::AutoHinter;
use font_core::hint::Hinting;
use font_core::raster::{rasterize_glyph_hinted, rasterize_glyph_mode};
use font_core::ui::{Engine, Role, Style};
use font_core::{Font, Path, RenderMode, ShapeOptions};
use sizes_kit::make::{cff, cmap12, sfnt_em, stems, type1};
use sizes_kit::within;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

const TEXTS: &[&str] = &[
    "AVATAR office e\u{301}\u{323} -> != 1/2",
    "السَّلَامُ لا إله",
    "בְּרֵאשִׁית",
    "क्षत्रिय र्कि हिन्दी",
    "น้ำ กำลัง",
    "Ёж Ωμέγα 中文",
];

/// The tables of the font directory at the front of `d`: (offset, length).
fn tables(d: &[u8]) -> Vec<(usize, usize)> {
    let long = |at: usize| u32::from_be_bytes(d[at..at + 4].try_into().unwrap()) as usize;
    (0..u16::from_be_bytes([d[4], d[5]]) as usize).map(|i| (long(12 + 16 * i + 8), long(12 + 16 * i + 12))).collect()
}

/// One to eight changes in `d`: a byte, a word that counts or points far, or a few bytes copied from elsewhere in it.
fn change(r: &mut Rng, d: &mut [u8]) {
    if d.len() < 4 {
        return;
    }
    for _ in 0..1 + r.below(8) {
        // Half of them near the front, where the counts and offsets are.
        let span = if r.below(2) == 0 { d.len().min(64) } else { d.len() };
        let at = r.below(span - 3);
        match r.below(4) {
            0 => d[at] = r.next() as u8,
            1 => d[at & !1..][..2].copy_from_slice(&[[0u8, 0], [0xFF, 0xFF], [0x7F, 0xFF], [0x80, 0], [0, 1], [0xFF, 0xFE]][r.below(6)]),
            2 => {
                let near = r.below(d.len().min(0xFFFF)) as u16;
                d[at & !1..][..2].copy_from_slice(&near.to_be_bytes());
            }
            _ => {
                let n = (1 + r.below(12)).min(d.len() - at);
                let from = r.below(d.len() - n + 1);
                d.copy_within(from..from + n, at);
            }
        }
    }
}

/// Every entry point over one face.
fn read(d: &[u8], r: &mut Rng) {
    for i in 0..Font::face_count(d).min(3) {
        let _ = Font::parse_face(d, i);
    }
    let Ok(base) = Font::parse(d) else { return };
    let _ = (font_core::name::family_names(&base), base.unicode_map().len(), base.line_metrics(), base.x_height(), base.underline());
    let _ = (base.named_instances().len(), base.table_tags().count(), base.win_metrics(), base.cap_height());
    let mut faces = vec![base];
    if base.is_variable() {
        let hi: Vec<f32> = base.axes().iter().map(|a| a.default + (a.max - a.default) * 0.7).collect();
        faces.push(base.instance(&hi));
    }
    for f in &faces {
        let mut h = AutoHinter::new(f);
        for k in 0..10 {
            let g = if k < 6 { r.below(f.num_glyphs as usize) as u16 } else { f.glyph_index(['A', 'g', 'é', 'क'][k - 6]) };
            let px = [9.0, 13.0, 40.0, 300.0][r.below(4)];
            let _ = (f.advance(g), f.lsb(g), f.glyph_name(g), f.glyph_path(g).map(|p| p.is_empty()));
            let _ = rasterize_glyph_mode(f, g, px, 0.25, 0.5, RenderMode::Exact);
            let _ = rasterize_glyph_hinted(f, &mut h, g, px, 0.25, 0.0, RenderMode::SkiaAaa, Hinting::Slight);
        }
        for t in TEXTS {
            let _ = font_core::shape(f, t, &ShapeOptions::default());
        }
        let _ = font_core::layout_lines(f, TEXTS[0], 16.0, 60.0, &ShapeOptions::default());
    }
    let mut e = Engine::new(1 << 18);
    e.hinting = Hinting::Slight;
    e.add_face("face", Role::Sans, false, base);
    let mut px = vec![0u32; 300 * 40];
    let t = TEXTS[r.below(TEXTS.len())];
    e.draw_0rgb(&mut px, 300, 300, 40, 2.5, 30.0, t.as_bytes(), Style::new(Role::Sans, true, 19.0).with_features(r.next() as u8), 0);
}

/// Milliseconds one case (some fifty calls) may take: two seconds, ten times that in an unoptimised build.
const CASE_MS: u64 = if cfg!(debug_assertions) { 20_000 } else { 2000 };

/// The cases of one face for at most `secs` seconds: `case` builds and reads the bytes of one.
fn cases(name: &str, secs: u64, case: impl Fn(&mut Rng)) {
    static AT: AtomicU64 = AtomicU64::new(0);
    static SINCE: AtomicU64 = AtomicU64::new(0);
    let n: u64 = std::env::var("FONT_FUZZ_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
    let t = Instant::now();
    let who = name.to_string();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(50));
        let (at, since) = (AT.load(Relaxed), SINCE.load(Relaxed));
        if at != 0 && at != u64::MAX && t.elapsed().as_millis() as u64 > since + CASE_MS && AT.load(Relaxed) == at {
            eprintln!("case {} of {who} takes more than {CASE_MS} ms", at - 1);
            std::process::abort();
        }
    });
    let (mut done, mut slowest) = (0, (0, 0));
    while done < n && t.elapsed() < Duration::from_secs(secs) {
        let from = t.elapsed().as_millis() as u64;
        SINCE.store(from, Relaxed);
        AT.store(done + 1, Relaxed);
        let mut r = Rng(0x9E37_79B9_7F4A_7C15 ^ (done + 1).wrapping_mul(0xD134_2543_DE82_EF95));
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(&mut r))).is_err() {
            panic!("case {done} of {name}");
        }
        slowest = slowest.max((t.elapsed().as_millis() as u64 - from, done));
        done += 1;
    }
    AT.store(u64::MAX, Relaxed);
    eprintln!("{name}: cases={done} slowest={} ms (case {})", slowest.0, slowest.1);
    if done < n {
        eprintln!("NOT RUN font_core::{name}: cases {done} to {n}, the {secs} s were over");
    }
}

/// The clock of one face: 20 s, or `FONT_FUZZ_SECS`.
fn secs() -> u64 {
    std::env::var("FONT_FUZZ_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(20)
}

fn face(test: &str, file: &str) {
    let path = format!("{}/{file}", env!("CARGO_MANIFEST_DIR"));
    within(test, 2 * secs(), 256, || std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}")), |b| {
        let t = tables(b);
        cases(test, secs(), |r| {
            let mut d = b.to_vec();
            let (at, len) = t[r.below(t.len())];
            change(r, &mut d[at..at + len]);
            if r.below(8) == 0 {
                d.truncate(r.below(b.len()));
            }
            read(&d, r);
        });
    });
}

#[test]
fn inter_changed() {
    face("inter_changed", "../../../../fonts/inter/InterVariable.ttf");
}
#[test]
fn jetbrains_mono_changed() {
    face("jetbrains_mono_changed", "../../../../fonts/jetbrains-mono/JetBrainsMono-Variable.ttf");
}
#[test]
fn noto_sans_changed() {
    face("noto_sans_changed", "../../../../fonts/noto-sans/NotoSans-Variable.ttf");
}
#[test]
fn the_synthetic_bidi_face_changed() {
    face("the_synthetic_bidi_face_changed", "tests/data/fontbidi_synth.ttf");
}

/// A CFF face of stems, masks, curves, flex and subroutines: its table changed, the rest left alone.
#[test]
fn a_cff_face_changed() {
    let n = |v: i16| [vec![28], v.to_be_bytes().to_vec()].concat();
    let make = move || {
        let curves = [n(300), n(200), vec![21], n(40), n(90), vec![5], [169, 159, 149, 189, 129, 119].to_vec(), vec![8], [149; 13].to_vec(), vec![12, 35, 11]].concat();
        let masked = [stems(), vec![19], vec![0xA5; 12], n(100), vec![22, 32, 29], vec![20], vec![0x5A; 12], n(-60), vec![6, 32, 29, 14]].concat();
        let blues = [vec![124, 154], n(500), vec![149], n(200), vec![149, 6], n(-200), vec![149, 7], n(39), vec![12, 10]].concat();
        let map: Vec<[u32; 3]> = vec![[0x41, 0x5A, 1], [0x61, 0x7A, 1], [0x915, 0x939, 1]];
        sfnt_em(60, 1000, &[cmap12(&map), cff(&(0..60).map(|g| if g == 0 { vec![14] } else { masked.clone() }).collect::<Vec<_>>(), &[curves], &blues)])
    };
    within("a_cff_face_changed", 2 * secs(), 256, make, |b| {
        let (at, len) = *tables(b).last().unwrap();
        cases("a_cff_face_changed", secs(), |r| {
            let mut d = b.to_vec();
            let t = &mut d[at..at + len];
            // The front (header, DICT and INDEXes) or the charstrings and Private DICT behind them.
            let cut = if r.below(3) == 0 { 0 } else { 60 };
            change(r, &mut t[cut..]);
            read(&d, r);
        });
    });
}

#[test]
fn a_type1_face_changed() {
    within("a_type1_face_changed", 2 * secs(), 64, || vec![0; 4], |_| {
        let whole = font_core::type1::Type1Font::parse(&type1(|_| {})).expect("the face unchanged");
        assert!(whole.outline("Aacute", &mut Path::new()).is_some());
        cases("a_type1_face_changed", secs(), |r| {
            let mut d = type1(|p| change(r, p));
            if r.below(3) == 0 {
                change(r, &mut d);
            }
            let Some(f) = font_core::type1::Type1Font::parse(&d) else { return };
            for g in f.glyph_names() {
                let _ = f.outline(g, &mut Path::new());
            }
            let _ = (f.encoding_name(65), f.has_glyph("A"));
        });
    });
}
