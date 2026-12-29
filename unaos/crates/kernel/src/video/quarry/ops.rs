// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! QUARRYOPS (R75) — Quarry's FILE OPERATIONS: right-click menu, inline rename field, copy/paste,
//! delete, new folder, info. A child module of [`super`] (`live`) so it reads the model's private
//! fields; compiled only with `quarry` (and reachable from a window only with `wc`/`desktop_firmware`).
//!
//! Every op is the SAME seams the shell verbs use (`MountTable::{create,unlink,remove_dir,rename,read,
//! write}`), under the DIRNS namespace rule: a user acts under `/home/<user>`; anything else is refused
//! with a `notice_show` saying why (B229). Each op prints `[quarry] op=<name> src= dst= ok= reason=`
//! and refreshes the listing. Pure op bodies take paths only (no UI), so the `quarryops` fixture drives
//! exactly what the menu drives.
//!
//! Lock discipline: UI state (MENU/EDIT) are leaf locks (the copied path is on video/clipboard.rs, SMALLFIX4 F13); the op bodies run with NO Quarry lock
//! held; the refresh re-takes `MODEL` afterwards.

use super::*;
use crate::fs::pathauth::{says, says_dialog, Actor};
use crate::fs::vfs::VfsError;
use pathauth_core::{Says, NOT_CHANGED, NOT_COPIED, NOT_TRASHED};
use core::sync::atomic::AtomicBool;

const MAX_TREE_DEPTH: usize = 6;
const COPY_CHUNK: usize = 32 * 1024;

/// QUARRYPRINCIPAL C6 (SR10298): every change is made as the person at the glass.
fn mt() -> Result<Actor, String> {
    Actor::at_glass()
}

fn err_s(e: VfsError) -> String {
    String::from(Actor::words(&e))
}

// ── namespace (DIRNS) ───────────────────────────────────────────────────────────────────────────

/// The session user's name, when there is one.
fn session_user() -> Option<String> {
    // QUARRYPRINCIPAL C6 (SR10298): from the session's full principal, on both arches (it was x86's alone, and the fence
    // on aarch64 was all of /home). The fence words a refusal; the volume decides.
    let p = crate::fs::pathauth::session_principal()?;
    p.strip_prefix("user:").and_then(|r| r.rsplit_once('#')).map(|(n, _)| String::from(n))
}

/// The folder every op is confined to: `/home/<user>`, or `/home` with no session.
fn home_base() -> String {
    match session_user() {
        Some(u) => alloc::format!("/home/{}", u),
        None => String::from("/home"),
    }
}

fn starts_ci(path: &str, prefix: &str) -> bool {
    path.len() >= prefix.len()
        && path.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
        && (path.len() == prefix.len() || path.as_bytes()[prefix.len()] == b'/')
}

/// DIRNS: is `path` inside the user's namespace? `Err(why)` is the sentence the NOTICE shows.
/// `allow_base` false refuses the namespace root itself (never delete/rename the home).
fn ns_check(path: &str, allow_base: bool) -> Result<(), String> {
    if path.split('/').any(|c| c == "..") {
        return Err(String::from(pathauth_core::WHY_DOTS));
    }
    let base = home_base();
    if !starts_ci(path, &base) {
        return Err(String::from(pathauth_core::WHY_OUTSIDE));
    }
    if !allow_base && path.len() == base.len() {
        return Err(String::from(pathauth_core::WHY_HOME));
    }
    Ok(())
}

fn valid_name(n: &str) -> Result<(), String> {
    if n.is_empty() || n == "." || n == ".." || n.contains('/') || n.len() > 255 {
        return Err(String::from("bad-name"));
    }
    Ok(())
}

// ── the op bodies ───────────────────────────────────────────────────────────────────────────────

fn exists(t: &Actor, p: &str) -> bool {
    t.stat(p).is_ok()
}

pub fn op_mkdir(path: &str) -> Result<(), String> {
    ns_check(path, false)?;
    valid_name(&leaf(path))?;
    let t = mt()?;
    if exists(&t, path) {
        return Err(String::from("exists"));
    }
    t.create(path, NodeKind::Dir).map(|_| ()).map_err(err_s)
}

pub fn op_rename(src: &str, dst: &str) -> Result<(), String> {
    ns_check(src, false)?;
    ns_check(dst, false)?;
    valid_name(&leaf(dst))?;
    let t = mt()?;
    if exists(&t, dst) {
        return Err(String::from("exists"));
    }
    let before = crate::fs::fat::sector_write_count(); // LFNMV2 — the same counter line the shell's `mv` prints
    let r = t.rename(src, dst);
    if crate::fs::fat::is_long_name(&leaf(dst)) {
        serial_println!("[fs] mv {} -> {} lfn=1 ok={} sectors_written={}", src, dst, r.is_ok(), crate::fs::fat::sector_write_count().wrapping_sub(before));
    }
    r.map_err(|e| crate::fs::vfs::in_use_words(&e, src).unwrap_or_else(|| err_s(e)))
}

fn delete_tree(t: &Actor, path: &str, depth: usize) -> Result<(), String> {
    let st = t.stat(path).map_err(err_s)?;
    if matches!(st.kind, NodeKind::File) {
        return t.unlink(path).map_err(err_s);
    }
    if depth > MAX_TREE_DEPTH {
        return Err(String::from("too-deep"));
    }
    for e in t.read_dir(path).map_err(err_s)? {
        if e.name == "." || e.name == ".." {
            continue;
        }
        delete_tree(t, &join(path, &e.name), depth + 1)?;
    }
    t.remove_dir(path).map_err(err_s)
}

pub fn op_delete(path: &str) -> Result<(), String> {
    ns_check(path, false)?;
    delete_tree(&mt()?, path, 0)
}

fn copy_tree(t: &Actor, src: &str, dst: &str, depth: usize) -> Result<(), String> {
    let st = t.stat(src).map_err(err_s)?;
    if matches!(st.kind, NodeKind::Dir) {
        if depth > MAX_TREE_DEPTH {
            return Err(String::from("too-deep"));
        }
        t.create(dst, NodeKind::Dir).map_err(err_s)?;
        for e in t.read_dir(src).map_err(err_s)? {
            if e.name == "." || e.name == ".." {
                continue;
            }
            copy_tree(t, &join(src, &e.name), &join(dst, &e.name), depth + 1)?;
        }
        return Ok(());
    }
    t.create(dst, NodeKind::File).map_err(err_s)?;
    let mut off = 0u64;
    loop {
        let chunk = t.read(src, off, COPY_CHUNK).map_err(err_s)?;
        if chunk.is_empty() {
            break;
        }
        let n = t.write(dst, off, &chunk).map_err(err_s)?;
        if n != chunk.len() {
            return Err(String::from("short-write"));
        }
        off += chunk.len() as u64;
    }
    Ok(())
}

/// `<stem>-copy<.ext>`, then `-copy2`.. until the name is free in `dir`.
fn unique_name(t: &Actor, dir: &str, name: &str) -> String {
    if !exists(t, &join(dir, name)) {
        return String::from(name);
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    for n in 1..100 {
        let c = if n == 1 { alloc::format!("{}-copy{}", stem, ext) } else { alloc::format!("{}-copy{}{}", stem, n, ext) };
        if !exists(t, &join(dir, &c)) {
            return c;
        }
    }
    alloc::format!("{}-copy99{}", stem, ext)
}

/// Copy `src` into folder `dir` (a collision gets a `-copy` name). Returns the new path.
pub fn op_copy(src: &str, dir: &str) -> Result<String, String> {
    ns_check(dir, true)?;
    ns_check(src, true)?;
    let t = mt()?;
    if starts_ci(dir, src) {
        return Err(String::from("into-itself"));
    }
    let dst = join(dir, &unique_name(&t, dir, &leaf(src)));
    match copy_tree(&t, src, &dst, 0) {
        Ok(()) => Ok(dst),
        Err(e) => {
            let _ = delete_tree(&t, &dst, 0); // never leave a half copy
            Err(e)
        }
    }
}

fn log_op(op: &str, src: &str, dst: &str, r: &Result<(), String>) {
    match r {
        Ok(()) => serial_println!("[quarry] op={} src={} dst={} ok=1 reason=-", op, src, dst),
        Err(e) => serial_println!("[quarry] op={} src={} dst={} ok=0 reason={}", op, src, dst, e),
    }
}

/// B229 — a refusal the operator can read: the NOTICE (when the login stack is built) and the path bar.
/// SR10299: broken between words, since the dialog shows three lines and cuts each one.
pub(super) fn refuse_notice(why: &str) {
    const COLS: usize = 48;
    let mut text = String::new();
    let mut col = 0;
    for (i, l) in why.lines().enumerate() {
      if i > 0 {
        text.push('\n');
        col = 0;
      }
      for w in l.split_whitespace() {
        if col > 0 && col + 1 + w.len() > COLS {
            text.push('\n');
            col = 0;
        } else if col > 0 {
            text.push(' ');
            col += 1;
        }
        text.push_str(w);
        col += w.len();
      }
    }
    let why = text.as_str();
    #[cfg(feature = "login")]
    let _ = crate::video::dialog::notice(b"Quarry", why.as_bytes()); // DIALOG2 (B404): THE router — sorted error -> dialog, information -> toast
    let _ = why;
}

/// QUARRYPRINCIPAL C6 (SR10298): an op's token as a clause a person reads.
fn clause(e: &str) -> &str {
    pathauth_core::why_word(e).unwrap_or(e)
}

/// A change that was refused: the sentence in the status line, and in a dialog when `ask` or when who may act is the reason.
fn not_done(s: &Says, path: &str, e: &str, ask: bool) {
    if crate::fs::vfs::says_move_words(e) { // SR10299: a whole sentence of its own
        refuse_notice(e);
        return say(String::from(e));
    }
    let l = leaf(path);
    let why = clause(e);
    use pathauth_core::{WHY_DOTS, WHY_DOUBT, WHY_HOME, WHY_OUTSIDE, WHY_PERMISSION};
    if ask || [WHY_PERMISSION, WHY_DOUBT, WHY_OUTSIDE, WHY_HOME, WHY_DOTS].contains(&why) {
        refuse_notice(&says_dialog(s, &l, why));
    }
    say(says(s, &l, why));
}

// ── UI state ────────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    Open,
    OpenWith,
    Rename,
    Delete,
    DeletePerm,
    NewFolder,
    Copy,
    Paste,
    Info,
    /// QUARRYVERSIONS (B732): 'Previous versions…' — the file's version ring (FILEVERSIONS B714) in the inspector.
    Versions,
    ShowTrash,
    Restore,
    EmptyTrash,
}

impl Item {
    fn label(self) -> String {
        if self == Item::EmptyTrash {
            return if empty_armed() { String::from("Click again: Empty") } else { crate::fs::trash::count().map_or_else(|_| String::from("Empty Trash (can't be read)"), |n| alloc::format!("Empty Trash ({} items)", n)) };
        }
        String::from(match self {
            Item::Open => "Open",
            Item::OpenWith => "Open With...", // FILETYPES (B423)
            Item::Rename => "Rename",
            Item::Delete => return delete_label(), // REMFAT (SR10272): `Delete Immediately` on a card (F7: `The card is read-only`)
            Item::DeletePerm => "Delete Permanently",
            Item::NewFolder => "New Folder",
            Item::Copy => "Copy",
            Item::Paste => "Paste",
            Item::Info => "Get Info",
            Item::Versions => "Previous versions\u{2026}", // QUARRYVERSIONS (B732)
            Item::ShowTrash => "Show Trash",
            Item::Restore => "Restore",
            Item::EmptyTrash => "",
        })
    }
}

const ITEMS: [Item; 13] = [Item::Open, Item::OpenWith, Item::Rename, Item::Delete, Item::DeletePerm, Item::NewFolder, Item::Copy, Item::Paste, Item::Info, Item::Versions, Item::ShowTrash, Item::Restore, Item::EmptyTrash];

/// TRASH (R75) — `Empty Trash` is a TWO-STEP (no yes/no alert exists; `login::open_alert` is OK-only): the
/// first press arms it (uptime ms + 1), a second within [`EMPTY_WINDOW_S`] empties — REMFAT F3: at least
/// [`ARM_MIN_MS`] after the first, by a pointer click or a fresh key-down ([`second_press`]).
static EMPTY_ARMED: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
const EMPTY_WINDOW_S: u64 = 5;
pub(super) fn session_end() {
    EMPTY_ARMED.store(0, Ordering::Relaxed);
}
/// TRASH (R75) — Shift+Delete = permanent. Quarry's key stream is bare bytes (no modifier), so whatever
/// owns the modifier state sets this (`ops::set_shift`); until wired, `D` (Shift+d) and the menu row do it.
static SHIFT_HELD: AtomicBool = AtomicBool::new(false);
pub fn set_shift(down: bool) {
    SHIFT_HELD.store(down, Ordering::Relaxed);
}
fn empty_armed() -> bool {
    let a = EMPTY_ARMED.load(Ordering::Relaxed);
    a != 0 && crate::arch::ms().saturating_sub(a - 1) <= ARM_WINDOW_MS
}

/// The open context menu: source-pixel origin.
struct Menu {
    x: usize,
    y: usize,
    /// F39MENUSCROLL (B1119): the page's first item, THE lit item and the pointer's last item — F39MENUKEYSONE (B1123):
    /// on THE menu key walker (`crystal::walk::Walk`, `rows` = the items, `fit` refreshed from `menu_fit` per key).
    walk: crate::video::crystal::walk::Walk,
}
static MENU: crate::sync::Mutex<Option<Menu>> = crate::sync::Mutex::new(None);
static MENU_UP: AtomicBool = AtomicBool::new(false);

#[derive(Clone)]
enum Target {
    Rename(String),
    NewFolder,
    /// ATTRCOLUMNS (B402): an attribute cell — `(path, key, int)`.
    Attr(String, String, bool),
}
struct Edit {
    buf: String,
    target: Target,
}
static EDIT: crate::sync::Mutex<Option<Edit>> = crate::sync::Mutex::new(None);

/// MENUS2 (B652): the OUTER sizes — the sheet's body (the widest label, `Empty Trash (NN items)`, at `INSET + PAD`
/// from each side, inside the item pill's inset) plus `sheet::BAND()` on the right and at the foot for the `elev.2`
/// shadow (MENUSCRAFT §2). The height carries the container's `DROP_PADY` above and below the items.
fn menu_w(g: &Geom) -> usize {
    use crate::video::crystal::sheet;
    22 * g.cell_w() + 2 * PAD() + 2 * sheet::INSET() + sheet::BAND()
}
fn menu_h(g: &Geom) -> usize {
    let (rows, more) = menu_fit(g); // QUARRYMENUFIT (B1107): the rows that fit, plus the more-row
    (rows + more as usize) * g.row_h() + 2 * crate::video::crystal::DROP_PADY() + crate::video::crystal::sheet::BAND()
}

/// QUARRYMENUFIT (rmbp-ledger B1107) — **the live fit rule**: `(rows, more)`, the items the menu shows and whether
/// one hairline `<n> more…` row closes it. Every item when the whole menu fits the window's height; else the slots
/// that fit less one, the last slot the more-row (it lights nothing; a press on it dismisses, like the band). The
/// ONE geometry every site reads (paint, hover, press, the open road, the probe) through [`menu_h`] / [`menu_body`];
/// `(0, _)` means nothing fits and the open road refuses. The menu never scrolls (BP-video-38: it is no pane); the
/// rows past the fit are a PAGE (F39MENUSCROLL B1119: `Menu.walk.first`, `crystal::walk::Walk::turned`).
fn menu_fit(g: &Geom) -> (usize, bool) {
    let rh = g.row_h().max(1);
    let cap = g.h.saturating_sub(2 * crate::video::crystal::DROP_PADY() + crate::video::crystal::sheet::BAND()) / rh;
    if cap >= ITEMS.len() { (ITEMS.len(), false) } else { (cap.saturating_sub(1), true) }
}

