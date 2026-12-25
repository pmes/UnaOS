//! CHARTER: Vug (CODEX §2, 3D) — shared-core: volmesh_core's 3D Delaunay tetrahedralization (VUGVOLGENERAL, LEDGER SR1341).
//!
//! Bowyer-Watson insertion, the 3D form of cdt.rs's 2D road: a tetrahedron arena, `tv[t]` the four vertices with POSITIVE
//! volume ((x1 - x0) . ((x2 - x0) x (x3 - x0)) > 0, i.e. geom_core `orient3d` Negative, sweep.rs `vol_sign` 1), `tn[t][i]`
//! the neighbour across the face opposite vertex i (NONE on the super tetrahedron's hull). A new point is located by a
//! visibility walk (exact `orient3d`), its cavity is every tetrahedron whose circumsphere STRICTLY contains it (exact
//! `insphere`), grown by adjacency from the containing one, and the cavity is replaced by the fan from the point; every
//! fan tetrahedron is checked positive BEFORE anything changes, else `Undecidable` (never a flat or inverted element).
//! Points tied on a circumsphere stay out of the cavity: the result is a Delaunay tetrahedralization (every circumsphere
//! has no vertex strictly inside), one of several when points are cospherical, chosen by the insertion order alone, so
//! the same input in the same order gives the same bits.
//!
//! The first four vertices are a super tetrahedron 10^4 extents away (`SUPER`), so every real point is inside it; the
//! tetrahedra touching it are outside the body (general.rs reads them as depth 0). The arena never grows past `cap`
//! tetrahedra: past it `insert` returns `Full` and nothing changed.

use crate::Refusal;
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;
use geom_core::{Predicate, Vec3, insphere, orient3d};

pub(crate) const NONE: u32 = u32::MAX;
/// The super tetrahedron's distance, in multiples of the points' extent.
const SUPER: f64 = 1.0e4;

/// The sign of the volume of (a, b, c, d): +1 positive, -1 negative, 0 flat (minus Shewchuk's orient3d).
pub(crate) fn vol(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> Result<i8, Refusal> {
    match orient3d(a, b, c, d) {
        Predicate::Negative => Ok(1),
        Predicate::Positive => Ok(-1),
        Predicate::Zero => Ok(0),
        Predicate::Uncertain(_) => Err(Refusal::Undecidable),
    }
}

/// What an insertion did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Insert {
    /// The new vertex's index.
    New(u32),
    /// The point is exactly this existing vertex; nothing changed.
    Duplicate(u32),
    /// The arena's cap would be passed; nothing changed.
    Full,
    /// A constrained insertion's cavity is not star-shaped from the point (a constraint face hides part of it);
    /// nothing changed.
    Blocked,
}

#[derive(Clone)]
pub(crate) struct Del {
    pub pts: Vec<Vec3>,
    pub tv: Vec<[u32; 4]>,
    pub tn: Vec<[u32; 4]>,
    pub alive: Vec<bool>,
    mark: Vec<u32>,
    epoch: u32,
    free: Vec<u32>,
    last: u32,
    cap: usize,
    /// Live tetrahedra.
    pub live: usize,
    /// The tetrahedra the last `New` insertion made.
    pub fresh: Vec<u32>,
}

impl Del {
    /// An arena whose super tetrahedron contains the box [lo, hi], holding at most `cap` tetrahedra.
    pub fn new(lo: Vec3, hi: Vec3, cap: usize) -> Result<Del, Refusal> {
        let d = (hi.x - lo.x).max(hi.y - lo.y).max(hi.z - lo.z);
        if !(d > 0.0) || !d.is_finite() || !lo.is_finite() || !hi.is_finite() {
            return Err(Refusal::BadParam("body extent"));
        }
        let c = (lo + hi) * 0.5;
        let k = SUPER * d;
        let mut s = [
            c + Vec3::new(-k, -k, -k),
            c + Vec3::new(3.0 * k, -k, -k),
            c + Vec3::new(-k, 3.0 * k, -k),
            c + Vec3::new(-k, -k, 3.0 * k),
        ];
        if vol(s[0], s[1], s[2], s[3])? < 0 {
            s.swap(0, 1);
        }
        let mut del = Del {
            pts: s.to_vec(),
            tv: Vec::new(),
            tn: Vec::new(),
            alive: Vec::new(),
            mark: Vec::new(),
            epoch: 0,
            free: Vec::new(),
            last: 0,
            cap: cap.max(16),
            live: 0,
            fresh: Vec::new(),
        };
        del.tv.push([0, 1, 2, 3]);
        del.tn.push([NONE; 4]);
        del.alive.push(true);
        del.mark.push(0);
        del.live = 1;
        Ok(del)
    }

