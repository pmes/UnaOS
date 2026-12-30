// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! File times under the bench's next kernel (`--set stamps-ns`, `--set stamps-fat`): bench (57) and (58), not read in our copy.
//!
//! UnaFS: the stamps of a volume are ONE rising sequence, each at least 1 ns above the last given, across a restart and a clock set back. A
//! file that cannot keep nanoseconds (`--no-room`) gets the next whole second instead, and the sequence goes on from there. FAT: whole seconds.
//!
//! The lane does not see an ordinary write, only the time the host gave it. It does see every open for writing. So whenever a file's time is
//! asked for, first every file written since the last question is stamped, in the order the host says they were written. The stamp becomes the
//! file's time on the host, and an attribute says it is ours: a time that differs from it is a new write. The volume is the home folder,
//! and its last stamp an attribute of it: files elsewhere, and folders, keep the host's times.

use crate::names;
use crate::sup::{Call, Reply, Sup};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CString;
use std::os::unix::fs::MetadataExt;

pub const UTIMENSAT: u32 = 280;
const NOW: i64 = 0x3fff_ffff;
const OMIT: i64 = 0x3fff_fffe;
const SEC: i64 = 1_000_000_000;
/// Stamps kept free at the start of a run for what was edited between two runs.
const BETWEEN: i64 = 1_000_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Set {
    Ns,
    Fat,
}

#[derive(Debug, Default, Clone)]
pub struct Room {
    /// A file whose path fits one of these (`*` = any run of letters) keeps no nanoseconds.
    pub paths: Vec<String>,
    /// And every n-th new file (0 = none).
    pub every: u64,
}

pub fn fits(pat: &str, s: &str) -> bool {
    match pat.split_once('*') {
        None => pat == s,
        Some((a, rest)) => s.strip_prefix(a).is_some_and(|s| (0..=s.len()).any(|i| s.is_char_boundary(i) && fits(rest, &s[i..]))),
    }
}

/// The rising sequence.
#[derive(Default, Debug)]
pub struct Clock {
    pub last: i64,
    /// The last stamp and the time of day at the end of the run before, and when this one began.
    before: i64,
    ended: i64,
    began: i64,
    /// What this run opened for writing: path -> when.
    written: BTreeMap<String, i64>,
    between: BTreeSet<i64>,
    new_files: u64,
    pub no_room: BTreeSet<String>,
    /// Stamps answered that lay ahead of the clock: how many, the furthest in ns, the first file.
    pub ahead: (u64, i64, String),
    pub set_by_program: BTreeMap<String, u64>,
}

impl Clock {
    pub fn start(before: i64, ended: i64, now: i64) -> Clock {
        Clock { last: before + BETWEEN, before, ended: if ended == 0 { now } else { ended }, began: now, ..Clock::default() }
    }

    /// The stamp of a write the host dates `real`. `None` = the file is older than this volume's first run: its time stands.
    pub fn next(&mut self, real: i64, by_us: bool, room: bool) -> Option<i64> {
        let up = |s: i64| if room { s } else { up_to_second(s) };
        let s = if by_us || real > self.began {
            up(real.max(self.last + 1))
        } else if real > self.ended {
            // edited between two runs: above the last stamp of the run before
            let mut s = up(real.max(self.before + 1));
            while !self.between.insert(s) {
                s = up(s + 1);
            }
            s
        } else {
            return None;
        };
        self.last = self.last.max(s);
        Some(s)
    }
}

fn up_to_second(s: i64) -> i64 {
    (s + SEC - 1).div_euclid(SEC) * SEC
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as i64)
}

pub fn mtime(m: &std::fs::Metadata) -> i64 {
    m.mtime() * SEC + m.mtime_nsec()
}

const STAMP: &std::ffi::CStr = c"user.una.stamp";
const LAST: &std::ffi::CStr = c"user.una.last";

fn attr(path: &str, name: &std::ffi::CStr) -> Option<String> {
    let p = CString::new(path).ok()?;
    let mut b = [0u8; 64];
    let n = unsafe { libc::getxattr(p.as_ptr(), name.as_ptr(), b.as_mut_ptr() as *mut _, b.len()) };
    (n > 0).then(|| String::from_utf8_lossy(&b[..n as usize]).into_owned())
}

fn set_attr(path: &str, name: &std::ffi::CStr, v: &str) -> bool {
    CString::new(path).is_ok_and(|p| unsafe { libc::setxattr(p.as_ptr(), name.as_ptr(), v.as_ptr() as *const _, v.len(), 0) } == 0)
}

/// Access and modification time, each a stamp or `None` = as it is.
fn set_times(path: &str, t: [Option<i64>; 2]) -> i64 {
    let Ok(p) = CString::new(path) else { return -22 };
    let t = t.map(|t| t.map_or(libc::timespec { tv_sec: 0, tv_nsec: OMIT }, |s| libc::timespec { tv_sec: s.div_euclid(SEC), tv_nsec: s.rem_euclid(SEC) }));
    if unsafe { libc::utimensat(libc::AT_FDCWD, p.as_ptr(), t.as_ptr(), 0) } == 0 { 0 } else { -(std::io::Error::last_os_error().raw_os_error().unwrap_or(5) as i64) }
}

