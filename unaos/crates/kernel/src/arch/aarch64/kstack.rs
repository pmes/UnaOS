// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — driver (LEDGER SR10306: the kernel's own stacks and what happens when one runs out; no preference, no store)
//! STACKGUARDPAGE (LEDGER SR10306) — kernel stacks on the aarch64 boards.
//!
//! The emergency stack: one per core, 16 KiB with 4 KiB below it. A synchronous fault taken in the kernel runs on it
//! (`exceptions::__vec_sync_el`), so a fault caused by a stack that ran out has a stack to be reported on.
//!
//! The pool: every task's kernel stack comes from [`KSTACKS`], a static area of 193 slots in six sizes. It is static so
//! that the page below each stack can be left out of the map before the map is live (`stackguard.rs`), which a heap slab
//! cannot have. A program is not started when its slot would be missing ([`program_room`]). When a kernel task finds no
//! slot its stack is a heap slab as before: the spawn is not refused, the task is
//! named, and `:: STACKS:` counts it (`unguarded_now`, `unguarded_peak`; not 0 = FAIL).
//!
//! Programs and their threads beyond the pool's [`PROGRAM`] slots have stacks of the same shape from `kstackmore.rs`, as
//! many as there is memory for.
//!
//! ```text
//! [stack] UNGUARDED task=<name> size=<bytes> now=<n> peak=<n>
//! [stack] pool slots=193 used=<n> peak=<n> programs=<peak>/128 unguarded=<n> returned=1 blame=4/4   tests stackpool
//! [stack] emerg cpu=<n> on_emerg=1 nested=1 regs=1 resumed=1            tests stackemerg, one line per core
//! [stack] OVERFLOW task=<name>:<id> stack=<lo>..<hi> size=<n> fault=<far> pc=<elr> depth=<n> via=<sync|irq|serror> cpu=<n> stopped=<n>/<n> -> machine stopped     a core's own stack: task=<boot|ap|emerg>:<core>
//! [stack] GUARD HIT slot=<task>:<id> fault=<far> pc=<elr> sp=<sp> via=<..> cpu=<n> stopped=<n>/<n> -> machine stopped     SP was not in that slot
//! [stack] EMERGENCY SPENT cpu=<n> sp=<sp> stack=<lo>..<hi> pc=<elr> fault=<far> esr=<esr> stopped=<n>/<n> -> machine stopped
//! ```

use super::kstackmore;
use super::percpu::{self, NUM_CPUS};
use super::stackguard::Guarded;
use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};

pub const PAGE: usize = 4096;

// ── The emergency stacks ─────────────────────────────────────────────────────────────────────────────────────────────

/// With its guard page 20 KiB a core: 80 KiB on the Pi and virt, 160 KiB on the Orin. The entry compares SP with the
/// stack's own bounds, so the stride need not be a power of two.
const EMERG_SIZE: usize = 16 * 1024;
static mut EMERGENCY: [Guarded<EMERG_SIZE>; NUM_CPUS] = [const { Guarded::NEW }; NUM_CPUS];

/// `(lowest address, end)` of core `cpu`'s emergency stack.
pub fn emergency_span(cpu: usize) -> (u64, u64) {
    let lo = unsafe { &raw const EMERGENCY[cpu].stack } as u64;
    (lo, lo + EMERG_SIZE as u64)
}

#[inline(always)]
fn sp_now() -> u64 {
    let sp: u64;
    unsafe { core::arch::asm!("mov {}, sp", out(reg) sp, options(nomem, nostack, preserves_flags)) };
    sp
}

fn cpu_now() -> usize {
    percpu::index_or_none()
}

/// `__vec_sync_el`'s last call on a core: the emergency stack itself is spent. SP is back at its top, `sp` is what it
/// was. A fault in here halts the core in the entry, without coming back.
#[unsafe(no_mangle)]
extern "C" fn aarch64_emergency_spent(sp: u64) -> ! {
    let (esr, elr, far) = super::exceptions::syndrome();
    let cpu = cpu_now();
    crate::serial_ring::enter_panic_mode();
    let (stopped, of) = stop_others();
    let (lo, hi) = emergency_span(cpu);
    serial_println!("[stack] EMERGENCY SPENT cpu={} sp={:#x} stack={:#x}..{:#x} pc={:#x} fault={:#x} esr={:#x} stopped={}/{} -> machine stopped", cpu, sp, lo, hi, elr, far, esr, stopped, of);
    screen(format_args!("The kernel failed while it was handling another failure."), format_args!(""));
    halt()
}

