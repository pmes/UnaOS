//! HEAT THROUGH A STUDY'S PART (FEA-CONDUCTION, LEDGER SR1736): the `heat` statements of a study solved on its mesh (fea_core
//! `heat`), before its stress, or alone when the study has neither supports nor loads.

use super::*;
use fea_core::Temperatures;
use fea_core::heat::warming::{self, Warming};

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
    /// FEA-WARMING (SR1800): how it got there, of a study with `time=` or `reach=`: then `temperatures` are those at the end, or (beside a
    /// stress) at the time the stress is highest.
    pub warming: Option<Way>,
    /// MATERIAL-HOT (SR1913): each body as it is judged.
    pub judged: Vec<Judged>,
}

/// FEA-WARMING (SR1800): the way to the end, and the stress along it.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    /// The times looked at (s) with the highest stress of each (MPa), in order; empty where nothing holds the part.
    pub stress: Vec<(f64, f64)>,
    /// The same highest stress, at the time it is highest, with steps twice as long.
    pub rough: Option<f64>,
    /// The end's time (s).
    pub end: f64,
}

impl Way {
    /// The highest: its place in [`Way::stress`].
    fn top(&self) -> Option<usize> {
        (0..self.stress.len()).max_by(|&i, &j| self.stress[i].1.total_cmp(&self.stress[j].1).then(j.cmp(&i)))
    }
    /// THE SENTENCES of the stress on the way: the highest, when, how closely the time was looked for, the end's, and the steps' own error.
    pub fn stress_lines(&self) -> Vec<String> {
        use fea_core::heat::warming::time_words as at;
        let Some(k) = self.top() else { return Vec::new() };
        let fig = |x: f64| fea_core::kinds::sig4(x);
        let ((t, most), last) = (self.stress[k], self.stress[self.stress.len() - 1]);
        let mut out = alloc::vec![if k + 1 == self.stress.len() {
            alloc::format!("the stress is still rising at the end, {}: the highest on the way is {} MPa, there; everything said of the stress is of that moment", at(t), fig(most))
        } else {
            alloc::format!("the highest stress on the way is {} MPa, {} after the heat began; at the end, {}, it is {} MPa. Everything said of the stress is of the moment it is highest", fig(most), at(t), at(last.0), fig(last.1))
        }];
        let near = |i: usize| alloc::format!("{} MPa at {}", fig(self.stress[i].1), at(self.stress[i].0));
        let beside = match (k.checked_sub(1), k + 1 < self.stress.len()) {
            (Some(b), true) => alloc::format!("it was {} and {}: the true highest is between those two, and no more is known of when", near(b), near(k + 1)),
            (None, true) => alloc::format!("it was {} the next time: the true highest may be before the first time looked at, {}", near(k + 1), at(t)),
            (Some(b), false) => alloc::format!("it was {} the time before", near(b)),
            (None, false) => String::from("one time was looked at"),
        };
        out.push(alloc::format!("looked at {} times; {beside}", self.stress.len()));
        if let Some(x) = self.rough {
            out.push(alloc::format!("with every step of the time twice as long it is {} MPa there ({} away)", fig(x), fea_core::peak::percent(((x - most) / most.max(f64::MIN_POSITIVE)).abs(), true)));
        }
        out
    }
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
        let judged = s.judged(Some(&t));
        let mut lines = t.lines(&names, &metals);
        let bodies = s.bodies();
        lines.extend(s.contacts.iter().zip(&t.joints).map(|((i, _), x)| x.words(&i.id, &x.bodies.map(|b| bodies[b].clone()))));
        lines.extend(t.turns.map(|u| alloc::format!("the temperatures and what presses the contacts were worked out in turns, {} of them, until they agreed: the last moved no temperature by more than {} of their range and no pressure by more than {} of the highest", u.count, fea_core::peak::percent(fea_core::bonded::TURN_REL, false), fea_core::peak::percent(fea_core::bonded::TURN_REL, false)) + match (s.stepped(), s.cycle) {
            (false, _) => "",
            (true, None) => "; what presses them is as it is with every step on",
            (true, Some(_)) => "; what presses them is as it is with every step on, and at the swing's other end the parts are taken to be as warm",
        }));
        lines.extend(s.heats.iter().zip(&t.faces).filter(|(h, _)| matches!(h.1, fea_core::Heat::Rest { .. })).map(|(h, n)| alloc::format!("heat {} is on the {n} faces no other heat names", h.0.id)));
        HeatAnswer { drawn: t.side_by_side(), lines, temperatures: t, coarse: None, warming: None, judged }
    }

    /// Beside a stress: the temperatures, how the stress takes them, and the coarser mesh's.
    pub fn stress_lines(&self) -> Vec<String> {
        let mut out = self.lines.clone();
        out.splice(0..0, self.warming.iter().flat_map(|w| w.stress_lines()));
        out.push(self.temperatures.stress_line(self.coarse));
        out.extend(self.coarse.map(|c| self.temperatures.check_line(c)));
        // MATERIAL-HOT (SR1913)
        if !any_hot(&self.judged) {
            out.push(alloc::format!("each factor of safety {COLD_STRENGTH}"));
        }
        out.extend(strength_lines(&self.judged));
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
            .filter(|(c, j)| j.h.is_some() && j.follows.is_none() && opened(c) > 1e-9)
            .map(|(c, _)| {
                let share = fea_core::peak::percent(opened(c), false);
                alloc::format!("{share} of contact {} has opened, and heat was taken to cross there too: a gap holds it back, so what is behind it is hotter than said", c.id)
            })
            .collect()
    }
}

