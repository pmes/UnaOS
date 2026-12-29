// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Matrix — kernel-by-ruling R50
//!
//! DRAGDROP (rmbp-ledger B440, MACPARITY row 18) — Quarry as the drag session's first participant (`video::dnd`
//! owns the session). Quarry is the Finder by ruling (R50). A child module of `live` like `sidebar`/`ops`, so it
//! reads the model without widening it.
//!
//! * SOURCE — a press on a list row or an icon that selected it (not a double press) arms a drag of that item
//!   ([`arm_after_press`]); the session starts only past its threshold, so a click stays a click.
//! * `drop_ok` ([`drop_ok`]) — over Quarry's window: a FOLDER row / icon / tree row is a folder target; the list's
//!   empty area is the shown folder; the sidebar's Favorites section takes a FOLDER (adds a favorite); a Locations
//!   row takes anything (copies onto that volume). Never the item itself, its own folder, or into itself.
//! * `drop` ([`drop`]) — within a volume a MOVE (`ops::op_rename`), across volumes a COPY (`ops::op_copy`); Option
//!   forces the copy. The ops are the menu's own bodies (DIRNS-confined; a refusal is `ok=0` with its reason).
//! * Favorites the user adds are Principia's (R79): `system.quarry.favorites`, comma-joined paths, read by the
//!   sidebar's refresh ([`user_favorites`]) and written through the PrefSet bus.
//! * The hover highlight ([`paint`]) — an accent outline on the hovered row, icon, sidebar row or pane.
//!
//! `tests dragdrop` ([`selftest`]) drives the session through the capture seam with explicit points and a fixture
//! resolver over real ops on a folder under the user's home:
//! `:: DRAGDROP: session=ok move=ok copy=ok trash=ok cancel=ok -> PASS ::`.

use alloc::string::String;
use alloc::vec::Vec;

use super::{fill, join, leaf, sidebar, theme, toolbar, wm, Model, NodeKind, Pane, Rect, MODEL, WIN};
use crate::video::dnd::{self, Action, Kind, Payload, Target};
use core::sync::atomic::Ordering;

// ── the source ──────────────────────────────────────────────────────────────────────────────────

/// The list index at source point `(sx, sy)` in the list pane (either view), or `None`.
fn list_index_at(m: &Model, sx: usize, sy: usize) -> Option<usize> {
    let g = m.geom;
    let li = g.list_pane().inner();
    if !li.contains(sx, sy) {
        return None;
    }
    if toolbar::view() == toolbar::View::Icons {
        return super::iconview::hit(&g, li, m.list.len(), m.list_scroll, sx, sy);
    }
    let body_y = li.y + g.row_h();
    if sy < body_y {
        return None;
    }
    let r = (sy - body_y) / g.row_h();
    let i = m.list_scroll + r;
    (r < m.list_visible() && i < m.list.len()).then_some(i)
}

/// After Quarry handled a primary press at panel `(x, y)` = source `(sx, sy)`: when it selected a list row or icon
/// (a single press — a double press opened it), arm a drag of that item.
pub(super) fn arm_after_press(x: i32, y: i32, sx: usize, sy: usize) {
    let p = {
        let g = MODEL.lock();
        let Some(m) = g.as_ref() else { return };
        if m.focus != Pane::List || m.click_ms == 0 || m.click_pane != Pane::List {
            return;
        }
        let Some(i) = list_index_at(m, sx, sy) else { return };
        if i != m.list_sel {
            return;
        }
        let e = &m.list[i];
        if e.name == "." || e.name == ".." {
            return;
        }
        // DRAGDROP2 (B470): Cmd toggles, Shift extends; a plain press on a marked row drags the whole selection.
        let names: Vec<String> = m.list.iter().map(|e| e.name.clone()).collect();
        let cmd = crate::video::keymap::command_held();
        let shift = crate::video::keymap::shift_held();
        let sel = {
            let mut g = MARKS.lock();
            let mk = g.get_or_insert_with(Marks::default);
            if !mk.cwd.eq_ignore_ascii_case(&m.cwd) {
                *mk = Marks { cwd: m.cwd.clone(), ..Marks::default() };
            }
            if !mark_apply(mk, &names, i, cmd, shift) {
                None // a Cmd/Shift press edits the selection; it never starts a drag
            } else {
                Some(selection(mk, &names, i))
            }
        };
        let Some(sel) = sel else {
            core::mem::drop(g);
            super::repaint();
            return;
        };
        let dir = sel.iter().all(|&j| matches!(m.list[j].kind, NodeKind::Dir));
        let paths: Vec<String> = sel.iter().map(|&j| join(&m.cwd, &m.list[j].name)).collect();
        let label = label_for(&paths);
        Payload { kind: Kind::File, paths, dir, from: WIN.load(Ordering::Relaxed), label }
    };
    dnd::arm(p, x, y);
}

// ── drop_ok ─────────────────────────────────────────────────────────────────────────────────────

fn parent(p: &str) -> &str {
    match p.rfind('/') {
        Some(0) => "/",
        Some(i) => &p[..i],
        None => "/",
    }
}

