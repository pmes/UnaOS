//! CHARTER: Kernel (tests). `tests lockkeys` (LEDGER SR10899): a key typed at a password field never reaches a running Linux program.
//!
//! Every key goes in where a keyboard's does (`pal::push_event`) and takes the desktop's whole road. `linux LOCKKEYS.LNX` runs
//! on the shell task, as in the shell window; it reads its stdin and exits with the number of bytes. (A guest without the graphics takeover
//! has the bare console for a shell: its key route is the window's, `main.rs` `handle_key`.) (1) `ab` and Enter reach it, 3 bytes, though its run
//! is held up for three seconds while they are typed (SR10929). (2) The screen locks, the password is typed once: the screen opens
//! at the first try and the program was given 0 bytes. (3) Ctrl-D ends the program: it says 3. (4) Again a program, then Log Out: name and password typed
//! at the sign-in screen sign in, and no program was given a byte. (5) Ctrl-C ends a program; pressed again and again while it ends
//! (`again=`, SR10929) it does not end the shell task, and the next program starts. (6) Closing the shell window
//! ends one; keys typed at the next window while it is still ending do not reach it (`next_took=`, SR10929); `pages_out=` is how many more pages Linux programs hold than before it started. `full_took=` (SR10928): while the program runs, another window has the keyboard and its ring is
//! full; what is typed then is dropped, and the program gets none of it. The account is the lane's own test account; with any other person signed in the test does not run.
//!
//! `:: LOCKKEYS: typed=3 full_took=0 locked_took=0 first_try=1 read=3 signin_took=0 signed_in=1 ctrl_c=1 again=1 closed=1 next_took=0 drawn=1 pages_out=0 -> PASS|FAIL ::`; `drawn=0`: no drawn key was timed, so the figures of INPUTSTALL say nothing: `-> NOT RUN`

use super::{keys, vm::POOL_PAGES_USED as PAGES};
use crate::arch::{ms, sched::sleep_ms};
use crate::fs::users;
use crate::video::{crystal::login, lag::FRAMED, lock};
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};

// The program: it reads its stdin to the end and exits with the number of bytes (200 at most). Assembled into the kernel and written out as a
// static ELF, so the test needs nothing on the card.
core::arch::global_asm!(
    ".pushsection .rodata.lockkeys,\"a\",@progbits",
    ".global lockkeys_start",
    ".global lockkeys_end",
    ".type lockkeys_start, @object", // data to the kernel, as in history.rs
    ".type lockkeys_end, @object",
    "lockkeys_start:",
    "sub rsp, 256",
    "xor ebx, ebx",
    "2:",
    "xor edi, edi",
    "mov rsi, rsp",
    "mov edx, 256",
    "xor eax, eax", // read
    "syscall",
    "test rax, rax",
    "jle 3f",
    "add ebx, eax",
    "jmp 2b",
    "3:",
    "cmp ebx, 200",
    "jbe 4f",
    "mov ebx, 200",
    "4:",
    "mov edi, ebx",
    "mov eax, 231", // exit_group
    "syscall",
    "ud2",
    "lockkeys_end:",
    ".size lockkeys_start, lockkeys_end - lockkeys_start",
    ".byte 0", // the end label names a byte of its own
    ".size lockkeys_end, 1",
    ".popsection",
);

unsafe extern "C" {
    static lockkeys_start: u8;
    static lockkeys_end: u8;
}

const PROG: &str = "/home/una/LOCKKEYS.LNX";

/// Write the program out, as the person who is signed in.
fn lay() -> bool {
    // SAFETY: the two labels bound the bytes assembled above, in the kernel's read-only data.
    let code = unsafe {
        let (a, z) = (&raw const lockkeys_start, &raw const lockkeys_end);
        core::slice::from_raw_parts(a, z as usize - a as usize)
    };
    let mt = crate::fs::bootdisk::live_table();
    matches!(mt.stat(PROG), Err(crate::fs::vfs::VfsError::NoSuchPath)) && mt.put_file(PROG, &super::history::elf(code), &super::sys::who()).is_ok()
}

const ME: &[u8] = b"una";
const PW: &[u8] = b"correct-horse";

fn typed(s: &[u8]) {
    for &b in s {
        crate::pal::push_event(crate::pal::Event::Key(b));
        sleep_ms(15);
    }
}

