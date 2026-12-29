// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-NEW-TAB (LEDGER SR1949, SR1950): a page, or a frame in it, asks for a new tab.
//!
//! CHARTER: Aether, the browser's windows.
//!
//! One rule for every road there (a link, a form, `window.open`, a middle click, a click with Ctrl): [`may_open`]. A tab comes only
//! of what the person did in that very document within five seconds, one for each act, and never from a page behind another tab.
//! Measured: Chromium 158, evidence/wave36-seat/aetherwin/w1.txt, w2.txt, w3.txt. What is asked for waits in [`Tabs`] until the shell
//! takes it ([`crate::AetherEngine::take_new_tabs`]). It carries an address and who caused it, and nothing else of the page: the
//! new tab has no opener.
//!
//! A frame in an engine of its own asks by letter, and the letter is an address. Whether the person acted there, when, and with
//! which button is what the engine around it gave that frame ([`Acted`]), not what the frame says; it hears nothing back.

use super::*;
use crate::api::events::Event;
use crate::forms::OpenDocument;
use crate::frame_mail::Mail;
use crate::js::activation;
use crate::security::initiator::Initiator;
use std::time::Instant;

/// The key that makes a click open a tab.
const NEW_TAB: u8 = if cfg!(target_os = "macos") { bandy::MOD_SUPER } else { bandy::MOD_CONTROL };

/// A tab the page asks the shell for.
#[derive(Clone, Debug)]
pub struct NewTab {
    pub nav: OpenDocument,
    pub from: Initiator,
    /// In front of the page that asks, or behind it.
    pub front: bool,
}

/// What the person holds and presses while an event of theirs is worked on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Act {
    mods: u8,
    middle: bool,
}

impl Act {
    /// The person's own wish for another tab, whatever the page says: `Some(true)` in front.
    fn elsewhere(self) -> Option<bool> {
        let shift = self.mods & bandy::MOD_SHIFT != 0;
        if self.middle || self.mods & NEW_TAB != 0 { Some(shift) } else { shift.then_some(true) }
    }

    fn front(self) -> bool {
        self.elsewhere().unwrap_or(true)
    }
}

/// The page's own.
#[derive(Default)]
pub struct Tabs {
    act: Act,
    asked: Vec<NewTab>,
    /// A window was asked for that nobody's act allowed.
    refused: bool,
}

/// What the person last did in a frame of its own engine, as this one gave it to that. Taken by the tab it opens.
#[derive(Clone, Copy, Debug)]
pub struct Acted(Instant, Act);

fn act() -> Act {
    page(|p| p.tabs.act)
}

/// An event of the person comes, and with it the keys that are held.
pub fn act_begins(e: &Event) {
    page(|p| match e {
        Event::Held(mods) => p.tabs.act = Act { mods: *mods, middle: false },
        Event::Middle(_, _, mods) => p.tabs.act = Act { mods: *mods, middle: true },
        Event::KeyDown(k) => {
            let bit = |on: bool, m: u8| if on { m } else { 0 };
            let mods = crate::api::uievents::key_init(k).map_or(0, |k| bit(k.shift, bandy::MOD_SHIFT) | bit(k.ctrl, bandy::MOD_CONTROL) | bit(k.alt, bandy::MOD_ALT) | bit(k.meta, bandy::MOD_SUPER));
            p.tabs.act = Act { mods, middle: false };
        }
        _ => {}
    });
}

/// It has been worked on: a script that runs later is not in it.
pub fn act_ends(e: &Event) {
    if matches!(e, Event::MouseUp(..) | Event::Middle(..) | Event::KeyDown(_)) {
        page(|p| p.tabs.act = Act::default());
    }
}

/// The members of a mouse event that say which keys are held.
pub fn held_members(vm: &mut Vm, init: Obj) {
    let mods = act().mods;
    for (k, m) in [("ctrlKey", bandy::MOD_CONTROL), ("shiftKey", bandy::MOD_SHIFT), ("altKey", bandy::MOD_ALT), ("metaKey", bandy::MOD_SUPER)] {
        let _ = vm.create_data_property(init, PropertyKey::from_str(k), Value::Bool(mods & m != 0));
    }
}

