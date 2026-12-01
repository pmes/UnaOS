//! AETHERRADIUSCALC (SR416): a math function is ONE component of a box shorthand (css-values-4 §10; css-backgrounds-3
//! §5.1 `border-radius: <length-percentage>{1,4} [ / <length-percentage>{1,4} ]?`). The shorthands read their
//! components with `split_top_level` (and border-radius its `/` with `split_top_level_slash`), so `calc(10px + 10px)`,
//! `min()` / `max()` / `clamp()` and a `calc()` division are never cut at their inner spaces or slash into fragments
//! that drop the whole declaration (all four corners square).
mod common;
use common::*;
use layout_core::css::{apply_declaration, parse_flex_shorthand, split_top_level_slash, ParseCx, SpecifiedStyle};
use layout_core::taffy::style::{Dimension, LengthPercentage};

fn styled(decls: &[(&str, &str)]) -> SpecifiedStyle<TH> {
    let cx = ParseCx::default();
    let mut s = SpecifiedStyle::<TH>::default();
    for (prop, value) in decls {
        apply_declaration(prop, value, &mut s, &cx);
    }
    s
}

fn radius(value: &str) -> Option<[f32; 4]> {
    styled(&[("border-radius", value)]).paint.radius
}

#[test]
fn radius_calc_each_corner() {
    assert_eq!(radius("calc(10px + 10px)"), Some([20.0; 4]), "one calc radius sets all four corners");
    assert_eq!(radius("4px calc(1px + 1px) 6px calc(2px * 4)"), Some([4.0, 2.0, 6.0, 8.0]), "TL TR BR BL, two of them calc");
    assert_eq!(radius("calc(1px + 2px) 5px"), Some([3.0, 5.0, 3.0, 5.0]), "the two-value expansion with a calc");
    for (i, prop) in ["border-top-left-radius", "border-top-right-radius", "border-bottom-right-radius", "border-bottom-left-radius"]
        .iter()
        .enumerate()
    {
        let mut want = [0.0; 4];
        want[i] = 10.0;
        assert_eq!(styled(&[(prop, "calc(5px + 5px)")]).paint.radius, Some(want), "{prop}: calc(5px + 5px)");
    }
    assert_eq!(radius("1px 2px 3px 4px 5px"), None, "five radii stay invalid");
}

#[test]
fn radius_slash_calc_both_sides() {
    assert_eq!(
        radius("calc(4px + 4px) calc(20px / 2) / calc(1px + 1px)"),
        Some([8.0, 10.0, 8.0, 10.0]),
        "the horizontal radii before the top-level slash; the division inside calc() is not the separator"
    );
    assert_eq!(radius("calc(30px / 3)/calc(8px / 2)"), Some([10.0; 4]), "a calc division on both sides, no spaces round the slash");
    assert_eq!(radius("50%/10%"), Some([-0.5; 4]), "a percentage radius keeps its negative-fraction form");
    assert_eq!(split_top_level_slash("calc(20px / 2) 4px / 2px"), ("calc(20px / 2) 4px ", Some(" 2px")));
    assert_eq!(split_top_level_slash("min(4px, 2px)"), ("min(4px, 2px)", None));
}

#[test]
fn radius_min_max_clamp() {
    assert_eq!(radius("min(4px, 10px)"), Some([4.0; 4]));
    assert_eq!(radius("clamp(2px, 6px, 8px)"), Some([6.0; 4]));
    assert_eq!(radius("max(1px, 3px) 2px"), Some([3.0, 2.0, 3.0, 2.0]));
}

#[test]
fn shorthand_function_values() {
    let g = styled(&[("gap", "calc(2px + 3px) 4px")]);
    assert_eq!((g.row_gap, g.column_gap), (Some(LengthPercentage::length(5.0)), Some(LengthPercentage::length(4.0))), "gap");

    let sp = styled(&[("scroll-padding", "calc(1px + 1px) 0")]);
    assert_eq!(sp.paint.scroll_padding, Some([2.0, 0.0, 2.0, 0.0]), "scroll-padding");

    let sm = styled(&[("scroll-margin", "calc(3px + 3px)")]);
    assert_eq!(sm.paint.scroll_margin, Some([6.0; 4]), "scroll-margin");

    let smb = styled(&[("scroll-margin-block", "calc(1px + 2px) 0")]);
    assert_eq!(smb.paint.scroll_margin, Some([3.0, 0.0, 0.0, 0.0]), "scroll-margin-block: start = top, end = bottom");

    let c = styled(&[("columns", "calc(100px + 20px) 3")]);
    assert_eq!((c.paint.col_width, c.paint.col_count), (Some(Some(120.0)), Some(Some(3))), "columns");

    let b = styled(&[("background", "url(x.png) rgb(0 0 255) no-repeat")]);
    assert_eq!(b.paint.background, Some((0, 0, 255)), "background: a space-separated colour function beside an image");

    assert_eq!(parse_flex_shorthand("1 1 calc(10px + 20px)", &ParseCx::default()), Some((1.0, 1.0, Dimension::length(30.0))), "flex");
}

// ---- AETHERBORDERRADIUSELLIPTICALPAINT (LEDGER SR1195): the vertical radii reach PaintStyle.radius_v (named tail block) ----
fn radius_v(value: &str) -> Option<[f32; 4]> {
    styled(&[("border-radius", value)]).paint.radius_v
}

