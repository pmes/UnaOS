// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Matrix — shared-core. BROWSER-CARD (LEDGER SR1786; Peter, R144: "everything hovered over could have something
//! pop up to give user context"): one folder in the Finder's file browser on the host, the twin of
//! [`crate::usage::UsageView`]. What a row shows, when its card opens, what the card says and what is asked for are
//! usage_core's ([`Pane`]); this file is the platform arm: the folder listed by [`Finder::list`], a row's facts by one
//! `lstat`, the pictures by the process's ONE thumbnail service, and the folder's sizes walked on a thread of their
//! own, the first time something is pointed at. No window calls it yet (docs/dev/evidence/wave36-seat/finderthumbs/live-browser.md).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use bandy::state::{BrowseListing, FsOutcome};
use usage_core::browse::{Mode, Pane, View, visible};
use usage_core::model::{Budget, Config, Usage, build};
use usage_core::treemap::Rect;
use usage_core::{Costs, Facts, Held, Totals};

use crate::finder::{Finder, rows_of};
use crate::thumbs::ThumbClient;
use crate::volume::StdVolume;

/// The folder's walk under way: its flag, and where its answer comes.
struct Walk {
    stop: Arc<AtomicBool>,
    done: Receiver<Option<Usage>>,
}

impl Drop for Walk {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

/// One folder of the browser.
pub struct BrowserView {
    pub listing: BrowseListing,
    pub pane: Pane,
    pub thumbs: ThumbClient,
    vol: StdVolume,
    config: Config,
    model: Option<Usage>,
    walk: Option<Walk>,
    /// The walk was refused (a folder past its budget): it is not tried again.
    refused: bool,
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
            listing,
            pane,
            thumbs: crate::thumbs::service().client(root.clone()),
            vol: StdVolume::new(root),
            config: Config { whole_volume: false, ..config },
            model: None,
            walk: None,
            refused: false,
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
        self.walk.is_some()
    }

    fn room(&self) {
        self.thumbs.room(visible(self.pane.mode(), self.pane.view(), self.pane.rows().len()).len());
    }

    /// The face's frame pass, never waiting: the card and the rows' pictures. True when something on screen changed.
    pub fn frame(&mut self) -> bool {
        if self.model.is_none() && !self.refused {
            match self.walk.as_ref().map(|w| w.done.try_recv()) {
                None if self.pane.resting() => self.walk = Some(walk(self.vol.root().to_path_buf(), self.listing.path.clone(), self.config)),
                None | Some(Err(TryRecvError::Empty)) => {}
                Some(r) => {
                    self.model = r.ok().flatten();
                    self.refused = self.model.is_none();
                    self.walk = None;
                }
            }
        }
        let vol = &mut self.vol;
        self.pane.poll(self.model.as_ref(), &mut |p| vol.facts(p), &mut self.thumbs)
    }
}

/// `rel`'s sizes, walked on a thread that stops soon after nobody wants them.
fn walk(root: std::path::PathBuf, rel: String, config: Config) -> Walk {
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, done) = channel();
    let flag = stop.clone();
    // Not started (no thread to be had): the sender is dropped here, which reads as a refusal.
    let _ = std::thread::Builder::new().name("matrix-browse-walk".into()).spawn(move || {
        let mut vol = Stoppable { vol: StdVolume::new(root), stop: flag };
        let _ = tx.send(build(&mut vol, &rel, &Budget::default(), config).ok());
    });
    Walk { stop, done }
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
            build(&mut vol, "", &Budget::default(), config).map_or(0, |u| u.nodes.len())
        };
        assert!(items(false) > 150 && items(true) <= 1, "{} {}", items(false), items(true));
        let w = walk(d.path().to_path_buf(), String::new(), config);
        let stop = w.stop.clone();
        drop(w);
        assert!(stop.load(Relaxed), "letting go of it tells it");
    }
}
