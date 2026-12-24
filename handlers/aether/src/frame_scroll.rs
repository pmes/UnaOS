// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-SCROLL (LEDGER SR1772): the wheel and the scroll keys over a page inside the page.
//!
//! CHARTER: Aether, engine.
//!
//! The rule is one (Chromium 158, evidence/wave36-seat/aetherrealm/scroll.txt): a step goes to the innermost thing under it that
//! can move that way, and is spent there however little that moved; only a step that moves nothing in the frame goes on, whole,
//! to the page around it. A document of this engine has its offset here, and its kept box tree (`frame_view`) is painted at it. A
//! document in an engine of its own scrolls by itself and answers "not used" when it did not; the answer has no amounts, the
//! page keeps the step it handed over and does it itself, once, and only while it is still the person's.

use crate::dom::NodeRef;
use crate::frames::{self, ContextId, TOP};
use crate::remote_frame::Order;
use crate::*;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// A step that is not answered in this time is spent: the page moves only by what the person has just done.
pub const ANSWER_IN: Duration = Duration::from_millis(1000);
/// Most steps that wait for an answer, for all of a page's frames.
const WAITING: usize = 64;

/// Where the documents of this engine's frames are scrolled to.
#[derive(Default)]
pub(crate) struct Scrolls {
    at: HashMap<ContextId, At>,
    /// The frames to paint again for it (their boxes on the page not yet marked, the first so many are), and the documents that
    /// owe a `scroll` event.
    moved: Vec<ContextId>,
    marked: usize,
    events: Vec<usize>,
    /// The steps that engines did not use: the frame, that engine's name, the step's.
    unused: Vec<(ContextId, u64, u64)>,
    /// The texts that came for a copy step: the same, and the text (SR1888).
    pub(crate) copied: Vec<(ContextId, u64, u64, String)>,
}

struct At {
    document: usize,
    at: (f64, f64),
    /// How far it can go, as last laid out, and the DOM version that was.
    reach: Option<((f64, f64), u64)>,
}

fn entry(id: ContextId, f: impl FnOnce(&mut At) -> bool) -> bool {
    let (Some(document), version) = (frames::get(id).map(|c| c.document), js::page(|p| p.version)) else { return false };
    frames::scrolls(|s| {
        let a = s.at.entry(id).or_insert(At { document, at: (0.0, 0.0), reach: None });
        if a.document != document {
            *a = At { document, at: (0.0, 0.0), reach: None };
        }
        if a.reach.is_some_and(|r| r.1 != version) {
            a.reach = None; // the next layout clamps
        }
        let moved = f(a);
        if moved {
            s.moved.push(id);
            if !s.events.contains(&document) {
                s.events.push(document);
            }
        }
        moved
    })
}

/// How far the document of context `id` is scrolled.
pub fn offset(id: ContextId) -> (f64, f64) {
    let Some(document) = frames::get(id).map(|c| c.document) else { return (0.0, 0.0) };
    frames::scrolls(|s| s.at.get(&id).filter(|a| a.document == document).map_or((0.0, 0.0), |a| a.at))
}

/// Scrolls it there, or as near as it goes; before its layout is known it is the layout that clamps. True when it moved.
pub fn scroll_to(id: ContextId, to: (f64, f64)) -> bool {
    let fin = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
    entry(id, |a| {
        let max = a.reach.map_or((f64::MAX, f64::MAX), |r| r.0);
        let to = (fin(to.0).min(max.0), fin(to.1).min(max.1));
        std::mem::replace(&mut a.at, to) != to
    })
}

/// The document of context `id` is laid out: it can go as far as `reach`, and is no further.
fn laid(id: ContextId, reach: (f64, f64)) {
    let version = js::page(|p| p.version);
    entry(id, |a| {
        a.reach = Some((reach, version));
        let to = (a.at.0.min(reach.0), a.at.1.min(reach.1));
        std::mem::replace(&mut a.at, to) != to
    });
}

/// Context `id`'s box is painted again; its layout is as it was.
pub(crate) fn paint_again(id: ContextId) {
    frames::scrolls(|s| {
        if !s.moved.contains(&id) {
            s.moved.push(id);
        }
    });
}

fn reach(id: ContextId) -> (f64, f64) {
    frames::scrolls(|s| s.at.get(&id).and_then(|a| a.reach).map_or((0.0, 0.0), |r| r.0))
}