fn under(path: &str, dir: &str) -> bool {
    path.len() > dir.len() && path.as_bytes()[..dir.len()].eq_ignore_ascii_case(dir.as_bytes()) && (dir.ends_with('/') || path.as_bytes()[dir.len()] == b'/')
}

/// May `p` drop INTO folder `dir`? Never onto itself, into itself, or back into its own folder.
fn folder_ok(p: &Payload, dir: &str) -> bool {
    p.paths.iter().all(|s| !s.eq_ignore_ascii_case(dir) && !under(dir, s) && !parent(s).eq_ignore_ascii_case(dir))
}

/// Panel point -> Quarry source point, when Quarry's window is the top-most at it.
fn to_source(x: i32, y: i32) -> Option<(wm::WinId, usize, usize)> {
    let id = WIN.load(Ordering::Relaxed);
    if id == wm::WIN_NONE || x < 0 || y < 0 {
        return None;
    }
    match wm::hit_test(x, y) {
        Some((w, _, _)) if w == id => {}
        _ => return None,
    }
    let info = wm::info(id)?;
    let scale = info.scale.max(1);
    if (x as usize) < info.x || (y as usize) < info.y {
        return None;
    }
    let (sx, sy) = ((x as usize - info.x) / scale, (y as usize - info.y) / scale);
    (sx < info.w && sy < info.h).then_some((id, sx, sy))
}

/// The sidebar row index at a source point (headers included), or `None` outside the sidebar.
fn sidebar_row_at(m: &Model, sx: usize, sy: usize) -> Option<usize> {
    let g = m.geom;
    let r = sidebar::rect(&g);
    if !r.contains(sx, sy) || sy < r.y + g.ts {
        return None;
    }
    Some((sy - r.y - g.ts) / g.row_h())
}

/// The target at source `(sx, sy)` of Quarry's model, if `p` may drop there.
fn target_in(m: &Model, win: wm::WinId, sx: usize, sy: usize, p: &Payload) -> Option<Target> {
    let g = m.geom;
    if let Some(i) = sidebar_row_at(m, sx, sy) {
        let rows = sidebar::rows();
        let e = rows.get(i)?;
        let vol = e.path.starts_with(crate::fs::bootdisk::VOLUMES);
        let in_favs = !vol && rows[..=i].iter().rev().find(|r| r.path.is_empty()).map(|h| h.label == "Favorites").unwrap_or(false);
        if in_favs || (e.path.is_empty() && e.label == "Favorites") {
            return p.dir.then_some(Target::Favorites);
        }
        return (vol && folder_ok(p, &e.path)).then(|| Target::Volume { dir: e.path.clone() });
    }
    let tp = g.tree_pane();
    if tp.contains(sx, sy) {
        let ti = tp.inner();
        if sy < ti.y {
            return None;
        }
        let i = m.tree_scroll + (sy - ti.y) / g.row_h();
        let dir = m.tree.get(i)?.path.clone();
        return folder_ok(p, &dir).then_some(Target::Folder { win, dir });
    }
    if g.list_pane().inner().contains(sx, sy) {
        let dir = match list_index_at(m, sx, sy) {
            Some(i) if matches!(m.list[i].kind, NodeKind::Dir) => join(&m.cwd, &m.list[i].name),
            Some(_) => return None,
            None => m.cwd.clone(),
        };
        return folder_ok(p, &dir).then_some(Target::Folder { win, dir });
    }
    None
}

/// `drop_ok(kind)` at panel `(x, y)` — the session's question to Quarry.
pub fn drop_ok(x: i32, y: i32, p: &Payload) -> Option<Target> {
    if p.kind != Kind::File {
        return None;
    }
    let (win, sx, sy) = to_source(x, y)?;
    let g = MODEL.lock();
    target_in(g.as_ref()?, win, sx, sy, p)
}

// ── drop ────────────────────────────────────────────────────────────────────────────────────────

/// The mount a path lives on: the longest mount prefix of the live table that contains it.
fn volume_of(mounts: &[String], path: &str) -> String {
    mounts.iter().filter(|m| m.as_str() == "/" || path.eq_ignore_ascii_case(m) || under(path, m)).max_by_key(|m| m.len()).cloned().unwrap_or_else(|| String::from("/"))
}

/// The mount prefixes as of Quarry's last `reload_roots` (the model's own copy; no second table read).
fn mounts() -> Vec<String> {
    MODEL.lock().as_ref().map(|m| m.mounts.clone()).unwrap_or_default()
}

/// Re-read the shown folder and the sidebar after a drop; repaint.
fn refresh_after() {
    if let Some(m) = MODEL.lock().as_mut() {
        let c = m.cwd.clone();
        m.invalidate();
        m.show(&c);
        m.settle();
    }
    sidebar::refresh(true);
    super::repaint();
}

