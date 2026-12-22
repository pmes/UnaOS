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
//! `mapsync` (SR10442) changes a page of a shared mapping and asks `fsync`, 48 times: an `fsync` that answered 0 has the page in
//! the file, read back at once by the program (its exit is then the refusals, not 100 and more) and after the new mount (`lost`).
//! `growsync` (SR10463) grows an empty file by a page and asks `fsync`, 48 times: after an `fsync` that answered 0 every page
//! written so far, and the size that shows it, are there after the new mount.
//! `:: WRITEPAUSED: pauses=<n> prog writes=48 ok=<n> refused=<n> exit=<n> lost=0/0 | tcc writes=<n> refused=<n> exit=<n> bytes=<n> lost=0/0 | mapped fsync=48 refused=<n> exit=<n> lost=0 | grown fsync=48 refused=<n> exit=<n> size=<n> lost=0 -> PASS|FAIL|SKIP ::`
//! (`lost=<at once>/<after a new mount>`).

use crate::fs::vfs::KERNEL_PRINCIPAL as K;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};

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

// argv[1] = an empty file. Page i is filled with the byte i + 1 and written at i * 4096, so the file grows; then `fsync`. Exit =
// the refused `fsync`s.
core::arch::global_asm!(
    ".pushsection .rodata.writepause,\"a\",@progbits",
    ".global growsync_start",
    ".global growsync_end",
    ".type growsync_start, @object",
    ".type growsync_end, @object",
    "growsync_start:",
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
    "mov rdi, r15",
    "mov eax, 74", // fsync
    "syscall",
    "test rax, rax",
    "jz 40f",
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
    "growsync_end:",
    ".size growsync_start, growsync_end - growsync_start",
    ".byte 0", // the end label names a byte of its own
    ".size growsync_end, 1",
    ".popsection",
);

// argv[1] = the file, 48 pages long. It is mapped shared; page i is filled with the byte i + 1 in memory, then `fsync`. After an
// `fsync` that answered 0 the page's first byte is read back with `pread` (the file, not the mapping). Exit = the refused
// `fsync`s, or 100 + the pages an `fsync` answered 0 for and the file did not have.
core::arch::global_asm!(
    ".pushsection .rodata.writepause,\"a\",@progbits",
    ".global mapsync_start",
    ".global mapsync_end",
    ".type mapsync_start, @object",
    ".type mapsync_end, @object",
    "mapsync_start:",
    "mov rdi, [rsp + 16]",
    "sub rsp, 64",
    "and rsp, -16",
    "cld",
    "mov esi, 2", // O_RDWR
    "xor edx, edx",
    "mov eax, 2", // open
    "syscall",
    "test rax, rax",
    "js 90f",
    "mov r15, rax",
    "xor edi, edi",
    "mov esi, 196608", // 48 pages
    "mov edx, 3",      // read, write
    "mov r10d, 1",     // MAP_SHARED
    "mov r8, r15",
    "xor r9d, r9d",
    "mov eax, 9", // mmap
    "syscall",
    "cmp rax, -4096",
    "ja 90f",
    "mov r12, rax",
    "xor ebx, ebx",
    "xor ebp, ebp",
    "xor r14d, r14d",
    "30:",
    "mov rdi, rbx",
    "shl rdi, 12",
    "add rdi, r12",
    "mov ecx, 4096",
    "lea eax, [rbx + 1]",
    "rep stosb",
    "mov rdi, r15",
    "mov eax, 74", // fsync
    "syscall",
    "test rax, rax",
    "jz 40f",
    "inc ebp",
    "jmp 50f",
    "40:",
    "mov byte ptr [rsp], 0",
    "mov rdi, r15",
    "mov rsi, rsp",
    "mov edx, 1",
    "mov r10, rbx",
    "shl r10, 12",
    "mov eax, 17", // pread64
    "syscall",
    "cmp rax, 1",
    "jne 50f", // the read was refused: nothing is known of the page
    "lea eax, [rbx + 1]",
    "cmp al, byte ptr [rsp]",
    "je 50f",
    "inc r14d",
    "50:",
    "mov qword ptr [rsp + 16], 0",
    "mov qword ptr [rsp + 24], 25000000",
    "lea rdi, [rsp + 16]",
    "xor esi, esi",
    "mov eax, 35", // nanosleep
    "syscall",
    "inc ebx",
    "cmp ebx, 48",
    "jne 30b",
    "mov edi, ebp",
    "test r14d, r14d",
    "jz 95f",
    "lea edi, [r14 + 100]",
    "jmp 95f",
    "90:",
    "mov edi, 99",
    "95:",
    "mov eax, 231", // exit_group
    "syscall",
    "ud2",
    "mapsync_end:",
    ".size mapsync_start, mapsync_end - mapsync_start",
    ".byte 0",
    ".size mapsync_end, 1",
    ".popsection",
);

unsafe extern "C" {
    static writepause_start: u8;
    static writepause_end: u8;
    static growsync_start: u8;
    static growsync_end: u8;
    static mapsync_start: u8;
    static mapsync_end: u8;
}

/// The `fsync`s of the watched file: asked, refused, and how many had been asked at the last that answered 0 (`mapsync` fills
/// one page before each, so that many pages are owed to the file).
static SYNCS: AtomicU32 = AtomicU32::new(0);
static SYNCS_NO: AtomicU32 = AtomicU32::new(0);
static SYNCED: AtomicU32 = AtomicU32::new(0);

