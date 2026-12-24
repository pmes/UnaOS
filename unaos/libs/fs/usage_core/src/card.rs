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

use crate::about::About;
use crate::model::{Count, Large, touches};
use crate::class::Class;
use crate::face::{Item, Target, Text, fill, frame, rgba, tok};
use crate::held::Facts;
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PreviewKind {
    Picture,
    Film,
    Sound,
    Text,
    /// THUMB-PDF (LEDGER SR1642): a document whose first page is its picture (a PDF).
    Page,
}

impl PreviewKind {
    /// Its preview is a picture: the card gives it the top, a cell and a row their place for one.
    pub fn pictured(self) -> bool {
        matches!(self, PreviewKind::Picture | PreviewKind::Film | PreviewKind::Page)
    }
}

/// MATRIX-VIEW-OPEN (LEDGER SR1833): the program of UnaOS a file opens in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opener {
    Facet,
    Stria,
    Tabula,
}

impl Opener {
    /// Its name, and what it opens, as a person reads them.
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Opener::Facet => ("Facet", "pictures"),
            Opener::Stria => ("Stria", "films and sounds"),
            Opener::Tabula => ("Tabula", "texts"),
        }
    }
}

/// A name's type, by type_core's one table.
pub use type_core::by_extension as mime_of;

/// THE ONE ANSWER to who opens a file, by the kind its card names ([`kind_of`]); None: nobody yet.
pub fn opener_of(name: &str) -> Option<Opener> {
    match kind_of(name)? {
        PreviewKind::Picture => Some(Opener::Facet),
        PreviewKind::Film | PreviewKind::Sound => Some(Opener::Stria),
        PreviewKind::Text => Some(Opener::Tabula),
        PreviewKind::Page => None,
    }
}

/// The ask the face answers.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ask {
    pub path: String,
    pub kind: PreviewKind,
    pub max_w: u32,
    pub max_h: u32,
    pub max_bytes: u32,
    pub max_lines: u16,
}

impl Ask {
    /// The ask for `path`'s preview at `max_w x max_h`, a text's within the core's own limits.
    pub(crate) fn at(path: String, kind: PreviewKind, max_w: u32, max_h: u32) -> Ask {
        Ask { path, kind, max_w, max_h, max_bytes: MAX_BYTES, max_lines: MAX_LINES }
    }
}

/// A picture: straight RGBA, top row first, `w * h * 4` bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Still {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    /// CARD-SIZE (LEDGER SR1785): the size, as shown, of the picture or film this small one was made from, where known.
    pub of: Option<(u32, u32)>,
}

/// The face's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preview {
    /// Not yet: ask again on the next frame pass.
    Pending,
    /// A picture, or a film's poster frame with the film's length.
    Still { still: Still, length_ns: Option<u64> },
    /// THUMB-HEIC (LEDGER SR1680): a photo by the small picture its camera stored in it. The final answer; the card's kind
    /// line says so ([`words::own_small`]), since it can be older than an edited photo.
    Stored(Still),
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
    /// THUMB-EXIF-SMALL (LEDGER SR1609): true while the last answer to `ask` is a first picture only (a photo's own
    /// small one) and the real one is on its way: a view that keeps answers asks again until this is false, so a first
    /// picture is never the last. The default: every answer is the final one.
    fn more(&self, _ask: &Ask) -> bool {
        false
    }
    /// BROWSER-GRID (LEDGER SR1831): the size the still that will answer `ask` has, where it is known before that is made: a
    /// view leaves a place of that shape for it. The default: not known.
    fn size(&self, _ask: &Ask) -> Option<(u32, u32)> {
        None
    }
    /// MATRIX-CARD-MEDIA (LEDGER SR1922): what the film or the sound of a card's `ask` says of itself; None: not known yet, ask again. It is
    /// asked for a card only, never for a row or a cell. The default: nothing.
    fn about(&mut self, _ask: &Ask) -> Option<About> {
        Some(About::default())
    }
    /// The asks that follow in this pass are for what is not on the screen yet: a face makes them only while nothing that
    /// is on it is wanted.
    fn ahead(&mut self) {}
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
    } else if m == "application/pdf" {
        Some(PreviewKind::Page)
    } else {
        None
    }
}

