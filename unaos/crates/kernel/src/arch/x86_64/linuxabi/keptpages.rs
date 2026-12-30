// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver (a `tests` probe: the personality's own self-test)
//!
//! SELFBUILD7 (LEDGER SR10795) — `tests keptpages`: what is kept of a file (`pages.rs`) and of a name (`names.rs`) ends with the
//! write that changes it, whoever writes, and is not thrown away for nothing.
//!
//! * `clock`: another file is written while the clock cannot be read: the kept page is still served, not read again. (It used to
//!   be taken for a file too new to keep: 43,226 pages dropped in one compile.)
//! * `native`: a native program's writes of the same length, the clock held and the file's times put back to the second, until the
//!   data lies on the very blocks it lay on when the page was kept (`same_blocks`): the reader sees the last one.
//! * `saver`: the same by the kernel's own path writer. `program`: by a Linux program's mapped page. `cut`: the file is
//!   cut to nothing. `over`: another file is renamed over it.
//! * `name`: the path writer makes the file longer: `stat` says the new length at once.

use super::{filewait, pages, sys, vm};
use crate::fs::openobj::{open_obj, truncate_obj, write_obj, ObjKey, ObjRef};
use core::sync::atomic::Ordering::Relaxed;

const LEN: usize = 8192;
/// Writes in search of the first blocks.
const TRIES: u8 = 40;

/// The first byte of the page the cache answers: `Ok(None)` = it answered none, `Err(())` = the file ends before it.
fn first(pin: &ObjRef) -> Result<Option<u8>, ()> {
    match crate::fs::diskwait::run(|| pages::page(pin, 0)) {
        Ok(pages::Got::Page(f)) => {
            // SAFETY: a frame this call holds, whole and readable through the identity map, given back on the next line.
            let b = unsafe { core::ptr::read_volatile(f as *const u8) };
            vm::free_frame(f);
            Ok(Some(b))
        }
        Ok(pages::Got::Eof) => Err(()),
        _ => Ok(None),
    }
}

type Record = (::unafs::ExtentList, u64, u64, u64);

/// The file's blocks and its three times.
fn record(id: u64) -> Option<Record> {
    crate::fs::unafs::with_unafs_read(|fs| fs.read_inode(id).ok().map(|i| (i.chunks, i.ctime, i.mtime, i.atime))).ok().flatten()
}

/// The file's times as they were in `r`.
fn back(id: u64, r: &Record) -> bool {
    crate::fs::unafs::with_unafs_write(|fs| fs.set_times(id, r.1, r.2, r.3).is_ok()).unwrap_or(false)
}

/// `:: KEPTPAGES: clock=ok native=ok same_blocks=yes saver=ok program=ok name=ok cut=ok over=ok -> PASS|FAIL|SKIP ::`
pub fn selftest() {
    let mt = crate::shell::vfs_mount_table();
    let Some((who, home)) = crate::fs::pathauth::session_principal().zip(crate::prefs::home()) else {
        serial_println!(":: KEPTPAGES: -> SKIP reason=nobody-signed-in ::");
        return;
    };
    let mut fx = match crate::fs::fixture::Fx::open_as(&mt, &home, "KEPTPAGE", &who) {
        Ok(fx) => fx,
        Err(why) => {
            serial_println!(":: KEPTPAGES: -> SKIP reason={} ::", why);
            return;
        }
    };
    let word = |ok: bool| if ok { "ok" } else { "fail" };
    let (mut r, mut same, mut reads) = ([false; 7], false, 0);
    let path = fx.file(&mt, "a.bin", &[b'A'; LEN]);
    let pin = path.as_ref().and_then(|p| open_obj(p, true, true, &who).ok());
    if let (Some(path), Some(pin)) = (path, pin) && let ObjKey::Native(id) = pin.key {
        // A first write through the native door: the version kept of `A` holds its blocks, those of `B` come back to the pool.
        let wrote = write_obj(&pin, 0, &[b'B'; LEN]).is_ok();
        crate::arch::sched::sleep_ms(4500);
        let was = record(id);
        let a = first(&pin);
        let had = pages::kept_of(&pin.key);
        let other = fx.file(&mt, "b.bin", &[b'z'; LEN]);
        super::dev::HELD.store(true, Relaxed);
        reads = pages::READS.load(Relaxed);
        let b = first(&pin);
        reads = pages::READS.load(Relaxed) - reads;
        r[0] = wrote && other.is_some() && had == 2 && (a, b) == (Ok(Some(b'B')), Ok(Some(b'B'))) && reads == 0;
        if let Some(was) = was {
            // The next page the cache answers; it answers none while another task's commit is on its way.
            let sees = |b: u8| {
                let mut got = first(&pin);
                for _ in 0..40 {
                    if got != Ok(None) {
                        break;
                    }
                    crate::arch::sched::sleep_ms(5);
                    got = first(&pin);
                }
                got == Ok(Some(b))
            };
            let write = |b: u8| write_obj(&pin, 0, &[b; LEN]).is_ok() && back(id, &was);
            // After how many writes does the data lie where it lay?
            let (mut laid, mut round) = (alloc::vec![was.clone()], 0u8);
            r[1] = true;
            for n in 1..=TRIES {
                r[1] &= write(n);
                let Some(now) = record(id) else { break };
                if let Some(at) = laid.iter().position(|l| *l == now) {
                    round = (laid.len() - at) as u8;
                    break;
                }
                laid.push(now);
            }
            // Keep the page, go round once without asking, ask.
            r[1] &= write(100) && sees(100);
            let kept = record(id);
            for n in 1..=round.max(1) {
                r[1] &= write(100 + n);
            }
            same = kept.is_some() && record(id) == kept;
            r[1] &= sees(100 + round.max(1));
            r[2] = mt.write_all_at(&path, 0, &[b'S'; LEN], &who).is_ok() && back(id, &was) && sees(b'S');
            r[3] = filewait::home_write(&pin, 0, &[b'P'; LEN], None).is_ok() && back(id, &was) && sees(b'P');
            let size = || sys::stat_meta(&path, &who).map(|m| m.1);
            let before = size();
            r[4] = before == Ok(LEN as u64) && mt.write_all_at(&path, LEN as u64, b"more", &who).is_ok() && size() == Ok(LEN as u64 + 4);
            r[5] = truncate_obj(&pin, 0).is_ok() && back(id, &was) && first(&pin) == Err(());
            drop(pin); // no file is renamed over one that is open
            r[6] = other.is_some_and(|o| mt.rename_over(&o, &path, &who, &who, crate::fs::vfs::Keep::Program).is_ok())
                && open_obj(&path, true, false, &who).is_ok_and(|p| first(&p) == Ok(Some(b'z')))
                && size() == Ok(LEN as u64);
        }
        super::dev::HELD.store(false, Relaxed);
    }
    let _ = fx.close(&mt);
    let pass = r == [true; 7];
    let w = r.map(word);
    serial_println!(
        ":: KEPTPAGES: clock={} native={} same_blocks={} saver={} program={} name={} cut={} over={} reads_with_clock_held={} -> {} ::",
        w[0], w[1], if same { "yes" } else { "no" }, w[2], w[3], w[4], w[5], w[6], reads, if pass { "PASS" } else { "FAIL" }
    );
}
