// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, "CAD viewing, editing, and CAM/Slicing"), seam shared-core — a printed part held against its body (MAKE-PRINT,
//! LEDGER SR1961): what would start in the air, and whether the plastic laid is the plastic the body holds. The slicing is
//! [`crate::slice`]'s.
//!
//! IN THE AIR. A layer may stand out past the one below it by as much as a wall leaning `overhang` degrees from upright would, over the
//! layer's height. What stands out further hangs. Its area is measured along lines half a bead apart, both ways; a layer that hangs over more than
//! `air` is refused, the first from the bed up. Both figures are the caller's. Supports are not made, and a bridge is not told from
//! anything else that hangs.
//!
//! THE PLASTIC. Read back from the program: at each height, the filament fed while the nozzle moves, by its cross-section. Held against
//! the body's own section there: its walls full and the inside filled to `density`, or full in the bottom and top layers. More than
//! [`SHARE`] away, in any layer or in all together, is refused, as is a bead whose middle lies outside the body's section.

use alloc::{string::String, vec::Vec};
use core::f64::consts::PI;
use libm::{ceil, fabs, tan};

use crate::geom::{Length, Tol, Vec2, Vec3, Xy, signed_area2};
use crate::program::{Move, Program};
use crate::slice::{Layer, SliceParams, layers_inside};
use crate::validate::Refusal;
use crate::verify::{Forecast, Limits};

/// How far the plastic laid may be from what the body holds, as a share, in one layer and in all.
pub const SHARE: f64 = 0.05;

/// The figures a printed part is held to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Print {
    pub params: SliceParams,
    /// How far from upright a wall may lean, degrees.
    pub overhang: f64,
    /// How much of a layer may hang, units squared.
    pub air: f64,
}

type Span = (f64, f64);

/// Where the line y = `y` runs inside the loops (even-odd).
fn spans(loops: &[&[Vec2]], y: f64) -> Vec<Span> {
    let mut x: Vec<f64> = Vec::new();
    for l in loops {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            if (a.y <= y) != (b.y <= y) {
                x.push(a.x + (y - a.y) * (b.x - a.x) / (b.y - a.y));
            }
        }
    }
    x.sort_unstable_by(f64::total_cmp);
    x.chunks_exact(2).map(|w| (w[0], w[1])).collect()
}

/// What of `a` is not in `b`, both in order.
fn less(a: &[Span], b: &[Span]) -> Vec<Span> {
    let mut out = Vec::new();
    for &(lo, hi) in a {
        let mut at = lo;
        for &(p, q) in b.iter().filter(|s| s.1 > lo && s.0 < hi) {
            if p > at {
                out.push((at, p));
            }
            at = at.max(q);
        }
        if hi > at {
            out.push((at, hi));
        }
    }
    out
}

fn loops(l: &Layer) -> Vec<&[Vec2]> {
    l.islands.iter().flat_map(|i| core::iter::once(&i.outer).chain(&i.holes)).map(|v| v.as_slice()).collect()
}

fn area(l: &[&[Vec2]]) -> f64 {
    // Outers run one way and holes the other.
    fabs(l.iter().map(|l| signed_area2(l)).sum::<f64>())
}

/// How far `q` is from the loops' nearest side, not looked for past `most`.
fn off(loops: &[&[Vec2]], q: Vec2, most: f64) -> f64 {
    let mut d = most;
    for l in loops {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            if a.x.min(b.x) - q.x > d || q.x - a.x.max(b.x) > d || a.y.min(b.y) - q.y > d || q.y - a.y.max(b.y) > d {
                continue;
            }
            let e = b - a;
            let t = if e.dot(e) > 0.0 { ((q - a).dot(e) / e.dot(e)).clamp(0.0, 1.0) } else { 0.0 };
            d = d.min((q - (a + e * t)).length());
        }
    }
    d
}

