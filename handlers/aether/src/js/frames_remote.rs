// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-REALM (LEDGER SR1743): the frames whose document is of another origin, seen from the engine around them.
//!
//! Such a document is given an engine of its own (`crate::remote_frame`); its context stays in this engine's tree, showing an
//! empty document. This is where a navigation chooses, and where the letters of those engines are read.

use super::*;
use crate::frame_identity::Identity;
use crate::frame_mail::{Mail, Wid};
use crate::remote_frame::{Document, Place, Remote};

/// The document a navigation got.
#[derive(Clone, Copy)]
pub(super) struct Given<'a> {
    pub url: &'a str,
    pub markup: &'a str,
    pub charset: &'static str,
    pub origin: &'a str,
    pub sandbox: Option<Sandbox>,
    /// The answer's, for one that came by http.
    pub headers: &'a [(String, String)],
}

/// Whether a document at `url` of `origin` is of another origin than this engine's page.
fn is_foreign(url: &str, origin: &str) -> bool {
    !tree::same_origin(origin, &origin_of(TOP)) || origin == "file://" && !url.starts_with("about:")
}

/// Gives document `d` of context `c` an engine of its own, if it is one that needs and may have it. False: this engine shows
/// it, and if it is of another origin without script ([`super::scripts_allowed`]).
pub(super) fn offer(vm: &mut Vm, c: &tree::BrowsingContext, d: Given) -> bool {
    let before = tree::set_remote(c.id, None);
    let refused = |why| JS.with(|j| j.borrow_mut().get_mut(&c.id).map(|j| j.refused = why));
    refused(None);
    // An empty document (one that did not come, too) has nothing to run and needs none.
    let asks = c.container.is_some() && !d.markup.is_empty() && is_foreign(d.url, d.origin) && d.sandbox.is_none_or(|s| s.scripts);
    let place = match (asks, c.parent.map(|p| super::refusal(p).is_none())) {
        (true, Some(true)) if d.origin == "file://" && !crate::js::page_url().starts_with("file:") => Err("it is a file of this computer"),
        (true, Some(true)) => {
            // The engine it takes the place of gives its slot on; else there must be a free one.
            let (_, hub) = (tree::wid_of(c.id), tree::with_post(|p| p.hub.clone()));
            match before.and_then(Remote::end) {
                Some(after) => Ok(Place::After(after)),
                None => hub.slot().map(Place::Free).ok_or(TOO_MANY),
            }
        }
        _ => {
            drop(before);
            home(c.id);
            return false;
        }
    };
    let started = place.and_then(|place| start(c, d, place).map_err(|e| {
        crate::ledger::record_dom(&format!("frame-engine-failed:{}", crate::js::clip(&e, 64)));
        "its engine could not be started"
    }));
    match started {
        Ok(r) => {
            tree::set_remote(c.id, Some(r));
            windows::make_other(vm, c.id);
            windows::publish();
            // Here it is an empty document from now on.
            let doc = dom::new_document(true, "text/html", d.url);
            populate(doc, "");
            tree::update(c.id, |c| {
                (c.document, c.url, c.origin, c.sandbox) = (doc, d.url.to_string(), d.origin.to_string(), d.sandbox);
                c.readiness = Readiness::Loading;
            });
            true
        }
        Err(why) => {
            home(c.id);
            refused(Some(why));
            false
        }
    }
}

const TOO_MANY: &str = "the page's frames have all the engines a page may have";

/// The document of context `id` is in this engine again: what is sent to its window comes here.
fn home(id: ContextId) {
    if tree::has_post() {
        if let Some(w) = tree::wid_of(id) {
            tree::with_post(|p| p.hub.document_in(w, p.address.clone()));
        }
    }
}

