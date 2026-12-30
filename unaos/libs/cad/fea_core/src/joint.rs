// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: A JOINT'S HISTORY (FEA-BOLT, LEDGER SR1840): bolts tightened to a force, then loads put on in
//! an order, each step's end the next one's start. Only a study with a bolt or a second step comes here (crate::bonded).
//!
//! * A BOLT is shortened evenly along its axis, all of its body, until a cut across it carries the force; then the shortening is locked. An
//!   even strain fits itself, so it puts no stress in a free bolt, and nothing is cut or meshed for it. What a cut carries is the sum of
//!   what acts on one side of it, exact on the mesh ([`Cut`]).
//! * THE JOINT ON ITS CORNERS. With every pressed corner tied (crate::contact's ties) K is factored ONCE. Letting a corner part one way is
//!   one back-solve (crate::contact's kept factor, SR1635, does the same), and what is left is a small dense problem S d = b + l: d how far each
//!   corner has parted, l what holds it. It serves every step, whatever its loads and whatever its bolts are shortened by.
//! * A STEP is solved by sweeps over the corners ([`Small::sweep`]), each solved exactly for the others as they stand: open, or pressed and
//!   stuck where the step began, or pressed and sliding against mu N. The passes of crate::friction do not settle here: after tightening
//!   every corner of a ring is at its limit, and the next load makes their states go round.
//! * THE ANSWER is one back-solve from d. The contact's law and the balance are then read on IT, from K u − f, not on the small problem.
//!
//! Within a step the loads go on together. Not modelled: the thread, the twist of tightening, the parts' settling under the bolt afterwards.

use super::*;
use crate::assemble::Mats;
use geom_core::linalg::BLOCK;
use crate::thermal::Warm;
use crate::{Stage, element};

/// The most contact corners a joint is reduced to: three unknowns each, 72 MB of small matrix.
pub const MOST_CORNERS: usize = 1000;
/// The sweeps a step is expected to take at most; past it the watch is told that it is still going. MEASURED: 11 to 1,589 up to 1.5 times
/// what friction alone holds.
pub const EXPECTED_SWEEPS: usize = 2000;
/// The sweeps before a step is refused.
pub const MOST_SWEEPS: usize = 20_000;
/// When nothing a sweep changes is more than this share of the largest force at any corner, or asked of one, it has settled.
const STILL: f64 = 1e-10;
/// How near a bolt is brought to its force.
const REACHED: f64 = 1e-9;
/// The turns of finding the shortenings.
const MOST_TURNS: usize = 60;
/// The sweeps before the first of [`Small::leaps`].
const FIRST_LEAP: usize = 16;
/// The most rounds of a swing; how near two of them must be, of the largest swing of any corner's force, for it to repeat; and (SR1901) how
/// little a pressed corner's place may still move from round to round, as a force by the corner's own stiffness, of the largest force there is:
/// a joint that WALKS, a little further each round for ever, has forces that repeat from the second round on. The rounds are gone through one by one:
/// friction lets a joint rest in many places, and one moved on to where it seems to be heading rests in another (MEASURED: a bolt pushed sideways by
/// 229 N after 311 rounds, by 244 to 282 N where some were left out).
pub const MOST_ROUNDS: usize = 1000;
pub const REPEATS: f64 = 0.01;
pub const STANDS: f64 = 1e-4;
/// As much further as the round before, within this share, so many times running: it walks, and more rounds would show nothing else.
const SAME: f64 = 1e-3;
const ALIKE: usize = 3;
/// A steady walk is looked for down to this, where the reckoning's own rounding begins.
const ROUNDING: f64 = 1e-7;
/// FEA-CREEP (SR1910): a steady walk of less than this share of how far the same faces go to and fro each time is less than a mesh can tell from
/// nought. MEASURED: a ring rocked both ways with nothing pushing it along goes nowhere by its symmetry, and was read to walk by 0.15 to 9 % of
/// its stroke on three meshes; driven walks, by hand, by 1.8 % (a sleeve at 1.002 of what holds it), 93 to 101 % (a ring twisted under a push), or
/// with no stroke at all (a bar on two pads).
pub const CREEPS: f64 = 0.01;
/// A contact pressed at one end of the swing by less than this share of what presses it at the other lets go there: what it held hangs loose for
/// that moment, and where it lands again is nothing friction decides. Such a joint goes from end to end in one part.
const LETS_GO: f64 = 1e-3;
/// The parts each stroke of a swing goes in where a rubbing face opens and lands again: gone in one, a corner is held where it hovered and not where
/// it touched. The whole swing is gone through again with twice as many until what it ends in, the forces and the bolts' pulls or how far it walks a
/// round, moves by no more than [`PARTS_TELL`]. MEASURED on a rocking block, mm a round: 1.62e-3 in one part, 3.60e-3 in 8, 3.76e-3 in 32.
pub const PARTS: usize = 8;
pub const MOST_PARTS: usize = 128;
pub const PARTS_TELL: f64 = 0.01;
/// The sweeps a part on the way may take: one that does not settle in them (a body that hangs loose for a moment) is gone past, from where the joint
/// stood before it. The swing's own ends are never gone past.
const ON_THE_WAY: usize = 512;

/// A bolt tightened to a force.
#[derive(Clone, Debug, PartialEq)]
pub struct Bolt {
    pub body: usize,
    /// A round face of the body: its axis is the bolt's.
    pub face: volmesh_core::Ref,
    /// What it is stretched to (N), at the end of `step` (from 1).
    pub force: f64,
    pub step: usize,
}

/// One bolt in the answer.
#[derive(Clone, Debug, PartialEq)]
pub struct BoltResult {
    pub body: usize,
    pub axis: Vec3,
    pub asked: f64,
    pub step: usize,
    /// How much it was shortened (of its length), and the place of the cut its force is read at, on its axis.
    pub short: f64,
    pub at: Vec3,
    /// What the cut carries at each step's end (N): along the axis (a minus: pushed) and across it. One not
    /// tightened yet carries what its place in the joint gives it.
    pub forces: Vec<f64>,
    pub across: Vec<f64>,
    /// Its pull at the other end of the last step's swing (N); None: nothing swings.
    pub other: Option<f64>,
    /// FEA-THREAD (SR1902): its shank's diameter (mm), and what it carries just under its head, just over its nut and at three places between, at
    /// the last step's end and at the other end of its swing (empty: nothing swings); None: it is not one whole solid round bar there.
    pub d: f64,
    pub shank: Option<[Vec<crate::root::Section>; 2]>,
}

/// One contact at one step's end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepContact {
    /// What presses it (N), over how much of it (mm²); and of that what presses the faces that look back at the first (a sleeve between a
    /// bolt's head and its nut touches the bolt twice: each end carries the whole clamp).
    pub force: f64,
    pub back: f64,
    pub pressed: f64,
    /// What friction holds the second body with, all the corners' pushes added as arrows (N).
    pub side: Vec3,
    /// How much of what is pressed slid in this step (mm²), and by how much at most (mm).
    pub sliding: f64,
    pub far: f64,
}

/// How a joint came to where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct History {
    pub bolts: Vec<BoltResult>,
    /// Per step, each contact in the study's order.
    pub steps: Vec<Vec<StepContact>>,
    pub corners: usize,
    /// The sweeps each step took.
    pub sweeps: Vec<usize>,
    /// The rounds of a swing before it repeated (0: none was asked).
    pub rounds: usize,
    /// FEA-WALK (SR1901): the contacts that let go altogether at one end of the swing: whether the joint creeps along then is not known.
    pub let_go: Vec<usize>,
    /// The parts each of its strokes went in ([`PARTS`]).
    pub parts: usize,
    /// FEA-CREEP (SR1910): a contact that may creep, by less than the mesh can tell from nought ([`CREEPS`]). None: it stands.
    pub creeps: Option<Creep>,
}

/// FEA-CREEP (SR1910): what a contact may creep by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Creep {
    /// In the study's order.
    pub contact: usize,
    /// How far it was read to go on each round, and how far it goes to and fro in one (mm).
    pub read: f64,
    pub stroke: f64,
}

impl Creep {
    /// How far it may go on each round for all this mesh can tell (mm). NOT what was read: the same ring read 1.2e-6 mm on one mesh and 1.1e-5 on
    /// one twice as fine.
    pub fn most(&self) -> f64 {
        CREEPS * self.stroke
    }
    /// The rounds after which that would be as far as it goes to and fro in one: past them nothing worked out here need hold.
    pub fn rounds(&self) -> f64 {
        libm::round(self.stroke / self.most())
    }
}

/// What is on at a step's end: the loads as node forces, where moved supports have moved their nodes, and the bolts tightened in it.
pub(crate) struct Put<'t> {
    pub f: Vec<f64>,
    pub moved: Option<Vec<f64>>,
    /// SR1905: how warm each body is.
    pub warm: Vec<Warm<'t>>,
}

/// A state of the whole joint.
pub(crate) struct Stand {
    pub u: Vec<f64>,
    pub settled: Settled,
}

/// The even shortening along `n`, a unit of it (Voigt, engineering shear).
pub(crate) fn shorter(n: Vec3) -> [f64; 6] {
    [n.x * n.x, n.y * n.y, n.z * n.z, 2.0 * n.y * n.z, 2.0 * n.z * n.x, 2.0 * n.x * n.y].map(|x| -x)
}

type Few = Vec<(usize, Vec3)>;

