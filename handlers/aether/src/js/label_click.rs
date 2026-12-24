// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-POINTER (LEDGER SR1744): the click a label passes on to its control, and the scroll an event's point counts.

use super::{dom, events};
use js_core::vm::*;
use std::cell::Cell;

thread_local! {
    /// The last real click: what it was dispatched at, and the point.
    static CLICKED: Cell<Option<(usize, (f64, f64))>> = const { Cell::new(None) };
    /// The control a click is being passed on to.
    static PASSING: Cell<Option<usize>> = const { Cell::new(None) };
}

pub(super) fn note_click(n: usize, point: Option<(f64, f64)>) {
    if let Some(p) = point {
        CLICKED.with(|c| c.set(Some((n, p))));
    }
}

/// A person's click on a label goes on to its control as the click it was: trusted, with its point, count and pointer (Chromium,
/// evidence/wave36-seat/aetherrealm/label.txt).
pub(super) fn pass_on(vm: &mut Vm, from: usize, control: usize) {
    events::set_click_point(CLICKED.with(|c| c.take()).filter(|c| c.0 == from).map(|c| c.1));
    PASSING.with(|p| p.set(Some(control)));
    events::click_with_activation(vm, control, true);
    PASSING.with(|p| p.set(None));
}

/// Whether the click at `n` is a passed-on one. It is no second act of the person (no popover closes by it), and what it does
/// is done where it is dispatched: the engine finishes only the click it sent itself.
pub(super) fn passing(n: usize) -> bool {
    PASSING.with(Cell::get) == Some(n)
}

/// How far the document that an event's `target` is in has scrolled: the page, or a frame (SR1772).
pub(super) fn scroll_at(vm: &Vm, target: &Value) -> (f64, f64) {
    let frame = dom::node_of(vm, target).and_then(|n| crate::frames::by_document(dom::root_document(n)));
    if let Some(id) = frame.filter(|id| *id != crate::frames::TOP) {
        return crate::frame_scroll::offset(id);
    }
    super::page(|p| p.scroll)
}