/// The frames that were scrolled since the last call.
pub(crate) fn take_moved() -> Vec<ContextId> {
    frames::scrolls(|s| {
        s.marked = 0;
        std::mem::take(&mut s.moved)
    })
}

pub(crate) fn take_events() -> Vec<usize> {
    frames::scrolls(|s| std::mem::take(&mut s.events))
}

pub(crate) fn sweep(live: &[ContextId]) {
    frames::scrolls(|s| s.at.retain(|id, _| live.contains(id)));
}

/// An engine says it did not use step `n`.
pub(crate) fn not_used(id: ContextId, engine: u64, n: u64) {
    frames::scrolls(|s| {
        if s.unused.len() < WAITING {
            s.unused.push((id, engine, n));
        }
    });
}

/// What the person did, as the page did not do it yet.
pub(super) enum What {
    Wheel { at: (f64, f64), by: (f64, f64) },
    Key(String),
    Copy,
}

pub(super) struct Step {
    pub(super) frame: ContextId,
    pub(super) engine: u64,
    pub(super) n: u64,
    pub(super) when: Instant,
    pub(super) what: What,
    /// The step of the engine around this one that it is.
    pub(super) up: Option<u64>,
}

impl Step {
    pub(super) fn is_tab(&self) -> bool {
        matches!(&self.what, What::Key(k) if frame_tab::is_tab(k).is_some())
    }
}

#[derive(Default)]
pub(crate) struct Steps {
    pub(super) waiting: Vec<Step>,
    last: u64,
    /// In a frame's engine, while it carries out a step: the step's name there, and whether it was handed on.
    pub(super) now: Option<u64>,
    handed: bool,
    /// `scrolling=no` on the `<iframe>` this engine shows its document in.
    fixed: bool,
    /// The key that is being carried out asked for a scroll that could go on to the page.
    asked: bool,
    /// The Tab that is being carried out went past the end of this engine's page (SR1774).
    pub(super) past: bool,
    /// What the person copied in a frame, for the shell and nobody else (SR1888).
    pub(super) copied: Option<String>,
}

impl AetherEngine {
    /// The document of context `id` is laid out on a copy (`map`: the page's node and the copy's): its boxes are where they were
    /// scrolled to, and so is it. Returns its offset.
    pub(super) fn frame_laid(&mut self, id: ContextId, tree: &mut layout::LayoutTree, map: &[(usize, usize)], size: (u32, u32)) -> (f64, f64) {
        let before: HashMap<usize, (f32, f32)> = self.view(id).map(|v| v.tree.scroll.iter().filter_map(|(t, o)| Some((v.tree.node_map.get(t)?.id().0, *o))).collect()).unwrap_or_default();
        if !before.is_empty() {
            let page: HashMap<usize, usize> = map.iter().map(|&(a, b)| (b, a)).collect();
            let at: Vec<_> = tree.node_map.iter().filter_map(|(t, n)| Some((*t, *before.get(page.get(&n.id().0)?)?))).collect();
            for (t, (x, y)) in at {
                layout_core::scroll::set_offset(tree, t, x, y);
            }
        }
        let root = tree.root_node;
        let height = tree.taffy.layout(root).map_or(0.0, |l| l.size.height);
        let width = layout_core::scroll::scroll_size(tree, root).0;
        laid(id, ((width as f64 - size.0 as f64).max(0.0), (height as f64 - size.1 as f64).max(0.0)));
        offset(id)
    }

    /// Whether the person may not scroll the document of `tree`: its root (else its body) says `overflow: hidden`, or its
    /// `<iframe>` `scrolling=no`. A script still may.
    fn locked(tree: &layout::LayoutTree, fixed: bool) -> bool {
        use layout_core::scroll::{overflow_of, CLIP, HIDDEN, VISIBLE};
        let of = |tag: &str| tree.node_map.iter().find(|(_, n)| n.as_element().is_some_and(|e| e.name.local.as_ref() == tag)).map_or(VISIBLE, |(t, _)| overflow_of(tree, *t)[1]);
        let v = match of("html") {
            VISIBLE => of("body"),
            v => v,
        };
        fixed || matches!(v, HIDDEN | CLIP)
    }

    fn fixed(id: ContextId) -> bool {
        let Some(el) = frames::get(id).and_then(|c| c.container) else { return false };
        js::dom::attr_value(el, "scrolling").is_some_and(|v| ["no", "off", "noscroll"].iter().any(|n| v.eq_ignore_ascii_case(n)))
    }

