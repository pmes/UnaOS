// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10650): what one parse or one render may cost, whatever the file says. A caller names a
//! [`Budget`]; a [`Meter`] counts against it. A picture that runs past its budget stops cleanly: what was drawn stays.
//!
//! * **pixels**: of one canvas, layer or mask. More is refused by itself, and the rest of the picture is still drawn.
//! * **mem**: bytes held at once: the document, layers, masks, outlines, and the file where the caller holds it on the same
//!   count. What does not fit is not drawn, and the buffers whose size the file decides are allocated fallibly, so a full
//!   heap is the same answer. Where the heap is shared the budget carries it ([`Live`]), and it is asked again each time.
//! * **work**: a count of basic operations, one being about a nanosecond of one core of the bench host in a release build.
//!   Elements, path segments, dashes, edges by the rows they cross, and pixels by what is done to them are all charged
//!   BEFORE they are done. Work that runs out stays out: nothing more is drawn.
//! * **stack**: bytes the recursion may go down from where the call began. Every self-calling walk asks first.
//!
//! There is no default: the caller states its room, [`Budget::of_live`] from the heap it has, or [`Budget::for_host`].

use crate::raster::{Mask, Pixmap};
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;
use core::ops::{Deref, DerefMut};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub pixels: u64,
    pub mem: usize,
    pub work: u64,
    pub stack: usize,
    /// The heap itself, asked again at each allocation of a page or more.
    pub live: Option<Live>,
}

/// A heap others take from too: `free` says what it has now, and `keep` bytes stay free whatever the budget says.
#[derive(Clone, Copy, Debug)]
pub struct Live {
    pub free: fn() -> usize,
    pub keep: usize,
}

impl PartialEq for Live {
    fn eq(&self, o: &Live) -> bool {
        self.keep == o.keep && self.free as usize == o.free as usize
    }
}
impl Eq for Live {}

/// What a kernel keeps free and the most one picture takes: a heap of 256 MiB, or (aarch64) of 48.
const KEEP: usize = if cfg!(target_arch = "aarch64") { 16 << 20 } else { 64 << 20 };
const CAP: usize = if cfg!(target_arch = "aarch64") { 16 << 20 } else { 128 << 20 };

impl Budget {
    /// The work of one picture on the metal, its parse and its drawing together: under 100 ms of the bench host.
    pub const PICTURE_WORK: u64 = 80_000_000;
    /// Half of the 64 KiB stack the kernel's own pass and its picture worker have.
    pub const PICTURE_STACK: usize = 32 << 10;

    /// `mem` bytes, all of which may be pixels, and `work` operations.
    pub const fn of_bytes(mem: usize, work: u64) -> Budget {
        Budget { pixels: mem as u64 / 4, mem, work, stack: Self::PICTURE_STACK, live: None }
    }

    /// One picture out of a kernel's heap that has `free` bytes free: half, or what is over 64 MiB, or 128 MiB, the least
    /// of them; on aarch64 half, over 16, or 16.
    pub const fn of_heap(free: usize) -> Budget {
        let (half, over) = (free / 2, free.saturating_sub(KEEP));
        let n = if half < over { half } else { over };
        Self::of_bytes(if n > CAP { CAP } else { n }, Self::PICTURE_WORK)
    }

    /// [`Budget::of_heap`] of what `free` answers now, and asked again at each allocation.
    pub fn of_live(free: fn() -> usize) -> Budget {
        Budget { live: Some(Live { free, keep: KEEP }), ..Self::of_heap(free()) }
    }

    /// One picture in a hosted program, which draws on a thread of its own with a megabyte or more of stack.
    pub const fn for_host() -> Budget {
        Budget { pixels: 1 << 28, mem: 512 << 20, work: 900_000_000, stack: 256 << 10, live: None }
    }

    /// XML that is not a picture (3MF models, XMP), read by a hosted program: held by its node count and its memory.
    pub const fn xml_for_host() -> Budget {
        Budget { pixels: 0, mem: 1 << 30, work: 1 << 34, stack: 32 << 10, live: None }
    }

