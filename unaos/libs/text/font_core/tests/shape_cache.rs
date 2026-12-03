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

/// Every lookup of every vendored face (and the host's Noto script faces) has a READABLE start gate: a wrong coverage
/// offset in `ot::lookup_gate` turns gates to `None` (no gate: still correct, but the speed is lost silently) — this
/// counts them. Each gate is also non-empty where the lookup has subtables.
#[test]
fn every_lookup_has_a_gate() {
    let mut faces = vendored();
    faces.extend(host_scripts());
    for (name, _, b) in faces {
        let f = Font::parse(b).unwrap();
        for (gpos, t) in [(false, f.gsub.map(|g| g.0)), (true, f.gpos.map(|g| g.0))] {
            let Some(t) = t else { continue };
            let n = t.lookup_count();
            let gated = (0..n as u16).filter(|&i| font_core::ot::lookup_gate(&t, gpos, i).is_some()).count();
            assert_eq!(gated, n, "{name} {}: {gated} of {n} lookups gated", if gpos { "GPOS" } else { "GSUB" });
        }
    }
}

/// Every run collides in the run index (the test hook keys them all 0): the engine must still return each text's own
/// glyphs — the full compare behind the hash is what keeps a collision from drawing another run's text.
#[test]
fn run_index_collision_returns_the_right_run() {
    let mk = || {
        let mut e = Engine::new(1 << 20);
        for (n, r, b) in vendored() {
            e.add_face(n, r, false, Font::parse(b).unwrap());
        }
        e
    };
    let mut fresh = mk();
    let mut hit = mk();
    hit.collide_run_keys(true);
    let st = Style::new(Role::Sans, false, 16.0);
    for _pass in 0..2 {
        for t in CORPUS.iter().chain(["iiii", "WWWW", "office", "Ty"].iter()) {
            let want: Vec<(u16, u32)> = fresh.placed(t.as_bytes(), st).iter().map(|p| (p.glyph, p.x.to_bits())).collect();
            let got: Vec<(u16, u32)> = hit.placed(t.as_bytes(), st).iter().map(|p| (p.glyph, p.x.to_bits())).collect();
            assert_eq!(got, want, "{t:?}: a colliding run index returned another run");
            assert_eq!(hit.measure(t.as_bytes(), st).to_bits(), fresh.measure(t.as_bytes(), st).to_bits(), "{t:?}");
        }
    }
}

/// `delta_scaled` (region scalars taken once per instance) gives exactly `delta`'s value, bit for bit, for every
/// glyph's HVAR advance delta of every vendored variable face at a spread of instances (including fractional ones).
#[test]
fn delta_scaled_equals_delta_bit_for_bit() {
    let mut checked = 0;
    for (name, _, b) in vendored() {
        let f = Font::parse(b).unwrap();
        let Some(h) = f.hvar else { continue };
        let axes = f.coords().len().max(1);
        for c in [[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.5], [0.3127, 0.7771], [0.61, -0.23]] {
            let coords: Vec<f32> = c.iter().copied().take(axes).collect();
            let inst = f.with_normalized(&coords);
            let sc = h.store.scalars(inst.coords()).expect("few regions");
            for gid in 0..f.num_glyphs {
                let a = h.advance_delta(gid, inst.coords());
                let s = h.advance_delta_scaled(gid, &sc);
                assert_eq!(a.to_bits(), s.to_bits(), "{name} gid={gid} coords={coords:?}: {a} vs {s}");
                checked += 1;
            }
        }
    }
    assert!(checked > 10_000, "{checked}");
}

/// The plan cache keys plans by the instance's coordinates: a FeatureVariations table (font_core's synthetic
/// `FEATURE_VARIATIONS_PROBE`: `ss01` = lookup 0 (+1) at the default, lookup 1 (+2) at axis 0 >= 0.5) put on a
/// variable face, shaped through ONE cache at the default and then at axis 0 = 1.0, gives the uncached glyphs at
/// both — a plan keyed without coordinates would reuse the default's lookup at 1.0.
#[test]
fn plan_cache_keys_on_coordinates() {
    use font_core::layout::{Gsub, FEATURE_VARIATIONS_PROBE};
    // the first vendored variable face with a character mapped to glyph 1 (the probe's coverage)
    let (mut f, c) = vendored()
        .into_iter()
        .filter_map(|(_, _, b)| {
            let f = Font::parse(b).unwrap();
            let c = (0x20u32..0x11_0000).filter_map(char::from_u32).find(|&c| f.glyph_index(c) == 1)?;
            Some((f, c))
        })
        .next()
        .expect("a vendored face maps a character to glyph 1");
    f.gsub = Some(Gsub::parse(FEATURE_VARIATIONS_PROBE).expect("the probe parses"));
    f.gpos = None;
    let text: String = [c, c].iter().collect();
    let o = ShapeOptions::default();
    let extra = [*b"ss01"];
    let mut caches = vec![ShapeCache::new()];
    let mut seen = Vec::new();
    for coords in [[0.0f32], [1.0], [0.0], [0.75]] {
        let inst = f.with_normalized(&coords);
        let refs = [&inst];
        let plain = shape_fallback_with(&refs, &text, &o, Direction::Auto, &extra);
        let cached = shape_fallback_cached(&refs, &mut caches, &[0], &text, &o, Direction::Auto, &extra);
        assert_eq!(plain, cached, "coords={coords:?}");
        seen.push(plain[0].1.glyph);
    }
    assert_eq!(seen, [2, 3, 2, 3], "the probe's ss01 is +1 at the default and +2 at axis 0 >= 0.5");
}

/// The context-format-3 gate offset, on a synthetic GSUB (no vendored face carries a GSUB type 5 / GPOS type 7 format
/// 3 subtable): one lookup of type 5 whose format-3 subtable's first input coverage lists glyph 7 — its gate is
/// exactly {7}. Layout: header (lists at 10 / 12 / 14), empty script and feature lists, a lookup list of one lookup
/// at 18, its subtable at 26 (format 3, glyphCount 1, seqLookupCount 0, coverage at +8), coverage format 1 {7} at 34.
#[test]
fn context_format3_gate_reads_the_first_input_coverage() {
    use font_core::layout::Gsub;
    #[rustfmt::skip]
    const GSUB: [u8; 42] = [
        0, 1, 0, 0, 0, 10, 0, 12, 0, 14, // header 1.0
        0, 0, // ScriptList: 0
        0, 0, // FeatureList: 0
        0, 1, 0, 4, // LookupList: 1, lookup at +4
        0, 5, 0, 0, 0, 1, 0, 8, // Lookup: type 5, flag 0, 1 subtable at +8
        0, 3, 0, 1, 0, 0, 0, 8, // ContextSubstFormat3: glyphCount 1, seqLookupCount 0, coverage at +8
        0, 1, 0, 1, 0, 7, 0, 0, // Coverage format 1: {7} (+2 pad)
    ];
    let t = Gsub::parse(&GSUB).expect("the synthetic GSUB parses").0;
    let gate = font_core::ot::lookup_gate(&t, false, 0).expect("a format-3 context lookup has a gate");
    let set: Vec<usize> = (0..gate.len() * 64).filter(|&g| (gate[g / 64] >> (g % 64)) & 1 == 1).collect();
    assert_eq!(set, [7]);
}
