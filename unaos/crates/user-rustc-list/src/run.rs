// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Starts the rustcs of a list, several at once.

use std::fs;
use std::num::NonZero;
use std::path::Path;
use std::process::Command;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

use crate::list::{List, Rustc};

/// `PATH` is for the linker of a procedural macro on Linux, `TMPDIR` for where rustc may write.
const PASSED_ON: [&str; 2] = ["PATH", "TMPDIR"];

#[derive(Clone, Copy, PartialEq)]
enum State {
    Waiting,
    Running,
    Done,
}

struct Progress {
    states: Vec<State>,
    finished: usize,
    /// Why no more are started.
    failed: Option<String>,
}

/// Runs the first `most` of them, up to `jobs` at once. One starts as soon as those that it needs are
/// done, and of several that can start it is the one that is first in the list. After a failure no more
/// are started, and those that run come to their end.
pub fn all(program: &Path, list: &List, most: usize, jobs: NonZero<usize>) -> Result<(), String> {
    let rustcs = &list.rustcs[..most.min(list.rustcs.len())];
    let progress = Progress { states: vec![State::Waiting; rustcs.len()], finished: 0, failed: None };
    let (progress, changed) = (Mutex::new(progress), Condvar::new());
    let work = || {
        let mut now = lock(&progress);
        loop {
            if now.failed.is_some() || !now.states.contains(&State::Waiting) {
                return;
            }
            let ready = |i: &usize| {
                now.states[*i] == State::Waiting && rustcs[*i].needs.iter().all(|&n| now.states[n] == State::Done)
            };
            let Some(next) = (0..rustcs.len()).find(ready) else {
                now = changed.wait(now).unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            now.states[next] = State::Running;
            drop(now);
            let began = Instant::now();
            let result = one(program, &rustcs[next], &list.every);
            now = lock(&progress);
            now.finished += 1;
            let (count, name) = (now.finished, rustcs[next].crate_name());
            println!("{count} of {}: {name} {:.1} s", rustcs.len(), began.elapsed().as_secs_f32());
            match result {
                Ok(()) => now.states[next] = State::Done,
                Err(why) => now.failed = Some(rustcs[next].record.wrong(format!("{name}: {why}"))),
            }
            changed.notify_all();
        }
    };
    thread::scope(|scope| {
        for _ in 1..jobs.get().min(rustcs.len()) {
            // Fewer threads than wanted are no reason to stop.
            let _ = thread::Builder::new().spawn_scoped(scope, work);
        }
        work();
    });
    progress.into_inner().unwrap_or_else(PoisonError::into_inner).failed.map_or(Ok(()), Err)
}

fn lock(progress: &Mutex<Progress>) -> MutexGuard<'_, Progress> {
    progress.lock().unwrap_or_else(PoisonError::into_inner)
}

fn one(program: &Path, rustc: &Rustc, every: &[String]) -> Result<(), String> {
    // rustc makes this folder itself, but only after it has written the .d file there.
    if let Some(folder) = rustc.value_of("--out-dir") {
        fs::create_dir_all(folder).map_err(|e| format!("{folder}: {e}"))?;
    }
    let mut command = Command::new(program);
    command.args(rustc.arguments()).args(every).current_dir(&rustc.folder).env_clear();
    for name in PASSED_ON {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command.envs(rustc.variables.iter().map(|(name, value)| (name, value)));
    let status = command.status().map_err(|e| format!("{}: {e}", program.display()))?;
    if status.success() { Ok(()) } else { Err(status.to_string()) }
}
