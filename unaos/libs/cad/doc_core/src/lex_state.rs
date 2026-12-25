//! What the reader knows so far, moved whole from lex.rs (SR2025, a pure move under the file cap).
//! Every id declared and its kind, the bodies and what consumed them, and what a reference may name.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Sketch,
    Entity,
    Constraint,
    Feature,
    Machine,
    Op,
    Scan,
    /// VUGDOCPARAM (SR1334)
    Param,
    /// VUGSTUDY (SR1370): a `material`, a `study`, and a support, a load or a thread (named by nothing).
    Material,
    Study,
    Analysis,
}

impl Kind {
    /// DEBUG-NAMES (SR1758): what a person calls it.
    pub(super) fn words(self) -> &'static str {
        match self {
            Kind::Sketch => "a sketch",
            Kind::Entity => "a point, a line, a circle or an arc",
            Kind::Constraint => "a sketch's rule",
            Kind::Feature => "a body or a step on one",
            Kind::Machine => "a machine",
            Kind::Op => "a machining step",
            Kind::Scan => "a scan",
            Kind::Param => "a param",
            Kind::Material => "a material",
            Kind::Study => "a study",
            Kind::Analysis => "a support, a load, a contact or a thread",
        }
    }
}

pub(super) struct State {
    /// Every declared id: its kind and, for an entity or constraint, its sketch.
    pub(super) decls: BTreeMap<String, (Kind, Option<String>)>,
    pub(super) machine: bool,
    pub(super) stock: bool,
    pub(super) setup: bool,
    /// MAKE-SIDES (SR1964): a `side` line was read, and its machine line not yet.
    pub(super) side: bool,
    pub(super) fresh: bool,
    /// VUGDOCPHOTOREF (SR652): a `photo` statement was read (one per document).
    pub(super) photo: bool,
    /// VUGDOCBOOL (SR1332): every body (opened by an extrude / revolve with `as=new`, or a boolean) and the boolean that
    /// consumed it, if one did.
    pub(super) bodies: BTreeMap<String, Option<String>>,
    /// VUGDOCPARAM (SR1334): each param's value so far, and the overrides a [`crate::replay_with`] re-read carries.
    pub(super) params: BTreeMap<String, f64>,
    pub(super) overrides: BTreeMap<String, f64>,
    /// VUGDOCNAMES (SR1339): each entity id and the index of the statement that declared it (replay's `EntityId`), and
    /// the index of the statement being read.
    pub(super) ents: BTreeMap<String, u32>,
    pub(super) at: u32,
    /// VUGPATTERN (SR1351): each combining extrude / revolve and the body it combines into (what a pattern's `of=` may
    /// name), and the header's `lin` (an integer slot's whole-number band).
    pub(super) combining: BTreeMap<String, String>,
    pub(super) lin: f64,
    /// VUGSTUDY (SR1370): each body's material (body -> (material statement id, library id)), and the bodies a new body
    /// was made from (a boolean's `a` and `b`, a new mirror's `of`): what `NoMaterial` names.
    pub(super) materials: BTreeMap<String, (String, String)>,
    /// FEA-BONDED-KINDS (SR1706): each frequency or buckling study and its kind's word (what a `contact` of it is refused by).
    pub(super) kinds: BTreeMap<String, &'static str>,
    /// FEA-FATIGUE (SR1732): the studies with a `cycle=`.
    pub(super) cycled: Vec<String>,
    /// FEA-BOLT (SR1843): the contacts of those studies, the studies in steps, and what of a study stands while the rest swings: whether
    /// they go together is known when all is read ([`State::settled`]).
    pub(super) touching: Vec<(String, String, u32, u32)>,
    pub(super) ordered: BTreeMap<String, (String, u32, u32)>,
    pub(super) standing: Vec<(String, String, u32, u32)>,
    /// FEA-CONDUCTION (SR1736): each study with a `heat`; with a temperature load, and with a contact, and that statement.
    pub(super) heated: Vec<String>,
    pub(super) heat_steps: BTreeMap<String, u32>, // SR1905
    pub(super) warmed: BTreeMap<String, String>,
    pub(super) sources: BTreeMap<String, Vec<String>>,
}