fn along(a: &Few, v: &[f64]) -> f64 {
    a.iter().map(|(i, x)| x.dot(at(v, *i))).sum()
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// A bolt as the walk reads it: its unit shortening as a load, and what its cut carries, along the axis and two ways across, as sums over
/// the displacement (less the shortening's own part).
struct Cut {
    axis: Vec3,
    at: Vec3,
    unit: Vec<f64>,
    reads: [Few; 3],
    own: [f64; 3],
    height: f64,
}

impl Cut {
    /// What the free strain `warm` of bolt `body` alone gives its reads (SR1905): its own part of what the cut's elements hold, as `own` is the
    /// shortening's.
    fn warmth(&self, s: &Study, a: &Active, d: &Mats, body: usize, warm: &Warm) -> Result<[f64; 3], FeaError> {
        let mut sum = Vec3::ZERO;
        for e in (0..a.elements()).filter(|&e| s.body_of(e) == body) {
            let up: Vec<bool> = a.cell(e).iter().map(|&n| a.nodes[n].dot(self.axis) >= self.height).collect();
            if up.iter().all(|&x| x == up[0]) {
                continue;
            }
            let fe = crate::thermal::force(a.order, &a.coords(e), d.at(e), warm, e, s.tol)?;
            (0..up.len()).filter(|&k| up[k]).for_each(|k| sum = sum + at(&fe, k));
        }
        Ok(ways(self.axis).map(|w| w.dot(sum)))
    }
}

/// A bolt's axis and the two ways across it its cut is read in.
fn ways(axis: Vec3) -> [Vec3; 3] {
    let e = if libm::fabs(axis.x) < 0.6 { Vec3::X } else { Vec3::Y };
    let v = e - axis * e.dot(axis);
    let side = v * (1.0 / v.mag());
    [axis, side, axis.cross(side)]
}

/// One corner of the small problem: its pair, its first unknown, the ways it parts (the normal first).
struct Block {
    pair: usize,
    first: usize,
    ways: Vec<Vec3>,
    /// The first two ways are both normals: the corner is on an edge where two pressed faces meet square.
    edge: bool,
    /// Friction's coefficient; None: it slides freely (one way) or is held whatever it takes.
    mu: Option<f64>,
}

/// S d = b + l.
struct Small {
    n: usize,
    s: Vec<f64>,
    blocks: Vec<Block>,
}

impl Block {
    /// The ways that are normals of faces pressed here, and what presses them together: `d` how far it has parted, `l` what holds it. On an
    /// edge a face the corner touches presses where its force is over nought; one under that is the other face's friction.
    fn pressed(&self, d: &[f64], l: &[f64]) -> ([bool; 3], f64) {
        let o = self.first;
        if !self.edge {
            return ([l[o] > 0.0, false, false], l[o].max(0.0));
        }
        let on = |i: usize| d[o + i] == 0.0 && l[o + i] > 0.0;
        let p = [on(0), on(1), false];
        (p, (0..2).filter(|&i| p[i]).map(|i| l[o + i]).sum())
    }
}

/// How the sweeps ended.
enum Swept {
    Still(usize),
    /// A corner (its block) went further than a corner may: along the face, or off it.
    Slid(usize),
    Lifted(usize),
    /// Not at rest after the last sweep; where it slides away whole, a corner of it and how much more is asked of friction than it has; where it
    /// goes on rising off the face, that corner.
    Going(Option<(usize, f64)>, Option<usize>),
    Stopped,
}

impl Small {
    fn row(&self, i: usize) -> &[f64] {
        &self.s[i * self.n..(i + 1) * self.n]
    }

    /// Every corner once, each for the others as they stand; `left` is b - S d throughout. The most any force changed, or a corner past where
    /// it may go.
    fn once(&self, start: &[f64], most: &dyn Fn(usize) -> f64, size: f64, d: &mut [f64], l: &mut [f64], left: &mut [f64]) -> Result<f64, Swept> {
        let mut change = 0.0f64;
        for (k, q) in self.blocks.iter().enumerate() {
            let (o, w) = (q.first, q.ways.len());
            let a: M3 = core::array::from_fn(|r| core::array::from_fn(|c| if r < w && c < w { self.row(o + r)[o + c] } else if r == c { 1.0 } else { 0.0 }));
            let get = |v: &[f64]| -> [f64; 3] { core::array::from_fn(|c| if c < w { v[o + c] } else { 0.0 }) };
            let (old, now, from) = (get(d), get(left), get(start));
            let r: [f64; 3] = core::array::from_fn(|i| now[i] + (0..3).map(|c| a[i][c] * old[c]).sum::<f64>());
            let (x, f) = if q.edge { on_edge(&a, &r, &from, q.mu.unwrap_or(0.0)) } else { corner(&a, &r, &from, q.mu.filter(|_| w > 1)) };
            for c in 0..w {
                let by = x[c] - d[o + c];
                if by != 0.0 {
                    left.iter_mut().zip(self.row(o + c)).for_each(|(l, s)| *l -= s * by);
                }
                change = change.max(libm::fabs(f[c] - l[o + c])).max(libm::fabs(by) * a[c][c]);
                (d[o + c], l[o + c]) = (x[c], f[c]);
            }
            if q.edge {
                if x[0].max(x[1]) > size {
                    return Err(Swept::Lifted(k));
                }
                if q.pressed(d, l).1 > 0.0 && (0..3).any(|c| libm::fabs(x[c] - from[c]) > most(k)) {
                    return Err(Swept::Slid(k));
                }
                continue;
            }
            if x[0] > size {
                return Err(Swept::Lifted(k));
            }
            if q.mu.is_some() && f[0] > 0.0 && libm::hypot(x[1] - from[1], x[2] - from[2]) > most(k) {
                return Err(Swept::Slid(k));
            }
        }
        Ok(change)
    }

    /// b - S d.
    fn left(&self, b: &[f64], d: &[f64]) -> Vec<f64> {
        (0..self.n).map(|i| b[i] - dot(self.row(i), d)).collect()
    }

    /// NEWTON'S STEP on every corner at once, each kept open, stuck or sliding as it is: where the sweeps creep (a body that rests on its
    /// contact alone rocks a little less each time) this is where they are going. None where that state holds nothing.
    fn leap(&self, b: &[f64], start: &[f64], d: &[f64], l: &[f64]) -> Option<Vec<f64>> {
        // The unknowns that are free: all of an open corner, the slide of a sliding one.
        let mut free: Vec<(usize, Option<(usize, f64)>)> = Vec::new();
        let states: Vec<[bool; 3]> = self.blocks.iter().map(|q| q.pressed(d, l).0).collect();
        let mut x = d.to_vec();
        for (k, q) in self.blocks.iter().enumerate() {
            let (o, w) = (q.first, q.ways.len());
            let on = states[k];
            if on == [false; 3] {
                free.extend((o..o + w).map(|i| (i, None)));
                continue;
            }
            (0..w).filter(|&c| on[c]).for_each(|c| x[o + c] = 0.0);
            let far = libm::sqrt((0..w).filter(|&c| !on[c]).map(|c| (d[o + c] - start[o + c]) * (d[o + c] - start[o + c])).sum::<f64>());
            for c in (0..w).filter(|&c| !on[c]) {
                match q.mu {
                    Some(_) if far > 0.0 => free.push((o + c, Some((k, far)))),
                    Some(_) => x[o + c] = start[o + c],
                    None => x[o + c] = 0.0,
                }
            }
        }
        let holds: Vec<f64> = self.left(b, &x).iter().map(|x| -x).collect();
        let mut m = Vec::with_capacity(free.len());
        let mut r = Vec::with_capacity(free.len());
        for &(i, slides) in &free {
            let mut row: Vec<f64> = free.iter().map(|f| self.row(i)[f.0]).collect();
            let mut miss = -holds[i];
            if let Some((k, far)) = slides {
                // What holds it, l, against its slide z: l + mu N z / |z| = 0.
                let (q, mu) = (&self.blocks[k], self.blocks[k].mu.unwrap_or(0.0));
                let (o, on, z) = (q.first, states[k], |i: usize| (d[i] - start[i]) / far);
                let press: f64 = (0..3).filter(|&c| on[c]).map(|c| holds[o + c]).sum();
                for (x, f) in row.iter_mut().zip(&free) {
                    (0..3).filter(|&c| on[c]).for_each(|c| *x += mu * z(i) * self.row(o + c)[f.0]);
                    if (o..o + q.ways.len()).contains(&f.0) {
                        *x += mu * press / far * (if f.0 == i { 1.0 } else { 0.0 } - z(i) * z(f.0));
                    }
                }
                miss -= mu * press * z(i);
            }
            m.push(row);
            r.push(miss);
        }
        let by = straight(m, &r)?;
        free.iter().zip(&by).for_each(|(f, y)| x[f.0] += y);
        x.iter().all(|x| x.is_finite()).then_some(x)
    }

    /// Chains of [`Small::leap`], whole steps, then halves, then quarters: the ways the corners slide turn as it goes, so a whole step can go
    /// too far, and the first ones may look worse. What came nearest to rest is kept; `change` how near.
    #[allow(clippy::too_many_arguments)]
    fn leaps(&self, b: &[f64], start: &[f64], most: &dyn Fn(usize) -> f64, size: f64, d: &mut Vec<f64>, l: &mut Vec<f64>, change: &mut f64, still: &dyn Fn(f64, &[f64]) -> bool) {
        let (from, before) = ((d.clone(), l.clone()), *change);
        for part in [1.0, 0.5, 0.25] {
            let (mut x, mut f) = from.clone();
            for _ in 0..12 {
                let Some(to) = self.leap(b, start, &x, &f) else { break };
                x.iter_mut().zip(&to).for_each(|(x, to)| *x += part * (to - *x));
                let mut left = self.left(b, &x);
                // Twice: the first sweep past a leap also sets the forces right.
                if self.once(start, most, size, &mut x, &mut f, &mut left).is_err() {
                    break;
                }
                let Ok(now) = self.once(start, most, size, &mut x, &mut f, &mut left) else { break };
                if now < *change {
                    (*change, *d, *l) = (now, x.clone(), f.clone());
                }
                if still(*change, l) {
                    return;
                }
            }
            if *change < 0.01 * before {
                return;
            }
        }
    }

    /// Sweeps the corners from `d` until nothing changes. `start` where each stood when the step began, `most` how far each may slide, `size`
    /// how far it may open (mm); `cap` the most sweeps, `leap` after how many the first [`Small::leaps`].
    #[allow(clippy::too_many_arguments)]
    fn sweep(&self, b: &[f64], start: &[f64], most: &dyn Fn(usize) -> f64, size: f64, cap: usize, leap: usize, d: &mut Vec<f64>, l: &mut Vec<f64>, tell: &mut dyn FnMut(usize) -> bool) -> Swept {
        // Where a joint has opened nothing presses: what is asked of the corners is the measure then.
        let asked = b.iter().map(|x| libm::fabs(*x)).fold(0.0, f64::max);
        let mut left = self.left(b, d);
        let mut leaps = leap;
        let mut before = d.clone();
        for sweep in 1..=cap {
            if sweep + 64 == cap {
                before.clone_from(d);
            }
            let mut change = match self.once(start, most, size, d, l, &mut left) {
                Ok(x) => x,
                Err(e) => return e,
            };
            let still = |change: f64, l: &[f64]| change <= STILL * l.iter().map(|x| libm::fabs(*x)).fold(asked, f64::max);
            if still(change, l) {
                return Swept::Still(sweep);
            }
            if sweep == leaps {
                leaps *= 2;
                self.leaps(b, start, most, size, d, l, &mut change, &still);
                left = self.left(b, d);
                if still(change, l) {
                    return Swept::Still(sweep);
                }
            }
            if sweep % 64 == 0 {
                if !tell(sweep) {
                    return Swept::Stopped;
                }
                left = self.left(b, d); // What the sweeps' own rounding has gathered goes.
            }
        }
        Swept::Going(self.runs_away(b, &before, d, l), self.rises(b, &before, d, l))
    }

    /// FEA-TIPS-OFF (SR1911): a corner that goes on rising, where what still moves goes off the face more than along it and the loads drive it with
    /// little to bend: a body tipping off its rim, or pulled off. (Friction has next to nothing left to hold there, so [`Small::runs_away`] would say
    /// that the loads ask many thousand times what it has.)
    fn rises(&self, b: &[f64], from: &[f64], d: &[f64], l: &[f64]) -> Option<usize> {
        let way: Vec<f64> = d.iter().zip(from).map(|(d, f)| d - f).collect();
        let (mut up, mut on) = ((0usize, 0.0f64), 0.0f64);
        for (k, q) in self.blocks.iter().enumerate() {
            let faces = if q.edge { 2 } else { 1 };
            let off = (q.first..q.first + faces).map(|i| way[i]).fold(0.0, f64::max);
            up = if off > up.1 { (k, off) } else { up };
            if q.pressed(d, l).1 > 0.0 {
                on = on.max(libm::sqrt((q.first + faces..q.first + q.ways.len()).map(|i| way[i] * way[i]).sum::<f64>()));
            }
        }
        let asked = dot(b, &way);
        let bent: f64 = (0..self.n).filter(|&i| way[i] != 0.0).map(|i| way[i] * dot(self.row(i), d)).sum();
        (up.1 > on && asked > 0.0 && libm::fabs(bent) <= 0.5 * asked).then_some(up.0)
    }

    /// Whether the corners slide on as a whole, `from` where they stood some sweeps before `d`: a corner of it, and how much more the loads do
    /// along that slide than friction can take back, a share of the latter. None where something besides friction still holds them, or the loads
    /// ask no more than it has: then it is the sweeps that are slow.
    fn runs_away(&self, b: &[f64], from: &[f64], d: &[f64], l: &[f64]) -> Option<(usize, f64)> {
        let way: Vec<f64> = d.iter().zip(from).map(|(d, f)| d - f).collect();
        let asked = dot(b, &way);
        let bent: f64 = (0..self.n).filter(|&i| way[i] != 0.0).map(|i| way[i] * dot(self.row(i), d)).sum();
        let (mut held, mut most) = (0.0, (0usize, 0.0f64));
        for (k, q) in self.blocks.iter().enumerate() {
            let (on, press) = q.pressed(d, l);
            let far = libm::sqrt((0..q.ways.len()).filter(|&c| !on[c]).map(|c| way[q.first + c] * way[q.first + c]).sum::<f64>());
            if press > 0.0 {
                held += q.mu.unwrap_or(0.0) * press * far;
                most = if far > most.1 { (k, far) } else { most };
            }
        }
        let by = asked / held - 1.0;
        (held > 0.0 && by > 1e-6 && libm::fabs(bent) <= 0.5 * by * held).then_some((most.0, by))
    }
}

/// One corner for the others as they stand: a x = r + f, x how far it has parted (the normal first), f what holds it. Open, else pressed: held
/// whatever it takes (no `mu`), stuck at `start`, or sliding from there against `mu` times what presses it.
fn corner(a: &M3, r: &[f64; 3], start: &[f64; 3], mu: Option<f64>) -> ([f64; 3], [f64; 3]) {
    let free = solved(a, r);
    if free[0] >= 0.0 {
        return (free, [0.0; 3]);
    }
    let force = |x: &[f64; 3]| -> [f64; 3] { core::array::from_fn(|i| (0..3).map(|c| a[i][c] * x[c]).sum::<f64>() - r[i]) };
    let Some(mu) = mu else {
        return ([0.0; 3], force(&[0.0; 3]));
    };
    let mut x = [0.0, start[1], start[2]];
    let mut f = force(&x);
    if libm::hypot(f[1], f[2]) <= mu * f[0].max(0.0) {
        return (x, f);
    }
    // It slides by z: (A + g / |z|) z = c, g = mu N(z), c what would have to hold it. |z| of the left side falls as |z| grows on the right.
    let c = [-f[1], -f[2]];
    let by = |t: f64| -> [f64; 2] {
        let (p, q, s) = (a[1][1] + t, a[2][2] + t, a[1][2]);
        let det = p * q - s * s;
        [(q * c[0] - s * c[1]) / det, (p * c[1] - s * c[0]) / det]
    };
    let far = |z: [f64; 2]| libm::hypot(z[0], z[1]);
    let mut g = mu * f[0].max(0.0);
    for _ in 0..60 {
        let (mut lo, mut hi) = (0.0, far(by(0.0)));
        for _ in 0..80 {
            let m = 0.5 * (lo + hi);
            if m <= lo || m >= hi {
                break;
            }
            if far(by(g / m)) > m { lo = m } else { hi = m }
        }
        let z = if g > 0.0 && hi > 0.0 { by(g / hi) } else { by(0.0) };
        x = [0.0, start[1] + z[0], start[2] + z[1]];
        f = force(&x);
        let to = mu * f[0].max(0.0);
        let near = libm::fabs(to - g) <= 1e-13 * to;
        g = to;
        if near {
            break;
        }
    }
    (x, f)
}

/// ONE CORNER ON AN EDGE where two pressed faces meet square, `a`, `r` and `start` with the two normals first and the edge last. Away from both;
/// or on one face, which holds it by [`corner`]'s law while it is off the other; or on both, and then it can go along the edge only and each
/// face holds it there by its own mu N: what a face carries across the other is counted as the other's pressure, or the two could not be told
/// apart. A face that would have to pull lets it stand on the other alone.
fn on_edge(a: &M3, r: &[f64; 3], start: &[f64; 3], mu: f64) -> ([f64; 3], [f64; 3]) {
    let free = solved(a, r);
    if free[0] >= 0.0 && free[1] >= 0.0 {
        return (free, [0.0; 3]);
    }
    let one = |i: usize| {
        let at = [i, 1 - i, 2];
        let (x, f) = corner(&core::array::from_fn(|p| core::array::from_fn(|q| a[at[p]][at[q]])), &at.map(|p| r[p]), &at.map(|p| start[p]), Some(mu));
        (at.map(|p| x[p]), at.map(|p| f[p]))
    };
    let alone = [one(0), one(1)];
    let presses = |i: usize| alone[i].1[i] > 0.0;
    for i in 0..2 {
        if presses(i) && alone[i].0[1 - i] > 0.0 {
            return alone[i];
        }
    }
    let force = |z: f64| -> [f64; 3] { core::array::from_fn(|i| a[i][2] * z - r[i]) };
    let (mut z, mut f) = (start[2], force(start[2]));
    if libm::fabs(f[2]) > mu * (f[0] + f[1]).max(0.0) {
        // It slides the way it is pushed: f2 = -way mu (f0 + f1).
        let way = -f[2].signum();
        let to = (r[2] + way * mu * (r[0] + r[1])) / (a[2][2] + way * mu * (a[0][2] + a[1][2]));
        if (to - z) * way > 0.0 {
            z = to;
            f = force(z);
        }
    }
    if f[0] >= 0.0 && f[1] >= 0.0 {
        return ([0.0, 0.0, z], f);
    }
    for i in 0..2 {
        if presses(i) && alone[i].0[1 - i] >= 0.0 {
            return alone[i];
        }
    }
    let i = if f[0] >= f[1] { 0 } else { 1 };
    let (mut x, f) = alone[i];
    x[1 - i] = x[1 - i].max(0.0);
    (x, f)
}

fn solved(a: &M3, r: &[f64; 3]) -> [f64; 3] {
    let minor = |i: usize, j: usize| {
        let (p, q, s, t) = ((i + 1) % 3, (i + 2) % 3, (j + 1) % 3, (j + 2) % 3);
        a[p][s] * a[q][t] - a[p][t] * a[q][s]
    };
    let det = (0..3).map(|j| a[0][j] * minor(0, j)).sum::<f64>();
    core::array::from_fn(|j| (0..3).map(|i| minor(i, j) * r[i]).sum::<f64>() / det)
}

/// One step gone: where its corners stood when it began, what every cut carries, the sweeps, the most asked of any corner (N).
struct Went {
    start: Vec<f64>,
    reads: Vec<[f64; 3]>,
    sweeps: usize,
    asked: f64,
}

/// What a walk is asked: every step's [`Put`], the bolts, and (a swing) what is on at its other end.
pub(crate) struct Walk<'w> {
    pub steps: &'w [Put<'w>],
    pub bolts: &'w [(Bolt, Vec3)],
    pub off: Option<&'w Put<'w>>,
    /// The most corners, and the most sweeps of a step.
    pub most: usize,
    pub sweeps: usize,
}

