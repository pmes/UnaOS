//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core persistent references (VUGNAMES, LEDGER SR1331; plan decision
//! RD-2): a reference that survives an upstream edit.
//!
//! A generator `Name` holds the profile's loop and segment INDEX (build.rs `nm`), so a sketch edit that inserts or
//! reorders a segment renames every face, edge and vertex after it. This module names entities by what they were made
//! FROM instead:
//! - a face stores its [`Source`] (`Face::src`): the sketch_core `EntityId` of the profile segment it was swept from
//!   (`Source::Swept`), the boolean operand it was kept from and that operand face's own source (`Source::Operand`),
//!   the edge or vertex a fillet / chamfer replaced (`Source::Blend` / `Source::Corner`), or, where no source was given
//!   (the primitives, an import, a hand-built arena, a cap whose Name holds no index), its generator Name
//!   (`Source::Name`);
//! - an edge is named by the sources of the two faces that bound it ([`EdgeRef`]), with the rings of its two end
//!   vertices added only when another edge of the body has the same face pair;
//! - a vertex is named by the sources of the faces around it in the order the oriented shell gives ([`VertexRef`]).
//!
//! A reference is minted only when it resolves back to the entity it was minted from; resolution compares sources by
//! equality (no geometry, no `Tol`) and refuses by name ([`NameRefusal`]): a named source that is on no face is
//! `SourceGone` (never the nearest survivor), more than one match is `Ambiguous`. `Ref::Name` is today's four-word
//! index form, resolved by today's exact-Name rule (`Brep::edges_named`), so an old reference resolves as before.
//! The word form ([`Ref::to_word`] / [`Ref::from_word`]) is bracketed lists of words in doc_core's lexical shape.
//!
//! VUGMERGEEDGE (LEDGER SR1348), THE LIFT RULE: a face a boolean merged from parts of both operands keeps ONE `src`
//! (operand 0's part when operand 0 contributed) and lists its other parts' sources in `Face::also`. A face ANSWERS a
//! source when its `src` equals it or `also` holds it ([`answers`]); face references, and the two faces of an edge
//! reference, resolve by answering, so a reference minted on either part before the merge resolves to the merged
//! face after it. A source two faces answer is `Ambiguous` with the count, never the first match. Minting still
//! writes a face's `src`, so no word changes. Vertex rings are compared exactly (owed VUG-BREP-MERGE-VERTEX-LIFT).
//!
//! VUGSTUDYLIFT (LEDGER SR1386), THE OPERAND LIFT ([`Brep::face_matches`]): a boolean wraps
//! every kept face's source in its operand (`[operand 0 ..]` for the body it was combined into: doc_core's combine,
//! `boolean a=`, a pattern's target and a mirror join all stand the body in at operand 0), so a word written before the
//! boolean names a source no face carries any more. STRICT FIRST: a word resolves exactly as before wherever that
//! finds a face. Then:
//!
//! | word | strict finds | answer |
//! |---|---|---|
//! | a source word (`Ref::Face`) | none | the faces whose source, or a merged part, equals the word once every OUTER `[operand 0 ..]` is peeled off both ([`strip0`]): one is the face, several `Ambiguous`, none `SourceGone` (the word's own source). Peeling both sides resolves a word written before the boolean (any depth of later booleans) and an `[operand 0 ..]` word after the boolean is removed. `[operand 1 ..]` is NEVER peeled: a tool's face (or a pattern instance) never stands in for the body's, and a tool's word refuses once its boolean is gone |
//! | an index word (`Ref::Name`) | several | the body's own lineage: the faces whose source, peeled, is not `[operand k>=1 ..]` (a tool's cap or side that shares the generator Name). One is the face; several (a face a boolean split) `Ambiguous` with that count; none `Ambiguous` with every match |
//! | a piece word (`Ref::Piece`) | (as a source word, on `of`) | of the faces `of` names, the one whose ring (the sorted sources of the faces it shares an edge with, peeled) equals the word's ring, peeled; else `NoSuch` (one face left: the split is gone), `Ambiguous` |
//!
//! A piece word is how a face a boolean SPLIT is named apart (`[piece <src> [touch <src> ..]]`, minted by
//! [`Brep::piece_ref`] only when it resolves back to its own slot; `face_ref` is unchanged, so a split face still does
//! not mint a source word). Two pieces with the same source and the same ring are not told apart: neither mints.
//!
//! EDGE-LIFT (LEDGER SR1631): an edge word is read the same way: as it stands first; if that finds no edge, its two faces (and its end
//! rings, when it has them) are peeled as a source word is. One edge is the edge, one a boolean cut in two is `Ambiguous` with its
//! count, none is `SourceGone` naming a source no face carries by either reading, or `NoSuch`. Vertex words keep the strict rule.
//!
//! MOUTH (LEDGER SR1633): the two mouths of one hole drilled through a round face lie between the same two faces with the same ends, so
//! no edge word tells them apart. `[mouth 1 <edge>]` is the first along the hole's own axis (its wall's, the way it was cut),
//! `[mouth 2 <edge>]` the second: read off each edge's own curve, so a mouth keeps its number when the other is cut away. The faces are
//! read as an edge word's are. Minted only where the plain edge word is `Ambiguous`.

use crate::curve::Curve;
use crate::surface::Surface;
use crate::topo::{Brep, Entity, Face, Id, Name, OpKind, Role};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use sketch_core::EntityId;

/// The words of an `OpKind`, ONE spelling each. Interim copy of doc_core's `OP_KINDS` (doc_core/src/lib.rs:429-436),
/// byte-identical (pinned by tests/names.rs); doc_core retires its copy onto this one in arc D2.
pub const OP_WORDS: [(&str, OpKind); 7] = [
    ("extrude", OpKind::Extrude),
    ("revolve", OpKind::Revolve),
    ("boolean", OpKind::Boolean),
    ("import", OpKind::Import),
    ("fillet", OpKind::Fillet),
    ("chamfer", OpKind::Chamfer),
    ("sweep", OpKind::Sweep), // SWEEP-PATH (SR1629)
];

/// The words of a `Role`. Interim copy of doc_core's `ROLES` (doc_core/src/lib.rs:437-447); retired there in D2.
pub const ROLE_WORDS: [(&str, Role); 9] = [
    ("cap_start", Role::CapStart),
    ("cap_end", Role::CapEnd),
    ("side", Role::Side),
    ("seam", Role::Seam),
    ("sweep", Role::Sweep),
    ("section", Role::Section),
    ("entity", Role::Entity),
    ("blend", Role::Blend),
    ("trim", Role::Trim),
];

