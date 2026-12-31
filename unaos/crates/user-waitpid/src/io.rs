// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHILDIO: the parts of WAITPID.ELF for SYS_SPAWN_REQ, SYS_PIPE and SYS_POLL (una-abi's SPAWNREQ block). `tests childio`
//! launches `waitpid io`: the parent of every leg below, one `[childio] leg=` line each, then exit(ran << 16 | passed).
//! The children, whose handles 0, 1 and 2 are what the leg gave them:
//!
//!   flood        write FLOOD bytes of the pattern to 1; end with 0, or 0xE0 when 1 is a broken pipe
//!   cat          copy 0 to 1 until 0 ends; end with how many bytes
//!   both         write OUT to 1 by the old SYS_WRITE and ERR to 2
//!   late         sleep 200 ms, write one byte to 1, sleep 200 ms, end
//!   pass <part>  start `<part>` with this program's own 0, 1 and 2, and end as it ended
//!   extra        copy 7 to 40; end with 0 if 41 is the only other handle besides 0, 1 and 2, all null
//!   hold         write "h" to 1 and stay
//!   told         start `hold` with this program's 1, and one with its 2 by an `orphan` that ends; say "r"; then a
//!                digit for each request to stop, and end with the number of the second; before it, that its own `hold` was ended
//!   orphan       start `hold` with this program's 1 and end
//!   untold       open a stop handle and close it, start `hold` with this program's 1, say "r" and stay
//!   once         open a stop handle, wait for one request, end with 40 + its number
//!   size         end with the size of its 1 and 2, PLAIN if they are a plain pipe; `size turn plain|window`: with the size that comes after that
//!   see          end with 0 if it was started as leg `started` says; else with the number of the first thing that is not so

use super::{arg, exit, nap, now, sys, wait, Line, Leg, COULD_NOT, PATH};
use core::ptr::addr_of_mut;
use una_abi::*;

const OUT: &[u8] = b"to the output\n";
const ERR: &[u8] = b"to the error output\n";
/// More than four pipes hold.
const FLOOD: usize = 300_000;
const BROKEN: u64 = 0xE0;
/// The words of `see`: more, and longer, than the args page takes.
const MANY: usize = 200;
const LONG: usize = 100;

/// Every byte value, in no short period.
fn pattern(i: usize) -> u8 {
    (i ^ i >> 8 ^ i >> 16) as u8
}

fn read(h: u64, b: &mut [u8]) -> i64 {
    sys(SYS_FILE_READ, h, b.as_mut_ptr() as u64, b.len() as u64, FILE_AT_POS)
}
fn write(h: u64, b: &[u8]) -> i64 {
    sys(SYS_FILE_WRITE, h, b.as_ptr() as u64, b.len() as u64, FILE_AT_POS)
}
/// All of `b`, or the errno.
fn write_all(h: u64, mut b: &[u8]) -> i64 {
    while !b.is_empty() {
        match write(h, b) {
            n if n > 0 => b = &b[n as usize..],
            0 => return EIO,
            e => return e,
        }
    }
    0
}
fn close(h: u64) -> i64 {
    sys(SYS_FILE_CLOSE, h, 0, 0, 0)
}

fn pipe() -> Option<[u64; 2]> {
    let mut p = [u64::MAX; 2];
    let rc = sys(SYS_PIPE, p.as_mut_ptr() as u64, 0, 0, 0);
    // SAFETY: `p` is a live local; read as the kernel left it.
    (rc == 0).then(|| unsafe { core::ptr::read_volatile(&p) })
}

fn at(b: &[u8]) -> SpawnArg {
    SpawnArg { ptr: b.as_ptr() as u64, len: b.len() as u64 }
}

fn request<'a>(words: &'a [SpawnArg], env: &'a [SpawnArg], cwd: &'a [u8], stdio: [u64; 3]) -> SpawnReq {
    SpawnReq {
        path: at(PATH), args: words.as_ptr() as u64, args_len: words.len() as u64, env: env.as_ptr() as u64, env_len: env.len() as u64,
        cwd: at(cwd), stdio,
    }
}
fn ask(r: &SpawnReq) -> i64 {
    sys(SYS_SPAWN_REQ, r as *const SpawnReq as u64, SPAWN_REQ_LEN as u64, 0, 0)
}
fn ask_extra(req: SpawnReq, extra: &[SpawnHandle]) -> i64 {
    let r = SpawnReqExtra { req, extra: extra.as_ptr() as u64, extra_len: extra.len() as u64 };
    sys(SYS_SPAWN_REQ, &r as *const SpawnReqExtra as u64, SPAWN_REQ_EXTRA_LEN as u64, 0, 0)
}

