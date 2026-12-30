// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERLOAD (LEDGER SR10730): a page's parts, which are its pictures and its icon, are fetched and decoded by the program's worker
// threads (thread.rs), so that the window's thread waits for no host and decodes no picture. The page itself comes by the same road
// (SR10735): [`fetch_page`] under a number of its own, [`page`] when it is there, [`forget`] when it is no longer wanted. It goes before
// any picture, and one worker is kept for the tab on view ([`Road::room`]), so that nothing else ever holds up a click there. The road of
// the parts, one page at a time by its number (sockets.rs says how many are on the network at once):
//
//   main.rs `load` -> [`begin`]: the page's pictures (30 at most) and its icon stand in the queue; the page is laid out and shown, each
//     picture an empty box of its `width` and `height`.
//   main.rs, each frame -> [`tend`]: a thread for each part that waits, [`HANDS`] at most; one that found nothing more to do has ended
//     and is joined.
//   the worker -> [`work`]: takes a part, fetches, decodes, leaves the result; the last page begun goes first.
//   main.rs, each frame -> [`take`]: what came since the last time, every [`BATCH_MS`] at most; the page is laid out once for all of it.
//
// A page's parts end with [`stop`] (Esc: what is still out has failed) or [`forget`] (the page is freed: a navigation, a reload, its tab
// closed). A result is left under the page's number and nowhere else, and a number is used once: what comes for a page that is gone is
// dropped. A part no longer wanted ends at its next wait. A page's network waits together have [`PARTS_MS`]; after that its other parts
// have failed, with no request, until the page is loaded again. Its pictures have [`PAGE_BYTES`], asked before each is decoded; what is
// counted is the heap's block for it (a power of two), and beside it what the decoder takes and the certificate store.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};
use html_core::Document;
use pixel_core::Image;

use crate::net;
use crate::net::clock;
use crate::net::Asker;
use crate::sockets;
use crate::thread::{self, Held, Lock, Thread, WORKERS};
use crate::{chrome, pdf, style, Line, Page};

/// The workers that everything has which the tab on view does not wait for: the pages of the tabs in the back, and parts. One is kept.
pub const BACK: usize = WORKERS - 1;
/// The workers of those that fetch pictures.
pub const HANDS: usize = BACK - 1;
/// The pictures of a page that are fetched (the host's cap).
const PICTURES: usize = 30;
/// What a page's parts wait for the network, together: waits side by side count once.
pub const PARTS_MS: u64 = 20_000;
/// The page is laid out again for its pictures this often at most.
pub const BATCH_MS: u64 = 250;
/// After the last part or the page came, Esc is still taken as meant for the loading.
pub const LATE_MS: u64 = 1_000;
/// The decoded pictures of one page, and of all tabs, in bytes of the heap ([`block`]); and all of them with one more under way and its
/// decoder. The program has 64 MiB for everything.
const PAGE_BYTES: u64 = 16 << 20;
const ALL_BYTES: u64 = 24 << 20;
const DECODE_BYTES: u64 = 32 << 20;
/// Kept for the certificate store beside that (net.rs `trust`), whether it is loaded or not: what it takes more comes off `DECODE_BYTES`.
const TRUST_ROOM: u64 = 12 << 20;
/// A JPEG larger than this is decoded at a part of its size, no smaller than twice the window; its coefficients have `JPEG_COEF`.
const JPEG_FULL: u64 = 4 << 20;
const JPEG_COEF: u64 = 16 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// The page itself.
    Page,
    /// The picture of the element with this index in the document.
    Picture(usize),
    Icon,
    /// The certificate store, for whatever asks for it first.
    Trust,
    /// The files of PDFs whose page is gone are to be removed (spool.rs); it belongs to no page.
    Files,
}

pub struct Picture {
    /// The size the file has, which is what the page is laid out by.
    pub size: (u32, u32),
    pub img: Image,
}

/// What became of a page: what came, and the address it came from in the end, or the code of what went wrong.
pub struct Fetched {
    pub got: Result<(pdf::Got, String), i64>,
    /// Its `Content-Type`, as the server said it.
    pub ctype: Option<String>,
    /// SR10656: the answer was a PDF, and this is why it is not here.
    pub lost: Option<&'static str>,
}

pub enum Got {
    Page(Fetched),
    Picture(Picture),
    /// The icon's size and its tile.
    Icon(u32, u32, Vec<u8>),
}

pub struct Done {
    pub want: Want,
    pub src: String,
    pub got: Result<Got, &'static [u8]>,
}

