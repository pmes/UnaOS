//! VUGVOLGENERAL (LEDGER SR1341): geom_core's `insphere` (Shewchuk's convention: positive when e lies inside the sphere
//! through a, b, c, d given orient3d(a, b, c, d) > 0) against degenerate inputs and an EXACT reference computed here.
//!
//! The reference: every coordinate in these tests is an integer multiple of 2^-52, so 2^52 x each is an integer held
//! exactly; Shewchuk's insphere determinant (the 4x4 of differences to e with the lifted column, his `insphereexact`
//! algebra) is evaluated on those integers in a small signed big-integer type below, whose sign is the true sign.

use geom_core::{Predicate, Unsure, Vec3, insphere, orient3d};

/// A signed big integer: sign and base-2^32 magnitude limbs, least significant first, no trailing zeros.
#[derive(Clone, Debug, PartialEq)]
struct Big {
    neg: bool,
    mag: Vec<u32>,
}

impl Big {
    fn from_i128(v: i128) -> Big {
        let neg = v < 0;
        let mut u = v.unsigned_abs();
        let mut mag = Vec::new();
        while u > 0 {
            mag.push(u as u32);
            u >>= 32;
        }
        Big { neg, mag }
    }
    fn is_zero(&self) -> bool {
        self.mag.is_empty()
    }
    fn signum(&self) -> i32 {
        if self.is_zero() { 0 } else if self.neg { -1 } else { 1 }
    }
    fn cmp_mag(a: &[u32], b: &[u32]) -> std::cmp::Ordering {
        if a.len() != b.len() {
            return a.len().cmp(&b.len());
        }
        for i in (0..a.len()).rev() {
            if a[i] != b[i] {
                return a[i].cmp(&b[i]);
            }
        }
        std::cmp::Ordering::Equal
    }
    fn trim(mut v: Vec<u32>) -> Vec<u32> {
        while v.last() == Some(&0) {
            v.pop();
        }
        v
    }
    fn add_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
        let mut out = Vec::with_capacity(a.len().max(b.len()) + 1);
        let mut carry = 0u64;
        for i in 0..a.len().max(b.len()) {
            let s = *a.get(i).unwrap_or(&0) as u64 + *b.get(i).unwrap_or(&0) as u64 + carry;
            out.push(s as u32);
            carry = s >> 32;
        }
        if carry > 0 {
            out.push(carry as u32);
        }
        out
    }
    /// a - b with |a| >= |b|.
    fn sub_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
        let mut out = Vec::with_capacity(a.len());
        let mut borrow = 0i64;
        for i in 0..a.len() {
            let mut d = a[i] as i64 - *b.get(i).unwrap_or(&0) as i64 - borrow;
            borrow = 0;
            if d < 0 {
                d += 1 << 32;
                borrow = 1;
            }
            out.push(d as u32);
        }
        Big::trim(out)
    }
    fn add(&self, o: &Big) -> Big {
        if self.neg == o.neg {
            return Big { neg: self.neg, mag: Big::add_mag(&self.mag, &o.mag) };
        }
        match Big::cmp_mag(&self.mag, &o.mag) {
            std::cmp::Ordering::Equal => Big { neg: false, mag: vec![] },
            std::cmp::Ordering::Greater => Big { neg: self.neg, mag: Big::sub_mag(&self.mag, &o.mag) },
            std::cmp::Ordering::Less => Big { neg: o.neg, mag: Big::sub_mag(&o.mag, &self.mag) },
        }
    }
    fn neg(&self) -> Big {
        Big { neg: !self.neg && !self.is_zero(), mag: self.mag.clone() }
    }
    fn sub(&self, o: &Big) -> Big {
        self.add(&o.neg())
    }
    fn mul(&self, o: &Big) -> Big {
        if self.is_zero() || o.is_zero() {
            return Big { neg: false, mag: vec![] };
        }
        let mut out = vec![0u64; self.mag.len() + o.mag.len() + 1];
        for (i, &x) in self.mag.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &y) in o.mag.iter().enumerate() {
                let t = out[i + j] + x as u64 * y as u64 + carry;
                out[i + j] = t & 0xffff_ffff;
                carry = t >> 32;
            }
            let mut k = i + o.mag.len();
            while carry > 0 {
                let t = out[k] + carry;
                out[k] = t & 0xffff_ffff;
                carry = t >> 32;
                k += 1;
            }
        }
        Big { neg: self.neg != o.neg, mag: Big::trim(out.into_iter().map(|v| v as u32).collect()) }
    }
}

/// 2^52 x `v`, asserted to be an integer (every test coordinate is a multiple of 2^-52 below 2^10).
fn int(v: f64) -> Big {
    let s = v * (1u64 << 52) as f64;
    assert!(s.fract() == 0.0 && s.abs() < 1e21, "{v} is not a multiple of 2^-52");
    Big::from_i128(s as i128)
}

