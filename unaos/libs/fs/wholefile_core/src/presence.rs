// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! READSIDEFIX (LEDGER SR10249): the ONE absence test, and the decisions that stand on it.
//!
//! A probe of a store (or of the volume that would carry it) is classified ONCE by its caller into an [`Answer`]; this
//! module decides what that answer means. The rule: **absence is never a hold; everything that is THERE and did not
//! answer is doubt, and on doubt nobody gets access: no file whose owner is unknown, no desktop without a login, no
//! first-user form over accounts that were not read.** A volume this build cannot open (Foreign) is doubt that asking
//! again cannot end this boot: held, said for what it is, not re-asked.
//!
//! * [`presence`] / [`is_absent`]: the one test (the kernel's `fs::unafs::store_absent`, `fs::fat::store_absent`, the
//!   accounts seat and the native ACL rebuild all call it).
//! * [`AclStore`] / [`hold_refuses`]: the native ACL store on the machine that keeps owner rows in RAM (aarch64 U6).
//! * [`settle`]: has this boot decided where the accounts are, and if not, why ([`Why`], said by [`words`]).
//! * [`may_publish_no_store`] / [`may_open_first_user`]: the only two ways a boot reaches a desktop with no login or
//!   the first-user form without the accounts having been read.
//!
//! Nothing here reads a clock, a disk or a lock: the caller passes `now` and the answers.

use crate::{Deferred, Outcome, Phase, BUSY_BUDGET};

/// What one probe of a store answered, in the words the decision needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Answer {
    /// The probe read what it looked for (a read-only volume that mounts read-only is `Read`).
    Read,
    /// No block device is registered now. One may register later.
    NoDevice,
    /// The device was read and carries no volume of this kind: no partition table a parser accepts, no volume magic, a
    /// sector size the kind cannot have, not FAT.
    NoVolume,
    /// The storage-busy refusal (transient).
    Busy,
    /// A read error on something that is there (the device answered an error).
    Failed,
    /// A structure that read and is corrupt (a record, a chain, the geometry, an entry naming nothing).
    Damaged,
    /// A device that was seen and not brought up (DMA, IDENTIFY, controller bring-up).
    NotStarted,
    /// There, and keyed: it opens only with its key.
    Keyed,
    /// There, in a form this build cannot open (an unknown INCOMPAT bit or version, an unsupported FAT, a layout this
    /// build cannot address).
    Foreign,
}

/// Every answer, for the table tests.
pub const ANSWERS: [Answer; 9] = [
    Answer::Read,
    Answer::NoDevice,
    Answer::NoVolume,
    Answer::Busy,
    Answer::Failed,
    Answer::Damaged,
    Answer::NotStarted,
    Answer::Keyed,
    Answer::Foreign,
];

/// What an [`Answer`] means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// The store was read.
    Present,
    /// Nothing is there to read: never a hold.
    Absent,
    /// Something is there and did not answer; asking again may end it. `busy`: the transient refusal.
    Doubt { busy: bool },
    /// Something is there that this build cannot open; asking again cannot change it this boot. Held, said, not re-asked.
    Foreign,
}

/// THE absence test.
pub const fn presence(a: Answer) -> Presence {
    match a {
        Answer::Read => Presence::Present,
        Answer::NoDevice | Answer::NoVolume => Presence::Absent,
        Answer::Busy => Presence::Doubt { busy: true },
        Answer::Failed | Answer::Damaged | Answer::NotStarted | Answer::Keyed => Presence::Doubt { busy: false },
        Answer::Foreign => Presence::Foreign,
    }
}

/// `presence(a) == Absent`.
pub const fn is_absent(a: Answer) -> bool {
    matches!(presence(a), Presence::Absent)
}

// ── the native ACL store (aarch64 U6) ────────────────────────────────────────────────────────────────────────────────

/// The native ACL store's state for this boot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AclState {
    /// Not asked yet.
    Unasked,
    /// Read: its rows are in RAM.
    Rows,
    /// No store exists (no FAT volume, no native volume): settled, nothing held.
    NoStore,
    /// No block device at the ask: nothing held (no file can be reached), the rebuild is owed when a device appears.
    NoDevice,
    /// A store that is there could not be read: files with no row in RAM are refused until a read succeeds.
    Held { busy: bool },
    /// A store that is there in a form this build cannot open: files with no row are refused FOR THIS BOOT (the seat's
    /// decision: on doubt no access, never public); not re-asked, since it cannot change this boot.
    Foreign,
}