/// The walk's answer: K, the solve's own figures (its `u` not the answer), the last state and the swing's other end, and how it came there.
pub(crate) struct Walked {
    pub solved: Solved,
    pub last: Stand,
    pub off: Option<Stand>,
    pub history: History,
}

/// The joint reduced to its corners, and what is needed to come back from them.
struct Reduced<'r> {
    c: &'r Contacts,
    k: &'r SymCsr,
    factor: Box<solve::Factored>,
    ties: Ties,
    /// The jumps of the ties with everything pressed.
    jumps: Vec<f64>,
    parts: Vec<Few>,
    pulls: Vec<Few>,
    small: Small,
    cuts: Vec<Cut>,
    /// Each bolt's unit shortening: the right side of the small problem, and the whole's answer with nothing parted.
    units: Vec<(Vec<f64>, Vec<f64>)>,
    /// What each cut reads (along, two ways across) of each corner's parting and of each bolt's shortening.
    of_parting: Vec<[Vec<f64>; 3]>,
    of_short: Vec<Vec<[f64; 3]>>,
}

impl Reduced<'_> {
    /// T x, the jumps left out.
    fn carry(&self, x: &[f64]) -> Vec<f64> {
        let mut u = self.ties.whole(x);
        u.iter_mut().zip(&self.jumps).for_each(|(u, g)| *u -= g);
        u
    }

    /// The tied joint's answer to the node forces `f`, and what they ask of each corner.
    fn under(&self, f: &[f64]) -> Result<(Vec<f64>, Vec<f64>), FeaError> {
        let mut r = f.to_vec();
        self.ties.gather(&mut r);
        let x = self.factor.solve(&r)?;
        let b = self.parts.iter().zip(&self.pulls).map(|(p, q)| along(p, f) - along(q, &x)).collect();
        Ok((b, x))
    }

    /// The whole's displacement: the forces `f`, the nodes set by `set` (the jumps and what moved supports move), the corners parted by `d`.
    fn whole(&self, f: &[f64], set: &[f64], d: &[f64]) -> Result<Vec<f64>, FeaError> {
        let mut r = f.to_vec();
        self.ties.gather(&mut r);
        for (q, x) in self.pulls.iter().zip(d).filter(|x| *x.1 != 0.0) {
            q.iter().for_each(|(j, v)| put(&mut r, *j, *v * -*x));
        }
        let mut u = self.carry(&self.factor.solve(&r)?);
        u.iter_mut().zip(set).for_each(|(u, g)| *u += g);
        for (p, x) in self.parts.iter().zip(d).filter(|x| *x.1 != 0.0) {
            p.iter().for_each(|(j, v)| put(&mut u, *j, *v * *x));
        }
        Ok(u)
    }

    /// What presses each contact and what friction does there, from the small problem.
    fn seen(&self, start: &[f64], d: &[f64], l: &[f64]) -> Vec<StepContact> {
        let edges = |out: &mut Vec<StepContact>| {
            for q in self.small.blocks.iter().filter(|q| q.edge) {
                let (p, (on, press), o) = (&self.c.pairs[q.pair], q.pressed(d, l), q.first);
                if press <= 0.0 {
                    continue;
                }
                let x = &mut out[p.contact];
                let first = self.c.pairs.iter().find(|y| y.contact == p.contact).map_or(p.n, |y| y.n);
                let areas = [if p.thin[0] { 0.0 } else { p.area }, p.edge.filter(|_| !p.thin[1]).map_or(0.0, |e| e.1)];
                for c in (0..2).filter(|&c| on[c]) {
                    x.force += l[o + c];
                    x.back += if q.ways[c].dot(first) < -0.5 { l[o + c] } else { 0.0 };
                    x.pressed += areas[c];
                }
                let off = (0..q.ways.len()).filter(|&c| !on[c]);
                let far = off.clone().fold(Vec3::ZERO, |v, c| v + q.ways[c] * (d[o + c] - start[o + c])).mag();
                off.for_each(|c| x.side = x.side + q.ways[c] * l[o + c]);
                if far > 0.0 {
                    x.sliding += (0..2).filter(|&c| on[c]).map(|c| areas[c]).sum::<f64>();
                    x.far = x.far.max(far);
                }
            }
        };
        let mut out = vec![StepContact { force: 0.0, back: 0.0, pressed: 0.0, side: Vec3::ZERO, sliding: 0.0, far: 0.0 }; self.c.list.len()];
        edges(&mut out);
        for q in self.small.blocks.iter().filter(|q| !q.edge) {
            let p = &self.c.pairs[q.pair];
            let (x, o) = (&mut out[p.contact], q.first);
            if l[o] <= 0.0 {
                continue;
            }
            x.force += l[o];
            let first = self.c.pairs.iter().find(|y| y.contact == p.contact).map_or(p.n, |y| y.n);
            if p.n.dot(first) < -0.5 {
                x.back += l[o];
            }
            x.pressed += if p.thin[0] { 0.0 } else { p.area };
            let far = if q.mu.is_some() { (1..q.ways.len()).fold(Vec3::ZERO, |v, c| v + q.ways[c] * (d[o + c] - start[o + c])).mag() } else { 0.0 };
            (1..q.ways.len()).for_each(|c| x.side = x.side + q.ways[c] * l[o + c]);
            if far > 0.0 {
                x.sliding += if p.thin[0] { 0.0 } else { p.area };
                x.far = x.far.max(far);
            }
        }
        out
    }
}

