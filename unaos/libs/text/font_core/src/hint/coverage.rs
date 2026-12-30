//! The OpenType-feature side of the auto-hinter's style coverage — what FreeType gets from HarfBuzz
//! (`afshaper.c`: `hb_ot_layout_collect_lookups`, `hb_ot_layout_lookup_collect_glyphs`,
//! `hb_ot_layout_lookup_would_substitute`, and shaping a blue character with a style's feature), done on
//! font_core's own GSUB/GPOS readers:
//!
//! - [`gsub_outputs`]: every glyph a set of GSUB lookups can produce (types 1–4, 8; contextual 5/6 through the
//!   lookups they call, recursively);
//! - `gsub_closure_in`: every glyph GSUB lookups can make of the glyphs of a set (`hb_ot_layout_lookups_substitute_closure`);
//! - `substitutes_in`: what the single and alternate substitutions make of each glyph (FreeType's `afgsub.c`);
//! - [`gpos_inputs`]: every glyph a set of GPOS lookups positions (the first coverage, pair second glyphs, mark
//!   and base coverages);
//! - [`would_substitute`]: whether a lookup replaces a single glyph on its own;
//! - [`apply_single`]: one glyph through a feature's lookups (single, first alternate, multiple), the glyph a
//!   feature style measures its blue zones on.
//!
//! Tables may share bytes, so each walk pays for what it reads from a [`Work`]; a spent one ends it (LEDGER SR10616).

use crate::budget::{Ids, Work, CLUSTER, STYLES, SUBSTITUTES};
use crate::layout::{class_of, coverage_index, LayoutTable};
use crate::reader::u16_at;
use alloc::collections::BTreeSet;
use alloc::vec;
use alloc::vec::Vec;

fn sub(d: &[u8], off_at: usize) -> Option<&[u8]> {
    let off = u16_at(d, off_at)? as usize;
    if off == 0 {
        return None;
    }
    d.get(off..)
}

/// The `n` 16-bit words of `d` from `at`, `step` bytes apart, as far as they are there and paid for.
fn words<'a>(d: &'a [u8], at: usize, step: usize, n: u16, work: &'a Work) -> impl Iterator<Item = u16> + 'a {
    (0..n as usize).map_while(move |i| u16_at(d, at + step * i).filter(|_| work.take(1)))
}

fn put(out: &mut Ids, glyphs: impl Iterator<Item = u16>) {
    for g in glyphs {
        out.insert(g);
    }
}

/// Every glyph id a Coverage table lists, `delta` added.
fn coverage_glyphs(cov: &[u8], delta: u16, out: &mut Ids, work: &Work) {
    match u16_at(cov, 0) {
        Some(1) => put(out, words(cov, 4, 2, u16_at(cov, 2).unwrap_or(0), work).map(|g| g.wrapping_add(delta))),
        Some(2) => {
            let n = u16_at(cov, 2).unwrap_or(0) as usize;
            for i in 0..n {
                let (Some(s), Some(e)) = (u16_at(cov, 4 + 6 * i), u16_at(cov, 6 + 6 * i)) else { break };
                if !work.take(1) {
                    break;
                }
                if e >= s && e - s < 0x8000 && work.take((e - s) as usize) {
                    put(out, (s..=e).map(|g| g.wrapping_add(delta)));
                }
            }
        }
        _ => {}
    }
}

/// Every glyph a ClassDef table assigns to a non-zero class.
fn classdef_glyphs(cd: &[u8], out: &mut Ids, work: &Work) {
    match u16_at(cd, 0) {
        Some(1) => {
            let start = u16_at(cd, 2).unwrap_or(0);
            for (i, c) in words(cd, 6, 2, u16_at(cd, 4).unwrap_or(0), work).enumerate() {
                if c != 0 {
                    out.insert(start.wrapping_add(i as u16));
                }
            }
        }
        Some(2) => {
            let n = u16_at(cd, 2).unwrap_or(0) as usize;
            for i in 0..n {
                let (Some(s), Some(e), Some(c)) = (u16_at(cd, 4 + 6 * i), u16_at(cd, 6 + 6 * i), u16_at(cd, 8 + 6 * i)) else { break };
                if !work.take(1) {
                    break;
                }
                if c != 0 && e >= s && e - s < 0x8000 && work.take((e - s) as usize) {
                    put(out, s..=e);
                }
            }
        }
        _ => {}
    }
}

