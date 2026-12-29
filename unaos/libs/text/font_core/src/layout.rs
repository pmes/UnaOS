//! OpenType Layout common tables (OpenType spec, "OpenType Layout Common Table Formats"): ScriptList,
//! FeatureList, LookupList, Coverage 1/2, ClassDef 1/2; `GSUB` lookup types 1 (single), 4 (ligature) and 7
//! (extension); `GPOS` lookup types 2 (pair adjustment, formats 1 and 2) and 9 (extension); `GDEF` glyph
//! classes; and the legacy `kern` table (format 0, Microsoft and Apple headers).

use crate::budget::{Ids, Work, LAYOUT, LIST, TRY};
use crate::reader::{i16_at, u16_at, u32_at};
use alloc::vec::Vec;

pub type Tag = [u8; 4];

/// Coverage table lookup → coverage index.
pub fn coverage_index(d: &[u8], gid: u16) -> Option<u16> {
    match u16_at(d, 0)? {
        1 => {
            let n = u16_at(d, 2)? as usize;
            let (mut lo, mut hi) = (0usize, n);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let g = u16_at(d, 4 + 2 * mid)?;
                if g < gid {
                    lo = mid + 1;
                } else if g > gid {
                    hi = mid;
                } else {
                    return Some(mid as u16);
                }
            }
            None
        }
        2 => {
            let n = u16_at(d, 2)? as usize;
            let (mut lo, mut hi) = (0usize, n);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let b = 4 + 6 * mid;
                let s = u16_at(d, b)?;
                let e = u16_at(d, b + 2)?;
                if gid < s {
                    hi = mid;
                } else if gid > e {
                    lo = mid + 1;
                } else {
                    return u16_at(d, b + 4)?.checked_add(gid - s);
                }
            }
            None
        }
        _ => None,
    }
}

/// ClassDef table lookup (class 0 when not listed).
pub fn class_of(d: &[u8], gid: u16) -> u16 {
    fn inner(d: &[u8], gid: u16) -> Option<u16> {
        match u16_at(d, 0)? {
            1 => {
                let start = u16_at(d, 2)?;
                let n = u16_at(d, 4)?;
                if gid < start || gid - start >= n {
                    return Some(0);
                }
                u16_at(d, 6 + 2 * (gid - start) as usize)
            }
            2 => {
                let n = u16_at(d, 2)? as usize;
                let (mut lo, mut hi) = (0usize, n);
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let b = 4 + 6 * mid;
                    let s = u16_at(d, b)?;
                    let e = u16_at(d, b + 2)?;
                    if gid < s {
                        hi = mid;
                    } else if gid > e {
                        lo = mid + 1;
                    } else {
                        return u16_at(d, b + 4);
                    }
                }
                Some(0)
            }
            _ => Some(0),
        }
    }
    inner(d, gid).unwrap_or(0)
}

pub(crate) fn sub(d: &[u8], base: usize, off_at: usize) -> Option<&[u8]> {
    let off = u16_at(d, off_at)? as usize;
    if off == 0 {
        return None;
    }
    d.get(base.checked_add(off)?..)
}

/// One lookup, its type resolved through any Extension wrapper.
#[derive(Clone, Debug)]
pub struct Lookup<'a> {
    pub kind: u16,
    pub flag: u16,
    /// MarkFilteringSet (meaningful when `flag & LOOKUP_USE_MARK_FILTERING_SET`).
    pub mark_set: u16,
    pub subtables: Vec<&'a [u8]>,
}

/// The ScriptList / FeatureList / LookupList trio shared by GSUB and GPOS.
#[derive(Clone, Copy, Debug)]
pub struct LayoutTable<'a> {
    data: &'a [u8],
    scripts: &'a [u8],
    features: &'a [u8],
    lookups: &'a [u8],
    ext_kind: u16,
    /// FONTS2 (B650): the FeatureVariations table (header version 1.1, `featureVariationsOffset` at byte 10), or
    /// `None` for a 1.0 header or a zero offset.
    fvars: Option<&'a [u8]>,
}