type Watch<'w> = &'w mut dyn FnMut(fea_core::Progress) -> bool;

/// FEA-WARMING (SR1800): what a study that is still warming reads: its answer on the way, with the sentences of it.
fn on_the_way(s: &StudyOut, w: &Warming, i: usize, stress: Vec<(f64, f64)>, rough: Option<f64>) -> HeatAnswer {
    let mut h = HeatAnswer::new(s, w.seen[i].clone());
    let mut capacity: Vec<String> = Vec::new();
    for (lib, m) in core::iter::once((&s.lib, &s.material)).chain(s.others.iter().map(|p| (&p.lib, &p.material))) {
        if let Ok(c) = m.field(material_core::Field::SpecificHeat) {
            let said = alloc::format!("{lib} takes up {} {} ({}{})", c.published(), c.unit().symbol(), c.origin().map(|o| o + ", ").unwrap_or_default(), c.source());
            if !capacity.contains(&said) {
                capacity.push(said);
            }
        }
    }
    h.lines.extend(w.lines());
    h.lines.push(alloc::format!("{}: taken the same however hot it is", capacity.join("; ")));
    h.warming = Some(Way { stress, rough, end: w.end });
    h
}

/// One body's temperatures, when the study has heat.
pub(super) fn of_one(s: &StudyOut, st: &Study, w: Watch) -> Result<Option<HeatAnswer>, FeaError> {
    let heats: Vec<fea_core::Heat> = s.heats.iter().map(|h| h.1.clone()).collect();
    match s.until {
        _ if heats.is_empty() => if s.until.is_some() { Err(FeaError::TimeWithoutHeat) } else { Ok(None) },
        None => fea_core::temperatures(st, &heats, w).map(|t| Some(HeatAnswer::new(s, t))),
        Some(until) => fea_core::heat::warming(st, &heats, until, w).map(|x| Some(on_the_way(s, &x, x.seen.len() - 1, Vec::new(), None))),
    }
}

/// The bodies' temperatures, when the study has heat.
pub(super) fn of_several(s: &StudyOut, st: &fea_core::bonded::BondedStudy, w: Watch) -> Result<Option<HeatAnswer>, FeaError> {
    match s.until {
        _ if s.heats.is_empty() => if s.until.is_some() { Err(FeaError::TimeWithoutHeat) } else { Ok(None) },
        None => fea_core::bonded::temperatures(st, &s.just_heats(), w).map(|t| Some(HeatAnswer::new(s, t))),
        Some(until) => fea_core::bonded::warming(st, &s.just_heats(), until, w).map(|x| Some(on_the_way(s, &x, x.seen.len() - 1, Vec::new(), None))),
    }
}

/// FEA-WARMING (SR1800): the most static solves a stress on the way takes: at the end of each stretch, at each step beside the highest, and
/// once more with the longer steps.
pub(super) const WAY_SOLVES: usize = warming::BLOCKS + 2 * (warming::STEPS - 1) + 1;

/// What a study that is still warming takes, said before it starts: every step and every static solve, the halving with them.
pub(super) fn way_words(s: &StudyOut) -> String {
    let steps = 3 * warming::BLOCKS * warming::STEPS;
    match s.until {
        None => String::new(),
        _ if s.heats.is_empty() => String::new(),
        Some(until) => {
            let looked = if matches!(until, warming::Until::Reach(_)) { ", as many again or more to find how long it takes" } else { "" };
            let stress = if s.heat_alone() { String::new() } else { alloc::format!("; the stress solved {} to {WAY_SOLVES} times over", warming::BLOCKS + warming::STEPS) };
            alloc::format!("; {steps} steps of the heat, the halved ones among them{looked}{stress}")
        }
    }
}

/// FEA-JOINT-HEAT (SR1904): the heat across one of the study's contacts follows what presses it.
pub(super) fn follows(s: &StudyOut) -> bool {
    !s.heats.is_empty() && s.contacts.iter().zip(&s.follows).any(|(c, f)| f.is_some() && c.1.conductance.is_some())
}

