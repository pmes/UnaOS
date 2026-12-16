// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The preview picture's interceptors (FACECORE 4b-iii-c, STRIAFACEBINC, LEDGER SR1311): the split preview Surface's hover
//! pointer, the latched master meter's press, the crop drag, the placement (transform) drag, the history line's pick on either
//! Surface, the hover lights and the pointer cursor keyword; transcribed from stria nle_face.rs `xform_split_pointer`,
//! `preview_meter_input`, `crop_drag_on`, `xform_drag_on`, `preview_history_input`, `history_pick` / `history_pick_at` /
//! `redo_pick_at`, `xform_hover` / `crop_hover` / `hover_key` / `preview_key`, `xform_cursor_now` / `band_cursor` /
//! `cursor_changed` (the host face's roads at 8f337e86a).
//!
//! CHARTER: Stria — shared-core. A child of [`super`] (the face core both Stria faces run), offered in [`super::ORDER`]'s rows
//! `XformSplit`, `PreviewMeter`, `Crop`, `Xform`, `PreviewHistory`, `HistoryPick`. Every step is an existing core call
//! ([`view::CropDrag`], [`view::XformDrag`], [`view::Drag::cursor_rolled_at`], [`view::meter_rect`], [`super::drop_track_grab`]).
//! The host's facts enter in [`PreviewAt`] (the picture's size and the ONE ask for it, [`PreviewAt::picture`]) and as the note
//! text and the face's font hit ([`history`]); what the outside performs comes back as data.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::route::{drop_track_grab, Dropped, Event};
use super::{Input, KeyIn, State};
use crate::editor::EditorState;
use crate::keys;
use crate::view::{self, Layout, Role};
use crate::EditError;

/// What the face answers for one preview input: whether the help is shown, whether labels (the message row) are on, whether
/// the face is split, its layouts (`face` the host's `Face::layout`, the band's; `preview` the preview Surface's own,
/// `Face::layout_for(Role::Preview)`, without the message row), the pointer's Surface role (`Face::pointer_role`), the master
/// meter latched (4e), the picture's size when a still is rendered, and THE one ask for it.
pub struct PreviewAt<'a> {
    pub help: bool,
    pub labels: bool,
    pub split: bool,
    pub face: Layout,
    pub preview: Layout,
    pub role: Role,
    pub master: bool,
    pub still: Option<(u32, u32)>,
    /// The face renders the still at the playhead and answers its size (the host: `preview()` into its still, the render
    /// engine). Asked ONLY where the host's `crop_drag_on` / `xform_drag_on` rendered it: a press on the picture's Surface, not
    /// under help, with no still yet. A face with no picture (the kernel Player's band today) answers `None`.
    pub picture: &'a mut dyn FnMut(&EditorState) -> Option<(u32, u32)>,
}

impl PreviewAt<'_> {
    /// `Face::layout_for(role)`: the preview's own for `Preview`, else the face's.
    fn layout_for(&self, role: Role) -> Layout {
        if role == Role::Preview { self.preview } else { self.face }
    }
    /// The layout a picture road reads: `layout_for(role)` with the message row when labels are on.
    fn shown(&self, role: Role) -> Layout {
        self.layout_for(role).with_message(self.labels)
    }
    /// The picture's size: the still's, else asked once ([`PreviewAt::picture`]) and kept.
    fn picture_size(&mut self, ed: &EditorState) -> Option<(u32, u32)> {
        if self.still.is_none() {
            self.still = (self.picture)(ed);
        }
        self.still
    }
}

/// STRIAXFORMHOVER (SR9107): the placement drag whose corner is lit on `role`'s paint of `ed` over layout `l`: a live corner
/// drag's held corner, else (one Surface, or the split preview's own pointer `xform_at`, SR9126) the handle under the pointer;
/// `None` otherwise (`still` the picture's size, `help` the help shown).
pub fn xform_hover(st: &State, ed: &EditorState, l: Layout, role: Role, help: bool, still: Option<(u32, u32)>) -> Option<view::XformDrag> {
    if role == Role::Tracks || help {
        return None;
    }
    if let Some(d) = st.xform_drag {
        return d.corner.is_some().then_some(d);
    }
    if role != Role::Whole && role != Role::Preview {
        return None;
    }
    let (x, y) = if role == Role::Preview { st.xform_at? } else { st.pointer? };
    let (w, h) = still?;
    view::XformDrag::hover(ed, l, w, h, x, y)
}

/// STRIACROPDRAGHANDLES (SR9984): the crop grab shown on `role`'s paint of `ed` over layout `l`; `None` while a picture drag
/// lives, under help, or with no pointer on that Surface.
pub fn crop_hover(st: &State, ed: &EditorState, l: Layout, role: Role, help: bool, still: Option<(u32, u32)>) -> Option<view::CropDrag> {
    if help || st.crop_drag.is_some() || st.xform_drag.is_some() {
        return None;
    }
    let (x, y) = match role {
        Role::Whole => st.pointer?,
        Role::Preview => st.xform_at?,
        _ => return None,
    };
    let (w, h) = still?;
    view::CropDrag::hover(ed, l, w, h, x, y)
}

/// STRIACROPDRAGHANDLES (SR9984): what `role`'s Surface lights now: the placement corner and the crop grab's sides (0: none).
/// `Face::hover_key` is the pointer's role, `Face::preview_key` the split preview's.
pub fn lit(st: &State, ed: &EditorState, at: &PreviewAt, role: Role) -> (Option<u8>, u8) {
    let l = at.shown(role);
    (xform_hover(st, ed, l, role, at.help, at.still).and_then(|d| d.corner), crop_hover(st, ed, l, role, at.help, at.still).map_or(0, |d| d.sides))
}

/// What the split preview's pointer road answers ([`xform_split`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitPointer {
    /// Taken: repaint when the lit handle changed.
    Repaint(bool),
    /// Another Surface's message unlit a handle: the face offers the message again from the top and takes it.
    Reoffer,
}

