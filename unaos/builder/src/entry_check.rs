// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFENTRY (LEDGER SR2195): `builder entry-check <ELF>...` refuses an x86 ring-3 program that cannot run at its entry, as
// scripts/elf-entry-check.sh does with llvm-objdump and Python (LUMENCRASH M4, rmbp-ledger B326, tells what flew). It starts no
// program. The script refuses an aarch64 program as no x86_64 ELF, and so does this: those have no such gate.
//
//   dangling    a `movq X(%rip), %r64` or `leaq X(%rip), %r64` whose target is outside every PT_LOAD (a fixed-model image may
//               reach its whole classic window and the landmarks above it)
//   got-at-0    such a movq out of the first 64 bytes of the image or of the entry: a GOT slot resolved to nothing
//   entry-insn  in the first 64 bytes at the entry, an instruction ring 3 cannot execute, or bytes that are none
//
// The walk is linear, as objdump's: each code section from its start. Data in between can put it out of step, and then it
// reads over the instructions behind. So where a jump, a call, an address load, a pointer in the data or the entry names a
// byte the walk took for the middle of an instruction, it is walked from there too, until both are in step again. Bytes that
// look like such a load and that nothing points at are named in a line and refuse nothing: inside good code that happens
// (three times in the kernel).

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

use elf_core::sections::Image;
use elf_core::{PT_LOAD, sections};
use una_abi::USER_XWIN_VA_X86;
use x86_core::{Insn, Map, read};

type Res<T> = Result<T, String>;

/// How far from the entry the third rule looks, and what a slot at the image's own start is.
const NEAR: u64 = 64;
/// Up to here a fixed-model image reaches its window's landmarks (the info page, the framebuffer hole's surfaces).
const LANDMARKS: u64 = 0x14_9000;

/// What ring 3 cannot execute, by the script's list of names. Not on it, and so not here: int1, monitorx, wbnoinvd.
fn not_for_ring3(n: &Insn) -> bool {
    let m = n.modrm.unwrap_or(0);
    let (reg, memory) = (m >> 3 & 7, m < 0xC0);
    match (n.map, n.opcode) {
        // int3, int, iret, far returns, in, out, ins, outs, hlt, cli, sti, a move to a segment register
        (Map::One, 0xCC | 0xCD | 0xCF | 0xCA | 0xCB | 0xE4..=0xE7 | 0xEC..=0xEF | 0x6C..=0x6F | 0xF4 | 0xFA | 0xFB | 0x8E) => true,
        // far call and jump
        (Map::One, 0xFF) => matches!(reg, 3 | 5),
        // lldt, ltr
        (Map::Two, 0x00) => matches!(reg, 2 | 3),
        // lgdt, lidt, invlpg from memory; lmsw; monitor, mwait, xsetbv, invlpga, swapgs, invlpgb
        (Map::Two, 0x01) => reg == 6 || memory && matches!(reg, 2 | 3 | 7) || matches!(m, 0xC8 | 0xC9 | 0xD1 | 0xDF | 0xF8) || m == 0xFE && n.repeat == 0,
        // clts, sysret, invd, ud2, control and debug registers, wrmsr, rdmsr, sysexit, pop fs and gs, lss, lfs, lgs, ud1, ud0
        (Map::Two, 0x06 | 0x07 | 0x08 | 0x0B | 0x20..=0x23 | 0x30 | 0x32 | 0x35 | 0xA1 | 0xA9 | 0xB2 | 0xB4 | 0xB5 | 0xB9 | 0xFF) => true,
        (Map::Two, 0x09) => n.repeat != 0xF3,
        _ => false,
    }
}

/// A 64-bit load (`true`) or an address (`false`) from RIP.
fn from_rip(n: &Insn) -> Option<(bool, i32)> {
    match (n.map, n.opcode, n.wide && !n.segment, n.rip) {
        (Map::One, 0x8B, true, Some(d)) => Some((true, d)),
        (Map::One, 0x8D, true, Some(d)) => Some((false, d)),
        _ => None,
    }
}

