//! The constraint and Op statements of the reader, moved whole from lex.rs (VUGCUT SR1560, a pure move under the file cap).

use super::*;

/// A constraint verb's keys, or None when `verb` is no constraint.
pub(super) const CONS_VERBS: [&str; 19] = [
    "coincident",
    "on_line",
    "on_circle",
    "horizontal",
    "vertical",
    "parallel",
    "perpendicular",
    "tangent_line_circle",
    "tangent_circles",
    "equal_length",
    "equal_radius",
    "distance",
    "distance_point_line",
    "angle",
    "radius",
    "diameter",
    "fix",
    "midpoint",
    "symmetric",
];

pub(super) fn constraint(verb: &str, f: &mut Fields, st: &State) -> Result<Option<(String, Cons)>, Refusal> {
    if !CONS_VERBS.contains(&verb) {
        return Ok(None);
    }
    let sk = f.target(st, "sketch", Kind::Sketch)?;
    let s = sk.as_str();
    let c = match verb {
        "coincident" => Cons::Coincident(f.pref(st, "a", s)?, f.pref(st, "b", s)?),
        "on_line" => Cons::PointOnLine(f.pref(st, "p", s)?, f.entity(st, "line", s)?),
        "on_circle" => Cons::PointOnCircle(f.pref(st, "p", s)?, f.entity(st, "circle", s)?),
        "horizontal" => Cons::Horizontal(f.entity(st, "line", s)?),
        "vertical" => Cons::Vertical(f.entity(st, "line", s)?),
        "parallel" => Cons::Parallel(f.entity(st, "a", s)?, f.entity(st, "b", s)?),
        "perpendicular" => Cons::Perpendicular(f.entity(st, "a", s)?, f.entity(st, "b", s)?),
        "tangent_line_circle" => Cons::TangentLineCircle(f.entity(st, "line", s)?, f.entity(st, "circle", s)?),
        "tangent_circles" => Cons::TangentCircles(f.entity(st, "a", s)?, f.entity(st, "b", s)?),
        "equal_length" => Cons::EqualLength(f.entity(st, "a", s)?, f.entity(st, "b", s)?),
        "equal_radius" => Cons::EqualRadius(f.entity(st, "a", s)?, f.entity(st, "b", s)?),
        "distance" => Cons::Distance(f.pref(st, "a", s)?, f.pref(st, "b", s)?, f.f64("d")?),
        "distance_point_line" => Cons::DistancePointLine(f.pref(st, "p", s)?, f.entity(st, "line", s)?, f.f64("d")?),
        "angle" => Cons::Angle(f.entity(st, "a", s)?, f.entity(st, "b", s)?, f.f64("angle")?),
        "radius" => Cons::Radius(f.entity(st, "circle", s)?, f.f64("r")?),
        "diameter" => Cons::Diameter(f.entity(st, "circle", s)?, f.f64("d")?),
        "fix" => Cons::Fix(f.pref(st, "p", s)?, f.nums::<2>("at")?),
        "midpoint" => Cons::Midpoint(f.pref(st, "p", s)?, f.entity(st, "line", s)?),
        _ => Cons::Symmetric(f.pref(st, "a", s)?, f.pref(st, "b", s)?, f.entity(st, "line", s)?),
    };
    Ok(Some((sk, c)))
}

