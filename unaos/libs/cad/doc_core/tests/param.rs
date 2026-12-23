//! VUGDOCPARAM (LEDGER SR1334, plan arc D3 first half DOC-PARAM, gap G6, decision RD-5): parameters and expressions in
//! the design document. `param <id> value=<f64 | (expr)>` names a value; any f64 value of any statement may be written
//! `(<expr>)` over EARLIER params (the language is doc_core::expr's one table). THE reader evaluates in document order,
//! THE writer keeps the expression, `Replay::params` is the parameter row, `replay_with` replays with overrides and the
//! text untouched. Every volume is checked against its closed form (box V = l w h, cylinder V = pi r^2 h); every
//! function against libm's own value to the bit; the tolerances are the ones the code MEETS: measured on the first run
//! (the number in each comment), then pinned.

use brep_core::properties;
use doc_core::{
    BinOp, Diff, Doc, Expr, Overridden, Proposal, Reason, Replay, Stmt, What, apply, diff, read, replay,
    replay_with, write,
};
use sketch_core::Tol;
use std::collections::BTreeSet;
use std::f64::consts::PI;

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

/// The plate of the brief: w, h = 0.75 w, t; the w x h rectangle extruded t; a hole of radius min(w, h) / 8 at the
/// centre cut through by a cutter from z = -1 of length t + 2.
const PLATE: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
param w value=40
param h value=(w*0.75)
param t value=10
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point s1a sketch=s1 x=0 y=0
point s1b sketch=s1 x=(w) y=0
point s1c sketch=s1 x=(w) y=(h)
point s1d sketch=s1 x=0 y=(h)
line s1l1 sketch=s1 a=s1a b=s1b
line s1l2 sketch=s1 a=s1b b=s1c
line s1l3 sketch=s1 a=s1c b=s1d
line s1l4 sketch=s1 a=s1d b=s1a
extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=(t)
sketch s2 o=[0 0 -1] z=[0 0 1] x=[1 0 0]
point s2p sketch=s2 x=(w/2) y=(h/2)
circle s2o sketch=s2 centre=s2p r=(min(w,h)/8)
extrude hole sketch=s2 outer=s2o dir=[0 0 1] length=(t+2) as=cut into=plate
";

// The tolerance the closed-form volumes meet, MEASURED on the first run (relative error of brep_core's divergence-
// theorem mass against w h t - pi r^2 t): 4.7e-16 at w = 40 and 80, 5.6e-16 at w = 60 (the plate, the override, the
// 3 x 3 table and the applied w = 60 alike, every t). Pinned at SR1332's 1e-14 relative.
const PIN: f64 = 1e-14;

