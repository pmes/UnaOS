// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! READSIDE3 (LEDGER SR10256): THE boot's accounts decision, as ONE pure machine.
//!
//! What a booting machine shows — the login screen, the first-user form, the unlock form of a keyed root, the
//! "accounts cannot be read" screen with a true cause and what to do, or (with no accounts store anywhere, R77's case)
//! the desktop — is decided here and nowhere else. The kernel (`fs::users::seat_feed`) asks the probes this machine
//! asked for, AFRESH each pass, calls [`Seat::step`] with the answers and the clock, and does what [`Out`] says.
//!
//! The order of a pass is the boot's order: the clocks; a published screen is final; the key gate (a keyed root holds
//! the boot at its unlock form); no disk yet; the accounts ask (native seat, else the root decision `presence::settle`,
//! else the FAT store); doubt goes through ONE time-only pace (the busy budget from the first busy answer, then every
//! second); a settled answer resets the pace and publishes.
//!
//! Every clock is an AGE advanced by `now - last` and saturating at the largest wall it is compared to, so the state is
//! finite once `last` is dropped ([`Seat::canon`]): the host model checker in this file's tests enumerates it.

use crate::presence::{is_absent, may_publish_no_store, presence, settle, Accounts, Answer, NoStoreIn, Presence, RootSeen, Settle, SettleIn, Why};

/// The busy budget (the same 2000 ms as `BUSY_BUDGET`).
pub const BUDGET_MS: u64 = crate::BUSY_BUDGET.ms;
/// Once unreadable, ask again every this many ms.
pub const CADENCE_MS: u64 = 1000;
/// The root wall: "no root found" is settled this long after the first pass with a disk (the root pass's 30 s).
pub const ROOT_WALL_MS: u64 = 30_000;
/// Key-probe candidates the feeder may report.
pub const KEY_CANDS: usize = 8;

/// One probe's answer this pass. `NotAsked`: the feeder did not ask (pacing) or could not ask now — never a guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Probe<T> {
    NotAsked,
    Got(T),
}

/// An accounts file (`USERS.DAT`, else `USERS.NEW`), read and parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum File {
    /// No such file.
    Absent,
    /// It parsed: this many rows that are NOT root's (saturating).
    Users(u8),
    /// It is there and did not read: Busy, Failed (an I/O error), Damaged (a refused image, a bad chain, over-long),
    /// Foreign (a FAT this build does not mount).
    Bad(Answer),
    /// It did not read for another reason (an allocation refusal, an odd error word).
    Other,
}

/// What kind of volume a FAT rung is, for the words when it cannot be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RungKind {
    /// A boot medium this boot may or may not write (the global slot, the card).
    Removable,
    /// An internal disk's boot FAT (SATA, NVMe): sacred and read-only (R99).
    InternalBoot,
}

/// One FAT rung of the store ladder. `file` and `writable` are read only when `mount == Read`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rung {
    /// `NoDevice` = not registered.
    pub mount: Answer,
    pub file: File,
    pub writable: bool,
    pub kind: RungKind,
    /// READSIDE4: the volume's identity (the kernel's `store_fp`: FAT serial << 32 | cluster count), read only on Read.
    pub vol: u64,
}

impl Rung {
    /// A rung with no disk.
    pub const NONE: Rung = Rung { mount: Answer::NoDevice, file: File::Absent, writable: false, kind: RungKind::Removable, vol: 0 };
}

/// The rungs, in precedence order.
pub const GLOBAL: usize = 0;
pub const SDHC: usize = 1;
pub const AHCI: usize = 2;
pub const NVME: usize = 3;

/// One key-probe candidate, in the bind's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCand {
    /// No UnaFS volume there.
    Absent,
    Keyed,
    Unkeyed,
    /// It could not be read (busy, a read error).
    Undecided(Answer),
}

/// What the key probe means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyFold {
    /// The root is keyed: candidate `i`.
    Keyed(u8),
    /// No keyed root (the root is unkeyed, or there is none).
    Passed,
    /// Cannot tell.
    Undecided(Answer),
}