    /// Moves the boxes `chain` of context `id`'s document by a wheel's step (`key`: the one box a key's step moves, by itself).
    /// None: nothing moved and nothing keeps it.
    fn scroll_boxes(&mut self, id: ContextId, chain: &[taffy::prelude::NodeId], by: (f64, f64), key: Option<bool>) -> Option<()> {
        let mut owed = Vec::new();
        let spent = self.with_view(id, |v| {
            let holds = |v: &frame_view::View, c| v.tree.node_map.get(&c).is_some_and(|n| v.contain.contains(&n.id().0));
            let Some(page) = key else {
                let end = chain.iter().position(|&c| holds(v, c)).map_or(chain.len(), |i| i + 1);
                Self::scroll_panels(&mut v.tree, &chain[..end], by.0 as f32, by.1 as f32, &mut owed);
                return !owed.is_empty() || end < chain.len() || chain.last().is_some_and(|&c| holds(v, c));
            };
            for &c in chain {
                if !layout_core::scroll::user_scrollable(&v.tree, c).1 {
                    continue;
                }
                let d = if page { by.1.signum() * (layout_core::scroll::client_rect(&v.tree, c).3 as f64 * PAGE_FRACTION).floor().max(1.0) } else { by.1 };
                let (at, max) = (layout_core::scroll::offset(&v.tree, c).1, layout_core::scroll::max_scroll(&v.tree, c).1);
                if (d > 0.0 && at < max - 0.5) || (d < 0.0 && at > 0.5) {
                    Self::scroll_panels(&mut v.tree, &[c], 0.0, d as f32, &mut owed);
                    return true;
                }
                if holds(v, c) {
                    return true;
                }
            }
            false
        })?;
        if !owed.is_empty() {
            frames::scrolls(|s| {
                s.moved.push(id);
                s.events.extend(owed);
            });
        }
        spent.then_some(())
    }

    /// A step over (or, by a key, in) the document of context `id` of this engine: its boxes, itself, then the frame around it.
    /// True: spent there. False: it is the page's.
    fn step_in(&mut self, id: ContextId, start: Option<usize>, at: (f64, f64), by: (f64, f64), key: Option<bool>) -> bool {
        let (mut next, mut start) = (Some(id), start);
        while let Some(id) = next.filter(|&id| id != TOP) {
            let off = offset(id);
            let vs = (off.0 as i32 as f32, off.1 as i32 as f32);
            let at = self.local(id, at.0, at.1);
            let Some(v) = self.view(id) else { return false };
            let (locked, size, holds) = (Self::locked(&v.tree, Self::fixed(id)), v.size, v.root_contains());
            let chain = match (key, at) {
                (None, Some(p)) => layout_core::scroll::scrollers_at(&v.tree, (p.0 + off.0) as f32, (p.1 + off.1) as f32, vs),
                (Some(_), _) => start.and_then(|n| v.box_of(n)).map(|b| layout_core::scroll::scroll_chain(&v.tree, b)).unwrap_or_default(),
                _ => return false,
            };
            if self.scroll_boxes(id, &chain, by, key).is_some() {
                self.show_scrolled();
                return true;
            }
            let dy = if key == Some(true) { by.1.signum() * (size.1 as f64 * PAGE_FRACTION).floor().max(1.0) } else { by.1 };
            if !locked && scroll_to(id, (off.0 + by.0, off.1 + dy)) {
                self.show_scrolled();
                return true;
            }
            if !locked && holds && reach(id).1 > 0.0 {
                return true;
            }
            let c = frames::get(id);
            start = c.as_ref().and_then(|c| c.container);
            next = c.and_then(|c| c.parent);
        }
        false
    }

    /// The boxes of the frames that were scrolled are painted again.
    pub(super) fn show_scrolled(&mut self) {
        let Some(doc) = self.document.clone() else { return };
        let ids = frames::scrolls(|s| s.moved[std::mem::replace(&mut s.marked, s.moved.len())..].to_vec());
        for id in ids {
            if let Some(outer) = std::iter::once(id).chain(frames::ancestors(id)).filter_map(|c| frames::get(c)?.container).last() {
                self.damage_node(&doc.node_at(html_core::NodeId(outer)));
            }
        }
    }