/// The lookups a contextual (GSUB 5/6, GPOS 7/8) subtable calls, those not `seen` yet put on the `stack`.
fn nested_lookups(st: &[u8], chained: bool, seen: &mut Ids, stack: &mut Vec<u16>, work: &Work) {
    let mut recs = |d: &[u8], at: usize, n: u16| stack.extend(words(d, at + 2, 4, n, work).filter(|&l| seen.insert(l)));
    match u16_at(st, 0) {
        Some(f @ (1 | 2)) => {
            // (Chain)SubRuleSet / SubClassSet arrays, each rule ending in its lookup records
            let n = u16_at(st, if f == 1 { 4 } else if chained { 10 } else { 6 }).unwrap_or(0) as usize;
            let base = if f == 1 { 6 } else if chained { 12 } else { 8 };
            for i in 0..n {
                let Some(set) = sub(st, base + 2 * i) else { continue };
                let nr = u16_at(set, 0).unwrap_or(0) as usize;
                for r in 0..nr {
                    if !work.take(1) {
                        return;
                    }
                    let Some(rule) = sub(set, 2 + 2 * r) else { continue };
                    if chained {
                        let bt = u16_at(rule, 0).unwrap_or(0) as usize;
                        let mut p = 2 + 2 * bt;
                        let inp = u16_at(rule, p).unwrap_or(0) as usize;
                        p += 2 + 2 * inp.saturating_sub(1);
                        let la = u16_at(rule, p).unwrap_or(0) as usize;
                        p += 2 + 2 * la;
                        let nl = u16_at(rule, p).unwrap_or(0);
                        recs(rule, p + 2, nl);
                    } else {
                        let inp = u16_at(rule, 0).unwrap_or(0) as usize;
                        let nl = u16_at(rule, 2).unwrap_or(0);
                        recs(rule, 4 + 2 * inp.saturating_sub(1), nl);
                    }
                }
            }
        }
        Some(3) => {
            if chained {
                let bt = u16_at(st, 2).unwrap_or(0) as usize;
                let mut p = 4 + 2 * bt;
                let inp = u16_at(st, p).unwrap_or(0) as usize;
                p += 2 + 2 * inp;
                let la = u16_at(st, p).unwrap_or(0) as usize;
                p += 2 + 2 * la;
                let nl = u16_at(st, p).unwrap_or(0);
                recs(st, p + 2, nl);
            } else {
                let inp = u16_at(st, 2).unwrap_or(0) as usize;
                let nl = u16_at(st, 4).unwrap_or(0);
                recs(st, 6 + 2 * inp, nl);
            }
        }
        _ => {}
    }
}

/// `hb_ot_layout_lookup_collect_glyphs(…, glyphs_output)` over GSUB `lookups`.
pub fn gsub_outputs(t: &LayoutTable, lookups: &[u16]) -> BTreeSet<u16> {
    gsub_outputs_in(t, lookups, &Work::new(STYLES)).sorted().into_iter().collect()
}