/// `drop(kind, payload)` on a Quarry target. Returns what it did and whether it landed.
pub fn drop(p: &Payload, t: &Target, option: bool) -> (Action, bool) {
    let r = match t {
        Target::Favorites => {
            let mut ok = p.dir;
            for s in p.paths.iter() {
                ok &= add_favorite(s);
            }
            (Action::Favorite, ok)
        }
        Target::Folder { dir, .. } | Target::Volume { dir } | Target::Desktop { dir } => {
            if matches!(t, Target::Desktop { .. }) && !exists(dir) {
                let _ = super::ops::op_mkdir(dir); // DRAGDROP2: the Desktop folder on its first drop
            }
            let ms = mounts();
            let mut ok = true;
            let mut act = Action::Move;
            for s in p.paths.iter() {
                let same = volume_of(&ms, s).eq_ignore_ascii_case(&volume_of(&ms, dir));
                let r = if same && !option && !matches!(t, Target::Volume { .. }) {
                    crate::video::quarry::undo::rename(s, &join(dir, &leaf(s)))
                } else {
                    act = Action::Copy;
                    crate::video::quarry::undo::copy(s, dir).map(|_| ())
                };
                if let Err(e) = r {
                    serial_println!("[dnd] {} src={} dst={} reason={}", if act == Action::Copy { "copy" } else { "move" }, s, dir, e);
                    ok = false;
                }
            }
            (act, ok)
        }
        Target::Trash => (Action::Trash, false), // the dock's, never routed here
        Target::Dock { .. } | Target::App { .. } | Target::Refused { .. } => (Action::Open, false), // the session's own, never routed here
    };
    refresh_after();
    r
}

// ── favorites (Principia's, R79) ────────────────────────────────────────────────────────────────

static FAVS: crate::sync::Mutex<Option<Vec<String>>> = crate::sync::Mutex::new(None);

/// The favorites the user added, in order (`system.quarry.favorites`; read once, then kept with every add).
pub(super) fn user_favorites() -> Vec<String> {
    let mut g = FAVS.lock();
    if g.is_none() {
        let t = crate::prefs_client::sys_text(crate::prefs::key::QUARRY_FAVORITES).unwrap_or_default();
        *g = Some(t.split(',').map(|s| s.trim()).filter(|s| s.starts_with('/')).map(String::from).collect());
    }
    g.clone().unwrap_or_default()
}

/// Add a folder to the sidebar's Favorites; store it. `false` = already there, or the list would not fit.
fn add_favorite(path: &str) -> bool {
    let mut v = user_favorites();
    if v.iter().any(|f| f.eq_ignore_ascii_case(path)) || sidebar::favorites().iter().any(|(_, f)| f.eq_ignore_ascii_case(path)) {
        return false;
    }
    v.push(String::from(path));
    let joined = v.join(",");
    if joined.len() > FAVS_MAX {
        return false;
    }
    *FAVS.lock() = Some(v);
    crate::prefs_client::sys_set(crate::prefs::key::QUARRY_FAVORITES, crate::prefs::PrefValue::Str(joined));
    true
}

/// The schema row's length bound (`prefs_core::schema`, `system.quarry.favorites`).
const FAVS_MAX: usize = 512;

// ── the hover highlight ─────────────────────────────────────────────────────────────────────────

/// The session's hover moved: repaint Quarry when it is open (its painter reads [`dnd::hover`]).
pub fn hover_changed() {
    if super::is_open() {
        super::repaint();
    }
}

fn outline(px: &mut [u32], m: &Model, r: Rect, c: u32) {
    let g = &m.geom;
    if r.w < 4 || r.h < 4 {
        return;
    }
    fill(px, g, r.x, r.y, r.w, 2, c);
    fill(px, g, r.x, r.y + r.h - 2, r.w, 2, c);
    fill(px, g, r.x, r.y, 2, r.h, c);
    fill(px, g, r.x + r.w - 2, r.y, 2, r.h, c);
}

/// Paint the hover outline over the finished surface (from `q3_paint`).
pub(super) fn paint(m: &Model, px: &mut [u32]) {
    paint_marks(m, px);
    let Some(t) = dnd::hover() else { return };
    let g = m.geom;
    let row_h = g.row_h();
    let c = theme::accent();
    let sr = sidebar::rect(&g);
    match t {
        Target::Folder { win, dir } if win == WIN.load(Ordering::Relaxed) => {
            let li = g.list_pane().inner();
            if dir == m.cwd {
                outline(px, m, li, c);
                return;
            }
            if let Some(i) = m.list.iter().position(|e| join(&m.cwd, &e.name) == dir) {
                if toolbar::view() == toolbar::View::Icons {
                    if let Some((cx, cy)) = super::iconview::centre_of(&g, li, m.list.len(), m.list_scroll, i) {
                        let (cw, ch) = super::iconview::cell(&g);
                        outline(px, m, Rect { x: cx - cw / 2, y: cy - ch / 2, w: cw, h: ch }, c);
                    }
                } else if i >= m.list_scroll && i - m.list_scroll < m.list_visible() {
                    outline(px, m, Rect { x: li.x, y: li.y + row_h + (i - m.list_scroll) * row_h, w: li.w, h: row_h }, c);
                }
                return;
            }
            let ti = g.tree_pane().inner();
            if let Some(i) = m.tree.iter().position(|r| r.path == dir) {
                if i >= m.tree_scroll && i - m.tree_scroll < m.tree_visible() {
                    outline(px, m, Rect { x: ti.x, y: ti.y + (i - m.tree_scroll) * row_h, w: ti.w, h: row_h }, c);
                }
            }
        }
        Target::Favorites => {
            let rows = sidebar::rows();
            let n = rows.iter().take_while(|e| !(e.path.is_empty() && e.label != "Favorites")).count();
            outline(px, m, Rect { x: sr.x, y: sr.y + g.ts, w: sr.w, h: (n * row_h).min(sr.h.saturating_sub(g.ts)) }, c);
        }
        Target::Volume { dir } => {
            if let Some(i) = sidebar::rows().iter().position(|e| e.path == dir) {
                let y = sr.y + g.ts + i * row_h;
                if y + row_h <= sr.y + sr.h {
                    outline(px, m, Rect { x: sr.x, y, w: sr.w, h: row_h }, c);
                }
            }
        }
        _ => {}
    }
}

