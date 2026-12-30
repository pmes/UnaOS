
// AETHERCHROME (SR84): the chrome model is std-free (`core` + `alloc`), so it names `alloc` itself.
extern crate alloc;

pub mod net;
pub mod dom;
pub mod layout;
pub mod render;
pub mod js;
pub mod images;
pub mod pdf; // PDF4 (SR324): a PDF response as a document (the page stack, scroll / zoom / find / select)
pub mod canvas;
pub mod forms;
pub mod css;

pub mod headless;
pub mod ledger;
pub mod security;
pub mod storage;
pub mod workers;
pub mod event_loop;
pub mod fonts;
pub mod api;
pub mod media;
pub mod selection;
pub mod frames;
pub mod chrome;
// AETHERDEVTOOLS (SR112): the developer-tools pane — a std reader of the engine, beside the std-free chrome model.
pub mod devtools;
// AETHERPAINTPERF (SR130): the work counters (`perf::counters()`) and the scoping switch.
pub mod perf;

#[cfg(test)]
mod engine_tests;
pub struct AetherEngine {
    pub document: Option<crate::dom::NodeRef>,
    pub layout_tree: Option<layout::LayoutTree>,
    pub js_engine: Option<js::Engine>,
    pub needs_repaint: bool,
    /// FONTSIZE (LEDGER SR10610): what new text and glyphs one layout or one paint may cost, and whether the last one put some off.
    font: font_core::Allowance,
    font_clock: std::time::Instant,
    /// What a new document starts with.
    font_first: fn() -> font_core::FrameBudget,
    pub damage_rects: Vec<(u32, u32, u32, u32)>, // x, y, w, h
    pub scroll_x: f64,
    pub scroll_y: f64,
    pub history: Vec<String>,
    pub history_idx: usize,
    pub width: u32,
    pub height: u32,
    pub title: String,
    pub focused_node: Option<crate::dom::NodeRef>,
    pub surface: Vec<u8>,
    /// All stylesheet text applied to the current document (document
    /// <style> blocks + external sheets), kept for script-driven relayout.
    pub stylesheets: Vec<String>,
    /// Navigation staged by a link click or form submit. The SHELL performs
    /// it asynchronously: the engine thread runs a current-thread runtime,
    /// where tokio::task::block_in_place panics — the old inline block here
    /// killed the engine thread on the first link click.
    pending_nav: Option<forms::OpenDocument>,
    /// AETHERHOVER (SR67): the hover path — the element under the pointer, then each ancestor element
    /// (innermost first). Empty when the pointer is over nothing or has not moved yet.
    pub hover_path: Vec<crate::dom::NodeRef>,
    /// The last pointer position (viewport px) a `MouseMove` delivered.
    pub pointer: Option<(f64, f64)>, scroll_events: Vec<usize>, scroll_ending: Vec<usize>, wheel_quiet: bool, // AETHERSCROLLEVENTWHEEL (SR1192): the DOM ids owing a `scroll` at the next frame (the document is `js::dom::main_doc`), `fire_scroll_events`
    /// The cursor keyword the shell was last told about, and one it has not been told about yet.
    cursor: String,
    pending_cursor: Option<String>, pending_save: Option<bandy::SMessage>, key_pending: Option<KeyPending>, // PDF4FORMSAVE (SR354): a staged BrowserSave (Ctrl/Cmd+S on a PDF), `take_pending_save`
    /// AETHERSELECT (SR69): the engine's own "button down" flag — motion extends the selection only
    /// while it is set (`pointer_moved`), and release clears it (`pointer_released`).
    button_down: bool,
    /// The drag in progress: its granularity (1 character, 2 word, 3 block) and the range the press
    /// selected (a word or block drag keeps it whole on either side).
    sel_drag: Option<SelDrag>,
    /// The last press (when, where, click count) — two presses within 500 ms and 4 px count up.
    last_press: Option<(std::time::Instant, f64, f64, u8)>, press_detail: u32, hover_epoch: u64, // AETHERINPUTCLICKPATH (SR1295): the press count UI Events `detail` carries (unbounded), the layout epoch the hover path was last hit-tested on
    /// Shift held by the shell's pointer: a press extends the selection instead of starting one.
    pub shift_held: bool,
    /// The selection generation last painted.
    sel_gen: u64,
    /// Bumped whenever the layout tree is replaced; `painted_epoch` is the one the last full frame drew
    /// (the frame whose text fragments a pointer is hit-tested against).
    layout_epoch: u64, holders: (u64, Vec<taffy::prelude::NodeId>), scroll_seen: (u64, Vec<(taffy::prelude::NodeId, css_core::container::ScrollState)>), // AETHERCSSSTICKYSCROLLDAMAGERECTS (SR1139): (epoch, the fixed / sticky boxes), `holder_damage`
    painted_epoch: u64,
    /// AETHERPAINTPERF (SR130): the layout epoch the paint index (`render::subtree_ink`) was last built for.
    index_epoch: u64,
    /// AETHERPAINTPERF2 (SR132): the on-screen boxes of the last indexed frame and the layout epoch it painted; and,
    /// once a relayout replaced that layout, what that frame painted with (`render::before_relayout`) — the next
    /// frame damages only what differs (`render::relayout_damage`).
    last_snap: Option<(u64, render::FrameSnap)>,
    paint_diff: Option<render::Before>,
    /// AETHERINPUT (SR68): the focused text control's caret and selection anchor (byte offsets into its
    /// value; see `forms::edit`).
    pub edit: forms::edit::EditState,
    /// When the caret last moved or the value changed: the blink phase counts from here (it restarts
    /// visible on every edit, as Chromium's does).
    caret_epoch: std::time::Instant,
    /// The blink phase the last frame painted.
    caret_on: bool,
    /// AETHERFRAMES (SR83): the (DOM version, layout epoch) the nested documents' surfaces were last
    /// painted at; None when no surface is registered.
    frames_painted: Option<(u64, u64)>,
    /// AETHERCHROME (SR84): the tab's session history — the truth `history` / `history_idx` mirror
    /// (their URLs and current index), and what `history.pushState` / `popstate` / Back / Forward move.
    pub session: chrome::history::SessionHistory,
    /// A traversal that lands on another document (`history.back()` across a load, Back): the shell
    /// fetches it and loads it with `add_history = false`.
    pending_traversal: Option<String>,
    /// Page zoom in percent (Ctrl+plus/minus/0). The page is laid out and painted at a CSS viewport of
    /// `device / zoom` (`width`/`height` ARE that CSS viewport) and [`Self::present_rgba`] scales the
    /// frame to the device surface — the reflowing zoom of a browser, rasterized once at CSS size.
    zoom_pct: u32,
    /// The surface size the shell shows the page at, in device pixels.
    device: (u32, u32),
    /// Find in page: the bar's state, and every hit as (text node, UTF-16 start, end) for the layout
    /// epoch `find_epoch` it was searched in.
    find: chrome::find::FindState,
    /// Each hit as (start node, UTF-16 offset, end node, UTF-16 offset): a hit may span text nodes.
    find_hits: Vec<(usize, u32, usize, u32)>,
    find_epoch: u64,
    /// PDF4 (SR324): the open PDF, beside the empty document carrying its title; while Some it paints, scrolls,
    /// selects and finds (`pdf::PdfDocument`, the hooks in `pdf/mod.rs`).
    pub pdf: Option<pdf::PdfDocument>,
}

/// A selection drag (AETHERSELECT).
#[derive(Clone, Copy, Debug)]
struct SelDrag {
    granularity: u8,
    lo: selection::Point,
    hi: selection::Point,
}

/// Chromium's caret blink half-period (`LayoutTheme::CaretBlinkInterval`, 500 ms).
const CARET_BLINK_MS: u128 = 500;
/// Chromium's keyboard scroll steps: a line is 40 px (`kPixelsPerLineStep`), a page 87.5 % of the
/// viewport (`kMinFractionToStepWhenPaging`).
const LINE_STEP: f64 = 40.0;
const PAGE_FRACTION: f64 = 0.875;

impl AetherEngine {
    pub fn new() -> Self { crate::fonts::register_db_cache(); // AETHERFONTDBCACHE (SR684): before any font use
        Self {
            document: None,
            layout_tree: None,
            js_engine: None,
            needs_repaint: false,
            font: font_core::Allowance::new(font_core::FrameBudget::document()),
            font_clock: std::time::Instant::now(),
            font_first: font_core::FrameBudget::document,
            damage_rects: Vec::new(),
            scroll_x: 0.0,
            scroll_y: 0.0,
            history: Vec::new(),
            history_idx: 0,
            width: 800,
            height: 600,
            title: "Aether Browser".to_string(),
            focused_node: None,
            surface: vec![255; 800 * 600 * 4],
            stylesheets: Vec::new(),
            pending_nav: None,
            hover_path: Vec::new(),
            pointer: None, scroll_events: Vec::new(), scroll_ending: Vec::new(), wheel_quiet: false,
            cursor: "default".to_string(),
            pending_cursor: None, pending_save: None, key_pending: None, // AETHERINPUTKEYPATH (SR1296): the key whose keyup is owed (`key_up_after`)
            button_down: false,
            sel_drag: None,
            last_press: None, press_detail: 0, hover_epoch: 0,
            shift_held: false,
            sel_gen: selection::generation(),
            layout_epoch: 1, holders: (0, Vec::new()), scroll_seen: (0, Vec::new()),
            painted_epoch: 0,
            index_epoch: 0,
            last_snap: None,
            paint_diff: None,
            edit: forms::edit::EditState::default(),
            caret_epoch: std::time::Instant::now(),
            caret_on: true,
            frames_painted: None,
            session: chrome::history::SessionHistory::new(),
            pending_traversal: None,
            zoom_pct: 100,
            device: (800, 600),
            find: chrome::find::FindState::default(),
            find_hits: Vec::new(),
            find_epoch: 0,
            pdf: None,
        }
    }

    // ---------------------------------------------------------------------------------------------
    // AETHERFRAMES (SR83): the tree of documents
    // ---------------------------------------------------------------------------------------------

    /// Every document the engine holds: the top-level document first, then each nested browsing
    /// context's active document (creation order) — all Document nodes of the page's one arena.
    pub fn documents(&self) -> Vec<crate::dom::NodeRef> {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST2 (SR1232): this engine's frame tree, selection, media and clipboard stores
        let Some(doc) = self.document.clone() else { return Vec::new() };
        let mut out = vec![doc.clone()];
        for bc in frames::all() {
            if bc.id != frames::TOP {
                out.push(doc.node_at(html_core::NodeId(bc.document)));
            }
        }
        out
    }

    /// The browsing-context tree as it stands (the top-level traversable first).
    pub fn frame_tree(&self) -> Vec<frames::BrowsingContext> {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST2 (SR1232): this engine's frame tree, selection, media and clipboard stores
        frames::all()
    }

    /// The content-box size of `node`'s layout box in the current layout.
    fn content_size_of(&self, node: &crate::dom::NodeRef) -> Option<(f32, f32)> {
        let layout = self.layout_tree.as_ref()?;
        let tid = layout.node_map.iter().find(|(_, n)| *n == node).map(|(t, _)| *t)?;
        let l = layout.taffy.layout(tid).ok()?;
        Some((
            (l.size.width - l.padding.left - l.padding.right - l.border.left - l.border.right).max(0.0),
            (l.size.height - l.padding.top - l.padding.bottom - l.border.top - l.border.bottom).max(0.0),
        ))
    }

    /// Lays out and paints every nested document into its own surface (descendants first, so a
    /// nested iframe's surface exists when its parent's snapshot paints), registered by container
    /// for `render::render_frame` to compose. A nested document is copied into a fresh arena for
    /// this (the cascade and layout walk from `Document::ROOT`); its size is its container's content
    /// box in the top layout, else the replaced box's natural size (`frames::replaced_size`). Skipped
    /// when neither the DOM nor the layout changed since the last paint.
    fn paint_frames(&mut self) {
        let order = frames::post_order();
        if order.is_empty() {
            if self.frames_painted.take().is_some() {
                frames::clear_surfaces();
            }
            return;
        }
        let key = (crate::js::page(|p| p.version), self.layout_epoch);
        if self.frames_painted == Some(key) {
            return;
        }
        let Some(doc) = self.document.clone() else { return };
        frames::clear_surfaces();
        for id in order {
            let Some(bc) = frames::get(id) else { continue };
            let Some(container) = bc.container else { continue };
            let cnode = doc.node_at(html_core::NodeId(container));
            let laid = if bc.parent == Some(frames::TOP) { self.content_size_of(&cnode) } else { None };
            let (w, h) = laid
                .filter(|&(w, h)| w >= 1.0 && h >= 1.0)
                .or_else(|| frames::replaced_size(&cnode))
                .unwrap_or((300.0, 150.0));
            let (w, h) = ((w.round() as u32).clamp(1, 4096), (h.round() as u32).clamp(1, 4096));
            let (snap, map) = frames::snapshot(&doc, bc.document);
            frames::alias_surfaces(&doc, &snap, &map);
            let mut sheets: Vec<String> = Vec::new();
            if let Ok(styles) = snap.select("style") {
                for st in styles {
                    sheets.push(st.as_node().text_contents());
                }
            }
            let mut lt = layout::build_tree(&snap, w as f32, h as f32);
            render::css_image_ask_off(|| crate::fonts::webfont::css_net_off(|| css::apply_stylesheets(&mut lt, &sheets))); // AETHERFONTFACECSSINSERTEDNET (SR1249): a nested frame's snapshot cascade never fetches a font; AETHERLISTSTYLECONTENTIMAGE (SR1258): nor asks a generated image
            let mut pixels = vec![255u8; (w as usize) * (h as usize) * 4];
            render::css_image_ask_off(|| render::render_frame(&lt, &mut pixels, w, h, 0.0, 0.0, &[(0, 0, w, h)])); // AETHERCSSIMAGELATEFETCH (SR1257): a nested frame's paint never asks for a missed css image
            frames::clear_aliases();
            frames::set_child_surface(&cnode, frames::ChildSurface { width: w, height: h, pixels: std::rc::Rc::new(pixels) });
        }
        // The nested cascades set their own viewport and @font-face set: the page's come back.
        crate::css::set_viewport(self.width as f32, self.height as f32);
        let parsed: Vec<css_core::stylesheet::Stylesheet> = css::with_page_links(self.document.as_ref(), &self.stylesheets).iter().map(|s| css_core::stylesheet::parse_stylesheet(s)).collect();
        crate::fonts::webfont::apply_rules(&parsed, &crate::images::page_base());
        self.frames_painted = Some(key);
    }

    /// FONTSIZE (LEDGER SR10610): bounds the new font work of the layout or paint that follows; `false` inside another's.
    fn begin_fonts(&self) -> bool {
        fonts::raster::book(|b| {
            let first = !b.framed();
            if first {
                b.begin_frame(self.font.frame());
            }
            first
        })
    }

    /// Texts and glyphs put off are asked for again at the next [`Self::tick`].
    fn end_fonts(&mut self, framed: bool) {
        if let Some(f) = framed.then(|| fonts::raster::book(|b| b.end_frame())).flatten() {
            self.font.done(&f, self.font_clock.elapsed().as_millis() as u64);
        }
    }

    /// Rebuilds layout from the (possibly script-mutated) DOM and re-applies
    /// the page's stylesheets. The M3 mutation→relayout half-loop.
    pub fn relayout(&mut self) {
        let _pg = js::scope(&self.js_engine); // AETHERJSPAGEPERENGINE (SR1204): this engine's page state for the whole entry
        crate::css::set_page_scroll(self.document.as_ref(), self.scroll_x, self.scroll_y); let Some(document) = self.document.clone() else { return }; if js::cssom::take_style_dirty() { self.stylesheets = js::cssom::current_sheets(); } // AETHERSTYLEELEMENTSCRIPTINSERTED (SR1240): a script changed a style element: re-collect the sheets (StyleCache then cascades whole)
        let framed = self.begin_fonts();
        // A script may have inserted media elements: register them (poster requests queue).
        let base = self.history.get(self.history_idx).cloned().unwrap_or_default();
        media::scan(&document, &base);
        // AETHERPAINTPERF2 (SR132): what the last frame painted, read off the tree it painted before this relayout
        // rewrites it (the first relayout since that frame: later ones keep comparing against that frame).
        let before = match (&self.layout_tree, self.last_snap.take()) {
            (Some(lt), Some((epoch, snap))) if crate::perf::scoped() && self.paint_diff.is_none() && epoch == self.layout_epoch => {
                Some(render::before_relayout(lt, snap))
            }
            _ => None,
        };
        // AETHERPAINTPERF2 (SR132): the new box tree is laid out on the previous one's boxes (`layout::build_tree_kept`):
        // taffy re-lays only the boxes whose style, children or measure inputs moved.
        let kept = self.layout_tree.take();
        let mut layout_tree = layout::build_tree_kept(&document, self.width as f32, self.height as f32, kept, &css::with_page_links(Some(&document), &self.stylesheets));
        // AETHERPAINTPERF (SR130): the restyle re-cascades only what the DOM changes since the last one can re-match.
        let hover: Vec<html_core::NodeId> = self.hover_path.iter().map(|n| n.id()).collect();
        css::apply_stylesheets_scoped(&mut layout_tree, &self.stylesheets, &hover);
        layout::end_kept();
        self.end_fonts(framed);
        self.layout_tree = Some(layout_tree);
        self.layout_epoch += 1; self.scroll_state_restyle(false);
        self.needs_repaint = true;
        // AETHERPAINTPERF2 (SR132): the next frame damages what differs from the last frame (the viewport when that
        // frame is not known, or the scopes are off).
        match before {
            Some(b) => self.paint_diff = Some(b),
            None if self.paint_diff.is_some() && crate::perf::scoped() => {}
            None => {
                self.paint_diff = None;
                self.damage_rects.push((0, 0, self.width, self.height));
            }
        }
    }

    // ---------------------------------------------------------------------------------------------
    // AETHERSELECT (SR69): the selection the pointer makes
    // ---------------------------------------------------------------------------------------------

    /// Paints a full frame when the text fragments on record are not this layout's (a pointer is
    /// hit-tested against what was painted).
    fn ensure_painted(&mut self) {
        if self.layout_tree.is_some() && self.painted_epoch != self.layout_epoch {
            self.damage_rects.push((0, 0, self.width, self.height));
            self.render_frame();
        }
    }

    /// Repaints when the selection changed since the last paint (by the pointer or by script).
    fn sel_changed(&mut self) {
        let g = selection::generation();
        if g != self.sel_gen {
            self.sel_gen = g;
            self.needs_repaint = true;
            self.damage_rects.push((0, 0, self.width, self.height));
        }
    }

    fn hit_text(&mut self, x: f64, y: f64) -> Option<selection::Hit> {
        self.ensure_painted();
        let layout = self.layout_tree.as_ref()?;
        selection::hit(layout, &render::text_boxes(), (self.scroll_x, self.scroll_y), x, y)
    }

    /// The whole block a triple click selects: its first and last boundary points.
    fn block_range(&self, block: usize) -> Option<(selection::Point, selection::Point)> {
        let doc = self.document.as_ref()?;
        let len = doc.with_doc(|d, _| selection::node_length(d, block));
        Some((selection::Point { node: block, offset: 0 }, selection::Point { node: block, offset: len }))
    }

    /// The press at viewport (`x`, `y`) with a click count and Shift state: one click places a caret (a
    /// collapsed selection), two select the word (UAX #29) and three the block under the pointer, and
    /// Shift extends the current selection's focus to the pointer. The drag that follows extends it at
    /// the same granularity while the button is held.
    pub fn press_at(&mut self, x: f64, y: f64, clicks: u8, shift: bool) {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        self.button_down = true;
        if self.pdf.is_some() { return self.pdf_press(x, y, clicks, shift); } // PDF4 (SR324)
        // AETHERSTYLE3 (SR103): a press on a scroll container's scrollbar drags its thumb, or pages the
        // track toward the press; it starts no selection.
        if self.scrollbar_press(x, y) {
            return;
        }
        let Some(hit) = self.hit_text(x, y) else {
            selection::set(None);
            self.sel_drag = None;
            self.sel_changed();
            return;
        };
        if shift {
            if let Some(cur) = selection::get() {
                selection::set(Some(selection::Selection { anchor: cur.anchor, focus: hit.point }));
                self.sel_drag = Some(SelDrag { granularity: 1, lo: cur.anchor, hi: cur.anchor });
                self.sel_changed();
                return;
            }
        }
        let (lo, hi, granularity) = match clicks {
            2 => (hit.word.0, hit.word.1, 2),
            3 => match hit.block.and_then(|b| self.block_range(b)) {
                Some((a, b)) => (a, b, 3),
                None => (hit.word.0, hit.word.1, 2),
            },
            _ => (hit.point, hit.point, 1),
        };
        selection::set(Some(selection::Selection { anchor: lo, focus: hi }));
        self.sel_drag = Some(SelDrag { granularity, lo, hi });
        self.sel_changed();
    }

    /// A press from the shell: the click count comes from the time and distance since the last one.
    fn selection_press(&mut self, x: f64, y: f64) {
        let now = std::time::Instant::now();
        let clicks = match self.last_press {
            Some((_, _, _, n)) if self.press_streak(x, y, now) => n % 3 + 1, // AETHERINPUTCLICKPATH (SR1295): the ONE streak rule (tail block)
            _ => 1,
        };
        self.last_press = Some((now, x, y, clicks));
        self.press_at(x, y, clicks, self.shift_held);
    }

    /// Pointer motion (viewport px). While the button is held, extends the selection's focus to the
    /// pointer at the press's granularity. Called by the hover arc's `pointer_moved` (the fold's wiring).
    pub fn selection_pointer_moved(&mut self, x: f64, y: f64) {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        if !self.button_down {
            return;
        }
        if self.pdf.is_some() { return self.pdf_drag(x, y); } // PDF4 (SR324)
        if self.scrollbar_drag(x, y) {
            return;
        }
        let Some(drag) = self.sel_drag else { return };
        let Some(hit) = self.hit_text(x, y) else { return };
        let Some(doc) = self.document.clone() else { return };
        let ord = selection::order(&doc);
        let before = doc.with_doc(|d, _| match (ord.key(d, hit.point), ord.key(d, drag.lo)) {
            (Some(a), Some(b)) => a < b,
            _ => false,
        });
        let (anchor, focus) = match drag.granularity {
            2 => if before { (drag.hi, hit.word.0) } else { (drag.lo, hit.word.1) },
            3 => match hit.block.and_then(|b| self.block_range(b)) {
                Some((a, b)) => if before { (drag.hi, a) } else { (drag.lo, b) },
                None => (drag.lo, hit.point),
            },
            _ => (drag.lo, hit.point),
        };
        selection::set(Some(selection::Selection { anchor, focus }));
        self.sel_changed();
    }

    /// The button went up: the drag ends (the selection stays). SR68's `MouseUp` arm calls this.
    pub fn pointer_released(&mut self) {
        self.button_down = false;
        layout::end_scroll_drag();
    }

