// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE FIT CHECK (R141: "2 is the key ... be helpful!"). CHARTER: Amber Bytes — shared-core.
//!
//! A big job calls [`fit`] BEFORE it writes. The answer says whether the job fits, how much is short, and — to help
//! the person — the options they have, each with exactly what it returns and whether it can be undone, in the order
//! a person would most likely want them gone (the Trash, kept versions oldest first, large old items, another disk),
//! with the SMALLEST combination that makes the job fit marked (the fewest options, ties to the one listed first), and how much would still be missing if everything
//! removable went (the honest "this will not fit here").
//!
//! **Nothing here removes anything, and nothing here may be automated**: a [`FitAnswer`] has no "apply"; a person
//! chooses. A job that is not a person's own action ([`Who::Unattended`], [`Who::System`]) is never offered the
//! removal of kept versions: its answer only says what they hold and that a person can free them (R141 points 1
//! and 4). What the job needs in blocks uses the file system's own charges ([`Costs`], from the adapter), never a
//! constant of this crate.
//!
//! Cost: with no [`Usage`] the check is O(1) (the totals alone): cheap enough before every job. Options need a
//! model the usage view already built; the smallest combination is exact over every subset of at most
//! [`EXACT_OPTIONS`] options, and past that greedy in the listed order (the answer says which).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::candidates::{Candidate, CandidateKind, Undo, candidates, freed};
use crate::held::Costs;
use crate::model::{Usage, Who};
use crate::words;

/// Options above this count are combined greedily, not by every subset.
pub const EXACT_OPTIONS: usize = 12;

/// What a job needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// `bytes` of contents in `files` new files.
    Bytes { bytes: u64, files: u64 },
    /// The job cannot estimate its size.
    Unknown,
}

/// A job about to start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Job {
    pub need: Need,
    /// Blocks the caller adds for what it knows the file system will also spend (folders it creates, growth).
    pub margin_blocks: u64,
    /// The caller can write to another disk instead.
    pub other_volume: bool,
    pub who: Who,
}

/// The verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Fits { need: u64, free: u64, free_after: u64 },
    Short { need: u64, free: u64, short_by: u64 },
    /// The job's size is not known.
    Unknown { free: u64 },
    /// The volume's free space was not read (a host folder: S2).
    FreeNotRead,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionKind {
    EmptyTrash,
    /// Kept versions, oldest first: how many and when the oldest was replaced.
    KeptVersions { count: usize, oldest: u64 },
    /// A large item not changed for a long time.
    OldItem { path: String, mtime: u64 },
    OtherVolume,
}

/// One option a person has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FitOption {
    pub kind: OptionKind,
    /// Exactly what it returns, in blocks.
    pub returns: u64,
    pub undo: Undo,
    /// The candidates it removes (indices into [`FitAnswer::candidates`]).
    pub cands: Vec<usize>,
}

/// The answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FitAnswer {
    pub verdict: Verdict,
    pub who: Who,
    pub unit: u64,
    pub now: u64,
    pub candidates: Vec<Candidate>,
    pub options: Vec<FitOption>,
    /// The smallest combination (option indices) that makes the job fit; for kept versions only the oldest needed.
    pub smallest: Option<Vec<usize>>,
    /// What the smallest combination returns.
    pub smallest_frees: u64,
    /// The combination was chosen greedily (more than [`EXACT_OPTIONS`] options).
    pub greedy: bool,
    /// Short even after every option: how much would still be missing.
    pub missing_after_all: Option<u64>,
    /// For a job that is not a person's: what kept versions hold (not offered).
    pub versions_held: u64,
}

/// What `job` needs in blocks, with the file system's charges.
pub fn need_blocks(costs: Costs, job: &Job) -> Option<u64> {
    match job.need {
        Need::Bytes { bytes, files } => Some(
            bytes
                .div_ceil(costs.unit.max(1))
                .saturating_add(files.saturating_mul(costs.per_file_blocks))
                .saturating_add(costs.write_margin)
                .saturating_add(job.margin_blocks),
        ),
        Need::Unknown => None,
    }
}

