//! CHARTER: Kernel — owed B1207 (app code: its home is the ring-3 desktop program; GATE-KERNELWALL is red for it)
//!
//! DESKPROG (SHELLPLAT "Elessar", LEDGER SR10297): what the kernel does for the program that holds the window-manager
//! capability (`wmcap.rs` decides who that is, and asks this file nothing). Two halves: a holder's `SYS_SHELL` op answered
//! ([`op_for_holder`], reached through `callout::desk_op` after the holder check), and the program's life: started when a
//! session opens, watched, started again, ended with the session. Desktop code still in the kernel (LEDGER SR10675).
use super::wmcap::{holder, judge, ready, session_now, set_ready, takes, wake, PATH};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::{AcqRel, Acquire, Relaxed, Release}};

const _: () = {
    // notice_core's own words to the pinned program, beside una-abi's.
    assert!(notice_core::wire::OP_RULES > una_abi::SHELL_OP_TONE && notice_core::wire::EV_CHOICE > una_abi::SHELL_EV_ALERT);
    assert!((notice_core::wire::MORE | notice_core::wire::POPUP) & 0xFF == 0 && una_abi::SHELL_BAND_OVERLAY < 0x100);
    assert!(notice_core::wire::MORE == super::wm::layers::MORE && notice_core::wire::POPUP == super::wm::layers::POPUP);
};

/// The turn of a loop that has no login pass: the program's look, then Settings' saves.
pub fn pass() {
    #[cfg(all(feature = "login", target_arch = "aarch64", not(feature = "baremetal")))]
    super::crystal::login::kb_inline_drain(); // SR10695: the Orin's loop has no render pulse and no worker core
    service();
    super::notifypane::service();
}

/// The test's own lock: `tests elessar` asks the refusals without veiling the glass.
#[cfg(feature = "witness")]
pub static TEST_LOCK: AtomicBool = AtomicBool::new(false);
/// The test's own ask, as the holder's.
#[cfg(feature = "witness")]
pub fn ask(op: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    op_for_holder(op, a1, a2, a3)
}

fn locked() -> bool {
    #[cfg(feature = "witness")]
    if TEST_LOCK.load(Acquire) {
        return true;
    }
    #[cfg(feature = "login")]
    return crate::video::lock::veiled();
    #[cfg(not(feature = "login"))]
    false
}

/// The person pressed on the program's glass within this: it may run a post's action (presence, not consent: R2.6).
const PRESENCE_MS: u64 = 2000;
/// `POST_LIST`'s most bytes per call, and its largest picture's side.
const LIST_MAX: usize = 32 * 1024;
const ICON_MAX: usize = 256;

/// `b` to the caller's `to`: its length.
fn out(to: u64, b: &[u8]) -> i64 {
    if crate::video::wmcap::arch::desk_copy_out(to, b) { b.len() as i64 } else { una_abi::EFAULT }
}

/// `LAYER_INPUT`. Its own frame: the two tables here are half a KiB that no other op's road carries down to the compositor.
#[inline(never)]
fn layer_input(owner: u64, win: u64, from: u64, n: u64) -> i64 {
    use crate::video::wmcap::arch as sc;
    use crate::video::wm::layers;
    let id = match sc::desk_row(win) {
        Ok(id) => id,
        Err(e) => return e,
    };
    if n > layers::RECTS as u64 {
        return una_abi::EINVAL;
    }
    let n = n as usize;
    let (mut raw, mut rects) = ([0u8; layers::RECTS * 16], [(0i32, 0i32, 0i32, 0i32); layers::RECTS]);
    if !sc::desk_copy_in(&mut raw[..n * 16], from) {
        return una_abi::EFAULT;
    }
    for (r, b) in rects[..n].iter_mut().zip(raw.chunks_exact(16)) {
        let at = |k: usize| i32::from_le_bytes([b[k], b[k + 1], b[k + 2], b[k + 3]]);
        *r = (at(0), at(4), at(8), at(12));
    }
    layers::pointer_stale();
    layers::set_input(id, owner, &rects[..n])
}

