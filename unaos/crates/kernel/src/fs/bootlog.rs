//! CHARTER: Kernel — fs-core
//!
//! R99 / ROOTDISK2 (rmbp-ledger B401): the boot log leaves the boot FAT. The flight recorder's `UNAOS.LOG` reservation
//! (`flight_recorder::service`'s FAT path) is no longer taken on a build with UnaFS: [`divert`] owns the flush and
//! writes the recorder's own snapshot (the same ring, FLIGHTRING's on the merged tree — only the TARGET changes) to
//! `/var/log/boot-<n>.log` on the UnaFS root once one is bound; `<n>` is one past the newest there, and the oldest are
//! pruned to [`KEEP`]. Until a native root is bound the log stays in RAM; it never touches the FAT. The bench's capture
//! is the serial wire, unaffected.
//!
//! Wire: `:: FR: UNAOS.LOG not reserved — R99 …` once, then `[boot] log -> /var/log/boot-<n>.log … ::`.
//!
//! SMALLFIX8 (rmbp-ledger B516): flight 28's `[hid] stall census holder=usb-pump:flight-recorder n=12 worst_ms=483` is
//! THIS write — the whole snapshot (up to the recorder's 256 KiB `RING_CAP`) rewritten into one IRQ-masked UnaFS
//! transaction every [`EVERY`] passes of the `usb-pump`, the task that shares its core with the `hid-pump`: each flush
//! was up to 483 ms with no HID pass. On x86 the flush now runs on its own `bootlog-flush` task on a worker core that
//! is neither the render nor the service core (`smp::xhci_worker_cpu`, the Dock's Trash read's rule — UnaFS may take
//! the storage loan), paced at [`FLUSH_MS`]; the pump's step only starts it. With no such core it stays inline, as
//! before. Wire: `[boot] log flush on=worker cpu=<c> every_ms=<n>` once, then `[boot] log flushed n=1 captured=<b>
//! took_ms=<t> on=worker` for the first flush.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// Boot logs kept in `/var/log`.
pub const KEEP: u32 = 16;
const DIR: &str = "/var/log";
/// Main-loop passes between flush attempts (the recorder's own `FLUSH_EVERY_ITERS`).
const EVERY: usize = 4096;
/// SMALLFIX8: the worker's pace between flush attempts — the inline cadence's 4096 passes at the pump's ~1 ms nap.
#[cfg(all(feature = "unafs", target_arch = "x86_64"))]
const FLUSH_MS: u64 = 4096;
/// SMALLFIX8: the `bootlog-flush` task has been started (the pump's step returns at once after that).
#[cfg(all(feature = "unafs", target_arch = "x86_64"))]
static FLUSHER: AtomicBool = AtomicBool::new(false);

static SAID: AtomicBool = AtomicBool::new(false);
static ITERS: AtomicUsize = AtomicUsize::new(0);
static LAST_LEN: AtomicUsize = AtomicUsize::new(usize::MAX);
/// The chosen `<n>` (0 = not chosen yet).
static N: AtomicU32 = AtomicU32::new(0);
/// A flush that failed was said.
static FAILED: AtomicBool = AtomicBool::new(false);

fn num(name: &str) -> Option<u32> {
    name.strip_prefix("boot-")?.strip_suffix(".log")?.parse().ok()
}

fn choose(mt: &crate::fs::vfs::MountTable) -> Option<u32> {
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL};
    let _ = crate::fs::pathauth::stamp_trees_once(mt); // PATHAUTH3: a failure is said by the stamp; the kernel's own write goes on (a row-less marker is never trusted) // PATHAUTH2 (SR10257): /var and /var/log are the kernel's before it writes there
    if mt.stat("/var").is_err() {
        let _ = mt.create("/var", NodeKind::Dir, KERNEL_PRINCIPAL);
    }
    if mt.stat(DIR).is_err() {
        let _ = mt.create(DIR, NodeKind::Dir, KERNEL_PRINCIPAL);
    }
    let have: Vec<u32> = mt.read_dir(DIR).ok()?.iter().filter_map(|e| num(&e.name)).collect();
    let n = have.iter().copied().max().unwrap_or(0) + 1;
    for old in have.iter().filter(|k| **k + KEEP <= n) {
        let _ = mt.unlink(&alloc::format!("{}/boot-{}{}", DIR, old, ".log"), KERNEL_PRINCIPAL);
    }
    let path = alloc::format!("{}/boot-{}{}", DIR, n, ".log");
    mt.create(&path, NodeKind::File, KERNEL_PRINCIPAL).ok()?;
    serial_println!("[boot] log -> {} (R99: the boot log lives on UnaFS; kept={}) ::", path, KEEP);
    Some(n)
}