/// The cut across bolt `body` where its shortening pulls most, everything pressed: `u` the answer to that alone.
fn cut(s: &Study, a: &Active, d: &Mats, body: usize, axis: Vec3, on_axis: Vec3, unit: Vec<f64>, u: &[f64]) -> Result<Cut, FeaError> {
    let mine = || (0..a.elements()).filter(move |&e| s.body_of(e) == body);
    let mut pull: BTreeMap<usize, Vec3> = BTreeMap::new();
    for e in mine() {
        let ke = element::stiffness(a.order, &a.coords(e), d.at(e), e, s.tol)?;
        let cell = a.cell(e);
        let x: Vec<f64> = cell.iter().flat_map(|&n| arr(at(u, n))).collect();
        for (k, &n) in cell.iter().enumerate() {
            let v: [f64; 3] = core::array::from_fn(|c| dot(&ke.k[(3 * k + c) * ke.n..(3 * k + c + 1) * ke.n], &x));
            let p = pull.entry(n).or_insert(Vec3::ZERO);
            *p = *p + Vec3::new(v[0], v[1], v[2]);
        }
    }
    let mut by_height: Vec<(f64, f64)> = pull.iter().map(|(&n, v)| (a.nodes[n].dot(axis), (*v - at(&unit, n)).dot(axis))).collect();
    by_height.sort_by(|x, y| y.0.total_cmp(&x.0));
    let mut sums: Vec<(f64, f64)> = Vec::new();
    let mut sum = 0.0;
    for (h, v) in by_height {
        sum += v;
        match sums.last_mut().filter(|x| x.0 - h <= s.tol.lin) {
            Some(x) => x.1 = sum,
            None => sums.push((h, sum)),
        }
    }
    let most = sums.iter().map(|x| x.1).fold(0.0, f64::max);
    if !(most > 0.0) {
        return Err(FeaError::Bolt { body, what: "nothing holds it against its own pull: its head and its nut must each press on a part, or be glued to one" });
    }
    // The middle of where the pull is all there.
    let level: Vec<f64> = sums.iter().filter(|x| x.1 >= most * (1.0 - 1e-6)).map(|x| x.0).collect();
    let height = level[level.len() / 2] - s.tol.lin;
    let above = |n: usize| a.nodes[n].dot(axis) >= height;
    let ways = ways(axis);
    let mut reads: [BTreeMap<usize, Vec3>; 3] = Default::default();
    for e in mine() {
        let cell = a.cell(e);
        let up: Vec<bool> = cell.iter().map(|&n| above(n)).collect();
        if up.iter().all(|&x| x == up[0]) {
            continue; // Moved as a whole, it pulls on nothing.
        }
        let ke = element::stiffness(a.order, &a.coords(e), d.at(e), e, s.tol)?;
        for (w, way) in reads.iter_mut().zip(ways) {
            let x: Vec<f64> = up.iter().flat_map(|&x| if x { arr(way) } else { [0.0; 3] }).collect();
            for (k, &n) in cell.iter().enumerate() {
                let v: [f64; 3] = core::array::from_fn(|c| dot(&ke.k[(3 * k + c) * ke.n..(3 * k + c + 1) * ke.n], &x));
                let p = w.entry(n).or_insert(Vec3::ZERO);
                *p = *p + Vec3::new(v[0], v[1], v[2]);
            }
        }
    }
    let own = ways.map(|w| pull.keys().filter(|&&n| above(n)).map(|&n| at(&unit, n).dot(w)).sum::<f64>());
    Ok(Cut { axis, at: on_axis + axis * (height - on_axis.dot(axis)), unit, reads: reads.map(|r| r.into_iter().collect()), own, height })
}

