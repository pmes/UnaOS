// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MAKE-FOLLOW (LEDGER SR1957): operations that take their figures from the feature. What they made is read back from the program's own
//! moves, never from the operation.

use doc_core::follow::leaving;
use doc_core::make::{check_make, limits};
use doc_core::{Replay, What, read, replay, write};
use make_core::{Checked, Move};
use sketch_core::{Arc2, Edge, EntityId, Loop, Vec2};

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

fn kept(name: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat").join(name)).unwrap()
}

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
    assert!(r.program.is_none() && r.failures.len() == 1, "{:?}", r.failures);
    r.failures[0].fault.words()
}

/// Where the program feeds straight down, once each in the order it gets there, and the lowest it goes there.
fn drilled(r: &Replay) -> Vec<[f64; 3]> {
    let mut out: Vec<[f64; 3]> = Vec::new();
    for m in &r.program.as_ref().unwrap().moves {
        if let Move::Linear { to, .. } = m {
            match out.iter_mut().find(|o| (o[0] - to.x).abs() < 1e-9 && (o[1] - to.y).abs() < 1e-9) {
                Some(o) => o[2] = o[2].min(to.z),
                None => out.push([to.x, to.y, to.z]),
            }
        }
    }
    out
}

/// The box and the floor of every feed.
fn reach(r: &Replay) -> [f64; 5] {
    r.program.as_ref().unwrap().moves.iter().fold([f64::MAX, f64::MIN, f64::MAX, f64::MIN, f64::MAX], |b, m| match m {
        Move::Linear { to, .. } | Move::Arc { to, .. } => [b[0].min(to.x), b[1].max(to.x), b[2].min(to.y), b[3].max(to.y), b[4].min(to.z)],
        _ => b,
    })
}

fn near(a: &[f64], b: &[f64], by: f64) {
    assert!(a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= by), "{a:?} is not {b:?}");
}

/// The point of a 118 degree drill `d` wide.
fn point(d: f64) -> f64 {
    0.5 * d / 59f64.to_radians().tan()
}

#[test]
fn the_holes_follow_the_design() {
    let doc = |d: f64, n: u32, x: f64, depth: &str| {
        format!("{PLATE}hole h on=p face=[extrude cap_end 0 0] at=[{x} 20] d={d} depth={depth}\npattern row of=h kind=linear dir=[1 0 0] spacing=15 count={n} dir2=[0 1 0] spacing2=10 count2=2\n{}drill o on=row peck=4 tool=11 {F}\n", mill(PLATE_STOCK, &[d]))
    };
    // Number 1 first, the row, then the next row; each to its own depth below the plate.
    let want = |n: usize, x: f64, z: f64| -> Vec<[f64; 3]> { (0..2).flat_map(|j| (0..n).map(move |i| [x + 15.0 * i as f64, 20.0 + 10.0 * j as f64, z])).collect() };
    for (d, n, x, depth, z) in [(8.0, 3, 10.0, "thru", -point(8.0)), (12.0, 3, 10.0, "thru", -point(12.0)), (8.0, 4, 10.0, "thru", -point(8.0)), (8.0, 3, 12.5, "thru", -point(8.0)), (8.0, 3, 10.0, "6", 4.0)] {
        let r = go(&doc(d, n, x, depth));
        let got = drilled(&r);
        assert_eq!(got.len(), 2 * n as usize);
        for (g, w) in got.iter().zip(want(n as usize, x, z)) {
            near(g, &w, 1e-9);
        }
        assert_eq!(r.notes.iter().filter(|n| n.1 == "o" && n.2.contains("flat floor")).count(), (depth != "thru") as usize);
    }
    // A blind hole made for a drill: its own point allowed for.
    let t = doc(8.0, 2, 10.0, "6 tip=118");
    near(&drilled(&go(&t))[0], &[10.0, 20.0, 4.0 - point(8.0)], 1e-9);
    // Reads back, and is written back as it was typed.
    assert_eq!(read(&write(&read(&t).unwrap())).unwrap(), read(&t).unwrap());
    assert!(write(&read(&t).unwrap()).ends_with(&format!("drill o on=row peck=4 tool=11 {F}\n")));
    // The hole changed and the drill not: both sizes.
    let t = doc(8.0, 2, 10.0, "thru").replace("d=8 depth", "d=12 depth");
    assert_eq!(refused(&t), "h is 12 mm wide and tool 11 is 8 mm; use a drill of 12 mm, or type points=, top= and depth= to drill it another size first");
    // The feature gone, and an operation that names what is no hole.
    let t = doc(8.0, 2, 10.0, "thru");
    let gone: String = t.lines().filter(|l| !l.starts_with("pattern")).map(|l| format!("{l}\n")).collect();
    assert_eq!(read(&gone).expect_err("gone").what, What::UnknownRef("row".into()));
    assert!(refused(&t.replace("drill o on=row", "drill o on=p")).starts_with("p is not a hole"));
    assert!(refused(&t.replace("tool=11", "tool=1")).starts_with("tool 1 is not a drill"));
    // Partly typed: the typed form, short of a key.
    assert_eq!(read(&t.replace("on=row peck", "on=row top=10 peck")).expect_err("half").what, What::MissingKey("points"));
}

