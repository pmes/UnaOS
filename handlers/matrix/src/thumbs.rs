// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Matrix — shared-core's host face. AMBERTHUMBS (LEDGER SR1485; Peter, R144: "images could show thumbnails
//! or maybe better everything hovered over could have something pop up to give user context"): the host's answer to
//! the by-size view's preview hook (usage_core `Previews`), for the card and the pictured cells.
//!
//! What a file shows, the caps, the scaling and the cache are thumb_core's (the ONE no_std core). This file is the
//! host's part only, and the person's data never leaves the process (C8: no bus message carries a picture):
//!
//! - **A few makers, one budget** (THUMB-FIRST-SCREEN, LEDGER SR1608): [`Config::workers`] threads make thumbnails; before
//!   one takes a file's body and its pixels it says how much it will hold (thumb_core `Host::hold`) and waits until the
//!   ONE [`Gate`] has room, so all of them together hold no more than the one worker might ([`Config::hold_bytes`],
//!   thumb_core's `Caps::peak_bytes`). A job that needs more than the budget runs alone.
//! - **One looker** answers everything that needs no making: what is gone or no file, what the cache holds, a text's
//!   first lines, and a photo's own small picture (THUMB-EXIF-SMALL SR1609), shown until the real one replaces it. So a
//!   picture already in hand never waits behind a film. It passes the file it opened on: one open a file.
//! - The face's thread never waits: `preview` answers from what is done or says Pending and queues the ask;
//!   [`Previews::pass`] opens a frame pass, so whatever the last pass did not ask again is dropped from the queue, and a
//!   running one nobody wants is stopped by its flag.
//! - **The deadline is what a thumbnail SPENDS** (SR1613): its thread's processor time and its waits on the disk
//!   ([`metered`]), never the time other programs had the processor. thumb_core stops within one read of it. A
//!   thumbnail that spent it all is words only, and kept so: it would cost as much again.
//! - **Never opened** (C5): [`open_regular`] is the ONE way a file is opened here: `lstat` first (a link, a folder,
//!   a pipe, a device or a socket is refused unopened), then `O_NOFOLLOW | O_NONBLOCK` (a link or a pipe swapped in
//!   after the `lstat` cannot be followed or block), `O_NOATIME` when the file is ours (the scan must not change the
//!   volume it measures), then `fstat` must be the same regular file the `lstat` saw (device, inode, length, time).
//! - **Memory only** (C6): thumb_core's `Cache` behind its `Store` trait (THUMB-STORE-TRAIT, LEDGER SR1787), keyed by the
//!   file's device, inode, length, modification time and CHANGE time (THUMB-CACHE SR1611: the kernel's ctime moves on
//!   every write and no program can set it back, so a file rewritten to the same length with its old date restored is a
//!   new picture; it moves on a rename too, so a renamed file is made again here); [`Thumbs::rescanned`] forgets what a
//!   rescan no longer has; a deleted file fails its `lstat` and shows no picture. Nothing is written anywhere.
//! - **ONE per process** (FINDERTHUMBS, LEDGER SR1499): the threads, the budget and the cache are a
//!   [`ThumbService`] (the process's is [`service`]: Lumen and Una run Matrix in-process, so the by-size view and the
//!   sidebar's browser share it and no picture crosses the bus); each screen asks through its own [`ThumbClient`]
//!   (its passes, its wanted asks, at most [`CLIENT_ASKS`]); one kept picture serves every screen. The order and the
//!   fairness between clients are stated on [`ThumbService`].

use std::fs::{File, Metadata};
use std::io::Read as _;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gneiss_pal::dsp::file_at;
use gneiss_pal::dsp::video::{VideoDecoder, decoder_for};
use thumb_core::scale::fitted;
use thumb_core::{Cache, Caps, FirstPicture, Glance, HeifItem, Host, Identity, Kind, Nclx, Packet, ReadAt, ReadFault, Rgba, Store, Thumb, Track, Why};
use usage_core::card::{Ask, Preview, PreviewKind, Previews, Still};

/// How the host's threads run.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub caps: Caps,
    /// The most one thumbnail may SPEND ([`metered`]) before it is stopped.
    pub deadline: Duration,
    /// The cache's cap in bytes of pictures (memory only) until a screen says its room ([`ThumbClient::room`]).
    pub cache_bytes: usize,
    /// The most the cache may grow to for a screen's room.
    pub cache_max: usize,
    /// How many thumbnails are made at once (at least one).
    pub workers: usize,
    /// The most they hold together, in bytes.
    pub hold_bytes: u64,
}

/// The screens a face's [`ThumbClient::room`] keeps in memory (measured: docs/dev/evidence/wave36-seat/thumbfast/
/// cache-sweep.txt).
pub const KEEP_SCREENS: usize = 8;

/// MAKERS (LEDGER SR1921): how many thumbnails are made at once on a machine of `cores`: one less than the cores, for the face has one, at
/// least one, and four at the most. Three filled a screen 2.6 to 3.2 times as fast as one on 4 cores with other programs running (SR1608); measured
/// again on the same cores with four builds beside it, two were faster than one, and three and four no faster than two and no slower
/// (docs/dev/evidence/wave36-seat/matrixfiles/measure.txt). What they hold is the one budget's, however many they are.
pub fn makers(cores: usize) -> usize {
    cores.saturating_sub(1).clamp(1, 4)
}

