// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE HOVER CARD (AMBERHOVER, LEDGER SR1366; Peter, R144: "everything hovered over could have something pop up to
//! give user context"). CHARTER: Matrix — shared-core (the Finder's by-size view) over Amber Bytes' words (R139).
//!
//! What the card IS lives here, for every face: what it says for each kind of thing, how big it is, where it is
//! placed, what it asks a preview for and the one answer it keeps. A face supplies only its clock
//! (`Input::Tick`) and the answer to [`Previews`]: the core never reads a file's contents.
//!
//! **The preview hook.** Asked only for the item the card shows, only once the card shows, at the card's preview
//! box ([`BOX_W`] x [`BOX_H`] px; a text head at most [`MAX_BYTES`] bytes and [`MAX_LINES`] lines). It may answer
//! [`Preview::Pending`] (the card shows its facts at once and the face asks again on its frame pass), a still, a
//! length, lines, or nothing (the card is complete without one). A still larger than asked, or with the wrong byte
//! count, is refused ([`accept`]); a smaller one is centred in the box, never stretched. The core keeps at most ONE
//! answer, dropped when the card closes.
//!
//! **AMBERTHUMBS (SR1484).** A sound answers with a [`Preview::Strip`] (its waveform: one height a window, at most the
//! box's width of them) drawn in a row of [`STRIP_H`] px the card reserves under its lines. The same hook is asked for
//! the treemap's pictured cells (`cells.rs`: pictures and films only, cells of at least `CELL_MIN_W x CELL_MIN_H`, the
//! visible ones nearest the pointer first), each at its own picture area; [`Previews::pass`] opens each frame pass, so
//! a face knows what is still wanted and stops the rest. The pictures themselves are made by `thumb_core` in the face's
//! worker: this core still never reads a file's contents.
//!
//! **The size never jumps.** The card's rectangle is fixed when it appears: the preview box (a picture's or a
//! film's, at the TOP: the picture is the context) and the lines a length or a text head will need are reserved
//! before any answer, so the answer only fills them.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::model::touches;
use crate::class::Class;
use crate::face::{Item, Target};
use crate::model::{NodeKind, Usage};
use crate::treemap::Rect;
use crate::words;

/// The preview box (pixels): the size every still is asked at.
pub const BOX_W: u32 = 160;
pub const BOX_H: u32 = 120;
/// AMBERTHUMBS (SR1484): a sound's strip row, under its lines (its width is the box's).
pub const STRIP_H: i32 = 28;
/// A text head: at most this many bytes, and lines shown.
pub const MAX_BYTES: u32 = 2048;
pub const MAX_LINES: u16 = 6;
/// The card's width at most, its padding, its line height, the gap under the preview box.
pub const CARD_W: i32 = 300;
pub const PAD: i32 = 8;
pub const LINE: i32 = 14;
pub const GAP: i32 = 6;
/// How far from the pointer the card opens.
pub const OFFSET: i32 = 14;

/// What a preview of the item would be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewKind {
    Picture,
    Film,
    Sound,
    Text,
}

/// The ask the face answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub path: String,
    pub kind: PreviewKind,
    pub max_w: u32,
    pub max_h: u32,
    pub max_bytes: u32,
    pub max_lines: u16,
}

/// A picture: straight RGBA, top row first, `w * h * 4` bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Still {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// The face's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preview {
    /// Not yet: ask again on the next frame pass.
    Pending,
    /// A picture, or a film's poster frame with the film's length.
    Still { still: Still, length_ns: Option<u64> },
    /// A sound's length.
    Length(u64),
    /// AMBERTHUMBS (SR1484): a sound's strip (one height 0..=255 a window, at most `max_w` of them) and its length.
    Strip { peaks: Vec<u8>, length_ns: u64 },
    /// A text's first lines.
    Lines(Vec<String>),
    /// No preview (the card is complete without one; a refusal is this, with no words of its own).
    None,
}