/// THUMB-HEIC (SR1680): a photo of a format that can carry a small picture a thumbnail ends on ([`Preview::Stored`]).
fn stores_small(name: &str) -> bool {
    matches!(type_core::by_extension(name), Some("image/heic" | "image/heif" | "image/avif"))
}

/// The answer the core keeps: a still larger than asked, or with the wrong byte count, is refused (None).
pub fn accept(ask: &Ask, p: Preview) -> Preview {
    match p {
        Preview::Still { ref still, .. } | Preview::Stored(ref still)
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
        self.kind.is_some_and(PreviewKind::pictured)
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
            // The kind line grows by one when the picture is the photo's own small one (`paint`).
            Some(PreviewKind::Picture) if self.path.as_deref().is_some_and(stores_small) => 1,
            _ => 0,
        }
    }
}

/// Where the thing at `path` is, in a view of a whole disk or of a folder.
fn parent_words(whole: bool, path: &str) -> String {
    match path.trim_end_matches('/').rsplit_once('/') {
        Some(("", _)) => String::from("In /"),
        Some((p, _)) => format!("In {p}"),
        None if whole => String::from("In /"),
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
    removal_of(u, &n.path, n.blocks, n.in_trash)
}

/// What removing the entry at `path` (holding `blocks`, inside a Trash or not) frees: a node's or a browser row's.
fn removal_of(u: &Usage, path: &str, blocks: u64, in_trash: bool) -> String {
    let x = words::blocks(blocks, u.unit());
    if u.has_snapshots() {
        let runs: Vec<(u64, u64)> = u
            .old
            .iter()
            .filter(|o| o.path == path)
            .flat_map(|o| o.runs.iter().copied())
            .chain(u.vfiles.iter().filter(|f| f.path == path).flat_map(|f| f.live.iter().copied().chain(f.versions.iter().flat_map(|v| v.runs.iter().copied()))))
            .collect();
        if touches(&runs, &u.pinned) {
            return String::from("A snapshot keeps it; removing it frees nothing while the snapshot stays.");
        }
        return if in_trash {
            format!("Removing it frees at most {x} (a snapshot may keep some). This cannot be undone.")
        } else {
            format!("Frees at most {x} once the Trash is emptied (a snapshot may keep some).")
        };
    }
    if in_trash { format!("Removing it frees {x}. This cannot be undone.") } else { format!("Frees {x} once the Trash is emptied.") }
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

/// What the card says about `item`, an item of the level shown (`view_total` blocks): its folder IS the view, so only
/// the view's share is said ([`content_at`] with the item's own folder as the level).
pub fn content(u: &Usage, item: &Item, view_total: u64) -> Content {
    let level = match item.target {
        Target::Node(i) | Target::Own(i) => u.nodes[i].parent,
        _ => None,
    };
    content_at(u, item, view_total, level)
}

/// USAGE-HOVER (SR1594): "44% of Documents \u{b7} ", the item's exact share of its own folder's blocks; nothing when that
/// folder is the `level` shown (the view's share says it) or the item has no folder.
fn folder_share(u: &Usage, i: usize, level: Option<usize>) -> String {
    match u.nodes[i].parent {
        Some(p) if Some(p) != level => {
            let f = &u.nodes[p];
            format!("{} of {} \u{00b7} ", words::share(u.nodes[i].blocks, f.blocks), if f.is_trash { "the Trash" } else { f.name.as_str() })
        }
        _ => String::new(),
    }
}

/// "Largest: a 3 MB (44%), b 1 MB (15%)": `more` is what follows a size. A name keeps at most `cut` letters.
fn largest_line(head: &str, l: &[Large], unit: u64, cut: usize, more: &dyn Fn(u64) -> String) -> Option<String> {
    let of = |l: &Large| format!("{} {}{}", if l.is_trash { "Trash".into() } else { words::shorten_middle(&l.name, cut) }, words::blocks(l.blocks, unit), more(l.blocks));
    (!l.is_empty()).then(|| format!("{head}: {}", l.iter().map(of).collect::<Vec<_>>().join(", ")))
}

/// When a folder's files changed, from its oldest and newest change (0: not known).
fn changed_line((oldest, newest): (u64, u64), now: u64) -> Option<String> {
    let (o, w) = (words::ago(oldest, now), words::ago(newest, now));
    match (oldest, newest) {
        (1.., 1..) if o != w => Some(format!("Changed between {o} and {w}")),
        (_, 1..) => Some(format!("Changed {w}")),
        _ => None,
    }
}

/// What the card says about `item` in a view of the folder `level` (None: a view of no folder) whose items hold
/// `view_total` blocks: an item drawn inside a folder of the view also says its share of that folder (SR1594).
pub fn content_at(u: &Usage, item: &Item, view_total: u64, level: Option<usize>) -> Content {
    content_cut(u, item, view_total, level, usize::MAX)
}

/// [`content_at`], a folder's largest named with at most `cut` letters each.
fn content_cut(u: &Usage, item: &Item, view_total: u64, level: Option<usize>, cut: usize) -> Content {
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
            let mut facts = alloc::vec![words::kind_line(&n.name, n.kind), parent_words(u.parts.is_some(), &n.path)];
            // A file's own sub-cell (its versions drawn beside it) speaks for the whole file.
            let weight = if matches!(item.target, Target::Own(_)) { n.blocks } else { item.weight };
            let mut share = format!("{} \u{00b7} {}{} of this view", sz(n.blocks), folder_share(u, i, level), words::share(weight, view_total));
            if let Some(p) = u.parts {
                share.push_str(&format!(" \u{00b7} {} of the disk", words::share(n.blocks, p.block_count)));
            }
            facts.push(share);
            if n.kind == NodeKind::Dir {
                facts.push(words::items(n.items.saturating_sub(1), false));
                facts.extend(largest_line("Largest", &n.largest, unit, cut, &|b| format!(" ({})", words::share(b, n.blocks))));
                facts.extend(changed_line((n.oldest, n.newest), now).filter(|_| !n.undated));
                if n.is_trash {
                    facts.push(String::from("Things you moved to the Trash. They can be put back until the Trash is emptied."));
                }
                facts.push(removal(u, i));
                return Content { title, facts, kind: None, path: None };
            }
            let f = FileFacts { kind: n.kind, mtime: n.mtime, vers: n.vers, versions: n.versions.len(), trashed_at: n.trashed_at, in_trash: n.in_trash };
            file_lines(now, unit, removal_of(u, &n.path, n.blocks, n.in_trash), title, facts, &n.name, &n.path, &f)
        }
    }
}

