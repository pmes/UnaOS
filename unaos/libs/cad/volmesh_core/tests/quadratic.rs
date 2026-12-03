//! VUGVOLMESH (SR1329): the quadrature rules, the 10-node tetrahedron and the 6-node triangle, against closed forms.

use volmesh_core::quadratic::{TET_EDGES, TRI_EDGES, t10_det};
use volmesh_core::rule::{tet_points, tri_points};
use volmesh_core::{Refusal, Vec3, t6_area, t10_check, t10_volume};

fn fact(n: u32) -> f64 {
    (1..=n).map(|k| k as f64).product()
}

/// The Dirichlet integral over the reference tetrahedron (volume 1/6):
/// int L0^a L1^b L2^c L3^d dV = a! b! c! d! 3! (1/6) / (a + b + c + d + 3)!.
fn dirichlet_tet(e: [u32; 4]) -> f64 {
    e.iter().map(|&k| fact(k)).product::<f64>() * fact(3) / 6.0 / fact(e.iter().sum::<u32>() + 3)
}

/// The same over the reference triangle (area 1/2): a! b! c! 2! (1/2) / (a + b + c + 2)!.
fn dirichlet_tri(e: [u32; 3]) -> f64 {
    e.iter().map(|&k| fact(k)).product::<f64>() * fact(2) / 2.0 / fact(e.iter().sum::<u32>() + 2)
}

fn worst_tet(degree: u32) -> f64 {
    let mut worst: f64 = 0.0;
    for a in 0..=degree {
        for b in 0..=degree - a {
            for c in 0..=degree - a - b {
                let d = degree - a - b - c;
                let e = [a, b, c, d];
                let q: f64 = tet_points().iter().map(|&(l, w)| w * (0..4).map(|i| l[i].powi(e[i] as i32)).product::<f64>()).sum();
                worst = worst.max(((q - dirichlet_tet(e)) / dirichlet_tet(e)).abs());
            }
        }
    }
    worst
}

fn worst_tri(degree: u32) -> f64 {
    let mut worst: f64 = 0.0;
    for a in 0..=degree {
        for b in 0..=degree - a {
            let e = [a, b, degree - a - b];
            let q: f64 = tri_points().iter().map(|&(l, w)| w * (0..3).map(|i| l[i].powi(e[i] as i32)).product::<f64>()).sum();
            worst = worst.max(((q - dirichlet_tri(e)) / dirichlet_tri(e)).abs());
        }
    }
    worst
}

/// The 27-point tetrahedron rule is exact to total degree 3 and the 9-point triangle rule to degree 4 (the
/// Dirichlet integral; measured worst relative error printed, pinned at 1e-13), and each is NOT exact one degree up
/// (so the stated degree is the rule's, not a looser claim).
#[test]
fn rules_integrate_every_monomial_to_the_dirichlet_closed_form() {
    for d in 0..=3 {
        let w = worst_tet(d);
        println!("tet rule degree {d}: worst relative error {w:e}");
        assert!(w < 1e-13, "tet degree {d}: {w:e}");
    }
    let w4 = worst_tet(4);
    println!("tet rule degree 4: worst relative error {w4:e} (not exact, as stated)");
    assert!(w4 > 1e-6);
    for d in 0..=4 {
        let w = worst_tri(d);
        println!("tri rule degree {d}: worst relative error {w:e}");
        assert!(w < 1e-13, "tri degree {d}: {w:e}");
    }
    let w5 = worst_tri(5);
    println!("tri rule degree 5: worst relative error {w5:e} (not exact, as stated)");
    assert!(w5 > 1e-6);
    let (st, sr): (f64, f64) = (tet_points().iter().map(|p| p.1).sum(), tri_points().iter().map(|p| p.1).sum());
    assert!((st - 1.0 / 6.0).abs() < 1e-16 && (sr - 0.5).abs() < 1e-16);
    assert!(tet_points().iter().all(|p| p.1 > 0.0) && tri_points().iter().all(|p| p.1 > 0.0));
}

fn straight(c: [Vec3; 4]) -> [Vec3; 10] {
    let mut x = [Vec3::ZERO; 10];
    x[..4].copy_from_slice(&c);
    for (k, &(i, j)) in TET_EDGES.iter().enumerate() {
        x[4 + k] = (c[i] + c[j]) * 0.5;
    }
    x
}

/// A straight-sided T10's volume is its corner tetrahedron's, (x1 - x0) . ((x2 - x0) x (x3 - x0)) / 6 (to 1e-15
/// relative, measured), and t10_check returns it.
#[test]
fn a_straight_t10_has_its_corner_tetrahedrons_volume() {
    let c = [Vec3::new(0.3, -0.2, 0.1), Vec3::new(4.1, 0.5, -0.3), Vec3::new(1.2, 3.7, 0.4), Vec3::new(0.9, 1.1, 2.9)];
    let v6 = (c[1] - c[0]).dot((c[2] - c[0]).cross(c[3] - c[0]));
    let x = straight(c);
    let v = t10_volume(&x);
    assert!(((v - v6 / 6.0) / (v6 / 6.0)).abs() < 1e-15, "{v} vs {}", v6 / 6.0);
    assert_eq!(t10_check(0, &x).unwrap(), v);
}