/// The words on the glass, and the same words on serial (`boot-leg.sh` looks for the first).
pub fn screen(what: core::fmt::Arguments, detail: core::fmt::Arguments) {
    use crate::video::stopscreen::{HEAD, RESTART};
    crate::video::fbcon::panic_screen(what, detail);
    serial_println!("{}", HEAD);
    serial_println!("{}", what);
    serial_println!("{}", RESTART);
}

// ── The pool ─────────────────────────────────────────────────────────────────────────────────────────────────────────
//
// A slot: [guard 4096][absorber 3584][usable N][high guard 512]. The stack a task gets is all but the guard page. A task
// that asked for less than its slot's size has its stack at the low end, against the guard.

/// Painted bytes below the usable stack, read at every switch-out: a small overrun is reported and does no damage.
pub const ABSORBER: usize = 3584;
/// Painted bytes above it: what a neighbour's overrun would cross.
pub const HIGH_GUARD: usize = 512;
pub(super) const EDGES: usize = ABSORBER + HIGH_GUARD;

/// `(usable bytes, slots)`, smallest first; 64 slots a class at most (one bitmap word each). 48 KiB is a program's kernel
/// stack, 64 a task that runs a window pass, 96 `render`, 256 the players.
const CLASSES: [(usize, usize); 7] = [(16 << 10, 32), (32 << 10, 16), (PROGRAM, 64), (PROGRAM, 64), (64 << 10, 12), (96 << 10, 3), (256 << 10, 2)];
pub const SLOTS: usize = before(CLASSES.len()).1;
/// A program's or a program thread's kernel stack. It never takes a larger slot: those are few, and the desktop's.
pub(super) const PROGRAM: usize = 48 << 10;
/// Programs at once (`wincap::proc_limit`). Their 128 slots also hold [`THREADS`] program threads, more
/// while there are fewer programs, and [`KEEP`] for the kernel's own 48 KiB tasks. After them comes `kstackmore`.
pub const PROGRAMS: usize = 64;
const KEEP: usize = 4;
const THREADS: usize = 60;
const fn stride(c: usize) -> usize {
    PAGE + CLASSES[c].0 + EDGES
}
/// Bytes and slots before class `c`.
const fn before(c: usize) -> (usize, usize) {
    let (mut b, mut n, mut i) = (0, 0, 0);
    while i < c {
        b += stride(i) * CLASSES[i].1;
        n += CLASSES[i].1;
        i += 1;
    }
    (b, n)
}
const POOL_BYTES: usize = before(CLASSES.len()).0;
const _: () = assert!(EDGES == PAGE && POOL_BYTES == 10280 << 10 && SLOTS == 193 && of_size(PROGRAM) == PROGRAMS + THREADS + KEEP);
/// Slots of `size` bytes, over every class of that size.
const fn of_size(size: usize) -> usize {
    let (mut n, mut i) = (0, 0);
    while i < CLASSES.len() {
        if CLASSES[i].0 == size {
            n += CLASSES[i].1;
        }
        i += 1;
    }
    n
}

/// On the Pi it is a section of its own after `__bss_end` (pi-baremetal.ld): `_start` clears .bss with the caches off, and
/// a slot is filled when it is handed out.
#[repr(C, align(4096))]
struct Pool([u8; POOL_BYTES]);
#[cfg_attr(feature = "baremetal", unsafe(link_section = ".kstacks"))]
static mut KSTACKS: Pool = Pool([0; POOL_BYTES]);

/// Taken slots, one word per class.
static TAKEN: [AtomicU64; CLASSES.len()] = [const { AtomicU64::new(0) }; CLASSES.len()];
static USED: AtomicU32 = AtomicU32::new(0);
static USED_PEAK: AtomicU32 = AtomicU32::new(0);
static PROGRAM_PEAK: AtomicUsize = AtomicUsize::new(0);
static UNGUARDED: AtomicUsize = AtomicUsize::new(0);
static UNGUARDED_PEAK: AtomicUsize = AtomicUsize::new(0);