#[test]
fn radius_elliptical_slash_parse() {
    assert_eq!((radius("50px / 10px"), radius_v("50px / 10px")), (Some([50.0; 4]), Some([10.0; 4])), "h and v lists");
    assert_eq!(radius_v("1px 2px / 3px"), Some([3.0; 4]), "the vertical list expands on its own");
    assert_eq!(radius_v("1px / 3px 4px 5px"), Some([3.0, 4.0, 5.0, 4.0]), "three vertical radii: TL, TR+BL, BR");
    assert_eq!((radius("10px / 10px"), radius_v("10px / 10px")), (Some([10.0; 4]), None), "equal px radii are the circular road");
    assert_eq!(radius_v("10px"), None, "no slash, px: circular");
}

#[test]
fn radius_elliptical_percent_kept() {
    assert_eq!((radius("50%"), radius_v("50%")), (Some([-0.5; 4]), Some([-0.5; 4])), "a % rides the per-axis road (h of width, v of height)");
    assert_eq!(radius_v("50% / 10px"), Some([10.0; 4]));
}

#[test]
fn radius_elliptical_lone_corner() {
    let s = styled(&[("border-top-left-radius", "10px 20px")]);
    assert_eq!((s.paint.radius, s.paint.radius_v), (Some([10.0, 0.0, 0.0, 0.0]), Some([20.0, 0.0, 0.0, 0.0])));
    let s = styled(&[("border-radius", "50px / 10px"), ("border-bottom-right-radius", "4px")]);
    assert_eq!((s.paint.radius, s.paint.radius_v), (Some([50.0, 50.0, 4.0, 50.0]), Some([10.0, 10.0, 4.0, 10.0])), "a one-value corner is circular, the rest keep theirs");
    assert_eq!(styled(&[("border-top-left-radius", "7px 7px")]).paint.radius_v, None, "an equal pair is circular");
}

#[test]
fn radius_elliptical_invalid_slash() {
    assert_eq!((radius("10px / foo"), radius_v("10px / foo")), (None, None), "an invalid vertical list drops the declaration");
    assert_eq!(radius("10px / 1px 2px 3px 4px 5px"), None, "five vertical radii are invalid");
}

/// Seat condition (MEASURE SR1195): `merge_paint` carries radius_v exactly where it carries radius, so a later circular
/// declaration CLEARS an earlier elliptical one instead of leaving a stale vertical array.
#[test]
fn radius_elliptical_merge_clears_stale() {
    let mut dst = styled(&[("border-radius", "50px / 10px")]).paint;
    let later = styled(&[("border-radius", "10px")]).paint;
    layout_core::css::merge_paint(&mut dst, &later);
    assert_eq!((dst.radius, dst.radius_v), (Some([10.0; 4]), None), "the circular declaration wins both arrays");
    let other = styled(&[("color", "red")]).paint;
    let mut e = styled(&[("border-radius", "50px / 10px")]).paint;
    layout_core::css::merge_paint(&mut e, &other);
    assert_eq!(e.radius_v, Some([10.0; 4]), "a declaration without border-radius leaves both arrays alone");
}

// ---- KERNELRADIUSTWIN (LEDGER SR9679): the shared box painter both rings call (named tail block) ----

/// `fmath::sqrt` is std's `f32::sqrt` bit for bit over a strided sweep of every positive finite f32 (the host's pixels
/// do not move when its painter moves into this no_std crate), plus the specials.
#[test]
fn kernel_radius_twin_sqrt_is_std() {
    let mut b: u32 = 1;
    while b < 0x7f80_0000 {
        let x = f32::from_bits(b);
        assert_eq!(layout_core::fmath::sqrt(x).to_bits(), x.sqrt().to_bits(), "sqrt({x:e}) bits {b:#x}");
        b += 997;
    }
    for x in [0.0f32, -0.0, 1.0, 2.0, 4.0, f32::MAX, f32::MIN_POSITIVE, f32::INFINITY] {
        assert_eq!(layout_core::fmath::sqrt(x).to_bits(), x.sqrt().to_bits(), "sqrt({x:e})");
    }
    assert!(layout_core::fmath::sqrt(-1.0).is_nan() && layout_core::fmath::sqrt(f32::NAN).is_nan());
}

/// The kernel gate's box (x86-aether.spec `:: AETHER: radius`): `border-radius: 40px / 10px` cascaded, a 120x80 black
/// box painted by `boxpaint::paint` on a 160x100 canvas with the ring's rule (a pixel is covered when its alpha rounds to
/// at least 1/255): row 0's first covered x, column 0's first covered y and the covered count. Circular 40px and
/// the square box give different triples, so the witness tells the three roads apart.
#[test]
fn kernel_radius_twin_witness_box() {
    let p = styled(&[("border-radius", "40px / 10px")]).paint;
    assert_eq!((p.radius, p.radius_v), (Some([40.0; 4]), Some([10.0; 4])));
    let measure = |r: [f32; 4], rv: Option<[f32; 4]>| {
        let mut cov = vec![false; 160 * 100];
        layout_core::boxpaint::paint(0.0, 0.0, 120.0, 80.0, (r, rv), [None; 4], Some((0, 0, 0)), 160, 100, &mut |x, y, _, a| {
            if (a * 255.0).round() >= 1.0 {
                cov[(y * 160 + x) as usize] = true;
            }
        });
        let row0 = (0..160).find(|&x| cov[x]).unwrap_or(999);
        let col0 = (0..100).find(|&y| cov[y * 160]).unwrap_or(999);
        (row0, col0, cov.iter().filter(|&&c| c).count())
    };
    assert_eq!(measure(p.radius.unwrap(), p.radius_v), (23, 8, 9324), "elliptical 40px / 10px");
    assert_eq!(measure([40.0; 4], None), (31, 31, 8340), "circular 40px");
    assert_eq!(measure([0.0; 4], None), (0, 0, 9600), "square");
}