/// FINDERTHUMBS (SR1498): what the card needs of a file beyond its name, path and blocks: from its node, or from the
/// browser row's one `lstat` ([`content_of_entry`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileFacts {
    pub kind: NodeKind,
    pub mtime: u64,
    pub vers: u64,
    pub versions: usize,
    pub trashed_at: Option<u64>,
    pub in_trash: bool,
}

/// The card's lines for a file, a link or a special file after its title and first lines (`facts`: where it is and
/// what it holds), `last` its last: the ONE file branch [`content`], [`content_of_entry`] and [`content_so_far`] say.
#[allow(clippy::too_many_arguments)]
fn file_lines(now: u64, unit: u64, last: String, title: String, mut facts: Vec<String>, name: &str, path: &str, f: &FileFacts) -> Content {
    if f.mtime > 0 {
        facts.push(format!("Changed {}", words::ago(f.mtime, now)));
    }
    if f.vers > 0 {
        let k = f.versions;
        facts.push(format!("+{k} kept version{} holding {}", if k == 1 { "" } else { "s" }, words::blocks(f.vers, unit)));
    }
    if let Some(t) = f.trashed_at {
        facts.push(format!("Moved to the Trash {}", words::ago(t, now)));
    }
    // AMBERTHUMBS (SR1484, C5): what is never opened says so (the scan does not read where a link points).
    match f.kind {
        NodeKind::Link => facts.push(String::from("A link to another place; it is shown here, never followed.")),
        NodeKind::Other => facts.push(String::from("A special file (a device, a pipe or a socket); it is never opened.")),
        _ => {}
    }
    facts.push(last);
    let kind = if f.kind == NodeKind::File { kind_of(name) } else { None };
    Content { title, facts, kind, path: kind.map(|_| String::from(path)) }
}

/// The folder `path` is in (`""` at the top of a relative walk).
pub(crate) fn folder_of(path: &str) -> &str {
    path.trim_end_matches('/').rsplit_once('/').map(|(p, _)| if p.is_empty() && path.starts_with('/') { "/" } else { p }).unwrap_or("")
}

