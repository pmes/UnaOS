// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! Runs, steps, results; the ONE rule that says what state a run is in; which red comes first; which run comes first.

use crate::host::{Alive, Now, Process};
use crate::words::day_of;
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Reverse;

/// When a line was written: Unix seconds, and hundredths of a second since the machine started where the writer knew it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stamp {
    pub wall: u64,
    pub up: Option<u64>,
}

impl Stamp {
    /// Whole seconds from here to `to`; `None` when a clock was set back between them. The machine's own count is asked first:
    /// nobody sets it.
    pub fn until(&self, to: &Stamp) -> Option<u64> {
        match (self.up, to.up) {
            (Some(a), Some(b)) if b >= a => Some((b - a) / 100),
            _ => to.wall.checked_sub(self.wall),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail,
    CutOff,
    NoResult,
    NotRun,
}

/// One thing inside a step that the build judged by itself: a kernel feature leg, a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub name: String,
    pub verdict: Verdict,
    pub log: Option<String>,
    pub why: String,
}

/// Which bytes of its log are a step's own: from there, to there or to the end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Part {
    pub from: u64,
    pub to: Option<u64>,
}

/// Where the output of a step went that keeps no log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Went {
    #[default]
    NotSaid,
    /// The terminal of the person who started the build.
    Terminal,
    /// A pipe to the program that started the build, or another place that is no file.
    Caller,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub name: String,
    pub begin: Option<Stamp>,
    pub end: Option<Stamp>,
    pub verdict: Option<Verdict>,
    pub code: Option<u64>,
    pub log: Option<String>,
    pub part: Part,
    /// Its error output, when that went to another file than the rest.
    pub err: Option<String>,
    pub err_part: Part,
    /// Where its output went, when that is kept nowhere.
    pub went: Went,
    /// It said that it may have left something out that the record does not name.
    pub unseen: bool,
    /// Results expected, 0 when not said.
    pub of: u64,
    /// Its command was `cargo test`; `passed` stays `None` until somebody counted them.
    pub tests: bool,
    pub passed: Option<u64>,
    pub notrun: u64,
    pub failed: u64,
    /// Lines of the boot's log that say something was skipped.
    pub skips: u64,
    pub why: String,
    /// The program that was not found, when that ended it.
    pub missing: String,
    pub results: Vec<Outcome>,
}

impl Step {
    pub fn took(&self) -> Option<u64> {
        self.begin?.until(&self.end?)
    }
    pub fn red(&self) -> bool {
        self.verdict == Some(Verdict::Fail) || self.failed > 0 || self.results.iter().any(|r| r.verdict == Verdict::Fail)
    }
    /// What this ended step was to run and did not. Skipped lines are lines, so they are not in here.
    pub fn not_run(&self) -> u64 {
        if self.end.is_none() {
            return 0;
        }
        let said = self.results.iter().filter(|r| r.verdict == Verdict::NotRun).count() as u64;
        self.notrun.saturating_add(said).saturating_add(self.of.saturating_sub(self.results.len() as u64))
    }
    /// Its tests ran and nobody counted them: some may have not run, and nothing here can tell.
    pub fn uncounted(&self) -> bool {
        self.tests && self.end.is_some() && self.passed.is_none()
    }
    fn unsure(&self) -> bool {
        matches!(self.verdict, Some(Verdict::CutOff | Verdict::NoResult))
            || self.results.iter().any(|r| matches!(r.verdict, Verdict::CutOff | Verdict::NoResult))
    }
    /// Passed, and all of it ran.
    pub fn whole(&self) -> bool {
        self.verdict == Some(Verdict::Pass) && !self.red() && !self.unsure() && self.not_run() == 0 && self.skips == 0 && !self.uncounted() && !self.unseen
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End {
    pub at: Stamp,
    pub code: u64,
    /// The script came to its last line. A killed bash runs its exit trap with status 0, so the status alone says nothing.
    pub done: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    /// Its first line is that of a form this core knows.
    pub readable: bool,
    pub verb: String,
    pub args: String,
    pub branch: String,
    pub sha: String,
    pub dirty: bool,
    pub feats: String,
    pub process: Process,
    pub begin: Option<Stamp>,
    pub plan: Vec<String>,
    /// In the order they began. A second one of a name is a second try; the later one counts.
    pub steps: Vec<Step>,
    /// The file its output was sent to, for a step that names no log of its own.
    pub output: Option<String>,
    pub end: Option<End>,
    pub damaged: u32,
    pub partial: bool,
    pub too_long: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Passed,
    /// Nothing failed, and something was not run.
    InPart,
    /// It says it passed, and its record does not bear that out.
    Incomplete,
    Stopped,
    Failed,
    NoResult,
    Running,
    Died,
    /// No end, and it cannot be told from here whether it still goes.
    NotKnown,
    Unreadable,
}

/// How many steps came out how. `waiting` have not begun in a run that still goes; in one that is over they are `not_run`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub planned: usize,
    pub done: usize,
    pub passed: usize,
    pub not_run: usize,
    pub failed: usize,
    pub unsure: usize,
    pub waiting: usize,
}

/// A red thing: a step, or one result in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Red {
    pub step: usize,
    pub result: Option<usize>,
}

