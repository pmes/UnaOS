// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — driver (LEDGER SR10277: the kernel-stack verdict over both schedulers' guard readings; no preference, no store)
//! STACKFIX (LEDGER SR10277) — the kernel-stack verdict: one line a lane can REQUIRE, so a task that runs past its stack
//! can never pass as a printed remark again.
//!
//! ```text
//! :: STACKS: traversed=0 entered=0 floor=6144 under=0 allowed=0 unguarded_now=0 unguarded_peak=0 min_headroom=9312 min_task=shell-run of=16384 task=shell-run -> PASS ::
//! [stacks] under floor=6144: task=<name> headroom=<bytes> of=<bytes> allow=<NO or the QUEUE row>
//! ```
//!
//! FAIL = `traversed`, `under` or `unguarded_peak` is not 0. `unguarded_now` / `unguarded_peak` = tasks whose stack has no
//! guard page's place below it, now and the most at once (aarch64: the static pool was full and the stack is a heap slab,
//! `arch/aarch64/kstack.rs`; x86 prints `-`: its stacks are guarded one by one and a refusal is in `[stack] guards armed`).
//! `traversed` = tasks that used up the whole absorber below their stack (aarch64
//! `STACK_REDZONE`, 3584 B; x86 `STACK_GUARD`'s mapped part, or a guard-page death); `task=` then names the first of them.
//! `under` = task names whose fewest never-touched bytes fell below [`FLOOR`] with no [`ALLOW`] entry, `allowed` = those
//! with one; each has its own `[stacks]` line. `entered` = tasks that crossed their floor and were absorbed (in a build
//! with the paint they are `under` too). `min_headroom` = the lowest of any task, read off the `witness` paint (`?`
//! without it: nothing can be `under`, so the line ends `-> UNMEASURED` unless a stack was traversed, and no spec's REQUIRE
//! takes that for a PASS); `min_task=` is always that task; `task=` / `of=` are it and its usable stack too unless a stack was traversed.
//!
//! Both schedulers call [`switched_out`] on the task that just left the core, beside the guard reading they already take.
//! Its cost is one byte read per switch: the byte a task must have touched to lower the minimum or cross [`FLOOR`] (a task
//! already under it: the byte below its own record). Only a task that did is scanned. A frame may skip that one byte (an
//! unwritten local array), so a task's end scans it whole. A FAIL prints at once; [`poll`] prints a change once a second
//! at most (a PASS only with the serial census or the `witness` paint) and repeats a FAIL every 30 s. `poll` rides
//! `serial_ring::mirror_service` on x86 and the Pi, and `sched::load_witness_poll` on the Orin and virt.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};

/// Fixture tasks that run into their guard page on purpose (`stackguard::scratch_deep`'s callers on x86, `stackguard::scratch` on aarch64): not a finding.
const ON_PURPOSE: [&str; 5] = ["sg-scratch", "lockreg-guard", "lockreg-bind", "unafslock-death", "pumpdeath-die"];

/// The headroom every task must keep: what one interrupt can put on the stack of the task it lands on.
///
/// aarch64, 6144: `__vec_irq` saves 816 B (GPRs 256, FP/SIMD 528, ELR/SPSR/SP_EL0 32) and the handler runs on the same
/// stack; its deepest path that returns to the task is the load heartbeat, `handle_irq` -> `timer_preempt` ->
/// `load_witness_emit` -> `pulse5_witness` -> a serial and console print, 4960 B (frames off the Pi ELF by llvm-objdump,
/// direct calls only). 5776 in all, 368 B margin. The whole path counts: past the absorber an interrupt's frames would
/// leave the stack. QEMU raspi4b
/// delivers no timer interrupt: a reading taken there holds none of it.
///
/// x86, 1024: the CPU pushes 40 B, `timer_interrupt_handler` takes 160 B and its deepest routine callee
/// (`prof::sample_x86`) 320 B: 520, 504 B margin. Not counted: the handler's one-off wedge reports (`sync::reg::scan` and
/// two more), which print and need about 8.3 KB; past the floor they meet the unmapped guard page and end that task by
/// name, they do not write into the heap. QEMU delivers these interrupts, so a reading there already holds most of it.
pub const FLOOR: usize = if cfg!(target_arch = "aarch64") { 6144 } else { 1024 };

