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
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::{AcqRel, Acquire, Relaxed, Release, SeqCst}};

/// The shell task that runs a Linux program now, 0 = none: from before the program is loaded until its memory is back. While it is set the
/// program's keys are the program's or nobody's, however long its run is held up (SR10929): they never become a line of the shell.
static RUN: AtomicU64 = AtomicU64::new(0);
/// The run reads the keyboard. One that does not (a program inside `tests`) still ends by Ctrl-C.
static READS: AtomicBool = AtomicBool::new(false);
/// The run has looked for its keys: its program is started.
static LOOKED: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
/// The run's window is closed, or the person it was started for is gone (`SESSION`): what is typed now is not for it (SR10929).
static SHUT: AtomicBool = AtomicBool::new(false);
static SESSION: AtomicU64 = AtomicU64::new(0);
/// The run was asked for over the serial wire: no window is its own.
static WIRE: AtomicBool = AtomicBool::new(false);
const CAP: usize = 4096;
static IN: crate::sync::Mutex<VecDeque<u8>> = crate::sync::Mutex::new(VecDeque::new());
/// Keys programs were given since boot.
pub static TAKEN: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "witness")]
pub static HOLD_MS: AtomicU64 = AtomicU64::new(0); // the run is held up for so long, once

fn queue<R>(f: impl FnOnce(&mut VecDeque<u8>) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut IN.lock()))
}

/// A Linux program is run by the shell task.
pub fn open() -> bool {
    RUN.load(SeqCst) != 0
}

/// Its window is closed, and it is still ending.
#[cfg(feature = "witness")]
pub fn shut_now() -> bool {
    open() && SHUT.load(Acquire)
}

/// It is started and reads the keyboard.
pub fn looked() -> bool {
    open() && LOOKED.load(Acquire)
}

/// The shell's key route (`main.rs` `handle_key`: the shell window, or the bare console where there is no desktop), after every screen and prompt: `true` = the running program has the key.
pub fn offer(c: u8) -> bool {
    let took = take(c);
    #[cfg(feature = "wc")]
    if took {
        crate::video::lag::key_done(); // it draws nothing here: what the program answers is the program's (INPUTSTALL)
    }
    took
}

fn take(c: u8) -> bool {
    if !open() {
        return false;
    }
    let intr = c == 3 && (!READS.load(Acquire) || super::tty::now().intr(3));
    if intr && !(super::job::is_front() && READS.load(Acquire) && !SHUT.load(Acquire) && !WIRE.load(Acquire)) {
        return stop(); // a program that cleared ISIG reads Ctrl-C as a key; Command+. and closing the window end it all the same
    }
    if SESSION.load(Acquire) != crate::fs::pathauth::session_gen() as u64 {
        shut();
    }
    if !READS.load(Acquire) || SHUT.load(Acquire) || WIRE.load(Acquire) {
        return false; // the shell's own line: this window has no program that reads
    }
    if !STOP.load(Acquire) {
        queue(|q| {
            if intr {
                q.clear(); // a job is in front: the pump tells it, before anything typed ahead (SR11056)
            }
            if q.len() < CAP {
                q.push_back(c)
            }
        });
    } // else it is ending: the key is nobody's
    true
}

/// Ctrl-C and Command+. from any console: the run ends itself and gives its memory back, where ending the shell task would leave both. `false` = no run.
pub fn stop() -> bool {
    let on = open();
    if on {
        STOP.store(true, Release);
    }
    on
}

/// The run gets nothing more, not even what was typed before, and ends.
fn shut() {
    SHUT.store(true, Release);
    queue(|q| q.clear());
    stop();
}

/// The shell window was closed: the program that ran in it ends, as by Ctrl-C.
pub fn window_closed() {
    if !WIRE.load(Acquire) && open() {
        shut();
        serial_println!("[linuxabi] the shell window was closed: its program is ended");
    }
}

/// The keys of one interactive run; dropped, the shell has its keyboard back.
pub struct Keys {
    routed: bool,
    interactive: bool,
}

impl Keys {
    /// `None`: the shell task is being ended this moment, and must not start a program that would be left without its run.
    pub fn begin(interactive: bool) -> Option<Keys> {
        let routed = on_shell_task();
        if routed {
            queue(|q| {
                q.clear();
                q.reserve(CAP); // here, on the shell task: `offer` never allocates
            });
            STOP.store(false, Release);
            LOOKED.store(false, Release);
            SHUT.store(false, Release);
            SESSION.store(crate::fs::pathauth::session_gen() as u64, Release);
            READS.store(interactive, Release);
            WIRE.store(crate::fs::pathauth::wire_now(), Release);
            // The run is told first and the abort asked after; `shelltask::interrupt` does it the other way round, so one sees the other.
            RUN.store(crate::shelltask::job_tid(), SeqCst);
        }
        let keys = Keys { routed, interactive };
        if routed && crate::shelltask::aborting() { None } else { Some(keys) }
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
            LOOKED.store(true, Release);
            #[cfg(feature = "witness")]
            match HOLD_MS.swap(0, AcqRel) {
                0 => {}
                ms => crate::arch::sched::sleep_ms(ms),
            }
            return if SHUT.load(Acquire) { None } else { queue(|q| q.pop_front()) };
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
            queue(|q| q.clear());
            RUN.store(0, SeqCst);
        } else if self.interactive {
            // the bare console: what was typed for the program and not read is not the shell's next line
            for _ in 0..CAP {
                if self.look().is_none() {
                    break;
                }
            }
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