/// One Op by its verb (the compose site for VUGMAKEPOCKET / VUGMAKESLICE: a new field is a new key).
/// MAKE-FOLLOW (SR1957): an operation none of whose figures of the feature are typed is the short form.
pub(super) fn op_stmt(verb: &str, f: &mut Fields) -> Result<Read, Refusal> {
    let typed = |ks: &[&str]| f.items.iter().any(|it| ks.contains(&it.key.as_str()));
    let short = match verb {
        "drill" => !typed(&["points", "top", "depth"]),
        "contour" => !typed(&["profile", "top", "depth", "side"]),
        "pocket" => !typed(&["outline", "islands", "top", "depth"]),
        "slice" => !typed(&["triangles"]), // MAKE-PRINT (SR1961)
        "countersink" | "counterbore" | "bevel" => true, // MAKE-SINK-BEVEL (SR1965)
        "bore" | "part_off" | "cut_thread" => true, // MAKE-THREAD-CUT (SR1968), MAKE-TURN-INSIDE (SR1966), MAKE-PART-OFF (SR1967)
        "turn" => true, // MAKE-TURN (SR1959): it has no typed form
        _ => false,
    };
    Ok(if short { Read::Short(from_op(verb, f)?) } else { Read::Typed(typed_op(verb, f)?) })
}

/// An operation as read: with its figures, or without those its feature has.
pub(super) enum Read {
    Typed(Op),
    Short(crate::follow::FromOp),
}

impl Read {
    pub(super) fn stmt(self, id: String, on: String) -> Stmt {
        match self {
            Read::Typed(op) => Stmt::Op { id, on, op },
            Read::Short(op) => Stmt::From { id, on, op },
        }
    }
}

fn from_op(verb: &str, f: &mut Fields) -> Result<crate::follow::FromOp, Refusal> {
    use crate::follow::FromOp;
    if verb == "turn" {
        let line = f.line;
        let far = |f: &mut Fields, k: &'static str| f.opt(k).map(|v| num(&v, k, line)).transpose();
        return Ok(FromOp::Turn {
            step: f.f64("step")?,
            leave: f.f64("leave")?,
            chord: f.f64("chord")?,
            from: far(f, "from")?,
            to: far(f, "to")?,
            flip: f.opt("flip").map(|v| pick(&v, "flip", line, &YESNO)).transpose()?.unwrap_or(false),
            tool: f.u32("tool")?,
            feed: f.f64("feed")?,
            finish: f.f64("finish")?,
            rpm: f.f64("rpm")?,
        });
    }
    // MAKE-THREAD-CUT (SR1968)
    if verb == "cut_thread" {
        let line = f.line;
        let (lead, out) = (f.f64("in")?, f.f64("out")?);
        let flip = f.opt("flip").map(|v| pick(&v, "flip", line, &YESNO)).transpose()?.unwrap_or(false);
        return Ok(FromOp::CutThread { lead, out, flip, tool: f.u32("tool")?, rpm: f.f64("rpm")? });
    }
    // MAKE-TURN-INSIDE (SR1966)
    if verb == "bore" || verb == "part_off" || (verb == "drill" && f.items.iter().any(|it| it.key == "to")) {
        let line = f.line;
        let flip = |f: &mut Fields| f.opt("flip").map(|v| pick(&v, "flip", line, &YESNO)).transpose().map(|v| v.unwrap_or(false));
        if verb == "drill" {
            return Ok(FromOp::Centre { to: f.f64("to")?, peck: f.f64("peck")?, flip: flip(f)?, tool: f.u32("tool")?, feed: f.f64("feed")?, rpm: f.f64("rpm")? });
        }
        if verb == "part_off" {
            let one = |f: &mut Fields, k: &'static str| f.opt(k).map(|v| num(&v, k, line)).transpose();
            return Ok(FromOp::PartOff { stub: one(f, "stub")?, past: one(f, "past")?, flip: flip(f)?, tool: f.u32("tool")?, feed: f.f64("feed")?, rpm: f.f64("rpm")? });
        }
        return Ok(FromOp::Bore {
            step: f.f64("step")?,
            leave: f.f64("leave")?,
            chord: f.f64("chord")?,
            to: f.opt("to").map(|v| num(&v, "to", line)).transpose()?,
            flip: flip(f)?,
            tool: f.u32("tool")?,
            feed: f.f64("feed")?,
            finish: f.f64("finish")?,
            rpm: f.f64("rpm")?,
        });
    }
    if verb == "slice" {
        let line = f.line;
        let far = |f: &mut Fields, k: &'static str, or: f64| f.opt(k).map(|v| num(&v, k, line)).transpose().map(|v| v.unwrap_or(or));
        let params = slice_params(f)?;
        let chord = f.f64("chord")?;
        let (overhang, air) = (far(f, "overhang", crate::follow::OVERHANG)?, far(f, "air", crate::follow::AIR)?);
        let up = f.opt("up").map(|v| nums::<3>(&v, "up", line)).transpose()?.unwrap_or([0.0, 0.0, 1.0]);
        return Ok(FromOp::Slice { chord, up, print: make_core::print::Print { params, overhang, air } });
    }
    // MAKE-SINK-BEVEL (SR1965)
    if matches!(verb, "countersink" | "counterbore" | "bevel") {
        let tool = f.u32("tool")?;
        let feeds = Feeds { feed: f.f64("feed")?, plunge: f.f64("plunge")?, rpm: f.f64("rpm")? };
        return Ok(if verb == "bevel" { FromOp::Bevel { tool, feeds } } else { FromOp::Sink { bore: verb == "counterbore", tool, feeds } });
    }
    let peck = if verb == "drill" { f.f64("peck")? } else { 0.0 };
    let stepover = if verb == "pocket" { f.f64("stepover")? } else { 0.0 };
    let chord = if verb == "drill" { 0.0 } else { f.f64("chord")? };
    let climb = verb == "pocket" && f.pick("climb", &YESNO)?;
    let tool = f.u32("tool")?;
    let feeds = Feeds { feed: f.f64("feed")?, plunge: f.f64("plunge")?, rpm: f.f64("rpm")? };
    Ok(match verb {
        "drill" => FromOp::Drill { peck, tool, feeds },
        "pocket" => FromOp::Pocket { stepover, chord, climb, tool, feeds },
        _ => FromOp::Contour { chord, tool, feeds },
    })
}

