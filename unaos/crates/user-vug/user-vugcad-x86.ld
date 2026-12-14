/* SPDX-License-Identifier: GPL-3.0-or-later
   Copyright (C) 2026 The Architect & Una

   VUGF2 C3 link script for the x86 VUGCAD.ELF (the `vugcad` bin of user-vug, feature `cad`): the ELF-window shape
   of user-una-x86.ld, linked at the ABSOLUTE ring-3 VA 0x10000200000 = una_abi::USER_XWIN_VA_X86, so the
   kernel places it in the ELF window (every segment at its p_vaddr from heap frames, BSS zeroed, the stack at the
   window top sized by PT_GNU_STACK from `-z stack-size=`, SYS_SBRK from the page after the last segment). The CAD
   cores, the frame and the document live in that heap. NO PHDRS clause (with one, lld leaves PT_GNU_STACK's p_memsz
   0); `.note.unaos.app` (EXECNAME's app note, flags bit0 = windowed) is KEPT under its own PT_NOTE. */

ENTRY(_start)

SECTIONS
{
    . = 0x10000200000;
    .text : {
        KEEP(*(.text.entry))
        *(.text .text.*)
    }
    ASSERT(_start == 0x10000200000, "user-vugcad (x86): _start must open the ELF window (the kernel's model test reads the lowest PT_LOAD)")

    /* EXECNAME (B322, R82): the program's launch declaration (una_abi::AppNote), KEPT here — ahead of the
       /DISCARD/ *(.note*) line below, and the first matching rule wins — inside the text segment and under
       its own PT_NOTE header, so the shell finds it by program header after --strip-all. */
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
