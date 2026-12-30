// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PDFRANGES (LEDGER SR10656): the disk of AETHER.ELF's host test, in memory: what `spool.rs` and `pdf::Volume` ask of the kernel.
use alloc::collections::BTreeMap;
use std::sync::Mutex;
use std::vec::Vec;

use alloc::string::String;
use vein_ring3::files::Stat;

static FILES: Mutex<BTreeMap<String, Vec<u8>>> = Mutex::new(BTreeMap::new());
/// The most files there were at one time, and how long one write takes.
static MOST: Mutex<usize> = Mutex::new(0);
pub static WRITE_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// How long a removal takes, and whether the disk takes no file of a person's (a FAT root).
pub static UNLINK_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
pub static REFUSES: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub fn format() {
    FILES.lock().unwrap().clear();
    *MOST.lock().unwrap() = 0;
    WRITE_MS.store(0, core::sync::atomic::Ordering::Relaxed);
    UNLINK_MS.store(0, core::sync::atomic::Ordering::Relaxed);
    REFUSES.store(false, core::sync::atomic::Ordering::Relaxed);
}
/// The files that are there, and the most there were.
pub fn files() -> (Vec<(String, Vec<u8>)>, usize) {
    (FILES.lock().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect(), *MOST.lock().unwrap())
}

pub fn home() -> Result<String, i64> {
    Ok(String::from("/home/x"))
}
pub fn getrandom(b: &mut [u8]) -> Result<(), i64> {
    b.iter_mut().enumerate().for_each(|(i, b)| *b = (i * 37 + 11) as u8);
    Ok(())
}
pub fn register(tag: u8) -> Result<(), i64> {
    if tag == 224 { Err(una_abi::EPERM) } else { Ok(()) } // 224 is another Aether's
}
pub fn append(path: &str, at: u64, part: &[u8], _: &mut [u8]) -> i64 {
    std::thread::sleep(std::time::Duration::from_millis(WRITE_MS.load(core::sync::atomic::Ordering::Relaxed)));
    if REFUSES.load(core::sync::atomic::Ordering::Relaxed) {
        return una_abi::EACCES;
    }
    let mut all = FILES.lock().unwrap();
    if at == 0 {
        all.insert(String::from(path), Vec::new());
    }
    let n = all.len();
    let Some(f) = all.get_mut(path).filter(|f| f.len() as u64 == at) else { return una_abi::ENOENT };
    f.extend_from_slice(part);
    let mut most = MOST.lock().unwrap();
    *most = n.max(*most);
    part.len() as i64
}
pub fn read(path: &str, at: u64, out: &mut [u8]) -> i64 {
    let all = FILES.lock().unwrap();
    let Some(from) = all.get(path).and_then(|f| f.get(at as usize..)) else { return una_abi::ENOENT };
    let n = from.len().min(out.len());
    out[..n].copy_from_slice(&from[..n]);
    n as i64
}
pub fn list(dir: &str) -> Vec<u8> {
    let all = FILES.lock().unwrap();
    all.keys().filter_map(|k| k.strip_prefix(dir)?.strip_prefix('/')).flat_map(|n| n.bytes().chain([b'\n'])).collect()
}
pub fn stat(path: &[u8]) -> Result<Stat, i64> {
    let all = FILES.lock().unwrap();
    let f = core::str::from_utf8(path).ok().and_then(|p| all.get(p)).ok_or(una_abi::ENOENT)?;
    Ok(Stat { kind: 0, flags: 0, size: f.len() as u64, id: 0, mtime: 0 })
}
pub fn unlink_waiting(path: &[u8]) -> i64 {
    std::thread::sleep(std::time::Duration::from_millis(UNLINK_MS.load(core::sync::atomic::Ordering::Relaxed)));
    if REFUSES.load(core::sync::atomic::Ordering::Relaxed) {
        return una_abi::EACCES;
    }
    let gone = core::str::from_utf8(path).ok().and_then(|p| FILES.lock().unwrap().remove(p));
    if gone.is_some() { 0 } else { una_abi::ENOENT }
}
