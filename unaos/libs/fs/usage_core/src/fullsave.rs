// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE FULL-SAVE QUESTION (R138: "user will know better what they want deleted or give the default of a").
//! CHARTER: Amber Bytes — shared-core.
//!
//! A PERSON's own save on a full volume (R141 point 3: only a person's direct save is asked this) needs room that
//! only removing kept versions gives. [`full_save`] answers the question the file system asks: the smallest
//! oldest-first set of kept versions that frees what the save is short of (R138's default), which files' versions
//! those are and how old, and the alternatives a person might prefer (the Trash, large old items). It removes
//! nothing and has no "apply": the person chooses. Asked for anyone else it offers no version at all and says only
//! what they hold.

use alloc::string::String;
use alloc::vec::Vec;

use crate::candidates::{Candidate, CandidateKind, candidates, freed, versions_oldest_first};
use crate::fit::{FitOption, OptionKind, options};
use crate::model::{Usage, Who};

/// The answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveAnswer {
    pub who: Who,
    /// What the save needs, in blocks (the file system's charges included).
    pub need: u64,
    pub free: u64,
    /// 0 when it fits.
    pub short_by: u64,
    pub candidates: Vec<Candidate>,
    /// The default: kept versions, oldest first, the fewest that free `short_by` (indices into `candidates`).
    pub default: Vec<usize>,
    /// What the default frees, exactly.
    pub frees: u64,
    /// The default makes the save fit.
    pub enough: bool,
    /// What the default removes: (the file, the version's capture number, when its contents were replaced).
    pub removes: Vec<(String, u64, u64)>,
    /// What else a person might prefer (the Trash, large old items).
    pub alternatives: Vec<FitOption>,
    /// For anyone but a person: what kept versions hold (never offered).
    pub versions_held: u64,
}

/// A save of `bytes` (into `new_files` new files) on the volume of `u`, by `who`.
pub fn full_save(u: &Usage, bytes: u64, new_files: u64, who: Who) -> SaveAnswer {
    let c = u.costs;
    let need = bytes.div_ceil(c.unit.max(1)).saturating_add(new_files.saturating_mul(c.per_file_blocks)).saturating_add(c.write_margin);
    let free = u.totals.map(|t| t.free).unwrap_or(0);
    let short_by = need.saturating_sub(free);
    let cands = candidates(u);
    let (opts, held) = options(u, &cands, who, false);
    let alternatives: Vec<FitOption> = opts.into_iter().filter(|o| !matches!(o.kind, OptionKind::KeptVersions { .. })).collect();
    let mut a = SaveAnswer {
        who,
        need,
        free,
        short_by,
        candidates: Vec::new(),
        default: Vec::new(),
        frees: 0,
        enough: short_by == 0,
        removes: Vec::new(),
        alternatives,
        versions_held: held,
    };
    if short_by > 0 && who == Who::Person {
        let vers: Vec<usize> = versions_oldest_first(&cands).into_iter().filter(|&i| cands[i].returns.exact().is_some()).collect();
        for k in 1..=vers.len() {
            let got = freed(u, &cands, &vers[..k]);
            if got >= short_by {
                a.default = vers[..k].to_vec();
                a.frees = got;
                a.enough = true;
                break;
            }
        }
        if !a.enough {
            a.default = vers.clone();
            a.frees = freed(u, &cands, &vers);
        }
        for &i in &a.default {
            if let CandidateKind::Version { seq, .. } = cands[i].kind {
                a.removes.push((cands[i].path.clone(), seq, cands[i].when));
            }
        }
    }
    a.candidates = cands;
    a
}