impl Sup<'_> {
    fn rising(&self) -> bool {
        self.cfg.stamps == Some(Set::Ns) && !self.cfg.off
    }

    pub fn stamps_begin(&mut self) -> Result<(), String> {
        if !self.rising() {
            return Ok(());
        }
        let h = self.cfg.home.clone();
        let old = attr(&h, LAST).unwrap_or_default();
        let mut w = old.split(' ').map(|x| x.parse::<i64>().unwrap_or(0));
        self.clock = Clock::start(w.next().unwrap_or(0), w.next().unwrap_or(0), now());
        self.stamps_end().then_some(()).ok_or(format!("{h}: its file system keeps no user attributes, which --set stamps-ns needs"))
    }

    /// The volume's last stamp, kept for the next run.
    pub fn stamps_end(&mut self) -> bool {
        !self.rising() || set_attr(&self.cfg.home, LAST, &format!("{} {}", self.clock.last, now()))
    }

    /// The program opened `path` for writing, or gave a file that name.
    pub fn written(&mut self, path: &str) {
        if self.rising() {
            self.clock.written.insert(path.to_string(), now());
        }
    }

    /// `(ours, keeps no nanoseconds)`: the mark a stamped file bears.
    fn mark(path: &str, m: &std::fs::Metadata) -> (bool, bool) {
        let a = attr(path, STAMP).unwrap_or_default();
        let (s, n) = a.strip_suffix(" n").map_or((a.as_str(), false), |s| (s, true));
        (s.parse() == Ok(mtime(m)), n)
    }

    fn has_room(&mut self, path: &str, was_none: bool) -> bool {
        if was_none {
            return false;
        }
        let new = attr(path, STAMP).is_none();
        self.clock.new_files += new as u64;
        let r = &self.cfg.room;
        let none = r.paths.iter().any(|p| fits(p, path)) || (new && r.every != 0 && self.clock.new_files.is_multiple_of(r.every));
        if none {
            self.clock.no_room.insert(path.to_string());
        }
        !none
    }

    /// Stamp everything written since the last question, and `also`, in the order it was written.
    fn settle(&mut self, also: Option<&str>) {
        let t = now();
        let mut w: Vec<(i64, String, bool, bool)> = Vec::new();
        let paths: Vec<String> = self.clock.written.keys().cloned().chain(also.filter(|a| !self.clock.written.contains_key(*a)).map(String::from)).collect();
        for p in paths {
            let by_us = self.clock.written.contains_key(&p);
            let Ok(m) = std::fs::metadata(&p) else {
                self.clock.written.remove(&p);
                continue;
            };
            let (ours, none) = Self::mark(&p, &m);
            if m.is_file() && !ours {
                w.push((mtime(&m), p, by_us, none));
            } else if self.clock.written.get(&p).is_some_and(|w| t - w > 5 * SEC) {
                // it may be open still and written later: it was looked at again for five seconds
                self.clock.written.remove(&p);
            }
        }
        w.sort();
        for (real, p, by_us, none) in w {
            let room = self.has_room(&p, none);
            if let Some(s) = self.clock.next(real, by_us, room) {
                if s != real {
                    set_times(&p, [None, Some(s)]);
                }
                self.keep(&p, s, room);
                if by_us {
                    self.clock.written.insert(p, t);
                }
            }
        }
    }

    fn keep(&self, path: &str, s: i64, room: bool) {
        set_attr(path, STAMP, &format!("{s}{}", if room { "" } else { " n" }));
    }

    /// Seconds and nanoseconds of the time of the file `path`, as the set answers them.
    pub fn stamp(&mut self, set: Set, path: &str, file: bool, real: i64) -> (u64, u32) {
        if set == Set::Fat {
            return (real.div_euclid(SEC) as u64, 0);
        }
        if !path.starts_with(&self.cfg.home) {
            return (real.div_euclid(SEC) as u64, real.rem_euclid(SEC) as u32); // another volume: its own times
        }
        self.settle(file.then_some(path));
        let s = std::fs::metadata(path).map_or(real, |m| mtime(&m));
        let lead = s - now();
        if lead > 0 {
            let a = &mut self.clock.ahead;
            if a.0 == 0 {
                a.2 = path.to_string();
            }
            (a.0, a.1) = (a.0 + 1, a.1.max(lead));
        }
        (s.div_euclid(SEC) as u64, s.rem_euclid(SEC) as u32)
    }

    /// `utimensat`, which both sets serve, on a file that is there and may be written.
    pub fn set_file_times(&mut self, set: Set, c: &Call, path: &str) -> Reply {
        let mut ts = [[0, NOW]; 2]; // access, modification
        if c.a[2] != 0 {
            for (i, w) in ts.iter_mut().flatten().enumerate() {
                match self.u64_at(c, c.a[2] + 8 * i as u64) {
                    Some(v) => *w = v as i64,
                    None => return Reply::Value(-14),
                }
            }
        }
        if ts.iter().any(|t| t[1] != NOW && t[1] != OMIT && !(0..SEC).contains(&t[1])) {
            return Reply::Value(-22);
        }
        let how = format!("{} access {} modification {}", if c.a[1] == 0 { "by descriptor" } else { "by path" }, word(ts[0]), word(ts[1]));
        *self.clock.set_by_program.entry(how.clone()).or_default() += 1;
        self.note(c.tid, &format!("{} \"{path}\" {how}: {ts:?}", names::name(UTIMENSAT)));
        if set == Set::Fat {
            let t = ts.map(|t| if t[1] == OMIT { None } else { Some(if t[1] == NOW { now().div_euclid(SEC) } else { t[0] } * SEC) });
            return Reply::Value(set_times(path, t));
        }
        self.settle(None);
        let Ok(m) = std::fs::metadata(path) else { return Reply::Value(-2) };
        let none = Self::mark(path, &m).1;
        let room = self.has_room(path, none);
        let s = match ts[1] {
            [_, OMIT] => mtime(&m),
            [_, NOW] => self.clock.next(now(), true, room).unwrap_or(0),
            [s, n] if room => s * SEC + n,
            // a time that is given, on a file that cannot keep it: up to the second, and the sequence with it
            [s, n] => {
                let v = up_to_second(s * SEC + n);
                self.clock.last = self.clock.last.max(v);
                v
            }
        };
        let access = match ts[0] {
            [_, OMIT] => None,
            [_, NOW] => Some(s),
            [s, n] => Some(s * SEC + n),
        };
        let r = set_times(path, [access, Some(s)]);
        self.keep(path, s, room);
        Reply::Value(r)
    }

    pub fn stamps_report(&self) -> String {
        let Some(set) = self.cfg.stamps.filter(|_| !self.cfg.off) else { return String::new() };
        let c = &self.clock;
        let mut o = match set {
            Set::Fat => "\nFILE TIMES as bench (57) says them for FAT: whole seconds; AN EDIT MAY BE MISSED\n".to_string(),
            Set::Ns => format!("\nFILE TIMES as bench (57) and (58) say them for UnaFS: {} files that keep no nanoseconds; {} answers lay ahead of the clock, by at most {} ms{}\n",
                c.no_room.len(), c.ahead.0, c.ahead.1 / 1_000_000, if c.ahead.0 > 0 { format!(" (first {})", c.ahead.2) } else { String::new() }),
        };
        for p in c.no_room.iter().take(8) {
            o += &format!("  no room: {p}\n");
        }
        for (k, n) in &c.set_by_program {
            o += &format!("  {n:>6} times set by a program, {k}\n");
        }
        o
    }
}