/// What this engine gives a frame of its own engine, for the frame to work on and for [`frame_asks`] to remember.
pub fn acted_in(id: ContextId, e: &Event) {
    let acts = match e {
        Event::KeyDown(k) => crate::api::uievents::key_init(k).is_some_and(|k| activation::is_act(&k.key)),
        Event::MouseDown(..) | Event::Middle(..) => true,
        _ => false,
    };
    if acts {
        tree::remote(id, |r| r.acted = Some(Acted(Instant::now(), act())));
    }
}

/// The keys that are held, to be given to a frame before a press.
pub fn held() -> Event {
    Event::Held(act().mods)
}

/// What a link or a form of element `el` has for a target: its own word, else its document's `<base target>`.
pub(super) fn target_of(el: usize, own: Option<String>) -> String {
    own.or_else(|| dom::attr_value(el, "target")).or_else(|| {
        with_doc(|d| d.query_all(NodeId(dom::root_document(el)), |d, x| d.element(x).is_some_and(|e| e.is_html("base"))).into_iter().find_map(|b| dom::attr_value(b.0, "target")))
    }).unwrap_or_default()
}

fn is_near(target: &str) -> bool {
    matches!(target.to_ascii_lowercase().as_str(), "" | "_self" | "_top" | "_parent")
}

/// Whether the click that is worked on takes link `el` to another window than the one it is in: this module and `follow` see to it.
pub fn leads_elsewhere(el: usize) -> bool {
    act().elsewhere().is_some() || !is_near(&target_of(el, None))
}

/// The same for the submission of a form.
pub(super) fn sends_elsewhere(form: usize, submitter: Option<usize>) -> bool {
    act().elsewhere().is_some() || !is_near(&target_of(form, submitter.and_then(|s| dom::attr_value(s, "formtarget"))))
}

/// The person's own wish for another tab, for the click that is worked on.
pub fn wished() -> bool {
    act().elsewhere().is_some()
}

/// Whether a tab may show `url`: the web, and a file of this computer only for a page that is one.
fn may_show(url: &str) -> bool {
    match url.split(':').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "http" | "https" => true,
        "file" => !crate::frame_identity::is_frame() && crate::js::page_url().starts_with("file:"),
        _ => false,
    }
}

/// `window.open` of what a tab may not show: a window without an address, or with one the engine makes itself, stays in the engine.
pub(super) fn may_name(url: Option<&str>) -> bool {
    url.is_none_or(|u| may_show(u) || ["about:blank", "data:", "blob:", "javascript:"].iter().any(|s| u.starts_with(s))) || no_address(url.unwrap_or_default())
}

fn no_address(url: &str) -> bool {
    crate::ledger::record_dom("new-tab-address-refused");
    crate::js::host::console_out(2, &format!("Not allowed to open in a new tab: {}", crate::js::clip(url, 120)));
    false
}

/// A window was asked for and not given: the person is told once a document (security/notice.rs), and the console once.
fn blocked() {
    if !page(|p| std::mem::replace(&mut p.tabs.refused, true)) {
        crate::ledger::record_dom("new-tab-blocked");
        crate::js::host::console_out(1, "Aether did not open a window: the person had not just clicked or typed here, or that act had opened one already.");
    }
}

/// THE rule. `wish`: the person's own click asks for a tab (middle, Ctrl), not the page; no sandbox forbids that.
/// When it says yes the act is used up.
pub(super) fn may_open(from: ContextId, wish: bool) -> bool {
    let sandbox = tree::get(from).and_then(|c| c.sandbox);
    let boxed = sandbox.is_some_and(|s| !s.popups);
    if !wish && (boxed || sandbox.is_some_and(|s| !s.escape) || from == TOP && crate::security::page_sandboxed()) {
        crate::ledger::record_js("window.open-sandboxed-popups");
        crate::js::host::console_out(2, if boxed {
            "Blocked opening a window: the request was made in a sandboxed frame whose 'allow-popups' permission is not set."
        } else {
            "Aether did not open a window from a sandbox without 'allow-popups-to-escape-sandbox': a tab cannot be sandboxed yet."
        });
        return false;
    }
    if page(|p| p.behind) || !activation::consume() {
        blocked();
        return false;
    }
    true
}

