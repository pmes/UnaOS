// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE INTERACTIVE VIEW (R140: "it should integrate with the file browser and be fully interactive").
//! CHARTER: Matrix — shared-core (the Finder's by-size view mode) over Amber Bytes' usage model (R139).
//!
//! A state machine driven by input events, the timeline_core::view / vug-view shape: [`Face::input`] takes a pointer
//! move / press / release, a key or a resize and answers the [`Effect`]s a platform performs; [`paint`] draws the
//! state into RGBA bytes. Every behaviour lives here and is tested through events on a core-only face:
//!
//! * point at a part: the status line says what it is, how much it holds and its share;
//! * click, the arrows, Space, Ctrl+A choose by [`choose`]'s one rule (Cmd/Ctrl toggles; Shift stretches in the list); a double click or Enter goes into a
//!   folder, Back / Esc / a click on the top bar comes back out;
//! * the FILE LIST beside the map lists the same level by size; the map and the list share ONE selection, so
//!   selecting in one selects in the other (the pairing of the by-size tools Peter named in R140 — WinDirStat, Disk
//!   Inventory X, GrandPerspective, DaisyDisk, Baobab, SpaceSniffer — recalled, no network);
//! * `c` opens the outdated-first list (the candidates), where clicks pick what to remove and Delete hands the PLAN
//!   to the platform; `v` shows a file's kept versions; `m` colours by kind or by age; `h` cycles how the hidden
//!   parts show;
//! * `i` shows the card of what is selected or rested on by the keyboard, and it follows Up and Down; `r` asks the platform to
//!   show the item in the file browser ([`Effect::Reveal`]): the one whose card shows, else the selection (SR1594);
//! * Delete on a selection asks the platform to move it to the Trash ([`Effect::Trash`]): the face removes NOTHING;
//!   the Finder's own interlocked road (`confirmed`) and trash_core do, after the person confirms.
//!
//! Pixels: two private fill / frame functions over an RGBA buffer (no shared fill-rect exists in unaos/libs at
//! 99a98dab6: RASTER-ONE owed), colours only by palette_core token, words only through the caller's [`Text`] hook,
//! so a picture without labels does not depend on any font.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::candidates::{Candidate, CandidateKind, Plan, offered, plan};
use crate::card::{self, Preview, Previews};
use crate::choose::{How, choose};
use crate::class::{Age, Class};
use crate::model::{NodeKind, Usage};
use crate::treemap::{Cell, Rect, Show, hit, merge_small, squarify};
use crate::words;

/// Colour by what an item is, or by how long ago it changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Kind,
    Age,
}

/// What the side pane shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    /// The file list of the current level.
    List,
    /// The outdated-first list.
    Candidates,
    /// The kept versions of the node.
    Versions(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Mods {
    pub shift: bool,
    /// Cmd on a Mac keyboard, Ctrl elsewhere: toggles one item in the selection.
    pub cmd: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Enter,
    Back,
    Esc,
    Up,
    Down,
    Left,
    Right,
    /// KEY-PAGES (LEDGER SR1862): a screen up or down less one row, the first, the last.
    PageUp,
    PageDown,
    Home,
    End,
    Delete,
    /// Take the last step back (Ctrl+Z).
    Undo,
    /// Choose everything (Ctrl+A), and the sheet of the keys (F1; `?` too).
    All,
    Help,
    /// Another name for what the keys are on (F2), and a new folder (Ctrl+Shift+N): the window's (MATRIX-RENAME, LEDGER SR1917).
    Rename,
    NewFolder,
    /// Ctrl+C, Ctrl+X, Ctrl+V (MATRIX-CARRY, LEDGER SR1918): the window's own list, no other program's.
    Copy,
    Cut,
    Paste,
    Char(char),
}

/// An input event in face pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Move { x: i32, y: i32 },
    /// `clicks` = 2 for a double click.
    Press { x: i32, y: i32, clicks: u8, mods: Mods },
    Release { x: i32, y: i32 },
    Key(Key, Mods),
    Resize { w: i32, h: i32 },
    /// The face's clock (monotonic milliseconds): the core holds none. A card shows when the pointer has rested on
    /// the same thing for `Face::dwell_ms`.
    Tick { ms: u64 },
}

/// The card on screen (AMBERHOVER, [`card`]).
pub type Card = card::Open<Item>;

/// What the platform is asked to do. Nothing here has happened yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Move these to the Trash (the Finder's interlocked Delete: the person confirms first).
    Trash(Vec<String>),
    /// Show this in the file list.
    Reveal(String),
    /// The person opened this file's kept versions.
    Versions(String),
    /// The person asked to remove these candidates, in this order: the plan, for a platform performer.
    Plan(Plan),
}

/// The label hook (the host's text shaper, the kernel's text): draw `s` at `x`, `baseline` in `rgba`, clipped to
/// columns `clip`.
pub trait Text {
    fn text(&mut self, px: &mut [u8], w: u32, h: u32, s: &str, x: i32, baseline: i32, rgba: [u8; 4], clip: (i32, i32));
    /// The advance of `s` in pixels, when the hook can measure it (None: rows are fitted by character count,
    /// [`words::CHAR_PX`] a character).
    fn width(&mut self, _s: &str) -> Option<i32> {
        None
    }
    /// GRID-FLING (LEDGER SR1839): whether there is time to draw `s` in this frame. False: its place stays empty, and the face
    /// draws another frame, in which it is asked again. A face whose words cost nothing always has it.
    fn ready(&mut self, _s: &str) -> bool {
        true
    }
}

/// A row as labelled parts: `(text, fixed)`; a fixed part (a size) is never shortened (see [`words::fit_parts`]).
pub type Parts = Vec<(String, bool)>;

/// The separator of a row's parts.
pub const SEP: &str = " \u{00b7} ";

fn join(p: &Parts, sep: &str) -> String {
    p.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(sep)
}

/// A level the view shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Node(usize),
    /// The kept versions of the whole volume, by file.
    Versions,
}

/// What a cell or a list row stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Node(usize),
    /// A file's own contents (its cell when its versions are drawn beside it).
    Own(usize),
    /// A file's kept versions (`Some(node)`), or every kept version of the volume (`None`).
    Versions(Option<usize>),
    /// One file's kept versions in the versions level (`Usage::vfiles[i]`).
    VersionFile(usize),
    /// A part of the volume.
    Part(Class),
    /// Small items merged: how many.
    Smaller(u64),
}

/// One item of a level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub target: Target,
    pub weight: u64,
    pub class: Class,
    pub label: String,
    pub mtime: u64,
}

/// One drawn cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VCell {
    pub cell: Cell,
    pub item: Item,
}

const TOP: i32 = 22;
const STATUS: i32 = 20;
const ROW: i32 = 18;
const MIN_PX: i32 = 6;
/// Levels drawn inside a cell (each needs 24 px to nest; a folder shows its contents down to here).
const NEST: u8 = 5;

fn path_in(u: &Usage, t: Target) -> Option<&str> {
    match t {
        Target::Node(i) | Target::Own(i) | Target::Versions(Some(i)) => {
            let n = &u.nodes[i];
            if matches!(n.kind, NodeKind::Rest { .. }) { None } else { Some(n.path.as_str()) }
        }
        _ => None,
    }
}

