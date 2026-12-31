// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — shared-core (NATIVETHREADS, NATIVEMEMORY: programs that are run and judged; no preference)
//! `tests nativethreads` — NATIVE.ELF (crates/user-native) run once per way a threaded program ends:
//! `:: NATIVETHREADS: parts=<bits>/<all> exit=<status> fault=<0|1> last=<status> crowd=<n>/200 more=<n> guards=<n>/<n> asid=<1|0|-> back=<n>/<n> queue=<n>/40 ms=<n> -> PASS|FAIL|NOT RUN ::`
//! `parts`: one bit per thread call that held to its contract, set by the program itself. `back`: how many of the
//! runs gave their address space back, so that no thread is left in it, within 2 s of the program's end. `queue`: kernel
//! tasks that slept in one wait queue at the same time (it once held 32) and all woke, 0 if any did not. `crowd`: threads of one
//! program alive at once and joined; on aarch64 `more` is the most kernel stacks beyond the static ones, and `guards` how many
//! of their guard pages were absent from the map each time they were looked at. `asid` (aarch64): while a death is asked for
//! under the id of a program that has ended and the ASID the next one has, the next one runs to its own end.
//!
//! `tests nativememory` — MEMORY.ELF (crates/user-nativemem), large enough to be loaded as maps of its file:
//! `:: NATIVEMEMORY: parts=<bits>/<all> write=<0|1> reserved=<0|1> deep=<0|1> file=<bytes> back=<n>/4 lost=<KiB> ms=<n> -> … ::`
//! `write`, `reserved`, `deep`: the fault that had to end the program did. `lost`: memory that did not come back within 5 s of
//! the four ends; up to [`SLACK`] is other work of the system.

use crate::arch::{sched, syscall};
use syscall::BgPoll;

const PATH: &str = "/apps/NATIVE.ELF";
const ALL: i32 = (1 << 12) - 1;
/// The part that needs a tick: a sleep lasts as long as it was asked to.
const SLEEPS: i32 = 1 << 9;
/// Does this machine have one? QEMU's raspi4b has none, and a sleep is over at once there.
fn tick() -> bool {
    #[cfg(target_arch = "aarch64")]
    return crate::arch::timer::is_live();
    #[cfg(not(target_arch = "aarch64"))]
    true
}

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

