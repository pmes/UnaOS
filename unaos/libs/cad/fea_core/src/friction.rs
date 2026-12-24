// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: COULOMB'S FRICTION ON A CONTACT (FEA-COULOMB, LEDGER SR1795, closing SR1737): a pressed
//! corner holds along the face with at most mu times what presses it, and slides past that.
//!
//! * A CORNER STICKS, which is crate::contact's gripping corner, tied whole, or SLIDES: tied across the face, and held by mu N along
//!   one direction, against its slip.
//! * THE RULE, read after every pass: tau = T − r d, T what friction holds it with now, d its slip, r the two nodes' own stiffness (it
//!   steers the passes and is not in the answer). It sticks while |tau| <= mu N, or where it slid along friction's own push; else it
//!   slides along tau with the N just read.
//! * THE SPRING. A push of mu N against a slip turns with the slip, so it resists turning by mu N / |d|, the stiffer the less it slides.
//!   On the right-hand side alone that is answered a pass late and swings for ever (SR1737's cause): here it is in the matrix,
//!   (mu N r / (|tau| − mu N)) (I − n nᵀ − t tᵀ), symmetric and never negative.
//! * WHERE ONLY SLIDING CORNERS WOULD HOLD A BODY, each is held back a little along its own push too ([`SOFT`]), from where it was. The
//!   answer needs that to have faded: a body friction can hold comes to rest, one it cannot goes on sliding ([`FeaError::ContactSlips`]).
//! * SETTLED: no corner changes its state, and Coulomb's law read again on the answer is off by at most [`OFF_REL`].
//!
//! ONE LOADING: everything is put on once and together. With friction the order can matter; no history is in it.

use super::*;

/// How far (of the largest force on any corner) a corner's friction may be off the law in a settled answer.
pub const OFF_REL: f64 = 1e-6;
/// How stiffly a sliding corner is held back along its own push, of its stiffness across it, where nothing else holds the body. MEASURED:
/// a block at 1.01 of its slip angle is refused in 11 solves, at 0.999 held in 9 and 17.
const SOFT: f64 = 2e-3;
/// The stiffest that spring is let be, of the nodes' own.
const STIFFEST: f64 = 1e3;

/// A pressed corner that slides: friction holds the second body with `most` (N) along `along`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slip {
    along: Vec3,
    most: f64,
    /// N/mm across `along`; along it, and how far it had slid (mm) when that was set.
    stiff: f64,
    pub soft: f64,
    from: f64,
}

/// Every pair's: None where it sticks, is open or takes no friction; empty where no contact has any.
pub(super) type Slips = Vec<Option<Slip>>;

impl Slip {
    /// Friction not known yet.
    const FREE: Slip = Slip { along: Vec3::X, most: 0.0, stiff: 0.0, soft: 0.0, from: 0.0 };

    /// None: it has none.
    pub fn spring(&self, n: Vec3) -> Option<M3> {
        if self.stiff == 0.0 && self.soft == 0.0 {
            return None;
        }
        let across = plus(&plus(&eye(), &outer(n, n), -1.0), &outer(self.along, self.along), -1.0);
        Some(plus(&plus(&NIL, &across, self.stiff), &outer(self.along, self.along), self.soft))
    }

    /// What holds the second body before it slides further, a load.
    fn push(&self) -> Vec3 {
        self.along * (self.most + self.soft * self.from)
    }

    /// What holds it when it has slid by `d`.
    fn hold(&self, n: Vec3, d: Vec3) -> Vec3 {
        self.push() - self.spring(n).map_or(Vec3::ZERO, |s| on(&s, d))
    }
}

/// What friction does on a contact of the answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rub {
    pub mu: f64,
    /// What it carries, and the most it could where the faces press (N, each summed over the corners).
    pub used: f64,
    pub most: f64,
    /// How much of the pressed face slides (mm²), and by how much at most (mm).
    pub sliding: f64,
    pub far: f64,
    /// FEA-COULOMB-EDGE (SR1796): the part of `used` held at the edges where two faces meet (N); None: the faces meet at none.
    pub edge: Option<f64>,
    /// The place that slides furthest; where none slides, the one that uses the most of what it has, and that share.
    pub worst: Option<(Vec3, f64)>,
}