/// A document of context `from` asks for a tab that shows `nav`.
pub(super) fn ask(from: ContextId, nav: OpenDocument, wish: bool) {
    if (may_show(&nav.url) || no_address(&nav.url)) && may_open(from, wish) {
        hand_on(from, nav, act().front());
    }
}

/// Whether a window opened now comes in front.
pub(super) fn front() -> bool {
    act().front()
}

fn hand_on(from: ContextId, nav: OpenDocument, front: bool) {
    let origin = if tree::get(from).is_some() { origin_of(from) } else { String::new() };
    if crate::frame_identity::is_frame() {
        tree::with_post(|p| p.send(p.me, p.me, Mail::Open { url: nav.url, origin }));
        return;
    }
    let from = if from == TOP { Initiator::document(&crate::js::page_url()) } else { Initiator::frame(&origin) };
    page(|p| p.tabs.asked.push(NewTab { nav, from, front }));
}

/// The window `id` that `window.open` made gets an address: that is the shell's to show, and the page's window is over, as one is
/// that Chromium cuts from its opener.
pub(super) fn leaves(id: ContextId, url: String) {
    let Some(a) = aux(id).filter(|a| !a.closing) else { return };
    AUX.with(|x| {
        if let Some(a) = x.borrow_mut().get_mut(&id) {
            a.closing = true;
        }
    });
    CLOSES.with(|c| c.borrow_mut().push(id));
    if may_show(&url) || no_address(&url) {
        hand_on(a.maker, OpenDocument::get(url), a.front);
    }
}

/// A document of `origin` in the engine of frame `id` asks for a tab. Everything else is this engine's own to know.
pub(super) fn frame_asks(id: ContextId, url: String, origin: String) {
    let act = tree::remote(id, |r| r.acted.take()).flatten().filter(|a| a.0.elapsed().as_millis() as f64 <= activation::TRANSIENT_MS);
    let Some(Acted(_, act)) = act.filter(|_| !page(|p| p.behind)) else { return blocked() };
    let sandbox = tree::get(id).and_then(|c| c.sandbox);
    if !(url.starts_with("http://") || url.starts_with("https://")) || act.elsewhere().is_none() && sandbox.is_some_and(|s| !s.popups || !s.escape) {
        return;
    }
    if crate::frame_identity::is_frame() {
        tree::with_post(|p| p.send(p.me, p.me, Mail::Open { url, origin }));
    } else {
        page(|p| p.tabs.asked.push(NewTab { nav: OpenDocument::get(url), from: Initiator::frame(&origin), front: act.front() }));
    }
}

/// A click of the middle button at `client` on node `n`: its events, and the link there in a tab unless `auxclick` is prevented.
fn middle_click(vm: &mut Vm, n: usize, client: (f64, f64)) {
    if crate::js::engine_poisoned() {
        return;
    }
    let n = if dom::kind(n) == dom::NK::Element { n } else { dom::parent_of(n).unwrap_or(n) };
    let n = crate::js::toplayer::retarget(n);
    let client = tree::client_at(n, client);
    activation::note();
    crate::js::closewatcher::note_user_activation(vm);
    let mut ok = true;
    for (iface, ty, buttons) in [("MouseEvent", "mousedown", 4.0), ("MouseEvent", "mouseup", 0.0), ("PointerEvent", "auxclick", 0.0)] {
        let init = vm.new_plain_object();
        let ri = root(vm, Value::Object(init));
        let view = events::view_of(vm, n);
        let _ = vm.create_data_property(init, PropertyKey::from_str("view"), view);
        for (k, v) in [("clientX", client.0), ("clientY", client.1), ("screenX", client.0), ("screenY", client.1), ("button", 1.0), ("buttons", buttons), ("detail", 1.0)] {
            let _ = vm.create_data_property(init, PropertyKey::from_str(k), num(v));
        }
        held_members(vm, init);
        let e = events::new_event(vm, iface, ty, true, true, Some(init));
        events::composed(vm, e);
        let r = root(vm, Value::Object(e));
        ok = events::dispatch(vm, e, TargetKey::Node(n)).0;
        idl::unroot(vm, r);
        idl::unroot(vm, ri);
    }
    let mut at = Some(n).filter(|_| ok);
    while let Some(el) = at {
        let link = with_doc(|d| d.element(NodeId(el)).is_some_and(|e| e.is_html("a") || e.is_html("area")));
        if let Some(href) = dom::attr_value(el, "href").filter(|_| link) {
            let from = tree::by_document(dom::root_document(el)).unwrap_or(TOP);
            if let Some(u) = dom::resolve_url(document_of(from), href.trim()) {
                ask(from, OpenDocument::get(u), true);
            }
            return;
        }
        at = dom::parent_of(el);
    }
}

