/* SPDX-License-Identifier: GPL-3.0-or-later
   Copyright (C) 2026 The Architect & Una

   WAITPID link script for WAITPID.ELF (aarch64): user-midden.ld's shape, linked at the absolute EL0 VA
   0x7840200000 = una_abi::USER_XWIN_VA_ARM (the aarch64 ELF window, arch/aarch64/xwin.rs). NO PHDRS clause: with
   one, lld leaves PT_GNU_STACK's p_memsz 0. */

ENTRY(_start)

SECTIONS
{
    . = 0x7840200000;
    .text : {
        KEEP(*(.text.entry))
        *(.text .text.*)
    }
    ASSERT(_start == 0x7840200000, "user-waitpid (aarch64): _start must open the ELF window (the kernel's model test reads the lowest PT_LOAD)")

    /* EXECNAME (B322, R82): the launch declaration (una_abi::AppNote), KEPT ahead of the DISCARD rule below
       (the first matching rule wins); lld gives an allocated SHT_NOTE output section its own PT_NOTE. */
    .note.unaos.app : { KEEP(*(.note.unaos.app)) }

    . = ALIGN(0x1000);
    .rodata : {
        *(.rodata .rodata.*)
    }
    . = ALIGN(0x1000);
    .data : {
        *(.data .data.*)
    }
    .bss : {
        *(.bss .bss.*)
        *(COMMON)
    }

    /DISCARD/ : {
        *(.eh_frame*) *(.comment) *(.note.gnu*) *(.note.GNU*) *(.dynamic) *(.dynsym) *(.dynstr) *(.gnu.hash) *(.hash) *(.rela*) *(.got*) *(.plt*)
    }
}
