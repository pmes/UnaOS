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
//!
//! READSIDE4 (round 4): the publishing pass names the store's VOLUME ([`Out::pin`]) and [`save_target`] is THE write
//! gate for it (nothing pinned = nothing written; a native seat bound = never a FAT volume, R99); a key candidate in
//! doubt holds the boot (never falls through); a rung that answered a read error or damage, or read a FAT volume, and
//! now answers no volume is `StoreGone` on every path; the found root's native volume that answered and now answers no
//! volume is `SystemGone`; two stores with no root are doubt; aarch64 (no kernel root pass) settles "no root found" by
//! this machine's own wall; the person's Retry is [`Seat::retry`].

use crate::presence::{is_absent, presence, settle, Answer, Presence, RootSeen, Settle, SettleIn, Why};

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
    /// SEATDISKS (SR10460): a UnaFS volume that is not this boot's: its `/system/USERS.DAT` is read, never written.
    Volume,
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

/// The disks one boot may be asked: the ladder's four, then the feeder's further fixed disks (SEATDISKS, SR10460: every other
/// SATA disk, every UnaFS volume nothing bound, a root on no ladder rung). The model checker needs only a few.
pub const RUNGS: usize = if cfg!(test) { 8 } else { 16 };
/// SEATDISKS (SR10460): a disk other than the root that has answered nothing but errors this many times, a second apart, no
/// longer holds the first setup.
pub const OTHER_TRIES: u8 = 12;

/// SEATDISKS (SR10460): THE rule for which disks the accounts question asks: the root's, and every disk that cannot be taken
/// out. A removable disk that is not the root is never asked: a stick someone prepared must not become this machine's accounts.
pub fn asked(removable: bool, is_root: bool) -> bool {
    is_root || !removable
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
/// READSIDE4: only Busy, NotStarted and Failed hold (`key_holds`); a Damaged or Foreign candidate cannot be unlocked this
/// boot and is skipped like Absent (the root rules decide that disk through the store's probe).
pub fn key_of(c: &[KeyCand]) -> KeyFold {
    let mut und: Option<Answer> = None;
    for (i, k) in c.iter().enumerate() {
        match *k {
            KeyCand::Absent => {}
            KeyCand::Undecided(a) if !key_holds(a) => {}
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

/// READSIDE4: a key candidate's answer that holds the boot (asking again may end it, or it is a read error).
pub fn key_holds(a: Answer) -> bool {
    matches!(a, Answer::Busy | Answer::NotStarted | Answer::Failed)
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
    /// Global, Sdhc, Ahci, Nvme, then the further fixed disks.
    pub rungs: [Rung; RUNGS],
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
    /// On the publishing pass only: the store's volume every later save must find ([`save_target`]).
    pub pin: Pin,
    /// SEATDISKS (SR10460), on the publishing pass only: the disks (bit = rung) that could not be read; accounts on them are not
    /// used, and the person is told so.
    pub unread: u16,
    pub asks: Asks,
}

/// READSIDE4: the volume the published store lives on. `Fat` carries the volume identity read by the SAME mount that
/// read the adopted image (the kernel's `rung_probe`); `Native` whenever a native seat is bound (R99: a FAT volume is
/// never written then, whatever copy's rows were adopted).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pin {
    None,
    Fat { rung: u8, vol: u64 },
    Native,
}

/// Where a save may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveTo {
    Fat(u8, u64),
    Native,
    Refused,
}

/// THE write gate for the store's volume: a FAT save goes only to the pinned rung and only while that rung's volume NOW
/// (`now[rung]`, the identity of the volume mounted there, `None` = no FAT volume) is the pinned one; nothing pinned
/// refuses; a native pin writes the native leaf only when that volume is writable here.
pub fn save_target(pin: Pin, native_writable: bool, now: [Option<u64>; RUNGS]) -> SaveTo {
    match pin {
        Pin::None => SaveTo::Refused,
        Pin::Native => {
            if native_writable {
                SaveTo::Native
            } else {
                SaveTo::Refused
            }
        }
        Pin::Fat { rung, vol } => {
            if (rung as usize) < RUNGS && now[rung as usize] == Some(vol) {
                SaveTo::Fat(rung, vol)
            } else {
                SaveTo::Refused
            }
        }
    }
}

/// READSIDE4 (Peter's ruling 2026-12-14, R-id pending: "keep retry and shut down, add restart"): the accounts screen's
/// controls, exactly these three, in this order. Nothing creates, skips or bypasses accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Control {
    Retry,
    Restart,
    ShutDown,
}

/// The accounts screen's controls, in screen order.
pub const CONTROLS: [Control; 3] = [Control::Retry, Control::Restart, Control::ShutDown];

/// What pressing a control asks of the kernel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Act {
    /// Retry: the next pass asks these probes now.
    Ask(Asks),
    /// Retry on a published screen: nothing changes (the screen is the boot's).
    Unchanged,
    /// The kernel's ordinary reboot road (`power::reboot`).
    Restart,
    /// The kernel's ordinary power-off road (`power::shutdown`).
    ShutDown,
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
    /// READSIDE4: the last fold saw no candidate that decides (all Absent, or skipped): not latched, asked again with
    /// every store ask (a root that appears later, keyed, still gets its unlock form).
    Absent,
    Undecided(Pace),
    Held(u8),
    /// A candidate answered Unkeyed, or the keyed root was unlocked: latched.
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
    /// The rung read a FAT volume this boot (recorded at the top of every store ask).
    seen: [bool; RUNGS],
    /// READSIDE4: the rung answered a read error or damage (Failed, Damaged) this boot.
    doubted: [bool; RUNGS],
    /// SEATDISKS (SR10460): the rung's accounts file was read (or read as absent) once this boot: such a disk is never given up.
    good: [bool; RUNGS],
    /// Failed asks in a row (saturating at [`OTHER_TRIES`]), and ms until the next failure counts.
    fails: [(u8, u16); RUNGS],
    /// READSIDE4: the found root's native probe answered Read or Keyed this boot, or the keyed root was unlocked.
    root_native_seen: bool,
    /// READSIDE5 (round 5, item 2): a native-capable store ask settled not-native once after the key fold latched an
    /// unkeyed candidate; the FAT copy publishes only on a later ask that agrees.
    flip_asked: bool,
    /// READSIDE6 (round 6, decision 3): ms until the agreeing re-ask of the first-ask flip is due — one paced interval
    /// (`CADENCE_MS`), so a burst of transients a few ms long cannot be both asks.
    flip_hold: u64,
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
    Publish { screen: Screen, adopt: Adopt, migrate: bool, writable: bool, pin: Pin, unread: u16 },
}

