#![cfg_attr(not(test), no_std)]
#![cfg_attr(not(test), no_main)]
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERMETAL M1 (LEDGER SR66): `APPS/AETHER.ELF` — Aether, UnaOS's browser (CODEX §2: Aether owns the Web), as ONE
// ring-3 program on the image, in LUMEN.ELF's shape (LUMENAPP B323, R82). Peter (2026-10-05): "all the more reason
// to get aether working".
//
// WHAT IT IS. A window over one HTML page read off the volume. The parser, the cascade, the LAYOUT and the text are
// the shared no_std cores (seam `shared-core`): html_core (WHATWG tokenizer + tree construction into an arena DOM),
// css_core (Syntax 3, Selectors 4, the cascade sort — matched over html_core's arena through `style::El`),
// layout_core (LAYOUTCORE SR76, AETHERMETAL M2: the host engine's box generation, taffy style mapping, inline
// formatter, tables and margin collapsing — the SAME engine handlers/aether lays out with; M1's in-crate
// formatter is gone), font_core::ui (the engine the kernel's video::text and Lumen draw with, the DejaVu faces off
// the volume).
//
// PIPELINE. read (/system/doc/welcome.html, SYS_PATH_READ, else SYS_OPEN) → html_core::parse_document →
// style::compute (<style> + style="", every winning declaration through layout_core::css::apply_declaration) →
// layout_core::layout (box tree from the tag defaults, the cascade folded on, taffy + the inline formatter at the
// window's width, text measured by txt::Fonts) → paint::paint (the LayoutTree into a back buffer) → the surface →
// SYS_WIN_PRESENT. A resize lays out again at the new width; a scroll repaints.
//
// KEYS. Up/Down scroll a line (20 px), the wheel three, PageUp/PageDown (and Space) a window less one line,
// Home/End (and Cmd/Ctrl+Home/End) the top and the bottom. Esc, or the window's close, exits.
//
// WIRE. `:: AETHER: start src=<path|open|none> bytes=<n> font=<dejavu-sans font_kib=<n> faces=<n>[ missing=<face>:<absent|read|parse>:<code>,…]|font8x8 font_why=<w>> ::`
// once, then after the first paint ONE report the kernel's `tests aether` reads at the console seam (aether.rs):
// `:: AETHER: page <path> -> PASS|FAIL painted=<n> lines=<n> blocks=<n> elements=<n> rules=<n> doc_h=<n> ms=<n> ::`
// — `painted` the window's pixels that differ from the canvas colour, `lines` the line boxes of the page; PASS when
// the page was read and at least one line and one pixel were drawn (FAIL carries `reason=` first).
//
// AETHERMETAL M3 (LEDGER SR96): INTERACTION — the window answers the INPUT_EV ring's pointer and keys (R108's pane
// contract: a surface in, an input stream out, a resize). Model and wire in `ui.rs`; here, the dispatch:
//
// * POINTER (AETHERPTR, rmbp-ledger B543). The position is the one the kernel delivers: every INPUT_EV_MOUSE_ABS
//   carries the SYSTEM pointer in this window's pixels (una_abi's contract — x86 sends one after every relative
//   report and for every tablet report), so this program neither estimates a pointer nor draws one: the
//   compositor's sprite is the one pointer on the glass (flight 32: "there's 2 mouse cursors" was this program's
//   arrow beside it). CURSORSHAPE (rmbp-ledger B550): the SHAPE is asked of the compositor, never drawn here —
//   every hover hit asks `SYS_CURSOR_SHAPE` for the hand over a link, the text beam over selectable text (inside a
//   text box), the arrow anywhere else (and while a selection drag is held, the beam). Every move hit-tests with `layout_core::hit::hit` (the host's selection.rs hit test, one function
//   both rings call) at the delivered point: over an `a[href]` the status line names the href and `:: AETHER:
//   hover -> PASS href=<h> ::` is written once per link entered; a pointer outside the window hovers nothing.
// * CLICK (press + release, < 3 px between): over a link, NAVIGATE — the href resolved against the page's own
//   `file://` URL by `html_core::url` (WHATWG URL), a `file:` path read off the volume (its `/boot` twin too),
//   parsed, cascaded and laid out as the first page was; the old page's arena is freed. Session history is a list
//   of paths: Backspace / Left / mouse button 4 go Back, Right / button 5 Forward. Wire `:: AETHER: nav -> PASS
//   how=<click|enter|back|fwd> path=<p> lines=<n> hist=<i>/<n> ::` (FAIL carries `reason=`).
//   A page of the web reaches no `file:` address by link, picture or icon (`reason=file-refused`, SR10590); one the
//   person typed or gave opens.
// * DRAG (left button): SELECT — the anchor is the hit's nearest grapheme boundary at the press, the focus follows
//   the pointer, the highlight is painted (`paint::Mark`); past the window's top or bottom the page scrolls. On the
//   release `:: AETHER: select -> PASS chars=<n> ::`. The middle button drags the page (grab scroll); the wheel
//   scrolls three lines. Cmd+A selects all, the deselect action clears.
// * COPY: Ctrl+C (KEY_DOWN 0x03) or Cmd+C (INPUT_EV_ACTION 3) → `SYS_CLIP_SET` (LUMENUX's verb, LUMEN.ELF's copy):
//   `:: AETHER: clip -> PASS set=<rc> chars=<n> ::` (FAIL with the refusal's code: -EACCES when not focused).
// * KEYS. Tab focuses the next link (outlined, scrolled into view; `:: AETHER: focus -> PASS href=<h>
//   at=<x0>,<y>,<x1> ::` — the link's first text box in window pixels, what `tests aether` aims the pointer at),
//   Enter follows it. Ctrl+F (0x06) or `/` opens the FIND BAR over the page text: typing searches (SR109: the host model's simple case
//   folded), Enter steps to the next match, Esc closes; matches paint yellow, the current one orange. Esc with
//   nothing open exits, as before.
//
// THEME. UNAKEYS (rmbp-ledger B552): every colour over the page is a field of `theme::Theme` (theme.rs: Principia's
// `system.appearance.*` over the PREFS bus, the kernel palette's Light/Dark rows), read once at start and again when
// the store moves (`theme::due`, PrefChanged's ring-3 stand-in); the page's own initial colours are `theme::PAGE_*`.
// `:: AETHER: theme mode=<light|dark> accent=<name> bus=<0|-errno> ::` at start and on every change.
//
// AETHERMETAL4 (LEDGER SR109): THE CHROME — tabs, the omnibox, per-tab session history, find, bookmarks and history
// under the home, downloads, zoom — is `chrome.rs` over the host chrome's own model (and `store.rs`, the files).
// Here: every ring event goes through `chrome::input` first (`None` = taken; a pointer event comes back in PAGE px,
// below the chrome and under the zoom, so everything below reads the page's own CSS px); `App::w`/`App::h` are the
// page's LOGICAL size; `App::hist` is the tab's `SessionHistory`; `load` asks the chrome for the new-tab page and
// tells it what loaded; a link to a file Aether does not render is a download; the frame goes up through
// `chrome::blit` (the chrome on top, the page scaled under it).
//
// AETHERSIDETABS2 (LEDGER SR143): the page's ORIGIN is the chrome's (`Chrome::page_x`/`page_y`: (0, CHROME_H) with the
// tabs on top, (the side column's width, BAR_H) with them on the side); the frame loop hands `chrome::prefs` what
// `theme::due` saw (a PrefChanged under `aether.tabs.` re-reads `aether.tabs.layout`), so the switch is live. `load`
// has the page's icon fetched once (parts.rs) for the tab's favicon tile.

extern crate alloc;
// The host's test of the whole program (handlers/aether/Cargo.toml `elf_chrome`) has no font8x8 to link: a grid of blanks.
#[cfg(test)]
extern crate self as font8x8;
#[cfg(test)]
pub mod legacy {
    pub static BASIC_LEGACY: [[u8; 8]; 128] = [[0; 8]; 128];
}

mod sockets; // AETHERLOAD (SR10736): the program's sockets, `SOCKETS` at most
mod parts; // AETHERLOAD (LEDGER SR10730): the page's pictures and icon, fetched and decoded by worker threads
mod thread; // AETHERLOAD (SR10730): the threads and the lock
/// AETHER-ELF-FILE-REACH (SR10590): what a page may name, the host engine's own rule (handlers/aether/src/security/reach.rs).
#[allow(dead_code)] // `Road`'s script, module and worker rows: this program runs no script
#[path = "../../../../handlers/aether/src/security/reach.rs"]
mod reach;
mod security {
    pub(crate) use crate::reach;
}
mod net; // AETHERNET (LEDGER SR110): http:// and https:// pages — the net module's head has the mechanism
mod paint;
mod style;
mod sys;
mod theme;
mod txt;
mod ui;
mod elide; // FONTSIZE (SR10610): how much of a long text is shaped to be shown
mod chrome; // AETHERMETAL4 (SR109): the chrome (tabs, omnibox, history, bookmarks, downloads, zoom)
mod store; // AETHERMETAL4 (SR109): the chrome's files under the home (SYS_WHOAMI + SYS_PATH_*)
mod spool; // PDFRANGES (SR10656): where a network PDF too long to hold lies, sealed, while it is open
mod pdf; // PDF4KERNEL (rmbp-ledger B999): a PDF opens over pdf_core — the pdf module's head has the mechanism

use alloc::string::String;
use alloc::vec::Vec;
use html_core::NodeId;
use layout_core::hit::TextBox;
use layout_core::{FontSel, NodeMap};
use una_abi::{
    input_ev_payload, input_ev_type, input_ev_xy, INPUT_EV_ACTION, INPUT_EV_BUTTON, INPUT_EV_CLOSE_REQ, INPUT_EV_KEY_DOWN, INPUT_EV_MOUSE_ABS, INPUT_EV_WHEEL,
    INPUT_EV_WIN_RESIZE, KEY_DOWN, KEY_ESC, KEY_LEFT, KEY_RIGHT, KEY_UP, SYS_INPUT_POLL, SYS_WIN_CREATE,
    CURSOR_ARROW, CURSOR_HAND, CURSOR_TEXT, SYS_CURSOR_SHAPE,
};

use sys::{exit, now_ms, sleep_ms, sys, write};

#[cfg_attr(not(test), global_allocator)]
static HEAP: vein_ring3::heap::Heap = vein_ring3::heap::Heap::sbrk(); // MEMROOM (R8): the private copy moved to vein_ring3::heap (archived under wip/memroom/)

/// The compositor's window ceiling (FB_WIN_MAX_W/H on x86): the surface is always this stride.
pub const MAX_W: i32 = 288;
pub const MAX_H: i32 = 288;
const STRIDE: usize = MAX_W as usize * 4;
/// The page this M1 opens (staged by the builder), and its card twin under a UnaFS root.
const PAGES: [&[u8]; 2] = [b"/system/doc/welcome.html", b"/boot/system/doc/welcome.html"];
const PAGE_MAX: usize = 1024 * 1024;
/// One arrow-key step, px.
const STEP: f32 = 20.0;

const ACTION_LINE_START: u64 = 15;
const ACTION_LINE_END: u64 = 16;
const ACTION_PAGE_UP: u64 = 22;
const ACTION_PAGE_DOWN: u64 = 23;
const ACTION_TOP: u64 = 24;
const ACTION_BOTTOM: u64 = 25;
const ACTION_COPY: u64 = 3;
const ACTION_SELECT_ALL: u64 = 6;
const ACTION_DESELECT: u64 = 12;
/// A press and release closer than this (px, |dx| + |dy|) is a click; farther, a drag.
const DRAG_PX: i32 = 3;
/// How long a flash stays on the status line (ms).
const FLASH_MS: u64 = 2500;

/// The page the window shows when the file cannot be read (the reason is in it, and on the wire).
const MISSING: &str = "<!doctype html><title>Aether</title><style>body{color:#5a1010}</style>\
<h1>Aether</h1><p>The page <code>/system/doc/welcome.html</code> could not be read from the volume.</p>";

