// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! FLIGHT-RECORDER (x86) — capture the serial boot log into a bounded in-kernel ring and flush it to
//! `UNAOS.LOG` on the FAT boot volume, so a consumer who boots the shareable `vm-image` in stock
//! QEMU/UTM/VirtualBox/VMware (with NO UnaOS harness flags, hence no serial capture) can copy the
//! whole boot log off the image afterward and send it back.
//!
//! Two halves, both x86-only:
//!   * **capture** — a THIRD additive tap on the single x86 serial print seam
//!     (`arch/x86_64/serial.rs::_print`), alongside `ftdi::mirror` and `selftest::capture`. It copies
//!     the exact formatted line bytes into a fixed static byte ring. Alloc-free, `try_lock` only, never
//!     blocks, drops (counting) on lock contention or when the ring is full — so it is safe from the
//!     IRQ-masked print context and never perturbs what is printed. **On by default** (no knob): the
//!     capture is a bounded memcpy under a `try_lock`, and the whole point is that a consumer gets the
//!     log with zero flags. The ring holds the EARLIEST bytes (the boot banner + self-tests), which is
//!     what the log is for, and stops (counting dropped bytes) once full rather than evicting the head.
//!   * **flush** — `service()` runs from the x86 main loop (right after `fat::probe_once`). Once a
//!     block device is up it mounts the FAT volume and writes the ring to `/UNAOS.LOG` via the SAME
//!     public `fat.rs` entry points the shell's `write` command uses (call-never-edit; creating a file
//!     in an existing FAT volume is not a format change). Write-through and bounded (a stalled USB
//!     write is `FatError::Io`, never a hang). Failures are honest-and-silent: one witness line, never
//!     a panic, never a block on boot. Re-flushes when the ring has grown since the last successful
//!     write, rate-limited so late lines still reach the disk before a hard power-off.
//!
//! # SINGLE FAT WRITER (2026-07-26) — why the flush RESERVES the file once and then writes IN PLACE
//!
//! The flush used to re-create `UNAOS.LOG` on every pass: `delete_located` (free ~32 clusters) +
//! `create_in_root` (a root-directory-sector RMW) + `write_grow` (re-allocate + re-chain those
//! clusters). That made the BSP main loop a SECOND, unsynchronized FAT/directory mutator running
//! concurrently with the demo chain's writers on the AP cores (the U10/U10c/U10d op drains, the shell,
//! the storage service task). `fs/fat.rs`'s `with_fat_lock` / `with_dir_lock` are deliberately INERT on
//! x86 (masking IRQs across the `hlt`-driven xHCI BOT pump would hang the core — see their doc
//! comments), so nothing serialized the two: A/B-proven cross-linked chains (`GROW.BIN` chain length
//! 5/6 where 2 was expected) and delete-witness first-free snapshots stolen mid-verdict; recorder
//! stubbed out -> 0/3 FAIL, recorder on -> 3/3 FAIL.
//!
//! The fix removes the recorder from the set of FAT mutators entirely, instead of trying to serialize
//! two of them:
//!
//!   1. **RESERVE, once.** On the FIRST main-loop pass where a block device is present, the recorder
//!      makes `UNAOS.LOG` exist at a FIXED `RESERVE_BYTES` size (create + one `write_grow` of zeros,
//!      or reuse an already-large-enough entry from a previous boot untouched, then stamp its head in
//!      place so a reader can tell which boot claimed it — FRSTAMP, see `boot_stamp`). This is the recorder's
//!      ONLY lifetime FAT/directory mutation, and it is exclusive BY CONSTRUCTION, not by luck: it runs
//!      on the BSP, in the main loop, at a call site that PRECEDES every fixture/launcher spawn in the
//!      same iteration (`main.rs`: `flight_recorder::service()` sits above `u2_probe_once()` and the
//!      whole `U*_probe_once` chain at both loop sites), and every other x86 FAT writer is gated on the
//!      same `block::info()` that has only just become `Some`. No other writer can exist yet.
//!   2. **Write IN PLACE, forever after.** Every later flush is a single `FatFs::write_at` over the
//!      reserved chain: strictly bounded to clusters already in the file, never allocating or freeing a
//!      cluster, never writing a FAT entry, never touching a directory sector (`fat.rs:1225` contract).
//!      It therefore cannot interact with any other writer at all — not the demo chain, not the shell,
//!      not the storage service task — under EITHER knob state.
//!
//! This is deliberately NOT "route the recorder through the `irqstorage` storage service task": that
//! would only remove the race when `irqstorage` is ON, and the demo-chain writers (the `witness`-gated
//! U10x drains) are a real second writer with the knob OFF too — which is precisely the configuration
//! of the gate that was failing 3/3 (`UNAOS_HUBSTORAGE=1 ./arroyo test-fat sf 300`). The reserve-then-
//! write-in-place shape is knob-agnostic and strictly stronger: after bootstrap the recorder is not a
//! FAT writer at all, so there is nothing left to serialize.
//!
//! Cost of the shape: `UNAOS.LOG` is always `RESERVE_BYTES` on disk, with the captured log as its
//! prefix, an explicit end-of-log marker line, and zero padding after it. The reserve is one bounded
//! `RESERVE_BYTES` (256 KiB + slack) zero-fill at boot — bigger than the old per-4096-iteration
//! flush, but still one bounded write on the reserve pass only.

use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};

/// Ring capacity. 64 KiB held "a full vm-image boot" when that claim was written, but the FTDI
/// module's own measured bench boots record 65 731 pre-console bytes on the SAME stream — and this
/// ring drops NEWEST when full, so the tail of the boot (the kepler block, the GPACE/BPACE
/// ledgers) is precisely what a too-small ring loses. 256 KiB matches the FTDI capture ring
/// (GR15) and absorbs the `logts` prefix overhead (+12 bytes/line). A fixed static (BSS) — no heap.
const RING_CAP: usize = 256 * 1024;

/// FLIGHTRING (B400): the ring itself moved to `boot_ring.rs` (arch-neutral: a 64 KiB pinned head + a rolling ring
/// of the newest bytes, sized from memory at the first main-loop service). This file keeps the `UNAOS.LOG` flush;
/// `RING_CAP` is now the FILE's body budget (the reservation is unchanged — no new FAT mutation).
///
/// The serial seam's tap (`arch/x86_64/serial.rs` calls it): see `boot_ring::capture`.
pub fn capture(args: fmt::Arguments) {
    crate::boot_ring::capture(args);
}

/// Lines staged for the log but not yet copied into the ring.
pub fn staged_in_flight() -> u64 {
    crate::boot_ring::staged_in_flight()
}

/// Bytes ever captured (for the flush's grow-detection). `None` if the ring is momentarily locked.
fn captured_len() -> Option<usize> {
    crate::boot_ring::total().map(|t| t as usize)
}