fn canonical(text: &str) -> Doc {
    let d = read(text).unwrap_or_else(|r| panic!("read: {r:?}\n{text}"));
    assert_eq!(write(&d), text, "write(read(text)) == text");
    assert_eq!(read(&write(&d)).expect("re-read"), d, "read(write(doc)) == doc");
    d
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

fn plate_volume(w: f64, t: f64) -> f64 {
    let h = w * 0.75;
    let r = w.min(h) / 8.0;
    w * h * t - PI * r * r * t
}

/// The one body of a replay, its volume within PIN of `want` (the measured error printed).
fn one_volume(r: &Replay, want: f64, what: &str) {
    assert!(r.failures.is_empty(), "{what}: {:?}", r.failures);
    assert_eq!(r.bodies.len(), 1, "{what}: one body");
    assert_eq!((r.bodies[0].id.as_str(), r.bodies[0].at.as_str()), ("plate", "hole"));
    let v = properties(&r.bodies[0].brep, Tol::DEFAULT).expect("mass").volume;
    println!("{what}: volume {v} want {want} rel {:e}", rel(v, want));
    assert!(rel(v, want) <= PIN, "{what}: volume {v} vs {want} (rel {:e})", rel(v, want));
}

fn line_of(text: &str, prefix: &str) -> u32 {
    text.lines().position(|l| l.starts_with(prefix)).expect(prefix) as u32 + 1
}

#[test]
fn the_plate_replays_to_its_closed_form_and_names_its_params() {
    let d = canonical(PLATE);
    let r = replay(&d, d.tol);
    one_volume(&r, plate_volume(40.0, 10.0), "w=40 t=10");
    let got: Vec<(&str, f64, u32, bool)> = r.params.iter().map(|p| (p.id.as_str(), p.value, p.line, p.overridden)).collect();
    assert_eq!(got, vec![("w", 40.0, 2, false), ("h", 30.0, 3, false), ("t", 10.0, 4, false)]);
    // The expressions are kept, the values are in the statement's own fields (plain), the slots name where.
    let Stmt::Param { expr: Some(e), .. } = &d.stmts[1] else { panic!("{:?}", d.stmts[1]) };
    assert_eq!(e.text(), "w*0.75");
    let circle = d.stmts.iter().find(|s| s.id() == Some("s2o")).unwrap();
    let Stmt::Driven { stmt, exprs } = circle else { panic!("{circle:?}") };
    assert!(matches!(**stmt, Stmt::Circle { r, .. } if r == 3.75));
    assert_eq!(exprs.keys().map(|s| (s.key.as_str(), s.at)).collect::<Vec<_>>(), vec![("r", 0)]);
}

#[test]
fn an_override_drives_the_family_and_leaves_the_text_untouched() {
    let d = canonical(PLATE);
    let r = replay_with(&d, d.tol, &[("w", 80.0)]).expect("override");
    one_volume(&r, plate_volume(80.0, 10.0), "override w=80");
    let got: Vec<(&str, f64, bool)> = r.params.iter().map(|p| (p.id.as_str(), p.value, p.overridden)).collect();
    assert_eq!(got, vec![("w", 80.0, true), ("h", 60.0, false), ("t", 10.0, false)], "h follows");
    assert_eq!(write(&d), PLATE, "the document's text is untouched");
    assert_eq!(read(PLATE).unwrap(), d);
}

#[test]
fn a_three_by_three_table_of_overrides_meets_each_closed_form() {
    let d = canonical(PLATE);
    for w in [40.0, 60.0, 80.0] {
        for t in [5.0, 10.0, 20.0] {
            let r = replay_with(&d, d.tol, &[("w", w), ("t", t)]).expect("override");
            one_volume(&r, plate_volume(w, t), &format!("table w={w} t={t}"));
        }
    }
}

/// The value and the written text of `param x value=(<src>)` after `param a value=7`, `b=3`, `c=2`.
fn eval(src: &str) -> (f64, String) {
    let text = format!("{HEAD}param a value=7\nparam b value=3\nparam c value=2\nparam x value=({src})\n");
    let d = read(&text).unwrap_or_else(|r| panic!("{src}: {r:?}"));
    let Stmt::Param { value, .. } = &d.stmts[3] else { panic!() };
    let line = write(&d).lines().nth(4).unwrap().to_string();
    (*value, line.strip_prefix("param x value=").unwrap().to_string())
}

#[test]
fn precedence_and_associativity() {
    let (a, b, c) = (7.0f64, 3.0f64, 2.0f64);
    // (source, the value Rust gives for the same operations in the same order, the canonical text)
    let rows: [(&str, f64, &str); 22] = [
        ("a-b-c", (a - b) - c, "(a-b-c)"),
        ("a/b/c", (a / b) / c, "(a/b/c)"),
        ("-a*b", (-a) * b, "(-a*b)"),
        ("-(a+b)", -(a + b), "(-(a+b))"),
        ("a+b*c", a + (b * c), "(a+b*c)"),
        ("(a+b)*c", (a + b) * c, "((a+b)*c)"),
        ("a*b/c", (a * b) / c, "(a*b/c)"),
        ("a/b*c", (a / b) * c, "(a/b*c)"),
        ("a-(b-c)", a - (b - c), "(a-(b-c))"),
        ("a/(b/c)", a / (b / c), "(a/(b/c))"),
        ("--a", -(-a), "(--a)"),
        ("a- -b", a - (-b), "(a--b)"),
        ("2*-3", 2.0 * -3.0, "(2*-3)"),
        ("-(a*b)", -(a * b), "(-(a*b))"),
        ("-(2)", -2.0, "(-(2))"),
        ("-2", -2.0, "(-2)"),
        // Spellings that normalise to the same tree.
        ("( a + b )*c", (a + b) * c, "((a+b)*c)"),
        ("((a))", a, "(a)"),
        ("(a-b)-c", (a - b) - c, "(a-b-c)"),
        ("a+(b*c)", a + (b * c), "(a+b*c)"),
        ("0.750*a", 0.75 * a, "(0.75*a)"),
        ("a / b * - c", (a / b) * (-c), "(a/b*-c)"),
    ];
    for (src, want, canon) in rows {
        let (v, text) = eval(src);
        assert_eq!(v.to_bits(), want.to_bits(), "{src}: {v} vs {want}");
        assert_eq!(text, canon, "{src}");
    }
    // The trees: unary minus binds tighter than `*`; a `-` before a literal is the literal.
    let p = |s: &str| Expr::parse(s).unwrap();
    let pa = || Box::new(Expr::Param("a".into()));
    let pb = || Box::new(Expr::Param("b".into()));
    assert_eq!(p("-a*b"), Expr::Bin(BinOp::Mul, Box::new(Expr::Neg(pa())), pb()));
    assert_eq!(p("-(a*b)"), Expr::Neg(Box::new(Expr::Bin(BinOp::Mul, pa(), pb()))));
    assert_eq!(p("-2"), Expr::Num(-2.0));
    assert_eq!(p("-(2)"), Expr::Neg(Box::new(Expr::Num(2.0))));
}

#[test]
fn every_function_is_libms_own_value_to_the_bit() {
    let (a, b) = (7.0f64, 3.0f64);
    let rows: [(&str, f64); 13] = [
        ("sqrt(2)", libm::sqrt(2.0)),
        ("abs(-3.5)", libm::fabs(-3.5)),
        ("min(a,b)", libm::fmin(a, b)),
        ("max(a,b)", libm::fmax(a, b)),
        ("sin(1.2)", libm::sin(1.2)),
        ("cos(1.2)", libm::cos(1.2)),
        ("tan(1.2)", libm::tan(1.2)),
        ("asin(0.3)", libm::asin(0.3)),
        ("acos(0.3)", libm::acos(0.3)),
        ("atan2(1,-2)", libm::atan2(1.0, -2.0)),
        ("pi()", PI),
        // deg: x degrees in radians, the table's formula x * (PI / 180.0).
        ("deg(30)", 30.0 * (PI / 180.0)),
        ("sin(deg(90))", libm::sin(90.0 * (PI / 180.0))),
    ];
    for (src, want) in rows {
        let (v, text) = eval(src);
        assert_eq!(v.to_bits(), want.to_bits(), "{src}: {v} vs {want}");
        assert_eq!(text, format!("({src})"), "{src}: the canonical text");
    }
}

/// The refusal of `body` read after the header, `param a value=7`, `b=3`, the 10 x 10 sketch s1 and its extrude plate.
fn refused(body: &str) -> (u32, u32, What, String) {
    let pre = format!(
        "{HEAD}param a value=7\nparam b value=3\nsketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\n\
         point p1 sketch=s1 x=0 y=0\npoint p2 sketch=s1 x=10 y=0\npoint p3 sketch=s1 x=10 y=10\n\
         line l1 sketch=s1 a=p1 b=p2\nline l2 sketch=s1 a=p2 b=p3\nline l3 sketch=s1 a=p3 b=p1\n\
         extrude plate sketch=s1 outer=l1 dir=[0 0 1] length=1\n"
    );
    let text = format!("{pre}{body}\n");
    let r = read(&text).expect_err(body);
    let line = text.lines().nth(r.line as usize - 1).unwrap().to_string();
    (r.line, r.col, r.what, line)
}

/// The 1-based column of the `n`-th (0-based) occurrence of `pat` in `line`.
fn col(line: &str, pat: &str, n: usize) -> u32 {
    line.match_indices(pat).nth(n).expect(pat).0 as u32 + 1
}

#[test]
fn every_expression_refusal_names_line_and_column() {
    const L: u32 = 12; // the body's line
    let case = |body: &str, pat: &str, n: usize, what: What| {
        let (l, c, w, line) = refused(body);
        assert_eq!((l, c, &w), (L, col(&line, pat, n), &what), "{body}");
    };
    case("param x value=(zz+1)", "zz", 0, What::UnknownRef("zz".into()));
    case("param x value=(x+1)", "x", 1, What::UnknownRef("x".into()));
    case("param x value=(s1*2)", "s1", 0, What::WrongTarget("s1".into()));
    case("param x value=(plate)", "plate", 0, What::WrongTarget("plate".into()));
    case("param x value=(a/(b-3))", "/", 0, What::DivisionByZero);
    case("param x value=(1e300*1e300)", "*", 0, What::NonFinite);
    case("param x value=(1e999)", "1e999", 0, What::NonFinite);
    case("param x value=(sqrt(-1))", "sqrt", 0, What::Domain("sqrt"));
    case("param x value=(asin(2))", "asin", 0, What::Domain("asin"));
    case("param x value=(a*)", ")", 0, What::BadExpr);
    case("param x value=()", ")", 0, What::BadExpr);
    case("param x value=(a a)", "a", 4, What::BadExpr);
    case("param x value=(2a)", "a", 3, What::BadExpr);
    case("param x value=(a#b)", "#", 0, What::BadExpr);
    case("param x value=(a\"b)", "\"", 0, What::BadExpr);
    case("param x value=(foo(1))", "foo", 0, What::UnknownFunction("foo".into()));
    case("param x value=(min(a))", "min", 0, What::ArgCount { func: "min", want: 2, got: 1 });
    case("param x value=(pi(1))", "pi", 0, What::ArgCount { func: "pi", want: 0, got: 1 });
    case("param x value=(1.5e)", "1.5e", 0, What::BadNumber);
    case("param a value=1", "a", 2, What::DuplicateId("a".into()));
    case("param s1 value=1", "s1", 0, What::DuplicateId("s1".into()));
    case("param a-b value=1", "a-b", 0, What::BadId);
    case("param 9a value=1", "9a", 0, What::BadId);
    case("param x value=(a+(b)", "(", 0, What::Unterminated);
    case("param x", "param", 0, What::MissingKey("value"));
    // In a statement's slot: the reference rule is the same, and an expression in an integer slot refuses BadNumber.
    case("point q sketch=s1 x=(later) y=0", "later", 0, What::UnknownRef("later".into()));
    case("point q sketch=s1 x=(p1) y=0", "p1", 0, What::WrongTarget("p1".into()));
    // VUGPATTERN (SR1351, VUG-DOC-PARAM-INT) flipped this case: `loaded=(1)` now reads (an integer slot takes an
    // expression within the document's lin of a whole number); the refusal at the slot is a fractional one's.
    case("machine m loaded=(1.5) lib=shop", "(", 0, What::NotAnInteger { key: "loaded".into(), value: 1.5 });
    case("fillet f1 on=plate edges=[[extrude cap_end (0) 0]] r=1", "(", 0, What::BadNumber);
    // A forward reference: declared on a LATER line is not yet declared (SR1332's UnknownRef for a later body).
    let (l, c, w, line) = refused("param x value=(y)\nparam y value=1");
    assert_eq!((l, c, w), (L, col(&line, "y", 0), What::UnknownRef("y".into())));
    // Nesting: 64 levels read, the 65th opening refuses BadExpr at its column.
    let deep = |n: usize| format!("param x value=({}a{})", "(".repeat(n), ")".repeat(n));
    assert!(read(&format!("{HEAD}param a value=1\n{}\n", deep(64))).is_ok());
    let text = format!("{HEAD}param a value=1\n{}\n", deep(65));
    let r = read(&text).expect_err("65 levels");
    assert_eq!((r.line, r.col, r.what), (3, 15 + 65, What::BadExpr));
    // The header takes no expression.
    let r = read("vug-doc version=1 lin=(1e-6) ang=1e-9\n").expect_err("header");
    assert_eq!((r.line, r.col, r.what), (1, 23, What::BadValue { key: "lin".into() }));
}

#[test]
fn a_computed_value_the_statement_refuses_is_named_at_its_line() {
    // r = w - 100 = -60. MEASURED: sketch_core keeps a circle's radius as a parameter without a sign check, so the
    // refusal is brep_core's own on the profile at the feature that sweeps it (the cut `hole`), by its line — exactly
    // what the literal `r=-60` gets today; never a drawn body.
    let text = PLATE.replace("r=(min(w,h)/8)", "r=(w-100)");
    let d = canonical(&text);
    let r = replay(&d, d.tol);
    println!("negative radius: {:?}", r.failures);
    let hole = line_of(&text, "extrude hole");
    assert_eq!(r.failures.len(), 1, "a negative radius is refused, never drawn: {:?}", r.failures);
    assert_eq!((r.failures[0].line, r.failures[0].id.as_str()), (hole, "hole"), "{:?}", r.failures);
    assert!(r.bodies.is_empty());
    let lit = canonical(&PLATE.replace("r=(min(w,h)/8)", "r=-60"));
    assert_eq!(replay(&lit, lit.tol).failures, r.failures, "the literal's refusal, the same");
    assert_eq!(format!("{:?}", r.failures[0].fault), NEGATIVE_RADIUS_FAULT);
}

/// MEASURED on the first run: the fault replay names for a computed radius of -60, at the sweeping feature's line.
const NEGATIVE_RADIUS_FAULT: &str = "Brep: the profile arc radius given makes no shape; it must be greater than zero";

#[test]
fn replay_with_refuses_by_name() {
    let d = canonical(PLATE);
    assert_eq!(replay_with(&d, d.tol, &[("s1", 1.0)]).unwrap_err(), Overridden::UnknownParam("s1".into()));
    assert_eq!(replay_with(&d, d.tol, &[("nope", 1.0)]).unwrap_err(), Overridden::UnknownParam("nope".into()));
    assert_eq!(replay_with(&d, d.tol, &[("w", 1.0), ("w", 2.0)]).unwrap_err(), Overridden::Duplicate("w".into()));
    assert_eq!(replay_with(&d, d.tol, &[("w", f64::NAN)]).unwrap_err(), Overridden::NonFinite("w".into()));
    // A value that makes a later expression refuse comes back at that statement's line in the document.
    let text = format!("{PLATE}param g value=(t/(w-50))\n");
    let d = canonical(&text);
    let Overridden::Refused(r) = replay_with(&d, d.tol, &[("w", 50.0)]).unwrap_err() else { panic!() };
    let g = line_of(&text, "param g");
    let gl = text.lines().nth(g as usize - 1).unwrap();
    assert_eq!((r.line, r.col, r.what), (g, col(gl, "/", 0), What::DivisionByZero));
}

/// Every complete `vug-doc version=1` string literal in a test source (the bool.rs reader of the same name, which
/// tests/bool.rs keeps private; transcribed for the fixtures this file round-trips).
fn doc_literals(src: &str) -> Vec<String> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i] == b'\'' && b.get(i + 2) == Some(&b'\'') {
            i += 3;
        } else if b[i] == b'\'' && b.get(i + 1) == Some(&b'\\') && b.get(i + 3) == Some(&b'\'') {
            i += 4;
        } else if src[i..].starts_with("r#\"") {
            let st = i + 3;
            let end = src[st..].find("\"#").expect("raw string closes") + st;
            out.push(src[st..end].to_string());
            i = end + 2;
        } else if b[i] == b'"' {
            let mut s = String::new();
            i += 1;
            while b[i] != b'"' {
                if b[i] == b'\\' {
                    match b[i + 1] {
                        b'n' => s.push('\n'),
                        b't' => s.push('\t'),
                        b'r' => s.push('\r'),
                        b'0' => s.push('\0'),
                        b'\\' => s.push('\\'),
                        b'"' => s.push('"'),
                        b'\'' => s.push('\''),
                        b'u' => {
                            let close = src[i..].find('}').unwrap() + i;
                            s.push(char::from_u32(u32::from_str_radix(&src[i + 3..close], 16).unwrap()).unwrap());
                            i = close - 1;
                        }
                        b'\n' => {
                            i += 2;
                            while matches!(b[i], b' ' | b'\t' | b'\n' | b'\r') {
                                i += 1;
                            }
                            continue;
                        }
                        c => panic!("escape {}", c as char),
                    }
                    i += 2;
                } else {
                    let c = src[i..].chars().next().unwrap();
                    s.push(c);
                    i += c.len_utf8();
                }
            }
            i += 1;
            out.push(s);
        } else {
            i += 1;
        }
    }
    out.into_iter().filter(|s| s.starts_with("vug-doc version=1")).collect()
}

