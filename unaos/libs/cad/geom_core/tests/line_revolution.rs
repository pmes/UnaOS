//! MESH-QUADRIC (LEDGER SR1522): `line_revolution` against closed forms. A torus about z, major R 9, minor r 1 (the
//! stepped shaft's shoulder fillet's own sizes); a sphere r 5; the double cone of slope 1/2 from the origin.

use geom_core::{Cone, LineRevolution, Line, Revolution, Sphere, Tol, Torus, Vec3, line_revolution};

const T: Tol = Tol::DEFAULT;

fn hits(r: LineRevolution) -> Vec<(f64, bool)> {
    match r {
        LineRevolution::Hits(h) => h,
        LineRevolution::On => panic!("On"),
    }
}

fn torus() -> Revolution {
    Revolution::Torus(Torus::new(Vec3::ZERO, Vec3::new(0.0, 0.0, 1.0), 9.0, 1.0).unwrap())
}

/// Along x through the centre the line crosses the tube at x = -10, -8, 8, 10, to the last bits.
#[test]
fn a_line_through_the_centre_crosses_the_tube_four_times() {
    let l = Line::new(Vec3::new(-20.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)).unwrap();
    let h = hits(line_revolution(&l, &torus(), T));
    println!("{h:?}");
    let want = [10.0, 12.0, 28.0, 30.0];
    assert_eq!(h.len(), 4);
    for (k, &(t, touch)) in h.iter().enumerate() {
        assert!(!touch && (t - want[k]).abs() < 1e-12, "{k}: {t}");
    }
}

/// A line on the plane z = 1 (the tube's top) touches the torus on its top circle: two touches, no crossings; z = 1.5
/// misses; a skew line's crossings each lie on the surface.
#[test]
fn touches_misses_and_a_skew_line() {
    let top = Line::new(Vec3::new(-20.0, 0.0, 1.0), Vec3::new(1.0, 0.0, 0.0)).unwrap();
    let h = hits(line_revolution(&top, &torus(), T));
    println!("top: {h:?}");
    assert_eq!(h.len(), 2);
    assert!(h.iter().all(|&(_, touch)| touch));
    assert!((h[0].0 - 11.0).abs() < 1e-6 && (h[1].0 - 29.0).abs() < 1e-6);
    let over = Line::new(Vec3::new(-20.0, 0.0, 1.5), Vec3::new(1.0, 0.0, 0.0)).unwrap();
    assert!(hits(line_revolution(&over, &torus(), T)).is_empty());
    let skew = Line::new(Vec3::new(-15.0, 3.0, -2.0), Vec3::new(1.0, 0.1, 0.12)).unwrap();
    let h = hits(line_revolution(&skew, &torus(), T));
    println!("skew: {h:?}");
    assert!(!h.is_empty());
    for (t, _) in h {
        let d = torus().distance(skew.at(t));
        assert!(d < 1e-9, "{t}: off by {d}");
    }
}

/// The sphere and the double cone: a chord at the closed form; a cone's generator is On; a line crossing both nappes
/// crosses twice.
#[test]
fn sphere_and_cone() {
    let s = Revolution::Sphere(Sphere::new(Vec3::ZERO, 5.0).unwrap());
    let l = Line::new(Vec3::new(-10.0, 3.0, 0.0), Vec3::new(1.0, 0.0, 0.0)).unwrap();
    let h = hits(line_revolution(&l, &s, T));
    assert_eq!(h.len(), 2);
    assert!((h[0].0 - 6.0).abs() < 1e-12 && (h[1].0 - 14.0).abs() < 1e-12, "{h:?}");
    let k = Revolution::Cone(Cone::new(Vec3::ZERO, Vec3::new(0.0, 0.0, 1.0), 0.5).unwrap());
    let ruling = Line::new(Vec3::ZERO, Vec3::new(0.5, 0.0, 1.0)).unwrap();
    assert_eq!(line_revolution(&ruling, &k, T), LineRevolution::On);
    // Along z at x = 1: rho 1 = 0.5 |z| at z = -2 and 2.
    let up = Line::new(Vec3::new(1.0, 0.0, -10.0), Vec3::new(0.0, 0.0, 1.0)).unwrap();
    let h = hits(line_revolution(&up, &k, T));
    assert_eq!(h.len(), 2);
    assert!((h[0].0 - 8.0).abs() < 1e-12 && (h[1].0 - 12.0).abs() < 1e-12, "{h:?}");
}