/// The view.
pub struct Face {
    pub usage: Usage,
    pub w: i32,
    pub h: i32,
    pub mode: Mode,
    pub show: Show,
    pub panel: Panel,
    pub dark: bool,
    pub stack: Vec<Level>,
    /// The ONE selection (paths), shared by the map and the list.
    pub selected: BTreeSet<String>,
    /// The list's row the keys are on, chosen or not (KEY-TOGGLE, LEDGER SR1916), and the one a stretch begins at.
    anchor: Option<usize>,
    from: Option<usize>,
    /// A key was the last to say so: then it is drawn, as in the outdated list.
    keyed: bool,
    pub hover: Option<Item>,
    cells: Vec<VCell>,
    rows: Vec<Item>,
    pub cands: Vec<Candidate>,
    /// Candidates picked for removal, in the order picked.
    pub picked: Vec<usize>,
    /// USAGE-CANDIDATES-KEYS (SR1615): where the keyboard stands in the outdated list, and whether a key moved it there
    /// (then it is framed) or a click left it there.
    cand_at: Option<(usize, bool)>,
    /// The card on screen, if any.
    pub card: Option<Card>,
    /// How long the pointer rests before the card shows (the face's to set).
    pub dwell_ms: u64,
    now_ms: u64,
    hover_since: u64,
    hover_at: (i32, i32),
    hover_rect: Rect,
    /// USAGE-HOVER (SR1594): the disk has moved on since this view was made (the words of what was found gone).
    pub stale: Option<String>,
    /// AMBERTHUMBS (SR1484): the pictured cells' answers by path, with the area each was asked at (cells.rs).
    pub(crate) pics: alloc::collections::BTreeMap<String, (Rect, Option<Preview>)>,
}

impl Face {
    pub fn new(usage: Usage, w: i32, h: i32) -> Face {
        let cands = offered(&usage);
        let root = usage.root;
        let mut f = Face {
            usage,
            w,
            h,
            mode: Mode::Kind,
            show: Show::Inline,
            panel: Panel::List,
            dark: false,
            stack: alloc::vec![Level::Node(root)],
            selected: BTreeSet::new(),
            anchor: None,
            from: None,
            keyed: false,
            hover: None,
            cells: Vec::new(),
            rows: Vec::new(),
            cands,
            picked: Vec::new(),
            cand_at: None,
            card: None,
            dwell_ms: 500,
            now_ms: 0,
            hover_since: 0,
            hover_at: (0, 0),
            hover_rect: Rect::default(),
            stale: None,
            pics: alloc::collections::BTreeMap::new(),
        };
        f.relayout();
        f
    }

    pub fn cells(&self) -> &[VCell] {
        &self.cells
    }

    /// The list pane's rows (the current level, largest first).
    pub fn rows(&self) -> &[Item] {
        &self.rows
    }

    pub fn level(&self) -> Level {
        *self.stack.last().unwrap_or(&Level::Node(self.usage.root))
    }

    /// The map's rectangle.
    pub fn map_rect(&self) -> Rect {
        Rect::new(0, TOP, self.w - self.pane_w(), (self.h - TOP - STATUS).max(0))
    }

    fn pane_w(&self) -> i32 {
        if self.w >= 480 { self.w * 32 / 100 } else { 0 }
    }

    /// The side pane's rectangle.
    pub fn pane_rect(&self) -> Rect {
        let pw = self.pane_w();
        Rect::new(self.w - pw, TOP, pw, (self.h - TOP - STATUS).max(0))
    }

    /// The path of a target, when it has one a person can select.
    pub fn path_of(&self, t: Target) -> Option<&str> {
        path_in(&self.usage, t)
    }

    fn top_level(&self) -> bool {
        self.stack.len() == 1 && self.usage.parts.is_some()
    }

    fn weight(&self, i: usize) -> u64 {
        let n = &self.usage.nodes[i];
        match self.show {
            Show::Inline => n.blocks,
            Show::Separate | Show::Off => n.blocks.saturating_sub(n.vers).saturating_sub(n.trash_b),
        }
    }

    fn node_label(&self, i: usize) -> String {
        let n = &self.usage.nodes[i];
        match n.kind {
            NodeKind::Rest { count } => words::rest(count),
            _ if n.is_trash => String::from("Trash"),
            _ if n.name.is_empty() && self.usage.parts.is_some() => String::from("This disk"),
            _ if n.name.is_empty() => String::from("This folder"),
            _ => n.name.clone(),
        }
    }