    /// Whether vertex `v` is one of the super tetrahedron's.
    pub fn is_super(v: u32) -> bool {
        v < 4
    }

    fn p(&self, v: u32) -> Vec3 {
        self.pts[v as usize]
    }

    /// Inside (> 0), on (0) or outside (< 0) the circumsphere of tetrahedron `t`.
    fn in_sphere(&self, t: u32, q: Vec3) -> Result<i8, Refusal> {
        let [a, b, c, d] = self.tv[t as usize];
        // Positive tetrahedra have orient3d < 0, so Shewchuk's insphere is NEGATIVE for a point inside.
        match insphere(self.p(a), self.p(b), self.p(c), self.p(d), q) {
            Predicate::Negative => Ok(1),
            Predicate::Positive => Ok(-1),
            Predicate::Zero => Ok(0),
            Predicate::Uncertain(_) => Err(Refusal::Undecidable),
        }
    }

    /// The tetrahedron with vertex i replaced by q: its volume sign.
    fn side(&self, t: u32, i: usize, q: Vec3) -> Result<i8, Refusal> {
        let mut x = self.tv[t as usize].map(|v| self.p(v));
        x[i] = q;
        vol(x[0], x[1], x[2], x[3])
    }

    fn any_live(&self) -> u32 {
        (0..self.alive.len()).find(|&t| self.alive[t]).unwrap_or(0) as u32
    }