/// SR10508: is the root a FAT volume, so that the log is `UNAOS.LOG` on it? Asked of the mount table until it has a root, and
/// then kept; a UnaFS root found later takes the log back. A build without UnaFS has no other place.
pub fn fat_root() -> bool {
    static FAT: AtomicBool = AtomicBool::new(false);
    static ASKED: AtomicUsize = AtomicUsize::new(0);
    if !cfg!(feature = "unafs") {
        return true;
    }
    if crate::fs::sysleaf::active() || crate::fs::sysdisk::source().is_none() {
        return false;
    }
    if !FAT.load(Ordering::Acquire) && ASKED.fetch_add(1, Ordering::Relaxed) % (EVERY / 8) == 0 && table().volume_name("/").is_ok_and(|n| n == "boot") {
        FAT.store(true, Ordering::Release);
        serial_println!("[boot] the root is a FAT volume: the log is UNAOS.LOG on it (SR10508) ::");
    }
    FAT.load(Ordering::Acquire) && !crate::fs::sysleaf::active()
}

/// `flight_recorder::service`, after the FRGUARD verdict: `true` = this module owns the flush (the caller returns
/// before its FAT reservation). Every UnaFS build owns it — the FAT reservation is gone (R99).
pub fn divert(snapshot: fn() -> Option<(Vec<u8>, usize)>) -> bool {
    if !cfg!(feature = "unafs") {
        return false;
    }
    if !SAID.swap(true, Ordering::Relaxed) {
        serial_println!(":: FR: UNAOS.LOG not reserved — R99: the boot FAT is sacred; the boot log goes to /var/log/boot-<n>.log on UnaFS (RAM until the root is bound; on a FAT root to UNAOS.LOG, SR10508) ::");
    }
    #[cfg(all(feature = "unafs", target_arch = "x86_64"))]
    if off_pump(snapshot) {
        return true; // SMALLFIX8 (B516): the flush is the `bootlog-flush` worker's, off the hid pump's core
    }
    if ITERS.fetch_add(1, Ordering::Relaxed) % EVERY != 0 {
        return true;
    }
    flush(snapshot);
    true
}

/// SMALLFIX8: start the `bootlog-flush` task once on a worker core apart from the render, service and hid-pump cores;
/// `false` = no such core (the caller flushes inline, as before).
#[cfg(all(feature = "unafs", target_arch = "x86_64"))]
fn off_pump(snapshot: fn() -> Option<(Vec<u8>, usize)>) -> bool {
    if FLUSHER.load(Ordering::Acquire) {
        return true;
    }
    let Some(cpu) = crate::arch::smp::xhci_worker_cpu(0).filter(|&c| c != crate::hidstall::pump_cpu() && !CADENCE.load(Ordering::Acquire)) else { return false }; // BOOTLOGCARD (B549): the flightrec cadence owns the flush once claimed — divert flushes inline on the worker (LINE-NEUTRAL fold, code first)
    if FLUSHER.swap(true, Ordering::AcqRel) {
        return true;
    }
    serial_println!("[boot] log flush on=worker cpu={} every_ms={} (SMALLFIX8: the boot-log write leaves the hid pump's core) ::", cpu, FLUSH_MS);
    crate::arch::sched::spawn("bootlog-flush", flusher, snapshot as usize, cpu, crate::arch::sched::PRIO_NORMAL);
    true
}

/// `bootlog-flush`: one flush per [`FLUSH_MS`] for the session (a flush with nothing new returns at once); it
/// never exits.
#[cfg(all(feature = "unafs", target_arch = "x86_64"))]
fn flusher(snap: usize) {
    // SAFETY: `snap` is the `fn() -> Option<(Vec<u8>, usize)>` `off_pump` passed as its spawn argument, unchanged.
    let snapshot: fn() -> Option<(Vec<u8>, usize)> = unsafe { core::mem::transmute::<usize, fn() -> Option<(Vec<u8>, usize)>>(snap) };
    let mut said = false;
    loop {
        let t0 = crate::arch::ms();
        let before = LAST_LEN.load(Ordering::Relaxed);
        flush(snapshot);
        let after = LAST_LEN.load(Ordering::Relaxed);
        if !said && after != before && after != usize::MAX {
            said = true;
            serial_println!("[boot] log flushed n=1 captured={} took_ms={} on=worker (SMALLFIX8) ::", after, crate::arch::ms().saturating_sub(t0));
        }
        crate::arch::sched::sleep_ms(FLUSH_MS);
    }
}

