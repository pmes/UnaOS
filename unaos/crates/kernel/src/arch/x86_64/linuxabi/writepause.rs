// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//! WRITEPAUSED (SR10431) — `tests writepaused`: Linux programs write a file while the volume pauses saving, again and again.
//! A task of this fixture refuses its own root record (the refusal `tests writeheal` uses), so the volume closes under the
//! program, as a busy disk closes it. The rule: a write that answered success is in the file, now and after the volume is
//! mounted anew; any other write answered an error.
//!
//! The kernel keeps what it answered for that one file ([`note`]: place, bytes, answer). `prog` is a small program (below) that
//! writes 48 different pages, each at its own place, and exits with the number of refused ones. `tcc` compiles C, as in
//! SELFBUILD4, where a bad output beside a pause was seen first; it does not look at the answers of its writes, so its exit code
//! is shown and not judged. `lost` = pages (`prog`) or bytes (`tcc`) that answered success and are not there: the defect.
//! `:: WRITEPAUSED: pauses=<n> prog writes=48 ok=<n> refused=<n> exit=<n> lost=0/0 | tcc writes=<n> refused=<n> exit=<n> bytes=<n> lost=0/0 -> PASS|FAIL|SKIP ::`
//! (`lost=<at once>/<after a new mount>`).

use crate::fs::vfs::KERNEL_PRINCIPAL as K;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering::*};

const PAGES: usize = 48;
const TCC: &str = "/apps/TCC.LNX";
const PRINTF_C: &str = "/apps/PRINTF.C";

// argv[1] = the file. Page i is filled with the byte i + 1 and written at i * 4096; 25 ms between two.
core::arch::global_asm!(
    ".pushsection .rodata.writepause,\"a\",@progbits",
    ".global writepause_start",
    ".global writepause_end",
    ".type writepause_start, @object", // data to the kernel, which copies it into a file and never runs it (the .rodata gate's rule)
    ".type writepause_end, @object",
    "writepause_start:",
    "mov r13, [rsp + 16]",
    "sub rsp, 4128",
    "and rsp, -16",
    "cld",
    "mov rdi, r13",
    "mov esi, 2", // O_RDWR
    "xor edx, edx",
    "mov eax, 2", // open
    "syscall",
    "test rax, rax",
    "js 90f",
    "mov r15, rax",
    "xor ebx, ebx",
    "xor ebp, ebp",
    "30:",
    "mov rdi, rsp",
    "mov ecx, 4096",
    "lea eax, [rbx + 1]",
    "rep stosb",
    "mov rdi, r15",
    "mov rsi, rsp",
    "mov edx, 4096",
    "mov r10, rbx",
    "shl r10, 12",
    "mov eax, 18", // pwrite64
    "syscall",
    "cmp rax, 4096",
    "je 40f",
    "inc ebp",
    "40:",
    "mov qword ptr [rsp + 4096], 0",
    "mov qword ptr [rsp + 4104], 25000000",
    "lea rdi, [rsp + 4096]",
    "xor esi, esi",
    "mov eax, 35", // nanosleep
    "syscall",
    "inc ebx",
    "cmp ebx, 48",
    "jne 30b",
    "mov edi, ebp",
    "jmp 95f",
    "90:",
    "mov edi, 99",
    "95:",
    "mov eax, 231", // exit_group
    "syscall",
    "ud2",
    "writepause_end:",
    ".size writepause_start, writepause_end - writepause_start",
    ".byte 0", // the end label names a byte of its own
    ".size writepause_end, 1",
    ".popsection",
);

unsafe extern "C" {
    static writepause_start: u8;
    static writepause_end: u8;
}

struct Seen {
    path: String,
    /// What the file must hold, and which bytes of it are known (a refused write leaves its place unknown).
    want: Vec<u8>,
    known: Vec<bool>,
    writes: u32,
    refused: u32,
}

static WATCHED: AtomicBool = AtomicBool::new(false);
static SEEN: crate::sync::Mutex<Option<Seen>> = crate::sync::Mutex::new(None);

/// A file write of a Linux program answered `rc` ([`super::sys::write_desc`]).
pub fn note(path: &str, at: usize, data: &[u8], rc: i64) {
    if !WATCHED.load(Acquire) {
        return;
    }
    let mut g = SEEN.lock();
    let Some(s) = g.as_mut().filter(|s| s.path == path && at + data.len() <= 4 << 20) else { return };
    let ok = rc.max(0) as usize;
    let end = at + data.len();
    if s.want.len() < end {
        s.want.resize(end, 0);
        s.known.resize(end, false);
    }
    s.want[at..at + ok].copy_from_slice(&data[..ok]);
    s.known[at..at + ok].fill(true);
    s.known[at + ok..end].fill(false);
    s.writes += 1;
    s.refused += (ok < data.len()) as u32;
}