// ---- console lines --------------------------------------------------------------------------------
struct Line {
    b: [u8; 240],
    n: usize,
}
impl Line {
    fn new(s: &[u8]) -> Line {
        let mut l = Line { b: [0; 240], n: 0 };
        l.put(s);
        l
    }
    fn put(&mut self, s: &[u8]) -> &mut Self {
        for &c in s {
            if self.n < self.b.len() - 1 {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
        self
    }
    fn dec(&mut self, v: i64) -> &mut Self {
        if v < 0 {
            self.put(b"-");
        }
        let mut v = v.unsigned_abs();
        let mut d = [0u8; 20];
        let mut i = d.len();
        loop {
            i -= 1;
            d[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        self.put(&d[i..])
    }
    fn wire(&mut self) {
        self.b[self.n] = b'\n';
        write(&self.b[..self.n + 1]);
    }
}

// ---- the stack (AETHERDEEP, LEDGER SR10595) ------------------------------------------------------------

const _: () = assert!(style::NEED_STACK as u64 <= una_abi::USER_STACK_MAX);

/// The stack the build declared: `-z stack-size=` for the loader and `--defsym=__una_stack_bytes=` for here, one number in
/// arroyo (user-vug's cad has the shape: an absolute symbol out of reach of the PC-relative forms).
#[cfg(target_arch = "x86_64")]
fn stack_bytes() -> u64 {
    let v: u64;
    // SAFETY: loads a link-time constant into a register; no memory is touched.
    unsafe { core::arch::asm!("movabs {}, offset __una_stack_bytes", out(reg) v, options(nomem, nostack, preserves_flags)) };
    v
}
#[cfg(target_arch = "aarch64")]
fn stack_bytes() -> u64 {
    let v: u64;
    // SAFETY: as the x86 form: four moves of the symbol's absolute value, no memory touched.
    unsafe {
        core::arch::asm!(
            "movz {0}, #:abs_g3:__una_stack_bytes",
            "movk {0}, #:abs_g2_nc:__una_stack_bytes",
            "movk {0}, #:abs_g1_nc:__una_stack_bytes",
            "movk {0}, #:abs_g0_nc:__una_stack_bytes",
            out(reg) v,
            options(nomem, nostack, preserves_flags),
        )
    };
    v
}

// ---- the window -------------------------------------------------------------------------------------

/// The window landmarks: the RO info page at base + 0x4000, surface slot 0 at base + 0x5000 — an elf-model
/// program finds them at the FIXED slot base (RING3WIN), as LUMEN.ELF does.
#[cfg(target_arch = "x86_64")]
fn landmark_base() -> u64 {
    una_abi::USER_BASE_X86
}
#[cfg(not(target_arch = "x86_64"))]
fn landmark_base() -> u64 {
    match una_abi::args() {
        Some(a) if a.window_base() != 0 => a.window_base(),
        _ => {
            Line::new(b":: AETHER: no args page (window base unknown) ::").wire();
            exit(1)
        }
    }
}

/// `./arroyo test-aether-pages` builds the program with this: it says when a worker starts and leaves, how many sockets it holds and where
/// the page is scrolled to, and a worker that has fetched `/plant-panic.png` panics.
const PAGES_LANE: bool = option_env!("UNAOS_AETHER_PAGES").is_some();

/// A number used once: what a page and its parts come under (parts.rs).
fn number() -> u64 {
    static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed)
}

struct Page {
    /// AETHERLOAD (SR10730): [`number`].
    id: u64,
    /// AETHERLOAD (SR10733): who asked for it: what a reload asks as.
    by: net::Asker,
    doc: &'static html_core::Document,
    sty: style::Styled,
    tree: Option<style::Tree>,
    doc_h: f32,
    lines: usize,
    blocks: usize,
    bg: u32,
    // ---- AETHERMETAL M3 (SR96) ----
    /// The path this page was read from (the base its relative hrefs resolve against).
    path: String,
    /// Inherited paint per box (the painter's and the hit test's font).
    inks: NodeMap<paint::Ink>,
    /// Every text fragment in document coordinates, paint order (`layout_core::hit::text_boxes`).
    boxes: Vec<TextBox>,
    flat: ui::Flat,
    /// Per text box, the `a[href]` it sits in.
    box_link: Vec<Option<NodeId>>,
    /// Every `a[href]`, document order (Tab).
    links: Vec<NodeId>,
    /// PDF4KERNEL (B999): the open PDF this page shows instead of its (empty) document; dropped with the page.
    pdf: Option<pdf::View>,
    /// FONTSIZE (SR10610): the browser wrote this page, because nothing came from `path`.
    own: bool,
    /// FONTSIZE (SR10610): the bytes a page of the network came as, which is what is saved.
    source: Option<Vec<u8>>,
}

impl Page {
    /// Parse `html` (read from `path`) into a page of its own arena, cascade it at the window's size.
    fn open(html: &str, path: String, w: i32, h: i32) -> Page {
        // The arena outlives every handle into it (the layout tree's `N`s): it is freed by `free`, after them.
        let doc: &'static html_core::Document = alloc::boxed::Box::leak(alloc::boxed::Box::new(html_core::parse_document(html, html_core::ParseOpts::default())));
        let sty = style::compute(doc, w as f32, h as f32);
        let links = ui::links(doc);
        Page {
            id: number(),
            by: net::Asker::Person,
            doc,
            sty,
            tree: None,
            doc_h: 0.0,
            lines: 0,
            blocks: 0,
            bg: theme::PAGE_BG,
            path,
            inks: NodeMap::new(),
            boxes: Vec::new(),
            flat: ui::Flat::default(),
            box_link: Vec::new(),
            links,
            pdf: None,
            own: false,
            source: None,
        }
    }

    /// Drop the page and then its arena (nothing else holds a handle into it: links are `NodeId`s).
    fn free(self) {
        parts::forget(self.id);
        style::forget_images(self.doc);
        let doc = self.doc as *const html_core::Document as *mut html_core::Document;
        drop(self);
        // SAFETY: `doc` came from `Box::leak` in `open`; the only borrowers (the tree's node handles) were dropped
        // with `self` above.
        unsafe { drop(alloc::boxed::Box::from_raw(doc)) };
    }
}

struct App {
    win: i64,
    surf: *mut u8,
    flags: *const u32,
    w: i32,
    h: i32,
    scroll: f32,
    dirty: bool,
    relayout: bool,
    // ---- AETHERMETAL M3 (SR96) ----
    /// The delivered pointer (INPUT_EV_MOUSE_ABS, window px): `ptr` clamped into the window for the hit test,
    /// `raw` as delivered (outside the window it is negative or past w/h; `None` until the first one).
    ptr: (i32, i32),
    raw: Option<(i32, i32)>,
    buttons: u8,
    /// A left press is down: the travel since it, and whether it became a drag.
    pressed: bool,
    travel: i32,
    dragged: bool,
    /// The selection's anchor and (anchor, focus), offsets into `Page::flat`.
    anchor: Option<usize>,
    sel: Option<(usize, usize)>,
    hover: Option<NodeId>,
    /// The Tab-focused link (index into `Page::links`).
    focus: Option<usize>,
    find: Option<ui::Find>,
    flash: Option<Flash>,
    /// AETHERMETAL4 (SR109): the active tab's session history (the host model), and the chrome.
    hist: chrome::history::SessionHistory,
    ch: chrome::Chrome,
    // ---- AETHERLOAD (SR10735) ----
    /// What the active tab loads, while its last page is still on view.
    going: Option<Going>,
    /// Until then (`net::clock`) Esc was meant for a loading that has just ended.
    calm: u64,
}

/// A page on its way.
struct Going {
    /// What it comes under ([`parts::page`]).
    id: u64,
    path: String,
    how: &'static [u8],
    entry: Entry,
    by: net::Asker,
}

/// What a page that comes does to the tab's history.
enum Entry {
    /// A new entry after the present one.
    New,
    /// The present one stays (a reload).
    Same,
    /// The step to an entry the history has, and its URL.
    Step(i32, String),
}

/// What the status line says for a while.
struct Flash {
    text: String,
    address: Option<(String, Option<String>)>,
    until: u64,
}

impl App {
    fn max_scroll(&self, p: &Page) -> f32 {
        (p.doc_h - self.h as f32).max(0.0)
    }
    fn scroll_to(&mut self, v: f32, p: &Page) {
        let v = v.clamp(0.0, self.max_scroll(p));
        if v != self.scroll {
            self.scroll = v;
            self.dirty = true;
            if PAGES_LANE {
                Line::new(b":: AETHER: scroll y=").dec(v as i64).put(b" ::").wire();
            }
        }
    }
    /// Bring the document band [`top`, `bottom`) into the window above the status line.
    fn reveal(&mut self, top: f32, bottom: f32, p: &Page) {
        let view = (self.h - paint::status_h()) as f32;
        if top < self.scroll {
            self.scroll_to(top - 4.0, p);
        } else if bottom > self.scroll + view {
            self.scroll_to(bottom - view + 4.0, p);
        }
    }
    fn flash(&mut self, s: String) {
        self.flash = Some(Flash { text: s, address: None, until: now_ms() + FLASH_MS });
        self.dirty = true;
    }
    /// `text`, then an address (relative to `base` when there is one), shown by [`elide::address`].
    fn flash_address(&mut self, text: &str, address: String, base: Option<String>) {
        self.flash = Some(Flash { text: String::from(text), address: Some((address, base)), until: now_ms() + FLASH_MS });
        self.dirty = true;
    }
    /// Forget the per-page interaction (a new page, a relayout).
    fn reset_view(&mut self) {
        self.anchor = None;
        self.sel = None;
        self.hover = None;
        self.focus = None;
        self.pressed = false;
        self.dragged = false;
        self.dirty = true;
    }
    fn visible(&self) -> bool {
        (unsafe { self.flags.read_volatile() } & 2) == 0 // VUGMIN: bit 1 = every window hidden
    }
}

/// Lay the page out at the window's size with layout_core (the host's engine): the line boxes of every inline
/// formatting context are `lines`, the block-level boxes `blocks`, the root box's height `doc_h`.
fn lay(p: &mut Page, fonts: &mut txt::Fonts, w: i32, h: i32) {
    if p.doc.document_element().is_none() {
        p.tree = None;
        p.doc_h = 0.0;
        return;
    }
    // FONTSIZE (SR10610): on the allowance of the page's layouts.
    fonts.begin(txt::Part::Layout);
    let tree = layout_core::layout(&style::Doc(p.doc), &p.sty, fonts, (w as f32, h as f32));
    fonts.end(txt::Part::Layout);
    p.lines = tree.inline.values().map(|il| il.lines.len()).sum();
    p.blocks = tree
        .node_map
        .iter()
        .filter(|(id, n)| layout_core::DomNode::is_element(*n) && layout_core::is_block_level(&tree, **id))
        .count();
    p.doc_h = tree.taffy.layout(tree.root_node).map(|l| l.size.height).unwrap_or(0.0);
    p.bg = paint::canvas_bg(&tree);
    // AETHERMETAL M3 (SR96): what the pointer and the keys act on.
    p.inks = paint::inks(&tree);
    p.boxes = layout_core::hit::text_boxes(&tree);
    p.flat = ui::Flat::build(&tree, &p.boxes);
    p.box_link = ui::link_of(p.doc, &tree, &p.boxes);
    p.tree = Some(tree);
    if let Some(v) = p.pdf.as_mut() {
        p.doc_h = v.fit(w); // PDF4KERNEL (B999): the page stack, fitted to the width, is what scrolls
    }
}

// ---- AETHERMETAL M3 (SR96): the interaction ---------------------------------------------------------------

/// The shared hit test at window pixel `ptr`: document coordinates against the scroll, the caret measured in the
/// box's own face.
fn hit_at(p: &Page, fonts: &txt::Fonts, ptr: (i32, i32), scroll: f32) -> Option<layout_core::hit::Hit> {
    let tree = p.tree.as_ref()?;
    let (px, py) = (ptr.0 as f32, ptr.1 as f32 + scroll);
    let held = held_pointer(tree, &p.boxes, (px, py), scroll); // AETHERELFFIXEDSTICKY (SR9728): the pointer in each box's own (flow) space
    layout_core::hit::hit(
        tree,
        &p.boxes,
        |i| held(i),
        |i, text, b| {
            if b == 0 {
                return 0.0;
            }
            let (sel, size) = p.inks.get(&p.boxes[i].node).map(|k| (k.sel, k.size)).unwrap_or((FontSel::default(), 16.0));
            fonts.0.borrow_mut().measure(&text[..b.min(text.len())], sel, size)
        },
        |n: &style::N| n.id.0,
    )
}

/// The flat-text offset nearest the pointer.
fn flat_at(p: &Page, fonts: &txt::Fonts, ptr: (i32, i32), scroll: f32) -> Option<usize> {
    hit_at(p, fonts, ptr, scroll).map(|h| p.flat.at(h.index, h.near))
}

/// Re-hit the pointer for hover: the link under it (the hit must be INSIDE a box, not merely nearest), and the
/// pointer shape that answers it (CURSORSHAPE, B550): the hand over a link, the text beam over any other text box
/// (selectable text), the arrow off the text and outside the window.
fn hover_at(app: &mut App, p: &Page, fonts: &txt::Fonts) {
    let inside = app.raw.is_some_and(|(x, y)| x >= 0 && y >= 0 && x < app.w && y < app.h);
    let hit = if inside { hit_at(p, fonts, app.ptr, app.scroll).filter(|h| h.inside) } else { None };
    let link = hit.as_ref().and_then(|h| p.box_link.get(h.index).copied().flatten());
    cursor_shape(if link.is_some() {
        CURSOR_HAND
    } else if hit.is_some() {
        CURSOR_TEXT
    } else {
        CURSOR_ARROW
    });
    if link != app.hover {
        app.hover = link;
        app.dirty = true;
        if let Some(l) = link {
            let h = ui::href(p.doc, l);
            Line::new(b":: AETHER: hover -> PASS href=").put(cut(h.as_bytes(), 64)).put(b" ::").wire();
        }
    }
}

/// CURSORSHAPE (B550): ask the compositor for the pointer's shape. Called on every pointer event, uncached: the
/// kernel compares against the shape it shows, and a focus change resets it to the arrow behind this program's
/// back, so a ring-3 cache would go stale. The answer is ignored — on a kernel without the verb (-ENOSYS) the
/// pointer simply stays the arrow.
fn cursor_shape(shape: u64) {
    let _ = sys(SYS_CURSOR_SHAPE, shape, 0, 0, 0);
}

fn cut(b: &[u8], n: usize) -> &[u8] {
    &b[..b.len().min(n)]
}

/// An HTML-escaped copy of `s` (the error page quotes a path).
fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '&' => o.push_str("&amp;"),
            _ => o.push(c),
        }
    }
    o
}

