// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! READSIDE3/READSIDE4 (LEDGER SR10256): the bounded model checker of [`super::Seat`] and of the feeder's write gate.
//!
//! A WORLD is a boot shape: the final answer of every probe (four FAT rungs with their volume identities, the root and
//! its native volume, the two root grant readers, the native seat, the key candidates) plus which removable disks
//! arrive late (and a root found late). Per pass the checker branches over: the clock step dt in {1, 999, 1000, 29000}
//! ms; at most ONE probe answering a transient ([`Noise`]); at most one late arrival; the x86 root pass's verdict
//! arriving (any pass with now >= 30 s); the person unlocking a keyed root while its form is up. Probes the machine did
//! not ask are NotAsked. States are deduplicated on (the machine with its clock origin dropped, the world's progress,
//! the last asked answers). The depth bound is a bound, not a fixpoint.
//!
//! Properties (design readside4-design.md):
//! * SAFETY: on the publishing pass, (screen, adopted copy) equals [`expected`]'s, and the volume the feeder's first save
//!   would write ([`write_of`]) equals the expected write target (native leaf, the adopted FAT volume, refused, none).
//!   [`expected`] is a TABLE written from the design (rows 1-13 with the addenda), not the machine's fold.
//! * LIVENESS: from every reachable state, with the final answers fixed, the expected screen is reached within LIVE_PASSES.
//! * TRUTH: every accounts screen's cause is true for the last asked answers and the path's own history ([`truth`]).
//!
//! The FEEDER model: commit A ran today's kernel rule ([`FEEDER_TODAY`] = true: the pin taken by a SECOND mount that may
//! answer Busy, U:4495; an unpinned save to the ladder's first present rung, U:2675/U:2686/U:2690; a native seat always
//! written; aarch64 fed `RootPass::Settled` from t=0, bootdisk.rs:3286) and reproduced D1-D4 red (readside4-red.txt).
//! Commit B runs the core's own rule: the save goes where [`save_target`] says for the publishing pass's [`Out::pin`];
//! aarch64 is fed `RootPass::NoRootPass`. M11 puts today's feeder back, M14 today's aarch64 feed.

extern crate std;

use super::*;
use crate::presence::{is_absent, Answer, Other, RootSeen, Why};
use std::collections::HashMap;
use std::format;
use std::string::String;
use std::vec;
use std::vec::Vec;

pub const DTS: [u64; 4] = [1, 999, 1000, 29_000];
pub const DEPTH: usize = 12;
/// The depth of the quick run that `cargo test` (GATE-HOSTTESTS, debug) makes over the named worlds.
pub const DEPTH_QUICK: usize = 8;
pub const LIVE_PASSES: usize = 45;
/// Commit A's feeder (today's kernel) when true; commit B: false (see the module doc).
pub const FEEDER_TODAY: bool = false;

#[derive(Clone, Debug)]
pub struct World {
    pub name: String,
    pub rungs: [Rung; RUNGS],
    pub late: [bool; 4],
    /// The root found on rung i: its native probe and what stands in the way.
    pub root: Option<(u8, Answer, Other)>,
    /// The root is found only after it "arrives" like a late disk (bit 4).
    pub root_late: bool,
    /// The root's native volume is keyed (its probe answers Keyed until unlocked).
    pub keyed: bool,
    /// A key candidate before the root that stays Undecided(a).
    pub cand_first: Option<Answer>,
    /// An unkeyed UnaFS volume that no bind takes (a key candidate after the root's).
    pub cand_nonroot: bool,
    pub readers: [Answer; 2],
    pub unaskable: [bool; 2],
    pub leaf: File,
    pub native_writable: bool,
    pub native_capable: bool,
    /// A test chain creates a user after the publish (the loginst lane).
    pub chain_user: bool,
    /// aarch64: rung 0 only, and the feeder's root pass as aarch64 reports it.
    pub a64: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Noise {
    None,
    RungBusy(u8),
    /// A read error that clears.
    RungFailed(u8),
    /// The mount answers "no FAT volume" (a zero sector): only after the rung answered Read/Failed/Damaged on the path.
    RungNotFat(u8),
    /// The device is gone this pass: only after the rung answered Read/Failed/Damaged on the path.
    RungGone(u8),
    RootBusy,
    WalkBusy,
    RootStale,
    /// The root probe answers NoVolume (the native seat unbound unless a reader holds it): after the root probe answered
    /// Read/Keyed on the path or after the unlock, and (READSIDE5, round 5 item 2) ONCE before any such answer: the
    /// first-ask flip.
    RootFlip,
    ReaderBusy(u8),
    ReaderNotAsked(u8),
    LeafBusy,
    KeyBusy,
    /// The root's key candidate answers Undecided(Failed) while the root probe answers its own value.
    KeyFailed,
    /// The feeder's pin mount answers Busy on the publishing pass (commit A's feeder only).
    PinBusy,
}

impl Noise {
    fn kind(self) -> &'static str {
        match self {
            Noise::None => "none",
            Noise::RungBusy(_) => "RungBusy",
            Noise::RungFailed(_) => "RungFailed",
            Noise::RungNotFat(_) => "RungNotFat",
            Noise::RungGone(_) => "RungGone",
            Noise::RootBusy => "RootBusy",
            Noise::WalkBusy => "WalkBusy",
            Noise::RootStale => "RootStale",
            Noise::RootFlip => "RootFlip",
            Noise::ReaderBusy(_) => "ReaderBusy",
            Noise::ReaderNotAsked(_) => "ReaderNotAsked",
            Noise::LeafBusy => "LeafBusy",
            Noise::KeyBusy => "KeyBusy",
            Noise::KeyFailed => "KeyFailed",
            Noise::PinBusy => "PinBusy",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Prog {
    /// Bits 0-3: late disks arrived; bit 4: a late root found.
    pub arrived: u8,
    pub unlocked: bool,
    pub now: u64,
    /// The x86 root pass has its verdict.
    pub verdict: bool,
    /// Rungs that answered Read, Failed or Damaged on this path (the checker's own record).
    pub answered: u8,
    /// The root probe answered Read or Keyed on this path (or the root was unlocked).
    pub root_ans: bool,
    /// READSIDE5: the one RootFlip before any Read/Keyed root answer has been used on this path.
    pub flipped: bool,
    /// READSIDE7: the kernel's kept-up accounts screen ("Asking again…"): the machine left Unreadable for a Splash and has
    /// not shown a cause or published since. Its controls stay live on the glass; Retry there must change nothing.
    pub asking: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Choice {
    pub dt: u64,
    pub noise: Noise,
    /// A bitmask of late disks (bit 4: the late root) arriving on this pass.
    pub arrive: Option<u8>,
    pub unlock: bool,
    pub verdict: bool,
    /// The person presses Retry on the accounts screen before this pass (Restart and Shut Down end the path: they are
    /// checked on every state that shows the screen, see `check_world`).
    pub retry: bool,
}

/// What the run checks (the "only" tests switch properties off).
#[derive(Clone, Debug)]
pub struct Cfg {
    pub noises: Option<Vec<&'static str>>,
    pub unlock: bool,
    pub safety: bool,
    pub truth: bool,
    pub liveness: bool,
    /// Prefer, within the first violating layer, a violation whose sequence holds these noise kinds in order.
    pub need: Option<Vec<&'static str>>,
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg { noises: None, unlock: true, safety: true, truth: true, liveness: true, need: None }
    }
}

fn arrived(w: &World, p: &Prog, i: usize) -> bool {
    i >= 4 || !w.late[i] || p.arrived & (1 << i) != 0
}

fn root_arrived(w: &World, p: &Prog) -> bool {
    !w.root_late || p.arrived & (1 << 4) != 0
}

fn root_probe(w: &World, unlocked: bool) -> Option<(u8, Answer, Other)> {
    w.root.map(|(i, a, o)| (i, if w.keyed && a == Answer::Read && !unlocked { Answer::Keyed } else { a }, o))
}

/// The native root is bound (final answers): a reader holding it, or the found root's own volume with nothing in its way.
fn bound_final(w: &World, all: bool, p: &Prog) -> bool {
    if !w.native_capable {
        return false;
    }
    if w.readers.iter().enumerate().any(|(i, a)| *a == Answer::Read && !w.unaskable[i]) {
        return true;
    }
    match root_probe(w, p.unlocked) {
        Some((i, Answer::Read, Other::No)) => all || (arrived(w, p, i as usize) && root_arrived(w, p)),
        _ => false,
    }
}

fn hold_answer(a: Answer) -> bool {
    matches!(a, Answer::Busy | Answer::NotStarted | Answer::Failed)
}

/// The key candidates of one pass.
fn cands_of(w: &World, p: &Prog, noise: Noise) -> [KeyCand; KEY_CANDS] {
    let mut c = [KeyCand::Absent; KEY_CANDS];
    for i in 0..2 {
        if w.readers[i] == Answer::Read {
            c[i] = KeyCand::Unkeyed;
        }
    }
    if let Some(a) = w.cand_first {
        c[2] = KeyCand::Undecided(a);
    }
    let found = root_probe(w, p.unlocked).filter(|(i, _, _)| arrived(w, p, *i as usize) && root_arrived(w, p));
    if let Some((_, a, _)) = found {
        c[3] = match noise {
            Noise::KeyBusy => KeyCand::Undecided(Answer::Busy),
            Noise::KeyFailed => KeyCand::Undecided(Answer::Failed),
            _ => match a {
                Answer::Keyed => KeyCand::Keyed,
                Answer::Read | Answer::Foreign | Answer::Damaged => KeyCand::Unkeyed,
                Answer::NoVolume | Answer::NoDevice => KeyCand::Absent,
                x => KeyCand::Undecided(x),
            },
        };
    }
    if w.cand_nonroot {
        c[4] = KeyCand::Unkeyed;
    }
    c
}

/// The x86 or aarch64 root pass as the feeder reports it.
fn root_pass_of(w: &World, p: &Prog, found: bool) -> RootPass {
    if w.a64 {
        return if FEEDER_TODAY { RootPass::Settled } else { RootPass::NoRootPass };
    }
    if found || p.verdict { RootPass::Settled } else { RootPass::Waiting }
}

/// The inputs of one pass.
pub fn pass_of(w: &World, p: &Prog, noise: Noise, asks: Asks) -> Pass {
    let rung = |i: usize| -> Rung {
        if !arrived(w, p, i) {
            return Rung::NONE;
        }
        match noise {
            Noise::RungBusy(j) if j as usize == i => return Rung { mount: Answer::Busy, ..Rung::NONE },
            Noise::RungFailed(j) if j as usize == i => return Rung { mount: Answer::Failed, ..Rung::NONE },
            Noise::RungNotFat(j) if j as usize == i => return Rung { mount: Answer::NoVolume, ..Rung::NONE },
            Noise::RungGone(j) if j as usize == i => return Rung::NONE,
            _ => {}
        }
        w.rungs[i]
    };
    let rungs: [Rung; RUNGS] = core::array::from_fn(rung);
    let disks = rungs.iter().any(|r| r.mount != Answer::NoDevice) || w.readers.iter().any(|a| *a != Answer::NoDevice);
    let found = root_probe(w, p.unlocked).filter(|(i, _, _)| arrived(w, p, *i as usize) && root_arrived(w, p));
    let root = match found {
        Some((_, a, o)) => RootSeen::Bound {
            probe: match noise {
                Noise::RootBusy => Answer::Busy,
                Noise::RootFlip => Answer::NoVolume,
                _ => a,
            },
            other: o,
        },
        None => {
            if noise == Noise::RootStale {
                RootSeen::Unknown
            } else {
                RootSeen::NoneCurrent
            }
        }
    };
    let reader = |i: usize| -> Probe<Answer> {
        if w.unaskable[i] || noise == Noise::ReaderNotAsked(i as u8) {
            return Probe::NotAsked;
        }
        if noise == Noise::ReaderBusy(i as u8) && w.readers[i] != Answer::NoDevice {
            return Probe::Got(Answer::Busy);
        }
        Probe::Got(w.readers[i])
    };
    let mut bound = bound_final(w, false, p);
    let by_reader = w.readers.iter().enumerate().any(|(i, a)| *a == Answer::Read && !w.unaskable[i]);
    if matches!(noise, Noise::RootBusy | Noise::RootFlip) && found.is_some() && !by_reader {
        bound = false;
    }
    let native = if bound {
        Native { bound: true, leaf: if noise == Noise::LeafBusy { File::Bad(Answer::Busy) } else { w.leaf }, writable: w.native_writable }
    } else {
        Native::NONE
    };
    let store = Store {
        walk_busy: noise == Noise::WalkBusy,
        root,
        root_pass: root_pass_of(w, p, found.is_some()),
        root_rung: found.map(|(i, _, _)| i),
        native_capable: w.native_capable,
        readers: [reader(0), reader(1)],
        rungs,
        native,
    };
    Pass {
        now: p.now,
        disks,
        unlocked: p.unlocked,
        key: if asks.key { Probe::Got(cands_of(w, p, noise)) } else { Probe::NotAsked },
        store: if asks.store { Probe::Got(store) } else { Probe::NotAsked },
    }
}

/// Which copy is adopted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Copy {
    None,
    Native,
    Rung(u8),
}

/// Where the feeder's first save goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Write {
    None,
    Native,
    Fat(u8, u64),
    Refused,
}

/// The expected outcome of a world once every answer is final and every disk has arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Want {
    pub screen: Screen,
    pub copy: Copy,
    pub write: Write,
}