pub const LOOKUP_IGNORE_BASE: u16 = 0x0002;
pub const LOOKUP_IGNORE_LIGATURES: u16 = 0x0004;
pub const LOOKUP_IGNORE_MARKS: u16 = 0x0008;
pub const LOOKUP_RIGHT_TO_LEFT: u16 = 0x0001;
pub const LOOKUP_USE_MARK_FILTERING_SET: u16 = 0x0010;
pub const LOOKUP_MARK_ATTACHMENT_TYPE: u16 = 0xFF00;

impl<'a> LayoutTable<'a> {
    fn parse(data: &'a [u8], ext_kind: u16) -> Option<Self> {
        if u16_at(data, 0)? != 1 {
            return None;
        }
        let fvars = if u16_at(data, 2)? >= 1 { u32_at(data, 10).filter(|&o| o != 0).and_then(|o| data.get(o as usize..)) } else { None };
        Some(LayoutTable {
            data,
            scripts: sub(data, 0, 4)?,
            features: sub(data, 0, 6)?,
            lookups: sub(data, 0, 8)?,
            ext_kind,
            fvars,
        })
    }

    // ------------------------------------------------------------------- FONTS2 (B650): Feature Variations

    /// How many FeatureVariationRecords the table carries (0 without a FeatureVariations table).
    pub fn feature_variation_count(&self) -> usize {
        self.fvars.and_then(|t| u32_at(t, 4)).unwrap_or(0) as usize
    }

    /// The index of the FeatureVariationRecord selected at `coords` — OpenType 1.9, OpenType Layout Common Table
    /// Formats, "FeatureVariations table": the records are tried in order and the FIRST whose ConditionSet is
    /// satisfied applies; `None` when none does (or there is no table). `coords` are the instance's normalized
    /// axis coordinates (the default instance is all zero, and a missing axis reads 0).
    pub fn selected_variation(&self, coords: &[f32]) -> Option<usize> {
        self.selected_variation_in(coords, &Work::new(LAYOUT))
    }

    fn selected_variation_in(&self, coords: &[f32], work: &Work) -> Option<usize> {
        let t = self.fvars?;
        if u16_at(t, 0)? != 1 {
            return None;
        }
        let n = u32_at(t, 4)? as usize;
        for i in 0..n {
            // A record past the table's end ends the list; the count alone is 32 bits (SR10614).
            let cs = u32_at(t, 8 + 8 * i).filter(|_| work.take(4))? as usize;
            // A zero (null) ConditionSet offset is a record that applies unconditionally.
            if cs == 0 || t.get(cs..).is_some_and(|c| condition_set_ok(c, coords, work)) {
                return Some(i);
            }
        }
        None
    }

