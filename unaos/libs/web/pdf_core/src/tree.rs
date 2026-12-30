// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10655): the page tree (ISO 32000-1 §7.7.3), read once into an index of some thirty bytes a page. A
//! [`Page`] is made from the file when it is asked for ([`Document::page`]), so how many there are costs next to nothing, and
//! none is left out without a word: a tree the budget cannot walk is [`Error::TooLarge`], whole.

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

/// Where the pages are.
#[derive(Debug, Default)]
pub(crate) struct Index {
    nodes: Vec<Node>,
    leaves: Vec<Leaf>,
    /// /Pages is itself a page.
    lone: bool,
}

/// One node's /Kids and what they inherit: kept while pages under it are asked for.
pub(crate) struct Level {
    node: u32,
    kids: Vec<Object>,
    inherit: Inherit,
    held: usize,
}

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
    /// How many pages there are.
    pub fn page_count(&self) -> Result<usize, Error> {
        Ok(self.index()?.leaves.len())
    }

    /// Each page's size in points as it is drawn: /CropBox, /Rotate applied.
    pub fn page_sizes(&self) -> Result<Vec<(f32, f32)>, Error> {
        let ix = self.index()?;
        let mut v = self.meter().list(ix.leaves.len()).ok_or(Error::TooLarge)?;
        v.extend(ix.leaves.iter().map(|l| (l.size[0], l.size[1])));
        Ok(v)
    }

    /// Each page object's reference, in page order: what a destination is resolved against.
    pub fn page_refs(&self) -> Result<Vec<Option<Ref>>, Error> {
        let ix = self.index()?;
        let mut v = self.meter().list(ix.leaves.len()).ok_or(Error::TooLarge)?;
        v.extend(ix.leaves.iter().map(|l| l.obj));
        Ok(v)
    }

    /// Page `i`, read now. Its `contents` are left in the file: [`Document::contents_of`] and the renderer read them.
    pub fn page(&self, i: usize) -> Result<Page, Error> {
        let _turn = self.turn();
        let ix = self.index()?;
        let leaf = *ix.leaves.get(i).ok_or(Error::Missing)?;
        let (d, inherit) = self.leaf(&ix, &leaf)?;
        self.page_of(d, leaf.obj, inherit, None)
    }

    /// Every page in order, for a caller with room for them all; else [`Error::TooLarge`], never some of them.
    pub fn pages(&self) -> Result<Vec<Page>, Error> {
        let _turn = self.turn();
        let ix = self.index()?;
        let mut contents = self.budget().read.mem / 8;
        let mut out = Vec::new();
        out.try_reserve_exact(ix.leaves.len()).map_err(|_| Error::TooLarge)?;
        for leaf in &ix.leaves {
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
        match self.get(level.kids.get(leaf.kid as usize).ok_or(Error::Missing)?) {
            Object::Dict(d) => Ok((d, level.inherit.clone())),
            // It was a dictionary when the tree was read: there is no room for it now.
            _ => Err(Error::TooLarge),
        }
    }

    fn root_node(&self) -> Result<(Dict, Option<Ref>), Error> {
        let cat = self.catalog().ok_or(Error::Missing)?;
        let root = cat.get(b"Pages").ok_or(Error::Missing)?;
        match self.get(root) {
            Object::Dict(d) => Ok((d, root.as_ref())),
            _ if self.meter().spent() => Err(Error::TooLarge),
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
        let built = self.build().map(Rc::new);
        if built.is_err() {
            // What was held for it is not; what was read meanwhile still is.
            self.meter().release_to(mark + self.cached());
        }
        // A tree that cannot be read now will not be later: it is not walked again each time a page is asked for.
        *self.index.borrow_mut() = Some(built.clone());
        built
    }

    fn build(&self) -> Result<Index, Error> {
        let (root, me) = self.root_node()?;
        let mut ix = Index::default();
        if !is_tree(&root) {
            ix.lone = true;
            self.list(&mut ix, Leaf { node: 0, kid: 0, obj: me, size: self.size_of(&root, &Inherit::default()) })?;
        } else {
            let mut seen = BTreeSet::new();
            seen.extend(me);
            if !self.meter().hold(seen.len() * SEEN) {
                return Err(Error::TooLarge);
            }
            ix.nodes.push(Node { parent: 0, kid: 0 });
            let level = self.level(root, Inherit::default(), 0)?;
            self.walk(&level, 0, &mut seen, &mut ix)?;
            self.meter().free(level.held + seen.len() * SEEN);
        }
        // A page read while something ran out may have looked like none.
        if self.meter().stopped().is_some() {
            return Err(Error::TooLarge);
        }
        Ok(ix)
    }

    fn list(&self, ix: &mut Index, leaf: Leaf) -> Result<(), Error> {
        let had = ix.leaves.capacity();
        if ix.leaves.len() >= MAX_PAGES || !self.meter().grow(&mut ix.leaves, 1) {
            return Err(Error::TooLarge);
        }
        if !self.meter().hold((ix.leaves.capacity() - had) * core::mem::size_of::<Leaf>()) {
            return Err(Error::TooLarge);
        }
        ix.leaves.push(leaf);
        Ok(())
    }

    fn walk(&self, level: &Level, depth: usize, seen: &mut BTreeSet<Ref>, ix: &mut Index) -> Result<(), Error> {
        if depth >= MAX_DEPTH || !self.meter().level() {
            return Err(Error::Depth);
        }
        for (k, kid) in level.kids.iter().enumerate() {
            if let Some(r) = kid.as_ref() {
                if !seen.insert(r) {
                    return Err(Error::Loop);
                }
                if !self.meter().hold(SEEN) {
                    return Err(Error::TooLarge);
                }
            }
            if !self.pay(cost::RESOLVE) {
                return Err(Error::TooLarge);
            }
            let Object::Dict(d) = self.get(kid) else { continue };
            if !is_tree(&d) {
                let size = self.size_of(&d, &level.inherit);
                self.list(ix, Leaf { node: level.node, kid: k as u32, obj: kid.as_ref(), size })?;
                continue;
            }
            if ix.nodes.len() >= MAX_PAGES || !self.meter().grow(&mut ix.nodes, 1) || !self.meter().hold(core::mem::size_of::<Node>()) {
                return Err(Error::TooLarge);
            }
            ix.nodes.push(Node { parent: level.node, kid: k as u32 });
            let below = self.level(d, level.inherit.clone(), ix.nodes.len() as u32 - 1)?;
            self.walk(&below, depth + 1, seen, ix)?;
            self.meter().free(below.held);
        }
        Ok(())
    }

    /// A /Pages node opened: held until its `held` is freed.
    fn level(&self, node: Dict, mut inherit: Inherit, at: u32) -> Result<Level, Error> {
        if !self.pay(cost::FORM) {
            return Err(Error::TooLarge);
        }
        inherit.take(self, &node, true);
        let kids = match self.get(node.get(b"Kids").unwrap_or(&Object::Null)) {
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
            let next = match self.get(level.kids.get(kid as usize).ok_or(Error::Missing)?) {
                Object::Dict(d) => self.level(d, level.inherit.clone(), id),
                _ => Err(Error::TooLarge),
            };
            self.meter().free(level.held);
            level = next?;
        }
        let level = Rc::new(level);
        *self.opened.borrow_mut() = Some(level.clone());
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