/// The blocks a face at `folder`'s level shares out (its items' weights, the Trash's inline, as [`crate::Face`] opens).
pub fn folder_total(u: &Usage, folder: &str) -> u64 {
    let p = u.find(folder).or_else(|| u.nodes.iter().position(|n| n.parent.is_none()));
    p.map(|p| u.nodes[p].children.iter().map(|&c| u.nodes[c].blocks).sum()).unwrap_or(0)
}

/// FINDERTHUMBS (SR1498): the card of a browser row at `path`, from its ONE `lstat` (`facts`, [`crate::Held::facts`])
/// and the usage model of its folder (built once per folder visit, off the face's thread). A row the model kept is the
/// SAME card the usage view shows ([`content`]); a row the model folded into "Everything else" (the usual case in a
/// big folder) says its own facts through the same file branch ([`file_lines`]), its share of the same folder total.
pub fn content_of_entry(u: &Usage, facts: &Facts, path: &str) -> Content {
    entry_cut(u, facts, path, usize::MAX)
}

fn node_kind(k: matrix_core::Kind) -> NodeKind {
    match k {
        matrix_core::Kind::Dir => NodeKind::Dir,
        matrix_core::Kind::File => NodeKind::File,
        matrix_core::Kind::Symlink => NodeKind::Link,
        matrix_core::Kind::Other => NodeKind::Other,
    }
}

fn entry_cut(u: &Usage, facts: &Facts, path: &str, cut: usize) -> Content {
    let total = folder_total(u, folder_of(path));
    if let Some(i) = u.find(path) {
        let n = &u.nodes[i];
        let item = Item { target: Target::Node(i), weight: n.blocks, class: n.class, label: n.name.clone(), mtime: n.mtime };
        return content_cut(u, &item, total, n.parent, cut);
    }
    let name = words::name_of(path);
    let kind = node_kind(facts.kind);
    let vers: u64 = facts.versions.iter().map(|v| v.kept).sum();
    let blocks = facts.own.count().saturating_add(vers);
    let in_trash = u.trash_dirs.iter().any(|t| path.starts_with(t.path.as_str()) && path[t.path.len()..].starts_with('/'));
    let mut lines = alloc::vec![words::kind_line(name, kind), parent_words(u.parts.is_some(), path)];
    let mut share = format!("{} \u{00b7} {} of this view", words::blocks(blocks, u.unit()), words::share(blocks, total));
    if let Some(p) = u.parts {
        share.push_str(&format!(" \u{00b7} {} of the disk", words::share(blocks, p.block_count)));
    }
    lines.push(share);
    if kind == NodeKind::Dir {
        // A folder the model did not keep one by one: what it holds is in its own view (open it).
        lines.push(String::from("A folder; open it to see what it holds."));
        return Content { title: String::from(name), facts: lines, kind: None, path: None };
    }
    let f = FileFacts { kind, mtime: facts.mtime, vers, versions: facts.versions.len(), trashed_at: facts.trashed_at, in_trash };
    file_lines(u.config.now, u.unit(), removal_of(u, path, blocks, in_trash), String::from(name), lines, name, path, &f)
}