/// An `fsync` of a Linux program answered `rc` ([`super::sys`]).
pub fn synced(path: &str, rc: i64) {
    if WATCHED.load(Acquire) && SEEN.lock().as_ref().is_some_and(|s| s.path == path) {
        let n = SYNCS.fetch_add(1, AcqRel) + 1;
        if rc == 0 {
            SYNCED.store(n, Release);
        } else {
            SYNCS_NO.fetch_add(1, AcqRel);
        }
    }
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
    let (mprog, mdoc) = (fx.at("mapsync.lnx"), fx.at("map.bin"));
    let (gprog, gdoc) = (fx.at("growsync.lnx"), fx.at("grow.bin"));
    // SAFETY: each two labels bound the bytes assembled above, in the kernel's read-only data.
    let (code, gcode, mcode) = unsafe {
        let (a, z) = (&raw const writepause_start, &raw const writepause_end);
        let (ga, gz) = (&raw const growsync_start, &raw const growsync_end);
        let (ma, mz) = (&raw const mapsync_start, &raw const mapsync_end);
        (core::slice::from_raw_parts(a, z as usize - a as usize), core::slice::from_raw_parts(ga, gz as usize - ga as usize), core::slice::from_raw_parts(ma, mz as usize - ma as usize))
    };
    let made = mt.put_file(&prog, &super::history::elf(code), K).is_ok()
        && mt.put_file(&doc, b"", &who).is_ok()
        && mt.put_file(&mprog, &super::history::elf(mcode), K).is_ok()
        && mt.put_file(&gprog, &super::history::elf(gcode), K).is_ok()
        && mt.put_file(&gdoc, b"", &who).is_ok()
        && mt.put_file(&mdoc, &alloc::vec![0u8; PAGES * 4096], &who).is_ok();
    if !made {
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
        texit = run(TCC, &[TCC, "-static", "-o", &out, "-x", "c", PRINTF_C], 90_000);
        t = seen();
    }
    watch(&mdoc);
    let mexit = run(&mprog, &[&mprog, &mdoc], 120_000);
    let _ = seen();
    let (syncs, sync_no, owed) = (SYNCS.load(Acquire), SYNCS_NO.load(Acquire), SYNCED.load(Acquire) as usize);
    for c in [&SYNCS, &SYNCS_NO, &SYNCED] {
        c.store(0, Release);
    }
    watch(&gdoc);
    let gexit = run(&gprog, &[&gprog, &gdoc], 120_000);
    let mut g = seen();
    let (gsyncs, gsync_no, gowed) = (SYNCS.load(Acquire), SYNCS_NO.load(Acquire), SYNCED.load(Acquire) as usize);
    // owed: what was written before the last `fsync` that answered 0
    g.known.truncate(gowed * 4096);
    g.want.truncate(gowed * 4096);
    let n = paused.end();
    let (p1, t1) = (lost(&p, &mt), if has_tcc { lost(&t, &mt) } else { (0, None) });
    crate::fs::unafs::force_remount();
    // The pages an `fsync` answered 0 for, on the disk as it is mounted anew (unreadable = all of them lost).
    let mapped = crate::fs::diskwait::run(|| mt.read(&mdoc, 0, PAGES * 4096)).unwrap_or_default();
    let mlost = (0..owed.min(PAGES)).filter(|i| mapped.get(i * 4096) != Some(&(*i as u8 + 1)) || mapped.get(i * 4096 + 4095) != Some(&(*i as u8 + 1))).count();
    let (p2, t2) = (lost(&p, &mt), if has_tcc { lost(&t, &mt) } else { (0, None) });
    let gl = lost(&g, &mt);
    let gsize = g.known.iter().rposition(|k| *k).map_or(0, |i| i + 1);
    let glost = gl.0 + mt.stat(&gdoc).map_or(gsize, |st| gsize.saturating_sub(st.size as usize));
    for (s, l) in [(&p, p1), (&p, p2), (&t, t1), (&t, t2), (&g, gl)] {
        if let Some(i) = l.1 {
            serial_println!("[writepaused] LOST path={} bytes={} first={} known_to={} writes={} refused={}", s.path, l.0, i, s.want.len(), s.writes, s.refused);
        }
    }
    fx.own_listing(&mt);
    let _ = fx.close(&mt);
    let told = exit == alloc::format!("{}", p.refused);
    let mtold = mexit == alloc::format!("{}", sync_no) && syncs as usize == PAGES;
    let gtold = gexit == alloc::format!("{}", gsync_no) && gsyncs as usize == PAGES;
    let told = told && mtold && gtold;
    let whole = glost + mlost + p1.0 + p2.0 + t1.0 + t2.0 == 0;
    let ran = n > 0 && p.writes as usize == PAGES && p.refused > 0 && (p.refused as usize) < PAGES && sync_no > 0 && owed > 0 && gsize > 0;
    serial_println!(
        ":: WRITEPAUSED: pauses={} prog writes={} ok={} refused={} exit={} lost={}/{} | tcc writes={} refused={} exit={} bytes={} lost={}/{} | mapped fsync={} refused={} exit={} lost={} | grown fsync={} refused={} exit={} size={} lost={} -> {} ::{}",
        n, p.writes, p.writes - p.refused, p.refused, exit, p1.0, p2.0, t.writes, t.refused, texit, t.want.len(), t1.0, t2.0, syncs, sync_no, mexit, mlost, gsyncs, gsync_no, gexit, gsize, glost,
        if !whole || !told { "FAIL" } else if ran { "PASS" } else { "SKIP" },
        if whole && told && !ran { " reason=no-write-met-a-pause" } else { "" }
    );
}
