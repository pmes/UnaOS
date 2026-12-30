//! OpenType Layout lookup application over a glyph buffer (OpenType 1.9 GSUB/GPOS chapters): GSUB lookup types
//! 1 single, 2 multiple, 3 alternate, 4 ligature (with ligature-component tracking for marks), 5 contextual,
//! 6 chained contextual, 7 extension, 8 reverse chained single; GPOS 1 single, 2 pair, 3 cursive, 4 mark-to-base,
//! 5 mark-to-ligature, 6 mark-to-mark, 7 contextual, 8 chained contextual, 9 extension. Lookup flags (ignore
//! base/ligature/mark, mark attachment type, mark filtering sets), per-glyph feature masks, ZWJ/ZWNJ handling and
//! the attachment-offset propagation follow the semantics shaping engines (and so Chromium) implement: a glyph a
//! lookup does not "see" is skipped while matching, default-ignorable characters are skippable, contextual
//! back/lookahead ignores masks, nested lookups re-index the match positions when they change the buffer length.

use crate::layout::{
    class_of, coverage_index, sub, value_size, Gdef, LayoutTable, Lookup, Value,
    LOOKUP_IGNORE_MARKS, LOOKUP_MARK_ATTACHMENT_TYPE, LOOKUP_RIGHT_TO_LEFT, LOOKUP_USE_MARK_FILTERING_SET,
};
use crate::budget::{ShapeWork, Work, HELD, LIST, LOOK, PASS, READ, SEEK, TRY};
use crate::reader::{i16_at, u16_at};
use crate::Font;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

pub const GP_BASE: u16 = 0x02;
pub const GP_LIGATURE: u16 = 0x04;
pub const GP_MARK: u16 = 0x08;
const GP_IGNORE_FLAGS: u16 = 0x0E;

pub const ST_SUBSTITUTED: u8 = 1;
pub const ST_LIGATED: u8 = 2;
pub const ST_MULTIPLIED: u8 = 4;

pub const IGN_NONE: u8 = 0;
pub const IGN_ZWNJ: u8 = 1;
pub const IGN_ZWJ: u8 = 2;
pub const IGN_OTHER: u8 = 3;
/// Default ignorables shaping must not skip during GSUB (CGJ, Mongolian FVS, tags).
pub const IGN_HIDDEN: u8 = 4;

pub const ATTACH_MARK: u8 = 1;
pub const ATTACH_CURSIVE: u8 = 2;

const MAX_CONTEXT: usize = 64;
const MAX_NESTING: u32 = 6;

/// The places a rule's input matched, and how many: on the stack, for most that match go on to fail on what stands around them.
type Matched = ([usize; MAX_CONTEXT], usize);

/// One glyph of the shaping buffer.
#[derive(Clone, Copy, Debug, Default)]
pub struct GlyphInfo {
    pub glyph: u16,
    /// The (normalized) source character the glyph came from.
    pub cp: u32,
    /// Byte offset of the cluster's first character in the source text.
    pub cluster: usize,
    pub mask: u32,
    /// GP_* class bits | mark attachment class << 8.
    pub props: u16,
    /// ST_* flags.
    pub subst: u8,
    pub lig_id: u8,
    /// Component index (1-based) a mark/component belongs to; 0 for a ligature glyph itself.
    pub lig_comp: u8,
    /// Number of components of a ligature glyph (0 when not a ligature).
    pub lig_num: u8,
    /// Syllable serial (0 = none) for per-syllable features.
    pub syllable: u16,
    /// Shaper category / position scratch (Indic).
    pub cat: u8,
    pub ipos: u8,
    /// IGN_* — default-ignorable kind.
    pub ignorable: u8,
}

impl GlyphInfo {
    pub fn is_mark(&self) -> bool {
        self.props & GP_MARK != 0
    }
    pub fn is_ligature(&self) -> bool {
        self.props & GP_LIGATURE != 0
    }
    pub fn is_base(&self) -> bool {
        self.props & GP_BASE != 0
    }
    pub fn ligated(&self) -> bool {
        self.subst & ST_LIGATED != 0
    }
    pub fn multiplied(&self) -> bool {
        self.subst & ST_MULTIPLIED != 0
    }
    fn num_comps(&self) -> u8 {
        if self.is_ligature() && self.lig_num > 0 { self.lig_num } else { 1 }
    }
    fn comp(&self) -> u8 {
        if self.lig_num > 0 { 0 } else { self.lig_comp }
    }
}

/// One glyph's position (font units).
#[derive(Clone, Copy, Debug, Default)]
pub struct GlyphPosition {
    pub x_advance: i32,
    pub y_advance: i32,
    pub x_offset: i32,
    pub y_offset: i32,
    /// Offset to the glyph this one is attached to (0 = none).
    pub chain: i32,
    pub attach: u8,
}

/// GDEF-derived properties of a glyph (`None` GDEF classes → synthesized from the character: nonspacing marks
/// are marks, everything else a base).
pub fn glyph_props(font: &Font, gid: u16, synth_mark: bool) -> u16 {
    match font.gdef.as_ref() {
        Some(g) if g.has_glyph_classes() => match g.glyph_class(gid) {
            1 => GP_BASE,
            2 => GP_LIGATURE,
            3 => GP_MARK | (g.mark_attach_class(gid) << 8),
            _ => 0,
        },
        _ => {
            if synth_mark { GP_MARK } else { GP_BASE }
        }
    }
}

/// A lookup to apply with the mask of the feature(s) that selected it.
#[derive(Clone, Copy, Debug)]
pub struct LookupReq {
    pub index: u16,
    pub mask: u32,
    pub auto_zwj: bool,
    pub auto_zwnj: bool,
    pub per_syllable: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Skip {
    Yes,
    No,
    Maybe,
}

/// Which glyphs a subtable's first coverage may hold: a range, and one bit for each low six bits of a glyph id. It never says no to a
/// glyph that is covered. Most subtables of a script's face are not for the glyph at hand, and are passed over by this.
#[derive(Clone, Copy)]
struct Reach {
    lo: u16,
    hi: u16,
    bits: u64,
}

impl Reach {
    const NONE: Reach = Reach { lo: u16::MAX, hi: 0, bits: 0 };
    const ALL: Reach = Reach { lo: 0, hi: u16::MAX, bits: !0 };

    #[inline]
    fn may(&self, g: u16) -> bool {
        self.lo <= g && g <= self.hi && self.bits >> (g & 63) & 1 != 0
    }

    fn and(self, o: Reach) -> Reach {
        Reach { lo: self.lo.min(o.lo), hi: self.hi.max(o.hi), bits: self.bits | o.bits }
    }

    /// The reach of `st`, a subtable of type `kind`.
    fn of(gpos: bool, kind: u16, st: &[u8], work: &Work) -> Reach {
        Self::read(gpos, kind, st, work).unwrap_or(Self::ALL)
    }