/// What an [`AclStore::answer`] changed, for the caller's one wire line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AclSaid {
    /// The rows were read (`released`: a hold ended).
    Rows { released: bool },
    /// No store: settled.
    NoStore,
    /// No device yet: owed.
    NoDevice,
    /// Held now (`first`: the hold began with this answer); `phase` is the Deferred's word.
    Held { first: bool, phase: Phase },
    /// Foreign: held for this boot, said once.
    Foreign,
}

/// One file the hold is asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    /// It lies on the volume the owner rows govern (the EL0 FAT volume).
    pub governed: bool,
    /// It exists there as a FILE (a new name or a directory is not a file whose owner is unknown).
    pub exists: bool,
    /// Its owner row is in RAM.
    pub has_row: bool,
}

/// What a hold refuses: a file on the governed volume that exists and whose owner row is not in RAM. Nothing else.
pub const fn hold_refuses(held: bool, t: Target) -> bool {
    held && t.governed && t.exists && !t.has_row
}

/// The native ACL store's decision: state plus the ONE re-ask pacing (the existing [`Deferred`]: the busy budget from the
/// first busy answer, then every `cadence_ms`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AclStore {
    state: AclState,
    pace: Deferred,
    /// The store has been shown to exist this boot (read, keyed, foreign, or a failure the caller says came from a
    /// LOCATED volume): a later "no volume" is doubt, not absence. Never set by a busy or a mount/locate error alone.
    seen: bool,
}

impl AclStore {
    /// Unasked, the kernel's pacing (BUSY_BUDGET, then every second).
    pub const fn new() -> Self {
        AclStore { state: AclState::Unasked, pace: Deferred::new(BUSY_BUDGET, 1000), seen: false }
    }

    pub const fn state(&self) -> AclState {
        self.state
    }

    /// Is the store held (files with no row refused)? Doubt and Foreign both hold.
    pub const fn held(&self) -> bool {
        matches!(self.state, AclState::Held { .. } | AclState::Foreign)
    }

    /// Should the caller ask the store again now? Held: when the pacing is due. No device at the last ask: as soon as a
    /// device is present. Every other state (Foreign included: it cannot change this boot): never.
    pub fn ask_due(&self, now: u64, device_present: bool) -> bool {
        match self.state {
            AclState::Unasked => true,
            AclState::Held { .. } => self.pace.due(now),
            AclState::NoDevice => device_present,
            AclState::Rows | AclState::NoStore | AclState::Foreign => false,
        }
    }

    /// Record the answer of one ask made at `now`. `located`: the caller found the store's volume before this answer
    /// (a failure reading a located volume or its rows proves the store exists; a busy or a mount error does not).
    pub fn answer(&mut self, now: u64, a: Answer, located: bool) -> AclSaid {
        let was_held = self.held();
        if matches!(a, Answer::Read | Answer::Keyed | Answer::Foreign) || (located && matches!(a, Answer::Failed | Answer::Busy | Answer::Damaged)) {
            self.seen = true;
        }
        // A store shown to exist that then answers "no volume" contradicts itself (a zeroed sector from a flaky disk):
        // doubt, never absence. An unplug (no device) is still owed, not held: nothing is reachable.
        let a = if self.seen && a == Answer::NoVolume { Answer::Failed } else { a };
        match presence(a) {
            Presence::Present => {
                let _ = self.pace.answer(now, Outcome::Ok);
                self.state = AclState::Rows;
                AclSaid::Rows { released: was_held }
            }
            Presence::Absent => {
                let _ = self.pace.answer(now, Outcome::Ok);
                if a == Answer::NoDevice {
                    self.state = AclState::NoDevice;
                    AclSaid::NoDevice
                } else {
                    self.state = AclState::NoStore;
                    AclSaid::NoStore
                }
            }
            Presence::Doubt { busy } => {
                let phase = self.pace.answer(now, if busy { Outcome::Busy } else { Outcome::Error });
                self.state = AclState::Held { busy };
                AclSaid::Held { first: !was_held, phase }
            }
            Presence::Foreign => {
                self.state = AclState::Foreign;
                AclSaid::Foreign
            }
        }
    }
}

impl Default for AclStore {
    fn default() -> Self {
        Self::new()
    }
}

// ── the accounts seat: is the root decided? ──────────────────────────────────────────────────────────────────────────