impl Default for Config {
    /// The host's: [`makers`] for the cores it has.
    fn default() -> Config {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        Config { caps: Caps::HOST, deadline: Duration::from_secs(2), cache_bytes: 32 << 20, cache_max: 64 << 20, workers: makers(cores), hold_bytes: Caps::HOST.peak_bytes() }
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

/// The number the kernel moves on every write, rename and attribute change, and no program can set (ctime): the
/// cache's `change` (SR1611).
pub fn change_of(m: &Metadata) -> i128 {
    m.ctime() as i128 * 1_000_000_000 + m.ctime_nsec() as i128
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

// ---- the deadline (C2: the host's clock sets the core's flag; SR1613: the clock is what the job spent) ----

/// A thumbnail's source that counts what the job spends and sets its flag when that passes a limit.
pub struct Meter {
    src: Arc<dyn ReadAt>,
    flag: Arc<AtomicBool>,
    limit: Duration,
    /// The thread's processor time when the job began.
    began: Duration,
    /// Nanoseconds the job's reads waited (their wall time less their own processor time).
    waited: AtomicU64,
    fired: AtomicBool,
}

pub(crate) fn thread_cpu() -> Duration {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

/// Meter `src` for a job that runs on THIS thread from now: once its processor time and its waits on the disk pass
/// `limit`, `flag` is set (looked at after each read: thumb_core stops within one read of the flag anyway).
/// SR1613: a wall clock also counted the time other programs had the processor, so on a busy machine a sound that
/// costs a second was stopped after two, and "no picture" kept for it.
pub fn metered(src: Arc<dyn ReadAt>, flag: Arc<AtomicBool>, limit: Duration) -> Arc<Meter> {
    Arc::new(Meter { src, flag, limit, began: thread_cpu(), waited: AtomicU64::new(0), fired: AtomicBool::new(false) })
}

impl Meter {
    /// What the job has spent (asked on its own thread).
    pub fn spent(&self) -> Duration {
        thread_cpu().saturating_sub(self.began) + Duration::from_nanos(self.waited.load(Relaxed))
    }
    /// True when the limit set the flag (not the face letting go of the job).
    pub fn fired(&self) -> bool {
        self.fired.load(Relaxed)
    }
}

impl ReadAt for Meter {
    fn len(&self) -> u64 {
        self.src.len()
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let (cpu, wall) = (thread_cpu(), Instant::now());
        let r = self.src.read_at(offset, buf);
        let own = thread_cpu().saturating_sub(cpu);
        self.waited.fetch_add(wall.elapsed().saturating_sub(own).as_nanos() as u64, Relaxed);
        if self.spent() > self.limit && !self.flag.swap(true, Relaxed) {
            self.fired.store(true, Relaxed);
        }
        r
    }
}

// ---- the budget (SR1608: several makers, the memory of one) ----

struct Room {
    used: u64,
    most: u64,
    /// The jobs waiting, in the order they asked: only the first may take, so a large one is never passed by small ones.
    line: VecDeque<u64>,
    next: u64,
}

/// What the makers may hold together. Each says what it is about to take and waits until it fits.
pub struct Gate {
    budget: u64,
    st: Mutex<Room>,
    cv: Condvar,
}

impl Gate {
    pub fn new(budget: u64) -> Gate {
        Gate { budget: budget.max(1), st: Mutex::new(Room { used: 0, most: 0, line: VecDeque::new(), next: 0 }), cv: Condvar::new() }
    }
    /// Hold `bytes` in place of the `*held` this job holds now: waits its turn and until they fit (more than the whole
    /// budget: until nothing else is held). Gives up, holding nothing, once `flag` is set.
    pub fn take(&self, held: &mut u64, bytes: u64, flag: &AtomicBool) {
        self.give(held);
        let want = bytes.min(self.budget);
        let mut g = self.st.lock().unwrap();
        let me = g.next;
        g.next += 1;
        g.line.push_back(me);
        while !flag.load(Relaxed) && (g.line.front() != Some(&me) || g.used + want > self.budget) {
            // The flag is set without this lock: looked at again soon rather than told.
            g = self.cv.wait_timeout(g, Duration::from_millis(20)).unwrap().0;
        }
        g.line.retain(|&j| j != me);
        if !flag.load(Relaxed) {
            g.used += want;
            g.most = g.most.max(g.used);
            *held = want;
        }
        self.cv.notify_all();
    }
    /// Give back what the job holds.
    pub fn give(&self, held: &mut u64) {
        if *held > 0 {
            self.st.lock().unwrap().used -= std::mem::take(held);
            self.cv.notify_all();
        }
    }
    /// The most ever held at once.
    pub fn most(&self) -> u64 {
        self.st.lock().unwrap().most
    }
}

// ---- the host's decoders (thumb_core's `Host`) ----

struct Pic(Box<dyn VideoDecoder>);
impl FirstPicture for Pic {
    fn decode(&mut self, pkt: &Packet) -> Result<Option<Rgba>, ()> {
        match self.0.decode(pkt) {
            Ok(Some(f)) => Ok(Some(Rgba { w: f.width, h: f.height, rgba: f.to_rgba() })),
            Ok(None) => Ok(None),
            Err(_) => Err(()),
        }
    }
    fn held(&mut self) -> Option<Rgba> {
        self.0.flush().into_iter().next().map(|f| Rgba { w: f.width, h: f.height, rgba: f.to_rgba() })
    }
}

/// The host's decoder registry, its still pictures' codecs, its ONE bare-audio reader and its installed faces.
pub struct HostDecoders;
impl Host for HostDecoders {
    fn video(&mut self, t: &Track) -> Option<Box<dyn FirstPicture>> {
        decoder_for(t).ok().filter(|d| d.is_real()).map(|d| Box::new(Pic(d)) as Box<dyn FirstPicture>)
    }
    /// THUMB-HEIC (SR1680): what Facet decodes the whole photo with, one coded picture of it.
    fn still(&mut self, item: &HeifItem, colour: Option<Nclx>, data: &[u8]) -> Option<Rgba> {
        gneiss_pal::dsp::image::decode_heif_item(item, data, colour).ok().map(|(w, h, rgba)| Rgba { w, h, rgba })
    }
    fn colours(&mut self, item: &HeifItem, data: &[u8]) -> Option<(u16, u16)> {
        gneiss_pal::dsp::image::coded_colours(item, data).map(|c| (c.0, c.1))
    }
    fn bare_audio(&mut self, src: Arc<dyn ReadAt>) -> Box<dyn thumb_core::AudioRead> {
        Box::new(file_at::Reader::new(src, Default::default()))
    }
    /// THUMB-PDF (SR1642): this machine's own faces, for a PDF that leaves its fonts out.
    fn faces(&mut self) -> thumb_core::Faces {
        let f = text_host::generic_faces();
        thumb_core::Faces { sans: f.sans.clone(), mono: f.mono.clone(), serif: f.serif.clone() }
    }
}

/// A maker's face to thumb_core: the host's decoders, and the gate for what it holds.
struct Maker<'a> {
    dec: HostDecoders,
    gate: &'a Gate,
    held: u64,
    flag: Arc<AtomicBool>,
}
impl Host for Maker<'_> {
    fn video(&mut self, t: &Track) -> Option<Box<dyn FirstPicture>> {
        self.dec.video(t)
    }
    fn still(&mut self, item: &HeifItem, colour: Option<Nclx>, data: &[u8]) -> Option<Rgba> {
        self.dec.still(item, colour, data)
    }
    fn colours(&mut self, item: &HeifItem, data: &[u8]) -> Option<(u16, u16)> {
        self.dec.colours(item, data)
    }
    fn hold(&mut self, bytes: u64) {
        self.gate.take(&mut self.held, bytes, &self.flag);
    }
    fn bare_audio(&mut self, src: Arc<dyn ReadAt>) -> Box<dyn thumb_core::AudioRead> {
        self.dec.bare_audio(src)
    }
    fn faces(&mut self) -> thumb_core::Faces {
        self.dec.faces()
    }
}
impl Drop for Maker<'_> {
    fn drop(&mut self) {
        self.gate.give(&mut self.held);
    }
}

// ---- the threads: ONE service per process, a client per screen (FINDERTHUMBS SR1499) ----

/// What the threads have done (for the tests and the log). A client's are the jobs it wanted; the service's are all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Thumbnails made (cache misses run).
    pub runs: u64,
    /// Files opened (through [`open_regular`] only).
    pub opens: u64,
    /// Refused at the `lstat`, never opened.
    pub unopened: u64,
    pub cache_hits: u64,
    /// Stopped because no pass asked for them any more (their answer thrown away), counted as they are let go.
    pub dropped: u64,
    /// Stopped by the deadline (words only, kept).
    pub timed_out: u64,
    /// The most thumbnails ever made at once (at most [`Config::workers`]).
    pub max_running: u32,
    /// First pictures shown (a photo's own small one, SR1609) before the real one was made.
    pub firsts: u64,
}