/// The options a person has on `usage` for `who`, and (for anyone else) what kept versions hold.
pub fn options(u: &Usage, cands: &[Candidate], who: Who, other_volume: bool) -> (Vec<FitOption>, u64) {
    let mut out = Vec::new();
    let trash: Vec<usize> = cands.iter().enumerate().filter(|(_, c)| matches!(c.kind, CandidateKind::EmptyTrash(_)) && c.returns.exact().is_some()).map(|(i, _)| i).collect();
    if !trash.is_empty() {
        out.push(FitOption { kind: OptionKind::EmptyTrash, returns: freed(u, cands, &trash), undo: Undo::No, cands: trash });
    }
    let vers: Vec<usize> = cands.iter().enumerate().filter(|(_, c)| matches!(c.kind, CandidateKind::Version { .. }) && c.returns.exact().is_some()).map(|(i, _)| i).collect();
    let held = freed(u, cands, &vers);
    if !vers.is_empty() && held > 0 && who == Who::Person {
        let oldest = vers.iter().map(|&i| cands[i].when).min().unwrap_or(0);
        out.push(FitOption { kind: OptionKind::KeptVersions { count: vers.len(), oldest }, returns: held, undo: Undo::No, cands: vers });
    }
    for (i, c) in cands.iter().enumerate() {
        if let (CandidateKind::OldFile(_), Some(n)) = (&c.kind, c.returns.exact()) {
            out.push(FitOption { kind: OptionKind::OldItem { path: c.path.clone(), mtime: c.when }, returns: n, undo: Undo::TrashFirst, cands: alloc::vec![i] });
        }
    }
    if other_volume {
        out.push(FitOption { kind: OptionKind::OtherVolume, returns: 0, undo: Undo::TrashFirst, cands: Vec::new() });
    }
    (out, if who == Who::Person { 0 } else { held })
}

fn union(opts: &[FitOption], pick: &[usize]) -> Vec<usize> {
    let mut v: Vec<usize> = pick.iter().flat_map(|&i| opts[i].cands.iter().copied()).collect();
    v.sort();
    v.dedup();
    v
}

/// Check `job` against `free` blocks (the totals; `None` = not read). `usage` gives the options.
pub fn fit(free: Option<u64>, costs: Costs, usage: Option<&Usage>, job: &Job) -> FitAnswer {
    let cands = usage.map(candidates).unwrap_or_default();
    let (mut opts, versions_held) = match usage {
        Some(u) => options(u, &cands, job.who, job.other_volume),
        None => (Vec::new(), 0),
    };
    if usage.is_none() && job.other_volume {
        opts.push(FitOption { kind: OptionKind::OtherVolume, returns: 0, undo: Undo::TrashFirst, cands: Vec::new() });
    }
    let now = usage.map(|u| u.config.now).unwrap_or(0);
    let mut a = FitAnswer {
        verdict: Verdict::FreeNotRead,
        who: job.who,
        unit: costs.unit,
        now,
        candidates: cands,
        options: Vec::new(),
        smallest: None,
        smallest_frees: 0,
        greedy: false,
        missing_after_all: None,
        versions_held,
    };
    let Some(free) = free else {
        a.options = opts;
        return a;
    };
    let Some(need) = need_blocks(costs, job) else {
        a.verdict = Verdict::Unknown { free };
        a.options = opts;
        return a;
    };
    if need <= free {
        a.verdict = Verdict::Fits { need, free, free_after: free - need };
        return a;
    }
    let short_by = need - free;
    a.verdict = Verdict::Short { need, free, short_by };
    let Some(u) = usage else {
        a.options = opts;
        return a;
    };
    let real: Vec<usize> = (0..opts.len()).filter(|&i| opts[i].kind != OptionKind::OtherVolume).collect();
    let all = freed(u, &a.candidates, &union(&opts, &real));
    if all < short_by {
        a.missing_after_all = Some(short_by - all);
        a.options = opts;
        return a;
    }
    // The smallest combination: the fewest options, then the ones listed first (what a person would most likely
    // want gone first: the Trash before kept versions before their own files).
    let mut best: Option<(usize, u64, Vec<usize>)> = None;
    if real.len() <= EXACT_OPTIONS {
        for mask in 1u32..(1u32 << real.len()) {
            let pick: Vec<usize> = (0..real.len()).filter(|b| mask & (1 << b) != 0).map(|b| real[b]).collect();
            let got = freed(u, &a.candidates, &union(&opts, &pick));
            if got < short_by {
                continue;
            }
            let better = match &best {
                None => true,
                Some((n, _, p)) => pick.len() < *n || (pick.len() == *n && pick < *p),
            };
            if better {
                best = Some((pick.len(), got, pick));
            }
        }
    } else {
        a.greedy = true;
        let mut pick = Vec::new();
        for &i in &real {
            pick.push(i);
            if freed(u, &a.candidates, &union(&opts, &pick)) >= short_by {
                break;
            }
        }
        let got = freed(u, &a.candidates, &union(&opts, &pick));
        best = Some((pick.len(), got, pick));
    }
    if let Some((_, _, pick)) = best {
        // Kept versions: only the oldest the combination needs.
        for &oi in &pick {
            if let OptionKind::KeptVersions { .. } = opts[oi].kind {
                let others: Vec<usize> = pick.iter().copied().filter(|&p| p != oi).collect();
                let base = union(&opts, &others);
                let all_v = opts[oi].cands.clone();
                for k in 1..=all_v.len() {
                    let mut set = base.clone();
                    set.extend_from_slice(&all_v[..k]);
                    if freed(u, &a.candidates, &set) >= short_by {
                        let oldest = all_v[..k].iter().map(|&c| a.candidates[c].when).min().unwrap_or(0);
                        opts[oi].cands = all_v[..k].to_vec();
                        opts[oi].returns = freed(u, &a.candidates, &opts[oi].cands);
                        opts[oi].kind = OptionKind::KeptVersions { count: k, oldest };
                        break;
                    }
                }
            }
        }
        a.smallest_frees = freed(u, &a.candidates, &union(&opts, &pick));
        a.smallest = Some(pick);
    }
    a.options = opts;
    a
}

