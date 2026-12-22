// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Matrix — kernel-by-ruling R50
//!
//! QUARRY3 (rmbp-ledger B413, MACPARITY row 27) — Quarry's TOOLBAR and PATH BAR. Quarry is the Finder by ruling (R50).
//!
//! * **Back / Forward** — a [`History`] of the places the list pane showed (every `show` that changed the
//!   directory; a travel through the history does not record itself). `<` / `>` keys too.
//!   RELISTREAD (B853): a Back / Forward steps the history ONLY in the show that lands it — [`after_show`] is the one
//!   place ([`History::arrive`]); the press only PEEKS. A deferred step that is dropped leaves the history untouched,
//!   and a second Back while one is pending re-aims at the same place (one step) and never stacks (PENDSTACK owed).
//! * **The view switcher** — List | Icons | Columns (`v` cycles). The icon view is `iconview.rs`; the columns view
//!   (Miller columns, COLUMNSVIEW B436) is `millercols.rs`.
//! * **Search** — a field at the right of the toolbar (a press, or `/`, focuses it); every keystroke re-runs a
//!   NAME match through UnaFS's name index (`fs::search::query` → `UnaFS::find_names`, ONE range scan, NAMEINDEX
//!   B432 — the launcher's seam too), else (a FAT root) the names one bounded walk finds, a step a pass ([`service`]). The hits replace the list (their paths as
//!   names, under `/`), Return keeps them, Esc (or emptying the field) puts the directory back.
//! * **The path bar** — under the toolbar, the current place as segments `/ > volumes > UnaOS`; a press on a
//!   segment goes there. The last activation's result (the only feedback a launch has) still rides it.
//!
//! Window state, not a preference (no store, R79). Lock order: `MODEL` then `TB`.
//! Witness: `[quarry3] search q=<q> hits=<n> src=<una-name-index|walk|walk-so-far> names=<n> ms=<n>` per keystroke.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use super::{fill, text, theme, Act, DirEnt, Geom, Model, NodeKind, Pane, Rect, MODEL, PAD};

/// History depth (each way).
const HIST_MAX: usize = 32;
/// Characters the search field takes.
const QUERY_MAX: usize = 48;
/// Hits a search shows.
const HITS_MAX: usize = 256;

/// The list pane's view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum View {
    List,
    Icons,
    /// COLUMNSVIEW (B436): Miller columns (`millercols.rs`).
    Columns,
}

/// Back/forward over visited places. Pure: the fixture drives its own instance.
#[derive(Default)]
pub(super) struct History {
    back: Vec<String>,
    fwd: Vec<String>,
    cur: String,
}

impl History {
    /// The list pane now shows `path`: a NEW place pushes the old one on Back and clears Forward.
    pub fn visit(&mut self, path: &str) {
        if self.cur == path {
            return;
        }
        if !self.cur.is_empty() {
            if self.back.len() >= HIST_MAX {
                self.back.remove(0);
            }
            self.back.push(core::mem::take(&mut self.cur));
        }
        self.fwd.clear();
        self.cur = String::from(path);
    }
    /// Step back: the place to show, the current one moving to Forward.
    pub fn back(&mut self) -> Option<String> {
        let p = self.back.pop()?;
        self.fwd.push(core::mem::replace(&mut self.cur, p.clone()));
        Some(p)
    }
    pub fn forward(&mut self) -> Option<String> {
        let p = self.fwd.pop()?;
        self.back.push(core::mem::replace(&mut self.cur, p.clone()));
        Some(p)
    }
    /// RELISTREAD (B853): the place Back / Forward would show, without stepping.
    pub fn peek_back(&self) -> Option<String> {
        self.back.last().cloned()
    }
    pub fn peek_forward(&self) -> Option<String> {
        self.fwd.last().cloned()
    }
    /// RELISTREAD (B853): a Back (`back`) or Forward step LANDED on `path`: step when `path` is still that way's next
    /// place, else (the history moved under a deferred step) record it as a visit.
    pub fn arrive(&mut self, back: bool, path: &str) {
        let next = if back { self.back.last() } else { self.fwd.last() };
        if next.map_or(false, |p| p == path) {
            let _ = if back { self.back() } else { self.forward() };
        } else {
            self.visit(path);
        }
    }
    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }
    pub fn can_forward(&self) -> bool {
        !self.fwd.is_empty()
    }
}

