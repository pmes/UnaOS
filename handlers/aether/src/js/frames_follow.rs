// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-POINTER (LEDGER SR1744): what the focus, a link and a form in a frame do, and to whom.

use super::*;
use crate::forms::OpenDocument;
use crate::remote_frame::Order;

thread_local! {
    /// The window that has the focus: a context of this engine, or None in a frame's engine while it is elsewhere.
    static FOCUS: Cell<Option<ContextId>> = const { Cell::new(Some(TOP)) };
    /// In a frame's engine: the person is pressing on its page.
    static PRESSING: Cell<bool> = const { Cell::new(false) };
    /// The `<iframe>` a script calls `focus()` on, and the one that has the focus by that: it alone hears of it itself.
    static ASKED: Cell<Option<usize>> = const { Cell::new(None) };
    static BY_SCRIPT: Cell<Option<usize>> = const { Cell::new(None) };
}

pub(super) fn reset() {
    FOCUS.with(|f| f.set((!crate::frame_identity::is_frame()).then_some(TOP)));
}

pub(super) fn realm_swap(f: &mut Option<ContextId>) {
    FOCUS.with(|x| x.set(std::mem::replace(f, x.get())));
}

fn is_frame_el(el: usize) -> Option<ContextId> {
    tree::by_container(el).filter(|_| dom::kind(el) == dom::NK::Element)
}

/// The window that has the focus when element `el` has it: that of its document, or the one an `<iframe>` shows.
fn window_of(el: Option<usize>) -> ContextId {
    match el {
        Some(el) => is_frame_el(el).or_else(|| tree::by_document(dom::root_document(el))).unwrap_or(TOP),
        None => TOP,
    }
}

/// Between the events of the element that lost the focus and those of the one that gets it: the windows' own, `blur` at the one
/// it leaves and `focus` at the one it comes to (Chromium's order, frame-pointer-chromium.txt).
pub fn focus_moves(vm: &mut Vm, new: Option<usize>) {
    window_focus(vm, Some(window_of(new)));
    if let Some(old) = BY_SCRIPT.with(Cell::take) {
        for ty in ["blur", "focusout"] {
            events::fire_focus(vm, old, ty, new);
        }
    }
}

/// `<iframe>` `n` has the focus now: by its own `focus()` it hears so (Chromium, focus.txt), else only the window in it does.
pub fn element_hears(vm: &mut Vm, n: usize) {
    if ASKED.with(Cell::take) == Some(n) {
        BY_SCRIPT.with(|b| b.set(Some(n)));
        for ty in ["focus", "focusin"] {
            events::fire_focus(vm, n, ty, None);
        }
    }
}

/// Whether a script here may move the focus: in a frame of another origin only while that has it, or the person presses on it.
/// Else nothing happens at all, and the page is not told.
pub fn script_may_focus() -> bool {
    !crate::frame_identity::is_frame() || FOCUS.with(Cell::get).is_some() || PRESSING.with(Cell::get)
}

/// The same, asked by `focus()` of element `el`.
pub fn script_focuses(el: usize) -> bool {
    ASKED.with(|a| a.set(is_frame_el(el).map(|_| el)));
    script_may_focus()
}

/// Whether `<iframe>` `el` shows a document of this engine that the focus is in, however deep.
pub fn focus_is_in(el: usize) -> bool {
    is_frame_el(el).zip(focused_window()).is_some_and(|(id, f)| f == id || tree::ancestors(f).contains(&id))
}

pub fn pressing(on: bool) {
    PRESSING.with(|p| p.set(on));
}

pub(super) fn focused_window() -> Option<ContextId> {
    FOCUS.with(Cell::get)
}

/// Window `id` of this engine gets the focus, and nothing in it.
pub(super) fn focus_window(vm: &mut Vm, id: ContextId) {
    if focused_window() != Some(id) {
        ASKED.with(|a| a.set(None));
        let el = tree::get(id).and_then(|c| c.container);
        if id == TOP || el.is_some() {
            crate::js::html::focus_update(vm, el);
        }
    }
}

/// `focus()` of the window of a frame of the page's origin, and of the page's.
pub(super) fn w_focus(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    if script_may_focus() {
        focus_window(vm, slot_id(vm, ctx));
    }
    Ok(Value::Undefined)
}