fn same_replay(a: &Replay, b: &Replay, what: &str) {
    assert_eq!(a.failures, b.failures, "{what}: failures");
    assert_eq!(a.params, b.params, "{what}: params");
    assert_eq!(a.solids.len(), b.solids.len(), "{what}: solids");
    for (x, y) in a.solids.iter().zip(&b.solids) {
        assert_eq!((&x.id, &x.brep), (&y.id, &y.brep), "{what}: solid");
    }
    assert_eq!(a.bodies.len(), b.bodies.len(), "{what}: bodies");
    for (x, y) in a.bodies.iter().zip(&b.bodies) {
        assert_eq!((&x.id, &x.at, &x.brep), (&y.id, &y.at, &y.brep), "{what}: body");
        let (vx, vy) = (properties(&x.brep, Tol::DEFAULT).map(|m| m.volume), properties(&y.brep, Tol::DEFAULT).map(|m| m.volume));
        assert_eq!(vx.map(f64::to_bits), vy.map(f64::to_bits), "{what}: volume bits");
    }
    assert_eq!(a.sketches.len(), b.sketches.len(), "{what}: sketches");
    assert_eq!(a.program, b.program, "{what}: program");
}

#[test]
fn every_fixture_round_trips_and_replay_with_no_override_is_replay() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/");
    let mut texts: Vec<(String, String)> = Vec::new();
    for f in ["doc.rs", "diff.rs", "from_sketch.rs", "intent.rs", "intent_scan.rs", "bool.rs"] {
        let src = std::fs::read_to_string(format!("{dir}{f}")).expect(f);
        texts.extend(doc_literals(&src).into_iter().map(|t| (f.to_string(), t)));
    }
    let mut mine = vec![PLATE.to_string(), format!("{PLATE}param g value=(t/(w-50))\n"), every_slot_doc().1];
    mine.push(STOCK_CYL.to_string());
    texts.extend(mine.into_iter().map(|t| ("param.rs".to_string(), t)));
    let (mut n, mut existing) = (0, 0);
    for (f, text) in &texts {
        let Ok(d) = read(text) else { continue };
        n += 1;
        let w = write(&d);
        assert_eq!(read(&w).expect("re-read"), d, "{f}: read(write(doc)) == doc\n{text}");
        assert_eq!(write(&read(&w).unwrap()), w, "{f}: the writer's text is a fixed point");
        if f != "param.rs" {
            existing += 1;
            assert!(!d.stmts.iter().any(|s| matches!(s, Stmt::Driven { .. } | Stmt::Param { .. })), "{f}: no existing statement changes form");
        }
        let plain = replay(&d, d.tol);
        let with = replay_with(&d, d.tol, &[]).unwrap_or_else(|e| panic!("{f}: {e:?}\n{text}"));
        same_replay(&plain, &with, f);
    }
    println!("fixtures read {n}, of them existing {existing}");
    assert_eq!((n, existing), (FIXTURES_READ, EXISTING_READ));
}
// MEASURED on the first run and pinned: the existing fixture literals that read (the 15 SR1332 pinned in doc.rs, intent.rs,
// intent_scan.rs, and bool.rs's `HEAD`, an empty document), and this file's four.
const FIXTURES_READ: usize = 20;
const EXISTING_READ: usize = 16;