/// What that takes, said before it starts.
pub(super) fn turn_words(s: &StudyOut) -> String {
    use fea_core::bonded::MOST_TURNS;
    if !follows(s) || s.heat_alone() || s.until.is_some() {
        return String::new();
    }
    alloc::format!("; the heat across a contact follows what presses it: temperatures and stress worked out in turns until they agree, 2 turns at the least and {MOST_TURNS} at the most, else it is refused")
}

/// The stress at the time it is highest: `run` the static study at some temperatures, `most` its highest stress.
fn highest<R>(s: &StudyOut, x: &Warming, run: &mut dyn FnMut(&Temperatures) -> Result<R, FeaError>, most: &dyn Fn(&R) -> f64) -> Result<(R, HeatAnswer), FeaError> {
    let mut read: alloc::collections::BTreeMap<usize, f64> = Default::default();
    let mut best: Option<(usize, R)> = None;
    let mut look = |i: usize, best: &mut Option<(usize, R)>| -> Result<(), FeaError> {
        if read.contains_key(&i) {
            return Ok(());
        }
        let r = run(&x.seen[i])?;
        let v = most(&r);
        if best.as_ref().is_none_or(|(b, _)| v > read[b]) {
            *best = Some((i, r));
        }
        read.insert(i, v);
        Ok(())
    };
    let (n, k) = (x.seen.len(), warming::STEPS);
    for i in (k - 1..n).step_by(k) {
        look(i, &mut best)?;
    }
    let near = best.as_ref().map_or(0, |b| b.0);
    for i in (near + 1).saturating_sub(k)..(near + k).min(n) {
        look(i, &mut best)?;
    }
    let (i, r) = best.ok_or(FeaError::TimeWithoutHeat)?;
    let rough = most(&run(&x.rough(i))?);
    let times = x.times();
    let stress = read.iter().map(|(i, v)| (times[*i], *v)).collect();
    Ok((r, on_the_way(s, x, i, stress, Some(rough))))
}

/// What comes with a stress result `R`: the temperatures, and where some loads stand (SR1761) the answer to the swinging ones alone.
pub(super) struct With<R> {
    pub heat: Option<HeatAnswer>,
    pub swing: Option<R>,
}

/// One body's stress study, warmed by its heat first.
pub(super) fn run_one(s: &StudyOut, st: &Study, w: Watch) -> Result<(StudyResult, With<StudyResult>), FeaError> {
    if let (Some(until), false) = (s.until, s.heats.is_empty()) {
        let heats: Vec<fea_core::Heat> = s.heats.iter().map(|h| h.1.clone()).collect();
        let x = fea_core::heat::warming(st, &heats, until, w)?;
        let mut at = |t: &Temperatures| {
            let mut y = st.clone();
            y.heat = Some(t.whole());
            fea_core::run_watched(&y, w)
        };
        let (r, heat) = highest(s, &x, &mut at, &|r| r.worst.von_mises)?;
        return Ok((r, With { heat: Some(heat), swing: None }));
    }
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
    if let (Some(until), false) = (s.until, s.heats.is_empty()) {
        let x = fea_core::bonded::warming(st, &s.just_heats(), until, w)?;
        let mut at = |t: &Temperatures| fea_core::bonded::run_watched(&fea_core::bonded::BondedStudy { heat: Some(t), ..st.clone() }, w);
        let (r, heat) = highest(s, &x, &mut at, &|r| r.bodies.iter().map(|b| b.result.worst.von_mises).fold(0.0, f64::max))?;
        return Ok((r, With { heat: Some(heat), swing: None }));
    }
    // FEA-JOINT-HEAT (SR1904)
    if follows(s) {
        let (mut r, t) = fea_core::bonded::run_warmed(st, &s.just_heats(), w)?;
        r.cost.bytes = r.cost.bytes.max(t.bytes);
        // SR1905: as warm at both ends of the swing as with its last step on.
        if let (Some(c), true) = (s.cycle, s.stepped()) {
            let (r, z) = super::joint::swung(&fea_core::bonded::BondedStudy { heat: Some(&t), ..st.clone() }, c, w)?;
            return Ok((r, With { heat: Some(HeatAnswer::new(s, t)), swing: Some(z) }));
        }
        return Ok((r, With { heat: Some(HeatAnswer::new(s, t)), swing: None }));
    }
    let heat = of_several(s, st, w)?;
    let mut x = st.clone();
    x.heat = heat.as_ref().map(|h| &h.temperatures);
    // FEA-BOLT (SR1842): a study in steps swings its last one.
    if let (Some(c), true) = (s.cycle, s.stepped()) {
        let (r, z) = super::joint::swung(&x, c, w)?;
        return Ok((r, With { heat, swing: Some(z) }));
    }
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
