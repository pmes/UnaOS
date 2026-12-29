// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUG-HOLE-FEATURE (LEDGER SR1560): a hole as ONE statement, `hole <id> on=<body> face=<flat face's word> at=[x y]
//! d=<mm> | std=<M size> fit=fine|medium|coarse depth=thru|<mm> [tip=<deg>] [cbore=[D h] | csink=[D deg]]`.
//!
//! WHERE. On a face parallel to the sketch that opened the body (either cap of a plate, a step on it), `at` is that sketch's
//! x and y ([`opening_sketch`]), whichever way the face looks; on any other flat face it is the face's own frame (a side's
//! starts at its segment's start and runs along it, then along the extrude; at the segment's END, and runs back, where the extrude goes against its sketch's normal). The hole runs from the face into the body,
//! square to it. On the OUTSIDE of a round face (CUT-CROSS, LEDGER SR1562) `at` is [s deg]: s mm along the face's axis from
//! where its frame starts (a revolve's axis_o, an extrude's sketch) and deg about it; the hole points at the axis, square to
//! it, and `depth` is from the crown, the round face's own point there. `depth` is from the face to the flat bottom (a drill's point only with `tip=`: HOLE-DRILL-POINT, SR1603, the full angle of the
//! cone below the full width, `depth` still to where the full width ends); `thru` runs
//! past the body's far side.
//! ONE CUTTER. The hole is one revolve of a stepped profile about its axis, its mouth flush with the face (a round face: [`LIFT`]
//! above the crown), subtracted by
//! THE boolean (replay.rs `settle`): bore r; a counterbore D wide and h deep; a countersink D wide at the face, `deg` the
//! full angle of its cone.
//! THE WORDS. Each profile segment carries an EntityId of its own ([`seg_id`]: past every statement's index), spelled
//! `<id>.bore`, `<id>.cbore`, `<id>.cbore-floor`, `<id>.csink`, `<id>.bottom`, `<id>.point` in the document's one id map (replay.rs
//! `Ids`): `[operand 1 [swept revolve h1.bore]]` names the bore as any swept face's word does, through later booleans and
//! a pattern (`[operand 1 [instance 2 [swept revolve h1.bore]]]`). A dotted word is no statement id, so none collides.
//! THE STANDARD. `std=` takes its diameter from [`crate::standards`] (ISO 273). Those figures are RECALLED, not checked
//! against the document, and [`Size::words`] says so; nothing here says a hole is to a standard.
//! SLOT (LEDGER SR1754): `slot=[L deg]` draws the hole out to L mm over all, its ends round, along the direction `deg` degrees from the x that
//! `at` is read in; on a round face it lies along the shaft (`deg` 0), which is a keyway cut with an end mill. `at` is its middle. A
//! counterbore is drawn out with it by the same run. Its walls are the words `<id>.side1`, `.end1`, `.side2`, `.end2` (`.end1` the end it
//! points at), `.bottom`, `.cbore` and `.cbore-floor`. A drill's point and a countersink are a round hole's.
//! REFUSALS are sentences ([`HoleFault`]): what does not fit, and what to do.

use crate::replay::Fault;
use crate::{Class, METRIC, Stmt, Tol, f64_text};
use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use brep_core::{Brep, Frame, Source, Surface, SurfaceKind, Vec2};
use core::f64::consts::PI;
use sketch_core::{Edge, EntityId, Loop, Profile};

/// The bore: a diameter in mm, or an ISO 273 clearance hole by its thread and series.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Mm(f64),
    Iso { thread: &'static str, fit: Class },
}

impl Size {
    /// The diameter (mm).
    pub fn mm(&self) -> f64 {
        match self {
            Size::Mm(d) => *d,
            Size::Iso { thread, fit } => METRIC.iter().find(|t| t.name == *thread).map_or(0.0, |t| t.hole(*fit)),
        }
    }
    /// What a person reads: the diameter, and for a table row the standard by number, the row, and that it is recalled.
    pub fn words(&self) -> String {
        match self {
            Size::Mm(d) => format!("{} mm", f64_text(*d)),
            Size::Iso { thread, fit } => {
                format!("{} mm (ISO 273 {}, {thread}; recalled, not checked against the standard)", f64_text(self.mm()), fit.name())
            }
        }
    }
}