/// The words a face shows for `a`: a title, the body, one line per option, and the line naming what is enough.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub title: String,
    pub body: String,
    pub options: Vec<String>,
    pub enough: Option<String>,
}

fn option_line(a: &FitAnswer, o: &FitOption) -> String {
    let x = words::blocks(o.returns, a.unit);
    match &o.kind {
        OptionKind::EmptyTrash => format!("Empty the Trash: frees {x}. This cannot be undone."),
        OptionKind::KeptVersions { count, oldest } => {
            let what = if *count == 1 { String::from("the oldest kept version") } else { format!("the {count} oldest kept versions") };
            format!("Remove {what}: frees {x}. The oldest was replaced {}. This cannot be undone.", words::ago(*oldest, a.now))
        }
        OptionKind::OldItem { path, mtime } => format!(
            "Move \u{201c}{}\u{201d} to the Trash and empty it: frees {x}. Not changed for {}.",
            words::name_of(path),
            words::age(*mtime, a.now)
        ),
        OptionKind::OtherVolume => String::from("Use another disk."),
    }
}

fn short_name(o: &FitOption) -> String {
    match &o.kind {
        OptionKind::EmptyTrash => String::from("emptying the Trash"),
        OptionKind::KeptVersions { count, .. } => {
            if *count == 1 { String::from("removing the oldest kept version") } else { format!("removing the {count} oldest kept versions") }
        }
        OptionKind::OldItem { path, .. } => format!("removing \u{201c}{}\u{201d}", words::name_of(path)),
        OptionKind::OtherVolume => String::from("using another disk"),
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// The plain-language words for `a` (pinned by the tests).
pub fn fit_words(a: &FitAnswer) -> Words {
    let sz = |n: u64| words::blocks(n, a.unit);
    let (title, body) = match a.verdict {
        Verdict::Fits { need, free, free_after } => (
            String::from("There is room for this."),
            format!("This needs {}. {} is free; {} will be left.", sz(need), sz(free), sz(free_after)),
        ),
        Verdict::Short { need, free, short_by } => (
            String::from("There is not enough room for this."),
            format!("This needs {}. {} is free: {} more is needed.", sz(need), sz(free), sz(short_by)),
        ),
        Verdict::Unknown { free } => (
            String::from("The size of this is not known in advance."),
            format!("{} is free. If it runs out, the job stops and says how far it got.", sz(free)),
        ),
        Verdict::FreeNotRead => (String::from("Free space unknown."), String::from(words::FREE_NOT_READ)),
    };
    let mut options: Vec<String> = a.options.iter().map(|o| option_line(a, o)).collect();
    if a.who != Who::Person && a.versions_held > 0 {
        options.push(words::versions_not_offered(&sz(a.versions_held)));
    }
    let enough = if let Some(m) = a.missing_after_all {
        let tail = if a.options.iter().any(|o| o.kind == OptionKind::OtherVolume) { "Use another disk." } else { "This will not fit here." };
        Some(format!("Nothing here frees enough: {} would still be missing. {tail}", sz(m)))
    } else if let Some(pick) = &a.smallest {
        let names: Vec<String> = pick.iter().map(|&i| short_name(&a.options[i])).collect();
        Some(if names.len() == 1 {
            format!("{} frees {}, enough on its own.", capital(&names[0]), sz(a.smallest_frees))
        } else {
            let (last, head) = names.split_last().unwrap_or((&names[0], &[]));
            format!("{} and {} together free {}, enough for this.", capital(&head.join(", ")), last, sz(a.smallest_frees))
        })
    } else {
        None
    };
    Words { title, body, options, enough }
}