/// What a face was generated FROM: the intent its Name's indices stand in for.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// No source given: the generator Name, matched exactly.
    Name(Name),
    /// An extrude / revolve side face: the sketch_core entity of the profile segment it was swept from.
    Swept { op: OpKind, entity: EntityId },
    /// A face kept from boolean operand `k` (0 = the first argument, 1 = the second): that face's own source.
    Operand { k: u8, of: Box<Source> },
    /// A fillet / chamfer face: the edge it replaced (which names the two faces it joins).
    Blend { op: OpKind, edge: Box<EdgeRef> },
    /// A fillet / chamfer corner patch: the vertex it replaced.
    Corner { op: OpKind, vertex: Box<VertexRef> },
    // VUGPATTERN (LEDGER SR1350): appended last, so the derived order of every earlier source (sorted pairs, rings and
    // `also`) and every earlier word are unchanged.
    /// Instance `k` (k >= 1) of a pattern: the tool's own face source. Instance 0 is the original and carries no
    /// wrapper, so a pattern of one is the original. Word `[instance <k> <src>]`.
    Instance { k: u32, of: Box<Source> },
    /// A face of a mirrored body (`Brep::mirrored`): the original face's source. Word `[mirror <src>]`.
    Mirror { of: Box<Source> },
    // SHELL (LEDGER SR1552): appended last, so every earlier source's order and word are unchanged.
    /// The inside copy of a face that `shell` made (src/shell.rs): the face it was offset from. Word `[inner <src>]`.
    Inner { of: Box<Source> },
}

/// An edge by the sources of its two faces (sorted; a seam edge has the same face twice), and, only when another edge
/// of the body has the same face pair, the rings of its two end vertices (sorted).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EdgeRef {
    pub faces: [Source; 2],
    pub ends: Option<[VertexRef; 2]>,
}

/// A vertex by the sources of the faces around it, in the order of the walk over the oriented shell, rotated to its
/// least rotation (a face appears once per sector it has at the vertex).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VertexRef {
    pub ring: Vec<Source>,
}

/// A persistent reference to a vertex, an edge or a face.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ref {
    /// Today's index form (the four words `[op role a b]`): the entities of the asked kind whose Name equals it.
    Name(Name),
    Face(Source),
    Edge(EdgeRef),
    Vertex(VertexRef),
    /// VUGSTUDYLIFT (SR1386): one piece of a face a boolean split: the faces `of` names, told apart by `ring`, the
    /// sources of the faces it shares an edge with (sorted, no repeats). Word `[piece <src> [touch <src> ..]]`.
    Piece { of: Source, ring: Vec<Source> },
    /// MOUTH (SR1633): of a round face's edges with a hole through it, the first (`k` 1) or second (2) along the hole. The edge is its
    /// two faces alone. Word `[mouth <k> [edge <src> <src>]]`.
    Mouth { k: u32, edge: EdgeRef },
}

/// The kind of entity a reference names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefKind {
    Vertex,
    Edge,
    Face,
}

/// Why a reference does not mint or does not resolve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameRefusal {
    /// A source the reference names is on no face of this body (e.g. its sketch entity was deleted).
    SourceGone { src: Source },
    /// The named sources exist but no entity of this kind is where the reference says (or the slot is out of range).
    NoSuch { kind: RefKind },
    /// More than one entity of this kind carries the reference: none is picked.
    Ambiguous { kind: RefKind, count: u32 },
    /// The reference names another kind of entity.
    WrongKind { want: RefKind, got: RefKind },
    /// The walk around this vertex does not close (an edge without exactly two co-edges, or a pinched vertex).
    NotManifold { vertex: Id },
}

/// Why a word does not read: the byte offset of the offending token and the named reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WordRefusal {
    pub at: usize,
    pub what: &'static str,
}