/// The hole's mouth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Head {
    Plain,
    /// `cbore=[D h]`: D wide, h deep from the face, a flat floor.
    Cbore { d: f64, h: f64 },
    /// `csink=[D deg]`: D wide at the face, `deg` the full cone angle in degrees.
    Csink { d: f64, deg: f64 },
}

/// The hole's own fields (the statement's id, body and face stand beside it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hole {
    pub at: [f64; 2],
    pub size: Size,
    /// None: `depth=thru`.
    pub depth: Option<f64>,
    /// `tip=`: the drill's point below a blind hole's full width, its full angle in degrees; None: a flat bottom.
    pub tip: Option<f64>,
    pub head: Head,
    /// SLOT (SR1754): `slot=[L deg]`: how long it is over all, and which way it lies; None: a round hole.
    pub slot: Option<[f64; 2]>,
}

/// `fit=`'s words: the clearance series (never the tap drill).
pub(crate) const FITS: [(&str, Class); 3] = [("fine", Class::Fine), ("medium", Class::Medium), ("coarse", Class::Coarse)];

/// The profile segments, in the order of their ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seg {
    Bore,
    Cbore,
    CboreFloor,
    Csink,
    Bottom,
    Point,
}

const SEGS: [(Seg, &str); 6] = [(Seg::Bore, "bore"), (Seg::Cbore, "cbore"), (Seg::CboreFloor, "cbore-floor"), (Seg::Csink, "csink"), (Seg::Bottom, "bottom"), (Seg::Point, "point")];

/// SLOT (SR1754): a slot's walls, in the order of their ids; its bottom and its mouth keep a hole's.
const SLOT: [&str; 7] = ["side1", "end1", "side2", "end2", "bottom", "cbore", "cbore-floor"];

/// A synthetic EntityId's base: above every statement index, below a sweep's walls (`sweep::BASE`) and the gone placeholders
/// (`replay::GONE`).
const BASE: u32 = 1 << 30;
/// The mouth and a through hole's far end: segments the body never keeps, with no word.
const UNNAMED: u32 = 7;

/// The EntityId of segment `k` (0..8) of the hole statement at index `at`.
fn raw_id(at: usize, k: u32) -> u32 {
    BASE + (at as u32) * 8 + k
}

/// The EntityId of `seg` of the hole statement at index `at`.
pub fn seg_id(at: usize, seg: Seg) -> u32 {
    raw_id(at, seg as u32)
}

/// The index of the statement that declares EntityId `i`: itself, the hole statement's for a segment's, or the later of the two
/// entities a sweep's wall is of (SR1629).
pub(crate) fn declared_at(i: u32) -> usize {
    if i >= crate::sweep::BASE {
        crate::sweep::declared_at(i)
    } else if i >= BASE {
        ((i - BASE) / 8) as usize
    } else {
        i as usize
    }
}

/// The segments a hole statement has, each with its word (`<id>.<segment>`) and EntityId.
pub(crate) fn words(id: &str, at: usize, h: &Hole) -> Vec<(String, u32)> {
    if h.slot.is_some() {
        let has = |w: &str| if w == "bottom" { h.depth.is_some() } else { !w.starts_with("cbore") || h.head != Head::Plain };
        return SLOT.iter().enumerate().filter(|(_, w)| has(w)).map(|(k, w)| (format!("{id}.{w}"), raw_id(at, k as u32))).collect();
    }
    let has = |s: Seg| match s {
        Seg::Bore => true,
        Seg::Cbore | Seg::CboreFloor => matches!(h.head, Head::Cbore { .. }),
        Seg::Csink => matches!(h.head, Head::Csink { .. }),
        Seg::Bottom => h.depth.is_some() && h.tip.is_none(),
        Seg::Point => h.depth.is_some() && h.tip.is_some(),
    };
    SEGS.iter().filter(|(s, _)| has(*s)).map(|(s, w)| (format!("{id}.{w}"), seg_id(at, *s))).collect()
}

/// Why a hole was not made.
#[derive(Clone, Debug, PartialEq)]
pub enum HoleFault {
    /// The face takes no hole: a bore's own wall, a cone, a sphere, a rounded edge.
    Curved { face: String, kind: SurfaceKind },
    /// A dimension that cannot be (said whole).
    Size(String),
    /// The mouth cuts nothing of the face it is on.
    OffFace { face: String },
    /// CUT-CROSS (SR1562): a countersink in a round face (a cone across a cylinder: no closed section).
    RoundSink { face: String },
    /// The boolean's refusal, or a result that is no one body.
    Cut { head: Head, pointed: bool, fault: Box<Fault> },
}

