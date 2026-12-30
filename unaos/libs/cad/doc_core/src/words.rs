//! CHARTER: Vug (CODEX §2, 3D) — shared-core: doc_core, what a person reads when a line of a document does not read or cannot be made
//! (DEBUG-NAMES, LEDGER SR1758): THE one sayer, for the document's own text and for every screen that shows it.
//!
//! One sentence a line: a wording is changed here and nowhere else. A sentence says what is wrong and what to change, ends without a full
//! stop, counts from 1, gives lengths in mm, and holds no name of the program's own. The enums' `Debug` keeps those names, for programs.
//! No match on them has a `_` arm: a new refusal does not compile until it has its sentence (docs/dev/evidence/wave36-seat/vugedge/join-note.md).

use crate::replay::{Fault, instance_words};
use crate::{Reason, What, f64_text};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// What a reference names and what goes there: `is` and `want` with their articles ("a sketch", "a body"). Two are equal when they name the same
/// id: the kinds are only for the sentence.
#[derive(Clone)]
pub struct Target {
    pub id: String,
    pub is: &'static str,
    pub want: &'static str,
}

impl PartialEq for Target {
    fn eq(&self, o: &Target) -> bool {
        self.id == o.id
    }
}

impl From<&str> for Target {
    fn from(id: &str) -> Target {
        Target { id: id.to_string(), is: "something else", want: "another kind of thing" }
    }
}

impl core::fmt::Debug for Target {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{:?}", self.id)
    }
}

/// What a key takes, where it takes one thing (or one of a few) in every statement; None: only the general sentence.
fn takes(key: &str) -> Option<&'static str> {
    Some(match key {
        // A name.
        "sketch" => "the name of a sketch",
        "outer" => "the name of a line, an arc or a circle of the outline",
        "path" => "the name of a sketch, or a file's name in quotes",
        "into" | "body" => "the name of a body",
        "a" | "b" => "one name",
        "centre" => "the name of a point",
        "line" => "the name of a line",
        "circle" => "the name of a circle or an arc",
        "p" => "the name of a point, or of an arc with .start, .end or .centre after it",
        "study" => "the name of a study",
        "on" => "the name of a body or of the last step on it",
        "lib" => "one name, without quotes",
        "of" => "a name, or several in brackets, as [low high]",
        // One word of a few.
        "as" => "one of new, join, cut and common; a mirror takes new or join",
        "op" => "one of union, difference and intersection",
        "kind" => "one word: a pattern linear or circular; a study modal or buckling; a contact slide; a support fixed, roller, cylinder, moved or point",
        "fit" => "one of fine, medium and coarse",
        "side" => "outside or inside",
        "units" => "mm or inch",
        "shape" => "box or cylinder",
        "pose" => "one of identity, turntable, file and icp",
        "along" => "x or y",
        "power" => "one of spindle, extruder, laser and torch",
        "axis" => "one of x, y, z, a, b and c",
        "kinematics" => "cartesian",
        "climb" | "cc" | "radial" | "axial" | "tangential" => "yes or no",
        "axes" => "one to three of x, y and z in brackets, each once, as [x z]",
        // Figures.
        "at" => "two numbers in brackets, as [40 25]; a thread's and a point support's takes three",
        "slot" => "two numbers in brackets: its length in mm and its angle in degrees, as [20 0]",
        "cbore" => "two numbers in brackets: its width and its depth in mm, as [11 4]",
        "csink" => "two numbers in brackets: its width in mm and its angle in degrees, as [12 90]",
        "axis_o" | "axis_d" => "numbers in brackets: two in a revolve, as [0 1], three in a pattern, as [0 0 1]",
        "lo" | "hi" => "two numbers in brackets, as [40 25]",
        "o" | "z" | "x" | "dir" | "dir2" | "plane_o" | "plane_n" | "by" | "remote" | "size" | "origin" | "force" | "bearing" | "moment" | "gravity" => "three numbers in brackets, as [0 0 1]",
        "count" | "count2" => "a whole number, 1 or more",
        "interference" | "clearance" => "a figure in mm greater than 0",
        "h" => "a figure in mm; a photo's takes nine numbers in brackets",
        "envelope" => "two corners in brackets, as [[0 0 0] [300 200 100]]",
        "keepout" => "boxes of two corners each, as [[[0 0 0] [30 20 10]]]",
        "points" | "profile" | "outline" => "points in brackets, as [[0 0] [40 0] [40 25]]",
        "islands" | "polylines" => "lists of points, as [[[10 10] [20 10] [20 20]]]",
        "triangles" => "triangles of three corners each, as [[[0 0 0] [1 0 0] [0 1 0]]]",
        "slices" => "slices of a height and its outlines, as [[0.2 [[[0 0] [1 0] [0 1]]]]]",
        "name" | "poses" => "a name in quotes",
        // A face or edges, by their words.
        "face" | "open" => "one face's name in brackets, as [extrude cap_end 0 0]; pick the face again",
        "edges" => "edges' names, each in brackets, in one pair more; pick the edge again",
        "y" | "r" | "d" | "d1" | "d2" | "t" | "length" | "taper" | "angle" | "spacing" | "spacing2" | "start" | "end" | "top" | "depth" | "peck" | "feed" | "plunge" | "rpm" | "stepover" | "chord" | "pressure" | "temperature" | "pitch" | "value" | "tip" => "one number, as 12.5",
        _ => return None,
    })
}

/// A function's own limits.
fn limits(func: &str) -> &'static str {
    match func {
        "sqrt" => "sqrt takes 0 or more; change the figure inside it",
        "asin" => "asin takes -1 to 1; change the figure inside it",
        "acos" => "acos takes -1 to 1; change the figure inside it",
        _ => "that function has no answer for this figure; change the figure inside it",
    }
}