    /// The default of a wheel step that no listener canceled (`quiet`: of a scroll that is no wheel). True: it was spent in a
    /// frame, or this is a frame whose document the person may not scroll.
    pub(super) fn frame_wheel(&mut self, dx: f64, dy: f64, quiet: bool) -> bool {
        if !frame_identity::is_frame() && self.views.none() {
            return false;
        }
        let Some((x, y)) = self.pointer else {
            // A key's; a script's is not `quiet`.
            return quiet && frame_identity::is_frame() && self.layout_tree.as_ref().is_some_and(|t| Self::locked(t, self.steps.fixed));
        };
        if let Some(id) = self.hit_test_at(x, y).and_then(|(n, _)| self.frame_of(&n)) {
            return self.step_in(id, None, (x, y), (dx, dy), None);
        }
        if !frame_identity::is_frame() {
            return false;
        }
        // The page's own way of passing on what a box left over is not a frame's: moved, it is spent.
        let vs = (self.scroll_x as i32 as f32, self.scroll_y as i32 as f32);
        if let Some(tree) = self.layout_tree.as_mut() {
            let chain = layout_core::scroll::scrollers_at(tree, (x + self.scroll_x) as f32, (y + self.scroll_y) as f32, vs);
            let n = self.scroll_events.len();
            Self::scroll_panels(tree, &chain, dx as f32, dy as f32, &mut self.scroll_events);
            if self.scroll_events.len() > n {
                layout::remember_scroll(tree);
                self.damage_rects.push((0, 0, self.width, self.height));
                self.needs_repaint = true;
                return true;
            }
        }
        self.layout_tree.as_ref().is_some_and(|t| Self::locked(t, self.steps.fixed))
    }

    /// The default of a scroll key: `dy`, or a page's worth of whatever takes it. True: spent in the frame that has the focus.
    pub(super) fn frame_key(&mut self, dy: f64, page: bool, space: bool) -> bool {
        (self.steps.asked, self.wheel_quiet) = (!space, false);
        let dy = dy.clamp(-1e7, 1e7);
        let Some(n) = self.focused_node.clone() else { return false };
        let (id, start) = match self.frame_of(&n) {
            Some(id) => (id, Some(n.id().0)),
            None => match frames::by_container(n.id().0).filter(|id| !frames::is_remote(*id)) {
                Some(id) => (id, None),
                None => return false,
            },
        };
        // Space is never passed on.
        self.step_in(id, start, (0.0, 0.0), (0.0, dy), Some(page)) || space
    }

    /// The element of the page a key's scroll starts from: the `<iframe>` around the focused one when that is in a frame.
    pub(super) fn scroll_start(&self, n: NodeRef) -> NodeRef {
        self.frame_box_of(&n).unwrap_or(n)
    }

    /// Whether a `scroll` event is still to come of what moved.
    pub(crate) fn owes_scroll(&self) -> bool {
        !self.scroll_events.is_empty()
    }

    /// A frame's page that got shorter, or whose frame got bigger, is not left scrolled past its end.
    pub(super) fn clamp_frame_page(&mut self) {
        let end = self.layout_tree.as_ref().and_then(|t| t.taffy.layout(t.root_node).ok()).map_or(0.0, |l| (l.size.height as f64 - self.height as f64).max(0.0));
        if frame_identity::is_frame() && self.scroll_y > end {
            let pointer = self.pointer.take(); // as a script's: no wheel, and no box takes it
            self.handle_event(api::events::Event::Scroll(0.0, end - self.scroll_y));
            self.pointer = pointer;
        }
    }

    /// Hands a step to the engine of frame `id`, and keeps it.
    pub(super) fn hand(&mut self, id: ContextId, what: What, order: impl FnOnce(u64, bool) -> Order) {
        self.steps.last += 1;
        self.steps.handed = true;
        let (n, fixed) = (self.steps.last, Self::fixed(id));
        let Some(engine) = frames::remote(id, |r| {
            r.order(order(n, fixed));
            r.engine
        }) else { return };
        let now = Instant::now();
        self.steps.waiting.retain(|s| now.duration_since(s.when) < ANSWER_IN);
        if self.steps.waiting.len() < WAITING {
            self.steps.waiting.push(Step { frame: id, engine, n, when: now, what, up: self.steps.now });
        }
    }

    /// A wheel step at the pointer, when that is over a frame in an engine of its own.
    pub(super) fn hand_wheel(&mut self, id: ContextId, at: (f64, f64), by: (f64, f64)) {
        self.hand(id, What::Wheel { at, by }, |n, fixed| Order::Wheel { n, by, fixed });
    }

    pub(super) fn hand_key(&mut self, id: ContextId, key: String, text: Option<String>) {
        self.hand(id, What::Key(key.clone()), |n, fixed| Order::Key { n, key, text, fixed });
    }