/// Read `path` off the volume (its `/boot` twin when the root is the card): (bytes, the path that answered) or the
/// first refusal's code. It makes no request.
fn read_volume(path: &str) -> Result<(Vec<u8>, String), i64> {
    #[cfg(test)]
    if let Some(b) = net::stand::read_volume(path) {
        return Ok((b, String::from(path)));
    }
    let mut err = 0i64;
    let twin = alloc::format!("/boot{}", path);
    let tries: [&str; 2] = [path, if path.starts_with("/system/") { twin.as_str() } else { "" }];
    for t in tries.iter().filter(|t| !t.is_empty()) {
        let r = match vein_ring3::files::read_whole(t.as_bytes(), PAGE_MAX) {
            r => r, // past PAGE_MAX refused whole (SR10236)
        };
        match r {
            Ok(v) if !v.is_empty() => return Ok((v, String::from(*t))),
            Ok(_) => {}
            Err(e) => {
                if err == 0 {
                    err = e;
                }
            }
        }
    }
    Err(err)
}

/// Load `path` as the page, asked for by `by`, in place of whatever the tab was loading. AETHERLOAD (SR10735): a page of the network is
/// fetched by a worker and shown when it is there ([`frame`]); until then the last one stays, and works.
fn load(app: &mut App, page: &mut Page, fonts: &mut txt::Fonts, path: &str, how: &'static [u8], entry: Entry, by: net::Asker) {
    cancel(app);
    let mut g = Going { id: 0, path: String::from(path), how, entry, by };
    if net::is_net(path) {
        g.id = parts::fetch_page(path, &g.by);
        app.going = Some(g);
        app.ch.strip.update(app.ch.strip.active(), None, None, Some(true));
        app.flash = None; // the status line says what is loading
        app.dirty = true;
        Line::new(b":: AETHER: loading how=").put(how).put(b" path=").put(cut(path.as_bytes(), 72)).put(b" ::").wire();
        return;
    }
    page.pdf = None; // SR10656: its room, before another is read
    let fetched = if path == chrome::NEWTAB {
        parts::Fetched { got: Ok((pdf::Got::Bytes(chrome::newtab_html(app).into_bytes()), String::from(path))), ctype: None, lost: None } // SR109
    } else {
        pdf::read(path)
    };
    arrive(app, page, fonts, g, fetched);
}

/// AETHERLOAD (SR10735): the tab loads nothing any more, and its page stays. Whether it did.
fn cancel(app: &mut App) -> bool {
    let Some(g) = app.going.take() else { return false };
    parts::forget(g.id);
    app.ch.strip.update(app.ch.strip.active(), None, None, Some(false));
    app.dirty = true;
    Line::new(b":: AETHER: loading stopped how=").put(g.how).put(b" path=").put(cut(g.path.as_bytes(), 72)).put(b" ::").wire();
    true
}

/// Esc: the page on its way is given up, or else what the page on view still loads. Whether that is what Esc meant: something was
/// loading, or was a moment ago.
fn stop(app: &mut App, page: &Page) -> bool {
    if cancel(app) {
        app.calm = net::clock() + parts::LATE_MS;
        return true;
    }
    parts::stop(page.id) || net::clock() < app.calm
}

/// The page `g` names is there, or has failed: it takes the place of the last one. It is shown without its pictures and its icon: they
/// come later ([`frame`]).
fn arrive(app: &mut App, page: &mut Page, fonts: &mut txt::Fonts, g: Going, fetched: parts::Fetched) {
    let Going { path, how, entry, by, .. } = g;
    let path = path.as_str();
    if let Entry::Step(delta, _) = &entry {
        app.hist.go(*delta); // no other step was made meanwhile: each one cancels
    }
    page.pdf = None; // SR10656: this page's place is taken; its file goes, and its room, before another one is opened
    let source = match &fetched.got {
        Ok((pdf::Got::Bytes(b), _)) if net::is_net(path) => {
            let mut v = Vec::new();
            v.try_reserve_exact(b.len()).ok().map(|()| {
                v.extend_from_slice(b);
                v
            })
        }
        _ => None,
    };
    let (fetched, view) = pdf::take(path, fetched, fonts, app.w, app.h - paint::status_h()); // PDF4KERNEL (B999): a PDF opens as a pdf::View
    let (html, got, code) = match fetched {
        Ok((b, got)) => (String::from_utf8_lossy(&b).into_owned(), Some(got), 0),
        Err(e) if net::is_net(path) && net::why(e).is_some() => {
            let (head, why, _) = net::why(e).unwrap_or_default();
            let page = esc(&elide::address_text(path));
            (
                alloc::format!(
                    "<!doctype html><title>Aether</title><style>body{{color:#5a1010}}</style><h1>{head}</h1>\
<p>The page <code>{page}</code> was not loaded: {why}</p><p>Backspace goes back.</p>"
                ),
                None,
                e,
            )
        }
        Err(e) => (
            alloc::format!(
                "<!doctype html><title>Aether</title><style>body{{color:#5a1010}}</style><h1>Not found</h1>\
<p>The page <code>{}</code> could not be read from the {} (code {}).</p><p>Backspace goes back.</p>",
                esc(&elide::address_text(path)),
                if net::is_net(path) { "network" } else { "volume" }, // AETHERMETAL5: the omnibox's URLs and searches fetch
                e
            ),
            None,
            e,
        ),
    };
    let read = got.is_some();
    let mut new = Page::open(&html, got.unwrap_or_else(|| String::from(path)), app.w, app.h);
    new.pdf = view; // PDF4KERNEL (B999)
    new.own = !read;
    new.source = source;
    new.by = by;
    drop(html);
    let old = core::mem::replace(page, new);
    old.free();
    begin_parts(page, read && page.path != chrome::NEWTAB);
    fonts.new_page();
    lay(page, fonts, app.w, app.h);
    app.scroll = 0.0;
    app.find = None;
    app.reset_view();
    if matches!(entry, Entry::New) {
        app.hist.push_document(&page.path);
    }
    let mut l = Line::new(b":: AETHER: nav -> ");
    if read && (page.lines > 0 || page.pdf.is_some()) {
        l.put(b"PASS how=").put(how);
    } else {
        l.put(b"FAIL reason=").put(if read { b"no-lines" as &[u8] } else { b"no-page" }).put(b" code=").dec(code).put(b" how=").put(how);
    }
    l.put(b" path=").put(cut(page.path.as_bytes(), 72)).put(b" lines=").dec(page.lines as i64);
    l.put(b" hist=").dec(app.hist.index() as i64 + 1).put(b"/").dec(app.hist.len() as i64).put(b" ::");
    l.wire();
    match (read, chrome::url_of(&page.path)) {
        (true, url) if url.is_empty() => app.flash(page.path.clone()),
        (true, url) => app.flash_address("", url, None),
        _ => app.flash_address(net::why(code).filter(|_| net::is_net(path)).map_or("not found: ", |w| w.2), chrome::url_of(path), None),
    }
    app.ch.set_icon(app.ch.strip.active(), None); // the last page's; this one's is on its way
    chrome::loaded(app, page, read);
    if let Entry::Step(_, url) = &entry {
        chrome::traversed(app, page, url);
    }
}

/// AETHERLOAD (SR10730): the page's parts set out (parts.rs); a picture that leads nowhere has failed already.
fn begin_parts(page: &Page, icon: bool) {
    for id in parts::begin(page, icon) {
        style::put_image(page.doc, id, None);
    }
}

/// AETHERLOAD (SR10730): what came for `page`, shown in tab `tab`: its pictures are put where layout and paint find them. `None`:
/// nothing; else whether the page has to be laid out again. The icon's wire: `:: AETHER: favicon -> PASS w=<w> h=<h> src=<url> ::` /
/// `FAIL reason=<why> src=<url> ::`.
fn take_parts(ch: &mut chrome::Chrome, tab: u64, page: &Page) -> Option<bool> {
    let b = parts::take(page.id)?;
    let mut relay = false;
    for d in b.done {
        match (d.want, d.got) {
            (parts::Want::Picture(id), got) => {
                relay = true;
                style::put_image(page.doc, id, got.ok().and_then(|g| match g {
                    parts::Got::Picture(p) => Some(p),
                    _ => None,
                }));
            }
            (parts::Want::Icon, got) => {
                let mut l = Line::new(b":: AETHER: favicon -> ");
                match got {
                    Ok(parts::Got::Icon(w, h, tile)) => {
                        ch.set_icon(tab, Some(tile));
                        l.put(b"PASS w=").dec(w as i64).put(b" h=").dec(h as i64);
                    }
                    got => {
                        l.put(b"FAIL reason=").put(got.err().unwrap_or(b"decode"));
                    }
                }
                l.put(b" src=").put(cut(d.src.as_bytes(), 72)).put(b" ::").wire();
            }
            (parts::Want::Page | parts::Want::Trust | parts::Want::Files, _) => {} // under its own number, which is no page's (`parts::page`)
        }
    }
    if let Some((n, came)) = b.last {
        parts::said(n, came);
    }
    Some(relay)
}

