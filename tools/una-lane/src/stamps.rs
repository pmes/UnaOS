// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! File times as the bench's next kernel gives them (`--set stamps-ns`, `--set stamps-fat`): docs/dev/OS/09_FILESYSTEM/unafs-records.md
//! R7a (rules 1 to 4) and R12a at d3440535e, with `UnaFS::stamp_at` and `whole` of that sha where the text leaves a step open. Their file
//! system is not in our tree; how linuxabi passes the times on is not read in our copy.
//!
//! UnaFS: the stamps of a volume are one rising sequence, across a restart. A file with no room for nanoseconds (`--no-room`) gets the next
//! whole second, twice at most before the clock has caught up, then its stamp's own second. When the clock is set back the sequence goes on
//! from the last stamp, which is said once a run; only a clock somebody set a day or more back takes it along. A time that a program gives is kept as given and is no part of the sequence. FAT: times to 2 s.
//!
//! The lane does not see an ordinary write, only the time the host gave it. It does see every open for writing. So whenever a file's time is
//! asked for, first every file written since the last question is stamped, in the order the host says they were written. The stamp becomes the
//! file's time on the host, and an attribute says it is ours: a time that differs from it is a new write. The volume is the home folder,
//! and its last stamp an attribute of it: files elsewhere, and folders, keep the host's times.
//! `--clock-shift` moves the clock the volume is stamped by, not the one the program reads.

use crate::names;
use crate::sup::{Call, Reply, Sup};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CString;
use std::os::unix::fs::MetadataExt;

pub const UTIMENSAT: u32 = 280;
const NOW: i64 = 0x3fff_ffff;
const OMIT: i64 = 0x3fff_fffe;
const SEC: i64 = 1_000_000_000;
const DAY: i64 = 86_400 * SEC;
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

/// The sequence of a volume: `last` and `rounded` of UnaFS, in ns since 1970.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seq {
    pub last: i64,
    /// How often it was rounded up to a whole second since the clock was last above it.
    pub rounded: i64,
}

/// What a stamp has to say beside itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Word {
    Nothing,
    /// The clock was set back a day or more, and the sequence went with it.
    SetBack,
    /// A file without room got its own second, which keeps no order.
    Cut,
}

impl Seq {
    /// How far a clock that says `now` lies behind, if that is far enough to be said.
    pub fn behind(&self, now: i64) -> Option<i64> {
        Some(self.last - now).filter(|b| self.last != 0 && *b >= (2 + self.rounded) * SEC)
    }

    /// The time of a change made when the clock says `now` (`stamp_at`, then `whole` for a file without room). `sure`: somebody set this clock.
    pub fn stamp(&mut self, now: i64, sure: bool, room: bool) -> (i64, Word) {
        let mut word = Word::Nothing;
        if now > self.last {
            *self = Seq { last: now, rounded: 0 };
        } else if sure && self.last - now >= DAY {
            *self = Seq { last: now, rounded: 0 };
            word = Word::SetBack;
        } else {
            self.last += 1;
        }
        let own = self.last.div_euclid(SEC);
        if room || self.last % SEC == 0 {
            return (self.last, word);
        }
        if self.rounded >= 2 {
            return (own * SEC, Word::Cut);
        }
        *self = Seq { last: (own + 1) * SEC, rounded: self.rounded + 1 };
        (self.last, word)
    }
}

#[derive(Default, Debug)]
pub struct Clock {
    pub seq: Seq,
    /// The sequence as the run before left it: what was edited between the two runs is stamped from there.
    before: Seq,
    /// The host's time at the end of the run before, and when this one began.
    ended: i64,
    began: i64,
    /// What this run opened for writing: path -> when.
    written: BTreeMap<String, i64>,
    new_files: u64,
    pub no_room: BTreeSet<String>,
    /// Stamps answered that lay ahead of the volume's clock: how many, the furthest in ns, the first file.
    pub ahead: (u64, i64, String),
    pub cut: u64,
    /// The first time this run found the clock behind: by so many ns.
    pub behind: Option<i64>,
    pub set_back: u64,
    pub set_by_program: BTreeMap<String, u64>,
}

impl Clock {
    /// `ended` 0 = the volume's first run.
    pub fn start(before: Seq, ended: i64, now: i64) -> Clock {
        let seq = if before.last == 0 { before } else { Seq { last: before.last + BETWEEN, ..before } };
        Clock { seq, before, ended: if ended == 0 { now } else { ended }, began: now, ..Clock::default() }
    }