/// The f64 keys of every verb, enumerated from the lexer (`statement`, `constraint`, `op_stmt` at 46b6b7a4a: every
/// f64 / num / nums / vec2 / vec3 / aabb / pts / polys read). Integer keys are absent by design (VUG-DOC-PARAM-INT).
const F64_KEYS: [(&str, &[&str]); 31] = [
    ("sketch", &["o", "z", "x"]),
    ("point", &["x", "y"]),
    ("circle", &["r"]),
    ("arc", &["r", "start", "end"]),
    ("distance", &["d"]),
    ("distance_point_line", &["d"]),
    ("angle", &["angle"]),
    ("radius", &["r"]),
    ("diameter", &["d"]),
    ("fix", &["at"]),
    ("extrude", &["dir", "length"]),
    ("revolve", &["axis_o", "axis_d", "angle"]),
    ("fillet", &["r"]),
    ("chamfer", &["d1", "d2"]),
    ("machine", &["envelope", "safe_z", "power_max", "ask_above"]),
    ("axis", &["min", "max", "max_feed", "max_accel", "rapid"]),
    ("tool", &["dc", "lf", "apmx", "sig", "ramp"]),
    ("stock", &["size", "radius", "height", "origin"]),
    ("fixture", &["keepout"]),
    ("drill", &["points", "top", "depth", "peck", "feed", "plunge", "rpm"]),
    ("contour", &["profile", "top", "depth", "feed", "plunge", "rpm"]),
    ("pocket", &["outline", "islands", "top", "depth", "stepover", "chord", "feed", "plunge", "rpm"]),
    ("face", &["lo", "hi", "top", "depth", "stepover", "feed", "plunge", "rpm"]),
    (
        "slice",
        &[
            "triangles", "layer_h", "first_layer", "width", "density", "filament", "print_feed", "first_layer_feed",
            "retract", "retract_feed", "retract_min_travel", "z_hop", "hotend_c", "bed_c",
        ],
    ),
    ("print_layers", &["slices"]),
    ("rest", &["outline", "islands", "top", "depth", "stepover", "feed", "plunge", "rpm"]),
    ("laser_cut", &["polylines"]),
    ("scan", &["confidence"]),
    ("photo", &["pitch", "h"]),
    ("param", &[]),
    ("line", &[]),
];