/// Who document `d` in context `c` is, as this engine says it to the next.
fn identity(c: &tree::BrowsingContext, d: Given) -> Identity {
    let me = crate::frame_identity::get();
    let top_url = me.as_ref().map_or_else(crate::js::page_url, |i| i.top_url.clone());
    let parent = c.parent.unwrap_or(TOP);
    let site = crate::security::origin::site_of;
    let mut ancestors: Vec<String> = tree::ancestors(c.id).into_iter().map(url_of).collect();
    ancestors.extend(me.as_ref().map(|i| i.ancestors.clone()).unwrap_or_default());
    let mut ancestor_origins: Vec<String> = tree::ancestors(c.id).into_iter().map(origin_of).collect();
    ancestor_origins.extend(me.as_ref().map(|i| i.ancestor_origins.clone()).unwrap_or_default());
    crate::security::sync();
    // `allow` as it is now, when the document is loaded: what a script makes of it later counts when it is loaded again.
    let of_src = c.container.is_none_or(|el| dom::attr_value(el, "srcdoc").is_some() || dom::attr_value(el, "src").is_none_or(|s| {
        let s = crate::images::resolve(&dom::base_url(document_of(parent)), s.trim());
        !s.starts_with("http") || crate::security::origin::Origin::of(&s).same_origin(&crate::security::origin::Origin::of(d.url))
    }));
    let allow = c.container.and_then(|el| dom::attr_value(el, "allow")).unwrap_or_default();
    let clipboard = me.as_ref().is_none_or(|i| i.clipboard) && crate::js::clipboard::allow_gives(&allow, d.origin, &origin_of(parent), of_src);
    Identity {
        origin: (!d.origin.starts_with("null") && d.origin != "file://").then(|| d.origin.to_string()),
        known_as: if d.origin.starts_with("null#") { d.origin.to_string() } else { tree::nobody() },
        foreign_between: me.as_ref().is_some_and(|i| i.foreign_between || i.origin.as_deref().map(site) != Some(site(&top_url))),
        top_url,
        base: dom::base_url(document_of(parent)),
        policies: crate::security::current_policies(),
        sandbox: d.sandbox,
        name: tree::get(c.id).map(|c| c.name).unwrap_or_default(),
        charset: d.charset.to_string(),
        ancestors,
        ancestor_origins,
        clipboard,
        refused: crate::security::refused_record(),
        // What has no address of its own is where its maker is.
        space: if d.url.starts_with("http") { d.headers.iter().find(|h| h.0 == crate::security::address::FIELD).and_then(|h| crate::security::address::Space::named(&h.1)) } else { crate::security::page_space() },
    }
}

fn start(c: &tree::BrowsingContext, d: Given, place: Place) -> Result<Remote, String> {
    let wid = tree::wid_of(c.id).ok_or("no window")?;
    let hub = tree::with_post(|p| p.hub.clone());
    hub.shows(wid, d.origin, d.sandbox);
    // Its script may ask for its size at once, so the page is laid out for it now; a frame inside a frame of this engine has the
    // size its attributes give, as it is painted.
    let el = c.container.ok_or("no container")?;
    let laid = if c.parent == Some(TOP) { content_box(el) } else { None };
    let size = laid.or_else(|| tree::replaced_size(&dom::node_ref(el))).unwrap_or((300.0, 150.0));
    let size = ((size.0.round() as u32).clamp(1, 4096), (size.1.round() as u32).clamp(1, 4096));
    Remote::start(&hub, wid, place, size, crate::js::page(|p| p.behind), Document { url: d.url.to_string(), html: d.markup.to_string(), identity: identity(c, d), headers: d.headers.to_vec() })
}

/// The content box of `<iframe>` `el` of the page as it is now, unless it has none to see.
fn content_box(el: usize) -> Option<(f32, f32)> {
    crate::js::cssom::with_layout(|f| {
        let l = f.tree.taffy.layout(*f.tids.get(&NodeId(el))?).ok()?;
        let (p, b) = (l.padding, l.border);
        Some((l.size.width - p.left - p.right - b.left - b.right, l.size.height - p.top - p.bottom - b.top - b.bottom))
    })
    .filter(|s| s.0 >= 1.0 && s.1 >= 1.0)
}

/// Most letters one turn of the event loop reads.
const PER_TURN: usize = 256;

