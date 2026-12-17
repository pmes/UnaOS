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

use std::fs::{File, Metadata};
use std::io::Read as _;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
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

struct Pic(Box<dyn VideoDecoder>);
impl FirstPicture for Pic {
    fn decode(&mut self, pkt: &Packet) -> Result<Option<Rgba>, ()> {
        match self.0.decode(pkt) {
            Ok(Some(f)) => Ok(Some(Rgba { w: f.width, h: f.height, rgba: f.to_rgba() })),
            Ok(None) => Ok(None),
            Err(_) => Err(()),
        }
    }
}

/// The host's decoder registry and its ONE bare-audio reader.
pub struct HostDecoders;
impl Host for HostDecoders {
    fn video(&mut self, t: &Track) -> Option<Box<dyn FirstPicture>> {
        decoder_for(t).ok().filter(|d| d.is_real()).map(|d| Box::new(Pic(d)) as Box<dyn FirstPicture>)
    }
    fn bare_audio(&mut self, src: Arc<dyn ReadAt>) -> Box<dyn thumb_core::AudioRead> {
        Box::new(file_at::Reader::new(src, Default::default()))
    }
}

// ---- the worker ----

/// What the worker has done (for the tests and the log).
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
    /// The most thumbnails ever made at once (C4: 1).
    pub max_running: u32,
}

struct Shared {
    queue: Vec<Ask>,
    /// The asks of the pass under way, and of the last whole one.
    this_pass: Vec<Ask>,
    answers: Vec<(Ask, Preview)>,
    running: Option<(Ask, Arc<AtomicBool>)>,
    running_now: u32,
    cache: Cache,
    stats: Stats,
    stop: bool,
}

