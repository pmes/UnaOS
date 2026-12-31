// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Who ends when memory is full: candidate rules over real processes, for `docs/dev/evidence/selfhost/VICTIM-RULE.md`. None of them is the
//! kernel's. A rule picks, what it picked is ended by the kernel's own code, and it is asked again until [`F`] has come back. A cell is
//! wrong when someone a person would keep is ended while one that they would let go is there.
//! `victims_table` prints the table: `ht.sh victims_table -- --nocapture`.

use super::*;
use std::time::Duration;

/// What has to come back: a quarter of the reserve, where the memory card speaks too.
const F: u64 = 128 * MB;
type I = Arc<ProcInfo>;

/// What the kernel does not keep yet: the UNIT of a process. `execve` begins one, a fork's child is in its parent's. `(unit of each pid,
/// the unit that each unit was started from)`.
static UNITS: std::sync::Mutex<(Vec<(u32, usize)>, Vec<usize>)> = std::sync::Mutex::new((vec![], vec![]));
fn unit(i: &I) -> usize { UNITS.lock().unwrap().0.iter().find(|u| u.0 == i.pid).unwrap().1 }

fn fill_own(i: &I, mib: u64) { let v = map(i, mib.max(1) * MB, true) as u64; (0..mib * 256).for_each(|k| assert!(touch(i, v + k * PAGE))) }
/// `dad` forks, and the child runs another program that takes `mib` MiB.
fn run(name: &str, dad: Option<&I>, mib: u64) -> I {
    let i = mk(name, dad.map_or(0, |d| d.pid), AddrSpace::new().unwrap(), dad.map(|d| &**d)).unwrap();
    let from = dad.map_or(0, unit);
    { let mut u = UNITS.lock().unwrap(); let n = u.1.len(); u.1.push(from); u.0.push((i.pid, n)); }
    fill_own(&i, mib);
    i
}
/// `dad` forks, and the child stays the same program and takes `mib` MiB more.
fn copy(name: &str, dad: &I, mib: u64) -> I {
    let i = fork(dad, name).unwrap();
    let n = unit(dad);
    UNITS.lock().unwrap().0.push((i.pid, n));
    if mib > 0 { fill_own(&i, mib) }
    i
}

