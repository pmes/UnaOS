// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-REALM (LEDGER SR1743): a frame's document of another origin, in an engine of its own on a thread of its own.
//!
//! CHARTER: Aether, engine.
//!
//! Every store of the engine is either in the `AetherEngine` or per thread, so a second thread is a second everything:
//! interface objects, page state, fonts and images in hand, policies, clock. What the page around it keeps is a [`Remote`]:
//! where to send it an [`Order`], the last picture it painted, and whether it works. What the frame has to say comes by
//! letter (`frame_mail`). The thread shows one document and ends with it; the next document gets a new one.
//!
//! A panic in it ends it and nothing else ([`Mail::Failed`]: the page shows the document without script then). When it is no
//! longer wanted its kill flag stops script at the next instruction (`Vm::interrupt`); a slot of the page's
//! [`MAX_ENGINES`](crate::frame_mail::MAX_ENGINES) goes from the thread that ends to the one that takes its place, so there
//! are never more engines at work than slots.

use crate::frame_identity::Identity;
use crate::frame_mail::{Hub, Mail, Post, Slot, Wid};
use crate::frames::ChildSurface;
use crate::AetherEngine;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A frame of the screen, and the longest an engine with nothing to do sleeps between two looks around.
const FRAME_MS: u64 = 16;
const IDLE_MS: u64 = 128;
/// The same behind another tab.
const BEHIND_MS: u64 = 1000;
/// A timer due within this is work to wait for (`event_loop::settle`), as a worker's is.
const SOON_MS: f64 = 100.0;
/// Most console lines a frame passes on to the page's console.
const CONSOLE_MAX: usize = 500;

/// What the engine around a frame asks of it.
#[derive(Clone, Debug)]
pub enum Order {
    /// What the person did, its point counted from the frame's own corner (SR1744).
    Event(crate::api::events::Event),
    /// A key and the text it makes: one order, or the frame's engine might take a turn between them and send the key's `keyup`.
    Key { n: u64, key: String, text: Option<String>, fixed: bool },
    /// Tab comes into it, as step `n` (SR1774).
    Tab { n: u64, backward: bool },
    /// The wheel over it, as step `n` (SR1772); `fixed`: its `<iframe>` says `scrolling=no`.
    Wheel { n: u64, by: (f64, f64), fixed: bool },
    /// Ctrl+A with the focus in it.
    SelectAll,
    /// Ctrl+C with the focus in it, as step `n` (SR1888).
    Copy { n: u64 },
    /// The person pasted this with the focus in it (SR1890).
    Paste(String),
    /// The pointer went out of the frame, to there.
    Leave(f64, f64),
    /// The frame's window has the focus now, or has it no more.
    Focus(bool),
    /// The tab it is in is in front, or is not (SR1947).
    Shown(bool),
    /// The content box of its `<iframe>`.
    Size(u32, u32),
    /// Something waits where the engine looks at every turn: a letter, a port's message.
    Look,
    /// The kill flag is up.
    Wake,
}

/// The document an engine is started for.
#[derive(Clone)]
pub struct Document {
    pub url: String,
    pub html: String,
    pub identity: Identity,
    pub headers: Vec<(String, String)>,
}

/// What both threads read.
#[derive(Default)]
struct State {
    kill: Arc<AtomicBool>,
    /// The frame has something to do that a page waiting for quiet waits for.
    busy: AtomicBool,
    /// Orders sent and not yet carried out.
    owed: AtomicUsize,
    /// How often it has looked around.
    turns: AtomicUsize,
    /// The newest picture the page has not taken yet: one place, never a queue.
    picture: Mutex<Option<(u32, u32, Vec<u8>)>>,
    /// The cursor it asks for, when that changed.
    cursor: Mutex<Option<String>>,
}

