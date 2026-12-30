// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Matrix — kernel-by-ruling R50
//!
//! COLUMNSVIEW (rmbp-ledger B436, MACPARITY row 27) — Quarry's COLUMNS view (Miller columns), the Mac's third
//! view. Quarry is the Finder by ruling (R50). NOT `columns.rs`: that is the LIST view's attribute columns
//! (QUARRY2 B336 / ATTRCOLUMNS B402); this module is the view in which each pane is a directory.
//!
//! ONE MODEL (R79: no second store). The columns are a view of Quarry's model, not a copy of it:
//!
//! * the FOCUS pane is the list — `Model::cwd`, `list`, `list_sel` — so Quick Look (Space), the path bar,
//!   Back / Forward, Enter and the double press (`activate_row`) and FOLDERVIEW's per-folder mode work unchanged;
//! * the panes to its LEFT are its ancestors from `/`, each selecting the child on the path (read through
//!   `collect`, the shell's `ls` seam, behind a small listing cache that the volume generation clears);
//! * the pane to its RIGHT is the selection: a folder's listing, or for a file Quick Look's card
//!   (`quicklook::render_into` — the viewer the type opens with; no second renderer). The decode is I/O, so the
//!   painter only LATCHES the request and draws the icon; the card renders on Quarry's service pass.
//!
//! Panes are narrow lists; the preview takes the rest of the width. When they overflow, the view scrolls by whole
//! panes so the newest stays on the glass, and a strip along the bottom shows the offset. Left / Right move
//! between panes (to the parent selecting the folder left, into the selected folder), Up / Down within; a press
//! on an ancestor's or the next pane's row goes there and selects it; a double press on the focus pane opens.
//!
//! Wire: `[quarry] view=columns panes=<n> path=<p>` whenever the panes change; `tests columnsview`.

use alloc::string::String;
use alloc::vec::Vec;

use super::{fill, text, theme, Act, Geom, Model, NodeKind, Pane, Rect, MODEL, PAD};

/// What a pane shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    /// An ancestor of the focus pane; its selection is the child on the path.
    Up,
    /// The list (`Model::cwd`).
    Focus,
    /// The selected folder's listing.
    Next,
    /// The selected file's Quick Look card.
    Preview,
}

/// One pane: the directory it lists (or the file it previews), its rows `(name, is_dir)` and its selection.
pub(super) struct Col {
    pub kind: Kind,
    pub path: String,
    pub rows: Vec<(String, bool)>,
    pub sel: Option<usize>,
}

/// Listings held for the ancestor and next panes (FIFO), keyed by path, cleared on a new volume generation.
const LCACHE_MAX: usize = 12;
static LCACHE: crate::sync::Mutex<(u64, Vec<(String, Vec<(String, bool)>)>)> = crate::sync::Mutex::new((0, Vec::new()));

/// The rendered preview card, and the request the painter latched for the service pass.
struct Prev {
    path: String,
    w: usize,
    h: usize,
    surf: Vec<u32>,
}
static PREV: crate::sync::Mutex<Option<Prev>> = crate::sync::Mutex::new(None);
static WANT: crate::sync::Mutex<Option<(String, usize, usize)>> = crate::sync::Mutex::new(None);
/// `poster::landed` when a card was last drawn.
static POSTERS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// `quicklook::dropped` when a card was last drawn.
static DROPPED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// The last `(panes, path)` the glass witness printed.
static SAID: crate::sync::Mutex<(usize, String)> = crate::sync::Mutex::new((0, String::new()));

/// QUARRYIO (B660): listings the painter missed in [`LCACHE`], read on the next service pass.
static WANT_LS: crate::sync::Mutex<Vec<String>> = crate::sync::Mutex::new(Vec::new());
pub(super) fn session_end() {
    *WANT.lock() = None;
    WANT_LS.lock().clear();
}

/// A directory's rows, sorted and de-duplicated as the list pane sorts them by default. QUARRYIO (B660): inside
/// Quarry's paint it answers from the cache only — a miss paints the pane empty and is read on the service pass.
fn listing(path: &str) -> Vec<(String, bool)> {
    let vgen = super::volume_gen();
    {
        let mut c = LCACHE.lock();
        if c.0 != vgen {
            c.0 = vgen;
            c.1.clear();
        }
        if let Some((_, r)) = c.1.iter().find(|(p, _)| p == path) {
            return r.clone();
        }
    }
    if super::columns::painting() {
        let mut w = WANT_LS.lock();
        if !w.iter().any(|p| p == path) {
            w.push(String::from(path));
        }
        return Vec::new();
    }
    let rows: Vec<(String, bool)> = match super::collect(path) {
        Ok((true, mut rows)) => {
            rows.truncate(super::MAX_LIST);
            super::list_sort(&mut rows);
            super::dedupe_by_name(&mut rows);
            rows.into_iter().map(|e| { let d = matches!(e.kind, NodeKind::Dir); (e.name, d) }).collect()
        }
        _ => Vec::new(),
    };
    let mut c = LCACHE.lock();
    if c.1.len() >= LCACHE_MAX {
        c.1.remove(0);
    }
    c.1.push((String::from(path), rows.clone()));
    rows
}

