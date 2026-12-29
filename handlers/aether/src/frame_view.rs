// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-POINTER (LEDGER SR1744): the person's pointer and keys in a page inside the page.
//!
//! CHARTER: Aether, engine.
//!
//! There is one seam for both kinds of frame: which frame is under a point, and where its corner is. A document in an engine of
//! its own (SR1743) gets the event with the corner taken off, and does the rest itself. A document of this engine was laid out
//! on a copy to be painted; the box tree of that copy is kept here, its boxes named by the page's own nodes, so a hit in it is
//! a node like any other and the click, the caret and the keys go by the roads there are. The page's script never hears of it:
//! an event's path ends at its document's window, its point is counted from that document's corner (`frames::client_at`).

use crate::api::events::Event;
use crate::dom::NodeRef;
use crate::frames::{self, ContextId, TOP};
use crate::js::window::frames as frames_js;
use crate::remote_frame::Order;
use crate::*;
use std::collections::HashMap;
use std::rc::Rc;

/// Most kept trees, and most boxes in all of them (about 5 KB each: 200 MB at the worst); a frame past either is painted and
/// takes no pointer.
const VIEWS: usize = 32;
const BOXES: usize = 40_000;

pub(crate) struct View {
    pub(crate) tree: layout::LayoutTree,
    pub(crate) size: (u32, u32),
    document: usize,
    /// Its elements that keep a scroll in ([`frame_scroll::contains`]), and whether it brings fonts of its own.
    pub(crate) contain: std::collections::HashSet<usize>,
    faces: bool,
    /// Its text as it was last painted: what a pointer is hit-tested against.
    text: std::cell::RefCell<Vec<render::TextBox>>,
}

impl View {
    /// Where the border box of node `n` begins, counted from the frame's corner, scrolled by `at`.
    pub(crate) fn origin(&self, n: usize, at: (f64, f64)) -> Option<(f64, f64)> {
        let vs = (at.0 as i32 as f32, at.1 as i32 as f32);
        let (x, y) = layout_core::scroll::box_origin_painted(&self.tree, self.box_of(n)?, vs, (self.size.0 as f32, self.size.1 as f32))?;
        Some((x as f64 - at.0, y as f64 - at.1))
    }

    pub(crate) fn box_of(&self, n: usize) -> Option<taffy::prelude::NodeId> {
        self.tree.node_map.iter().find(|(_, m)| m.id().0 == n).map(|(t, _)| *t)
    }

    pub(crate) fn height(&self, n: usize) -> Option<f64> {
        Some(self.tree.taffy.layout(self.box_of(n)?).ok()?.size.height as f64)
    }

    pub(crate) fn scrolled(&self, n: usize) -> Option<(f32, f32)> {
        Some(layout_core::scroll::offset(&self.tree, self.box_of(n)?))
    }

    pub(crate) fn root_contains(&self) -> bool {
        js::dom::document_element_of(self.document).is_some_and(|n| self.contain.contains(&n))
    }
}

#[derive(Default)]
pub struct FrameViews {
    views: HashMap<ContextId, Rc<View>>,
    /// The frame of this engine the pointer is in, and its elements under it, the innermost first.
    hover: Option<(ContextId, Vec<NodeRef>)>,
    /// The frame in an engine of its own the pointer is in, and the one its button went down in: it hears the pointer wherever it
    /// goes until the button is up.
    inside: Option<ContextId>,
    grab: Option<ContextId>,
    /// The frame of this engine a button went down in, until the event after its release: every hit is in it.
    held: Option<(ContextId, bool)>,
    /// A key for such a frame whose text the shell sends next (`uievents::text_follows`).
    key: Option<(ContextId, String)>,
    /// The frame of this engine whose text the last press was in (SR1886).
    pressed: Option<ContextId>,
}

impl FrameViews {
    pub(super) fn none(&self) -> bool {
        self.views.is_empty()
    }
}