fn ro_why(kind: RungKind) -> Why {
    if kind == RungKind::InternalBoot { Why::NoSystemVolume } else { Why::StoreReadOnly }
}

fn doubtful(a: Answer) -> bool {
    !matches!(a, Answer::Read | Answer::NoDevice | Answer::NoVolume)
}

fn un(why: Why) -> Want {
    Want { screen: Screen::Unreadable(why), copy: Copy::None, write: Write::None }
}

/// A FAT store on rung `i` that read (rows 9 and 12's file column).
fn fat_want(i: usize, r: &Rung) -> Want {
    let copy = Copy::Rung(i as u8);
    let write = Write::Fat(i as u8, r.vol);
    match r.file {
        File::Users(n) if n > 0 => Want { screen: Screen::Login, copy, write },
        File::Users(_) | File::Absent if r.writable => Want { screen: Screen::FirstUser, copy, write },
        File::Users(_) | File::Absent => un(ro_why(r.kind)),
        File::Bad(a) => un(Why::Store(a)),
        File::Other => un(Why::StoreOther),
    }
}

/// THE expected outcome (readside4-design.md, the table with ADDENDUM 1-6; first matching row wins). `answered`: the
/// rungs that answered Read/Failed/Damaged on the path (row 10's history).
pub fn expected(w: &World, unlocked: bool, answered: u8) -> Want {
    expected_at(w, unlocked, answered, 0xff)
}

/// [`expected`] while only the late disks in `here` have arrived (they matter to [`others_want`] alone: a disk that comes
/// after the first-user form is the kernel's to catch, when the account is made).
fn expected_at(w: &World, unlocked: bool, answered: u8, here: u8) -> Want {
    let mut x = expected_raw(w, unlocked, answered, here);
    if w.chain_user && x.screen == Screen::FirstUser {
        x.screen = Screen::Login;
    }
    x
}

/// CARDACCOUNTS (SR10438), before any fresh store: what the disks other than the root's say. `None` = no account there.
fn others_want(w: &World, here: u8, native: bool) -> Option<Want> {
    let root = w.root.map(|r| r.0 as usize);
    let mut holders = Vec::new();
    for i in (0..RUNGS).filter(|i| Some(*i) != root && (*i >= 4 || !w.late[*i] || here & (1 << *i) != 0)) {
        let r = &w.rungs[i];
        // SEATDISKS (SR10460): only a busy disk is waited for; one that never reads is given up (and named)
        if r.mount == Answer::Busy {
            return Some(un(Why::OtherVolume(r.mount)));
        }
        if r.mount == Answer::Read {
            match r.file {
                File::Bad(Answer::Busy) => return Some(un(Why::OtherVolume(Answer::Busy))),
                File::Users(n) if n > 0 => holders.push(i),
                _ => {}
            }
        }
    }
    match holders[..] {
        [] => None,
        [i] => Some(Want { write: if native || w.rungs[i].kind == RungKind::Volume { Write::Refused } else { Write::Fat(i as u8, w.rungs[i].vol) }, screen: Screen::Login, copy: Copy::Rung(i as u8) }),
        _ => Some(un(Why::TwoStores)),
    }
}

fn expected_raw(w: &World, unlocked: bool, answered: u8, here: u8) -> Want {
    let all = Prog { arrived: 0xff, unlocked, now: 0, verdict: true, answered, root_ans: false, flipped: false, asking: false };
    // row 1: a keyed native root not yet unlocked (a reader's unkeyed volume ahead of it passes the key)
    if w.keyed && !unlocked && w.root.is_some() && w.native_capable && !w.readers.contains(&Answer::Read) {
        return Want { screen: Screen::Unlock(3), copy: Copy::None, write: Write::None };
    }
    // row 2: a key candidate that stays Busy/NotStarted/Failed, no unkeyed reader ahead of it, before any unlock
    if let Some(a) = w.cand_first {
        if hold_answer(a) && !w.readers.contains(&Answer::Read) && !(w.keyed && unlocked) {
            return un(Why::Candidate(a));
        }
    }
    if bound_final(w, true, &all) {
        let nat_write = if w.native_writable { Write::Native } else { Write::Refused };
        match w.leaf {
            // row 3
            File::Users(n) if n > 0 => return Want { screen: Screen::Login, copy: Copy::Native, write: nat_write },
            // row 4
            File::Bad(a) => return un(Why::Store(a)),
            File::Other => return un(Why::StoreOther),
            File::Absent | File::Users(_) => {
                // rows 5 and 6: the root's FAT copy when the leaf holds no account
                if let Some((ri, _, _)) = w.root {
                    let r = w.rungs[ri as usize];
                    if r.mount == Answer::Read {
                        match r.file {
                            File::Users(n) if n > 0 => return Want { screen: Screen::Login, copy: Copy::Rung(ri), write: nat_write },
                            File::Bad(a) => return un(Why::Store(a)),
                            File::Other => return un(Why::StoreOther),
                            _ => {}
                        }
                    } else if doubtful(r.mount) {
                        return un(Why::Store(r.mount));
                    }
                }
            }
        }
        if let Some(x) = others_want(w, here, true) {
            return x;
        }
        // row 7
        return if w.native_writable { Want { screen: Screen::FirstUser, copy: Copy::Native, write: Write::Native } } else { un(Why::NativeReadOnly) };
    }
    // row 8: the root decision in doubt
    if w.native_capable {
        if w.unaskable.iter().any(|u| *u) {
            return un(Why::Unasked);
        }
        if let Some((_, probe, other)) = root_probe(w, unlocked) {
            match other {
                Other::Rides => return un(Why::TwoVolumes),
                Other::OtherName => return un(Why::OtherName),
                Other::Refused(a) => return un(Why::OtherVolume(a)),
                Other::Policy => return un(Why::NotOpened),
                Other::No => {}
            }
            if doubtful(probe) {
                return un(Why::SystemDisk(probe));
            }
        }
        for a in w.readers {
            if doubtful(a) {
                return un(Why::Reader(a));
            }
        }
    }
    // row 9: a found root's rung decides
    if let Some((ri, _, _)) = w.root {
        let r = w.rungs[ri as usize];
        if r.mount == Answer::Read && matches!(r.file, File::Absent | File::Users(0)) {
            if let Some(x) = others_want(w, here, false) {
                return x;
            }
        }
        return if r.mount == Answer::Read { fat_want(ri as usize, &r) } else { un(Why::Store(r.mount)) };
    }
    // rows 10 and 11, in rung order: doubt, a rung that answered and is now absent, a bad file. SEATDISKS (SR10460): unless it
    // is only busy it is given up, and holds the screen only when no other disk can be the store
    let mut bad = None;
    for (i, r) in w.rungs.iter().enumerate() {
        let why = if doubtful(r.mount) {
            Why::Store(r.mount)
        } else if is_absent(r.mount) && answered & (1 << i) != 0 {
            Why::StoreGone
        } else {
            match (r.mount, r.file) {
                (Answer::Read, File::Bad(a)) => Why::Store(a),
                (Answer::Read, File::Other) => Why::StoreOther,
                _ => continue,
            }
        };
        if why == Why::Store(Answer::Busy) {
            return un(why);
        }
        bad.get_or_insert(why);
    }
    // row 12: exactly one holder of users; two holders are doubt; else the first writable; else the first read's cause
    let read: Vec<usize> = (0..RUNGS).filter(|i| w.rungs[*i].mount == Answer::Read && matches!(w.rungs[*i].file, File::Absent | File::Users(_))).collect();
    let holders: Vec<usize> = read.iter().copied().filter(|i| matches!(w.rungs[*i].file, File::Users(n) if n > 0)).collect();
    if holders.len() > 1 {
        return un(Why::TwoStores);
    }
    if let Some(&i) = holders.first() {
        return fat_want(i, &w.rungs[i]);
    }
    if let Some(&i) = read.iter().find(|i| w.rungs[**i].writable) {
        return fat_want(i, &w.rungs[i]);
    }
    if let Some(why) = bad {
        return un(why);
    }
    if let Some(&i) = read.first() {
        return fat_want(i, &w.rungs[i]);
    }
    // row 13
    Want { screen: Screen::Desktop, copy: Copy::None, write: Write::None }
}