impl What {
    /// The sentence for a line that does not read.
    pub fn words(&self) -> String {
        match self {
            What::NoHeader => "the document does not begin with its header; make the first line vug-doc version=1 lin=1e-6 ang=1e-9".into(),
            What::Version(v) => format!("this document is version {v}, and this program reads version {}; open it with a newer program", crate::VERSION),
            What::BadVerb => "a line begins with a statement's word in small letters, such as sketch, line or hole; check the first word here".into(),
            What::UnknownVerb(v) => format!("there is no statement called {v}; check its spelling"),
            What::BadId => "the name after the first word is missing, or holds something other than letters, digits, - and _, or stands where none goes; write one, or take it away".into(),
            What::DuplicateId(i) => format!("the name {i} is taken by an earlier line; give this one another"),
            What::UnknownRef(i) => format!("there is no {i} on an earlier line; check the name, or move its line above this one"),
            What::CrossSketch(i) => format!("{i} belongs to another sketch; name one of this sketch"),
            What::WrongTarget(t) => format!("{} is {}, and {} goes here; name one", t.id, t.is, t.want),
            What::Unterminated => "a quote, a bracket or a parenthesis opened here is not closed on this line; close it".into(),
            What::BadEscape => "in quoted text a \\ must be followed by \\, \", n, r, t or u{..}; for a plain \\ write it twice".into(),
            What::BadNumber => "this is not a number that goes here; write one like 12.5, and a count as a whole number from 0 up".into(),
            What::NonFinite => "nan and inf are not sizes; write a figure".into(),
            What::BadValue { key } => match takes(key) {
                Some(w) => format!("{key}= takes {w}"),
                None => format!("{key}= does not take this; check its words, and how many numbers it takes"),
            },
            What::UnknownKey(k) => format!("this statement takes no {k}=; check its spelling, or take it away"),
            What::DuplicateKey(k) => format!("{k}= stands twice on this line; keep one"),
            What::MissingKey(k) => format!("{k}= is missing; add it"),
            What::SecondMachine => "a document has one machine; take one of the two lines away".into(),
            What::SecondSetup => "a machine has one setup; put both figures on one line".into(),
            What::SecondStock => "a machine has one piece of stock; take one of the two lines away".into(),
            What::SecondPhoto => "a document has one photo; take one of the two lines away".into(),
            What::Orphan => "an axis, a tool, stock or a fixture belongs to a machine; put the machine's line above this one".into(),
            What::Trailing => "a key=value goes here, with a space before it; check what stands here, or take it away".into(),
            What::UnknownLib(n) => format!("there is no machine library called {n}; check the name, or put its file beside the document"),
            What::BadLib { name, at } => format!("the machine library {name} does not read: line {}, column {}: {}", at.line, at.col, at.what.words()),
            What::NotLibrary => "a machine library holds one machine, first and without loaded=, then its axes and tools; take the rest away".into(),
            What::IntoOnNew => "a new body goes into nothing; take into= away, or write as=join, as=cut or as=common".into(),
            What::SameBody(b) => format!("body {b} is named twice; name each body once"),
            What::Consumed { body, by } => format!("the body {body} was used up by {by} on an earlier line; name {by} instead"),
            What::DivisionByZero => "this divides by zero; change what stands after the /".into(),
            What::Domain(func) => limits(func).into(),
            What::BadExpr => "the sum does not read from here; check its signs, its names and its parentheses".into(),
            What::UnknownFunction(n) => format!("there is no function called {n}; there are {}", crate::expr::function_names()),
            What::ArgCount { func, want, got } => format!("{func} takes {want} figure{}, and has {got} here", if *want == 1 { "" } else { "s" }),
            What::NotPatternable(i) => format!("a pattern repeats a cut, a join or a hole, and {i} is none of these; name one"),
            What::NotAnInteger { key, value } => format!("{key}= is a whole number, and this comes to {}; change the sum", f64_text(*value)),
            What::TooManyInstances { count, max } => format!("a pattern makes {max} at most, and this asks for {count}; make it fewer, or split it in two"),
            What::SecondMaterial { body, first } => format!("body {body} already has its material from {first}; a body has one material (edit {first} instead)"),
            What::NoMaterial { study, body, near } => {
                let had: Vec<String> = near.iter().map(|(b, l)| format!("{b} has {l}")).collect();
                let near = if near.is_empty() { ", and no body it was made from has one".into() } else { format!(" ({}; a joined, cut or mirrored body takes none of theirs)", had.join(", ")) };
                format!("study {study} is of body {body}, which has no material{near}; write `material <id> of={body} lib=<library id>` before the study")
            }
            What::LoadKind { load, found } => {
                let had = if found.is_empty() { String::new() } else { format!(" ({})", found.join(", ")) };
                format!("load {load} carries {} of the load keys{had}; a load carries exactly one of force, pressure, bearing, remote, moment, gravity", found.len())
            }
            What::Modes { study, asked } => format!("study {study} asks for {asked} modes; a study takes 1 to 20"),
            What::UnknownStd(name) => format!("no size {name} in the table (ISO 273, M1.6 to M30); write the diameter as d=<mm>"),
            What::HoleKeys(s) | What::ThreadKeys(s) | What::SideKeys(s) => (*s).into(),
            What::ModesOnStatic { study } => format!("study {study} has modes= but no kind=; modes are for kind=modal or kind=buckling"),
            What::KindOfSeveral { study, kind, contact } => format!("contact {contact} is in study {study}, which is kind={kind}: how much of a contact is pressed changes with the load, so there is no one stiffness for a frequency or a buckling; without the contact the two bodies are glued, and that is answered"),
            What::ContactBodies { contact, found } => format!("contact {contact} is between two bodies, and of= names {found}; write of=[<body> <body>]"),
            What::ContactFit { contact } => format!("contact {contact} has both interference= and clearance=; a fit is tight or loose, so keep one"),
            What::CycleOnKind { study, kind } => format!("study {study} has cycle= and kind={kind}; how long a part lasts is read from a stress study, so take one of the two out"),
            What::ContactOnCycle { study, contact } => format!("study {study} swings its loads (cycle=) and contact {contact} is in it: how much of a contact is pressed changes as the load swings, so the stress does not swing with it; glue the two bodies, take cycle= out, or put the loads on in steps (step=, or a bolt's preload=): then the last step's loads swing"),
            What::SwingOnStill { study, load } => format!("load {load} has swing=no and study {study} has no cycle=: none of its loads swing, so take swing=no out"),
            What::HeatKeys { heat, found } => {
                let had = if found.is_empty() { String::new() } else { format!(" ({})", found.join(", ")) };
                format!("heat {heat} carries {} of held, power, film{had}; it carries exactly one, and film= goes with air=", found.len())
            }
            What::HeatOnKind { study, kind } => format!("study {study} has heat and kind={kind}; heat enters a stress study only, so take one of the two out"),
            What::HeatAndTemperature { study, load } => format!("study {study} has heat and load {load}: both say how hot the part is; take one of the two out"),
            What::TimeAndReach { study } => format!("study {study} has both time= and reach=; one asks how warm the part is after a time, the other how long it takes: keep one"),
            What::TimeOnOther { study, with } => format!("study {study} has {with} and time= or reach=: a part that is still warming is read as a stress or a temperature only; take one of the two out"),
            What::HeatRest { heat } => format!("heat {heat} is on face=rest, every face no other heat names; only heat lost to air (film= air=) can be on all of those, so name one face for it"),
            What::SwingOnFixed { support } => format!("support {support} has swing=no and does not move, so it never swings; take swing=no out"),
            What::SwingOnStillSupport { study, support } => format!("support {support} has swing=no and study {study} has no cycle=: nothing of it swings, so take swing=no out"),
            What::StepOnFixed { support } => format!("support {support} has step= and does not move: it holds from the start, so take step= out"),
            What::SwingInSteps { study, item } => format!("{item} has swing=no and study {study} is in steps, whose last step swings while all before it stands; take swing=no out and give {item} an earlier step"),
            What::StepOnKind { study, kind, item } => format!("{item} is put on in an order and study {study} is kind={kind}, which reads one state only; take step= and preload= out"),
            What::HeatSteps { heat, step, other } => format!("heat {heat} goes on in step {step} and another of this study's in step {other}: what warms and cools the parts settles as one; give every heat the same step="),
            What::AtWithoutConductance { contact } => format!("contact {contact} says at= and no conductance=; at= is the pressure in MPa its conductance is for"),
            What::SlidesWithFriction { contact } => format!("contact {contact} has both kind=slide, which is without friction, and mu=; keep mu= for faces that slide with friction, kind=slide for faces that slide freely"),
        }
    }
}