    /// The FeatureTableSubstitution table of the record selected at `coords`.
    fn feature_substitution(&self, coords: &[f32], work: &Work) -> Option<&'a [u8]> {
        let t = self.fvars?;
        let i = self.selected_variation_in(coords, work)?;
        let off = u32_at(t, 12 + 8 * i)? as usize;
        let s = t.get(off..)?;
        (u16_at(s, 0)? == 1).then_some(s)
    }

    /// The Feature table (featureParams, lookupIndexCount, lookupListIndices) for FeatureList index `fi`: the
    /// alternate from `subst` (a FeatureTableSubstitution: substitutionCount, then records of featureIndex and an
    /// Offset32 to the alternate Feature table, from the substitution table's start) when it lists `fi`, else the
    /// FeatureList's own.
    fn feature_table(&self, fi: u16, subst: Option<&'a [u8]>, work: &Work) -> Option<&'a [u8]> {
        if let Some(s) = subst {
            let n = u16_at(s, 4).unwrap_or(0) as usize;
            for k in 0..n {
                if !work.take(1) {
                    return None;
                }
                let rec = 6 + 6 * k;
                if u16_at(s, rec) == Some(fi) {
                    if let Some(alt) = u32_at(s, rec + 2).and_then(|o| s.get(o as usize..)) {
                        return Some(alt);
                    }
                }
            }
        }
        sub(self.features, 0, 2 + 6 * fi as usize + 4)
    }

    /// The lookup indices of a Feature table, each once.
    fn feature_lookup_indices(f: &[u8], seen: &mut Ids, out: &mut Vec<u16>, work: &Work) {
        let cnt = u16_at(f, 2).unwrap_or(0) as usize;
        for l in (0..cnt).map_while(|k| u16_at(f, 4 + 2 * k).filter(|_| work.take(4))) {
            if seen.insert(l) {
                out.push(l);
            }
        }
    }

    /// The feature indices of LangSys `ls` (the required one last) whose tag is `want`ed, given once each to `f` with its table.
    fn features_of(&self, ls: &[u8], subst: Option<&'a [u8]>, once: &mut Ids, work: &Work, want: impl Fn(&[u8]) -> bool, mut f: impl FnMut(Option<&'a [u8]>)) {
        let req = u16_at(ls, 2).unwrap_or(0xFFFF);
        let n = u16_at(ls, 4).unwrap_or(0) as usize;
        let nf = u16_at(self.features, 0).unwrap_or(0);
        let idxs = (0..n).map_while(|i| u16_at(ls, 6 + 2 * i)).chain((req != 0xFFFF).then_some(req));
        for fi in idxs {
            if !work.take(1) {
                return;
            }
            let rec = 2 + 6 * fi as usize;
            if fi < nf && self.features.get(rec..rec + 4).is_some_and(&want) && once.insert(fi) {
                f(self.feature_table(fi, subst, work));
            }
        }
    }

    pub fn raw(&self) -> &'a [u8] {
        self.data
    }

    fn find_script(&self, tag: Tag) -> Option<&'a [u8]> {
        let n = u16_at(self.scripts, 0)? as usize;
        for i in 0..n {
            let rec = 2 + 6 * i;
            if self.scripts.get(rec..rec + 4)? == tag {
                return sub(self.scripts, 0, rec + 4);
            }
        }
        None
    }

    /// Script tags present.
    pub fn script_tags(&self) -> Vec<Tag> {
        let n = u16_at(self.scripts, 0).unwrap_or(0) as usize;
        (0..n)
            .filter_map(|i| {
                let s = self.scripts.get(2 + 6 * i..6 + 6 * i)?;
                Some([s[0], s[1], s[2], s[3]])
            })
            .collect()
    }

    /// The lookup indices the given features select for `script` (default language system), sorted and
    /// de-duplicated — the order in which a shaper applies them. Falls back to `DFLT`, `dflt`, then `latn`.
    pub fn lookups_for(&self, script: Tag, features: &[Tag]) -> Vec<u16> {
        let mut out = Vec::new();
        let s = self
            .find_script(script)
            .or_else(|| self.find_script(*b"DFLT"))
            .or_else(|| self.find_script(*b"dflt"))
            .or_else(|| self.find_script(*b"latn"));
        let Some(s) = s else { return out };
        let Some(ls) = sub(s, 0, 0) else { return out };
        let work = Work::new(LAYOUT);
        let subst = self.feature_substitution(&[], &work); // FONTS2: the default instance's substitutions, if any apply at 0
        let mut seen = Ids::new();
        self.features_of(ls, subst, &mut Ids::new(), &work, |tag| features.iter().any(|t| t == tag), |f| {
            if let Some(f) = f {
                Self::feature_lookup_indices(f, &mut seen, &mut out, &work);
            }
        });
        out.sort_unstable();
        out
    }

    /// The LangSys (default language) for the first of `scripts` present, falling back to `DFLT`, `dflt`, `latn`.
    fn lang_sys(&self, scripts: &[Tag]) -> Option<&'a [u8]> {
        let s = scripts
            .iter()
            .find_map(|&t| self.find_script(t))
            .or_else(|| self.find_script(*b"DFLT"))
            .or_else(|| self.find_script(*b"dflt"))
            .or_else(|| self.find_script(*b"latn"))?;
        sub(s, 0, 0)
    }

    /// Whether any of `scripts` is present (no fallback).
    pub fn has_script(&self, scripts: &[Tag]) -> bool {
        scripts.iter().any(|&t| self.find_script(t).is_some())
    }

    /// The lookup indices of `feature` in the default LangSys of the first matching script (None if the feature is
    /// not in that LangSys). The required feature counts under its own tag. The default instance's view.
    pub fn feature_lookups(&self, scripts: &[Tag], feature: Tag) -> Option<Vec<u16>> {
        self.feature_lookups_at(scripts, feature, &[])
    }

    /// FONTS2 (B650): [`LayoutTable::feature_lookups`] at an instance — a FeatureVariationRecord whose conditions
    /// hold at `coords` replaces the Feature tables its FeatureTableSubstitution names (Inter's `opsz`-conditional
    /// alternates are this mechanism), so the lookups come from the alternate Feature table.
    pub fn feature_lookups_at(&self, scripts: &[Tag], feature: Tag, coords: &[f32]) -> Option<Vec<u16>> {
        let work = Work::new(LAYOUT);
        self.select(scripts, coords, &work)?.lookups(feature, &work)
    }

    /// The language system `scripts` resolve to at `coords`: found once, asked for every feature of a shaping plan.
    pub(crate) fn select(&self, scripts: &[Tag], coords: &[f32], work: &Work) -> Option<Selected<'a>> {
        if !work.take((scripts.len() + 3) * u16_at(self.scripts, 0).unwrap_or(0) as usize) {
            return None;
        }
        Some(Selected { table: *self, ls: self.lang_sys(scripts)?, subst: self.feature_substitution(coords, work) })
    }

    /// `hb_ot_layout_collect_lookups` semantics: every lookup of `features` (all features when `None`, the
    /// required feature included) in the default and every named LangSys of each of `scripts` present in the
    /// table — no fallback script. Sorted, de-duplicated.
    pub fn collect_lookups(&self, scripts: &[Tag], features: Option<&[Tag]>) -> Vec<u16> {
        self.collect_lookups_in(scripts, features, &Work::new(LAYOUT))
    }

    pub(crate) fn collect_lookups_in(&self, scripts: &[Tag], features: Option<&[Tag]>, work: &Work) -> Vec<u16> {
        let mut out = Vec::new();
        let (mut once, mut seen) = (Ids::new(), Ids::new());
        let subst = self.feature_substitution(&[], work); // FONTS2: the default instance
        for &t in scripts {
            if !work.take(u16_at(self.scripts, 0).unwrap_or(0) as usize) {
                break;
            }
            let Some(s) = self.find_script(t) else { continue };
            // The default LangSys (byte 0), then the named ones (tag, offset).
            let nl = u16_at(s, 2).unwrap_or(0) as usize;
            for at in core::iter::once(0).chain((0..nl).map(|i| 8 + 6 * i)) {
                if !work.take(1) {
                    break;
                }
                let Some(ls) = sub(s, 0, at) else { continue };
                self.features_of(ls, subst, &mut once, work, |tag| features.is_none_or(|fs| fs.iter().any(|f| f == tag)), |f| {
                    if let Some(f) = f {
                        Self::feature_lookup_indices(f, &mut seen, &mut out, work);
                    }
                });
            }
        }
        out.sort_unstable();
        out
    }

    pub fn lookup_count(&self) -> usize {
        u16_at(self.lookups, 0).unwrap_or(0) as usize
    }

    pub fn lookup(&self, i: u16) -> Option<Lookup<'a>> {
        self.lookup_in(i, &Work::new(LAYOUT))
    }

    pub(crate) fn lookup_in(&self, i: u16, work: &Work) -> Option<Lookup<'a>> {
        // Paid before the index is looked at: a list may name lookups that are not there.
        if !work.take(LIST) || i as usize >= self.lookup_count() {
            return None;
        }
        let l = sub(self.lookups, 0, 2 + 2 * i as usize)?;
        let mut kind = u16_at(l, 0)?;
        let is_ext = kind == self.ext_kind;
        let flag = u16_at(l, 2)?;
        let n = u16_at(l, 4)? as usize;
        let mark_set = if flag & LOOKUP_USE_MARK_FILTERING_SET != 0 { u16_at(l, 6 + 2 * n).unwrap_or(0) } else { 0 };
        let n = n.min(l.len().saturating_sub(6) / 2); // the offsets that are there
        if !work.take_each(n, 2) {
            return None;
        }
        let mut subtables = Vec::with_capacity(n);
        for k in 0..n {
            let Some(st) = sub(l, 0, 6 + 2 * k) else { continue };
            if is_ext {
                // Extension: format 1, extensionLookupType, Offset32 from the extension subtable.
                if u16_at(st, 0)? != 1 {
                    continue;
                }
                let real = u16_at(st, 2)?;
                let off = u32_at(st, 4)? as usize;
                let Some(t) = st.get(off..) else { continue };
                kind = real;
                subtables.push(t);
            } else {
                subtables.push(st);
            }
        }
        Some(Lookup { kind, flag, mark_set, subtables })
    }
}