pub(crate) fn gsub_outputs_in(t: &LayoutTable, lookups: &[u16], work: &Work) -> Ids {
    let mut out = Ids::new();
    let mut seen = Ids::new();
    let mut stack: Vec<u16> = lookups.iter().copied().filter(|&l| seen.insert(l)).collect();
    while let Some(li) = stack.pop() {
        let Some(l) = t.lookup_in(li, work) else { continue };
        for st in &l.subtables {
            match l.kind {
                1 => {
                    let Some(cov) = sub(st, 2) else { continue };
                    match u16_at(st, 0) {
                        Some(1) => {
                            coverage_glyphs(cov, u16_at(st, 4).unwrap_or(0), &mut out, work);
                        }
                        Some(2) => put(&mut out, words(st, 6, 2, u16_at(st, 4).unwrap_or(0), work)),
                        _ => {}
                    }
                }
                2 | 3 => {
                    let n = u16_at(st, 4).unwrap_or(0) as usize;
                    for i in 0..n {
                        if !work.take(1) {
                            break;
                        }
                        let Some(seq) = sub(st, 6 + 2 * i) else { continue };
                        put(&mut out, words(seq, 2, 2, u16_at(seq, 0).unwrap_or(0), work));
                    }
                }
                4 => {
                    let n = u16_at(st, 4).unwrap_or(0) as usize;
                    for i in 0..n {
                        if !work.take(1) {
                            break;
                        }
                        let Some(set) = sub(st, 6 + 2 * i) else { continue };
                        // An offset of 0 is no ligature.
                        let ligs = words(set, 2, 2, u16_at(set, 0).unwrap_or(0), work);
                        put(&mut out, ligs.filter(|&o| o != 0).filter_map(|o| u16_at(set, o as usize)));
                    }
                }
                5 | 6 => nested_lookups(st, l.kind == 6, &mut seen, &mut stack, work),
                8 => {
                    let bt = u16_at(st, 4).unwrap_or(0) as usize;
                    let la = u16_at(st, 6 + 2 * bt).unwrap_or(0) as usize;
                    let p = 8 + 2 * bt + 2 * la;
                    put(&mut out, words(st, p + 2, 2, u16_at(st, p).unwrap_or(0), work));
                }
                _ => {}
            }
        }
    }
    out
}

/// (index, glyph) of every glyph a Coverage table lists.
fn covered<'a>(cov: &'a [u8], work: &'a Work) -> impl Iterator<Item = (u16, u16)> + 'a {
    let ranges = u16_at(cov, 0) == Some(2);
    words(cov, 4, if ranges { 6 } else { 2 }, u16_at(cov, 2).unwrap_or(0), work).enumerate().flat_map(move |(i, s)| {
        let (at, e) = if ranges { (u16_at(cov, 8 + 6 * i).unwrap_or(0), u16_at(cov, 6 + 6 * i).unwrap_or(0)) } else { (i as u16, s) };
        let there = e >= s && work.take((e - s) as usize);
        (s..=e).filter(move |_| there).map(move |g| (at.wrapping_add(g - s), g))
    })
}

/// How deep contextual lookups may call each other in a closure, and how often it goes over all lookups (HarfBuzz stops too).
const NEST: usize = 8;
const ROUNDS: usize = 12;

/// Every glyph that `lookups` can make of the glyphs in `set`, over and over, joins it.
pub(crate) fn gsub_closure_in(t: &LayoutTable, lookups: &[u16], set: &mut Ids, work: &Work) {
    for _ in 0..ROUNDS {
        let before = set.len();
        for &l in lookups {
            Closure { t, work }.lookup(l, set, None, NEST);
        }
        if set.len() == before || work.spent() {
            break;
        }
    }
}

struct Closure<'a> {
    t: &'a LayoutTable<'a>,
    work: &'a Work,
}

