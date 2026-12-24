// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-CORS (LEDGER SR1773): the document of a frame, asked for as a navigation is and not as a script's request.
//!
//! The page's thread decides (where from, by which policies, with which cookies) and a thread of its own asks; the page's thread
//! takes the answer, if the frame still waits for that one, and decides again (may this page show it). Script around the frame is
//! told that it loaded, whatever became of it, and nothing else.

use super::*;
use crate::api::fetch::{fetch_frame, Got};
use crate::security::{frame_load, RequestContext};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};

/// Most documents of frames one page has on the way at once, and all pages of this program; the rest wait their turn.
pub const AT_ONCE: usize = 6;
const AT_ONCE_IN_ALL: usize = 24;
static IN_ALL: AtomicUsize = AtomicUsize::new(0);

struct Load {
    n: u64,
    ctx: ContextId,
    url: String,
    asks: RequestContext,
}

struct Answer {
    n: u64,
    ctx: ContextId,
    got: Result<Got, String>,
    /// What the policies refused on the way, for this page's console.
    refused: Vec<(String, String)>,
}

/// The documents this engine's frames wait for.
#[derive(Default)]
pub struct Loads {
    queue: VecDeque<Load>,
    /// Which load each frame waits for: the answer to any other is dropped.
    waits: HashMap<ContextId, u64>,
    last: u64,
    under_way: usize,
    post: Option<(Sender<Answer>, Receiver<Answer>)>,
}

impl Loads {
    pub fn any(&self) -> bool {
        !self.waits.is_empty()
    }
}

/// The answer goes back whatever happens to the thread.
struct Back(Option<Sender<Answer>>, u64, ContextId);

impl Back {
    fn give(&mut self, (got, refused): (Result<Got, String>, Vec<(String, String)>)) {
        if let Some(tx) = self.0.take() {
            IN_ALL.fetch_sub(1, Ordering::SeqCst);
            let _ = tx.send(Answer { n: self.1, ctx: self.2, got, refused });
        }
    }
}

impl Drop for Back {
    fn drop(&mut self) {
        self.give((Err("the thread that asked for it ended".into()), Vec::new()));
    }
}

/// Context `id` waits for no document any more.
pub(super) fn forget(id: ContextId) {
    tree::loads(|l| {
        l.waits.remove(&id);
        l.queue.retain(|q| q.ctx != id);
    });
}

/// How a document in context `c` is asked for: by the page's document, or by `by`, the document that is in it now.
fn asking(c: &tree::BrowsingContext, by: Option<&str>) -> RequestContext {
    let mut asks = frame_load::context(if c.container.is_some() { "iframe" } else { "document" });
    if let Some(by) = by.filter(|_| asks.has_page) {
        asks.client_origin = crate::security::origin::Origin::of(by);
        asks.referrer = Some(c.url.clone()).filter(|u| u.starts_with("http") && tree::same_origin(&tree::url_origin(u), by));
    }
    if let Some(p) = c.container.and_then(|el| dom::attr_value(el, "referrerpolicy")).and_then(|v| crate::security::referrer::ReferrerPolicy::parse_token(&v.trim().to_ascii_lowercase())) {
        asks.referrer_policy = p;
    }
    asks
}

/// Asks for the document at `url` (http or https) for context `c`. False: it is refused already.
pub(super) fn begin(c: &tree::BrowsingContext, url: &str, by: Option<&str>) -> bool {
    forget(c.id);
    let asks = asking(c, by);
    let Ok(url) = asks.precheck(url, "GET") else { return false };
    tree::loads(|l| {
        l.last += 1;
        l.waits.insert(c.id, l.last);
        l.queue.push_back(Load { n: l.last, ctx: c.id, url, asks });
    });
    pump();
    true
}

/// Whether the page's policies let a frame show `url`, which is not fetched (`data:`, `blob:`).
pub(super) fn may_show(c: &tree::BrowsingContext, url: &str) -> bool {
    asking(c, None).check_hop(url, false).is_ok()
}

/// Starts what may start.
fn pump() {
    while let Some((load, tx)) = tree::loads(|l| {
        if l.under_way >= AT_ONCE || l.queue.is_empty() || IN_ALL.fetch_add(1, Ordering::SeqCst) >= AT_ONCE_IN_ALL && { IN_ALL.fetch_sub(1, Ordering::SeqCst); true } {
            return None;
        }
        l.under_way += 1;
        let tx = l.post.get_or_insert_with(channel).0.clone();
        Some((l.queue.pop_front()?, tx))
    }) {
        let mut back = Back(Some(tx), load.n, load.ctx);
        // A thread that cannot start drops `back` with the rest, and that is its answer.
        let _ = std::thread::Builder::new().name("aether-frame-load".into()).spawn(move || back.give(crate::security::collecting(|| fetch_frame(&load.url, load.asks))));
    }
}

/// Shows the documents that came. Returns how many.
pub(super) fn service(vm: &mut Vm) -> usize {
    let mut n = 0;
    while let Some(a) = tree::loads(|l| {
        let a = l.post.as_ref()?.1.try_recv().ok()?;
        l.under_way -= 1;
        Some(a)
    }) {
        n += 1;
        crate::security::say(a.refused);
        let mine = tree::loads(|l| l.waits.get(&a.ctx) == Some(&a.n) && l.waits.remove(&a.ctx).is_some());
        if mine {
            arrived(vm, a.ctx, a.got);
        }
    }
    pump();
    n
}

fn arrived(vm: &mut Vm, id: ContextId, got: Result<Got, String>) {
    let Some(c) = tree::get(id).filter(container_live) else { return };
    let got = match got {
        Ok(g) => g,
        Err(_) => return refused(vm, &c),
    };
    if got.stays {
        return; // no document came: the one that is there stays, and nothing is told
    }
    let r = &got.document;
    // An own window's document is embedded in nothing.
    if c.container.is_some() && !frame_load::may_embed(&around(id), &r.url, &got.headers) {
        return refused(vm, &c);
    }
    let own = Sandbox::within(sandbox_of(&c), frame_load::sandbox(&got.headers).map(|v| Sandbox::parse(&v)));
    let (markup, origin) = (markup_for(r), tree::url_origin(&r.url));
    let ctype = if r.content_type.is_empty() { "text/html" } else { &r.content_type };
    enter(vm, &c, remote::Given { url: &r.url, markup: &markup, charset: r.charset, origin: &origin, sandbox: own, headers: &got.headers }, ctype);
}

/// Context `c` shows nothing, of nobody's origin: what was refused and what did not come are one to script, and both have loaded.
pub(super) fn refused(vm: &mut Vm, c: &tree::BrowsingContext) {
    crate::ledger::record_dom("frame-document-not-shown");
    let url = c.container.and_then(|el| dom::attr_value(el, "src")).and_then(|v| dom::resolve_url(document_of(c.parent.unwrap_or(TOP)), v.trim())).unwrap_or_else(|| c.url.clone());
    enter(vm, c, remote::Given { url: &url, markup: "", charset: "UTF-8", origin: "null", sandbox: sandbox_of(c), headers: &[] }, "text/html");
}

/// The origins of the documents around context `id`, the nearest first, up to the page.
fn around(id: ContextId) -> Vec<String> {
    let mut v: Vec<String> = tree::ancestors(id).into_iter().map(origin_of).collect();
    v.extend(crate::frame_identity::get().map(|i| i.ancestor_origins).unwrap_or_default());
    v.iter_mut().filter(|o| o.starts_with("null")).for_each(|o| *o = "null".into());
    v
}