/// A table's language system and feature substitution, chosen for one plan ([`LayoutTable::select`]).
pub(crate) struct Selected<'a> {
    table: LayoutTable<'a>,
    ls: &'a [u8],
    subst: Option<&'a [u8]>,
}

impl Selected<'_> {
    /// The lookups of `feature`, each once, in the order the font names them; `None` when the language has no such feature.
    pub fn lookups(&self, feature: Tag, work: &Work) -> Option<Vec<u16>> {
        let (mut found, mut out, mut seen) = (false, Vec::new(), Ids::new());
        self.table.features_of(self.ls, self.subst, &mut Ids::new(), work, |tag| tag == feature, |f| {
            found = true;
            if let Some(f) = f {
                LayoutTable::feature_lookup_indices(f, &mut seen, &mut out, work);
            }
        });
        found.then_some(out)
    }
}

/// FONTS2 (B650): a ConditionSet (conditionCount, Offset32 conditionOffsets from the set's start) holds at `coords`
/// when EVERY condition does; an empty set always holds. Condition format 1 (OpenType 1.9, "Condition Table Format
/// 1: Font Variation Axis Range"): axisIndex, filterRangeMinValue, filterRangeMaxValue (F2Dot14), satisfied when
/// min <= coord <= max. A format this reader does not know (1.9.1's 2–5) is not satisfied, HarfBuzz's reading of an
/// unknown condition.
fn condition_set_ok(cs: &[u8], coords: &[f32], work: &Work) -> bool {
    let Some(n) = u16_at(cs, 0) else { return false };
    for k in 0..n as usize {
        if !work.take(TRY) {
            return false;
        }
        let Some(c) = u32_at(cs, 2 + 4 * k).and_then(|o| cs.get(o as usize..)) else { return false };
        let ok = match u16_at(c, 0) {
            Some(1) => match (u16_at(c, 2), i16_at(c, 4), i16_at(c, 6)) {
                (Some(axis), Some(lo), Some(hi)) => {
                    let v = coords.get(axis as usize).copied().unwrap_or(0.0);
                    let (lo, hi) = (lo as f32 / 16384.0, hi as f32 / 16384.0);
                    lo <= v && v <= hi
                }
                _ => false,
            },
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

/// FONTS2 (B650): a complete synthetic GSUB 1.1 table, the Feature Variations reader's CONTROL — the tree's
/// vendored faces carry no FeatureVariations (Inter 4.1's GSUB is 1.0), so the host test and the kernel fixture
/// prove the reader on this: script `DFLT`, one feature `ss01` → lookup 0 (two type-1 single substitutions,
/// delta +1 and +2, coverage glyph 1), one FeatureVariationRecord whose ConditionSet is axis 0 in [0.5, 1.0] and
/// whose FeatureTableSubstitution replaces feature 0 with an alternate naming lookup 1. So `ss01` is lookup 0 at
/// the default instance and lookup 1 at coordinate 0.5 and above. Built and parsed back independently by a script
/// (docs/dev/evidence/fonts2/probe.py) before being typed here.
pub const FEATURE_VARIATIONS_PROBE: &[u8] = &[
    0x00, 0x01, 0x00, 0x01, 0x00, 0x0E, 0x00, 0x22, 0x00, 0x30, 0x00, 0x00, 0x00, 0x5E, 0x00, 0x01,
    0x44, 0x46, 0x4C, 0x54, 0x00, 0x08, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0x00, 0x01,
    0x00, 0x00, 0x00, 0x01, 0x73, 0x73, 0x30, 0x31, 0x00, 0x08, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00,
    0x00, 0x02, 0x00, 0x06, 0x00, 0x1A, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x08, 0x00, 0x01,
    0x00, 0x06, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
    0x00, 0x08, 0x00, 0x01, 0x00, 0x06, 0x00, 0x02, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x1E, 0x00, 0x01,
    0x00, 0x00, 0x00, 0x06, 0x00, 0x01, 0x00, 0x00, 0x20, 0x00, 0x40, 0x00, 0x00, 0x01, 0x00, 0x00,
    0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01,
];

#[derive(Clone, Copy, Debug)]
pub struct Gsub<'a>(pub LayoutTable<'a>);
#[derive(Clone, Copy, Debug)]
pub struct Gpos<'a>(pub LayoutTable<'a>);

impl<'a> Gsub<'a> {
    pub fn parse(d: &'a [u8]) -> Option<Self> {
        LayoutTable::parse(d, 7).map(Gsub)
    }
}
impl<'a> Gpos<'a> {
    pub fn parse(d: &'a [u8]) -> Option<Self> {
        LayoutTable::parse(d, 9).map(Gpos)
    }
}

/// GSUB lookup type 1 — single substitution.
pub fn single_subst(st: &[u8], gid: u16) -> Option<u16> {
    let cov = sub(st, 0, 2)?;
    let ci = coverage_index(cov, gid)?;
    match u16_at(st, 0)? {
        1 => Some(gid.wrapping_add(i16_at(st, 4)? as u16)),
        2 => {
            let n = u16_at(st, 4)?;
            if ci >= n {
                return None;
            }
            u16_at(st, 6 + 2 * ci as usize)
        }
        _ => None,
    }
}

/// GSUB lookup type 4 — ligature substitution. `next(k)` yields the k-th following (non-skipped) glyph.
/// Returns (ligature glyph, number of components consumed including the first).
pub fn ligature_subst(st: &[u8], gid: u16, next: impl Fn(usize) -> Option<u16>) -> Option<(u16, usize)> {
    if u16_at(st, 0)? != 1 {
        return None;
    }
    let cov = sub(st, 0, 2)?;
    let ci = coverage_index(cov, gid)?;
    let nsets = u16_at(st, 4)?;
    if ci >= nsets {
        return None;
    }
    let set = sub(st, 0, 6 + 2 * ci as usize)?;
    let nl = u16_at(set, 0)? as usize;
    let work = Work::new(LAYOUT);
    'lig: for k in 0..nl {
        let Some(lig) = sub(set, 0, 2 + 2 * k) else { continue };
        let Some(lg) = u16_at(lig, 0) else { continue };
        let Some(cc) = u16_at(lig, 2) else { continue };
        if cc == 0 {
            continue;
        }
        for j in 1..cc as usize {
            let Some(want) = u16_at(lig, 4 + 2 * (j - 1)) else { continue 'lig };
            if !work.take(1) || next(j) != Some(want) {
                continue 'lig;
            }
        }
        return Some((lg, cc as usize));
    }
    None
}

/// A decoded ValueRecord (device tables ignored: no hinting).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Value {
    pub x_placement: i16,
    pub y_placement: i16,
    pub x_advance: i16,
    pub y_advance: i16,
}