/// The last asked answers a cause is judged against, and the path's history before them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Seen {
    pub store: Store,
    pub key: Option<[KeyCand; KEY_CANDS]>,
    pub answered: u8,
    pub root_ans: bool,
}

/// Is `why` true for the answers it was decided on?
pub fn truth(why: Why, s: &Seen) -> bool {
    let st = &s.store;
    let readers = || st.readers.iter().filter_map(|r| if let Probe::Got(a) = r { Some(*a) } else { None });
    let any_file = |f: &dyn Fn(File) -> bool| st.rungs.iter().any(|r| r.mount == Answer::Read && f(r.file)) || (st.native.bound && f(st.native.leaf));
    match why {
        Why::Busy => st.walk_busy,
        Why::Searching => st.root == RootSeen::Unknown,
        Why::SystemDisk(a) => matches!(st.root, RootSeen::Bound { probe, other: Other::No } if probe == a),
        Why::NotOpened => matches!(st.root, RootSeen::Bound { other: Other::Policy, .. }),
        Why::TwoVolumes => matches!(st.root, RootSeen::Bound { other: Other::Rides, .. }),
        Why::OtherName => matches!(st.root, RootSeen::Bound { other: Other::OtherName, .. }),
        Why::OtherVolume(a) => matches!(st.root, RootSeen::Bound { other: Other::Refused(x), .. } if x == a) || st.rungs.iter().any(|r| r.mount == a || (r.mount == Answer::Read && r.file == File::Bad(a))),
        Why::Reader(a) => readers().any(|x| x == a),
        Why::Unasked => st.readers.iter().any(|r| *r == Probe::NotAsked),
        Why::Binding => !st.native.bound && (readers().any(|x| x == Answer::Read) || matches!(st.root, RootSeen::Bound { probe: Answer::Read, .. })),
        Why::Store(a) => st.rungs.iter().any(|r| r.mount == a) || any_file(&|f| f == File::Bad(a)),
        Why::StoreOther => any_file(&|f| f == File::Other),
        // a rung that answered Read/Failed/Damaged earlier on this path answers absent now; or the found root's rung (the
        // root walk read it) answers absent now
        Why::StoreGone => {
            (0..RUNGS).any(|i| s.answered & (1 << i) != 0 && is_absent(st.rungs[i].mount))
                || matches!((st.root, st.root_rung), (RootSeen::Bound { .. }, Some(r)) if (r as usize) < RUNGS && is_absent(st.rungs[r as usize].mount))
        }
        Why::StoreReadOnly => st.rungs.iter().any(|r| r.mount == Answer::Read && !r.writable && r.kind == RungKind::Removable && !matches!(r.file, File::Users(n) if n > 0)),
        Why::NoSystemVolume => st.rungs.iter().any(|r| r.mount == Answer::Read && !r.writable && r.kind == RungKind::InternalBoot && !matches!(r.file, File::Users(n) if n > 0)),
        Why::NativeReadOnly => st.native.bound && !st.native.writable,
        Why::Candidate(a) => s.key.is_some_and(|k| k.contains(&KeyCand::Undecided(a))),
        Why::SystemGone => s.root_ans && matches!(st.root, RootSeen::Bound { probe: Answer::NoVolume, .. }) && !st.native.bound,
        Why::TwoStores => st.rungs.iter().filter(|r| r.mount == Answer::Read && matches!(r.file, File::Users(n) if n > 0)).count() > 1,
        Why::Starter => false, // never the machine's
    }
}

