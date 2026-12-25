// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MAKE-TURN-INSIDE (LEDGER SR1966): a hole drilled on a lathe's centre line and bored to the design's. MAKE-PART-OFF (SR1967): the part cut
//! off its bar.

use core::f64::consts::PI;
use doc_core::make::{MakeFault, check_make, limits};
use doc_core::{Replay, read, replay, write};
use make_core::{Checked, Move, Refusal, Vec3};

fn kept(name: &str) -> String {
    std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugmake2/parts/{name}.vug", env!("CARGO_MANIFEST_DIR"))).expect("the document")
}

fn go(t: &str) -> (Replay, Result<Checked, MakeFault>) {
    let d = read(t).unwrap_or_else(|e| panic!("{e:?}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| (&f.id, f.fault.words())).collect::<Vec<_>>());
    let c = check_make(&d, &r, &limits(1 << 36));
    (r, c)
}

fn removed(t: &str) -> f64 {
    go(t).1.unwrap_or_else(|e| panic!("{}: {}", e.id, e.words())).removed()
}

fn refused(t: &str) -> String {
    let d = read(t).unwrap_or_else(|e| panic!("{e:?}"));
    let r = replay(&d, d.tol);
    r.failures.first().unwrap_or_else(|| panic!("not refused")).fault.words()
}

fn without(t: &str, drop: &str) -> String {
    t.lines().filter(|l| !l.starts_with(drop)).map(|l| format!("{l}\n")).collect()
}

fn swap(t: &str, a: &str, b: &str) -> String {
    assert_eq!(t.matches(a).count(), 1, "{a}");
    t.replace(a, b)
}

/// The widest the operation `id` cuts at the depth `z`, by where its program's point passes it at a feed.
fn wide(r: &Replay, id: &str, z: f64) -> f64 {
    let o = r.op_moves.iter().find(|o| o.id == id).unwrap();
    let (mut from, mut x) = (None::<Vec3>, 0.0f64);
    for m in &r.program.as_ref().unwrap().moves[o.from..o.to] {
        let (Move::Rapid { to } | Move::Linear { to, .. }) = m else { continue };
        if let (Some(a), Move::Linear { .. }) = (from, m) {
            if (a.z - z) * (to.z - z) < 0.0 {
                x = x.max(a.x + (to.x - a.x) * (a.z - z) / (a.z - to.z));
            }
        }
        from = Some(*to);
    }
    x
}

fn near(got: f64, want: f64, by: f64, what: &str) {
    println!("MEASURED {what}: {got:.2} mm3, by the drawing {want:.2} ({:+.2} percent)", 100.0 * (got / want - 1.0));
    assert!((got / want - 1.0).abs() < by, "{what}: {got} of {want}");
}

/// A bushing: r 8 through, r 12 for the first 20 with a chamfer of 1 at its mouth, out of a drilled r 7.
#[test]
fn a_bushing_is_drilled_and_bored() {
    let t = kept("05-bushing");
    let (r, _) = go(&t);
    for (z, x) in [(-5.0, 12.0), (-19.0, 12.0), (-25.0, 8.0), (-49.0, 8.0)] {
        assert!((wide(&r, "seat", z) - x).abs() < 1e-9, "at {z}: {}", wide(&r, "seat", z));
    }
    let clock = std::time::Instant::now();
    let whole = removed(&t);
    println!("MEASURED the check {:.2} s, {} moves", clock.elapsed().as_secs_f64(), r.program.as_ref().unwrap().moves.len());
    // Pappus and prisms: r 12 for 20 and r 8 for 30 less r 7 for 50, and the chamfer's ring; the nose runs 0.4 on at r 8.
    let ring = PI * (13.0 * 13.0 + 13.0 * 12.0 + 12.0 * 12.0) / 3.0 - PI * 144.0;
    near(whole - removed(&without(&t, "bore ")), PI * (144.0 * 20.0 + 64.0 * 30.4 - 49.0 * 50.4) + ring, 0.02, "the bore");
    // The drill: its cylinder from the faced end, and its point.
    let cone = 7.0 / (59.0f64).to_radians().tan();
    near(removed(&without(&t, "bore ")) - removed(&without(&without(&t, "bore "), "drill ")), PI * 49.0 * (56.0 - cone + cone / 3.0), 0.01, "the drilled hole");
    // It writes back, and goes to the controller and comes back the same.
    let d = read(&t).unwrap();
    assert_eq!(write(&d), t);
    let p = r.program.unwrap();
    let g = make_core::gcode::write(&p, make_core::gcode::Dialect::LinuxCnc).unwrap();
    let back = make_core::gcode::read(&g, make_core::gcode::Dialect::LinuxCnc).unwrap();
    assert_eq!(back.moves.len(), p.moves.len());
    // Never fast into the hole.
    let mut from = None::<Vec3>;
    for m in &p.moves {
        let (Move::Rapid { to } | Move::Linear { to, .. }) = m else { continue };
        if let (Move::Rapid { .. }, Some(a)) = (m, from) {
            assert!(to.z >= a.z || to.z > 0.0 || to.x > 20.0, "{a:?} {to:?}");
        }
        from = Some(*to);
    }
}

/// A cup: r 11 for 30, a flat floor, out of a flat drill's r 7 as deep.
#[test]
fn a_cup_has_its_floor() {
    let t = kept("05-cup");
    let c = go(&t).1.unwrap_or_else(|e| panic!("{}: {}", e.id, e.words()));
    near(c.removed() - removed(&without(&t, "bore ")), PI * (121.0 - 49.0) * 30.0, 0.02, "the cup's bore");
    // What stays on is the nose's round in the corner, 0.4 square less its quarter circle, run round.
    println!("MEASURED left {:.2}", c.left());
    // Another hole from its other end is another end's.
    let both = swap(&swap(&t, "point a sketch=s x=0 y=0\n", "point a sketch=s x=5 y=0\npoint g sketch=s x=5 y=5\npoint h sketch=s x=0 y=5\n"), "line l6 sketch=s a=f b=a\n", "line l6 sketch=s a=f b=h\nline l7 sketch=s a=h b=g\nline l8 sketch=s a=g b=a\n");
    near(removed(&both), c.removed(), 1e-6, "with a hole at each end");
    // Drilled to a point, the floor would have the cone's metal ahead of the bar.
    let e = go(&swap(&t, "sig=3.141592653589793", "sig=2.0594885173533086")).1.expect_err("a cone on the floor");
    assert!(matches!(e.refusal, Refusal::CutTooDeep { tool: 3, .. }), "{e:?}");
}

#[test]
fn what_a_bar_cannot_bore_is_refused_with_its_figures() {
    let t = kept("05-bushing");
    assert_eq!(refused(&swap(&t, "dmin=11", "dmin=15")), "the hole is 14 mm wide when tool 3 goes in, and it needs 15 mm; drill a wider one first, or use a slimmer boring bar");
    assert!(refused(&swap(&t, "dmin=11 lf=60", "dmin=11 lf=45")).contains("mm deep, and tool 3 is 45 mm long"));
    // The bar held 25 is free to 65 from the finished end; held 40, to 50.
    assert!(refused(&swap(&t, "chuck=25", "chuck=38")).contains("into the length the chuck holds"));
    assert!(refused(&swap(&t, "to=56 ", "to=66 ")).contains("into the length the chuck holds"));
    assert!(refused(&without(&t, "drill ")).starts_with("no hole is drilled for the boring bar"));
    assert!(refused(&swap(&t, "bore seat on=bush step=1 ", "bore seat on=bush step=2 ")).starts_with("step= takes more than 0 mm"));
    assert!(refused(&swap(&t, "chord=0.005 tool=3", "chord=0.005 tool=1")).starts_with("that tool is no boring bar"));
    assert!(refused(&swap(&t, "peck=8 tool=2", "peck=8 tool=3")).starts_with("that tool is no drill"));
    assert!(refused(&swap(&t, "lead=95 dmin", "lead=60 dmin")).starts_with("that tool is no boring bar; name one with kind=boring, its lead= angle from 90"));
    // From the other end the hole is narrow at its mouth and wide inside.
    let other = t.replace("chord=0.005 tool=1 feed=0.2", "chord=0.005 flip=yes tool=1 feed=0.2").replace("peck=8 ", "peck=8 flip=yes ").replace("chord=0.005 tool=3", "chord=0.005 flip=yes tool=3");
    assert_eq!(refused(&other), "the hole widens again 30 mm from the free end, and a boring bar cuts none that is wider inside than at its mouth; stop before it with to=, or bore it from the other end, which is a second setup");
    assert!(go(&other.replace("bore seat on=bush step=1 leave=0.2 chord=0.005", "bore seat on=bush step=1 leave=0.2 chord=0.005 to=29")).1.is_ok());
    // A drill as wide as the hole leaves nothing; one wider is a gouge.
    let wider = |d: &str| go(&without(&swap(&t, "dc=14", d), "bore ")).1;
    assert!(wider("dc=16").is_ok());
    assert!(matches!(wider("dc=16.2").unwrap_err().refusal, Refusal::Gouge { .. }));
    // Too shallow a hole ahead of the bar: metal in its way.
    let e = go(&swap(&t, "to=56 ", "to=40 ")).1.expect_err("a blind hole");
    assert!(matches!(e.refusal, Refusal::CutTooDeep { tool: 3, .. }), "{e:?}");
    // The cup's other end has no hole.
    let cup = kept("05-cup").replace("peck=8 ", "peck=8 flip=yes ").replace("chord=0.005 tool", "chord=0.005 flip=yes tool");
    let d = read(&cup).unwrap();
    assert!(replay(&d, d.tol).failures.iter().any(|f| f.id == "seat" && f.fault.words().starts_with("there is no round hole in the middle of this end")));
}

/// What was bored is gone for the side that follows: a cross hole takes the wall's metal and no more.
#[test]
fn a_cross_hole_after_it_meets_an_empty_middle() {
    let t = swap(&kept("05-bushing"), "machine lathe", "hole cross on=bush face=[swept revolve l2] at=[40 0] d=4 depth=12\nmachine lathe");
    let t = format!("{t}side bench up=[1 0 0] zero=[20 0 40]
machine mill name=\"mill\" kind=mill3 kinematics=cartesian units=mm envelope=[[-100 -100 -60] [150 100 80]] safe_z=20 power=spindle power_max=24000 ask_above=20000 loaded=1
axis axis=x min=-100 max=150 max_feed=5000 max_accel=500 rapid=8000
axis axis=y min=-100 max=100 max_feed=5000 max_accel=500 rapid=8000
axis axis=z min=-60 max=80 max_feed=2000 max_accel=300 rapid=4000
tool number=1 kind=drill dc=4 lf=40 apmx=4 nof=2 sig=3.141592653589793
drill oil on=cross peck=4 tool=1 feed=200 plunge=100 rpm=3000
");
    let d = read(&t).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| (&f.id, f.fault.words())).collect::<Vec<_>>());
    let c = doc_core::make::check_sides(&d, &r, &limits(1 << 36), &mut |_| true).unwrap_or_else(|e| panic!("{}", e.words()));
    // From r 20 to r 12, the two round faces' dish next to nothing at this width.
    near(c[1].removed(), PI * 4.0 * 8.0, 0.06, "the cross hole");
}

/// The blade's cut behind the bushing, and that what is left on is then the part's own: nothing of the bar.
#[test]
fn a_bushing_is_cut_off_its_bar() {
    let t = kept("05-bushing-off");
    let (r, c) = go(&t);
    let c = c.unwrap_or_else(|e| panic!("{}: {}", e.id, e.words()));
    // A ring from the bar's r 22 to the drilled r 7, 3 wide, less what the turning and the boring took of it, 0.4 past the end; and what the
    // drill's point left standing where it narrows, from 51.79 to 53 in.
    let k = (59.0f64).to_radians().tan();
    let (h, low) = (53.0 - (56.0 - 7.0 / k), 3.0 * k);
    let want = PI * (22.0 * 22.0 - 49.0) * 3.0 - PI * (22.0 * 22.0 - 400.0) * 0.4 - PI * (64.0 - 49.0) * 0.4 + PI * h * (49.0 - (49.0 + 7.0 * low + low * low) / 3.0);
    near(c.removed() - removed(&without(&t, "part_off ")), want, 0.01, "the blade's cut");
    assert!(c.left() < 40.0, "{}", c.left());
    let p = r.program.unwrap();
    let last = p.moves.iter().filter_map(|m| if let Move::Linear { to, .. } = m { Some(*to) } else { None }).next_back().unwrap();
    assert!((last.x + 0.2).abs() < 1e-9 && (last.z + 53.0).abs() < 1e-9, "{last:?}");
    assert!(c.unchecked().iter().any(|w| w.starts_with("the part comes free of the bar")) && !c.unchecked().iter().any(|w| w.starts_with("the part is not cut")));
    assert_eq!(write(&read(&t).unwrap()), t);
    // By a stub, only as far as the stub: here the hole is wider than it.
    assert!(go(&swap(&t, "past=0.2", "stub=3")).1.is_ok());
    let no = |a: &str, b: &str| refused(&swap(&t, a, b));
    assert_eq!(no("past=0.2", "past=1.6"), "past= takes 0 mm to half the blade's width; change it");
    assert_eq!(no("past=0.2", "stub=0"), "stub= takes more than 0 mm and less than the bar is wide; change it, or use past= to cut right through");
    assert!(no(" past=0.2", "").starts_with("say how the cut ends") && no("past=0.2", "past=0.2 stub=2").starts_with("say how the cut ends"));
    assert_eq!(no("width=3 lf=25", "width=3 lf=20"), "move 9 cuts 22.2 mm deep, and tool 4 is 20 mm long; use a longer tool, or cut less deep");
    assert!(no("chuck=25", "chuck=38").contains("into the length the chuck holds"));
    assert!(no("past=0.2 tool=4", "past=0.2 tool=1").starts_with("that tool is no parting blade"));
    // Nothing after it on its side.
    let bore = t.lines().find(|l| l.starts_with("bore ")).unwrap().to_string();
    let late = format!("{}{bore}\n", without(&t, "bore "));
    assert_eq!(refused(&late), "the step before it cuts the part off its bar, and nothing holds it after that; put this one before it, or on a side of its own");
}

/// A stud cut to a stub, then turned over and drilled from its back: the bar that stood there is not in the drill's way, the stub is.
#[test]
fn the_bar_behind_a_cut_is_gone_for_the_next_side() {
    let t = kept("05-stud-off");
    let d = read(&t).unwrap();
    let all = |t: &str| {
        let d = read(t).unwrap();
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| (&f.id, f.fault.words())).collect::<Vec<_>>());
        doc_core::make::check_sides(&d, &r, &limits(1 << 36), &mut |_| true).map_err(|e| e.words())
    };
    let c = all(&t).unwrap();
    assert_eq!(replay(&d, d.tol).notes.iter().map(|n| &n.2[..]).collect::<Vec<_>>(), ["a stub 3 mm thick holds the part when the cut ends; break it or saw it, and dress the part's end"]);
    near(c[1].removed(), PI * 6.25 * 8.0, 0.05, "the hole in its back");
    // The stub, r 1.5 and the blade's 3 high, is still on the part: cut through, it is not.
    let through = all(&swap(&t, "stub=3", "past=0")).unwrap();
    near(c[0].left() - through[0].left(), PI * 2.25 * 3.0, 0.05, "the stub");
    // Not cut off, the bar is still there, longer than the drill.
    let e = all(&without(&t, "part_off ")).map(|c| c[1].removed());
    println!("not cut off: {e:?}");
    assert!(e.is_err());
}