// ── `tests dragdrop` ────────────────────────────────────────────────────────────────────────────

static FIX_T: crate::sync::Mutex<Option<Target>> = crate::sync::Mutex::new(None);

/// The fixture's resolver: right of x=100 the fixture target, left of it nothing.
fn fix_resolve(x: i32, _y: i32, _p: &Payload) -> Option<Target> {
    if x >= 100 { FIX_T.lock().clone() } else { None }
}

fn exists(p: &str) -> bool {
    crate::fs::pathauth::Actor::person().is_ok_and(|a| a.stat(p).is_ok()) // QUARRYPRINCIPAL C7 (SR10298): as the person
}

fn fix_payload(path: &str) -> Payload {
    Payload { kind: Kind::File, paths: alloc::vec![String::from(path)], dir: false, from: wm::WIN_NONE, label: leaf(path) }
}

/// One fixture drag: arm at (10,10), a sub-threshold nudge, travel to (150,10) over `t`, then `end` (release or Esc).
fn drag(path: &str, t: Target, esc: bool) -> (bool, Option<(Action, bool)>) {
    *FIX_T.lock() = Some(t.clone());
    dnd::arm_with(fix_payload(path), 10, 10, fix_resolve, false);
    crate::video::capture::motion(11, 10);
    let quiet = !dnd::active();
    crate::video::capture::motion(150, 10);
    let live = dnd::active() && dnd::hover() == Some(t) && crate::video::capture::held();
    if esc {
        let took = dnd::key(crate::pal::Event::Key(0x1b));
        crate::video::capture::release(150, 10);
        return (quiet && live && took && !dnd::armed() && !crate::video::capture::held(), dnd::take_last());
    }
    crate::video::capture::release(150, 10);
    (quiet && live && !dnd::armed() && dnd::hover().is_none(), dnd::take_last())
}

/// `tests dragdrop` registration (rides `quarry3_tests`).
pub fn tests() {
    crate::tests::register("dragdrop", selftest);
    crate::tests::register("dragdrop2", selftest2); // DRAGDROP2 (B470)
}

