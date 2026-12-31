// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A scheduler of one core for the host tests. What it keeps of the kernel's: a task that ends never comes back to its stack, so
//! nothing on that stack is dropped ([`on_stack`], [`exit`]); a task asked to end is gone only after the others have run ([`tick`]).

use core::cell::Cell;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::Arc;

static PASS: AtomicU64 = AtomicU64::new(1);
/// The others have run once: who was asked to end before is gone.
pub fn tick() { PASS.fetch_add(1, SeqCst); }

/// The address of the one kill switch whose task is in a call that takes its time: it does not go, though it is asked to.
pub static IN_A_CALL: AtomicU64 = AtomicU64::new(0);

pub struct KillSwitch { asked: AtomicU64, gone: AtomicBool, left: AtomicBool }
impl KillSwitch {
    pub fn new() -> Self { KillSwitch { asked: AtomicU64::new(0), gone: AtomicBool::new(false), left: AtomicBool::new(false) } }
    pub fn request(&self) { let _ = self.asked.compare_exchange(0, PASS.load(SeqCst), SeqCst, SeqCst); }
    pub fn is_requested(&self) -> bool { self.asked.load(SeqCst) != 0 }
    pub fn is_gone(&self) -> bool { self.is_reaped() || self.left.load(SeqCst) }
    pub fn is_reaped(&self) -> bool { self.gone.load(SeqCst) || (IN_A_CALL.load(SeqCst) != self as *const _ as u64 && self.is_requested() && self.asked.load(SeqCst) < PASS.load(SeqCst)) }
}

#[derive(Clone, Copy)]
pub struct Task { pub id: u64, pub cr3: u64, pub kill: *const KillSwitch, /// On a stack of its own, which it may abandon.
    pub own: bool }
thread_local! { static CUR: Cell<Option<Task>> = const { Cell::new(None) }; }

pub fn current() -> Option<Task> { CUR.with(|c| c.get()) }
pub fn set_current(t: Option<Task>) -> Option<Task> { CUR.with(|c| c.replace(t)) }
pub fn current_id() -> Option<u64> { current().map(|t| t.id) }
pub fn current_name() -> Option<&'static str> { current().map(|_| "linuxabi") }
pub fn current_user_cr3() -> Option<u64> { current().map(|t| t.cr3) }
// SAFETY (both): a switch outlives the task that has it: the test holds the process, or `spawn` leaked a count of it.
pub fn current_kill_armed() -> bool { current().is_some_and(|t| unsafe { (*t.kill).is_requested() }) }
pub fn kill_check_current() {
    if let Some(t) = current().filter(|t| t.own && unsafe { (*t.kill).is_requested() }) {
        unsafe { (*t.kill).gone.store(true, SeqCst) };
        crate::parktab::dead(t.id); // `reap_killed`
        exit()
    }
}
/// What the other tasks do at the next yield.
pub static YIELD: std::sync::Mutex<Option<fn()>> = std::sync::Mutex::new(None);
pub fn yield_now() {
    let h = YIELD.lock().unwrap().take();
    if let Some(f) = h { f() }
    kill_check_current()
}
pub fn sleep_ticks(_: u64) {}

static NEXT: AtomicU64 = AtomicU64::new(100);
/// The task made last.
pub static SPAWNED: std::sync::Mutex<Option<(u64, u64, Arc<KillSwitch>)>> = std::sync::Mutex::new(None);
/// Set: what the maker does after the start of the task finds the heap as it was before.
pub static DRY_AFTER: AtomicBool = AtomicBool::new(false);
pub fn spawn_user_preemptible(_: &'static str, _: u64, _: u64, _: usize, cr3: u64, kill: Arc<KillSwitch>) -> u64 {
    if !DRY_AFTER.load(SeqCst) { crate::LEFT.store(usize::MAX, SeqCst) } // the kernel's own takes a stack here, and has no way to say no
    let id = NEXT.fetch_add(1, SeqCst);
    *SPAWNED.lock().unwrap() = Some((id, cr3, kill));
    id
}

unsafe extern "C" {
    fn pthread_create(t: *mut usize, a: *const c_void, f: extern "C" fn(*mut c_void) -> *mut c_void, arg: *mut c_void) -> i32;
    fn pthread_join(t: usize, r: *mut *mut c_void) -> i32;
    fn syscall(n: i64, ...) -> i64;
}

/// The task ends here. Its stack is given back as it is: no destructor of it runs, as in the kernel (`sched::exit`, `reap_killed`).
pub fn exit() -> ! {
    // SAFETY: a switch outlives the task that has it.
    if let Some(t) = current() { unsafe { (*t.kill).left.store(true, SeqCst) } }
    // SAFETY: the bare `exit` of this one thread; `on_stack` waits for it.
    unsafe { syscall(60, 0i64) };
    unreachable!()
}

struct Job { t: Task, f: fn(u64), a: u64 }
extern "C" fn enter(j: *mut c_void) -> *mut c_void {
    // SAFETY: `on_stack` holds the job until this thread is gone.
    let j = unsafe { &*(j as *const Job) };
    set_current(Some(j.t));
    (j.f)(j.a);
    core::ptr::null_mut()
}
/// Run `f(a)` as task `t` on a stack of its own, to its end.
pub fn on_stack(t: Task, f: fn(u64), a: u64) {
    let j = Job { t: Task { own: true, ..t }, f, a };
    let mut h = 0usize;
    // SAFETY: `j` lives until the join returns.
    unsafe {
        assert_eq!(pthread_create(&mut h, core::ptr::null(), enter, &j as *const Job as *mut c_void), 0);
        assert_eq!(pthread_join(h, core::ptr::null_mut()), 0);
    }
}