impl Closure<'_> {
    /// One lookup over the glyphs `at` (without it, all of the set); what it gives joins the set. `false` when it may change how
    /// many glyphs there are.
    fn lookup(&self, li: u16, set: &mut Ids, at: Option<&Ids>, depth: usize) -> bool {
        let work = self.work;
        let Some(l) = self.t.lookup_in(li, work) else { return true };
        for st in &l.subtables {
            if matches!(l.kind, 5 | 6) {
                if depth > 0 {
                    self.context(st, l.kind == 6, set, at, depth - 1);
                }
                continue;
            }
            let Some(cov) = sub(st, 2) else { continue };
            let mut base = 6;
            if l.kind == 8 {
                let bt = u16_at(st, 4).unwrap_or(0);
                let la = 6 + 2 * bt as usize;
                let n = u16_at(st, la).unwrap_or(0);
                if !self.all_there(st, 6, bt, set) || !self.all_there(st, la + 2, n, set) {
                    continue;
                }
                base = la + 4 + 2 * n as usize;
            }
            let format = u16_at(st, 0);
            for (i, g) in covered(cov, work) {
                if !set.contains(g) || !at.is_none_or(|a| a.contains(g)) {
                    continue;
                }
                let i = base + 2 * i as usize;
                match (l.kind, format) {
                    (1, Some(1)) => put(set, u16_at(st, 4).map(|d| g.wrapping_add(d)).into_iter()),
                    (1 | 8, _) => put(set, u16_at(st, i).into_iter()),
                    (2 | 3, _) => {
                        let Some(seq) = sub(st, i) else { continue };
                        put(set, words(seq, 2, 2, u16_at(seq, 0).unwrap_or(0), work));
                    }
                    (4, _) => {
                        let Some(ligs) = sub(st, i) else { continue };
                        for o in words(ligs, 2, 2, u16_at(ligs, 0).unwrap_or(0), work).filter(|&o| o != 0) {
                            let Some(lig) = ligs.get(o as usize..) else { continue };
                            let more = u16_at(lig, 2).unwrap_or(0).saturating_sub(1);
                            if words(lig, 4, 2, more, work).all(|c| set.contains(c)) {
                                put(set, u16_at(lig, 0).into_iter());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        matches!(l.kind, 1 | 3 | 8)
    }

    /// The set has a glyph of each of the `n` Coverage tables whose offsets stand at `from`.
    fn all_there(&self, st: &[u8], from: usize, n: u16, set: &Ids) -> bool {
        (0..n as usize).all(|i| sub(st, from + 2 * i).is_some_and(|c| covered(c, self.work).any(|(_, g)| set.contains(g))))
    }

    /// The lookups that a rule calls, `n` records from `from`, each over the glyphs that `place` gives for where it is called, of
    /// `places`; over all when another was called there before, or one that moved what stands there.
    fn calls(&self, d: &[u8], from: usize, n: u16, places: u16, set: &mut Ids, depth: usize, place: &dyn Fn(usize, &Ids) -> Ids) {
        let mut called = Ids::new();
        for r in 0..n as usize {
            let (Some(seq), Some(li)) = (u16_at(d, from + 4 * r), u16_at(d, from + 4 * r + 2)) else { break };
            if seq >= places {
                continue;
            }
            let at = called.insert(seq).then(|| place(seq as usize, set));
            if !self.lookup(li, set, at.as_ref(), depth) {
                put(&mut called, (seq..places).take_while(|_| self.work.take(1)));
            }
        }
    }

    /// A contextual subtable: the calls of every rule whose glyphs can all be there.
    fn context(&self, st: &[u8], chained: bool, set: &mut Ids, at: Option<&Ids>, depth: usize) {
        let work = self.work;
        let word = |d: &[u8], p: usize| u16_at(d, p).unwrap_or(0);
        let first = |cov: &[u8], set: &Ids| -> Vec<(u16, u16)> {
            covered(cov, work).filter(|&(_, g)| set.contains(g) && at.is_none_or(|a| a.contains(g))).collect()
        };
        let ids = |glyphs: &mut dyn Iterator<Item = u16>| {
            let mut out = Ids::new();
            put(&mut out, glyphs);
            out
        };
        let format = word(st, 0);
        if format == 3 {
            // before, input, after: each a count and its Coverage tables; without a chain only the input
            let nb = if chained { word(st, 2) } else { 0 };
            let ni_at = if chained { 4 + 2 * nb as usize } else { 2 };
            let ni = word(st, ni_at);
            let input = ni_at + if chained { 2 } else { 4 };
            let end = input + 2 * ni as usize;
            let na = if chained { word(st, end) } else { 0 };
            let Some(cov) = sub(st, input).filter(|_| ni != 0) else { return };
            let own = first(cov, set);
            if own.is_empty() || !self.all_there(st, 4, nb, set) || !self.all_there(st, input, ni, set) || !self.all_there(st, end + 2, na, set) {
                return;
            }
            let (n, recs) = if chained { (word(st, end + 2 + 2 * na as usize), end + 4 + 2 * na as usize) } else { (word(st, 4), end) };
            self.calls(st, recs, n, ni, set, depth, &|seq, set| match seq {
                0 => ids(&mut own.iter().map(|e| e.1)),
                _ => match sub(st, input + 2 * seq) {
                    Some(c) => ids(&mut covered(c, work).map(|e| e.1).filter(|&g| set.contains(g))),
                    None => Ids::new(),
                },
            });
            return;
        }
        let Some(cov) = sub(st, 2).filter(|_| matches!(format, 1 | 2)) else { return };
        let mut own = first(cov, set);
        if own.is_empty() {
            return;
        }
        // Rules by the first glyph's Coverage index, with glyphs in them, or by its class, with classes in them.
        let classes = |p: usize| sub(st, p).unwrap_or(&[]);
        let defs = if format == 1 { [&[][..]; 3] } else if chained { [classes(4), classes(6), classes(8)] } else { [&[], classes(4), &[]] };
        let mut there = [Ids::new(), Ids::new(), Ids::new()];
        if format == 2 {
            for e in own.iter_mut() {
                e.0 = class_of(defs[1], e.1);
            }
            own.sort_unstable();
            for (d, there) in defs.iter().zip(&mut there) {
                put(there, set.iter().take_while(|_| work.take(1)).map(|g| class_of(d, g)));
            }
        }
        let has = |set: &Ids, k: usize, v: u16| if format == 1 { set.contains(v) } else { there[k].contains(v) };
        let sets = 4 + if format == 1 { 0 } else if chained { 6 } else { 2 };
        for same in own.chunk_by(|a, b| a.0 == b.0) {
            let key = same[0].0;
            if key >= word(st, sets) {
                continue;
            }
            let Some(rules) = sub(st, sets + 2 + 2 * key as usize) else { continue };
            for o in words(rules, 2, 2, word(rules, 0), work).filter(|&o| o != 0) {
                let Some(rule) = rules.get(o as usize..) else { continue };
                let nb = if chained { word(rule, 0) } else { 0 };
                let ni_at = if chained { 2 + 2 * nb as usize } else { 0 };
                let ni = word(rule, ni_at);
                let input = ni_at + if chained { 2 } else { 4 };
                let end = input + 2 * (ni as usize).saturating_sub(1);
                let na = if chained { word(rule, end) } else { 0 };
                let (n, recs) = if chained { (word(rule, end + 2 + 2 * na as usize), end + 4 + 2 * na as usize) } else { (word(rule, 2), end) };
                let fits = |k: usize, from: usize, n: u16| words(rule, from, 2, n, work).all(|v| has(set, k, v));
                if ni == 0 || !fits(0, 2, nb) || !fits(1, input, ni - 1) || !fits(2, end + 2, na) {
                    continue;
                }
                self.calls(rule, recs, n, ni, set, depth, &|seq, set| {
                    let v = word(rule, (input + 2 * seq).saturating_sub(2));
                    match seq {
                        0 => ids(&mut same.iter().map(|e| e.1)),
                        _ if format == 1 => ids(&mut core::iter::once(v)),
                        _ => ids(&mut set.iter().take_while(|_| work.take(1)).filter(|&g| class_of(defs[1], g) == v)),
                    }
                });
            }
        }
    }
}

/// (glyph, what it becomes) of the lookups that are single or alternate substitutions throughout, in their order.
pub(crate) fn substitutes_in(t: &LayoutTable, lookups: &[u16], work: &Work) -> Vec<(u16, u16)> {
    let mut out: Vec<(u16, u16)> = Vec::new();
    for &li in lookups {
        let Some(l) = t.lookup_in(li, work).filter(|l| matches!(l.kind, 1 | 3)) else { continue };
        for st in &l.subtables {
            let Some(cov) = sub(st, 2) else { continue };
            // FreeType 2.15.0 (af_coverage_iterator) stops when it has read the last range, so of that range it takes the first
            // glyph only; the glyphs it leaves out get no accents there, and none here.
            let n = u16_at(cov, 2).unwrap_or(0) as usize;
            let last = if u16_at(cov, 0) == Some(2) { u16_at(cov, (6 * n).saturating_sub(2)) } else { None };
            for (i, g) in covered(cov, work).take_while(|e| last.is_none_or(|l| e.1 <= l)) {
                if out.len() >= SUBSTITUTES {
                    break;
                }
                let i = 6 + 2 * i as usize;
                match (l.kind, u16_at(st, 0)) {
                    (1, Some(1)) => out.extend(u16_at(st, 4).map(|d| (g, g.wrapping_add(d)))),
                    (1, _) => out.extend(u16_at(st, i).map(|s| (g, s))),
                    _ => {
                        let Some(set) = sub(st, i) else { continue };
                        out.extend(words(set, 2, 2, u16_at(set, 0).unwrap_or(0), work).map(|s| (g, s)));
                    }
                }
            }
        }
    }
    out.truncate(SUBSTITUTES);
    out
}

/// The glyphs that `pairs` begin with, once each, in the order of FreeType's hash table (`fthash.c`): of two accented letters
/// that share a substitute the first in this order gives it its accents.
pub(crate) fn hash_order(pairs: &[(u16, u16)], work: &Work) -> Vec<u16> {
    const FREE: u32 = u32::MAX;
    let place = |table: &mut [u32], key: u32| -> bool {
        let hash = key.to_le_bytes().iter().fold(0usize, |h, &b| h * 31 + b as usize);
        let mut at = hash % table.len();
        while table[at] != FREE && table[at] != key {
            if !work.take(1) {
                return false;
            }
            at = at.checked_sub(1).unwrap_or(table.len() - 1);
        }
        core::mem::replace(&mut table[at], key) == FREE
    };
    let mut table = vec![FREE; 241];
    let mut used = 0;
    let mut times = alloc::collections::BTreeMap::new();
    for &(g, _) in pairs {
        // A glyph's second substitute stands under its id and 1 in the upper half, and so on.
        let n = times.entry(g).or_insert(0u32);
        let new = place(&mut table, g as u32 | *n << 16);
        *n += 1;
        if new {
            if used >= table.len() / 3 {
                let old = core::mem::take(&mut table);
                table = vec![FREE; 2 * old.len()];
                for key in old.into_iter().filter(|&k| k != FREE) {
                    place(&mut table, key);
                }
            }
            used += 1;
        }
    }
    table.into_iter().filter(|&k| k >> 16 == 0).map(|k| k as u16).collect()
}

/// The input glyphs of GPOS `lookups` (`hb_ot_layout_lookup_collect_glyphs(…, glyphs_input)`, the common
/// subtable shapes).
pub fn gpos_inputs(t: &LayoutTable, lookups: &[u16]) -> BTreeSet<u16> {
    gpos_inputs_in(t, lookups, &Work::new(STYLES)).sorted().into_iter().collect()
}

pub(crate) fn gpos_inputs_in(t: &LayoutTable, lookups: &[u16], work: &Work) -> Ids {
    let mut out = Ids::new();
    let mut seen = Ids::new();
    let mut stack: Vec<u16> = lookups.iter().copied().filter(|&l| seen.insert(l)).collect();
    while let Some(li) = stack.pop() {
        let Some(l) = t.lookup_in(li, work) else { continue };
        for st in &l.subtables {
            match l.kind {
                1 | 3 => {
                    if let Some(c) = sub(st, 2) {
                        coverage_glyphs(c, 0, &mut out, work);
                    }
                }
                2 => {
                    if let Some(c) = sub(st, 2) {
                        coverage_glyphs(c, 0, &mut out, work);
                    }
                    match u16_at(st, 0) {
                        Some(1) => {
                            let (vf1, vf2) = (u16_at(st, 4).unwrap_or(0), u16_at(st, 6).unwrap_or(0));
                            let rec = 2 + 2 * (vf1.count_ones() + vf2.count_ones()) as usize;
                            let n = u16_at(st, 8).unwrap_or(0) as usize;
                            for i in 0..n {
                                if !work.take(1) {
                                    break;
                                }
                                let Some(set) = sub(st, 10 + 2 * i) else { continue };
                                put(&mut out, words(set, 2, rec, u16_at(set, 0).unwrap_or(0), work));
                            }
                        }
                        Some(2) => {
                            if let Some(cd2) = sub(st, 10) {
                                classdef_glyphs(cd2, &mut out, work);
                            }
                        }
                        _ => {}
                    }
                }
                4..=6 => {
                    for at in [2usize, 4] {
                        if let Some(c) = sub(st, at) {
                            coverage_glyphs(c, 0, &mut out, work);
                        }
                    }
                }
                7 | 8 => nested_lookups(st, l.kind == 8, &mut seen, &mut stack, work),
                _ => {}
            }
        }
    }
    out
}

/// `hb_ot_layout_lookup_would_substitute(face, lookup, &gid, 1, zero_context = true)`.
pub fn would_substitute(t: &LayoutTable, lookup: u16, gid: u16) -> bool {
    would_substitute_in(t, lookup, gid, &Work::new(STYLES))
}

pub(crate) fn would_substitute_in(t: &LayoutTable, lookup: u16, gid: u16, work: &Work) -> bool {
    let Some(l) = t.lookup_in(lookup, work) else { return false };
    l.subtables.iter().any(|st| match l.kind {
        1..=3 => sub(st, 2).and_then(|c| coverage_index(c, gid)).is_some(),
        4 => {
            let Some(ci) = sub(st, 2).and_then(|c| coverage_index(c, gid)) else { return false };
            let Some(set) = sub(st, 6 + 2 * ci as usize) else { return false };
            words(set, 2, 2, u16_at(set, 0).unwrap_or(0), work).any(|o| o != 0 && u16_at(set, o as usize + 2) == Some(1))
        }
        _ => false,
    })
}

/// A single glyph through GSUB `lookups` in order: single substitution, the first alternate, or a multiple
/// substitution's sequence (each output glyph continues through the later lookups), as far as [`CLUSTER`] glyphs.
pub fn apply_single(t: &LayoutTable, lookups: &[u16], gid: u16) -> Vec<u16> {
    apply_single_in(t, lookups, gid, &Work::new(STYLES))
}

pub(crate) fn apply_single_in(t: &LayoutTable, lookups: &[u16], gid: u16, work: &Work) -> Vec<u16> {
    let mut glyphs = vec![gid];
    for &li in lookups {
        let Some(l) = t.lookup_in(li, work) else { continue };
        let mut next = Vec::with_capacity(glyphs.len());
        for &g in &glyphs {
            let mut rep: Option<Vec<u16>> = None;
            for st in &l.subtables {
                if !work.take(1) {
                    break;
                }
                let Some(ci) = sub(st, 2).and_then(|c| coverage_index(c, g)) else { continue };
                rep = match (l.kind, u16_at(st, 0)) {
                    (1, Some(1)) => Some(vec![g.wrapping_add(u16_at(st, 4).unwrap_or(0))]),
                    (1, Some(2)) => u16_at(st, 6 + 2 * ci as usize).map(|x| vec![x]),
                    (2, _) => sub(st, 6 + 2 * ci as usize).map(|seq| {
                        words(seq, 2, 2, u16_at(seq, 0).unwrap_or(0), work).take(CLUSTER).collect()
                    }),
                    (3, _) => sub(st, 6 + 2 * ci as usize).and_then(|set| u16_at(set, 2)).map(|x| vec![x]),
                    _ => None,
                };
                if rep.is_some() {
                    break;
                }
            }
            match rep {
                Some(r) => next.extend(r),
                None => next.push(g),
            }
        }
        next.truncate(CLUSTER);
        glyphs = next;
    }
    glyphs
}
