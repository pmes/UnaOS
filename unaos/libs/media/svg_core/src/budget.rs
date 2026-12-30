// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10650): what one parse or one render may cost, whatever the file says. A caller names a
//! [`Budget`]; a [`Meter`] counts against it. A picture that runs past its budget stops cleanly: what was drawn stays.
//!
//! * **work**: units of about a nanosecond of one core of the bench host in a release build. Elements, path segments,
//!   dashes, edges by the rows they cross, and pixels by what is done to them are all charged BEFORE they are done.
//!   Work that runs out stays out: nothing more is drawn.
//! * **mem**: bytes held at once: the document, layers, masks, outlines. What does not fit is not drawn, and the
//!   buffers whose size the file decides are allocated fallibly, so a full heap is the same answer.
//! * **stack**: bytes the recursion may go down from where the call began. Every self-calling walk asks first.

use crate::raster::{Mask, Pixmap};
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::Cell;
use core::ops::{Deref, DerefMut};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub work: u64,
    pub mem: usize,
    pub stack: usize,
}

impl Budget {
    /// One picture on the metal: under 100 ms of the bench host for the parse and the render, each; the kernel's memory
    /// figure (128 MiB, 16 MiB on aarch64); half of its 64 KiB stack.
    pub const PICTURE: Budget = Budget { work: 75_000_000, mem: if cfg!(target_arch = "aarch64") { 16 << 20 } else { 128 << 20 }, stack: 32 << 10 };
    /// One picture in a hosted program, which draws on a thread of its own with a megabyte or more of stack.
    pub const HOSTED: Budget = Budget { work: 900_000_000, mem: 512 << 20, stack: 256 << 10 };
    /// What [`crate::Svg::parse`], [`crate::Svg::render`] and every call without a budget use: [`Budget::PICTURE`] where
    /// there is no operating system underneath (the kernel, and the ring-3 programs), [`Budget::HOSTED`] elsewhere.
    pub const DEFAULT: Budget = if cfg!(target_os = "none") { Budget::PICTURE } else { Budget::HOSTED };
    /// XML that is not a picture ([`crate::xml::Document::parse`]: 3MF models, XMP): held by its node count and memory.
    pub const XML: Budget = Budget { work: 1 << 34, mem: if cfg!(target_os = "none") { Budget::PICTURE.mem } else { 1 << 30 }, stack: 32 << 10 };
}

/// Unoptimised frames are many times larger than the ones that ship; the stack figure is for the latter.
const STACK_SCALE: usize = if cfg!(debug_assertions) { 12 } else { 1 };

/// Why something was left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Work,
    Memory,
    Stack,
}

#[derive(Debug)]
pub struct Meter {
    pub budget: Budget,
    left: Cell<u64>,
    live: Cell<usize>,
    peak: Cell<usize>,
    base: Cell<usize>,
    deep: Cell<usize>,
    stop: Cell<Option<Stop>>,
}

/// Roughly where the stack is now. A number only: nothing is read through it.
#[inline(never)]
fn stack_here() -> usize {
    let mark = 0u8;
    core::hint::black_box(&mark) as *const u8 as usize
}

impl Meter {
    /// A fresh count; the stack is measured from this call.
    pub fn new(budget: Budget) -> Rc<Meter> {
        Rc::new(Meter::owned(budget))
    }

    /// [`Meter::new`] for an owner that lends it out by reference (it may move to another thread).
    pub fn owned(budget: Budget) -> Meter {
        Meter { budget, left: Cell::new(budget.work), live: Cell::new(0), peak: Cell::new(0), base: Cell::new(stack_here()), deep: Cell::new(0), stop: Cell::new(None) }
    }

    /// A new piece of work: the whole of the work again, the stack measured from here, nothing refused yet. What is held stays held.
    pub fn renew(&self) {
        self.left.set(self.budget.work);
        self.base.set(stack_here());
        self.stop.set(None);
    }

    /// Units not used yet.
    pub fn left(&self) -> u64 {
        self.left.get()
    }