/// The kind of sketch entity a rule's slot takes, with its article.
fn slot(k: crate::RefKind) -> &'static str {
    use crate::RefKind as K;
    match k {
        K::Point => "a point",
        K::Line => "a line",
        K::Round => "a circle or an arc",
        K::Ends => "a line or an arc",
        K::Arc => "an arc",
        K::Live => "a point, a line, a circle or an arc",
    }
}

/// The kind of thing a word of the body names, with its article.
fn part(k: brep_core::RefKind) -> &'static str {
    match k {
        brep_core::RefKind::Vertex => "a corner",
        brep_core::RefKind::Edge => "an edge",
        brep_core::RefKind::Face => "a face",
    }
}

fn faces(xs: &[String]) -> String {
    xs.iter().map(|x| format!("[{x}]")).collect::<Vec<_>>().join(", ")
}

/// A rounding or chamfer too large, by the room there is `max` (SR1691, SR1694): the document's and the edge tool's.
pub fn too_large_words(max: f64) -> String {
    format!("the rounding or chamfer runs into another edge there; keep it under {} mm", f64_text(libm::floor(max * 1e4 + 1e-5) / 1e4))
}

/// A figure to a ten thousandth, no more digits than it has.
fn mm(v: f64) -> String {
    f64_text(libm::round(v * 1e4) / 1e4)
}

const WRITE_WHOLE: &str = "write the whole name of the one you mean";

/// The choices of a name that fits several: all of them up to four, else the first four and how many more there are.
fn first_four(each: &[String]) -> String {
    match each {
        [a, b, c, d, more @ ..] if !more.is_empty() => format!("{a}, {b}, {c}, {d} and {} more", more.len()),
        [all @ .., last] if !all.is_empty() => format!("{} and {last}", all.join(", ")),
        _ => each.concat(),
    }
}

