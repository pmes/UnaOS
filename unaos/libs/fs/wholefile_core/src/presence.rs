// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! READSIDEFIX (LEDGER SR10249): the ONE absence test, and the two decisions that stand on it.
//!
//! A probe of a store (or of the volume that would carry it) is classified ONCE by its caller into an [`Answer`]; this
//! module decides what that answer means. The rule: **absence is never a hold; only busy, a key not yet given, or a real
//! read error on something that exists is doubt; a volume that is there in a form this build cannot read is said for
//! what it is and is not held, because asking again cannot change it this boot.**
//!
//! * [`presence`] / [`is_absent`]: the one test (the kernel's `fs::unafs::store_absent`, `fs::fat::store_absent`, the
//!   accounts seat and the native ACL rebuild all call it).
//! * [`AclStore`]: the native ACL store's state on the machine that keeps owner rows in RAM (aarch64 U6): when the
//!   rebuild is owed again, whether the store is held, and [`hold_refuses`], exactly what a hold refuses.
//! * [`settle`]: has this boot decided where the accounts are (is `/` native)?
//!
//! Nothing here reads a clock, a disk or a lock: the caller passes `now` and the answers.

use crate::{Deferred, Outcome, Phase, BUSY_BUDGET};

/// What one probe of a store answered, in the words the decision needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    /// A volume (or a disk) is there and could not be read: a device error, a broken chain, a corrupt record, a disk
    /// that was seen and did not come up.
    Failed,
    /// There, and keyed: it opens only with its key.
    Keyed,
    /// There, in a form this build cannot read (an unknown INCOMPAT bit, a version it does not mount).
    Foreign,
}

/// What an [`Answer`] means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// The store was read.
    Present,
    /// Nothing is there to read: never a hold.
    Absent,
    /// Something is there and did not answer; asking again may end it. `busy`: the transient refusal.
    Doubt { busy: bool },
    /// Something is there that this build cannot read; asking again cannot change it this boot. Said, not held.
    Foreign,
}

/// THE absence test.
pub const fn presence(a: Answer) -> Presence {
    match a {
        Answer::Read => Presence::Present,
        Answer::NoDevice | Answer::NoVolume => Presence::Absent,
        Answer::Busy => Presence::Doubt { busy: true },
        Answer::Failed | Answer::Keyed => Presence::Doubt { busy: false },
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
    /// A store that is there in a form this build cannot read: nothing held, said.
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
    /// Foreign: said once.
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

    /// Is the store held (files with no row refused)?
    pub const fn held(&self) -> bool {
        matches!(self.state, AclState::Held { .. })
    }

    /// Should the caller ask the store again now? Held: when the pacing is due. No device at the last ask: as soon as a
    /// device is present. Every other state: never (settled for the boot).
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
        if matches!(a, Answer::Read | Answer::Keyed | Answer::Foreign) || (located && matches!(a, Answer::Failed | Answer::Busy)) {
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
                let _ = self.pace.answer(now, Outcome::Ok);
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootSeen {
    /// A root was found (the disk with this kernel on it): the native probe of that disk answered `probe`; `other` says
    /// whether another disk's volume stands in the way.
    Bound { probe: Answer, other: Other },
    /// No root was found among the disks present now, and that answer is current.
    NoneCurrent,
    /// Nothing known yet (no walk, or a stale one).
    Unknown,
}

/// Another disk's volume in the way of the boot disk's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Other {
    /// None.
    No,
    /// The shared mount rides another disk's volume.
    Rides,
    /// Another disk's volume this build refuses stopped the bind before the boot disk was tried.
    Refused,
    /// The boot disk's handle is never bound lazily (a SATA or NVMe disk without a root grant): its volume cannot be `/`
    /// this boot, by policy. Settled, not native (the caller says so on the wire).
    Policy,
}

/// Why the seat cannot be decided (the screen's cause).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// A disk answered busy.
    Busy,
    /// The disk the system started from could not be read.
    SystemDisk,
    /// Two disks hold a system volume.
    TwoVolumes,
    /// A disk was seen and did not come up (a grant reader's disk).
    DiskDidNotStart,
    /// Another disk holds a system volume this build refuses, and it stopped the bind before the boot disk was tried.
    OtherVolume,
}

/// The seat's decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settle {
    /// Decided. `native`: `/` is the native volume.
    Settled { native: bool },
    /// Not decided and nothing is wrong: disks may still come (bounded by the root pass). Publishes nothing.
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
    /// The other root grant readers (an SSD, an NVMe namespace), each one answer.
    pub readers: &'a [Answer],
}