/// How much of the line y = `y` between `p` and `q` is further than `d` from the loops. A distance changes by no more than one goes
/// along: a stretch whose middle is that much clear is all of it so, and any other is halved, down to a thousandth of `d`.
fn clear(loops: &[&[Vec2]], y: f64, p: f64, q: f64, d: f64) -> f64 {
    let (m, r) = (0.5 * (p + q), 0.5 * (q - p));
    let f = off(loops, Vec2::new(m, y), d + r + 1e-9) - d;
    if f >= r {
        2.0 * r
    } else if f <= -r {
        0.0
    } else if r < 1e-3 * d {
        r + f
    } else {
        clear(loops, y, p, m, d) + clear(loops, y, m, q, d)
    }
}

/// How much of `up` hangs over `down`, `d` allowed all round, by lines along x.
fn along(a: &[&[Vec2]], b: &[&[Vec2]], d: f64, pitch: f64) -> f64 {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for q in a.iter().flat_map(|l| l.iter()) {
        (lo, hi) = (lo.min(q.y), hi.max(q.y));
    }
    if !(hi > lo) {
        return 0.0;
    }
    let n = ceil((hi - lo) / pitch).max(1.0);
    let row = (hi - lo) / n;
    (0..n as usize).map(|i| lo + (i as f64 + 0.5) * row).map(|y| less(&spans(a, y), &spans(b, y)).iter().map(|s| clear(b, y, s.0, s.1, d)).sum::<f64>() * row).sum()
}

/// The same by lines along x and along y, whichever finds more: a strip narrower than the lines stand apart is measured by those across it.
fn over(up: &Layer, down: &Layer, d: f64, pitch: f64) -> f64 {
    let (a, b) = (loops(up), loops(down));
    let turned = |l: &[&[Vec2]]| l.iter().map(|l| l.iter().map(|q| Vec2::new(q.y, q.x)).collect()).collect::<Vec<Vec<Vec2>>>();
    let (ta, tb) = (turned(&a), turned(&b));
    let (ta, tb): (Vec<&[Vec2]>, Vec<&[Vec2]>) = (ta.iter().map(|l| l.as_slice()).collect(), tb.iter().map(|l| l.as_slice()).collect());
    along(&a, &b, d, pitch).max(along(&ta, &tb, d, pitch))
}

/// The first layer that hangs over more than `air`: refused with its height, how much of it hangs and how large it is.
pub fn standing(ls: &[Layer], p: &Print) -> Result<(), Refusal> {
    if !(p.overhang >= 0.0 && p.overhang < 90.0) {
        return Err(Refusal::SliceInvalid { what: "overhang outside [0, 90)" });
    }
    if !(p.air >= 0.0 && p.air.is_finite()) {
        return Err(Refusal::SliceInvalid { what: "air negative" });
    }
    for w in ls.windows(2) {
        let hangs = over(&w[1], &w[0], w[1].height * tan(p.overhang.to_radians()) + 1e-6, 0.5 * p.params.width);
        if hangs > p.air {
            return Err(Refusal::Hangs { z: w[1].z - w[1].height, area: hangs, of: area(&loops(&w[1])) });
        }
    }
    Ok(())
}

/// The plastic each of the body's layers holds as it is to be printed.
fn holds(ls: &[Layer], within: &[f64], p: &SliceParams) -> Vec<f64> {
    let n = ls.len();
    ls.iter().zip(within).map(|(l, within)| {
        let whole = area(&loops(l));
        let solid = l.index < p.bottom_layers as usize || l.index + p.top_layers as usize >= n;
        let inside: f64 = if solid { 0.0 } else { *within };
        (whole - (1.0 - p.density) * inside) * l.height
    }).collect()
}

pub(crate) struct Held {
    pub laid: f64,
}

pub(crate) fn frame(p: &Program, print: &Print, part: &[[Vec3; 3]], limits: &Limits) -> Result<Forecast, Refusal> {
    let z = part.iter().flatten().map(|v| v.z).fold((f64::INFINITY, f64::NEG_INFINITY), |a, z| (a.0.min(z), a.1.max(z)));
    let n = ((z.1 - z.0) / print.params.layer_h).max(0.0) as u64 + 1;
    if p.moves.len() as u64 > limits.max_cells {
        return Err(Refusal::CheckTooLarge { needs: p.moves.len() as u64, max: limits.max_cells });
    }
    Ok(Forecast { cell: 0.5 * print.params.width, nodes: p.moves.len() as u64, work: n * part.len() as u64 + 200 * p.moves.len() as u64 })
}

