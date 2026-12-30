// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10610): the budgets change nothing for the faces the tree ships. Each face is read whole at five
//! instances (names, the character map, advances, outlines, coverage, hinted coverage, shaping, the desktop engine) and hashed
//! (FNV-1a, 64 bits). `SAME` holds the hashes this file printed on 48f9cd707, before the first budget; the hinted coverage and the
//! desktop engine's have been taken again with the port to FreeType 2.15.0's accents (LEDGER SR10836), and nothing else moved.
//!
//! `FONT_SAME_DIR=<dir>` prints the hashes of every font file under `dir` instead (a wider before/after, compared by hand).

use font_core::hint::autofit::AutoHinter;
use font_core::hint::Hinting;
use font_core::raster::{rasterize_glyph_hinted, rasterize_glyph_mode};
use font_core::ui::{Engine, Role, Style};
use font_core::{Font, GlyphBitmap, OutlineSink, RenderMode, ShapeOptions};

struct H(u64);
impl H {
    fn new() -> H {
        H(0xcbf2_9ce4_8422_2325)
    }
    fn b(&mut self, b: &[u8]) {
        for &x in b {
            self.0 = (self.0 ^ x as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    fn i(&mut self, v: i64) {
        self.b(&v.to_le_bytes());
    }
    fn f(&mut self, v: f32) {
        self.b(&v.to_bits().to_le_bytes());
    }
    fn bm(&mut self, b: Option<GlyphBitmap>) {
        match b {
            Some(b) => {
                for v in [b.width as i64, b.height as i64, b.left as i64, b.top as i64] {
                    self.i(v);
                }
                self.b(&b.data);
            }
            None => self.i(-1),
        }
    }
}
impl OutlineSink for H {
    fn move_to(&mut self, x: f32, y: f32) {
        self.i(1);
        self.f(x);
        self.f(y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.i(2);
        self.f(x);
        self.f(y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.i(3);
        for v in [a, b, x, y] {
            self.f(v);
        }
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.i(4);
        for v in [a, b, c, d, x, y] {
            self.f(v);
        }
    }
    fn close(&mut self) {
        self.i(5);
    }
}

const TEXTS: &[&str] = &[
    "The quick brown fox jumps over the lazy dog 0123456789 (AVATAR Tokyo, office, waffle) -> != === <= www ://",
    "Ελληνικά ΆΈΉ και Кириллица Ёж йод Њ; Tiếng Việt ở đây ắ ẫ; Åsa ça e\u{0301}\u{0323} o\u{0308}\u{0304}",
    "مرحبا بالعالم السَّلَامُ لا إله",
    "שלום עולם בְּרֵאשִׁית",
    "नमस्ते दुनिया क्षत्रिय र्क्ष हिन्दी कि त्र्य",
    "สวัสดีครับ น้ำ กำลัง ที่นี่",
    "日本語 中文 한국어 ①②③ ½ ⅓ → ← ▶ ✓ \u{1F600} fi ffi",
];

fn face(data: &[u8], step: usize) -> [u64; 8] {
    let base = Font::parse(data).unwrap();
    let mut out = [0u64; 8];
    let (mut names, mut map) = (H::new(), H::new());
    for r in font_core::name::records(&base) {
        names.b(format!("{r:?}").as_bytes());
    }
    for v in font_core::name::family_names(&base) {
        names.b(v.as_bytes());
    }
    for (c, g) in base.unicode_map() {
        map.i(c as i64);
        map.i(g as i64);
    }
    out[0] = names.0;
    out[1] = map.0;
    let mut faces = vec![base];
    if base.is_variable() {
        let ax = base.axes();
        let lo: Vec<f32> = ax.iter().map(|a| a.min).collect();
        let hi: Vec<f32> = ax.iter().map(|a| a.max).collect();
        let mid: Vec<f32> = ax.iter().map(|a| a.default + (a.max - a.default) * 0.37).collect();
        let low: Vec<f32> = ax.iter().map(|a| a.default - (a.default - a.min) * 0.61).collect();
        faces.extend([base.instance(&lo), base.instance(&hi), base.instance(&mid), base.instance(&low)]);
    }
    let (mut adv, mut lines, mut cov, mut hint, mut text, mut desk) = (H::new(), H::new(), H::new(), H::new(), H::new(), H::new());
    for (k, f) in faces.iter().enumerate() {
        let mut ah = AutoHinter::new(f);
        for g in 0..f.num_glyphs {
            adv.i(f.advance(g) as i64);
            let whole = f.outline(g, &mut lines);
            lines.i(whole as i64);
            if (g as usize + k) % step == 0 {
                cov.bm(rasterize_glyph_mode(f, g, 13.0, 0.25, 0.0, RenderMode::SkiaAaa));
                hint.bm(rasterize_glyph_hinted(f, &mut ah, g, 13.0, 0.25, 0.0, RenderMode::SkiaAaa, Hinting::Slight));
            }
            if (g as usize + k) % (step * 8) == 0 {
                cov.bm(rasterize_glyph_mode(f, g, 93.5, 0.0, 0.5, RenderMode::Exact));
                hint.bm(rasterize_glyph_hinted(f, &mut ah, g, 27.0, 0.0, 0.0, RenderMode::Exact, Hinting::Slight));
            }
        }
        for t in TEXTS {
            for o in [ShapeOptions::default(), ShapeOptions { kerning: false, ligatures: false }] {
                text.b(format!("{:?}", font_core::shape(f, t, &o)).as_bytes());
            }
            text.b(format!("{:?}", font_core::shape::layout_lines(f, t, 14.0, 120.0, &ShapeOptions::default())).as_bytes());
        }
    }
    for hinting in [Hinting::None, Hinting::Slight] {
        let mut e = Engine::new(1 << 20);
        e.hinting = hinting;
        e.add_face("face", Role::Sans, false, base);
        for (i, t) in TEXTS.iter().enumerate() {
            let mut px = vec![0xFFFFFFu32; 900 * 64];
            let s = Style::new(Role::Sans, i % 2 == 1, 11.0 + 3.0 * i as f32).with_features(i as u8 * 37);
            let w = e.draw_0rgb(&mut px, 900, 900, 64, 3.3, 40.0, t.as_bytes(), s, 0x202020);
            desk.f(w);
            for p in px {
                desk.i(p as i64);
            }
        }
    }
    for (o, h) in out[2..].iter_mut().zip([adv.0, lines.0, cov.0, hint.0, text.0, desk.0]) {
        *o = h;
    }
    out
}

/// (file from the crate's directory, [names, map, advances, outlines, coverage, hinted, shaping, desktop]).
const SAME: &[(&str, [u64; 8])] = &[
    (
        "../../../../fonts/inter/InterVariable.ttf",
        [
            0x7d76_aae0_647a_d2ef, 0xd94a_ff4d_fa3c_8acc, 0x19a6_c92f_af9a_efe5, 0xe879_bd31_5466_3120,
            0x1c25_31d6_69d9_de8b, 0x7d99_b457_b1e7_6748, 0x6cc4_3c6d_5134_1bc7, 0x4ec2_e9ee_4727_b237,
        ],
    ),
    (
        "../../../../fonts/jetbrains-mono/JetBrainsMono-Variable.ttf",
        [
            0x9c97_f0e3_3d5e_cce8, 0x352d_2e48_54f7_b343, 0x64dc_2f31_b9c6_a255, 0xe25c_2c23_15bc_37e1,
            0xba4c_cb69_d2fb_2746, 0xf3e8_6e7c_91f9_0179, 0xc31d_3c53_6ce4_9227, 0xc260_dc10_1855_feaf,
        ],
    ),
    (
        "../../../../fonts/noto-sans/NotoSans-Variable.ttf",
        [
            0xfa20_d70d_27d7_d9cf, 0x29c2_744d_c937_999d, 0x323a_0bda_0a02_4e63, 0x442f_7e0c_746e_28de,
            0x0e00_f52c_8b53_4c7b, 0xa2fa_c7ee_9544_b3e4, 0x3e15_11bc_438b_eca3, 0x04fb_d9bd_f8ef_f3d8,
        ],
    ),
    (
        "tests/data/fontbidi_synth.ttf",
        [
            0xc834_63a6_3f7a_c3a5, 0x2937_3532_197c_879a, 0xc5c5_486a_b8ee_b14c, 0xdd64_8112_fdb4_d6ef,
            0x9142_d642_81d7_1218, 0xf609_934a_38ea_e829, 0x8647_e0dd_2964_f1cc, 0x1667_ad85_be43_0324,
        ],
    ),
];
const FILES: &[&str] = &[
    "../../../../fonts/inter/InterVariable.ttf",
    "../../../../fonts/jetbrains-mono/JetBrainsMono-Variable.ttf",
    "../../../../fonts/noto-sans/NotoSans-Variable.ttf",
    "tests/data/fontbidi_synth.ttf",
];

#[test]
fn the_shipped_faces_draw_as_before() {
    let mut bad = Vec::new();
    for p in FILES {
        let data = std::fs::read(format!("{}/{p}", env!("CARGO_MANIFEST_DIR"))).unwrap_or_else(|e| panic!("{p}: {e}"));
        let now = face(&data, 1);
        println!("    ({p:?}, {now:#018x?}),");
        match SAME.iter().find(|s| s.0 == *p) {
            Some(s) if s.1 == now => {}
            Some(s) => bad.push(format!("{p}: {:x?} was {:x?}", now, s.1)),
            None => bad.push(format!("{p}: no hash on record")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
#[ignore = "a wider before/after over FONT_SAME_DIR, compared by hand"]
fn a_directory_of_faces_hashed() {
    let Ok(dir) = std::env::var("FONT_SAME_DIR") else { return println!("NOT RUN font_core::a_directory_of_faces_hashed: FONT_SAME_DIR unset") };
    let (mut todo, mut files) = (vec![std::path::PathBuf::from(dir)], Vec::new());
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
    let next = std::sync::atomic::AtomicUsize::new(0);
    let rows = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                while let Some(p) = files.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let data = std::fs::read(p).unwrap();
                    if Font::parse(&data).is_ok() {
                        let row = format!("{} {:x?}", p.display(), face(&data, 2));
                        rows.lock().unwrap().push(row);
                    }
                }
            });
        }
    });
    let mut rows = rows.into_inner().unwrap();
    rows.sort();
    println!("{}\nfaces={}", rows.join("\n"), rows.len());
}