fn word_of<T: Copy + PartialEq>(table: &[(&'static str, T)], v: T) -> &'static str {
    table.iter().find(|(_, t)| *t == v).map(|(w, _)| *w).unwrap_or("?")
}

fn of_word<T: Copy>(table: &[(&'static str, T)], w: &str) -> Option<T> {
    table.iter().find(|(x, _)| *x == w).map(|(_, t)| *t)
}

impl Name {
    /// The four words, `extrude cap_end 0 2` (doc_core's `name_words` spelling).
    pub fn to_word(&self) -> String {
        alloc::format!("{} {} {} {}", word_of(&OP_WORDS, self.op), word_of(&ROLE_WORDS, self.role), self.a, self.b)
    }

    /// The four words back (separated by spaces or tabs; no brackets).
    pub fn from_word(s: &str) -> Result<Name, WordRefusal> {
        let mut toks: Vec<(usize, &str)> = Vec::new();
        let b = s.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b' ' || b[i] == b'\t' {
                i += 1;
                continue;
            }
            let st = i;
            while i < b.len() && b[i] != b' ' && b[i] != b'\t' {
                i += 1;
            }
            toks.push((st, &s[st..i]));
        }
        if toks.len() != 4 {
            return Err(WordRefusal { at: toks.get(4).map(|t| t.0).unwrap_or(s.len()), what: "arity" });
        }
        name4(&toks[0], &toks[1], &toks[2], &toks[3])
    }
}

fn name4(op: &(usize, &str), role: &(usize, &str), a: &(usize, &str), b: &(usize, &str)) -> Result<Name, WordRefusal> {
    let op_ = of_word(&OP_WORDS, op.1).ok_or(WordRefusal { at: op.0, what: "unknown op word" })?;
    let role_ = of_word(&ROLE_WORDS, role.1).ok_or(WordRefusal { at: role.0, what: "unknown role word" })?;
    Ok(Name { op: op_, role: role_, a: number(a)?, b: number(b)? })
}

fn number(t: &(usize, &str)) -> Result<u32, WordRefusal> {
    if t.1.is_empty() || !t.1.bytes().all(|c| c.is_ascii_digit()) {
        return Err(WordRefusal { at: t.0, what: "bad number" });
    }
    t.1.parse::<u32>().map_err(|_| WordRefusal { at: t.0, what: "bad number" })
}

// ---- the word form ----

fn least_rotation(ring: &mut Vec<Source>) {
    let n = ring.len();
    let mut best: Option<Vec<Source>> = None;
    for s in 0..n {
        let rot: Vec<Source> = (0..n).map(|i| ring[(s + i) % n].clone()).collect();
        if best.as_ref().map_or(true, |b| rot < *b) {
            best = Some(rot);
        }
    }
    if let Some(b) = best {
        *ring = b;
    }
}

struct W<'a> {
    out: String,
    ent: &'a dyn Fn(EntityId) -> String,
}

impl W<'_> {
    fn src(&mut self, s: &Source) {
        match s {
            Source::Name(n) => {
                self.out.push('[');
                self.out.push_str(&n.to_word());
                self.out.push(']');
            }
            Source::Swept { op, entity } => {
                self.out.push_str("[swept ");
                self.out.push_str(word_of(&OP_WORDS, *op));
                self.out.push(' ');
                let e = (self.ent)(*entity);
                self.out.push_str(&e);
                self.out.push(']');
            }
            Source::Operand { k, of } => {
                self.out.push_str(&alloc::format!("[operand {} ", k));
                self.src(of);
                self.out.push(']');
            }
            Source::Blend { op, edge } => {
                self.out.push_str("[blend ");
                self.out.push_str(word_of(&OP_WORDS, *op));
                self.out.push(' ');
                self.edge(edge);
                self.out.push(']');
            }
            Source::Corner { op, vertex } => {
                self.out.push_str("[corner ");
                self.out.push_str(word_of(&OP_WORDS, *op));
                self.out.push(' ');
                self.vertex(vertex);
                self.out.push(']');
            }
            // VUGPATTERN (SR1350)
            Source::Instance { k, of } => {
                self.out.push_str(&alloc::format!("[instance {} ", k));
                self.src(of);
                self.out.push(']');
            }
            Source::Mirror { of } => {
                self.out.push_str("[mirror ");
                self.src(of);
                self.out.push(']');
            }
            // SHELL (SR1552)
            Source::Inner { of } => {
                self.out.push_str("[inner ");
                self.src(of);
                self.out.push(']');
            }
        }
    }
    fn edge(&mut self, e: &EdgeRef) {
        self.out.push_str("[edge ");
        self.src(&e.faces[0]);
        self.out.push(' ');
        self.src(&e.faces[1]);
        if let Some([a, b]) = &e.ends {
            self.out.push(' ');
            self.vertex(a);
            self.out.push(' ');
            self.vertex(b);
        }
        self.out.push(']');
    }
    fn vertex(&mut self, v: &VertexRef) {
        self.out.push_str("[vertex");
        for s in &v.ring {
            self.out.push(' ');
            self.src(s);
        }
        self.out.push(']');
    }
}

/// A parsed word tree: a word with its offset, or a bracketed list with the offset of its `[`.
enum Node<'s> {
    Word(usize, &'s str),
    List(usize, Vec<Node<'s>>),
}

impl Node<'_> {
    fn at(&self) -> usize {
        match self {
            Node::Word(a, _) | Node::List(a, _) => *a,
        }
    }
}

fn tree(s: &str) -> Result<Node<'_>, WordRefusal> {
    let b = s.as_bytes();
    let mut i = 0;
    let skip = |i: &mut usize| {
        while *i < b.len() && (b[*i] == b' ' || b[*i] == b'\t') {
            *i += 1;
        }
    };
    skip(&mut i);
    if i >= b.len() || b[i] != b'[' {
        return Err(WordRefusal { at: i, what: "expected [" });
    }
    // An explicit stack: (offset of '[', the list so far).
    let mut stack: Vec<(usize, Vec<Node>)> = Vec::new();
    let mut done: Option<Node> = None;
    while i < b.len() {
        match b[i] {
            b' ' | b'\t' => i += 1,
            b'[' => {
                if done.is_some() {
                    return Err(WordRefusal { at: i, what: "trailing text" });
                }
                stack.push((i, Vec::new()));
                i += 1;
            }
            b']' => {
                let Some((at, items)) = stack.pop() else { return Err(WordRefusal { at: i, what: "unexpected ]" }) };
                let n = Node::List(at, items);
                match stack.last_mut() {
                    Some(top) => top.1.push(n),
                    None => done = Some(n),
                }
                i += 1;
            }
            _ => {
                let st = i;
                while i < b.len() && !matches!(b[i], b' ' | b'\t' | b'[' | b']') {
                    if matches!(b[i], b'"' | b'#' | b'=') {
                        return Err(WordRefusal { at: i, what: "bad character" });
                    }
                    i += 1;
                }
                match stack.last_mut() {
                    Some(top) => top.1.push(Node::Word(st, &s[st..i])),
                    None => return Err(WordRefusal { at: st, what: "trailing text" }),
                }
            }
        }
    }
    if let Some((at, _)) = stack.last() {
        return Err(WordRefusal { at: *at, what: "unclosed [" });
    }
    done.ok_or(WordRefusal { at: s.len(), what: "expected [" })
}

struct R<'a> {
    ent: &'a dyn Fn(&str) -> Option<EntityId>,
}

fn list<'n, 's>(n: &'n Node<'s>) -> Result<(usize, &'n [Node<'s>]), WordRefusal> {
    match n {
        Node::List(at, xs) => Ok((*at, xs)),
        Node::Word(at, _) => Err(WordRefusal { at: *at, what: "expected [" }),
    }
}

fn word<'s>(n: &Node<'s>) -> Result<(usize, &'s str), WordRefusal> {
    match n {
        Node::Word(at, w) => Ok((*at, *w)),
        Node::List(at, _) => Err(WordRefusal { at: *at, what: "expected a word" }),
    }
}

fn tag<'s>(n: &Node<'s>) -> Result<(usize, &'s str), WordRefusal> {
    let (at, xs) = list(n)?;
    match xs.first() {
        Some(x) => word(x),
        None => Err(WordRefusal { at, what: "empty list" }),
    }
}

fn op_of(n: &Node) -> Result<OpKind, WordRefusal> {
    let (at, w) = word(n)?;
    of_word(&OP_WORDS, w).ok_or(WordRefusal { at, what: "unknown op word" })
}

