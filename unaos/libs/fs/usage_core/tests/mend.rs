// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-TRASH-BYSIZE (LEDGER SR1857): after any order of Deletes and put-backs the mended tree is the tree a walk makes now, on a volume in
//! memory that moves things as trash_core does. The real disk's half is handlers/matrix/tests/trash_bysize.rs.

#[path = "common/says.rs"]
mod says;

use std::collections::BTreeMap;

use matrix_core::Kind;
use usage_core::held::{Blocks, Costs, Facts, MemHeld, Totals, Version};
use usage_core::mend::{Lost, Move, Part};
use usage_core::model::{Budget, Config, NodeKind, Usage, build};

use says::{same, says};

const DAY: u64 = 86_400;
const NOW: u64 = 2_000_000_000;

/// A disk: every entry by its path, and where each thing in the Trash was.
#[derive(Clone)]
struct Disk {
    all: BTreeMap<String, Facts>,
    home: &'static str,
    /// The volume knows its Trash, keeps versions and says its totals; else a host's.
    whole: bool,
    clock: u64,
    next: u64,
}

fn parent(p: &str) -> &str {
    p.rsplit_once('/').map_or("/", |x| if x.0.is_empty() { "/" } else { x.0 })
}

impl Disk {
    fn new(home: &'static str, whole: bool) -> Disk {
        Disk { all: BTreeMap::new(), home, whole, clock: NOW - 1000 * DAY, next: 10 }
    }
    fn trash(&self) -> String {
        format!("{}/.Trash", self.home)
    }
    fn put(&mut self, path: &str, kind: Kind, blocks: u64, mtime: u64) {
        if path != "/" && !self.all.contains_key(parent(path)) && parent(path) != "/" {
            self.put(&parent(path).to_string(), Kind::Dir, 1, 0);
        }
        let own = if self.whole { Blocks::Runs(if blocks == 0 { vec![] } else { vec![(self.next, blocks)] }) } else { Blocks::Count(blocks) };
        self.next += blocks + 1;
        // Sparse: its size says nothing of its blocks.
        self.all.insert(path.into(), Facts { id: self.next, kind, mtime, size: 7_000_000, own, versions: vec![], trashed_at: None, link_id: None });
    }
    fn keep(&mut self, path: &str, seq: u64, blocks: u64) {
        let f = self.all.get_mut(path).unwrap();
        // It shares a block with the live file.
        let Blocks::Runs(live) = &f.own else { panic!() };
        let v = Version { seq, mtime: NOW - 40 * DAY, size: 9, kept: blocks, runs: vec![(live[0].0, 1), (self.next, blocks)] };
        self.next += blocks + 1;
        f.versions.push(v);
    }
    fn walked(&self, root: &str) -> Usage {
        self.walked_with(root, &Budget::default())
    }
    fn walked_with(&self, root: &str, b: &Budget) -> Usage {
        let mut m = MemHeld::new(Costs { unit: 512, per_file_blocks: 0, write_margin: 0 });
        for (p, f) in &self.all {
            m.put(p, f.clone());
        }
        if self.whole {
            // What nothing holds is free, but for the file system's own 30,000.
            let runs: std::collections::BTreeSet<u64> = self.all.values().flat_map(|f| {
                let Blocks::Runs(own) = &f.own else { panic!() };
                own.iter().chain(f.versions.iter().flat_map(|v| &v.runs)).flat_map(|&(s, l)| s..s + l).collect::<Vec<_>>()
            }).collect();
            m.totals = Some(Totals { block_count: 100_000, free: 100_000 - 100 - 30_000 - runs.len() as u64, reserve: 100 });
            m.home_list = vec![self.home.into()];
        }
        build(&mut m, root, b, Config { now: NOW, old_days: Some(365), old_min_blocks: 20, whole_volume: self.whole && root == "/" }).unwrap()
    }
    /// One rename, and what the folders' own records become.
    fn rename(&mut self, from: &str, to: &str, trashed: Option<u64>) {
        let what: Vec<String> = self.all.keys().filter(|p| *p == from || p.starts_with(&format!("{from}/"))).cloned().collect();
        for p in what {
            let f = self.all.remove(&p).unwrap();
            self.all.insert(format!("{to}{}", &p[from.len()..]), f);
        }
        if self.whole {
            self.all.get_mut(to).unwrap().trashed_at = trashed;
        }
        self.clock += 10;
        for d in [parent(from).to_string(), parent(to).to_string()] {
            if let Some(f) = self.all.get_mut(&d) {
                f.mtime = self.clock;
                if !self.whole {
                    f.own = Blocks::Count(1 + self.clock / 10 % 3);
                }
            }
        }
    }
    fn notes(&mut self) {
        if !self.whole {
            let p = format!("{}/.index", self.trash());
            self.put(&p, Kind::File, 1 + self.clock / 10 % 4, self.clock);
            self.all.get_mut(&p).unwrap().id = 5;
        }
    }
    fn looked(&self, at: &[&str]) -> Vec<(String, Facts)> {
        at.iter().filter_map(|p| Some((p.to_string(), self.all.get(*p)?.clone()))).collect()
    }
    /// Into the Trash: its name there, and whether that was made.
    fn delete(&mut self, path: &str) -> (String, bool) {
        let (t, leaf) = (self.trash(), path.rsplit('/').next().unwrap().to_string());
        let made = !self.all.contains_key(&t);
        if made {
            self.put(&t, Kind::Dir, 1, self.clock);
        }
        let to = (0..).map(|n| if n == 0 { format!("{t}/{leaf}") } else { format!("{t}/{leaf}~{n}") }).find(|p| !self.all.contains_key(p)).unwrap();
        self.rename(path, &to, Some(self.clock));
        self.notes();
        (to, made)
    }
}

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn filled(home: &'static str, whole: bool) -> Disk {
    let mut d = Disk::new(home, whole);
    let mut k = 0;
    for f in ["docs", "docs/a", "docs/a/deep", "docs/b", "pics", "pics/b"] {
        for n in ["one.txt", "b", "two.jpg", "x.mp4"] {
            k += 1;
            // Blocks differ, so that no order hangs on where a walk began; one holds nothing.
            let at = format!("{home}/{f}/{n}");
            if n != "b" {
                d.put(&at, if k % 7 == 0 { Kind::Symlink } else { Kind::File }, k * 3 % 50, NOW - k * 60 * DAY);
            }
            if whole && n == "two.jpg" {
                d.keep(&at, k, 4 + k);
            }
        }
    }
    d.put(&format!("{home}/loose.bin"), Kind::File, 333, NOW - 900 * DAY);
    d.put("/elsewhere/y.txt", Kind::File, 11, NOW - DAY);
    d
}

