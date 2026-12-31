//! The probes of the FIRST read, their own text; only the names that moved in the kernel were changed (list: REPORT-2.md).
use crate::mine::*; use crate::arch::linuxabi::{self as l, cow, fd, lines, memcard, oom, pages, proc, thread, vm, AddrSpace, LinuxProc, BRK_BASE, MMAP_BASE};
use crate::arch::sched::{self, set_current}; use crate::*; use std::sync::Arc; use std::time::Instant; use proc::ProcInfo;
fn row(t: &str) { println!("   {t}"); for i in proc::snapshot().iter().filter(|i| i.is_live()) { println!("      pid={} {:<10} pages={} MB, tables={} MB, size={} MB", i.pid, format!("{}", memcard::name(i)), i.books.pages.load(Relaxed) as u64 * 4096 / MB, i.books.tables.load(Relaxed) as u64 * 4096 / MB, i.books.size() / MB); } println!("      pool in use={} MB, room for Linux={} MB, free={} MB", used() * 4096 / MB, usermem::room_linux() / MB, frames::free_bytes() / MB); }
fn boot(m: u64) { if m > 4096 { crate::mine::boot(4096) } else { crate::mine::boot(m) } }
fn e_tables() { boot(2048); println!("== tables: a program that owns page tables and no pages");
  let bystander = mk("cargo", 1, AddrSpace::new().unwrap()); let v = map(&bystander, 300 * MB, false) as u64; for p in 0..300 * 256 { assert!(touch(&bystander, v + p * 4096)); }
  let small = mk("small", 1, AddrSpace::new().unwrap()); let sv = map(&small, 64 * MB, false) as u64;
  row("before");
  let hog = mk("hog", 1, AddrSpace::new().unwrap()); let h = map(&hog, 447 << 30, true) as u64; assert!(h as i64 > 0);
  let n = (447u64 << 30) / (2 * MB); let mut made = 0;
  
  for k in 0..n { let va = h + k * 2 * MB; if !touch(&hog, va) { break } vm::madvise(&mut hog.lp.lock(), va, 4096, 4); made += 1; if usermem::room_linux() < 280 * MB + 0 && false { break } }
  
  row(&format!("after {made} touches, each given back with madvise(DONTNEED)"));
  println!("   munmap of all of it: {}", vm::munmap(&mut hog.lp.lock(), h, 447 << 30)); row("after munmap");
  let hog2 = mk("hog2", 1, AddrSpace::new().unwrap()); let h = map(&hog2, 447 << 30, true) as u64; let mut k = 0; 
  while usermem::room_linux() > 8192 { let va = h + k * 2 * MB; assert!(touch(&hog2, va)); vm::madvise(&mut hog2.lp.lock(), va, 4096, 4); k += 1; } 
  row("a second one, until all is taken"); println!("   now `small` writes one page after another:");
  for p in 0..64 * 256 { if !touch(&small, sv + p * 4096) { println!("   small itself was ended at its page {p}"); break } } others(); row("after"); }

fn e_reuse() { boot(1024); println!("== reuse: the top table of a zombie nobody waited for");
  let root = mk("sh", 0, AddrSpace::new().unwrap()); let r = map(&root, 4 * MB, false) as u64; for p in 0..1024 { touch(&root, r + p * 4096); }
  let a = fork(&root, "first").unwrap(); let (apid, ax) = (a.pid, a.pml4); a.finish(0); drop(a); println!("   child pid={apid} pml4={ax:#x} exits; its parent does not wait; 60 ms pass"); others();
  println!("   zombie still in the table: {}", proc::snapshot().iter().any(|i| i.pid == apid));
  let b = fork(&root, "second").unwrap(); println!("   next child pid={} pml4={:#x} (same frame: {})", b.pid, b.pml4, b.pml4 == ax);
  set_current(Some(task(&b))); let who = proc::cur_info().unwrap(); println!("   the kernel asks `who is running` while pid={} runs -> pid={} live={} freed={}", b.pid, who.pid, who.is_live(), who.freed.load(Relaxed)); set_current(None);
  let bv = r + 4 * MB; println!("   pid={} grows: mmap through the kernel goes to pid {}'s books; a touch of its own new page:", b.pid, who.pid); let m = map(&b, MB, false) as u64; println!("   -> resolved={}", touch(&b, m)); }