/// AETHERLOAD (SR10730): the page laid out again because pictures came, under the hands of whoever reads it: the text at the top of the
/// window stays there, a panel keeps its scroll, and while the text is the same so do the selection, the matches and the pointer's hold.
fn relay(app: &mut App, page: &mut Page, fonts: &mut txt::Fonts) {
    let panels: Vec<(usize, (f32, f32))> = page.tree.as_ref().map_or(Vec::new(), |t| t.scroll.iter().filter_map(|(k, v)| Some((t.node_map.get(k)?.id.0, *v))).collect());
    let old = core::mem::take(&mut page.flat);
    let top = page.boxes.iter().position(|b| b.bottom > app.scroll).filter(|_| app.scroll > 0.0).map(|i| (old.at(i, 0), page.boxes[i].top));
    lay(page, fonts, app.w, app.h);
    if let Some(t) = page.tree.as_mut().filter(|_| !panels.is_empty()) {
        for (id, (x, y)) in panels {
            let k = t.node_map.iter().find(|(_, n)| n.id.0 == id).map(|(k, _)| *k);
            if let Some(k) = k {
                layout_core::scroll::set_offset(t, k, x, y);
            }
        }
        page.boxes = layout_core::hit::text_boxes(t);
    }
    app.dirty = true;
    if page.flat.text == old.text {
        if let Some((i, was)) = top.and_then(|(at, was)| Some((page.flat.box_at(at)?, was))) {
            app.scroll += page.boxes[i].top - was;
        }
        app.scroll = app.scroll.clamp(0.0, app.max_scroll(page));
    } else {
        let (focus, scroll) = (app.focus, app.scroll);
        app.reset_view();
        app.focus = focus;
        find_refresh(app, page, false);
        app.scroll = scroll.clamp(0.0, app.max_scroll(page)); // the matches are found again, and not gone to
    }
    if !app.pressed && !app.ch.over() {
        hover_at(app, page, fonts);
    }
}

/// A link of `page` asks for an address: the page does, and the person where the browser wrote the page.
fn asker(page: &Page) -> net::Asker {
    if page.own || page.path == chrome::NEWTAB { net::Asker::Person } else { net::asker(&page.path) }
}

/// Follow the page's own link `href` (a click, Enter).
fn follow_link(app: &mut App, page: &mut Page, fonts: &mut txt::Fonts, href: &str, how: &'static [u8]) {
    let (to, by) = (net::link(&page.path, href), asker(page));
    go_to(app, page, fonts, to, href, how, by);
}

/// Open `address`, the person's (the address field, the command line, a second launch).
fn open_given(app: &mut App, page: &mut Page, fonts: &mut txt::Fonts, address: &str, how: &'static [u8]) {
    let to = net::given(&page.path, address);
    go_to(app, page, fonts, to, address, how, net::Asker::Person);
}

/// Go where `href` came out, `to`, from the current page, for `by`.
#[allow(clippy::too_many_arguments)]
fn go_to(app: &mut App, page: &mut Page, fonts: &mut txt::Fonts, to: net::To, href: &str, how: &'static [u8], by: net::Asker) {
    match to {
        Err(r) => {
            Line::new(b":: AETHER: nav -> FAIL reason=").put(r).put(b" how=").put(how).put(b" href=").put(cut(href.as_bytes(), 64)).put(b" ::").wire();
            app.flash_address("cannot open ", String::from(href), chrome::base_of(page));
        }
        Ok((path, frag)) if path == page.path && frag.is_some() => {
            cancel(app);
            // Same document: scroll to the element with that id (its first text box); a same-document entry (SR109).
            let id = frag.unwrap_or_default();
            let top = scroll_to_frag(app, page, &id);
            app.hist.push_same_document(&alloc::format!("{}#{}", page.path, id), None);
            let mut l = Line::new(b":: AETHER: nav -> ");
            l.put(if top { b"PASS" as &[u8] } else { b"FAIL reason=no-anchor" }).put(b" how=").put(how);
            l.put(b" path=").put(cut(page.path.as_bytes(), 72)).put(b" frag=").put(cut(id.as_bytes(), 32)).put(b" ::");
            l.wire();
        }
        Ok((path, _)) if chrome::is_download(&path) => chrome::download(app, &path, b"link"), // SR109
        Ok((path, _)) => load(app, page, fonts, &path, how, Entry::New, by),
    }
}

/// Scroll to the element with id `id` (its first text box); whether there was one.
fn scroll_to_frag(app: &mut App, page: &Page, id: &str) -> bool {
    let target = page.doc.descendants(html_core::Document::ROOT).find(|&n| page.doc.element(n).is_some_and(|e| e.attr("id") == Some(id)));
    let top = target.and_then(|t| {
        page.boxes.iter().position(|b| {
            page.tree.as_ref().and_then(|tr| tr.node_map.get(&b.node)).is_some_and(|n| {
                let mut c = Some(n.id);
                while let Some(x) = c {
                    if x == t {
                        return true;
                    }
                    c = page.doc.parent(x);
                }
                false
            })
        })
    });
    if let Some(i) = top {
        let b = page.boxes[i];
        app.scroll_to(b.top - 4.0, page);
    }
    top.is_some()
}

fn back(app: &mut App, page: &mut Page, fonts: &mut txt::Fonts) {
    chrome::traverse(app, page, fonts, -1); // SR109: the tab's SessionHistory
}

fn forward(app: &mut App, page: &mut Page, fonts: &mut txt::Fonts) {
    chrome::traverse(app, page, fonts, 1);
}

/// Tab: focus the next link, scroll it into view, say where its first text box is.
fn focus_next(app: &mut App, page: &Page) {
    if page.links.is_empty() {
        Line::new(b":: AETHER: focus -> FAIL reason=no-links ::").wire();
        return;
    }
    let k = app.focus.map_or(0, |k| (k + 1) % page.links.len());
    app.focus = Some(k);
    app.dirty = true;
    let link = page.links[k];
    let h = ui::href(page.doc, link);
    match page.box_link.iter().position(|l| *l == Some(link)) {
        Some(i) => {
            let b = page.boxes[i];
            app.reveal(b.top, b.bottom, page);
            let y = ((b.top + b.bottom) / 2.0 - app.scroll) as i64;
            let mut l = Line::new(b":: AETHER: focus -> PASS href=");
            let ((x0, wy), (x1, _)) = (chrome::to_window(app, b.x + 1.0, y as f32), chrome::to_window(app, b.x + b.w, 0.0)); // SR109: window px
            l.put(cut(h.as_bytes(), 48)).put(b" at=").dec(x0).put(b",").dec(wy).put(b",").dec(x1).put(b" ::");
            l.wire();
        }
        None => {
            Line::new(b":: AETHER: focus -> FAIL reason=not-painted href=").put(cut(h.as_bytes(), 48)).put(b" ::").wire();
        }
    }
    app.flash_address("", h, chrome::base_of(page));
}

/// Ctrl+C / Cmd+C: the selection to the compositor's clipboard (SYS_CLIP_SET).
fn copy(app: &mut App, page: &Page) {
    let Some((a, b)) = app.sel.filter(|(a, b)| a != b) else {
        Line::new(b":: AETHER: clip -> FAIL reason=no-selection ::").wire();
        app.flash(String::from("nothing selected"));
        return;
    };
    let text = page.flat.slice(a, b);
    let chars = text.chars().count();
    let t = ui::clip_text(text);
    let r = sys(una_abi::SYS_CLIP_SET, t.as_ptr() as u64, t.len() as u64, 0, 0);
    let mut l = Line::new(b":: AETHER: clip -> ");
    l.put(if r >= 0 { b"PASS" as &[u8] } else { b"FAIL reason=refused" });
    l.put(b" set=").dec(r).put(b" chars=").dec(chars as i64).put(b" ::");
    l.wire();
    app.flash(if r >= 0 { alloc::format!("copied {} chars", chars) } else { alloc::format!("copy refused ({})", r) });
}

/// Re-run the find over the page text; `step` moves to the next match.
fn find_refresh(app: &mut App, page: &Page, step: bool) {
    let Some(f) = app.find.as_mut() else { return };
    if step {
        if !f.hits.is_empty() {
            f.cur = (f.cur + 1) % f.hits.len();
        }
    } else {
        f.hits = page.flat.find(&f.q);
        let scroll = app.scroll;
        f.cur = f.hits.iter().position(|&(h, _)| page.flat.box_at(h).is_some_and(|i| page.boxes[i].top >= scroll)).unwrap_or(0);
    }
    let at = f.hits.get(f.cur).map(|h| h.0);
    let (n, cur) = (f.hits.len(), f.cur);
    if step {
        let mut l = Line::new(b":: AETHER: find -> ");
        l.put(if n > 0 { b"PASS" as &[u8] } else { b"FAIL reason=no-match" }).put(b" hits=").dec(n as i64).put(b" cur=").dec(cur as i64 + 1).put(b" ::");
        l.wire();
    }
    if let Some(i) = at.and_then(|o| page.flat.box_at(o)) {
        let b = page.boxes[i];
        app.reveal(b.top, b.bottom, page);
    }
    app.dirty = true;
}

/// The highlights for the painter: find matches, then the selection on top.
fn marks(app: &App, page: &Page) -> NodeMap<Vec<paint::Mark>> {
    let mut m = NodeMap::new();
    if let Some(f) = &app.find {
        for (k, &(h, e)) in f.hits.iter().enumerate() {
            let kind = if k == f.cur { paint::MarkKind::FindCur } else { paint::MarkKind::Find };
            page.flat.marks(&page.boxes, h, e, kind, &mut m);
        }
    }
    if let Some((a, b)) = app.sel {
        page.flat.marks(&page.boxes, a, b, paint::MarkKind::Select, &mut m);
    }
    m
}

/// AETHERLOAD (SR10735): what the status line says before the address of a page on its way (wording for the owner).
const LOADING: &str = "Loading... ";
/// And while it has not begun because other tabs load; in place of a tab's name too (wording for the owner).
const WAITING: &str = "Waiting for other tabs... ";

/// Whether the link `l` leads to `path`.
fn leads_to(page: &Page, l: NodeId, path: &str) -> bool {
    net::link(&page.path, &ui::href(page.doc, l)).is_ok_and(|r| r.0 == path)
}

/// Over the page: the focused link's outline and the status line (the pointer is the compositor's sprite).
fn overlay(app: &App, page: &Page, cv: &mut paint::Canvas, fonts: &txt::Fonts) {
    if let Some(link) = app.focus.and_then(|k| page.links.get(k).copied()) {
        for (i, b) in page.boxes.iter().enumerate() {
            if page.box_link[i] == Some(link) {
                let (dx, dy) = page.tree.as_ref().map_or((0.0, 0.0), |t| paint::held_shift(t, b.ifc, app.scroll)); // AETHERELFFIXEDSTICKY (SR9728): where the box is painted
                let y = (b.top + dy - app.scroll) as i32;
                paint::outline(cv, (b.x + dx) as i32 - 1, y, b.w as i32 + 2, (b.bottom - b.top) as i32, theme::cur().focus);
            }
        }
    }
    if let Some(f) = &app.find {
        let s = if f.hits.is_empty() {
            alloc::format!("Find: {}_", f.q)
        } else {
            alloc::format!("Find: {}_  {}/{}", f.q, f.cur + 1, f.hits.len())
        };
        paint::status(cv, fonts, &s, None, !f.q.is_empty() && f.hits.is_empty());
    } else if let Some(g) = app.going.as_ref().filter(|g| app.flash.is_none() && app.hover.is_none_or(|l| leads_to(page, l, &g.path))) {
        // AETHERLOAD (SR10735): here and not in the address field, which says whose the page on view is: a page must not be able to have
        // another's address over itself by a link that is slow to answer.
        let says = if app.ch.stands.contains(&app.ch.strip.active()) { WAITING } else { LOADING };
        paint::status(cv, fonts, says, Some((&chrome::url_of(&g.path), None)), false);
    } else if let Some(l) = app.hover {
        paint::status(cv, fonts, "", Some((&ui::href(page.doc, l), chrome::base_of(page).as_deref())), false);
    } else if let Some(f) = &app.flash {
        paint::status(cv, fonts, &f.text, f.address.as_ref().map(|(a, b)| (a.as_str(), b.as_deref())), false);
    } else if let Some(v) = &page.pdf {
        paint::status(cv, fonts, &v.status(app.scroll, app.h - paint::status_h()), None, false); // PDF4KERNEL (B999): "Page p / n"
    }
}

