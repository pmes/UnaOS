// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERLOAD (LEDGER SR10730): a page's parts, which are its pictures and its icon, are fetched and decoded by the program's worker
// threads (thread.rs), so that the window's thread waits for no host and decodes nothing. The road, one page at a time by its number:
//
//   main.rs `load` -> [`begin`]: the page's pictures (30 at most) and its icon stand in the queue; the page is laid out and shown, each
//     picture an empty box of its `width` and `height`.
//   main.rs, each frame -> [`tend`]: a thread for each part that waits, [`thread::WORKERS`] at most; one that found nothing more to do has
//     ended and is joined.
//   the worker -> [`work`]: takes a part, fetches, decodes, leaves the result; the last page begun goes first.
//   main.rs, each frame -> [`take`]: what came since the last time, every [`BATCH_MS`] at most; the page is laid out once for all of it.
//
// A page's parts end with [`stop`] (Esc: what is still out has failed) or [`forget`] (the page is freed: a navigation, a reload, its tab
// closed). A result is left under the page's number and nowhere else, and a number is used once: what comes for a page that is gone is
// dropped. A part no longer wanted ends at its next wait. A page's network waits together have [`PARTS_MS`]; after that its other parts
// have failed, with no request, until the page is loaded again. Its pictures have [`PAGE_BYTES`], asked before each is decoded.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;
use html_core::Document;
use pixel_core::Image;

use crate::net::{self, clock};
use crate::thread::{self, Lock, Thread, WORKERS};
use crate::{chrome, style, Line, Page};

/// The pictures of a page that are fetched (the host's cap).
const PICTURES: usize = 30;
/// What a page's parts wait for the network, together: waits side by side count once.
pub const PARTS_MS: u64 = 20_000;
/// The page is laid out again for its pictures this often at most.
pub const BATCH_MS: u64 = 250;
/// After the last part came, Esc is still taken as meant for the loading.
const LATE_MS: u64 = 1_000;
/// The decoded pictures of one page, and of all tabs, in bytes.
const PAGE_BYTES: u64 = 16 << 20;
const ALL_BYTES: u64 = 24 << 20;
/// A JPEG larger than this is decoded at a part of its size, no smaller than twice the window; its coefficients have `JPEG_COEF`.
const JPEG_FULL: u64 = 4 << 20;
const JPEG_COEF: u64 = 16 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// The picture of the element with this index in the document.
    Picture(usize),
    Icon,
}

pub struct Picture {
    /// The size the file has, which is what the page is laid out by.
    pub size: (u32, u32),
    pub img: Image,
}

pub enum Got {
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
    /// The page's address.
    url: String,
    /// In the page's order.
    queue: Vec<(Want, String)>,
    /// Queued or with a worker.
    owed: Vec<Want>,
    done: Vec<Done>,
    hosts: Vec<(String, u16, Host)>,
    waits: Waits,
    bytes: u64,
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
    /// The kernel had no thread: not asked again before this.
    again: u64,
}

impl Road {
    fn rec(&mut self, id: u64) -> Option<&mut Rec> {
        self.recs.iter_mut().find(|r| r.id == id)
    }
}

static ROAD: Lock<Road> = Lock::new(Road { recs: Vec::new(), hands: [Hand::Free; WORKERS], doing: [None; WORKERS], again: 0 });
/// The window's thread alone takes this one.
static THREADS: Lock<[Option<Thread>; WORKERS]> = Lock::new([const { None }; WORKERS]);
/// One picture is decoded at a time: what a decoder holds beside its picture is held once.
static DECODING: Lock<()> = Lock::new(());

// ---- the window's side ----------------------------------------------------------------------------------------------

/// The page's parts are to be fetched. The pictures that lead nowhere have failed at once: their indices.
/// `icon`: the page came from somewhere, so it may have one.
pub fn begin(page: &Page, icon: bool) -> BTreeSet<usize> {
    let doc = page.doc;
    let (mut failed, mut queue) = (BTreeSet::new(), Vec::new());
    let nodes = doc.descendants(Document::ROOT).filter(|&id| style::img_fetched(&style::N { doc, id }));
    for id in nodes.take(PICTURES) {
        let src = doc.element(id).and_then(|e| e.attr("src")).map(str::trim).filter(|s| !s.is_empty() && !s.starts_with("data:"));
        match src.and_then(|s| crate::resolve(&page.path, s).ok()) {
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
            Some(src) => queue.push((Want::Icon, src)),
            None => Line::new(b":: AETHER: favicon -> SKIP reason=none ::").wire(), // AETHERLANE (rmbp-ledger B1004): a page with no icon is not a failure
        }
    }
    if !queue.is_empty() {
        let now = clock();
        let owed = queue.iter().map(|q| q.0).collect();
        let rec = Rec {
            id: page.id,
            url: page.path.clone(),
            queue,
            owed,
            done: Vec::new(),
            hosts: Vec::new(),
            waits: Waits::default(),
            bytes: 0,
            pictures,
            came: 0,
            taken: now,
            ended: now,
        };
        ROAD.lock().recs.push(rec);
    }
    failed
}

/// AETHERSIDETABS2 (SR143): the page's icon: the first `<link>` whose `rel` names one (`data:` skipped), else `/favicon.ico` on a network
/// page's origin (the host engine's `net::favicon_url` rule).
fn icon_of(page: &Page) -> Option<String> {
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
    crate::resolve(&page.path, href).ok().map(|r| r.0)
}