/// One code section, and where the walks have been.
struct Code<'a> {
    at: u64,
    bytes: &'a [u8],
    starts: Vec<bool>,
}

struct Gate<'a> {
    loads: Vec<(u64, u64)>,
    base: u64,
    entry: u64,
    code: Vec<Code<'a>>,
    /// By address, then by rule.
    bad: BTreeMap<(u64, u8), String>,
    insns: usize,
    rip_refs: usize,
}

const RULES: [&str; 3] = ["dangling", "got-at-0", "entry-insn"];

impl Gate<'_> {
    fn inside(&self, a: Option<u64>) -> bool {
        a.is_some_and(|a| self.loads.iter().any(|&(lo, hi)| lo <= a && a <= hi) || self.base < USER_XWIN_VA_X86 && (self.base..self.base.saturating_add(LANDMARKS)).contains(&a))
    }
    /// What the first two rules say of a load at `at`.
    fn rule(&self, n: &Insn, at: u64) -> Option<u8> {
        let (load, by) = from_rip(n)?;
        let to = n.target(at, by);
        let near = |a: u64| to.is_some_and(|t| t.checked_sub(a).is_some_and(|d| d < NEAR));
        if !self.inside(to) {
            Some(0)
        } else {
            (load && (near(self.base) || near(self.entry))).then_some(1)
        }
    }
    fn refuse(&mut self, rule: u8, at: u64, bytes: &[u8]) {
        let shown = bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
        let (sign, far) = if at < self.entry { ('-', self.entry - at) } else { ('+', at - self.entry) };
        self.bad.insert((at, rule), format!(":: ELFENTRY: refused {} at entry{sign}{far:#x} — {shown} ::", RULES[rule as usize]));
    }
    /// Read on from `at` in section `s` until a place that has been read. `first`: the linear walk, which counts and steps over
    /// bytes that are no instruction; another one stops at them. The places it names are added to `next`.
    fn walk(&mut self, s: usize, mut at: usize, first: bool, next: &mut Vec<u64>) {
        let (base, bytes) = (self.code[s].at, self.code[s].bytes);
        while at < bytes.len() && !self.code[s].starts[at] {
            let n = read(&bytes[at..]);
            if n.is_none() && !first {
                return;
            }
            self.code[s].starts[at] = true;
            let here = base + at as u64;
            if let Some(n) = &n {
                next.extend([n.jump, from_rip(n).filter(|l| !l.0).map(|l| l.1)].into_iter().flatten().filter_map(|by| n.target(here, by)));
                if let Some(rule) = self.rule(n, here) {
                    self.refuse(rule, here, &bytes[at..at + n.len]);
                }
            }
            self.insns += first as usize;
            self.rip_refs += (first && n.is_some_and(|n| n.rip.is_some())) as usize;
            at += n.map_or(1, |n| n.len);
        }
    }
    /// The first bytes that run, read from the first of them.
    fn at_entry(&mut self) -> Res<()> {
        let e = self.entry;
        let c = self.code.iter().find(|c| e >= c.at && e - c.at < c.bytes.len() as u64).ok_or("its entry is in no code section")?;
        let (base, bytes) = (c.at, c.bytes);
        let (mut at, end) = ((e - base) as usize, (e - base + NEAR) as usize);
        while at < end.min(bytes.len()) {
            let n = read(&bytes[at..]);
            let len = n.map_or(1, |n| n.len);
            if n.is_none_or(|n| not_for_ring3(&n)) {
                self.refuse(2, base + at as u64, &bytes[at..at + len]);
            }
            at += len;
        }
        Ok(())
    }
}

/// The lines for one program, and whether it may be staged. The last line is the script's.
pub fn check(name: &str, file: &[u8]) -> (String, bool) {
    match gate(name, file) {
        Ok(r) => r,
        Err(e) => (format!(":: ELFENTRY: {name} {e} -> FAIL ::\n"), false),
    }
}