/// STRIAXFORMALIGNED (SR9126): the split preview Surface's pointer kept for the hover: a bare move there (`Repaint`: the lit
/// handle changed; `None` while a picture drag lives, its move goes on), a button there keeps its point (`None`); another
/// Surface's message (not a resize) clears the kept pointer (STRIAXFORMHOVERLEAVE SR9929) and is re-offered when that unlit a
/// handle. `None` unsplit, preview and tracks on one Surface, or anything else.
///
/// THE ONE BEHAVIOUR (the kernel band has one surface: never fires there): pinned by the host tests
/// `striaxformaligned_split_preview_hover`, `striaxformhoverleave_bin_surface_unlights_the_handle`.
pub fn xform_split(ev: &Event, st: &mut State, ed: &EditorState, at: &PreviewAt) -> Option<SplitPointer> {
    let (p, t) = (ev.from.preview?, ev.from.tracks?);
    if p == t {
        return None;
    }
    let got = ev.from.got?;
    if got != p {
        if st.xform_at.is_none() || matches!(ev.input, Some(Input::Resize { .. })) {
            return None;
        }
        let was_lit = lit(st, ed, at, Role::Preview) != (None, 0);
        st.xform_at = None;
        return was_lit.then_some(SplitPointer::Reoffer);
    }
    match ev.input? {
        Input::Move { x, y } => {
            let before = lit(st, ed, at, Role::Preview);
            st.xform_at = Some((x, y));
            if st.xform_drag.is_some() || st.crop_drag.is_some() {
                return None;
            }
            Some(SplitPointer::Repaint(lit(st, ed, at, Role::Preview) != before))
        }
        Input::Press { x, y, .. } | Input::Release { x, y, .. } => {
            st.xform_at = Some((x, y));
            None
        }
        _ => None,
    }
}

/// What the latched master meter's road answers ([`preview_meter`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meter {
    /// A press on the latched master's bar: taken, begins nothing (no repaint).
    Pressed,
    /// A release or click there: the face clears the master's latch (repaint when it was clipped).
    Unclip,
}

/// STRIAMETERSMORE: a split face's preview Surface carries the master meter and its clip cap; a press there on the latched
/// master's bar (`view::meter_rect` on the preview's own layout) is `Pressed`, a release or click there `Unclip`. `None` for
/// anything else: unsplit, another Surface, no master latch (`at.master`), outside its bar.
///
/// THE ONE BEHAVIOUR (the kernel band has no preview meter rect: ABSENT there): pinned by the host test
/// `striametersmore_split_master_latch_clicks_off`.
pub fn preview_meter(ev: &Event, at: &PreviewAt) -> Option<Meter> {
    let p = ev.from.preview?;
    if ev.from.got != Some(p) || !at.master {
        return None;
    }
    let (down, x, y) = match ev.input? {
        Input::Press { x, y, .. } => (Some(true), x, y),
        Input::Release { x, y, .. } => (Some(false), x, y),
        Input::Click { x, y } => (None, x, y),
        _ => return None,
    };
    let (x0, y0, x1, y1) = view::meter_rect(at.preview, None)?;
    if !(x >= x0 as f64 && x < x1 as f64 && y >= y0 as f64 && y < y1 as f64) {
        return None;
    }
    Some(match down {
        Some(true) => Meter::Pressed,
        _ => Meter::Unclip,
    })
}

/// The role of the preview picture an input belongs to: split, the preview Surface's `Preview` (preview and tracks apart);
/// unsplit, `Whole` for an input the face takes ([`super::Surfaces::takes`]); `None` otherwise.
fn picture_role(ev: &Event) -> Option<Role> {
    match (ev.from.preview, ev.from.tracks) {
        (Some(p), Some(t)) => (ev.from.got == Some(p) && p != t).then_some(Role::Preview),
        _ => ev.from.takes(ev.input.as_ref()).then_some(Role::Whole),
    }
}

fn escape(ev: &Event) -> bool {
    matches!(ev.input, Some(Input::Key(KeyIn::Host { name: "Escape", text: false })))
}

/// What a picture drag's road answers ([`crop`], [`xform`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pictured {
    /// A press began the drag (repaint).
    Began,
    /// The live drag moved: repaint when its rect changed.
    Moved(bool),
    /// The release committed the drag ONCE (`moved`: the rect moved; the refusal is the face's `crop-drag: <e>` /
    /// `xform-drag: <e>`; a moved placement's note is the face's `placement_note`) (repaint).
    Done { moved: bool, result: Result<(), EditError> },
    /// Escape dropped the live drag uncommitted and the held header too (`Dropped`: the face clears a drop note it noted)
    /// (repaint).
    Escaped(Dropped),
}

/// STRIACROPMORE (SR960): the crop drag on the preview picture: while it lives, a move or the release from the picture's
/// Surface (the pointer kept on a one-Surface face) updates it, the release commits it once, Escape drops it (and the header
/// hold, STRIATRACKORDERDRAGESCMORE SR10040); a press there (not under help) begins it over the picture (its size asked
/// through [`PreviewAt::picture`] when no still is rendered, the host's order), the button events noted. `None` for every
/// other input.
///
/// THE ONE BEHAVIOUR (the kernel band has no picture handles: ABSENT there): pinned by the host tests
/// `striacropmore_drag_left_edge_commits_once`, `striacropmore_press_off_the_edge_and_escape`.
pub fn crop(ev: &Event, st: &mut State, ed: &mut EditorState, at: &mut PreviewAt) -> Option<Pictured> {
    let role = picture_role(ev);
    if st.crop_drag.is_some() {
        return match ev.input {
            Some(Input::Move { x, y }) if role.is_some() => {
                if !at.split {
                    st.pointer = Some((x, y));
                }
                let d = st.crop_drag.as_mut()?;
                let before = d.crop();
                d.update(x, y);
                Some(Pictured::Moved(d.crop() != before))
            }
            Some(Input::Release { x, y, .. }) if role.is_some() => {
                if !at.split {
                    st.pointer = Some((x, y));
                }
                let mut d = st.crop_drag.take()?;
                d.update(x, y);
                Some(Pictured::Done { moved: d.moved(), result: d.finish(ed) })
            }
            _ if escape(ev) => {
                st.crop_drag = None;
                Some(Pictured::Escaped(drop_track_grab(st, ed, &at.face)))
            }
            _ => None,
        };
    }
    let Some(Input::Press { x, y, .. }) = ev.input else { return None };
    if at.help {
        return None;
    }
    let role = role?;
    let l = at.shown(role);
    let (sw, sh) = at.picture_size(ed)?;
    st.crop_drag = Some(view::CropDrag::begin(ed, l, sw, sh, x, y)?);
    st.buttons = true;
    if !at.split {
        st.pointer = Some((x, y));
    }
    Some(Pictured::Began)
}

