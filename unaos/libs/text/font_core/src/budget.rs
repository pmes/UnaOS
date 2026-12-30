//! FONTSIZE (LEDGER SR10610): the budgets. A font file is written by anybody: its counts and offsets can point many readers
//! at the same few bytes, or at each other, so a depth alone bounds nothing. Every walk a font steers pays for its steps out of
//! a [`Work`], and one that is spent ends the walk: the glyph is drawn as the missing glyph, the lookup is skipped, shaping
//! returns what it has. FreeType and HarfBuzz hold hostile fonts the same way, by counts beside depths.
//!
//! Where the values come from: a format's own limit where it has one; else REAL FONTS. Each budget is at least four times the most any
//! glyph, line or text of the corpus needs (the tree's faces and every face of the build host's font directories, sizes from 6 to
//! 2,000 px, texts to 10,000 characters: docs/dev/evidence/fontsize/sites.txt has the corpus and the shares), and grows with
//! what was asked for, the pixel size or the length of the text, never with what the font says of itself. At its edge one glyph of
//! 100 px takes some 11 ms and a line of text some seconds with the x86_64 kernel's software float (softfloat/timing.txt there);
//! [`crate::trust`] remembers what went over, for as long as its record stands, and a [`FrameBudget`] bounds one frame's new work.

use alloc::vec;
use alloc::vec::Vec;
use core::cell::Cell;

/// Work left, in STEPS: what the constants below charge was measured with this crate built for the x86_64 kernel's own target,
/// where a step took at most 2 ns on the build host (docs/dev/evidence/fontsize/softfloat/timing.txt). Shared by
/// reference between the walks that spend from it. Every unit of work pays BEFORE it is done.
#[derive(Clone, Debug)]
pub(crate) struct Work {
    left: Cell<u64>,
    all: Cell<u64>,
}

impl Work {
    pub fn new(n: u64) -> Self {
        Work { left: Cell::new(n), all: Cell::new(n) }
    }
    /// Pay for `n` steps. `false` when they are not there; from then on every payment fails.
    #[inline]
    pub fn take(&self, n: usize) -> bool {
        let left = self.left.get();
        self.left.set(left.saturating_sub(n as u64));
        n as u64 <= left && left != 0
    }
    /// Pay for `n` things of `each` steps.
    #[inline]
    pub fn take_each(&self, n: usize, each: usize) -> bool {
        self.take(n.saturating_mul(each))
    }
    /// More to do, and more to do it with; one that is spent stays spent.
    pub fn grant(&self, n: u64) {
        if !self.spent() || self.all.get() == 0 {
            self.left.set(self.left.get() + n);
            self.all.set(self.all.get() + n);
        }
    }
    /// Gives back `n` of what was paid.
    fn refill(&self, n: u64) {
        self.left.set(self.left.get().saturating_add(n).min(self.all.get()));
    }
    pub fn spent(&self) -> bool {
        self.left.get() == 0
    }
    pub fn left(&self) -> u64 {
        self.left.get()
    }
    /// (steps paid, steps there were).
    pub fn count(&self) -> (u64, u64) {
        (self.all.get() - self.left.get(), self.all.get())
    }
}

/// What the NEW work of one frame, or of one document, may cost over all its calls: texts shaped, glyphs and advances made. The caller
/// makes one and hands it to [`crate::ui::Engine::begin_frame`] or [`crate::trust::Book::begin_frame`]. When it is spent, what is not
/// in a cache is answered cheaply for this frame and none of it is kept; the caller sees [`FrameBudget::put_off`] and draws again with
/// [`FrameBudget::next`]. The thing at the edge is finished, so every frame gets on by at least one. [`Allowance`] keeps the books for
/// a caller that has a clock. One for each party that draws: a page and the window around it never share one.
#[derive(Clone, Debug)]
pub struct FrameBudget {
    work: Work,
    steps: u64,
    /// How often it may still double; and what it began with, steps and doublings.
    doublings: u32,
    first: (u64, u32),
    put_off: Cell<bool>,
    /// Of a [`FrameBudget::standing`] one: steps given back for each ms, the time of the last, and the steps spent past the end.
    per_ms: u64,
    at: Cell<Option<u64>>,
    owing: Cell<u64>,
}