fn gate(name: &str, file: &[u8]) -> Res<(String, bool)> {
    let image = Image::read(file).ok().filter(|i| i.machine() == 62).ok_or("is not an x86_64 ELF")?;
    let loads: Vec<(u64, u64)> = image.segments().filter(|s| s.kind == PT_LOAD).map(|s| (s.vaddr, s.vaddr.saturating_add(s.memsz))).collect();
    let base = loads.iter().map(|l| l.0).min().ok_or("has nothing to load")?;
    let mut code = Vec::new();
    for s in image.sections().filter(|s| s.flags & sections::SHF_EXECINSTR != 0 && !s.data.is_empty()) {
        s.addr.checked_add(s.data.len() as u64).ok_or("has a code section past the end of the address space")?;
        code.push(Code { at: s.addr, bytes: s.data, starts: vec![false; s.data.len()] });
    }
    if code.is_empty() {
        return Err("has no code section".into());
    }
    let mut g = Gate { loads, base, entry: image.entry(), code, bad: BTreeMap::new(), insns: 0, rip_refs: 0 };
    let mut next = vec![g.entry];
    for s in 0..g.code.len() {
        g.walk(s, 0, true, &mut next);
    }
    // Pointers in the data: tables of functions.
    for s in image.sections().filter(|s| s.flags & (sections::SHF_ALLOC | sections::SHF_EXECINSTR) == sections::SHF_ALLOC) {
        next.extend(s.data.chunks_exact(8).map(|w| u64::from_le_bytes(w.try_into().unwrap_or_default())));
    }
    while let Some(to) = next.pop() {
        if let Some(s) = g.code.iter().position(|c| to >= c.at && to - c.at < c.bytes.len() as u64) {
            g.walk(s, (to - g.code[s].at) as usize, false, &mut next);
        }
    }
    g.at_entry()?;
    let mut said = String::new();
    g.bad.values().for_each(|l| {
        let _ = writeln!(said, "{l}");
    });
    for c in &g.code {
        for at in (0..c.bytes.len()).filter(|&at| c.bytes[at] & 0xF8 == 0x48 && !c.starts[at]) {
            let here = c.at + at as u64;
            let Some(n) = read(&c.bytes[at..]) else { continue };
            // Not the one it is a part of, less its prefix.
            let whole = (at.saturating_sub(x86_core::MAX)..at).rev().find(|&a| c.starts[a]).and_then(|a| Some(a + read(&c.bytes[a..])?.len));
            if let Some(rule) = g.rule(&n, here).filter(|_| whole != Some(at + n.len)) {
                let _ = writeln!(said, ":: ELFENTRY: perhaps {} at {here:#x}, inside another instruction, and nothing points there: not refused ::", RULES[rule as usize]);
            }
        }
    }
    let ok = g.bad.is_empty();
    let _ = writeln!(said, ":: ELFENTRY: {name} entry={:#x} insns={} rip_refs={} -> {} ::", g.entry, g.insns, g.rip_refs, if ok { "PASS" } else { "FAIL" });
    Ok((said, ok))
}

/// `builder entry-check <ELF>...`: true if this was that command.
pub fn command() -> bool {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().map(String::as_str) != Some("entry-check") {
        return false;
    }
    if a.len() < 2 {
        eprintln!("usage: builder entry-check <x86 ELF>...");
        std::process::exit(2);
    }
    let mut all = true;
    for f in &a[1..] {
        let name = Path::new(f).file_name().unwrap_or_default().to_string_lossy();
        let (said, ok) = match std::fs::read(f) {
            Ok(b) if !b.is_empty() => check(&name, &b),
            _ => (format!(":: ELFENTRY: {name} missing -> FAIL ::\n"), false),
        };
        print!("{said}");
        all &= ok;
    }
    if !all {
        std::process::exit(1);
    }
    true
}

#[cfg(test)]
#[path = "entry_check_tests.rs"]
pub(crate) mod tests;