pub(crate) fn value_size(fmt: u16) -> usize {
    (fmt & 0xFF).count_ones() as usize * 2
}

pub(crate) fn read_value(d: &[u8], off: usize, fmt: u16) -> Option<Value> {
    let mut v = Value::default();
    let mut p = off;
    if fmt & 1 != 0 {
        v.x_placement = i16_at(d, p)?;
        p += 2;
    }
    if fmt & 2 != 0 {
        v.y_placement = i16_at(d, p)?;
        p += 2;
    }
    if fmt & 4 != 0 {
        v.x_advance = i16_at(d, p)?;
        p += 2;
    }
    if fmt & 8 != 0 {
        v.y_advance = i16_at(d, p)?;
    }
    Some(v)
}

/// FONTSCRAFT (B640): a ValueRecord with its Device / VariationIndex deltas for `font`'s instance added (each
/// rounded to the unit, as HarfBuzz does). Device offsets are from `base` (the PairPos / SinglePos subtable).
pub(crate) fn read_value_var(font: &crate::Font, base: &[u8], off: usize, fmt: u16, work: &Work) -> Option<Value> {
    let mut v = read_value(base, off, fmt)?;
    if fmt & 0xF0 == 0 || !font.is_instanced() {
        return Some(v);
    }
    let mut p = off + value_size(fmt & 0x0F);
    for bit in [0x10u16, 0x20, 0x40, 0x80] {
        if fmt & bit == 0 {
            continue;
        }
        let o = u16_at(base, p)? as usize;
        p += 2;
        if o == 0 {
            continue;
        }
        let Some(dev) = base.get(o..) else { continue };
        let d = crate::fmath::round(font.device_delta_in(dev, work)) as i32;
        let f = match bit {
            0x10 => &mut v.x_placement,
            0x20 => &mut v.y_placement,
            0x40 => &mut v.x_advance,
            _ => &mut v.y_advance,
        };
        *f = (*f as i32).saturating_add(d).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
    }
    Some(v)
}