/// The mount table, for the log's own questions.
fn table() -> crate::fs::vfs::MountTable {
    crate::shell::vfs_mount_table()
}

/// The most one save of the log writes, and the most the file holds before it begins again with the newest four pieces.
const PIECE: usize = 64 * 1024;
const FILE_MAX: u64 = 1024 * 1024;
/// How far the file is, and how much of what the ring ever took is in it. One flusher at a time uses them.
static AT: AtomicU64 = AtomicU64::new(0);
static SEEN: AtomicU64 = AtomicU64::new(0);

/// BOOTAPPEND (LEDGER SR11149): one flush adds to `/var/log/boot-<n>.log` what the ring took since the last one (`<n>` chosen on
/// the first), a piece at a time. The log is the least important write on the volume: it waits while saving is paused, and one that
/// fails is tried again at the next flush.
fn flush(snapshot: fn() -> Option<(Vec<u8>, usize)>) {
    if WRITER.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_ok() {
        flush_pieces(snapshot);
        WRITER.store(0, Ordering::Release);
    }
}

/// 0 = nobody writes the log, 1 = a flush does, 2 = a disk test keeps it from being written ([`Quiet`]).
static WRITER: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// LOGQUIET (LEDGER SR11149): the log is not written while this lives. A disk test makes the next command of ANY task slow or
/// lost, and times its own save: a flush of the log in between takes the fault, or its turn, from the test.
#[cfg(all(feature = "witness", target_arch = "x86_64"))]
pub struct Quiet(());

#[cfg(all(feature = "witness", target_arch = "x86_64"))]
impl Quiet {
    /// `None`: a flush under way did not end in 40 s (a save's 20, and an undo).
    pub fn new() -> Option<Quiet> {
        let t0 = crate::arch::ms();
        while WRITER.compare_exchange(0, 2, Ordering::AcqRel, Ordering::Acquire).is_err() {
            if crate::arch::ms().saturating_sub(t0) > 40_000 {
                return None;
            }
            crate::arch::sched::sleep_ms(20);
        }
        Some(Quiet(()))
    }
}

#[cfg(all(feature = "witness", target_arch = "x86_64"))]
impl Drop for Quiet {
    fn drop(&mut self) {
        WRITER.store(0, Ordering::Release);
    }
}

fn flush_pieces(snapshot: fn() -> Option<(Vec<u8>, usize)>) {
    let mt = table();
    if !mt.volume_name("/").map(|n| n == "native").unwrap_or(false) {
        return;
    }
    let Some(total) = crate::boot_ring::total() else { return };
    if total as usize == LAST_LEN.load(Ordering::Relaxed) || paused() {
        return;
    }
    let n = match N.load(Ordering::Relaxed) {
        0 => match choose(&mt) {
            Some(n) => {
                N.store(n, Ordering::Relaxed);
                n
            }
            None => return not_now(&alloc::format!("{} could not be made", DIR)),
        },
        n => n,
    };
    let path: String = alloc::format!("{}/boot-{}{}", DIR, n, ".log");
    let k = crate::fs::vfs::KERNEL_PRINCIPAL;
    if AT.load(Ordering::Relaxed) == 0 {
        // The two lines that name the boot and the file; the log follows them.
        let Some((image, _)) = snapshot() else { return };
        let head = image.split_inclusive(|&b| b == b'\n').take(2).map(|l| l.len()).sum::<usize>();
        if let Err(e) = mt.write(&path, 0, &image[..head], k) {
            return not_now(&alloc::format!("{:?}", e));
        }
        AT.store(head as u64, Ordering::Relaxed);
    }
    while SEEN.load(Ordering::Relaxed) < total {
        let seen = SEEN.load(Ordering::Relaxed);
        if AT.load(Ordering::Relaxed) >= FILE_MAX {
            if let Err(e) = mt.truncate(&path, 0, k) {
                return not_now(&alloc::format!("{:?}", e));
            }
            AT.store(0, Ordering::Relaxed);
            SEEN.store(total.saturating_sub(4 * PIECE as u64), Ordering::Relaxed);
            return; // the next flush begins it again
        }
        let Some((from, mut piece)) = crate::boot_ring::since(seen, PIECE) else { return };
        if piece.is_empty() {
            break;
        }
        let took = from + piece.len() as u64;
        if from > seen {
            let mut note = alloc::format!("\n:: FLIGHTRING: ---- {} byte(s) rolled out before they were saved ---- ::\n", from - seen).into_bytes();
            note.append(&mut piece);
            piece = note;
        }
        let at = AT.load(Ordering::Relaxed);
        if let Err(e) = mt.write(&path, at, &piece, k) {
            return not_now(&alloc::format!("{:?}", e));
        }
        AT.store(at + piece.len() as u64, Ordering::Relaxed);
        SEEN.store(took, Ordering::Relaxed);
    }
    LAST_LEN.store(total as usize, Ordering::Relaxed);
    #[cfg(feature = "unafs")]
    written_once(&path, AT.load(Ordering::Relaxed) as usize); // BOOTLOGCARD (B549): the one written witness
}