    /// The stamp of a write the host dates `real`, on a volume whose clock is `shift` off the host's. `None` = the file is older than the
    /// volume's first run: its time stands.
    pub fn next(&mut self, real: i64, by_us: bool, room: bool, shift: i64, sure: bool) -> Option<i64> {
        let seq = if by_us || real > self.began { &self.seq } else { &self.before };
        if real >= self.ended && let Some(b) = seq.behind(real + shift).filter(|_| self.behind.is_none()) {
            eprintln!("una-lane: the clock is {} s behind the last file time of this volume; a file brought in with its own date may look older than what was built from it, and a build may miss it", b / SEC);
            self.behind = Some(b);
        }
        let (s, word) = if by_us || real > self.began {
            self.seq.stamp(real + shift, sure, room)
        } else if real >= self.ended {
            let r = self.before.stamp(real + shift, sure, room);
            if r.1 == Word::SetBack || self.before.last > self.seq.last {
                self.seq = Seq { last: self.before.last + BETWEEN, ..self.before };
            }
            r
        } else {
            return None;
        };
        self.cut += (word == Word::Cut) as u64;
        self.set_back += (word == Word::SetBack) as u64;
        Some(s)
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as i64)
}

/// The tick the host dates its files by: up to some ms behind [`now`], and no file written from now on is dated before it.
fn tick() -> i64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_REALTIME_COARSE, &mut t) };
    t.tv_sec * SEC + t.tv_nsec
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
        let mut w = || w.next().unwrap_or(0);
        let (last, ended, rounded) = (w(), w(), w());
        self.clock = Clock::start(Seq { last, rounded }, ended, tick());
        self.stamps_end().then_some(()).ok_or(format!("{h}: its file system keeps no user attributes, which --set stamps-ns needs"))
    }

    /// The volume's last stamp, kept for the next run. (Theirs keeps no count of the round-ups over a mount; the runs of the lane are one boot.)
    pub fn stamps_end(&mut self) -> bool {
        if !self.rising() {
            return true;
        }
        self.settle(None);
        set_attr(&self.cfg.home, LAST, &format!("{} {} {}", self.clock.seq.last, tick(), self.clock.seq.rounded))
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
            if let Some(s) = self.clock.next(real, by_us, room, self.cfg.shift, self.cfg.sure) {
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
            return ((real + self.cfg.shift).div_euclid(2 * SEC) as u64 * 2, 0); // kept to 2 s
        }
        if !path.starts_with(&self.cfg.home) {
            return (real.div_euclid(SEC) as u64, real.rem_euclid(SEC) as u32); // another volume: its own times
        }
        self.settle(file.then_some(path));
        let s = std::fs::metadata(path).map_or(real, |m| mtime(&m));
        let lead = s - now() - self.cfg.shift;
        if lead > 0 {
            let a = &mut self.clock.ahead;
            if a.0 == 0 {
                a.2 = path.to_string();
            }
            (a.0, a.1) = (a.0 + 1, a.1.max(lead));
        }
        (s.div_euclid(SEC) as u64, s.rem_euclid(SEC) as u32)
    }

    /// `utimensat`, which both sets serve (and `futimesat`, `utimes` where the copy does), on a file that is there and may be written.
    pub fn set_file_times(&mut self, set: Set, c: &Call, path: &str) -> Reply {
        let mut ts = [[0, NOW]; 2]; // access, modification
        let (at, micro) = (if c.nr == 235 { c.a[1] } else { c.a[2] }, c.nr != UTIMENSAT);
        if at != 0 {
            for (i, w) in ts.iter_mut().flatten().enumerate() {
                match self.u64_at(c, at + 8 * i as u64) {
                    Some(v) => *w = v as i64,
                    None => return Reply::Value(-14),
                }
            }
        }
        if micro && at != 0 {
            if ts.iter().any(|t| !(0..1_000_000).contains(&t[1])) {
                return Reply::Value(-22);
            }
            ts.iter_mut().for_each(|t| t[1] *= 1000);
        }
        if ts.iter().any(|t| t[1] != NOW && t[1] != OMIT && !(0..SEC).contains(&t[1])) {
            return Reply::Value(-22);
        }
        let how = format!("{} access {} modification {}", if c.nr != 235 && c.a[1] == 0 { "by descriptor" } else { "by path" }, word(ts[0]), word(ts[1]));
        *self.clock.set_by_program.entry(how.clone()).or_default() += 1;
        self.note(c.tid, &format!("{} \"{path}\" {how}: {ts:?}", names::name(c.nr)));
        if set == Set::Fat {
            let t = ts.map(|t| if t[1] == OMIT { None } else { Some(if t[1] == NOW { now() + self.cfg.shift } else { t[0] * SEC }.div_euclid(2 * SEC) * 2 * SEC) });
            return Reply::Value(set_times(path, t));
        }
        self.settle(None);
        let Ok(m) = std::fs::metadata(path) else { return Reply::Value(-2) };
        let none = Self::mark(path, &m).1;
        let room = self.has_room(path, none);
        let s = match ts[1] {
            [_, OMIT] => mtime(&m),
            [_, NOW] => self.clock.next(now(), true, room, self.cfg.shift, self.cfg.sure).unwrap_or(0),
            // as given, cut to the second where there is no room; the sequence does not go on from it
            [s, n] => s * SEC + if room { n } else { 0 },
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
        let mut o = format!("\nFILE TIMES as unafs-records.md R7a and R12a at d3440535e say them: ");
        o += &match set {
            Set::Fat => "FAT, to 2 s: AN EDIT WITHIN TWO SECONDS OF A BUILD IS NOT BUILT\n".to_string(),
            Set::Ns => format!("UnaFS: {} files with no room for nanoseconds; {} answers lay ahead of the clock, by at most {} ms{}; {} stamps cut to their own second; the clock was {} s behind; {} times the sequence went back with it\n",
                c.no_room.len(), c.ahead.0, c.ahead.1 / 1_000_000, if c.ahead.0 > 0 { format!(" (first {})", c.ahead.2) } else { String::new() }, c.cut, c.behind.unwrap_or(0) / SEC, c.set_back),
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

    const T: i64 = 1_000 * SEC;

    #[test]
    fn one_rising_sequence() {
        let mut c = Clock::start(Seq::default(), 0, 10 * SEC);
        let mut next = |real, by_us, room| c.next(real, by_us, room, 0, true);
        assert_eq!(next(9 * SEC, false, true), None); // older than the volume's first run
        assert_eq!(next(11 * SEC + 5, true, true), Some(11 * SEC + 5));
        assert_eq!(next(11 * SEC + 5, true, true), Some(11 * SEC + 6)); // rule 2: the same moment
        assert_eq!(next(11 * SEC + 7, true, false), Some(12 * SEC)); // rule 4: the next whole second
        assert_eq!(next(11 * SEC + 8, true, true), Some(12 * SEC + 1)); // and on from there
        assert_eq!(next(13 * SEC + 1, true, true), Some(13 * SEC + 1)); // rule 1: the clock is past it
    }

    #[test]
    fn a_thousand_files_without_room_stay_under_two_seconds_ahead() {
        let mut q = Seq::default();
        let s: Vec<i64> = (0..1000).map(|i| q.stamp(T + 500_000_000 + i * 1000, true, false).0).collect();
        assert_eq!((s[0], s[1], s[2], s[999]), (T + SEC, T + 2 * SEC, T + 2 * SEC, T + 2 * SEC));
        assert!(q.last - (T + 500_000_000) < 2 * SEC);
        assert_eq!(q.stamp(T + 600_000_000, true, false).1, Word::Cut);
        // the clock has caught up: two more
        assert_eq!(q.stamp(T + 3 * SEC + 5, true, false), (T + 4 * SEC, Word::Nothing));
    }

    #[test]
    fn only_a_clock_set_back_a_day_takes_the_sequence_with_it() {
        let q = Seq { last: 100 * DAY, rounded: 0 };
        for back in [1, 10 * SEC, 7200 * SEC, DAY - 1] {
            assert_eq!({ q }.stamp(q.last - back, true, true), (q.last + 1, Word::Nothing));
        }
        assert_eq!({ q }.stamp(q.last - DAY, true, true), (q.last - DAY, Word::SetBack));
        assert_eq!({ q }.stamp(q.last - 9 * DAY, false, true), (q.last + 1, Word::Nothing)); // a clock nobody set
        // said from 2 s on, and a second more for each round-up
        assert_eq!((q.behind(q.last - 2 * SEC + 1), q.behind(q.last - 2 * SEC)), (None, Some(2 * SEC)));
        let r = Seq { rounded: 2, ..q };
        assert_eq!((r.behind(q.last - 4 * SEC + 1), r.behind(q.last - 4 * SEC)), (None, Some(4 * SEC)));
        assert_eq!(Seq::default().behind(5), None);
    }

    #[test]
    fn an_edit_between_two_runs_is_above_the_run_before_and_below_the_next() {
        let (last, ended, began) = (12 * SEC, 11 * SEC + 9, 11 * SEC + 500);
        let mut c = Clock::start(Seq { last, rounded: 1 }, ended, began);
        let mut next = |real, by_us| c.next(real, by_us, true, 0, true);
        let (a, b) = (next(11 * SEC + 100, false).unwrap(), next(11 * SEC + 90, false).unwrap());
        assert!(a > last && b > last && a != b);
        assert!(next(began + 1, true).unwrap() > a.max(b));
        assert_eq!(next(ended - 1, false), None);
        assert!(next(ended, false).unwrap() > last); // in the very tick the run before ended
        assert_eq!(Clock::start(Seq { last, rounded: 1 }, ended, began).next(11 * SEC + 100, false, false, 0, true), Some(13 * SEC));
    }

    #[test]
    fn patterns() {
        for (p, s, y) in [("*/a.rs", "/x/y/a.rs", true), ("*.rlib", "/x/liba.rlib", true), ("*dep-*", "/t/dep-lib", true), ("/x", "/x/y", false), ("*b", "abc", false)] {
            assert_eq!(fits(p, s), y, "{p} {s}");
        }
    }
}
