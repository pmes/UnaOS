// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — shared-core
//!
//! x86_core — the length of one x86-64 instruction (SELFENTRY, LEDGER SR2195).
//!
//! It knows LENGTH and the few fields the build's entry gate needs (opcode, ModRM, REX.W, a RIP-relative displacement),
//! in 64-bit mode only. It is NOT a disassembler: it names nothing, and that it reads a length does not mean a processor
//! runs those bytes. From the opcode maps of the Intel SDM, volume 2, appendix A. Read for their length: the one-byte map,
//! 0F, 0F 38, 0F 3A, 3DNow!, SSE4a, VEX, XOP and EVEX. Not read: APX (REX2, EVEX map 4) and what 64-bit mode took away.
//!
//! The bytes are not trusted. No allocation, no panic, and never a byte past the slice or past an instruction's 15.
#![no_std]
#![forbid(unsafe_code)]

/// The longest instruction there is.
pub const MAX: usize = 15;

/// Which table the opcode is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Map {
    One,
    /// `0F`
    Two,
    /// `0F 38`
    M38,
    /// `0F 3A`
    M3A,
    /// VEX, XOP and EVEX, whatever their own map.
    Vector,
}

/// One instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Insn {
    pub len: usize,
    pub map: Map,
    pub opcode: u8,
    pub modrm: Option<u8>,
    /// A 64-bit operand is asked for.
    pub wide: bool,
    /// An FS or GS prefix.
    pub segment: bool,
    /// The last of F2 and F3, 0 for neither.
    pub repeat: u8,
    /// Its memory operand is this far from its end (not with a 67 prefix, which cuts the address to 32 bits).
    pub rip: Option<i32>,
    /// A direct jump or call goes this far from its end.
    pub jump: Option<i32>,
}

impl Insn {
    /// What `rip` or `jump` names for an instruction at `at`; `None`: past either end of the address space.
    pub fn target(&self, at: u64, by: i32) -> Option<u64> {
        at.checked_add(self.len as u64)?.checked_add_signed(by as i64)
    }
}

/// The bytes that are left; every step is within the slice and the 15.
struct At<'a> {
    b: &'a [u8],
    i: usize,
}

impl At<'_> {
    fn next(&mut self) -> Option<u8> {
        let v = *self.b.get(self.i)?;
        self.i += 1;
        Some(v)
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        self.i = self.i.checked_add(n).filter(|&i| i <= self.b.len())?;
        Some(())
    }
    fn i32(&mut self) -> Option<i32> {
        let v = self.b.get(self.i..self.i.checked_add(4)?)?;
        self.i += 4;
        Some(i32::from_le_bytes(v.try_into().ok()?))
    }
    /// ModRM, SIB and displacement: the ModRM byte, and the displacement if it is from RIP.
    fn modrm(&mut self) -> Option<(u8, Option<i32>)> {
        let m = self.next()?;
        let (mode, rm) = (m >> 6, m & 7);
        if mode == 3 {
            return Some((m, None));
        }
        // The low bits of the base decide, REX.B or not: 4 asks for a SIB, 5 is "no base".
        let base = if rm == 4 { self.next()? & 7 } else { rm };
        match (mode, base) {
            (0, 5) if rm == 5 => return Some((m, Some(self.i32()?))),
            (0, 5) | (2, _) => self.skip(4)?,
            (1, _) => self.skip(1)?,
            _ => {}
        }
        Some((m, None))
    }
}