impl AetherEngine {
    /// Keeps the box tree of context `id`'s document, laid out on a copy (`map`: the page's node and the copy's).
    pub(super) fn keep_view(&mut self, id: ContextId, mut tree: layout::LayoutTree, map: &[(usize, usize)], doc: &NodeRef, document: usize, size: (u32, u32), sheets: &[String]) {
        self.views.views.remove(&id);
        let boxes: usize = self.views.views.values().map(|v| v.tree.node_map.len()).sum();
        if self.views.views.len() >= VIEWS || boxes + tree.node_map.len() > BOXES {
            return;
        }
        let page: HashMap<usize, usize> = map.iter().map(|&(a, b)| (b, a)).collect();
        for n in tree.node_map.values_mut() {
            // The copy's root is its document.
            *n = doc.node_at(html_core::NodeId(page.get(&n.id().0).copied().unwrap_or(document)));
        }
        let v = Rc::new(View { tree, size, document, contain: frame_scroll::contains(document, sheets, size), faces: sheets.iter().any(|s| s.contains("@font-face")), text: render::text_boxes().into() });
        frames::keep_view(id, v.clone());
        self.views.views.insert(id, v);
    }

    /// Drops the trees of frames that are gone or show something else.
    pub(super) fn sweep_views(&mut self) {
        self.views.views.retain(|id, v| frames::get(*id).is_some_and(|c| c.document == v.document));
        frames::sweep_views();
    }

    /// Changes what is kept of context `id`.
    pub(super) fn with_view<R>(&mut self, id: ContextId, f: impl FnOnce(&mut View) -> R) -> Option<R> {
        self.view(id)?;
        frames::drop_view(id);
        let v = self.views.views.get_mut(&id)?;
        let r = Rc::get_mut(v).map(f);
        frames::keep_view(id, v.clone());
        r
    }

    /// Paints context `id` again from what is kept of it, for a scroll changes no layout. None: it must be laid out.
    pub(super) fn paint_view(&self, id: ContextId, size: (u32, u32)) -> Option<frames::ChildSurface> {
        self.view(id).filter(|v| v.size == size && !v.faces)?;
        self.paint_kept(id)
    }

    /// Paints context `id` from what is kept of it.
    pub(super) fn paint_kept(&self, id: ContextId) -> Option<frames::ChildSurface> {
        let v = self.view(id)?;
        let (w, h) = v.size;
        let mut pixels = vec![255u8; w as usize * h as usize * 4];
        let at = frame_scroll::offset(id);
        render::css_image_ask_off(|| render::render_frame(&v.tree, &mut pixels, w, h, at.0, at.1, &[(0, 0, w, h)]));
        *v.text.borrow_mut() = render::text_boxes();
        Some(frames::ChildSurface { width: w, height: h, pixels: Rc::new(pixels) })
    }

    pub(super) fn view(&self, id: ContextId) -> Option<&View> {
        self.views.views.get(&id).map(|v| &**v).filter(|v| frames::get(id).is_some_and(|c| c.document == v.document))
    }

    /// The context of this engine whose document page node `n` is in, unless that is the page's own.
    pub(super) fn frame_of(&self, n: &NodeRef) -> Option<ContextId> {
        if !self.focus_of_page(n) {
            return None;
        }
        frames::by_document(js::dom::root_document(n.id().0)).filter(|&c| c != TOP)
    }

    /// The box tree `n` is laid out in: the page's, or its frame's.
    pub(super) fn tree_of(&self, n: &NodeRef) -> Option<&layout::LayoutTree> {
        match self.frame_of(n) {
            Some(id) => self.view(id).map(|v| &v.tree),
            None => self.layout_tree.as_ref(),
        }
    }