/// Where the two ValueRecords of the pair (`first`, `second`) sit in PairPos subtable `st`: (offset of record 1,
/// offset of record 2, valueFormat1, valueFormat2), offsets from `st`.
fn pair_records(st: &[u8], first: u16, second: u16) -> Option<(usize, usize, u16, u16)> {
    let cov = sub(st, 0, 2)?;
    let ci = coverage_index(cov, first)?;
    let vf1 = u16_at(st, 4)?;
    let vf2 = u16_at(st, 6)?;
    let (s1, s2) = (value_size(vf1), value_size(vf2));
    match u16_at(st, 0)? {
        1 => {
            let n = u16_at(st, 8)?;
            if ci >= n {
                return None;
            }
            let pso = u16_at(st, 10 + 2 * ci as usize)? as usize;
            let ps = st.get(pso..)?;
            let cnt = u16_at(ps, 0)? as usize;
            let rec = 2 + s1 + s2;
            let (mut lo, mut hi) = (0usize, cnt);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let b = 2 + rec * mid;
                let g = u16_at(ps, b)?;
                if g < second {
                    lo = mid + 1;
                } else if g > second {
                    hi = mid;
                } else {
                    return Some((pso + b + 2, pso + b + 2 + s1, vf1, vf2));
                }
            }
            None
        }
        2 => {
            let cd1 = sub(st, 0, 8)?;
            let cd2 = sub(st, 0, 10)?;
            let n1 = u16_at(st, 12)?;
            let n2 = u16_at(st, 14)?;
            let c1 = class_of(cd1, first);
            let c2 = class_of(cd2, second);
            if c1 >= n1 || c2 >= n2 {
                return None;
            }
            let rec = s1 + s2;
            let b = 16 + (c1 as usize * n2 as usize + c2 as usize) * rec;
            Some((b, b + s1, vf1, vf2))
        }
        _ => None,
    }
}