impl core::fmt::Display for HoleFault {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            HoleFault::Curved { face, kind: SurfaceKind::Cylinder } => {
                write!(f, "the face [{face}] is the inside wall of a hole; put the hole on the outside of a round face, or on a flat face")
            }
            HoleFault::Curved { face, kind } => write!(f, "the face [{face}] is a {}; put the hole on a flat face or on a round shaft's side", kind_word(*kind)),
            HoleFault::Size(s) => f.write_str(s),
            HoleFault::OffFace { face } => {
                write!(f, "the hole does not cut the face [{face}] it is on: it lies off it, or covers all of it; check at= and the diameter")
            }
            HoleFault::RoundSink { face } => {
                write!(f, "the face [{face}] is round, and a countersink in a round face is not built yet; use a counterbore, or a plain hole")
            }
            HoleFault::Cut { head, pointed, fault } => {
                let sink = matches!(head, Head::Csink { .. });
                match &**fault {
                    Fault::EmptyBody => f.write_str("the hole takes away the whole body"),
                    Fault::MultipleSolids { solids } => write!(f, "the hole cuts the body into {solids} pieces, and a body is one piece; move it or make it smaller"),
                    // CONE-CYL (SR1665): what the section of a cone with a round face says itself.
                    Fault::Brep(brep_core::Refusal::Unsupported(why))
                        if [brep_core::conecyl::THROUGH_TIP, brep_core::conecyl::BREAKS_OUT, brep_core::conecyl::ALONG_SIDE, brep_core::conecyl::TWO_SLOPES, brep_core::boolean::TAPER_NEAR,
                            // CUT-TORUS (SR1721): and what a cut across a rounding says.
                            brep_core::trim::WHOLE_TUBE, brep_core::trim::ON_AXIS, brep_core::boolean::RING_NEAR,
                            brep_core::spoke::OVER_TOP, brep_core::spoke::PAST_SIDE, brep_core::lean::GRAZES,
                            // CUT-BALL-FACE (SR1930): and across a ball.
                            brep_core::trim::ON_POLE, brep_core::trim::BY_POLE, brep_core::torcut::WIDEST, brep_core::boolean::BALL_NEAR, brep_core::surface::NEARLY_MIDDLE].contains(why) => f.write_str(why),
                    Fault::Brep(r @ (brep_core::Refusal::CrossesItself { .. } | brep_core::Refusal::PastSide { .. })) => f.write_str(&r.sentence().unwrap_or_default()),
                    _ if sink => write!(
                        f,
                        "the countersink runs into a rounded edge or another face in a way that is not built yet; keep it clear of it, or use a counterbore"
                    ),
                    // SR1603: a cone across a face up to its point is not built (CUT-CONE SR1627: brep_core `trim::ON_TIP`).
                    Fault::Brep(brep_core::Refusal::Unsupported(_)) if *pointed => f.write_str(
                        "the drill's point runs out through the side of the body or into another hole, which is not built yet; move the hole, drill through (depth=thru), or leave tip= out",
                    ),
                    // EQUAL-ROUNDS (SR1816): the two halves of a shaft with a hole of its own width through it.
                    Fault::Brep(brep_core::Refusal::Contact { what: "solids meet at a vertex", .. }) => f.write_str(
                        "what is left would hang together at points only, as where a hole is as wide as the shaft or the hole it crosses; make it narrower",
                    ),
                    Fault::Brep(brep_core::Refusal::Contact { what, .. }) => {
                        write!(f, "the hole only just touches another face of the body ({what}); move it or change its size a little")
                    }
                    // CUT-BALL-FACE (SR1930): beside the middle of a ball.
                    Fault::Brep(brep_core::Refusal::NotClosedForm { a: SurfaceKind::Cylinder, b: SurfaceKind::Sphere } | brep_core::Refusal::NotClosedForm { a: SurfaceKind::Sphere, b: SurfaceKind::Cylinder }) => {
                        f.write_str(brep_core::BESIDE_MIDDLE)
                    }
                    Fault::Brep(brep_core::Refusal::NotClosedForm { .. }) => {
                        write!(f, "the hole meets another round face in a way that is not built: breaking out through its side, or meeting a cone or a rounded edge; change its width or move it")
                    }
                    Fault::Brep(brep_core::Refusal::Unsupported(why)) if [brep_core::boolean::CROSS_NEAR, brep_core::boolean::SLOPE_NEAR, brep_core::cylcyl::THIN_WALL, brep_core::surface::NEARLY_EVEN].contains(why) => f.write_str(why),
                    Fault::Brep(r) => write!(f, "the hole could not be cut there: {}", r.words()),
                    _ => f.write_str("the hole could not be cut there; move it or change its size"),
                }
            }
        }
    }
}