/// Whose stack a slot is. Written by the task that spawns, before the new task can run.
pub(super) struct Owner {
    ptr: AtomicUsize,
    len: AtomicUsize,
    pub(super) id: AtomicU64,
    usable: AtomicUsize,
}
impl Owner {
    pub(super) const NOBODY: Owner = Owner { ptr: AtomicUsize::new(0), len: AtomicUsize::new(0), id: AtomicU64::new(0), usable: AtomicUsize::new(0) };
    pub(super) fn begin(&self, name: &'static str, usable: usize) {
        self.ptr.store(name.as_ptr() as usize, Relaxed);
        self.len.store(name.len(), Relaxed);
        self.id.store(0, Relaxed);
        self.usable.store(usable, Release);
    }
    pub(super) fn end(&self) {
        self.usable.store(0, Relaxed);
    }
    /// The task's name, its id, its stack's usable bytes (0 = nobody's).
    pub(super) fn who(&self) -> (&'static str, u64, usize) {
        let (usable, p) = (self.usable.load(Acquire), self.ptr.load(Relaxed));
        let name = if usable == 0 || p == 0 {
            "nobody"
        } else {
            // SAFETY: pointer and length of one `&'static str`, stored before `usable`, by the only owner of the slot.
            unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(p as *const u8, self.len.load(Relaxed))) }
        };
        (name, self.id.load(Relaxed), usable)
    }
}
static OWNER: [Owner; SLOTS] = [const { Owner::NOBODY }; SLOTS];

/// The address of slot `i` of class `c`: its guard page.
fn slot_at(c: usize, i: usize) -> usize {
    (&raw const KSTACKS) as usize + before(c).0 + i * stride(c)
}

/// The guard page of every slot, taken or free.
pub fn each_guard(mut f: impl FnMut(u64)) {
    for c in 0..CLASSES.len() {
        for i in 0..CLASSES[c].1 {
            f(slot_at(c, i) as u64);
        }
    }
}

/// `(tasks on a stack with no guard page below it now, the most at once)`.
pub fn unguarded() -> (usize, usize) {
    (UNGUARDED.load(Relaxed), UNGUARDED_PEAK.load(Relaxed))
}

/// 48 KiB slots taken.
fn programs() -> usize {
    (0..CLASSES.len()).filter(|&c| CLASSES[c].0 == PROGRAM).map(|c| TAKEN[c].load(Relaxed).count_ones() as usize).sum()
}

/// A slot is left for one more program, or, with `thread`, for one more thread of a program.
pub fn program_room(thread: bool) -> bool {
    programs() + if thread { 0 } else { KEEP } < of_size(PROGRAM) || kstackmore::room(KEEP)
}

const HEAP: usize = usize::MAX;
/// One of `kstackmore`'s.
const MORE: usize = usize::MAX - 1;

/// One task's kernel stack: absorber, usable bytes, high guard. Derefs to all of it; dropping it gives it back.
pub struct KStack {
    ptr: *mut u8,
    len: usize,
    /// Class and index in it, or `(HEAP, _)`, `(MORE, _)`.
    class: usize,
    index: usize,
}
// SAFETY: the memory is this value's alone, wherever the task that owns it goes.
unsafe impl Send for KStack {}

impl KStack {
    /// A stack with `bytes` usable, painted (`witness`) or zeroed, for the task `name`. Never refused.
    pub fn new(name: &'static str, bytes: usize) -> KStack {
        let len = bytes + EDGES;
        let slot = (0..CLASSES.len()).filter(|&c| bytes <= CLASSES[c].0 && (bytes != PROGRAM || CLASSES[c].0 == PROGRAM)).find_map(|c| take(c).map(|i| (c, i)));
        let mut s = match slot {
            Some((class, index)) => {
                OWNER[before(class).1 + index].begin(name, bytes);
                USED_PEAK.fetch_max(USED.fetch_add(1, Relaxed) + 1, Relaxed);
                if CLASSES[class].0 == PROGRAM {
                    PROGRAM_PEAK.fetch_max(programs(), Relaxed);
                }
                KStack { ptr: (slot_at(class, index) + PAGE) as *mut u8, len, class, index }
            }
            None if bytes <= PROGRAM && let Some(ptr) = kstackmore::take(name, bytes) => KStack { ptr, len, class: MORE, index: 0 },
            None => {
                let ptr = Box::into_raw(alloc::vec![0u8; len].into_boxed_slice()) as *mut u8;
                let now = UNGUARDED.fetch_add(1, Relaxed) + 1;
                let peak = UNGUARDED_PEAK.fetch_max(now, Relaxed).max(now);
                serial_println!("[stack] UNGUARDED task={} size={} now={} peak={}", name, bytes, now, peak);
                KStack { ptr, len, class: HEAP, index: 0 }
            }
        };
        #[cfg(feature = "witness")]
        s.fill(super::sched::STACK_POISON);
        #[cfg(not(feature = "witness"))]
        s.fill(0);
        s
    }