impl State {
    /// FEA-BOLT (SR1843): what only the whole text can say: a swinging study with a contact is one in steps, and there nothing is marked to stand.
    pub(super) fn settled(&self) -> Result<(), Refusal> {
        for (study, contact, line, col) in &self.touching {
            if !self.ordered.contains_key(study) {
                return Err(Refusal { line: *line, col: *col, what: What::ContactOnCycle { study: study.clone(), contact: contact.clone() } });
            }
        }
        for (study, item, line, col) in &self.standing {
            if self.ordered.contains_key(study) {
                return Err(Refusal { line: *line, col: *col, what: What::SwingInSteps { study: study.clone(), item: item.clone() } });
            }
        }
        for (study, (item, line, col)) in &self.ordered {
            if let Some(kind) = self.kinds.get(study) {
                return Err(Refusal { line: *line, col: *col, what: What::StepOnKind { study: study.clone(), kind: kind.to_string(), item: item.clone() } });
            }
        }
        Ok(())
    }

    pub(super) fn declare(&mut self, id: (String, u32), line: u32, kind: Kind, sketch: Option<String>) -> Result<String, Refusal> {
        if self.decls.contains_key(&id.0) {
            return Err(Refusal { line, col: id.1, what: What::DuplicateId(id.0) });
        }
        self.decls.insert(id.0.clone(), (kind, sketch));
        Ok(id.0)
    }

    /// DEBUG-NAMES (SR1758): the refusal of `name`, declared as something else than `want`.
    pub(super) fn wrong(&self, name: &str, want: &'static str) -> What {
        // A step on a body is not one: a cut, a fillet, a body a mirror joined in.
        let is = match self.decls.get(name) {
            Some((Kind::Feature, _)) if self.bodies.contains_key(name) => "a body",
            Some((Kind::Feature, _)) => "a step on a body",
            Some((k, _)) => k.words(),
            None => "something else",
        };
        What::WrongTarget(crate::Target { id: name.to_string(), is, want })
    }

    /// A reference to an earlier statement of kind `want` (`sketch=`, `on=`).
    pub(super) fn target(&self, v: &V, key: &str, line: u32, want: Kind) -> Result<String, Refusal> {
        let name = ref_word(v, key, line)?;
        match self.decls.get(name) {
            None => Err(Refusal { line, col: v.col, what: What::UnknownRef(name.to_string()) }),
            Some((k, _)) if *k != want => Err(Refusal { line, col: v.col, what: self.wrong(name, want.words()) }),
            Some(_) => Ok(name.to_string()),
        }
    }

    /// An entity of sketch `sk` named by `name` (at `col`).
    pub(super) fn entity_name(&self, name: &str, col: u32, line: u32, sk: &str) -> Result<String, Refusal> {
        match self.decls.get(name) {
            None => Err(Refusal { line, col, what: What::UnknownRef(name.to_string()) }),
            Some((Kind::Entity, Some(s))) if s == sk => Ok(name.to_string()),
            Some((Kind::Entity, _)) => Err(Refusal { line, col, what: What::CrossSketch(name.to_string()) }),
            Some(_) => Err(Refusal { line, col, what: self.wrong(name, Kind::Entity.words()) }),
        }
    }

    /// VUGDOCBOOL (SR1332): a body reference (`into=`, `a=`, `b=`): declared on an earlier line (`UnknownRef`), a body
    /// (`WrongTarget`), not consumed by an earlier boolean (`Consumed`).
    pub(super) fn body(&self, v: &V, key: &str, line: u32) -> Result<String, Refusal> {
        let name = ref_word(v, key, line)?;
        let at = |what| Err(Refusal { line, col: v.col, what });
        match (self.decls.contains_key(name), self.bodies.get(name)) {
            (false, _) => at(What::UnknownRef(name.to_string())),
            (true, None) => at(self.wrong(name, "a body")),
            (true, Some(Some(by))) => at(What::Consumed { body: name.to_string(), by: by.clone() }),
            (true, Some(None)) => Ok(name.to_string()),
        }
    }

