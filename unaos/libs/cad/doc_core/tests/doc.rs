//! VUGDOC (LEDGER SR480): the design document round-trips byte for byte, replays to the same solids the cores give on
//! the direct call, names a broken statement by its line, writes every f64 so it reads back to the same bits, and
//! reads a hand-edited copy to the same Doc.

use brep_core::{Frame, extrude, properties, revolve};
use doc_core::{Cons, Doc, Fault, Failure, PRef, RefKind, Stmt, What, brep_profile, f64_text, read, replay, write};
use make_core::Move;
use sketch_core::{Constraint, PointRef, Sketch, Tol, Vec2, profiles, solve};
use std::f64::consts::PI;

/// Two sketches, one extrude, one revolve, a machine with two Ops.
const DOC_A: &str = r#"vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point p1 sketch=s1 x=0 y=0
point p2 sketch=s1 x=10 y=0
point p3 sketch=s1 x=10 y=8
point p4 sketch=s1 x=0 y=8
line l1 sketch=s1 a=p1 b=p2
line l2 sketch=s1 a=p2 b=p3
line l3 sketch=s1 a=p3 b=p4
line l4 sketch=s1 a=p4 b=p1
horizontal h1 sketch=s1 line=l1
horizontal h2 sketch=s1 line=l3
vertical v1 sketch=s1 line=l2
vertical v2 sketch=s1 line=l4
fix f1 sketch=s1 p=p1 at=[0 0]
distance d1 sketch=s1 a=p1 b=p2 d=10
distance d2 sketch=s1 a=p2 b=p3 d=8
sketch s2 o=[0 0 0] z=[0 -1 0] x=[1 0 0]
point q1 sketch=s2 x=2 y=0
point q2 sketch=s2 x=5 y=0
point q3 sketch=s2 x=5 y=6
point q4 sketch=s2 x=2 y=6
line m1 sketch=s2 a=q1 b=q2
line m2 sketch=s2 a=q2 b=q3
line m3 sketch=s2 a=q3 b=q4
line m4 sketch=s2 a=q4 b=q1
fix g1 sketch=s2 p=q1 at=[2 0]
fix g2 sketch=s2 p=q2 at=[5 0]
fix g3 sketch=s2 p=q3 at=[5 6]
fix g4 sketch=s2 p=q4 at=[2 6]
point qc sketch=s2 x=30 y=30
arc a1 sketch=s2 centre=qc r=2 start=0 end=1.5
radius r1 sketch=s2 circle=a1 r=2
extrude e1 sketch=s1 outer=l1 dir=[0 0 1] length=5
revolve e2 sketch=s2 outer=m1 axis_o=[0 0] axis_d=[0 1] angle=6.283185307179586
machine mill name="Shop mill \"A\"" kind=mill3 kinematics=cartesian units=mm envelope=[[-50 -50 -60] [100 100 50]] safe_z=10 power=spindle power_max=24000 ask_above=20000 loaded=1
axis axis=x min=-50 max=100 max_feed=5000 max_accel=500 rapid=8000
axis axis=y min=-50 max=100 max_feed=5000 max_accel=500 rapid=8000
axis axis=z min=-60 max=50 max_feed=2000 max_accel=300 rapid=4000
tool number=1 kind=flat_end dc=6 lf=40 apmx=2 nof=2 sig=0
tool number=2 kind=drill dc=3 lf=50 apmx=10 nof=2 sig=2.0943951023931953
stock shape=box size=[10 8 5] origin=[0 0 0]
fixture name="vise" keepout=[[[-40 -10 -20] [-20 20 5]]]
drill dr1 on=e1 points=[[2 2] [8 6]] top=5 depth=4 peck=1 tool=2 feed=300 plunge=100 rpm=10000
contour ct1 on=e1 profile=[[0 0] [10 0] [10 8] [0 8]] top=5 depth=5 side=outside tool=1 feed=800 plunge=200 rpm=18000
"#;

/// Every statement kind: a circle, the nineteen constraints, the six Ops (the refused ones as data), a cylinder stock,
/// a scan with a poses file, strings needing every escape.
const DOC_ALL: &str = r#"vug-doc version=1 lin=0.000001 ang=1e-9
sketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s x=0 y=0
point b sketch=s x=10 y=0
point c sketch=s x=3 y=4
line l sketch=s a=a b=b
line k sketch=s a=b b=c
circle o sketch=s centre=c r=2.5
arc w sketch=s centre=a r=1 start=0.1 end=3
coincident c01 sketch=s a=l.start b=w.end
on_line c02 sketch=s p=c line=l
on_circle c03 sketch=s p=b circle=o
horizontal c04 sketch=s line=l
vertical c05 sketch=s line=k
parallel c06 sketch=s a=l b=k
perpendicular c07 sketch=s a=l b=k
tangent_line_circle c08 sketch=s line=k circle=o
tangent_circles c09 sketch=s a=o b=w
equal_length c10 sketch=s a=l b=k
equal_radius c11 sketch=s a=o b=w
distance c12 sketch=s a=a b=w.centre d=12.5
distance_point_line c13 sketch=s p=c line=l d=-3e-7
angle c14 sketch=s a=l b=k angle=1.5707963267948966
radius c15 sketch=s circle=o r=2.5
diameter c16 sketch=s circle=w d=2
fix c17 sketch=s p=a at=[0 0]
midpoint c18 sketch=s p=c line=l
symmetric c19 sketch=s a=a b=k.end line=l
extrude f sketch=s outer=l dir=[0 0 1] length=1e-300
machine m name="tab\there \\ back \"q\" ü \u{1}" kind=fdm3 kinematics=cartesian units=inch envelope=[[0 0 0] [10 10 10]] safe_z=5 power=extruder power_max=260 ask_above=240
axis axis=c min=-1 max=1 max_feed=1 max_accel=1 rapid=1
tool number=7 kind=nozzle dc=0.4 lf=10 apmx=0.2 nof=1 sig=0
stock shape=cylinder radius=3 height=4 origin=[1 2 3]
fixture name="" keepout=[]
drill o1 on=f points=[] top=0 depth=1 peck=0 tool=7 feed=1 plunge=1 rpm=1
contour o2 on=f profile=[[0 0] [1 0] [1 1]] top=0 depth=1 side=inside tool=7 feed=1 plunge=1 rpm=1
pocket o3 on=f outline=[[0 0] [4 0] [4 4]] islands=[[[1 1] [2 1] [2 2]] []] top=0 depth=1 stepover=0.5 chord=0.01 climb=yes tool=7 feed=1 plunge=1 rpm=1
face o4 on=f lo=[0 0] hi=[4 4] top=0 depth=0.25 stepover=2 along=x tool=7 feed=1 plunge=1 rpm=1
slice o7 on=f triangles=[[[0 0 0] [1 0 0] [0 1 0]] [[0 0 0] [0 1 0] [0 0 1]]] tool=7 layer_h=0.2 first_layer=0.3 width=0.45 perimeters=2 density=0.2 top_layers=3 bottom_layers=3 filament=1.75 print_feed=3000 first_layer_feed=1200 retract=1 retract_feed=2400 retract_min_travel=2 z_hop=0.2 hotend_c=210 bed_c=60
print_layers o5 on=f slices=[[0.2 [[[0 0] [1 0] [1 1]]]] [0.4 []]] tool=7
laser_cut o6 on=f polylines=[[[0 0] [1 1]] [[2 2] [3 3] [4 4]]] passes=3
scan sc path="scans/part 1.prb" pose=file poses="scans/poses.txt" confidence=0.75
scan sd path="x" pose=icp confidence=1
"#;

