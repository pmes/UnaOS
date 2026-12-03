// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERFACES-VARSPEED (LEDGER SR10255): the speed work changes no glyph. Two checks:
// 1. the cached shaping path (per-face plans, lookup start gates) gives exactly the uncached path's glyphs, for a
//    corpus, every vendored face, weights 100..900 and optical sizes 14..32;
// 2. the engine's shaped output for the corpus, across roles, weights and sizes, hashes to the value the SAME test
//    printed on the tree before the speed work (exec-aetherfaces 1f053f240, recorded in GOLDEN below).

use font_core::shape::{shape_fallback_cached, shape_fallback_with, ShapeCache, ShapeOptions};
use font_core::ui::{Engine, Role, Style};
use font_core::{Direction, Font};
use std::path::PathBuf;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

fn leak(p: PathBuf) -> Option<&'static [u8]> {
    std::fs::read(p).ok().map(|v| &*Box::leak(v.into_boxed_slice()))
}

fn vendored() -> Vec<(&'static str, Role, &'static [u8])> {
    let r = repo().join("fonts");
    vec![
        ("inter", Role::Sans, leak(r.join("inter/InterVariable.ttf")).unwrap()),
        ("jetbrains-mono", Role::Mono, leak(r.join("jetbrains-mono/JetBrainsMono-Variable.ttf")).unwrap()),
        ("noto-sans", Role::Fallback, leak(r.join("noto-sans/NotoSans-Variable.ttf")).unwrap()),
    ]
}

/// Optional script faces from the host's Noto packages (read when present, never fetched).
fn host_scripts() -> Vec<(&'static str, Role, &'static [u8])> {
    let d = PathBuf::from("/usr/share/fonts/truetype/noto");
    ["NotoSansArabic-Regular.ttf", "NotoSansHebrew-Regular.ttf", "NotoSansDevanagari-Regular.ttf", "NotoSansThai-Regular.ttf"]
        .iter()
        .filter_map(|f| leak(d.join(f)).map(|b| (*f, Role::Script, b)))
        .collect()
}

const CORPUS: &[&str] = &[
    "Welcome to Aether",
    "This page was read off the volume, parsed by html_core, styled by css_core and drawn with font_core \u{2014} three no_std cores.",
    "office ffi fl -> => != === <= >= :: 0x1F 1/2 \u{2116} (a) [b] {c} \"quoted\" 'single' \u{201C}curly\u{201D}",
    "AVATAR Ty Wa To LT Vo yo P. F, kerning WAV",
    "caf\u{00E9} na\u{00EF}ve r\u{00E9}sum\u{00E9} e\u{0301}\u{0323} \u{00C5}ngstr\u{00F6}m \u{0141}\u{00F3}d\u{017A} \u{1EA0}\u{1EC7}",
    "fn main() { let x = a.b()?; if x != 0 { return; } } // ligatures in JetBrains Mono",
    "\u{05E9}\u{05DC}\u{05D5}\u{05DD} \u{05E2}\u{05D5}\u{05DC}\u{05DD} and \u{0645}\u{0631}\u{062D}\u{0628}\u{0627} \u{0628}\u{0627}\u{0644}\u{0639}\u{0627}\u{0644}\u{0645} mixed 123",
    "\u{0928}\u{092E}\u{0938}\u{094D}\u{0924}\u{0947} \u{0926}\u{0941}\u{0928}\u{093F}\u{092F}\u{093E} \u{0E2A}\u{0E27}\u{0E31}\u{0E2A}\u{0E14}\u{0E35}\u{0E0A}\u{0E32}\u{0E27}\u{0E42}\u{0E25}\u{0E01}",
    "\u{0391}\u{03B8}\u{03AE}\u{03BD}\u{03B1} \u{041C}\u{043E}\u{0441}\u{043A}\u{0432}\u{0430} \u{10D7}\u{10D1}\u{10D8}\u{10DA}\u{10D8}\u{10E1}\u{10D8} \u{2714}\u{2192}\u{2211}\u{2588}",
];

/// The cached path (one cache per face, reused across strings and instances) gives the uncached path's glyphs.
#[test]
fn shape_gate_cache_is_bit_identical() {
    let mut faces = vendored();
    faces.extend(host_scripts());
    let fonts: Vec<Font<'static>> = faces.iter().map(|f| Font::parse(f.2).unwrap()).collect();
    let mut caches: Vec<ShapeCache> = fonts.iter().map(|_| ShapeCache::new()).collect();
    let o = ShapeOptions::default();
    let mut runs = 0;
    for w in [100.0f32, 400.0, 550.0, 700.0, 900.0] {
        for opsz in [14.0f32, 16.0, 22.0, 32.0] {
            let inst: Vec<Font> = fonts.iter().map(|f| f.with_variations(&[(*b"wght", w), (*b"opsz", opsz)])).collect();
            for first in 0..inst.len() {
                // each face first in turn, the rest behind it (the engine's fallback stacks)
                let mut order: Vec<usize> = vec![first];
                order.extend((0..inst.len()).filter(|&i| i != first));
                let refs: Vec<&Font> = order.iter().map(|&i| &inst[i]).collect();
                for t in CORPUS {
                    for extra in [&[][..], &[*b"tnum", *b"ss01"][..]] {
                        let plain = shape_fallback_with(&refs, t, &o, Direction::Auto, extra);
                        let cached = shape_fallback_cached(&refs, &mut caches, &order, t, &o, Direction::Auto, extra);
                        assert_eq!(plain, cached, "{t:?} wght={w} opsz={opsz} first={}", faces[first].0);
                        runs += 1;
                    }
                }
            }
        }
    }
    assert!(runs > 500, "{runs}");
}

/// FNV-1a over the engine's shaped output for the corpus: every role, sizes 11..32, weights 300..800, measured and
/// placed through the cached engine (the run cache too: each string is shaped, then asked again).
fn engine_hash() -> (u64, usize) {
    let mut e = Engine::new(1 << 20);
    for (n, r, b) in vendored() {
        e.add_face(n, r, false, Font::parse(b).unwrap());
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |v: u64| {
        for b in v.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    };
    let mut glyphs = 0;
    for _pass in 0..2 {
        for role in [Role::Sans, Role::Mono, Role::Serif] {
            for size in [11.0f32, 13.0, 16.0, 22.0, 32.0] {
                for w in [300u16, 400, 600, 800] {
                    let st = Style::new(e.draw_role(role), w >= 600, size).with_weight(w);
                    for t in CORPUS {
                        eat(e.measure(t.as_bytes(), st).to_bits() as u64);
                        for p in e.placed(t.as_bytes(), st) {
                            eat(p.face as u64 | (p.glyph as u64) << 8 | (p.x.to_bits() as u64) << 24);
                            eat(p.y.to_bits() as u64 | (p.adv.to_bits() as u64) << 32);
                            glyphs += 1;
                        }
                    }
                }
            }
        }
    }
    (h, glyphs)
}

/// The value `engine_hash` printed on exec-aetherfaces 1f053f240 (before AETHERFACES-VARSPEED), same corpus, same
/// faces (`SHAPE_HASH 0x… glyphs=…` from `cargo test --release -p font_core --test shape_cache -- --nocapture`).
const GOLDEN: (u64, usize) = (0x193268bd7c27f065, 56360);

#[test]
fn engine_shaped_output_matches_the_tree_before_the_speed_work() {
    let (h, n) = engine_hash();
    println!("SHAPE_HASH {h:#018x} glyphs={n}");
    if GOLDEN.1 != 0 {
        assert_eq!((h, n), GOLDEN, "the engine's shaped output moved");
    }
}
