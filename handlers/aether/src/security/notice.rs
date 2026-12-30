// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-ADDRESS-NOTICE (LEDGER SR1948): the person is told that a page was refused something of his own (address.rs, SR1894).
//!
//! CHARTER: Aether, the web platform's security model.
//!
//! Not asked, only told: a page that is broken by the refusal is otherwise broken in silence. Each document has a record of its own,
//! which goes with its requests to whatever thread refuses them, and which the frames in it share. It holds two bits, set and never
//! taken back; no script has a road to them, and to set one that is set is the same work as to set it.
//!
//! There is no word of the page in what is said: a page chooses its names, and would write into the browser's own line with one.

use super::address::Space;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long the line shows it.
const SHOWN_FOR: Duration = Duration::from_secs(8);

/// A window was asked for that nobody's click or key allowed (SR1949).
const WINDOW: &str = "This page tried to open a window. Aether did not let it.";

/// What a document, and the frames in it, were refused of the person's own.
#[derive(Clone, Debug, Default)]
pub struct Refused(Arc<AtomicU8>);

impl Refused {
    pub(super) fn note(&self, s: Space) {
        self.0.fetch_or(if s == Space::Computer { 1 } else { 2 }, Ordering::Relaxed);
    }

    /// The sentence for the person. All of the wording is here.
    pub fn sentence(&self) -> Option<&'static str> {
        match self.0.load(Ordering::Relaxed) {
            0 => None,
            1 => Some("This page tried to reach a program on this computer. Aether did not let it."),
            2 => Some("This page tried to reach a device on your home network. Aether did not let it."),
            _ => Some("This page tried to reach this computer and your home network. Aether did not let it."),
        }
    }
}

/// The line of one document: once, for [`SHOWN_FOR`], from when it is first looked for in front.
#[derive(Debug, Default)]
pub(crate) struct Line {
    /// Whose it is, and since when it shows.
    of: Option<(u64, Instant)>,
}

impl Line {
    pub(crate) fn text(&mut self, document: u64, refused: &Refused, now: Instant) -> Option<&'static str> {
        self.show(document, refused.sentence(), now)
    }

    fn show(&mut self, document: u64, text: Option<&'static str>, now: Instant) -> Option<&'static str> {
        let text = text?;
        let since = match self.of {
            Some((d, since)) if d == document => since,
            _ => now,
        };
        self.of = Some((document, since));
        (now.duration_since(since) < SHOWN_FOR).then_some(text)
    }

    /// As if its time had passed.
    #[cfg(test)]
    pub(crate) fn long_ago(&mut self) {
        self.of = self.of.map(|(d, t)| (d, t.checked_sub(SHOWN_FOR).unwrap()));
    }
}

impl crate::AetherEngine {
    /// What the status line says when no link is under the pointer: that this page was refused something of the person's own. The
    /// shell asks at every turn; behind another tab nothing is said, and nothing is lost.
    pub fn notice(&mut self) -> Option<String> {
        if self.behind || self.pdf.is_some() {
            return None;
        }
        let _pg = crate::js::scope(&self.js_engine);
        let came = super::came();
        let window = self.window_refused().then_some(WINDOW);
        let now = Instant::now();
        self.told.text(came.id, &came.refused, now).or(self.told_window.show(came.id, window, now)).map(String::from)
    }

    /// The same for the page's own information, as long as the page is there.
    pub fn refused_here(&self) -> Option<&'static str> {
        let _pg = crate::js::scope(&self.js_engine);
        super::came().refused.sentence()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Once a document: however often it is refused, and whatever more, the line does not come again; the next document has its own.
    #[test]
    fn a_line_shows_once() {
        let (mut line, a, t) = (Line::default(), Refused::default(), Instant::now());
        let at = |s: u64| t + Duration::from_secs(s);
        assert_eq!(line.text(1, &a, at(0)), None);
        a.note(Space::Private);
        assert!(line.text(1, &a, at(100)).is_some_and(|s| s.contains("home network")), "from when it is first seen");
        assert!(line.text(1, &a, at(107)).is_some());
        for s in 108..200 {
            a.note(if s % 2 == 0 { Space::Private } else { Space::Computer });
            assert_eq!(line.text(1, &a, at(s)), None, "asked again at {s}");
        }
        assert!(a.sentence().is_some_and(|s| s.contains("computer and your home")), "for the page's information it stays");
        assert!(line.text(2, &a, at(300)).is_some(), "another document");
    }
}