fn typed_op(verb: &str, f: &mut Fields) -> Result<Op, Refusal> {
    let line = f.line;
    Ok(match verb {
        "drill" => Op::Drill {
            points: f.pts("points")?,
            top: f.f64("top")?,
            depth: f.f64("depth")?,
            peck: f.f64("peck")?,
            tool: f.u32("tool")?,
            feeds: Feeds { feed: f.f64("feed")?, plunge: f.f64("plunge")?, rpm: f.f64("rpm")? },
        },
        "contour" => Op::Contour {
            profile: f.pts("profile")?,
            top: f.f64("top")?,
            depth: f.f64("depth")?,
            side: f.pick("side", &SIDES)?,
            tool: f.u32("tool")?,
            feeds: Feeds { feed: f.f64("feed")?, plunge: f.f64("plunge")?, rpm: f.f64("rpm")? },
        },
        // The fold composed these onto VUGMAKEPOCKET (SR479) and VUGMAKESLICE (SR483): the pocket and face took top /
        // chord / climb / feeds and the face became a rectangle with a direction; `slice` is the new FDM Op.
        "pocket" => Op::Pocket2_5D {
            outline: f.pts("outline")?,
            islands: f.polys("islands")?,
            top: f.f64("top")?,
            depth: f.f64("depth")?,
            stepover: f.f64("stepover")?,
            chord: f.f64("chord")?,
            climb: f.pick("climb", &YESNO)?,
            tool: f.u32("tool")?,
            feeds: Feeds { feed: f.f64("feed")?, plunge: f.f64("plunge")?, rpm: f.f64("rpm")? },
        },
        "face" => Op::Face {
            lo: f.vec2("lo")?,
            hi: f.vec2("hi")?,
            top: f.f64("top")?,
            depth: f.f64("depth")?,
            stepover: f.f64("stepover")?,
            along: f.pick("along", &FACE_DIRS)?,
            tool: f.u32("tool")?,
            feeds: Feeds { feed: f.f64("feed")?, plunge: f.f64("plunge")?, rpm: f.f64("rpm")? },
        },
        "slice" => {
            let tv = f.req("triangles")?;
            let mut triangles = Vec::new();
            for t in list(&tv, "triangles", line)? {
                let parts = list(t, "triangles", line)?;
                if parts.len() != 3 {
                    return Err(bad(t, "triangles", line));
                }
                triangles.push([
                    vec3(&parts[0], "triangles", line)?,
                    vec3(&parts[1], "triangles", line)?,
                    vec3(&parts[2], "triangles", line)?,
                ]);
            }
            let params = slice_params(f)?;
            Op::Slice { triangles, params }
        }
        "print_layers" => {
            let sv = f.req("slices")?;
            let mut slices = Vec::new();
            for s in list(&sv, "slices", line)? {
                let parts = list(s, "slices", line)?;
                if parts.len() != 2 {
                    return Err(bad(s, "slices", line));
                }
                slices.push((num(&parts[0], "slices", line)?, polys(&parts[1], "slices", line)?));
            }
            Op::PrintLayers { slices, tool: f.u32("tool")? }
        }
        "rest" => Op::Rest {
            outline: f.pts("outline")?,
            islands: f.polys("islands")?,
            top: f.f64("top")?,
            depth: f.f64("depth")?,
            after: f.u32("after")?,
            stepover: f.f64("stepover")?,
            climb: f.pick("climb", &YESNO)?,
            tool: f.u32("tool")?,
            feeds: Feeds { feed: f.f64("feed")?, plunge: f.f64("plunge")?, rpm: f.f64("rpm")? },
        }, // VUGMAKEREST (SR517)
        _ => Op::LaserCut { polylines: f.polys("polylines")?, passes: f.u32("passes")? },
    })
}