/// Start the part `words` with these handles. The pid, `None` if it did not start.
fn start(words: &[&[u8]], stdio: [u64; 3]) -> Option<i64> {
    let mut v = [at(b"waitpid"); 4];
    for (to, w) in v[1..].iter_mut().zip(words) {
        *to = at(w);
    }
    let pid = ask(&request(&v[..words.len() + 1], &[], b"/", stdio));
    if pid <= 0 {
        Line::new().put(b"[childio] part=").put(words[0]).put(b" spawn refused rc=").dec(pid).flush();
        return None;
    }
    Some(pid)
}

fn ended(pid: i64) -> (u32, u64) {
    let r = wait(pid, 0);
    if r.0 == 0 { (r.1.kind, r.1.code) } else { (u32::MAX, r.0 as u64) }
}
fn kill(pid: i64) -> i64 {
    sys(SYS_KILL, pid as u64, 0, 0, 0)
}

fn poll(items: &mut [PollItem], ns: u64) -> i64 {
    sys(SYS_POLL, items.as_mut_ptr() as u64, items.len() as u64, ns, 0)
}
fn item(handle: u64, want: u32) -> PollItem {
    PollItem { handle, want, ready: 99 }
}

/// Read `h` to its end: is it `want`, whole?
fn is_all(h: u64, want: &[u8]) -> bool {
    let (mut n, mut same, mut b) = (0, true, [0u8; 512]);
    loop {
        match read(h, &mut b) {
            0 => return same && n == want.len(),
            k if k > 0 => {
                for &c in &b[..k as usize] {
                    same &= want.get(n) == Some(&c);
                    n += 1;
                }
            }
            _ => return false,
        }
    }
}

/// The writer fills the pipe and waits, and every byte arrives in its place.
fn leg_full() -> Leg {
    let [r, w] = pipe()?;
    let pid = start(&[b"flood"], [HANDLE_NULL, w, HANDLE_NULL])?;
    close(w);
    nap(300);
    let still = wait(pid, WAIT_NOHANG).0 == EAGAIN;
    let (mut n, mut wrong, mut b) = (0usize, 0usize, [0u8; 1000]);
    let end = loop {
        match read(r, &mut b) {
            k if k > 0 => {
                for &c in &b[..k as usize] {
                    wrong += (c != pattern(n)) as usize;
                    n += 1;
                }
            }
            e => break e,
        }
    };
    let e = ended(pid);
    close(r);
    Line::new().put(b"[childio] leg=full waited=").dec(still as i64).put(b" bytes=").dec(n as i64).put(b" wrong=").dec(wrong as i64)
        .put(b" end=").dec(end).put(b" exit=").hex(e.1).flush();
    Some(still && n == FLOOD && wrong == 0 && end == 0 && e == (WAIT_EXITED, 0))
}

fn leg_apart() -> Leg {
    let ([r1, w1], [r2, w2]) = (pipe()?, pipe()?);
    let pid = start(&[b"both"], [HANDLE_NULL, w1, w2])?;
    close(w1);
    close(w2);
    let ok = is_all(r1, OUT) & is_all(r2, ERR);
    let e = ended(pid);
    close(r1);
    close(r2);
    Some(ok && e == (WAIT_EXITED, 0))
}

/// The parent closes the child's input, and the child sees its end.
fn leg_closed() -> Leg {
    let ([r0, w0], [r1, w1]) = (pipe()?, pipe()?);
    let pid = start(&[b"cat"], [r0, w1, HANDLE_NULL])?;
    close(r0);
    close(w1);
    let all: [u8; 256] = core::array::from_fn(|i| i as u8);
    let sent = write_all(w0, &all);
    close(w0);
    let ok = is_all(r1, &all);
    let e = ended(pid);
    close(r1);
    Some(sent == 0 && ok && e == (WAIT_EXITED, 256))
}