/// GPOS lookup type 2 — pair adjustment. Returns (value for first, value for second, second has a record).
pub fn pair_adjust(st: &[u8], first: u16, second: u16) -> Option<(Value, Value, bool)> {
    let (o1, o2, vf1, vf2) = pair_records(st, first, second)?;
    Some((read_value(st, o1, vf1)?, read_value(st, o2, vf2)?, vf2 != 0))
}

/// [`pair_adjust`] at `font`'s variation instance (VariationIndex device deltas added).
pub fn pair_adjust_var(font: &crate::Font, st: &[u8], first: u16, second: u16) -> Option<(Value, Value, bool)> {
    pair_adjust_in(font, st, first, second, &Work::new(LAYOUT))
}

pub(crate) fn pair_adjust_in(font: &crate::Font, st: &[u8], first: u16, second: u16, work: &Work) -> Option<(Value, Value, bool)> {
    let (o1, o2, vf1, vf2) = pair_records(st, first, second)?;
    Some((read_value_var(font, st, o1, vf1, work)?, read_value_var(font, st, o2, vf2, work)?, vf2 != 0))
}

/// `GDEF`: glyph classes (1 base, 2 ligature, 3 mark, 4 component), mark attachment classes and (v1.2+) mark
/// glyph sets.
#[derive(Clone, Copy, Debug)]
pub struct Gdef<'a> {
    glyph_classes: Option<&'a [u8]>,
    mark_attach: Option<&'a [u8]>,
    mark_sets: Option<&'a [u8]>,
}

