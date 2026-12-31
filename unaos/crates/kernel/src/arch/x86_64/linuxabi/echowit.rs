// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel (tests). `tests linuxecho` (LEDGER SR10929, ECHO): what is typed to a Linux program is shown while its terminal says
//! `ECHO`, and a password is not.
//!
//! The program is assembled into the kernel. It reads a line; clears `ECHO` (`TCSETSF`), prompts, and reads a password; sets it again; clears `ICANON` and
//! `ECHO` and reads one key without an Enter; restores, and reads a last line. It exits with a bit for each thing it saw: 1 `TCGETS` says
//! `ECHO`, `ICANON` and `ISIG`; 2 the first line is `ab`; 4 `TCGETS` says `ECHO` is clear; 8 the password's length, with one key erased; 16 one
//! key; 32 the last line. The keys go in where a keyboard's do. What the shell window has in its prompt's place is read from the
//! window's own console: `abc` and after Backspace `ab`; `password: ` and never more; `cd` at the end; and the shell's prompt when it is over.
//!
//! `:: LINUXECHO: exit=63 key=1 erased=1 hidden=1 again=1 prompt=1 -> PASS|FAIL ::`

use super::keys;
use crate::arch::{ms, sched::sleep_ms};
use alloc::string::String;
use core::sync::atomic::Ordering::Acquire;

core::arch::global_asm!(
    ".pushsection .rodata.linuxecho,\"a\",@progbits",
    ".global linuxecho_start",
    ".global linuxecho_end",
    ".type linuxecho_start, @object",
    ".type linuxecho_end, @object",
    "linuxecho_start:",
    "sub rsp, 512",
    "xor ebx, ebx",
    "mov r12d, 0x5401", // TCGETS
    "call 7f",
    "mov eax, [rsp+12]",
    "and eax, 11",
    "cmp eax, 11",
    "jne 2f",
    "or ebx, 1",
    "2:",
    "call 8f",
    "cmp eax, 3",
    "jne 2f",
    "cmp word ptr [rsp+128], 0x6261", // "ab"
    "jne 2f",
    "or ebx, 2",
    "2:",
    "and dword ptr [rsp+12], -9", // ECHO off
    "mov r12d, 0x5404",           // TCSETSF
    "call 7f",
    "mov dword ptr [rsp+12], -1",
    "mov r12d, 0x5401",
    "call 7f",
    "mov eax, [rsp+12]",
    "and eax, 11",
    "cmp eax, 3",
    "jne 2f",
    "or ebx, 4",
    "2:",
    "mov rax, 0x64726f7773736170", // "password"
    "mov [rsp+128], rax",
    "mov word ptr [rsp+136], 0x203a", // ": "
    "mov edx, 10",
    "call 9f",
    "call 8f",
    "cmp eax, 5",
    "jne 2f",
    "or ebx, 8",
    "2:",
    "and dword ptr [rsp+12], -11", // ICANON and ECHO off
    "mov r12d, 0x5402",
    "call 7f",
    "call 8f",
    "cmp eax, 1",
    "jne 2f",
    "or ebx, 16",
    "2:",
    "or dword ptr [rsp+12], 10",
    "mov r12d, 0x5403",
    "call 7f",
    "mov byte ptr [rsp+128], 10",
    "mov edx, 1",
    "call 9f",
    "call 8f",
    "cmp eax, 3",
    "jne 2f",
    "cmp word ptr [rsp+128], 0x6463", // "cd"
    "jne 2f",
    "or ebx, 32",
    "2:",
    "mov edi, ebx",
    "mov eax, 231",
    "syscall",
    "ud2",
    "7:", // ioctl(0, r12, the settings)
    "xor edi, edi",
    "mov esi, r12d",
    "lea rdx, [rsp+8]",
    "mov eax, 16",
    "syscall",
    "ret",
    "8:", // read(0, buffer, 64)
    "xor edi, edi",
    "lea rsi, [rsp+136]",
    "mov edx, 64",
    "xor eax, eax",
    "syscall",
    "ret",
    "9:", // write(1, buffer, edx)
    "mov edi, 1",
    "lea rsi, [rsp+136]",
    "mov eax, 1",
    "syscall",
    "ret",
    "linuxecho_end:",
    ".size linuxecho_start, linuxecho_end - linuxecho_start",
    ".byte 0",
    ".size linuxecho_end, 1",
    ".popsection",
);