    /// The items of `level`: its children (and, at the volume's own level, the parts the variant shows).
    pub fn items_of(&self, level: Level, top: bool) -> Vec<Item> {
        let u = &self.usage;
        let mut out = Vec::new();
        match level {
            Level::Node(p) => {
                for &c in &u.nodes[p].children {
                    let n = &u.nodes[c];
                    if n.is_trash && self.show != Show::Inline {
                        continue;
                    }
                    let w = self.weight(c);
                    if w == 0 {
                        continue;
                    }
                    out.push(Item { target: Target::Node(c), weight: w, class: n.class, label: self.node_label(c), mtime: n.mtime });
                }
                if top {
                    // The volume's root folder's own record belongs to no child: the view shows it with the file
                    // system's own share, so the cells of the volume's level cover the whole disk.
                    let root_own = u.nodes[p].own;
                    if let Some(pt) = u.parts {
                        let mut add = |c: Class, w: u64| {
                            if w > 0 {
                                out.push(Item { target: Target::Part(c), weight: w, class: c, label: String::from(words::part(c)), mtime: 0 });
                            }
                        };
                        match self.show {
                            Show::Separate => {
                                add(Class::Versions, pt.versions);
                                add(Class::Trash, pt.trash);
                                add(Class::Snapshot, pt.snapshots);
                                add(Class::Overhead, pt.overhead + root_own);
                                add(Class::Reserve, pt.reserve);
                                add(Class::Free, pt.free);
                            }
                            Show::Inline => {
                                add(Class::Snapshot, pt.snapshots);
                                add(Class::Overhead, pt.overhead + root_own);
                                add(Class::Reserve, pt.reserve);
                                add(Class::Free, pt.free);
                            }
                            Show::Off => {}
                        }
                    }
                }
            }
            Level::Versions => {
                for (i, f) in u.vfiles.iter().enumerate() {
                    let all: BTreeSet<u64> = f.versions.iter().map(|v| v.seq).collect();
                    let w = crate::candidates::versions_free_pub(f, &all);
                    if w > 0 {
                        out.push(Item { target: Target::VersionFile(i), weight: w, class: Class::Versions, label: String::from(words::name_of(&f.path)), mtime: f.mtime });
                    }
                }
            }
        }
        out.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| a.label.cmp(&b.label)));
        out
    }

    /// The sub-items drawn inside a cell (a folder's children; a file's own share and its versions).
    fn inner_of(&self, item: &Item) -> Vec<Item> {
        match item.target {
            Target::Node(i) => {
                let n = &self.usage.nodes[i];
                if n.kind == NodeKind::Dir && !n.children.is_empty() {
                    self.items_of(Level::Node(i), false)
                } else if n.kind == NodeKind::File && n.vers > 0 && self.show == Show::Inline {
                    alloc::vec![
                        Item { target: Target::Own(i), weight: n.own, class: n.class, label: n.name.clone(), mtime: n.mtime },
                        Item { target: Target::Versions(Some(i)), weight: n.vers, class: Class::Versions, label: String::from(words::part(Class::Versions)), mtime: 0 },
                    ]
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        }
    }

    fn lay(&self, items: Vec<Item>, r: Rect, depth: u8, out: &mut Vec<VCell>) {
        let weights: Vec<u64> = items.iter().map(|i| i.weight).collect();
        let (kept, sw, sc) = merge_small(&weights, r.area(), MIN_PX);
        let mut laid: Vec<Item> = kept.iter().map(|&k| items[k].clone()).collect();
        if sc > 0 {
            laid.push(Item { target: Target::Smaller(sc), weight: sw, class: Class::Smaller, label: words::smaller(sc), mtime: 0 });
        }
        let rects = squarify(&laid.iter().map(|i| i.weight).collect::<Vec<_>>(), r);
        for (k, it) in laid.into_iter().enumerate() {
            let rect = rects[k];
            let at = out.len();
            out.push(VCell { cell: Cell { rect, key: at, depth }, item: it });
            if depth + 1 < NEST && rect.w >= 24 && rect.h >= 24 {
                let inner = self.inner_of(&out[at].item);
                if !inner.is_empty() {
                    let band = if rect.h >= 40 { 12 } else { 0 };
                    let ir = Rect::new(rect.x + 2, rect.y + 2 + band, rect.w - 4, rect.h - 4 - band);
                    if ir.w > 0 && ir.h > 0 {
                        self.lay(inner, ir, depth + 1, out);
                    }
                }
            }
        }
    }

    /// Recompute the cells and the rows from the state.
    pub fn relayout(&mut self) {
        let top = self.top_level();
        let items = self.items_of(self.level(), top);
        let mut cells = Vec::new();
        self.lay(items.clone(), self.map_rect(), 0, &mut cells);
        self.cells = cells;
        self.rows = items;
        if let Some(h) = &self.hover {
            let t = h.target;
            if !self.cells.iter().any(|c| c.item.target == t) {
                self.hover = None;
            }
        }
    }

    fn cell_at(&self, x: i32, y: i32) -> Option<usize> {
        let cells: Vec<Cell> = self.cells.iter().map(|c| c.cell).collect();
        hit(&cells, x, y)
    }

    /// The side pane's rows on the screen.
    fn page(&self) -> usize {
        (self.pane_rect().h.max(0) / ROW) as usize
    }

    /// The level-0 cell containing a point (what a double click goes into).
    fn top_cell_at(&self, x: i32, y: i32) -> Option<usize> {
        self.cells.iter().position(|c| c.cell.depth == 0 && c.cell.rect.contains(x, y))
    }

    fn row_at(&self, y: i32) -> Option<usize> {
        let pr = self.pane_rect();
        if y < pr.y {
            return None;
        }
        let i = ((y - pr.y) / ROW) as usize;
        let n = match self.panel {
            Panel::List => self.rows.len(),
            Panel::Candidates => self.cands.len(),
            Panel::Versions(i) => self.usage.nodes[i].versions.len(),
        };
        if i < n { Some(i) } else { None }
    }

    fn select(&mut self, path: Option<String>, mods: Mods) {
        let Some(p) = path else {
            if !mods.cmd && !mods.shift {
                self.selected.clear();
            }
            return;
        };
        if mods.cmd {
            if !self.selected.remove(&p) {
                self.selected.insert(p);
            }
        } else if mods.shift {
            self.selected.insert(p);
        } else {
            self.selected.clear();
            self.selected.insert(p);
        }
    }

    fn drill(&mut self, t: Target) -> bool {
        let next = match t {
            Target::Node(i) if self.usage.nodes[i].kind == NodeKind::Dir && !self.usage.nodes[i].children.is_empty() => Some(Level::Node(i)),
            Target::Part(Class::Versions) | Target::Versions(None) => Some(Level::Versions),
            Target::Part(Class::Trash) => {
                let t: Vec<usize> = self.usage.trash_dirs.iter().filter_map(|d| self.usage.find(&d.path)).collect();
                if t.len() == 1 { Some(Level::Node(t[0])) } else { None }
            }
            _ => None,
        };
        match next {
            Some(l) => {
                self.stack.push(l);
                self.panel = Panel::List;
                (self.anchor, self.from) = (None, None);
                self.relayout();
                true
            }
            None => false,
        }
    }

    fn up(&mut self) -> bool {
        if self.stack.len() > 1 {
            self.stack.pop();
            (self.anchor, self.from) = (None, None);
            self.relayout();
            true
        } else {
            false
        }
    }

    /// One event in; what the platform should do out.
    pub fn input(&mut self, ev: Input) -> Vec<Effect> {
        let mut fx = Vec::new();
        // USAGE-HOVER (SR1594): a card opened by the key follows the keyboard's row.
        let follow = matches!(ev, Input::Key(Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End, _)) && self.card.as_ref().is_some_and(|c| c.by_key);
        // Anything but a pointer move, the clock or the card's own keys closes the card and restarts the rest.
        match ev {
            Input::Move { .. } | Input::Tick { .. } | Input::Key(Key::Char('i' | 'r'), _) | Input::Key(Key::Esc, _) => {}
            _ => {
                self.card = None;
                self.hover_since = self.now_ms;
            }
        }
        match ev {
            Input::Tick { ms } => {
                self.now_ms = ms;
                if self.card.is_none() {
                    if let Some(it) = self.hover.clone() {
                        if ms.saturating_sub(self.hover_since) >= self.dwell_ms {
                            let (a, r) = (self.hover_at, self.hover_rect);
                            self.show_card(it, a, r, false);
                        }
                    }
                }
            }
            Input::Resize { w, h } => {
                self.w = w.max(0);
                self.h = h.max(0);
                self.relayout();
            }
            Input::Move { x, y } => {
                let pr = self.pane_rect();
                let (now, rect) = if self.map_rect().contains(x, y) {
                    match self.cell_at(x, y) {
                        Some(i) => (Some(self.cells[i].item.clone()), self.cells[i].cell.rect),
                        None => (None, Rect::default()),
                    }
                } else if pr.contains(x, y) && self.panel == Panel::List {
                    match self.row_at(y) {
                        Some(i) => (Some(self.rows[i].clone()), Rect::new(pr.x, pr.y + i as i32 * ROW, pr.w, ROW)),
                        None => (None, Rect::default()),
                    }
                } else {
                    (None, Rect::default())
                };
                // STEADY: on the same thing, nothing changes (the card stays put, nothing is asked again).
                if now.as_ref().map(|i| i.target) != self.hover.as_ref().map(|i| i.target) {
                    self.card = None;
                    self.hover_since = self.now_ms;
                    self.hover_rect = rect;
                    // A list row's card opens from the row's left edge, over the map.
                    self.hover_at = if pr.contains(x, y) { (pr.x, rect.y) } else { (x, y) };
                }
                self.hover = now;
            }
            Input::Release { .. } => {}
            Input::Press { x, y, clicks, mods } => {
                if y < TOP {
                    self.up();
                } else if self.map_rect().contains(x, y) {
                    if clicks >= 2 {
                        if let Some(i) = self.top_cell_at(x, y) {
                            let t = self.cells[i].item.target;
                            self.drill(t);
                        }
                    } else {
                        let p = self.cell_at(x, y).and_then(|i| self.path_of(self.cells[i].item.target).map(String::from));
                        self.select(p, mods);
                        (self.anchor, self.from) = (None, None);
                    }
                } else if self.pane_rect().contains(x, y) {
                    match self.panel {
                        Panel::List => {
                            if let Some(r) = self.row_at(y) {
                                if clicks >= 2 {
                                    let t = self.rows[r].target;
                                    self.drill(t);
                                } else {
                                    self.go(r, How::click(mods), false);
                                }
                            }
                        }
                        Panel::Candidates => {
                            if let Some(r) = self.row_at(y) {
                                self.pick(r);
                                self.cand_at = Some((r, false));
                            }
                        }
                        Panel::Versions(_) => {}
                    }
                }
            }
            // USAGE-CANDIDATES-KEYS (SR1615): while the outdated list shows, its keys are its own (they moved the hidden
            // list's selection, and Enter went into a folder nobody saw). Only rows on the screen are reached.
            Input::Key(k @ (Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End | Key::Enter | Key::Char(' ')), _) if self.panel == Panel::Candidates => {
                let n = self.cands.len().min(self.page());
                let at = self.cand_at.map(|c| c.0).filter(|&r| r < n);
                let to = match (k, at) {
                    (Key::Down, Some(r)) => Some((r + 1).min(n - 1)),
                    (Key::Up, Some(r)) => Some(r.saturating_sub(1)),
                    // The list ends with the screen: a page is all of it.
                    (Key::Home | Key::PageUp, _) => (n > 0).then_some(0),
                    (Key::End | Key::PageDown, _) => n.checked_sub(1),
                    (Key::Up | Key::Down, None) => (n > 0).then_some(0),
                    (_, Some(r)) => {
                        self.pick(r);
                        Some(r)
                    }
                    (_, None) => None,
                };
                self.cand_at = to.map(|r| (r, true));
            }
            Input::Key(k, mods) => match k {
                Key::Enter => {
                    if let Some(t) = self.key_target() {
                        self.drill(t);
                    }
                }
                Key::Esc if self.card.is_some() => {
                    self.card = None;
                }
                Key::Char('i') => {
                    if self.card.is_some() {
                        self.card = None;
                    } else {
                        self.show_key_card();
                    }
                }
                Key::All => {
                    self.selected = self.rows.iter().filter_map(|r| self.path_of(r.target)).filter(|p| words::name_of(p) != trash_core::TRASH_DIR_NAME).map(String::from).collect();
                    (self.anchor, self.keyed) = (self.key_row().or((!self.rows.is_empty()).then_some(0)), true);
                }
                Key::Char(' ') => {
                    if let Some(r) = self.key_row() {
                        self.go(r, How::Toggle, true);
                    }
                }
                Key::Back | Key::Esc => {
                    if self.panel != Panel::List {
                        self.panel = Panel::List;
                    } else if k == Key::Esc && self.more_chosen() {
                        self.selected.clear();
                        self.keyed = true;
                    } else {
                        self.up();
                    }
                }
                Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End => {
                    if !self.rows.is_empty() {
                        let cur = self.key_row().or_else(|| self.rows.iter().position(|r| self.path_of(r.target).is_some_and(|p| self.selected.contains(p))));
                        let (n, page) = (self.rows.len(), self.page().saturating_sub(1).max(1));
                        let next = match (k, cur) {
                            (Key::Home, _) => 0,
                            (Key::End, _) => n - 1,
                            (Key::PageDown, Some(c)) => (c + page).min(n - 1),
                            (Key::PageUp, Some(c)) => c.saturating_sub(page),
                            (Key::Down, Some(c)) => (c + 1).min(n - 1),
                            (Key::Up, Some(c)) => c.saturating_sub(1),
                            _ => 0,
                        };
                        self.go(next, How::key(mods), true);
                        let p = self.path_of(self.rows[next].target);
                        // USAGE-HOVER (SR1594): a row with no path (a part of the disk, a file's kept versions) cannot be
                        // selected; the keyboard rests on it as the pointer would, so the status line and the card say it.
                        if p.is_none() {
                            let r = self.row_rect(next);
                            (self.hover_at, self.hover_rect) = ((r.x, r.y), r);
                            self.hover = Some(self.rows[next].clone());
                        } else if self.hover.as_ref().is_some_and(|h| self.path_of(h.target).is_none()) {
                            self.hover = None;
                        }
                        if follow {
                            self.show_key_card();
                        }
                    }
                }
                Key::Left | Key::Right | Key::Undo | Key::Help | Key::Rename | Key::NewFolder | Key::Copy | Key::Cut | Key::Paste => {} // the grid's (SR1831), the window's (SR1855, SR1916)
                Key::Delete => match self.panel {
                    Panel::Candidates => {
                        if !self.picked.is_empty() {
                            fx.push(Effect::Plan(plan(&self.usage, &self.cands, &self.picked)));
                        }
                    }
                    _ => {
                        let v: Vec<String> = self.selected.iter().cloned().collect();
                        if !v.is_empty() {
                            fx.push(Effect::Trash(v));
                        }
                    }
                },
                Key::Char('c') => {
                    self.panel = if self.panel == Panel::Candidates { Panel::List } else { Panel::Candidates };
                    self.cand_at = None;
                }
                Key::Char('m') => {
                    self.mode = if self.mode == Mode::Kind { Mode::Age } else { Mode::Kind };
                }
                Key::Char('h') => {
                    self.show = match self.show {
                        Show::Inline => Show::Separate,
                        Show::Separate => Show::Off,
                        Show::Off => Show::Inline,
                    };
                    (self.anchor, self.from) = (None, None);
                    self.relayout();
                }
                Key::Char('r') => {
                    // USAGE-HOVER (SR1594): the item whose card shows (a part of the disk has no place to open), else the
                    // selection.
                    let p = match &self.card {
                        Some(c) => self.place_of(c.item.target).map(String::from),
                        None => match self.framed().or(self.key_row().filter(|_| self.selected.is_empty())) {
                            Some(r) => self.place_of(self.rows[r].target).map(String::from),
                            _ => self.selected.iter().next().cloned(),
                        },
                    };
                    fx.extend(p.map(Effect::Reveal));
                }
                Key::Char('v') => {
                    if let Some(Target::Node(i)) = self.single_selected_target() {
                        if !self.usage.nodes[i].versions.is_empty() {
                            self.panel = Panel::Versions(i);
                            fx.push(Effect::Versions(self.usage.nodes[i].path.clone()));
                        }
                    }
                }
                Key::Char(_) => {}
            },
        }
        fx
    }

    /// Candidate `r` picked, or put back.
    fn pick(&mut self, r: usize) {
        match self.picked.iter().position(|&p| p == r) {
            Some(k) => {
                self.picked.remove(k);
            }
            None => self.picked.push(r),
        }
    }

    /// The outdated list's row the keyboard is on (framed), if a key put it there.
    pub fn candidate_row(&self) -> Option<usize> {
        self.cand_at.filter(|c| c.1).map(|c| c.0)
    }

    /// Show the card for `item` near `anchor`, describing `cell`.
    fn show_card(&mut self, item: Item, anchor: (i32, i32), cell: Rect, by_key: bool) {
        let level = match self.level() {
            Level::Node(n) => Some(n),
            Level::Versions => None,
        };
        let content = card::content_at(&self.usage, &item, self.level_total(), level);
        self.card = Some(Card::new(item, content, self.w, anchor, cell, Rect::new(0, 0, self.w, self.h), by_key));
    }

    /// The keyboard's row in the list, while it still is one.
    fn key_row(&self) -> Option<usize> {
        self.anchor.filter(|&r| r < self.rows.len())
    }

    /// The row the keys are on, by a key, where that has to be drawn: it is not the one thing chosen.
    pub fn framed(&self) -> Option<usize> {
        self.apart().filter(|_| self.keyed)
    }

    /// The keys are on something that can be chosen.
    pub(crate) fn on_a_thing(&self) -> bool {
        self.apart().is_some()
    }

    fn apart(&self) -> Option<usize> {
        self.key_row().filter(|&r| self.path_of(self.rows[r].target).is_some_and(|p| !(self.selected.len() == 1 && self.selected.contains(p))))
    }

    /// More is chosen than what the keys are on: Escape lets go of that before it does anything else.
    pub fn more_chosen(&self) -> bool {
        self.selected.len() > 1 || (!self.selected.is_empty() && self.apart().is_some())
    }

    /// The person went to row `r` of the list, by a key or a press.
    fn go(&mut self, r: usize, how: How, key: bool) {
        let (rows, u) = (&self.rows, &self.usage);
        let path = |i: usize| rows.get(i).and_then(|r| path_in(u, r.target));
        self.keyed = key;
        choose(&mut self.selected, &mut self.from, self.anchor, r, how, path);
        self.anchor = Some(r);
    }

    /// What Enter, `i` and `r` act on: the row the keys were moved to, else the one selected item, else the keyboard's row when it has no
    /// path to select.
    fn key_target(&self) -> Option<Target> {
        match self.framed().or(self.key_row().filter(|_| self.selected.is_empty())) {
            Some(r) => Some(self.rows[r].target),
            None => self.single_selected_target(),
        }
    }

    fn row_rect(&self, i: usize) -> Rect {
        let pr = self.pane_rect();
        Rect::new(pr.x, pr.y + i as i32 * ROW, pr.w, ROW)
    }

    /// What Enter and F2 act on, where it is a thing on the disk, and whether it is a folder.
    pub(crate) fn key_path(&self) -> Option<(&str, bool)> {
        let t = self.key_target()?;
        let Target::Node(i) = t else { return None };
        self.path_of(t).map(|p| (p, self.usage.nodes[i].kind == NodeKind::Dir))
    }

    /// The line of the thing at `path` in the side pane, where it is on the screen.
    pub(crate) fn line_of(&self, path: &str) -> Option<Rect> {
        let r = self.rows.iter().position(|r| self.path_of(r.target) == Some(path)).filter(|&r| r < self.page() && self.panel == Panel::List)?;
        Some(self.row_rect(r)).filter(|r| r.w > 0)
    }

    /// The folder whose level is shown.
    pub(crate) fn level_path(&self) -> Option<&str> {
        match self.level() {
            Level::Node(i) => Some(&self.usage.nodes[i].path),
            Level::Versions => None,
        }
    }

    /// The card of [`Face::key_target`], at its cell in the map, else at its row.
    fn show_key_card(&mut self) {
        let Some(t) = self.key_target() else { return };
        let found = self.cells.iter().filter(|c| c.item.target == t).max_by_key(|c| c.cell.depth).map(|c| (c.item.clone(), c.cell.rect));
        let row = self.rows.iter().position(|r| r.target == t).map(|i| (self.rows[i].clone(), self.row_rect(i)));
        if let Some((it, r)) = found.or(row) {
            let pr = self.pane_rect();
            let anchor = if r.x >= pr.x && pr.w > 0 { (pr.x, r.y) } else { r.centre() };
            self.show_card(it, anchor, r, true);
        }
    }

    /// Where a target is on the disk (what a reveal opens): its own path, or the file its kept versions belong to.
    fn place_of(&self, t: Target) -> Option<&str> {
        match t {
            Target::VersionFile(i) => Some(self.usage.vfiles[i].path.as_str()),
            t => self.path_of(t),
        }
    }

    /// USAGE-HOVER (SR1594): `path` was not where this view saw it. The view says it is out of date from here on, in
    /// its top bar and, while nothing is pointed at, its status line; it keeps showing what it measured.
    pub fn mark_stale(&mut self, path: &str) {
        self.stale = Some(words::gone(words::name_of(path)));
        self.card = None;
        self.hover = None;
    }

    /// MATRIX-TRASH-BYSIZE (LEDGER SR1857): `f` changes the counted tree, or puts another in its place; the person stays where they
    /// are: the same levels as far as they are still there, the same panel, the same things selected and picked. What was
    /// selected and is gone gives way to the row that was after it, else before it.
    pub fn mended<R>(&mut self, f: impl FnOnce(&mut Usage) -> R) -> R {
        let path = |u: &Usage, i: usize| u.nodes[i].path.clone();
        let levels: Vec<Option<String>> = self.stack.iter().map(|l| if let Level::Node(i) = l { Some(path(&self.usage, *i)) } else { None }).collect();
        let versions = if let Panel::Versions(i) = self.panel { Some(path(&self.usage, i)) } else { None };
        let picked: Vec<(core::mem::Discriminant<CandidateKind>, String, u64)> = self.picked.iter().map(|&k| &self.cands[k]).map(|c| (core::mem::discriminant(&c.kind), c.path.clone(), c.when)).collect();
        let rows: Vec<Option<String>> = self.rows.iter().map(|r| self.path_of(r.target).map(String::from)).collect();
        let row = rows.iter().position(|p| p.as_ref().is_some_and(|p| self.selected.contains(p)));
        let r = f(&mut self.usage);
        let u = &self.usage;
        self.stack = levels.iter().map_while(|l| l.as_ref().map_or(Some(Level::Versions), |p| u.find(p).map(Level::Node))).collect();
        if self.stack.is_empty() {
            self.stack.push(Level::Node(u.root));
        }
        if let Some(p) = versions {
            self.panel = u.find(&p).map_or(Panel::List, Panel::Versions);
        }
        self.cands = offered(u);
        self.picked = picked.iter().filter_map(|p| self.cands.iter().position(|c| (core::mem::discriminant(&c.kind), &c.path, c.when) == (p.0, &p.1, p.2))).collect();
        self.cand_at = None;
        self.selected.retain(|p| u.find(p).is_some());
        (self.card, self.hover, self.anchor, self.from) = (None, None, None, None);
        self.relayout();
        if let (true, Some(at)) = (self.selected.is_empty(), row) {
            let there = |p: &&String| self.usage.find(p).is_some();
            if let Some(p) = rows[at..].iter().flatten().find(there).or_else(|| rows[..at].iter().flatten().rfind(there)).cloned() {
                self.choose(&p);
            }
        }
        r
    }

    /// The thing at `path` is the selected one, if the level shown has it.
    pub fn choose(&mut self, path: &str) {
        if let Some(at) = self.rows.iter().position(|r| self.path_of(r.target) == Some(path)) {
            self.go(at, How::Alone, true);
        }
    }

    /// These too, where the level shown has them.
    pub(crate) fn choose_also(&mut self, paths: &[&str]) {
        let these: BTreeSet<&str> = paths.iter().copied().collect();
        let here: Vec<String> = self.rows.iter().filter_map(|r| self.path_of(r.target)).filter(|p| these.contains(p)).map(String::from).collect();
        self.selected.extend(here);
    }

    /// The face's frame pass: ask the preview hook for the card on screen, until it answers (Pending asks again
    /// next pass; any other answer is kept and never asked again), then for the pictured cells on screen (cells.rs,
    /// AMBERTHUMBS SR1484), after [`Previews::pass`] opens the pass. True when the card or a cell changed.
    pub fn poll(&mut self, previews: &mut dyn Previews) -> bool {
        previews.pass();
        let card = self.card.as_mut().is_some_and(|c| c.poll(previews));
        let cells = self.poll_cells(previews);
        card || cells
    }

    /// Where the pointer last was (the pictured cells nearest it are asked first).
    pub fn pointer(&self) -> (i32, i32) {
        self.hover_at
    }

    fn single_selected_target(&self) -> Option<Target> {
        if self.selected.len() != 1 {
            return None;
        }
        let p = self.selected.iter().next()?;
        self.usage.find(p).map(Target::Node)
    }

    /// The level's total (the share denominator).
    fn level_total(&self) -> u64 {
        self.rows.iter().map(|r| r.weight).sum()
    }

    /// The status line: what the pointer is on, or what is selected.
    pub fn status(&self) -> String {
        let (p, sep) = self.status_parts();
        join(&p, sep)
    }

    /// The status line as parts, and their separator (every size fixed).
    pub fn status_parts(&self) -> (Parts, &'static str) {
        let unit = self.usage.unit();
        let s = |t: String, fixed: bool| (t, fixed);
        if self.panel == Panel::Candidates {
            let p = plan(&self.usage, &self.cands, &self.picked);
            return if self.picked.is_empty() {
                (alloc::vec![s(String::from("Pick what to remove; nothing is removed until you confirm."), false)], " ")
            } else {
                (
                    alloc::vec![
                        s(format!("{} picked: frees {}.", self.picked.len(), words::blocks(p.total, unit)), true),
                        s(String::from("Nothing is removed until you confirm."), false),
                    ],
                    " ",
                )
            };
        }
        if let Some(h) = &self.hover {
            let total = self.level_total();
            let mut v = alloc::vec![s(h.label.clone(), false), s(words::blocks(h.weight, unit), true), s(format!("{} of this view", words::share(h.weight, total)), true)];
            if let Target::Node(i) = h.target {
                let n = &self.usage.nodes[i];
                if n.kind == NodeKind::File && n.mtime > 0 {
                    v.push(s(format!("changed {}", words::ago(n.mtime, self.usage.config.now)), false));
                }
                if n.vers > 0 {
                    v.push(s(format!("plus {} kept versions holding {}", n.versions.len(), words::blocks(n.vers, unit)), true));
                }
            }
            return (v, SEP);
        }
        if let Some(w) = &self.stale {
            return (alloc::vec![s(w.clone(), false)], SEP);
        }
        if !self.selected.is_empty() {
            let sum: u64 = self.selected.iter().filter_map(|p| self.usage.find(p)).map(|i| self.usage.nodes[i].blocks).sum();
            return (alloc::vec![s(format!("{} selected", self.selected.len()), true), s(words::blocks(sum, unit), true)], SEP);
        }
        match self.usage.parts {
            Some(p) if self.top_level() => (
                alloc::vec![s(format!("{} used of {}", words::blocks(p.used, unit), words::blocks(p.block_count, unit)), true), s(format!("{} free", words::blocks(p.free, unit)), true)],
                SEP,
            ),
            _ => match self.usage.totals {
                None => (
                    alloc::vec![s(format!("{} in this folder.", words::blocks(self.level_total(), unit)), true), s(String::from(words::FREE_NOT_READ), false)],
                    " ",
                ),
                Some(_) => (alloc::vec![s(format!("{} in this folder", words::blocks(self.level_total(), unit)), true)], " "),
            },
        }
    }

    /// The top bar: where the view is.
    pub fn crumbs(&self) -> String {
        let mut s = String::new();
        for (k, l) in self.stack.iter().enumerate() {
            if k > 0 {
                s.push_str(" \u{203a} ");
            }
            match l {
                Level::Node(i) => s.push_str(&self.node_label(*i)),
                Level::Versions => s.push_str(words::part(Class::Versions)),
            }
        }
        if self.stale.is_some() {
            s.push_str(SEP);
            s.push_str(words::OUT_OF_DATE);
        }
        s
    }

    /// The side pane's lines (the list, the candidates or the versions), whole.
    pub fn pane_lines(&self) -> Vec<String> {
        self.pane_parts().iter().map(|p| join(p, SEP)).collect()
    }

    /// The side pane's rows as parts. Every row LEADS with its size (what it holds, or what removing it frees).
    pub fn pane_parts(&self) -> Vec<Parts> {
        let unit = self.usage.unit();
        match self.panel {
            Panel::List => self.rows.iter().map(|r| alloc::vec![(words::blocks(r.weight, unit), true), (r.label.clone(), false)]).collect(),
            Panel::Candidates => self.cands.iter().map(|c| candidate_parts(&self.usage, c)).collect(),
            Panel::Versions(i) => self.usage.nodes[i]
                .versions
                .iter()
                .rev()
                .map(|v| {
                    alloc::vec![
                        (format!("frees {}", words::blocks(v.only, unit)), true),
                        (format!("replaced {}", words::ago(v.mtime, self.usage.config.now)), false),
                        (format!("was {}", words::size(v.size)), true),
                    ]
                })
                .collect(),
        }
    }

    /// The pane's rows fitted into `max` pixels (`measure`: the text's advance).
    pub fn pane_fitted(&self, max: i32, measure: &mut dyn FnMut(&str) -> i32) -> Vec<String> {
        self.pane_parts().iter().map(|p| words::fit_parts(p, SEP, max, measure)).collect()
    }

    /// The status line fitted into `max` pixels.
    pub fn status_fitted(&self, max: i32, measure: &mut dyn FnMut(&str) -> i32) -> String {
        let (p, sep) = self.status_parts();
        words::fit_parts(&p, sep, max, measure)
    }
}

/// The label a cell `max` pixels wide can show: the whole label, or the label shortened in the MIDDLE through
/// [`words::fit_parts`] (the rows' rule), or nothing when fewer than [`LABEL_MIN`] of its characters would remain
/// (AMBERTRUE SR1381: "The file syste" cut at the cell's edge said something the label does not).
pub fn cell_label(label: &str, max: i32, measure: &mut dyn FnMut(&str) -> i32) -> Option<String> {
    if max <= 0 {
        return None;
    }
    let fitted = words::fit_parts(&[(String::from(label), false)], "", max, measure);
    if fitted == label {
        return Some(fitted);
    }
    let kept = fitted.chars().filter(|&c| c != '\u{2026}').count();
    (kept >= LABEL_MIN && measure(&fitted) <= max).then_some(fitted)
}

/// The fewest characters of its own a shortened cell label keeps (fewer: no label).
pub const LABEL_MIN: usize = 3;

/// One row of the outdated-first list, whole.
pub fn candidate_line(u: &Usage, c: &Candidate) -> String {
    join(&candidate_parts(u, c), SEP)
}

/// One row of the outdated-first list as parts: it LEADS with what removing it frees (never shortened), then what
/// it is (the name, shortened in the middle first when the row is narrow), then why and whether it can be undone.
pub fn candidate_parts(u: &Usage, c: &Candidate) -> Parts {
    use crate::candidates::Returns;
    let unit = u.unit();
    let size = match c.returns {
        Returns::Exact(n) => words::blocks(n, unit),
        Returns::AtMost(n) => format!("at most {}", words::blocks(n, unit)),
        Returns::AtLeast(n) => format!("at least {}", words::blocks(n, unit)),
        Returns::Pinned { .. } => String::from("nothing while a snapshot keeps it"),
    };
    let now = u.config.now;
    let q = |p: &str| format!("\u{201c}{}\u{201d}", words::name_of(p));
    let t = |x: String| (x, false);
    let mut v = alloc::vec![(size, true)];
    match c.kind {
        CandidateKind::EmptyTrash(_) => v.extend([t(String::from("Empty the Trash")), t(String::from("cannot be undone"))]),
        CandidateKind::TrashItem(_) => v.extend([t(q(&c.path)), t(format!("moved to the Trash {}", words::ago(c.when, now)))]),
        CandidateKind::Version { .. } => v.extend([
            t(q(&c.path)),
            t(format!("a kept version, replaced {}", words::ago(c.when, now))),
            t(String::from("cannot be undone")),
        ]),
        CandidateKind::Snapshot(_) => v.extend([t(format!("snapshot \u{201c}{}\u{201d}", c.path)), t(String::from("cannot be undone"))]),
        CandidateKind::OldFile(_) => v.extend([
            t(q(&c.path)),
            t(format!("not changed for {}", words::age(c.when, now))),
            t(String::from("once the Trash is emptied")),
        ]),
    }
    v
}

// ---------------------------------------------------------------------------------------------------------------
// Pixels (RASTER-ONE owed: the one shared fill-rect)

pub(crate) fn rgba(c: u32) -> [u8; 4] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]
}

