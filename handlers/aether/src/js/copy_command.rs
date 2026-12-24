// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-EXECCOMMAND-COPY (LEDGER SR1945): `document.execCommand('copy')`, and the one rule it shares with the person's Ctrl+C
//! (frame_copy.rs): which element hears `copy`, and what is copied.
//!
//! CHARTER: Aether, binding.
//!
//! As Chromium 158 (evidence/wave36-seat/aetherpage/exec_copy.txt, exec_focus.txt, exec_select.txt): the command runs when the person
//! has just acted, the tab is in front and the document it is asked of has the focus. It answers true when it ran, also when nothing
//! was selected; a listener that cancels `copy` says what is copied. A frame of another origin needs no `allow` for it: that is
//! `writeText()`'s alone. Not as Chromium: of more than 1 MB nothing is copied, and the answer is false.

use super::window::frames as contexts;
use super::{clip_event, clipboard, controls, dom, page};
use crate::dom::NodeRef;
use crate::frame_copy::MOST;
use crate::{forms, selection};
use js_core::vm::Vm;
use std::cell::Cell;

thread_local! {
    /// The command is running: asked again by a listener of its own `copy`, it does nothing.
    static RUNNING: Cell<bool> = const { Cell::new(false) };
}

/// The text field of `doc` that is copied from, `focused` being the element with the focus: none when a script has picked text
/// since then, which leaves the focus where it is and is what is selected now.
pub(crate) fn field(doc: usize, focused: Option<usize>) -> Option<NodeRef> {
    let el = focused.filter(|&f| dom::root_document(f) == doc && page(|p| p.picked_over) != Some(f))?;
    Some(dom::node_ref(el)).filter(|n| forms::is_text_field(n) && !forms::is_disabled(n))
}

/// Of a password nothing is copied, and no page hears that it was tried.
pub(crate) fn is_secret(field: &NodeRef) -> bool {
    forms::input_type(field) == "password" && field.as_element().is_some_and(|e| e.name.local.as_ref() == "input")
}

/// The element of `doc` that a `paste` or a `copy` is for: the field or the editing host with the focus, else the one the caret or the
/// selection is in, else the body.
pub(crate) fn target(doc: usize, focused: Option<usize>) -> Option<usize> {
    let edited = focused.filter(|&f| dom::root_document(f) == doc && page(|p| p.picked_over) != Some(f) && (forms::is_text_field(&dom::node_ref(f)) || super::window::ce_host_of(f).is_some()));
    let at = || {
        let mut n = selection::get_of(doc)?.focus.node;
        while dom::kind(n) != dom::NK::Element {
            n = dom::parent_of(n)?;
        }
        Some(n)
    };
    edited.or_else(at).or_else(|| dom::body_of(doc)).or_else(|| dom::document_element_of(doc))
}

/// What is copied after the event: the page's own text if it canceled `copy`, else what is selected in the field, else what `picked`
/// answers for the document.
pub(crate) fn text((go, set): (bool, String), field: Option<&NodeRef>, picked: impl FnOnce() -> String) -> String {
    match (go, field) {
        (false, _) => set,
        (true, Some(n)) => selected_in(n),
        (true, None) => picked(),
    }
}

fn selected_in(field: &NodeRef) -> String {
    let value = forms::control_value(field);
    let (a, b) = controls::typing_selection(field.id().0, &value);
    value.get(a.min(b)..a.max(b)).unwrap_or_default().to_string()
}

fn may_run(doc: usize) -> bool {
    super::activation::has_transient() && !page(|p| p.behind) && contexts::has_focus(doc) && !RUNNING.with(Cell::get)
}

/// `execCommand('copy')` of document `doc`: whether it ran.
pub(super) fn run(vm: &mut Vm, doc: usize) -> bool {
    if !may_run(doc) {
        return false;
    }
    let from = || field(doc, page(|p| p.focused));
    if from().is_some_and(|f| is_secret(&f)) {
        return true;
    }
    let Some(t) = target(doc, page(|p| p.focused)) else { return false };
    RUNNING.with(|r| r.set(true));
    let said = clip_event::fire(vm, t, "copy", None);
    RUNNING.with(|r| r.set(false));
    // A listener may have moved the focus: what is copied is what is selected now, and never a password.
    let field = from();
    if said.0 && field.as_ref().is_some_and(is_secret) {
        return true;
    }
    let text = text(said, field.as_ref(), || dom::selection::text_of(doc));
    if text.len() > MOST {
        return false;
    }
    if !text.is_empty() {
        clipboard::hand_over(text, true);
    }
    true
}

/// `queryCommandEnabled('copy')`: it may run, and something is selected.
pub(super) fn enabled(doc: usize) -> bool {
    may_run(doc)
        && match field(doc, page(|p| p.focused)) {
            Some(f) => !is_secret(&f) && !selected_in(&f).is_empty(),
            None => selection::get_of(doc).is_some_and(|s| !s.is_collapsed()),
        }
}

/// `select()` of field `el` focuses it too, in the document that has the focus: into another one it is not pulled by this.
pub(super) fn focus_selected(vm: &mut Vm, el: usize) {
    if contexts::focus_is_of(dom::root_document(el)) && !forms::is_disabled(&dom::node_ref(el)) {
        super::html::focus_by_script(vm, el);
    }
}