/// `tests dragdrop` — the session over the model; the real ops on `<home>/DragDropTest`.
pub fn selftest() {
    let mt = crate::shell::vfs_mount_table();
    let base = alloc::format!("{}/DragDropTest", crate::fs::trash::home_base());
    let (a, b) = (alloc::format!("{}/A", base), alloc::format!("{}/B", base));
    // FIXTURESAFE (SR10275): the folder is this run's own (op_mkdir, an exclusive create) or the fixture SKIPs and leaves
    // it as it is; before, an existing <home>/DragDropTest tree was deleted whole first.
    if crate::fs::fixture::taken(&mt, &base) {
        serial_println!(":: DRAGDROP: fixture={} -> SKIP reason={} ::", base, crate::fs::fixture::taken_why_dir(&mt, &base));
        return;
    }
    let made = super::ops::op_mkdir(&base).is_ok() && super::ops::op_mkdir(&a).is_ok() && super::ops::op_mkdir(&b).is_ok();
    let f0 = alloc::format!("{}/dnd.txt", base);
    let wrote = made && mt.create(&f0, NodeKind::File, crate::fs::vfs::KERNEL_PRINCIPAL).is_ok() && mt.write(&f0, 0, b"dragdrop\n", crate::fs::vfs::KERNEL_PRINCIPAL).is_ok();
    if !wrote {
        serial_println!(":: DRAGDROP: fixture={} -> SKIP :: reason=no-home-folder ::", base);
        return;
    }
    let (fa, fb) = (alloc::format!("{}/dnd.txt", a), alloc::format!("{}/dnd.txt", b));
    // session + move: base/dnd.txt onto folder A (same volume, no Option) = a move.
    let (s1, l1) = drag(&f0, Target::Folder { win: wm::WIN_NONE, dir: a.clone() }, false);
    let move_ok = l1 == Some((Action::Move, true)) && exists(&fa) && !exists(&f0);
    // copy: Option forces a copy of A/dnd.txt into B; the source stays.
    dnd::force_option(true);
    let (s2, l2) = drag(&fa, Target::Folder { win: wm::WIN_NONE, dir: b.clone() }, false);
    dnd::force_option(false);
    let copy_ok = l2 == Some((Action::Copy, true)) && exists(&fa) && exists(&fb);
    // cancel: A/dnd.txt over the base folder, Esc — nothing moves, the capture is released.
    let (s3, l3) = drag(&fa, Target::Folder { win: wm::WIN_NONE, dir: base.clone() }, true);
    let cancel_ok = s3 && l3.is_none() && exists(&fa) && !exists(&f0);
    // trash: B/dnd.txt onto the Trash tile — DOCK2's path; restored afterwards.
    *dnd::LAST_TRASHED.lock() = None;
    let (s4, l4) = drag(&fb, Target::Trash, false);
    let trashed = !exists(&fb);
    let name = dnd::LAST_TRASHED.lock().take();
    let restored = name.as_deref().map(|n| crate::fs::trash::restore(n).is_ok()).unwrap_or(false);
    let trash_ok = l4 == Some((Action::Trash, true)) && trashed && restored && exists(&fb);
    // drop_ok rules: a file never becomes a favorite; a folder never drops into itself.
    let fold = Payload { kind: Kind::File, paths: alloc::vec![a.clone()], dir: true, from: wm::WIN_NONE, label: String::from("A") };
    let rules_ok = !folder_ok(&fold, &a) && !folder_ok(&fold, &alloc::format!("{}/x", a)) && !folder_ok(&fold, &base) && folder_ok(&fold, &b);
    let session_ok = s1 && s2 && s4 && rules_ok;
    let _ = super::ops::op_delete(&base);
    let w = |b: bool| if b { "ok" } else { "FAIL" };
    let pass = session_ok && move_ok && copy_ok && trash_ok && cancel_ok;
    serial_println!(
        ":: DRAGDROP: session={} move={} copy={} trash={} cancel={} -> {} :: fixture={} threshold={} ::",
        w(session_ok),
        w(move_ok),
        w(copy_ok),
        w(trash_ok),
        w(cancel_ok),
        if pass { "PASS" } else { "FAIL" },
        base,
        dnd::threshold()
    );
}

// ── DRAGDROP2 (rmbp-ledger B470, MACPARITY row 18) ─────────────────────────────────────────────────────────────
// Multi-selection (the marks beside `list_sel`), spring-loading's action, and `tests dragdrop2`.

/// The EXTRA selected rows of the shown folder (by name), and the Shift anchor.
#[derive(Default)]
struct Marks {
    cwd: String,
    names: Vec<String>,
    anchor: Option<String>,
}

static MARKS: crate::sync::Mutex<Option<Marks>> = crate::sync::Mutex::new(None);

/// A press on row `i` of `list` (names in display order) with Cmd/Shift: edit the marks. `true` = a plain press
/// (the caller arms a drag of [`selection`]); `false` = the press edited the selection only.
fn mark_apply(mk: &mut Marks, list: &[String], i: usize, cmd: bool, shift: bool) -> bool {
    let Some(name) = list.get(i).cloned() else { return false };
    let has = |v: &Vec<String>, n: &str| v.iter().any(|x| x == n);
    if cmd {
        if let Some(a) = mk.anchor.clone() {
            if a != name && list.iter().any(|x| *x == a) && !has(&mk.names, &a) {
                mk.names.push(a); // the row selected before the first Cmd-press joins the set
            }
        }
        match mk.names.iter().position(|x| *x == name) {
            Some(k) => {
                mk.names.remove(k);
            }
            None => mk.names.push(name.clone()),
        }
        mk.anchor = Some(name);
        return false;
    }
    if shift {
        let a = mk.anchor.as_ref().and_then(|a| list.iter().position(|x| x == a)).unwrap_or(i);
        let (lo, hi) = (a.min(i), a.max(i));
        for n in list[lo..=hi].iter() {
            if !has(&mk.names, n) {
                mk.names.push(n.clone());
            }
        }
        return false;
    }
    if !has(&mk.names, &name) {
        mk.names.clear();
    }
    mk.anchor = Some(name);
    true
}

/// The rows a drag from row `i` carries, in display order: the marks plus `i`.
fn selection(mk: &Marks, list: &[String], i: usize) -> Vec<usize> {
    (0..list.len()).filter(|&j| j == i || mk.names.iter().any(|x| *x == list[j])).collect()
}

/// TRASHTOAST (B747): the rows the Trash verb carries — the marks of the shown folder plus `list_sel`, in display
/// order (the set a drag from the selected row carries); no marks = the selected row alone. Lock order MODEL -> MARKS.
pub(super) fn selected_paths(m: &Model) -> Vec<String> {
    if m.list_sel >= m.list.len() {
        return Vec::new();
    }
    let g = MARKS.lock();
    let idx = match g.as_ref() {
        Some(mk) if !mk.names.is_empty() && mk.cwd.eq_ignore_ascii_case(&m.cwd) => {
            let names: Vec<String> = m.list.iter().map(|e| e.name.clone()).collect();
            selection(mk, &names, m.list_sel)
        }
        _ => {
            let mut v = Vec::new();
            v.push(m.list_sel);
            v
        }
    };
    idx.into_iter().map(|j| join(&m.cwd, &m.list[j].name)).collect()
}