pub(crate) fn tok(pair: (u32, u32), dark: bool) -> [u8; 4] {
    rgba(if dark { pair.1 } else { pair.0 })
}

/// The colour of a class (by kind), every one a palette_core token.
pub fn class_colour(c: Class, dark: bool) -> [u8; 4] {
    use palette_core as p;
    match c {
        Class::Folder => tok(p::SURFACE_SIDEBAR, dark),
        Class::Media => rgba(p::ACCENTS[0]),
        Class::Documents => rgba(p::ACCENTS[1]),
        Class::System => rgba(p::ACCENTS[7]),
        Class::Other => rgba(p::ACCENTS[6]),
        Class::Versions => rgba(p::ACCENTS[3]),
        Class::Trash => rgba(p::ACCENTS[4]),
        Class::Snapshot => rgba(p::ACCENTS[5]),
        Class::Overhead => tok(p::LINE_STRONG, dark),
        Class::Reserve => tok(p::LINE_CONTROL, dark),
        Class::Free => tok(p::SURFACE_CONTENT, dark),
        Class::Smaller => tok(p::TEXT_DISABLED, dark),
    }
}

/// The colour of an age band (the by-age mode), palette_core tokens.
pub fn age_colour(a: Age, dark: bool) -> [u8; 4] {
    use palette_core as p;
    match a {
        Age::Week => rgba(p::ACCENTS[2]),
        Age::Month => rgba(p::ACCENTS[1]),
        Age::Year => rgba(p::ACCENTS[3]),
        Age::Older => rgba(p::ACCENTS[4]),
        Age::Unknown => tok(p::TEXT_DISABLED, dark),
    }
}