/// The exact sign of Shewchuk's insphere determinant on the scaled integers.
fn reference(a: Vec3, b: Vec3, c: Vec3, d: Vec3, e: Vec3) -> i32 {
    let p = |q: Vec3| [int(q.x).sub(&int(e.x)), int(q.y).sub(&int(e.y)), int(q.z).sub(&int(e.z))];
    let (a, b, c, d) = (p(a), p(b), p(c), p(d));
    let m2 = |p: &Big, q: &Big, r: &Big, s: &Big| p.mul(q).sub(&r.mul(s));
    let ab = m2(&a[0], &b[1], &b[0], &a[1]);
    let bc = m2(&b[0], &c[1], &c[0], &b[1]);
    let cd = m2(&c[0], &d[1], &d[0], &c[1]);
    let da = m2(&d[0], &a[1], &a[0], &d[1]);
    let ac = m2(&a[0], &c[1], &c[0], &a[1]);
    let bd = m2(&b[0], &d[1], &d[0], &b[1]);
    let abc = a[2].mul(&bc).sub(&b[2].mul(&ac)).add(&c[2].mul(&ab));
    let bcd = b[2].mul(&cd).sub(&c[2].mul(&bd)).add(&d[2].mul(&bc));
    let cda = c[2].mul(&da).add(&d[2].mul(&ac)).add(&a[2].mul(&cd));
    let dab = d[2].mul(&ab).add(&a[2].mul(&bd)).add(&b[2].mul(&da));
    let lift = |q: &[Big; 3]| q[0].mul(&q[0]).add(&q[1].mul(&q[1])).add(&q[2].mul(&q[2]));
    let det = lift(&d).mul(&abc).sub(&lift(&c).mul(&dab)).add(&lift(&b).mul(&cda).sub(&lift(&a).mul(&bcd)));
    det.signum()
}

fn sgn(p: Predicate) -> i32 {
    match p {
        Predicate::Positive => 1,
        Predicate::Negative => -1,
        Predicate::Zero => 0,
        Predicate::Uncertain(u) => panic!("uncertain {u:?}"),
    }
}

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

/// Seven integer points on the sphere of radius 5 about the origin (3-4-5 and axis points).
fn on_sphere() -> Vec<Vec3> {
    vec![v(5.0, 0.0, 0.0), v(0.0, 5.0, 0.0), v(0.0, 0.0, 5.0), v(3.0, 4.0, 0.0), v(0.0, -3.0, 4.0), v(-4.0, 0.0, -3.0), v(0.0, 0.0, -5.0)]
}

fn permutations(n: usize) -> Vec<Vec<usize>> {
    if n == 1 {
        return vec![vec![0]];
    }
    let mut out = Vec::new();
    for p in permutations(n - 1) {
        for k in 0..n {
            let mut q = p.clone();
            q.insert(k, n - 1);
            out.push(q);
        }
    }
    out
}

/// Five cospherical points give exactly Zero in every one of the 120 orders, for three choices of five of the seven.
#[test]
fn cospherical_points_are_zero_in_every_permutation() {
    let s = on_sphere();
    let mut count = 0;
    for pick in [[0, 1, 2, 3, 4], [1, 2, 3, 5, 6], [0, 2, 4, 5, 6]] {
        for p in permutations(5) {
            let q: Vec<Vec3> = p.iter().map(|&i| s[pick[i]]).collect();
            assert_eq!(insphere(q[0], q[1], q[2], q[3], q[4]), Predicate::Zero, "{q:?}");
            count += 1;
        }
    }
    println!("{count} orders of cospherical points: all Zero");
    // The eight corners of a cube (cospherical), every choice of five: Zero.
    let cube: Vec<Vec3> = (0..8).map(|i| v((i & 1) as f64, ((i >> 1) & 1) as f64, ((i >> 2) & 1) as f64)).collect();
    for a in 0..8 {
        for b in a + 1..8 {
            for c in b + 1..8 {
                for d in c + 1..8 {
                    for e in 0..8 {
                        if [a, b, c, d].contains(&e) {
                            continue;
                        }
                        assert_eq!(insphere(cube[a], cube[b], cube[c], cube[d], cube[e]), Predicate::Zero);
                    }
                }
            }
        }
    }
}

/// Inside and outside, and the sign flips with the orientation of a, b, c, d (swapping a and b).
#[test]
fn inside_outside_and_the_sign_follows_orientation() {
    let (a, b, c, d) = (v(5.0, 0.0, 0.0), v(0.0, 5.0, 0.0), v(0.0, 0.0, 5.0), v(0.0, 0.0, -5.0));
    let o = orient3d(a, b, c, d);
    for (e, inside) in [(v(0.0, 0.0, 0.0), true), (v(1.0, 2.0, -1.0), true), (v(6.0, 0.0, 0.0), false), (v(4.0, 4.0, 0.0), false)] {
        let s = sgn(insphere(a, b, c, d, e));
        let want = if inside { 1 } else { -1 } * sgn(o);
        assert_eq!(s, want, "e {e:?}");
        assert_eq!(sgn(insphere(b, a, c, d, e)), -s, "swapped orientation");
        assert_eq!(s, reference(a, b, c, d, e), "against the exact reference");
    }
}