/// QUARRYMENUFIT (B1107) — the menu's height with EVERY item (the probe's fit leg sizes its short window under it).
fn menu_h_all(g: &Geom) -> usize {
    ITEMS.len() * g.row_h() + 2 * crate::video::crystal::DROP_PADY() + crate::video::crystal::sheet::BAND()
}

/// MENUS2 (B652) — the body of the menu at `(x, y)` (source px): `(bw, bh, pady)`. The band is outside it.
fn menu_body(g: &Geom) -> (usize, usize, usize) {
    let band = crate::video::crystal::sheet::BAND();
    (menu_w(g) - band, menu_h(g) - band, crate::video::crystal::DROP_PADY())
}

/// MENUS2 (B652) — the item under the pointer, or `None`: the system cursor read through the input path's one door
/// (`panel_info_nonblocking`, LOCKFIX), mapped by [`to_source`] (wm's `hit_test`/`info`, no Quarry lock taken), and
/// tested against the BODY less its padding — the band and the padding light nothing.
fn menu_hover(g: &Geom, x: usize, y: usize, first: usize) -> Option<usize> {
    let i = crate::video::panel_info_nonblocking()?;
    let (px, py) = crate::pal::cursor::pos(i.width as i32, i.height as i32);
    let (sx, sy) = to_source(px, py)?;
    let (bw, _, pady) = menu_body(g);
    if sx < x || sx >= x + bw || sy < y + pady {
        return None;
    }
    let k = (sy - y - pady) / g.row_h();
    let fit = menu_fit(g);
    let i = walk_at(first, fit).page() + k; // F39MENUSCROLL (B1119): the item on this page, absolute
    if k < fit.0 && i < ITEMS.len() { Some(i) } else { None } // QUARRYMENUFIT (B1107): the more-row lights nothing
}

/// MENUS2 (B652) — **Quarry's file-ops menu on the sheet** (MENUSCRAFT §9), painted IN Quarry's own surface `px`
/// (source px, stride `g.w`) at `(x, y)`: the band is `sheet::row` itself, row by row over the outer rect, with
/// `sheet::Under::own()` (the pixels beneath the band are Quarry's own, already in `px`, so the `elev.2` shadow blends
/// over the TRUE scene — MENUSCRAFT §4's exactness, where the owner holds the pixels) and all four corners round (a
/// context menu floats: dock `menu_box`'s call shape); then the hovered item's `sheet::pill`, the labels in
/// `text.primary` (`on_accent` on the pill), and `sheet::seal_row` over every row of the outer rect (no pure white:
/// MENU-UNDER). MENUBANDONE (rmbp-ledger B1112, the seat's ink ruling): ONE band painter — the sheet's ink (the
/// `elev.2` pair and, in Dark, the inner rim) is the house look; this menu keeps no shadow constants of its own.
fn menu_paint(px: &mut [u32], g: &Geom, x: usize, y: usize, first: usize, hover: Option<usize>) {
    use crate::video::crystal::sheet;
    let (w, h) = (menu_w(g), menu_h(g));
    let (bw, _, pady) = menu_body(g);
    let rh = g.row_h();
    if x + w > g.w || y + h > g.h || px.len() < g.w * g.h || bw <= 2 * sheet::INSET() {
        return;
    }
    {
        let under = sheet::Under::own(); // MENUBANDONE (B1112): the band through the sheet's one painter
        for j in 0..h {
            let o = (y + j) * g.w + x;
            sheet::row(&mut px[o..o + w], (x, y, w, h), j, &under, false);
        }
    }
    let (rows, more) = menu_fit(g); // QUARRYMENUFIT (B1107)
    let first = walk_at(first, (rows, more)).page(); // F39MENUSCROLL (B1119): the page; the sheet never moves
    for (i, it) in ITEMS.iter().enumerate().skip(first).take(rows) {
        let top = y + pady + (i - first) * rh;
        let hot = hover == Some(i);
        if hot {
            for r in top..top + rh {
                sheet::pill(&mut px[r * g.w + x..r * g.w + x + bw], bw, r - top, 0, rh);
            }
        }
        let ink = if hot { sheet::on_accent() } else { sheet::text_primary() };
        text(px, g, x + sheet::INSET() + PAD(), top + g.ts, it.label().as_bytes(), x + bw - sheet::INSET(), ink);
    }
    if more {
        let back = first + rows >= ITEMS.len(); // F39MENUSCROLL (B1119): the last page's row reads `<first> back…`
        more_row(px, g, x, y + pady + rows * rh, bw, back, if back { first } else { ITEMS.len() - first - rows }); // QUARRYMENUFIT (B1107): the hidden tail
    }
    for r in y..y + h {
        sheet::seal_row(&mut px[r * g.w + x..r * g.w + x + w]);
    }
}

/// MENUS2 (B652) — `tests menuscraft`'s `quarry_menu=` and `band_exact=` legs: `(menu ok, band exact)`. The live
/// painter ([`menu_paint`]) over a pure geometry (`geometry(px(1280), px(800))`: the logical 1280x800 desktop at the
/// live scale, MENUPROBESCALE B1100 — the menu sizes at that scale too), item 0 hovered, into two surfaces of
/// different fills (`surface.content`, then the accent). Menu ok: the body's centre is `surface.overlay`, the pill
/// sits inside the inset (accent at the body's right inner edge, the face outside the inset), no pure white in the
/// outer rect. Band exact: the band pixel beside the body is darker than its own fill in BOTH surfaces and differs
/// between them — the shadow blended over the true pixels beneath, not over an estimate — and (MENUBANDONE B1112) it
/// equals the same pixel of a reference `sheet::row` row over the same fill (`Under::own`, sealed): the band IS the
/// sheet's ink, so a second band painter reds it. The arithmetic at `(bw + 1, bh / 2)` (the straight edge, 6 quarter
/// px outside): the wide layer's peak x 0.282 (light 46 -> 13, dark 115 -> 32), the tight layer's x 0.043 (light
/// 31 -> 1, dark 77 -> 3), so the pixel is strictly darker than either fill and differs between them.
pub fn sheet_probe() -> (bool, bool) {
    use crate::video::crystal::sheet;
    // MENUPROBESCALE (B1100): the probe's panel at the LIVE scale — a physical 1280x800 at s2=4 is a 640-logical panel
    // (g.h 480) under a menu sized at scale 2 (504 tall), and both legs read BAD from the fit refusal (flight 39).
    let Some(g) = geometry(crate::ui::px(1280), crate::ui::px(800)) else {
        serial_println!("[menuscraft] quarry_probe declined surf=none menu=-");
        return (false, false);
    };
    let (w, h) = (menu_w(&g), menu_h(&g));
    let (bw, bh, pady) = menu_body(&g);
    if w > g.w || h > g.h {
        serial_println!("[menuscraft] quarry_probe declined surf={}x{} menu={}x{}", g.w, g.h, w, h); // MENUPROBESCALE (B1100)
        return (false, false);
    }
    let fills = [theme::surface_content() & 0x00FF_FFFF, theme::accent() & 0x00FF_FFFF];
    let luma = |c: u32| (((c >> 16) & 255) * 77 + ((c >> 8) & 255) * 150 + (c & 255) * 29) >> 8;
    let (mut menu_ok, mut darker) = (true, true);
    let mut band_px = [0u32; 2];
    for (k, &f) in fills.iter().enumerate() {
        let mut px = alloc::vec![f; g.w * g.h];
        menu_paint(&mut px, &g, 0, 0, 0, Some(0));
        let at = |x: usize, y: usize| px[y * g.w + x] & 0x00FF_FFFF;
        menu_ok &= at(bw / 2, bh / 2) == sheet::surface_overlay();
        menu_ok &= at(bw - sheet::INSET() - 2, pady + g.row_h() / 2) == sheet::accent_fill() && at(sheet::INSET() / 2, pady + g.row_h() / 2) != sheet::accent_fill();
        for r in 0..h {
            menu_ok &= !px[r * g.w..r * g.w + w].iter().any(|&c| c & 0x00FF_FFFF == theme::pure_white());
        }
        band_px[k] = at(bw + 1, bh / 2);
        darker &= luma(band_px[k]) < luma(f);
        let mut refrow = alloc::vec![f; w]; // MENUBANDONE (B1112): the sheet's own row over the same fill
        sheet::row(&mut refrow, (0, 0, w, h), bh / 2, &sheet::Under::own(), false);
        sheet::seal_row(&mut refrow);
        darker &= band_px[k] == refrow[bw + 1] & 0x00FF_FFFF;
    }
    menu_ok &= fit_probe(&g) && page_probe(&g); menu_ok &= a11y_probe(); // QUARRY-MENU-A11Y-WITNESS (B1132): the live menu's census leg (file tail), its verdict in quarry_menu= · QUARRYMENUFIT (B1107): the live fit rule, in a window shorter than the menu · F39MENUSCROLL (B1119): its second page
    (menu_ok, darker && band_px[0] != band_px[1])
}

/// Paint the menu and the edit field over the finished frame. Called at the end of `repaint_locked`.
pub fn paint_overlay(m: &Model, px: &mut [u32]) {
    let g = &m.geom;
    if let Some(e) = EDIT.lock().as_ref() {
        let li = g.list_pane().inner();
        let rh = g.row_h();
        let body_y = li.y + rh;
        let (y, label): (usize, &str) = match &e.target {
            Target::Rename(_) if m.list_sel >= m.list_scroll && m.list_sel < m.list_scroll + m.list_visible() => {
                (body_y + (m.list_sel - m.list_scroll) * rh, "")
            }
            Target::Rename(_) => (0, "Rename: "),
            Target::NewFolder => (0, "New folder: "),
            Target::Attr(..) if m.list_sel >= m.list_scroll && m.list_sel < m.list_scroll + m.list_visible() => {
                (body_y + (m.list_sel - m.list_scroll) * rh, "")
            }
            Target::Attr(..) => (0, ""),
        };
        let attr_label = match &e.target {
            Target::Attr(_, k, _) => alloc::format!("{}: ", k),
            _ => String::new(),
        };
        let label: &str = if attr_label.is_empty() { label } else { attr_label.as_str() };
        let (x, w) = if y == 0 { (0, g.w) } else { (li.x, li.w) };
        fill(px, g, x, y, w, rh, crate::video::theme::surface_content());
        keyline(px, g, Rect { x, y, w, h: rh }, theme::accent());
        let mut s: Vec<u8> = Vec::new();
        s.extend_from_slice(label.as_bytes());
        s.extend_from_slice(e.buf.as_bytes());
        s.push(b'_');
        text(px, g, x + PAD(), y + g.ts, &s, x + w, theme::text_primary());
    }
    let at = MENU.lock().as_ref().map(|mn| (mn.x, mn.y, mn.walk.first)); // MENUS2 (B652): the origin copied out, so the hover read below holds no Quarry UI lock
    if let Some((mx, my, first)) = at {
        let hov = menu_hover(g, mx, my, first);
        let lit = match MENU.lock().as_mut() { // F39MENUSCROLL (B1119): a pointer CROSSING writes the one sel; a still pointer leaves the keys' sel
            Some(mn) => { mn.walk.cross(hov); mn.walk.sel } // F39MENUKEYSONE (B1123): the crossing is `Walk::cross`
            None => None,
        };
        menu_paint(px, g, mx, my, first, lit); // MENUS2 (B652): the sheet (was a raised face, a keyline and flat rows)
    }
    super::getinfo::paint(m, px); // ATTRCOLUMNS (B402): the inspector
    super::openwith::paint(m, px); // FILETYPES (B423): Open With…
    super::attrcols::paint_menu(m, px); // ATTRCOLUMNS (B402): the header's Add column… menu
}

/// Panel point -> (source x, source y) inside Quarry's content, or None.
fn to_source(x: i32, y: i32) -> Option<(usize, usize)> {
    let id = WIN.load(Ordering::Relaxed);
    if id == wm::WIN_NONE {
        return None;
    }
    match wm::hit_test(x, y) {
        Some((w, _, _)) if w == id => {}
        _ => return None,
    }
    let info = wm::info(id)?;
    let scale = info.scale.max(1);
    if x < info.x as i32 || y < info.y as i32 {
        return None;
    }
    let (sx, sy) = ((x as usize - info.x) / scale, (y as usize - info.y) / scale);
    if sx >= info.w || sy >= info.h {
        return None;
    }
    Some((sx, sy))
}

/// The selected list entry as (absolute path, is_dir), and the cwd.
fn selection() -> Option<(String, String, bool)> {
    let guard = MODEL.lock();
    let m = guard.as_ref()?;
    let e = m.list.get(m.list_sel)?;
    Some((m.cwd.clone(), join(&m.cwd, &e.name), matches!(e.kind, NodeKind::Dir)))
}

fn cwd() -> Option<String> {
    MODEL.lock().as_ref().map(|m| m.cwd.clone())
}

/// Re-read the listing and (optionally) select `name`.
fn refresh(select: Option<&str>) {
    if let Some(m) = MODEL.lock().as_mut() {
        let c = m.cwd.clone();
        m.invalidate();
        m.show(&c);
        if let Some(n) = select {
            if let Some(i) = m.list.iter().position(|e| e.name.eq_ignore_ascii_case(n)) {
                m.list_sel = i;
            }
        }
        m.status = None;
        m.settle();
    }
}

/// READSIDE10 (SR10256): the Trash's records could not be read: the window's status line says so (never "no items").
pub(crate) fn trash_unread() {
    say(String::from("The Trash can't be read right now."));
}

pub(super) fn say(s: String) {
    if let Some(m) = MODEL.lock().as_mut() {
        m.status = Some(s);
    }
}

// ── the right-click ─────────────────────────────────────────────────────────────────────────────

/// A secondary press. Selects the row under the pointer and opens the menu there. Consumed when the
/// press landed in Quarry's content.
pub fn right_press(x: i32, y: i32) -> bool {
    let Some((sx, sy)) = to_source(x, y) else { return false };
    wm::focus_changed(OWNER);
    let fit: (usize, bool); // QUARRYMENUFIT (B1107): the open line's rows= / more= (set on the road that opens the menu)
    {
        let mut guard = MODEL.lock();
        let Some(m) = guard.as_mut() else { return true };
        let cols_hit = super::toolbar::view() == super::toolbar::View::Columns && super::millercols::right_select(m, sx, sy); if cols_hit && super::millercols::right_deferred() { drop(guard); repaint(); return true; } // RELISTREAD (B853): a row whose folder is still being read opens no menu (it arrives selected) · SMALLFIX4 (COLUMNSVIEW owed): the Columns view's panes, not the list geometry, take the right press
        let g = &m.geom;
        let li = g.list_pane().inner();
        let body_y = li.y + g.row_h();
        if super::attrcols::on_header(m, sx, sy) {
            // ATTRCOLUMNS (B402): the header's right-click is the column menu, not the file menu.
            super::attrcols::open_menu(m, sx, sy);
            drop(guard);
            repaint();
            return true;
        }
        if cols_hit {
            // SMALLFIX4: the pane under the pointer already took the selection (above, before `g` borrows the model).
        } else if sx >= li.x && sx < li.x + li.w && sy >= body_y {
            let i = m.list_scroll + (sy - body_y) / g.row_h();
            if i < m.list.len() {
                m.list_sel = i;
                m.focus = Pane::List;
            }
        }
        let (w, h) = (menu_w(g), menu_h(g));
        fit = menu_fit(g); // QUARRYMENUFIT (B1107)
        if fit.0 == 0 || w > g.w || h > g.h {
            serial_println!("[quarry] menu refused surf={}x{} menu={}x{}", g.w, g.h, w, h); // QUARRYMENUFIT (B1107): never a silent blank menu
            drop(guard);
            repaint();
            return true;
        }
        let mx = sx.min(g.w.saturating_sub(w));
        let my = sy.min(g.h.saturating_sub(h));
        MENU_DEL.store(del_kind(&super::dragdrop::selected_paths(m)), Ordering::Relaxed); // REMFAT (SR10272): the Delete row's label for THIS selection (lock order MODEL -> MARKS -> removable's MOUNTED, each a leaf)
        *MENU.lock() = Some(Menu { x: mx, y: my, walk: crate::video::crystal::walk::Walk::new(ITEMS.len(), fit) }); // F39MENUSCROLL (B1119): page 0, nothing lit
        MENU_UP.store(true, Ordering::Release);
    }
    serial_println!("[quarry] menu open at=({},{}) rows={}/{} more={}", sx, sy, fit.0, ITEMS.len(), fit.1 as u8); // QUARRYMENUFIT (B1107): rows= more=
    repaint();
    true
}