/// One event of the ring that the chrome left to the page.
fn page_input(app: &mut App, page: &mut Page, fonts: &mut txt::Fonts, ev: u64) {
    let p = input_ev_payload(ev);
    let page_step = (app.h as f32 - STEP).max(STEP);
    match input_ev_type(ev) {
        // The find bar takes the typing while it is open (arrows still scroll).
        INPUT_EV_KEY_DOWN if app.find.is_some() && !matches!(p as u8, KEY_UP | KEY_DOWN) => match p as u8 {
            KEY_ESC => {
                app.find = None;
                app.dirty = true;
            }
            b'\n' | b'\r' => find_refresh(app, page, true),
            0x08 | 0x7F => {
                if let Some(f) = app.find.as_mut() {
                    f.q.pop();
                }
                find_refresh(app, page, false);
            }
            c @ 0x20..=0x7E => {
                if let Some(f) = app.find.as_mut() {
                    if f.q.len() < 48 {
                        f.q.push(c as char);
                    }
                }
                find_refresh(app, page, false);
            }
            _ => {}
        },
        INPUT_EV_KEY_DOWN => match p as u8 {
            KEY_ESC if stop(app, page) => app.flash(String::from("stopped")), // AETHERLOAD (SR10730): what the page still loads, first
            KEY_ESC if app.sel.is_some() || app.focus.is_some() => {
                app.sel = None;
                app.focus = None;
                app.dirty = true;
            }
            KEY_ESC => quit(0),
            KEY_UP => app.scroll_to(app.scroll - STEP, page),
            KEY_DOWN => app.scroll_to(app.scroll + STEP, page),
            b' ' => app.scroll_to(app.scroll + page_step, page),
            // M3: links, history, find, copy.
            b'\t' => focus_next(app, page),
            b'\n' | b'\r' => {
                if let Some(l) = app.focus.and_then(|k| page.links.get(k).copied()) {
                    let h = ui::href(page.doc, l);
                    follow_link(app, page, fonts, &h, b"enter");
                }
            }
            0x08 | 0x7F | KEY_LEFT => back(app, page, fonts),
            KEY_RIGHT => forward(app, page, fonts),
            0x06 | b'/' => {
                app.find = Some(ui::Find::default());
                app.dirty = true;
            }
            0x03 => copy(app, page),
            _ => {}
        },
        INPUT_EV_ACTION if matches!(p, ACTION_COPY | ACTION_SELECT_ALL | ACTION_DESELECT) => match p {
            ACTION_COPY => copy(app, page),
            ACTION_SELECT_ALL => {
                app.sel = Some((0, page.flat.text.len()));
                app.dirty = true;
            }
            _ => {
                app.sel = None;
                app.dirty = true;
            }
        },
        INPUT_EV_MOUSE_ABS => {
            // AETHERPTR (B543): the system pointer in window px; the motion is the step from the last one.
            let (nx, ny) = input_ev_xy(p);
            let (dx, dy) = app.raw.map_or((0, 0), |(x, y)| (nx - x, ny - y));
            app.raw = Some((nx, ny));
            if app.buttons & 4 != 0 {
                app.scroll_to(app.scroll - dy as f32, page); // the middle button drags the page
            } else if app.pressed {
                // A selection dragged past the window's edge scrolls the page under it, by the travel out there.
                if ny < 0 && dy < 0 {
                    app.scroll_to(app.scroll + dy as f32, page);
                } else if ny > app.h - 1 && dy > 0 {
                    app.scroll_to(app.scroll + dy as f32, page);
                }
            }
            app.ptr = (nx.clamp(0, app.w - 1), ny.clamp(0, app.h - 1));
            app.dirty = true;
            if app.pressed {
                app.travel += dx.abs() + dy.abs();
                if app.travel >= DRAG_PX {
                    app.dragged = true;
                }
            }
            if app.pressed && app.dragged {
                cursor_shape(CURSOR_TEXT); // CURSORSHAPE (B550): a selection drag is text under the pointer
                if let (Some(a), Some(f)) = (app.anchor, flat_at(page, fonts, app.ptr, app.scroll)) {
                    app.sel = Some((a, f));
                }
            } else {
                hover_at(app, page, &fonts);
            }
        }
        INPUT_EV_BUTTON => {
            let (m, was) = (p as u8, app.buttons);
            app.buttons = m;
            if m & 1 != 0 && was & 1 == 0 {
                app.pressed = true;
                app.travel = 0;
                app.dragged = false;
                app.anchor = flat_at(page, fonts, app.ptr, app.scroll);
                app.sel = None;
                app.dirty = true;
            }
            if m & 1 == 0 && was & 1 != 0 && app.pressed {
                app.pressed = false;
                if app.dragged {
                    if let Some((a, b)) = app.sel.filter(|(a, b)| a != b) {
                        let n = page.flat.slice(a, b).chars().count();
                        Line::new(b":: AETHER: select -> PASS chars=").dec(n as i64).put(b" ::").wire();
                        app.flash(alloc::format!("{} chars selected", n));
                    }
                    hover_at(app, page, &fonts);
                } else {
                    hover_at(app, page, &fonts);
                    if let Some(l) = app.hover {
                        let h = ui::href(page.doc, l);
                        follow_link(app, page, fonts, &h, b"click");
                    }
                }
            }
            if m & 8 != 0 && was & 8 == 0 {
                back(app, page, fonts);
            }
            if m & 16 != 0 && was & 16 == 0 {
                forward(app, page, fonts);
            }
        }
        INPUT_EV_ACTION => match p {
            ACTION_PAGE_UP => app.scroll_to(app.scroll - page_step, page),
            ACTION_PAGE_DOWN => app.scroll_to(app.scroll + page_step, page),
            ACTION_TOP | ACTION_LINE_START => app.scroll_to(0.0, page),
            ACTION_BOTTOM | ACTION_LINE_END => app.scroll_to(f32::MAX, page),
            _ => {}
        },
        INPUT_EV_WHEEL => {
            let n = p as u8 as i8 as f32; // positive = toward the top (Lumen's sense)
            let rest = wheel_panels(app, page, -n * 3.0 * STEP); // AETHERELFPANELSCROLL (SR9729): the panel under the pointer first
            app.scroll_to(app.scroll + rest, page);
        }
        INPUT_EV_WIN_RESIZE => {
            let w = (((p >> 16) & 0xffff) as i32).clamp(64, MAX_W);
            let h = ((p & 0xffff) as i32).clamp(64, MAX_H);
            if w != app.w || h != app.h {
                app.relayout = w != app.w;
                app.w = w;
                app.h = h;
                app.dirty = true;
            }
        }
        INPUT_EV_CLOSE_REQ => quit(0), // the WM asks us to quit: nothing unsaved
        _ => {}
    }
}

/// The page brought up to date for this frame: the one the tab was loading, its parts that came, and a layout when something asks for one.
fn frame(app: &mut App, page: &mut Page, fonts: &mut txt::Fonts) {
    parts::front(app.going.as_ref().map_or(0, |g| g.id));
    parts::tend();
    chrome::stands(app);
    chrome::parked_parts(app);
    if let Some(got) = app.going.as_ref().filter(|_| !app.pressed).and_then(|g| parts::page(g.id)) {
        if let Some(g) = app.going.take() {
            arrive(app, page, fonts, g, got);
            app.calm = net::clock() + parts::LATE_MS;
        }
    }
    let tab = app.ch.strip.active();
    // While a button is down nothing moves under it: the release is at the link the press was at.
    let came = if app.pressed { None } else { take_parts(&mut app.ch, tab, page) };
    app.dirty |= came.is_some();
    // FONTSIZE (SR10610): the last layout ran out of its frame's budget and put some text off.
    let owed = fonts.owed_layout();
    app.dirty |= owed | fonts.owed_paint(); // or a paint left glyphs blank
    if app.relayout || owed {
        lay(page, fonts, app.w, app.h);
        app.relayout = false;
        app.scroll = app.scroll.clamp(0.0, app.max_scroll(page));
        app.reset_view(); // the text boxes moved: selection offsets and the hover are stale
        find_refresh(app, page, false);
    } else if came == Some(true) {
        relay(app, page, fonts);
    }
}

#[cfg_attr(not(test), no_mangle)]
#[cfg_attr(not(test), link_section = ".text.entry")]
pub extern "C" fn _start() -> ! {
    let _ = &APP_NOTE;
    if let Some((path, text)) = vein_ring3::drill::asked() {
        vein_ring3::drill::end(store::write(&path, &text).is_saved());
    }
    if stack_bytes() < style::NEED_STACK as u64 {
        // AETHERDEEP (SR10595): a page nested to the limit could run off the stack.
        Line::new(b":: AETHER: stack=").dec(stack_bytes() as i64).put(b" need=").dec(style::NEED_STACK as i64).put(b" -> FAIL ::").wire();
        exit(1);
    }
    let base = landmark_base();
    let t0 = now_ms();
    // The window first (a launch during the desktop's own start may meet a busy compositor: retry for 5 s).
    let mut win = sys(SYS_WIN_CREATE, MAX_W as u64, MAX_H as u64, 0, 0);
    let mut tries = 0;
    while win < 0 && tries < 50 {
        sleep_ms(100);
        win = sys(SYS_WIN_CREATE, MAX_W as u64, MAX_H as u64, 0, 0);
        tries += 1;
    }
    if win < 0 {
        let mut l = Line::new(b":: AETHER: SYS_WIN_CREATE refused code=");
        l.dec(win).put(b" ::");
        l.wire();
        exit(1);
    }
    sys::WINDOW.store(win as u64, core::sync::atomic::Ordering::Relaxed);
    pdf::begin(win); // SR10656: what an Aether that did not end well left on the disk, and how much memory there is with no page open
    let mut app = App {
        win,
        surf: (base + 0x5000) as *mut u8,
        flags: unsafe { ((base + 0x4000) as *const u32).add(0x20 / 4) },
        w: MAX_W,
        h: MAX_H - chrome::chrome_h(), // SR109: the page's logical size, below the chrome at 100 %
        scroll: 0.0,
        dirty: true,
        relayout: false,
        ptr: (MAX_W / 2, MAX_H / 2),
        raw: None,
        buttons: 0,
        pressed: false,
        travel: 0,
        dragged: false,
        anchor: None,
        sel: None,
        hover: None,
        focus: None,
        find: None,
        flash: None,
        hist: chrome::history::SessionHistory::new(),
        ch: chrome::Chrome::new(),
        going: None,
        calm: 0,
    };

    // The page off the volume.
    let mut src: Option<sys::Src> = None;
    let mut path: &[u8] = PAGES[0];
    let mut read_err = 0i64;
    let mut bytes: Vec<u8> = Vec::new();
    for p in PAGES {
        match vein_ring3::files::read_whole_src(p, PAGE_MAX) {
            Ok((v, s)) if !v.is_empty() => {
                bytes = v;
                src = Some(s);
                path = p;
                break;
            }
            Ok(_) => read_err = 0,
            Err(e) => {
                if read_err == 0 {
                    read_err = e;
                }
            }
        }
    }
    // The faces, and the look (UNAKEYS B552: Principia's appearance, before the first paint).
    let (txt, why) = txt::load();
    theme::load();
    theme_wire();

    let mut l = Line::new(b":: AETHER: start src=");
    match src {
        Some(s) => l.put(s.as_str()),
        None => l.put(b"none code=").dec(read_err),
    };
    l.put(b" bytes=").dec(bytes.len() as i64);
    match &why {
        None => {
            l.put(b" font=").put(txt.name()).put(b" font_kib=").dec((txt.bytes / 1024) as i64).put(b" faces=").dec(txt.faces as i64);
            // AETHERFONT (LEDGER SR10231): a face that did not load is named with its reason, never dropped in silence.
            let mut first = true;
            for (k, m) in txt.missing.iter().enumerate() {
                if let Some(w) = m {
                    l.put(if first { b" missing=" } else { b"," }).put(txt::Txt::face_name(k)).put(b":").put(w.name()).put(b":").dec(w.code());
                    first = false;
                }
            }
        }
        Some(w) => {
            l.put(b" font=font8x8 font_why=").put(w.name()).put(b" font_code=").dec(w.code());
        }
    }
    l.put(b" ::");
    l.wire();

    // Parse, cascade, box tree, layout.
    let t_parse = now_ms();
    let html = match src {
        Some(_) => alloc::string::String::from_utf8_lossy(&bytes).into_owned(),
        None => alloc::string::String::from(MISSING),
    };
    drop(bytes);
    // The page owns its arena (`Page::open`); a navigation frees it after the layout tree that borrows it.
    let mut page = Page::open(&html, String::from_utf8_lossy(path).into_owned(), app.w, app.h); begin_parts(&page, false);
    drop(html);
    let mut fonts = txt::Fonts::new(txt);
    radius_witness(&mut fonts); // KERNELRADIUSTWIN (SR9679): the elliptical-corner witness, before the page's own layout
    lay(&mut page, &mut fonts, app.w, app.h);
    justify_witness(&mut fonts); // AETHERJUSTIFYELF (SR9682): the justified-paragraph witness, once, after the page's own layout
    app.hist.push_document(&page.path);
    chrome::start(&mut app, &page); // SR109: the person's files, the first tab's title
    let mut cv = paint::Canvas::new(app.w, app.h);
    let mut reported = false;
    parts::warm(); // AETHERLOAD (SR10737)
    let mut start_url = net::arg_url(); // AETHERNET (SR110): `aether <url>` opens it once the volume page is reported

    loop {
        thread::leave_if_ended(); // AETHERLOAD (SR10730): a worker panicked
        let mut k = 0;
        while k < 32 {
            let ev = sys(SYS_INPUT_POLL, 0, 0, 0, 0);
            if ev < 0 {
                break;
            }
            // SR109: the chrome first — `None` it took the event; a pointer event comes back in page px.
            let Some(ev) = chrome::input(&mut app, &mut page, &mut fonts, ev as u64) else {
                k += 1;
                continue;
            };
            page_input(&mut app, &mut page, &mut fonts, ev);
            k += 1;
        }
        frame(&mut app, &mut page, &mut fonts);
        if app.flash.as_ref().is_some_and(|f| now_ms() >= f.until) {
            app.flash = None;
            app.dirty = true;
        }
        let moved = theme::due(now_ms());
        chrome::prefs(&mut app, moved); // AETHERSIDETABS2 (SR143): `aether.tabs.layout` — the tabs' side, live
        open_arg(&mut app, &mut page, &mut fonts); // ONEINSTANCE (B734): a second launch's URL, in a new tab of THIS window
        if moved && theme::load() {
            app.dirty = true; // UNAKEYS (B552): the store moved — repaint in the new look
            theme_wire();
        }
        if app.dirty && (app.visible() || !reported) {
            if cv.w != app.w || cv.h != app.h {
                cv = paint::Canvas::new(app.w, app.h);
            }
            app.dirty = false;
            let mut more = false;
            if let Some(v) = page.pdf.as_mut() {
                more = v.paint(&mut cv, app.scroll, &fonts); // PDF4KERNEL (B999): the pages in place of the (empty) document
            } else {
                match page.tree.as_ref() {
                    Some(t) => fonts.part(txt::Part::Paint, || paint::paint(&mut cv, t, app.scroll, page.bg, &fonts, &page.inks, &marks(&app, &page))),
                    None => cv.fill(0, 0, cv.w, cv.h, page.bg),
                }
            }
            if !reported {
                reported = true;
                report(path, src.is_some(), &page, &cv, now_ms().saturating_sub(t_parse), now_ms().saturating_sub(t0)); fixed_selftest(&mut fonts); // AETHERELFFIXEDSTICKY (SR9728)
            }
            wheel_wire(&app, &page, &cv); // AETHERELFPANELSCROLL (SR9729)
            fonts.part(txt::Part::Status, || overlay(&app, &page, &mut cv, &fonts));
            chrome::blit(&app, &cv, &fonts); // SR109: the chrome on top, the page under it
            app.dirty |= more; // DOCSIZE (SR10655): a PDF page waits for the next frame
        }
        if let Some(u) = start_url.take_if(|_| reported) {
            open_given(&mut app, &mut page, &mut fonts, &u, b"argv");
        }
        sleep_ms(16);
    }
}