/// A holder's op.
pub fn op_for_holder(op: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    use crate::video::wmcap::arch as sc;
    use crate::video::{notify, wm::layers};
    use notice_core::wire;
    let word = match op {
        una_abi::SHELL_OP_LAYER_INPUT => "layer-input",
        una_abi::SHELL_OP_POST_READ => "post-read",
        una_abi::SHELL_OP_POST_ACT => "post-act",
        _ => "",
    };
    if !word.is_empty() && locked() {
        serial_println!("[elessar] refused op={} reason=locked", word);
        return una_abi::EACCES;
    }
    let owner = holder().unwrap_or(0);
    let xy = |v: u64| ((v >> 32) as i32, v as i32);
    match op {
        una_abi::SHELL_OP_LAYER_OPEN if a1 != una_abi::SHELL_BAND_OVERLAY => una_abi::EINVAL,
        una_abi::SHELL_OP_LAYER_OPEN => {
            layers::pointer_stale();
            sc::desk_layer_open(a2 >> 32, a2 & 0xFFFF_FFFF, a1, xy(a3).0, xy(a3).1)
        }
        una_abi::SHELL_OP_LAYER_SET => match sc::desk_row(a1) {
            Ok(id) => {
                layers::pointer_stale();
                layers::set(id, owner, a2, xy(a3).0, xy(a3).1)
            }
            Err(e) => e,
        },
        una_abi::SHELL_OP_LAYER_INPUT => layer_input(owner, a1, a2, a3),
        una_abi::SHELL_OP_DISPLAY_GET => {
            let b = notify::display().to_bytes();
            if a2 < b.len() as u64 { una_abi::EINVAL } else { out(a1, &b) }
        }
        una_abi::SHELL_OP_POST_LIST if a3 & wire::POST_ICON != 0 => {
            let (side, room) = ((a3 >> 32 & 0xFFFF) as usize, (a3 & 0xFFFF_FFFF) as usize);
            if side == 0 || side > ICON_MAX || room < side * side * 4 { una_abi::EINVAL } else { out(a2, &notify::icon(a1 as u32, side)) }
        }
        una_abi::SHELL_OP_POST_LIST => out(a2, &notify::list(a1 as u32, (a3 as usize).min(LIST_MAX))),
        una_abi::SHELL_OP_POST_READ => if notify::mark(a1 as u32, a2) { 0 } else { una_abi::EINVAL },
        una_abi::SHELL_OP_POST_ACT if !layers::pressed_within(PRESENCE_MS) => {
            serial_println!("[elessar] refused op=post-act reason=no-press");
            una_abi::EACCES
        }
        una_abi::SHELL_OP_POST_ACT => if notify::act(a1 as u32) { 0 } else { una_abi::EINVAL },
        una_abi::SHELL_OP_BADGE => {
            notify::badge(a1.min(u32::MAX as u64) as u32, a2 != 0);
            0
        }
        wire::OP_RULES => {
            if a2 > notice_core::rules::TABLE_MAX as u64 {
                return una_abi::EINVAL;
            }
            let mut b = alloc::vec![0u8; a2 as usize];
            if !sc::desk_copy_in(&mut b, a1) {
                return una_abi::EFAULT;
            }
            if crate::video::notifypane::report(&b) { 0 } else { una_abi::EINVAL }
        }
        una_abi::SHELL_OP_TONE => {
            notify::tone();
            0
        }
        una_abi::SHELL_OP_READY => {
            READY_AT.store(crate::arch::ms().max(1), Relaxed);
            set_ready();
            0
        }
        una_abi::SHELL_OP_WAKE => {
            wake();
            0
        }
        _ => una_abi::EINVAL,
    }
}

// ── the program's life: started when a session opens, watched, started again, ended with the session ──

