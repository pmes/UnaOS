// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Matrix — kernel-by-ruling R50
//!
//! QUARRY3 (rmbp-ledger B413, MACPARITY row 27) — QUICK LOOK. Space on Quarry's selection opens a floating panel
//! that shows the file WITHOUT opening an app; Space or Esc closes it; the arrows move the selection and the
//! panel follows. Quarry is the Finder by ruling (R50).
//!
//! NO SECOND RENDERER. The panel is drawn by the viewer the file's type opens with (`fs::assoc::opener_for` +
//! `openers::effective`, the one dispatch's decision):
//!
//! | opener | the panel's body |
//! | :--- | :--- |
//! | `facet` | `video::facet::decode_file` — Facet's decoder (PNG, and its foreign formats) scaled into the panel |
//! | `fileview` `textedit` | `video::fileview::quicklook_body` — the viewer's read, sanitise and painter |
//! | `markdown` `json` | the same, with the viewer's renderer (`richtext`) |
//! | film or sound (any opener) | the media program's first picture and facts (`poster`), made on its own time; a card until then; Return plays it |
//! | anything else | a card: the icon (APPRES for a program), the name, the type, the size |
//!
//! THE PANEL is DIALOG's family's chromeless overlay row (`wm::overlay_open`, the toast's and the shortcuts
//! overlay's shape): it never takes focus, so the keyboard stays with Quarry and the arrows keep moving its
//! selection, on both desktop families (OVERLAYARM2 B866); a build without one gets a titled native row (owner [`OWNER`]).
//!
//! The decode is I/O, so the key router only LATCHES a request; the panel renders on Quarry's service pass.
//! Wire, per preview: `[quarry] quicklook path=<p> type=<mime> via=<viewer> ms=<n>`.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::{theme, toolbar, wm, NodeKind, Pane, MODEL};

/// The panel's owner on aarch64 (a titled row there). In the kernel band, distinct from Quarry's.
pub const OWNER: u64 = wm::KERNEL_OWNER_BASE + 0x47;
const _: () = assert!(OWNER != super::OWNER);

enum Req {
    Show(String),
    Close,
}

struct Panel {
    win: wm::WinId,
    surf: Vec<u32>,
    w: usize,
    h: usize,
    /// Panel position (outer), for the press guard.
    x: usize,
    y: usize,
    path: String,
}

static REQ: crate::sync::Mutex<Option<Req>> = crate::sync::Mutex::new(None);
static PANEL: crate::sync::Mutex<Option<Panel>> = crate::sync::Mutex::new(None);
static OPEN: AtomicBool = AtomicBool::new(false);
/// WMCLOSEHOOK (rmbp-ledger B1038): the panel's row id, registered with wm's WINID registry so a close behind the panel's
/// back (the furniture disc, `wm::close_all_furniture`) clears it and runs [`close_hook`]; stored under the `PANEL` hold.
static WIN: AtomicU32 = AtomicU32::new(wm::WIN_NONE);
static SHOWN: AtomicU32 = AtomicU32::new(0);
/// [`landed`] and [`dropped`] as the panel last drew.
static POSTERS: AtomicU32 = AtomicU32::new(0);

pub(super) fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

fn request(r: Req) {
    *REQ.lock() = Some(r);
}
pub(super) fn session_end() {
    *REQ.lock() = None;
}

/// The selected list row's path (list focus only), or `None`.
fn selected() -> Option<String> {
    let g = MODEL.lock();
    let m = g.as_ref()?;
    if m.focus != Pane::List {
        return None;
    }
    let e = m.list.get(m.list_sel)?;
    Some(super::join(&m.cwd, &e.name))
}