fn e_ranges() { boot(1024); println!("== ranges: munmap makes holes"); let i = mk("holes", 1, AddrSpace::new().unwrap()); let h = map(&i, 447 << 30, true) as u64; let mut p = i.lp.lock(); let t = Instant::now(); let mut k = 0u64; let sz = std::mem::size_of::<vm::Vma>();
  for lim in [65_530u64, 500_000, 1_000_000, 2_000_000] { while k < lim { assert_eq!(vm::munmap(&mut p, h + 4096 + k * 8192, 4096), 0); k += 1; } println!("   {k} munmaps: ranges={} (VMAS_MOST=65530) list={} MB of kernel heap, {:?}; frames used={}", p.asp.vm.vmas.len(), p.asp.vm.vmas.capacity() * sz / MB as usize, t.elapsed(), used()); }
  println!("   heap_low is asked by munmap: never; mmap now says {}", vm::mmap(&mut p, 0, 4096, 3, 0x22, u64::MAX, 0)); drop(p);
  let c = fork(&i, "child").unwrap(); c.finish(0); others(); let q = c.lp.lock(); println!("   its child has exited and was swept (freed={}): the child's record still holds a list of {} MB ({} ranges); a record is {} bytes, a range {}", c.freed.load(Relaxed), q.asp.vm.vmas.capacity() * sz / MB as usize, q.asp.vm.vmas.len(), std::mem::size_of::<proc::ProcInfo>() + std::mem::size_of::<LinuxProc>(), sz); }

fn e_cow() { boot(2048); println!("== cow: a parent, idle children, and a larger private holder");
  let p = mk("parent", 1, AddrSpace::new().unwrap()); let v = map(&p, 650 * MB, false) as u64; for k in 0..650 * 256 { touch(&p, v + k * 4096); }
  for k in 0..10 { fork(&p, &format!("child{k}")).unwrap(); }
  let q = mk("private", 1, AddrSpace::new().unwrap()); let w = map(&q, 640 * MB, false) as u64; for k in 0..640 * 256 { assert!(touch(&q, w + k * 4096)); }
  let s = mk("small", 1, AddrSpace::new().unwrap()); let x = map(&s, 400 * MB, true) as u64;  let mut n = 0; let mut said = oom::ENDED.load(Relaxed);
  while usermem::room_linux() > 0 { assert!(touch(&s, x + n * 4096)); n += 1; } row("full"); println!("   small goes on writing:");
  while proc::snapshot().iter().filter(|i| i.is_live()).count() > 2 && n < 400 * 256 { let before = oom::ENDED.load(Relaxed); let f = frames::free_bytes(); if !touch(&s, x + n * 4096) { println!("   small ended"); break } n += 1; if oom::ENDED.load(Relaxed) != before { println!("      ended {} so far; that freed {} KB", oom::ENDED.load(Relaxed), (frames::free_bytes() + 4096 - f) / 1024); } } row("after"); }

fn e_scan() { boot(8192 - 0); println!("== scan: what one page costs as the pool fills (one lock, interrupts off)"); let g = 4096u64 / 2; let mut taken = 0u64; let t0 = Instant::now();
  // take pages without touching them: the maps only
  for pct in [1u64, 10, 25, 50, 75, 90] { let want = g * 511 * pct / 100; while taken < want { frames::alloc_page().unwrap(); taken += 1; } let t = Instant::now(); for _ in 0..2000 { frames::alloc_page().unwrap(); } taken += 2000; println!("   {pct:>3}% of 4 GiB taken: {:>7} ns a page", t.elapsed().as_nanos() / 2000); } println!("   whole fill {:?}", t0.elapsed()); }

fn e_long() { boot(3072); println!("== long: work done in one call with interrupts off, no pause in it"); let p = mk("big", 1, AddrSpace::new().unwrap()); let v = map(&p, 1024 * MB, false) as u64; for k in 0..1024 * 256 { touch(&p, v + k * 4096); }
  let t = Instant::now(); let c = p.lp.lock().asp.fork_cow().unwrap(); println!("   fork of 1 GiB: {:?}", t.elapsed()); let c = mk("c", 1, c); c.finish(0); let t = Instant::now(); others(); println!("   sweep of that child (in another program's call): {:?}", t.elapsed()); let t = Instant::now(); vm::munmap(&mut p.lp.lock(), v, 1024 * MB); println!("   munmap of 1 GiB: {:?}", t.elapsed()); }

