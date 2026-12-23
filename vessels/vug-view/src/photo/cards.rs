// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The photo face: the proposal cards on the sheet, their paging, stacking and hit tests, and the photo's typed line (moved whole from
//! photo.rs under the file cap; no behaviour changed).

use super::*;

// ---- VUGINTENTSETFACESCROLL (SR583): a card taller than the sheet pages; a single extrude in the journal's names (named tail block) ----

/// A card's row pitch and the bitmap glyph's height (5 rows of 2 px), the painter's own geometry ([`card_lines`]).
pub(super) const CARD_ROW_PX: f32 = 12.0;
pub(super) const GLYPH_PX: f32 = 10.0;

/// The card's page on a sheet `sheet_h` px tall with its head at `y` (B1119's rule, Quarry's menu): every member line
/// when they fit under the head; else the rows that fit less one (at least one line), the last row the more line. The
/// first shown line is clamped so the last page is full. No scroll model: the sheet never moves, the page turns.
pub(super) fn paged(card: Option<Card>, y: f32, sheet_h: u32) -> Option<Card> {
    let mut c = card?;
    let n = c.lines.len();
    let rows = ((sheet_h as f32 - y - GLYPH_PX) / CARD_ROW_PX).floor().max(0.0) as usize;
    c.fit = if n <= rows { n } else { rows.saturating_sub(1).max(1) };
    c.first = c.first.min(n.saturating_sub(c.fit));
    Some(c)
}

impl Card {
    /// The rows painted under the head: the member lines `[first, first + fit)` and, when the card is paged, ONE more
    /// line: `... <n> MORE` while lines remain below, else (the last page) `... <first> BACK` (B1119's `<first> back`).
    pub fn rows(&self) -> Vec<String> {
        let n = self.lines.len();
        let first = self.first.min(n);
        let end = first.saturating_add(self.fit).min(n);
        let mut v = self.lines[first..end].to_vec();
        if self.fit < n {
            let below = n - end;
            v.push(if below > 0 { format!("... {below} MORE") } else { format!("... {first} BACK") });
        }
        v
    }
}

/// PageDown / PageUp on the focused card (offer `i`): its head's page moves by the fit the painter measured (the ONE
/// geometry: the head's glyph from [`glyphs`]), PageDown to at most `n - fit`, PageUp to at least 0. None (the key falls
/// through) off a card and on a card the sheet shows whole; true when the page moved.
pub(super) fn page_card(view: &mut View, i: usize, k: &str) -> Option<bool> {
    let lo = card_run(view.ext.photo.as_ref()?, i)?.0;
    let c = glyphs(view).into_iter().find(|g| g.offer == lo)?.card?;
    let n = c.lines.len();
    if c.fit >= n {
        return None;
    }
    let first = if k == MORE_CLICK { if c.first + c.fit >= n { 0 } else { (c.first + c.fit).min(n - c.fit) } } else if matches!(k, "Page_Down" | "PageDown" | "Next") { (c.first + c.fit).min(n - c.fit) } else { c.first.saturating_sub(c.fit) }; // VUGINTENTSETFACELISTROWS (SR589): the more-line click is PageDown, 0 from the last page (B1119)
    let ph = view.ext.photo.as_mut()?;
    let moved = ph.offers[lo].page != first;
    ph.offers[lo].page = first;
    Some(moved)
}

/// Enter on a lone extrude once the journal's names are not the face's ([`single_road`]'s take-over rule): `p` (in the
/// journal's names, `doc` the journal's current document) judged by [`judged`] (the outline and a held thickness); a
/// refusal names itself and applies nothing; else the journal-named `outer` mapped back to the face's slot by the
/// inverse of [`journal_doc`]'s pairs, and [`enter_extrude`] (SR547's pull road: `Journal::record` writes the slot's
/// journal name back, the same `outer`).
pub(super) fn extrude_named(view: &mut View, i: usize, doc: &Doc, p: &Proposal, x: (String, [f64; 3], f64), names: &[(String, String)]) -> Option<bool> {
    let ph = view.ext.photo.as_ref()?;
    let verdict = judged(doc, p, &ph.measurement(), ph.thickness.as_ref());
    let (outer, dir, length) = x;
    let slot = names.iter().find(|(_, b)| *b == outer).map(|(a, _)| a.clone());
    let ph = view.ext.photo.as_mut()?;
    ph.offers[i].verdict = verdict.clone();
    if let Verdict::Refuse { why } = &verdict {
        ph.note = Some(format!("refused: {}", why.text()));
        return Some(true);
    }
    let Some(slot) = slot else {
        ph.note = Some(format!("refused by the sketch: there is no outline {outer} in it; pick the outline again"));
        return Some(true);
    };
    Some(enter_extrude(view, i, (slot, dir, length)))
}

