// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! READSIDE3 (LEDGER SR10256): the compact trace of one pass of [`super::Seat`] — its inputs and its outputs — as the
//! kernel prints it (`[seat] <line>`, witness builds) and as the host replay reads it back.
//!
//! `t=<now> d<disks> u<unlocked> k=<-|8 candidates> s=<-|store> o=<screen>/<adopt>/<migrate><pin>/<ask key><ask store>`
//! pin (READSIDE4, in the slot round 3's `may_write` digit had) = `0` none, `n` native, `f<rung>v<hex vol>` a FAT volume.
//! store = `w<walk_busy> r<root> p<root_pass> g<root rung or -> c<native_capable> a<reader><reader> f<rung>,<rung>,<rung>,<rung> n<bound><leaf><writable>`
//! SEATDISKS (SR10460): a further disk that is there follows the four as `+<rung><its fields>`; a rung is one base-36 digit; `/x<hex>`
//! at the end names the disks that could not be read.
//! Answer letters: R Read, D NoDevice, V NoVolume, B Busy, F Failed, X Damaged, N NotStarted, K Keyed, O Foreign.

use super::*;
use crate::presence::{Answer, Other, RootSeen, Why};
use alloc::string::String;
use core::fmt::Write;

const A: [(Answer, char); 9] = [
    (Answer::Read, 'R'),
    (Answer::NoDevice, 'D'),
    (Answer::NoVolume, 'V'),
    (Answer::Busy, 'B'),
    (Answer::Failed, 'F'),
    (Answer::Damaged, 'X'),
    (Answer::NotStarted, 'N'),
    (Answer::Keyed, 'K'),
    (Answer::Foreign, 'O'),
];

fn ac(a: Answer) -> char {
    A.iter().find(|x| x.0 == a).map(|x| x.1).unwrap_or('?')
}

fn ca(c: char) -> Option<Answer> {
    A.iter().find(|x| x.1 == c).map(|x| x.0)
}

/// A rung's number as one character.
fn digit(i: u8) -> char {
    char::from_digit(i as u32, 36).unwrap_or('?')
}

fn file_enc(o: &mut String, f: File) {
    match f {
        File::Absent => o.push('a'),
        File::Users(n) => {
            let _ = write!(o, "u{}", n.min(9));
        }
        File::Bad(a) => {
            o.push('b');
            o.push(ac(a));
        }
        File::Other => o.push('o'),
    }
}

fn why_enc(o: &mut String, w: Why) {
    let (c, a) = match w {
        Why::Busy => ('b', None),
        Why::Searching => ('s', None),
        Why::SystemDisk(a) => ('y', Some(a)),
        Why::NotOpened => ('n', None),
        Why::Reader(a) => ('r', Some(a)),
        Why::OtherVolume(a) => ('o', Some(a)),
        Why::TwoVolumes => ('t', None),
        Why::OtherName => ('e', None),
        Why::Binding => ('g', None),
        Why::Store(a) => ('S', Some(a)),
        Why::StoreReadOnly => ('R', None),
        Why::Unasked => ('u', None),
        Why::StoreGone => ('G', None),
        Why::StoreOther => ('O', None),
        Why::NoSystemVolume => ('V', None),
        Why::NativeReadOnly => ('N', None),
        Why::Candidate(a) => ('c', Some(a)),
        Why::SystemGone => ('Y', None),
        Why::TwoStores => ('T', None),
        Why::Starter => ('w', None),
    };
    o.push(c);
    if let Some(a) = a {
        o.push(ac(a));
    }
}

