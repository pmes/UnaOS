// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-PAGE-VISIBILITY (LEDGER SR1947): what a page is told, and what waits, while another tab is in front of it.
//!
//! CHARTER: Aether, binding.
//!
//! As Chromium 158 (evidence/wave36-seat/aetherpage/visible.txt, visible2.txt): the field and the window that have the focus hear that
//! they lost it, every document hears `visibilitychange`; coming back they hear the reverse. Who has the focus is not forgotten:
//! `activeElement` stays, and what the person types next goes on where it was. Behind, no animation frame runs, and timers run
//! once a second; not while a media element is sounding (that from Chromium's documentation, not measured).
//!
//! An engine nobody has told anything is in front. It is told only by [`crate::AetherEngine::set_shown`]: by the shell, or in a
//! frame's engine by the one around it, and hears no more than that it is, or is not, in front.

use super::window::frames as contexts;
use super::{dom, events, page, TargetKey};
use js_core::vm::Vm;
use std::cell::Cell;

/// How long timers wait after they ran, behind another tab.
const APART_MS: f64 = 1000.0;

thread_local! {
    /// The next page this thread makes is behind another tab from its start.
    static NEXT: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn next_page(behind: bool) {
    NEXT.with(|n| n.set(behind));
}

pub(super) fn starts_behind() -> bool {
    NEXT.with(Cell::take)
}

/// Whether document `doc` is one the person could see: it is in a window, and no other tab is in front.
pub(super) fn is_hidden(doc: usize) -> bool {
    page(|p| p.behind) || crate::frames::by_document(doc).is_none()
}

/// The page came in front, or is not in front any more.
pub(crate) fn changed(vm: &mut Vm, shown: bool) {
    let field = || page(|p| p.focused).filter(|&f| contexts::focus_is_here() && !contexts::hears_no_focus(f));
    if shown {
        page(|p| (p.behind, p.away, p.timers_at) = (false, false, 0.0));
        documents_hear(vm);
        contexts::window_hears(vm, "focus");
        for ty in ["focus", "focusin"] {
            if let Some(f) = field() {
                events::fire_focus(vm, f, ty, None);
            }
        }
    } else {
        page(|p| p.away = true);
        if let Some(f) = field() {
            super::html::commit_change(vm, f);
        }
        for ty in ["blur", "focusout"] {
            if let Some(f) = field() {
                events::fire_focus(vm, f, ty, None);
            }
        }
        contexts::window_hears(vm, "blur");
        page(|p| p.behind = true);
        documents_hear(vm);
    }
    contexts::engines_hear(shown);
}

fn documents_hear(vm: &mut Vm) {
    let top = dom::main_doc();
    let inner = crate::frames::all().into_iter().filter(|c| !crate::frames::is_remote(c.id)).map(|c| c.document).filter(|d| *d != top);
    for doc in std::iter::once(top).chain(inner.collect::<Vec<_>>()) {
        // One of them may have taken the next away.
        if crate::frames::by_document(doc).is_some() {
            events::fire_simple(vm, TargetKey::Node(doc), "visibilitychange", true, false);
        }
    }
}

/// Whether timers are held apart now.
fn slow() -> bool {
    page(|p| p.behind) && !crate::media::sounds()
}

/// Whether the timers that are due at `now` wait; when they do not, the next ones do.
pub(crate) fn timers_wait(now: f64, due: bool) -> bool {
    if !slow() {
        return false;
    }
    page(|p| {
        let wait = now < p.timers_at;
        if due && !wait {
            p.timers_at = now + APART_MS;
        }
        wait
    })
}

/// When a timer due at `due` runs.
pub(crate) fn runs_at(due: f64) -> f64 {
    if slow() { due.max(page(|p| p.timers_at)) } else { due }
}