    pub(super) fn box_id(&self, node: &NodeRef) -> Option<(&layout::LayoutTree, taffy::prelude::NodeId)> {
        let layout = self.tree_of(node)?;
        fn find(id: taffy::prelude::NodeId, layout: &layout::LayoutTree, want: &NodeRef) -> Option<taffy::prelude::NodeId> {
            if layout.node_map.get(&id) == Some(want) {
                return Some(id);
            }
            layout.taffy.children(id).ok()?.into_iter().find_map(|c| find(c, layout, want))
        }
        Some((layout, find(layout.root_node, layout, node)?))
    }

    /// The border box of `node` in the page's own coordinates, as painted or as laid out (a frame's nodes too).
    pub(super) fn box_rect(&self, node: &NodeRef, painted: bool) -> Option<(f32, f32, f32, f32)> {
        let (tree, id) = self.box_id(node)?;
        let inside = self.frame_of(node);
        let (vs, vp) = match inside {
            Some(c) => ({ let o = frame_scroll::offset(c); (o.0 as i32 as f32, o.1 as i32 as f32) }, self.view(c).map(|v| (v.size.0 as f32, v.size.1 as f32))?),
            None => ((self.scroll_x as i32 as f32, self.scroll_y as i32 as f32), (self.width as f32, self.height as f32)),
        };
        let (x, y) = if painted { layout_core::scroll::box_origin_painted(tree, id, vs, vp)? } else { layout_core::scroll::box_origin(tree, id, vs)? };
        let size = tree.taffy.layout(id).ok()?.size;
        let (cx, cy) = match inside {
            Some(c) => self.corner(c).map(|p| (p.0 - vs.0, p.1 - vs.1))?,
            None => (0.0, 0.0),
        };
        Some((x + cx, y + cy, size.width, size.height))
    }

    /// Padding and border of `node`'s box at its left and top.
    pub(super) fn control_insets(&self, node: &NodeRef) -> (f32, f32) {
        self.box_id(node).and_then(|(t, id)| t.taffy.layout(id).ok()).map_or((0.0, 0.0), |l| (l.padding.left + l.border.left, l.padding.top + l.border.top))
    }

    pub(super) fn control_advancer(&self, node: &NodeRef) -> Option<fonts::lines::Advancer> {
        let (layout, id) = self.box_id(node)?;
        render::control_advancer(layout, id)
    }

    /// Where the content of context `id` begins, in the page's own coordinates.
    fn corner(&self, id: ContextId) -> Option<(f32, f32)> {
        let el = self.document.as_ref()?.node_at(html_core::NodeId(frames::get(id)?.container?));
        let (x, y, _, _) = self.box_rect(&el, true)?;
        let (l, t) = self.control_insets(&el);
        Some((x + l, y + t))
    }

    /// Point (`x`, `y`) of the viewport as context `id` counts it, noted for the events that will carry it; and the size of what
    /// the frame shows there.
    pub(super) fn local(&self, id: ContextId, x: f64, y: f64) -> Option<(f64, f64)> {
        let (cx, cy) = self.corner(id)?;
        let at = (cx as f64 - self.scroll_x, cy as f64 - self.scroll_y);
        frames::update(id, |c| c.corner = at);
        Some((x - at.0, y - at.1))
    }

    fn shown_size(&self, id: ContextId) -> Option<(u32, u32)> {
        frames::remote(id, |r| r.size).or_else(|| self.view(id).map(|v| v.size))
    }

    /// The context that iframe `n` shows, with the point in it, if that is on its content and not on its border or padding.
    fn on_content(&self, n: &NodeRef, x: f64, y: f64) -> Option<(ContextId, (f64, f64))> {
        if n.as_element()?.name.local.as_ref() != "iframe" {
            return None;
        }
        let id = frames::by_container(n.id().0)?;
        let (w, h) = self.shown_size(id)?;
        let p = self.local(id, x, y)?;
        (p.0 >= 0.0 && p.1 >= 0.0 && p.0 < w as f64 && p.1 < h as f64).then_some((id, p))
    }