/// A primary press while the menu is up: pick an item (consumed) or dismiss (falls through).
pub fn menu_press(x: i32, y: i32) -> bool {
    if super::attrcols::menu_up() {
        let hit = to_source(x, y);
        super::attrcols::menu_press_at(hit);
        return hit.is_some();
    }
    if super::openwith::is_up() {
        // FILETYPES (B423): a press while Open With… is up picks a registrant or dismisses the list.
        let hit = to_source(x, y);
        let act = match MODEL.lock().as_ref() {
            Some(m) => super::openwith::press(hit, &m.geom),
            None => { super::openwith::dismiss(); Act::None }
        };
        run_act(act);
        repaint();
        return hit.is_some();
    }
    if super::getinfo::is_up() {
        // ATTRCOLUMNS (B402): any press dismisses the inspector; one inside Quarry is consumed by it.
        // QUARRYVERSIONS (B732): except a press on a version row's Restore or Open, which runs it (the hit is read
        // under MODEL then the panel leaf, `paint`'s order; the verb runs with neither held).
        let hit = to_source(x, y);
        let pick = match (hit, MODEL.lock().as_ref()) {
            (Some(h), Some(m)) => super::getinfo::version_hit(&m.geom, h),
            _ => None,
        };
        match pick {
            Some((path, seq, restore)) => version_press(&path, seq, restore),
            None => super::getinfo::dismiss(),
        }
        repaint();
        return hit.is_some();
    }
    if !MENU_UP.load(Ordering::Acquire) {
        return false;
    }
    let peek = MENU.lock().as_ref().map(|mn| (mn.x, mn.y, mn.walk.first)); // F39MENUSCROLL (B1119): peeked, not taken — the more-row turns the page and the menu stays
    let Some((mx, my, first)) = peek else { MENU_UP.store(false, Ordering::Release); return false };
    let hit = to_source(x, y);
    let mut picked = None;
    let origin = (mx, my);
    if let Some((sx, sy)) = hit {
        let (bw, rh, pady, fit) = match MODEL.lock().as_ref() {
            Some(m) => { let (bw, _, pady) = menu_body(&m.geom); (bw, m.geom.row_h().max(1), pady, menu_fit(&m.geom)) } // MENUS2 (B652): the BODY less its padding — a press on the band dismisses (MENUSCRAFT §2)
            None => { *MENU.lock() = None; MENU_UP.store(false, Ordering::Release); return true }
        };
        if sx >= mx && sx < mx + bw && sy >= my + pady {
            let k = (sy - my - pady) / rh;
            let i = walk_at(first, fit).page() + k;
            if fit.1 && k == fit.0 { // F39MENUSCROLL (B1119): a press on the more-row turns the page (was: dismiss)
                page_go(fit, false, "press");
                repaint();
                return true;
            }
            if k < fit.0 && i < ITEMS.len() { // QUARRYMENUFIT (B1107): the page's rows only
                picked = Some(ITEMS[i]);
            }
        }
    }
    *MENU.lock() = None; // the menu goes on every other press (an item, the band, outside)
    MENU_UP.store(false, Ordering::Release);
    PICK_POINTER.store(true, Ordering::Relaxed); PICK_MENU_KEY.store(false, Ordering::Relaxed); // REMFAT F3: a pointer click is a fresh press
    menu_pick(picked, origin); // F39MENUSCROLL (B1119): the one pick tail, Return's too
    hit.is_some()
}

fn run_item(it: Item) {
    let sel = selection();
    match it {
        Item::Open => {
            let act = {
                let mut guard = MODEL.lock();
                match guard.as_mut() {
                    Some(m) => {
                        let i = m.list_sel;
                        let a = m.activate_row(i);
                        m.settle();
                        a
                    }
                    None => Act::None,
                }
            };
            serial_println!("[quarry] op=open src={} dst=- ok=1 reason=-", sel.as_ref().map(|s| s.1.as_str()).unwrap_or("-"));
            run_act(act);
        }
        Item::Rename => start_rename(),
        Item::NewFolder => start_new_folder(),
        Item::Delete => do_delete_item(), // REMFAT (SR10272): a card's items go to the two-press immediate delete; everything else to the Trash
        Item::DeletePerm => do_delete(),
        Item::ShowTrash => do_show_trash(),
        Item::Restore => do_restore(),
        Item::EmptyTrash => do_empty_trash(),
        Item::Copy => do_copy(),
        Item::Paste => do_paste(),
        Item::Info => do_info(),
        Item::Versions => do_versions(), // QUARRYVERSIONS (B732)
        Item::OpenWith => {} // FILETYPES (B423): taken in `menu_press` (it needs the menu's origin)
    }
    repaint();
}

fn start_rename() {
    let Some((_, path, _)) = selection() else { return };
    if let Err(why) = ns_check(&path, false) {
        log_op("rename", &path, "-", &Err(why.clone()));
        refuse_notice(&why);
        return;
    }
    *EDIT.lock() = Some(Edit { buf: leaf(&path), target: Target::Rename(path) });
}

fn start_new_folder() {
    let Some(c) = cwd() else { return };
    if let Err(why) = ns_check(&c, true) {
        log_op("mkdir", &c, "-", &Err(why.clone()));
        refuse_notice(&why);
        return;
    }
    *EDIT.lock() = Some(Edit { buf: String::new(), target: Target::NewFolder });
}

fn do_delete() {
    let paths = match MODEL.lock().as_ref() {
        Some(m) => super::dragdrop::selected_paths(m),
        None => return,
    };
    if perm_takes_card_road(&paths) {
        return do_delete_card(paths); // REMFAT F1: Delete Permanently, Shift+Delete and `D` on a card take the same two presses, never one
    }
    let Some((_, path, _)) = selection() else { return };
    let r = op_delete(&path);
    log_op("delete", &path, "-", &r);
    if let Err(e) = &r {
        not_done(&NOT_CHANGED, &path, e, false);
    }
    refresh(None);
}

/// TRASH (R75): Delete = move to `.Trash` (index line appended). TRASHTOAST (B747): the verb carries the selection
/// (the DRAGDROP2 marks plus the selected row, `dragdrop::selected_paths`) inside ONE undo batch: one journal entry,
/// one `Undo` toast; a single row is the classic entry, toast and status line.
fn do_trash() {
    let paths = match MODEL.lock().as_ref() {
        Some(m) => super::dragdrop::selected_paths(m),
        None => return,
    };
    if paths.is_empty() {
        return;
    }
    let o = trash_paths(&paths); // REMFAT (SR10272): the body, one undo batch; card items are refused and kept
    let (moved, refused) = (o.moved.clone(), o.other.clone());
    if !moved.is_empty() {
        super::dragdrop::marks_clear();
    }
    let on_card = o.card + o.card_roots;
    let notice = trash_notice(&o); // REMFAT F4, C3, C6: every kind left in place is said, true for the card as it is
    if !notice.is_empty() {
        refuse_notice(&notice);
    }
    let mut line = match moved.len() {
        0 => String::new(),
        1 => alloc::format!("moved to Trash as {}", moved[0]),
        k => alloc::format!("moved {} items to Trash", k),
    };
    if let Some((p, e)) = &refused {
        if on_card == 0 {
            not_done(&NOT_TRASHED, p, e, true); // QUARRYPRINCIPAL C6 (SR10298): the notice names the item and why
        }
        let one = says(&NOT_TRASHED, &leaf(p), clause(e));
        line = if line.is_empty() { one } else { alloc::format!("{}; {}", line, one) }; // REMFAT C6
    }
    if line.is_empty() && on_card > 0 {
        line = String::from("nothing moved to Trash");
    }
    match on_card {
        0 if line.is_empty() => {}
        0 => say(line),
        1 => say(alloc::format!("{}; 1 on the card was not deleted", line)), // REMFAT F4
        n => say(alloc::format!("{}; {} on the card were not deleted", line, n)),
    }
    refresh(None);
}

fn do_show_trash() {
    let td = crate::fs::trash::trash_dir();
    if !mt().is_ok_and(|t| t.stat(&td).is_ok()) {
        refuse_notice("the Trash is empty (nothing has been trashed yet)");
        return;
    }
    if let Some(m) = MODEL.lock().as_mut() {
        m.invalidate();
        m.show(&td);
        m.status = None;
        m.settle();
    }
}

/// Restore the selected Trash row to its original path (refused, with a NOTICE, if the folder is gone).
fn do_restore() {
    let Some((c, path, _)) = selection() else { return };
    if !starts_ci(&c, &crate::fs::trash::trash_dir()) {
        refuse_notice("Restore works on a row inside the Trash (use Show Trash)");
        return;
    }
    match crate::video::quarry::undo::restore(&leaf(&path)) {
        Ok(p) => say(alloc::format!("restored {}", p)),
        Err(e) => not_done(&pathauth_core::NOT_RESTORED, &path, &e, true),
    }
    refresh(None);
}

/// Two-step Empty: the first press arms (a NOTICE says so), a second within 5 s empties.
fn do_empty_trash() {
    if empty_armed() {
        if let Err(why) = second_press(EMPTY_ARMED.load(Ordering::Relaxed) - 1, press_repeat(&LIVE), crate::arch::ms()) {
            serial_println!("[quarry] empty-trash ignored reason={}", why); // REMFAT F3: too soon, or a held key's repeat
            say(String::from(ignored_line(why)));
            return;
        }
        EMPTY_ARMED.store(0, Ordering::Relaxed);
        match crate::fs::trash::empty() {
            Ok(n) => say(alloc::format!("emptied the Trash ({} items)", n)),
            Err(e) => {
                refuse_notice(crate::fs::trash::empty_words(&e)); // READSIDE10 (SR10256)
                say(alloc::format!("empty refused ({})", e));
            }
        }
        refresh(None);
    } else {
        // READSIDE10 (SR10256): a Trash that cannot be read is not offered for emptying.
        let Ok(items) = crate::fs::trash::count() else {
            refuse_notice(crate::fs::trash::UNREADABLE_WORDS);
            trash_unread();
            return;
        };
        EMPTY_ARMED.store(crate::arch::ms() + 1, Ordering::Relaxed);
        let msg = alloc::format!("Empty Trash again within {} s to delete {} items for good", EMPTY_WINDOW_S, items);
        #[cfg(feature = "login")]
        let _ = crate::video::dialog::notice(b"Trash", msg.as_bytes()); // DIALOG2 (B404): THE router — sorted error -> dialog, information -> toast
        say(msg);
    }
}

fn do_copy() {
    let Some((_, path, _)) = selection() else { return };
    let r = ns_check(&path, true);
    log_op("copy", &path, "clipboard", &r);
    match r {
        Ok(()) if crate::video::clipboard::set_file_ref(&path) => { // SMALLFIX4 (F13): the ONE clipboard, typed file-ref
            say(alloc::format!("copied {}", leaf(&path)));
        }
        Ok(()) => {
            log_op("copy", &path, "clipboard", &Err(String::from("clipboard-refused")));
            say(String::from("copy refused (clipboard)"));
        }
        Err(why) => refuse_notice(&why),
    }
}

fn do_paste() {
    let Some(src) = crate::video::clipboard::get_file_ref() else { // SMALLFIX4 (F13)
        log_op("paste", "-", "-", &Err(String::from("clipboard-empty")));
        say(String::from("nothing to paste"));
        return;
    };
    let Some(c) = cwd() else { return };
    let r = crate::video::quarry::undo::copy(&src, &c);
    let (dst, res) = match r {
        Ok(d) => (d, Ok(())),
        Err(e) => (c.clone(), Err(e)),
    };
    log_op("paste", &src, &dst, &res);
    if let Err(e) = &res {
        not_done(&NOT_COPIED, &c, e, false);
        refresh(None);
    } else {
        refresh(Some(&leaf(&dst)));
    }
}

fn do_info() {
    let Some((c, path, _)) = selection() else { return };
    super::getinfo::open(&path); // ATTRCOLUMNS (B402): Get Info — every attribute, typed, with its change time
    let Ok(t) = mt() else { return };
    let (kind, size) = match t.stat(&path) {
        Ok(st) => (if matches!(st.kind, NodeKind::Dir) { "folder" } else { "file" }, st.size),
        Err(e) => {
            log_op("info", &path, "-", &Err(err_s(e)));
            return;
        }
    };
    let when = MODEL
        .lock()
        .as_ref()
        .and_then(|m| m.list.iter().find(|e| join(&c, &e.name) == path).map(|e| mtime_field(e.mtime.as_ref())))
        .unwrap_or_default();
    let owner = match t.volume_name(&path).as_deref() {
        Ok("native") => alloc::format!("{} (native ACL)", session_user().unwrap_or_else(|| String::from("public"))),
        Ok(_) => alloc::format!("{} (volume ACL, no per-file owner)", session_user().unwrap_or_else(|| String::from("volume"))),
        Err(_) => String::from("unknown"),
    };
    let l1 = alloc::format!("{} {} bytes, modified {}", kind, size, when.trim());
    let l2 = alloc::format!("owner: {}", owner);
    serial_println!("[quarry] op=info src={} dst=- ok=1 reason=- size={} owner={}", path, size, owner);
    let mut body = String::new();
    body.push_str(&l1);
    body.push('\n');
    body.push_str(&l2);
    // SETTINGSFILES (B407, R98): a settings file's Show Info lists its keys and when it auto-saved (ATTRCOLUMNS'
    // Get Info inspector joins `settingsfiles::info_lines` at the merge).
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    for l in crate::video::settingsfiles::info_lines(&path) {
        body.push('\n');
        body.push_str(&l);
    }
    #[cfg(feature = "login")]
    let _ = crate::video::dialog::notice(leaf(&path).as_bytes(), body.as_bytes()); // DIALOG2 (B404): THE router — sorted error -> dialog, information -> toast
    say(l1);
}

// ── keyboard ────────────────────────────────────────────────────────────────────────────────────

/// `tests glassauth` (test images only): who an attribute edit is made as.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub(crate) fn attr_editor() -> Option<String> {
    crate::fs::pathauth::Actor::person().ok().map(|a| String::from(a.who()))
}