/// The fold over the candidates: the first DECIDED candidate decides. Undecided ones before it are skipped and
/// remembered: a Keyed after them is still the unlock form (on doubt, the safe answer); an Unkeyed after them cannot say
/// which is the root. A Keyed after an Unkeyed is never reached (the Unkeyed one is the root).
pub fn key_of(c: &[KeyCand]) -> KeyFold {
    let mut und: Option<Answer> = None;
    for (i, k) in c.iter().enumerate() {
        match *k {
            KeyCand::Absent => {}
            KeyCand::Keyed => return KeyFold::Keyed(i as u8),
            KeyCand::Unkeyed => return und.map_or(KeyFold::Passed, KeyFold::Undecided),
            KeyCand::Undecided(a) => {
                if und.is_none() {
                    und = Some(a);
                }
            }
        }
    }
    und.map_or(KeyFold::Passed, KeyFold::Undecided)
}

/// The native seat (`/system/USERS.DAT`). `leaf` / `writable` are read only when `bound`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Native {
    pub bound: bool,
    pub leaf: File,
    pub writable: bool,
}

impl Native {
    pub const NONE: Native = Native { bound: false, leaf: File::Absent, writable: false };
}

/// READSIDE4: the kernel's root pass, as the feeder reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RootPass {
    /// The root pass has no verdict yet.
    Waiting,
    /// The root pass has its verdict (bound, or settled with none).
    Settled,
    /// This machine has no kernel root pass (aarch64).
    NoRootPass,
}

/// The accounts ask: every field fresh this pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Store {
    /// The last root walk met a busy disk.
    pub walk_busy: bool,
    pub root: RootSeen,
    /// The kernel's root pass.
    pub root_pass: RootPass,
    /// The rung the FOUND root's FAT volume is on (meaningful when `root` is Bound).
    pub root_rung: Option<u8>,
    /// This build can bind a native root (x86 `unafs`, aarch64).
    pub native_capable: bool,
    /// The root grant readers (SATA, NVMe). `NotAsked`: could not be asked this pass.
    pub readers: [Probe<Answer>; 2],
    /// Global, Sdhc, Ahci, Nvme.
    pub rungs: [Rung; 4],
    pub native: Native,
}

/// One pass's inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Pass {
    pub now: u64,
    /// Any registry holds a disk.
    pub disks: bool,
    /// The keyed root was opened with its key (asked every pass while the unlock form is up).
    pub unlocked: bool,
    pub key: Probe<[KeyCand; KEY_CANDS]>,
    pub store: Probe<Store>,
}

/// What the splash says while nothing is published.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Wait {
    Disk,
    SystemDisk,
    Accounts,
}

/// What the machine shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Screen {
    /// Nothing published (the splash).
    Splash(Wait),
    /// The keyed root's unlock form, for key candidate `i`.
    Unlock(u8),
    /// The accounts screen with its cause.
    Unreadable(Why),
    /// The login screen (accounts read, users exist).
    Login,
    /// The first-user form (accounts read, none, a seat that can save).
    FirstUser,
    /// R77: no store anywhere.
    Desktop,
}

impl Screen {
    /// Published for the boot (never taken back).
    pub fn terminal(self) -> bool {
        matches!(self, Screen::Login | Screen::FirstUser | Screen::Desktop)
    }
}

/// Which image the kernel adopts on Login / FirstUser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Adopt {
    None,
    /// The FAT copy on this rung.
    Rung(u8),
    /// `/system/USERS.DAT`.
    Native,
}

/// The probes to ask on the next pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Asks {
    pub key: bool,
    pub store: bool,
}

/// One pass's outputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Out {
    pub screen: Screen,
    /// On the publishing pass only.
    pub adopt: Adopt,
    /// On the publishing pass only: write the adopted FAT rows to the native seat (once).
    pub migrate: bool,
    /// The store may be written (the seat is settled and published).
    pub may_write: bool,
    pub asks: Asks,
}