/// BROWSER-CARD-BIG (LEDGER SR1828): the card of a browser row before its folder's sizes are in, from its one `lstat` and
/// what the walk has counted: every figure that can still grow says so, and the last line says what is being counted.
pub fn content_so_far(c: &Count, facts: &Facts, path: &str) -> Content {
    let (now, unit, name, kind) = (c.config.now, c.costs.unit, words::name_of(path), node_kind(facts.kind));
    let title = String::from(name);
    let mut lines = alloc::vec![words::kind_line(name, kind), parent_words(c.config.whole_volume, path)];
    if kind != NodeKind::Dir {
        let vers: u64 = facts.versions.iter().map(|v| v.kept).sum();
        let x = words::blocks(facts.own.count().saturating_add(vers), unit);
        // A file of several names is counted once, wherever the walk meets it first: here it may hold less, never more.
        lines.push(if facts.link_id.is_some() { format!("At most {x}") } else { x });
        let last = String::from(if c.stopped { words::STOPPED } else { words::COUNTING_AROUND });
        let f = FileFacts { kind, mtime: facts.mtime, vers, versions: facts.versions.len(), trashed_at: facts.trashed_at, in_trash: false };
        return file_lines(now, unit, last, title, lines, name, path, &f);
    }
    let t = c.of(path);
    let done = t.is_some_and(|t| t.done);
    if let Some(t) = t {
        let (n, x) = (t.items.saturating_sub(1), words::blocks(t.blocks, unit));
        let (size, count, head) = match (done, c.stopped) {
            (true, _) => (x, words::items(n, false), "Largest"),
            (_, true) => (format!("At least {x}"), format!("More than {}", words::items(n, false)), "Largest of what was counted"),
            _ => (format!("{x} so far"), words::items(n, true), "Largest so far"),
        };
        lines.extend([size, count]);
        lines.extend(largest_line(head, &t.largest, unit, EARLY_NAME, &|b| if done { format!(" ({})", words::share(b, t.blocks)) } else { String::new() }));
    }
    lines.extend(changed_line(if done { t.map_or((0, 0), |t| t.changed) } else { (0, facts.mtime) }, now));
    lines.push(String::from(match (done, c.stopped) {
        (_, true) => words::STOPPED,
        (true, _) => words::COUNTING_AROUND,
        _ => words::COUNTING,
    }));
    Content { title, facts: lines, kind: None, path: None }
}

/// The letters a name keeps among the largest while they are still being counted.
const EARLY_NAME: usize = 16;

/// The lines a card opened early keeps for a folder's largest once they are all known.
const LARGEST_LINES: usize = 3;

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

/// The card's fact lines once `answer` is in. The kind line (a file's first fact) then says the picture's size (CARD-SIZE
/// SR1785) and whose picture this is when it is the photo's own small one (THUMB-HEIC SR1680: the line it grows by is
/// reserved). The card never grows: a size that would take a line more than there is goes unsaid.
pub fn facts_with(c: &Content, l: &Layout, answer: Option<&Preview>) -> Vec<String> {
    let (still, own) = match answer {
        Some(Preview::Still { still, .. }) => (still, false),
        Some(Preview::Stored(still)) => (still, true),
        _ => return l.facts.clone(),
    };
    let Some(kind) = c.facts.first() else { return l.facts.clone() };
    let room = l.facts.len() + if own { l.reserved } else { 0 };
    let lines = |kind: &str| -> Vec<String> {
        let kind = if own { words::own_small(kind) } else { String::from(kind) };
        wrap(&kind, l.chars).into_iter().chain(c.facts[1..].iter().flat_map(|f| wrap(f, l.chars))).collect()
    };
    if let Some(v) = still.of.map(|of| lines(&words::sized(kind, of))).filter(|v| v.len() <= room) {
        return v;
    }
    let mut v = lines(kind);
    v.truncate(room);
    v
}

/// HEAD-LINES (LEDGER SR1785): a text's first lines from `head`, its first bytes: what the card shows of it. Nothing for
/// what is no text whatever its name says: a zero byte, or bytes that are not UTF-8 (a last character cut by the end of
/// `head` is left out, not held against it). HEAD-LINES-UTF16 (LEDGER SR1825): a text that begins with UTF-16's byte order
/// mark is read as that, by the same rules; without the mark it is not guessed at.
pub fn head_lines(head: &[u8], max_lines: u16) -> Preview {
    let wide = match head {
        [0xFF, 0xFE, t @ ..] => Some(utf16(t, u16::from_le_bytes)),
        [0xFE, 0xFF, t @ ..] => Some(utf16(t, u16::from_be_bytes)),
        _ => None,
    };
    let text = match (&wide, core::str::from_utf8(head)) {
        (Some(Some(t)), _) => t.as_str(),
        (None, Ok(t)) => t,
        (None, Err(e)) if e.error_len().is_none() => core::str::from_utf8(&head[..e.valid_up_to()]).unwrap_or(""),
        _ => return Preview::None,
    };
    if text.contains('\0') {
        return Preview::None;
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    Preview::Lines(text.lines().take(max_lines as usize).map(|l| l.replace('\t', "    ")).collect())
}

/// `b` as UTF-16, a character cut by its end left out; None when it holds half of a pair alone.
fn utf16(b: &[u8], unit: fn([u8; 2]) -> u16) -> Option<String> {
    let (units, _) = b.as_chunks::<2>();
    let cut = units.last().is_some_and(|&u| (0xD800..0xDC00).contains(&unit(u)));
    char::decode_utf16(units[..units.len() - cut as usize].iter().map(|&u| unit(u))).collect::<Result<_, _>>().ok()
}

/// THE CARD ON SCREEN (BROWSER-CARD, LEDGER SR1786), of whatever a view calls an item: the usage view's cells and rows, the
/// browser's rows. Every view's card is put together by [`Open::new`], asks and keeps its answer by [`Open::poll`] and
/// is drawn by [`Open::paint`]; a view only says when it opens and closes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open<T> {
    pub item: T,
    pub content: Content,
    pub layout: Layout,
    /// Where it is (fixed while it shows: an answer only fills it).
    pub rect: Rect,
    /// The cell or list row it describes.
    pub cell: Rect,
    /// The preview's answer: `None` before the first ask.
    pub answer: Option<Preview>,
    pub by_key: bool,
    /// Its answer is of what the thing was (BROWSER-FRESH SR1832): asked for again, shown until there is another.
    pub(crate) stale: bool,
    /// What its film or sound says of itself (MATRIX-CARD-MEDIA SR1922), and that it was all said.
    pub about: About,
    told: bool,
}