/// STRIAXFORMTHREE (SR9033): the placement drag on the preview picture, [`crop`]'s shape: Alt at the press snaps nothing
/// (STRIAXFORMHANDLES SR9068; `Mods::Unknown` holds no Alt, A1); the release's `moved` names the placement note.
///
/// THE ONE BEHAVIOUR (the kernel band has no picture handles, its `p` / `P` keys set / clear a placement point: ABSENT
/// there): pinned by the host test `striaxformthree_face_drag_one_undo`.
pub fn xform(ev: &Event, st: &mut State, ed: &mut EditorState, at: &mut PreviewAt) -> Option<Pictured> {
    let role = picture_role(ev);
    if st.xform_drag.is_some() {
        return match ev.input {
            Some(Input::Move { x, y }) if role.is_some() => {
                if !at.split {
                    st.pointer = Some((x, y));
                }
                let d = st.xform_drag.as_mut()?;
                let before = d.xform();
                d.update(x, y);
                Some(Pictured::Moved(d.xform() != before))
            }
            Some(Input::Release { x, y, .. }) if role.is_some() => {
                if !at.split {
                    st.pointer = Some((x, y));
                }
                let mut d = st.xform_drag.take()?;
                d.update(x, y);
                let moved = d.moved();
                Some(Pictured::Done { moved, result: d.finish(ed) })
            }
            _ if escape(ev) => {
                st.xform_drag = None;
                Some(Pictured::Escaped(drop_track_grab(st, ed, &at.face)))
            }
            _ => None,
        };
    }
    let Some(Input::Press { x, y, mods }) = ev.input else { return None };
    if at.help {
        return None;
    }
    let role = role?;
    let l = at.shown(role);
    let (sw, sh) = at.picture_size(ed)?;
    st.xform_drag = Some(view::XformDrag::begin_nosnap(ed, l, sw, sh, x, y, mods.held(keys::ALT))?);
    st.buttons = true;
    if !at.split {
        st.pointer = Some((x, y));
    }
    Some(Pictured::Began)
}

/// What a history pick answers ([`history`], [`preview_history`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picked {
    /// An undo entry: the face runs `undo <k>` (its note goes) (repaint).
    Undo(usize),
    /// A redo entry: the face runs `redo <q>` (its note goes) (repaint).
    Redo(usize),
    /// The row, off any entry: taken, nothing moves.
    Off,
    /// A press or click-only click off the row while the history note stands: the face clears its note and offers the input
    /// again from the top (`Face::history_pick`'s clear, 4c's note state) (repaint).
    Clear,
}

/// STRIAUNDOMORE (SR973): the stack position of the history line's entry whose bytes (its end included) hold byte `b` of
/// `line` (`history: 3 split | 2 (unnamed) | 1 mark in`); `None` on the prefix, a separator, or a line with no entries (moved
/// from stria nle_face.rs).
pub fn history_entry_at(line: &str, b: usize) -> Option<usize> {
    let body = line.strip_prefix("history: ")?;
    let mut start = line.len() - body.len();
    for item in body.split(" | ") {
        let end = start + item.len();
        if (start..=end).contains(&b) {
            return item.split(' ').next()?.parse().ok();
        }
        start = end + 3;
    }
    None
}

/// STRIAUNDOTHREE (SR9027): the redo count of the entry `r<q> <word>` whose bytes (its end included) hold byte `b` of `line`,
/// whose redo part starts at byte `at` with the separator `sep` (the face's history text, 4c); `None` on the separator or
/// between entries (moved from stria nle_face.rs).
pub fn redo_entry_at(line: &str, at: usize, sep: &str, b: usize) -> Option<usize> {
    let mut start = at + sep.len();
    for item in line[start..].split(" | ") {
        let end = start + item.len();
        if (start..=end).contains(&b) {
            return item.split(' ').next()?.strip_prefix('r')?.parse().ok();
        }
        start = end + 3;
    }
    None
}

/// The noted history line as the face shows it: its text (the face's note), whether the message row shows it now (the face's
/// `message_text` is it), the separator before its redo part, and the face's font hit (byte under an x from the row's text
/// origin; `None`: no labels, no message row).
pub struct Note<'a> {
    pub text: Option<&'a str>,
    pub shown: bool,
    pub sep: &'a str,
    pub hit: Option<&'a dyn Fn(&str, f32) -> usize>,
}

/// STRIAUNDOMORE (SR973) / STRIAUNDOTHREE (SR9027): the point on `role`'s message row while it shows the noted line: a redo
/// entry (`Redo`), an undo entry within the stack (`Undo(depth + 1 - p)`), or `Off`; `None` off the row, with no labels, a
/// split face's other role, or the note not shown.
fn pick_at(ed: &EditorState, at: &PreviewAt, note: &Note, x: f64, y: f64, role: Role) -> Option<Picked> {
    let hit = note.hit?;
    if at.split != (role == Role::Preview) {
        return None;
    }
    let l = at.layout_for(role).with_message(true);
    if l.message_h < view::MESSAGE_H || y < l.message_y as f64 || y >= (l.message_y + l.message_h) as f64 {
        return None;
    }
    let text = note.text?;
    if !note.shown {
        return None;
    }
    let b = hit(text, (x - 4.0) as f32);
    if let Some(sep_at) = text.find(note.sep).filter(|&s| b > s) {
        let depth = ed.redo_depth();
        return Some(match redo_entry_at(text, sep_at, note.sep, b).filter(|q| (1..=depth).contains(q)) {
            Some(q) => Picked::Redo(q),
            None => Picked::Off,
        });
    }
    let depth = ed.undo_depth();
    Some(match history_entry_at(text, b).filter(|p| (1..=depth).contains(p)) {
        Some(p) => Picked::Undo(depth + 1 - p),
        None => Picked::Off,
    })
}

/// STRIAUNDOMORE (SR973): while the history note stands, a press (the button events noted) or a click-only click picks on the
/// pointer's role ([`pick_at`]); off the row it is `Clear`. STRIAFACEHISTORY (LEDGER SR1318): the face's word
/// ([`Input::Word`]), a key and select-all ([`Input::SelectAll`]) are `Clear` too (the host's `history_pick` clear arms): the
/// face clears its note and offers the input again from the top. `None`: no history note, or an input that keeps it (a move,
/// a release, the wheel, a resize, a click from a button surface).
///
/// THE ONE BEHAVIOUR (seat, SR1309: R134 removed the kernel's H then digit): pinned by the host tests
/// `striaundomore_pick_lands_before_the_entry`, `striaundomore_pick_misses_and_clears`, `striaundothree_pick_redo`.
pub fn history(ev: &Event, st: &mut State, ed: &EditorState, at: &PreviewAt, note: &Note) -> Option<Picked> {
    note.text.filter(|n| is_history_note(n))?;
    let (x, y) = match ev.input? {
        Input::Press { x, y, .. } => {
            st.buttons = true;
            (x, y)
        }
        Input::Click { x, y } if !st.buttons => (x, y),
        Input::Word(_) | Input::Key(_) | Input::SelectAll => return Some(Picked::Clear), // STRIAFACEHISTORY (SR1318): the host's history_pick clear (STRIAUNDOMORE SR973): the next word, key or select-all clears the note and is re-offered
        _ => return None,
    };
    Some(pick_at(ed, at, note, x, y, at.role).unwrap_or(Picked::Clear))
}