/// Steps of one frame: an eighth to a quarter of a second with software float.
const FRAME: u64 = 1 << 27;
/// Steps of one layout or one paint of a document on a host with a float unit: half a second to one.
const DOCUMENT: u64 = 1 << 30;
/// A page that needs more than a frame has, and more than the caches keep, would never be done: each frame that put something off is
/// followed by one twice as large, so many times. The largest is 2^31 steps, a document's 2^32; after that it goes on at a slow rate
/// ([`FrameBudget::wait_ms`]). A frame that put nothing off is followed by one of the first size.
const DOUBLINGS: u32 = 4;
const DOCUMENT_DOUBLINGS: u32 = 2;
/// The slow rate: a ms for so many steps of the budget, about an eighth of the time with software float.
const SLOW: u32 = 16;
/// A standing budget, for a caller with no frames: what it holds at the most, half a second with software float, and what it is
/// given back for each ms, a quarter of one.
const STANDING: u64 = 1 << 28;
const STANDING_PER_MS: u64 = 1 << 17;

impl FrameBudget {
    fn of(steps: u64, doublings: u32) -> Self {
        FrameBudget { work: Work::new(steps), steps, doublings, first: (steps, doublings), put_off: Cell::new(false), per_ms: 0, at: Cell::new(None), owing: Cell::new(0) }
    }
    pub fn new(steps: u64) -> Self {
        Self::of(steps, DOUBLINGS)
    }
    pub fn frame() -> Self {
        Self::new(FRAME)
    }
    /// A frame's budget that does not grow: what does not fit is asked for again after a wait of some two seconds, not at once.
    pub fn steady() -> Self {
        Self::of(FRAME, 0)
    }
    pub fn document() -> Self {
        Self::of(DOCUMENT, DOCUMENT_DOUBLINGS)
    }
    /// For [`crate::ui::Engine::set_allowance`]: not one frame's but the engine's own, given back by time.
    pub fn standing() -> Self {
        Self::standing_of(STANDING, STANDING_PER_MS)
    }
    pub fn standing_of(steps: u64, per_ms: u64) -> Self {
        FrameBudget { per_ms, ..Self::of(steps, 0) }
    }
    /// Something was answered cheaply.
    pub fn put_off(&self) -> bool {
        self.put_off.get()
    }
    /// Something was put off, and a larger frame can follow at once.
    pub fn again(&self) -> bool {
        self.put_off() && self.doublings > 0
    }
    /// How long to wait before what was put off is asked for again; `None` when nothing was. At the largest size the wait is some
    /// eight times what the frame may take, so a page that is never done leaves the program most of its time.
    pub fn wait_ms(&self) -> Option<u64> {
        self.put_off().then(|| if self.doublings > 0 { 0 } else { self.steps >> SLOW })
    }
    /// The budget of the frame after this one: twice this when something was put off, while it may double; else the first.
    pub fn next(&self) -> Self {
        let (steps, doublings) = match (self.put_off(), self.doublings) {
            (false, _) => self.first,
            (true, 0) => (self.steps, 0),
            (true, n) => (self.steps << 1, n - 1),
        };
        FrameBudget { first: self.first, ..Self::of(steps, doublings) }
    }
    /// The steps paid.
    pub fn paid(&self) -> u64 {
        self.work.count().0
    }
    pub(crate) fn left(&self) -> bool {
        !self.work.spent()
    }
    pub(crate) fn open(&self) -> bool {
        let open = self.left();
        self.put_off.set(self.put_off.get() || !open);
        open
    }
    pub(crate) fn pay(&self, steps: u64) {
        if self.per_ms > 0 {
            self.owing.set(self.owing.get().saturating_add(steps.saturating_sub(self.work.left())));
        }
        self.work.take(steps as usize);
    }
    /// The time is `now`: a standing budget gets its steps back, what it owes first. `true` when it had none and has some again.
    pub(crate) fn refill(&self, now: u64) -> bool {
        let was = self.left();
        let ms = now.saturating_sub(self.at.get().unwrap_or(now));
        self.at.set(Some(now));
        let n = ms.saturating_mul(self.per_ms);
        let owed = self.owing.get().min(n);
        self.owing.set(self.owing.get() - owed);
        self.work.refill(n - owed);
        !was && self.left()
    }
    /// Something was put off since this was last asked, and there is an eighth of the whole to do it with.
    pub(crate) fn owed(&self) -> bool {
        self.put_off() && self.work.left() >= self.steps / 8 && {
            self.put_off.set(false);
            true
        }
    }
}