impl R<'_> {
    fn name4(&self, n: &Node) -> Result<Name, WordRefusal> {
        let (at, xs) = list(n)?;
        if xs.len() != 4 {
            return Err(WordRefusal { at, what: "arity" });
        }
        name4(&word(&xs[0])?, &word(&xs[1])?, &word(&xs[2])?, &word(&xs[3])?)
    }
    fn src(&self, n: &Node) -> Result<Source, WordRefusal> {
        let (at, t) = tag(n)?;
        let (_, xs) = list(n)?;
        let arity = |k: usize| if xs.len() == k { Ok(()) } else { Err(WordRefusal { at: n.at(), what: "arity" }) };
        if of_word(&OP_WORDS, t).is_some() {
            return Ok(Source::Name(self.name4(n)?));
        }
        match t {
            "swept" => {
                arity(3)?;
                let op = op_of(&xs[1])?;
                let (ea, ew) = word(&xs[2])?;
                let entity = (self.ent)(ew).ok_or(WordRefusal { at: ea, what: "unknown entity" })?;
                Ok(Source::Swept { op, entity })
            }
            "operand" => {
                arity(3)?;
                let (ka, kw) = word(&xs[1])?;
                let k = match kw {
                    "0" => 0,
                    "1" => 1,
                    _ => return Err(WordRefusal { at: ka, what: "operand index" }),
                };
                Ok(Source::Operand { k, of: Box::new(self.src(&xs[2])?) })
            }
            "blend" => {
                arity(3)?;
                Ok(Source::Blend { op: op_of(&xs[1])?, edge: Box::new(self.edge(&xs[2])?) })
            }
            "corner" => {
                arity(3)?;
                Ok(Source::Corner { op: op_of(&xs[1])?, vertex: Box::new(self.vertex(&xs[2])?) })
            }
            // VUGPATTERN (SR1350): k >= 1 (instance 0 is the original, written without a wrapper).
            "instance" => {
                arity(3)?;
                let (ka, kw) = word(&xs[1])?;
                if kw.is_empty() || !kw.bytes().all(|c| c.is_ascii_digit()) {
                    return Err(WordRefusal { at: ka, what: "bad number" });
                }
                let k = kw.parse::<u32>().map_err(|_| WordRefusal { at: ka, what: "bad number" })?;
                if k == 0 {
                    return Err(WordRefusal { at: ka, what: "instance index" });
                }
                Ok(Source::Instance { k, of: Box::new(self.src(&xs[2])?) })
            }
            "mirror" => {
                arity(2)?;
                Ok(Source::Mirror { of: Box::new(self.src(&xs[1])?) })
            }
            // SHELL (SR1552)
            "inner" => {
                arity(2)?;
                Ok(Source::Inner { of: Box::new(self.src(&xs[1])?) })
            }
            "edge" | "vertex" | "piece" | "mouth" => Err(WordRefusal { at, what: "not a face source" }),
            _ => Err(WordRefusal { at, what: "unknown tag" }),
        }
    }
    fn edge(&self, n: &Node) -> Result<EdgeRef, WordRefusal> {
        let (at, t) = tag(n)?;
        if t != "edge" {
            return Err(WordRefusal { at, what: "expected edge" });
        }
        let (la, xs) = list(n)?;
        if xs.len() != 3 && xs.len() != 5 {
            return Err(WordRefusal { at: la, what: "arity" });
        }
        let mut faces = [self.src(&xs[1])?, self.src(&xs[2])?];
        faces.sort();
        let ends = if xs.len() == 5 {
            let mut e = [self.vertex(&xs[3])?, self.vertex(&xs[4])?];
            e.sort();
            Some(e)
        } else {
            None
        };
        Ok(EdgeRef { faces, ends })
    }
    fn vertex(&self, n: &Node) -> Result<VertexRef, WordRefusal> {
        let (at, t) = tag(n)?;
        if t != "vertex" {
            return Err(WordRefusal { at, what: "expected vertex" });
        }
        let (la, xs) = list(n)?;
        if xs.len() < 2 {
            return Err(WordRefusal { at: la, what: "empty ring" });
        }
        let mut ring = Vec::new();
        for x in &xs[1..] {
            ring.push(self.src(x)?);
        }
        least_rotation(&mut ring);
        Ok(VertexRef { ring })
    }
    /// VUGSTUDYLIFT (SR1386): `[piece <src> [touch <src> ..]]`, the ring read sorted with no repeats.
    fn piece(&self, n: &Node) -> Result<Ref, WordRefusal> {
        let (la, xs) = list(n)?;
        if xs.len() != 3 {
            return Err(WordRefusal { at: la, what: "arity" });
        }
        let of = self.src(&xs[1])?;
        let (ta, t) = tag(&xs[2])?;
        if t != "touch" {
            return Err(WordRefusal { at: ta, what: "expected touch" });
        }
        let (ra, ys) = list(&xs[2])?;
        if ys.len() < 2 {
            return Err(WordRefusal { at: ra, what: "empty ring" });
        }
        let mut ring = Vec::new();
        for y in &ys[1..] {
            ring.push(self.src(y)?);
        }
        ring.sort();
        ring.dedup();
        Ok(Ref::Piece { of, ring })
    }
    /// MOUTH (SR1633): `[mouth <1|2> [edge <src> <src>]]`.
    fn mouth(&self, n: &Node) -> Result<Ref, WordRefusal> {
        let (la, xs) = list(n)?;
        if xs.len() != 3 {
            return Err(WordRefusal { at: la, what: "arity" });
        }
        let w = word(&xs[1])?;
        let k = number(&w)?;
        if k != 1 && k != 2 {
            return Err(WordRefusal { at: w.0, what: "a hole has mouths 1 and 2" });
        }
        let edge = self.edge(&xs[2])?;
        if edge.ends.is_some() {
            return Err(WordRefusal { at: xs[2].at(), what: "a mouth is named by its two faces alone" });
        }
        Ok(Ref::Mouth { k, edge })
    }
    fn reference(&self, n: &Node) -> Result<Ref, WordRefusal> {
        let (at, t) = tag(n)?;
        if of_word(&OP_WORDS, t).is_some() {
            return Ok(Ref::Name(self.name4(n)?));
        }
        match t {
            "edge" => Ok(Ref::Edge(self.edge(n)?)),
            "vertex" => Ok(Ref::Vertex(self.vertex(n)?)),
            "piece" => self.piece(n), // VUGSTUDYLIFT (SR1386)
            "mouth" => self.mouth(n), // MOUTH (SR1633)
            "swept" | "operand" | "blend" | "corner" | "instance" | "mirror" | "inner" => Ok(Ref::Face(self.src(n)?)), // VUGPATTERN (SR1350); SHELL (SR1552): inner
            _ => Err(WordRefusal { at, what: "unknown tag" }),
        }
    }
}

fn decimal(e: EntityId) -> String {
    alloc::format!("{}", e.0)
}

fn from_decimal(w: &str) -> Option<EntityId> {
    if w.is_empty() || !w.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    w.parse::<u32>().ok().map(EntityId)
}

impl Ref {
    /// The word, the entity of a swept source written as its decimal `EntityId`.
    pub fn to_word(&self) -> String {
        self.to_word_with(&decimal)
    }

