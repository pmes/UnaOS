// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-TAB (LEDGER SR1774): Tab goes into a page inside the page, through it, and on.
//!
//! CHARTER: Aether, engine.
//!
//! The order is Chromium's (evidence/wave36-seat/aetherrealm/focus.txt, focus2.txt): a frame is one place in the order of the
//! document around it, and its own order takes that place. A frame of this engine with nothing to stop at is a stop itself; one
//! in an engine of its own is passed by. Such an engine gets Tab as a step (`frame_scroll::Steps`) and answers "not used" when
//! it is past its end; who has the focus then is the page's to say, and the page alone does the next step.

use crate::dom::a11y::focus::{self, next, order, position};
use crate::dom::a11y::tree::Rendering;
use crate::dom::NodeRef;
use crate::frame_scroll::ANSWER_IN;
use crate::frames::{self, ContextId, TOP};
use crate::remote_frame::Order;
use crate::*;

enum Stop {
    At(NodeRef),
    /// The frame in an engine of its own, and its `<iframe>`.
    Into(ContextId, NodeRef),
    /// Past the end of this engine's page.
    Past,
}

impl AetherEngine {
    /// Whether Tab has more than one document to go through here, or may leave this one.
    pub(crate) fn tabs_through_frames(&self) -> bool {
        frame_identity::is_frame() || !frames::post_order().is_empty()
    }

    /// The next stop of context `id`'s document alone after `cur` (None: from its edge), without going round.
    fn next_in(&self, id: ContextId, cur: Option<&NodeRef>, backward: bool, round: bool) -> Option<NodeRef> {
        let page = self.document.as_ref()?;
        let (doc, r) = match id {
            TOP => (page.document_node(), Rendering::of(self)),
            _ => (page.node_at(html_core::NodeId(frames::get(id)?.document)), Rendering::of_tree(self.view(id).map(|v| &v.tree))),
        };
        let to = next(&doc, &r, cur, backward)?;
        let Some(cur) = cur.filter(|_| !round) else { return Some(to) };
        let place = |n: &NodeRef| order(&doc, &r).iter().position(|x| x == n).map(|p| (0, p));
        let (a, b) = match (place(cur), place(&to)) {
            (Some(a), Some(b)) => (a, b),
            // The one that has the focus is no stop: by the order in the document.
            _ => {
                let at = |n: &NodeRef| doc.descendants().position(|x| &x == n).map(|p| (1, p));
                (at(cur)?, at(&to)?)
            }
        };
        (if backward { b < a } else { b > a }).then_some(to)
    }

    fn stop_after(&self, mut id: ContextId, mut cur: Option<NodeRef>, backward: bool, round: bool) -> Stop {
        for _ in 0..10_000 {
            let Some(to) = self.next_in(id, cur.as_ref(), backward, round && id == TOP) else {
                if id == TOP {
                    return Stop::Past;
                }
                let c = frames::get(id);
                cur = c.as_ref().and_then(|c| Some(cur.as_ref().or(self.document.as_ref())?.node_at(html_core::NodeId(c.container?))));
                let (Some(up), true) = (c.and_then(|c| c.parent), cur.is_some()) else { return Stop::Past };
                id = up;
                continue;
            };
            let Some(child) = frames::by_container(to.id().0) else { return Stop::At(to) };
            if frames::is_remote(child) {
                return Stop::Into(child, to);
            }
            if self.next_in(child, None, backward, false).is_none() {
                return Stop::At(to);
            }
            (id, cur) = (child, None);
        }
        Stop::Past
    }

    /// Tab, or Shift+Tab, from where the focus is.
    pub(crate) fn tab_through(&mut self, backward: bool) -> Option<NodeRef> {
        let cur = position(self);
        let round = self.focused_node.is_none();
        // The window of a frame has the focus and nothing in it: on from its start.
        let whole = cur.as_ref().and_then(|c| frames::by_container(c.id().0)).filter(|&c| !backward && !round && !frames::is_remote(c) && self.next_in(c, None, false, false).is_some());
        let stop = match (whole, &cur) {
            (Some(c), _) => self.stop_after(c, None, backward, false),
            (None, Some(c)) => self.stop_after(self.frame_of(c).unwrap_or(TOP), cur.clone(), backward, round),
            (None, None) => self.stop_after(TOP, None, backward, round),
        };
        self.tab_to(stop, backward)
    }

