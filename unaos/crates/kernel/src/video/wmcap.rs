//! CHARTER: Kernel — kernel-by-ruling (R82's exception, 2026-12-15: one resident desktop program; the capability it holds is the kernel's)
//!
//! WMCAP (SHELLPLAT "Elessar", LEDGER SR10297, BP-security-19): the window-manager capability. One program holds it: the
//! image at [`PATH`] whose SHA-256 equals the pin compiled into THIS kernel (`UNAOS_DESKTOP_PIN`, written by arroyo from the
//! file it stages). The kernel starts it; ring 3 cannot (`SYS_SPAWN_PATH` of the path is -EACCES), and a copy elsewhere is an
//! ordinary program that holds nothing. The holder is a (slot, generation, session epoch): the record goes with the slot's
//! generation at `clear_handle_row`. `SYS_SHELL` answers the holder only; everyone else is -EACCES for every op, known or not,
//! BEFORE the op is read. The program runs as `desktop:<user>#<uid>`, never as the user.
//!
//! Kernel because: it decides who may act on the glass for the person. What the program DRAWS and DECIDES is not here.
use core::sync::atomic::{AtomicU32, Ordering::{AcqRel, Relaxed}};

/// The one path the kernel opens for the desktop program.
pub const PATH: &str = "/apps/ELESSAR.ELF";
/// Ring-3 spawns of [`PATH`] refused this boot (`tests elessar` and the aarch64 window-verb fixture read it: the errno alone
/// is the same for an absent file).
static SPAWN_REFUSED: AtomicU32 = AtomicU32::new(0);

// ELESSAR0's two numbers are allocated at una-abi's tail and are NOT in its uniqueness lists (that file is append-only for
// this landing), so the uniqueness is asserted here.
const _: () = {
    let mut i = 0;
    while i < una_abi::INPUT_EV_ALL.len() {
        assert!(una_abi::INPUT_EV_ALL[i] != una_abi::INPUT_EV_LAYER_PTR);
        i += 1;
    }
    let mut i = 0;
    while i < una_abi::BUS_VERB_ALL.len() {
        assert!(una_abi::BUS_VERB_ALL[i] != una_abi::BUS_VERB_SHELL_EVENT);
        i += 1;
    }
    // notice_core's own words to the pinned program, beside una-abi's.
    assert!(notice_core::wire::OP_RULES > una_abi::SHELL_OP_TONE && notice_core::wire::EV_CHOICE > una_abi::SHELL_EV_ALERT);
    assert!((notice_core::wire::MORE | notice_core::wire::POPUP) & 0xFF == 0 && una_abi::SHELL_BAND_OVERLAY < 0x100);
};

/// `SYS_SPAWN_PATH`'s question: is `path` the desktop image? ASCII case-insensitive (a FAT resolves names that way), with
/// or without the boot volume's own prefix. A yes is counted and said.
pub fn spawn_refused(path: &str) -> bool {
    const VOL: &str = "/volumes/UnaOS";
    let rel = match path.get(..VOL.len()) {
        Some(p) if p.eq_ignore_ascii_case(VOL) => &path[VOL.len()..],
        _ => path,
    };
    if !rel.eq_ignore_ascii_case(PATH) {
        return false;
    }
    SPAWN_REFUSED.fetch_add(1, AcqRel);
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    let _ = core::hint::black_box(live::PIN); // every desktop kernel carries its pin's row, which the build's gate reads there
    serial_println!("[spawn] refused path={} reason=desktop-image", path);
    true
}

/// How many ring-3 spawns of the desktop image were refused this boot.
pub fn spawns_refused() -> u32 {
    SPAWN_REFUSED.load(Relaxed)
}

/// `SYS_SHELL(op, a1, a2, a3)`: the holder check first, then the op. A kernel with no desktop has no holder.
pub fn sys_shell(op: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        let Some((owner, tenancy)) = crate::video::wmcap::arch::desk_caller() else { return una_abi::EACCES };
        if !is_holder(owner, tenancy) {
            return una_abi::EACCES;
        }
        return op_for_holder(op, a1, a2, a3);
    }
    #[allow(unreachable_code)]
    {
        let _ = (op, a1, a2, a3);
        una_abi::EACCES
    }
}