/// Quarry's keys, asked first (after the rename field and the search field). `true` = consumed.
pub(super) fn key(c: u8) -> bool {
    let open = is_open();
    match c {
        b' ' => {
            if open {
                request(Req::Close);
                return true;
            }
            match selected() {
                Some(p) => {
                    request(Req::Show(p));
                    true
                }
                None => false,
            }
        }
        0x1b if open => {
            request(Req::Close);
            true
        }
        una_abi::KEY_RIGHT..=una_abi::KEY_UP if open => {
            let icons = toolbar::view() == toolbar::View::Icons;
            if icons {
                if !super::iconview::key(c) {
                    return true;
                }
            } else {
                if c == una_abi::KEY_RIGHT || c == una_abi::KEY_LEFT {
                    return true; // left/right do not leave the list while the panel shows it
                }
                let mut g = MODEL.lock();
                let Some(m) = g.as_mut() else { return true };
                if c == una_abi::KEY_UP {
                    m.list_sel = m.list_sel.saturating_sub(1);
                } else if m.list_sel + 1 < m.list.len() {
                    m.list_sel += 1;
                }
                m.settle();
            }
            if let Some(p) = selected() {
                request(Req::Show(p));
            }
            true
        }
        _ => false,
    }
}

/// A press on the panel: swallowed (it is a preview, not a target), and the keyboard stays with Quarry.
pub fn press_route(x: i32, y: i32) -> bool {
    if !is_open() || x < 0 || y < 0 {
        return false;
    }
    let (x, y) = (x as usize, y as usize);
    let inside = PANEL.try_lock().and_then(|p| p.as_ref().map(|p| x >= p.x && y >= p.y && x < p.x + p.w && y < p.y + p.h)).unwrap_or(false);
    if inside && wm::focus_asid() != super::OWNER {
        wm::focus_changed(super::OWNER);
    }
    inside
}

/// The panel's size for a `pw x ph` screen.
fn panel_size(pw: usize, ph: usize) -> (usize, usize) {
    ((pw * 9 / 20).max(crate::ui::px(320)).min(pw), (ph * 11 / 20).max(crate::ui::px(240)).min(ph))
}

fn fill(px: &mut [u32], stride: usize, h: usize, x: usize, y: usize, w: usize, hh: usize, c: u32) {
    for r in y..(y + hh).min(h) {
        for col in x..(x + w).min(stride) {
            px[r * stride + col] = c;
        }
    }
}

fn face() -> crate::video::text::Face {
    crate::video::metrics::native_face(crate::video::text::Face::Chrome)
}

fn line(px: &mut [u32], stride: usize, h: usize, x: usize, y: usize, s: &[u8], fg: u32, bold: bool) {
    crate::video::text::draw_text(px, stride, stride.saturating_sub(crate::ui::px(8)), h, x, y, s, fg, bold, face());
}

fn size_text(n: u64) -> String {
    if n >= 10 << 20 {
        alloc::format!("{} MB ({} bytes)", n >> 20, n)
    } else if n >= 10 << 10 {
        alloc::format!("{} KB ({} bytes)", n >> 10, n)
    } else {
        alloc::format!("{} bytes", n)
    }
}

/// A card: the icon, the name, then `facts`, one per line.
fn card(px: &mut [u32], w: usize, h: usize, top: usize, path: &str, dir: bool, facts: &[String]) {
    let s = crate::ui::px(128).min(h.saturating_sub(top) / 2);
    let x = crate::ui::px(24);
    let y = top + crate::ui::px(24);
    super::iconview::draw_icon(px, w, h, x, y, s, path, dir, face());
    let tx = x + s + crate::ui::px(24);
    let lh = face().cell_h() + crate::ui::px(4);
    let leaf = path.rsplit('/').next().unwrap_or(path);
    line(px, w, h, tx, y, leaf.as_bytes(), theme::text_primary(), true);
    for (i, f) in facts.iter().enumerate() {
        line(px, w, h, tx, y + (i + 1) * lh + crate::ui::px(4), f.as_bytes(), theme::text_secondary(), false);
    }
}

/// Copy a `bw x bh` body into the panel at `(x, y)`.
fn blit(px: &mut [u32], w: usize, h: usize, src: &[u32], bw: usize, bh: usize, x: usize, y: usize) {
    for r in 0..bh {
        if y + r >= h {
            break;
        }
        let n = bw.min(w.saturating_sub(x));
        px[(y + r) * w + x..(y + r) * w + x + n].copy_from_slice(&src[r * bw..r * bw + n]);
    }
}

