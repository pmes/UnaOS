//! CHARTER: Kernel — fs-core
//!
//! SYSDISK (LEDGER SR10482, SR10494, SR10495, SR10496, SR10498) — which disks of this boot are the system's, one at a time.
//!
//! * A login image writes no disk that nobody chose. Chosen: the disk this kernel was found on, and the disk the accounts are
//!   on. Choosing one opens that one. Every other disk is open while a person is signed in, and closed again at Log Out, after
//!   what was written to it is finished ([`signed_out`]).
//! * The kernel's own files (the pairing store, `UNAOS.LOG`) go to the root's disk, else the accounts' disk, else they stay in
//!   memory. Never another disk, whoever is signed in. Each writer remembers the disk it is on ([`Follows`]): when the answer
//!   becomes another disk it starts over there, and never carries on where it was on the first one.
//! * An install writes its target below the FAT layer, or through `bootfat::fat_unlock`: both pass.
//!
//! The rule is `wholefile_core::sysdisk`'s; this file holds what it is asked about. A build without `login` has no such
//! question: its own files go to the root's disk once one is found, and to the global slot before that.

use crate::drivers::block::{BlockDeviceInfo, BlockHandle};
use crate::drivers::masklock::MaskedMutex;
use crate::fs::fat::{self, BlockSource, FatError, FatFs};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use wholefile_core::sysdisk as rule;

/// One disk while it stays in the computer. A USB disk is its attach number, so the next one in the same port is another disk.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Is {
    Usb(u64),
    Fixed(BlockSource, u64),
}

#[derive(Clone, Copy)]
struct Own {
    src: BlockSource,
    is: Is,
}

#[derive(Clone, Copy)]
struct State {
    root: Option<Own>,
    accounts: Option<Own>,
    /// The accounts are saved on that disk, as files of its FAT volume.
    saved: bool,
}

static STATE: MaskedMutex<State> = MaskedMutex::new(State { root: None, accounts: None, saved: false });
static DECIDED: AtomicBool = AtomicBool::new(false);
/// A person's disks are open: from the sign-in until the Log Out has finished what was written.
static OPEN: AtomicBool = AtomicBool::new(false);
/// Moves with every disk that is chosen, every sign-in and every Log Out.
static EPOCH: AtomicU64 = AtomicU64::new(0);
static LOG_HELD: AtomicBool = AtomicBool::new(false);
static BONDS_HELD: AtomicBool = AtomicBool::new(false);

pub const UNCHOSEN_VETO: &str = "this disk is not the system's and nobody is signed in (SR10482, SR10494)";

fn disk(src: BlockSource) -> Option<Is> {
    match fat::source_unit(src) {
        Some(u) => crate::fs::mountcache::usb_id(u as usize).map(|d| Is::Usb(d.attach)),
        None => fat::source_device(src).map(|d| Is::Fixed(src, d.num_blocks)),
    }
}

/// The global slot is a second name of a disk that has its own: told by the size, as `bootdisk::same_disk` does.
fn same(a: Is, b: Is) -> bool {
    match (a, b) {
        (Is::Fixed(x, n), Is::Fixed(y, m)) => n == m && (x == y || x == BlockSource::Default || y == BlockSource::Default),
        _ => a == b,
    }
}

fn moved() {
    EPOCH.fetch_add(1, Ordering::AcqRel);
    crate::fs::mountcache::changed(); // SR10485: a mount table built while disks were left out is built again
}

/// This kernel was found on `src`.
pub fn root(src: BlockSource) {
    let Some(is) = disk(src) else { return };
    let was = STATE.lock().root.replace(Own { src, is });
    if was.map(|o| o.is) != Some(is) {
        moved();
        crate::fs::removable::look_again(); // SR10512: a boot stick listed before it was known to be the root leaves the list
    }
}

/// The accounts were read from `src`, or are to be made there. `saved`: they are files of its FAT volume, and written.
pub fn accounts(src: BlockSource, saved: bool) {
    let Some(is) = disk(src) else { return };
    let mut s = STATE.lock();
    (s.accounts, s.saved) = (Some(Own { src, is }), saved);
    drop(s);
    moved();
}

/// The accounts question has a screen: accounts, a first account to make, nobody's desktop, or accounts that cannot be read.
pub fn decided() {
    DECIDED.store(true, Ordering::Release);
}

/// A person signed in: every disk in the computer opens to them.
pub fn signed_in() {
    OPEN.store(true, Ordering::Release);
    crate::fs::removable::remount_held();
    moved();
}

/// The person logged out and their programs have ended. What they wrote to a disk that is not the system's is finished, and the
/// disk is closed: nothing a person opened stays open for the next (SR10498). `false`: a disk could not be finished, and is left
/// marked for its check.
pub fn signed_out() -> bool {
    crate::fs::removable::settle();
    #[cfg(all(feature = "witness", any(target_arch = "aarch64", feature = "unafs")))]
    let old = gap::old_order();
    // Closed first, then let go: a read between the two would open the disk again, and it stayed open (SR11051).
    OPEN.store(false, Ordering::Release);
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    LEFT.store(!let_go(), Ordering::Release);
    #[cfg(all(feature = "witness", any(target_arch = "aarch64", feature = "unafs")))]
    gap::said(old);
    let whole = crate::fs::removable::unfinished() == 0;
    moved();
    whole
}

