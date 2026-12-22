// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core (FIXTURESAFE, LEDGER SR10275: the ring-3 boot battery's own folder on the boot FAT)
//!
//! The battery (aarch64 `u7_launcher`, at every boot of a `witness` image; x86 `tests ladder`) creates, writes over and
//! deletes about forty fixed 8.3 names, from ring 3 and from the kernel. They were names in the FAT root, where a file of
//! the person's with one of them was lost. The names are written into the ring-3 programs, so the names stay and the
//! DIRECTORY moves: for the battery, directory 0 of the volume is [`DIR`] (`FatFs::rooted_in`).
//!
//! Who sees the folder as the root: the launcher's own task ([`open`] records it), and the address-space slots claimed
//! while it is open by that task or by a slot already marked (a child the battery's program spawns). Nobody else: every
//! other task's `fat::mount()` and every other program's names are unchanged. An ABSOLUTE name is never the battery's:
//! it goes to the volume's real root ([`mount_for`]), as do the loaders, which read the staged programs from there.
//!
//! The folder is made and taken back by the marker rule in `fs::fixture` ([`fixture::marked_open`]). While it cannot be
//! had, [`ready`] prints one SKIP line for each leg and the leg does not run.

use crate::fs::fat::{self, FatError, FatFs};
use crate::fs::fixture;
use crate::procslot::SlotVec;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
#[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
use crate::arch::syscall as sys;
/// An aarch64 build with no EL0 has no program slot and no owner row.
#[cfg(not(any(target_arch = "x86_64", feature = "aarch64_el0")))]
mod sys {
    pub fn battery_row() -> usize {
        0
    }
    pub fn battery_forget(_: u64, _: u32) -> bool {
        true
    }
    pub fn battery_closed() {}
}

/// The folder's name in the FAT root.
pub const DIR: &str = "BOOTTEST";
const TAG: &str = "ring-3 boot battery";

const IDLE: u32 = 0;
const OPEN: u32 = 1;
/// No FAT volume when the battery started: the legs run and answer "no volume" themselves. One that appears later (a
/// stick, a slow card) is not theirs: [`top`] keeps answering `NoDisk`, so no leg writes a fixed name in its root.
const NO_VOLUME: u32 = 2;
const REFUSED: u32 = 3;
const CLOSED: u32 = 4;
static STATE: AtomicU32 = AtomicU32::new(IDLE);
/// The folder's first cluster while [`OPEN`].
static TOP: AtomicU32 = AtomicU32::new(0);
/// The launcher task's id + 1 (0 = none).
static TASK: AtomicU64 = AtomicU64::new(0);
/// Set while the launcher runs [`at_root`]: it, and the programs it starts then, have the volume's own root.
static AT_ROOT: AtomicBool = AtomicBool::new(false);
static WHY: crate::sync::Mutex<String> = crate::sync::Mutex::new(String::new());
#[cfg(target_arch = "aarch64")]
static SLOT: SlotVec<AtomicBool> = SlotVec::new_asid(|| AtomicBool::new(false), AtomicBool::new(false));
#[cfg(not(target_arch = "aarch64"))]
static SLOT: SlotVec<AtomicBool> = SlotVec::new(|| AtomicBool::new(false), AtomicBool::new(false));

fn launcher() -> bool {
    let t = TASK.load(Ordering::Acquire);
    t != 0 && crate::arch::sched::current_id().is_some_and(|id| id + 1 == t)
}

/// The launcher, outside [`at_root`].
fn launcher_in() -> bool {
    launcher() && !AT_ROOT.load(Ordering::Acquire)
}

fn slot_marked() -> bool {
    SLOT.peek(sys::battery_row()).is_some_and(|b| b.load(Ordering::Acquire))
}

/// Would a slot the caller claims now be the battery's? (Without a volume too: its programs get `NoDisk`, not the root.)
pub fn is_caller() -> bool {
    matches!(STATE.load(Ordering::Acquire), OPEN | NO_VOLUME) && (launcher_in() || slot_marked())
}

/// A row a battery program had (its mark stays until the slot is claimed again), for BATTERY-SCOPE.
#[cfg(all(target_arch = "aarch64", feature = "witness"))]
pub fn marked_row() -> Option<usize> {
    (1..=crate::procslot::ROW_ID_MAX).find(|r| SLOT.peek(*r).is_some_and(|b| b.load(Ordering::Acquire)))
}

/// A slot was claimed (both arches' `slot_tables_warm`, before it can be dispatched): is it the battery's?
pub fn slot_claimed(row: usize) {
    SLOT.warm(row);
    let ours = is_caller();
    if let Some(b) = SLOT.peek(row) {
        b.store(ours, Ordering::Release);
    }
}

/// The first cluster the caller's names resolve from: 0 for everyone but the battery.
/// `Err` for a battery program that outlived its folder: its bare names must not fall back to the real root.
pub fn top() -> Result<u32, FatError> {
    match STATE.load(Ordering::Acquire) {
        IDLE => Ok(0),
        OPEN if launcher_in() || slot_marked() => Ok(TOP.load(Ordering::Acquire)),
        OPEN => Ok(0),
        NO_VOLUME if launcher_in() || slot_marked() => Err(FatError::NoDisk),
        REFUSED if launcher() => Err(FatError::NoDisk),
        CLOSED if slot_marked() => Err(FatError::NoDisk),
        _ => Ok(0),
    }
}