/// What a pass with friction asks for.
pub(super) struct Asked {
    pub closed: Vec<bool>,
    pub slips: Slips,
    pub settled: bool,
}

impl Contacts {
    /// The coefficient at corner `k`; None where the faces take no friction, or the supports leave it no way to slide.
    pub(super) fn rubs(&self, k: usize) -> Option<f64> {
        let ways = |q: M3| q[0][0] + q[1][1] + q[2][2];
        self.list[self.pairs[k].contact].mu.filter(|_| self.moves(k) && self.pairs[k].q.is_some_and(|q| ways(q) > 1.5))
    }

    /// The state the passes start from: every corner free to slide, or (`stuck`) none.
    pub(super) fn begin(&self, stuck: bool) -> Slips {
        if self.list.iter().all(|c| c.mu.is_none()) {
            return Vec::new();
        }
        (0..self.pairs.len()).map(|k| self.rubs(k).filter(|_| !stuck).map(|_| Slip::FREE)).collect()
    }

    /// Each corner's own stiffness: the two nodes' in a row (N/mm).
    pub(super) fn grade(&self, k: &SymCsr) -> Vec<f64> {
        let own = |i: usize| (0..3).map(|c| k.row(3 * i + c).1[0]).sum::<f64>() / 3.0;
        self.pairs.iter().map(|p| own(p.a) * own(p.b) / (own(p.a) + own(p.b)).max(f64::MIN_POSITIVE)).collect()
    }

    /// How far the second body has slid over the first at pair `k`.
    pub(super) fn slid(&self, k: usize, u: &[f64]) -> Vec3 {
        let p = &self.pairs[k];
        let d = at(u, p.b) - at(u, p.a);
        d - p.n * d.dot(p.n)
    }

    /// `f` with friction's push added: the part that is a load, or (`u`) all of it in the answer.
    pub(super) fn rubbed(&self, slips: &Slips, u: Option<&[f64]>, f: &[f64]) -> Vec<f64> {
        let mut f = f.to_vec();
        for (k, s) in slips.iter().enumerate().filter_map(|(k, s)| Some((k, (*s)?))) {
            let p = &self.pairs[k];
            let t = u.map_or(s.push(), |u| s.hold(p.n, self.slid(k, u)));
            put(&mut f, p.b, t);
            put(&mut f, p.a, -t);
        }
        f
    }

    /// What friction holds the second body with at each corner of the answer.
    pub(super) fn holds(&self, slips: &Slips, z: &State, u: &[f64]) -> Vec<Vec3> {
        (0..self.pairs.len()).map(|k| slips.get(k).copied().flatten().map_or(z.hold[k], |s| s.hold(self.pairs[k].n, self.slid(k, u)))).collect()
    }

