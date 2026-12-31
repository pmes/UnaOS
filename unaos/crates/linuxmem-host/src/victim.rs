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
/// Of each process that was made: who forked it, and whether it runs a program of its own, for the nodes of (e).
static MADE: std::sync::Mutex<Vec<(u32, u32, bool)>> = std::sync::Mutex::new(vec![]);
fn unit(i: &I) -> usize { UNITS.lock().unwrap().0.iter().find(|u| u.0 == i.pid).unwrap().1 }

fn fill_own(i: &I, mib: u64) { let v = map(i, mib.max(1) * MB, true) as u64; (0..mib * 256).for_each(|k| assert!(touch(i, v + k * PAGE))) }
/// `dad` forks, and the child runs another program that takes `mib` MiB.
fn run(name: &str, dad: Option<&I>, mib: u64) -> I {
    let i = mk(name, dad.map_or(0, |d| d.pid), AddrSpace::new().unwrap(), dad.map(|d| &**d)).unwrap();
    let from = dad.map_or(0, unit);
    { let mut u = UNITS.lock().unwrap(); let n = u.1.len(); u.1.push(from); u.0.push((i.pid, n)); }
    MADE.lock().unwrap().push((i.pid, dad.map_or(0, |d| d.pid), true));
    fill_own(&i, mib);
    i
}
/// `dad` forks, and the child stays the same program and takes `mib` MiB more.
fn copy(name: &str, dad: &I, mib: u64) -> I {
    let i = fork(dad, name).unwrap();
    let n = unit(dad);
    UNITS.lock().unwrap().0.push((i.pid, n));
    MADE.lock().unwrap().push((i.pid, dad.pid, false));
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
    /// Bytes that come back if `ks` end, from the books: no lock of theirs is taken.
    fn back(&self, ks: &[usize]) -> u64 {
        l::holders::comes_back(ks.iter().fold(0, |m, k| m | 1 << self.ps[*k].books.number)) * PAGE + ks.iter().map(|k| self.ps[*k].books.size() - self.ps[*k].books.pages.load(Relaxed) as u64 * PAGE).sum::<u64>()
    }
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

/// The process that heads the node of `pid`: one that runs a program of its own, or a fork that has started one; any other fork is in its maker's.
fn head(made: &[(u32, u32, bool)], pid: u32) -> u32 {
    let Some((_, dad, own)) = made.iter().find(|m| m.0 == pid) else { return pid };
    if *own || made.iter().any(|m| m.1 == pid && m.2) { pid } else { head(made, *dad) }
}
/// (e) (d) with the reader's four changes: such a fork is a node of its own; the top of the branch that ends is `spared`, once, when what
/// hangs under it gives as much as it holds and `f`; it is asked again only when nothing came back; and it reads the books alone.
fn e(w: &World, f: u64, spared: &mut Vec<u32>) -> Vec<usize> {
    let made = MADE.lock().unwrap().clone();
    let node: Vec<u32> = w.ps.iter().map(|i| head(&made, i.pid)).collect();
    let first = node[0];
    let up = |h: u32| {
        let mut h = h;
        loop {
            match made.iter().find(|m| m.0 == h) { Some(m) if h != first && m.1 != 0 => h = head(&made, m.1), _ => return first }
            if node.contains(&h) { return h }
        }
    };
    let mut nodes = node.clone(); nodes.sort(); nodes.dedup();
    let members = |h: u32| (0..node.len()).filter(|k| node[*k] == h).collect::<Vec<_>>();
    let under = |top: u32| (0..node.len()).filter(|k| { let mut h = node[*k]; loop { if h == top { return true } if h == first { return false } h = up(h) } }).collect::<Vec<_>>();
    let all = |h: u32| w.back(&under(h));
    let own = |h: u32| w.back(&members(h));
    let mut top = first;
    while let Some(c) = nodes.iter().copied().filter(|c| *c != first && up(*c) == top).max_by_key(|c| (all(*c), *c)) {
        let (a, o) = (all(c), own(top));
        if !(a >= o && a >= f || top == first && (o < f && a > o || a >= o)) { break }
        top = c;
    }
    let m = members(top);
    let copies: u64 = m[1..].iter().map(|k| w.solo[*k]).sum();
    if let Some(k) = m[1..].iter().copied().max_by_key(|k| (w.solo[*k], *k)).filter(|k| w.solo[*k] > own(top) - copies && (w.solo[*k] >= f || top == first)) { return vec![k] }
    let kids: Vec<usize> = under(top).into_iter().filter(|k| node[*k] != top).collect();
    if !kids.is_empty() && !spared.contains(&top) && w.back(&kids) >= f.max(own(top)) { spared.push(top); return kids }
    under(top)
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

/// A case of either list: its name, who may go, whether a name must be one of those whole, and how it is made.
struct One { name: String, may: Vec<String>, whole: bool, make: Box<dyn Fn() -> Vec<I>> }
impl One {
    fn guilty(&self, i: &I) -> bool {
        let n = memcard::name(i).to_string();
        self.may.iter().any(|m| if self.whole { n.trim_end_matches(|c: char| c.is_ascii_digit()) == m } else { n.starts_with(m.as_str()) })
    }
}
fn mine() -> Vec<One> {
    CASES.iter().map(|c| One { name: c.name.into(), may: c.may.iter().map(|m| m.to_string()).collect(), whole: false, make: Box::new(c.make) }).collect()
}
/// The second reader's cases, their file as it was committed before any rule ran on it (`b382fa176`).
fn readers() -> Vec<One> {
    include_str!("cases-advmem2.txt").split("\ncase ").skip(1).map(|c| {
        let (first, rest) = c.split_once('\n').unwrap();
        let (name, may) = first.rsplit_once(" | ").unwrap();
        let lines: Vec<String> = rest.lines().map(|l| l.to_string()).collect();
        One { name: name.into(), may: may.split(',').map(|m| m.to_string()).collect(), whole: true, make: Box::new(move || {
            let mut v: Vec<(String, I)> = vec![];
            for l in &lines {
                let w: Vec<&str> = l.split_whitespace().collect();
                let of = |v: &[(String, I)], n: &str| v.iter().find(|x| x.0 == n).map(|x| x.1.clone());
                match w[..] {
                    [n, "=", "run", dad, mb] => { let i = run(n, of(&v, dad).as_ref(), mb.parse().unwrap()); v.push((n.into(), i)) }
                    [n, "=", "copy", dad, mb] => { let i = copy(n, &of(&v, dad).unwrap(), mb.parse().unwrap()); v.push((n.into(), i)) }
                    ["shared", n, mb] => { let (i, mb) = (of(&v, n).unwrap(), mb.parse::<u64>().unwrap()); let a = vm::mmap(&mut i.lp.lock(), 0, mb * MB, 3, 0x4021, u64::MAX, 0) as u64; (0..mb * 256).for_each(|k| assert!(touch(&i, a + k * PAGE))) }
                    ["exit", n] => { let k = v.iter().position(|x| x.0 == n).unwrap(); let (_, i) = v.remove(k); exits(&i); drop(i); others(); others() }
                    ["passes", _, n] => (0..n.parse().unwrap()).for_each(|_| { proc::new_pid(); }),
                    _ => panic!("{l}"),
                }
            }
            v.into_iter().map(|x| x.1).collect()
        }) }
    }).collect()
}

/// Every rule on every case, and what is ended is ended by the kernel's own code. (a) to (d) are asked until F has come back, (e) until
/// anything has. In the last lines: the wrong cells when each is asked once, and those of (e) with another F.
fn table(cases: Vec<One>) {
    boot(4608);
    const OTHER: [u64; 9] = [1, 16, 32, 64, 112, 144, 192, 256, 384];
    let (mut wrong, mut innocent, mut once, mut other) = ([0; 5], [0; 5], [0; 5], [0; 9]);
    let mut few = [0; 9]; // cells where what ends first gives less than 128 MB
    let (mut walk, mut choice) = (Duration::ZERO, Duration::ZERO);
    println!("| case (MB) | (a) | (b) | (c) | (d) | (e) |\n|---|---|---|---|---|---|");
    for case in &cases {
        let mut row = format!("| {} |", case.name);
        for r in 0..5 {
            proc::reset_session();
            *UNITS.lock().unwrap() = (vec![], vec![]);
            MADE.lock().unwrap().clear();
            let v = (case.make)();
            let free = frames::free_bytes() + pages::idle_bytes();
            let (mut back, mut asks, mut said, mut bad, mut spared) = (0, 0, vec![], false, vec![]);
            while back < if r == 4 { 1 } else { F } && proc::snapshot().iter().any(|i| i.is_live()) {
                let t = std::time::Instant::now();
                let w = look();
                walk = walk.max(t.elapsed());
                let v = known(&w);
                assert_eq!((&v.solo, &v.lca, &v.whole), (&w.solo, &w.lca, &w.whole), "{}: the books against the walk", case.name);
                let w = v;
                let wrongly = |ks: &[usize]| w.ps.iter().any(|i| i.is_live() && case.guilty(i)) && ks.iter().any(|k| w.ps[*k].is_live() && !case.guilty(&w.ps[*k]));
                if r == 4 && asks == 0 { for (n, f) in OTHER.iter().enumerate() { let ks = e(&w, f * MB, &mut vec![]); other[n] += wrongly(&ks) as u32; few[n] += (w.back(&ks) < F) as u32 } }
                let t = std::time::Instant::now();
                let ks = match r { 0 => a(&w), 1 => b(&w), 2 => c(&w), 3 => d(&w), _ => e(&w, F, &mut spared) };
                if r == 4 { choice = choice.max(t.elapsed()) }
                bad |= wrongly(&ks);
                if asks == 0 { once[r] += wrongly(&ks) as u32 }
                let picked: Vec<I> = ks.into_iter().map(|k| w.ps[k].clone()).filter(|i| i.is_live()).collect();
                assert!(!picked.is_empty());
                let mut names: Vec<(String, usize)> = vec![];
                for i in &picked {
                    let n = memcard::name(i).to_string();
                    let n = if case.whole { n.trim_end_matches(|c: char| c.is_ascii_digit()).to_string() } else { n };
                    innocent[r] += !case.guilty(i) as u32;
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
            row += &format!(" {}{}: {}{} |", if bad { "**WRONG** " } else { "" }, said.join("; then "), back / MB, if asks > 1 { format!(", {asks} asks") } else { String::new() });
            for i in proc::snapshot() { i.end(None); i.reaped.store(true, SeqCst) }
            others(); others();
            assert_eq!(proc::snapshot().iter().count(), 0);
        }
        println!("{row}");
    }
    let line = |what: &str, n: [u32; 5]| println!("| {what} | {} | {} | {} | {} | {} |", n[0], n[1], n[2], n[3], n[4]);
    line(&format!("wrong cells of {}", cases.len()), wrong);
    line("programs ended that a person would keep", innocent);
    line("wrong cells when each is asked once", once);
    println!("wrong cells of (e) with F = {OTHER:?} MB: {other:?}; cells where the first ending gives less than 128 MB: {few:?}");
    println!("longest: the walk over all pages {walk:?}, the whole choice of (e) {choice:?}");
}

tests! {
    victims_table { table(mine()) }
    victims_table_of_the_reader { table(readers()) }

    /// The reader's worst case: an editor and its helpers, the largest on either side of F. The editor stays; what changes with one
    /// megabyte is whether one helper ends or all of them.
    victims_an_editor_is_not_lost_for_a_megabyte {
        boot(2048);
        for mb in [100, 126, 127, 128, 129, 140] {
            proc::reset_session();
            *UNITS.lock().unwrap() = (vec![], vec![]);
            MADE.lock().unwrap().clear();
            let s = run("sh", None, 2);
            let ed = run("editor", Some(&s), 100);
            let v: Vec<I> = [mb, 120, 60, 5].iter().map(|m| run("helper", Some(&ed), *m)).collect();
            let w = known(&look());
            let (ks, old) = (e(&w, F, &mut vec![]), d(&w));
            println!("   largest helper {mb}: (e) ends {} helpers, editor {}; (d) editor {}", ks.iter().filter(|k| w.ps[**k].pid > ed.pid).count(), if ks.iter().any(|k| w.ps[*k].pid == ed.pid) { "ends" } else { "stays" }, if old.iter().any(|k| w.ps[*k].pid == ed.pid) { "ends" } else { "stays" });
            assert!(ks.iter().all(|k| w.ps[*k].pid > ed.pid), "the editor ends with a helper of {mb}");
            drop((w, s, ed, v));
            for i in proc::snapshot() { i.end(None); i.reaped.store(true, SeqCst) }
            others(); others();
        }
    }

    /// Spared once: a starter that makes its swarm again ends with it the next time.
    victims_a_starter_is_spared_once {
        boot(2048);
        let s = run("sh", None, 2);
        let make = run("bomb", Some(&s), 1);
        let mut spared = vec![];
        for time in 0..2 {
            let v: Vec<I> = (0..12).map(|_| run("bee", Some(&make), 34)).collect();
            let w = known(&look());
            let ks = e(&w, F, &mut spared);
            assert!(ks.iter().all(|k| w.ps[*k].pid != s.pid));
            assert_eq!((ks.len(), ks.iter().any(|k| w.ps[*k].pid == make.pid)), (12 + time, time == 1));
            for k in ks { w.ps[k].end(None) }
            drop((w, v)); others(); others();
        }
    }
}
