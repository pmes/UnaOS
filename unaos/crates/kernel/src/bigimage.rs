// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — shared-core (NATIVEMEMORY: large program files; no preference, no store)
//! NATIVEMEMORY — a program file of any size, loaded without a copy of the file in the kernel, one body for both arches.
//!
//! A small program is read whole and put into the ELF window by the arch's loader. A file of [`FROM`] bytes or more is
//! opened, its headers are read, and its segments become maps of the file in the program's area (`usermap.rs`): a page is
//! read when it is touched. Its relocations are read by pieces and written into the program's own pages before it starts;
//! what PT_GNU_RELRO names is read-only after that.
//!
//! A position-independent program goes to the start of the area. One that is linked for an address runs where it is
//! linked, which must be in the area ([`una_abi::MAP_BASE_X86`], [`una_abi::MAP_BASE_ARM`]) or, up to the window's size,
//! in the window: then it is read whole, as the small ones are.

use crate::arch::umem;
use crate::fs::nativefile::{self, OpenFile};
use crate::usermap as map;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::RefCell;
use dynobj_core::{Bytes, Error, Headers, Machine, Plan};
use una_abi::*;

/// Smaller files are read whole.
pub const FROM: u64 = 4 << 20;
/// The headers are in the first part of the file, the program's own note with them.
const HEAD: usize = 64 << 10;
const PG: u64 = 4096;
const PT_GNU_STACK: u32 = 0x6474_E551;
const MACHINE: Machine = if cfg!(target_arch = "x86_64") { Machine::X86_64 } else { Machine::Aarch64 };

/// A program file as a launcher holds it: all its bytes, or its first ones and the open file.
pub struct Loaded {
    pub bytes: Vec<u8>,
    file: Option<Big>,
}
pub struct Big {
    file: Arc<OpenFile>,
    size: u64,
}
impl Loaded {
    pub fn whole(bytes: Vec<u8>) -> Loaded {
        Loaded { bytes, file: None }
    }
    pub fn size(&self) -> u64 {
        self.file.as_ref().map_or(self.bytes.len() as u64, |b| b.size)
    }
}

impl core::ops::Deref for Loaded {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.bytes
    }
}

/// The same, for the time of a launch. It reads as its bytes: all of them, or the first.
#[derive(Clone, Copy)]
pub struct Image<'a> {
    bytes: &'a [u8],
    pub file: Option<&'a Big>,
}
impl core::ops::Deref for Image<'_> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        self.bytes
    }
}
impl<'a> From<&'a [u8]> for Image<'a> {
    fn from(bytes: &'a [u8]) -> Self {
        Image { bytes, file: None }
    }
}
impl<'a, const N: usize> From<&'a [u8; N]> for Image<'a> {
    fn from(bytes: &'a [u8; N]) -> Self {
        Image { bytes, file: None }
    }
}
impl<'a> From<&'a Vec<u8>> for Image<'a> {
    fn from(bytes: &'a Vec<u8>) -> Self {
        Image { bytes, file: None }
    }
}
impl<'a> From<&'a Loaded> for Image<'a> {
    fn from(l: &'a Loaded) -> Self {
        Image { bytes: &l.bytes, file: l.file.as_ref() }
    }
}

/// Open `path` as `who`, if it is a program this loader takes. `Ok(None)`: read it whole.
pub fn open(path: &str, who: &str) -> Result<Option<Loaded>, i64> {
    let file = nativefile::for_reading(path, who)?;
    let size = file.may_map()?;
    if size < FROM {
        return Ok(None);
    }
    let bytes = map::read_piece(&file, 0, HEAD)?.0;
    let ours = match Headers::parse(&bytes) {
        Ok(h) => !h.file.fixed || h.plan(size, PG).is_ok_and(|p| umem::holds(p.start)),
        Err(_) => false, // the whole-file path says what is wrong with it
    };
    Ok(ours.then_some(Loaded { bytes, file: Some(Big { file, size }) }))
}

/// A checked program and where it goes. Nothing is mapped yet.
pub struct Placing<'a> {
    big: &'a Big,
    plan: Plan<'a>,
    bias: u64,
    stack: u64,
    pub entry: u64,
    pub nsegs: u32,
}

fn why(e: Error) -> &'static str {
    serial_println!(":: BIGIMAGE: refused reason={} value={:#x} ::", e.as_str(), e.value().unwrap_or(0));
    e.as_str()
}