/// The instruction `b` starts with. `None`: none that is known, or cut short.
pub fn read(b: &[u8]) -> Option<Insn> {
    let mut a = At { b: b.get(..MAX).unwrap_or(b), i: 0 };
    let (mut small, mut short, mut rex, mut segment, mut repeat) = (false, false, 0, false, 0);
    let op = loop {
        let c = a.next()?;
        match c {
            0x66 => small = true,
            0x67 => short = true,
            0xF2 | 0xF3 => repeat = c,
            0x64 | 0x65 => segment = true,
            // The other segments have no effect here; LOCK has none on the length.
            0x26 | 0x2E | 0x36 | 0x3E | 0xF0 => {}
            // Only a REX right before the opcode counts.
            0x40..=0x4F => {
                rex = c;
                continue;
            }
            _ => break c,
        }
        rex = 0;
    };
    let wide = rex & 8 != 0;
    // An immediate that follows the operand's size: 2 bytes with 66, else 4; never 8. REX.W goes before 66.
    let z = if small && !wide { 2 } else { 4 };
    let mut n = Insn { len: 0, map: Map::One, opcode: op, modrm: None, wide, segment, repeat, rip: None, jump: None };
    let vector = match op {
        0xC4 | 0xC5 | 0x62 => true,
        0x8F => a.b.get(a.i)? & 0x1F >= 8,
        _ => false,
    };
    let imm = if vector {
        n.map = Map::Vector;
        // Two bits of the first byte and the last byte's top bit are all the length needs; the rest is the operands'.
        let map = match op {
            0xC5 => {
                a.skip(1)?;
                1
            }
            _ => {
                let map = a.next()? & if op == 0x62 { 7 } else { 0x1F };
                a.skip(if op == 0x62 { 2 } else { 1 })?;
                map
            }
        };
        n.opcode = a.next()?;
        let imm = match (op, map, n.opcode) {
            // VZEROUPPER and VZEROALL have no operand.
            (0xC4 | 0xC5, 1, 0x77) => {
                n.len = a.i;
                return Some(n);
            }
            (0x8F, 8, _) => 1,
            (0x8F, 9, _) => 0,
            (0x8F, 10, _) => 4,
            (0x8F, ..) => return None,
            (_, 1, 0x70..=0x73 | 0xC2 | 0xC4..=0xC6) | (_, 3, _) => 1,
            (_, 1 | 2, _) | (0x62, 5 | 6, _) => 0,
            _ => return None,
        };
        (n.modrm, n.rip) = a.modrm().map(|(m, r)| (Some(m), r))?;
        imm
    } else if op == 0x0F {
        n.map = Map::Two;
        n.opcode = a.next()?;
        match n.opcode {
            0x38 | 0x3A => {
                n.map = if n.opcode == 0x38 { Map::M38 } else { Map::M3A };
                n.opcode = a.next()?;
                (n.modrm, n.rip) = a.modrm().map(|(m, r)| (Some(m), r))?;
                (n.map == Map::M3A) as usize
            }
            // Moves to and from control and debug registers name a register whatever the mode bits say.
            0x20..=0x23 => {
                n.modrm = Some(a.next()?);
                0
            }
            0x04 | 0x0A | 0x0C | 0x24..=0x27 | 0x36 | 0x39 | 0x3B..=0x3F | 0x7A | 0x7B => return None,
            0x05..=0x09 | 0x0B | 0x0E | 0x30..=0x35 | 0x37 | 0x77 | 0xA0..=0xA2 | 0xA8..=0xAA | 0xC8..=0xCF => 0,
            0x80..=0x8F => {
                n.jump = Some(a.i32()?);
                0
            }
            o => {
                (n.modrm, n.rip) = a.modrm().map(|(m, r)| (Some(m), r))?;
                match o {
                    // 3DNow!: the operation is the last byte.
                    0x0F | 0x70..=0x73 | 0xA4 | 0xAC | 0xBA | 0xC2 | 0xC4..=0xC6 => 1,
                    // SSE4a: EXTRQ and INSERTQ of registers with two immediates; else it is VMREAD.
                    0x78 if (small && repeat == 0 || repeat == 0xF2) && n.modrm >= Some(0xC0) => 2,
                    _ => 0,
                }
            }
        }
    } else {
        match op {
            0x06 | 0x07 | 0x0E | 0x16 | 0x17 | 0x1E | 0x1F | 0x27 | 0x2F | 0x37 | 0x3F | 0x60 | 0x61 | 0x82 | 0x9A | 0xD4..=0xD6 | 0xEA => return None,
            0x00..=0x03 | 0x08..=0x0B | 0x10..=0x13 | 0x18..=0x1B | 0x20..=0x23 | 0x28..=0x2B | 0x30..=0x33 | 0x38..=0x3B | 0x63 | 0x69 | 0x6B | 0x80..=0x8F | 0xC0 | 0xC1 | 0xC6 | 0xC7 | 0xD0..=0xD3 | 0xD8..=0xDF | 0xF6 | 0xF7 | 0xFE | 0xFF => {
                let (m, rip) = a.modrm()?;
                (n.modrm, n.rip) = (Some(m), rip);
                match op {
                    0x69 | 0x81 | 0xC7 => z,
                    0x6B | 0x80 | 0x83 | 0xC0 | 0xC1 | 0xC6 => 1,
                    // Of these two groups only TEST has one.
                    0xF6 if m >> 3 & 7 < 2 => 1,
                    0xF7 if m >> 3 & 7 < 2 => z,
                    _ => 0,
                }
            }
            // Before the ones by column: the low three bits 4 and 5 below 40 are AL and rAX with an immediate.
            0x00..=0x3F => if op & 1 == 0 { 1 } else { z },
            0x68 | 0xA9 => z,
            0x6A | 0xA8 | 0xB0..=0xB7 | 0xCD | 0xE4..=0xE7 => 1,
            0x70..=0x7F | 0xE0..=0xE3 | 0xEB => {
                n.jump = Some(a.next()? as i8 as i32);
                0
            }
            // A full address, 32 bits of it with 67.
            0xA0..=0xA3 => if short { 4 } else { 8 },
            0xB8..=0xBF => if wide { 8 } else { z },
            0xC2 | 0xCA => 2,
            0xC8 => 3,
            // Always 32 bits here: 66 does not shorten a near jump on an Intel processor.
            0xE8 | 0xE9 => {
                n.jump = Some(a.i32()?);
                0
            }
            _ => 0,
        }
    };
    a.skip(imm)?;
    if short {
        n.rip = None;
    }
    n.len = a.i;
    Some(n)
}