/// The only writer of a pipe is killed, or faults: the reader sees the end.
fn leg_gone() -> Leg {
    let mut ok = true;
    for part in [&b"hang"[..], b"fault"] {
        let [r, w] = pipe()?;
        let pid = start(&[part], [HANDLE_NULL, w, HANDLE_NULL])?;
        close(w);
        let mut one = [item(r, POLL_READ)];
        if part == b"hang" {
            ok &= poll(&mut one, 100_000_000) == 0 && kill(pid) == 0;
        }
        ok &= read(r, &mut [0; 8]) == 0;
        ok &= ended(pid).0 == if part == b"hang" { WAIT_KILLED } else { WAIT_FAULTED };
        close(r);
    }
    Some(ok)
}

/// No reader is left: a write is refused, also one that was waiting.
fn leg_broken() -> Leg {
    let [r, w] = pipe()?;
    close(r);
    let at_once = write(w, b"x") == EPIPE;
    close(w);
    let [r, w] = pipe()?;
    let pid = start(&[b"flood"], [HANDLE_NULL, w, HANDLE_NULL])?;
    close(w);
    nap(200);
    close(r);
    Some(at_once && ended(pid) == (WAIT_EXITED, BROKEN))
}

/// The child of a child has the first one's own input and output.
fn leg_inherit() -> Leg {
    let ([r0, w0], [r1, w1]) = (pipe()?, pipe()?);
    let pid = start(&[b"pass", b"cat"], [r0, w1, HANDLE_NULL])?;
    close(r0);
    close(w1);
    let sent = write_all(w0, OUT);
    close(w0);
    let ok = is_all(r1, OUT);
    let e = ended(pid);
    close(r1);
    Some(sent == 0 && ok && e == (WAIT_EXITED, OUT.len() as u64))
}

/// Nothing: the time limit. Then a byte, then the end; and a writer's room.
fn leg_poll() -> Leg {
    let ([r, w], [r2, w2]) = (pipe()?, pipe()?);
    let mut two = [item(r2, POLL_READ), item(r, POLL_READ)];
    let t = now();
    let none = poll(&mut two, 50_000_000);
    let took = now() - t;
    let room = poll(&mut [item(w, POLL_WRITE)], NO_TIMEOUT);
    let pid = start(&[b"late"], [HANDLE_NULL, w, HANDLE_NULL])?;
    close(w);
    let one = poll(&mut two, NO_TIMEOUT);
    // SAFETY: a live local; read as the kernel left it.
    let ready = |two: &[PollItem; 2]| unsafe { core::ptr::read_volatile(two) }.map(|i| i.ready);
    let byte = ready(&two);
    let got = read(r, &mut [0; 8]);
    let end = poll(&mut two, NO_TIMEOUT);
    let over = ready(&two);
    let shut = (poll(&mut [item(999, POLL_READ)], 0), poll(&mut two, 0));
    let e = ended(pid);
    let _ = [r, r2, w2].map(close);
    Line::new().put(b"[childio] leg=poll none=").dec(none).put(b" ms=").dec(took as i64 / 1_000_000).put(b" room=").dec(room)
        .put(b" one=").dec(one).put(b" ready=").dec(byte[1] as i64).put(b" end=").dec(over[1] as i64).put(b" bad=").dec(shut.0).flush();
    Some(
        none == 0 && took >= 50_000_000 && room == 1 && one == 1 && byte == [0, POLL_READ] && got == 1 && end == 1
            && over == [0, POLL_READ | POLL_END] && shut == (EBADF, 1) && e == (WAIT_EXITED, 0),
    )
}

/// The words `see` gets besides its part: `w<i>` and `LONG` bytes.
static mut WORDS: [[u8; LONG]; MANY] = [[0; LONG]; MANY];

/// Handles, words, environment, folder and program, as the request gave them.
fn leg_started() -> Leg {
    let [r, w] = pipe()?;
    // SAFETY: this program has one thread.
    let words = unsafe { &mut *addr_of_mut!(WORDS) };
    let mut v = [at(b"see"); MANY + 2];
    v[0] = at(b"waitpid");
    for (i, b) in words.iter_mut().enumerate() {
        b.fill(b'a' + (i % 26) as u8);
        v[i + 2] = at(b);
    }
    let pid = ask(&request(&v, &[at(b"A=1"), at("B=zwei €".as_bytes())], b"/apps", [HANDLE_NULL, w, r]));
    if pid <= 0 {
        Line::new().put(b"[childio] leg=started spawn refused rc=").dec(pid).flush();
        return None;
    }
    let e = ended(pid);
    close(r);
    close(w);
    Line::new().put(b"[childio] leg=started see=").hex(e.1).flush();
    Some(e == (WAIT_EXITED, 0))
}