    /// NOT a figure to use. What `Svg::parse`, `Svg::render_rgba`, `Renderer::new`, `apply_css_filter` and
    /// `xml::Document::parse` still fall back on for the callers in crates other branches hold (pixel_core, layout_core,
    /// mesh_core): QUEUE row SVGCALLERBUDGET. `tests/doors.rs` fails on any caller beyond those.
    pub(crate) const fn unstated() -> Budget {
        if cfg!(target_os = "none") { Self::of_bytes(CAP, Self::PICTURE_WORK) } else { Self::for_host() }
    }
}

/// Unoptimised frames are many times larger than the ones that ship; the stack figure is for the latter.
const STACK_SCALE: usize = if cfg!(debug_assertions) { 12 } else { 1 };

/// Why something was left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Pixels,
    Work,
    Memory,
    Stack,
}

#[derive(Debug)]
pub struct Meter {
    pub budget: Budget,
    left: Cell<u64>,
    /// What `left` was at the last [`Meter::renew`].
    began: Cell<u64>,
    /// Work for one kind of thing only ([`Meter::set_aside`]): not in `left`.
    aside: Cell<u64>,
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
        Meter { budget, left: Cell::new(budget.work), began: Cell::new(budget.work), aside: Cell::new(0), live: Cell::new(0), peak: Cell::new(0), base: Cell::new(stack_here()), deep: Cell::new(0), stop: Cell::new(None) }
    }

    /// A new piece of work: the whole of the work again, the stack measured from here, nothing refused yet. What is held stays held.
    pub fn renew(&self) {
        self.renew_with(self.budget.work);
    }

    /// [`Meter::renew`] with `work` of it at most: a share of what a caller has left for more than this.
    pub fn renew_with(&self, work: u64) {
        let n = work.min(self.budget.work);
        self.left.set(n);
        self.began.set(n);
        self.base.set(stack_here());
        self.stop.set(None);
    }

    /// `n` units beside the budget's, for what [`Meter::lend`] is asked for and nothing else.
    pub fn set_aside(&self, n: u64) {
        self.aside.set(n);
    }

    /// `f` with up to `n` of the units set aside, which it uses first. What it does not use goes back.
    pub fn lend<T>(&self, n: u64, f: impl FnOnce() -> T) -> T {
        let lent = n.min(self.aside.get());
        let move_ = |to: u64, from: u64| {
            self.left.set((self.left.get() + to).saturating_sub(from));
            self.began.set((self.began.get() + to).saturating_sub(from));
            self.aside.set((self.aside.get() + from).saturating_sub(to));
        };
        move_(lent, 0);
        let before = self.left.get();
        let out = f();
        move_(0, lent.saturating_sub(before.saturating_sub(self.left.get())).min(self.left.get()));
        out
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

    /// `f` with at most `work` of what is left. The rest is there after it, however it ended.
    pub fn within<T>(&self, work: u64, f: impl FnOnce() -> T) -> T {
        let rest = self.left.get().saturating_sub(work);
        let before = self.stop.get();
        self.left.set(self.left.get() - rest);
        let out = f();
        if rest > 0 && self.stop.get() == Some(Stop::Work) {
            self.stop.set(before);
        }
        self.left.set(self.left.get() + rest);
        out
    }

    /// The work has run out.
    #[inline]
    pub fn spent(&self) -> bool {
        self.left.get() == 0
    }

    /// Something was left out for want of `s`.
    pub fn note(&self, s: Stop) {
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
        (self.began.get() - self.left.get(), self.peak.get(), self.deep.get())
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

    /// `w x h` pixels are within what one canvas may be.
    pub fn pixels(&self, w: usize, h: usize) -> bool {
        let ok = (w as u64).saturating_mul(h as u64) <= self.budget.pixels;
        if !ok {
            self.note(Stop::Pixels);
        }
        ok
    }

    /// The shared heap has `n` bytes over what it keeps. (Under a page is not worth its lock: that is what it keeps some for.)
    fn heap_has(&self, n: usize) -> bool {
        self.budget.live.is_none_or(|l| n < 4096 || (l.free)() >= n.saturating_add(l.keep))
    }

    /// `n` more bytes would fit now. Asking is not wanting them: nothing is noted. The heap is not asked for less than a page.
    pub fn has(&self, n: usize) -> bool {
        self.live.get().checked_add(n).is_some_and(|v| v <= self.budget.mem) && self.heap_has(n)
    }

    /// `n` more bytes would fit now (a short-lived buffer; nothing is recorded but the peak).
    pub fn room(&self, n: usize) -> bool {
        match self.live.get().checked_add(n).filter(|&v| v <= self.budget.mem && self.heap_has(n)) {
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

    /// Count `n` bytes that have been taken from the heap already.
    fn count(&self, n: usize) -> bool {
        match self.live.get().checked_add(n).filter(|&v| v <= self.budget.mem) {
            Some(v) => {
                self.live.set(v);
                self.peak.set(self.peak.get().max(v));
                true
            }
            None => {
                self.note(Stop::Memory);
                false
            }
        }
    }

    /// Count `n` bytes about to be taken as held for as long as the meter lives.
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
        let n = self.budget.mem.saturating_sub(self.live.get());
        self.budget.live.map_or(n, |l| n.min((l.free)().saturating_sub(l.keep)))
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

    /// An empty string with room for `n` bytes, not held.
    pub fn string(&self, n: usize) -> Option<String> {
        if !self.room(n) {
            return None;
        }
        let mut s = String::new();
        self.got(s.try_reserve_exact(n).ok())?;
        Some(s)
    }

    /// A copy of `t`, held.
    pub fn text(&self, t: &str) -> Option<String> {
        let mut s = self.string(t.len())?;
        s.push_str(t);
        self.count(t.len()).then_some(s)
    }

    /// `t` at the end of `s` (doubling, the old bytes beside the new while they are copied); not held.
    pub fn append(&self, s: &mut String, t: &str) -> bool {
        let more = s.capacity() - s.len() < t.len();
        if more && (!self.room((s.len() + t.len()).max(s.len() * 2).saturating_add(s.len())) || self.got(s.try_reserve(t.len()).ok()).is_none()) {
            return false;
        }
        s.push_str(t);
        true
    }

    /// An empty list with room for exactly `n`, not held.
    pub fn list<T>(&self, n: usize) -> Option<Vec<T>> {
        if !self.room(n.saturating_mul(core::mem::size_of::<T>())) {
            return None;
        }
        let mut v = Vec::new();
        self.got(v.try_reserve_exact(n).ok())?;
        Some(v)
    }

    /// `v`, made already, counted as `n` bytes until it is dropped.
    pub fn keep<T>(self: &Rc<Self>, v: T, n: usize) -> Option<Kept<T>> {
        self.count(n).then(|| Kept { v, lease: Lease { m: self.clone(), n } })
    }

    /// A transparent layer, charged and held.
    pub fn layer(self: &Rc<Self>, w: usize, h: usize) -> Option<Kept<Pixmap>> {
        // Memory first: one raster of an absurd size is refused by itself, and the rest of the picture is still drawn.
        let n = w.saturating_mul(h);
        let bytes = n.saturating_mul(4);
        if !self.pixels(w, h) || !self.room(bytes) || !self.spend_n(n, cost::LAYER) {
            return None;
        }
        let p = self.got(Pixmap::try_new(w, h))?;
        self.keep(p, bytes)
    }

    /// An empty mask, charged and held.
    pub fn mask(self: &Rc<Self>, w: usize, h: usize) -> Option<Kept<Mask>> {
        let n = w.saturating_mul(h);
        if !self.pixels(w, h) || !self.room(n) || !self.spend_n(n, cost::MASK) {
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
    /// A child of an element looked at, whatever comes of it.
    pub const CHILD: u64 = 12;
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
    /// A table of 256 entries, a power each; the noise's lattice is two.
    pub const TABLE: u64 = 15_000;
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