impl Fault {
    /// The sentence for a line that reads and cannot be made.
    pub fn words(&self) -> String {
        match self {
            Fault::BadRef { id, kind } => format!("{id} is not {k}, and {k} goes here; name one", k = slot(*kind)),
            Fault::Conflicting => "this cannot hold together with the rules before it; take it away, or change its figure".into(),
            Fault::Diverged => "the sketch does not settle; take away the rule added last, or draw its points nearer to where they belong".into(),
            Fault::NoProfile { loops } if loops.is_empty() => "the outline named does not close; join its ends".into(),
            Fault::NoProfile { loops } => format!("the outline named does not close; join its ends, or name an edge of one that does ({})", loops.join(", ")),
            Fault::Upstream(u) => format!("it waits on {u}, which could not be made; mend {u} first"),
            Fault::Brep(brep_core::Refusal::RadiusTooLarge { max, .. }) => too_large_words(*max),
            Fault::Brep(e) => e.words(),
            Fault::InTheWay { by } => format!("{}{}", brep_core::RIM_BLOCKED, by.as_ref().map(|b| format!("; it is there: [{b}]")).unwrap_or_default()),
            Fault::Make(e) => make_words(e),
            Fault::NoMachine => "there is no machine in the document; add a machine line above this one".into(),
            Fault::NoSuchEdge { name, .. } => format!("the edge [{name}] is not on the body; pick the edge again"),
            // SR1872: which they are, by the whole names that tell them apart.
            Fault::AmbiguousEdge { name, count, fits, .. } if fits.iter().any(Option::is_some) => {
                let each: Vec<String> = fits.iter().map(|w| w.as_ref().map_or("one that no name tells apart".into(), |w| format!("[{w}]"))).collect();
                format!("the edge name [{name}] fits {count} edges of the body: {}; {WRITE_WHOLE}", first_four(&each))
            }
            Fault::AmbiguousEdge { name, count, .. } => {
                format!("the edge name [{name}] fits {count} edges of the body, and no name tells them apart; name another edge, or change the model so that they differ")
            }
            Fault::EmptyBody => "nothing is left of the body; make the cut smaller, or move it".into(),
            Fault::MultipleSolids { solids } => format!("the body would be in {solids} pieces, and a body is one piece; change it so that it holds together"),
            Fault::EditPast { on, now } => crate::replay::settle_words(on, now),
            Fault::NoEffect(w) => format!("{w}"),
            Fault::NotSweep => "only an extrude, a revolve or a sweep joins, cuts or keeps; name one".into(),
            Fault::SourceGone { name, source, entity } => {
                let ent = entity.as_ref().map(|e| format!(" (entity {e})")).unwrap_or_default();
                let what = if name == source { format!("the word [{name}]{ent} is") } else { format!("the word [{name}] names [{source}]{ent}, which is") };
                format!("{what} on no face of the body (a later edit removed it, or its entity is gone); pick it again")
            }
            Fault::WrongKind { name, want, got } => format!("[{name}] names {}, and {w} goes here; pick {w}", part(*got), w = part(*want)),
            Fault::NotManifold { name, .. } => format!("the faces round a corner of [{name}] do not close, so it cannot be told apart; name another edge"),
            Fault::BadEdgeWord { name, .. } => format!("the edge name [{name}] does not read; pick the edge again"),
            Fault::Instance { k, fault } => format!("Pattern: {}", instance_words(*k, fault)),
            Fault::Missed => "it misses the body; move it onto the body".into(),
            Fault::FullTurn { max } => format!("those steps come to a full turn or more; have {max} at most, or make the angle smaller"),
            Fault::Material(e) => format!("Material: {}", material_words(e)),
            Fault::NoSuchFace { name, faces: fs, unsplit: Some(one) } => {
                format!("the piece [{name}] is not split off any more: its face is one face again, [{one}]; its faces are {}", faces(fs))
            }
            Fault::NoSuchFace { name, faces: fs, unsplit: None } => format!("the face [{name}] is no face of the body; its faces are {}", faces(fs)),
            Fault::AmbiguousFace { name, faces: fs, count, choices } if choices.is_empty() => {
                format!("the face [{name}] is {count} faces of the body; name one by its source word: {}", faces(fs))
            }
            // VUGSTUDYLIFT (SR1387): the faces it names as a person's choice, each with its hint.
            Fault::AmbiguousFace { name, count, choices, .. } => {
                let hint = |c: &crate::FaceChoice| {
                    let t = if c.touches.is_empty() { String::new() } else { format!(", touches {}", faces(&c.touches)) };
                    format!("{:.1} mm^2{t}", c.area)
                };
                let named: Vec<String> = choices.iter().map(|c| match &c.word {
                    Some(w) => format!("[{w}] ({})", hint(c)),
                    None => format!("a face no word tells apart ({})", hint(c)),
                }).collect();
                let same = if choices.iter().all(|c| c.word.is_none()) {
                    "; they have one source and touch the same faces, so no word tells them apart: change the model so they differ, or name another face"
                } else {
                    "; write the whole name of the one you mean"
                };
                format!("the face [{name}] is {count} faces of the body: {}{same}", first_four(&named))
            }
            Fault::BadFaceWord { name, .. } => format!("the face name [{name}] does not read; pick the face again"),
            Fault::Hole(w) => format!("Hole: {w}"),
            Fault::FaceOnSeveral { name, bodies } => format!("the face [{name}] is a face of more than one of the study's bodies ({}); add body=<id> to say which", bodies.join(", ")),
            Fault::FaceOnNone { name, bodies } => format!("the face [{name}] is a face of none of the study's bodies ({}); pick the face again", bodies.join(", ")),
            Fault::NotInStudy { body, study } => format!("body {body} is not one of study {study}'s bodies; add it to the study's of=[...]"),
            Fault::Follow(w) => w.clone(),
            Fault::Thread(w) => format!("Thread: {w}"),
        }
    }
}