struct Search {
    focused: bool,
    active: bool,
    q: String,
    /// The directory the list showed before the search took it.
    saved: String,
    hits: usize,
    src: &'static str,
    /// Whose names the list shows.
    who: String,
}

struct Tb {
    hist: History,
    view: View,
    search: Search,
}

static TB: crate::sync::Mutex<Tb> = crate::sync::Mutex::new(Tb {
    hist: History { back: Vec::new(), fwd: Vec::new(), cur: String::new() },
    view: View::List,
    search: Search { focused: false, active: false, q: String::new(), saved: String::new(), hits: 0, src: "-", who: String::new() },
});
/// What the next `show` records (RELISTREAD B853: a word, not a flag): a visit, the place kept as current (a
/// search's restore), or a Back / Forward step landing ([`History::arrive`]).
const VISIT: u8 = 0;
const KEEP: u8 = 1;
const BACK: u8 = 2;
const FWD: u8 = 3;
static TRAVEL: AtomicU8 = AtomicU8::new(VISIT);
/// The search's own `show`s (restoring the directory) must not end the search they belong to.
static SEARCHING: AtomicBool = AtomicBool::new(false);

pub(super) fn view() -> View {
    TB.lock().view
}

// ── Layout (pure: the painter and the router read the same numbers) ─────────────────────────────

/// The toolbar's controls, in surface px.
pub(super) struct Layout {
    pub back: Rect,
    pub fwd: Rect,
    pub list: Rect,
    pub icons: Rect,
    pub columns: Rect,
    pub search: Rect,
    /// The path bar row.
    pub path: Rect,
}

pub(super) fn layout(g: &Geom) -> Layout {
    let tb_h = g.bar_h() / 2;
    let bs = g.row_h();
    let y = (tb_h - bs) / 2;
    let back = Rect { x: PAD(), y, w: bs, h: bs };
    let fwd = Rect { x: back.x + bs + g.ts, y, w: bs, h: bs };
    let seg = 6 * g.cell_w();
    let list = Rect { x: fwd.x + bs + 4 * PAD(), y, w: seg, h: bs };
    let icons = Rect { x: list.x + seg, y, w: seg, h: bs };
    let columns = Rect { x: icons.x + seg, y, w: seg + 2 * g.cell_w(), h: bs };
    let sw = (g.w / 4).max(16 * g.cell_w()).min(g.w / 3);
    let search = Rect { x: g.w.saturating_sub(PAD() + sw), y, w: sw, h: bs };
    Layout { back, fwd, list, icons, columns, search, path: Rect { x: 0, y: tb_h, w: g.w, h: g.bar_h() - tb_h } }
}

/// The path bar's segments: `(x0, x1, path)` for `cwd`, drawn from `x` at advance `cw`, `" > "` between.
pub(super) fn segments(cwd: &str, x: usize, cw: usize) -> Vec<(usize, usize, String, String)> {
    let mut out: Vec<(usize, usize, String, String)> = Vec::new();
    let mut px = x;
    out.push((px, px + cw, String::from("/"), String::from("/")));
    px += cw + 3 * cw;
    let mut acc = String::new();
    for part in cwd.split('/').filter(|s| !s.is_empty()) {
        acc.push('/');
        acc.push_str(part);
        let w = part.len() * cw;
        out.push((px, px + w, String::from(part), acc.clone()));
        px += w + 3 * cw;
    }
    out
}

// ── The listing hook ────────────────────────────────────────────────────────────────────────────

/// After every `show` (live.rs's listing pass): record the place, end a search the person navigated out of,
/// and let the sidebar re-derive its rows when the volumes moved.
pub(super) fn after_show(m: &mut Model) {
    super::sidebar::refresh(false);
    let mut t = TB.lock();
    if !SEARCHING.load(Ordering::Relaxed) && t.search.active {
        t.search.active = false;
        t.search.focused = false;
        t.search.q.clear();
    }
    match TRAVEL.load(Ordering::Relaxed) {
        BACK => t.hist.arrive(true, &m.cwd), // RELISTREAD (B853): the step happens in the show that lands it
        FWD => t.hist.arrive(false, &m.cwd),
        KEEP => t.hist.cur = m.cwd.clone(),
        _ if !t.search.active => t.hist.visit(&m.cwd),
        _ => {}
    }
}