    /// The word, the entity of a swept source spelled by `ent` (a word of doc_core's id charset: D2 passes its text id).
    pub fn to_word_with(&self, ent: &dyn Fn(EntityId) -> String) -> String {
        let mut w = W { out: String::new(), ent };
        match self {
            Ref::Name(n) => w.src(&Source::Name(*n)),
            Ref::Face(s) => w.src(s),
            Ref::Edge(e) => w.edge(e),
            Ref::Vertex(v) => w.vertex(v),
            Ref::Piece { of, ring } => {
                w.out.push_str("[piece ");
                w.src(of);
                w.out.push_str(" [touch");
                for s in ring {
                    w.out.push(' ');
                    w.src(s);
                }
                w.out.push_str("]]");
            }
            Ref::Mouth { k, edge } => {
                w.out.push_str(&alloc::format!("[mouth {k} "));
                w.edge(edge);
                w.out.push(']');
            }
        }
        w.out
    }

    /// The reference a word names, a swept source's entity read as a decimal `EntityId`.
    pub fn from_word(s: &str) -> Result<Ref, WordRefusal> {
        Self::from_word_with(s, &from_decimal)
    }

    /// The reference a word names, a swept source's entity read by `ent` (`None` refuses "unknown entity").
    pub fn from_word_with(s: &str, ent: &dyn Fn(&str) -> Option<EntityId>) -> Result<Ref, WordRefusal> {
        let t = tree(s)?;
        R { ent }.reference(&t)
    }

    fn kind(&self) -> Option<RefKind> {
        match self {
            Ref::Name(_) => None,
            Ref::Face(_) | Ref::Piece { .. } => Some(RefKind::Face),
            Ref::Edge(_) | Ref::Mouth { .. } => Some(RefKind::Edge),
            Ref::Vertex(_) => Some(RefKind::Vertex),
        }
    }
}

// ---- references on a Brep ----

/// The adjacency one reference computation needs: each edge's co-edges and each co-edge's successor in its loop.
struct Adj {
    uses: Vec<Vec<u32>>,
    next: Vec<u32>,
}

impl Adj {
    fn of(b: &Brep) -> Adj {
        let mut uses = alloc::vec![Vec::new(); b.edges.len()];
        let mut next = alloc::vec![u32::MAX; b.coedges.len()];
        for (ci, c) in b.coedges.iter().enumerate() {
            if let Some(u) = uses.get_mut(c.edge as usize) {
                u.push(ci as u32);
            }
        }
        for l in &b.loops {
            let n = l.coedges.len();
            for k in 0..n {
                if let Some(x) = next.get_mut(l.coedges[k] as usize) {
                    *x = l.coedges[(k + 1) % n];
                }
            }
        }
        Adj { uses, next }
    }
}

fn face_of(b: &Brep, ce: u32) -> Option<u32> {
    let c = b.coedges.get(ce as usize)?;
    let f = b.loops.get(c.loop_ as usize)?.face;
    if (f as usize) < b.faces.len() { Some(f) } else { None }
}

/// VUGMERGEEDGE (SR1348), the lift rule: whether `face` answers to source `s` (its own `src`, or a part merged into it).
pub fn answers(face: &Face, s: &Source) -> bool {
    face.src == *s || face.also.contains(s)
}

/// VUGSTUDYLIFT (SR1386): a source with every OUTER `[operand 0 ..]` peeled off (operand 0 is the body a boolean
/// combined into; `[operand 1 ..]` and every inner wrapper stay).
pub fn strip0(mut s: &Source) -> &Source {
    while let Source::Operand { k: 0, of } = s {
        s = of;
    }
    s
}

/// VUGSTUDYLIFT (SR1386): whether `face` answers `s` once both are peeled by [`strip0`] (its `src`, or a merged part).
fn lifts(face: &Face, s: &Source) -> bool {
    let t = strip0(s);
    strip0(&face.src) == t || face.also.iter().any(|a| strip0(a) == t)
}

/// VUGSTUDYLIFT (SR1386): whether `face` is of the body's own lineage (its source, peeled, is no tool's `[operand k ..]`).
/// SHELL (SR1552): nor a shell's inside copy (`[inner ..]`), so an index word names the outside face it was copied from.
fn lineage(face: &Face) -> bool {
    !matches!(strip0(&face.src), Source::Operand { .. } | Source::Inner { .. })
}

/// VUGSTUDYLIFT (SR1386): a ring peeled, sorted, with no repeats (the form two rings are compared in).
fn peeled(ring: &[Source]) -> Vec<&Source> {
    let mut v: Vec<&Source> = ring.iter().map(strip0).collect();
    v.sort();
    v.dedup();
    v
}

/// EDGE-LIFT (SR1631): a vertex's ring with each source peeled by [`strip0`], in its least rotation again.
fn peel_ring(v: &VertexRef) -> VertexRef {
    let mut ring: Vec<Source> = v.ring.iter().map(|s| strip0(s).clone()).collect();
    least_rotation(&mut ring);
    VertexRef { ring }
}

fn src_of(b: &Brep, ce: u32) -> Option<&Source> {
    face_of(b, ce).map(|f| &b.faces[f as usize].src)
}

fn ends_of(b: &Brep, ce: u32) -> Option<(u32, u32)> {
    let c = b.coedges.get(ce as usize)?;
    let e = b.edges.get(c.edge as usize)?;
    Some(if c.reversed { (e.v[1], e.v[0]) } else { (e.v[0], e.v[1]) })
}

impl Brep {
    fn vid(&self, v: u32) -> Id {
        self.vertices.get(v as usize).map(|x| x.id).unwrap_or(Id(0))
    }

    /// The sorted source pair of an edge's two co-edges' faces.
    fn pair(&self, adj: &Adj, e: u32) -> Result<[Source; 2], NameRefusal> {
        let bad = || NameRefusal::NotManifold { vertex: self.vid(self.edges[e as usize].v[0]) };
        let us = adj.uses.get(e as usize).ok_or(NameRefusal::NoSuch { kind: RefKind::Edge })?;
        if us.len() != 2 {
            return Err(bad());
        }
        let a = src_of(self, us[0]).ok_or_else(bad)?.clone();
        let c = src_of(self, us[1]).ok_or_else(bad)?.clone();
        let mut p = [a, c];
        p.sort();
        Ok(p)
    }

    /// VUGMERGEEDGE (SR1348): whether edge `e`'s two faces answer the pair's two sources, in either order (with every
    /// `also` empty this is exactly `pair(e) == faces`, the sorted pair).
    fn pair_answers(&self, adj: &Adj, e: u32, faces: &[Source; 2]) -> bool {
        let Some(us) = adj.uses.get(e as usize) else { return false };
        if us.len() != 2 {
            return false;
        }
        let (Some(a), Some(b)) = (face_of(self, us[0]), face_of(self, us[1])) else { return false };
        let (fa, fb) = (&self.faces[a as usize], &self.faces[b as usize]);
        (answers(fa, &faces[0]) && answers(fb, &faces[1])) || (answers(fa, &faces[1]) && answers(fb, &faces[0]))
    }