/// Why a machining step gives no program. Moves, regions and layers are counted from 1.
pub(crate) fn make_words(e: &make_core::Refusal) -> String {
    use make_core::Refusal as M;
    match e {
        M::OutsideEnvelope { at, x, y, z } => format!("the tool leaves the machine's reach at move {}, at {} {} {} mm; move the part, or use a larger machine", at + 1, mm(*x), mm(*y), mm(*z)),
        M::FeedAboveMax { at, feed, max } => format!("move {} asks for {} mm/min, and the machine does {} at most; lower the feed", at + 1, mm(*feed), mm(*max)),
        M::BadFeed { at, .. } => format!("move {} has no feed; give a feed greater than 0 mm/min", at + 1),
        M::RapidIntoStock { at } => format!("the fast move {} runs through the stock; raise the safe height, or start the cut higher", at + 1),
        M::FixtureCollision { at, fixture } => format!("move {} runs into the fixture {fixture}; move the fixture, or the part", at + 1),
        M::UnknownTool { tool, .. } => format!("there is no tool {tool} on the machine; add it, or name one that is there"),
        M::UnitsMismatch { .. } => "the program and the machine are not in the same units; set both to mm, or both to inch".into(),
        M::MachineInvalid { what } => shop(what).into(),
        M::OpOwed { .. } => "that step is not built yet; use drill, contour, pocket, face, rest or slice".into(),
        M::ContourDegenerate { what } => shop(what).into(),
        M::ContourSelfIntersects => "the contour crosses itself; draw it so that it does not".into(),
        M::ToolTooLarge { tool } => format!("tool {tool} is too wide for this cut; use a narrower one"),
        M::DepthAboveTop => "the cut's floor is not below its top; give a depth greater than 0 mm".into(),
        M::Unsayable { at, .. } => format!("the machine's controller has no way to say move {}; choose another controller, or change that step", at + 1),
        M::Unsupported { line, .. } => format!("line {line} of the machine's program holds a word that is not taken; take it out"),
        M::Parse { line, .. } => format!("line {line} of the machine's program does not read; check it"),
        M::IslandOutsideOutline { island } => format!("island {} is not wholly inside the outline; move it in", island + 1),
        M::OutlineSelfIntersects => "the pocket's outlines cross themselves or each other; draw them so that they do not".into(),
        M::NoRings => "no closed path could be laid in the pocket; make it wider, or use a narrower tool".into(),
        M::NoEntry { tool } => format!("tool {tool} has no way into the cut: there is no room to wind down, and it does not cut at its centre; use a narrower tool, or one with cc=yes"),
        M::BadParameter { what } => shop(what).into(),
        M::OpenLoop { layer, gap } => format!("the body is open at layer {}: its outline has a gap of {} mm; mend the body there", layer + 1, mm(*gap)),
        M::SliceInvalid { what } => shop(what).into(),
        M::LayerNotFilled { z } => format!("the walls of the layer at {} mm cannot be laid out, so nothing is sliced; the body may cross itself there: mend it, or change its shape a little", mm(*z)),
        M::StepoverLeavesCore { tool } => format!("tool {tool} leaves uncut metal between its passes; make stepover= smaller than the tool is wide"),
        // MAKE-VERIFY (SR1955)
        M::BelowFloor { at, past, under } if *under > 0.0 => format!("move {} goes {} mm below the stock, and under= says {} mm is free there; raise the cut, use thicker stock, or put more room under it and say so with under=", at + 1, up(*past), mm(*under)),
        M::BelowFloor { at, past, .. } => format!("move {} goes {} mm below the stock, and nothing is said to be free there; say what lies under the stock with setup under=<mm> (a spoil board, the gap between parallels), or use thicker stock", at + 1, up(*past)),
        M::BesideStock { at, past } => format!("move {} goes {} mm below the stock's underside beside the stock, and only what is right under it is said to be free; keep the tool over the stock there, or raise the cut", at + 1, up(*past)),
        M::TooDeepForTool { at, tool, deep, lf } => format!("move {} cuts {} mm deep, and tool {tool} is {} mm long; use a longer tool, or cut less deep", at + 1, up(*deep), mm(*lf)),
        M::PlungeInMetal { at, tool } => format!("move {} feeds tool {tool} straight down into solid stock, and it is not said to cut at its centre; use one that does (cc=yes), drill there first, or start the cut outside the stock", at + 1),
        M::RapidCuts { at, tool } => format!("the fast move {} runs tool {tool} through material that is still there; cut it away first, or raise the safe height", at + 1),
        M::Gouge { at, deep, x, y, z } => format!("move {} cuts {} mm or more into the finished part, near {} {} {}; make the cut smaller, move it, or use a narrower tool", at + 1, up(*deep), mm(*x), mm(*y), mm(*z)),
        M::PartOutsideStock { by } => format!("the part stands {} mm outside its stock; use larger stock, or move it with origin=", up(*by)),
        M::CheckTooLarge { .. } => "this program is too long or its stock too large to check here with a tool this small, so it is not checked; split it into documents, or check it on a larger machine".into(),
        M::CheckStale => "the document changed since the check; check it again".into(), // HELM-CHECKED (SR1962)
        M::Stopped => "the check was stopped; nothing is known of this program yet".into(),
        // MAKE-HOLDER (SR1963)
        M::HolderHitsFixture { at, tool, what, fixture } => format!("move {} runs {} into the fixture {fixture}; move the fixture, use a longer tool, or {}", at + 1, above(*what, *tool), slimmer(*what)),
        M::HolderInMetal { at, tool, what, part, clear, x, y, z } => format!(
            "move {} brings {} to {}, near {} {} {}, or too near it to be sure (about {} mm between them is needed); use a longer tool, {}, or cut less deep",
            at + 1, above(*what, *tool), if *part { "the finished part" } else { "metal that is still there" }, mm(*x), mm(*y), mm(*z), up(*clear), slimmer(*what)
        ),
        // MAKE-TURN (SR1959)
        M::NotThisMachine { lathe: true, .. } => "the machine is a lathe, and this program is not a lathe's; use turn on=<revolve>, or another machine".into(),
        M::NotThisMachine { .. } => "this is a lathe's program, and the machine is not a lathe; write kind=lathe2 on the machine's line".into(),
        M::ChuckNotSaid => "nothing says how much of the bar the chuck holds, so no tool may come near it; say so with setup chuck=<mm>".into(),
        M::InChuck { at, past } => format!("move {} brings the tool {} mm into the length the chuck holds; use a longer bar, hold less of it, or turn less far with to=", at + 1, up(*past)),
        M::PastCentre { at, past } => format!("move {} goes {} mm past the centre line, where the metal comes up behind the tool; stop at the centre", at + 1, up(*past)),
        M::WallTooSteep { z, wall, edge, back: true } => format!("the outline goes down toward the chuck at {} degrees, {} mm from the free end, and the back of this tool clears {}; turn the part round for it (flip=, a second setup in a document of its own) and stop here before it with to=, or use a more pointed tool", mm(*wall), mm(-z), mm(*edge)),
        M::WallTooSteep { z, wall, edge, .. } => format!("the wall {} mm from the free end stands at {} degrees, and this tool's leading edge clears {}; use a tool with a larger lead=", mm(-z), mm(*wall), mm(*edge)),
        M::GrooveTooNarrow { z, nose } => format!("the groove {} mm from the free end is narrower than the tool's nose, {} mm in radius; use a tool with a smaller nose, or stop before it with to=", mm(-z), mm(*nose)),
        M::BarTooThin { by } => format!("the bar is {} mm too thin, on the radius, for the part; use a thicker bar", up(*by)),
        M::BarTooShort { by } => format!("the bar ends {} mm short of the part's free end; move it out with origin=, or use a longer one", up(*by)),
        M::CutTooDeep { at, tool, deep, max } => format!("move {} takes a cut {} mm deep, and tool {tool} takes {} mm; cut in more steps, or start where the metal is already away", at + 1, up(*deep), mm(*max)),
        // MAKE-TURN-INSIDE (SR1966)
        M::HoleTooNarrow { tool, hole, dmin } => format!("the hole is {} mm wide when tool {tool} goes in, and it needs {} mm; drill a wider one first, or use a slimmer boring bar", mm(*hole), mm(*dmin)),
        M::BarTooWide { at, tool, across, dmin } => format!("move {} takes tool {tool} into the bar at {} mm across, and the tool itself is up to {} mm wide; use a slimmer boring bar", at + 1, mm(*across), mm(*dmin)),
        M::Undercut { z } => format!("the hole widens again {} mm from the free end, and a boring bar cuts none that is wider inside than at its mouth; stop before it with to=, or bore it from the other end, which is a second setup", mm(-z)),
        M::PartedOff { at } => format!("move {} comes after the part was cut off its bar, and nothing holds it then; cut the part off last", at + 1), // MAKE-PART-OFF (SR1967)
        // MAKE-THREAD-CUT (SR1968)
        M::ThreadToolNarrow { tool, wide, needs } => format!("tool {tool} is {} mm wide, and this thread's groove is {} mm at its full depth; use a wider one", mm(*wide), up(*needs)),
        M::ThreadTooFast { rpm, most } => format!("at {} turns a minute this pitch is faster than the machine moves along the bar; turn at {} or slower", mm(*rpm), mm(*most)),
        M::ThreadRunIn { has, needs } => format!("in= gives the tool {} mm ahead of the thread, and it needs {} mm to come up to speed clear of the bar; make in= larger, or turn slower", mm(*has), up(*needs)),
        M::ThreadRunOut { has, needs, room: false } => format!("out= gives the tool {} mm past the thread to come out of the metal in, and it needs a pitch, {} mm; make out= larger", mm(*has), up(*needs)),
        M::ThreadRunOut { has, needs, .. } => format!("past the thread's end there are {} mm before the part gets thicker or ends, and the tool needs {} mm to come out in; draw a relief there, make the thread shorter, or use a smaller out= or a narrower tool", mm(*has), up(*needs)),
        M::ThreadOffIndex { at } => format!("move {} cuts a thread from another place, at another pitch or at another speed than the pass before it, so it would cut across it; start every pass alike", at + 1),
        // MAKE-PRINT (SR1961)
        M::Hangs { z, area, of } => format!("at {} mm above the bed {} mm2 of a layer's {} start in the air, and supports are not made here; turn the body with up=, change it, or say what may hang with air=<mm2> and overhang=<degrees>", mm(*z), up(*area), mm(*of)),
        M::PlasticOff { z, laid, holds } => format!("the layer {} mm above the bed is laid {} mm3 of plastic, and the body holds {} there: walls thinner than their beads are not laid right; use fewer perimeters= or a smaller width=, or make the wall thicker", mm(*z), mm(*laid), mm(*holds)),
        M::PlasticOutside { at, z } => format!("move {} lays plastic outside the body, {} mm above the bed; slice the body again", at + 1, mm(*z)),
        M::NotCheckable { what } => match *what {
            "no stock" => "there is no stock in the document, so the program cannot be checked against it; add a stock line",
            "a later side" => "this side cannot be checked, since the sides before it are not known; check the document from its first side",
            "no program" => "there is no program to check; add an operation, or mend the ones that failed",
            "a drill off the centre" => "a drill on a lathe cuts on the centre line only; move it there",
            "no printing figures" => "nothing in the document says how the part is to be printed; use slice on=<body>",
            "several parts" => "the operations cut more than one body, and one is checked at a time; keep one body a document",
            "part not closed" | "part not meshed" | "no part" => "the finished part cannot be laid out to check against; change its shape a little",
            _ => "the program holds a step that cannot be checked by cutting, so it is not checked",
        }.into(),
        M::RestNoEntry { region, tool } => format!("tool {tool} has no way into what is left at place {}; use a narrower tool, or one with cc=yes", region + 1),
    }
}

