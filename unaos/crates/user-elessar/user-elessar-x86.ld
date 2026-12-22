/* SPDX-License-Identifier: GPL-3.0-or-later
   Copyright (C) 2026 The Architect & Una

   SHELLPLAT "Elessar" (LEDGER SR10297): ELESSAR.ELF for x86_64, linked at the ring-3 ELF window's fixed address
   una_abi::USER_XWIN_VA_X86 (the shape of user-holocron's script). No PHDRS clause: with one, lld leaves PT_GNU_STACK's
   size 0 and the kernel gives the program the default stack. */

ENTRY(_start)

SECTIONS
{
    . = 0x10000200000;
    .text : {
        KEEP(*(.text.entry))
        *(.text .text.*)
    }
    ASSERT(_start == 0x10000200000, "user-elessar-x86: _start must open the ELF window (the kernel's model test reads the lowest PT_LOAD)")

    .note.unaos.app : { KEEP(*(.note.unaos.app)) }


    /* Force the data segment onto its own page so text/data never share a leaf. */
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
