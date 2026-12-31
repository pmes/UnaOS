// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Matrix — shared-core's host face. AMBERTHUMBS (LEDGER SR1485; Peter, R144: "images could show thumbnails
//! or maybe better everything hovered over could have something pop up to give user context"): the host's answer to
//! the by-size view's preview hook (usage_core `Previews`), for the card and the pictured cells.
//!
//! What a file shows, the caps, the scaling and the cache are thumb_core's (the ONE no_std core). This file is the
//! host's part only, and the person's data never leaves the process (C8: no bus message carries a picture):
//!
//! - **One worker thread** makes one thumbnail at a time (C4: the peak is thumb_core's `Caps::peak_bytes`, and
//!   [`Stats::max_running`] is asserted 1). The face's thread never waits: `preview` answers from what is done or
//!   says Pending and queues the ask; [`Previews::pass`] opens a frame pass, so whatever the last pass did not ask
//!   again is dropped from the queue, and the one running is stopped by its flag.
//! - **The deadline is the host's** (C2): a [`Watchdog`] sets the running job's flag when [`Config::deadline`]
//!   passes; thumb_core stops within one read of it. A thumbnail that ran out of time is words only, and kept so.
//! - **Never opened** (C5): [`open_regular`] is the ONE way a file is opened here: `lstat` first (a link, a folder,
//!   a pipe, a device or a socket is refused unopened), then `O_NOFOLLOW | O_NONBLOCK` (a link or a pipe swapped in
//!   after the `lstat` cannot be followed or block), `O_NOATIME` when the file is ours (the scan must not change the
//!   volume it measures), then `fstat` must be the same regular file the `lstat` saw (device, inode, length, time).
//! - **Memory only** (C6): thumb_core's `Cache`, keyed by path, length and time; [`Thumbs::rescanned`] forgets what
//!   a rescan no longer has; a deleted file fails its `lstat` and shows no picture. Nothing is written anywhere.
//! - **ONE per process** (FINDERTHUMBS, LEDGER SR1499): the worker, the deadline and the cache are a
//!   [`ThumbService`] (the process's is [`service`]: Lumen and Una run Matrix in-process, so the by-size view and the
//!   sidebar's browser share it and no picture crosses the bus); each screen asks through its own [`ThumbClient`]
//!   (its passes, its wanted asks, at most [`CLIENT_ASKS`]); the cache is keyed by ABSOLUTE path. The order and the
//!   fairness between clients are stated on [`ThumbService`].

use std::fs::{File, Metadata};
use std::io::Read as _;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gneiss_pal::dsp::file_at;
use gneiss_pal::dsp::video::{VideoDecoder, decoder_for};
use thumb_core::{Cache, Caps, FirstPicture, Host, Key, Kind, Packet, ReadAt, Rgba, Thumb, Track, Why};
use usage_core::card::{Ask, Preview, PreviewKind, Previews, Still};

/// How the host's worker runs.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub caps: Caps,
    /// The most one thumbnail may take before the [`Watchdog`] stops it.
    pub deadline: Duration,
    /// The cache's cap in bytes of pictures (memory only).
    pub cache_bytes: usize,
}

impl Default for Config {
    fn default() -> Config {
        Config { caps: Caps::HOST, deadline: Duration::from_secs(2), cache_bytes: 8 << 20 }
    }
}

// ---- the ONE open (C5) ----

/// Why a file was not opened (or was closed at once).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Not there (deleted since the scan), or not readable.
    Gone,
    /// A link, a folder, a pipe, a device, a socket: never opened.
    NotRegular,
    /// Something else is at the path now than the `lstat` saw.
    Changed,
}

/// The modification time in nanoseconds, as the cache keys it.
pub fn mtime_ns(m: &Metadata) -> i128 {
    m.mtime() as i128 * 1_000_000_000 + m.mtime_nsec() as i128
}

