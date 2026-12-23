// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The key table and its in-face reader (VUGFACEHELPOVERLAY, LEDGER SR650), moved from vessels/vug-view lib.rs by
//! VUGFACECORE2 (SR1327): [`SHORTCUTS`] is THE one table (the host's `--help` and both faces' `?` overlay read it).
//!
//! CHARTER: Vug — shared-core. A child of the face core.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// The shortcuts, for `--help`.
pub const SHORTCUTS: &[(&str, &str)] = &[
    ("h / 0", "Home (isometric)"),
    ("1", "front view"),
    ("3", "right view"),
    ("7", "top view"),
    ("p", "next navigation preset (inside a sketch: the point tool)"),
    // VUGFACE2 (SR485): the sketch face's keys.
    ("l / c / a", "sketch a line / circle / arc (opens a sketch on the face under the cursor, else the plane facing you)"),
    ("e", "extrude the profile under the cursor: drag the distance, click to commit"),
    ("o", "while pulling: the operation (new / join / cut / common); a profile on a body's face cuts pulled into it, joins pulled away, a profile on no body is a new body"), // VUGFACECUT (SR1343)
    ("d", "dimension: a line, two points, a point and a line, two lines, a circle (d again: radius / diameter); type the value, Enter; while pulling, type the distance, Enter"), // VUGFACEDIMENSION (SR494)
    (", (while pulling)", "the taper: the distance, a comma and the degrees the walls lean in, a minus sign out (20,1.5), Enter"), // MODEL-KEYS (SR1649)
    ("v", "sweep: in a sketch, keep the outline under the cursor; draw its path in a new sketch, starting on the outline; v again sweeps it; Esc before the path gives the outline back"), // MODEL-KEYS (SR1649)
    ("Esc", "back to select (again: clear the selection; cancels a pull)"),
    ("click", "pick a face"),
    ("middle / right drag", "orbit / pan / zoom per the preset"),
    ("Alt+drag", "the middle button, for a trackpad (orbit / pan / zoom per the preset)"),
    ("wheel / pinch", "zoom to the cursor"),
    ("f / Shift+f", "fillet / chamfer the body edge under the cursor (a click re-picks): type r (chamfer d1,d2), Enter; Esc cancels"), // VUGFACEFILLET (SR511)
    ("w", "shell: hollow the body to a wall, opening the face under the cursor (a click re-picks): type the wall, Enter; Esc cancels"), // SHELL (SR1553)
    ("b", "hole: bore into the flat or round face under the cursor, at the nearest half millimetre, on a round face the nearest 5 degrees (a click re-picks): type the diameter or a thread (6.6 or M6), then a comma and the depth (none: through), Enter; for a slot an x and its whole length behind the width (6.6x20), and another x and its angle (6.6x20x90); Esc cancels"), // VUG-HOLE-FEATURE (SR1560), SLOT (SR1754)
    ("g", "grid: repeat the hole, pocket or boss under the cursor (a click re-picks): type how many and the spacing (4,20), for rows two more (4,20,3,15), or how many alone (6) for a ring round the round edge that face has, or round the shaft, Enter; Esc cancels"), // MODEL-KEYS (SR1649), SLOT (SR1754)
    ("m", "thread: note a metric thread on the round shaft or hole under the cursor (a click re-picks): Enter takes the size offered, or type one (M8), a fine pitch behind an x (M8x1), a length behind a comma from the end you clicked (M8,20); nothing is cut; Esc cancels"), // THREAD-CALLOUT (SR1671)
    // VUGFACEPHOTO (SR506): a photo on graph paper opens as its measured sketch over the dimmed photo.
    ("i", "ask Vein for design intent on the photo's sketch (over the bus; the corner shows the request, then the proposals or the refusal)"), // VUGFACEINTENTSEND (SR514)
    ("Tab", "focus the next proposal; on the panel's fix card, the next choice"),
    ("Enter / Backspace", "on the focused proposal: apply it (verified against the photo) / reject it"),
    ("Escape", "on a focused proposal set (one card): reject the whole set (Backspace too); off a card, the sketch's Esc"), // VUGINTENTSINGLERENAMED (SR577): VUG-FACE-KEYS-CARD
    ("PageDown / PageUp", "on a focused proposal card taller than the window: the next / previous page of its lines"), // VUGINTENTSETFACESCROLL (SR583): VUG-FACE-KEYS-PAGE
    ("r", "on a photo: crop (the :crop line): drag a rectangle, Return saves <stem>.crop.png beside the photo and re-opens it measured, Esc cancels"), // VUGFACEPHOTOCROPKEYPREF (SR645): VUG-FACE-PHOTO-CROP-KEY
    // VUGFACETREE (SR513): the feature tree over doc_core.
    ("t", "the feature tree panel (the document's statements)"),
    ("u / U", "undo / redo (the document's snapshots; the face regenerates)"),
    ("Up / Down, Delete, Enter", "in the tree panel: move, delete the row with its dependants, edit its value (type, Enter)"),
    ("s / Cmd+S", "save the document: the opened .vug, else <file stem>.vug beside the opened file (a sibling .tmp renamed over it); the title shows * while unsaved; a write error is named in the corner"), // VUGFACESAVE (SR534)
    ("Cmd+Shift+S", "save as: type a path (relative: beside the opened file; no extension: .vug), Enter; an existing file is refused once, Enter again overwrites; Esc or Cmd+Shift+S cancels"), // VUGFACESAVEAS (SR539)
    ("d (outside a sketch)", "the deviation map on / off (a scan opened with --against <design.vugdoc>; the corner names the worst faces)"), // VUGFACEDEVIATION (SR525)
    ("x", "the study screen: set up, run and read a stress study of the body (its own keys while open; ? lists them then)"), // VUGSTUDYFACE (SR1443)
    ("?", "these keys over the face (again: the next page; Esc closes)"), // VUGFACEHELPOVERLAY (SR650): SHORTCUTS' in-face reader
];

