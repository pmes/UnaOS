//! The OpenType-feature side of the auto-hinter's style coverage — what FreeType gets from HarfBuzz
//! (`afshaper.c`: `hb_ot_layout_collect_lookups`, `hb_ot_layout_lookup_collect_glyphs`,
//! `hb_ot_layout_lookup_would_substitute`, and shaping a blue character with a style's feature), done on
//! font_core's own GSUB/GPOS readers:
//!
//! - [`gsub_outputs`]: every glyph a set of GSUB lookups can produce (types 1–4, 8; contextual 5/6 through the
//!   lookups they call, recursively);
//! - [`gpos_inputs`]: every glyph a set of GPOS lookups positions (the first coverage, pair second glyphs, mark
//!   and base coverages);
//! - [`would_substitute`]: whether a lookup replaces a single glyph on its own;
//! - [`apply_single`]: one glyph through a feature's lookups (single, first alternate, multiple), the glyph a
//!   feature style measures its blue zones on.
//!
//! Tables may share bytes, so each walk pays for what it reads from a [`Work`]; a spent one ends it (LEDGER SR10616).

use crate::budget::{Ids, Work, CLUSTER, STYLES};
use crate::layout::{coverage_index, LayoutTable};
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