/// The preview hook a face implements (the host over its media handlers' roads; UnaOS over Quick Look's).
pub trait Previews {
    fn preview(&mut self, ask: &Ask) -> Preview;
    /// AMBERTHUMBS (SR1484): a frame pass begins; the asks that follow are everything still wanted (a face stops the
    /// work for anything not asked again).
    fn pass(&mut self) {}
}

/// The kind of preview a file named `name` would have, from type_core's one table.
pub fn kind_of(name: &str) -> Option<PreviewKind> {
    let m = type_core::by_extension(name)?;
    if m.starts_with("image/") {
        Some(PreviewKind::Picture)
    } else if m.starts_with("video/") {
        Some(PreviewKind::Film)
    } else if m.starts_with("audio/") {
        Some(PreviewKind::Sound)
    } else if m.starts_with("text/") || m == "application/json" || m.contains("markdown") {
        Some(PreviewKind::Text)
    } else {
        None
    }
}

/// The answer the core keeps: a still larger than asked, or with the wrong byte count, is refused (None).
pub fn accept(ask: &Ask, p: Preview) -> Preview {
    match p {
        Preview::Still { ref still, .. }
            if still.w == 0 || still.h == 0 || still.w > ask.max_w || still.h > ask.max_h || still.rgba.len() != (still.w * still.h * 4) as usize =>
        {
            Preview::None
        }
        Preview::Lines(l) => Preview::Lines(l.into_iter().take(ask.max_lines as usize).collect()),
        Preview::Strip { ref peaks, .. } if peaks.is_empty() || peaks.len() > ask.max_w as usize => Preview::None,
        p => p,
    }
}

/// "3:21", "1:02:03".
pub fn length(ns: u64) -> String {
    let s = ns / 1_000_000_000;
    let (h, m, sec) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{sec:02}") } else { format!("{m}:{sec:02}") }
}

/// What the card says, before it is wrapped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    pub title: String,
    pub facts: Vec<String>,
    pub kind: Option<PreviewKind>,
    /// The path a preview is asked for.
    pub path: Option<String>,
}

impl Content {
    /// The preview box sits at the TOP (a picture, a film: the picture is the context).
    pub fn box_top(&self) -> bool {
        matches!(self.kind, Some(PreviewKind::Picture | PreviewKind::Film))
    }
    /// AMBERTHUMBS (SR1484): a strip row is reserved under the lines (a sound).
    pub fn strip(&self) -> bool {
        self.kind == Some(PreviewKind::Sound)
    }
    /// Lines reserved under the facts for what a preview answers with.
    pub fn reserved(&self) -> usize {
        match self.kind {
            Some(PreviewKind::Film | PreviewKind::Sound) => 1,
            Some(PreviewKind::Text) => MAX_LINES as usize,
            _ => 0,
        }
    }
}

fn parent_words(u: &Usage, path: &str) -> String {
    match path.trim_end_matches('/').rsplit_once('/') {
        Some(("", _)) => String::from("In /"),
        Some((p, _)) => format!("In {p}"),
        None if u.parts.is_some() => String::from("In /"),
        None => String::from("In this folder"),
    }
}


/// What removing the node at `i` frees, as one short sentence.
fn removal(u: &Usage, i: usize) -> String {
    let n = &u.nodes[i];
    let unit = u.unit();
    if n.is_trash {
        let own = u.trash_dirs.iter().find(|t| t.path == n.path).map(|t| t.own).unwrap_or(n.own);
        let x = words::blocks(n.blocks.saturating_sub(own), unit);
        return if u.has_snapshots() {
            format!("Emptying it frees at most {x} (a snapshot may keep some). This cannot be undone.")
        } else {
            format!("Emptying it frees {x}. This cannot be undone.")
        };
    }
    let x = words::blocks(n.blocks, unit);
    if u.has_snapshots() {
        let runs: Vec<(u64, u64)> = u
            .old
            .iter()
            .filter(|o| o.path == n.path)
            .flat_map(|o| o.runs.iter().copied())
            .chain(u.vfiles.iter().filter(|f| f.path == n.path).flat_map(|f| f.live.iter().copied().chain(f.versions.iter().flat_map(|v| v.runs.iter().copied()))))
            .collect();
        if touches(&runs, &u.pinned) {
            return String::from("A snapshot keeps it; removing it frees nothing while the snapshot stays.");
        }
        return if n.in_trash {
            format!("Removing it frees at most {x} (a snapshot may keep some). This cannot be undone.")
        } else {
            format!("Frees at most {x} once the Trash is emptied (a snapshot may keep some).")
        };
    }
    if n.in_trash { format!("Removing it frees {x}. This cannot be undone.") } else { format!("Frees {x} once the Trash is emptied.") }
}