#[test]
fn a_ring_of_holes_and_one_a_later_step_took_away() {
    let ring = format!("{PLATE}hole h on=p face=[extrude cap_end 0 0] at=[50 20] d=5 depth=thru\npattern ring of=h kind=circular axis_o=[40 20 0] axis_d=[0 0 1] angle=full count=4\n");
    let end = format!("{}drill o on=ring peck=4 tool=11 {F}\n", mill(PLATE_STOCK, &[5.0]));
    let got = drilled(&go(&format!("{ring}{end}")));
    for (g, w) in got.iter().zip([[50.0, 20.0], [40.0, 30.0], [30.0, 20.0], [40.0, 10.0]]) {
        near(&g[..2], &w, 1e-9);
    }
    assert_eq!(got.len(), 4);
    let cut = "sketch s9 o=[0 0 -1] z=[0 0 1] x=[1 0 0]
point q sketch=s9 x=30 y=20
circle k sketch=s9 centre=q r=6
extrude big sketch=s9 outer=k dir=[0 0 1] length=20 as=cut into=p
";
    assert_eq!(refused(&format!("{ring}{cut}{end}")), "the hole h at 30 20 is not on the body any more; a later step took its wall away, so take this one out or change that one");
}

const CUT: &str = "sketch s2 o=[0 0 10] z=[0 0 1] x=[1 0 0]
point m sketch=s2 x=30 y=20
circle rim sketch=s2 centre=m r=12
point m2 sketch=s2 x=30 y=20
circle post sketch=s2 centre=m2 r=4
extrude well sketch=s2 outer=rim dir=[0 0 -1] length=6 as=cut into=p
";

#[test]
fn the_pocket_follows_the_cut() {
    let doc = |r: f64, deep: f64| format!("{PLATE}{}{}pocket o on=well stepover=2 chord=0.01 climb=yes tool=1 {F}\n", CUT.replace("r=12", &format!("r={r}")).replace("length=6", &format!("length={deep}")), mill(PLATE_STOCK, &[]));
    for (r, deep) in [(12.0, 6.0), (12.0, 4.0), (15.0, 6.0), (12.0, 30.0)] {
        // A post left in a cut right through would fall out: that one has none.
        let post = if deep < 10.0 { 4.0 } else { 0.0 };
        let doc = |r, deep| if post > 0.0 { doc(r, deep) } else { doc(r, deep).replace("point m2 sketch=s2 x=30 y=20\ncircle post sketch=s2 centre=m2 r=4\n", "") };
        let p = go(&doc(r, deep));
        // The tool's middle comes to within its radius of the wall, never nearer, and the floor is the cut's or the plate's.
        near(&reach(&p), &[30.0 - r + 3.0, 30.0 + r - 3.0, 20.0 - r + 3.0, 20.0 + r - 3.0, (10.0 - deep).max(0.0)], 0.0101);
        let c = checked(&doc(r, deep));
        let ring = core::f64::consts::PI * (r * r - post * post) * deep.min(10.0);
        assert!((c.removed() / ring - 1.0).abs() < 0.02, "{} of {ring}", c.removed());
    }
    // A slot, a counterbore, and a pattern of slots.
    let slot = format!("{PLATE}hole h on=p face=[extrude cap_end 0 0] at=[20 20] d=8 depth=5 slot=[20 90]\npattern two of=h kind=linear dir=[1 0 0] spacing=30 count=2\n{}pocket o on=two stepover=2 chord=0.01 climb=yes tool=1 {F}\n", mill(PLATE_STOCK, &[]));
    near(&reach(&go(&slot)), &[19.0, 51.0, 13.0, 27.0, 5.0], 0.0101);
    checked(&slot);
    let narrow = slot.replace("d=8", "d=5");
    assert_eq!(refused(&narrow), "tool 1 is too wide for this cut; use a narrower one");
    let cb = format!("{PLATE}hole h on=p face=[extrude cap_end 0 0] at=[20 20] d=5 depth=thru cbore=[14 4]\n{}drill dr on=h peck=4 tool=11 {F}\npocket o on=h stepover=2 chord=0.01 climb=yes tool=1 {F}\n", mill(PLATE_STOCK, &[5.0]));
    let r = go(&cb);
    assert!(r.notes.iter().any(|n| n.1 == "dr" && n.2 == "only the bore of h is drilled; its counterbore is still to cut, with pocket on=h"));
    checked(&cb);
}