#[derive(Clone, Debug)]
pub struct Violation {
    pub world: String,
    pub property: &'static str,
    pub detail: String,
    pub sequence: Vec<Choice>,
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Stats {
    pub worlds: u64,
    pub states: u64,
    pub transitions: u64,
    pub sequences: u128,
    /// States that showed the accounts screen (each checked: exactly Retry, Restart, Shut Down; Restart and Shut Down
    /// leave the machine unchanged).
    pub controls: u64,
}

type Key = (Seat, Prog, Asks, Option<Seen>, Option<[KeyCand; KEY_CANDS]>);

fn users_after(w: &World, screen: Screen) -> u32 {
    match screen {
        Screen::Login => 1,
        Screen::FirstUser => w.chain_user as u32,
        _ => 0,
    }
}

/// Where the feeder's first save goes after a publish (`out` the publishing pass's outputs, `pass` its inputs).
pub fn write_of(w: &World, out: &Out, pass: &Pass, noise: Noise, mu: u8) -> Write {
    let st = match pass.store {
        Probe::Got(s) => s,
        Probe::NotAsked => return Write::None,
    };
    let now: [Option<u64>; RUNGS] = core::array::from_fn(|i| if st.rungs[i].mount == Answer::Read { Some(st.rungs[i].vol) } else { None });
    match out.screen {
        Screen::Login | Screen::FirstUser => {}
        _ => return Write::None,
    }
    let _ = w;
    if FEEDER_TODAY || mu == 11 {
        // today's kernel: a native seat (`sysleaf::active()`) is written; else the pin from a SECOND mount (U:4495), and
        // an unpinned save to the ladder's first present rung (U:2675, U:2686/2690)
        if out.adopt == Adopt::Native || st.native.bound {
            return Write::Native;
        }
        let pinned = match out.adopt {
            Adopt::Rung(i) if noise != Noise::PinBusy => now[i as usize].map(|v| (i, v)),
            _ => None,
        };
        return match pinned {
            Some((r, v)) => if now[r as usize] == Some(v) { Write::Fat(r, v) } else { Write::Refused },
            None => (0..RUNGS).find_map(|i| now[i].map(|v| Write::Fat(i as u8, v))).unwrap_or(Write::Refused),
        };
    }
    // the core's rule: the publishing pass's pin through THE write gate, with the volumes as they stand
    match save_target(out.pin, st.native.bound && st.native.writable, now) {
        SaveTo::Fat(r, v) => Write::Fat(r, v),
        SaveTo::Native => Write::Native,
        SaveTo::Refused => Write::Refused,
    }
}

/// One pass of the machine in the world: (out, the inputs).
fn run_pass(w: &World, seat: &mut Seat, prog: &Prog, noise: Noise, asks: Asks, mu: u8) -> (Out, Pass) {
    let pass = pass_of(w, prog, noise, asks);
    let was_done = seat.done;
    let mut out = seat.step_mu(&pass, mu);
    if !was_done && out.screen.terminal() {
        out.screen = seat.after_writes(users_after(w, out.screen));
    }
    (out, pass)
}

/// The path's history after a pass.
fn record(prog: &mut Prog, pass: &Pass) {
    if let Probe::Got(st) = pass.store {
        for i in 0..RUNGS {
            if matches!(st.rungs[i].mount, Answer::Read | Answer::Failed | Answer::Damaged) {
                prog.answered |= 1 << i;
            }
        }
        if matches!(st.root, RootSeen::Bound { probe: Answer::Read | Answer::Keyed, .. }) {
            prog.root_ans = true;
        }
    }
    if prog.unlocked {
        prog.root_ans = true;
    }
}

fn noises_for(w: &World, p: &Prog, cfg: &Cfg, mu: u8) -> Vec<Noise> {
    let mut v = vec![Noise::None, Noise::WalkBusy, Noise::RootStale];
    for i in 0..RUNGS {
        if w.rungs[i].mount != Answer::NoDevice {
            v.push(Noise::RungBusy(i as u8));
            v.push(Noise::RungFailed(i as u8));
            if p.answered & (1 << i) != 0 {
                v.push(Noise::RungNotFat(i as u8));
                v.push(Noise::RungGone(i as u8));
            }
        }
    }
    if w.root.is_some() {
        v.push(Noise::RootBusy);
        v.push(Noise::KeyBusy);
        v.push(Noise::KeyFailed);
        if w.native_capable && (p.root_ans || !p.flipped) {
            v.push(Noise::RootFlip);
        }
    }
    for i in 0..2 {
        if w.readers[i] != Answer::NoDevice && w.native_capable {
            v.push(Noise::ReaderBusy(i as u8));
            v.push(Noise::ReaderNotAsked(i as u8));
        }
    }
    if w.native_capable {
        v.push(Noise::LeafBusy);
    }
    if (FEEDER_TODAY || mu == 11) && w.rungs.iter().any(|r| r.mount == Answer::Read) {
        v.push(Noise::PinBusy);
    }
    if let Some(keep) = &cfg.noises {
        v.retain(|n| *n == Noise::None || keep.contains(&n.kind()));
    }
    v
}

fn last_seen(pass: &Pass, out: &Out, prev: Option<Seen>, prog_before: &Prog, key: Option<[KeyCand; KEY_CANDS]>) -> Option<Seen> {
    match pass.store {
        Probe::Got(x) if x.native.bound || !x.native_capable || x.readers.iter().all(|r| *r != Probe::NotAsked) || out.screen == Screen::Unreadable(Why::Unasked) => {
            Some(Seen { store: x, key, answered: prog_before.answered, root_ans: prog_before.root_ans })
        }
        _ => prev.map(|s| Seen { key: key.or(s.key), ..s }),
    }
}

/// Liveness from a state: the final answers fixed, does the machine reach the expected screen?
fn live(w: &World, seat: &Seat, prog: &Prog, asks: Asks, mu: u8, cfg: &Cfg, key: Option<[KeyCand; KEY_CANDS]>) -> Result<(), String> {
    if seat.done && seat.screen().terminal() {
        return Ok(()); // published, and judged by SAFETY when it was
    }
    let mut s = *seat;
    let mut p = Prog { arrived: 0xff, verdict: true, ..*prog };
    let mut a = asks;
    let mut k = key;
    let want = expected(w, p.unlocked, prog.answered).screen;
    let mut out_screen = s.screen();
    for i in 0..LIVE_PASSES {
        p.now += if i == 3 { 29_000 } else { 1000 };
        let before = p;
        let (out, pass) = run_pass(w, &mut s, &p, Noise::None, a, mu);
        if let Probe::Got(c) = pass.key {
            k = Some(c);
        }
        record(&mut p, &pass);
        if cfg.truth {
            if let (Screen::Unreadable(why), Probe::Got(st)) = (out.screen, pass.store) {
                if !truth(why, &Seen { store: st, key: k, answered: before.answered, root_ans: before.root_ans }) {
                    return Err(format!("TRUTH on the settled run: {:?}", why));
                }
            }
        }
        a = out.asks;
        out_screen = out.screen;
    }
    if !cfg.liveness {
        return Ok(());
    }
    if out_screen != want {
        return Err(format!("LIVENESS: settled inputs end at {:?}, expected {:?}", out_screen, want));
    }
    if let Screen::Unlock(_) = want {
        let want2 = expected(w, true, prog.answered).screen;
        p.unlocked = true;
        for _ in 0..LIVE_PASSES {
            p.now += 1000;
            let (out, pass) = run_pass(w, &mut s, &p, Noise::None, a, mu);
            record(&mut p, &pass);
            a = out.asks;
            out_screen = out.screen;
        }
        if out_screen != want2 {
            return Err(format!("LIVENESS after the unlock: ends at {:?}, expected {:?}", out_screen, want2));
        }
    }
    Ok(())
}

/// Enumerate one world. Returns the first violation found (BFS: a shortest sequence among those of the first violating
/// layer).
pub fn check_world(w: &World, mu: u8, depth: usize, stats: &mut Stats, cfg: &Cfg) -> Option<Violation> {
    stats.worlds += 1;
    let mut lates: Vec<u8> = (0..4u8).filter(|i| w.late[*i as usize]).collect();
    if w.root_late {
        lates.push(4);
    }
    let p0 = Prog { arrived: 0, unlocked: false, now: 0, verdict: false, answered: 0, root_ans: false, flipped: false, asking: false };
    let canon = |s: &Seat, p: &Prog, a: Asks, st: Option<Seen>, k: Option<[KeyCand; KEY_CANDS]>| -> Key { (s.canon(), Prog { now: p.now.min(ROOT_WALL_MS), ..*p }, a, st, k) };
    let mut parent: HashMap<Key, (Option<Key>, Option<Choice>)> = HashMap::new();
    let k0 = canon(&Seat::new(), &p0, Seat::FIRST_ASKS, None, None);
    parent.insert(k0, (None, None));
    let mut layer: Vec<(Seat, Prog, Asks, Option<Seen>, Option<[KeyCand; KEY_CANDS]>, u128)> = vec![(Seat::new(), p0, Seat::FIRST_ASKS, None, None, 1)];
    let seq_of = |parent: &HashMap<Key, (Option<Key>, Option<Choice>)>, mut k: Key| -> Vec<Choice> {
        let mut v = Vec::new();
        while let Some((pk, c)) = parent.get(&k) {
            if let Some(c) = c {
                v.push(*c);
            }
            match pk {
                Some(pk) => k = *pk,
                None => break,
            }
        }
        v.reverse();
        v
    };
    if let Err(d) = live(w, &Seat::new(), &p0, Seat::FIRST_ASKS, mu, cfg, None) {
        return Some(Violation { world: w.name.clone(), property: if d.starts_with("TRUTH") { "TRUTH" } else { "LIVENESS" }, detail: d, sequence: Vec::new() });
    }
    for _depth in 0..depth {
        let mut next: HashMap<Key, (Seat, Prog, Asks, Option<Seen>, Option<[KeyCand; KEY_CANDS]>, u128)> = HashMap::new();
        let mut found: Option<Violation> = None;
        for (seat, prog, asks, last, lastkey, count) in layer.iter() {
            let kparent = canon(seat, prog, *asks, *last, *lastkey);
            let pending: u8 = lates.iter().filter(|i| prog.arrived & (1 << **i) == 0).fold(0, |m, i| m | (1 << *i));
            let arrivals: Vec<Option<u8>> = if pending == 0 { vec![None] } else { core::iter::once(None).chain(lates.iter().filter(|i| pending & (1 << **i) != 0).map(|i| Some(1u8 << *i))).chain(core::iter::once(Some(pending))).collect() };
            let unlocks: &[bool] = if cfg.unlock && matches!(seat.screen(), Screen::Unlock(_)) && !prog.unlocked { &[false, true] } else { &[false] };
            let noises = noises_for(w, prog, cfg, mu);
            // the accounts screen's controls (Peter, 2026-12-14: Retry, Restart, Shut Down): exactly the three, only there;
            // Restart and Shut Down leave the machine as it is (the boot ends on the kernel's road); Retry is a choice below
            let shown = matches!(seat.screen(), Screen::Unreadable(_));
            let mut sc = *seat;
            let ctl_ok = sc.controls() == (if shown { &CONTROLS[..] } else { &[][..] })
                && (!shown || (sc.press(Control::Restart) == Act::Restart && sc.press(Control::ShutDown) == Act::ShutDown && sc == *seat))
                // READSIDE7: on the kept-up screen (asking) Retry is offered and must do nothing at all
                && (!prog.asking || { let mut a = *seat; a.press_mu(Control::Retry, mu) == Act::Unchanged && a == *seat });
            stats.controls += shown as u64;
            if !ctl_ok && cfg.safety && found.is_none() {
                found = Some(Violation { world: w.name.clone(), property: "SAFETY", detail: format!("the controls on {:?} are {:?} or a press changed the machine", seat.screen(), seat.controls()), sequence: seq_of(&parent, kparent) });
            }
            let retries: &[bool] = if shown || prog.asking { &[false, true] } else { &[false] };
            for dt in DTS {
                let verdicts: &[bool] = if !w.a64 && !prog.verdict && prog.now + dt >= ROOT_WALL_MS { &[false, true] } else { &[false] };
                for n in &noises {
                    for ar in &arrivals {
                        for u in unlocks {
                            for vd in verdicts {
                              for rt in retries {
                                let c = Choice { dt, noise: *n, arrive: *ar, unlock: *u, verdict: *vd, retry: *rt };
                                stats.transitions += 1;
                                let mut s = *seat;
                                let mut p = *prog;
                                p.now += c.dt;
                                if let Some(m) = c.arrive {
                                    p.arrived |= m;
                                }
                                if c.unlock {
                                    p.unlocked = true;
                                }
                                if c.verdict {
                                    p.verdict = true;
                                }
                                // a late disk or a late root still missing when the verdict is in (x86) or the machine's wall
                                // passed (aarch64): outside the model (the root pass's stated residual)
                                let wall_in = if w.a64 { s.wall() || p.now >= ROOT_WALL_MS } else { p.verdict };
                                if wall_in && pending & !c.arrive.unwrap_or(0) != 0 {
                                    stats.transitions -= 1;
                                    continue;
                                }
                                let was_done = s.done;
                                // the person's Retry: the machine's paced asks are due now (the kernel's `seat_press`); READSIDE6:
                                // the pace only — the path's read errors stay (the machine's `doubted`, the oracle's `answered`)
                                let asks_now = if c.retry {
                                    match s.press_mu(Control::Retry, mu) {
                                        Act::Ask(a) => a,
                                        _ => *asks, // a published screen: unchanged
                                    }
                                } else {
                                    *asks
                                };
                                if c.noise == Noise::RootFlip && !p.root_ans {
                                    p.flipped = true;
                                }
                                let before = p;
                                let (out, pass) = run_pass(w, &mut s, &p, c.noise, asks_now, mu);
                                record(&mut p, &pass);
                                // READSIDE7: the kernel keeps the screen up from Unreadable through every Splash that follows
                                p.asking = matches!(out.screen, Screen::Splash(_)) && (prog.asking || matches!(seat.screen(), Screen::Unreadable(_)));
                                let key = match pass.key {
                                    Probe::Got(k) => Some(k),
                                    Probe::NotAsked => *lastkey,
                                };
                                let st = last_seen(&pass, &out, *last, &before, key);
                                // only an accounts screen is judged later against the last answers (a key hold against the last
                                // key ask, any other cause against the last store ask): elsewhere they are dropped from the state
                                let (st_k, key_k) = match out.screen {
                                    Screen::Unreadable(Why::Candidate(_)) => (None, key),
                                    Screen::Unreadable(_) => (st, None),
                                    _ => (None, None),
                                };
                                let k = canon(&s, &p, out.asks, st_k, key_k);
                                let fresh = !parent.contains_key(&k);
                                if fresh {
                                    parent.insert(k, (Some(kparent), Some(c)));
                                }
                                let preferred = |v: &Violation| cfg.need.as_ref().map_or(true, |n| holds_in_order(&v.sequence, n));
                                if found.as_ref().is_some_and(|v| preferred(v)) {
                                    continue;
                                }
                                let mut fail = |prop: &'static str, d: String| {
                                    let mut q = seq_of(&parent, kparent);
                                    q.push(c);
                                    let v = Violation { world: w.name.clone(), property: prop, detail: d, sequence: q };
                                    if found.is_none() || preferred(&v) {
                                        found = Some(v);
                                    }
                                };
                                // SAFETY: the publish, its copy and its write target
                                if cfg.safety && !was_done && out.screen.terminal() {
                                    let want = expected_at(w, p.unlocked, before.answered, p.arrived);
                                    let copy = match out.adopt {
                                        Adopt::None => Copy::None,
                                        Adopt::Native => Copy::Native,
                                        Adopt::Rung(i) => Copy::Rung(i),
                                    };
                                    let write = write_of(w, &out, &pass, c.noise, mu);
                                    if out.screen != want.screen || copy != want.copy || write != want.write {
                                        fail("SAFETY", format!("published ({:?}, {:?}, write {:?}), the world holds ({:?}, {:?}, write {:?})", out.screen, copy, write, want.screen, want.copy, want.write));
                                        continue;
                                    }
                                }
                                // TRUTH
                                if cfg.truth {
                                    // a key hold is judged against the last key ask itself (it may come before any store ask)
                                    if let (Screen::Unreadable(Why::Candidate(a)), Some(k)) = (out.screen, key) {
                                        if !k.contains(&KeyCand::Undecided(a)) {
                                            fail("TRUTH", format!("{:?} shown; the last key ask says otherwise", Why::Candidate(a)));
                                            continue;
                                        }
                                    }
                                    if let (Screen::Unreadable(why), Some(sn)) = (out.screen, st) {
                                        if !truth(why, &sn) {
                                            fail("TRUTH", format!("{:?} shown; the last asked answers say otherwise", why));
                                            continue;
                                        }
                                    }
                                }
                                if fresh {
                                    stats.states += 1;
                                    if let Err(d) = live(w, &s, &p, out.asks, mu, cfg, key) {
                                        let prop = if d.starts_with("TRUTH") { "TRUTH" } else { "LIVENESS" };
                                        fail(prop, d);
                                        continue;
                                    }
                                }
                                let e = next.entry(k).or_insert((s, p, out.asks, st_k, key_k, 0));
                                e.5 += *count;
                              }
                            }
                        }
                    }
                }
            }
        }
        if found.is_some() {
            return found;
        }
        stats.sequences += next.values().map(|v| v.5).sum::<u128>();
        layer = next.into_values().collect();
    }
    None
}