/// All that has memory, and what of it is whose.
struct World {
    ps: Vec<I>,
    unit: Vec<usize>,
    dad: Vec<Option<usize>>,
    /// Frames nobody else has (the cache of files is nobody), with tables and heap: of a process, of the lowest process above all holders, of a unit.
    solo: Vec<u64>,
    lca: Vec<u64>,
    whole: Vec<u64>,
}
fn look() -> World {
    let ps: Vec<I> = proc::snapshot().into_iter().filter(|i| i.books.tables.load(Relaxed) != 0).collect();
    let n = ps.len();
    let unit: Vec<_> = ps.iter().map(unit).collect();
    let dad: Vec<_> = ps.iter().map(|i| ps.iter().position(|q| q.pid == i.ppid.load(SeqCst))).collect();
    let line = |mut k: usize| { let mut v = vec![k]; while let Some(d) = dad[k] { v.push(d); k = d } v };
    let lines: Vec<_> = (0..n).map(line).collect();
    let above = |a: usize, b: usize| *lines[a].iter().find(|x| lines[b].contains(x)).unwrap_or(&0);
    let (lo, hi) = frames::span();
    let mut of = vec![(0u16, 0u8, 0u8, true, true); ((hi - lo) / PAGE) as usize]; // holders, lowest above, unit's first, one process, one unit
    let mut w = World { solo: vec![0; n], lca: vec![0; n], whole: vec![0; UNITS.lock().unwrap().1.len()], ps, unit, dad };
    for pass in 0..2 {
        for (k, i) in w.ps.iter().enumerate() {
            let (p, rest) = (i.lp.lock(), i.books.size() - i.books.pages.load(Relaxed) as u64 * PAGE);
            for (_, e) in p.asp.leaves(0, 1 << 47).filter(|e| e.1 & (1 << 52) != 0) {
                let f = e & 0x000F_FFFF_FFFF_F000;
                let x = &mut of[((f - lo) / PAGE) as usize];
                if pass == 0 {
                    if x.0 == 0 { *x = (1, k as u8, k as u8, true, true) } else {
                        x.3 &= x.1 as usize == k && x.2 as usize == k;
                        x.4 &= w.unit[x.2 as usize] == w.unit[k];
                        *x = (x.0 + 1, above(x.1 as usize, k) as u8, x.2, x.3, x.4);
                    }
                } else if x.0 != 0 {
                    let cached = l::holders_of(f) as u16 == x.0 + 1;
                    assert!(cached || l::holders_of(f) as u16 == x.0);
                    assert!(x.4 || cached, "a private page in two units");
                    w.lca[x.1 as usize] += PAGE;
                    if x.3 { w.solo[k] += PAGE }
                    if x.4 { w.whole[w.unit[k]] += PAGE }
                    x.0 = 0;
                }
            }
            if pass == 0 { w.solo[k] += rest; w.lca[k] += rest; w.whole[w.unit[k]] += rest }
        }
    }
    w
}
/// The same from the books, without a look at a page.
fn known(w: &World) -> World {
    let back = |ks: &[usize]| l::holders::comes_back(ks.iter().fold(0, |m, k| m | 1 << w.ps[*k].books.number)) * PAGE + ks.iter().map(|k| w.ps[*k].books.size() - w.ps[*k].books.pages.load(Relaxed) as u64 * PAGE).sum::<u64>();
    let all: Vec<u64> = (0..w.ps.len()).map(|k| back(&w.below(k))).collect();
    let mut lca: Vec<u64> = (0..w.ps.len()).map(|k| all[k] - (0..w.ps.len()).filter(|c| w.dad[*c] == Some(k)).map(|c| all[c]).sum::<u64>()).collect();
    // When the first program is gone too, what two without a common one share is put down to the first of the list, as in `look`.
    lca[0] += back(&(0..w.ps.len()).collect::<Vec<_>>()) - (0..w.ps.len()).filter(|k| w.dad[*k].is_none()).map(|k| all[k]).sum::<u64>();
    World {
        solo: (0..w.ps.len()).map(|k| back(&[k])).collect(),
        lca,
        whole: (0..w.whole.len()).map(|u| back(&w.members(u))).collect(),
        ps: w.ps.clone(), unit: w.unit.clone(), dad: w.dad.clone(),
    }
}
impl World {
    fn below(&self, top: usize) -> Vec<usize> { (0..self.ps.len()).filter(|k| { let mut k = Some(*k); while let Some(x) = k { if x == top { return true } k = self.dad[x] } false }).collect() }
    fn members(&self, u: usize) -> Vec<usize> { (0..self.ps.len()).filter(|k| self.unit[*k] == u).collect() }
    /// The unit that `u` hangs under: the nearest one before it that still has a program.
    fn from(&self, u: usize) -> Option<usize> { let up = UNITS.lock().unwrap().1.clone(); let mut u = u; while u != 0 { u = up[u]; if !self.members(u).is_empty() { return Some(u) } } None }
    fn units(&self) -> Vec<usize> { let mut v = self.unit.clone(); v.sort(); v.dedup(); v }
    fn under(&self, top: usize) -> Vec<usize> { self.units().into_iter().filter(|u| { let mut u = Some(*u); while let Some(x) = u { if x == top { return true } u = self.from(x) } false }).collect() }
}

/// (a) The one program whose end by itself gives the most.
fn a(w: &World) -> Vec<usize> { vec![(0..w.ps.len()).max_by_key(|k| (w.solo[*k], w.ps[*k].pid)).unwrap()] }
/// (b) Down the tree of processes into the largest branch, while it holds as much as its top has by itself, and F.
fn b(w: &World) -> Vec<usize> {
    let all = |k: usize| w.below(k).iter().map(|x| w.lca[*x]).sum::<u64>();
    let mut k = 0;
    while let Some(c) = (0..w.ps.len()).filter(|c| w.dad[*c] == Some(k)).max_by_key(|c| (all(*c), w.ps[*c].pid)).filter(|c| all(*c) >= w.lca[k].max(F)) { k = c }
    w.below(k)
}
/// (c) The largest unit: a program with its forks that run nothing else.
fn c(w: &World) -> Vec<usize> { w.members(w.units().into_iter().max_by_key(|u| (w.whole[*u], *u)).unwrap()) }
/// (d) As (b) over the tree of units, where the first is left alone unless it holds F itself; and one copy alone when it is most of its unit.
fn d(w: &World) -> Vec<usize> {
    let all = |u: usize| w.under(u).iter().map(|x| w.whole[*x]).sum::<u64>();
    let first = w.unit[0];
    let mut u = first;
    while let Some(c) = w.units().into_iter().filter(|c| w.from(*c) == Some(u)).max_by_key(|c| (all(*c), *c)).filter(|c| if u == first { w.whole[u] < F.min(all(*c)) || all(*c) >= w.whole[u] } else { all(*c) >= w.whole[u].max(F) }) { u = c }
    let m = w.members(u);
    let copies: u64 = m[1..].iter().map(|k| w.solo[*k]).sum();
    if let Some(k) = m[1..].iter().copied().max_by_key(|k| (w.solo[*k], *k)).filter(|k| w.solo[*k] > w.whole[u] - copies && (w.solo[*k] >= F || u == first)) { return vec![k] }
    w.under(u).iter().flat_map(|u| w.members(*u)).collect()
}