    /// The next state from the answer `u`, `z` of this one. `scale` the size of the load solved for.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ask(&self, s: &Study, a: &Active, fr: &Frames, closed: &[bool], slips: &Slips, z: &State, u: &[f64], scale: f64, grade: &[f64]) -> Result<Asked, FeaError> {
        let (pulls, crosses, big) = self.limits(s, z, u, scale);
        let holds = self.holds(slips, z, u);
        let (mut to, mut way) = (closed.to_vec(), slips.clone());
        // The corners that let go: whether they lift, how hard they pull or how far past mu N they are.
        let mut gone: Vec<(bool, f64, usize)> = Vec::new();
        let (mut lifts, mut stays, mut off) = (0, true, 0.0f64);
        for i in (0..self.pairs.len()).filter(|&i| self.moves(i)) {
            if closed[i] && z.force[i] < pulls {
                (to[i], way[i], stays, lifts) = (false, None, false, lifts + 1);
                gone.push((true, -z.force[i], i));
                continue;
            }
            if !closed[i] {
                if z.gap[i] < crosses {
                    (to[i], way[i], stays) = (true, self.rubs(i).map(|_| Slip::FREE), false);
                }
                continue;
            }
            let Some(mu) = self.rubs(i) else { continue };
            let (t, most, d) = (holds[i], mu * z.force[i].max(0.0), slips[i].map_or(Vec3::ZERO, |_| self.slid(i, u)));
            let tau = t - d * grade[i];
            let over = tau.mag() - most;
            let sticks = match slips[i] {
                None => over <= OFF_REL * big,
                Some(_) => over <= 0.0 || most > 0.0 && d.dot(t) > 0.0,
            };
            stays &= sticks == slips[i].is_none();
            if sticks {
                way[i] = None;
                continue;
            }
            let along = tau * (1.0 / tau.mag());
            if slips[i].is_none() {
                gone.push((false, over, i));
            } else {
                off = off.max((along * most - t).mag());
            }
            way[i] = Some(Slip { along, most, stiff: grade[i] * (most / over).min(STIFFEST), soft: 0.0, from: d.dot(along) });
        }
        if self.loose(a, fr, &to, &way, s.tol).is_some() {
            way.iter_mut().flatten().for_each(|x| x.soft = SOFT * x.stiff);
            // A body nothing would press any more is kept by the corners that let go least, as without friction.
            gone.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)));
            let (mut from, mut step) = (0, 1);
            while from < gone.len() && self.loose(a, fr, &to, &way, s.tol).is_some() {
                gone[from..(from + step).min(gone.len())].iter().for_each(|&(_, _, i)| (to[i], way[i]) = (true, slips[i]));
                from += step;
                step *= 2;
            }
        }
        let far = (0..slips.len()).find(|&i| slips[i].is_some_and(|x| x.soft > 0.0) && self.slid(i, u).mag() > MOST_SLIDE * self.width[self.pairs[i].contact]);
        let near = off <= OFF_REL * big;
        // Nothing left to let go, and what is held is held by more than friction has.
        let same = to == closed && way.iter().zip(slips).all(|(x, y)| x.is_some() == y.is_some());
        if let Some(i) = far.or(gone.first().map(|x| x.2).filter(|_| same && near && !stays)) {
            if let (None, 1.., Some(FeaError::ContactLoose { body, .. })) = (far, lifts, self.loose(a, fr, &vec![false; to.len()], &way, s.tol)) {
                return Err(FeaError::ContactLifts { body });
            }
            let c = &self.list[self.pairs[i].contact];
            return Err(FeaError::ContactSlips { bodies: c.bodies, mu: c.mu.unwrap_or(0.0), by: None });
        }
        Ok(Asked { closed: to, slips: way, settled: stays && near })
    }

    /// Contact `ci`'s [`Rub`] in the settled answer.
    pub(super) fn rub(&self, ci: usize, z: &Settled, a: &Active, u: &[f64]) -> Option<Rub> {
        let mu = self.list[ci].mu?;
        let mut out = Rub { mu, used: 0.0, most: 0.0, sliding: 0.0, far: 0.0, edge: None, worst: None };
        for (i, p) in self.pairs.iter().enumerate().filter(|(i, p)| p.contact == ci && z.closed[*i] && self.rubs(*i).is_some()) {
            let two = z.second.get(&i).map_or(0.0, |x| x.0);
            let (t, most) = (z.side[i].mag(), mu * (z.force[i].max(0.0) + two));
            out.used += t;
            if p.edge.is_some() {
                out.edge = Some(out.edge.unwrap_or(0.0) + t);
            }
            out.most += most;
            let share = if most > 0.0 { (t / most).min(1.0) } else { 0.0 };
            let d = self.slid(i, u).mag();
            if z.slides[i] {
                out.sliding += if p.thin[0] { 0.0 } else { p.area };
                if d >= out.far {
                    (out.far, out.worst) = (d, Some((a.nodes[p.a], 1.0)));
                }
            } else if out.sliding == 0.0 && out.worst.is_none_or(|w| share > w.1) {
                out.worst = Some((a.nodes[p.a], share));
            }
        }
        Some(out)
    }
}