/// `:: AETHER: images -> n=<pictures> decoded=<k> fail=<n-k> ::`, once for a page that has any.
pub fn said(n: usize, came: usize) {
    if n > 0 {
        Line::new(b":: AETHER: images -> n=").dec(n as i64).put(b" decoded=").dec(came as i64).put(b" fail=").dec((n - came) as i64).put(b" ::").wire();
    }
}

/// Each frame: threads for the parts that wait, and an end for those that have left.
pub fn tend() {
    let mut hands = [Hand::Free; WORKERS];
    let mut start = 0;
    {
        let mut road = ROAD.lock();
        road.recs.iter_mut().for_each(Rec::spent);
        hands.copy_from_slice(&road.hands);
        if clock() >= road.again {
            start = road.recs.iter().map(|r| r.queue.len()).sum::<usize>().min(WORKERS);
        }
    }
    if start == 0 && !hands.contains(&Hand::Leaving) {
        return;
    }
    let mut threads = THREADS.lock();
    for slot in 0..WORKERS {
        if hands[slot] == Hand::Leaving {
            threads[slot] = None; // joined
            hands[slot] = Hand::Free;
            ROAD.lock().hands[slot] = Hand::Free;
        }
        if hands[slot] != Hand::Free || start == 0 {
            continue;
        }
        start -= 1;
        ROAD.lock().hands[slot] = Hand::Busy; // before it runs: it may have left before `spawn` answers
        threads[slot] = Thread::spawn(slot);
        if threads[slot].is_none() {
            let mut road = ROAD.lock();
            road.hands[slot] = Hand::Free;
            road.again = clock() + LATE_MS;
            // Never on this thread: with no worker at all the parts have failed.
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
    ROAD.lock().recs.retain(|r| r.id != id);
}

// ---- a worker's side ------------------------------------------------------------------------------------------------

/// A worker's whole life.
pub fn work(slot: usize) {
    let mut net = net::Worker::take();
    while let Some((id, page, want, src)) = next(slot) {
        let got = one(slot, &mut net, id, &page, want, &src);
        let mut road = ROAD.lock();
        road.doing[slot] = None;
        if let Some(r) = road.rec(id) {
            if r.owed.contains(&want) {
                r.settle(want, src, got);
            } else if let Ok(Got::Picture(p)) = &got {
                r.bytes -= p.img.rgba.len() as u64;
            }
        }
    }
    net.give_back();
}

/// The next part, of the page begun last; `None`: the worker leaves.
fn next(slot: usize) -> Option<(u64, String, Want, String)> {
    let mut road = ROAD.lock();
    if !thread::ended() {
        for k in (0..road.recs.len()).rev() {
            let r = &mut road.recs[k];
            r.spent();
            if !r.queue.is_empty() {
                let (want, src) = r.queue.remove(0);
                let job = (r.id, r.url.clone(), want, src);
                road.doing[slot] = Some((job.0, want));
                return Some(job);
            }
        }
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
    let (size, img) = decode(id, &bytes)?;
    if want != Want::Icon {
        return Ok(Got::Picture(Picture { size, img }));
    }
    let tile = chrome::sidetabs::favicon_tile(img.width, img.height, &img.rgba);
    release(id, img.rgba.len() as u64);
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
    if !reserve(id, need) {
        return Err(b"memory");
    }
    let got = {
        let _one = DECODING.lock();
        if part {
            let limits = pixel_core::jpeg::ScaleLimits { max_coef_bytes: JPEG_COEF, max_out_pixels: need / 4 };
            pixel_core::decode_jpeg_scaled(bytes, window, limits).map(|s| s.image)
        } else {
            pixel_core::anim::decode_first_frame(bytes)
        }
    };
    match got {
        Ok(mut img) if img.width > 0 && img.height > 0 && img.rgba.len() as u64 == need && of(img.width, img.height) == need => {
            (img.icc, img.text) = (None, Vec::new());
            Ok(((w, h), img))
        }
        _ => {
            release(id, need);
            Err(b"decode")
        }
    }
}

/// `n` bytes of the page's memory; `false`: it has no more, or it is gone.
fn reserve(id: u64, n: u64) -> bool {
    let mut road = ROAD.lock();
    let all: u64 = road.recs.iter().map(|r| r.bytes).sum();
    match road.rec(id) {
        Some(r) if r.bytes + n <= PAGE_BYTES && all + n <= ALL_BYTES => {
            r.bytes += n;
            true
        }
        _ => false,
    }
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

/// The wait hook's question (net.rs `tick`): may the worker in `slot` wait on.
pub fn may_wait(slot: usize) -> bool {
    let mut road = ROAD.lock();
    let Some((id, want)) = road.doing[slot] else { return false };
    road.rec(id).is_some_and(|r| r.owed.contains(&want) && r.waits.left(clock()) > 0) && !thread::ended()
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

pub fn host_is(id: u64, at: &(String, u16), now: Host) {
    if let Some(r) = ROAD.lock().rec(id) {
        r.hosts.retain(|h| h.0 != at.0 || h.1 != at.1);
        r.hosts.push((at.0.clone(), at.1, now));
    }
}

// ---- the host's test ------------------------------------------------------------------------------------------------

/// Every page's parts are dropped and every worker has left.
#[cfg(test)]
pub fn rest() {
    ROAD.lock().recs.clear();
    for t in THREADS.lock().iter_mut() {
        *t = None;
    }
    let mut road = ROAD.lock();
    road.hands = [Hand::Free; WORKERS];
    road.again = 0;
}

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
