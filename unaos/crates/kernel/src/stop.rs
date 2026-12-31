//! CHARTER: Kernel — kernel-by-ruling (R142: the syscall boundary; B474: Ctrl-C reaches the program; the calls SYS_STOP_HANDLE and SYS_STOP)
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STOP: a program is asked to stop, and with it all its descendants, by Ctrl-C in the kernel's shell or by the program
//! that started it (`SYS_STOP`). One that has a handle from `SYS_STOP_HANDLE` open is told; every other one is ended as
//! `SYS_KILL` ends it.
//!
//! [`FAMILY`] knows every running program's parent (`stop_core`). `waitpid.rs` tells it of each start and end. An [`ask`]
//! marks everybody in one step under its lock; then the `ender` task ends the marked ones. A child one of them still
//! starts is marked with it, so nobody gets away.

use alloc::sync::{Arc, Weak};

use stop_core::{Asked, Family, Next};
use una_abi::*;

use crate::childio::{self, Rows, ROWS};
use crate::handle::{self, Caller, Object, ObjectRef};
use crate::sync::Mutex;
use crate::waitpid::{self, Look, Tenant};

struct State {
    family: Family<ROWS>,
    /// Where the program in a row is told, while it has a handle for it.
    told: [Weak<Requests>; ROWS],
    /// The `ender` runs.
    ender: bool,
}
static FAMILY: Mutex<State> = Mutex::new(State { family: Family::new(), told: [const { Weak::new() }; ROWS], ender: false });

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    crate::arch::without_interrupts(|| f(&mut FAMILY.lock()))
}

/// `child` is about to run, started by the program `up`, or by the kernel.
pub fn starts(child: Tenant, up: Option<Tenant>) {
    with(|s| s.family.starts(child, up));
}

pub fn named(who: Tenant, pid: u64) {
    with(|s| s.family.named(who, pid));
}

/// `who`'s address space is being torn down. Interrupts may be masked.
pub fn gone(who: Tenant) {
    with(|s| {
        s.family.gone(who);
        s.told[who.0] = Weak::new(); // the handle itself may live on in another program
    });
}

/// Ask `who` and all its descendants to stop. `own`: if `who` is to be ended, the caller does that. `None`: it does not run.
pub fn ask(who: Tenant, own: bool) -> Option<Asked> {
    let mut wake = Rows::new();
    let (asked, start) = with(|s| {
        let State { family, told, ender } = s;
        let asked = family.ask(who, |row| told[row].upgrade().inspect(|r| r.one_more(&mut wake)).is_some());
        if own {
            family.take(who);
        }
        let start = asked.is_some_and(|a| a.ending > 0) && !*ender;
        *ender |= start;
        (asked, start)
    });
    childio::wake(&wake);
    if start {
        #[cfg(target_arch = "aarch64")]
        crate::arch::sched::spawn_stack("ender", ender, 0, crate::arch::sched::CPU_AUTO, crate::arch::sched::DEEP_STACK_SIZE);
        #[cfg(not(target_arch = "aarch64"))]
        crate::arch::sched::spawn("ender", ender, 0, crate::arch::sched::CPU_AUTO, crate::arch::sched::PRIO_NORMAL);
    }
    if let Some(a) = asked {
        serial_println!("[stop] row={} told={} ending={}", who.0, a.told, a.ending);
    }
    asked
}

/// Ends who is marked, until none is left.
fn ender(_: usize) {
    loop {
        let next = with(|s| {
            let n = s.family.next();
            s.ender = n != Next::Done;
            n
        });
        match next {
            Next::End(who, pid) => {
                let said = crate::arch::syscall::bg_kill(pid, who.0 as u64);
                if ["killed", "kill armed", "already killed"].iter().any(|s| said.starts_with(s)) {
                    continue;
                }
                with(|s| s.family.again(who)); // it ends by itself just now, or its start is not over
            }
            Next::Wait => {}
            Next::Done => return,
        }
        #[cfg(target_arch = "aarch64")]
        crate::arch::sched::sleep_ticks(1);
        #[cfg(not(target_arch = "aarch64"))]
        crate::arch::sched::sleep_ms(10);
    }
}

/// The requests a program was told of: what its handle reads. All handles of it are this one object.
struct Requests(Mutex<Count>);
struct Count {
    asked: u64,
    read: u64,
    watch: Rows,
}

impl Requests {
    fn with<R>(&self, f: impl FnOnce(&mut Count) -> R) -> R {
        crate::arch::without_interrupts(|| f(&mut self.0.lock()))
    }

    /// One more; who waits for it is added to `wake`.
    fn one_more(&self, wake: &mut Rows) {
        let who = self.with(|c| {
            c.asked += 1;
            c.watch.take()
        });
        who.iter().for_each(|row| wake.add(row));
    }
}

impl Object for Requests {
    fn kind(&self) -> u32 {
        FILE_KIND_STOP
    }

    fn read(&self, c: &Caller, len: usize, out: &mut dyn FnMut(&[u8]) -> Result<(), i64>) -> Result<usize, i64> {
        if len < STOP_REQUEST_LEN {
            return Err(EINVAL);
        }
        loop {
            let seen = childio::seen(c);
            let next = self.with(|n| {
                if n.read < n.asked {
                    return Some(n.read + 1);
                }
                n.watch.add(c.row);
                None
            });
            let Some(next) = next else {
                childio::sleep(c, seen, crate::futex::NEVER)?;
                continue;
            };
            out(&next.to_le_bytes())?; // a bad buffer loses none
            let mine = self.with(|n| {
                let first = n.read == next - 1;
                n.read = n.read.max(next);
                first
            });
            if mine {
                return Ok(STOP_REQUEST_LEN);
            } // else another reader was first
        }
    }

    fn write(&self, _: &Caller, _: &[u8]) -> Result<usize, i64> {
        Err(EBADF)
    }

    fn ready(&self, _: &Caller, want: u32) -> u32 {
        if self.with(|n| n.read < n.asked) { want & POLL_READ } else { 0 }
    }

    fn watch(&self, c: &Caller) {
        self.with(|n| n.watch.add(c.row));
    }
}

pub fn sys_stop_handle(c: &Caller, me: Tenant) -> Result<i64, i64> {
    let new = Arc::new(Requests(Mutex::new(Count { asked: 0, read: 0, watch: Rows::new() })));
    let mine = with(|s| {
        s.told[me.0].upgrade().unwrap_or_else(|| {
            s.told[me.0] = Arc::downgrade(&new);
            new.clone()
        })
    });
    handle::install(c.row, mine as ObjectRef).map(|h| h as i64)
}

pub fn sys_stop(me: Tenant, pid: u64) -> Result<i64, i64> {
    match waitpid::look(me, pid) {
        Look::NotMine => Err(ECHILD),
        Look::Ended(..) => Err(ESRCH),
        Look::Running => {
            let child = waitpid::child(me, pid).ok_or(ESRCH)?;
            ask(child, false).map(|_| 0).ok_or(ESRCH)
        }
    }
}