fn commit_edit() {
    let Some(e) = EDIT.lock().take() else { return };
    match e.target {
        Target::Attr(path, key, int) => {
            // QUARRYPRINCIPAL C1, C3 (SR10298): as the person's full principal. The bare name went to the volume before,
            // and an account named `kernel` wrote with the kernel's authority.
            let r = match crate::fs::pathauth::Actor::person() {
                Ok(a) => super::attrcols::commit(&a, &path, &key, &e.buf, int),
                Err(w) => Err(String::from(w.clause())),
            };
            if let Err(why) = r {
                say(alloc::format!("{}: {}.", pathauth_core::ATTR_NOT_CHANGED, clause(&why)));
            }
        }
        Target::Rename(src) => {
            let dst = join(&parent(&src), e.buf.trim());
            let r = crate::video::quarry::undo::rename(&src, &dst);
            log_op("rename", &src, &dst, &r);
            if let Err(why) = &r {
                not_done(&NOT_CHANGED, &src, why, false);
                refresh(None);
            } else {
                refresh(Some(&leaf(&dst)));
            }
        }
        Target::NewFolder => {
            let c = cwd().unwrap_or_default();
            let dst = join(&c, e.buf.trim());
            let r = crate::video::quarry::undo::mkdir(&dst);
            log_op("mkdir", "-", &dst, &r);
            if let Err(why) = &r {
                not_done(&NOT_CHANGED, &c, why, false);
                refresh(None);
            } else {
                refresh(Some(&leaf(&dst)));
            }
        }
    }
}

/// Keys asked BEFORE `key_route`'s own table, with Quarry focused and on the glass. `true` = consumed.
/// While the edit field is up it takes everything (Enter commits, Esc cancels); otherwise Delete (0x7F),
/// `e` (rename — F2 is BRIGHTKEYS' and never arrives as a byte), `n` (new folder).
pub fn key_pre(c: u8) -> bool {
    if EDIT.lock().is_some() {
        match c {
            b'\r' | b'\n' => commit_edit(),
            0x1B => {
                *EDIT.lock() = None;
            }
            0x08 | 0x7F => {
                if let Some(e) = EDIT.lock().as_mut() {
                    e.buf.pop();
                }
            }
            0x20..=0x7E => {
                if let Some(e) = EDIT.lock().as_mut() {
                    if e.buf.len() < 100 {
                        e.buf.push(c as char);
                    }
                }
            }
            _ => {}
        }
        repaint();
        return true;
    }
    if c == 0x1B && (super::getinfo::is_up() || super::attrcols::menu_up()) {
        super::getinfo::dismiss();
        super::attrcols::menu_press_at(None);
        repaint();
        return true;
    }
    if MENU_UP.load(Ordering::Acquire) && menu_key(c) { // F39MENUSCROLL (B1119): Up/Down/PgUp/PgDn/Return walk the menu; Escape dismisses (the arm that stood here)
        repaint();
        return true;
    }
    let list_focus = MODEL.lock().as_ref().map(|m| m.focus == Pane::List).unwrap_or(false);
    if !list_focus {
        return false;
    }
    PICK_POINTER.store(false, Ordering::Relaxed); PICK_MENU_KEY.store(false, Ordering::Relaxed); // REMFAT F3: a key, so a second press must be a fresh key-down
    match c {
        0x7F if SHIFT_HELD.load(Ordering::Relaxed) => do_delete(),
        0x7F => do_trash(),
        b'D' => do_delete(),
        b'e' | b'E' => start_rename(),
        b'n' | b'N' => start_new_folder(),
        b'i' | b'I' => do_info(), // ATTRCOLUMNS (B402): Get Info
        _ => return false,
    }
    repaint();
    true
}

/// Cmd/Ctrl-C and -V (`Action::Copy` / `Action::Paste`) inside Quarry: the clipboard carries a PATH.
pub fn action(a: crate::video::keymap::Action) -> bool {
    use crate::video::keymap::Action;
    match a {
        Action::Copy => do_copy(),
        Action::Paste => do_paste(),
        Action::GetInfo => do_info(), Action::Undo => { let _ = crate::video::quarry::undo::undo(); } Action::Redo => { let _ = crate::video::quarry::undo::redo(); } // ATTRCOLUMNS (B402): Cmd-I. UNDOKEYS (B743): ⌘Z / ⌘⇧Z, the journal's two verbs (the Edit menu's rows call the same pair)
        _ => return false,
    }
    repaint();
    true
}

// ── the fixture ─────────────────────────────────────────────────────────────────────────────────

fn listed(t: &Actor, dir: &str, name: &str) -> Option<u64> {
    t.read_dir(dir).ok()?.into_iter().find(|e| e.name.eq_ignore_ascii_case(name)).map(|e| e.size)
}

/// `:: QUARRYOPS: ops=[mkdir,rename,copy,delete] ok= refused= -> PASS ::` — runs the four ops on a
/// scratch folder under the user's home and VERIFIES BY LISTING; two refusals (outside the namespace,
/// the home itself) prove the DIRNS rule.
pub fn selftest() {
    let t = Actor::kernel();
    let base = home_base();
    if !exists(&t, &base) {
        let _ = t.create(&base, NodeKind::Dir);
    }
    // FIXTURESAFE (SR10275): the scratch folder is the fixture's own, made fresh by an exclusive create; a folder of
    // that name already there (the person's, or one a stopped run left) SKIPs and is left as it is, never deleted.
    let ft = crate::shell::vfs_mount_table();
    let fx = match crate::fs::fixture::Fx::open(&ft, &base, "QOPSTMP") {
        Ok(f) => f,
        Err(why) => {
            serial_println!(":: QUARRYOPS: ops=[mkdir,rename,copy,delete] base={} -> SKIP reason={} ::", base, why);
            return;
        }
    };
    let scratch = String::from(fx.dir());
    let (mut ok, mut refused) = (0u32, 0u32);
    // mkdir
    let sub = join(&scratch, "SUBDIR");
    let mk = op_mkdir(&sub);
    log_op("mkdir", "-", &sub, &mk);
    if let Err(e) = &mk {
        let _ = fx.close(&ft);
        serial_println!(":: QUARRYOPS: ops=[mkdir,rename,copy,delete] base={} reason={} -> SKIP ::", base, e);
        return;
    }
    if listed(&t, &scratch, "SUBDIR").is_some() {
        ok += 1;
    }
    // rename (long name: the LFN round trip)
    let a = join(&scratch, "A.TXT");
    let long = "quarry long name file.txt";
    let _ = t.create(&a, NodeKind::File).and_then(|_| t.write(&a, 0, b"hello"));
    let dst = join(&scratch, long);
    let rn = op_rename(&a, &dst);
    log_op("rename", &a, &dst, &rn);
    let rn_ok = rn.is_ok() && listed(&t, &scratch, long) == Some(5) && listed(&t, &scratch, "A.TXT").is_none();
    if rn_ok {
        ok += 1;
    }
    // copy (paste into SUBDIR) and compare the bytes
    let cp = op_copy(&dst, &sub);
    log_op("copy", &dst, &sub, &cp.clone().map(|_| ()));
    let cp_ok = match &cp {
        Ok(p) => listed(&t, &sub, &leaf(p)) == Some(5) && t.read(p, 0, 16).map(|b| b == b"hello").unwrap_or(false),
        Err(_) => false,
    };
    if cp_ok {
        ok += 1;
    }
    // delete (tree) and confirm absence from the parent listing: the tree is the fixture's own folder and what it made
    let dl = op_delete(&scratch);
    log_op("delete", &scratch, "-", &dl);
    if dl.is_ok() && listed(&t, &base, "QOPSTMP").is_none() {
        ok += 1;
    }
    let _ = fx.close(&ft); // a no-op when the delete leg removed the folder; otherwise it removes it only if empty
    // the refusals
    if ns_check("/var/tmp/QOPS.TXT", true).is_err() { // SMALLFIX3 (B416): outside the home, off the sacred boot FAT (R99) — a namespace refusal, never a write
        refused += 1;
    }
    // FIXTURESAFE (SR10275): the home's delete refusal is asked of the same guard `op_delete` runs first (`ns_check`),
    // never by sending the delete: a guard that regressed would otherwise delete the person's whole home.
    if ns_check(&base, false).is_err() {
        refused += 1;
    }
    serial_println!("[quarryops] lfn_rename={} copy_bytes={}", rn_ok, cp_ok);
    let pass = ok == 4 && refused == 2;
    serial_println!(":: QUARRYOPS: ops=[mkdir,rename,copy,delete] ok={} refused={} -> {} ::", ok, refused, if pass { "PASS" } else { "FAIL" });
}

// ── ATTRCOLUMNS (B402): the edit field over an attribute cell ───────────────────────────────────

/// Open the edit field on an attribute cell (the caller may hold `MODEL`: this takes only the edit leaf).
pub(super) fn begin_attr_edit(path: String, key: String, buf: String, int: bool) {
    *EDIT.lock() = Some(Edit { buf, target: Target::Attr(path, key, int) });
}

/// `tests glassauth` (test images only): Return pressed in the attribute edit field of `path`.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub(crate) fn glasswit_attr_edit(path: &str, key: &str, value: &str) {
    begin_attr_edit(String::from(path), String::from(key), String::from(value), false);
    commit_edit();
}

/// A double-click cancels an attribute edit its first press opened.
pub(super) fn cancel_attr_edit() {
    let mut e = EDIT.lock();
    if matches!(e.as_ref().map(|x| &x.target), Some(Target::Attr(..))) {
        *e = None;
    }
}

/// QUARRYLIVE (B494): the folder every op is confined to, for `tests quarrylive`'s scratch folder.
pub(super) fn home_dir() -> String {
    home_base()
}

// KEYCHARS (rmbp-ledger B718) — TAIL-APPENDED. The edit field takes a layout CHARACTER (`pal::Event::Char`, at or above
// U+0080) the way `key_pre` takes a printable byte: into the open field, the same 100-byte bound, then a repaint.

/// One typed character into the open edit field (rename, new folder, attribute cell); `false` when no field is open
/// (the character is not Quarry's). The body `tests keychars` drives is [`edit_char`].
pub fn key_char(ch: char) -> bool {
    let took = edit_char(ch);
    if took {
        repaint();
    }
    took
}

/// [`key_char`] without the repaint: push `ch` into the open field.
fn edit_char(ch: char) -> bool {
    match EDIT.lock().as_mut() {
        Some(e) => {
            if e.buf.len() + ch.len_utf8() <= 100 {
                e.buf.push(ch);
            }
            true
        }
        None => false,
    }
}

/// KEYCHARS fixture: type `chars` into a SCRATCH rename field through [`edit_char`] and hand back what it holds; the
/// field is closed again. `None` while a person has a field open (it is theirs; nothing is touched).
pub fn key_char_fixture(chars: &[char]) -> Option<String> {
    {
        let mut g = EDIT.lock();
        if g.is_some() {
            return None;
        }
        *g = Some(Edit { buf: String::new(), target: Target::Rename(String::from("/keychars")) });
    }
    for &c in chars {
        let _ = edit_char(c);
    }
    EDIT.lock().take().map(|e| e.buf)
}

// ── QUARRYVERSIONS (rmbp-ledger B732): 'Previous versions…' — the face of FILEVERSIONS (B714) ──────────────────────
//
// BP-bar-14 / BP-storage-24: an overwrite is never the only copy, and the user reaches the copies from the file. The
// menu row (`Item::Versions`, after Get Info) opens the inspector (`getinfo::open_versions`) on one row per version,
// newest first: the date it was replaced (`clock::locale::fmt_stamp`), its size, Restore and Open. A folder has no
// list (the row says so and opens nothing); a file with none says 'No previous versions'.
//
// * The path: Quarry holds MOUNT-TABLE paths; the three seams (`fs::unafs::{versions, read_version,
//   restore_version}`) take the NATIVE volume's. [`native_path`] asks the table which backend claims the path (the
//   ROOTDISK alias `/volumes/UnaOS/…` included) and lifts the remainder to the volume through the backend's own
//   `on_volume` — the one mount-space → volume-space definition; a non-native volume (FAT, a stick) keeps none.
// * Restore ([`op_restore_version`]) names the version by its `seq` (the ring's index shifts under a later write),
//   is confined to the home (DIRNS, as every op), and is ITSELF a versioned write — the crate keeps the current
//   contents as the newest version — so it is undone by restoring that version: no undo-journal entry is pushed
//   (UNDOMOVE's journal is the namespace's; this changes no name). It bypasses the VFS write dispatch, so it bumps
//   the namespace generation itself (the size a listing prints changed), refreshes the folder, re-lists, and toasts
//   'Restored the version from <date>'.
// * Open ([`op_open_version`]) reads the version whole and writes it to `<home>/.Trash/.versions/<stem> (version
//   <seq>)<.ext>` — the extension kept so the type and opener route as the file's — then hands that path to the ONE
//   opener dispatch. Why there: BP-bar-14 allows no hidden folder under the home but `.Trash`; a copy is not the
//   user's document, so it must not land in the folder they are looking at; and Empty Trash removes it (trash_core
//   lists only stamped/indexed objects, so the scratch never shows as a Trash item, but `empty` deletes everything).
//
// Wire: `[quarry] versions path=<p> native=<p|-> listed=<n>`, `[quarry] op=version-restore src=<p> dst=seq<k> ok=
// reason=`, `[quarry] version restored path=<p> seq=<k> from=<date>`, `[quarry] op=version-open src=<p> dst=<tmp> ok=
// reason=`.

/// QUARRYVERSIONS (B732): the native volume's path for the mount-table `path`, or `None` when another volume claims it.
pub fn native_path(path: &str) -> Option<String> {
    mt().ok()?.native_path(path)
}

/// QVBAR: the reasons a version row is greyed and its Restore toasted — the crate's two named refusals.
/// VERSIONSCOMPAT (SR154): the root carries a ROCOMPAT bit this build does not know; the mount is read-only.
pub const REFUSED_READONLY: &str = pathauth_core::WHY_VERSION_READONLY;
/// Crawl B's restore guard: a block the version names lost its references (an older `fsck --repair`), so the
/// restore could point the file at blocks handed out again.
pub const REFUSED_CORRUPT: &str = pathauth_core::WHY_VERSION_DAMAGED;
/// Any other refusal (the old text; the row is not greyed).
const REFUSED_OTHER: &str = pathauth_core::WHY_VERSION_REFUSED;

/// QVBAR: the ONE classifier — which crate error greys the row, and what the toast says (`None`: not a refusal of
/// the version itself).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn restore_refusal(e: &::unafs::fs::FileSystemError) -> Option<&'static str> {
    use ::unafs::fs::FileSystemError as E;
    match e {
        E::ReadOnly(_) => Some(REFUSED_READONLY),
        E::CorruptVolume(_) => Some(REFUSED_CORRUPT),
        _ => None,
    }
}

/// QVBAR: a refusal known before any press — the native mount of `path` is read-only (VERSIONSCOMPAT), so every
/// row's Restore is refused; `getinfo::open_versions` greys them all before the first paint. (The CorruptVolume
/// guard is the crate's private check: that row greys at its first refused Restore.)
pub fn restore_refused_now(path: &str) -> Option<&'static str> {
    let _np = native_path(path)?;
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    if crate::fs::unafs::with_unafs_read(|fs| fs.read_only()).ok() == Some(true) {
        return Some(REFUSED_READONLY);
    }
    None
}

/// QVBAR: a greyed Restore's toast (TOASTCAP's card, BP-video-17 — never a second dialog) and its status line.
fn refused_toast(path: &str, seq: u64, why: &str) {
    serial_println!("[quarry] version refused path={} seq={} greyed=1 reason={}", path, seq, why);
    let _ = crate::video::postbox::post_full(b"Quarry", pathauth_core::VERSION_KEPT.as_bytes(), alloc::format!("{}.", why).as_bytes(), b"", crate::video::postbox::ACT_NONE, &[]);
    say(alloc::format!("{}: {}.", pathauth_core::VERSION_NOT_RESTORED, why));
}

