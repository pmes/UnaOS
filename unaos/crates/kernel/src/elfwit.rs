// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — witness (the native program loaders: programs built in place and run through the real launcher)
//!
//! `tests nativepie` (NATIVEPIE, LEDGER SR11077), both arches: a position-independent program whose data holds the
//! address of a word of its own is relocated, finds that word where the address says, reads its own ELF header and first
//! program header at the base of the window, as a program's start code does, and cannot write the part that is
//! read-only once relocated; the same program with a relocation kind the loader does not apply, or one that writes into
//! its code, is refused by name and leaves no page behind.
//! `tests elfbss` (STORMFAULT, rmbp-ledger B351), x86_64: moved here from the loader, unchanged.

use elf_core::native::ET_DYN;

const EHDR_SIZE: usize = 64;
const PHDR_SIZE: usize = 56;

const CODE: usize = 0x200;
const RELA: usize = 0x300;
const DYNAMIC: usize = 0x340;
const TEXT_END: usize = 0x400;
/// Where the program is linked: the address table (read-only once relocated), and the page it points into.
const TABLE: u64 = 0x1000;
const WORD: u64 = 0x2008;

/// The file's first eight bytes: \x7fELF, 64-bit, little-endian, version 1.
const IDENT: u64 = 0x0001_0102_464C_457F;

/// The program: exit 0 when the address in the table is the word's own address, and the file's first bytes and a first
/// program header of type PT_LOAD are at the window's base, else 1; `write` = store to the table first.
#[cfg(target_arch = "x86_64")]
fn code(write: bool) -> alloc::vec::Vec<u8> {
    let mut c: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
    let lea = |c: &mut alloc::vec::Vec<u8>, op: [u8; 3], to: u64| {
        let next = (CODE + c.len() + 7) as i64;
        c.extend_from_slice(&op);
        c.extend_from_slice(&((to as i64 - next) as i32).to_le_bytes());
    };
    lea(&mut c, [0x48, 0x8D, 0x05], TABLE); // lea rax, [rip + TABLE]
    lea(&mut c, [0x48, 0x8D, 0x0D], WORD); // lea rcx, [rip + WORD]
    if write {
        c.extend_from_slice(&[0x48, 0x89, 0x08]); // mov [rax], rcx
    }
    c.extend_from_slice(&[0x48, 0x8B, 0x00]); // mov rax, [rax]
    c.extend_from_slice(&[0x31, 0xFF, 0x48, 0x39, 0xC8, 0x40, 0x0F, 0x95, 0xC7]); // xor edi, edi; cmp rax, rcx; setne dil
    c.extend_from_slice(&[0x48, 0xBA]); // movabs rdx, the window's base
    c.extend_from_slice(&una_abi::USER_XWIN_VA.to_le_bytes());
    c.extend_from_slice(&[0x48, 0xB9]); // movabs rcx, IDENT
    c.extend_from_slice(&IDENT.to_le_bytes());
    c.extend_from_slice(&[0x48, 0x39, 0x0A, 0x0F, 0x95, 0xC0, 0x40, 0x08, 0xC7]); // cmp [rdx], rcx; setne al; or dil, al
    c.extend_from_slice(&[0x83, 0x7A, 0x40, 0x01, 0x0F, 0x95, 0xC0, 0x40, 0x08, 0xC7]); // cmp dword [rdx + 64], 1; setne al; or dil, al
    c.push(0xB8); // mov eax, SYS_EXIT
    c.extend_from_slice(&(una_abi::SYS_EXIT as u32).to_le_bytes());
    c.extend_from_slice(&[0x0F, 0x05, 0x0F, 0x0B]); // syscall; ud2
    c
}
#[cfg(target_arch = "aarch64")]
fn code(write: bool) -> alloc::vec::Vec<u8> {
    let adr = |at: usize, rd: u32, to: u64| {
        let d = (to as i64 - (CODE + at) as i64) as u32;
        0x1000_0000 | (d & 3) << 29 | (d >> 2 & 0x7_FFFF) << 5 | rd
    };
    let mut c = alloc::vec![adr(0, 1, TABLE), adr(4, 2, WORD)]; // adr x1, TABLE; adr x2, WORD
    if write {
        c.push(0xF900_0022); // str x2, [x1]
    }
    c.extend_from_slice(&[0xF940_0021, 0xEB02_003F, 0x9A9F_07E0]); // ldr x1, [x1]; cmp x1, x2; cset x0, ne
    let imm = |c: &mut alloc::vec::Vec<u32>, rd: u32, v: u64| {
        for i in 0..4 {
            let op = if i == 0 { 0xD280_0000 } else { 0xF280_0000 }; // movz, movk
            c.push(op | i << 21 | ((v >> (16 * i) & 0xFFFF) as u32) << 5 | rd);
        }
    };
    imm(&mut c, 3, una_abi::USER_XWIN_VA);
    imm(&mut c, 2, IDENT);
    c.extend_from_slice(&[0xF940_0061, 0xEB02_003F, 0x9A9F_07E4, 0xAA04_0000]); // ldr x1, [x3]; cmp x1, x2; cset x4, ne; orr x0, x0, x4
    c.extend_from_slice(&[0xB940_4061, 0x7100_043F, 0x9A9F_07E4, 0xAA04_0000]); // ldr w1, [x3, #64]; cmp w1, #1; cset x4, ne; orr x0, x0, x4
    c.extend_from_slice(&[0xD280_0008 | (una_abi::SYS_EXIT as u32) << 5, 0xD400_0001, 0x1400_0000]); // mov x8, SYS_EXIT; svc #0; b .
    c.iter().flat_map(|w| w.to_le_bytes()).collect()
}