/// One pass as a line.
pub fn encode(p: &Pass, out: &Out) -> String {
    let mut o = String::new();
    let _ = write!(o, "t={} d{} u{} k=", p.now, p.disks as u8, p.unlocked as u8);
    match p.key {
        Probe::NotAsked => o.push('-'),
        Probe::Got(c) => {
            for k in c {
                match k {
                    KeyCand::Absent => o.push('.'),
                    KeyCand::Keyed => o.push('K'),
                    KeyCand::Unkeyed => o.push('U'),
                    KeyCand::Undecided(a) => o.push(ac(a).to_ascii_lowercase()),
                }
            }
        }
    }
    o.push_str(" s=");
    match p.store {
        Probe::NotAsked => o.push('-'),
        Probe::Got(s) => {
            let _ = write!(o, "w{}r", s.walk_busy as u8);
            match s.root {
                RootSeen::Unknown => o.push('U'),
                RootSeen::NoneCurrent => o.push('C'),
                RootSeen::Bound { probe, other } => {
                    o.push('B');
                    o.push(ac(probe));
                    match other {
                        Other::No => o.push('n'),
                        Other::Rides => o.push('r'),
                        Other::OtherName => o.push('e'),
                        Other::Policy => o.push('p'),
                        Other::Refused(a) => {
                            o.push('f');
                            o.push(ac(a));
                        }
                    }
                }
            }
            let _ = write!(o, "p{}g", match s.root_pass { RootPass::Waiting => 0, RootPass::Settled => 1, RootPass::NoRootPass => 2 });
            match s.root_rung {
                Some(i) => o.push(digit(i)),
                None => o.push('-'),
            }
            let _ = write!(o, "c{}a", s.native_capable as u8);
            for r in s.readers {
                match r {
                    Probe::NotAsked => o.push('-'),
                    Probe::Got(a) => o.push(ac(a)),
                }
            }
            o.push('f');
            for (i, r) in s.rungs.iter().enumerate() {
                if i >= 4 {
                    if *r == Rung::NONE {
                        continue;
                    }
                    o.push('+');
                    o.push(digit(i as u8));
                } else if i > 0 {
                    o.push(',');
                }
                o.push(ac(r.mount));
                file_enc(&mut o, r.file);
                o.push(if r.writable { '1' } else { '0' });
                o.push(match r.kind { RungKind::InternalBoot => 'i', RungKind::Removable => 'r', RungKind::Volume => 'u' });
                if r.vol != 0 {
                    let _ = write!(o, "v{:x}", r.vol); // READSIDE4: the volume's identity (absent in older traces: 0)
                }
            }
            let _ = write!(o, "n{}", s.native.bound as u8);
            file_enc(&mut o, s.native.leaf);
            o.push(if s.native.writable { '1' } else { '0' });
        }
    }
    o.push_str(" o=");
    match out.screen {
        Screen::Splash(Wait::Disk) => o.push_str("Sd"),
        Screen::Splash(Wait::SystemDisk) => o.push_str("Ss"),
        Screen::Splash(Wait::Accounts) => o.push_str("Sa"),
        Screen::Unlock(i) => {
            let _ = write!(o, "L{}", i.min(9));
        }
        Screen::Unreadable(w) => {
            o.push('E');
            why_enc(&mut o, w);
        }
        Screen::Login => o.push('I'),
        Screen::FirstUser => o.push('F'),
        Screen::Desktop => o.push('D'),
    }
    o.push('/');
    match out.adopt {
        Adopt::None => o.push('-'),
        Adopt::Native => o.push('n'),
        Adopt::Rung(i) => o.push(digit(i)),
    }
    let _ = write!(o, "/{}", out.migrate as u8);
    match out.pin {
        Pin::None => o.push('0'),
        Pin::Native => o.push('n'),
        Pin::Fat { rung, vol } => {
            let _ = write!(o, "f{}v{:x}", digit(rung), vol);
        }
    }
    let _ = write!(o, "/{}{}", out.asks.key as u8, out.asks.store as u8);
    if out.unread != 0 {
        let _ = write!(o, "/x{:x}", out.unread);
    }
    o
}

