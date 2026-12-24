// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Matrix — shared-core. BROWSER-CARD (LEDGER SR1786; Peter, R144: "everything hovered over could have something
//! pop up to give user context"): one folder in the Finder's file browser on the host, the twin of
//! [`crate::usage::UsageView`]. What a row shows, when its card opens, what the card says and what is asked for are
//! usage_core's ([`Pane`]); this file is the platform arm: the folder listed by [`Finder::list`], a row's facts by one
//! `lstat`, the pictures by the process's ONE thumbnail service, and the folder's sizes walked on a thread of their
//! own, the first time something is pointed at. BROWSER-CARD-BIG (LEDGER SR1828): a card does not wait for that walk; it
//! opens with what is known and counts up as the walk says how far it is ([`Known`]). The window over it is [`crate::face`]
//! (SR1829), which shares [`Sizes`] with this view.

use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use bandy::state::{BrowseListing, FsOutcome};
use usage_core::browse::{Known, Mode, Pane, View, visible};
use usage_core::model::{Budget, Config, Count, Usage, build_watched};
use usage_core::treemap::Rect;
use usage_core::{Costs, Facts, Held, Totals};

use crate::finder::{Finder, rows_of};
use crate::thumbs::ThumbClient;
use crate::volume::StdVolume;

/// How many entries a folder's walk may count: a folder of more keeps the card of what was counted. The most memory a walk
/// of so many holds is measured: docs/dev/evidence/wave36-seat/cardmore/walk.txt.
pub const MOST_ENTRIES: u64 = 4_000_000;

/// The folder's walk under way: its flag, what it has counted since the face last looked, and where its answer comes.
struct Walk {
    stop: Arc<AtomicBool>,
    said: Arc<Mutex<Count>>,
    done: Receiver<Option<Usage>>,
}

impl Drop for Walk {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

/// One folder's sizes: its ONE walk, on a thread from the first time they are wanted, and what it has said.
pub struct Sizes {
    folder: String,
    vol: StdVolume,
    config: Config,
    model: Option<Usage>,
    walk: Option<Walk>,
    /// What the walk has counted; once it is stopped (a folder past its budget) all there will be, and it is not tried again.
    count: Count,
}

impl Sizes {
    pub fn new(root: std::path::PathBuf, folder: &str, config: Config) -> Sizes {
        let (vol, config) = (StdVolume::new(root), Config { whole_volume: false, ..config });
        Sizes { folder: folder.to_string(), count: Count::new(vol.costs(), config), vol, config, model: None, walk: None }
    }

    /// The walk is under way.
    pub fn walking(&self) -> bool {
        self.walk.is_some()
    }

    pub fn known(&self) -> Known<'_> {
        self.model.as_ref().map_or(Known::SoFar(&self.count), Known::Whole)
    }

    /// What the walk has counted of the folder at `path`, one directly in this one; it stays once the walk is done.
    pub fn counted(&self, path: &str) -> Option<&usage_core::model::Tally> {
        self.count.of(path)
    }
    /// It was given up.
    pub fn stopped(&self) -> bool {
        self.count.stopped
    }

    /// MATRIX-TRASH-BYSIZE (LEDGER SR1857): `f` keeps the model true. False: it could not, or a walk is under way, which cannot know.
    pub fn mend(&mut self, f: &mut dyn FnMut(&mut Usage) -> bool) -> bool {
        self.model.as_mut().map_or(self.walk.is_none() && !self.count.stopped, f)
    }

    /// The frame pass, never waiting: the walk begun if it is `wanted` and never was, and what it has said since taken over.
    pub fn frame(&mut self, wanted: bool) {
        if self.model.is_some() || self.count.stopped {
            return;
        }
        match self.walk.as_ref().map(|w| w.done.try_recv()) {
            None if wanted => self.walk = Some(walk(self.vol.root().to_path_buf(), self.folder.clone(), self.config)),
            None => {}
            Some(r) => {
                // Its last words are taken before it is let go of; while it is speaking, the next frame has them.
                if let Some(mut said) = self.walk.as_ref().and_then(|w| w.said.try_lock().ok()) {
                    self.count.take(&mut said);
                }
                if !matches!(r, Err(TryRecvError::Empty)) {
                    self.model = r.ok().flatten();
                    self.count.stopped = self.model.is_none();
                    self.walk = None;
                }
            }
        }
    }
}

