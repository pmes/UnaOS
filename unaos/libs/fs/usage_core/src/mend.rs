// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE COUNTED TREE KEPT TRUE (MATRIX-TRASH-BYSIZE, LEDGER SR1857; Peter, R140: the by-size view "should integrate with the file browser and
//! be fully interactive"). CHARTER: Amber Bytes — shared-core. When a thing goes to the Trash or comes back, [`Usage::moved`] takes
//! its nodes out of the tree and puts them in where it is now, and every folder around either place follows: blocks, entries, kept
//! versions, the three largest, the change span; then the volume's parts, the Trash's lists and the old files. **Nothing is walked.**
//! The result is the tree a walk would make now (tests/mend.rs compares the two after any order of moves).
//!
//! What a tree cannot say is refused ([`Lost`], the tree untouched), and the caller counts anew:
//! - a file of several names, or a folder with one in it: its blocks may belong to a name that stays;
//! - a folder the walk had put under "everything else": what it held is not known;
//! - on a volume that keeps versions or snapshots, one that comes out of the Trash with more in it than was kept one by one.

use alloc::string::String;
use alloc::vec::Vec;

use matrix_core::Kind;

use crate::card::folder_of;
use crate::class::{Class, class_of};
use crate::held::Facts;
use crate::model::{Node, NodeKind, OldFile, TrashDir, TrashItem, Usage, VFile, rank, span, unreachable_node};
use crate::words::name_of;

/// The tree cannot follow this move: count anew.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lost;

/// A thing and all that is in it, as a tree holds them: node 0 is the thing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    nodes: Vec<Node>,
    vfiles: Vec<VFile>,
    /// Those of its files that were among the large and old ones, for the blocks they lie in.
    old: Vec<OldFile>,
}

/// One rename, as the window names both ends; None: a place its folder does not hold.
#[derive(Clone, Copy, Debug)]
pub struct Move<'a> {
    pub from: Option<&'a str>,
    pub to: Option<&'a str>,
    /// When it went to the Trash.
    pub when: u64,
    /// The Trash was made for it.
    pub made: bool,
}

impl Part {
    /// One thing alone, by one look at it.
    fn of(path: &str, f: &Facts) -> Part {
        let own = f.own.count();
        let dated = f.kind == Kind::File && f.mtime > 0;
        let n = Node {
            name: name_of(path).into(),
            path: path.into(),
            kind: match f.kind {
                Kind::Dir => NodeKind::Dir,
                Kind::File => NodeKind::File,
                Kind::Symlink => NodeKind::Link,
                Kind::Other => NodeKind::Other,
            },
            class: class_of(path, name_of(path), f.kind),
            id: f.id,
            mtime: f.mtime,
            size: f.size,
            own,
            blocks: own,
            items: 1,
            oldest: if dated { f.mtime } else { 0 },
            newest: if dated { f.mtime } else { 0 },
            linked: f.link_id.is_some(),
            ..unreachable_node()
        };
        Part { nodes: alloc::vec![n], vfiles: Vec::new(), old: Vec::new() }
    }

    /// One thing that has nothing in it, or is no folder, by one look at it: for one that is new here.
    pub fn one(path: &str, f: &Facts) -> Part {
        Part::of(path, f)
    }

    /// The thing at `path` of another tree (the Trash's own, counted): a copy.
    pub fn from_tree(u: &Usage, path: &str) -> Option<Part> {
        let order = u.below(u.find(path)?);
        let mut nodes: Vec<Node> = order.iter().map(|&i| u.nodes[i].clone()).collect();
        renumber(&mut nodes, &order);
        Some(Part { nodes, vfiles: Vec::new(), old: Vec::new() })
    }

    pub fn blocks(&self) -> u64 {
        self.nodes[0].blocks
    }

    /// What its kept versions hold, wherever it is.
    fn vers(&self) -> u64 {
        self.nodes.iter().map(|n| if matches!(n.kind, NodeKind::Rest { .. }) { n.vers } else { n.versions.iter().map(|v| v.only).sum() }).sum()
    }

    /// The same thing at `path`, in the Trash or out of it.
    fn at(&mut self, path: &str, in_trash: bool, trashed_at: Option<u64>) {
        let old = self.nodes[0].path.len();
        self.nodes[0].name = name_of(path).into();
        self.nodes[0].trashed_at = trashed_at;
        // The last first: what is in a folder comes after it.
        for i in (0..self.nodes.len()).rev() {
            let below: u64 = self.nodes[i].children.iter().map(|&c| self.nodes[c].vers).sum();
            let n = &mut self.nodes[i];
            n.path = String::from(path) + &n.path[old..];
            n.in_trash = in_trash;
            let kind = match n.kind {
                NodeKind::Rest { .. } => {
                    n.class = if in_trash { Class::Trash } else { Class::Smaller };
                    if in_trash {
                        n.vers = 0;
                    }
                    continue;
                }
                NodeKind::Dir => Kind::Dir,
                NodeKind::File => Kind::File,
                NodeKind::Link => Kind::Symlink,
                NodeKind::Other => Kind::Other,
            };
            n.class = class_of(&n.path, &n.name, kind);
            n.vers = if in_trash { 0 } else { below + n.versions.iter().map(|v| v.only).sum::<u64>() };
        }
        for p in self.vfiles.iter_mut().map(|f| &mut f.path).chain(self.old.iter_mut().map(|f| &mut f.path)) {
            *p = String::from(path) + &p[old..];
        }
    }
}

/// Node `order[k]` of a tree is `nodes[k]`.
fn renumber(nodes: &mut [Node], order: &[usize]) {
    let map: alloc::collections::BTreeMap<usize, usize> = order.iter().enumerate().map(|(k, &i)| (i, k)).collect();
    for n in nodes {
        n.children.iter_mut().for_each(|c| *c = map[c]);
        n.parent = n.parent.and_then(|p| map.get(&p).copied());
    }
}

/// `path` is `folder` or lies in it.
pub(crate) fn within(path: &str, folder: &str) -> bool {
    let f = folder.trim_end_matches('/');
    if f.is_empty() {
        // The top of a volume, or of a window that names things from its own folder on.
        return path.starts_with('/') == folder.starts_with('/');
    }
    path.strip_prefix(f).is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

/// Where a thing goes in the tree: a node of its own in this folder, or under this "everything else".
enum Place {
    In(usize),
    Under(usize),
}

impl Usage {
    /// KEY-TOGGLE (LEDGER SR1916): several things moved, by `f`; the folders around them are put in order once, after all of them, and
    /// `looked` are looks at places they share.
    pub fn moved_all<R>(&mut self, looked: &[(String, Facts)], f: impl FnOnce(&mut Usage) -> R) -> R {
        self.late = Some(alloc::collections::BTreeSet::new());
        let r = f(self);
        for (path, f) in looked {
            self.look(path, f);
        }
        let late = self.late.take().unwrap_or_default();
        self.settle(late.into_iter().filter(|&i| self.nodes[i].kind == NodeKind::Dir && (i == self.root || self.nodes[i].parent.is_some())).collect());
        self.trash_again();
        r
    }

    /// These folders in order, what is in a folder before the folder.
    fn settle(&mut self, mut late: Vec<usize>) {
        late.sort_by_key(|&i| core::cmp::Reverse(self.nodes[i].path.matches('/').count() + (i != self.root) as usize));
        for i in late {
            self.order(i);
        }
    }

    /// The thing at `m.from` is at `m.to` now. `kept` is what the tree said of it when it left, for one that comes from where the
    /// tree does not reach; `looked` are looks taken after the move at the places it touches: both folders, the Trash's own notes,
    /// the thing itself, and the folder a Trash was made in, as far as they are there. Answers what the thing was, to be kept for its way back.
    pub fn moved(&mut self, m: Move, kept: Option<&Part>, looked: &[(String, Facts)]) -> Result<Option<Part>, Lost> {
        let root = self.nodes[self.root].path.clone();
        let here = |p: Option<&str>| p.map(String::from).filter(|p| within(p, &root) && *p != root);
        let (from, to) = (here(m.from), here(m.to));
        let facts = |p: &str| looked.iter().find(|l| l.0 == p).map(|l| &l.1);
        if from.is_none() && to.is_none() {
            return Ok(kept.cloned());
        }
        // What it is, and that both ends can follow, before anything is touched.
        let node = from.as_deref().and_then(|p| self.find(p));
        if let (Some(i), Some(late)) = (node, self.late.as_ref().filter(|l| !l.is_empty())) {
            // Something left it, or came, in the same lot: it goes as it is now.
            let mine: Vec<usize> = self.below(i).into_iter().filter(|k| late.contains(k)).collect();
            self.settle(mine);
        }
        let mut part = kept.cloned().or_else(|| node.map(|i| self.lift(i)));
        let itself = m.to.or(m.from).and_then(|p| facts(p).map(|f| (p, f)));
        if part.is_none() {
            part = itself.filter(|(_, f)| f.kind != Kind::Dir).map(|(p, f)| Part::of(p, f));
        }
        let mut part = part.ok_or(Lost)?;
        let p = &part.nodes;
        let came_from_trash = p[0].in_trash;
        let from_trash = from.as_deref().is_some_and(|p| self.trash_dirs.iter().any(|d| within(p, &d.path)));
        let more = p.iter().any(|n| matches!(n.kind, NodeKind::Rest { .. }));
        if p[0].linked || p.iter().any(|n| n.is_trash) || (from.is_some() != to.is_some() && !self.snaps.is_empty()) {
            return Err(Lost);
        }
        if to.is_some() && came_from_trash && self.totals.is_some() && (more || !self.snaps.is_empty() || (part.vfiles.is_empty() && p.iter().any(|n| !n.versions.is_empty()))) {
            return Err(Lost);
        }
        let new_trash = to.as_deref().map(folder_of).filter(|t| m.made && self.find(t).is_none()).map(String::from);
        if let Some(t) = &to {
            self.place(new_trash.as_deref().unwrap_or(t))?;
        }
        if let (Some(f), None) = (&from, node) {
            self.place(f)?;
        }

        let vers = part.vers();
        let (blocks, items) = (part.blocks(), part.nodes[0].items);
        let left = part.clone();
        if let Some(f) = &from {
            let rest = match self.place(f) {
                Ok(Place::Under(r)) => Some(r),
                Ok(Place::In(p)) => self.rest(p),
                Err(Lost) => None,
            };
            // Neither a node nor under "everything else": it came after the walk, and was never counted.
            if node.is_some() || rest.is_some() {
                self.entries = self.entries.saturating_sub(items);
                self.share(from_trash, blocks, vers, false);
            }
            match (node, rest) {
                (Some(i), _) => self.take_out(i),
                (None, Some(r)) => self.fold(r, &Node { in_trash: from_trash, path: f.clone(), ..part.nodes[0].clone() }, false),
                (None, None) => {}
            }
            self.vfiles.retain(|v| !within(&v.path, f));
            self.old.retain(|o| !within(&o.path, f));
            self.trash_items.retain(|t| !within(&t.path, f));
        }
        if let (Some(t), Some(f)) = (&new_trash, new_trash.as_deref().and_then(facts)) {
            let mut dir = Part::of(t, f);
            // A volume that knows its Trash by its homes has it from now on; a host's is a folder like any other.
            let known = self.totals.is_some();
            if known {
                let n = &mut dir.nodes[0];
                (n.is_trash, n.in_trash, n.class, n.trash_b) = (true, true, Class::Trash, n.blocks);
                self.trash_dirs.push(TrashDir { home: folder_of(t).into(), path: t.clone(), blocks: 0, own: 0 });
            }
            self.entries += 1;
            self.share(known, dir.blocks(), 0, true);
            self.held(dir.blocks(), true);
            self.put_in(t, dir);
        }
        if let Some(t) = &to {
            let trash = self.trash_dirs.iter().find(|d| d.path == folder_of(t)).map(|d| d.home.clone());
            part.at(t, trash.is_some(), trash.as_ref().map(|_| m.when));
            self.entries += items;
            self.share(trash.is_some(), blocks, vers, true);
            self.listed_in(&part, trash);
            self.put_in(t, part);
        }
        if from.is_some() != to.is_some() {
            self.held(blocks, to.is_some());
        }
        for (path, f) in looked {
            self.look(path, f);
        }
        self.trash_again();
        Ok(Some(left))
    }

    /// MATRIX-TRASH-EMPTY (LEDGER SR1858): the Trash at `dir` was emptied; `looked` as in [`Usage::moved`].
    pub fn emptied(&mut self, dir: &str, looked: &[(String, Facts)]) -> Result<(), Lost> {
        if !within(dir, &self.nodes[self.root].path) {
            return Ok(());
        }
        let i = self.find(dir).ok_or(Lost)?;
        let kids = self.nodes[i].children.clone();
        if !self.snaps.is_empty() || kids.iter().any(|&k| self.nodes[k].linked) {
            return Err(Lost);
        }
        let known = self.nodes[i].in_trash;
        for k in kids {
            if self.nodes[k].name == trash_core::INDEX {
                continue;
            }
            let (blocks, items) = (self.nodes[k].blocks, self.nodes[k].items);
            self.take_out(k);
            self.entries = self.entries.saturating_sub(items);
            self.share(known, blocks, 0, false);
            self.held(blocks, false);
        }
        let inside = |p: &str| p != dir && within(p, dir);
        self.vfiles.retain(|v| !inside(&v.path));
        self.old.retain(|o| !inside(&o.path));
        self.trash_items.retain(|t| !inside(&t.path));
        for (path, f) in looked {
            self.look(path, f);
        }
        self.trash_again();
        Ok(())
    }

    /// The Trash folders' own list, by their nodes.
    fn trash_again(&mut self) {
        for d in 0..self.trash_dirs.len() {
            if let Some(i) = self.find(&self.trash_dirs[d].path) {
                (self.trash_dirs[d].blocks, self.trash_dirs[d].own) = (self.nodes[i].blocks, self.nodes[i].own);
            }
        }
    }

    /// Node `i` and everything below it, each folder before what is in it.
    fn below(&self, i: usize) -> Vec<usize> {
        let mut order = alloc::vec![i];
        let mut k = 0;
        while k < order.len() {
            order.extend_from_slice(&self.nodes[order[k]].children);
            k += 1;
        }
        order
    }

    /// What is at node `i`, copied.
    fn lift(&self, i: usize) -> Part {
        let order = self.below(i);
        let mut nodes: Vec<Node> = order.iter().map(|&i| self.nodes[i].clone()).collect();
        renumber(&mut nodes, &order);
        let path = &self.nodes[i].path;
        Part {
            nodes,
            vfiles: self.vfiles.iter().filter(|f| within(&f.path, path)).cloned().collect(),
            old: self.old.iter().filter(|f| within(&f.path, path)).cloned().collect(),
        }
    }

    /// Folder `p`'s "everything else".
    fn rest(&self, p: usize) -> Option<usize> {
        self.nodes[p].children.iter().copied().find(|&c| matches!(self.nodes[c].kind, NodeKind::Rest { .. }))
    }

    fn place(&self, path: &str) -> Result<Place, Lost> {
        let mut folder = folder_of(path);
        if let Some(p) = self.find(folder) {
            return Ok(match self.rest(p) {
                // Too deep for what is in it to be kept one by one.
                Some(r) if self.nodes[p].children.len() == 1 => Place::Under(r),
                _ => Place::In(p),
            });
        }
        loop {
            let up = folder_of(folder);
            if up == folder {
                return Err(Lost);
            }
            if let Some(p) = self.find(up) {
                return self.rest(p).map(Place::Under).ok_or(Lost);
            }
            folder = up;
        }
    }

    fn take_out(&mut self, i: usize) {
        let up = self.nodes[i].parent.expect("the root is never moved");
        let n = self.nodes[i].clone();
        for k in self.below(i) {
            self.nodes[k] = unreachable_node();
            self.free.push(k);
        }
        self.nodes[up].children.retain(|&c| c != i);
        self.nodes[up].largest.retain(|l| l.name != n.name);
        self.count(up, n.blocks, n.items, n.vers, n.in_trash, false);
    }

    fn put_in(&mut self, path: &str, part: Part) {
        let n = part.nodes[0].clone();
        match self.place(path) {
            Ok(Place::Under(r)) => self.fold(r, &n, true),
            Ok(Place::In(up)) => {
                let at: Vec<usize> = (0..part.nodes.len())
                    .map(|_| {
                        self.free.pop().unwrap_or_else(|| {
                            self.nodes.push(unreachable_node());
                            self.nodes.len() - 1
                        })
                    })
                    .collect();
                for (k, mut n) in part.nodes.into_iter().enumerate() {
                    n.children.iter_mut().for_each(|c| *c = at[*c]);
                    n.parent = Some(n.parent.map_or(up, |p| at[p]));
                    self.nodes[at[k]] = n;
                }
                self.nodes[up].children.push(at[0]);
                rank(&mut self.nodes[up].largest, &n.name, n.blocks, n.is_trash);
                self.nodes[up].linked |= n.linked;
                self.count(up, n.blocks, n.items, n.vers, n.in_trash, true);
            }
            Err(Lost) => {}
        }
    }

    /// The figures of `n` go under the "everything else" `r`, or leave it.
    fn fold(&mut self, r: usize, n: &Node, more: bool) {
        let up = self.nodes[r].parent.expect("it is in a folder");
        let e = &mut self.nodes[r];
        if more {
            span(&mut e.oldest, &mut e.newest, (n.oldest, n.newest));
        } else if n.oldest > 0 && (n.oldest <= e.oldest || n.newest >= e.newest) {
            e.undated = true;
        }
        let trash = n.in_trash;
        self.count(r, n.blocks, n.items, n.vers, trash, more);
        let items = self.nodes[r].items;
        self.nodes[r].kind = NodeKind::Rest { count: items };
        if items == 0 {
            self.nodes[r] = unreachable_node();
            self.free.push(r);
            self.nodes[up].children.retain(|&c| c != r);
            self.count(up, 0, 0, 0, trash, true);
        } else if self.nodes[up].path == folder_of(&n.path) {
            let top = &mut self.nodes[up].largest;
            if more && top.len() == crate::model::LARGEST {
                rank(top, &n.name, n.blocks, false);
            } else if !more {
                top.retain(|l| l.name != n.name);
            }
        }
    }

    /// Node `i` and each folder around it hold so much more, or less.
    fn count(&mut self, i: usize, blocks: u64, items: u64, vers: u64, trash: bool, more: bool) {
        let add = |n: &mut u64, d: u64| *n = if more { *n + d } else { n.saturating_sub(d) };
        let mut at = Some(i);
        while let Some(i) = at {
            let n = &mut self.nodes[i];
            add(&mut n.blocks, blocks);
            add(&mut n.items, items);
            if n.is_trash {
                n.trash_b = n.blocks;
            } else if !n.in_trash {
                add(&mut n.vers, vers);
                if trash {
                    add(&mut n.trash_b, blocks);
                }
            }
            at = n.parent;
            if n.kind == NodeKind::Dir {
                match &mut self.late {
                    Some(l) => {
                        l.insert(i);
                    }
                    None => self.order(i),
                }
            }
        }
    }

    /// Folder `i`'s children by size, its largest and its change span, from them as they are now.
    fn order(&mut self, i: usize) {
        let mut kids = core::mem::take(&mut self.nodes[i].children);
        kids.sort_by(|&a, &b| {
            let (a, b) = (&self.nodes[a], &self.nodes[b]);
            let rest = |n: &Node| matches!(n.kind, NodeKind::Rest { .. });
            rest(a).cmp(&rest(b)).then_with(|| b.blocks.cmp(&a.blocks)).then_with(|| a.name.cmp(&b.name))
        });
        let (mut changed, mut undated) = ((0, 0), false);
        for &c in &kids {
            let c = &self.nodes[c];
            span(&mut changed.0, &mut changed.1, (c.oldest, c.newest));
            undated |= c.undated;
        }
        let mut top = core::mem::take(&mut self.nodes[i].largest);
        for l in &mut top {
            if let Some(&c) = kids.iter().find(|&&c| self.nodes[c].name == l.name) {
                l.blocks = self.nodes[c].blocks;
            }
        }
        top.sort_by(|a, b| b.blocks.cmp(&a.blocks).then_with(|| a.name.cmp(&b.name)));
        let n = &mut self.nodes[i];
        (n.children, n.oldest, n.newest, n.undated) = (kids, changed.0, changed.1, undated);
        // Those kept one by one are larger than what is under "everything else".
        for &c in &self.nodes[i].children {
            let c = &self.nodes[c];
            if !matches!(c.kind, NodeKind::Rest { .. }) && !top.iter().any(|l| l.name == c.name) {
                rank(&mut top, &c.name, c.blocks, c.is_trash);
            }
        }
        self.nodes[i].largest = top;
    }

    /// One look at the entry at `path`: what it holds itself, and its time, are these now.
    fn look(&mut self, path: &str, f: &Facts) {
        let Some(i) = self.find(path) else {
            // The Trash's notes, new with it.
            if name_of(path) == trash_core::INDEX && f.kind == Kind::File && matches!(self.place(path), Ok(Place::In(p)) if self.rest(p).is_none()) {
                let notes = Part::of(path, f);
                self.entries += 1;
                self.share(false, notes.blocks(), 0, true);
                self.held(notes.blocks(), true);
                self.put_in(path, notes);
            }
            return;
        };
        let n = &mut self.nodes[i];
        if n.linked && n.kind != NodeKind::Dir {
            return;
        }
        let (was, own, trash) = (n.own, f.own.count(), n.in_trash);
        (n.id, n.mtime, n.size, n.own) = (f.id, f.mtime, f.size, own);
        if n.kind == NodeKind::File && f.mtime > 0 {
            (n.oldest, n.newest) = (f.mtime, f.mtime);
        }
        self.count(i, own.abs_diff(was), 0, 0, trash, own >= was);
        self.share(trash, own.abs_diff(was), 0, own >= was);
        self.held(own.abs_diff(was), own >= was);
    }

    /// The volume's parts: `blocks`, `vers` of them kept versions, are in the Trash or among the files, or no longer.
    fn share(&mut self, trash: bool, blocks: u64, vers: u64, more: bool) {
        let Some(p) = &mut self.parts else { return };
        let add = |n: &mut u64, d: u64| *n = if more { *n + d } else { n.saturating_sub(d) };
        if trash {
            add(&mut p.trash, blocks);
        } else {
            add(&mut p.files, blocks.saturating_sub(vers));
            add(&mut p.versions, vers);
        }
    }

    /// `blocks` more of the volume are held by something in the tree, or are free again.
    fn held(&mut self, blocks: u64, more: bool) {
        let add = |n: &mut u64, more: bool| *n = if more { *n + blocks } else { n.saturating_sub(blocks) };
        if let Some(t) = &mut self.totals {
            add(&mut t.free, !more);
        }
        if let Some(p) = &mut self.parts {
            add(&mut p.free, !more);
            add(&mut p.used, more);
            add(&mut p.attributed, more);
        }
    }

    /// The lists beside the tree know of `p`, where it is now.
    fn listed_in(&mut self, p: &Part, trash: Option<String>) {
        let n = &p.nodes[0];
        if let Some(home) = trash {
            self.trash_items.push(TrashItem { path: n.path.clone(), home, blocks: n.blocks, trashed_at: n.trashed_at, mtime: n.mtime });
            self.trash_items.sort_by(|a, b| a.trashed_at.unwrap_or(0).cmp(&b.trashed_at.unwrap_or(0)).then_with(|| a.path.cmp(&b.path)));
            return;
        }
        self.vfiles.extend(p.vfiles.iter().cloned());
        let Some(days) = self.config.old_days else { return };
        for n in p.nodes.iter().filter(|n| n.kind == NodeKind::File && n.mtime > 0 && n.blocks >= self.config.old_min_blocks) {
            if self.config.now.saturating_sub(n.mtime) >= days.saturating_mul(86_400) {
                // Where its blocks lie is asked only beside snapshots ([`Lost`] above).
                let runs = p.old.iter().find(|o| o.path == n.path).map_or(Vec::new(), |o| o.runs.clone());
                self.old.push(OldFile { path: n.path.clone(), id: n.id, blocks: n.blocks, mtime: n.mtime, size: n.size, runs, versions: n.versions.len() });
            }
        }
        self.old.sort_by(|a, b| b.blocks.cmp(&a.blocks).then_with(|| a.path.cmp(&b.path)));
        self.old.truncate(crate::model::Budget::default().top_n.max(1));
    }
}