fn kind_word(k: SurfaceKind) -> &'static str {
    match k {
        SurfaceKind::Plane => "plane",
        SurfaceKind::Cylinder => "cylinder",
        SurfaceKind::Cone => "cone",
        SurfaceKind::Sphere => "sphere",
        SurfaceKind::Torus => "rounded (torus) face",
    }
}

/// A hole placed on its body: what the hole statement cuts with, and a pattern of it cuts with again.
#[derive(Clone, Debug)]
pub(crate) struct Placed {
    /// The hole's sketch frame: the mouth's centre, y into the body, x in the face.
    frame: Frame,
    hole: Hole,
    /// The hole statement's index (its segments' ids).
    stmt: usize,
    /// The face's own source on the body before the hole.
    on: Source,
    face: String,
    /// SLOT (SR1754): the way the slot points, in the face.
    way: brep_core::Vec3,
    /// How far above the frame the cutter's mouth stands (mm): 0 on a flat face, [`LIFT`] on a round one.
    lift: f64,
}

/// CUT-CROSS (SR1562): the cutter's mouth above a round face's crown (mm): clear of it, so the mouth cuts nothing.
const LIFT: f64 = 1.0;

/// The placed sketch that opened body `on`: its extrude's or revolve's (a boolean's is its `a` body's); None for a mirrored
/// body, whose sketch lies elsewhere.
pub(crate) fn opening_sketch(doc: &crate::Doc, on: &str) -> Option<Frame> {
    let find = |id: &str| doc.stmts.iter().map(|s| s.plain()).find(|s| s.id() == Some(id));
    let mut body = on;
    loop {
        match find(body)? {
            Stmt::Boolean { a, .. } => body = a,
            Stmt::Extrude { sketch, .. } | Stmt::Revolve { sketch, .. } | Stmt::Sweep { sketch, .. } => {
                let Stmt::Sketch { o, z, x, .. } = find(sketch)? else { return None };
                let v = |a: &[f64; 3]| brep_core::Vec3::new(a[0], a[1], a[2]);
                return Frame::new(v(o), v(z), v(x)).ok();
            }
            _ => return None,
        }
    }
}

/// The frame `at` is read in on a flat face of frame `pf` (module doc, WHERE).
fn at_frame(sketch: Option<Frame>, pf: &Frame, tol: Tol) -> Frame {
    sketch.filter(|s| s.z.cross(pf.z).mag() <= tol.ang).unwrap_or(*pf)
}

/// The `at=` a point `p` of the flat face slot `f` of body `on` (its solid `b`) is written as (the face's hole tool); None
/// for a face that takes no hole.
pub fn at_of(doc: &crate::Doc, on: &str, b: &Brep, f: u32, p: brep_core::Vec3) -> Option<[f64; 2]> {
    let fc = b.faces.get(f as usize)?;
    if let (Surface::Cylinder { f: cf, .. }, false) = (&fc.surface, fc.reversed) {
        let (x, y, s) = cf.local(p);
        return Some([s, libm::atan2(y, x).to_degrees()]);
    }
    let Surface::Plane { f: pf } = &fc.surface else { return None };
    let (x, y, _) = at_frame(opening_sketch(doc, on), pf, doc.tol).local(p);
    Some([x, y])
}

/// MODEL-KEYS (SR1649): the x and y a hole of body `on` is laid out in, for a grid of it: those `at=` is read in on a face parallel to the
/// body's opening sketch, else the hole's own (`seam` its frame's x, `axis` its bore's, the wall's own surface carries both).
pub fn layout(doc: &crate::Doc, on: &str, seam: brep_core::Vec3, axis: brep_core::Vec3) -> [brep_core::Vec3; 2] {
    match opening_sketch(doc, on).filter(|s| s.z.cross(axis).mag() <= doc.tol.ang) {
        Some(s) => [s.x, s.y],
        None => [seam, seam.cross(axis)],
    }
}