/// `:: AETHER: theme mode=<light|dark> accent=<name> bus=<0|-errno> ::` — the look in force.
fn theme_wire() {
    let l = theme::cur().look;
    let mut w = Line::new(b":: AETHER: theme mode=");
    w.put(l.mode_name().as_bytes()).put(b" accent=").put(l.accent_name().as_bytes()).put(b" bus=").dec(theme::bus_err()).put(b" ::");
    w.wire();
}

/// The one line `tests aether` reads (aether.rs): the verdict, then the numbers after it.
fn report(path: &[u8], read: bool, p: &Page, cv: &paint::Canvas, ms: u64, total_ms: u64) {
    let painted = cv.count_not(p.bg);
    let pass = read && p.lines > 0 && painted > 0;
    let mut l = Line::new(b":: AETHER: page ");
    l.put(path).put(if pass { b" -> PASS" as &[u8] } else { b" -> FAIL" });
    if !pass {
        l.put(if !read { b" reason=no-page" as &[u8] } else if p.lines == 0 { b" reason=no-lines" } else { b" reason=nothing-painted" });
    }
    l.put(b" painted=").dec(painted as i64);
    l.put(b" lines=").dec(p.lines as i64);
    l.put(b" blocks=").dec(p.blocks as i64);
    l.put(b" elements=").dec(p.sty.elements as i64);
    l.put(b" rules=").dec(p.sty.rules as i64);
    l.put(b" doc_h=").dec(p.doc_h as i64);
    l.put(b" ms=").dec(ms as i64);
    l.put(b" start_ms=").dec(total_ms as i64);
    l.put(b" heap_kib=").dec((HEAP.usage().1 / 1024) as i64);
    l.put(b" ::");
    l.wire();
    let _ = p.doc;
}

/// The one way out of a running browser: what it put on the disk for its open pages goes first (spool.rs, SR10656).
fn quit(code: u64) -> ! {
    spool::remove_all();
    exit(code)
}

#[cfg(not(test))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    write(b":: AETHER: panic ::\n");
    spool::remove_all();
    exit(vein_ring3::heap::exit_status(3)) // MEMROOM (§S5, CONDITIONS-R3 5): EXIT_OOM when the last allocation failed
}

/// EXECNAME (B322, R82): the launch declaration — it opens a window (SYS_WIN_CREATE), so a bare `aether` detaches
/// like `bg`. Kept by the x86 link script under a PT_NOTE header; read by `midden_core::app_note_flags`.
#[used]
#[cfg_attr(not(test), link_section = ".note.unaos.app")]
static APP_NOTE: una_abi::AppNote = una_abi::AppNote::new(una_abi::APP_FLAG_WINDOWED);

/// ONEINSTANCE (rmbp-ledger B734): Aether is a single-instance program — a second `aether <url>` (or a glass launch with
/// a URL or a file) raises THIS window and the kernel hands the argument over as one `BUS_VERB_OPEN_ARG` frame (`theme`'s
/// mailbox drain keeps it); it opens in a NEW TAB (`chrome::open_arg_tab`). `:: AETHER: open_arg n=<bytes> tabs=<n> ::`.
fn open_arg(app: &mut App, page: &mut Page, fonts: &mut txt::Fonts) {
    let mut b = [0u8; una_abi::OPEN_ARG_MAX];
    let n = theme::take_open_arg(&mut b);
    if n == 0 {
        return;
    }
    match core::str::from_utf8(&b[..n]) {
        Ok(u) => chrome::open_arg_tab(app, page, fonts, u),
        Err(_) => Line::new(b":: AETHER: open_arg -> FAIL reason=not-utf8 n=").dec(n as i64).put(b" ::").wire(),
    }
}

// ---- AETHERELFPANELSCROLL (LEDGER SR9729): a wheel over an overflow panel scrolls that panel first (named tail block) ----

/// AETHERELFPANELSCROLL (SR9729): a wheel line is owed by the next repaint.
static WHEEL_WIRE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// AETHERELFPANELSCROLL (SR9729): the host's `Event::Scroll` road (handlers/aether lib.rs) on this ring. The wheel's
/// vertical delta `dy` (px, + = down) goes to the user-scrollable boxes under the pointer, innermost first
/// (`layout_core::scroll::scrollers_at` at the pointer's document point, the viewport scroll as `vs`), through the shared
/// `scroll::scroll_by` (its `set_offset` is the one clamp; what a panel at its end cannot take chains outward); the
/// remainder is returned for the page. A panel that moved re-walks the hit boxes (`hit::text_boxes` bakes
/// `content_shift`; the walk's order does not depend on the offset, so `Flat` and `box_link`, keyed by box index, stay
/// valid; Flat's separators keep the offset-0 geometry) and repaints. Every wheel owes one `wheel_wire` line.
fn wheel_panels(app: &mut App, page: &mut Page, dy: f32) -> f32 {
    WHEEL_WIRE.store(true, core::sync::atomic::Ordering::Relaxed);
    app.dirty = true;
    let Some(tree) = page.tree.as_mut().filter(|_| page.pdf.is_none()) else { return dy };
    let chain = layout_core::scroll::scrollers_at(tree, app.ptr.0 as f32, app.ptr.1 as f32 + app.scroll, (0.0, app.scroll));
    if chain.is_empty() {
        return dy;
    }
    let (_, ry) = layout_core::scroll::scroll_by(tree, &chain, 0.0, dy);
    if ry != dy {
        page.boxes = layout_core::hit::text_boxes(tree);
    }
    ry
}