#[cfg(target_arch = "x86_64")]
const MACHINE: (u16, u64) = (62, 8); // EM_X86_64, R_X86_64_RELATIVE
#[cfg(target_arch = "aarch64")]
const MACHINE: (u16, u64) = (183, 1027); // EM_AARCH64, R_AARCH64_RELATIVE

/// The whole file: text with its relocation table, the address table's page, the word's page.
fn pie(kind: u64, at: u64, write: bool) -> alloc::vec::Vec<u8> {
    let mut b = alloc::vec![0u8; TEXT_END + 8];
    let mut w = |o: usize, n: usize, v: u64| b[o..o + n].copy_from_slice(&v.to_le_bytes()[..n]);
    w(0, 8, IDENT);
    w(16, 2, ET_DYN as u64);
    w(18, 2, MACHINE.0 as u64);
    w(20, 4, 1);
    w(24, 8, CODE as u64);
    w(32, 8, EHDR_SIZE as u64);
    w(52, 2, EHDR_SIZE as u64);
    w(54, 2, PHDR_SIZE as u64);
    w(56, 2, 5);
    // type, flags, offset, address, bytes in the file, bytes in memory
    let ph: [[u64; 6]; 5] = [
        [1, 5, 0, 0, TEXT_END as u64, TEXT_END as u64],
        [1, 6, TEXT_END as u64, TABLE, 8, 0x1000],
        [1, 6, 0, WORD & !0xFFF, 0, 0x1000],
        [2, 4, DYNAMIC as u64, DYNAMIC as u64, 64, 64],
        [0x6474_E552, 4, TEXT_END as u64, TABLE, 8, 0x1000],
    ];
    for (i, p) in ph.iter().enumerate() {
        let o = EHDR_SIZE + i * PHDR_SIZE;
        for (at, n, v) in [(0, 4, p[0]), (4, 4, p[1]), (8, 8, p[2]), (16, 8, p[3]), (32, 8, p[4]), (40, 8, p[5])] {
            w(o + at, n, v);
        }
    }
    for (i, v) in [at, kind, WORD].iter().enumerate() {
        w(RELA + i * 8, 8, *v);
    }
    for (i, v) in [7, RELA as u64, 8, 24, 9, 24, 0, 0].iter().enumerate() {
        w(DYNAMIC + i * 8, 8, *v);
    }
    let c = code(write);
    b[CODE..CODE + c.len()].copy_from_slice(&c);
    b
}