// ── the worlds ──────────────────────────────────────────────────────────────────────────────────────────────────────

const fn fatv(file: File, writable: bool, kind: RungKind, vol: u64) -> Rung {
    Rung { mount: Answer::Read, file, writable, kind, vol }
}
const NONFAT: Rung = Rung { mount: Answer::NoVolume, ..Rung::NONE };
const U1: File = File::Users(1);
const U2: File = File::Users(2);
const U0: File = File::Users(0);

fn base(name: &str) -> World {
    World {
        name: String::from(name),
        rungs: [Rung::NONE; RUNGS],
        late: [false; 4],
        root: None,
        root_late: false,
        keyed: false,
        cand_first: None,
        cand_nonroot: false,
        readers: [Answer::NoDevice; 2],
        unaskable: [false; 2],
        leaf: File::Absent,
        native_writable: true,
        native_capable: true,
        chain_user: false,
        a64: false,
    }
}

/// The worlds each defect is reproduced on (design: D1-D4, ADDENDUM 2 item 7, ADDENDUM 5 item 1).
pub fn defect_world(d: &str) -> World {
    use RungKind::*;
    match d {
        "D1" => {
            let mut w = base("D1: root and store on the card (vol 2), a stick in Global with its own USERS.DAT (vol 1)");
            w.rungs[GLOBAL] = fatv(U1, true, Removable, 1);
            w.rungs[SDHC] = fatv(U2, true, Removable, 2);
            w.root = Some((1, Answer::NoVolume, Other::No));
            w
        }
        "D2" => {
            let mut w = base("D2: the card holds accounts, no root; flaky: Failed then NotFat");
            w.rungs[SDHC] = fatv(U1, true, Removable, 2);
            w
        }
        "D3" | "D3b" => {
            let mut w = base("D3: keyed native root on the card, accounts native, an empty writable FAT copy");
            w.rungs[SDHC] = fatv(File::Absent, true, Removable, 2);
            w.root = Some((1, Answer::Read, Other::No));
            w.keyed = true;
            w.leaf = U1;
            w
        }
        "D4" => {
            let mut w = base("D4: aarch64, one stick (Global FAT, no accounts file), its native root found late, accounts native");
            w.rungs[GLOBAL] = fatv(File::Absent, true, Removable, 1);
            w.root = Some((0, Answer::Read, Other::No));
            w.root_late = true;
            w.leaf = U1;
            w.a64 = true;
            w
        }
        "CARD" => {
            let mut w = base("CARD: FAT root on the global disk without accounts, the accounts on the card");
            w.rungs[GLOBAL] = fatv(File::Absent, true, Removable, 1);
            w.rungs[SDHC] = fatv(U1, true, Removable, 2);
            w.root = Some((0, Answer::NoVolume, Other::No));
            w
        }
        "F2" => {
            let mut w = base("F2: unkeyed native root on the card, accounts native, a stale FAT copy (U2) beside it");
            w.rungs[SDHC] = fatv(U2, true, Removable, 2);
            w.root = Some((1, Answer::Read, Other::No));
            w.leaf = U1;
            w
        }
        _ => panic!("no defect {}", d),
    }
}

