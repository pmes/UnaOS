//! CHARTER: Kernel — kernel-by-ruling (B458 SHELLTASK: the shell's dispatch on its own task, the render task composes only — PERFREVIEW F1, R86/R88)
//!
//! SHELLTASK (rmbp-ledger B458). Flights 24/25: every typed `tests` verb ran `shell::dispatch_command` ON the render
//! task (`main.rs` `handle_key`), and the compositor, the cursor and every queued key waited for it — 21 `[lag] stall
//! … render=handler` seconds, 64.5 s in all. Design: docs/dev/evidence/rmbp-1005/shelltask.md.
//!
//! The shape is DECJOB's: a line whose verb is on [`ROUTED`] is handed to a `shell-job` kernel task (`spawn_stack`,
//! its own [`STACK`] under STACKGUARD2's guard, on a worker-pool core that is neither the render core nor the BSP;
//! every lock here is a `sync::Mutex`, so LOCKREG names it). The transcript is the seam: the task's `Console` is a
//! PRODUCER console (`Console::set_task_out`) whose `println` lands in [`OUT`]; the render pass ([`service`]) drains
//! it into the shell window's console with `try_lock` — it never waits on the shell — and paints. A line that needs
//! the view or the glass (not on [`ROUTED`]) runs on the render task as before. While a job runs, typed lines queue
//! in order; the task runs the routed ones, the render pass the rest when the task is idle.
//!
//! Wire: `[shelltask] line verb=<v> job=<n> cpu=<c> key_us=<n> queued=<q>`, `[shelltask] done verb=<v> tid=<t>
//! ms=<n> lines=<n>`; `tests shelltask` → `:: SHELLTASK: shell_task=<tid> render_stalls=0 key_us=<n> … ::`.
//!
//! SHELLTASK2 (B474, docs/dev/evidence/rmbp-1005/shelltask2.md): the job carries a TEARDOWN-1 kill switch; Ctrl-C /
//! ⌘. ([`interrupt`]) aborts it (a foreground program first: its own switch), the render pass frees what the dead
//! task held the STACKGUARD2 way and keeps the queued lines; DOCKPIN lines go through the task ([`submit_glass`]),
//! their window work POSTED back to the render pass; `run`/`bg`/`jobs`/`kill`/`storm` and a program word run here.
//! Wire: `[shelltask] abort verb=<v> tid=<t> after_ms=<n> locks_released=<n> queued_kept=<q> how=<task|child|abandoned>`.

use crate::console::Console;
use crate::pal::TargetPal;

/// The verbs whose line runs on the shell task: console-only verbs that can run long (fixtures, disk, network,
/// diagnostics). Not here, and so on the render task: `clear` and `history` (the view's own state), `selftest`/`tste`
/// (the pager draws), `login`/`logout`/`passwd`/`adduser`/`deluser` (prompts), the window and glass verbs (`view`,
/// `edit`, `dialog`, `activity`, `settings`, `screenshot`, `shot`, `wallpaper`, `top`, `batmon`), the process verbs
/// and the power verbs. SHELLTASK2 (B474): the process verbs (`run`, `bg`, `storm`, `jobs`, `kill`) and any word that is
/// not a verb (a bare program name, a program path — [`crate::shell::program_word`]) run on the task: their waits
/// (the foreground program, the kill confirm) are the task's own.
pub const ROUTED: &[&str] = &[
    "tests", "census", "prof", "play", "wifi", "linux", "src",
    "ls", "dir", "cat", "type", "head", "tail", "find", "du", "stat", "hexdump", "grep", "wc", "df",
    "touch", "append", "rm", "del", "mkdir", "md", "rmdir", "rd", "cp", "copy", "mv", "move", "ren", "rename",
    "sync", "write", "dd", "fdisk", "lsusb", "setfattr", "getfattr", "query", "file", "assoc", "snap",
    "ifconfig", "ping", "arp", "nc", "curl", "fetch", "dns", "ps", "dmesg", "uptime", "sleep", "burst", "simmer",
    "run", "bg", "jobs", "kill", "storm", // SHELLTASK2 (B474)
    "homes", // HELDHOME (SR10305): the list walks folders for their sizes; its yes runs on heldhome's own worker, which Ctrl-C does not cut
];

/// `true` when `line`'s verb runs on the shell task (a `<verb> --help` / `help` line is answered inline either way).
pub fn routed(line: &str) -> bool {
    match line.split_whitespace().next() {
        Some("install") => line.split_whitespace().nth(1) == Some("ssd"), // INSTALLSAYS: minutes long, and it only prints
        Some(v) => ROUTED.contains(&v) || crate::shell::program_word(v), // SHELLTASK2 (B474): a program word execs on the task
        None => false,
    }
}

#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub use imp::{aborting, ensure_tests, interrupt, job_tid, out, pending, service, submit, submit_glass, submit_wire, live_line};
#[cfg(all(target_arch = "x86_64", feature = "wc", feature = "witness"))]
pub use imp::LIVE_SHOWN;
#[cfg(all(target_arch = "x86_64", feature = "wc", feature = "witness", feature = "tests-at-boot"))]
pub use imp::{glasswit_lines, glasswit_queued};
#[cfg(all(not(all(target_arch = "x86_64", feature = "wc")), feature = "witness", feature = "tests-at-boot"))]
pub fn glasswit_lines() -> Result<[alloc::string::String; 4], &'static str> {
    Err("no-shell-task-in-this-build")
}
#[cfg(all(not(all(target_arch = "x86_64", feature = "wc")), feature = "witness", feature = "tests-at-boot"))]
pub fn glasswit_queued(_next: &dyn Fn() -> bool) -> Result<[alloc::string::String; 3], &'static str> {
    Err("no-shell-task-in-this-build")
}