/// Node order pinned (C3D10, the crate doc): the T10 interpolating the quadratic map f(x, y, z) = (x + a y z, y +
/// b z x + c x^2, z + d x y) at the reference nodes (corners (0,0,0) (1,0,0) (0,1,0) (0,0,1), mids 4 (0,1) 5 (1,2)
/// 6 (2,0) 7 (0,3) 8 (1,3) 9 (2,3)) reproduces f, so its volume is int det Df over the reference tetrahedron, which
/// the 27-point rule evaluates exactly (det Df is a cubic). A mid node on the wrong edge breaks the equality.
#[test]
fn node_order_is_c3d10_pinned_by_one_element_built_by_hand() {
    let (a, b, c, d) = (0.31, -0.17, 0.23, 0.11);
    let f = |p: Vec3| Vec3::new(p.x + a * p.y * p.z, p.y + b * p.z * p.x + c * p.x * p.x, p.z + d * p.x * p.y);
    let det_df = |p: Vec3| {
        let r = [[1.0, a * p.z, a * p.y], [b * p.z + 2.0 * c * p.x, 1.0, b * p.x], [d * p.y, d * p.x, 1.0]];
        r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1]) - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0])
            + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0])
    };
    let refn = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(0.5, 0.0, 0.0),
        Vec3::new(0.5, 0.5, 0.0),
        Vec3::new(0.0, 0.5, 0.0),
        Vec3::new(0.0, 0.0, 0.5),
        Vec3::new(0.5, 0.0, 0.5),
        Vec3::new(0.0, 0.5, 0.5),
    ];
    let x: [Vec3; 10] = std::array::from_fn(|i| f(refn[i]));
    let exact: f64 = tet_points().iter().map(|&(l, w)| w * det_df(Vec3::new(l[1], l[2], l[3]))).sum();
    let v = t10_check(0, &x).unwrap();
    println!("hand T10 volume {v} vs int det Df {exact}");
    assert!((v - exact).abs() < 1e-15, "{v} vs {exact}");
    // det J at each rule point is det Df there.
    for (l, _) in tet_points() {
        assert!((t10_det(&x, l) - det_df(Vec3::new(l[1], l[2], l[3]))).abs() < 1e-14);
    }
    // Swapping two mid nodes (5 and 6) no longer reproduces f.
    let mut y = x;
    y.swap(5, 6);
    assert!((t10_volume(&y) - exact).abs() > 1e-4);
}

/// Face order pinned (STRI65): the 6-node triangle interpolating g(u, v) = (u + a v^2, v + b u v, 0) at the
/// reference nodes (corners (0,0) (1,0) (0,1), mids 3 (0,1) 4 (1,2) 5 (2,0)) is flat with area int det Dg =
/// int (1 + b u)(1) - (2 a v)(b v) over the triangle = 1/2 + b/6 - 2ab/12 (the Dirichlet integrals int u = 1/6,
/// int v^2 = 1/12); t6_area is exact on it (its integrand is a polynomial of degree 2).
#[test]
fn face_order_is_stri65_and_t6_area_is_exact_on_a_flat_quadratic_triangle() {
    let (a, b) = (0.2, 0.3);
    let g = |u: f64, v: f64| Vec3::new(u + a * v * v, v + b * u * v, 0.0);
    let r = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (0.5, 0.0), (0.5, 0.5), (0.0, 0.5)];
    let x: [Vec3; 6] = std::array::from_fn(|i| g(r[i].0, r[i].1));
    let exact = 0.5 + b / 6.0 - 2.0 * a * b / 12.0;
    let area = t6_area(&x);
    println!("hand T6 area {area} vs {exact}");
    assert!((area - exact).abs() < 1e-15);
    assert_eq!(TRI_EDGES, [(0, 1), (1, 2), (2, 0)]);
    let mut y = x;
    y.swap(3, 5);
    assert!((t6_area(&y) - exact).abs() > 1e-3);
    // A straight triangle: the shoelace area.
    let s = [Vec3::new(1.0, 1.0, 0.0), Vec3::new(4.0, 1.5, 0.0), Vec3::new(2.0, 3.0, 0.0)];
    let mut z = [Vec3::ZERO; 6];
    z[..3].copy_from_slice(&s);
    for (k, &(i, j)) in TRI_EDGES.iter().enumerate() {
        z[3 + k] = (s[i] + s[j]) * 0.5;
    }
    let shoelace = 0.5 * (s[1] - s[0]).cross(s[2] - s[0]).mag();
    assert!((t6_area(&z) - shoelace).abs() < 1e-14);
}

/// A mid node pushed through the opposite face makes det J negative somewhere: ElementInverted names the element.
#[test]
fn an_inverted_t10_refuses_by_its_element_index() {
    let c = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0)];
    let mut x = straight(c);
    x[7] = Vec3::new(0.6, 0.6, 0.5); // the (0,3) mid node, pushed past the face (1, 2, 3)
    assert_eq!(t10_check(41, &x), Err(Refusal::ElementInverted { element: 41 }));
    // Flat corners (zero volume) refuse too.
    let flat = straight([c[0], c[1], c[2], Vec3::new(0.5, 0.5, 0.0)]);
    assert_eq!(t10_check(7, &flat), Err(Refusal::ElementInverted { element: 7 }));
}