fn versions_lines(u: &Usage, name: &str, vs: &[crate::model::VersionView], held: u64) -> Content {
    let unit = u.unit();
    let k = vs.len();
    let mut facts = alloc::vec![format!("{k} kept version{} holding {}", if k == 1 { "" } else { "s" }, words::blocks(held, unit))];
    for v in vs.iter().rev().take(4) {
        facts.push(format!("Replaced {} \u{00b7} was {}", words::ago(v.mtime, u.config.now), words::size(v.size)));
    }
    facts.push(String::from("You can remove them, oldest first, from the list of things you could remove; once removed they cannot be brought back."));
    Content { title: format!("Kept versions of {name}"), facts, kind: None, path: None }
}

/// What the card says about `item`, shown in a view whose items hold `view_total` blocks.
pub fn content(u: &Usage, item: &Item, view_total: u64) -> Content {
    let unit = u.unit();
    let now = u.config.now;
    let sz = |n: u64| words::blocks(n, unit);
    let story = |c: Class, x: u64| -> String {
        let x = sz(x);
        match c {
            Class::Versions => format!("Earlier contents of your files, kept when a file was saved over. They hold {x}. You can remove them, oldest first, from the list of things you could remove; once removed they cannot be brought back."),
            Class::Trash => format!("Things you moved to the Trash. They can be put back until the Trash is emptied. Emptying it frees {x} and cannot be undone."),
            Class::Snapshot => format!("Copies of the disk as it was at a moment. They keep at least {x} that nothing else uses. Dropping one cannot be undone."),
            Class::Overhead => format!("The disk's own records of where every file is: {x}. They cannot be removed; they shrink when files are removed."),
            Class::Reserve => format!("Room your computer keeps so it can always delete things, even when the disk is full: {x}. Your files cannot use it."),
            Class::Free => format!("Room for new files: {x}."),
            _ => format!("{x}."),
        }
    };
    match item.target {
        // The Trash's sentence says what EMPTYING frees: its contents, not the Trash folder's own record (it stays).
        Target::Part(Class::Trash) => {
            let x: u64 = u.trash_dirs.iter().map(|t| t.blocks.saturating_sub(t.own)).sum();
            Content { title: String::from(words::part(Class::Trash)), facts: alloc::vec![story(Class::Trash, x)], kind: None, path: None }
        }
        Target::Part(c) => Content { title: String::from(words::part(c)), facts: alloc::vec![story(c, item.weight)], kind: None, path: None },
        Target::Smaller(n) => Content {
            title: words::smaller(n),
            facts: alloc::vec![format!("{n} items too small to draw here; together {}.", sz(item.weight))],
            kind: None,
            path: None,
        },
        Target::Versions(None) => Content { title: String::from(words::part(Class::Versions)), facts: alloc::vec![story(Class::Versions, item.weight)], kind: None, path: None },
        Target::Versions(Some(i)) => {
            let n = &u.nodes[i];
            versions_lines(u, &n.name, &n.versions, n.vers)
        }
        Target::VersionFile(fi) => {
            let f = &u.vfiles[fi];
            let views: Vec<crate::model::VersionView> = f
                .versions
                .iter()
                .map(|v| crate::model::VersionView { seq: v.seq, mtime: v.mtime, size: v.size, kept: v.kept, only: 0 })
                .collect();
            versions_lines(u, words::name_of(&f.path), &views, item.weight)
        }
        Target::Node(i) | Target::Own(i) => {
            let n = &u.nodes[i];
            if let NodeKind::Rest { count } = n.kind {
                return Content {
                    title: words::rest(count),
                    facts: alloc::vec![format!("{count} more items this view did not keep one by one; together exactly {}.", sz(n.blocks))],
                    kind: None,
                    path: None,
                };
            }
            let title = if n.is_trash { String::from("Trash") } else if n.name.is_empty() { String::from(if u.parts.is_some() { "This disk" } else { "This folder" }) } else { n.name.clone() };
            let mut facts = alloc::vec![parent_words(u, &n.path)];
            // A file's own sub-cell (its versions drawn beside it) speaks for the whole file.
            let weight = if matches!(item.target, Target::Own(_)) { n.blocks } else { item.weight };
            let mut share = format!("{} \u{00b7} {} of this view", sz(n.blocks), words::share(weight, view_total));
            if let Some(p) = u.parts {
                share.push_str(&format!(" \u{00b7} {} of the disk", words::share(n.blocks, p.block_count)));
            }
            facts.push(share);
            if n.kind == NodeKind::Dir {
                facts.push(if n.items == 2 { String::from("1 item") } else { format!("{} items", n.items.saturating_sub(1)) });
                let big: Vec<String> = n
                    .children
                    .iter()
                    .map(|&c| &u.nodes[c])
                    .filter(|c| !matches!(c.kind, NodeKind::Rest { .. }))
                    .take(3)
                    .map(|c| format!("{} {} ({})", if c.is_trash { "Trash" } else { c.name.as_str() }, sz(c.blocks), words::share(c.blocks, n.blocks)))
                    .collect();
                if !big.is_empty() {
                    facts.push(format!("Largest: {}", big.join(", ")));
                }
                match (n.oldest, n.newest) {
                    (o, w) if o > 0 && w > 0 && words::ago(o, now) != words::ago(w, now) => {
                        facts.push(format!("Changed between {} and {}", words::ago(o, now), words::ago(w, now)))
                    }
                    (_, w) if w > 0 => facts.push(format!("Changed {}", words::ago(w, now))),
                    _ => {}
                }
                if n.is_trash {
                    facts.push(String::from("Things you moved to the Trash. They can be put back until the Trash is emptied."));
                }
                facts.push(removal(u, i));
                return Content { title, facts, kind: None, path: None };
            }
            if n.mtime > 0 {
                facts.push(format!("Changed {}", words::ago(n.mtime, now)));
            }
            if n.vers > 0 {
                let k = n.versions.len();
                facts.push(format!("+{k} kept version{} holding {}", if k == 1 { "" } else { "s" }, sz(n.vers)));
            }
            if let Some(t) = n.trashed_at {
                facts.push(format!("Moved to the Trash {}", words::ago(t, now)));
            }
            // AMBERTHUMBS (SR1484, C5): what is never opened says so (the scan does not read where a link points).
            match n.kind {
                NodeKind::Link => facts.push(String::from("A link to another place; it is shown here, never followed.")),
                NodeKind::Other => facts.push(String::from("A special file (a device, a pipe or a socket); it is never opened.")),
                _ => {}
            }
            facts.push(removal(u, i));
            let kind = if n.kind == NodeKind::File { kind_of(&n.name) } else { None };
            Content { title, facts, kind, path: kind.map(|_| n.path.clone()) }
        }
    }
}