/// Handles at numbers of the parent's choice; and the request without them.
fn leg_extra() -> Leg {
    let ([r0, w0], [r1, w1]) = (pipe()?, pipe()?);
    let v = [at(b"waitpid"), at(b"extra")];
    let more = [SpawnHandle { child: 40, handle: w1 }, SpawnHandle { child: 7, handle: r0 }, SpawnHandle { child: 41, handle: w1 }];
    let pid = ask_extra(request(&v, &[], b"/", [HANDLE_NULL; 3]), &more);
    if pid <= 0 {
        Line::new().put(b"[childio] leg=extra spawn refused rc=").dec(pid).flush();
        return None;
    }
    close(r0);
    close(w1);
    let sent = write_all(w0, OUT);
    close(w0);
    let ok = is_all(r1, OUT);
    close(r1);
    let e = ended(pid);
    let v = [at(b"waitpid"), at(b"exit"), at(b"0")];
    let r = SpawnReqExtra { req: request(&v, &[], b"/", [HANDLE_NULL; 3]), extra: 8, extra_len: 0 }; // not looked at
    let old = sys(SYS_SPAWN_REQ, &r as *const SpawnReqExtra as u64, SPAWN_REQ_EXTRA_LEN as u64, 0, 0);
    Some(sent == 0 && ok && e == (WAIT_EXITED, 0) && old > 0 && ended(old) == (WAIT_EXITED, 0))
}

/// One byte of `h`, 0 if there is none.
fn byte(h: u64) -> u8 {
    let mut b = [0];
    if read(h, &mut b) == 1 { b[0] } else { 0 }
}

/// Asked to stop: the program that wants to be told is told, each time; what it started is ended, also what a program
/// between them, that has ended, had started.
fn leg_told() -> Leg {
    let ([r, w], [r2, w2]) = (pipe()?, pipe()?);
    let pid = start(&[b"told"], [HANDLE_NULL, w, w2])?;
    close(w);
    close(w2);
    let mut up = [byte(r), byte(r)]; // its own `hold`, and itself, in either order
    up.sort_unstable();
    let far = byte(r2);
    let first = sys(SYS_STOP, pid as u64, 0, 0, 0);
    let one = byte(r);
    let gone = is_all(r2, b""); // the far one held the last writing end
    let held = byte(r);
    let lives = wait(pid, WAIT_NOHANG).0 == EAGAIN;
    let second = sys(SYS_STOP, pid as u64, 0, 0, 0);
    let two = byte(r);
    let e = ended(pid);
    close(r);
    close(r2);
    Line::new().put(b"[childio] leg=told up=").put(&up).put(b" far=").put(&[far]).put(b" rc=").dec(first).put(b",").dec(second).put(b" said=")
        .put(&[one, held, two]).put(b" gone=").dec(gone as i64).put(b" lives=").dec(lives as i64).put(b" exit=").hex(e.1).flush();
    Some(up == *b"hr" && far == b'h' && (first, second) == (0, 0) && [one, held, two] == *b"1k2" && gone && lives && e == (WAIT_EXITED, 2))
}

/// A program that is not told, or no longer, is ended with all it started; and who may ask.
fn leg_untold() -> Leg {
    let [r, w] = pipe()?;
    let pid = start(&[b"untold"], [HANDLE_NULL, w, HANDLE_NULL])?;
    close(w);
    let up = [byte(r), byte(r)];
    let rc = sys(SYS_STOP, pid as u64, 0, 0, 0);
    let gone = is_all(r, b"");
    close(r);
    let e = ended(pid);
    let after = sys(SYS_STOP, pid as u64, 0, 0, 0);
    let me = sys(SYS_QUERY_NUM, QUERY_PID, 0, 0, 0);
    let own = sys(SYS_STOP, me as u64, 0, 0, 0);
    let done = start(&[b"hold"], [HANDLE_NULL; 3])?;
    let k = kill(done);
    nap(300);
    let over = sys(SYS_STOP, done as u64, 0, 0, 0);
    let f = ended(done);
    Line::new().put(b"[childio] leg=untold rc=").dec(rc).put(b" gone=").dec(gone as i64).put(b" kind=").dec(e.0 as i64).put(b" after=").dec(after)
        .put(b" own=").dec(own).put(b" over=").dec(over).flush();
    Some(up.contains(&b'h') && up.contains(&b'r') && rc == 0 && gone && e == (WAIT_KILLED, 0) && after == ECHILD && own == ECHILD
        && k == 0 && over == ESRCH && f == (WAIT_KILLED, 0))
}