/// The poster in the box `bw x bh` at `(x, y)`, centred; one made for a larger box (another card's) by its nearest pixels.
fn picture(px: &mut [u32], stride: usize, p: &super::poster::Poster, x: usize, y: usize, bw: usize, bh: usize) {
    if p.w == 0 || p.h == 0 || bw == 0 || bh == 0 {
        return;
    }
    let (mut w, mut h) = (p.w, p.h);
    if w > bw {
        (w, h) = (bw, (h * bw / w).max(1));
    }
    if h > bh {
        (w, h) = ((w * bh / h).max(1), bh);
    }
    let (x, y) = (x + (bw - w) / 2, y + (bh - h) / 2);
    for r in 0..h {
        let from = &p.px[r * p.h / h * p.w..][..p.w];
        let Some(to) = px.get_mut((y + r) * stride + x..(y + r) * stride + x + w) else { break };
        for (c, d) in to.iter_mut().enumerate() {
            *d = from[c * p.w / w];
        }
    }
}

/// **Render `path` into a `w x h` panel surface** with the viewer its type opens with. Returns
/// `(via, mime)`; `via` is the viewer that drew the body (`card` = no viewer for this type in this build, or the
/// viewer refused the file — the reason is on the card and the wire). Prints the per-preview wire line. `live`: a film's picture may be asked for (a fixture's card
/// starts no program).
pub(super) fn render_into(path: &str, px: &mut [u32], w: usize, h: usize, live: bool) -> (&'static str, String) {
    let t0 = crate::arch::ms();
    for p in px.iter_mut() {
        *p = theme::surface_content();
    }
    // QUARRYPRINCIPAL C4 (SR10298): as the person; a file they may not read shows its name and why, never a byte.
    let got = crate::fs::pathauth::Actor::person().map_err(|w| w.clause()).and_then(|a| match a.stat(path) {
        Ok(s) => Ok((a, s)),
        Err(e) => Err(a.why(path, &e)),
    });
    let (mt, st) = match got {
        Ok((a, s)) => (a, Some(s)),
        Err(why) => {
            let leaf = path.rsplit('/').next().unwrap_or(path);
            card(px, w, h, 0, path, false, &[crate::fs::pathauth::says(&pathauth_core::NO_LOOK, leaf, why)]);
            serial_println!("[quarry] quicklook path={} via=refused ({})", path, why);
            return ("refused", String::from("-"));
        }
    };
    let dir = st.as_ref().map(|s| matches!(s.kind, NodeKind::Dir)).unwrap_or(false);
    let size = st.as_ref().map(|s| s.size).unwrap_or(0);
    let mime = if dir { String::from("inode/directory") } else { mt.type_of(path).map(|t| t.0).unwrap_or_default() };
    // The title strip: the name and the type.
    let pad = crate::ui::px(8);
    let strip = face().cell_h() + 2 * pad;
    fill(px, w, h, 0, 0, w, strip, theme::surface_window());
    fill(px, w, h, 0, strip - 1, w, 1, theme::line_subtle());
    let leaf = path.rsplit('/').next().unwrap_or(path);
    let head = alloc::format!("{}   {}", leaf, mime);
    line(px, w, h, pad, pad, head.as_bytes(), theme::text_primary(), true);
    let (bx, by) = (pad, strip + pad);
    let (bw, bh) = (w.saturating_sub(2 * pad), h.saturating_sub(strip + 2 * pad));
    let opener = if dir { String::from("none") } else { mt.opener_for(path, &mime).map(|o| o.0).unwrap_or_else(|_| String::from("none")) };
    // a cut list opens in Stria and is read here as the text it is
    let eff = if mime == crate::fs::filetype::TEXT_EDL { String::from("fileview") } else { super::openers::effective(&opener, path) };
    let mut why: Option<String> = None;
    let via: &'static str = match eff.as_str() {
        #[cfg(feature = "facet")]
        "facet" => {
            let key = (String::from(path), size, st.as_ref().and_then(|s| s.mtime).unwrap_or(0) as i64, bw, bh, crate::prefs::session_gen());
            match picture_of(key, live, |img, ow, oh| blit(px, w, h, img, ow, oh, bx + bw.saturating_sub(ow) / 2, by + bh.saturating_sub(oh) / 2)) {
                Some(Ok(())) => "facet",
                Some(Err(e)) => {
                    why = Some(alloc::format!("Cannot show it: {}", e));
                    "card"
                }
                None => {
                    card(px, w, h, strip, path, false, &[String::from("Reading the picture..."), size_text(size)]);
                    "facet"
                }
            }
        }
        "fileview" | "textedit" | "markdown" | "json" => {
            let kind = if eff == "markdown" || eff == "json" { eff.as_str() } else { "" };
            match crate::video::fileview::quicklook_body(path, kind, bw, bh) {
                Ok((body, _rows)) => {
                    blit(px, w, h, &body, bw, bh, bx, by);
                    match eff.as_str() {
                        "markdown" => "markdown",
                        "json" => "json",
                        _ => "fileview",
                    }
                }
                Err(e) => {
                    why = Some(alloc::format!("viewer: {}", e));
                    "card"
                }
            }
        }
        // STRIACUT (SR10301): the media program makes the first picture and the facts (never this pass, never ring 0); the
        // panel is drawn again when they land (`service`).
        _ if mime.starts_with("video/") || mime.starts_with("audio/") => {
            let mtime = st.as_ref().and_then(|s| s.mtime).unwrap_or(0) as i64;
            let stored = mt.media_lines(path, mtime);
            let lh = face().cell_h() + crate::ui::px(4);
            let drawn = super::poster::with(&(path, size, mtime), bw, bh.saturating_sub(3 * lh), live, |p| {
                if p.px.is_empty() {
                    let mut facts = if p.lines.is_empty() { stored.clone() } else { p.lines.clone() };
                    facts.push(size_text(size));
                    if eff != "none" {
                        facts.push(String::from("Return plays it"));
                    }
                    card(px, w, h, strip, path, false, &facts);
                    return;
                }
                let foot = by + bh.saturating_sub(p.lines.len() * lh);
                picture(px, w, p, bx, by, bw, foot.saturating_sub(by + pad));
                for (i, l) in p.lines.iter().enumerate() {
                    line(px, w, h, bx, foot + i * lh, l.as_bytes(), theme::text_secondary(), false);
                }
            });
            if drawn.is_none() {
                let mut facts = stored;
                if facts.is_empty() && mime.starts_with("video/") {
                    facts.push(String::from("Video: reading the first frame..."));
                }
                facts.push(size_text(size));
                card(px, w, h, strip, path, false, &facts);
            }
            "stria"
        }
        _ => "card",
    };
    if via == "card" {
        let mut facts: Vec<String> = Vec::new();
        if dir {
            let n = super::collect(path).map(|(_, r)| r.len()).unwrap_or(0);
            facts.push(alloc::format!("Folder: {} items", n));
        } else {
            facts.push(alloc::format!("Kind: {}", mime));
            facts.push(size_text(size));
            facts.push(match &why {
                Some(w) => w.clone(),
                None => alloc::format!("No viewer for this type in this build (opener {})", opener),
            });
        }
        card(px, w, h, strip, path, dir, &facts);
    }
    serial_println!(
        "[quarry] quicklook path={} type={} via={} ms={}{}",
        path,
        mime,
        via,
        crate::arch::ms().saturating_sub(t0),
        why.map(|w| alloc::format!(" why={}", w.replace(' ', "_"))).unwrap_or_default()
    );
    (via, mime)
}