/// A frame's engine, as the engine around it holds it. Dropped, the frame is over.
pub struct Remote {
    pub wid: Wid,
    /// Its engine's name in letters; a letter of the one before it is not this one's.
    pub engine: u64,
    orders: Sender<Order>,
    state: Arc<State>,
    back: Option<Receiver<Slot>>,
    pub size: (u32, u32),
    pub picture: Option<ChildSurface>,
    pub loaded: bool,
    pub cursor: Option<String>,
    /// When the person last pressed or typed in it, by what this engine gave it.
    pub given: Option<std::time::Instant>,
    /// What that was, until a tab came of it (SR1950).
    pub acted: Option<crate::js::window::frames::Acted>,
    /// Kept for the day the engine fails: the document is then shown without script.
    pub document: Document,
}

thread_local! {
    /// On a frame's thread: its kill flag, and its mailbox until the browsing-context tree takes it (`frames::reset`).
    static KILL: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
    static POST: Cell<Option<Post>> = const { Cell::new(None) };
}

/// The flag that stops this thread's script, when the thread is a frame's.
pub fn kill_flag() -> Option<Arc<AtomicBool>> {
    KILL.with(|k| k.borrow().clone())
}

pub fn killed() -> bool {
    KILL.with(|k| k.borrow().as_ref().is_some_and(|k| k.load(Ordering::Relaxed)))
}

pub fn take_post() -> Option<Post> {
    POST.with(Cell::take)
}

thread_local! {
    /// Test only: the next engine this thread starts 1 has no thread, 2 panics while it starts, 3 panics once its document has
    /// loaded.
    static FAULT: Cell<u8> = const { Cell::new(0) };
}

#[doc(hidden)]
pub fn fault_next(kind: u8) {
    FAULT.with(|f| f.set(kind));
}

/// Where the slot of the new engine comes from.
pub enum Place {
    Free(Slot),
    /// The engine this one takes the place of gives its own back when it has ended.
    After(Receiver<Slot>),
}