pub fn top_focus(vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    if script_may_focus() {
        focus_window(vm, TOP);
    }
    Ok(Value::Undefined)
}

fn window_focus(vm: &mut Vm, to: Option<ContextId>) {
    let was = FOCUS.with(|f| f.replace(to));
    if was == to {
        return;
    }
    for (id, ty) in [(was, "blur"), (to, "focus")] {
        let Some(id) = id else { continue };
        if tree::remote(id, |r| r.order(Order::Focus(ty == "focus"))).is_none() {
            if let Some(t) = target_key(id) {
                events::fire_simple(vm, t, ty, false, false);
            }
        }
    }
}

/// In a frame's engine: its window has got the focus, or lost it, by what happened around it.
pub fn frame_focus(vm: &mut Vm, on: bool) {
    if on {
        if FOCUS.with(Cell::get).is_none() {
            let to = window_of(page(|p| p.focused));
            window_focus(vm, Some(to));
        }
    } else {
        crate::js::html::focus_update(vm, None);
        window_focus(vm, None);
    }
}

/// Whether element `el` hears no focus event because it is an `<iframe>`: the windows do.
pub fn hears_no_focus(el: usize) -> bool {
    is_frame_el(el).is_some()
}

/// `document.hasFocus()`.
pub fn has_focus(doc: usize) -> bool {
    let Some(id) = tree::by_document(doc).filter(|_| !page(|p| p.away || p.behind)) else { return false };
    FOCUS.with(Cell::get).is_some_and(|f| f == id || tree::ancestors(f).contains(&id))
}

/// Whether the focus is in this engine at all, or in a frame of it.
pub fn focus_is_here() -> bool {
    FOCUS.with(Cell::get).is_some()
}

/// The window that has the focus hears `ty`; one in an engine of its own hears it there.
pub fn window_hears(vm: &mut Vm, ty: &str) {
    if let Some(t) = FOCUS.with(Cell::get).filter(|id| !tree::is_remote(*id)).and_then(target_key) {
        events::fire_simple(vm, t, ty, false, false);
    }
}

/// The engines of the frames are told whether the tab is in front (SR1947): no more than that.
pub fn engines_hear(shown: bool) {
    for c in tree::all() {
        tree::remote(c.id, |r| r.order(Order::Shown(shown)));
    }
}

/// Whether it is `doc` itself that has the focus, and not a document in it.
pub fn focus_is_of(doc: usize) -> bool {
    tree::by_document(doc).is_some_and(|id| FOCUS.with(Cell::get) == Some(id))
}

/// Where a key goes while `el` has the focus: a frame that has it with nothing in it focused hears it at its body.
pub fn key_target(el: usize) -> usize {
    match is_frame_el(el).filter(|id| !tree::is_remote(*id)).and_then(tree::get) {
        Some(c) => dom::body_of(c.document).or_else(|| dom::document_element_of(c.document)).unwrap_or(el),
        None => el,
    }
}

/// The document that made document `doc`, the one of a frame or of a window that `window.open` made here (SR2049).
pub fn maker_of(doc: usize) -> Option<usize> {
    let id = tree::by_document(doc).filter(|id| *id != TOP)?;
    let maker = tree::get(id)?.parent.or_else(|| aux(id).map(|a| a.maker))?;
    Some(document_of(maker)).filter(|m| *m != doc)
}

/// Whether element `el`'s document is in a frame: of this engine, or all of it on a frame's thread. Its links and forms are
/// followed here and not by the shell.
pub fn in_frame(el: usize) -> bool {
    crate::frame_identity::is_frame() || tree::by_document(dom::root_document(el)).is_some_and(|id| id != TOP)
}

enum To {
    /// A context here, or the engine's own page.
    Here(ContextId),
    Window(crate::frame_mail::Wid),
    /// A new one (SR1949).
    Tab,
}

/// The rules for choosing a navigable (HTML 7.3.1.7) for a link or a form of context `from`.
fn choose(vm: &mut Vm, from: ContextId, target: &str) -> To {
    let lower = target.to_ascii_lowercase();
    let parent = tree::get(from).and_then(|c| c.parent);
    let up = crate::frame_identity::is_frame();
    match lower.as_str() {
        "" | "_self" => To::Here(from),
        "_top" if up => To::Window(tree::with_post(|p| p.hub.top)),
        "_top" => To::Here(TOP),
        "_parent" if from == TOP && up => tree::with_post(|p| p.hub.parent(p.me)).map_or(To::Here(from), To::Window),
        "_parent" => To::Here(parent.unwrap_or(from)),
        "_blank" => To::Tab,
        _ => {
            ensure(vm);
            let named = tree::all().into_iter().filter(|c| c.name == target).map(|c| c.id).next();
            named.map_or(To::Tab, To::Here)
        }
    }
}