    /// EDGE-LIFT (SR1631): [`Brep::pair_answers`] with both sides peeled ([`lifts`]).
    fn pair_lifts(&self, adj: &Adj, e: u32, faces: &[Source; 2]) -> bool {
        let Some([a, b]) = adj.uses.get(e as usize).and_then(|u| <[u32; 2]>::try_from(u.as_slice()).ok()) else { return false };
        let (Some(a), Some(b)) = (face_of(self, a), face_of(self, b)) else { return false };
        let (fa, fb) = (&self.faces[a as usize], &self.faces[b as usize]);
        (lifts(fa, &faces[0]) && lifts(fb, &faces[1])) || (lifts(fa, &faces[1]) && lifts(fb, &faces[0]))
    }

    /// The ring of vertex `v`: from a co-edge ending at v, the next co-edge of its loop (leaving v), then that edge's
    /// other co-edge (ending at v again), until the walk returns; every co-edge ending at v must be visited.
    fn ring(&self, adj: &Adj, v: u32) -> Result<VertexRef, NameRefusal> {
        let bad = NameRefusal::NotManifold { vertex: self.vid(v) };
        let incoming: Vec<u32> =
            (0..self.coedges.len() as u32).filter(|&c| ends_of(self, c).map(|x| x.1) == Some(v)).collect();
        let Some(&start) = incoming.first() else { return Err(bad) };
        let mut seen: Vec<u32> = Vec::new();
        let mut ring = Vec::new();
        let mut cur = start;
        loop {
            if seen.contains(&cur) || seen.len() > incoming.len() {
                return Err(bad);
            }
            seen.push(cur);
            ring.push(src_of(self, cur).ok_or(bad.clone())?.clone());
            let n = *adj.next.get(cur as usize).ok_or(bad.clone())?;
            if ends_of(self, n).map(|x| x.0) != Some(v) {
                return Err(bad);
            }
            let e = self.coedges[n as usize].edge;
            let us = adj.uses.get(e as usize).ok_or(bad.clone())?;
            if us.len() != 2 {
                return Err(bad);
            }
            let t = if us[0] == n { us[1] } else { us[0] };
            if ends_of(self, t).map(|x| x.1) != Some(v) {
                return Err(bad);
            }
            cur = t;
            if cur == start {
                break;
            }
        }
        if seen.len() != incoming.len() {
            return Err(bad);
        }
        least_rotation(&mut ring);
        Ok(VertexRef { ring })
    }

    fn ends(&self, adj: &Adj, e: u32) -> Result<[VertexRef; 2], NameRefusal> {
        let ed = self.edges.get(e as usize).ok_or(NameRefusal::NoSuch { kind: RefKind::Edge })?;
        let mut x = [self.ring(adj, ed.v[0])?, self.ring(adj, ed.v[1])?];
        x.sort();
        Ok(x)
    }

    /// The minimal edge reference: the face pair, plus the end rings when another edge has the same pair.
    fn edge_key_in(&self, adj: &Adj, e: u32) -> Result<EdgeRef, NameRefusal> {
        let faces = self.pair(adj, e)?;
        let shared = (0..self.edges.len() as u32).filter(|&i| i != e && self.pair(adj, i).ok().as_ref() == Some(&faces)).count();
        if shared == 0 {
            return Ok(EdgeRef { faces, ends: None });
        }
        Ok(EdgeRef { faces, ends: Some(self.ends(adj, e)?) })
    }

    /// The edge reference of slot `e` (fillet.rs names a blend by the edge it replaced through this).
    pub(crate) fn edge_key(&self, e: u32) -> Result<EdgeRef, NameRefusal> {
        let adj = Adj::of(self);
        let k = self.edge_key_in(&adj, e)?;
        self.minted(RefKind::Edge, e, self.resolve_edge_in(&adj, &Ref::Edge(k.clone())))?;
        Ok(k)
    }

    /// The vertex reference of slot `v` (fillet.rs names a corner patch by the vertex it replaced through this).
    pub(crate) fn vertex_key(&self, v: u32) -> Result<VertexRef, NameRefusal> {
        if v as usize >= self.vertices.len() {
            return Err(NameRefusal::NoSuch { kind: RefKind::Vertex });
        }
        let adj = Adj::of(self);
        let k = self.ring(&adj, v)?;
        self.minted(RefKind::Vertex, v, self.resolve_vertex_in(&adj, &Ref::Vertex(k.clone())))?;
        Ok(k)
    }

    /// A reference mints only when it resolves back to its own slot.
    fn minted(&self, kind: RefKind, slot: u32, got: Result<u32, NameRefusal>) -> Result<(), NameRefusal> {
        match got {
            Ok(s) if s == slot => Ok(()),
            Ok(_) => Err(NameRefusal::Ambiguous { kind, count: 2 }),
            Err(e) => Err(e),
        }
    }

    /// The persistent reference of face slot `face`: `Ref::Name` for a face with no source, else `Ref::Face`.
    /// `Ambiguous` when another face carries the same source (a boolean that split the face into pieces).
    pub fn face_ref(&self, face: u32) -> Result<Ref, NameRefusal> {
        let f = self.faces.get(face as usize).ok_or(NameRefusal::NoSuch { kind: RefKind::Face })?;
        let r = match &f.src {
            Source::Name(n) => Ref::Name(*n),
            s => Ref::Face(s.clone()),
        };
        self.minted(RefKind::Face, face, self.resolve_face(&r))?;
        Ok(r)
    }

    /// VUGSTUDYLIFT (SR1386): the sources of the faces face slot `face` shares an edge with (itself excluded), sorted,
    /// no repeats.
    fn touching(&self, adj: &Adj, face: u32) -> Vec<Source> {
        let mut ring: Vec<Source> = Vec::new();
        let Some(f) = self.faces.get(face as usize) else { return ring };
        for &lp in core::iter::once(&f.outer).chain(f.inner.iter()) {
            let Some(l) = self.loops.get(lp as usize) else { continue };
            for &ce in &l.coedges {
                let Some(c) = self.coedges.get(ce as usize) else { continue };
                for &u in adj.uses.get(c.edge as usize).map(|v| v.as_slice()).unwrap_or(&[]) {
                    if let Some(g) = face_of(self, u) {
                        if g != face {
                            ring.push(self.faces[g as usize].src.clone());
                        }
                    }
                }
            }
        }
        ring.sort();
        ring.dedup();
        ring
    }