fn close(by: &str) {
    #[cfg(feature = "facet")]
    PICS.lock().made.clear();
    let p = PANEL.lock().take(); WIN.store(wm::WIN_NONE, Ordering::Release); // WMCLOSEHOOK (B1038): our own close clears the cell first, so wm runs no hook for it
    OPEN.store(false, Ordering::Relaxed);
    if let Some(p) = p {
        if p.win != wm::WIN_NONE {
            wm::close(p.win);
        }
        serial_println!("[quarry3] quicklook closed by={} path={} shown={}", by, p.path, SHOWN.load(Ordering::Relaxed));
        drop(p.surf); // after the row stopped naming it
    }
}

fn show(path: &str) {
    let mut g = PANEL.lock();
    if let Some(p) = g.as_mut() {
        if p.path == path {
            return;
        }
        let (w, h) = (p.w, p.h);
        render_into(path, &mut p.surf, w, h, true);
        p.path = String::from(path);
        let win = p.win;
        drop(g);
        SHOWN.fetch_add(1, Ordering::Relaxed);
        let _ = wm::present(win);
        return;
    }
    let Some(pi) = crate::video::panel_info_nonblocking() else { return };
    let (pw, ph) = (pi.width, pi.height);
    let (w, h) = panel_size(pw, ph);
    let mut surf: Vec<u32> = Vec::new();
    if surf.try_reserve_exact(w * h).is_err() {
        serial_println!("[quarry3] quicklook DECLINE reason=oom bytes={}", w * h * 4);
        return;
    }
    surf.resize(w * h, theme::surface_content());
    render_into(path, &mut surf, w, h, true);
    let (x, y) = (pw.saturating_sub(w) / 2, ph.saturating_sub(h) / 3);
    wm::focus_changed(super::OWNER); // before the panel's row: this raises Quarry, over a panel already there (STRIACUT, SR10301)
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    let win = wm::overlay_open(surf.as_ptr() as usize, w * h * 4, w, h, x, y);
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    let win = wm::create_at_native(OWNER, surf.as_ptr() as usize, w * h * 4, w as u32, h as u32, (w * 4) as u32, b"Quick Look", x + wm::BORDER(), y + wm::TITLE_H() + wm::BORDER());
    if win == wm::WIN_NONE {
        serial_println!("[quarry3] quicklook DECLINE reason=no-row");
        return;
    }
    // The Vec's heap buffer does not move when the Vec itself moves into the state.
    *g = Some(Panel { win, surf, w, h, x, y, path: String::from(path) }); WIN.store(win, Ordering::Release); wm::winid_register_close_hook(&WIN, "quicklook", close_hook); // WMCLOSEHOOK (B1038): the cell is published under the same PANEL hold as the panel
    drop(g);
    OPEN.store(true, Ordering::Relaxed);
    SHOWN.fetch_add(1, Ordering::Relaxed);
    let _ = wm::present(win);
    serial_println!("[quarry3] quicklook open win={} panel={}x{} at=({},{})", win, w, h, x, y);
}