/// Many random orders: every step the mended tree is the walked one, field for field.
#[test]
fn mend_any_order_is_what_a_walk_says() {
    let (mut moves, mut outside, mut lost) = (0, 0, 0);
    // The Trash in the tree; not in it; the window's root is the folder things lie in.
    for (root, home, whole) in [("/", "/home/u", false), ("/home/u", "/home/u", false), ("/home/u/docs", "/home/u", false), ("/", "/home/u", true), ("/home/u", "/home/u", true)] {
        for seed in 1..=60u64 {
            let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let mut d = filled(home, whole);
            let mut u = d.walked(root);
            // What went: where it was, where it is, what the tree said of it.
            let mut gone: Vec<(String, String, Option<Part>)> = vec![];
            for step in 0..24 {
                let trash = d.trash();
                let what = format!("root {root}, whole {whole}, seed {seed}, step {step}");
                let back = !gone.is_empty() && dice.roll(3) == 0;
                let (from, to, kept, made) = if back {
                    let k = dice.roll(gone.len());
                    let (orig, now, _) = &gone[k];
                    // As trash_core: not over a thing, not into a folder that is not there.
                    if d.all.contains_key(orig) || !d.all.contains_key(parent(orig)) {
                        continue;
                    }
                    let (orig, now, kept) = (orig.clone(), now.clone(), gone[k].2.clone());
                    gone.remove(k);
                    // Now and then by somebody who did not see it go: the Trash's own tree says what it is.
                    let kept = if dice.roll(2) == 0 { kept } else { Part::from_tree(&d.walked(&trash), &now) };
                    d.rename(&now, &orig, None);
                    d.notes();
                    (now, orig, kept, false)
                } else {
                    let may: Vec<String> = d.all.keys().filter(|p| p.starts_with(root) && *p != root && !p.starts_with(&trash) && !home.starts_with(p.as_str()) && !p.starts_with("/elsewhere")).cloned().collect();
                    if may.is_empty() {
                        continue;
                    }
                    let p = may[dice.roll(may.len())].clone();
                    let (now, made) = d.delete(&p);
                    (p, now, None, made)
                };
                let looked = d.looked(&[parent(&from), parent(&to), &format!("{trash}/.index"), &to]);
                let when = d.clock - 10;
                match u.moved(Move { from: Some(&from), to: Some(&to), when, made }, kept.as_ref(), &looked) {
                    Ok(part) => {
                        moves += 1;
                        outside += !trash.starts_with(root) as usize;
                        if !back {
                            gone.push((from.clone(), to.clone(), part));
                        }
                    }
                    Err(Lost) => {
                        // Only what the Trash's own tree cannot say on a volume with versions.
                        assert!(whole && back, "{what}: {from} -> {to}");
                        lost += 1;
                        u = d.walked(root);
                    }
                }
                same(&u, &d.walked(root), &format!("{what}: {from} -> {to}"));
            }
        }
    }
    assert!(moves > 5_000 && outside > 800 && lost > 0 && lost * 20 < moves, "{moves} {outside} {lost}");
}

