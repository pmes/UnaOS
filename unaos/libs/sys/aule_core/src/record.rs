// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! The record: UTF-8, one event a line, fields between tabs.
//!
//! `una-run<TAB>1`, then `<kind> <unix seconds> <seconds since the machine started, or -> key=value... .`
//! Kinds: `run` (verb args branch sha dirty feats pid proc), `plan` (steps, comma-separated), `step` (name log from err err-from of tests out),
//! `log` (name log from: the step's log from here on), `output` (log from file: the caller's own file, by its
//! name in the run's folder), `kept` (old log cut: that file is now a copy that begins `cut` bytes later), `result` (step name v log why), `step-end` (name v rc pass notrun fail skips why missing parts to err-to),
//! `end` (rc done). `v` is pass, fail, truncated, noverdict or notrun. A kind or key that is not known is passed over; a line that is
//! cut, too long or not of this form is DAMAGED, and a run with a damaged line is never `passed`.

use crate::clean::field;
use crate::host::Process;
use crate::model::{End, Outcome, Part, Run, Stamp, Step, Verdict, Went};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Of a record: this much from its start and, of a longer one, [`TAIL`] from its end.
pub const HEAD: usize = 512 * 1024;
pub const TAIL: usize = 8 * 1024;
const LINE: usize = 8 * 1024;
const STEPS: usize = 2_000;
const RESULTS: usize = 5_000;
const VALUE: usize = 200;

/// A log is one plain name in the run's own folder: no part of a path, nothing hidden.
pub fn log_name_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 255 && !s.starts_with('.') && s != "record"
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
}

struct Line {
    kind: Vec<u8>,
    at: Stamp,
    kv: Vec<(Vec<u8>, Vec<u8>)>,
}

fn unescape(v: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len());
    let mut it = v.iter();
    while let Some(&b) = it.next() {
        // An escaped tab or newline is shown as a space: every value is one line on the screen.
        match (b, b == b'\\') {
            (_, true) => match it.next() {
                Some(b'\\') | None => out.push(b'\\'),
                Some(_) => out.push(b' '),
            },
            _ => out.push(b),
        }
    }
    out
}

fn num(b: &[u8]) -> Option<u64> {
    core::str::from_utf8(b).ok()?.parse().ok()
}

/// `8890.12` as hundredths.
fn hundredths(b: &[u8]) -> Option<u64> {
    let mut parts = b.splitn(2, |&c| c == b'.');
    let whole = num(parts.next()?)?;
    let part = match parts.next() {
        None => 0,
        Some(p) => num(&[*p.first()?, *p.get(1).unwrap_or(&b'0')])?,
    };
    whole.checked_mul(100)?.checked_add(part)
}

fn line(raw: &[u8]) -> Option<Line> {
    if raw.len() > LINE {
        return None;
    }
    let mut f: Vec<&[u8]> = raw.split(|&b| b == b'\t').collect();
    if f.len() < 4 || f.pop() != Some(b".") {
        return None;
    }
    let wall = num(f[1])?;
    let up = if f[2] == b"-" { None } else { Some(hundredths(f[2])?) };
    let mut kv = Vec::new();
    for part in f.iter().skip(3) {
        let eq = part.iter().position(|&b| b == b'=')?;
        kv.push((part[..eq].to_vec(), unescape(&part[eq + 1..])));
    }
    Some(Line { kind: f[0].to_vec(), at: Stamp { wall, up }, kv })
}

impl Line {
    fn raw(&self, k: &str) -> Option<&[u8]> {
        self.kv.iter().find(|(n, _)| n == k.as_bytes()).map(|(_, v)| v.as_slice())
    }
    fn text(&self, k: &str) -> String {
        field(self.raw(k).unwrap_or(b""), VALUE)
    }
    fn num(&self, k: &str) -> Option<u64> {
        num(self.raw(k)?)
    }
    /// What the record names as a log, kept as it is: [`log_name_ok`] is asked before it is opened, and a refusal is said.
    fn log(&self) -> Option<String> {
        Some(self.text("log")).filter(|s| !s.is_empty())
    }
    fn verdict(&self) -> Verdict {
        match self.raw("v") {
            Some(b"pass") => Verdict::Pass,
            Some(b"fail") => Verdict::Fail,
            Some(b"truncated") => Verdict::CutOff,
            Some(b"notrun") => Verdict::NotRun,
            _ => Verdict::NoResult,
        }
    }
}

/// The last try of the step of that name.
fn find<'a>(run: &'a mut Run, name: &str) -> Option<&'a mut Step> {
    run.steps.iter_mut().rev().find(|s| s.name == name)
}

/// Reads a record. `head` is its first [`HEAD`] bytes at most; `tail` its last ones when it is longer than that.
pub fn parse(head: &[u8], tail: Option<&[u8]>) -> Run {
    let mut run = Run { too_long: tail.is_some(), ..Run::default() };
    let mut lines = head.split(|&b| b == b'\n');
    run.readable = lines.next() == Some(b"una-run\t1") && head.contains(&b'\n');
    if !run.readable {
        return run;
    }
    let mut results = 0usize;
    let mut rest: Vec<&[u8]> = lines.collect();
    let last = rest.pop().unwrap_or(b"");
    match tail {
        // A line without its newline is still being written, or was never finished: `partial` is damage once the run is over.
        None => run.partial = !last.is_empty(),
        // The middle is not read. Its end is, so that a long record is not taken for a run that died.
        Some(t) => rest.extend(t.split(|&b| b == b'\n').skip(1)),
    }
    if let Some(t) = tail {
        rest.pop();
        run.partial = t.last() != Some(&b'\n');
    }
    for raw in rest {
        match line(raw) {
            Some(l) => take(&mut run, &l, &mut results),
            None => run.damaged = run.damaged.saturating_add(1),
        }
    }
    run
}