    /// AETHERSTYLE3 (SR103): the press at viewport (`x`, `y`) over a scroll container's scrollbar — the thumb
    /// starts a drag (`layout::begin_scroll_drag`), the track pages by the client size toward the press.
    /// `false` when no scrollbar is under the point.
    fn scrollbar_press(&mut self, x: f64, y: f64) -> bool {
        let Some(tree) = self.layout_tree.as_mut() else { return false };
        let vs = (self.scroll_x as i32 as f32, self.scroll_y as i32 as f32);
        let (px, py) = ((x + self.scroll_x) as f32, (y + self.scroll_y) as f32);
        for id in layout_core::scroll::scrollers_at(tree, px, py, vs) {
            let Some((ox, oy)) = layout_core::scroll::box_origin_painted(tree, id, vs, (self.width as f32, self.height as f32)) else { continue }; // AETHEROUTLINESTICKYHELD (SR1174): the bar is hit where it is painted (sticky holds)
            let Some((axis, on_thumb, along)) = layout_core::scroll::hit_scrollbar(tree, id, px - ox, py - oy) else { continue };
            let (cur_x, cur_y) = layout_core::scroll::offset(tree, id);
            if on_thumb {
                layout::begin_scroll_drag(tree, id, axis, if axis == 1 { py } else { px }, if axis == 1 { cur_y } else { cur_x });
            } else {
                let bars = layout_core::scroll::scrollbars(tree, id);
                let (_, _, cw, ch) = layout_core::scroll::client_rect(tree, id);
                let before = match (axis, bars.v, bars.h) {
                    (1, Some(b), _) => along < b.thumb.1 - b.track.1,
                    (0, _, Some(b)) => along < b.thumb.0 - b.track.0,
                    _ => false,
                };
                let step = if axis == 1 { ch } else { cw } * if before { -1.0 } else { 1.0 };
                if axis == 1 {
                    layout_core::scroll::set_offset(tree, id, cur_x, cur_y + step);
                } else {
                    layout_core::scroll::set_offset(tree, id, cur_x + step, cur_y);
                }
                if layout_core::scroll::offset(tree, id) != (cur_x, cur_y) { if let Some(n) = tree.node_map.get(&id) { self.scroll_events.push(n.id().0); } } layout::remember_scroll(tree); // AETHERSCROLLEVENTPANELROADS (SR1197): a track page that moved the panel owes `scroll`
            }
            self.damage_rects.push((0, 0, self.width, self.height));
            self.needs_repaint = true;
            return true;
        }
        false
    }

