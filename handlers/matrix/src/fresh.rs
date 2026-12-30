// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Matrix — shared-core's host face. BROWSER-FRESH (LEDGER SR1832; Peter: "creating and keeping thumbnails up to date is
//! something all OSes struggle with"): the host's answer to usage_core's one question ([`Changes`]): LOOKING. A host has nothing
//! that says a file changed without being asked (a watcher is another machine on every system, and misses what a network disk
//! does), so while a window shows a folder a thread of its own looks, every [`EVERY`]:
//!
//! - at each file ON THE SCREEN, by one `lstat`: other contents than the picture shown was made from ([`Watch`], the identity
//!   the store itself goes by) is news;
//! - at the folder, by one: only when that moved is it listed again.
//!
//! Nothing is opened and nothing off the screen is looked at: a file is looked at as it comes on. The face never waits. When a
//! look takes long (a slow disk, a huge folder) the next waits ten times as long as it took. While the window cannot be seen it does not
//! look, and when it can again it looks at once, if a look was due meanwhile (SURFACE-LEAVE, LEDGER SR1836). On UnaFS none of this is needed.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use thumb_core::Identity;
use usage_core::browse::Row;
use usage_core::fresh::{Changed, Changes};

use crate::finder::{Finder, rows_of};
use crate::thumbs::{Watch, identity_at, unsettled};

/// How often it looks.
pub const EVERY: Duration = Duration::from_secs(2);

/// What is shown, and what was found.
#[derive(Default)]
struct Shown {
    /// Raised with every folder shown: an answer about another is thrown away.
    turn: u64,
    folder: Option<String>,
    /// The folder as it was before it was listed; None: not to be relied on, list it again.
    stamp: Option<Identity>,
    names: Arc<HashSet<String>>,
    on_screen: Vec<String>,
    found: Option<Changed>,
    /// The window cannot be seen.
    away: bool,
    stop: bool,
}

/// The looker of one window.
pub struct Fresh {
    root: PathBuf,
    sh: Arc<(Mutex<Shown>, Condvar)>,
    looks: Arc<AtomicU64>,
}

impl Fresh {
    pub fn new(root: PathBuf, watch: Watch, every: Duration) -> Fresh {
        let sh: Arc<(Mutex<Shown>, Condvar)> = Arc::default();
        let looks = Arc::new(AtomicU64::new(0));
        let (s, n, r) = (sh.clone(), looks.clone(), root.clone());
        // No thread to be had: nothing is found, and the window shows what it showed.
        let _ = std::thread::Builder::new().name("matrix-fresh".into()).spawn(move || look(&r, &s, &n, &watch, every));
        Fresh { root, sh, looks }
    }

    /// `folder` as it is before it is listed, for [`Fresh::show`].
    pub fn before(&self, folder: &str) -> Option<Identity> {
        identity_at(&under(&self.root, folder)).filter(|id| unsettled(id).is_zero())
    }

    /// `rows` are shown, of `folder` as it was `before` they were read.
    pub fn show(&self, folder: &str, before: Option<Identity>, rows: &[Row]) {
        let mut g = self.sh.0.lock().unwrap();
        *g = Shown { turn: g.turn + 1, folder: Some(folder.into()), stamp: before, names: names(rows), away: g.away, ..Shown::default() };
    }

    /// Something was found that nobody has asked for yet.
    pub fn found(&self) -> bool {
        self.sh.0.try_lock().is_ok_and(|g| g.found.is_some())
    }

    /// How many things it has looked at (one `lstat` each, a listing's among them).
    pub fn looks(&self) -> u64 {
        self.looks.load(Relaxed)
    }
}

impl Changes for Fresh {
    fn since(&mut self, on_screen: &[&str]) -> Option<Changed> {
        let mut g = self.sh.0.try_lock().ok()?;
        if g.on_screen != on_screen {
            g.on_screen = on_screen.iter().map(|s| s.to_string()).collect();
        }
        g.found.take()
    }
    fn looking(&mut self, seen: bool) {
        self.sh.0.lock().unwrap().away = !seen;
        self.sh.1.notify_all();
    }
}

impl Drop for Fresh {
    fn drop(&mut self) {
        self.sh.0.lock().unwrap().stop = true;
        self.sh.1.notify_all();
    }
}

fn names(rows: &[Row]) -> Arc<HashSet<String>> {
    Arc::new(rows.iter().map(|r| r.path.clone()).collect())
}

fn under(root: &Path, rel: &str) -> PathBuf {
    let rel = rel.trim_start_matches('/');
    if rel.is_empty() { root.to_path_buf() } else { root.join(rel) }
}

fn look(root: &Path, sh: &(Mutex<Shown>, Condvar), looks: &AtomicU64, watch: &Watch, every: Duration) {
    let finder = Finder::new(root.to_path_buf());
    let mut pause = every;
    loop {
        let (turn, folder, stamp, before, on_screen) = {
            let g = sh.1.wait_timeout_while(sh.0.lock().unwrap(), pause, |g| !g.stop).unwrap().0;
            let g = sh.1.wait_while(g, |g| g.away && !g.stop).unwrap();
            if g.stop {
                return;
            }
            let Some(folder) = g.folder.clone() else { continue };
            (g.turn, folder, g.stamp, g.names.clone(), g.on_screen.clone())
        };
        let began = Instant::now();
        let (mut now, mut gone) = (Vec::new(), Vec::new());
        looks.fetch_add(on_screen.len() as u64 + 1, Relaxed);
        for p in on_screen {
            match identity_at(&under(root, &p)) {
                Some(id) => now.push((p, id)),
                None => gone.push(p),
            }
        }
        let mut c = Changed { files: watch.overtaken(&now), ..Changed::default() };
        let mut is = identity_at(&under(root, &folder));
        let mut listed = None;
        if is != stamp || is.is_none() {
            // A folder changed this very moment may change again under the same stamp: that is waited out first.
            if let Some(wait) = is.as_ref().map(unsettled).filter(|w| !w.is_zero()) {
                std::thread::sleep(wait);
                is = identity_at(&under(root, &folder));
            }
            if let Ok(l) = finder.list(&folder) {
                let rows = rows_of(&l);
                looks.fetch_add(rows.len() as u64, Relaxed);
                for p in gone {
                    let Some(was) = watch.identity(&p) else { continue };
                    let new = rows.iter().filter(|r| r.kind == matrix_core::Kind::File && !before.contains(&r.path));
                    let same = |r: &&Row| identity_at(&under(root, &r.path)).is_some_and(|id| (id.volume, id.object) == (was.volume, was.object));
                    if let Some(r) = new.inspect(|_| { looks.fetch_add(1, Relaxed); }).find(same) {
                        c.renamed.push((p, r.path.clone()));
                    }
                }
                listed = Some(names(&rows));
                c.rows = Some(rows);
            }
        }
        pause = every.max(began.elapsed() * 10);
        if c == Changed::default() {
            continue;
        }
        let mut g = sh.0.lock().unwrap();
        if g.turn != turn {
            continue;
        }
        if let Some(names) = listed {
            (g.names, g.stamp) = (names, is);
        }
        // What nobody has taken yet is still news.
        let had = g.found.take().unwrap_or_default();
        c.files.extend(had.files);
        c.renamed.splice(..0, had.renamed);
        c.rows = c.rows.or(had.rows);
        g.found = Some(c);
    }
}