    /// A hit on `n` of the page goes on into the frame it is, and into a frame in that; an element of the page in its svg.
    pub(super) fn into_frame(&self, n: NodeRef, x: f64, y: f64, over_text: bool) -> (NodeRef, bool) {
        let Some((id, p)) = self.on_content(&n, x, y) else {
            return if self.frame_of(&n).is_some() { (n, over_text) } else { (js::svg_dom::hit_into(n, x, y), over_text) };
        };
        self.in_view(id, n, p, (x, y), over_text)
    }

    /// While a button is down that went down in a frame of this engine, every point is that frame's (Chromium, drag.txt).
    pub(super) fn held_hit(&self, x: f64, y: f64) -> Option<(NodeRef, bool)> {
        let id = self.views.held?.0;
        let el = self.document.as_ref()?.node_at(html_core::NodeId(frames::get(id)?.container?));
        self.view(id)?;
        Some(self.in_view(id, el, self.local(id, x, y)?, (x, y), false))
    }

    /// What is at point `p` of context `id`'s document, `at` in the page's viewport; `n`, its `<iframe>`, when it takes no pointer.
    fn in_view(&self, id: ContextId, n: NodeRef, p: (f64, f64), (x, y): (f64, f64), over_text: bool) -> (NodeRef, bool) {
        let Some(v) = self.view(id) else { return (n, over_text) };
        let off = frame_scroll::offset(id);
        let cx = HitCtx { layout: &v.tree, px: (p.0 + off.0) as f32, py: (p.1 + off.1) as f32, sx: off.0 as i32 as f32, sy: off.1 as i32 as f32, vp: v.size, top: Vec::new() };
        let all = (f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY);
        let (mut at, text) = hit_context(&cx, v.tree.root_node, (0.0, 0.0), all).unwrap_or((v.tree.root_node, false));
        loop {
            if let Some(m) = v.tree.node_map.get(&at) {
                let el = if m.is_element() { Some(m.clone()) } else { m.parent().filter(|p| p.is_element()) };
                if let Some(el) = el {
                    return self.into_frame(el, x, y, text);
                }
                if let Some(e) = m.children().find(|c| c.is_element()) {
                    return (e, false); // the canvas is the document's element
                }
            }
            match v.tree.taffy.parent(at) {
                Some(p) => at = p,
                None => return (n, over_text),
            }
        }
    }

    /// The frame in an engine of its own under the point, and the point in it.
    pub(super) fn remote_at(&self, x: f64, y: f64) -> Option<(ContextId, (f64, f64))> {
        let (n, _) = self.hit_test_at(x, y)?;
        self.on_content(&n, x, y).filter(|f| frames::is_remote(f.0))
    }

    /// The key that waits for its text goes to its frame, with it or without.
    fn give_key(&mut self, text: Option<String>) {
        if let Some((id, k)) = self.views.key.take() {
            self.hand_key(id, k, text);
        }
    }

    fn give(&self, id: ContextId, o: Order) {
        frames::remote(id, |r| r.order(o));
    }