/// The time-only pace of one deferred read (the `Deferred` rule without the try count).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Pace {
    /// Age of the first busy answer of this episode.
    busy: Option<u64>,
    unreadable: bool,
    /// ms until the next ask once unreadable.
    until: u64,
}

impl Pace {
    pub const FRESH: Pace = Pace { busy: None, unreadable: false, until: 0 };

    fn advance(&mut self, dt: u64) {
        if let Some(b) = self.busy.as_mut() {
            *b = b.saturating_add(dt).min(BUDGET_MS);
        }
        self.until = self.until.saturating_sub(dt);
    }

    /// Is an ask due?
    pub fn due(&self) -> bool {
        !self.unreadable || self.until == 0
    }

    /// No doubt since the last settled answer.
    pub fn fresh(&self) -> bool {
        self.busy.is_none() && !self.unreadable
    }

    /// Record a doubtful answer; `true` = unreadable (say it), `false` = waiting (publish nothing).
    fn doubt(&mut self, busy: bool) -> bool {
        if busy && !self.unreadable {
            let b = *self.busy.get_or_insert(0);
            if b < BUDGET_MS {
                return false;
            }
        }
        self.unreadable = true;
        self.until = CADENCE_MS;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum KeyState {
    Unprobed,
    Undecided(Pace),
    Held(u8),
    Passed,
}

/// The machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Seat {
    last: u64,
    started: bool,
    /// Age since the first pass.
    boot_age: u64,
    /// Age since the first pass with a disk.
    disk_age: Option<u64>,
    key: KeyState,
    acct: Pace,
    screen: Screen,
    done: bool,
    /// The rung read a FAT volume this boot.
    seen: [bool; 4],
    /// Age of each reader's run of NotAsked answers (None: it answered last time).
    unasked: [Option<u64>; 2],
    /// The published seat can be written.
    writable: bool,
}

/// The decision of one accounts ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decision {
    Wait(Wait),
    NoAnswer,
    Doubt { busy: bool, why: Why },
    Publish { screen: Screen, adopt: Adopt, migrate: bool, writable: bool },
}

fn doubt_of(a: Answer, mk: fn(Answer) -> Why) -> Decision {
    Decision::Doubt { busy: matches!(a, Answer::Busy), why: mk(a) }
}

fn file_doubt(f: File) -> Option<Decision> {
    match f {
        File::Bad(a) => Some(doubt_of(a, Why::Store)),
        File::Other => Some(Decision::Doubt { busy: false, why: Why::StoreOther }),
        _ => None,
    }
}

/// What a rung is this pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Absent,
    Gone,
    Doubt(Answer),
    Read { file: File, writable: bool, kind: RungKind },
}

impl Default for Seat {
    fn default() -> Self {
        Self::new()
    }
}

impl Seat {
    pub const fn new() -> Self {
        Seat {
            last: 0,
            started: false,
            boot_age: 0,
            disk_age: None,
            key: KeyState::Unprobed,
            acct: Pace::FRESH,
            screen: Screen::Splash(Wait::Disk),
            done: false,
            seen: [false; 4],
            unasked: [None; 2],
            writable: false,
        }
    }

    /// What the kernel asks on the very first pass: nothing (the machine says what next).
    pub const FIRST_ASKS: Asks = Asks { key: false, store: false };

