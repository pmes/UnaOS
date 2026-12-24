// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-SELECT (LEDGER SR1888): Ctrl+A and Ctrl+C in a frame that has an engine of its own.
//!
//! CHARTER: Aether, engine.
//!
//! Such a frame selects by the events it gets. Copying is asked of it: the shell's copy, which is a real key or a menu, is handed
//! to the engine that has the focus as a numbered step, and the engine answers with the step's number and the text its document
//! has selected. The answer counts only for the one copy that is outstanding, from the engine it was handed to, once, within a
//! second; it is kept for the shell, and no script of any document can ask for a copy or see what came. Plain text, at most
//! [`MOST`] bytes: of more, nothing is copied.

use crate::frame_mail::Mail;
use crate::frame_scroll::{What, ANSWER_IN};
use crate::frames::{self, ContextId};
use crate::remote_frame::Order;
use crate::*;

/// Most text a frame's copy may be.
pub const MOST: usize = 1 << 20;
/// Most answers that wait to be looked at.
const WAITING: usize = 4;

/// The engine of frame `id` answers copy step `n`.
pub(crate) fn arrived(id: ContextId, engine: u64, n: u64, text: String) {
    if text.len() <= MOST {
        frames::scrolls(|s| {
            if s.copied.len() < WAITING {
                s.copied.push((id, engine, n, text));
            }
        });
    }
}

impl AetherEngine {
    /// The frame in an engine of its own that has the focus.
    fn focused_engine(&self) -> Option<ContextId> {
        self.focused_node.as_ref().and_then(|n| frames::by_container(n.id().0)).filter(|id| frames::is_remote(*id))
    }

    /// The text field of this engine that has the focus.
    fn focused_field(&self) -> Option<dom::NodeRef> {
        self.focused_node.clone().filter(|n| self.pdf.is_none() && forms::is_text_field(n) && !forms::is_disabled(n))
    }

    /// Ctrl+A, when the focus is in such a frame: it is that one's. In a text field here: all of the field's (SR1891).
    pub(super) fn select_all_in_frame(&mut self) -> bool {
        if let Some(n) = self.focused_field() {
            let value = forms::control_value(&n);
            js::controls::set_typing_selection(n.id().0, &value, 0, value.len());
            (self.edit.anchor, self.edit.caret) = (0, value.len());
            self.after_edit(&n, false);
            return true;
        }
        self.focused_engine().is_some_and(|id| frames::remote(id, |r| r.order(Order::SelectAll)).is_some())
    }

    /// Ctrl+C, when the focus is in such a frame: it is asked, and an answer to the copy before this one comes too late.
    pub(super) fn copy_in_frame(&mut self) -> bool {
        self.steps.copied = None;
        self.steps.waiting.retain(|s| !matches!(s.what, What::Copy));
        let Some(id) = self.focused_engine() else { return false };
        self.hand(id, What::Copy, |n, _| Order::Copy { n });
        true
    }

    /// The element a `paste` or a `copy` is for: the one with the focus, else the one the caret or the selection is in, else the body.
    fn clipboard_target(&self) -> Option<usize> {
        let focused = self.focused_node.as_ref().map(|n| js::window::frames::key_target(n.id().0));
        let (doc, _) = self.focused_document()?;
        let at = || {
            let mut n = selection::get_of(doc.id().0)?.focus.node;
            while js::dom::kind(n) != js::dom::NK::Element {
                n = js::dom::parent_of(n)?;
            }
            Some(n)
        };
        focused.or_else(at).or_else(|| js::dom::body_of(doc.id().0)).or_else(|| js::dom::document_element_of(doc.id().0))
    }