    fn tab_to(&mut self, stop: Stop, backward: bool) -> Option<NodeRef> {
        match stop {
            Stop::At(n) => {
                focus::focus(self, Some(n.clone()), true);
                self.show_in_frame(&n);
                Some(n)
            }
            Stop::Into(id, el) => {
                focus::focus(self, Some(el.clone()), true);
                self.hand_tab(id, backward);
                Some(el)
            }
            // The page around this one goes on; this one's focus goes when that one's has moved.
            Stop::Past if frame_identity::is_frame() => {
                self.steps.past = true;
                self.document.as_ref().map(|d| d.document_node())
            }
            // It leaves the page; the next Tab comes in again at the other end (SR1296).
            Stop::Past => {
                self.focused_node.as_ref()?;
                focus::focus(self, None, true);
                focus::set_starting_point(None);
                self.document.as_ref().map(|d| d.document_node())
            }
        }
    }

    /// Tab came to this page from the one around it: to its first stop, or its last. False: it has none.
    pub(crate) fn take_tab(&mut self, n: u64, backward: bool) -> bool {
        let _pg = js::scope(&self.js_engine);
        (self.steps.now, self.steps.past) = (Some(n), false);
        let stop = self.stop_after(TOP, None, backward, false);
        self.tab_to(stop, backward);
        self.steps.now = None;
        !std::mem::take(&mut self.steps.past)
    }

    /// Frame `id` has used the last Tab it was given for nothing: on from its `<iframe>`, if that still has the focus.
    pub(super) fn tab_on(&mut self, id: ContextId, backward: bool) {
        let Some(el) = self.focused_node.clone().filter(|n| frames::by_container(n.id().0) == Some(id)) else { return };
        let stop = self.stop_after(self.frame_of(&el).unwrap_or(TOP), Some(el), backward, false);
        self.tab_to(stop, backward);
    }

    /// Whether frame `id` has had a Tab for a while and has not even looked at it: the person is not kept there.
    pub(super) fn tab_is_stuck(&self, id: ContextId) -> bool {
        self.steps.waiting.iter().any(|s| s.frame == id && s.is_tab() && s.when.elapsed() >= ANSWER_IN) && frames::remote(id, |r| r.behind()).unwrap_or(false)
    }

    fn hand_tab(&mut self, id: ContextId, backward: bool) {
        self.hand(id, frame_scroll::What::Key(if backward { "Shift+Tab" } else { "Tab" }.into()), |n, _| Order::Tab { n, backward });
    }

    /// Element `n` of a frame of this engine is scrolled into what its frame shows.
    fn show_in_frame(&mut self, n: &NodeRef) {
        let Some(id) = self.frame_of(n) else { return };
        let Some((y, h, shown)) = self.view(id).and_then(|v| Some((v.origin(n.id().0, (0.0, 0.0))?.1, v.height(n.id().0)?, v.size.1 as f64))) else { return };
        let (x, top) = frame_scroll::offset(id);
        let to = if y < top { y } else if y + h > top + shown { (y + h - shown).min(y) } else { return };
        frame_scroll::scroll_to(id, (x, to));
        self.show_scrolled();
    }
}

/// Whether key string `key` is Tab with nothing but Shift; and whether it goes back.
pub(crate) fn is_tab(key: &str) -> Option<bool> {
    let (m, k) = forms::edit::parse_key(key);
    (k == Some(forms::edit::Key::Tab) && !m.ctrl && !m.alt && !m.meta).then(|| m.shift || key.ends_with("ISO_Left_Tab"))
}