    fn read(gpos: bool, kind: u16, st: &[u8], work: &Work) -> Option<Reach> {
        let at = match (if gpos { kind.wrapping_sub(2) } else { kind }, u16_at(st, 0)?) {
            (5, 3) => 6,
            (6, 3) => 6 + 2 * u16_at(st, 2)? as usize,
            _ => 2,
        };
        // No coverage: the subtable has no glyph.
        let Some(c) = sub(st, 0, at) else { return Some(Self::NONE) };
        let (n, step) = (u16_at(c, 2)? as usize, if u16_at(c, 0)? == 1 { 2 } else { 6 });
        if n == 0 {
            return Some(Self::NONE);
        }
        let ends = |k: usize| Some((u16_at(c, 4 + step * k)?, u16_at(c, 4 + step * k + step.min(4) - 2)?));
        let mut r = Reach { lo: ends(0)?.0, hi: ends(n - 1)?.1, bits: !0 };
        if n <= 32 && work.take_each(n, LOOK) {
            r.bits = 0;
            for k in 0..n {
                let (a, b) = ends(k)?;
                match b.checked_sub(a) {
                    Some(d @ 0..63) => r.bits |= ((1u64 << (d + 1)) - 1).rotate_left(a as u32 & 63),
                    _ => r.bits = !0,
                }
            }
        }
        Some(r)
    }
}

/// A lookup as the shaping call keeps it: read once, however many runs and records name it.
pub struct Held<'f> {
    lookup: Lookup<'f>,
    reach: Vec<Reach>,
    any: Reach,
}

/// The lookups of one face read so far in one shaping call, `GSUB`'s and `GPOS`'s by number, up to [`HELD`] subtables of them.
#[derive(Default)]
pub struct Lookups<'f> {
    held: [RefCell<Vec<Option<Rc<Held<'f>>>>>; 2],
    size: Cell<usize>,
}

impl<'f> Lookups<'f> {
    pub(crate) fn get(&self, table: &LayoutTable<'f>, gpos: bool, i: u16, work: &Work) -> Option<Rc<Held<'f>>> {
        // Paid for a lookup that is not there too: a list may name nothing else.
        if !work.take(SEEK) {
            return None;
        }
        let mut held = self.held[gpos as usize].borrow_mut();
        if held.is_empty() {
            let n = table.lookup_count();
            if !work.take_each(n, LOOK) {
                return None;
            }
            held.resize(n, None);
        }
        let slot = held.get_mut(i as usize)?;
        if slot.is_some() {
            return slot.clone();
        }
        let lookup = table.lookup_in(i, work)?;
        let n = lookup.subtables.len();
        if !work.take_each(n, READ) {
            return None;
        }
        let mut reach = Vec::with_capacity(n);
        reach.extend(lookup.subtables.iter().map(|st| Reach::of(gpos, lookup.kind, st, work)));
        let any = reach.iter().fold(Reach::NONE, |a, &b| a.and(b));
        let new = Rc::new(Held { lookup, reach, any });
        if self.size.get() + n <= HELD {
            self.size.set(self.size.get() + n);
            *slot = Some(new.clone());
        }
        Some(new)
    }
}

impl<'f> Held<'f> {
    /// The lookup's type, and its subtables that may cover `g`, each paid for before it is tried.
    pub(crate) fn tried<'a>(&'a self, g: u16, work: &'a Work) -> impl Iterator<Item = (u16, &'f [u8])> + 'a {
        let all = if self.any.may(g) { self.lookup.subtables.len() } else { 0 };
        (0..all).take_while(|_| work.take(PASS)).filter(move |&k| self.reach[k].may(g)).take_while(|_| work.take(TRY)).map(|k| (self.lookup.kind, self.lookup.subtables[k]))
    }
}

struct Around {
    back: Option<u16>,
    input: Option<u16>,
    ahead: Option<u16>,
}

impl Around {
    /// Whether chain rule `r` names the neighbours that are certain, in the first place of each of its arrays.
    fn may(&self, r: &[u8]) -> bool {
        let same = |at: usize, v: Option<u16>| v.is_none() || u16_at(r, at) == v;
        let nb = u16_at(r, 0).unwrap_or(0) as usize;
        let ni = u16_at(r, 2 + 2 * nb).unwrap_or(0);
        (nb == 0 || same(2, self.back))
            && match ni {
                0 | 1 => u16_at(r, 4 + 2 * nb).unwrap_or(0) == 0 || same(6 + 2 * nb, self.ahead),
                _ => same(4 + 2 * nb, self.input),
            }
    }
}

/// The lookup-application context over a buffer.
pub struct Apply<'b, 'f> {
    pub font: &'b Font<'f>,
    gdef: Option<Gdef<'f>>,
    has_classes: bool,
    table: LayoutTable<'f>,
    lookups: &'b Lookups<'f>,
    gpos: bool,
    pub info: &'b mut Vec<GlyphInfo>,
    pub pos: &'b mut Vec<GlyphPosition>,
    pub rtl: bool,
    // The current lookup.
    mask: u32,
    flag: u16,
    mark_set: u16,
    auto_zwj: bool,
    auto_zwnj: bool,
    per_syllable: bool,
    next_lig_id: u8,
    depth: u32,
    /// Glyphs the current lookup's search for a mark's base passes, from and to.
    passed: (usize, usize),
    /// The shaping call's budget: every step a font can ask for again is paid from it (LEDGER SR2068).
    steps: &'b Work,
    growth: &'b Work,
}