/// A folder goes, then the folder it was in; both come back, the outer first. Between them a thing of the same name.
#[test]
fn mend_a_folder_into_a_parent_that_came_back() {
    let mut d = filled("/home/u", false);
    let mut u = d.walked("/");
    let before = says(&u);
    let mut step = |d: &mut Disk, from: Option<&str>, to: Option<(&str, &str)>, kept: Option<&Part>| {
        let (from, to, made) = match (from, to) {
            (Some(p), _) => {
                let (t, m) = d.delete(p);
                (p.to_string(), t, m)
            }
            (_, Some((a, b))) => {
                d.rename(a, b, None);
                d.notes();
                (a.to_string(), b.to_string(), false)
            }
            _ => unreachable!(),
        };
        let looked = d.looked(&[parent(&from), parent(&to), "/home/u/.Trash/.index", &to]);
        let r = u.moved(Move { from: Some(&from), to: Some(&to), when: 0, made }, kept, &looked).unwrap();
        same(&u, &d.walked("/"), &format!("{from} -> {to}"));
        (to, r)
    };
    let (deep, p1) = step(&mut d, Some("/home/u/docs/a/deep"), None, None);
    let (a, p2) = step(&mut d, Some("/home/u/docs/a"), None, None);
    let (b1, p3) = step(&mut d, Some("/home/u/docs/b"), None, None);
    let (b2, p4) = step(&mut d, Some("/home/u/pics/b"), None, None);
    assert_eq!((b1.as_str(), b2.as_str()), ("/home/u/.Trash/b", "/home/u/.Trash/b~1"));
    step(&mut d, None, Some((&a, "/home/u/docs/a")), p2.as_ref());
    step(&mut d, None, Some((&deep, "/home/u/docs/a/deep")), p1.as_ref());
    step(&mut d, None, Some((&b2, "/home/u/pics/b")), p4.as_ref());
    step(&mut d, None, Some((&b1, "/home/u/docs/b")), p3.as_ref());
    // All is where it was; the Trash and its notes are new.
    let files = |v: &[String]| v.iter().filter(|l| l.contains("kind: File") && !l.contains(".index")).cloned().collect::<Vec<_>>();
    assert_eq!(files(&says(&u)), files(&before));
}