/// TRASHTOAST (B747): the verb moved the marked rows away — the marks go with them.
pub(super) fn marks_clear() {
    if let Some(mk) = MARKS.lock().as_mut() {
        mk.names.clear();
        mk.anchor = None;
    }
}

/// The ghost's label: the item's name, or `<n> items`.
fn label_for(paths: &[String]) -> String {
    if paths.len() == 1 { leaf(&paths[0]) } else { alloc::format!("{} items", paths.len()) }
}

/// The marked rows' outline (the selection token) — the extra rows of a multi-selection.
fn paint_marks(m: &Model, px: &mut [u32]) {
    let Some(g) = MARKS.try_lock() else { return };
    let Some(mk) = g.as_ref() else { return };
    if mk.names.is_empty() || !mk.cwd.eq_ignore_ascii_case(&m.cwd) {
        return;
    }
    let geo = m.geom;
    let li = geo.list_pane().inner();
    let row_h = geo.row_h();
    let c = theme::selection();
    for (i, e) in m.list.iter().enumerate() {
        if !mk.names.iter().any(|x| *x == e.name) {
            continue;
        }
        if toolbar::view() == toolbar::View::Icons {
            if let Some((cx, cy)) = super::iconview::centre_of(&geo, li, m.list.len(), m.list_scroll, i) {
                let (cw, ch) = super::iconview::cell(&geo);
                outline(px, m, Rect { x: cx - cw / 2, y: cy - ch / 2, w: cw, h: ch }, c);
            }
        } else if i >= m.list_scroll && i - m.list_scroll < m.list_visible() {
            outline(px, m, Rect { x: li.x, y: li.y + row_h + (i - m.list_scroll) * row_h, w: li.w, h: row_h }, c);
        }
    }
}

/// Spring-loading's action (`dnd::SpringFn`): show `dir` in Quarry's window in place. `Some(<the folder shown
/// before>)` when it moved; `None` when Quarry is closed or already there.
pub fn spring_to(dir: &str) -> Option<String> {
    let prev = {
        let mut g = MODEL.lock();
        let m = g.as_mut()?;
        if m.cwd.eq_ignore_ascii_case(dir) {
            return None;
        }
        let prev = m.cwd.clone();
        m.show(dir);
        m.settle();
        prev
    };
    super::repaint();
    Some(prev)
}

static SPRUNG: crate::sync::Mutex<Vec<String>> = crate::sync::Mutex::new(Vec::new());

/// The fixture's spring: records the folder, answers a fixed "before".
fn fix_spring(dir: &str) -> Option<String> {
    SPRUNG.lock().push(String::from(dir));
    Some(String::from("/fixture-before"))
}

fn mkfile(path: &str) -> bool {
    let mt = crate::shell::vfs_mount_table();
    mt.create(path, NodeKind::File, crate::fs::vfs::KERNEL_PRINCIPAL).is_ok() && mt.write(path, 0, b"dragdrop2\n", crate::fs::vfs::KERNEL_PRINCIPAL).is_ok()
}

/// One fixture drag of `paths` to `t` (released over it), through the session.
fn drag_n(paths: &[String], t: Target) -> Option<(Action, bool)> {
    *FIX_T.lock() = Some(t);
    let p = Payload { kind: Kind::File, paths: paths.to_vec(), dir: false, from: wm::WIN_NONE, label: label_for(paths) };
    dnd::arm_with(p, 10, 10, fix_resolve, false);
    crate::video::capture::motion(150, 10);
    crate::video::capture::release(150, 10);
    dnd::take_last()
}

