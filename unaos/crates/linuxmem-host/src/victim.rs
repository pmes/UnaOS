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
/// Who gives each program it starts a process group of its own: a shell that somebody types in, a terminal server, a notebook server. All
/// others leave their children in their group, as make, cargo, an editor and `( )` do. An assumption of the cases, not read from programs.
const GROUPS: [&str; 12] = ["sh", "sh2", "bash", "ash", "bsh", "csh", "esh", "sha", "shb", "shc", "tmux", "notebook"];
fn group(i: &I, dad: Option<&I>) {
    let own = dad.is_none_or(|d| GROUPS.contains(&memcard::name(d).to_string().as_str()));
    i.pgid.store(if own { i.pid } else { dad.unwrap().pgid.load(SeqCst) }, SeqCst);
}
/// `dad` forks, and the child runs another program that takes `mib` MiB.
fn run(name: &str, dad: Option<&I>, mib: u64) -> I {
    let i = mk(name, dad.map_or(0, |d| d.pid), AddrSpace::new().unwrap(), dad.map(|d| &**d)).unwrap();
    group(&i, dad);
    let from = dad.map_or(0, unit);
    { let mut u = UNITS.lock().unwrap(); let n = u.1.len(); u.1.push(from); u.0.push((i.pid, n)); }
    MADE.lock().unwrap().push((i.pid, dad.map_or(0, |d| d.pid), true));
    fill_own(&i, mib);
    i
}
/// `dad` forks, and the child stays the same program and takes `mib` MiB more.
fn copy(name: &str, dad: &I, mib: u64) -> I {
    let i = fork(dad, name).unwrap();
    group(&i, Some(dad));
    let n = unit(dad);
    UNITS.lock().unwrap().0.push((i.pid, n));
    MADE.lock().unwrap().push((i.pid, dad.pid, false));
    if mib > 0 { fill_own(&i, mib) }
    i
}

