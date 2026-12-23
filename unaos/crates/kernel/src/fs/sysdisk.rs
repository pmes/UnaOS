//! CHARTER: Kernel — fs-core
//!
//! SYSDISK (LEDGER SR10482, SR10494, SR10495) — which disks of this boot are the system's, one disk at a time.
//!
//! * A login image writes no disk that nobody chose. Chosen: the disk this kernel was found on, and the disk the accounts are
//!   on. Choosing one opens that one. Every other disk opens when a person is signed in, and stays open until it is taken out,
//!   so a Log Out does not cut a write in half.
//! * The kernel's own files (the pairing store, `UNAOS.LOG`) go through [`mount`]: the root's disk, else the accounts' disk,
//!   else they stay in memory. Never another disk, whoever is signed in.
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
    /// Disks a person wrote to while signed in: they stay open until they are taken out.
    opened: [Option<Is>; 16],
    next: usize,
}

static STATE: MaskedMutex<State> = MaskedMutex::new(State { root: None, accounts: None, saved: false, opened: [None; 16], next: 0 });
static DECIDED: AtomicBool = AtomicBool::new(false);
/// Moves with every disk that is chosen and every sign-in.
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

/// The accounts question is answered: accounts, a first account to make, or nobody's desktop.
pub fn decided() {
    DECIDED.store(true, Ordering::Release);
}

/// A person signed in: every disk in the computer opens to them.
pub fn signed_in() {
    crate::fs::removable::remount_held();
    moved();
}

fn session() -> bool {
    #[cfg(feature = "login")]
    return crate::fs::users::session_uid().is_some();
    #[cfg(not(feature = "login"))]
    false
}

fn chosen(d: Is) -> bool {
    let s = *STATE.lock();
    [s.root, s.accounts].iter().flatten().any(|o| same(o.is, d))
}

/// Nothing of this boot's disks is known to be the system's.
pub fn none_chosen() -> bool {
    let s = *STATE.lock();
    cfg!(feature = "login") && s.root.is_none() && s.accounts.is_none()
}

/// `src` is not the system's, and no person has written to it since it was put in.
pub fn left_out(src: BlockSource) -> bool {
    cfg!(feature = "login") && disk(src).is_some_and(|d| !chosen(d) && !STATE.lock().opened.contains(&Some(d)))
}

/// Is a FAT write to `src` refused now?
pub fn held(src: BlockSource) -> bool {
    if !left_out(src) {
        return false;
    }
    let person = session();
    if let (true, Some(d)) = (person, disk(src)) {
        let mut s = STATE.lock();
        let i = s.next % s.opened.len();
        (s.opened[i], s.next) = (Some(d), i + 1);
    }
    rule::held(rule::Disk { chosen: false, opened: false, removable: fat::removable(src) }, DECIDED.load(Ordering::Acquire), person)
}

/// May the UnaFS volume of `h` be opened now? Opening one may write (a queued reclaim).
pub fn may_bind(h: BlockHandle) -> bool {
    let src = || fat::ALL_SOURCES.iter().copied().find(|s| fat::handle_of(*s) == h);
    !cfg!(feature = "login") || session() || src().and_then(disk).is_some_and(chosen)
}

/// Changes whenever [`may_bind`] may allow more than before.
pub fn mark() -> u64 {
    EPOCH.load(Ordering::Acquire)
}

/// Where the kernel's own files go. `None`: nowhere now.
pub fn source() -> Option<BlockSource> {
    let s = *STATE.lock();
    match rule::home(s.root, s.accounts.filter(|_| s.saved)) {
        Some(o) => Some(o.src).filter(|src| disk(*src) == Some(o.is)),
        None if cfg!(feature = "login") => None,
        None => Some(BlockSource::Default),
    }
}

/// The disk of [`source`].
pub fn device() -> Option<BlockDeviceInfo> {
    source().and_then(fat::source_device)
}

/// The FAT volume the kernel's own files are on.
pub fn mount() -> Result<FatFs, FatError> {
    fat::mount_source(source().ok_or(FatError::NoDisk)?)
}

/// Must the flight recorder keep `UNAOS.LOG` in memory now? It asks again on its next pass.
pub fn log_waits() -> bool {
    waits(&LOG_HELD, "UNAOS.LOG")
}

/// Must the pairings stay in memory now? The store asks again on its next pass.
pub fn bonds_wait() -> bool {
    waits(&BONDS_HELD, "the pairing store")
}

fn waits(said: &AtomicBool, what: &str) -> bool {
    if !cfg!(feature = "login") || source().is_some() {
        return false;
    }
    if !said.swap(true, Ordering::AcqRel) {
        serial_println!("[boot] {} stays in memory: no disk of this boot is known to be the system's (SR10482) ::", what);
    }
    true
}

/// Did both writers ask, and were they held? The `nobodydesk` witness.
pub fn both_waited() -> (bool, bool) {
    (LOG_HELD.load(Ordering::Acquire), BONDS_HELD.load(Ordering::Acquire))
}