/// VUG-HOLE-FEATURE (SR1560): a hole's own keys: `at=`, `d=` or `std=` with `fit=`, `depth=`, `tip=`, at most one of `cbore=` and
/// `csink=`. The numbers are judged at replay (a param may drive them).
pub(super) fn hole_fields(f: &mut Fields) -> Result<crate::hole::Hole, Refusal> {
    use crate::hole::{FITS, Head, Hole, Size};
    let (line, vcol) = (f.line, f.vcol);
    let keys = |s| Refusal { line, col: vcol, what: What::HoleKeys(s) };
    let at = f.nums::<2>("at")?;
    let size = match (f.opt("d"), f.opt("std")) {
        (Some(d), None) => Size::Mm(num(&d, "d", line)?),
        (None, Some(v)) => {
            let Val::Word(w) = &v.val else { return Err(bad(&v, "std", line)) };
            let t = crate::METRIC.iter().find(|t| t.name == w).ok_or_else(|| Refusal { line, col: v.col, what: What::UnknownStd(w.clone()) })?;
            Size::Iso { thread: t.name, fit: f.pick("fit", &FITS)? }
        }
        _ => return Err(keys("a hole takes its diameter as d=<mm>, or as std=<M size> with fit=fine, medium or coarse: exactly one of the two")),
    };
    let dv = f.req("depth")?;
    let depth = match &dv.val {
        Val::Word(w) if w == "thru" => None,
        _ => Some(num(&dv, "depth", line)?),
    };
    let head = match (f.opt("cbore"), f.opt("csink")) {
        (None, None) => Head::Plain,
        (Some(v), None) => {
            let [d, h] = nums::<2>(&v, "cbore", line)?;
            Head::Cbore { d, h }
        }
        (None, Some(v)) => {
            let [d, deg] = nums::<2>(&v, "csink", line)?;
            Head::Csink { d, deg }
        }
        _ => return Err(keys("a hole takes a counterbore or a countersink, not both")),
    };
    // HOLE-DRILL-POINT (SR1603).
    let tip = match f.opt("tip") {
        None => None,
        Some(_) if depth.is_none() => return Err(keys("a drill's point is the end of a blind hole: give depth=<mm>, or leave tip= out")),
        Some(v) => Some(num(&v, "tip", line)?),
    };
    // SLOT (SR1754).
    let slot = f.opt("slot").map(|v| nums::<2>(&v, "slot", line)).transpose()?;
    if slot.is_some() && tip.is_some() {
        return Err(keys("a drill's point is a round hole's; a slot's floor is flat: leave tip= out"));
    }
    if slot.is_some() && matches!(head, Head::Csink { .. }) {
        return Err(keys("a countersink round a slot is not built; use a counterbore (cbore=[width depth]), or chamfer the slot's edge"));
    }
    Ok(Hole { at, size, depth, tip, head, slot })
}

