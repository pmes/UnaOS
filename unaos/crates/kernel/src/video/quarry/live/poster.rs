// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Matrix — kernel-by-ruling R50 (Quick Look's film and sound card)
//!
//! STRIACUT (LEDGER SR10301) — a film's first picture and its facts, without opening the file in ring 0. The kernel's
//! poster (VIDEOPLAYER B434, `vplay.rs`) decoded a person's file in the kernel. Here Quick Look runs the media program
//! once, with no window: `argv = [stria-poster, poster, <file>, <w>x<h>]`. The program reads the file as the person, makes
//! the picture by the one poster rule (`thumb_core::poster::rule`), and writes one record to [`PATH`], which is no file: the
//! two path-write syscalls hand it to [`take_write`], and only the program started for it may write there.
//!
//! THE INDEX'S FACTS come the same way ([`facts`]: `argv = [stria-poster, facts, <file>]`, a record with no picture, its text
//! `facts` and then `<attribute>=<value>` a line): the kernel parses no media container. A person's Quick Look goes first: it
//! ends a facts run, which is asked for again.
//!
//! BOUNDS. One program at a time, ended after [`RUN_MS`] or when another file is asked for. The record is at most
//! [`HEAD`] + [`LINES_MAX`] bytes + the picture asked for. The program's image is read [`STEP`] bytes a pass (never the whole file
//! in one pass of the desktop) and kept for [`KEEP_MS`], so the arrows through a folder of films read it once.
//!
//! THE RECORD: `UNAP`, w u16, h u16, the text's length u32, 0 u32; the text (UTF-8, one fact a line); `w * h` pixels
//! `0xFFRRGGBB`. All little-endian; w = h = 0 = no picture. HAND-KEPT PAIR with user-stria's `poster.rs`.
//!
//! Wire, one a file: `[quarry] poster path=<p> picture=<w>x<h>|none lines=<n> ms=<n>`, or `… -> none reason=<why>` (a picture's; `attrcols` prints the facts').

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::arch::syscall as sc;
use crate::fs::appres::STRIA_PATH;
use crate::sync::Mutex;

/// Where the program writes the record.
pub const PATH: &str = "/dev/quicklook/poster";
const HEAD: usize = 16;
const LINES_MAX: usize = 1024;
/// How long a file must stay asked for before the program is started: the arrow held down starts none.
const SETTLE_MS: u64 = 250;
/// How long the program may take: a slow disk and a software decoder included.
const RUN_MS: u64 = 10_000;
const KEEP_MS: u64 = 30_000;
const STEP: usize = 1024 * 1024;

/// A file as it was when it was asked for: its path, size and mtime, and whose login asked (`prefs::session_gen`): what one
/// person may read is not shown to the next.
type Key = (String, u64, i64, u32);