/// Every verb with every f64 key, as literals (canonical text).
const EVERY_SLOT: &str = r#"vug-doc version=1 lin=1e-6 ang=1e-9
param z value=0
sketch s1 o=[1 2 3] z=[0 0 1] x=[1 0 0]
point p1 sketch=s1 x=1.5 y=-2
point p2 sketch=s1 x=10 y=0
point p3 sketch=s1 x=10 y=5
line l1 sketch=s1 a=p1 b=p2
line l2 sketch=s1 a=p2 b=p3
circle c1 sketch=s1 centre=p1 r=4
arc a1 sketch=s1 centre=p2 r=3 start=0.5 end=2.5
distance k1 sketch=s1 a=p1 b=p2 d=8.5
distance_point_line k2 sketch=s1 p=p3 line=l1 d=5
angle k3 sketch=s1 a=l1 b=l2 angle=1.5707963267948966
radius k4 sketch=s1 circle=c1 r=4
diameter k5 sketch=s1 circle=a1 d=6
fix k6 sketch=s1 p=p1 at=[1.5 -2]
extrude x1 sketch=s1 outer=l1 dir=[0 0 1] length=12
revolve r1 sketch=s1 outer=c1 axis_o=[0 -10] axis_d=[1 0] angle=3.14
fillet f1 on=x1 edges=[[extrude cap_end 0 0]] r=0.5
chamfer h1 on=x1 edges=[[extrude cap_end 0 1]] d1=0.5 d2=0.25
machine m name="mill" kind=mill3 kinematics=cartesian units=mm envelope=[[0 0 0] [300 200 100]] safe_z=5 power=spindle power_max=24000 ask_above=18000
axis axis=x min=0 max=300 max_feed=5000 max_accel=500 rapid=8000
tool number=1 kind=flat_end dc=6 lf=20 apmx=10 nof=2 sig=2.0943951023931953 ramp=3
stock shape=box size=[100 60 20] origin=[0 0 -20]
fixture name="vise" keepout=[[[0 0 0] [10 10 10]] [[20 20 0] [30 30 10]]]
drill d1 on=x1 points=[[5 5] [10 5]] top=0 depth=-5 peck=1 tool=1 feed=100 plunge=50 rpm=1000
contour o1 on=x1 profile=[[0 0] [10 0] [10 10]] top=0 depth=-2 side=outside tool=1 feed=100 plunge=50 rpm=1000
pocket q1 on=x1 outline=[[0 0] [10 0] [10 10] [0 10]] islands=[[[2 2] [3 2] [3 3]]] top=0 depth=-1 stepover=2 chord=0.01 climb=yes tool=1 feed=100 plunge=50 rpm=1000
face fa on=x1 lo=[0 0] hi=[10 10] top=0 depth=-0.5 stepover=3 along=x tool=1 feed=100 plunge=50 rpm=1000
slice sl on=x1 triangles=[[[0 0 0] [1 0 0] [0 1 0]]] tool=1 layer_h=0.2 first_layer=0.3 width=0.45 perimeters=2 density=0.2 top_layers=3 bottom_layers=3 filament=1.75 print_feed=1800 first_layer_feed=900 retract=1 retract_feed=2400 retract_min_travel=2 z_hop=0.2 hotend_c=210 bed_c=60
print_layers pl on=x1 slices=[[0.2 [[[0 0] [1 0] [1 1]]]]] tool=1
rest re on=x1 outline=[[0 0] [10 0] [10 10]] islands=[[[1 1] [2 1] [2 2]]] top=0 depth=-1 after=1 stepover=1 climb=no tool=1 feed=100 plunge=50 rpm=1000
laser_cut lc on=x1 polylines=[[[0 0] [5 5]]] passes=1
scan sc path="a.prb" pose=identity confidence=0.9
photo path="p.png" pitch=5 h=[1 0 0 0 1 0 0 0 1]
"#;