/// What the boot knows of its root when the accounts seat asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RootSeen {
    /// A root was found (the disk with this kernel on it): the native probe of that disk answered `probe`; `other` says
    /// whether something stands in the way.
    Bound { probe: Answer, other: Other },
    /// No root was found among the disks present now, and that answer is current.
    NoneCurrent,
    /// Nothing known yet (no walk, a stale one, or a root whose probe has not run).
    Unknown,
}

/// What stands in the way of the boot disk's volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Other {
    /// Nothing.
    No,
    /// The shared mount rides another disk's volume.
    Rides,
    /// BINDALIAS (SR10490): it rides the boot disk's own volume, but under the disk's other name: a fault of UnaOS, not a second disk.
    OtherName,
    /// Another disk's volume stopped the bind before the boot disk was tried (its answer).
    Refused(Answer),
    /// The boot disk's volume is not opened by this build (a SATA / NVMe handle with no root grant, two volumes, a
    /// partition of another type, a build that prefers another root).
    Policy,
}

/// Why the seat cannot be decided — each the screen's cause, said by [`words`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Why {
    /// A disk answered busy during the root walk.
    Busy,
    /// No root is known after the root pass's verdict: still looking.
    Searching,
    /// The boot disk's own native volume answered this.
    SystemDisk(Answer),
    /// The boot disk's native volume is not opened by this build.
    NotOpened,
    /// A root grant reader's disk answered this.
    Reader(Answer),
    /// Another disk's volume stopped the bind (its answer).
    OtherVolume(Answer),
    /// Two disks hold a system volume and the shared mount rides the other one.
    TwoVolumes,
    /// BINDALIAS (SR10490): the one system volume there is was opened under the disk's other name.
    OtherName,
    /// A root grant is live and the root is not bound yet.
    Binding,
    /// The accounts store itself answered this.
    Store(Answer),
    /// The accounts store has no users and its volume is read-only here: the first-user form could not save.
    StoreReadOnly,
    /// READSIDE3 (SR10256): a root grant reader could not be asked for longer than the busy budget.
    Unasked,
    /// READSIDE3/READSIDE4: a rung that read a FAT volume, or answered a read error or damage, this boot now answers
    /// "no volume" (or the found root's rung answers absent).
    StoreGone,
    /// READSIDE3: the accounts file did not read for a reason that is not an I/O error, busy or damage.
    StoreOther,
    /// READSIDE3: no users, and the only place to keep them is an internal disk's boot FAT (sacred, R99): no system volume.
    NoSystemVolume,
    /// READSIDE3: a native root with no users that this build mounts read-only (a newer ROCOMPAT volume).
    NativeReadOnly,
    /// READSIDE4: a key candidate (a disk that may hold the system) answered this (Busy, NotStarted, Failed): the boot holds.
    Candidate(Answer),
    /// READSIDE4: the found root's native volume answered earlier this boot and now answers "no volume".
    SystemGone,
    /// READSIDE4: no root was found and more than one disk holds accounts.
    TwoStores,
    /// LATESTICK (SR11145): the disk the loader started from has not answered yet, and another disk has a system. The kernel says it
    /// before the seat machine starts.
    Starter,
}

/// The seat's decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Settle {
    /// Decided. `native`: `/` is the native volume (a grant reader or the boot disk holds it).
    Settled { native: bool },
    /// Not decided and nothing is wrong: disks may still come, until the root pass's verdict. Publishes nothing.
    Wait,
    /// Something that exists did not answer: the caller's Deferred decides Waiting or Unreadable, with this cause.
    Doubt { busy: bool, why: Why },
}

/// The inputs of [`settle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettleIn<'a> {
    /// The last root walk met a busy disk (nothing was cached from it).
    pub walk_busy: bool,
    pub root: RootSeen,
    /// The root pass has its verdict (bound, or settled with none after its bound). A machine with no root pass: true.
    pub pass_verdict: bool,
    /// The root grant readers (an SSD, an NVMe namespace), each one answer — the BIND's own answer when a grant is live.
    pub readers: &'a [Answer],
}

fn doubt(a: Answer, mk: fn(Answer) -> Why) -> Settle {
    Settle::Doubt { busy: a == Answer::Busy, why: mk(a) }
}

/// The readers decide: any that holds the root -> native; any in doubt (Foreign included) -> doubt with its cause; all
/// absent -> not native.
fn readers_decide(readers: &[Answer]) -> Settle {
    for r in readers {
        match presence(*r) {
            Presence::Absent => {}
            Presence::Present => return Settle::Settled { native: true },
            Presence::Doubt { .. } | Presence::Foreign => return doubt(*r, Why::Reader),
        }
    }
    Settle::Settled { native: false }
}