impl Stats {
    fn add(&mut self, c: &Stats) {
        self.runs += c.runs;
        self.opens += c.opens;
        self.unopened += c.unopened;
        self.cache_hits += c.cache_hits;
        self.timed_out += c.timed_out;
        self.firsts += c.firsts;
    }
}

/// The most asks one client keeps wanted at once (the browser's rule, usage_core `browse::MAX_ASKS`: all a screen shows).
pub const CLIENT_ASKS: usize = usage_core::browse::MAX_ASKS;

/// One wanted ask: the pass it was first asked in and its place in that pass (nearest first).
struct Want {
    pass: u64,
    at: usize,
    /// The looker has been at it: it must be made. The file it opened for it (a few are kept open, [`OPEN_FILES`]).
    looked: bool,
    file: Option<(File, Identity)>,
    /// Its first picture is on the screen (SR1609): made after those with nothing there.
    first: bool,
    /// It is not on the screen yet (BROWSER-GRID SR1831): made while nothing that is waits.
    ahead: bool,
}

impl Want {
    /// What it waits behind: the least is taken first.
    fn turn(&self) -> u8 {
        if self.ahead { 2 } else { self.first as u8 }
    }
}

/// The most files kept open between the look and the making (a screen can want a thousand).
const OPEN_FILES: usize = 64;

/// An answer, and whether it is a first picture only.
struct Answer {
    is: Preview,
    first: bool,
    /// The client has come for it ([`ThumbClient::waits`]).
    given: bool,
}

/// A screen's state in the service: its root, its passes, what it still wants and what it was answered.
struct Client {
    root: PathBuf,
    pass: u64,
    this_pass: HashSet<Ask>,
    /// This pass's asks are for what is not on the screen yet.
    ahead: bool,
    /// What the answer for each file was made from, until that is another (BROWSER-FRESH SR1832), with the turn it was noted.
    made_from: HashMap<String, (u64, Identity)>,
    /// The size each wanted picture will have in its ask's box, once its file was looked at.
    sizes: HashMap<Ask, (u32, u32)>,
    queue: HashMap<Ask, Want>,
    answers: HashMap<Ask, Answer>,
    /// The asks whose last answer GIVEN was a first picture (FIRST-NEVER-LAST SR1925): at most the asks of two passes.
    firsts: HashSet<Ask>,
    stats: Stats,
    room: usize,
}

/// Who wants a job, and that want's place.
struct Wanter {
    client: u64,
    ask: Ask,
    pass: u64,
    at: usize,
}

/// A file being looked at or made, and the clients that want it.
struct Job {
    id: u64,
    abs: PathBuf,
    wanters: Vec<Wanter>,
    flag: Arc<AtomicBool>,
    /// A maker's (a look is over before anyone can let go of it).
    making: bool,
    /// It was taken for what is not on the screen.
    ahead: bool,
    /// The client whose pass let go of it last (what it cost is counted there).
    dropped_by: Option<u64>,
}

struct Shared {
    clients: BTreeMap<u64, Client>,
    next_id: u64,
    /// The client served last by the looker and by the makers (round robin starts after it).
    last: [u64; 2],
    jobs: Vec<Job>,
    running_now: u32,
    store: Box<dyn Store + Send>,
    /// The path each kept file was last seen at, for a rescan to say which are gone.
    names: HashMap<Identity, String>,
    /// `names` is cut back to what the store still holds when it reaches this many.
    names_most: usize,
    stats: Stats,
    stop: bool,
    paused: bool,
    /// The absolute paths in the order their making started (tests; the last 4096).
    started: Vec<String>,
    /// How many makers there are.
    makers: usize,
}

const NAMES: usize = 1024;

impl Shared {
    /// GRID-ONE-MAKER (LEDGER SR1839): the screen waits for a picture. Where several make, one was kept free for it; a single
    /// maker at something no screen shows yet is told to stop, and that goes back behind the screen's ([`work`]). It is heard at the
    /// next look at the flag: within a film's or a document's next read, while a photo's decode goes on to its end.
    fn make_way(&mut self) {
        if self.makers == 1 {
            self.jobs.iter().filter(|j| j.making && j.ahead).for_each(|j| j.flag.store(true, Relaxed));
        }
    }
    fn keep(&mut self, id: Identity, abs: &Path, class: thumb_core::Class, t: Thumb) {
        self.store.put(&id, class, t);
        self.names.insert(id, abs.to_string_lossy().into_owned());
        if self.names.len() >= self.names_most {
            let store = &self.store;
            self.names.retain(|id, _| store.holds(id));
            self.names_most = (self.names.len() * 2).max(NAMES);
        }
    }
}

