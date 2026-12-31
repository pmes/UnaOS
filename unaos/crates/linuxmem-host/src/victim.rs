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
    if dad.is_some() { proc::starts(&i) }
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
fn sum(who: l::who::Who) -> u64 { let (n, more) = l::holders::comes_back(who); n + more }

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
    let back = |ks: &[usize]| sum(ks.iter().map(|k| w.ps[*k].books.number as usize).collect()) * PAGE + ks.iter().map(|k| w.ps[*k].books.size() - w.ps[*k].books.pages.load(Relaxed) as u64 * PAGE).sum::<u64>();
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
        (sum(going | ks.iter().map(|k| self.ps[*k].books.number as usize).collect()) - sum(going) + ks.iter().map(|k| self.ps[*k].books.tables.load(Relaxed) as u64).sum::<u64>()) * PAGE
    }
    /// Without those that are ending: they are chosen no more, and in no sum.
    fn living(&self) -> World {
        let on: Vec<usize> = (0..self.ps.len()).filter(|k| self.ps[*k].is_live() && !self.ps[*k].is_ending()).collect();
        let of = |v: &Vec<u64>| on.iter().map(|k| v[*k]).collect();
        World { ps: on.iter().map(|k| self.ps[*k].clone()).collect(), unit: on.iter().map(|k| self.unit[*k]).collect(), dad: on.iter().map(|k| self.dad[*k].and_then(|d| on.iter().position(|x| *x == d))).collect(), solo: of(&self.solo), lca: of(&self.lca), whole: self.whole.clone() }
    }
    fn below(&self, top: usize) -> Vec<usize> { (0..self.ps.len()).filter(|k| { let mut k = Some(*k); while let Some(x) = k { if x == top { return true } k = self.dad[x] } false }).collect() }
    fn members(&self, u: usize) -> Vec<usize> { (0..self.ps.len()).filter(|k| self.unit[*k] == u).collect() }
}

/// The process that heads the node of `pid`: one that runs a program of its own, or a fork that has started one; any other fork is in its maker's.
fn head(made: &[(u32, u32, bool)], pid: u32) -> u32 {
    let Some((_, dad, own)) = made.iter().find(|m| m.0 == pid) else { return pid };
    if *own || made.iter().any(|m| m.1 == pid && m.2) { pid } else { head(made, *dad) }
}
/// How the branch that is chosen ends.
#[derive(Clone, Copy, PartialEq)]
enum How {
    /// Without its top, once, when what hangs under the top gives as much as the top holds and `F`.
    Once,
    /// The same, but a top that was spared goes only for what it has started since, when that gives `F`.
    Since,
    /// First the deepest part of it that gives `F`; the rest when a page is lacking still.
    Steps,
}
/// The six that are left. `true`: what hangs under a top is no swarm when it is of several process groups; the largest group ends alone.
const N: usize = 6;
const RULES: [(&str, How, bool); N] = [("(g)", How::Once, false), ("(g+since)", How::Since, false), ("(g2)", How::Steps, false), ("(g), groups", How::Once, true), ("(g+since), groups", How::Since, true), ("(g2), groups", How::Steps, true)];
/// What is remembered from one choice to the next: the tops that were spared, with the last pid there was then; the rest of a branch.
#[derive(Default)]
struct Kept { spared: Vec<(u32, u32)>, rest: Vec<u32> }