/// Run it with `how`: the way it ended (`None`: it did not in 180 s, and was killed; QEMU's raspi4b takes up to 62 s) and whether its address
/// space was given back, which happens when its last thread is gone.
fn run<'a>(image: impl Into<crate::bigimage::Image<'a>>, how: &str, mut look: impl FnMut()) -> Result<(Option<BgPoll>, bool), &'static str> {
    let (pid, space, _) = syscall::spawn_user_image_bg_argv(image, &["native", how])?;
    let tenant = syscall::slot_gen(space as usize);
    let mut end = None;
    let ended = within(180_000, || match syscall::bg_poll(pid, true) {
        BgPoll::Running => {
            look();
            false
        }
        e => {
            end = Some(e);
            true
        }
    });
    if !ended {
        serial_println!("[nativethreads] run={} still running after 180 s, kill={}", how, syscall::bg_kill(pid, space));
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

const CROWD: i32 = 200;
/// The most kernel stacks there were beyond the static ones.
fn more() -> u64 {
    #[cfg(target_arch = "aarch64")]
    return crate::arch::kstackmore::tally().1;
    #[cfg(not(target_arch = "aarch64"))]
    0
}
/// Guard pages of those stacks: `(looked at, absent from the map)`.
fn guard_pages() -> (usize, usize) {
    #[cfg(target_arch = "aarch64")]
    return crate::arch::kstackmore::audit();
    #[cfg(not(target_arch = "aarch64"))]
    (0, 0)
}
/// 201 threads do not fit the 128 static stacks: some had to be of the others, and those were looked at.
fn stacks_ok(more: u64, looked: usize) -> bool {
    !cfg!(target_arch = "aarch64") || (more >= CROWD as u64 + 1 - 128 && looked as u64 >= more)
}
/// `(cores that call 94 tells a program, cores that dispatch)`.
fn cpus() -> (usize, usize) {
    (sched::program_cores(), sched::online_cpu_count())
}
/// `None`: x86_64 has no such number.
#[cfg(not(target_arch = "aarch64"))]
fn asid(_: &[u8]) -> Option<bool> {
    None
}
/// Ask for the death of a program that has ended, with the ASID of the one that runs now: that one must not be hit.
#[cfg(target_arch = "aarch64")]
fn asid(image: &[u8]) -> Option<bool> {
    let go = || syscall::spawn_user_image_bg_argv(image, &["native", "last"]);
    let ended = |pid| {
        let mut end = None;
        within(5_000, || match syscall::bg_poll(pid, true) {
            BgPoll::Running => false,
            e => {
                end = Some(e);
                true
            }
        });
        matches!(end, Some(BgPoll::Exited(0)))
    };
    let Ok((old, _, _)) = go() else { return Some(false) };
    if !ended(old) {
        return Some(false);
    }
    let Ok((new, space, _)) = go() else { return Some(false) };
    let ticket = sched::kill(old, space);
    let lived = ended(new);
    let armed = ticket.is_some();
    if let Some(t) = ticket {
        sched::kill_retract(t);
    }
    Some(lived && armed)
}

const SLACK: u64 = 4 << 20;
fn pool_free() -> u64 {
    crate::frames::free_bytes() + crate::allocator::heap_free() as u64
}

pub fn memory() {
    const BIG: &str = "/apps/MEMORY.ELF";
    const PARTS: i32 = (1 << 11) - 1;
    let full = crate::shell::vfs_path(BIG);
    let image = match crate::bigimage::open(&full, "root") {
        Ok(Some(l)) => l,
        r => {
            serial_println!(":: NATIVEMEMORY: -> NOT RUN reason={} ::", if r.is_err() { "no-MEMORY.ELF" } else { "not-a-large-program" });
            return;
        }
    };
    let (t0, before) = (crate::arch::ms(), pool_free());
    let mut ends = [None, None, None, None];
    let mut back = 0;
    for (i, how) in ["parts", "write", "reserved", "deep"].into_iter().enumerate() {
        match run(&image, how, || ()) {
            Ok((end, gone)) => {
                ends[i] = end;
                back += gone as u32;
            }
            Err(why) => {
                serial_println!("[nativememory] run={} refused={}", how, why);
                serial_println!(":: NATIVEMEMORY: -> NOT RUN reason=launch-refused ::");
                return;
            }
        }
    }
    let _ = within(5_000, || pool_free() >= before); // the pages go back in a task of their own
    let lost = before.saturating_sub(pool_free());
    let parts = if let Some(BgPoll::Exited(s)) = ends[0] { s } else { -1 };
    let fault = |i: usize| matches!(ends[i], Some(BgPoll::Faulted));
    let pass = parts == PARTS && fault(1) && fault(2) && fault(3) && back == 4 && lost <= SLACK;
    serial_println!(
        ":: NATIVEMEMORY: parts={:#x}/{:#x} write={} reserved={} deep={} file={} back={}/4 lost={} ms={} -> {} ::",
        parts, PARTS, fault(1) as u8, fault(2) as u8, fault(3) as u8, image.size(), back, lost >> 10, crate::arch::ms() - t0, if pass { "PASS" } else { "FAIL" }
    );
}

/// `tests nativeavx`: threads of one program share the cores with their ymm registers full; the next program finds none of
/// it; and what is kept is the kernel's to choose.
#[cfg(target_arch = "x86_64")]
pub fn avx() {
    use sched::fpu;
    const ALL: i32 = 0x3F;
    const NEXT: i32 = 0x0D;
    let not_run = |why: &str| serial_println!(":: NATIVEAVX: -> NOT RUN reason={} ::", why);
    if !fpu::avx() {
        return not_run("this processor has no AVX, or no XSAVE");
    }
    let image = match program() {
        Ok(b) => b,
        Err(why) => return not_run(why),
    };
    let t0 = crate::arch::ms();
    let mut ends = [None, None, None];
    for (i, how) in ["avx", "avxnext", "xsetbv"].into_iter().enumerate() {
        match run(&image, how, || ()) {
            Ok((end, _)) => ends[i] = end,
            Err(why) => {
                serial_println!("[nativeavx] run={} refused={}", how, why);
                return not_run("launch-refused");
            }
        }
    }
    let status = |e: &Option<BgPoll>| if let Some(BgPoll::Exited(s)) = e { *s } else { -1 };
    let (first, next) = (status(&ends[0]), status(&ends[1]));
    let refused = matches!(ends[2], Some(BgPoll::Faulted));
    let (cores, alike, xcr0, cr4) = fpu::cores();
    // What call 94 says; the machine's other cores are judged by what they were set to.
    let want = sched::program_cores();
    let seen = [first >> 8, next >> 8].iter().all(|&n| n >= want as i32);
    let pass = first & 0xFF == ALL && next & 0xFF == NEXT && seen && refused && alike == cores && xcr0 == 7;
    serial_println!(
        ":: NATIVEAVX: shared={:#x}/{:#x} next={:#x}/{:#x} xsetbv_refused={} cores_seen={},{}/{} cores_alike={}/{} xcr0={:#x} cr4={:#x} ctx_bytes={} ms={} -> {} ::",
        first & 0xFF, ALL, next & 0xFF, NEXT, refused as u8, first >> 8, next >> 8, want, alike, cores, xcr0, cr4, fpu::CTX_BYTES, crate::arch::ms() - t0,
        if pass { "PASS" } else { "FAIL" }
    );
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
    let mut go = |legs: [(usize, &str); 2]| {
        for (i, how) in legs {
            match run(&image, how, || ()) {
                Ok((end, gone)) => {
                    ends[i] = end;
                    back += gone as u32;
                }
                Err(why) => {
                    serial_println!("[nativethreads] run={} refused={}", how, why);
                    serial_println!(":: NATIVETHREADS: -> NOT RUN reason=launch-refused ::");
                    return false;
                }
            }
        }
        true
    };
    if !go([(0, "threads"), (3, "last")]) {
        return;
    }
    let mut guards = (0, 0, true);
    let look = || {
        let (n, out) = guard_pages();
        guards = (guards.0.max(n), guards.1.max(out), guards.2 && n == out);
    };
    let crowd = match run(&image, "crowd", look) {
        Ok((Some(BgPoll::Exited(n)), true)) => n,
        _ => -1,
    };
    let more = if cfg!(target_arch = "aarch64") { more() } else { 0 };
    let asid = asid(&image);
    let queued = queue();
    // Last: these leave a thread spinning, and without a tick it keeps its core for ever.
    if !go([(1, "exit"), (2, "fault")]) {
        return;
    }
    let (told, all) = cpus();
    let status = |e: &Option<BgPoll>| if let Some(BgPoll::Exited(s)) = e { *s } else { -1 };
    let (parts, exit, last) = (status(&ends[0]), status(&ends[1]), status(&ends[3]));
    let fault = matches!(ends[2], Some(BgPoll::Faulted));
    let judged = if tick() { ALL } else { ALL & !SLEEPS };
    let pass = parts & judged == judged && parts & !ALL == 0 && exit == 77 && fault && last == 0 && back >= if tick() { 4 } else { 2 } && queued == SLEEPERS && crowd == CROWD && guards.2 && stacks_ok(more, guards.0) && asid != Some(false);
    serial_println!(
        ":: NATIVETHREADS: parts={:#x}/{:#x} cpus={}/{} exit={} fault={} last={} crowd={}/{} more={} guards={}/{} asid={} back={}/4 queue={}/{} ms={} -> {} ::",
        parts, ALL, told, all, exit, fault as u8, last, crowd, CROWD, more, guards.1, guards.0, match asid { None => "-", Some(true) => "1", _ => "0" }, back, queued, SLEEPERS, crate::arch::ms() - t0, match (pass, tick()) { (false, _) => "FAIL", (true, true) => "PASS", (true, false) => "NOT RUN reason=no tick here: a sleep has no length, and the two programs that end with a thread spinning are not judged; the rest held" }
    );
}