    /// The state with the clock origin dropped (every clock is an age): equal canons behave equally.
    pub fn canon(&self) -> Seat {
        Seat { last: 0, ..*self }
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    /// The root wall has passed.
    pub fn wall(&self) -> bool {
        match self.disk_age {
            Some(a) => a >= ROOT_WALL_MS,
            None => self.boot_age >= ROOT_WALL_MS,
        }
    }

    /// One pass.
    pub fn step(&mut self, p: &Pass) -> Out {
        self.step_mu(p, 0)
    }

    /// The pass after the post-read writes (the migration, `migrate_r100`, a test chain's `create_user`): the published
    /// screen from the store as it stands now (`users_now` = rows that are not root's).
    pub fn after_writes(&mut self, users_now: u32) -> Screen {
        if self.done {
            self.screen = match self.screen {
                Screen::FirstUser if users_now > 0 => Screen::Login,
                Screen::Login if users_now == 0 && self.writable => Screen::FirstUser,
                Screen::Login if users_now == 0 => {
                    self.done = false; // a seat that cannot save holds no first user: the accounts screen, asked again
                    Screen::Unreadable(Why::StoreReadOnly)
                }
                s => s,
            };
        }
        self.screen
    }

    fn advance(&mut self, now: u64) {
        let dt = if self.started { now.saturating_sub(self.last) } else { 0 };
        self.started = true;
        self.last = now;
        self.boot_age = self.boot_age.saturating_add(dt).min(ROOT_WALL_MS);
        if let Some(a) = self.disk_age.as_mut() {
            *a = a.saturating_add(dt).min(ROOT_WALL_MS);
        }
        self.acct.advance(dt);
        if let KeyState::Undecided(ref mut p) = self.key {
            p.advance(dt);
        }
        for u in self.unasked.iter_mut().flatten() {
            *u = u.saturating_add(dt).min(BUDGET_MS);
        }
    }

    fn out(&self, asks: Asks) -> Out {
        Out { screen: self.screen, adopt: Adopt::None, migrate: false, may_write: self.done && matches!(self.screen, Screen::Login | Screen::FirstUser), asks }
    }

    fn key_due(&self) -> bool {
        match self.key {
            KeyState::Unprobed => true,
            KeyState::Undecided(p) => p.due(),
            KeyState::Held(_) | KeyState::Passed => false,
        }
    }

    pub(crate) fn step_mu(&mut self, p: &Pass, mu: u8) -> Out {
        self.advance(p.now);
        if p.disks && self.disk_age.is_none() {
            self.disk_age = Some(0);
        }
        if self.done {
            return self.out(Asks { key: false, store: false });
        }
        // no disk yet: the splash, until the wall (then the store is asked and reads all-absent)
        if !p.disks && !self.wall() {
            self.screen = Screen::Splash(Wait::Disk);
            return self.out(Asks { key: false, store: false });
        }
        // the key gate
        match self.key {
            KeyState::Held(i) => {
                if !p.unlocked {
                    self.screen = Screen::Unlock(i);
                    return self.out(Asks { key: false, store: false });
                }
                self.key = KeyState::Passed;
            }
            KeyState::Passed => {}
            KeyState::Unprobed | KeyState::Undecided(_) => match p.key {
                Probe::NotAsked => {
                    if self.key == KeyState::Unprobed {
                        return self.out(Asks { key: true, store: false });
                    }
                }
                Probe::Got(c) => {
                    let fold = if mu == 7 { key_of_first_failure(&c) } else { key_of(&c) };
                    match fold {
                        KeyFold::Keyed(i) => {
                            self.key = KeyState::Held(i);
                            self.screen = Screen::Unlock(i);
                            return self.out(Asks { key: false, store: false });
                        }
                        KeyFold::Passed => self.key = KeyState::Passed,
                        KeyFold::Undecided(a) => {
                            let mut pace = match self.key {
                                KeyState::Undecided(p) => p,
                                _ => Pace::FRESH,
                            };
                            let past = pace.doubt(a == Answer::Busy);
                            self.key = KeyState::Undecided(pace);
                            if !past {
                                self.screen = Screen::Splash(Wait::SystemDisk);
                                return self.out(Asks { key: true, store: false });
                            }
                        }
                    }
                }
            },
        }
        let asks = |s: &Seat| Asks { key: s.key_due(), store: s.acct.due() };
        let s = match p.store {
            Probe::NotAsked => return self.out(asks(self)),
            Probe::Got(s) => s,
        };
        match self.decide(&s, mu) {
            Decision::Wait(w) => self.screen = Screen::Splash(w),
            Decision::NoAnswer => {}
            Decision::Doubt { busy, why } => {
                if self.acct.doubt(busy) {
                    self.screen = Screen::Unreadable(why);
                    if mu == 4 {
                        self.done = true; // M4: a screen latched on a transient answer
                    }
                } else {
                    self.screen = Screen::Splash(Wait::Accounts);
                }
            }
            Decision::Publish { screen, adopt, migrate, writable } => {
                if mu != 1 {
                    self.acct = Pace::FRESH; // the waited state always clears on a settled answer (M1 removes this)
                }
                if screen == Screen::Desktop && mu != 3 {
                    let accounts = if self.acct.fresh() { Accounts::Unasked } else if self.acct.unreadable { Accounts::Unreadable } else { Accounts::Waiting };
                    let ok = may_publish_no_store(NoStoreIn { fat_store: Answer::NoVolume, accounts, settle: Settle::Settled { native: false }, native_bound: s.native.bound });
                    if !ok {
                        self.screen = Screen::Splash(Wait::Accounts);
                        return self.out(asks(self));
                    }
                }
                self.done = true;
                self.screen = screen;
                self.writable = writable;
                return Out { screen, adopt, migrate, may_write: screen != Screen::Desktop, asks: Asks { key: false, store: false } };
            }
        }
        self.out(asks(self))
    }

    fn view(&mut self, i: usize, r: &Rung) -> View {
        match presence(r.mount) {
            Presence::Present => {
                self.seen[i] = true;
                View::Read { file: r.file, writable: r.writable, kind: r.kind }
            }
            Presence::Absent => {
                if self.seen[i] {
                    View::Gone
                } else {
                    View::Absent
                }
            }
            Presence::Doubt { .. } | Presence::Foreign => View::Doubt(r.mount),
        }
    }

    /// The chosen FAT store (rung `i`, read).
    fn chosen(i: usize, file: File, writable: bool, kind: RungKind) -> Decision {
        match file {
            File::Users(n) if n > 0 => Decision::Publish { screen: Screen::Login, adopt: Adopt::Rung(i as u8), migrate: false, writable },
            File::Users(_) | File::Absent => {
                if writable {
                    Decision::Publish { screen: Screen::FirstUser, adopt: Adopt::Rung(i as u8), migrate: false, writable: true }
                } else {
                    Decision::Doubt { busy: false, why: if kind == RungKind::InternalBoot { Why::NoSystemVolume } else { Why::StoreReadOnly } }
                }
            }
            f => file_doubt(f).unwrap_or(Decision::Doubt { busy: false, why: Why::StoreOther }),
        }
    }

    fn decide(&mut self, s: &Store, mu: u8) -> Decision {
        let wall = self.wall();
        // "no root found" is settled by the KERNEL's root pass only (its 30 s from its own first call; a machine with no
        // root pass answers true). The machine's own wall is NOT a second verdict: on the QEMU login lane it fell 0.7 s
        // before the root bound on a late USB stick and the first-user form opened on the card (run L1, readside3-runs).
        let pass_verdict = s.root_pass != RootPass::Waiting; // READSIDE4 commit A: NoRootPass reads as Settled, as today
        // M3: the Desktop at the wall on the FAT rungs alone, the seat not consulted
        if mu == 3 && wall && s.rungs.iter().all(|r| is_absent(r.mount)) {
            return Decision::Publish { screen: Screen::Desktop, adopt: Adopt::None, migrate: false, writable: false };
        }
        // the native seat
        if s.native.bound {
            let migrate_from = match (s.native.leaf, s.root_rung) {
                (File::Absent, Some(i)) if (i as usize) < 4 => Some(i as usize),
                _ => None,
            };
            match s.native.leaf {
                File::Users(n) if n > 0 => return Decision::Publish { screen: Screen::Login, adopt: Adopt::Native, migrate: false, writable: s.native.writable },
                File::Absent | File::Users(_) => {}
                f => return file_doubt(f).unwrap(),
            }
            if let Some(i) = migrate_from {
                match self.view(i, &s.rungs[i]) {
                    View::Read { file: File::Users(n), .. } if n > 0 => {
                        return Decision::Publish { screen: Screen::Login, adopt: Adopt::Rung(i as u8), migrate: s.native.writable, writable: s.native.writable };
                    }
                    View::Read { file, .. } => {
                        if let Some(d) = file_doubt(file) {
                            return d;
                        }
                    }
                    View::Doubt(a) => return doubt_of(a, Why::Store),
                    View::Gone => return Decision::Doubt { busy: true, why: Why::StoreGone },
                    View::Absent => {}
                }
            }
            return if s.native.writable {
                Decision::Publish { screen: Screen::FirstUser, adopt: Adopt::Native, migrate: false, writable: true }
            } else {
                Decision::Doubt { busy: false, why: Why::NativeReadOnly }
            };
        }
        // the root decision
        let found = matches!(s.root, RootSeen::Bound { .. });
        if s.native_capable {
            let mut readers = [Answer::NoDevice; 2];
            for i in 0..2 {
                match s.readers[i] {
                    Probe::Got(a) => {
                        self.unasked[i] = None;
                        readers[i] = a;
                    }
                    Probe::NotAsked if mu == 2 => readers[i] = Answer::Busy, // M2: not-asked read as busy
                    Probe::NotAsked => {
                        let age = *self.unasked[i].get_or_insert(0);
                        if age < BUDGET_MS {
                            return Decision::NoAnswer;
                        }
                        return Decision::Doubt { busy: false, why: Why::Unasked };
                    }
                }
            }
            match settle(SettleIn { walk_busy: s.walk_busy, root: s.root, pass_verdict, readers: &readers }) {
                Settle::Wait => return Decision::Wait(Wait::SystemDisk),
                Settle::Doubt { busy, why } => return Decision::Doubt { busy, why },
                Settle::Settled { native: true } => return Decision::Doubt { busy: true, why: Why::Binding },
                Settle::Settled { native: false } => {}
            }
        } else if !found && !pass_verdict {
            return Decision::Wait(Wait::SystemDisk);
        }
        // the FAT store
        if mu == 6 {
            // M6: the old ladder — the first REGISTERED rung, whatever it holds
            for (i, r) in s.rungs.iter().enumerate() {
                if r.mount != Answer::NoDevice {
                    return match self.view(i, r) {
                        View::Read { file, writable, kind } => Self::chosen(i, file, writable, kind),
                        View::Doubt(a) => doubt_of(a, Why::Store),
                        View::Absent | View::Gone => Decision::Publish { screen: Screen::Desktop, adopt: Adopt::None, migrate: false, writable: false },
                    };
                }
            }
            return Decision::Publish { screen: Screen::Desktop, adopt: Adopt::None, migrate: false, writable: false };
        }
        if found {
            if let Some(i) = s.root_rung.map(|i| i as usize).filter(|i| *i < 4) {
                return match self.view(i, &s.rungs[i]) {
                    View::Read { file, writable, kind } => Self::chosen(i, file, writable, kind),
                    View::Doubt(a) => doubt_of(a, Why::Store),
                    View::Gone | View::Absent => Decision::Doubt { busy: true, why: Why::StoreGone },
                };
            }
        }
        // no root found (settled by the wall or the root pass), or a root on no rung: the fold over every rung
        let mut reads: [Option<(usize, File, bool, RungKind)>; 4] = [None; 4];
        for i in 0..4 {
            if mu == 5 && i == SDHC {
                continue; // M5: one rung dropped
            }
            match self.view(i, &s.rungs[i]) {
                View::Absent => {}
                View::Gone => return Decision::Doubt { busy: true, why: Why::StoreGone },
                View::Doubt(a) => return doubt_of(a, Why::Store),
                View::Read { file, writable, kind } => {
                    if let Some(d) = file_doubt(file) {
                        return d;
                    }
                    reads[i] = Some((i, file, writable, kind));
                }
            }
        }
        let pick = reads.iter().flatten().find(|r| matches!(r.1, File::Users(n) if n > 0))
            .or_else(|| reads.iter().flatten().find(|r| matches!(r.1, File::Users(_))))
            .or_else(|| reads.iter().flatten().find(|r| r.2))
            .or_else(|| reads.iter().flatten().next());
        match pick {
            Some(&(i, file, writable, kind)) => Self::chosen(i, file, writable, kind),
            None => Decision::Publish { screen: Screen::Desktop, adopt: Adopt::None, migrate: false, writable: false },
        }
    }
}

/// M7 only: the fold the review's finding 5 named (the first candidate that fails decides).
fn key_of_first_failure(c: &[KeyCand]) -> KeyFold {
    for (i, k) in c.iter().enumerate() {
        match *k {
            KeyCand::Absent => {}
            KeyCand::Keyed => return KeyFold::Keyed(i as u8),
            KeyCand::Unkeyed => return KeyFold::Passed,
            KeyCand::Undecided(a) => return KeyFold::Undecided(a),
        }
    }
    KeyFold::Passed
}

/// The screen's text for a cause: a title, the cause (two lines), what to do (two lines), and whether UnaOS keeps
/// trying by itself (only then does the screen say it continues by itself).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Text {
    pub title: &'static str,
    pub cause: (&'static str, &'static str),
    pub action: (&'static str, &'static str),
    pub keeps_trying: bool,
}