fn run(img: &[u8]) -> Result<crate::arch::syscall::RunOutcome, &'static str> {
    #[cfg(target_arch = "x86_64")]
    let limit = 2000;
    #[cfg(target_arch = "aarch64")]
    let limit = 2 * crate::arch::timer::cntfrq();
    crate::arch::syscall::run_user_image_argv("nativepie", img, limit, &["nativepie"]).map(|(o, _)| o)
}

/// The window pages slot `s` holds.
fn held(s: usize) -> u64 {
    #[cfg(target_arch = "x86_64")]
    return crate::arch::memory::xwin_slot_pages(s);
    #[cfg(target_arch = "aarch64")]
    return crate::arch::xwin::live_slot(s);
}

/// Are the pages of slot `s` a program's of this test? Its first page says: it holds this test's headers, or it is gone
/// and others were left behind. Any other first page is a program somebody else started meanwhile (the desktop its own).
fn ours(s: usize) -> bool {
    #[cfg(target_arch = "x86_64")]
    let page = crate::arch::memory::xwin_frame_ptr(s, una_abi::USER_XWIN_OFF as usize);
    #[cfg(target_arch = "aarch64")]
    let page = crate::arch::xwin::frame_ptr(s, una_abi::USER_XWIN_OFF as usize);
    let Some(page) = page else { return true };
    const N: usize = EHDR_SIZE + 5 * PHDR_SIZE;
    // SAFETY: a frame the slot's window maps, through the kernel's own mapping of memory; given back meanwhile it is still
    // memory, and only its bytes are compared.
    let head = unsafe { core::ptr::read_volatile(page as *const [u8; N]) };
    head[..] == pie(MACHINE.1, TABLE, false)[..N]
}

/// `:: NATIVEPIE: run=<0|n> relro_write=<fault|ran> kind=<refused|ran> target=<refused|ran> pages_left=<n> back_ms=<n> others=[slot<s>:<before>-><after> ..] -> PASS|FAIL ::`
pub fn nativepie_selftest() {
    use crate::arch::syscall::RunOutcome;
    // Only the test's own programs are counted: the others take and give pages as they like, and are only named.
    let before: alloc::vec::Vec<u64> = (0..crate::procslot::SHARED_ROW).map(held).collect();
    let ran = match run(&pie(MACHINE.1, TABLE, false)) {
        Ok(RunOutcome::Exited(n)) => alloc::format!("{}", n),
        Ok(_) => "died".into(),
        Err(e) => alloc::format!("refused({})", e),
    };
    let relro = matches!(run(&pie(MACHINE.1, TABLE, true)), Ok(RunOutcome::Faulted));
    let refused = |img: &[u8], why: dynobj_core::Error| matches!(run(img), Err(e) if e == why.as_str());
    let kind = refused(&pie(1, TABLE, false), dynobj_core::Error::Relocation(1));
    let target = refused(&pie(MACHINE.1, CODE as u64, false), dynobj_core::Error::ReadOnlyTarget(CODE as u64));
    let (mut left, mut others) = (0, alloc::string::String::new());
    // A killed program's pages go back when its last thread is off its core, which `run` does not wait for.
    let (t0, new) = (crate::arch::ms(), |(s, &b): (usize, &u64)| b == 0 && held(s) != 0 && ours(s));
    while before.iter().enumerate().any(new) && crate::arch::ms() - t0 < 2_000 {
        crate::arch::sched::yield_now();
    }
    let back_ms = crate::arch::ms() - t0;
    for (s, &b) in before.iter().enumerate() {
        match held(s) {
            now if b == 0 && now != 0 && ours(s) => left += now,
            now if now != b => others += &alloc::format!(" slot{}:{}->{}", s, b, now),
            _ => {}
        }
    }
    let say = |b: bool, yes: &'static str| if b { yes } else { "ran" };
    let pass = ran == "0" && relro && kind && target && left == 0;
    serial_println!(
        ":: NATIVEPIE: run={} relro_write={} kind={} target={} pages_left={} back_ms={} others=[{}] -> {} ::",
        ran, say(relro, "fault"), say(kind, "refused"), say(target, "refused"), left, back_ms, others.trim_start(), if pass { "PASS" } else { "FAIL" }
    );
}