fn round_trip(text: &str) -> Doc {
    let d = read(text).unwrap_or_else(|r| panic!("read: {r:?}"));
    let s1 = write(&d);
    let d2 = read(&s1).unwrap_or_else(|r| panic!("re-read: {r:?}\n{s1}"));
    assert_eq!(d2, d, "read(write(d)) == d");
    let s2 = write(&d2);
    assert_eq!(s1, s2, "write -> read -> write byte-equal");
    d
}

#[test]
fn two_sketches_extrude_revolve_machine_two_ops_round_trip_byte_equal() {
    let d = round_trip(DOC_A);
    assert_eq!(d.stmts.len(), 44);
    assert_eq!(d.line(0), 2);
    let ops = d.stmts.iter().filter(|s| matches!(s, Stmt::Op { .. })).count();
    assert_eq!(ops, 2);
}

#[test]
fn every_statement_kind_round_trips() {
    let d = round_trip(DOC_ALL);
    let n = d.stmts.iter().filter(|s| matches!(s, Stmt::Constraint { .. })).count();
    assert_eq!(n, 19, "all nineteen constraints");
    let name = d.stmts.iter().find_map(|s| if let Stmt::Machine(m) = s { Some(m.name.clone()) } else { None });
    assert_eq!(name.as_deref(), Some("tab\there \\ back \"q\" ü \u{1}"));
    assert!(d.stmts.contains(&Stmt::Constraint {
        id: "c01".into(),
        sketch: "s".into(),
        c: Cons::Coincident(PRef::Start("l".into()), PRef::End("w".into())),
    }));
    // A Doc built in code writes and reads back; its lines are where `write` puts them.
    let mut built = Doc::new(Tol { lin: 1e-6, ang: 1e-9 });
    built.stmts = d.stmts.clone();
    let again = read(&write(&built)).unwrap();
    assert_eq!(again, d);
    assert_eq!(again.lines, (0..d.stmts.len() as u32).map(|i| i + 2).collect::<Vec<_>>());
    assert_eq!(built.line(3), 5);
}

/// The direct call: the same sketch through sketch_core, profiles, brep_core.
fn direct_s1() -> f64 {
    let mut sk = Sketch::new();
    let p: Vec<_> = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)].iter().map(|&(x, y)| sk.add_point(x, y)).collect();
    let l: Vec<_> = (0..4).map(|i| sk.add_line(p[i], p[(i + 1) % 4]).unwrap()).collect();
    for c in [
        Constraint::Horizontal(l[0]),
        Constraint::Horizontal(l[2]),
        Constraint::Vertical(l[1]),
        Constraint::Vertical(l[3]),
        Constraint::Fix(PointRef::Point(p[0]), Vec2::new(0.0, 0.0)),
        Constraint::Distance(PointRef::Point(p[0]), PointRef::Point(p[1]), 10.0),
        Constraint::Distance(PointRef::Point(p[1]), PointRef::Point(p[2]), 8.0),
    ] {
        sk.add(c).unwrap();
    }
    solve(&mut sk, Tol { lin: 1e-6, ang: 1e-9 }).unwrap();
    let pr = profiles(&sk, Tol { lin: 1e-6, ang: 1e-9 });
    let pr = pr.iter().find(|q| q.outer.edges.iter().any(|e| e.src() == l[0])).unwrap();
    let bt = brep_core::Tol { lin: 1e-6, ang: 1e-9 };
    let fr = Frame::new(brep_core::Vec3::ZERO, brep_core::Vec3::Z, brep_core::Vec3::X).unwrap();
    let b = extrude(&brep_profile(pr), &fr, brep_core::Vec3::Z, 5.0, bt).unwrap();
    properties(&b, bt).unwrap().volume
}

fn direct_s2() -> f64 {
    let t = Tol { lin: 1e-6, ang: 1e-9 };
    let mut sk = Sketch::new();
    let q: Vec<_> = [(2.0, 0.0), (5.0, 0.0), (5.0, 6.0), (2.0, 6.0)].iter().map(|&(x, y)| sk.add_point(x, y)).collect();
    let m: Vec<_> = (0..4).map(|i| sk.add_line(q[i], q[(i + 1) % 4]).unwrap()).collect();
    for (i, at) in [(2.0, 0.0), (5.0, 0.0), (5.0, 6.0), (2.0, 6.0)].iter().enumerate() {
        sk.add(Constraint::Fix(PointRef::Point(q[i]), Vec2::new(at.0, at.1))).unwrap();
    }
    let qc = sk.add_point(30.0, 30.0);
    let a1 = sk.add_arc(qc, 2.0, 0.0, 1.5).unwrap();
    sk.add(Constraint::Radius(a1, 2.0)).unwrap();
    solve(&mut sk, t).unwrap();
    let pr = profiles(&sk, t);
    let pr = pr.iter().find(|p| p.outer.edges.iter().any(|e| e.src() == m[0])).unwrap();
    let bt = brep_core::Tol { lin: 1e-6, ang: 1e-9 };
    let fr = Frame::new(brep_core::Vec3::ZERO, -brep_core::Vec3::Y, brep_core::Vec3::X).unwrap();
    let b = revolve(
        &brep_profile(pr),
        &fr,
        brep_core::Vec2::new(0.0, 0.0),
        brep_core::Vec2::new(0.0, 1.0),
        6.283185307179586,
        bt,
    )
    .unwrap();
    properties(&b, bt).unwrap().volume
}

