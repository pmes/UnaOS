// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — shared-core. STRIACHAPTERSMKV (LEDGER SR9096) / CHAPTERS-AT-SCAN (LEDGER SR1546): a Matroska file's
//! chapters, read only where they can lie (the Segment's head, where a SeekHead names them, past the Clusters where the
//! caller's walk record or the Cues say they end); a child of `mkv`, reading by its element parsers.
//!
//! NLE-CHAPTERS-PROBE: Chapters 0x1043A770 -> the first EditionEntry 0x45B9 holding a ChapterAtom 0xB6 -> each atom's
//! ChapterTimeStart 0x91 (ns) and its first ChapterDisplay 0x80's ChapString 0x85. Nested chapters are not read.
//! STRIACHAPTERSRANGE (SR9121): ChapterTimeEnd 0x92 is read too.

use alloc::string::String;
use alloc::vec::Vec;

use super::{cue_point, el_at, kids, rel, seek_entries, segment, string, uint, El, ID_CLUSTER, ID_CUES, ID_CUE_POINT, ID_SEEK_HEAD};
use crate::at::Fetch;
use crate::facts::Chapters;
use crate::Error;

const ID_CHAPTERS: u32 = 0x1043_A770;
/// The SeekHeads read of one file. DEMUXSIZE (SR10603): and the most kept, so a new one is asked of four, not of all.
const HEADS_MAX: usize = 4;

/// STRIACHAPTERSMKV (SR9096): the file's chapters as (start ns, title), sorted by start; empty when it has none.
pub fn chapters(data: &[u8]) -> Vec<(i64, String, Option<i64>)> { // STRIACHAPTERSRANGE (SR9121): a ranged chapter's ChapterTimeEnd (ns) too, None without one
    // NLE-FROM-MEDIA-AT (SR1529): the bytes in hand, which never fault. CHAPTERS-AT-SCAN (SR1546): every Cluster is in
    // hand, so a "not yet" walks on from the first Cluster (the walk before SR1546, element by element).
    let f = &mut Fetch::slice(data);
    match chapters_in(f, None) {
        Ok(Chapters::NotYet { from }) => match chapters_in(f, Some(from as usize)) { Ok(Chapters::Read(v)) => v, _ => Vec::new() },
        Ok(Chapters::Read(v)) => v,
        Err(_) => Vec::new(),
    }
}

/// NLE-FROM-MEDIA-AT (LEDGER SR1529): [`chapters`]' one walk through the window (bytes or a source): a read fault is the
/// answer (never "no chapters"); any other refusal ends the walk with the chapters found, as before. The Chapters
/// element is read as one region and its atoms parsed there.
/// CHAPTERS-AT-SCAN (LEDGER SR1546): the Segment's head up to its first Cluster (Chapters there, or where a SeekHead entry
/// names them; a SeekHead a SeekHead names is read too, four at most); then, with no Chapters found, the top level from
/// where the Clusters end: `past` (the caller's: a walk record's end) or the Cues' last Cluster (Cues in the head or where
/// the SeekHead names them). With neither, [`Chapters::NotYet`] at the first Cluster: Chapters written after unwalked
/// Clusters that no SeekHead names are found only once the file is walked. A Segment with no Cluster answers what its
/// head holds.
pub(crate) fn chapters_in(f: &mut Fetch, past: Option<usize>) -> Result<Chapters, Error> {
    let none = || Ok(Chapters::Read(Vec::new()));
    let seg = match segment(f) { Ok((_, seg)) => seg, Err(e @ Error::Read(_)) => return Err(e), Err(_) => return none() };
    let (mut named, mut cues, mut heads, mut first) = (None, None, Vec::new(), None);
    let mut p = seg.body;
    while p < seg.end {
        let e = match el_at(f, p, seg.end) { Ok(e) => e, Err(e @ Error::Read(_)) => return Err(e), Err(_) => return none() };
        match e.id {
            ID_CHAPTERS => return chapter_atoms(f, &e),
            ID_SEEK_HEAD if heads.len() < HEADS_MAX => heads.push(p),
            ID_CUES => cues = Some(p),
            ID_CLUSTER => {
                first = Some(p);
                break;
            }
            _ => {}
        }
        if e.unknown {
            return none();
        }
        p = e.end;
    }
    // the SeekHeads: the head's, then any they name (each read once)
    let mut k = 0;
    while k < heads.len() {
        let at = heads[k];
        k += 1;
        let e = match el_at(f, at, seg.end) { Ok(e) if e.id == ID_SEEK_HEAD && !e.unknown => e, Err(e @ Error::Read(_)) => return Err(e), _ => continue };
        let data = match f.region(at, e.end - at, "SeekHead") { Ok(d) => d, Err(e @ Error::Read(_)) => return Err(e), Err(_) => continue };
        for (id, pos) in seek_entries(&data, &rel(&e, at)).unwrap_or_default() {
            let Some(pos) = pos.and_then(|x| seg.body.checked_add(x as usize)).filter(|&x| x < seg.end) else { continue };
            match u32::try_from(id) {
                Ok(ID_CHAPTERS) => named = named.or(Some(pos)),
                Ok(ID_CUES) => cues = cues.or(Some(pos)),
                Ok(ID_SEEK_HEAD) if heads.len() < HEADS_MAX && !heads.contains(&pos) => heads.push(pos),
                _ => {}
            }
        }
    }
    if let Some(at) = named {
        match el_at(f, at, seg.end) {
            Ok(e) if e.id == ID_CHAPTERS && !e.unknown => return chapter_atoms(f, &e),
            Err(e @ Error::Read(_)) => return Err(e),
            _ => {}
        }
    }
    let Some(first) = first else { return none() };
    let from = match past {
        Some(x) => Some(x.max(first)),
        None => match cues { Some(c) => last_cued_cluster(f, c, &seg, first)?, None => None },
    };
    let Some(mut p) = from else { return Ok(Chapters::NotYet { from: first as u64 }) };
    while p < seg.end {
        let e = match el_at(f, p, seg.end) { Ok(e) => e, Err(e @ Error::Read(_)) => return Err(e), Err(_) => return none() };
        if e.id == ID_CHAPTERS {
            return chapter_atoms(f, &e);
        }
        if e.unknown {
            return Ok(Chapters::NotYet { from: p as u64 });
        }
        p = e.end;
    }
    none()
}