/// What a wrong request answers; nothing is started.
fn leg_refused() -> Leg {
    let v = [at(b"waitpid"), at(b"exit"), at(b"0")];
    let good = || request(&v, &[], b"/", [HANDLE_NULL; 3]);
    let null = [HANDLE_NULL; 3];
    let is = |name: &[u8], rc: i64, want: i64| {
        if rc != want {
            Line::new().put(b"[childio] leg=refused case=").put(name).put(b" rc=").dec(rc).put(b" want=").dec(want).flush();
        }
        rc == want
    };
    let extra = |l: &[SpawnHandle]| ask_extra(good(), l);
    let h = |child, handle| SpawnHandle { child, handle };
    let r = good();
    let size = sys(SYS_SPAWN_REQ, &r as *const SpawnReq as u64, SPAWN_REQ_LEN as u64 - 8, 0, 0);
    Some(
        is(b"size", size, EINVAL)
            & is(b"pointer", sys(SYS_SPAWN_REQ, 8, SPAWN_REQ_EXTRA_LEN as u64, 0, 0), EFAULT)
            & is(b"handle", ask(&request(&v, &[], b"/", [0, 999, 0])), EBADF)
            & is(b"variable", ask(&request(&v, &[at(b"=x")], b"/", null)), EINVAL)
            & is(b"no-folder", ask(&request(&v, &[], b"/not-there", null)), ENOENT)
            & is(b"file-folder", ask(&request(&v, &[], PATH, null)), ENOTDIR)
            & is(b"no-program", ask(&SpawnReq { path: at(b"/apps/NOT-THERE.ELF"), ..good() }), ENOENT)
            & is(b"folder-program", ask(&SpawnReq { path: at(b"/apps"), ..good() }), EISDIR)
            & is(b"extra-stdio", extra(&[h(2, 0)]), EINVAL)
            & is(b"extra-high", extra(&[h(1024, 0)]), EINVAL)
            & is(b"extra-twice", extra(&[h(5, 0), h(6, 0), h(5, 1)]), EINVAL)
            & is(b"extra-handle", extra(&[h(5, 0), h(6, 999)]), EBADF)
            & is(b"extra-null", extra(&[h(5, HANDLE_NULL)]), EBADF)
            & is(b"pipe-pointer", sys(SYS_PIPE, 8, 0, 0, 0), EFAULT),
    )
}

/// A child that waits in a read, and one that waits in a poll, are killed there; what they read has no reader then.
fn leg_killed() -> Leg {
    let mut ok = true;
    for part in [&b"cat"[..], b"await"] {
        let [r, w] = pipe()?;
        let pid = start(&[part], [r, HANDLE_NULL, HANDLE_NULL])?;
        close(r);
        nap(200);
        ok &= kill(pid) == 0 && ended(pid) == (WAIT_KILLED, 0) && write(w, b"x") == EPIPE;
        close(w);
    }
    Some(ok)
}

/// This program's launcher reads by the old calls what a child writes to the console it shares; what it types, the child
/// reads.
fn leg_console() -> Leg {
    let mut v = [at(PATH); 3];
    v[1] = at(b"pass");
    v[2] = at(b"answer");
    let pid = sys(SYS_SPAWN_PATH, PATH.as_ptr() as u64, PATH.len() as u64, v.as_ptr() as u64, 3 | SPAWN_PIPE);
    if pid <= 0 {
        return None;
    }
    let (mut b, mut n, mut typed) = ([0u8; 64], 0, 0);
    let t = now();
    while now() - t < 5_000_000_000 {
        match sys(SYS_PIPE_READ, pid as u64, b[n..].as_mut_ptr() as u64, (b.len() - n) as u64, 0) {
            0 => break,
            k if k > 0 => n += k as usize,
            _ => nap(10),
        }
        if typed <= 0 && b[..n].starts_with(b"say: ") {
            typed = sys(SYS_PIPE_WRITE, pid as u64, b"hello\n".as_ptr() as u64, 6, 0);
        }
    }
    let e = ended(pid);
    Line::new().put(b"[childio] leg=console typed=").dec(typed).put(b" bytes=").dec(n as i64).put(b" exit=").hex(e.1).flush();
    Some(typed == 6 && &b[..n] == b"say: hello\n" && e == (WAIT_EXITED, 0))
}

