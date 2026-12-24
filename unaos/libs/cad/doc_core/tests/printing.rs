// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MAKE-PRINT (LEDGER SR1961): `slice on=<body>`: the body meshed, stood on the bed and sliced, and the program held against it.

use doc_core::make::{check_make, limits};
use doc_core::{Replay, read, replay, write};
use make_core::Move;

fn kept(name: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat").join(name)).unwrap()
}

const PRINTER: &str = "machine printer name=\"printer\" kind=fdm3 kinematics=cartesian units=mm envelope=[[0 0 0] [200 200 180]] safe_z=20 power=extruder power_max=260 ask_above=240 loaded=1
axis axis=x min=0 max=200 max_feed=12000 max_accel=1500 rapid=12000
axis axis=y min=0 max=200 max_feed=12000 max_accel=1500 rapid=12000
axis axis=z min=0 max=180 max_feed=600 max_accel=200 rapid=600
tool number=1 kind=nozzle dc=0.4 lf=10 apmx=0.3 nof=1 sig=0
";
const S: &str = "tool=1 layer_h=0.2 first_layer=0.2 width=0.4 perimeters=2 density=0.2 top_layers=4 bottom_layers=3 filament=1.75 print_feed=2400 first_layer_feed=1200 retract=0.8 retract_feed=2100 retract_min_travel=2 z_hop=0.2 hotend_c=210 bed_c=60 chord=0.02";

