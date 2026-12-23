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
        HeatAnswer { drawn: t.side_by_side(), lines: t.lines(&names, &metals), temperatures: t, coarse: None }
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

/// One body's stress study, warmed by its heat first.
pub(super) fn run_one(s: &StudyOut, st: &Study, w: Watch) -> Result<(StudyResult, Option<HeatAnswer>), FeaError> {
    let heat = of_one(s, st, w)?;
    let mut x = st.clone();
    x.heat = heat.as_ref().map(|h| h.temperatures.whole());
    let mut r = fea_core::run_watched(&x, w)?;
    r.cost.bytes = r.cost.bytes.max(heat.as_ref().map_or(0, |h| h.temperatures.bytes));
    Ok((r, heat))
}

/// [`run_one`] of the glued bodies.
pub(super) fn run_several(s: &StudyOut, st: &fea_core::bonded::BondedStudy, w: Watch) -> Result<(fea_core::bonded::BondedResult, Option<HeatAnswer>), FeaError> {
    let heat = of_several(s, st, w)?;
    let mut x = st.clone();
    x.heat = heat.as_ref().map(|h| &h.temperatures);
    let mut r = fea_core::bonded::run_watched(&x, w)?;
    r.cost.bytes = r.cost.bytes.max(heat.as_ref().map_or(0, |h| h.temperatures.bytes));
    Ok((r, heat))
}