/// Events the program has taken nothing of for this long: it hangs (BP-video-23's window).
const HANG_MS: u64 = 2000;
/// A program is watched from its READY on: before it, it reads its fonts, and a slow stick may take long. One that never
/// says READY is watched from here on.
const READY_BOUND_MS: u64 = 30_000;
/// Three exits inside this: no more starts this session.
const EXIT_WINDOW_MS: u64 = 60_000;
/// An exit sooner than this after READY is one of a row: each makes the next start wait longer, up to [`WAIT_MAX_MS`], and
/// this many end the starts of the session, however far apart they are.
const STEADY_MS: u64 = 300_000;
const WAIT_MAX_MS: u64 = 60_000;
const ROW_MAX: u32 = 10;
/// The last program's slot is asked again this often, this many times, before anything is read from the volume.
const HELD_ASK_MS: u64 = 500;
const HELD_ASKS: u32 = 20;
const PASS_MS: u64 = 50;
/// A session may open before the volume with `/apps` is bound (a slow stick): until then the image is not missing, and the
/// start asks again this often, this long.
const VOLUME_ASK_MS: u64 = 2000;
const VOLUME_WAIT_MS: u64 = 120_000;

struct Life {
    /// A session is open: the program should run.
    open: bool,
    /// When it opened, and which it is ([`session_now`]).
    opened: u64,
    epoch: u64,
    /// Starts this session.
    n: u32,
    /// The running program (0 = none).
    pid: u64,
    owner: u64,
    born: u64,
    /// The next start's time (0 = none owed) and the wait it was given.
    due: u64,
    delay: u64,
    /// The last three exits' times, oldest first; quick exits in a row.
    exits: [u64; 3],
    quick: u32,
    /// Asks in a row that found the last program's slot not cleared yet.
    held: u32,
    /// No more starts this session.
    stopped: bool,
    /// The hang watch: the last count of taken frames, and since when it has stood still with frames waiting.
    taken: u32,
    since: u64,
}
static LIFE: crate::sync::Mutex<Life> = crate::sync::Mutex::new(Life { open: false, opened: 0, epoch: 0, n: 0, pid: 0, owner: 0, born: 0, due: 0, delay: 0, exits: [0; 3], quick: 0, held: 0, stopped: false, taken: 0, since: 0 });
static READY_AT: AtomicU64 = AtomicU64::new(0);
static SEQ: AtomicU32 = AtomicU32::new(0);
static RESYNC: AtomicBool = AtomicBool::new(false);
/// The slow half (the image's read and digest, the spawn, a kill) runs in one place at a time.
static WORKING: AtomicBool = AtomicBool::new(false);
static HUNG: AtomicBool = AtomicBool::new(false);

/// One event to the program. `false` = nobody holds the capability, or its mailbox is full: then one RESYNC is owed and
/// it reads the state again (no event is the only copy of anything).
pub fn event(kind: u8, payload: &[u8]) -> bool {
    let Some(owner) = holder() else { return false };
    let body = notice_core::wire::event(kind, SEQ.fetch_add(1, Relaxed).wrapping_add(1), payload);
    if crate::video::wmcap::arch::desk_event(owner, &body) != 0 {
        RESYNC.store(true, Release);
        return false;
    }
    wake();
    true
}

/// A session's desktop was built: the program is owed. (A second session over the first ends the old program first.)
pub fn begin() {
    end("session");
    #[cfg(feature = "login")]
    crate::video::notify::session_open(crate::fs::users::session_key());
    let mut l = LIFE.lock();
    *l = Life { open: true, opened: crate::arch::ms(), epoch: session_now(), n: 0, pid: 0, owner: 0, born: 0, due: crate::arch::ms().max(1), delay: 0, exits: [0; 3], quick: 0, held: 0, stopped: false, taken: 0, since: 0 };
}

/// The session closes: no more starts, and the program ends before the session's sweep runs.
pub fn end(why: &str) {
    let (pid, owner, born) = {
        let mut l = LIFE.lock();
        l.open = false;
        l.due = 0;
        (core::mem::take(&mut l.pid), l.owner, l.born)
    };
    if pid != 0 {
        finish(pid, owner);
        said_exit(why, born);
    }
    if why == "logout" {
        crate::video::notify::session_end();
        crate::video::notifypane::session_end();
        SAY.lock().clear();
    }
}

/// Kill it and take its row. (The capability went with the slot, at `clear_handle_row`: a start before that is `held`.)
fn finish(pid: u64, owner: u64) {
    let _ = crate::video::wmcap::arch::bg_kill(pid, owner);
    let _ = crate::video::wmcap::arch::bg_poll(pid, true);
}

