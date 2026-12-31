//! CHARTER: Kernel. The keyboard of a Linux program (LEDGER SR10899): one owner of the keys, not two readers of one queue.
//!
//! The desktop's render task reads every key and asks in order: the focused window, the installer, the login and lock screen and the
//! dialogs over it (`users::screen_key`), a prompt in the shell (`users::prompt_key`). What is left belongs to the shell window, and while a
//! Linux program runs there [`offer`] gives it to the program. Before, the program's own pump read the shared queue beside the desktop and
//! asked nobody: a password typed on the locked screen could reach its stdin.
//!
//! Where the run holds the render task itself (no shell task: a build without a window, or the bare console) nobody else reads the queue,
//! and [`Keys::next`] reads it as before, but asks the same screen first.

use alloc::collections::VecDeque;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::{Acquire, Relaxed, Release}};

static OPEN: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
/// The run was asked for over the serial wire: no window is its own.
static WIRE: AtomicBool = AtomicBool::new(false);
/// When the run last looked. A run that was killed, or that hangs, must not keep the shell's keyboard: past [`STALE_MS`] it gets no key.
static SEEN_MS: AtomicU64 = AtomicU64::new(0);
const STALE_MS: u64 = 2000;
const CAP: usize = 4096;
static IN: crate::sync::Mutex<VecDeque<u8>> = crate::sync::Mutex::new(VecDeque::new());
/// Keys programs were given since boot.
pub static TAKEN: AtomicU64 = AtomicU64::new(0);
/// `tests lockkeys` only: the old road, the shared queue read beside the desktop.
#[cfg(feature = "witness")]
pub static RAW: AtomicBool = AtomicBool::new(false);

fn queue<R>(f: impl FnOnce(&mut VecDeque<u8>) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut IN.lock()))
}

/// A program is running and looks for its keys.
pub fn open() -> bool {
    OPEN.load(Acquire) && crate::arch::ms().saturating_sub(SEEN_MS.load(Acquire)) < STALE_MS
}

/// The shell's key route (`main.rs` `handle_key`: the shell window, or the bare console where there is no desktop), after every screen and prompt: `true` = the running program has the key.
pub fn offer(c: u8) -> bool {
    if !open() {
        return false;
    }
    if c == 3 {
        return stop();
    } else {
        queue(|q| if q.len() < CAP { q.push_back(c) });
    }
    true
}

/// Ctrl-C from the serial door: the run ends itself and gives its memory back, where ending the shell task would leave both. `false` = no run.
pub fn stop() -> bool {
    let on = open();
    if on {
        STOP.store(true, Release);
    }
    on
}

/// The shell window was closed: the program that ran in it ends, as by Ctrl-C.
pub fn window_closed() {
    if !WIRE.load(Acquire) && stop() {
        serial_println!("[linuxabi] the shell window was closed: its program is ended");
    }
}

/// The keys of one interactive run; dropped, the shell has its keyboard back.
pub struct Keys {
    routed: bool,
}

impl Keys {
    pub fn begin(interactive: bool) -> Keys {
        let routed = interactive && on_shell_task();
        if routed {
            queue(|q| q.clear());
            STOP.store(false, Release);
            WIRE.store(crate::fs::pathauth::wire_now(), Release);
            SEEN_MS.store(crate::arch::ms(), Release);
            OPEN.store(true, Release);
        }
        Keys { routed }
    }

    /// Ctrl-C was typed.
    pub fn stopped(&self) -> bool {
        self.routed && STOP.load(Acquire)
    }

    pub fn next(&self) -> Option<u8> {
        self.look().inspect(|_| {
            TAKEN.fetch_add(1, Relaxed);
        })
    }

    fn look(&self) -> Option<u8> {
        if self.routed {
            SEEN_MS.store(crate::arch::ms(), Release);
            #[cfg(feature = "witness")]
            if RAW.load(Relaxed) {
                return match crate::pal::pump_and_poll() {
                    Some(crate::pal::Event::Key(c)) => Some(c),
                    _ => None,
                };
            }
            return queue(|q| q.pop_front());
        }
        for _ in 0..64 {
            if let crate::pal::Event::Key(c) = crate::pal::pump_and_poll()? {
                #[cfg(feature = "login")]
                if crate::fs::users::screen_key(c) {
                    continue;
                }
                return Some(c);
            }
        }
        None
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        if self.routed {
            OPEN.store(false, Release);
            queue(|q| q.clear());
        }
    }
}

/// Is this the shell task? Then the render task runs beside it and reads the keys.
fn on_shell_task() -> bool {
    #[cfg(feature = "wc")]
    {
        let t = crate::shelltask::job_tid();
        return t != 0 && crate::arch::sched::current_id() == Some(t);
    }
    #[allow(unreachable_code)]
    false
}
