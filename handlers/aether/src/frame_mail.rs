// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-REALM (LEDGER SR1743): the one road between a page and the engines of its frames.
//!
//! CHARTER: Aether, engine (no JavaScript type is named here; `js/frames_remote.rs` is the script half).
//!
//! A page and all the frames under it, whichever engine they are in, are windows of one [`Hub`]. It knows what any origin may
//! know of a window (HTML 7.2.3.3): its parent, its children in order, whether it is there; and where its engine takes
//! letters. A [`Letter`] is text. No node, no wrapper and no page state crosses, and nothing is asked and waited for, so an
//! engine that loops for ever holds up nobody.
//!
//! What the hub says of a frame (its sandbox, that a person has clicked in it) is written by the engine around it and read by
//! the engine a letter comes to: a frame cannot say it of itself.

use crate::frames::Sandbox;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};

/// A window, named the same in every engine of a page. Never used again.
pub type Wid = u64;

/// Most engines of their own the frames of one page may have, at every depth. A frame past it is shown and runs no script.
pub const MAX_ENGINES: usize = 8;

/// Letters an engine may have waiting before a frame that writes to it waits too, and how long it waits.
const FULL: usize = 1024;
const FULL_WAIT_MS: u64 = 1000;

#[derive(Clone, Debug, PartialEq)]
pub enum Mail {
    /// `postMessage`: the sender's origin, the origin it is meant for (None: any), and the message as `__msg_pack` makes it.
    Message { origin: String, wanted: Option<String>, data: String, ports: String },
    /// The window is to show `url`, asked by a document of `origin`.
    Navigate { url: String, origin: String },
    /// The frame's document has loaded.
    Loaded,
    /// Its engine did not use the step of that name: a scroll that moved nothing there (SR1772).
    NotUsed(u64),
    /// The text its document has selected, asked for by the copy step of that name (SR1888).
    Copied(u64, String),
    /// Its page put this text on the clipboard (SR1889); true: by `execCommand('copy')`, which needs no `allow` (SR1945).
    Wrote(String, bool),
    /// A document of `origin` in it asks for a tab that shows `url` (SR1950). What else counts the reader knows by itself.
    Open { url: String, origin: String },
    /// The window is to have the focus, asked by a frame that has it (SR1774).
    Focus,
    /// The frame's engine is gone: why.
    Failed(String),
    /// A line of the frame's console.
    Console(u8, String),
}

#[derive(Debug)]
pub struct Letter {
    pub from: Wid,
    pub to: Wid,
    /// The engine that wrote it (a letter of an engine that has been replaced is known by it).
    pub engine: u64,
    pub mail: Mail,
}

/// Where an engine takes its letters.
#[derive(Clone)]
pub struct Address {
    pub engine: u64,
    tx: Sender<Letter>,
    waiting: Arc<AtomicUsize>,
    /// Wakes an engine that sleeps between its frames.
    bell: Option<Bell>,
}

/// Rung when something was put where an engine that sleeps between its frames will look.
pub type Bell = Arc<dyn Fn() + Send + Sync>;

struct Window {
    parent: Option<Wid>,
    children: Vec<Wid>,
    /// The engine its document is in, and the one its `<iframe>` is in (the same for a page and for what is in the page's engine).
    document: Address,
    container: Address,
    sandbox: Option<Sandbox>,
    /// The origin of the document it shows, as `crate::frames` has it.
    origin: String,
    /// A person has clicked or typed in it.
    used: bool,
}

/// The windows of one page.
pub struct Hub {
    windows: Mutex<HashMap<Wid, Window>>,
    engines: AtomicUsize,
    pub top: Wid,
}

static NEXT: AtomicU64 = AtomicU64::new(1);

fn next() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// An engine's mailbox.
pub struct Post {
    pub hub: Arc<Hub>,
    pub address: Address,
    /// The window of the engine's own top document.
    pub me: Wid,
    rx: Receiver<Letter>,
}

fn mailbox(bell: Option<Bell>) -> (Address, Receiver<Letter>) {
    let (tx, rx) = channel();
    (Address { engine: next(), tx, waiting: Arc::new(AtomicUsize::new(0)), bell }, rx)
}

impl Post {
    /// The page's own.
    pub fn of_page() -> Post {
        let (address, rx) = mailbox(None);
        let me = next();
        let top = Window { parent: None, children: Vec::new(), document: address.clone(), container: address.clone(), sandbox: None, origin: String::new(), used: false };
        Post { hub: Arc::new(Hub { windows: Mutex::new(HashMap::from([(me, top)])), engines: AtomicUsize::new(0), top: me }), address, me, rx }
    }

    /// The mailbox of a frame's engine, whose window `me` is in the hub already. Letters to the window come here from now on.
    pub fn of_frame(hub: Arc<Hub>, me: Wid, bell: Bell) -> Post {
        let (address, rx) = mailbox(Some(bell));
        hub.document_in(me, address.clone());
        Post { hub, address, me, rx }
    }

    pub fn take(&self) -> Option<Letter> {
        let l = self.rx.try_recv().ok()?;
        self.address.waiting.fetch_sub(1, Ordering::Relaxed);
        Some(l)
    }

    pub fn waiting(&self) -> bool {
        self.address.waiting.load(Ordering::Relaxed) > 0
    }

    /// Sends `mail` from window `from` to window `to`.
    pub fn send(&self, from: Wid, to: Wid, mail: Mail) {
        self.hub.send(Letter { from, to, engine: self.address.engine, mail }, &self.address);
    }
}