/// QUARRYVERSIONS (B732): the versions of the file at `path`, newest first, as `(seq, replaced-at unix s, size)`.
pub fn version_rows(path: &str) -> Result<Vec<(u64, u64, u64)>, &'static str> {
    let a = Actor::person().map_err(|w| w.clause())?;
    a.versions(path).map_err(|e| match e {
        VfsError::Unsupported => "this volume keeps none",
        e => a.why(path, &e),
    })
}

/// The date a person reads for a version.
pub fn version_date(unix: u64) -> String {
    if unix == 0 { String::from("an unknown date") } else { crate::clock::locale::fmt_stamp(crate::clock::locale::Painter::Quarry, unix) }
}

/// The version is found, asked for and put back in one hold of the volume (`unafs::restore_version_as`).
fn restore_as(a: &Actor, path: &str, seq: u64) -> Result<u64, String> {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    return a.restore_version(path, seq).map_err(|e| match e {
        crate::fs::unafs::RestoreErr::Vfs(VfsError::Unsupported) => String::from(pathauth_core::WHY_NO_VERSIONS),
        crate::fs::unafs::RestoreErr::Vfs(e) => String::from(a.why(path, &e)),
        crate::fs::unafs::RestoreErr::Gone => String::from(pathauth_core::WHY_VERSION_GONE),
        crate::fs::unafs::RestoreErr::Fs(e) => String::from(restore_refusal(&e).unwrap_or(REFUSED_OTHER)),
    });
    #[allow(unreachable_code)]
    {
        let _ = (a, path, seq);
        Err(String::from(REFUSED_OTHER))
    }
}

/// QUARRYVERSIONS (B732): make the version stamped `seq` the contents of `path` again. Returns its replaced-at time.
pub fn op_restore_version(path: &str, seq: u64) -> Result<u64, String> {
    ns_check(path, false)?;
    let when = restore_as(&mt()?, path, seq)?;
    let _ = crate::fs::ns_bump(Ok::<(), ()>(())); // the bytes changed behind the VFS write dispatch: a listing change
    Ok(when)
}

/// QUARRYVERSIONS (B732): the scratch folder an opened version is written to (BP-bar-14: under `.Trash`, the one hidden folder).
pub fn versions_scratch() -> String {
    join(&crate::fs::trash::trash_dir(), ".versions")
}

/// QUARRYVERSIONS (B732): write the version stamped `seq` of `path` to the scratch folder; returns the copy's path.
pub fn op_open_version(path: &str, seq: u64) -> Result<String, String> {
    ns_check(path, false)?;
    let t = mt()?;
    let bytes = t.read_version(path, seq).map_err(|e| match e {
        VfsError::Unsupported => String::from(pathauth_core::WHY_NO_VERSIONS),
        VfsError::NoSuchPath => String::from(pathauth_core::WHY_VERSION_GONE),
        e => String::from(t.why(path, &e)),
    })?;
    let (td, dir) = (crate::fs::trash::trash_dir(), versions_scratch());
    for d in [&td, &dir] {
        if !exists(&t, d) {
            t.create(d, NodeKind::Dir).map_err(err_s)?;
        }
    }
    let name = leaf(path);
    let copy = match name.rfind('.') {
        Some(i) if i > 0 => alloc::format!("{} (version {}){}", &name[..i], seq, &name[i..]),
        _ => alloc::format!("{} (version {})", name, seq),
    };
    let dst = join(&dir, &copy);
    t.put_store_atomic(&dst, &bytes).map_err(err_s)?; // VFSPUTSWEEP (B983)
    Ok(dst)
}

/// The menu row: open the version list for the selected FILE (a folder has none: M2).
fn do_versions() {
    let Some((_, path, is_dir)) = selection() else { return };
    if is_dir {
        log_op("versions", &path, "-", &Err(String::from("folder")));
        say(String::from("a folder keeps no previous versions"));
        return;
    }
    super::getinfo::open_versions(&path);
}

/// QUARRYVERSIONS (B732): a version row's button — what the inspector's press runs (and `tests fileversions` drives).
/// Restore: the restore, the folder refreshed, the list re-read, the toast. Open: the copy, then the opener.
pub fn version_press(path: &str, seq: u64, restore: bool) {
    let tag = alloc::format!("seq{}", seq);
    if restore {
        if let Some(why) = super::getinfo::version_refused(seq) {
            // QVBAR: a greyed row's Restore is not run again — the reason is said.
            log_op("version-restore", path, &tag, &Err(String::from(why)));
            refused_toast(path, seq, why);
            return;
        }
        let r = op_restore_version(path, seq);
        log_op("version-restore", path, &tag, &r.clone().map(|_| ()));
        match r {
            Ok(when) => {
                let date = version_date(when);
                let title = alloc::format!("Restored the version from {}", date);
                serial_println!("[quarry] version restored path={} seq={} from={}", path, seq, date);
                let _ = crate::video::postbox::post_full(b"Quarry", title.as_bytes(), leaf(path).as_bytes(), b"", crate::video::postbox::ACT_NONE, &[]);
                refresh(Some(&leaf(path)));
                say(title);
                super::getinfo::open_versions(path);
            }
            Err(e) => match [REFUSED_READONLY, REFUSED_CORRUPT].into_iter().find(|w| *w == e.as_str()) {
                Some(why) => {
                    super::getinfo::mark_refused(seq, why); // QVBAR: the row greys
                    refused_toast(path, seq, why);
                }
                None => {
                    refuse_notice(&alloc::format!("{}:\n{}.", pathauth_core::VERSION_NOT_RESTORED, clause(&e)));
                    say(alloc::format!("{}: {}.", pathauth_core::VERSION_NOT_RESTORED, clause(&e)));
                }
            },
        }
    } else {
        let r = op_open_version(path, seq);
        log_op("version-open", path, r.as_deref().unwrap_or("-"), &r.clone().map(|_| ()));
        super::getinfo::dismiss();
        match r {
            Ok(copy) => {
                let (mime, opener) = route(&copy).unwrap_or_default();
                run_act(super::openers::act(opener, copy, mime));
            }
            Err(e) => {
                refuse_notice(&says_dialog(&pathauth_core::NOT_OPENED, &leaf(path), &e));
                say(says(&pathauth_core::NOT_OPENED, &leaf(path), &e));
            }
        }
    }
}

/// QUARRYVERSIONS (B732): `tests fileversions`' `menu=` leg — the row is in the menu, right after Get Info, and says so.
pub fn versions_item_probe() -> bool {
    let at = ITEMS.iter().position(|&i| i == Item::Versions);
    let info = ITEMS.iter().position(|&i| i == Item::Info);
    matches!((at, info), (Some(a), Some(i)) if a == i + 1) && Item::Versions.label() == "Previous versions\u{2026}"
}

// ── SCROLLPANES (rmbp-ledger B777) — the overlay gate a blitted scroll step asks — TAIL-APPENDED ───────────────────
// A scroll step that blits the painted band moves everything ON the band; the context menu and the inline edit
// field are painted over the rows by [`paint_overlay`] and must not ride the band, so a pane's strip path asks this
// first and takes its full repaint instead (`live::overlay_free`). Lock order MODEL -> EDIT, as `paint_overlay`.

/// Is the context menu or the inline edit field up (painted over the rows)?
pub(super) fn overlay_up() -> bool {
    MENU_UP.load(Ordering::Acquire) || EDIT.lock().is_some()
}

/// `tests scrollview`'s overlay leg: `f` asked with the menu flag raised, the flag put back. No menu is painted.
pub(super) fn menu_probe(f: impl FnOnce() -> bool) -> bool {
    let was = MENU_UP.swap(true, Ordering::AcqRel);
    let r = f();
    MENU_UP.store(was, Ordering::Release);
    r
}

// ── QUARRYMENUFIT (rmbp-ledger B1107): the more-row and the probe's fit leg ─────────────────────────────────────────

/// QUARRYMENUFIT (B1107) — the menu's closing `<n> more…` row at source row `top` (one item tall, body width `bw`):
/// a `line.subtle` hairline on its first row (`sheet::separator`, inset from both sides) and the count in
/// `text.secondary`. No pill: it is not an item. F39MENUSCROLL (B1119): `back` = the last page's row, `<n> back…`
/// (`n` the items before the page); a press on either turns the page (`crystal::walk::Walk::turned`).
fn more_row(px: &mut [u32], g: &Geom, x: usize, top: usize, bw: usize, back: bool, hidden: usize) {
    use crate::video::crystal::sheet;
    if top >= g.h || x + bw > g.w {
        return;
    }
    sheet::separator(&mut px[top * g.w + x..top * g.w + x + bw], bw, 0, 0);
    let label = if back { alloc::format!("{} back\u{2026}", hidden) } else { alloc::format!("{} more\u{2026}", hidden) };
    text(px, g, x + sheet::INSET() + PAD(), top + g.ts, label.as_bytes(), x + bw - sheet::INSET(), sheet::text_secondary());
}

/// QUARRYMENUFIT (B1107) — `sheet_probe`'s fit leg: `g` shortened to three rows less than the whole menu, the live
/// painter at (0, 0) with item 0 hovered. Ok: fewer rows than items, the more-row present, the menu inside the
/// window, the body's centre `surface.overlay` and no pure white in the outer rect. One `[menuscraft] quarry_fit` line.
fn fit_probe(g: &Geom) -> bool {
    use crate::video::crystal::sheet;
    let s = Geom { h: menu_h_all(g).saturating_sub(3 * g.row_h()), ..*g };
    let (rows, more) = menu_fit(&s);
    let (w, h) = (menu_w(&s), menu_h(&s));
    let (bw, bh, _) = menu_body(&s);
    let mut ok = rows > 0 && rows < ITEMS.len() && more && w <= s.w && h <= s.h;
    if ok {
        let mut px = alloc::vec![theme::surface_content() & 0x00FF_FFFF; s.w * s.h];
        menu_paint(&mut px, &s, 0, 0, 0, Some(0));
        ok &= px[(bh / 2) * s.w + bw / 2] & 0x00FF_FFFF == sheet::surface_overlay();
        for r in 0..h {
            ok &= !px[r * s.w..r * s.w + w].iter().any(|&c| c & 0x00FF_FFFF == theme::pure_white());
        }
    }
    serial_println!("[menuscraft] quarry_fit surf={}x{} menu={}x{} rows={}/{} more={} -> {}", s.w, s.h, w, h, rows, ITEMS.len(), more as u8, if ok { "ok" } else { "BAD" });
    ok
}

// ── F39MENUSCROLL (rmbp-ledger B1119): the menu's page and its keys ─────────────────────────────────────────────────
// The rows past `menu_fit` are a PAGE, never a scroll (BP-video-38: the menu is no pane): `Menu.walk.first` names the
// page's first item (a multiple of the fit's rows), the sheet keeps its height and place, and the nav row at slot `rows`
// (`<n> more…`, the last page's `<n> back…`) or PageDown turns it. The keys walk ONE `sel` — the pointer's crossing
// writes the same field (`paint_overlay`, `menu_cross`) — lit by `menu_paint`'s one pill. F39MENUKEYSONE (B1123): the
// page arithmetic and the key walk are THE menu key walker's (`crystal::walk::Walk`, shared with the SHARD menu, the
// window menus and the dock tile menu); this file keeps the fit, the paint, the pick and its `[quarry] menu page`
// line. Lock order MODEL -> MENU (as `paint_overlay`): the fit is read under MODEL and dropped before MENU is taken;
// no lock is held across the pick.

/// F39MENUKEYSONE (B1123) — the walk over Quarry's items at page `first` under `fit` (nothing lit): the arithmetic
/// reads (`page`, `turned`, `back`, `page_of`, `step`) of a menu not under `MENU`.
fn walk_at(first: usize, fit: (usize, bool)) -> crate::video::crystal::walk::Walk {
    crate::video::crystal::walk::Walk { first, ..crate::video::crystal::walk::Walk::new(ITEMS.len(), fit) }
}

/// Move the open menu to the page `back ? Walk::back : Walk::turned` names (`Walk::go`: a keyboard sel moves to the
/// page's first item, the pointer's last row is forgotten). One `[quarry] menu page` line.
fn page_go(fit: (usize, bool), back: bool, by: &str) {
    let turned = match MENU.lock().as_mut() {
        Some(mn) => {
            mn.walk.rows = ITEMS.len();
            mn.walk.fit = fit;
            Some(mn.walk.go(back, |_| true))
        }
        None => None,
    };
    if let Some(f) = turned {
        serial_println!("[quarry] menu page first={} rows={} by={}", f, fit.0, by);
    }
}

/// A key while the menu is up (`key_pre`'s menu arm): `true` = consumed. Escape dismisses; Up/Down walk the sel;
/// PageDown/PageUp turn the page; Return runs the lit item through [`menu_pick`] (nothing lit: consumed, nothing run,
/// so the list behind the menu is not opened). Every other key falls through as before. F39MENUKEYSONE (B1123): the
/// walk is `Walk::key` (every item pickable: `ok = |_| true`, B1119's behaviour); Quarry runs the act.
fn menu_key(c: u8) -> bool {
    use crate::video::crystal::walk::Act;
    if c == 0x1B {
        *MENU.lock() = None;
        MENU_UP.store(false, Ordering::Release);
        return true;
    }
    if !matches!(c, una_abi::KEY_DOWN | una_abi::KEY_UP | b'\r' | b'\n' | una_abi::KEY_PGDN | una_abi::KEY_PGUP) {
        return false;
    }
    let Some(fit) = MODEL.lock().as_ref().map(|m| menu_fit(&m.geom)) else { return false };
    let act = match MENU.lock().as_mut() {
        Some(mn) => {
            mn.walk.rows = ITEMS.len();
            mn.walk.fit = fit;
            Some((mn.walk.key(c, |_| true), mn.walk.first, (mn.x, mn.y)))
        }
        None => None,
    };
    match act {
        Some((Act::Paged, f, _)) => {
            serial_println!("[quarry] menu page first={} rows={} by=key", f, fit.0);
        }
        Some((Act::Press(i), _, origin)) if i < ITEMS.len() => {
            *MENU.lock() = None;
            MENU_UP.store(false, Ordering::Release);
            PICK_POINTER.store(false, Ordering::Relaxed); PICK_MENU_KEY.store(true, Ordering::Relaxed); // REMFAT F3: Return is a key; its repeats are not a second press (C3a: and pressing Return again does not reach this row)
            menu_pick(Some(ITEMS[i]), origin);
        }
        _ => {}
    }
    true
}

/// The one pick tail (the pointer's `menu_press` and the keys' Return): Open With… opens at the menu's origin, any
/// other item runs, nothing picked repaints. The menu is already down; no Quarry UI lock is held.
fn menu_pick(picked: Option<Item>, origin: (usize, usize)) {
    match picked {
        Some(Item::OpenWith) => {
            if let Some((_, path, false)) = selection() { super::openwith::open(&path, origin.0, origin.1); } // FILETYPES (B423)
            repaint();
        }
        Some(it) => run_item(it),
        None => repaint(),
    }
}