/// Has the boot decided where the accounts are?
pub fn settle(i: SettleIn<'_>) -> Settle {
    if i.walk_busy {
        return Settle::Doubt { busy: true, why: Why::Busy };
    }
    match i.root {
        RootSeen::Unknown => {
            if i.pass_verdict {
                Settle::Doubt { busy: true, why: Why::Searching }
            } else {
                Settle::Wait
            }
        }
        RootSeen::NoneCurrent => {
            if i.pass_verdict {
                readers_decide(i.readers) // a native SSD / NVMe holding the accounts is consulted even with no boot disk found
            } else {
                Settle::Wait
            }
        }
        RootSeen::Bound { other: Other::Rides, .. } => Settle::Doubt { busy: false, why: Why::TwoVolumes },
        RootSeen::Bound { other: Other::OtherName, .. } => Settle::Doubt { busy: false, why: Why::OtherName },
        RootSeen::Bound { other: Other::Refused(a), .. } => doubt(a, Why::OtherVolume),
        RootSeen::Bound { other: Other::Policy, .. } => Settle::Doubt { busy: false, why: Why::NotOpened },
        RootSeen::Bound { probe, other: Other::No } => match presence(probe) {
            Presence::Present => Settle::Settled { native: true },
            Presence::Doubt { .. } | Presence::Foreign => doubt(probe, Why::SystemDisk),
            Presence::Absent => readers_decide(i.readers),
        },
    }
}

/// The screen's two lines for a cause. Every string is true in every state that shows it (the table test pins it):
/// "busy" only for busy, "read error" only for a read error, "damaged" only for damage, "did not start" only for a device
/// that did not start, "locked" only for a key, "cannot open" only for a volume this build cannot open.
pub fn words(w: Why) -> (&'static str, &'static str) {
    use Answer::*;
    match w {
        Why::Busy => ("The disk is busy.", ""),
        Why::Searching => ("Still looking for the system disk.", ""),
        Why::NotOpened => ("This build does not open this disk's", "system volume."),
        Why::TwoVolumes => ("Two disks hold a system volume.", ""),
        Why::OtherName => ("UnaOS did not open its system volume.", ""),
        Why::Binding => ("The system disk is being opened.", ""),
        Why::StoreReadOnly => ("The disk that holds the accounts", "cannot be written here."),
        Why::Unasked => ("A disk did not answer when it was", "asked."),
        Why::StoreGone => ("A disk that answered earlier now", "shows no volume."),
        Why::StoreOther => ("The accounts could not be read.", ""),
        Why::NoSystemVolume => ("This disk has no UnaOS system volume", "to keep accounts on."),
        Why::NativeReadOnly => ("The system disk opens read-only in", "this build."),
        Why::Candidate(Busy) => ("A disk that may hold the system", "is busy."),
        Why::Candidate(NotStarted) => ("A disk that may hold the system", "did not start."),
        Why::Candidate(_) => ("A disk that may hold the system", "could not be read."),
        Why::SystemGone => ("The system volume that answered earlier", "no longer answers."),
        Why::TwoStores => ("Two disks hold accounts.", ""),
        Why::Starter => ("Waiting for the disk this computer", "started from."),
        Why::SystemDisk(a) => match a {
            Busy => ("The system disk is busy.", ""),
            Failed => ("The system disk reported a read error.", ""),
            Damaged => ("The system disk is damaged.", ""),
            NotStarted => ("The system disk did not start.", ""),
            Keyed => ("The system disk is locked and its unlock", "form could not be opened."),
            Foreign => ("This build of UnaOS cannot open the", "system disk."),
            Read | NoDevice | NoVolume => ("The system disk could not be used.", ""),
        },
        Why::Reader(a) => match a {
            Busy => ("A disk is busy.", ""),
            Failed => ("A disk reported a read error.", ""),
            Damaged => ("A disk's system volume is damaged.", ""),
            NotStarted => ("A disk did not start.", ""),
            Keyed => ("A disk holds a locked system volume.", ""),
            Foreign => ("A disk holds a system volume this build", "cannot open."),
            Read | NoDevice | NoVolume => ("A disk could not be used.", ""),
        },
        Why::OtherVolume(a) => match a {
            Busy => ("Another disk is busy.", ""),
            Failed => ("Another disk reported a read error.", ""),
            Damaged => ("Another disk is damaged.", ""),
            NotStarted => ("Another disk did not start.", ""),
            Keyed => ("Another disk holds a locked system", "volume."),
            Foreign => ("Another disk holds a system volume this", "build cannot open."),
            Read | NoDevice | NoVolume => ("Another disk holds a system volume.", ""),
        },
        Why::Store(a) => match a {
            Busy => ("The disk is busy.", ""),
            Failed => ("The disk reported a read error.", ""),
            Damaged => ("The accounts file is damaged.", ""),
            NotStarted => ("The disk that holds the accounts did not", "start."),
            Keyed => ("The disk that holds the accounts is", "locked."),
            Foreign => ("The accounts disk uses a format this", "build cannot open."),
            Read | NoDevice | NoVolume => ("The accounts could not be read.", ""),
        },
    }
}