/// One folder of the browser.
pub struct BrowserView {
    pub listing: BrowseListing,
    pub pane: Pane,
    pub thumbs: ThumbClient,
    vol: StdVolume,
    sizes: Sizes,
}

impl BrowserView {
    /// The folder `rel` (`""`: the root), its list in `view`, its cards anywhere in `bounds` (the list's own coordinates).
    pub fn open(finder: &Finder, rel: &str, config: Config, mode: Mode, view: View, bounds: Rect) -> Result<BrowserView, FsOutcome> {
        Ok(BrowserView::of(finder, finder.list(rel)?, config, mode, view, bounds))
    }

    /// A folder already listed (what [`Finder::reveal`] answers: then `pane.reveal` its row).
    pub fn of(finder: &Finder, listing: BrowseListing, config: Config, mode: Mode, view: View, bounds: Rect) -> BrowserView {
        let root = finder.root().to_path_buf();
        let pane = Pane::new(rows_of(&listing), mode, view, bounds);
        let v = BrowserView {
            sizes: Sizes::new(root.clone(), &listing.path, config),
            listing,
            pane,
            thumbs: crate::thumbs::service().client(root.clone()),
            vol: StdVolume::new(root),
        };
        v.room();
        v
    }

    /// The window changed.
    pub fn resize(&mut self, view: View, bounds: Rect) {
        self.pane.resize(view, bounds);
        self.room();
    }

    /// The folder's sizes are being walked.
    pub fn walking(&self) -> bool {
        self.sizes.walking()
    }

    fn room(&self) {
        self.thumbs.room(visible(self.pane.mode(), self.pane.view(), self.pane.rows().len()).len());
    }

    /// The face's frame pass, never waiting: the card and the rows' pictures. True when something on screen changed.
    pub fn frame(&mut self) -> bool {
        self.sizes.frame(self.pane.resting());
        let vol = &mut self.vol;
        self.pane.poll(self.sizes.known(), &mut |p| vol.facts(p), &mut self.thumbs)
    }
}

/// `rel`'s sizes, walked on a thread that stops soon after nobody wants them.
fn walk(root: std::path::PathBuf, rel: String, config: Config) -> Walk {
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, done) = channel();
    let mut vol = Stoppable { vol: StdVolume::new(root), stop: stop.clone() };
    let said = Arc::new(Mutex::new(Count::new(vol.costs(), config)));
    let says = said.clone();
    // Not started (no thread to be had): the sender is dropped here, which reads as a refusal.
    let _ = std::thread::Builder::new().name("matrix-browse-walk".into()).spawn(move || {
        let budget = Budget { max_entries: MOST_ENTRIES, ..Budget::default() };
        let whole = build_watched(&mut vol, &rel, &budget, config, &mut |path, t| {
            if let Ok(mut c) = says.lock() {
                c.note(path, t);
            }
        });
        let _ = tx.send(whole.ok());
    });
    Walk { stop, said, done }
}

/// The Finder's walker, which can read nothing more once it is told to stop: the walk goes into no other folder and ends
/// by itself, and what it answers goes to nobody.
struct Stoppable {
    vol: StdVolume,
    stop: Arc<AtomicBool>,
}

impl matrix_core::Volume for Stoppable {
    type Error = std::io::Error;
    fn list(&mut self, dir: &str) -> std::io::Result<Vec<matrix_core::Entry>> {
        self.vol.list(dir)
    }
    fn stat(&mut self, path: &str) -> Option<matrix_core::Stat> {
        self.vol.stat(path)
    }
    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        self.vol.read(path)
    }
}