struct Rd<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Rd<'a> {
    fn c(&mut self) -> Option<char> {
        let c = *self.b.get(self.i)? as char;
        self.i += 1;
        Some(c)
    }
    fn lit(&mut self, s: &str) -> Option<()> {
        for x in s.chars() {
            if self.c()? != x {
                return None;
            }
        }
        Some(())
    }
    fn bit(&mut self) -> Option<bool> {
        match self.c()? {
            '0' => Some(false),
            '1' => Some(true),
            _ => None,
        }
    }
    fn num(&mut self) -> Option<u64> {
        let s = self.i;
        while self.b.get(self.i).is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        core::str::from_utf8(&self.b[s..self.i]).ok()?.parse().ok()
    }
    fn ans(&mut self) -> Option<Answer> {
        ca(self.c()?)
    }
    fn file(&mut self) -> Option<File> {
        Some(match self.c()? {
            'a' => File::Absent,
            'u' => File::Users(self.c()?.to_digit(10)? as u8),
            'b' => File::Bad(self.ans()?),
            'o' => File::Other,
            _ => return None,
        })
    }
    fn hex(&mut self) -> Option<u64> {
        let st = self.i;
        while self.b.get(self.i).is_some_and(|c| c.is_ascii_hexdigit()) {
            self.i += 1;
        }
        u64::from_str_radix(core::str::from_utf8(&self.b[st..self.i]).ok()?, 16).ok()
    }
    fn rung(&mut self) -> Option<Rung> {
        let mount = self.ans()?;
        let file = self.file()?;
        let writable = self.bit()?;
        let kind = match self.c()? {
            'i' => RungKind::InternalBoot,
            'r' => RungKind::Removable,
            'u' => RungKind::Volume,
            _ => return None,
        };
        let mut vol = 0u64;
        if self.b.get(self.i) == Some(&b'v') {
            self.i += 1;
            vol = self.hex()?;
        }
        Some(Rung { mount, file, writable, kind, vol })
    }
    fn why(&mut self) -> Option<Why> {
        Some(match self.c()? {
            'b' => Why::Busy,
            's' => Why::Searching,
            'y' => Why::SystemDisk(self.ans()?),
            'n' => Why::NotOpened,
            'r' => Why::Reader(self.ans()?),
            'o' => Why::OtherVolume(self.ans()?),
            't' => Why::TwoVolumes,
            'e' => Why::OtherName,
            'g' => Why::Binding,
            'S' => Why::Store(self.ans()?),
            'R' => Why::StoreReadOnly,
            'u' => Why::Unasked,
            'G' => Why::StoreGone,
            'O' => Why::StoreOther,
            'V' => Why::NoSystemVolume,
            'N' => Why::NativeReadOnly,
            'c' => Why::Candidate(self.ans()?),
            'Y' => Why::SystemGone,
            'T' => Why::TwoStores,
            'w' => Why::Starter,
            _ => return None,
        })
    }
}