/// Sends the window that `target` names to `nav`, as a link or a form of element `el` asks. `wish`: the person's own click is for
/// a new tab, whatever the target.
fn send(vm: &mut Vm, el: usize, nav: OpenDocument, target: &str, wish: bool) {
    let url = nav.url.as_str();
    let from = tree::by_document(dom::root_document(el)).unwrap_or(TOP);
    let sandbox = tree::get(from).and_then(|c| c.sandbox);
    let refuse = |why: &str| {
        crate::ledger::record_dom("frame-navigation-refused");
        crate::js::host::console_out(1, &format!("Aether did not follow {} from a frame: {why}.", crate::js::clip(url, 120)));
    };
    let to = if tab::wished() { To::Tab } else { choose(vm, from, target) };
    match to {
        To::Tab => {
            if let Some(u) = dom::resolve_url(document_of(from), url) {
                tab::ask(from, OpenDocument { url: u, ..nav }, wish);
            }
        }
        To::Window(w) => {
            if tree::wid_of(from).is_some_and(|f| windows::may_navigate(f, w)) {
                let _ = windows::go(vm, from, w, url);
            } else {
                refuse("the page around it is not the frame's to change");
            }
        }
        // The page around a frame of this engine, and any window that is neither it nor in it, by its sandbox's word alone.
        To::Here(to) if to != from && !tree::ancestors(to).contains(&from) && sandbox.is_some_and(|s| !s.top_navigation || to != TOP) => refuse("its sandbox does not allow it"),
        To::Here(TOP) => {
            let _ = match dom::resolve_url(document_of(from), url) {
                Some(u) => crate::js::window::navigate_from_link(vm, &u),
                None => Ok(()),
            };
        }
        To::Here(to) => {
            let _ = match dom::resolve_url(document_of(from), url) {
                Some(u) => navigate_ctx(vm, to, &u),
                None => Ok(()),
            };
        }
    }
}

/// Follows a link: one of a frame by its frame, one to another window by its target, any other as ever. `trusted`: the person clicked it.
pub fn follow(vm: &mut Vm, el: Option<usize>, href: &str, trusted: bool) {
    match el.filter(|&el| in_frame(el) || tab::leads_elsewhere(el)) {
        Some(el) => {
            let target = tab::target_of(el, None);
            send(vm, el, OpenDocument::get(href.to_string()), &target, trusted && tab::wished());
        }
        None => {
            let _ = crate::js::window::navigate_from_link(vm, href);
        }
    }
}

/// The address of the document form `el` is in (its submission's base).
pub fn form_base(el: usize) -> Option<String> {
    tree::by_document(dom::root_document(el)).filter(|id| *id != TOP).map(url_of)
}

/// Takes the submission of a form in a frame, or to another window, or in a sandbox that allows none. False: it is the page's own,
/// for itself.
pub fn submit(vm: &mut Vm, form: usize, submitter: Option<usize>, nav: &crate::forms::OpenDocument) -> bool {
    let from = tree::by_document(dom::root_document(form)).unwrap_or(TOP);
    if tree::get(from).and_then(|c| c.sandbox).is_some_and(|s| !s.forms) {
        crate::js::host::console_out(2, &format!("Blocked form submission to '{}' because the form's frame is sandboxed and the 'allow-forms' permission is not set.", crate::js::clip(&nav.url, 120)));
        return true;
    }
    if !in_frame(form) && !tab::sends_elsewhere(form, submitter) {
        return false;
    }
    if nav.body.is_some() && in_frame(form) {
        crate::ledger::record_dom("frame-post-not-sent");
        crate::js::host::console_out(1, "Aether does not send a POST form from a frame yet.");
        return true;
    }
    let target = tab::target_of(form, submitter.and_then(|s| dom::attr_value(s, "formtarget")));
    send(vm, form, nav.clone(), &target, false);
    true
}