/// The directories from `/` down to `cwd`, inclusive.
pub(super) fn chain(cwd: &str) -> Vec<String> {
    let mut out: Vec<String> = alloc::vec![String::from("/")];
    let mut acc = String::new();
    for part in cwd.split('/').filter(|s| !s.is_empty()) {
        acc.push('/');
        acc.push_str(part);
        out.push(acc.clone());
    }
    out
}

/// The panes for the model, left to right.
pub(super) fn plan(m: &Model) -> Vec<Col> {
    let ch = chain(&m.cwd);
    let mut cols: Vec<Col> = Vec::new();
    for k in 0..ch.len().saturating_sub(1) {
        let rows = listing(&ch[k]);
        let want = super::leaf(&ch[k + 1]);
        let sel = rows.iter().position(|(n, _)| *n == want);
        cols.push(Col { kind: Kind::Up, path: ch[k].clone(), rows, sel });
    }
    let rows: Vec<(String, bool)> = m.list.iter().map(|e| (e.name.clone(), matches!(e.kind, NodeKind::Dir))).collect();
    let sel = (!rows.is_empty()).then(|| m.list_sel.min(rows.len() - 1));
    let next = sel.map(|i| (super::join(&m.cwd, &rows[i].0), rows[i].1));
    cols.push(Col { kind: Kind::Focus, path: m.cwd.clone(), rows, sel });
    match next {
        Some((p, true)) => {
            let rows = listing(&p);
            cols.push(Col { kind: Kind::Next, path: p, rows, sel: None });
        }
        Some((p, false)) => cols.push(Col { kind: Kind::Preview, path: p, rows: Vec::new(), sel: None }),
        None => {}
    }
    cols
}

/// A list pane's width, physical px.
pub(super) fn col_w(g: &Geom) -> usize {
    (20 * g.cell_w()).max(crate::ui::px(160))
}

fn strip_h() -> usize {
    crate::ui::px(6)
}

/// Where the panes sit inside the list pane's interior `li`: a rect per pane (`None` = scrolled off), the first
/// pane shown, and the whole row's width and the offset scrolled past (for the strip).
pub(super) struct Lay {
    pub rects: Vec<Option<Rect>>,
    pub first: usize,
    pub total: usize,
    pub off: usize,
}

pub(super) fn lay(g: &Geom, li: Rect, cols: &[Col]) -> Lay {
    let cw = col_w(g).min(li.w);
    let ws: Vec<usize> = cols.iter().map(|c| if c.kind == Kind::Preview { (li.w / 2).max(cw) } else { cw }).collect();
    let n = ws.len();
    // The newest panes stay on the glass: the first shown is the smallest whose tail fits.
    let (mut first, mut sum) = (n, 0usize);
    while first > 0 && sum + ws[first - 1] <= li.w {
        first -= 1;
        sum += ws[first];
    }
    // The focus pane always shows (a too-wide preview is cut at the right edge instead).
    if let Some(f) = cols.iter().position(|c| c.kind == Kind::Focus) {
        first = first.min(f);
    }
    let total: usize = ws.iter().sum();
    let off: usize = ws[..first].iter().sum();
    let h = li.h.saturating_sub(if first > 0 { strip_h() } else { 0 });
    let mut rects: Vec<Option<Rect>> = alloc::vec![None; n];
    let mut x = li.x;
    for i in first..n {
        let room = (li.x + li.w).saturating_sub(x);
        // The preview, last, takes the rest of the width.
        let w = if cols[i].kind == Kind::Preview { room } else { ws[i].min(room) };
        if w < 2 {
            break;
        }
        rects[i] = Some(Rect { x, y: li.y, w, h });
        x += w;
    }
    Lay { rects, first, total, off }
}

/// The first row a `vis`-row pane shows: the selection kept on the glass.
fn top(sel: Option<usize>, len: usize, vis: usize) -> usize {
    match sel {
        Some(s) if s >= vis => (s + 1 - vis).min(len.saturating_sub(vis)),
        _ => 0,
    }
}