fn wait(bound_ms: u64, f: impl Fn() -> bool) -> bool {
    let t0 = ms();
    while !f() && ms().saturating_sub(t0) < bound_ms {
        sleep_ms(5);
    }
    f()
}

fn me() -> bool {
    let mut nb = [0u8; users::NAME_MAX];
    matches!(users::whoami(&mut nb), Some(n) if &nb[..n] == ME)
}

fn took() -> u64 {
    keys::TAKEN.load(Relaxed)
}

/// A program that reads its stdin, on the shell task, as a line typed in the shell window runs it.
fn start() -> bool {
    let mut con = crate::console::Console::new();
    con.mark_in_window();
    for _ in 0..20 {
        // refused or queued while the shell is busy with the run before: the queue takes one line, and that is enough
        if crate::shelltask::submit("linux /home/una/LOCKKEYS.LNX", &mut con) {
            return wait(20_000, || super::BLOCKED.load(Acquire) == 1 && keys::looked());
        }
        sleep_ms(200);
    }
    false
}

/// Lock, type the password, and say: did it open at the first try, and how many keys did the program get?
fn through_lock() -> (bool, u64) {
    let (wrong, t) = (lock::wrong_count(), took());
    if !login::lock() || !wait(5000, lock::active) {
        return (false, u64::MAX);
    }
    typed(PW);
    typed(b"\n");
    let open = wait(20_000, || !lock::active());
    (open && lock::wrong_count() == wrong, took() - t)
}

/// Ctrl-C and Command+. three times without a pause, then a program again: does it start, and does the shell task still live?
fn pressed_twice() -> bool {
    sleep_ms(500);
    if !start() {
        return false;
    }
    let shell = crate::shelltask::job_tid();
    let mut con = crate::console::Console::new();
    con.mark_in_window();
    typed(b"\x03");
    let took = (0..3).all(|_| crate::shelltask::interrupt(&mut con));
    let ended = wait(5000, || !keys::open());
    let lived = !crate::shelltask::aborting() && crate::shelltask::job_tid() == shell;
    sleep_ms(500);
    let next = start();
    typed(b"\x03");
    took && ended && lived && next && wait(5000, || !keys::open())
}

/// Close the shell's window under a program: did it end, and how many pages are held that were not before?
fn close_leg() -> (u64, bool, u64) {
    let mut out = (u64::MAX, false, u64::MAX);
    for _ in 0..2 {
        // twice: the first run fills what the kernel keeps (tables, kept file pages)
        crate::video::dock::post_launch(crate::video::dock::PinnedApp::Shell);
        sleep_ms(2000);
        let before = PAGES.load(Acquire);
        if !start() {
            return out;
        }
        let shell = (1..=crate::video::wm::slots() as u32).find(|&id| crate::video::wm::owner_of(id) == Some(crate::video::wm::KERNEL_OWNER_DESKTOP));
        let Some(id) = shell else { return out };
        keys::HOLD_MS.store(3000, Release);
        wait(1000, || keys::HOLD_MS.load(Acquire) == 0);
        let t = took();
        crate::video::wm::close(id);
        let shut = wait(2000, keys::shut_now); // its run is held up, so it is still there
        crate::video::dock::post_launch(crate::video::dock::PinnedApp::Shell);
        typed(b"zz"); // and what is typed at the next window is not its
        sleep_ms(300);
        typed(b"\x08\x08"); // apart, so that both are drawn
        typed(b"zz\x08\x08"); // and once more, with the window surely open
        let alive = keys::shut_now();
        let ended = wait(10_000, || !keys::open());
        sleep_ms(3000);
        out = (PAGES.load(Acquire).saturating_sub(before), ended && shut && alive, took() - t);
    }
    out
}