/// `sheet_probe`'s page leg: `fit_probe`'s short window (three rows less than the whole menu), its second page
/// (`Walk::turned` from page 0) painted by the live painter with that page's first item lit. Ok: more than one page, the body's
/// centre `surface.overlay`, the pill on slot 0 (accent at the body's right inner edge), no pure white; the page
/// arithmetic: the last page turns back to 0, a stale page clamps to 0, Down from the page's last item crosses to the
/// next page, Up from item 0 wraps to the last item on the last page, Down from the last item wraps to (0, 0).
/// One `[menuscraft] quarry_page` line.
fn page_probe(g: &Geom) -> bool {
    use crate::video::crystal::sheet;
    let s = Geom { h: menu_h_all(g).saturating_sub(3 * g.row_h()), ..*g };
    let fit = menu_fit(&s);
    let (rows, n) = (fit.0, ITEMS.len());
    let first = walk_at(0, fit).turned();
    let (w, h) = (menu_w(&s), menu_h(&s));
    let (bw, bh, pady) = menu_body(&s);
    let mut ok = fit.1 && rows > 1 && first == rows && first < n && w <= s.w && h <= s.h;
    if ok {
        let step = |first: usize, sel: Option<usize>, down: bool| crate::video::crystal::walk::Walk { sel, ..walk_at(first, fit) }.step(down, |_| true); // F39MENUKEYSONE (B1123): B1119's asserts on THE walker
        let last = walk_at(0, fit).page_of(n - 1);
        ok &= walk_at(last, fit).turned() == 0 && walk_at(n + 5, fit).page() == 0 && walk_at(first, fit).back() == 0;
        ok &= step(0, Some(rows - 1), true) == (rows, rows);
        ok &= step(0, Some(0), false) == (last, n - 1);
        ok &= step(last, Some(n - 1), true) == (0, 0);
        ok &= step(0, None, true) == (0, 0);
        let mut px = alloc::vec![theme::surface_content() & 0x00FF_FFFF; s.w * s.h];
        menu_paint(&mut px, &s, 0, 0, first, Some(first));
        let at = |x: usize, y: usize| px[y * s.w + x] & 0x00FF_FFFF;
        ok &= at(bw / 2, bh / 2) == sheet::surface_overlay();
        ok &= at(bw - sheet::INSET() - 2, pady + s.row_h() / 2) == sheet::accent_fill();
        for r in 0..h {
            ok &= !px[r * s.w..r * s.w + w].iter().any(|&c| c & 0x00FF_FFFF == theme::pure_white());
        }
    }
    serial_println!("[menuscraft] quarry_page first={} rows={} -> {}", first, rows, if ok { "ok" } else { "BAD" });
    ok
}

// ── F39MENUKEYSONE (rmbp-ledger B1123): the menu's crossing on the hover pass ─────────────────────────────────────────

/// `live::hover_route`'s change test (QUARRY-MENU-HOVER-PASS): the pointer's item on the open menu, latched as a
/// crossing (`Walk::cross`). `true` = the lit item moved, so the pass repaints and the pill follows the pointer at once
/// (it waited for an unrelated repaint while only `paint_overlay` latched it). A closed menu costs one load. Lock
/// order MODEL -> MENU: the geometry is copied under MODEL and dropped; `menu_hover` takes no Quarry lock.
pub(super) fn menu_cross() -> bool {
    if !MENU_UP.load(Ordering::Acquire) {
        return false;
    }
    let Some(g) = MODEL.lock().as_ref().map(|m| m.geom) else { return false };
    let Some((x, y, first)) = MENU.lock().as_ref().map(|mn| (mn.x, mn.y, mn.walk.first)) else { return false };
    let hov = menu_hover(&g, x, y, first);
    MENU.lock().as_mut().is_some_and(|mn| mn.walk.cross(hov))
}

// ── QUARRYMENUA11Y (rmbp-ledger B1126): the open menu's rows as accessibility stops — TAIL-APPENDED ──────────────
// `wm::a11y`'s walk (BP-video-20) reads the furniture's own tables; Quarry's context menu is one while it is up. The
// rows are the page `menu_paint` shows (`menu_fit` / `Walk::page` / `menu_body` / `Item::label`, the one geometry), the
// current THE `sel` (B1119: the keys and a pointer crossing write it). Lock order MODEL -> MENU (`paint_overlay`'s),
// each copied out and dropped before `wm::info` takes TABLE; called after the walk's `table()` hold has dropped.

/// QUARRYMENUA11Y (B1126) — push `(label, panel box, current)` per shown row of the open menu onto `out` and return
/// the count; 0 and nothing pushed while the menu is down. The `<n> more…` / `<n> back…` row is no stop.
pub fn a11y_menu(out: &mut Vec<(String, (usize, usize, usize, usize), bool)>) -> usize {
    if !MENU_UP.load(Ordering::Acquire) {
        return 0;
    }
    let Some(g) = MODEL.lock().as_ref().map(|m| m.geom) else { return 0 };
    let Some((mx, my, first, sel)) = MENU.lock().as_ref().map(|mn| (mn.x, mn.y, mn.walk.first, mn.walk.sel)) else { return 0 }; // seat fold (B1123 + B1126): the page and the lit row live on THE walker
    let Some(info) = wm::info(WIN.load(Ordering::Relaxed)) else { return 0 };
    let s = info.scale.max(1);
    let (bw, _, pady) = menu_body(&g);
    let rh = g.row_h();
    let fit = menu_fit(&g);
    let first = crate::video::crystal::walk::Walk { first, ..walk_at(first, fit) }.page(); // seat fold (B1123 + B1126): page_first moved onto Walk::page
    let mut n = 0;
    for (i, it) in ITEMS.iter().enumerate().skip(first).take(fit.0) {
        let top = my + pady + (i - first) * rh;
        out.push((it.label(), (info.x + mx * s, info.y + top * s, bw * s, rh * s), sel == Some(i)));
        n += 1;
    }
    n
}

/// QUARRYMENUA11Y (B1126) — is the context menu up (`[a11y] census kind=menu up=`)?
pub fn a11y_menu_up() -> bool {
    MENU_UP.load(Ordering::Acquire)
}

// ── QUARRY-MENU-A11Y-WITNESS (rmbp-ledger B1132): the LIVE menu's accessibility census — TAIL-APPENDED ────────────────
// `sheet_probe` paints offscreen and never raises `MENU_UP`, so no run read B1126's `[a11y] census kind=menu stops=<n>
// up=1`. This leg raises THE menu on Quarry's own live window through the open road (`right_press`, a panel point on the
// list body's first row), reads the tree's census once (`wm::a11y::quarry_menu_census`: the MENU children of Quarry's
// node, the one count `tests a11ytree` prints) and lowers it through THE dismiss (`menu_key(0x1B)`, Escape's arm). It
// holds no pointer, so the walk's `sel` cannot move between the open and the read (B1126's roundtrip hazard); it is
// read before and after. `quarry::live::hover_selftest`'s shape: open when closed (a declined open SKIPs, never reds),
// raise over the shell's rows, the model's sel / scroll / focus put back, closed when this leg opened it, the focus
// owner restored. No Quarry lock is held across `right_press`, the census build (TABLE, then MODEL -> MENU) or the
// dismiss. One `[menuscraft] quarry_a11y` line.

/// QUARRY-MENU-A11Y-WITNESS (B1132) — `sheet_probe`'s live leg: `true` = the open menu's stops equal the rows its fit
/// shows, `up=1`, the lit count matches the walk's `sel`, and after the dismiss the census is 0 with the menu down.
fn a11y_probe() -> bool {
    let saved_focus = wm::focus_asid();
    let was_open = is_open();
    if !was_open {
        open();
    }
    if !is_open() {
        wm::focus_changed(saved_focus);
        serial_println!("[menuscraft] quarry_a11y declined reason=open -> skip");
        return true;
    }
    let id = WIN.load(Ordering::Relaxed);
    let _ = wm::raise_one(id);
    let Some(info) = wm::info(id) else {
        if !was_open { close(); }
        wm::focus_changed(saved_focus);
        serial_println!("[menuscraft] quarry_a11y declined reason=geometry -> skip");
        return true;
    };
    let Some((geom, saved)) = MODEL.lock().as_ref().map(|m| (m.geom, (m.list_sel, m.list_scroll, m.focus))) else {
        if !was_open { close(); }
        wm::focus_changed(saved_focus);
        serial_println!("[menuscraft] quarry_a11y declined reason=model -> skip");
        return true;
    };
    let sc = info.scale.max(1);
    let li = geom.list_pane().inner();
    let rh = geom.row_h();
    let (sx, sy) = (li.x + li.w / 2, li.y + rh + rh / 2);
    let _ = right_press((info.x + sx * sc) as i32, (info.y + sy * sc) as i32); // THE open road
    let up = MENU_UP.load(Ordering::Acquire);
    let rows = menu_fit(&geom).0;
    let sel0 = MENU.lock().as_ref().and_then(|mn| mn.walk.sel);
    let (stops, lit) = crate::video::wm::a11y::quarry_menu_census();
    let sel1 = MENU.lock().as_ref().and_then(|mn| mn.walk.sel); let hover_ok = !up || hover_probe(&geom, &info); // F39MENUSCRAFTDOCS (B1144): the pill on the LIVE hover pass, inside this open menu, after the census (LINE-NEUTRAL; body at the file tail)
    if up {
        let _ = menu_key(0x1B); // THE dismiss (Escape's arm)
    }
    let (down, _) = crate::video::wm::a11y::quarry_menu_census();
    let up_after = MENU_UP.load(Ordering::Acquire);
    if let Some(m) = MODEL.lock().as_mut() {
        m.list_sel = saved.0;
        m.list_scroll = saved.1;
        m.focus = saved.2;
    }
    if !was_open {
        close();
    } else {
        repaint();
    }
    wm::focus_changed(saved_focus);
    let ok = up && rows > 0 && stops == rows && sel0 == sel1 && lit == sel0.is_some() as usize && down == 0 && !up_after && hover_ok;
    let sel_s = match sel0 { Some(i) => alloc::format!("{}", i), None => String::from("-") };
    serial_println!(
        "[menuscraft] quarry_a11y stops={} rows={} up={} sel={} lit={} down={}/{} -> {}",
        stops, rows, up as u8, sel_s, lit, down, up_after as u8, if ok { "ok" } else { "BAD" }
    );
    ok
}

// ── F39MENUSCRAFTDOCS (rmbp-ledger B1144): the menu's crossing on the LIVE hover pass (QUARRY-MENU-HOVER-PASS) ────────
// `menu_cross` (B1123) latches the open menu's item in `live::hover_route`'s change test; no run drove it. This leg runs
// inside `a11y_probe`'s open menu (its open, raise and put-back): the pointer to the page's first row, then the next,
// each through `pal::cursor::set_abs` and the hover pass itself (`live::hover_poll` -> `hover_route` -> `menu_cross`
// -> `Walk::cross`), `hover_selftest`'s drive. Lock order MODEL -> MENU, each copied out and dropped; no lock is held
// across `hover_poll`. The pointer goes home and `Model.hover` is put back. One `[menuscraft] quarry_hover` line.

/// F39MENUSCRAFTDOCS (B1144) — `true` = after the two moves the walk's `sel` reads the first row, then the next, and
/// the second crossing repainted exactly once; a page under two rows or no panel SKIPs (`true`).
fn hover_probe(g: &Geom, info: &wm::WindowInfo) -> bool {
    let fit = menu_fit(g);
    let Some((mx, my, first)) = MENU.lock().as_ref().map(|mn| (mn.x, mn.y, walk_at(mn.walk.first, fit).page())) else {
        serial_println!("[menuscraft] quarry_hover declined reason=menu -> skip");
        return true;
    };
    if fit.0 < 2 || first + 1 >= ITEMS.len() {
        serial_println!("[menuscraft] quarry_hover declined reason=rows -> skip");
        return true;
    }
    let Some(pi) = crate::video::panel_info_nonblocking() else {
        serial_println!("[menuscraft] quarry_hover declined reason=panel -> skip");
        return true;
    };
    let (pw, ph) = (pi.width as i64, pi.height as i64);
    let home = crate::pal::cursor::pos(pw as i32, ph as i32);
    let saved_hover = MODEL.lock().as_ref().map(|m| m.hover);
    let sc = info.scale.max(1);
    let (bw, _, pady) = menu_body(g);
    let rh = g.row_h();
    // `set_abs` maps `ax * w / 32767` (floored): round the report UP, `hover_selftest`'s rounding.
    let put = |px: i64, py: i64| {
        crate::pal::cursor::set_abs(((px * 32767 + pw - 1) / pw) as i32, ((py * 32767 + ph - 1) / ph) as i32, pw as i32, ph as i32);
    };
    let row = |k: usize| ((info.x + (mx + bw / 2) * sc) as i64, (info.y + (my + pady + k * rh + rh / 2) * sc) as i64);
    let sel_now = || MENU.lock().as_ref().and_then(|mn| mn.walk.sel);
    let (x0, y0) = row(0);
    put(x0, y0);
    LAST_PTR.store(u64::MAX, Ordering::Relaxed);
    hover_poll();
    let from = sel_now();
    let p0 = HOVER_PAINTS.load(Ordering::Relaxed);
    let (x1, y1) = row(1);
    put(x1, y1);
    hover_poll();
    let paints = HOVER_PAINTS.load(Ordering::Relaxed).wrapping_sub(p0);
    let to = sel_now();
    put(home.0 as i64, home.1 as i64);
    LAST_PTR.store(u64::MAX, Ordering::Relaxed);
    if let (Some(m), Some(h)) = (MODEL.lock().as_mut(), saved_hover) {
        m.hover = h;
    }
    let ok = from == Some(first) && to == Some(first + 1) && paints == 1;
    let opt = |v: Option<usize>| match v { Some(i) => alloc::format!("{}", i), None => String::from("-") };
    serial_println!("[menuscraft] quarry_hover from={} to={} paints={} -> {}", opt(from), opt(to), paints, if ok { "ok" } else { "BAD" });
    ok
}

// ── REMFAT (LEDGER SR10272, REMFAT-R2 with conditions F1-F11, review R1 C1-C7) — a removable card has no Trash ──
// TAIL-APPENDED. A path on a removable card (`fs::removable::on_removable`, decided by the mount record) is never
// moved to a Trash. Quarry's Delete on a selection that lies wholly on one card is `Delete Immediately`: two presses.
// The first ARMS and says what will happen; the second deletes, and only if (F2) the selection is the exact path list
// that was armed, every path is still on that card, the card's identity (leaf, FAT fingerprint, and C4 the mount's
// own number) is the one armed, and (C4) each path still names the same entry (first cluster and size) — otherwise the
// second press arms again and deletes nothing; and only if (F3) it came at least [`ARM_MIN_MS`] after the first, within
// [`ARM_WINDOW_MS`], by a pointer click or by a key press that is not a held key's repeat (C2: a key is held from its
// own key-down to its own key-up, [`PressState::held`]; no other key's release counts; C2a: the first key Quarry sees
// after it got the keyboard back counts as held until its own key-up). The Delete key (0x7F) still goes to
// `do_trash`, which refuses a card item; Delete Permanently, Shift+Delete and `D` on a card path take this same
// two-press road (F1). The delete's authority is its OWN check ([`card_check`]), never `ns_check` (which stays
// home-only): every path is on a card and normalised, and (with `login`) a session is live. Without `login` there is
// no session to ask: anyone at the glass may delete from a card with two presses (C5). It acts as KERNEL_PRINCIPAL, as
// every Quarry op does. No undo entry: nothing on a card can be restored, and the toast offers no Undo.
// Lock order: a PressState's `armed` is a leaf, released before any file op.

/// REMFAT F3: the least time between the two presses of a two-press verb (Delete Immediately, Empty Trash).
const ARM_MIN_MS: u64 = 500;
/// REMFAT F3: the two-press window, in ms (Empty Trash's 5 s).
const ARM_WINDOW_MS: u64 = EMPTY_WINDOW_S * 1000;