    /// Charge `n` units before doing them; `false`: do not.
    #[inline]
    pub fn spend(&self, n: u64) -> bool {
        match self.left.get().checked_sub(n) {
            Some(l) => {
                self.left.set(l);
                true
            }
            None => {
                self.left.set(0);
                self.note(Stop::Work);
                false
            }
        }
    }

    /// Charge `n` things of `each` units.
    #[inline]
    pub fn spend_n(&self, n: usize, each: u64) -> bool {
        self.spend((n as u64).saturating_mul(each))
    }

    /// The work has run out.
    #[inline]
    pub fn spent(&self) -> bool {
        self.left.get() == 0
    }

    fn note(&self, s: Stop) {
        if self.stop.get().is_none() {
            self.stop.set(Some(s));
        }
    }

    /// The first thing that was refused; `None`: everything asked for was done.
    pub fn stopped(&self) -> Option<Stop> {
        self.stop.get()
    }

    /// Units used so far, the most bytes held at once, and the deepest level's bytes of stack.
    pub fn used(&self) -> (u64, usize, usize) {
        (self.budget.work - self.left.get(), self.peak.get(), self.deep.get())
    }

    /// There is stack for one more level of a self-calling walk.
    #[inline]
    pub fn level(&self) -> bool {
        // `abs_diff`: a caller may stand a little above the frame the meter was made in.
        let deep = self.base.get().abs_diff(stack_here());
        let ok = deep <= self.budget.stack.saturating_mul(STACK_SCALE);
        if ok {
            self.deep.set(self.deep.get().max(deep));
        } else {
            self.note(Stop::Stack);
        }
        ok
    }

    /// `n` more bytes would fit now (a short-lived buffer; nothing is recorded but the peak).
    pub fn room(&self, n: usize) -> bool {
        match self.live.get().checked_add(n).filter(|&v| v <= self.budget.mem) {
            Some(v) => {
                self.peak.set(self.peak.get().max(v));
                true
            }
            None => {
                self.note(Stop::Memory);
                false
            }
        }
    }

    /// Count `n` bytes as held for as long as the meter lives.
    pub fn hold(&self, n: usize) -> bool {
        let ok = self.room(n);
        if ok {
            self.live.set(self.live.get() + n);
        }
        ok
    }

    /// `n` bytes counted by [`Meter::hold`] have been given back.
    pub fn free(&self, n: usize) {
        self.live.set(self.live.get().saturating_sub(n));
    }

    pub fn held(&self) -> usize {
        self.live.get()
    }

    /// Forget what was held since [`Meter::held`] gave `mark` (a nested document that has been dropped).
    pub fn release_to(&self, mark: usize) {
        self.live.set(self.live.get().min(mark));
    }

    /// The bytes that would still fit.
    pub fn spare(&self) -> usize {
        self.budget.mem.saturating_sub(self.live.get())
    }

    /// Room for `n` more items in a buffer whose length the file decides: within the budget, and really allocated.
    #[inline]
    pub fn grow<T>(&self, v: &mut Vec<T>, n: usize) -> bool {
        self.grow_beside(v, n, 0)
    }

    /// [`Meter::grow`] while the caller has `beside` bytes that no lease counts.
    #[inline]
    pub fn grow_beside<T>(&self, v: &mut Vec<T>, n: usize, beside: usize) -> bool {
        if v.capacity() - v.len() >= n {
            return true;
        }
        // Growth doubles, and the old buffer lives while the new one is filled.
        let Some(want) = v.len().checked_add(n).and_then(|c| c.max(v.len() * 2).checked_mul(core::mem::size_of::<T>())) else { return false };
        let ok = self.room(want.saturating_add(v.capacity() * core::mem::size_of::<T>()).saturating_add(beside)) && v.try_reserve(n).is_ok();
        if !ok {
            self.note(Stop::Memory);
        }
        ok
    }

    /// `v`, counted as `n` bytes until it is dropped.
    pub fn keep<T>(self: &Rc<Self>, v: T, n: usize) -> Option<Kept<T>> {
        self.hold(n).then(|| Kept { v, lease: Lease { m: self.clone(), n } })
    }