/// The disk could not be let go at Log Out: the pass of the disks ([`service`]) does it.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
static LEFT: AtomicBool = AtomicBool::new(false);

/// Let go of a mounted UnaFS disk that is not the system's. `false`: whoever holds the mount did not give it back in time.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn let_go() -> bool {
    #[cfg(feature = "witness")]
    let probed = gap::ON.load(Ordering::Acquire); // the probe's Log Out is that of a disk that is not the root
    #[cfg(not(feature = "witness"))]
    let probed = false;
    if crate::fs::sysleaf::active() && !probed {
        return true;
    }
    let t0 = crate::arch::ms();
    loop {
        match crate::fs::unafs::live_generation() {
            Some(None) => return true,
            Some(Some((h, _))) if ours(h) => return true,
            Some(Some(_)) => crate::fs::unafs::force_remount(), // it may give up on a busy mount: asked again
            None => {}
        }
        if crate::arch::ms().saturating_sub(t0) >= 2000 {
            serial_println!("[sysdisk] log out: the mount is busy, the disk is not closed yet; tried again");
            return false;
        }
        crate::arch::sched::yield_now();
    }
}

/// A pass of the disks: what a Log Out could not let go.
pub fn service() {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    if LEFT.load(Ordering::Acquire) && (session() || let_go()) {
        LEFT.store(false, Ordering::Release);
    }
}

/// Is the disk behind `h` the system's?
fn ours(h: BlockHandle) -> bool {
    #[cfg(all(feature = "witness", any(target_arch = "aarch64", feature = "unafs")))]
    if gap::ON.load(Ordering::Acquire) {
        return false;
    }
    of(h).is_some_and(chosen)
}

/// The probe of a Log Out (LEDGER SR11051), armed by `tests lockkeys`: for this one Log Out the mounted disk counts as one that is not
/// the system's, and it is read once in the gap. By the old order (let go, then closed) that read opens it again.
/// `:: SIGNOUTGAP: old=<open|closed> now=<open|closed> -> PASS|FAIL ::`
#[cfg(all(feature = "witness", any(target_arch = "aarch64", feature = "unafs")))]
pub mod gap {
    use super::*;
    pub static ON: AtomicBool = AtomicBool::new(false);

    fn read_then_open() -> bool {
        let _ = crate::fs::unafs::with_unafs_read(|fs| fs.resolve_path("/").is_ok());
        !matches!(crate::fs::unafs::live_generation(), Some(None))
    }

    pub(super) fn old_order() -> bool {
        ON.load(Ordering::Acquire) && {
            crate::fs::unafs::force_remount();
            read_then_open()
        }
    }

    pub(super) fn said(old: bool) {
        if ON.load(Ordering::Acquire) {
            let now = read_then_open();
            ON.store(false, Ordering::Release);
            let w = |open: bool| if open { "open" } else { "closed" };
            serial_println!(":: SIGNOUTGAP: old={} now={} -> {} ::", w(old), w(now), if old && !now { "PASS" } else { "FAIL" });
        }
    }
}

pub fn session() -> bool {
    #[cfg(feature = "login")]
    return OPEN.load(Ordering::Acquire) || crate::fs::users::session_uid().is_some();
    #[cfg(not(feature = "login"))]
    false
}

fn chosen(d: Is) -> bool {
    let s = *STATE.lock();
    [s.root, s.accounts].iter().flatten().any(|o| same(o.is, d))
}

fn of(h: BlockHandle) -> Option<Is> {
    fat::ALL_SOURCES.iter().copied().find(|s| fat::handle_of(*s) == h).and_then(disk)
}

/// Nothing of this boot's disks is known to be the system's.
pub fn none_chosen() -> bool {
    let s = *STATE.lock();
    cfg!(feature = "login") && s.root.is_none() && s.accounts.is_none()
}

/// `src` is not the system's.
pub fn left_out(src: BlockSource) -> bool {
    cfg!(feature = "login") && disk(src).is_some_and(|d| !chosen(d))
}

/// Is a FAT write to `src` refused now? Asking changes nothing.
pub fn held(src: BlockSource) -> bool {
    left_out(src) && rule::held(rule::Disk { chosen: false, removable: fat::removable(src) }, DECIDED.load(Ordering::Acquire), session())
}

/// May the UnaFS volume of `h` be opened now? Opening one may write (a queued reclaim).
pub fn may_bind(h: BlockHandle) -> bool {
    !cfg!(feature = "login") || session() || ours(h)
}

/// Changes whenever [`may_bind`] may allow more than before.
pub fn mark() -> u64 {
    EPOCH.load(Ordering::Acquire)
}