/// Tasks known to be under [`FLOOR`] and not fixed yet: `(task name, its docs/dev/QUEUE.md row)`. An entry is a debt with
/// a name; it goes when the task is sized.
const ALLOW: [(&str, &str); 0] = [];

const CAP: usize = 16;
/// Task ids (+1) already counted, so a breached absorber (it stays breached) counts once per task.
static TRAVERSED_IDS: [AtomicU64; CAP] = [const { AtomicU64::new(0) }; CAP];
static ENTERED_IDS: [AtomicU64; CAP] = [const { AtomicU64::new(0) }; CAP];
static TRAVERSED: AtomicU32 = AtomicU32::new(0);
static ENTERED: AtomicU32 = AtomicU32::new(0);

/// A task's name and usable stack size, written and read whole under [`BUSY`].
struct Who {
    ptr: AtomicUsize,
    len: AtomicUsize,
    of: AtomicUsize,
}

impl Who {
    const fn new() -> Self {
        Who { ptr: AtomicUsize::new(0), len: AtomicUsize::new(0), of: AtomicUsize::new(0) }
    }
    fn set(&self, name: &'static str, of: usize) {
        self.ptr.store(name.as_ptr() as usize, Relaxed);
        self.len.store(name.len(), Relaxed);
        self.of.store(of, Relaxed);
    }
    fn get(&self) -> (&'static str, usize) {
        let p = self.ptr.load(Relaxed);
        if p == 0 {
            return ("-", 0);
        }
        // SAFETY: pointer and length were stored together from one `&'static str` under BUSY, which this reader holds.
        let name = unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(p as *const u8, self.len.load(Relaxed))) };
        (name, self.of.load(Relaxed))
    }
}

/// The fewest untouched bytes seen (`usize::MAX` = none read yet), and whose.
static MIN: AtomicUsize = AtomicUsize::new(usize::MAX);
static MIN_WHO: Who = Who::new();
static FIRST_WHO: Who = Who::new();
/// The tasks under [`FLOOR`], one row per name: `(who, the fewest untouched bytes)`. Rows are only added, under BUSY.
static UNDER: [(Who, AtomicUsize); 24] = [const { (Who::new(), AtomicUsize::new(usize::MAX)) }; 24];
/// Bumped at each new row or lower reading; an unlisted task past the last row counts in `UNDER_LOST` (a FAIL too).
static UNDER_GEN: AtomicUsize = AtomicUsize::new(0);
static UNDER_LOST: AtomicUsize = AtomicUsize::new(0);
/// Guards every `Who`. Taken with IRQs masked and held for a few stores, no print and no other lock inside.
static BUSY: AtomicBool = AtomicBool::new(false);

fn held<R>(f: impl FnOnce() -> R) -> R {
    crate::arch::without_interrupts(|| {
        while BUSY.compare_exchange_weak(false, true, Acquire, Relaxed).is_err() {
            core::hint::spin_loop();
        }
        let r = f();
        BUSY.store(false, Release);
        r
    })
}

fn first_time(ids: &[AtomicU64; CAP], id: u64) -> bool {
    let key = id.wrapping_add(1);
    for s in ids {
        match s.compare_exchange(0, key, AcqRel, Acquire) {
            Ok(_) => return true,
            Err(k) if k == key => return false,
            Err(_) => {}
        }
    }
    false // table full: the counts read CAP and the verdict is what it already was
}

/// The task `name`/`id` just left the core: its usable span, its guard reading (bit 0 entered, bit 1 traversed), whether
/// it has ended. Scheduler context, IRQs masked, the task's `Box` still live.
#[inline]
pub fn switched_out(name: &'static str, id: u64, usable: &[u8], guard: u32, ended: bool) {
    if guard != 0 {
        breached(name, id, usable.len(), guard);
    }
    #[cfg(feature = "witness")]
    watermark(name, usable, ended);
    #[cfg(not(feature = "witness"))]
    let _ = ended;
}

/// A task crossed its floor. `guard` bit 1 = it used the absorber up (or died in its guard page): the FAIL, said here,
/// before anything the overrun damaged can stop the machine.
#[cold]
pub fn breached(name: &'static str, id: u64, of: usize, guard: u32) {
    if ON_PURPOSE.contains(&name) {
        return;
    }
    if guard & 2 == 0 {
        if first_time(&ENTERED_IDS, id) {
            ENTERED.fetch_add(1, AcqRel);
        }
        return;
    }
    if first_time(&TRAVERSED_IDS, id) {
        held(|| {
            if TRAVERSED.fetch_add(1, AcqRel) == 0 {
                FIRST_WHO.set(name, of);
            }
        });
        say();
    }
}

