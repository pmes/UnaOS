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

    /// Ctrl+A, when the focus is in such a frame: it is that one's.
    pub(super) fn select_all_in_frame(&mut self) -> bool {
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

    /// Carries out copy step `n` of the engine around this one.
    pub(crate) fn copy_step(&mut self, n: u64) {
        let _pg = js::scope(&self.js_engine);
        self.steps.now = Some(n);
        let deeper = self.copy_in_frame();
        self.steps.now = None;
        let text = if deeper { String::new() } else { self.selected_text() };
        if !text.is_empty() && text.len() <= MOST {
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