/// Emptied: the blocks are free again.
#[test]
fn mend_what_is_removed_leaves_the_tree() {
    for whole in [false, true] {
        let mut d = filled("/home/u", whole);
        let (now, _) = d.delete("/home/u/docs");
        let mut u = d.walked("/");
        let free = u.totals.map(|t| t.free);
        d.all.retain(|p, _| *p != now && !p.starts_with(&format!("{now}/")));
        let part = u.moved(Move { from: Some(&now), to: None, when: 0, made: false }, None, &[]).unwrap().unwrap();
        assert_eq!(u.totals.map(|t| t.free), free.map(|f| f + part.blocks()));
        let w = d.walked("/");
        same(&u, &w, "emptied");
    }
}

/// What a tree cannot say is refused, and then nothing of it has changed.
#[test]
fn mend_refuses_what_only_a_walk_can_say() {
    let mut d = filled("/home/u", false);
    d.all.get_mut("/home/u/docs/a/deep/one.txt").unwrap().link_id = Some(9);
    let mut u = d.walked("/");
    let before = says(&u);
    for p in ["/home/u/docs/a/deep/one.txt", "/home/u/docs"] {
        let r = u.moved(Move { from: Some(p), to: None, when: 0, made: false }, None, &[]);
        assert_eq!((r, says(&u) == before), (Err(Lost), true), "{p}: a file of several names");
    }
    assert!(u.moved(Move { from: Some("/home/u/docs/b"), to: None, when: 0, made: false }, None, &[]).is_ok());
    // A folder of 100, the smaller ones under "everything else".
    let mut d = Disk::new("/home/u", false);
    for i in 0..100u64 {
        d.put(&format!("/home/u/f{i:02}"), Kind::File, 200 - i, NOW - i * DAY);
        d.put(&format!("/home/u/d{i:02}/x"), Kind::File, 1000 - i, NOW - i * DAY);
    }
    let mut u = d.walked("/home/u");
    let before = says(&u);
    let gone = |p: &'static str| Move { from: Some(p), to: None, when: 0, made: false };
    let look = d.looked(&["/home/u/d99", "/home/u/f42"]);
    let dir = u.moved(gone("/home/u/d99"), None, &[]);
    assert_eq!((dir, says(&u) == before), (Err(Lost), true));
    assert_eq!(u.moved(Move { to: Some("/x/d99"), ..gone("/home/u/d99") }, None, &[("/x/d99".into(), look[0].1.clone())]), Err(Lost));
    assert!(says(&u) == before);
    // A file there: by the one look at it, and the figures around are what a walk says.
    u.moved(Move { to: Some("/x/f42"), ..gone("/home/u/f42") }, None, &[("/x/f42".into(), look[1].1.clone())]).unwrap();
    d.all.remove("/home/u/f42");
    // Then the largest, one kept by itself.
    u.moved(gone("/home/u/d00"), None, &[]).unwrap();
    d.all.retain(|p, _| !p.starts_with("/home/u/d00"));
    let w = d.walked("/home/u");
    let root = |u: &Usage| {
        let n = &u.nodes[u.root];
        (n.blocks, n.items, n.largest.clone(), n.oldest, n.newest, u.entries)
    };
    assert_eq!(root(&u), root(&w));
    let rest: u64 = u.nodes[u.root].children.iter().map(|&c| if let NodeKind::Rest { count } = u.nodes[c].kind { count } else { 0 }).sum();
    assert_eq!(rest + 63 * 2, w.entries - 1);
    // The oldest of all was among the rest: when that folder changed is not known now, and not said.
    let f99 = d.looked(&["/home/u/f99"]);
    u.moved(Move { to: Some("/x/f99"), ..gone("/home/u/f99") }, None, &[("/x/f99".into(), f99[0].1.clone())]).unwrap();
    assert!(u.nodes[u.root].undated);
}