/// Has the boot decided where the accounts are?
pub fn settle(i: SettleIn<'_>) -> Settle {
    if i.walk_busy {
        return Settle::Doubt { busy: true, why: Why::Busy };
    }
    match i.root {
        RootSeen::Unknown => Settle::Wait,
        RootSeen::NoneCurrent => {
            if i.pass_verdict {
                Settle::Settled { native: false }
            } else {
                Settle::Wait
            }
        }
        RootSeen::Bound { other: Other::Rides, .. } => Settle::Doubt { busy: false, why: Why::TwoVolumes },
        RootSeen::Bound { other: Other::Refused, .. } => Settle::Doubt { busy: false, why: Why::OtherVolume },
        RootSeen::Bound { probe, other } => match (other, presence(probe)) {
            (Other::No, Presence::Present) => Settle::Settled { native: true },
            (Other::No, Presence::Doubt { busy }) => Settle::Doubt { busy, why: if busy { Why::Busy } else { Why::SystemDisk } },
            // Policy: the boot disk's volume cannot be `/` this boot; the grant readers still decide (a reader whose disk
            // could not be read is doubt, never the FAT seat over it).
            _ => {
                for r in i.readers {
                    match presence(*r) {
                        Presence::Absent | Presence::Foreign => {}
                        Presence::Present => return Settle::Settled { native: true },
                        Presence::Doubt { busy } => {
                            return Settle::Doubt { busy, why: if busy { Why::Busy } else { Why::DiskDidNotStart } };
                        }
                    }
                }
                Settle::Settled { native: false }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Answer; 7] =
        [Answer::Read, Answer::NoDevice, Answer::NoVolume, Answer::Busy, Answer::Failed, Answer::Keyed, Answer::Foreign];

    #[test]
    fn the_one_test() {
        let absent: alloc::vec::Vec<Answer> = ALL.iter().copied().filter(|a| is_absent(*a)).collect();
        assert_eq!(absent, [Answer::NoDevice, Answer::NoVolume]);
        assert_eq!(presence(Answer::Busy), Presence::Doubt { busy: true });
        assert_eq!(presence(Answer::Failed), Presence::Doubt { busy: false });
        assert_eq!(presence(Answer::Keyed), Presence::Doubt { busy: false });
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
        assert!(!s.ask_due(5_000, false)); // still no device: nothing to ask
        assert!(s.ask_due(5_001, true)); // the disk registered: the rebuild is due at once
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
    fn healthy_read_only_volume_reads_and_foreign_is_said_never_held() {
        let mut s = AclStore::new();
        assert_eq!(s.answer(0, Answer::Read, false), AclSaid::Rows { released: false }); // a read-only mount reads
        let mut f = AclStore::new();
        assert_eq!(f.answer(0, Answer::Foreign, false), AclSaid::Foreign);
        assert!(!f.held());
        assert!(!f.ask_due(10_000_000, true)); // never a hold forever, never re-asked
    }

    #[test]
    fn doubt_holds_is_re_asked_on_the_pacing_and_ends_by_itself() {
        let mut s = AclStore::new();
        assert_eq!(s.answer(100, Answer::Failed, false), AclSaid::Held { first: true, phase: Phase::Unreadable });
        assert!(s.held());
        assert!(!s.ask_due(500, true)); // the cadence: every 1000 ms once unreadable
        assert!(s.ask_due(1_100, true));
        assert_eq!(s.answer(1_100, Answer::Failed, false), AclSaid::Held { first: false, phase: Phase::Unreadable });
        assert_eq!(s.answer(2_100, Answer::Read, false), AclSaid::Rows { released: true });
        assert!(!s.held());
    }

    #[test]
    fn a_held_store_that_then_reads_no_volume_stays_held() {
        let mut s = AclStore::new();
        let _ = s.answer(0, Answer::Failed, true); // a located volume failed: the store exists
        assert!(matches!(s.answer(1_000, Answer::NoVolume, false), AclSaid::Held { first: false, .. }));
        assert!(s.held());
        // the review's F1: a busy (or one mount error) at boot proves nothing; the true "no volume" settles
        let mut b = AclStore::new();
        assert!(matches!(b.answer(0, Answer::Busy, false), AclSaid::Held { first: true, .. }));
        assert_eq!(b.answer(1, Answer::NoVolume, false), AclSaid::NoStore);
        assert!(!b.held());
        let mut e = AclStore::new();
        let _ = e.answer(0, Answer::Failed, false);
        assert_eq!(e.answer(1_000, Answer::NoVolume, false), AclSaid::NoStore);
        let mut r = AclStore::new();
        let _ = r.answer(0, Answer::Read, false);
        assert!(matches!(r.answer(1, Answer::NoVolume, false), AclSaid::Held { first: true, .. })); // read once: a later "none" is doubt
        let mut u = AclStore::new();
        let _ = u.answer(0, Answer::Failed, false);
        assert_eq!(u.answer(1_000, Answer::NoDevice, false), AclSaid::NoDevice); // an unplug: owed, the rebuild on replug
        assert!(u.ask_due(1_001, true));
    }

    #[test]
    fn busy_waits_inside_the_budget_then_is_unreadable() {
        let mut s = AclStore::new();
        assert_eq!(s.answer(0, Answer::Busy, false), AclSaid::Held { first: true, phase: Phase::Waiting });
        assert!(s.ask_due(1, true)); // every pass while waiting
        assert_eq!(s.answer(BUSY_BUDGET.ms, Answer::Busy, false), AclSaid::Held { first: false, phase: Phase::Unreadable });
        assert_eq!(s.answer(BUSY_BUDGET.ms + 1000, Answer::Read, false), AclSaid::Rows { released: true });
    }

    #[test]
    fn a_hold_is_exactly_as_wide_as_the_doubt() {
        let unknown = Target { governed: true, exists: true, has_row: false };
        assert!(hold_refuses(true, unknown));
        assert!(!hold_refuses(false, unknown)); // not held: never
        assert!(!hold_refuses(true, Target { has_row: true, ..unknown })); // owner known
        assert!(!hold_refuses(true, Target { exists: false, ..unknown })); // a new name, a directory
        assert!(!hold_refuses(true, Target { governed: false, ..unknown })); // another volume
    }

    // ── F2: every boot shape ──

    fn s(root: RootSeen, pass: bool, readers: &[Answer]) -> Settle {
        settle(SettleIn { walk_busy: false, root, pass_verdict: pass, readers })
    }

    #[test]
    fn fat_root_with_no_native_volume_or_a_rejected_partition_sector_is_settled() {
        // NoVolume covers the parser's NoSignature / Malformed / OutOfBounds (a superfloppy, an installer stick)
        assert_eq!(s(RootSeen::Bound { probe: Answer::NoVolume, other: Other::No }, true, &[]), Settle::Settled { native: false });
    }

    #[test]
    fn a_native_volume_on_the_boot_disk_is_native() {
        assert_eq!(s(RootSeen::Bound { probe: Answer::Read, other: Other::No }, true, &[]), Settle::Settled { native: true });
    }

    #[test]
    fn grant_readers_absent_settle_and_a_reader_that_did_not_start_is_doubt() {
        let fat = RootSeen::Bound { probe: Answer::NoVolume, other: Other::No };
        // nvme build with no controller (NoDevice), a blank namespace (NoVolume), an ahciroot build with no SSD root
        assert_eq!(s(fat, true, &[Answer::NoDevice, Answer::NoVolume]), Settle::Settled { native: false });
        // a declined SATA port / an NVMe controller not brought up
        assert_eq!(s(fat, true, &[Answer::NoVolume, Answer::Failed]), Settle::Doubt { busy: false, why: Why::DiskDidNotStart });
        assert_eq!(s(fat, true, &[Answer::Busy]), Settle::Doubt { busy: true, why: Why::Busy });
        assert_eq!(s(fat, true, &[Answer::Read]), Settle::Settled { native: true });
    }

    #[test]
    fn the_boot_disks_volume_that_did_not_bind_says_what_it_is() {
        assert_eq!(s(RootSeen::Bound { probe: Answer::Busy, other: Other::No }, true, &[]), Settle::Doubt { busy: true, why: Why::Busy });
        assert_eq!(s(RootSeen::Bound { probe: Answer::Failed, other: Other::No }, true, &[]), Settle::Doubt { busy: false, why: Why::SystemDisk });
        assert_eq!(s(RootSeen::Bound { probe: Answer::Foreign, other: Other::No }, true, &[]), Settle::Settled { native: false });
        assert_eq!(s(RootSeen::Bound { probe: Answer::Read, other: Other::Rides }, true, &[]), Settle::Doubt { busy: false, why: Why::TwoVolumes });
        assert_eq!(s(RootSeen::Bound { probe: Answer::Read, other: Other::Refused }, true, &[]), Settle::Doubt { busy: false, why: Why::OtherVolume });
        assert_eq!(s(RootSeen::Bound { probe: Answer::Read, other: Other::Policy }, true, &[]), Settle::Settled { native: false });
        assert_eq!(s(RootSeen::Bound { probe: Answer::Read, other: Other::Policy }, true, &[Answer::Failed]), Settle::Doubt { busy: false, why: Why::DiskDidNotStart });
        assert_eq!(s(RootSeen::Bound { probe: Answer::Read, other: Other::Policy }, true, &[Answer::Busy]), Settle::Doubt { busy: true, why: Why::Busy });
    }

    #[test]
    fn no_root_yet_waits_for_the_root_pass_and_never_escalates() {
        assert_eq!(s(RootSeen::NoneCurrent, false, &[]), Settle::Wait);
        assert_eq!(s(RootSeen::NoneCurrent, true, &[]), Settle::Settled { native: false });
        assert_eq!(s(RootSeen::Unknown, true, &[]), Settle::Wait);
        assert_eq!(settle(SettleIn { walk_busy: true, root: RootSeen::NoneCurrent, pass_verdict: true, readers: &[] }), Settle::Doubt { busy: true, why: Why::Busy });
    }
}