/// From the books alone. The first program: its end is the end of the run. While it holds less than `F` by itself, the largest of its
/// branches and of its copies goes, however small.
fn pick(w: &World, how: How, groups: bool, kept: &mut Kept) -> Vec<usize> {
    let rest = std::mem::take(&mut kept.rest);
    let left: Vec<usize> = (0..w.ps.len()).filter(|k| rest.contains(&w.ps[*k].pid)).collect();
    if !left.is_empty() { return left }
    let made = MADE.lock().unwrap().clone();
    let node: Vec<u32> = w.ps.iter().map(|i| head(&made, i.pid)).collect();
    let first = made[0].0;
    let up = |mut h: u32| loop {
        match made.iter().find(|m| m.0 == h) { Some(m) if h != first && m.1 != 0 => h = head(&made, m.1), _ => return first }
        if node.contains(&h) || h == first { return h }
    };
    let mut nodes = node.clone(); nodes.sort(); nodes.dedup();
    let members = |h: u32| (0..node.len()).filter(|k| node[*k] == h).collect::<Vec<_>>();
    let branch = |top: u32| (0..node.len()).filter(|k| { let mut h = node[*k]; loop { if h == top { return true } if h == first { return false } h = up(h) } }).collect::<Vec<_>>();
    let hang = |top: u32| branch(top).into_iter().filter(|k| node[*k] != top).collect::<Vec<_>>();
    let kids = |top: u32| nodes.iter().copied().filter(|c| *c != first && up(*c) == top).collect::<Vec<_>>();
    let big = |top: u32| kids(top).into_iter().map(|c| (w.back(&branch(c)), c)).max();
    let own = |h: u32| w.back(&members(h));
    let copies = |h: u32| { let mut v: Vec<(u64, usize)> = members(h).into_iter().filter(|k| w.ps[*k].pid != h).map(|k| (w.back(&[k]), k)).collect(); v.sort(); v.reverse(); v };
    // One copy that holds twice what any other does.
    let odd = |h: u32| { let c = copies(h); c.first().filter(|x| (x.0 >= F || h == first) && c.get(1).is_none_or(|y| x.0 >= 2 * y.0)).map(|x| vec![x.1]) };
    // What hangs under `top` and holds as much: is it of several groups? Then the largest.
    let groups_of = |top: u32| {
        let mut of: Vec<(u32, Vec<usize>)> = vec![];
        for c in kids(top) {
            let g = w.ps.iter().find(|i| i.pid == c).unwrap_or(&w.ps[members(c)[0]]).pgid.load(SeqCst);
            match of.iter_mut().find(|x| x.0 == g) { Some(x) => x.1.extend(branch(c)), None => of.push((g, branch(c))) }
        }
        (groups && of.len() > 1 && w.back(&hang(top)) >= own(top)).then_some(of)
    };
    let group = |top: u32| groups_of(top).map(|of| of.into_iter().max_by_key(|x| (w.back(&x.1), x.0)).unwrap().1);
    let mut top = first;
    while let Some((a, c)) = big(top) {
        if top == first {
            let alone = w.back(&members(first).into_iter().filter(|k| w.ps[*k].pid == first).collect::<Vec<_>>());
            if alone < F {
                if let Some(x) = copies(first).first() && x.0 >= a { return vec![x.1] }
            } else if a < own(first) { break }
        } else if a < own(top) || a < F { break }
        top = c;
    }
    if let Some(k) = odd(top) { return k }
    if how == How::Steps {
        let (mut all, mut v) = (branch(top), top);
        while let Some((_, c)) = big(v).filter(|x| x.0 >= F) {
            if let Some(of) = groups_of(v) { all = of.into_iter().map(|x| x.1).find(|g| branch(c).iter().all(|k| g.contains(k))).unwrap() }
            v = c;
            if let Some(k) = odd(v) { kept.rest = all.iter().filter(|x| !k.contains(x)).map(|x| w.ps[*x].pid).collect(); return k }
        }
        if let Some(g) = group(v) { return g }
        let part = if w.back(&hang(v)) >= F { hang(v) } else { branch(v) };
        kept.rest = all.iter().filter(|x| !part.contains(x)).map(|x| w.ps[*x].pid).collect();
        return part
    }
    if let Some(g) = group(top) { return g }
    let under = hang(top);
    if !under.is_empty() && w.back(&under) >= F.max(own(top)) {
        match kept.spared.iter().find(|x| x.0 == top) {
            None => { kept.spared.push((top, made.last().unwrap().0)); return under }
            Some((_, last)) if how == How::Since => {
                let since: Vec<usize> = under.iter().copied().filter(|k| w.ps[*k].pid > *last).collect();
                if since.is_empty() || w.back(&since) < F { return under }
            }
            _ => {}
        }
    }
    branch(top)
}
fn choose(r: usize, w: &World, kept: &mut Kept) -> Vec<usize> {
    let ks = pick(w, RULES[r].1, RULES[r].2, kept);
    // The kernel ends the run with its first program.
    let first = MADE.lock().unwrap()[0].0;
    if ks.iter().any(|k| w.ps[*k].pid == first) { (0..w.ps.len()).collect() } else { ks }
}