#[cfg(feature = "witness")]
#[inline]
fn watermark(name: &'static str, usable: &[u8], ended: bool) {
    if name == WATCH {
        chain(name, usable);
    }
    let min = MIN.load(Relaxed);
    // The reading to beat: this name's own row if it has one, else the floor; or the minimum while that is higher.
    let row = if min >= FLOOR { None } else { UNDER.iter().find(|(w, _)| w.ptr.load(Relaxed) == name.as_ptr() as usize) };
    let line = row.map_or(FLOOR, |(_, f)| f.load(Relaxed)).max(min);
    let look = line.min(usable.len());
    if look == 0 || (!ended && read(usable, look - 1) == crate::arch::sched::STACK_POISON) {
        return;
    }
    let free = (0..look).take_while(|&i| read(usable, i) == crate::arch::sched::STACK_POISON).count();
    if free >= line || ON_PURPOSE.contains(&name) {
        return;
    }
    let first = held(|| {
        if free < MIN.load(Relaxed) {
            MIN.store(free, Relaxed);
            MIN_WHO.set(name, usable.len());
        }
        free < FLOOR && under_note(name, usable.len(), free)
    });
    if first && allow(name).is_none() {
        say(); // a task newly under the floor: the FAIL now, not at the next poll
    }
}

/// The task whose depth is being sized: each new deepest reading past 12 KiB prints the return addresses left at its low
/// end, `[stacks] chain task=<name> used=<bytes> of=<bytes> poll=<address of `poll`> ra=[..]`, deepest first: the image's
/// load offset is that address less `nm`'s (a word that is no return address may be among them).
#[cfg(feature = "witness")]
const WATCH: &str = "bg-user";
#[cfg(feature = "witness")]
static DEEPEST: AtomicUsize = AtomicUsize::new(12 * 1024);

#[cfg(feature = "witness")]
#[cold]
fn chain(name: &str, usable: &[u8]) {
    let deep = DEEPEST.load(Relaxed);
    if deep >= usable.len() || read(usable, usable.len() - deep - 1) == crate::arch::sched::STACK_POISON {
        return;
    }
    let free = (0..usable.len()).take_while(|&i| read(usable, i) == crate::arch::sched::STACK_POISON).count();
    let used = usable.len() - free;
    if used <= DEEPEST.fetch_max(used, AcqRel) {
        return;
    }
    // No allocation: scheduler context, IRQs masked, and the task that just left may hold the heap lock.
    let at = poll as *const () as usize as u64;
    let (mut ra, mut n) = ([0u64; 48], 0);
    let mut i = free.next_multiple_of(8);
    while i + 8 <= usable.len() && n < ra.len() {
        let v = (0..8).fold(0u64, |v, k| v | (read(usable, i + k) as u64) << (8 * k));
        if v.abs_diff(at) < 32 << 20 {
            ra[n] = v;
            n += 1;
        }
        i += 8;
    }
    serial_println!("[stacks] chain task={} used={} of={} poll={:#x} ra={:x?}", name, used, usable.len(), at, &ra[..n]);
}

/// Record `free` for `name` (BUSY held). `true` = a new row.
#[cfg(feature = "witness")]
fn under_note(name: &'static str, of: usize, free: usize) -> bool {
    for (w, f) in &UNDER {
        let p = w.ptr.load(Relaxed);
        if p != 0 && w.get().0 != name {
            continue;
        }
        if free < f.load(Relaxed) {
            f.store(free, Relaxed);
            w.set(name, of);
            UNDER_GEN.fetch_add(1, AcqRel);
        }
        return p == 0;
    }
    UNDER_LOST.fetch_add(1, AcqRel);
    false
}

fn allow(name: &str) -> Option<&'static str> {
    ALLOW.iter().find(|(n, _)| *n == name).map(|(_, q)| *q)
}

/// `(under with no entry, under with one)`.
fn under_counts() -> (usize, usize) {
    held(|| {
        let mut n = (UNDER_LOST.load(Relaxed), 0);
        for (w, _) in UNDER.iter().take_while(|(w, _)| w.ptr.load(Relaxed) != 0) {
            if allow(w.get().0).is_some() { n.1 += 1 } else { n.0 += 1 }
        }
        n
    })
}

