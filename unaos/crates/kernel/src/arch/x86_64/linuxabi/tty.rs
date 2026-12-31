// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel. The terminal a Linux program sees in the shell window (LEDGER SR10929, ECHO): its settings, and the line that is not
//! finished yet.
//!
//! `TCGETS` answers what holds, `TCSETS`, `TCSETSW` and `TCSETSF` change it. What is honoured: `ISIG`, `ICANON`, `ECHO`, `ECHONL`, `ICRNL`, the erase, kill,
//! end-of-file and interrupt characters, and `VMIN` 0 or more. Of the rest nothing is changed, and the next `TCGETS` shows that, as
//! `tcsetattr` has it: it succeeds when something could be done, and the program that cares asks again.
//!
//! The shell window takes whole lines. The line a program has begun, and behind it what the person types while `ECHO` is set, stands where
//! the shell's own prompt stands (`shelltask::live_line`), and becomes a line of the window when it is finished. With `ECHO` clear nothing of what is
//! typed is given to the window at all: a password is not drawn, and not kept.
//!
//! A run begins with the settings of a new terminal, whatever the program before it left.

use super::LinuxProc;
use alloc::string::String;
use core::sync::atomic::{AtomicBool, Ordering::{AcqRel, Release}};

pub const ICRNL: u32 = 0o400;
pub const ISIG: u32 = 0o1;
pub const ICANON: u32 = 0o2;
pub const ECHO: u32 = 0o10;
pub const ECHONL: u32 = 0o100;
/// Shown as set and not to be changed: how erase and kill are drawn, and the extended keys, which do nothing here.
const FIXED: u32 = 0o20 | 0o40 | 0o1000 | 0o4000 | 0o100000; // ECHOE ECHOK ECHOCTL ECHOKE IEXTEN
const CAN: u32 = ISIG | ICANON | ECHO | ECHONL;

const VINTR: usize = 0;
const VERASE: usize = 2;
const VKILL: usize = 3;
const VEOF: usize = 4;
const VMIN: usize = 6;

/// The kernel's `struct termios`: four flag words, the line discipline, 19 control characters.
const SIZE: usize = 36;

#[derive(Clone, Copy)]
pub struct Tio {
    iflag: u32,
    lflag: u32,
    cc: [u8; 19],
}

const NEW: Tio = Tio {
    iflag: ICRNL | 0o2000, // IXON
    lflag: ISIG | ICANON | ECHO | FIXED,
    cc: [3, 0x1c, 0x7f, 0x15, 4, 0, 1, 0, 0x11, 0x13, 0x1a, 0, 0x12, 0xf, 0x17, 0x16, 0, 0, 0],
};

static NOW: crate::sync::Mutex<Tio> = crate::sync::Mutex::new(NEW);
/// `TCSETSF`: what was typed and not read goes. The pump holds a part of it, so the pump does it.
static FLUSH: AtomicBool = AtomicBool::new(false);

pub fn now() -> Tio {
    x86_64::instructions::interrupts::without_interrupts(|| *NOW.lock())
}

fn set(t: Tio) {
    x86_64::instructions::interrupts::without_interrupts(|| *NOW.lock() = t);
}

/// A run begins.
pub fn reset() {
    set(NEW);
    super::job::reset();
    FLUSH.store(false, Release);
}

/// Was a flush asked for since the last look?
pub fn flush_asked() -> bool {
    FLUSH.swap(false, AcqRel)
}

impl Tio {
    pub fn has(&self, f: u32) -> bool {
        self.lflag & f != 0
    }

    /// Is `c` the control character `which`? A character set to 0 is switched off.
    fn is(&self, which: usize, c: u8) -> bool {
        c != 0 && self.cc[which] == c
    }

    pub fn intr(&self, c: u8) -> bool {
        self.has(ISIG) && self.is(VINTR, c)
    }

    pub fn eof(&self, c: u8) -> bool {
        self.is(VEOF, c)
    }

    pub fn kill(&self, c: u8) -> bool {
        self.is(VKILL, c)
    }

    /// The keyboard's Backspace is 8 and a terminal's is 0x7f: both erase, unless the program chose another character.
    pub fn erase(&self, c: u8) -> bool {
        self.is(VERASE, c) || (self.cc[VERASE] == 0x7f && c == 8)
    }

    /// The byte a program is given for `c` where no line is kept for it.
    pub fn raw(&self, c: u8) -> u8 {
        match c {
            b'\n' | b'\r' => if self.iflag & ICRNL != 0 { b'\n' } else { b'\r' },
            8 => 0x7f, // what a terminal's Backspace key sends
            _ => c,
        }
    }