/// FEA-THREAD (SR1902): bolt `body`'s shank, its round face `face`: its diameter, whether it is one whole solid round bar (between its ends a cut goes
/// through that face's cylinder and nothing else), and what it carries at five heights in the answer `u`, `warm` its free strain.
pub(crate) fn shank(s: &Study, a: &Active, d: &Mats, body: usize, face: &volmesh_core::Ref, warm: &Warm, u: &[f64]) -> Result<(f64, Option<Vec<crate::root::Section>>), FeaError> {
    use volmesh_core::brep_core::Surface;
    let own = s.parts.map_or(s.mesh, |p| p.bodies[body].mesh);
    let c = crate::cylinder::cylinder(own, face, s.tol)?;
    let height = |x: Vec3| (x - c.point).dot(c.axis);
    let same = |id: volmesh_core::Id| {
        own.body.faces.iter().any(|f| match f.surface {
            Surface::Cylinder { f: g, r } => f.id == id && libm::fabs(r - c.radius) <= s.tol.lin && g.z.cross(c.axis).mag() <= 1e-9 && (g.o - c.point - c.axis * height(g.o)).mag() <= s.tol.lin,
            _ => false,
        })
    };
    let id = own.body.faces[own.face(face).map_err(|why| FeaError::NoSuchFace { face: face.clone(), item: "load", index: 0, why })? as usize].id;
    let on = own.boundary.iter().filter(|t| t.face == id).flat_map(|t| t.nodes.iter().map(|&n| height(own.nodes[n as usize])));
    let (lo, hi) = on.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x), h.max(x)));
    let part = |w: f64| lo + w * (hi - lo);
    // The shank's own: a head or a nut may reach past its ends outside it.
    let inside = |x: Vec3| (x - c.point - c.axis * height(x)).mag() <= c.radius + s.tol.lin;
    let whole = [0.25, 0.5, 0.75].iter().all(|&w| {
        own.boundary.iter().filter(|t| t.nodes[..3].iter().all(|&n| inside(own.nodes[n as usize]))).all(|t| {
            let up = t.nodes[..3].iter().filter(|&&n| height(own.nodes[n as usize]) >= part(w)).count();
            up == 0 || up == 3 || same(t.face)
        })
    });
    if !whole {
        return Ok((2.0 * c.radius, None));
    }
    // Above each: at the top the face's own rim, at the foot all but the rim.
    let tol = s.tol.lin;
    let from = [hi - tol, part(0.75), part(0.5), part(0.25), lo + tol];
    let mut out: Vec<crate::root::Section> = [hi, part(0.75), part(0.5), part(0.25), lo].iter().map(|&h| crate::root::Section { at: c.point + c.axis * h, pull: 0.0, across: Vec3::ZERO, bend: Vec3::ZERO }).collect();
    for e in (0..a.elements()).filter(|&e| s.body_of(e) == body) {
        let cell = a.cell(e);
        let h: Vec<f64> = cell.iter().map(|&n| height(a.nodes[n])).collect();
        let (low, high) = h.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, k), x| (l.min(*x), k.max(*x)));
        if !from.iter().any(|&f| low < f && high >= f) || !cell.iter().all(|&n| inside(a.nodes[n])) {
            continue;
        }
        let ke = element::stiffness(a.order, &a.coords(e), d.at(e), e, s.tol)?;
        let free = crate::thermal::force(a.order, &a.coords(e), d.at(e), warm, e, s.tol)?;
        let x: Vec<f64> = cell.iter().flat_map(|&n| arr(at(u, n))).collect();
        for (k, &n) in cell.iter().enumerate() {
            let v: [f64; 3] = core::array::from_fn(|i| dot(&ke.k[(3 * k + i) * ke.n..(3 * k + i + 1) * ke.n], &x) - free[3 * k + i]);
            let v = Vec3::new(v[0], v[1], v[2]);
            for (sec, _) in out.iter_mut().zip(&from).filter(|(_, f)| low < **f && high >= **f && h[k] >= **f) {
                sec.pull += v.dot(c.axis);
                sec.across = sec.across + (v - c.axis * v.dot(c.axis));
                let turn = (a.nodes[n] - sec.at).cross(v);
                sec.bend = sec.bend + (turn - c.axis * turn.dot(c.axis));
            }
        }
    }
    Ok((2.0 * c.radius, Some(out)))
}