fn word(t: [i64; 2]) -> &'static str {
    match t[1] {
        NOW => "UTIME_NOW",
        OMIT => "UTIME_OMIT",
        _ => "a given time",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_rising_sequence() {
        let mut c = Clock::start(0, 0, 10 * SEC);
        assert_eq!(c.next(9 * SEC, false, true), None); // older than the volume's first run
        assert_eq!(c.next(11 * SEC + 5, true, true), Some(11 * SEC + 5));
        assert_eq!(c.next(11 * SEC + 5, true, true), Some(11 * SEC + 6)); // the same moment
        assert_eq!(c.next(11 * SEC + 7, true, false), Some(12 * SEC)); // no room: the next whole second
        assert_eq!(c.next(11 * SEC + 8, true, true), Some(12 * SEC + 1)); // and on from there
        assert_eq!(c.next(3, true, true), Some(12 * SEC + 2)); // a clock set back
    }

    #[test]
    fn an_edit_between_two_runs_is_above_the_run_before_and_below_the_next() {
        let (last, ended, began) = (12 * SEC, 11 * SEC + 9, 11 * SEC + 500);
        let mut c = Clock::start(last, ended, began);
        let a = c.next(11 * SEC + 100, false, true).unwrap();
        let b = c.next(11 * SEC + 90, false, true).unwrap();
        assert!(a > last && b > last && a != b);
        assert!(c.next(began + 1, true, true).unwrap() > a.max(b));
        assert_eq!(c.next(ended - 1, false, true), None);
        assert_eq!(Clock::start(last, ended, began).next(11 * SEC + 100, false, false), Some(13 * SEC));
    }

    #[test]
    fn patterns() {
        for (p, s, y) in [("*/a.rs", "/x/y/a.rs", true), ("*.rlib", "/x/liba.rlib", true), ("*dep-*", "/t/dep-lib", true), ("/x", "/x/y", false), ("*b", "abc", false)] {
            assert_eq!(fits(p, s), y, "{p} {s}");
        }
    }
}