    /// VUGSTUDYLIFT (SR1386): the piece word of face slot `face`: its source and the sources of the faces it shares an
    /// edge with. Minted only when it resolves back to the slot: two pieces of one source with the same ring (a
    /// symmetric split) are `Ambiguous`, neither is named.
    pub fn piece_ref(&self, face: u32) -> Result<Ref, NameRefusal> {
        let f = self.faces.get(face as usize).ok_or(NameRefusal::NoSuch { kind: RefKind::Face })?;
        let r = Ref::Piece { of: f.src.clone(), ring: self.touching(&Adj::of(self), face) };
        self.minted(RefKind::Face, face, self.resolve_face(&r))?;
        Ok(r)
    }

    /// The persistent reference of edge slot `edge`: the sources of the two faces that bound it (plus its end rings
    /// when the pair alone is shared); `Ambiguous` when even that is carried by another edge.
    pub fn edge_ref(&self, edge: u32) -> Result<Ref, NameRefusal> {
        if edge as usize >= self.edges.len() {
            return Err(NameRefusal::NoSuch { kind: RefKind::Edge });
        }
        match self.edge_key(edge) {
            Err(e @ NameRefusal::Ambiguous { .. }) => self.mouth_ref(edge).ok_or(e), // MOUTH (SR1633)
            k => k.map(Ref::Edge),
        }
    }

    /// MOUTH (SR1633): which mouth of its hole edge `e` is, 1 or 2 along the hole wall's own axis; None for any other edge.
    fn mouth_of(&self, adj: &Adj, e: u32) -> Option<u32> {
        let (hole, r, far) = match &self.edges.get(e as usize)?.curve {
            Curve::CylCyl(c) => (c.f, c.r, c.far),
            Curve::ConeCyl(c) if c.span.is_none() => (c.f, c.r, c.far), // CONE-CYL (SR1665): a round hole's two mouths in a taper
            // SPOKE (SR1755): through a rounding the same; a hole through a whole ring opens it four times, and none of the four has a word.
            Curve::Spoke(c) => (c.f, c.r, c.far),
            Curve::Lean(c) => (c.f, c.r, !c.enters), // SLANTED-ROUND (SR1813): in at one mouth and out at the other
            _ => return None,
        };
        let wall = adj.uses.get(e as usize)?.iter().filter_map(|&u| face_of(self, u)).find_map(|f| match self.faces[f as usize].surface {
            Surface::Cylinder { f, r: w } if w == r && libm::fabs(f.z.dot(hole.z)) > 0.5 && f.z.cross(hole.z).mag() < 1e-6 => Some(f),
            _ => None,
        })?;
        Some(if far == (wall.z.dot(hole.z) > 0.0) { 2 } else { 1 })
    }

    fn mouth_ref(&self, e: u32) -> Option<Ref> {
        let adj = Adj::of(self);
        let r = Ref::Mouth { k: self.mouth_of(&adj, e)?, edge: EdgeRef { faces: self.pair(&adj, e).ok()?, ends: None } };
        (self.resolve_edge_in(&adj, &r) == Ok(e)).then_some(r)
    }

    /// The persistent reference of vertex slot `vertex`: the ring of face sources around it.
    pub fn vertex_ref(&self, vertex: u32) -> Result<Ref, NameRefusal> {
        self.vertex_key(vertex).map(Ref::Vertex)
    }

    /// The persistent reference of the entity carrying `id` (`Brep::find` searches vertices, edges, then faces; an Id
    /// none carries is `NoSuch { kind: Face }`, the last kind searched).
    pub fn ref_of(&self, id: Id) -> Result<Ref, NameRefusal> {
        match self.find(id) {
            Some(Entity::Vertex(v)) => self.vertex_ref(v),
            Some(Entity::Edge(e)) => self.edge_ref(e),
            Some(Entity::Face(f)) => self.face_ref(f),
            None => Err(NameRefusal::NoSuch { kind: RefKind::Face }),
        }
    }

    fn wrong(want: RefKind, r: &Ref) -> NameRefusal {
        NameRefusal::WrongKind { want, got: r.kind().unwrap_or(want) }
    }

    fn one(kind: RefKind, hits: Vec<u32>) -> Result<u32, NameRefusal> {
        match hits.len() {
            1 => Ok(hits[0]),
            0 => Err(NameRefusal::NoSuch { kind }),
            n => Err(NameRefusal::Ambiguous { kind, count: n as u32 }),
        }
    }