/// NAVTRAVEL (B841): focus and status are set BEFORE the navigate (a deferred one leaves `opening <leaf>` showing),
/// and a raised door is re-worded with the step (a door that is down stays down: q3_key's `<` / `>`).
fn travel(m: &mut Model, to: Option<String>, t: super::livedir::Travel) -> bool {
    let Some(p) = to else { return false };
    m.focus = Pane::List;
    m.status = None;
    {
        let _door = super::livedir::Door::reword(t);
        arrive(m, &p, t);
    }
    serial_println!("[quarry3] travel -> {}", p);
    true
}

/// NAVTRAVEL (B841): a history step's arrival — the ONE place TRAVEL is raised for a navigate, by the synchronous step
/// and by the deferred install (`livedir::nav_install`) alike, so it is never left set across a drop. RELISTREAD
/// (B853): it carries the step's way, and the show that lands records the step ([`after_show`]); a deferred navigate
/// shows nothing here, so the history is untouched until its install lands.
pub(super) fn arrive(m: &mut Model, path: &str, t: super::livedir::Travel) {
    let word = match t {
        super::livedir::Travel::Back => BACK,
        super::livedir::Travel::Forward => FWD,
        _ => VISIT,
    };
    TRAVEL.store(word, Ordering::Relaxed);
    m.navigate(path);
    TRAVEL.store(VISIT, Ordering::Relaxed);
}

/// RELISTREAD (B853): the press PEEKS; the step is taken by the show that lands (a re-press while pending re-aims).
pub(super) fn go_back(m: &mut Model) -> bool {
    let to = TB.lock().hist.peek_back();
    travel(m, to, super::livedir::Travel::Back)
}

pub(super) fn go_forward(m: &mut Model) -> bool {
    let to = TB.lock().hist.peek_forward();
    travel(m, to, super::livedir::Travel::Forward)
}

/// NAVTRAVEL (B841): the history's current place, its forward depth and (RELISTREAD B853) its back depth (`tests
/// quarryio`'s travel, key and drop probes).
pub(super) fn history() -> (String, usize, usize) {
    let t = TB.lock();
    (t.hist.cur.clone(), t.hist.fwd.len(), t.hist.back.len())
}

fn set_view(v: View) {
    let mut t = TB.lock();
    if t.view != v {
        t.view = v;
        serial_println!("[quarry3] view={}", mode_name(v));
        drop(t); super::folderview::set_mode(mode_name(v)); // FOLDERVIEW (B424): the folder's mode, latched · COLUMNSVIEW (B436): by name
    }
}

// ── Search ──────────────────────────────────────────────────────────────────────────────────────

/// Every name containing `q`: `(absolute path, is_dir)`, the source, and the names walked. Waits for the walk: for the
/// fixtures. A window asks [`names_now`].
pub(super) fn search_names(q: &str, max: usize) -> (Vec<(String, bool)>, &'static str, usize) {
    // NAMEINDEX (B432): a native root with its name index answers in ONE range scan (`fs::search::query`,
    // the launcher's seam too) — leaf prefix, then word prefix; no directory is read.
    if let Some(hits) = crate::fs::search::query(q, max) {
        return (hits.into_iter().map(|h| (h.path, h.dir)).collect(), crate::fs::search::SRC_INDEX, 0);
    }
    search_walk("/", q, max, &crate::fs::search::asker())
}

/// The whole walk from `root` as `who`, then the match.
fn search_walk(root: &str, q: &str, max: usize, who: &str) -> (Vec<(String, bool)>, &'static str, usize) {
    let mut w = crate::fs::search::Walk::new(&[String::from(root)], crate::fs::search::SNAP_BUDGET, who, true);
    let mut names = Vec::new();
    while !w.done() {
        names.extend(w.step());
        crate::arch::sched::yield_now();
    }
    (matching(&names, q, max), "walk", names.len())
}

/// Names whose leaf contains `q`, in the walk's order.
fn matching(names: &[crate::fs::search::Hit], q: &str, max: usize) -> Vec<(String, bool)> {
    let ql = q.to_ascii_lowercase();
    if ql.is_empty() {
        return Vec::new();
    }
    names.iter().filter(|h| crate::fs::search::leaf(&h.path).to_ascii_lowercase().contains(ql.as_str())).take(max).map(|h| (h.path.clone(), h.dir)).collect()
}

