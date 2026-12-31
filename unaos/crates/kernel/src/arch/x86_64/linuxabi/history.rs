// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//! UNLINKRING-SAVE (SR10262, review N3 and N5) — `tests linuxhistory`: what a Linux program does to a file's version history,
//! driven by a real Linux program (below, assembled into the kernel and written out as a static ELF) through its own system
//! calls. The rule ([`crate::fs::vfs::Keep`]): at most one version per open or rename, and only for a file that has versions.
//!
//! One document, saved three times by a person (2 versions), then opened by the program once per leg: 8 overwriting writes
//! and a rewind (`write`), two mapped pages written back twice (`map`), O_TRUNC and 8 writes (`trunc`), ftruncate (`cut`),
//! rename(2) over it (`rename`), the same while it is open (`open`): each adds ONE, and the newest version is the whole document as it was before the leg. A file
//! never saved twice (`fresh`) stays at none through the same legs. `direct` is the control, the write the Linux layer made
//! before: 8 pages by the plain VFS write leave 8 versions of a half-written file.
//! `:: LINUXHIST: before=2 write=3 map=4 trunc=5 cut=6 rename=7 open=8/ok whole=ok owner=ok fresh=0 direct=8 -> PASS|FAIL|SKIP ::`

use crate::fs::vfs::{AttrValue, KERNEL_PRINCIPAL as K};
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};

// argv[1] = the leg's letter and the byte it writes, argv[2] = the file, argv[3] = the rename's target. Exit 0 = every call
// answered as it should. Position independent: it runs as a static PIE with its headers in the one R+X segment.
core::arch::global_asm!(
    ".pushsection .rodata.linuxhist,\"a\",@progbits",
    ".global linuxhist_start",
    ".global linuxhist_end",
    ".type linuxhist_start, @object", // data to the kernel, which copies it into a file and never runs it (the .rodata gate's rule)
    ".type linuxhist_end, @object",
    "linuxhist_start:",
    "mov r12, [rsp + 16]",
    "mov r13, [rsp + 24]",
    "mov r14, [rsp + 32]",
    "sub rsp, 4096",
    "and rsp, -16",
    "cld",
    "mov rdi, rsp",
    "mov ecx, 4096",
    "mov al, [r12 + 1]",
    "rep stosb",
    "movzx ebx, byte ptr [r12]",
    "cmp bl, 'r'",
    "je 60f",
    "mov esi, 2", // O_RDWR
    "cmp bl, 't'",
    "jne 20f",
    "or esi, 0x200", // O_TRUNC
    "20:",
    "mov rdi, r13",
    "xor edx, edx",
    "mov eax, 2", // open
    "syscall",
    "test rax, rax",
    "js 90f",
    "mov r15, rax",
    "cmp bl, 'm'",
    "je 40f",
    "cmp bl, 'f'",
    "je 50f",
    "mov ebp, 8",
    "30:",
    "mov rdi, r15",
    "mov rsi, rsp",
    "mov edx, 4096",
    "mov eax, 1", // write
    "syscall",
    "cmp rax, 4096",
    "jne 90f",
    "dec ebp",
    "jnz 30b",
    "mov rdi, r15",
    "xor esi, esi",
    "xor edx, edx",
    "mov eax, 8", // lseek to 0, and the first page once more
    "syscall",
    "test rax, rax",
    "jnz 90f",
    "mov rdi, r15",
    "mov rsi, rsp",
    "mov edx, 4096",
    "mov eax, 1",
    "syscall",
    "cmp rax, 4096",
    "jne 90f",
    "jmp 80f",
    "40:",
    "xor edi, edi",
    "mov esi, 8192",
    "mov edx, 3",
    "mov r10d, 1", // MAP_SHARED
    "mov r8, r15",
    "xor r9d, r9d",
    "mov eax, 9", // mmap
    "syscall",
    "cmp rax, -4096",
    "ja 90f",
    "mov rbp, rax",
    "mov rdi, rbp",
    "mov ecx, 8192",
    "mov al, [r12 + 1]",
    "rep stosb",
    "mov rdi, rbp",
    "mov esi, 8192",
    "mov edx, 4",
    "mov eax, 26", // msync
    "syscall",
    "test rax, rax",
    "jnz 90f",
    "mov byte ptr [rbp], bl",
    "mov byte ptr [rbp + 4096], bl",
    "mov rdi, rbp",
    "mov esi, 8192",
    "mov eax, 11", // munmap writes the two pages back again
    "syscall",
    "test rax, rax",
    "jnz 90f",
    "jmp 80f",
    "50:",
    "mov rdi, r15",
    "mov esi, 100",
    "mov eax, 77", // ftruncate
    "syscall",
    "test rax, rax",
    "jnz 90f",
    "jmp 80f",
    "60:",
    "mov rdi, r13",
    "mov rsi, r14",
    "mov eax, 82", // rename
    "syscall",
    "test rax, rax",
    "jnz 90f",
    "80:",
    "xor edi, edi",
    "jmp 95f",
    "90:",
    "mov edi, 1",
    "95:",
    "mov eax, 231", // exit_group
    "syscall",
    "ud2",
    "linuxhist_end:",
    ".size linuxhist_start, linuxhist_end - linuxhist_start",
    ".byte 0", // the end label names a byte of its own
    ".size linuxhist_end, 1",
    ".popsection",
);