/// Paint the panes over the list pane's interior `li` (after the list painted, when the view is Columns).
/// Returns the panes on the glass.
pub(super) fn paint(m: &Model, px: &mut [u32], li: Rect) -> usize {
    let g = &m.geom;
    fill(px, g, li.x, li.y, li.w, li.h, theme::surface_content());
    let cols = plan(m);
    tops_prune(&cols); // MILLERWHEEL (B798): the full paint keeps the column offsets to the folders it shows
    let l = lay(g, li, &cols);
    let live = m.focus == Pane::List;
    let mut shown = 0usize;
    for (i, c) in cols.iter().enumerate() {
        let Some(r) = l.rects[i] else { continue };
        shown += 1;
        if r.x + r.w < li.x + li.w {
            fill(px, g, r.x + r.w - 1, r.y, 1, r.h, theme::line_subtle());
        }
        if c.kind == Kind::Preview {
            paint_preview(g, px, r, &c.path);
            continue;
        }
        if c.kind == Kind::Focus {
            if let Some(e) = &m.err {
                text(px, g, r.x + PAD(), r.y + PAD(), e.as_bytes(), r.x + r.w - 1, theme::text_primary());
                continue;
            }
        }
        let vis = pane_vis(m, c, r);
        let _ = rows_paint(m, px, c, r, 0, vis, live); // SCROLLPANES (B777): the one row painter (full paint and strip)
    }
    if l.first > 0 && l.total > 0 {
        let y = li.y + li.h.saturating_sub(strip_h());
        fill(px, g, li.x, y, li.w, strip_h(), theme::surface_sunken());
        let tw = (li.w * li.w / l.total).max(strip_h());
        fill(px, g, li.x + li.w * l.off / l.total, y, tw.min(li.w), strip_h(), theme::line_strong());
    }
    let deepest = cols.last().map(|c| c.path.clone()).unwrap_or_default();
    let mut s = SAID.lock();
    if s.0 != cols.len() || s.1 != deepest {
        serial_println!("[quarry] view=columns panes={} path={} shown={} first={}", cols.len(), deepest, shown, l.first);
        *s = (cols.len(), deepest);
    }
    shown
}

/// The preview pane: the rendered card when it is in hand, else the icon and the name (and a latched request).
fn paint_preview(g: &Geom, px: &mut [u32], r: Rect, path: &str) {
    let (w, h) = (r.w - 1, r.h);
    {
        let pv = PREV.lock();
        if let Some(p) = pv.as_ref().filter(|p| p.path == path && p.w == w && p.h == h) {
            for row in 0..h.min(g.h.saturating_sub(r.y)) {
                let n = w.min(g.w.saturating_sub(r.x));
                let d = (r.y + row) * g.w + r.x;
                px[d..d + n].copy_from_slice(&p.surf[row * w..row * w + n]);
            }
            return;
        }
    }
    let s = crate::ui::px(64).min(h / 2).min(w / 2);
    super::iconview::draw_icon(px, g.w, g.h, r.x + (w - s) / 2, r.y + 4 * PAD(), s, path, false, g.face);
    let leaf = path.rsplit('/').next().unwrap_or(path).as_bytes();
    let tw = leaf.len() * g.cell_w();
    text(px, g, r.x + w.saturating_sub(tw) / 2, r.y + 6 * PAD() + s, leaf, r.x + w, theme::text_primary());
    *WANT.lock() = Some((String::from(path), w, h));
}

/// Is `path` on the card, or about to be?
#[cfg(feature = "facet")]
pub(super) fn wants(path: &str) -> bool {
    super::toolbar::view() == super::toolbar::View::Columns && (PREV.lock().as_ref().is_some_and(|p| p.path == path) || WANT.lock().as_ref().is_some_and(|w| w.0 == path))
}

/// Quarry's service pass: render the latched preview card (Quick Look's renderer; I/O, never in the router), then
/// repaint so the card shows.
pub(super) fn service() {
    let missed: Vec<String> = WANT_LS.try_lock().map(|mut g| core::mem::take(&mut *g)).unwrap_or_default();
    if !missed.is_empty() {
        for p in missed.iter() {
            let _ = listing(p); // QUARRYIO (B660): the painter's misses, read here and cached
        }
        super::repaint();
    }
    // STRIACUT (SR10301): a film's poster landed since the card was drawn: draw it again
    let n = super::quicklook::landed(); // a poster or a picture
    if POSTERS.swap(n, core::sync::atomic::Ordering::AcqRel) != n {
        if let Some(p) = PREV.lock().as_ref() {
            WANT.lock().get_or_insert((p.path.clone(), p.w, p.h));
        }
    }
    // P42: the card's picture may be one that was stopped, when another view was up: it is drawn, and asked for, again. Only while
    // the card is seen, or what it asks for would be stopped again.
    if super::is_open() && super::toolbar::view() == super::toolbar::View::Columns {
        let d = super::quicklook::dropped();
        if DROPPED.swap(d, core::sync::atomic::Ordering::AcqRel) != d {
            if let Some(p) = PREV.lock().as_ref() {
                WANT.lock().get_or_insert((p.path.clone(), p.w, p.h));
            }
        }
    }
    let Some((path, w, h)) = WANT.try_lock().and_then(|mut g| g.take()) else { return };
    if w * h == 0 {
        return;
    }
    let mut surf: Vec<u32> = Vec::new();
    if surf.try_reserve_exact(w * h).is_err() {
        serial_println!("[quarry] columns preview DECLINE reason=oom bytes={}", w * h * 4);
        return;
    }
    surf.resize(w * h, theme::surface_content());
    super::quicklook::render_into(&path, &mut surf, w, h, true);
    *PREV.lock() = Some(Prev { path, w, h, surf });
    super::repaint();
}

/// Select `name` in the list (the folder a step left came out of, the row a press chose).
fn select_name(m: &mut Model, name: &str) {
    m.list_sel = m.list.iter().position(|e| e.name == name).unwrap_or(0);
}