    /// VUGDOCPARAM (SR1334): an expression's identifier: an earlier param's value (`UnknownRef` for an undeclared,
    /// later or self reference, `WrongTarget` for another kind of statement), at its column.
    pub(super) fn look(&self, name: &str, col: u32) -> Result<f64, Bad> {
        match self.decls.get(name) {
            None => Err((col, What::UnknownRef(name.to_string()))),
            Some((Kind::Param, _)) => Ok(self.params.get(name).copied().unwrap_or(0.0)),
            Some(_) => Err((col, self.wrong(name, Kind::Param.words()))),
        }
    }

    /// VUGPATTERN (SR1351): a pattern's `of=`: declared earlier (`UnknownRef`), a feature (`WrongTarget`), a combining
    /// extrude / revolve (`NotPatternable`), its body not consumed by a boolean since (`Consumed`).
    pub(super) fn pattern_of(&self, v: &V, line: u32) -> Result<String, Refusal> {
        let name = ref_word(v, "of", line)?;
        let at = |what| Err(Refusal { line, col: v.col, what });
        match self.decls.get(name) {
            None => at(What::UnknownRef(name.to_string())),
            Some((Kind::Feature, _)) => match self.combining.get(name) {
                None => at(What::NotPatternable(name.to_string())),
                Some(body) => match self.bodies.get(body) {
                    Some(Some(by)) => at(What::Consumed { body: body.clone(), by: by.clone() }),
                    _ => Ok(name.to_string()),
                },
            },
            Some(_) => at(self.wrong(name, "a cut, a join or a hole")),
        }
    }

    /// VUGSTUDY (SR1370): the materials of the bodies `body` was made from, recursively (a boolean of booleans), each
    /// (body, library id), in order; empty when none has one.
    pub(super) fn near_materials(&self, body: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let mut todo: Vec<String> = self.sources.get(body).cloned().unwrap_or_default();
        let mut seen: Vec<String> = Vec::new();
        while !todo.is_empty() {
            let b = todo.remove(0);
            if seen.contains(&b) {
                continue;
            }
            seen.push(b.clone());
            match self.materials.get(&b) {
                Some((_, lib)) => out.push((b, lib.clone())),
                None => todo.extend(self.sources.get(&b).cloned().unwrap_or_default()),
            }
        }
        out
    }

    pub(super) fn entity(&self, v: &V, key: &str, line: u32, sk: &str) -> Result<String, Refusal> {
        let name = ref_word(v, key, line)?;
        self.entity_name(name, v.col, line, sk)
    }

    pub(super) fn pref(&self, v: &V, key: &str, line: u32, sk: &str) -> Result<PRef, Refusal> {
        let Val::Word(w) = &v.val else {
            return Err(Refusal { line, col: v.col, what: What::BadValue { key: key.to_string() } });
        };
        let (base, suffix) = match w.split_once('.') {
            Some((b, s)) => (b, Some(s)),
            None => (w.as_str(), None),
        };
        if !valid_id(base) {
            return Err(Refusal { line, col: v.col, what: What::BadValue { key: key.to_string() } });
        }
        let id = self.entity_name(base, v.col, line, sk)?;
        match suffix {
            None => Ok(PRef::Point(id)),
            Some("centre") => Ok(PRef::Centre(id)),
            Some("start") => Ok(PRef::Start(id)),
            Some("end") => Ok(PRef::End(id)),
            Some(_) => Err(Refusal { line, col: v.col, what: What::BadValue { key: key.to_string() } }),
        }
    }
}