/// `s` wrapped to lines of at most `chars` characters, at spaces when it can (a word longer than a line is cut).
pub fn wrap(s: &str, chars: usize) -> Vec<String> {
    let chars = chars.max(4);
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in s.split(' ') {
        let mut w: String = String::from(word);
        loop {
            let need = if cur.is_empty() { w.chars().count() } else { cur.chars().count() + 1 + w.chars().count() };
            if need <= chars {
                if !cur.is_empty() {
                    cur.push(' ');
                }
                cur.push_str(&w);
                break;
            }
            if !cur.is_empty() {
                out.push(core::mem::take(&mut cur));
                continue;
            }
            // A word longer than a line: cut it.
            let head: String = w.chars().take(chars).collect();
            let rest: String = w.chars().skip(chars).collect();
            out.push(head);
            w = rest;
            if w.is_empty() {
                break;
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The card's laid-out lines and size (the size is final: nothing an answer brings changes it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub w: i32,
    pub h: i32,
    pub chars: usize,
    pub title: Vec<String>,
    pub facts: Vec<String>,
    /// The preview box, relative to the card's corner (zero-size when the kind has none at the top).
    pub boxr: Rect,
    /// Where the reserved lines start, relative to the card's corner.
    pub reserved_y: i32,
    pub reserved: usize,
    /// AMBERTHUMBS (SR1484): the strip row, relative to the card's corner (zero-size when the kind has none).
    pub strip: Rect,
}

/// Lay `c` out for a view `view_w` wide (characters measured as [`words::CHAR_PX`] each: the layout does not
/// depend on a font, so the card's size is the same with or without words drawn).
pub fn layout(c: &Content, view_w: i32) -> Layout {
    let w = CARD_W.min(view_w - 16).max(80);
    let inner = w - 2 * PAD;
    let chars = (inner / words::CHAR_PX).max(4) as usize;
    let title = wrap(&c.title, chars);
    let facts: Vec<String> = c.facts.iter().flat_map(|f| wrap(f, chars)).collect();
    let mut y = PAD;
    let boxr = if c.box_top() {
        let bw = (BOX_W as i32).min(inner);
        let r = Rect::new(PAD + (inner - bw) / 2, y, bw, BOX_H as i32);
        y += BOX_H as i32 + GAP;
        r
    } else {
        Rect::new(PAD, y, 0, 0)
    };
    y += (title.len() + facts.len()) as i32 * LINE;
    let reserved_y = y;
    let reserved = c.reserved();
    y += reserved as i32 * LINE;
    let strip = if c.strip() {
        let r = Rect::new(PAD, y + GAP / 2, (BOX_W as i32).min(inner), STRIP_H);
        y += STRIP_H + GAP / 2;
        r
    } else {
        Rect::new(PAD, y, 0, 0)
    };
    Layout { w, h: y + PAD, chars, title, facts, boxr, reserved_y, reserved, strip }
}

/// Where a `w x h` card opens near `anchor`, describing `cell`, inside `view`. Tried in order: right-below,
/// left-below, right-above, left-above the anchor, then just below, above, right of and left of the cell (centred on
/// the anchor, kept inside the view along the cell's edge). The first inside the view that does not cover the cell
/// wins; else the first diagonal inside the view; else right-below clamped into the view (a card taller than the
/// view sits at its top).
pub fn place(anchor: (i32, i32), w: i32, h: i32, cell: Rect, view: Rect) -> Rect {
    let (ax, ay) = anchor;
    let cx = |x: i32| x.min(view.x + view.w - w).max(view.x);
    let cy = |y: i32| y.min(view.y + view.h - h).max(view.y);
    let tries = [
        Rect::new(ax + OFFSET, ay + OFFSET, w, h),
        Rect::new(ax - OFFSET - w, ay + OFFSET, w, h),
        Rect::new(ax + OFFSET, ay - OFFSET - h, w, h),
        Rect::new(ax - OFFSET - w, ay - OFFSET - h, w, h),
    ];
    let sides = [
        Rect::new(cx(ax - w / 2), cell.y + cell.h + 4, w, h),
        Rect::new(cx(ax - w / 2), cell.y - 4 - h, w, h),
        Rect::new(cell.x + cell.w + 4, cy(ay - h / 2), w, h),
        Rect::new(cell.x - 4 - w, cy(ay - h / 2), w, h),
    ];
    let inside = |r: &Rect| r.x >= view.x && r.y >= view.y && r.x + r.w <= view.x + view.w && r.y + r.h <= view.y + view.h;
    if let Some(r) = tries.iter().chain(sides.iter()).find(|r| inside(r) && !r.intersects(&cell)) {
        return *r;
    }
    if let Some(r) = tries.iter().find(|r| inside(r)) {
        return *r;
    }
    let mut r = tries[0];
    r.x = r.x.min(view.x + view.w - r.w).max(view.x);
    r.y = r.y.min(view.y + view.h - r.h).max(view.y);
    r
}