/// Reads the letters that came, each as a task. Returns how many.
pub(super) fn service(vm: &mut Vm) -> usize {
    if !tree::has_post() {
        return 0;
    }
    let mut n = 0;
    while n < PER_TURN {
        let Some(l) = tree::with_post(|p| p.take()) else { break };
        n += 1;
        let Some(id) = tree::by_wid(l.to) else { continue };
        // What a frame's engine says of its frame holds while it is the one that shows it.
        let current = tree::remote(id, |r| r.engine == l.engine).unwrap_or(false);
        match l.mail {
            Mail::Console(level, text) => crate::js::host::console_out(level, &text),
            Mail::Loaded if current => loaded(vm, id),
            Mail::Focus => give_focus(vm, &l, id),
            Mail::NotUsed(n) if current => crate::frame_scroll::not_used(id, l.engine, n),
            Mail::Wrote(text, by_command) if current => crate::js::clipboard::frame_wrote(id, text, by_command),
            Mail::Open { url, origin } if current => tab::frame_asks(id, url, origin),
            Mail::Copied(n, text) if current => crate::frame_copy::arrived(id, l.engine, n, text),
            Mail::Failed(why) if current => failed(vm, id, &why),
            Mail::Navigate { url, origin } => navigate(l.from, l.to, id, url, origin, current),
            Mail::Message { origin, wanted, data, ports } if !tree::is_remote(id) => message::arrived(vm, id, l.from, [&origin, &data, &ports], wanted.as_deref()),
            _ => {}
        }
    }
    n
}

/// A frame gives the focus to window `id` (Chromium, focus2.txt): one that has it by this page's own record when the letter comes,
/// not by its word; to the document around it or to a frame beside it, and to the window alone, nothing in it. Any other letter is
/// dropped, and nobody is told.
fn give_focus(vm: &mut Vm, l: &crate::frame_mail::Letter, id: ContextId) {
    let holds = tree::by_wid(l.from).is_some_and(|f| follow::focused_window() == Some(f) && tree::remote(f, |r| r.engine == l.engine) == Some(true));
    let up = tree::by_wid(l.from).and_then(tree::get).and_then(|c| c.parent);
    let near = up.is_some() && (up == Some(id) || tree::get(id).and_then(|c| c.parent) == up);
    if holds && near {
        follow::focus_window(vm, id);
    }
}

/// Window `to`, context `id` here, is asked by one of window `from` to show `url`.
fn navigate(from: Wid, to: Wid, id: ContextId, url: String, origin: String, current: bool) {
    if from == to && !current {
        return; // the document that asked is gone already
    }
    if id == TOP {
        crate::js::stage_navigation(url, Some(origin));
    } else {
        queue_nav_by(id, url, origin);
    }
}

/// The iframe load event steps (HTML 4.8.5) for a document that loaded in an engine of its own.
fn loaded(vm: &mut Vm, id: ContextId) {
    tree::remote(id, |r| r.loaded = true);
    tree::update(id, |c| c.readiness = Readiness::Complete);
    if let Some(el) = tree::get(id).filter(container_live).and_then(|c| c.container) {
        events::fire_simple(vm, TargetKey::Node(el), "load", false, false);
        crate::js::checkpoint(vm);
    }
}

/// The engine of context `id` is gone: its document is shown here, as one that may run nothing.
fn failed(vm: &mut Vm, id: ContextId, why: &str) {
    crate::ledger::record_dom(&format!("frame-engine-failed:{}", crate::js::clip(why, 64)));
    let Some(r) = tree::set_remote(id, None) else { return };
    let Some(c) = tree::get(id) else { return };
    home(id);
    JS.with(|j| j.borrow_mut().get_mut(&id).map(|j| j.refused = Some("its engine failed")));
    let d = r.document.clone();
    drop(r);
    show(vm, id, Given { url: &d.url, markup: &d.html, charset: "UTF-8", origin: &c.origin, sandbox: c.sandbox, headers: &d.headers }, "text/html");
}