/// AETHERELFPANELSCROLL (SR9729): after the repaint a wheel owed, `:: AETHER: wheel -> PASS panel=<offset y of the innermost
/// scroller under the pointer, -1 none> page=<page scroll> ink=<first canvas row of pure blue #0000ff in the pointer's
/// column, -1 none> ptop=<that scroller's padding-box top on the canvas> leak=<pure red #ff0000 px above ptop> ::` — what
/// `tests aether`'s panel drive (kernel aether.rs) reads against crates/user-aether/doc/panel.html.
fn wheel_wire(app: &App, page: &Page, cv: &paint::Canvas) {
    if !WHEEL_WIRE.swap(false, core::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let vs = (0.0, app.scroll);
    let s = page.tree.as_ref().and_then(|t| layout_core::scroll::scrollers_at(t, app.ptr.0 as f32, app.ptr.1 as f32 + app.scroll, vs).first().map(|&s| (t, s)));
    let panel = s.map_or(-1, |(t, s)| layout_core::scroll::offset(t, s).1 as i64);
    let ptop = s
        .and_then(|(t, s)| Some(layout_core::scroll::box_origin(t, s, vs)?.1 + t.taffy.layout(s).ok()?.border.top - app.scroll))
        .map_or(-1, |v| v as i64);
    let x = app.ptr.0.clamp(0, cv.w - 1);
    let ink = (0..cv.h).find(|&y| cv.px[(y * cv.w + x) as usize] == 0x0000FF).map_or(-1, |y| y as i64);
    let above = (ptop.clamp(0, cv.h as i64) * cv.w as i64) as usize;
    let leak = cv.px[..above].iter().filter(|&&p| p == 0xFF0000).count() as i64;
    let mut l = Line::new(b":: AETHER: wheel -> PASS panel=");
    l.dec(panel).put(b" page=").dec(app.scroll as i64).put(b" ink=").dec(ink).put(b" ptop=").dec(ptop).put(b" leak=").dec(leak).put(b" ::");
    l.wire();
}

// ---- AETHERELFFIXEDSTICKY (LEDGER SR9728): the hit test where fixed and sticky boxes are painted, and its self-test (named tail block) ----

/// AETHERELFFIXEDSTICKY (SR9728): `hit_at`'s per-box pointer: the document pointer `doc` moved back by
/// `paint::held_shift` of box `i`'s IFC root (the box paint moves), so `layout_core::hit::pick` compares it with the box's
/// flow place and a fixed or held sticky box is hit where it is painted. A tree with no such box keeps the one pointer;
/// the shift is cached per IFC root (the boxes of one IFC are consecutive).
fn held_pointer<'a>(tree: &'a style::Tree, boxes: &'a [TextBox], doc: (f32, f32), scroll: f32) -> impl Fn(usize) -> (f32, f32) + 'a {
    let any = paint::has_holders(tree);
    let last: core::cell::Cell<Option<(layout_core::taffy::NodeId, (f32, f32))>> = core::cell::Cell::new(None);
    move |i| {
        if !any {
            return doc;
        }
        let ifc = boxes[i].ifc;
        let (dx, dy) = match last.get() {
            Some((k, d)) if k == ifc => d,
            _ => {
                let d = paint::held_shift(tree, ifc, scroll);
                last.set(Some((ifc, d)));
                d
            }
        };
        (doc.0 - dx, doc.1 - dy)
    }
}

/// AETHERELFFIXEDSTICKY (SR9728): the gate, once per start after the page report. A const page laid out at its own
/// 200 x 1000 viewport: a blue flow box at y 900, a green `position: sticky; top: 0` box at y 300 in a 600 px parent, and a
/// red `position: fixed; top: 10px; left: 100px` box whose parent sits below the fold (y 2120). Painted at scroll 0 and
/// at scroll 400, the first row of each colour at its box's column 35 px in; and `hit_at` at the red text (102, 15) and
/// the green text (2, 5) at scroll 400. Wire `:: AETHER: fixed -> PASS|FAIL fixed=<y0>/<y400> flow=<y0>/<y400>
/// sticky=<y0>/<y400> hit=<fixed 0|1><sticky 0|1> ::`. PASS = fixed 10/10, flow moved by the scroll, sticky at its flow
/// place at 0 and held at row 0 at 400, both hits inside their own box.
fn fixed_selftest(fonts: &mut txt::Fonts) {
    const HTML: &str = "<html><body style=\"margin:0\"><div style=\"height:300px\"></div>\
        <div style=\"height:600px\"><div style=\"position:sticky;top:0;height:20px;width:40px;background:#00ff00\">S</div></div>\
        <div style=\"height:20px;width:40px;background:#0000ff\"></div><div style=\"height:1200px\"></div>\
        <div><div style=\"position:fixed;top:10px;left:100px;width:40px;height:20px;background:#ff0000\">F</div></div></body></html>";
    const S: f32 = 400.0;
    let (w, h) = (200, 1000);
    let mut p = Page::open(HTML, String::from("selftest:fixed"), w, h);
    lay(&mut p, fonts, w, h);
    let mut rows = [[-1i64; 2]; 3]; // fixed, flow, sticky x (scroll 0, scroll S)
    let mut hit = (false, false);
    if let Some(t) = p.tree.as_ref() {
        let mut cv = paint::Canvas::new(w, h);
        for (k, s) in [0.0, S].into_iter().enumerate() {
            paint::paint(&mut cv, t, s, p.bg, fonts, &p.inks, &NodeMap::new());
            for (r, (col, c)) in [(135, 0xff0000u32), (35, 0x0000ff), (35, 0x00ff00)].into_iter().enumerate() {
                rows[r][k] = (0..h).find(|&y| cv.px[(y * w + col) as usize] == c).map_or(-1, |y| y as i64);
            }
        }
        let inside = |pt: (i32, i32)| hit_at(&p, &*fonts, pt, S).filter(|x| x.inside).map(|x| p.boxes[x.index].x);
        hit = (inside((102, 15)).is_some_and(|x| x >= 100.0), inside((2, 5)).is_some_and(|x| x < 100.0));
    }
    let pass = rows[0] == [10, 10] && rows[1][0] == 900 && rows[1][1] == 900 - S as i64 && rows[2] == [300, 0] && hit == (true, true);
    let mut l = Line::new(b":: AETHER: fixed -> ");
    l.put(if pass { b"PASS" as &[u8] } else { b"FAIL" });
    for (name, r) in [(b" fixed=" as &[u8], rows[0]), (b" flow=", rows[1]), (b" sticky=", rows[2])] {
        l.put(name).dec(r[0]).put(b"/").dec(r[1]);
    }
    l.put(b" hit=").dec(hit.0 as i64).dec(hit.1 as i64).put(b" ::").wire();
    p.free();
}

// ---- KERNELRADIUSTWIN (LEDGER SR9679): the elliptical-corner witness (named tail block) ----

/// The box the witness paints: 120x80, black, `border-radius: 40px / 10px`, at the canvas origin.
const RADIUS_PAGE: &str = "<!doctype html><html><body style=\"margin:0\"><div style=\"width:120px;height:80px;background:#000;border-radius:40px / 10px\"></div></body></html>";

/// Once at start: RADIUS_PAGE through this ring's whole road (html_core, the cascade, layout_core, paint.rs) on a
/// 160x100 white canvas. Wire: `:: AETHER: radius -> PASS rx=40 ry=10 row0_x=<n> col0_y=<n> covered=<n> ::` — PASS
/// when the cascade carried radius [40; 4] and radius_v [10; 4] and the painted corner is elliptical (column 0's first
/// covered y above 0 and below row 0's first covered x: a square box gives 0 / 0, a 40px circle equal values); else
/// `-> FAIL reason=<radii|shape> ...`. The spec pins the three numbers (layout_core tests/radius_calc.rs
/// `kernel_radius_twin_witness_box` derives them through the shared painter alone).
fn radius_witness(fonts: &mut txt::Fonts) {
    let mut page = Page::open(RADIUS_PAGE, String::from("radius"), 160, 100);
    lay(&mut page, fonts, 160, 100);
    let mut cv = paint::Canvas::new(160, 100);
    let probe = page.tree.as_ref().map(|t| paint::radius_probe(&mut cv, t, fonts, &page.inks));
    page.free();
    let Some((row0, col0, covered, radii)) = probe else {
        Line::new(b":: AETHER: radius -> FAIL reason=no-tree ::").wire();
        return;
    };
    let carried = radii == Some(([40.0; 4], [10.0; 4]));
    let elliptical = col0 > 0 && col0 < row0;
    let mut l = Line::new(b":: AETHER: radius -> ");
    l.put(match (carried, elliptical) {
        (true, true) => b"PASS".as_slice(),
        (false, _) => b"FAIL reason=radii",
        (true, false) => b"FAIL reason=shape",
    });
    l.put(b" rx=40 ry=10 row0_x=").dec(row0).put(b" col0_y=").dec(col0).put(b" covered=").dec(covered).put(b" ::");
    l.wire();
}

// ---- AETHERJUSTIFYELF (LEDGER SR9682): the kernel-side witness of text-align: justify (named tail block) ----

/// AETHERJUSTIFYELF (SR9682): the twin of SR1057 / SR1156 on this ring, read off the PAINTED pixels. Justification is
/// placement, done once by layout_core's `justify_line`; paint.rs draws every `Frag::Text` at its own `x` and, since
/// AETHERJUSTIFYDECO, spans its underline and its marks over the stretched gap to the next piece (`justify_span`). One
/// page of three 200px / 16px justified two-line paragraphs of the same text (`#j` plain, `#u` inside `<u>`, `#f` with a
/// find match "bbbb cc" marked through the chrome's own road: `text_boxes`, `ui::Flat`, `Flat::find`, `Flat::marks`)
/// and one NOT justified line `#m` (`letter-spacing: 2px`, "bbbbb", a find mark over the whole fragment) is
/// laid out and painted with the calls `lay` and the main loop make (`paint::inks`, `paint::canvas_bg`,
/// `paint::Canvas::new`, `paint::paint` at scroll 0), and line 1 of each is read back: [`justify_paint`]. The layout
/// clause stays as the second line, on `#j`: line 1's last glyph right edge within 0.51 px of the content box right
/// edge, word k at an integral x (layout_core snaps every fragment's x, inline.rs) within 0.51 px of
/// `natural_k + k * share` (`share = (box - natural) / gaps`, a word piece keeps its trailing space), line 2 (the last
/// line) starting within 0.05 px of 0 with every gap at most 0.05 px. `spread` (largest minus smallest line-1 gap) is
/// printed, not checked: those bounds hold it under 2.04 px (each gap is the difference of two snapped starts, each
/// within 0.51 px of its share). Wire: `:: AETHER: justify -> PASS|FAIL [reason=<r>,..] lines=<n> right=<px>
/// box=<px> gaps=<n> gap=<px> spread=<px> last_gaps=<n> last_max=<px> each=<px>,<px>,.. ::` (px to 0.01; `each` is
/// line 1's gaps in order; every failing clause is named).
fn justify_witness(fonts: &mut txt::Fonts) {
    const HTML: &str = "<!doctype html><body style=\"margin:0\"><p id=\"j\" style=\"margin:0;padding:0;border:0;width:200px;font-size:16px;text-align:justify\">aa bbbb cc dddd ee ffff gg hhhh ii jjjj kk llll</p><p id=\"u\" style=\"margin:0;padding:0;border:0;width:200px;font-size:16px;text-align:justify\"><u>aa bbbb cc dddd ee ffff gg hhhh ii jjjj kk llll</u></p><p id=\"f\" style=\"margin:0;padding:0;border:0;width:200px;font-size:16px;text-align:justify\">aa bbbb cc dddd ee ffff gg hhhh ii jjjj kk llll</p><p id=\"m\" style=\"margin:0;padding:0;border:0;width:200px;font-size:16px;letter-spacing:2px\">bbbbb</p>";
    const W: i32 = 240;
    const H: i32 = 160;
    let page = Page::open(HTML, String::from("justify-witness"), W, H);
    let tree = layout_core::layout(&style::Doc(page.doc), &page.sty, fonts, (W as f32, H as f32));
    let ifc = |want: &str| tree.inline.iter().find(|(id, _)| tree.node_map.get(id).and_then(|n| layout_core::DomNode::attr(n, "id")).as_deref() == Some(want));
    let px = |l: &mut Line, v: f32| {
        let c = (v * 100.0 + if v < 0.0 { -0.5 } else { 0.5 }) as i64;
        if c < 0 {
            l.put(b"-");
        }
        let c = c.unsigned_abs() as i64;
        l.dec(c / 100).put(b".");
        if c % 100 < 10 {
            l.put(b"0");
        }
        l.dec(c % 100);
    };
    let Some((id, il)) = ifc(JUSTIFY_P) else {
        Line::new(b":: AETHER: justify -> FAIL reason=no-ifc ::").wire(); // whole literals: the spec FORBID finds its text in the artifact
        justify_paint(&tree, fonts, W, H, 0, 0.0);
        drop(tree);
        page.free();
        return;
    };
    let bx = tree.taffy.layout(*id).map(|b| b.size.width - b.padding.left - b.padding.right - b.border.left - b.border.right).unwrap_or(0.0);
    // Text fragments per line box, in x order.
    let line_frags = |base: f32| {
        let mut v: Vec<(f32, f32)> = il.frags.iter().filter_map(|f| match f {
            layout_core::inline::Frag::Text { x, baseline, width, text, .. } if (*baseline - base).abs() < 0.01 && !text.is_empty() => Some((*x, *width)),
            _ => None,
        }).collect();
        v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(core::cmp::Ordering::Equal));
        v
    };
    let stretch = |v: &[(f32, f32)]| v.windows(2).map(|w| w[1].0 - (w[0].0 + w[0].1)).collect::<Vec<f32>>();
    let lines = il.lines.len();
    let (one, two) = match (il.lines.first(), il.lines.get(1)) {
        (Some(a), Some(b)) => (line_frags(a.2), line_frags(b.2)),
        _ => (Vec::new(), Vec::new()),
    };
    let right = one.last().map(|f| f.0 + f.1).unwrap_or(0.0);
    let g1 = stretch(&one);
    let natural: f32 = one.iter().map(|f| f.1).sum();
    let share = if g1.is_empty() { 0.0 } else { (bx - natural) / g1.len() as f32 };
    let (gmin, gmax) = g1.iter().fold((f32::MAX, f32::MIN), |(a, b), &g| (a.min(g), b.max(g)));
    // layout_core snaps every text fragment's x to a whole px (inline.rs `(dx + x).round()`), so word k starts at
    // round(natural_k + k * share): an integral x within half a px of it. A line laid out unjustified (k * share
    // missing, share > 0.5 here) is off by more than that from the second word on.
    let mut nat = 0.0f32;
    let mut off_rule = false;
    for (k, f) in one.iter().enumerate() {
        let want = nat + k as f32 * share;
        off_rule |= (f.0 - want).abs() > 0.51 || (f.0 - font_core::fmath::round(f.0)).abs() > 0.001;
        nat += f.1;
    }
    let g2 = stretch(&two);
    let last_max = g2.iter().fold(0.0f32, |a, &g| a.max(g.abs()));
    let start2 = two.first().map(|f| f.0).unwrap_or(-1.0);
    let mut why: Vec<&[u8]> = Vec::new();
    if lines != 2 {
        why.push(b"lines");
    }
    if g1.is_empty() || share <= 0.0 {
        why.push(b"no-stretch");
    }
    if (right - bx).abs() > 0.51 {
        why.push(b"ragged");
    }
    if off_rule {
        why.push(b"off-rule");
    }
    if start2.abs() > 0.05 || last_max > 0.05 {
        why.push(b"last-line");
    }
    let mut l = Line::new(if why.is_empty() { b":: AETHER: justify -> PASS" as &[u8] } else { b":: AETHER: justify -> FAIL" });
    reasons(&mut l, &why);
    l.put(b" lines=").dec(lines as i64).put(b" right=");
    px(&mut l, right);
    l.put(b" box=");
    px(&mut l, bx);
    l.put(b" gaps=").dec(g1.len() as i64).put(b" gap=");
    px(&mut l, share);
    l.put(b" spread=");
    px(&mut l, if g1.is_empty() { 0.0 } else { gmax - gmin });
    l.put(b" last_gaps=").dec(g2.len() as i64).put(b" last_max=");
    px(&mut l, last_max);
    l.put(b" each=");
    for (k, g) in g1.iter().enumerate() {
        if k > 0 {
            l.put(b",");
        }
        px(&mut l, *g);
    }
    l.put(b" ::").wire();
    justify_paint(&tree, fonts, W, H, one.len(), bx);
    drop(tree);
    page.free();
}