unsafe extern "C" {
    static linuxhist_start: u8;
    static linuxhist_end: u8;
}

/// The deepest this road's rename(2) has taken a program's kernel stack, and that stack's size: rename over a file with
/// versions is its deepest file call (it overflowed 16 KiB, run at 07ca59294). A witness build paints the stacks; 0 without.
static RENAME_HIGH: AtomicUsize = AtomicUsize::new(0);
static RENAME_SIZE: AtomicUsize = AtomicUsize::new(0);

pub fn note_stack() {
    #[cfg(feature = "witness")]
    if let Some((_, high, size)) = crate::arch::sched::current_stack_high() {
        RENAME_HIGH.fetch_max(high, Ordering::AcqRel);
        RENAME_SIZE.store(size, Ordering::Release);
    }
}

fn image() -> Vec<u8> {
    // SAFETY: the two labels bound the bytes assembled above, in the kernel's read-only data.
    let code = unsafe {
        let (a, z) = (&raw const linuxhist_start, &raw const linuxhist_end);
        core::slice::from_raw_parts(a, z as usize - a as usize)
    };
    elf(code)
}

/// `code` as a static ELF program: one R+X segment holding the headers and the code.
pub fn elf(code: &[u8]) -> Vec<u8> {
    const HDR: usize = 64 + 56;
    let len = (HDR + code.len()) as u64;
    let mut b = Vec::with_capacity(len as usize);
    b.extend_from_slice(&0x464C_457Fu32.to_le_bytes()); // "\x7fELF"
    b.extend_from_slice(&[2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    b.extend_from_slice(&3u16.to_le_bytes()); // ET_DYN
    b.extend_from_slice(&62u16.to_le_bytes()); // x86-64
    b.extend_from_slice(&1u32.to_le_bytes());
    for v in [HDR as u64, 64, 0] {
        b.extend_from_slice(&v.to_le_bytes()); // e_entry, e_phoff, e_shoff
    }
    b.extend_from_slice(&0u32.to_le_bytes());
    for v in [64u16, 56, 1, 0, 0, 0] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&1u32.to_le_bytes()); // PT_LOAD
    b.extend_from_slice(&5u32.to_le_bytes()); // R+X
    for v in [0u64, 0, 0, len, len, 4096] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(code);
    b
}

pub fn selftest() {
    const PAGE: usize = 4096;
    let mt = crate::fs::bootdisk::live_table();
    let home = super::sys::home_prefix();
    let at = |leaf: &str| alloc::format!("{}{}", home, leaf);
    let skip = |why: &str| serial_println!(":: LINUXHIST: before=- write=- map=- trunc=- cut=- rename=- open=- whole=- owner=- fresh=- direct=- -> SKIP reason={} ::", why);
    if !matches!(mt.volume_name(&home), Ok(v) if v == "native") {
        return skip("home-not-unafs");
    }
    let (doc, new, fresh, plain, prog) = (at("LH-DOC.BIN"), at("LH-NEW.BIN"), at("LH-FRESH.BIN"), at("LH-PLAIN.BIN"), at("LH-PROG.LNX"));
    let clean = || {
        for p in [&doc, &new, &fresh, &plain, &prog] {
            let _ = mt.unlink(p, K);
        }
    };
    if ![&doc, &new, &fresh, &plain, &prog].iter().all(|p| matches!(mt.stat(p), Err(crate::fs::vfs::VfsError::NoSuchPath))) {
        return skip("name-exists");
    }
    let who = super::sys::who(); // the programs below run as this principal: the files they change are its own
    let body = |b: u8| alloc::vec![b; 8 * PAGE];
    let whole = |p: &str| mt.stat(p).ok().and_then(|s| mt.read(p, 0, s.size as usize).ok()).unwrap_or_default();
    let newest = |want: &[u8]| crate::fs::unafs::with_unafs_read(|fs| crate::fs::unafs::read_version_on(fs, &doc, 0)).is_ok_and(|r| r.is_ok_and(|d| d == want));
    let mut ok = mt.put_file(&prog, &image(), K).is_ok()
        && mt.put_file(&doc, &body(b'1'), K).is_ok()
        && mt.set_attr(&doc, "owner", AttrValue::Str(who.clone()), K).is_ok()
        && mt.save_file(&doc, &body(b'2'), K).is_ok()
        && mt.save_file(&doc, &body(b'3'), K).is_ok()
        && mt.put_file(&fresh, &body(b'1'), &who).is_ok()
        && mt.put_file(&plain, &body(b'1'), K).is_ok();
    let mut why = String::new();
    let mut run = |leg: &str, a: &str, b: &str| {
        let r = super::run_path(&prog, &[&prog, leg, a, b], 10_000, false, &mut |_| {});
        let good = matches!(&r, Ok(r) if r.pass && r.exit == "0");
        if !good && why.is_empty() {
            why = match r {
                Ok(r) => alloc::format!(" (leg {} exit={})", leg, r.exit),
                Err(e) => alloc::format!(" (leg {}: {})", leg, e),
            };
        }
        good
    };
    let before = mt.version_count(&doc);
    let mut n = [0usize; 5];
    let mut seen = true;
    for (i, leg) in ["wA", "mB", "tC", "fD", "rE"].into_iter().enumerate() {
        let was = whole(&doc);
        ok = ok && if leg == "rE" { mt.put_file(&new, b"renamed over\n", &who).is_ok() && run(leg, &new, &doc) } else { run(leg, &doc, "") };
        n[i] = mt.version_count(&doc);
        seen = seen && !was.is_empty() && newest(&was) && whole(&doc) != was;
    }
    seen = seen && whole(&doc) == b"renamed over\n" && mt.stat(&new).is_err();
    // SR10927: the same rename while somebody has the document open: it lands, the history goes with the name, and who has it open reads on.
    let was = whole(&doc);
    let pin = crate::fs::openobj::open_obj(&doc, true, true, K).ok();
    ok = ok && mt.put_file(&new, b"renamed over an open one\n", &who).is_ok() && run("rE", &new, &doc);
    let open = mt.version_count(&doc);
    let reads = pin.as_ref().is_some_and(|p| crate::fs::openobj::read_obj(p, 0, 64).is_ok_and(|b| b == was));
    let held = reads && newest(&was) && whole(&doc) == b"renamed over an open one\n";
    drop(pin);
    crate::fs::openobj::reap();
    let held = held && mt.version_count(&doc) == open && newest(&was);
    let owner = matches!(mt.get_attr(&doc, "owner", K), Ok(AttrValue::Str(s)) if s == who);
    for leg in ["wA", "mB", "tC", "fD"] {
        ok = ok && run(leg, &fresh, "");
    }
    ok = ok && mt.put_file(&new, b"renamed over\n", &who).is_ok() && run("rE", &new, &fresh) && whole(&fresh) == b"renamed over\n";
    let none = mt.version_count(&fresh);
    for i in 0..8 {
        ok = ok && mt.write(&plain, (i * PAGE) as u64, &[b'x'; PAGE], K).is_ok();
    }
    let direct = mt.version_count(&plain);
    clean();
    serial_println!("[linuxhist] rename(2) kernel stack high={} of {}", RENAME_HIGH.load(Ordering::Acquire), RENAME_SIZE.load(Ordering::Acquire));
    let pass = ok && seen && owner && before == 2 && n == [3, 4, 5, 6, 7] && open == 8 && held && none == 0 && direct == 8;
    let w = |b: bool| if b { "ok" } else { "FAIL" };
    serial_println!(
        ":: LINUXHIST: before={} write={} map={} trunc={} cut={} rename={} open={}/{} whole={} owner={} fresh={} direct={} -> {} ::{}",
        before, n[0], n[1], n[2], n[3], n[4], open, w(held), w(seen), w(owner), none, direct, if pass { "PASS" } else { "FAIL" }, why
    );
}