    /// The page hears of the person's paste or copy. Whether nothing canceled it, and what `clipboardData` held at the end.
    fn clipboard_event(&mut self, ty: &str, text: Option<&str>) -> (bool, String) {
        let (Some(t), Some(js_engine)) = (self.clipboard_target(), &mut self.js_engine) else { return (true, String::new()) };
        js_engine.set_viewport(self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
        let r = js::clip_event::fire(&mut js_engine.vm, t, ty, text);
        if js::take_mutated() {
            self.relayout();
        }
        r
    }

    /// The person pasted `text`: whether it goes into the field that has the focus here. A frame in an engine of its own that has the
    /// focus gets it, and nobody else hears; one without the focus never does.
    pub(super) fn paste_goes_in(&mut self, text: &str) -> bool {
        if text.len() > MOST {
            crate::js::host::console_out(1, "Aether does not paste more than 1 MB of text.");
            return false;
        }
        if let Some(id) = self.focused_engine() {
            frames::remote(id, |r| r.order(Order::Paste(text.to_string())));
            return false;
        }
        self.pdf.is_some() || self.clipboard_event("paste", Some(text)).0
    }

    /// What the person's copy puts on the clipboard here: the page's own text if it canceled `copy` and set one, else the selection.
    pub(super) fn text_to_copy(&mut self) -> Option<String> {
        // AETHER-COPY-FIELD (SR1891): in a text field it is what is selected there, and never what the page has selected beside it;
        // a password is not copied and the page does not hear that it was tried.
        let field = self.focused_field();
        if field.as_ref().is_some_and(|n| forms::input_type(n) == "password" && !Self::is_textarea(n)) {
            return None;
        }
        let (go, set) = if self.pdf.is_some() { (true, String::new()) } else { self.clipboard_event("copy", None) };
        let text = match (go, field) {
            (false, _) => set,
            (true, Some(n)) => {
                let value = forms::control_value(&n);
                let (a, b) = js::controls::typing_selection(n.id().0, &value);
                value.get(a.min(b)..a.max(b)).unwrap_or_default().to_string()
            }
            (true, None) => self.selected_text(),
        };
        (!text.is_empty() && (go || text.len() <= MOST)).then_some(text)
    }

    /// Carries out copy step `n` of the engine around this one.
    pub(crate) fn copy_step(&mut self, n: u64) {
        let _pg = js::scope(&self.js_engine);
        self.steps.now = Some(n);
        let deeper = self.copy_in_frame();
        self.steps.now = None;
        if let Some(text) = (!deeper).then(|| self.text_to_copy()).flatten().filter(|t| t.len() <= MOST) {
            frames::with_post(|p| p.send(p.me, p.me, Mail::Copied(n, text)));
        }
    }

    /// The answers that came: the text of the one copy that is outstanding is the shell's, or goes on to the engine around this one.
    pub(super) fn copied_texts(&mut self) {
        for (frame, engine, n, text) in frames::scrolls(|s| std::mem::take(&mut s.copied)) {
            let Some(i) = self.steps.waiting.iter().position(|s| (s.frame, s.engine, s.n) == (frame, engine, n) && matches!(s.what, What::Copy)) else { continue };
            let s = self.steps.waiting.remove(i);
            if s.when.elapsed() >= ANSWER_IN || !frames::is_remote(frame) {
                continue;
            }
            match s.up {
                Some(up) => frames::with_post(|p| p.send(p.me, p.me, Mail::Copied(up, text))),
                None => self.steps.copied = Some(text),
            }
        }
    }

    /// Whether this page is the one the person sees: one behind another tab writes nothing to the clipboard (SR1889).
    pub fn set_shown(&mut self, shown: bool) {
        let _pg = js::scope(&self.js_engine);
        js::page(|p| p.behind = !shown);
    }

    /// The text a frame answered the person's last copy with, for the shell's clipboard; once.
    pub fn take_copied(&mut self) -> Option<bandy::SMessage> {
        self.steps.copied.take().map(bandy::SMessage::BrowserClipboardSet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_scroll::Step;
    use std::time::{Duration, Instant};

    /// An answer is held against the copy that is outstanding: its number, its engine, its second, its size; and it is taken once.
    #[test]
    fn frame_copy_answers_are_checked() {
        let mut e = AetherEngine::new();
        e.load_html("http://copies.test/", "<iframe id=i sandbox='allow-scripts' srcdoc='<p>x</p>'></iframe>", true);
        for _ in 0..6 {
            crate::event_loop::settle(e.js_engine.as_mut().unwrap(), 50);
            e.tick();
            e.render_frame();
        }
        let _pg = js::scope(&e.js_engine);
        let id = frames::post_order()[0];
        let engine = frames::remote(id, |r| r.engine).expect("an engine of its own");
        // A copy as it is when it was handed over, with nobody to answer it but this test.
        let hand = |e: &mut AetherEngine, n: u64, ago: u64, what: What| {
            let when = Instant::now().checked_sub(Duration::from_millis(ago)).unwrap();
            e.steps.waiting.push(Step { frame: id, engine, n, when, what, up: None });
        };
        let answer = |e: &mut AetherEngine, engine: u64, n: u64, text: &str| {
            arrived(id, engine, n, text.into());
            e.copied_texts();
            match e.take_copied() {
                Some(bandy::SMessage::BrowserClipboardSet(t)) => t.len(),
                _ => 0,
            }
        };
        assert_eq!(answer(&mut e, engine, 1_000_000, "abc"), 0, "a copy that nobody asked for");
        hand(&mut e, 1_000_001, 0, What::Copy);
        assert_eq!(answer(&mut e, engine + 1, 1_000_001, "abc"), 0, "the word of another engine");
        assert_eq!(answer(&mut e, engine, 1_000_000, "abc"), 0, "another number, while that copy is outstanding");
        assert_eq!(answer(&mut e, engine, 1_000_001, "abc"), 3, "the answer");
        assert_eq!(answer(&mut e, engine, 1_000_001, "abc"), 0, "a second one");
        hand(&mut e, 1_000_002, 1500, What::Copy);
        assert_eq!(answer(&mut e, engine, 1_000_002, "abc"), 0, "one long after");
        hand(&mut e, 1_000_003, 0, What::Key("Down".into()));
        assert_eq!(answer(&mut e, engine, 1_000_003, "abc"), 0, "for a step that was no copy");
        hand(&mut e, 1_000_004, 0, What::Copy);
        assert_eq!(answer(&mut e, engine, 1_000_004, &"x".repeat(MOST + 1)), 0, "one byte over");
        assert_eq!(answer(&mut e, engine, 1_000_004, &"x".repeat(MOST)), MOST, "at the cap");
        // The next copy forgets the one before it, and what came for it.
        hand(&mut e, 1_000_005, 0, What::Copy);
        e.focused_node = None;
        assert!(e.copy_selection().is_none());
        assert_eq!(answer(&mut e, engine, 1_000_005, "abc"), 0, "only the last copy is outstanding");
    }
}