/// Snapshot the captured bytes into a heap `Vec` (the flush runs at IF=1 in the main loop, so alloc
/// is fine), releasing the ring lock before the slow block I/O of the write. Returns the file bytes
/// AND the captured length under the SAME lock, so the caller records exactly what it wrote — never
/// a truncated snapshot marked as a full flush. `None` if the ring is momentarily locked (retry).
/// The `dropped` trailer keeps a full-ring log self-describing.
fn snapshot() -> Option<(alloc::vec::Vec<u8>, usize)> {
    // FLIGHTRING (B400): the body is the ring's view clipped to `RING_CAP` — the pinned head, a marker naming what
    // was left out, and the newest whole lines that fit (`boot_ring::file_image`).
    let (body, total) = crate::boot_ring::file_image(RING_CAP)?;
    let mut out = alloc::vec::Vec::with_capacity(body.len() + 256);
    // FRSTAMP: the boot-identity line is FIRST, at offset 0, so the flush's own bytes supersede the
    // `state=reserved` stamp this boot wrote at reservation time (see `boot_stamp`).
    out.extend_from_slice(boot_stamp(REUSED.load(Ordering::Relaxed), true).as_bytes());
    // A self-identifying header IN THE FILE only (never emitted on the live serial stream).
    out.extend_from_slice(b":: UnaOS flight-recorder boot log (UNAOS.LOG) ::\n");
    out.extend_from_slice(&body);
    // An explicit end-of-log marker: the file is a FIXED-SIZE reservation, the bytes after this line are padding.
    let end = alloc::format!(
        "\n:: FLIGHTREC: end of log ({} captured byte(s); the remainder of this {}-byte file is reserved padding) ::\n",
        total,
        RESERVE_BYTES
    );
    out.extend_from_slice(end.as_bytes());
    Some((out, total as usize))
}

const LOG_NAME: &str = "UNAOS.LOG";
/// Re-flush throttle: only re-write the log every N main-loop iterations even when it has grown, so a
/// steadily-printing kernel does not churn the FAT. Boot is bounded, so this mostly bounds the tail.
const FLUSH_EVERY_ITERS: u32 = 4096;

/// The FIXED on-disk size `UNAOS.LOG` is reserved at. Must hold the self-identifying header + the whole
/// `RING_CAP` ring + the `dropped` note + the end-of-log marker, so a full ring never needs the file to
/// grow — a grow would be a FAT mutation, and the whole point of the reservation is that the recorder
/// performs exactly ONE of those, at boot, when it is provably the only writer. 512 bytes of slack over
/// `RING_CAP` covers the four fixed-form header/trailer lines (the FRSTAMP boot-identity line, the
/// self-identifying header, the `dropped` note and the end-of-log marker — under ~360 bytes even with
/// 20-digit counter values) with room to spare.
const RESERVE_BYTES: usize = RING_CAP + 512;

/// Bootstrap state for the reservation. `0` = not attempted, `1` = reserved (`LOG_FIRST`/`LOG_SIZE` are
/// live and flushes may write in place), `2` = permanently failed (no FAT volume, or an I/O/space error
/// — never retried, so a broken volume is never churned).
static RESERVED: AtomicU8 = AtomicU8::new(0);
/// The reserved file's chain head + on-disk size, published by the bootstrap and read by every flush.
/// Both are stable for the boot: `write_at` never changes either.
static LOG_AT: crate::drivers::masklock::MaskedMutex<(u32, u32, u64)> = crate::drivers::masklock::MaskedMutex::new((0, 0, 0)); /* first cluster, size, and the move of [`sysdisk::LOG`] they were found under: one lock, so a flush never takes one disk's place to another (F61, SR10511) */ pub fn holds(src: crate::fs::fat::BlockSource, first: u32) -> bool { let at = LOG_AT.lock().0; at >= 2 && at == first && crate::fs::sysdisk::LOG.on(src) } // FATREPLACE (SR10253): the log's remembered chain head, so a whole-file replace refuses to swap it (LINE-NEUTRAL fold)
/// Whether the next flush is the FIRST one over the reservation AND that reservation REUSED a file
/// from a previous boot, so the first flush must pad out to `RESERVE_BYTES` to clear the stale tail.
/// Later flushes write only their (monotonically longer) prefix, which overwrites the previous
/// flush's end marker.
///
/// FRWRITE (2026-07-26): this used to default to `true`, so EVERY boot's first flush wrote the whole
/// `RESERVE_BYTES` — including the boots where `reserve_log` had *just* zero-filled the entire file
/// itself. On x86 a block write is one 512-byte WRITE(10) (`block.rs:277` passes `blocks = 1` into a
/// 512-byte `scsi_data_buffer`), and `fat.rs::write_at` read-modify-writes every touched sector, so
/// that redundant pad cost ~129 READ(10)s + ~129 WRITE(10)s — a doubling of the recorder's boot I/O
/// spent overwriting known zeros with zeros. The pad is only ever needed in the ONE case that leaves
/// a stale tail: reusing an already-large-enough file. `reserve_log` now says which case it took.
static PAD_NEXT: AtomicBool = AtomicBool::new(false);
/// The same `reused` verdict, kept for the whole boot so the FRSTAMP line can carry it. `PAD_NEXT`
/// cannot serve: it is consumed (swapped false) by the first flush, which is exactly the flush whose
/// header has to say which case the reservation took.
static REUSED: AtomicBool = AtomicBool::new(false);

// ===================== FRVOL (GR21) — the recorder's volume is latched at reserve =====================
//
// `LOG_FIRST` / `LOG_SIZE` name a cluster chain and a byte count. They do not name a DISK. Every flush
// re-derives the disk from `fat::mount()`, which is hardcoded to `BlockSource::Default` (`fs/fat.rs`),
// i.e. whatever device occupies the global `BLOCK_DEVICE` slot at that instant — and on x86 that slot
// can change occupant while the kernel runs, because `publish_usb_geometry` claims it on every USB
// storage enumeration including a hot-plug. So "cluster 2, 262 656 bytes" can be resolved against one
// medium at reservation time and a DIFFERENT medium one flush later, with every offset still in range
// and every write reporting PASS. That is not a hypothetical: Boot AI-2 wrote the recorder's file onto
// a card the operator had inserted to read.
//
// The block-layer guard (`block::default_writable`, FRGUARD) refuses the WRITE in the case it can see.
// This latch is the recorder's own half and it is independent of it: it binds the reservation to the
// identity of the volume it ran on, and every later flush must land on THAT volume or be refused. Two
// identities are kept because each closes what the other cannot:
//
//   * the FAT volume fingerprint `(BS_VolID, count_of_clusters)` — `FatFs::volume_fingerprint`, the same
//     pair the aarch64 UNAFS.ATR ACL store binds to. It survives a re-enumeration of the same physical
//     card (a re-plug changes the xHCI slot id but not the serial), so a legitimate replug is not a
//     refusal;
//   * the block device geometry `num_blocks` PLUS the INQUIRY vendor/product strings — these catch a
//     second volume that happens to carry the same serial (a byte-for-byte image written to another
//     card), which the FAT fingerprint alone cannot tell apart. The INQUIRY strings cost nothing:
//     they are already in `BlockDeviceInfo`, and a re-plug of the same device reports them unchanged.
//
// RESIDUAL, stated rather than papered over: two cards of the SAME size in the SAME model of reader,
// written from the SAME staged image, are identical in every one of these fields. That is routine
// bench practice, so it is not a theoretical collision. The latch catches a DIFFERENT volume; it does
// not catch a DUPLICATE one. Closing that needs an identity the medium cannot clone, which nothing in
// this tree currently carries across the boundary.
//
// Both are captured inside `reserve_log`, from the very mount the reservation mutates, so there is no
// window between "which volume did we reserve on" and "which volume did we record". A mismatch is a
// REFUSAL with a witness naming both — never a silent retarget, and never a write.
static LOG_VOL_LATCHED: AtomicBool = AtomicBool::new(false);
static LOG_VOL_ID: AtomicU32 = AtomicU32::new(0);
static LOG_VOL_CLUSTERS: AtomicU32 = AtomicU32::new(0);
static LOG_VOL_BLOCKS: AtomicU64 = AtomicU64::new(0);
/// The INQUIRY vendor+product bytes of the device the reservation ran on, packed as one 64-bit FNV-1a
/// digest. A digest rather than the 24 raw bytes because this is compared, never displayed, and an
/// atomic keeps the whole check lock-free on the flush path.
static LOG_VOL_INQ: AtomicU64 = AtomicU64::new(0);
/// One-shot latch for the mismatch witness, so a throttled-but-repeating flush names it once.
static LOG_VOL_REFUSED: AtomicBool = AtomicBool::new(false);