/// The second stock form (one stock per document).
const STOCK_CYL: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
param z value=0
machine m name=\"lathe\" kind=lathe2 kinematics=cartesian units=mm envelope=[[0 0 0] [300 200 100]] safe_z=5 power=spindle power_max=3000 ask_above=2500
stock shape=cylinder radius=(z+10) height=(z+30) origin=[(z+0) (z+0) (z+-5)]
";

/// The top-level `key=value` items of one line (outside strings and brackets), with their byte offsets.
fn items(line: &str) -> Vec<(usize, usize)> {
    let b = line.as_bytes();
    let (mut depth, mut in_str, mut esc, mut st) = (0i32, false, false, 0usize);
    let mut out = Vec::new();
    for i in 0..=b.len() {
        let c = if i < b.len() { b[i] } else { b' ' };
        if in_str {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == b'"' {
                in_str = false;
            }
            continue;
        }
        match c {
            b'"' => in_str = true,
            b'[' => depth += 1,
            b']' => depth -= 1,
            b' ' if depth == 0 => {
                if i > st {
                    out.push((st, i));
                }
                st = i + 1;
            }
            _ => {}
        }
    }
    out
}

/// The literal document's twin with every number of every f64 key written `(z+<number>)` (z = 0, so the value is the
/// literal's bits for every literal but -0, which the fixture does not use), and the slots expected: (line, key, at).
fn every_slot_doc() -> (Vec<(usize, String, u32)>, String) {
    let mut expected = Vec::new();
    let mut out = String::new();
    for (ln, line) in EVERY_SLOT.lines().enumerate() {
        let verb = line.split(' ').next().unwrap();
        let keys: &[&str] = F64_KEYS.iter().find(|(v, _)| *v == verb).map(|(_, k)| *k).unwrap_or(&[]);
        let mut new = String::new();
        let mut last = 0;
        for (a, b) in items(line) {
            let item = &line[a..b];
            let Some(eq) = item.find('=') else { continue };
            let key = &item[..eq];
            if !keys.contains(&key) {
                continue;
            }
            new.push_str(&line[last..a + eq + 1]);
            let v = &item[eq + 1..];
            let mut at = 0u32;
            let mut i = 0;
            let vb = v.as_bytes();
            while i < vb.len() {
                if matches!(vb[i], b'[' | b']' | b' ') {
                    new.push(vb[i] as char);
                    i += 1;
                    continue;
                }
                let st = i;
                while i < vb.len() && !matches!(vb[i], b'[' | b']' | b' ') {
                    i += 1;
                }
                new.push_str(&format!("(z+{})", &v[st..i]));
                expected.push((ln, key.to_string(), at));
                at += 1;
            }
            last = b;
        }
        new.push_str(&line[last..]);
        out.push_str(&new);
        out.push('\n');
    }
    (expected, out)
}