/// REMFAT F3: the press being run came from a pointer click (`menu_press`), not a key (`menu_key`, `key_pre`).
static PICK_POINTER: AtomicBool = AtomicBool::new(false);
/// REMFAT C3a: the press being run is the open menu's Return (`menu_key`): a key, but pressing it again does not reach
/// the Delete row, so its arm notice names the click only.
static PICK_MENU_KEY: AtomicBool = AtomicBool::new(false);
/// REMFAT: the Delete row's kind for the selection the open menu was raised on ([`del_kind`]): 0 Move to Trash,
/// 1 Delete Immediately, 2 the card is read-only. Set by `right_press`; read by `Item::label` (which runs under MODEL
/// from `paint_overlay`, so it must not read the selection itself).
static MENU_DEL: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// REMFAT C7a: the state one two-press road reads and writes — the armed delete, which keys are down, and whether the
/// press being run is a repeat. The real presses use [`LIVE`]; `tests remtrash` makes its own, so a person's press
/// never sees the fixture's arm or key state, nor the fixture theirs.
pub(crate) struct PressState {
    /// The armed immediate delete (F2, C4).
    armed: crate::sync::Mutex<Option<CardArm>>,
    /// REMFAT C2: which keys are down, by the byte their press carried (`Event::KeyUp` carries the same byte). pal's
    /// typematic re-sends a held key's `Event::Key` with no `KeyUp` between, so a press of a key already down is its
    /// repeat. A lost `KeyUp` leaves the key reading held: that key cannot confirm until it is released (a click
    /// still can), the safe side.
    held: [AtomicBool; 256],
    /// The key press being run: 0 a fresh press, 1 a held key's repeat, 2 the first key after Quarry got the keyboard.
    repeat: core::sync::atomic::AtomicU8,
    /// REMFAT C2a: Quarry held the keyboard at the last key event it saw. A key whose down another door took (Quarry
    /// never saw it) would read fresh on its first repeat here; so the first key-down after the keyboard came back is
    /// counted as held until its own key-up.
    seen_focused: AtomicBool,
}

impl PressState {
    pub(crate) const fn new() -> Self {
        Self {
            armed: crate::sync::Mutex::new(None),
            held: [const { AtomicBool::new(false) }; 256],
            repeat: core::sync::atomic::AtomicU8::new(0),
            seen_focused: AtomicBool::new(false),
        }
    }
}

/// The real presses' state.
static LIVE: PressState = PressState::new();

/// One key event as Quarry sees it; `focused`: Quarry holds the keyboard.
fn note_key(st: &PressState, ev: crate::pal::Event, focused: bool) {
    match ev {
        crate::pal::Event::KeyUp(k) => {
            st.held[k as usize].store(false, Ordering::Relaxed);
            if !focused {
                st.seen_focused.store(false, Ordering::Relaxed); // a release elsewhere is not a sign the keyboard came back
            }
        }
        crate::pal::Event::Key(c) => {
            let gained = focused && !st.seen_focused.swap(focused, Ordering::Relaxed);
            let was = st.held[c as usize].swap(true, Ordering::Relaxed);
            st.repeat.store(if was { 1 } else if gained { 2 } else { 0 }, Ordering::Relaxed);
        }
        _ => {}
    }
}

/// `live::key_route`, at its top, before any door inside it: every key down and up that reaches Quarry's router.
pub(super) fn note_key_event(ev: crate::pal::Event, focused: bool) {
    note_key(&LIVE, ev, focused);
}

/// Why the press being run does not count as a fresh key press (`None` for a pointer click or a fresh key).
fn press_repeat(st: &PressState) -> Option<&'static str> {
    if PICK_POINTER.load(Ordering::Relaxed) {
        return None;
    }
    key_repeat(st)
}

fn key_repeat(st: &PressState) -> Option<&'static str> {
    match st.repeat.load(Ordering::Relaxed) {
        1 => Some("repeat"),
        2 => Some("focus"),
        _ => None,
    }
}

/// REMFAT F3: may a second press, now, confirm a verb armed at `at_ms`? `Err("too-soon")` under [`ARM_MIN_MS`],
/// `Err("expired")` past [`ARM_WINDOW_MS`], `Err("repeat")` for a held key's repeat (C2), `Err("focus")` for the first
/// key after Quarry got the keyboard back (C2a).
fn second_press(at_ms: u64, repeat: Option<&'static str>, now: u64) -> Result<(), &'static str> {
    let age = now.saturating_sub(at_ms);
    if age > ARM_WINDOW_MS {
        return Err("expired");
    }
    if age < ARM_MIN_MS {
        return Err("too-soon");
    }
    if let Some(why) = repeat {
        return Err(why);
    }
    Ok(())
}

/// The status line for an ignored second press.
fn ignored_line(why: &str) -> &'static str {
    match why {
        "too-soon" => "nothing deleted: the second press came under half a second after the first; press again",
        "repeat" => "nothing deleted: a held key does not confirm; release it and press again",
        "focus" => "nothing deleted: the first key after Quarry got the keyboard back does not confirm; release it and press again",
        _ => "nothing deleted",
    }
}

/// REMFAT F4: the notice when some items were moved to the Trash (or refused for their own reason) and a writable
/// card's were not.
pub const CARD_NOT_MOVED_MIXED: &str = "Not moved: the card has no Trash. Select only the card's items and use Delete Immediately.";
/// REMFAT: the notice when only a writable card's items were asked (the Delete key): nothing moved, nothing deleted.
pub const CARD_NOT_MOVED_ALL: &str = "Not moved: the card has no Trash. Nothing was deleted. Delete Immediately in the menu deletes it.";
/// REMFAT C3: the same on a read-only card, where nothing deletes.
pub const CARD_NOT_MOVED_RO: &str = "Not moved: the card has no Trash, and it is read-only. Nothing on it was deleted.";
/// REMFAT: the card's own root (`/volumes/<leaf>`) is never trashed nor deleted.
pub const CARD_ROOT_NOT_MOVED: &str = "Not moved: a card cannot go to the Trash. Use Eject in the sidebar to remove it.";
/// REMFAT F7: a read-only card (exFAT) offers no delete.
pub const CARD_READ_ONLY: &str = "The card is read-only";

/// The Delete row's kind for `paths`: 1 when every path lies inside a writable card (not the card's root), 2 when
/// inside a card and any of them is read-only, else 0 (Move to Trash; a mixed selection stays here, F4).
fn del_kind(paths: &[String]) -> u8 {
    use crate::fs::removable::{card_of, is_card_root};
    if paths.is_empty() || paths.iter().any(|p| is_card_root(p)) {
        return 0;
    }
    let cards: Vec<_> = paths.iter().map(|p| card_of(p)).collect();
    if cards.iter().any(|c| c.is_none()) {
        return 0;
    }
    if cards.iter().flatten().any(|c| c.read_only) { 2 } else { 1 }
}

/// The armed immediate delete (F2, C4): what was shown, what each path named then (first cluster and size), on which
/// mount of which card, and when. What the entry key does NOT see (review R2, accepted):
/// - a path spelled by its 8.3 alias: `card_file_key` matches the decoded (long) name only, so it answers `None` at
///   both presses and the comparison says nothing (Quarry never builds alias paths);
/// - files added inside an armed FOLDER between the presses: the folder's key is (its first cluster, 0), so they are
///   deleted with it, which is what deleting that folder means;
/// - empty files: every one has the key (0, 0), so one empty file swapped for another is not seen (no bytes are
///   lost: the armed name is what goes);
/// - a same-size replacement that reuses the freed first cluster within the 5 s window (another actor deleting and
///   writing at that path): same key, so the new bytes are deleted under the armed name.
struct CardArm {
    paths: Vec<String>,
    keys: Vec<Option<(u32, u64)>>,
    card: crate::fs::removable::CardId,
    at_ms: u64,
}

/// Is an immediate delete armed in `st` and inside its window (the label reads `Click again: Delete`)?
fn card_armed_live(st: &PressState) -> bool {
    st.armed.lock().as_ref().is_some_and(|a| crate::arch::ms().saturating_sub(a.at_ms) <= ARM_WINDOW_MS)
}

/// The Delete row's words for a selection of [`del_kind`] `kind`, with `armed` = an immediate delete is armed.
fn label_for(kind: u8, armed: bool) -> &'static str {
    match kind {
        1 if armed => "Click again: Delete",
        1 => "Delete Immediately",
        2 => CARD_READ_ONLY,
        _ => "Move to Trash",
    }
}

fn delete_label() -> String {
    String::from(label_for(MENU_DEL.load(Ordering::Relaxed), card_armed_live(&LIVE)))
}

/// REMFAT F1: the immediate delete's OWN authority (never `ns_check`, which stays home-only). Every path is on a
/// removable card, normalised (no empty, `.` or `..` component: `card_of` answers `None` for those, and they are
/// refused here by name too), not the card's root, on ONE card that takes writes; and, with `login`, a session is
/// live — a logged-in user's, or the root session (R63). `fixture_session` is `true` only from `tests remtrash`
/// (C1: its caller is compiled only into test builds), where a `login` boot has no session open. Returns the card's
/// identity.
// CARDPRINCIPAL (QUEUE row): once the PATHAUTH design3 branch is merged, the card's bound principal (the session
// principal present at mount) must ALSO equal the session principal here; today the act runs as KERNEL_PRINCIPAL
// under this check alone.
fn card_check(paths: &[String], fixture_session: bool) -> Result<crate::fs::removable::CardId, String> {
    use crate::fs::removable::{card_of, is_card_root};
    if paths.is_empty() {
        return Err(String::from("nothing is selected"));
    }
    #[cfg(feature = "login")]
    if session_user().is_none() && !crate::fs::users::root_session() && !fixture_session {
        return Err(String::from("no session is open"));
    }
    // C5: without `login` there is no session to ask; the machine's one session is root's (R63), always live, so
    // anyone at the glass may delete from a card with two presses
    #[cfg(not(feature = "login"))]
    let _ = fixture_session;
    let mut id: Option<crate::fs::removable::CardId> = None;
    for p in paths {
        if p.split('/').skip(1).any(|c| c.is_empty() || c == "." || c == "..") {
            return Err(String::from("a path with an empty, . or .. part is not deleted"));
        }
        let Some(c) = card_of(p) else { return Err(alloc::format!("{} is not on a removable card", p)) };
        if is_card_root(p) {
            return Err(String::from("the card itself is not deleted (use Eject)"));
        }
        if c.read_only {
            return Err(String::from("the card is read-only"));
        }
        match &id {
            Some(i) if *i != c => return Err(String::from("the selection is on two cards")),
            Some(_) => {}
            None => id = Some(c),
        }
    }
    id.ok_or_else(|| String::from("nothing is selected"))
}

/// What one press of Delete Immediately did.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum CardPress {
    /// A first press: `n` items armed, nothing deleted. `changed`: a second press found the card or an armed entry
    /// changed since the first (C4), so it armed again instead of deleting.
    Armed { n: usize, changed: bool },
    /// The second press: `ok` items deleted whole of `n`; `partial`: the first item (its name) of which some entries
    /// inside were deleted before an error stopped it, with that error; `first_err`: the first item not touched.
    Deleted { ok: usize, n: usize, partial: Option<(String, String)>, first_err: Option<String> },
    /// A second press that does not count (too soon, a key repeat): nothing deleted, still armed.
    Ignored(&'static str),
    /// Refused by [`card_check`]: nothing deleted, disarmed.
    Refused(String),
}

/// [`delete_tree`] for a card item, counting what it removed, so a folder stopped part way is told as partly deleted.
fn card_delete_tree(t: &Actor, path: &str, depth: usize, removed: &mut usize) -> Result<(), String> {
    let st = t.stat(path).map_err(err_s)?;
    if matches!(st.kind, NodeKind::File) {
        t.unlink(path).map_err(err_s)?;
        *removed += 1;
        return Ok(());
    }
    if depth > MAX_TREE_DEPTH {
        return Err(String::from("too-deep"));
    }
    for e in t.read_dir(path).map_err(err_s)? {
        if e.name == "." || e.name == ".." {
            continue;
        }
        card_delete_tree(t, &join(path, &e.name), depth + 1, removed)?;
    }
    t.remove_dir(path).map_err(err_s)?;
    *removed += 1;
    Ok(())
}

/// REMFAT: one press of Delete Immediately over `paths` (the body the menu drives; `tests remtrash` drives it with
/// `fixture_session` and its own [`PressState`]). `repeat`: why a key press does not count as fresh (C2, C2a).
fn card_press_in(st: &PressState, paths: &[String], repeat: Option<&'static str>, by_key: bool, fixture_session: bool) -> CardPress {
    use crate::fs::removable::card_file_key;
    let now = crate::arch::ms();
    let mut changed = false;
    {
        let mut g = st.armed.lock();
        let live = g.as_ref().filter(|a| now.saturating_sub(a.at_ms) <= ARM_WINDOW_MS).map(|a| (a.paths == paths, a.at_ms, a.card.clone(), a.keys.clone()));
        match live {
            Some((true, at, card, keys)) => {
                if let Err(why) = second_press(at, repeat, now) {
                    serial_println!("[quarry] card-delete ignored reason={} n={}", why, paths.len());
                    return CardPress::Ignored(why);
                }
                *g = None;
                drop(g);
                match card_check(paths, fixture_session) {
                    Ok(c) if c == card && paths.iter().map(|p| card_file_key(p)).collect::<Vec<_>>() == keys => {
                        let t = match mt() {
                            Ok(t) => t,
                            Err(w) => return CardPress::Refused(w),
                        };
                        let (mut ok, mut partial, mut first_err) = (0usize, None, None);
                        for p in paths {
                            let mut removed = 0usize;
                            let r = card_delete_tree(&t, p, 0, &mut removed);
                            log_op("delete", p, "-", &r);
                            match r {
                                Ok(()) => ok += 1,
                                Err(e) if removed > 0 => {
                                    partial.get_or_insert((leaf(p), e));
                                }
                                Err(e) => {
                                    first_err.get_or_insert(e);
                                }
                            }
                        }
                        return CardPress::Deleted { ok, n: paths.len(), partial, first_err };
                    }
                    Ok(_) => {
                        // C4: the card was remounted (a clone, or the same card back) or a different entry now sits at
                        // an armed path: nothing is deleted; this press arms afresh over what is there now
                        serial_println!("[quarry] card-delete rearmed reason=changed n={}", paths.len());
                        changed = true;
                    }
                    Err(why) => {
                        serial_println!("[quarry] card-delete refused reason={} n={}", why, paths.len());
                        return CardPress::Refused(why);
                    }
                }
            }
            _ => *g = None, // nothing armed, expired, or a DIFFERENT selection (F2): this press arms afresh
        }
    }
    match card_check(paths, fixture_session) {
        Ok(card) => {
            let keys = paths.iter().map(|p| card_file_key(p)).collect();
            serial_println!("[quarry] card-delete armed n={} path={} by={}", paths.len(), paths.first().map(|p| p.as_str()).unwrap_or("-"), if by_key { "key" } else { "click-or-menu" });
            *st.armed.lock() = Some(CardArm { paths: paths.to_vec(), keys, card, at_ms: now });
            CardPress::Armed { n: paths.len(), changed }
        }
        Err(why) => {
            serial_println!("[quarry] card-delete refused reason={} n={}", why, paths.len());
            CardPress::Refused(why)
        }
    }
}

/// REMFAT F1: Delete Permanently, Shift+Delete and `D` (`do_delete`) take the two-press road when any selected path is
/// on a card (a mixed selection is then refused by [`card_check`]); otherwise `op_delete`, home only.
fn perm_takes_card_road(paths: &[String]) -> bool {
    paths.iter().any(|p| crate::fs::removable::on_removable(p))
}