impl Run {
    /// The steps that count: of each name the last try. Indices, in order.
    pub fn counted(&self) -> Vec<usize> {
        let mut seen = BTreeSet::new();
        let mut out: Vec<usize> = (0..self.steps.len()).rev().filter(|&i| seen.insert(self.steps[i].name.as_str())).collect();
        out.reverse();
        out
    }
    /// Planned names that never began.
    pub fn unbegun(&self) -> Vec<&str> {
        let mut begun: BTreeSet<&str> = self.steps.iter().map(|s| s.name.as_str()).collect();
        self.plan.iter().map(String::as_str).filter(|p| begun.insert(p)).collect()
    }
    /// The step that began and did not end: where the run is, or where it was when it went.
    pub fn open(&self) -> Option<usize> {
        self.steps.iter().rposition(|s| s.end.is_none())
    }
    pub fn tally(&self) -> Tally {
        let mut t = Tally::default();
        let over = self.end.is_some();
        for i in self.counted() {
            let s = &self.steps[i];
            t.planned += 1;
            t.done += usize::from(s.end.is_some());
            if s.red() {
                t.failed += 1;
            } else if s.verdict == Some(Verdict::NotRun) {
                t.not_run += 1;
            } else if s.unsure() || (over && s.end.is_none()) {
                t.unsure += 1;
            } else if s.verdict == Some(Verdict::Pass) {
                t.passed += 1;
            }
        }
        let unbegun = self.unbegun().len();
        t.planned += unbegun;
        if over { t.not_run += unbegun } else { t.waiting = unbegun }
        t
    }
    /// Every red thing in the order it happened. A run that failed without naming one stopped inside its
    /// open step, or after one that gave a code of its own: that one.
    pub fn reds(&self, state: State) -> Vec<Red> {
        let mut out = Vec::new();
        for i in self.counted() {
            let s = &self.steps[i];
            let before = out.len();
            out.extend(s.results.iter().enumerate().filter(|(_, r)| r.verdict == Verdict::Fail).map(|(r, _)| Red { step: i, result: Some(r) }));
            if s.red() && out.len() == before {
                out.push(Red { step: i, result: None });
            }
        }
        if out.is_empty() && state == State::Failed {
            let last = || self.counted().into_iter().rev().find(|&i| self.steps[i].code.is_some_and(|c| c != 0));
            out.extend(self.open().or_else(last).map(|step| Red { step, result: None }));
        }
        out
    }
    pub fn red(&self) -> bool {
        self.counted().iter().any(|&i| self.steps[i].red())
    }
    /// Seconds from its start to its end, or to now. A run of an earlier start of the machine is timed by the clock on the wall.
    pub fn elapsed(&self, now: &Now) -> Option<u64> {
        let to = match self.end {
            Some(e) => e.at,
            None => self.stamp(now)?,
        };
        self.begin?.until(&to)
    }
    pub fn stamp(&self, now: &Now) -> Option<Stamp> {
        let same = !now.boot.is_empty() && now.boot == self.process.boot;
        let up = if same { now.up } else { None };
        match (now.wall, up) {
            (None, None) => None,
            (w, up) => Some(Stamp { wall: w.unwrap_or(0), up }),
        }
    }
    /// The same thing was asked of the same kind of build.
    pub fn like(&self, other: &Run) -> bool {
        self.verb == other.verb && self.args == other.args && self.feats == other.feats
    }
}