    /// Every source named must be on some face of this body, by the reading `on`; the first missing (in sorted order) is gone.
    fn present<'a>(&self, srcs: impl Iterator<Item = &'a Source>, on: fn(&Face, &Source) -> bool) -> Result<(), NameRefusal> {
        let mut missing: Vec<&Source> = srcs.filter(|s| !self.faces.iter().any(|f| on(f, s))).collect();
        missing.sort();
        match missing.first() {
            Some(s) => Err(NameRefusal::SourceGone { src: (*s).clone() }),
            None => Ok(()),
        }
    }

    /// The face slot a reference names, or the refusal by name: exactly one of [`Brep::face_matches`].
    pub fn resolve_face(&self, r: &Ref) -> Result<u32, NameRefusal> {
        Self::one(RefKind::Face, self.face_matches(r)?)
    }

    /// VUGSTUDYLIFT (SR1386): the face slots a source names, strict (they answer it), else lifted ([`lifts`]); none is
    /// `SourceGone` naming the source as written.
    fn source_matches(&self, s: &Source) -> Result<Vec<u32>, NameRefusal> {
        let n = self.faces.len() as u32;
        let strict: Vec<u32> = (0..n).filter(|&i| answers(&self.faces[i as usize], s)).collect();
        if !strict.is_empty() {
            return Ok(strict);
        }
        let lifted: Vec<u32> = (0..n).filter(|&i| lifts(&self.faces[i as usize], s)).collect();
        if lifted.is_empty() { Err(NameRefusal::SourceGone { src: s.clone() }) } else { Ok(lifted) }
    }

    /// VUGSTUDYLIFT (SR1386): every face slot a face reference names under the rule in the module doc (the table): one
    /// is the face [`Brep::resolve_face`] gives, several are the pieces a fix card offers; `SourceGone` when its source
    /// is on no face, `WrongKind` for an edge or vertex reference.
    pub fn face_matches(&self, r: &Ref) -> Result<Vec<u32>, NameRefusal> {
        let n = self.faces.len() as u32;
        match r {
            Ref::Name(nm) => {
                let all: Vec<u32> = (0..n).filter(|&i| self.faces[i as usize].name == *nm).collect();
                if all.len() > 1 {
                    let own: Vec<u32> = all.iter().copied().filter(|&i| lineage(&self.faces[i as usize])).collect();
                    if !own.is_empty() {
                        return Ok(own);
                    }
                }
                Ok(all)
            }
            Ref::Face(s) => self.source_matches(s),
            Ref::Piece { of, ring } => {
                let want = peeled(ring);
                let adj = Adj::of(self);
                Ok(self.source_matches(of)?.into_iter().filter(|&i| peeled(&self.touching(&adj, i)) == want).collect())
            }
            _ => Err(Self::wrong(RefKind::Face, r)),
        }
    }

    /// The edge slot a reference names, or the refusal by name.
    pub fn resolve_edge(&self, r: &Ref) -> Result<u32, NameRefusal> {
        let adj = Adj::of(self);
        self.resolve_edge_in(&adj, r)
    }

    fn resolve_edge_in(&self, adj: &Adj, r: &Ref) -> Result<u32, NameRefusal> {
        Self::one(RefKind::Edge, self.edges_in(adj, r)?)
    }

    /// RIM-OPENED (LEDGER SR1752): every edge slot a reference names, where [`Brep::resolve_edge`] wants the one: none, or the arcs of a rim.
    pub fn edges_of(&self, r: &Ref) -> Vec<u32> {
        self.edges_in(&Adj::of(self), r).unwrap_or_default()
    }

    /// RIM-OPENED (SR1752): the word of the whole rim that edge `e` is one of several arcs of: its two faces, no ends. None where that word
    /// names another edge too.
    pub fn rim_ref(&self, e: u32, tol: geom_core::Tol) -> Option<Ref> {
        let rim = crate::fillet::rim_of(self, self.edges.get(e as usize)?.id, tol);
        let r = Ref::Edge(EdgeRef { faces: self.pair(&Adj::of(self), e).ok()?, ends: None });
        (rim.len() > 1 && self.edges_of(&r).iter().all(|&x| rim.contains(&self.edges[x as usize].id))).then_some(r)
    }

    /// SEAM-SPLIT-RIM (LEDGER SR1931): the word of the whole closed edge that edge `e` is a nameless piece of ([`crate::fillet::turn_of`]): its two faces, no
    /// ends. None where that word names an edge that is no piece of it.
    pub fn turn_ref(&self, e: u32, tol: geom_core::Tol) -> Option<Ref> {
        let turn = crate::fillet::turn_of(self, self.edges.get(e as usize)?.id, tol);
        let r = Ref::Edge(EdgeRef { faces: self.pair(&Adj::of(self), e).ok()?, ends: None });
        let of = self.edges_of(&r);
        (turn.len() > 1 && of.len() == turn.len() && of.iter().all(|&x| turn.contains(&self.edges[x as usize].id))).then_some(r)
    }

    /// The edges a reference names, by its readings in turn; an edge word's missing face is the refusal.
    fn edges_in(&self, adj: &Adj, r: &Ref) -> Result<Vec<u32>, NameRefusal> {
        match r {
            Ref::Name(n) => Ok(self.edges_named(*n).collect()),
            Ref::Edge(k) => {
                let mut named: Vec<&Source> = k.faces.iter().collect();
                if let Some(ends) = &k.ends {
                    named.extend(ends.iter().flat_map(|v| v.ring.iter()));
                }
                let mut hits: Vec<u32> = Vec::new();
                if self.present(named.iter().copied(), answers).is_ok() {
                    hits = (0..self.edges.len() as u32)
                        .filter(|&i| self.pair_answers(adj, i, &k.faces))
                        .filter(|&i| match &k.ends {
                            None => true,
                            Some(e) => self.ends(adj, i).ok().as_ref() == Some(e),
                        })
                        .collect();
                }
                // EDGE-LIFT (SR1631): no edge by the word as it stands: the face rule's second reading ([`lifts`]), so an edge word
                // written before a boolean names its edge after it; an edge the boolean cut in two is `Ambiguous` with its count.
                if hits.is_empty() {
                    let want = k.ends.as_ref().map(|e| e.clone().map(|v| peel_ring(&v)));
                    hits = (0..self.edges.len() as u32)
                        .filter(|&i| self.pair_lifts(adj, i, &k.faces))
                        .filter(|&i| match &want {
                            None => true,
                            Some([a, b]) => self.ends(adj, i).is_ok_and(|e| {
                                let e = e.map(|v| peel_ring(&v));
                                (e[0] == *a && e[1] == *b) || (e[0] == *b && e[1] == *a)
                            }),
                        })
                        .collect();
                }
                if hits.is_empty() {
                    self.present(named.into_iter(), lifts)?; // the face that is gone by both readings, not one a boolean renamed
                }
                Ok(hits)
            }
            // MOUTH (SR1633): the faces by the edge word's two readings, then the hole's own side.
            Ref::Mouth { k, edge } => {
                let by = |on: &dyn Fn(u32) -> bool| -> Vec<u32> { (0..self.edges.len() as u32).filter(|&i| on(i) && self.mouth_of(adj, i) == Some(*k)).collect() };
                let mut hits = by(&|i| self.pair_answers(adj, i, &edge.faces));
                if hits.is_empty() {
                    hits = by(&|i| self.pair_lifts(adj, i, &edge.faces));
                }
                if hits.is_empty() {
                    self.present(edge.faces.iter(), lifts)?;
                }
                Ok(hits)
            }
            _ => Err(Self::wrong(RefKind::Edge, r)),
        }
    }

    /// The vertex slot a reference names, or the refusal by name.
    pub fn resolve_vertex(&self, r: &Ref) -> Result<u32, NameRefusal> {
        let adj = Adj::of(self);
        self.resolve_vertex_in(&adj, r)
    }

    fn resolve_vertex_in(&self, adj: &Adj, r: &Ref) -> Result<u32, NameRefusal> {
        match r {
            Ref::Name(n) => Self::one(RefKind::Vertex, (0..self.vertices.len() as u32).filter(|&i| self.vertices[i as usize].name == *n).collect()),
            Ref::Vertex(k) => {
                self.present(k.ring.iter(), answers)?;
                let hits = (0..self.vertices.len() as u32).filter(|&i| self.ring(adj, i).ok().as_ref() == Some(k)).collect();
                Self::one(RefKind::Vertex, hits)
            }
            _ => Err(Self::wrong(RefKind::Vertex, r)),
        }
    }
}