/// What the threads share, and what each kind waits on (the looker, the makers): an ask of a screen's hundreds wakes the
/// looker alone, never the makers, who would only stand in the face's way at the lock (BROWSER-GRID SR1831).
type Sh = Arc<(Mutex<Shared>, [Condvar; 2])>;

/// THE ONE THUMBNAIL SERVICE of a process (FINDERTHUMBS SR1499): one looker, [`Config::workers`] makers, one budget, one
/// memory-only store; each screen (the by-size view, the sidebar's browser) holds a [`ThumbClient`].
///
/// **Order and fairness.** The threads serve the union of the clients' wanted asks. The looker and the makers each
/// take the next job from the client after the one they served last that still wants something (round robin over the
/// clients' ids), and from that client the ask wanted in its NEWEST pass first (what just came into view), nearest first
/// within that pass (the order the screen asked in). The makers take asks with nothing on the screen before those that
/// show a first picture, and what no screen shows yet ([`Previews::ahead`]) only while no screen waits for anything; such
/// ones never have every maker, where there are several, so one that comes on the screen finds one free or soon free. With k clients wanting, a client's newest ask starts within k jobs: a busy browser never
/// freezes the usage map's pictures, and the map never starves the browser.
///
/// **Passes.** A client's [`Previews::pass`] drops only ITS OWN asks it did not ask again; a running job is stopped
/// by its flag only when no client wants it any more. Two clients wanting one file share one job.
pub struct ThumbService {
    sh: Sh,
    cfg: Config,
    gate: Arc<Gate>,
    threads: Vec<JoinHandle<()>>,
    /// What a card's film or sound says of itself (MATRIX-CARD-MEDIA SR1922).
    teller: crate::about::Teller,
}

static SERVICE: OnceLock<Arc<ThumbService>> = OnceLock::new();

/// The process's one service (made on first use, with [`Config::default`]).
pub fn service() -> Arc<ThumbService> {
    SERVICE.get_or_init(|| ThumbService::new(Config::default())).clone()
}

impl ThumbService {
    /// A service of its own (the process's is [`service`]; a test or a bench makes its own).
    pub fn new(cfg: Config) -> Arc<ThumbService> {
        ThumbService::over(cfg, Box::new(Cache::new(cfg.cache_bytes)))
    }

    /// The same, keeping its pictures in `store` (THUMB-STORE-TRAIT SR1787).
    pub fn over(cfg: Config, store: Box<dyn Store + Send>) -> Arc<ThumbService> {
        let sh: Sh = Arc::new((
            Mutex::new(Shared {
                clients: BTreeMap::new(),
                next_id: 1,
                last: [0; 2],
                jobs: Vec::new(),
                running_now: 0,
                store,
                names: HashMap::new(),
                names_most: NAMES,
                stats: Stats::default(),
                stop: false,
                paused: false,
                started: Vec::new(),
                makers: cfg.workers.max(1),
            }),
            [Condvar::new(), Condvar::new()],
        ));
        // Each maker's head (thumb_core reads it before it can say what the rest needs) is off the budget from the start.
        let workers = cfg.workers.max(1);
        let gate = Arc::new(Gate::new(cfg.hold_bytes.saturating_sub(workers as u64 * cfg.caps.head)));
        let mut threads = Vec::new();
        let s2 = sh.clone();
        threads.push(std::thread::Builder::new().name("matrix-thumbs-look".into()).spawn(move || look(cfg, s2)).expect("the thumbnail looker"));
        for _ in 0..workers {
            let (s2, g2) = (sh.clone(), gate.clone());
            threads.push(std::thread::Builder::new().name("matrix-thumbs".into()).spawn(move || work(cfg, s2, g2)).expect("a thumbnail maker"));
        }
        Arc::new(ThumbService { sh, cfg, gate, threads, teller: crate::about::Teller::new(cfg.caps) })
    }

    /// A screen's client: its asks' paths are relative to `root`.
    pub fn client(self: &Arc<ThumbService>, root: PathBuf) -> ThumbClient {
        let mut g = self.sh.0.lock().unwrap();
        let id = g.next_id;
        g.next_id += 1;
        g.clients.insert(id, Client { root, pass: 0, this_pass: HashSet::new(), ahead: false, made_from: HashMap::new(), sizes: HashMap::new(), queue: HashMap::new(), answers: HashMap::new(), firsts: HashSet::new(), stats: Stats::default(), room: 0 });
        ThumbClient { svc: self.clone(), id }
    }

    /// The most the makers ever held together, as they said it to the gate, and what they may.
    pub fn held(&self) -> (u64, u64) {
        (self.gate.most(), self.gate.budget)
    }

    /// Everything the threads have done, for every client.
    pub fn stats(&self) -> Stats {
        self.sh.0.lock().unwrap().stats
    }

    /// A test's or a bench's: while paused no thread starts a new job (those running finish).
    pub fn pause(&self, on: bool) {
        let (m, cv) = &*self.sh;
        m.lock().unwrap().paused = on;
        cv.iter().for_each(Condvar::notify_all);
    }

    /// The absolute paths in the order their making started (the last 4096).
    pub fn started(&self) -> Vec<String> {
        self.sh.0.lock().unwrap().started.clone()
    }

    /// True while no client wants anything and nothing runs.
    pub fn idle(&self) -> bool {
        let g = self.sh.0.lock().unwrap();
        g.jobs.is_empty() && g.clients.values().all(|c| c.queue.is_empty())
    }
}

