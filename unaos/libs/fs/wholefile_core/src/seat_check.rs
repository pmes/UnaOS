// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! READSIDE3 (LEDGER SR10256): the bounded model checker of [`super::Seat`].
//!
//! A WORLD is a boot shape: the final answer of every probe (four FAT rungs, the root and its native volume, the two
//! root grant readers, the native seat, the key) plus which removable disks arrive late. Per pass the checker branches
//! over: the clock step dt in {1, 999, 1000, 29000} ms (crosses the 1 s re-ask, the 2 s busy budget and the 30 s root
//! wall on both sides of each); at most ONE probe answering a transient (busy; a root walk that met busy or is stale; a
//! reader that could not be asked); at most one late disk arriving (only before the root wall: a disk after the wall is
//! the root pass's stated residual); the person unlocking a keyed root while its form is up. Probes the machine did not
//! ask are NotAsked. States are deduplicated on (the machine with its clock origin dropped, the world's progress); every
//! clock in the machine is an age saturating at its wall, so the canon is finite. The depth bound is a bound, not a
//! fixpoint: "every reachable state" means every state reachable within DEPTH passes.
//!
//! Properties on every reachable state / transition:
//! * SAFETY: a published screen (Login / FirstUser / Desktop) equals the world's EXPECTED screen (an independent table,
//!   [`expected`]) — so a Desktop only where no store exists, a first-user form only over a seat read empty that can
//!   save, a login only over accounts that exist, never an older or emptier copy; `may_write` / `migrate` only on and
//!   after the publishing pass.
//! * LIVENESS: from every reachable state, with the final answers fixed, the expected screen is reached within
//!   LIVE_PASSES passes (a keyed world: the unlock form, then after the unlock the expected screen).
//! * TRUTH: every accounts screen's cause is true for the last asked inputs ([`truth`]).

extern crate std;

use super::*;
use crate::presence::{Answer, Other, RootSeen, Why};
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