struct Case { name: &'static str, /// What a person would let go; the rest must live.
    may: &'static [&'static str], make: fn() -> Vec<I> }
const CASES: &[Case] = &[
    Case { name: "shell, one hog of 800, an editor", may: &["hog"], make: || { let s = run("sh", None, 2); let h = run("hog", Some(&s), 800); let e = run("editor", Some(&s), 30); vec![s, h, e] } },
    Case { name: "shell, a hog of 490, ten jobs of 51", may: &["hog"], make: || { let s = run("sh", None, 2); let mut v = vec![run("hog", Some(&s), 490)]; (0..10).for_each(|_| v.push(run("job", Some(&s), 51))); v.push(s); v } },
    Case { name: "shell, two hogs of 500, an editor", may: &["hog"], make: || { let s = run("sh", None, 2); let v = vec![run("hog", Some(&s), 500), run("hog", Some(&s), 500), run("editor", Some(&s), 10), s]; v } },
    Case { name: "shell, a hog that is a copy of it (a subshell)", may: &["subshell"], make: || { let s = run("sh", None, 2); let v = vec![copy("subshell", &s, 700), run("editor", Some(&s), 30), s]; v } },
    Case { name: "build: rustc 700 and 200", may: &["rustc", "cargo"], make: || { let s = run("sh", None, 2); let m = run("make", Some(&s), 5); let g = run("cargo", Some(&m), 60); vec![run("rustc", Some(&g), 700), run("rustc", Some(&g), 200), run("editor", Some(&s), 40), s, m, g] } },
    Case { name: "build: eight rustc of 200", may: &["rustc", "cargo"], make: || { let s = run("sh", None, 2); let g = run("cargo", Some(&s), 60); let mut v: Vec<I> = (0..8).map(|_| run("rustc", Some(&g), 200)).collect(); v.push(run("editor", Some(&s), 100)); v.push(s); v.push(g); v } },
    Case { name: "build: 1,525, 800, 800", may: &["rustc", "cargo"], make: || { let s = run("sh", None, 2); let g = run("cargo", Some(&s), 100); vec![run("rustc", Some(&g), 1525), run("rustc", Some(&g), 800), run("rustc", Some(&g), 800), run("editor", Some(&s), 100), s, g] } },
    Case { name: "build: ten cc of 90 under make, an editor of 100", may: &["cc", "make"], make: || { let s = run("sh", None, 2); let g = run("make", Some(&s), 5); let mut v: Vec<I> = (0..10).map(|_| run("cc", Some(&g), 90)).collect(); v.push(run("editor", Some(&s), 100)); v.push(s); v.push(g); v } },
    Case { name: "chain of eight, 512 to 8 and 9", may: &["own"], make: || { let mut v = vec![run("sh", None, 1)]; for m in [512, 256, 128, 64, 32, 16, 8, 9] { let i = run(&format!("own{m}"), v.last(), m); v.push(i) } v } },
    Case { name: "parent of 64, its forked child 800", may: &["child"], make: || { let p = run("parent", None, 64); vec![copy("child", &p, 800), p] } },
    Case { name: "family of 13 sharing 300, cargo 40", may: &["family"], make: || { let s = run("sh", None, 2); let g = run("cargo", Some(&s), 40); let p = run("family", Some(&s), 300); let mut v: Vec<I> = (0..12).map(|_| copy("family", &p, 0)).collect(); v.extend([s, g, p]); v } },
    Case { name: "swarm of twelve 34, copies of one, cargo 40", may: &["swarm"], make: || { let s = run("sh", None, 2); let g = run("cargo", Some(&s), 40); let p = run("swarm", Some(&s), 0); let mut v: Vec<I> = (0..12).map(|_| copy("swarm", &p, 34)).collect(); v.extend([s, g, p]); v } },
    Case { name: "swarm of twelve 34, each its own program, cargo 40", may: &["swarm"], make: || { let s = run("sh", None, 2); let g = run("cargo", Some(&s), 40); let p = run("swarm", Some(&s), 0); let mut v: Vec<I> = (0..12).map(|_| run("swarm", Some(&p), 34)).collect(); v.extend([s, g, p]); v } },
    Case { name: "twelve jobs of 34 and cargo 40, all typed in one shell", may: &["job", "cargo"], make: || { let s = run("sh", None, 2); let g = run("cargo", Some(&s), 40); let mut v: Vec<I> = (0..12).map(|_| run("job", Some(&s), 34)).collect(); v.extend([s, g]); v } },
    Case { name: "a shell in the shell, there twelve jobs of 34, cargo 40", may: &["job", "cargo"], make: || { let s = run("sh", None, 2); let t = run("sh2", Some(&s), 2); let g = run("cargo", Some(&t), 40); let mut v: Vec<I> = (0..12).map(|_| run("job", Some(&t), 34)).collect(); v.extend([s, t, g]); v } },
    Case { name: "a shell in the shell, there a hog of 600 and an editor", may: &["hog"], make: || { let s = run("sh", None, 2); let t = run("sh2", Some(&s), 2); vec![run("hog", Some(&t), 600), run("editor", Some(&t), 100), s, t] } },
    Case { name: "an editor of 300, its server (a child) of 800", may: &["server"], make: || { let s = run("sh", None, 2); let e = run("editor", Some(&s), 300); vec![run("server", Some(&e), 800), s, e] } },
    Case { name: "hog of 1,100 with eleven idle copies, cargo 280", may: &["hog"], make: || { let s = run("sh", None, 2); let g = run("cargo", Some(&s), 280); let h = run("hog", Some(&s), 1100); let mut v: Vec<I> = (0..11).map(|_| copy("hog", &h, 0)).collect(); v.extend([s, g, h]); v } },
    Case { name: "hog of 1,000, its helper forked twice", may: &["hog"], make: || { let s = run("sh", None, 2); let e = run("editor", Some(&s), 30); let h = run("hog", Some(&s), 1000); let m = copy("mid", &h, 0); let g = copy("hog", &m, 0); exits(&m); drop(m); others(); others(); vec![s, e, h, g] } },
    Case { name: "hog of 1,200 whose parent died of a fault", may: &["hog"], make: || { let s = run("sh", None, 2); let e = run("editor", Some(&s), 100); let m = run("mid", Some(&s), 5); let h = run("hog", Some(&m), 1200); m.finish(11); m.end(None); drop(m); others(); others(); vec![s, e, h] } },
    Case { name: "nine orphans of 120, an editor of 100", may: &["bee"], make: || { let s = run("sh", None, 2); let e = run("editor", Some(&s), 100); let mut v = vec![s, e]; for _ in 0..9 { let m = run("mid", Some(&v[0]), 0); v.push(run("bee", Some(&m), 120)); exits(&m); drop(m); others(); others() } v } },
    Case { name: "a copy of a hog of 800 has ended, not swept", may: &["hog"], make: || { let s = run("sh", None, 2); let e = run("editor", Some(&s), 100); let h = run("hog", Some(&s), 800); let m = copy("hog", &h, 0); exits(&m); vec![s, e, h, m] } },
    Case { name: "300 of a file mapped by one, cargo 200", may: &["mapper"], make: || { let s = run("sh", None, 2); let g = run("cargo", Some(&s), 200); let m = run("mapper", Some(&s), 0); let f = map_file(&m, 300 * MB, 1); (0..300 * 256).for_each(|k| assert!(as_task(&m, || vm::fault(f + k * PAGE, 4)))); vec![s, g, m] } },
    Case { name: "server of 64 with ten workers of 100, an editor of 120", may: &["server"], make: || { let s = run("sh", None, 2); let e = run("editor", Some(&s), 120); let p = run("server", Some(&s), 64); let mut v: Vec<I> = (0..10).map(|_| copy("server", &p, 100)).collect(); v.extend([s, e, p]); v } },
    Case { name: "just under F: subshell of 127, an editor of 100", may: &["subshell"], make: || { let s = run("sh", None, 2); vec![copy("subshell", &s, 127), run("editor", Some(&s), 100), s] } },
    Case { name: "just under F: hog of 127, an editor of 100", may: &["hog"], make: || { let s = run("sh", None, 2); vec![run("hog", Some(&s), 127), run("editor", Some(&s), 100), s] } },
    Case { name: "hog of 500 gives its child 505, an editor", may: &["hog", "offer"], make: || { let s = run("sh", None, 2); let e = run("editor", Some(&s), 20); let h = run("hog", Some(&s), 500); vec![run("offer", Some(&h), 505), s, e, h] } },
    Case { name: "the typed program is the hog: 700, two children of 60", may: &["hog", "child"], make: || { let h = run("hog", None, 700); vec![run("child", Some(&h), 60), run("child", Some(&h), 60), h] } },
];