/// Quarry's service pass: drain the latched request (the render is I/O, never in the router), and close the
/// panel when Quarry has gone.
pub(super) fn service() {
    super::millercols::service(); // COLUMNSVIEW (B436): the columns view's preview card renders on the same pass
    let gone = is_open() && !super::is_open();
    if gone {
        close("quarry-closed");
    }
    #[cfg(feature = "facet")]
    make_or_stop();
    if gone {
        return;
    }
    super::poster::service();
    let n = landed().wrapping_add(dropped());
    if POSTERS.swap(n, Ordering::AcqRel) != n && is_open() {
        rerender(); // STRIACUT (SR10301): a film's poster landed
    }
    let r = REQ.try_lock().and_then(|mut g| g.take());
    // The panel FOLLOWS the selection however it moved (an arrow, a press, a wheel, a search keystroke).
    let r = match r {
        Some(r) => r,
        None if is_open() => {
            let sel = MODEL.try_lock().and_then(|g| g.as_ref().and_then(|m| m.list.get(m.list_sel).map(|e| super::join(&m.cwd, &e.name))));
            let cur = PANEL.try_lock().and_then(|p| p.as_ref().map(|p| p.path.clone()));
            match (sel, cur) {
                (Some(s), Some(c)) if s != c => Req::Show(s),
                _ => return,
            }
        }
        None => return,
    };
    match r {
        Req::Close => close("key"),
        Req::Show(p) => show(&p),
    }
}

/// VIDEOPLAYER (B434): draw the panel's current file again (a film's poster landed).
fn rerender() {
    let mut g = PANEL.lock();
    let Some(p) = g.as_mut() else { return };
    let (w, h, path) = (p.w, p.h, p.path.clone());
    render_into(&path, &mut p.surf, w, h, true);
    let win = p.win;
    drop(g);
    let _ = wm::present(win);
}

