// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! OFFSET-STEP (LEDGER SR1960): a cut whose outline has a step shallower than the tool's radius was refused; it is made now, and `verify`
//! holds it against its part.

use doc_core::make::{check_make, limits};
use doc_core::{Replay, read, replay};
use make_core::Checked;

/// The plate, 80 x 40 x 10, one corner at the origin.
const PLATE: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s x=0 y=0
point b sketch=s x=80 y=0
point c sketch=s x=80 y=40
point e sketch=s x=0 y=40
line l1 sketch=s a=a b=b
line l2 sketch=s a=b b=c
line l3 sketch=s a=c b=e
line l4 sketch=s a=e b=a
extrude p sketch=s outer=l1 dir=[0 0 1] length=10
";

/// A mill with the drills `ds` as tools 11 on, end mills 6 and 3 wide as 1 and 2, and the stock given.
fn mill(stock: [f64; 6], ds: &[f64]) -> String {
    let [w, d, h, x, y, z] = stock;
    let mut t = format!("machine mill name=\"mill\" kind=mill3 kinematics=cartesian units=mm envelope=[[-200 -200 -100] [200 200 100]] safe_z={} power=spindle power_max=24000 ask_above=20000 loaded=1
axis axis=x min=-200 max=200 max_feed=5000 max_accel=500 rapid=8000
axis axis=y min=-200 max=200 max_feed=5000 max_accel=500 rapid=8000
axis axis=z min=-100 max=100 max_feed=2000 max_accel=300 rapid=4000
tool number=1 kind=flat_end dc=6 lf=80 apmx=3 nof=2 sig=0 cc=yes
tool number=2 kind=flat_end dc=3 lf=80 apmx=2 nof=2 sig=0 cc=yes
", z + h + 10.0);
    for (i, d) in ds.iter().enumerate() {
        t += &format!("tool number={} kind=drill dc={d} lf=90 apmx=10 nof=2 sig=2.0594885173533086\n", 11 + i);
    }
    t + &format!("stock shape=box size=[{w} {d} {h}] origin=[{x} {y} {z}]\nsetup under=8\n")
}
const PLATE_STOCK: [f64; 6] = [100.0, 60.0, 10.0, -10.0, -10.0, 0.0];
const F: &str = "feed=600 plunge=200 rpm=12000";

fn go(t: &str) -> Replay {
    let d = read(t).unwrap_or_else(|e| panic!("{e:?}\n{t}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| (&f.id, f.fault.words())).collect::<Vec<_>>());
    r
}

fn checked(t: &str) -> Checked {
    let d = read(t).unwrap();
    check_make(&d, &go(t), &limits(1 << 36)).unwrap_or_else(|e| panic!("{}", e.words()))
}


/// A plate whose long side is stepped by 1 mm for 20 mm, out or in, cut out with a tool 6 mm wide.
#[test]
fn a_contour_past_a_shallow_step_passes_verify() {
    for y in [39.0, 41.0] {
        let t = PLATE.replace("line l3 sketch=s a=c b=e\n", &format!("point s1 sketch=s x=50 y=40\npoint s2 sketch=s x=50 y={y}\npoint s3 sketch=s x=30 y={y}\npoint s4 sketch=s x=30 y=40\nline l3 sketch=s a=c b=s1\nline l5 sketch=s a=s1 b=s2\nline l6 sketch=s a=s2 b=s3\nline l7 sketch=s a=s3 b=s4\nline l8 sketch=s a=s4 b=e\n"));
        let t = format!("{t}{}contour o on=p profile=[[0 0] [80 0] [80 40] [50 40] [50 {y}] [30 {y}] [30 40] [0 40]] top=10 depth=10 side=outside tool=1 {F}\n", mill(PLATE_STOCK, &[]));
        checked(&t);
    }
}

/// A pocket with the same step in its wall.
#[test]
fn a_pocket_past_a_shallow_step_passes_verify() {
    for y in [29.0, 31.0] {
        let l = [[10, 10], [60, 10], [60, 30], [45, 30], [45, 0], [25, 0], [25, 30], [10, 30]].map(|q| [f64::from(q[0]), if q[1] == 0 { y } else { f64::from(q[1]) }]);
        let mut t = format!("{PLATE}sketch s2 o=[0 0 10] z=[0 0 1] x=[1 0 0]\n");
        for (i, q) in l.iter().enumerate() {
            t += &format!("point q{i} sketch=s2 x={} y={}\n", q[0], q[1]);
        }
        for i in 0..8 {
            t += &format!("line w{i} sketch=s2 a=q{i} b=q{}\n", (i + 1) % 8);
        }
        let outline: String = l.iter().map(|q| format!("[{} {}]", q[0], q[1])).collect::<Vec<_>>().join(" ");
        t += &format!("extrude well sketch=s2 outer=w0 dir=[0 0 -1] length=5 as=cut into=p\n{}pocket o on=well outline=[{outline}] islands=[] top=10 depth=5 stepover=2 chord=0.01 climb=yes tool=1 {F}\n", mill(PLATE_STOCK, &[]));
        checked(&t);
    }
}

/// The bracket's own program, for the digests in the evidence.
#[test]
#[ignore = "prints a digest"]
fn digest_of_the_bracket() {
    let t = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat/vugmodel/parts/02-bracket.vug")).unwrap();
    let d = read(&t).unwrap();
    let r = replay(&d, d.tol);
    let m = brep_core::tessellate(&r.bodies[0].brep, 0.02, d.tol).unwrap().mesh;
    let tris: Vec<[brep_core::Vec3; 3]> = m.triangles.iter().map(|t| t.map(|i| m.positions[i as usize])).collect();
    let printer = "vug-doc version=1 lin=1e-6 ang=1e-9\nmachine printer name=\"printer\" kind=fdm3 kinematics=cartesian units=mm envelope=[[0 0 0] [200 200 180]] safe_z=20 power=extruder power_max=260 ask_above=240 loaded=1\ntool number=1 kind=nozzle dc=0.4 lf=10 apmx=0.3 nof=1 sig=0\n";
    let m = doc_core::machine_of(&read(printer).unwrap()).unwrap();
    let clock = std::time::Instant::now();
    let p = make_core::slice::slice(&tris, &make_core::SliceParams::fdm(1), &m, d.tol).unwrap();
    println!("DIGEST bracket {} moves {:016x}, {:.2} s", p.moves.len(), p.digest(), clock.elapsed().as_secs_f64());
}