/// Open `path` for reading only if it is a regular file, never following a link, never blocking on a pipe, without
/// touching its access time when the file is ours. `lstat` first; refused unopened if it is not a regular file.
pub fn open_regular(path: &Path) -> Result<(File, Metadata), Refused> {
    let md = std::fs::symlink_metadata(path).map_err(|_| Refused::Gone)?;
    if !md.file_type().is_file() {
        return Err(Refused::NotRegular);
    }
    open_checked(path, &md).map(|f| (f, md))
}

/// The second half of [`open_regular`]: open what `lstat` described as `seen`, and keep it only if `fstat` says it is
/// the same regular file (a swap between the two is refused, and the descriptor closed).
pub fn open_checked(path: &Path, seen: &Metadata) -> Result<File, Refused> {
    use rustix::fs::{Mode, OFlags};
    let base = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let first = rustix::fs::open(path, base | OFlags::NOATIME, Mode::empty());
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let first = rustix::fs::open(path, base, Mode::empty());
    let fd = match first {
        Ok(fd) => fd,
        // O_NOATIME is the owner's to ask for: another's file is opened without it.
        Err(rustix::io::Errno::PERM) => rustix::fs::open(path, base, Mode::empty()).map_err(|_| Refused::Gone)?,
        // A link swapped in after the lstat: O_NOFOLLOW refuses it.
        Err(rustix::io::Errno::LOOP) => return Err(Refused::NotRegular),
        Err(_) => return Err(Refused::Gone),
    };
    let file = File::from(fd);
    let now = file.metadata().map_err(|_| Refused::Gone)?;
    if !now.file_type().is_file() {
        return Err(Refused::NotRegular);
    }
    if (now.dev(), now.ino(), now.len(), mtime_ns(&now)) != (seen.dev(), seen.ino(), seen.len(), mtime_ns(seen)) {
        return Err(Refused::Changed);
    }
    Ok(file)
}

// ---- the deadline (C2: the host's clock sets the core's flag) ----

struct DogState {
    job: Option<(Instant, Arc<AtomicBool>)>,
    fired: bool,
    hits: u64,
    stop: bool,
}