impl<T> Open<T> {
    /// `content`'s card, laid out for a view `view_w` wide, opened near `anchor` beside `cell` inside `bounds`.
    pub fn new(item: T, content: Content, view_w: i32, anchor: (i32, i32), cell: Rect, bounds: Rect, by_key: bool) -> Open<T> {
        let layout = layout(&content, view_w);
        let rect = place(anchor, layout.w, layout.h, cell, bounds);
        Open { item, content, layout, rect, cell, answer: None, by_key, stale: false, about: About::default(), told: false }
    }

    /// The card of a browser row before its folder's sizes are in ([`content_so_far`]): it keeps room for what it will say
    /// once they are, so nothing moves when it fills ([`Open::fill`]).
    pub fn early(item: T, count: &Count, facts: &Facts, path: &str, view_w: i32, anchor: (i32, i32), cell: Rect, bounds: Rect, by_key: bool) -> Open<T> {
        let mut content = content_so_far(count, facts, path);
        let chars = layout(&content, view_w).chars;
        let tall = |s: &str| wrap(s, chars).len();
        // The longest each line may become: a size with its shares, a folder's lines, what removing it frees.
        let share = if count.config.whole_volume { "999.9 MB \u{b7} under 1% of this view \u{b7} under 1% of the disk" } else { "999.9 MB \u{b7} under 1% of this view" };
        let last = "Frees at most 999.9 MB once the Trash is emptied (a snapshot may keep some).";
        let mut lines = tall(share) + tall(last);
        if facts.kind == matrix_core::Kind::Dir {
            lines += content.facts[..2].iter().map(|l| tall(l)).sum::<usize>();
            let changed = tall("Changed between 24 months ago and 24 months ago");
            // One the walk has finished is known but for its share of the folder around it.
            lines += match count.of(path).filter(|t| t.done) {
                Some(t) => 1 + if t.largest.is_empty() { 0 } else { LARGEST_LINES } + if t.changed.1 > 0 { changed } else { 0 },
                None => tall(&words::items(u32::MAX as u64, true)) + LARGEST_LINES + changed,
            };
        } else {
            let own = content.facts.len() - 1;
            lines += content.facts[..own].iter().enumerate().filter(|(i, _)| *i != 2).map(|(_, l)| tall(l)).sum::<usize>();
        }
        let says = core::mem::take(&mut content.facts);
        content.facts = alloc::vec![String::from("x"); lines];
        let mut open = Open::new(item, content, view_w, anchor, cell, bounds, by_key);
        open.content.facts = says;
        open.relay();
        open
    }

    /// Its lines wrapped into the room it has, the rest of it blank.
    fn relay(&mut self) {
        let room = self.layout.facts.len();
        let mut says: Vec<Vec<String>> = self.content.facts.iter().map(|f| wrap(f, self.layout.chars)).collect();
        // The last line is what a person acts on: it stays, and what does not fit before it goes unsaid, whole.
        while says.len() > 1 && says.iter().map(Vec::len).sum::<usize>() > room {
            says.remove(says.len() - 2);
        }
        let mut v = says.concat();
        v.resize(room, String::new());
        self.layout.facts = v;
    }