#[cfg(all(target_arch = "x86_64", feature = "wc"))]
mod imp {
    use super::{routed, Console, TargetPal};
    use alloc::collections::VecDeque;
    use alloc::string::String;
    use alloc::sync::Arc;
    use crate::arch::sched::KillSwitch;
    use alloc::vec::Vec;
    use core::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release, SeqCst};
    use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64};

    /// The task's usable stack. The shell ran on the render task's 32 KiB (`RENDER_PATH_STACK_SIZE`); the task
    /// gets twice that, so a fixture that went deep on the render stack has headroom here.
    const STACK: usize = 64 * 1024;
    /// Typed lines held while a job runs.
    const QUEUE_CAP: usize = 16;
    /// Transcript lines held for the render pass; past it the producer waits (bounded), then drops oldest.
    const OUT_CAP: usize = 512;
    /// Lines the render pass places per pass (bounds a frame's work).
    const DRAIN_PER_PASS: usize = 256;
    /// How long a producer waits for the render pass to make room before it drops the oldest line (counted).
    const OUT_WAIT_MS: u64 = 50;

    /// A queued line; `glass` = a DOCKPIN launch (origin Glass; runs on the task, its window work posted back).
    struct Entry {
        line: String,
        glass: bool,
        /// QUARRYPRINCIPAL C2 (SR10298): the line came over the serial wire ([`submit_wire`]) and acts as the kernel.
        wire: bool,
        /// Review 844881e79, condition 1 (SR10298): the login generation it was typed in (`None`: the wire's). Once that
        /// login is over the line is dropped: by the logout ([`session_ended`]), and again when its turn comes.
        typed: Option<u32>,
    }
    impl Entry {
        fn new(line: &str, glass: bool, wire: bool) -> Entry {
            crate::fs::pathauth::on_logout(at_logout); // before the first line that a logout must drop exists
            Entry { line: String::from(line), glass, wire, typed: (!wire).then(crate::fs::pathauth::session_gen) }
        }
    }
    fn live(typed: Option<u32>) -> bool {
        pathauth_core::line_live(typed, crate::fs::pathauth::session_gen())
    }
    fn say_dropped(line: &str, at: &str) {
        serial_println!("[shelltask] drop verb={} at={} reason=session-ended", verb(line), at);
    }
    /// Drop the lines at the head of the queue whose login is over.
    fn drop_stale(q: &mut Queue) {
        while q.lines.front().is_some_and(|e| !live(e.typed)) {
            if let Some(e) = q.lines.pop_front() {
                say_dropped(&e.line, "run");
            }
        }
    }
    /// `users::logout`, once the generation has moved: nothing the closed session left waiting in the shell stays.
    fn at_logout(s: crate::fs::pathauth::Logout) -> Option<&'static pathauth_core::Notice> {
        if matches!(s, crate::fs::pathauth::Logout::Over) {
            session_ended();
        }
        None
    }
    fn session_ended() {
        QUEUE.lock().lines.retain(|e| live(e.typed) || { say_dropped(&e.line, "logout"); false });
        POST.lock().retain(|(l, t)| live(*t) || { say_dropped(l, "logout"); false });
    }
    struct Queue {
        busy: bool,
        lines: VecDeque<Entry>,
        user: String,
        hist: Vec<String>,
    }
    static QUEUE: crate::sync::Mutex<Queue> =
        crate::sync::Mutex::new(Queue { busy: false, lines: VecDeque::new(), user: String::new(), hist: Vec::new() });
    /// The transcript: the task writes, the render pass paints. Each line carries the login of the command that wrote it,
    /// so a command that outlives a logout writes nothing into the next person's window.
    static OUT: crate::sync::Mutex<VecDeque<(String, Option<u32>)>> = crate::sync::Mutex::new(VecDeque::new());
    /// Anything for the render pass to look at (a job live, a line queued, transcript waiting) — the idle pass is
    /// this one relaxed load.
    static PENDING: AtomicBool = AtomicBool::new(false);
    /// The last `shell-job` task's id (0 = never spawned).
    static TID: AtomicU64 = AtomicU64::new(0);
    /// The render task's id, as the render pass last saw it.
    static RENDER_TID: AtomicU64 = AtomicU64::new(0);
    /// Render passes through [`service`] (the render task is alive while a job runs).
    static PASSES: AtomicU64 = AtomicU64::new(0);
    /// The worst Enter-key cost on the render task for a handed-off line (µs).
    static KEY_US_MAX: AtomicU64 = AtomicU64::new(0);
    static JOBS: AtomicU32 = AtomicU32::new(0);
    static DROPPED: AtomicU32 = AtomicU32::new(0);
    static JOB_LINES: AtomicU32 = AtomicU32::new(0);
    // ── SHELLTASK2 (B474) ──
    /// The live job's generation + 1 (0 = no job). A job whose generation was retired (an abort) touches nothing.
    static LIVE: AtomicU32 = AtomicU32::new(0);
    static GEN: AtomicU32 = AtomicU32::new(0);
    /// The live job's kill switch (TEARDOWN-1).
    static KILL: crate::sync::Mutex<Option<Arc<KillSwitch>>> = crate::sync::Mutex::new(None);
    /// The verb the job is running (the abort line's `verb=`).
    static CUR_VERB: crate::sync::Mutex<String> = crate::sync::Mutex::new(String::new());
    /// An abort in flight: the dead task's id (0 = none), when Ctrl-C landed, the generation it retires.
    static ABORT_TID: AtomicU64 = AtomicU64::new(0);
    static ABORT_T0: AtomicU64 = AtomicU64::new(0);
    static ABORT_GEN: AtomicU32 = AtomicU32::new(0);
    static ABORT_VERB: crate::sync::Mutex<String> = crate::sync::Mutex::new(String::new());
    /// Window work a glass line posted back to the render pass.
    static POST: crate::sync::Mutex<VecDeque<(String, Option<u32>)>> = crate::sync::Mutex::new(VecDeque::new());
    static DOCK_LINES: AtomicU32 = AtomicU32::new(0);
    static ABORTS: AtomicU32 = AtomicU32::new(0);
    /// How long the render pass waits for the scheduler to reap an aborted job before it abandons it.
    const ABORT_WAIT_MS: u64 = 2000;

    fn now_us() -> u64 {
        let hz = crate::arch::apic::tsc_hz();
        if hz >= 1_000_000 { crate::arch::now_cycles() / (hz / 1_000_000) } else { crate::arch::ms().saturating_mul(1000) }
    }

    fn verb(line: &str) -> &str {
        line.split_whitespace().next().unwrap_or("")
    }

    /// The job's core: the first worker-pool core that is not the caller's and not the BSP (`play-dec`'s rule);
    /// `CPU_AUTO` only when the pool has none.
    fn job_cpu() -> usize {
        let here = crate::arch::percpu::this_cpu().cpu_index as usize;
        for n in 0..crate::arch::gdt::MAX_CPUS {
            match crate::arch::smp::worker_cpu(n) {
                Some(c) if c != here && c != 0 => return c,
                Some(_) => continue,
                None => break,
            }
        }
        crate::arch::sched::CPU_AUTO
    }

    fn spawn(first: &str, key_us: u64, queued: usize) {
        let cpu = job_cpu();
        JOBS.fetch_add(1, Relaxed);
        let kill = Arc::new(KillSwitch::new());
        *KILL.lock() = Some(kill.clone());
        let jgen = GEN.load(Acquire);
        LIVE.store(jgen.wrapping_add(1), Release);
        let tid = crate::arch::sched::spawn_stack_killable("shell-job", job, jgen as usize, cpu, crate::arch::sched::PRIO_NORMAL, STACK, kill); // SHELLTASK2 (B474): killable
        TID.store(tid, Release);
        serial_println!("[shelltask] line verb={} job={} cpu={} key_us={} queued={}", verb(first), JOBS.load(Relaxed),
            if cpu == crate::arch::sched::CPU_AUTO { -1 } else { cpu as i64 }, key_us, queued);
    }

    /// `main.rs` `handle_key`, the CR arm (the render task): `true` when the shell task took the line — it runs
    /// there, or waits its turn behind the running job — and the caller only repaints. `false`: dispatch inline,
    /// as before. Only the shell WINDOW's console hands lines off; the backdrop console and every other surface
    /// keep the inline path.
    pub fn submit(line: &str, console: &mut Console) -> bool {
        submit_as(line, console, false)
    }

    /// QUARRYPRINCIPAL C2 (SR10298): [`submit`] for a line the headless serial door read (`serialdoor.rs`, its one
    /// caller). A line typed into any glass console is never tagged, whoever typed it.
    pub fn submit_wire(line: &str, console: &mut Console) -> bool {
        submit_as(line, console, true)
    }

    fn submit_as(line: &str, console: &mut Console, wire: bool) -> bool {
        if !console.is_in_window() {
            return false;
        }
        let t0 = now_us();
        let mut q = QUEUE.lock();
        if !q.busy && q.lines.is_empty() {
            if !routed(line) {
                return false;
            }
            q.busy = true;
            q.user = console.session.username.clone();
            q.hist = console.session.history.clone();
            q.lines.push_back(Entry::new(line, false, wire));
            drop(q);
            PENDING.store(true, Release);
            let key_us = now_us().saturating_sub(t0);
            KEY_US_MAX.fetch_max(key_us, Relaxed);
            spawn(line, key_us, 0);
            return true;
        }
        if q.lines.len() >= QUEUE_CAP {
            drop(q);
            console.println("shell: busy — the running command holds the shell; line not queued");
            return true;
        }
        q.lines.push_back(Entry::new(line, false, wire));
        let n = q.lines.len();
        drop(q);
        PENDING.store(true, Release);
        let key_us = now_us().saturating_sub(t0);
        KEY_US_MAX.fetch_max(key_us, Relaxed);
        serial_println!("[shelltask] queue verb={} queued={} key_us={} on={}", verb(line), n, key_us, if routed(line) { "task" } else { "render" });
        true
    }

    /// The task console's `println` (`Console::task_out`): append one transcript line. The producer is a task, so
    /// it may wait — bounded by [`OUT_WAIT_MS`] — for the render pass to make room; past that the oldest line goes,
    /// counted (`dropped=` on the `done` line).
    pub fn out(text: &str) {
        if crate::fs::pathauth::line_ended() {
            return;
        }
        let t0 = crate::arch::ms();
        loop {
            {
                let mut o = OUT.lock();
                if o.len() < OUT_CAP || crate::arch::ms().saturating_sub(t0) >= OUT_WAIT_MS {
                    if o.len() >= OUT_CAP {
                        o.pop_front();
                        DROPPED.fetch_add(1, Relaxed);
                    }
                    o.push_back((String::from(text), crate::fs::pathauth::line_session()));
                    JOB_LINES.fetch_add(1, Relaxed); crate::tests_watch::stamp(); // TESTWATCH (B532): a transcript line is the watched job's progress (LINE-NEUTRAL fold)
                    PENDING.store(true, Release);
                    return;
                }
            }
            crate::arch::sched::sleep_ms(1);
        }
    }

    /// The unfinished line of the program the shell task runs, and the login it is shown in; the render pass takes it.
    static LINE: crate::sync::Mutex<Option<(Option<String>, Option<u32>)>> = crate::sync::Mutex::new(None);

    /// Show `line` where the shell's prompt stands; `None`: the prompt again. `false`: this task has no shell window.
    pub fn live_line(line: Option<&str>) -> bool {
        if TID.load(Acquire) != crate::sync::here_tid() {
            return false;
        }
        *LINE.lock() = Some((line.map(String::from), crate::fs::pathauth::line_session()));
        PENDING.store(true, Release);
        true
    }

    /// `tests linuxecho`: what the shell window shows in the prompt's place (`None`: its prompt).
    #[cfg(feature = "witness")]
    pub static LIVE_SHOWN: crate::sync::Mutex<Option<String>> = crate::sync::Mutex::new(None);

    /// The `shell-job` task: run the routed lines at the head of the queue, in order, on a throwaway 16x16 pal (the
    /// `witness_capture` shape — a routed verb never draws); stop at an empty queue or a render-bound line.
    fn job(arg: usize) {
        let my_gen = arg as u32;
        let tid = crate::sync::here_tid();
        TID.store(tid, Release);
        let info = unaos_boot_info::FrameBufferInfo {
            width: 16, height: 16, stride: 16, bytes_per_pixel: 4,
            pixel_format: unaos_boot_info::PixelFormat::Bgr,
        };
        let mut store = alloc::vec![0u8; 16 * 16 * 4];
        let mut fb = crate::video::FrameBuffer::new();
        fb.init(store.as_mut_ptr() as usize, store.len(), info);
        let mut screen = crate::video::Screen::direct(fb);
        let mut pal = TargetPal { surface: &mut screen };
        let mut con = Console::new();
        con.set_task_out();
        con.mark_in_window();
        {
            let q = QUEUE.lock();
            con.session.username = q.user.clone();
            con.session.history = q.hist.clone();
        }
        loop {
            let entry = {
                let mut q = QUEUE.lock();
                if GEN.load(Acquire) != my_gen {
                    None // SHELLTASK2: this job was aborted and abandoned — the shell is someone else's now
                } else {
                    drop_stale(&mut q);
                    match q.lines.front() {
                        Some(e) if e.glass || routed(&e.line) => q.lines.pop_front(),
                        _ => {
                            q.busy = false;
                            None
                        }
                    }
                }
            };
            let Some(Entry { line, glass, wire, typed }) = entry else { break };
            if glass && !routed(&line) {
                // SHELLTASK2 (B474): a dock launch that opens a kernel window — the window is the render pass's.
                POST.lock().push_back((line.clone(), typed));
                PENDING.store(true, Release);
                serial_println!("[shelltask] post verb={} -> render (window)", verb(&line));
                continue;
            }
            if let Some(mut v) = CUR_VERB.try_lock() {
                v.clear();
                v.push_str(verb(&line));
            }
            let (t0, l0, d0) = (crate::arch::ms(), JOB_LINES.load(Relaxed), DROPPED.load(Relaxed));
            let origin = if glass { crate::origin::Origin::Glass } else { crate::origin::Origin::Door };
            #[cfg(any(all(feature = "smolnet", target_arch = "x86_64"), all(feature = "sntp6", feature = "net6", target_arch = "aarch64")))] let _idl = crate::net_tick::scope(if verb(&line) == "fetch" { crate::net_tick::Who::Fetch } else { crate::net_tick::Who::Shell }); /* IDLENET (B672): a routed verb's sends carry its name */ let watched = verb(&line) == "tests"; if watched { crate::tests_watch::arm(&line); } { let mark = crate::fs::pathauth::LineMark::enter(typed); let _wire = wire.then(crate::fs::pathauth::WireMark::enter); if let Err(why) = &mark { con.println(&alloc::format!("shell: {}: {}", verb(&line), why)); } else { let _ = crate::origin::with(origin, || { #[cfg(all(feature = "witness", feature = "tests-at-boot"))] if glasswit_line(&line) { return; } let _ = crate::shell::dispatch_command(&line, &mut con, &mut pal); }); } } if watched { crate::tests_watch::disarm(); } // TESTWATCH (B532 QUEUEWEDGE): a `tests` line is watched from a sibling core while it runs (LINE-NEUTRAL fold)
            serial_println!("[shelltask] done verb={} tid={} ms={} lines={} dropped={}", verb(&line), tid,
                crate::arch::ms().saturating_sub(t0), JOB_LINES.load(Relaxed).wrapping_sub(l0), DROPPED.load(Relaxed).wrapping_sub(d0));
        }
        PENDING.store(true, Release);
        let _ = LIVE.compare_exchange(my_gen.wrapping_add(1), 0, AcqRel, Acquire);
        drop(store);
    }

    /// The render pass (`x86_render_service`, beside `S_SHELL`, while the shell window exists): place the
    /// transcript the task wrote, then — the task idle — start the next queued line (a routed one on a fresh task,
    /// a render-bound one inline, as `handle_key` would have). `true` when the shell window was repainted.
    pub fn service(console: &mut Console, pal: &mut TargetPal) -> bool {
        PASSES.fetch_add(1, Relaxed);
        if !PENDING.load(Acquire) {
            return false;
        }
        RENDER_TID.store(crate::sync::here_tid(), Relaxed);
        let mut placed = 0usize;
        if ABORT_TID.load(Acquire) != 0 {
            placed += abort_poll(console); // SHELLTASK2 (B474): an abort in flight — reaped? free its locks, free the shell
        }
        let post = POST.try_lock().and_then(|mut p| p.pop_front());
        if let Some((l, _)) = post.filter(|(l, t)| live(*t) || { say_dropped(l, "run"); false }) {
            serial_println!("[shelltask] render verb={} (posted window work)", verb(&l));
            let _ = crate::origin::with(crate::origin::Origin::Glass, || crate::shell::dispatch_command(&l, console, pal));
            console.drain_output();
            placed += 1;
        }
        let out_left;
        if let Some(mut o) = OUT.try_lock() {
            while placed < DRAIN_PER_PASS {
                match o.pop_front() {
                    Some((l, typed)) => {
                        if live(typed) {
                            console.place_from_task(&l);
                        }
                        placed += 1;
                    }
                    None => break,
                }
            }
            out_left = !o.is_empty();
        } else {
            out_left = true;
        }
        // An ended job takes its line with it, however it ended.
        let gone = LIVE.load(Acquire) == 0 && console.set_live(None);
        let lined = LINE.try_lock().and_then(|mut l| l.take()).is_some_and(|(l, typed)| console.set_live(l.filter(|_| live(typed) && LIVE.load(Acquire) != 0))) || gone;
        #[cfg(feature = "witness")]
        if lined {
            *LIVE_SHOWN.lock() = console.live_now().map(String::from);
        }
        let mut idle = false;
        let mut next: Option<(String, bool, bool, Option<u32>)> = None;
        if let Some(mut q) = QUEUE.try_lock() {
            if !q.busy {
                drop_stale(&mut q);
                match q.lines.pop_front() {
                    Some(e) => {
                        let r = e.glass || routed(&e.line);
                        let (l, w, t) = (e.line.clone(), e.wire, e.typed);
                        if r {
                            q.busy = true;
                            q.user = console.session.username.clone();
                            q.hist = console.session.history.clone();
                            q.lines.push_front(e);
                        }
                        next = Some((l, r, w, t));
                    }
                    None => idle = true,
                }
            }
        }
        match next {
            Some((l, true, _, _)) => spawn(&l, 0, 0),
            Some((l, false, wire, typed)) => {
                serial_println!("[shelltask] render verb={} (render-bound, after the job)", verb(&l));
                match crate::fs::pathauth::LineMark::enter(typed) {
                    Err(why) => console.println(&alloc::format!("shell: {}: {}", verb(&l), why)),
                    Ok(_line) => {
                        let _wire = wire.then(crate::fs::pathauth::WireMark::enter);
                        let _ = crate::origin::with(crate::origin::Origin::Door, || crate::shell::dispatch_command(&l, console, pal));
                    }
                }
                console.drain_output();
                placed += 1;
            }
            None => {}
        }
        let post_left = POST.try_lock().map(|p| !p.is_empty()).unwrap_or(true);
        if idle && !out_left && !post_left && placed == 0 && ABORT_TID.load(Acquire) == 0 {
            PENDING.store(false, Release);
            // A producer that raced the clear re-arms on its own store; re-check the transcript once.
            if OUT.try_lock().map(|o| !o.is_empty()).unwrap_or(true) {
                PENDING.store(true, Release);
            }
        }
        if placed > 0 {
            console.draw(pal);
        } else if lined {
            console.draw_input_line(pal);
        }
        placed > 0 || lined
    }

    pub fn ensure_tests() {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, AcqRel) {
            crate::tests::register("shelltask", selftest);
            crate::tests::register("shelltask2", selftest2); // SHELLTASK2 (B474)
        }
    }

    /// `tests shelltask` (R80: on demand). It runs ON the shell task (a typed `tests` line is routed), so it holds
    /// its core for 1.5 s the way a long verb does, then waits out the next `[lag]` second: the render task must
    /// have kept passing (`render_passes` > 0) with no render-handler stall second (`render_stalls=0`), and the
    /// Enter key's cost on the render task must be under R86's 1 ms.
    fn selftest() {
        let tid = crate::sync::here_tid();
        let shell = TID.load(Acquire);
        if shell == 0 || tid != shell {
            serial_println!(":: SHELLTASK: shell_task=none here_tid={} -> SKIP reason=not-on-shell-task (type `tests shelltask` in the shell window) ::", tid);
            return;
        }
        let (s0, p0) = (crate::video::lag::handler_stalls(), PASSES.load(Relaxed));
        let t0 = crate::arch::ms();
        let mut spin = 0u64;
        while crate::arch::ms().saturating_sub(t0) < 1500 {
            spin = spin.wrapping_add(1);
            core::hint::spin_loop();
        }
        crate::arch::sched::sleep_ms(1200);
        let (s1, p1) = (crate::video::lag::handler_stalls(), PASSES.load(Relaxed));
        let render = RENDER_TID.load(Relaxed);
        let key_us = KEY_US_MAX.load(Relaxed);
        let stalls = s1.wrapping_sub(s0);
        let passes = p1.wrapping_sub(p0);
        let ok = stalls == 0 && passes > 0 && render != tid && key_us < 1000;
        serial_println!(
            ":: SHELLTASK: shell_task={} render_tid={} render_stalls={} render_passes={} key_us={} jobs={} spin={} -> {} ::",
            tid, render, stalls, passes, key_us, JOBS.load(Relaxed), spin, if ok { "PASS" } else { "FAIL" }
        );
    }

    // ══ SHELLTASK2 (rmbp-ledger B474) — the abort, the dock seam, `tests shelltask2` ══════════════════════

    /// Free what a dead (reaped) task held — STACKGUARD3 (B832): the ONE release, `sync::release_task` (the named three,
    /// `lockowner`'s sink, UART, UnaFS mount, first; then every lock LOCKREG holds in its name, poisoned). The count given back.
    fn free_dead(tid: u64, why: &str) -> usize {
        // STACKGUARD3 (B832): was `stackguard::release_held` + `release_task`; release_task now runs lockowner's three first.
        crate::sync::release_task(tid, why)
    }

    /// Ctrl-C (`shellux` 0x03) / ⌘. (`Action::Interrupt`) on the render task: abort the shell window's running job.
    /// A foreground program first — its own kill switch, the job returns by itself; else the job task's switch,
    /// confirmed by [`abort_poll`] on the next passes. `false` when no job runs (the key cancels the line as before).
    pub fn interrupt(console: &mut Console) -> bool {
        if !console.is_in_window() || LIVE.load(Acquire) == 0 {
            return false;
        }
        #[cfg(feature = "ahci-write")]
        if crate::drivers::diskcmd::is_patient(TID.load(Acquire)) {
            // INSTALLSAYS: a task killed between two writes leaves the write grant held and the disk half installed.
            console.println("The install cannot be stopped halfway. It goes on.");
            return true;
        }
        console.println("^C");
        if ABORT_TID.load(Acquire) != 0 {
            return true; // already aborting
        }
        let tid = TID.load(Acquire);
        let v = CUR_VERB.try_lock().map(|v| v.clone()).unwrap_or_else(|| String::from("?"));
        if crate::arch::syscall::fg_interrupt() || linux_stop() {
            let q = QUEUE.try_lock().map(|q| q.lines.len()).unwrap_or(0);
            serial_println!("[shelltask] abort verb={} tid={} after_ms=0 locks_released=0 queued_kept={} how=child", v, tid, q);
            ABORTS.fetch_add(1, Relaxed);
            return true;
        }
        let Some(k) = KILL.try_lock().and_then(|k| k.clone()) else { return true };
        if let Some(mut a) = ABORT_VERB.try_lock() {
            a.clear();
            a.push_str(&v);
        }
        ABORT_GEN.store(LIVE.load(Acquire).wrapping_sub(1), Release);
        ABORT_T0.store(crate::arch::ms(), Release);
        ABORT_TID.store(tid.max(1), SeqCst);
        if linux_stop() {
            ABORT_TID.store(0, Release); // a Linux program began this moment: it ends itself, and the shell task lives (SR10929)
            return true;
        }
        k.request();
        PENDING.store(true, Release);
        true
    }

    /// SR10898: a Linux program is ended by its own run, which gives its memory back.
    fn linux_stop() -> bool {
        #[cfg(feature = "linuxabi")]
        return crate::arch::linuxabi::keys::stop();
        #[cfg(not(feature = "linuxabi"))]
        false
    }

    /// The render pass while an abort is in flight: reaped (or ended by itself) → free its locks, place what it
    /// wrote, retire its generation, keep the queued lines, free the shell; not reaped in [`ABORT_WAIT_MS`] (parked
    /// where no kill boundary reaches) → NAME it and abandon it (its kill stays armed). Lines placed.
    fn abort_poll(console: &mut Console) -> usize {
        let tid = ABORT_TID.load(Acquire);
        let jgen = ABORT_GEN.load(Acquire);
        let after = crate::arch::ms().saturating_sub(ABORT_T0.load(Acquire));
        let reaped = KILL.try_lock().and_then(|k| k.clone()).map(|k| k.is_reaped()).unwrap_or(false)
            || LIVE.load(Acquire) != jgen.wrapping_add(1);
        if !reaped && after < ABORT_WAIT_MS {
            return 0;
        }
        let (how, released) = if reaped { ("task", free_dead(tid, "shelltask abort")) } else {
            crate::sync::name_task(tid, "shelltask abort: not reaped");
            ("abandoned", 0)
        };
        let Some(mut q) = QUEUE.try_lock() else { return 0 }; // an abandoned job holds it this instant: next pass
        GEN.fetch_add(1, AcqRel);
        q.busy = false;
        let kept = q.lines.len();
        drop(q);
        let _ = LIVE.compare_exchange(jgen.wrapping_add(1), 0, AcqRel, Acquire);
        if let Some(mut k) = KILL.try_lock() {
            *k = None;
        }
        let mut placed = 0usize;
        if let Some(mut o) = OUT.try_lock() {
            while let Some((l, typed)) = o.pop_front() {
                if live(typed) {
                    console.place_from_task(&l);
                }
                placed += 1;
            }
        }
        let v = ABORT_VERB.try_lock().map(|v| v.clone()).unwrap_or_default();
        ABORT_TID.store(0, Release); if reaped { crate::tests_watch::disarm_task(tid); crate::fs::pathauth::job_reaped(tid); /* QUARRYPRINCIPAL C2 (SR10298): the dead task's marks (their guards never drop) */ } // TESTWATCH (B532): a reaped job's watch ends with it; an abandoned one stays watched (LINE-NEUTRAL fold)
        ABORTS.fetch_add(1, Relaxed);
        serial_println!("[shelltask] abort verb={} tid={} after_ms={} locks_released={} queued_kept={} how={}", v, tid, after, released, kept, how);
        PENDING.store(true, Release);
        placed + 1
    }

    /// `main.rs`'s DOCKPIN arm (render task): a pinned app's WORD verb line (activity, settings — DOCKSHELL B555: a path pin spawns directly, `dock::dp_direct_launch`, never here) or Quarry's `run <path>` goes through the
    /// shell task's queue, origin Glass. A program runs on the task; a kernel-window verb is posted back to the
    /// render pass by the task. `false`: not taken (no shell window, queue full) — the caller dispatches inline.
    pub fn submit_glass(line: &str, console: &mut Console) -> bool {
        if !console.is_in_window() {
            return false;
        }
        let mut q = QUEUE.lock();
        if q.lines.len() >= QUEUE_CAP {
            return false;
        }
        let idle = !q.busy && q.lines.is_empty();
        q.lines.push_back(Entry::new(line, true, false));
        let n = q.lines.len();
        if idle {
            q.busy = true;
            q.user = console.session.username.clone();
            q.hist = console.session.history.clone();
        }
        drop(q);
        PENDING.store(true, Release);
        DOCK_LINES.fetch_add(1, Relaxed);
        serial_println!("[shelltask] dockpin verb={} -> task queued={}", verb(line), n);
        if idle {
            spawn(line, 0, 0);
        }
        true
    }

    static FIX_LOCK: crate::sync::Mutex<u32> = crate::sync::Mutex::new(0);
    static FIX_HELD: AtomicBool = AtomicBool::new(false);

    /// The fixture's wedge: take a lock and never let it go (the DECJOBHANG shape — a job that never returns).
    fn wedge(_arg: usize) {
        let g = FIX_LOCK.lock();
        FIX_HELD.store(true, Release);
        let mut n = 0u64;
        loop {
            n = n.wrapping_add(1);
            core::hint::spin_loop();
            if n == u64::MAX {
                break;
            }
        }
        drop(g);
    }

    /// `tests shelltask2` (R80: on demand). A scratch `shell-job`-shaped task (killable, own stack, a worker core)
    /// takes a lock and spins; the fixture aborts it through the same switch and the same [`free_dead`] the
    /// render pass uses, then reads: reaped (`abort=ok`), the lock free (`locks=0`), the shell queue untouched
    /// (`queued_kept`), the dock arm and `run` routed to the task.
    fn selftest2() {
        FIX_HELD.store(false, Release);
        let before = QUEUE.lock().lines.len();
        let kill = Arc::new(KillSwitch::new());
        let tid = crate::arch::sched::spawn_stack_killable("shelltask2-wedge", wedge, 0, job_cpu(), crate::arch::sched::PRIO_NORMAL, 16 * 1024, kill.clone());
        let t0 = crate::arch::ms();
        while !FIX_HELD.load(Acquire) && crate::arch::ms().saturating_sub(t0) < 1000 {
            crate::arch::sched::sleep_ms(2);
        }
        let held = FIX_HELD.load(Acquire);
        let ta = crate::arch::ms();
        kill.request();
        while !kill.is_reaped() && crate::arch::ms().saturating_sub(ta) < ABORT_WAIT_MS {
            crate::arch::sched::sleep_ms(2);
        }
        let reaped = kill.is_reaped();
        let after = crate::arch::ms().saturating_sub(ta);
        let released = if reaped { free_dead(tid, "tests shelltask2") } else { 0 };
        let locks = if FIX_LOCK.try_lock().is_some() { 0 } else { 1 };
        let kept = QUEUE.lock().lines.len();
        serial_println!("[shelltask] abort verb=wedge tid={} after_ms={} locks_released={} queued_kept={} how=fixture", tid, after, released, kept);
        let run_task = routed("run /apps/ELFHELLO.ELF") && routed("/apps/LUMEN.ELF");
        let ok = held && reaped && released >= 1 && locks == 0 && kept == before && run_task;
        serial_println!(
            ":: SHELLTASK2: abort={} locks={} queued_kept={} dockpin=task dock_lines={} run={} aborts={} -> {} ::",
            if reaped { "ok" } else if !held { "no-wedge" } else { "not-reaped" }, locks, kept, DOCK_LINES.load(Relaxed),
            if run_task { "task" } else { "render" }, ABORTS.load(Relaxed), if ok { "PASS" } else { "FAIL" }
        );
    }

    // ── QUARRYPRINCIPAL C9 (SR10298) — `tests glassauth`: who a line on the shell task acts as ──
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    static GA_SAID: crate::sync::Mutex<Vec<String>> = crate::sync::Mutex::new(Vec::new());
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    static GA_AT: AtomicBool = AtomicBool::new(false);
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    static GA_GO: AtomicBool = AtomicBool::new(false);

    /// The two fixture lines, run in the job's own loop under the line's own mark: `glass-line` records whom it acts as;
    /// `glass-hold` does too, after waiting for the word to go on.
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    fn glasswit_line(line: &str) -> bool {
        match line {
            "sleep glass-line" => {}
            "sleep glass-hold" => {
                GA_AT.store(true, Release);
                let t0 = crate::arch::ms();
                while !GA_GO.load(Acquire) && crate::arch::ms().saturating_sub(t0) < 10_000 {
                    crate::arch::sched::sleep_ms(2);
                }
            }
            _ => return false,
        }
        let who = crate::fs::pathauth::Actor::for_line().map(|a| String::from(a.who())).unwrap_or_else(|w| String::from(w.word()));
        GA_SAID.lock().push(who);
        true
    }

    /// `[a wire line, a glass line queued behind it in the same job, a wire line after an aborted wire job, a glass line
    /// after that]`: whom each acted as.
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    pub fn glasswit_lines() -> Result<[String; 4], &'static str> {
        let wait = |f: &dyn Fn() -> bool| {
            let t0 = crate::arch::ms();
            while !f() && crate::arch::ms().saturating_sub(t0) < 25_000 {
                crate::arch::sched::sleep_ms(2);
            }
            f()
        };
        if !wait(&|| LIVE.load(Acquire) == 0 && QUEUE.lock().lines.is_empty()) {
            return Err("the-shell-is-busy");
        }
        let mut con = Console::new();
        con.mark_in_window();
        GA_SAID.lock().clear();
        GA_AT.store(false, Release);
        GA_GO.store(false, Release);
        if !submit_wire("sleep glass-hold", &mut con) || !wait(&|| GA_AT.load(Acquire)) {
            GA_GO.store(true, Release);
            return Err("the-wire-line-did-not-reach-the-shell-task");
        }
        submit("sleep glass-line", &mut con);
        GA_GO.store(true, Release);
        if !wait(&|| GA_SAID.lock().len() == 2 && LIVE.load(Acquire) == 0) {
            return Err("the-queued-line-did-not-run");
        }
        // The same wire line, aborted while it holds the job: its guard never drops.
        GA_AT.store(false, Release);
        GA_GO.store(false, Release);
        if !submit_wire("sleep glass-hold", &mut con) || !wait(&|| GA_AT.load(Acquire)) {
            GA_GO.store(true, Release);
            return Err("the-second-wire-line-did-not-reach-the-shell-task");
        }
        interrupt(&mut con);
        crate::arch::sched::sleep_ms(300); // the render pass collects it, where there is one
        let t0 = crate::arch::ms();
        while ABORT_TID.load(Acquire) != 0 && crate::arch::ms().saturating_sub(t0) < 5_000 {
            abort_poll(&mut con);
            crate::arch::sched::sleep_ms(2);
        }
        if ABORT_TID.load(Acquire) != 0 {
            return Err("the-abort-was-not-collected");
        }
        for (n, wire) in [(3usize, true), (4, false)] {
            let sent = if wire { submit_wire("sleep glass-line", &mut con) } else { submit("sleep glass-line", &mut con) };
            if !sent || !wait(&|| GA_SAID.lock().len() == n && LIVE.load(Acquire) == 0) {
                return Err("a-line-after-the-abort-did-not-run");
            }
        }
        let g = GA_SAID.lock();
        Ok([g[0].clone(), g[1].clone(), g[2].clone(), g[3].clone()])
    }

    /// Review 844881e79, condition 1. The person logged in types a line that holds the shell, then another behind it;
    /// `next` logs them out and someone else in; only then does the first line go on. Whom each line acted as (`-`: it did
    /// not run): `[the running line, the queued one, one that reached the queue past the logout's own sweep]`.
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    pub fn glasswit_queued(next: &dyn Fn() -> bool) -> Result<[String; 3], &'static str> {
        let wait = |f: &dyn Fn() -> bool| {
            let t0 = crate::arch::ms();
            while !f() && crate::arch::ms().saturating_sub(t0) < 25_000 {
                crate::arch::sched::sleep_ms(2);
            }
            f()
        };
        if !wait(&|| LIVE.load(Acquire) == 0 && QUEUE.lock().lines.is_empty()) {
            return Err("the-shell-is-busy");
        }
        let mut con = Console::new();
        con.mark_in_window();
        GA_SAID.lock().clear();
        GA_AT.store(false, Release);
        GA_GO.store(false, Release);
        if !submit("sleep glass-hold", &mut con) || !wait(&|| GA_AT.load(Acquire)) {
            GA_GO.store(true, Release);
            return Err("the-typed-line-did-not-reach-the-shell-task");
        }
        submit("sleep glass-line", &mut con);
        let late = Entry::new("sleep glass-line", false, false);
        let queued = QUEUE.lock().lines.len();
        let changed = next();
        let kept = QUEUE.lock().lines.len();
        serial_println!("[glassauth] queued before={} after-logout={} changed={}", queued, kept, changed);
        GA_GO.store(true, Release);
        if queued != 1 || !changed || !wait(&|| LIVE.load(Acquire) == 0 && QUEUE.lock().lines.is_empty()) {
            return Err("the-lines-were-not-staged");
        }
        let said = core::mem::take(&mut *GA_SAID.lock());
        let mut at = said.into_iter();
        let (ran, behind) = (at.next().unwrap_or_else(|| String::from("-")), at.next().unwrap_or_else(|| String::from("-")));
        // The run-time half on its own: a line of the closed login is put in the queue after the logout.
        QUEUE.lock().lines.push_back(late);
        submit("sleep glass-live", &mut con);
        PENDING.store(true, Release);
        let t0 = crate::arch::ms();
        while !(LIVE.load(Acquire) == 0 && QUEUE.lock().lines.is_empty()) && crate::arch::ms().saturating_sub(t0) < 25_000 {
            if LIVE.load(Acquire) == 0 {
                glasswit_start(&con); // what the render pass does, where there is none
            }
            crate::arch::sched::sleep_ms(2);
        }
        let past = GA_SAID.lock().first().cloned().unwrap_or_else(|| String::from("-"));
        Ok([ran, behind, past])
    }

    /// `service`'s start of the next queued line, without the console it paints.
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    fn glasswit_start(console: &Console) {
        let mut q = QUEUE.lock();
        if q.busy {
            return;
        }
        let Some(line) = q.lines.front().map(|e| e.line.clone()) else { return };
        q.busy = true;
        q.user = console.session.username.clone();
        drop(q);
        spawn(&line, 0, 0);
    }

    // ── DOORHEADLESS (B487) — the door's headless console reads the seam ──
    /// Anything for a render pass to place or start (the idle pass is this load).
    pub fn pending() -> bool {
        PENDING.load(Acquire)
    }
    /// The last `shell-job` task's id (0 = never spawned).
    pub fn job_tid() -> u64 {
        TID.load(Acquire)
    }

    /// The shell task is being ended.
    pub fn aborting() -> bool {
        ABORT_TID.load(SeqCst) != 0
    }
}

/// Every other build: the shell stays on the caller (no shell window to hand off from).
#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
pub fn submit(_line: &str, _console: &mut Console) -> bool {
    false
}

#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
pub fn out(text: &str) {
    let _ = text;
}

#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
pub fn service(_console: &mut Console, _pal: &mut TargetPal) -> bool {
    false
}

#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
pub fn ensure_tests() {}

/// No shell task here: a program runs on the task that draws, and its unfinished line is not shown.
#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
pub fn live_line(_line: Option<&str>) -> bool {
    false
}

#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
pub fn job_tid() -> u64 {
    0
}

#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
pub fn aborting() -> bool {
    false
}

#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
pub fn interrupt(_console: &mut Console) -> bool {
    false
}

#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
pub fn submit_glass(_line: &str, _console: &mut Console) -> bool {
    false
}