/// The fixture: preview every sample in `dir` named in `names` into an off-glass surface. Returns
/// `(by a viewer, routed to a viewer this build carries, owed names)`.
pub(super) fn preview_set(dir: &str, names: &[&str]) -> (usize, usize, Vec<String>) {
    let (w, h) = (crate::ui::px(560), crate::ui::px(420));
    let mut surf: Vec<u32> = Vec::new();
    if surf.try_reserve_exact(w * h).is_err() {
        return (0, names.len(), Vec::new());
    }
    surf.resize(w * h, 0);
    let (mut viewer, mut routed) = (0usize, 0usize);
    let mut owed: Vec<String> = Vec::new();
    for n in names.iter() {
        let p = alloc::format!("{}/{}", dir, n);
        let mime = crate::fs::filetype::type_of(&p).0;
        let eff = super::openers::effective(&crate::fs::assoc::opener_for(&p, &mime).0, &p);
        let has_route = matches!(eff.as_str(), "facet" | "fileview" | "textedit" | "markdown" | "json") || mime.starts_with("video/") || mime.starts_with("audio/");
        if has_route {
            routed += 1;
        }
        let (via, _) = render_into(&p, &mut surf, w, h, false);
        if via != "card" {
            viewer += 1;
        } else {
            owed.push(String::from(*n));
        }
    }
    (viewer, routed, owed)
}

// ── WMCLOSEHOOK (rmbp-ledger B1038, BP-video-18 kept) — FILE-TAIL. A Log Out's `wm::close_all_furniture` (or the furniture
// disc) closed the panel's row behind its back: the panel kept its surface and a STALE `win`, and the service's
// `close("quarry-closed")` later handed that stale id to `wm::close`, which could name a re-issued stranger's row. `wm::close`
// now clears [`WIN`] and, after the drain with no wm lock held, runs this hook: under `PANEL`, the panel is taken iff no
// reopen published a new cell and its surface is the one the closed row seated; the surface is dropped outside the lock.
fn close_hook(_id: wm::WinId, surf: usize) {
    let p = {
        let mut g = PANEL.lock();
        if WIN.load(Ordering::Acquire) == wm::WIN_NONE && g.as_ref().map(|p| p.surf.as_ptr() as usize) == Some(surf) { g.take() } else { None }
    };
    if p.is_some() {
        OPEN.store(false, Ordering::Relaxed);
    }
    drop(p);
}

// ── PIXELSIZE (LEDGER SR10623): a picture is made on a task of its own, never on Quarry's pass ──

/// Counts what landed since the panel and the columns' card were drawn: posters and pictures.
pub(super) fn landed() -> u32 {
    super::poster::landed().wrapping_add(PICS_LANDED.load(Ordering::Acquire))
}

static PICS_LANDED: AtomicU32 = AtomicU32::new(0);

/// P42: counts the pictures that were asked for and are not made after all: a card or a panel that still waits for one asks again.
pub(super) fn dropped() -> u32 {
    PICS_DROPPED.load(Ordering::Acquire)
}

static PICS_DROPPED: AtomicU32 = AtomicU32::new(0);

/// A file as it was, the box it is drawn in and the session that asked: another person's picture is never found.
#[cfg(feature = "facet")]
type PicKey = (String, u64, i64, usize, usize, u32);

#[cfg(feature = "facet")]
struct Pics {
    /// The last two (the panel's and the columns' card's).
    made: Vec<(PicKey, Result<(Vec<u32>, usize, usize), String>)>,
    now: Option<PicKey>,
}

#[cfg(feature = "facet")]
static PICS: crate::sync::Mutex<Pics> = crate::sync::Mutex::new(Pics { made: Vec::new(), now: None });
/// What is wanted next: of a selection that moves on, the last.
#[cfg(feature = "facet")]
static MAKING: crate::video::wallpaper::Road<PicKey> = crate::video::wallpaper::Road::new("quicklook-pic", make_all);
/// The session the picture being made is for.
#[cfg(feature = "facet")]
static FOR: AtomicU32 = AtomicU32::new(0);