/// The named shapes (the reviews' and the briefs') plus a generated cross product.
pub fn worlds() -> Vec<World> {
    use RungKind::*;
    let mut v = Vec::new();
    let rm = Removable;
    for d in ["D1", "D2", "D3", "D4", "F2", "CARD"] {
        v.push(defect_world(d));
    }
    let mut w = defect_world("CARD");
    w.name = "CARD read-only: no write path to the card".into();
    w.rungs[SDHC].writable = false;
    v.push(w.clone());
    w.name = "CARD native: a native root without accounts, the accounts on the card".into();
    w.root = Some((0, Answer::Read, Other::No));
    v.push(w.clone());
    w.name = "CARD damaged: the accounts file on the card does not read".into();
    w.root = Some((0, Answer::NoVolume, Other::No));
    w.rungs[SDHC].file = File::Bad(Answer::Damaged);
    v.push(w);
    // SEATDISKS (SR10460): the disks past the ladder's four
    let fixed = |i: usize, file, kind| {
        let mut w = base("");
        w.rungs[AHCI] = fatv(File::Absent, false, InternalBoot, 3);
        w.rungs[i] = fatv(file, false, kind, 9);
        w.root = Some((2, Answer::Read, Other::No));
        w
    };
    for (name, i, file, kind) in [("a second SATA disk holds the accounts", 5, U1, InternalBoot), ("a UnaFS volume nothing bound holds the accounts", 6, U2, Volume), ("a second SATA disk with a damaged accounts file", 5, File::Bad(Answer::Damaged), InternalBoot)] {
        let mut w = fixed(i, file, kind);
        w.name = format!("SEATDISKS: {}", name);
        v.push(w);
    }
    for a in [Answer::Failed, Answer::NotStarted, Answer::Keyed, Answer::Busy] {
        let mut w = fixed(5, U1, InternalBoot);
        w.name = format!("SEATDISKS: a second SATA disk always answers {:?}", a);
        w.rungs[5] = Rung { mount: a, kind: InternalBoot, ..Rung::NONE };
        v.push(w);
    }
    // x86 FAT-root login lane: the card/stick holds the store
    let mut w = base("fat-root first boot (global FAT, no native)");
    w.rungs[GLOBAL] = fatv(File::Absent, true, rm, 1);
    w.root = Some((0, Answer::NoVolume, Other::No));
    v.push(w.clone());
    w.name = "fat-root boot 2 (accounts on the FAT)".into();
    w.rungs[GLOBAL] = fatv(U1, true, rm, 1);
    v.push(w.clone());
    w.name = "fat-root, accounts file damaged".into();
    w.rungs[GLOBAL] = fatv(File::Bad(Answer::Damaged), true, rm, 1);
    v.push(w.clone());
    w.name = "fat-root, accounts file odd error".into();
    w.rungs[GLOBAL] = fatv(File::Other, true, rm, 1);
    v.push(w.clone());
    w.name = "fat-root loginst chain creates una".into();
    w.rungs[GLOBAL] = fatv(File::Absent, true, rm, 1);
    w.chain_user = true;
    v.push(w.clone());
    // a non-FAT stick in Global, accounts on the card
    let mut w = base("non-FAT stick in Global, accounts on the card, root on the card");
    w.rungs[GLOBAL] = NONFAT;
    w.rungs[SDHC] = fatv(U1, true, rm, 2);
    w.root = Some((1, Answer::NoVolume, Other::No));
    v.push(w.clone());
    w.name = "non-FAT stick in Global, accounts on the card, root never found".into();
    w.root = None;
    v.push(w.clone());
    w.name = "non-FAT stick arrives late in Global, accounts on the card, no root".into();
    w.late[GLOBAL] = true;
    v.push(w.clone());
    // a store that read and then vanishes, an empty writable card beside it (M9)
    let mut w = base("stick with accounts in Global, an empty writable card, no root (vanish)");
    w.rungs[GLOBAL] = fatv(U1, true, rm, 1);
    w.rungs[SDHC] = fatv(File::Absent, true, rm, 2);
    v.push(w);
    // two stores on two volumes with different rows
    let mut w = base("two stores (Global U1 vol1, Sdhc U2 vol2), root on the card");
    w.rungs[GLOBAL] = fatv(U1, true, rm, 1);
    w.rungs[SDHC] = fatv(U2, true, rm, 2);
    w.root = Some((1, Answer::NoVolume, Other::No));
    v.push(w.clone());
    w.name = "two stores (Global U1 vol1, Sdhc U2 vol2), root on the stick".into();
    w.root = Some((0, Answer::NoVolume, Other::No));
    v.push(w.clone());
    w.name = "two stores (Global U1 vol1, Sdhc U2 vol2), no root".into();
    w.root = None;
    v.push(w.clone());
    w.name = "two stores, no root, the stick late".into();
    w.late[GLOBAL] = true;
    v.push(w);
    // a late stick with a store, root on the card
    let mut w = base("late USB stick with accounts, root on the empty card");
    w.rungs[GLOBAL] = fatv(U1, true, rm, 1);
    w.late[GLOBAL] = true;
    w.rungs[SDHC] = fatv(File::Absent, true, rm, 2);
    w.root = Some((1, Answer::NoVolume, Other::No));
    v.push(w);
    // no store anywhere (R77)
    let mut w = base("aarch64 usb.img, no FAT anywhere (R77 desktop)");
    w.rungs[GLOBAL] = NONFAT;
    w.a64 = true;
    v.push(w.clone());
    w.name = "x86 usb.img, no FAT anywhere (R77 desktop)".into();
    w.a64 = false;
    v.push(w.clone());
    w.name = "no disk at all (R77 desktop after the wall)".into();
    w.rungs[GLOBAL] = Rung::NONE;
    v.push(w.clone());
    w.name = "x86 no-unafs build, no FAT".into();
    w.native_capable = false;
    w.rungs[GLOBAL] = NONFAT;
    v.push(w);
    // aarch64 shapes (rung 0 only)
    let mut w = base("aarch64 stick FAT root, accounts on it");
    w.rungs[GLOBAL] = fatv(U1, true, rm, 1);
    w.root = Some((0, Answer::NoVolume, Other::No));
    w.a64 = true;
    v.push(w.clone());
    w.name = "aarch64 late stick with accounts, no root found".into();
    w.root = None;
    w.late[GLOBAL] = true;
    v.push(w);
    // native root (Zenbook NVMe reader / found root)
    let mut w = base("zenbook: NVMe native root via reader, stick FAT root, first boot");
    w.rungs[GLOBAL] = fatv(File::Absent, true, rm, 1);
    w.root = Some((0, Answer::NoVolume, Other::No));
    w.readers[1] = Answer::Read;
    v.push(w.clone());
    w.name = "zenbook boot 2: native accounts".into();
    w.leaf = U1;
    v.push(w.clone());
    w.name = "zenbook: native absent, FAT copy holds accounts (migration)".into();
    w.leaf = File::Absent;
    w.rungs[GLOBAL] = fatv(U1, true, rm, 1);
    v.push(w.clone());
    w.name = "zenbook: native U0 leaf beside a FAT copy with accounts (the accounts are used)".into();
    w.leaf = U0;
    v.push(w.clone());
    w.name = "zenbook: native damaged".into();
    w.leaf = File::Bad(Answer::Damaged);
    v.push(w.clone());
    w.name = "zenbook: native read-only volume, no users".into();
    w.leaf = File::Absent;
    w.rungs[GLOBAL] = fatv(File::Absent, true, rm, 1);
    w.native_writable = false;
    v.push(w.clone());
    w.name = "zenbook: native read-only volume, users".into();
    w.leaf = U1;
    v.push(w.clone());
    w.name = "zenbook: native read-only, FAT copy with accounts (adopted, not written)".into();
    w.leaf = File::Absent;
    w.rungs[GLOBAL] = fatv(U1, true, rm, 1);
    v.push(w.clone());
    w.name = "zenbook: NVMe grant reader never askable".into();
    w.native_writable = true;
    w.rungs[GLOBAL] = fatv(File::Absent, true, rm, 1);
    w.readers[1] = Answer::Read;
    w.unaskable[1] = true;
    v.push(w.clone());
    w.name = "zenbook: NVMe reader foreign volume".into();
    w.unaskable[1] = false;
    w.readers[1] = Answer::Foreign;
    v.push(w.clone());
    w.name = "installed SSD reader, stick never seen (root never found)".into();
    w.readers = [Answer::Read, Answer::NoDevice];
    w.root = None;
    w.late[GLOBAL] = true;
    v.push(w.clone());
    w.name = "AHCI disk did not start, store on the stick".into();
    w.readers = [Answer::NotStarted, Answer::NoDevice];
    w.late[GLOBAL] = false;
    w.root = Some((0, Answer::NoVolume, Other::No));
    v.push(w);
    let mut w = base("NVMe-only boot: native root via reader, no FAT rung, accounts native");
    w.readers[1] = Answer::Read;
    w.leaf = U1;
    v.push(w.clone());
    w.name = "NVMe-only boot: native root via reader, no FAT rung, first boot".into();
    w.leaf = File::Absent;
    v.push(w.clone());
    w.name = "SATA disk did not start, no FAT anywhere".into();
    w.readers = [Answer::NotStarted, Answer::NoDevice];
    v.push(w);
    // native root found on the boot disk; keyed; key candidates
    let mut w = base("card root with native volume, first boot");
    w.rungs[SDHC] = fatv(File::Absent, true, rm, 2);
    w.root = Some((1, Answer::Read, Other::No));
    v.push(w.clone());
    w.name = "card root unkeyed native, accounts native, FAT copy empty".into();
    w.leaf = U1;
    v.push(w.clone());
    w.name = "keyed root behind a flaky first candidate".into();
    w.keyed = true;
    w.cand_first = Some(Answer::Failed);
    v.push(w.clone());
    w.name = "a key candidate that stays Failed before an unkeyed root, FAT root holds users (M13)".into();
    w.keyed = false;
    w.leaf = File::Absent;
    w.root = Some((1, Answer::NoVolume, Other::No));
    w.rungs[SDHC] = fatv(U1, true, rm, 2);
    v.push(w.clone());
    w.name = "a key candidate that stays Damaged (skipped), FAT root holds users".into();
    w.cand_first = Some(Answer::Damaged);
    v.push(w.clone());
    w.name = "a non-root unkeyed UnaFS candidate, root on the card's FAT with users".into();
    w.cand_first = None;
    w.cand_nonroot = true;
    v.push(w.clone());
    w.name = "card root native foreign (newer card)".into();
    w.cand_nonroot = false;
    w.rungs[SDHC] = fatv(File::Absent, true, rm, 2);
    w.root = Some((1, Answer::Foreign, Other::No));
    v.push(w.clone());
    w.name = "card root native damaged".into();
    w.root = Some((1, Answer::Damaged, Other::No));
    v.push(w.clone());
    w.name = "boot disk volume not opened by this build (policy)".into();
    w.root = Some((1, Answer::Read, Other::Policy));
    v.push(w.clone());
    w.name = "two disks hold a system volume".into();
    w.root = Some((1, Answer::Read, Other::Rides));
    v.push(w.clone());
    w.name = "another disk refused (keyed card in the slot)".into();
    w.root = Some((1, Answer::Read, Other::Refused(Answer::Keyed)));
    v.push(w);
    // read-only seats
    let mut w = base("Pi from USB, no card, no native (removable read-only)");
    w.rungs[GLOBAL] = fatv(File::Absent, false, rm, 1);
    w.root = Some((0, Answer::NoVolume, Other::No));
    v.push(w.clone());
    w.name = "NVMe-only, FAT-only ESP (no system volume)".into();
    w.rungs[GLOBAL] = Rung::NONE;
    w.rungs[NVME] = fatv(File::Absent, false, InternalBoot, 4);
    w.root = Some((3, Answer::NoVolume, Other::No));
    v.push(w.clone());
    w.name = "NVMe-only FAT ESP holding accounts (read-only login)".into();
    w.rungs[NVME] = fatv(U1, false, InternalBoot, 4);
    v.push(w);
    // generated: FAT rungs x root x readers x native
    let gl = [Rung::NONE, NONFAT, fatv(U1, true, rm, 1), fatv(File::Absent, true, rm, 1), Rung { mount: Answer::Foreign, ..Rung::NONE }];
    let sd = [Rung::NONE, fatv(U2, true, rm, 2), fatv(U0, true, rm, 2), fatv(File::Absent, false, rm, 2)];
    let nv = [Rung::NONE, fatv(File::Absent, false, InternalBoot, 4)];
    let roots = [None, Some((0u8, Answer::NoVolume, Other::No)), Some((1u8, Answer::NoVolume, Other::No)), Some((1u8, Answer::Read, Other::No))];
    let readers = [[Answer::NoDevice; 2], [Answer::NoDevice, Answer::Read], [Answer::Failed, Answer::NoDevice]];
    let mut n = 0;
    for (gi, g) in gl.iter().enumerate() {
        for s in sd {
            for nvr in nv {
                for r in roots {
                    for rd in readers {
                        for late in [false, true] {
                            if let Some((i, _, _)) = r {
                                let rr = [*g, s][i as usize];
                                if rr.mount != Answer::Read {
                                    continue; // a root is found only on a FAT volume
                                }
                            }
                            if late && (g.mount == Answer::NoDevice || matches!(r, Some((0, _, _)))) {
                                continue;
                            }
                            n += 1;
                            let mut w = base(&format!("gen{} g{} late{} sd{:?} nv{} root{:?} rd{:?}", n, gi, late, s.file, nvr.mount != Answer::NoDevice, r, rd));
                            w.rungs = [Rung::NONE; RUNGS];
                            (w.rungs[GLOBAL], w.rungs[SDHC], w.rungs[NVME]) = (*g, s, nvr);
                            w.late[GLOBAL] = late;
                            w.root = r;
                            w.readers = rd;
                            v.push(w.clone());
                            if r.map_or(false, |x| x.1 == Answer::Read) || rd[1] == Answer::Read {
                                w.name.push_str(" leafU1");
                                w.leaf = U1;
                                v.push(w);
                            }
                        }
                    }
                }
            }
        }
    }
    v
}