/// THREAD-CALLOUT (SR1671): a thread's own keys: `std=`, `pitch=`, `length=` with `at=`, `class=`. The numbers are judged at replay.
pub(super) fn thread_fields(f: &mut Fields) -> Result<crate::thread::Callout, Refusal> {
    let line = f.line;
    let keys = |col, s| Refusal { line, col, what: What::ThreadKeys(s) };
    let v = f.req("std")?;
    let Val::Word(w) = &v.val else { return Err(bad(&v, "std", line)) };
    let std = crate::METRIC.iter().find(|t| t.name == w).ok_or(keys(v.col, "no such size in the table (ISO 262 coarse, M1.6 to M30); a fine thread is its size with pitch=<mm>"))?.name;
    let pitch = f.opt("pitch").map(|v| num(&v, "pitch", line)).transpose()?;
    let length = match (f.opt("length"), f.opt("at")) {
        (None, None) => None,
        (Some(l), Some(a)) => Some((num(&l, "length", line)?, nums::<3>(&a, "at", line)?)),
        (Some(v), None) | (None, Some(v)) => {
            return Err(keys(v.col, "a thread shorter than its face takes both length=<mm> and at=[x y z], a point at the end it starts from; leave both out for the whole face"));
        }
    };
    let class = match f.opt("class") {
        None => None,
        Some(v) => match &v.val {
            Val::Word(w) if crate::thread::class_reads(w) => Some(w.clone()),
            _ => return Err(keys(v.col, "class= is a tolerance class, such as 6g for a shaft or 6H for a hole")),
        },
    };
    Ok(crate::thread::Callout { std, pitch, length, class })
}

/// MAKE-VERIFY (SR1955): `setup [under=<mm>]`, one a document.
pub(super) fn setup_stmt(f: &mut Fields, st: &mut State, col: u32) -> Result<Stmt, Refusal> {
    let line = f.line;
    if st.side {
        return Err(Refusal { line, col, what: What::SideKeys("a side says what is free under it on its own line, with under=; put the setup line before the first side") });
    }
    if core::mem::replace(&mut st.setup, true) {
        return Err(Refusal { line, col, what: What::SecondSetup });
    }
    let mut length = |k: &'static str| match f.opt(k) {
        None => Ok(0.0),
        Some(v) => match num(&v, k, line)? {
            u if u >= 0.0 => Ok(u),
            _ => Err(bad(&v, k, line)),
        },
    };
    let (under, chuck) = (length("under")?, length("chuck")?);
    Ok(Stmt::Setup(make_core::Setup { under, chuck, ..make_core::Setup::default() }))
}

/// MAKE-TURN (SR1959): `tool number= kind=turning re=<nose radius> lead=<deg> back=<deg> lf= apmx=`: a lathe's tool, its two edges' angles in
/// degrees (`make_core::lathe`).
fn turning_tool(f: &mut Fields, number: u32) -> Result<Stmt, Refusal> {
    let (re, lead, back) = (f.f64("re")?, f.f64("lead")?, f.f64("back")?);
    let (lf, apmx) = (f.f64("lf")?, f.f64("apmx")?);
    Ok(Stmt::Tool(Tool { number, kind: make_core::ToolKind::Turning, dc: 2.0 * re, lf, apmx, nof: 1, sig: lead, ramp_deg: Some(back), centre_cutting: None }))
}