impl Decision {
    /// The same publish, naming the disks that could not be read.
    fn unread(self, bits: u16) -> Decision {
        match self {
            Decision::Publish { screen, adopt, migrate, writable, pin, .. } => Decision::Publish { screen, adopt, migrate, writable, pin, unread: bits },
            d => d,
        }
    }
}

/// SEATDISKS (SR10460): what the disks other than the root's say.
struct Others {
    holder: Option<usize>,
    unread: u16,
}

const DESKTOP: Decision = Decision::Publish { screen: Screen::Desktop, adopt: Adopt::None, migrate: false, writable: false, pin: Pin::None, unread: 0 };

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
            seen: [false; RUNGS],
            doubted: [false; RUNGS],
            good: [false; RUNGS],
            fails: [(0, 0); RUNGS],
            root_native_seen: false,
            flip_asked: false,
            flip_hold: 0,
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
                // READSIDE4 D5: a seat that cannot save holds no first user: the accounts screen, and `done` stays (nothing
                // changes the seat this boot; the kernel opens the screen with its three controls)
                Screen::Login if users_now == 0 => Screen::Unreadable(Why::StoreReadOnly),
                s => s,
            };
        }
        self.screen
    }

    /// READSIDE4: the person's Retry on the accounts screen: every paced ask is due now. Returns the asks of the next
    /// pass (the kernel stores them). A published machine is not changed (the kernel answers "unchanged").
    /// READSIDE6 (round 6, the seat's decision 1): Retry resets the store's PACE only. The read errors and damage seen
    /// this boot (`doubted`) stay, so a rung that failed and then answers no volume stays Gone (StoreGone) for the boot:
    /// one press plus one bad read never skips a store that holds accounts. Restart and Shut Down are the escape
    /// (SECURITY residual (d)). M16 is the round-5 Retry that forgot `doubted` (D2 red by SAFETY).
    pub fn retry(&mut self) -> Asks {
        self.retry_mu(0)
    }

    pub(crate) fn retry_mu(&mut self, mu: u8) -> Asks {
        if self.done {
            return Asks { key: false, store: false };
        }
        if mu == 16 {
            self.doubted = [false; RUNGS]; // M16: the round-5 Retry, which forgave a bad read
        }
        self.acct = Pace::FRESH;
        if let KeyState::Undecided(ref mut p) = self.key {
            p.until = 0;
            return Asks { key: true, store: false };
        }
        Asks { key: self.key_due(), store: self.flip_hold == 0 } // READSIDE7: the flip's held re-ask stays held
    }

    /// The controls the screen offers: the three on the accounts screen, none on any other screen.
    pub fn controls(&self) -> &'static [Control] {
        if matches!(self.screen, Screen::Unreadable(_)) {
            &CONTROLS
        } else {
            &[]
        }
    }

    /// The person pressed `c`. Restart and Shut Down change nothing here (the boot ends on the kernel's own road); Retry
    /// makes the paced asks due now ([`Seat::retry`]), or is `Unchanged` on a published screen.
    pub fn press(&mut self, c: Control) -> Act {
        self.press_mu(c, 0)
    }

    pub(crate) fn press_mu(&mut self, c: Control, mu: u8) -> Act {
        match c {
            Control::Retry if self.done => Act::Unchanged,
            // READSIDE7 (review7 condition 1): Retry acts only on the accounts screen the MACHINE shows. The kernel keeps
            // the screen up while the machine asks again (Splash, "Asking again…"); a press there changes nothing (M17:
            // it would restart the pace and skip the flip's held re-ask).
            Control::Retry if !matches!(self.screen, Screen::Unreadable(_)) && mu != 17 => Act::Unchanged,
            Control::Retry => Act::Ask(self.retry_mu(mu)),
            Control::Restart => Act::Restart,
            Control::ShutDown => Act::ShutDown,
        }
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
        self.flip_hold = self.flip_hold.saturating_sub(dt);
        if let KeyState::Undecided(ref mut p) = self.key {
            p.advance(dt);
        }
        for f in self.fails.iter_mut() {
            f.1 = (f.1 as u64).saturating_sub(dt) as u16;
        }
        for u in self.unasked.iter_mut().flatten() {
            *u = u.saturating_add(dt).min(BUDGET_MS);
        }
    }

    fn out(&self, asks: Asks) -> Out {
        Out { screen: self.screen, adopt: Adopt::None, migrate: false, pin: Pin::None, unread: 0, asks }
    }

    /// READSIDE4: the history, from EVERY store answer the feeder brings (before any early return of the pass: no disk,
    /// the key gate, the seat, `settle`, a reader not asked).
    fn history(&mut self, s: &Store) {
        for (i, r) in s.rungs.iter().enumerate() {
            match r.mount {
                Answer::Read => self.seen[i] = true,
                Answer::Failed | Answer::Damaged => self.doubted[i] = true,
                _ => {}
            }
            let clean = r.mount == Answer::Read && matches!(r.file, File::Absent | File::Users(_));
            let gone = is_absent(r.mount) && (self.seen[i] || self.doubted[i]);
            if clean || (is_absent(r.mount) && !gone) {
                self.good[i] |= clean;
                self.fails[i] = (0, 0);
            } else if r.mount != Answer::Busy && !(r.mount == Answer::Read && r.file == File::Bad(Answer::Busy)) && self.fails[i].1 == 0 {
                // a burst of asks (a Retry, the busy budget) is one try
                self.fails[i] = ((self.fails[i].0 + 1).min(OTHER_TRIES), CADENCE_MS as u16);
            }
        }
        if matches!(s.root, RootSeen::Bound { probe: Answer::Read | Answer::Keyed, .. }) {
            self.root_native_seen = true;
        }
    }

    fn key_due(&self) -> bool {
        match self.key {
            KeyState::Unprobed | KeyState::Absent => true,
            KeyState::Undecided(p) => p.due(),
            KeyState::Held(_) | KeyState::Passed => false,
        }
    }

    pub(crate) fn step_mu(&mut self, p: &Pass, mu: u8) -> Out {
        self.advance(p.now);
        if let Probe::Got(s) = p.store {
            self.history(&s);
        }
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
                self.root_native_seen = true; // READSIDE4: the person opened a native root: it exists
            }
            KeyState::Passed => {}
            KeyState::Unprobed | KeyState::Absent | KeyState::Undecided(_) => match p.key {
                Probe::NotAsked => match self.key {
                    KeyState::Unprobed => return self.out(Asks { key: true, store: false }),
                    // READSIDE4 D3: key doubt never falls through, asked or not this pass (M13: today's fall-through)
                    KeyState::Undecided(pace) if mu != 13 => return self.out(Asks { key: pace.due(), store: false }),
                    _ => {}
                },
                Probe::Got(c) => {
                    let fold = if mu == 7 { key_of_first_failure(&c) } else { key_of(&c) };
                    match fold {
                        KeyFold::Keyed(i) => {
                            self.key = KeyState::Held(i);
                            self.screen = Screen::Unlock(i);
                            return self.out(Asks { key: false, store: false });
                        }
                        KeyFold::Passed => {
                            // latched only on an Unkeyed candidate; an all-Absent fold is asked again
                            self.key = if c.contains(&KeyCand::Unkeyed) { KeyState::Passed } else { KeyState::Absent };
                            if matches!(self.screen, Screen::Unreadable(Why::Candidate(_))) {
                                self.screen = Screen::Splash(Wait::SystemDisk); // the hold's cause is no longer true
                            }
                        }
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
                            if mu != 13 {
                                self.screen = Screen::Unreadable(Why::Candidate(a));
                                return self.out(Asks { key: pace.due(), store: false });
                            }
                        }
                    }
                }
            },
        }
        let asks = |s: &Seat| Asks { key: s.key_due(), store: s.acct.due() && s.flip_hold == 0 };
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
            Decision::Publish { screen, adopt, migrate, writable, pin, unread } => {
                // READSIDE4: the pace is not reset here any more — after a publish it is never read again (`done`); the
                // reset was load-bearing only for the no-store guard that is gone (M1 retired with it)
                // READSIDE4 D2: no separate no-store guard — a rung that answered and now answers absent is `View::Gone`
                // (doubt) on every path, so the fold's Desktop is reached only with every rung absent and none answered
                self.done = true;
                self.screen = screen;
                self.writable = writable;
                return Out { screen, adopt, migrate, pin, unread, asks: Asks { key: false, store: false } };
            }
        }
        self.out(asks(self))
    }

    /// What a rung is this pass. A rung that READ a FAT volume (`seen`, M9 removes the arm) or answered a read error or
    /// damage (`doubted`, M8 removes the arm) this boot and now answers no volume is Gone.
    fn view(&self, i: usize, r: &Rung, mu: u8) -> View {
        match presence(r.mount) {
            Presence::Present => View::Read { file: r.file, writable: r.writable, kind: r.kind },
            Presence::Absent => {
                if (self.seen[i] && mu != 9) || (self.doubted[i] && mu != 8) {
                    View::Gone
                } else {
                    View::Absent
                }
            }
            Presence::Doubt { .. } | Presence::Foreign => View::Doubt(r.mount),
        }
    }

    /// A doubtful rung's decision (M12: a busy rung said as StoreGone).
    fn rung_doubt(a: Answer, mu: u8) -> Decision {
        if mu == 12 && a == Answer::Busy {
            return Decision::Doubt { busy: true, why: Why::StoreGone };
        }
        doubt_of(a, Why::Store)
    }

    /// The chosen FAT store (rung `i`, read): its volume is the pin.
    fn chosen(i: usize, r: &Rung) -> Decision {
        let pin = if r.kind == RungKind::Volume { Pin::None } else { Pin::Fat { rung: i as u8, vol: r.vol } };
        match r.file {
            File::Users(n) if n > 0 => Decision::Publish { screen: Screen::Login, adopt: Adopt::Rung(i as u8), migrate: false, writable: r.writable, pin, unread: 0 },
            File::Users(_) | File::Absent => {
                if r.writable {
                    Decision::Publish { screen: Screen::FirstUser, adopt: Adopt::Rung(i as u8), migrate: false, writable: true, pin, unread: 0 }
                } else {
                    Decision::Doubt { busy: false, why: if r.kind == RungKind::InternalBoot { Why::NoSystemVolume } else { Why::StoreReadOnly } }
                }
            }
            f => file_doubt(f).unwrap_or(Decision::Doubt { busy: false, why: Why::StoreOther }),
        }
    }

    /// READSIDE4: the found root's native volume answered earlier this boot and its probe now answers no volume, the seat
    /// unbound (the caller is past the native seat): never the FAT copy.
    fn system_gone(&self, s: &Store) -> bool {
        self.root_native_seen && matches!(s.root, RootSeen::Bound { probe, .. } if is_absent(probe))
    }

    /// SEATDISKS (SR10460): this disk has answered nothing but errors for [`OTHER_TRIES`] asks and answers one now. A disk whose
    /// accounts file was read once this boot is never given up, nor one that is only busy.
    fn given_up(&self, i: usize, r: &Rung, mu: u8) -> bool {
        let busy = r.mount == Answer::Busy || (r.mount == Answer::Read && r.file == File::Bad(Answer::Busy));
        self.fails[i].0 >= OTHER_TRIES && !self.good[i] && !busy && mu != 19 // M19: it held the boot for good
    }

    /// CARDACCOUNTS (SR10438), SEATDISKS (SR10460): the one disk other than `root` that holds accounts, asked before any fresh
    /// store is offered. A disk that may hold them and cannot be read now is doubt, never "no accounts", until it is given up;
    /// one that cannot be read at all (locked, damaged) is not waited for. Both are named to the person ([`Out::unread`]).
    fn elsewhere(&self, s: &Store, root: Option<usize>, mu: u8) -> Result<Others, Decision> {
        let mut o = Others { holder: None, unread: 0 };
        let (mut doubt, mut two) = (None, false);
        let n = if mu == 20 { 4 } else { RUNGS }; // M20: only the ladder's four were asked
        for i in (0..n).filter(|i| Some(*i) != root) {
            let d = match self.view(i, &s.rungs[i], mu) {
                // F34 (SR10475): a UnaFS volume of a version this build cannot open is not waited for, and is named
                View::Doubt(Answer::Foreign) if s.rungs[i].kind == RungKind::Volume => {
                    o.unread |= 1 << i;
                    continue;
                }
                View::Absent | View::Doubt(Answer::Foreign) => continue,
                View::Doubt(Answer::Damaged | Answer::Keyed) => {
                    o.unread |= 1 << i;
                    continue;
                }
                View::Doubt(a) => doubt_of(a, Why::OtherVolume),
                View::Gone => Decision::Doubt { busy: true, why: Why::StoreGone },
                View::Read { file, .. } => match file {
                    File::Bad(a) => doubt_of(a, Why::OtherVolume),
                    File::Other => Decision::Doubt { busy: false, why: Why::StoreOther },
                    File::Users(n) if n > 0 => {
                        two |= o.holder.replace(i).is_some();
                        continue;
                    }
                    _ => continue,
                },
            };
            if self.given_up(i, &s.rungs[i], mu) {
                o.unread |= 1 << i;
            } else {
                doubt.get_or_insert(d);
            }
        }
        match doubt {
            Some(d) => Err(d),
            None if two => Err(Decision::Doubt { busy: false, why: Why::TwoStores }),
            None => Ok(o),
        }
    }

    fn decide(&mut self, s: &Store, mu: u8) -> Decision {
        let wall = self.wall();
        // "no root found" is settled by the KERNEL's root pass (its 30 s from its own first call). The machine's own wall
        // is NOT a second verdict on x86: on the QEMU login lane it fell 0.7 s before the root bound on a late USB stick
        // and the first-user form opened on the card (run L1, readside3-runs). READSIDE4 D4: a machine with no kernel root
        // pass (aarch64) settles it by this machine's wall, `ROOT_WALL_MS` from the first pass with a disk (M14: read as
        // settled from t=0, as before).
        let pass_verdict = match s.root_pass {
            RootPass::Waiting => false,
            RootPass::Settled => true,
            RootPass::NoRootPass => mu == 14 || wall,
        };
        // M3: the Desktop at the wall on the FAT rungs alone, the seat not consulted
        if mu == 3 && wall && s.rungs.iter().all(|r| is_absent(r.mount)) {
            return DESKTOP;
        }
        // the native seat: every save goes to the native leaf (R99), whatever copy's rows are adopted
        if s.native.bound {
            let pin = Pin::Native;
            let migrate_from = match (s.native.leaf, s.root_rung) {
                (File::Absent, Some(i)) if (i as usize) < RUNGS => Some(i as usize),
                (File::Users(0), Some(i)) if (i as usize) < RUNGS && mu != 18 => Some(i as usize),
                _ => None,
            };
            match s.native.leaf {
                File::Users(n) if n > 0 => return Decision::Publish { screen: Screen::Login, adopt: Adopt::Native, migrate: false, writable: s.native.writable, pin, unread: 0 },
                File::Absent | File::Users(_) => {}
                f => return file_doubt(f).unwrap(),
            }
            if let Some(i) = migrate_from {
                match self.view(i, &s.rungs[i], mu) {
                    View::Read { file: File::Users(n), .. } if n > 0 => {
                        return Decision::Publish { screen: Screen::Login, adopt: Adopt::Rung(i as u8), migrate: s.native.writable, writable: s.native.writable, pin, unread: 0 };
                    }
                    View::Read { file, .. } => {
                        if let Some(d) = file_doubt(file) {
                            return d;
                        }
                    }
                    View::Doubt(a) => return Self::rung_doubt(a, mu),
                    View::Gone => return Decision::Doubt { busy: true, why: Why::StoreGone },
                    View::Absent => {}
                }
            }
            // CARDACCOUNTS (SR10438): accounts on another disk are used, read-only: with a native root no FAT is written (R99),
            // and the native volume gets no second store.
            let mut unread = 0;
            if mu != 18 {
                match self.elsewhere(s, s.root_rung.map(|i| i as usize), mu) {
                    Err(d) => return d,
                    Ok(o) => {
                        unread = o.unread;
                        if let Some(i) = o.holder {
                            return Decision::Publish { screen: Screen::Login, adopt: Adopt::Rung(i as u8), migrate: false, writable: false, pin: Pin::None, unread };
                        }
                    }
                }
            }
            return if s.native.writable {
                Decision::Publish { screen: Screen::FirstUser, adopt: Adopt::Native, migrate: false, writable: true, pin, unread }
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
                Settle::Settled { native: false } => {
                    if self.system_gone(s) {
                        return Decision::Doubt { busy: true, why: Why::SystemGone };
                    }
                    // READSIDE5 (round 5, item 2, the first-ask root flip): the key fold latched an unkeyed candidate, yet this
                    // ask says the build has no native seat. One transient on the FIRST root probe would otherwise publish
                    // the FAT copy over the native accounts and pin every save to it. One more store ask must agree before
                    // any FAT publish (M15: today's machine publishes on the first).
                    if matches!(self.key, KeyState::Passed) && !self.flip_asked && mu != 15 {
                        self.flip_asked = true;
                        self.flip_hold = CADENCE_MS; // READSIDE6: the re-ask one interval later, not the next pass
                        return Decision::Wait(Wait::SystemDisk);
                    }
                }
            }
        } else if !found && !pass_verdict {
            return Decision::Wait(Wait::SystemDisk);
        }
        // the FAT store
        if mu == 6 {
            // M6: the old ladder — the first REGISTERED rung, whatever it holds
            for (i, r) in s.rungs.iter().enumerate() {
                if r.mount != Answer::NoDevice {
                    return match self.view(i, r, mu) {
                        View::Read { .. } => Self::chosen(i, r),
                        View::Doubt(a) => doubt_of(a, Why::Store),
                        View::Absent | View::Gone => DESKTOP,
                    };
                }
            }
            return DESKTOP;
        }
        if found {
            if self.system_gone(s) {
                return Decision::Doubt { busy: true, why: Why::SystemGone };
            }
            if let Some(i) = s.root_rung.map(|i| i as usize).filter(|i| *i < RUNGS) {
                if mu == 10 {
                    // M10: the found-root branch adopts the old fold's pick (the first rung reading users)
                    if let Some(j) = (0..RUNGS).find(|j| s.rungs[*j].mount == Answer::Read && matches!(s.rungs[*j].file, File::Users(n) if n > 0)) {
                        return Self::chosen(j, &s.rungs[j]);
                    }
                }
                return match self.view(i, &s.rungs[i], mu) {
                    // CARDACCOUNTS (SR10438): the root's volume holds no account: another disk's accounts come before a fresh
                    // store (M18: the root's rung alone decided, and the first-user form opened beside them)
                    View::Read { file: File::Absent | File::Users(0), .. } if mu != 18 => match self.elsewhere(s, Some(i), mu) {
                        Err(d) => d,
                        Ok(o) => {
                            let j = o.holder.unwrap_or(i);
                            Self::chosen(j, &s.rungs[j]).unread(o.unread)
                        }
                    },
                    View::Read { .. } => Self::chosen(i, &s.rungs[i]),
                    View::Doubt(a) => Self::rung_doubt(a, mu),
                    View::Gone | View::Absent => Decision::Doubt { busy: true, why: Why::StoreGone },
                };
            }
        }
        // no root found (settled by the root pass, or this machine's wall with no root pass), or a root on no rung: the
        // fold over every rung
        let mut reads: [Option<usize>; RUNGS] = [None; RUNGS];
        let (mut given, mut unread) = (None, 0u16);
        for i in 0..RUNGS {
            if mu == 5 && i == SDHC {
                continue; // M5: one rung dropped
            }
            match self.view(i, &s.rungs[i], mu) {
                View::Absent => {}
                v => {
                    let d = match v {
                        View::Gone => Some(Decision::Doubt { busy: true, why: Why::StoreGone }),
                        View::Doubt(a) => Some(Self::rung_doubt(a, mu)),
                        View::Read { file, .. } => file_doubt(file),
                        View::Absent => None,
                    };
                    match d {
                        None => reads[i] = Some(i),
                        Some(d) if self.given_up(i, &s.rungs[i], mu) => {
                            unread |= 1 << i;
                            given.get_or_insert(d);
                        }
                        Some(d) => return d,
                    }
                }
            }
        }
        // READSIDE4: exactly one holder of users -> it; more than one -> doubt (which disk is the store is not ours to
        // guess); else the first writable read rung -> the first-user form; else the first read rung's read-only cause
        let holds = |i: &usize| matches!(s.rungs[*i].file, File::Users(n) if n > 0);
        let holders = reads.iter().flatten().filter(|i| holds(i)).count();
        if holders > 1 {
            return Decision::Doubt { busy: false, why: Why::TwoStores };
        }
        let pick = reads.iter().flatten().find(|i| holds(i)).or_else(|| reads.iter().flatten().find(|i| s.rungs[**i].writable));
        match (pick, given, reads.iter().flatten().next()) {
            (Some(&i), _, _) => Self::chosen(i, &s.rungs[i]).unread(unread),
            (None, Some(d), _) => d, // no other disk can be the store: the one that cannot be read is the cause
            (None, None, Some(&i)) => Self::chosen(i, &s.rungs[i]),
            (None, None, None) => DESKTOP,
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
        Why::Busy | Why::Searching | Why::Binding | Why::Unasked | Why::StoreGone | Why::SystemGone | Why::Starter => false,
        Why::Candidate(a) => !matches!(a, Answer::Busy | Answer::NotStarted),
        Why::SystemDisk(a) | Why::Reader(a) | Why::OtherVolume(a) | Why::Store(a) => a != Answer::Busy,
        _ => true,
    }
}