    /// The tetrahedron containing q (closed), by a visibility walk from the last one made, a scan if the walk does not
    /// settle within the arena's size.
    pub fn locate(&self, q: Vec3) -> Result<u32, Refusal> {
        let mut t = if (self.last as usize) < self.alive.len() && self.alive[self.last as usize] { self.last } else { self.any_live() };
        let limit = self.tv.len() + 64;
        'walk: for step in 0..limit {
            for r in 0..4 {
                let i = (r + step) % 4;
                if self.side(t, i, q)? < 0 {
                    let n = self.tn[t as usize][i];
                    if n == NONE {
                        return Err(Refusal::Undecidable);
                    }
                    t = n;
                    continue 'walk;
                }
            }
            return Ok(t);
        }
        for t in 0..self.tv.len() as u32 {
            if self.alive[t as usize] && (0..4).all(|i| matches!(self.side(t, i, q), Ok(s) if s >= 0)) {
                return Ok(t);
            }
        }
        Err(Refusal::Undecidable)
    }

    /// Insert q (the cavity and fan described in the module doc).
    pub fn insert(&mut self, q: Vec3) -> Result<Insert, Refusal> {
        self.insert_with(q, None)
    }

    /// Insert q with CONSTRAINT faces: the cavity never grows across a face `cons` holds (sorted vertex keys), so every
    /// constraint face survives; a cavity a constraint leaves not star-shaped from q returns `Blocked`, unchanged.
    pub fn insert_constrained(&mut self, q: Vec3, cons: &BTreeMap<[u32; 3], u32>) -> Result<Insert, Refusal> {
        self.insert_with(q, Some(cons))
    }

    fn insert_with(&mut self, q: Vec3, cons: Option<&BTreeMap<[u32; 3], u32>>) -> Result<Insert, Refusal> {
        let held = |v: [u32; 4], i: usize| -> bool {
            match cons {
                None => false,
                Some(c) => {
                    let mut k = [v[(i + 1) % 4], v[(i + 2) % 4], v[(i + 3) % 4]];
                    k.sort_unstable();
                    c.contains_key(&k)
                }
            }
        };
        if !q.is_finite() {
            return Err(Refusal::BadParam("non-finite point"));
        }
        let t0 = self.locate(q)?;
        for &v in &self.tv[t0 as usize] {
            if self.p(v) == q {
                return Ok(Insert::Duplicate(v));
            }
        }
        // The cavity.
        self.epoch = self.epoch.wrapping_add(2);
        if self.epoch < 2 {
            self.epoch = 2;
            for m in self.mark.iter_mut() {
                *m = 0;
            }
        }
        let (inn, out) = (self.epoch, self.epoch + 1);
        let mut cav = vec![t0];
        self.mark[t0 as usize] = inn;
        let mut k = 0;
        while k < cav.len() {
            let t = cav[k];
            k += 1;
            for i in 0..4 {
                let n = self.tn[t as usize][i];
                if n == NONE || held(self.tv[t as usize], i) {
                    continue;
                }
                let m = self.mark[n as usize];
                if m == inn || m == out {
                    continue;
                }
                if self.in_sphere(n, q)? > 0 {
                    self.mark[n as usize] = inn;
                    cav.push(n);
                } else {
                    self.mark[n as usize] = out;
                }
            }
        }
        // Its boundary faces: (cavity tetrahedron, local index, the neighbour outside), each checked positive with q.
        let mut bd: Vec<(u32, usize, u32)> = Vec::new();
        for &t in &cav {
            for i in 0..4 {
                let n = self.tn[t as usize][i];
                if n == NONE || self.mark[n as usize] != inn || held(self.tv[t as usize], i) {
                    if self.side(t, i, q)? <= 0 {
                        if cons.is_some() {
                            return Ok(Insert::Blocked);
                        }
                        return Err(Refusal::Undecidable);
                    }
                    bd.push((t, i, n));
                }
            }
        }
        let need = bd.len().saturating_sub(cav.len() + self.free.len());
        if self.tv.len() + need > self.cap {
            return Ok(Insert::Full);
        }
        let pid = self.pts.len() as u32;
        self.pts.push(q);
        // New tetrahedra: the old one with vertex i replaced by q; the face opposite q keeps its outside neighbour.
        let mut made: Vec<(u32, [u32; 4])> = Vec::with_capacity(bd.len());
        for &(t, i, n) in &bd {
            let mut v = self.tv[t as usize];
            v[i] = pid;
            made.push((n, v));
        }
        for &t in &cav {
            self.alive[t as usize] = false;
            self.free.push(t);
        }
        self.live -= cav.len();
        let mut ids: Vec<u32> = Vec::with_capacity(made.len());
        // Fan faces through q, keyed by the other two vertices, sorted: paired below.
        let mut keyed: Vec<([u32; 2], u32, usize)> = Vec::with_capacity(3 * made.len());
        for &(n, v) in &made {
            let t = match self.free.pop() {
                Some(t) => t,
                None => {
                    self.tv.push([NONE; 4]);
                    self.tn.push([NONE; 4]);
                    self.alive.push(false);
                    self.mark.push(0);
                    (self.tv.len() - 1) as u32
                }
            };
            let qi = v.iter().position(|&x| x == pid).unwrap_or(0);
            self.tv[t as usize] = v;
            self.tn[t as usize] = [NONE; 4];
            self.tn[t as usize][qi] = n;
            self.alive[t as usize] = true;
            self.mark[t as usize] = 0;
            if n != NONE {
                let j = (0..4).find(|&j| !v.contains(&self.tv[n as usize][j])).unwrap_or(0);
                self.tn[n as usize][j] = t;
            }
            for k in 0..4 {
                if k == qi {
                    continue;
                }
                let mut e: Vec<u32> = (0..4).filter(|&j| j != k && j != qi).map(|j| v[j]).collect();
                e.sort_unstable();
                keyed.push(([e[0], e[1]], t, k));
            }
            ids.push(t);
        }
        self.live += ids.len();
        keyed.sort_unstable();
        let mut j = 0;
        while j < keyed.len() {
            if j + 1 < keyed.len() && keyed[j].0 == keyed[j + 1].0 {
                let (a, b) = (keyed[j], keyed[j + 1]);
                self.tn[a.1 as usize][a.2] = b.1;
                self.tn[b.1 as usize][b.2] = a.1;
                j += 2;
            } else {
                return Err(Refusal::Undecidable);
            }
        }
        self.last = ids[0];
        self.fresh = ids;
        Ok(Insert::New(pid))
    }

    /// NARROW-GAP (LEDGER SR1678): the tetrahedra `old` taken out and `new` put in (each positive, filling the same space but for flat pieces of its
    /// border): linked to each other and to what stood round the old ones; a face with nothing against it has no neighbour. `fresh` is then `new`.
    pub fn replace(&mut self, old: &[u32], new: &[[u32; 4]]) {
        let key = |v: [u32; 4], i: usize| {
            let mut k = [v[(i + 1) % 4], v[(i + 2) % 4], v[(i + 3) % 4]];
            k.sort_unstable();
            k
        };
        // What waits for a neighbour: each outer face, by its tetrahedron.
        let mut open: BTreeMap<[u32; 3], (u32, usize)> = BTreeMap::new();
        for &t in old {
            for n in self.tn[t as usize] {
                if n != NONE && !old.contains(&n) {
                    let j = self.tn[n as usize].iter().position(|&m| m == t).unwrap_or(0);
                    self.tn[n as usize][j] = NONE;
                    open.insert(key(self.tv[n as usize], j), (n, j));
                }
            }
            self.alive[t as usize] = false;
        }
        self.live = self.live + new.len() - old.len();
        self.fresh.clear();
        for &v in new {
            let t = self.tv.len() as u32;
            self.tv.push(v);
            self.tn.push([NONE; 4]);
            self.alive.push(true);
            self.mark.push(0);
            self.fresh.push(t);
            for i in 0..4 {
                match open.remove(&key(v, i)) {
                    Some((n, j)) => {
                        self.tn[n as usize][j] = t;
                        self.tn[t as usize][i] = n;
                    }
                    None => {
                        open.insert(key(v, i), (t, i));
                    }
                }
            }
        }
        self.last = self.fresh.first().copied().unwrap_or(self.last);
        self.free.extend(old);
    }

    /// Every face of a live tetrahedron, keyed by its sorted vertices: the (up to) two tetrahedra sharing it.
    pub fn faces(&self) -> BTreeMap<[u32; 3], [u32; 2]> {
        let mut m: BTreeMap<[u32; 3], [u32; 2]> = BTreeMap::new();
        for t in 0..self.tv.len() {
            if !self.alive[t] {
                continue;
            }
            let v = self.tv[t];
            for i in 0..4 {
                let mut k = [v[(i + 1) % 4], v[(i + 2) % 4], v[(i + 3) % 4]];
                k.sort_unstable();
                let e = m.entry(k).or_insert([NONE, NONE]);
                if e[0] == NONE {
                    e[0] = t as u32;
                } else {
                    e[1] = t as u32;
                }
            }
        }
        m
    }

    /// The live tetrahedra, in arena order.
    pub fn tets(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.tv.len() as u32).filter(move |&t| self.alive[t as usize])
    }

    /// The circumcentre of tetrahedron `t` (floating point: it only chooses where to refine).
    pub fn circumcentre(&self, t: u32) -> Vec3 {
        let [a, b, c, d] = self.tv[t as usize].map(|v| self.p(v));
        let (u, v, w) = (b - a, c - a, d - a);
        let den = 2.0 * u.dot(v.cross(w));
        a + (v.cross(w) * u.mag_sq() + w.cross(u) * v.mag_sq() + u.cross(v) * w.mag_sq()) / den
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    /// A small deterministic pseudo-random stream (xorshift64*), for test points only.
    fn rng(seed: u64) -> impl FnMut() -> f64 {
        let mut s = seed;
        move || {
            s ^= s >> 12;
            s ^= s << 25;
            s ^= s >> 27;
            ((s.wrapping_mul(0x2545F4914F6CDD1D) >> 11) as f64) / (1u64 << 53) as f64
        }
    }

    /// Every live tetrahedron positive; every neighbour link symmetric and on a shared face; and NO vertex strictly
    /// inside any circumsphere (all vertices against all tetrahedra: the Delaunay property itself, exactly).
    fn check(d: &Del) -> usize {
        let mut n = 0;
        for t in d.tets() {
            let v = d.tv[t as usize];
            assert_eq!(vol(d.p(v[0]), d.p(v[1]), d.p(v[2]), d.p(v[3])).unwrap(), 1, "tet {t} not positive");
            for i in 0..4 {
                let m = d.tn[t as usize][i];
                if m == NONE {
                    continue;
                }
                assert!(d.alive[m as usize]);
                assert!(d.tn[m as usize].contains(&t), "asymmetric link");
                let shared = v.iter().filter(|x| d.tv[m as usize].contains(x)).count();
                assert_eq!(shared, 3);
                assert!(!d.tv[m as usize].contains(&v[i]));
            }
            for (k, &p) in d.pts.iter().enumerate() {
                if v.contains(&(k as u32)) {
                    continue;
                }
                assert!(d.in_sphere(t, p).unwrap() <= 0, "vertex {k} strictly inside the circumsphere of tet {t}");
            }
            n += 1;
        }
        n
    }

    #[test]
    fn random_points_give_a_delaunay_tetrahedralization() {
        let mut r = rng(0x1234_5678);
        let mut d = Del::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 1 << 20).unwrap();
        for _ in 0..300 {
            let q = Vec3::new(r(), r(), r());
            assert!(matches!(d.insert(q).unwrap(), Insert::New(_)));
        }
        let n = check(&d);
        std::println!("300 random points: {n} tetrahedra, every circumsphere empty");
    }

    /// The cubic lattice is cospherical everywhere (eight cube corners on one sphere): the ties stay out of the cavity,
    /// no flat tetrahedron is made, the property holds, and the same order gives the same tetrahedra twice.
    #[test]
    fn a_cubic_lattice_ties_everywhere_and_stays_valid_and_deterministic() {
        let build = || {
            let mut d = Del::new(Vec3::ZERO, Vec3::new(4.0, 4.0, 4.0), 1 << 20).unwrap();
            for i in 0..5 {
                for j in 0..5 {
                    for k in 0..5 {
                        d.insert(Vec3::new(i as f64, j as f64, k as f64)).unwrap();
                    }
                }
            }
            d
        };
        let (a, b) = (build(), build());
        let n = check(&a);
        assert_eq!(a.tv, b.tv);
        assert_eq!(a.alive, b.alive);
        // The 64 unit cubes are tiled: the real tetrahedra's volumes sum to 64.
        let v: f64 = a
            .tets()
            .filter(|&t| a.tv[t as usize].iter().all(|&x| !Del::is_super(x)))
            .map(|t| {
                let [p, q, r, s] = a.tv[t as usize].map(|x| a.p(x));
                (q - p).dot((r - p).cross(s - p)) / 6.0
            })
            .sum();
        std::println!("5^3 lattice: {n} tetrahedra; the real ones fill {v}");
        assert!((v - 64.0).abs() < 1e-9);
        // A duplicate is reported, not inserted.
        let mut c = build();
        assert_eq!(c.insert(Vec3::new(2.0, 2.0, 2.0)).unwrap(), Insert::Duplicate(4 + 2 * 25 + 2 * 5 + 2));
    }

    /// Coplanar points (a planar facet's vertices) and the cap: no flat tetrahedron; a cap too small returns Full with
    /// the arena unchanged.
    #[test]
    fn coplanar_points_and_the_cap() {
        let mut r = rng(99);
        let mut d = Del::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 1 << 20).unwrap();
        for _ in 0..60 {
            d.insert(Vec3::new(r(), r(), 0.5)).unwrap();
        }
        for _ in 0..60 {
            d.insert(Vec3::new(r(), r(), r())).unwrap();
        }
        check(&d);
        let mut s = Del::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 16).unwrap();
        let mut full = false;
        for _ in 0..40 {
            let before = s.tv.clone();
            if s.insert(Vec3::new(r(), r(), r())).unwrap() == Insert::Full {
                assert_eq!(s.tv, before);
                full = true;
                break;
            }
        }
        assert!(full, "the cap is reached");
        check(&s);
    }
}