/// A press in the list pane while the view is Columns. `None` = not ours.
pub(super) fn press(m: &mut Model, sx: usize, sy: usize) -> Option<Act> {
    let li = m.geom.list_pane().inner();
    if !li.contains(sx, sy) {
        return None;
    }
    m.focus = Pane::List;
    let cols = plan(m);
    let l = lay(&m.geom, li, &cols);
    let Some(i) = (0..cols.len()).find(|&i| l.rects[i].map(|r| r.contains(sx, sy)).unwrap_or(false)) else {
        m.click_ms = 0;
        return Some(Act::None);
    };
    let (r, c) = (l.rects[i].unwrap_or(li), &cols[i]);
    if c.kind == Kind::Preview {
        return Some(Act::None);
    }
    let rh = m.geom.row_h();
    let j = pane_top(m, c, pane_vis(m, c, r)) + (sy - r.y) / rh; // SCROLLPANES (B777): the focus pane's top is the model's
    let Some((name, _)) = c.rows.get(j) else {
        m.click_ms = 0;
        return Some(Act::None);
    };
    let now = crate::arch::ms();
    if c.kind == Kind::Focus {
        let dbl = super::is_double(m.click_ms, now, m.click_row, j, m.click_pane == Pane::List);
        m.list_sel = j;
        m.click_row = j;
        m.click_pane = Pane::List;
        m.click_ms = if dbl { 0 } else { now };
        if dbl {
            return Some(m.activate_row(j));
        }
    } else {
        // An ancestor's row, or the next pane's: go to that pane's folder and select the row.
        let (p, name) = (c.path.clone(), name.clone());
        m.navigate(&p);
        select_name(m, &name);
        super::livedir::nav_select(&p, &name); // NAVTRAVEL (B841): a deferred navigate selects the row on arrival
        m.click_row = m.list_sel;
        m.click_pane = Pane::List;
        m.click_ms = now;
    }
    m.settle();
    Some(Act::None)
}

/// One arrow on the model: Up / Down within the focus pane, Left to the parent (the folder left selected), Right
/// into the selected folder. `true` = consumed.
pub(super) fn step(m: &mut Model, c: u8) -> bool {
    if !matches!(c, una_abi::KEY_RIGHT..=una_abi::KEY_UP) || m.focus != Pane::List {
        return false;
    }
    match c {
        una_abi::KEY_UP => m.list_sel = m.list_sel.saturating_sub(1),
        una_abi::KEY_DOWN => {
            if m.list_sel + 1 < m.list.len() {
                m.list_sel += 1;
            }
        }
        una_abi::KEY_LEFT => {
            if m.cwd != "/" {
                let (up, child) = (super::parent(&m.cwd), super::leaf(&m.cwd));
                m.navigate(&up);
                select_at(m, &up, &child); // RELISTREAD (B853): now, or on a deferred navigate's arrival
            }
        }
        _ => {
            let into = m.list.get(m.list_sel).filter(|e| matches!(e.kind, NodeKind::Dir)).map(|e| super::join(&m.cwd, &e.name));
            if let Some(p) = into.filter(|p| p.len() <= super::PATH_MAX) {
                m.navigate(&p);
            }
        }
    }
    m.settle();
    true
}

/// The arrows while the view is Columns and the list has the keyboard. `true` = consumed. RELISTREAD (B853)
/// KEYTRAVEL: the Columns door is raised after the MODEL take (never in the lockless `q3_key`), so a cold Left / Right
/// reads off the lock; `step` itself raises nothing (the `columnsview` fixture drives it synchronously).
pub(super) fn key(c: u8) -> bool {
    let mut g = MODEL.lock();
    let Some(m) = g.as_mut() else { return false };
    let _door = super::livedir::Door::travel(super::livedir::Travel::Columns);
    step(m, c)
}

/// RELISTREAD (B853): select `name` in `path` — now when the window shows `path`, else on the deferred navigation's
/// arrival (`livedir::nav_select`).
fn select_at(m: &mut Model, path: &str, name: &str) {
    if m.cwd == path {
        select_name(m, name);
    } else {
        super::livedir::nav_select(path, name);
    }
}

/// RELISTREAD (B853): the last `right_select` deferred its navigation (the folder is still being read).
static RIGHT_DEFER: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// RELISTREAD (B853): `ops::right_press` opens no file menu when this is set — the row arrives selected, and the next
/// right press opens the menu on it (opening it now would act on a row of the OLD folder: RIGHTMENU owed).
pub(super) fn right_deferred() -> bool {
    RIGHT_DEFER.load(core::sync::atomic::Ordering::Acquire)
}

/// `tests columnsview` registration (from `quarry3_tests`, no tests.rs line).
pub(super) fn register() {
    crate::tests::register("columnsview", selftest);
}