/// THE WALK over the steps: `k` the whole's stiffness, assembled, `fr` the study's frames (what its moved supports move is each [`Put`]'s).
#[allow(clippy::too_many_arguments)]
pub(crate) fn walk(s: &Study, a: &Active, fr: &Frames, d: &Mats, c: &Contacts, k: SymCsr, w: &Walk, base: usize, peak: usize, watch: &mut dyn FnMut(Progress) -> bool) -> Result<Walked, FeaError> {
    const F: usize = core::mem::size_of::<f64>();
    let n = k.n();
    let np = c.pairs.len();
    let stopped = FeaError::Stopped { stage: Stage::Reducing };
    let too = |bytes: usize| FeaError::TooLarge { elements: a.elements(), dofs: n, bytes, budget: s.budget };
    let all = vec![true; np];
    if let Some(e) = c.loose(a, fr, &all, &[], s.tol) {
        return Err(e);
    }
    // A corner two supports hold straight across the face cannot part.
    let parts = |i: usize| c.moves(i) && c.pairs[i].q.is_some_and(|q| (on(&q, c.pairs[i].n) - c.pairs[i].n).mag() <= 1e-9);
    let corners: Vec<usize> = (0..np).filter(|&i| parts(i)).collect();
    if corners.len() > w.most {
        return Err(FeaError::JointTooLarge { corners: corners.len(), most: w.most });
    }
    // K, and the vectors of a step, about twelve, or of a block of back-solves: three each and as much again twice.
    let held = base.saturating_add(SymCsr::csr_bytes(n, k.nnz())).saturating_add(n.saturating_mul((12.max(5 * BLOCK) + 2 * w.bolts.len() + w.steps.len()) * F));
    let square = 9 * corners.len() * corners.len() * F;
    if held.saturating_add(square) > s.budget {
        return Err(too(held.saturating_add(square)));
    }
    let ties = c.ties(&all, &[]);
    let mean = (0..n).map(|r| k.row(r).1[0]).sum::<f64>() / n as f64;
    let mut jumps = vec![0.0f64; n];
    ties.add.iter().for_each(|(i, v)| put(&mut jumps, *i, *v));
    // What each step sets the nodes to, and the forces that leaves: f - K set.
    let mut lift = 0.0;
    let mut given = |p: &Put| -> Result<(Vec<f64>, Vec<f64>), FeaError> {
        let set = p.moved.as_ref().map_or_else(|| jumps.clone(), |m| ties.whole(m));
        let mut y = vec![0.0f64; n];
        k.mul(&set, &mut y)?;
        lift = f64::max(lift, (0..n / 3).map(|i| at(&y, i).mag()).sum());
        Ok((set, p.f.iter().zip(&y).map(|(f, y)| f - y).collect()))
    };
    let steps = w.steps.iter().map(&mut given).collect::<Result<Vec<_>, _>>()?;
    let off = w.off.map(&mut given).transpose()?;
    // Each bolt's unit shortening as a load.
    let mut units: Vec<Vec<f64>> = Vec::new();
    for (b, axis) in w.bolts {
        let one = Warm::MADE.pulled(shorter(*axis));
        let mut q = vec![0.0f64; n];
        for e in (0..a.elements()).filter(|&e| s.body_of(e) == b.body) {
            let fe = crate::thermal::force(a.order, &a.coords(e), d.at(e), &one, e, s.tol)?;
            a.cell(e).iter().enumerate().for_each(|(j, &i)| put(&mut q, i, Vec3::new(fe[3 * j], fe[3 * j + 1], fe[3 * j + 2])));
        }
        units.push(q);
    }
    // THE ONE FACTOR, everything pressed: solved with all of it on, for the solve's own figures.
    let (small, bytes) = c.reduced(&k, &ties, &[], mean, s.budget - held - square, &|b| too(held.saturating_add(b)))?;
    let mut rhs = steps[steps.len() - 1].1.clone();
    units.iter().for_each(|q| rhs.iter_mut().zip(q).for_each(|(r, q)| *r += 1e-3 * q));
    ties.gather(&mut rhs);
    let direct = Study { road: Road::Envelope, ..s.clone() };
    let still = Frames { nodes: fr.nodes.clone(), faces: Default::default(), moved: None, fits: Vec::new() };
    let mut sv = solve::on_k(&direct, a, &still, small, &rhs, held, peak, &ties.empty, watch)?;
    let factor = sv.factor.take().ok_or(FeaError::NoLoad)?;
    let profile = factor.profile();
    let mut joint = Reduced { c, k: &k, factor, ties, jumps, parts: Vec::new(), pulls: Vec::new(), small: Small { n: 0, s: Vec::new(), blocks: Vec::new() }, cuts: Vec::new(), units: Vec::new(), of_parting: Vec::new(), of_short: Vec::new() };
    for (q, (b, axis)) in units.into_iter().zip(w.bolts) {
        let x = joint.under(&q)?.1;
        let u = joint.carry(&x);
        let mid = crate::cylinder::cylinder(s.parts.map_or(s.mesh, |p| p.bodies[b.body].mesh), &b.face, s.tol)?.point;
        joint.cuts.push(cut(s, a, d, b.body, *axis, mid, q, &u)?);
    }
    // THE COLUMNS.
    let gathered: Vec<[Vec<f64>; 3]> = joint
        .cuts
        .iter()
        .map(|x| {
            core::array::from_fn(|i| {
                let mut v = vec![0.0f64; n];
                x.reads[i].iter().for_each(|(j, w)| put(&mut v, *j, *w));
                joint.ties.gather(&mut v);
                v
            })
        })
        .collect();
    joint.of_parting = joint.cuts.iter().map(|_| Default::default()).collect();
    let mut rows: Vec<Vec<f64>> = Vec::new();
    // Every way every corner parts, what follows it, and its forces; answered a block at a time.
    let mut ways: Vec<Few> = Vec::new();
    for &i in &corners {
        let p = &c.pairs[i];
        let mut but = all.clone();
        but[i] = false;
        let t = c.ties(&but, &[]);
        let mut dirs = vec![p.n];
        let second = p.edge.map(|e| e.0);
        let edge = second.is_some_and(|m| p.q.is_some_and(|q| (on(&q, m) - m).mag() <= 1e-9));
        dirs.extend(second.filter(|_| edge));
        if !c.slides(p) {
            for e in [Vec3::X, Vec3::Y, Vec3::Z] {
                let v = dirs.iter().fold(on(&p.q.unwrap_or(NIL), e), |v, o| v - *o * v.dot(*o));
                if v.mag() > 1e-6 {
                    dirs.push(v * (1.0 / v.mag()));
                }
            }
        }
        joint.small.blocks.push(Block { pair: i, first: ways.len(), ways: dirs.clone(), edge, mu: c.rubs(i) });
        for way in dirs {
            // The corner's follower moves so, and the mid nodes beside it by half (the gap stays linear).
            let (follower, by) = (p.slave(), way * p.sign());
            let mut part: Few = if t.rows.contains_key(&follower) { Vec::new() } else { vec![(follower, by)] };
            for (j, row) in &t.rows {
                part.extend(row.iter().filter(|x| x.0 == follower).map(|x| (*j, on(&x.1, by))));
            }
            ways.push(part);
        }
    }
    let work = 2.0 * ways.len() as f64 * profile as f64;
    let count = ways.len();
    let mut ways = ways.into_iter();
    while joint.parts.len() < count {
        if !watch(Progress { stage: Stage::Reducing, fraction: Some(joint.parts.len() as f64 / count as f64), work: Some(work) }) {
            return Err(stopped);
        }
        let some: Vec<Few> = ways.by_ref().take(BLOCK).collect();
        let (mut pushes, mut gathered_in) = (Vec::new(), Vec::new());
        for part in &some {
            let mut v = vec![0.0f64; n];
            part.iter().for_each(|(j, x)| put(&mut v, *j, *x));
            let mut y = vec![0.0f64; n];
            k.mul(&v, &mut y)?;
            v.copy_from_slice(&y);
            joint.ties.gather(&mut v);
            pushes.push(y);
            gathered_in.push(v);
        }
        let answers = joint.factor.solve_all(&gathered_in)?;
        for (((part, y), v), x) in some.into_iter().zip(&pushes).zip(&gathered_in).zip(&answers) {
            let pull: Few = (0..n / 3).map(|j| (j, at(v, j))).filter(|x| x.1 != Vec3::ZERO).collect();
            let mut row: Vec<f64> = joint.parts.iter().zip(&joint.pulls).map(|(p, q)| along(p, y) - along(q, x)).collect();
            row.push(along(&part, y) - along(&pull, x));
            rows.push(row);
            for ((m, cut), g) in joint.of_parting.iter_mut().zip(&joint.cuts).zip(&gathered) {
                for i in 0..3 {
                    let whole: f64 = part.iter().map(|(j, x)| cut.reads[i].binary_search_by_key(j, |r| r.0).map_or(0.0, |r| cut.reads[i][r].1.dot(*x))).sum();
                    m[i].push(whole - dot(&g[i], x));
                }
            }
            joint.parts.push(part);
            joint.pulls.push(pull);
        }
    }
    let m = joint.parts.len();
    joint.small.n = m;
    joint.small.s = (0..m).flat_map(|i| (0..m).map(|j| if i >= j { rows[i][j] } else { rows[j][i] }).collect::<Vec<_>>()).collect();
    drop(rows);
    let few = |v: &[Few]| v.iter().map(|x| x.capacity() * core::mem::size_of::<(usize, Vec3)>()).sum::<usize>();
    let bytes = held.saturating_add(bytes.max(joint.factor.bytes())).saturating_add(square).saturating_add(few(&joint.parts)).saturating_add(few(&joint.pulls));
    if bytes > s.budget {
        return Err(too(bytes));
    }
    for x in &joint.cuts {
        joint.units.push(joint.under(&x.unit)?);
    }
    joint.of_short = (0..joint.cuts.len()).map(|j| joint.units.iter().enumerate().map(|(i, u)| core::array::from_fn(|w| dot(&gathered[j][w], &u.1) - if i == j { joint.cuts[j].own[w] } else { 0.0 })).collect()).collect();

    // THE STEPS.
    let count = joint.cuts.len();
    // On the way to rest a corner may go further than the answer may ([`MOST_SLIDE`], read on it): one gone by the face's own width is lost.
    let slide = |b: usize| c.width[c.pairs[joint.small.blocks[b].pair].contact];
    let size = support::centre(a).1;
    let mut short = vec![0.0f64; count];
    let (mut parted, mut force) = (vec![0.0f64; m], vec![0.0f64; m]);
    let mut history = History { bolts: Vec::new(), steps: Vec::new(), corners: corners.len(), sweeps: Vec::new(), rounds: 0, let_go: Vec::new(), parts: 1, creeps: None };
    let mut carried: Vec<Vec<[f64; 3]>> = Vec::new();
    let of = steps.len();
    // What a step's end asks of each corner, and what each cut reads of it, everything pressed and no bolt shortened.
    type Ask = (Vec<f64>, Vec<[f64; 3]>);
    let ask = |(set, f): &(Vec<f64>, Vec<f64>), put: &Put| -> Result<Ask, FeaError> {
        let (bare, x) = joint.under(f)?;
        let mut fixed: Vec<[f64; 3]> = (0..count).map(|j| core::array::from_fn(|w| dot(&gathered[j][w], &x) + along(&joint.cuts[j].reads[w], set))).collect();
        for ((r, cut), (b, _)) in fixed.iter_mut().zip(&joint.cuts).zip(w.bolts).filter(|x| put.warm[x.1.0.body] != Warm::MADE) {
            let own = cut.warmth(s, a, d, b.body, &put.warm[b.body])?;
            r.iter_mut().zip(own).for_each(|(r, o)| *r -= o);
        }
        Ok((bare, fixed))
    };
    // One step from where the joint stands: `live` the bolts tightened in it. Where it began, the forces it ended with.
    let mut go = |step: usize, (cap, leap): (usize, usize), (bare, fixed): &Ask, live: &[usize], short: &mut [f64], parted: &mut Vec<f64>, force: &mut Vec<f64>| -> Result<Went, FeaError> {
        let start = parted.clone();
        let mut sweeps = 0;
        // The shortenings by Broyden's rule: on the corners as they stand the pull is straight in them.
        live.iter().for_each(|&j| short[j] = w.bolts[j].0.force / joint.of_short[j][j][0].max(f64::MIN_POSITIVE));
        let mut slope: Vec<Vec<f64>> = live.iter().map(|&i| live.iter().map(|&j| joint.of_short[i][j][0]).collect()).collect();
        let mut last: Option<(Vec<f64>, Vec<f64>)> = None;
        for _ in 0..MOST_TURNS {
            let b: Vec<f64> = (0..m).map(|i| bare[i] + short.iter().zip(&joint.units).map(|(e, u)| e * u.0[i]).sum::<f64>()).collect();
            let done = joint.small.sweep(&b, &start, &slide, size, cap, leap, parted, force, &mut |now| watch(Progress { stage: Stage::Stepping { step, of, sweeps: sweeps + now }, fraction: None, work: None }));
            let about = |b: usize| c.list[c.pairs[joint.small.blocks[b].pair].contact];
            sweeps += match done {
                Swept::Still(x) => x,
                Swept::Stopped => return Err(FeaError::Stopped { stage: Stage::Stepping { step, of, sweeps } }),
                Swept::Going(over, rises) => {
                    // Only a body that nothing but its contacts hold can go off them.
                    if let (Some(_), Some(FeaError::ContactLoose { body, .. })) = (rises, c.loose(a, fr, &vec![false; np], &[], s.tol)) {
                        return Err(FeaError::ContactLifts { body });
                    }
                    return Err(match over {
                        Some((b, by)) => FeaError::ContactSlips { bodies: about(b).bodies, mu: about(b).mu.unwrap_or(0.0), by: Some(by) },
                        None => FeaError::JointNotSettled { step, sweeps: cap },
                    });
                }
                Swept::Slid(b) => return Err(FeaError::ContactSlips { bodies: about(b).bodies, mu: about(b).mu.unwrap_or(0.0), by: None }),
                // Shortened again and again without a pull, a bolt draws its faces apart: it is the bolt that fails, not what it left.
                Swept::Lifted(b) => {
                    return Err(match &last {
                        Some((_, got)) => FeaError::BoltNotReached { body: w.bolts[live[0]].0.body, asked: w.bolts[live[0]].0.force, got: got[0] },
                        None => FeaError::ContactLifts { body: about(b).bodies[1] },
                    });
                }
            };
            let reads: Vec<[f64; 3]> = (0..count)
                .map(|j| core::array::from_fn(|w| fixed[j][w] + dot(&joint.of_parting[j][w], parted) + short.iter().zip(&joint.of_short[j]).map(|(e, r)| e * r[w]).sum::<f64>()))
                .collect();
            let miss: Vec<f64> = live.iter().map(|&j| w.bolts[j].0.force - reads[j][0]).collect();
            if live.iter().zip(&miss).all(|(&j, x)| libm::fabs(*x) <= REACHED * w.bolts[j].0.force) {
                return Ok(Went { start, reads, sweeps, asked: b.iter().map(|x| libm::fabs(*x)).fold(0.0, f64::max) });
            }
            let (now, got): (Vec<f64>, Vec<f64>) = live.iter().map(|&j| (short[j], reads[j][0])).unzip();
            if let Some((before, had)) = &last {
                let by: Vec<f64> = now.iter().zip(before).map(|(a, b)| a - b).collect();
                let long = dot(&by, &by);
                if long > 0.0 {
                    for (i, row) in slope.iter_mut().enumerate() {
                        let off = (got[i] - had[i] - dot(row, &by)) / long;
                        row.iter_mut().zip(&by).for_each(|(s, b)| *s += off * b);
                    }
                }
            }
            let next = straight(slope.clone(), &miss).ok_or(FeaError::BoltNotReached { body: w.bolts[live[0]].0.body, asked: w.bolts[live[0]].0.force, got: got[0] })?;
            live.iter().zip(&next).for_each(|(&j, x)| short[j] += x);
            last = Some((now, got));
        }
        let j = live.first().copied().unwrap_or(0);
        Err(FeaError::BoltNotReached { body: w.bolts[j].0.body, asked: w.bolts[j].0.force, got: last.map_or(0.0, |x| x.1[0]) })
    };
    let (mut start, mut asked) = (Vec::new(), 0.0f64);
    for (i, x) in steps.iter().enumerate() {
        let live: Vec<usize> = (0..count).filter(|&j| w.bolts[j].0.step == i + 1).collect();
        let x = go(i + 1, (w.sweeps, FIRST_LEAP), &ask(x, &w.steps[i])?, &live, &mut short, &mut parted, &mut force)?;
        history.steps.push(joint.seen(&x.start, &parted, &force));
        history.sweeps.push(x.sweeps);
        carried.push(x.reads);
        (start, asked) = (x.start, x.asked);
    }
    // THE SWING, round after round until both its ends come back to where they were.
    let mut other = None;
    let mut loose: Vec<[f64; 3]> = Vec::new();
    // What a swing comes to rest in: both its ends, and the rounds and the parts it took.
    struct Rest {
        on: (Went, Vec<f64>, Vec<f64>),
        off: (Went, Vec<f64>, Vec<f64>),
        rounds: usize,
        gone: Vec<usize>,
        creeps: Option<Creep>,
    }
    if let (Some(x), Some(put)) = (&off, w.off) {
        // How far the furthest of the corners pressed at one end of the swing went from round to round there, along the face and off it, as a
        // force; its contact, and how far in mm.
        let about = |q: &Block| c.pairs[q.pair].contact;
        let walked = |was: &[f64], now: &[f64], force: &[f64], gone: &[usize]| -> (f64, usize, f64) {
            let mut most = (0.0f64, 0, 0.0);
            for (k, q) in joint.small.blocks.iter().enumerate().filter(|(_, q)| q.mu.is_some() && !gone.contains(&about(q)) && q.pressed(now, force).1 > 0.0) {
                let far = libm::sqrt((q.first..q.first + q.ways.len()).map(|i| (now[i] - was[i]) * (now[i] - was[i])).sum::<f64>());
                let stiff = joint.small.row(q.first)[q.first];
                if far * stiff > most.0 {
                    most = (far * stiff, k, far);
                }
            }
            most
        };
        let ends = [ask(&steps[of - 1], &w.steps[of - 1])?, ask(x, put)?];
        // From one end to the other, in `parts`; the last part's own.
        let mut stroke = |to: usize, parts: usize, parted: &mut Vec<f64>, force: &mut Vec<f64>| -> Result<Went, FeaError> {
            // A small part is a small change: where it leads is soon seen.
            let leap = if parts > 1 { 2 } else { FIRST_LEAP };
            for k in 1..parts {
                let share = k as f64 / parts as f64;
                let mix = |a: f64, b: f64| a + share * (b - a);
                let (a, b) = (&ends[1 - to], &ends[to]);
                let bare = a.0.iter().zip(&b.0).map(|(a, b)| mix(*a, *b)).collect();
                let fixed = a.1.iter().zip(&b.1).map(|(a, b)| core::array::from_fn(|i| mix(a[i], b[i]))).collect();
                let stood = (parted.clone(), force.clone());
                match go(of, (w.sweeps.min(ON_THE_WAY), leap), &(bare, fixed), &[], &mut short, parted, force) {
                    Ok(_) => {}
                    Err(e @ FeaError::Stopped { .. }) => return Err(e),
                    Err(_) => (*parted, *force) = stood,
                }
            }
            go(of, (w.sweeps, leap), &ends[to], &[], &mut short, parted, force)
        };
        // How far the furthest of contact `ci`'s rubbing corners goes along the face from one end of the swing to the other (mm).
        let strokes = |ci: usize, d: [&[f64]; 2]| -> f64 {
            joint.small.blocks.iter().filter(|q| q.mu.is_some() && about(q) == ci).map(|q| libm::sqrt((q.first + 1..q.first + q.ways.len()).map(|i| (d[0][i] - d[1][i]) * (d[0][i] - d[1][i])).sum::<f64>())).fold(0.0, f64::max)
        };
        // A rubbing corner pressed at one end and not at the other.
        let lands = |d: [&[f64]; 2], l: [&[f64]; 2]| joint.small.blocks.iter().any(|q| q.mu.is_some() && (q.pressed(d[0], l[0]).1 > 0.0) != (q.pressed(d[1], l[1]).1 > 0.0));
        let apart = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| libm::fabs(x - y)).fold(0.0, f64::max);
        // The whole swing from where the last step left the joint, in so many parts; None: in one part, where faces land.
        let mut swung = |parts: usize, mut parted: Vec<f64>, mut force: Vec<f64>| -> Result<Option<Rest>, FeaError> {
            let mut before: Option<[Vec<f64>; 3]> = None;
            let (mut went, mut alike) = (0.0f64, 0usize);
            for round in 1..=MOST_ROUNDS {
                let (on_force, on_place) = (force.clone(), parted.clone());
                let from = stroke(1, parts, &mut parted, &mut force)?;
                let (away, off_force) = (parted.clone(), force.clone());
                let back = stroke(0, parts, &mut parted, &mut force)?;
                let swing = apart(&force, &off_force);
                let moved = before.as_ref().map_or(f64::INFINITY, |b| apart(&b[1], &off_force).max(apart(&on_force, &force)));
                let held = |ci: usize, d: &[f64], l: &[f64]| joint.small.blocks.iter().filter(|q| about(q) == ci).map(|q| q.pressed(d, l).1).sum::<f64>();
                let gone: Vec<usize> = (0..c.list.len())
                    .filter(|&i| c.list[i].mu.is_some())
                    .filter(|&i| {
                        let (a, b) = (held(i, &parted, &force), held(i, &away, &off_force));
                        a.min(b) <= LETS_GO * a.max(b)
                    })
                    .collect();
                // Where a contact lets go whole there is no way to follow: what hangs loose is held by nothing on it, and the ends are all there is.
                if parts == 1 && gone.is_empty() && lands([&away, &parted], [&off_force, &force]) {
                    return Ok(None);
                }
                let there = before.as_ref().map(|b| walked(&b[2], &away, &off_force, &gone));
                let here = walked(&on_place, &parted, &force, &gone);
                let on = there.filter(|x| x.0 > here.0).unwrap_or(here);
                let big = force.iter().chain(&off_force).map(|x| libm::fabs(*x)).fold(back.asked.max(from.asked), f64::max);
                before = Some([on_force, off_force.clone(), away.clone()]);
                alike = if there.is_some() && on.0 > ROUNDING * big && libm::fabs(on.0 - went) <= SAME * on.0 { alike + 1 } else { 0 };
                went = on.0;
                let walks = there.is_some() && (on.0 > STANDS * big || alike > 0);
                if moved <= REPEATS * swing && !walks {
                    return Ok(Some(Rest { on: (back, parted, force), off: (from, away, off_force), rounds: round, gone, creeps: None }));
                }
                if round == MOST_ROUNDS || alike == ALIKE {
                    let ci = about(&joint.small.blocks[on.1]);
                    let stroke = strokes(ci, [&parted, &away]);
                    if alike == ALIKE && moved <= REPEATS * swing && on.2 <= CREEPS * stroke {
                        let creeps = Some(Creep { contact: ci, read: on.2, stroke });
                        return Ok(Some(Rest { on: (back, parted, force), off: (from, away, off_force), rounds: round, gone, creeps }));
                    }
                    let on = walks.then(|| (c.list[ci].bodies, on.2));
                    return Err(FeaError::SwingNotSettled { rounds: round, off: moved / swing, on, steady: alike == ALIKE, by: 0.0, stroke });
                }
            }
            Err(FeaError::SwingNotSettled { rounds: MOST_ROUNDS, off: 0.0, on: None, steady: false, by: 0.0, stroke: 0.0 })
        };
        // How far two goes of the swing are apart, as a share of what they say.
        let tells = |a: &Result<Rest, FeaError>, b: &Result<Rest, FeaError>| -> f64 {
            let share = |x: f64, y: f64, least: f64| if x == y { 0.0 } else { libm::fabs(x - y) / libm::fabs(y).max(least) };
            match (a, b) {
                (Ok(a), Ok(b)) => {
                    let mut most = 0.0f64;
                    for (a, b) in [(&a.on, &b.on), (&a.off, &b.off)] {
                        most = most.max(apart(&a.2, &b.2) / b.2.iter().map(|x| libm::fabs(*x)).fold(f64::MIN_POSITIVE, f64::max));
                        for (j, (x, y)) in a.0.reads.iter().zip(&b.0.reads).enumerate() {
                            let least = 0.01 * w.bolts[j].0.force;
                            most = most.max(share(x[0], y[0], least)).max(share(libm::hypot(x[1], x[2]), libm::hypot(y[1], y[2]), least));
                        }
                    }
                    most
                }
                (Err(FeaError::SwingNotSettled { on: Some((_, x)), .. }), Err(FeaError::SwingNotSettled { on: Some((_, y)), .. })) => share(*x, *y, f64::MIN_POSITIVE),
                _ => f64::INFINITY,
            }
        };
        let mut parts = 1;
        let rest = match swung(1, parted.clone(), force.clone())? {
            Some(x) => x,
            None => {
                let mut last: Option<Result<Rest, FeaError>> = None;
                parts = PARTS;
                loop {
                    let now = match swung(parts, parted.clone(), force.clone()) {
                        Err(e) if !matches!(e, FeaError::SwingNotSettled { steady: true, .. }) => return Err(e),
                        x => x.map(|x| x.expect("only one part is too few")),
                    };
                    let by = last.as_ref().map_or(f64::INFINITY, |x| tells(x, &now));
                    if by <= PARTS_TELL {
                        break now?;
                    }
                    if parts == MOST_PARTS {
                        // It walks whichever way it is gone through, and only how far is not known so closely.
                        return Err(match now {
                            Err(FeaError::SwingNotSettled { rounds, off, on, steady, stroke, .. }) if by.is_finite() => FeaError::SwingNotSettled { rounds, off, on, steady, by, stroke },
                            _ => FeaError::SwingPartsTell { parts, by },
                        });
                    }
                    last = Some(now);
                    parts *= 2;
                }
            }
        };
        (history.rounds, history.let_go, history.parts, history.creeps) = (rest.rounds, rest.gone, parts, rest.creeps);
        loose.clone_from(&rest.off.0.reads);
        (parted, force) = (rest.on.1, rest.on.2);
        (start, asked) = (rest.on.0.start, rest.on.0.asked);
        history.steps[of - 1] = joint.seen(&start, &parted, &force);
        carried[of - 1] = rest.on.0.reads;
        other = Some((rest.off.0.start, rest.off.1, rest.off.2, rest.off.0.asked));
    }
    history.bolts = (0..count)
        .map(|j| {
            let (b, x) = (&w.bolts[j].0, &joint.cuts[j]);
            BoltResult { body: b.body, axis: x.axis, asked: b.force, step: b.step, short: short[j], at: x.at, forces: carried.iter().map(|r| r[j][0]).collect(), across: carried.iter().map(|r| libm::hypot(r[j][1], r[j][2])).collect(), other: loose.get(j).map(|r| r[0]), d: 0.0, shank: None }
        })
        .collect();
    let stand = |(set, f): &(Vec<f64>, Vec<f64>), p: &Put, start: &[f64], parted: &[f64], force: &[f64], asked: f64| -> Result<Stand, FeaError> {
        let pulled = |f: &[f64]| -> Vec<f64> { (0..n).map(|i| f[i] + short.iter().zip(&joint.cuts).map(|(e, x)| e * x.unit[i]).sum::<f64>()).collect() };
        let u = joint.whole(&pulled(f), set, parted)?;
        joint.stand(u, &p.f, &pulled(&p.f), start, parted, force, asked)
    };
    let last = stand(&steps[of - 1], &w.steps[of - 1], &start, &parted, &force, asked)?;
    let off = match (&off, w.off, &other) {
        (Some(x), Some(p), Some((from, away, force, asked))) => Some(stand(x, p, from, away, force, *asked)?),
        _ => None,
    };
    sv.lift += lift;
    sv.bytes = peak.max(bytes);
    drop(joint);
    sv.k = k;
    Ok(Walked { solved: sv, last, off, history })
}