/// make_core's short reasons, said.
fn above(what: make_core::Above, tool: u32) -> String {
    use make_core::Above as A;
    match what {
        A::Shank => format!("the shank of tool {tool}, above its cutting edges,"),
        A::Holder => format!("the holder of tool {tool}"),
        A::Nose => format!("the spindle's nose, over tool {tool},"),
    }
}

fn slimmer(what: make_core::Above) -> &'static str {
    use make_core::Above as A;
    match what {
        A::Shank => "one with longer flutes or a slimmer shank",
        A::Holder => "a slimmer holder",
        A::Nose => "a longer holder",
    }
}

/// A name make_core gives a figure, as a sentence.
fn shop(what: &str) -> &'static str {
    match what {
        "stock size not positive" => "the stock has a side of 0 mm or less; give each a size",
        "stepover outside (0, DC]" => "stepover= takes more than 0 mm and at most the tool's width; change it",
        "stepover not positive" => "stepover= takes more than 0 mm; change it",
        "chord not positive" => "chord= takes more than 0 mm; change it",
        "tool radius not positive" => "the tool is 0 mm wide; give it a width with dc=",
        "rest tool not smaller than the first" => "the second tool is not narrower than the first; use a narrower one",
        "ramp angle outside (0, 90) degrees" => "ramp= takes an angle between 0 and 90 degrees; change it",
        "face rectangle min above max" => "the two corners of the face are the wrong way round; swap lo= and hi=",
        "a holder on this machine" => "holder and nose shapes are checked on a mill only; take those lines out, and see to the holder by hand",
        "a section of a holder or a nose" => "each section of a holder or a nose is [bottom width, top width, height], all above 0 mm, and a holder has one at least; change it",
        "a shank" => "shank= is [how far up the tool cuts, how wide it is above that], both above 0 mm, the first less than the tool's lf=; change it",
        "a chamfering tool for an upright wall" => "a tool with a cone at its end cuts no upright wall and no flat floor; use an end mill here",
        "not a chamfering tool" => "that tool has no cone at its end; name one with kind=chamfer, its dc=, tip= and angle=",
        "the chamfer is wider than the tool" => "the chamfer is as high as the tool's cone or higher; use a wider tool",
        "the chamfering tool is wider than the hole" => "the hole is too narrow for this tool to go round inside it; use one with a smaller tip=",
        "two holders for one tool" => "a tool has two holder lines; keep one",
        "no round bar" => "a lathe turns a round bar; write stock shape=cylinder with its radius, its length and where its end in the chuck is",
        "not a turning tool" => "that tool is no turning tool; name one with kind=turning, its lead= and back= angles above 0 and together under 180",
        "not a boring tool" => "that tool is no boring bar; name one with kind=boring, its lead= angle from 90 to less than 180, its dmin= wider than its nose",
        "not a parting tool" => "that tool is no parting blade; name one with kind=parting, its width= and its lf=, how deep it reaches",
        "the stub" => "stub= takes more than 0 mm and less than the bar is wide; change it, or use past= to cut right through",
        "past the centre" => "past= takes 0 mm to half the blade's width; change it",
        "not a threading tool" => "that tool cuts no thread; name one with kind=threading, its angle= under 180 and its width= above 0",
        "a thread's size" => "the thread has no length, no pitch, or is as deep as its shaft is thick; change the thread line",
        "a threading tool's pass" => "the tool's apmx= is the deepest pass it takes; give it more than 0 mm, and enough for 200 passes at the most",
        "no Z axis" => "the machine has no axis along the bar; add its axis line",
        "not a drill" => "that tool is no drill; name one with kind=drill",
        "nothing to bore" => "the hole is no wider than the drill made it, so the boring bar has no metal to take; take this step out, or drill it narrower first",
        "step" => "step= takes more than 0 mm and at most the depth the tool cuts, its apmx=; change it",
        "leave" => "leave= takes more than 0 mm and at most step=; change it",
        "the stretch to turn" => "from= and to= are distances from the free end, from= the smaller, to= within the part; change them",
        "where the stretch starts" => "a stretch that starts past the free end starts where the part is widest; move from=",
        "feed or speed not positive" => "feed=, finish= and rpm= take more than 0; change them",
        "cell not positive" | "cell not above tol.lin" => "the step the cut is worked out in is too small; make it larger",
        "overhang outside [0, 90)" => "overhang= takes 0 to less than 90 degrees from upright; change it",
        "air negative" => "air= takes 0 mm2 or more; change it",
        "part thinner than the first layer" => "the part is thinner than the first layer; make that layer thinner",
        "non-finite vertex" => "a corner of the body is no figure; mend the body",
        "machine is not an FDM printer" => "a slice is printed, and this machine is no printer; use a printer",
        "empty triangle soup" => "there is nothing to slice; give a body",
        "tool number repeated" => "two tools have one number; give each its own",
        "safe_z outside envelope" => "the safe height is outside the machine's reach; lower it",
        "envelope outside axis travel" => "the machine's reach is larger than its axes travel; make it smaller",
        "envelope min above max" => "the two corners of the machine's reach are the wrong way round; swap them",
        "axis min above max" => "an axis ends before it begins; swap min= and max=",
        "axis limit not positive" => "an axis has a speed limit of 0 or less; give it one",
        "zero area" => "the contour holds no area; draw it round something",
        "fewer than 3 points" => "the contour needs 3 points or more; add some",
        "edge reverses" => "the contour turns back on itself; take that point out",
        _ => "a figure of this step or of the machine is out of its range; check them",
    }
}