pub(crate) fn fill(px: &mut [u8], w: i32, h: i32, r: Rect, c: [u8; 4]) {
    let (x0, y0) = (r.x.max(0), r.y.max(0));
    let (x1, y1) = ((r.x + r.w).min(w), (r.y + r.h).min(h));
    for y in y0..y1 {
        if x0 < x1 {
            px[((y * w + x0) * 4) as usize..((y * w + x1) * 4) as usize].as_chunks_mut::<4>().0.fill(c);
        }
    }
}

pub(crate) fn frame(px: &mut [u8], w: i32, h: i32, r: Rect, t: i32, c: [u8; 4]) {
    fill(px, w, h, Rect::new(r.x, r.y, r.w, t), c);
    fill(px, w, h, Rect::new(r.x, r.y + r.h - t, r.w, t), c);
    fill(px, w, h, Rect::new(r.x, r.y, t, r.h), c);
    fill(px, w, h, Rect::new(r.x + r.w - t, r.y, t, r.h), c);
}

fn item_colour(f: &Face, it: &Item) -> [u8; 4] {
    let age_mode = f.mode == Mode::Age;
    match it.target {
        Target::Node(_) | Target::Own(_) | Target::VersionFile(_) if age_mode && it.class != Class::Folder && it.class != Class::Trash => {
            age_colour(Age::of(it.mtime, f.usage.config.now), f.dark)
        }
        _ => class_colour(it.class, f.dark),
    }
}