/// One party's frames, from one to the next: what the next may cost, and when what was put off is to be asked for again.
#[derive(Clone, Debug)]
pub struct Allowance {
    next: FrameBudget,
    due: Option<u64>,
}

impl Allowance {
    pub fn new(first: FrameBudget) -> Self {
        Allowance { next: first, due: None }
    }
    /// For [`crate::ui::Engine::begin_frame`].
    pub fn frame(&self) -> FrameBudget {
        self.next.clone()
    }
    /// That frame, ended at `now` ms.
    pub fn done(&mut self, frame: &FrameBudget, now: u64) {
        self.next = frame.next();
        if let Some(w) = frame.wait_ms() {
            let at = now.saturating_add(w);
            self.due = Some(self.due.map_or(at, |d| d.min(at)));
        }
    }
    /// Whether to lay out or draw again now, because of what was put off: said one time.
    pub fn owed(&mut self, now: u64) -> bool {
        self.due.is_some_and(|d| now >= d) && self.due.take().is_some()
    }
}

// ---- What things cost, in steps.

/// A glyph of the text passed over, or a 16-bit word read in a list.
pub(crate) const LOOK: usize = 1;
/// A subtable passed over by the range of its coverage.
pub(crate) const PASS: usize = 3;
/// A subtable read into a lookup that is kept, the ends of its coverage with it.
pub(crate) const READ: usize = 32;
/// A subtable tried at a glyph, or a rule or a ligature begun: its coverage and class tables are binary searches.
pub(crate) const TRY: usize = 24;
/// A glyph of the text compared with a rule's.
pub(crate) const SEEK: usize = 16;
/// A list made on the heap.
pub(crate) const LIST: usize = 40;
/// One axis of one variation region, weighed in floats.
pub(crate) const AXIS: usize = 24;
/// One outline point read, placed and handed on.
pub(crate) const POINT: usize = 160;
/// One point moved by one `gvar` tuple, the untouched ones inferred.
pub(crate) const DELTA: usize = 100;
/// One point of a component carried through the matrix of the glyph that names it: once for every level above it.
pub(crate) const PLACE: usize = 60;
/// One component record, its glyph and its matrix.
pub(crate) const COMPONENT: usize = 100;
/// One charstring operator or operand.
pub(crate) const OP: usize = 40;
/// One byte of a CFF DICT.
pub(crate) const DICT: usize = 40;
/// A straight edge or a piece of a curve, wherever it lies; a pixel row it passes; a pixel column it passes.
pub(crate) const EDGE: usize = 200;
pub(crate) const ROW: usize = 100;
pub(crate) const COLUMN: usize = 100;

// ---- One glyph.

/// What one glyph's outline may cost, over all its components at every level.
pub(crate) struct GlyphWork {
    /// Component records: a bound on memory beside the one on time.
    pub components: Work,
    pub steps: Work,
}