fn said_exit(why: &str, born: u64) {
    crate::video::notify::badge(0, false);
    crate::video::notifypane::gone();
    serial_println!("[elessar] exit cause={} uptime_ms={}", why, crate::arch::ms().saturating_sub(born));
    #[cfg(feature = "witness")]
    if why == "logout" {
        LOGOUT_EPOCH.store(session_now(), Release);
    }
}

/// `tests elessar-login`: the live session's epoch, and the one Log Out last ended the program in. The users' sweep ends
/// it too, later: only the epoch says which did.
#[cfg(feature = "witness")]
static LOGOUT_EPOCH: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "witness")]
pub fn epochs() -> (u64, u64) {
    (session_now(), LOGOUT_EPOCH.load(Acquire))
}

/// Is a session open here that is still the live one? (A desktop can be left standing by a session that closed under it.)
pub fn session_open() -> bool {
    let l = LIFE.lock();
    l.open && l.epoch == session_now()
}

/// Is the program running, how many starts did this session take, and how many hangs were ended this boot? (fixtures)
pub fn life() -> (bool, u32, u32) {
    let l = LIFE.lock();
    (l.pid != 0, l.n, HANGS.load(Acquire))
}
static HANGS: AtomicU32 = AtomicU32::new(0);

/// The device pass's look at the program (x86 `login::notice_service`, the Pi's `usb_pump`, QEMU raspi4b's poll-nap, the
/// Orin's pump): cheap, at most every [`PASS_MS`]. A start or a kill it finds due is [`work`], here or (the Pi on metal)
/// in the desk-start task.
pub fn service() {
    static LAST: AtomicU64 = AtomicU64::new(0);
    crate::video::notify::service();
    let now = crate::arch::ms();
    if now.saturating_sub(LAST.load(Relaxed)) < PASS_MS {
        return;
    }
    LAST.store(now, Relaxed);
    // Every road that closes a session ends the program; one that forgot to is caught here, by the epoch.
    let over = LIFE.try_lock().is_some_and(|l| l.open && l.epoch != session_now());
    if over && !WORKING.load(Acquire) {
        end("logout");
        crate::video::notify::session_closed();
    }
    crate::video::notify::display_service();
    say_service();
    if RESYNC.swap(false, AcqRel) {
        let _ = event(una_abi::SHELL_EV_RESYNC, &[]);
    }
    #[cfg(all(target_arch = "aarch64", feature = "witness"))]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, AcqRel) {
            // The Pi's main loop: the shell that registers fixtures elsewhere is never asked there.
            crate::tests::register("postbox", crate::video::elessarapp::postbox_selftest);
            crate::tests::register("layers", crate::video::wm::layers::selftest);
            #[cfg(feature = "login")]
            crate::tests::register("elessar", crate::video::elessarapp::elessar_selftest);
        }
    }
    if look(now) {
        #[cfg(target_arch = "aarch64")]
        if super::wmcap::start_posted() {
            return;
        }
        work();
    }
}

/// Is there slow work? The exit of a program that ended by itself is noted here.
fn look(now: u64) -> bool {
    use crate::video::wmcap::arch::BgPoll;
    if WORKING.load(Acquire) {
        return false;
    }
    let mut l = LIFE.lock();
    if l.pid == 0 {
        return l.open && !l.stopped && l.due != 0 && now >= l.due;
    }
    let ended = match crate::video::wmcap::arch::bg_poll(l.pid, true) {
        BgPoll::Running => None,
        BgPoll::Exited(s) => Some(alloc::format!("exit:{}", s)),
        BgPoll::Faulted => Some("fault".into()),
        BgPoll::Closed => Some("closed".into()),
        BgPoll::Gone => Some("gone".into()),
    };
    if let Some(why) = ended {
        exited(&mut l, &why, now);
        return false;
    }
    let taken = takes();
    let watched = ready() || now >= l.born + READY_BOUND_MS;
    if !watched || taken != l.taken || !crate::video::wmcap::arch::desk_owed(l.owner) {
        l.taken = taken;
        l.since = now;
    }
    let hung = now.saturating_sub(l.since) > HANG_MS;
    HUNG.store(hung, Release);
    hung
}