/// The program's plastic held against the body, layer by layer.
pub(crate) fn hold(p: &Program, print: &Print, part: &[[Vec3; 3]], tol: Tol, watch: &mut dyn FnMut(f64) -> bool) -> Result<Held, Refusal> {
    let (ls, within) = layers_inside(part, &print.params, tol)?;
    standing(&ls, print)?;
    if !watch(0.4) {
        return Err(Refusal::Stopped);
    }
    let want = holds(&ls, &within, &print.params);
    let (first, step) = (ls[0].z, print.params.layer_h);
    let mut laid = alloc::vec![0.0f64; ls.len()];
    let bore = PI * 0.25 * print.params.filament * print.params.filament;
    let (mut from, mut e) = (None::<Vec3>, 0.0f64);
    let slack = 0.1 * print.params.width + tol.lin;
    let mut at_layer: Option<(usize, Vec<&[Vec2]>)> = None;
    for (i, mv) in p.moves.iter().enumerate() {
        if i % 4096 == 0 && !watch(0.4 + 0.6 * i as f64 / p.moves.len() as f64) {
            return Err(Refusal::Stopped);
        }
        match mv {
            Move::Rapid { to } => from = Some(*to),
            Move::SetE { e: v } => e = *v,
            Move::Home => from = None,
            Move::Extrude { to, e: v, .. } => {
                let fed = *v - e;
                e = *v;
                let Some(a) = from.replace(*to) else { continue };
                if (*to - a).length() <= tol.lin {
                    continue;
                }
                let k = libm::round((to.z - first) / step).max(0.0) as usize;
                let Some(l) = ls.get(k).filter(|l| fabs(l.z - to.z) <= 10.0 * tol.lin && fabs(a.z - to.z) <= tol.lin) else {
                    return Err(Refusal::PlasticOutside { at: i, z: to.z });
                };
                laid[k] += fed * bore;
                if at_layer.as_ref().is_none_or(|l| l.0 != k) {
                    at_layer = Some((k, loops(l)));
                }
                let sec = at_layer.as_ref().map_or(&[][..], |l| &l.1);
                for t in [0.0, 0.5, 1.0] {
                    let q = (a + (*to - a) * t).xy();
                    if spans(sec, q.y).iter().all(|s| q.x < s.0 || q.x > s.1) && off(sec, q, 2.0 * slack) > slack {
                        return Err(Refusal::PlasticOutside { at: i, z: to.z });
                    }
                }
            }
            Move::Linear { .. } | Move::Arc { .. } | Move::Lathe => return Err(Refusal::NotCheckable { what: "a move that cuts nothing" }),
            _ => {}
        }
    }
    let bottom = first - print.params.first_layer;
    for (k, (a, b)) in laid.iter().zip(&want).enumerate() {
        if fabs(a - b) > SHARE * b {
            let l = &ls[k];
            return Err(Refusal::PlasticOff { z: l.z - l.height - bottom, laid: *a, holds: *b });
        }
    }
    Ok(Held { laid: laid.iter().sum() })
}

pub(crate) fn unchecked(print: &Print) -> Vec<String> {
    let mm = |v: f64| crate::gcode::said(v);
    alloc::vec![
        alloc::format!("each layer's plastic is within {} percent of what the body holds there and every bead's middle is inside the body; how evenly it lies within a layer is not checked", mm(100.0 * SHARE)),
        alloc::format!("a wall may lean {} degrees and {} mm2 of a layer may hang, as the document says; whether this plastic holds up there is not checked", mm(print.overhang), mm(print.air)),
        String::from("whether the first layer sticks, whether the part warps or shrinks, and whether the heat and the speed suit the plastic are not checked"),
        String::from("the nozzle's own height and level over the bed are for the person at the printer to set"),
    ]
}