/// `size` was told a plain pipe.
const PLAIN: u64 = 0xF1A1;
const fn shows(cols: u64, rows: u64) -> u64 {
    cols | rows << 32
}

/// Start `words` by SYS_SPAWN_PATH with a pipe, tell it `then` once it runs, and wait for its end.
fn piped(words: &[&[u8]], then: Option<u64>) -> Option<(u32, u64)> {
    let mut v = [at(b"waitpid"); 4];
    for (to, w) in v[1..].iter_mut().zip(words) {
        *to = at(w);
    }
    let pid = sys(SYS_SPAWN_PATH, PATH.as_ptr() as u64, PATH.len() as u64, v.as_ptr() as u64, (words.len() + 1) as u64 | SPAWN_PIPE);
    if pid <= 0 {
        return None;
    }
    if let Some(size) = then {
        nap(200);
        if sys(SYS_CONSOLE_SET_SIZE, pid as u64, size, 0, 0) != 0 {
            return Some((u32::MAX, 0));
        }
    }
    let e = ended(pid);
    let mut b = [0u8; 16];
    while sys(SYS_PIPE_READ, pid as u64, b.as_mut_ptr() as u64, 16, 0) != 0 {
        nap(5);
    }
    Some(e)
}

/// A program's console: a plain pipe, until its launcher says it is a window; then that window's size, also for a child's child.
fn leg_window() -> Leg {
    let size = |h: u64| sys(SYS_CONSOLE_SIZE, h, 0, 0, 0);
    let set = |pid: u64, size: u64| sys(SYS_CONSOLE_SET_SIZE, pid, size, 0, 0);
    let (a, b) = (shows(132, 43), shows(90, 20));
    let before = piped(&[b"size"], None)?;
    let ok = set(0, a);
    let first = piped(&[b"size"], None)?;
    let below = piped(&[b"pass", b"size"], None)?;
    let turned = piped(&[b"size", b"turn", b"window"], Some(b))?;
    let off = set(0, 0);
    let after = piped(&[b"size"], None)?;
    let late = piped(&[b"size", b"turn", b"plain"], Some(a))?;
    let [r, w] = pipe()?;
    let bad = [size(w), size(999), set(1 << 40, a), set(0, 1 << 16)];
    close(r);
    close(w);
    Line::new().put(b"[childio] leg=window before=").hex(before.1).put(b" first=").hex(first.1).put(b" below=").hex(below.1).put(b" turned=").hex(turned.1)
        .put(b" after=").hex(after.1).put(b" late=").hex(late.1).put(b" own=").hex(size(1) as u64).flush();
    let is = |e: (u32, u64), s: u64| e == (WAIT_EXITED, s);
    Some(is(before, PLAIN) && is(first, a) && is(below, a) && is(turned, b) && is(after, PLAIN) && is(late, a) && (ok, off) == (0, 0)
        && bad == [ENOTTY, EBADF, ECHILD, EINVAL] && size(1) >= 0)
}

/// The machine's name, whole and cut; and this program's own path, which the kernel started, not SYS_SPAWN_REQ.
fn leg_named() -> Leg {
    let mut b = [b'#'; HOST_NAME_MAX + 1];
    let whole = sys(SYS_HOST_NAME, b.as_mut_ptr() as u64, b.len() as u64, 0, 0);
    let n = whole.clamp(0, HOST_NAME_MAX as i64) as usize;
    let good = n > 0 && core::str::from_utf8(&b[..n]).is_ok() && !b[..n].contains(&0) && b[n] == b'#';
    let mut c = [b'#'; 4];
    let cut = sys(SYS_HOST_NAME, c.as_mut_ptr() as u64, 3, 0, 0);
    let bad = sys(SYS_HOST_NAME, 8, 3, 0, 0);
    let path = started_with(START_PROGRAM) == PATH;
    Line::new().put(b"[childio] leg=named name=").put(&b[..n]).put(b" cut=").dec(cut).put(b" bad=").dec(bad).put(b" path=").dec(path as i64).flush();
    Some(whole > 3 && good && cut == whole && c[..3] == b[..3] && c[3] == b'#' && bad == EFAULT && path)
}