/// Why a material cannot be used.
fn material_words(e: &material_core::MaterialError) -> String {
    use material_core::MaterialError as E;
    match e {
        E::MaterialField { id, field } => format!("{id} has no {} from a named source; choose another material, or add the figure with its source", figure(*field)),
        E::Hot { .. } => alloc::string::ToString::to_string(e).trim_start_matches("Hot: ").into(),
        E::FieldNotInModel { id, field } => format!("{id} has no such figure as {}; choose another material", figure(*field)),
        E::NonPhysical { id, field, value } => format!("{id}'s {} is given as {value}, and it is greater than 0 in any material; correct it", figure(*field)),
        E::PoissonBounds { id, field, value } => format!("{id}'s {} is given as {value}, and it lies between -1 and 0.5; correct it", figure(*field)),
        E::UltimateBelowYield { id, yield_mpa, ultimate_mpa } => format!("{id} breaks at {ultimate_mpa} MPa, below the {yield_mpa} MPa it yields at; correct one of the two"),
        E::NotPositiveDefinite { id, .. } => format!("{id}'s stiffness figures do not go together; correct them"),
        E::NotReciprocal { id, .. } => format!("{id}'s stiffness figures differ one way and the other; correct them"),
        E::UnitKind { id, field, unit } => format!("{id}'s {} is given in {}, which is no unit for it; correct the unit", figure(*field), unit.symbol()),
        E::EmptySource { .. } => "a figure has no source named; name it".into(),
        E::NonFinite { .. } => "a figure of the material is no number; correct it".into(),
        E::InfillBelowSolid { density } => format!("a printed part filled to {density} is not studied; print it solid, or study it as solid"),
        E::InfillOutOfRange { density } => format!("a filling of {density} is outside 0 to 1; correct it"),
        E::Duplicate { id } => format!("two materials are called {id}; rename one"),
        E::UnknownMaterial { id } => format!("there is no material called {id} in the library; check the name"),
    }
}