fn take(run: &mut Run, l: &Line, results: &mut usize) {
    match l.kind.as_slice() {
        b"run" => {
            run.damaged = run.damaged.saturating_add(u32::from(run.begin.is_some())); // a second one
            run.verb = l.text("verb");
            run.args = l.text("args");
            run.branch = l.text("branch");
            run.sha = l.text("sha");
            run.dirty = l.num("dirty") == Some(1);
            run.feats = l.text("feats");
            run.begin = Some(l.at);
            let proc = l.text("proc");
            let mut p = proc.splitn(3, ':').map(ToString::to_string);
            run.process = Process {
                pid: l.num("pid").and_then(|n| u32::try_from(n).ok()).unwrap_or(0),
                boot: p.next().filter(|s| s != "-").unwrap_or_default(),
                space: p.next().unwrap_or_default(),
                started: p.next().unwrap_or_default(),
            };
        }
        b"plan" => {
            run.damaged = run.damaged.saturating_add(u32::from(!run.plan.is_empty()));
            let steps = l.raw("steps").unwrap_or(b"");
            run.plan = steps.split(|&b| b == b',').filter(|s| !s.is_empty()).take(STEPS).map(|s| field(s, VALUE)).collect();
        }
        b"step" => {
            if run.steps.len() >= STEPS {
                run.too_long = true;
                return;
            }
            run.steps.push(Step {
                name: l.text("name"),
                begin: Some(l.at),
                log: l.log(),
                part: Part { from: l.num("from").unwrap_or(0), to: None },
                err: Some(l.text("err")).filter(|s| !s.is_empty()),
                err_part: Part { from: l.num("err-from").unwrap_or(0), to: None },
                of: l.num("of").unwrap_or(0),
                tests: l.num("tests") == Some(1),
                went: match l.raw("out") {
                    Some(b"terminal") => Went::Terminal,
                    Some(b"caller") => Went::Caller,
                    _ => Went::NotSaid,
                },
                ..Step::default()
            });
        }
        b"log" => {
            if let (Some(s), Some(log)) = (find(run, &l.text("name")), l.log()) {
                s.log = Some(log);
                s.part = Part { from: l.num("from").unwrap_or(0), to: None };
            }
        }
        b"output" => run.output = run.output.take().or(l.log()),
        b"kept" => {
            let (old, cut) = (l.text("old"), l.num("cut").unwrap_or(0));
            if run.output.as_ref() == Some(&old) {
                run.output = l.log();
            }
            for s in &mut run.steps {
                for (log, part) in [(&mut s.log, &mut s.part), (&mut s.err, &mut s.err_part)] {
                    if log.as_ref() != Some(&old) {
                        continue;
                    }
                    // What was before the cut was not kept.
                    *log = l.log().filter(|_| part.to.is_none_or(|t| t > cut || t == part.from));
                    *part = Part { from: part.from.saturating_sub(cut), to: part.to.map(|t| t.saturating_sub(cut)) };
                }
            }
        }
        b"result" => {
            *results += 1;
            if *results > RESULTS {
                run.too_long = true;
                return;
            }
            let out = Outcome { name: l.text("name"), verdict: l.verdict(), log: l.log(), why: l.text("why") };
            match find(run, &l.text("step")) {
                Some(s) => s.results.push(out),
                None => run.damaged = run.damaged.saturating_add(1), // the line that began its step is not there
            }
        }
        b"step-end" => {
            let name = l.text("name");
            if find(run, &name).is_none_or(|s| s.end.is_some()) {
                // An end without its beginning: that line was lost. What it says still counts, and so does the loss.
                run.damaged = run.damaged.saturating_add(1);
                if run.steps.len() >= STEPS {
                    run.too_long = true;
                    return;
                }
                run.steps.push(Step { name: name.clone(), ..Step::default() });
            }
            if let Some(s) = find(run, &name) {
                s.end = Some(l.at);
                s.verdict = Some(l.verdict());
                s.code = l.num("rc");
                s.passed = l.num("pass");
                s.notrun = l.num("notrun").unwrap_or(0);
                s.failed = l.num("fail").unwrap_or(0);
                s.skips = l.num("skips").unwrap_or(0);
                s.why = l.text("why");
                s.missing = l.text("missing");
                s.unseen = l.raw("parts").is_some_and(|p| p != b"seen");
                s.log = l.log().or(s.log.take());
                s.part.to = l.num("to").or(s.part.to);
                s.err_part.to = l.num("err-to").or(s.err_part.to);
            }
        }
        b"end" => {
            if run.end.is_some() {
                run.damaged = run.damaged.saturating_add(1);
            }
            // An `rc` or `done` that cannot be read is not a pass.
            run.end = Some(End { at: l.at, code: l.num("rc").unwrap_or(1), done: l.num("done") == Some(1) });
        }
        _ => {}
    }
}