tests! {
    victims_table {
        boot(4096);
        let rules: [(&str, fn(&World) -> Vec<usize>); 4] = [("a", a), ("b", b), ("c", c), ("d", d)];
        let mut wrong = [0; 4];
        let (mut walk, mut choice) = (Duration::ZERO, Duration::ZERO);
        println!("| case (MB) | (a) | (b) | (c) | (d) |\n|---|---|---|---|---|");
        for case in CASES {
            let mut row = format!("| {} |", case.name);
            for (r, (_, rule)) in rules.iter().enumerate() {
                proc::reset_session();
                *UNITS.lock().unwrap() = (vec![], vec![]);
                let v = (case.make)();
                let free = frames::free_bytes() + pages::idle_bytes();
                let (mut back, mut asks, mut said, mut bad) = (0, 0, vec![], false);
                while back < F && proc::snapshot().iter().any(|i| i.is_live()) {
                    let t = std::time::Instant::now();
                    let w = look();
                    walk = walk.max(t.elapsed());
                    let t = std::time::Instant::now();
                    let v = known(&w);
                    let known_in = t.elapsed();
                    assert_eq!((&v.solo, &v.lca, &v.whole), (&w.solo, &w.lca, &w.whole), "{}: the books against the walk", case.name);
                    let w = v;
                    let t = std::time::Instant::now();
                    let ks = rule(&w);
                    if r == 3 { choice = choice.max(t.elapsed() + known_in) }
                    let picked: Vec<I> = ks.into_iter().map(|k| w.ps[k].clone()).filter(|i| i.is_live()).collect();
                    assert!(!picked.is_empty());
                    let guilty = |i: &I| { let n = memcard::name(i).to_string(); case.may.iter().any(|m| n.starts_with(m)) };
                    let any = w.ps.iter().any(|i| i.is_live() && guilty(i));
                    let mut names: Vec<(String, usize)> = vec![];
                    for i in &picked {
                        let n = memcard::name(i).to_string();
                        bad |= any && !guilty(i);
                        match names.iter_mut().find(|x| x.0 == n) { Some(x) => x.1 += 1, None => names.push((n, 1)) }
                        i.end(None);
                    }
                    drop((w, picked));
                    others(); others();
                    back = (frames::free_bytes() + pages::idle_bytes()).saturating_sub(free);
                    asks += 1;
                    said.push(names.iter().map(|(n, k)| if *k > 1 { format!("{k} {n}") } else { n.clone() }).collect::<Vec<_>>().join(", "));
                }
                drop(v);
                wrong[r] += bad as u32;
                said.dedup();
                row += &format!(" {}{}: {} MB{} |", if bad { "**WRONG** " } else { "" }, said.join("; then "), back / MB, if asks > 1 { format!(", {asks} asks") } else { String::new() });
                for i in proc::snapshot() { i.end(None); i.reaped.store(true, SeqCst) }
                others(); others();
                assert_eq!(proc::snapshot().iter().count(), 0);
            }
            println!("{row}");
        }
        println!("| wrong cells of {} | {} | {} | {} | {} |", CASES.len(), wrong[0], wrong[1], wrong[2], wrong[3]);
        println!("longest: the walk over all pages {walk:?}, the choice of (d) with its sums from the books {choice:?}");
    }
}
