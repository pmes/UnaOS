// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! UnaOS gives a program no vDSO, so its clocks are system calls. Linux's vDSO answers them without one, where no filter can
//! see. Here the text of the vDSO is replaced, image by image, with stubs that make the call.

use crate::filter::CLOCK_MAGIC;

/// `(offset in the vDSO, code)` for each clock function of the running kernel's vDSO.
/// `wall`: the date clocks tell the date; else every clock is the monotonic one.
pub fn patches(wall: bool) -> Result<Vec<(u64, Vec<u8>)>, String> {
    let base = unsafe { libc::getauxval(33) } as *const u8;
    if base.is_null() {
        return Ok(Vec::new());
    }
    let rd = |o: usize, n: usize| -> u64 {
        let mut b = [0u8; 8];
        for (i, x) in b.iter_mut().enumerate().take(n) {
            *x = unsafe { *base.add(o + i) };
        }
        u64::from_le_bytes(b)
    };
    let (shoff, shnum) = (rd(40, 8) as usize, rd(60, 2) as usize);
    let mut out = Vec::new();
    for i in 0..shnum {
        let s = shoff + i * 64;
        if rd(s + 4, 4) != 11 {
            continue; // SHT_DYNSYM
        }
        let (off, size, link) = (rd(s + 24, 8) as usize, rd(s + 32, 8) as usize, rd(s + 40, 4) as usize);
        let strs = rd(shoff + link * 64 + 24, 8) as usize;
        for e in (off..off + size).step_by(24) {
            let mut name = String::new();
            let mut p = strs + rd(e, 4) as usize;
            while rd(p, 1) != 0 {
                name.push(rd(p, 1) as u8 as char);
                p += 1;
            }
            let (value, len) = (rd(e + 8, 8), rd(e + 16, 8) as usize);
            let code = match name.as_str() {
                "__vdso_clock_gettime" => clock_gettime(wall),
                "__vdso_gettimeofday" => call(96),
                "__vdso_time" => call(201),
                "__vdso_clock_getres" => call(229),
                "__vdso_getcpu" => call(309),
                _ => continue,
            };
            if code.len() > len {
                return Err(format!("{name} of this kernel's vDSO is {len} bytes, the stub {}", code.len()));
            }
            out.push((value, code));
        }
    }
    Ok(out)
}

fn call(nr: u32) -> Vec<u8> {
    let mut c = vec![0xb8];
    c.extend(nr.to_le_bytes());
    c.extend([0x0f, 0x05, 0xc3]);
    c
}

/// The clock cut to whole milliseconds (`now_ts`): the monotonic one, or with `wall` the date for 0, 5, 8 and 11 and the
/// supervisor's word for a number past 11.
fn clock_gettime(wall: bool) -> Vec<u8> {
    let mut c = if wall {
        vec![
            0x31, 0xd2, // xor edx, edx: no magic
            0x83, 0xff, 0x0b, 0x76, 0x08, // cmp edi, 11 ; jbe +8
            0xb8, 228, 0, 0, 0, 0x0f, 0x05, 0xc3, // mov eax, 228 ; syscall ; ret
            0xb8, 0x21, 0x09, 0, 0, // mov eax, 1 << 0 | 1 << 5 | 1 << 8 | 1 << 11
            0x0f, 0xa3, 0xf8, 0x0f, 0x93, 0xc0, 0x0f, 0xb6, 0xf8, // bt eax, edi ; setnc al ; movzx edi, al: 0 the date, 1 monotonic
        ]
    } else {
        vec![0xbf, 1, 0, 0, 0] // mov edi, CLOCK_MONOTONIC
    };
    c.push(0xba); // mov edx,
    c.extend(CLOCK_MAGIC.to_le_bytes());
    c.extend([0xb8, 228, 0, 0, 0, 0x0f, 0x05]); // mov eax, 228 ; syscall
    c.extend([0x85, 0xc0, 0x75, 0x1b]); // test eax, eax ; jnz ret
    c.extend([0x48, 0x8b, 0x46, 0x08]); // mov rax, [rsi+8]
    c.extend([0x31, 0xd2]); // xor edx, edx
    c.extend([0xb9, 0x40, 0x42, 0x0f, 0x00]); // mov ecx, 1000000
    c.extend([0x48, 0xf7, 0xf1]); // div rcx
    c.extend([0x48, 0x69, 0xc0, 0x40, 0x42, 0x0f, 0x00]); // imul rax, rax, 1000000
    c.extend([0x48, 0x89, 0x46, 0x08]); // mov [rsi+8], rax
    c.extend([0x31, 0xc0, 0xc3]); // xor eax, eax ; ret:
    c
}