/// Paint the face: `w * h * 4` RGBA bytes, top row first. `labels` draws the words; without it the picture has no
/// text (and does not depend on a font).
pub fn paint(f: &Face, mut labels: Option<&mut dyn Text>) -> Vec<u8> {
    use palette_core as p;
    let (w, h) = (f.w.max(0), f.h.max(0));
    let mut px = alloc::vec![0u8; (w as usize) * (h as usize) * 4];
    let d = f.dark;
    fill(&mut px, w, h, Rect::new(0, 0, w, h), tok(p::SURFACE_WINDOW, d));
    fill(&mut px, w, h, Rect::new(0, 0, w, TOP), tok(p::SURFACE_SIDEBAR, d));
    fill(&mut px, w, h, Rect::new(0, TOP - 1, w, 1), tok(p::LINE_SUBTLE, d));
    fill(&mut px, w, h, Rect::new(0, h - STATUS, w, STATUS), tok(p::SURFACE_SIDEBAR, d));
    fill(&mut px, w, h, Rect::new(0, h - STATUS, w, 1), tok(p::LINE_SUBTLE, d));
    let accent = rgba(p::ACCENTS[0]);
    // The map.
    for c in &f.cells {
        let r = c.cell.rect;
        if r.w <= 0 || r.h <= 0 {
            continue;
        }
        let col = item_colour(f, &c.item);
        fill(&mut px, w, h, r, col);
        frame(&mut px, w, h, r, 1, tok(if c.cell.depth == 0 { p::LINE_STRONG } else { p::LINE_SUBTLE }, d));
    }
    // AMBERTHUMBS (SR1484): the pictured cells, inside their margin, before any frame is drawn over the map.
    crate::cells::paint_pictures(f, &mut px, w, h);
    for c in &f.cells {
        let r = c.cell.rect;
        let sel = f.path_of(c.item.target).is_some_and(|q| f.selected.contains(q)) && matches!(c.item.target, Target::Node(_));
        if sel && r.w > 6 && r.h > 6 {
            // A dark 2 px frame with a light 1 px line inside: visible on every class colour (the accent is a fill).
            frame(&mut px, w, h, r, 2, tok(p::TEXT_PRIMARY, d));
            frame(&mut px, w, h, r.inset(2), 1, rgba(p::ON_FILL));
        }
    }
    if let Some(hv) = &f.hover {
        if let Some(c) = f.cells.iter().find(|c| c.item.target == hv.target) {
            frame(&mut px, w, h, c.cell.rect, 1, tok(p::TEXT_PRIMARY, d));
        }
    }
    // The side pane.
    let pr = f.pane_rect();
    if pr.w > 0 {
        fill(&mut px, w, h, pr, tok(p::SURFACE_CONTENT, d));
        fill(&mut px, w, h, Rect::new(pr.x, pr.y, 1, pr.h), tok(p::LINE_SUBTLE, d));
        let max = f.rows.iter().map(|r| r.weight).max().unwrap_or(1).max(1);
        match f.panel {
            Panel::List => {
                for (k, r) in f.rows.iter().enumerate() {
                    let y = pr.y + k as i32 * ROW;
                    if y + ROW > pr.y + pr.h {
                        break;
                    }
                    let sel = f.path_of(r.target).is_some_and(|q| f.selected.contains(q));
                    if sel {
                        fill(&mut px, w, h, Rect::new(pr.x + 1, y, pr.w - 1, ROW), tok(p::SURFACE_SUNKEN, d));
                        fill(&mut px, w, h, Rect::new(pr.x + 1, y, 3, ROW), accent);
                    }
                    if f.framed() == Some(k) {
                        frame(&mut px, w, h, Rect::new(pr.x + 1, y, pr.w - 1, ROW), 1, tok(p::TEXT_PRIMARY, d));
                    }
                    let bw = ((pr.w - 12) as u128 * r.weight as u128 / max as u128) as i32;
                    fill(&mut px, w, h, Rect::new(pr.x + 6, y + ROW - 5, bw.max(1), 3), item_colour(f, r));
                }
            }
            Panel::Candidates => {
                for k in 0..f.cands.len() {
                    let y = pr.y + k as i32 * ROW;
                    if y + ROW > pr.y + pr.h {
                        break;
                    }
                    if f.picked.contains(&k) {
                        fill(&mut px, w, h, Rect::new(pr.x + 1, y, pr.w - 1, ROW), tok(p::SURFACE_SUNKEN, d));
                        fill(&mut px, w, h, Rect::new(pr.x + 1, y, 3, ROW), rgba(p::STATUS_CRITICAL));
                    }
                    fill(&mut px, w, h, Rect::new(pr.x + 6, y + ROW - 1, pr.w - 12, 1), tok(p::LINE_SUBTLE, d));
                    if f.candidate_row() == Some(k) {
                        // The keyboard's frame, over the picked band, clear of its red edge.
                        let (r, ink) = (Rect::new(pr.x + 4, y, pr.w - 4, ROW), rgba(p::ACCENTS[0]));
                        for e in [Rect::new(r.x, r.y, r.w, 2), Rect::new(r.x, r.y + r.h - 2, r.w, 2), Rect::new(r.x + r.w - 2, r.y, 2, r.h), Rect::new(r.x, r.y, 2, r.h)] {
                            fill(&mut px, w, h, e, ink);
                        }
                    }
                }
            }
            Panel::Versions(i) => {
                for k in 0..f.usage.nodes[i].versions.len() {
                    let y = pr.y + k as i32 * ROW;
                    fill(&mut px, w, h, Rect::new(pr.x + 1, y, 3, ROW - 2), rgba(p::ACCENTS[3]));
                }
            }
        }
    }
    // The words.
    if let Some(t) = labels.as_deref_mut() {
        let ink = tok(p::TEXT_PRIMARY, d);
        let ink2 = tok(p::TEXT_SECONDARY, d);
        let on = rgba(p::ON_FILL);
        t.text(&mut px, w as u32, h as u32, &f.crumbs(), 8, 15, ink, (0, w));
        // Every row is FITTED, never clipped: a size is the part a person acts on (the name gives way first).
        let status = {
            let mut m = |s: &str| t.width(s).unwrap_or(s.chars().count() as i32 * words::CHAR_PX);
            f.status_fitted(w - 16, &mut m)
        };
        t.text(&mut px, w as u32, h as u32, &status, 8, h - 6, ink2, (0, w));
        for c in &f.cells {
            let r = c.cell.rect;
            let big = r.w >= 40 && r.h >= 14;
            let folder_band = c.cell.depth + 1 < NEST && r.h >= 40 && !f.inner_of(&c.item).is_empty();
            if big && (folder_band || f.inner_of(&c.item).is_empty() || c.cell.depth + 1 >= NEST || r.h < 24) {
                let ink = if matches!(c.item.class, Class::Folder | Class::Free | Class::Overhead | Class::Reserve | Class::Smaller) { ink } else { on };
                // Fitted, never cut at the cell's edge (AMBERTRUE SR1381): shortened in the middle, or not drawn at all.
                let label = {
                    let mut m = |s: &str| t.width(s).unwrap_or(s.chars().count() as i32 * words::CHAR_PX);
                    cell_label(&c.item.label, r.w - 6, &mut m)
                };
                if let Some(label) = label {
                    t.text(&mut px, w as u32, h as u32, &label, r.x + 4, r.y + 11, ink, (r.x + 2, r.x + r.w - 2));
                }
            }
        }
        if pr.w > 0 {
            let lines = {
                let mut m = |s: &str| t.width(s).unwrap_or(s.chars().count() as i32 * words::CHAR_PX);
                f.pane_fitted(pr.w - 12, &mut m)
            };
            for (k, line) in lines.iter().enumerate() {
                let y = pr.y + k as i32 * ROW;
                if y + ROW > pr.y + pr.h {
                    break;
                }
                t.text(&mut px, w as u32, h as u32, line, pr.x + 8, y + 11, ink, (pr.x + 6, pr.x + pr.w - 4));
            }
        }
    }
    if let Some(c) = &f.card {
        paint_card(f, c, &mut px, w, h, labels);
    }
    px
}

/// The card: on top of everything, its size fixed (an answer only fills the box and the reserved lines). FINDERTHUMBS
/// (SR1498): the ONE card painter's, which the browser's card is drawn by too.
fn paint_card(f: &Face, c: &Card, px: &mut [u8], w: i32, h: i32, labels: Option<&mut dyn Text>) {
    blit(px, w, h, c.rect, &c.paint(f.dark, labels));
}

/// Copy the `r.w x r.h` RGBA `src` onto `px` at `r`, clipped to the `w x h` picture.
pub(crate) fn blit(px: &mut [u8], w: i32, h: i32, r: Rect, src: &[u8]) {
    for yy in 0..r.h {
        let qy = r.y + yy;
        if qy < 0 || qy >= h {
            continue;
        }
        let (from, to) = ((-r.x).max(0), (w - r.x).min(r.w));
        if from < to {
            let (s, o, n) = (((yy * r.w + from) * 4) as usize, ((qy * w + r.x + from) * 4) as usize, ((to - from) * 4) as usize);
            px[o..o + n].copy_from_slice(&src[s..s + n]);
        }
    }
}