/// `tests dragdrop2` — multi-selection, the dock rule, the desktop, spring-loading, the ring-3 protocol, over
/// fixtures under `<home>/DragDrop2Test` (no app is launched, no ring is pushed):
/// `:: DRAGDROP2: multi=ok dock=ok desktop=ok spring=ok ring3=ok -> PASS ::`.
pub fn selftest2() {
    let base = alloc::format!("{}/DragDrop2Test", crate::fs::trash::home_base());
    // FIXTURESAFE (SR10275): as DRAGDROP — this run's own folder or SKIP (it was deleted whole first).
    if crate::fs::fixture::taken(&crate::shell::vfs_mount_table(), &base) {
        serial_println!(":: DRAGDROP2: fixture={} -> SKIP reason={} ::", base, crate::fs::fixture::taken_why_dir(&crate::shell::vfs_mount_table(), &base));
        return;
    }
    let a = alloc::format!("{}/A", base);
    let names = ["f1.txt", "f2.txt", "f3.txt"];
    let files: Vec<String> = names.iter().map(|n| alloc::format!("{}/{}", base, n)).collect();
    let made = super::ops::op_mkdir(&base).is_ok() && super::ops::op_mkdir(&a).is_ok() && files.iter().all(|f| mkfile(f));
    if !made {
        serial_println!(":: DRAGDROP2: fixture={} -> SKIP :: reason=no-home-folder ::", base);
        return;
    }
    // multi: plain f1, Cmd f3 = {f1, f3}; Shift from f1 to f3 = {f1, f2, f3}; the three drag to A as one move.
    let list: Vec<String> = names.iter().map(|n| String::from(*n)).chain(core::iter::once(String::from("A"))).collect();
    let mut mk = Marks { cwd: base.clone(), ..Marks::default() };
    let plain = mark_apply(&mut mk, &list, 0, false, false);
    let cmd_edits = !mark_apply(&mut mk, &list, 2, true, false);
    let two = selection(&mk, &list, 2) == alloc::vec![0, 2];
    let _ = mark_apply(&mut mk, &list, 0, false, false); // f1 is marked: a plain press keeps the set
    let kept = selection(&mk, &list, 0) == alloc::vec![0, 2];
    let mut mk2 = Marks { cwd: base.clone(), ..Marks::default() };
    let _ = mark_apply(&mut mk2, &list, 0, false, false);
    let _ = mark_apply(&mut mk2, &list, 2, false, true);
    let three = selection(&mk2, &list, 2) == alloc::vec![0, 1, 2];
    let cleared = { let _ = mark_apply(&mut mk2, &list, 3, false, false); selection(&mk2, &list, 3) == alloc::vec![3] };
    let sel_paths: Vec<String> = selection(&mk, &list, 0).iter().chain([1usize].iter()).map(|&j| alloc::format!("{}/{}", base, list[j])).collect();
    let label_ok = label_for(&sel_paths) == "3 items";
    let l1 = drag_n(&sel_paths, Target::Folder { win: wm::WIN_NONE, dir: a.clone() });
    let moved = names.iter().all(|n| exists(&alloc::format!("{}/{}", a, n)) && !exists(&alloc::format!("{}/{}", base, n)));
    let multi_ok = plain && cmd_edits && two && kept && three && cleared && label_ok && l1 == Some((Action::Move, true)) && moved;
    // dock: TextEdit declares text/plain, Facet does not; the wildcards; the session never opens on a refusal.
    let f1 = alloc::format!("{}/f1.txt", a);
    let mt = crate::shell::vfs_mount_table();
    let (mime, _) = crate::fs::filetype::type_of_in(&mt, &f1);
    let te = crate::fs::appres::app("textedit").map(|x| x.doctypes).unwrap_or_default();
    let pl = crate::fs::appres::app("facet").map(|x| x.doctypes).unwrap_or_default();
    let wild = alloc::vec![String::from("text/*")];
    let dock_ok = crate::video::dock::dnd_takes(&te, &mime) && !crate::video::dock::dnd_takes(&pl, &mime) && crate::video::dock::dnd_takes(&wild, "text/plain") && !crate::video::dock::dnd_takes(&wild, "audio/wav");
    // desktop: f1 and f2 onto a fixture Desktop (created by the drop); a file already there is refused.
    let desk = alloc::format!("{}/Desktop", base);
    let two_files = alloc::vec![f1.clone(), alloc::format!("{}/f2.txt", a)];
    let l3 = drag_n(&two_files, Target::Desktop { dir: desk.clone() });
    let on_desk = exists(&alloc::format!("{}/f1.txt", desk)) && exists(&alloc::format!("{}/f2.txt", desk));
    let again = Payload { kind: Kind::File, paths: alloc::vec![alloc::format!("{}/f1.txt", desk)], dir: false, from: wm::WIN_NONE, label: String::new() };
    let desktop_ok = l3 == Some((Action::Move, true)) && on_desk && !dnd::into_ok(&again, &desk) && dnd::into_ok(&again, &a);
    // spring: a rest under SPRING_MS does nothing; at SPRING_MS the folder springs; Esc backs out and cancels.
    SPRUNG.lock().clear();
    *FIX_T.lock() = Some(Target::Folder { win: wm::WIN_NONE, dir: a.clone() });
    let p = Payload { kind: Kind::File, paths: alloc::vec![alloc::format!("{}/f3.txt", a)], dir: false, from: wm::WIN_NONE, label: String::from("f3.txt") };
    dnd::arm_full(p, 10, 10, fix_resolve, false, fix_spring);
    crate::video::capture::motion(150, 10);
    let t0 = dnd::hover_at();
    let early = !dnd::spring_check(t0 + dnd::SPRING_MS - 1);
    let sprang = dnd::spring_check(t0 + dnd::SPRING_MS);
    let took = dnd::key(crate::pal::Event::Key(0x1b));
    crate::video::capture::release(150, 10);
    let rec = SPRUNG.lock().clone();
    let spring_ok = early && sprang && took && dnd::take_last().is_none() && rec.len() >= 2 && rec[0] == a && rec.last().map(|s| s.as_str()) == Some("/fixture-before") && exists(&alloc::format!("{}/f3.txt", a));
    // ring3: stored under a token for its owner only, asked once, the body is the paths; kernel windows are not targets.
    let owner = 0x7e57u64;
    let ps = alloc::vec![String::from("/home/u/a.txt"), String::from("/home/u/B")];
    let tok = dnd::ring3_store(owner, &ps);
    let mut stranger = Vec::new();
    let refused = dnd::bus_drop_get(owner + 1, &[tok], &mut stranger) == -2;
    let mut body = Vec::new();
    let got = dnd::bus_drop_get(owner, &[tok], &mut body) == 0 && body == b"/home/u/a.txt\n/home/u/B";
    let mut again2 = Vec::new();
    let once = dnd::bus_drop_get(owner, &[tok], &mut again2) == -2;
    #[cfg(target_arch = "x86_64")]
    let furniture = !crate::arch::x86_64::syscall::ring3_owner_live(super::OWNER);
    #[cfg(not(target_arch = "x86_64"))]
    let furniture = true;
    let ring3_ok = tok != 0 && refused && got && once && furniture && una_abi::INPUT_EV_ALL.contains(&una_abi::INPUT_EV_DROP);
    let (types_ok, lumen) = droptypes_probe(); // DROPTYPES (B477)
    let _ = super::ops::op_delete(&base);
    let w = |b: bool| if b { "ok" } else { "FAIL" };
    let pass = multi_ok && dock_ok && desktop_ok && spring_ok && ring3_ok && types_ok;
    serial_println!(
        ":: DRAGDROP2: multi={} dock={} desktop={} spring={} ring3={} types={} -> {} :: lumen={} fixture={} spring_ms={} ev_drop={} verb_drop_get={} ::",
        w(multi_ok),
        w(dock_ok),
        w(desktop_ok),
        w(spring_ok),
        w(ring3_ok),
        w(types_ok),
        if pass { "PASS" } else { "FAIL" },
        lumen,
        base,
        dnd::SPRING_MS,
        una_abi::INPUT_EV_DROP,
        una_abi::BUS_VERB_DROP_GET
    );
}