/// What the program said of a file. Both empty: it could not say.
#[derive(Default)]
pub struct Poster {
    pub lines: Vec<String>,
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

/// What the program is asked for: a picture to fit `(w, h)`, or the index's facts (`None`).
type Want = Option<(usize, usize)>;

/// What [`facts`] answers.
pub enum Facts {
    /// Not yet: ask again on a later pass.
    Wait,
    Made(Vec<String>),
    /// The program ran and said nothing of the file.
    No(&'static str),
    /// The program could not be started: no other file would fare better now.
    NoProgram(&'static str),
}

struct Job {
    key: Key,
    want: Want,
    asked: u64,
    /// The running program: `(pid, slot, since)`.
    run: Option<(u64, u64, u64)>,
}

#[derive(Default)]
struct State {
    job: Option<Job>,
    done: Option<(Key, Poster)>,
    /// The last facts made, until they are taken.
    facts: Option<(Key, Facts)>,
    /// The program's image as far as it is read, its whole size, its charge, when it was last wanted.
    image: Vec<u8>,
    size: usize,
    held: Option<crate::usermem::Held>,
    used: u64,
}

/// The service pass's own (the desktop's one task).
static STATE: Mutex<Option<State>> = Mutex::new(None);
/// Who may write the record.
enum Writer {
    Nobody,
    /// The program is started, its slot not known yet.
    Starting,
    /// The program: its window-owner key, and its slot's generation, so the next tenant of the slot is another.
    Program(u64, u64),
}
/// The record coming in: who writes it, its limit, and the bytes so far. The program's syscall fills it; the pass takes it.
static INBOX: Mutex<(Writer, usize, Vec<u8>)> = Mutex::new((Writer::Nobody, 0, Vec::new()));
static BUSY: AtomicBool = AtomicBool::new(false);
static LANDED: AtomicU32 = AtomicU32::new(0);

/// How many files have been answered: a card that drew without its poster is drawn again when this moves.
pub fn landed() -> u32 {
    LANDED.load(Ordering::Acquire)
}

/// `f` over what is known of `key`, or `None`: not yet. `start`: ask for it, the picture to fit `w x h`.
pub fn with<R>(key: &(&str, u64, i64), w: usize, h: usize, start: bool, f: impl FnOnce(&Poster) -> R) -> Option<R> {
    let mut g = STATE.lock();
    let s = g.get_or_insert_with(State::default);
    if let Some((_, p)) = s.done.as_ref().filter(|d| same(&d.0, key)) {
        return Some(f(p));
    }
    if start && !s.job.as_ref().is_some_and(|j| j.want.is_some() && same(&j.key, key)) {
        end(s);
        ask(s, key, Some((w.min(u16::MAX as usize), h.min(u16::MAX as usize))));
    }
    None
}

/// The facts of `key` for the index. The program is started for it when nothing else is asked for: one file at a time, each
/// [`SETTLE_MS`] after it was asked, so a folder of films is a slow row of short runs.
pub fn facts(key: &(&str, u64, i64)) -> Facts {
    let mut g = STATE.lock();
    let s = g.get_or_insert_with(State::default);
    if let Some((_, r)) = s.facts.take_if(|f| same(&f.0, key)) {
        return r;
    }
    if s.job.is_none() {
        ask(s, key, None);
    }
    Facts::Wait
}

fn same(k: &Key, key: &(&str, u64, i64)) -> bool {
    k.0 == key.0 && k.1 == key.1 && k.2 == key.2 && k.3 == crate::prefs::session_gen()
}

fn ask(s: &mut State, key: &(&str, u64, i64), want: Want) {
    s.job = Some(Job { key: (String::from(key.0), key.1, key.2, crate::prefs::session_gen()), want, asked: crate::arch::ms(), run: None });
    BUSY.store(true, Ordering::Release);
}

/// Drop the job, its program with it: its row goes when it has ended, else a task of its own kills it. The kill may wait two
/// seconds for the program to leave a disk call, and this is the desktop's pass, under Quick Look's lock.
fn end(s: &mut State) {
    *INBOX.lock() = (Writer::Nobody, 0, Vec::new());
    if let Some((pid, slot, _)) = s.job.take().and_then(|j| j.run) {
        if matches!(sc::bg_poll(pid, true), sc::BgPoll::Running) {
            // one at a time: no program is started while this is held
            *DYING.lock() = Some((pid, slot));
            #[cfg(target_arch = "x86_64")]
            crate::arch::sched::spawn("poster-kill", kill_task, 0, crate::arch::sched::CPU_AUTO, crate::arch::sched::PRIO_NORMAL);
            #[cfg(target_arch = "aarch64")]
            let _ = crate::arch::sched::spawn("poster-kill", kill_task, 0, crate::arch::sched::CPU_AUTO);
        }
    }
}

/// The program being killed (pid, slot).
static DYING: Mutex<Option<(u64, u64)>> = Mutex::new(None);

fn kill_task(_: usize) {
    let Some((pid, slot)) = *DYING.lock() else { return };
    let _ = sc::bg_kill(pid, slot);
    let _ = sc::bg_poll(pid, true); // it may have ended by itself first: its row goes here
    *DYING.lock() = None;
}

/// Log Out: the next pass drops what was made with the person's rights, and the run in hand.
fn at_logout(s: crate::fs::pathauth::Logout) -> Option<&'static pathauth_core::Notice> {
    if matches!(s, crate::fs::pathauth::Logout::Over) {
        FORGET.store(true, Ordering::Release);
    }
    None
}
static FORGET: AtomicBool = AtomicBool::new(false);

/// Quarry's service pass. Two loads when nothing is asked for.
pub fn service() {
    if FORGET.swap(false, Ordering::AcqRel) {
        if let Some(s) = STATE.lock().as_mut() {
            end(s);
            (s.done, s.facts) = (None, None);
        }
        LANDED.fetch_add(1, Ordering::AcqRel); // a card still up is drawn again, without the picture
    }
    if !BUSY.load(Ordering::Acquire) {
        return;
    }
    let mut g = STATE.lock();
    let Some(s) = g.as_mut() else { return };
    let now = crate::arch::ms();
    let Some(j) = s.job.as_ref() else {
        if now.saturating_sub(s.used) >= KEEP_MS {
            (s.image, s.size, s.held) = (Vec::new(), 0, None);
            BUSY.store(false, Ordering::Release);
        }
        return;
    };
    s.used = now;
    let r = match j.run {
        None if now.saturating_sub(j.asked) < SETTLE_MS || DYING.lock().is_some() => return,
        None => match load(s) {
            Ok(false) => return,
            Ok(true) => match run(s, now) {
                Ok(()) => return,
                Err(e) => Err(e),
            },
            Err(e) => Err(e),
        },
        Some((pid, _, since)) => {
            let over = !matches!(sc::bg_poll(pid, false), sc::BgPoll::Running);
            match record() {
                Some(p) => Ok(p),
                None if over => Err("the-program-ended-without-one"),
                None if now.saturating_sub(since) >= RUN_MS => Err("too-slow"),
                None => return,
            }
        }
    };
    let Some(j) = s.job.as_ref() else { return };
    let (key, ms) = (j.key.clone(), now.saturating_sub(j.asked));
    if j.want.is_none() {
        let f = match r {
            Ok(p) => Facts::Made(p.lines),
            Err(e) if j.run.is_some() => Facts::No(e),
            Err(e) => Facts::NoProgram(e),
        };
        end(s);
        s.facts = Some((key, f));
        return;
    }
    let p = match r {
        Ok(p) => {
            let pic = if p.px.is_empty() { String::from("none") } else { alloc::format!("{}x{}", p.w, p.h) };
            serial_println!("[quarry] poster path={} picture={} lines={} ms={}", key.0, pic, p.lines.len(), ms);
            p
        }
        Err(e) => {
            serial_println!("[quarry] poster path={} ms={} -> none reason={}", key.0, ms, e);
            Poster::default()
        }
    };
    end(s);
    s.done = Some((key, p));
    LANDED.fetch_add(1, Ordering::AcqRel);
}

/// One step of the image's read. `Ok(true)`: it is whole.
fn load(s: &mut State) -> Result<bool, &'static str> {
    let mt = crate::fs::pathauth::Actor::kernel(); // the machine's own program image; the file itself is read by the program, as the person
    if s.size == 0 {
        if mt.is_foreign(STRIA_PATH) {
            return Err("the-program-is-not-on-the-system-volume");
        }
        let n = mt.stat(STRIA_PATH).map_err(|_| "no-program")?.size;
        if n == 0 || n > sc::user_image_cap() as u64 {
            return Err("the-program-does-not-fit");
        }
        s.held = Some(crate::usermem::image_copy_charge(STRIA_PATH, n).map_err(|_| "no-memory")?);
        s.image.try_reserve_exact(n as usize).map_err(|_| "no-memory")?;
        s.size = n as usize;
    }
    let want = (s.size - s.image.len()).min(STEP);
    if want > 0 {
        match mt.read(STRIA_PATH, s.image.len() as u64, want) {
            Ok(b) if !b.is_empty() => s.image.extend_from_slice(&b[..b.len().min(want)]),
            _ => {
                (s.image, s.size, s.held) = (Vec::new(), 0, None);
                return Err("the-program-could-not-be-read");
            }
        }
    }
    Ok(s.image.len() == s.size)
}

fn run(s: &mut State, now: u64) -> Result<(), &'static str> {
    let Some(j) = s.job.as_mut() else { return Ok(()) };
    let mut body = Vec::new();
    let max = HEAD + LINES_MAX + j.want.map_or(0, |(w, h)| w * h * 4);
    body.try_reserve_exact(max).map_err(|_| "no-memory")?;
    crate::fs::pathauth::on_logout(at_logout); // before anything of the person's is read
    *INBOX.lock() = (Writer::Starting, max, body);
    let size = j.want.map(|(w, h)| alloc::format!("{}x{}", w, h));
    let argv: &[&str] = match &size {
        Some(z) => &["stria-poster", "poster", &j.key.0, z],
        None => &["stria-poster", "facts", &j.key.0],
    };
    // not the program's own path: a run without a window is not the one instance a double-click raises
    match sc::spawn_program(STRIA_PATH, &s.image, argv) {
        Ok((pid, slot, _)) => {
            j.run = Some((pid, slot, now));
            let program = Writer::Program(sc::owner_of_launch(slot), sc::slot_gen(slot as usize));
            // it still runs, so the generation read is its own
            INBOX.lock().0 = if matches!(sc::bg_poll(pid, false), sc::BgPoll::Running) { program } else { Writer::Nobody };
            Ok(())
        }
        Err(_) => Err("spawn-refused"),
    }
}

