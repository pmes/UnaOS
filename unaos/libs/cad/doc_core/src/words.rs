//! CHARTER: Vug (CODEX §2, 3D) — shared-core: doc_core, what a person reads when a line of a document does not read or cannot be made
//! (DEBUG-NAMES, LEDGER SR1758): THE one sayer, for the document's own text and for every screen that shows it.
//!
//! One sentence a line: a wording is changed here and nowhere else. A sentence says what is wrong and what to change, ends without a full
//! stop, counts from 1, gives lengths in mm, and holds no name of the program's own. The enums' `Debug` keeps those names, for programs.
//! No match on them has a `_` arm: a new refusal does not compile until it has its sentence (docs/dev/evidence/wave36-seat/vugedge/join-note.md).

use crate::{What, f64_text};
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
            What::HoleKeys(s) | What::ThreadKeys(s) => (*s).into(),
            What::ModesOnStatic { study } => format!("study {study} has modes= but no kind=; modes are for kind=modal or kind=buckling"),
            What::KindOfSeveral { study, kind } => format!("study {study} is of several bodies and kind={kind}; a frequency or buckling study takes one body"),
            What::ContactBodies { contact, found } => format!("contact {contact} is between two bodies, and of= names {found}; write of=[<body> <body>]"),
            What::ContactFit { contact } => format!("contact {contact} has both interference= and clearance=; a fit is tight or loose, so keep one"),
        }
    }
}

