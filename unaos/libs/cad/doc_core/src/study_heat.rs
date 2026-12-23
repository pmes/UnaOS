//! HEAT THROUGH A STUDY'S PART (FEA-CONDUCTION, LEDGER SR1736): the `heat` statements of a study solved on its mesh (fea_core
//! `heat`), before its stress, or alone when the study has neither supports nor loads.

use super::*;
use fea_core::Temperatures;

/// The temperatures of a study, with what a face says of them.
#[derive(Clone, Debug, PartialEq)]
pub struct HeatAnswer {
    pub temperatures: Temperatures,
    /// Per node of the mesh the face draws.
    pub drawn: Vec<f64>,
    /// fea_core's sentences, each heat by its statement's id.
    pub lines: Vec<String>,
    /// [`Temperatures::values`] on the coarser mesh, when one was checked.
    pub coarse: Option<[f64; 4]>,
}

impl HeatAnswer {
    fn new(s: &StudyOut, t: Temperatures) -> HeatAnswer {
        let names: Vec<String> = s.heats.iter().map(|h| h.0.id.clone()).collect();
        let mut metals: Vec<(String, &material_core::Material)> = Vec::new();
        for (lib, m) in core::iter::once((&s.lib, &s.material)).chain(s.others.iter().map(|p| (&p.lib, &p.material))) {
            if metals.iter().all(|x| x.0 != *lib) {
                metals.push((lib.clone(), m));
            }
        }
        let mut lines = t.lines(&names, &metals);
        let bodies = s.bodies();
        lines.extend(s.contacts.iter().zip(&t.joints).map(|((i, _), x)| x.words(&i.id, &x.bodies.map(|b| bodies[b].clone()))));
        lines.extend(s.heats.iter().zip(&t.faces).filter(|(h, _)| matches!(h.1, fea_core::Heat::Rest { .. })).map(|(h, n)| alloc::format!("heat {} is on the {n} faces no other heat names", h.0.id)));
        HeatAnswer { drawn: t.side_by_side(), lines, temperatures: t, coarse: None }
    }

    /// Beside a stress: the temperatures, how the stress takes them, and the coarser mesh's.
    pub fn stress_lines(&self) -> Vec<String> {
        let mut out = self.lines.clone();
        out.push(self.temperatures.stress_line(self.coarse));
        out.extend(self.coarse.map(|c| self.temperatures.check_line(c)));
        out.push(String::from("each factor of safety compares with the strength at room temperature; a lower strength when hot is not modelled"));
        out
    }
}

impl StudyOut {
    /// Only temperatures are asked for: heat, and nothing that holds or loads the part.
    pub fn heat_alone(&self) -> bool {
        !self.heats.is_empty() && self.supports.is_empty() && self.loads.is_empty()
    }

    fn just_heats(&self) -> Vec<(usize, fea_core::Heat)> {
        self.heat_on.iter().zip(&self.heats).map(|(&b, (_, h))| (b, h.clone())).collect()
    }
}

impl Solved {
    /// HEAT-JOINT (SR1798): the heat is worked out before the stress, over the whole of a shared face: said where some of it then opened.
    pub fn heat_over_gaps(&self) -> Vec<String> {
        let joints = self.heat.iter().flat_map(|h| &h.temperatures.joints);
        let opened = |c: &SolvedContact| 1.0 - c.answer.pressed / c.answer.area.max(f64::MIN_POSITIVE);
        self.contacts
            .iter()
            .zip(joints)
            .filter(|(c, j)| j.h.is_some() && opened(c) > 1e-9)
            .map(|(c, _)| {
                let share = fea_core::peak::percent(opened(c), false);
                alloc::format!("{share} of contact {} has opened, and heat was taken to cross there too: a gap holds it back, so what is behind it is hotter than said", c.id)
            })
            .collect()
    }
}

type Watch<'w> = &'w mut dyn FnMut(fea_core::Progress) -> bool;

/// One body's temperatures, when the study has heat.
pub(super) fn of_one(s: &StudyOut, st: &Study, w: Watch) -> Result<Option<HeatAnswer>, FeaError> {
    if s.heats.is_empty() {
        return Ok(None);
    }
    let heats: Vec<fea_core::Heat> = s.heats.iter().map(|h| h.1.clone()).collect();
    fea_core::temperatures(st, &heats, w).map(|t| Some(HeatAnswer::new(s, t)))
}

/// The glued bodies' temperatures, when the study has heat.
pub(super) fn of_several(s: &StudyOut, st: &fea_core::bonded::BondedStudy, w: Watch) -> Result<Option<HeatAnswer>, FeaError> {
    if s.heats.is_empty() {
        return Ok(None);
    }
    fea_core::bonded::temperatures(st, &s.just_heats(), w).map(|t| Some(HeatAnswer::new(s, t)))
}

/// What comes with a stress result `R`: the temperatures, and where some loads stand (SR1761) the answer to the swinging ones alone.
pub(super) struct With<R> {
    pub heat: Option<HeatAnswer>,
    pub swing: Option<R>,
}

/// One body's stress study, warmed by its heat first.
pub(super) fn run_one(s: &StudyOut, st: &Study, w: Watch) -> Result<(StudyResult, With<StudyResult>), FeaError> {
    let heat = of_one(s, st, w)?;
    let mut x = st.clone();
    x.heat = heat.as_ref().map(|h| h.temperatures.whole());
    let mut r = fea_core::run_watched(&x, w)?;
    let swing = if s.some_stand() {
        let mut y = fea_core::swinging(&x, &s.stands, &s.support_stands)?;
        let held = fea_core::kinds::result_bytes(&r);
        y.budget = x.budget.saturating_sub(held);
        let z = fea_core::run_watched(&y, w)?;
        r.cost.bytes = r.cost.bytes.max(held.saturating_add(z.cost.bytes));
        Some(z)
    } else {
        None
    };
    r.cost.bytes = r.cost.bytes.max(heat.as_ref().map_or(0, |h| h.temperatures.bytes));
    Ok((r, With { heat, swing }))
}

/// [`run_one`] of the glued bodies.
pub(super) fn run_several(s: &StudyOut, st: &fea_core::bonded::BondedStudy, w: Watch) -> Result<(fea_core::bonded::BondedResult, With<fea_core::bonded::BondedResult>), FeaError> {
    let heat = of_several(s, st, w)?;
    let mut x = st.clone();
    x.heat = heat.as_ref().map(|h| &h.temperatures);
    let mut r = fea_core::bonded::run_watched(&x, w)?;
    let swing = if s.some_stand() {
        let mut y = fea_core::swinging_bodies(&x, &s.stands, &s.support_stands)?;
        let held = r.bodies.iter().map(|b| fea_core::kinds::result_bytes(&b.result)).sum::<usize>();
        y.budget = x.budget.saturating_sub(held);
        let z = fea_core::bonded::run_watched(&y, w)?;
        r.cost.bytes = r.cost.bytes.max(held.saturating_add(z.cost.bytes));
        Some(z)
    } else {
        None
    };
    r.cost.bytes = r.cost.bytes.max(heat.as_ref().map_or(0, |h| h.temperatures.bytes));
    Ok((r, With { heat, swing }))
}