/// MODEL-KEYS (SR1649): whether hole statement `s` stands on a round face of its body (`b`, the body as it is now).
pub fn on_round(doc: &crate::Doc, s: &Stmt, b: &Brep) -> bool {
    let Some((_, _, face, _)) = hole_of(s) else { return false };
    let ids = crate::replay::Ids::of(doc);
    let look = |x: &str| ids.index(x).map_or(crate::replay::Look::Gone, crate::replay::Look::Entity);
    let on = crate::replay::read_word(face, &look).ok().and_then(|(r, _)| b.resolve_face(&r).ok());
    on.is_some_and(|f| matches!(b.faces[f as usize].surface, Surface::Cylinder { .. }))
}

/// The hole statement at index `stmt` placed on face slot `f` of `body` (`face` the word as written, for sentences;
/// `sketch` the body's [`opening_sketch`]): the face must be flat, or the outside of a cylinder, and the dimensions make a hole.
pub(crate) fn place(body: &Brep, f: u32, face: &str, sketch: Option<Frame>, hole: &Hole, stmt: usize, tol: Tol) -> Result<Placed, Fault> {
    let bad = |w: HoleFault| Fault::Hole(w);
    let fc = &body.faces[f as usize];
    if let (Surface::Cylinder { f: cf, r }, false) = (&fc.surface, fc.reversed) {
        if let Head::Csink { .. } = hole.head {
            return Err(bad(HoleFault::RoundSink { face: face.to_string() }));
        }
        sizes(hole, tol).map_err(|s| bad(HoleFault::Size(s)))?;
        round_depth(hole, *r, tol).map_err(|s| bad(HoleFault::Size(s)))?;
        if let Some([_, deg]) = hole.slot.filter(|s| s[1] != 0.0) {
            return Err(bad(HoleFault::Size(format!("the slot lies at {} degrees; on a round face a slot lies along the shaft: write 0 there", f64_text(deg)))));
        }
        let a = hole.at[1].to_radians();
        let out = cf.x * libm::cos(a) + cf.y * libm::sin(a);
        // As on a flat face: y into the body, x in the face (along the axis).
        let frame = Frame::new(cf.o + cf.z * hole.at[0] + out * *r, cf.z.cross(-out), cf.z).map_err(Fault::Brep)?;
        return Ok(Placed { frame, hole: *hole, stmt, on: fc.src.clone(), face: face.to_string(), way: cf.z, lift: LIFT });
    }
    let Surface::Plane { f: pf } = &fc.surface else {
        return Err(bad(HoleFault::Curved { face: face.to_string(), kind: fc.surface.kind() }));
    };
    let into = if fc.reversed { pf.z } else { -pf.z };
    let of = at_frame(sketch, pf, tol);
    let at = of.at(hole.at[0], hole.at[1], 0.0);
    let mouth = at - pf.z * (at - pf.o).dot(pf.z);
    // y runs into the body, so z = x cross y.
    let frame = Frame::new(mouth, of.x.cross(into), of.x).map_err(Fault::Brep)?;
    let turn = hole.slot.map_or(0.0, |s| s[1].to_radians());
    let way = of.x * libm::cos(turn) + of.y * libm::sin(turn);
    sizes(hole, tol).map_err(|s| bad(HoleFault::Size(s)))?;
    Ok(Placed { frame, hole: *hole, stmt, on: fc.src.clone(), face: face.to_string(), way, lift: 0.0 })
}

/// The drill points taken (degrees, the full angle): sharper than a spot drill or flatter than any drill is a slip.
pub const TIP: (f64, f64) = (60.0, 170.0);

/// The countersink's depth: (R - r) / tan(deg / 2).
fn sink_depth(r: f64, big: f64, deg: f64) -> f64 {
    (big - r) / libm::tan(deg.to_radians() / 2.0)
}