#[derive(Clone, Debug)]
pub struct World {
    pub name: String,
    pub rungs: [Rung; 4],
    pub late: [bool; 4],
    /// The root found on rung i: its native probe and what stands in the way.
    pub root: Option<(u8, Answer, Other)>,
    /// The root's native volume is keyed (its probe answers Keyed until unlocked).
    pub keyed: bool,
    /// A key candidate before the root that never reads.
    pub flaky_first: bool,
    pub readers: [Answer; 2],
    pub unaskable: [bool; 2],
    pub leaf: File,
    pub native_writable: bool,
    pub native_capable: bool,
    /// A test chain creates a user after the publish (the loginst lane).
    pub chain_user: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Noise {
    None,
    RungBusy(u8),
    RootBusy,
    WalkBusy,
    RootStale,
    ReaderBusy(u8),
    ReaderNotAsked(u8),
    LeafBusy,
    KeyBusy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Prog {
    pub arrived: u8,
    pub unlocked: bool,
    pub now: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Choice {
    pub dt: u64,
    pub noise: Noise,
    /// A bitmask of late disks arriving on this pass.
    pub arrive: Option<u8>,
    pub unlock: bool,
}

fn arrived(w: &World, p: &Prog, i: usize) -> bool {
    !w.late[i] || p.arrived & (1 << i) != 0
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
        Some((i, Answer::Read, Other::No)) => all || arrived(w, p, i as usize),
        _ => false,
    }
}

/// The inputs of one pass.
pub fn pass_of(w: &World, p: &Prog, noise: Noise, asks: Asks, wall: bool) -> Pass {
    let rung = |i: usize| -> Rung {
        if !arrived(w, p, i) {
            return Rung::NONE;
        }
        if noise == Noise::RungBusy(i as u8) {
            return Rung { mount: Answer::Busy, ..Rung::NONE };
        }
        w.rungs[i]
    };
    let rungs = [rung(0), rung(1), rung(2), rung(3)];
    let disks = rungs.iter().any(|r| r.mount != Answer::NoDevice) || w.readers.iter().any(|a| *a != Answer::NoDevice);
    let rp = root_probe(w, p.unlocked);
    let found = rp.filter(|(i, _, _)| arrived(w, p, *i as usize));
    let root = match found {
        Some((_, a, o)) => RootSeen::Bound { probe: if noise == Noise::RootBusy { Answer::Busy } else { a }, other: o },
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
    if noise == Noise::RootBusy && found.is_some() && !w.readers.contains(&Answer::Read) {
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
        root_pass: found.is_some() || wall,
        root_rung: found.map(|(i, _, _)| i),
        native_capable: w.native_capable,
        readers: [reader(0), reader(1)],
        rungs,
        native,
    };
    let mut cands = [KeyCand::Absent; KEY_CANDS];
    for i in 0..2 {
        if w.readers[i] == Answer::Read {
            cands[i] = KeyCand::Unkeyed;
        }
    }
    if w.flaky_first {
        cands[2] = KeyCand::Undecided(Answer::Failed);
    }
    if let Some((_, a, _)) = found {
        cands[3] = if noise == Noise::KeyBusy {
            KeyCand::Undecided(Answer::Busy)
        } else {
            match a {
                Answer::Keyed => KeyCand::Keyed,
                Answer::Read | Answer::Foreign | Answer::Damaged => KeyCand::Unkeyed,
                Answer::NoVolume | Answer::NoDevice => KeyCand::Absent,
                x => KeyCand::Undecided(x),
            }
        };
    }
    Pass {
        now: p.now,
        disks,
        unlocked: p.unlocked,
        key: if asks.key { Probe::Got(cands) } else { Probe::NotAsked },
        store: if asks.store { Probe::Got(store) } else { Probe::NotAsked },
    }
}

fn ro_why(kind: RungKind) -> Why {
    if kind == RungKind::InternalBoot { Why::NoSystemVolume } else { Why::StoreReadOnly }
}

fn file_screen(f: File, writable: bool, kind: RungKind) -> Screen {
    match f {
        File::Users(n) if n > 0 => Screen::Login,
        File::Users(_) | File::Absent => {
            if writable {
                Screen::FirstUser
            } else {
                Screen::Unreadable(ro_why(kind))
            }
        }
        File::Bad(a) => Screen::Unreadable(Why::Store(a)),
        File::Other => Screen::Unreadable(Why::StoreOther),
    }
}

fn doubtful(a: Answer) -> bool {
    !matches!(a, Answer::Read | Answer::NoDevice | Answer::NoVolume)
}

/// THE expected screen of a world once every answer is final and every disk has arrived (independent of the machine:
/// the boot rules as a table, written from SECURITY.md and the rulings).
pub fn expected(w: &World, unlocked: bool) -> Screen {
    let all = Prog { arrived: 0xff, unlocked, now: 0 };
    let s = expected_raw(w, &all);
    if w.chain_user && s == Screen::FirstUser { Screen::Login } else { s }
}

fn expected_raw(w: &World, p: &Prog) -> Screen {
    if w.keyed && !p.unlocked && w.root.is_some() && w.native_capable && !w.readers.contains(&Answer::Read) {
        return Screen::Unlock(3);
    }
    if bound_final(w, true, p) {
        // native accounts win; absent -> the boot FAT's rows migrate; else the first user, if the seat saves
        return match w.leaf {
            File::Users(n) if n > 0 => Screen::Login,
            File::Bad(a) => Screen::Unreadable(Why::Store(a)),
            File::Other => Screen::Unreadable(Why::StoreOther),
            File::Absent | File::Users(_) => {
                let from = if w.leaf == File::Absent { w.root.map(|(i, _, _)| w.rungs[i as usize]) } else { None };
                match from {
                    Some(r) if r.mount == Answer::Read && matches!(r.file, File::Users(n) if n > 0) => Screen::Login,
                    Some(r) if r.mount == Answer::Read && matches!(r.file, File::Bad(_) | File::Other) => file_screen(r.file, true, r.kind),
                    Some(r) if doubtful(r.mount) => Screen::Unreadable(Why::Store(r.mount)),
                    _ => {
                        if w.native_writable {
                            Screen::FirstUser
                        } else {
                            Screen::Unreadable(Why::NativeReadOnly)
                        }
                    }
                }
            }
        };
    }
    if w.native_capable {
        if let Some(i) = w.unaskable.iter().position(|u| *u) {
            let _ = i;
            return Screen::Unreadable(Why::Unasked);
        }
        if let Some((_, probe, other)) = root_probe(w, p.unlocked) {
            match other {
                Other::Rides => return Screen::Unreadable(Why::TwoVolumes),
                Other::Refused(a) => return Screen::Unreadable(Why::OtherVolume(a)),
                Other::Policy => return Screen::Unreadable(Why::NotOpened),
                Other::No => {}
            }
            if doubtful(probe) {
                return Screen::Unreadable(Why::SystemDisk(probe));
            }
        }
        for a in w.readers {
            if doubtful(a) {
                return Screen::Unreadable(Why::Reader(a));
            }
        }
    }
    if let Some((i, _, _)) = w.root {
        let r = w.rungs[i as usize];
        return if r.mount == Answer::Read { file_screen(r.file, r.writable, r.kind) } else { Screen::Unreadable(Why::Store(r.mount)) };
    }
    // no root: every rung in order; absence never hides a later rung, doubt anywhere is doubt
    for r in w.rungs {
        if doubtful(r.mount) {
            return Screen::Unreadable(Why::Store(r.mount));
        }
    }
    let read: Vec<Rung> = w.rungs.iter().copied().filter(|r| r.mount == Answer::Read).collect();
    for r in &read {
        if matches!(r.file, File::Bad(_) | File::Other) {
            return file_screen(r.file, r.writable, r.kind);
        }
    }
    let pick = read
        .iter()
        .find(|r| matches!(r.file, File::Users(n) if n > 0))
        .or_else(|| read.iter().find(|r| matches!(r.file, File::Users(_))))
        .or_else(|| read.iter().find(|r| r.writable))
        .or_else(|| read.first());
    match pick {
        Some(r) => file_screen(r.file, r.writable, r.kind),
        None => Screen::Desktop,
    }
}

/// Is `why` true for the store answers it was decided on?
pub fn truth(why: Why, s: &Store) -> bool {
    let readers = || s.readers.iter().filter_map(|r| if let Probe::Got(a) = r { Some(*a) } else { None });
    let any_file = |f: &dyn Fn(File) -> bool| s.rungs.iter().any(|r| r.mount == Answer::Read && f(r.file)) || (s.native.bound && f(s.native.leaf));
    match why {
        Why::Busy => s.walk_busy,
        Why::Searching => s.root == RootSeen::Unknown,
        Why::SystemDisk(a) => matches!(s.root, RootSeen::Bound { probe, other: Other::No } if probe == a),
        Why::NotOpened => matches!(s.root, RootSeen::Bound { other: Other::Policy, .. }),
        Why::TwoVolumes => matches!(s.root, RootSeen::Bound { other: Other::Rides, .. }),
        Why::OtherVolume(a) => matches!(s.root, RootSeen::Bound { other: Other::Refused(x), .. } if x == a),
        Why::Reader(a) => readers().any(|x| x == a),
        Why::Unasked => s.readers.iter().any(|r| *r == Probe::NotAsked),
        Why::Binding => !s.native.bound && (readers().any(|x| x == Answer::Read) || matches!(s.root, RootSeen::Bound { probe: Answer::Read, .. })),
        Why::Store(a) => s.rungs.iter().any(|r| r.mount == a) || any_file(&|f| f == File::Bad(a)),
        Why::StoreOther => any_file(&|f| f == File::Other),
        Why::StoreGone => s.rungs.iter().any(|r| crate::presence::is_absent(r.mount)),
        Why::StoreReadOnly => s.rungs.iter().any(|r| r.mount == Answer::Read && !r.writable && r.kind == RungKind::Removable && !matches!(r.file, File::Users(n) if n > 0)),
        Why::NoSystemVolume => s.rungs.iter().any(|r| r.mount == Answer::Read && !r.writable && r.kind == RungKind::InternalBoot && !matches!(r.file, File::Users(n) if n > 0)),
        Why::NativeReadOnly => s.native.bound && !s.native.writable,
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
}

type Key = (Seat, Prog, Asks, Option<Store>);

fn users_after(w: &World, screen: Screen) -> u32 {
    match screen {
        Screen::Login => 1,
        Screen::FirstUser => w.chain_user as u32,
        _ => 0,
    }
}

/// One pass of the machine in the world: (new seat, out, the inputs).
fn run_pass(w: &World, seat: &mut Seat, prog: &Prog, noise: Noise, asks: Asks, mu: u8) -> (Out, Pass) {
    let pass = pass_of(w, prog, noise, asks, prog.now >= ROOT_WALL_MS); // the kernel root pass: 30 s from its first call (the boot)
    let was_done = seat.done;
    let mut out = seat.step_mu(&pass, mu);
    if !was_done && out.screen.terminal() {
        out.screen = seat.after_writes(users_after(w, out.screen));
    }
    (out, pass)
}

fn live_noises(w: &World) -> Vec<Noise> {
    let mut v = vec![Noise::None, Noise::WalkBusy, Noise::RootStale];
    for i in 0..4 {
        if w.rungs[i].mount != Answer::NoDevice {
            v.push(Noise::RungBusy(i as u8));
        }
    }
    if w.root.is_some() {
        v.push(Noise::RootBusy);
        v.push(Noise::KeyBusy);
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
    v
}

/// Liveness from a state: the final answers fixed, does the machine reach the expected screen?
fn live(w: &World, seat: &Seat, prog: &Prog, asks: Asks, mu: u8) -> Result<(), String> {
    let mut s = *seat;
    let mut p = Prog { arrived: 0xff, ..*prog };
    let mut a = asks;
    let want = expected(w, p.unlocked);
    let mut out_screen = s.screen();
    for k in 0..LIVE_PASSES {
        p.now += if k == 3 { 29_000 } else { 1000 };
        let (out, pass) = run_pass(w, &mut s, &p, Noise::None, a, mu);
        if let (Screen::Unreadable(why), Probe::Got(st)) = (out.screen, pass.store) {
            if !truth(why, &st) {
                return Err(format!("TRUTH on the settled run: {:?}", why));
            }
        }
        a = out.asks;
        out_screen = out.screen;
    }
    if out_screen != want {
        return Err(format!("LIVENESS: settled inputs end at {:?}, expected {:?}", out_screen, want));
    }
    if let Screen::Unlock(_) = want {
        // the person types the key: the expected screen after the unlock
        let want2 = expected(w, true);
        p.unlocked = true;
        for _ in 0..LIVE_PASSES {
            p.now += 1000;
            let (out, _) = run_pass(w, &mut s, &p, Noise::None, a, mu);
            a = out.asks;
            out_screen = out.screen;
        }
        if out_screen != want2 {
            return Err(format!("LIVENESS after the unlock: ends at {:?}, expected {:?}", out_screen, want2));
        }
    }
    Ok(())
}

/// Enumerate one world. Returns the first violation (shortest sequence: BFS order).
pub fn check_world(w: &World, mu: u8, depth: usize, stats: &mut Stats) -> Option<Violation> {
    stats.worlds += 1;
    let noises = live_noises(w);
    let lates: Vec<u8> = (0..4u8).filter(|i| w.late[*i as usize]).collect();
    let start = (Seat::new(), Prog { arrived: 0, unlocked: false, now: 0 }, Seat::FIRST_ASKS);
    let mut parent: HashMap<Key, (Option<Key>, Option<Choice>)> = HashMap::new();
    let canon = |s: &Seat, p: &Prog, a: Asks, st: Option<Store>| -> Key { (s.canon(), Prog { now: 0, ..*p }, a, st) };
    let k0 = canon(&start.0, &start.1, start.2, None);
    parent.insert(k0, (None, None));
    let mut layer: Vec<(Seat, Prog, Asks, Option<Store>, u128)> = vec![(start.0, start.1, start.2, None, 1)];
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
    if let Err(d) = live(w, &start.0, &start.1, start.2, mu) {
        return Some(Violation { world: w.name.clone(), property: "LIVENESS", detail: d, sequence: Vec::new() });
    }
    for _depth in 0..depth {
        let mut next: HashMap<Key, (Seat, Prog, Asks, Option<Store>, u128)> = HashMap::new();
        for (seat, prog, asks, last_store, count) in layer.iter() {
            let kparent = canon(seat, prog, *asks, *last_store);
            let mut choices: Vec<Choice> = Vec::new();
            let pending: u8 = lates.iter().filter(|i| prog.arrived & (1 << **i) == 0).fold(0, |m, i| m | (1 << *i));
            // a late disk arrives before the wall (one at a time, or all that remain at once)
            let arrivals: Vec<Option<u8>> = if pending == 0 { vec![None] } else { core::iter::once(None).chain(lates.iter().filter(|i| pending & (1 << **i) != 0).map(|i| Some(1u8 << *i))).chain(core::iter::once(Some(pending))).collect() };
            let unlocks: &[bool] = if matches!(seat.screen(), Screen::Unlock(_)) && !prog.unlocked { &[false, true] } else { &[false] };
            for dt in DTS {
                for n in &noises {
                    for ar in &arrivals {
                        for u in unlocks {
                            choices.push(Choice { dt, noise: *n, arrive: *ar, unlock: *u });
                        }
                    }
                }
            }
            for c in choices {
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
                let was_done = s.done;
                let (out, pass) = run_pass(w, &mut s, &p, c.noise, *asks, mu);
                if (s.wall() || p.now >= ROOT_WALL_MS) && lates.iter().any(|i| p.arrived & (1 << *i) == 0) {
                    stats.transitions -= 1;
                    continue; // the root wall (the machine's, or the kernel root pass's own 30 s verdict) passed with a late disk not arrived: outside the model (the root pass's stated residual)
                }
                // the answers a cause is judged against: the last ask in which every reader answered (a pass whose reader
                // could not be asked decides nothing and keeps the screen), or this pass for the "could not be asked" cause
                let st = match pass.store {
                    Probe::Got(x) if x.native.bound || !x.native_capable || x.readers.iter().all(|r| *r != Probe::NotAsked) => Some(x),
                    Probe::Got(x) if out.screen == Screen::Unreadable(Why::Unasked) => Some(x),
                    _ => *last_store,
                };
                let k = canon(&s, &p, out.asks, st);
                let fresh = !parent.contains_key(&k);
                if fresh {
                    parent.insert(k, (Some(kparent), Some(c)));
                }
                let fail = |prop: &'static str, d: String, parent: &HashMap<Key, (Option<Key>, Option<Choice>)>| Some(Violation { world: w.name.clone(), property: prop, detail: d, sequence: seq_of(parent, k) });
                // SAFETY
                if !was_done && out.screen.terminal() {
                    let want = expected(w, p.unlocked);
                    if out.screen != want {
                        return fail("SAFETY", format!("published {:?}, the world holds {:?}", out.screen, want), &parent);
                    }
                }
                if (out.may_write || out.migrate) && !(s.done && matches!(out.screen, Screen::Login | Screen::FirstUser)) {
                    return fail("SAFETY", format!("may_write={} migrate={} before a published seat ({:?})", out.may_write, out.migrate, out.screen), &parent);
                }
                // TRUTH
                if let (Screen::Unreadable(why), Some(st)) = (out.screen, st) {
                    if !truth(why, &st) {
                        return fail("TRUTH", format!("{:?} shown; the last asked answers say otherwise", why), &parent);
                    }
                }
                if fresh {
                    stats.states += 1;
                    if let Err(d) = live(w, &s, &p, out.asks, mu) {
                        let prop = if d.starts_with("TRUTH") { "TRUTH" } else { "LIVENESS" };
                        return fail(prop, d, &parent);
                    }
                }
                let e = next.entry(k).or_insert((s, p, out.asks, st, 0));
                e.4 += *count;
            }
        }
        stats.sequences += next.values().map(|v| v.4).sum::<u128>();
        layer = next.into_values().collect();
    }
    None
}

// ── the worlds ──────────────────────────────────────────────────────────────────────────────────────────────────────

const fn fat(file: File, writable: bool, kind: RungKind) -> Rung {
    Rung { mount: Answer::Read, file, writable, kind }
}
const NONFAT: Rung = Rung { mount: Answer::NoVolume, ..Rung::NONE };
const U1: File = File::Users(1);
const U0: File = File::Users(0);

fn base(name: &str) -> World {
    World {
        name: String::from(name),
        rungs: [Rung::NONE; 4],
        late: [false; 4],
        root: None,
        keyed: false,
        flaky_first: false,
        readers: [Answer::NoDevice; 2],
        unaskable: [false; 2],
        leaf: File::Absent,
        native_writable: true,
        native_capable: true,
        chain_user: false,
    }
}

/// The named shapes (the reviews' and the brief's) plus a generated cross product.
pub fn worlds() -> Vec<World> {
    use RungKind::*;
    let mut v = Vec::new();
    let rm = Removable;
    // x86 FAT-root login lane: the card/stick holds the store
    let mut w = base("fat-root first boot (global FAT, no native)");
    w.rungs[GLOBAL] = fat(File::Absent, true, rm);
    w.root = Some((0, Answer::NoVolume, Other::No));
    v.push(w.clone());
    w.name = "fat-root boot 2 (accounts on the FAT)".into();
    w.rungs[GLOBAL] = fat(U1, true, rm);
    v.push(w.clone());
    w.name = "fat-root, accounts file damaged".into();
    w.rungs[GLOBAL] = fat(File::Bad(Answer::Damaged), true, rm);
    v.push(w.clone());
    w.name = "fat-root, accounts file odd error".into();
    w.rungs[GLOBAL] = fat(File::Other, true, rm);
    v.push(w.clone());
    w.name = "fat-root loginst chain creates una".into();
    w.rungs[GLOBAL] = fat(File::Absent, true, rm);
    w.chain_user = true;
    v.push(w.clone());
    // the review's fail-open: a non-FAT stick in Global, accounts on the card (root found on the card / never found)
    let mut w = base("non-FAT stick in Global, accounts on the card, root on the card");
    w.rungs[GLOBAL] = NONFAT;
    w.rungs[SDHC] = fat(U1, true, rm);
    w.root = Some((1, Answer::NoVolume, Other::No));
    v.push(w.clone());
    w.name = "non-FAT stick in Global, accounts on the card, root never found".into();
    w.root = None;
    v.push(w.clone());
    w.name = "non-FAT stick arrives late in Global, accounts on the card, no root".into();
    w.late[GLOBAL] = true;
    v.push(w.clone());
    // a late stick with a store, root on the card
    let mut w = base("late USB stick with accounts, root on the empty card");
    w.rungs[GLOBAL] = fat(U1, true, rm);
    w.late[GLOBAL] = true;
    w.rungs[SDHC] = fat(File::Absent, true, rm);
    w.root = Some((1, Answer::NoVolume, Other::No));
    v.push(w);
    // no store anywhere (R77)
    let mut w = base("aarch64 usb.img, no FAT anywhere (R77 desktop)");
    w.rungs[GLOBAL] = NONFAT;
    v.push(w.clone());
    w.name = "no disk at all (R77 desktop after the wall)".into();
    w.rungs[GLOBAL] = Rung::NONE;
    v.push(w.clone());
    w.name = "x86 no-unafs build, no FAT".into();
    w.native_capable = false;
    w.rungs[GLOBAL] = NONFAT;
    v.push(w);
    // native root (Zenbook NVMe reader / found root)
    let mut w = base("zenbook: NVMe native root via reader, stick FAT root, first boot");
    w.rungs[GLOBAL] = fat(File::Absent, true, rm);
    w.root = Some((0, Answer::NoVolume, Other::No));
    w.readers[1] = Answer::Read;
    v.push(w.clone());
    w.name = "zenbook boot 2: native accounts".into();
    w.leaf = U1;
    v.push(w.clone());
    w.name = "zenbook: native absent, FAT copy holds accounts (migration)".into();
    w.leaf = File::Absent;
    w.rungs[GLOBAL] = fat(U1, true, rm);
    v.push(w.clone());
    w.name = "zenbook: native damaged".into();
    w.leaf = File::Bad(Answer::Damaged);
    v.push(w.clone());
    w.name = "zenbook: native read-only volume, no users (finding 4)".into();
    w.leaf = File::Absent;
    w.rungs[GLOBAL] = fat(File::Absent, true, rm);
    w.native_writable = false;
    v.push(w.clone());
    w.name = "zenbook: native read-only volume, users".into();
    w.leaf = U1;
    v.push(w.clone());
    w.name = "zenbook: NVMe grant reader never askable".into();
    w.leaf = File::Absent;
    w.native_writable = true;
    w.readers[1] = Answer::Read;
    w.unaskable[1] = true;
    v.push(w.clone());
    w.name = "zenbook: NVMe reader foreign volume".into();
    w.unaskable[1] = false;
    w.readers[1] = Answer::Foreign;
    v.push(w.clone());
    w.name = "installed SSD reader, stick never seen (finding 2: root never found)".into();
    w.readers = [Answer::Read, Answer::NoDevice];
    w.root = None;
    w.rungs[GLOBAL] = fat(File::Absent, true, rm);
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
    // native root found on the boot disk; keyed
    let mut w = base("card root with native volume, first boot");
    w.rungs[SDHC] = fat(File::Absent, true, rm);
    w.root = Some((1, Answer::Read, Other::No));
    v.push(w.clone());
    w.name = "card root keyed native, boot 2 (unlock, then login)".into();
    w.keyed = true;
    w.leaf = U1;
    v.push(w.clone());
    w.name = "keyed root behind a flaky first candidate (finding 5)".into();
    w.flaky_first = true;
    v.push(w.clone());
    w.name = "card root native foreign (newer card)".into();
    w.keyed = false;
    w.flaky_first = false;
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
    w.rungs[GLOBAL] = fat(File::Absent, false, rm);
    w.root = Some((0, Answer::NoVolume, Other::No));
    v.push(w.clone());
    w.name = "NVMe-only, FAT-only ESP (no system volume)".into();
    w.rungs[GLOBAL] = Rung::NONE;
    w.rungs[NVME] = fat(File::Absent, false, InternalBoot);
    w.root = Some((3, Answer::NoVolume, Other::No));
    v.push(w.clone());
    w.name = "NVMe-only FAT ESP holding accounts (read-only login)".into();
    w.rungs[NVME] = fat(U1, false, InternalBoot);
    v.push(w);
    // generated: FAT rungs x root x readers x native
    let gl = [Rung::NONE, NONFAT, fat(U1, true, rm), fat(File::Absent, true, rm), Rung { mount: Answer::Foreign, ..Rung::NONE }];
    let sd = [Rung::NONE, fat(U1, true, rm), fat(U0, true, rm), fat(File::Absent, false, rm)];
    let nv = [Rung::NONE, fat(File::Absent, false, InternalBoot)];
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
                            w.rungs = [*g, s, Rung::NONE, nvr];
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

pub fn run_all(mu: u8, stop_first: bool) -> (Stats, Vec<Violation>) {
    run_some(mu, stop_first, false, DEPTH)
}

pub fn run_some(mu: u8, stop_first: bool, named_only: bool, depth: usize) -> (Stats, Vec<Violation>) {
    let only = std::env::var("SEATCHECK_ONLY").ok();
    let limit: usize = std::env::var("SEATCHECK_WORLDS").ok().and_then(|x| x.parse().ok()).unwrap_or(usize::MAX);
    let ws: Vec<World> = worlds().into_iter().filter(|w| !named_only || !w.name.starts_with("gen")).filter(|w| only.as_ref().map_or(true, |o| w.name.contains(o.as_str()))).take(limit).collect();
    let mut stats = Stats::default();
    let mut bad = Vec::new();
    if stop_first {
        for w in &ws {
            if let Some(v) = check_world(w, mu, depth, &mut stats) {
                bad.push(v);
                break;
            }
        }
        return (stats, bad);
    }
    // every world, on every core (worlds are independent)
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(12);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out: std::sync::Mutex<(Stats, Vec<Violation>)> = std::sync::Mutex::new((Stats::default(), Vec::new()));
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(w) = ws.get(i) else { break };
                let mut st = Stats::default();
                let v = check_world(w, mu, depth, &mut st);
                let mut g = out.lock().unwrap();
                g.0.worlds += st.worlds;
                g.0.states += st.states;
                g.0.transitions += st.transitions;
                g.0.sequences += st.sequences;
                if let Some(v) = v {
                    g.1.push(v);
                }
            });
        }
    });
    out.into_inner().unwrap()
}

fn report(tag: &str, st: &Stats, bad: &[Violation], depth: usize) {
    std::println!("SEATCHECK {}: worlds={} states={} transitions={} sequences={} depth={} dts={:?}", tag, st.worlds, st.states, st.transitions, st.sequences, depth, DTS);
    for b in bad {
        std::println!("VIOLATION world=\"{}\" property={} detail={} sequence={:?}", b.world, b.property, b.detail, b.sequence);
    }
}

/// The quick run (`cargo test`, debug): the named worlds at DEPTH_QUICK.
#[test]
fn enumerate_named_worlds() {
    let (st, bad) = run_some(0, false, true, DEPTH_QUICK);
    report("named", &st, &bad, DEPTH_QUICK);
    assert!(bad.is_empty(), "{} violations", bad.len());
}

/// The whole enumeration (every world, DEPTH): `cargo test --release -p wholefile_core -- --ignored --nocapture`.
#[test]
#[ignore]
fn enumerate_every_world() {
    let (st, bad) = run_all(0, false);
    report("all", &st, &bad, DEPTH);
    assert!(bad.is_empty(), "{} violations", bad.len());
}

pub const MUTATIONS: [&str; 8] = ["", "M1 pace not reset on a settled answer", "M2 NotAsked reader read as Busy", "M3 Desktop at the wall without the seat", "M4 Unreadable latched as terminal", "M5 the Sdhc rung dropped", "M6 the old ladder (first registered rung)", "M7 key fold stops at the first failure"];

/// Every mutation is caught on the named worlds (the shortest sequence is printed).
#[test]
fn every_mutation_is_caught() {
    for mu in 1..=7u8 {
        let d = if cfg!(debug_assertions) { DEPTH_QUICK } else { DEPTH };
        let (st, bad) = run_some(mu, true, true, d);
        let b = bad.first().unwrap_or_else(|| panic!("{} NOT CAUGHT ({} states)", MUTATIONS[mu as usize], st.states));
        std::println!("MUTATION {} -> CAUGHT property={} world=\"{}\" detail={} states_before={} sequence={:?}", MUTATIONS[mu as usize], b.property, b.world, b.detail, st.states, b.sequence);
    }
}