/// A root with no ready name index (HELDHOME SR10305): the names are walked ONCE for a search, a step a pass
/// ([`service`]), and a key only looks through what was found so far. The walk ran inside the key handler, whole, for
/// every key.
struct Walked {
    /// `None`: finished, or none begun.
    walk: Option<crate::fs::search::Walk>,
    who: String,
    names: Vec<crate::fs::search::Hit>,
    /// Which walk this is: a step that ran while another was begun is thrown away.
    turn: u64,
    done: bool,
    /// Something stayed busy: names may be missing.
    missed: bool,
    shown: u64,
}
static WALKED: crate::sync::Mutex<Walked> = crate::sync::Mutex::new(Walked { walk: None, who: String::new(), names: Vec::new(), turn: 0, done: false, missed: false, shown: 0 });
/// A walk or its names are held: the pass has something to do.
static WALK_ON: AtomicBool = AtomicBool::new(false);
/// The list shows hits, from the index or a walk: the pass looks whether they are still the right person's.
static SHOWN_ON: AtomicBool = AtomicBool::new(false);
/// How often a walk's new names are shown.
const MORE_MS: u64 = 500;

fn walk_begin(w: &mut Walked, who: String) {
    w.walk = Some(crate::fs::search::Walk::new(&[String::from("/")], crate::fs::search::SNAP_BUDGET, &who, true));
    w.who = who;
    w.names = Vec::new();
    w.turn += 1;
    w.done = false;
    w.missed = false;
    w.shown = crate::arch::ms();
    WALK_ON.store(true, Ordering::Release);
}

/// What a key shows, with no disk walk: the index's answer, or the names walked so far (the first key begins the walk).
fn names_now(q: &str, max: usize) -> (Vec<(String, bool)>, &'static str, usize) {
    if let Some(hits) = crate::fs::search::query(q, max) {
        return (hits.into_iter().map(|h| (h.path, h.dir)).collect(), crate::fs::search::SRC_INDEX, 0);
    }
    let who = crate::fs::search::asker();
    let mut w = WALKED.lock();
    if !WALK_ON.load(Ordering::Acquire) || w.who != who {
        walk_begin(&mut w, who);
    }
    (matching(&w.names, q, max), if !w.done { LOOKING } else if w.missed { MISSED } else { "walk" }, w.names.len())
}

/// The source word while the walk is not finished (the path bar shows it).
const LOOKING: &str = "still looking";
/// The walk is finished, but the disk stayed busy for a part of it.
const MISSED: &str = "some folders could not be read";

/// The pass: one step of the walk, and the list filled again when more was found. Idle: one atomic load.
pub(super) fn service() {
    if !WALK_ON.load(Ordering::Acquire) && !SHOWN_ON.load(Ordering::Acquire) {
        return;
    }
    let who = crate::fs::search::asker();
    let (searching, stale) = {
        let t = TB.lock();
        (super::is_open() && t.search.active, t.search.who != who)
    };
    if searching && stale {
        refill(); // another person: the last one's names leave the screen now, and a walk begins for this one
    }
    let (walk, turn) = {
        let mut w = WALKED.lock();
        if !searching {
            // the search ended, or the window went: the next one walks afresh
            *w = Walked { walk: None, who: String::new(), names: Vec::new(), turn: w.turn + 1, done: false, missed: false, shown: 0 };
            SHOWN_ON.store(false, Ordering::Release);
            WALK_ON.store(false, Ordering::Release);
            return;
        }
        if WALK_ON.load(Ordering::Acquire) && w.who != who {
            walk_begin(&mut w, who);
        }
        (w.walk.take(), w.turn)
    };
    let Some(mut walk) = walk else { return };
    let new = walk.step(); // no lock of Quarry's is held: a key pressed now does not wait
    let show = {
        let mut w = WALKED.lock();
        if w.turn != turn {
            return;
        }
        w.names.extend(new);
        w.done = walk.done();
        w.missed = walk.missed > 0;
        if w.done {
            serial_println!("[quarry3] walk names={} truncated={} slowest_step_ms={} missed={}", w.names.len(), walk.truncated as u8, walk.slowest, walk.missed);
        } else {
            w.walk = Some(walk);
        }
        let now = crate::arch::ms();
        let show = w.done || now.saturating_sub(w.shown) >= MORE_MS;
        if show {
            w.shown = now;
        }
        show
    };
    if show {
        refill();
    }
}

