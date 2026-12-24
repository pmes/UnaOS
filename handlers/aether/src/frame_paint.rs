// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! How a page paints the pages inside it (`lib.rs`'s, moved out of it for SR1743).

use crate::*;

/// AETHER-FRAME-LIVE-VALUE (SR1740): the focus as a nested document shows it: the document, the element, whether a pointer
/// moved it there, and a text control's caret, anchor, affinity and blink phase.
pub(super) type FrameFocus = (usize, usize, bool, Option<(usize, usize, bool, bool)>);

impl AetherEngine {
    /// The content-box size of `node`'s layout box in the current layout.
    pub(super) fn content_size_of(&self, node: &crate::dom::NodeRef) -> Option<(f32, f32)> {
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
    /// when neither the DOM nor the layout changed since the last paint; when only the focus inside a frame did (a caret
    /// moved or blinked), the documents it left and entered are painted again, with those around them (SR1740).
    pub(super) fn paint_frames(&mut self) {
        let (order, moved) = (frames::post_order(), frame_scroll::take_moved());
        self.sweep_views();
        if order.is_empty() {
            if self.frames_painted.take().is_some() {
                frames::clear_surfaces();
            }
            return;
        }
        let key = (crate::js::page(|p| p.version), self.layout_epoch);
        let focus = self.frame_focus();
        let as_before = self.frames_painted == Some((key, focus));
        if as_before && moved.is_empty() {
            return;
        }
        let Some(doc) = self.document.clone() else { return };
        let only: Option<Vec<frames::ContextId>> = self.frames_painted.filter(|p| p.0 == key).map(|p| {
            [p.1, focus].into_iter().flatten().filter_map(|f| frames::by_document(f.0)).chain(moved.iter().copied()).flat_map(|c| std::iter::once(c).chain(frames::ancestors(c))).collect()
        });
        if only.is_none() {
            frames::clear_surfaces();
        }
        for id in order {
            if only.as_ref().is_some_and(|o| !o.contains(&id)) {
                continue;
            }
            let Some(bc) = frames::get(id) else { continue };
            let Some(container) = bc.container else { continue };
            let cnode = doc.node_at(html_core::NodeId(container));
            let laid = if bc.parent == Some(frames::TOP) { self.content_size_of(&cnode) } else { None };
            let (w, h) = laid
                .filter(|&(w, h)| w >= 1.0 && h >= 1.0)
                .or_else(|| frames::replaced_size(&cnode))
                .unwrap_or((300.0, 150.0));
            let (w, h) = ((w.round() as u32).clamp(1, 4096), (h.round() as u32).clamp(1, 4096));
            // SR1743: a document in an engine of its own paints itself; here is the picture that came last.
            if let Some(picture) = frames::remote(id, |r| {
                r.resize((w, h));
                r.picture.clone()
            }) {
                picture.into_iter().for_each(|p| frames::set_child_surface(&cnode, p));
                continue;
            }
            // A scroll changes no layout: what is kept is painted at the new place (SR1772).
            if let Some(p) = Some(()).filter(|_| as_before).and_then(|_| self.paint_view(id, (w, h))) {
                frames::set_child_surface(&cnode, p);
                continue;
            }
            let (snap, map) = frames::snapshot(&doc, bc.document);
            let painting = frames::alias_surfaces(&doc, &snap, &map);
            let mut sheets: Vec<String> = Vec::new();
            if let Ok(styles) = snap.select("style") {
                for st in styles {
                    sheets.push(st.as_node().text_contents());
                }
            }
            let mut lt = layout::build_tree(&snap, w as f32, h as f32);
            render::css_image_ask_off(|| crate::fonts::webfont::css_net_off(|| css::apply_stylesheets(&mut lt, &sheets))); // AETHERFONTFACECSSINSERTEDNET (SR1249): a nested frame's snapshot cascade never fetches a font; AETHERLISTSTYLECONTENTIMAGE (SR1258): nor asks a generated image
            let at = self.frame_laid(id, &mut lt, &map, (w, h));
            let mut pixels = vec![255u8; (w as usize) * (h as usize) * 4];
            render::css_image_ask_off(|| render::render_frame(&lt, &mut pixels, w, h, at.0, at.1, &[(0, 0, w, h)])); // AETHERCSSIMAGELATEFETCH (SR1257): a nested frame's paint never asks for a missed css image
            drop(painting);
            self.keep_view(id, lt, &map, &doc, bc.document, (w, h), &sheets);
            // What is selected is named by the page's nodes, and so are the kept boxes (SR1886).
            let marked = selection::get_of(bc.document).filter(|s| !s.is_collapsed()).and_then(|_| self.paint_kept(id));
            frames::set_child_surface(&cnode, marked.unwrap_or_else(|| frames::ChildSurface { width: w, height: h, pixels: std::rc::Rc::new(pixels) }));
        }
        // The nested cascades set their own viewport and @font-face set: the page's come back.
        crate::css::set_viewport(self.width as f32, self.height as f32);
        let parsed: Vec<css_core::stylesheet::Stylesheet> = css::with_page_links(self.document.as_ref(), &self.stylesheets).iter().map(|s| css_core::stylesheet::parse_stylesheet(s)).collect();
        crate::fonts::webfont::apply_rules(&parsed, &crate::images::page_base());
        self.frames_painted = Some((key, focus));
    }

    /// AETHER-FRAME-REALM (SR1743): the pictures that came from frames in engines of their own since the last frame: each
    /// changes the box of its `<iframe>` and nothing else of the page.
    pub(super) fn frame_pictures(&mut self) {
        let Some(doc) = self.document.clone() else { return };
        let new = frames::new_pictures();
        self.frame_cursor();
        self.unused_steps();
        self.show_scrolled();
        for id in new {
            let above: Vec<_> = std::iter::once(id).chain(frames::ancestors(id)).filter_map(|c| frames::get(c)?.container).collect();
            let (Some(own), Some(outer)) = (above.first(), above.last()) else { continue };
            if above.len() == 1 {
                if let Some(p) = frames::remote(id, |r| r.picture.clone()).flatten() {
                    frames::set_child_surface(&doc.node_at(html_core::NodeId(*own)), p);
                }
            } else {
                self.frames_painted = None; // the frames around it hold a copy
            }
            self.damage_node(&doc.node_at(html_core::NodeId(*outer)));
            self.needs_repaint = true;
        }
    }

    /// The focus, when it is inside a nested document.
    pub(super) fn frame_focus(&self) -> Option<FrameFocus> {
        let el = js::page(|p| p.focused)?;
        let doc = js::dom::root_document(el);
        frames::by_document(doc).filter(|&c| c != frames::TOP)?;
        Some((doc, el, css::pointer_focus(), self.focus_paint().map(|f| (f.caret, f.anchor, f.upstream, f.caret_visible))))
    }

    /// The `<iframe>` of the page whose box shows `node` of a nested document, however deep.
    pub(super) fn frame_box_of(&self, node: &crate::dom::NodeRef) -> Option<crate::dom::NodeRef> {
        let c = frames::by_document(js::dom::root_document(node.id().0)).filter(|_| self.focus_of_page(node))?;
        let outer = std::iter::once(c).chain(frames::ancestors(c)).filter_map(frames::get).filter_map(|c| c.container).last()?;
        Some(node.node_at(html_core::NodeId(outer)))
    }
}