/// `tests logoutdisk` (LEDGER SR11051): a UnaFS disk that is not the system's is open to the person who is signed in. After Log Out nobody has it, not
/// even by asking again, for three seconds; after the next sign-in it is there again. `old=` is the fault, made on purpose in the same Log Out.
/// `:: SIGNOUTGAP: disk=<handle> old=<open|closed> now=<open|closed> later=<open|closed> back=<0|1> signed_in=<0|1> -> PASS|FAIL|NOT RUN ::`
#[cfg(feature = "unafs")]
pub fn logoutdisk_selftest() {
    use crate::fs::sysdisk::gap;
    let Some(h) = gap::read_then_open() else {
        serial_println!(":: SIGNOUTGAP: disk=none -> NOT RUN :: reason=no-mounted-disk-that-is-not-the-system's ::");
        return;
    };
    if !me() || !users::verify(ME, PW) || lock::active() || login::is_open() {
        serial_println!(":: SIGNOUTGAP: disk={:?} -> SKIP reason=not-the-test-account ::", h);
        return;
    }
    gap::ON.store(true, Release);
    let _ = users::logout();
    if !login::is_open() {
        login::reopen_after_logout();
    }
    let up = wait(5000, login::is_open);
    let mut later = false;
    for _ in 0..30 {
        later |= gap::read_then_open().is_some();
        sleep_ms(100);
    }
    typed(ME);
    typed(b"\t");
    typed(PW);
    typed(b"\n");
    let signed = wait(30_000, || me() && !login::is_open());
    let back = wait(10_000, || gap::read_then_open() == Some(h));
    let (old, now) = gap::seen();
    let w = |open: bool| if open { "open" } else { "closed" };
    let pass = up && old && !now && !later && signed && back;
    serial_println!(
        ":: SIGNOUTGAP: disk={:?} old={} now={} later={} back={} signed_in={} -> {} ::",
        h, w(old), w(now), w(later), back as u8, signed as u8, if pass { "PASS" } else { "FAIL" }
    );
}

/// `tests viewkept` (LEDGER SR11074): a folder's view changed just before a Log Out, the disk held for longer than the Log Out waits: it stays kept
/// for that person, nobody at the sign-in screen gets it written, and after their next sign-in the folder has it.
/// `:: VIEWKEPT: left=<0|1> away=<0|1> signed_in=<0|1> back=<0|1> after_ms=<n> -> PASS|FAIL|NOT RUN ::`
#[cfg(all(feature = "witness", feature = "wc", feature = "unafs", feature = "quarry", feature = "tests-at-boot"))]
pub fn viewkept_selftest() {
    use crate::fs::unafs::splitwrite::{held_as_a_commit, hold_as_a_commit};
    use crate::video::quarry::live::folderview::viewkept;
    if !me() || !users::verify(ME, PW) || lock::active() || login::is_open() {
        serial_println!(":: VIEWKEPT: -> SKIP reason=not-the-test-account ::");
        return;
    }
    let _ = crate::fs::pathauth::glasswit_lift(); // this task acts as the person at the screen from here on
    let Some(dir) = viewkept::folder() else {
        serial_println!(":: VIEWKEPT: -> NOT RUN reason=no-folder-of-theirs ::");
        return;
    };
    if !hold_as_a_commit(6000) {
        serial_println!(":: VIEWKEPT: -> NOT RUN reason=disk-not-held ::");
        return;
    }
    crate::drivers::diskcmd::as_render(|| viewkept::put(&dir));
    let _ = users::logout();
    if !login::is_open() {
        login::reopen_after_logout();
    }
    let up = wait(5000, login::is_open);
    let left = viewkept::left(&dir);
    let free = wait(20_000, || !held_as_a_commit());
    sleep_ms(3000); // nobody is signed in, the disk is free: it must go on waiting
    let away = viewkept::left(&dir);
    typed(ME);
    typed(b"\t");
    typed(PW);
    typed(b"\n");
    let signed = wait(30_000, || me() && !login::is_open());
    let t0 = crate::arch::ms();
    let back = wait(20_000, || !viewkept::left(&dir) && viewkept::has(&dir));
    let ms = crate::arch::ms() - t0;
    viewkept::clean(&dir);
    let word = if !left || !up || !free { "NOT RUN (the view was written before the Log Out ended)" } else if away && signed && back { "PASS" } else { "FAIL" };
    serial_println!(":: VIEWKEPT: left={} away={} signed_in={} back={} after_ms={} -> {} ::", left as u8, away as u8, signed as u8, back as u8, ms, word);
}