/// Does UnaOS keep asking for this cause with any chance that it ends by itself this boot?
pub fn lasting(w: Why) -> bool {
    match w {
        Why::Busy | Why::Searching | Why::Binding | Why::Unasked | Why::StoreGone | Why::SystemGone => false,
        Why::Candidate(a) => !matches!(a, Answer::Busy | Answer::NotStarted),
        Why::SystemDisk(a) | Why::Reader(a) | Why::OtherVolume(a) | Why::Store(a) => a != Answer::Busy,
        _ => true,
    }
}

/// THE table of what the accounts screen says.
pub fn screen_text(w: Why) -> Text {
    let cause = crate::presence::words(w);
    let keeps_trying = !lasting(w);
    let title = match w {
        Why::StoreReadOnly | Why::NoSystemVolume | Why::NativeReadOnly => "Accounts cannot be saved",
        _ => "Accounts cannot be read",
    };
    let action = match w {
        Why::StoreReadOnly => ("Start UnaOS from a disk it can", "write to."),
        Why::TwoStores => ("Shut Down, remove the disk you did not", "start from, and start again."),
        Why::Candidate(_) => ("UnaOS asks again every second. If", "it stays, Shut Down and check the disk."),
        Why::NoSystemVolume => ("Install UnaOS on this disk again, or", "start from the UnaOS stick."),
        Why::NativeReadOnly => ("Start a newer UnaOS to create the", "first user."),
        Why::NotOpened => ("Start UnaOS from the internal disk,", "or use a newer UnaOS."),
        Why::TwoVolumes => ("Remove the disk you did not start", "from, then start again."),
        Why::SystemDisk(Answer::Foreign) | Why::Reader(Answer::Foreign) | Why::Store(Answer::Foreign) => ("Start UnaOS from that disk, or use a", "newer UnaOS."),
        Why::SystemDisk(Answer::Keyed) | Why::Reader(Answer::Keyed) => ("Start again; the unlock form opens", "when the disk can be read."),
        Why::OtherVolume(_) => ("Remove the other disk, then start", "again."),
        Why::SystemDisk(Answer::Damaged) | Why::Reader(Answer::Damaged) | Why::Store(Answer::Damaged) => ("Start from the UnaOS stick to repair", "or reinstall."),
        Why::SystemDisk(Answer::NotStarted) | Why::Reader(Answer::NotStarted) | Why::Store(Answer::NotStarted) => ("Check the disk's connection, then", "start again."),
        Why::SystemDisk(Answer::Failed) | Why::Reader(Answer::Failed) | Why::Store(Answer::Failed) | Why::StoreOther => ("UnaOS asks again every second. If", "it stays, start from the UnaOS stick."),
        _ if lasting(w) => ("UnaOS asks again every second. If", "it stays, start from the UnaOS stick."),
        _ => ("", ""),
    };
    Text { title, cause, action, keeps_trying }
}