// ── the walls: a desktop with no login, the first-user form ──────────────────────────────────────────────────────────

/// What the boot knows of its accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accounts {
    /// Not asked, nothing found, nothing waiting.
    Unasked,
    /// A store is there (or the seat is deciding) and it is not read yet.
    Waiting,
    /// A store is there and cannot be read.
    Unreadable,
    /// Read.
    Known,
}

/// The inputs of [`may_publish_no_store`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoStoreIn {
    /// The FAT store rung's answer (no rung at all: NoDevice).
    pub fat_store: Answer,
    pub accounts: Accounts,
    pub settle: Settle,
    /// A native root is bound (its /system/USERS.DAT is the seat).
    pub native_bound: bool,
}

/// May the boot publish the no-store Desktop (R77: a machine with no store has no installer to run)? ONLY when nothing
/// holds accounts anywhere: no FAT store, nothing waiting or unreadable, no native root, and the seat settled as not
/// native. Every wall and fallback that can publish it asks this (the 30 s stage wall, the mount-refusal bound).
pub fn may_publish_no_store(i: NoStoreIn) -> bool {
    is_absent(i.fat_store) && i.accounts == Accounts::Unasked && !i.native_bound && i.settle == Settle::Settled { native: false }
}

/// May the boot open the first-user form? ONLY over accounts that were READ, with no users, on a seat that can save
/// (asked on every pass: a seat that becomes writable opens the form then).
pub fn may_open_first_user(accounts: Accounts, users: u32, writable: bool) -> bool {
    accounts == Accounts::Known && users == 0 && writable
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_test() {
        let absent: alloc::vec::Vec<Answer> = ANSWERS.iter().copied().filter(|a| is_absent(*a)).collect();
        assert_eq!(absent, [Answer::NoDevice, Answer::NoVolume]);
        assert_eq!(presence(Answer::Busy), Presence::Doubt { busy: true });
        for a in [Answer::Failed, Answer::Damaged, Answer::NotStarted, Answer::Keyed] {
            assert_eq!(presence(a), Presence::Doubt { busy: false });
        }
        assert_eq!(presence(Answer::Foreign), Presence::Foreign);
        assert_eq!(presence(Answer::Read), Presence::Present);
    }

    // ── F1: the three healthy boots the review named never hold ──

    #[test]
    fn healthy_usb_disk_late_is_owed_not_held_and_rebuilt_when_it_appears() {
        let mut s = AclStore::new();
        assert!(s.ask_due(0, false));
        assert_eq!(s.answer(0, Answer::NoDevice, false), AclSaid::NoDevice);
        assert!(!s.held());
        assert!(!s.ask_due(5_000, false));
        assert!(s.ask_due(5_001, true));
        assert_eq!(s.answer(5_001, Answer::Read, false), AclSaid::Rows { released: false });
        assert!(!s.ask_due(9_000, true));
    }

    #[test]
    fn healthy_image_with_no_fat_or_no_native_volume_is_settled() {
        let mut s = AclStore::new();
        assert_eq!(s.answer(0, Answer::NoVolume, false), AclSaid::NoStore);
        assert!(!s.held());
        assert!(!s.ask_due(1_000_000, true));
    }

    #[test]
    fn a_read_only_volume_reads_and_a_foreign_one_is_held_for_the_boot_not_re_asked() {
        let mut s = AclStore::new();
        assert_eq!(s.answer(0, Answer::Read, false), AclSaid::Rows { released: false });
        // D4: on doubt no access, never public — and it cannot change this boot, so it is never asked again
        let mut f = AclStore::new();
        assert_eq!(f.answer(0, Answer::Foreign, false), AclSaid::Foreign);
        assert!(f.held());
        assert!(!f.ask_due(10_000_000, true));
        assert!(hold_refuses(f.held(), Target { governed: true, exists: true, has_row: false }));
    }

    #[test]
    fn doubt_holds_is_re_asked_on_the_pacing_and_ends_by_itself() {
        let mut s = AclStore::new();
        assert_eq!(s.answer(100, Answer::Failed, true), AclSaid::Held { first: true, phase: Phase::Unreadable });
        assert!(s.held());
        assert!(!s.ask_due(500, true));
        assert!(s.ask_due(1_100, true));
        assert_eq!(s.answer(1_100, Answer::Damaged, true), AclSaid::Held { first: false, phase: Phase::Unreadable });
        assert_eq!(s.answer(2_100, Answer::Read, false), AclSaid::Rows { released: true });
        assert!(!s.held());
    }

    #[test]
    fn a_held_store_that_then_reads_no_volume_stays_held() {
        let mut s = AclStore::new();
        let _ = s.answer(0, Answer::Failed, true);
        assert!(matches!(s.answer(1_000, Answer::NoVolume, false), AclSaid::Held { first: false, .. }));
        let mut b = AclStore::new();
        assert!(matches!(b.answer(0, Answer::Busy, false), AclSaid::Held { first: true, .. }));
        assert_eq!(b.answer(1, Answer::NoVolume, false), AclSaid::NoStore); // a busy proves nothing
        let mut e = AclStore::new();
        let _ = e.answer(0, Answer::Failed, false);
        assert_eq!(e.answer(1_000, Answer::NoVolume, false), AclSaid::NoStore);
        let mut r = AclStore::new();
        let _ = r.answer(0, Answer::Read, false);
        assert!(matches!(r.answer(1, Answer::NoVolume, false), AclSaid::Held { first: true, .. }));
        let mut u = AclStore::new();
        let _ = u.answer(0, Answer::Failed, true);
        assert_eq!(u.answer(1_000, Answer::NoDevice, false), AclSaid::NoDevice);
        assert!(u.ask_due(1_001, true));
    }

    #[test]
    fn busy_waits_inside_the_budget_then_is_unreadable() {
        let mut s = AclStore::new();
        assert_eq!(s.answer(0, Answer::Busy, false), AclSaid::Held { first: true, phase: Phase::Waiting });
        assert!(s.ask_due(1, true));
        assert_eq!(s.answer(BUSY_BUDGET.ms, Answer::Busy, false), AclSaid::Held { first: false, phase: Phase::Unreadable });
        assert_eq!(s.answer(BUSY_BUDGET.ms + 1000, Answer::Read, false), AclSaid::Rows { released: true });
    }

    #[test]
    fn a_hold_is_exactly_as_wide_as_the_doubt() {
        let unknown = Target { governed: true, exists: true, has_row: false };
        assert!(hold_refuses(true, unknown));
        assert!(!hold_refuses(false, unknown));
        assert!(!hold_refuses(true, Target { has_row: true, ..unknown }));
        assert!(!hold_refuses(true, Target { exists: false, ..unknown }));
        assert!(!hold_refuses(true, Target { governed: false, ..unknown }));
    }

    // ── F2: every boot shape ──

    fn s(root: RootSeen, pass: bool, readers: &[Answer]) -> Settle {
        settle(SettleIn { walk_busy: false, root, pass_verdict: pass, readers })
    }
    fn b(probe: Answer) -> RootSeen {
        RootSeen::Bound { probe, other: Other::No }
    }

    #[test]
    fn fat_root_with_no_native_volume_or_a_rejected_partition_sector_is_settled() {
        assert_eq!(s(b(Answer::NoVolume), true, &[]), Settle::Settled { native: false });
    }

    #[test]
    fn a_native_volume_on_the_boot_disk_is_native() {
        assert_eq!(s(b(Answer::Read), true, &[]), Settle::Settled { native: true });
    }

    #[test]
    fn grant_readers_carry_their_own_answer() {
        let fat = b(Answer::NoVolume);
        assert_eq!(s(fat, true, &[Answer::NoDevice, Answer::NoVolume]), Settle::Settled { native: false });
        assert_eq!(s(fat, true, &[Answer::NoVolume, Answer::NotStarted]), Settle::Doubt { busy: false, why: Why::Reader(Answer::NotStarted) });
        assert_eq!(s(fat, true, &[Answer::Busy]), Settle::Doubt { busy: true, why: Why::Reader(Answer::Busy) });
        assert_eq!(s(fat, true, &[Answer::Read]), Settle::Settled { native: true });
        // D2: a granted root whose volume this build cannot open / is damaged / whose grant could not be laid out
        assert_eq!(s(fat, true, &[Answer::Foreign]), Settle::Doubt { busy: false, why: Why::Reader(Answer::Foreign) });
        assert_eq!(s(fat, true, &[Answer::Damaged]), Settle::Doubt { busy: false, why: Why::Reader(Answer::Damaged) });
        assert_eq!(s(fat, true, &[Answer::Failed]), Settle::Doubt { busy: false, why: Why::Reader(Answer::Failed) });
    }

    #[test]
    fn the_boot_disks_volume_that_did_not_bind_says_what_it_is() {
        assert_eq!(s(b(Answer::Busy), true, &[]), Settle::Doubt { busy: true, why: Why::SystemDisk(Answer::Busy) });
        assert_eq!(s(b(Answer::Damaged), true, &[]), Settle::Doubt { busy: false, why: Why::SystemDisk(Answer::Damaged) });
        // D4: a Foreign native volume on the boot disk never settles to the FAT seat
        assert_eq!(s(b(Answer::Foreign), true, &[]), Settle::Doubt { busy: false, why: Why::SystemDisk(Answer::Foreign) });
        assert_eq!(s(RootSeen::Bound { probe: Answer::Read, other: Other::Rides }, true, &[]), Settle::Doubt { busy: false, why: Why::TwoVolumes });
        assert_eq!(s(RootSeen::Bound { probe: Answer::Read, other: Other::OtherName }, true, &[]), Settle::Doubt { busy: false, why: Why::OtherName });
        assert_eq!(s(RootSeen::Bound { probe: Answer::Read, other: Other::Refused(Answer::Keyed) }, true, &[]), Settle::Doubt { busy: false, why: Why::OtherVolume(Answer::Keyed) });
        assert_eq!(s(RootSeen::Bound { probe: Answer::Read, other: Other::Refused(Answer::Busy) }, true, &[]), Settle::Doubt { busy: true, why: Why::OtherVolume(Answer::Busy) });
        // a native volume this build does not open is never the FAT seat (never the form over its accounts)
        assert_eq!(s(RootSeen::Bound { probe: Answer::Read, other: Other::Policy }, true, &[]), Settle::Doubt { busy: false, why: Why::NotOpened });
        assert_eq!(s(RootSeen::Bound { probe: Answer::Read, other: Other::Policy }, true, &[Answer::Read]), Settle::Doubt { busy: false, why: Why::NotOpened });
    }

    #[test]
    fn no_root_yet_waits_for_the_root_pass_then_consults_the_readers_or_says_it_is_still_looking() {
        assert_eq!(s(RootSeen::NoneCurrent, false, &[]), Settle::Wait);
        assert_eq!(s(RootSeen::NoneCurrent, true, &[]), Settle::Settled { native: false });
        // D6: a native SSD / NVMe holding the accounts is consulted even when the boot disk was never found
        assert_eq!(s(RootSeen::NoneCurrent, true, &[Answer::Read]), Settle::Settled { native: true });
        assert_eq!(s(RootSeen::NoneCurrent, true, &[Answer::Foreign]), Settle::Doubt { busy: false, why: Why::Reader(Answer::Foreign) });
        assert_eq!(s(RootSeen::Unknown, false, &[]), Settle::Wait);
        // Wait is bounded: after the pass verdict (always, on a machine with no root pass) Unknown is doubt
        assert_eq!(s(RootSeen::Unknown, true, &[]), Settle::Doubt { busy: true, why: Why::Searching });
        assert_eq!(settle(SettleIn { walk_busy: true, root: RootSeen::NoneCurrent, pass_verdict: true, readers: &[] }), Settle::Doubt { busy: true, why: Why::Busy });
    }

    #[test]
    fn aarch64_root_disk_late_and_on_another_disk_than_the_store() {
        // no root pass (pass_verdict true): the late disk is Unknown while the walk is stale -> doubt busy (Waiting, then
        // "Still looking"), never the FAT seat; once it binds, the native probe decides
        assert_eq!(s(RootSeen::Unknown, true, &[]), Settle::Doubt { busy: true, why: Why::Searching });
        assert_eq!(s(b(Answer::Read), true, &[]), Settle::Settled { native: true });
    }

    // ── D5: every cause string is true in every state that shows it ──

    #[test]
    fn every_cause_string_is_true() {
        let mut causes: alloc::vec::Vec<(Why, Option<Answer>)> = alloc::vec::Vec::new();
        for w in [Why::Busy, Why::Searching, Why::NotOpened, Why::TwoVolumes, Why::OtherName, Why::Binding, Why::StoreReadOnly, Why::Unasked, Why::StoreGone, Why::StoreOther, Why::NoSystemVolume, Why::NativeReadOnly, Why::SystemGone, Why::TwoStores, Why::Starter] {
            causes.push((w, None));
        }
        for a in ANSWERS {
            for mk in [Why::SystemDisk as fn(Answer) -> Why, Why::Reader, Why::OtherVolume, Why::Store, Why::Candidate] {
                causes.push((mk(a), Some(a)));
            }
        }
        for (w, a) in causes {
            let (l1, l2) = words(w);
            let t = alloc::format!("{} {}", l1, l2).to_ascii_lowercase();
            assert!(!l1.is_empty(), "{:?}", w);
            assert!(l1.len() <= 42 && l2.len() <= 42, "{:?} too wide", w);
            let is = |x: Answer| a == Some(x);
            if t.contains("busy") {
                assert!(is(Answer::Busy) || w == Why::Busy, "{:?}", w);
            }
            if t.contains("read error") {
                assert!(is(Answer::Failed), "{:?}", w);
            }
            if t.contains("damaged") {
                assert!(is(Answer::Damaged), "{:?}", w);
            }
            if t.contains("did not start") {
                assert!(is(Answer::NotStarted), "{:?}", w);
            }
            if t.contains("locked") {
                assert!(is(Answer::Keyed), "{:?}", w);
            }
            if t.contains("cannot open") {
                assert!(is(Answer::Foreign), "{:?}", w);
            }
            if t.contains("read-only") || t.contains("cannot be written") {
                assert!(matches!(w, Why::StoreReadOnly | Why::NativeReadOnly), "{:?}", w);
            }
        }
    }

    // ── D1: the walls ──

    #[test]
    fn the_no_store_desktop_never_fires_while_accounts_may_exist() {
        let free = NoStoreIn { fat_store: Answer::NoDevice, accounts: Accounts::Unasked, settle: Settle::Settled { native: false }, native_bound: false };
        assert!(may_publish_no_store(free)); // a machine with no store anywhere: R77's Desktop
        assert!(may_publish_no_store(NoStoreIn { fat_store: Answer::NoVolume, ..free }));
        // the D1 regression: the seat WAITING (a root not found yet) with a FAT store loaded or present
        assert!(!may_publish_no_store(NoStoreIn { accounts: Accounts::Waiting, ..free }));
        assert!(!may_publish_no_store(NoStoreIn { settle: Settle::Wait, ..free }));
        assert!(!may_publish_no_store(NoStoreIn { fat_store: Answer::Read, ..free }));
        assert!(!may_publish_no_store(NoStoreIn { accounts: Accounts::Unreadable, ..free }));
        assert!(!may_publish_no_store(NoStoreIn { accounts: Accounts::Known, ..free }));
        // R77 on a machine whose accounts are elsewhere: a blank / exFAT stick (NotFat) while a native root is bound, or a
        // grant reader holds the root, or the seat is in doubt
        assert!(!may_publish_no_store(NoStoreIn { native_bound: true, ..free }));
        assert!(!may_publish_no_store(NoStoreIn { settle: Settle::Settled { native: true }, ..free }));
        assert!(!may_publish_no_store(NoStoreIn { settle: Settle::Doubt { busy: false, why: Why::Reader(Answer::Foreign) }, ..free }));
        assert!(!may_publish_no_store(NoStoreIn { fat_store: Answer::Busy, ..free }));
        assert!(!may_publish_no_store(NoStoreIn { fat_store: Answer::Foreign, ..free }));
    }

    #[test]
    fn the_first_user_form_only_over_accounts_read_empty_on_a_seat_that_saves() {
        assert!(may_open_first_user(Accounts::Known, 0, true));
        assert!(!may_open_first_user(Accounts::Known, 1, true));
        assert!(!may_open_first_user(Accounts::Waiting, 0, true));
        assert!(!may_open_first_user(Accounts::Unreadable, 0, true));
        assert!(!may_open_first_user(Accounts::Unasked, 0, true));
        // a read-only FAT seat (AHCIBOOT, NVMe FAT, a Default slot held this pass): not now — and asked again, so the
        // same seat that becomes writable on a later pass opens the form then
        assert!(!may_open_first_user(Accounts::Known, 0, false));
        assert!(may_open_first_user(Accounts::Known, 0, true));
    }
}