/// AETHERJUSTIFYELF (SR9682): the `id` of the witness's plain paragraph, read by both clauses.
const JUSTIFY_P: &str = "j";

/// AETHERJUSTIFYELF (SR9682): ` reason=a,b` for a FAIL line (nothing for a PASS).
fn reasons(l: &mut Line, why: &[&[u8]]) {
    for (k, w) in why.iter().enumerate() {
        l.put(if k == 0 { b" reason=" as &[u8] } else { b"," });
        l.put(w);
    }
}

/// AETHERJUSTIFYELF (SR9682): the paint clause of [`justify_witness`]. The witness tree is painted into a `w` x `h`
/// canvas exactly as the window paints a page, then line 1 of each paragraph is read (its band from `text_boxes`, which
/// is canvas space at scroll 0; a column is ink when any pixel of the band differs from the canvas colour):
/// - `runs`: `#j`'s ink columns, split wherever 4 or more blank columns run (DejaVu Sans 16px: line 1's letters leave
///   at most 2, a word space at least 5; line 2's "ii" and "llll" leave 3, and line 2 is not read), must number `want`
///   (line 1's word fragments). FAIL `runs`.
/// - `ink_r`: `#j`'s rightmost ink column must lie in [box_r - 3, box_r + 1], `box_r` the content box's right edge
///   column (a glyph's right bearing is under 1.5 px, the snap 0.5, the floor 1; unjustified it ends near 185 of 200).
///   FAIL `ragged-ink`.
/// - `ul`: `#u`'s underline row (the band row with the most ink columns) must have no canvas-colour column between its
///   first and last ink column. FAIL `ul-hole`. Its last ink column must not pass `box_r` nor the glyphs' rightmost
///   ink column (every band row but the underline row) + 1. FAIL `ul-over`.
/// - `find`: on `#f`'s band top row (the mark fill's first row, above every glyph) the columns between the first and the
///   last `find_bg` column must all be `find_bg`, from the "bbbb" fragment's x to at least the "cc" fragment's x. FAIL
///   `find-hole`; no match or no mark there: FAIL `no-find`. Its last column must not pass the ink of "cc" + 1 (a band
///   pixel neither canvas colour nor `find_bg`, in ["cc" x, "dddd" x)) and must lie left of "dddd". FAIL `find-over`.
/// - `plain`: `#m` is not justified, so its whole-fragment highlight must end where the painter's glyphs end: its last
///   `find_bg` column (band top row) within [ink - 3, ink + 1] of its rightmost glyph column. FAIL `plain-mark`.
/// Wire: `:: AETHER: justify-paint -> PASS|FAIL [reason=<r>,..] runs=<got>/<want> ink_r=<col> box_r=<col>
/// ul_holes=<n> ul=<col>..<col> find_holes=<n> find=<col>..<col> plain=<col>..<col> plain_ink=<col> ::`.
/// `uink` (the glyphs' ink end behind `ul-over`) and `cink` (the ink end of "cc" behind `find-over`) are not printed.
/// Not covered (owed, read in the code, not run): AETHER-JUSTIFY-SPACING (a justified line with letter- or
/// word-spacing: the mark stops short of the next piece), AETHER-SPACING-PAINT (an unjustified spaced line: the
/// underline runs past the ink), AETHER-JUSTIFY-VERTICAL (a justified vertical line keeps its holes).
fn justify_paint(tree: &style::Tree, fonts: &txt::Fonts, w: i32, h: i32, want: usize, bx: f32) {
    let ifc_of = |want: &str| tree.inline.iter().find(|(id, _)| tree.node_map.get(id).and_then(|n| layout_core::DomNode::attr(n, "id")).as_deref() == Some(want)).map(|(id, _)| *id);
    let (Some(jid), Some(uid), Some(fid), Some(mid)) = (ifc_of(JUSTIFY_P), ifc_of("u"), ifc_of("f"), ifc_of("m")) else {
        Line::new(b":: AETHER: justify-paint -> FAIL reason=no-ifc ::").wire();
        return;
    };
    let inks = paint::inks(tree);
    let bg = paint::canvas_bg(tree);
    let boxes = layout_core::hit::text_boxes(tree);
    let flat = ui::Flat::build(tree, &boxes);
    let mut marks = NodeMap::new();
    let hit = flat.find("bbbb cc").into_iter().find(|&(a, _)| flat.box_at(a).and_then(|i| boxes.get(i)).is_some_and(|b| b.ifc == fid));
    if let Some((a, b)) = hit {
        flat.marks(&boxes, a, b, paint::MarkKind::Find, &mut marks);
    }
    let mhit = flat.find("bbbbb").into_iter().find(|&(a, _)| flat.box_at(a).and_then(|i| boxes.get(i)).is_some_and(|b| b.ifc == mid));
    if let Some((a, b)) = mhit {
        flat.marks(&boxes, a, b, paint::MarkKind::Find, &mut marks);
    }
    let mut cv = paint::Canvas::new(w, h);
    paint::paint(&mut cv, tree, 0.0, bg, fonts, &inks, &marks);
    // Line 1 of an IFC: its band rows [y0, y1) and its boxes in x order.
    let line1 = |id| {
        let mine: Vec<&TextBox> = boxes.iter().filter(|b| b.ifc == id).collect();
        let top = mine.iter().fold(f32::MAX, |a, b| a.min(b.top));
        let mut v: Vec<&TextBox> = mine.into_iter().filter(|b| (b.top - top).abs() < 0.5).collect();
        v.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(core::cmp::Ordering::Equal));
        let (y0, y1) = v.first().map(|b| (font_core::fmath::floor(b.top) as i32, font_core::fmath::ceil(b.bottom) as i32)).unwrap_or((0, 0));
        (y0.max(0), y1.min(h), v)
    };
    let at = |x: i32, y: i32| cv.px[(y * w + x) as usize];
    let ink_col = |x: i32, y0: i32, y1: i32| (y0..y1).any(|y| at(x, y) != bg);
    // runs and the right edge, #j
    let (jy0, jy1, jboxes) = line1(jid);
    let mut runs = 0usize;
    let mut blank = i32::MAX;
    let mut ink_r = -1i32;
    for x in 0..w {
        if ink_col(x, jy0, jy1) {
            if blank >= 4 {
                runs += 1;
            }
            blank = 0;
            ink_r = x;
        } else if blank != i32::MAX {
            blank += 1;
        }
    }
    let frag_x = |id: layout_core::taffy::NodeId, b: &TextBox| match tree.inline.get(&id).and_then(|il| il.frags.get(b.frag)) {
        Some(layout_core::inline::Frag::Text { x, .. }) => *x,
        _ => 0.0,
    };
    let left = jboxes.first().map(|b| b.x - frag_x(jid, b)).unwrap_or(0.0);
    let box_r = font_core::fmath::floor(left + bx) as i32;
    // the underline row, #u
    let (uy0, uy1, _) = line1(uid);
    let mut urow = (-1i32, 0usize);
    for y in uy0..uy1 {
        let n = (0..w).filter(|&x| at(x, y) != bg).count();
        if n > urow.1 {
            urow = (y, n);
        }
    }
    let (mut ul0, mut ul1, mut ul_holes) = (-1i32, -1i32, 0usize);
    if urow.0 >= 0 {
        ul0 = (0..w).find(|&x| at(x, urow.0) != bg).unwrap_or(-1);
        ul1 = (0..w).rev().find(|&x| at(x, urow.0) != bg).unwrap_or(-1);
        if ul0 >= 0 {
            ul_holes = (ul0..=ul1).filter(|&x| at(x, urow.0) == bg).count();
        }
    }
    let uink = (0..w).rev().find(|&x| (uy0..uy1).any(|y| y != urow.0 && at(x, y) != bg)).unwrap_or(-1);
    // the find highlight, #f
    let (fy0, fy1, fboxes) = line1(fid);
    let fbg = theme::cur().find_bg;
    let f0 = (0..w).find(|&x| at(x, fy0) == fbg).unwrap_or(-1);
    let f1 = (0..w).rev().find(|&x| at(x, fy0) == fbg).unwrap_or(-1);
    let find_holes = if f0 >= 0 { (f0..=f1).filter(|&x| at(x, fy0) != fbg).count() } else { 0 };
    let word_x = |k: usize| fboxes.get(k).map(|b| font_core::fmath::floor(b.x) as i32).unwrap_or(-1);
    // a glyph pixel: neither the canvas colour nor the find fill (glyphs blend over the fill)
    let glyph_col = |x: i32, y0: i32, y1: i32| (y0..y1).any(|y| at(x, y) != bg && at(x, y) != fbg);
    let cc_end = if word_x(3) > 0 { word_x(3) } else { w };
    let cink = (word_x(2).max(0)..cc_end).rev().find(|&x| glyph_col(x, fy0, fy1)).unwrap_or(-1);
    // the plain (not justified, letter-spaced) whole-fragment highlight, #m
    let (my0, my1, _) = line1(mid);
    let m0 = (0..w).find(|&x| at(x, my0) == fbg).unwrap_or(-1);
    let m1 = (0..w).rev().find(|&x| at(x, my0) == fbg).unwrap_or(-1);
    let mink = (0..w).rev().find(|&x| glyph_col(x, my0, my1)).unwrap_or(-1);
    let mut why: Vec<&[u8]> = Vec::new();
    if runs != want || want == 0 {
        why.push(b"runs");
    }
    if ink_r < box_r - 3 || ink_r > box_r + 1 {
        why.push(b"ragged-ink");
    }
    if urow.0 < 0 || ul0 < 0 || ul_holes > 0 {
        why.push(b"ul-hole");
    }
    if hit.is_none() || f0 < 0 {
        why.push(b"no-find");
    } else if find_holes > 0 || f0 > word_x(1) || f1 < word_x(2) {
        why.push(b"find-hole");
    }
    if ul1 > box_r || ul1 > uink + 1 {
        why.push(b"ul-over");
    }
    if f0 >= 0 && (cink < 0 || f1 > cink + 1 || (word_x(3) >= 0 && f1 >= word_x(3))) {
        why.push(b"find-over");
    }
    if mhit.is_none() || m0 < 0 || mink < 0 || m1 > mink + 1 || m1 < mink - 3 {
        why.push(b"plain-mark");
    }
    let mut l = Line::new(if why.is_empty() { b":: AETHER: justify-paint -> PASS" as &[u8] } else { b":: AETHER: justify-paint -> FAIL" });
    reasons(&mut l, &why);
    l.put(b" runs=").dec(runs as i64).put(b"/").dec(want as i64);
    l.put(b" ink_r=").dec(ink_r as i64).put(b" box_r=").dec(box_r as i64);
    l.put(b" ul_holes=").dec(ul_holes as i64).put(b" ul=").dec(ul0 as i64).put(b"..").dec(ul1 as i64);
    l.put(b" find_holes=").dec(find_holes as i64).put(b" find=").dec(f0 as i64).put(b"..").dec(f1 as i64);
    l.put(b" plain=").dec(m0 as i64).put(b"..").dec(m1 as i64).put(b" plain_ink=").dec(mink as i64);
    l.put(b" ::").wire();
}
