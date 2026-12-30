// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MATERIAL-HOT (LEDGER SR1913): how warm each body of a solved study is and what is left of its strength there, with the sentences of it.

use super::*;
use fea_core::kinds::sig4;
use material_core::Material;
use material_core::hot::MADE;

/// Said where every body is read by its strength at room temperature.
pub const COLD_STRENGTH: &str = "compares with the strength at room temperature; a lower strength when hot is not modelled";

/// Said once under the shares.
pub const SAME_SHARE: &str = "what a metal breaks at and what it bears swinging are taken to lose the same share as its yield, for want of tables of their own; between a table's points, and from the whole of it at 20 C to the first, the share runs straight";

/// One body as it is judged.
#[derive(Clone, Debug, PartialEq)]
pub struct Judged {
    pub of: String,
    pub lib: String,
    /// Its coldest and its warmest place, K over what it was made at.
    pub warmth: [f64; 2],
    /// Its material as strong as it is at the warmest.
    pub material: Material,
}

impl StudyOut {
    /// Each body as it is judged, warmed by `heat` or by its even changes of temperature.
    pub fn judged(&self, heat: Option<&fea_core::Temperatures>) -> Vec<Judged> {
        let even: f64 = self.loads.iter().filter_map(|l| if let fea_core::Load::Temperature { delta } = l.1 { Some(delta) } else { None }).sum();
        core::iter::once((&self.of, &self.lib, &self.material))
            .chain(self.others.iter().map(|p| (&p.of, &p.lib, &p.material)))
            .enumerate()
            .map(|(i, (of, lib, m))| {
                let warmth = heat.map_or([0.0; 2], |t| t.range(i)).map(|t| t + even);
                Judged { of: of.clone(), lib: lib.clone(), warmth, material: m.at(MADE + warmth[1]) }
            })
            .collect()
    }
}

/// Whether some body is judged by another strength than room temperature's.
pub fn any_hot(all: &[Judged]) -> bool {
    all.iter().any(|j| j.material.warmed().is_some())
}

/// THE SENTENCES of what warmth takes from the strengths, of a study that has any.
pub fn strength_lines(all: &[Judged]) -> Vec<String> {
    let mut out = Vec::new();
    for j in all {
        let Some(w) = j.material.warmed() else { continue };
        let (Judged { of, lib, .. }, Some(k)) = (j, w.share) else {
            let why = j.material.design_strength(material_core::Process::Solid).err().map(|e| e.to_string()).unwrap_or_default();
            out.push(alloc::format!("{}: no factor of safety is given: {}", j.of, why.trim_start_matches("Hot: ")));
            continue;
        };
        let field = |f| j.material.field(f).ok().map(|x| x.value());
        let left = field(material_core::Field::Yield).or(field(material_core::Field::Ultimate)).unwrap_or(0.0);
        let percent = |x: f64| fea_core::peak::percent(x, false);
        let (what, source, young) = j.material.hot().map_or(("", "", None), |h| (h.what, h.source, h.stiffness(w.at)));
        out.push(alloc::format!("{of} is {} C at its warmest, taking it to be made at {MADE:.0} C, and {} of the strength of {lib} is left there, {} MPa, {what} ({source}, recalled); every factor of {of} is read against that, wherever it is", sig4(w.at), percent(k), sig4(left)));
        if let Some(e) = young.filter(|&e| e < 0.95) {
            out.push(alloc::format!("{of} is {} less stiff there too ({source}, recalled), which is left out: it is worked out as stiff as at room temperature, so under loads it moves more than said, and held back from growing it is stressed less", percent(1.0 - e)));
        }
    }
    if all.iter().any(|j| j.material.warmed().is_some_and(|w| w.share.is_some())) {
        out.push(String::from(SAME_SHARE));
    }
    if any_hot(all) {
        let rest: Vec<&str> = all.iter().filter(|j| j.material.warmed().is_none()).map(|j| j.of.as_str()).collect();
        if !rest.is_empty() {
            out.push(alloc::format!("{}: each factor of safety compares with the strength at room temperature", rest.join(", ")));
        }
    }
    if all.iter().any(|j| j.warmth[0] < -0.01) {
        out.push(String::from("what cold does to a metal is not modelled"));
    }
    out
}

impl Solved {
    /// Its body `i`'s material as it is judged.
    pub fn judged_as<'a>(&'a self, i: usize, else_: &'a Material) -> &'a Material {
        self.judged.get(i).map_or(else_, |j| &j.material)
    }
}
