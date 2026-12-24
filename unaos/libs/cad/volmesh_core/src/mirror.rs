//! CHARTER: Vug (CODEX §2, 3D) — shared-core: volmesh_core's MIRRORED ROW along a sharp edge (CROSS-SHARP, LEDGER SR1713).
//!
//! Where two faces meet under about 70 degrees each face's first row of nodes stands near the other's triangles, and general.rs's
//! protection check asks both for smaller ones there. A smaller size does not help: the check reads angles, not lengths, so each
//! round drew new triangles with the same chance of failing somewhere along the edge (the round's own words, "it never settled").
//!
//! What it needs is that the two faces' first rows answer each other. Let the edge's piece from a to b have the node p in one face
//! and p' in the other, both `ROW_HEIGHT` of the piece off its middle. The ball through a, b and p has its centre in the first face,
//! x off the edge; p' stands as high as p, turned by the angle A between the faces, so its square distance from that centre is p's
//! own plus 2 x d (1 - cos A), d the row's height: outside for every A over 0. The balls of the triangles between two nodes of the
//! row clear the other face's row by the same term. Mirrored, the first row is safe at any angle the shapes themselves take;
//! unmirrored, at 90 degrees and over.
//!
//! So one point per piece of such an edge is given to BOTH faces' meshes before they are refined, or to neither: not where it would
//! lie in the circle over any boundary piece (it would split it), nor nearer than `ROW_APART` of the piece to a node or another
//! such point. Refinement then goes on as always. The edge's chain is one, so the two rows are the same, turned.

use crate::MIRROR_BELOW_DEG;
use crate::profile::Pieces;
use crate::surface::{FaceDom, pieces};
use alloc::vec;
use alloc::vec::Vec;
use geom_core::Vec2;

/// The row's height over its piece's length. CHOSEN with [`ROW_APART`] from seven settings on 188 meshes (evidence sr1713.md): 252
/// rounds in all, at most 4; 0.866, the equilateral, 292 and 7; two rows 394 and 13.
const ROW_HEIGHT: f64 = 0.75;
/// The least distance of a row's point from any node of its face, over its piece's length.
const ROW_APART: f64 = 0.5;
/// Under this angle (degrees) a seam's nodes are mirrored too: the limit before SR1715, so that no part meshed before it changes.
const SEAMS_BELOW_DEG: f64 = 60.0 - 1e-6;
/// How many of a seam's nodes, from the edge.
const SEAM_NODES: usize = 2;

/// Per edge, whether its faces get the row: the least angle of two of them (`None` where the edge has not two) under [`MIRROR_BELOW_DEG`]. MESH-SLOPE
/// (LEDGER SR1849): at the edge of a face two glued bodies share, all three, for the row answers itself turned by any angle.
pub(crate) fn asked(degrees: &[Option<f64>]) -> Vec<bool> {
    degrees.iter().map(|d| d.is_some_and(|d| d < MIRROR_BELOW_DEG)).collect()
}

/// Per edge, whether the seams that end on it are mirrored too (`seams`): its angle under [`SEAMS_BELOW_DEG`].
pub(crate) fn seamed(degrees: &[Option<f64>]) -> Vec<bool> {
    degrees.iter().map(|d| d.is_some_and(|d| d < SEAMS_BELOW_DEG)).collect()
}