/// CUT-CROSS (SR1562): on a round face of radius `r` a flat floor (a counterbore's, a blind hole's) must lie below where the
/// face has fallen away at the floor's edge, r - sqrt(r^2 - w^2) for a floor of radius w; else it is no floor all round.
fn round_depth(h: &Hole, r: f64, tol: Tol) -> Result<(), String> {
    let deep = |what: &str, w: f64, z: f64| {
        if w >= r {
            return Err(format!("the {what} is {} mm wide and the round face {} mm; make it narrower", f64_text(2.0 * w), f64_text(2.0 * r)));
        }
        let fall = r - libm::sqrt((r - w) * (r + w));
        if z > fall + tol.lin {
            return Ok(());
        }
        let up = libm::ceil(fall * 100.0) / 100.0;
        Err(format!("the {what} is {} mm deep, and across its {} mm the round face falls away {} mm; make it deeper", f64_text(z), f64_text(2.0 * w), f64_text(up)))
    };
    if let Head::Cbore { d, h: k } = h.head {
        deep("counterbore", d / 2.0, k)?;
    }
    match h.depth {
        Some(z) => deep("hole", h.size.mm() / 2.0, z),
        None => Ok(()),
    }
}

/// Whether the dimensions make a hole; else the sentence.
fn sizes(h: &Hole, tol: Tol) -> Result<(), String> {
    let d = h.size.mm();
    let mm = f64_text;
    let pos = |x: f64| x.is_finite() && x > tol.lin;
    if !pos(d) {
        return Err(format!("the hole's diameter is {} mm; it must be more than nothing", mm(d)));
    }
    if let Some(z) = h.depth {
        if !pos(z) {
            return Err(format!("the hole's depth is {} mm; it must be more than nothing (or depth=thru)", mm(z)));
        }
    }
    if let Some(t) = h.tip {
        if !(TIP.0..=TIP.1).contains(&t) {
            return Err(format!("the drill's point is {} degrees; it must be between {} and {} (118 is usual, 135 for hard metal; leave tip= out for a flat bottom)", mm(t), TIP.0, TIP.1));
        }
    }
    if let Some([l, deg]) = h.slot {
        if !l.is_finite() || !deg.is_finite() || !(l > d + 2.0 * tol.lin) {
            return Err(format!("the slot is {} mm long over all and {} mm wide; it must be longer than it is wide (for a round hole leave slot= out)", mm(l), mm(d)));
        }
    }
    let deep = |head: &str, k: f64| match h.depth {
        Some(z) if !(k < z - tol.lin) => Err(format!("the {head} is {} mm deep and the hole only {} mm; make the hole deeper", mm(libm::round(k * 1e4) / 1e4), mm(z))),
        _ => Ok(()),
    };
    match h.head {
        Head::Plain => Ok(()),
        Head::Cbore { d: big, h: k } => {
            if !(big > d + 2.0 * tol.lin) || !big.is_finite() {
                return Err(format!("the counterbore is {} mm wide and the hole {} mm; it must be wider than the hole", mm(big), mm(d)));
            }
            if !pos(k) {
                return Err(format!("the counterbore is {} mm deep; it must be more than nothing", mm(k)));
            }
            deep("counterbore", k)
        }
        Head::Csink { d: big, deg } => {
            if !(big > d + 2.0 * tol.lin) || !big.is_finite() {
                return Err(format!("the countersink is {} mm wide and the hole {} mm; it must be wider than the hole", mm(big), mm(d)));
            }
            if !(deg > 0.0 && deg < 180.0) {
                return Err(format!("the countersink's angle is {} degrees; it must be between 0 and 180 (90 is usual)", mm(deg)));
            }
            deep("countersink", sink_depth(d / 2.0, big / 2.0, deg))
        }
    }
}

impl Placed {
    /// MAKE-FOLLOW (SR1957): how it stands: its mouth's middle, the way into the body, the way a slot points, and the hole itself.
    pub(crate) fn stands(&self) -> (brep_core::Vec3, brep_core::Vec3, brep_core::Vec3, &Hole) {
        (self.frame.o, self.frame.y, self.way, &self.hole)
    }