/// STORMFAULT: the `tests elfbss` image — an elf-model ELF64 built in place (no staging): a text page at
/// the ELF window base, a 64 KiB `.bss` (filesz 0, memsz 64 KiB) one page above it, and PT_GNU_STACK 64 KiB.
/// The program writes 0x5A to the LAST bss byte, reads it back, reads the first and middle bss bytes (zero
/// iff the loader zero-filled), and exits with `first | middle | (last ^ 0x5A)` — 0 is the only pass.
#[cfg(target_arch = "x86_64")]
fn elfbss_image(bss: u64) -> alloc::vec::Vec<u8> {
    const CODE_OFF: usize = 0x100;
    let xwin = una_abi::USER_XWIN_VA_X86;
    let (first, mid, last) = (xwin + 0x1000, xwin + 0x1000 + bss / 2, xwin + 0x1000 + bss - 1);
    let mut code: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
    code.extend_from_slice(&[0x48, 0xB8]); // movabs rax, last
    code.extend_from_slice(&last.to_le_bytes());
    code.extend_from_slice(&[0xC6, 0x00, 0x5A]); // mov byte [rax], 0x5A
    code.extend_from_slice(&[0x48, 0xB9]); // movabs rcx, first
    code.extend_from_slice(&first.to_le_bytes());
    code.extend_from_slice(&[0x0F, 0xB6, 0x39]); // movzx edi, byte [rcx]
    code.extend_from_slice(&[0x48, 0xB9]); // movabs rcx, mid
    code.extend_from_slice(&mid.to_le_bytes());
    code.extend_from_slice(&[0x0F, 0xB6, 0x11]); // movzx edx, byte [rcx]
    code.extend_from_slice(&[0x09, 0xD7]); // or edi, edx
    code.extend_from_slice(&[0x0F, 0xB6, 0x10]); // movzx edx, byte [rax]
    code.extend_from_slice(&[0x83, 0xF2, 0x5A]); // xor edx, 0x5A
    code.extend_from_slice(&[0x09, 0xD7]); // or edi, edx
    code.extend_from_slice(&[0xB8]); // mov eax, SYS_EXIT
    code.extend_from_slice(&(una_abi::SYS_EXIT as u32).to_le_bytes());
    code.extend_from_slice(&[0x0F, 0x05, 0x0F, 0x0B]); // syscall; ud2
    let tlen = CODE_OFF + code.len();
    let mut img = alloc::vec![0u8; tlen];
    img[0..4].copy_from_slice(b"\x7fELF");
    img[4] = 2;
    img[5] = 1;
    img[6] = 1;
    img[16..18].copy_from_slice(&2u16.to_le_bytes());
    img[18..20].copy_from_slice(&62u16.to_le_bytes());
    img[20..24].copy_from_slice(&1u32.to_le_bytes());
    img[24..32].copy_from_slice(&(xwin + CODE_OFF as u64).to_le_bytes());
    img[32..40].copy_from_slice(&(EHDR_SIZE as u64).to_le_bytes());
    img[52..54].copy_from_slice(&(EHDR_SIZE as u16).to_le_bytes());
    img[54..56].copy_from_slice(&(PHDR_SIZE as u16).to_le_bytes());
    img[56..58].copy_from_slice(&3u16.to_le_bytes());
    let mut ph = |i: usize, t: u32, f: u32, va: u64, fs: u64, ms: u64| {
        let p = EHDR_SIZE + i * PHDR_SIZE;
        img[p..p + 4].copy_from_slice(&t.to_le_bytes());
        img[p + 4..p + 8].copy_from_slice(&f.to_le_bytes());
        img[p + 16..p + 24].copy_from_slice(&va.to_le_bytes());
        img[p + 24..p + 32].copy_from_slice(&va.to_le_bytes());
        img[p + 32..p + 40].copy_from_slice(&fs.to_le_bytes());
        img[p + 40..p + 48].copy_from_slice(&ms.to_le_bytes());
        img[p + 48..p + 56].copy_from_slice(&0x1000u64.to_le_bytes());
    };
    ph(0, elf_core::PT_LOAD, 5, xwin, tlen as u64, tlen as u64);
    ph(1, elf_core::PT_LOAD, 6, xwin + 0x1000, 0, bss);
    ph(2, elf_core::PT_GNU_STACK, 6, 0, 0, 64 << 10);
    img[CODE_OFF..].copy_from_slice(&code);
    img
}