/// The list again from more names, the selected row kept.
fn refill() {
    {
        let mut guard = MODEL.lock();
        let Some(m) = guard.as_mut() else { return };
        let who = crate::fs::search::asker();
        let (active, q, shown, same) = {
            let t = TB.lock();
            (t.search.active, t.search.q.clone(), t.search.hits, t.search.who == who)
        };
        if !active {
            return;
        }
        let (now, src, _) = names_now(&q, HITS_MAX);
        if same && now.len() == shown {
            // nothing new for these letters (one person's walk only adds): the list stays as it is
            let mut t = TB.lock();
            if t.search.src == src {
                return;
            }
            t.search.src = src;
            drop(t);
            drop(guard);
            super::repaint();
            return;
        }
        let was = (m.list.get(m.list_sel).map(|e| e.name.clone()), m.list_scroll);
        SEARCHING.store(true, Ordering::Relaxed);
        run_search(m);
        SEARCHING.store(false, Ordering::Relaxed);
        if let Some(i) = was.0.and_then(|n| m.list.iter().position(|e| e.name == n)) {
            m.list_sel = i;
            m.list_scroll = was.1;
        }
        m.settle();
    }
    super::repaint();
}

/// Re-run the search for the field's text (a keystroke), or put the directory back when it is empty.
fn run_search(m: &mut Model) {
    let (q, saved, was_active) = {
        let t = TB.lock();
        (t.search.q.clone(), t.search.saved.clone(), t.search.active)
    };
    if q.is_empty() {
        if was_active {
            end_search(m);
        }
        return;
    }
    if !was_active {
        let mut t = TB.lock();
        t.search.saved = m.cwd.clone();
        t.search.active = true;
    }
    let _ = saved;
    let t0 = crate::arch::ms();
    let who = crate::fs::search::asker(); // read first: a change after this is seen by the next pass
    let (hits, src, walked) = names_now(&q, HITS_MAX);
    let n = hits.len();
    m.list = hits
        .into_iter()
        .map(|(p, d)| DirEnt { name: String::from(p.trim_start_matches('/')), kind: if d { NodeKind::Dir } else { NodeKind::File }, size: 0, mtime: None })
        .collect();
    m.cwd = String::from("/");
    m.list_sel = 0;
    m.list_scroll = 0;
    m.list_truncated = false;
    m.err = None;
    super::columns::after_show(m);
    {
        let mut t = TB.lock();
        t.search.hits = n;
        t.search.src = src;
        t.search.who = who;
    }
    SHOWN_ON.store(true, Ordering::Release);
    serial_println!("[quarry3] search q={} hits={} src={} names={} ms={}", q, n, if src == LOOKING { "walk-so-far" } else if src == MISSED { "walk-missed" } else { src }, walked, crate::arch::ms().saturating_sub(t0));
}

fn end_search(m: &mut Model) {
    let saved = {
        let mut t = TB.lock();
        t.search.active = false;
        t.search.focused = false;
        t.search.q.clear();
        core::mem::take(&mut t.search.saved)
    };
    SEARCHING.store(true, Ordering::Relaxed);
    TRAVEL.store(KEEP, Ordering::Relaxed);
    m.show(if saved.is_empty() { "/" } else { saved.as_str() });
    TRAVEL.store(VISIT, Ordering::Relaxed);
    SEARCHING.store(false, Ordering::Relaxed);
}

// ── Input ───────────────────────────────────────────────────────────────────────────────────────

/// A key while the SEARCH FIELD holds the keyboard. `true` = consumed.
pub(super) fn key_search(c: u8) -> bool {
    if !TB.lock().search.focused {
        return false;
    }
    let mut guard = MODEL.lock();
    let Some(m) = guard.as_mut() else { return false };
    match c {
        0x1b => {
            if TB.lock().search.active {
                end_search(m);
            } else {
                TB.lock().search.focused = false;
            }
        }
        b'\r' | b'\n' => {
            TB.lock().search.focused = false;
            m.focus = Pane::List;
        }
        0x08 | 0x7f => {
            TB.lock().search.q.pop();
            SEARCHING.store(true, Ordering::Relaxed);
            run_search(m);
            SEARCHING.store(false, Ordering::Relaxed);
        }
        0x20..=0x7e => {
            {
                let mut t = TB.lock();
                if t.search.q.len() >= QUERY_MAX {
                    return true;
                }
                t.search.q.push(c as char);
            }
            SEARCHING.store(true, Ordering::Relaxed);
            run_search(m);
            SEARCHING.store(false, Ordering::Relaxed);
        }
        _ => return false, // arrows fall through to the list
    }
    m.settle();
    true
}

