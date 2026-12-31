#![allow(unused, dead_code, static_mut_refs)]
extern crate alloc;
#[macro_use] mod mac { #[macro_export] macro_rules! serial_println { ($($t:tt)*) => { if $crate::LOUD.load(core::sync::atomic::Ordering::Relaxed) { println!("      serial: {}", format!($($t)*)) } } } #[macro_export] macro_rules! bootlog_println { ($($t:tt)*) => { println!($($t)*) } } }
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
pub static LOUD: AtomicBool = AtomicBool::new(true);
/// The top table of the running program, 0 = the kernel.
pub static CUR: AtomicU64 = AtomicU64::new(0);
pub static NOW: AtomicU64 = AtomicU64::new(1000);
pub mod sync { pub struct Mutex<T: ?Sized>(std::sync::Mutex<T>); pub type MutexGuard<'a, T> = std::sync::MutexGuard<'a, T>;
  impl<T> Mutex<T> { pub const fn new(v: T) -> Self { Mutex(std::sync::Mutex::new(v)) } pub fn lock(&self) -> MutexGuard<'_, T> { self.0.try_lock().expect("lock taken: a spin on this core") } pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> { self.0.try_lock().ok() } } }
pub mod callout { pub fn post(_: &[u8], _: &[u8], _: &[u8], _: &[u8], _: u8, _: &[u8]) -> bool { true } pub fn oom_end(_: usize) {} }
pub mod procslot { pub const SLOT_ID_MAX: usize = 127; }
pub mod allocator { pub fn heap_free() -> usize { 200 << 20 } pub fn heap_bounds() -> (usize, usize) { (0, 0) } }
pub mod tests { pub fn defer(_: &str, _: fn()) -> bool { true } }
pub mod drivers { pub mod block { pub struct NoPark; impl NoPark { pub fn hold() -> Self { NoPark } } } }
pub mod fs {
  pub mod vfs { #[derive(Debug, Clone)] pub enum VfsError { NoSuchPath, Backend(&'static str) } pub fn is_busy(_: &VfsError) -> bool { false } }
  pub mod fat { pub enum FatError { Busy, Io } pub fn settle_dirent(_: u32) -> Result<(), FatError> { Ok(()) } }
  pub mod openobj { #[derive(Clone, Copy, PartialEq, Eq)] pub enum ObjKey { Native(u64), Fat { source: u32 } } pub struct Pin { pub key: ObjKey, pub path: String } pub type ObjRef = std::sync::Arc<Pin>; }
  pub mod pathauth { pub fn session_principal() -> Option<String> { None } pub fn notice(_: &[u8], _: &[u8]) -> bool { false } pub fn notice_over(_: &[u8]) {} }
  pub mod users { pub fn lost_later(_: &str, _: String) {} }
  pub mod diskwait { pub const BOUND_MS: u64 = 30_000; pub fn pause() -> bool { false }
    /// One sleep: the other tasks of the core run. The harness's `others` reaps what was asked to end, lets time pass and runs the real `gc`.
    pub struct Wait(u64); impl Wait { pub const fn new() -> Self { Wait(0) } pub const fn alone() -> Self { Wait(0) }
      pub fn again(&mut self) -> bool { if self.0 == 0 { self.0 = crate::arch::ms() } if crate::arch::ms() - self.0 >= BOUND_MS { return false } crate::others(); !crate::arch::sched::current_kill_armed() } } } }
pub mod arch {
  pub fn without_interrupts<R>(f: impl FnOnce() -> R) -> R { f() } pub fn ms() -> u64 { crate::NOW.load(core::sync::atomic::Ordering::Relaxed) } pub fn ticks() -> u64 { ms() }
  pub mod memory { pub static KPML4: std::sync::OnceLock<u64> = std::sync::OnceLock::new(); pub static POOL: std::sync::OnceLock<(u64, u64)> = std::sync::OnceLock::new();
    pub fn kernel_cr3() -> u64 { *KPML4.get().unwrap() } pub fn current_cr3() -> u64 { 0 } pub unsafe fn load_cr3(_: u64) {} pub fn current_slot() -> Option<usize> { None }
    pub fn selfbuild3_heap_window() -> (u64, u64) { (0, 0) } pub fn selfbuild3_usable_ram() -> Vec<(u64, u64)> { vec![*POOL.get().unwrap()] } pub fn translate(v: u64) -> Option<u64> { Some(v) } }
  pub mod sched { use core::sync::atomic::{AtomicBool, Ordering::*};
    pub struct KillSwitch { pub requested: AtomicBool, pub reaped: AtomicBool } impl KillSwitch { pub fn new() -> Self { KillSwitch { requested: AtomicBool::new(false), reaped: AtomicBool::new(false) } } pub fn request(&self) { self.requested.store(true, SeqCst) } pub fn is_reaped(&self) -> bool { self.reaped.load(SeqCst) } }
    pub fn current_id() -> Option<u64> { Some(1) } pub fn current_name() -> Option<&'static str> { Some("linuxabi") } pub fn current_user_cr3() -> Option<u64> { Some(crate::CUR.load(Relaxed)) }
    pub fn current_kill_armed() -> bool { crate::arch::linuxabi::proc::cur_info().is_some_and(|i| i.kill.requested.load(SeqCst)) } pub fn kill_check_current() {} pub fn yield_now() {} pub fn sleep_ticks(_: u64) {} }
  #[path = "../linuxabi/mod.rs"] pub mod linuxabi; }
pub mod frames; pub mod usermem;
use arch::linuxabi::{self as l, proc, vm, AddrSpace, LinuxProc, MMAP_BASE, BRK_BASE};
use std::sync::Arc; use std::time::Instant;

fn others() { NOW.fetch_add(60, Relaxed); for i in proc::snapshot() { if i.kill.requested.load(SeqCst) { i.kill.reaped.store(true, SeqCst) } } proc::gc(); NOW.fetch_add(60, Relaxed); proc::gc(); }
const MB: u64 = 1 << 20;
fn used() -> u64 { vm::POOL_PAGES_USED.load(Relaxed) }
fn mk(name: &str, ppid: u32, asp: AddrSpace) -> Arc<proc::ProcInfo> { let pid = proc::new_pid(); let i = proc::make_info(pid, ppid, 1, asp, Arc::new(arch::sched::KillSwitch::new()), |asp| LinuxProc { asp, brk: BRK_BASE, brk_mapped: BRK_BASE, mmap_next: MMAP_BASE, fds: vec![], fs_base: 0, cwd: "/".into(), umask: 0, sleep_until: None, exe: name.into(), principal: "a".into(), exe_obj: None }); proc::register(i.clone()); i }
fn fork(p: &Arc<proc::ProcInfo>, name: &str) -> Option<Arc<proc::ProcInfo>> { let c = p.lp.lock().asp.fork_cow()?; Some(mk(name, p.pid, c)) }
/// A write to `va` by `i` in ring 3: the real page-fault path. `false` = the program ends.
fn touch(i: &Arc<proc::ProcInfo>, va: u64) -> bool { CUR.store(i.pml4, Relaxed); let cow = i.lp.lock().asp.is_mapped(va); let r = vm::fault(va, 4 | 2 | cow as u64); CUR.store(0, Relaxed); r }
fn map(i: &Arc<proc::ProcInfo>, len: u64, noreserve: bool) -> i64 { vm::mmap(&mut i.lp.lock(), 0, len, 3, 0x22 | if noreserve { 0x4000 } else { 0 }, u64::MAX, 0) }
fn row(t: &str) { println!("   {t}"); for i in proc::snapshot().iter().filter(|i| i.is_live()) { println!("      pid={} {:<10} held={} MB  its page tables={} MB", i.pid, i.name.lock(), i.held.load(Relaxed) as u64 * 4096 / MB, i.lp.try_lock().map_or(0, |p| p.asp.tables_n()) as u64 * 4096 / MB); } println!("      pool in use={} MB, room for Linux={} MB, free={} MB", used() * 4096 / MB, usermem::room_linux() / MB, frames::free_bytes() / MB); }
fn end_all() { for i in proc::snapshot() { i.kill.request(); i.reaped.store(true, SeqCst) } others(); assert!(proc::snapshot().is_empty()); }

fn boot(mib: u64) {
  unsafe extern "C" { fn mmap(a: *mut u8, l: usize, p: i32, f: i32, fd: i32, o: i64) -> *mut u8; }
  let a = unsafe { mmap(0x10_0000_0000 as *mut u8, (mib * MB) as usize, 3, 0x22 | 0x4000 | 0x100000, -1, 0) } as u64; assert!(a == 0x10_0000_0000);
  let k = Box::leak(vec![0u64; 1024].into_boxed_slice()); let kp = (k.as_ptr() as u64 + 4095) & !4095; arch::memory::KPML4.set(kp).unwrap(); arch::memory::POOL.set((a, a + mib * MB)).unwrap(); frames::init(); }

fn e_tables() { boot(2048); println!("== tables: a program that owns page tables and no pages");
  let b = proc::snapshot().len(); let bystander = mk("cargo", 1, AddrSpace::new().unwrap()); let v = map(&bystander, 300 * MB, false) as u64; for p in 0..300 * 256 { assert!(touch(&bystander, v + p * 4096)); }
  let small = mk("small", 1, AddrSpace::new().unwrap()); let sv = map(&small, 64 * MB, false) as u64;
  row("before");
  let hog = mk("hog", 1, AddrSpace::new().unwrap()); let h = map(&hog, 447 << 30, true) as u64; assert!(h as i64 > 0);
  let n = (447u64 << 30) / (2 * MB); let mut made = 0;
  LOUD.store(false, Relaxed);
  for k in 0..n { let va = h + k * 2 * MB; if !touch(&hog, va) { break } vm::madvise(&mut hog.lp.lock(), va, 4096, 4); made += 1; if usermem::room_linux() < 280 * MB + 0 && false { break } }
  LOUD.store(true, Relaxed);
  row(&format!("after {made} touches, each given back with madvise(DONTNEED)"));
  println!("   munmap of all of it: {}", vm::munmap(&mut hog.lp.lock(), h, 447 << 30)); row("after munmap");
  let hog2 = mk("hog2", 1, AddrSpace::new().unwrap()); let h = map(&hog2, 447 << 30, true) as u64; let mut k = 0; LOUD.store(false, Relaxed);
  while usermem::room_linux() > 8192 { let va = h + k * 2 * MB; assert!(touch(&hog2, va)); vm::madvise(&mut hog2.lp.lock(), va, 4096, 4); k += 1; } LOUD.store(true, Relaxed);
  row("a second one, until all is taken"); println!("   now `small` writes one page after another:");
  for p in 0..64 * 256 { if !touch(&small, sv + p * 4096) { println!("   small itself was ended at its page {p}"); break } } others(); row("after"); }

fn e_reuse() { boot(1024); println!("== reuse: the top table of a zombie nobody waited for");
  let root = mk("sh", 0, AddrSpace::new().unwrap()); let r = map(&root, 4 * MB, false) as u64; for p in 0..1024 { touch(&root, r + p * 4096); }
  let a = fork(&root, "first").unwrap(); let (apid, ax) = (a.pid, a.pml4); a.finish(0); drop(a); println!("   child pid={apid} pml4={ax:#x} exits; its parent does not wait; 60 ms pass"); others();
  println!("   zombie still in the table: {}", proc::snapshot().iter().any(|i| i.pid == apid));
  let b = fork(&root, "second").unwrap(); println!("   next child pid={} pml4={:#x} (same frame: {})", b.pid, b.pml4, b.pml4 == ax);
  CUR.store(b.pml4, Relaxed); let who = proc::cur_info().unwrap(); println!("   the kernel asks `who is running` while pid={} runs -> pid={} live={} freed={}", b.pid, who.pid, who.is_live(), who.freed.load(Relaxed)); CUR.store(0, Relaxed);
  let bv = r + 4 * MB; println!("   pid={} grows: mmap through the kernel goes to pid {}'s books; a touch of its own new page:", b.pid, who.pid); let m = map(&b, MB, false) as u64; println!("   -> resolved={}", touch(&b, m)); }

fn e_ranges() { boot(1024); println!("== ranges: munmap makes holes"); let i = mk("holes", 1, AddrSpace::new().unwrap()); let h = map(&i, 447 << 30, true) as u64; let mut p = i.lp.lock(); let t = Instant::now(); let mut k = 0u64; let sz = std::mem::size_of::<vm::Vma>();
  for lim in [65_530u64, 500_000, 1_000_000, 2_000_000] { while k < lim { assert_eq!(vm::munmap(&mut p, h + 4096 + k * 8192, 4096), 0); k += 1; } println!("   {k} munmaps: ranges={} (VMAS_MOST=65530) list={} MB of kernel heap, {:?}; frames used={}", p.asp.vm.vmas.len(), p.asp.vm.vmas.capacity() * sz / MB as usize, t.elapsed(), used()); }
  println!("   heap_low is asked by munmap: never; mmap now says {}", vm::mmap(&mut p, 0, 4096, 3, 0x22, u64::MAX, 0)); drop(p);
  let c = fork(&i, "child").unwrap(); c.finish(0); others(); let q = c.lp.lock(); println!("   its child has exited and was swept (freed={}): the child's record still holds a list of {} MB ({} ranges); a record is {} bytes, a range {}", c.freed.load(Relaxed), q.asp.vm.vmas.capacity() * sz / MB as usize, q.asp.vm.vmas.len(), std::mem::size_of::<proc::ProcInfo>() + std::mem::size_of::<LinuxProc>(), sz); }

fn e_cow() { boot(2048); println!("== cow: a parent, idle children, and a larger private holder");
  let p = mk("parent", 1, AddrSpace::new().unwrap()); let v = map(&p, 650 * MB, false) as u64; for k in 0..650 * 256 { touch(&p, v + k * 4096); }
  for k in 0..10 { fork(&p, &format!("child{k}")).unwrap(); }
  let q = mk("private", 1, AddrSpace::new().unwrap()); let w = map(&q, 640 * MB, false) as u64; for k in 0..640 * 256 { assert!(touch(&q, w + k * 4096)); }
  let s = mk("small", 1, AddrSpace::new().unwrap()); let x = map(&s, 400 * MB, true) as u64; LOUD.store(false, Relaxed); let mut n = 0; let mut said = l::oom::ENDED.load(Relaxed);
  while usermem::room_linux() > 0 { assert!(touch(&s, x + n * 4096)); n += 1; } row("full"); println!("   small goes on writing:");
  while proc::snapshot().iter().filter(|i| i.is_live()).count() > 2 && n < 400 * 256 { let before = l::oom::ENDED.load(Relaxed); let f = frames::free_bytes(); if !touch(&s, x + n * 4096) { println!("   small ended"); break } n += 1; if l::oom::ENDED.load(Relaxed) != before { println!("      ended {} so far; that freed {} KB", l::oom::ENDED.load(Relaxed), (frames::free_bytes() + 4096 - f) / 1024); } } row("after"); }

fn e_scan() { boot(8192 - 0); println!("== scan: what one page costs as the pool fills (one lock, interrupts off)"); let g = 8192u64 / 2; let mut taken = 0u64; let t0 = Instant::now();
  // take pages without touching them: the maps only
  for pct in [1u64, 10, 25, 50, 75, 90] { let want = g * 511 * pct / 100; while taken < want { frames::alloc_page().unwrap(); taken += 1; } let t = Instant::now(); for _ in 0..2000 { frames::alloc_page().unwrap(); } taken += 2000; println!("   {pct:>3}% of 8 GiB taken: {:>7} ns a page", t.elapsed().as_nanos() / 2000); } println!("   whole fill {:?}", t0.elapsed()); }

fn e_long() { boot(3072); println!("== long: work done in one call with interrupts off, no pause in it"); let p = mk("big", 1, AddrSpace::new().unwrap()); let v = map(&p, 1024 * MB, false) as u64; for k in 0..1024 * 256 { touch(&p, v + k * 4096); }
  let t = Instant::now(); let c = p.lp.lock().asp.fork_cow().unwrap(); println!("   fork of 1 GiB: {:?}", t.elapsed()); let c = mk("c", 1, c); c.finish(0); let t = Instant::now(); others(); println!("   sweep of that child (in another program's call): {:?}", t.elapsed()); let t = Instant::now(); vm::munmap(&mut p.lp.lock(), v, 1024 * MB); println!("   munmap of 1 GiB: {:?}", t.elapsed()); }

fn e_books() { boot(1024); println!("== books: is every frame charged once and given back?"); let u0 = (used(), usermem::held_total(usermem::Pool::Frames), frames::free_bytes()); LOUD.store(false, Relaxed);
  let mut s = 12345u64; let mut rnd = move |n: u64| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s % n };
  for round in 0..40 { let root = mk("r", 1, AddrSpace::new().unwrap()); let mut ps = vec![root]; let mut maps: Vec<Vec<(u64, u64)>> = vec![vec![]];
    for _ in 0..4000 { let k = rnd(ps.len() as u64) as usize; let i = ps[k].clone(); match rnd(12) {
      0 => { let len = (1 + rnd(600)) * 4096; let sh = rnd(4) == 0; let m = vm::mmap(&mut i.lp.lock(), 0, len, 3, if sh { 0x21 } else { 0x22 }, u64::MAX, 0); if m > 0 { maps[k].push((m as u64, len)) } }
      1 if ps.len() < 12 => { if let Some(c) = fork(&i, "c") { ps.push(c); let m = maps[k].clone(); maps.push(m); } }
      2 | 3 if !maps[k].is_empty() => { let j = rnd(maps[k].len() as u64) as usize; let (a, n) = maps[k][j]; let o = rnd(n / 4096) * 4096; let len = (1 + rnd((n - o) / 4096)) * 4096; let mut p = i.lp.lock(); match rnd(4) { 0 => { vm::munmap(&mut p, a + o, len); } 1 => { vm::mprotect(&mut p, a + o, len, [0, 1, 3][rnd(3) as usize]); } 2 => { vm::madvise(&mut p, a + o, len, 4); } _ => { vm::brk(&mut p, BRK_BASE + rnd(400) * 4096 + 7); } } }
      4 if ps.len() > 1 && rnd(4) == 0 => { i.finish(0); i.reaped.store(true, SeqCst); ps.remove(k); maps.remove(k); others(); }
      _ if !maps[k].is_empty() => { let j = rnd(maps[k].len() as u64) as usize; let (a, n) = maps[k][j]; let va = a + rnd(n / 4096) * 4096; let mut p = i.lp.lock(); if rnd(2) == 0 { p.asp.copy_out(va + 8, b"hello", false); } else { let mut b = [0u8; 8]; p.asp.copy_in(va, &mut b); } }
      _ => {} }
      if rnd(50) == 0 { for q in &ps { let p = q.lp.lock(); let n = p.asp.leaves(0, 1 << 47).filter(|e| e.1 & (1 << 52) != 0).count(); assert_eq!(n, p.asp.pages(), "held against the leaves"); } } }
    drop(ps); end_all(); let u = (used(), usermem::held_total(usermem::Pool::Frames), frames::free_bytes()); assert_eq!(u, u0, "round {round}"); }
  println!("   40 rounds x 4000 random calls: pages, books and free bytes back to {:?}; drift={}", u0, usermem::drift()); }

fn e_exec() { boot(2048); println!("== exec: a small program starts another while memory is full and a large one holds it"); LOUD.store(false, Relaxed);
  let big = mk("big", 1, AddrSpace::new().unwrap()); let v = map(&big, 1400 * MB, false) as u64; for k in 0..1400 * 256 { assert!(touch(&big, v + k * 4096)); }
  let small = mk("sh", 1, AddrSpace::new().unwrap()); let w = map(&small, 200 * MB, false) as u64; let mut n = 0; for k in 0..32 { touch(&small, w + k * 4096); }
  while usermem::room_linux() > 0 { let k = map(&big, 4096, true); if k < 0 || !touch(&big, k as u64) { break } n += 1; }
  row("full"); let e = l::oom::ENDED.load(Relaxed); CUR.store(small.pml4, Relaxed); let mut p = small.lp.lock();
  // execve's order after the point of no return (proc.rs:525, elf.rs:176-180): reset, then 128 eager stack pages with map_new
  p.asp.reset(); let mut got = 0; let base = l::STACK_TOP - l::STACK_PAGES * 4096; for i in 0..l::STACK_PAGES { if !p.asp.map_new(base + i * 4096, true, false) { break } got += 1; } drop(p); CUR.store(0, Relaxed);
  println!("   execve: old image gone, {got} of {} stack pages mapped, programs ended to make room: {}; `big` lives: {}", l::STACK_PAGES, l::oom::ENDED.load(Relaxed) - e, big.is_live() && !big.kill.requested.load(SeqCst)); }

fn e_threads() { println!("== threads: what a thread's exit leaves on its abandoned stack (thread.rs:373-376, the same expression)");
  struct Thr { pid: u32, leader: bool, exited: AtomicBool, pad: [u64; 14] } let mut all: Vec<Arc<Thr>> = vec![Arc::new(Thr { pid: 1, leader: true, exited: AtomicBool::new(false), pad: [0; 14] })]; let mut left = 0usize;
  for n in 1..=8000 { let me = Arc::new(Thr { pid: 1, leader: false, exited: AtomicBool::new(false), pad: [0; 14] }); all.push(me.clone());
    let of_pid: Vec<Arc<Thr>> = all.iter().filter(|t| t.pid == 1).cloned().collect();
    let others: Vec<Arc<Thr>> = of_pid.into_iter().filter(|t| !t.exited.load(Relaxed) && !Arc::ptr_eq(&me, t)).collect(); assert_eq!(others.len(), 1); left += others.capacity() * 8; me.exited.store(true, Relaxed); std::mem::forget(others);
    if [1000, 2000, 4000, 8000].contains(&n) { println!("   {n} threads started and ended one after another: {} MB left behind (entries kept in THREADS: {})", left / MB as usize, all.len()); } } }

fn e_frag() { boot(2048); println!("== frag: whole 2 MiB pieces after a large run, when one page in 512 stays (kept pages of files)"); let mut v = vec![]; let r = usermem::reserve(frames::pool_total()); while let Some(f) = frames::alloc_page_keeping(r) { v.push(f) }
  println!("   the run took {} MB and stopped at {} MB free (reserve {} MB)", v.len() / 256, frames::free_bytes() / MB, r / MB); let mut kept = 0; for (k, f) in v.iter().enumerate() { if k % 511 == 0 { kept += 1; continue } frames::free_page(*f); }
  println!("   it ends; {kept} pages ({} MB) are kept: free={} MB", kept * 4096 / MB as usize, frames::free_bytes() / MB); let mut n = 0; while frames::alloc_run(2 * MB).is_some() { n += 1 } println!("   2 MiB pieces a window surface can have: {n} = {} MB", n * 2); }

fn main() { match std::env::args().nth(1).as_deref() { Some("tables") => e_tables(), Some("reuse") => e_reuse(), Some("ranges") => e_ranges(), Some("cow") => e_cow(), Some("scan") => e_scan(), Some("long") => e_long(), Some("exec") => e_exec(), Some("threads") => e_threads(), Some("frag") => e_frag(), Some("books") => e_books(), _ => println!("which?") } }