#[test]
fn an_expression_reads_in_every_f64_slot_the_lexer_has() {
    let lit = canonical(EVERY_SLOT);
    let (expected, text) = every_slot_doc();
    let d = canonical(&text);
    assert_eq!(d.stmts.len(), lit.stmts.len());
    let mut got = Vec::new();
    let mut covered: BTreeSet<(String, String)> = BTreeSet::new();
    for (i, (s, l)) in d.stmts.iter().zip(&lit.stmts).enumerate() {
        assert_eq!(s.plain(), l, "line {}: the driven values are the literal twin's", i + 2);
        if let Stmt::Driven { exprs, .. } = s {
            let verb = write(&Doc { tol: d.tol, stmts: vec![s.clone()], lines: vec![] }).lines().nth(1).unwrap().split(' ').next().unwrap().to_string();
            for k in exprs.keys() {
                got.push((i + 1, k.key.clone(), k.at));
                covered.insert((verb.clone(), k.key.clone()));
            }
        }
    }
    let mut want = expected.clone();
    want.sort();
    got.sort();
    assert_eq!(got, want, "the slots are where the numbers were");
    // The cylinder stock's radius / height, and a list and nested list slot each (stock origin; pocket outline / islands).
    let cyl = canonical(STOCK_CYL);
    let Stmt::Driven { exprs, stmt } = &cyl.stmts[2] else { panic!() };
    assert!(matches!(**stmt, Stmt::Stock(_)));
    for k in exprs.keys() {
        covered.insert(("stock".into(), k.key.clone()));
    }
    let all: BTreeSet<(String, String)> =
        F64_KEYS.iter().flat_map(|(v, ks)| ks.iter().map(move |k| (v.to_string(), k.to_string()))).collect();
    assert_eq!(covered, all, "every f64 key of the enumeration carries an expression");
    assert!(text.contains("outline=[[(z+0) (z+0)] [(z+10) (z+0)]"), "a pts list slot");
    assert!(text.contains("islands=[[[(z+2) (z+2)]"), "a nested polys list slot");
    // VUGPATTERN (SR1351, VUG-DOC-PARAM-INT) flipped this table: an expression in an integer slot READS (and writes back
    // byte-identical) when it is within the document's lin of a whole number; a fractional one refuses NotAnInteger at
    // the value (it refused BadNumber before the integer rule).
    for (from, to) in [
        ("tool number=1 ", "tool number=(1) "),
        (" nof=2 ", " nof=(2) "),
        (" perimeters=2 ", " perimeters=(2) "),
        (" passes=1", " passes=(1)"),
        (" after=1 ", " after=(1) "),
        ("peck=1 tool=1 ", "peck=1 tool=(1) "),
    ] {
        let good = EVERY_SLOT.replacen(from, to, 1);
        let d = read(&good).unwrap_or_else(|r| panic!("{to}: {r:?}"));
        assert_eq!(write(&d), good, "{to}: written back");
        let key = to.trim().rsplit(' ').next().unwrap().split('=').next().unwrap().to_string();
        let n: f64 = to.split('(').nth(1).unwrap().trim_end_matches(|c| c == ')' || c == ' ').parse().unwrap();
        let frac = good.replacen(to, &to.replace(")", "+0.5)"), 1);
        let r = read(&frac).expect_err(to);
        let line = frac.lines().nth(r.line as usize - 1).unwrap();
        assert_eq!((r.col, r.what), (col(line, "(", 0), What::NotAnInteger { key, value: n + 0.5 }), "{to}");
    }
}

#[test]
fn diff_names_expression_changes() {
    let base = read(PLATE).unwrap();
    let d = |a: &Doc, b: &str| -> Diff { diff(a, &read(b).unwrap()) };
    assert_eq!(d(&base, &PLATE.replace("(w*0.75)", "(w*0.8)")).text(), "~ param h value: (w*0.75) -> (w*0.8)\n");
    assert_eq!(d(&base, &PLATE.replace("param t value=10", "param t value=12")).text(), "~ param t value: 10 -> 12\n");
    let literal = read(&PLATE.replace("length=(t)", "length=10")).unwrap();
    assert_eq!(diff(&literal, &base).text(), "~ extrude plate length: 10 -> (t)\n", "a literal to an expression of the same value is named");
    // A spaced spelling of the same tree is no change.
    assert!(d(&base, &PLATE.replace("(w*0.75)", "( w * 0.75 )")).is_empty());
}

fn propose(line: &str) -> Proposal {
    Proposal { stmt: line.to_string(), confidence: 1.0, why: String::new(), shapes: Vec::new() }
}