/// Toolbar keys with the list/tree focused: `<` back, `>` forward, `v` view, `/` search. `true` = consumed.
pub(super) fn key(c: u8) -> bool {
    match c {
        b'<' | b'>' => {
            let mut guard = MODEL.lock();
            let Some(m) = guard.as_mut() else { return false };
            let _door = super::livedir::Door::travel(if c == b'<' { super::livedir::Travel::Back } else { super::livedir::Travel::Forward }); // RELISTREAD (B853) KEYTRAVEL: raised under MODEL, so a cold step reads off the lock
            let _ = if c == b'<' { go_back(m) } else { go_forward(m) };
            m.settle();
            true
        }
        b'v' | b'V' => {
            let v = match view() { View::List => View::Icons, View::Icons => View::Columns, View::Columns => View::List };
            set_view(v);
            true
        }
        b'/' => {
            TB.lock().search.focused = true;
            true
        }
        _ => false,
    }
}

/// A press on the toolbar or the path bar. `None` = not ours.
pub(super) fn press(m: &mut Model, sx: usize, sy: usize) -> Option<Act> {
    let g = m.geom;
    if sy >= g.bar_h() {
        // A press anywhere else takes the keyboard away from the field (its hits stay).
        TB.lock().search.focused = false;
        return None;
    }
    let l = layout(&g);
    if l.back.contains(sx, sy) {
        go_back(m);
    } else if l.fwd.contains(sx, sy) {
        go_forward(m);
    } else if l.list.contains(sx, sy) {
        set_view(View::List);
    } else if l.icons.contains(sx, sy) {
        set_view(View::Icons);
    } else if l.columns.contains(sx, sy) {
        set_view(View::Columns);
    } else if l.search.contains(sx, sy) {
        TB.lock().search.focused = true;
    } else if l.path.contains(sx, sy) && !TB.lock().search.active {
        let hit = segments(&m.cwd, PAD(), g.cell_w()).into_iter().find(|s| sx >= s.0 && sx < s.1);
        if let Some((_, _, _, p)) = hit {
            if p != m.cwd {
                m.navigate(&p);
                m.focus = Pane::List;
                serial_println!("[quarry3] pathbar -> {}", p);
            }
        }
    }
    m.settle();
    Some(Act::None)
}

// ── Paint ───────────────────────────────────────────────────────────────────────────────────────

/// QUARRYHOVER (B647): the face a control draws in state `st` — GLASSKIT's own nudge (`ControlState::face`: the
/// face toward the ink by `DIMS.hover_tint` / `press_tint`), spelled here because the kit keeps that method private.
fn face_of(c: u32, st: crate::video::draw::ControlState) -> u32 {
    use crate::video::draw::{blend, DIMS};
    if st.pressed { blend(c, theme::content_text(), DIMS.press_tint) } else if st.hover { blend(c, theme::content_text(), DIMS.hover_tint) } else { c }
}

/// The kit state of toolbar control `k` (`Hover::Tool`'s index) under the model's hover.
fn state(m: &Model, k: u8) -> crate::video::draw::ControlState {
    if m.hover == super::Hover::Tool(k) { crate::video::draw::ControlState::HOVER } else { crate::video::draw::ControlState::NORMAL }
}

fn button(px: &mut [u32], g: &Geom, r: Rect, label: &[u8], on: bool, live: bool, st: crate::video::draw::ControlState) {
    fill(px, g, r.x, r.y, r.w, r.h, face_of(if on { theme::accent() } else { theme::surface_raised() }, st)); // QUARRYHOVER (B647): the hover face
    super::keyline(px, g, r, theme::line_subtle());
    let ink = if on {
        theme::surface_window()
    } else if live {
        theme::text_primary()
    } else {
        theme::text_secondary()
    };
    let tw = label.len() * g.cell_w();
    let x = r.x + r.w.saturating_sub(tw) / 2;
    text(px, g, x, r.y + (r.h.saturating_sub(g.cell_h())) / 2, label, r.x + r.w, ink);
}