// ---- VUGINTENTSETFACELISTROWS (SR589): the card's more line and the wheel over it (named tail block) ----

/// The pseudo-key a click on a card's more line hands [`page_card`]: PageDown's step, 0 from the last page (B1119).
pub(super) const MORE_CLICK: &str = "vug.more-line";

/// A paged card's more line as painted by [`card_lines`] (its last row): (x0, y0, w, h), the bitmap's 8 px advance and
/// one row pitch tall. None for a single or a card the sheet shows whole.
pub(super) fn more_line(g: &ProposalGlyph) -> Option<(f32, f32, f32, f32)> {
    let c = g.card.as_ref()?;
    if c.fit >= c.lines.len() {
        return None;
    }
    let rows = c.rows();
    let last = rows.last()?;
    Some((g.at.0 + 8.0, g.at.1 + CARD_ROW_PX * rows.len() as f32, 8.0 * last.chars().count() as f32, CARD_ROW_PX))
}

/// A paged card's whole rect (head to more line, the widest row): (x0, y0, w, h). None as [`more_line`].
pub(super) fn card_rect(g: &ProposalGlyph) -> Option<(f32, f32, f32, f32)> {
    more_line(g)?;
    Some(glyph_rect(g)) // VUGINTENTSETFACEANCHOREDOVERLAP (SR596): the one glyph geometry
}

pub(super) fn inside(r: (f32, f32, f32, f32), x: f64, y: f64) -> bool {
    let (x, y) = (x as f32, y as f32);
    x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
}

/// The view's press, first: a Left press on a paged card's `... N MORE` / `... F BACK` line focuses that card and turns
/// its page ([`page_card`] with [`MORE_CLICK`]). None (the press goes on) under `key`'s gate (no photo, a pull or a
/// dimension edit open), for another button, and off every more line.
pub fn press(view: &mut View, button: crate::view::Button, x: f64, y: f64) -> Option<bool> {
    view.ext.photo.as_ref()?;
    if button != crate::view::Button::Left || view.design.pull.is_some() || view.design.face.as_ref().is_some_and(|f| f.edit.is_some()) {
        return None;
    }
    if let Some(r) = crop_press(view, x, y) { return Some(r); } let g = glyphs(view).into_iter().find(|g| more_line(g).is_some_and(|r| inside(r, x, y)))?; // VUGFACEPHOTOCROPSAVE (SR640): an armed crop takes the press first
    let moved = page_card(view, g.offer, MORE_CLICK).unwrap_or(false);
    let ph = view.ext.photo.as_mut()?;
    let focus = ph.focus != Some(g.offer);
    ph.focus = Some(g.offer);
    Some(moved || focus)
}

/// The view's wheel, first: with the cursor over a paged card, one page per event (dy > 0 PageDown, dy < 0 PageUp)
/// through [`page_card`]; the event is consumed there (no zoom). None (the view zooms) elsewhere and under `key`'s gate.
pub fn wheel(view: &mut View, dy: f64) -> Option<bool> {
    view.ext.photo.as_ref()?;
    if dy == 0.0 || view.design.pull.is_some() || view.design.face.as_ref().is_some_and(|f| f.edit.is_some()) {
        return None;
    }
    let (x, y) = view.cursor;
    let g = glyphs(view).into_iter().find(|g| card_rect(g).is_some_and(|r| inside(r, x, y)))?;
    Some(page_card(view, g.offer, if dy > 0.0 { "Page_Down" } else { "Page_Up" }).unwrap_or(false))
}

// ---- VUGINTENTSETFACEANCHOREDOVERLAP (SR596): anchored glyphs stack; the more line's hover cue (named tail block) ----