/// KEY-TOGGLE (LEDGER SR1916): several things at once, in any order and out of folders that hold more than is kept one by one, then back, some or
/// all: the tree is the one a walk makes now. (Not looked at: a thing out of a folder that is itself under "everything else"; what that folder's own
/// record holds then is not known, one at a time neither.)
#[test]
fn mend_a_lot_is_what_a_walk_says() {
    let mut moved = 0;
    for (root, home, whole, many) in [("/", "/home/u", false, false), ("/home/u", "/home/u", false, false), ("/home/u/docs", "/home/u", false, false), ("/", "/home/u", true, false), ("/home/u", "/home/u", false, true)] {
        for seed in 1..=40u64 {
            let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let mut d = filled(home, whole);
            if many {
                (0..90u64).for_each(|i| d.put(&format!("/home/u/pics/m{i:02}"), Kind::File, 200 + i, NOW - i * DAY));
            }
            let mut u = d.walked(root);
            let mut gone: Vec<(String, String, Option<Part>)> = vec![];
            for step in 0..6 {
                let trash = d.trash();
                let back = step % 2 == 1;
                let mut lot: Vec<(String, String, Option<Part>, bool, u64)> = vec![];
                for _ in 0..1 + dice.roll(if many { 40 } else { 6 }) {
                    if back {
                        if gone.is_empty() {
                            break;
                        }
                        let (orig, now, kept) = gone.remove(dice.roll(gone.len()));
                        if d.all.contains_key(&orig) || !d.all.contains_key(parent(&orig)) {
                            continue;
                        }
                        d.rename(&now, &orig, None);
                        d.notes();
                        lot.push((now, orig, kept, false, 0));
                    } else {
                        let may: Vec<String> = d.all.keys().filter(|p| p.starts_with(root) && *p != root && !p.starts_with(&trash) && !home.starts_with(p.as_str()) && !p.starts_with("/elsewhere") && !(many && (p.ends_with("/pics") || p.contains("/pics/b"))) && !lot.iter().any(|l| l.0.starts_with(&format!("{p}/")))).cloned().collect(); // as the window: no folder with a thing out of it
                        if may.is_empty() {
                            break;
                        }
                        let p = may[dice.roll(may.len())].clone();
                        let (now, made) = d.delete(&p);
                        lot.push((p, now, None, made, d.clock - 10));
                    }
                }
                let mut shared: Vec<String> = lot.iter().flat_map(|l| [parent(&l.0).to_string(), parent(&l.1).to_string()]).chain([format!("{trash}/.index")]).collect();
                shared.sort();
                shared.dedup();
                let shared = d.looked(&shared.iter().map(String::as_str).collect::<Vec<_>>());
                let mut sure = true;
                let parts: Vec<Option<Part>> = u.moved_all(&shared, |u| {
                    lot.iter()
                        .map(|(from, to, kept, made, when)| {
                            let own = d.looked(&if *made { vec![to.as_str(), trash.as_str(), home] } else { vec![to.as_str()] });
                            let r = u.moved(Move { from: Some(from), to: Some(to), when: *when, made: *made }, kept.as_ref(), &own);
                            sure &= r.is_ok();
                            r.unwrap_or(None)
                        })
                        .collect()
                });
                if !sure {
                    // `many`: a folder that was under "everything else".
                    assert!((whole && back) || many, "root {root}, seed {seed}, step {step}");
                    u = d.walked(root);
                } else {
                    moved += lot.len();
                }
                let what = format!("root {root}, whole {whole}, many {many}, seed {seed}, step {step}: {} at once, back {back}", lot.len());
                if !back {
                    gone.extend(lot.into_iter().zip(parts).map(|(l, p)| (l.0, l.1, p)));
                }
                if many {
                    // What is kept one by one differs from a new walk's; the figures of every folder do not.
                    let w = d.walked(root);
                    let folders = |u: &Usage| {
                        let mut v: Vec<_> = u.nodes.iter().enumerate().filter(|(i, n)| n.kind == NodeKind::Dir && (n.parent.is_some() || *i == u.root)).map(|(_, n)| (n.path.clone(), n.blocks, n.items, n.own, n.largest.first().map(|l| l.name.clone()))).collect();
                        v.sort();
                        v
                    };
                    let (mut a, mut b) = (folders(&u), folders(&w));
                    let both: Vec<String> = a.iter().map(|f| f.0.clone()).filter(|p| b.iter().any(|f| f.0 == *p)).collect();
                    a.retain(|f| both.contains(&f.0));
                    b.retain(|f| both.contains(&f.0));
                    assert!(both.len() > 3, "{what}");
                    assert_eq!((a, u.entries), (b, w.entries), "{what}");
                } else {
                    same(&u, &d.walked(root), &what);
                }
            }
        }
    }
    assert!(moved > 2_000, "{moved}");
}