/// The menu's Delete row: a card's items to [`do_delete_card`], a read-only card refused, everything else `do_trash`.
fn do_delete_item() {
    let paths = match MODEL.lock().as_ref() {
        Some(m) => super::dragdrop::selected_paths(m),
        None => return,
    };
    match del_kind(&paths) {
        1 => do_delete_card(paths),
        2 => {
            refuse_notice("The card is read-only. Nothing was deleted.");
            say(String::from("nothing deleted: the card is read-only"));
        }
        _ => do_trash(),
    }
}

/// The arm notice (C3): what will happen, and which press confirms, with the half-second floor said.
fn armed_notice(n: usize, changed: bool, by_key: bool) -> String {
    let pre = if changed { "The card or a selected item changed since the first press, so nothing was deleted. " } else { "" };
    let what = if n == 1 { String::from("This will be deleted immediately.") } else { alloc::format!("These {} items will be deleted immediately.", n) };
    let how = if by_key { "press the key again or choose Click again: Delete" } else { "choose Click again: Delete" };
    alloc::format!("{}{} The card has no Trash. Nothing is deleted until you {}, from half a second to 5 seconds after this press.", pre, what, how)
}

/// The toast and status line for a second press that deleted (C3: a partly deleted folder is said, never hidden).
fn deleted_lines(paths: &[String], ok: usize, n: usize, partial: &Option<(String, String)>, first_err: &Option<String>) -> (String, String, String) {
    let title = if partial.is_some() {
        String::from("Partly deleted")
    } else if ok == n {
        String::from("Deleted")
    } else if ok == 0 {
        String::from("Not deleted")
    } else {
        alloc::format!("Deleted {} of {}", ok, n)
    };
    let line = match (partial, first_err) {
        (Some((name, e)), _) => alloc::format!("Partly deleted: {}. Some items inside were deleted before the error: {}.", name, e),
        (None, Some(e)) => alloc::format!("Not deleted: {}", e),
        (None, None) if n == 1 => leaf(&paths[0]),
        (None, None) => alloc::format!("{} items", n),
    };
    let mut status = if ok == n {
        alloc::format!("deleted {} item(s) from the card", ok)
    } else if ok == 0 {
        String::from("no item was deleted whole")
    } else {
        alloc::format!("deleted {} of {} item(s) from the card", ok, n)
    };
    if let Some((name, e)) = partial {
        status.push_str(&alloc::format!("; {} partly deleted ({})", name, e));
    }
    if let Some(e) = first_err {
        status.push_str(&alloc::format!("; not deleted ({})", e));
    }
    (title, line, status)
}

/// Delete Immediately (and Delete Permanently / Shift+Delete / `D` on a card path): [`card_press_in`], then what the
/// person is told.
fn do_delete_card(paths: Vec<String>) {
    if paths.is_empty() {
        return;
    }
    // C3a: "press the key again" only for a key verb (`D`, Shift+Delete); the menu's Return and a click name the click
    let by_key = !PICK_POINTER.load(Ordering::Relaxed) && !PICK_MENU_KEY.load(Ordering::Relaxed);
    match card_press_in(&LIVE, &paths, press_repeat(&LIVE), by_key, false) {
        CardPress::Armed { n, changed } => {
            refuse_notice(&armed_notice(n, changed, by_key));
            say(String::from("nothing deleted yet: press again from half a second to 5 seconds after this press"));
        }
        CardPress::Deleted { ok, n, partial, first_err } => {
            let (title, line, status) = deleted_lines(&paths, ok, n, &partial, &first_err);
            let _ = crate::video::postbox::post_full(b"Quarry", title.as_bytes(), line.as_bytes(), b"", crate::video::postbox::ACT_NONE, &[]); // no Undo: nothing on a card can be restored
            super::dragdrop::marks_clear();
            say(status);
            refresh(None);
        }
        CardPress::Ignored(why) => say(String::from(ignored_line(why))),
        CardPress::Refused(why) => {
            refuse_notice(&alloc::format!("Nothing was deleted: {}.", why));
            say(alloc::format!("nothing deleted ({})", why));
        }
    }
}

/// REMFAT F4: what one Trash verb over `paths` did, in ONE undo batch: the trashed names, the card items refused
/// (kept, not deleted; `card_ro` of them on a read-only card), card roots refused, and the first other refusal.
pub(crate) struct TrashOut {
    pub moved: Vec<String>,
    pub card: usize,
    pub card_ro: usize,
    pub card_roots: usize,
    /// The first other refusal: the path, and why.
    pub other: Option<(String, String)>,
}

/// `do_trash`'s body (and `tests remtrash`'s `mixed` leg).
pub(crate) fn trash_paths(paths: &[String]) -> TrashOut {
    use crate::video::quarry::undo;
    undo::batch_begin();
    let mut o = TrashOut { moved: Vec::new(), card: 0, card_ro: 0, card_roots: 0, other: None };
    for p in paths.iter() {
        match undo::trash(p) {
            Ok(n) => o.moved.push(n),
            Err(e) if e == crate::fs::trash::NO_TRASH_REASON => {
                if crate::fs::removable::is_card_root(p) {
                    o.card_roots += 1
                } else {
                    o.card += 1;
                    if crate::fs::removable::card_of(p).is_some_and(|c| c.read_only) {
                        o.card_ro += 1;
                    }
                }
            }
            Err(e) => {
                o.other.get_or_insert((p.clone(), e));
            }
        }
    }
    let _ = undo::batch_end();
    o
}

/// REMFAT C3/C6: the notice for a Trash verb that left items in place: each kind that was not moved is said (a card's
/// items, a card's root, and a home item's own refusal), and only what is true for that card.
fn trash_notice(o: &TrashOut) -> String {
    let mut parts: Vec<String> = Vec::new();
    if o.card > 0 {
        parts.push(String::from(if o.card_ro > 0 {
            CARD_NOT_MOVED_RO
        } else if !o.moved.is_empty() || o.other.is_some() {
            CARD_NOT_MOVED_MIXED
        } else {
            CARD_NOT_MOVED_ALL
        }));
    }
    if o.card_roots > 0 {
        parts.push(String::from(CARD_ROOT_NOT_MOVED));
    }
    if let (false, Some((_, e))) = (parts.is_empty(), &o.other) {
        parts.push(alloc::format!("Also not moved: {}.", clause(e)));
    }
    parts.join(" ")
}

// ── `tests remtrash`'s Quarry legs (REMFAT C1: compiled only into `tests-at-boot` or `witness` builds) ────────────

/// Forget an armed immediate delete in `st` (the fixture between legs).
#[cfg(any(feature = "tests-at-boot", feature = "witness"))]
fn card_disarm(st: &PressState) {
    *st.armed.lock() = None;
}

/// REMFAT F9: `tests remtrash`'s Quarry legs, here where `Item::label` and the two-press body live. `dir` is the
/// fixture's OWN fresh folder on the card; `home` its own fresh folder in the home (`None`: the `mixed` leg SKIPs).
/// Every file is made with an exclusive create inside those folders and pushed on `made` (the fixture removes only
/// those); nothing is unlinked before it is made. Presses go through the same body the menu runs ([`card_press_in`]),
/// key state through the same [`note_key`] the key door calls, and results are read by `stat`. C7a: the legs use their
/// OWN [`PressState`], never [`LIVE`], and never write `MENU_DEL`, so a person's press during the fixture (on a test
/// build) neither sees nor disturbs the fixture's arm or key state. The fixture still shares the undo journal (the
/// `mixed` leg's one batch) and posts toasts.
#[cfg(any(feature = "tests-at-boot", feature = "witness"))]
pub(crate) fn remtrash_legs(dir: &str, home: Option<&str>, made: &mut Vec<String>) -> (String, bool) {
    use crate::fs::trash::fixture_new;
    let t = crate::shell::vfs_mount_table();
    let mut mk = |n: &str| -> String {
        let p = join(dir, n);
        if fixture_new(&t, &p, n.as_bytes()) {
            made.push(p.clone());
        }
        p
    };
    let (r2, r3, r4, r5, r6, r7, r8, r9) = (mk("RT2.TXT"), mk("RT3.TXT"), mk("RT4.TXT"), mk("RT5.TXT"), mk("RT6.TXT"), mk("RT7.TXT"), mk("RT8.TXT"), mk("RT9.TXT"));
    let r10 = mk("RT10.TXT");
    let here = |p: &str| t.stat(p).is_ok();
    let wait_past_min = || {
        let until = crate::arch::ms() + ARM_MIN_MS + 100;
        while crate::arch::ms() < until {
            crate::arch::sched::yield_now();
        }
    };
    let one = |p: &String| alloc::vec![p.clone()];
    let st = PressState::new();
    st.seen_focused.store(true, Ordering::Relaxed); // the legs' keys are typed into a focused Quarry
    let click = |paths: &[String], fx: bool| card_press_in(&st, paths, None, false, fx);
    // a key press through the key door's own bookkeeping: `note_key` decides whether it is a repeat
    let down = |c: u8, focused: bool| note_key(&st, crate::pal::Event::Key(c), focused);
    let up = |c: u8, focused: bool| note_key(&st, crate::pal::Event::KeyUp(c), focused);
    let key = |c: u8, paths: &[String]| {
        down(c, true);
        card_press_in(&st, paths, key_repeat(&st), true, true)
    };
    // nosession: with no session open the first press is refused and nothing is armed or deleted (F1); the legs
    // below pass the fixture's stand-in for a session
    card_disarm(&st);
    #[cfg(feature = "login")]
    let nosession = if session_user().is_none() && !crate::fs::users::root_session() {
        if matches!(click(&one(&r2), false), CardPress::Refused(ref w) if w == "no session is open") && here(&r2) && !card_armed_live(&st) { "refused" } else { "BAD" }
    } else {
        "live"
    };
    #[cfg(not(feature = "login"))]
    let nosession = "live";
    let label = if label_for(del_kind(&one(&r2)), card_armed_live(&st)) == "Delete Immediately" { "immediate" } else { "other" };
    // quarry: the first press arms and deletes nothing; an at-once second press is too soon; a click past 500 ms deletes
    card_disarm(&st);
    let armed = matches!(click(&one(&r2), true), CardPress::Armed { n: 1, changed: false }) && here(&r2);
    let soon = matches!(click(&one(&r2), true), CardPress::Ignored("too-soon")) && here(&r2);
    wait_past_min();
    let deleted = matches!(click(&one(&r2), true), CardPress::Deleted { ok: 1, n: 1, partial: None, first_err: None }) && !here(&r2);
    let quarry = alloc::format!("{},{}", if armed { "armed" } else { "unarmed" }, if deleted { "deleted" } else { "kept" });
    // repeat (C2): `D` held — its repeats, and another key's press and release meanwhile, never confirm; after `D`'s
    // own release, its next press does
    card_disarm(&st);
    up(b'D', true);
    let k1 = matches!(key(b'D', &one(&r3)), CardPress::Armed { n: 1, .. });
    wait_past_min();
    let held = matches!(key(b'D', &one(&r3)), CardPress::Ignored("repeat"));
    down(b'x', true);
    up(b'x', true);
    let other = matches!(key(b'D', &one(&r3)), CardPress::Ignored("repeat")) && here(&r3);
    up(b'D', true);
    let kdel = matches!(key(b'D', &one(&r3)), CardPress::Deleted { ok: 1, .. }) && !here(&r3);
    up(b'D', true);
    let ign = k1 && held && other;
    // clickkey (C2/C3): armed by a click, confirmed by a fresh key press
    card_disarm(&st);
    let ck1 = matches!(click(&one(&r8), true), CardPress::Armed { n: 1, .. });
    wait_past_min();
    let clickkey = ck1 && matches!(key(b'D', &one(&r8)), CardPress::Deleted { ok: 1, .. }) && !here(&r8);
    up(b'D', true);
    // focus (C2a): armed by a click; the keyboard goes to another window (Quarry sees a key released there); `E` is
    // pressed there, its down taken by that window's door (Quarry never sees it); the keyboard comes back and `E`'s
    // repeat arrives: it does not confirm, and the file is kept
    card_disarm(&st);
    let f1 = matches!(click(&one(&r10), true), CardPress::Armed { n: 1, .. });
    up(b'q', false);
    wait_past_min();
    let focus = f1 && matches!(key(b'E', &one(&r10)), CardPress::Ignored("focus")) && here(&r10);
    up(b'E', true);
    // swap (C4): a different file put at the armed path between the presses — nothing deleted, armed again
    card_disarm(&st);
    let sw1 = matches!(click(&one(&r9), true), CardPress::Armed { n: 1, .. });
    let swapped = t.unlink(&r9, crate::fs::vfs::KERNEL_PRINCIPAL).is_ok() && fixture_new(&t, &r9, b"a different file, longer than the first");
    wait_past_min();
    let swap = sw1 && swapped && matches!(click(&one(&r9), true), CardPress::Armed { n: 1, changed: true }) && here(&r9);
    // rearm: the selection changed between the presses — nothing deleted, the new selection armed
    card_disarm(&st);
    let a4 = matches!(click(&one(&r4), true), CardPress::Armed { n: 1, .. });
    wait_past_min();
    let rearm = a4 && matches!(click(&[r4.clone(), r5.clone()], true), CardPress::Armed { n: 2, changed: false }) && here(&r4) && here(&r5);
    card_disarm(&st);
    // perm: Delete Permanently on a card path takes the two-press road (`do_delete`'s rule, F1): one press arms
    let perm = perm_takes_card_road(&one(&r5)) && matches!(click(&one(&r5), true), CardPress::Armed { n: 1, .. }) && here(&r5);
    card_disarm(&st);
    // dock: a drop on the Trash tile is refused with the reason and the file kept
    let dock = matches!(crate::video::dock::dnd_drop(&r6), Err(e) if e == crate::fs::trash::NO_TRASH_REASON) && here(&r6);
    // mixed: a card item and a home item in ONE Trash verb — the home item trashed, the card item refused and kept
    let mixed = match home {
        Some(h) => {
            let hp = join(h, "RTMIX.TXT");
            if fixture_new(&t, &hp, b"mixed") {
                made.push(hp.clone());
            }
            let o = trash_paths(&[r7.clone(), hp.clone()]);
            let deleted = !here(&r7) as usize;
            let line = alloc::format!("[trashed={} refused={} deleted={}]", o.moved.len(), o.card, deleted);
            let ok = o.moved.len() == 1 && o.card == 1 && deleted == 0 && o.other.is_none();
            for n in o.moved.iter() {
                let _ = crate::fs::trash::restore(n);
            }
            (line, ok)
        }
        None => (String::from("skip"), true),
    };
    let ok = nosession != "BAD" && label == "immediate" && armed && soon && deleted && ign && kdel && clickkey && focus && swap && rearm && perm && dock && mixed.1;
    let s = alloc::format!(
        "nosession={} label={} quarry={} soon={} repeat={},{} clickkey={} focus={} swap={} rearm={} perm={} dock={} mixed={}",
        nosession, label, quarry, if soon { "kept" } else { "BAD" }, if ign { "ignored" } else { "BAD" }, if kdel { "deleted" } else { "kept" },
        if clickkey { "deleted" } else { "BAD" }, if focus { "kept" } else { "BAD" }, if swap { "rearmed,kept" } else { "BAD" },
        if rearm { "kept" } else { "BAD" }, if perm { "armed" } else { "BAD" }, if dock { "refused" } else { "BAD" }, mixed.0
    );
    (s, ok)
}