/// The disk for the kernel's own files, if it is in the computer.
fn own() -> Option<Own> {
    let s = *STATE.lock();
    let slot = || disk(BlockSource::Default).filter(|_| !cfg!(feature = "login")).map(|is| Own { src: BlockSource::Default, is });
    rule::home(s.root, s.accounts.filter(|_| s.saved)).or_else(slot).filter(|o| disk(o.src) == Some(o.is))
}

/// Where the kernel's own files go. `None`: nowhere now.
pub fn source() -> Option<BlockSource> {
    own().map(|o| o.src)
}

/// The disk one of the kernel's writers is on, and whether the root is a UnaFS one (the pairings are files of that root then).
/// The last field is the number of the move that put it there (never 0).
pub struct Follows(MaskedMutex<Option<(Own, bool, u64)>>);
static MOVES: AtomicU64 = AtomicU64::new(0);

/// The pairing store's disk.
pub static BONDS: Follows = Follows(MaskedMutex::new(None));
/// `UNAOS.LOG`'s disk.
pub static LOG: Follows = Follows(MaskedMutex::new(None));

impl Follows {
    /// Has the answer become another disk than the one this writer is on? The writer starts over: [`Follows::follow`].
    pub fn moved(&self) -> bool {
        let at = *self.0.lock();
        own().is_some_and(|o| at.map(|a| (a.0.is, a.1)) != Some((o.is, crate::fs::sysleaf::active())))
    }

    /// From here on this writer is on the disk [`source`] names. Is it another one than before (the first is not)?
    pub fn follow(&self) -> bool {
        let Some(o) = own().filter(|_| self.moved()) else { return false };
        let again = self.0.lock().replace((o, crate::fs::sysleaf::active(), MOVES.fetch_add(1, Ordering::AcqRel) + 1)).is_some();
        if again {
            serial_println!("[boot] the system's disk is source={} now: the kernel's own files go on there (SR10496) ::", o.src.name());
        }
        again
    }

    /// The disk this writer is on.
    pub fn device(&self) -> Option<BlockDeviceInfo> {
        let (o, ..) = (*self.0.lock())?;
        fat::source_device(o.src).filter(|_| disk(o.src) == Some(o.is))
    }

    /// Its FAT volume. Never another disk's.
    pub fn mount(&self) -> Result<FatFs, FatError> {
        let (o, ..) = (*self.0.lock()).filter(|(o, ..)| disk(o.src) == Some(o.is)).ok_or(FatError::NoDisk)?;
        fat::mount_source(o.src)
    }

    /// The number of the move that put this writer on its disk. 0: on none.
    pub fn stamp(&self) -> u64 {
        self.0.lock().map_or(0, |a| a.2)
    }

    /// [`Follows::mount`] for a place that was found under `stamp`; `Stale`: the writer has gone to another disk (F61, SR10511).
    pub fn mount_at(&self, stamp: u64) -> Result<FatFs, FatError> {
        let fs = self.mount()?;
        if self.stamp() == stamp { Ok(fs) } else { Err(FatError::Stale) }
    }

    /// Is `src` this writer's disk?
    pub fn on(&self, src: BlockSource) -> bool {
        let at = *self.0.lock();
        at.is_some_and(|(o, ..)| disk(src).is_some_and(|d| same(d, o.is)))
    }
}

/// The FAT volume the pairing store is on.
pub fn mount() -> Result<FatFs, FatError> {
    BONDS.mount()
}

/// Must the flight recorder keep `UNAOS.LOG` in memory now? It asks again on its next pass.
pub fn log_waits() -> bool {
    waits(&LOG_HELD, "UNAOS.LOG")
}

/// Must the pairings stay in memory now? The store asks again on its next pass, and saves once there is a disk for them. On a
/// UnaFS root they are files of the root. The global slot has no say in it (OWNFILESNOSLOT, SR10496).
pub fn bonds_wait() -> bool {
    !crate::fs::sysleaf::active() && waits(&BONDS_HELD, "the pairing store")
}

fn waits(said: &AtomicBool, what: &str) -> bool {
    if source().is_some() {
        return false;
    }
    if cfg!(feature = "login") && !said.swap(true, Ordering::AcqRel) {
        let why = if none_chosen() { "no disk of this boot is known to be the system's" } else { "the disk for it is not in the computer, or keeps no such file" };
        serial_println!("[boot] {} stays in memory: {} (SR10482) ::", what, why);
    }
    true
}

/// What the person at the shell is told about the system's disk (SR10499).
static TOLD: MaskedMutex<Option<&'static str>> = MaskedMutex::new(None);
pub fn tell(words: &'static str) {
    *TOLD.lock() = Some(words);
}
pub fn told() -> Option<&'static str> {
    *TOLD.lock()
}

/// Did both writers ask, and were they held? The `nobodydesk` witness.
pub fn both_waited() -> (bool, bool) {
    (LOG_HELD.load(Ordering::Acquire), BONDS_HELD.load(Ordering::Acquire))
}