/// DROPTYPES (rmbp-ledger B477) — `tests dragdrop2`'s `types=`: the declaration rule over fixed types (exact,
/// `type/*`, `*/*`, absent = nothing, distinct counting), the refusal's `to=` word, and Lumen's own declaration when
/// `/apps/LUMEN.ELF` is on this root (`lumen=declared|nores|absent|FAIL`; only `FAIL` fails).
fn droptypes_probe() -> (bool, &'static str) {
    let v = |xs: &[&str]| -> Vec<String> { xs.iter().map(|x| String::from(*x)).collect() };
    let decl = v(&["text/*", "image/png"]);
    let rule = dnd::undeclared_of(&decl, &v(&["text/plain", "image/png"])) == 0
        && dnd::undeclared_of(&decl, &v(&["text/plain", "audio/wav", "audio/wav", "video/mp4"])) == 2
        && dnd::undeclared_of(&[], &v(&["text/plain"])) == 1
        && dnd::undeclared_of(&v(&["*/*"]), &v(&["audio/wav", "inode/directory"])) == 0;
    let word = Target::Refused { win: wm::WIN_NONE, owner: 7, types: 1 }.word() == "app:7";
    let mt = crate::shell::vfs_mount_table();
    let lumen = match crate::fs::appres::sight_in(&mt, "/apps/LUMEN.ELF") {
        Some(a) if a.has_res => {
            let d = &a.droptypes;
            if crate::video::dock::dnd_takes(d, "text/plain") && crate::video::dock::dnd_takes(d, "image/png") && !crate::video::dock::dnd_takes(d, "audio/wav") { "declared" } else { "FAIL" }
        }
        Some(_) => "nores",
        None => "absent",
    };
    (rule && word && lumen != "FAIL", lumen)
}

// ── SCROLLPANES (rmbp-ledger B777) — the marks gate a blitted scroll step asks — TAIL-APPENDED ─────────────────────
// The marks' outlines are painted over the finished rows ([`paint_marks`]); a blitted band would carry them, so a
// pane's strip path asks this first and takes its full repaint instead (`live::overlay_free`).

/// Are marks of the shown folder painted? A busy MARKS lock answers `true` (the full repaint is always correct).
pub(super) fn marks_up(m: &Model) -> bool {
    match MARKS.try_lock() {
        Some(g) => g.as_ref().is_some_and(|mk| !mk.names.is_empty() && mk.cwd.eq_ignore_ascii_case(&m.cwd)),
        None => true,
    }
}

/// `tests scrollview`'s overlay leg: `f` asked with `name` marked in `cwd`, the marks put back afterwards.
pub(super) fn marks_probe(cwd: &str, name: &str, f: impl FnOnce() -> bool) -> bool {
    let was = MARKS.lock().replace(Marks { cwd: String::from(cwd), names: alloc::vec![String::from(name)], anchor: None });
    let r = f();
    *MARKS.lock() = was;
    r
}
