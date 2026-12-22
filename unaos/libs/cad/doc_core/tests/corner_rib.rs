// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CORNER-RIB (LEDGER SR1666) in the document: the bracket typed the ordinary way round, its inside edge rounded first and the gusset
//! drawn into the corner after (docs/dev/evidence/wave36-seat/vugmodel/tried/02-fillet-first-tangent.vug.txt, refused until then).

use brep_core::{validate, volume};
use doc_core::{read, replay, write};
use std::f64::consts::PI;

const DOC: &str = r#"vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 -1.0 0] x=[1.0 0 0]
point s1p1 sketch=s1 x=0 y=0
point s1p2 sketch=s1 x=60.0 y=0
point s1p3 sketch=s1 x=60.0 y=6.0
point s1p4 sketch=s1 x=6.0 y=6.0
point s1p5 sketch=s1 x=6.0 y=50.0
point s1p6 sketch=s1 x=0 y=50.0
line f0 sketch=s1 a=s1p1 b=s1p2
line f1 sketch=s1 a=s1p2 b=s1p3
line f2 sketch=s1 a=s1p3 b=s1p4
line f3 sketch=s1 a=s1p4 b=s1p5
line f4 sketch=s1 a=s1p5 b=s1p6
line f5 sketch=s1 a=s1p6 b=s1p1
extrude ang sketch=s1 outer=f0 dir=[0 1.0 0] length=40.0
fillet inr on=ang edges=[[edge [swept extrude f2] [swept extrude f3]]] r=5
sketch s2 o=[0 17.0 0] z=[0 -1.0 0] x=[1.0 0 0]
point s2p1 sketch=s2 x=6.0 y=6.0
point s2p2 sketch=s2 x=46.0 y=6.0
point s2p3 sketch=s2 x=6.0 y=46.0
line g0 sketch=s2 a=s2p1 b=s2p2
line g1 sketch=s2 a=s2p2 b=s2p3
line g2 sketch=s2 a=s2p3 b=s2p1
extrude rib sketch=s2 outer=g1 dir=[0 1.0 0] length=6.0 as=join into=ang
"#;

#[test]
fn a_bracket_rounded_first_takes_its_gusset() {
    let d = read(DOC).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let b = &r.bodies[0];
    validate(&b.brep, d.tol).unwrap();
    // The L read off the replay without the gusset; the gusset 800 mm2 by 6, less the round's own part under it.
    let bare = replay(&{ let mut e = d.clone(); e.stmts.truncate(d.stmts.iter().position(|s| s.id() == Some("s2")).unwrap()); e.lines.clear(); e }, d.tol);
    let want = volume(&bare.bodies[0].brep).unwrap() + (800.0 - (1.0 - PI / 4.0) * 25.0) * 6.0;
    let got = volume(&b.brep).unwrap();
    assert!(((got - want) / want).abs() <= 1e-13, "{got} against {want}");
    assert_eq!(read(&write(&d)).unwrap(), read(&write(&read(&write(&d)).unwrap())).unwrap());
    // The two edges of the round are still named by the L's own sketch, after the gusset.
    let after = DOC.to_string() + "chamfer late on=rib edges=[[edge [swept extrude f0] [swept extrude f5]]] d1=1 d2=1\n";
    let r = replay(&read(&after).unwrap(), d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert!((volume(&r.bodies[0].brep).unwrap() - (got - 20.0)).abs() <= 1e-9);
}