/// THE table of what the accounts screen says. READSIDE4: the screen carries three controls (Retry, Restart, Shut Down); an
/// action that restarts says "Shut Down" (the control does that half), and no line advises what no control does.
pub fn screen_text(w: Why) -> Text {
    let cause = crate::presence::words(w);
    let keeps_trying = !lasting(w);
    let title = match w {
        Why::StoreReadOnly | Why::NoSystemVolume | Why::NativeReadOnly => "Accounts cannot be saved",
        Why::Starter => "UnaOS is starting",
        _ => "Accounts cannot be read",
    };
    let action = match w {
        Why::StoreReadOnly => ("Start UnaOS from a disk it can", "write to."),
        Why::TwoStores => ("Start UnaOS from the disk that holds", "your accounts."),
        Why::Candidate(_) => ("UnaOS asks again every second. If", "it stays, Shut Down and check the disk."),
        Why::NoSystemVolume => ("Install UnaOS on this disk again, or", "start from the UnaOS stick."),
        Why::NativeReadOnly => ("Start a newer UnaOS to create the", "first user."),
        Why::NotOpened => ("Start UnaOS from the internal disk,", "or use a newer UnaOS."),
        Why::TwoVolumes => ("Shut Down, and start UnaOS from the", "internal disk."),
        Why::OtherName => ("Restart the computer.", ""),
        Why::SystemDisk(Answer::Foreign) | Why::Reader(Answer::Foreign) | Why::Store(Answer::Foreign) => ("Start UnaOS from that disk, or use a", "newer UnaOS."),
        Why::SystemDisk(Answer::Keyed) | Why::Reader(Answer::Keyed) => ("Shut Down and start again if the", "unlock form does not open."),
        Why::OtherVolume(a) if a != Answer::Busy => ("UnaOS asks again every second. If", "it stays, Shut Down and start again."),
        Why::SystemDisk(Answer::Damaged) | Why::Reader(Answer::Damaged) | Why::Store(Answer::Damaged) => ("Start from the UnaOS stick to", "reinstall."), // READSIDE6 (decision 4): no repair path exists; never promise one
        Why::SystemDisk(Answer::NotStarted) | Why::Reader(Answer::NotStarted) | Why::Store(Answer::NotStarted) => ("Shut Down, check the disk's", "connection, and start again."),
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
        let mut v = alloc::vec![Why::Busy, Why::Searching, Why::NotOpened, Why::TwoVolumes, Why::OtherName, Why::Binding, Why::StoreReadOnly, Why::Unasked, Why::StoreGone, Why::StoreOther, Why::NoSystemVolume, Why::NativeReadOnly, Why::SystemGone, Why::TwoStores, Why::Starter];
        for a in ANSWERS {
            v.extend([Why::SystemDisk(a), Why::Reader(a), Why::OtherVolume(a), Why::Store(a), Why::Candidate(a)]);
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
        // READSIDE4: Damaged and Foreign candidates do not hold (skipped like Absent); Busy, NotStarted, Failed do
        assert_eq!(key_of(&[Undecided(Answer::Damaged), Unkeyed]), KeyFold::Passed);
        assert_eq!(key_of(&[Undecided(Answer::Foreign)]), KeyFold::Passed);
        assert_eq!(key_of(&[Undecided(Answer::NotStarted)]), KeyFold::Undecided(Answer::NotStarted));
    }

    /// READSIDE4 D1: THE write gate.
    #[test]
    fn the_save_target() {
        let mut now = [None; RUNGS];
        (now[0], now[1]) = (Some(1), Some(2));
        assert_eq!(save_target(Pin::None, true, now), SaveTo::Refused); // nothing pinned = nothing written
        assert_eq!(save_target(Pin::Fat { rung: 1, vol: 2 }, true, now), SaveTo::Fat(1, 2));
        assert_eq!(save_target(Pin::Fat { rung: 1, vol: 1 }, true, now), SaveTo::Refused); // another volume on the rung
        assert_eq!(save_target(Pin::Fat { rung: 2, vol: 2 }, true, now), SaveTo::Refused); // no volume there now
        assert_eq!(save_target(Pin::Native, true, now), SaveTo::Native);
        assert_eq!(save_target(Pin::Native, false, now), SaveTo::Refused); // a read-only native seat: nothing written
    }

    /// READSIDE4: Retry makes the paced asks due now; a published machine is not changed.
    #[test]
    fn the_retry() {
        let mut s = Seat::new();
        s.key = KeyState::Passed;
        s.acct = Pace { busy: None, unreadable: true, until: CADENCE_MS };
        s.screen = Screen::Unreadable(Why::TwoStores);
        assert!(!s.acct.due());
        assert_eq!(s.retry(), Asks { key: false, store: true });
        assert!(s.acct.due());
        s.key = KeyState::Undecided(Pace { busy: None, unreadable: true, until: CADENCE_MS });
        assert_eq!(s.retry(), Asks { key: true, store: false });
        assert_eq!(published(Screen::Unreadable(Why::StoreReadOnly), false).retry(), Asks { key: false, store: false });
        // the ruling of 2026-12-14: exactly Retry, Restart, Shut Down, on the accounts screen only
        let mut p = published(Screen::Unreadable(Why::StoreReadOnly), false);
        assert_eq!(p.controls(), &[Control::Retry, Control::Restart, Control::ShutDown]);
        assert_eq!(p.press(Control::Retry), Act::Unchanged);
        let before = p;
        assert_eq!(p.press(Control::Restart), Act::Restart);
        assert_eq!(p.press(Control::ShutDown), Act::ShutDown);
        assert_eq!(p, before);
        assert!(published(Screen::Login, true).controls().is_empty());
        assert!(Seat::new().controls().is_empty());
    }

    /// SEATDISKS (SR10460): one boot of a native root without accounts and one more disk; the screen after `n` seconds.
    fn beside(i: usize, r: Rung, n: u64) -> Out {
        let mut rungs = [Rung::NONE; RUNGS];
        rungs[i] = r;
        let store = Store {
            walk_busy: false, root: RootSeen::Bound { probe: Answer::Read, other: crate::presence::Other::No }, root_pass: RootPass::Settled, root_rung: None,
            native_capable: true, readers: [Probe::Got(Answer::NoDevice); 2], rungs, native: Native { bound: true, leaf: File::Absent, writable: true },
        };
        let mut s = Seat::new();
        let mut asks = Seat::FIRST_ASKS;
        for t in 0..n {
            let mut key = [KeyCand::Absent; KEY_CANDS];
            key[0] = KeyCand::Unkeyed;
            let p = Pass { now: t * 1000, disks: true, unlocked: false, key: if asks.key { Probe::Got(key) } else { Probe::NotAsked }, store: if asks.store { Probe::Got(store) } else { Probe::NotAsked } };
            let o = s.step(&p);
            asks = o.asks;
            if o.screen.terminal() {
                return o;
            }
        }
        s.out(asks)
    }

    #[test]
    fn a_disk_that_never_reads_does_not_hold_the_first_setup() {
        let r = |mount, file| Rung { mount, file, writable: false, kind: RungKind::InternalBoot, vol: 7 };
        for (i, bad) in [(5, r(Answer::Failed, File::Absent)), (1, r(Answer::NotStarted, File::Absent)), (6, r(Answer::Read, File::Bad(Answer::Damaged))), (2, r(Answer::Read, File::Other))] {
            assert!(matches!(beside(i, bad, OTHER_TRIES as u64).screen, Screen::Unreadable(_)), "{:?}", bad);
            let o = beside(i, bad, 40);
            assert_eq!((o.screen, o.pin, o.unread), (Screen::FirstUser, Pin::Native, 1 << i), "{:?}", bad);
        }
        // locked or damaged: asking again changes nothing
        for a in [Answer::Keyed, Answer::Damaged] {
            let o = beside(5, r(a, File::Absent), 5);
            assert_eq!((o.screen, o.unread), (Screen::FirstUser, 1 << 5));
        }
        // busy is not an error: it is asked for as long as it is busy
        assert_eq!(beside(5, r(Answer::Busy, File::Absent), 90).screen, Screen::Unreadable(Why::OtherVolume(Answer::Busy)));
        // a further disk's accounts are used, and nothing is written
        for kind in [RungKind::InternalBoot, RungKind::Volume] {
            let o = beside(6, Rung { kind, ..r(Answer::Read, File::Users(1)) }, 5);
            assert_eq!((o.screen, o.adopt, o.pin, o.unread), (Screen::Login, Adopt::Rung(6), Pin::None, 0));
        }
        assert!(asked(false, false) && asked(true, true) && !asked(true, false));
    }

    /// No accounts screen tells the person to take a disk out.
    #[test]
    fn no_screen_advises_removing_a_disk() {
        for w in all_whys() {
            let t = screen_text(w);
            for l in [t.cause.0, t.cause.1, t.action.0, t.action.1] {
                assert!(!l.to_ascii_lowercase().contains("remove"), "{:?}: {:?}", w, l);
            }
        }
    }

    /// F34 (SR10475): a UnaFS volume of a newer version does not hold the first setup, and is named; a FAT rung's Foreign is not.
    #[test]
    fn a_newer_volume_is_named_and_not_waited_for() {
        let mut rungs = [Rung::NONE; RUNGS];
        rungs[AHCI] = Rung { mount: Answer::Foreign, kind: RungKind::InternalBoot, ..Rung::NONE };
        rungs[5] = Rung { mount: Answer::Foreign, kind: RungKind::Volume, ..Rung::NONE };
        let s = Store {
            walk_busy: false,
            root: RootSeen::NoneCurrent,
            root_pass: RootPass::Settled,
            root_rung: None,
            native_capable: true,
            readers: [Probe::Got(Answer::NoDevice); 2],
            rungs,
            native: Native { bound: true, leaf: File::Absent, writable: true },
        };
        assert!(matches!(Seat::new().decide(&s, 0), Decision::Publish { screen: Screen::FirstUser, unread, .. } if unread == 1 << 5));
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
        assert!(ro.done); // READSIDE4 D5: the accounts screen for the rest of the boot (nothing changes the seat)
        // nothing published: nothing changes
        assert_eq!(Seat::new().after_writes(3), Screen::Splash(Wait::Disk));
    }
}