impl crate::AetherEngine {
    /// The shell's event, and the keys the person holds with it.
    pub fn handle_event(&mut self, event: Event) {
        let _pg = crate::js::scope(&self.js_engine);
        act_begins(&event);
        self.event_now(event.clone());
        act_ends(&event);
    }

    /// The middle button was clicked at (`x`, `y`).
    pub(crate) fn middle_at(&mut self, x: f64, y: f64) {
        let Some(node) = self.hit_test(x, y) else { return };
        let Some(js) = &mut self.js_engine else { return };
        js.set_viewport(self.width as f32, self.height as f32, (self.scroll_x, self.scroll_y));
        middle_click(&mut js.vm, node.id().0, (x, y));
        if crate::js::take_mutated() {
            self.relayout();
        }
    }

    /// The tabs the page asked for since the last call, in their order. The shell takes them before it loads anything else here.
    pub fn take_new_tabs(&mut self) -> Vec<NewTab> {
        let _pg = crate::js::scope(&self.js_engine);
        page(|p| std::mem::take(&mut p.tabs.asked))
    }

    /// Whether a window was asked for that nobody's act allowed.
    pub(crate) fn window_refused(&self) -> bool {
        let _pg = crate::js::scope(&self.js_engine);
        page(|p| p.tabs.refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame's letter opens a tab by what the page's engine knows of the frame, and by nothing in the letter.
    #[test]
    fn a_frames_letter_is_checked() {
        for (kind, own_wish) in [("allow-scripts", false), ("allow-scripts allow-popups", false), ("allow-scripts allow-popups allow-popups-to-escape-sandbox", true)] {
            let mut e = crate::AetherEngine::new();
            e.load_html("http://asks.test/", &format!("<iframe id=i sandbox='{kind}' srcdoc='<p>x</p>'></iframe>"), true);
            for _ in 0..6 {
                crate::event_loop::settle(e.js_engine.as_mut().unwrap(), 50);
                e.tick();
                e.render_frame();
            }
            let _pg = crate::js::scope(&e.js_engine);
            let id = tree::post_order()[0];
            let asks = |url: &str| {
                frame_asks(id, url.into(), "http://frame.test".into());
                page(|p| std::mem::take(&mut p.tabs.asked)).into_iter().map(|t| (t.nav.url, t.front)).collect::<Vec<_>>()
            };
            let did = |ago: u64, mods: u8, middle: bool| tree::remote(id, |r| r.acted = Some(Acted(Instant::now().checked_sub(std::time::Duration::from_millis(ago)).unwrap(), Act { mods, middle })));
            let web = "http://a.test/";
            let one = |front: bool| vec![(web.to_string(), front)];
            assert_eq!(asks(web), [], "{kind}: the person did nothing in it");
            did(5200, 0, true);
            assert_eq!(asks(web), [], "{kind}: too long ago");
            did(0, 0, false);
            assert_eq!(asks(web), if own_wish { one(true) } else { vec![] }, "{kind}: a click");
            assert_eq!(asks(web), [], "{kind}: the same act");
            did(0, 0, true);
            assert_eq!(asks(web), one(false), "{kind}: the person's own middle click");
            did(0, NEW_TAB | bandy::MOD_SHIFT, false);
            assert_eq!((0..200).flat_map(|_| asks(web)).collect::<Vec<_>>(), one(true), "{kind}: a flood of them");
            for url in ["file:///etc/hostname", "data:text/html,x", "javascript:1", "about:blank", "", "HTTP"] {
                did(0, 0, true);
                assert_eq!(asks(url), [], "{kind}: {url}");
            }
            did(0, 0, true);
            page(|p| p.behind = true);
            assert_eq!(asks(web), [], "{kind}: behind another tab");
        }
    }
}