/// A line back into the pass and its outputs (`None`: not a trace line). Leading text before `t=` is skipped.
pub fn decode(line: &str) -> Option<(Pass, Out)> {
    let at = line.find("t=")?;
    let mut r = Rd { b: line[at..].as_bytes(), i: 0 };
    r.lit("t=")?;
    let now = r.num()?;
    r.lit(" d")?;
    let disks = r.bit()?;
    r.lit(" u")?;
    let unlocked = r.bit()?;
    r.lit(" k=")?;
    let key = if r.b.get(r.i) == Some(&b'-') {
        r.i += 1;
        Probe::NotAsked
    } else {
        let mut c = [KeyCand::Absent; KEY_CANDS];
        for k in c.iter_mut() {
            *k = match r.c()? {
                '.' => KeyCand::Absent,
                'K' => KeyCand::Keyed,
                'U' => KeyCand::Unkeyed,
                x => KeyCand::Undecided(ca(x.to_ascii_uppercase())?),
            };
        }
        Probe::Got(c)
    };
    r.lit(" s=")?;
    let store = if r.b.get(r.i) == Some(&b'-') {
        r.i += 1;
        Probe::NotAsked
    } else {
        r.lit("w")?;
        let walk_busy = r.bit()?;
        r.lit("r")?;
        let root = match r.c()? {
            'U' => RootSeen::Unknown,
            'C' => RootSeen::NoneCurrent,
            'B' => {
                let probe = r.ans()?;
                let other = match r.c()? {
                    'n' => Other::No,
                    'r' => Other::Rides,
                    'e' => Other::OtherName,
                    'p' => Other::Policy,
                    'f' => Other::Refused(r.ans()?),
                    _ => return None,
                };
                RootSeen::Bound { probe, other }
            }
            _ => return None,
        };
        r.lit("p")?;
        let root_pass = match r.c()? { '0' => RootPass::Waiting, '1' => RootPass::Settled, '2' => RootPass::NoRootPass, _ => return None };
        r.lit("g")?;
        let root_rung = match r.c()? {
            '-' => None,
            d => Some(d.to_digit(36)? as u8),
        };
        r.lit("c")?;
        let native_capable = r.bit()?;
        r.lit("a")?;
        let mut readers = [Probe::NotAsked; 2];
        for x in readers.iter_mut() {
            *x = match r.c()? {
                '-' => Probe::NotAsked,
                c => Probe::Got(ca(c)?),
            };
        }
        r.lit("f")?;
        let mut rungs = [Rung::NONE; RUNGS];
        for (i, x) in rungs[..4].iter_mut().enumerate() {
            if i > 0 {
                r.lit(",")?;
            }
            *x = r.rung()?;
        }
        while r.b.get(r.i) == Some(&b'+') {
            r.i += 1;
            let i = r.c()?.to_digit(36)? as usize;
            *rungs.get_mut(i)? = r.rung()?;
        }
        r.lit("n")?;
        let bound = r.bit()?;
        let leaf = r.file()?;
        let writable = r.bit()?;
        Probe::Got(Store { walk_busy, root, root_pass, root_rung, native_capable, readers, rungs, native: Native { bound, leaf, writable } })
    };
    r.lit(" o=")?;
    let screen = match r.c()? {
        'S' => Screen::Splash(match r.c()? {
            'd' => Wait::Disk,
            's' => Wait::SystemDisk,
            'a' => Wait::Accounts,
            _ => return None,
        }),
        'L' => Screen::Unlock(r.c()?.to_digit(10)? as u8),
        'E' => Screen::Unreadable(r.why()?),
        'I' => Screen::Login,
        'F' => Screen::FirstUser,
        'D' => Screen::Desktop,
        _ => return None,
    };
    r.lit("/")?;
    let adopt = match r.c()? {
        '-' => Adopt::None,
        'n' => Adopt::Native,
        d => Adopt::Rung(d.to_digit(36)? as u8),
    };
    r.lit("/")?;
    let migrate = r.bit()?;
    let pin = match r.c()? {
        '0' => Pin::None,
        'n' => Pin::Native,
        'f' => {
            let rung = r.c()?.to_digit(36)? as u8;
            r.lit("v")?;
            Pin::Fat { rung, vol: r.hex()? }
        }
        _ => return None,
    };
    r.lit("/")?;
    let key_a = r.bit()?;
    let store_a = r.bit()?;
    let unread = if r.b[r.i..].starts_with(b"/x") {
        r.i += 2;
        r.hex()? as u16
    } else {
        0
    };
    Some((Pass { now, disks, unlocked, key, store }, Out { screen, adopt, migrate, pin, unread, asks: Asks { key: key_a, store: store_a } }))
}