/// Count an exit and decide the next start.
fn exited(l: &mut Life, why: &str, now: u64) {
    said_exit(why, l.born);
    l.pid = 0;
    let lived = match READY_AT.load(Relaxed) {
        0 => 0,
        at => now.saturating_sub(at),
    };
    l.quick = if lived >= STEADY_MS { 0 } else { l.quick + 1 };
    l.exits = [l.exits[1], l.exits[2], now.max(1)];
    l.delay = if l.quick <= 1 { 0 } else { (500u64 << (l.quick - 2).min(7)).min(WAIT_MAX_MS) };
    l.due = now.max(1) + l.delay;
    if l.exits[0] != 0 && now - l.exits[0] <= EXIT_WINDOW_MS {
        stop(l, "three-exits", PAUSED.0, PAUSED.1);
    } else if l.quick >= ROW_MAX {
        stop(l, "exits-in-a-row", PAUSED.0, PAUSED.1);
    }
}

const PAUSED: (&str, &str) = ("Notifications are paused", "They are kept and will show when the desktop program runs again. It is tried again the next time you log in.");

/// No more starts this session, said once: the wire and the kernel's own alert (no focus taken).
fn stop(l: &mut Life, why: &str, title: &'static str, line: &str) {
    l.stopped = true;
    l.due = 0;
    serial_println!("[elessar] stopped why={} title={} line={}", why, title, line);
    alert(title, line);
}

/// Alerts the dialog had no room for yet; [`service`] asks again.
static SAY: crate::sync::Mutex<alloc::vec::Vec<(&'static str, alloc::string::String)>> = crate::sync::Mutex::new(alloc::vec::Vec::new());

/// The kernel's own word on the glass, where the desktop program cannot say it: one alert with an OK (no focus taken).
pub fn alert(title: &'static str, line: &str) {
    let mut text = alloc::string::String::new();
    let mut col = 0;
    for w in line.split(' ') {
        if col != 0 && col + 1 + w.len() > 50 {
            text.push('\n');
            col = 0;
        } else if col != 0 {
            text.push(' ');
            col += 1;
        }
        text.push_str(w);
        col += w.len();
    }
    SAY.lock().push((title, text));
}
fn say_service() {
    use crate::video::dialog as d;
    let Some(mut g) = SAY.try_lock().filter(|g| !g.is_empty()) else { return };
    let up = d::post(d::Dlg::new(d::Icon::Caution, g[0].0.as_bytes(), g[0].0.as_bytes(), g[0].1.as_bytes(), &[b"OK"]));
    if up {
        serial_println!("[elessar] alert title={}", g[0].0);
        g.remove(0);
    }
}

/// The slow half: end a program that hangs, start one that is due.
pub fn work() {
    if WORKING.swap(true, AcqRel) {
        return;
    }
    let t0 = crate::arch::ms();
    if HUNG.swap(false, AcqRel) {
        let (pid, owner) = { let l = LIFE.lock(); (l.pid, l.owner) };
        if pid != 0 {
            finish(pid, owner);
            HANGS.fetch_add(1, AcqRel);
            let mut l = LIFE.lock();
            if l.pid == pid {
                exited(&mut l, "hang", crate::arch::ms());
            }
        }
    }
    let go = {
        let l = LIFE.lock();
        (l.open && !l.stopped && l.pid == 0 && l.due != 0 && crate::arch::ms() >= l.due).then_some((l.n + 1, l.delay))
    };
    if let Some((n, delay)) = go {
        if start(n, delay) && n > 1 {
            serial_println!("[wmcap] restart ms={}", crate::arch::ms().saturating_sub(t0));
        }
    }
    WORKING.store(false, Release);
}

struct Hex<'a>(&'a [u8]);
impl core::fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{:02x}", b))
    }
}