fn paused() -> bool {
    #[cfg(feature = "unafs")]
    return crate::fs::unafs::writeheal::shut();
    #[cfg(not(feature = "unafs"))]
    false
}

/// The log could not be written now (said once).
fn not_now(why: &str) {
    if !FAILED.swap(true, Ordering::Relaxed) {
        serial_println!("[boot] log not saved now: {} (it stays in RAM and is tried again) ::", why);
    }
}

/// SESSIONWEDGE (rmbp-ledger B525, `tests sessionwedge`): the `bootlog-flush` task was started (SMALLFIX8). It runs on
/// `xhci_worker_cpu(0)` — in the Exclusive tier the SAME core as `worker_cpu(0)`, where `smc-batt` and the witness tasks
/// live — so its IRQ-masked UnaFS write is a stall of that whole core, and the verb names it among the armed.
#[cfg(all(feature = "unafs", target_arch = "x86_64"))]
pub fn flusher_armed() -> bool {
    FLUSHER.load(Ordering::Relaxed)
}

// ── BOOTLOGCARD (rmbp-ledger B549) — the boot log on a card-only boot. FILE-TAIL append. ───────────────────────────────
//
// THE HOLE (B541 PUMPHOLE's "needs your call"): `divert` is reached only from `flight_recorder::service` BELOW its
// `block::info().is_none()` early return; on an internal-card-only boot the global slot stays empty all session, so the
// boot log was never written to `/var/log/boot-<n>.log` though `/` is the native UnaFS root. THE MOVE: that early return
// now calls `worker::card_bootlog`, which runs only on the `flightrec` worker (B541's `worker::hand`) and lands here —
// the same [`flush`] (native-root check, `choose`, rotation to [`KEEP`]) at the worker's cadence, every [`EVERY`] body
// passes, never on the pump's core and never through the FAT path. When the `bootlog-flush` task (SMALLFIX8) already
// owns the flush (a storage boot), this does nothing; once this cadence is claimed, `off_pump` declines to spawn a
// second flusher, so one writer owns `/var/log/boot-<n>.log`. Wire: `[boot] log flush on=flightrec every_passes=<n>`
// once, then `[boot] log path=/var/log/boot-<n>.log volume=unafs bytes=<n> -> written` on the first successful write.

/// BOOTLOGCARD: the `flightrec` worker's cadence owns the flush (the card-only boot).
#[cfg(feature = "unafs")]
static CADENCE: AtomicBool = AtomicBool::new(false);

/// BOOTLOGCARD: `flight_recorder::worker::card_bootlog` (on the `flightrec` worker only): one cadence step of the flush.
#[cfg(feature = "unafs")]
pub fn divert_on_worker(snapshot: fn() -> Option<(Vec<u8>, usize)>) {
    #[cfg(target_arch = "x86_64")]
    if FLUSHER.load(Ordering::Acquire) {
        return; // the `bootlog-flush` task (SMALLFIX8) already owns the flush
    }
    if !CADENCE.swap(true, Ordering::AcqRel) {
        serial_println!("[boot] log flush on=flightrec every_passes={} (BOOTLOGCARD: no global slot — the flightrec worker writes the boot log to UnaFS, never the FAT) ::", EVERY);
    }
    if ITERS.fetch_add(1, Ordering::Relaxed) % EVERY != 0 {
        return;
    }
    flush(snapshot);
}

/// BOOTLOGCARD: the first successful write of `/var/log/boot-<n>.log`, said once (any path: worker cadence, the
/// `bootlog-flush` task, or inline).
#[cfg(feature = "unafs")]
fn written_once(path: &str, bytes: usize) {
    static WROTE: AtomicBool = AtomicBool::new(false);
    if !WROTE.swap(true, Ordering::Relaxed) {
        serial_println!("[boot] log path={} volume=unafs bytes={} -> written ::", path, bytes);
    }
}