/// Replay a trace (one `[seat]` line per printed pass) through a fresh machine. `after_writes` lines
/// (`[seat] after-writes users=<n> screen=...`) and the person's Retry (`[seat] retry`, READSIDE4) are applied as the
/// kernel applied them. Returns the number of passes replayed, or the first line whose outputs differ.
pub fn replay(text: &str) -> Result<usize, (usize, String)> {
    let mut seat = Seat::new();
    let mut n = 0;
    for (ln, line) in text.lines().enumerate() {
        if let Some(i) = line.find("[seat] after-writes users=") {
            let rest = &line[i + "[seat] after-writes users=".len()..];
            let users: u32 = rest.split(' ').next().and_then(|x| x.parse().ok()).ok_or((ln + 1, String::from("bad after-writes line")))?;
            let _ = seat.after_writes(users);
            continue;
        }
        if line.contains("[seat] retry") {
            let _ = seat.retry();
            continue;
        }
        let Some(i) = line.find("[seat] t=") else { continue };
        let Some((p, want)) = decode(&line[i + 7..]) else { return Err((ln + 1, String::from("undecodable line"))) };
        let got = seat.step(&p);
        if got != want {
            let mut m = String::new();
            let _ = write!(m, "replay out {:?} != printed {:?}", got, want);
            return Err((ln + 1, m));
        }
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_checker_pass_roundtrips() {
        // every pass of every named world's settled run, encoded and decoded back
        let mut n = 0;
        for w in super::super::check::worlds().iter().take(40) {
            let mut seat = Seat::new();
            let mut asks = Seat::FIRST_ASKS;
            for k in 0..50u64 {
                for noise in [super::super::check::Noise::None, super::super::check::Noise::WalkBusy, super::super::check::Noise::ReaderNotAsked(1), super::super::check::Noise::RungBusy(0), super::super::check::Noise::RungFailed(1), super::super::check::Noise::RootFlip, super::super::check::Noise::KeyFailed] {
                    let prog = super::super::check::Prog { arrived: 0xff, unlocked: k > 30, now: k * 1000, verdict: k > 30, answered: 0xf, root_ans: true, flipped: true, asking: false };
                    let p = super::super::check::pass_of(w, &prog, noise, Asks { key: true, store: true });
                    let mut s2 = seat;
                    let out = s2.step(&p);
                    let line = encode(&p, &out);
                    assert_eq!(decode(&line), Some((p, out)), "{}", line);
                    n += 1;
                }
                let prog = super::super::check::Prog { arrived: 0xff, unlocked: k > 30, now: k * 1000, verdict: k > 30, answered: 0xf, root_ans: true, flipped: true, asking: false };
                let p = super::super::check::pass_of(w, &prog, super::super::check::Noise::None, asks);
                asks = seat.step(&p).asks;
            }
        }
        assert!(n > 1000);
    }

    #[test]
    fn a_trace_replays_and_a_wrong_output_is_caught() {
        let w = &super::super::check::worlds()[6]; // "fat-root boot 2" (F2 was inserted before it in READSIDE5)
        let mut seat = Seat::new();
        let mut asks = Seat::FIRST_ASKS;
        let mut text = String::new();
        for k in 0..20u64 {
            let prog = super::super::check::Prog { arrived: 0xff, unlocked: false, now: k * 1000, verdict: k > 30, answered: 0, root_ans: false, flipped: false, asking: false };
            let p = super::super::check::pass_of(w, &prog, super::super::check::Noise::None, asks);
            let out = seat.step(&p);
            asks = out.asks;
            let _ = writeln!(text, "[  1.0] [seat] {}", encode(&p, &out));
        }
        assert_eq!(replay(&text), Ok(20));
        let bad = text.replacen(" o=I/", " o=F/", 1);
        assert!(replay(&bad).is_err());
    }

    /// THE wiring check: every `[seat]` trace a QEMU run captured (traces/*.txt, the kernel's own lines cut from the
    /// serial log) replays through `step` to the same outputs, pass for pass.
    #[test]
    fn every_captured_qemu_trace_replays() {
        extern crate std;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("traces");
        let mut files = 0;
        for e in std::fs::read_dir(&dir).into_iter().flatten() {
            let p = e.unwrap().path();
            if p.extension().map_or(true, |x| x != "txt") {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap();
            match replay(&text) {
                Ok(n) => {
                    assert!(n > 0, "{}: no [seat] line", p.display());
                    std::println!("REPLAY {} passes={} -> same outputs", p.file_name().unwrap().to_string_lossy(), n);
                }
                Err((ln, m)) => panic!("{} line {}: {}", p.display(), ln, m),
            }
            files += 1;
        }
        assert!(files > 0, "no captured trace in traces/");
    }

}