    /// AETHERSTYLE3 (SR103): pointer motion during a thumb drag moves the scroller's offset along with it.
    fn scrollbar_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(tree) = self.layout_tree.as_mut() else { return false };
        let (px, py) = ((x + self.scroll_x) as f32, (y + self.scroll_y) as f32);
        if !layout::continue_scroll_drag(tree, px, py, &mut self.scroll_events) { // AETHERSCROLLEVENTPANELROADS (SR1197): the drag marks a moved panel
            return false;
        }
        self.damage_rects.push((0, 0, self.width, self.height));
        self.needs_repaint = true;
        true
    }

    /// Ctrl/Cmd+A: select the document's contents (the body's children).
    pub fn select_all(&mut self) {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        if self.pdf.is_some() { return self.pdf_select_all(); } // PDF4 (SR324)
        let Some(doc) = self.document.clone() else { return };
        let root = doc.select_first("body").map(|b| b.as_node().clone()).ok().or_else(|| doc.first_child());
        let Some(root) = root else { return };
        let len = root.with_doc(|d, id| selection::node_length(d, id.0));
        let id = root.id().0;
        selection::set(Some(selection::Selection {
            anchor: selection::Point { node: id, offset: 0 },
            focus: selection::Point { node: id, offset: len },
        }));
        self.sel_drag = None;
        self.sel_changed();
    }

    /// The selected text, serialized per the HTML `innerText` algorithm (`Selection.toString()`).
    pub fn selected_text(&self) -> String {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST2 (SR1232): this engine's frame tree, selection, media and clipboard stores
        if let Some(p) = &self.pdf { return p.selected_text(); } // PDF4 (SR324)
        match (&self.layout_tree, &self.document) {
            (Some(l), Some(d)) => selection::selection_text(l, d),
            _ => String::new(),
        }
    }

    /// `BrowserCopy`: the selected text for the shell's clipboard, as `BrowserClipboardSet`; None when
    /// nothing is selected.
    pub fn copy_selection(&self) -> Option<bandy::SMessage> {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST2 (SR1232): this engine's frame tree, selection, media and clipboard stores
        let t = self.selected_text();
        (!t.is_empty()).then_some(bandy::SMessage::BrowserClipboardSet(t))
    }

    /// Requests for Stria queued by the page's media elements (posters on layout, play/pause
    /// on click, stops on navigation). The shell fires each on the bus.
    pub fn take_media_requests(&mut self) -> Vec<bandy::SMessage> {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        media::take_outbox()
    }

    /// Feed one of Stria's replies (`MediaOpened` / `MediaFrame` / `MediaEnded` /
    /// `MediaError`) to the page. Returns true when the page needs a repaint (the element's
    /// box is pushed as damage; a changed intrinsic size relayouts).
    pub fn on_media_message(&mut self, msg: &bandy::SMessage) -> bool {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        let fx = media::on_message(msg);
        if !fx.handled {
            return false;
        }
        if fx.relayout {
            self.relayout();
            return true;
        }
        for node in &fx.repaint {
            if let Some(r) = self.screen_rect_of(node) {
                self.damage_rects.push(r);
                self.needs_repaint = true;
            }
        }
        self.needs_repaint
    }

    /// The page's media elements and what Aether knows of each.
    pub fn media_elements(&self) -> Vec<media::Element> {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST2 (SR1232): this engine's frame tree, selection, media and clipboard stores
        media::snapshot()
    }

    /// Play the `i`th media element (document order). False when there is none.
    pub fn media_play(&mut self, i: usize) -> bool {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        media::snapshot().get(i).is_some_and(|e| media::play(&e.node))
    }

    /// Pause the `i`th media element.
    pub fn media_pause(&mut self, i: usize) -> bool {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        media::snapshot().get(i).is_some_and(|e| media::pause(&e.node))
    }

    /// Seek the `i`th media element to `position_ns`.
    pub fn media_seek(&mut self, i: usize, position_ns: u64) -> bool {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        media::snapshot().get(i).is_some_and(|e| media::seek(&e.node, position_ns))
    }

    /// AETHERMEDIA (SR107): ask for every `loading=lazy` `<img>` whose box is within Chromium's
    /// 1250 px margin of the viewport and not yet decoded (`images::request_lazy` fetches off-thread;
    /// `tick` installs the result and relayouts).
    fn lazy_images_pass(&self) {
        let Some(doc) = self.document.as_ref() else { return };
        let Ok(imgs) = doc.select("img[loading]") else { return };
        let base = images::page_base();
        for img in imgs {
            let node = img.as_node();
            if !images::is_lazy(&img.attributes.borrow()) {
                continue;
            }
            let Some(src) = images::img_source(node, images::SELECTION_VIEWPORT) else { continue };
            if src.starts_with("data:") {
                continue;
            }
            let abs = images::resolve(&base, &src);
            if !(abs.starts_with("http://") || abs.starts_with("https://")) || images::has(&abs) || images::failed(&abs) { // AETHERIMGLAZYBROKEN (SR1228): a settled-failed url is not asked again until a new request is decided
                continue;
            }
            if let Some((_, y, _, h)) = self.box_of(node) {
                if images::lazy_should_load(y, h, self.scroll_y as f32, self.height as f32) {
                    images::request_lazy(&abs);
                }
            }
        }
    }

    /// Absolute (document) border box of `node`'s layout box where the painter draws it: (x, y, w, h).
    pub fn box_of(&self, node: &crate::dom::NodeRef) -> Option<(f32, f32, f32, f32)> {
        self.box_rect(node, true) // AETHERENGINEBOXOFPAINTED (SR1191): layout_core's painted origin (scroller shifts, the fixed pin, sticky holds), not a taffy location sum
    }

    /// `node`'s box as a damage rect in viewport pixels, clamped; None when off screen.
    fn screen_rect_of(&self, node: &crate::dom::NodeRef) -> Option<(u32, u32, u32, u32)> {
        let (x, y, w, h) = self.box_of(node)?;
        let x0 = (x as f64 - self.scroll_x).floor().max(0.0) as u32;
        let y0 = (y as f64 - self.scroll_y).floor().max(0.0) as u32;
        let x1 = ((x + w) as f64 - self.scroll_x).ceil().clamp(0.0, self.width as f64) as u32;
        let y1 = ((y + h) as f64 - self.scroll_y).ceil().clamp(0.0, self.height as f64) as u32;
        (x1 > x0 && y1 > y0).then(|| (x0, y0, x1 - x0, y1 - y0)) // AETHERTEXTCHANGEFOCUSSYNC (SR1261): lazy — an off-screen box (y0 past y1) no longer underflows (a Tab or script focus damages it)
    }

    pub fn surface(&self) -> &[u8] {
        &self.surface
    }

    /// One turn of the event loop: fire the timers due right now, then settle
    /// the microtasks they queued.
    ///
    /// Both halves are bounded by construction (see `event_loop`): the due set
    /// is snapshotted before any callback runs, so a callback that re-arms
    /// itself waits for the NEXT tick, and the job drain has a ceiling. A tick
    /// therefore always returns — which is the whole point, since the shell's
    /// `select!` loop cannot service navigation while it is inside one.
    pub fn tick(&mut self) -> bool {
        let _pg = js::scope(&self.js_engine); // AETHERJSPAGEPERENGINE (SR1204): this engine's page state for the whole entry
        crate::css::set_page_scroll(self.document.as_ref(), self.scroll_x, self.scroll_y); // AETHERSTYLE3C (SR122): scroll-state(stuck) reads it
        if let Some(js) = &mut self.js_engine {
            js.set_viewport(self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
            js.tick(); js::loader::window_load_tail(&mut js.vm, false); // AETHERWINDOWLOADWAITSIMAGES (SR1223): an owed window load fires the tick after the last eager img settled (its load / error task ran in this js.tick)
        }
        if let Some(url) = js::take_script_navigation() {
            self.pending_nav = Some(forms::OpenDocument::get(url));
        }
        if let Some(nav) = js::take_form_submission() {
            self.pending_nav = Some(nav); // AETHERFORMS (SR79): a script-started submission (POST or GET) navigates
        }
        self.drain_history_ops(); self.adopt_script_focus(); self.key_up_flush(); // AETHERINPUTKEYPATH (SR1296): a keyup owed with no Text yet goes out at the tick; AETHERTEXTCHANGEFOCUSSYNC (SR1261): a script focus move reaches the engine (caret, Tab, typing)
        if js::take_mutated() {
            self.relayout();
        }
        self.apply_script_page_scroll(); let scrolled = self.layout_tree.as_mut().map(|t| layout::scroll_frame(t, &mut self.scroll_events)).unwrap_or(false); self.fire_scroll_events(); // AETHERWINDOWSCROLLAPPLY (SR1177): a script's page scroll applies through the wheel's arm; AETHERSCROLLEVENTRAFTIMING (SR1215): script / smooth panel scrolls step before the one flush, so they fire in this frame
        // AETHERSTYLE3 (SR103): CSS transitions and animations advance one frame on the shell's tick.
        // AETHERPAINTPERF (SR130): a frame that only moved ink-bounded values damages the animated boxes' ink.
        let (frame, animated) = self.layout_tree.as_mut().map(|t| css::animation_frame_scoped(t, scrolled)).unwrap_or((css::anim::Frame::Idle, None)); // AETHERSCROLLEVENTRAFTIMING (SR1215): the panel scroll step ran before the flush; a moved offset repaints
        match frame {
            css::anim::Frame::Relayout => self.relayout(),
            css::anim::Frame::Repaint => {
                match animated.and_then(|keys| self.animation_damage(&keys)) {
                    Some(rects) => self.damage_rects.extend(rects),
                    None => self.damage_rects.push((0, 0, self.width, self.height)),
                }
                self.needs_repaint = true;
            }
            css::anim::Frame::Idle => {}
        }
        if self.js_engine.as_mut().map_or(0, |js| js::animations::poll(&mut js.vm)) > 0 && js::take_mutated() { self.relayout(); } // AETHERANIMATIONEVENTSSAMEFRAME (SR1219): HTML §8.1.7.3 "update animations and send events": the frame's animation events, `ready` and `finish` go out after the scroll steps and the timeline advance, before the rAF callbacks; a handler's write lays out this frame
        if self.js_engine.as_mut().map_or(0, |js| js.drain_raf_once()) > 0 && js::take_mutated() { self.relayout(); } // AETHERSCROLLEVENTRAFTIMING (SR1215): HTML §8.1.7.3: one rAF pass and the observer updates after the scroll steps and the animation update, before paint; a callback's DOM write lays out this frame
        if crate::fonts::webfont::take_net_settled() { crate::js::touch(); } self.scroll_state_restyle(true); if css::take_script_links_settled() > 0 { self.relayout(); } if images::take_lazy_loaded() > 0 { // AETHERSCRIPTINSERTEDSTYLESHEET (SR1238): a settled script link joins the cascade before its load / error task runs next frame; AETHERFONTFACENETSOURCE (SR1235): script font fetches settle into the one byte store; the faces waiting re-probe as the next task
            self.relayout(); // AETHERMEDIA (SR107): a lazy image arrived — its box takes its size
            self.lazy_images_pass();
        }
        self.rehover(); self.sel_changed(); // AETHERINPUTCLICKPATH (SR1295): the frame's relayouts are done: the pointer re-hits what moved under it
        // The focused field's caret blinks: repaint its box when the phase flips.
        if let Some(node) = self.editing_node() {
            let on = (self.caret_epoch.elapsed().as_millis() / CARET_BLINK_MS) % 2 == 0;
            if on != self.caret_on {
                self.caret_on = on;
                self.damage_node(&node);
            }
        }

        if self.font.owed(self.font_clock.elapsed().as_millis() as u64) && self.document.is_some() {
            // FONTSIZE (SR10610): widths and glyphs of the last frame stand in for some: laid out on no kept box, and painted whole.
            (self.layout_tree, self.last_snap, self.paint_diff) = (None, None, None);
            self.relayout();
        }
        let needs_repaint = self.needs_repaint;
        self.needs_repaint = false;
        needs_repaint
    }
    
    /// The element a pointer at viewport (`x`, `y`) hits — see [`Self::hit_test_at`].
    fn hit_test(&self, x: f64, y: f64) -> Option<crate::dom::NodeRef> {
        self.hit_test_at(x, y).map(|(n, _)| n)
    }

    /// AETHERHOVER (SR67): hit testing in PAINT order (CSS 2.2 Appendix E, the order
    /// `render::render_frame` paints in), not tree order: within a stacking context the topmost
    /// thing painted wins — positioned / z-indexed layers by (z, order) above the normal flow (z >= 0)
    /// or below it (z < 0), and in the flow a later box over an earlier one, an atomic inline over its
    /// line, a glyph run over its inline box. `visibility: hidden` and `display: none` subtrees are not
    /// targets, an `overflow` clip bounds its descendants. Returns the hit ELEMENT (a text run resolves
    /// to its parent element, as UI Events targets do) and whether the point is over a glyph run (the
    /// `auto` cursor's I-beam). A point inside the viewport over no box hits the root element.
    pub fn hit_test_at(&self, x: f64, y: f64) -> Option<(crate::dom::NodeRef, bool)> {
        let _pg = js::scope(&self.js_engine); // AETHERJSPAGEPERENGINE (SR1204): this engine's page state for the whole entry
        let layout = self.layout_tree.as_ref()?;
        let cx = HitCtx {
            layout,
            px: (x + self.scroll_x) as f32,
            py: (y + self.scroll_y) as f32,
            sx: self.scroll_x as i32 as f32,
            sy: self.scroll_y as i32 as f32,
            vp: (self.width, self.height),
            top: Vec::new(),
        };
        let all = (f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY);
        // AETHERFIT (SR189): HTML §15.5.x "the top layer" is painted above the document, so it is hit first — its
        // boxes in reverse top-layer order, an inert one (below the topmost modal dialog) skipped — each as its own
        // stacking context from its parent's origin; the document walk then skips them (render's rule).
        let top: Vec<(taffy::prelude::NodeId, bool)> = js::toplayer::top_layer()
            .into_iter()
            .filter_map(|(dom, _)| render::top_layer_box(layout, html_core::NodeId(dom)).map(|t| (t, js::toplayer::is_inert(dom))))
            .collect();
        let cx = HitCtx { top: top.iter().map(|(t, _)| *t).collect(), ..cx };
        let top_hit = top.iter().rev().filter(|(_, inert)| !inert).find_map(|(t, _)| {
            let parent = layout.taffy.parent(*t).and_then(|p| layout_core::scroll::box_origin(layout, p, (cx.sx, cx.sy))).unwrap_or((0.0, 0.0));
            hit_context(&cx, *t, parent, all)
        });
        let (mut tid, over_text) = top_hit.or_else(|| hit_context(&cx, layout.root_node, (0.0, 0.0), all)).unwrap_or((layout.root_node, false));
        loop {
            if let Some(n) = layout.node_map.get(&tid) {
                if n.is_element() {
                    return Some((js::svg_dom::hit_into(n.clone(), x, y), over_text)); // AETHERSVGDOMGEOMETRY (SR1297): continued into an inline svg to the shape under the point
                }
                if let Some(p) = n.parent().filter(|p| p.is_element()) {
                    return Some((p, over_text));
                }
                // The layout root is the Document: the canvas hits the document element.
                if n.as_document().is_some() {
                    return n.children().find(|c| c.is_element()).map(|e| (e, false));
                }
            }
            tid = layout.taffy.parent(tid)?;
        }
    }

    /// AETHERHOVER (SR67): the pointer moved to viewport (`x`, `y`). Hit tests in paint order; when the
    /// hovered element changes, fires UI Events §5.3's boundary events at the page — `mouseout` at the
    /// old target, `mouseleave` at each element left (innermost first), `mouseover` at the new target,
    /// `mouseenter` at each element entered (outermost first), Chromium's order — moves css_core's
    /// `:hover` flag onto the new path and re-styles ONCE (only when the page has a `:hover` rule or a
    /// listener mutated the DOM); then `mousemove` at the target, and the cursor on the hovered element
    /// is recomputed (a change is staged for [`Self::take_cursor_change`]). A motion that stays on the
    /// same element costs one hit test and one `mousemove`.
    pub fn pointer_moved(&mut self, x: f64, y: f64) {
        let _pg = js::scope(&self.js_engine); // AETHERJSPAGEPERENGINE (SR1204): this engine's page state for the whole entry
        self.selection_pointer_moved(x, y); if self.pdf.is_some() { return self.pdf_hover(x, y); } // AETHERSELECT (SR69): the drag extends while the button is held
        js::events::set_movement(self.pointer.map_or((0.0, 0.0), |(px, py)| (x - px, y - py))); self.pointer = Some((x, y)); // AETHERINPUTCLICKPATH (SR1295): movementX/Y = the delta from the previous dispatched move
        let hit = self.hit_test_at(x, y);
        // AETHERFIT (SR189): an inert hit is retargeted (HTML §6.3) BEFORE the hover path, so the boundary events
        // fire once at the modal dialog rather than once per inert element.
        let target = hit.as_ref().map(|(n, _)| retargeted(n));
        let new_path: Vec<crate::dom::NodeRef> = match &target {
            Some(t) => std::iter::once(t.clone()).chain(t.ancestors().filter(|a| a.is_element())).collect(),
            None => Vec::new(),
        };
        let client = (x, y);
        let mut mutated = false;
        if new_path != self.hover_path {
            let old_path = std::mem::replace(&mut self.hover_path, new_path.clone());
            if let Some(js_engine) = &mut self.js_engine {
                js_engine.set_viewport(self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
                let vm = &mut js_engine.vm;
                let id = |n: &crate::dom::NodeRef| n.id().0;
                let (old_t, new_t) = (old_path.first().map(id), new_path.first().map(id));
                for pass in [1u8, 2] { js::events::set_boundary_pass(pass); if let Some(o) = old_t { // AETHERINPUTCLICKPATH (SR1295): every pointer boundary event, then every mouse one (Chromium's order)
                    js::events::user_mouse(vm, o, "mouseout", client, new_t);
                }
                for n in old_path.iter().filter(|n| !new_path.contains(n)) {
                    js::events::user_mouse(vm, id(n), "mouseleave", client, new_t);
                }
                if let Some(t) = new_t {
                    js::events::user_mouse(vm, t, "mouseover", client, old_t);
                }
                for n in new_path.iter().rev().filter(|n| !old_path.contains(n)) {
                    js::events::user_mouse(vm, id(n), "mouseenter", client, old_t);
                }
                } js::events::set_boundary_pass(0); mutated = js::take_mutated(); // AETHERINPUTCLICKPATH (SR1295): the two passes end
            }
            self.apply_hover_chain();
            if mutated || css::with_page_links(self.document.as_ref(), &self.stylesheets).iter().any(|s| s.contains(":hover")) {
                self.relayout();
                mutated = false;
            }
        }
        if let (Some(t), Some(js_engine)) = (&target, &mut self.js_engine) {
            js_engine.set_viewport(self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
            js::events::user_mouse(&mut js_engine.vm, t.id().0, "mousemove", client, None);
            mutated |= js::take_mutated();
        }
        if mutated {
            self.relayout();
        }
        if let Some(url) = js::take_script_navigation() {
            self.pending_nav = Some(forms::OpenDocument { url, method: forms::HttpMethod::Get, body: None, content_type: None });
        }
        if let Some(nav) = js::take_form_submission() {
            self.pending_nav = Some(nav); // AETHERFORMS (SR79): a script-started submission (POST or GET) navigates
        }
        let _ = self.cursor_image(); let cursor = match &target { // AETHERCSSIMAGESETCURSOR (SR1259): the hover update asks the hovered url cursor (only hovered cursors fetch)
            Some(t) => css::cursor_for(t, hit.as_ref().is_some_and(|(_, text)| *text)),
            None => "default".to_string(),
        };
        if cursor != self.cursor {
            self.cursor = cursor.clone();
            self.pending_cursor = Some(cursor);
        }
    }

    /// Sets css_core's `:hover` state to the current hover path (the matcher reads it per element).
    fn apply_hover_chain(&self) {
        match self.hover_path.first() {
            Some(t) => {
                let ids: Vec<html_core::NodeId> = self.hover_path.iter().map(|n| n.id()).collect();
                t.with_doc(|doc, _| crate::dom::El::set_hover_chain(doc, &ids));
            }
            None => crate::dom::El::clear_hover_chain(),
        }
    }

    /// The cursor keyword (css-ui-4 §5.1; also the GTK/freedesktop cursor name) the hovered element
    /// asks for, when it changed since the last call. The shell raises it as `BrowserCursorChanged`.
    pub fn take_cursor_change(&mut self) -> Option<String> {
        self.pending_cursor.take()
    }

    /// The cursor keyword over the hovered element right now.
    pub fn cursor(&self) -> &str {
        &self.cursor
    }

    pub fn handle_event(&mut self, event: api::events::Event) {
        let _pg = js::scope(&self.js_engine); self.adopt_script_focus(); if !matches!(event, api::events::Event::Text(_)) { self.key_up_flush(); } // AETHERINPUTKEYPATH (SR1296): an owed keyup goes out before any other event; AETHERJSPAGEPERENGINE (SR1204): this engine's page state for the whole entry; AETHERTEXTCHANGEFOCUSSYNC (SR1261): a script focus() / blur() / removal reaches the engine before the event routes
        match event {
            api::events::Event::Scroll(dx, dy) => {
                if self.wheel_canceled(dx, dy) { return; } // AETHERWHEELEVENTCANCEL (SR1211): a canceled wheel skips the panel and page scroll
                // AETHERSTYLE3 (SR103): the innermost user-scrollable box under the pointer takes the delta
                // first; what its chain cannot take scrolls the viewport (css-overscroll-1 §2).
                let dy = match (self.pointer, self.layout_tree.as_mut()) {
                    (Some((px, py)), Some(tree)) => {
                        let vs = (self.scroll_x as i32 as f32, self.scroll_y as i32 as f32);
                        let chain = layout_core::scroll::scrollers_at(tree, (px + self.scroll_x) as f32, (py + self.scroll_y) as f32, vs);
                        if chain.is_empty() {
                            dy
                        } else {
                            let (_, ry) = Self::scroll_panels(tree, &chain, dx as f32, dy as f32, &mut self.scroll_events); // AETHERSCROLLEVENTWHEEL (SR1192): a panel that moved owes `scroll`
                            if (ry as f64 - dy).abs() > 1e-6 {
                                layout::remember_scroll(tree);
                                self.damage_rects.push((0, 0, self.width, self.height));
                                self.needs_repaint = true;
                            }
                            ry as f64
                        }
                    }
                    _ => dy,
                };
                let old_sy = self.scroll_y;
                // Clamp to the document: [0, content height - viewport].
                let max_scroll = self
                    .layout_tree
                    .as_ref()
                    .and_then(|t| t.taffy.layout(t.root_node).ok().map(|l| l.size.height))
                    .map(|h| (h as f64 - self.height as f64).max(0.0))
                    .unwrap_or(f64::MAX);
                let max_scroll = self.pdf.as_ref().map_or(max_scroll, |p| p.max_scroll(self.height as f64)); // PDF4 (SR324)
                self.scroll_y = (self.scroll_y + dy).clamp(0.0, max_scroll); self.pdf_scroll_x(dx); // PDF4-HSCROLL (SR360): the clamp's x half on a PDF (pdf/mod.rs)
                if self.scroll_y != old_sy { self.scroll_events.push(js::dom::main_doc()); } // AETHERSCROLLEVENTWHEEL (SR1192): a page scroll that moved owes `scroll` at the document
                self.lazy_images_pass(); // AETHERMEDIA (SR107): loading=lazy images nearing the viewport
                // Integer shift must equal the difference of the TRUNCATED
                // positions the renderer will actually paint at — deriving it
                // from the fractional delta lets retained pixels drift against
                // fresh paint under precise-trackpad deltas (duplicated lines
                // a few px apart).
                let idy = (self.scroll_y as i32) - (old_sy as i32);

                if idy != 0 {
                    let w = self.width as usize;
                    let h = self.height as usize;
                    
                    if idy > 0 && idy < h as i32 {
                        // Scrolling down, document moves up, shift pixels UP
                        let shift = idy as usize * w * 4;
                        self.surface.copy_within(shift.., 0);
                        self.damage_rects.push((0, (h as i32 - idy) as u32, self.width, idy as u32)); self.holder_damage(old_sy as i32); // AETHERCSSSTICKYSCROLLDAMAGERECTS (SR1139)
                    } else if idy < 0 && -idy < h as i32 {
                        // Scrolling up, document moves down, shift pixels DOWN
                        let shift = (-idy) as usize * w * 4;
                        let src_len = (h - (-idy) as usize) * w * 4;
                        self.surface.copy_within(0..src_len, shift);
                        self.damage_rects.push((0, 0, self.width, (-idy) as u32)); self.holder_damage(old_sy as i32); // AETHERCSSSTICKYSCROLLDAMAGERECTS (SR1139)
                    } else {
                        self.damage_rects.push((0, 0, self.width, self.height));
                    }
                    self.needs_repaint = true;
                }
            }
            api::events::Event::Resize(w, h) => {
                self.width = w; self.pdf_resized(); // PDF4-HSCROLL (SR360): the thumbnail strip's CSS width follows the zoom, scroll_x re-clamps
                self.height = h;
                self.surface = vec![255; (w * h * 4) as usize];
                // Real reflow: media queries and wrap widths depend on the
                // viewport, so relayout — not just repaint.
                self.relayout(); self.pdf_refit(); if js::html::img_environment_change(&|n: &crate::dom::NodeRef| self.box_of(n).is_some_and(|(_, y, _, h)| images::lazy_should_load(y, h, self.scroll_y as f32, self.height as f32))) > 0 { self.relayout(); } if let Some(js) = &mut self.js_engine { js.set_viewport(w as f32, h as f32, (self.scroll_x, self.scroll_y)); js::window::media_environment_changed(&mut js.vm); } // AETHERAUDITJSSMALLFIXES (SR1263): the new viewport reaches script now and every MediaQueryList that flipped queues its `change`; PDF4-FIT (SR389): re-fit after the arm (a zoom inside it re-enters Resize); AETHERIMGENVIRONMENTCHANGE (SR1246): the new environment re-selects (HTML react to environment changes); an upgrade asked lays out what the img keeps showing
            }
            api::events::Event::Text(text) => {
                // Typed characters land at the caret of the focused text control (input or textarea
                // alike), replacing the selection.
                if self.key_text_take() { self.insert_text(&text); } self.key_up_flush(); // AETHERINPUTKEYPATH (SR1296): a canceled keydown / keypress drops its text; the owed keyup follows the input
            }
            api::events::Event::KeyDown(key) => {
                media::note_user_activation(); // AETHERMEDIA2 (SR134): a trusted key is a user activation
                // AETHEREVENTS (SR80): UI Events §5.6 — a trusted `keydown` at the focused element runs
                // first and a canceled one suppresses the default (editing, activation, scrolling); the
                // `keyup` follows the default.
                self.key_down_seq(&key); // AETHERINPUTKEYPATH (SR1296): keydown, keypress, the default (`key_down_seq`)
                self.key_up_after(key); // AETHERINPUTKEYPATH (SR1296): keyup now, or after the shell's Text
            }
            api::events::Event::MouseMove(x, y) => self.pointer_moved(x, y),
            api::events::Event::MouseDown(x, y) => {
                // AETHEREVENTS (SR80): a trusted `mousedown` first; a canceled one starts no selection.
                let pressed = self.press_begin(x, y); if self.button_event("mousedown", x, y) { // AETHERINPUTCLICKPATH (SR1295): the press count and the pressed element before the dispatch
                    self.press_focus(pressed); self.selection_press(x, y); // AETHERINPUTCLICKPATH (SR1295): an uncanceled mousedown moves focus (UI Events §5.3.3), before the selection starts
                }
            }
            api::events::Event::MouseUp(x, y) => {
                self.pointer_released(); if self.pdf.is_some() { return self.pdf_release(x, y); } // AETHERSELECT (SR69): the drag ends before the click is routed
                css::note_focus_modality(true); // AETHERGEN (SR71): click focus is pointer-modal
                let Some(node) = self.hit_test(x, y) else {
                    crate::dom::a11y::focus::set_starting_point(None);
                    return;
                };
                // AETHERFIT2 (SR191): the defaults below (the focus starting point, media, the link / control / label
                // walk) run on the RETARGETED hit — a click on a modal dialog's inert document lands on the dialog
                // (HTML §6.3). The JS dispatch keeps the raw hit: `user_button` / `click_with_activation` retarget
                // themselves, and light dismiss (`closedby=any`) needs to know the click fell outside the dialog.
                let mut def = retargeted(&node);
                crate::dom::a11y::focus::set_starting_point(Some(def.clone())); // AETHERA11Y (SR119): HTML §6.6.3
                // Script click handlers run first (bubbling); a handled
                // click still follows links, matching default behavior.
                // The click's activation behavior runs here too: a checkbox
                // toggles (a radio checks, unchecking its group) before the
                // listeners see it, reverted if one cancels.
                let mut canceled = false;
                if let Some(js_engine) = &mut self.js_engine {
                    js_engine.set_viewport(self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
                    js::events::user_button(&mut js_engine.vm, node.id().0, "mouseup", (x, y)); // AETHEREVENTS (SR80)
                    let off = Self::disabled_hit(&node); if !off { let Some(ct) = js::events::click_target(node.id().0).map(js::dom::node_ref) else { return; }; def = retargeted(&ct); js::events::set_click_point(Some((x, y))); js_engine.click(&ct); if self.press_detail == 2 { js::events::user_dblclick(&mut js_engine.vm, ct.id().0, (x, y)); } } // AETHERINPUTCLICKPATH (SR1295): the click at the common ancestor of press and release (none when one left the document), its point and count, then dblclick; AETHERFORMSSUBMITROAD (SR1278): a hit on or inside a disabled control gets its mouseup but no click (Chromium)
                    canceled = off || js::last_click_canceled();
                    if js::take_mutated() {
                        self.relayout();
                    }
                }
                if canceled {
                    return;
                }
                // A click on (or inside) a media element toggles it:
                // play (PlayMedia toward Stria — the page's own stream,
                // no site code) when not playing, MediaPause when it is.
                media::toggle(&def);
                // The hit is the DEEPEST box — usually the text run
                // inside the link or the button — so walk ancestors for
                // the element whose default action the click runs.
                if self.editable_click(&def) { return; } let mut cur = Some(def); // AETHERCONTENTEDITABLEBLOB (SR1271): a click in an editing host focuses the host (the press placed the caret)
                while let Some(n) = cur {
                    if let Some(el) = n.as_element() {
                        match el.name.local.as_ref() {
                            "a" => {
                                if let Some(href) = el.attributes.borrow().get("href") {
                                    // AETHERDEBT SR93: a `javascript:` URL is the page's — the click's
                                    // activation behavior (js/events.rs follow_hyperlink) already
                                    // queued its script; it is never a navigation for the shell.
                                    let t = href.trim_start_matches(|c: char| c.is_ascii_whitespace() || c.is_ascii_control());
                                    if t.len() >= 11 && t.is_char_boundary(11) && t[..11].eq_ignore_ascii_case("javascript:") {
                                        return;
                                    }
                                    let base = self.history.get(self.history_idx).cloned().unwrap_or_default();
                                    let url = images::resolve(&base, href);
                                    self.pending_nav = Some(forms::OpenDocument::get(url));
                                }
                                return;
                            }
                            "input" | "textarea" | "select" | "button" => {
                                if forms::is_disabled(&n) {
                                    return;
                                }
                                let coords = self
                                    .box_of(&n)
                                    .map(|(bx, by, _, _)| {
                                        ((x + self.scroll_x - bx as f64).max(0.0) as i32, (y + self.scroll_y - by as f64).max(0.0) as i32)
                                    })
                                    .unwrap_or((0, 0));
                                if forms::is_text_editable(&n) && self.focused_node.as_ref() == Some(&n) { // AETHERINPUTCLICKPATH (SR1295): focus moved at the mousedown; a prevented one places no caret
                                    // The caret goes where the click landed (the nearest grapheme
                                    // boundary on the painted run).
                                    let at = self.caret_from_point(&n, x, y);
                                    self.edit = forms::edit::EditState::at(at); self.edit.upstream = Self::is_textarea(&n) && self.textarea_click_upstream(&n, y, at); // AETHERTEXTAREAWRAPAFFINITY (SR1213): a click past a wrapped row's end is upstream, one at a row's start downstream
                                    self.after_edit(&n, false);
                                } else {
                                    self.control_clicked(&n, coords);
                                }
                                return;
                            }
                            "label" => {
                                // A label's activation behavior: the click goes on to its control.
                                if let Some(control) = Self::labeled_control(&n) {
                                    if forms::is_text_editable(&control) {
                                        self.set_focus(Some(control.clone()));
                                    } else if !forms::is_disabled(&control) {
                                        self.set_focus(Some(control.clone()));
                                        if self.js_engine.is_some() {
                                            // The label's activation behavior already ran inside the click's
                                            // dispatch above (js/events.rs activation_behavior "label": a
                                            // synthetic click on the control, its checkbox/radio toggle and a
                                            // submit button's submission included); a second click here undid
                                            // the toggle. The submission it queued navigates now.
                                            self.repaint_checkable(&control);
                                            if let Some(nav) = js::take_form_submission() {
                                                self.pending_nav = Some(nav);
                                            }
                                        } else {
                                            self.activate(&control, (0, 0));
                                        }
                                    }
                                    return;
                                }
                            }
                            _ => {}
                        }
                    }
                    cur = n.parent();
                }
            }
        }
    }

    /// The focused control when it is a text control the user can type into.
    /// AETHEREVENTS (SR80): fires a trusted `keydown`/`keyup` for the shell key string `key` at the
    /// focused element (`api::uievents` maps it to key/code/location/keyCode). Returns false when a
    /// listener canceled it; true when it went unheard or no script runs.
    fn key_event(&mut self, ty: &str, key: &str) -> bool {
        let Some(k) = api::uievents::key_init(key).map(|k| k.for_event(ty)) else { return true }; // AETHERINPUTKEYPATH (SR1296): keypress / keyup members
        let focused = self.focused_node.as_ref().map(|n| n.id().0);
        let Some(js_engine) = &mut self.js_engine else { return true };
        js_engine.set_viewport(self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
        let ok = js::events::user_key(&mut js_engine.vm, focused, ty, &k);
        if js::take_mutated() {
            self.relayout();
        }
        ok
    }

    /// AETHEREVENTS (SR80): fires a trusted `mousedown`/`mouseup` at the element under viewport
    /// (`x`, `y`). Returns false when a listener canceled it.
    fn button_event(&mut self, ty: &str, x: f64, y: f64) -> bool {
        let Some(node) = self.hit_test(x, y) else { return true };
        let Some(js_engine) = &mut self.js_engine else { return true };
        js_engine.set_viewport(self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
        let ok = js::events::user_button(&mut js_engine.vm, node.id().0, ty, (x, y));
        if js::take_mutated() {
            self.relayout();
        }
        ok
    }

    /// The default action of a key press (the shell's `KeyDown`), when the page's `keydown` did not
    /// cancel it.
    fn key_default(&mut self, key: String) {
        // AETHERA11Y (SR119): sequential focus navigation (Tab, Enter on links, the arrow keys in
        // composite widgets) before the page's own default; a key it handles is consumed.
        if self.save_key(&key) { return; } if self.pdf_key(&key) { return; } if crate::dom::a11y::keyboard::handle_key(self, &key) {
            return;
        }
        // A focused text control takes its editing keys first (forms::edit); the page only
        // scrolls by keyboard when no field holds the keys.
        if self.editable_key(&key) { return; } if let Some(node) = self.editing_node() { // AETHERCONTENTEDITABLEBLOB (SR1271): a focused editing host takes its editing keys (after the uncanceled keydown and Tab)
            let multiline = Self::is_textarea(&node);
            let mut value = forms::control_value(&node); self.typing_sync_in(&node, &value); let edit_was = self.edit; // AETHERINPUTTYPINGFACTS (SR1279): the realm's selection (the owner) into the engine caret; the caret a canceled beforeinput restores
            let before = value.clone(); if let (true, (m, Some(k @ (forms::edit::Key::Up | forms::edit::Key::Down | forms::edit::Key::Home | forms::edit::Key::End)))) = (multiline, forms::edit::parse_key(&key)) { if let Some((to, up, goal)) = self.layout_tree.as_ref().zip(self.control_advancer(&node)).filter(|_| !m.ctrl || matches!(k, forms::edit::Key::Up | forms::edit::Key::Down)).and_then(|(l, adv)| render::textarea_caret_key(l, &node, &adv, &value, forms::edit::snap(&value, self.edit.caret), self.edit.upstream, self.edit.goal_x.map(f32::from_bits), k)) { self.edit.caret = to; self.edit.upstream = up; self.edit.goal_x = goal.map(f32::to_bits); if !m.shift { self.edit.anchor = to; } self.after_edit(&node, false); return; } } // AETHERTEXTAREAWRAPCLICK (SR1209): a textarea's Up / Down move by VISUAL row (SR1206's rows), Shift extends; AETHERTEXTAREAWRAPAFFINITY (SR1213): Home / End by visual row too (Ctrl+Home / End stay the value's), with the caret's affinity and goal x
            match self.edit.key(&mut value, &key, multiline) {
                forms::edit::Outcome::Edited => {
                    if value != before {
                        let Some(it) = self.typing_before(&node, Self::typing_key_type(&key), None, edit_was) else { return }; js::set_control_value(&node, value); // AETHERINPUTTYPINGFACTS (SR1279): beforeinput ahead of the mutation; canceled drops the edit
                        self.after_typing(&node, it, None); // AETHERINPUTTYPINGFACTS (SR1279): the InputEvent `input`
                    } else {
                        self.after_edit(&node, false);
                    }
                    return;
                }
                forms::edit::Outcome::Moved | forms::edit::Outcome::Consumed => {
                    self.after_edit(&node, false);
                    return;
                }
                forms::edit::Outcome::Submit => {
                    self.commit_text_change(&node); self.implicit_submission(&node); // AETHERTEXTCHANGEFOCUSSYNC (SR1261): Enter commits `change` before the implicit submission
                    return;
                }
                forms::edit::Outcome::Unhandled => {}
            }
        } else if let Some(node) = self.focused_node.clone() {
            // A focused checkbox, radio or button: Space (and Return on a button) activates it.
            let (_, k) = forms::edit::parse_key(&key);
            let checkable = matches!(
                layout::control_kind(&node),
                Some(layout::Control::Checkbox | layout::Control::Radio)
            );
            let button = layout::control_kind(&node) == Some(layout::Control::Button);
            if (k == Some(forms::edit::Key::Space) && (checkable || button))
                || (k == Some(forms::edit::Key::Return) && button)
            {
                if k == Some(forms::edit::Key::Return) { self.activate(&node, (0, 0)); } // AETHERINPUTKEYPATH (SR1296): Space activates at its keyup (`key_down_seq` arms it) and does not scroll
                return;
            }
        }
        self.key_scroll(&key);
    }

    fn editing_node(&self) -> Option<crate::dom::NodeRef> {
        self.focused_node.clone().filter(forms::is_text_editable)
    }

    fn is_textarea(node: &crate::dom::NodeRef) -> bool {
        node.as_element().is_some_and(|e| &*e.name.local == "textarea")
    }

    /// Moves focus (None blurs). A newly focused text control gets a collapsed caret at the start of its
    /// value (Chromium restores a never-set selection to 0 on `focus()`/autofocus; a click then places it).
    fn set_focus(&mut self, node: Option<crate::dom::NodeRef>) {
        if self.focused_node == node {
            return;
        }
        if let Some(old) = self.focused_node.take() {
            self.damage_node(&old);
        }
        if let Some(n) = &node {
            self.edit = forms::edit::EditState::at(0); self.typing_sync_in(n, &forms::control_value(n)); // AETHERINPUTTYPINGFACTS (SR1279): focus restores the control's own selection (0 when never set)
            self.caret_epoch = std::time::Instant::now();
            self.caret_on = true;
            self.damage_node(n);
        }
        self.focused_node = node; self.focus_sync_script(); // AETHERTEXTCHANGEFOCUSSYNC (SR1261): activeElement and the focus events through the ONE focus update steps
    }

    /// AETHERPAINTPERF (SR130): the damage of an animation frame that moved only ink-bounded values on `keys`
    /// (`css::animation_frame_scoped`): the last frame's subtree ink of every box of those elements and every box
    /// under them (a colour inherits; an opacity group hoists its positioned descendants), as one viewport rect.
    /// The values moved no box (they are paint-only) and their ink stays inside that ink. None — damage the
    /// viewport — when the scopes are off, the index is not this layout's or this scroll's, an animated element
    /// is the root or `body` (the canvas takes their background), one of the boxes has an outline (painted after
    /// the walk, outside the box, in `currentColor`), or some of that ink is unbounded.
    fn animation_damage(&self, keys: &[html_core::NodeId]) -> Option<Vec<(u32, u32, u32, u32)>> {
        if !crate::perf::scoped() || self.index_epoch != self.layout_epoch {
            return None;
        }
        let layout = self.layout_tree.as_ref()?;
        let doc = self.document.as_ref()?;
        let canvas_owner = doc.with_doc(|d, _| {
            keys.iter().any(|k| d.parent(*k) == Some(html_core::Document::ROOT) || d.element(*k).is_some_and(|e| e.local.as_str() == "body"))
        });
        if canvas_owner {
            return None;
        }
        let mut stack: Vec<taffy::prelude::NodeId> =
            layout.node_map.iter().filter(|(_, n)| n.is_element() && keys.contains(&n.id())).map(|(t, _)| *t).collect();
        let mut boxes = Vec::new();
        while let Some(t) = stack.pop() {
            boxes.push(t);
            stack.extend(layout.taffy.children(t).unwrap_or_default());
        }
        // An outline paints after the walk, outside the box (`render::focusring`), in `currentColor` by default.
        if boxes.iter().any(|t| layout.paint_map.get(t).and_then(layout_core::paint::outline_of).is_some()) {
            return None;
        }
        let (ink, scroll) = render::subtree_ink(&boxes);
        if scroll != (self.scroll_x as i32, self.scroll_y as i32) {
            return None;
        }
        let ink = ink?;
        let x0 = ink.0.floor().max(0.0);
        let y0 = ink.1.floor().max(0.0);
        let x1 = ink.2.ceil().min(self.width as f32);
        let y1 = ink.3.ceil().min(self.height as f32);
        if x1 <= x0 || y1 <= y0 {
            return Some(Vec::new()); // nothing of them is on screen
        }
        Some(vec![(x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32)])
    }

    /// Marks `node`'s box damaged for the next frame.
    fn damage_node(&mut self, node: &crate::dom::NodeRef) {
        if let Some(r) = self.screen_rect_of(node) {
            self.damage_rects.push(r);
        }
        self.needs_repaint = true;
    }

    /// After a key or text changed the focused field (`changed`: its value): the caret restarts its
    /// blink visible, the page hears `input`, and the field repaints.
    fn after_edit(&mut self, node: &crate::dom::NodeRef, changed: bool) {
        self.caret_epoch = std::time::Instant::now(); self.typing_sync_out(node); // AETHERINPUTTYPINGFACTS (SR1279): every edit, move and click placement ends here: the engine caret back into the realm's selection
        self.caret_on = true;
        if changed {
            if let Some(js_engine) = &mut self.js_engine {
                js_engine.fire(node, "input", true);
                if js::take_mutated() {
                    self.relayout();
                }
            }
        }
        self.damage_node(node);
    }

    /// Inserts `text` at the focused text control's caret (replacing its selection): line breaks are
    /// stripped in a single-line field and normalized to LF in a textarea; `maxlength` is honored.
    fn insert_text(&mut self, text: &str) {
        if self.pdf.is_some() { return self.pdf_insert(text); } if self.editable_insert(text) { return; } let Some(node) = self.editing_node() else { return }; // AETHERCONTENTEDITABLEBLOB (SR1271): typed text into a focused editing host at the document caret
        let multiline = Self::is_textarea(&node);
        let mut ins = forms::edit::sanitize_insert(text, multiline);
        let mut value = forms::control_value(&node); self.typing_sync_in(&node, &value); // AETHERINPUTTYPINGFACTS (SR1279): the realm's selection (the owner) into the engine caret
        self.edit.clamp(&value);
        let max = node
            .as_element()
            .and_then(|e| e.attributes.borrow().get("maxlength").and_then(|m| m.trim().parse::<usize>().ok()));
        if let Some(max) = max {
            // maxlength counts UTF-16 code units (HTML §4.10.18.3); the selection is replaced.
            let (a, b) = self.edit.selection();
            let kept = value.encode_utf16().count() - value[a..b].encode_utf16().count();
            let room = max.saturating_sub(kept);
            let mut used = 0;
            let mut cut = 0;
            for (i, c) in ins.char_indices() {
                if used + c.len_utf16() > room {
                    break;
                }
                used += c.len_utf16();
                cut = i + c.len_utf8();
            }
            ins.truncate(cut);
        }
        if ins.is_empty() && !self.edit.has_selection() {
            return;
        }
        if self.typing_before(&node, "insertText", Some(&ins), self.edit).is_none() { return; } self.edit.insert(&mut value, &ins); // AETHERINPUTTYPINGFACTS (SR1279): beforeinput ahead of the insertion; canceled drops it
        js::set_control_value(&node, value);
        self.after_typing(&node, "insertText", Some(&ins)); // AETHERINPUTTYPINGFACTS (SR1279): the InputEvent `input`
    }

    /// Pastes `text` (the shell's `BrowserPaste`, from the platform clipboard) into the focused text
    /// control at its caret: the same insertion as typing, line breaks kept only in a textarea.
    pub fn paste(&mut self, text: &str) {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        crate::js::clipboard::set_platform_text(text);
        self.insert_text(text);
    }

    /// AETHERAPIS (SR145): text a page wrote through `navigator.clipboard.writeText` since the last call, as the
    /// shell's clipboard signal (the same one AETHERSELECT uses for a selection copy); None when nothing was written.
    pub fn clipboard_written(&self) -> Option<bandy::SMessage> {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST2 (SR1232): this engine's frame tree, selection, media and clipboard stores
        crate::js::clipboard::take_written().map(bandy::SMessage::BrowserClipboardSet)
    }

    /// The caret position (byte offset into the value) nearest to the viewport point (`x`, `y`) inside
    /// text control `node`: the grapheme boundary whose caret x is closest on the painted run (the
    /// `text_host::line::Line::hit` rule), on the visual row under `y` in a textarea (SR1209: SR1206's rows).
    fn caret_from_point(&self, node: &crate::dom::NodeRef, x: f64, y: f64) -> usize {
        let value = forms::control_value(node);
        let Some((bx, by, _, _)) = self.box_of(node) else { return value.len() };
        let Some(adv) = self.control_advancer(node) else { return value.len() };
        let (pad_l, pad_t) = self.control_insets(node);
        let lx = (x + self.scroll_x) as f32 - bx - pad_l;
        let (start, end) = if Self::is_textarea(node) {
            let row = self.textarea_point_row(&adv, y, by, pad_t); // AETHERTEXTAREAWRAPAFFINITY (SR1213): the y-to-visual-row formula lives in the tail fn the click's affinity reads too
            return self.layout_tree.as_ref().and_then(|l| render::textarea_caret_from_point(l, node, &adv, &value, lx, row)).unwrap_or(value.len()); // AETHERRTLTEXTAREAALIGN (SR1206): an rtl textarea's VISUAL row inverts the painter's per-row field mapping; AETHERTEXTAREAWRAPCLICK (SR1209): every textarea, ltr too
        } else {
            (0, value.len())
        };
        let password = forms::input_type(node) == "password" && !Self::is_textarea(node);
        if let Some(at) = self.layout_tree.as_ref().filter(|_| !Self::is_textarea(node)).and_then(|l| render::field_caret_from_point(l, node, &adv, &value, password, lx)) { return at; } let line = &value[start..end]; // AETHERRTLFIELDCARET (SR1202): a single-line field inverts the ONE field_x mapping
        let mut best = (f32::INFINITY, end);
        let bounds = font_core::grapheme::clusters(line).into_iter().map(|(a, _)| a).chain(std::iter::once(line.len()));
        for b in bounds {
            let prefix = if password { "\u{2022}".repeat(line[..b].chars().count()) } else { line[..b].to_string() };
            let d = (adv.str(&prefix) - lx).abs();
            if d < best.0 {
                best = (d, start + b);
            }
        }
        best.1
    }

    /// The Advancer the control's value is painted with (its computed font).
    fn control_advancer(&self, node: &crate::dom::NodeRef) -> Option<crate::fonts::lines::Advancer> {
        let layout = self.layout_tree.as_ref()?;
        let id = layout.node_map.iter().find(|(_, n)| *n == node).map(|(id, _)| *id)?;
        render::control_advancer(layout, id)
    }

    /// (left, top) inset of the control's content box: border plus padding.
    fn control_insets(&self, node: &crate::dom::NodeRef) -> (f32, f32) {
        let Some(layout) = self.layout_tree.as_ref() else { return (0.0, 0.0) };
        let Some(id) = layout.node_map.iter().find(|(_, n)| *n == node).map(|(id, _)| *id) else { return (0.0, 0.0) };
        layout
            .taffy
            .layout(id)
            .map(|l| (l.padding.left + l.border.left, l.padding.top + l.border.top))
            .unwrap_or((0.0, 0.0))
    }

    /// The control a `<label>` labels: the element its `for` names, else its first labelable descendant.
    fn labeled_control(label: &crate::dom::NodeRef) -> Option<crate::dom::NodeRef> {
        let labelable = |n: &crate::dom::NodeRef| {
            n.as_element().is_some_and(|e| {
                matches!(e.name.local.as_ref(), "button" | "select" | "textarea")
                    || (&*e.name.local == "input" && forms::input_type(n) != "hidden")
            })
        };
        let for_id = label.as_element().and_then(|e| e.attributes.borrow().get("for").map(str::to_string));
        match for_id {
            Some(id) => label
                .document_node()
                .descendants()
                .find(|n| n.as_element().is_some_and(|e| e.attributes.borrow().get("id") == Some(id.as_str())))
                .filter(labelable),
            None => label.descendants().find(labelable),
        }
    }

    /// Activation of a control by label, Space or Return: the click event (with its checkbox/radio
    /// pre-activation, which a listener may cancel), then the control's default action.
    fn activate(&mut self, node: &crate::dom::NodeRef, coords: (i32, i32)) {
        if let Some(js_engine) = &mut self.js_engine {
            js_engine.set_viewport(self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
            js_engine.click(node);
            let canceled = js::last_click_canceled();
            if js::take_mutated() {
                self.relayout();
            }
            if canceled {
                return;
            }
        }
        self.control_clicked(node, coords);
    }

    /// A click's default action on a non-text control (the click event already ran): a submit button
    /// submits its form with itself as the submitter; a checkbox or radio repaints (its checkedness
    /// toggled in the click's pre-activation, radio groups going exclusive).
    fn control_clicked(&mut self, node: &crate::dom::NodeRef, coords: (i32, i32)) {
        if forms::is_submit_button(node) {
            self.submit_form(node, Some(node), coords);
            return;
        }
        self.repaint_checkable(node);
    }

    /// A checkbox or radio whose checkedness changed repaints: its form (a radio's group mates may sit
    /// anywhere in it), or the viewport when it has no form.
    fn repaint_checkable(&mut self, node: &crate::dom::NodeRef) {
        if matches!(layout::control_kind(node), Some(layout::Control::Checkbox | layout::Control::Radio)) {
            match forms::form_owner(node) {
                Some(f) => self.damage_node(&f),
                None => {
                    self.damage_rects.push((0, 0, self.width, self.height));
                    self.needs_repaint = true;
                }
            }
        }
    }

    /// Return in a single-line field (HTML §4.10.21.2 implicit submission): the form's default button
    /// (its first submit button) is clicked; with none, the form submits itself — unless more than one
    /// of its fields blocks implicit submission.
    fn implicit_submission(&mut self, field: &crate::dom::NodeRef) {
        let Some(form) = forms::form_owner(field) else { return };
        let controls = forms::form_controls(&form);
        if let Some(default) = controls.iter().find(|c| forms::is_submit_button(c)).cloned() {
            if !forms::is_disabled(&default) {
                self.activate(&default, (0, 0));
            }
            return;
        }
        let blocking = controls
            .iter()
            .filter(|c| {
                c.as_element().is_some_and(|e| &*e.name.local == "input")
                    && matches!(
                        forms::input_type(c).as_str(),
                        "text" | "search" | "url" | "tel" | "email" | "password" | "date" | "month" | "week" | "time"
                            | "datetime-local" | "number"
                    )
            })
            .count();
        if blocking <= 1 {
            self.submit_form(field, None, (0, 0));
        }
    }

    /// Submits `control`'s form (HTML §4.10.21.3): with script, the ONE road `js::controls::submit_form_with`
    /// (interactive validation, the first invalid control's focus, the ONE `submit` event; AETHERFORMSSUBMITROAD
    /// SR1278), then the navigation `forms::build_form_submission` builds, staged for the shell.
    fn submit_form(&mut self, control: &crate::dom::NodeRef, submitter: Option<&crate::dom::NodeRef>, coords: (i32, i32)) {
        let Some(form) = forms::form_owner(submitter.unwrap_or(control)) else { return };
        if !self.user_submit_road(&form, submitter) {
            return;
        }
        let base = self.history.get(self.history_idx).cloned().unwrap_or_default();
        // AETHERDEBT SR93: with script running, the entry list is built through the script DOM so the
        // trusted `formdata` event fires (listeners may edit the list) and script-set files submit;
        // without script, the engine's own entry list (no listener can exist).
        let nav = match &mut self.js_engine {
            Some(js_engine) => {
                let sub = submitter.map(|s| s.id().0);
                let nav = js::forms::user_submission(&mut js_engine.vm, form.id().0, sub, coords, &base);
                if js::take_mutated() {
                    self.relayout();
                }
                nav
            }
            None => forms::build_form_submission(&base, control, submitter, coords),
        };
        if let Some(nav) = nav {
            // AETHERDEBT SR93: CSP form-action (no fallback) decides whether a user submission navigates.
            if !crate::security::form_action_allowed(Some(form.id().0), &nav.url) {
                return;
            }
            self.pending_nav = Some(nav);
        }
    }

    /// Keyboard page scrolling (no field holds the keys): Space / Shift+Space and Page Down / Page Up
    /// move a page (87.5 % of the viewport), Down / Up a 40 px line, Home / End to the top / bottom —
    /// Chromium's steps, in the engine so every shell gets them.
    fn key_scroll(&mut self, key: &str) {
        use forms::edit::Key;
        let (m, Some(k)) = forms::edit::parse_key(key) else { return };
        if m.alt || m.meta {
            return;
        }
        let page = (self.height as f64 * PAGE_FRACTION).max(1.0);
        let dy = match k {
            Key::Space if m.ctrl => return,
            Key::Space if m.shift => -page,
            Key::Space | Key::PageDown => page,
            Key::PageUp => -page,
            Key::Down => LINE_STEP,
            Key::Up => -LINE_STEP,
            Key::Home => -f64::MAX / 4.0, // AETHERINPUTKEYPATH (SR1296): the same clamp at the document top; a focused scroller's top
            Key::End => f64::MAX / 4.0,
            _ => return,
        };
        self.key_scroll_focused(dy, matches!(k, Key::Space | Key::PageDown | Key::PageUp)); // AETHERINPUTKEYPATH (SR1296): the focused scroller first
    }

    /// Builds the submission of `control`'s form with no submitter (HTML §4.10.21.3 through
    /// `forms::build_form_submission`), against the current page URL.
    pub fn build_form_submission(&self, control: &crate::dom::NodeRef) -> Option<forms::OpenDocument> {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        let base = self.history.get(self.history_idx).cloned().unwrap_or_default();
        forms::build_form_submission(&base, control, None, (0, 0))
    }

    /// The submission a click on submit button `submitter` performs (its name/value in the entry list,
    /// its `formaction`/`formmethod`/`formenctype` in force) — what the click stages, without the
    /// `submit` event.
    pub fn submission_for(&self, submitter: &crate::dom::NodeRef) -> Option<forms::OpenDocument> {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        let base = self.history.get(self.history_idx).cloned().unwrap_or_default();
        forms::build_form_submission(&base, submitter, Some(submitter), (0, 0))
    }

    pub async fn go_back(&mut self) {
        if let Some(url) = self.get_back_url() {
            let _ = self.load_url_internal(&url, false).await;
        }
    }

    /// Step the session history back one entry and return its URL (whether or not it is the same
    /// document). The shell uses [`Self::traverse`], which also fires `popstate` for a same-document
    /// entry; this is the URL-only form.
    pub fn get_back_url(&mut self) -> Option<String> {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        let url = self.session.go(-1).map(Self::traversal_url);
        self.sync_history();
        url
    }

    fn traversal_url(t: chrome::history::Traversal) -> String {
        match t {
            chrome::history::Traversal::SameDocument { url, .. } | chrome::history::Traversal::CrossDocument { url } => url,
        }
    }

    pub async fn go_forward(&mut self) {
        if let Some(url) = self.get_forward_url() {
            let _ = self.load_url_internal(&url, false).await;
        }
    }

    /// [`Self::get_back_url`]'s forward twin.
    pub fn get_forward_url(&mut self) -> Option<String> {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        let url = self.session.go(1).map(Self::traversal_url);
        self.sync_history();
        url
    }

    // =============================================================================================
    // AETHERCHROME (SR84): session history, zoom, find in page, the hovered link
    // =============================================================================================

    /// The current entry's URL ("" before the first load).
    pub fn current_url(&self) -> String {
        self.session.current().map(|e| e.url.clone()).unwrap_or_default()
    }

    /// Whether Back (`-1`) / Forward (`1`) has an entry to go to.
    pub fn can_go(&self, delta: i32) -> bool {
        self.session.can_go(delta)
    }

    /// Back / Forward / `history.go(delta)` from the chrome: a same-document entry is applied here
    /// (URL in place, `popstate` queued on the page's loop); another document's entry returns its URL
    /// for the shell to fetch and [`Self::load_page`] with `add_history = false`.
    pub fn traverse(&mut self, delta: i32) -> Option<String> {
        let _pg = js::scope(&self.js_engine); // AETHERJSPAGEPERENGINE (SR1204): this engine's page state for the whole entry
        let out = match self.session.go(delta)? {
            chrome::history::Traversal::SameDocument { url, state, from_url } => {
                if let Some(js) = &mut self.js_engine {
                    js::window::history::traverse_same_document(&mut js.vm, &url, &from_url, state);
                }
                None
            }
            chrome::history::Traversal::CrossDocument { url } => Some(url),
        };
        self.sync_history();
        out
    }

    /// A cross-document traversal the PAGE asked for (`history.back()` landing on another document).
    pub fn take_pending_traversal(&mut self) -> Option<String> {
        let _pg = js::scope(&self.js_engine); // AETHERJSPAGEPERENGINE (SR1204): this engine's page state for the whole entry
        self.drain_history_ops();
        self.pending_traversal.take()
    }

    /// Apply what the page asked of the session history since the last drain (`js/history.rs`).
    fn drain_history_ops(&mut self) {
        let ops = js::window::history::take_ops();
        if ops.is_empty() {
            return;
        }
        for op in ops {
            match op {
                js::window::history::Op::Push { url, state } => self.session.push_same_document(&url, state),
                js::window::history::Op::Replace { url, state } => self.session.replace(&url, state),
                js::window::history::Op::Go(delta) => {
                    if let Some(url) = self.traverse(delta) {
                        self.pending_traversal = Some(url);
                    }
                }
            }
        }
        self.sync_history();
    }

    /// Mirror the session history into `history` / `history_idx` and the page's `History` binding.
    fn sync_history(&mut self) {
        self.history = self.session.urls();
        self.history_idx = self.session.index();
        js::window::history::sync(self.session.len(), self.session.index(), self.session.current().and_then(|e| e.state.clone()));
    }

    /// The zoom in percent.
    pub fn zoom_pct(&self) -> u32 {
        self.zoom_pct
    }

    fn zoom(&self) -> f64 {
        self.zoom_pct as f64 / 100.0
    }

    /// One step along the zoom ladder (`1` in, `-1` out, `0` reset); returns the new percentage.
    pub fn zoom_step(&mut self, dir: i32) -> u32 {
        let pct = chrome::zoom::step(self.zoom_pct, dir);
        self.set_zoom_pct(pct);
        pct
    }

    /// Lay the page out at `pct` % zoom: the CSS viewport becomes `device / zoom` (a real reflow —
    /// media queries and wrap widths see it) and `devicePixelRatio` reports the zoom.
    pub fn set_zoom_pct(&mut self, pct: u32) {
        let _pg = js::scope(&self.js_engine); // AETHERJSPAGEPERENGINE (SR1204): this engine's page state for the whole entry
        let pct = pct.clamp(chrome::zoom::LEVELS[0], chrome::zoom::LEVELS[chrome::zoom::LEVELS.len() - 1]);
        if pct == self.zoom_pct {
            return;
        }
        self.zoom_pct = pct;
        js::window::set_device_pixel_ratio(self.zoom());
        // `scroll_y` is in CSS pixels, so the document point at the top of the viewport stays put.
        self.apply_device_size();
    }

    /// The shell's surface is `w`×`h` device pixels (a window resize).
    pub fn set_device_size(&mut self, w: u32, h: u32) {
        let _pg = js::scope(&self.js_engine); // AETHERJSPAGEPERENGINE (SR1204): this engine's page state for the whole entry
        self.device = (w.max(1), h.max(1));
        self.apply_device_size();
    }

    /// The device surface size.
    pub fn device_size(&self) -> (u32, u32) {
        self.device
    }

    fn apply_device_size(&mut self) {
        let z = self.zoom();
        let cw = ((self.device.0 as f64 / z).round() as u32).max(1);
        let ch = ((self.device.1 as f64 / z).round() as u32).max(1);
        if (cw, ch) != (self.width, self.height) {
            self.handle_event(api::events::Event::Resize(cw, ch));
        } else { self.pdf_refit(); } // PDF4-FIT-ZOOMROUND (SR401): no Resize fired (the CSS size rounded the same), so re-fit here; the arm refits otherwise
        self.needs_repaint = true;
        self.damage_rects.push((0, 0, self.width, self.height));
    }

    /// A device-pixel point on the surface, in the page's CSS pixels.
    pub fn to_css(&self, x: f64, y: f64) -> (f64, f64) {
        let z = self.zoom();
        (x / z, y / z)
    }

    /// The frame for the shell, as `(width, height, RGBA)` at the DEVICE size: the BGRA surface with
    /// its channels swapped (quartzite's set_frame contract is RGBA) and, under zoom, resampled
    /// bilinearly from the CSS-size frame.
    pub fn present_rgba(&self) -> (u32, u32, Vec<u8>) {
        if let Some(p) = &self.pdf { return p.present(self.device, self.zoom(), self.width as f64, self.scroll_x, self.scroll_y); } // PDF4 (SR324)
        let (sw, sh) = (self.width as usize, self.height as usize);
        let (dw, dh) = (self.device.0 as usize, self.device.1 as usize);
        let src = &self.surface;
        if sw == 0 || sh == 0 || src.len() < sw * sh * 4 {
            let mut px = src.to_vec();
            for p in px.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
            return (self.width, self.height, px);
        }
        // AETHERMACGPU-PRESENTRECTS (SR351): the whole device frame through the ONE per-rect conversion.
        let mut out = vec![0u8; dw * dh * 4];
        present_rect(src, (sw, sh), &mut out, (dw, dh), (0, 0, self.device.0, self.device.1));
        (self.device.0, self.device.1, out)
    }

    /// Find in page (Ctrl+F): a new `query` searches every rendered text run ([`chrome::find`]); the
    /// same query again steps to the next (`forward`) or previous hit, wrapping. The active hit becomes
    /// the selection — painted with the selection highlight — and is scrolled into view; every hit is
    /// marked (`selection::set_find_marks`, painted yellow behind its text). Returns `(matches,
    /// current)` (1-based; 0 = none). AETHERDEBT SR93: a hit may span element boundaries inside one
    /// block (`<b>un</b>a` finds "una"), over the text with its white space collapsed.
    pub fn find(&mut self, query: &str, forward: bool) -> (u32, u32) {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        if self.pdf.is_some() { return self.pdf_find(query, forward); } // PDF4 (SR324)
        let cur = if self.find.is_repeat(query) && self.find_epoch == self.layout_epoch {
            self.find.step(forward)
        } else {
            self.find_hits = self.collect_find_hits(query);
            self.find_epoch = self.layout_epoch;
            let marks = self
                .find_hits
                .iter()
                .map(|&(n0, a, n1, b)| (selection::Point { node: n0, offset: a }, selection::Point { node: n1, offset: b }))
                .collect();
            selection::set_find_marks(marks);
            self.sel_changed();
            self.find.begin(query, self.find_hits.len(), forward)
        };
        if let Some(i) = cur {
            self.show_find_hit(i);
        }
        self.find.result()
    }

    /// The find bar closed: the active hit's highlight goes.
    pub fn find_close(&mut self) {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        if self.pdf.is_some() { self.pdf_find_close(); } // PDF4 (SR324)
        if self.find.current.is_some() {
            selection::set(None);
        }
        selection::set_find_marks(Vec::new());
        self.sel_changed();
        self.find.clear();
        self.find_hits.clear();
    }

    /// Every hit of `query` in the rendered text (AETHERDEBT SR93). The findable text nodes (those a box
    /// was laid out for, outside script/style/…) are joined in tree order into one haystack per block —
    /// a text node whose nearest block-level ancestor differs from the previous one starts after a line
    /// break no query matches — with runs of white space collapsed to one space, so a match can span
    /// inline elements and source line breaks; each match maps back to DOM boundary points.
    fn collect_find_hits(&self, query: &str) -> Vec<(usize, u32, usize, u32)> {
        let mut out = Vec::new();
        let (Some(doc), Some(layout)) = (self.document.clone(), self.layout_tree.as_ref()) else { return out };
        let query: String = query.split_whitespace().collect::<Vec<_>>().join(" ");
        if query.is_empty() {
            return out;
        }
        const INLINE: &[&str] = &[
            "a", "abbr", "b", "bdi", "bdo", "big", "cite", "code", "data", "del", "dfn", "em", "font", "i", "ins", "kbd",
            "label", "mark", "q", "s", "samp", "small", "span", "strike", "strong", "sub", "sup", "time", "tt", "u", "var",
        ];
        // Only text a box was laid out for is findable (display:none subtrees have no box).
        let boxed: std::collections::HashSet<usize> = layout.node_map.values().map(|n| n.id().0).collect();
        let root = doc.select_first("body").map(|b| b.as_node().clone()).unwrap_or(doc);
        // The haystack, and per haystack byte-start: (text node, byte range of that char in its data).
        let mut hay = String::new();
        let mut map: Vec<(usize, usize, usize, usize)> = Vec::new(); // (hay byte, node, data start, data end)
        let mut nodes: Vec<(usize, String)> = Vec::new();
        let mut last_block: Option<usize> = None;
        for n in root.descendants() {
            let Some(text) = n.as_text() else { continue };
            let Some(parent) = n.parent() else { continue };
            if !boxed.contains(&parent.id().0) {
                continue;
            }
            if n.ancestors().any(|a| {
                matches!(a.local_name().as_deref(), Some("script" | "style" | "noscript" | "template" | "title" | "head" | "select"))
            }) {
                continue;
            }
            let block = n
                .ancestors()
                .find(|a| a.is_element() && !a.local_name().as_deref().is_some_and(|t| INLINE.contains(&t)))
                .map(|a| a.id().0);
            if last_block.is_some() && block != last_block {
                hay.push('\n');
            }
            last_block = block;
            let data = text.borrow().clone();
            let id = n.id().0;
            for (i, c) in data.char_indices() {
                let ws = matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0C');
                if ws {
                    if hay.is_empty() || hay.ends_with(' ') || hay.ends_with('\n') {
                        continue;
                    }
                    map.push((hay.len(), id, i, i + c.len_utf8()));
                    hay.push(' ');
                } else {
                    map.push((hay.len(), id, i, i + c.len_utf8()));
                    hay.push(c);
                }
            }
            nodes.push((id, data));
        }
        let data_of = |id: usize| nodes.iter().find(|(n, _)| *n == id).map(|(_, d)| d.as_str()).unwrap_or("");
        for (a, b) in chrome::find::find_all(&hay, &query) {
            let Ok(ia) = map.binary_search_by_key(&a, |m| m.0) else { continue };
            // The last mapped char before `b`.
            let ib = match map.binary_search_by_key(&b, |m| m.0) {
                Ok(k) | Err(k) => k.checked_sub(1),
            };
            let Some(ib) = ib else { continue };
            let (_, n0, s0, _) = map[ia];
            let (_, n1, _, e1) = map[ib];
            out.push((n0, selection::byte_to_utf16(data_of(n0), s0), n1, selection::byte_to_utf16(data_of(n1), e1)));
        }
        out
    }

    fn show_find_hit(&mut self, i: usize) {
        let Some(&(node, a, end_node, b)) = self.find_hits.get(i) else { return };
        selection::set(Some(selection::Selection {
            anchor: selection::Point { node, offset: a },
            focus: selection::Point { node: end_node, offset: b },
        }));
        self.sel_drag = None;
        self.sel_changed();
        let Some(doc) = self.document.clone() else { return };
        let Some(parent) = doc.node_at(html_core::NodeId(node)).parent() else { return };
        if let Some((_, y, _, h)) = self.box_of_flow(&parent) {
            let (top, bottom, vh) = (y as f64, (y + h) as f64, self.height as f64);
            if (top < self.scroll_y || bottom > self.scroll_y + vh) && !self.box_in_view(&parent) { // AETHERENGINEBOXOFPAINTED (SR1191): scroll only when the painted rect is not in view; the target is the flow rect
                let target = (top - vh / 3.0).max(0.0);
                self.scroll_without_wheel(0.0, target - self.scroll_y);
            }
        }
    }

    /// The URL of the link under the pointer (the nearest `<a href>` / `<area href>` on the hover
    /// path), resolved against the document — the chrome's status line.
    pub fn hovered_link(&self) -> Option<String> {
        if self.pdf.is_some() { return self.pdf_hovered_link(); } let base = self.current_url();
        self.hover_path.iter().find_map(|n| {
            let e = n.as_element()?;
            if !matches!(e.name.local.as_ref(), "a" | "area") {
                return None;
            }
            let href = e.attributes.borrow().get("href")?.to_string();
            Some(html_core::url::Url::parse(&base).and_then(|b| b.join(&href)).map(|u| u.to_string()).unwrap_or(href))
        })
    }

    #[deprecated(since = "0.1.0", note = "use aether::net::fetch_document and engine.load_html instead to prevent borrow panics")]
    pub async fn load_url(&mut self, url: &str) -> anyhow::Result<()> {
        self.load_url_internal(url, true).await
    }

    async fn load_url_internal(&mut self, url: &str, add_history: bool) -> anyhow::Result<()> {
        let html = match net::fetch_document(url).await {
            Ok(content) => content,
            Err(e) => {
                self.load_error_page(url, &e.to_string());
                return Ok(());
            }
        };
        self.load_html(url, &html, add_history);
        Ok(())
    }

    pub fn load_error_page(&mut self, url: &str, error: &str) {
        let html = format!(
            "<html><head><title>Error</title></head><body style=\"background-color: #f8d7da; color: #721c24; padding: 20px; font-family: sans-serif;\"><h1>Navigation Error</h1><p>Failed to load {}: {}</p></body></html>",
            url, error
        );
        self.load_html(url, &html, true);
    }

    pub fn load_html(&mut self, url: &str, html: &str, add_history: bool) {
        self.load_html_styled(url, html, &[], add_history)
    }

    /// The staged navigation from the last link click / form submit, if
    /// any. The shell consumes it and drives the async load.
    pub fn take_pending_nav(&mut self) -> Option<forms::OpenDocument> {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        self.drain_history_ops();
        self.pending_nav.take()
    }

    /// The staged play request from the last media-element click, if any:
    /// (url, title, mime). Removes that `PlayMedia` from the media outbox, so
    /// a shell uses either this or [`Self::take_media_requests`], not both.
    pub fn take_pending_media(&mut self) -> Option<(String, String, String)> {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST2 (SR1232): this engine's frame tree, selection, media and clipboard stores
        media::take_play_request()
    }

    /// Media the current page references: each `<video>`/`<audio>` element's
    /// selected source (see `media::source_for`). Returns (absolute src, mime).
    pub fn media_sources(&self) -> Vec<(String, String)> {
        let Some(doc) = &self.document else { return Vec::new() };
        let base = self.history.get(self.history_idx).cloned().unwrap_or_default();
        let Ok(found) = doc.select("video, audio") else { return Vec::new() };
        found.filter_map(|el| media::source_for(el.as_node(), &base)).collect()
    }

    /// Like `load_html`, with pre-fetched external stylesheets (see
    /// `net::fetch_page`) applied after the document's own `<style>` blocks.
    pub fn load_html_styled(&mut self, url: &str, html: &str, external_css: &[String], add_history: bool) {
        let _pg = js::scope(&self.js_engine); // AETHERJSREALMSTORESREST (SR1214): this engine's page and realm stores for the whole entry
        images::leave_page(); // CODECSIZE (SR10642): the old page's pictures are not this one's
        self.load_impl(url, html, external_css, None, add_history);
    }

    /// CODECSIZE (SR10642): whether pictures of the page are still to come.
    pub fn images_loading(&self) -> bool {
        images::loading()
    }

    /// CODECSIZE (SR10642): the person pressed Stop: the pictures still to come do not, and show as ones that failed.
    pub fn stop_images(&self) {
        images::stop();
    }

    /// Loads a fully fetched Page: installs its images and runs its scripts
    /// (inline AND fetched external, in document order) — the charter path
    /// for scripted sites: the page's own JS drives its state; no per-site
    /// code anywhere.
    pub fn load_page(&mut self, page: net::Page, add_history: bool) {
        let _pg = js::scope(&self.js_engine); // AETHERJSPAGEPERENGINE (SR1204): this engine's page state for the whole entry
        if let Some(bytes) = page.pdf { return self.load_pdf(&page.base_url, bytes, add_history); } // PDF4 (SR324)
        images::set_page(&page.base_url, page.images);
        page.late.ask(); // CODECSIZE (SR10642): the pictures still to come, asked for before a script looks at them
        css::parser_links_from_shell(page.sheet_urls); // AETHERPARSERLINKLIVE (SR1241): the shell's parser-link identity, taken by this load's seed
        self.load_impl(
            &page.base_url,
            &page.html,
            &page.sheets,
            Some((&page.scripts, &page.script_urls)),
            add_history,
        );
    }

    fn load_impl(
        &mut self,
        url: &str,
        html: &str,
        external_css: &[String],
        scripts_override: Option<(&[String], &[String])>,
        add_history: bool,
    ) {
        let _vacant = self.js_engine.is_none().then(js::vacate); // AETHERJSREALMSTORESREST2 (SR1232): a first load's resets below run on an empty realm, not the resident engine's (a drop guard: every exit)
        self.pdf = None; crate::fonts::webfont::css_net_known(html, external_css); // PDF4 (SR324): every document load drops the PDF (load_pdf sets it after this runs)
        // AETHERCHROME (SR84): the session history is the truth; `history`/`history_idx` mirror it. A
        // new navigation drops the forward entries and appends one of a new document; a traversal or
        // reload (`add_history = false`) re-commits the current entry with the document it now holds.
        if add_history {
            self.session.push_document(url);
        } else {
            self.session.commit_traversal_load(url);
        }
        // Whatever the old document asked of the session and never got applied is moot now.
        let _ = js::window::history::take_ops();
        self.pending_traversal = None;
        self.sync_history();
        self.find.clear();
        self.find_hits.clear();
        
        // The previous document's media stop; this one's register below.
        media::reset("Aether Browser"); if self.js_engine.is_some() { css::anim::reset(); } // AETHERLIVELOOPAUDIT (SR1216): the old document's animations end BEFORE the new one's scripts and first cascade, so its stylesheet animations, load-time el.animate() and before-change styles survive; AETHERANIMPERDOCUMENT (SR1237): only this engine's own stores (with no js engine yet the resident stores are another engine's; the new js::Engine starts from a fresh Realm)
        // Nothing of the new document is hovered until the pointer moves over it (SR67).
        self.hover_path.clear();
        crate::dom::El::clear_hover_chain();
        // A new document has no selection; its nested documents paint afresh (the browsing-context tree
        // itself is reset with the page state, `event_loop::reset`).
        selection::reset();
        self.frames_painted = None;
        frames::clear_surfaces();
        self.sel_drag = None;
        self.button_down = false;

        // AETHERJS (SR63): the document is parsed with its scripts executing in HTML §4.12.1 order
        // (parser-blocking, defer, async, module; document.write during parse), then "the end"
        // (DOMContentLoaded, load) and the bounded boot drain — all before first layout.
        let mut pre = js::loader::Prefetched::default();
        if let Some((scripts, urls)) = scripts_override {
            for (text, url) in scripts.iter().zip(urls.iter()) {
                if !url.is_empty() {
                    pre.scripts.insert(url.clone(), text.clone());
                }
            }
        }
        let media_carry = media::take_queued(); // AETHERJSREALMSTORESREST2 (SR1232): the old page's queued media messages (its MediaStops) leave its realm before it is parked
        let (document, mut js_engine) =
            js::loader::load(url, html, pre, (self.width as f32, self.height as f32), external_css.to_vec());
        media::requeue(media_carry); // AETHERJSREALMSTORESREST2 (SR1232): ... and lead the new realm's outbox, where the per-thread outbox had them
        let leftover = css::seed_parser_links(external_css); let external_css = &leftover[..]; // AETHERPARSERLINKLIVE (SR1241): parser links join the per-link road (LINKED); only sheets with no element stay positional
        // AETHERSELECT: `getSelection()` answers with the live Selection (window.rs installs a stub).
        js::dom::selection::bind_get_selection(&mut js_engine.vm);
        self.title = "Aether Browser".to_string();
        if let Ok(mut titles) = document.select("title") {
            if let Some(title_node) = titles.next() {
                self.title = title_node.as_node().text_contents();
            }
        }

        media::set_title(&self.title);
        self.session.set_title(&self.title);

        // UNAOS_JSEVAL=<expr>: evaluate one expression against the booted page and print its value.
        if let Ok(expr) = std::env::var("UNAOS_JSEVAL") {
            match js_engine.eval_string(&expr) {
                Ok(v) => eprintln!("[jseval] {}", v),
                Err(e) => eprintln!("[jseval] ERR: {}", e),
            }
        }
        if let Some(nav) = js::take_script_navigation() {
            self.pending_nav = Some(forms::OpenDocument::get(nav));
        }
        if let Some(nav) = js::take_form_submission() {
            self.pending_nav = Some(nav); // AETHERFORMS (SR79): a script-started submission (POST or GET) navigates
        }
        js::take_mutated();

        // AETHERDEBT SR93: the document's policies (headers + <meta>) are current before the style
        // collection and the media scan consult them, script or not.
        crate::security::sync();
        let mut sheets: Vec<String> = js::cssom::style_element_sheets(&document); js::cssom::take_style_dirty_quiet(); // AETHERSTYLEELEMENTSCRIPTINSERTED (SR1240): the one style-element collector (CSP style-src-elem gate inside)
        sheets.extend(external_css.iter().cloned());

        // Register the page's <video>/<audio> elements: each video's poster request
        // (MediaPoster) queues now, so its first frame is on the way as layout lands.
        media::scan(&document, url);

        self.font = font_core::Allowance::new((self.font_first)());
        let framed = self.begin_fonts();
        let mut layout_tree = layout::build_tree(&document, self.width as f32, self.height as f32);
        // AETHERPAINTPERF (SR130): a new document's first cascade is whole and records itself for the restyles after it.
        css::forget_restyle(); layout::forget_scroll(self.document.as_ref()); // AETHERSCROLLBLITNESTEDSCROLLERPIXELS (SR1163): before the first cascade's restore_scroll, so no offset of the last document lands on this one
        css::apply_stylesheets_scoped(&mut layout_tree, &sheets, &[]);
        self.end_fonts(framed);
        self.stylesheets = sheets;
        
        self.document = Some(document);
        self.layout_tree = Some(layout_tree);
        self.scroll_events.clear(); self.scroll_ending.clear(); // AETHERSCROLLEVENTWHEEL (SR1192): a new document owes no scroll event
        self.layout_epoch += 1;
        self.js_engine = Some(js_engine);
        self.scroll_x = 0.0;
        self.scroll_y = 0.0;
        layout::forget_scroll(self.document.as_ref()); // AETHERSTYLE3 (SR103): a new document's boxes start unscrolled
        self.lazy_images_pass(); // AETHERMEDIA (SR107): lazy images already near the first viewport
        self.needs_repaint = true;
        self.damage_rects.push((0, 0, self.width, self.height));
        // Focus never survives a navigation; the new document's first `autofocus` control that can
        // take focus gets it (HTML §6.6.8 "flush autofocus candidates").
        self.focused_node = None;
        let autofocus = self.document.as_ref().and_then(|d| {
            d.descendants().find(|n| {
                n.as_element().is_some_and(|e| {
                    matches!(e.name.local.as_ref(), "input" | "textarea" | "select" | "button")
                        && e.attributes.borrow().get("autofocus").is_some()
                }) && !forms::is_disabled(n)
                    && forms::input_type(n) != "hidden"
            })
        });
        { let _pg = js::scope(&self.js_engine); if js::page(|p| p.focused).is_none() { self.set_focus(autofocus); } } // AETHERTEXTCHANGEFOCUSSYNC (SR1261): HTML §6.6.8 — no autofocus once a script moved focus
        // Scripts that ran during the load may already have pushed or replaced entries (a router's
        // boot `replaceState`).
        self.drain_history_ops();
    }

    /// Test hook: force the caret's blink phase.
    #[cfg(test)]
    pub(crate) fn caret_on_for_test(&mut self, on: bool) {
        self.caret_on = on;
    }

    /// The paint-side view of the focused text control: caret, selection anchor and blink phase.
    fn focus_paint(&self) -> Option<render::FocusPaint> {
        let node = self.editing_node()?;
        let mut e = self.typing_paint_view(&node); // AETHERINPUTTYPINGFACTS (SR1279): a script selection move (select(), setSelectionRange) paints on the next frame
        e.clamp(&forms::control_value(&node));
        Some(render::FocusPaint { node, caret: e.caret, upstream: e.upstream, anchor: e.anchor, caret_visible: self.caret_on })
    }

    pub fn render_frame(&mut self) -> Vec<(u32, u32, u32, u32)> {
        let _pg = js::scope(&self.js_engine); // AETHERJSPAGEPERENGINE (SR1204): this engine's page state for the whole entry
        // AETHERPAINTPERF2 (SR132): after a relayout, the boxes that moved or changed since the last frame (the
        // viewport while a selection, a find highlight or a focused element paints from state the diff does not read).
        if let Some(before) = self.paint_diff.take() {
            let quiet = selection::get().is_none() && self.find_hits.is_empty() && self.focused_node.is_none();
            let diff = match &self.layout_tree {
                Some(layout) if quiet => render::relayout_damage(layout, &mut self.surface, self.width, self.height, self.scroll_x, self.scroll_y, &before),
                _ => None,
            };
            match diff {
                Some(rects) => {
                    // The diff's index walk built this layout's paint index and text boxes.
                    self.painted_epoch = self.layout_epoch;
                    self.index_epoch = self.layout_epoch;
                    if rects.is_empty() {
                        self.last_snap = Some((self.layout_epoch, render::take_snapshot()));
                    }
                    self.damage_rects.extend(rects);
                }
                None => self.damage_rects.push((0, 0, self.width, self.height)),
            }
        }
        let framed = self.begin_fonts();
        let damages = std::mem::take(&mut self.damage_rects);
        // AETHERFRAMES: nested documents paint first (their paint reuses the renderer's per-frame
        // records, which the top document's paint below then owns).
        if !damages.is_empty() && self.layout_tree.is_some() {
            self.paint_frames();
        }
        render::set_focus(self.focus_paint());
        
        if let Some(layout) = &self.layout_tree {
            render::render_frame(layout, &mut self.surface, self.width, self.height, self.scroll_x, self.scroll_y, &damages);
            if !damages.is_empty() {
                self.painted_epoch = self.layout_epoch;
                self.index_epoch = self.layout_epoch; // AETHERPAINTPERF (SR130): the walk rebuilt the paint index
                // AETHERPAINTPERF2 (SR132): the boxes this frame placed on screen (none recorded with the scopes off).
                self.last_snap = crate::perf::scoped().then(|| (self.layout_epoch, render::take_snapshot()));
            }
        } else {
            for chunk in self.surface.chunks_exact_mut(4) {
                chunk[0] = 255;
                chunk[1] = 255;
                chunk[2] = 255;
                chunk[3] = 255;
            }
        }
        
        self.end_fonts(framed);
        crate::perf::end_frame(); // AETHERPAINTPERF (SR130): this frame's counts (the wire line under AETHER_PERF=1)
        if damages.is_empty() {
            vec![(0, 0, self.width, self.height)]
        } else {
            damages
        }
    }
}

// =================================================================================================
// AETHERHOVER (SR67): the paint-order hit test behind `AetherEngine::hit_test_at`.
// =================================================================================================

/// Document-space rect (x0, y0, x1, y1).
type HitRect = (f32, f32, f32, f32);

struct HitCtx<'a> {
    layout: &'a layout::LayoutTree,
    /// The pointer in document coordinates.
    px: f32,
    py: f32,
    /// The scroll offset render paints at (truncated; a fixed box's viewport origin is offset by it).
    sx: f32,
    sy: f32,
    /// AETHERHITSTICKYORIGIN (SR1141): the viewport size render paints at (the painter's `placed_origin` reads it).
    vp: (u32, u32),
    /// AETHERFIT (SR189): the top layer's boxes (hit before the document; the document walk skips them).
    top: Vec<taffy::prelude::NodeId>,
}

impl HitCtx<'_> {
    fn inside(&self, r: HitRect, clip: HitRect) -> bool {
        let (x, y) = (self.px, self.py);
        x >= r.0.max(clip.0) && x < r.2.min(clip.2) && y >= r.1.max(clip.1) && y < r.3.min(clip.3)
    }
}

/// One flow item of a stacking context, in paint order.
enum HitEntry {
    /// A box's border box (and the clip its ancestors impose).
    Box(taffy::prelude::NodeId, HitRect, HitRect),
    /// An inline formatting context: its glyph runs and inline-box fragments, from its content origin.
    Ifc(taffy::prelude::NodeId, (f32, f32), HitRect),
}

/// A layer of a stacking context: hit as its own context (its subtree whole).
struct HitLayer {
    z: i32,
    node: taffy::prelude::NodeId,
    parent_origin: (f32, f32),
    clip: HitRect,
}

fn hit_skipped(layout: &layout::LayoutTree, id: taffy::prelude::NodeId) -> bool {
    false // AETHERHITRECTTRANSFORM (SR1266): visibility and pointer-events are the shared predicate's (`hit_ok`); `paint.hidden` (also opacity: 0) skips nothing
        || layout.taffy.style(id).map(|s| s.display == taffy::style::Display::None).unwrap_or(false)
}

/// Painted as a layer of its stacking context (render's `is_layered`).
fn hit_layered(layout: &layout::LayoutTree, id: taffy::prelude::NodeId) -> bool {
    layout.paint_map.get(&id).and_then(|p| p.position_kind).is_some_and(|k| k != 0)
        || render::is_stacking_context(layout, id)
}

/// `id`'s border-box origin given its parent's, in document space: AETHERHITSTICKYORIGIN (SR1141) the painter's ONE
/// origin fn (`render::placed_origin`: `location` from the parent, a `position: fixed` box's viewport origin, a stuck
/// `position: sticky` box's hold), so a box is hit where it is painted.
fn hit_origin(cx: &HitCtx, id: taffy::prelude::NodeId, parent: (f32, f32)) -> (f32, f32) {
    let Ok(l) = cx.layout.taffy.layout(id) else { return parent };
    render::placed_origin(cx.layout, id, parent.0, parent.1, l, cx.vp.0, cx.vp.1, cx.sx as i32, cx.sy as i32)
}

/// The children of `node` (border box at `o`) with the parent origin each is placed from — render's
/// `collect_layers` walk: an IFC root's atomic inlines and floats from their fragments, its
/// absolute/fixed children from taffy; any other box's taffy children.
fn hit_kids(layout: &layout::LayoutTree, node: taffy::prelude::NodeId, o: (f32, f32)) -> Vec<(taffy::prelude::NodeId, (f32, f32))> {
    let mut kids = Vec::new();
    let Ok(lb) = layout.taffy.layout(node) else { return kids };
    // AETHERSTYLE3 (SR103): a scroll container's content moves by its offset (render's rule).
    let (shx, shy) = layout_core::scroll::content_shift(layout, node);
    let o = (o.0 + shx, o.1 + shy);
    if let Some(il) = layout.inline.get(&node) {
        let (cx, cy) = (o.0 + lb.border.left + lb.padding.left, o.1 + lb.border.top + lb.padding.top);
        for f in &il.frags {
            if let layout::inline::Frag::Atomic { node: a, x, y } = f {
                let loc = layout.taffy.layout(*a).map(|l| l.location).unwrap_or(taffy::Point { x: 0.0, y: 0.0 });
                kids.push((*a, (cx + x - loc.x, cy + y - loc.y)));
            }
        }
        for c in layout.taffy.children(node).unwrap_or_default() {
            if matches!(layout.paint_map.get(&c).and_then(|p| p.position_kind), Some(2 | 3)) {
                kids.push((c, o));
            }
        }
    } else {
        for c in layout.taffy.children(node).unwrap_or_default() {
            let (mx, my) = layout_core::col_shift(layout, c);
            kids.push((c, (o.0 + mx, o.1 + my)));
        }
    }
    kids
}

fn hit_box_entries(cx: &HitCtx, id: taffy::prelude::NodeId, o: (f32, f32), clip: HitRect, out: &mut Vec<HitEntry>) -> HitRect {
    let layout = cx.layout;
    let Ok(l) = layout.taffy.layout(id) else { return clip };
    let r = (o.0, o.1, o.0 + l.size.width, o.1 + l.size.height);
    out.push(HitEntry::Box(id, r, clip));
    let inner = if layout.paint_map.get(&id).and_then(|p| p.clip).unwrap_or(false) {
        (clip.0.max(r.0), clip.1.max(r.1), clip.2.min(r.2), clip.3.min(r.3))
    } else {
        clip
    };
    if layout.inline.contains_key(&id) {
        let (shx, shy) = layout_core::scroll::content_shift(layout, id);
        let content = (o.0 + shx + l.border.left + l.padding.left, o.1 + shy + l.border.top + l.padding.top);
        out.push(HitEntry::Ifc(id, content, inner));
    }
    inner
}

/// The normal-flow entries under `node` (paint order) and the layers it hoists.
fn hit_collect(cx: &HitCtx, node: taffy::prelude::NodeId, o: (f32, f32), clip: HitRect, out: &mut Vec<HitEntry>, layers: &mut Vec<HitLayer>) {
    for (c, po) in hit_kids(cx.layout, node, o) {
        // AETHERFIT (SR189): a top-layer box is hit in the top layer, not where its parent would place it.
        if hit_skipped(cx.layout, c) || cx.top.contains(&c) {
            continue;
        }
        if hit_layered(cx.layout, c) {
            let z = cx.layout.paint_map.get(&c).and_then(|p| p.z_index).flatten().unwrap_or(0);
            layers.push(HitLayer { z, node: c, parent_origin: po, clip });
            continue;
        }
        let co = hit_origin(cx, c, po);
        let inner = hit_box_entries(cx, c, co, clip, out);
        hit_collect(cx, c, co, inner, out, layers);
    }
}

/// Hits one inline formatting context: a glyph run (its text node; `true`), else the deepest inline
/// box fragment under the point.
fn hit_ifc(cx: &HitCtx, root: taffy::prelude::NodeId, content: (f32, f32), clip: HitRect) -> Option<(taffy::prelude::NodeId, bool)> {
    let layout = cx.layout;
    let il = layout.inline.get(&root)?;
    for f in il.frags.iter().rev() {
        if let layout::inline::Frag::Text { node, x, baseline, width, .. } = f {
            let Some(&(top, h, _)) = il.lines.iter().find(|(t, h, _)| *baseline >= *t && *baseline <= *t + *h) else { continue };
            let r = (content.0 + x, content.1 + top, content.0 + x + width, content.1 + top + h);
            if cx.inside(r, clip) {
                return Some((*node, true));
            }
        }
    }
    let depth = |mut n: taffy::prelude::NodeId| {
        let mut d = 0;
        while let Some(p) = layout.taffy.parent(n) {
            d += 1;
            n = p;
        }
        d
    };
    let mut best: Option<(usize, taffy::prelude::NodeId)> = None;
    for f in &il.frags {
        if let layout::inline::Frag::Box { node, x, y, w, h, .. } = f {
            let r = (content.0 + x, content.1 + y, content.0 + x + w, content.1 + y + h);
            if cx.inside(r, clip) && !hit_skipped(layout, *node) && hit_ok(layout, *node) {
                let d = depth(*node);
                if best.is_none_or(|(bd, _)| d >= bd) {
                    best = Some((d, *node));
                }
            }
        }
    }
    best.map(|(_, n)| (n, false))
}

/// Hits the stacking context (or layer) rooted at `node`, placed from `parent` under `clip`:
/// z >= 0 layers topmost first, then the flow from the last painted, then z < 0 layers, then the
/// root's own box.
fn hit_context(cx: &HitCtx, node: taffy::prelude::NodeId, parent: (f32, f32), clip: HitRect) -> Option<(taffy::prelude::NodeId, bool)> {
    if hit_skipped(cx.layout, node) {
        return None;
    }
    let o = hit_origin(cx, node, parent);
    let mapped = hit_mapped(cx, node, o); let cx = mapped.as_ref().unwrap_or(cx); // AETHERHITRECTTRANSFORM (SR1266): a transformed context hits the inverse-mapped point
    let mut entries = Vec::new();
    let mut layers = Vec::new();
    let inner = hit_box_entries(cx, node, o, clip, &mut entries);
    hit_collect(cx, node, o, inner, &mut entries, &mut layers);
    layers.sort_by_key(|l| l.z); // stable: equal z keeps tree order
    let hit_entry = |e: &HitEntry| match *e {
        HitEntry::Box(id, r, c) => (cx.inside(r, c) && hit_ok(cx.layout, id)).then_some((id, false)),
        HitEntry::Ifc(id, content, c) => hit_ifc(cx, id, content, c).filter(|h| hit_ok(cx.layout, h.0)),
    };
    for l in layers.iter().rev().filter(|l| l.z >= 0) {
        if let Some(h) = hit_context(cx, l.node, l.parent_origin, l.clip) {
            return Some(h);
        }
    }
    for e in entries.iter().skip(1).rev() {
        if let Some(h) = hit_entry(e) {
            return Some(h);
        }
    }
    for l in layers.iter().rev().filter(|l| l.z < 0) {
        if let Some(h) = hit_context(cx, l.node, l.parent_origin, l.clip) {
            return Some(h);
        }
    }
    entries.first().and_then(hit_entry)
}

// =================================================================================================
// AETHERWPT5 (SR144): WebDriver automation for WPT's testdriver.js, through the shell's input path
// =================================================================================================

/// The modifiers a WebDriver key sequence holds (Element Send Keys toggles them for the rest of the sequence;
/// a Perform Actions key source holds one from its `keyDown` to its `keyUp`).
#[derive(Default, Clone, Copy)]
struct HeldMods {
    ctrl: bool,
    shift: bool,
    alt: bool,
    meta: bool,
}

impl HeldMods {
    /// The shell's key string for `key` under these modifiers (`Ctrl+Shift+a`; a shifted letter is its
    /// uppercase, WebDriver §17.2's shifted key value), and the text a printable key inserts (none when Ctrl,
    /// Alt or Meta is held — the shell sends `Text` only for an unmodified printable key).
    fn shell_key(&self, key: &str) -> (String, Option<String>) {
        let mut k = key.to_string();
        let mut it = key.chars();
        let single = match (it.next(), it.next()) {
            (Some(c), None) => Some(c),
            _ => None,
        };
        if let Some(c) = single {
            if self.shift && c.is_ascii_lowercase() {
                k = c.to_ascii_uppercase().to_string();
            }
        }
        let mut out = String::new();
        if self.ctrl {
            out.push_str("Ctrl+");
        }
        if self.alt {
            out.push_str("Alt+");
        }
        if self.shift && single.map_or(true, |c| !c.is_ascii_alphabetic()) {
            out.push_str("Shift+");
        }
        if self.meta {
            out.push_str("Meta+");
        }
        let text = single.filter(|c| !c.is_control() && !self.ctrl && !self.alt && !self.meta).map(|_| k.clone());
        out.push_str(&k);
        (out, text)
    }

    /// Toggles the modifier a named key stands for; true when `key` is one.
    fn toggle(&mut self, key: &str, down: bool) -> bool {
        match key {
            "Shift" => self.shift = down,
            "Control" => self.ctrl = down,
            "Alt" => self.alt = down,
            "Meta" => self.meta = down,
            _ => return false,
        }
        true
    }
}

impl AetherEngine {
    /// Runs every WebDriver command `testdriver-vendor.js` queued (`js::testdriver`) and settles its promise.
    /// Called by a host between event-loop slices (the WPT runner); the shell never queues one. Returns how
    /// many ran. Each command goes through the input path the shell drives:
    ///
    /// - Element Click (WebDriver §12.4.1): the pointer moves to the in-view centre the vendor computed, then
    ///   the primary button goes down and up there — `pointerdown` / `mousedown`, `pointerup` / `mouseup`, the
    ///   `click` with its activation behaviour, exactly `MouseDown` + `MouseUp` from the shell;
    /// - Element Send Keys (§12.5.1): the element takes focus (the vendor ran its focusing steps; the engine's
    ///   caret goes to the end of a text control's value), then per code point `keydown`, the default action
    ///   (editing, activation), the `Text` insertion of an unmodified printable key, and `keyup`; a modifier
    ///   code point (`\u{E008}` Shift, …) is held for the rest of the sequence and released at its end;
    /// - Perform Actions (§15.5): the sources' actions tick by tick — pointer `pointerMove` (viewport, pointer
    ///   or element origin: the element's centre from its layout box) / `pointerDown` / `pointerUp`, key
    ///   `keyDown` / `keyUp`, wheel `scroll` (the pointer moves to the origin point, a `wheel` fires there, the
    ///   viewport or the scroll container under it scrolls unless canceled), `pause` (the ticks are virtual);
    /// - Set Permission (Permissions §3.2): the state recorded for the Permissions API;
    /// - Get All Cookies / Get Named Cookie / Delete All Cookies (§16): the engine's jar.
    pub fn pump_automation(&mut self) -> usize {
        let _pg = js::scope(&self.js_engine); // AETHERJSPAGEPERENGINE (SR1204): this engine's page state for the whole entry
        let cmds = js::testdriver::take();
        let n = cmds.len();
        for cmd in cmds {
            let result = self.run_automation(&cmd.kind, &cmd.json);
            let (err, res) = match result {
                Ok(v) => ("null".to_string(), v.unwrap_or_else(|| "null".into())),
                Err(e) => (serde_json::to_string(&e).unwrap_or_else(|_| "\"error\"".into()), "null".to_string()),
            };
            if let Some(js_engine) = &mut self.js_engine {
                let _ = js_engine.eval_string(&format!("typeof __td_settle === 'function' && __td_settle({}, {err}, {res})", cmd.ticket));
                if js::take_mutated() {
                    self.relayout();
                }
            }
        }
        n
    }

    fn run_automation(&mut self, kind: &str, json: &serde_json::Value) -> Result<Option<String>, String> {
        let f = |k: &str| json.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
        match kind {
            "click" => {
                let (x, y) = (f("x"), f("y"));
                self.handle_event(api::events::Event::MouseMove(x, y));
                self.handle_event(api::events::Event::MouseDown(x, y));
                self.handle_event(api::events::Event::MouseUp(x, y));
                Ok(None)
            }
            "keys" => {
                let keys = json.get("keys").and_then(|v| v.as_str()).unwrap_or("").to_string();
                if let Some(id) = json.get("target").and_then(|v| v.as_u64()) {
                    let node = js::dom::node_ref(id as usize);
                    self.set_focus(Some(node.clone()));
                    if forms::is_text_editable(&node) {
                        self.edit = forms::edit::EditState::at(forms::control_value(&node).len());
                    }
                }
                let mut mods = HeldMods::default();
                for ch in keys.chars() {
                    let name = js::testdriver::key_name(ch).map(str::to_string).unwrap_or_else(|| ch.to_string());
                    if mods.toggle(&name, true) {
                        self.automation_key(true, &name, &mods);
                        continue;
                    }
                    self.automation_key(true, &name, &mods);
                    self.automation_key(false, &name, &mods);
                }
                for m in ["Shift", "Control", "Alt", "Meta"] {
                    let held = matches!((m, mods), ("Shift", HeldMods { shift: true, .. }) | ("Control", HeldMods { ctrl: true, .. }) | ("Alt", HeldMods { alt: true, .. }) | ("Meta", HeldMods { meta: true, .. }));
                    if held {
                        mods.toggle(m, false);
                        self.automation_key(false, m, &mods);
                    }
                }
                Ok(None)
            }
            "actions" => {
                let sources = json.get("sources").and_then(|v| v.as_array()).cloned().unwrap_or_default();
                let ticks = sources.iter().map(|s| s.get("actions").and_then(|a| a.as_array()).map(|a| a.len()).unwrap_or(0)).max().unwrap_or(0);
                let mut mods = HeldMods::default();
                for t in 0..ticks {
                    for src in &sources {
                        let Some(a) = src.get("actions").and_then(|a| a.as_array()).and_then(|a| a.get(t)) else { continue };
                        let ty = a.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        let g = |k: &str| a.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
                        match ty {
                            "pause" => {}
                            "keyDown" | "keyUp" => {
                                let value = a.get("value").and_then(|v| v.as_str()).unwrap_or("");
                                let Some(ch) = value.chars().next() else { continue };
                                let name = js::testdriver::key_name(ch).map(str::to_string).unwrap_or_else(|| ch.to_string());
                                let down = ty == "keyDown";
                                mods.toggle(&name, down);
                                self.automation_key(down, &name, &mods);
                            }
                            "pointerMove" | "scroll" => {
                                let (ox, oy) = self.automation_origin(a.get("origin"))?;
                                let (x, y) = (ox + g("x"), oy + g("y"));
                                self.pointer_moved(x, y);
                                if ty == "scroll" {
                                    let (dx, dy) = (g("deltaX"), g("deltaY"));
                                    let ok = match (self.hit_test(x, y), &mut self.js_engine) {
                                        (Some(node), Some(js_engine)) => {
                                            js_engine.set_viewport(self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
                                            let ok = js::events::user_wheel(&mut js_engine.vm, node.id().0, (x, y), (dx, dy));
                                            if js::take_mutated() {
                                                self.relayout();
                                            }
                                            ok
                                        }
                                        _ => true,
                                    };
                                    if ok {
                                        self.scroll_without_wheel(dx, dy);
                                    }
                                }
                            }
                            "pointerDown" | "pointerUp" => {
                                let (x, y) = self.pointer.unwrap_or((0.0, 0.0));
                                if ty == "pointerDown" {
                                    self.handle_event(api::events::Event::MouseDown(x, y));
                                } else {
                                    self.handle_event(api::events::Event::MouseUp(x, y));
                                }
                            }
                            _ => return Err(format!("unknown action type {ty}")),
                        }
                    }
                }
                Ok(None)
            }
            "permission" => {
                let name = json.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let state = json.get("state").and_then(|v| v.as_str()).unwrap_or("prompt");
                if !matches!(state, "granted" | "denied" | "prompt") {
                    return Err(format!("invalid permission state {state}"));
                }
                js::testdriver::set_permission(name, state);
                Ok(None)
            }
            "cookies_get" | "cookie_named" => {
                let url = js::page_url();
                let host = html_core::url::Url::parse(&url).map(|u| u.hostname().to_ascii_lowercase()).unwrap_or_default();
                let want = json.get("name").and_then(|v| v.as_str()).map(str::to_string);
                let jar = net::cookie_jar();
                let jar = jar.lock().map_err(|_| "cookie jar".to_string())?;
                let mut out = Vec::new();
                for c in jar.cookies() {
                    let d = c.domain.to_ascii_lowercase();
                    if !(d == host || host.ends_with(&format!(".{d}"))) {
                        continue;
                    }
                    if want.as_deref().is_some_and(|w| w != c.name) {
                        continue;
                    }
                    let mut o = serde_json::Map::new();
                    o.insert("name".into(), c.name.clone().into());
                    o.insert("value".into(), c.value.clone().into());
                    o.insert("path".into(), c.path.clone().into());
                    o.insert("domain".into(), c.domain.clone().into());
                    o.insert("secure".into(), c.secure_only.into());
                    o.insert("httpOnly".into(), c.http_only.into());
                    if c.persistent {
                        o.insert("expiry".into(), c.expiry.into());
                    }
                    out.push(serde_json::Value::Object(o));
                }
                if kind == "cookie_named" {
                    return match out.into_iter().next() {
                        Some(c) => Ok(Some(c.to_string())),
                        None => Err("no such cookie".into()),
                    };
                }
                Ok(Some(serde_json::Value::Array(out).to_string()))
            }
            "cookies_clear" => {
                if let Ok(mut jar) = net::cookie_jar().lock() {
                    jar.clear();
                }
                Ok(None)
            }
            other => Err(format!("{other}() is not implemented by Aether's testdriver-vendor.js")),
        }
    }

    /// WebDriver §15.4.3 "get coordinates relative to an origin": the viewport (0, 0), the pointer's current
    /// position, or an element's in-view centre (its layout box, document coordinates less the scroll).
    fn automation_origin(&self, origin: Option<&serde_json::Value>) -> Result<(f64, f64), String> {
        match origin {
            None => Ok((0.0, 0.0)),
            Some(serde_json::Value::String(s)) if s == "viewport" => Ok((0.0, 0.0)),
            Some(serde_json::Value::String(s)) if s == "pointer" => Ok(self.pointer.unwrap_or((0.0, 0.0))),
            Some(v) => {
                let Some(id) = v.get("node").and_then(|n| n.as_u64()) else { return Err("invalid argument: origin".into()) };
                let node = js::dom::node_ref(id as usize);
                let Some((bx, by, w, h)) = self.box_of(&node) else { return Err("move target out of bounds".into()) };
                let x = (bx + w / 2.0) as f64 - self.scroll_x;
                let y = (by + h / 2.0) as f64 - self.scroll_y;
                if x < 0.0 || y < 0.0 || x > self.width as f64 || y > self.height as f64 {
                    return Err("move target out of bounds".into());
                }
                Ok((x, y))
            }
        }
    }

    /// One key transition of a WebDriver command: `keydown` then the default action and the text an
    /// unmodified printable key inserts (the shell's `KeyDown` + `Text`), or `keyup`.
    fn automation_key(&mut self, down: bool, key: &str, mods: &HeldMods) {
        let (shell, text) = mods.shell_key(key);
        if down {
            media::note_user_activation();
            if self.key_down_seq(&shell) { // AETHERINPUTKEYPATH (SR1296): the one key sequence (keydown, keypress, the default, the Space arm)
                if let Some(t) = text {
                    self.insert_text(&t);
                }
            }
        } else {
            self.key_up_explicit(shell); // AETHERINPUTKEYPATH (SR1296): keyup and an armed Space activation
        }
    }
}

/// AETHERFIT2 (SR191): the node an input event's DEFAULTS act on — `toplayer::retarget` (HTML §6.3: a hit on a
/// modal dialog's inert document goes to the dialog) mapped back to a node of the same document. The one place the
/// shell converts the retarget (`pointer_moved`'s hover path and MouseUp's defaults).
fn retargeted(n: &crate::dom::NodeRef) -> crate::dom::NodeRef {
    let r = js::toplayer::retarget(n.id().0);
    if r == n.id().0 { n.clone() } else { n.node_at(html_core::NodeId(r)) }
}

// =================================================================================================
// AETHERMACGPU-PRESENTRECTS (LEDGER SR351): the presented frame converted per rect.
// =================================================================================================

impl AetherEngine {
    /// The frame [`Self::present_rgba`] makes, written ONLY at `rects` (device px) into `frame`, the `device` frame the
    /// caller keeps (quartzite `tetra::SurfaceDamage`'s kept frame, identical to the face's): the rects' pixels are
    /// byte-identical to the whole frame's, every other byte of `frame` is untouched. `false`, before any write, for a
    /// PDF (its frame is `pdf::PdfDocument::present`, not the surface), a degenerate surface or a frame of another size.
    pub fn present_rects(&self, frame: &mut [u8], rects: &[(u32, u32, u32, u32)]) -> bool {
        let (sw, sh) = (self.width as usize, self.height as usize);
        let (dw, dh) = (self.device.0 as usize, self.device.1 as usize);
        if self.pdf.is_some() || sw == 0 || sh == 0 || self.surface.len() < sw * sh * 4 || frame.len() != dw * dh * 4 {
            return false;
        }
        for &r in rects {
            present_rect(&self.surface, (sw, sh), frame, (dw, dh), r);
        }
        true
    }
}

/// The ONE conversion of the presented frame (AETHERMACGPU-PRESENTRECTS, SR351): the device pixels of `rect` (clipped to
/// the `dw x dh` device) of the BGRA `sw x sh` CSS surface `src`, written as RGBA into `out` (stride `dw * 4`): the
/// channels swapped when the sizes match, else resampled bilinearly (a device pixel reads its 2x2 CSS footprint), each
/// pixel's arithmetic independent of the rect, so a rect equals the same pixels of the whole frame.
fn present_rect(src: &[u8], (sw, sh): (usize, usize), out: &mut [u8], (dw, dh): (usize, usize), rect: (u32, u32, u32, u32)) {
    let (x0, y0) = (rect.0 as usize, rect.1 as usize);
    let x1 = (x0 + rect.2 as usize).min(dw);
    let y1 = (y0 + rect.3 as usize).min(dh);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    if (sw, sh) == (dw, dh) {
        for y in y0..y1 {
            let row = (y * dw + x0) * 4..(y * dw + x1) * 4;
            out[row.clone()].copy_from_slice(&src[row.clone()]);
            for p in out[row].chunks_exact_mut(4) {
                p.swap(0, 2);
            }
        }
        return;
    }
    let (rx, ry) = (sw as f64 / dw as f64, sh as f64 / dh as f64);
    for y in y0..y1 {
        let fy = ((y as f64 + 0.5) * ry - 0.5).clamp(0.0, (sh - 1) as f64);
        let (sy0, ty) = (fy.floor() as usize, fy - fy.floor());
        let sy1 = (sy0 + 1).min(sh - 1);
        for x in x0..x1 {
            let fx = ((x as f64 + 0.5) * rx - 0.5).clamp(0.0, (sw - 1) as f64);
            let (sx0, tx) = (fx.floor() as usize, fx - fx.floor());
            let sx1 = (sx0 + 1).min(sw - 1);
            let o = (y * dw + x) * 4;
            for c in 0..4 {
                let at = |xx: usize, yy: usize| src[(yy * sw + xx) * 4 + c] as f64;
                let top = at(sx0, sy0) * (1.0 - tx) + at(sx1, sy0) * tx;
                let bot = at(sx0, sy1) * (1.0 - tx) + at(sx1, sy1) * tx;
                // BGRA → RGBA on the way out.
                let dc = match c {
                    0 => 2,
                    2 => 0,
                    k => k,
                };
                out[o + dc] = (top * (1.0 - ty) + bot * ty).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

// ---- AETHERCSSSTICKYSCROLLBLITDAMAGE (LEDGER SR1135): a box that holds its place against the scroll (named tail block) ----
/// A `position: fixed` or `sticky` box paints at a viewport place the scroll blit does not move (render's `placed_origin`):
/// the boxes the blitted scroll repairs (SR1139: `holder_damage`, cached per layout epoch). An unstuck sticky box counts.
fn scroll_holders(layout: Option<&layout::LayoutTree>) -> Vec<taffy::prelude::NodeId> {
    layout.map_or_else(Vec::new, |l| l.paint_map.iter().filter(|(_, p)| matches!(p.position_kind, Some(3 | 4))).map(|(id, _)| *id).collect())
}

// ---- AETHERCSSSTICKYSCROLLDAMAGERECTS (LEDGER SR1139): a blitted scroll damages each fixed / sticky box's old and new place (named tail block) ----
impl AetherEngine {
    /// After a blitted scroll from `old_sy`: each holder's last-frame subtree ink (`render::subtree_ink`, the paint index
    /// `animation_damage` reads) with that ink moved by the blit (its stale pixels). A sticky box moves 0..=idy against
    /// the scroll (`placed_origin`'s terms have slope 0 or -1 in sy), so ONE hull covers its ghost and new place; a fixed
    /// box stays (the hull, or two rects when apart). The viewport (SR1135) when the index is not this layout's and
    /// scroll's, an ink is unbounded, or the damage would pass half the viewport.
    fn holder_damage(&mut self, old_sy: i32) {
        if self.holders.0 != self.layout_epoch {
            self.holders = (self.layout_epoch, scroll_holders(self.layout_tree.as_ref()));
        }
        if self.holders.1.is_empty() {
            return;
        }
        let (w, h, idy) = (self.width as f32, self.height as f32, (self.scroll_y as i32 - old_sy) as f32);
        let fresh = crate::perf::scoped() && self.index_epoch == self.layout_epoch;
        let mut rects: Vec<(f32, f32, f32, f32)> = Vec::new();
        for &id in &self.holders.1 {
            let (ink, scroll) = render::subtree_ink(&[id]);
            let Some(r) = ink.filter(|_| fresh && scroll == (self.scroll_x as i32, old_sy)) else {
                rects = vec![(0.0, 0.0, w, h)];
                break;
            };
            if r.2 <= r.0 || r.3 <= r.1 {
                continue; // not painted by the last frame
            }
            let sticky = self.layout_tree.as_ref().and_then(|l| l.paint_map.get(&id)).and_then(|p| p.position_kind) == Some(4);
            let g = (r.0, r.1 - idy, r.2, r.3 - idy); if let Some(exact) = self.layout_tree.as_ref().zip(self.last_snap.as_ref().filter(|s| sticky && s.0 == self.layout_epoch)).and_then(|(l, s)| render::sticky_blit_damage(l, &s.1, id, g, self.width, self.height, self.scroll_x as i32, old_sy, self.scroll_y as i32)) { rects.extend(exact); continue; } // AETHERSCROLLDAMAGEUNSTUCKEXACT (SR1162): the sticky holder's placed origin at both scrolls
            if sticky || (g.1 < r.3 && r.1 < g.3) {
                rects.push((r.0, r.1.min(g.1), r.2, r.3.max(g.3)));
            } else {
                rects.extend([r, g]);
            }
        }
        let clip = |r: (f32, f32, f32, f32)| {
            let (x0, y0, x1, y1) = (r.0.floor().max(0.0), r.1.floor().max(0.0), r.2.ceil().min(w), r.3.ceil().min(h));
            (x1 > x0 && y1 > y0).then(|| (x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32))
        };
        let mut out: Vec<(u32, u32, u32, u32)> = rects.into_iter().filter_map(clip).collect();
        let area = out.iter().map(|r| r.2 as u64 * r.3 as u64).sum::<u64>() + idy.abs() as u64 * self.width as u64;
        if area * 2 > self.width as u64 * self.height as u64 {
            self.damage_rects.pop(); // the strip the caller pushed just before: SR1135's damage is the viewport alone
            out = vec![(0, 0, self.width, self.height)];
        }
        self.damage_rects.extend(out);
    }
}

// ---- AETHERWINDOWSCROLLAPPLY (LEDGER SR1177): a script's page scroll is applied by the frame through the wheel road (named tail block) ----
impl AetherEngine {
    /// Applies the viewport scroll a script requested since the last frame (`layout::request_page_scroll`) by CALLING the
    /// `Event::Scroll` arm with the delta: the wheel's clamp, lazy images, blit, exposed-strip and holder damage all run.
    /// The pointer is withheld for the call (and restored on every path) so no panel under it takes a script's page
    /// scroll. When the viewport moved, CSSOM View's scroll steps fire `scroll` at the document (bubbling to the Window)
    /// once for the frame; a request equal to the current offset applies nothing and fires nothing.
    fn apply_script_page_scroll(&mut self) {
        let Some((x, y)) = layout::take_page_scroll() else { return };
        let old = (self.scroll_x, self.scroll_y);
        let pointer = self.pointer.take();
        self.handle_event(api::events::Event::Scroll(x - self.scroll_x, y - self.scroll_y));
        self.pointer = pointer;
        if (self.scroll_x, self.scroll_y) == old {
            return;
        }
        if js::take_mutated() {
            self.relayout();
        }
    }
}

// ---- AETHERSCROLLEVENTWHEEL (LEDGER SR1192): the wheel / key page and panel scrolls fire `scroll` once per frame through one flush (named tail block) ----
impl AetherEngine {
    /// The `Event::Scroll` arm's panel step: `layout_core::scroll::scroll_by` over `chain` unchanged, and the DOM id of every
    /// chain member whose offset it changed (either axis) pushed onto `owed` (CSSOM View: an element that scrolled owes a
    /// `scroll` event at the next frame). Returns `scroll_by`'s remainder.
    fn scroll_panels(tree: &mut layout::LayoutTree, chain: &[taffy::prelude::NodeId], dx: f32, dy: f32, owed: &mut Vec<usize>) -> (f32, f32) {
        let before: Vec<(f32, f32)> = chain.iter().map(|&c| layout_core::scroll::offset(tree, c)).collect();
        let rest = Self::overscroll_scroll_by(tree, chain, dx, dy); // AETHERINPUTKEYPATH (SR1296): overscroll-behavior at the one chaining point
        for (&c, b) in chain.iter().zip(before) {
            if layout_core::scroll::offset(tree, c) != b {
                if let Some(n) = tree.node_map.get(&c) {
                    owed.push(n.id().0);
                }
            }
        }
        rest
    }

    /// CSSOM View's scroll steps for the frame: every target the `Event::Scroll` arm marked since the last frame (the
    /// wheel, the keys, find-in-page, a script scroll applied by `apply_script_page_scroll`) gets ONE `scroll`, in marking
    /// order: the document's bubbles to the Window, an element's does not. The `scrollY` mirror is set first and a panel's
    /// `scrollTop` / `scrollLeft` (`layout::element_scroll_offset`) is recorded first, so a listener reads the new offset.
    /// A handler's own scroll is a request: it applies at the next tick, never inside this flush. Nothing marked: no work.
    /// AETHERSCROLLENDEVENT (SR1201): a target that fired `scroll` at an earlier flush gets ONE `scrollend` at the first flush that owes it no `scroll` while no scroll of it is in progress (`layout::scroll_in_progress`), after that flush's `scroll` events.
    fn fire_scroll_events(&mut self) {
        let owed = std::mem::take(&mut self.scroll_events);
        if owed.is_empty() && self.scroll_ending.is_empty() {
            return;
        }
        let mut targets: Vec<usize> = Vec::with_capacity(owed.len());
        for id in owed {
            if !targets.contains(&id) {
                targets.push(id);
            }
        }
        let doc = js::dom::main_doc();
        if targets.iter().any(|&t| t != doc) {
            if let Some(tree) = &self.layout_tree {
                layout::remember_scroll(tree);
            }
        }
        let ended: Vec<usize> = self.scroll_ending.iter().copied().filter(|t| !targets.contains(t) && !layout::scroll_in_progress(*t)).collect();
        self.scroll_ending.retain(|t| !ended.contains(t));
        for &t in &targets { if !self.scroll_ending.contains(&t) { self.scroll_ending.push(t); } }
        let Some(js_engine) = &mut self.js_engine else { return };
        js_engine.set_viewport(self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
        for id in targets {
            js::events::fire_simple(&mut js_engine.vm, js::TargetKey::Node(id), "scroll", id == doc, false);
        }
        for id in ended {
            js::events::fire_simple(&mut js_engine.vm, js::TargetKey::Node(id), "scrollend", id == doc, false);
        }
        if js::take_mutated() {
            self.relayout();
        }
    }
}

// ---- AETHERWHEELEVENTCANCEL (LEDGER SR1211): a user wheel dispatches a cancelable WheelEvent before its default scroll (named tail block) ----
impl AetherEngine {
    /// UI Events §wheel: the `Event::Scroll` arm's first step. A user wheel (the shell's, with the pointer set) dispatches ONE
    /// trusted `WheelEvent` at the element under the pointer through `js::events::user_wheel` (the WebDriver road's builder,
    /// unchanged: deltaX / deltaY px, deltaMode 0, clientX / clientY, bubbling, cancelable) BEFORE the default scroll, and
    /// returns `true` when a non-passive listener canceled it (DOM §2.10's passive default for the Window, the Document, its
    /// document element and its body is `default_passive`'s): the arm then returns before any panel or page offset, scroll
    /// mark or damage is written. `wheel_quiet` is TAKEN first, on every path, so it can never stay set past one arm entry;
    /// it marks a non-wheel re-entry ([`Self::scroll_without_wheel`]). No pointer (a script page scroll withholds it), no
    /// script engine, or no live `wheel` listener anywhere on the page (one scan, `onwheel` included): no hit test, no event.
    /// A listener's DOM change relayouts before the default scroll runs on the new tree (the automation road's order).
    fn wheel_canceled(&mut self, dx: f64, dy: f64) -> bool {
        if std::mem::take(&mut self.wheel_quiet) {
            return false;
        }
        let Some((x, y)) = self.pointer else { return false };
        if self.js_engine.is_none() || !js::page(|p| p.listeners.values().any(|ls| ls.iter().any(|l| l.ty == "wheel" && !l.removed))) {
            return false;
        }
        let Some(node) = self.hit_test(x, y) else { return false };
        let Some(js_engine) = &mut self.js_engine else { return false };
        js_engine.set_viewport(self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
        let ok = js::events::user_wheel(&mut js_engine.vm, node.id().0, (x, y), (dx, dy));
        if js::take_mutated() {
            self.relayout();
        }
        !ok
    }

    /// A scroll that is not a user wheel (the keys, find-in-page, the automation road that dispatched its own wheel): the
    /// `Event::Scroll` arm's default scroll with no `wheel` dispatched. The flag is taken by [`Self::wheel_canceled`] at the
    /// arm's top and cleared again here.
    fn scroll_without_wheel(&mut self, dx: f64, dy: f64) {
        self.wheel_quiet = true;
        self.handle_event(api::events::Event::Scroll(dx, dy));
        self.wheel_quiet = false;
    }
}

// ---- AETHERENGINEBOXOFPAINTED (LEDGER SR1191): the engine's element rect at the painted place and its flow sibling (named tail block) ----
impl AetherEngine {
    /// AETHERENGINEBOXOFPAINTED (SR1191): `node`'s first box in tree order (the box `box_of` and devtools' `box_model`
    /// measure), with the layout tree it lives in.
    fn box_id(&self, node: &crate::dom::NodeRef) -> Option<(&layout::LayoutTree, taffy::prelude::NodeId)> {
        let layout = self.layout_tree.as_ref()?;
        fn find(id: taffy::prelude::NodeId, layout: &layout::LayoutTree, want: &crate::dom::NodeRef) -> Option<taffy::prelude::NodeId> {
            if layout.node_map.get(&id) == Some(want) {
                return Some(id);
            }
            layout.taffy.children(id).ok()?.into_iter().find_map(|c| find(c, layout, want))
        }
        Some((layout, find(layout.root_node, layout, node)?))
    }

    /// AETHERENGINEBOXOFPAINTED (SR1191): `node`'s document border box: its origin from layout_core's ONE placement rule
    /// (`painted`: `scroll::box_origin_painted`, the painter's place incl. sticky holds; else `scroll::box_origin`, the
    /// flow place incl. scroller content shifts and the fixed pin), its size the taffy size. The page scroll and the
    /// viewport are the ones `scrollbar_press` hands the same rule.
    fn box_rect(&self, node: &crate::dom::NodeRef, painted: bool) -> Option<(f32, f32, f32, f32)> {
        let (tree, id) = self.box_id(node)?;
        let vs = (self.scroll_x as i32 as f32, self.scroll_y as i32 as f32);
        let (x, y) = if painted { layout_core::scroll::box_origin_painted(tree, id, vs, (self.width as f32, self.height as f32))? } else { layout_core::scroll::box_origin(tree, id, vs)? };
        let size = tree.taffy.layout(id).ok()?.size;
        Some((x, y, size.width, size.height))
    }

    /// AETHERENGINEBOXOFPAINTED (SR1191): `node`'s border box at its FLOW place (no sticky hold): the target of a scroll
    /// that brings it into view (css-position-3 §3.4: an operation targeting the scroll position of a sticky box or a
    /// descendant sees the box at its non-offset position; SR1169's script road reads the same rule).
    pub fn box_of_flow(&self, node: &crate::dom::NodeRef) -> Option<(f32, f32, f32, f32)> {
        self.box_rect(node, false)
    }

    /// AETHERENGINEBOXOFPAINTED (SR1191): whether `node`'s PAINTED border box lies wholly inside the viewport's block
    /// extent: a focus or find scroll is "if needed", so a box already on screen (a link in a stuck sticky header, under
    /// a fixed bar) never moves the page; only a box not in view is scrolled to its flow rect.
    pub(crate) fn box_in_view(&self, node: &crate::dom::NodeRef) -> bool {
        self.box_of(node).is_some_and(|(_, y, _, h)| y as f64 >= self.scroll_y && (y + h) as f64 <= self.scroll_y + self.height as f64)
    }
}

// ---- AETHERSCROLLSTATERESTYLEONPANELSCROLL (LEDGER SR1166): a scroll that moves a scroll-state bit restyles (named tail block) ----
impl AetherEngine {
    /// css-conditional-5 §2.3: `@container scroll-state()` queries follow the scroll. `scroll_seen` is (layout epoch, each
    /// `container-type: scroll-state` element box's state as that layout left it), read by `layout_core::scroll::scroll_state`,
    /// the cascade's own reader (`css::container_sizes`). `check` false (the end of `relayout`): record this layout's states.
    /// `check` true (once a frame in `tick`, after the frame's scrolls: a panel wheel, the scrollbar, script `scrollTop` /
    /// `scrollTo` / `scrollIntoView`, smooth steps, the page): re-read the recorded boxes and relayout only when a stuck /
    /// snapped / scrollable bit moved — at most once a frame, since the relayout re-records the round-2 layout (a style that
    /// unsticks its own container settles there instead of looping). An empty record (no scroll-state container) calls no
    /// `scroll_state`; a layout this engine has not recorded (a new document) is recorded, not restyled.
    fn scroll_state_restyle(&mut self, check: bool) {
        let Some(tree) = self.layout_tree.as_ref() else { return };
        let (vs, vp) = ((self.scroll_x as f32, self.scroll_y as f32), tree.viewport);
        if check && self.scroll_seen.0 == self.layout_epoch {
            if self.scroll_seen.1.iter().all(|(id, st)| layout_core::scroll::scroll_state(tree, *id, vs, vp) == *st) {
                return;
            }
            return self.relayout();
        }
        let now = tree
            .paint_map
            .iter()
            .filter(|(id, p)| p.container_scroll == Some(true) && tree.node_map.get(*id).is_some_and(|n| n.is_element()))
            .map(|(id, _)| (*id, layout_core::scroll::scroll_state(tree, *id, vs, vp)))
            .collect::<Vec<_>>();
        self.scroll_seen = (self.layout_epoch, now);
    }
}

// ---- AETHERTEXTAREAWRAPAFFINITY (LEDGER SR1213): a wrapped textarea's caret carries affinity and a goal x; Home / End by visual row (named tail block) ----
impl AetherEngine {
    /// AETHERTEXTAREAWRAPAFFINITY (SR1213): the visual row of a textarea under viewport `y` (box top `by`, top inset `pad_t`, the
    /// painter's line height): moved here from `caret_from_point`, which the click's affinity shares.
    fn textarea_point_row(&self, adv: &crate::fonts::lines::Advancer, y: f64, by: f32, pad_t: f32) -> usize {
        let line_h = crate::fonts::face(&adv.sel).map(|f| crate::fonts::line_height(f, adv.size, 0.0)).unwrap_or(adv.size * 1.2);
        (((y + self.scroll_y) as f32 - by - pad_t) / line_h).floor().max(0.0) as usize
    }

    /// AETHERTEXTAREAWRAPAFFINITY (SR1213): the affinity of a click at viewport `y` in textarea `node` that placed byte `at`
    /// (render `textarea_upstream_at` on the clicked visual row).
    fn textarea_click_upstream(&self, node: &crate::dom::NodeRef, y: f64, at: usize) -> bool {
        let (Some((_, by, _, _)), Some(adv), Some(l)) = (self.box_of(node), self.control_advancer(node), self.layout_tree.as_ref()) else { return false };
        render::textarea_upstream_at(l, node, &adv, &forms::control_value(node), at, self.textarea_point_row(&adv, y, by, self.control_insets(node).1))
    }
}

// ---- AETHERHITRECTTRANSFORM (LEDGER SR1266): the shared hit predicate and the transformed context's point (named tail block) ----

/// AETHERHITRECTTRANSFORM (SR1266): whether box `id` (asked only once the point is inside it) is a hit target: its element
/// (a text run's parent element) through `js::cssom::hit_excluded`, the ONE predicate `elementFromPoint` shares
/// (pointer-events, visibility from the cascade; `opacity: 0` is a target). An anonymous box is a target.
fn hit_ok(layout: &layout::LayoutTree, id: taffy::prelude::NodeId) -> bool {
    let Some(n) = layout.node_map.get(&id) else { return true };
    let el = if n.is_element() { Some(n.clone()) } else { n.parent().filter(|p| p.is_element()) };
    el.is_none_or(|e| !js::cssom::hit_excluded(e.id().0))
}

/// AETHERHITRECTTRANSFORM (SR1266): the hit context of a transformed box `node` (border box at document `o`): the point
/// inverse-mapped through T(o)·M·T(-o), M the painter's matrix (`PaintStyle::transform_matrix` on this engine's tree, so
/// a running animation's value), so the box and its subtree are hit where they are PAINTED (nested transforms compose
/// as the contexts recurse). None (the caller's context) for a box with no transform field: no matrix work. A singular
/// matrix maps the point nowhere.
fn hit_mapped<'a>(cx: &HitCtx<'a>, node: taffy::prelude::NodeId, o: (f32, f32)) -> Option<HitCtx<'a>> {
    use layout_core::paint::{mat_apply, mat_invert, mat_mul};
    let p = cx.layout.paint_map.get(&node).filter(|p| p.transform.as_ref().is_some_and(|t| !t.is_empty()) || p.tf_translate.is_some() || p.tf_rotate.is_some() || p.tf_scale.is_some())?;
    let l = cx.layout.taffy.layout(node).ok()?;
    let m = mat_mul(mat_mul([1.0, 0.0, 0.0, 1.0, o.0, o.1], p.transform_matrix(l.size.width, l.size.height)?), [1.0, 0.0, 0.0, 1.0, -o.0, -o.1]);
    let (px, py) = mat_invert(m).map_or((f32::NAN, f32::NAN), |i| mat_apply(i, cx.px, cx.py));
    Some(HitCtx { px, py, top: cx.top.clone(), ..*cx })
}

// ---- AETHERTEXTCHANGEFOCUSSYNC (LEDGER SR1261): the engine's focused node and the page's activeElement move together through ONE focus update road (named tail block) ----

impl AetherEngine {
    /// AETHERTEXTCHANGEFOCUSSYNC (SR1261): whether `n` is a node of this engine's document (a node of another document,
    /// an iframe's, never writes this page's activeElement).
    fn focus_of_page(&self, n: &crate::dom::NodeRef) -> bool {
        self.document.as_ref().is_some_and(|d| n.same_document(d))
    }

    /// AETHERTEXTCHANGEFOCUSSYNC (SR1261): a script `focus()` / `blur()` (or removing the focused element) moved
    /// `document.activeElement`: the engine's focused node follows through `set_focus`, whose focus update then finds the
    /// page already there and fires nothing (the script road ran the events). No scroll (as pointer focus).
    fn adopt_script_focus(&mut self) {
        let _pg = js::scope(&self.js_engine);
        if self.js_engine.is_none() || self.focused_node.as_ref().is_some_and(|n| !self.focus_of_page(n)) {
            return;
        }
        let page_focus = js::page(|p| p.focused).map(js::dom::node_ref).filter(|n| self.focus_of_page(n));
        if page_focus != self.focused_node {
            self.set_focus(page_focus);
            self.relayout(); // `:focus` / `:focus-within` follow the script's move
        }
    }

    /// AETHERTEXTCHANGEFOCUSSYNC (SR1261): `set_focus`'s page half: the focus update steps (`js::html::focus_update`: the
    /// old text control's `change`, blur / focusout, focus / focusin, activeElement) for the engine's new focused node,
    /// then the `:focus` restyle; a listener that moved focus again is adopted.
    fn focus_sync_script(&mut self) {
        let _pg = js::scope(&self.js_engine);
        if self.focused_node.as_ref().is_some_and(|n| !self.focus_of_page(n)) {
            return;
        }
        let new = self.focused_node.as_ref().map(|n| n.id().0);
        let (w, h, scroll) = (self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
        let Some(js_engine) = self.js_engine.as_mut() else { return };
        js_engine.set_viewport(w, h, scroll);
        let moved = js::html::focus_update(&mut js_engine.vm, new);
        let mutated = js::take_mutated();
        if moved || mutated {
            self.relayout();
        }
        if moved {
            self.adopt_script_focus();
        }
    }

    /// AETHERTEXTCHANGEFOCUSSYNC (SR1261): Enter in a single-line field commits its `change` (before the implicit submission).
    fn commit_text_change(&mut self, node: &crate::dom::NodeRef) {
        let _pg = js::scope(&self.js_engine);
        let Some(js_engine) = self.js_engine.as_mut() else { return };
        js::html::commit_change(&mut js_engine.vm, node.id().0);
        if js::take_mutated() {
            self.relayout();
        }
    }
}

// ---- AETHERCSSIMAGESETCURSOR (LEDGER SR1259): the url cursor over the hovered element (named tail block) ----


// ---- AETHERINPUTTYPINGFACTS (LEDGER SR1279): one selection per text control (the realm's store owns it, the engine caret is its working view), beforeinput / input as InputEvents, the number field's arrow-key step (named tail block) ----

impl AetherEngine {
    /// AETHERINPUTTYPINGFACTS (SR1279): the engine caret of text control `node` holding `value` as its selection's owner (the
    /// realm's store: typing, setSelectionRange, select(), a script `value`) says; the engine's own (its affinity and goal x
    /// kept) while the two agree. Without a script engine the engine caret stands alone.
    fn typing_view(&self, node: &crate::dom::NodeRef, value: &str) -> forms::edit::EditState {
        let mut e = self.edit;
        e.clamp(value);
        if self.js_engine.is_none() || !forms::is_text_editable(node) {
            return e;
        }
        let (anchor, caret) = js::controls::typing_selection(node.id().0, value);
        if (e.anchor, e.caret) != (anchor, caret) {
            e = forms::edit::EditState::at(caret);
            e.anchor = anchor;
        }
        e
    }

    /// AETHERINPUTTYPINGFACTS (SR1279): the realm's selection of `node` into the engine caret (each edit-road entry).
    fn typing_sync_in(&mut self, node: &crate::dom::NodeRef, value: &str) {
        self.edit = self.typing_view(node, value);
    }

    /// AETHERINPUTTYPINGFACTS (SR1279): the caret the focus paint draws: the owner's, so a script selection paints next frame.
    fn typing_paint_view(&self, node: &crate::dom::NodeRef) -> forms::edit::EditState {
        self.typing_view(node, &forms::control_value(node))
    }

    /// AETHERINPUTTYPINGFACTS (SR1279): the engine caret back into the realm's selection of `node` (where every edit ends).
    fn typing_sync_out(&mut self, node: &crate::dom::NodeRef) {
        if self.js_engine.is_some() && forms::is_text_editable(node) {
            let value = forms::control_value(node);
            let mut e = self.edit;
            e.clamp(&value);
            js::controls::set_typing_selection(node.id().0, &value, e.anchor, e.caret);
        }
    }

    /// AETHERINPUTTYPINGFACTS (SR1279): the Input Events `inputType` of an edit key (`forms::edit` edits only these keys).
    fn typing_key_type(key: &str) -> &'static str {
        let (m, k) = forms::edit::parse_key(key);
        let word = m.ctrl || m.alt;
        match k {
            Some(forms::edit::Key::Backspace) if word => "deleteWordBackward",
            Some(forms::edit::Key::Backspace) => "deleteContentBackward",
            Some(forms::edit::Key::Delete) if word => "deleteWordForward",
            Some(forms::edit::Key::Delete) => "deleteContentForward",
            _ => "insertLineBreak",
        }
    }

    /// AETHERINPUTTYPINGFACTS (SR1279): the cancelable `beforeinput` ahead of an edit of `node` (its value and selection still
    /// the old ones). Canceled: the engine caret goes back to `was` and the edit is dropped (None).
    fn typing_before(&mut self, node: &crate::dom::NodeRef, it: &'static str, data: Option<&str>, was: forms::edit::EditState) -> Option<&'static str> {
        let Some(js_engine) = &mut self.js_engine else { return Some(it) };
        let ok = js::controls::typing_input_event(&mut js_engine.vm, node.id().0, "beforeinput", it, data);
        if js::take_mutated() {
            self.relayout();
        }
        if ok {
            return Some(it);
        }
        self.edit = was;
        self.after_edit(node, false);
        None
    }

    /// AETHERINPUTTYPINGFACTS (SR1279): after a user edit of `node`: its selection is the caret's, its value is the user's,
    /// the page hears the InputEvent `input`, and the caret takes what the listeners left (a masked field's rewrite and
    /// setSelectionRange; a script `value` puts it at the end).
    fn after_typing(&mut self, node: &crate::dom::NodeRef, it: &str, data: Option<&str>) {
        self.typing_sync_out(node);
        if let Some(js_engine) = &mut self.js_engine {
            js::controls::typing_user_edited(node.id().0);
            js::controls::typing_input_event(&mut js_engine.vm, node.id().0, "input", it, data);
            if js::take_mutated() {
                self.relayout();
            }
        }
        self.typing_sync_in(node, &forms::control_value(node));
        self.after_edit(node, false);
    }

    /// AETHERINPUTTYPINGFACTS (SR1279): ArrowUp / ArrowDown in number field `node`: one stepUp / stepDown (the IDL methods'
    /// road) as the user's write (a commit fires `change`, SR1261) and one plain `input`. False without a script engine.
    pub(crate) fn number_step(&mut self, node: &crate::dom::NodeRef, up: bool) -> bool {
        let Some(js_engine) = &mut self.js_engine else { return false };
        if !js::controls::user_step(&mut js_engine.vm, node.id().0, up) {
            return true;
        }
        js::set_control_value(node, forms::control_value(node));
        js::controls::typing_user_edited(node.id().0);
        if let Some(js_engine) = &mut self.js_engine {
            js_engine.fire(node, "input", true);
        }
        if js::take_mutated() {
            self.relayout();
        }
        self.typing_sync_in(node, &forms::control_value(node));
        self.after_edit(node, false);
        true
    }
}
// ---- AETHERFORMSSUBMITROAD (LEDGER SR1278): a user submission runs the ONE submission road; a disabled control gets no click (named tail block) ----

impl AetherEngine {
    /// AETHERFORMSSUBMITROAD (SR1278): steps (a)-(c) of a USER submission (a click / Space / Enter / label on a submit
    /// button, implicit submission), run once, after the engine's own focus move: `js::controls::submit_form_with`
    /// (re-entrancy, interactive validation, the ONE `submit` SubmitEvent with its submitter). False when the submission
    /// stops; a blocked one's focus (the first invalid control whose `invalid` was not canceled) is adopted and scrolled into
    /// view as keyboard focus is (the engine has no validation bubble: the report is the focus and the `invalid` events).
    /// Without script, true (the no-script engine does not validate: unmoved).
    fn user_submit_road(&mut self, form: &crate::dom::NodeRef, submitter: Option<&crate::dom::NodeRef>) -> bool {
        let Some(js_engine) = &mut self.js_engine else { return true };
        let go = js::controls::submit_form_with(&mut js_engine.vm, form.id().0, submitter.map(|s| s.id().0), false);
        if js::take_mutated() {
            self.relayout();
        }
        if !go {
            let before = self.focused_node.clone();
            self.adopt_script_focus();
            if self.focused_node != before {
                if let Some(n) = self.focused_node.clone() {
                    crate::dom::a11y::focus::scroll_into_view(self, &n);
                }
            }
        }
        go
    }

    /// AETHERFORMSSUBMITROAD (SR1278): whether a user's hit `n` is, or is inside, a disabled form control (HTML §4.10.18.5:
    /// a disabled control gets no click from user interaction; Chromium dispatches none to the control or to a child of
    /// it, while mousedown / mouseup still arrive). The fieldset rule (not the first legend) is `forms::is_disabled`'s.
    fn disabled_hit(n: &crate::dom::NodeRef) -> bool {
        let mut cur = Some(n.clone());
        while let Some(c) = cur {
            let control = c.as_element().is_some_and(|e| matches!(e.name.local.as_ref(), "button" | "input" | "select" | "textarea" | "option" | "optgroup"));
            if control && forms::is_disabled(&c) {
                return true;
            }
            cur = c.parent();
        }
        false
    }
}
impl AetherEngine {
    /// AETHERCSSIMAGESETCURSOR (SR1259): css-ui-4 §5.1: the image and hotspot of the url cursor over the hovered element: the
    /// nearest element on the hover path whose own `cursor` declared candidates (layout_core `PaintStyle::cursor_urls`; a
    /// keyword-only cursor, or a link's UA `pointer` as `css::cursor_for` reads it, stops the walk), then its first candidate
    /// whose image is in the store (a miss is asked once through `render::css_image_res`) and at most 128x128 (browsers'
    /// cap). None = the keyword `cursor()` stands. Delivery to the shell is owed (AETHER-CURSOR-URL-DELIVER: the bus
    /// carries a cursor name).
    pub fn cursor_image(&self) -> Option<(std::rc::Rc<image::RgbaImage>, (u32, u32))> {
        let _pg = js::scope(&self.js_engine);
        let tree = self.layout_tree.as_ref()?;
        let set: Vec<(&crate::dom::NodeRef, &[(String, f32, f32)])> =
            tree.paint_map.iter().filter_map(|(id, p)| Some((tree.node_map.get(id)?, p.cursor_urls.as_deref()?))).collect();
        if set.iter().all(|s| s.1.is_empty()) {
            return None;
        }
        let urls = self.hover_path.iter().find_map(|n| match set.iter().find(|s| s.0 == n) {
            Some(s) => Some(s.1),
            None => n.as_element().filter(|e| matches!(e.name.local.as_ref(), "a" | "area") && e.attributes.borrow().get("href").is_some()).map(|_| &[][..]),
        })?;
        urls.iter().find_map(|(u, x, y)| {
            let img = render::css_image_res(u)?.0;
            (img.width() <= 128 && img.height() <= 128).then_some((img, (*x as u32, *y as u32)))
        })
    }
}

// ---- AETHERCONTENTEDITABLEBLOB (LEDGER SR1271): an editing host is a text-entry target — click focus, typed text and the editing keys at the document caret (named tail block) ----

impl AetherEngine {
    /// AETHERCONTENTEDITABLEBLOB (SR1271): the editing host the engine's focus is in, and its plaintext-only state.
    fn editable_host(&self) -> Option<(crate::dom::NodeRef, bool)> {
        self.focused_node.as_ref().and_then(|n| crate::dom::a11y::focus::editing_host_of(n))
    }

    /// AETHERCONTENTEDITABLEBLOB (SR1271): a click whose target is in an editing host focuses the host through the ONE focus road
    /// (`set_focus`); the press already placed the caret (`press_at`'s collapsed selection) when it hit the host's text, else the
    /// caret goes to the end of the host (its last Text node's end, where the painter draws it). False: not editable content.
    fn editable_click(&mut self, n: &crate::dom::NodeRef) -> bool {
        let Some((host, _)) = crate::dom::a11y::focus::editing_host_of(n) else { return false };
        self.set_focus(Some(host.clone()));
        let inside = selection::get().is_some_and(|s| crate::dom::a11y::focus::editing_host_of(&js::dom::node_ref(s.focus.node)).is_some_and(|(h, _)| h == host));
        if !inside {
            let (id, kids) = (host.id().0, js::dom::children_of(host.id().0));
            let end = match kids.last().copied().filter(|&k| js::dom::kind(k) == js::dom::NK::Text) {
                Some(k) => selection::Point { node: k, offset: js::dom::with_doc(|d| js::dom::char_data(d, k)).encode_utf16().count() as u32 },
                None => selection::Point { node: id, offset: kids.len() as u32 },
            };
            selection::set(Some(selection::Selection::collapsed(end)));
        }
        self.editable_done(&host);
        true
    }

    /// AETHERCONTENTEDITABLEBLOB (SR1271): typed (or IME-committed) text into the focused editing host. False: no host has focus.
    fn editable_insert(&mut self, text: &str) -> bool {
        let Some((host, plain)) = self.editable_host() else { return false };
        self.editable_run(&host, plain, js::window::HostEdit::Text(text));
        true
    }

    /// AETHERCONTENTEDITABLEBLOB (SR1271): the editing keys of a focused host (reached only after an uncanceled `keydown`): Backspace /
    /// Delete remove a grapheme, Enter breaks the line, Left / Right / Home / End move the caret inside the host; an unmodified
    /// printable or Space keydown is the host's (its Text event types; the page does not scroll). Ctrl / Alt / Meta pass through.
    fn editable_key(&mut self, key: &str) -> bool {
        use forms::edit::Key as K;
        let Some((host, plain)) = self.editable_host() else { return false };
        let (m, Some(k)) = forms::edit::parse_key(key) else { return false };
        if m.ctrl || m.alt || m.meta {
            return false;
        }
        let edit = match k {
            K::Backspace => js::window::HostEdit::Backward,
            K::Delete => js::window::HostEdit::Forward,
            K::Return => js::window::HostEdit::LineBreak,
            K::Left | K::Right | K::Home | K::End => {
                let (dir, gran) = match k { K::Left => ("left", "character"), K::Right => ("right", "character"), K::Home => ("backward", "lineboundary"), _ => ("forward", "lineboundary") };
                let to = selection::get().and_then(|s| js::caret::modify(selection::Selection::collapsed(s.focus), "move", dir, gran));
                if let Some(to) = to.filter(|t| crate::dom::a11y::focus::editing_host_of(&js::dom::node_ref(t.focus.node)).is_some_and(|(h, _)| h == host)) {
                    selection::set(Some(to));
                }
                self.editable_done(&host);
                return true;
            }
            K::Char(_) | K::Space => return true,
            _ => return false,
        };
        self.editable_run(&host, plain, edit);
        true
    }

    /// AETHERCONTENTEDITABLEBLOB (SR1271): one host edit through the page realm (`js::window::host_edit`: beforeinput, the DOM change
    /// with its mutation records, the caret, input), then the relayout and the caret's repaint.
    fn editable_run(&mut self, host: &crate::dom::NodeRef, plain: bool, edit: js::window::HostEdit<'_>) {
        let (w, h, scroll) = (self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
        if let Some(js_engine) = self.js_engine.as_mut() {
            js_engine.set_viewport(w, h, scroll);
            js::window::host_edit(&mut js_engine.vm, host.id().0, plain, edit, true);
        }
        self.editable_done(host);
    }

    /// AETHERCONTENTEDITABLEBLOB (SR1271): a host edit or caret move done: relayout what changed, restart the caret blink, repaint.
    fn editable_done(&mut self, host: &crate::dom::NodeRef) {
        if js::take_mutated() {
            self.relayout();
        }
        self.after_edit(host, false);
    }
}

// ---- AETHERINPUTCLICKPATH (LEDGER SR1295): the press's count and focus, the relayout's hover (named tail block) ----
impl AetherEngine {
    /// AETHERINPUTCLICKPATH (SR1295): the ONE click-streak rule (moved here from `selection_press`, which reads it for the
    /// selection granularity): a press within 500 ms and 4 px of the last one continues its streak.
    fn press_streak(&self, x: f64, y: f64, now: std::time::Instant) -> bool {
        self.last_press.is_some_and(|(t, px, py, _)| now.duration_since(t) < std::time::Duration::from_millis(500) && (px - x).abs() <= 4.0 && (py - y).abs() <= 4.0)
    }

    /// AETHERINPUTCLICKPATH (SR1295): a press begins: its count (UI Events `detail`, unbounded: 1, 2, 3, 4 as Chromium) goes
    /// to the page's mousedown / mouseup / click / dblclick; returns the element under the press (the mousedown target).
    fn press_begin(&mut self, x: f64, y: f64) -> Option<crate::dom::NodeRef> {
        self.press_detail = if self.press_streak(x, y, std::time::Instant::now()) { self.press_detail + 1 } else { 1 };
        js::events::set_press_detail(self.press_detail);
        self.hit_test(x, y)
    }

    /// AETHERINPUTCLICKPATH (SR1295): an uncanceled mousedown's default (UI Events §5.3.3, Chromium's order: mousedown,
    /// focus, mouseup, click): the pressed element, still in its document, focuses its nearest focusable inclusive ancestor,
    /// else focus goes to the body; a press inside the focused element finds that element and moves nothing.
    fn press_focus(&mut self, pressed: Option<crate::dom::NodeRef>) {
        let Some(n) = pressed.map(|n| retargeted(&n)) else { return };
        if !n.ancestors().last().is_some_and(|d| d.as_document().is_some()) {
            return;
        }
        let r = crate::dom::a11y::tree::Rendering::of(self);
        let to = std::iter::once(n.clone()).chain(n.ancestors()).find(|a| crate::dom::a11y::focus::is_focusable(a, &r));
        css::note_focus_modality(true);
        self.set_focus(to);
    }

    /// AETHERINPUTCLICKPATH (SR1295): after the frame's relayouts, when the layout moved since the hover path was hit-tested,
    /// the pointer re-hits its last position through `pointer_moved` with the page's synthetic-move flag: the boundary events
    /// and `:hover` follow, no mousemove / pointermove fires (Chromium's fake move). Nothing while the pointer is captured or
    /// before the first move over this document (SR67: a new document is not hovered until the pointer moves).
    fn rehover(&mut self) {
        let Some((x, y)) = self.pointer else { return };
        if self.hover_epoch == self.layout_epoch || self.hover_path.is_empty() || self.pdf.is_some() || js::events::captured() {
            self.hover_epoch = self.layout_epoch;
            return;
        }
        js::events::set_synthetic_move(true);
        self.pointer_moved(x, y);
        js::events::set_synthetic_move(false);
        self.hover_epoch = self.layout_epoch;
    }
}

// ---- AETHERINPUTKEYPATH (LEDGER SR1296): one key sequence (keydown, keypress, the text, keyup), Space at keyup, the focused scroller and overscroll-behavior (named tail block) ----

/// AETHERINPUTKEYPATH (SR1296): the key of the last `KeyDown` while its keyup is owed. The GTK shell sends `BrowserKey` then,
/// for an unmodified key whose keyval is a non-control character, `BrowserText` (libs/quartzite/src/platforms/gtk/
/// image_view.rs): exactly [`api::uievents::text_follows`], so the keyup waits for that Text. The macOS shell
/// (platforms/macos/image_view.rs `key_down:`) sends a printable key as a bare `BrowserText` (no key events: inserted as
/// any Text with no owed key) and Return / BackSpace as a bare `BrowserKey` (no Text expected): no pair it sends is split.
/// A keyup still owed when any other event arrives, or at the tick, goes out then; `drop` (the keydown or keypress was
/// canceled) dies with it, so a later IME / paste Text is never eaten by a stale cancel.
struct KeyPending {
    /// The key whose keyup is owed (None between an automation keydown and its keyup).
    key: Option<String>,
    /// The keydown or keypress was canceled: the Text of this key is not inserted.
    drop: bool,
    /// The focused control a Space keydown armed: activated after an uncanceled keyup while it keeps focus.
    activate: Option<crate::dom::NodeRef>,
}

impl AetherEngine {
    /// AETHERINPUTKEYPATH (SR1296): a key's down half (UI Events §5.6, as Chromium 158 orders it): `keydown`; `keypress` for
    /// a key with a char code when keydown was not canceled; the default (editing, activation, scrolling) when neither was
    /// canceled; a Space on a focused button / checkbox / radio / summary arms its activation for the keyup unless the
    /// keydown was canceled (a canceled keypress does not disarm it, measured). True when the default ran.
    fn key_down_seq(&mut self, key: &str) -> bool {
        let down = self.key_event("keydown", key);
        let press = down && self.key_press(key);
        let activate = self.focused_node.clone().filter(|n| down && Self::space_activates(key, n));
        self.key_pending = Some(KeyPending { key: None, drop: !press, activate });
        if press {
            self.key_default(key.to_string());
        }
        press
    }

    /// AETHERINPUTKEYPATH (SR1296): the `keypress` of `key` when it has a char code ([`api::uievents::KeyInit::char_code`]);
    /// false when a listener canceled it.
    fn key_press(&mut self, key: &str) -> bool {
        if api::uievents::key_init(key).and_then(|k| k.char_code()).is_none() {
            return true;
        }
        self.key_event("keypress", key)
    }

    /// AETHERINPUTKEYPATH (SR1296): Space on a node that activates at its keyup (a button, checkbox, radio or summary).
    fn space_activates(key: &str, node: &crate::dom::NodeRef) -> bool {
        let is_summary = node.as_element().is_some_and(|e| &*e.name.local == "summary");
        forms::edit::parse_key(key).1 == Some(forms::edit::Key::Space)
            && (is_summary || matches!(layout::control_kind(node), Some(layout::Control::Checkbox | layout::Control::Radio | layout::Control::Button)))
    }

    /// AETHERINPUTKEYPATH (SR1296): after the down half: the keyup is owed until the shell's Text when one follows
    /// ([`api::uievents::text_follows`]), else it goes out now.
    fn key_up_after(&mut self, key: String) {
        let follows = api::uievents::text_follows(&key);
        let p = self.key_pending.get_or_insert(KeyPending { key: None, drop: false, activate: None });
        p.key = Some(key);
        if !follows {
            self.key_up_flush();
        }
    }

    /// AETHERINPUTKEYPATH (SR1296): whether the shell's Text may be inserted: false only for the Text of the key whose
    /// keyup is owed when its keydown or keypress was canceled. A Text with no owed key (IME, macOS) inserts.
    fn key_text_take(&mut self) -> bool {
        !self.key_pending.as_ref().is_some_and(|p| p.key.is_some() && p.drop)
    }

    /// AETHERINPUTKEYPATH (SR1296): the owed keyup (its own modifier released), then an armed Space activation when the
    /// keyup was not canceled and the armed node still has focus. Nothing owed: nothing happens.
    fn key_up_flush(&mut self) {
        if !self.key_pending.as_ref().is_some_and(|p| p.key.is_some()) {
            return;
        }
        let Some(p) = self.key_pending.take() else { return };
        let ok = self.key_event("keyup", p.key.as_deref().unwrap_or_default());
        if let Some(n) = p.activate.filter(|n| ok && self.focused_node.as_ref() == Some(n)) {
            self.activate(&n, (0, 0));
        }
    }

    /// AETHERINPUTKEYPATH (SR1296): an automation keyup (WebDriver's explicit key release): the same flush.
    fn key_up_explicit(&mut self, key: String) {
        self.key_pending.get_or_insert(KeyPending { key: None, drop: false, activate: None }).key = Some(key);
        self.key_up_flush();
    }

    /// AETHERINPUTKEYPATH (SR1296): keyboard scrolling by `dy` (`page`: a page key, 87.5 % of the scroller's client height, floored as Chromium 158 steps: 87 of 100):
    /// the focused element's inclusive scroll chain (`layout_core::scroll::scroll_chain`); the first vertically
    /// scrollable box that can move that way takes the whole step and the rest is dropped (Chromium 158 latches a key
    /// scroll: PageDown at 190 of 200 leaves the document at 0); a box with `overscroll-behavior-y` contain / none that
    /// cannot move stops it. No box: the document, without the pointer's wheel chain.
    fn key_scroll_focused(&mut self, dy: f64, page: bool) {
        let dy = dy.clamp(-1e7, 1e7);
        let id = self.focused_node.clone().and_then(|n| self.box_id(&n).map(|(_, id)| id));
        if let (Some(id), Some(tree)) = (id, self.layout_tree.as_mut()) {
            for c in layout_core::scroll::scroll_chain(tree, id) {
                if !layout_core::scroll::user_scrollable(tree, c).1 {
                    continue;
                }
                let d = if page { dy.signum() * (layout_core::scroll::client_rect(tree, c).3 as f64 * PAGE_FRACTION).floor().max(1.0) } else { dy };
                let (oy, my) = (layout_core::scroll::offset(tree, c).1, layout_core::scroll::max_scroll(tree, c).1);
                if (d > 0.0 && oy < my - 0.5) || (d < 0.0 && oy > 0.5) {
                    Self::scroll_panels(tree, &[c], 0.0, d as f32, &mut self.scroll_events);
                    layout::remember_scroll(tree);
                    self.damage_rects.push((0, 0, self.width, self.height));
                    self.needs_repaint = true;
                    return;
                }
                if Self::overscroll_contained(tree, c, true) {
                    return;
                }
            }
        }
        let p = self.pointer.take();
        self.scroll_without_wheel(0.0, dy);
        self.pointer = p;
    }

    /// AETHERINPUTKEYPATH (SR1296): box `id`'s element computes `overscroll-behavior-y` (`y`) or `-x` to contain or none
    /// (css-overscroll-1 §3: no scroll chaining past it), through CSSOM's one computed-value road.
    fn overscroll_contained(tree: &layout::LayoutTree, id: taffy::prelude::NodeId, y: bool) -> bool {
        let Some(n) = tree.node_map.get(&id) else { return false };
        let v = js::cssom::computed_value(n.id().0, if y { "overscroll-behavior-y" } else { "overscroll-behavior-x" });
        matches!(v.as_str(), "contain" | "none")
    }

    /// AETHERINPUTKEYPATH (SR1296): `layout_core::scroll::scroll_by` over `chain` honouring overscroll-behavior: with no
    /// contained member it is `scroll_by` unchanged; else each axis scrolls the chain up to and including its first
    /// contained member and that axis's remainder is 0 (it never reaches the viewport).
    fn overscroll_scroll_by(tree: &mut layout::LayoutTree, chain: &[taffy::prelude::NodeId], dx: f32, dy: f32) -> (f32, f32) {
        let cut = |tree: &layout::LayoutTree, y: bool| chain.iter().position(|&c| Self::overscroll_contained(tree, c, y));
        let (cx, cy) = (cut(tree, false), cut(tree, true));
        if cx.is_none() && cy.is_none() {
            return layout_core::scroll::scroll_by(tree, chain, dx, dy);
        }
        let (rx, _) = layout_core::scroll::scroll_by(tree, &chain[..cx.map_or(chain.len(), |i| i + 1)], dx, 0.0);
        let (_, ry) = layout_core::scroll::scroll_by(tree, &chain[..cy.map_or(chain.len(), |i| i + 1)], 0.0, dy);
        (if cx.is_some() { 0.0 } else { rx }, if cy.is_some() { 0.0 } else { ry })
    }
}