    /// A card opened early says `content` now, where and as large as it is. True when its words changed.
    pub fn fill(&mut self, content: Content) -> bool {
        if content == self.content {
            return false;
        }
        self.content = content;
        self.relay();
        true
    }

    /// A card opened early, now that the folder's sizes are in: the words of [`content_of_entry`], the names of a folder's
    /// largest cut only as far as its room asks.
    pub fn fill_whole(&mut self, u: &Usage, facts: &Facts, path: &str) -> bool {
        let fits = |c: &Content| c.facts.iter().map(|f| wrap(f, self.layout.chars).len()).sum::<usize>() <= self.layout.facts.len();
        let mut cuts = [usize::MAX, 32, 24, 18, EARLY_NAME, 8].into_iter().map(|cut| entry_cut(u, facts, path, cut));
        let c = cuts.find(|c| fits(c)).unwrap_or_else(|| entry_cut(u, facts, path, 8));
        self.fill(c)
    }

    /// What it asks its face for: a preview at its box's size, if its kind has one.
    pub fn ask(&self) -> Option<Ask> {
        let (kind, path) = (self.content.kind?, self.content.path.clone()?);
        let b = self.layout.boxr;
        let (max_w, max_h) = if b.w > 0 { (b.w as u32, b.h as u32) } else { (BOX_W, BOX_H) };
        Some(Ask::at(path, kind, max_w, max_h))
    }

    /// The thing it describes is drawn at `cell` now: beside it, as large as it was and with the answer it has.
    pub fn moved(&mut self, anchor: (i32, i32), cell: Rect, bounds: Rect) {
        (self.rect, self.cell) = (place(anchor, self.rect.w, self.rect.h, cell, bounds), cell);
    }

    /// The frame pass's ask, until the answer is final. True when what it shows changed.
    pub fn poll(&mut self, previews: &mut dyn Previews) -> bool {
        let mut stale = self.stale;
        let new = self.ask().and_then(|ask| news(&ask, self.answer.as_ref(), &mut stale, previews));
        self.stale = stale;
        let mut changed = false;
        if !self.told && matches!(self.content.kind, Some(PreviewKind::Film | PreviewKind::Sound)) {
            if let Some(a) = self.ask().and_then(|ask| previews.about(&ask)) {
                changed = a != self.about;
                (self.about, self.told) = (a, true);
            }
        }
        let Some(a) = new else { return changed };
        self.answer = Some(a);
        true
    }

    /// Its pixels ([`paint`]), `rect.w x rect.h`.
    pub fn paint(&self, dark: bool, labels: Option<&mut dyn Text>) -> Vec<u8> {
        paint(&self.content, &self.layout, self.answer.as_ref(), &self.about, dark, labels)
    }
}

/// Ask for `ask` again unless what was answered, `had`, is final: the new answer, if it is one. A picture shown is kept
/// while the one to replace it is still being made (THUMB-EXIF-SMALL SR1609). `stale`: the file changed since (BROWSER-FRESH
/// SR1832), so it is asked for whatever was answered, until an answer is in.
pub(crate) fn news(ask: &Ask, had: Option<&Preview>, stale: &mut bool, previews: &mut dyn Previews) -> Option<Preview> {
    let shown = had.is_some_and(|a| *a != Preview::Pending);
    if shown && !*stale && !previews.more(ask) {
        return None;
    }
    let a = accept(ask, previews.preview(ask));
    *stale &= a == Preview::Pending;
    (had != Some(&a) && !(shown && a == Preview::Pending)).then_some(a)
}

