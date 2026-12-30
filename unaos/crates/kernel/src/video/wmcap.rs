//! CHARTER: Kernel — kernel-by-ruling (R82's exception, 2026-12-15: one resident desktop program; the capability it holds is the kernel's)
//!
//! WMCAP (SHELLPLAT "Elessar", LEDGER SR10297, BP-security-19): the window-manager capability. One program holds it: the
//! image at [`PATH`] whose SHA-256 equals the pin compiled into THIS kernel (`UNAOS_DESKTOP_PIN`, written by arroyo from the
//! file it stages). The kernel starts it; ring 3 cannot (`SYS_SPAWN_PATH` of the path is -EACCES), and a copy elsewhere is an
//! ordinary program that holds nothing. The holder is a (slot, generation, session epoch): the record goes with the slot's
//! generation at `clear_handle_row`. `SYS_SHELL` answers the holder only; everyone else is -EACCES for every op, known or not,
//! BEFORE the op is read. The program runs as `desktop:<user>#<uid>`, never as the user.
//!
//! Kernel because: it decides who may act on the glass for the person. What the program DRAWS and DECIDES is not here;
//! its life (started, watched, ended), the answers to its ops and the levels' bezel are `deskprog.rs` and `bezel.rs`.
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
    let _ = core::hint::black_box(held::PIN); // every desktop kernel carries its pin's row, which the build's gate reads there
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
        return crate::callout::desk_op(op, a1, a2, a3);
    }
    #[allow(unreachable_code)]
    {
        let _ = (op, a1, a2, a3);
        una_abi::EACCES
    }
}

#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub use held::*;
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
mod held {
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
    pub fn session_now() -> u64 {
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

    /// `SHELL_OP_READY` from the holder.
    pub fn set_ready() {
        READY.store(true, Release);
    }

    /// Frames the holder took from its mailbox: the ONLY thing that says it is alive.
    static TAKEN: AtomicU32 = AtomicU32::new(0);
    /// `SYS_MRECV` handed `owner` a frame.
    pub fn taken(owner: u64) {
        if OWNER.load(Relaxed) == owner {
            TAKEN.fetch_add(1, AcqRel);
        }
    }
    pub fn takes() -> u32 {
        TAKEN.load(Acquire)
    }

    /// The Pi on metal: the slow half of the program's life (`callout::desk_work`) leaves the HID pump's pass for this task's.
    #[cfg(target_arch = "aarch64")]
    static START: crate::arch::sched::Semaphore = crate::arch::sched::Semaphore::new(0);
    #[cfg(target_arch = "aarch64")]
    static TASK_UP: AtomicBool = AtomicBool::new(false);
    #[cfg(target_arch = "aarch64")]
    pub fn start_task(_: usize) {
        START.init();
        TASK_UP.store(true, Release);
        while START.wait() {
            crate::callout::desk_work();
        }
        TASK_UP.store(false, Release);
    }
    /// Is the task there? Then it is woken.
    #[cfg(target_arch = "aarch64")]
    pub fn start_posted() -> bool {
        let up = TASK_UP.load(Acquire);
        if up {
            START.post();
        }
        up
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
    pub fn desk_row(_win: u64) -> Result<u32, i64> { Err(una_abi::EBADF) }
    pub fn desk_copy_in(_dst: &mut [u8], _from: u64) -> bool { false }
    pub fn desk_copy_out(_to: u64, _src: &[u8]) -> bool { false }
    pub fn spawn_desktop(_bytes: &[u8]) -> Result<(u64, u64), &'static str> { Err("no-ring3") }
    pub fn bg_poll(_pid: u64, _reap: bool) -> BgPoll { BgPoll::Gone }
    pub fn bg_kill(_pid: u64, _asid: u64) -> &'static str { "no-ring3" }
    pub fn user_image_cap() -> usize { 0 }
    pub fn user_input_push_owner(_owner: u64, _packed: u64) -> bool { false }
}
