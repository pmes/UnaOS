// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The study screen: running a study and its job (VUGFACE-STUDY-SPLIT SR1507: moved whole from study.rs).

use super::*;

// ---- running ----

/// `r` (check None), `k` / `K` (check Some(third)): leave the job, or say why not.
pub(super) fn run<X: Face>(view: &mut View<X>, check: Option<bool>) -> bool {
    if view.study.running.is_some() {
        view.study.status = Some(("a study is already running: Esc stops it, then r runs again".into(), true));
        return true;
    }
    let Some((_, id, of, _, _)) = current(view) else {
        view.study.status = Some(("nothing to run: Enter makes a study".into(), true));
        return true;
    };
    refresh(view);
    let text = text_of(view);
    let Some(c) = cache(view) else { return false };
    let Some(study) = c.studies.iter().find(|s| s.id == id).cloned() else {
        let doc = &view.design.journal.doc;
        let (sup, load) = items_of(doc, &id);
        let mut ids: Vec<String> = vec![id.clone()];
        ids.extend(sup.iter().chain(load.iter()).filter_map(|&i| doc.stmts[i].id().map(String::from)));
        if let Some((_, m, _)) = material_of(doc, &of) {
            ids.push(m);
        }
        let why = c.failures.iter().find(|(f, _)| ids.contains(f)).map(|(_, w)| w.clone()).unwrap_or_else(|| format!("study {id} did not replay"));
        view.study.status = Some((format!("cannot run: {why}"), true));
        return true;
    };
    let kinded = study.kind != fea_core::Kind::Static || study.heat_alone();
    let work = match (check, kinded) {
        (None, false) => Work::Solve,
        (None, true) => Work::SolveKind,
        (Some(third), true) => {
            let Some(k) = view.study.kind.as_ref().filter(|_| kind_current(view)) else {
                view.study.status = Some(("no current result to check: r runs the study first".into(), true));
                return true;
            };
            Work::CheckKind { solved: Box::new(k.solved.clone()), third }
        }
        (Some(third), false) => {
            let Some(s) = view.study.shown.as_ref().filter(|_| is_current(view)) else {
                view.study.status = Some(("no current result to check: r runs the study first".into(), true));
                return true;
            };
            Work::Check { solved: s.solved.clone(), third }
        }
    };
    let words = match work {
        Work::Solve | Work::SolveKind => "starting".to_string(),
        Work::Check { .. } => "checking the peak on a coarser mesh".to_string(),
        Work::CheckKind { .. } => "checking on a coarser mesh".to_string(),
    };
    view.study.job = Some(Job { id: id.clone(), text, tol: view.design.journal.doc.tol, limits: view.study.limits, study, work });
    view.study.running = Some(Running { id, words, fraction: 0.0, stopping: false });
    view.study.status = None;
    view.study.pinned = None;
    true
}

impl Screen {
    /// The job the screen left, taken by the face that runs it (one at a time: none is left while one runs).
    pub fn take_job(&mut self) -> Option<Job> {
        self.job.take()
    }
    /// The person asked the running job to stop (Escape, `x`): the face's watch answers false from now on.
    pub fn wants_stop(&self) -> bool {
        self.running.as_ref().is_some_and(|r| r.stopping)
    }
    /// One [`Progress`] of the running job: its words verbatim and the whole study's fraction.
    pub fn progress(&mut self, p: &Progress) {
        if let Some(r) = &mut self.running {
            if !r.stopping {
                r.words = p.words.clone();
            }
            r.fraction = p.fraction;
        }
    }
}

/// The face hands back what the job gave and the seconds it measured: a result is shown (the camera framed on it), a
/// refusal said in the cores' words with what to change, a checked peak put on the shown result.
pub fn finish<X: Face>(view: &mut View<X>, job: &Job, out: Outcome, secs: f64) {
    view.study.running = None;
    match out {
        Outcome::Solved(Ok(solved)) => match shown_of(job.id.clone(), job.text.clone(), solved, secs) {
            Ok(s) => {
                view.study.shown = Some(s);
                view.study.deformed = false;
                view.study.page = 0;
                view.study.status = None;
                view.study.pinned = None;
                view.study.hover = None;
                frame_now(view);
            }
            Err(e) => view.study.status = Some((format!("the result could not be drawn: {e}"), true)),
        },
        Outcome::Solved(Err(f)) => view.study.status = Some((refusal_words(&f), !matches!(f, StudyFault::Stopped { .. }))),
        Outcome::Checked(pt) => {
            if let Some(s) = &mut view.study.shown {
                if s.id == job.id {
                    s.solved.peak = pt.0;
                    if let Some((a, p)) = s.solved.away.as_mut().zip(pt.1) {
                        a.peak = p;
                    }
                    if let Some(h) = &mut s.solved.heat {
                        h.coarse = pt.2.or(h.coarse);
                    }
                    fatigue::checked(&mut s.solved, &pt.3);
                }
            }
        }
        Outcome::CheckedBodies(ts) => {
            if let Some(s) = view.study.shown.as_mut().filter(|s| s.id == job.id) {
                bonded::checked(&mut s.solved, ts);
            }
        }
        Outcome::Kind(Ok(solved)) => match kind_of_shown(job.id.clone(), job.text.clone(), *solved, secs) {
            Ok(k) => {
                view.study.kind = Some(k);
                view.study.deformed = true;
                view.study.page = 0;
                view.study.status = None;
                view.study.pinned = None;
                view.study.hover = None;
                set_mode(view, 0);
                frame_now(view);
            }
            Err(e) => view.study.status = Some((format!("the result could not be drawn: {e}"), true)),
        },
        Outcome::Kind(Err(f)) => view.study.status = Some((refusal_words(&f), !matches!(f, StudyFault::Stopped { .. }))),
        Outcome::KindChecked(c) => {
            if let Some(k) = &mut view.study.kind {
                if k.id == job.id {
                    k.solved.check = c;
                }
            }
        }
    }
}

/// A refusal as the person reads it: the cores' own words, a lead, and what to change.
pub fn refusal_words(f: &StudyFault) -> String {
    match f {
        StudyFault::Stopped { .. } => format!("{f}"),
        StudyFault::TooLarge { .. } => format!("cannot run: {f} (Enter on the study row edits h)"),
        StudyFault::Fea { error: fea_core::FeaError::Unconstrained { .. }, .. } => format!("cannot run: {f}; add a support (fixed holds a face completely)"),
        StudyFault::Fea { error: fea_core::FeaError::NoLoad, .. } => format!("cannot run: {f}; add a load"),
        _ => format!("cannot run: {f}"),
    }
}

/// THE SYNCHRONOUS ROAD (the headless witness, the tests, a single-threaded face): take the job, [`execute`] it on this
/// thread with `watch` (asked after the screen took each progress; false stops), [`finish`] it with `secs()`.
pub fn run_here<X: Face>(view: &mut View<X>, secs: &mut dyn FnMut() -> f64, watch: &mut dyn FnMut(&Progress) -> bool) -> bool {
    let Some(job) = view.study.take_job() else { return false };
    let t0 = secs();
    let screen = &mut view.study;
    let out = execute(&job, &mut |p| {
        screen.progress(p);
        watch(p) && !screen.wants_stop()
    });
    let dt = secs() - t0;
    finish(view, &job, out, dt);
    true
}