    /// The cutter: the stepped profile revolved a full turn about the hole's axis. A through hole's length clears every
    /// point of `body` seen from the mouth in any direction, `reach` mm of travel added (a pattern moves the cutter).
    pub(crate) fn cutter(&self, body: &Brep, reach: f64, tol: Tol) -> Result<Brep, Fault> {
        const CHORD: f64 = 1.0;
        let h = &self.hole;
        let r = h.size.mm() / 2.0;
        let (len, end) = match h.depth {
            Some(z) => (z, seg_id(self.stmt, Seg::Bottom)),
            None => {
                let t = brep_core::tessellate(body, CHORD, tol).map_err(Fault::Brep)?;
                let far = t.mesh.positions.iter().map(|p| (*p - self.frame.o).mag()).fold(0.0, f64::max);
                (2.0 * (far + CHORD) + libm::fabs(reach) + 1.0 + self.mouth_depth(), raw_id(self.stmt, UNNAMED))
            }
        };
        if let Some([over_all, _]) = h.slot {
            return self.drawn_out(over_all, len, tol).map_err(Fault::Brep);
        }
        let s = |g: Seg| seg_id(self.stmt, g);
        let mouth = raw_id(self.stmt, UNNAMED);
        // (the segment's end, its id), from the axis at the mouth outward, down, and back to the axis.
        let mut p: Vec<((f64, f64), u32)> = Vec::new();
        match h.head {
            Head::Plain => p.push(((r, 0.0), mouth)),
            Head::Cbore { d, h: k } => p.extend([((d / 2.0, 0.0), mouth), ((d / 2.0, k), s(Seg::Cbore)), ((r, k), s(Seg::CboreFloor))]),
            Head::Csink { d, deg } => p.extend([((d / 2.0, 0.0), mouth), ((r, sink_depth(r, d / 2.0, deg)), s(Seg::Csink))]),
        }
        p.push(((r, len), s(Seg::Bore)));
        p.push(match (h.depth, h.tip) {
            (Some(_), Some(t)) => ((0.0, len + sink_depth(0.0, r, t)), s(Seg::Point)),
            _ => ((0.0, len), end),
        });
        p.push(((0.0, 0.0), mouth));
        // The mouth's own points (depth 0) stand `lift` above the crown; every depth is still from the crown.
        for ((_, y), _) in &mut p {
            if *y == 0.0 {
                *y = -self.lift;
            }
        }
        let mut from = Vec2::new(0.0, -self.lift);
        let mut area = 0.0;
        let mut edges = Vec::new();
        for ((x, y), id) in p {
            let to = Vec2::new(x, y);
            area += (from.x * to.y - to.x * from.y) / 2.0;
            edges.push(Edge::Line { from, to, src: EntityId(id) });
            from = to;
        }
        let prof = Profile { outer: Loop { edges, area }, holes: Vec::new() };
        brep_core::revolve(&prof, &self.frame, Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), core::f64::consts::TAU, tol).map_err(Fault::Brep)
    }

    /// SLOT (SR1754): the cutter of a slot `long` mm over all, `len` deep: a prism between two half rounds, and the counterbore's round it.
    fn drawn_out(&self, long: f64, len: f64, tol: Tol) -> Result<Brep, brep_core::Refusal> {
        let r = self.hole.size.mm() / 2.0;
        let half = long / 2.0 - r;
        let down = Frame::new(self.frame.o, self.frame.y, self.way)?;
        // The outline of radius `w` round the slot's middle line, extruded from `lift` above the face to `z`; its walls' ids, its floor's.
        let prism = |w: f64, z: f64, ids: [u32; 4], floor: u32| -> Result<Brep, brep_core::Refusal> {
            let at = |x: f64, y: f64| Vec2::new(x, y);
            let line = |a: Vec2, b: Vec2, k: u32| Edge::Line { from: a, to: b, src: EntityId(raw_id(self.stmt, k)) };
            let end = |x: f64, start: f64, k: u32| Edge::Arc { arc: brep_core::Arc2 { centre: at(x, 0.0), radius: w, start, sweep: PI }, src: EntityId(raw_id(self.stmt, k)) };
            let edges = alloc::vec![line(at(-half, -w), at(half, -w), ids[0]), end(half, -PI / 2.0, ids[1]), line(at(half, w), at(-half, w), ids[2]), end(-half, PI / 2.0, ids[3])];
            let outer = Loop { edges, area: 4.0 * half * w + PI * w * w };
            let top = Frame { o: down.o - down.z * self.lift, ..down };
            let mut b = brep_core::extrude(&Profile { outer, holes: Vec::new() }, &top, top.z, z + self.lift, tol)?;
            for f in &mut b.faces {
                if let Source::Name(n) = &f.src {
                    let k = if n.role == brep_core::Role::CapEnd { floor } else { UNNAMED };
                    f.src = Source::Swept { op: brep_core::OpKind::Extrude, entity: EntityId(raw_id(self.stmt, k)) };
                }
            }
            Ok(b)
        };
        let bore = prism(r, len, [0, 1, 2, 3], if self.hole.depth.is_some() { 4 } else { UNNAMED })?;
        let Head::Cbore { d, h } = self.hole.head else { return Ok(bore) };
        let mut both = brep_core::union(&bore, &prism(d / 2.0, h, [5; 4], 6)?, tol)?;
        // One tool, each face by its own word.
        for f in &mut both.faces {
            while let Source::Operand { of, .. } = &f.src {
                f.src = (**of).clone();
            }
            f.also.clear();
        }
        Ok(both)
    }

    fn mouth_depth(&self) -> f64 {
        match self.hole.head {
            Head::Plain => 0.0,
            Head::Cbore { h, .. } => h,
            Head::Csink { d, deg } => sink_depth(self.hole.size.mm() / 2.0, d / 2.0, deg),
        }
    }

    /// The boolean's refusal as the hole's.
    pub(crate) fn cut_fault(&self, fault: Fault) -> Fault {
        Fault::Hole(HoleFault::Cut { head: self.hole.head, pointed: self.hole.tip.is_some(), fault: Box::new(fault) })
    }

    /// Whether the cut body `res` shows the hole's mouth in the face it is on: a face of the hole beside that face.
    pub(crate) fn opened(&self, res: &Brep) -> Result<(), Fault> {
        let on = brep_core::strip0(&self.on);
        let is_on = |s: &Source| brep_core::strip0(s) == on;
        let mine = |s: &Source| matches!(s, Source::Operand { k: 1, of } if matches!(&**of, Source::Swept { entity, .. } if entity.0 >= BASE && declared_at(entity.0) == self.stmt));
        let face_of = |ce: &brep_core::CoEdge| &res.faces[res.loops[ce.loop_ as usize].face as usize];
        let beside = res.coedges.iter().filter(|c| mine(&face_of(c).src)).any(|c| {
            res.coedges.iter().any(|o| {
                let g = face_of(o);
                o.edge == c.edge && (is_on(&g.src) || g.also.iter().any(is_on))
            })
        });
        if beside { Ok(()) } else { Err(Fault::Hole(HoleFault::OffFace { face: self.face.clone() })) }
    }
}