#[cfg(feature = "witness")]
#[inline]
fn read(s: &[u8], i: usize) -> u8 {
    // SAFETY: a live reference; volatile because the task wrote these bytes behind the compiler's back.
    unsafe { core::ptr::read_volatile(&s[i]) }
}

static NEXT_MS: AtomicU64 = AtomicU64::new(0);
static REPEAT_MS: AtomicU64 = AtomicU64::new(0);
/// What the last line said: `(traversed, entered, min, UNDER_GEN, unguarded peak)`.
static SAID: [AtomicUsize; 5] = [const { AtomicUsize::new(usize::MAX) }; 5];

fn state() -> [usize; 5] {
    [TRAVERSED.load(Acquire) as usize, ENTERED.load(Acquire) as usize, MIN.load(Relaxed), UNDER_GEN.load(Acquire), unguarded().1]
}

/// `(now, peak)` tasks on a stack with no guard page's place below it.
#[cfg(target_arch = "aarch64")]
fn unguarded() -> (usize, usize) {
    crate::arch::kstack::unguarded()
}
#[cfg(not(target_arch = "aarch64"))]
fn unguarded() -> (usize, usize) {
    (0, 0)
}

/// `unguarded_now=<n> unguarded_peak=<n>`, or `-` where this file has no count to print.
struct Unguarded(usize);
impl core::fmt::Display for Unguarded {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        if cfg!(target_arch = "aarch64") {
            write!(f, "unguarded_now={} unguarded_peak={}", unguarded().0, self.0)
        } else {
            f.write_str("unguarded_now=- unguarded_peak=-")
        }
    }
}

/// One line. On an aarch64 machine that has stopped it goes to serial only: the panel holds the sentences for the person.
fn out(line: core::fmt::Arguments) {
    #[cfg(target_arch = "aarch64")]
    if crate::serial_ring::in_panic_mode() {
        return crate::arch::serial::wire_line(line);
    }
    serial_println!("{}", line);
}

fn say() {
    let now = state();
    let [t, e, min, _, ug] = now;
    let (u, a) = under_counts();
    let (who, of) = held(|| if t > 0 { FIRST_WHO.get() } else { MIN_WHO.get() });
    let low = held(|| MIN_WHO.get().0);
    for (s, v) in SAID.iter().zip(now) {
        s.store(v, Relaxed);
    }
    REPEAT_MS.store(crate::arch::ms().saturating_add(30_000), Relaxed);
    if min == usize::MAX {
        // No task has a reading: a build without the paint, where only the guard readings can speak.
        let word = if t == 0 && ug == 0 { "UNMEASURED" } else { "FAIL" };
        out(format_args!(":: STACKS: traversed={} entered={} floor={} under=? allowed=? {} min_headroom=? min_task=? of={} task={} -> {} ::", t, e, FLOOR, Unguarded(ug), of, who, word));
        return;
    }
    let word = if t == 0 && u == 0 && ug == 0 { "PASS" } else { "FAIL" };
    out(format_args!(":: STACKS: traversed={} entered={} floor={} under={} allowed={} {} min_headroom={} min_task={} of={} task={} -> {} ::", t, e, FLOOR, u, a, Unguarded(ug), min, low, of, who, word));
    for (w, f) in &UNDER {
        let ((name, of), free) = held(|| (w.get(), f.load(Relaxed)));
        if of == 0 {
            break;
        }
        out(format_args!("[stacks] under floor={}: task={} headroom={} of={} allow={}", FLOOR, name, free, of, allow(name).unwrap_or("NO")));
    }
}

/// `serial_ring::mirror_service`'s call on x86 and the Pi, `sched::load_witness_poll`'s on the Orin and virt (no lock held).
pub fn poll() {
    let ms = crate::arch::ms();
    if ms < NEXT_MS.load(Relaxed) {
        return;
    }
    NEXT_MS.store(ms.saturating_add(1000), Relaxed);
    let now = state();
    let red = now[0] > 0 || now[4] > 0 || under_counts().0 > 0;
    let paint = cfg!(feature = "witness");
    if !red && ((!paint && !crate::census::on(crate::census::SERIAL)) || (paint && now[2] == usize::MAX)) {
        return;
    }
    let same = SAID.iter().zip(now).all(|(s, v)| s.load(Relaxed) == v);
    if !same || (red && ms >= REPEAT_MS.load(Relaxed)) {
        say();
    }
}