    /// What moved, as a number that is another one after anything did.
    fn scrolled_so_far(&self) -> (f64, usize, usize) {
        (self.scroll_y, self.scroll_events.len(), frames::scrolls(|s| s.moved.len() + s.events.len()))
    }

    /// Carries out step `n` of the engine around this one. False: nothing here used it.
    pub(crate) fn take_step(&mut self, n: u64, fixed: bool, wheel: Option<(f64, f64)>, key: Option<(String, Option<String>)>) -> bool {
        let _pg = js::scope(&self.js_engine);
        (self.steps.now, self.steps.handed, self.steps.fixed, self.steps.asked) = (Some(n), false, fixed, wheel.is_some());
        self.steps.past = false;
        let before = self.scrolled_so_far();
        let mut spent = false;
        if let Some((dx, dy)) = wheel {
            // A listener's word first; a frame in an engine of its own in this one hears its own.
            let deeper = self.pointer.and_then(|(x, y)| self.remote_at(x, y)).is_some();
            spent = !deeper && self.wheel_canceled(dx, dy);
            if !spent {
                self.wheel_quiet = !deeper;
                self.handle_event(api::events::Event::Scroll(dx, dy));
                self.wheel_quiet = false;
            }
        }
        if let Some((key, text)) = key {
            self.handle_event(api::events::Event::KeyDown(key));
            text.into_iter().for_each(|t| self.handle_event(api::events::Event::Text(t)));
        }
        self.steps.now = None;
        if std::mem::take(&mut self.steps.past) {
            return false;
        }
        spent || self.steps.handed || !self.steps.asked || self.scrolled_so_far() != before || self.held_here(wheel.is_some())
    }

    /// Whether `overscroll-behavior` keeps a step that moved nothing: of a box under the pointer (with the focus), or the root's.
    fn held_here(&self, wheel: bool) -> bool {
        let Some(tree) = self.layout_tree.as_ref() else { return false };
        let chain = match (wheel, self.pointer) {
            (true, Some((x, y))) => layout_core::scroll::scrollers_at(tree, (x + self.scroll_x) as f32, (y + self.scroll_y) as f32, (self.scroll_x as i32 as f32, self.scroll_y as i32 as f32)),
            (false, _) => self.focused_node.as_ref().and_then(|n| self.box_id(n)).map(|(t, id)| layout_core::scroll::scroll_chain(t, id)).unwrap_or_default(),
            _ => Vec::new(),
        };
        if chain.iter().any(|&c| Self::overscroll_contained(tree, c, true)) {
            return true;
        }
        let tall = tree.taffy.layout(tree.root_node).is_ok_and(|l| l.size.height as f64 > self.height as f64);
        let root = tree.node_map.iter().find(|(_, n)| n.as_element().is_some_and(|e| e.name.local.as_ref() == "html")).map(|(t, _)| *t);
        tall && !Self::locked(tree, self.steps.fixed) && root.is_some_and(|t| Self::overscroll_contained(tree, t, true))
    }

    /// The answers that came: each unused step is done here, as it was handed over, once.
    pub(super) fn unused_steps(&mut self) {
        self.copied_texts();
        for (frame, engine, n) in frames::scrolls(|s| std::mem::take(&mut s.unused)) {
            let Some(i) = self.steps.waiting.iter().position(|s| (s.frame, s.engine, s.n) == (frame, engine, n)) else { continue };
            let s = self.steps.waiting.remove(i);
            if s.when.elapsed() >= ANSWER_IN || !frames::is_remote(frame) {
                continue;
            }
            if let (What::Key(k), true) = (&s.what, s.is_tab()) {
                self.tab_on(frame, frame_tab::is_tab(k) == Some(true));
                if let Some(up) = s.up.filter(|_| std::mem::take(&mut self.steps.past)) {
                    frames::with_post(|p| p.send(p.me, p.me, frame_mail::Mail::NotUsed(up)));
                }
                continue;
            }
            let (before, wheel) = (self.scrolled_so_far(), matches!(s.what, What::Wheel { .. }));
            match s.what {
                What::Wheel { at, by } => {
                    let pointer = self.pointer.replace(at);
                    self.scroll_without_wheel(by.0, by.1);
                    self.pointer = pointer;
                }
                What::Key(k) => {
                    let there = self.focused_node.as_ref().map(|n| n.id().0);
                    // Space is never passed on.
                    if there != frames::get(frame).and_then(|c| c.container) || forms::edit::parse_key(&k).1 == Some(forms::edit::Key::Space) {
                        continue;
                    }
                    self.key_scroll(&k);
                }
                What::Copy => {}
            }
            if let Some(up) = s.up.filter(|_| self.scrolled_so_far() == before && !self.held_here(wheel)) {
                frames::with_post(|p| p.send(p.me, p.me, frame_mail::Mail::NotUsed(up)));
            }
        }
    }
}