/// BYSIZE-NODES-EVEN (LEDGER SR1923): the same where the tree had more parts than are kept, and its smaller folders are closed: after Deletes and
/// put-backs every folder kept says what a walk says, or the tree says that it cannot follow.
#[test]
fn mend_after_the_evening_out() {
    let (mut moves, mut lost, mut closed) = (0, 0, 0);
    let b = Budget { max_nodes: 150, top_n: 8, ..Budget::default() };
    for seed in 1..=60u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut d = Disk::new("/home/u", false);
        for i in 0..400u64 {
            let (a, c) = (dice.roll(9), dice.roll(6));
            d.put(&format!("/home/u/a{a}/c{c}/f{i}"), Kind::File, 1 + dice.roll(300) as u64 * (1 + a as u64), NOW - (1 + i) * DAY);
        }
        let mut u = d.walked_with("/home/u", &b);
        closed += u.nodes.iter().filter(|n| n.kind == NodeKind::Dir && n.children.len() == 1).count();
        let mut gone: Vec<(String, String, Option<Part>)> = vec![];
        for step in 0..12 {
            let back = !gone.is_empty() && dice.roll(3) == 0;
            // What a person can choose: a thing with a line of its own, not in the Trash.
            let (from, to, kept, made) = if back {
                let (orig, now, kept) = gone.remove(dice.roll(gone.len()));
                if d.all.contains_key(&orig) || !d.all.contains_key(parent(&orig)) {
                    continue;
                }
                d.rename(&now, &orig, None);
                d.notes();
                (now, orig, kept, false)
            } else {
                let may: Vec<String> = u.nodes.iter().filter(|n| n.parent.is_some() && !matches!(n.kind, NodeKind::Rest { .. }) && !n.path.contains("/.Trash")).map(|n| n.path.clone()).collect();
                let p = may[dice.roll(may.len())].clone();
                let (now, made) = d.delete(&p);
                (p, now, None, made)
            };
            let looked = d.looked(&[parent(&from), parent(&to), "/home/u/.Trash/.index", &to]);
            match u.moved(Move { from: Some(&from), to: Some(&to), when: d.clock - 10, made }, kept.as_ref(), &looked) {
                Ok(part) => {
                    moves += 1;
                    if !back {
                        gone.push((from.clone(), to.clone(), part));
                    }
                }
                Err(Lost) => {
                    lost += 1;
                    u = d.walked_with("/home/u", &b);
                }
            }
            let w = d.walked_with("/home/u", &Budget { max_nodes: usize::MAX, top_n: usize::MAX / 4, ..b });
            for n in u.nodes.iter().filter(|n| n.kind == NodeKind::Dir && (n.parent.is_some() || n.path == "/home/u")) {
                let x = &w.nodes[w.find(&n.path).unwrap_or_else(|| panic!("seed {seed}, step {step}: {} is not there", n.path))];
                // Of a folder closed inside another its own record is not known, one block here ([`mend_a_lot_is_what_a_walk_says`]).
                assert!(n.items == x.items && n.blocks.abs_diff(x.blocks) <= 2 * (step + 1) as u64, "seed {seed}, step {step}, {from} -> {to}: {} says {} in {}, a walk {} in {}", n.path, n.blocks, n.items, x.blocks, x.items);
            }
            assert_eq!(u.entries, w.entries);
        }
    }
    assert!(moves > 400 && closed > 200 && lost * 10 < moves, "{moves} moves, {lost} lost, {closed} closed");
}
