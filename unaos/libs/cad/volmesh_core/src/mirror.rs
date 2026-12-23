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

/// Per edge, whether its two faces get the row: their angle (`None` where the edge has not two faces) under [`MIRROR_BELOW_DEG`].
pub(crate) fn asked(degrees: &[Option<f64>]) -> Vec<bool> {
    degrees.iter().map(|d| d.is_some_and(|d| d < MIRROR_BELOW_DEG)).collect()
}

/// Each face's points of the rows (module doc), for the chains as they stand.
pub(crate) fn rows(doms: &[FaceDom], chains: &[Vec<f64>], asked: &[bool]) -> Vec<Vec<Vec2>> {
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
    for (ts, two) in chains.iter().zip(&uses) {
        let [a, b] = two[..] else { continue };
        for w in ts.windows(2) {
            let at = |(fi, li, si): (usize, usize, usize)| {
                let (m, seg) = (&doms[fi].maps[li][si], &doms[fi].loops[li][si]);
                let (p, q) = (seg.at(m.t2(w[0])), seg.at(m.t2(w[1])));
                let d = if m.forward() { q - p } else { p - q };
                // The material is on a loop's left.
                (fi, (p + q) * 0.5 + Vec2::new(-d.y, d.x) * ROW_HEIGHT, d.mag())
            };
            let pair = [at(a), at(b)];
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
