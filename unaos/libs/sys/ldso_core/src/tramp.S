// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFBUILD6 (B360): the ring-3 half of the loader — ONE code page (R+X) followed by ONE data page (RW) the loader
// fills. Position-independent: every data reference is RIP-relative to .Lb + 4096. `tools/gen_tramp.py` assembles this
// file and writes `src/tramp_bytes.rs` (the bytes + entry offsets); `tests/tramp.rs` re-assembles and compares.
//
// Data page slots (offset from the data page): see `DATA_*` in lib.rs. The kernel's gates are private syscalls
// 7504..7507 (dlopen, dlsym, dlclose, dladdr); the host runner points the G_* slots at its own functions instead.
        .intel_syntax noprefix
        .text
        .globl tramp_base
tramp_base:
.Lb:
        .set D, 4096
        .set REAL_MAIN, D + 0x00
        .set LIBC_START, D + 0x08
        .set INIT_LIST, D + 0x10
        .set FINI_LIST, D + 0x18
        .set ATEXIT, D + 0x20
        .set G_OPEN, D + 0x28
        .set G_SYM, D + 0x30
        .set G_CLOSE, D + 0x38
        .set ERRSTR, D + 0x40
        .set OBJ_TAB, D + 0x48
        .set OBJ_N, D + 0x50
        .set PENDING, D + 0x58
        .set G_ADDR, D + 0x60
        .set REAL_ENTRY, D + 0x68
        .set WALK, D + 0x70

// The program's entry point, in front of its own (LDSORELRO, SR2138): once the loader has stored every relocation it can, the
// program calls the resolvers of its indirect functions and gives up write access to its RELRO pages, before any other
// code of it runs. rsp (argc) and rdx (the atexit function the kernel may pass) reach the real entry unchanged.
        .globl t_entry
t_entry:
        push    rdx
        mov     rdi, qword ptr [rip + .Lb + WALK]
        call    t_walk
        pop     rdx
        jmp     qword ptr [rip + .Lb + REAL_ENTRY]

// walk(record): record = {resolver list, range list, constructors...}. A resolver entry is {slot, resolver, addend}, ended by
// resolver 0; a range is {address, length}, ended by address 0. The last range is the record itself, so what is
// read from it afterwards (the constructor and destructor lists) cannot have been changed by the program.
t_walk:
        push    rbp
        mov     rbp, rsp
        push    rbx
        push    r12
        and     rsp, -16
        mov     rbx, qword ptr [rdi]
        mov     r12, qword ptr [rdi + 8]
1:      mov     rax, qword ptr [rbx + 8]
        test    rax, rax
        jz      2f
        call    rax
        add     rax, qword ptr [rbx + 16]
        mov     rcx, qword ptr [rbx]
        mov     qword ptr [rcx], rax
        add     rbx, 24
        jmp     1b
2:      mov     rdi, qword ptr [r12]
        test    rdi, rdi
        jz      3f
        mov     rsi, qword ptr [r12 + 8]
        mov     edx, 1                  // PROT_READ
        mov     eax, 10                 // mprotect
        syscall
        test    eax, eax
        jnz     4f
        add     r12, 16
        jmp     2b
3:      lea     rsp, [rbp - 16]
        pop     r12
        pop     rbx
        pop     rbp
        ret
// A page that ought to be read-only and is not: said, and the program does not go on.
4:      mov     edi, 2
        lea     rsi, [rip + .Lrefused]
        mov     edx, 44                 // the line's length, held below
        mov     eax, 1
        syscall
        mov     edi, 127
        mov     eax, 231                // exit_group
        syscall
        ud2
.Lrefused:
        .ascii  "ldso: mprotect of a RELRO range was refused\n"
        .if     . - .Lrefused != 44
        .error  "the length of the refusal line"
        .endif
        .p2align 4, 0xCC

// __libc_start_main(main, argc, argv, init, fini, rtld_fini): keep main, hand libc our hook instead.
        .globl t_start_main
t_start_main:
        mov     qword ptr [rip + .Lb + REAL_MAIN], rdi
        lea     rdi, [rip + .Lmain_hook]
        jmp     qword ptr [rip + .Lb + LIBC_START]

// main_hook(argc, argv, envp): libc and TLS are up — run every other object's constructors (deps first), register the
// fini runner with atexit, then the real main.
        .globl t_main_hook
t_main_hook:
.Lmain_hook:
        push    rbx
        push    r12
        push    r13
        push    r14
        sub     rsp, 8
        mov     r12d, edi
        mov     r13, rsi
        mov     r14, rdx
        mov     rbx, qword ptr [rip + .Lb + INIT_LIST]
        test    rbx, rbx
        jz      2f
1:      mov     rax, qword ptr [rbx]
        test    rax, rax
        jz      2f
        mov     edi, r12d
        mov     rsi, r13
        mov     rdx, r14
        call    rax
        add     rbx, 8
        jmp     1b
2:      mov     rax, qword ptr [rip + .Lb + ATEXIT]
        test    rax, rax
        jz      3f
        cmp     qword ptr [rip + .Lb + FINI_LIST], 0
        je      3f
        lea     rdi, [rip + .Lfini_hook]
        call    rax
3:      mov     edi, r12d
        mov     rsi, r13
        mov     rdx, r14
        add     rsp, 8
        pop     r14
        pop     r13
        pop     r12
        pop     rbx
        jmp     qword ptr [rip + .Lb + REAL_MAIN]

        .globl t_fini_hook
t_fini_hook:
.Lfini_hook:
        push    rbx
        mov     rbx, qword ptr [rip + .Lb + FINI_LIST]
1:      mov     rax, qword ptr [rbx]
        test    rax, rax
        jz      2f
        call    rax
        add     rbx, 8
        jmp     1b