#[test]
fn replay_gives_the_volume_the_direct_call_gives() {
    let d = read(DOC_A).unwrap();
    let r = replay(&d, d.tol);
    assert_eq!(r.failures, Vec::<Failure>::new(), "no failures");
    assert_eq!(r.sketches.len(), 2);
    let ids: Vec<&str> = r.solids.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["e1", "e2"]);
    let bt = brep_core::Tol { lin: 1e-6, ang: 1e-9 };
    let v1 = properties(&r.solids[0].brep, bt).unwrap().volume;
    let v2 = properties(&r.solids[1].brep, bt).unwrap().volume;
    assert_eq!(v1, direct_s1(), "extrude: replay == direct, bit for bit");
    assert_eq!(v2, direct_s2(), "revolve: replay == direct, bit for bit");
    assert!((v1 - 400.0).abs() < 1e-6, "10 x 8 x 5: {v1}");
    assert!((v2 - 126.0 * PI).abs() < 1e-6, "tube pi (25 - 4) 6: {v2}");
}

#[test]
fn the_program_carries_the_tool_across_ops() {
    let d = read(DOC_A).unwrap();
    let r = replay(&d, d.tol);
    let p = r.program.expect("both Ops generate");
    let changes: Vec<u32> =
        p.moves.iter().filter_map(|m| if let Move::ToolChange { tool } = m { Some(*tool) } else { None }).collect();
    // Loaded T1; the drill changes to T2; the contour must change BACK to T1 (op 2's prelude sees T2 loaded).
    assert_eq!(changes, [2, 1]);
}

fn line_of(text: &str, prefix: &str) -> u32 {
    text.lines().position(|l| l.starts_with(prefix)).unwrap() as u32 + 1
}

#[test]
fn a_broken_constraint_still_reads_and_replay_names_its_line() {
    let text = DOC_A
        .replace(
            "distance d2 sketch=s1 a=p2 b=p3 d=8\n",
            "distance d2 sketch=s1 a=p2 b=p3 d=8\nvertical bad sketch=s1 line=l1\nline lx sketch=s1 a=l1 b=p2\n",
        );
    let d = read(&text).expect("a broken constraint is geometry, not syntax: the document reads");
    let r = replay(&d, d.tol);
    let bad = line_of(&text, "vertical bad");
    let lx = line_of(&text, "line lx");
    let e1 = line_of(&text, "extrude e1");
    assert!(
        r.failures.contains(&Failure { line: bad, id: "bad".into(), fault: Fault::Conflicting }),
        "the conflicting constraint named by its line: {:?}",
        r.failures
    );
    assert!(r.failures.contains(&Failure { line: lx, id: "lx".into(), fault: Fault::BadRef { id: "l1".into(), kind: RefKind::Point } }));
    assert!(r.failures.contains(&Failure { line: e1, id: "e1".into(), fault: Fault::Upstream("s1".into()) }));
    assert!(r.failures.iter().any(|f| f.id == "dr1" && f.fault == Fault::Upstream("e1".into())));
    assert!(r.program.is_none(), "a Program missing an Op is not the design's Make");
    assert_eq!(r.solids.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["e2"], "the other sketch still builds");
    // Never dropped: the document still holds and writes every statement.
    assert!(write(&d).contains("vertical bad sketch=s1 line=l1\n"));
    assert!(r.failures.windows(2).all(|w| w[0].line <= w[1].line));
}

#[test]
fn a_hand_edited_document_reads_to_the_same_doc() {
    let canonical = "vug-doc version=1 lin=1e-6 ang=1e-9\n\
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\n\
point p1 sketch=s1 x=0 y=0\n\
point p2 sketch=s1 x=10 y=0\n\
point p3 sketch=s1 x=10 y=8\n\
line l1 sketch=s1 a=p1 b=p2\n\
line l2 sketch=s1 a=p2 b=p3\n\
line l3 sketch=s1 a=p3 b=p1\n\
extrude e1 sketch=s1 outer=l1 dir=[0 0 1] length=2.5\n\
machine m name=\"Shop \\\"A\\\"\" kind=mill3 kinematics=cartesian units=mm envelope=[[0 0 -10] [10 10 10]] safe_z=5 power=spindle power_max=100 ask_above=90\n";
    let hand = "# a hand-edited Vug document\n\
\n\
vug-doc   ang=0.000000001 version=1 lin=0.000001   # keys reordered, numbers spelled long\n\
sketch s1 x=[1 0 0] o=[0  0 0] z=[ 0 0 1 ]\r\n\
point p1 y=0 x=0.0 sketch=s1  # the origin\n\
point p2 sketch=s1 y=0 x=1e1\n\
\t# an indented comment\n\
point p3 x=10 y=8 sketch=s1\n\
line l1 b=p2 a=p1 sketch=s1\n\
line l2 sketch=s1 b=p3 a=p2\n\
line l3 sketch=s1 a=p3 b=p1 # closes the triangle\n\
extrude e1 length=2.50 dir=[0 0 1] outer=l1 sketch=s1\n\
machine m safe_z=5 name=\"Shop \\\"A\\\"\" units=mm kind=mill3 kinematics=cartesian power=spindle ask_above=90 power_max=100 envelope=[[0 0 -10] [10 10 10]]\n";
    let a = read(canonical).unwrap();
    let b = read(hand).unwrap();
    assert_eq!(a, b);
    assert_ne!(a.lines, b.lines, "the lines differ; the Doc does not");
    assert_eq!(write(&b), canonical);
}

#[test]
fn f64_round_trip_a_thousand_values_with_subnormals() {
    let mut v: Vec<f64> = vec![
        0.0,
        -0.0,
        0.1,
        1.0 / 3.0,
        f64::MIN_POSITIVE,
        f64::MAX,
        f64::MIN,
        f64::EPSILON,
        5e-324,
        -5e-324,
        1e-5,
        9.999999999999999e-6,
        1e16,
        9999999999999998.0,
        123456.789,
        -2.5e-310,
        2.2250738585072009e-308,
    ];
    for k in 1..=100u64 {
        let bits = (k.wrapping_mul(0x0000_9e37_79b9_7f4b)) & 0x000f_ffff_ffff_ffff;
        v.push(f64::from_bits(bits));
        v.push(-f64::from_bits(bits | 1));
    }
    let mut s: u64 = 0x9e37_79b9_7f4a_7c15;
    while v.len() < 1000 {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let x = f64::from_bits(s);
        if x.is_finite() {
            v.push(x);
        }
    }
    assert_eq!(v.len(), 1000);
    let subnormals = v.iter().filter(|x| **x != 0.0 && x.abs() < f64::MIN_POSITIVE).count();
    assert!(subnormals >= 200, "{subnormals} subnormals");
    for x in &v {
        let t = f64_text(*x);
        let back: f64 = t.parse().unwrap();
        assert_eq!(back.to_bits(), x.to_bits(), "{x:e} -> {t}");
    }
    // Through the document too: every value as a point coordinate.
    let mut text = String::from("vug-doc version=1 lin=1e-6 ang=1e-9\nsketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]\n");
    for (i, x) in v.iter().enumerate() {
        text.push_str(&format!("point p{i} sketch=s x={} y=0\n", f64_text(*x)));
    }
    let d = read(&text).unwrap();
    for (i, x) in v.iter().enumerate() {
        let Stmt::Point { at, .. } = &d.stmts[i + 1] else { panic!() };
        assert_eq!(at[0].to_bits(), x.to_bits());
    }
    assert_eq!(write(&d), text);
    // The forms: shortest digits, plain in [1e-5, 1e16), exponent outside.
    assert_eq!(f64_text(0.1), "0.1");
    assert_eq!(f64_text(1.0), "1");
    assert_eq!(f64_text(-0.0), "-0");
    assert_eq!(f64_text(123456.0), "123456");
    assert_eq!(f64_text(1e16), "1e16");
    assert_eq!(f64_text(1e-300), "1e-300");
    assert_eq!(f64_text(5e-324), "5e-324");
    assert_eq!(f64_text(f64::NAN), "nan");
}