/// STORMFAULT `tests elfbss` (rmbp-ledger B351): the 64 KiB-bss program runs to `exit 0` through the real
/// launcher; its plan names the last bss byte `bss`; a window-leaving bss and a fixed-model PT_GNU_STACK on
/// top of the bss are refused by name. Verdict:
/// `:: STORMFAULT: elfbss bss=65536 exit=<n|fault|timeout> seg_last=<..> refuse_window=<0|1> refuse_stack=<0|1> -> PASS|FAIL ::`.
#[cfg(target_arch = "x86_64")]
pub fn elfbss_selftest() {
    const BSS: u64 = 64 << 10;
    let img = elfbss_image(BSS);
    let seg_last = match crate::arch::elf::validate_elf(&img, crate::arch::syscall::user_window_size()) {
        Ok(p) => elf_core::classify(&p.fmap, crate::arch::memory::XWIN_OFF as u64 + 0x1000 + BSS - 1).as_str(),
        Err(e) => {
            serial_println!(":: STORMFAULT: elfbss image refused: {} -> FAIL ::", e);
            return;
        }
    };
    let exit = match crate::arch::syscall::run_user_image_argv("elfbss", &img, 2000, &["elfbss"]) {
        Ok((crate::arch::syscall::RunOutcome::Exited(s), _)) => Some(s),
        Ok((crate::arch::syscall::RunOutcome::Faulted, _)) => { serial_println!("[elfbss] run: fault"); None }
        Ok((crate::arch::syscall::RunOutcome::Timeout, _)) => { serial_println!("[elfbss] run: timeout"); None }
        Err(e) => { serial_println!("[elfbss] run refused: {}", e); None }
    };
    // A bss that runs past the window's end.
    let refuse_window = crate::arch::elf::validate_elf(&elfbss_image(crate::arch::memory::XWIN_BYTES as u64), crate::arch::syscall::user_window_size()).is_err();
    // A fixed-model image (linked at 0) whose PT_GNU_STACK would cover its own bss: text page, bss
    // [0x1000, 0x3800), stack request 0x1000 -> sp_lo 0x3000 < 0x3800.
    let mut fixed = elfbss_image(0x2800);
    let xwin = una_abi::USER_XWIN_VA_X86;
    for i in 0..3 {
        let p = EHDR_SIZE + i * PHDR_SIZE + 16;
        let va = u64::from_le_bytes(fixed[p..p + 8].try_into().unwrap_or([0; 8]));
        if va >= xwin {
            fixed[p..p + 8].copy_from_slice(&(va - xwin).to_le_bytes());
        }
    }
    let e = u64::from_le_bytes(fixed[24..32].try_into().unwrap_or([0; 8])) - xwin;
    fixed[24..32].copy_from_slice(&e.to_le_bytes());
    let gs = EHDR_SIZE + 2 * PHDR_SIZE + 40;
    fixed[gs..gs + 8].copy_from_slice(&0x1000u64.to_le_bytes());
    let refuse_stack = matches!(crate::arch::elf::validate_elf(&fixed, crate::arch::syscall::user_window_size()), Err(m) if m == elf_core::PlanErr::StackOverlapsImage.as_str());
    let pass = exit == Some(0) && seg_last == "bss" && refuse_window && refuse_stack;
    let ex: alloc::string::String = match exit { Some(s) => alloc::format!("{}", s), None => "fault-or-timeout".into() };
    serial_println!(
        ":: STORMFAULT: elfbss bss={} exit={} seg_last={} refuse_window={} refuse_stack={} -> {} ::",
        BSS, ex, seg_last, refuse_window as u8, refuse_stack as u8, if pass { "PASS" } else { "FAIL" }
    );
}