/// SR1546: the atoms of the Chapters element `e` (read as one region): its first EditionEntry holding a ChapterAtom, sorted
/// by start; a region refused (not a read fault) answers none, as before.
fn chapter_atoms(f: &mut Fetch, e: &El) -> Result<Chapters, Error> {
    let mut out = Vec::new();
    let data = match f.region(e.body, e.end - e.body, "Chapters") { Ok(r) => r, Err(e @ Error::Read(_)) => return Err(e), Err(_) => return Ok(Chapters::Read(out)) };
    let data = &data[..];
    for ed in kids(data, 0, data.len()).unwrap_or_default().iter().filter(|x| x.id == 0x45B9) {
        for atom in kids(data, ed.body, ed.end).unwrap_or_default().iter().filter(|x| x.id == 0xB6) {
            let parts = kids(data, atom.body, atom.end).unwrap_or_default();
            let start = parts.iter().find(|x| x.id == 0x91).and_then(|x| uint(data, x).ok()).unwrap_or(0);
            let title = parts
                .iter()
                .find(|x| x.id == 0x80)
                .and_then(|d| kids(data, d.body, d.end).ok()?.into_iter().find(|x| x.id == 0x85))
                .map(|s| string(data, &s))
                .unwrap_or_default();
            let end = parts.iter().find(|x| x.id == 0x92).and_then(|x| uint(data, x).ok()).map(|e| e.min(i64::MAX as u64) as i64); crate::put(&mut out, (start.min(i64::MAX as u64) as i64, title, end))?; // STRIACHAPTERSRANGE (SR9121): the ChapterTimeEnd
        }
        if !out.is_empty() {
            break;
        }
    }
    out.sort_by_key(|c| c.0);
    Ok(Chapters::Read(out))
}

/// SR1546: the last Cluster the Cues at `at` name (at or after the first Cluster, and a Cluster); `None` when they name
/// none or cannot be read whole (a read fault is the answer).
fn last_cued_cluster(f: &mut Fetch, at: usize, seg: &El, first: usize) -> Result<Option<usize>, Error> {
    let e = match el_at(f, at, seg.end) { Ok(e) if e.id == ID_CUES && !e.unknown => e, Err(e @ Error::Read(_)) => return Err(e), _ => return Ok(None) };
    let data = match f.region(at, e.end - at, "Cues") { Ok(d) => d, Err(e @ Error::Read(_)) => return Err(e), Err(_) => return Ok(None) };
    let e = rel(&e, at);
    let mut last = None;
    for cp in kids(&data, e.body, e.end).unwrap_or_default().iter().filter(|x| x.id == ID_CUE_POINT) {
        let Ok((_, at)) = cue_point(&data, cp) else { continue };
        last = at.iter().filter_map(|&(_, q)| seg.body.checked_add(q as usize)).filter(|&q| q >= first && q < seg.end).chain(last).max();
    }
    let Some(c) = last else { return Ok(None) };
    match el_at(f, c, seg.end) {
        Ok(x) if x.id == ID_CLUSTER => Ok(Some(c)),
        Err(e @ Error::Read(_)) => Err(e),
        _ => Ok(None),
    }
}