impl<'b, 'f> Apply<'b, 'f> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        font: &'b Font<'f>,
        table: LayoutTable<'f>,
        lookups: &'b Lookups<'f>,
        gpos: bool,
        info: &'b mut Vec<GlyphInfo>,
        pos: &'b mut Vec<GlyphPosition>,
        rtl: bool,
        next_lig_id: u8,
        work: &'b ShapeWork,
    ) -> Self {
        let gdef = font.gdef;
        let has_classes = gdef.is_some_and(|g| g.has_glyph_classes());
        Apply {
            font,
            gdef,
            has_classes,
            table,
            lookups,
            gpos,
            info,
            pos,
            rtl,
            mask: !0,
            flag: 0,
            mark_set: 0,
            auto_zwj: true,
            auto_zwnj: true,
            per_syllable: false,
            next_lig_id,
            depth: 0,
            passed: (0, 0),
            steps: &work.steps,
            growth: &work.growth,
        }
    }

    pub fn next_lig_id(&self) -> u8 {
        self.next_lig_id
    }

    fn alloc_lig_id(&mut self) -> u8 {
        let id = self.next_lig_id;
        self.next_lig_id = if self.next_lig_id >= 7 { 1 } else { self.next_lig_id + 1 };
        id
    }

    // ------------------------------------------------------------------ glyph filtering

    /// Whether the current lookup's flags admit glyph `i`.
    fn check_props(&self, i: usize, flag: u16, mark_set: u16) -> bool {
        let p = self.info[i].props;
        if p & flag & GP_IGNORE_FLAGS != 0 {
            return false;
        }
        if p & GP_MARK != 0 {
            if flag & LOOKUP_USE_MARK_FILTERING_SET != 0 {
                return self.gdef.is_some_and(|g| g.mark_set_covers(mark_set, self.info[i].glyph));
            }
            if flag & LOOKUP_MARK_ATTACHMENT_TYPE != 0 {
                return (flag & LOOKUP_MARK_ATTACHMENT_TYPE) == (p & LOOKUP_MARK_ATTACHMENT_TYPE);
            }
        }
        true
    }

    fn may_skip(&self, i: usize, flag: u16, context: bool) -> Skip {
        if !self.check_props(i, flag, self.mark_set) {
            return Skip::Yes;
        }
        let ig = if self.info[i].subst & ST_SUBSTITUTED != 0 { IGN_NONE } else { self.info[i].ignorable };
        if ig != IGN_NONE {
            let ignore_zwnj = self.gpos || (context && self.auto_zwnj);
            let ignore_zwj = context || self.auto_zwj;
            let ignore_hidden = self.gpos;
            if (ignore_zwnj || ig != IGN_ZWNJ) && (ignore_zwj || ig != IGN_ZWJ) && (ignore_hidden || ig != IGN_HIDDEN) {
                return Skip::Maybe;
            }
        }
        Skip::No
    }

    /// Search from `from` (exclusive) in `dir` (+1/-1) for the next glyph the matcher accepts. `m` returns
    /// Some(true/false) for a definite (non-)match or None for "any glyph". `context`: backtrack/lookahead, which
    /// ignore masks. `syllable`: restrict to that syllable (per-syllable features).
    fn seek(
        &self,
        from: usize,
        forward: bool,
        flag: u16,
        context: bool,
        syllable: u16,
        m: &mut dyn FnMut(usize) -> Option<bool>,
    ) -> Option<usize> {
        let len = self.info.len();
        let mut k = from as isize;
        loop {
            k += if forward { 1 } else { -1 };
            if k < 0 || k as usize >= len || !self.steps.take(SEEK) {
                return None;
            }
            let i = k as usize;
            let skip = self.may_skip(i, flag, context);
            if skip == Skip::Yes {
                continue;
            }
            let mask_ok = context || self.info[i].mask & self.mask != 0;
            let syl_ok = syllable == 0 || self.info[i].syllable == syllable;
            let matched = if !mask_ok || !syl_ok { Some(false) } else { m(i) };
            match matched {
                Some(true) => return Some(i),
                None if skip == Skip::No => return Some(i),
                _ => {}
            }
            if skip == Skip::No {
                return None;
            }
        }
    }

    /// The glyph next to `i` that every search from it stops at, or `None` when there may be a choice: a rule that does not name it
    /// does not match, which is how most rules of a long set end.
    fn beside(&self, i: usize, forward: bool, context: bool) -> Option<u16> {
        let mut k = i;
        loop {
            k = if forward { k + 1 } else { k.checked_sub(1)? };
            if k >= self.info.len() || !self.steps.take(SEEK) {
                return None;
            }
            match self.may_skip(k, self.flag, context) {
                Skip::Yes => {}
                Skip::No => return Some(self.info[k].glyph),
                Skip::Maybe => return None,
            }
        }
    }

    fn syl(&self, i: usize) -> u16 {
        if self.per_syllable && !self.gpos { self.info[i].syllable } else { 0 }
    }

    // ------------------------------------------------------------------ buffer edits

    /// What moving the glyphs after `i` costs, in steps.
    fn tail(&self, i: usize) -> usize {
        1 + (self.info.len() - i) / 32
    }

    fn set_glyph(&mut self, i: usize, g: u16, class_guess: u16) {
        let info = &mut self.info[i];
        info.glyph = g;
        info.subst |= ST_SUBSTITUTED;
        if self.has_classes {
            info.props = glyph_props(self.font, g, false);
        } else if class_guess != 0 {
            info.props = class_guess;
        }
    }

    // ------------------------------------------------------------------ driving

    /// Apply one lookup across the whole buffer.
    pub fn apply_lookup(&mut self, req: &LookupReq) {
        let Some(held) = self.lookups.get(&self.table, self.gpos, req.index, self.steps) else { return };
        let l = &held.lookup;
        self.mask = req.mask;
        self.auto_zwj = req.auto_zwj;
        self.auto_zwnj = req.auto_zwnj;
        self.per_syllable = req.per_syllable;
        self.passed = (0, 0);
        self.flag = l.flag;
        self.mark_set = l.mark_set;
        // A mark filtering set is searched at each glyph.
        let look = if l.flag & LOOKUP_USE_MARK_FILTERING_SET != 0 { TRY } else { LOOK };
        if !self.gpos && l.kind == 8 {
            let mut i = self.info.len();
            while i > 0 && self.steps.take(look) {
                i -= 1;
                if self.info[i].mask & self.mask != 0 && self.check_props(i, self.flag, self.mark_set) {
                    self.reverse_at(&held, i);
                }
            }
            return;
        }
        let mut i = 0;
        while i < self.info.len() && self.steps.take(look) {
            if self.info[i].mask & self.mask != 0 && self.check_props(i, self.flag, self.mark_set) {
                if let Some(next) = self.apply_at(&held, i) {
                    i = next.max(i + 1).min(self.info.len().max(i + 1));
                    continue;
                }
            }
            i += 1;
        }
    }

    /// Try the lookup's subtables at `i`; Some(next index) when one applied.
    fn apply_at(&mut self, l: &Held<'f>, i: usize) -> Option<usize> {
        for (kind, st) in l.tried(self.info[i].glyph, self.steps) {
            let r = if self.gpos { self.gpos_subtable(kind, st, i) } else { self.gsub_subtable(kind, st, i) };
            if r.is_some() {
                return r;
            }
        }
        None
    }

    /// A reverse chaining lookup's subtables at `i`; true when one applied.
    fn reverse_at(&mut self, l: &Held<'f>, i: usize) -> bool {
        l.tried(self.info[i].glyph, self.steps).any(|(_, st)| self.reverse_chain(st, i))
    }

    /// A nested lookup (from a SequenceLookupRecord) at `i`.
    fn recurse(&mut self, lookup_index: u16, i: usize) -> bool {
        if self.depth >= MAX_NESTING {
            return false;
        }
        let Some(held) = self.lookups.get(&self.table, self.gpos, lookup_index, self.steps) else { return false };
        let l = &held.lookup;
        let (sf, sm) = (self.flag, self.mark_set);
        self.flag = l.flag;
        self.mark_set = l.mark_set;
        self.depth += 1;
        let r = if !self.gpos && l.kind == 8 {
            self.reverse_at(&held, i)
        } else {
            self.apply_at(&held, i).is_some()
        };
        self.depth -= 1;
        self.flag = sf;
        self.mark_set = sm;
        r
    }

    // ------------------------------------------------------------------ GSUB

    fn gsub_subtable(&mut self, kind: u16, st: &[u8], i: usize) -> Option<usize> {
        let g = self.info[i].glyph;
        match kind {
            1 => {
                let ng = crate::layout::single_subst(st, g)?;
                self.set_glyph(i, ng, 0);
                Some(i + 1)
            }
            2 => {
                if u16_at(st, 0)? != 1 {
                    return None;
                }
                let ci = coverage_index(sub(st, 0, 2)?, g)?;
                if ci >= u16_at(st, 4)? {
                    return None;
                }
                let seq = sub(st, 0, 6 + 2 * ci as usize)?;
                let n = u16_at(seq, 0)? as usize;
                // Past the growth budget the lookup is skipped, before its glyphs are read.
                if (n > 1 && !self.growth.take(n - 1)) || !self.steps.take_each(n, TRY) || !self.steps.take(self.tail(i)) {
                    return None;
                }
                let glyphs: Vec<u16> = (0..n).filter_map(|k| u16_at(seq, 2 + 2 * k)).collect();
                if glyphs.len() != n {
                    return None;
                }
                if n == 1 {
                    self.set_glyph(i, glyphs[0], 0);
                    return Some(i + 1);
                }
                if n == 0 {
                    // Deleting a glyph: its cluster merges into the neighbour.
                    self.info.remove(i);
                    self.pos.remove(i);
                    return Some(i);
                }
                let base = self.info[i];
                let guess = if base.is_ligature() { GP_BASE } else { 0 };
                let mut out = Vec::with_capacity(n);
                for (k, &ng) in glyphs.iter().enumerate() {
                    let mut gi = base;
                    gi.glyph = ng;
                    gi.subst |= ST_SUBSTITUTED | ST_MULTIPLIED;
                    gi.lig_id = 0;
                    gi.lig_num = 0;
                    gi.lig_comp = (k + 1).min(15) as u8;
                    if self.has_classes {
                        gi.props = glyph_props(self.font, ng, false);
                    } else if guess != 0 {
                        gi.props = guess;
                    }
                    out.push(gi);
                }
                let p = self.pos[i];
                self.info.splice(i..i + 1, out);
                self.pos.splice(i..i + 1, core::iter::repeat_n(p, n));
                Some(i + n)
            }
            3 => {
                if u16_at(st, 0)? != 1 {
                    return None;
                }
                let ci = coverage_index(sub(st, 0, 2)?, g)?;
                if ci >= u16_at(st, 4)? {
                    return None;
                }
                let set = sub(st, 0, 6 + 2 * ci as usize)?;
                if u16_at(set, 0)? == 0 {
                    return None;
                }
                let ng = u16_at(set, 2)?;
                self.set_glyph(i, ng, 0);
                Some(i + 1)
            }
            4 => self.ligature(st, i),
            5 => self.context(st, i),
            6 => self.chain_context(st, i),
            _ => None,
        }
    }

    fn ligature(&mut self, st: &[u8], i: usize) -> Option<usize> {
        if u16_at(st, 0)? != 1 {
            return None;
        }
        let ci = coverage_index(sub(st, 0, 2)?, self.info[i].glyph)?;
        if ci >= u16_at(st, 4)? {
            return None;
        }
        let set = sub(st, 0, 6 + 2 * ci as usize)?;
        let nl = u16_at(set, 0)? as usize;
        let flag = self.flag;
        let syl = self.syl(i);
        let second = self.beside(i, true, false);
        'lig: for k in 0..nl {
            if !self.steps.take(PASS) {
                return None;
            }
            let Some(lig) = sub(set, 0, 2 + 2 * k) else { continue };
            let Some(lg) = u16_at(lig, 0) else { continue };
            let Some(cc) = u16_at(lig, 2) else { continue };
            let cc = cc as usize;
            if cc == 0 || cc > MAX_CONTEXT || cc > 1 && second.is_some() && u16_at(lig, 4) != second {
                continue;
            }
            if !self.steps.take(TRY) {
                return None;
            }
            // The places on the stack: most ligatures of a set do not match, and a list for each would cost more than the rest.
            let mut mp = [i; MAX_CONTEXT];
            for j in 1..cc {
                let Some(want) = u16_at(lig, 4 + 2 * (j - 1)) else { continue 'lig };
                let info = &*self.info;
                let Some(p) = self.seek(mp[j - 1], true, flag, false, syl, &mut |q| Some(info[q].glyph == want)) else {
                    continue 'lig;
                };
                mp[j] = p;
            }
            if !self.steps.take(self.tail(i)) {
                return None;
            }
            self.ligate(&mp[..cc], lg);
            return Some(i + 1);
        }
        None
    }

    /// Replace the components at `mp` by `lig` (HarfBuzz's ligate_input semantics for mark components).
    fn ligate(&mut self, mp: &[usize], lig: u16) {
        let first = mp[0];
        let last = *mp.last().unwrap();
        let mut is_mark_lig = self.info[first].is_mark();
        let mut is_base_lig = self.info[first].is_base();
        for &p in &mp[1..] {
            if !self.info[p].is_mark() {
                is_mark_lig = false;
                is_base_lig = false;
                break;
            }
        }
        let is_ligature = !is_base_lig && !is_mark_lig;
        let total: u32 = mp.iter().map(|&p| self.info[p].num_comps() as u32).sum();
        let lig_id = if is_ligature { self.alloc_lig_id() } else { 0 };
        merge_clusters(self.info, first, last + 1);
        let cluster = self.info[first].cluster;
        let mut last_lig_id = self.info[first].lig_id;
        let mut last_num = self.info[first].num_comps() as u32;
        let mut so_far = last_num;
        let mut head = self.info[first];
        head.glyph = lig;
        head.subst |= ST_SUBSTITUTED | ST_LIGATED;
        head.subst &= !ST_MULTIPLIED;
        head.cluster = cluster;
        if is_ligature {
            head.lig_id = lig_id;
            head.lig_num = total.min(15) as u8;
            head.lig_comp = 0;
        }
        if self.has_classes {
            head.props = glyph_props(self.font, lig, false);
        } else if is_ligature {
            head.props = GP_LIGATURE;
        }
        let mut out_info = alloc::vec![head];
        let mut out_pos = alloc::vec![self.pos[first]];
        let mut mi = 1;
        for k in first + 1..=last {
            if mi < mp.len() && k == mp[mi] {
                last_lig_id = self.info[k].lig_id;
                last_num = self.info[k].num_comps() as u32;
                so_far += last_num;
                mi += 1;
                continue;
            }
            let mut m = self.info[k];
            if is_ligature {
                let mut this_comp = m.comp() as u32;
                if this_comp == 0 {
                    this_comp = last_num;
                }
                let new_comp = so_far - last_num + this_comp.min(last_num);
                m.lig_id = lig_id;
                m.lig_comp = new_comp.min(15) as u8;
                m.lig_num = 0;
            }
            m.cluster = cluster;
            out_info.push(m);
            out_pos.push(self.pos[k]);
        }
        let n_out = out_info.len();
        self.info.splice(first..=last, out_info);
        self.pos.splice(first..=last, out_pos);
        if !is_mark_lig && last_lig_id != 0 {
            let mut k = first + n_out;
            while k < self.info.len() && self.steps.take(PASS) {
                let m = self.info[k];
                if m.lig_id != last_lig_id {
                    break;
                }
                let this_comp = m.comp() as u32;
                if this_comp == 0 {
                    break;
                }
                let new_comp = so_far - last_num + this_comp.min(last_num);
                self.info[k].lig_id = lig_id;
                self.info[k].lig_comp = new_comp.min(15) as u8;
                k += 1;
            }
        }
    }

    fn reverse_chain(&mut self, st: &[u8], i: usize) -> bool {
        (|| -> Option<bool> {
            if u16_at(st, 0)? != 1 {
                return None;
            }
            let ci = coverage_index(sub(st, 0, 2)?, self.info[i].glyph)?;
            let nb = u16_at(st, 4)? as usize;
            let la_at = 6 + 2 * nb;
            let nl = u16_at(st, la_at)? as usize;
            let sub_at = la_at + 2 + 2 * nl;
            let ng = u16_at(st, sub_at)?;
            if ci >= ng {
                return None;
            }
            let flag = self.flag;
            let mut p = i;
            for k in 0..nb {
                let cov = sub(st, 0, 6 + 2 * k)?;
                let info = &*self.info;
                p = self.seek(p, false, flag, true, 0, &mut |q| Some(coverage_index(cov, info[q].glyph).is_some()))?;
            }
            let mut p = i;
            for k in 0..nl {
                let cov = sub(st, 0, la_at + 2 + 2 * k)?;
                let info = &*self.info;
                p = self.seek(p, true, flag, true, 0, &mut |q| Some(coverage_index(cov, info[q].glyph).is_some()))?;
            }
            let g = u16_at(st, sub_at + 2 + 2 * ci as usize)?;
            self.set_glyph(i, g, 0);
            Some(true)
        })()
        .unwrap_or(false)
    }

    // ------------------------------------------------------------------ contextual (shared by GSUB 5/6, GPOS 7/8)

    /// Match `count - 1` input glyphs after `i`; `m(q, j)` tests buffer glyph `q` against input item `j` (1-based).
    fn match_input(&self, i: usize, count: usize, m: &dyn Fn(usize, usize) -> bool) -> Option<Matched> {
        if count == 0 || count > MAX_CONTEXT {
            return None;
        }
        let syl = self.syl(i);
        if !self.steps.take(LIST) {
            return None;
        }
        let mut mp = [i; MAX_CONTEXT];
        for j in 1..count {
            mp[j] = self.seek(mp[j - 1], true, self.flag, false, syl, &mut |q| Some(m(q, j)))?;
        }
        Some((mp, count))
    }

    fn match_backtrack(&self, i: usize, count: usize, m: &dyn Fn(usize, usize) -> bool) -> bool {
        let mut p = i;
        for j in 0..count {
            match self.seek(p, false, self.flag, true, 0, &mut |q| Some(m(q, j))) {
                Some(q) => p = q,
                None => return false,
            }
        }
        true
    }

    fn match_lookahead(&self, last: usize, count: usize, m: &dyn Fn(usize, usize) -> bool) -> bool {
        let mut p = last;
        for j in 0..count {
            match self.seek(p, true, self.flag, true, 0, &mut |q| Some(m(q, j))) {
                Some(q) => p = q,
                None => return false,
            }
        }
        true
    }

    /// Apply SequenceLookupRecords over the matched positions; returns the index after the (adjusted) match.
    fn apply_records(&mut self, (mp, mut count): Matched, records: &[u8], nrec: usize) -> usize {
        let mut end = mp[count - 1] + 1;
        if !self.steps.take(LIST) {
            return end;
        }
        let mut mp = mp[..count].to_vec();
        for r in 0..nrec {
            if !self.steps.take(TRY) {
                break;
            }
            let Some(seq_idx) = u16_at(records, 4 * r) else { break };
            let Some(lk) = u16_at(records, 4 * r + 2) else { break };
            let idx = seq_idx as usize;
            if idx >= count {
                continue;
            }
            let orig_len = self.info.len() as isize;
            let at = mp[idx];
            if at >= self.info.len() {
                break;
            }
            if !self.recurse(lk, at) {
                continue;
            }
            let new_len = self.info.len() as isize;
            let mut delta = new_len - orig_len;
            if delta == 0 {
                continue;
            }
            end = (end as isize + delta).max(0) as usize;
            let mut next = idx + 1;
            if delta > 0 {
                if delta as usize + count > MAX_CONTEXT {
                    break;
                }
            } else {
                delta = delta.max(next as isize - count as isize);
                next = (next as isize - delta) as usize;
            }
            // Shift.
            let new_count = (count as isize + delta) as usize;
            let mut nmp = alloc::vec![0usize; new_count.max(1)];
            let nn = (next as isize + delta) as usize;
            nmp[..idx + 1].copy_from_slice(&mp[..idx + 1]);
            for k in next..count {
                let dst = (k as isize + delta) as usize;
                if dst < new_count {
                    nmp[dst] = mp[k];
                }
            }
            for j in idx + 1..nn.min(new_count) {
                nmp[j] = nmp[j - 1] + 1;
            }
            for v in nmp.iter_mut().take(new_count).skip(nn) {
                *v = (*v as isize + delta) as usize;
            }
            mp = nmp;
            count = new_count;
        }
        end.min(self.info.len())
    }

    fn context(&mut self, st: &[u8], i: usize) -> Option<usize> {
        let g = self.info[i].glyph;
        match u16_at(st, 0)? {
            1 => {
                let ci = coverage_index(sub(st, 0, 2)?, g)?;
                if ci >= u16_at(st, 4)? {
                    return None;
                }
                let set = sub(st, 0, 6 + 2 * ci as usize)?;
                let second = self.beside(i, true, false);
                for r in 0..u16_at(set, 0)? as usize {
                    if !self.steps.take(PASS) {
                        return None;
                    }
                    let Some(rule) = sub(set, 0, 2 + 2 * r) else { continue };
                    if second.is_some() && u16_at(rule, 0) > Some(1) && u16_at(rule, 4) != second {
                        continue;
                    }
                    if !self.steps.take(TRY) {
                        return None;
                    }
                    let (Some(gc), Some(lc)) = (u16_at(rule, 0), u16_at(rule, 2)) else { continue };
                    let (gc, lc) = (gc as usize, lc as usize);
                    let info = &*self.info;
                    let m = |q: usize, j: usize| u16_at(rule, 4 + 2 * (j - 1)) == Some(info[q].glyph);
                    if let Some(mp) = self.match_input(i, gc, &m) {
                        let recs = rule.get(4 + 2 * (gc.max(1) - 1)..).unwrap_or(&[]);
                        return Some(self.apply_records(mp, recs, lc));
                    }
                }
                None
            }
            2 => {
                coverage_index(sub(st, 0, 2)?, g)?;
                let cd = sub(st, 0, 4)?;
                let c0 = class_of(cd, g);
                if c0 >= u16_at(st, 6)? {
                    return None;
                }
                let set = sub(st, 0, 8 + 2 * c0 as usize)?;
                let second = self.beside(i, true, false).map(|g| class_of(cd, g));
                for r in 0..u16_at(set, 0)? as usize {
                    if !self.steps.take(PASS) {
                        return None;
                    }
                    let Some(rule) = sub(set, 0, 2 + 2 * r) else { continue };
                    if second.is_some() && u16_at(rule, 0) > Some(1) && u16_at(rule, 4) != second {
                        continue;
                    }
                    if !self.steps.take(TRY) {
                        return None;
                    }
                    let (Some(gc), Some(lc)) = (u16_at(rule, 0), u16_at(rule, 2)) else { continue };
                    let (gc, lc) = (gc as usize, lc as usize);
                    let info = &*self.info;
                    let m = |q: usize, j: usize| u16_at(rule, 4 + 2 * (j - 1)) == Some(class_of(cd, info[q].glyph));
                    if let Some(mp) = self.match_input(i, gc, &m) {
                        let recs = rule.get(4 + 2 * (gc.max(1) - 1)..).unwrap_or(&[]);
                        return Some(self.apply_records(mp, recs, lc));
                    }
                }
                None
            }
            3 => {
                let gc = u16_at(st, 2)? as usize;
                let lc = u16_at(st, 4)? as usize;
                if gc == 0 {
                    return None;
                }
                coverage_index(sub(st, 0, 6)?, g)?;
                let info = &*self.info;
                let m = |q: usize, j: usize| {
                    sub(st, 0, 6 + 2 * j).and_then(|c| coverage_index(c, info[q].glyph)).is_some()
                };
                let mp = self.match_input(i, gc, &m)?;
                let recs = st.get(6 + 2 * gc..).unwrap_or(&[]);
                Some(self.apply_records(mp, recs, lc))
            }
            _ => None,
        }
    }

    fn chain_context(&mut self, st: &[u8], i: usize) -> Option<usize> {
        let g = self.info[i].glyph;
        match u16_at(st, 0)? {
            1 => {
                let ci = coverage_index(sub(st, 0, 2)?, g)?;
                if ci >= u16_at(st, 4)? {
                    return None;
                }
                let set = sub(st, 0, 6 + 2 * ci as usize)?;
                let near = self.around(i, |_, g| g);
                for r in 0..u16_at(set, 0)? as usize {
                    if !self.steps.take(PASS) {
                        return None;
                    }
                    let Some(rule) = sub(set, 0, 2 + 2 * r).filter(|r| near.may(r)) else { continue };
                    if !self.steps.take(TRY) {
                        return None;
                    }
                    let Some(res) = self.chain_rule(rule, i, &|_, x| x, &|_, x| x, &|_, x| x) else { continue };
                    return Some(res);
                }
                None
            }
            2 => {
                coverage_index(sub(st, 0, 2)?, g)?;
                let bcd = sub(st, 0, 4);
                let icd = sub(st, 0, 6)?;
                let lcd = sub(st, 0, 8);
                let c0 = class_of(icd, g);
                if c0 >= u16_at(st, 10)? {
                    return None;
                }
                let set = sub(st, 0, 12 + 2 * c0 as usize)?;
                let fb = move |_: usize, gid: u16| bcd.map_or(0, |c| class_of(c, gid));
                let fi = move |_: usize, gid: u16| class_of(icd, gid);
                let fl = move |_: usize, gid: u16| lcd.map_or(0, |c| class_of(c, gid));
                let near = self.around(i, |k, g| [&fb as &dyn Fn(usize, u16) -> u16, &fi, &fl][k](0, g));
                for r in 0..u16_at(set, 0)? as usize {
                    if !self.steps.take(PASS) {
                        return None;
                    }
                    let Some(rule) = sub(set, 0, 2 + 2 * r).filter(|r| near.may(r)) else { continue };
                    if !self.steps.take(TRY) {
                        return None;
                    }
                    let Some(res) = self.chain_rule(rule, i, &fb, &fi, &fl) else { continue };
                    return Some(res);
                }
                None
            }
            3 => {
                let nb = u16_at(st, 2)? as usize;
                let in_at = 4 + 2 * nb;
                let ni = u16_at(st, in_at)? as usize;
                let la_at = in_at + 2 + 2 * ni;
                let nl = u16_at(st, la_at)? as usize;
                let rec_at = la_at + 2 + 2 * nl;
                let nrec = u16_at(st, rec_at)? as usize;
                if ni == 0 {
                    return None;
                }
                coverage_index(sub(st, 0, in_at + 2)?, g)?;
                let info = &*self.info;
                let cov = |at: usize, q: usize| sub(st, 0, at).and_then(|c| coverage_index(c, info[q].glyph)).is_some();
                let mi = |q: usize, j: usize| cov(in_at + 2 + 2 * j, q);
                let mb = |q: usize, j: usize| cov(4 + 2 * j, q);
                let ml = |q: usize, j: usize| cov(la_at + 2 + 2 * j, q);
                let mp = self.match_input(i, ni, &mi)?;
                if !self.match_backtrack(i, nb, &mb) || !self.match_lookahead(mp.0[mp.1 - 1], nl, &ml) {
                    return None;
                }
                let recs = st.get(rec_at + 2..).unwrap_or(&[]);
                Some(self.apply_records(mp, recs, nrec))
            }
            _ => None,
        }
    }

    /// What stands next to glyph `i`, as a chain rule's three arrays name it: `value(0 back, 1 input, 2 ahead, glyph)`.
    fn around(&self, i: usize, value: impl Fn(usize, u16) -> u16) -> Around {
        Around {
            back: self.beside(i, false, true).map(|g| value(0, g)),
            input: self.beside(i, true, false).map(|g| value(1, g)),
            ahead: self.beside(i, true, true).map(|g| value(2, g)),
        }
    }

    /// One ChainRule / ChainClassRule (formats 1 and 2); `bm/im/lm` map a glyph to the value compared with the
    /// rule's arrays (identity for glyph rules, the class for class rules).
    fn chain_rule(
        &mut self,
        rule: &[u8],
        i: usize,
        bm: &dyn Fn(usize, u16) -> u16,
        im: &dyn Fn(usize, u16) -> u16,
        lm: &dyn Fn(usize, u16) -> u16,
    ) -> Option<usize> {
        let nb = u16_at(rule, 0)? as usize;
        let in_at = 2 + 2 * nb;
        let ni = u16_at(rule, in_at)? as usize;
        if ni == 0 {
            return None;
        }
        let la_at = in_at + 2 + 2 * (ni - 1);
        let nl = u16_at(rule, la_at)? as usize;
        let rec_at = la_at + 2 + 2 * nl;
        let nrec = u16_at(rule, rec_at)? as usize;
        let info = &*self.info;
        let mi = |q: usize, j: usize| u16_at(rule, in_at + 2 + 2 * (j - 1)) == Some(im(q, info[q].glyph));
        let mb = |q: usize, j: usize| u16_at(rule, 2 + 2 * j) == Some(bm(q, info[q].glyph));
        let ml = |q: usize, j: usize| u16_at(rule, la_at + 2 + 2 * j) == Some(lm(q, info[q].glyph));
        let mp = self.match_input(i, ni, &mi)?;
        if !self.match_backtrack(i, nb, &mb) || !self.match_lookahead(mp.0[mp.1 - 1], nl, &ml) {
            return None;
        }
        let recs = rule.get(rec_at + 2..).unwrap_or(&[]);
        Some(self.apply_records(mp, recs, nrec))
    }

    // ------------------------------------------------------------------ GPOS

    fn apply_value(&mut self, i: usize, v: &Value) {
        let p = &mut self.pos[i];
        p.x_offset = p.x_offset.saturating_add(v.x_placement as i32);
        p.y_offset = p.y_offset.saturating_add(v.y_placement as i32);
        p.x_advance = p.x_advance.saturating_add(v.x_advance as i32);
    }

    fn gpos_subtable(&mut self, kind: u16, st: &[u8], i: usize) -> Option<usize> {
        let g = self.info[i].glyph;
        match kind {
            1 => {
                let ci = coverage_index(sub(st, 0, 2)?, g)?;
                let vf = u16_at(st, 4)?;
                let font = self.font;
                let v = match u16_at(st, 0)? {
                    1 => crate::layout::read_value_var(font, st, 6, vf, self.steps)?,
                    2 => {
                        if ci >= u16_at(st, 6)? {
                            return None;
                        }
                        crate::layout::read_value_var(font, st, 8 + ci as usize * value_size(vf), vf, self.steps)?
                    }
                    _ => return None,
                };
                self.apply_value(i, &v);
                Some(i + 1)
            }
            2 => {
                coverage_index(sub(st, 0, 2)?, g)?;
                let flag = self.flag;
                let j = self.seek(i, true, flag, false, 0, &mut |_| None)?;
                let (v1, v2, has2) = crate::layout::pair_adjust_in(self.font, st, g, self.info[j].glyph, self.steps)?;
                self.apply_value(i, &v1);
                self.apply_value(j, &v2);
                Some(if has2 { j + 1 } else { j })
            }
            3 => self.cursive(st, i),
            4 | 5 => self.mark_to_base_or_lig(st, i, kind == 5),
            6 => self.mark_to_mark(st, i),
            7 => self.context(st, i),
            8 => self.chain_context(st, i),
            _ => None,
        }
    }

    /// An Anchor table: formats 1-3; format 3's x/y Device offsets carry VariationIndex deltas at an instance
    /// (FONTSCRAFT, B640).
    fn anchor_var(&self, d: &[u8]) -> Option<(i32, i32)> {
        let font = self.font;
        let (mut x, mut y) = (i16_at(d, 2)? as i32, i16_at(d, 4)? as i32);
        if u16_at(d, 0)? == 3 && font.is_instanced() {
            for (k, v) in [(6usize, &mut x), (8, &mut y)] {
                let o = u16_at(d, k).unwrap_or(0) as usize;
                if o != 0 {
                    if let Some(dev) = d.get(o..) {
                        *v = v.saturating_add(crate::fmath::round(font.device_delta_in(dev, self.steps)) as i32);
                    }
                }
            }
        }
        Some((x, y))
    }

    fn cursive(&mut self, st: &[u8], j: usize) -> Option<usize> {
        if u16_at(st, 0)? != 1 {
            return None;
        }
        let cov = sub(st, 0, 2)?;
        let n = u16_at(st, 4)?;
        let cj = coverage_index(cov, self.info[j].glyph)?;
        if cj >= n {
            return None;
        }
        let entry = self.anchor_var(sub(st, 0, 6 + 4 * cj as usize)?)?;
        let flag = self.flag;
        let i = self.seek(j, false, flag, false, 0, &mut |_| None)?;
        let ci = coverage_index(cov, self.info[i].glyph)?;
        if ci >= n {
            return None;
        }
        let exit = self.anchor_var(sub(st, 0, 6 + 4 * ci as usize + 2)?)?;
        let (exit_x, exit_y) = exit;
        let (entry_x, entry_y) = entry;
        if !self.rtl {
            self.pos[i].x_advance = exit_x.saturating_add(self.pos[i].x_offset);
            let d = entry_x.saturating_add(self.pos[j].x_offset);
            self.pos[j].x_advance = self.pos[j].x_advance.saturating_sub(d);
            self.pos[j].x_offset = self.pos[j].x_offset.saturating_sub(d);
        } else {
            let d = exit_x.saturating_add(self.pos[i].x_offset);
            self.pos[i].x_advance = self.pos[i].x_advance.saturating_sub(d);
            self.pos[i].x_offset = self.pos[i].x_offset.saturating_sub(d);
            self.pos[j].x_advance = entry_x.saturating_add(self.pos[j].x_offset);
        }
        let (mut child, mut parent) = (i, j);
        let mut y_offset = entry_y.saturating_sub(exit_y);
        if flag & LOOKUP_RIGHT_TO_LEFT == 0 {
            core::mem::swap(&mut child, &mut parent);
            y_offset = y_offset.saturating_neg();
        }
        reverse_cursive(self.pos, child, parent, 64, self.steps);
        self.pos[child].attach = ATTACH_CURSIVE;
        self.pos[child].chain = parent as i32 - child as i32;
        self.pos[child].y_offset = y_offset;
        if self.pos[parent].chain == -self.pos[child].chain {
            self.pos[parent].chain = 0; // break a two-glyph loop
        }
        Some(j + 1)
    }

    /// GPOS 4/5: search back for the base (marks skipped) and attach.
    fn mark_to_base_or_lig(&mut self, st: &[u8], i: usize, lig: bool) -> Option<usize> {
        if u16_at(st, 0)? != 1 {
            return None;
        }
        let mark_index = coverage_index(sub(st, 0, 2)?, self.info[i].glyph)?;
        let base_cov = sub(st, 0, 4)?;
        let class_count = u16_at(st, 6)?;
        let mark_array = sub(st, 0, 8)?;
        let base_array = sub(st, 0, 10)?;
        // Search backwards for a glyph the IgnoreMarks matcher accepts.
        let mut found = None;
        // What is passed whatever the subtable (the marks between) is passed in one step by the next mark of the run, as HarfBuzz
        // does: a long run of marks on one base would cost its square otherwise.
        let (lo, hi) = self.passed;
        let (mut k, mut low, mut run) = (i, i, true);
        while k > 0 && self.steps.take(SEEK) {
            if (lo..hi).contains(&(k - 1)) {
                k = lo;
                low = if run { k } else { low };
                continue;
            }
            k -= 1;
            if self.may_skip(k, LOOKUP_IGNORE_MARKS, false) != Skip::No || self.info[k].mask & self.mask == 0 {
                low = if run { k } else { low };
                continue;
            }
            run = false;
            if !lig && !self.accept_base(k) && coverage_index(base_cov, self.info[k].glyph).is_none() {
                continue;
            }
            found = Some(k);
            break;
        }
        if low < i {
            self.passed = (low, i);
        }
        let b = found?;
        let bi = coverage_index(base_cov, self.info[b].glyph)?;
        let anchor_table: &[u8];
        let row: u16;
        if lig {
            if bi >= u16_at(base_array, 0)? {
                return None;
            }
            let attach = sub(base_array, 0, 2 + 2 * bi as usize)?;
            let comp_count = u16_at(attach, 0)?;
            if comp_count == 0 {
                return None;
            }
            let (lig_id, mark_id, mark_comp) = (self.info[b].lig_id, self.info[i].lig_id, self.info[i].comp());
            let comp = if lig_id != 0 && lig_id == mark_id && mark_comp > 0 {
                (comp_count.min(mark_comp as u16)) - 1
            } else {
                comp_count - 1
            };
            anchor_table = attach;
            row = comp;
        } else {
            if bi >= u16_at(base_array, 0)? {
                return None;
            }
            anchor_table = base_array;
            row = bi;
        }
        self.mark_attach(mark_array, mark_index, anchor_table, row, class_count, b, i)
    }

    fn accept_base(&self, idx: usize) -> bool {
        let info = &self.info;
        !info[idx].multiplied()
            || info[idx].comp() == 0
            || idx == 0
            || info[idx - 1].is_mark()
            || !info[idx - 1].multiplied()
            || info[idx].lig_id != info[idx - 1].lig_id
            || info[idx].comp() != info[idx - 1].comp() + 1
    }

    #[allow(clippy::too_many_arguments)]
    fn mark_attach(
        &mut self,
        mark_array: &[u8],
        mark_index: u16,
        anchors: &[u8],
        row: u16,
        class_count: u16,
        base: usize,
        i: usize,
    ) -> Option<usize> {
        if mark_index >= u16_at(mark_array, 0)? {
            return None;
        }
        let rec = 2 + 4 * mark_index as usize;
        let mark_class = u16_at(mark_array, rec)?;
        if mark_class >= class_count {
            return None;
        }
        let mark_anchor = self.anchor_var(sub(mark_array, 0, rec + 2)?)?;
        let at = 2 + 2 * (row as usize * class_count as usize + mark_class as usize);
        let base_anchor = self.anchor_var(sub(anchors, 0, at)?)?;
        let p = &mut self.pos[i];
        p.x_offset = base_anchor.0.saturating_sub(mark_anchor.0);
        p.y_offset = base_anchor.1.saturating_sub(mark_anchor.1);
        p.attach = ATTACH_MARK;
        p.chain = base as i32 - i as i32;
        Some(i + 1)
    }

    fn mark_to_mark(&mut self, st: &[u8], i: usize) -> Option<usize> {
        if u16_at(st, 0)? != 1 {
            return None;
        }
        let m1 = coverage_index(sub(st, 0, 2)?, self.info[i].glyph)?;
        let flag = self.flag & !GP_IGNORE_FLAGS;
        let j = self.seek(i, false, flag, false, 0, &mut |_| None)?;
        if !self.info[j].is_mark() {
            return None;
        }
        let (id1, id2) = (self.info[i].lig_id, self.info[j].lig_id);
        let (c1, c2) = (self.info[i].comp(), self.info[j].comp());
        let good = if id1 == id2 { id1 == 0 || c1 == c2 } else { (id1 > 0 && c1 == 0) || (id2 > 0 && c2 == 0) };
        if !good {
            return None;
        }
        let m2 = coverage_index(sub(st, 0, 4)?, self.info[j].glyph)?;
        let class_count = u16_at(st, 6)?;
        let mark1_array = sub(st, 0, 8)?;
        let mark2_array = sub(st, 0, 10)?;
        if m2 >= u16_at(mark2_array, 0)? {
            return None;
        }
        self.mark_attach(mark1_array, m1, mark2_array, m2, class_count, j, i)
    }
}

