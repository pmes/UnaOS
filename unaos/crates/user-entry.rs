// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// The entry of the native programs that are written in plain Rust, included by each (`include!`). The kernel enters a
// program as if by a jump, with a stack pointer that is a multiple of 16, on both processors. A Rust function expects a
// call: this is that call. `main_entry` does not return. On x86_64 the first 64 bytes stay instructions that ring 3 can
// run, which is what scripts/elf-entry-check.sh reads.

#[cfg(target_arch = "x86_64")]
core::arch::global_asm!(
    ".section .text.entry,\"ax\"", ".globl _start", "_start:", "xor ebp, ebp", "call {main}", "2: jmp 2b", ".balign 64, 0x90", ".text",
    main = sym main_entry);
#[cfg(target_arch = "aarch64")]
core::arch::global_asm!(
    ".section .text.entry,\"ax\"", ".globl _start", "_start:", "mov x29, xzr", "bl {main}", "2: b 2b", ".text",
    main = sym main_entry);