unsafe extern "C" {
    static linuxecho_start: u8;
    static linuxecho_end: u8;
}

const PROG: &str = "/home/una/LINUXECHO.LNX";

fn lay() -> bool {
    // SAFETY: the two labels bound the bytes assembled above, in the kernel's read-only data.
    let code = unsafe {
        let (a, z) = (&raw const linuxecho_start, &raw const linuxecho_end);
        core::slice::from_raw_parts(a, z as usize - a as usize)
    };
    let mt = crate::fs::bootdisk::live_table();
    matches!(mt.stat(PROG), Err(crate::fs::vfs::VfsError::NoSuchPath)) && mt.put_file(PROG, &super::history::elf(code), &super::sys::who()).is_ok()
}

pub fn typed(s: &[u8]) {
    for &b in s {
        crate::pal::push_event(crate::pal::Event::Key(b));
        sleep_ms(15);
    }
}

pub fn wait(bound_ms: u64, f: impl Fn() -> bool) -> bool {
    let t0 = ms();
    while !f() && ms().saturating_sub(t0) < bound_ms {
        sleep_ms(5);
    }
    f()
}

fn on_glass() -> Option<String> {
    crate::shelltask::LIVE_SHOWN.lock().clone()
}

/// The window comes to show `s` within a second, and shows it still when the program has waited for `rest_ms` more.
fn shows(s: Option<&str>, rest_ms: u64) -> bool {
    let is = || on_glass().as_deref() == s;
    let came = wait(1000, is);
    sleep_ms(rest_ms);
    came && is()
}

pub fn selftest() {
    if !lay() {
        serial_println!(":: LINUXECHO: -> SKIP reason=no-program ::");
        return;
    }
    crate::video::dock::post_launch(crate::video::dock::PinnedApp::Shell);
    sleep_ms(2000);
    let mut con = crate::console::Console::new();
    con.mark_in_window();
    let up = crate::shelltask::submit("linux /home/una/LINUXECHO.LNX", &mut con) && wait(20_000, || super::BLOCKED.load(Acquire) == 1 && keys::looked());
    typed(b"abc");
    let key = up && shows(Some("abc"), 0);
    typed(b"\x08");
    let erased = shows(Some("ab"), 0);
    typed(b"\n");
    let mut hidden = shows(Some("password: "), 200);
    for c in b"pwzy\x08z" {
        typed(&[*c]);
        hidden &= shows(Some("password: "), 40); // after each key: the prompt, and nothing else
    }
    typed(b"\n");
    sleep_ms(300);
    typed(b"q"); // no Enter
    sleep_ms(300);
    typed(b"cd");
    let again = shows(Some("cd"), 0);
    typed(b"\n");
    let ended = wait(10_000, || !keys::open());
    let exit = super::EXIT_CODE.load(Acquire);
    let prompt = shows(None, 100);
    if !ended {
        typed(b"\x03");
    }
    let _ = crate::fs::bootdisk::live_table().unlink(PROG, crate::fs::vfs::KERNEL_PRINCIPAL);
    let pass = key && erased && hidden && again && ended && prompt && exit == 63;
    serial_println!(
        ":: LINUXECHO: exit={} key={} erased={} hidden={} again={} prompt={} -> {} ::",
        exit, key as u8, erased as u8, hidden as u8, again as u8, prompt as u8, if pass { "PASS" } else { "FAIL" }
    );
}
