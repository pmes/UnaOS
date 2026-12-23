//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core's tapered extrude (EXTRUDE-TAPER, LEDGER SR1628): a profile swept
//! along its normal while every wall leans by one angle, the draft of a moulded part or the taper of a handle.
//!
//! At a height z every segment has moved into the material (its left) by z tan(taper): a positive taper narrows the outline and
//! widens its holes toward the far end, a negative one the other way. So a line sweeps a leaning plane, an arc a cone about its
//! own axis (radius r - turn z tan, turn +1 where the material is inside the arc), a corner of two lines the straight edge
//! where their planes meet, and a tangent joint a straight ruling of both. Nothing is approximated, and
//!
//!   V = h A - tan P h^2 / 2 + tan^2 q h^3 / 3,
//!
//! A and P the profile's area and whole perimeter, q the sum over the loops of tan(turn / 2) at each corner and sweep / 2 of
//! each arc, both signed with the material on the left (tests/taper.rs).
//!
//! WHERE IT CLOSES. The offset outline is the profile's as long as no two parts of it have met. Each part moves at a constant
//! speed, so each meeting is the root of a linear or quadratic equation in the offset: a line shrinks to nothing, an arc's
//! radius does, a corner reaches a line or an arc, an arc touches a line or another arc. The least of them all is where the
//! taper closes, exactly, and a taper that reaches it is refused with that depth ([`Refusal::TaperCloses`]).
//!
//! Refused by sentence: a corner between a line and an arc that are not tangent ([`TAPER_CORNER`]: a leaning plane meets a cone
//! in a conic); a direction off the sketch's normal ([`TAPER_OBLIQUE`]); an angle of 90 degrees or more ([`TAPER_ANGLE`]).

use crate::Refusal;
use crate::build::{NO_OVAL, Seg2, check_loops, extrude_loops, loops_of};
use crate::curve::Frame;
use crate::topo::Brep;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_2, TAU};
use geom_core::{Arc2, Tol, Vec2, Vec3};
use sketch_core::Profile;

pub const TAPER_CORNER: &str = "a taper needs an outline whose arcs run smoothly into their neighbours: a line and an arc that meet \
                                at a corner would leave a curved edge that is not built; make them tangent, or round the corner";
pub const TAPER_OBLIQUE: &str = "a tapered extrude runs square to its sketch; make dir= the sketch's normal";
pub const TAPER_ANGLE: &str = "the taper must be more than -90 and less than 90 degrees (1 to 3 is usual for a moulded part)";

/// Extrude `profile` along `dir` (the sketch's normal, either way) by `length`, every wall leaning into the material by `taper`
/// radians (negative: away from it). A taper of zero is [`crate::extrude`].
pub fn extrude_tapered(profile: &Profile, frame: &Frame, dir: Vec3, length: f64, taper: f64, tol: Tol) -> Result<Brep, Refusal> {
    let (loops, srcs) = loops_of(profile);
    check_loops(&loops, tol)?;
    if !(libm::fabs(taper) < FRAC_PI_2 - tol.ang) {
        return Err(Refusal::Unsupported(TAPER_ANGLE));
    }
    let lean = if taper == 0.0 { None } else { Some(libm::tan(taper)) };
    if lean.is_some() && dir.normalize()?.cross(frame.z).mag() > tol.ang {
        return Err(Refusal::Unsupported(TAPER_OBLIQUE));
    }
    extrude_loops(&loops, Some(&srcs), frame, dir, length, lean, tol)
}

fn left(d: Vec2) -> Vec2 {
    Vec2::new(-d.y, d.x)
}

fn at_angle(a: f64) -> Vec2 {
    Vec2::new(libm::cos(a), libm::sin(a))
}

/// +1 where the material (the left) is on the arc's inside.
fn turn(k: &Arc2) -> f64 {
    if k.sweep > 0.0 { 1.0 } else { -1.0 }
}

const MEET: &str = "two walls meet";