/// What comes back at most: the rule rather ends one who gives less than it thinks than that it does not see a large one.
fn sum(who: u64) -> u64 { let (n, more) = l::holders::comes_back(who); n + more }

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
    let back = |ks: &[usize]| sum(ks.iter().fold(0, |m, k| m | 1 << w.ps[*k].books.number)) * PAGE + ks.iter().map(|k| w.ps[*k].books.size() - w.ps[*k].books.pages.load(Relaxed) as u64 * PAGE).sum::<u64>();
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
    /// Bytes that come back if `ks` end, from the books: no lock of theirs is taken. What they share with programs that are ending already
    /// comes back with them; what those give by themselves is not theirs.
    fn back(&self, ks: &[usize]) -> u64 {
        let going = oom::all_coming(&proc::snapshot(), NOW.load(Relaxed)).who;
        (sum(ks.iter().fold(going, |m, k| m | 1 << self.ps[*k].books.number)) - sum(going)) * PAGE + ks.iter().map(|k| self.ps[*k].books.size() - self.ps[*k].books.pages.load(Relaxed) as u64 * PAGE).sum::<u64>()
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
/// The process that heads the node of `pid`: one that runs a program of its own, or a fork that has started one; any other fork is in its maker's.
fn head(made: &[(u32, u32, bool)], pid: u32) -> u32 {
    let Some((_, dad, own)) = made.iter().find(|m| m.0 == pid) else { return pid };
    if *own || made.iter().any(|m| m.1 == pid && m.2) { pid } else { head(made, *dad) }
}
/// What a candidate changes of (d).
#[derive(Clone, Copy, Default)]
struct Change {
    /// A fork that has started a program is a node of its own.
    node: bool,
    /// The top of the branch that ends is `spared`, once, when what hangs under it gives as much as it holds and `F`.
    spare: bool,
    /// A copy is measured against the other copies (twice what any of them holds), not against the rest of its unit.
    like: bool,
    /// It is asked again only when nothing has come back, not until `F` has.
    lacking: bool,
    /// What hangs under the top is no swarm when it is of several process groups: the largest group ends alone.
    group: bool,
    /// The top is spared when what hangs under it gives `F`, also when it holds more itself.
    any: bool,
}
const D: Change = Change { node: false, spare: false, like: false, lacking: false, group: false, any: false };
const G: Change = Change { node: true, spare: true, like: true, lacking: true, group: false, any: false };
const N: usize = 9;
const RULES: [(&str, Option<Change>); N] = [
    ("(a)", None), ("(b)", None), ("(c)", None), ("(d)", Some(D)),
    ("(e)", Some(Change { node: true, spare: true, lacking: true, ..D })),
    ("(f)", Some(Change { like: true, ..D })),
    ("(g)", Some(G)),
    ("(g3)", Some(Change { group: true, ..G })),
    ("(g4)", Some(Change { group: true, any: true, ..G })),
];
/// (d) to (g4), from the books alone. `spared`: the tops that were spared, and the last pid there was then: only what a top has started since
/// counts against it (the fresh reader's third read). The first program: its end is the end of the run. While it holds less than `F` by itself, the largest
/// of its branches and of its copies goes, however small.
fn pick(w: &World, by: Change, spared: &mut Vec<(u32, u32)>) -> Vec<usize> {
    let mut made = MADE.lock().unwrap().clone();
    if !by.node { made = made.iter().map(|m| (m.0, if m.2 { m.1 } else { head_plain(&made, m.0) }, m.2)).collect() }
    let node: Vec<u32> = w.ps.iter().map(|i| if by.node { head(&made, i.pid) } else { head_plain(&made, i.pid) }).collect();
    let of = |pid: u32| if by.node { head(&made, pid) } else { head_plain(&made, pid) };
    let first = made[0].0;
    let up = |h: u32| {
        let mut h = h;
        loop {
            match made.iter().find(|m| m.0 == h) { Some(m) if h != first && m.1 != 0 => h = of(m.1), _ => return first }
            if node.contains(&h) || h == first { return h }
        }
    };
    let mut nodes = node.clone(); nodes.sort(); nodes.dedup();
    let members = |h: u32| (0..node.len()).filter(|k| node[*k] == h).collect::<Vec<_>>();
    let under = |top: u32| (0..node.len()).filter(|k| { let mut h = node[*k]; loop { if h == top { return true } if h == first { return false } h = up(h) } }).collect::<Vec<_>>();
    let all = |h: u32| w.back(&under(h));
    let own = |h: u32| w.back(&members(h));
    let copies = |h: u32| members(h).into_iter().filter(|k| w.ps[*k].pid != h).collect::<Vec<_>>();
    let mut top = first;
    while let Some(c) = nodes.iter().copied().filter(|c| *c != first && up(*c) == top).max_by_key(|c| (all(*c), *c)) {
        let a = all(c);
        if top == first {
            let alone = w.back(&members(first).into_iter().filter(|k| w.ps[*k].pid == first).collect::<Vec<_>>());
            if alone < F {
                match copies(first).into_iter().max_by_key(|k| (w.back(&[*k]), *k)) { Some(k) if w.back(&[k]) >= a => return vec![k], _ => {} }
            } else if a < own(first) { break }
        } else if a < own(top) || a < F { break }
        top = c;
    }
    let mut cs = copies(top);
    let solo = |k: usize| w.back(&[k]);
    cs.sort_by_key(|k| core::cmp::Reverse((solo(*k), *k)));
    if let Some(k) = cs.first().filter(|k| solo(**k) >= F || top == first) {
        let rest = own(top) - cs.iter().map(|k| solo(*k)).sum::<u64>();
        if if by.like { cs.get(1).is_none_or(|o| solo(*k) >= 2 * solo(*o)) } else { solo(*k) > rest } { return vec![*k] }
    }
    let kids: Vec<usize> = under(top).into_iter().filter(|k| node[*k] != top).collect();
    if by.spare && !kids.is_empty() && w.back(&kids) >= if by.any { F } else { F.max(own(top)) } {
        if by.group {
            // The branches under the top by the group of the program that heads each.
            let mut of: Vec<(u32, Vec<usize>)> = vec![];
            for c in nodes.iter().copied().filter(|c| *c != first && up(*c) == top) {
                let g = w.ps.iter().find(|i| i.pid == c).or(members(c).first().map(|k| &w.ps[*k])).unwrap().pgid.load(SeqCst);
                match of.iter_mut().find(|x| x.0 == g) { Some(x) => x.1.extend(under(c)), None => of.push((g, under(c))) }
            }
            if of.len() > 1 { return of.into_iter().max_by_key(|x| (w.back(&x.1), x.0)).unwrap().1 }
        }
        match spared.iter().find(|x| x.0 == top) {
            None => { spared.push((top, made.last().unwrap().0)); return kids }
            Some((_, last)) => {
                let since: Vec<usize> = kids.iter().copied().filter(|k| w.ps[*k].pid > *last).collect();
                if since.is_empty() || w.back(&since) < F { return kids }
            }
        }
    }
    under(top)
}
/// As [`head`], but a fork is always in its maker's node.
fn head_plain(made: &[(u32, u32, bool)], pid: u32) -> u32 {
    match made.iter().find(|m| m.0 == pid) { Some(m) if !m.2 => head_plain(made, m.1), _ => pid }
}
fn choose(r: usize, w: &World, spared: &mut Vec<(u32, u32)>) -> Vec<usize> {
    let ks = match (r, RULES[r].1) { (_, Some(by)) => pick(w, by, spared), (0, _) => a(w), (1, _) => b(w), _ => c(w) };
    // The kernel ends the run with its first program.
    let first = MADE.lock().unwrap()[0].0;
    if ks.iter().any(|k| w.ps[*k].pid == first) { (0..w.ps.len()).collect() } else { ks }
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
    include_str!("../../../../docs/dev/evidence/selfhost/runs/cases-fresh-22.txt").split("\ncase ").skip(1).map(|c| {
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

fn sh() -> I { run("sh", None, 2) }
include!("../../../../docs/dev/evidence/selfhost/runs/cases-harness-16.in");
/// The harness writer's cases, their text as it was (`probe3/table.rs`).
fn harness() -> Vec<One> {
    REAL.iter().map(|c| One { name: c.name.into(), may: c.may.iter().map(|m| m.to_string()).collect(), whole: false, make: Box::new(c.make) }).collect()
}

/// What happens beside the choice: `(who, MB)` grows by so much between each choice and its ending; a second program asks after the
/// ending and before anything has gone.
#[derive(Clone, Copy, Default)]
struct Beside { grows: Option<(&'static str, u64)>, second: bool, /// The second asks as the kernel does: while memory is coming nobody is chosen for it.
    waits: bool }

fn clean() {
    for i in proc::snapshot() { i.end(None); i.reaped.store(true, SeqCst) }
    others(); others(); others();
    assert_eq!(proc::snapshot().iter().count(), 0);
    proc::reset_session();
    *UNITS.lock().unwrap() = (vec![], vec![]);
    MADE.lock().unwrap().clear();
}

/// Every rule on every case, and what is ended is ended by the kernel's own code. Asked until F has come back, or by those with `lacking`
/// until anything has.
fn table(cases: Vec<One>, beside: Beside) {
    if arch::memory::POOL.get().is_none() { boot(4608) }
    let (mut wrong, mut innocent) = ([0; N], [0; N]);
    let mut choice = Duration::ZERO;
    println!("| case (MB) |{}\n|---|{}", RULES.map(|r| format!(" {} |", r.0)).concat(), "---|".repeat(N));
    for case in &cases {
        let mut row = format!("| {} |", case.name);
        for r in 0..N {
            clean();
            let v = (case.make)();
            let free = frames::free_bytes() + pages::idle_bytes();
            let (mut back, mut asks, mut said, mut bad, mut spared) = (0, 0, vec![], false, vec![]);
            while back < if RULES[r].1.is_some_and(|c| c.lacking) { 1 } else { F } && proc::snapshot().iter().any(|i| i.is_live()) {
                let mut rounds = 1 + beside.second as u32;
                while rounds > 0 {
                    rounds -= 1;
                    if beside.waits && oom::all_coming(&proc::snapshot(), NOW.load(Relaxed)).any { continue }
                    let w = look();
                    let v = known(&w);
                    assert_eq!((&v.solo, &v.lca, &v.whole), (&w.solo, &w.lca, &w.whole), "{}: the books against the walk", case.name);
                    let w = v;
                    let t = std::time::Instant::now();
                    let ks = choose(r, &w, &mut spared);
                    if r > 3 { choice = choice.max(t.elapsed()) }
                    let any = w.ps.iter().any(|i| i.is_live() && !i.is_ending() && case.guilty(i));
                    let picked: Vec<I> = ks.into_iter().map(|k| w.ps[k].clone()).filter(|i| i.is_live() && !i.is_ending()).collect();
                    if let Some((n, mb)) = beside.grows {
                        for i in w.ps.iter().filter(|i| i.is_live() && memcard::name(i).to_string() == n) { fill_own(i, mb) }
                    }
                    let mut names: Vec<(String, usize)> = vec![];
                    for i in &picked {
                        let n = memcard::name(i).to_string();
                        let n = if case.whole { n.trim_end_matches(|c: char| c.is_ascii_digit()).to_string() } else { n };
                        bad |= any && !case.guilty(i);
                        innocent[r] += !case.guilty(i) as u32;
                        match names.iter_mut().find(|x| x.0 == n) { Some(x) => x.1 += 1, None => names.push((n, 1)) }
                        i.end(None);
                    }
                    asks += 1;
                    if !names.is_empty() { said.push(names.iter().map(|(n, k)| if *k > 1 { format!("{k} {n}") } else { n.clone() }).collect::<Vec<_>>().join(", ")) }
                }
                others(); others();
                back = (frames::free_bytes() + pages::idle_bytes()).saturating_sub(free);
                assert!(asks < 80);
            }
            drop(v);
            wrong[r] += bad as u32;
            said.dedup();
            row += &format!(" {}{} |", if bad { "**WRONG** " } else { "" }, said.join("; then "));
        }
        println!("{row}");
    }
    clean();
    println!("| wrong of {} |{}", cases.len(), wrong.map(|n| format!(" {n} |")).concat());
    println!("| innocents ended |{}", innocent.map(|n| format!(" {n} |")).concat());
    println!("longest choice of (e) to (g4): {choice:?}");
}
fn one(name: &str, may: &[&str], make: fn() -> Vec<I>) -> One { One { name: name.into(), may: may.iter().map(|m| m.to_string()).collect(), whole: false, make: Box::new(make) } }

tests! {
    victims_ours { table(mine(), Beside::default()) }
    victims_fresh { table(readers(), Beside::default()) }
    victims_harness { table(harness(), Beside::default()) }

    /// The layouts of a03, a05, a06 and a11 under a shell, and all typed in one shell: what each candidate would do there.
    victims_restated {
        let v = vec![
            one("r03 hog 300; cargo 60, small 100", &["hog"], || { let s = sh(); vec![run("hog", Some(&s), 300), run("cargo", Some(&s), 60), run("small", Some(&s), 100), s] }),
            one("r05 parent 300 with twelve copies; cargo 40, small 150", &["parent", "kid"], || { let s = sh(); let p = run("parent", Some(&s), 300); let mut v: Vec<I> = (0..12).map(|_| copy("kid", &p, 0)).collect(); v.extend([run("cargo", Some(&s), 40), run("small", Some(&s), 150), s, p]); v }),
            one("r06 twelve of 34 with one starter; cargo 40", &["bomb", "starter"], || { let s = sh(); let c = run("cargo", Some(&s), 40); let p = run("starter", Some(&s), 1); let mut v: Vec<I> = (0..12).map(|_| run("bomb", Some(&p), 34)).collect(); v.extend([s, c, p]); v }),
            one("r11 mapper of 300 of a file; cargo 200, small 100", &["mapper"], || { let s = sh(); let m = run("mapper", Some(&s), 0); let f = map_file(&m, 300 * MB, 1); (0..300 * 256).for_each(|k| assert!(as_task(&m, || vm::fault(f + k * PAGE, 4)))); vec![run("cargo", Some(&s), 200), run("small", Some(&s), 100), s, m] }),
            one("r07 twelve jobs of 34 and cargo 40 typed in one shell", &["cargo", "job"], || { let s = sh(); let mut v: Vec<I> = (0..12).map(|_| run("job", Some(&s), 34)).collect(); v.extend([run("cargo", Some(&s), 40), s]); v }),
        ];
        table(v, Beside::default())
    }

    /// One helper on either side of 128 MB.
    victims_edge {
        let mut v = vec![];
        for mb in [126, 127, 128, 129] {
            v.push(One { name: format!("editor 100, helpers {mb}, 120, 60, 5"), may: vec!["helper".into()], whole: false, make: Box::new(move || {
                let s = run("sh", None, 2);
                let e = run("editor", Some(&s), 100);
                let mut v: Vec<I> = [mb, 120, 60, 5].iter().map(|m| run("helper", Some(&e), *m)).collect();
                v.extend([s, e]);
                v
            }) });
        }
        table(v, Beside::default())
    }

    victims_one_grows {
        let v = vec![
            one("hog of 110, 100 more between each choice and its ending; editor 150", &["hog"], || { let s = run("sh", None, 2); vec![run("hog", Some(&s), 110), run("editor", Some(&s), 150), s] }),
            one("hog of 300, 100 more; editor 150", &["hog"], || { let s = run("sh", None, 2); vec![run("hog", Some(&s), 300), run("editor", Some(&s), 150), s] }),
            one("cargo 60, its hog of 90 and 100 more, another rustc 80; editor 100", &["hog", "rustc", "cargo"], || { let s = run("sh", None, 2); let g = run("cargo", Some(&s), 60); vec![run("hog", Some(&g), 90), run("rustc", Some(&g), 80), run("editor", Some(&s), 100), s, g] }),
        ];
        table(v, Beside { grows: Some(("hog", 100)), ..Beside::default() })
    }

    /// The second asks at once, without the kernel's wait and with it.
    victims_a_second_asks { for waits in [false, true] {
        if waits { clean() }
        println!("{}", if waits { "With the kernel's wait:" } else { "Without a wait:" });
        let v = vec![
            one("hog of 800, editor 100", &["hog"], || { let s = run("sh", None, 2); vec![run("hog", Some(&s), 800), run("editor", Some(&s), 100), s] }),
            one("an editor of 100 with helpers of 127, 120, 60", &["helper"], || { let s = run("sh", None, 2); let e = run("editor", Some(&s), 100); let mut v: Vec<I> = [127, 120, 60].iter().map(|m| run("helper", Some(&e), *m)).collect(); v.extend([s, e]); v }),
            one("make with ten cc of 90, editor 100", &["cc", "make"], || { let s = run("sh", None, 2); let g = run("make", Some(&s), 5); let mut v: Vec<I> = (0..10).map(|_| run("cc", Some(&g), 90)).collect(); v.extend([run("editor", Some(&s), 100), s, g]); v }),
            one("a server of 64 with ten copies of 100, one of 400, editor 120", &["wild"], || { let s = run("sh", None, 2); let p = run("server", Some(&s), 64); let mut v: Vec<I> = (0..10).map(|_| copy("server", &p, 100)).collect(); v.extend([copy("wild", &p, 400), run("editor", Some(&s), 120), s, p]); v }),
        ];
        table(v, Beside { second: true, waits, ..Beside::default() })
    } }

    /// Spared once: a starter that makes its swarm again ends with it the next time.
    victims_a_starter_is_spared_once {
        boot(2048);
        let s = run("sh", None, 2);
        let make = run("bomb", Some(&s), 1);
        let mut spared = vec![];
        for time in 0..2 {
            let v: Vec<I> = (0..12).map(|_| run("bee", Some(&make), 34)).collect();
            let w = known(&look());
            let ks = choose(6, &w, &mut spared);
            assert!(ks.iter().all(|k| w.ps[*k].pid != s.pid));
            assert_eq!((ks.len(), ks.iter().any(|k| w.ps[*k].pid == make.pid)), (12 + time, time == 1));
            for k in ks { w.ps[k].end(None) }
            drop((w, v)); others(); others();
        }
    }
}