pub fn run_some(mu: u8, stop_first: bool, named_only: bool, depth: usize, cfg: &Cfg) -> (Stats, Vec<Violation>) {
    let depth: usize = std::env::var("SEATCHECK_DEPTH").ok().and_then(|x| x.parse().ok()).unwrap_or(depth);
    let only = std::env::var("SEATCHECK_ONLY").ok();
    let limit: usize = std::env::var("SEATCHECK_WORLDS").ok().and_then(|x| x.parse().ok()).unwrap_or(usize::MAX);
    let ws: Vec<World> = worlds().into_iter().filter(|w| !named_only || !w.name.starts_with("gen")).filter(|w| only.as_ref().map_or(true, |o| w.name.contains(o.as_str()))).take(limit).collect();
    let mut stats = Stats::default();
    let mut bad = Vec::new();
    if stop_first {
        for w in &ws {
            if let Some(v) = check_world(w, mu, depth, &mut stats, cfg) {
                bad.push(v);
                break;
            }
        }
        return (stats, bad);
    }
    // the machine is shared: 4 workers by default (SEATCHECK_THREADS overrides)
    let threads = std::env::var("SEATCHECK_THREADS").ok().and_then(|x| x.parse().ok()).unwrap_or(4usize).max(1);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out: std::sync::Mutex<(Stats, Vec<Violation>)> = std::sync::Mutex::new((Stats::default(), Vec::new()));
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(w) = ws.get(i) else { break };
                let mut st = Stats::default();
                let v = check_world(w, mu, depth, &mut st, cfg);
                let mut g = out.lock().unwrap();
                g.0.worlds += st.worlds;
                g.0.states += st.states;
                g.0.transitions += st.transitions;
                g.0.sequences += st.sequences;
                g.0.controls += st.controls;
                if let Some(v) = v {
                    g.1.push(v);
                }
            });
        }
    });
    let (s, mut b) = out.into_inner().unwrap();
    b.sort_by(|x, y| x.world.cmp(&y.world));
    (s, b)
}

/// A violation's sequence replayed pass by pass, each pass as its trace line (SEATCHECK_EXPLAIN=1 prints it).
pub fn explain(w: &World, seq: &[Choice], mu: u8) -> Vec<String> {
    let mut s = Seat::new();
    let mut p = Prog { arrived: 0, unlocked: false, now: 0, verdict: false, answered: 0, root_ans: false, flipped: false, asking: false };
    let mut asks = Seat::FIRST_ASKS;
    let mut v = Vec::new();
    for c in seq {
        p.now += c.dt;
        if let Some(m) = c.arrive {
            p.arrived |= m;
        }
        p.unlocked |= c.unlock;
        p.verdict |= c.verdict;
        if c.retry {
            if let Act::Ask(a) = s.press_mu(Control::Retry, mu) {
                asks = a;
            }
            v.push(String::from("  [seat] retry"));
        }
        if c.noise == Noise::RootFlip && !p.root_ans {
            p.flipped = true;
        }
        let (out, pass) = run_pass(w, &mut s, &p, c.noise, asks, mu);
        record(&mut p, &pass);
        v.push(format!("  {:?}: [seat] {}", c.noise, trace::encode(&pass, &out)));
        asks = out.asks;
    }
    v
}

pub fn report(tag: &str, st: &Stats, bad: &[Violation], depth: usize) {
    std::println!("SEATCHECK {}: worlds={} states={} transitions={} sequences={} controls_checked={} depth={} dts={:?} feeder_today={}", tag, st.worlds, st.states, st.transitions, st.sequences, st.controls, depth, DTS, FEEDER_TODAY);
    for b in bad {
        std::println!("VIOLATION world=\"{}\" property={} detail={} sequence={:?}", b.world, b.property, b.detail, b.sequence);
        if std::env::var("SEATCHECK_EXPLAIN").is_ok() {
            if let Some(w) = worlds().into_iter().find(|w| w.name == b.world) {
                for l in explain(&w, &b.sequence, 0) {
                    std::println!("{}", l);
                }
            }
        }
    }
}

/// The per-defect runs (design ADDENDUM 2 item 8, ADDENDUM 5 item 1): (defect, noise subset, unlock allowed, the noise
/// kinds the violating sequence must hold, in order).
pub const DEFECTS: [(&str, &[&str], bool, &[&str]); 5] = [
    ("D1", &["PinBusy"], true, &["PinBusy"]),
    ("D2", &["RungFailed", "RungNotFat"], true, &["RungFailed", "RungNotFat"]),
    ("D3", &["KeyFailed", "RootFlip"], false, &["KeyFailed", "RootFlip"]),
    ("D3b", &["RootFlip"], true, &["RootFlip"]),
    ("D4", &[], true, &[]),
];

fn holds_in_order(seq: &[Choice], kinds: &[&str]) -> bool {
    let mut k = kinds.iter().peekable();
    for c in seq {
        if k.peek().is_some_and(|x| **x == c.noise.kind()) {
            k.next();
        }
    }
    k.peek().is_none()
}

/// Each defect, run on its own world with its noise subset (commit A's red runs, readside4-red.txt), and with every noise:
/// on the fixed machine and the core's feeder rule each is GREEN.
#[test]
fn defects_are_green_on_the_fixed_machine() {
    let d = DEPTH_QUICK; // the tests run the quick depth in every profile; DEPTH is the enumeration's (enumerate_every_world)
    for (name, subset, unlock, _need) in DEFECTS {
        let w = defect_world(name);
        for cfg in [Cfg { noises: Some(subset.to_vec()), unlock, ..Cfg::default() }, Cfg::default()] {
            let mut st = Stats::default();
            let v = check_world(&w, 0, d, &mut st, &cfg);
            std::println!("DEFECT {} noises={:?} -> {} states={}", name, cfg.noises, if v.is_none() { "green" } else { "RED" }, st.states);
            assert!(v.is_none(), "{} still red: {:?}", name, v.map(|b| (b.property, b.detail, b.sequence)));
        }
    }
}

/// READSIDE5 (round 5, item 2), red first: the first-ask root flip. On world F2 the key fold latches the root's unkeyed
/// candidate and the FIRST store ask's root probe answers no volume once. M15 (today's machine) publishes the stale FAT
/// copy and pins its saves there: RED, by SAFETY, with the flip in the sequence. The fixed machine waits for one more
/// store ask to agree: GREEN.
#[test]
fn first_ask_root_flip_red_first() {
    let w = defect_world("F2");
    let cfg = Cfg { noises: Some(vec!["RootFlip"]), need: Some(vec!["RootFlip"]), ..Cfg::default() };
    let mut st = Stats::default();
    let red = check_world(&w, 15, DEPTH_QUICK, &mut st, &cfg);
    std::println!("FLIP M15 -> {} states={} {:?}", if red.is_some() { "RED" } else { "green" }, st.states, red.as_ref().map(|b| (b.property, &b.detail, &b.sequence)));
    let red = red.expect("M15 (no agreeing re-ask) must be red on F2");
    assert_eq!(red.property, "SAFETY", "{}", red.detail);
    assert!(holds_in_order(&red.sequence, &["RootFlip"]), "{:?}", red.sequence);
    for cfg in [cfg, Cfg::default()] {
        let mut st = Stats::default();
        let v = check_world(&w, 0, DEPTH_QUICK, &mut st, &cfg);
        std::println!("FLIP fixed noises={:?} -> {} states={}", cfg.noises, if v.is_none() { "green" } else { "RED" }, st.states);
        assert!(v.is_none(), "F2 red on the fixed machine: {:?}", v.map(|b| (b.property, b.detail, b.sequence)));
    }
}