/// The nodes of the document under `root` whose `overscroll-behavior-y` keeps a scroll in.
pub(crate) fn contains(root: usize, sheets: &[String], size: (u32, u32)) -> HashSet<usize> {
    let said = |s: &str| s.contains("overscroll-behavior");
    let styled = js::dom::with_doc(|d| d.descendants(html_core::NodeId(root)).any(|n| d.element(n).and_then(|e| e.attr("style")).is_some_and(said)));
    if !styled && !sheets.iter().any(|s| said(s)) {
        return HashSet::new();
    }
    let all = js::dom::with_doc(|d| css::author_declarations(d, html_core::NodeId(root), sheets, size.0 as f32, size.1 as f32));
    all.into_iter()
        .filter(|(_, l)| {
            let last = l.iter().rev().find(|d| d.name.eq_ignore_ascii_case("overscroll-behavior") || d.name.eq_ignore_ascii_case("overscroll-behavior-y"));
            // The shorthand is x, then y.
            last.and_then(|d| d.value.iter().rev().find(|v| !v.is_whitespace())).is_some_and(|v| {
                matches!(v.token(), Some(css_core::tokenizer::Token::Ident(v)) if v.eq_ignore_ascii_case("contain") || v.eq_ignore_ascii_case("none"))
            })
        })
        .map(|(id, _)| id.0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(e: &mut AetherEngine) {
        for _ in 0..6 {
            crate::event_loop::settle(e.js_engine.as_mut().unwrap(), 50);
            e.tick();
            e.render_frame();
        }
    }

    /// What an engine answers is held against what it was given: only a step that was handed to it, once, in its time, while its
    /// frame is there; and the page then does its own copy of the step.
    #[test]
    fn frame_scroll_answers_are_checked() {
        let mut e = AetherEngine::new();
        e.handle_event(api::events::Event::Resize(400, 300));
        e.load_html("http://steps.test/", "<body style='margin:0'><iframe id=i sandbox='allow-scripts' style='display:block;border:0;width:200px;height:100px' srcdoc='<p>x</p>'></iframe><div style='height:3000px'></div>", true);
        settle(&mut e);
        let _pg = js::scope(&e.js_engine);
        let id = frames::post_order()[0];
        let engine = frames::remote(id, |r| r.engine).expect("an engine of its own");
        // A step as it is when it was handed over, with nobody to answer it but this test.
        let hand = |e: &mut AetherEngine, ago: u64| {
            e.steps.last += 1;
            let n = 1_000_000 + e.steps.last;
            let when = Instant::now().checked_sub(Duration::from_millis(ago)).unwrap();
            e.steps.waiting.push(Step { frame: id, engine, n, when, what: What::Wheel { at: (50.0, 50.0), by: (0.0, 10.0) }, up: None });
            n
        };
        let mut answer = |e: &mut AetherEngine, engine: u64, n: u64| {
            not_used(id, engine, n);
            e.unused_steps();
            e.scroll_y
        };
        assert_eq!(answer(&mut e, engine, 5_000_000), 0.0, "a step that was never handed over");
        let n = hand(&mut e, 0);
        assert_eq!(answer(&mut e, engine + 1, n), 0.0, "the word of another engine");
        assert_eq!(answer(&mut e, engine, n), 10.0, "the step, as the page kept it");
        assert_eq!(answer(&mut e, engine, n), 10.0, "a second answer");
        let n = hand(&mut e, 1500);
        assert_eq!(answer(&mut e, engine, n), 10.0, "an answer long after");
        // As many answers as it likes make one step of one step.
        let n = hand(&mut e, 0);
        (0..1000).for_each(|_| not_used(id, engine, n));
        assert_eq!(answer(&mut e, engine, n), 20.0);
        let n = hand(&mut e, 0);
        e.js_engine.as_mut().unwrap().eval_string("i.remove()").unwrap();
        settle(&mut e);
        assert_eq!(answer(&mut e, engine, n), 20.0, "a frame that is gone");
    }
}