/// `tests compnodraw` (LEDGER SR11066): in an idle shell window every key's timing ends, soon: ten bursts of four keys that are drawn together, and ten
/// Ctrl-Bs, which the line editor has no use for: they draw nothing and are counted apart.
/// `:: COMPNODRAW: burst=10/10 empty=10/10 nodraw=<n> longest_ms=<n> -> PASS|FAIL ::`
pub fn nodraw_selftest() {
    use crate::video::lag::{key_waits, nodraw};
    let ended = |longest: &mut u64| {
        let t0 = crate::arch::ms();
        let ok = wait(1000, || !key_waits());
        *longest = (*longest).max(crate::arch::ms() - t0);
        ok as u32
    };
    let (mut burst, mut empty, mut longest) = (0, 0, 0);
    typed(b"\x15"); // Ctrl-U: whatever the test before left on the line
    wait(3000, || !key_waits());
    for _ in 0..10 {
        for _ in 0..4 {
            crate::pal::push_event(crate::pal::Event::Key(b'z'));
        }
        sleep_ms(20); // the first is on its way
        burst += ended(&mut longest);
        typed(&[8; 4]);
        wait(3000, || !key_waits());
    }
    typed(b"\x15");
    wait(3000, || !key_waits());
    let n = nodraw();
    for _ in 0..10 {
        typed(b"\x02"); // Ctrl-B: the line editor has no use for it (Backspace on an empty line is drawn again)
        empty += ended(&mut longest);
    }
    let n = nodraw() - n;
    let pass = burst == 10 && empty == 10 && n == 10;
    serial_println!(":: COMPNODRAW: burst={}/10 empty={}/10 nodraw={} longest_ms={} -> {} ::", burst, empty, n, longest, if pass { "PASS" } else { "FAIL" });
}

pub fn selftest() {
    if !me() || !users::verify(ME, PW) || lock::active() || login::is_open() {
        serial_println!(":: LOCKKEYS: -> SKIP reason=not-the-test-account ::");
        return;
    }
    if !lay() {
        serial_println!(":: LOCKKEYS: -> SKIP reason=no-program ::");
        return;
    }
    let mut ok = start();
    let t = took();
    keys::HOLD_MS.store(3000, Release);
    ok &= wait(1000, || keys::HOLD_MS.load(Acquire) == 0);
    sleep_ms(2300);
    typed(b"ab\n"); // the run is held up for longer than two seconds: still the program's
    ok &= took() == t;
    ok &= wait(3000, || took() - t >= 3);
    let n = took() - t;
    let t = took();
    crate::arch::syscall::full_ring(true);
    typed(b"zz");
    sleep_ms(200);
    crate::arch::syscall::full_ring(false);
    let full = took() - t;
    let (first, locked) = through_lock();
    typed(b"\x04");
    ok &= wait(10_000, || !keys::open());
    let eof = super::EXIT_CODE.load(Acquire);

    ok &= start();
    let t = took();
    let _ = users::logout();
    if !login::is_open() {
        login::reopen_after_logout();
    }
    ok &= wait(5000, login::is_open);
    typed(ME);
    typed(b"\t");
    typed(PW);
    typed(b"\n");
    let signed = wait(30_000, || me() && !login::is_open());
    let signin = took() - t;
    ok &= wait(10_000, || !keys::open());

    sleep_ms(3000);
    ok &= start();
    typed(b"\x03");
    let ctrl_c = wait(5000, || !keys::open());
    let again = pressed_twice();
    sleep_ms(2000);
    let (out, closed, after) = close_leg();
    // INPUTSTALL: a key that is drawn, in an idle shell window, is still timed to its frame.
    let f = FRAMED[0].load(Relaxed);
    typed(b"z");
    let drawn = wait(500, || FRAMED[0].load(Relaxed) > f);
    typed(b"\x08");
    let _ = crate::fs::bootdisk::live_table().unlink(PROG, crate::fs::vfs::KERNEL_PRINCIPAL);
    let pass = ok && drawn && closed && after == 0 && out == 0 && n == 3 && full == 0 && first && locked == 0 && eof == 3 && signed && signin == 0 && ctrl_c && again;
    serial_println!(
        ":: LOCKKEYS: typed={} full_took={} locked_took={} first_try={} read={} signin_took={} signed_in={} ctrl_c={} again={} closed={} next_took={} drawn={} pages_out={} -> {} ::",
        n, full, locked, first as u8, eof, signin, signed as u8, ctrl_c as u8, again as u8, closed as u8, after, drawn as u8, out, if !drawn { "NOT RUN" } else if pass { "PASS" } else { "FAIL" }
    );
}