// ---- VUGFACEHELPOVERLAY (LEDGER SR650): SHORTCUTS' in-face reader ----
// [`SHORTCUTS`] had one reader, main.rs's `--help`. `?` (view.rs, the base match's tail: any layer that types or owns
// `?` takes it first) opens it over the face in the report sheet's style through journal.rs `paint_panel`, THE panel
// painter; `?` again turns the page, past the last one it closes; Escape closes it (view.rs `View::help_key`, the head of
// [`Viewer::key`]); every other key passes, so the face underneath stays live. The table stays the one source.

/// The help overlay while it is open: the page shown (rows `page * panel_fit ..`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Help {
    pub page: usize,
}

impl Help {
    /// [`SHORTCUTS`] in its own order as two columns, `<key> <word>`, the key padded to the longest key (capped at half
    /// of `cols`; a longer key is clipped to it), upper-cased (the bitmap font's case). The panel clips each row to `cols`.
    pub fn rows(cols: usize) -> Vec<String> {
        let kw = SHORTCUTS.iter().map(|(k, _)| k.chars().count()).max().unwrap_or(0).min((cols / 2).max(1));
        SHORTCUTS
            .iter()
            .map(|(k, what)| {
                let key: String = k.chars().take(kw).collect();
                format!("{key:<kw$} {what}").to_uppercase()
            })
            .collect()
    }

    /// The pages [`SHORTCUTS`] takes in the panel on a frame `height` tall (journal.rs `panel_fit` rows a page), at least one.
    pub fn pages(height: u32) -> usize {
        SHORTCUTS.len().div_ceil(crate::journal::panel_fit(height)).max(1)
    }

    /// VUGSTUDYFACE (SR1443): the rows of the table shown: the study screen's [`crate::study::KEYS`] while it is open,
    /// else [`SHORTCUTS`], in [`Help::rows`]' form.
    pub fn rows_for(cols: usize, study: bool) -> Vec<String> {
        if !study {
            return Help::rows(cols);
        }
        let t = crate::study::KEYS;
        let kw = t.iter().map(|(k, _)| k.chars().count()).max().unwrap_or(0).min((cols / 2).max(1));
        t.iter().map(|(k, what)| {
            let key: String = k.chars().take(kw).collect();
            format!("{key:<kw$} {what}").to_uppercase()
        }).collect()
    }

    /// The pages the shown table takes.
    pub fn pages_for(height: u32, study: bool) -> usize {
        let n = if study { crate::study::KEYS.len() } else { SHORTCUTS.len() };
        n.div_ceil(crate::journal::panel_fit(height)).max(1)
    }

    /// `?` over the shown table.
    pub fn next_for(cur: Option<Help>, height: u32, study: bool) -> Option<Help> {
        match cur {
            None => Some(Help { page: 0 }),
            Some(h) if h.page + 1 < Help::pages_for(height, study) => Some(Help { page: h.page + 1 }),
            Some(_) => None,
        }
    }

    /// `?`: closed opens the first page, a page turns to the next, the last page closes.
    pub fn next(cur: Option<Help>, height: u32) -> Option<Help> {
        match cur {
            None => Some(Help { page: 0 }),
            Some(h) if h.page + 1 < Help::pages(height) => Some(Help { page: h.page + 1 }),
            Some(_) => None,
        }
    }
}