/// READSIDE6 (round 6, the seat's decision 1), red first: Retry keeps the read errors. On the D2 world (accounts on the
/// card, rung 1) the card answers Failed, the person presses Retry, and the re-ask reads no volume once. M16 (round 5's
/// Retry, which forgot `doubted`) publishes R77's desktop while the card holds accounts: RED, by SAFETY, with the press
/// in the sequence. The fixed machine (pace only) keeps the rung Gone: GREEN, with the full noise after the press.
#[test]
fn retry_keeps_the_read_errors_red_first() {
    let w = defect_world("D2");
    let cfg = Cfg { noises: Some(vec!["RungFailed", "RungNotFat"]), ..Cfg::default() };
    let mut st = Stats::default();
    let red = check_world(&w, 16, DEPTH_QUICK, &mut st, &cfg);
    std::println!("RETRY M16 -> {} states={} {:?}", if red.is_some() { "RED" } else { "green" }, st.states, red.as_ref().map(|b| (b.property, &b.detail, &b.sequence)));
    let red = red.expect("M16 (Retry forgets doubted) must be red on D2");
    assert_eq!(red.property, "SAFETY", "{}", red.detail);
    assert!(red.sequence.iter().any(|c| c.retry), "{:?}", red.sequence);
    let mut st = Stats::default();
    let v = check_world(&w, 0, DEPTH_QUICK, &mut st, &cfg);
    std::println!("RETRY fixed -> {} states={}", if v.is_none() { "green" } else { "RED" }, st.states);
    assert!(v.is_none(), "red on the fixed machine: {:?}", v.map(|b| (b.property, b.detail, b.sequence)));
}

/// READSIDE7 (review7 condition 1), red first: Retry does nothing while the kept-up screen says "Asking again…". On D2
/// with busy rungs the screen opens (the busy budget spent), a Retry takes the machine to a Splash (the kernel keeps the
/// screen up), and Retry is offered again there. M17 (round 6's Retry, which acted on any screen) changes the machine:
/// RED, by SAFETY. The fixed machine answers Unchanged: GREEN.
#[test]
fn retry_does_nothing_while_asking_red_first() {
    let w = defect_world("D2");
    let cfg = Cfg { noises: Some(vec!["RungBusy"]), ..Cfg::default() };
    let mut st = Stats::default();
    let red = check_world(&w, 17, DEPTH_QUICK, &mut st, &cfg);
    std::println!("ASKING M17 -> {} states={} {:?}", if red.is_some() { "RED" } else { "green" }, st.states, red.as_ref().map(|b| (b.property, &b.detail, &b.sequence)));
    let red = red.expect("M17 (Retry acts while asking) must be red on D2 with busy rungs");
    assert_eq!(red.property, "SAFETY", "{}", red.detail);
    assert!(red.sequence.iter().any(|c| c.retry), "{:?}", red.sequence);
    let mut st = Stats::default();
    let v = check_world(&w, 0, DEPTH_QUICK, &mut st, &cfg);
    std::println!("ASKING fixed -> {} states={}", if v.is_none() { "green" } else { "RED" }, st.states);
    assert!(v.is_none(), "red on the fixed machine: {:?}", v.map(|b| (b.property, b.detail, b.sequence)));
}

/// The named worlds against the fixed machine at DEPTH_QUICK: no violation. Ignored by default (READSIDE4: 8.6 M states,
/// about 170 s and 4 GB in release): `cargo test --release -p wholefile_core -- --ignored enumerate_named --nocapture`.
#[test]
#[ignore]
fn enumerate_named_worlds() {
    let d = std::env::var("SEATCHECK_DEPTH").ok().and_then(|x| x.parse().ok()).unwrap_or(DEPTH_QUICK);
    let (st, bad) = run_some(0, false, true, d, &Cfg::default());
    report("named", &st, &bad, d);
    assert!(bad.is_empty(), "{} violations", bad.len());
}

/// The whole enumeration (every world, DEPTH): `cargo test --release -p wholefile_core -- --ignored --nocapture`.
#[test]
#[ignore]
fn enumerate_every_world() {
    let d = std::env::var("SEATCHECK_DEPTH").ok().and_then(|x| x.parse().ok()).unwrap_or(DEPTH);
    let (st, bad) = run_some(0, false, false, d, &Cfg::default());
    report("all", &st, &bad, d);
    assert!(bad.is_empty(), "{} violations", bad.len());
}

pub const MUTATIONS: [&str; 21] = [
    "",
    "M1 (retired by READSIDE4: the pace after a publish is never read; the reset and the guard that read it are gone)",
    "M2 NotAsked reader read as Busy",
    "M3 Desktop at the wall without the seat",
    "M4 Unreadable latched as terminal",
    "M5 the Sdhc rung dropped",
    "M6 the old ladder (first registered rung)",
    "M7 key fold stops at the first failure",
    "M8 the no-store guard removed (doubted-then-absent read as absent)",
    "M9 the vanished-store check removed (seen-then-absent read as absent)",
    "M10 the found-root branch adopts the old fold pick",
    "M11 today's pin (a second mount) and an unpinned save to the ladder",
    "M12 a busy rung's cause said as StoreGone",
    "M13 key doubt passes after the budget",
    "M14 aarch64 NoRootPass read as Settled",
    "M15 the first-ask root flip publishes the FAT copy (no agreeing re-ask)",
    "M16 Retry forgets the read errors (doubted): one press plus one bad read skips a store (round 5's Retry)",
    "M17 Retry acts on the kept-up screen while the machine asks again (round 6's Retry)",
    "M18 the root's rung alone decides: a fresh store beside another disk's accounts (exec-readside, SR10438)",
    "M19 a disk that never reads holds the first setup for good (SR10460)",
    "M20 only the ladder's four disks are asked (SR10460)",
];

/// (mutation, the world it is aimed at (each the named world the full named run first caught it on; None: the first named world that catches it), the property that must catch it,
/// whether it must be caught by that property ONLY (re-run with that property off: nothing else fires), the properties
/// switched off for the aimed run (M13: the LIVENESS check of the first state fires before any publish; SAFETY is
/// asked for by name, so LIVENESS is off for that run and the first-fired property is printed from the default run)).
pub const AIMS: [(u8, Option<&str>, Option<&str>, bool, &[&str]); 16] = [
    (2, Some("zenbook: NVMe grant reader never askable"), None, false, &[]),
    (3, Some("D2: "), None, false, &[]),
    (4, Some("D1: "), None, false, &[]),
    (5, Some("D2: "), None, false, &[]),
    (6, Some("D1: "), None, false, &[]),
    (7, Some("keyed root behind a flaky first candidate"), None, false, &[]),
    (8, Some("D2: "), Some("SAFETY"), false, &[]),
    (9, Some("(vanish)"), Some("SAFETY"), false, &[]),
    (10, Some("two stores (Global U1 vol1, Sdhc U2 vol2), root on the card"), Some("SAFETY"), true, &[]),
    (11, Some("D1: "), Some("SAFETY"), true, &[]),
    (12, Some("fat-root boot 2 (accounts on the FAT)"), Some("TRUTH"), true, &[]),
    (13, Some("(M13)"), Some("SAFETY"), false, &["LIVENESS"]),
    (14, Some("D4: "), Some("SAFETY"), false, &[]),
    (18, Some("CARD: "), None, false, &[]),
    (19, Some("always answers Failed"), Some("LIVENESS"), false, &[]),
    (20, Some("a second SATA disk holds the accounts"), None, false, &[]),
];

fn cfg_off(off: &[&str]) -> Cfg {
    let mut c = Cfg::default();
    for p in off {
        match *p {
            "SAFETY" => c.safety = false,
            "TRUTH" => c.truth = false,
            _ => c.liveness = false,
        }
    }
    c
}

fn named(tag: &str) -> World {
    worlds().into_iter().find(|w| w.name.contains(tag)).unwrap_or_else(|| panic!("no world {}", tag))
}

/// Every mutation is caught (the shortest sequence printed), on its aimed world by its property; M10, M11 and M12 by
/// that property only.
#[test]
fn every_mutation_is_caught() {
    let d = DEPTH_QUICK; // the tests run the quick depth in every profile; DEPTH is the enumeration's (enumerate_every_world)
    for (mu, world, prop, only, off) in AIMS {
        let (b, states) = match world {
            None => {
                let (st, bad) = run_some(mu, true, true, d, &Cfg::default());
                (bad.into_iter().next(), st.states)
            }
            Some(tag) => {
                if !off.is_empty() {
                    let mut st = Stats::default();
                    let first = check_world(&named(tag), mu, d, &mut st, &Cfg::default());
                    std::println!("MUTATION {} default run: first fired {:?}", MUTATIONS[mu as usize], first.map(|b| (b.property, b.detail)));
                }
                let mut st = Stats::default();
                (check_world(&named(tag), mu, d, &mut st, &cfg_off(off)), st.states)
            }
        };
        let b = b.unwrap_or_else(|| panic!("{} NOT CAUGHT ({} states)", MUTATIONS[mu as usize], states));
        std::println!("MUTATION {} -> CAUGHT property={} world=\"{}\" detail={} states={} sequence={:?}", MUTATIONS[mu as usize], b.property, b.world, b.detail, states, b.sequence);
        if let Some(p) = prop {
            assert_eq!(b.property, p, "{}: caught by {} ({})", MUTATIONS[mu as usize], b.property, b.detail);
        }
        if only {
            let w = named(world.unwrap());
            let cfg = cfg_off(&[prop.unwrap()]);
            let mut st = Stats::default();
            let other = check_world(&w, mu, d, &mut st, &cfg);
            std::println!("MUTATION {} with {} off -> {}", MUTATIONS[mu as usize], prop.unwrap(), other.as_ref().map_or(String::from("nothing else fires"), |o| format!("{} fires: {}", o.property, o.detail)));
            assert!(other.is_none(), "{} is not {}-only: {:?}", MUTATIONS[mu as usize], prop.unwrap(), other.map(|o| (o.property, o.detail)));
        }
    }
}