#[test]
fn what_does_not_open_upwards_is_a_second_setup() {
    let below = CUT.replace("o=[0 0 10]", "o=[0 0 0]").replace("dir=[0 0 -1]", "dir=[0 0 1]");
    let p = |c: &str, on: &str| format!("{PLATE}{c}{}pocket o on={on} stepover=2 chord=0.01 climb=yes tool=1 {F}\n", mill(PLATE_STOCK, &[5.0]));
    let turned = "well does not open upwards, so this machine cannot reach it from above; turn the part over or on its side, which is a second setup: put this step after a side line (side <id> down=<the face it then stands on> zero=[x y z])";
    assert_eq!(refused(&p(&below, "well")), turned);
    // One from the side.
    let side = "sketch s2 o=[0 0 0] z=[0 -1 0] x=[1 0 0]
point m sketch=s2 x=30 y=5
circle rim sketch=s2 centre=m r=3
extrude well sketch=s2 outer=rim dir=[0 1 0] length=6 as=cut into=p
";
    assert_eq!(refused(&p(side, "well")), turned);
    let h = |face: &str, depth: &str| format!("{PLATE}hole h on=p face=[extrude {face} 0 0] at=[20 20] d=5 depth={depth}\n{}drill o on=h peck=4 tool=11 {F}\n", mill(PLATE_STOCK, &[5.0]));
    assert!(refused(&h("cap_start", "6")).starts_with("h does not open upwards"));
    // Through is through, from whichever side it was drawn.
    near(&drilled(&go(&h("cap_start", "thru")))[0], &[20.0, 20.0, -point(5.0)], 1e-9);
    assert!(refused(&p(&CUT.replace("length=6", "length=6 taper=0.05"), "well")).starts_with("the walls of well lean"));
    assert!(refused(&p("", "p")).starts_with("p is not a cut"));
}

/// Metal is left on the round, never taken: by at most the chord, for a round about a centre in the air and one about a centre in the metal.
#[test]
fn a_round_made_of_straight_sides_leaves_metal() {
    let round = |r: f64, sweep: f64| Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::new(3.0, 4.0), radius: r, start: 0.3, sweep }, src: EntityId(0) }], area: 0.0 };
    for (r, chord) in [(12.0, 0.01), (2.0, 0.05), (0.02, 0.05), (400.0, 0.01)] {
        for sweep in [std::f64::consts::TAU, -std::f64::consts::TAU] {
            let p = leaving(&round(r, sweep), chord);
            assert!(p.len() >= 3);
            // Every point of every side, against the round itself.
            let (mut lo, mut hi) = (f64::MAX, f64::MIN);
            for i in 0..p.len() {
                let (a, b) = (p[i], p[(i + 1) % p.len()]);
                for k in 0..=64 {
                    let t = k as f64 / 64.0;
                    let q = (a.x + (b.x - a.x) * t - 3.0).hypot(a.y + (b.y - a.y) * t - 4.0) - r;
                    (lo, hi) = (lo.min(q), hi.max(q));
                }
            }
            if sweep > 0.0 {
                assert!(hi <= 1e-9 && lo >= -chord.max(0.0) - 1e-9, "the air inside: {lo} {hi}");
            } else {
                assert!(lo >= -1e-9 && hi <= chord + 1e-9, "the metal inside: {lo} {hi}");
            }
        }
    }
}

#[test]
fn the_contour_follows_the_body() {
    let doc = |w: f64| format!("{}{}contour o on=p chord=0.02 tool=1 {F}\n", PLATE.replace("x=80", &format!("x={w}")), mill(PLATE_STOCK, &[]));
    for w in [80.0, 72.0] {
        let r = go(&doc(w));
        near(&reach(&r), &[-3.0, w + 3.0, -3.0, 43.0, 0.0], 0.0251);
        checked(&doc(w));
    }
    // A foot below and an arm above it, out over the side: no one level is the outline.
    let arm = "sketch s3 o=[0 0 10] z=[0 0 1] x=[1 0 0]
point u1 sketch=s3 x=60 y=10
point u2 sketch=s3 x=95 y=10
point u3 sketch=s3 x=95 y=30
point u4 sketch=s3 x=60 y=30
line v1 sketch=s3 a=u1 b=u2
line v2 sketch=s3 a=u2 b=u3
line v3 sketch=s3 a=u3 b=u4
line v4 sketch=s3 a=u4 b=u1
extrude arm sketch=s3 outer=v1 dir=[0 0 1] length=5 as=join into=p
";
    assert!(refused(&doc(80.0).replace("machine mill", &format!("{arm}machine mill"))).starts_with("some of the body stands out past its outline"));
}