2:      pop     rbx
        ret

// Take the record the loader left for the objects a dlopen just loaded: walk it, then run the constructors behind its two words.
t_run_pending:
        push    rbx
        xor     ebx, ebx
        xchg    qword ptr [rip + .Lb + PENDING], rbx
        test    rbx, rbx
        jz      2f
        mov     qword ptr [rip + .Lb + WALK], rbx
        mov     rdi, rbx
        call    t_walk
        add     rbx, 16
1:      mov     rax, qword ptr [rbx]
        test    rax, rax
        jz      2f
        call    rax
        add     rbx, 8
        jmp     1b
2:      pop     rbx
        ret

        .globl t_dlopen
t_dlopen:
        push    rbx
        call    qword ptr [rip + .Lb + G_OPEN]
        mov     rbx, rax
        call    t_run_pending
        mov     rax, rbx
        pop     rbx
        ret

        .globl t_dlsym
t_dlsym:
        push    rbx                     // for the stack's alignment
        call    qword ptr [rip + .Lb + G_SYM]
        test    rax, rax                // the kernel's gate may answer -errno: that is handed on
        js      1f
        btr     rax, 62                 // DLSYM_RESOLVER
        jnc     1f
        call    rax
1:      pop     rbx
        ret

        .globl t_dlclose
t_dlclose:
        jmp     qword ptr [rip + .Lb + G_CLOSE]

        .globl t_dladdr
t_dladdr:
        jmp     qword ptr [rip + .Lb + G_ADDR]

        .globl t_dlerror
t_dlerror:
        mov     rax, qword ptr [rip + .Lb + ERRSTR]
        mov     qword ptr [rip + .Lb + ERRSTR], 0
        ret

// __tls_get_addr(&{module, offset}). `module` is what the loader wrote: for an object of the start-up set (or a later one placed
// in every thread) its block's distance from tp, which is never positive; for one dlopened later (LDSOTLS, SR2139) the address of
// its record {block's offset, flag's offset, image, image length}. Such a block is inside every thread's static TLS already,
// all zero; the thread copies the initial image in at its own first use. The flag is this thread's word for this object.
        .globl t_tls_get_addr
t_tls_get_addr:
        mov     rax, qword ptr [rdi]
        test    rax, rax
        jg      1f
        add     rax, qword ptr fs:[0]
        add     rax, qword ptr [rdi + 8]
        ret
1:      mov     rcx, qword ptr fs:[0]
        mov     rdx, qword ptr [rax + 8]
        cmp     qword ptr [rcx + rdx], 0
        je      3f
2:      add     rcx, qword ptr [rax]
        add     rcx, qword ptr [rdi + 8]
        mov     rax, rcx
        ret
// The copy, with no lock and no system call: only this thread can be in it, or a signal handler on top of it, which then does all
// of it and may go on to write. So a word is stored only while the flag is clear and only where the block is still zero, in one
// instruction, and the copy ends when a handler has finished it. (Signals are not masked: UnaOS keeps ONE mask for a process, and two
// threads saving and restoring it across each other would leave every signal blocked.) What is left: a handler that comes exactly
// between the look at the flag and the store, and writes ZERO over an initial value that is not, finds that value back.
3:      mov     r11, rax
        add     rdx, rcx                // the flag
        mov     r9, qword ptr [r11]
        add     r9, rcx                 // the block
        mov     rsi, qword ptr [r11 + 16]
        mov     rcx, qword ptr [r11 + 24]
4:      cmp     qword ptr [rdx], 0
        jne     6f
        sub     rcx, 8
        jb      5f
        mov     r8, qword ptr [rsi]
        xor     eax, eax
        cmpxchg qword ptr [r9], r8
        add     rsi, 8
        add     r9, 8
        jmp     4b
5:      add     rcx, 8                  // the last 0..7 bytes
        jz      7f
        cmp     qword ptr [rdx], 0
        jne     6f
        mov     r8b, byte ptr [rsi]
        xor     eax, eax
        cmpxchg byte ptr [r9], r8b
        inc     rsi
        inc     r9
        sub     rcx, 9
        jmp     5b
7:      mov     qword ptr [rdx], 1
6:      mov     rax, r11
        mov     rcx, qword ptr fs:[0]
        jmp     2b

// dl_iterate_phdr(cb, data): walk the loader's table of 64-byte dl_phdr_info records.
        .globl t_dl_iterate_phdr
t_dl_iterate_phdr:
        push    rbx
        push    r12
        push    r13
        push    r14
        sub     rsp, 8
        mov     r12, rdi
        mov     r13, rsi
        xor     ebx, ebx
1:      cmp     rbx, qword ptr [rip + .Lb + OBJ_N]
        jae     3f
        mov     rdi, rbx
        shl     rdi, 6
        add     rdi, qword ptr [rip + .Lb + OBJ_TAB]
        mov     esi, 64
        mov     rdx, r13
        call    r12
        test    eax, eax
        jnz     4f
        inc     rbx
        jmp     1b
3:      xor     eax, eax
4:      add     rsp, 8
        pop     r14
        pop     r13
        pop     r12
        pop     rbx
        ret

// The kernel's gates (UnaOS): G_OPEN/G_SYM/G_CLOSE point here; the host runner points them at its own functions.
        .globl t_gate_open
t_gate_open:
        mov     eax, 7504
        syscall
        ret
        .globl t_gate_sym
t_gate_sym:
        mov     eax, 7505
        syscall
        ret
        .globl t_gate_close
t_gate_close:
        mov     eax, 7506
        syscall
        ret
        .globl t_gate_addr
t_gate_addr:
        mov     eax, 7507
        syscall
        ret
        .globl tramp_end
tramp_end:
