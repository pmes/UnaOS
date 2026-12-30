// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10655): the page tree (ISO 32000-1 §7.7.3), read once into an index of some thirty bytes a page. A
//! [`Page`] is made from the file when it is asked for ([`Document::page`]), so how many there are costs next to nothing, and
//! none is left out without a word: one that cannot be read keeps its place, [`Document::page`] says why, and where the walk
//! ends early the tree's own /Count says how many are missing. Only a tree whose root cannot be read has no pages at all.

use alloc::collections::BTreeSet;
use alloc::rc::Rc;
use alloc::vec::Vec;

use crate::budget::cost;
use crate::doc::{Document, Inherit, Page};
use crate::object::{Dict, Object, Ref};
use crate::{Error, MAX_DEPTH, MAX_PAGES};

/// A /Pages node: which of its parent's /Kids it is. The root is node 0.
#[derive(Debug, Clone, Copy)]
struct Node {
    parent: u32,
    kid: u32,
}

#[derive(Debug, Clone, Copy)]
struct Leaf {
    node: u32,
    kid: u32,
    obj: Option<Ref>,
    size: [f32; 2],
}

/// `Leaf::node` of a page that is there and cannot be read.
const LOST: u32 = u32::MAX;

/// Where the pages are.
#[derive(Debug, Default)]
pub(crate) struct Index {
    nodes: Vec<Node>,
    leaves: Vec<Leaf>,
    /// /Pages is itself a page.
    lone: bool,
    /// Pages past `leaves` that the walk did not come to.
    tail: usize,
    /// The first thing that kept a page from being read.
    why: Option<Error>,
    /// The first that is not only damage to one page: with it there is no list of them all.
    hard: Option<Error>,
    /// The file did not give all that was asked of it meanwhile: a page that is lost may be there the next time.
    unsure: bool,
}

impl Index {
    fn count(&self) -> usize {
        self.leaves.len() + self.tail
    }
    fn lost(&mut self, why: Error, hard: bool) {
        if hard {
            self.hard.get_or_insert(why.clone());
        }
        self.why.get_or_insert(why);
    }
}

/// One node's /Kids and what they inherit: kept while pages under it are asked for.
pub(crate) struct Level {
    node: u32,
    kids: Vec<Object>,
    inherit: Inherit,
    held: usize,
}

/// The work of reading the pages of a file that is not in memory for the first time: some ten thousand of them, far apart.
pub(crate) const FIRST_LOOK: u64 = 1_000_000_000;

/// Bytes a set's entry is counted as, its nodes with it.
const SEEN: usize = 32;

fn is_tree(d: &Dict) -> bool {
    match d.name(b"Type") {
        Some(b"Pages") => true,
        Some(b"Page") => false,
        _ => d.contains(b"Kids"),
    }
}

impl Document {
    /// How many pages there are, those that cannot be read among them.
    pub fn page_count(&self) -> Result<usize, Error> {
        Ok(self.index()?.count())
    }

    /// How many of them cannot be read ([`Document::page`] says why).
    pub fn pages_lost(&self) -> Result<usize, Error> {
        let ix = self.index()?;
        Ok(ix.tail + ix.leaves.iter().filter(|l| l.node == LOST).count())
    }

    /// Each page's size in points as it is drawn: /CropBox, /Rotate applied.
    pub fn page_sizes(&self) -> Result<Vec<(f32, f32)>, Error> {
        let ix = self.index()?;
        let mut v = self.meter().list(ix.count()).ok_or(Error::TooLarge)?;
        v.extend(ix.leaves.iter().map(|l| (l.size[0], l.size[1])));
        // Those that were not come to: as the last one that was.
        let last = v.last().copied().unwrap_or((612.0, 792.0));
        v.resize(ix.count(), last);
        Ok(v)
    }

    /// Each page object's reference, as [`Document::pages`] lists them: what a destination is resolved against.
    pub fn page_refs(&self) -> Result<Vec<Option<Ref>>, Error> {
        let ix = self.index()?;
        let mut v = self.meter().list(ix.count()).ok_or(Error::TooLarge)?;
        v.extend(ix.leaves.iter().map(|l| l.obj));
        v.resize(ix.count(), None);
        Ok(v)
    }

    /// Page `i`, read now. Its `contents` are left in the file: [`Document::contents_of`] and the renderer read them.
    pub fn page(&self, i: usize) -> Result<Page, Error> {
        let _turn = self.turn();
        self.look_again(i);
        self.all_read(|| {
            let ix = self.index()?;
            let why = ix.why.clone().unwrap_or(Error::Missing);
            let leaf = match ix.leaves.get(i) {
                Some(l) if l.node != LOST => *l,
                _ if i < ix.count() => return Err(why),
                _ => return Err(Error::Missing),
            };
            let (d, inherit) = self.leaf(&ix, &leaf)?;
            self.page_of(d, leaf.obj, inherit, None)
        })
    }

    /// Page `i` is lost, and the disk may be why: the pages are listed anew. (Only for such a page, and once each time it is asked for:
    /// a disk with a bad place on it has every page's list read as often as the pages there are looked at, no more.)
    fn look_again(&self, i: usize) {
        let lost = |ix: &Rc<Index>| ix.unsure && ix.leaves.get(i).map_or(i < ix.count(), |l| l.node == LOST);
        if !matches!(&*self.index.borrow(), Some(Ok(ix)) if lost(ix)) {
            return;
        }
        if let Some(Ok(ix)) = self.index.borrow_mut().take() {
            self.meter().free(ix.nodes.len() * core::mem::size_of::<Node>() + ix.leaves.capacity() * core::mem::size_of::<Leaf>());
        }
    }

    /// `f`, or [`Error::Read`] when the file did not give all it was asked for meanwhile: much of what is not there is null, and
    /// that is not what the file says.
    fn all_read<T>(&self, f: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
        let before = self.file().failures();
        let r = f();
        if self.file().failures() == before { r } else { Err(Error::Read) }
    }

    /// Every page in order, for a caller with room for them all; else an error, never
    /// some of them. One whose object is damaged is there with nothing on it, and its `render` says why, so that the third page is
    /// the third for [`Document::page_refs`] and [`Document::page_count`] too.
    pub fn pages(&self) -> Result<Vec<Page>, Error> {
        let _turn = self.turn();
        self.all_read(|| self.list_all())
    }

    fn list_all(&self) -> Result<Vec<Page>, Error> {
        let ix = self.index()?;
        if let Some(why) = &ix.hard {
            return Err(why.clone());
        }
        let mut contents = self.budget().read.mem / 8;
        let mut out = Vec::new();
        out.try_reserve_exact(ix.count()).map_err(|_| Error::TooLarge)?;
        for i in 0..ix.count() {
            let Some(leaf) = ix.leaves.get(i).filter(|l| l.node != LOST) else {
                let size = ix.leaves.get(i).map_or([612.0, 792.0], |l| l.size);
                if !self.give(core::mem::size_of::<Page>()) {
                    return Err(Error::TooLarge);
                }
                out.push(Page::lost(size, ix.why.clone().unwrap_or(Error::Missing)));
                continue;
            };
            let (d, inherit) = self.leaf(&ix, leaf)?;
            out.push(self.page_of(d, leaf.obj, inherit, Some(&mut contents))?);
        }
        Ok(out)
    }

    /// A page's own dictionary, and what it inherits.
    fn leaf(&self, ix: &Index, leaf: &Leaf) -> Result<(Dict, Inherit), Error> {
        if ix.lone {
            return Ok((self.root_node()?.0, Inherit::default()));
        }
        let level = self.level_of(ix, leaf.node)?;
        match self.fetch(level.kids.get(leaf.kid as usize).ok_or(Error::Missing)?)? {
            Object::Dict(d) => Ok((d, level.inherit.clone())),
            _ => Err(Error::Missing),
        }
    }

    fn root_node(&self) -> Result<(Dict, Option<Ref>), Error> {
        let cat = self.catalog().ok_or(Error::Missing)?;
        let root = cat.get(b"Pages").ok_or(Error::Missing)?;
        match self.fetch(root)? {
            Object::Dict(d) => Ok((d, root.as_ref())),
            _ => Err(Error::Missing),
        }
    }

    fn index(&self) -> Result<Rc<Index>, Error> {
        if let Some(ix) = self.index.borrow().as_ref() {
            return ix.clone();
        }
        let _turn = self.turn();
        if self.meter().stopped().is_some() {
            // The call this is part of has run out: that says nothing of the tree.
            return Err(Error::TooLarge);
        }
        let mark = self.meter().held() - self.cached();
        // Every page is looked at once, wherever it is in the file: that is paid for beside the work of a call.
        self.meter().set_aside(if self.file().in_memory() { 0 } else { FIRST_LOOK });
        let failures = self.file().failures();
        let built = self.meter().lend(FIRST_LOOK, || self.build());
        let built = built.map(|ix| Rc::new(Index { unsure: self.file().failures() != failures, ..ix }));
        self.meter().set_aside(0);
        if built.is_err() {
            // What was held for it is not; what was read meanwhile still is.
            self.meter().release_to(mark + self.cached());
        }
        // A tree that cannot be read now will not be later: it is not walked again each time a page is asked for. (A disk may.)
        if built.is_err() && self.file().failures() != failures {
            return Err(Error::Read);
        }
        *self.index.borrow_mut() = Some(built.clone());
        built
    }

    fn build(&self) -> Result<Index, Error> {
        let (root, me) = self.root_node()?;
        let mut ix = Index::default();
        if !is_tree(&root) {
            ix.lone = true;
            let page = Leaf { node: 0, kid: 0, obj: me, size: self.size_of(&root, &Inherit::default()) };
            return if self.list(&mut ix, page) { Ok(ix) } else { Err(Error::TooLarge) };
        }
        let said = self.count_of(&root);
        let mut seen = BTreeSet::new();
        seen.extend(me);
        if !self.meter().hold(seen.len() * SEEN) {
            return Err(Error::TooLarge);
        }
        ix.nodes.push(Node { parent: 0, kid: 0 });
        let mut whole = true;
        match self.level(root, Inherit::default(), 0) {
            Ok(level) => {
                whole = self.walk(&level, 0, &mut seen, &mut ix);
                self.meter().free(level.held);
            }
            Err(e) => {
                let hard = e == Error::TooLarge;
                ix.lost(e, hard);
            }
        }
        self.meter().free(seen.len() * SEEN);
        // Something about a page was not read: a box, what it inherits. It may be asked for again, with all of a call's work.
        if self.meter().stopped().is_some() {
            ix.lost(Error::TooLarge, true);
        }
        if ix.why.is_some() {
            // Where the walk ended early there is one more at least, whatever the file says.
            ix.tail = said.saturating_sub(ix.leaves.len()).max(!whole as usize);
        }
        if ix.count() == 0 { ix.why.map_or(Ok(Index::default()), Err) } else { Ok(ix) }
    }

    /// The /Count of a node, no more than there are objects in the file.
    fn count_of(&self, d: &Dict) -> usize {
        let n = d.get(b"Count").and_then(|o| self.get(o).as_int()).unwrap_or(0);
        n.clamp(0, MAX_PAGES.min(self.object_count()) as i64) as usize
    }

    /// `false`: there is no room for it, nor for any after it.
    fn list(&self, ix: &mut Index, leaf: Leaf) -> bool {
        let had = ix.leaves.capacity();
        let ok = ix.leaves.len() < MAX_PAGES
            && self.meter().grow(&mut ix.leaves, 1)
            && self.meter().hold((ix.leaves.capacity() - had) * core::mem::size_of::<Leaf>());
        if ok {
            ix.leaves.push(leaf);
        } else {
            ix.lost(Error::TooLarge, true);
        }
        ok
    }

    /// `n` pages that cannot be read, in their place.
    fn lose(&self, ix: &mut Index, n: usize, why: Error, hard: bool, inherit: &Inherit) -> bool {
        let hard = hard || why == Error::TooLarge;
        ix.lost(why, hard);
        let size = self.size_of(&Dict::new(), inherit);
        (0..n).all(|_| self.pay(cost::KEY) && self.list(ix, Leaf { node: LOST, kid: 0, obj: None, size }))
    }

    /// The pages under an open node. `false`: the walk is over, whatever is left of the tree.
    fn walk(&self, level: &Level, depth: usize, seen: &mut BTreeSet<Ref>, ix: &mut Index) -> bool {
        for (k, kid) in level.kids.iter().enumerate() {
            if !self.pay(cost::RESOLVE) {
                ix.lost(Error::TooLarge, true);
                return false;
            }
            let mut again = false;
            if let Some(r) = kid.as_ref() {
                again = !seen.insert(r);
                if !again && !self.meter().hold(SEEN) {
                    seen.remove(&r);
                    ix.lost(Error::TooLarge, true);
                    return false;
                }
            }
            let on = match self.fetch(kid) {
                Ok(Object::Dict(d)) if !is_tree(&d) => {
                    if again {
                        // Shown twice, as the file says; but no one page is then the object's.
                        ix.lost(Error::Loop, true);
                    }
                    let size = self.size_of(&d, &level.inherit);
                    self.list(ix, Leaf { node: level.node, kid: k as u32, obj: kid.as_ref(), size })
                }
                // A node inside itself, or in two places: its pages are listed once.
                Ok(Object::Dict(_)) if again => {
                    ix.lost(Error::Loop, true);
                    true
                }
                Ok(Object::Dict(d)) => {
                    let n = self.count_of(&d);
                    let id = ix.nodes.len() as u32;
                    if ix.nodes.len() >= MAX_PAGES || !self.meter().grow(&mut ix.nodes, 1) || !self.meter().hold(core::mem::size_of::<Node>()) {
                        ix.lost(Error::TooLarge, true);
                        return false;
                    }
                    ix.nodes.push(Node { parent: level.node, kid: k as u32 });
                    if depth + 1 >= MAX_DEPTH || !self.meter().level() {
                        self.lose(ix, n, Error::Depth, true, &level.inherit)
                    } else {
                        match self.level(d, level.inherit.clone(), id) {
                            Ok(below) => {
                                let on = self.walk(&below, depth + 1, seen, ix);
                                self.meter().free(below.held);
                                on
                            }
                            Err(e) => self.lose(ix, n, e, false, &level.inherit),
                        }
                    }
                }
                // A damaged file names a page that did not come with it.
                Ok(Object::Null) if self.damaged() && kid.as_ref().is_some() => self.lose(ix, 1, Error::Missing, false, &level.inherit),
                // What is not a dictionary is no page.
                Ok(_) => true,
                Err(e) => self.lose(ix, 1, e, false, &level.inherit),
            };
            if !on {
                return false;
            }
        }
        true
    }

    /// A /Pages node opened: held until its `held` is freed.
    fn level(&self, node: Dict, mut inherit: Inherit, at: u32) -> Result<Level, Error> {
        if !self.pay(cost::FORM) {
            return Err(Error::TooLarge);
        }
        inherit.take(self, &node, true);
        let kids = match self.fetch(node.get(b"Kids").unwrap_or(&Object::Null))? {
            Object::Array(a) => a,
            _ => Vec::new(),
        };
        let held = kids.iter().map(|k| k.weight().held()).sum::<usize>() + inherit.resources.as_ref().map_or(0, |r| r.weight().held());
        if !self.meter().hold(held) {
            return Err(Error::TooLarge);
        }
        Ok(Level { node: at, kids, inherit, held })
    }

    /// Node `n` opened: the last one asked for is kept.
    fn level_of(&self, ix: &Index, n: u32) -> Result<Rc<Level>, Error> {
        if let Some(l) = self.opened.borrow().as_ref().filter(|l| l.node == n) {
            return Ok(l.clone());
        }
        if let Some(old) = self.opened.borrow_mut().take() {
            self.meter().free(old.held);
        }
        let failures = self.file().failures();
        // From the root down.
        let mut way = Vec::new();
        let mut at = n;
        while at != 0 && way.len() <= MAX_DEPTH {
            let node = ix.nodes.get(at as usize).ok_or(Error::Missing)?;
            way.push((at, node.kid));
            at = node.parent;
        }
        let mut level = self.level(self.root_node()?.0, Inherit::default(), 0)?;
        for &(id, kid) in way.iter().rev() {
            let next = match self.fetch(level.kids.get(kid as usize).ok_or(Error::Missing)?) {
                Ok(Object::Dict(d)) => self.level(d, level.inherit.clone(), id),
                Ok(_) => Err(Error::Missing),
                Err(e) => Err(e),
            };
            self.meter().free(level.held);
            level = next?;
        }
        let level = Rc::new(level);
        if self.file().failures() == failures {
            *self.opened.borrow_mut() = Some(level.clone());
        } else {
            self.meter().free(level.held);
        }
        Ok(level)
    }

    fn size_of(&self, d: &Dict, inherit: &Inherit) -> [f32; 2] {
        let mut inh = inherit.clone();
        inh.take(self, d, false);
        let ([x0, y0, x1, y1], rotate) = (inh.crop_box(), inh.rotation());
        let (w, h) = ((x1 - x0) as f32, (y1 - y0) as f32);
        if rotate == 90 || rotate == 270 { [h, w] } else { [w, h] }
    }
}