    /// The events of the pointer going from the elements of `old` to those of `new` (each the hit one, then its ancestors), in
    /// Chromium's order. True when a listener changed the page.
    pub(super) fn boundary(&mut self, old: &[NodeRef], new: &[NodeRef], client: (f64, f64)) -> bool {
        let Some(js_engine) = &mut self.js_engine else { return false };
        js_engine.set_viewport(self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
        let vm = &mut js_engine.vm;
        let id = |n: &NodeRef| n.id().0;
        let (old_t, new_t) = (old.first().map(id), new.first().map(id));
        // AETHERINPUTCLICKPATH (SR1295): every pointer boundary event, then every mouse one.
        for pass in [1u8, 2] {
            js::events::set_boundary_pass(pass);
            if let Some(o) = old_t {
                js::events::user_mouse(vm, o, "mouseout", client, new_t);
            }
            for n in old.iter().filter(|n| !new.contains(n)) {
                js::events::user_mouse(vm, id(n), "mouseleave", client, new_t);
            }
            if let Some(t) = new_t {
                js::events::user_mouse(vm, t, "mouseover", client, old_t);
            }
            for n in new.iter().rev().filter(|n| !old.contains(n)) {
                js::events::user_mouse(vm, id(n), "mouseenter", client, old_t);
            }
        }
        js::events::set_boundary_pass(0);
        js::take_mutated()
    }

    /// The pointer is at (`x`, `y`). True when that is a frame's and the page hears nothing of it: what the page had under the
    /// pointer stays so until the pointer is back over the page.
    pub(super) fn frame_pointer(&mut self, x: f64, y: f64) -> bool {
        if let Some(id) = self.views.grab {
            if let Some(p) = self.local(id, x, y) {
                self.give(id, Order::Event(Event::MouseMove(p.0, p.1)));
            }
            return true;
        }
        let hit = self.hit_test_at(x, y);
        let remote = hit.as_ref().and_then(|(n, _)| self.on_content(n, x, y)).filter(|f| frames::is_remote(f.0));
        if let Some(was) = self.views.inside.filter(|was| remote.map(|f| f.0) != Some(*was)) {
            if let Some(p) = self.local(was, x, y) {
                self.give(was, Order::Leave(p.0, p.1));
            }
        }
        self.views.inside = remote.map(|f| f.0);
        let inside = hit.as_ref().and_then(|(n, _)| self.frame_of(n));
        // The frame of this engine it was in hears it go.
        if let Some((was, path)) = self.views.hover.take_if(|h| Some(h.0) != inside) {
            if frames::get(was).is_some() {
                self.local(was, x, y);
                if self.boundary(&path, &[], (x, y)) {
                    self.relayout();
                }
            }
        }
        if let Some((id, p)) = remote {
            self.give(id, Order::Event(Event::MouseMove(p.0, p.1)));
            return true;
        }
        let (Some(id), Some((n, text))) = (inside, hit) else { return false };
        let new: Vec<NodeRef> = std::iter::once(n.clone()).chain(n.ancestors().filter(|a| a.is_element())).collect();
        let old = self.views.hover.replace((id, new.clone())).map(|h| h.1).unwrap_or_default();
        let mut moved = old != new && self.boundary(&old, &new, (x, y));
        if let Some(js_engine) = &mut self.js_engine {
            js::events::user_mouse(&mut js_engine.vm, n.id().0, "mousemove", (x, y), None);
            moved |= js::take_mutated();
        }
        if moved {
            self.relayout();
        }
        self.show_cursor(css::cursor_for(&n, text));
        true
    }

    pub(super) fn show_cursor(&mut self, cursor: String) {
        if cursor != self.cursor {
            self.cursor = cursor.clone();
            self.pending_cursor = Some(cursor);
        }
    }

    /// The cursor a frame in an engine of its own asks for, while the pointer is in it.
    pub(super) fn frame_cursor(&mut self) {
        self.give_key(None);
        let asked = self.views.inside.and_then(|id| frames::remote(id, |r| r.cursor.take())).flatten();
        if let Some(c) = asked {
            self.show_cursor(c);
        }
    }

    /// The pointer left this document for what is around it (a frame's engine).
    pub(crate) fn pointer_left(&mut self, x: f64, y: f64) {
        let _pg = js::scope(&self.js_engine);
        self.frame_pointer(x, y);
        let path = std::mem::take(&mut self.hover_path);
        self.pointer = None;
        let moved = self.boundary(&path, &[], (x, y));
        crate::dom::El::clear_hover_chain();
        if moved || css::with_page_links(self.document.as_ref(), &self.stylesheets).iter().any(|s| s.contains(":hover")) {
            self.relayout();
        }
    }

    /// An event of the person that is for a frame in an engine of its own: a press on it, the release of that press, keys while
    /// it has the focus. True: it was, and the page has no part in it but its focus.
    pub(super) fn frame_event(&mut self, e: &Event) -> bool {
        if !matches!(e, Event::Text(_)) {
            self.give_key(None);
        }
        if self.views.held.is_some_and(|h| h.1) || matches!(e, Event::MouseDown(..)) {
            self.views.held = None;
        }
        match e.clone() {
            Event::Scroll(dx, dy) if !self.wheel_quiet => {
                let Some((at, (id, _))) = self.pointer.and_then(|at| Some((at, self.remote_at(at.0, at.1)?))) else { return false };
                self.hand_wheel(id, at, (dx, dy));
                true
            }
            Event::MouseDown(x, y) => {
                self.views.held = self.hit_test_at(x, y).and_then(|(n, _)| self.frame_of(&n)).map(|id| (id, false));
                let Some((id, p)) = self.remote_at(x, y) else { return false };
                self.views.grab = Some(id);
                frames::with_post(|post| post.hub.clone()).use_it(frames::wid_of(id).unwrap_or(0));
                frames::remote(id, |r| r.given = Some(std::time::Instant::now()));
                // The frame's engine moves the focus there; here it goes to the `<iframe>`.
                frames_js::acted_in(id, e);
                self.give(id, Order::Event(frames_js::held())); // SR1949: the keys, then the press
                self.give(id, Order::Event(Event::MouseDown(p.0, p.1)));
                let el = frames::get(id).and_then(|c| c.container).zip(self.document.clone()).map(|(el, d)| d.node_at(html_core::NodeId(el)));
                self.sel_drag = None; // what the page has selected stays (Chromium, focus.txt)
                css::note_focus_modality(true);
                self.set_focus(el);
                true
            }
            Event::Middle(x, y, mods) => {
                let Some((id, p)) = self.remote_at(x, y) else { return false };
                frames::with_post(|post| post.hub.clone()).use_it(frames::wid_of(id).unwrap_or(0));
                frames::remote(id, |r| r.given = Some(std::time::Instant::now()));
                frames_js::acted_in(id, e);
                self.give(id, Order::Event(Event::Middle(p.0, p.1, mods)));
                true
            }
            Event::MouseUp(x, y) => {
                if let Some(h) = &mut self.views.held {
                    h.1 = true;
                }
                let Some(id) = self.views.grab.take() else { return false };
                if let Some(p) = self.local(id, x, y) {
                    self.give(id, Order::Event(Event::MouseUp(p.0, p.1)));
                }
                self.frame_pointer(x, y);
                true
            }
            Event::KeyDown(_) | Event::Text(_) => {
                let Some(id) = self.focused_node.as_ref().and_then(|n| frames::by_container(n.id().0)).filter(|id| frames::is_remote(*id)) else { return false };
                frames::with_post(|post| post.hub.clone()).use_it(frames::wid_of(id).unwrap_or(0));
                frames::remote(id, |r| r.given = Some(std::time::Instant::now()));
                frames_js::acted_in(id, e);
                match e {
                    Event::KeyDown(k) if crate::frame_tab::is_tab(k).is_some() && self.tab_is_stuck(id) => self.tab_on(id, crate::frame_tab::is_tab(k) == Some(true)),
                    Event::KeyDown(k) if crate::api::uievents::text_follows(k) => self.views.key = Some((id, k.clone())),
                    Event::Text(t) if self.views.key.as_ref().is_some_and(|k| k.0 == id) => self.give_key(Some(t.clone())),
                    Event::KeyDown(k) => self.hand_key(id, k.clone(), None),
                    _ => self.give(id, Order::Event(e.clone())),
                }
                true
            }
            _ => false,
        }
    }

    /// A press at the point begins in the text of the frame of this engine that is there, or of the page: until the next one a
    /// drag selects in that document, wherever the pointer goes (Chromium, focus.txt).
    pub(super) fn press_in(&mut self, x: f64, y: f64) {
        self.views.pressed = self.hit_test_at(x, y).and_then(|(n, _)| self.frame_of(&n));
    }

    /// The document that press was in.
    pub(super) fn pressed_document(&self) -> usize {
        self.views.pressed.and_then(frames::get).map_or(selection::PAGE, |c| c.document)
    }

    /// The text of that document at the point.
    pub(super) fn hit_text(&mut self, x: f64, y: f64) -> Option<selection::Hit> {
        self.ensure_painted();
        let Some(id) = self.views.pressed else {
            return selection::hit(self.layout_tree.as_ref()?, &render::text_boxes(), (self.scroll_x, self.scroll_y), x, y);
        };
        let p = self.local(id, x, y)?;
        let v = self.view(id)?;
        let text = v.text.borrow();
        selection::hit(&v.tree, &text, frame_scroll::offset(id), p.0, p.1)
    }

    /// The document of this engine that has the focus, and its boxes: what Ctrl+A selects and Ctrl+C copies. None: a frame in an
    /// engine of its own has it.
    pub(super) fn focused_document(&self) -> Option<(NodeRef, &layout::LayoutTree)> {
        let doc = self.document.as_ref()?;
        let inside = self.focused_node.as_ref().and_then(|n| frames::by_container(n.id().0).or_else(|| self.frame_of(n)));
        match inside {
            Some(id) if frames::is_remote(id) => None, // what the page has selected is not what the person looks at
            Some(id) => Some((doc.node_at(html_core::NodeId(frames::get(id)?.document)), &self.view(id)?.tree)),
            None => Some((doc.clone(), self.layout_tree.as_ref()?)),
        }
    }

    /// What a press on `n` that nothing in its frame can take the focus for moves it to: the `<iframe>` around it.
    pub(super) fn focus_of_press(&self, n: &NodeRef, to: Option<NodeRef>) -> Option<NodeRef> {
        to.or_else(|| Some(n.node_at(html_core::NodeId(frames::get(self.frame_of(n)?)?.container?))))
    }
}

/// Document `document` of a frame of this engine laid out by itself, its boxes named by the page's nodes, for script that asks
/// between two frames. None: no frame shows it.
pub(crate) fn lay_out(document: usize) -> Option<layout::LayoutTree> {
    let c = frames::get(frames::by_document(document)?)?;
    let (w, h) = frames::view_size(c.id).or_else(|| frames::replaced_size(&js::dom::node_ref(c.container?)).map(|s| (s.0 as u32, s.1 as u32))).unwrap_or((300, 150));
    let any = js::dom::node_ref(document);
    let (snap, map) = frames::snapshot(&any, document);
    let sheets: Vec<String> = snap.select("style").map(|l| l.map(|s| s.as_node().text_contents()).collect()).unwrap_or_default();
    let mut tree = layout::build_tree(&snap, w as f32, h as f32);
    render::css_image_ask_off(|| crate::fonts::webfont::css_net_off(|| css::apply_stylesheets(&mut tree, &sheets)));
    let page: HashMap<usize, usize> = map.iter().map(|&(a, b)| (b, a)).collect();
    for n in tree.node_map.values_mut() {
        *n = any.node_at(html_core::NodeId(page.get(&n.id().0).copied().unwrap_or(document)));
    }
    // That cascade set its own viewport and @font-face set: the page's come back.
    let (vw, vh) = js::page(|p| p.viewport);
    css::set_viewport(vw, vh);
    let top = js::dom::node_ref(selection::PAGE);
    let mut own: Vec<String> = js::dom::with_doc(|d| d.descendants(html_core::NodeId(selection::PAGE)).filter(|i| d.element(*i).is_some_and(|e| e.is_html("style"))).map(|i| d.text_content(i)).collect());
    own.extend(js::page(|p| p.external_css.clone()));
    let parsed: Vec<css_core::stylesheet::Stylesheet> = css::with_page_links(Some(&top), &own).iter().map(|s| css_core::stylesheet::parse_stylesheet(s)).collect();
    crate::fonts::webfont::apply_rules(&parsed, &crate::images::page_base());
    Some(tree)
}