/// `tool number= kind= ..`: a turning tool in its own words, any other by ISO 13399's.
pub(super) fn tool_stmt(f: &mut Fields) -> Result<Stmt, Refusal> {
    let line = f.line;
    let number = f.u32("number")?;
    let kind = f.pick("kind", &TOOL_KINDS)?;
    if kind == make_core::ToolKind::Turning {
        turning_tool(f, number) // MAKE-TURN (SR1959)
    } else if kind == make_core::ToolKind::Threading {
        // MAKE-THREAD-CUT (SR1968): `kind=threading angle=<its point's, degrees> width=<its widest> apmx=<the deepest pass>`.
        let (sig, dc, apmx) = (f.f64("angle")?, f.f64("width")?, f.f64("apmx")?);
        Ok(Stmt::Tool(Tool { number, kind, dc, lf: dc, apmx, nof: 1, sig, ramp_deg: None, centre_cutting: None }))
    } else if kind == make_core::ToolKind::Parting {
        // MAKE-PART-OFF (SR1967): `kind=parting width=<the blade's> lf=<how deep it reaches>`.
        let (dc, lf) = (f.f64("width")?, f.f64("lf")?);
        Ok(Stmt::Tool(Tool { number, kind, dc, lf, apmx: lf, nof: 1, sig: 0.0, ramp_deg: None, centre_cutting: None }))
    } else if kind == make_core::ToolKind::Boring {
        // MAKE-TURN-INSIDE (SR1966): `kind=boring re=<nose radius> lead=<deg> dmin=<the least hole it goes into> lf= apmx=`.
        let (re, lead, dmin, lf, apmx) = (f.f64("re")?, f.f64("lead")?, f.f64("dmin")?, f.f64("lf")?, f.f64("apmx")?);
        Ok(Stmt::Tool(Tool { number, kind, dc: 2.0 * re, lf, apmx, nof: 1, sig: lead, ramp_deg: Some(dmin), centre_cutting: None }))
    } else if kind == make_core::ToolKind::Chamfer {
        // MAKE-SINK-BEVEL (SR1965): `kind=chamfer dc= tip=<how wide its flat point is> angle=<its cone's whole angle, degrees> lf= apmx= nof= [cc=]`.
        let (dc, tip, angle, lf, apmx) = (f.f64("dc")?, f.f64("tip")?, f.f64("angle")?, f.f64("lf")?, f.f64("apmx")?);
        let nof = int_max(&f.req("nof")?, "nof", line, u8::MAX as u64, f.lin)? as u8;
        let centre_cutting = f.opt("cc").map(|v| pick(&v, "cc", line, &YESNO)).transpose()?;
        Ok(Stmt::Tool(Tool { number, kind, dc, lf, apmx, nof, sig: angle.to_radians(), ramp_deg: Some(tip), centre_cutting }))
    } else {
        let dc = f.f64("dc")?;
        let lf = f.f64("lf")?;
        let apmx = f.f64("apmx")?;
        let nv = f.req("nof")?;
        let nof = int_max(&nv, "nof", line, u8::MAX as u64, f.lin)? as u8;
        let sig = f.f64("sig")?;
        // VUGMAKETOOLCC (SR538): `ramp=<deg>` and `cc=yes|no`, each absent = None (VUG-MAKE-RAMP-DOC); a ramp
        // outside (0, 90) is kept as data, the pocket refusing it by name.
        let ramp_deg = match f.opt("ramp") {
            Some(v) => Some(num(&v, "ramp", line)?),
            None => None,
        };
        let centre_cutting = match f.opt("cc") {
            Some(v) => Some(pick(&v, "cc", line, &YESNO)?),
            None => None,
        };
        Ok(Stmt::Tool(Tool { number, kind, dc, lf, apmx, nof, sig, ramp_deg, centre_cutting }))
    }
}