/// The unit directions of a segment at its start and end.
fn heads(s: &Seg2) -> Result<(Vec2, Vec2), Refusal> {
    Ok(match s {
        Seg2::Line(a, b) => {
            let d = (*b - *a).normalize()?;
            (d, d)
        }
        Seg2::Arc(k) => (left(at_angle(k.start)) * turn(k), left(at_angle(k.start + k.sweep)) * turn(k)),
        Seg2::Oval(_) | Seg2::Conic(_) | Seg2::Ring(_) => return Err(NO_OVAL),
    })
}

/// What moves: a joint (its place and its speed per unit of offset) and the segment that starts there.
struct Part {
    p: Vec2,
    w: Vec2,
    s: Seg2,
    /// The loop, and the segment's place in it.
    at: (usize, usize),
}

/// The loops offset into the material by `by` (negative: away), or how far they can go: `Err(TaperCloses)` with `depth` in the
/// units of `by` over `per` (the tangent), and the largest angle that stays open over `length`.
pub(crate) fn offset(loops: &[Vec<Seg2>], by: f64, per: f64, length: f64, tol: Tol) -> Result<Vec<Vec<Seg2>>, Refusal> {
    let mut parts: Vec<Vec<Part>> = Vec::new();
    for (li, l) in loops.iter().enumerate() {
        let n = l.len();
        let mut row = Vec::new();
        for j in 0..n {
            let (before, after) = (heads(&l[(j + n - 1) % n])?.1, heads(&l[j])?.0);
            let (n1, n2) = (left(before), left(after));
            let w = if before.cross(after).abs() <= tol.ang && before.dot(after) > 0.0 {
                n2
            } else if matches!((&l[(j + n - 1) % n], &l[j]), (Seg2::Line(..), Seg2::Line(..))) {
                // The point of both offset lines: n1 . w = n2 . w = 1.
                let d = 1.0 + n1.dot(n2);
                if d <= tol.ang {
                    return Err(Refusal::BadParam("an outline that turns straight back on itself"));
                }
                (n1 + n2) * (1.0 / d)
            } else {
                return Err(Refusal::Unsupported(TAPER_CORNER));
            };
            row.push(Part { p: l[j].start(), w, s: l[j], at: (li, j) });
        }
        parts.push(row);
    }
    let (closes, what) = first_meeting(&parts, by.signum(), tol);
    if closes <= by.abs() + tol.lin {
        return Err(Refusal::TaperCloses { what, depth: closes / libm::fabs(per), max: libm::atan(closes / length) });
    }
    Ok(parts
        .iter()
        .map(|row| {
            (0..row.len())
                .map(|j| {
                    let (a, b) = (&row[j], &row[(j + 1) % row.len()]);
                    match a.s {
                        Seg2::Line(..) => Seg2::Line(a.p + a.w * by, b.p + b.w * by),
                        Seg2::Arc(k) => Seg2::Arc(Arc2 { radius: k.radius - turn(&k) * by, ..k }),
                        s => s, // an ellipse: `heads` refused it
                    }
                })
                .collect()
        })
        .collect())
}