/// A point of the sphere moved by ONE ulp in each coordinate direction, both ways: the filter cannot decide (the
/// determinant is about 2^-52 of its permanent's scale), and the exact stage must agree with the exact reference;
/// no move is a tie, and both sides of the sphere are reached.
#[test]
fn one_ulp_off_the_sphere_matches_the_exact_reference() {
    let s = on_sphere();
    let (a, b, c, d) = (s[0], s[1], s[2], s[6]);
    let mut decided = 0;
    let mut seen: Vec<i32> = Vec::new();
    for base in [s[3], s[4], s[5]] {
        for axis in 0..3 {
            let mut signs = Vec::new();
            for dir in [1.0f64, -1.0] {
                let mut e = base;
                let x = [e.x, e.y, e.z][axis];
                // One ulp: the next double up or down (a zero coordinate moves by 2^-52, the finest step the
                // exact reference's scale holds).
                let moved = if x == 0.0 { dir * 2f64.powi(-52) } else if dir > 0.0 { x.next_up() } else { x.next_down() };
                match axis {
                    0 => e.x = moved,
                    1 => e.y = moved,
                    _ => e.z = moved,
                }
                let got = sgn(insphere(a, b, c, d, e));
                let want = reference(a, b, c, d, e);
                assert_eq!(got, want, "base {base:?} axis {axis} dir {dir}");
                signs.push(got);
                decided += 1;
            }
            // A step tangent to the sphere (a zero coordinate) leaves it both ways; none is a tie.
            assert!(signs.iter().all(|&x| x != 0), "a one-ulp move is never on the sphere: {signs:?}");
            seen.extend(signs);
        }
    }
    assert!(seen.contains(&1) && seen.contains(&-1), "both sides are reached: {seen:?}");
    println!("{decided} one-ulp perturbations: every sign equals the exact reference");
}

/// Coplanar a, b, c, d (no sphere): the determinant is the circle test lifted, still answered without a panic, and
/// equal to the reference.
#[test]
fn coplanar_input_matches_the_reference() {
    let (a, b, c, d) = (v(0.0, 0.0, 0.0), v(4.0, 0.0, 0.0), v(4.0, 3.0, 0.0), v(1.0, 2.0, 0.0));
    for e in [v(1.0, 1.0, 1.0), v(2.0, 1.0, 0.0), v(9.0, 9.0, 0.0)] {
        assert_eq!(sgn(insphere(a, b, c, d, e)), reference(a, b, c, d, e));
    }
}

/// Translation by an exactly representable offset and scaling by a power of two leave the sign unchanged.
#[test]
fn translation_and_power_of_two_scale_are_invariant() {
    let (a, b, c, d) = (v(5.0, 0.0, 0.0), v(0.0, 5.0, 0.0), v(0.0, 0.0, 5.0), v(0.0, 0.0, -5.0));
    let es = [v(0.5, 0.25, 0.0), v(3.0, 4.0, 0.0), v(4.0, 4.0, 1.0)];
    for e in es {
        let s0 = insphere(a, b, c, d, e);
        let t = v(1024.0, -512.0, 64.0);
        assert_eq!(insphere(a + t, b + t, c + t, d + t, e + t), s0);
        for k in [-600, -30, 30, 600] {
            let f = 2f64.powi(k);
            assert_eq!(insphere(a * f, b * f, c * f, d * f, e * f), s0, "scale 2^{k}");
        }
    }
}

/// A NaN or an infinite coordinate is refused NonFinite, as orient3d / incircle refuse it; a coordinate 2^-200 under
/// the largest on a near-tie the filter cannot decide is refused Range (the exact stage would not be exact).
#[test]
fn non_finite_and_range_refuse_by_name() {
    let (a, b, c, d) = (v(5.0, 0.0, 0.0), v(0.0, 5.0, 0.0), v(0.0, 0.0, 5.0), v(3.0, 4.0, 0.0));
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(insphere(a, b, c, d, v(bad, 0.0, 0.0)), Predicate::Uncertain(Unsure::NonFinite));
        assert_eq!(insphere(v(0.0, bad, 0.0), b, c, d, a), Predicate::Uncertain(Unsure::NonFinite));
    }
    let e = v(2f64.powi(-200), 0.0, -5.0);
    assert_eq!(insphere(a, b, c, d, e), Predicate::Uncertain(Unsure::Range));
    assert_eq!(insphere(v(0.0, 0.0, 0.0), v(0.0, 0.0, 0.0), v(0.0, 0.0, 0.0), v(0.0, 0.0, 0.0), v(0.0, 0.0, 0.0)), Predicate::Zero);
}