    /// The task's id, once it has one.
    pub fn own(&self, id: u64) {
        match self.class {
            HEAP => {}
            MORE => kstackmore::own(self.ptr, id),
            c => OWNER[before(c).1 + self.index].id.store(id, Relaxed),
        }
    }
}

/// Claim a free slot of class `c`.
fn take(c: usize) -> Option<usize> {
    let all = u64::MAX >> (64 - CLASSES[c].1);
    let mut was = TAKEN[c].load(Relaxed);
    loop {
        let free = !was & all;
        if free == 0 {
            return None;
        }
        let i = free.trailing_zeros() as usize;
        match TAKEN[c].compare_exchange_weak(was, was | 1 << i, Acquire, Relaxed) {
            Ok(_) => return Some(i),
            Err(now) => was = now,
        }
    }
}

impl core::ops::Deref for KStack {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: `len` initialised bytes (filled by `new`) that this value owns.
        unsafe { core::slice::from_raw_parts(self.ptr, self.len) }
    }
}
impl core::ops::DerefMut for KStack {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, and `&mut self` is the only reference.
        unsafe { core::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}
impl Drop for KStack {
    fn drop(&mut self) {
        if self.class == HEAP {
            // SAFETY: `new` leaked exactly this box.
            drop(unsafe { Box::from_raw(core::ptr::slice_from_raw_parts_mut(self.ptr, self.len)) });
            UNGUARDED.fetch_sub(1, Relaxed);
            return;
        }
        if self.class == MORE {
            kstackmore::give(self.ptr);
            return;
        }
        OWNER[before(self.class).1 + self.index].end();
        USED.fetch_sub(1, Relaxed);
        TAKEN[self.class].fetch_and(!(1 << self.index), Release);
    }
}

/// `tests stackpool`: one stack of each size, taken and given back; each lies in its own slot, page-aligned. And whom an
/// overrun report would name (`blame`): the task for an SP in its guard page or its stack, nobody for one elsewhere or
/// for a free slot.
fn pool_fixture() {
    const ID: u64 = u64::MAX;
    let (mut placed, mut back) = (0, 0);
    for (size, _) in CLASSES.iter() {
        let s = KStack::new("stackpool", *size);
        s.own(ID);
        let (class, index, at) = (s.class, s.index, s.as_ptr() as usize);
        if class == MORE {
            drop(s);
            continue; // the pool's slots of this size are out: not this fixture's to judge, and `placed` says so
        }
        placed += (class != HEAP && CLASSES[class].0 >= *size && (*size != PROGRAM || CLASSES[class].0 == PROGRAM) && at % PAGE == 0 && at == slot_at(class, index) + PAGE) as usize;
        drop(s);
        if class != HEAP {
            // Free, or already someone else's.
            let o = &OWNER[before(class).1 + index];
            back += (TAKEN[class].load(Acquire) >> index & 1 == 0 || o.id.load(Relaxed) != ID) as usize;
        }
    }
    let slot = |hi| Hit { name: "", id: 0, core: false, guard: 0x10_0000 - (ABSORBER + PAGE) as u64, lo: 0x10_0000, hi };
    let (s, free) = (slot(0x10_4000), slot(0x10_0000));
    let blame = [ran_out(&s, s.guard + 8), ran_out(&s, s.hi - 64), !ran_out(&s, s.guard - 16), !ran_out(&free, free.lo)].iter().filter(|&&b| b).count();
    let n = CLASSES.len();
    let (_, peak) = unguarded();
    serial_println!("[stack] pool slots={} used={} peak={} programs={}/{} unguarded={} returned={} blame={}/4", SLOTS, USED.load(Relaxed), USED_PEAK.load(Relaxed), PROGRAM_PEAK.load(Relaxed), of_size(PROGRAM), peak, (back == n) as u32, blame);
    serial_println!(":: STACKPOOL: placed={}/{} returned={}/{} peak={}/{} programs={}/{} unguarded_peak={} -> {} ::", placed, n, back, n, USED_PEAK.load(Relaxed), SLOTS, PROGRAM_PEAK.load(Relaxed), of_size(PROGRAM), peak, if placed == n && back == n && peak == 0 && blame == 4 { "PASS" } else { "FAIL" });
}

// ── Stopping the machine ─────────────────────────────────────────────────────────────────────────────────────────────

/// The core that stopped the machine, +1.
static STOP: AtomicU32 = AtomicU32::new(0);
static PARKED: AtomicU32 = AtomicU32::new(0);

/// Interrupts masked, for good.
pub fn halt() -> ! {
    unsafe { core::arch::asm!("msr daifset, #0xf", options(nomem, nostack, preserves_flags)) };
    loop {
        unsafe { core::arch::asm!("wfe", options(nomem, nostack, preserves_flags)) };
    }
}

/// Every interrupt and every dispatch pass asks. One relaxed load while nothing has stopped the machine.
#[inline(always)]
pub fn park_if_stopped() {
    let by = STOP.load(Relaxed);
    if by != 0 {
        park(by);
    }
}

#[cold]
fn park(by: u32) {
    let me = cpu_now() as u32;
    if by != me + 1 {
        PARKED.fetch_or(1 << (me & 31), AcqRel);
        halt();
    }
}

/// A kernel fault or a panic: this core takes no more interrupts, the others stop. Before a word is painted, so no other
/// core draws over it, and none goes on writing to a disk. The caller ends in [`halt`].
pub fn stop_machine(cause: &str) {
    unsafe { core::arch::asm!("msr daifset, #0xf", options(nomem, nostack, preserves_flags)) };
    crate::serial_ring::enter_panic_mode();
    let (stopped, of) = stop_others();
    serial_println!("[stop] cause={} cpu={} stopped={}/{} -> machine stopped", cause, cpu_now(), stopped, of);
}

/// Stop the other cores that run tasks: an SGI each and up to 100 ms for them to park. `(parked, asked)`. A core that runs
/// with interrupts masked, or gets none (QEMU raspi4b), parks at its next dispatch pass, inside that time or after it; one
/// that has not parked in time is named. Core 0 is asked even where it is not `dispatches` (the Orin's and virt's own loop).
/// Two cores that fail at once: the second one parks here and only the first reports.
fn stop_others() -> (u32, u32) {
    let me = cpu_now();
    if let Err(by) = STOP.compare_exchange(0, me as u32 + 1, AcqRel, Acquire) {
        park(by);
    }
    let mut asked = 0u32;
    for c in (0..NUM_CPUS).filter(|&c| c != me && (super::sched::dispatches(c) || c == 0 && me < NUM_CPUS)) {
        asked |= 1 << c;
        #[cfg(feature = "baremetal")]
        super::gic::send_sgi(c, super::smp::IPI_RESCHED);
        #[cfg(not(feature = "pi"))]
        super::gic::send_sgi(super::smp_virt::sgi_target_for_index(c), 0);
    }
    let until = super::timer::cntpct().saturating_add(super::timer::cntfrq() / 10);
    while PARKED.load(Acquire) & asked != asked && super::timer::cntpct() < until {
        core::hint::spin_loop();
    }
    let parked = PARKED.load(Acquire) & asked;
    for c in (0..NUM_CPUS).filter(|c| (asked & !parked) >> c & 1 != 0) {
        serial_println!("[stop] cpu={} did not stop in 100 ms: it may run on until its next interrupt or task switch", c);
    }
    (parked.count_ones(), asked.count_ones())
}

// ── The overrun report ───────────────────────────────────────────────────────────────────────────────────────────────

/// A stack: whose it is, its guard page, its lowest usable byte and its end.
struct Hit {
    name: &'static str,
    /// The task's id, or the core whose own stack it is.
    id: u64,
    core: bool,
    guard: u64,
    lo: u64,
    hi: u64,
}

/// The stack whose guard page holds `addr`.
fn guard_of(addr: u64) -> Option<Hit> {
    if let Some((name, id, guard, hi)) = super::stackguard::core_guard_of(addr) {
        return Some(Hit { name, id, core: true, guard, lo: guard + PAGE as u64, hi });
    }
    if let Some(((name, id, usable), guard)) = kstackmore::at(addr as usize) {
        let lo = (guard + PAGE + ABSORBER) as u64;
        return ((addr as usize) < guard + PAGE).then_some(Hit { name, id, core: false, guard: guard as u64, lo, hi: lo + usable as u64 });
    }
    let off = (addr as usize).checked_sub((&raw const KSTACKS) as usize).filter(|&o| o < POOL_BYTES)?;
    let c = (0..CLASSES.len()).rfind(|&c| off >= before(c).0)?;
    let rel = off - before(c).0;
    let i = rel / stride(c);
    if rel % stride(c) >= PAGE {
        return None;
    }
    let (name, id, usable) = OWNER[before(c).1 + i].who();
    let guard = slot_at(c, i) as u64;
    let lo = guard + (PAGE + ABSORBER) as u64;
    Some(Hit { name, id, core: false, guard, lo, hi: lo + usable as u64 })
}

/// The guard page of the running task's stack, if it is a slot of the pool. Interrupts masked.
pub fn own_guard() -> Option<u64> {
    let (lo, _) = super::sched::current_stack_bounds()?;
    guard_of(lo - (ABSORBER + PAGE) as u64).map(|h| h.guard)
}

/// `aarch64_fault_handler`'s question about every fault that is not healed: was it a kernel stack that ran out? If so this
/// does not return: a kernel task cannot be unwound (it may hold any lock), so the machine stops, and says whose stack.
/// `sp` is the interrupted stack pointer: a stray pointer can hit the guard page of a task that did nothing.
pub fn overrun(esr: u64, pc: u64, far: u64, sp: u64) {
    let ec = esr >> 26 & 0x3F;
    // A data abort in the kernel, with a valid FAR (ISS.FnV, bit 10).
    if ec == 0x25 && esr >> 10 & 1 == 0 {
        if let Some(hit) = guard_of(far) {
            stop_for(hit, pc, far, sp, super::exceptions::fault_via(pc));
            halt();
        }
    }
}

/// Did this stack run out, with SP at `sp`? Only if SP is in it, its guard page and absorber included, and it is
/// someone's. A frame larger than both puts SP in the stack below: then no name is certain.
fn ran_out(h: &Hit, sp: u64) -> bool {
    h.hi > h.lo && (h.guard..=h.hi).contains(&sp)
}

fn stop_for(h: Hit, pc: u64, far: u64, sp: u64, via: &str) {
    crate::serial_ring::enter_panic_mode(); // before the first line: the task may have died holding the serial lock
    let (stopped, of) = stop_others();
    let Hit { name, id, lo, hi, .. } = h;
    if !ran_out(&h, sp) {
        serial_println!("[stack] GUARD HIT slot={}:{} fault={:#x} pc={:#x} sp={:#x} via={} cpu={} stopped={}/{} -> machine stopped", name, id, far, pc, sp, via, cpu_now(), stopped, of);
        screen(format_args!("The kernel reached into memory it must not use."), format_args!(""));
        return;
    }
    serial_println!("[stack] OVERFLOW task={}:{} stack={:#x}..{:#x} size={} fault={:#x} pc={:#x} depth={} via={} cpu={} stopped={}/{} -> machine stopped", name, id, lo, hi, hi - lo, far, pc, hi.wrapping_sub(far), via, cpu_now(), stopped, of);
    if h.core {
        screen(format_args!("The kernel ran past the end of its own stack on core {}.", id), format_args!(""));
    } else {
        screen(format_args!("The kernel task \"{}\" ran past the end of its stack.", name), format_args!(""));
    }
    // Last, and on serial only (`stacks::out`). It takes a lock the task may have died holding; the screen is up by then.
    crate::stacks::breached(name, id, (hi - lo) as usize, 3);
}

// ── tests stackemerg, tests stackstop, tests kfault ───────────────────────────────────────────────────────────────────────────────

/// The fixtures' breakpoints: the outer one, the one taken inside its handler, and the one that runs the stack out.
const BRK_OUTER: u64 = 0x5E01;
const BRK_NESTED: u64 = 0x5E02;
const BRK_SPEND: u64 = 0x5E03;

/// What the handler saw, per core: bit 0 the outer fault ran on the emergency stack with the interrupted SP in hand,
/// bit 1 the nested one did too, below the outer frame.
static SEEN: [AtomicU32; NUM_CPUS] = [const { AtomicU32::new(0) }; NUM_CPUS];
static OUTER_AT: [AtomicU64; NUM_CPUS] = [const { AtomicU64::new(0) }; NUM_CPUS];

/// `aarch64_fault_handler`'s question about a breakpoint. `true` = it was a fixture's, and ELR is moved past it.
pub fn probe_hit(imm: u64, sp: u64, frame: *mut u64) -> bool {
    if !(BRK_OUTER..=BRK_SPEND).contains(&imm) || frame.is_null() {
        return false;
    }
    let cpu = cpu_now();
    let (lo, hi) = emergency_span(cpu);
    let on = (lo..hi).contains(&sp_now());
    match imm {
        BRK_OUTER => {
            OUTER_AT[cpu].store(frame as u64, Relaxed);
            if on && !(lo..=hi).contains(&sp) && percpu::this_cpu().emerg.depth.load(Relaxed) == 1 {
                SEEN[cpu].fetch_or(1, Relaxed);
            }
            unsafe { core::arch::asm!("brk #0x5e02") };
        }
        BRK_NESTED => {
            let below = (frame as u64) < OUTER_AT[cpu].load(Relaxed);
            if on && below && (lo..hi).contains(&sp) && percpu::this_cpu().emerg.depth.load(Relaxed) == 2 {
                SEEN[cpu].fetch_or(2, Relaxed);
            }
        }
        _ => unsafe {
            // SP to where the next push would leave the stack, and a fault there.
            core::arch::asm!("mov sp, {}", "brk #0x5e02", "b .", in(reg) lo + 512, options(noreturn));
        },
    }
    // SAFETY: the entry's own frame, on this stack; word 0 is the ELR it reloads.
    unsafe { *frame += 4 };
    true
}

// Known values in x0-x17, v0, v31, SP and NZCV across the breakpoint. Returns 0 if all of them came back and TPIDRRO_EL0
// reads 0.
core::arch::global_asm!(
    r#"
    .section .text.__stack_emerg_probe, "ax", %progbits
    .globl __stack_emerg_probe
__stack_emerg_probe:
    stp   x29, x30, [sp, #-48]!
    stp   x20, x21, [sp, #16]
    str   x22, [sp, #32]
    .irp r,0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17
    mov   x\r, #(\r * 257 + 11)
    .endr
    movi  v0.16b, #0x3c
    movi  v31.16b, #0x5a
    mov   x22, sp
    cmp   xzr, xzr
    brk   #0x5e01
    cset  x21, ne
    .irp r,0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17
    mov   x20, #(\r * 257 + 11)
    eor   x20, x20, x\r
    orr   x21, x21, x20
    .endr
    mov   x20, sp
    eor   x20, x20, x22
    orr   x21, x21, x20
    movi  v1.16b, #0x3c
    movi  v30.16b, #0x5a
    eor   v1.16b, v1.16b, v0.16b
    eor   v30.16b, v30.16b, v31.16b
    orr   v1.16b, v1.16b, v30.16b
    umov  x20, v1.d[0]
    orr   x21, x21, x20
    umov  x20, v1.d[1]
    orr   x21, x21, x20
    mrs   x20, TPIDRRO_EL0
    orr   x21, x21, x20
    mov   x0, x21
    ldr   x22, [sp, #32]
    ldp   x20, x21, [sp, #16]
    ldp   x29, x30, [sp], #48
    ret
    .section .text
"#
);
unsafe extern "C" {
    fn __stack_emerg_probe() -> u64;
}

/// Per core: 0 not run, else bit 0 set + bit 1 the registers came back.
static DONE: [AtomicU32; NUM_CPUS] = [const { AtomicU32::new(0) }; NUM_CPUS];

fn probe_here(_: usize) {
    // Masked, so the task stays on this core from the first line to the last.
    crate::arch::without_interrupts(|| {
        let cpu = cpu_now();
        SEEN[cpu].store(0, Relaxed);
        let ok = unsafe { __stack_emerg_probe() } == 0;
        let back = percpu::this_cpu().emerg.depth.load(Relaxed) == 0;
        DONE[cpu].store(1 | (ok as u32) << 1 | (back as u32) << 2, Release);
    });
}

/// Run `f` on this core and on every other that dispatches, until each has set its word of `done` or 3 s are over. The
/// cores asked, one bit each.
pub fn on_every_core(name: &'static str, f: fn(usize), done: &[AtomicU32; NUM_CPUS]) -> u32 {
    let here = cpu_now();
    for d in done {
        d.store(0, Relaxed);
    }
    f(0);
    let mut want = 1u32 << here;
    for c in (0..NUM_CPUS).filter(|&c| c != here && super::sched::dispatches(c)) {
        want |= 1 << c;
        super::sched::spawn(name, f, 0, c);
    }
    let t0 = crate::arch::ms();
    while (0..NUM_CPUS).any(|c| want >> c & 1 != 0 && done[c].load(Acquire) == 0) && crate::arch::ms().wrapping_sub(t0) < 3000 {
        super::sched::yield_now();
    }
    want
}

/// `tests stackemerg`: a marked breakpoint on every dispatching core, and one more inside its handler. The outer one must
/// run on the emergency stack, the nested one below it on the same stack, and the interrupted code must go on unchanged.
fn emerg_fixture() {
    let want = on_every_core("stackemerg", probe_here, &DONE);
    let mut good = 0;
    for c in (0..NUM_CPUS).filter(|c| want >> c & 1 != 0) {
        let (d, s) = (DONE[c].load(Acquire), SEEN[c].load(Relaxed));
        if d == 0 {
            serial_println!("[stack] emerg cpu={} did not answer in 3000 ms", c);
            continue;
        }
        serial_println!("[stack] emerg cpu={} on_emerg={} nested={} regs={} resumed={}", c, s & 1, s >> 1 & 1, d >> 1 & 1, d >> 2 & 1);
        good += (d == 7 && s == 3) as u32;
    }
    let of = want.count_ones();
    serial_println!(":: STACKEMERG: cores={} good={} -> {} ::", of, good, if good == of { "PASS" } else { "FAIL" });
}

/// `tests stackstop now`: the task `sg-scratch` calls itself until it runs into its guard page, and the machine stops.
/// `irq`: the same with an interrupt that finds no room. `emergency`: this core's emergency stack is run out. Only when
/// typed with the word: a boot battery and a bare `tests` pass none.
fn stop_fixture() {
    let word = crate::tests::arg();
    let how = match word.as_deref() {
        Some("now") => 0,
        Some("irq") => 1,
        Some("emergency") => 2,
        _ => 3,
    };
    if cfg!(feature = "tests-at-boot") || how == 3 {
        serial_println!("[stack] stackstop: not run. `tests stackstop now` runs it (or `irq`, `emergency`), and it stops the machine.");
        return;
    }
    serial_println!("[stack] stackstop: the machine stops here");
    if how == 2 {
        unsafe { core::arch::asm!("brk #0x5e03") };
        return;
    }
    super::sched::spawn("sg-scratch", super::stackguard::scratch, how, cpu_now());
    let t0 = crate::arch::ms();
    while crate::arch::ms().wrapping_sub(t0) < 5000 {
        super::sched::yield_now();
    }
    serial_println!("[stack] stackstop: the machine did not stop");
}

/// `tests kfault now`: stops the machine with a read of an address nothing maps. Typed only, like `stackstop`.
fn kfault_fixture() {
    if cfg!(feature = "tests-at-boot") || crate::tests::arg().as_deref() != Some("now") {
        serial_println!("[stop] kfault: not run. `tests kfault now` runs it, and it stops the machine.");
        return;
    }
    serial_println!("[stop] kfault: the machine stops here");
    // SAFETY: not safe on purpose. Beyond the kernel map's input range, so the read faults and touches nothing.
    unsafe { core::arch::asm!("ldr {0}, [{0}]", inout(reg) 1u64 << 47 => _, options(nostack, readonly)) };
    serial_println!("[stop] kfault: the read did not fault");
}

/// Register the fixtures once.
pub fn ensure() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, AcqRel) {
        crate::tests::register("stackemerg", emerg_fixture);
        crate::tests::register("stackpool", pool_fixture);
        crate::tests::register("stackstop", stop_fixture);
        crate::tests::register("kfault", kfault_fixture);
        super::stackguard::ensure();
    }
}