impl Held for Stoppable {
    fn names(&mut self, dir: &str) -> std::io::Result<Vec<String>> {
        self.vol.names(dir)
    }
    fn facts(&mut self, path: &str) -> Option<Facts> {
        if self.stop.load(Relaxed) { None } else { self.vol.facts(path) }
    }
    fn totals(&mut self) -> Option<Totals> {
        self.vol.totals()
    }
    fn costs(&self) -> Costs {
        self.vol.costs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A walk nobody wants goes into no other folder.
    #[test]
    fn a_stopped_walk_goes_no_further() {
        let d = tempfile::tempdir().unwrap();
        for i in 0..50 {
            std::fs::create_dir_all(d.path().join(format!("a{i}/b/c"))).unwrap();
        }
        let config = Config { now: 1, old_days: None, old_min_blocks: 0, whole_volume: false };
        let items = |stop: bool| {
            let mut vol = Stoppable { vol: StdVolume::new(d.path()), stop: Arc::new(AtomicBool::new(stop)) };
            usage_core::model::build(&mut vol, "", &Budget::default(), config).map_or(0, |u| u.nodes.len())
        };
        assert!(items(false) > 150 && items(true) <= 1, "{} {}", items(false), items(true));
        let w = walk(d.path().to_path_buf(), String::new(), config);
        let stop = w.stop.clone();
        drop(w);
        assert!(stop.load(Relaxed), "letting go of it tells it");
    }

    /// BROWSER-CARD-BIG (SR1828): the face never waits for the walk, even while the walk is at the very place they share;
    /// the card opens with what is known, and what was said meanwhile comes with a later frame.
    #[test]
    fn a_frame_never_waits_for_the_walk() {
        use std::time::{Duration, Instant};
        use usage_core::browse::{DWELL_MS, ROW_H};
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("Trip")).unwrap();
        std::fs::write(d.path().join("Trip/one.txt"), "one").unwrap();
        let config = Config { now: 2_000_000_000, old_days: None, old_min_blocks: 0, whole_volume: false };
        let (view, bounds) = (View { w: 260, h: 4 * ROW_H, scroll: 0 }, Rect { x: 0, y: 0, w: 600, h: 400 });
        let mut v = BrowserView::open(&Finder::new(d.path().to_path_buf()), "", config, Mode::List, view, bounds).unwrap();
        // A walk that has started, holds what they share, and has not answered.
        let (tx, done) = channel();
        let said = Arc::new(Mutex::new(Count::new(v.vol.costs(), config)));
        v.sizes.walk = Some(Walk { stop: Arc::new(AtomicBool::new(false)), said: said.clone(), done });
        let (held, release) = (channel(), channel::<()>());
        let holder = std::thread::spawn(move || {
            let mut c = said.lock().unwrap();
            c.note("Trip", &usage_core::model::Tally { items: 501, blocks: 9, ..Default::default() });
            held.0.send(()).unwrap();
            let _ = release.1.recv_timeout(Duration::from_secs(20));
        });
        held.1.recv().unwrap();
        v.pane.pointer(Some((40, 9)), 1_000);
        v.pane.tick(1_000 + DWELL_MS);
        let t = Instant::now();
        for _ in 0..50 {
            v.frame();
        }
        assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
        let says = |v: &BrowserView| v.pane.card().unwrap().content.facts.clone();
        assert!(says(&v).last().unwrap() == usage_core::words::COUNTING && says(&v).len() == 4, "{:?}", says(&v));
        release.0.send(()).unwrap();
        holder.join().unwrap();
        assert!(v.frame() && says(&v).contains(&"500 items so far".to_string()), "{:?}", says(&v));
        // It gives up: the card keeps what was counted and says so, and no other walk is begun.
        tx.send(None).unwrap();
        v.frame();
        assert!(says(&v).contains(&"More than 500 items".to_string()) && !v.walking(), "{:?}", says(&v));
        v.frame();
        assert!(!v.walking());
    }
}