/// STRIAHISTORYSPLIT (SR9056): a split preview Surface's press (the button events noted) or click-only click while a note
/// stands, picked on the preview's row ([`pick_at`] with `Role::Preview`); `None` for anything else (unsplit, another Surface,
/// no note, off the row), which [`super::Surfaces::takes`] then drops.
///
/// THE ONE BEHAVIOUR (seat, SR1309): pinned by the host tests `striahistorysplit_pick_undo_on_preview`,
/// `striahistorysplit_pick_redo_and_miss_on_preview`.
pub fn preview_history(ev: &Event, st: &mut State, ed: &EditorState, at: &PreviewAt, note: &Note) -> Option<Picked> {
    let p = ev.from.preview?;
    if ev.from.got != Some(p) {
        return None;
    }
    note.text?;
    let (x, y) = match ev.input? {
        Input::Press { x, y, .. } => {
            st.buttons = true;
            (x, y)
        }
        Input::Click { x, y } if !st.buttons => (x, y),
        _ => return None,
    };
    pick_at(ed, at, note, x, y, Role::Preview)
}

/// STRIABANDCURSORS (SR9167): the cursor the band's press rule names at the pointer; `default` on the split preview Surface,
/// with no pointer, or where a press begins no drag (the roll tool's own, SR9980).
fn band_cursor(st: &State, ed: &EditorState, at: &PreviewAt, role: Role) -> &'static str {
    if role == Role::Preview {
        return "default";
    }
    let Some((x, y)) = st.pointer else { return "default" };
    view::Drag::cursor_rolled_at(ed, at.face, x, y, st.roll_tool)
}

/// STRIAXFORMALIGNMORE (SR9148): the cursor keyword the pointer asks for now: a live drag's grab (band, placement, crop),
/// `default` under help, the crop grab then the placement rect at the picture pointer, else the band's press rule. Never asks
/// for the picture.
///
/// THE ONE BEHAVIOUR (the kernel band has no cursor keyword: ABSENT there): pinned by the host tests
/// `striaxformalignmore_cursor_follows_the_handle`, `striabandcursors_band_cursor_follows`,
/// `striacrophovercursor_face_cursor_names_the_crop_grab`.
pub fn cursor(st: &State, ed: &EditorState, at: &PreviewAt) -> &'static str {
    if let Some(d) = st.drag {
        return d.cursor();
    }
    if let Some(d) = st.xform_drag {
        return d.cursor();
    }
    if let Some(d) = st.crop_drag {
        return d.cursor();
    }
    if at.help {
        return "default";
    }
    let role = if at.split && st.xform_at.is_some() { Role::Preview } else { at.role };
    let pt = match role {
        Role::Preview => st.xform_at,
        Role::Whole => st.pointer,
        _ => None,
    };
    let (Some((x, y)), Some((w, h))) = (pt, at.still) else { return band_cursor(st, ed, at, role) };
    let l = at.shown(role);
    if let Some(d) = crop_hover(st, ed, l, role, at.help, at.still) {
        return d.cursor();
    }
    view::XformDrag::begin(ed, l, w, h, x, y).map_or_else(|| band_cursor(st, ed, at, role), |d| d.cursor())
}

/// STRIAXFORMALIGNMORE (SR9148): the cursor keyword when it changed since the last one (kept in [`State::xform_cursor`]);
/// `None` when it stands. The host fires it as its bus's cursor message.
pub fn cursor_changed(st: &mut State, ed: &EditorState, at: &PreviewAt) -> Option<&'static str> {
    let now = cursor(st, ed, at);
    if now == st.xform_cursor {
        return None;
    }
    st.xform_cursor = now;
    Some(now)
}

// ---- STRIAFACEBINC (LEDGER SR1311): the preview roads' tests, the host face's own tests mirrored with their numbers (named
// tail block) ----
// ---- STRIAFACEHISTORY (LEDGER SR1318): FACECORE 4c-iii, the history note's life (named tail block) ----
// Transcribed from stria nle_face.rs at 0274a9afb: `history_note` + `with_redo` (the note's text, STRIAUNDOTHREE SR9027 /
// STRIAFACENOTEHISTORY SR10051), `history_rows_verb` and the bare `history` word (STRIAUNDOHISTORYDRAG SR912), `stack_note`
// (STRIASTACKTOOL SR9093) and `history_pick`'s clear (STRIAUNDOMORE SR973: the next word, key or select-all clears the noted
// line and runs as before), now [`history`]'s arms. The note's STORAGE stays the face's one note (4c-v NOTES moves it).

/// STRIAUNDOTHREE (SR9027): the separator before the history line's redo part.
pub const REDO_SEP: &str = " || redo: ";
/// The history note's prefix (`EditorState::history_line`'s): a note that starts with it is the history note.
pub const HISTORY_NOTE: &str = "history: ";

/// Whether the face's note `n` is the history note (the one rule [`history`] reads; a face may ask it first to skip
/// building the pick's facts).
pub fn is_history_note(n: &str) -> bool {
    n.starts_with(HISTORY_NOTE)
}

/// The history note: the top `n` undo entries (`EditorState::history_line`), then, when any exist, the top `n` redo
/// entries after [`REDO_SEP`] as `r<q> <word>` joined ` | ` (an unnamed entry `(unnamed)`).
///
/// THE ONE BEHAVIOUR: the kernel band prints the bare `history_line` on its wire (no redo part, no note); the host's is the
/// one text, pinned by the host tests `striafacenotehistory_line_on_note` and `striaundothree_*`.
pub fn history_note(ed: &EditorState, n: usize) -> String {
    let line = ed.history_line(n);
    let r = ed.redo_history(n);
    if r.is_empty() {
        return line;
    }
    let items: Vec<String> = r.iter().map(|&(q, w)| format!("r{q} {}", w.unwrap_or("(unnamed)"))).collect();
    format!("{line}{REDO_SEP}{}", items.join(" | "))
}

/// The history words: `history` -> `Ok(HISTORY_N)`; `history <n>` -> `Ok(n)` for n in 1..=`UNDO_MAX`, else the refusal
/// text; `None` for any other word. The face writes [`history_note`] for `Ok` (view-only: no commit, no undo step).
pub fn history_word(v: &str) -> Option<Result<usize, String>> {
    if v == "history" {
        return Some(Ok(crate::editor::HISTORY_N));
    }
    let arg = v.strip_prefix("history ")?.trim();
    let max = crate::editor::UNDO_MAX;
    Some(match arg.parse::<usize>() {
        Ok(n) if (1..=max).contains(&n) => Ok(n),
        _ => Err(format!("history: {arg:?} is not a count 1..={max}")),
    })
}