/// Paint the toolbar row and the path bar over the bar region (after live.rs drew it plain).
pub(super) fn paint(m: &Model, px: &mut [u32]) {
    let g = &m.geom;
    let l = layout(g);
    let t = TB.lock();
    fill(px, g, 0, 0, g.w, g.bar_h(), theme::surface_window());
    fill(px, g, 0, l.path.y.saturating_sub(1), g.w, 1, theme::line_subtle());
    fill(px, g, 0, g.bar_h() - 1, g.w, 1, theme::line_subtle());
    button(px, g, l.back, b"<", false, t.hist.can_back(), state(m, 0));
    button(px, g, l.fwd, b">", false, t.hist.can_forward(), state(m, 1));
    button(px, g, l.list, b"List", t.view == View::List, true, state(m, 2));
    button(px, g, l.icons, b"Icons", t.view == View::Icons, true, state(m, 3));
    button(px, g, l.columns, b"Columns", t.view == View::Columns, true, state(m, 4));
    // The search field.
    let s = l.search;
    fill(px, g, s.x, s.y, s.w, s.h, face_of(theme::surface_content(), state(m, 5))); // QUARRYHOVER (B647): the field's hover face
    super::keyline(px, g, s, if t.search.focused { theme::accent() } else { theme::line_subtle() });
    let ty = s.y + s.h.saturating_sub(g.cell_h()) / 2;
    if t.search.q.is_empty() && !t.search.focused {
        text(px, g, s.x + PAD(), ty, b"Search", s.x + s.w - PAD(), theme::text_secondary());
    } else {
        let mut q: Vec<u8> = Vec::from(t.search.q.as_bytes());
        if t.search.focused {
            q.push(b'_');
        }
        // Keep the tail in view when the query is longer than the field.
        let fit = (s.w.saturating_sub(2 * PAD()) / g.cell_w().max(1)).max(1);
        let from = q.len().saturating_sub(fit);
        text(px, g, s.x + PAD(), ty, &q[from..], s.x + s.w - PAD(), theme::text_primary());
    }
    // The path bar.
    let py = l.path.y + l.path.h.saturating_sub(g.cell_h()) / 2;
    if t.search.active {
        let line = alloc::format!("Search \"{}\": {} found ({})", t.search.q, t.search.hits, t.search.src);
        text(px, g, PAD(), py, line.as_bytes(), g.w - PAD(), theme::text_primary());
        return;
    }
    let segs = segments(&m.cwd, PAD(), g.cell_w());
    let mut end = PAD();
    for (i, (x0, x1, label, _)) in segs.iter().enumerate() {
        if *x1 > g.w - PAD() {
            break;
        }
        if i > 0 {
            text(px, g, x0 - 3 * g.cell_w(), py, b" > ", *x0, theme::text_secondary());
        }
        let last = i + 1 == segs.len();
        text(px, g, *x0, py, label.as_bytes(), *x1 + g.cell_w(), if last { theme::text_primary() } else { theme::accent() });
        end = *x1;
    }
    let mut tail: Vec<u8> = Vec::new();
    if m.list_truncated {
        tail.extend_from_slice(b"  (list truncated)");
    }
    if let Some(st) = &m.status {
        tail.extend_from_slice(b"  -  ");
        tail.extend_from_slice(st.as_bytes());
    }
    if !tail.is_empty() {
        text(px, g, end, py, &tail, g.w - PAD(), theme::text_primary());
    }
}

/// FOLDERVIEW (B424): the folder just entered carries `mode` — show it, without latching a change.
pub(super) fn apply_mode(mode: &str) {
    TB.lock().view = view_of(mode); // COLUMNSVIEW (B436): list / icons / columns
}

/// FOLDERVIEW (B424): a search's results are not a folder — no view is resolved or saved for them.
pub(super) fn search_active() -> bool {
    TB.lock().search.active
}

/// COLUMNSVIEW (B436): the view's name in FOLDERVIEW's `una:view.mode` and on the wire (`list` / `icons` / `columns`).
pub(super) fn mode_name(v: View) -> &'static str {
    match v {
        View::List => "list",
        View::Icons => "icons",
        View::Columns => "columns",
    }
}

/// COLUMNSVIEW (B436): the view a stored mode names; anything else is the list.
pub(super) fn view_of(mode: &str) -> View {
    match mode {
        "icons" => View::Icons,
        "columns" => View::Columns,
        _ => View::List,
    }
}

/// `tests heldhome`: Quarry's walk from `root` as `who`; the paths it shows.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn heldwit_walk(root: &str, q: &str, who: &str) -> Vec<String> {
    search_walk(root, q, 64, who).0.into_iter().map(|h| h.0).collect()
}