pub fn legs() -> ! {
    // In the order of their bits; `tests childio` names them in the same order.
    let legs: [fn() -> Leg; 16] = [
        leg_full, leg_apart, leg_closed, leg_gone, leg_broken, leg_inherit, leg_poll, leg_started, leg_refused, leg_killed, leg_console, leg_extra, leg_told, leg_untold, leg_window, leg_named,
    ];
    let (mut ran, mut passed) = (0u64, 0u64);
    for (i, f) in legs.iter().enumerate() {
        let r = f();
        ran |= (r.is_some() as u64) << i;
        passed |= ((r == Some(true)) as u64) << i;
    }
    exit(ran << 16 | passed)
}

/// `START_INFO` into a buffer of this program's: what there is of `which`.
pub fn started_with(which: u64) -> &'static [u8] {
    static mut INFO: [u8; 32 * 1024] = [0; 32 * 1024];
    // SAFETY: this program asks from one thread, and uses one answer before it asks for the next.
    let b = unsafe { &mut *addr_of_mut!(INFO) };
    let n = sys(SYS_START_INFO, which, b.as_mut_ptr() as u64, b.len() as u64, 0);
    &b[..(n.max(0) as usize).min(b.len())]
}

fn kind(h: u64) -> i64 {
    let mut s = FileStat { kind: 99, ..FileStat::default() };
    match sys(SYS_FILE_STAT, h, &mut s as *mut FileStat as u64, FILE_STAT_LEN as u64, 0) {
        // SAFETY: a live local; read as the kernel left it.
        0 => unsafe { core::ptr::read_volatile(&s.kind) as i64 },
        e => e,
    }
}

fn see() -> u64 {
    let (null, pipe) = (FILE_KIND_NULL as i64, FILE_KIND_PIPE as i64);
    let checks: [&dyn Fn() -> bool; 8] = [
        &|| [kind(0), kind(1), kind(2)] == [null, pipe, pipe],
        &|| (3..64).all(|h| kind(h) == EBADF),
        &|| read(0, &mut [0; 4]) == 0 && write(0, b"away") == 4,
        &|| started_with(START_ENV) == "A=1\0B=zwei €\0".as_bytes(),
        &|| started_with(START_FOLDER) == b"/apps",
        &|| started_with(START_PROGRAM) == PATH,
        &|| {
            let mut b = [0u8; 64];
            let n = sys(SYS_FOLDER_GET, b.as_mut_ptr() as u64, 64, 0, 0);
            n == 5 && &b[..5] == b"/apps"
        },
        &|| {
            let mut words = started_with(START_ARGS).split(|c| *c == 0);
            words.next() == Some(b"waitpid") && words.next() == Some(b"see")
                && (0..MANY).all(|i| words.next().is_some_and(|w| w.len() == LONG && w.iter().all(|c| *c == b'a' + (i % 26) as u8)))
                && words.next() == Some(b"") && words.next().is_none()
        },
    ];
    checks.iter().position(|c| !c()).map_or(0, |i| i as u64 + 1)
}

/// The number of the next request to stop.
fn request_of(h: u64) -> u64 {
    let mut b = [0u8; 16];
    if read(h, &mut b) == STOP_REQUEST_LEN as i64 { u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) } else { 0 }
}

fn told() -> ! {
    let h = sys(SYS_STOP_HANDLE, 0, 0, 0, 0) as u64;
    let same = sys(SYS_STOP_HANDLE, 0, 0, 0, 0) as u64;
    let mut i = [item(h, POLL_READ)];
    let quiet = kind(h) == FILE_KIND_STOP as i64 && read(h, &mut [0; 7]) == EINVAL && write(h, b"x") == EBADF && poll(&mut i, 0) == 0;
    let near = start(&[b"hold"], [0, 1, 0]);
    let far = start(&[b"orphan"], [0, 2, 0]);
    let (Some(near), Some(far), true) = (near, far, quiet) else { exit(COULD_NOT) };
    if ended(far) != (WAIT_EXITED, 0) {
        exit(COULD_NOT)
    }
    close(2);
    write_all(1, b"r");
    if poll(&mut i, 20_000_000_000) != 1 {
        exit(COULD_NOT)
    }
    let one = request_of(h);
    write_all(1, &[b'0' + one as u8]);
    write_all(1, if ended(near) == (WAIT_KILLED, 0) { b"k" } else { b"!" });
    close(h); // the other handle keeps it told
    let two = request_of(same);
    write_all(1, &[b'0' + two as u8]);
    exit(two)
}