/// M3 — `tests columnsview`, an off-glass model on the test-f directory with its first file selected:
///
/// `:: COLUMNSVIEW: panes=<n> depth=<n> preview=<ok> keys=<ok> -> PASS :: …`
///
/// * panes — one per ancestor (each selecting the child on the path), the focus pane, and the preview: depth + 2;
/// * preview — the file's card renders through Quick Look's renderer into the preview pane's size, with ink;
/// * keys — Down, Up, Left (the parent, the folder selected), Right (back in);
/// * hit — a press on the root pane's selected row goes to `/` with that folder selected.
pub fn selftest() {
    let ok = |b: bool| if b { "ok" } else { "FAIL" };
    let mt = crate::shell::vfs_mount_table();
    let Some(dir) = crate::fs::volumes::TESTF_DIRS.iter().copied().find(|d| mt.stat(d).is_ok()) else {
        serial_println!(":: COLUMNSVIEW: panes=0 depth=0 preview=skip keys=skip -> SKIP :: reason=no-test-f ::");
        return;
    };
    let Some(g) = super::geometry(crate::ui::px(1920), crate::ui::px(1200)) else {
        serial_println!(":: COLUMNSVIEW: panes=0 depth=0 preview=FAIL keys=FAIL -> FAIL :: reason=no-geometry ::");
        return;
    };
    let mut m = Model::new(g);
    m.navigate(dir);
    m.focus = Pane::List;
    if let Some(i) = m.list.iter().position(|e| !matches!(e.kind, NodeKind::Dir)) {
        m.list_sel = i;
    }
    let depth = chain(&m.cwd).len() - 1;
    let cols = plan(&m);
    let panes = cols.len();
    let shape_ok = panes == depth + 2 && cols.last().map(|c| c.kind == Kind::Preview).unwrap_or(false) && cols[..depth].iter().all(|c| c.sel.is_some());
    let li = g.list_pane().inner();
    let mut px: Vec<u32> = alloc::vec![0; g.w * g.h];
    let shown = paint(&m, &mut px, li);
    // The preview card, as the service pass renders it.
    let l = lay(&g, li, &cols);
    let (via, ink) = match l.rects[panes - 1] {
        Some(r) if cols[panes - 1].kind == Kind::Preview => {
            let (w, h) = (r.w - 1, r.h);
            let mut s: Vec<u32> = alloc::vec![0; w * h];
            let (via, _) = super::quicklook::render_into(&cols[panes - 1].path, &mut s, w, h, false);
            (via, s.iter().filter(|&&p| p != theme::surface_content()).count())
        }
        _ => ("none", 0),
    };
    let preview_ok = ink > 0;
    // The keys.
    let (sel0, len) = (m.list_sel, m.list.len());
    step(&mut m, una_abi::KEY_DOWN);
    let down_ok = m.list_sel == if sel0 + 1 < len { sel0 + 1 } else { sel0 };
    step(&mut m, una_abi::KEY_UP);
    let up_ok = m.list_sel == sel0;
    step(&mut m, una_abi::KEY_LEFT);
    let left_ok = m.cwd == super::parent(dir) && m.list.get(m.list_sel).map(|e| e.name == super::leaf(dir)).unwrap_or(false);
    step(&mut m, una_abi::KEY_RIGHT);
    let right_ok = m.cwd == dir;
    let keys_ok = down_ok && up_ok && left_ok && right_ok;
    // A press on the root pane's selected row.
    let cols = plan(&m);
    let l = lay(&g, li, &cols);
    let hit = match (l.rects[0], cols[0].sel, cols.len() > 1) {
        (Some(r), Some(s), true) if s < (r.h / g.row_h()).max(1) => {
            let want = cols[1].path.clone();
            let _ = press(&mut m, r.x + r.w / 2, r.y + s * g.row_h() + g.row_h() / 2);
            ok(m.cwd == "/" && m.list.get(m.list_sel).map(|e| e.name == super::leaf(&want)).unwrap_or(false))
        }
        _ => "skip",
    };
    let pass = shape_ok && preview_ok && keys_ok && hit != "FAIL";
    serial_println!(
        ":: COLUMNSVIEW: panes={} depth={} preview={} keys={} -> {} :: path={} shape={} shown={} via={} ink={} down={} up={} left={} right={} hit={} ::",
        panes,
        depth,
        ok(preview_ok),
        ok(keys_ok),
        if pass { "PASS" } else { "FAIL" },
        dir,
        ok(shape_ok),
        shown,
        via,
        ink,
        ok(down_ok),
        ok(up_ok),
        ok(left_ok),
        ok(right_ok),
        hit
    );
}

/// SMALLFIX4 (COLUMNSVIEW owed): which pane and row of the Columns view is under `(sx, sy)` —
/// `Some((pane index, row))`, row `None` over a pane's empty tail or the preview. `None` = outside the panes.
fn pane_row_at(m: &Model, cols: &[Col], sx: usize, sy: usize) -> Option<(usize, Option<usize>)> {
    let li = m.geom.list_pane().inner();
    if !li.contains(sx, sy) {
        return None;
    }
    let l = lay(&m.geom, li, cols);
    let i = (0..cols.len()).find(|&i| l.rects[i].map(|r| r.contains(sx, sy)).unwrap_or(false))?;
    let (r, c) = (l.rects[i].unwrap_or(li), &cols[i]);
    if c.kind == Kind::Preview {
        return Some((i, None));
    }
    let rh = m.geom.row_h();
    let j = pane_top(m, c, pane_vis(m, c, r)) + (sy - r.y) / rh; // SCROLLPANES (B777)
    Some((i, (j < c.rows.len()).then_some(j)))
}