/// SHARP-40 (LEDGER SR1715): a round face's own SEAM (an edge it runs twice) ends on the edge, and its nodes stand in that face near the edge with no
/// answer in the other: MEASURED on holes 0.62 to 0.75 of their shaft, the check failed at the seam's first node in every round, each smaller than the
/// last. So its first [`SEAM_NODES`] nodes are given to the other face, as far from the edge's end and at the same angle to the edge.
fn seams(doms: &[FaceDom], chains: &[Vec<f64>], seamed: &[bool], uses: &[Vec<(usize, usize, usize)>], all: &[Pieces], out: &mut [Vec<Vec2>]) {
    // The nodes of a segment in the loop's order.
    let nodes = |(fi, li, si): (usize, usize, usize)| -> Vec<Vec2> {
        let (m, seg) = (&doms[fi].maps[li][si], &doms[fi].loops[li][si]);
        let mut v: Vec<Vec2> = chains[m.edge as usize].iter().map(|&t| seg.at(m.t2(t))).collect();
        if !m.forward() {
            v.reverse();
        }
        v
    };
    for (edge, two) in uses.iter().enumerate().filter(|x| seamed[x.0]) {
        let [a, b] = two[..] else { continue };
        for (me, other) in [(a, b), (b, a)] {
            let (fi, li, si) = me;
            let (maps, n) = (&doms[fi].maps[li], doms[fi].maps[li].len());
            // At each end of the edge in this face: the segment beside it, and the end's place in the loop's order.
            for (beside, last) in [((si + 1) % n, true), ((si + n - 1) % n, false)] {
                let seam = maps[beside].edge;
                if seam as usize == edge || doms[fi].maps.iter().flatten().filter(|m| m.edge == seam).count() != 2 {
                    continue;
                }
                let (mut mine, mut its, mut theirs) = (nodes(me), nodes((fi, li, beside)), nodes(other));
                // Every list away from the end: `mine` runs to it where the end is its last.
                if last { mine.reverse() } else { its.reverse() }
                let same = maps[si].forward() == doms[other.0].maps[other.1][other.2].forward();
                let there_last = last == same;
                if there_last {
                    theirs.reverse();
                }
                if mine.len() < 2 || theirs.len() < 2 {
                    continue;
                }
                let (v, w) = (mine[0], theirs[0]);
                let (e, f) = (mine[1] - v, theirs[1] - w);
                for &q in its.iter().skip(1).take(SEAM_NODES) {
                    let d = q - v;
                    // The angle from the edge into this face, turned the way the other's material lies (on a loop's left).
                    let (c, s) = (e.dot(d) / (e.mag() * d.mag()), libm::fabs(e.x * d.y - e.y * d.x) / (e.mag() * d.mag()));
                    let s = if there_last { -s } else { s };
                    let u = f * (d.mag() / f.mag());
                    let p = w + Vec2::new(u.x * c - u.y * s, u.x * s + u.y * c);
                    let (at, list) = (&all[other.0].nodes, &all[other.0].list);
                    let far = |n: &Vec2| (*n - p).mag() > ROW_APART * d.mag();
                    if list.iter().all(|e| (at[e.a as usize] - p).dot(at[e.b as usize] - p) > 0.0) && at.iter().all(far) && out[other.0].iter().all(far) {
                        out[other.0].push(p);
                    }
                }
            }
        }
    }
}

/// Each face's points of the rows (module doc), for the chains as they stand.
pub(crate) fn rows(doms: &[FaceDom], chains: &[Vec<f64>], asked: &[bool], seamed: &[bool]) -> Vec<Vec<Vec2>> {
    let mut out: Vec<Vec<Vec2>> = vec![Vec::new(); doms.len()];
    if !asked.contains(&true) {
        return out;
    }
    let all: Vec<Pieces> = doms.iter().map(|d| pieces(d, chains)).collect();
    // Each co-edge of an asked edge: (face, loop, segment).
    let mut uses: Vec<Vec<(usize, usize, usize)>> = vec![Vec::new(); chains.len()];
    for (fi, d) in doms.iter().enumerate() {
        for (li, ms) in d.maps.iter().enumerate() {
            for (si, m) in ms.iter().enumerate() {
                if asked[m.edge as usize] {
                    uses[m.edge as usize].push((fi, li, si));
                }
            }
        }
    }
    seams(doms, chains, seamed, &uses, &all, &mut out);
    for (ts, two) in chains.iter().zip(&uses) {
        if two.len() < 2 {
            continue;
        }
        for w in ts.windows(2) {
            let at = |(fi, li, si): (usize, usize, usize)| {
                let (m, seg) = (&doms[fi].maps[li][si], &doms[fi].loops[li][si]);
                let (p, q) = (seg.at(m.t2(w[0])), seg.at(m.t2(w[1])));
                let d = if m.forward() { q - p } else { p - q };
                // The material is on a loop's left.
                (fi, (p + q) * 0.5 + Vec2::new(-d.y, d.x) * ROW_HEIGHT, d.mag())
            };
            let pair: Vec<(usize, Vec2, f64)> = two.iter().map(|&u| at(u)).collect();
            let clear = |&(fi, p, len): &(usize, Vec2, f64)| {
                let (nodes, list) = (&all[fi].nodes, &all[fi].list);
                let far = |n: &Vec2| (*n - p).mag() > ROW_APART * len;
                list.iter().all(|e| (nodes[e.a as usize] - p).dot(nodes[e.b as usize] - p) > 0.0) && nodes.iter().all(far) && out[fi].iter().all(far)
            };
            if pair.iter().all(clear) {
                for (fi, p, _) in pair {
                    out[fi].push(p);
                }
            }
        }
    }
    out
}