fn watch(path: &str) {
    *SEEN.lock() = Some(Seen { path: String::from(path), want: Vec::new(), known: Vec::new(), writes: 0, refused: 0 });
    WATCHED.store(true, Release);
}

fn seen() -> Seen {
    WATCHED.store(false, Release);
    SEEN.lock().take().unwrap_or(Seen { path: String::new(), want: Vec::new(), known: Vec::new(), writes: 0, refused: 0 })
}

/// The bytes that answered success and are not in the file, and the first of them. An unreadable file is all of them.
fn lost(s: &Seen, mt: &crate::fs::vfs::MountTable) -> (usize, Option<usize>) {
    let has = crate::fs::diskwait::run(|| mt.stat(&s.path).and_then(|st| mt.read(&s.path, 0, st.size as usize)));
    let has = match has {
        Ok(h) => h,
        Err(e) => {
            serial_println!("[writepaused] {} could not be read: {:?}", s.path, e);
            Vec::new()
        }
    };
    let bad = |i: &usize| s.known[*i] && has.get(*i) != Some(&s.want[*i]);
    ((0..s.want.len()).filter(bad).count(), (0..s.want.len()).find(bad))
}

fn run(path: &str, argv: &[&str], ms: u64) -> String {
    match super::run_path(path, argv, ms, false, &mut |_| {}) {
        Ok(r) => r.exit,
        Err(e) => {
            serial_println!("[writepaused] {}: {}", path, e);
            String::from("-")
        }
    }
}

pub fn selftest() {
    use crate::fs::unafs::writeheal::pauses;
    let skip = |why: &str| serial_println!(":: WRITEPAUSED: -> SKIP reason={} ::", why);
    let mt = crate::fs::bootdisk::live_table();
    let (home, who) = (super::sys::home_prefix(), super::sys::who());
    if !matches!(mt.volume_name(&home), Ok(v) if v == "native") {
        return skip("home-not-unafs");
    }
    let mut fx = match crate::fs::fixture::Fx::open_as(&mt, home.trim_end_matches('/'), "WRPAUSE", &who) {
        Ok(f) => f,
        Err(why) => return skip(&why),
    };
    let (prog, doc, out) = (fx.at("prog.lnx"), fx.at("doc.bin"), fx.at("out.lnx"));
    // SAFETY: the two labels bound the bytes assembled above, in the kernel's read-only data.
    let code = unsafe {
        let (a, z) = (&raw const writepause_start, &raw const writepause_end);
        core::slice::from_raw_parts(a, z as usize - a as usize)
    };
    if mt.put_file(&prog, &super::history::elf(code), K).is_err() || mt.put_file(&doc, b"", &who).is_err() {
        fx.own_listing(&mt);
        let _ = fx.close(&mt);
        return skip("files-not-made");
    }
    let mut paused = pauses(true);
    if !paused.on() {
        fx.own_listing(&mt);
        let _ = fx.close(&mt);
        return skip("no-pause-task");
    }
    watch(&doc);
    let exit = run(&prog, &[&prog, &doc], 90_000);
    let p = seen();
    let has_tcc = [TCC, "/lib/libc.a", PRINTF_C].iter().all(|f| mt.stat(f).is_ok());
    let (mut texit, mut t) = (String::from("skip"), seen());
    if has_tcc {
        watch(&out);
        texit = run(tcc, &[TCC, "-static", "-o", &out, "-x", "c", PRINTF_C], 90_000);
        t = seen();
    }
    let n = paused.end();
    let (p1, t1) = (lost(&p, &mt), if has_tcc { lost(&t, &mt) } else { (0, None) });
    crate::fs::unafs::force_remount();
    let (p2, t2) = (lost(&p, &mt), if has_tcc { lost(&t, &mt) } else { (0, None) });
    for (s, l) in [(&p, p1), (&p, p2), (&t, t1), (&t, t2)] {
        if let Some(i) = l.1 {
            serial_println!("[writepaused] LOST path={} bytes={} first={} known_to={} writes={} refused={}", s.path, l.0, i, s.want.len(), s.writes, s.refused);
        }
    }
    fx.own_listing(&mt);
    let _ = fx.close(&mt);
    let told = exit == alloc::format!("{}", p.refused);
    let whole = p1.0 + p2.0 + t1.0 + t2.0 == 0;
    let ran = n > 0 && p.writes as usize == PAGES && p.refused > 0 && (p.refused as usize) < PAGES;
    serial_println!(
        ":: WRITEPAUSED: pauses={} prog writes={} ok={} refused={} exit={} lost={}/{} | tcc writes={} refused={} exit={} bytes={} lost={}/{} -> {} ::{}",
        n, p.writes, p.writes - p.refused, p.refused, exit, p1.0, p2.0, t.writes, t.refused, texit, t.want.len(), t1.0, t2.0,
        if !whole || !told { "FAIL" } else if ran { "PASS" } else { "SKIP" },
        if whole && told && !ran { " reason=no-write-met-a-pause" } else { "" }
    );
}