/// The host's [`Previews`] for one folder view: a worker thread, a deadline, a memory-only cache.
pub struct Thumbs {
    sh: Arc<(Mutex<Shared>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl Thumbs {
    /// Pictures for the view anchored at `root` (the card's and the cells' paths are relative to it).
    pub fn new(root: PathBuf, cfg: Config) -> Thumbs {
        let sh = Arc::new((
            Mutex::new(Shared { queue: Vec::new(), this_pass: Vec::new(), answers: Vec::new(), running: None, running_now: 0, cache: Cache::new(cfg.cache_bytes), stats: Stats::default(), stop: false }),
            Condvar::new(),
        ));
        let s2 = sh.clone();
        let worker = std::thread::Builder::new().name("matrix-thumbs".into()).spawn(move || work(root, cfg, s2)).expect("the thumbnail worker");
        Thumbs { sh, worker: Some(worker) }
    }

    pub fn stats(&self) -> Stats {
        self.sh.0.lock().unwrap().stats
    }

    /// The cache's bytes held and its cap.
    pub fn cache_bytes(&self) -> (usize, usize) {
        let g = self.sh.0.lock().unwrap();
        (g.cache.used(), g.cache.cap())
    }

    /// True while nothing is queued or running.
    pub fn idle(&self) -> bool {
        let g = self.sh.0.lock().unwrap();
        g.queue.is_empty() && g.running.is_none()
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

    /// A rescan: forget every picture of a path the new scan does not have (C6).
    pub fn rescanned(&self, usage: &usage_core::Usage) {
        let mut g = self.sh.0.lock().unwrap();
        g.cache.retain(|p| usage.find(p).is_some());
        g.answers.retain(|(a, _)| usage.find(&a.path).is_some());
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        {
            let (m, cv) = &*self.sh;
            let mut g = m.lock().unwrap();
            g.stop = true;
            if let Some((_, f)) = &g.running {
                f.store(true, Relaxed);
            }
            cv.notify_all();
        }
        if let Some(t) = self.worker.take() {
            let _ = t.join();
        }
    }
}

impl Previews for Thumbs {
    fn pass(&mut self) {
        let mut g = self.sh.0.lock().unwrap();
        let last = std::mem::take(&mut g.this_pass);
        g.queue.retain(|a| last.contains(a));
        g.answers.retain(|(a, _)| last.contains(a));
        if let Some((a, f)) = &g.running {
            if !last.contains(a) {
                f.store(true, Relaxed);
            }
        }
    }
    fn preview(&mut self, ask: &Ask) -> Preview {
        let (m, cv) = &*self.sh;
        let mut g = m.lock().unwrap();
        if !g.this_pass.contains(ask) {
            g.this_pass.push(ask.clone());
        }
        if let Some((_, p)) = g.answers.iter().find(|(a, _)| a == ask) {
            return p.clone();
        }
        let running = g.running.as_ref().is_some_and(|(a, _)| a == ask);
        if !running && !g.queue.contains(ask) {
            g.queue.push(ask.clone());
            cv.notify_all();
        }
        Preview::Pending
    }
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
        Thumb::Strip { peaks, length_ns: Some(n) } => Preview::Strip { peaks: peaks.clone(), length_ns: *n },
        Thumb::Strip { length_ns: None, .. } => Preview::None,
        Thumb::Length(n) => Preview::Length(*n),
        Thumb::Nothing(_) => Preview::None,
    }
}

/// A text's first lines (at most the ask's bytes and lines), through the ONE open.
fn text_head(abs: &Path, ask: &Ask, sh: &Arc<(Mutex<Shared>, Condvar)>) -> Preview {
    let file = match open_regular(abs) {
        Ok((f, _)) => {
            sh.0.lock().unwrap().stats.opens += 1;
            f
        }
        Err(_) => return Preview::None,
    };
    let mut head = Vec::new();
    if file.take(ask.max_bytes as u64).read_to_end(&mut head).is_err() {
        return Preview::None;
    }
    let text = String::from_utf8_lossy(&head);
    Preview::Lines(text.lines().take(ask.max_lines as usize).map(|l| l.replace('\t', "    ")).collect())
}

fn work(root: PathBuf, cfg: Config, sh: Arc<(Mutex<Shared>, Condvar)>) {
    let dog = Watchdog::new();
    let mut host = HostDecoders;
    loop {
        let (ask, flag) = {
            let (m, cv) = &*sh;
            let mut g = m.lock().unwrap();
            while g.queue.is_empty() && !g.stop {
                g = cv.wait(g).unwrap();
            }
            if g.stop {
                return;
            }
            let ask = g.queue.remove(0);
            let flag = Arc::new(AtomicBool::new(false));
            g.running = Some((ask.clone(), flag.clone()));
            g.running_now += 1;
            g.stats.max_running = g.stats.max_running.max(g.running_now);
            (ask, flag)
        };
        dog.watch(flag.clone(), cfg.deadline);
        let abs = {
            let r = ask.path.trim_start_matches('/');
            if r.is_empty() { root.clone() } else { root.join(r) }
        };
        let answer = make_one(&abs, &ask, &flag, &cfg, &sh, &mut host, &dog);
        let fired = dog.clear();
        let (m, cv) = &*sh;
        let mut g = m.lock().unwrap();
        g.running = None;
        g.running_now -= 1;
        match answer {
            // Stopped because no pass wants it any more: thrown away, asked again if it is wanted again.
            _ if flag.load(Relaxed) && !fired => g.stats.dropped += 1,
            a => {
                if fired {
                    g.stats.timed_out += 1;
                }
                g.answers.push((ask, a));
            }
        }
        cv.notify_all();
    }
}

fn make_one(abs: &Path, ask: &Ask, flag: &Arc<AtomicBool>, cfg: &Config, sh: &Arc<(Mutex<Shared>, Condvar)>, host: &mut HostDecoders, dog: &Watchdog) -> Preview {
    let md = match std::fs::symlink_metadata(abs) {
        Ok(m) => m,
        Err(_) => return Preview::None,
    };
    if !md.file_type().is_file() {
        sh.0.lock().unwrap().stats.unopened += 1;
        return Preview::None;
    }
    let Some(kind) = kind_of(ask.kind) else { return text_head(abs, ask, sh) };
    let key = Key { path: ask.path.clone(), len: md.len(), mtime_ns: mtime_ns(&md) };
    {
        let mut g = sh.0.lock().unwrap();
        if let Some(t) = g.cache.get(&key).cloned() {
            g.stats.cache_hits += 1;
            return answer_of(&t, ask);
        }
    }
    let file = match open_checked(abs, &md) {
        Ok(f) => f,
        Err(_) => return Preview::None,
    };
    sh.0.lock().unwrap().stats.opens += 1;
    let Ok(src) = file_at::from_file(file) else { return Preview::None };
    let t = thumb_core::make(kind, src, &cfg.caps, flag, host);
    let mut g = sh.0.lock().unwrap();
    g.stats.runs += 1;
    // A thumbnail stopped because nobody wants it is not kept (it may be wanted again); one the deadline stopped is
    // kept as no picture (it would take as long again).
    let unwanted = matches!(t, Thumb::Nothing(Why::Cancelled)) && !dog_fired(dog);
    if !unwanted {
        g.cache.put(key, t.clone());
    }
    answer_of(&t, ask)
}

fn dog_fired(dog: &Watchdog) -> bool {
    dog.st.0.lock().unwrap().fired
}