/// `SYS_PATH_WRITE` as the arch copied it in, before the volume sees it: `Some` when it names [`PATH`]. `owner`: the caller's
/// window-owner key; `tenancy`: its slot's generation. The bytes are appended in order; -EACCES for any program but the one started, -EAGAIN while its owner
/// is being written down.
pub fn take_write(nr: u64, inb: &[u8], owner: u64, tenancy: u64) -> Option<i64> {
    let h = una_abi::PATH_IO_HDR_LEN;
    let plen = u16::from_le_bytes([*inb.first()?, *inb.get(1)?]) as usize;
    if nr != una_abi::SYS_PATH_WRITE || inb.get(h..h + plen)? != PATH.as_bytes() {
        return None;
    }
    let off = u64::from_le_bytes(inb.get(8..16)?.try_into().ok()?);
    let data = &inb[h + plen..];
    let mut g = INBOX.lock();
    let (writer, max, body) = &mut *g;
    match writer {
        Writer::Starting => return Some(una_abi::EAGAIN),
        Writer::Program(o, n) if (*o, *n) == (owner, tenancy) => {}
        _ => return Some(una_abi::EACCES),
    }
    if off != body.len() as u64 || body.len() + data.len() > *max {
        return Some(una_abi::EINVAL);
    }
    body.extend_from_slice(data); // the room was reserved whole
    Some(data.len() as i64)
}

/// The record, once it is whole.
fn record() -> Option<Poster> {
    let mut g = INBOX.lock();
    let b = &g.2;
    if b.len() < HEAD || b[..4] != *b"UNAP" {
        return None;
    }
    let (w, h) = (u16::from_le_bytes([b[4], b[5]]) as usize, u16::from_le_bytes([b[6], b[7]]) as usize);
    let n = u32::from_le_bytes([b[8], b[9], b[10], b[11]]) as usize;
    if n > LINES_MAX || b.len() != HEAD + n + w * h * 4 {
        return None;
    }
    let text = String::from_utf8_lossy(&b[HEAD..HEAD + n]);
    let lines = text.lines().filter(|l| !l.is_empty()).take(6).map(String::from).collect();
    let mut px = Vec::new();
    if px.try_reserve_exact(w * h).is_ok() {
        px.extend(b[HEAD + n..].chunks_exact(4).map(|c| 0xFF00_0000 | u32::from_le_bytes([c[0], c[1], c[2], 0])));
    }
    let (w, h) = if px.is_empty() { (0, 0) } else { (w, h) };
    *g = (Writer::Nobody, 0, Vec::new());
    Some(Poster { lines, w, h, px })
}