fn refused(text: &str) -> (u32, u32, What) {
    let r = read(text).expect_err("refused");
    (r.line, r.col, r.what)
}

#[test]
fn every_read_refusal_names_line_and_column() {
    let h = "vug-doc version=1 lin=1e-6 ang=1e-9\n";
    let sk = "sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\n";
    assert_eq!(refused(&format!("{h}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0] zz=1\n")), (2, 41, What::UnknownKey("zz".into())));
    assert_eq!(refused(&format!("{h}scan sc path=\"a\\qb\" pose=identity confidence=1\n")), (2, 16, What::BadEscape));
    assert_eq!(
        refused(&format!("{h}{sk}line l1 sketch=s1 a=p1 b=p2\npoint p1 sketch=s1 x=0 y=0\n")),
        (3, 21, What::UnknownRef("p1".into()))
    );
    assert_eq!(refused(&format!("{h}{sk}point p1 sketch=s1 x=nan y=0\n")), (3, 22, What::NonFinite));
    assert_eq!(refused(&format!("{h}{sk}point p1 sketch=s1 x=1.2.3 y=0\n")), (3, 22, What::BadNumber));
    assert_eq!(refused(&format!("{h}{sk}point p1 sketch=s1 x=1 x=2 y=0\n")), (3, 24, What::DuplicateKey("x".into())));
    assert_eq!(refused(&format!("{h}{sk}point p1 sketch=s1 x=1\n")), (3, 1, What::MissingKey("y")));
    assert_eq!(refused(&format!("{h}{sk}point s1 sketch=s1 x=1 y=1\n")), (3, 7, What::DuplicateId("s1".into())));
    assert_eq!(refused(&format!("{h}{sk}point p1 sketch=p0 x=1 y=1\n")), (3, 17, What::UnknownRef("p0".into())));
    assert_eq!(refused(&format!("{h}{sk}frob p1 a=1\n")), (3, 1, What::UnknownVerb("frob".into())));
    assert_eq!(refused(&format!("{h}scan sc path=\"open pose=identity confidence=1\n")), (2, 14, What::Unterminated));
    assert_eq!(refused(&format!("{h}axis axis=x min=0 max=1 max_feed=1 max_accel=1 rapid=1\n")), (2, 1, What::Orphan));
    assert_eq!(refused("sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\n"), (1, 1, What::NoHeader));
    assert_eq!(refused("# only a comment\n"), (1, 1, What::NoHeader));
    assert_eq!(refused("vug-doc version=2 lin=1e-6 ang=1e-9\n"), (1, 17, What::Version(2)));
    let two = format!("{h}{sk}sketch s2 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint a sketch=s1 x=0 y=0\nhorizontal hz sketch=s2 line=a\n");
    assert_eq!(refused(&two), (5, 30, What::CrossSketch("a".into())));
    assert_eq!(
        refused(&format!("{h}{sk}extrude e sketch=s1 outer=s1 dir=[0 0 1] length=1\n")),
        (3, 27, What::WrongTarget("s1".into()))
    );
}