/// The whole image, charged to the launcher while it is held; the word for what went wrong.
pub fn image() -> Result<(crate::usermem::Held, alloc::vec::Vec<u8>), &'static str> {
    use crate::fs::{fat, vfs};
    // SR10999: a volume at work is not a bad file, and is asked again.
    let word = |e, or| if vfs::is_busy(&e) { "busy" } else { or };
    let mt = crate::shell::vfs_mount_table();
    let st = mt.stat(PATH).map_err(|e| word(e, "absent"))?;
    if st.size == 0 || st.kind == vfs::NodeKind::Dir {
        return Err("unreadable");
    }
    if st.size > crate::video::wmcap::arch::user_image_cap() as u64 {
        return Err("too-large");
    }
    let copy = crate::usermem::image_copy_charge(PATH, st.size).map_err(|(_, why)| why)?;
    // PIXELSIZE (SR10624): no room to read it now is not a bad file: it is tried again.
    let b = mt.read(PATH, 0, st.size as usize).map_err(|e| if e == vfs::VfsError::Backend(fat::fat_reason(fat::FatError::NoMemory)) { "memory" } else { word(e, "unreadable") })?;
    if b.len() as u64 == st.size { Ok((copy, b)) } else { Err("unreadable") }
}

/// Is there an `/apps` to look in?
fn apps_bound() -> bool {
    crate::shell::vfs_mount_table().stat("/apps").is_ok()
}

/// `false` = nothing was started.
fn start(n: u32, delay: u64) -> bool {
    use crate::arch::ms;
    let epoch = {
        let mut l = LIFE.lock();
        if holder().is_some() {
            l.held += 1;
            l.due = ms() + HELD_ASK_MS;
            if l.held == 1 {
                serial_println!("[elessar] start waits reason=held");
            } else if l.held > HELD_ASKS {
                stop(&mut l, "held", PAUSED.0, PAUSED.1);
            }
            return false;
        }
        l.held = 0;
        l.epoch
    };
    // The file is judged again at every session open: a repaired image starts, the same bad one is refused again.
    let got = image().and_then(|(c, b)| judge(&b).map(|d| (c, b, d)).map_err(|(why, d)| {
        serial_println!("[elessar] start refused reason={} sha256={}", why, Hex(&d));
        why
    }));
    let mut l = LIFE.lock();
    if !l.open || l.epoch != epoch {
        return false; // the session it was read for has closed; the next one's start is its own
    }
    l.due = 0;
    let (_copy, bytes, digest) = match got {
        Ok(g) => g,
        Err("memory") => {
            // an exit toward the three: memory may be back at the next try
            l.born = ms();
            READY_AT.store(0, Relaxed);
            exited(&mut l, "no-memory", ms());
            return false;
        }
        Err(why) if (why == "busy" || why == "absent" && !apps_bound()) && ms() < l.opened + VOLUME_WAIT_MS => {
            if delay != VOLUME_ASK_MS {
                serial_println!("[elessar] start waits reason={}", why);
            }
            l.delay = VOLUME_ASK_MS;
            l.due = ms() + l.delay;
            return false;
        }
        Err(why) => {
            if !matches!(why, "unpinned" | "pin-mismatch") {
                serial_println!("[elessar] start refused reason={} sha256=none", why);
            }
            let what = match why {
                "absent" => "missing",
                "unreadable" | "busy" => "unreadable",
                _ => "not the one this system was built with",
            };
            let line = alloc::format!("The desktop program is {}. They are kept and will show when it runs again, after the system is repaired.", what);
            stop(&mut l, why, "Notifications are off", &line);
            return false;
        }
    };
    drop(l);
    READY_AT.store(0, Relaxed);
    let r = crate::video::wmcap::arch::spawn_desktop(&bytes);
    let now = ms();
    let mut l = LIFE.lock();
    if !l.open || l.epoch != epoch || epoch != session_now() {
        // Log Out crossed the start: the program is ended, and nothing of it is the next session's.
        drop(l);
        if let Ok((pid, owner)) = r {
            finish(pid, owner);
            said_exit("logout", now);
        }
        return false;
    }
    l.n = n;
    l.born = now;
    l.since = now;
    l.taken = takes();
    match r {
        Ok((pid, owner)) => {
            l.pid = pid;
            l.owner = owner;
            drop(l);
            serial_println!("[elessar] start n={} delay_ms={} path={} sha256={}", n, delay, PATH, Hex(&digest));
            let _ = event(una_abi::SHELL_EV_SESSION, &[1, (n > 1) as u8]);
            true
        }
        Err(why) => {
            serial_println!("[elessar] start n={} loader={}", n, why);
            exited(&mut l, "loader", now);
            false
        }
    }
}