/// Round a disc, 20 mm in radius: every point of every side at least the tool's radius off it, and no more than the chords past that.
#[test]
fn a_contour_round_a_disc_never_comes_nearer_than_the_tool() {
    for chord in [0.02, 0.1] {
        let t = format!("vug-doc version=1 lin=1e-6 ang=1e-9
sketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s x=30 y=20
circle k sketch=s centre=a r=20
extrude p sketch=s outer=k dir=[0 0 1] length=10
{}contour o on=p chord={chord} tool=1 {F}
", mill(PLATE_STOCK, &[]));
        let (mut at, mut lo, mut hi, mut n) = ([0.0f64; 3], f64::MAX, 0.0f64, 0);
        for m in &go(&t).program.as_ref().unwrap().moves {
            let (to, centre) = match m {
                Move::Rapid { to } | Move::Linear { to, .. } => (to, None),
                Move::Arc { to, centre, .. } => (to, Some(centre)),
                _ => continue,
            };
            // The last level's sides only, and its short rounds by the point the round is about.
            if at[2] == 0.0 && to.z == 0.0 {
                n += 1;
                for k in 0..=8 {
                    let t = k as f64 / 8.0;
                    let (mut x, mut y) = (at[0] + (to.x - at[0]) * t, at[1] + (to.y - at[1]) * t);
                    if let Some(c) = centre {
                        let (r, d) = ((at[0] - c.x).hypot(at[1] - c.y), (x - c.x).hypot(y - c.y));
                        (x, y) = (c.x + (x - c.x) * r / d, c.y + (y - c.y) * r / d);
                    }
                    let q = (x - 30.0).hypot(y - 20.0) - 20.0 - 3.0;
                    (lo, hi) = (lo.min(q), hi.max(q));
                }
            }
            at = [to.x, to.y, to.z];
        }
        println!("MEASURED disc, chord {chord}: {n} moves, {lo:.4} to {hi:.4} mm off");
        assert!(n > 20 && lo > -1e-9 && hi < 1.5 * chord);
    }
}

/// The kept parts, each cut from its block by steps that name the features only, and held against the finished part.
#[test]
fn the_kept_parts_are_made() {
    let run = |name: &str, stock: [f64; 6], drills: &[f64], ops: &str| {
        let t = format!("{}{}{ops}", kept(name), mill(stock, drills)).replace("$F", F);
        let clock = std::time::Instant::now();
        let r = go(&t);
        let s = clock.elapsed().as_secs_f64();
        let clock = std::time::Instant::now();
        go(&format!("{}{}", kept(name), mill(stock, drills)));
        let bare = clock.elapsed().as_secs_f64();
        let c = checked(&t);
        println!("MADE {name}: {} moves, replay {s:.3} s ({bare:.3} s with no operation), removed {:.0} mm3, left {:?}, notes {:?}", r.program.as_ref().unwrap().moves.len(), c.removed(), c.left(), r.notes.iter().map(|n| &n.2).collect::<Vec<_>>());
        r
    };
    let r = run("vugcut/parts/plate-three-holes.vug", [120.0, 80.0, 10.0, -10.0, -10.0, 0.0], &[6.6], "drill op_a on=h1 peck=4 tool=11 $F\ndrill op_b on=h2 peck=4 tool=11 $F\npocket op_c on=h2 stepover=1 chord=0.01 climb=yes tool=2 $F\ndrill op_d on=h3 peck=4 tool=11 $F\ncontour op_e on=plate chord=0.02 tool=1 $F\n");
    assert_eq!(r.notes.len(), 2);
    run("vugparts/parts/11-link.vug", [100.0, 40.0, 12.0, -20.0, -20.0, 0.0], &[8.0], "drill op_a on=h peck=4 tool=11 $F\ncontour op_e on=bar chord=0.02 tool=1 $F\n");
    run("vugedge/parts/10-spur-gear.vug", [70.0, 70.0, 12.0, -35.0, -35.0, 0.0], &[12.0], "drill op_a on=bore peck=4 tool=11 $F\ncontour op_e on=gear chord=0.02 tool=2 $F\n");
    let r = run("vugmodel/parts/01-bearing-housing.vug", [120.0, 120.0, 35.0, -60.0, -60.0, 0.0], &[9.0], "drill op_a on=bolts peck=4 tool=11 $F\ncontour op_e on=flange chord=0.02 tool=1 $F\n");
    // Round the flange, 50 mm in radius, with a 6 mm tool: outside it, by no more than the two chords.
    near(&reach(&r), &[-53.0, 53.0, -53.0, 53.0, -point(9.0)], 0.0451);
    let q = 28.2842712474619;
    for (g, w) in drilled(&r).iter().zip([[q, q], [-q, q], [-q, -q], [q, -q]]) {
        near(&g[..2], &w, 1e-9);
    }
}