impl GlyphWork {
    pub fn new() -> Self {
        GlyphWork { components: Work::new(COMPONENTS), steps: Work::new(OUTLINE) }
    }
    /// For all the reference glyphs of an auto-hinter style.
    pub fn style() -> Self {
        GlyphWork { components: Work::new(16 * COMPONENTS), steps: Work::new(16 * OUTLINE) }
    }
}

/// Component records read for one glyph.
pub(crate) const COMPONENTS: u64 = 1024;
/// Steps of one glyph's outline.
pub(crate) const OUTLINE: u64 = 1_200_000;
/// Steps of one advance or one metric at a variation instance.
pub(crate) const ITEM: u64 = 400_000;
/// Tables of a font, and subtables of its `cmap`, that are looked at: a font has some twenty of the one and ten of the other.
pub(crate) const TABLES: u16 = 256;
/// Segments of one axis's `avar` map; one with more is no map.
pub(crate) const SEGMENTS: usize = 256;
/// Bytes of a CFF DICT.
pub(crate) const DICT_BYTES: usize = 4096;
/// The largest coordinate the auto-hinter takes, in font units: 32 times the 16 bits a coordinate is stored in.
pub(crate) const MAX_UNITS: i64 = 1 << 20;
/// The largest hinted coordinate, in 26.6: 2^22 px.
pub(crate) const MAX_26_6: i64 = 1 << 28;

/// Pixels a glyph's canvas may have, whatever its size: memory, not time. The largest box known of a real glyph reaches it at 2,400 px.
pub(crate) const PIXELS: u64 = 1 << 26;
/// The largest box of a glyph, in square ems of the size asked for, and pixels beside them for the margins of a small one.
pub(crate) const GLYPH_EM2: f32 = 48.0;
pub(crate) const GLYPH_MARGIN: u64 = 4096;
/// How far from its origin a glyph is drawn, in ems of the size asked for: what lies further out is cut off.
pub(crate) const EMS_X: f32 = 32.0;
pub(crate) const EMS_Y: f32 = 16.0;
/// Steps of drawing one glyph: so many, so many more for each px of the size asked for, and for each px of its square.
pub(crate) const RASTER: u64 = 2_000_000;
pub(crate) const RASTER_PER_PX: u64 = 50_000;
pub(crate) const PER_SQUARE_PX: u64 = 96;
/// Steps of drawing one line of text whose glyphs are not in the cache: those of so many glyphs, and so many a character, more for
/// each px of the size and of its square. A character has about what one glyph has, because in a line of CJK every character may be
/// a new glyph, and a dense one (some thirty strokes, 600 points, three variation tuples) needs a fifth of it (tests/sizes_work.rs).
pub(crate) const LINE: u64 = 4;
pub(crate) const LINE_PER_CHAR: u64 = 3_200_000;
pub(crate) const LINE_PER_CHAR_PX: u64 = 20_000;
/// Steps of one pixel cleared, summed up and trimmed.
pub(crate) const PIXEL: u64 = 2;
/// Pixels of a caller's own canvas, and the steps of drawing on it when the caller names none: so many, and so many a pixel.
pub(crate) const CANVAS_PIXELS: u64 = 1 << 26;
pub(crate) const CANVAS: u64 = 1 << 25;
pub(crate) const CANVAS_PER_PIXEL: u64 = 24;

// ---- One shaping call.

/// Shaping steps for one call: a floor, and so many a character of text.
pub(crate) const SHAPE: u64 = 3_000_000;
pub(crate) const SHAPE_PER_CHAR: u64 = 100_000;
/// Glyphs a font may add to the text in one shaping call: a floor, and so many a character.
pub(crate) const GROWTH: u64 = 2048;
pub(crate) const GROWTH_PER_CHAR: u64 = 16;
/// Subtables a shaping call keeps read, beside one for each lookup; past them a lookup is read again when it is named again.
pub(crate) const HELD: usize = 1 << 16;
/// Plans a shaping call keeps, one for each script and direction.
pub(crate) const PLANS: usize = 8;
/// Lookups one run's plan lists, over all features and stages.
pub(crate) const PLAN: u64 = 1 << 14;