/// A material's figure as a person calls it.
fn figure(f: material_core::Field) -> &'static str {
    use material_core::Field as F;
    match f {
        F::Density => "density",
        F::Young => "stiffness",
        F::Poisson => "Poisson's ratio",
        F::Yield => "yield strength",
        F::Ultimate => "breaking strength",
        F::Expansion => "heat expansion",
        F::Endurance => "fatigue strength",
        F::Conductivity => "heat conductivity",
        F::SpecificHeat => "heat capacity",
        F::YoungXy => "stiffness along its layers",
        F::YoungZ => "stiffness across its layers",
        F::PoissonXy => "Poisson's ratio along its layers",
        F::PoissonXz => "Poisson's ratio across its layers",
        F::ShearXz => "shear stiffness across its layers",
        F::UltimateXy => "breaking strength along its layers",
        F::UltimateZ => "breaking strength across its layers",
        F::ExpansionXy => "heat expansion along its layers",
        F::ExpansionZ => "heat expansion across its layers",
    }
}

impl Reason {
    /// Why a proposed line is not taken, as a sentence.
    pub fn words(&self) -> String {
        match self {
            Reason::NotOneLine => "a proposal is one line; this is none, or several".into(),
            Reason::Lex(r) => format!("{r}"),
            Reason::Replay(fs) => fs.iter().map(|f| format!("{}: {}", f.id, f.fault.words())).collect::<Vec<_>>().join("; "),
            Reason::Redundant => "the sketch holds this already; leave it out".into(),
            Reason::BadMeasurement => "there is no measurement to judge it by; measure again".into(),
            Reason::NoGeometry => "there is no closed outline or body to measure yet; draw one first".into(),
            Reason::Tess(r) => format!("the body could not be measured: {}", r.words()),
            Reason::Residual { max_mm, limit_mm, term } => format!("it lies {} mm off the measured {term}, and {} mm is allowed; change its figure, or measure again", mm(*max_mm), mm(*limit_mm)),
            Reason::Worse { rms_mm, before_mm, sigma_mm } => {
                format!("it fits worse: {} mm off, {} mm before it, and {} mm more is allowed; change its figure", mm(*rms_mm), mm(*before_mm), mm(*sigma_mm))
            }
            Reason::UnmatchedLoop { replayed, measured } => format!(
                "the sketch has {replayed} outline{} and {measured} {} measured; draw or measure the ones that are missing",
                if *replayed == 1 { "" } else { "s" },
                if *measured == 1 { "was" } else { "were" }
            ),
            Reason::UnmatchedShape { kind: "thickness", .. } => "there is no body to hold the measured thickness against; draw it first".into(),
            Reason::UnmatchedShape { index, kind } => format!("the measured {kind}, number {}, has no face of its kind on the body; draw it first", index + 1),
        }
    }
}

/// A length that asks for room, in mm to the hundredth, never said smaller than it is (MAKE-VERIFY SR1955).
fn up(v: f64) -> String {
    mm(libm::ceil(v * 100.0 - 1e-6) / 100.0)
}