    /// Does a read with nothing typed answer 0 at once?
    pub fn at_once(&self) -> bool {
        !self.has(ICANON) && self.cc[VMIN] == 0
    }

    fn bytes(&self) -> [u8; SIZE] {
        let mut b = [0u8; SIZE];
        b[0..4].copy_from_slice(&self.iflag.to_le_bytes());
        b[4..8].copy_from_slice(&0o5u32.to_le_bytes()); // OPOST ONLCR
        b[8..12].copy_from_slice(&0o277u32.to_le_bytes()); // B38400 CS8 CREAD
        b[12..16].copy_from_slice(&self.lflag.to_le_bytes());
        b[17..36].copy_from_slice(&self.cc);
        b
    }

    fn with(mut self, b: &[u8; SIZE]) -> Tio {
        let word = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        self.iflag = (self.iflag & !ICRNL) | (word(0) & ICRNL);
        self.lflag = (self.lflag & !CAN) | (word(12) & CAN);
        for i in [VINTR, VERASE, VKILL, VEOF, VMIN] {
            self.cc[i] = b[17 + i];
        }
        self
    }
}

/// `TCGETS`, `TCSETS`, `TCSETSW`, `TCSETSF` on the console, and the same four with `2` (`struct termios2`: two speeds behind it), which glibc asks since 2.42. `None`: another request.
pub fn ioctl(p: &mut LinuxProc, req: u64, arg: u64) -> Option<i64> {
    const EFAULT: i64 = 14;
    Some(match req {
        0x5401 => {
            if p.asp.copy_out(arg, &now().bytes(), false) { 0 } else { -EFAULT }
        }
        0x802C_542A => {
            let mut b = [0u8; SIZE + 8];
            b[..SIZE].copy_from_slice(&now().bytes());
            b[SIZE..SIZE + 4].copy_from_slice(&38400u32.to_le_bytes());
            b[SIZE + 4..].copy_from_slice(&38400u32.to_le_bytes());
            if p.asp.copy_out(arg, &b, false) { 0 } else { -EFAULT }
        }
        0x5402..=0x5404 | 0x402C_542B..=0x402C_542D => {
            let mut b = [0u8; SIZE];
            if !p.asp.copy_in(arg, &mut b) {
                return Some(-EFAULT);
            }
            set(now().with(&b));
            if matches!(req, 0x5404 | 0x402C_542D) {
                super::fd::stdin_clear();
                FLUSH.store(true, Release);
            }
            0
        }
        _ => return None,
    })
}

/// The unfinished line as it is shown: behind the last carriage return, without escapes, one byte a cell, its last thousand cells.
pub fn shown(pend: &str, edit: &str, echo: bool) -> String {
    let head = pend.trim_end_matches('\r');
    let head = &head[head.rfind('\r').map_or(0, |i| i + 1)..];
    let mut s = String::new();
    let mut esc = 0u8; // 1: ESC seen; 2: in a CSI, to its final byte
    for c in head.chars().chain(if echo { edit } else { "" }.chars()) {
        match (esc, c) {
            (0, '\x1b') => esc = 1,
            (0, ' '..='~') => s.push(c),
            (0, '\t') => s.push(' '),
            (0, '\x08') => drop(s.pop()),
            (0, c) if !c.is_control() => s.push('?'),
            (1, '[') => esc = 2,
            (1, _) | (2, '@'..='~') => esc = 0,
            _ => {}
        }
    }
    let cut = s.len().saturating_sub(1000);
    s.split_off(cut)
}

/// The unfinished line of one run, in the shell window. Dropped, the shell's prompt stands there again.
pub struct Line {
    on: bool,
    last: String,
    at: u64,
}

impl Line {
    pub fn begin(interactive: bool) -> Line {
        reset();
        let on = interactive && crate::shelltask::live_line(Some(""));
        Line { on, last: String::new(), at: 0 }
    }

    /// Is there a window that shows it?
    pub fn on(&self) -> bool {
        self.on
    }

    /// Show it as it is now, at most every 15 ms: a program may write faster than anybody reads.
    pub fn show(&mut self, pend: &str, edit: &str) {
        let ms = crate::arch::ms();
        if !self.on || ms.saturating_sub(self.at) < 15 {
            return;
        }
        self.at = ms;
        let s = shown(pend, edit, now().has(ECHO));
        if s != self.last {
            crate::shelltask::live_line(Some(&s));
            self.last = s;
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        reset();
        if self.on {
            crate::shelltask::live_line(None);
        }
    }
}