/// Any glyph's painted rect: its head row and every row [`card_lines`] paints under it (a single is its head alone):
/// (x0, y0, w, h), the bitmap's 8 px advance, the widest row, one [`CARD_ROW_PX`] pitch per row.
pub fn glyph_rect(g: &ProposalGlyph) -> (f32, f32, f32, f32) {
    let rows = g.card.as_ref().map(|c| c.rows()).unwrap_or_default();
    let wide = rows.iter().map(|r| 8.0 + 8.0 * r.chars().count() as f32).fold(8.0 * g.text.chars().count() as f32, f32::max);
    (g.at.0, g.at.1, wide, CARD_ROW_PX * (rows.len() + 1) as f32)
}

pub(super) fn overlaps(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// SR596's rule, ONE pass over [`glyphs`]' output in offer (= anchor) order: an anchored glyph (its statement's
/// [`anchor`] on screen, the predicate `glyphs` placed it by) whose [`glyph_rect`] overlaps an earlier anchored glyph's
/// moves down to that glyph's foot (by the overlap), again while it overlaps one, its card re-paged at the new height
/// from the head offer's page ([`paged`]). A listed glyph keeps SR589's column. Nothing is stored.
/// VUGINTENTSETFACELISTEDOVERLAP (SR601): first, an anchored glyph overlapping the listed column ([`listed_column`])
/// moves RIGHT to the column's edge + 6 px (the only case x moves, at most once: x never comes back); both checks re-run
/// after either push, so a right-pushed glyph still goes down under an earlier anchored one.
/// VUGINTENTSETFACEPUSHEDGE (SR606): when the right push would carry the rect's right edge past the sheet
/// (`view.size.0`), the glyph goes DOWN to the column's foot instead (x unmoved, [`drop_to`]); at most once per glyph
/// (x and y only grow), then at most one SR596 push per earlier placed rect. A glyph wider than the sheet keeps its
/// anchor x, is clipped, and the corner names it ([`wide_note`]).
/// VUGINTENTSETFACEPUSHFOOT (SR617): when SR596's down push leaves the glyph past the sheet's bottom ([`past_bottom`]),
/// it turns UP for good: over each placed rect it overlaps it rises to that rect's top less its own height (the nearest
/// free y above the obstacle; over a stack, above the stack), through the same [`drop_to`], floored at the running row's
/// foot (the listed column's bottom, else the corner's second row's foot 30 + [`CARD_ROW_PX`]); no rise left ends it.
/// SR606's foot drop lands on that foot, so it passes the bottom only for a glyph taller than the free band below it:
/// clipped at the foot, the corner says so ([`wide_note`]). Bound: the down phase as SR606's; after the turn y strictly
/// falls per lift, never below the foot, never down again (the column cannot overlap at y >= foot); each lift clears one
/// placed rect, which overlaps again only when the re-page grew the card (its rows only grow as it rises, at most its
/// line count): at most 1 + |placed| + |placed| x (lines + 1) steps per glyph.
pub(super) fn unstack(view: &View, ph: &Photo, face: &SketchFace, mut out: Vec<ProposalGlyph>) -> Vec<ProposalGlyph> {
    let col = listed_column(view, ph, face, &out); // VUGINTENTSETFACELISTEDOVERLAP (SR601): the listed column's strip
    let foot = band_top(col); // VUGINTENTSETFACEPUSHFOOT (SR617): the free band's top, the lift's floor
    let mut placed: Vec<(f32, f32, f32, f32)> = Vec::new();
    for g in &mut out {
        if anchor(face, ph.offers[g.offer].proposal.stmt.trim()).and_then(|q| face.to_screen(view, q)).is_none() {
            continue;
        }
        let (mut up, mut turn) = (false, 0.0f32); // VUGINTENTSETFACEPUSHFOOT (SR617): once a down push passes the bottom, the glyph only rises; VUGINTENTSETFACEPUSHFULL (SR629): turn, the y the down push turned at
        loop {
            let me = glyph_rect(g);
            if let Some(c) = col.filter(|c| overlaps(*c, me)) {
                if c.0 + c.2 + 6.0 + me.2 > view.size.0 as f32 { drop_to(view, ph, g, c.1 + c.3); continue; } // VUGINTENTSETFACEPUSHEDGE (SR606): a right push past the sheet's edge goes down to the column's foot, x unmoved
                g.at.0 = c.0 + c.2 + 6.0; // VUGINTENTSETFACELISTEDOVERLAP (SR601): right to the column's edge + 6, y kept
                continue;
            }
            let Some(r) = placed.iter().copied().find(|r| overlaps(*r, me)) else { break };
            if !up {
                drop_to(view, ph, g, r.1 + r.3); // VUGINTENTSETFACEPUSHEDGE (SR606): SR596's down push through the one re-page
                up = past_bottom(view, glyph_rect(g)); turn = g.at.1; // VUGINTENTSETFACEPUSHFOOT (SR617): past the sheet's bottom: turn up
                if !up {
                    continue;
                }
            }
            let y = (r.1 - glyph_rect(g).3).max(foot); // VUGINTENTSETFACEPUSHFOOT (SR617): the nearest free y above the obstacle, floored at the foot
            if y >= g.at.1 {
                no_free_band(view, ph, g, turn, &placed); break; // VUGINTENTSETFACEPUSHFULL (SR629): on the foot and still overlapping: no free band, back to the walk's last free y
            }
            drop_to(view, ph, g, y); // VUGINTENTSETFACEPUSHFOOT (SR617): the lift through the one re-page
        }
        placed.push(glyph_rect(g));
    }
    out
}

/// The offer whose paged card's more line ([`more_line`]) is under `p`; [`hover`] compares it before and after a
/// motion, so entering, leaving or crossing to another card's more line asks for a frame.
pub(super) fn more_at(view: &View, p: (f64, f64)) -> Option<usize> {
    glyphs(view).into_iter().find(|g| more_line(g).is_some_and(|r| inside(r, p.0, p.1))).map(|g| g.offer)
}

/// A paged card's more line repainted (the same string at [`card_lines`]' last row, so exactly its pixels): ACTIVE
/// under the cursor, else INK (a control line, not a statement: the cue reads on a focused card too).
pub(super) fn more_cue(view: &View, fr: &mut Raster, g: &ProposalGlyph) {
    let Some(r) = more_line(g) else { return };
    let Some(last) = g.card.as_ref().and_then(|c| c.rows().pop()) else { return };
    let (x, y) = view.cursor;
    raster::text(fr, &last, r.0, r.1, rgba(if inside(r, x, y) { ACTIVE } else { INK }));
}

// ---- VUGPHOTOPREFFACEWIRE (SR588): clearing the camera's datum (named tail block) ----

/// `camera clear` / `pp clear` on the photo's command road ([`command_in`]'s first look; None for every other line):
/// `vug.photo.camera_mm` / `vug.photo.principal_px` leave Principia's store in `dir` (`principia::PrefStore::unset`,
/// the domain file rewritten by the store's own swap) and the open photo's prefs, so the next side read takes the
/// lattice's own camera solve and the next open the photo's centre (the consumer defaults). The corner reads
/// `pref camera cleared` / `pref pp cleared` (` (was unset)` when nothing was stored); a refusal is
/// [`command_in`]'s (`refused pref: <why>` on the corner, `Err("pref: <why>")`). Ok(true) when a value left the store.
pub(super) fn clear_in(view: &mut View, dir: &std::path::Path, words: &[&str]) -> Option<Result<bool, String>> {
    let (key, name) = match words {
        ["camera", "clear"] => ("photo.camera_mm", "camera"),
        ["pp", "clear"] => ("photo.principal_px", "pp"),
        _ => return None,
    };
    let gone = match principia::PrefStore::load(dir).and_then(|mut store| store.unset(PREF_NS, key)) {
        Ok(gone) => gone,
        Err(e) => {
            let text = format!("pref: {e}");
            if let Some(ph) = view.ext.photo.as_mut() {
                ph.note = Some(format!("refused {text}"));
            }
            return Some(Err(text));
        }
    };
    if let Some(ph) = view.ext.photo.as_mut() {
        if key == "photo.camera_mm" {
            ph.prefs.camera_mm = None;
        } else {
            ph.prefs.principal_px = None;
        }
        ph.note = Some(format!("pref {name} cleared{}", if gone { "" } else { " (was unset)" }));
    }
    Some(Ok(gone))
}

// ---- VUGFACEPHOTOPREFLINE (SR595): the typed `:` line on the photo's command road (named tail block) ----
// VUGPHOTOPREFFACEWIRE (SR588) reached `command` from the flags only: the `:` line (deviation.rs `Viewer::line_key`) ran
// `map_command` and its gate shut over a photo (a photo opens as its sketch face). The line's Enter now asks
// [`line_command`] first and its gate takes [`line_free`]; the line's text is handed to [`command_in`] verbatim (no
// second parser). With a photo and a map both open (`against_journal` over a photo) a photo verb is the photo's.

/// The photo's verbs on the `:` line: [`command_in`]'s first words.
pub(super) const LINE_VERBS: [&str; 2] = ["camera", "pp"];

/// `:` opens over a photo (deviation.rs `Viewer::line_key`'s gate, beside the map's): a photo is open and no pull or
/// dimension edit ([`key`]'s gate), journal gesture or edit, or edge tool (the map's gate) holds the keys.
pub fn line_free(view: &View) -> bool {
    view.ext.photo.is_some() && view.design.pull.is_none() && !view.design.face.as_ref().is_some_and(|f| f.edit.is_some()) && !crate::journal::busy(&view.design) && view.fillet.is_none()
}

/// The `:` line's Enter on the photo's road: None (the map's road, `Viewer::map_command`) with no photo open, or with a
/// map up and a line whose first word is not a photo verb ([`LINE_VERBS`]); otherwise [`command_in`] in
/// `view.ext.entry.store`'s folder, or [`command`] (Principia's standard store) when it is None. With a photo and no map
/// every line is the photo's, so a stray line refuses [`PREF_USAGE`] by name.
pub fn line_command(view: &mut View, line: &str) -> Option<Result<bool, String>> {
    view.ext.photo.as_ref()?; if line.trim() == "crop" { return Some(Ok(crop_arm(view))); } // VUGFACEPHOTOCROPSAVE (SR640): `:crop` arms the drag
    let verb = line.split_whitespace().next().is_some_and(|w| LINE_VERBS.contains(&w));
    if view.ext.deviation.is_some() && !verb {
        return None;
    }
    Some(match view.ext.entry.store.clone() {
        Some(dir) => command_in(view, &dir, line),
        None => command(view, line),
    })
}

// ---- VUGINTENTSETFACELISTEDOVERLAP (SR601): the listed column pushes an anchored glyph right; its leader (named tail block) ----

/// The listed column as one strip: the bounding rect of every LISTED glyph's [`glyph_rect`] in [`glyphs`]' output (x 6
/// to the widest listed row's right edge, y from the first listed head to the running row's foot SR589 reserves; the
/// listed rects tile it). None with nothing listed.
pub(super) fn listed_column(view: &View, ph: &Photo, face: &SketchFace, out: &[ProposalGlyph]) -> Option<(f32, f32, f32, f32)> {
    let listed = out.iter().filter(|g| anchor(face, ph.offers[g.offer].proposal.stmt.trim()).and_then(|q| face.to_screen(view, q)).is_none());
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for g in listed {
        let r = glyph_rect(g);
        (x0, y0, x1, y1) = (x0.min(r.0), y0.min(r.1), x1.max(r.0 + r.2), y1.max(r.1 + r.3));
    }
    (x0 <= x1).then_some((x0, y0, x1 - x0, y1 - y0))
}

/// A pushed anchored glyph's leader: from its cross (where [`overlay`] paints it, (at.0 - 6, at.1 + 14)) to its
/// statement's [`anchor`] on screen. None for a listed glyph and for one the push did not move (the cross within half a
/// pixel of its anchor). The one geometry the painter ([`paint_leader`]) and the tests read.
pub fn leader(view: &View, g: &ProposalGlyph) -> Option<((f32, f32), (f32, f32))> {
    let (face, ph) = (view.design.face.as_ref()?, view.ext.photo.as_ref()?);
    let (ax, ay) = anchor(face, ph.offers.get(g.offer)?.proposal.stmt.trim()).and_then(|q| face.to_screen(view, q))?;
    let (cross, at) = ((g.at.0 - 6.0, g.at.1 + 14.0), (ax as f32, ay as f32));
    ((cross.0 - at.0).abs() > 0.5 || (cross.1 - at.1).abs() > 0.5).then_some((cross, at))
}

/// The leader painted through the raster's line painter in INK, before the glyph's cross and text (so under its own
/// glyph, over the earlier glyphs it crosses).
pub(super) fn paint_leader(view: &View, fr: &mut Raster, g: &ProposalGlyph) {
    if let Some((a, b)) = leader(view, g) {
        raster::line(fr, a, b, rgba(INK));
    }
}

// ---- VUGINTENTSETFACEPUSHEDGE (SR606): a right push past the sheet's edge goes down to the column's foot; the corner names a glyph wider than the sheet (named tail block) ----

/// SR596's down push and SR606's foot push, ONE re-page: the glyph's head moves to `y` (x unmoved) and its card is
/// re-paged at the new height from its head offer's page ([`paged`]). VUGINTENTSETFACEPUSHFOOT (SR617): either
/// direction: [`unstack`]'s lift moves the head UP through the same statements (no second re-page).
pub(super) fn drop_to(view: &View, ph: &Photo, g: &mut ProposalGlyph, y: f32) {
    g.at.1 = y;
    if let Some(c) = g.card.as_mut() {
        c.first = ph.offers[g.offer].page;
    }
    g.card = paged(g.card.take(), g.at.1, view.size.1);
}

/// The corner's second row ((6, 30), the row SR589's listed column skips under the note): `glyph wider than the sheet:
/// <id>` for the first glyph in [`glyphs`]' output whose [`glyph_rect`] is wider than the sheet (`view.size.0`), which no
/// push can hold and the raster clips; `<id>` is its statement's doc_core id (`<verb> <id>`), else `#<offer>`. Derived
/// each frame (the pass stores nothing, so [`Photo::note`], the event roads' line, is never overwritten); said once.
/// VUGINTENTSETFACEPUSHFOOT (SR617): ONE line for both words, the first glyph wins: else `glyph taller than the free
/// band: <id>` for an anchored glyph [`past_bottom`] whose painted height passes the free band (the sheet's bottom less
/// the running row's foot, [`band_top`]): the lift stopped at the foot and the raster clips it.
pub fn wide_note(view: &View) -> Option<String> {
    let (face, ph) = (view.design.face.as_ref()?, view.ext.photo.as_ref()?);
    let gs = glyphs(view);
    let band = view.size.1 as f32 - band_top(listed_column(view, ph, face, &gs)); // VUGINTENTSETFACEPUSHFOOT (SR617): the free band
    gs.iter().find_map(|g| {
        let r = glyph_rect(g);
        let anchored = || anchor(face, ph.offers[g.offer].proposal.stmt.trim()).and_then(|q| face.to_screen(view, q)).is_some();
        let word = if r.2 > view.size.0 as f32 {
            "wider than the sheet"
        } else if past_bottom(view, r) && r.3 - (CARD_ROW_PX - GLYPH_PX) > band && anchored() {
            "taller than the free band" // VUGINTENTSETFACEPUSHFOOT (SR617)
        } else if past_bottom(view, r) && pushed_down(view, g) {
            "has no free band" // VUGINTENTSETFACEPUSHFULL (SR629)
        } else {
            return None;
        };
        let stmt = ph.offers.get(g.offer).map(|o| o.proposal.stmt.as_str()).unwrap_or("");
        let id = stmt.split_whitespace().nth(1).map_or_else(|| format!("#{}", g.offer), str::to_string);
        Some(format!("glyph {word}: {id}"))
    })
}

// ---- VUGINTENTSETFACEPUSHFOOT (SR617): a down push past the sheet's bottom lifts above its obstacle; the free band (named tail block) ----

/// A rect past the sheet's bottom by [`paged`]'s own fit: its last row's glyph ([`GLYPH_PX`] of its [`CARD_ROW_PX`]
/// pitch) ends below `view.size.1`.
pub(super) fn past_bottom(view: &View, r: (f32, f32, f32, f32)) -> bool {
    r.1 + r.3 - (CARD_ROW_PX - GLYPH_PX) > view.size.1 as f32
}

/// The free band's top, the running row's foot: the listed column's bottom ([`listed_column`]), else the corner's
/// second row's foot (30 + [`CARD_ROW_PX`], where SR589's first listed head sits).
pub(super) fn band_top(col: Option<(f32, f32, f32, f32)>) -> f32 {
    col.map_or(30.0 + CARD_ROW_PX, |c| c.1 + c.3)
}

// ---- VUGINTENTSETFACEPUSHFULL (SR629): a band full of placed rects: the glyph goes back to the walk's last free y; the corner names it (named tail block) ----

/// [`unstack`]'s lift ended on the foot ([`band_top`]) still overlapping a placed rect: no y between the foot and the
/// obstacle is free, and the sheet has no overflow road (it is the window, `view.size`: it never pages or grows; only a
/// card pages, [`paged`]). A glyph the free band holds goes back to the walk's last non-overlapping y, the turn
/// (`turn`, where SR596's down push left it past the bottom), then down under each placed rect it still overlaps there
/// (SR596's push through the one [`drop_to`]): never on a placed rect, x unmoved, clipped, and the corner says
/// `glyph has no free band: <id>` ([`wide_note`]). A glyph taller than the free band (past the bottom on the foot)
/// keeps SR617's foot and SR617's word. Bound: one more walk per glyph; y only grows, each push clears one placed rect
/// for good (the card only shrinks as it falls, [`paged`]'s rows fall with y): at most 1 + |placed| more steps.
pub(super) fn no_free_band(view: &View, ph: &Photo, g: &mut ProposalGlyph, turn: f32, placed: &[(f32, f32, f32, f32)]) {
    if past_bottom(view, glyph_rect(g)) {
        return;
    }
    drop_to(view, ph, g, turn);
    while let Some(r) = placed.iter().copied().find(|r| overlaps(*r, glyph_rect(g))) {
        drop_to(view, ph, g, r.1 + r.3);
    }
}

/// An anchored glyph whose cross sits BELOW its anchor ([`leader`]): a down push moved it. Past the bottom, only
/// [`no_free_band`] leaves a glyph the free band holds there (a right push keeps y; an untouched glyph has no leader).
pub(super) fn pushed_down(view: &View, g: &ProposalGlyph) -> bool {
    leader(view, g).is_some_and(|(c, a)| c.1 > a.1 + 0.5)
}

// ---- DEBUG-NAMES (LEDGER SR1758): why a proposal is refused, whole, at the foot of the sheet (named tail block) ----

/// A refusal on the corner's note that its one row would cut: it goes to the foot ([`refusal_rows`]).
pub(super) fn too_wide(view: &View, note: &str) -> bool {
    note.starts_with("refused") && 12 + 8 * note.chars().count() > view.size.0 as usize
}

/// What stands at the foot: why the focused offer is refused, or, where the focus is on none that is, the first one that is, by its id: moving the focus
/// (Tab, or the pointer) reads the next. The glyph on the drawing says REFUSED only: a sentence beside each would run off the sheet. Over it, a
/// refusal the corner's row would cut, unless it is one an offer says already. The words are doc_core's (`Reason::words`), upper-cased and wrapped.
pub fn refusal_rows(view: &View) -> Vec<String> {
    let Some(ph) = view.ext.photo.as_ref() else { return Vec::new() };
    let why = |o: &Offer| match &o.verdict {
        Verdict::Refuse { why } if o.state == State::Open => Some(why.words()),
        _ => None,
    };
    let said = |o: &Offer| why(o).map(|w| format!("{} refused: {w}", o.proposal.stmt.split_whitespace().nth(1).unwrap_or("it is")));
    let note = ph.note.clone().filter(|n| too_wide(view, n) && !ph.offers.iter().filter_map(why).any(|w| n.strip_prefix("refused: ") == Some(w.as_str())));
    let offer = ph.focus.and_then(|i| ph.offers.get(i)).and_then(said).or_else(|| ph.offers.iter().find_map(said));
    let cols = ((view.size.0 as usize).saturating_sub(12) / 8).max(20);
    note.iter().chain(&offer).flat_map(|s| vugface_core::study::wrap(&s.to_uppercase(), cols)).collect()
}

/// [`refusal_rows`] from the foot up, its last row's glyphs 6 px clear of the edge and of an open `:` line.
pub(super) fn paint_refusal(view: &View, fr: &mut Raster) {
    let rows = refusal_rows(view);
    let y0 = fr.height as f32 - 30.0 - CARD_ROW_PX * rows.len() as f32;
    for (k, r) in rows.iter().enumerate() {
        raster::text(fr, r, 6.0, y0 + CARD_ROW_PX * k as f32, rgba(REFUSED));
    }
}