/// SMALLFIX4 (COLUMNSVIEW owed): a RIGHT press in the Columns view targets the PANE under the pointer, not
/// the list geometry: a focus-pane row is selected, an ancestor's or the next pane's row is navigated to and
/// selected (as a primary press does, without the double-click grammar), and the file menu then acts on it.
/// `true` = the press was over the panes. Witness: `[quarry] columns right-press pane=<i> kind=<k> row=<r|->`.
pub(super) fn right_select(m: &mut Model, sx: usize, sy: usize) -> bool {
    let cols = plan(m);
    let Some((i, row)) = pane_row_at(m, &cols, sx, sy) else { return false };
    let c = &cols[i];
    let kind = match c.kind { Kind::Up => "up", Kind::Focus => "focus", Kind::Next => "next", Kind::Preview => "preview" };
    RIGHT_DEFER.store(false, core::sync::atomic::Ordering::Release);
    if let Some(j) = row {
        if c.kind == Kind::Focus {
            m.list_sel = j;
        } else {
            let (p, name) = (c.path.clone(), c.rows[j].0.clone());
            {
                let _door = super::livedir::Door::travel(super::livedir::Travel::Columns); // RELISTREAD (B853): under ops' MODEL hold
                m.navigate(&p);
            }
            select_at(m, &p, &name);
            RIGHT_DEFER.store(m.cwd != p, core::sync::atomic::Ordering::Release);
        }
        m.focus = Pane::List;
        m.settle();
    }
    serial_println!("[quarry] columns right-press pane={} kind={} row={}", i, kind, row.map(|j| alloc::format!("{}", j)).unwrap_or_else(|| String::from("-")));
    true
}

// ── SCROLLPANES (rmbp-ledger B777) — the focus pane on wm's one scroll model — TAIL-APPENDED ───────────────────────
// The focus pane's rows scroll: its first row is the list's offset (`Model::list_scroll`, the selection kept in view
// by `settle`), its viewport the pane's rows left of a `SBW()` gutter that stops one pixel short of the pane's
// divider, its line the row pitch. Ancestors and the next pane keep their selection-centred `top`.

/// Rows a pane shows. The focus pane shows at most the list's own count (`list_visible`), so the list's `settle` is
/// the focus pane's follow and the two can never disagree about the first row.
fn pane_vis(m: &Model, c: &Col, r: Rect) -> usize {
    let n = (r.h / m.geom.row_h().max(1)).max(1);
    if c.kind == Kind::Focus { n.min(m.list_visible()).max(1) } else { n }
}

/// A pane's first row: the focus pane's is the model's offset; another column's is the row its wheel left it at
/// (MILLERWHEEL B798: [`TOPS`], while its folder and selection are the ones it was taken at), else its selection kept
/// on the glass.
fn pane_top(m: &Model, c: &Col, vis: usize) -> usize {
    if c.kind == Kind::Focus {
        return super::scroll_follow(m.list_scroll, m.list_sel, c.rows.len(), vis);
    }
    let held = TOPS.lock().iter().find(|(p, s, _)| *p == c.path && *s == c.sel).map(|e| e.2);
    match held {
        Some(t) => t.min(c.rows.len().saturating_sub(vis)),
        None => top(c.sel, c.rows.len(), vis),
    }
}

/// The focus pane's rect and whether its rows overflow (a gutter is reserved).
fn focus_rect(m: &Model, cols: &[Col]) -> Option<(usize, Rect, bool)> {
    let li = m.geom.list_pane().inner();
    let l = lay(&m.geom, li, cols);
    let f = cols.iter().position(|c| c.kind == Kind::Focus)?;
    let r = l.rects[f]?;
    Some((f, r, overflows(m, &cols[f], r)))
}

/// Pane rows `[r0, r1)` (view-relative) of `c` in `r` from the pane's own first row ([`rows_paint_at`]).
fn rows_paint(m: &Model, px: &mut [u32], c: &Col, r: Rect, r0: usize, r1: usize, live: bool) -> usize {
    let top = pane_top(m, c, pane_vis(m, c, r));
    rows_paint_at(m, px, ColPane { col: c, rect: r, top }, r0, r1, live)
}

/// COLUMNSHOVER (rmbp-ledger B806): one Columns column AS A PANE (MILLERWHEEL B798's word) — the column, the rect it
/// is laid in on the glass and the row at its top: what [`rows_paint_at`] paints.
#[derive(Clone, Copy)]
struct ColPane<'a> {
    col: &'a Col,
    rect: Rect,
    top: usize,
}