#[cfg(test)]
#[path = "seat_check.rs"]
mod check;

#[path = "seat_trace.rs"]
pub mod trace;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presence::ANSWERS;

    fn all_whys() -> alloc::vec::Vec<Why> {
        let mut v = alloc::vec![Why::Busy, Why::Searching, Why::NotOpened, Why::TwoVolumes, Why::Binding, Why::StoreReadOnly, Why::Unasked, Why::StoreGone, Why::StoreOther, Why::NoSystemVolume, Why::NativeReadOnly, Why::SystemGone, Why::TwoStores];
        for a in ANSWERS {
            v.extend([Why::SystemDisk(a), Why::Reader(a), Why::OtherVolume(a), Why::Store(a)]);
        }
        v
    }

    /// T3: a lasting cause says what to do; a transient one says UnaOS keeps trying; every line fits the card.
    #[test]
    fn every_screen_text_has_an_action_or_keeps_trying() {
        for w in all_whys() {
            let t = screen_text(w);
            for l in [t.title, t.cause.0, t.cause.1, t.action.0, t.action.1] {
                assert!(l.len() <= 42, "{:?}: {:?} too wide", w, l);
            }
            if lasting(w) {
                // a cause that cannot be an answer this pass (Read / NoDevice / NoVolume inside a doubt) is never shown
                let shown = !matches!(w, Why::SystemDisk(Answer::Read | Answer::NoDevice | Answer::NoVolume) | Why::Reader(Answer::Read | Answer::NoDevice | Answer::NoVolume) | Why::OtherVolume(Answer::NoDevice | Answer::NoVolume) | Why::Store(Answer::Read | Answer::NoDevice | Answer::NoVolume) | Why::OtherVolume(Answer::Read));
                assert!(!shown || !t.action.0.is_empty(), "{:?} is lasting and gives no action", w);
                assert!(!t.keeps_trying);
            } else {
                assert!(t.keeps_trying, "{:?}", w);
            }
        }
        // the screens review3 named: an action now
        assert_eq!(screen_text(Why::NotOpened).action.0, "Start UnaOS from the internal disk,");
        assert!(screen_text(Why::SystemDisk(Answer::Foreign)).action.1.contains("newer UnaOS"));
        assert_eq!(screen_text(Why::NoSystemVolume).title, "Accounts cannot be saved");
    }

    #[test]
    fn the_key_fold() {
        use KeyCand::*;
        assert_eq!(key_of(&[Absent, Absent]), KeyFold::Passed);
        assert_eq!(key_of(&[Unkeyed, Keyed]), KeyFold::Passed); // the unkeyed one is the root
        assert_eq!(key_of(&[Undecided(Answer::Failed), Keyed]), KeyFold::Keyed(1)); // finding 5
        assert_eq!(key_of(&[Undecided(Answer::Failed), Unkeyed]), KeyFold::Undecided(Answer::Failed));
        assert_eq!(key_of(&[Absent, Keyed]), KeyFold::Keyed(1));
    }

    fn published(screen: Screen, writable: bool) -> Seat {
        let mut s = Seat::new();
        s.done = true;
        s.screen = screen;
        s.writable = writable;
        s
    }

    #[test]
    fn the_pass_after_the_writes() {
        // loginst: Users(0) -> FirstUser -> the chain creates una -> the login screen
        assert_eq!(published(Screen::FirstUser, true).after_writes(1), Screen::Login);
        // an R77 card (root's row only): Users(0) -> FirstUser; migrate_r100 leaves 0 users -> still the form
        assert_eq!(published(Screen::FirstUser, true).after_writes(0), Screen::FirstUser);
        // the migration: Login stays Login
        assert_eq!(published(Screen::Login, true).after_writes(2), Screen::Login);
        // S2's writable term: a Login whose users vanished opens the form only on a seat that saves
        assert_eq!(published(Screen::Login, true).after_writes(0), Screen::FirstUser);
        let mut ro = published(Screen::Login, false);
        assert_eq!(ro.after_writes(0), Screen::Unreadable(Why::StoreReadOnly));
        assert!(!ro.done);
        // nothing published: nothing changes
        assert_eq!(Seat::new().after_writes(3), Screen::Splash(Wait::Disk));
    }
}
