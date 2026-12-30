// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The seccomp filter of a table. It only sorts: a call goes straight through where the layer answers as Linux does and the
//! registers alone show it, and to the supervisor otherwise. Refusals go to the supervisor too, so that every one is counted.

use crate::read::{Kind, Table};
use libc::{SECCOMP_RET_ALLOW, SECCOMP_RET_KILL_PROCESS, SECCOMP_RET_USER_NOTIF, sock_filter};

/// Third argument the patched vDSO gives `clock_gettime`: the text rounds to a millisecond itself, so the call may pass.
pub const CLOCK_MAGIC: u32 = 0x554e_414c;
/// A write into a pipe up to this size is whole or not at all on both systems.
pub const PIPE_BUF: u32 = 4096;
const ARCH_X86_64: u32 = 0xc000_003e;

const LD: u16 = 0x20; // BPF_LD | BPF_W | BPF_ABS
const AND: u16 = 0x54; // BPF_ALU | BPF_AND | BPF_K
const JEQ: u16 = 0x15;
const JGT: u16 = 0x25;
const RET: u16 = 0x06;

/// One test in a call's block: if it holds, the block's other answer is given at once.
enum Test {
    Above(usize, u32),
    MaskIs(usize, u32, u32),
}

fn ins(code: u16, jt: u8, jf: u8, k: u32) -> sock_filter {
    sock_filter { code, jt, jf, k }
}

/// `(tests, answer when one holds, answer when none does)`
fn block(tests: &[Test], hit: u32, miss: u32) -> Vec<sock_filter> {
    let mut b = Vec::new();
    for t in tests {
        match t {
            Test::Above(a, v) => {
                b.push(ins(LD, 0, 0, 16 + 8 * *a as u32 + 4));
                b.push(ins(JEQ, 1, 0, 0));
                b.push(ins(RET, 0, 0, hit));
                b.push(ins(LD, 0, 0, 16 + 8 * *a as u32));
                b.push(ins(JGT, 0, 1, *v));
                b.push(ins(RET, 0, 0, hit));
            }
            Test::MaskIs(a, m, v) => {
                b.push(ins(LD, 0, 0, 16 + 8 * *a as u32));
                b.push(ins(AND, 0, 0, *m));
                b.push(ins(JEQ, 0, 1, *v));
                b.push(ins(RET, 0, 0, hit));
            }
        }
    }
    b.push(ins(RET, 0, 0, miss));
    b
}

pub fn program(t: &Table) -> Vec<sock_filter> {
    let (yes, ask) = (SECCOMP_RET_ALLOW, SECCOMP_RET_USER_NOTIF);
    let mut f = vec![ins(LD, 0, 0, 4), ins(JEQ, 1, 0, ARCH_X86_64), ins(RET, 0, 0, SECCOMP_RET_KILL_PROCESS)];
    let served = |nr: u32| t.sub.iter().filter(move |((n, _), e)| *n == nr && e.kind == Kind::Linux).map(|((_, s), _)| *s as u32);
    for (nr, e) in &t.acts {
        let b = match &e.kind {
            Kind::Const(_) => continue,
            Kind::Linux if *nr == 231 => continue, // the end of a process: its peak memory is read then
            Kind::Linux => block(&[], ask, yes),
            Kind::Shape(s) => match s.as_str() {
                "read" => block(&[Test::Above(2, t.limits.rw_clamp as u32)], ask, yes),
                "write" => block(&[Test::Above(2, PIPE_BUF)], ask, yes),
                "madvise" => block(&[Test::MaskIs(2, u32::MAX, 4), Test::MaskIs(2, u32::MAX, 8)], yes, ask),
                "mprotect" => block(&[Test::MaskIs(2, 6, 6)], ask, yes),
                "poll" => block(&[Test::Above(1, t.limits.poll as u32)], ask, yes),
                "waitid" | "lseek" => block(&[Test::Above(if s == "lseek" { 2 } else { 0 }, 2)], ask, yes),
                "wait4" => block(&[Test::Above(3, 0)], ask, yes),
                "sleep" if *nr == 35 => block(&[], ask, yes),
                "sleep" => block(&[Test::Above(1, 0)], ask, yes),
                "getrandom" => block(&[Test::Above(1, 4096)], ask, yes),
                "fcntl" => block(&served(*nr).map(|c| Test::MaskIs(1, u32::MAX, c)).collect::<Vec<_>>(), yes, ask),
                "clock" | "clock+wall" if *nr == 228 => block(&[Test::MaskIs(2, u32::MAX, CLOCK_MAGIC)], yes, ask),
                // private operations the layer serves; a deadline on the real-time clock is asked about
                "futex" => {
                    let mut v = vec![Test::MaskIs(1, 0x80, 0)];
                    v.push(Test::MaskIs(1, 0x17f, 0x109));
                    let mut b = block(&v, ask, ask);
                    b.pop();
                    b.extend(block(&served(*nr).map(|c| Test::MaskIs(1, 0x7f, c)).collect::<Vec<_>>(), yes, ask));
                    b
                }
                _ => continue,
            },
        };
        f.push(ins(LD, 0, 0, 0));
        f.push(ins(JEQ, 0, b.len() as u8, *nr));
        assert!(b.len() < 256, "a block the filter cannot jump over");
        f.extend(b);
    }
    f.push(ins(RET, 0, 0, ask));
    f
}