/// Everything that can be asked of the file before a program exists.
pub fn check<'a>(image: Image<'a>, big: &'a Big) -> Result<Placing<'a>, &'static str> {
    let h = Headers::parse(image.bytes).map_err(why)?;
    if h.file.machine != MACHINE {
        return Err("a program for another machine");
    }
    let plan = h.plan(big.size, PG).map_err(why)?;
    if plan.interpreter {
        return Err(why(Error::Interpreter));
    }
    if !plan.has_separate_pages() {
        return Err("two segments share a page");
    }
    if plan.loads().any(|l| l.file_len != 0 && l.offset % PG != l.address % PG) {
        return Err("a segment's place in the file does not match its address");
    }
    let bias = if h.file.fixed { 0 } else { umem::AREA.0 };
    if !h.file.fixed && (plan.start != 0 || bias % plan.align != 0 || plan.headers_address() != Some(0)) {
        return Err("position-independent, but not linked at 0 with its headers in its memory");
    }
    let asked = h.segments().filter(|s| s.kind == PT_GNU_STACK).map(|s| s.mem_len).max().unwrap_or(0);
    let stack = map::main_stack(asked).unwrap_or(USER_STACK_MAIN); // its file has no window for a smaller one
    let room = (umem::AREA.1 - umem::AREA.0).checked_sub(stack).and_then(|r| r.checked_sub(PG));
    if !umem::holds(plan.start + bias) || !room.is_some_and(|r| (plan.start + bias - umem::AREA.0).checked_add(plan.len).is_some_and(|e| e <= r)) {
        return Err("the program and its stack do not fit the address space (-ENOMEM)");
    }
    let runs = |l: &dynobj_core::Load| l.protection.execute && (l.address..l.address + l.mem_len).contains(&h.file.entry);
    if !plan.loads().any(|l| runs(&l)) {
        return Err("entry not in an executable segment");
    }
    let nsegs = plan.loads().count() as u32;
    Ok(Placing { big, entry: h.file.entry + bias, plan, bias, stack, nsegs })
}

/// The file, read by pieces; the last piece is kept.
struct Pieces<'a> {
    file: &'a OpenFile,
    last: RefCell<(u64, Vec<u8>)>,
}
impl Bytes for Pieces<'_> {
    fn copy(&self, mut from: u64, mut out: &mut [u8]) -> bool {
        const PIECE: u64 = 64 << 10;
        while !out.is_empty() {
            let base = from & !(PIECE - 1);
            let mut last = self.last.borrow_mut();
            if last.0 != base || last.1.is_empty() {
                match map::read_piece(self.file, base, PIECE as usize) {
                    Ok((b, _)) => *last = (base, b),
                    Err(_) => return false,
                }
            }
            let Some(b) = last.1.get((from - base) as usize..).filter(|b| !b.is_empty()) else { return false };
            let n = b.len().min(out.len());
            out[..n].copy_from_slice(&b[..n]);
            out = &mut out[n..];
            from += n as u64;
        }
        true
    }
}

/// Map the program into the claimed slot `s`, whose books are open. The top of its stack. On an error the caller gives
/// the slot up, and everything goes with it.
pub fn put(p: &Placing, s: usize) -> Result<u64, &'static str> {
    const FULL: &str = "not enough memory for the program (-ENOMEM)";
    let pieces = Pieces { file: &p.big.file, last: RefCell::new((0, Vec::new())) };
    for l in p.plan.loads() {
        let prot = match (l.protection.write, l.protection.execute) {
            (true, _) => PROT_READ | PROT_WRITE,
            (_, true) => PROT_READ | PROT_EXEC,
            _ => PROT_READ,
        };
        let (lo, hi) = (l.pages.start + p.bias, l.pages.end + p.bias);
        let filled = l.address + l.file_len + p.bias;
        // Pages the file fills whole are the file's; the page it ends in has zeros after it, not the file's next bytes.
        let own = if l.file_len == 0 { lo } else { (filled & !(PG - 1)).max(lo) };
        if own > lo {
            map::file_at(s, lo, own - lo, prot, p.big.file.clone(), l.offset & !(PG - 1)).map_err(|_| FULL)?;
        }
        if hi > own {
            map::zeros_at(s, own, hi - own, prot).map_err(|_| FULL)?;
        }
        let from = own.max(l.address + p.bias);
        if filled > from {
            let mut tail = [0u8; PG as usize];
            let tail = &mut tail[..(filled - from) as usize];
            if !pieces.copy(l.offset + (from - p.bias - l.address), tail) {
                return Err("the file could not be read");
            }
            if !map::poke(s, from, tail) {
                return Err(FULL);
            }
        }
    }
    let mut n = 0;
    if p.bias != 0 {
        let write = |at: u64, v: u64| map::poke(s, at + p.bias, &v.to_le_bytes());
        n = dynobj_core::relocate_file(&p.plan, p.bias, &pieces, write).map_err(why)?.relative;
    }
    if let Some(r) = &p.plan.relro {
        map::protect(s, r.start + p.bias, r.end + p.bias, PROT_READ).map_err(|_| FULL)?;
    }
    let top = map::stack(s, p.stack).map_err(|_| FULL)?;
    serial_println!(
        ":: BIGIMAGE: slot={} file={} span={} segs={} relocations={} at={:#x} stack={} held={} ::",
        s, p.big.size, p.plan.len, p.nsegs, n, p.plan.start + p.bias, p.stack, map::held(s).0
    );
    Ok(top)
}

/// Every byte of the file, in order: for who names a program by what is in it.
pub fn each_piece(big: &Big, mut f: impl FnMut(&[u8])) -> bool {
    let mut at = 0;
    while at < big.size {
        match map::read_piece(&big.file, at, 256 << 10) {
            Ok((b, _)) if !b.is_empty() => {
                f(&b);
                at += b.len() as u64;
            }
            _ => return false,
        }
    }
    true
}