/// The kernel's choice (`choice.rs`) against the table's (g2) with groups, both steps, who and in which.
fn same_as_the_kernels(w: &World, case: &One) {
    let all = proc::snapshot();
    let on = (0..all.len()).filter(|k| all[*k].is_live() && !all[*k].is_ending()).collect();
    let t = std::time::Instant::now();
    let (part, rest) = l::choice::pick(&all, on, oom::all_coming(&all, NOW.load(Relaxed)).who);
    KERNELS.fetch_max(t.elapsed().as_micros() as u64, Relaxed);
    let pids = |m: l::who::Who| { let mut v: Vec<u32> = m.iter().map(|k| all.get(k).unwrap().pid).collect(); v.sort(); v };
    let mut kept = Kept::default();
    let mut mine: Vec<u32> = pick(w, How::Steps, true, &mut kept).into_iter().map(|k| w.ps[k].pid).collect();
    mine.sort(); kept.rest.sort();
    assert_eq!((pids(part), pids(rest)), (mine, kept.rest), "{}: the kernel's choice against the table's", case.name);
}
static KERNELS: AtomicU64 = AtomicU64::new(0);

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
struct Beside { grows: Option<(&'static str, u64)>, second: bool }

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
            let (mut back, mut asks, mut said, mut bad, mut kept) = (0, 0, vec![], false, Kept::default());
            while back < 1 && proc::snapshot().iter().any(|i| i.is_live()) {
                let mut rounds = 1 + beside.second as u32;
                while rounds > 0 {
                    rounds -= 1;
                    if oom::all_coming(&proc::snapshot(), NOW.load(Relaxed)).any { continue }
                    let w = look();
                    let v = known(&w);
                    assert_eq!((&v.solo, &v.lca, &v.whole), (&w.solo, &w.lca, &w.whole), "{}: the books against the walk", case.name);
                    let w = v.living();
                    let t = std::time::Instant::now();
                    let ks = choose(r, &w, &mut kept);
                    if r == N - 1 && asks == 0 { same_as_the_kernels(&w, case) }
                    { choice = choice.max(t.elapsed()) }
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
    println!("longest choice: {choice:?}; the kernel's own {} us", KERNELS.load(Relaxed));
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

    victims_a_second_asks {
        let v = vec![
            one("hog of 800, editor 100", &["hog"], || { let s = run("sh", None, 2); vec![run("hog", Some(&s), 800), run("editor", Some(&s), 100), s] }),
            one("an editor of 100 with helpers of 127, 120, 60", &["helper"], || { let s = run("sh", None, 2); let e = run("editor", Some(&s), 100); let mut v: Vec<I> = [127, 120, 60].iter().map(|m| run("helper", Some(&e), *m)).collect(); v.extend([s, e]); v }),
            one("make with ten cc of 90, editor 100", &["cc", "make"], || { let s = run("sh", None, 2); let g = run("make", Some(&s), 5); let mut v: Vec<I> = (0..10).map(|_| run("cc", Some(&g), 90)).collect(); v.extend([run("editor", Some(&s), 100), s, g]); v }),
            one("a server of 64 with ten copies of 100, one of 400, editor 120", &["wild"], || { let s = run("sh", None, 2); let p = run("server", Some(&s), 64); let mut v: Vec<I> = (0..10).map(|_| copy("server", &p, 100)).collect(); v.extend([copy("wild", &p, 400), run("editor", Some(&s), 120), s, p]); v }),
        ];
        table(v, Beside { second: true, ..Beside::default() })
    }

    /// Who runs what and who started it, by the kernel's three numbers, against the whole history: forks, `execve` early and late, ends in any order.
    f50_the_nodes_are_those_of_the_history {
        boot(1024);
        let mut r = 0x9E3779B97F4A7C15u64;
        let mut rnd = move |n: u64| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; r % n };
        for round in 0..600 {
            clean();
            let mut v = vec![run("sh", None, 0)];
            let mut log = vec![];
            for _ in 0..60 {
                let k = rnd(v.len() as u64) as usize;
                match rnd(5) {
                    0 | 1 if v.len() < 14 => { let c = copy("c", &v[k], 0); v.push(c) }
                    2 if v.len() < 14 => { let c = run("p", Some(&v[k]), 0); v.push(c) }
                    3 if k > 0 => {
                        let mut m = MADE.lock().unwrap();
                        let at = m.iter().position(|m| m.0 == v[k].pid).unwrap();
                        if !v.iter().any(|i| i.pid == m[at].1) { continue } // below
                        m[at].2 = true;
                        drop(m); proc::starts(&v[k]); log.push(format!("x{}", v[k].pid)) }
                    4 if k > 0 => { log.push(format!("e{}", v[k].pid)); let i = v.remove(k); exits(&i); drop(i); if rnd(2) == 0 { others(); others() } }
                    _ => {}
                }
                let all = proc::snapshot();
                let on = (0..all.len()).filter(|k| all[*k].is_live()).collect();
                let made = MADE.lock().unwrap().clone();
                let of = |pid: u32| head(&made, pid);
                let tree = l::choice::tree(&all, on);
                let nodes: Vec<u32> = tree.iter().map(|x| of(all.get(x.0).unwrap().pid)).collect();
                let up = |mut h: u32| loop { if h == 1 { return 1 } let d = made.iter().find(|m| m.0 == h).unwrap().1; if d == 0 { return 1 } h = of(d); if nodes.contains(&h) { return h } };
                for x in &tree {
                    let h = of(all.get(x.0).unwrap().pid);
                    assert_eq!((x.1, x.2), (h, up(h)), "round {round}, pid {}: {made:?} {log:?} living {:?}", all.get(x.0).unwrap().pid, v.iter().map(|i| i.pid).collect::<Vec<_>>());
                }
            }
        }
    }

    /// A fork whose maker has ended runs a program: it hangs under the node it was in, or under what that hung under when it was the last there.
    f53_a_fork_outlives_its_maker {
        boot(1024);
        let s = sh();
        let p = run("p", Some(&s), 0);
        let (m, stays) = (copy("m", &p, 0), copy("stays", &p, 0));
        let (a, b) = (copy("a", &m, 0), copy("b", &m, 0));
        let of = |i: &I| (i.unit.load(SeqCst), i.above.load(SeqCst));
        exits(&m); drop(m); others(); others();
        assert_eq!((of(&a), of(&b)), ((p.pid, 1), (p.pid, 1)));
        proc::starts(&a);
        assert_eq!((of(&a), of(&b)), ((a.pid, p.pid), (p.pid, 1)));
        let (pid, _) = (p.pid, exits(&p)); drop(p); others(); others();
        assert_eq!((of(&a), of(&stays)), ((a.pid, pid), (pid, 1)));
        exits(&stays); drop(stays); others(); others();
        proc::starts(&b);
        assert_eq!((of(&a), of(&b)), ((a.pid, 1), (b.pid, 1)));
    }

    /// The kernel's road: when somebody else takes what the first part gave, that one goes and not the rest, at once or a minute later; and
    /// nobody of the rest ends when the first part gives nothing back.
    f51_the_second_step {
        for what in ["again", "a minute later", "stuck"] {
            if arch::memory::POOL.get().is_none() { boot(1024) } else { clean() }
            let s = sh();
            let e = run("editor", Some(&s), 100);
            let h: Vec<I> = [100, 60].iter().map(|m| run("helper", Some(&e), *m)).collect();
            let (o, a) = (run("other", Some(&s), 130), run("asker", Some(&s), 0));
            let asks = || as_task(&a, || oom::again(&mut fs::diskwait::Wait::alone(), None));
            let hold = (what == "stuck").then(|| h[0].lp.lock());
            assert!(asks() && h.iter().all(asked) && !asked(&e) && !asked(&o), "{what}");
            if what == "stuck" {
                // The other helper has given its 60 back; this one never does.
                NOW.fetch_add(31_000, Relaxed);
                assert!(asks() && !asked(&e) && asked(&o), "the editor ended for a fault of the disk");
                drop(hold);
                others(); others();
            } else {
                others(); others();
                NOW.fetch_add(if what == "again" { 50_000 } else { 61_000 }, Relaxed);
                assert!(asks());
                assert!(!asked(&e) && asked(&o), "{what}: the editor ends for what the other holds");
                println!("   {what}: {} goes, of an editor of 100 and one of 130", if asked(&e) { "the editor" } else { "the other" });
            }
        }
    }

    /// SR11034: who goes when a page is lacking again, after four cc of a make have ended. Another four of the same make: they alone, and
    /// when there are four more within the minute the make goes with them. A hog elsewhere: the hog, and the make lives.
    f55_the_rest_goes_only_for_its_own_doing {
        for (what, after) in [("its own", 40_000), ("its own", 61_000), ("a hog", 1_000)] {
            if arch::memory::POOL.get().is_none() { boot(2048) } else { clean() }
            let s = sh();
            let e = run("editor", Some(&s), 100);
            let make = run("make", Some(&s), 5);
            let four = || -> Vec<I> { (0..4).map(|_| run("cc", Some(&make), 60)).collect() };
            let a = run("asker", Some(&s), 0);
            let asks = || as_task(&a, || oom::again(&mut fs::diskwait::Wait::alone(), None));
            let v = four();
            assert!(asks() && v.iter().all(asked) && !asked(&make) && !asked(&e));
            others(); others();
            let new = if what == "its own" { four() } else { vec![run("hog", Some(&s), 500)] };
            NOW.fetch_add(after, Relaxed);
            assert!(asks());
            println!("   {what}, {after} ms later: new ones end={}, make ends={}, editor ends={}", new.iter().filter(|i| asked(i)).count(), asked(&make), asked(&e));
            assert!(new.iter().all(asked) && !asked(&e));
            assert!(!asked(&make), "what was chosen gives enough alone, once (SR11044)");
            others(); others();
            if what == "its own" {
                let new = four();
                NOW.fetch_add(after, Relaxed);
                assert!(asks() && new.iter().all(asked) && !asked(&e));
                println!("   and once more: make ends={}", asked(&make));
                assert_eq!(asked(&make), after < 60_000);
                others(); others();
            }
        }
    }

    /// SR11034, the harness writer's case: an editor starts its four helpers again at once. The next shortage but one ends it with the new ones, and no swarm
    /// without a starter is left, for which somebody of 90 would end.
    f56_the_rest_goes_with_what_it_started_since {
        boot(2048);
        let s = sh();
        let e = run("editor", Some(&s), 100);
        let four = || -> Vec<I> { [90, 80, 60, 50].iter().map(|m| run("helper", Some(&e), *m)).collect() };
        let (o, a) = (run("other", Some(&s), 90), run("asker", Some(&s), 0));
        let asks = || as_task(&a, || oom::again(&mut fs::diskwait::Wait::alone(), None));
        let v = four();
        assert!(asks() && v.iter().all(asked) && !asked(&e));
        others(); others();
        let v = four();
        assert!(asks() && v.iter().all(asked) && !asked(&e), "they give enough alone, once (SR11044)");
        others(); others();
        let v = four();
        assert!(asks());
        println!("   new helpers end={}, editor ends={}, the one of 90 ends={}", v.iter().filter(|i| asked(i)).count(), asked(&e), asked(&o));
        assert!(v.iter().all(asked) && asked(&e) && !asked(&o));
        others(); others();
        assert!(proc::snapshot().iter().filter(|i| i.is_live()).count() == 3);
    }

    /// SR11035: the first program has only forks: the largest of them ends, not the run. The harness writer's two cases and the fresh reader's (eight alike).
    f57_a_first_program_with_only_forks {
        let cases: [(&str, u64, &[u64], u64); 4] = [("python", 20, &[100, 90], 1), ("shell", 2, &[140, 130, 120], 1), ("python", 60, &[150; 8], 1), ("python", 2, &[20], 1)];
        for (name, own, kids, ends) in cases {
            if arch::memory::POOL.get().is_none() { boot(2048) } else { clean() }
            let p = run(name, None, own);
            let v: Vec<I> = kids.iter().map(|m| copy("worker", &p, *m)).collect();
            assert!(as_task(&p, || oom::again(&mut fs::diskwait::Wait::alone(), None)), "the run ends");
            let n = v.iter().filter(|i| asked(i)).count() as u64;
            println!("   {name} of {own} with {kids:?}: {n} workers end, {name} ends={}", asked(&p));
            assert!(!asked(&p) && n == ends && (asked(&v[0]) || kids[0] == 150));
            others(); others();
        }
        clean();
        // Nobody but itself is there, or it holds the memory itself: it ends.
        let p = run("alone", None, 200);
        assert!(!as_task(&p, || oom::again(&mut fs::diskwait::Wait::alone(), None)) && asked(&p));
        others(); others();
        clean();
        let p = run("python", None, 700);
        let k = copy("worker", &p, 5);
        assert!(!as_task(&p, || oom::again(&mut fs::diskwait::Wait::alone(), None)) && asked(&p) && asked(&k));
        others(); others();
        clean();
        // What it shares with its copies is its own too: no small helper ends for a server of 300.
        let p = run("server", None, 300);
        let v: Vec<I> = (0..6).map(|_| copy("worker", &p, 0)).collect();
        let h = run("helper", Some(&p), 5);
        assert!(!as_task(&h, || oom::again(&mut fs::diskwait::Wait::alone(), None)));
        println!("   server of 300 shared with six copies, helper of 5: server ends={}, workers {}", asked(&p), v.iter().filter(|i| asked(i)).count());
        assert!(asked(&p));
    }

    /// SR11036: a program that a person has killed, or that ended by itself, and is stuck is no choice that came to nothing. One that was chosen is
    /// stuck too: another is chosen, not whoever asks, and nobody says that the disk is at fault. After two choices the disk is.
    f58_a_kill_by_hand_is_no_failed_choice {
        boot(2048);
        let s = sh();
        let killed = run("killed", Some(&s), 100);
        let (h, h2, h3) = (run("hog", Some(&s), 400), run("hog2", Some(&s), 300), run("hog3", Some(&s), 200));
        let (a, b) = (run("asker", Some(&s), 0), run("asker2", Some(&s), 0));
        let asks = |a: &I| as_task(a, || oom::again(&mut fs::diskwait::Wait::alone(), None));
        killed.end(None);
        let l1 = killed.lp.lock();
        NOW.fetch_add(31_000, Relaxed);
        let l2 = h.lp.lock();
        assert!(asks(&a) && asked(&h) && !asked(&h2));
        NOW.fetch_add(31_000, Relaxed);
        let _ = said();
        let l3 = h2.lp.lock();
        let r = asks(&a);
        println!("   one killed and one chosen are stuck: asker ends={}, the next hog ends={}", asked(&a), asked(&h2));
        assert!(r && !asked(&a) && asked(&h2), "{}", said());
        NOW.fetch_add(31_000, Relaxed);
        assert!(!asks(&b) && asked(&b) && !asked(&h3), "two choices came to nothing");
        drop((l1, l2, l3));
    }

    /// SR11037: a program puts only itself and its own children that have not called `execve` into a group, one that is there in its session.
    f59_who_may_set_a_group {
        #[allow(non_snake_case)]
        let (ESRCH, EPERM, EACCES, EINVAL): (i64, i64, i64, i64) = (-3, -1, -13, -22);
        boot(1024);
        let set = |me: &I, pid: u32, g: i64| proc::setpgid(me, pid as u64, g as u64);
        let of = |i: &I| i.pgid.load(SeqCst);
        let s = sh();
        let child = |dad: &I| { let c = fork(dad, "c").unwrap(); c.pgid.store(of(dad), SeqCst); c };
        // As a shell does it, from both sides and in either order.
        let (a, b) = (child(&s), child(&s));
        assert_eq!((set(&s, a.pid, a.pid as i64), set(&a, 0, a.pid as i64), set(&a, 0, 0)), (0, 0, 0));
        assert_eq!((set(&b, 0, a.pid as i64), set(&s, b.pid, a.pid as i64)), (0, 0));
        assert_eq!((of(&s), of(&a), of(&b)), (s.pid, a.pid, a.pid));
        // After its execve the child does it itself or nobody does.
        proc::starts(&a);
        assert_eq!((set(&s, a.pid, s.pid as i64), set(&a, 0, s.pid as i64)), (EACCES, 0));
        // Others' programs, one's parent, a grandchild, nobody.
        let g = child(&b);
        assert_eq!((set(&a, b.pid, 0), set(&b, s.pid, 0), set(&s, g.pid, 0), set(&s, 999, 0)), (ESRCH, ESRCH, ESRCH, ESRCH));
        // A group that is not there, and no number.
        assert_eq!((set(&b, 0, 999), set(&b, 0, -5), of(&b)), (EPERM, EINVAL, a.pid));
        // The first of a pipe has ended and is not waited for: its group is there still. When it is waited for it is not.
        let (x, y) = (child(&s), child(&s));
        assert_eq!(set(&s, x.pid, 0), 0);
        let gone = x.pid;
        exits(&x); drop(x); others(); others();
        assert_eq!((set(&s, gone, gone as i64), set(&y, 0, gone as i64), set(&s, y.pid, gone as i64)), (0, 0, 0));
        // Another session: its members are out of reach, and it is of theirs.
        assert_eq!((proc::setsid(&s), proc::setsid(&b)), (EPERM, b.pid as i64));
        assert_eq!((set(&s, b.pid, s.pid as i64), set(&b, 0, s.pid as i64), set(&b, 0, 0), proc::getsid(&s, b.pid as u64)), (EPERM, EPERM, EPERM, b.pid as i64));
        assert_eq!(set(&y, 0, b.pid as i64), EPERM);
        let c = child(&b);
        assert_eq!((proc::getsid(&c, 0), set(&c, 0, 0)), (b.pid as i64, 0));
    }

    /// SR11037, the harness writer's two cases. A wild program puts a server into an editor's group. And a starter gives each of its workers a group of
    /// its own: one worker goes at each choice, which is not cured (`VICTIM-RULE.md`).
    f60_groups_are_no_weapon {
        boot(4096);
        for (what, own) in [("wild", true), ("dodge", false), ("dodge", true)] {
            clean();
            let s = sh();
            let ask = |a: &I| { assert!(as_task(a, || oom::again(&mut fs::diskwait::Wait::alone(), None))); };
            if what == "wild" {
                let i = run("sh2", Some(&s), 2);
                let v = [run("wild", Some(&i), 118), run("editor", Some(&i), 60), run("server", Some(&i), 62)];
                let r = proc::setpgid(&v[0], v[2].pid as u64, v[1].pid as u64);
                ask(&s);
                println!("   wild 118 sets the group of a server of 62 to an editor's of 60: {r}; end: wild {}, editor {}, server {}", asked(&v[0]), asked(&v[1]), asked(&v[2]));
                assert!(asked(&v[0]) && !asked(&v[1]) && !asked(&v[2]));
            } else {
                let (e, b) = (run("editor", Some(&s), 100), run("bomb", Some(&s), 1));
                let bees = |n: usize| (0..n).for_each(|_| { let i = run("bee", Some(&b), 60); if own { assert_eq!(proc::setpgid(&i, 0, 0), 0) } });
                let live = || proc::snapshot().iter().filter(|i| i.is_live()).count();
                bees(6);
                let mut n = vec![];
                while n.len() < 6 && b.is_live() { let was = live(); ask(&s); others(); others(); n.push(was - live()); if b.is_live() { bees(9 - live()) } }
                println!("   a starter fills up to six workers of 60, a group each={own}: so many end at each choice {n:?}; the starter lives={}, the editor lives={}", b.is_live(), e.is_live());
                assert!(e.is_live());
            }
            others(); others();
        }
    }

    /// A program puts itself into its neighbour's group, which the standard allows in one session. The rule takes the two for one job: both end, and
    /// a third that is larger than either stays. By itself that one would end (`VICTIM-RULE.md`, groups used against the rule).
    f64_one_that_joins_a_neighbour {
        boot(1024);
        for joins in [false, true] {
            clean();
            let s = sh();
            let i = run("sh2", Some(&s), 2);
            let v = [run("joiner", Some(&i), 60), run("editor", Some(&i), 65), run("job", Some(&i), 118)];
            v.iter().for_each(|i| assert_eq!(proc::setpgid(i, 0, 0), 0));
            if joins { assert_eq!(proc::setpgid(&v[0], 0, v[1].pid as u64), 0) }
            assert!(as_task(&s, || oom::again(&mut fs::diskwait::Wait::alone(), None)));
            println!("   joins={joins}: ends joiner {}, editor {}, job {}", asked(&v[0]), asked(&v[1]), asked(&v[2]));
            assert_eq!([asked(&v[0]), asked(&v[1]), asked(&v[2])], [joins, joins, !joins]);
            others(); others();
        }
    }

    /// SR11049: an ended child that has called `execve` is no more moved than a living one, and its session is known until it is waited for.
    f65_the_answers_do_not_go_by_the_moment {
        boot(1024);
        let s = sh();
        let c = run("c", Some(&s), 1);
        let pid = c.pid as u64;
        let all = || (proc::setpgid(&s, pid, pid), proc::getsid(&s, pid));
        let was = all();
        exits(&c); drop(c); others(); others();
        assert_eq!((was, all()), ((-13, s.sid.load(SeqCst) as i64), was));
        proc::reap(pid as u32);
        assert_eq!(all(), (-3, -3));
        // One that began a session: the session is asked first.
        let d = run("d", Some(&s), 1);
        assert_eq!(proc::setpgid(&d, 0, s.pgid.load(SeqCst) as u64), 0);
        assert!(proc::setsid(&d) > 0 && proc::setpgid(&s, d.pid as u64, 0) == -1);
    }

    /// SR11039: a notebook server, the first program, of 140 with notebooks of 139, 60 and 40, each in a group of its own. The first ends, and the
    /// server and the others are not next for what comes later. In one group they are.
    f61_nobody_is_next_across_groups {
        boot(1024);
        for own in [true, false] {
            clean();
            let n = run("notebook", None, 140);
            let v: Vec<I> = [139, 60, 40].iter().map(|m| run("kernel", Some(&n), *m)).collect();
            if !own { v.iter().for_each(|i| i.pgid.store(n.pid, SeqCst)) }
            let all = proc::snapshot();
            let (part, rest) = l::choice::pick(&all, who(&[0, 1, 2, 3]), l::who::Who::NONE);
            println!("   a group each={own}: ends {:?}, next {:?}", part.iter().collect::<Vec<_>>(), rest.iter().collect::<Vec<_>>());
            assert_eq!((part, rest), (who(&[1]), if own { l::who::Who::NONE } else { who(&[0, 2, 3]) }));
            drop((n, v, all));
        }
    }

    /// Two shortages within the minute, by the kernel's road, over all sets. What it was with the whole rest at the second is in `runs/WHO-ENDS.md`.
    victims_two_shortages {
        boot(4608);
        for (set, cases) in [("ours", mine()), ("fresh", readers()), ("harness", harness())] {
            let mut total = [0; 2];
            for case in &cases {
                clean();
                let v = (case.make)();
                let (mut bad, mut log) = (false, vec![]);
                for _ in 0..2 {
                    let ps: Vec<I> = proc::snapshot().into_iter().filter(|i| i.is_live() && !i.is_ending()).collect();
                    let Some(first) = ps.iter().find(|i| i.pid == 1) else { break };
                    let any = ps.iter().any(|i| case.guilty(i));
                    as_task(first, || oom::again(&mut fs::diskwait::Wait::alone(), None));
                    let gone: Vec<&I> = ps.iter().filter(|i| asked(first) || asked(i)).collect();
                    bad |= any && gone.iter().any(|i| !case.guilty(i));
                    total[1] += gone.iter().filter(|i| !case.guilty(i)).count();
                    log.push(gone.iter().map(|i| memcard::name(i).to_string()).collect::<Vec<_>>().join(","));
                    others(); others();
                }
                drop(v);
                total[0] += bad as usize;
                println!("   {}{} | {}", if bad { "WRONG " } else { "" }, case.name, log.join("; then "));
            }
            println!("   {set}: wrong {}, innocents {} after two shortages", total[0], total[1]);
        }
        {
            for what in ["starts a hog of 600", "has cargo and two rustc of 150 in its terminal", "starts four helpers again for ever"] {
                clean();
                let s = sh();
                let e = run("editor", Some(&s), if what.starts_with("has") { 500 } else { 100 });
                let four = || (0..4).for_each(|_| { run("helper", Some(&e), 75); });
                if what.starts_with("has") { let t = run("esh", Some(&e), 2); let g = run("cargo", Some(&t), 50); (0..2).for_each(|_| { run("rustc", Some(&g), 150); }) } else { four() }
                let mut log = vec![];
                for n in 0..6 {
                    let ps: Vec<I> = proc::snapshot().into_iter().filter(|i| i.is_live()).collect();
                    assert!(as_task(&s, || oom::again(&mut fs::diskwait::Wait::alone(), None)));
                    log.push(ps.iter().filter(|i| asked(i)).map(|i| memcard::name(i).to_string()).collect::<Vec<_>>().join(","));
                    others(); others();
                    if !e.is_live() || what.starts_with("has") && n == 1 { break }
                    if what.contains("hog") { if n == 1 { break } run("hog", Some(&e), 600); } else if what.contains("ever") { four() }
                }
                println!("   an editor {what}: {}", log.join("; then "));
            }
        }
    }

    /// SR11033: what one run remembers is nothing to the next, whose programs have the same pids. A family of the first run ends in part; within the
    /// minute the second run is full, and the pid that was to go next is a make that did nothing.
    f54_a_run_forgets_the_last_one {
        boot(1024);
        for over in [true, false] {
            let s = sh();
            let e = run("editor", Some(&s), 100);
            let h: Vec<I> = [100, 60].iter().map(|m| run("helper", Some(&e), *m)).collect();
            let a = run("asker", Some(&s), 0);
            assert!(as_task(&a, || oom::again(&mut fs::diskwait::Wait::alone(), None)));
            assert!(h.iter().all(asked) && !asked(&e));
            let first = e.pid;
            others(); others();
            if over { proc::end_run() }
            drop((s, e, h, a));
            clean();
            let s = sh();
            let make = run("make", Some(&s), 5);
            let v: Vec<I> = (0..4).map(|_| run("cc", Some(&make), 60)).collect();
            let a = run("asker", Some(&s), 0);
            assert_eq!(make.pid, first);
            assert!(as_task(&a, || oom::again(&mut fs::diskwait::Wait::alone(), None)));
            println!("   end_run={over}: of the second run cc end={}, make ends={}", v.iter().filter(|i| asked(i)).count(), asked(&make));
            assert!(v.iter().all(asked) && !asked(&make));
            others(); others();
            drop((s, make, v, a));
            clean();
        }
    }

    /// One that is chosen makes a child just then: it is not made, or it ends too. And one that a `kill` ended is not chosen, nor its starter for it.
    f52_nobody_slips_through {
        boot(2048);
        let s = sh();
        let make = run("make", Some(&s), 1);
        let v: Vec<I> = (0..4).map(|_| run("cc", Some(&make), 60)).collect();
        let a = run("asker", Some(&s), 0);
        let killed = run("killed", Some(&make), 300);
        killed.end(None);
        let hold = killed.lp.lock();
        NOW.fetch_add(31_000, Relaxed);
        assert!(as_task(&a, || oom::again(&mut fs::diskwait::Wait::alone(), None)));
        assert!(v.iter().all(asked) && !asked(&make) && !asked(&s) && killed.oom.load(SeqCst) == 0);
        assert!(fork(&v[0], "late").is_none(), "a child of one that ends");
        drop(hold);
    }

    /// The cases both readers name.
    victims_named {
        table(vec![
            one("an editor of 600 and its server of 550", &["server"], || { let s = sh(); let e = run("editor", Some(&s), 600); vec![run("server", Some(&e), 550), s, e] }),
            one("python of 700 and its solver of 650", &["solver"], || { let s = sh(); let e = run("python", Some(&s), 700); vec![run("solver", Some(&e), 650), s, e] }),
            one("an editor of 500, in its terminal cargo 50 and two rustc of 150", &["rustc", "cargo"], || { let s = sh(); let e = run("editor", Some(&s), 500); let t = run("esh", Some(&e), 2); let g = run("cargo", Some(&t), 50); vec![run("rustc", Some(&g), 150), run("rustc", Some(&g), 150), s, e, t, g] }),
            one("a debugger of 350 and its program of 300", &["app"], || { let s = sh(); let e = run("gdb", Some(&s), 350); vec![run("app", Some(&e), 300), s, e] }),
            one("eight workers of 60 whose starter has gone, cargo 60 with three rustc of 100", &["worker"], || { let s = sh(); let t = run("start", Some(&s), 1); let mut v: Vec<I> = (0..8).map(|_| run("worker", Some(&t), 60)).collect(); exits(&t); drop(t); others(); others(); let c = run("cargo", Some(&s), 60); v.extend((0..3).map(|_| run("rustc", Some(&c), 100))); v.extend([s, c]); v }),
            one("in an inner shell: an editor of 120, a server of 110, a wild one of 125", &["wild"], || { let s = sh(); let i = run("sh2", Some(&s), 2); vec![run("editor", Some(&i), 120), run("server", Some(&i), 110), run("wild", Some(&i), 125), s, i] }),
        ], Beside::default())
    }
}