#[test]
fn the_dependency_edge_holds_through_intent() {
    let base = canonical(PLATE);
    // (a) Replacing `param w` in place re-evaluates its dependants: the body at w = 60.
    let d = apply(&base, &propose("param w value=60")).expect("replace w");
    let r = replay(&d, d.tol);
    one_volume(&r, plate_volume(60.0, 10.0), "apply w=60");
    assert_eq!(r.params[1].value, 45.0);
    // (b) Removing a param a later statement reads is refused exactly as removing a sketch an extrude reads: THE
    // reader's UnknownRef at the first dependant's line and the reference's column (measured: the same refusal shape).
    let gone = |prefix: &str| {
        let text: String = PLATE.lines().filter(|l| !l.starts_with(prefix)).map(|l| format!("{l}\n")).collect();
        let r = read(&text).expect_err(prefix);
        let line = text.lines().nth(r.line as usize - 1).unwrap().to_string();
        (r, line)
    };
    let (r, line) = gone("param w ");
    assert_eq!((r.line, r.col, r.what), (2, col(&line, "w", 0), What::UnknownRef("w".into())), "{line}");
    let (r, line) = gone("sketch s2 ");
    assert_eq!((r.line, r.col, r.what), (15, col(&line, "s2", 1), What::UnknownRef("s2".into())), "{line}");
    // (c) A replacement that makes a later expression refuse comes back at the dependant's line, by name.
    let text = format!("{PLATE}param g value=(t/(w-50))\n");
    let base = canonical(&text);
    let Err(Reason::Lex(r)) = apply(&base, &propose("param w value=50")) else { panic!("refused") };
    let g = line_of(&text, "param g");
    let gl = text.lines().nth(g as usize - 1).unwrap();
    assert_eq!((r.line, r.col, r.what), (g, col(gl, "/", 0), What::DivisionByZero));
}

// ---- condition 1: the tree round trip as a property ----

/// A fixed-seed LCG (Knuth's MMIX constants), no dependency.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn pick(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const LITERALS: [f64; 14] = [0.0, -0.0, 1.0, 2.0, 37.0, 100.0, -2.0, -2.5, 0.1, 1e-7, 1e300, 5e-324, -1e-7, 0.75];
const NAMES: [&str; 6] = ["a", "b", "w_1", "pi", "e", "e5"];
const FUNCS: [(doc_core::Func, usize); 12] = [
    (doc_core::Func::Sqrt, 1),
    (doc_core::Func::Abs, 1),
    (doc_core::Func::Min, 2),
    (doc_core::Func::Max, 2),
    (doc_core::Func::Sin, 1),
    (doc_core::Func::Cos, 1),
    (doc_core::Func::Tan, 1),
    (doc_core::Func::Asin, 1),
    (doc_core::Func::Acos, 1),
    (doc_core::Func::Atan2, 2),
    (doc_core::Func::Pi, 0),
    (doc_core::Func::Deg, 1),
];

fn tree(g: &mut Lcg, depth: u32) -> Expr {
    let k = if depth == 0 { g.pick(2) } else { g.pick(5) };
    match k {
        0 => Expr::Num(LITERALS[g.pick(LITERALS.len())]),
        1 => Expr::Param(NAMES[g.pick(NAMES.len())].to_string()),
        2 => Expr::Neg(Box::new(tree(g, depth - 1))),
        3 => {
            let op = [BinOp::Add, BinOp::Sub, BinOp::Mul, BinOp::Div][g.pick(4)];
            Expr::Bin(op, Box::new(tree(g, depth - 1)), Box::new(tree(g, depth - 1)))
        }
        _ => {
            let (f, n) = FUNCS[g.pick(FUNCS.len())];
            Expr::Call(f, (0..n).map(|_| tree(g, depth - 1)).collect())
        }
    }
}

fn kinds(e: &Expr, seen: &mut [bool; 5]) {
    match e {
        Expr::Num(_) => seen[0] = true,
        Expr::Param(_) => seen[1] = true,
        Expr::Neg(x) => {
            seen[2] = true;
            kinds(x, seen)
        }
        Expr::Bin(_, a, b) => {
            seen[3] = true;
            kinds(a, seen);
            kinds(b, seen)
        }
        Expr::Call(_, xs) => {
            seen[4] = true;
            xs.iter().for_each(|x| kinds(x, seen))
        }
    }
}

#[test]
fn random_trees_round_trip_through_the_canonical_text() {
    let mut g = Lcg(0x5EED_1334);
    let mut seen = [false; 5];
    for i in 0..3000 {
        let t = tree(&mut g, 1 + (i % 5) as u32);
        kinds(&t, &mut seen);
        let text = t.text();
        let back = Expr::parse(&text).unwrap_or_else(|e| panic!("#{i} {text}: {e:?}\n{t:?}"));
        assert_eq!(back, t, "#{i} parse(text(tree)) == tree: {text}");
        // -0 and 0 are equal as trees; the bits too.
        assert_eq!(format!("{back:?}"), format!("{t:?}"), "#{i} the same literals to the bit: {text}");
        assert_eq!(back.text(), text, "#{i} text(parse(text)) == text");
    }
    assert_eq!(seen, [true; 5], "every node kind generated");
    // The cases the rule exists for, spelled.
    let n = |x: f64| Box::new(Expr::Num(x));
    let a = || Box::new(Expr::Param("a".into()));
    assert_eq!(Expr::Bin(BinOp::Sub, a(), n(-2.0)).text(), "a--2");
    assert_eq!(Expr::Bin(BinOp::Mul, a(), n(-2.0)).text(), "a*-2");
    assert_eq!(Expr::Neg(n(2.0)).text(), "-(2)");
    assert_eq!(Expr::Bin(BinOp::Mul, n(1e-7), n(5e-324)).text(), "1e-7*5e-324");
    assert_eq!(Expr::Bin(BinOp::Sub, a(), Box::new(Expr::Bin(BinOp::Sub, a(), a()))).text(), "a-(a-a)");
}