/// THE column row painter: pane rows `[r0, r1)` (view-relative) of `p.col` in `p.rect` with row `p.top` at the top,
/// exactly as the full paint draws them: the ground, the selection fill, the name and a folder's chevron, clipped at
/// the gutter when the column overflows (MILLERWHEEL B798: every list column, not the focus pane alone). Returns the
/// pixels painted.
fn rows_paint_at(m: &Model, px: &mut [u32], p: ColPane, r0: usize, r1: usize, live: bool) -> usize {
    let ColPane { col: c, rect: r, top: t } = p;
    let g = &m.geom;
    let rh = g.row_h();
    let vis = pane_vis(m, c, r);
    let (r0, r1) = (r0.min(vis), r1.min(vis));
    if r0 >= r1 || rh == 0 {
        return 0;
    }
    let gut = overflows(m, c, r);
    // The row's right edge (exclusive of the divider column; left of the gutter when there is one).
    let right = r.x + r.w - 1 - if gut { super::SBW() } else { 0 };
    let rw = right - r.x;
    fill(px, g, r.x, r.y + r0 * rh, rw, (r1 - r0) * rh, theme::surface_content());
    let chev = 2 * g.cell_w();
    for (j, (name, dir)) in c.rows.iter().enumerate().skip(t + r0).take(r1 - r0) {
        let y = r.y + (j - t) * rh;
        let sel = c.sel == Some(j);
        let hot = sel && live && c.kind == Kind::Focus;
        if sel {
            fill(px, g, r.x, y, rw, rh, if hot { theme::accent() } else { theme::line_strong() });
        }
        let ink = if hot { theme::surface_window() } else { theme::text_primary() };
        text(px, g, r.x + PAD(), y + g.ts, name.as_bytes(), (right + 1).saturating_sub(chev), ink);
        if *dir {
            text(px, g, (right + 1).saturating_sub(chev) + g.ts, y + g.ts, b">", right, ink);
        }
    }
    (r1 - r0) * rh * rw
}

/// The focus pane's scroll model `(view, gutter_w)`, or `None` when its rows fit (or there is no focus pane).
pub(super) fn focus_view(m: &Model) -> Option<(crate::video::wm::ScrollView, usize)> {
    if m.err.is_some() {
        return None;
    }
    let cols = plan(m);
    let (f, r, _) = focus_rect(m, &cols)?;
    view_for(m, &cols[f], r, pane_top(m, &cols[f], pane_vis(m, &cols[f], r)))
}

/// Focus pane rows `[r0, r1)` (view-relative) repainted through [`rows_paint`]. Returns the pixels painted.
pub(super) fn focus_rows_paint(m: &Model, px: &mut [u32], r0: usize, r1: usize) -> usize {
    let cols = plan(m);
    let Some((f, r, _)) = focus_rect(m, &cols) else { return 0 };
    rows_paint(m, px, &cols[f], r, r0, r1, m.focus == Pane::List)
}

// ── MILLERWHEEL (rmbp-ledger B798) — every Columns column on wm's one scroll model — TAIL-APPENDED ─────────────────
// SCROLLPANES put the focus pane on the model (PANE_CONTENT, the list's offset); the columns left of it (ancestors)
// and the next column join it here, one pane per ON-GLASS SLOT (`live::PANE_COL0 + slot`, `slot < live::COL_SLOTS`,
// re-registered or dropped by every full paint). A column's first row lives in [`TOPS`]; it steps by the one
// rect-scoped blit and the strip through THE column row painter ([`rows_paint_at`]); its selection (an ancestor's IS
// the path, the next column has none) never moves with a scroll. There is no column wheel arithmetic: wm steps the model.

/// A non-focus column's first row `(folder, the selection it was taken at, row)`. Leaf lock (MODEL -> SURF -> TOPS),
/// never held across a call; pruned to the plan's folders by every full paint ([`tops_prune`]).
static TOPS: crate::sync::Mutex<Vec<(String, Option<usize>, usize)>> = crate::sync::Mutex::new(Vec::new());

/// Keep [`TOPS`] to the folders `cols` shows.
fn tops_prune(cols: &[Col]) {
    TOPS.lock().retain(|(p, _, _)| cols.iter().any(|c| c.kind != Kind::Focus && c.path == *p));
}

/// Does column `c` in `r` scroll (its rows overflow and a gutter fits)? The preview never does.
fn overflows(m: &Model, c: &Col, r: Rect) -> bool {
    c.kind != Kind::Preview && c.rows.len() > pane_vis(m, c, r) && r.w > super::SBW() + 2
}

/// THE column model `(view, gutter_w)` with row `t` at the top: the rows left of a `SBW()` gutter that stops one pixel
/// short of the column's divider, line = the row pitch. `None` when the rows fit (no model).
fn view_for(m: &Model, c: &Col, r: Rect, t: usize) -> Option<(crate::video::wm::ScrollView, usize)> {
    if !overflows(m, c, r) {
        return None;
    }
    let rh = m.geom.row_h().max(1);
    let vis = pane_vis(m, c, r);
    let vp = (r.x, r.y, r.w - 1 - super::SBW(), vis * rh);
    Some((crate::video::wm::ScrollView { offset: t * rh, extent: c.rows.len() * rh, viewport: vp, line: rh }, super::SBW()))
}

