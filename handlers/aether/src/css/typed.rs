// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-TYPED-RELAYOUT (LEDGER SR1696): whether a typed character can change anything but the field it lands in.
//!
//! A text control paints its live value, so typing needs the field's repaint and nothing else, unless something reads the
//! value: a selector, a `dir=auto` direction (SR1199), a document whose cascade is not on record. Then the key lays the page
//! out again, as every key did since SR1263. Nothing in the layout sizes a box by a typed value (`field-sizing` is not
//! read; `layout_core::tree::control_intrinsic` reads attributes; `DomNode::control_value` is read by the direction only).

use css_core::cascade::invalidation::InvalidationSet;
use css_core::selectors::ElementState as S;

use super::{Change, STYLE_CACHE, note_change};

/// Some selector of the cascade answers by a control's value, or cannot be said not to.
pub(super) fn reads(set: &InvalidationSet) -> bool {
    set.whole
        || ["value", "required"].iter().any(|a| set.attrs.contains_key(*a))
        || set.states.iter().any(|(s, _)| matches!(s, S::Valid | S::Invalid | S::InRange | S::OutOfRange | S::Required | S::Optional | S::PlaceholderShown | S::Autofill | S::Defined))
}

/// The user's write to text control `node` of the page's document: a new DOM version with its change, as a script's write
/// makes; the page is laid out again only when [`matters`].
pub(crate) fn wrote(node: &crate::dom::NodeRef) {
    let was = crate::js::page(|p| p.version);
    let relayout = matters(node, was);
    crate::js::page(|p| {
        p.version = p.version.wrapping_add(1);
        p.mutated |= relayout;
    });
    let now = crate::js::page(|p| p.version);
    note_change(now, Change::Attribute { el: node.id().0, name: "value".into(), old: None, new: None });
    if !relayout {
        with_cache(node, |c| c.quiet = now);
    }
}

fn with_cache<T>(node: &crate::dom::NodeRef, f: impl FnOnce(&mut super::StyleCache) -> T) -> Option<T> {
    let d = crate::layout::doc_key(node)?;
    STYLE_CACHE.with(|c| c.borrow_mut().iter_mut().find(|e| e.0 == d).map(|e| f(&mut e.1)))
}

/// `quiet` is the version of the last cascade, moved on by the keys that changed nothing else: at any other version the DOM
/// or a sheet (inserted, edited, adopted, arrived) has changed since and what the cascade read may no longer hold.
fn matters(node: &crate::dom::NodeRef, version: u64) -> bool {
    !crate::perf::scoped()
        || with_cache(node, |c| c.value_read || c.quiet != version).unwrap_or(true)
        || !crate::js::dom::in_main_document(node.id().0)
        || node.with_doc(|d, id| crate::dom::shadow::any(d) || d.element(id).and_then(|e| e.attr("dir")).is_some_and(|v| v.trim().eq_ignore_ascii_case("auto")))
}

#[cfg(test)]
mod tests {
    /// A sheet that came after the last cascade is not on its record: the next write lays out even when the page's own mark
    /// was taken in between (a key's `beforeinput` step takes it and lays out itself, so no keystroke shows this alone).
    #[test]
    fn typed_a_record_out_of_date_is_not_believed() {
        crate::perf::set_scoped(true);
        for js in ["var s = document.createElement('style'); s.textContent = 'form:invalid { padding: 30px }'; document.head.appendChild(s)", "var s = new CSSStyleSheet(); s.replaceSync('form:invalid { padding: 30px }'); document.adoptedStyleSheets = [s]", "document.styleSheets[0].insertRule('form:invalid { padding: 30px }', 0)"] {
            let mut e = crate::AetherEngine::new();
            e.load_html("https://typed.test/", "<!doctype html><head><style>p { color: red }</style></head><form><input id=\"f\" required></form><p>x</p>", true);
            e.relayout();
            let node = e.document.as_ref().unwrap().document_node().descendants().find(|n| n.is_element() && n.local_name().as_deref() == Some("input")).unwrap();
            let _pg = crate::js::scope(&e.js_engine);
            let mut write = |v: &str| {
                crate::js::take_mutated();
                crate::js::set_control_value(&node, v.into());
                crate::js::take_mutated()
            };
            assert_eq!([write("a"), write("b")], [false, false], "nothing reads the value");
            e.js_engine.as_mut().unwrap().eval_string(js).unwrap();
            assert_eq!([write("c"), write("d")], [true, true], "{js}");
            e.relayout();
            assert!(write("e"), "and now a selector reads it");
        }
    }
}
