// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — shared-core (NATIVETHREADS: `tests nativethreads`, a program that is run and judged; no preference)
//! `tests nativethreads` — NATIVE.ELF (crates/user-native) run once per way a threaded program ends:
//! `:: NATIVETHREADS: parts=<bits>/<all> exit=<status> fault=<0|1> last=<status> back=<n>/4 queue=<n>/40 ms=<n> -> PASS|FAIL|NOT RUN ::`
//! `parts`: one bit per thread call that held to its contract, set by the program itself. `back`: how many of the four
//! runs gave their address space back, so that no thread is left in it, within 2 s of the program's end. `queue`: kernel
//! tasks that slept in one wait queue at the same time (it once held 32) and all woke, 0 if any did not.

use crate::arch::{sched, syscall};
use syscall::BgPoll;

const PATH: &str = "/apps/NATIVE.ELF";
const ALL: i32 = (1 << 11) - 1;

fn program() -> Result<alloc::vec::Vec<u8>, &'static str> {
    let mt = crate::shell::vfs_mount_table();
    let full = crate::shell::vfs_path(PATH);
    let st = mt.stat(&full).map_err(|_| "no-NATIVE.ELF")?;
    match mt.read(&full, 0, st.size as usize) {
        Ok(b) if b.len() as u64 == st.size => Ok(b),
        _ => Err("NATIVE.ELF-unreadable"),
    }
}

fn within(ms: u64, mut done: impl FnMut() -> bool) -> bool {
    let end = crate::arch::ms() + ms;
    loop {
        if done() {
            return true;
        }
        if crate::arch::ms() >= end {
            return false;
        }
        sched::yield_now();
    }
}

/// Run it with `how`: the way it ended (`None`: it did not in 20 s, and was killed) and whether its address
/// space was given back, which happens when its last thread is gone.
fn run(image: &[u8], how: &str) -> Result<(Option<BgPoll>, bool), &'static str> {
    let (pid, space, _) = syscall::spawn_user_image_bg_argv(image, &["native", how])?;
    let tenant = syscall::slot_gen(space as usize);
    let mut end = None;
    let ended = within(20_000, || match syscall::bg_poll(pid, true) {
        BgPoll::Running => false,
        e => {
            end = Some(e);
            true
        }
    });
    if !ended {
        serial_println!("[nativethreads] run={} still running after 20 s, kill={}", how, syscall::bg_kill(pid, space));
    }
    Ok((end, within(2_000, || syscall::slot_gen(space as usize) != tenant)))
}

const SLEEPERS: usize = 40;
static QUEUE: sched::Semaphore = sched::Semaphore::new(0);

fn sleeper(_: usize) {
    let _ = QUEUE.wait();
}

/// [`SLEEPERS`] tasks asleep in one queue, then woken one by one.
fn queue() -> usize {
    let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
    let tasks: alloc::vec::Vec<_> = (0..SLEEPERS)
        .map(|_| {
            #[cfg(target_arch = "x86_64")]
            let t = sched::spawn_joinable("queue-sleeper", sleeper, 0, cpu, sched::PRIO_NORMAL);
            #[cfg(target_arch = "aarch64")]
            let t = sched::spawn_joinable("queue-sleeper", sleeper, 0, cpu);
            t
        })
        .collect();
    let all = within(5_000, || QUEUE.sleepers() == SLEEPERS);
    for _ in &tasks {
        QUEUE.post();
    }
    for t in tasks {
        t.join();
    }
    if all && QUEUE.sleepers() == 0 { SLEEPERS } else { 0 }
}

pub fn selftest() {
    let image = match program() {
        Ok(b) => b,
        Err(why) => {
            serial_println!(":: NATIVETHREADS: -> NOT RUN reason={} ::", why);
            return;
        }
    };
    let t0 = crate::arch::ms();
    let mut ends = [None, None, None, None];
    let mut back = 0;
    for (i, how) in ["threads", "exit", "fault", "last"].into_iter().enumerate() {
        match run(&image, how) {
            Ok((end, gone)) => {
                ends[i] = end;
                back += gone as u32;
            }
            Err(why) => {
                serial_println!("[nativethreads] run={} refused={}", how, why);
                serial_println!(":: NATIVETHREADS: -> NOT RUN reason=launch-refused ::");
                return;
            }
        }
    }
    let queued = queue();
    let status = |e: &Option<BgPoll>| if let Some(BgPoll::Exited(s)) = e { *s } else { -1 };
    let (parts, exit, last) = (status(&ends[0]), status(&ends[1]), status(&ends[3]));
    let fault = matches!(ends[2], Some(BgPoll::Faulted));
    let pass = parts == ALL && exit == 77 && fault && last == 0 && back == 4 && queued == SLEEPERS;
    serial_println!(
        ":: NATIVETHREADS: parts={:#x}/{:#x} exit={} fault={} last={} back={}/4 queue={}/{} ms={} -> {} ::",
        parts, ALL, exit, fault as u8, last, back, queued, SLEEPERS, crate::arch::ms() - t0, if pass { "PASS" } else { "FAIL" }
    );
}