impl Drop for ThumbService {
    fn drop(&mut self) {
        {
            let (m, cv) = &*self.sh;
            let mut g = m.lock().unwrap();
            g.stop = true;
            g.jobs.iter().for_each(|j| j.flag.store(true, Relaxed));
            cv.iter().for_each(Condvar::notify_all);
        }
        for t in self.threads.drain(..) {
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

    /// What the threads did for this client (the service's `max_running`).
    pub fn stats(&self) -> Stats {
        let g = self.svc.sh.0.lock().unwrap();
        Stats { max_running: g.stats.max_running, ..g.clients.get(&self.id).map(|c| c.stats).unwrap_or_default() }
    }

    /// The service's cache: bytes held and its cap.
    pub fn cache_bytes(&self) -> (usize, usize) {
        let g = self.svc.sh.0.lock().unwrap();
        g.store.used()
    }

    /// How many of its asks are still wanted and not yet started.
    pub fn wanted(&self) -> usize {
        let g = self.svc.sh.0.lock().unwrap();
        g.clients.get(&self.id).map_or(0, |c| c.queue.len())
    }

    /// True while this client wants nothing queued or running.
    pub fn idle(&self) -> bool {
        if self.svc.teller.waits(self.id) {
            return false;
        }
        let g = self.svc.sh.0.lock().unwrap();
        g.clients.get(&self.id).is_none_or(|c| c.queue.is_empty()) && !g.jobs.iter().any(|j| j.wanters.iter().any(|w| w.client == self.id))
    }

    /// True while a window on this client needs another frame: something is not done, or an answer to what its last frame asked for is there
    /// and was not come for (FIRST-NEVER-LAST, LEDGER SR1925). A frame comes for it, or no longer asks; so a window left alone comes to rest.
    pub fn waits(&self) -> bool {
        !self.idle() || self.svc.sh.0.lock().unwrap().clients.get(&self.id).is_some_and(|c| c.answers.iter().any(|(a, x)| !x.given && c.this_pass.contains(a)))
    }

    /// How many asks it remembers a first picture of (a test's).
    pub fn firsts(&self) -> usize {
        self.svc.sh.0.lock().unwrap().clients.get(&self.id).map_or(0, |c| c.firsts.len())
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

    /// The room this screen needs: `cells` pictures at once (usage_core `browse::visible`'s count). The cache grows to
    /// keep the last [`KEEP_SCREENS`] of the largest screen's, within [`Config::cache_max`], and is never smaller than
    /// [`Config::cache_bytes`].
    pub fn room(&self, cells: usize) {
        let cfg = &self.svc.cfg;
        let mut g = self.svc.sh.0.lock().unwrap();
        if let Some(c) = g.clients.get_mut(&self.id) {
            c.room = cells;
        }
        let most = g.clients.values().map(|c| c.room).max().unwrap_or(0);
        let one = cfg.caps.box_w as usize * cfg.caps.box_h as usize * 4;
        g.store.set_cap((most * KEEP_SCREENS).saturating_mul(one).min(cfg.cache_max).max(cfg.cache_bytes));
    }

    /// A rescan: forget every picture under this client's root that the new scan does not have (C6).
    pub fn rescanned(&self, usage: &usage_core::Usage) {
        let mut g = self.svc.sh.0.lock().unwrap();
        let Some(root) = g.clients.get(&self.id).map(|c| c.root.clone()) else { return };
        let kept: BTreeSet<String> = usage.nodes.iter().map(|n| abs_of(&root, &n.path).to_string_lossy().into_owned()).collect();
        let g = &mut *g;
        g.names.retain(|id, p| {
            let stays = !Path::new(p).starts_with(&root) || kept.contains(p);
            if !stays {
                g.store.forget(id);
            }
            stays
        });
        if let Some(c) = g.clients.get_mut(&self.id) {
            c.answers.retain(|a, _| usage.find(&a.path).is_some());
        }
    }
}

impl Drop for ThumbClient {
    fn drop(&mut self) {
        let mut g = self.svc.sh.0.lock().unwrap();
        g.clients.remove(&self.id);
        let (id, mut dropped) = (self.id, 0);
        for j in g.jobs.iter_mut() {
            j.wanters.retain(|w| w.client != id);
            if j.wanters.is_empty() && !j.flag.swap(true, Relaxed) {
                dropped += j.making as u64;
            }
        }
        g.stats.dropped += dropped;
    }
}

impl Previews for ThumbClient {
    fn pass(&mut self) {
        let id = self.id;
        let mut g = self.svc.sh.0.lock().unwrap();
        let g = &mut *g;
        let Some(c) = g.clients.get_mut(&id) else { return };
        let last = std::mem::take(&mut c.this_pass);
        c.pass += 1;
        c.ahead = false;
        c.queue.retain(|a, _| last.contains(a));
        c.answers.retain(|a, _| last.contains(a));
        c.sizes.retain(|a, _| last.contains(a));
        // What a pass that asks leaves out is off the screen. While a view moves it asks nothing, and keeps what it shows.
        if !last.is_empty() {
            c.firsts.retain(|a| last.contains(a));
        }
        // Only this client's own stale asks go; a running job stops only when nobody wants it.
        for j in g.jobs.iter_mut() {
            let before = j.wanters.len();
            j.wanters.retain(|w| w.client != id || last.contains(&w.ask));
            if j.wanters.len() < before && j.wanters.is_empty() {
                j.dropped_by = Some(id);
                j.flag.store(true, Relaxed);
                g.stats.dropped += j.making as u64;
                c.stats.dropped += j.making as u64;
            }
        }
    }
    fn preview(&mut self, ask: &Ask) -> Preview {
        let id = self.id;
        let (m, cv) = &*self.svc.sh;
        let mut g = m.lock().unwrap();
        let g = &mut *g;
        let job = g.jobs.iter_mut().find(|j| j.wanters.iter().any(|w| w.client == id && w.ask == *ask));
        let running = job.is_some();
        let Some(c) = g.clients.get_mut(&id) else { return Preview::None };
        // What the single maker is at came on the screen itself: no longer to be stopped for it.
        if let Some(j) = job.filter(|j| g.makers == 1 && j.ahead && !c.ahead && !j.flag.load(Relaxed)) {
            j.ahead = false;
        }
        let mut waits = false;
        if !c.this_pass.contains(ask) {
            c.this_pass.insert(ask.clone());
        }
        let (pass, at, ahead) = (c.pass, c.this_pass.len(), c.ahead);
        if let Some(w) = c.queue.get_mut(ask) {
            // It came on the screen: it is as new there as what is asked for the first time.
            if w.ahead && !ahead {
                (w.pass, w.at) = (pass, at);
                waits = w.looked;
                cv[if w.looked { MAKE } else { LOOK }].notify_one();
            }
            w.ahead = ahead;
        } else if !running && !c.answers.contains_key(ask) && c.queue.len() < CLIENT_ASKS {
            c.queue.insert(ask.clone(), Want { pass, at, looked: false, file: None, first: false, ahead });
            cv[LOOK].notify_one();
        }
        let is = match c.answers.get_mut(ask) {
            Some(a) => {
                a.given = true;
                if a.first {
                    c.firsts.insert(ask.clone());
                } else {
                    c.firsts.remove(ask);
                }
                a.is.clone()
            }
            None => Preview::Pending,
        };
        if waits {
            g.make_way();
        }
        is
    }
    fn more(&self, ask: &Ask) -> bool {
        // Of the answer given, not of what there is by now: the real one may have come since (FIRST-NEVER-LAST SR1925).
        self.svc.sh.0.lock().unwrap().clients.get(&self.id).is_some_and(|c| c.firsts.contains(ask))
    }
    fn size(&self, ask: &Ask) -> Option<(u32, u32)> {
        let g = self.svc.sh.0.lock().unwrap();
        g.clients.get(&self.id)?.sizes.get(ask).copied()
    }
    fn about(&mut self, ask: &Ask) -> Option<usage_core::About> {
        let root = self.svc.sh.0.lock().unwrap().clients.get(&self.id)?.root.clone();
        let Some(kind) = kind_of(ask.kind) else { return Some(usage_core::About::default()) };
        self.svc.teller.ask(self.id, abs_of(&root, &ask.path), kind)
    }
    fn ahead(&mut self) {
        if let Some(c) = self.svc.sh.0.lock().unwrap().clients.get_mut(&self.id) {
            c.ahead = true;
        }
    }
}

/// The files whose answers a client keeps the identity of: more than two screens of the largest hold.
const MADE_FROM: usize = 8 * CLIENT_ASKS;

impl Client {
    /// `path`'s answer was made from `id`. The first one noted stands until it is overtaken: another picture of the same file
    /// may still be on the screen from before.
    fn note(&mut self, path: &str, id: Identity) {
        if self.made_from.len() >= MADE_FROM {
            let old = self.pass.saturating_sub(1);
            let mut all: Vec<u64> = self.made_from.values().map(|v| v.0).collect();
            let half = *all.select_nth_unstable(MADE_FROM / 2).1;
            self.made_from.retain(|_, v| v.0 > half.min(old));
        }
        let pass = self.pass;
        self.made_from.entry(path.to_string()).or_insert((pass, id)).0 = pass;
    }
}

/// What a looker beside a client asks the service (BROWSER-FRESH SR1832): whether its answers are of what the files hold now.
pub struct Watch {
    svc: Arc<ThumbService>,
    id: u64,
}

impl ThumbClient {
    pub fn watch(&self) -> Watch {
        Watch { svc: self.svc.clone(), id: self.id }
    }
}

impl Watch {
    /// Of the files `now` (paths as the client asks for them, with what each is), those answered from other contents. The
    /// client's answers for them are let go of, so that asked again they are looked at again.
    pub fn overtaken(&self, now: &[(String, Identity)]) -> Vec<String> {
        let mut g = self.svc.sh.0.lock().unwrap();
        let Some(c) = g.clients.get_mut(&self.id) else { return Vec::new() };
        let old: Vec<String> = now.iter().filter(|(p, id)| c.made_from.get(p).is_some_and(|m| m.1 != *id)).map(|n| n.0.clone()).collect();
        if !old.is_empty() {
            let gone: HashSet<&str> = old.iter().map(String::as_str).collect();
            c.made_from.retain(|p, _| !gone.contains(p.as_str()));
            c.answers.retain(|a, _| !gone.contains(a.path.as_str()));
            c.sizes.retain(|a, _| !gone.contains(a.path.as_str()));
        }
        old
    }
    /// What the client's answer for `path` was made from.
    pub fn identity(&self, path: &str) -> Option<Identity> {
        self.svc.sh.0.lock().unwrap().clients.get(&self.id)?.made_from.get(path).map(|m| m.1)
    }
}

/// How long until a change to `id`'s file would surely give it another identity: a kernel's clock for these times goes in
/// steps of up to ten milliseconds, and two writes in one step look like one.
pub(crate) fn unsettled(id: &Identity) -> Duration {
    const STEP: i128 = 10_000_000;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as i128);
    match now - id.change {
        age @ 0..STEP => Duration::from_nanos((STEP - age) as u64),
        _ => Duration::ZERO,
    }
}

/// What is at `abs` now, never following a link.
pub(crate) fn identity_at(abs: &Path) -> Option<Identity> {
    std::fs::symlink_metadata(abs).ok().map(|md| identity_of(&md))
}

/// `abs` is what `id` says, still, and any change to it from now on would say otherwise.
fn still_is(abs: &Path, id: &Identity) -> bool {
    std::thread::sleep(unsettled(id));
    identity_at(abs).as_ref() == Some(id)
}

fn abs_of(root: &Path, rel: &str) -> PathBuf {
    let r = rel.trim_start_matches('/');
    if r.is_empty() { root.to_path_buf() } else { root.join(r) }
}

const LOOK: usize = 0;
const MAKE: usize = 1;

/// The next job of the looker or of a maker, by the stated order; every other client's ask for the same file (and the
/// same text limits) at the same step joins it.
fn next_job(g: &mut Shared, step: usize, makers: usize) -> Option<(Job, Option<(File, Identity)>)> {
    let due = |w: &Want| w.looked == (step == MAKE);
    let turn = g.clients.values().flat_map(|c| c.queue.values()).filter(|w| due(w)).map(Want::turn).min()?;
    // The last free maker waits for what comes on the screen.
    if step == MAKE && turn == 2 && makers > 1 && g.jobs.iter().filter(|j| j.making && j.ahead).count() + 1 >= makers {
        return None;
    }
    let due = |w: &Want| due(w) && w.turn() == turn;
    let ids: Vec<u64> = g.clients.iter().filter(|(_, c)| c.queue.values().any(due)).map(|(&i, _)| i).collect();
    let id = *ids.iter().find(|&&i| i > g.last[step]).or(ids.first())?;
    g.last[step] = id;
    let c = g.clients.get_mut(&id).expect("a listed client");
    let ask = c.queue.iter().filter(|(_, w)| due(w)).max_by_key(|(_, w)| (w.pass, std::cmp::Reverse(w.at))).map(|(a, _)| a.clone())?;
    let w = c.queue.remove(&ask)?;
    let abs = abs_of(&c.root, &ask.path);
    let same = |a: &Ask| a.kind == ask.kind && (a.kind != PreviewKind::Text || (a.max_bytes, a.max_lines) == (ask.max_bytes, ask.max_lines));
    let mut wanters = Vec::new();
    for (&o, oc) in g.clients.iter_mut() {
        let root = &oc.root;
        for (a, x) in oc.queue.extract_if(|a, x| x.looked == w.looked && same(a) && abs_of(root, &a.path) == abs) {
            wanters.push(Wanter { client: o, ask: a, pass: x.pass, at: x.at });
        }
    }
    wanters.insert(0, Wanter { client: id, ask, pass: w.pass, at: w.at });
    let n = g.next_id;
    g.next_id += 1;
    Some((Job { id: n, abs, wanters, flag: Arc::new(AtomicBool::new(false)), making: step == MAKE, ahead: w.ahead, dropped_by: None }, w.file))
}

/// Wait for a job at `step`; None when the service stops.
fn wait_for(sh: &Sh, step: usize, makers: usize) -> Option<(u64, PathBuf, Vec<Ask>, Arc<AtomicBool>, Option<(File, Identity)>)> {
    let (m, cv) = &**sh;
    let mut g = m.lock().unwrap();
    loop {
        if g.stop {
            return None;
        }
        if !g.paused {
            if let Some((job, file)) = next_job(&mut g, step, makers) {
                let r = (job.id, job.abs.clone(), job.wanters.iter().map(|w| w.ask.clone()).collect(), job.flag.clone(), file);
                if step == MAKE {
                    if g.started.len() >= 4096 {
                        g.started.remove(0);
                    }
                    let p = job.abs.to_string_lossy().into_owned();
                    g.started.push(p);
                    g.running_now += 1;
                    g.stats.max_running = g.stats.max_running.max(g.running_now);
                }
                g.jobs.push(job);
                return Some(r);
            }
        }
        g = cv[step].wait(g).unwrap();
    }
}

fn kind_of(k: PreviewKind) -> Option<Kind> {
    match k {
        PreviewKind::Picture => Some(Kind::Picture),
        PreviewKind::Film => Some(Kind::Film),
        PreviewKind::Sound => Some(Kind::Sound),
        PreviewKind::Page => Some(Kind::Page),
        PreviewKind::Text => None,
    }
}

/// A made thumbnail as the ask wants it: a picture scaled into the ask's box by thumb_core (never enlarged).
fn answer_of(t: &Thumb, ask: &Ask) -> Preview {
    match t {
        Thumb::Stored { pic, of } => match thumb_core::scale::into_box(pic.w, pic.h, &pic.rgba, ask.max_w, ask.max_h) {
            Some(p) => Preview::Stored(Still { w: p.w, h: p.h, rgba: p.rgba, of: *of }),
            None => Preview::None,
        },
        Thumb::Still { pic, length_ns, of } => match thumb_core::scale::into_box(pic.w, pic.h, &pic.rgba, ask.max_w, ask.max_h) {
            Some(p) => Preview::Still { still: Still { w: p.w, h: p.h, rgba: p.rgba, of: *of }, length_ns: *length_ns },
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

impl Made {
    fn answer(&self, ask: &Ask) -> Preview {
        match self {
            Made::Thumb(t) => answer_of(t, ask),
            Made::Text(p) => p.clone(),
            Made::Nothing => Preview::None,
        }
    }
}

/// A text's first lines (at most the ask's bytes and lines), through the ONE open, and what they are of.
fn text_head(abs: &Path, md: &Metadata, ask: &Ask, n: &mut Stats) -> (Made, Identity) {
    let id = identity_of(md);
    let Ok(file) = open_checked(abs, md) else { return (Made::Nothing, id) };
    n.opens += 1;
    std::thread::sleep(unsettled(&id));
    let mut head = Vec::new();
    if file.take(ask.max_bytes as u64).read_to_end(&mut head).is_err() {
        return (Made::Nothing, id);
    }
    (Made::Text(usage_core::card::head_lines(&head, ask.max_lines)), id)
}

/// What a look found.
enum Looked {
    /// Answered: nothing to make; what it was answered from.
    Done(Made, Identity),
    /// To be made: the file opened for it, and what its head says: its size, its own small picture if one will do.
    Make { file: Option<(File, Identity)>, says: Glance },
}

/// THE LOOKER: every wanted ask once, in the stated order, answering what needs no making.
fn look(cfg: Config, sh: Sh) {
    while let Some((id, abs, asks, flag, _)) = wait_for(&sh, LOOK, cfg.workers) {
        let mut n = Stats::default();
        let l = look_one(&abs, &asks, &flag, &cfg, &sh, &mut n);
        // Scaled before the lock is taken: the face wants it too.
        let of = |a: &Ask| match &l {
            Looked::Done(m, _) => m.answer(a),
            Looked::Make { says, .. } => says.first.as_ref().map_or(Preview::None, |t| answer_of(t, a)),
        };
        let is: Vec<(Ask, Preview)> = asks.into_iter().map(|a| { let p = of(&a); (a, p) }).collect();
        let (m, cv) = &*sh;
        let mut g = m.lock().unwrap();
        let k = g.jobs.iter().position(|j| j.id == id).expect("the job looked at");
        let job = g.jobs.swap_remove(k);
        g.stats.add(&n);
        match l {
            Looked::Done(_, id) => answer_all(&mut g, job.wanters, is, id, &n),
            Looked::Make { file, says } => {
                let kept: usize = g.clients.values().flat_map(|c| c.queue.values()).filter(|w| w.file.is_some()).count();
                let mut file = file.filter(|_| kept < OPEN_FILES);
                for Wanter { client, ask, pass, at } in job.wanters {
                    let Some(c) = g.clients.get_mut(&client) else { continue };
                    c.stats.add(&n);
                    let mut shown = false;
                    if let Some((w, h)) = says.size {
                        // As the picture is made: into the caps' box, and from there into the ask's.
                        let (w, h) = fitted(w, h, cfg.caps.box_w, cfg.caps.box_h);
                        c.sizes.insert(ask.clone(), fitted(w, h, ask.max_w, ask.max_h));
                    }
                    if let Some((_, p)) = is.iter().find(|(a, p)| *a == ask && *p != Preview::None) {
                        shown = true;
                        c.answers.insert(ask.clone(), Answer { is: p.clone(), first: true, given: false });
                    }
                    c.queue.insert(ask, Want { pass, at, looked: true, file: file.take(), first: shown, ahead: job.ahead });
                    cv[MAKE].notify_one();
                }
                if !job.ahead {
                    g.make_way();
                }
            }
        }
    }
}

fn look_one(abs: &Path, asks: &[Ask], flag: &Arc<AtomicBool>, cfg: &Config, sh: &Sh, n: &mut Stats) -> Looked {
    let Ok(md) = std::fs::symlink_metadata(abs) else { return Looked::Done(Made::Nothing, NOT_THERE) };
    if !md.file_type().is_file() {
        n.unopened += 1;
        return Looked::Done(Made::Nothing, identity_of(&md));
    }
    let Some(kind) = asks.first().and_then(|a| kind_of(a.kind)) else {
        let (made, id) = text_head(abs, &md, &asks[0], n);
        return Looked::Done(made, id);
    };
    let key = identity_of(&md);
    if let Some(t) = sh.0.lock().unwrap().store.get(&key, cfg.caps.class_of(kind)) {
        n.cache_hits += 1;
        return Looked::Done(Made::Thumb(t), key);
    }
    let Ok(file) = open_checked(abs, &md) else { return Looked::Done(Made::Nothing, key) };
    n.opens += 1;
    // SR1609: it must cover the largest ask for it.
    let at_least = asks.iter().fold((0, 0), |m, a| (m.0.max(a.max_w), m.1.max(a.max_h)));
    let says = file.try_clone().ok().and_then(|f| file_at::from_file(f).ok()).map(|src| thumb_core::glance(kind, src, &cfg.caps, at_least, flag)).unwrap_or_default();
    n.firsts += says.first.is_some() as u64;
    Looked::Make { file: Some((file, key)), says }
}

/// What a path with nothing at it is answered from: no file is this.
const NOT_THERE: Identity = Identity { volume: 0, object: 0, len: 0, mtime_ns: 0, change: 0 };

fn identity_of(md: &Metadata) -> Identity {
    Identity { volume: md.dev(), object: md.ino(), len: md.len(), mtime_ns: mtime_ns(md), change: change_of(md) }
}

/// Every wanter answered from what was made: the final answer (a first picture's place is taken). It is always noted what it is
/// `from`, "no picture" too: a file that could not be opened because it was being saved at that moment is looked at again only
/// because it is another now ([`Watch::overtaken`], SR1915).
fn answer_all(g: &mut Shared, wanters: Vec<Wanter>, is: Vec<(Ask, Preview)>, from: Identity, n: &Stats) {
    for w in wanters {
        let Some(c) = g.clients.get_mut(&w.client) else { continue };
        c.stats.add(n);
        let is = is.iter().find(|e| e.0 == w.ask).map_or(Preview::None, |e| e.1.clone());
        c.note(&w.ask.path, from);
        c.answers.insert(w.ask, Answer { is, first: false, given: false });
    }
}

/// A MAKER: one looked-at ask at a time, in the stated order.
fn work(cfg: Config, sh: Sh, gate: Arc<Gate>) {
    while let Some((id, abs, asks, flag, file)) = wait_for(&sh, MAKE, cfg.workers) {
        let mut n = Stats::default();
        let mut host = Maker { dec: HostDecoders, gate: &gate, held: 0, flag: flag.clone() };
        let (made, from, fired) = make_one(&abs, &asks[0], file, &flag, &cfg, &sh, &mut host, &mut n);
        drop(host); // what it held is gone: the next may take it
        let is: Vec<(Ask, Preview)> = asks.into_iter().map(|a| { let p = made.answer(&a); (a, p) }).collect();
        let mut g = sh.0.lock().unwrap();
        g.running_now -= 1;
        let k = g.jobs.iter().position(|j| j.id == id).expect("the running job");
        let job = g.jobs.swap_remove(k);
        g.stats.add(&n);
        if flag.load(Relaxed) && !fired {
            // Stopped because no pass wants it any more: thrown away, asked again if it is wanted again.
            if let Some(c) = job.dropped_by.and_then(|i| g.clients.get_mut(&i)) {
                c.stats.add(&n);
            }
            // Stopped to make way: still wanted, after what is on the screen.
            for Wanter { client, ask, pass, at } in job.wanters {
                if let Some(c) = g.clients.get_mut(&client) {
                    let first = c.answers.contains_key(&ask);
                    c.queue.entry(ask).or_insert(Want { pass, at, looked: true, file: None, first, ahead: true });
                }
            }
        } else {
            answer_all(&mut g, job.wanters, is, from, &n);
        }
    }
}

/// Make one: what it shows, what it was made from, and whether it spent its deadline. A picture of a file that changed while
/// it was being made is shown and not kept: the store holds nothing but what a file whole and still says (BROWSER-FRESH SR1832).
#[allow(clippy::too_many_arguments)]
fn make_one(abs: &Path, ask: &Ask, file: Option<(File, Identity)>, flag: &Arc<AtomicBool>, cfg: &Config, sh: &Sh, host: &mut Maker, n: &mut Stats) -> (Made, Identity, bool) {
    let nothing = |from| (Made::Nothing, from, false);
    let Some(kind) = kind_of(ask.kind) else { return nothing(NOT_THERE) };
    // Not kept open since the look: the ONE open again, by what is there now.
    let (file, key) = match file {
        Some(f) => f,
        None => {
            let seen = identity_at(abs).unwrap_or(NOT_THERE); // before it is opened: if it changes in between, this is not what is there
            let Ok((f, md)) = open_regular(abs) else { return nothing(seen) };
            n.opens += 1;
            (f, identity_of(&md))
        }
    };
    if let Some(t) = sh.0.lock().unwrap().store.get(&key, cfg.caps.class_of(kind)) {
        n.cache_hits += 1; // made for another ask since the look
        return (Made::Thumb(t), key, false);
    }
    let Ok(src) = file_at::from_file(file) else { return nothing(key) };
    let src = metered(src, flag.clone(), cfg.deadline);
    let t = thumb_core::make(kind, src.clone(), &cfg.caps, flag, host);
    n.runs += 1;
    n.timed_out += src.fired() as u64;
    // A thumbnail stopped because nobody wants it is not kept (it may be wanted again, and what there is of it may not be all: a
    // dark film's first picture, SR1860); one that spent its deadline is kept as it is (it would cost as much again).
    if (src.fired() || !flag.load(Relaxed)) && still_is(abs, &key) {
        sh.0.lock().unwrap().keep(key, abs, cfg.caps.class_of(kind), t.clone());
    }
    (Made::Thumb(t), key, src.fired())
}