/// Sets a job's flag when its deadline passes. One job at a time (the worker's).
pub struct Watchdog {
    st: Arc<(Mutex<DogState>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl Watchdog {
    pub fn new() -> Watchdog {
        let st = Arc::new((Mutex::new(DogState { job: None, fired: false, hits: 0, stop: false }), Condvar::new()));
        let s2 = st.clone();
        let thread = std::thread::Builder::new()
            .name("matrix-thumbs-deadline".into())
            .spawn(move || {
                let (m, cv) = &*s2;
                let mut g = m.lock().unwrap();
                loop {
                    if g.stop {
                        return;
                    }
                    match g.job.clone() {
                        None => g = cv.wait(g).unwrap(),
                        Some((at, flag)) => {
                            let now = Instant::now();
                            if now >= at {
                                // Only what is still running unstopped is stopped by the clock (a job the face let
                                // go of is the face's, not a deadline's).
                                if !flag.swap(true, Relaxed) {
                                    g.fired = true;
                                    g.hits += 1;
                                }
                                g.job = None;
                            } else {
                                g = cv.wait_timeout(g, at - now).unwrap().0;
                            }
                        }
                    }
                }
            })
            .expect("the deadline thread");
        Watchdog { st, thread: Some(thread) }
    }
    /// Watch `flag`: set it `after` from now unless [`Watchdog::clear`] comes first.
    pub fn watch(&self, flag: Arc<AtomicBool>, after: Duration) {
        let (m, cv) = &*self.st;
        let mut g = m.lock().unwrap();
        g.job = Some((Instant::now() + after, flag));
        g.fired = false;
        cv.notify_all();
    }
    /// Stop watching; true when the deadline had already set the flag.
    pub fn clear(&self) -> bool {
        let (m, cv) = &*self.st;
        let mut g = m.lock().unwrap();
        g.job = None;
        cv.notify_all();
        std::mem::take(&mut g.fired)
    }
    /// How many deadlines have passed.
    pub fn hits(&self) -> u64 {
        self.st.0.lock().unwrap().hits
    }
}

impl Default for Watchdog {
    fn default() -> Watchdog {
        Watchdog::new()
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        {
            let (m, cv) = &*self.st;
            m.lock().unwrap().stop = true;
            cv.notify_all();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

// ---- the host's decoders (thumb_core's `Host`) ----

/// The decoder, and whether its last packet's picture was lost.
struct Pic(Box<dyn VideoDecoder>, bool);
impl FirstPicture for Pic {
    fn decode(&mut self, pkt: &Packet) -> Result<Option<Rgba>, ()> {
        let before = self.0.lost_pictures();
        let r = self.0.decode(pkt);
        self.1 = self.0.lost_pictures() > before;
        match r {
            Ok(Some(f)) => Ok(Some(Rgba { w: f.width, h: f.height, rgba: f.to_rgba() })),
            Ok(None) => Ok(None),
            Err(_) => Err(()),
        }
    }
    fn lost(&self) -> bool {
        self.1
    }
}

/// The host's decoder registry and its ONE bare-audio reader.
pub struct HostDecoders;
impl Host for HostDecoders {
    fn video(&mut self, t: &Track) -> Option<Box<dyn FirstPicture>> {
        decoder_for(t).ok().filter(|d| d.is_real()).map(|d| Box::new(Pic(d, false)) as Box<dyn FirstPicture>)
    }
    fn bare_audio(&mut self, src: Arc<dyn ReadAt>) -> Box<dyn thumb_core::AudioRead> {
        Box::new(file_at::Reader::new(src, Default::default()))
    }
}

// ---- the worker: ONE service per process, a client per screen (FINDERTHUMBS SR1499) ----

/// What the worker has done (for the tests and the log). A client's are the jobs it wanted; the service's are all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Thumbnails made (cache misses run).
    pub runs: u64,
    /// Files opened (through [`open_regular`] only).
    pub opens: u64,
    /// Refused at the `lstat`, never opened.
    pub unopened: u64,
    pub cache_hits: u64,
    /// Stopped because no pass asked for them any more (their answer thrown away).
    pub dropped: u64,
    /// Stopped by the deadline (words only, kept).
    pub timed_out: u64,
    /// The most thumbnails ever made at once, by the one worker (C4: 1).
    pub max_running: u32,
}

impl Stats {
    fn add(&mut self, c: &Stats) {
        self.runs += c.runs;
        self.opens += c.opens;
        self.unopened += c.unopened;
        self.cache_hits += c.cache_hits;
        self.timed_out += c.timed_out;
    }
}

/// The most asks one client keeps wanted at once (the browser's rule, usage_core `browse::MAX_ASKS`).
pub const CLIENT_ASKS: usize = usage_core::browse::MAX_ASKS;

/// One wanted ask: the pass it was first asked in and its place in that pass (nearest first).
struct Want {
    ask: Ask,
    pass: u64,
    at: usize,
}

/// A screen's state in the service: its root, its passes, what it still wants and what it was answered.
struct Client {
    root: PathBuf,
    pass: u64,
    this_pass: Vec<Ask>,
    queue: Vec<Want>,
    answers: Vec<(Ask, Preview)>,
    stats: Stats,
}

/// The one running thumbnail and the clients that want it.
struct Job {
    abs: PathBuf,
    kind: PreviewKind,
    wanters: Vec<(u64, Ask)>,
    flag: Arc<AtomicBool>,
    /// The client whose pass let go of it last (the drop is counted there).
    dropped_by: Option<u64>,
}

struct Shared {
    clients: BTreeMap<u64, Client>,
    next_id: u64,
    /// The client served last (round robin starts after it).
    last: u64,
    running: Option<Job>,
    running_now: u32,
    cache: Cache,
    stats: Stats,
    stop: bool,
    paused: bool,
    /// The absolute paths in the order their jobs started (tests; the last 4096).
    started: Vec<String>,
}

type Sh = Arc<(Mutex<Shared>, Condvar)>;

/// THE ONE THUMBNAIL SERVICE of a process (FINDERTHUMBS SR1499): one worker thread, one [`Watchdog`], one memory-only
/// cache keyed by ABSOLUTE path; each screen (the by-size view, the sidebar's browser) holds a [`ThumbClient`].
///
/// **Order and fairness.** The worker serves the union of the clients' wanted asks. It takes its next job from the
/// client after the one it served last that still wants something (round robin over the clients' ids), and from that
/// client the ask wanted in its NEWEST pass first (what just came into view), nearest first within that pass (the
/// order the screen asked in). With k clients wanting, a client's newest ask starts within k jobs: a busy browser
/// never freezes the usage map's pictures, and the map never starves the browser.
///
/// **Passes.** A client's [`Previews::pass`] drops only ITS OWN asks it did not ask again; the running job is stopped
/// by its flag only when no client wants it any more. Two clients wanting one file share one job.
pub struct ThumbService {
    sh: Sh,
    worker: Option<JoinHandle<()>>,
}

static SERVICE: OnceLock<Arc<ThumbService>> = OnceLock::new();

/// The process's one service (made on first use, with [`Config::default`]).
pub fn service() -> Arc<ThumbService> {
    SERVICE.get_or_init(|| ThumbService::new(Config::default())).clone()
}

impl ThumbService {
    /// A service of its own (the process's is [`service`]; a test or a bench makes its own).
    pub fn new(cfg: Config) -> Arc<ThumbService> {
        let sh: Sh = Arc::new((
            Mutex::new(Shared {
                clients: BTreeMap::new(),
                next_id: 1,
                last: 0,
                running: None,
                running_now: 0,
                cache: Cache::new(cfg.cache_bytes),
                stats: Stats::default(),
                stop: false,
                paused: false,
                started: Vec::new(),
            }),
            Condvar::new(),
        ));
        let s2 = sh.clone();
        let worker = std::thread::Builder::new().name("matrix-thumbs".into()).spawn(move || work(cfg, s2)).expect("the thumbnail worker");
        Arc::new(ThumbService { sh, worker: Some(worker) })
    }

    /// A screen's client: its asks' paths are relative to `root`.
    pub fn client(self: &Arc<ThumbService>, root: PathBuf) -> ThumbClient {
        let mut g = self.sh.0.lock().unwrap();
        let id = g.next_id;
        g.next_id += 1;
        g.clients.insert(id, Client { root, pass: 0, this_pass: Vec::new(), queue: Vec::new(), answers: Vec::new(), stats: Stats::default() });
        ThumbClient { svc: self.clone(), id }
    }

    /// Everything the worker has done, for every client.
    pub fn stats(&self) -> Stats {
        self.sh.0.lock().unwrap().stats
    }

    /// A test's or a bench's: while paused the worker starts no new job (the one running finishes).
    pub fn pause(&self, on: bool) {
        let (m, cv) = &*self.sh;
        m.lock().unwrap().paused = on;
        cv.notify_all();
    }

    /// The absolute paths in the order their jobs started (the last 4096).
    pub fn started(&self) -> Vec<String> {
        self.sh.0.lock().unwrap().started.clone()
    }

    /// True while no client wants anything and nothing runs.
    pub fn idle(&self) -> bool {
        let g = self.sh.0.lock().unwrap();
        g.running.is_none() && g.clients.values().all(|c| c.queue.is_empty())
    }
}

impl Drop for ThumbService {
    fn drop(&mut self) {
        {
            let (m, cv) = &*self.sh;
            let mut g = m.lock().unwrap();
            g.stop = true;
            if let Some(j) = &g.running {
                j.flag.store(true, Relaxed);
            }
            cv.notify_all();
        }
        if let Some(t) = self.worker.take() {
            let _ = t.join();
        }
    }
}

/// One screen's [`Previews`] over a [`ThumbService`]: its own passes, its own wanted asks, its own answers.
pub struct ThumbClient {
    svc: Arc<ThumbService>,
    id: u64,
}

/// The by-size view's name for its client (AMBERTHUMBS SR1485).
pub type Thumbs = ThumbClient;

impl ThumbClient {
    /// A client on a service of its own (a test's, a bench's; the screens of a process share [`service`]).
    pub fn new(root: PathBuf, cfg: Config) -> ThumbClient {
        ThumbService::new(cfg).client(root)
    }

    /// The service it asks.
    pub fn service(&self) -> &Arc<ThumbService> {
        &self.svc
    }

    /// What the worker did for this client (the service's `max_running`).
    pub fn stats(&self) -> Stats {
        let g = self.svc.sh.0.lock().unwrap();
        Stats { max_running: g.stats.max_running, ..g.clients.get(&self.id).map(|c| c.stats).unwrap_or_default() }
    }

    /// The service's cache: bytes held and its cap.
    pub fn cache_bytes(&self) -> (usize, usize) {
        let g = self.svc.sh.0.lock().unwrap();
        (g.cache.used(), g.cache.cap())
    }

    /// How many of its asks are still wanted and not yet started.
    pub fn wanted(&self) -> usize {
        let g = self.svc.sh.0.lock().unwrap();
        g.clients.get(&self.id).map_or(0, |c| c.queue.len())
    }

    /// True while this client wants nothing queued or running.
    pub fn idle(&self) -> bool {
        let g = self.svc.sh.0.lock().unwrap();
        g.clients.get(&self.id).is_none_or(|c| c.queue.is_empty()) && !g.running.as_ref().is_some_and(|j| j.wanters.iter().any(|w| w.0 == self.id))
    }

    /// Wait (a test's, a bench's: never the face's) until idle or `max` passes; true when idle.
    pub fn settle(&self, max: Duration) -> bool {
        let t = Instant::now();
        while t.elapsed() < max {
            if self.idle() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        self.idle()
    }

    /// A rescan: forget every picture under this client's root that the new scan does not have (C6).
    pub fn rescanned(&self, usage: &usage_core::Usage) {
        let mut g = self.svc.sh.0.lock().unwrap();
        let Some(root) = g.clients.get(&self.id).map(|c| c.root.clone()) else { return };
        let kept: BTreeSet<String> = usage.nodes.iter().map(|n| abs_of(&root, &n.path).to_string_lossy().into_owned()).collect();
        g.cache.retain(|p| !Path::new(p).starts_with(&root) || kept.contains(p));
        if let Some(c) = g.clients.get_mut(&self.id) {
            c.answers.retain(|(a, _)| usage.find(&a.path).is_some());
        }
    }
}

impl Drop for ThumbClient {
    fn drop(&mut self) {
        let mut g = self.svc.sh.0.lock().unwrap();
        g.clients.remove(&self.id);
        let id = self.id;
        if let Some(j) = g.running.as_mut() {
            j.wanters.retain(|w| w.0 != id);
            if j.wanters.is_empty() {
                j.flag.store(true, Relaxed);
            }
        }
    }
}

impl Previews for ThumbClient {
    fn pass(&mut self) {
        let id = self.id;
        let mut g = self.svc.sh.0.lock().unwrap();
        let Some(c) = g.clients.get_mut(&id) else { return };
        let last = std::mem::take(&mut c.this_pass);
        c.pass += 1;
        c.queue.retain(|w| last.contains(&w.ask));
        c.answers.retain(|(a, _)| last.contains(a));
        // Only this client's own stale asks go; the running job stops only when nobody wants it.
        if let Some(j) = g.running.as_mut() {
            let before = j.wanters.len();
            j.wanters.retain(|w| w.0 != id || last.contains(&w.1));
            if j.wanters.len() < before && j.wanters.is_empty() {
                j.dropped_by = Some(id);
                j.flag.store(true, Relaxed);
            }
        }
    }
    fn preview(&mut self, ask: &Ask) -> Preview {
        let id = self.id;
        let (m, cv) = &*self.svc.sh;
        let mut g = m.lock().unwrap();
        let running = g.running.as_ref().is_some_and(|j| j.wanters.iter().any(|w| w.0 == id && w.1 == *ask));
        let Some(c) = g.clients.get_mut(&id) else { return Preview::None };
        if !c.this_pass.contains(ask) {
            c.this_pass.push(ask.clone());
        }
        if let Some((_, p)) = c.answers.iter().find(|(a, _)| a == ask) {
            return p.clone();
        }
        if !running && !c.queue.iter().any(|w| w.ask == *ask) && c.queue.len() < CLIENT_ASKS {
            let at = c.this_pass.len();
            c.queue.push(Want { ask: ask.clone(), pass: c.pass, at });
            cv.notify_all();
        }
        Preview::Pending
    }
}

fn abs_of(root: &Path, rel: &str) -> PathBuf {
    let r = rel.trim_start_matches('/');
    if r.is_empty() { root.to_path_buf() } else { root.join(r) }
}

/// The next job, by the stated order (round robin over clients, newest pass first, nearest first in a pass); every
/// other client's ask for the same file (and the same text limits) joins it.
fn next_job(g: &mut Shared) -> Option<Job> {
    let ids: Vec<u64> = g.clients.iter().filter(|(_, c)| !c.queue.is_empty()).map(|(&i, _)| i).collect();
    let id = *ids.iter().find(|&&i| i > g.last).or(ids.first())?;
    g.last = id;
    let c = g.clients.get_mut(&id).expect("a listed client");
    let k = (0..c.queue.len()).max_by(|&a, &b| c.queue[a].pass.cmp(&c.queue[b].pass).then(c.queue[b].at.cmp(&c.queue[a].at)))?;
    let w = c.queue.remove(k);
    let abs = abs_of(&c.root, &w.ask.path);
    let same = |a: &Ask, b: &Ask| a.kind == b.kind && (a.kind != PreviewKind::Text || (a.max_bytes, a.max_lines) == (b.max_bytes, b.max_lines));
    let mut wanters = vec![(id, w.ask.clone())];
    for (&o, oc) in g.clients.iter_mut().filter(|(o, _)| **o != id) {
        let root = oc.root.clone();
        oc.queue.retain(|x| {
            let joins = same(&x.ask, &w.ask) && abs_of(&root, &x.ask.path) == abs;
            if joins {
                wanters.push((o, x.ask.clone()));
            }
            !joins
        });
    }
    Some(Job { abs, kind: w.ask.kind, wanters, flag: Arc::new(AtomicBool::new(false)), dropped_by: None })
}

fn kind_of(k: PreviewKind) -> Option<Kind> {
    match k {
        PreviewKind::Picture => Some(Kind::Picture),
        PreviewKind::Film => Some(Kind::Film),
        PreviewKind::Sound => Some(Kind::Sound),
        PreviewKind::Text => None,
    }
}

/// A made thumbnail as the ask wants it: a picture scaled into the ask's box by thumb_core (never enlarged).
fn answer_of(t: &Thumb, ask: &Ask) -> Preview {
    match t {
        Thumb::Still { pic, length_ns } => match thumb_core::scale::into_box(pic.w, pic.h, &pic.rgba, ask.max_w, ask.max_h) {
            Some(p) => Preview::Still { still: Still { w: p.w, h: p.h, rgba: p.rgba }, length_ns: *length_ns },
            None => Preview::None,
        },
        Thumb::Strip { peaks, length_ns: Some(n), .. } => Preview::Strip { peaks: peaks.clone(), length_ns: *n },
        Thumb::Strip { length_ns: None, .. } => Preview::None,
        Thumb::Length(n) => Preview::Length(*n),
        Thumb::Nothing(_) => Preview::None,
    }
}

/// What one job made: a thumbnail (each wanter's answer is scaled from it), a text's lines, or nothing.
enum Made {
    Thumb(Thumb),
    Text(Preview),
    Nothing,
}

/// A text's first lines (at most the ask's bytes and lines), through the ONE open.
fn text_head(abs: &Path, ask: &Ask, n: &mut Stats) -> Made {
    let file = match open_regular(abs) {
        Ok((f, _)) => {
            n.opens += 1;
            f
        }
        Err(_) => return Made::Nothing,
    };
    let mut head = Vec::new();
    if file.take(ask.max_bytes as u64).read_to_end(&mut head).is_err() {
        return Made::Nothing;
    }
    let text = String::from_utf8_lossy(&head);
    Made::Text(Preview::Lines(text.lines().take(ask.max_lines as usize).map(|l| l.replace('\t', "    ")).collect()))
}

fn work(cfg: Config, sh: Sh) {
    let dog = Watchdog::new();
    let mut host = HostDecoders;
    loop {
        let (abs, kind, first, flag) = {
            let (m, cv) = &*sh;
            let mut g = m.lock().unwrap();
            let job = loop {
                if g.stop {
                    return;
                }
                if !g.paused {
                    if let Some(j) = next_job(&mut g) {
                        break j;
                    }
                }
                g = cv.wait(g).unwrap();
            };
            let r = (job.abs.clone(), job.kind, job.wanters[0].1.clone(), job.flag.clone());
            let p = job.abs.to_string_lossy().into_owned();
            if g.started.len() >= 4096 {
                g.started.remove(0);
            }
            g.started.push(p);
            g.running = Some(job);
            g.running_now += 1;
            g.stats.max_running = g.stats.max_running.max(g.running_now);
            r
        };
        dog.watch(flag.clone(), cfg.deadline);
        let mut n = Stats::default();
        let made = make_one(&abs, kind, &first, &flag, &cfg, &sh, &mut host, &dog, &mut n);
        let fired = dog.clear();
        let (m, cv) = &*sh;
        let mut g = m.lock().unwrap();
        g.running_now -= 1;
        let job = g.running.take().expect("the running job");
        if fired {
            n.timed_out += 1;
        }
        g.stats.add(&n);
        if flag.load(Relaxed) && !fired {
            // Stopped because no pass wants it any more: thrown away, asked again if it is wanted again.
            g.stats.dropped += 1;
            if let Some(c) = job.dropped_by.and_then(|i| g.clients.get_mut(&i)) {
                c.stats.dropped += 1;
                c.stats.add(&n);
            }
        } else {
            for (id, ask) in job.wanters {
                let Some(c) = g.clients.get_mut(&id) else { continue };
                c.stats.add(&n);
                let a = match &made {
                    Made::Thumb(t) => answer_of(t, &ask),
                    Made::Text(p) => p.clone(),
                    Made::Nothing => Preview::None,
                };
                c.answers.push((ask, a));
            }
        }
        cv.notify_all();
    }
}

#[allow(clippy::too_many_arguments)]
fn make_one(abs: &Path, kind: PreviewKind, ask: &Ask, flag: &Arc<AtomicBool>, cfg: &Config, sh: &Sh, host: &mut HostDecoders, dog: &Watchdog, n: &mut Stats) -> Made {
    let md = match std::fs::symlink_metadata(abs) {
        Ok(m) => m,
        Err(_) => return Made::Nothing,
    };
    if !md.file_type().is_file() {
        n.unopened += 1;
        return Made::Nothing;
    }
    let Some(tk) = kind_of(kind) else { return text_head(abs, ask, n) };
    let key = Key { path: abs.to_string_lossy().into_owned(), len: md.len(), mtime_ns: mtime_ns(&md) };
    {
        let mut g = sh.0.lock().unwrap();
        if let Some(t) = g.cache.get(&key).cloned() {
            n.cache_hits += 1;
            return Made::Thumb(t);
        }
    }
    let file = match open_checked(abs, &md) {
        Ok(f) => f,
        Err(_) => return Made::Nothing,
    };
    n.opens += 1;
    let Ok(src) = file_at::from_file(file) else { return Made::Nothing };
    let t = thumb_core::make(tk, src, &cfg.caps, flag, host);
    n.runs += 1;
    // A thumbnail stopped because nobody wants it is not kept (it may be wanted again); one the deadline stopped is
    // kept as no picture (it would take as long again).
    let unwanted = matches!(t, Thumb::Nothing(Why::Cancelled)) && !dog_fired(dog);
    if !unwanted {
        sh.0.lock().unwrap().cache.put(key, t.clone());
    }
    Made::Thumb(t)
}

fn dog_fired(dog: &Watchdog) -> bool {
    dog.st.0.lock().unwrap().fired
}