/// `fat::mount()`, with the battery's folder as directory 0 when the caller is the battery.
pub fn mount() -> Result<FatFs, FatError> {
    let top = top()?;
    fat::mount().map(|fs| fs.rooted_in(top))
}

/// [`mount`] for one name a program gave: an absolute one is on the volume's real root.
pub fn mount_for(name: &str) -> Result<FatFs, FatError> {
    if name.starts_with('/') { fat::mount() } else { mount() }
}

/// Is `name` a bare name of the battery's (so neither a session's home nor the mount table has a say in it)?
pub fn owns(name: &str) -> bool {
    !name.starts_with('/') && !matches!(top(), Ok(0))
}

pub fn is_open() -> bool {
    STATE.load(Ordering::Acquire) == OPEN
}

/// Called by the launcher task before its first file leg. False: the folder was refused (the line says why), or the
/// battery has already closed it: it is opened once per boot, and after [`close`] a leg has no folder to work in.
pub fn open() -> bool {
    let s = STATE.load(Ordering::Acquire);
    if s != IDLE {
        return matches!(s, OPEN | NO_VOLUME);
    }
    let state = match fat::mount() {
        Err(FatError::NoDisk) | Err(FatError::NotFat) => NO_VOLUME,
        Err(e) => refuse(alloc::format!("volume-not-read err={:?}", e)),
        Ok(fs) => match fixture::marked_open(&fs, DIR, TAG, &mut sys::battery_forget) {
            Err(why) => refuse(why),
            Ok((c, again)) => {
                // Copies of staged files the legs name; read from the root, never written there.
                let mut put: Vec<(&str, Vec<u8>)> = alloc::vec![("SCRATCH.BIN", alloc::vec![0xEE; 1024]), ("GROW.BIN", alloc::vec![0xC1; 512])];
                #[cfg(all(target_arch = "x86_64", feature = "irqstorage"))]
                put.push(("S8W.BIN", alloc::vec![0xA5; 64]));
                for n in ["HELLO.BIN", #[cfg(all(target_arch = "x86_64", feature = "irqstorage"))] "README.TXT"] {
                    let mut b = Vec::new();
                    if fs.find_in_root(n).is_ok_and(|de| de.size <= 65536 && fs.read_file(&de, &mut b, 65536).is_ok()) {
                        put.push((n, b));
                    }
                }
                // The folder is a child of the root, so its `..` stores 0 on the medium, never the root's cluster number
                // (FATDIRS checked that value while it worked in the root; in here its parent is this folder).
                let up = fs.read_dir(c).ok().and_then(|v| v.iter().find(|e| e.name() == "..").map(|e| e.first_cluster()));
                let fs = fs.rooted_in(c);
                let made = put.iter().filter(|(n, b)| seed(&fs, n, b)).count();
                TOP.store(c, Ordering::Release);
                serial_println!(":: BATTERY: folder=/{} reclaimed={} files={}/{} -> open ::", DIR, if again { "yes" } else { "no" }, made, put.len());
                serial_println!(":: BATTERY-DOTDOT: folder=/{} dotdot={:?} want=Some(0) -> {} ::", DIR, up, if up == Some(0) { "PASS" } else { "FAIL" });
                OPEN
            }
        },
    };
    TASK.store(crate::arch::sched::current_id().map_or(0, |id| id + 1), Ordering::Release);
    STATE.store(state, Ordering::Release);
    state != REFUSED
}

fn refuse(why: String) -> u32 {
    serial_println!(":: BATTERY: -> SKIP reason={} ::", why);
    *WHY.lock() = why;
    REFUSED
}

fn seed(fs: &FatFs, name: &str, bytes: &[u8]) -> bool {
    fs.create_in_root(name, 0x20)
        .and_then(|(de, l, o)| fs.write_grow(de.first_cluster(), de.size, l, o, 0, bytes))
        .is_ok_and(|(n, _, _)| n == bytes.len())
}

/// May `leg` run? Prints its SKIP line when the folder was refused, or is closed already.
pub fn ready(leg: &str) -> bool {
    match STATE.load(Ordering::Acquire) {
        REFUSED => serial_println!(":: {}: -> SKIP reason=no-battery-folder ({}) ::", leg, *WHY.lock()),
        CLOSED => serial_println!(":: {}: -> SKIP reason=no-battery-folder (closed: once per boot) ::", leg),
        _ => return true,
    }
    false
}

/// Called by the launcher task after its last file leg: empty and remove the folder. A file still open keeps the folder
/// and its marker, so the next boot takes it back.
pub fn close() {
    if STATE.swap(CLOSED, Ordering::AcqRel) == OPEN {
        sys::battery_closed();
        let gone = fat::mount().is_ok_and(|fs| fixture::marked_close(&fs, DIR, TAG, &mut sys::battery_forget));
        serial_println!(":: BATTERY: folder=/{} removed={} ::", DIR, if gone { "yes" } else { "no (the next boot takes it back by its marker)" });
    }
    TASK.store(0, Ordering::Release);
}

/// Run `f` with the volume's own root as directory 0 for the launcher and the programs `f` starts, for a leg that means
/// nothing anywhere else. A battery program started before and still alive keeps its mark, so it stays in the folder.
#[cfg(feature = "k2_leave")]
pub fn at_root(f: impl FnOnce()) {
    AT_ROOT.store(true, Ordering::Release);
    f();
    AT_ROOT.store(false, Ordering::Release);
}