/// FRVOL: FNV-1a over the INQUIRY vendor+product strings of the current `Default` device. 0 when no
/// device is registered — which `volume_matches` treats as a mismatch against any latched non-zero
/// digest, the fail-closed direction.
fn default_inquiry_digest() -> u64 {
    let Some(d) = crate::fs::sysdisk::LOG.device() else {
        return 0;
    };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in d.vendor.iter().chain(d.product.iter()) {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// FRVOL: bind the recorder to `fs` — the volume the reservation is about to mutate. Called from
/// `reserve_log` immediately after its mount succeeds and BEFORE any directory or FAT byte is touched,
/// so even a reservation that fails half way has already recorded which medium it was working on.
fn latch_volume(fs: &crate::fs::fat::FatFs) {
    let (vol_id, clusters) = fs.volume_fingerprint();
    LOG_VOL_ID.store(vol_id, Ordering::Relaxed);
    LOG_VOL_CLUSTERS.store(clusters, Ordering::Relaxed);
    LOG_VOL_BLOCKS.store(
        crate::fs::sysdisk::LOG.device().map(|d| d.num_blocks).unwrap_or(0),
        Ordering::Relaxed,
    );
    LOG_VOL_INQ.store(default_inquiry_digest(), Ordering::Relaxed);
    LOG_VOL_LATCHED.store(true, Ordering::Release);
}

/// FRVOL: is `fs` the volume the reservation ran on? `true` when nothing is latched yet (the reserve
/// pass itself, which is what does the latching) so the check adds no ordering requirement of its own.
/// Refusing on a mismatch is the whole point: the alternative is writing this boot's log over 262 656
/// bytes of somebody else's medium at offsets that are all perfectly in range.
fn volume_matches(fs: &crate::fs::fat::FatFs) -> bool {
    if !LOG_VOL_LATCHED.load(Ordering::Acquire) {
        return true;
    }
    let (vol_id, clusters) = fs.volume_fingerprint();
    let blocks = crate::fs::sysdisk::LOG.device().map(|d| d.num_blocks).unwrap_or(0);
    vol_id == LOG_VOL_ID.load(Ordering::Relaxed)
        && clusters == LOG_VOL_CLUSTERS.load(Ordering::Relaxed)
        && blocks == LOG_VOL_BLOCKS.load(Ordering::Relaxed)
        && default_inquiry_digest() == LOG_VOL_INQ.load(Ordering::Relaxed)
}

/// FRVOL: the refusal witness. Names BOTH volumes, because "the recorder refused" is only falsifiable
/// if a reader can see which medium it was reserved on and which one `Default` resolves to now.
fn refuse_foreign_volume(fs: &crate::fs::fat::FatFs) -> crate::fs::fat::FatError {
    if !LOG_VOL_REFUSED.swap(true, Ordering::Relaxed) {
        let (vol_id, clusters) = fs.volume_fingerprint();
        let blocks = crate::fs::sysdisk::LOG.device().map(|d| d.num_blocks).unwrap_or(0);
        serial_println!(
            ":: FR: flush REFUSED — {} was reserved on volume id={:#010x} clusters={} blocks={}, but \
             the system's disk is now volume id={:#010x} clusters={} blocks={}; the boot \
             volume changed under the recorder and it does not follow (first, once) ::",
            LOG_NAME,
            LOG_VOL_ID.load(Ordering::Relaxed),
            LOG_VOL_CLUSTERS.load(Ordering::Relaxed),
            LOG_VOL_BLOCKS.load(Ordering::Relaxed),
            vol_id,
            clusters,
            blocks
        );
    }
    crate::fs::fat::FatError::Unsupported
}

/// FRSTAMP — the file's FIRST line: which boot owns these bytes.
///
/// The stale-log trap this closes: `reserve_log`'s reuse case leaves a previous boot's `UNAOS.LOG`
/// byte-identical on disk, and a boot that dies before its first flush therefore hands the reader a
/// complete, plausible, WRONG log with no way to tell — the reader was left cross-matching `hz=` out
/// of the body by hand. So the reservation itself now stamps the file, and the stamp names the state
/// it was written in:
///
///   * `state=reserved` — written the instant the file was claimed, before any capture reached it.
///     The bytes BELOW it are not this boot's log (in the reuse case they are the previous boot's).
///   * `state=flushed` — written by [`snapshot`] as the first line of a real flush. The bytes below
///     it are this boot's capture.
///
/// The guarantee begins AT RESERVATION, not at power-on: a boot that dies before storage comes up
/// never reaches `service()`'s reserve pass and leaves the previous boot's file wholly intact —
/// including its `state=flushed` stamp, which then truthfully describes a PREVIOUS boot. A file-only
/// reader cannot detect that window from the file alone; cross-matching `hz=`/body content against
/// an independent record (the FTDI capture) remains the check for it. What the stamp closes is the
/// stale-file trap for every boot that got as far as claiming the file.
///
/// The boot identity is `hz` (the ledger's counter rate, from `bootpace::origin_hz`) plus `cy` (the
/// raw free-running counter at the moment of the stamp — monotonic within a boot, unrelated across
/// boots). `hz=0` means the timebase was not calibrated yet; it is printed as 0 and `cy` stays raw
/// ticks, because a fabricated millisecond here is exactly the kind of number a later reader would
/// trust. Two boots of the same image differ in `cy` even when `hz` is identical.
fn boot_stamp(reused: bool, flushed: bool) -> alloc::string::String {
    alloc::format!(
        ":: FR-BOOT: hz={} cy={} reused={} state={} ::\n",
        crate::bootpace::origin_hz(),
        crate::arch::now_cycles(),
        reused,
        if flushed { "flushed" } else { "reserved" }
    )
}

/// Write the `state=reserved` stamp over the head of the freshly reserved file.
///
/// IN PLACE (`write_at` over the already-reserved chain), so this is NOT a FAT mutation and the
/// single-FAT-writer invariant of the module doc is untouched — the reservation remains the
/// recorder's only lifetime FAT/directory mutation. Cost is the one sector the stamp lands in.
///
/// In the reuse case the stamp is followed by a note line and NOTHING ELSE: the previous boot's
/// remaining bytes are deliberately left in place rather than zeroed. If this boot never flushes,
/// that older log is the only evidence on the volume, and the two lines above it are enough to stop
/// a reader from mistaking it for this boot's.
fn stamp_reservation(reused: bool) -> Result<usize, crate::fs::fat::FatError> {
    let mut head = boot_stamp(reused, false);
    if reused {
        head.push_str(
            ":: FR: the bytes below are a PREVIOUS boot's log (its head overwritten by this stamp) until this boot's first flush replaces them ::\n",
        );
    }
    write_log(head.as_bytes())
}

/// The recorder's ONE lifetime FAT/directory mutation: make `/UNAOS.LOG` exist at exactly
/// `RESERVE_BYTES`. Returns `(first_cluster, on-disk size, reused)`, where `reused` is true only in
/// the first case below — the one that leaves a PREVIOUS boot's bytes on disk and therefore obliges
/// the first flush to pad (see `PAD_NEXT`). In the other two cases this call has just zero-filled the
/// whole file, so padding it again would be ~1026 redundant single-sector BOT transactions.
///
/// Three cases:
///   * already present and already big enough (a previous boot of the same image) — reuse it UNTOUCHED,
///     zero mutation at all (the caller then stamps its head in place; see [`stamp_reservation`]);
///   * present but too small / chainless (an old short log) — `delete_located` + `create_in_root` +
///     one `write_grow` of zeros;
///   * absent — `create_in_root` + one `write_grow` of zeros.
///
/// A directory under the name is a permanent failure (`IsDirectory`) — never delete it.
fn reserve_log() -> Result<(u32, u32, bool), crate::fs::fat::FatError> {
    use crate::fs::fat::FatError;
    let _vl = crate::fs::sysdisk::source().map(|s| crate::fs::fat::replace::vol_lock("log", s).ok_or(FatError::Busy)).transpose()?; // SR10508: this may run beside other writers now
    let fs = crate::fs::sysdisk::LOG.mount()?; // SR10495: the disk the system chose, never whatever is in the global slot
    if fs.write_veto().is_some() {
        return Err(FatError::Io); // SR10504: nothing is tried on a disk that takes no writes; `service` says which
    }
    // FRVOL (GR21): bind the recorder to THIS volume before the first directory byte moves. Every
    // later flush re-derives its disk from `BlockSource::Default`, which a hot-plug can re-point.
    latch_volume(&fs);
    let (dir_lba, dir_off) = match fs.find_located(LOG_NAME) {
        Ok((de, _dl, _doff)) if de.is_dir => return Err(FatError::IsDirectory),
        Ok((de, _dl, _doff))
            if de.size as usize >= RESERVE_BYTES && de.first_cluster() >= 2 =>
        {
            // Big enough already: reuse the existing chain in place. NO FAT/dir mutation whatsoever.
            return Ok((de.first_cluster(), de.size, true));
        }
        Ok((de, dl, doff)) => {
            fs.delete_located(dl, doff, de.first_cluster())?;
            let (_, dl2, doff2) = fs.create_in_root(LOG_NAME, 0x20)?;
            (dl2, doff2)
        }
        Err(FatError::NotFound) => {
            let (_, dl, doff) = fs.create_in_root(LOG_NAME, 0x20)?;
            (dl, doff)
        }
        Err(e) => return Err(e),
    };
    // One bounded zero-fill grow (alloc + chain + zero + publish the size to the directory LAST). The
    // heap buffer is fine here: the flush half runs at IF=1 from the main loop.
    let zeros = alloc::vec![0u8; RESERVE_BYTES];
    let (_written, new_size, first) = fs.write_grow(0, 0, dir_lba, dir_off, 0, &zeros)?;
    if first < 2 || (new_size as usize) < RESERVE_BYTES {
        return Err(FatError::NoSpace); // short reservation — refuse to write in place over it
    }
    Ok((first, new_size, false))
}

/// Write `data` to the reserved `/UNAOS.LOG` chain, IN PLACE. `write_at` is strictly bounded (clusters
/// already in the chain only; no FAT entry written, no directory sector touched — `fat.rs:1225`), so
/// this is NOT a FAT mutation and cannot race any other writer. Returns the bytes written.
fn write_log(data: &[u8]) -> Result<usize, crate::fs::fat::FatError> {
    let (first, size, at) = *LOG_AT.lock();
    if first < 2 {
        return Err(crate::fs::fat::FatError::Stale); // the log is moving to another disk
    }
    let fs = crate::fs::sysdisk::LOG.mount_at(at)?; // read-only: re-reads the BPB, mutates nothing
    // FRVOL (GR21): the mount above resolved `BlockSource::Default` AGAIN. If the global slot changed
    // occupant since the reservation, `first`/`size` now address a stranger's clusters — refuse.
    if !volume_matches(&fs) {
        return Err(refuse_foreign_volume(&fs));
    }
    if data.is_empty() {
        return Ok(0);
    }
    let n = fs.write_at(first, size, 0, data)?;
    if crate::fs::sysdisk::LOG.stamp() == at { Ok(n) } else { Err(crate::fs::fat::FatError::Stale) }
}

/// Drive the flight recorder from the x86 main loop (call every iteration; cheap when idle). Once a
/// block device is present, flush the captured log to `/UNAOS.LOG`: the first time storage comes up,
/// and thereafter whenever the ring has grown since the last successful flush (throttled). Honest-and-
/// silent: one witness on the first success, one on failure; never panics, never blocks boot.
pub fn service() { #[cfg(feature = "unafs")] let Some(_inline) = worker::gate() else { return }; // PUMPHOLE2 (B610): the gate decides BEFORE any body work — the worker runs the body; any other caller defers (one count) while the worker is coming, and runs it inline only where no worker can exist (`_inline` names that caller for HIDSTALL until the body returns). POINTERFEEL (B535): once handed, the `flightrec` worker is the only caller that runs the body (LINE-NEUTRAL fold, code first)
    static LAST_FLUSHED: AtomicUsize = AtomicUsize::new(usize::MAX); // MAX = never flushed
    static ITERS: AtomicUsize = AtomicUsize::new(0);
    static ANNOUNCED: AtomicBool = AtomicBool::new(false);

    // SERWIT-2: poll the mirror-tap ledgers and put any un-announced loss on the wire, plus the
    // one-shot verdict. This lives HERE, ahead of the storage gate, for a plain reason: the
    // announcement must run from an IF=1, unlocked, NON-PRINT context (announcing from inside a tap
    // would recurse through `_print`), and `service()` is the only such site on the x86 main loop that
    // this arc's lane owns. It is a few relaxed atomic loads on the idle path and prints nothing at all
    // when no tap has lost anything. It must precede the `block::info()` early return, or a machine
    // with no storage would never announce.
    crate::serial_ring::mirror_service(); #[cfg(target_arch = "x86_64")] crate::fs::removable::service(); // USBSTOR (B384): pin the boot medium, then mount/unmount removable disks on a registry change — unmasked, lock-free, ahead of the storage gate (a machine whose only disk is the internal card has no global slot).

    // SR10508 (OWNFILESNOSLOT): with a FAT root the log is `UNAOS.LOG` on that disk, whatever is in the global slot and whether or
    // not UnaFS is built in. With a UnaFS root, or none yet, it is `bootlog`'s.
    let fat_log = crate::fs::bootlog::fat_root();
    if crate::drivers::block::info().is_none() && (!fat_log || crate::fs::sysdisk::source().is_none()) {
        #[cfg(feature = "unafs")] worker::hand(); #[cfg(feature = "unafs")] worker::card_bootlog(); return; // BOOTLOGCARD (B549): on that same card-only boot the boot log goes to /var/log/boot-<n>.log on the UnaFS root from the `flightrec` worker only (never the pump, never the FAT). PUMPHOLE (B541): hand the body to the `flightrec` worker HERE too — on a machine whose only disk is the internal card the global slot stays empty for the whole boot (flight 32: no FRGUARD slot verdict, no `[flight] service` line, `fr=inline`), so the hand below `divert` never ran and this body (mirror_service + USBSTOR) stayed on the hid pump's core (`usb-pump:flight-recorder` 209 ms). LINE-NEUTRAL fold, code first. Storage not up yet — nothing to flush to
    }

    // FRGUARD (GR21): derive the boot-medium verdict before asking for it. This is THE unmasked,
    // lock-free, heap-available site on the x86 main loop, and it sits ahead of every `Default`
    // writer on the same pass (the `U*_probe_once` ladder and the installer both gate on the same
    // `block::info()` this function has just watched become `Some`). Deriving costs sector READS —
    // `fat::volume_serials` walks LBA 0, the GPT spans and every MBR partition start — which is
    // exactly why it cannot live inside `write_block`, where the caller may be masked, mid-FAT-RMW
    // and already holding the xHCI loan. Idempotent: one acquire load after the first call, re-armed
    // only when a new device claims the global slot.
    #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
    crate::drivers::block::evaluate_boot_medium_once(); if !fat_log && crate::fs::bootlog::divert(snapshot) { #[cfg(feature = "unafs")] worker::hand(); return; } // POINTERFEEL (B535): the FRGUARD verdict is derived (above, inline, on this first storage pass), so the body leaves the hid pump's core from here. ROOTDISK2 (B401, R99): no UNAOS.LOG reservation on the sacred boot FAT — the ring flushes to /var/log/boot-<n>.log on UnaFS

    #[cfg(feature = "unafs")]
    if worker::hand() && !worker::here() {
        return; // the file is written by the worker, never on the hid pump's core
    }
    if crate::fs::sysdisk::log_waits() {
        return; // NOBODYKERNELWRITES (SR10482): nothing is latched, the next pass asks again
    }
    if crate::fs::sysdisk::LOG.moved() {
        // SR10496: the system's disk is known, or is another one now. The log starts again there, whole, from the ring; the
        // disk it was on is not written any more.
        if RESERVED.fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| (v != 3).then_some(3)).is_err() {
            return; // another caller is reserving
        }
        *LOG_AT.lock() = (0, 0, 0);
        crate::fs::sysdisk::LOG.follow();
        LAST_FLUSHED.store(usize::MAX, Ordering::Relaxed);
        RESERVED.store(0, Ordering::Release);
    }

    // FRGUARD (GR21): do not even ATTEMPT a reservation on a volume the block layer will refuse to
    // write. The refusal would surface anyway — every mutating path below ends at `write_block` /
    // `write_blocks`, which fail closed — but it would surface LATE and in the wrong voice: the
    // reuse case (an existing, large-enough `UNAOS.LOG` already on the foreign medium) mutates
    // nothing, so `reserve_log` succeeds and the boot prints `reserved … stamped=false`, a line that
    // reads like a success against a card the recorder must not touch. Asking first turns that into
    // one honest sentence. Latched to state 2 (permanent): a substitution is not a transient.
    // Byte-inert wherever `default_writable()` is the constant `true` — every x86 build without
    // `sdhcblk`, and every QEMU-virt aarch64 build.
    if crate::fs::sysdisk::source() == Some(crate::fs::fat::BlockSource::Default)
        && !crate::drivers::block::default_writable()
        && RESERVED
            .compare_exchange(0, 2, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
    {
        serial_println!(
            ":: FR: {} NOT reserved — the block layer refuses Default WRITEs here (the global slot is \
             not the medium this kernel booted from); this boot's log stays in RAM ::",
            LOG_NAME
        );
    }

    // SINGLE FAT WRITER: reserve the file on the FIRST pass storage is present — before any fixture
    // launcher / storage service submitter can exist (this call site precedes every `U*_probe_once` in
    // the same main-loop iteration, and they gate on the same `block::info()`). This is the recorder's
    // only FAT/directory mutation for the whole boot.
    // The claim is a CAS, not load-then-store: `service()` has three call sites (two BSP loop
    // shapes and the SCHED-X86 `x86_usb_pump` task), and a load/store gate would let a second
    // caller pass `!= 1` below and flush `state=flushed` over offset 0 while the first was still
    // writing `state=reserved` there (GR16 review). The winner holds the in-progress state (3)
    // until the FRSTAMP is on disk, so nobody can flush a file whose claim line is mid-write.
    if RESERVED
        .compare_exchange(0, 3, Ordering::Acquire, Ordering::Relaxed)
        .is_ok()
    {
        match reserve_log() {
            Ok((first, size, reused)) => {
                *LOG_AT.lock() = (first, size, crate::fs::sysdisk::LOG.stamp()); // no move while this pass holds the reservation
                // FRWRITE: pad the first flush ONLY when we reused a previous boot's file — the
                // create/grow paths just zero-filled it, so padding would rewrite known zeros at a
                // cost of ~513 READ(10) + ~513 WRITE(10) single-sector BOT transactions
                // (RESERVE_BYTES / 512).
                PAD_NEXT.store(reused, Ordering::Relaxed);
                REUSED.store(reused, Ordering::Relaxed);
                // FRSTAMP: claim the file for THIS boot now, while it is provably ours, rather than at
                // the first flush — a boot that dies before flushing must not leave a previous boot's
                // log looking fresh. Write-in-place, so still not a FAT mutation.
                let stamp = stamp_reservation(reused).is_ok();
                RESERVED.store(1, Ordering::Release);
                serial_println!(
                    ":: FR: {} reserved {} bytes @cluster {} reused={} stamped={} — flushes are write-in-place only (single FAT writer preserved) ::",
                    LOG_NAME,
                    size,
                    first,
                    reused,
                    stamp
                );
            }
            Err(crate::fs::fat::FatError::Busy) => RESERVED.store(0, Ordering::Release), // the next pass asks again
            Err(e) => {
                RESERVED.store(2, Ordering::Release);
                use crate::fs::fat::FatError;
                match e {
                    // No FAT boot volume here (a raw/non-FAT stick, or no disk) — the aarch64 default `usb.img`
                    // is exactly that; the x86 default is FAT32-backed since DEFAULTMEDIUM, so this is no longer its normal case.
                    FatError::NotFat | FatError::NoDisk => {}
                    _ => if let Some(why) = crate::fs::sysdisk::LOG.mount().ok().and_then(|fs| fs.write_veto()) {
                        serial_println!(":: FR: {} is not kept on disk: the system's disk takes no writes ({}) ::", LOG_NAME, why);
                    } else { serial_println!(
                        ":: FR: {} reservation failed ({:?}) — boot log not recorded to disk ::",
                        LOG_NAME,
                        e
                    ) },
                }
            }
        }
    }
    if RESERVED.load(Ordering::Acquire) != 1 {
        return; // no reservation (no FAT volume, or a permanent failure) — never write
    }

    let last = LAST_FLUSHED.load(Ordering::Relaxed);
    let first_time = last == usize::MAX;

    // Cheap growth gate first (a bare length read) so we don't allocate a snapshot every iteration.
    let cur = match captured_len() {
        Some(l) => l,
        None => return, // ring momentarily locked by a concurrent print — retry next iteration
    };
    if !first_time {
        // Only re-flush when there are NEW bytes, and only every FLUSH_EVERY_ITERS iterations so a
        // chatty kernel does not churn the FAT.
        if cur <= last {
            return;
        }
        let n = ITERS.fetch_add(1, Ordering::Relaxed) as u32;
        if n % FLUSH_EVERY_ITERS != 0 {
            return;
        }
        // FLIGHTRING (B400): the ring no longer stops at `RING_CAP`, so once the capture outgrows the file the
        // re-flush (the newest lines after the pinned head) is paced by time, not left to every growth.
        static LAST_MS: AtomicU64 = AtomicU64::new(0);
        if cur > RING_CAP {
            let now = crate::arch::ms();
            if now.saturating_sub(LAST_MS.load(Ordering::Relaxed)) < 30_000 {
                return;
            }
            LAST_MS.store(now, Ordering::Relaxed);
        }
    }

    // Take the file bytes AND their captured length under ONE lock — so LAST_FLUSHED records exactly
    // what we wrote, never a contention-truncated snapshot marked as a full flush.
    let (mut data, len) = match snapshot() {
        Some(pair) => pair,
        None => return, // contended at the snapshot moment — retry next iteration, marker unchanged
    };
    // The log can never exceed the reservation (RESERVE_BYTES = RING_CAP + slack), but clamp rather
    // than trust the arithmetic: `write_at` would silently short-write anyway, and a truncated tail is
    // better than a surprise.
    data.truncate(RESERVE_BYTES);
    if PAD_NEXT.swap(false, Ordering::Relaxed) {
        // FIRST flush over the reservation: pad to the full file so a REUSED file's stale tail from a
        // previous boot is cleared. Data sectors only — still not a FAT mutation.
        data.resize(RESERVE_BYTES, 0);
    }
    match write_log(&data) {
        Ok(written) => {
            LAST_FLUSHED.store(len, Ordering::Relaxed);
            // BPACE: the first SUCCESSFUL flush — the boot's first sustained WRITE workload, and
            // (with `PAD_NEXT` on a reused file) by far its largest. `d=` from `fat-mount` is what
            // the write path costs; the flushes that follow are throttled and re-flush on growth,
            // so only this first one belongs in a boot ledger.
            {
                static FR_FIRST: core::sync::atomic::AtomicUsize =
                    core::sync::atomic::AtomicUsize::new(0);
                crate::bootpace::record_once(&FR_FIRST, "fr-flush");
            }
            if !ANNOUNCED.swap(true, Ordering::Relaxed) {
                serial_println!(
                    ":: FLIGHTREC: boot log -> {} ({} captured bytes into a {}-byte in-place write) -> PASS ::",
                    LOG_NAME,
                    len,
                    written
                );
            }
        }
        Err(crate::fs::fat::FatError::Stale) => {} // F61: the log is on another disk now, and starts whole there
        Err(e) => {
            use crate::fs::fat::FatError;
            // Do not spin retrying a broken volume: mark this length flushed so we only retry once the
            // log grows further. One honest witness (once) — never a panic.
            LAST_FLUSHED.store(len, Ordering::Relaxed);
            match e {
                // No FAT boot volume here (a raw/non-FAT stick, or no disk) — the aarch64 default `usb.img`
                // is exactly that; the x86 default `usb-boot.img` carries a FAT32 volume since DEFAULTMEDIUM, so
                // this is no longer its normal case — but still not an error. Skip silently (no scary witness line).
                FatError::NotFat | FatError::NoDisk => {}
                // A real write error (I/O stall, full volume, bad chain) AFTER a successful mount —
                // one honest witness, once.
                _ => {
                    if !ANNOUNCED.swap(true, Ordering::Relaxed) {
                        serial_println!(":: FLIGHTREC: flush to {} write error ({:?}) ::", LOG_NAME, e);
                    }
                }
            }
        }
    }
}

/// PANICSCREEN (B406): the newest captured bytes into `out` (`try_lock` inside `boot_ring::tail`; 0 when contended), for
/// `/var/log/panic-<n>.txt`. FLIGHTRING (B400) landed first, so this reads the rolling ring's tail — the pinned head is in
/// `UNAOS.LOG`/`boot_ring::file_image`. Called only where the panic path has found the heap free (the tail is a Vec).
pub fn panic_tail(out: &mut [u8]) -> usize {
    let Some(t) = crate::boot_ring::tail(4096, 0) else { return 0 };
    let k = out.len().min(t.bytes.len());
    out[..k].copy_from_slice(&t.bytes[t.bytes.len() - k..]);
    k
}

// ── POINTERFEEL (rmbp-ledger B535) — the flight-recorder STEP leaves the hid pump's core. FILE-TAIL append. ─────────────
//
// THE WIRE. `[hid] stall census holder=usb-pump:flight-recorder n=15 worst_ms=234` (flight 31 boot 2; n=47 worst 199 on
// boot 1, n=51 worst 161 on flight 30) — AFTER SMALLFIX8 moved the boot-log WRITE to its own `bootlog-flush` worker
// (`fs/bootlog.rs` `off_pump`). The holder is the `usb-pump` task inside its `P_FLIGHT` step (`video/lag.rs`
// `pump_next(P_CONSOLE) = P_FLIGHT`), and that step is `service()` (`main.rs` usb_pump: `flight_recorder::service();
// bootwit::service(); pump_seg(P_FLIGHT)`). It is NOT the capture tap: `serial.rs` calls `capture` →
// `boot_ring::capture`, a `try_lock` + memcpy that stages on contention and never touches storage (boot_ring.rs:359).
// What remains in the step on a UnaFS build is the body ahead of `divert` — `serial_ring::mirror_service` (the residual
// drain, the census polls, the `[sertx]` rollup), `fs::removable::service` (USBSTOR: a registry change re-surveys and
// mounts — sector reads, the storage loan) and the FRGUARD derivation — and every one of them is contracted "unmasked,
// lock-free" but none is contracted "fast"; whichever of them blocks, it blocks on the core the `hid-pump` shares.
//
// THE MOVE. After the first storage pass (FRGUARD's verdict derived INLINE, ahead of every Default writer on that pass,
// exactly as before), the body runs on ONE `flightrec` task on `smp::xhci_worker_cpu(0)` (a core apart from the render
// and service cores — USBSTOR's reads may take the xHCI loan — and never the hid pump's), every
// [`worker::PACE_MS`]; the pump's step is then one relaxed load. UnaFS builds only: on a FAT root the recorder's
// reservation keeps its single-writer ordering contract with the `U*` ladder (this file's header), which a second core
// would break. No such core → it stays inline, as before. Wire: `[flight] service on=worker cpu=<c> pace_ms=<n>` once;
// `tests pointerfeel` carries `fr=worker:c<n> fr_worst_ms=<n>` (the body's longest pass on the worker).

/// `(worker cpu or usize::MAX when inline, the body's longest worker pass in ms)` — `tests pointerfeel`.
pub fn worker_state() -> (usize, u64) {
    #[cfg(feature = "unafs")]
    return (worker::cpu(), worker::worst_ms());
    #[allow(unreachable_code)]
    (usize::MAX, 0)
}

/// PUMPHOLE2 (rmbp-ledger B610): is the flight recorder's work running on the CURRENT task as an inline caller (not
/// the `flightrec` worker)? HIDSTALL's attribution reads it from the pump core's tick ISR (atomics only): a hold in the
/// pump's `flight-recorder` step is the recorder's only when this is `true`; otherwise the step ran the gate's one load
/// and `bootwit::service` (main.rs usb_pump). Without UnaFS there is no worker, so the body is always the caller's.
pub fn on_caller_now() -> bool {
    #[cfg(feature = "unafs")]
    return worker::inline_now();
    #[allow(unreachable_code)]
    true
}

#[cfg(feature = "unafs")]
mod worker {
    use core::sync::atomic::{AtomicU64, AtomicU8, AtomicUsize, Ordering};

    /// The worker's pace between body passes (the pump's ~1 ms nap; the body is cheap when idle).
    pub const PACE_MS: u64 = 1;
    static CPU: AtomicUsize = AtomicUsize::new(usize::MAX);
    static WORST_MS: AtomicU64 = AtomicU64::new(0);

    pub fn cpu() -> usize {
        CPU.load(Ordering::Acquire)
    }

    /// Is this the worker's own pass?
    pub fn here() -> bool {
        let o = OWNER.load(Ordering::Acquire);
        o != 0 && crate::arch::sched::current_id() == Some(o)
    }

    pub fn worst_ms() -> u64 {
        WORST_MS.load(Ordering::Relaxed)
    }

    /// The worker's task id (0 = not running): the body's owner once handed.
    static OWNER: AtomicU64 = AtomicU64::new(0);

    // ── PUMPHOLE2 (rmbp-ledger B610) — the hand's state, and the passes the recorder DEFERRED instead of running inline.
    /// Not tried: no split published yet, or no caller has reached the gate since.
    const ST_UNTRIED: u8 = 0;
    /// One caller is choosing the core / spawning (any other caller defers meanwhile).
    const ST_TRYING: u8 = 1;
    /// `flightrec` spawned; every non-worker caller defers until it stores [`OWNER`] (its first pass).
    const ST_SPAWNED: u8 = 2;
    /// No worker can exist (no eligible core, or the task had no id): the body runs inline, as before B541.
    const ST_INLINE: u8 = 3;
    static STATE: AtomicU8 = AtomicU8::new(ST_UNTRIED);
    /// Passes a non-worker caller skipped the body (the pump's `flight-recorder` step was one gate, no service call).
    static DEFERRED: AtomicU64 = AtomicU64::new(0);
    /// The first deferred pass's uptime (0 = none yet).
    static DEFER_FROM_MS: AtomicU64 = AtomicU64::new(0);
    /// The task id running recorder work INLINE right now (0 = none): HIDSTALL's attribution ([`inline_now`]).
    static INLINE_TID: AtomicU64 = AtomicU64::new(0);

    /// The inline caller's mark: names it in [`INLINE_TID`] for the body's whole length, cleared on every return path.
    pub struct InlineMark(bool);
    impl InlineMark {
        fn on() -> Self {
            match crate::arch::sched::current_id() {
                Some(t) => {
                    INLINE_TID.store(t, Ordering::Relaxed);
                    InlineMark(true)
                }
                None => InlineMark(false), // the BSP's own loop: no task, never the hid pump's core
            }
        }
    }
    impl Drop for InlineMark {
        fn drop(&mut self) {
            if self.0 {
                INLINE_TID.store(0, Ordering::Relaxed);
            }
        }
    }

    /// `true` = the current task is running recorder work inline (ISR-safe: two relaxed loads).
    pub fn inline_now() -> bool {
        let t = INLINE_TID.load(Ordering::Relaxed);
        t != 0 && crate::arch::sched::current_id() == Some(t)
    }

    /// One deferred pass: counted, the first one stamped. No body work, no service call, no print.
    #[inline]
    fn defer() {
        if DEFERRED.fetch_add(1, Ordering::Relaxed) == 0 {
            DEFER_FROM_MS.store(crate::arch::ms().max(1), Ordering::Relaxed);
        }
    }

    /// The deferral's one line, printed where it ENDS: on the worker's first pass (off the pump), or by the caller that
    /// learns no worker can exist. The bytes the deferred passes did not drain stayed in the boot ring
    /// (`boot_ring::capture` stages them; `ring_kib=` is its rolling capacity) and the serial TX ring, and the worker's
    /// first pass drains them.
    fn print_deferred(why: &str) {
        serial_println!(
            "[flight] service deferred passes={} until_ms={} from_ms={} ring_kib={} why={} (PUMPHOLE2: no recorder work on the hid pump's core while its worker is coming) ::",
            DEFERRED.load(Ordering::Relaxed),
            crate::arch::ms(),
            DEFER_FROM_MS.load(Ordering::Relaxed),
            crate::boot_ring::rolling_kib(),
            why
        );
    }

    /// `service()`'s first statement. `None` = this caller skips the body this pass; `Some(mark)` = it runs the body
    /// (the worker, or an inline caller where no worker can exist — `mark` names that caller until the body returns).
    /// Decided BEFORE any body work: the old order ran `mirror_service` + USBSTOR's `removable::service` on the pump
    /// ahead of the hand (flight 33: `usb-pump:flight-recorder n=42 worst_ms=141`, all before the `on=worker` line).
    pub fn gate() -> Option<InlineMark> {
        let o = OWNER.load(Ordering::Acquire);
        if o != 0 {
            // Handed: the worker (by task id, so a migrated worker still owns it) is the only caller that runs the body.
            return (crate::arch::sched::current_id() == Some(o)).then_some(InlineMark(false));
        }
        match STATE.load(Ordering::Acquire) {
            ST_INLINE => return Some(InlineMark::on()),
            ST_TRYING | ST_SPAWNED => {
                defer();
                return None;
            }
            _ => {}
        }
        if crate::arch::smp::service_cpu().is_none() {
            // No split yet. A SCHEDULED caller defers (it may be a pump on a core the split has not named); the BSP's own
            // loop (no task) runs inline, exactly as before — it is never the hid pump's core, and on every path that
            // reaches it pre-split (usbdebug terminal loop, the inline GUI loop a declined handoff falls into) no split
            // is ever published, so deferring there would starve SERWIT-2 and USBSTOR for the whole boot.
            if crate::arch::sched::current_id().is_some() {
                defer();
                return None;
            }
            return Some(InlineMark::on());
        }
        let mark = InlineMark::on(); // the spawn below is recorder work on this caller — named honestly
        if hand() || STATE.load(Ordering::Acquire) != ST_INLINE {
            defer(); // spawned (or another caller is mid-hand): the body waits for the worker's first pass
            return None;
        }
        Some(mark)
    }

    /// Start the worker once, the first pass the split is published (`true` = spawned, the caller defers). No eligible
    /// core = inline, as before. Also reached from the body's two old hand sites, where it is now a no-op.
    pub fn hand() -> bool {
        if crate::arch::smp::service_cpu().is_none() {
            return false; // PUMPHOLE (B541): not before SCHED-X86 publishes its split (unpublished, `xhci_worker_cpu` indexes every AP, the render core included)
        }
        if STATE.compare_exchange(ST_UNTRIED, ST_TRYING, Ordering::AcqRel, Ordering::Acquire).is_err() {
            return STATE.load(Ordering::Acquire) == ST_SPAWNED;
        }
        let pump = crate::hidstall::pump_cpu();
        let Some(c) = crate::arch::smp::xhci_worker_cpu(0).filter(|&c| c != pump) else {
            STATE.store(ST_INLINE, Ordering::Release);
            serial_println!("[flight] service on=inline why=no-worker-core (POINTERFEEL: the step stays on the usb-pump) ::");
            print_deferred("no-worker-core");
            return false;
        };
        STATE.store(ST_SPAWNED, Ordering::Release);
        spawn_worker(run, 0, c); // UNLOCKSTACK (B1092): the worker on FLIGHTREC_STACK_SIZE on x86 (the helper at this module's tail)
        true
    }

    /// BOOTLOGCARD (rmbp-ledger B549): the boot-log flush for a boot with no global slot (the card-only boot, where the
    /// body returns at `block::info().is_none()` and never reaches `divert`). Runs ONLY on the `flightrec` worker (by task
    /// id): the pump's passes before the hand do nothing here, so the UnaFS write is never on the hid pump's core, and it
    /// is below the FAT reservation's gate by construction (that path is never reached on this branch).
    pub fn card_bootlog() {
        let o = OWNER.load(Ordering::Acquire);
        if o != 0 && crate::arch::sched::current_id() == Some(o) {
            crate::fs::bootlog::divert_on_worker(super::snapshot);
        }
    }

    fn run(arg: usize) { // DESKTOPHIDGAP (B1020): `arg` 1 = a worker re-homed off the hid pump's core ([`leave_hid_pump`])
        let Some(id) = crate::arch::sched::current_id() else {
            STATE.store(ST_INLINE, Ordering::Release); // PUMPHOLE2: the callers stop deferring and run the body inline
            serial_println!("[flight] service on=inline why=worker-has-no-task-id (POINTERFEEL) ::");
            print_deferred("worker-has-no-task-id");
            crate::arch::sched::exit();
        };
        let c = crate::arch::sched::meter_current_cpu();
        CPU.store(c, Ordering::Release);
        OWNER.store(id, Ordering::Release);
        // PUMPHOLE2: both lines print HERE, on the worker's core — the pump's last recorder act was the spawn.
        serial_println!("[flight] service on=worker cpu={} pace_ms={} hid_pump_cpu={} (POINTERFEEL: the flight-recorder step leaves the hid pump's core) ::", c, PACE_MS, crate::hidstall::pump_cpu());
        if arg == 0 { print_deferred("worker-up"); } // DESKTOPHIDGAP (B1020): a re-homed worker does not re-print the boot's deferral (same-line)
        loop {
            let t0 = crate::arch::ms();
            super::service(); stack_note(); // UNLOCKSTACK (B1092): STACKHIGH samples the worker each pass (x86 witness; no-op otherwise)
            WORST_MS.fetch_max(crate::arch::ms().saturating_sub(t0), Ordering::Relaxed);
            if leave_hid_pump(run) { crate::arch::sched::exit(); } crate::arch::sched::sleep_ms(PACE_MS); // DESKTOPHIDGAP (B1020): the hid pump arrived on this core (GATESTEAL's re-home) -> a fresh worker by `hand()`'s own pick, this one exits (LINE-NEUTRAL fold, code first)
        }
    }

    // ── DESKTOPHIDGAP (rmbp-ledger B1020) — the worker leaves the hid pump's core when the hid pump ARRIVES on it. ──────
    // `hand()` places the worker once, "apart from the hid pump" (`xhci_worker_cpu(0).filter(|&c| c != pump_cpu())`).
    // Flight 38: `tests gatesteal2` re-homed the hid pump onto that very core (c7 -> c2), and the body (worst pass 1331 ms,
    // its UnaFS spans masked on c2) starved the HID pass for the rest of the boot. `hidstall::pump_here` now publishes the
    // hid pump's core every pass; this checks the same rule every worker pass and re-homes by `hand()`'s own pick.

    /// Latched once a re-home found no worker core apart from the hid pump's (one line, then silence).
    static LEAVE_DECLINED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

    /// The worker's per-pass check: `true` = a fresh `flightrec` (arg 1) was spawned off the hid pump's core and this task
    /// must exit before its next body pass (ownership is by task id: the new task stores [`OWNER`] on its first statement,
    /// `gate()` skips every other caller meanwhile). `false` = stay (not on the hid pump's core, or no core apart from it).
    fn leave_hid_pump(run: fn(usize)) -> bool {
        let here = crate::arch::sched::meter_current_cpu();
        let pump = crate::hidstall::pump_cpu();
        if here != pump {
            return false;
        }
        let Some(c) = crate::arch::smp::xhci_worker_cpu(0).filter(|&c| c != pump) else {
            if !LEAVE_DECLINED.swap(true, Ordering::Relaxed) {
                serial_println!("[flight] service rehome from=c{} -> declined why=no-worker-core (DESKTOPHIDGAP B1020: the worker stays on the hid pump's core) ::", here);
            }
            return false;
        };
        serial_println!("[flight] service rehome from=c{} to=c{} why=hid-pump-arrived hid_pump_cpu={} (DESKTOPHIDGAP B1020: the flight-recorder step leaves the hid pump's core) ::", here, c, pump);
        spawn_worker(run, 1, c); // UNLOCKSTACK (B1092): the worker on FLIGHTREC_STACK_SIZE on x86 (the helper at this module's tail)
        true
    }

    // ── UNLOCKSTACK (rmbp-ledger B1092): the worker's stack, named in sched.rs (flight 39: `[stack] guard hit task=flightrec
    // size=16384 high=22040`, the keyed root's per-caller walk; boot 1 already `entered` its absorber at 16 KiB). x86 takes
    // `FLIGHTREC_STACK_SIZE` through `spawn_stack`; every other arch keeps the old `spawn`, byte for byte. ──

    /// Spawn the `flightrec` worker on `c` (both of the module's spawn sites).
    fn spawn_worker(run: fn(usize), arg: usize, c: usize) {
        #[cfg(target_arch = "x86_64")]
        {
            crate::arch::sched::spawn_stack("flightrec", run, arg, c, crate::arch::sched::PRIO_NORMAL, crate::arch::sched::FLIGHTREC_STACK_SIZE);
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            crate::arch::sched::spawn("flightrec", run, arg, c, crate::arch::sched::PRIO_NORMAL);
        }
    }

    /// STACKHIGH's per-pass sample of this worker (x86 `witness`; a no-op otherwise).
    #[inline(always)]
    fn stack_note() {
        #[cfg(all(target_arch = "x86_64", feature = "witness"))]
        {
            crate::arch::sched::stackhigh_here();
        }
    }
}