/// The plan, its layout and the plan index of on-glass `slot` when that column is a scrolling non-focus list column.
fn slot_col(m: &Model, slot: usize) -> Option<(Vec<Col>, Rect, usize)> {
    let cols = plan(m);
    let l = lay(&m.geom, m.geom.list_pane().inner(), &cols);
    let i = l.first + slot;
    let r = (*l.rects.get(i)?)?;
    matches!(cols[i].kind, Kind::Up | Kind::Next).then_some((cols, r, i))
}

/// Every on-glass slot's model (the focus and the preview slots, and the slots past the glass, have none): the plan
/// and the layout read once. `panes_register` registers slot `s` as pane `PANE_COL0 + s`, or drops it.
pub(super) fn col_views(m: &Model) -> [Option<(crate::video::wm::ScrollView, usize)>; super::COL_SLOTS] {
    let mut out = [None; super::COL_SLOTS];
    let cols = plan(m);
    let l = lay(&m.geom, m.geom.list_pane().inner(), &cols);
    for (s, o) in out.iter_mut().enumerate() {
        let i = l.first + s;
        if let (Some(c), Some(Some(r))) = (cols.get(i), l.rects.get(i)) {
            if matches!(c.kind, Kind::Up | Kind::Next) {
                *o = view_for(m, c, *r, pane_top(m, c, pane_vis(m, c, *r)));
            }
        }
    }
    out
}

/// On-glass `slot`'s model, if that column scrolls.
pub(super) fn col_view(m: &Model, slot: usize) -> Option<(crate::video::wm::ScrollView, usize)> {
    let (cols, r, i) = slot_col(m, slot)?;
    view_for(m, &cols[i], r, pane_top(m, &cols[i], pane_vis(m, &cols[i], r)))
}

/// Store on-glass `slot`'s first row (the step's offset applied), keyed by its folder and selection.
pub(super) fn col_set_top(m: &Model, slot: usize, top: usize) {
    let Some((cols, _, i)) = slot_col(m, slot) else { return };
    let c = &cols[i];
    let mut t = TOPS.lock();
    t.retain(|(p, _, _)| *p != c.path);
    t.push((c.path.clone(), c.sel, top));
}

/// The scrolling column under surface `(sx, sy)` and its model: `(None, view)` = the focus pane (the list's offset),
/// `(Some(slot), view)` = another column. For the fixture-facing wheel (`live::wheel_scroll_view`), which steps it.
pub(super) fn view_at(m: &Model, sx: usize, sy: usize) -> Option<(Option<usize>, crate::video::wm::ScrollView)> {
    let cols = plan(m);
    let l = lay(&m.geom, m.geom.list_pane().inner(), &cols);
    let i = (l.first..cols.len()).find(|&i| l.rects[i].is_some_and(|r| r.contains(sx, sy)))?;
    if cols[i].kind == Kind::Focus {
        return focus_view(m).map(|(v, _)| (None, v));
    }
    col_view(m, i - l.first).map(|(v, _)| (Some(i - l.first), v))
}

/// The step body on column `c` in `r`, pure: row `st.off / line` at the top, the one rect-scoped blit, the strip rows
/// through [`rows_paint_at`]. No selection pull. Returns the pixels painted. The probe drives this same body.
pub(super) fn col_step_in(m: &Model, px: &mut [u32], c: &Col, r: Rect, st: &crate::video::wm::ScrollStep) -> usize {
    let rh = m.geom.row_h().max(1);
    if st.moved == 0 {
        return 0;
    }
    let _ = crate::video::wm::scroll_blit(px, m.geom.w, st);
    let (r0, r1) = super::strip_rows(st, rh);
    rows_paint_at(m, px, ColPane { col: c, rect: r, top: st.off / rh }, r0, r1, m.focus == Pane::List)
}

/// On-glass `slot`'s live step: its first row stored, then [`col_step_in`].
pub(super) fn col_step(m: &Model, px: &mut [u32], slot: usize, st: &crate::video::wm::ScrollStep) -> usize {
    col_set_top(m, slot, st.off / m.geom.row_h().max(1));
    let Some((cols, r, i)) = slot_col(m, slot) else { return 0 };
    col_step_in(m, px, &cols[i], r, st)
}

/// The probe's columns: `cols` laid in the list pane, `Some((rect, model))` per column, `None` for one that fits or is
/// not on the glass, the model's first row `top(sel)` (never [`TOPS`]).
pub(super) fn probe_views(m: &Model, cols: &[Col]) -> Vec<Option<(Rect, crate::video::wm::ScrollView)>> {
    let l = lay(&m.geom, m.geom.list_pane().inner(), cols);
    cols.iter()
        .enumerate()
        .map(|(i, c)| {
            let r = l.rects[i]?;
            view_for(m, c, r, top(c.sel, c.rows.len(), pane_vis(m, c, r))).map(|(v, _)| (r, v))
        })
        .collect()
}

/// [`rows_paint_at`] for the probe: column `c` in `r`, row `t` at the top, every visible row.
pub(super) fn probe_rows_paint(m: &Model, px: &mut [u32], c: &Col, r: Rect, t: usize) -> usize {
    rows_paint_at(m, px, ColPane { col: c, rect: r, top: t }, 0, usize::MAX, m.focus == Pane::List)
}