/// THE ONE CARD PAINTER (FINDERTHUMBS, LEDGER SR1498): the card alone, `layout.w x layout.h` RGBA, top row first. The
/// usage face places it over its map (`face::paint`); the browser shows it in its popover. Its size is the layout's
/// (fixed before any answer: an answer only fills the box, the strip and the reserved lines). `labels` draws the
/// words; without it the card has no text and does not depend on a font.
pub fn paint(c: &Content, l: &Layout, answer: Option<&Preview>, about: &About, dark: bool, labels: Option<&mut dyn Text>) -> Vec<u8> {
    use palette_core as p;
    let (w, h) = (l.w.max(0), l.h.max(0));
    let mut px = alloc::vec![0u8; (w as usize) * (h as usize) * 4];
    let r = Rect::new(0, 0, w, h);
    fill(&mut px, w, h, r, tok(p::SURFACE_OVERLAY, dark));
    frame(&mut px, w, h, r, 1, tok(p::LINE_STRONG, dark));
    if l.boxr.w > 0 {
        let b = l.boxr;
        // AMBERTHUMBS (SR1484): no picture is words only: the box keeps its room in the card's own colour, never an
        // empty frame standing for a broken picture.
        if answer != Some(&Preview::None) {
            fill(&mut px, w, h, b, tok(p::SURFACE_SUNKEN, dark));
        }
        if let Some(Preview::Still { still, .. } | Preview::Stored(still)) = answer {
            // Centred, 1:1, never stretched.
            let (sw, sh) = (still.w as i32, still.h as i32);
            let (ox, oy) = (b.x + (b.w - sw) / 2, b.y + (b.h - sh) / 2);
            for yy in 0..sh {
                for xx in 0..sw {
                    let (qx, qy) = (ox + xx, oy + yy);
                    if qx < 0 || qy < 0 || qx >= w || qy >= h {
                        continue;
                    }
                    let si = ((yy * sw + xx) * 4) as usize;
                    let o = ((qy * w + qx) * 4) as usize;
                    px[o..o + 3].copy_from_slice(&still.rgba[si..si + 3]);
                    px[o + 3] = 255;
                }
            }
        }
    }
    if l.strip.w > 0 {
        // AMBERTHUMBS (SR1484): a sound's strip, one bar a window, centred on the row's middle line.
        let s = l.strip;
        if !matches!(answer, Some(Preview::None | Preview::Length(_))) {
            fill(&mut px, w, h, s, tok(p::SURFACE_SUNKEN, dark));
        }
        if let Some(Preview::Strip { peaks, .. }) = answer {
            let n = peaks.len() as i32;
            for (k, &v) in peaks.iter().enumerate() {
                let (x0, x1) = (s.x + k as i32 * s.w / n, s.x + (k as i32 + 1) * s.w / n);
                let bh = ((v as i32 * (s.h - 4)) / 255).max(1);
                fill(&mut px, w, h, Rect::new(x0, s.y + (s.h - bh) / 2, (x1 - x0 - 1).max(1), bh), rgba(p::ACCENTS[0]));
            }
        }
    }
    let Some(t) = labels else { return px };
    let (ink, ink2) = (tok(p::TEXT_PRIMARY, dark), tok(p::TEXT_SECONDARY, dark));
    let clip = (PAD, w - PAD);
    let mut y = if l.boxr.w > 0 { l.boxr.y + l.boxr.h + GAP } else { PAD };
    for line in &l.title {
        t.text(&mut px, w as u32, h as u32, line, PAD, y + 11, ink, clip);
        y += LINE;
    }
    let mut facts = facts_with(c, l, answer);
    // The title goes behind the kind, on its one line.
    if let (Some(k), Some(line)) = (c.facts.first(), facts.first_mut()) {
        if let Some(t) = about.titled(k, l.chars).filter(|_| line == k) {
            *line = t;
        }
    }
    for line in &facts {
        t.text(&mut px, w as u32, h as u32, line, PAD, y + 11, ink2, clip);
        y += LINE;
    }
    let mut y = l.reserved_y;
    let more: Vec<String> = match (answer, c.kind) {
        (Some(Preview::Still { length_ns: Some(n), .. }) | Some(Preview::Length(n)) | Some(Preview::Strip { length_ns: n, .. }), _) => about.beside(Some(format!("Length {}", length(*n))), l.chars).into_iter().collect(),
        (Some(Preview::Lines(ls)), _) => ls.iter().map(|s| words::shorten_end(s, l.chars)).collect(),
        (None | Some(Preview::Pending), Some(PreviewKind::Film | PreviewKind::Sound)) => about.beside(Some(String::from("Length \u{2026}")), l.chars).into_iter().collect(),
        _ => about.beside(None, l.chars).into_iter().collect(),
    };
    for line in more.iter().take(l.reserved) {
        t.text(&mut px, w as u32, h as u32, line, PAD, y + 11, ink2, clip);
        y += LINE;
    }
    px
}