/// The least offset (a length, in the sense `sign`) at which two parts of the outline that are not neighbours meet, or a segment
/// is used up (module doc), and which of the two (within Tol of each other, the one used up); infinite when none does.
fn first_meeting(parts: &[Vec<Part>], sign: f64, tol: Tol) -> (f64, &'static str) {
    let all: Vec<&Part> = parts.iter().flatten().collect();
    let end = |a: &Part| -> &Part {
        let row = &parts[a.at.0];
        &row[(a.at.1 + 1) % row.len()]
    };
    // A segment and a joint, or two segments, that share a joint always touch there.
    let joins = |j: &Part, s: &Part| j.at == s.at || core::ptr::eq(j, end(s));
    let mut best = (f64::INFINITY, "");
    let mut take_as = |what: &'static str, d: f64, here: bool| {
        let d = d * sign;
        let sooner = d < best.0 - tol.lin || (d <= best.0 + tol.lin && best.1 == MEET && what != MEET);
        if here && d > tol.lin && sooner {
            best = (d, what);
        }
    };
    let swept = |k: &Arc2, v: Vec2| -> bool {
        let rel = libm::fmod((libm::atan2(v.y, v.x) - k.start) * turn(k), TAU);
        let rel = if rel < 0.0 { rel + TAU } else { rel };
        let (s, e) = (libm::fabs(k.sweep), tol.lin / k.radius);
        rel <= s + e || rel >= TAU - e
    };
    // Whether the foot of `q` lies on the line part at offset d.
    let on_line = |s: &Part, q: Vec2, d: f64| -> bool {
        let (Seg2::Line(a, b), e) = (s.s, end(s)) else { return false };
        let t = (b - a) * (1.0 / (b - a).mag());
        let (x0, x1) = ((s.p + s.w * d).dot(t), (e.p + e.w * d).dot(t));
        let x = q.dot(t);
        x >= x0 - tol.lin && x <= x1 + tol.lin
    };
    for s in &all {
        match s.s {
            Seg2::Line(a, b) => {
                let (len, e) = ((b - a).mag(), end(s));
                let t = (b - a) * (1.0 / len);
                let grow = (e.w - s.w).dot(t);
                take_as("a wall shrinks to nothing", -len / grow, grow != 0.0);
                let (n, c) = (left(t), left(t).dot(a));
                for j in all.iter().filter(|j| !joins(j, s)) {
                    let den = n.dot(j.w) - 1.0;
                    let d = (c - n.dot(j.p)) / den;
                    take_as(MEET, d, den != 0.0 && on_line(s, j.p + j.w * d, d));
                }
                for o in all.iter().filter(|o| !joins(o, s) && !joins(s, o)) {
                    let Seg2::Arc(k) = o.s else { continue };
                    for side in [1.0, -1.0] {
                        // The centre stays side x radius from the moving line.
                        let den = 1.0 - side * turn(&k);
                        let d = (n.dot(k.centre) - c - side * k.radius) / den;
                        take_as(MEET, d, den != 0.0 && on_line(s, k.centre, d) && swept(&k, n * -side));
                    }
                }
            }
            Seg2::Arc(k) => {
                take_as("a rounded wall shrinks to nothing", k.radius * turn(&k), true);
                for j in all.iter().filter(|j| !joins(j, s)) {
                    // |p + d w - centre| = r - turn d.
                    let v = j.p - k.centre;
                    let (a, b, c) = (j.w.dot(j.w) - 1.0, v.dot(j.w) + turn(&k) * k.radius, v.dot(v) - k.radius * k.radius);
                    let roots = if a.abs() <= tol.ang {
                        [-c / (2.0 * b), f64::NAN]
                    } else {
                        let q = libm::sqrt(b * b - a * c);
                        [(-b - q) / a, (-b + q) / a]
                    };
                    for d in roots {
                        take_as(MEET, d, k.radius - turn(&k) * d >= 0.0 && swept(&k, v + j.w * d));
                    }
                }
                for o in all.iter().filter(|o| !joins(o, s) && !joins(s, o)) {
                    let Seg2::Arc(g) = o.s else { continue };
                    let gap = g.centre - k.centre;
                    let far = gap.mag();
                    if far <= tol.lin {
                        // About one centre the two meet all along, where they face each other.
                        let den = turn(&k) - turn(&g);
                        let there = swept(&g, k_mid(&k)) || swept(&k, k_mid(&g));
                        take_as(MEET, (k.radius - g.radius) / den, den != 0.0 && there);
                        continue;
                    }
                    // radii r1 - t1 d, r2 - t2 d: apart (r1 + r2 = far) or one inside the other (r1 - r2 = +- far).
                    for (sg, reach) in [(1.0, far), (-1.0, far), (-1.0, -far)] {
                        let den = turn(&k) + sg * turn(&g);
                        let d = (k.radius + sg * g.radius - reach) / den;
                        let from_k = gap * if reach < 0.0 { -1.0 } else { 1.0 };
                        take_as(MEET, d, den != 0.0 && swept(&k, from_k) && swept(&g, from_k * -sg));
                    }
                }
            }
            Seg2::Oval(_) | Seg2::Conic(_) | Seg2::Ring(_) => {}
        }
    }
    best
}

fn k_mid(k: &Arc2) -> Vec2 {
    at_angle(k.start + k.sweep * 0.5)
}