#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub use live::*;
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
mod live {
    use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::{AcqRel, Acquire, Relaxed, Release}};

    /// `"elessar <64 hex>"`, exported by arroyo beside the image it stages; `None` in a bare `cargo` build (= `unpinned`).
    pub(super) const PIN: Option<&str> = option_env!("UNAOS_DESKTOP_PIN");

    /// The holder's compositor owner key (`slot + 1` on x86, the ASID on aarch64); 0 = nobody. Written LAST at [`bind`].
    static OWNER: AtomicU64 = AtomicU64::new(0);
    static GEN: AtomicU64 = AtomicU64::new(0);
    static EPOCH: AtomicU64 = AtomicU64::new(0);
    /// `SHELL_OP_READY` was called by this holder.
    static READY: AtomicBool = AtomicBool::new(false);
    /// The holder's ONE wait word: every producer (its input ring's push, a verb-30 frame, op `WAKE`) adds one, then wakes
    /// the ring's futex key. An RMW, so any number of producers; the input ring keeps its single one.
    static WAKE: AtomicU32 = AtomicU32::new(0);
    /// The [`WAKE`] value the holder's last wait returned on.
    static SEEN: AtomicU32 = AtomicU32::new(0);

    /// The holder's owner key, if a program holds the capability.
    pub fn holder() -> Option<u64> {
        match OWNER.load(Acquire) {
            0 => None,
            o => Some(o),
        }
    }

    /// Is the program at (`owner`, `tenancy`) the holder, in the session it was started for?
    pub fn is_holder(owner: u64, tenancy: u64) -> bool {
        owner != 0 && OWNER.load(Acquire) == owner && GEN.load(Acquire) == tenancy && EPOCH.load(Acquire) == session_now()
    }

    /// The live session's epoch: Log Out moves it.
    fn session_now() -> u64 {
        #[cfg(feature = "login")]
        return crate::arch::syscall::session_epoch();
        #[cfg(not(feature = "login"))]
        0
    }

    pub fn ready() -> bool {
        READY.load(Acquire)
    }

    /// The desktop spawn's pre-run window: the record is whole before the task can run. `false` = somebody holds it.
    pub fn bind(owner: u64, tenancy: u64, epoch: u64) -> bool {
        if owner == 0 || OWNER.load(Acquire) != 0 {
            return false;
        }
        GEN.store(tenancy, Relaxed);
        EPOCH.store(epoch, Relaxed);
        READY.store(false, Relaxed);
        SEEN.store(WAKE.load(Relaxed).wrapping_sub(1), Relaxed); // its first wait returns at once
        OWNER.store(owner, Release);
        true
    }

    /// `clear_handle_row`, beside the generation bump: the dying slot's record goes. Never spawns, never prints.
    pub fn forget(owner: u64) {
        let _ = OWNER.compare_exchange(owner, 0, AcqRel, Relaxed);
    }

    /// Does `bytes` match the pin? `Err((why, digest))`: `unpinned` or `pin-mismatch`.
    pub fn judge(bytes: &[u8]) -> Result<[u8; 32], (&'static str, [u8; 32])> {
        judge_with(PIN, bytes)
    }

    /// [`judge`] against `pin` (a one-row pins table), for the fixture.
    pub fn judge_with(pin: Option<&str>, bytes: &[u8]) -> Result<[u8; 32], (&'static str, [u8; 32])> {
        let got = crypto_core::sha2::sha256(bytes);
        match pin.and_then(|t| crate::hash::pins::pin_for(t, "elessar")) {
            None => Err(("unpinned", got)),
            Some(want) if want == got => Ok(got),
            Some(_) => Err(("pin-mismatch", got)),
        }
    }

    /// One more reason for the holder to look: bump the word, then wake its waiter.
    pub fn wake() {
        WAKE.fetch_add(1, AcqRel);
        if let Some(o) = holder() {
            crate::video::wmcap::arch::desk_wake(o);
        }
    }

    /// `user_input_push`, after the ring's tail is published.
    pub fn pushed(owner: u64) {
        if OWNER.load(Relaxed) == owner {
            wake();
        }
    }

    /// `SYS_INPUT_WAIT`'s question for a caller whose ring is empty.
    pub enum Wait {
        /// Not the holder: park on the ring's tail word, as every program does.
        Other,
        /// Something happened since the last wait: go look.
        Look,
        /// Park on this word while it still reads this value (a bump in between is a mismatch, not a lost wake).
        Park(u64, u32),
    }
    pub fn wait_word(owner: u64) -> Wait {
        if OWNER.load(Acquire) != owner {
            return Wait::Other;
        }
        let now = WAKE.load(Acquire);
        if SEEN.swap(now, AcqRel) != now {
            return Wait::Look;
        }
        Wait::Park(core::ptr::addr_of!(WAKE) as u64, now)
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
    pub(super) fn op_for_holder(op: u64, a1: u64, a2: u64, a3: u64) -> i64 {
        use crate::video::wmcap::arch as sc;
        use crate::video::{postbox, wm::layers};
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
                let b = postbox::display().to_bytes();
                if a2 < b.len() as u64 { una_abi::EINVAL } else { out(a1, &b) }
            }
            una_abi::SHELL_OP_POST_LIST if a3 & wire::POST_ICON != 0 => {
                let (side, room) = ((a3 >> 32 & 0xFFFF) as usize, (a3 & 0xFFFF_FFFF) as usize);
                if side == 0 || side > ICON_MAX || room < side * side * 4 { una_abi::EINVAL } else { out(a2, &postbox::icon(a1 as u32, side)) }
            }
            una_abi::SHELL_OP_POST_LIST => out(a2, &postbox::list(a1 as u32, (a3 as usize).min(LIST_MAX))),
            una_abi::SHELL_OP_POST_READ => if postbox::mark(a1 as u32, a2) { 0 } else { una_abi::EINVAL },
            una_abi::SHELL_OP_POST_ACT if !layers::pressed_within(PRESENCE_MS) => {
                serial_println!("[elessar] refused op=post-act reason=no-press");
                una_abi::EACCES
            }
            una_abi::SHELL_OP_POST_ACT => if postbox::act(a1 as u32) { 0 } else { una_abi::EINVAL },
            una_abi::SHELL_OP_BADGE => {
                postbox::badge(a1.min(u32::MAX as u64) as u32, a2 != 0);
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
                postbox::tone();
                0
            }
            una_abi::SHELL_OP_READY => {
                READY_AT.store(crate::arch::ms().max(1), Relaxed);
                READY.store(true, Release);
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
    /// Frames the holder took from its mailbox: the ONLY thing that says it is alive.
    static TAKEN: AtomicU32 = AtomicU32::new(0);
    static SEQ: AtomicU32 = AtomicU32::new(0);
    static RESYNC: AtomicBool = AtomicBool::new(false);
    /// The slow half (the image's read and digest, the spawn, a kill) runs in one place at a time.
    static WORKING: AtomicBool = AtomicBool::new(false);
    static HUNG: AtomicBool = AtomicBool::new(false);

    /// `SYS_MRECV` handed `owner` a frame.
    pub fn taken(owner: u64) {
        if OWNER.load(Relaxed) == owner {
            TAKEN.fetch_add(1, AcqRel);
        }
    }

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
        crate::video::postbox::session_open(crate::fs::users::session_key());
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
            crate::video::postbox::session_end();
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
        crate::video::postbox::badge(0, false);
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
        crate::video::postbox::service();
        let now = crate::arch::ms();
        if now.saturating_sub(LAST.load(Relaxed)) < PASS_MS {
            return;
        }
        LAST.store(now, Relaxed);
        // Every road that closes a session ends the program; one that forgot to is caught here, by the epoch.
        let over = LIFE.try_lock().is_some_and(|l| l.open && l.epoch != session_now());
        if over && !WORKING.load(Acquire) {
            end("logout");
            crate::video::postbox::session_closed();
        }
        crate::video::postbox::display_service();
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
            if TASK_UP.load(Acquire) {
                START.post();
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
        let taken = TAKEN.load(Acquire);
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
    fn work() {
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
        let mt = crate::shell::vfs_mount_table();
        let st = mt.stat(super::PATH).map_err(|_| "absent")?;
        if st.size == 0 || st.kind == crate::fs::vfs::NodeKind::Dir {
            return Err("unreadable");
        }
        if st.size > crate::video::wmcap::arch::user_image_cap() as u64 {
            return Err("too-large");
        }
        let copy = crate::usermem::image_copy_charge(super::PATH, st.size).map_err(|(_, why)| why)?;
        let b = mt.read(super::PATH, 0, st.size as usize).map_err(|_| "unreadable")?;
        if b.len() as u64 == st.size { Ok((copy, b)) } else { Err("unreadable") }
    }

    /// Is there an `/apps` to look in?
    fn apps_bound() -> bool {
        crate::shell::vfs_mount_table().stat("/apps").is_ok()
    }

    /// `false` = nothing was started.
    fn start(n: u32, delay: u64) -> bool {
        let epoch = {
            let mut l = LIFE.lock();
            if holder().is_some() {
                l.held += 1;
                l.due = crate::arch::ms() + HELD_ASK_MS;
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
                l.born = crate::arch::ms();
                READY_AT.store(0, Relaxed);
                exited(&mut l, "no-memory", crate::arch::ms());
                return false;
            }
            Err("absent") if !apps_bound() && crate::arch::ms().saturating_sub(l.opened) < VOLUME_WAIT_MS => {
                if delay != VOLUME_ASK_MS {
                    serial_println!("[elessar] start waits reason=no-volume");
                }
                l.delay = VOLUME_ASK_MS;
                l.due = crate::arch::ms() + VOLUME_ASK_MS;
                return false;
            }
            Err(why) => {
                if !matches!(why, "unpinned" | "pin-mismatch") {
                    serial_println!("[elessar] start refused reason={} sha256=none", why);
                }
                let what = match why {
                    "absent" => "missing",
                    "unreadable" => "unreadable",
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
        let now = crate::arch::ms();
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
        l.taken = TAKEN.load(Acquire);
        match r {
            Ok((pid, owner)) => {
                l.pid = pid;
                l.owner = owner;
                drop(l);
                serial_println!("[elessar] start n={} delay_ms={} path={} sha256={}", n, delay, super::PATH, Hex(&digest));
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

    /// The Pi on metal: the read, the digest and the spawn leave the HID pump's pass for this task's.
    #[cfg(target_arch = "aarch64")]
    static START: crate::arch::sched::Semaphore = crate::arch::sched::Semaphore::new(0);
    #[cfg(target_arch = "aarch64")]
    static TASK_UP: AtomicBool = AtomicBool::new(false);
    #[cfg(target_arch = "aarch64")]
    pub fn start_task(_: usize) {
        START.init();
        TASK_UP.store(true, Release);
        while START.wait() {
            work();
        }
        TASK_UP.store(false, Release);
    }
}

/// S7 (BEZEL B405, MACPARITY row 26): the keys moved a level. The kernel owns the levels (the backlight register, the codec's
/// amp, the player) and reads the LIVE one here; which bezel it is and how long it stays is the program's
/// (`crates/user-elessar`). [`arm`] is atomics only (the key paths); [`service`] sends it on the desktop pass
/// (`brightkeys::service`), after the backlight's write.
/// Wire: `[bezel] level kind=<brightness|volume|mute|play|pause> level=<n>/16 src=<readback|amp|model|media> sent=<0|1>`.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod level {
    use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicU8, Ordering::{AcqRel, Acquire, Relaxed, Release}};
    use notice_core::wire::{Level, LEVELS};

    pub const K_NONE: u8 = 0;
    pub const K_BRIGHT: u8 = 1;
    pub const K_VOL: u8 = 2;
    pub const K_MUTE: u8 = 3;
    /// STRIACUT (SR10301): F8 reached the media program: the state it lands on.
    const K_PLAY: u8 = 4;
    const K_PAUSE: u8 = 5;
    /// A key's level still counts as shown this long after it was sent (the program's bezel stays that long).
    const LATELY_MS: u64 = 1500;

    static ARMED: AtomicU8 = AtomicU8::new(K_NONE);
    /// The last one sent: its kind, `Level`'s two bytes, and when.
    static SENT: AtomicU8 = AtomicU8::new(K_NONE);
    static SENT_LEVEL: AtomicU16 = AtomicU16::new(0);
    static SENT_AT: AtomicU64 = AtomicU64::new(0);

    pub fn arm(kind: u8) {
        ARMED.store(kind, Release);
    }
    /// The volume key's kind from the model it just wrote (mute wins).
    pub fn arm_volume(muted: bool) {
        arm(if muted { K_MUTE } else { K_VOL });
    }
    /// The media program's transport key (`mediakeys::service`).
    pub fn arm_transport(playing: bool) {
        arm(if playing { K_PLAY } else { K_PAUSE });
    }
    /// The kind owed to the program or just sent; `K_NONE` when neither.
    pub fn pending() -> u8 {
        match ARMED.load(Acquire) {
            K_NONE if crate::arch::ms() < SENT_AT.load(Relaxed) + LATELY_MS => SENT.load(Acquire),
            k => k,
        }
    }

    /// The brightness segment for a register value: the slider's own scale (`pos_for_raw`), over 16.
    pub fn bright_segments(raw: u32, max: u32) -> u8 {
        (crate::video::backlight::pos_for_raw(raw, max, LEVELS as usize) as u8).min(LEVELS)
    }

    /// The live level for `kind`: `(level, muted, src)`.
    fn live(kind: u8) -> (u8, bool, &'static str) {
        if kind == K_BRIGHT {
            let max = crate::video::backlight::panel_range();
            return (bright_segments(crate::video::backlight::cur_raw(), max), false, "readback");
        }
        let (lv, m) = crate::video::status::volume();
        #[cfg(all(target_arch = "x86_64", feature = "hda"))]
        if let Some((alv, am, gain, steps)) = crate::drivers::hda::vol_readback() {
            // The amp holds the model's gain: the model's level is the one shown (a coarse amp maps several levels to one
            // gain). Otherwise the amp's own level: it is the truth.
            let agrees = gain as u32 == lv.min(16) as u32 * steps as u32 / 16;
            return (if agrees || steps == 0 { lv } else { alv }, am, "amp");
        }
        (lv, m, "model")
    }

    pub fn service() {
        let k = ARMED.swap(K_NONE, AcqRel);
        let (name, v, lv, src) = match k {
            K_NONE => return,
            K_PLAY => ("play", Level::Play, 0, "media"),
            K_PAUSE => ("pause", Level::Pause, 0, "media"),
            _ => {
                let (lv, muted, src) = live(k);
                match k {
                    K_BRIGHT => ("brightness", Level::Brightness(lv), lv, src),
                    _ if muted => ("mute", Level::Muted, lv, src),
                    _ => ("volume", Level::Volume(lv), lv, src),
                }
            }
        };
        SENT.store(match v { Level::Muted => K_MUTE, Level::Volume(_) => K_VOL, _ => k }, Release);
        SENT_LEVEL.store(u16::from_le_bytes(v.to_bytes()), Relaxed);
        SENT_AT.store(crate::arch::ms().max(1), Relaxed);
        let sent = super::event(una_abi::SHELL_EV_LEVEL, &v.to_bytes());
        serial_println!("[bezel] level kind={} level={}/{} src={} sent={}", name, lv, LEVELS, src, sent as u8);
    }

    /// Register `tests bezel` once (called from `brightkeys::service`, the desktop pass; R80: never run at boot).
    pub fn ensure_registered() {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, AcqRel) {
            crate::tests::register("bezel", fixture);
        }
    }

    /// `tests bezel`: a brightness key, a volume key and the mute key through the REAL key paths, each sent at the LIVE level
    /// (register readback / amp readback); the key grid and the slider share one scale. Restores the register, the volume
    /// and the mute. (That one bezel is up and goes in its time is `tests elessar`'s.)
    fn fixture() {
        use crate::video::{backlight, brightkeys, keymap::Action, settings, status};
        let last = || Level::parse(&SENT_LEVEL.load(Relaxed).to_le_bytes());
        let (max, prev_raw, (l0, m0)) = (backlight::max_now(), backlight::cur_raw(), status::volume());
        let up = backlight::step_raw(prev_raw, max, true).is_some();
        brightkeys::key(if up { Action::BrightnessUp } else { Action::BrightnessDown });
        brightkeys::service();
        service();
        let rb = backlight::readback_now().unwrap_or(backlight::cur_raw());
        let b_ok = last() == Some(Level::Brightness(bright_segments(rb, max)));
        let slider = settings::slider_sync(rb);
        let _ = backlight::set_raw_via(prev_raw, "bezel-restore");
        let _ = settings::slider_sync(backlight::cur_raw());
        status::set_volume(l0.min(15), false);
        let _ = status::volkey_usage(0x45);
        service();
        let v_ok = last() == Some(Level::Volume(live(K_VOL).0)) && live(K_VOL).0 == status::volume().0;
        let _ = status::volkey_usage(0x43);
        service();
        let m_ok = last() == Some(Level::Muted) && live(K_MUTE).1 && status::volume().1;
        status::set_volume(l0, m0);
        let keys = (backlight::FLOOR..=backlight::STEPS).all(|l| {
            bright_segments(backlight::raw_for(l, max), max) == l
                && bright_segments(backlight::raw_for_pos(l as usize, LEVELS as usize, max), max) == l
        });
        let shared = keys && slider;
        let w = |b: bool| if b { "ok" } else { "bad" };
        serial_println!(
            ":: BEZEL: brightness={} volume={} mute={} scale={} -> {} :: keys={} slider_sync={}",
            w(b_ok), w(v_ok), w(m_ok), if shared { "shared" } else { "split" },
            if b_ok && v_ok && m_ok && shared { "PASS" } else { "FAIL" }, keys as u8, slider as u8
        );
    }
}

/// The arch half (the slot table, the program's memory, its input ring), or its absence: an aarch64 build without EL0 has
/// a desktop and no ring 3, so nobody holds the capability there and the program never starts.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware", feature = "aarch64_el0")))]
pub(super) use crate::arch::syscall as arch;
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware", not(feature = "aarch64_el0")))]
pub(super) mod arch {
    pub enum BgPoll { Running, Exited(i32), Faulted, Closed, Gone }
    pub fn desk_caller() -> Option<(u64, u64)> { None }
    pub fn desk_wake(_owner: u64) {}
    pub fn desk_event(_owner: u64, _body: &[u8]) -> i64 { una_abi::EBADF }
    pub fn desk_owed(_owner: u64) -> bool { false }
    pub fn desk_layer_open(_w: u64, _h: u64, _band: u64, _x: i32, _y: i32) -> i64 { una_abi::ENOSYS }
    pub fn desk_row(_win: u64) -> Result<crate::video::wm::WinId, i64> { Err(una_abi::EBADF) }
    pub fn desk_copy_in(_dst: &mut [u8], _from: u64) -> bool { false }
    pub fn desk_copy_out(_to: u64, _src: &[u8]) -> bool { false }
    pub fn spawn_desktop(_bytes: &[u8]) -> Result<(u64, u64), &'static str> { Err("no-ring3") }
    pub fn bg_poll(_pid: u64, _reap: bool) -> BgPoll { BgPoll::Gone }
    pub fn bg_kill(_pid: u64, _asid: u64) -> &'static str { "no-ring3" }
    pub fn user_image_cap() -> usize { 0 }
    pub fn user_input_push_owner(_owner: u64, _packed: u64) -> bool { false }
}