/// Merge the clusters of `info[start..end]` to their minimum, extending the range over neighbours that share the
/// boundary glyphs' clusters (HarfBuzz's merge_clusters, cluster level 0).
pub fn merge_clusters(info: &mut [GlyphInfo], start: usize, end: usize) {
    if end > info.len() || end <= start + 1 {
        return;
    }
    let (mut start, mut end) = (start, end);
    let cluster = info[start..end].iter().map(|g| g.cluster).min().unwrap();
    if cluster != info[end - 1].cluster {
        while end < info.len() && info[end - 1].cluster == info[end].cluster {
            end += 1;
        }
    }
    if cluster != info[start].cluster {
        while start > 0 && info[start - 1].cluster == info[start].cluster {
            start -= 1;
        }
    }
    for g in info[start..end].iter_mut() {
        g.cluster = cluster;
    }
}

/// HarfBuzz's reverse_cursive_minor_offset.
fn reverse_cursive(pos: &mut [GlyphPosition], i: usize, new_parent: usize, depth: u32, steps: &Work) {
    let chain = pos[i].chain;
    let kind = pos[i].attach;
    if chain == 0 || kind & ATTACH_CURSIVE == 0 || depth == 0 || !steps.take(LOOK) {
        return;
    }
    pos[i].chain = 0;
    let j = i as i64 + chain as i64;
    if j < 0 || j as usize >= pos.len() || j as usize == new_parent {
        return;
    }
    let j = j as usize;
    reverse_cursive(pos, j, new_parent, depth - 1, steps);
    pos[j].y_offset = pos[i].y_offset.saturating_neg();
    pos[j].chain = -chain;
    pos[j].attach = kind;
}