/// VUGSKETCHERASE (SR495): a document holds no tombstone (its ids are text; an erase in a Doc deletes statements),
/// and REPLAY is the one place EntityIds renumber: the survivors are minted dense in statement order.
#[test]
fn replay_mints_dense_ids_after_statements_are_removed() {
    let text = "vug-doc version=1 lin=1e-6 ang=1e-9\n\
                sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\n\
                point p1 sketch=s1 x=0 y=0\n\
                point p2 sketch=s1 x=10 y=0\n\
                point p3 sketch=s1 x=10 y=8\n\
                line l1 sketch=s1 a=p1 b=p2\n\
                line l2 sketch=s1 a=p2 b=p3\n";
    let mut d = read(text).unwrap_or_else(|r| panic!("read: {r:?}"));
    assert_eq!(replay(&d, d.tol).sketches[0].sketch.entities().len(), 5);
    // The erase of p2 with what is built on it, as the face's cascade names it.
    let gone = ["p2", "l1", "l2"];
    d.stmts.retain(|s| !s.id().is_some_and(|id| gone.contains(&id)));
    d.lines.clear();
    let out = write(&d);
    assert!(!out.contains("p2") && !out.contains("line "), "{out}");
    let d2 = round_trip(&out);
    let r = replay(&d2, d2.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let sk = &r.sketches[0].sketch;
    assert_eq!(sk.entities().len(), 2, "no tombstone reaches a replayed sketch");
    assert!(sk.entities().iter().all(|e| matches!(e, sketch_core::Entity::Point { .. })));
    let p3 = sk.point(PointRef::Point(sketch_core::EntityId(1))).expect("p3 is minted as id 1");
    assert!((p3.x - 10.0).abs() < 1e-12 && (p3.y - 8.0).abs() < 1e-12, "{p3:?}");
}

// ---- VUGFACEFILLET (LEDGER SR511): the fillet / chamfer statements ----

/// A 10 mm square extruded 10 mm: the SR502 cube, [0, 10]^3.
const CUBE: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point p1 sketch=s1 x=0 y=0
point p2 sketch=s1 x=10 y=0
point p3 sketch=s1 x=10 y=10
point p4 sketch=s1 x=0 y=10
line l1 sketch=s1 a=p1 b=p2
line l2 sketch=s1 a=p2 b=p3
line l3 sketch=s1 a=p3 b=p4
line l4 sketch=s1 a=p4 b=p1
horizontal h1 sketch=s1 line=l1
horizontal h2 sketch=s1 line=l3
vertical v1 sketch=s1 line=l2
vertical v2 sketch=s1 line=l4
fix f0 sketch=s1 p=p1 at=[0 0]
distance d1 sketch=s1 a=p1 b=p2 d=10
distance d2 sketch=s1 a=p2 b=p3 d=10
extrude e1 sketch=s1 outer=l1 dir=[0 0 1] length=10
";

/// The persistent Name of the replayed cube's top-front edge (both ends at y = 0, z = 10).
fn top_front_name() -> brep_core::Name {
    let d = read(CUBE).expect("read");
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let b = &r.solids[0].brep;
    let near = |a: f64, x: f64| (a - x).abs() < 1e-9;
    let hits: Vec<brep_core::Name> = b
        .edges
        .iter()
        .filter(|e| e.v.iter().all(|&v| near(b.vertices[v as usize].p.y, 0.0) && near(b.vertices[v as usize].p.z, 10.0)))
        .map(|e| e.name)
        .collect();
    assert_eq!(hits.len(), 1, "one top-front edge");
    hits[0]
}

/// The cube plus one statement, written, read back (byte-equal on the second write) and returned with its text.
fn cube_with(s: Stmt) -> (Doc, String) {
    let mut d = read(CUBE).expect("read");
    d.stmts.push(s);
    let text = write(&d);
    let back = round_trip(&text);
    assert_eq!(back, d, "the edit statement reads back to itself");
    (back, text)
}

/// The edit's own solid: no failure, and its id the last solid's.
fn edited(d: &Doc, id: &str) -> brep_core::Brep {
    let r = replay(d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let last = r.solids.last().expect("a solid");
    assert_eq!(last.id, id);
    last.brep.clone()
}

#[test]
fn a_fillet_on_the_extrude_replays_to_the_sr502_volume() {
    let n = top_front_name();
    let (d, text) = cube_with(Stmt::Fillet { id: "f1".into(), on: "e1".into(), edges: vec![n], r: 2.0 });
    let line = text.lines().find(|l| l.starts_with("fillet f1 ")).expect("the fillet line");
    assert!(line.starts_with("fillet f1 on=e1 edges=[[extrude ") && line.ends_with("]] r=2"), "{line}");
    let b = edited(&d, "f1");
    assert_eq!(b.faces.len(), 7);
    let want = 1000.0 - (4.0 - PI) * 10.0;
    let v = brep_core::volume(&b).expect("volume");
    assert!((v - want).abs() <= 1e-9 * want, "volume {v} vs {want}");
}

#[test]
fn a_chamfer_on_the_extrude_replays_to_970() {
    let n = top_front_name();
    let (d, text) = cube_with(Stmt::Chamfer { id: "c1".into(), on: "e1".into(), edges: vec![n], d1: 2.0, d2: 3.0 });
    assert!(text.lines().any(|l| l.starts_with("chamfer c1 on=e1 edges=[[") && l.ends_with("]] d1=2 d2=3")), "{text}");
    let b = edited(&d, "c1");
    assert_eq!(b.faces.len(), 7);
    let v = brep_core::volume(&b).expect("volume");
    assert!((v - 970.0).abs() <= 1e-9 * 970.0, "volume {v}");
}

#[test]
fn a_fillet_naming_a_missing_edge_refuses_no_such_edge_by_name() {
    let gone = brep_core::Name { op: brep_core::OpKind::Extrude, role: brep_core::Role::CapEnd, a: 9, b: 9 };
    let (d, text) = cube_with(Stmt::Fillet { id: "f1".into(), on: "e1".into(), edges: vec![gone], r: 2.0 });
    let r = replay(&d, d.tol);
    assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
    assert_eq!((r.failures[0].line, r.failures[0].id.as_str()), (line_of(&text, "fillet f1"), "f1"));
    // VUGFACEJOURNALFAULTFIXREF (SR590): the fault carries the cube's edge names a fix would choose from.
    let Fault::NoSuchEdge { name, edges } = &r.failures[0].fault else { panic!("{:?}", r.failures) };
    assert_eq!(name, "extrude cap_end 9 9");
    let (top, _) = cube_with(Stmt::Fillet { id: "f1".into(), on: "e1".into(), edges: vec![top_front_name()], r: 2.0 });
    let top = write(&top);
    let words = top.lines().find_map(|l| l.strip_prefix("fillet f1 on=e1 edges=[[")?.split("]]").next()).expect("the words");
    assert!(edges.iter().any(|e| e == words), "the top-front edge {words} is offered: {edges:?}");
    assert!(!edges.iter().any(|e| e == name), "the gone name is not");
    assert!(!edges.is_empty() && edges.len() <= 12, "{edges:?}");
    assert_eq!(format!("{:?}", r.failures[0].fault), "NoSuchEdge(\"extrude cap_end 9 9\")", "the pre-SR590 words");
    assert!(r.solids.iter().all(|s| s.id != "f1"), "a refused edit builds no solid");
    // The statement stays in the document (never dropped).
    assert!(write(&d).contains("fillet f1 on=e1 edges=[[extrude cap_end 9 9]] r=2"));
}

#[test]
fn an_edge_name_reads_by_its_four_words_and_a_bad_word_refuses() {
    let ok = format!("{CUBE}fillet f1 on=e1 edges=[[extrude cap_end 0 0] [extrude sweep 0 1]] r=1\n");
    let d = read(&ok).expect("read");
    let Some(Stmt::Fillet { edges, .. }) = d.stmts.last() else { panic!("a fillet") };
    assert_eq!(edges.len(), 2);
    assert_eq!(edges[1], brep_core::Name { op: brep_core::OpKind::Extrude, role: brep_core::Role::Sweep, a: 0, b: 1 });
    let (_, _, what) = refused(&format!("{CUBE}fillet f1 on=e1 edges=[[extrude rim 0 0]] r=1\n"));
    assert_eq!(what, What::BadValue { key: "edges".into() });
    let (_, _, what) = refused(&format!("{CUBE}fillet f1 on=e1 edges=[] r=1\n"));
    assert_eq!(what, What::BadValue { key: "edges".into() });
    let (_, _, what) = refused(&format!("{CUBE}fillet f1 on=l1 edges=[[extrude cap_end 0 0]] r=1\n"));
    assert_eq!(what, What::WrongTarget("l1".into()));
}

#[test]
fn diff_sees_a_fillet_radius_change() {
    let n = top_front_name();
    let (a, _) = cube_with(Stmt::Fillet { id: "f1".into(), on: "e1".into(), edges: vec![n], r: 2.0 });
    let (b, _) = cube_with(Stmt::Fillet { id: "f1".into(), on: "e1".into(), edges: vec![n], r: 3.0 });
    let d = doc_core::diff(&a, &b);
    assert_eq!(
        d.entries,
        vec![doc_core::Entry::Changed {
            id: "f1".into(),
            verb: "fillet".into(),
            fields: vec![doc_core::Field { key: "r".into(), old: Some("2".into()), new: Some("3".into()) }],
        }]
    );
}

// VUGMAKEREST (SR517): the `rest` verb reads, writes byte-equal and reads back to the same make_core `Op::Rest`.
#[test]
fn a_rest_op_round_trips() {
    let text = format!(
        "{DOC_ALL}rest o8 on=f outline=[[0 0] [40 0] [40 40] [0 40]] islands=[] top=0 depth=1 after=7 stepover=4 \
         climb=yes tool=7 feed=600 plunge=120 rpm=1000\n"
    );
    let d = round_trip(&text);
    let op = d.stmts.iter().find_map(|s| match s {
        Stmt::Op { id, op, .. } if id == "o8" => Some(op.clone()),
        _ => None,
    });
    assert!(
        matches!(op, Some(make_core::Op::Rest { after: 7, tool: 7, climb: true, stepover, ref islands, .. })
            if stepover == 4.0 && islands.is_empty()),
        "{op:?}"
    );
}

// VUGMAKETOOLCC (SR538): the tool statement carries the ramp angle and the centre-cutting flag, each absent = None.
const TOOL1: &str = "tool number=1 kind=flat_end dc=6 lf=40 apmx=2 nof=2 sig=0";

fn tool_of(d: &Doc, n: u32) -> make_core::Tool {
    d.stmts
        .iter()
        .find_map(|s| match s {
            Stmt::Tool(t) if t.number == n => Some(*t),
            _ => None,
        })
        .expect("the tool statement")
}

fn with_tool1(tail: &str) -> String {
    DOC_A.replacen(TOOL1, &format!("{TOOL1}{tail}"), 1)
}

#[test]
fn the_tool_statement_carries_ramp_and_cc() {
    let text = with_tool1(" ramp=3 cc=yes");
    let d = round_trip(&text);
    assert!(write(&d).contains(&format!("{TOOL1} ramp=3 cc=yes\n")), "{}", write(&d));
    let t = tool_of(&d, 1);
    assert_eq!((t.ramp_deg, t.centre_cutting), (Some(3.0), Some(true)));
    let t = tool_of(&round_trip(&with_tool1(" cc=no")), 1);
    assert_eq!((t.ramp_deg, t.centre_cutting), (None, Some(false)));
    let t = tool_of(&round_trip(DOC_A), 1);
    assert_eq!((t.ramp_deg, t.centre_cutting), (None, None));
    let r = read(&with_tool1(" cc=maybe")).expect_err("refused");
    assert_eq!(r.what, What::BadValue { key: "cc".into() });
}

#[test]
fn diff_names_the_ramp_and_cc() {
    let a = read(&with_tool1(" ramp=3")).unwrap();
    let b = read(&with_tool1(" ramp=5")).unwrap();
    assert_eq!(doc_core::diff(&a, &b).text(), "~ tool tool:1 ramp: 3 -> 5\n");
    let plain = read(DOC_A).unwrap();
    let cc = read(&with_tool1(" cc=yes")).unwrap();
    assert_eq!(doc_core::diff(&plain, &cc).text(), "~ tool tool:1 cc: (none) -> yes\n");
}

// VUGMAKEMACHINELIB (SR544): a machine from a library. DOC_A's machine, axes and tools move into a `.vugmachine`
// document; the part names it by `machine mill lib=shop-mill loaded=1` and keeps its stock, fixture and Ops.
const MACHINE_A: &str = "machine mill name=\"Shop mill \\\"A\\\"\" kind=mill3 kinematics=cartesian units=mm \
     envelope=[[-50 -50 -60] [100 100 50]] safe_z=10 power=spindle power_max=24000 ask_above=20000";

/// The library lines DOC_A carries inline (its axes and tools), each followed by its newline.
fn lib_lines() -> Vec<&'static str> {
    DOC_A.lines().filter(|l| l.starts_with("axis ") || l.starts_with("tool ")).collect()
}

/// (the library's text, the part's text): DOC_A split at its machine.
fn split_a() -> (String, String) {
    let mut lib = format!("vug-doc version=1 lin=1e-6 ang=1e-9\n# the shop's mill\n{MACHINE_A}\n");
    for l in lib_lines() {
        lib.push_str(l);
        lib.push('\n');
    }
    let mut part = String::new();
    for l in DOC_A.lines() {
        if l.starts_with("machine ") {
            assert_eq!(l, format!("{MACHINE_A} loaded=1"), "MACHINE_A is DOC_A's machine");
            part.push_str("machine mill lib=shop-mill loaded=1\n");
        } else if !(l.starts_with("axis ") || l.starts_with("tool ")) {
            part.push_str(l);
            part.push('\n');
        }
    }
    (lib, part)
}

/// A shelf of libraries by name (the face's directory lookup, in memory).
struct Shelf(Vec<(&'static str, String)>);

impl doc_core::Lib for Shelf {
    fn resolve(&self, name: &str) -> Option<String> {
        self.0.iter().find(|(n, _)| *n == name).map(|(_, t)| t.clone())
    }
}

fn shelf() -> Shelf {
    Shelf(vec![("shop-mill", split_a().0)])
}

#[test]
fn a_library_machine_replays_as_the_inline_machine() {
    let (_, part) = split_a();
    let inline = read(DOC_A).unwrap();
    let d = doc_core::read_with(&part, &shelf()).unwrap_or_else(|r| panic!("read_with: {r:?}"));
    assert_eq!(d.stmts.len(), inline.stmts.len() - lib_lines().len(), "the library's lines are not the part's");
    let Some(Stmt::Machine(m)) = d.stmts.iter().find(|s| matches!(s, Stmt::Machine(_))) else { panic!("machine") };
    assert_eq!((m.id.as_str(), m.name.as_str(), m.loaded), ("mill", "Shop mill \"A\"", Some(1)));
    assert_eq!(m.lib.as_ref().map(|l| (l.name.as_str(), l.stmts.len())), Some(("shop-mill", 5)));
    let (a, b) = (doc_core::machine_of(&inline).unwrap(), doc_core::machine_of(&d).unwrap());
    assert_eq!(b, a, "the same make_core Machine");
    assert_eq!(b.digest(), a.digest(), "Machine::digest byte-equal (the KAT)");
    let tol = Tol { lin: 1e-6, ang: 1e-9 };
    let (ri, rl) = (replay(&inline, tol), replay(&d, tol));
    assert_eq!(rl.failures, ri.failures);
    assert!(rl.failures.is_empty(), "{:?}", rl.failures);
    assert!(ri.program.is_some(), "DOC_A's Ops generate");
    assert_eq!(rl.program, ri.program, "the same Program");
}

#[test]
fn a_library_machine_writes_back_its_name() {
    let (_, part) = split_a();
    let d = doc_core::read_with(&part, &shelf()).unwrap();
    let s1 = write(&d);
    assert!(s1.contains("\nmachine mill lib=shop-mill loaded=1\n"), "{s1}");
    assert!(!s1.contains("\naxis ") && !s1.contains("\ntool "), "never the library's statements:\n{s1}");
    let canon = write(&read(DOC_A).unwrap());
    let keep = |t: &str| -> Vec<String> {
        t.lines().filter(|l| !(l.starts_with("machine ") || l.starts_with("axis ") || l.starts_with("tool "))).map(String::from).collect()
    };
    assert_eq!(keep(&s1), keep(&canon), "every other line as the inline form writes it");
    let d2 = doc_core::read_with(&s1, &shelf()).unwrap();
    assert_eq!(d2, d);
    assert_eq!(write(&d2), s1);
    // A library swap is one changed field through the writer's text.
    let mut other = shelf();
    other.0.push(("router", split_a().0));
    let e = doc_core::read_with(&part.replace("lib=shop-mill", "lib=router"), &other).unwrap();
    assert_eq!(doc_core::diff(&d, &e).text(), "~ machine mill lib: shop-mill -> router\n");
}

#[test]
fn an_unknown_library_refuses_by_name() {
    let (lib, part) = split_a();
    let line = part.lines().position(|l| l.starts_with("machine ")).unwrap() as u32 + 1;
    let want = doc_core::Refusal { line, col: 18, what: What::UnknownLib("shop-mill".into()) };
    assert_eq!(doc_core::read_with(&part, &Shelf(vec![])), Err(want.clone()));
    assert_eq!(read(&part), Err(want), "plain read resolves nothing");
    // A library holding more than the machine, its axes and tools is not a library.
    let stocked = Shelf(vec![("shop-mill", format!("{lib}stock shape=box size=[1 1 1] origin=[0 0 0]\n"))]);
    let r = doc_core::read_with(&part, &stocked).expect_err("refused");
    let inner = doc_core::Refusal { line: lib.lines().count() as u32 + 1, col: 1, what: What::NotLibrary };
    assert_eq!(r.what, What::BadLib { name: "shop-mill".into(), at: Box::new(inner) });
    assert_eq!((r.line, r.col), (line, 18));
    // A library's own lex refusal is named inside it; a path is never a library name.
    let broken = Shelf(vec![("shop-mill", lib.replacen("kind=mill3", "kind=mill9", 1))]);
    let r = doc_core::read_with(&part, &broken).expect_err("refused");
    assert!(matches!(&r.what, What::BadLib { at, .. } if at.line == 3 && at.what == What::BadValue { key: "kind".into() }), "{r:?}");
    let r = doc_core::read_with(&part.replace("lib=shop-mill", "lib=../x"), &shelf()).expect_err("refused");
    assert_eq!(r.what, What::BadValue { key: "lib".into() });
    // Beside lib= every other machine key is unknown.
    let r = doc_core::read_with(&part.replace("lib=shop-mill", "lib=shop-mill safe_z=3"), &shelf()).expect_err("x");
    assert_eq!(r.what, What::UnknownKey("safe_z".into()));
}

// VUGMAKEMACHINELIBHELD (SR556): a library part re-reads its own text from the library it holds, with no resolver.
#[test]
fn a_library_part_rereads_from_the_libraries_it_holds() {
    use doc_core::Lib;
    let (_, part) = split_a();
    let d = doc_core::read_with(&part, &shelf()).unwrap();
    let Some(Stmt::Machine(m)) = d.stmts.iter().find(|s| matches!(s, Stmt::Machine(_))) else { panic!("machine") };
    let held = m.lib.as_ref().expect("the library is held");
    // The KAT: the held library written as a library document reads back to the held statements.
    let text = doc_core::HeldLib(&d).resolve("shop-mill").expect("the held library answers");
    let lib = read(&text).unwrap_or_else(|r| panic!("library text: {r:?}\n{text}"));
    let Some(Stmt::Machine(lm)) = lib.stmts.first() else { panic!("library machine:\n{text}") };
    assert_eq!((lm.loaded, &lm.lib), (None, &None), "a library machine carries no loaded and no lib");
    assert_eq!(doc_core::MachineStmt { id: m.id.clone(), loaded: m.loaded, lib: m.lib.clone(), ..lm.clone() }, *m);
    assert_eq!(lib.stmts[1..], held.stmts[..], "the axes and tools as held");
    assert_eq!(doc_core::HeldLib(&d).resolve("router"), None, "a name the Doc does not hold");
    // The re-read of the part's own text needs no resolver and keeps the machine and its digest.
    let s = write(&d);
    assert!(matches!(read(&s), Err(r) if r.what == What::UnknownLib("shop-mill".into())), "plain read resolves nothing");
    let d2 = d.reread(&s).unwrap_or_else(|r| panic!("reread: {r:?}"));
    assert_eq!(d2, d);
    assert_eq!(write(&d2), s);
    let (a, b) = (doc_core::machine_of(&d).unwrap(), doc_core::machine_of(&d2).unwrap());
    assert_eq!(b, a);
    assert_eq!(b.digest(), a.digest(), "Machine::digest byte-equal");
}

// VUGFACEJOURNALFAULTFIXREF (LEDGER SR590): a BadRef names the kind its slot wanted (a line slot, a circle slot, a
// `.start`), a NoProfile the closed loops of its sketch.
#[test]
fn a_bad_ref_names_the_kind_its_slot_wanted_and_no_profile_its_loops() {
    let text = DOC_A.replace(
        "distance d2 sketch=s1 a=p2 b=p3 d=8\n",
        "distance d2 sketch=s1 a=p2 b=p3 d=8\nhorizontal hz sketch=s1 line=p1\non_circle oc sketch=s1 p=p3 circle=l2\ncoincident cc sketch=s1 a=p1.start b=p2\n",
    ).replace("revolve e2 ", "extrude e3 sketch=s1 outer=p1 dir=[0 0 1] length=5\nrevolve e2 ");
    let d = read(&text).expect("a wrong-kind reference is geometry, not syntax: the document reads");
    let r = replay(&d, d.tol);
    let fault = |id: &str| r.failures.iter().find(|f| f.id == id).map(|f| f.fault.clone()).unwrap_or_else(|| panic!("{id}: {:?}", r.failures));
    assert_eq!(fault("hz"), Fault::BadRef { id: "p1".into(), kind: RefKind::Line });
    assert_eq!(fault("oc"), Fault::BadRef { id: "l2".into(), kind: RefKind::Round });
    assert_eq!(fault("cc"), Fault::BadRef { id: "p1".into(), kind: RefKind::Ends });
    let Fault::NoProfile { loops } = fault("e3") else { panic!("{:?}", r.failures) };
    assert_eq!(loops.len(), 1, "one closed loop: {loops:?}");
    assert!(["l1", "l2", "l3", "l4"].contains(&loops[0].as_str()), "{loops:?}");
    assert_eq!(format!("{:?}", fault("e3")), "NoProfile", "the pre-SR590 words");
    assert_eq!(format!("{:?}", fault("hz")), "BadRef(\"p1\")");
    assert!(r.solids.iter().any(|s| s.id == "e1"), "the sketch still solves without the refused constraints");
}

// ---- VUGDOCPHOTOREF (LEDGER SR652): the photo the document was drawn over (named tail block) ----

/// VUGDOCPHOTOREF (SR652): `photo path="<file>" pitch=<mm>` reads to `Stmt::Photo` and writes back byte for byte (a
/// relative path with `..` and a space kept as the one string escape writes it); it references nothing, so it stands
/// on any line after the header (here after every sketch line); a second photo is refused by name at its verb, an id
/// is refused, a missing pitch names its key; `diff` keys it `photo` (never the stock's pseudo-id), a pitch change one
/// Changed entry.
#[test]
fn a_photo_statement_round_trips_on_any_line_and_stands_alone() {
    let head = write(&Doc::new(Tol::DEFAULT));
    let text = format!("{head}photo path=\"../shots/part one.png\" pitch=5\n");
    let d = read(&text).unwrap_or_else(|r| panic!("photo: {r:?}"));
    assert_eq!(d.stmts, vec![Stmt::Photo { path: "../shots/part one.png".into(), pitch_mm: 5.0, h: None }]);
    assert_eq!(write(&d), text, "byte for byte");
    assert_eq!(d.stmts[0].id(), None, "id-less");
    assert!(d.stmts[0].refs().is_empty(), "references nothing");

    let late = format!("{DOC_A}photo path=\"fixture.png\" pitch=2.5\n");
    let dl = read(&late).unwrap_or_else(|r| panic!("a photo after the sketch lines: {r:?}"));
    assert_eq!(dl.stmts.last(), Some(&Stmt::Photo { path: "fixture.png".into(), pitch_mm: 2.5, h: None }));
    assert_eq!(read(&write(&dl)).expect("re-reads"), dl);

    let n = text.lines().count() as u32;
    let two = format!("{text}photo path=\"b.png\" pitch=5\n");
    assert_eq!(read(&two).err(), Some(doc_core::Refusal { line: n + 1, col: 1, what: What::SecondPhoto }), "one photo per document");
    let id = format!("{head}photo p1 path=\"a.png\" pitch=5\n");
    assert!(matches!(read(&id), Err(r) if r.what == What::BadId), "a photo takes no id");
    let bare = format!("{head}photo path=\"a.png\"\n");
    assert!(matches!(read(&bare), Err(r) if r.what == What::MissingKey("pitch")), "the pitch is required");

    let (a, b) = (format!("{head}photo path=\"a.png\" pitch=5\n"), format!("{head}photo path=\"a.png\" pitch=2\n"));
    let (da, db) = (read(&a).expect("a"), read(&b).expect("b"));
    let df = doc_core::diff(&da, &db);
    assert_eq!(df.entries.len(), 1, "{df:?}");
    assert!(matches!(&df.entries[0], doc_core::Entry::Changed { id, verb, .. } if id == "photo" && verb == "photo"), "{df:?}");
    eprintln!("doc_core: photo-ref text={:?} late-line={} second=SecondPhoto diff={}", write(&d).lines().nth(1).unwrap_or(""), dl.line(dl.stmts.len() - 1), df.text().trim_end());
}

// ---- VUGDOCPHOTOREFCROP (LEDGER SR660): the photo statement carries the frame the document was drawn in (named tail block) ----

/// VUGDOCPHOTOREFCROP (SR660): `photo path="<crop>" pitch=<mm> h=[9 numbers]` reads the frame bit for bit (row-major,
/// the shortest round-trip digits `f64_text` writes) and writes back byte for byte, `h` after `pitch`; absent it is
/// None and the SR652 line is unchanged; eight numbers are a bad value of `h`, a non-finite one is refused by name, and
/// a key other than `h` is still unknown; `diff` sees a frame change as one Changed `photo` entry.
#[test]
fn a_photo_statement_carries_its_frame_and_round_trips() {
    let head = write(&Doc::new(Tol::DEFAULT));
    let h = [0.1 + 0.2, -12.5, 640.25, 1e-7, 13.000000000000002, -3.75e17, 2.5e-6, -1e-5, 1.0];
    let words: Vec<String> = h.iter().map(|x| f64_text(*x)).collect();
    let text = format!("{head}photo path=\"fixture.crop.png\" pitch=5 h=[{}]\n", words.join(" "));
    let d = read(&text).unwrap_or_else(|r| panic!("photo with a frame: {r:?}"));
    assert_eq!(d.stmts, vec![Stmt::Photo { path: "fixture.crop.png".into(), pitch_mm: 5.0, h: Some(h) }]);
    let Stmt::Photo { h: Some(back), .. } = &d.stmts[0] else { panic!("the frame reads") };
    assert!(back.iter().zip(&h).all(|(a, b)| a.to_bits() == b.to_bits()), "bit for bit: {back:?}");
    assert_eq!(write(&d), text, "byte for byte, h after pitch");

    let bare = format!("{head}photo path=\"fixture.png\" pitch=5\n");
    let db = read(&bare).expect("no frame");
    assert_eq!(db.stmts, vec![Stmt::Photo { path: "fixture.png".into(), pitch_mm: 5.0, h: None }]);
    assert_eq!(write(&db), bare, "absent: the SR652 line, unchanged");

    let eight = format!("{head}photo path=\"a.png\" pitch=5 h=[1 0 0 0 1 0 0 0]\n");
    assert!(matches!(read(&eight), Err(r) if r.what == What::BadValue { key: "h".into() }), "nine numbers or none");
    let nan = format!("{head}photo path=\"a.png\" pitch=5 h=[1 0 0 0 1 0 0 nan 1]\n");
    assert!(matches!(read(&nan), Err(r) if r.what == What::NonFinite), "a finite frame");
    let other = format!("{head}photo path=\"a.png\" pitch=5 frame=[1 0 0 0 1 0 0 0 1]\n");
    assert!(matches!(read(&other), Err(r) if r.what == What::UnknownKey("frame".into())), "one key, `h`");

    let df = doc_core::diff(&db, &read(&format!("{head}photo path=\"fixture.png\" pitch=5 h=[1 0 0 0 1 0 0 0 1]\n")).expect("framed"));
    assert_eq!(df.entries.len(), 1, "{df:?}");
    assert!(matches!(&df.entries[0], doc_core::Entry::Changed { id, verb, .. } if id == "photo" && verb == "photo"), "{df:?}");
    eprintln!("doc_core: photo-ref-crop text={:?} bits-equal=true eight=BadValue(h) nan=NonFinite", write(&d).lines().nth(1).unwrap_or(""));
}