/// What came for a page. `last`: nothing more will; then how many pictures it has, and how many came.
pub struct Batch {
    pub done: Vec<Done>,
    pub last: Option<(usize, usize)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Host {
    /// Its first contact for this page is being made.
    Trying,
    There,
    /// It gave no answer; the code.
    Gone(i64),
}

/// The time a page's parts wait: from the first that waits to the last.
#[derive(Default)]
struct Waits {
    n: usize,
    since: u64,
    spent: u64,
}

impl Waits {
    fn begin(&mut self, now: u64) {
        if self.n == 0 {
            self.since = now;
        }
        self.n += 1;
    }
    fn end(&mut self, now: u64) {
        self.n = self.n.saturating_sub(1);
        if self.n == 0 {
            self.spent += now.saturating_sub(self.since);
        }
    }
    fn left(&self, now: u64) -> u64 {
        let running = if self.n > 0 { now.saturating_sub(self.since) } else { 0 };
        PARTS_MS.saturating_sub(self.spent + running)
    }
}

struct Rec {
    id: u64,
    /// The page's address, and who asks when it is the page that is wanted.
    url: String,
    by: Asker,
    /// In the page's order.
    queue: Vec<(Want, String)>,
    /// Queued or with a worker.
    owed: Vec<Want>,
    done: Vec<Done>,
    hosts: Vec<(String, u16, Host)>,
    waits: Waits,
    bytes: u64,
    /// The time its decoders took (`pixel_core::cost`): all of a page's pictures have `STILL_WORK` together (SR10624).
    work: u64,
    pictures: usize,
    came: usize,
    taken: u64,
    /// When the last part was settled.
    ended: u64,
}

impl Rec {
    fn settle(&mut self, want: Want, src: String, got: Result<Got, &'static [u8]>) {
        self.owed.retain(|w| *w != want);
        self.came += matches!(got, Ok(Got::Picture(_))) as usize;
        self.done.push(Done { want, src, got });
        self.ended = clock();
    }
    /// It is the page the tab on view waits for, and no worker has it.
    fn front(&self) -> bool {
        self.id == FRONT.load(Ordering::Relaxed) && self.queue.first().is_some_and(|q| q.0 == Want::Page)
    }
    /// The queued parts `which` names have failed.
    fn fail(&mut self, why: &'static [u8], which: impl Fn(&str) -> bool) {
        for (want, src) in core::mem::take(&mut self.queue) {
            if which(&src) {
                self.settle(want, src, Err(why));
            } else {
                self.queue.push((want, src));
            }
        }
    }
    /// The page has waited long enough: no request is made for it any more.
    fn spent(&mut self) {
        if self.waits.left(clock()) == 0 {
            self.fail(b"time", net::is_net);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hand {
    Free,
    Busy,
    /// It ends without another look at the road: to be joined.
    Leaving,
}

struct Road {
    recs: Vec<Rec>,
    hands: [Hand; WORKERS],
    doing: [Option<(u64, Want)>; WORKERS],
    /// What the worker does makes way for a page that waits.
    yields: [bool; WORKERS],
    /// The kernel had no thread: not asked again before this.
    again: u64,
}

impl Road {
    fn rec(&mut self, id: u64) -> Option<&mut Rec> {
        self.recs.iter_mut().find(|r| r.id == id)
    }
    /// How many more jobs that the tab on view does not wait for may begin, and how many of them parts. A page counts by where its tab is
    /// now: the one the tab on view waits for is not among them, whichever worker has it, and is again when the tab goes to the back.
    fn room(&self) -> (usize, usize) {
        let back = self.doing.iter().flatten().filter(|d| rank_of(**d) != sockets::FRONT);
        let (all, parts) = back.fold((0, 0), |(a, p), d| (a + 1, p + (d.1 != Want::Page) as usize));
        let all = BACK.saturating_sub(all);
        (all, HANDS.saturating_sub(parts).min(all))
    }
    /// The workers that run and have nothing yet: each takes what waits next.
    fn idle(&self) -> usize {
        self.hands.iter().zip(&self.doing).filter(|(h, d)| **h == Hand::Busy && d.is_none()).count()
    }
    /// The page the tab on view waits for finds no worker: each has a job, or the kernel has no thread for another.
    fn full(&self) -> bool {
        (clock() < self.again || !self.hands.contains(&Hand::Free) && !self.hands.contains(&Hand::Leaving)) && self.idle() == 0
    }
}

static ROAD: Lock<Road> = Lock::new(Road { recs: Vec::new(), hands: [Hand::Free; WORKERS], doing: [None; WORKERS], yields: [false; WORKERS], again: 0 });
/// The window's thread alone takes this one.
static THREADS: Lock<[Option<Thread>; WORKERS]> = Lock::new([const { None }; WORKERS]);
/// One picture is decoded at a time: what a decoder holds beside its picture is held once.
static DECODING: Lock<()> = Lock::new(());

// ---- the window's side ----------------------------------------------------------------------------------------------

impl Rec {
    fn new(id: u64, url: String, by: Asker, queue: Vec<(Want, String)>, pictures: usize) -> Rec {
        let now = clock();
        let owed = queue.iter().map(|q| q.0).collect();
        Rec { id, url, by, queue, owed, done: Vec::new(), hosts: Vec::new(), waits: Waits::default(), bytes: 0, work: 0, pictures, came: 0, taken: now, ended: now }
    }
}

/// The number of the page the tab on view waits for (0: none), which goes before every other.
static FRONT: AtomicU64 = AtomicU64::new(0);

pub fn front(id: u64) {
    FRONT.store(id, Ordering::Relaxed);
}

/// Whether the page under `id` stands in the queue because the workers it may have are taken: its tab says so.
pub fn stands(id: u64) -> bool {
    let mut road = ROAD.lock();
    let Some(r) = road.rec(id).filter(|r| r.queue.first().is_some_and(|q| q.0 == Want::Page)) else { return false };
    if r.front() { road.full() } else { road.room().0 == 0 || road.full() }
}

/// AETHERLOAD (SR10737): the certificate store is to be loaded, by a worker.
pub fn warm() {
    ROAD.lock().recs.push(Rec::new(crate::number(), String::new(), Asker::Person, alloc::vec![(Want::Trust, String::new())], 0));
}

/// AETHERLOAD (SR10735): the page at `url` is to be fetched for `by`; the number it comes under.
pub fn fetch_page(url: &str, by: &Asker) -> u64 {
    let id = crate::number();
    ROAD.lock().recs.push(Rec::new(id, String::from(url), by.clone(), alloc::vec![(Want::Page, String::from(url))], 0));
    id
}

/// The page under `id`, once it came or failed.
pub fn page(id: u64) -> Option<Fetched> {
    let mut road = ROAD.lock();
    let d = road.rec(id)?.done.pop()?;
    road.recs.retain(|r| r.id != id);
    Some(match d.got {
        Ok(Got::Page(r)) => r,
        _ => Fetched { got: Err(una_abi::EAGAIN), ctype: None, lost: None }, // no thread was to be had
    })
}

/// The page's parts are to be fetched. The pictures that lead nowhere have failed at once: their indices.
/// `icon`: the page came from somewhere, so it may have one.
pub fn begin(page: &Page, icon: bool) -> BTreeSet<usize> {
    let doc = page.doc;
    let (mut failed, mut queue) = (BTreeSet::new(), Vec::new());
    let nodes = doc.descendants(Document::ROOT).filter(|&id| style::img_fetched(&style::N { doc, id }));
    for id in nodes.take(PICTURES) {
        let src = doc.element(id).and_then(|e| e.attr("src")).map(str::trim).filter(|s| !s.is_empty() && !s.starts_with("data:"));
        match src.and_then(|s| net::picture(&page.path, s).ok()) {
            Some((src, _)) => queue.push((Want::Picture(id.0), src)),
            None => {
                failed.insert(id.0);
            }
        }
    }
    let mut pictures = failed.len() + queue.len();
    if queue.is_empty() {
        said(core::mem::take(&mut pictures), 0);
    }
    if icon {
        match icon_of(page) {
            Some(Ok(src)) => queue.push((Want::Icon, src)),
            Some(Err((why, href))) => {
                Line::new(b":: AETHER: favicon -> SKIP reason=").put(why).put(b" src=").put(crate::cut(href.as_bytes(), 72)).put(b" ::").wire(); // SR10590: `file-refused`
            }
            None => Line::new(b":: AETHER: favicon -> SKIP reason=none ::").wire(), // AETHERLANE (rmbp-ledger B1004): a page with no icon is not a failure
        }
    }
    if !queue.is_empty() {
        ROAD.lock().recs.push(Rec::new(page.id, page.path.clone(), Asker::Person, queue, pictures));
    }
    failed
}

/// AETHERSIDETABS2 (SR143): the page's icon: the first `<link>` whose `rel` names one (`data:` skipped), else `/favicon.ico` on a network
/// page's origin (the host engine's `net::favicon_url` rule). `Err`: an address the page may not name, or no address, and why.
fn icon_of(page: &Page) -> Option<Result<String, (&'static [u8], String)>> {
    const RELS: [&str; 4] = ["icon", "shortcut", "apple-touch-icon", "apple-touch-icon-precomposed"];
    let doc = page.doc;
    let declared = doc.descendants(Document::ROOT).find_map(|n| {
        let e = doc.element(n).filter(|e| e.is_html("link"))?;
        if !e.attr("rel")?.split_ascii_whitespace().any(|w| RELS.iter().any(|k| w.eq_ignore_ascii_case(k))) {
            return None;
        }
        let href = e.attr("href")?.trim();
        (!href.is_empty() && !href.starts_with("data:")).then_some(href)
    });
    let href = declared.or(net::is_net(&page.path).then_some("/favicon.ico"))?;
    Some(net::icon(&page.path, href).map(|r| r.0).map_err(|why| (why, String::from(href))))
}

/// `:: AETHER: images -> n=<pictures> decoded=<k> fail=<n-k> ::`, once for a page that has any.
pub fn said(n: usize, came: usize) {
    if n > 0 {
        Line::new(b":: AETHER: images -> n=").dec(n as i64).put(b" decoded=").dec(came as i64).put(b" fail=").dec((n - came) as i64).put(b" ::").wire();
    }
}

/// Each frame: threads for what waits, and an end for those that have left.
pub fn tend() {
    let mut hands = [Hand::Free; WORKERS];
    let mut begin = 0;
    let loading = ROAD.lock().recs.iter().any(|r| !r.owed.is_empty() || !r.done.is_empty());
    sockets::tidy(loading);
    {
        let mut road = ROAD.lock();
        road.recs.iter_mut().for_each(Rec::spent);
        hands.copy_from_slice(&road.hands);
        if clock() >= road.again {
            let front = road.recs.iter().any(Rec::front) as usize;
            let pages = road.recs.iter().flat_map(|r| &r.queue).filter(|q| q.0 == Want::Page).count() - front;
            let parts = road.recs.iter().flat_map(|r| &r.queue).filter(|q| q.0 != Want::Page).count() + crate::spool::waits() as usize;
            let (all, some) = road.room();
            begin = (front + (pages + parts.min(some)).min(all)).saturating_sub(road.idle());
        }
    }
    if begin == 0 && !hands.contains(&Hand::Leaving) {
        return;
    }
    let mut threads = THREADS.lock();
    for slot in 0..WORKERS {
        if hands[slot] == Hand::Leaving {
            threads[slot] = None; // joined
            if crate::PAGES_LANE {
                Line::new(b":: AETHER: worker left slot=").dec(slot as i64).put(b" ::").wire();
            }
            hands[slot] = Hand::Free;
            ROAD.lock().hands[slot] = Hand::Free;
        }
        if hands[slot] != Hand::Free || begin == 0 {
            continue;
        }
        begin -= 1;
        ROAD.lock().hands[slot] = Hand::Busy; // before it runs: it may have left before `spawn` answers
        threads[slot] = Thread::spawn(slot);
        if crate::PAGES_LANE && threads[slot].is_some() {
            Line::new(b":: AETHER: worker start slot=").dec(slot as i64).put(b" ::").wire();
        }
        if threads[slot].is_none() {
            let mut road = ROAD.lock();
            road.hands[slot] = Hand::Free;
            road.again = clock() + LATE_MS;
            crate::spool::later();
            // Never on this thread: with no worker at all what waits has failed.
            if road.hands.iter().all(|h| *h == Hand::Free) {
                road.recs.iter_mut().for_each(|r| r.fail(b"no-thread", |_| true));
            }
            return;
        }
    }
}

/// What came for the page `id`, when it is time for it.
pub fn take(id: u64) -> Option<Batch> {
    let mut road = ROAD.lock();
    let r = road.rec(id)?;
    let (now, last) = (clock(), r.owed.is_empty());
    if r.done.is_empty() || !last && now.saturating_sub(r.taken) < BATCH_MS {
        return None;
    }
    r.taken = now;
    Some(Batch { done: core::mem::take(&mut r.done), last: last.then_some((r.pictures, r.came)) })
}

/// Esc: the parts still out have failed. Whether that is what Esc meant: something was out, or was a moment ago.
pub fn stop(id: u64) -> bool {
    let mut road = ROAD.lock();
    let Some(r) = road.rec(id) else { return false };
    if r.owed.is_empty() {
        return clock().saturating_sub(r.ended) < LATE_MS;
    }
    r.fail(b"stopped", |_| true);
    for want in r.owed.clone() {
        r.settle(want, String::new(), Err(b"stopped"));
    }
    true
}

/// The page is freed, and its parts with it.
pub fn forget(id: u64) {
    let gone = {
        let mut road = ROAD.lock();
        let k = road.recs.iter().position(|r| r.id == id);
        k.map(|k| road.recs.remove(k))
    };
    drop(gone); // a PDF that nobody took removes its file here (spool.rs), and the lock is free
}

// ---- a worker's side ------------------------------------------------------------------------------------------------

/// A worker's whole life.
pub fn work(slot: usize) {
    let mut net = net::Worker::take();
    while let Some((id, page, by, want, src)) = next(slot) {
        if want == Want::Files {
            crate::spool::again();
            ROAD.lock().doing[slot] = None;
            continue;
        }
        if want == Want::Trust {
            net.warm();
            ROAD.lock().doing[slot] = None;
            forget(id);
            continue;
        }
        let got = if want == Want::Page { Ok(Got::Page(net.fetch_page(&src, &by))) } else { one(slot, &mut net, id, &page, want, &src) };
        let mut road = ROAD.lock();
        road.doing[slot] = None;
        let again = got.is_err() && road.yields[slot];
        if let Some(r) = road.rec(id) {
            if r.owed.contains(&want) {
                if again {
                    r.queue.insert(0, (want, src));
                } else {
                    r.settle(want, src, got);
                }
            } else if let Ok(Got::Picture(p)) = &got {
                r.bytes -= block(p.img.rgba.len() as u64);
            }
        }
        drop(road);
        if again {
            crate::sys::sleep_ms(10); // the page takes the socket
        }
    }
    net.give_back();
}

/// The page the tab on view waits for, else, while there is [`Road::room`]: the page that stands longest, files to remove, a part of the page
/// begun last. `None`: the worker leaves.
fn next(slot: usize) -> Option<(u64, String, Asker, Want, String)> {
    let mut road = ROAD.lock();
    road.recs.iter_mut().for_each(Rec::spent);
    let (all, some) = road.room();
    let first = |r: &Rec, page: bool| r.queue.first().is_some_and(|q| (q.0 == Want::Page) == page);
    let page = road.recs.iter().position(Rec::front).or_else(|| road.recs.iter().position(|r| first(r, true)).filter(|_| all > 0));
    if some > 0 && page.is_none() && crate::spool::waits() && !thread::ended() {
        road.doing[slot] = Some((0, Want::Files));
        road.yields[slot] = false;
        return Some((0, String::new(), Asker::Person, Want::Files, String::new()));
    }
    let part = || road.recs.iter().rposition(|r| first(r, false)).filter(|_| some > 0);
    if let Some(k) = page.or_else(part).filter(|_| !thread::ended()) {
        let r = &mut road.recs[k];
        let (want, src) = r.queue.remove(0);
        let job = (r.id, r.url.clone(), r.by.clone(), want, src);
        road.doing[slot] = Some((job.0, want));
        road.yields[slot] = false;
        return Some(job);
    }
    road.hands[slot] = Hand::Leaving;
    None
}

fn one(slot: usize, net: &mut net::Worker, id: u64, page: &str, want: Want, src: &str) -> Result<Got, &'static [u8]> {
    // THE road of everything a page holds, whatever its kind: what an `https` page holds is asked for over `https` or not at all
    // (`net::fetch_sub`). A page of the volume has no mark either, and its `http` pictures are fetched as they are.
    let bytes = if net::is_net(src) { net.fetch_sub(id, page, src) } else { crate::read_volume(src) }.map_err(|_| b"fetch" as &[u8])?.0;
    if !wanted(slot) {
        return Err(b"gone");
    }
    if crate::PAGES_LANE && src.ends_with("/plant-panic.png") {
        panic!("planted");
    }
    let (size, img) = decode(id, &bytes)?;
    if want != Want::Icon {
        return Ok(Got::Picture(Picture { size, img }));
    }
    let tile = chrome::sidetabs::favicon_tile(img.width, img.height, &img.rgba);
    release(id, block(img.rgba.len() as u64));
    tile.map(|t| Got::Icon(size.0, size.1, t)).ok_or(b"decode")
}

/// The picture in `bytes` (its first frame: this program shows no other), and the size the file says it has; its memory is asked of
/// the page first. A camera's raw file is no picture of a page.
fn decode(id: u64, bytes: &[u8]) -> Result<((u32, u32), Image), &'static [u8]> {
    let f = Some(bytes).filter(|b| !pixel_core::raw::is_raw(b)).and_then(pixel_core::facts::facts_of).ok_or(b"decode" as &[u8])?;
    let (w, h) = (f.width, f.height);
    let of = |w: u32, h: u32| w as u64 * h as u64 * 4;
    let window = (2 * crate::MAX_W as u32, 2 * crate::MAX_H as u32);
    let part = pixel_core::sniff(bytes) == Some(pixel_core::Format::Jpeg) && of(w, h) > JPEG_FULL;
    let d = if part { pixel_core::jpeg::scale_for(w, h, window) } else { 1 };
    let need = of(w.div_ceil(d), h.div_ceil(d));
    // What the decoder holds beside the picture, an estimate from the format: a JPEG its coefficients and planes, a PNG of 16 bits a
    // sample its rows at twice the size, any other the picture once more.
    let beside = match pixel_core::sniff(bytes) {
        _ if part => JPEG_COEF,
        Some(pixel_core::Format::Jpeg) => 3 * block(need),
        Some(pixel_core::Format::Png) if bytes.get(24) == Some(&16) => 2 * block(need),
        _ => block(need),
    };
    let _one = alone();
    // A scaled JPEG is told how much it has: one that is not progressive needs little of it.
    let least = if part { JPEG_COEF / 8 } else { beside };
    let (beside, room) = reserve(id, block(need), beside, least).ok_or(b"memory" as &[u8])?;
    let got = if part {
        let limits = pixel_core::jpeg::ScaleLimits { max_coef_bytes: beside, max_out_pixels: need / 4 };
        pixel_core::jpeg::decode_scaled_within(bytes, window, limits, &room).map(|s| s.image)
    } else {
        pixel_core::decode_first_frame_within(bytes, &room)
    };
    let img = got.ok().filter(|i| i.width > 0 && i.height > 0 && i.rgba.len() as u64 == need && of(i.width, i.height) == need).map(|mut i| {
        (i.icc, i.text) = (None, Vec::new());
        i.rgba.shrink_to_fit(); // so that its block is the one counted
        i
    });
    let mut road = ROAD.lock();
    // A page that is gone has nothing to be charged to, and its picture is dropped by `work`.
    if let Some(r) = road.rec(id) {
        r.work += room.spent();
        r.bytes += if img.is_some() { block(need) } else { 0 };
    }
    img.map(|i| ((w, h), i)).ok_or(b"decode")
}

/// The heap's block for `n` bytes (vein_ring3 heap.rs: powers of two).
fn block(n: u64) -> u64 {
    n.max(16).next_power_of_two()
}

/// Nothing else is decoded while this is held, nor is the certificate store loaded.
pub fn alone() -> Held<'static, ()> {
    DECODING.lock()
}

/// Whether there is room for a picture of `n` bytes on the page, and for its decoder until it is done: how much of `beside`, `least` or
/// more, and what the decoder is held to (PIXELSIZE SR10624): all the room there is now, and half of the time the page has left, so that
/// one that takes for ever leaves the others theirs. Not when the page is gone.
/// The caller decodes alone, so what an earlier decode took is counted or freed, its page gone or not.
fn reserve(id: u64, n: u64, beside: u64, least: u64) -> Option<(u64, pixel_core::Budget)> {
    let mut road = ROAD.lock();
    let all: u64 = road.recs.iter().map(|r| r.bytes).sum();
    let more = net::TRUST_BYTES.load(Ordering::Relaxed).saturating_sub(TRUST_ROOM);
    let room = road.rec(id).is_some_and(|r| r.bytes + n <= PAGE_BYTES) && all + n <= ALL_BYTES;
    let left = DECODE_BYTES.checked_sub(all + n + more)?;
    let beside = beside.min(left);
    let budget = pixel_core::still_of(n + left);
    budget.lap(pixel_core::cost::STILL_WORK.saturating_sub(road.rec(id).map_or(0, |r| r.work)) / 2);
    (room && beside >= least).then_some((beside, budget))
}

fn release(id: u64, n: u64) {
    if let Some(r) = ROAD.lock().rec(id) {
        r.bytes -= n;
    }
}

/// Whether what the worker in `slot` does is still wanted.
fn wanted(slot: usize) -> bool {
    let mut road = ROAD.lock();
    let Some((id, want)) = road.doing[slot] else { return false };
    road.rec(id).is_some_and(|r| r.owed.contains(&want)) && !thread::ended()
}

/// How soon what this worker does gets a socket (sockets.rs).
pub fn rank() -> usize {
    thread::me().and_then(|slot| ROAD.lock().doing[slot]).map_or(sockets::PART, rank_of)
}

fn rank_of((id, want): (u64, Want)) -> usize {
    match want {
        Want::Page if id == FRONT.load(Ordering::Relaxed) => sockets::FRONT,
        Want::Page => sockets::PAGE,
        _ => sockets::PART,
    }
}

/// The wait hook's question (net.rs `tick`): may the worker in `slot` wait on. A part of a page may not when a page waits for a socket. When
/// the page of the tab on view waits for a worker, ONE part makes way, the first that asks. A page itself never does: some tab waits for
/// it, and it would begin again at its first byte. The tab on view waits all the same only when a page is at every worker, which takes
/// [`WORKERS`] tabs left one after another while they load; then it has the first worker that is free.
pub fn may_wait(slot: usize) -> bool {
    let socket = sockets::waits_above(sockets::PART);
    let mut road = ROAD.lock();
    let Some((id, want)) = road.doing[slot] else { return false };
    if road.yields[slot] {
        return false;
    }
    let hand = || road.full() && !road.yields.contains(&true); // one that makes way already takes the page next
    if matches!(want, Want::Picture(_) | Want::Icon) && (socket || road.recs.iter().any(Rec::front) && hand()) {
        road.yields[slot] = true;
        #[cfg(test)]
        MADE_WAY.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    road.rec(id).is_some_and(|r| r.owed.contains(&want) && r.waits.left(clock()) > 0) && !thread::ended()
}

/// Whether what this worker does has made way for a page.
pub fn yields() -> bool {
    thread::me().is_some_and(|slot| ROAD.lock().yields[slot])
}

/// The page waits for the network from here, and to here.
pub fn waits(id: u64, on: bool) {
    if let Some(r) = ROAD.lock().rec(id) {
        if on { r.waits.begin(clock()) } else { r.waits.end(clock()) }
    }
}

/// What the page knows of a host and port. `None`: nothing, and the caller is now the one that tries it.
pub fn host(id: u64, at: &(String, u16)) -> Option<Host> {
    let mut road = ROAD.lock();
    let Some(r) = road.rec(id) else { return Some(Host::Gone(vein_ring3::net::ECANCELED)) };
    let known = r.hosts.iter().find(|h| h.0 == at.0 && h.1 == at.1).map(|h| h.2);
    if known.is_none() {
        r.hosts.push((at.0.clone(), at.1, Host::Trying));
    }
    known
}

/// `None`: it is not known after all, and the next one that needs it tries.
pub fn host_is(id: u64, at: &(String, u16), now: Option<Host>) {
    if let Some(r) = ROAD.lock().rec(id) {
        r.hosts.retain(|h| h.0 != at.0 || h.1 != at.1);
        r.hosts.extend(now.map(|h| (at.0.clone(), at.1, h)));
    }
}

// ---- the host's test ------------------------------------------------------------------------------------------------

/// Every page's parts are dropped and every worker has left.
#[cfg(test)]
pub fn rest() {
    let gone = core::mem::take(&mut ROAD.lock().recs);
    drop(gone);
    for t in THREADS.lock().iter_mut() {
        *t = None;
    }
    let mut road = ROAD.lock();
    road.hands = [Hand::Free; WORKERS];
    road.again = 0;
}

/// How many parts made way for a page.
#[cfg(test)]
pub static MADE_WAY: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Something is on its way for the page, or has come and was not taken.
#[cfg(test)]
pub fn owes(id: u64) -> bool {
    ROAD.lock().rec(id).is_some_and(|r| !r.owed.is_empty() || !r.done.is_empty())
}

/// The page has `ms` of its waiting left.
#[cfg(test)]
pub fn leave_ms(id: u64, ms: u64) {
    if let Some(r) = ROAD.lock().rec(id) {
        r.waits.spent = PARTS_MS - ms;
    }
}

/// The workers that run, and the bytes of the page's pictures.
#[cfg(test)]
pub fn now(id: u64) -> (usize, u64) {
    let mut road = ROAD.lock();
    let busy = road.hands.iter().filter(|h| **h == Hand::Busy).count();
    (busy, road.rec(id).map_or(0, |r| r.bytes))
}

/// What is queued for the page.
#[cfg(test)]
pub fn queued(id: u64) -> Vec<String> {
    ROAD.lock().rec(id).map_or(Vec::new(), |r| r.queue.iter().map(|q| q.1.clone()).collect())
}

/// The time the page's decoders took.
#[cfg(test)]
pub fn spent(id: u64) -> u64 {
    ROAD.lock().rec(id).map_or(0, |r| r.work)
}

#[cfg(test)]
#[test]
fn waits_side_by_side_count_once() {
    let mut w = Waits::default();
    w.begin(1_000);
    w.begin(3_000);
    assert_eq!(w.left(4_000), PARTS_MS - 3_000);
    w.end(5_000);
    w.end(6_000);
    // Nothing waits: the time stands.
    assert_eq!(w.left(60_000), PARTS_MS - 5_000);
    w.begin(60_000);
    assert_eq!((w.left(74_999), w.left(75_000), w.left(99_000)), (1, 0, 0));
}

/// M1: every worker is busy and the page of the tab on view waits: whoever asks first, the page of another tab goes on, and one picture
/// makes way, not all.
#[cfg(test)]
#[test]
fn one_picture_makes_way_and_no_page() {
    let _net = net::stand::network(Vec::new());
    let set = |doing: [(u64, Want); WORKERS]| {
        rest();
        let mut road = ROAD.lock();
        for (id, want) in [(1, [0, 1, 2].map(Want::Picture)), (2, [Want::Page; 3]), (3, [Want::Page; 3])] {
            road.recs.push(Rec::new(id, String::new(), Asker::Person, want.map(|w| (w, String::new())).to_vec(), 0));
        }
        (road.recs[0].queue, road.recs[1].queue) = (Vec::new(), Vec::new());
        (road.hands, road.doing, road.yields) = ([Hand::Busy; WORKERS], doing.map(Some), [false; WORKERS]);
    };
    front(3);
    set([(1, Want::Picture(0)), (1, Want::Picture(1)), (1, Want::Picture(2)), (2, Want::Page), (2, Want::Page)]);
    assert_eq!([3, 4, 1, 0, 2, 3, 1].map(may_wait), [true, true, false, true, true, true, false]);
    set([(2, Want::Page); WORKERS]);
    assert_eq!([0, 1, 2, 3, 4].map(may_wait), [true; WORKERS]);
    front(0);
    rest();
    ROAD.lock().doing = [None; WORKERS];
}

/// M1: who gets a worker. The tabs in the back have four, in the order they asked, and no fifth; the tab on view has the one that is left; a
/// page counts by where its tab is now; three pictures at most, and none at the kept worker.
#[cfg(test)]
#[test]
fn one_worker_is_kept_for_the_tab_on_view() {
    let _net = net::stand::network(Vec::new());
    rest();
    let add = |id, want: &[Want]| ROAD.lock().recs.push(Rec::new(id, String::new(), Asker::Person, want.iter().map(|w| (*w, String::new())).collect(), 0));
    let got = |slot| next(slot).map(|n| n.0);
    let done = |slot: usize| ROAD.lock().doing[slot] = None;
    front(0);
    add(9, &[0, 1, 2, 3].map(Want::Picture));
    (1..=6).for_each(|id| add(id, &[Want::Page]));
    assert_eq!([0, 1, 2, 3, 4].map(got), [Some(1), Some(2), Some(3), Some(4), None]);
    assert!(stands(5) && !stands(1));
    add(7, &[Want::Page]);
    front(7);
    assert!(!stands(7) && stands(5));
    assert_eq!(got(4), Some(7));
    // The tab goes to the back with its page: five are there, and the next begins when two of them are done.
    front(0);
    done(1);
    assert_eq!(got(1), None);
    done(0);
    assert_eq!([got(0), got(1)], [Some(5), None]);
    // One of the four comes on view: the worker it has is the kept one, and the sixth begins.
    front(3);
    assert_eq!([got(1), got(0)], [Some(6), None]);
    // Pages at every worker: only then the tab on view waits.
    add(8, &[Want::Page]);
    front(8);
    ROAD.lock().hands = [Hand::Busy; WORKERS];
    ROAD.lock().doing = [Some((3, Want::Page)); WORKERS];
    assert!(stands(8));
    done(2);
    assert_eq!((stands(8), got(2)), (false, Some(8)));
    ROAD.lock().doing = [None; WORKERS];
    assert_eq!([0, 1, 2, 3].map(got), [Some(9), Some(9), Some(9), None]);
    front(0);
    rest();
    ROAD.lock().doing = [None; WORKERS];
}