impl<'a> Gdef<'a> {
    pub fn parse(d: &'a [u8]) -> Option<Self> {
        if u16_at(d, 0)? != 1 {
            return None;
        }
        let minor = u16_at(d, 2)?;
        let mark_sets = if minor >= 2 { sub(d, 0, 12) } else { None };
        Some(Gdef { glyph_classes: sub(d, 0, 4), mark_attach: sub(d, 0, 10), mark_sets })
    }
    pub fn has_glyph_classes(&self) -> bool {
        self.glyph_classes.is_some()
    }
    pub fn glyph_class(&self, gid: u16) -> u16 {
        self.glyph_classes.map_or(0, |c| class_of(c, gid))
    }
    pub fn mark_attach_class(&self, gid: u16) -> u16 {
        self.mark_attach.map_or(0, |c| class_of(c, gid))
    }
    /// Whether mark glyph set `set` (MarkGlyphSetsDef) covers `gid`.
    pub fn mark_set_covers(&self, set: u16, gid: u16) -> bool {
        let Some(m) = self.mark_sets else { return false };
        if u16_at(m, 0) != Some(1) {
            return false;
        }
        let n = u16_at(m, 2).unwrap_or(0);
        if set >= n {
            return false;
        }
        let Some(off) = u32_at(m, 4 + 4 * set as usize) else { return false };
        m.get(off as usize..).and_then(|c| coverage_index(c, gid)).is_some()
    }
    /// Whether a lookup with `flag` skips `gid`.
    pub fn skips(&self, flag: u16, gid: u16) -> bool {
        match self.glyph_class(gid) {
            1 => flag & LOOKUP_IGNORE_BASE != 0,
            2 => flag & LOOKUP_IGNORE_LIGATURES != 0,
            3 => flag & LOOKUP_IGNORE_MARKS != 0,
            _ => false,
        }
    }
}

/// The legacy `kern` table, horizontal format-0 subtables only.
#[derive(Clone, Copy, Debug)]
pub struct Kern<'a> {
    data: &'a [u8],
    apple: bool,
}

impl<'a> Kern<'a> {
    pub fn parse(d: &'a [u8]) -> Option<Self> {
        let v = u16_at(d, 0)?;
        if v == 0 {
            Some(Kern { data: d, apple: false })
        } else if u32_at(d, 0)? == 0x0001_0000 {
            Some(Kern { data: d, apple: true })
        } else {
            None
        }
    }

    /// Format-0 subtables as (pairs data, pair count).
    pub(crate) fn subtables(&self) -> Vec<(&'a [u8], usize)> {
        let mut out = Vec::new();
        let d = self.data;
        let (n, mut off) = if self.apple {
            (u32_at(d, 4).unwrap_or(0) as usize, 8usize)
        } else {
            (u16_at(d, 2).unwrap_or(0) as usize, 4usize)
        };
        for _ in 0..n.min(64) {
            let (len, fmt, horizontal, cross, hdr) = if self.apple {
                let Some(len) = u32_at(d, off) else { break };
                let Some(cov) = u16_at(d, off + 4) else { break };
                (len as usize, cov & 0xFF, cov & 0x8000 == 0, cov & 0x4000 != 0, 8usize)
            } else {
                let Some(len) = u16_at(d, off + 2) else { break };
                let Some(cov) = u16_at(d, off + 4) else { break };
                (len as usize, cov >> 8, cov & 1 != 0, cov & 4 != 0, 6usize)
            };
            let np = u16_at(d, off + hdr).unwrap_or(0) as usize;
            // A big format-0 subtable overflows the 16-bit length field; trust nPairs instead.
            let len = if fmt == 0 { len.max(hdr + 8 + 6 * np) } else { len };
            if fmt == 0 && horizontal && !cross {
                {
                    if let Some(p) = d.get(off + hdr + 8..) {
                        out.push((p, np));
                    }
                }
            }
            if len == 0 {
                break;
            }
            off = off.saturating_add(len);
        }
        out
    }

    /// Kerning between a glyph pair (font units), summed over subtables.
    pub fn pair(&self, left: u16, right: u16) -> i16 {
        Self::pair_in(&self.subtables(), left, right)
    }

    /// [`Kern::pair`] over the `subtables` read once.
    pub(crate) fn pair_in(subtables: &[(&[u8], usize)], left: u16, right: u16) -> i16 {
        let key = ((left as u32) << 16) | right as u32;
        let mut total: i32 = 0;
        for &(p, n) in subtables {
            let (mut lo, mut hi) = (0usize, n);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let Some(k) = u32_at(p, 6 * mid) else { break };
                if k < key {
                    lo = mid + 1;
                } else if k > key {
                    hi = mid;
                } else {
                    total += i16_at(p, 6 * mid + 4).unwrap_or(0) as i32;
                    break;
                }
            }
        }
        total.clamp(i16::MIN as i32, i16::MAX as i32) as i16
    }

    pub fn pair_count(&self) -> usize {
        self.subtables().iter().map(|s| s.1).sum()
    }
}