    /// A transparent layer, charged and held.
    pub fn layer(self: &Rc<Self>, w: usize, h: usize) -> Option<Kept<Pixmap>> {
        // Memory first: one raster of an absurd size is refused by itself, and the rest of the picture is still drawn.
        let n = w.saturating_mul(h);
        let bytes = n.saturating_mul(4);
        if !self.room(bytes) || !self.spend_n(n, cost::LAYER) {
            return None;
        }
        let p = self.got(Pixmap::try_new(w, h))?;
        self.keep(p, bytes)
    }

    /// An empty mask, charged and held.
    pub fn mask(self: &Rc<Self>, w: usize, h: usize) -> Option<Kept<Mask>> {
        let n = w.saturating_mul(h);
        if !self.room(n) || !self.spend_n(n, cost::MASK) {
            return None;
        }
        let p = self.got(Mask::try_new(w, h, 0))?;
        self.keep(p, n)
    }

    /// Note an allocation the heap refused.
    pub fn got<T>(&self, v: Option<T>) -> Option<T> {
        if v.is_none() {
            self.note(Stop::Memory);
        }
        v
    }
}

#[derive(Debug)]
struct Lease {
    m: Rc<Meter>,
    n: usize,
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.m.live.set(self.m.live.get().saturating_sub(self.n));
    }
}

/// A value whose bytes a [`Meter`] counts while it lives.
#[derive(Debug)]
pub struct Kept<T> {
    v: T,
    lease: Lease,
}

impl<T> Kept<T> {
    /// The value alone; its bytes are no longer counted.
    pub fn take(self) -> T {
        let Kept { v, lease } = self;
        drop(lease);
        v
    }
    /// The same bytes under another value.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Kept<U> {
        let Kept { v, lease } = self;
        Kept { v: f(v), lease }
    }
}

impl<T> Deref for Kept<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.v
    }
}

impl<T> DerefMut for Kept<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.v
    }
}

/// `n` zero bytes, or `None` when the heap has not got them.
pub fn zeroed(n: usize) -> Option<Vec<u8>> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).ok()?;
    v.resize(n, 0);
    Some(v)
}

/// What each thing costs, in work units (measured by `examples/svgcost.rs`).
pub mod cost {
    /// Entering an element, computing its style, looking its attributes up.
    pub const ELEMENT: u64 = 1500;
    /// One byte of an attribute or property read again.
    pub const TEXT: u64 = 8;
    /// Clearing a layer pixel.
    pub const LAYER: u64 = 1;
    /// Compositing one onto another layer.
    pub const COMPOSITE: u64 = 2;
    /// Clearing a mask pixel, and later multiplying it in.
    pub const MASK: u64 = 2;
    /// One flattened point.
    pub const POINT: u64 = 16;
    /// One stroke outline point.
    pub const OUTLINE: u64 = 80;
    /// A subpath: its point lists, made and let go.
    pub const SUBPATH: u64 = 400;
    /// One dash.
    pub const DASH: u64 = 150;
    /// An edge, plus this for each row it crosses, plus one for each column.
    pub const EDGE: u64 = 12;
    pub const EDGE_ROW: u64 = 6;
    pub const EDGE_COL: u64 = 5;
    /// A pixel of a coverage region.
    pub const COVER: u64 = 4;
    /// A pixel painted by each kind of shader.
    pub const SOLID: u64 = 5;
    pub const GRADIENT: u64 = 40;
    pub const IMAGE: u64 = 60;
    /// A pixel taken through a transfer function of the colour spaces.
    pub const GAMMA: u64 = 120;
    /// A character laid out: its face, its shaping, its outline.
    pub const GLYPH: u64 = 1200;
    /// Filters: a pixel through an arithmetic primitive, a sample of a blurred line (four channels, three boxes), an octave
    /// of noise in one channel, an entry of a convolution kernel, a lit pixel.
    pub const FE: u64 = 25;
    pub const BLUR: u64 = 25;
    pub const NOISE: u64 = 35;
    pub const KERNEL: u64 = 10;
    pub const LIGHT: u64 = 200;
}