/// The hole of a statement (through any `Driven`): its id, body, face word and fields.
pub fn hole_of(s: &Stmt) -> Option<(&str, &str, &str, &Hole)> {
    match s.plain() {
        Stmt::Hole { id, on, face, hole } => Some((id, on, face, hole)),
        _ => None,
    }
}

/// The hole in the words a face shows beside its row: "6.6 mm (ISO 273 medium, M6; recalled, ..) through, counterbore 11 x 6.5 mm".
pub fn hole_words(h: &Hole) -> String {
    let depth = match h.depth {
        None => String::from("through"),
        Some(z) => match h.tip {
            None => format!("{} mm deep", f64_text(z)),
            Some(t) => format!("{} mm deep and a {} degree point below that", f64_text(z), f64_text(t)),
        },
    };
    let head = match h.head {
        Head::Plain => String::new(),
        Head::Cbore { d, h } => format!(", counterbore {} mm wide, {} mm deep", f64_text(d), f64_text(h)),
        Head::Csink { d, deg } => format!(", countersink {} mm wide, {} degrees", f64_text(d), f64_text(deg)),
    };
    let slot = h.slot.map_or(String::new(), |[l, deg]| format!(" wide, a slot {} mm long over all at {} degrees,", f64_text(l), f64_text(deg)));
    format!("{}{slot} {depth}{head}", h.size.words())
}

/// Every hole's cutter kept as it is replayed, by the hole statement's id: a pattern of it cuts with it again.
pub(crate) type Holes = alloc::collections::BTreeMap<String, Placed>;

/// How far a pattern carries the cutter (mm), added to a through hole's length.
pub(crate) fn travel(kind: &crate::PatternKind, count: u32) -> f64 {
    match kind {
        crate::PatternKind::Linear { spacing, rows, .. } => libm::fabs(*spacing) * count as f64 + rows.map_or(0.0, |r| libm::fabs(r.spacing) * r.count as f64),
        crate::PatternKind::Circular { .. } => 0.0,
    }
}