/// `f` over the picture of `key`; `None`: it is being made, and [`landed`] moves when it is. Not `live` (a fixture): made here.
#[cfg(feature = "facet")]
fn picture_of(key: PicKey, live: bool, f: impl FnOnce(&[u32], usize, usize)) -> Option<Result<(), String>> {
    let draw = |r: &Result<(Vec<u32>, usize, usize), String>| r.as_ref().map(|(p, w, h)| f(p, *w, *h)).map_err(|e| e.clone());
    if !live {
        return Some(draw(&make(&key, || false)));
    }
    let g = PICS.lock();
    if let Some((_, r)) = g.made.iter().find(|m| m.0 == key) {
        return Some(draw(r));
    }
    if g.now.as_ref() != Some(&key) || MAKING.unwanted() {
        MAKING.ask(false, |w| *w = Some(key));
    }
    None
}

#[cfg(feature = "facet")]
fn make(k: &PicKey, stop: fn() -> bool) -> Result<(Vec<u32>, usize, usize), String> {
    let a = crate::fs::pathauth::Actor::at_glass().map_err(|e| crate::video::facet::FacetError::Vfs(e).says())?;
    crate::video::facet::decode_file_as(&a, &k.0, u64::MAX, k.3, k.4, stop).map(|(p, w, h, _, _)| (p, w, h)).map_err(|e| e.says())
}

/// Each pass: a picture nobody looks at any more (the panel was closed, the selection moved on) is not made to its end nor
/// begun, and one that no core will ever make says so on its card.
///
/// P41: the locks here are taken in one order, [`PANEL`], [`PICS`], the road's request, as [`show`] takes them by way of
/// [`picture_of`]; `looked_at` takes the first (and the columns' own), so it is asked with neither of the others held.
#[cfg(feature = "facet")]
fn make_or_stop() {
    let looked_at = |k: &PicKey| (super::is_open() && super::millercols::wants(&k.0)) || (is_open() && PANEL.lock().as_ref().is_some_and(|p| p.path == k.0));
    let now = PICS.lock().now.clone();
    if now.is_some_and(|k| !looked_at(&k)) && !MAKING.unwanted() {
        MAKING.ask(true, |_| {});
    }
    MAKING.pass();
    let Some((ms, never)) = MAKING.waiting() else { return };
    let mut next = None;
    MAKING.ask(false, |w| next = w.clone());
    let Some(k) = next else { return };
    let looked = looked_at(&k);
    if looked && !(never && ms > crate::video::wallpaper::NO_CORE_MS) {
        return;
    }
    let mut mine = false; // (another may be asked for since)
    MAKING.ask(false, |w| {
        mine = w.as_ref() == Some(&k);
        if mine {
            *w = None;
        }
    });
    if mine && !looked {
        PICS_DROPPED.fetch_add(1, Ordering::AcqRel);
    } else if mine {
        made(&mut PICS.lock(), k, Err(String::from(crate::video::wallpaper::NO_CORE)));
    }
}

#[cfg(feature = "facet")]
fn made(g: &mut Pics, k: PicKey, r: Result<(Vec<u32>, usize, usize), String>) {
    if g.made.len() > 1 {
        drop(g.made.remove(0));
    }
    g.made.push((k, r));
    PICS_LANDED.fetch_add(1, Ordering::AcqRel);
}

#[cfg(feature = "facet")]
fn make_all(_: usize) {
    MAKING.work(|k| {
        FOR.store(k.5, Ordering::Release);
        let ended = || MAKING.unwanted() || crate::prefs::session_gen() != FOR.load(Ordering::Acquire);
        if ended() {
            PICS_DROPPED.fetch_add(1, Ordering::AcqRel);
            return;
        }
        PICS.lock().now = Some(k.clone());
        let r = make(&k, || {
            crate::video::wallpaper::breathe();
            MAKING.unwanted() || crate::prefs::session_gen() != FOR.load(Ordering::Acquire)
        });
        let mut g = PICS.lock();
        g.now = None;
        if ended() {
            PICS_DROPPED.fetch_add(1, Ordering::AcqRel);
        } else {
            made(&mut g, k, r);
        }
    });
}