/// THE rule. `Passed` is what is left when nothing speaks against it.
pub fn state(run: &Run, alive: Alive) -> State {
    if !run.readable {
        return State::Unreadable;
    }
    let Some(end) = run.end else {
        return match alive {
            Alive::Yes => State::Running,
            Alive::No => State::Died,
            Alive::Unknown => State::NotKnown,
        };
    };
    let counted = run.counted();
    let any = |f: fn(&Step) -> bool| counted.iter().any(|&i| f(&run.steps[i]));
    if any(Step::red) {
        return State::Failed; // before "stopped": a red is not hidden by the TERM that came after it
    }
    if matches!(end.code, 129 | 130 | 143) || (end.code == 0 && !end.done) {
        return State::Stopped;
    }
    if end.code != 0 {
        return State::Failed; // also when no step is red: the build itself says that it did not go well
    }
    if any(Step::unsure) {
        return State::NoResult;
    }
    if run.damaged > 0 || run.partial || run.too_long || run.begin.is_none() || counted.is_empty() || any(|s| s.end.is_none()) || !run.unbegun().is_empty() {
        return State::Incomplete;
    }
    // Without its plan nobody can say that nothing is missing.
    if !run.plan.is_empty() && counted.iter().all(|&i| run.steps[i].whole()) { State::Passed } else { State::InPart }
}

/// It is over since today and it went wrong: something is red, it did not come to its end, or it gave no result.
pub fn bad_today(run: &Run, state: State, now: &Now) -> bool {
    let bad = matches!(state, State::Failed | State::Stopped | State::Died | State::NoResult) || (state != State::Running && run.red());
    let last = run.end.map(|e| e.at).or_else(|| run.steps.iter().filter_map(|s| s.end.or(s.begin)).next_back()).or(run.begin);
    let day = |at: Option<u64>| day_of(at?, now.offset);
    bad && now.wall.is_some() && day(last.map(|l| l.wall)) == day(now.wall)
}

/// Where a run stands in the list: those that run, then today's that went wrong, then the rest; in each the newest first.
pub fn rank(run: &Run, state: State, now: &Now) -> (u8, Reverse<u64>) {
    let group = match state {
        State::Running => 0,
        _ if bad_today(run, state, now) => 1,
        _ => 2,
    };
    (group, Reverse(run.begin.map_or(0, |b| b.wall)))
}

/// How long the step of that name took in the newest earlier run like this one in which it passed.
pub fn last_time<'a>(run: &Run, name: &str, all: impl Iterator<Item = &'a Run>) -> Option<u64> {
    let begin = run.begin?.wall;
    all.filter(|r| r.like(run))
        .filter_map(|r| Some((r.begin?.wall, r)))
        .filter(|(at, _)| *at < begin)
        .filter_map(|(at, r)| {
            let s = r.steps.iter().rev().find(|s| s.name == name && s.verdict == Some(Verdict::Pass))?;
            Some((at, s.took()?))
        })
        .max_by_key(|(at, _)| *at)
        .map(|(_, took)| took)
}