/// A slice's figures, both forms'.
fn slice_params(f: &mut Fields) -> Result<SliceParams, Refusal> {
    Ok(SliceParams {
        tool: f.u32("tool")?,
        layer_h: f.f64("layer_h")?,
        first_layer: f.f64("first_layer")?,
        width: f.f64("width")?,
        perimeters: f.u32("perimeters")?,
        density: f.f64("density")?,
        top_layers: f.u32("top_layers")?,
        bottom_layers: f.u32("bottom_layers")?,
        filament: f.f64("filament")?,
        print_feed: f.f64("print_feed")?,
        first_layer_feed: f.f64("first_layer_feed")?,
        retract: f.f64("retract")?,
        retract_feed: f.f64("retract_feed")?,
        retract_min_travel: f.f64("retract_min_travel")?,
        z_hop: f.f64("z_hop")?,
        hotend_c: f.f64("hotend_c")?,
        bed_c: f.f64("bed_c")?,
    })
}

/// MAKE-HOLDER (SR1963): `stack=[[d0 d1 h] ..]`, cones and cylinders from the bottom up; what they may measure is judged at replay.
pub(super) fn stack(f: &mut Fields) -> Result<Vec<make_core::Section>, Refusal> {
    let line = f.line;
    let v = f.req("stack")?;
    list(&v, "stack", line)?.iter().map(|s| nums::<3>(s, "stack", line).map(|[d0, d1, h]| make_core::Section { d0, d1, h })).collect()
}

/// `holder tool= [shank=[<flutes> <width>]] stack=`.
pub(super) fn holder(f: &mut Fields) -> Result<make_core::Holder, Refusal> {
    let line = f.line;
    let tool = f.u32("tool")?;
    let shank = f.opt("shank").map(|v| nums::<2>(&v, "shank", line)).transpose()?.map(|[flutes, d]| make_core::Shank { flutes, d }); // MAKE-REACH (SR1969)
    Ok(make_core::Holder { tool, stack: stack(f)?, shank })
}

/// MAKE-SIDES (SR1964): `side <id> down=<face> | up=[x y z] zero=[x y z] [x=[x y z]] [stop=<face>] [under=<mm>]`.
pub(super) fn side(id: (String, u32), mut f: Fields, st: &mut State, col: u32) -> Result<Stmt, Refusal> {
    let line = f.line;
    let keys = |s| Refusal { line, col, what: What::SideKeys(s) };
    if !st.machine {
        return Err(Refusal { line, col, what: What::Orphan });
    }
    let word = |f: &mut Fields, k: &'static str, st: &State| f.opt(k).map(|v| face_word(&v, k, line, st)).transpose();
    let (down, up) = (word(&mut f, "down", st)?, f.opt("up").map(|v| nums::<3>(&v, "up", line)).transpose()?);
    if down.is_some() == up.is_some() {
        return Err(keys("a side says how the part stands with down=<the flat face it stands on>, or with up=[x y z] where there is none: exactly one of the two"));
    }
    let zero = f.nums::<3>("zero")?;
    let x = f.opt("x").map(|v| nums::<3>(&v, "x", line)).transpose()?;
    let stop = word(&mut f, "stop", st)?;
    let under = match f.opt("under") {
        None => 0.0,
        Some(v) => match num(&v, "under", line)? {
            u if u >= 0.0 => u,
            _ => return Err(bad(&v, "under", line)),
        },
    };
    f.done()?;
    let id = st.declare(id, line, Kind::Machine, None)?;
    (st.side, st.fresh) = (true, true);
    Ok(Stmt::Side(crate::sides::Side { id, down, up, zero, x, stop, under }))
}
