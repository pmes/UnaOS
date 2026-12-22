// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — driver (LEDGER SR10277: the kernel-stack verdict over both schedulers' guard readings; no preference, no store)
//! STACKFIX (LEDGER SR10277) — the kernel-stack verdict: one line a lane can REQUIRE, so a task that runs past its stack
//! can never pass as a printed remark again.
//!
//! ```text
//! :: STACKS: traversed=0 entered=0 min_headroom=9312 of=16384 task=shell-run -> PASS ::
//! ```
//!
//! `traversed` = tasks that used up the whole absorber below their stack (aarch64 `STACK_REDZONE`, 1 KiB; x86
//! `STACK_GUARD`'s mapped part, or a guard-page death): FAIL, and `task=` names the first of them. `entered` = tasks that
//! crossed their floor and were absorbed: a sizing alarm, not a FAIL. `min_headroom` = the fewest never-touched bytes any
//! task has left so far, read off the `witness` paint (`?` without it). `task=` / `of=` are that task and its usable stack
//! on a PASS, the first traverser and its stack on a FAIL (whose `min_headroom` is still the lowest of any task).
//!
//! Both schedulers call [`switched_out`] on the task that just left the core, beside the guard reading they already take.
//! Its cost is one byte read per switch: the byte a task must have touched to beat the minimum. Only a task that did is
//! scanned, and each scan lowers the minimum. A frame may skip that one byte (an unwritten local array), so a task's end
//! scans it whole. The verdict prints at once on a traversal; [`poll`] prints it when it changes (once a second at most,
//! with the serial census, `mirror_service`) and repeats a FAIL every 30 s whatever the census says.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};

/// Fixture tasks that run into their guard page on purpose (x86 `stackguard::scratch_deep`'s callers): not a finding.
const ON_PURPOSE: [&str; 5] = ["sg-scratch", "lockreg-guard", "lockreg-bind", "unafslock-death", "pumpdeath-die"];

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
/// Guards the two `Who`s. Taken with IRQs masked and held for a few stores, no print and no other lock inside.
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
    let min = MIN.load(Relaxed);
    let look = min.min(usable.len());
    if look == 0 || (!ended && read(usable, look - 1) == crate::arch::sched::STACK_POISON) {
        return;
    }
    let free = (0..look).take_while(|&i| read(usable, i) == crate::arch::sched::STACK_POISON).count();
    if free >= min || ON_PURPOSE.contains(&name) {
        return;
    }
    held(|| {
        if free < MIN.load(Relaxed) {
            MIN.store(free, Relaxed);
            MIN_WHO.set(name, usable.len());
        }
    });
}

#[cfg(feature = "witness")]
#[inline]
fn read(s: &[u8], i: usize) -> u8 {
    // SAFETY: a live reference; volatile because the task wrote these bytes behind the compiler's back.
    unsafe { core::ptr::read_volatile(&s[i]) }
}

static NEXT_MS: AtomicU64 = AtomicU64::new(0);
static REPEAT_MS: AtomicU64 = AtomicU64::new(0);
/// What the last line said: `(traversed, entered, min)`.
static SAID: [AtomicUsize; 3] = [const { AtomicUsize::new(usize::MAX) }; 3];

fn say() {
    let (t, e, min, (who, of)) = held(|| {
        let t = TRAVERSED.load(Acquire);
        (t, ENTERED.load(Acquire), MIN.load(Relaxed), if t > 0 { FIRST_WHO.get() } else { MIN_WHO.get() })
    });
    for (s, v) in SAID.iter().zip([t as usize, e as usize, min]) {
        s.store(v, Relaxed);
    }
    REPEAT_MS.store(crate::arch::ms().saturating_add(30_000), Relaxed);
    let word = if t == 0 { "PASS" } else { "FAIL" };
    if min == usize::MAX {
        serial_println!(":: STACKS: traversed={} entered={} min_headroom=? of={} task={} -> {} ::", t, e, of, who, word);
    } else {
        serial_println!(":: STACKS: traversed={} entered={} min_headroom={} of={} task={} -> {} ::", t, e, min, of, who, word);
    }
}

/// `serial_ring::mirror_service`'s call (both arches; unmasked, no lock held).
pub fn poll() {
    let now = crate::arch::ms();
    if now < NEXT_MS.load(Relaxed) {
        return;
    }
    NEXT_MS.store(now.saturating_add(1000), Relaxed);
    let (t, e, min) = (TRAVERSED.load(Acquire), ENTERED.load(Acquire), MIN.load(Relaxed));
    if t == 0 && (!crate::census::on(crate::census::SERIAL) || (cfg!(feature = "witness") && min == usize::MAX)) {
        return;
    }
    let same = SAID.iter().zip([t as usize, e as usize, min]).all(|(s, v)| s.load(Relaxed) == v);
    if !same || (t > 0 && now >= REPEAT_MS.load(Relaxed)) {
        say();
    }
}