/// A child's part, if `part` is one of these.
pub fn part(part: &[u8]) {
    match part {
        b"flood" => {
            let (mut b, mut n) = ([0u8; 5000], 0);
            while n < FLOOD {
                let k = b.len().min(FLOOD - n);
                b[..k].iter_mut().enumerate().for_each(|(i, c)| *c = pattern(n + i));
                match write_all(1, &b[..k]) {
                    0 => n += k,
                    EPIPE => exit(BROKEN),
                    _ => exit(COULD_NOT),
                }
            }
            exit(0)
        }
        b"cat" => {
            let (mut b, mut n) = ([0u8; 100], 0);
            loop {
                match read(0, &mut b) {
                    0 => exit(n),
                    k if k > 0 && write_all(1, &b[..k as usize]) == 0 => n += k as u64,
                    _ => exit(COULD_NOT),
                }
            }
        }
        b"await" => {
            poll(&mut [item(0, POLL_READ)], NO_TIMEOUT);
            exit(COULD_NOT)
        }
        b"both" => {
            let a = sys(SYS_WRITE, 1, OUT.as_ptr() as u64, OUT.len() as u64, 0);
            exit((a != OUT.len() as i64 || write_all(2, ERR) != 0) as u64)
        }
        b"late" => {
            nap(200);
            let n = write(1, b"x");
            nap(200);
            exit((n != 1) as u64)
        }
        b"answer" => {
            let (mut b, mut n) = ([0u8; 16], 0);
            write_all(1, b"say: ");
            while n < 6 {
                match read(0, &mut b[n..]) {
                    k if k > 0 => n += k as usize,
                    _ => exit(COULD_NOT),
                }
            }
            exit(-write_all(1, &b[..n]) as u64)
        }
        b"pass" => {
            let Some(pid) = start(&[arg(2)], [0, 1, 2]) else { exit(COULD_NOT) };
            exit(ended(pid).1)
        }
        b"extra" => {
            let null = FILE_KIND_NULL as i64;
            let only = [kind(0), kind(1), kind(2)] == [null; 3] && (3..1024).all(|h| h == 7 || h == 40 || h == 41 || kind(h) == EBADF);
            let mut b = [0u8; 64];
            loop {
                match read(7, &mut b) {
                    0 => exit(!only as u64),
                    k if k > 0 && write_all(40, &b[..k as usize]) == 0 => {}
                    _ => exit(COULD_NOT),
                }
            }
        }
        b"hold" => {
            write_all(1, b"h");
            loop {
                nap(1000);
            }
        }
        b"orphan" => exit(start(&[b"hold"], [0, 1, 0]).map_or(COULD_NOT, |_| 0)),
        b"told" => told(),
        b"untold" => {
            let ok = close(sys(SYS_STOP_HANDLE, 0, 0, 0, 0) as u64) == 0 && start(&[b"hold"], [0, 1, 0]).is_some();
            write_all(1, if ok { b"r" } else { b"!" });
            loop {
                nap(1000);
            }
        }
        b"once" => exit(40 + request_of(sys(SYS_STOP_HANDLE, 0, 0, 0, 0) as u64)),
        b"size" => {
            let size = || {
                let s = [sys(SYS_CONSOLE_SIZE, 1, 0, 0, 0), sys(SYS_CONSOLE_SIZE, 2, 0, 0, 0)];
                match (s, kind(1) as u32) {
                    ([ENOTTY, ENOTTY], FILE_KIND_PIPE) => PLAIN,
                    ([a, b], FILE_KIND_CONSOLE) if a == b && a >= 0 => a as u64,
                    _ => exit(COULD_NOT),
                }
            };
            if arg(2) == b"turn" {
                let old = if arg(3) == b"plain" { PLAIN } else { shows(132, 43) };
                for _ in 0..500 {
                    if size() != old {
                        exit(size())
                    }
                    nap(10);
                }
                exit(COULD_NOT)
            }
            exit(size())
        }
        b"see" => exit(see()),
        _ => {}
    }
}