fn go(t: &str) -> Replay {
    let d = read(t).unwrap_or_else(|e| panic!("{e:?}\n{t}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| (&f.id, f.fault.words())).collect::<Vec<_>>());
    r
}

fn refused(t: &str) -> String {
    let d = read(t).unwrap_or_else(|e| panic!("{e:?}"));
    let r = replay(&d, d.tol);
    assert!(r.program.is_none() && !r.failures.is_empty());
    r.failures.last().unwrap().fault.words()
}

/// The time by another sum: every move from rest to rest at its feed or the machine's fastest, each axis held to its own figures.
fn time(r: &Replay) -> f64 {
    let (vmax, amax) = ([200.0, 200.0, 10.0], [1500.0, 1500.0, 200.0]);
    let (mut from, mut t, mut was) = (None::<[f64; 3]>, 0.0, 0.0);
    for m in &r.program.as_ref().unwrap().moves {
        let (to, feed) = match m {
            Move::Rapid { to } => (to, f64::MAX),
            // The filament drawn back or pushed on, the nozzle still.
            Move::Extrude { to, feed, e } => {
                if from == Some([to.x, to.y, to.z]) {
                    t += (e - was).abs() / (feed / 60.0);
                }
                was = *e;
                (to, feed / 60.0)
            }
            Move::Home => {
                from = None;
                continue;
            }
            _ => continue,
        };
        let to = [to.x, to.y, to.z];
        if let Some(a) = from {
            let d = [0, 1, 2].map(|i| to[i] - a[i]);
            let l = d.iter().map(|x| x * x).sum::<f64>().sqrt();
            if l > 1e-6 {
                let most = |c: &[f64; 3]| (0..3).filter(|&i| d[i].abs() / l > 1e-12).map(|i| c[i] * l / d[i].abs()).fold(f64::MAX, f64::min);
                let (v, a) = (feed.min(most(&vmax)), most(&amax));
                // Up to speed and down again, or never at speed.
                t += if v * v / a < l { l / v + v / a } else { 2.0 * (l / a).sqrt() };
            }
        }
        from = Some(to);
    }
    t
}

#[test]
fn the_kept_parts_are_printed() {
    for (name, on, stand, first) in [
        ("vugmodel/parts/02-bracket.vug", "ang", " air=25", " start in the air"),
        ("vugedge/parts/07-cam.vug", "cam", " overhang=60 air=20", " start in the air"),
        ("vugparts/parts/06-screw-cap.vug", "cap", " overhang=65 air=20 up=[0 0 -1]", " start in the air"),
    ] {
        let base = format!("{}{PRINTER}slice s on={on} {S}", kept(name));
        let w = refused(&format!("{base}\n"));
        println!("MEASURED {name}, as it stands: {w}");
        assert!(w.starts_with("at ") && w.contains(first), "{w}");
        let t = format!("{base}{stand}\n");
        let clock = std::time::Instant::now();
        let r = go(&t);
        let made = clock.elapsed().as_secs_f64();
        let d = read(&t).unwrap();
        assert_eq!(read(&write(&d)).unwrap(), d);
        assert!(write(&d).ends_with(&format!("slice s on={on} {S}{stand}\n")), "{}", write(&d).lines().last().unwrap());
        let clock = std::time::Instant::now();
        let c = check_make(&d, &r, &limits(1 << 40)).unwrap_or_else(|e| panic!("{name}: {}", e.words()));
        let own = brep_core::volume(&r.bodies[0].brep).unwrap();
        println!("MEASURED {name}: {} moves, replay {made:.2} s, check {:.2} s, {:.0} mm3 laid of the body's {own:.0}, {:.0} min, notes {:?}", c.program().moves.len(), clock.elapsed().as_secs_f64(), c.laid(), c.stats().time_s / 60.0, r.notes.iter().filter(|n| n.1 == "s").map(|n| &n.2).collect::<Vec<_>>());
        assert!((c.stats().time_s / time(&r) - 1.0).abs() < 1e-3, "{} and {}", c.stats().time_s, time(&r));
        // On the bed, its middle in the bed's.
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for m in &c.program().moves {
            if let Move::Extrude { to, .. } = m {
                for (i, v) in [to.x, to.y, to.z].into_iter().enumerate() {
                    (lo[i], hi[i]) = (lo[i].min(v), hi[i].max(v));
                }
            }
        }
        assert!((lo[2] - 0.2).abs() < 1e-9 && ((lo[0] + hi[0]) / 2.0 - 100.0).abs() < 0.5 && ((lo[1] + hi[1]) / 2.0 - 100.0).abs() < 0.5, "{lo:?} {hi:?}");
        // Filled solid, the plastic is the body.
        let solid = t.replace("density=0.2", "density=1");
        let (d, r) = (read(&solid).unwrap(), go(&solid));
        let c = check_make(&d, &r, &limits(1 << 40)).unwrap_or_else(|e| panic!("{name}, solid: {}", e.words()));
        println!("MEASURED {name}, solid: {:.0} mm3 of {own:.0} ({:+.2} %)", c.laid(), 100.0 * (c.laid() / own - 1.0));
        assert!((c.laid() / own - 1.0).abs() < 0.03);
    }
}

#[test]
fn it_follows_the_design_and_the_bed_is_held() {
    let part = kept("vugmodel/parts/02-bracket.vug");
    let t = format!("{part}{PRINTER}slice s on=ang {S} air=25\n");
    let top = |r: &Replay| r.program.as_ref().unwrap().moves.iter().filter_map(|m| if let Move::Extrude { to, .. } = m { Some(to.z) } else { None }).fold(0.0, f64::max);
    assert!((top(&go(&t)) - 50.0).abs() < 1e-6);
    assert!((top(&go(&t.replace("y=50", "y=56"))) - 56.0).abs() < 1e-6);
    let small = t.replace("[200 200 180]", "[200 200 45]").replace("axis=z min=0 max=180", "axis=z min=0 max=45");
    assert_eq!(refused(&small), "the body stands 60 by 40 by 50 mm on the bed, and the printer reaches 200 by 200 by 45; turn it with up=, split it, or use a larger printer");
    assert!(refused(&t.replace("kind=fdm3", "kind=mill3")).contains("this machine is no printer"));
    // The upright leg is 6 mm thick: nine beads of 0.55 each side do not go in, five do, and 0.5 mm in the middle is left empty.
    let thin = t.replace("perimeters=2", "perimeters=9").replace("width=0.4", "width=0.55");
    let d = read(&thin).unwrap();
    let r = replay(&d, d.tol);
    let said = r.failures.last().map(|f| f.fault.words()).unwrap_or_else(|| check_make(&d, &r, &limits(1 << 40)).err().map(|e| e.words()).unwrap_or_default());
    assert!(said.contains("thinner than their beads"), "{said}");
    assert!(r.notes.iter().any(|n| n.1 == "s" && n.2.contains("fewer are laid")));
}