/// STRIASTACKTOOL (SR9093): `stack: <n> layers` when the video step at the playhead `ph` shows more than two layers;
/// `stack: refused (<why>)` when the face's index refuses it (STRIASTACKINDEX SR9173); `None` for two or fewer, no step, or
/// `ph < 0`. `step` is asked once, only for `ph >= 0` (the host: its paint's cached step, else `schedule::stack_step` over its
/// sources).
///
/// THE ONE BEHAVIOUR: the kernel band has no stack note (ABSENT); pinned by the host test
/// `striastacktool_message_names_the_layers`.
pub fn stack_note(ph: i64, step: impl FnOnce() -> Result<Option<crate::schedule::Step>, crate::schedule::ScheduleError>) -> Option<String> {
    if ph < 0 {
        return None;
    }
    let step = match step() {
        Ok(s) => s?,
        Err(e) => return Some(format!("stack: refused ({e})")),
    };
    let n = step.layers();
    (n > 2).then(|| format!("stack: {n} layers"))
}

#[cfg(test)]
mod facepreview_tests {
    use super::super::facepress_tests::fixture;
    use super::super::route::Surfaces;
    use super::super::Mods;
    use super::*;
    use crate::{Crop, SizePolicy, Xform};

    const PIC: (u32, u32) = (64, 36);
    const SEP: &str = " || redo: ";
    const HISTORY: &str = "history: 1 track+ video || redo: r1 track+ audio";

    /// A face: unsplit (one unnumbered Surface, 320 x 160) or split (preview 0 / tracks 1), the still kept across inputs as the
    /// host keeps it, the picture asks counted.
    struct Face {
        st: State,
        ed: EditorState,
        split: bool,
        still: Option<(u32, u32)>,
        asks: usize,
        master: bool,
        labels: bool,
    }

    impl Face {
        fn new(split: bool) -> Face {
            Face { st: State::default(), ed: EditorState::new(fixture()), split, still: None, asks: 0, master: false, labels: false }
        }
        fn ph(&self) -> u32 {
            Layout::of(320, 160, &self.ed).preview_h.max(1)
        }
        fn face(&self) -> Layout {
            match self.split {
                false => Layout::of_role(Role::Whole, 320, 160, &self.ed),
                true => Layout::of_role(Role::Tracks, 320, 160 - self.ph(), &self.ed),
            }
        }
        fn preview(&self) -> Layout {
            match self.split {
                false => Layout::of_role(Role::Preview, 320, 160, &self.ed),
                true => Layout::of_role(Role::Preview, 320, self.ph(), &self.ed),
            }
        }
        fn from(&self, got: Option<u32>) -> Surfaces {
            match self.split {
                false => Surfaces { got, ..Surfaces::default() },
                true => Surfaces { got, face: Some(1), preview: Some(0), tracks: Some(1), bin: None },
            }
        }
        /// The picture's rect on the picture road's layout (labels off).
        fn rect(&self) -> yuv_core::scale::Rect {
            let l = if self.split { self.preview() } else { self.face() }.with_message(self.labels);
            SizePolicy::Letterbox.place(PIC.0 as usize, PIC.1 as usize, l.w as usize, l.preview_h as usize).dst
        }
        /// Run `f` over this face's facts (the picture asks counted, the still kept).
        fn with<R>(&mut self, f: impl FnOnce(&mut State, &mut EditorState, &mut PreviewAt) -> R) -> R {
            let asks = core::cell::Cell::new(0);
            let mut picture = |_: &EditorState| {
                asks.set(asks.get() + 1);
                Some(PIC)
            };
            let (face, preview) = (self.face(), self.preview());
            let role = if self.split { Role::Tracks } else { Role::Whole };
            let mut at = PreviewAt { help: false, labels: self.labels, split: self.split, face, preview, role, master: self.master, still: self.still, picture: &mut picture };
            let r = f(&mut self.st, &mut self.ed, &mut at);
            self.still = at.still;
            drop(at);
            self.asks += asks.get();
            r
        }
        fn crop(&mut self, input: Input, got: Option<u32>) -> Option<Pictured> {
            let ev = Event { input: Some(input), from: self.from(got) };
            self.with(|st, ed, at| crop(&ev, st, ed, at))
        }
        fn xform(&mut self, input: Input, got: Option<u32>) -> Option<Pictured> {
            let ev = Event { input: Some(input), from: self.from(got) };
            self.with(|st, ed, at| xform(&ev, st, ed, at))
        }
    }

