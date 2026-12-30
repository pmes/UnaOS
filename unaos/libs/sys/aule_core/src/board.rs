// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! Every run of every worktree, kept up to date within bounds.

use crate::clean::field;
use crate::host::{Alive, Host, Now, Refused, Stat};
use crate::model::{Run, State, rank, state};
use crate::record::{HEAD, TAIL, log_name_ok, parse};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// Runs held, and bytes of records read for them: past either the oldest are left out, and the view says so.
pub const RUNS: usize = 200;
const BYTES: u64 = 24 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Entry {
    pub tree: u32,
    pub tree_name: String,
    /// The run's folder.
    pub id: String,
    pub run: Run,
    pub state: State,
    /// When the log of its running step was last written, Unix seconds.
    pub output: Option<u64>,
    stat: Option<Stat>,
}

#[derive(Clone, Debug, Default)]
pub struct Board {
    /// In the order they are shown.
    pub runs: Vec<Entry>,
    /// How many there are, held or not.
    pub all: usize,
    /// Records that are there and could not be read when they were last looked for.
    pub unread: usize,
    pub now: Now,
}

/// `20261229T140211Z-48213`: the one form a run's folder has. Anything else in a runs folder is not looked at.
pub fn run_name_ok(s: &str) -> bool {
    let b = s.as_bytes();
    let digits = |r: &[u8]| !r.is_empty() && r.iter().all(u8::is_ascii_digit);
    b.len() > 17 && b.len() <= 32 && digits(&b[..8]) && b[8] == b'T' && digits(&b[9..15]) && &b[15..17] == b"Z-" && digits(&b[17..])
}

impl Board {
    /// Looks for new and removed runs. Cheap enough for every few seconds; [`Board::turn`] is for every one.
    pub fn scan(&mut self, host: &mut dyn Host) {
        let mut names: Vec<(String, u32, String)> = Vec::new();
        for t in host.trees() {
            let mut runs = host.runs(t.key);
            runs.retain(|r| run_name_ok(r));
            let name = field(t.name.as_bytes(), 60);
            names.extend(runs.into_iter().map(|r| (r, t.key, name.clone())));
        }
        self.all = names.len();
        self.unread = 0;
        names.sort_by(|a, b| b.0.cmp(&a.0)); // the name begins with the time: newest first
        names.truncate(RUNS);
        let mut old = core::mem::take(&mut self.runs);
        for (id, tree, tree_name) in names {
            match old.iter().position(|e| e.tree == tree && e.id == id) {
                Some(i) => self.runs.push(old.swap_remove(i)),
                None => self.runs.push(Entry { tree, tree_name, id, run: Run::default(), state: State::Unreadable, output: None, stat: None }),
            }
        }
        self.turn(host);
    }

    /// Reads what changed in the runs that are held.
    pub fn turn(&mut self, host: &mut dyn Host) {
        self.now = host.now();
        self.runs.sort_by(|a, b| b.id.cmp(&a.id));
        let (mut bytes, mut unread) = (0u64, 0usize);
        self.runs.retain_mut(|e| {
            let stat = match host.stat(e.tree, &e.id, "record") {
                Ok(s) => s,
                Err(why) => {
                    unread += usize::from(why != Refused::Gone);
                    return false;
                }
            };
            bytes = bytes.saturating_add(stat.len.min((HEAD + TAIL) as u64));
            if bytes > BYTES {
                return false;
            }
            if e.stat != Some(stat) {
                let Some(run) = load(host, e, stat.len) else { return false };
                e.run = run;
                e.stat = Some(stat);
            }
            let mut alive = Alive::Unknown;
            if e.run.readable && e.run.end.is_none() {
                alive = host.alive(&e.run.process);
                if alive == Alive::No && e.state != State::Died {
                    // It may have written its end and gone since the record was read: it is read once more before it is called dead.
                    let Ok(stat) = host.stat(e.tree, &e.id, "record") else { return false };
                    let Some(run) = load(host, e, stat.len) else { return false };
                    e.run = run;
                    e.stat = Some(stat);
                }
            }
            let open = e.run.open().filter(|_| e.run.end.is_none()).map(|i| &e.run.steps[i]);
            let logs = open.into_iter().flat_map(|s| [&s.log, &s.err]).flatten().filter(|l| log_name_ok(l));
            e.output = logs.filter_map(|l| host.stat(e.tree, &e.id, l).ok()).map(|s| s.written).max();
            e.state = state(&e.run, alive);
            true
        });
        self.unread = self.unread.saturating_add(unread);
        let now = &self.now;
        self.runs.sort_by_key(|e| rank(&e.run, e.state, now));
    }
}

fn load(host: &mut dyn Host, e: &Entry, len: u64) -> Option<Run> {
    let head = part(host, e, 0, len.min(HEAD as u64))?;
    let over = len > HEAD as u64;
    let tail = if over {
        let at = len.saturating_sub(TAIL as u64).max(HEAD as u64);
        Some(part(host, e, at, len - at)?)
    } else {
        None
    };
    Some(parse(&head, tail.as_deref()))
}

fn part(host: &mut dyn Host, e: &Entry, at: u64, len: u64) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; usize::try_from(len).ok()?];
    let mut got = 0usize;
    while got < buf.len() {
        match host.read(e.tree, &e.id, "record", at.saturating_add(got as u64), &mut buf[got..]) {
            Ok(0) => break,
            Ok(n) => got = got.saturating_add(n).min(buf.len()),
            Err(_) => return None,
        }
    }
    buf.truncate(got);
    Some(buf)
}