/// m x = r, dense, by elimination with the largest first; None where it has no answer.
fn straight(mut a: Vec<Vec<f64>>, r: &[f64]) -> Option<Vec<f64>> {
    let n = r.len();
    let mut x = r.to_vec();
    for i in 0..n {
        let p = (i..n).max_by(|&p, &q| libm::fabs(a[p][i]).total_cmp(&libm::fabs(a[q][i])))?;
        a.swap(i, p);
        x.swap(i, p);
        let (top, under) = a.split_at_mut(i + 1);
        let top = &top[i];
        if !(libm::fabs(top[i]) > 0.0) {
            return None;
        }
        for (j, row) in under.iter_mut().enumerate() {
            let f = row[i] / top[i];
            if f != 0.0 {
                row[i..].iter_mut().zip(&top[i..]).for_each(|(x, t)| *x -= f * t);
                x[i + 1 + j] -= f * x[i];
            }
        }
    }
    for i in (0..n).rev() {
        x[i] = (x[i] - dot(&a[i][i + 1..], &x[i + 1..])) / a[i][i];
    }
    Some(x)
}

impl Reduced<'_> {
    /// The answer `u` read on itself: what each corner carries from K u − f (`with` the loads and the bolts' shortening, `f` the loads alone),
    /// and the contact's law on it, `force` what the small problem gave.
    #[allow(clippy::too_many_arguments)]
    fn stand(&self, u: Vec<f64>, f: &[f64], with: &[f64], start: &[f64], parted: &[f64], force: &[f64], asked: f64) -> Result<Stand, FeaError> {
        let c = self.c;
        let mut closed = vec![true; c.pairs.len()];
        let mut slides = vec![false; c.pairs.len()];
        let big = self.small.blocks.iter().map(|q| q.pressed(parted, force).1).fold(asked, f64::max);
        for q in &self.small.blocks {
            closed[q.pair] = q.pressed(parted, force).1 > 0.0;
        }
        let mut z = c.read(&closed, &[], &u, &pushed(self.k, &u, with)?);
        let mut second = BTreeMap::new();
        for q in self.small.blocks.iter().filter(|q| q.edge) {
            // Read as the others are, on two faces: what presses each, what is left along them, the gap of the one that does not press.
            let (i, p, o, on) = (q.pair, &c.pairs[q.pair], q.first, q.pressed(parted, force).0);
            let whole = p.n * z.force[i] + z.hold[i];
            let gap = at(&u, p.b) - at(&u, p.a) - p.n * p.j;
            let l: Vec<f64> = q.ways.iter().map(|w| whole.dot(*w)).collect();
            let g: Vec<f64> = q.ways.iter().map(|w| gap.dot(*w)).collect();
            let stiff = self.small.row(o)[o];
            let press: f64 = (0..2).filter(|&k| on[k]).map(|k| l[k]).sum();
            let off_ways: Vec<usize> = (0..l.len()).filter(|&k| !on[k]).collect();
            let t = libm::sqrt(off_ways.iter().map(|&k| l[k] * l[k]).sum::<f64>());
            let by = libm::sqrt(off_ways.iter().map(|&k| (g[k] - start[o + k]) * (g[k] - start[o + k])).sum::<f64>());
            let mu = q.mu.unwrap_or(0.0);
            let slid = closed[i] && by * stiff > friction::OFF_REL * big;
            slides[i] = slid && libm::fabs(t - mu * press) <= friction::OFF_REL * big;
            let mut off = if closed[i] { t - mu * press } else { 0.0 };
            for k in 0..2 {
                off = off.max(if on[k] { (-l[k]).max(libm::fabs(g[k]) * stiff) } else { -g[k] * stiff });
            }
            if slides[i] {
                off = off.max(off_ways.iter().map(|&k| l[k] * (g[k] - start[o + k])).sum::<f64>() / by);
            }
            if off > friction::OFF_REL * big {
                return Err(FeaError::JointOffLaw { off: off / big });
            }
            z.force[i] = if on[0] { l[0] } else { 0.0 };
            z.gap[i] = g[0];
            z.hold[i] = off_ways.iter().fold(Vec3::ZERO, |v, &k| v + q.ways[k] * l[k]);
            second.insert(i, (if on[1] { l[1] } else { 0.0 }, g[1]));
        }
        for q in self.small.blocks.iter().filter(|q| !q.edge) {
            let (i, p) = (q.pair, &c.pairs[q.pair]);
            let now = c.slid(i, &u);
            let begun = (1..q.ways.len()).fold(Vec3::ZERO, |v, w| v + q.ways[w] * start[q.first + w]);
            let (by, t) = (now - begun, z.hold[i]);
            // A slip worth no force is the rounding of a corner that sticks.
            let slid = by.mag() * self.small.row(q.first)[q.first] > friction::OFF_REL * big;
            slides[i] = closed[i] && q.mu.is_some() && slid && libm::fabs(t.mag() - q.mu.unwrap_or(0.0) * z.force[i]) <= friction::OFF_REL * big;
            let off = if !closed[i] {
                -z.gap[i] * self.small.row(q.first)[q.first]
            } else {
                let past = q.mu.map_or(0.0, |mu| (t.mag() - mu * z.force[i]).max(if slides[i] { t.dot(by) / by.mag() } else { 0.0 }));
                (-z.force[i]).max(past).max(libm::fabs((at(&u, p.b) - at(&u, p.a)).dot(p.n) - p.j) * self.small.row(q.first)[q.first])
            };
            if off > friction::OFF_REL * big {
                return Err(FeaError::JointOffLaw { off: off / big });
            }
        }
        // With friction a corner's push along the face is read against its own slide.
        for i in 0..c.pairs.len() {
            if c.list[c.pairs[i].contact].mu.is_some() {
                z.side[i] = if closed[i] { z.hold[i] } else { Vec3::ZERO };
            }
        }
        // The shortening pushes each node of its bolt and adds to nothing.
        z.push.iter_mut().zip(with.iter().zip(f)).for_each(|(p, (w, f))| *p += w - f);
        Ok(Stand { u, settled: Settled { push: z.push, force: z.force, side: z.side, slides, gap: z.gap, closed, second, passes: 1, reused: 0, apart: 0.0 } })
    }
}
