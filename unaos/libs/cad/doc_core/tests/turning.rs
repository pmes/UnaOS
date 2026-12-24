// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MAKE-TURN (LEDGER SR1959): a shaft turned from bar, its outline read from the design. What was turned is read back from the moves.

use doc_core::make::{check_make, limits};
use doc_core::{Replay, What, read, replay, write};
use make_core::gcode::{self, Dialect};
use make_core::{Checked, Move, Vec3};

fn kept(name: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat").join(name)).unwrap()
}

/// A lathe, a bar of radius `r` from `back` to `front`, held for `chuck`.
fn lathe(r: f64, back: f64, front: f64, chuck: f64) -> String {
    format!("machine lathe name=\"lathe\" kind=lathe2 kinematics=cartesian units=mm envelope=[[-5 0 -300] [120 0 100]] safe_z=50 power=spindle power_max=3000 ask_above=2500 loaded=1
axis axis=x min=-5 max=120 max_feed=3000 max_accel=500 rapid=6000
axis axis=z min=-300 max=100 max_feed=3000 max_accel=500 rapid=6000
tool number=1 kind=turning re=0.4 lead=95 back=32 lf=25 apmx=2
tool number=2 kind=turning re=0.2 lead=72.5 back=72.5 lf=25 apmx=1
stock shape=cylinder radius={r} height={} origin=[0 0 {back}]
setup chuck={chuck}
", front - back)
}
const T1: &str = "step=1.5 leave=0.3 chord=0.005 tool=1 feed=0.2 finish=0.08 rpm=1000";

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

fn refused(t: &str) -> String {
    let d = read(t).unwrap_or_else(|e| panic!("{e:?}"));
    let r = replay(&d, d.tol);
    assert!(r.program.is_none() && !r.failures.is_empty());
    r.failures.last().unwrap().fault.words()
}

/// The radius the tool's point last cut at `z`: the smallest X of the feeds along the bar that pass it.
fn cut(r: &Replay, z: f64) -> f64 {
    let (mut from, mut x) = (None::<Vec3>, f64::MAX);
    for m in &r.program.as_ref().unwrap().moves {
        let (Move::Rapid { to } | Move::Linear { to, .. }) = m else { continue };
        if let (Some(a), Move::Linear { .. }) = (from, m) {
            if (a.z - z) * (to.z - z) < 0.0 && (a.z - to.z).abs() > 1e-9 {
                x = x.min(a.x + (to.x - a.x) * (a.z - z) / (a.z - to.z));
            }
        }
        from = Some(*to);
    }
    x
}

#[test]
fn the_kept_shaft_is_turned_and_follows_the_design() {
    let part = kept("vugcut/parts/shaft-cross-keyway.vug");
    let t = format!("{part}{}turn t on=sh {T1}\n", lathe(13.5, -110.0, 2.0, 25.0));
    let r = go(&t);
    // r 8 to 30 from the free end, r 12 to the shaft's end; the keyway and the cross holes are another setup's.
    for (z, x) in [(-5.0, 8.0), (-29.0, 8.0), (-31.0, 12.0), (-70.0, 12.0)] {
        assert!((cut(&r, z) - x).abs() < 1e-9, "at {z}: {}", cut(&r, z));
    }
    // The lathe's frame: 0 at the end the axis points to, its Z that way.
    let f = r.make_at.unwrap();
    assert!((f.o - Vec3::new(80.0, 0.0, 0.0)).mag() < 1e-9 && (f.z - Vec3::new(1.0, 0.0, 0.0)).mag() < 1e-9);
    let clock = |t: &str| {
        let c = std::time::Instant::now();
        go(t);
        c.elapsed().as_secs_f64()
    };
    println!("MEASURED replay {:.3} s, {:.3} s with no turning", clock(&t), clock(&format!("{part}{}", lathe(13.5, -110.0, 2.0, 25.0))));
    let time = std::time::Instant::now();
    let c = checked(&t);
    println!("MEASURED the check {:.2} s", time.elapsed().as_secs_f64());
    // Pappus: the bar, less the two steps; the nose runs 0.4 on past the end.
    let pi = core::f64::consts::PI;
    let want = pi * (13.5 * 13.5 * 82.0 - 64.0 * 30.0 - 144.0 * 50.0 + (13.5 * 13.5 - 144.0) * 0.4);
    println!("MEASURED kept shaft: {} moves, removed {:.1} of {want:.1} ({:+.3} %), notes {:?}", c.program().moves.len(), c.removed(), 100.0 * (c.removed() / want - 1.0), r.notes);
    assert!((c.removed() / want - 1.0).abs() < 5e-3);
    // The bar less what brep_core says the shaft was before the keyway and the holes: the design's own volume.
    let plain = go(&part.lines().filter(|l| !l.starts_with("hole") && !l.starts_with("boolean") && !l.starts_with("fillet") && !l.starts_with("extrude kw")).map(|l| format!("{l}\n")).collect::<String>());
    let own = brep_core::volume(&plain.bodies[0].brep).unwrap();
    assert!((pi * (64.0 * 30.0 + 144.0 * 50.0) / own - 1.0).abs() < 1e-9);
    // The design changed, the step not.
    let t2 = t.replace("point c sketch=s1 x=80 y=8", "point c sketch=s1 x=80 y=9").replace("point d sketch=s1 x=50 y=8", "point d sketch=s1 x=55 y=9").replace("point e sketch=s1 x=50 y=12", "point e sketch=s1 x=55 y=12");
    let r = go(&t2);
    for (z, x) in [(-24.0, 9.0), (-26.0, 12.0)] {
        assert!((cut(&r, z) - x).abs() < 1e-9);
    }
    // It reads back, and says what it is on the controller.
    assert_eq!(read(&write(&read(&t).unwrap())).unwrap(), read(&t).unwrap());
    assert!(write(&read(&t).unwrap()).ends_with(&format!("setup chuck=25\nturn t on=sh {T1}\n")));
    let g = gcode::write(r.program.as_ref().unwrap(), Dialect::LinuxCnc).unwrap();
    assert!(g.starts_with("G21 G90 G18 G8 G95 G97 G40\n(X is the radius in mm"));
    // The other end first: its wall faces the chuck, and the cure works.
    let back = t.replace(T1, &format!("{} tool=1 feed=0.2 finish=0.08 rpm=1000", "step=1.5 leave=0.3 chord=0.005 flip=yes"));
    assert_eq!(refused(&back), "the outline goes down toward the chuck at 90 degrees, 50 mm from the free end, and the back of this tool clears 32; turn the part round for it (flip=, a second setup in a document of its own) and stop here before it with to=, or use a more pointed tool");
    checked(&back.replace("flip=yes", "to=50 flip=yes"));
}

#[test]
fn a_bolt_blank_and_a_pulley() {
    // Head r 9 by 8, shank r 6 by 40, a chamfer of 1 on its end and a round of 0.8 under its head.
    let bolt = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s o=[0 0 0] z=[0 -1 0] x=[1 0 0]
point a sketch=s x=0 y=0
point b sketch=s x=9 y=0
point c sketch=s x=9 y=8
point d sketch=s x=6 y=8
point e sketch=s x=6 y=48
point f sketch=s x=0 y=48
line l1 sketch=s a=a b=b
line l2 sketch=s a=b b=c
line l3 sketch=s a=c b=d
line l4 sketch=s a=d b=e
line l5 sketch=s a=e b=f
line l6 sketch=s a=f b=a
revolve bolt sketch=s outer=l1 axis_o=[0 0] axis_d=[0 1] angle=6.283185307179586
chamfer end on=bolt edges=[[edge [swept revolve l4] [swept revolve l5]]] d1=1 d2=1
fillet neck on=end edges=[[edge [swept revolve l3] [swept revolve l4]]] r=0.8
";
    let t = format!("{bolt}{}turn t on=bolt {T1}\n", lathe(10.0, -80.0, 1.0, 25.0));
    let r = go(&t);
    assert!((cut(&r, -20.0) - 6.0).abs() < 1e-9 && (cut(&r, -45.0) - 9.0).abs() < 1e-9);
    let c = checked(&t);
    println!("MEASURED bolt blank: {} moves, removed {:.1}, left {:.1}, notes {:?}", c.program().moves.len(), c.removed(), c.left(), r.notes.iter().map(|n| &n.2).collect::<Vec<_>>());
    assert!(refused(&t.replace("radius=10", "radius=8.5")).starts_with("the bar is 0.5 mm too thin"));
    assert!(refused(&t.replace("setup chuck=25\n", "")).starts_with("nothing says how much of the bar the chuck holds"));
    assert!(refused(&t.replace("chuck=25", "chuck=32")).contains("into the length the chuck holds"));
    assert!(refused(&t.replace("kind=lathe2", "kind=mill3")).starts_with("turning needs a lathe"));
    assert!(refused(&t.replace("step=1.5", "step=2.5")).starts_with("step= takes more than 0 mm"));
    assert_eq!(read(&t.replace(" rpm=1000", "")).expect_err("a key short").what, What::MissingKey("rpm"));
    // The pulley's outside: the hub and the rim with the one tool, the groove, whose sides stand at 71 degrees, with the pointed one.
    let pul = format!("{}{}", kept("vugparts/parts/02-v-pulley.vug"), lathe(41.0, -65.0, 1.0, 25.0));
    let one = format!("{pul}turn t on=pul step=1.5 leave=0.3 chord=0.005 to=8 tool=1 feed=0.2 finish=0.08 rpm=600\n");
    assert!(refused(&format!("{pul}turn t on=pul {T1}\n")).starts_with("the outline goes down toward the chuck at "));
    let r = go(&one);
    assert!((cut(&r, -3.0) - 16.0).abs() < 1e-9);
    checked(&one);
    let two = format!("{one}turn v on=pul step=0.8 leave=0.2 chord=0.005 from=8 to=24 tool=2 feed=0.1 finish=0.05 rpm=600\n");
    let r = go(&two);
    assert!((cut(&r, -16.0) - 29.0).abs() < 1e-9, "{}", cut(&r, -16.0));
    let c = checked(&two);
    println!("MEASURED pulley: {} moves, removed {:.1}, at most {:.1} min, notes {:?}", c.program().moves.len(), c.removed(), c.stats().time_s / 60.0, r.notes.iter().map(|n| &n.2).collect::<Vec<_>>());
    // The other side of it is another program.
    assert!(refused(&format!("{one}turn v on=pul step=0.8 leave=0.2 chord=0.005 to=8 flip=yes tool=1 feed=0.1 finish=0.05 rpm=600\n")).starts_with("this step "));
}

/// A round over the free end and one in the corner, in sides 0.2 at most off the round: metal is left on both.
#[test]
fn rounds_leave_metal() {
    let part: String = kept("vugcut/parts/shaft-cross-keyway.vug").lines().take_while(|l| !l.starts_with("sketch s2")).map(|l| format!("{l}\n")).collect();
    let part = format!("{part}fillet nose on=sh edges=[[edge [swept revolve l2] [swept revolve l3]]] r=3\nfillet neck on=nose edges=[[edge [swept revolve l3] [swept revolve l4]]] r=3\n");
    let t = format!("{part}{}turn t on=sh {} tool=1 feed=0.2 finish=0.08 rpm=1000\n", lathe(13.5, -110.0, 2.0, 25.0), "step=1.5 leave=0.3 chord=0.2");
    let r = go(&t);
    checked(&t);
    // The nose's middle over the round over the end, 3 and 0.4 from the round's own middle at (-3, 5), and in the corner's.
    let (mut from, mut over, mut neck) = (None::<Vec3>, vec![], vec![]);
    let moves = &r.program.as_ref().unwrap().moves;
    let last = moves.iter().rposition(|m| matches!(m, Move::Linear { to, .. } if (to.z + 0.4).abs() < 1e-6 || to.z < -79.0)).unwrap();
    let start = moves[..last].iter().rposition(|m| matches!(m, Move::Rapid { .. })).unwrap();
    for m in &moves[start..last] {
        let (Move::Rapid { to } | Move::Linear { to, .. }) = m else { continue };
        if let Some(a) = from {
            for k in 0..=50 {
                let q: Vec3 = a + (*to - a) * (k as f64 / 50.0);
                let (z, x) = (q.z + 0.4, q.x + 0.4);
                if z < 0.35 && z > -2.9 && x > 5.1 {
                    over.push((z + 3.0).hypot(x - 5.0) - 3.4);
                } else if z < -27.1 && z > -29.4 && x < 10.9 {
                    neck.push(2.6 - (z + 27.0).hypot(x - 11.0));
                }
            }
        }
        from = Some(*to);
    }
    let ends = |v: &[f64]| v.iter().fold((f64::MAX, f64::MIN), |a, b| (a.0.min(*b), a.1.max(*b)));
    println!("MEASURED rounds: over the end {:?}, in the corner {:?}", ends(&over), ends(&neck));
    assert!(over.len() > 50 && neck.len() > 50);
    assert!(ends(&over).0 > -1e-9 && ends(&over).1 < 0.21 && ends(&neck).0 > -1e-9 && ends(&neck).1 < 0.21);
    assert!(ends(&over).1 > 0.05 && ends(&neck).1 > 0.05, "the sides are as long as they may be");
}

#[test]
fn what_is_not_round_is_not_turned() {
    let hex = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s o=[0 0 0] z=[0 -1 0] x=[1 0 0]
point a sketch=s x=0 y=0
point b sketch=s x=6 y=0
point c sketch=s x=6 y=40
point d sketch=s x=0 y=40
line l1 sketch=s a=a b=b
line l2 sketch=s a=b b=c
line l3 sketch=s a=c b=d
line l4 sketch=s a=d b=a
revolve sh sketch=s outer=l1 axis_o=[0 0] axis_d=[0 1] angle=6.283185307179586
sketch q o=[0 0 -8] z=[0 0 1] x=[1 0 0]
point qa sketch=q x=-9 y=-9
point qb sketch=q x=9 y=-9
point qc sketch=q x=9 y=9
point qd sketch=q x=-9 y=9
line q1 sketch=q a=qa b=qb
line q2 sketch=q a=qb b=qc
line q3 sketch=q a=qc b=qd
line q4 sketch=q a=qd b=qa
extrude head sketch=q outer=q1 dir=[0 0 1] length=12 as=join into=sh
";
    let t = format!("{hex}{}turn t on=sh {T1}\n", lathe(14.0, -80.0, 1.0, 20.0));
    let w = refused(&t);
    assert!(w.starts_with("an end of the body is not round"), "{w}");
    assert!(refused(&t.replace("on=sh step", "on=head step")).starts_with("head is not a revolve"));
    // A mill's step on a lathe.
    let mill = format!("{hex}{}drill o on=sh points=[[0 0]] top=0 depth=2 peck=1 tool=1 feed=100 plunge=50 rpm=1000\n", lathe(14.0, -80.0, 1.0, 20.0));
    assert!(refused(&mill).starts_with("the machine is a lathe, and this program is not a lathe's"));
}