    fn press(x: f64, y: f64) -> Input<'static> {
        Input::Press { x, y, mods: Mods::Known(0) }
    }
    fn up(x: f64, y: f64) -> Input<'static> {
        Input::Release { x, y, mods: Mods::Known(0) }
    }
    const ESC: Input<'static> = Input::Key(KeyIn::Host { name: "Escape", text: false });

    /// The host tests `striacropmore_drag_left_edge_commits_once` and `striacropmore_press_off_the_edge_and_escape`, their
    /// numbers: A@0 selected; a press on the picture's left edge begins a crop drag (the still asked once, never again); a move
    /// of a tenth of the picture is l = 100 while live, nothing committed; the release commits ONCE; a press in the middle is
    /// no crop drag; Escape drops a live one uncommitted.
    #[test]
    fn facepreview_crop_drag_as_host() {
        let mut f = Face::new(false);
        f.ed.select(0, 0).unwrap();
        let q = f.rect();
        let (qx, qw, ym) = (q.x as f64, q.w as f64, (q.y + q.h / 2) as f64);
        assert_eq!(f.crop(press(qx + qw / 2.0, ym), None), None, "a press in the middle of the uncropped picture is no crop drag");
        assert_eq!(f.asks, 1, "the still asked once (the press reached the picture road)");
        assert_eq!(f.crop(press(qx, ym), None), Some(Pictured::Began));
        assert_eq!((f.asks, f.st.crop_drag.map(|d| d.sides)), (1, Some(1)), "never again; the left edge");
        assert_eq!(f.crop(Input::Move { x: qx + qw / 10.0, y: ym }, None), Some(Pictured::Moved(true)));
        assert_eq!(f.st.crop_drag.map(|d| d.crop().l), Some(100));
        assert_eq!(f.ed.undo_depth(), 0, "nothing committed while live");
        assert_eq!(f.crop(up(qx + qw / 10.0, ym), None), Some(Pictured::Done { moved: true, result: Ok(()) }));
        assert_eq!(f.st.crop_drag, None);
        assert_eq!(f.ed.selected().map(|c| c.crop), Some(Crop { l: 100, t: 0, r: 0, b: 0 }));
        assert_eq!(f.ed.undo_depth(), 1);
        assert_eq!(f.crop(press(qx, ym), None), Some(Pictured::Began));
        f.crop(Input::Move { x: qx + 20.0, y: ym }, None);
        assert!(matches!(f.crop(ESC, None), Some(Pictured::Escaped(_))));
        assert_eq!((f.st.crop_drag, f.ed.undo_depth()), (None, 1), "Escape commits nothing");
        assert_eq!(f.asks, 1, "the kept still is never asked for again");
    }

    /// The host test `striaxformthree_face_drag_one_undo`: a press on an unplaced clip's picture begins no placement drag; with
    /// the clip placed at half scale, a press inside its rect, a move of a tenth of the picture and the release move the rect in
    /// ONE undo step (`moved`: the face's placement note); Escape drops a live drag uncommitted.
    #[test]
    fn facepreview_xform_drag_as_host() {
        let mut f = Face::new(false);
        f.ed.select(0, 0).unwrap();
        let q = f.rect();
        let (cx, cy) = (q.x as f64 + q.w as f64 / 2.0, q.y as f64 + q.h as f64 / 2.0);
        assert_eq!(f.xform(press(cx, cy), None), None, "an unplaced clip: no placement drag");
        f.ed.timeline.tracks[0].clips[0].xform = Xform { x: 250, y: 250, s: 500 };
        let depth = f.ed.undo_depth();
        let xf = f.ed.selected().map(|c| c.xform).unwrap();
        let (rx, ry) = (q.x as f64 + q.w as f64 * 0.5, q.y as f64 + q.h as f64 * 0.5);
        assert_eq!(f.xform(press(rx, ry), None), Some(Pictured::Began));
        assert!(f.st.xform_drag.is_some());
        assert_eq!(f.xform(Input::Move { x: rx + q.w as f64 / 10.0, y: ry }, None), Some(Pictured::Moved(true)));
        assert_eq!(f.xform(up(rx + q.w as f64 / 10.0, ry), None), Some(Pictured::Done { moved: true, result: Ok(()) }));
        assert_eq!(f.ed.undo_depth(), depth + 1);
        let moved = f.ed.selected().map(|c| c.xform).unwrap();
        assert!(moved.x > xf.x && moved.y == xf.y && moved.s == xf.s, "{moved:?} from {xf:?}");
        assert_eq!(f.xform(press(rx + q.w as f64 / 10.0, ry), None), Some(Pictured::Began));
        f.xform(Input::Move { x: rx - 20.0, y: ry }, None);
        assert!(matches!(f.xform(ESC, None), Some(Pictured::Escaped(_))));
        assert_eq!((f.st.xform_drag, f.ed.undo_depth()), (None, depth + 1), "Escape commits nothing");
    }

    /// The host test `striametersmore_split_master_latch_clicks_off`: split, the master latched: a press on its bar on the
    /// preview Surface is taken and begins nothing, a release or click there clears the latch; off the bar, from the tracks, or
    /// with no latch: nothing.
    #[test]
    fn facepreview_meter_as_host() {
        let mut f = Face::new(true);
        f.master = true;
        let (x0, y0, _, _) = view::meter_rect(f.preview(), None).expect("the master's bar on the preview");
        let (x, y) = (x0 as f64 + 0.5, y0 as f64 + 0.5);
        let ev = |f: &Face, input, got| Event { input: Some(input), from: f.from(Some(got)) };
        let m = |f: &mut Face, input, got| {
            let e = ev(f, input, got);
            f.with(|_, _, at| preview_meter(&e, at))
        };
        assert_eq!(m(&mut f, press(x, y), 0), Some(Meter::Pressed));
        assert_eq!(m(&mut f, up(x, y), 0), Some(Meter::Unclip));
        assert_eq!(m(&mut f, Input::Click { x, y }, 0), Some(Meter::Unclip));
        assert_eq!(m(&mut f, press(1.0, 1.0), 0), None, "off the bar");
        assert_eq!(m(&mut f, press(x, y), 1), None, "the tracks Surface");
        f.master = false;
        assert_eq!(m(&mut f, press(x, y), 0), None, "no latch");
    }

    /// The host tests `striaundomore_pick_lands_before_the_entry`, `striaundomore_pick_misses_and_clears`,
    /// `striaundothree_pick_redo`, `striahistorysplit_pick_undo_on_preview`: one undo entry and one redo entry noted and shown
    /// (a 6 px fixed-width face); a press on the undo entry runs `undo 1`, on the redo entry `redo 1`, on the prefix is off any
    /// entry, off the row clears; the split preview picks on its own row, the tracks Surface's history row is no pick.
    #[test]
    fn facepreview_history_pick_as_host() {
        for split in [false, true] {
            let mut f = Face::new(split);
            f.labels = true;
            assert!(matches!(f.ed.verb("track+ video"), Some(Ok(()))));
            assert!(matches!(f.ed.verb("track+ audio"), Some(Ok(()))));
            assert!(matches!(f.ed.verb("undo"), Some(Ok(()))));
            let row = if split { f.preview() } else { f.face() }.with_message(true);
            let y = row.message_y as f64 + 2.0;
            let x_of = |b: usize| 4.0 + 6.0 * b as f64 + 1.0;
            let hit = |t: &str, x: f32| ((x.max(0.0) / 6.0) as usize).min(t.len());
            let note = Note { text: Some(HISTORY), shown: true, sep: SEP, hit: Some(&hit) };
            let pick = |f: &mut Face, input: Input, got: Option<u32>, pv: bool| {
                let ev = Event { input: Some(input), from: f.from(got) };
                f.with(|st, ed, at| if pv { preview_history(&ev, st, ed, at, &note) } else { history(&ev, st, ed, at, &note) })
            };
            let (undo_b, redo_b) = (HISTORY.find("1 track+ video").unwrap() + 1, HISTORY.find("r1").unwrap() + 1);
            let (got, pv) = if split { (Some(0), true) } else { (None, false) };
            assert_eq!(pick(&mut f, press(x_of(undo_b), y), got, pv), Some(Picked::Undo(1)));
            assert_eq!(pick(&mut f, press(x_of(redo_b), y), got, pv), Some(Picked::Redo(1)));
            assert_eq!(pick(&mut f, press(x_of(2), y), got, pv), Some(Picked::Off), "the prefix");
            assert!(f.st.buttons, "a press notes the button events");
            assert_eq!(pick(&mut f, Input::Click { x: x_of(undo_b), y }, got, pv), None, "a click from a surface that sends buttons");
            if split {
                assert_eq!(pick(&mut f, press(x_of(undo_b), y), Some(1), false), Some(Picked::Clear), "the tracks role has no history row: the note clears");
                assert_eq!(pick(&mut f, press(x_of(undo_b), y), Some(1), true), None, "not the preview Surface");
            } else {
                assert_eq!(pick(&mut f, press(x_of(undo_b), y + 40.0), None, false), Some(Picked::Clear), "off the row");
            }
        }
        assert_eq!(history_entry_at(HISTORY, 9), Some(1));
        assert_eq!(redo_entry_at(HISTORY, HISTORY.find(SEP).unwrap(), SEP, HISTORY.len()), Some(1));
    }

    /// The host tests `striaxformaligned_split_preview_hover` and `striaxformhoverleave_bin_surface_unlights_the_handle`: split,
    /// A placed and selected, a still shown: a bare move onto a corner of the placed rect on the preview Surface lights it
    /// (repaint), a press there only keeps its point; another Surface's move unlights it and is re-offered; a resize from
    /// another Surface keeps the point; on one Surface the road never fires.
    #[test]
    fn facepreview_split_pointer_as_host() {
        let mut f = Face::new(true);
        f.ed.select(0, 0).unwrap();
        f.ed.timeline.tracks[0].clips[0].xform = Xform { x: 250, y: 250, s: 500 };
        f.still = Some(PIC);
        let q = f.rect();
        let (cx, cy) = (q.x as f64 + q.w as f64 * 0.25, q.y as f64 + q.h as f64 * 0.25);
        let sp = |f: &mut Face, input: Input, got: u32| {
            let ev = Event { input: Some(input), from: f.from(Some(got)) };
            f.with(|st, ed, at| xform_split(&ev, st, ed, at))
        };
        assert_eq!(sp(&mut f, Input::Move { x: cx, y: cy }, 0), Some(SplitPointer::Repaint(true)), "the corner lit");
        assert!(f.with(|st, ed, at| lit(st, ed, at, Role::Preview)).0.is_some());
        assert_eq!(sp(&mut f, press(cx, cy), 0), None, "a press keeps its point and goes on");
        assert_eq!(sp(&mut f, Input::Resize { w: 320, h: 54 }, 2), None, "another Surface's resize");
        assert_eq!(f.st.xform_at, Some((cx, cy)));
        assert_eq!(sp(&mut f, Input::Move { x: 5.0, y: 5.0 }, 2), Some(SplitPointer::Reoffer), "the bin's move unlights it");
        assert_eq!(f.st.xform_at, None);
        let mut one = Face::new(false);
        assert_eq!(sp(&mut one, Input::Move { x: cx, y: cy }, 0), None, "one Surface");
    }

    /// The host tests `striaxformalignmore_cursor_follows_the_handle`, `striabandcursors_band_cursor_follows`: no pointer is
    /// `default`; a live placement drag names its grab; the keyword is fired once per change (kept in `xform_cursor`); the
    /// cursor never asks for the picture.
    #[test]
    fn facepreview_cursor_as_host() {
        let mut f = Face::new(false);
        assert_eq!(f.with(|st, ed, at| cursor_changed(st, ed, at)), None, "default stands");
        f.ed.select(0, 0).unwrap();
        f.ed.timeline.tracks[0].clips[0].xform = Xform { x: 250, y: 250, s: 500 };
        let q = f.rect();
        let (rx, ry) = (q.x as f64 + q.w as f64 * 0.5, q.y as f64 + q.h as f64 * 0.5);
        f.xform(press(rx, ry), None);
        let want = f.st.xform_drag.unwrap().cursor();
        assert_eq!(f.with(|st, ed, at| cursor_changed(st, ed, at)), Some(want));
        assert_eq!(f.st.xform_cursor, want);
        assert_eq!(f.with(|st, ed, at| cursor_changed(st, ed, at)), None, "fired once");
        let asks = f.asks;
        f.with(|st, ed, at| cursor(st, ed, at));
        assert_eq!(f.asks, asks, "the cursor asks for no picture");
    }

    // ---- STRIAFACEHISTORY (LEDGER SR1318): the history note's life (named tail block of the tests) ----

    fn hist_face() -> Face {
        let mut f = Face::new(false);
        f.labels = true;
        for w in ["track+ video", "track+ audio", "undo"] {
            assert!(matches!(f.ed.verb(w), Some(Ok(()))), "{w}");
        }
        f
    }

    /// striaundomore_pick_lands_before_the_entry / _pick_misses_and_clears / striafacenotehistory_line_on_note through the
    /// core: the note is `history_note` (the host's text: the undo entries, then the redo part after REDO_SEP); a press on an
    /// entry picks it; with the note standing the face's next word, key (host or ring) or select-all clears it and is
    /// re-offered (`Clear`); a move, scroll, release or resize keeps it (`None`); another note, or none, is no history note.
    #[test]
    fn facehistory_shown_picked_cleared_reoffered() {
        let mut f = hist_face();
        let text = history_note(&f.ed, crate::editor::HISTORY_N);
        assert_eq!(text, HISTORY);
        assert_eq!(REDO_SEP, SEP);
        let hit = |t: &str, x: f32| ((x.max(0.0) / 6.0) as usize).min(t.len());
        let y = f.face().with_message(true).message_y as f64 + 2.0;
        let x_of = |b: usize| 4.0 + 6.0 * b as f64 + 1.0;
        let go = |f: &mut Face, input: Input, text: Option<&str>| {
            let note = Note { text, shown: true, sep: REDO_SEP, hit: Some(&hit) };
            let ev = Event { input: Some(input), from: f.from(None) };
            f.with(|st, ed, at| history(&ev, st, ed, at, &note))
        };
        assert_eq!(go(&mut f, press(x_of(text.find("1 track+ video").unwrap() + 1), y), Some(&text)), Some(Picked::Undo(1)));
        let clears = [Input::Key(KeyIn::Host { name: "j", text: true }), Input::Key(KeyIn::Host { name: "Escape", text: false }), Input::Key(KeyIn::Ring(b's')), Input::Word("split"), Input::SelectAll];
        for input in clears {
            assert_eq!(go(&mut f, input, Some(&text)), Some(Picked::Clear), "{input:?}");
        }
        for input in [Input::Move { x: 1.0, y: 1.0 }, Input::Scroll { dy: 1.0 }, Input::Release { x: 1.0, y: 1.0, mods: Mods::Known(0) }, Input::Resize { w: 9, h: 9 }] {
            assert_eq!(go(&mut f, input, Some(&text)), None, "{input:?} keeps the note");
        }
        for input in clears {
            assert_eq!(go(&mut f, input, Some("watch: A: reloaded 5 bytes")), None, "{input:?}: not the history note");
            assert_eq!(go(&mut f, input, None), None, "{input:?}: no note");
        }
        assert!(text.starts_with(HISTORY_NOTE));
    }

    /// STRIAUNDOHISTORYDRAG (SR912): `history` is HISTORY_N; `history <n>` a count 1..=UNDO_MAX; any other count refused by
    /// name (the host's text byte for byte); other words are not this road. The note without redo entries is the bare line.
    #[test]
    fn facehistory_word_and_note() {
        let max = crate::editor::UNDO_MAX;
        assert_eq!(history_word("history"), Some(Ok(crate::editor::HISTORY_N)));
        assert_eq!(history_word("history 3"), Some(Ok(3)));
        assert_eq!(history_word(&format!("history {max}")), Some(Ok(max)));
        assert_eq!(history_word("history 0"), Some(Err(format!("history: \"0\" is not a count 1..={max}"))));
        assert_eq!(history_word("history x"), Some(Err(format!("history: \"x\" is not a count 1..={max}"))));
        assert_eq!(history_word(&format!("history {}", max + 1)), Some(Err(format!("history: \"{}\" is not a count 1..={max}", max + 1))));
        assert_eq!(history_word("historyx"), None);
        assert_eq!(history_word("undo"), None);
        let mut f = hist_face();
        assert!(matches!(f.ed.verb("redo"), Some(Ok(()))));
        assert_eq!(history_note(&f.ed, 1), f.ed.history_line(1), "no redo entries: the bare line");
    }

    /// STRIASTACKTOOL (SR9093) / STRIASTACKINDEX (SR9173), the host test `striastacktool_message_names_the_layers`'s timeline:
    /// three layers at tick 12 named, two at tick 5 nothing, a refusal named, a negative playhead asks nothing.
    #[test]
    fn facehistory_stack_note() {
        use crate::schedule::stack_step;
        use crate::{Clip, Kind, SourceId, SourceIndex};
        struct Every;
        impl SourceIndex for Every {
            fn duration(&self, _: SourceId) -> Option<i64> {
                Some(50)
            }
            fn keyframe_ns(&self, _: SourceId, _: Kind, t_ns: i64) -> Option<i64> {
                Some(t_ns)
            }
        }
        let mut tl = crate::Timeline::new(25);
        let (a, b, c) = (tl.add_source("A", 50), tl.add_source("B", 50), tl.add_source("C", 50));
        for _ in 0..3 {
            tl.add_track(Kind::Video);
        }
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 30, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(b, 0, 30, 0)];
        tl.tracks[2].clips = alloc::vec![Clip::new(c, 0, 10, 10)];
        let tl = tl.set_opacity(&[(1, 0)], 40).unwrap().set_opacity(&[(2, 0)], 50).unwrap();
        assert_eq!(stack_note(12, || stack_step(&tl, 12, &Every)).as_deref(), Some("stack: 3 layers"));
        assert_eq!(stack_note(5, || stack_step(&tl, 5, &Every)), None, "two layers say nothing");
        assert_eq!(stack_note(12, || Err(crate::schedule::ScheduleError::OutOfSource(c))), Some(format!("stack: refused ({})", crate::schedule::ScheduleError::OutOfSource(c))));
        assert_eq!(stack_note(3, || Ok(None)), None);
        assert_eq!(stack_note(-1, || panic!("asked at a negative playhead")), None);
    }

    /// The reference: stria nle_face.rs `history_pick` at 0274a9afb over its messages: the note must be the history note;
    /// a press / click-only click is the pick (`pick`, the core's `pick_at` already pinned above); the word, a key and
    /// select-all clear and re-offer; anything else keeps it.
    fn history_reference(input: &Input, buttons: &mut bool, note: Option<&str>, pick: impl FnOnce() -> Option<Picked>) -> Option<Picked> {
        note.filter(|n| n.starts_with("history: "))?;
        match *input {
            Input::Press { .. } => {
                *buttons = true;
                return Some(pick().unwrap_or(Picked::Clear));
            }
            Input::Click { .. } if !*buttons => return Some(pick().unwrap_or(Picked::Clear)),
            _ => {}
        }
        match input {
            Input::Word(_) | Input::Key(_) | Input::SelectAll => Some(Picked::Clear),
            _ => None,
        }
    }

    /// THE TABLE: every Input variant x the note history / other / none x labels on / off x buttons off / on: `history` equals
    /// the host reference; Unknown mods equal Known(0).
    #[test]
    fn facehistory_input_table() {
        let text = HISTORY;
        let hit = |t: &str, x: f32| ((x.max(0.0) / 6.0) as usize).min(t.len());
        let f0 = hist_face();
        let y = f0.face().with_message(true).message_y as f64 + 2.0;
        let inputs = [
            Input::Press { x: 4.0 + 6.0 * 11.0, y, mods: Mods::Known(0) },
            Input::Press { x: 4.0 + 6.0 * 11.0, y, mods: Mods::Unknown },
            Input::Press { x: 1.0, y: y + 40.0, mods: Mods::Known(0) },
            Input::Click { x: 4.0 + 6.0 * 11.0, y },
            Input::Release { x: 1.0, y, mods: Mods::Known(0) },
            Input::Move { x: 1.0, y },
            Input::Scroll { dy: 1.0 },
            Input::Resize { w: 9, h: 9 },
            Input::Key(KeyIn::Host { name: "j", text: true }),
            Input::Key(KeyIn::Host { name: "Return", text: false }),
            Input::Key(KeyIn::Ring(b'u')),
            Input::Word("split"),
            Input::SelectAll,
        ];
        let mut n = 0;
        for input in inputs {
            for note in [Some(text), Some("watch: A: reloaded 5 bytes"), None] {
                for labels in [false, true] {
                    for b in [false, true] {
                        let mut f = hist_face();
                        f.labels = labels;
                        f.st.buttons = b;
                        let nt = Note { text: note, shown: true, sep: REDO_SEP, hit: labels.then_some(&hit as &dyn Fn(&str, f32) -> usize) };
                        let ev = Event { input: Some(input), from: f.from(None) };
                        let got = f.with(|st, ed, at| history(&ev, st, ed, at, &nt));
                        let mut g = hist_face();
                        g.labels = labels;
                        let mut rb = b;
                        let want = history_reference(&input, &mut rb, note, || g.with(|_, ed, at| { let (px, py) = match input { Input::Press { x, y, .. } | Input::Click { x, y } => (x, y), _ => (0.0, 0.0) }; pick_at(ed, at, &nt, px, py, at.role) }));
                        assert_eq!((got, f.st.buttons), (want, rb), "{input:?} note={note:?} labels={labels} buttons={b}");
                        n += 1;
                    }
                }
            }
        }
        assert_eq!(n, 13 * 12);
        let unknown: Vec<_> = [Mods::Known(0), Mods::Unknown].iter().map(|&m| {
            let mut f = hist_face();
            let nt = Note { text: Some(text), shown: true, sep: REDO_SEP, hit: Some(&hit) };
            let ev = Event { input: Some(Input::Press { x: 4.0 + 6.0 * 11.0, y, mods: m }), from: f.from(None) };
            f.with(|st, ed, at| history(&ev, st, ed, at, &nt))
        }).collect();
        assert_eq!(unknown[0], unknown[1]);
    }
}
