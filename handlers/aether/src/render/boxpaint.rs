//! Box decoration painting with rounded corners and border styles
//! (css-backgrounds-3 §4 border-style, §5 border-radius).
//!
//! The box is a rounded rectangle (per-corner circular radii, reduced
//! proportionally when adjacent radii overflow a side, §5.5). Coverage is
//! the signed distance to that shape, so corners are anti-aliased. The
//! background fills the border box (`background-clip: border-box`); the
//! border is the outer shape minus the padding-edge shape, whose radii
//! are the outer radii less the adjoining border widths (§5.2). Each
//! border pixel belongs to the side whose width-normalised distance is
//! smallest (the corner joins split on the diagonal through the widths).
//! dashed: dashes of 2w with gaps of w; dotted: w-square dots every 2w;
//! double: two strokes of w/3 with a w/3 gap — Chromium's pattern sizes.

// KERNELRADIUSTWIN (LEDGER SR9679): the painter lives in layout_core (one shape for the host and APPS/AETHER.ELF).
pub(crate) use layout_core::boxpaint::{inner_xy, paint, sdf, sdf_xy, used_radii, used_radii_xy, Radii, Side};
#[cfg(test)]
use layout_core::boxpaint::style_on;

#[cfg(test)]
mod tests {
    use super::*;

    /// §5.5: radii that overflow a side scale down together; % radii
    /// resolve against the box.
    #[test]
    fn used_radii_kat() {
        assert_eq!(used_radii([10.0; 4], 100.0, 50.0), [10.0; 4]);
        assert_eq!(used_radii([50.0; 4], 100.0, 50.0), [25.0; 4]);
        assert_eq!(used_radii([-0.5; 4], 40.0, 40.0), [20.0; 4]);
    }

    /// Chromium's mark distribution: a side starts and ends on a mark.
    #[test]
    fn dash_and_dot_fit_kat() {
        // 3px dotted over a 48px side, as Chromium paints 14-boxes' left side:
        // marks 0-3, 7-9, 13-15 ... 37-39, gap 40-43, mark 44-47.
        let on: Vec<bool> = (0..48).map(|a| style_on(2, 3.0, a as f32 + 0.5, 1.0, 48.0)).collect();
        let marks: Vec<usize> = (0..48).filter(|&a| on[a]).collect();
        assert_eq!(&marks[..7], &[0, 1, 2, 3, 7, 8, 9]);
        assert!(on[37] && on[39] && !on[40] && !on[43] && on[44] && on[47]);
        // 3px dashed: dash 6, gap 3.
        assert!(style_on(1, 3.0, 5.5, 1.0, 744.0));
        assert!(!style_on(1, 3.0, 7.0, 1.0, 744.0));
        // double 6px: two 2px strokes.
        assert!(style_on(3, 6.0, 0.0, 1.0, 10.0) && !style_on(3, 6.0, 0.0, 3.0, 10.0) && style_on(3, 6.0, 0.0, 5.0, 10.0));
    }

    /// The painted ring: corner pixel outside a 10px radius is untouched,
    /// the straight edge is the border colour, the inside the background.
    #[test]
    fn rounded_ring_paint_kat() {
        let mut px = std::collections::HashMap::new();
        let side = Some((2.0, (255, 0, 0), 0, 1.0));
        paint(0.0, 0.0, 40.0, 40.0, [10.0; 4], [side; 4], Some((0, 0, 255)), 40, 40, &mut |x, y, c, a| {
            px.insert((x, y), (c, a));
        });
        assert!(!px.contains_key(&(0, 0)), "corner outside the radius");
        assert_eq!(px[&(20, 0)], ((255, 0, 0), 1.0), "top edge stroke");
        assert_eq!(px[&(20, 20)], ((0, 0, 255), 1.0), "background inside");
    }
}