/// Accumulate attachment offsets (marks onto bases, cursive chains), HarfBuzz's propagate_attachment_offsets.
pub fn propagate_attachments(pos: &mut [GlyphPosition], rtl: bool) {
    if pos.iter().all(|p| p.chain == 0) {
        return;
    }
    // The advances before each glyph: a mark is moved back over those between it and its base, however many marks share one.
    let mut before: Vec<i64> = Vec::with_capacity(pos.len() + 1);
    before.push(0);
    for (i, p) in pos.iter().enumerate() {
        before.push(before[i] + p.x_advance as i64);
    }
    for i in 0..pos.len() {
        propagate(pos, &before, i, rtl, 64);
    }
}

fn propagate(pos: &mut [GlyphPosition], before: &[i64], i: usize, rtl: bool, nesting: u32) {
    let chain = pos[i].chain;
    let kind = pos[i].attach;
    if chain == 0 {
        return;
    }
    pos[i].chain = 0;
    let j = i as i64 + chain as i64;
    if j < 0 || j as usize >= pos.len() || nesting == 0 {
        return;
    }
    let j = j as usize;
    propagate(pos, before, j, rtl, nesting - 1);
    pos[i].y_offset = pos[i].y_offset.saturating_add(pos[j].y_offset);
    if kind & ATTACH_CURSIVE == 0 {
        let mut x = pos[i].x_offset as i64 + pos[j].x_offset as i64;
        if j < i {
            x += if rtl { before[i + 1] - before[j + 1] } else { before[j] - before[i] };
        }
        pos[i].x_offset = x.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    }
}