impl Remote {
    /// Starts an engine for `document` in window `wid`. On Err there is none, and nothing was changed.
    pub fn start(hub: &Arc<Hub>, wid: Wid, place: Place, size: (u32, u32), behind: bool, document: Document) -> Result<Remote, String> {
        let fault = FAULT.with(Cell::take);
        let (orders, inbox) = channel();
        let (give, back) = channel();
        let state = Arc::new(State::default());
        state.busy.store(true, Ordering::SeqCst);
        let bell: crate::frame_mail::Bell = {
            let (st, orders) = (state.clone(), orders.clone());
            Arc::new(move || {
                st.owed.fetch_add(1, Ordering::SeqCst);
                if orders.send(Order::Look).is_err() {
                    st.owed.fetch_sub(1, Ordering::SeqCst);
                }
            })
        };
        if fault == 1 {
            return Err("no thread (a test)".into());
        }
        // The mailbox is there before the thread is: what is sent to the window from now on waits for the document.
        let post = Post::of_frame(hub.clone(), wid, bell.clone());
        let (engine, hub, st, doc) = (post.address.engine, hub.clone(), state.clone(), document.clone());
        let thread = move || {
            let slot = match place {
                Place::Free(s) => Some(s),
                Place::After(r) => r.recv().ok().or_else(|| hub.slot()),
            };
            let address = post.address.clone();
            let failed = |why: &str| {
                if !st.kill.load(Ordering::SeqCst) {
                    hub.send(crate::frame_mail::Letter { from: wid, to: wid, engine, mail: Mail::Failed(why.into()) }, &address);
                }
            };
            if slot.is_none() {
                failed("there is no room for its engine");
            } else if !st.kill.load(Ordering::SeqCst) {
                KILL.with(|k| *k.borrow_mut() = Some(st.kill.clone()));
                crate::js::broadcast::set_bell(bell);
                POST.with(|p| p.set(Some(post)));
                crate::frame_identity::enter(doc.identity.clone());
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| live(&doc, (size, behind), &inbox, &st, wid, fault))).is_err() {
                    failed("its engine stopped");
                }
            }
            st.busy.store(false, Ordering::SeqCst);
            if let Some(s) = slot {
                let _ = give.send(s);
            }
        };
        // The stack a page's own thread has room for, and what the cost was measured with.
        std::thread::Builder::new().name("aether-frame".into()).stack_size(16 << 20).spawn(thread).map_err(|e| e.to_string())?;
        Ok(Remote { wid, engine, orders, state, back: Some(back), size, picture: None, loaded: false, cursor: None, given: None, acted: None, document })
    }

    pub fn order(&self, o: Order) {
        self.state.owed.fetch_add(1, Ordering::SeqCst);
        if self.orders.send(o).is_err() {
            self.state.owed.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// Tells the frame the size of its box, when it is a new one.
    pub fn resize(&mut self, size: (u32, u32)) {
        if self.size != size {
            self.size = size;
            self.order(Order::Size(size.0, size.1));
        }
    }

    /// How often its engine has looked around for something to do.
    pub fn turns(&self) -> usize {
        self.state.turns.load(Ordering::SeqCst)
    }

    /// Whether it has not carried out all it was asked.
    pub fn behind(&self) -> bool {
        self.state.owed.load(Ordering::SeqCst) > 0
    }

    pub fn busy(&self) -> bool {
        self.state.busy.load(Ordering::SeqCst) || self.state.owed.load(Ordering::SeqCst) > 0
    }

    /// Takes the picture that came since the last call; true when there was one.
    pub fn take_picture(&mut self) -> bool {
        if let Some(c) = self.state.cursor.lock().unwrap_or_else(|e| e.into_inner()).take() {
            self.cursor = Some(c);
        }
        let Some((width, height, pixels)) = self.state.picture.lock().unwrap_or_else(|e| e.into_inner()).take() else { return false };
        self.picture = Some(ChildSurface { width, height, pixels: Rc::new(pixels) });
        true
    }

    /// Ends the frame; its slot comes by the answer.
    pub fn end(mut self) -> Option<Receiver<Slot>> {
        self.back.take()
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.state.kill.store(true, Ordering::SeqCst);
        let _ = self.orders.send(Order::Wake);
    }
}

/// The frame's life: its document is loaded, and then the loop a shell runs for a page, with orders for events and letters
/// for what a shell would do.
fn live(doc: &Document, (size, behind): ((u32, u32), bool), inbox: &Receiver<Order>, st: &State, wid: Wid, fault: u8) {
    assert!(fault != 2, "a test");
    let mut e = AetherEngine::new();
    (e.width, e.height) = size;
    e.behind = behind;
    e.surface = vec![255; size.0 as usize * size.1 as usize * 4];
    if doc.url.starts_with("http") {
        crate::security::set_document_headers(&doc.url, &doc.headers); // its own policies, by the address it came from
    }
    e.load_html(&doc.url, &doc.html, true);
    let say = |e: &AetherEngine, mail: Mail| {
        let _pg = crate::js::scope(&e.js_engine);
        crate::frames::with_post(|p| p.send(wid, wid, mail));
    };
    let (mut loaded, mut lines, mut nap, mut shown) = (false, 0, FRAME_MS, false);
    let mut first = None;
    loop {
        // The orders that are here, then one look around.
        let mut done = 0;
        for o in first.take().into_iter().chain(inbox.try_iter()) {
            if carry_out(&mut e, o) {
                done += 1;
            }
        }
        if st.kill.load(Ordering::SeqCst) {
            return;
        }
        let dirty = e.tick();
        // Playing and copying to the clipboard are the shell's, and no shell hears a frame: refused by silence, and named.
        if !e.take_media_requests().is_empty() {
            crate::ledger::record_dom("frame-media-not-played");
        }
        if let Some(nav) = e.take_pending_nav() {
            if nav.body.is_some() {
                crate::js::host::console_out(1, "Aether does not send a POST form from a frame of another origin yet.");
            } else {
                let origin = crate::frame_identity::context_origin().unwrap_or_default();
                say(&e, Mail::Navigate { url: nav.url, origin });
            }
        }
        let new: Vec<(u8, String)> = crate::js::page(|p| p.console.iter().skip(lines).take(CONSOLE_MAX.saturating_sub(lines)).cloned().collect());
        lines += new.len();
        new.into_iter().for_each(|(level, text)| say(&e, Mail::Console(level, text)));
        if dirty || !shown {
            shown = true;
            e.render_frame();
            *st.picture.lock().unwrap_or_else(|e| e.into_inner()) = Some((e.width, e.height, e.surface.clone()));
        }
        if let Some(c) = e.take_cursor_change() {
            *st.cursor.lock().unwrap_or_else(|e| e.into_inner()) = Some(c);
        }
        if !loaded && crate::js::page(|p| p.ready_state) == "complete" {
            loaded = true;
            say(&e, Mail::Loaded);
            assert!(fault != 3, "a test");
        }
        // How long until there is something to do.
        let vm = &e.js_engine.as_ref().expect("a loaded page has one").vm;
        let due = crate::event_loop::next_due(vm).map(|d| d - crate::event_loop::now_ms() as f64);
        let (tasks, frames) = crate::js::page(|p| (!p.tasks.is_empty(), !p.raf.is_empty() && !p.behind));
        // Work that is not on the clock is looked at more often than frames are painted: a page may be waiting for it.
        let work = !loaded || tasks || crate::js::net::active() || crate::workers::dedicated::busy(crate::js::broadcast::doc()) || crate::frames::busy() || e.owes_scroll();
        st.busy.store(work || frames || due.is_some_and(|d| d <= SOON_MS), Ordering::SeqCst);
        st.owed.fetch_sub(done, Ordering::SeqCst);
        nap = if dirty || work || frames { FRAME_MS } else { (nap * 2).min(IDLE_MS) };
        let wait = due.map_or(nap, |d| nap.min(d.max(0.0) as u64)).min(if work { crate::event_loop::NET_WAIT_MS } else { IDLE_MS });
        // Behind another tab with nothing under way it sleeps until a timer may run, or something comes.
        let wait = if e.behind && !work { due.map_or(BEHIND_MS, |d| (d.max(0.0).ceil() as u64).min(BEHIND_MS)) } else { wait };
        st.turns.fetch_add(1, Ordering::SeqCst);
        first = match inbox.recv_timeout(Duration::from_millis(wait)) {
            Ok(o) => Some(o),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if first.is_some() {
            nap = FRAME_MS;
        }
    }
}

fn step(e: &mut AetherEngine, n: u64, fixed: bool, wheel: Option<(f64, f64)>, key: Option<(String, Option<String>)>) {
    let used = e.take_step(n, fixed, wheel, key);
    answer(e, n, used);
}

fn answer(e: &AetherEngine, n: u64, used: bool) {
    if !used {
        let _pg = crate::js::scope(&e.js_engine);
        crate::frames::with_post(|p| p.send(p.me, p.me, Mail::NotUsed(n)));
    }
}

/// Carries out one order; true when it was counted as owed.
fn carry_out(e: &mut AetherEngine, o: Order) -> bool {
    match o {
        Order::Size(w, h) => {
            e.handle_event(crate::api::events::Event::Resize(w.max(1), h.max(1)));
            if let Some(js) = &mut e.js_engine {
                let _pg = js.scope();
                crate::js::events::fire_simple(&mut js.vm, crate::js::TargetKey::Window, "resize", false, false);
            }
        }
        Order::Event(ev) => {
            // A script may take the focus while the person presses on its page, as it could a moment later.
            crate::js::window::frames::pressing(matches!(ev, crate::api::events::Event::MouseDown(..)));
            e.handle_event(ev);
            crate::js::window::frames::pressing(false);
        }
        Order::Tab { n, backward } => {
            let used = e.take_tab(n, backward);
            answer(e, n, used);
        }
        Order::Key { n, key, text, fixed } => step(e, n, fixed, None, Some((key, text))),
        Order::Wheel { n, by, fixed } => step(e, n, fixed, Some(by), None),
        Order::SelectAll => e.select_all(),
        Order::Copy { n } => e.copy_step(n),
        Order::Paste(text) => e.paste(&text),
        Order::Leave(x, y) => e.pointer_left(x, y),
        Order::Focus(on) => {
            if let Some(js) = &mut e.js_engine {
                let _pg = js.scope();
                crate::js::window::frames::frame_focus(&mut js.vm, on);
            }
        }
        Order::Shown(shown) => e.set_shown(shown),
        Order::Look => {}
        Order::Wake => return false,
    }
    true
}