fn e_books() { boot(1024); println!("== books: is every frame charged once and given back?"); let u0 = (used(), usermem::held_total(usermem::Pool::Frames), frames::free_bytes()); 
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

fn e_exec() { boot(2048); println!("== exec: a small program starts another while memory is full and a large one holds it"); 
  let big = mk("big", 1, AddrSpace::new().unwrap()); let v = map(&big, 1400 * MB, false) as u64; for k in 0..1400 * 256 { assert!(touch(&big, v + k * 4096)); }
  let small = mk("sh", 1, AddrSpace::new().unwrap()); let w = map(&small, 200 * MB, false) as u64; let mut n = 0; for k in 0..32 { touch(&small, w + k * 4096); }
  while usermem::room_linux() > 0 { let k = map(&big, 4096, true); if k < 0 || !touch(&big, k as u64) { break } n += 1; }
  row("full"); let e = oom::ENDED.load(Relaxed); set_current(Some(task(&small))); let mut p = small.lp.lock();
  // execve's order after the point of no return (proc.rs:525, elf.rs:176-180): reset, then 128 eager stack pages with map_new
  p.asp.reset(); let mut got = 0; let base = l::STACK_TOP - l::STACK_PAGES * 4096; for i in 0..l::STACK_PAGES { if !p.asp.map_new(base + i * 4096, true, false) { break } got += 1; } drop(p); set_current(None);
  println!("   execve: old image gone, {got} of {} stack pages mapped, programs ended to make room: {}; `big` lives: {}", l::STACK_PAGES, oom::ENDED.load(Relaxed) - e, big.is_live() && !big.kill.is_requested()); }

fn e_threads() { println!("== threads: what a thread's exit leaves on its abandoned stack (thread.rs:373-376, the same expression)");
  struct Thr { pid: u32, leader: bool, exited: AtomicBool, pad: [u64; 14] } let mut all: Vec<Arc<Thr>> = vec![Arc::new(Thr { pid: 1, leader: true, exited: AtomicBool::new(false), pad: [0; 14] })]; let mut left = 0usize;
  for n in 1..=8000 { let me = Arc::new(Thr { pid: 1, leader: false, exited: AtomicBool::new(false), pad: [0; 14] }); all.push(me.clone());
    let of_pid: Vec<Arc<Thr>> = all.iter().filter(|t| t.pid == 1).cloned().collect();
    let others: Vec<Arc<Thr>> = of_pid.into_iter().filter(|t| !t.exited.load(Relaxed) && !Arc::ptr_eq(&me, t)).collect(); assert_eq!(others.len(), 1); left += others.capacity() * 8; me.exited.store(true, Relaxed); std::mem::forget(others);
    if [1000, 2000, 4000, 8000].contains(&n) { println!("   {n} threads started and ended one after another: {} MB left behind (entries kept in THREADS: {})", left / MB as usize, all.len()); } } }

fn e_frag() { boot(2048); println!("== frag: whole 2 MiB pieces after a large run, when one page in 512 stays (kept pages of files)"); let mut v = vec![]; let r = usermem::reserve(frames::pool_total()); while let Some(f) = frames::alloc_page_keeping(r) { v.push(f) }
  println!("   the run took {} MB and stopped at {} MB free (reserve {} MB)", v.len() / 256, frames::free_bytes() / MB, r / MB); let mut kept = 0; for (k, f) in v.iter().enumerate() { if k % 511 == 0 { kept += 1; continue } frames::free_page(*f); }
  println!("   it ends; {kept} pages ({} MB) are kept: free={} MB", kept * 4096 / MB as usize, frames::free_bytes() / MB); let mut n = 0; while frames::alloc_run(2 * MB).is_some() { n += 1 } println!("   2 MiB pieces a window surface can have: {n} = {} MB", n * 2); }


#[test] fn o_tables() { if std::env::var_os("LINUXMEM_ALONE").is_some() { e_tables() } }
#[test] fn o_reuse() { if std::env::var_os("LINUXMEM_ALONE").is_some() { e_reuse() } }
#[test] fn o_ranges() { if std::env::var_os("LINUXMEM_ALONE").is_some() { e_ranges() } }
#[test] fn o_cow() { if std::env::var_os("LINUXMEM_ALONE").is_some() { e_cow() } }
#[test] fn o_scan() { if std::env::var_os("LINUXMEM_ALONE").is_some() { e_scan() } }
#[test] fn o_long() { if std::env::var_os("LINUXMEM_ALONE").is_some() { e_long() } }
#[test] fn o_books() { if std::env::var_os("LINUXMEM_ALONE").is_some() { e_books() } }
#[test] fn o_exec() { if std::env::var_os("LINUXMEM_ALONE").is_some() { e_exec() } }
#[test] fn o_threads() { if std::env::var_os("LINUXMEM_ALONE").is_some() { e_threads() } }
#[test] fn o_frag() { if std::env::var_os("LINUXMEM_ALONE").is_some() { e_frag() } }