/// What one face may cost in one shaping call, over all its runs. Faces of a fallback list have one each.
pub(crate) struct ShapeWork {
    pub steps: Work,
    pub growth: Work,
}

impl ShapeWork {
    pub fn of(text: &str) -> Self {
        let w = ShapeWork { steps: Work::new(SHAPE), growth: Work::new(GROWTH) };
        w.more(text);
        w
    }
    /// Whether the font asked for more than there was.
    pub fn over(&self) -> bool {
        self.steps.spent() || self.growth.spent()
    }
    /// `text` is to be shaped too.
    pub fn more(&self, text: &str) {
        let n = text.chars().count() as u64;
        self.steps.grant(SHAPE_PER_CHAR * n);
        self.growth.grant(GROWTH_PER_CHAR * n);
    }
}

/// Steps of one question to a layout table (a feature's lookups, a script's lookups) asked outside shaping.
pub(crate) const LAYOUT: u64 = 1 << 22;
/// Steps the auto-hinter spends on assigning a face's glyphs to styles.
pub(crate) const STYLES: u64 = 1 << 24;
/// Steps the auto-hinter spends on one style's features (its outlines are on [`GlyphWork::style`]).
pub(crate) const STYLE: u64 = 1 << 23;
/// Glyphs one blue character may become under a style's feature.
pub(crate) const CLUSTER: usize = 64;

/// Substitutions the auto-hinter follows from accented letters in one script (the corpus's faces have under 2^15).
pub(crate) const SUBSTITUTES: usize = 1 << 17;

/// Bytes of name strings decoded from one `name` table: its string storage is addressed by 16 bits, and this is 16 times that.
pub(crate) const NAME_BYTES: u64 = 1 << 20;

/// A set of 16-bit ids (glyphs, lookups, features).
pub(crate) struct Ids {
    few: Vec<u16>,
    bits: Vec<u64>,
}

impl Ids {
    pub fn new() -> Self {
        Ids { few: Vec::new(), bits: Vec::new() }
    }
    /// `true` when `id` was not in the set.
    pub fn insert(&mut self, id: u16) -> bool {
        if self.bits.is_empty() {
            if self.few.contains(&id) {
                return false;
            }
            self.few.push(id);
            if self.few.len() > 32 {
                self.bits = vec![0; 1024];
                for &g in &self.few {
                    self.bits[g as usize / 64] |= 1 << (g % 64);
                }
            }
            return true;
        }
        let (w, b) = (&mut self.bits[id as usize / 64], 1u64 << (id % 64));
        let new = *w & b == 0;
        *w |= b;
        new
    }
    pub fn contains(&self, id: u16) -> bool {
        match self.bits.get(id as usize / 64) {
            Some(w) => w >> (id % 64) & 1 != 0,
            None => self.few.contains(&id),
        }
    }
    pub fn len(&self) -> usize {
        if self.bits.is_empty() { self.few.len() } else { self.bits.iter().map(|w| w.count_ones() as usize).sum() }
    }
    pub fn iter(&self) -> impl Iterator<Item = u16> + '_ {
        let bits = self.bits.iter().enumerate().flat_map(|(i, &w)| (0..64).filter(move |b| w >> b & 1 != 0).map(move |b| (64 * i + b) as u16));
        self.few.iter().copied().filter(|_| self.bits.is_empty()).chain(bits)
    }
    /// The ids, ascending.
    pub fn sorted(mut self) -> Vec<u16> {
        if self.bits.is_empty() {
            self.few.sort_unstable();
            return self.few;
        }
        (0..=u16::MAX).filter(|&g| self.bits[g as usize / 64] >> (g % 64) & 1 != 0).collect()
    }
}