/// One of the page's [`MAX_ENGINES`]: given back when it is dropped, which is when the thread that had it has ended.
pub struct Slot(Arc<Hub>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.engines.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Hub {
    fn windows(&self) -> MutexGuard<'_, HashMap<Wid, Window>> {
        self.windows.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn slot(self: &Arc<Hub>) -> Option<Slot> {
        self.engines.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| (n < MAX_ENGINES).then_some(n + 1)).ok()?;
        Some(Slot(self.clone()))
    }

    /// How many engines the page's frames have.
    pub fn engines(&self) -> usize {
        self.engines.load(Ordering::SeqCst)
    }

    /// A new window under `parent`, its document and its container in the engine at `address`.
    pub fn add(&self, parent: Option<Wid>, address: &Address) -> Wid {
        let id = next();
        let mut w = self.windows();
        w.insert(id, Window { parent, children: Vec::new(), document: address.clone(), container: address.clone(), sandbox: None, origin: String::new(), used: false });
        if let Some(p) = parent.and_then(|p| w.get_mut(&p)) {
            p.children.push(id);
        }
        id
    }

    /// The children of `id` in tree order.
    pub fn order(&self, id: Wid, children: Vec<Wid>) {
        if let Some(w) = self.windows().get_mut(&id) {
            w.children = children;
        }
    }

    /// The document of `id` is in the engine at `address`; what was under the one before it is gone.
    pub fn document_in(&self, id: Wid, address: Address) {
        let mut w = self.windows();
        let below = w.get_mut(&id).map(|x| {
            (x.document, x.used) = (address, false);
            std::mem::take(&mut x.children)
        });
        below.unwrap_or_default().into_iter().for_each(|k| forget(&mut w, k));
    }

    /// Window `id` shows a document of `origin` under the sandbox `s`.
    pub fn shows(&self, id: Wid, origin: &str, s: Option<Sandbox>) {
        if let Some(w) = self.windows().get_mut(&id) {
            (w.origin, w.sandbox) = (origin.to_string(), s);
        }
    }

    /// Whether window `id`, or one around it, shows a document of the origin of `of`'s.
    pub fn around_is_of(&self, id: Wid, of: Wid) -> bool {
        let w = self.windows();
        let Some(origin) = w.get(&of).map(|x| x.origin.clone()) else { return false };
        let mut at = w.get(&id);
        while let Some(x) = at {
            if crate::frames::same_origin(&x.origin, &origin) {
                return true;
            }
            at = x.parent.and_then(|p| w.get(&p));
        }
        false
    }

    pub fn sandbox(&self, id: Wid) -> Option<Sandbox> {
        self.windows().get(&id)?.sandbox
    }

    /// A person used window `id`, said by the engine that gave it the event; and whether one did.
    pub fn use_it(&self, id: Wid) {
        if let Some(w) = self.windows().get_mut(&id) {
            w.used = true;
        }
    }

    pub fn used(&self, id: Wid) -> bool {
        self.windows().get(&id).is_some_and(|w| w.used)
    }

    pub fn remove(&self, id: Wid) {
        let mut w = self.windows();
        if let Some(p) = w.get(&id).and_then(|x| x.parent) {
            if let Some(p) = w.get_mut(&p) {
                p.children.retain(|k| *k != id);
            }
        }
        forget(&mut w, id);
    }

    pub fn exists(&self, id: Wid) -> bool {
        self.windows().contains_key(&id)
    }

    pub fn parent(&self, id: Wid) -> Option<Wid> {
        self.windows().get(&id)?.parent
    }

    pub fn children(&self, id: Wid) -> Vec<Wid> {
        self.windows().get(&id).map(|w| w.children.clone()).unwrap_or_default()
    }

    /// Whether `id` is `above` or anywhere under it.
    pub fn is_within(&self, id: Wid, above: Wid) -> bool {
        let w = self.windows();
        let mut at = Some(id);
        while let Some(x) = at {
            if x == above {
                return true;
            }
            at = w.get(&x).and_then(|x| x.parent);
        }
        false
    }

    /// A letter goes to the engine that answers for it: a navigation, and what a frame's engine reports, to the one the
    /// `<iframe>` is in; a message to the one the document is in. A frame (its own address `by` has a bell) that writes faster
    /// than the reader reads waits, and past [`FULL_WAIT_MS`] the letter is lost: a page's memory is not a frame's to fill.
    pub fn send(&self, l: Letter, by: &Address) -> bool {
        let to = {
            let w = self.windows();
            let Some(x) = w.get(&l.to) else { return false };
            if matches!(l.mail, Mail::Message { .. }) { x.document.clone() } else { x.container.clone() }
        };
        if by.bell.is_some() && to.engine != by.engine {
            let end = std::time::Instant::now() + std::time::Duration::from_millis(FULL_WAIT_MS);
            while to.waiting.load(Ordering::Relaxed) >= FULL {
                if std::time::Instant::now() > end || crate::remote_frame::killed() {
                    crate::ledger::record_js("frame-letter-lost:the reader is full");
                    return false;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        to.waiting.fetch_add(1, Ordering::Relaxed);
        if to.tx.send(l).is_err() {
            to.waiting.fetch_sub(1, Ordering::Relaxed);
            return false;
        }
        if let Some(b) = &to.bell {
            b();
        }
        true
    }
}

fn forget(w: &mut HashMap<Wid, Window>, id: Wid) {
    if let Some(x) = w.remove(&id) {
        x.children.into_iter().for_each(|k| forget(w, k));
    }
}
