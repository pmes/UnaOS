// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Matrix — shared-core. AMBERUSAGE (SR1358; R140: "it should integrate with the file browser and be fully
//! interactive"): the Finder's BY-SIZE VIEW. Every behaviour (the walk, the map, the list, the selection, the
//! outdated-first list, the words, the pixels) is `usage_core`'s; this file is the platform arm only: it builds the
//! model over the Finder's own walker (`StdVolume`) or a UnaFS vault, and turns the view's requests into the
//! Finder's EXISTING verbs.
//!
//! The interlock is the Finder's own: the view's Delete is `Finder::run_verb(FsVerb::Delete, path, None, false)`,
//! which answers `NeedsConfirm`; only the person's confirmation re-issues it with `confirmed: true`, and a confirmed
//! Delete is the ONE Trash (trash_core through the attached vault), refused with no vault. Nothing here deletes.
//!
//! AMBERTHUMBS (SR1485, replacing AMBERHOVER SR1380's bus road): the card's and the pictured cells' previews are
//! answered by [`crate::thumbs::Thumbs`], the host's one worker over thumb_core (the ONE core that decides what a
//! file shows), reading through the one checked open. The bus road (Facet's `ImageOpen` / `ImageRender`, Stria's
//! `MediaPoster`) is gone from the view: it read whole files and decoded at full size, and no picture of a person's
//! file now leaves this process (C8). FINDERTHUMBS (SR1499): the view is one client of the process's ONE service
//! (`thumbs::service`), the sidebar's browser another; one worker, one cache. A vault view has no pictures yet (its files are not host files: the UnaOS
//! face, owed): its cards say their words.

use std::path::PathBuf;

use bandy::state::{FsOutcome, FsVerb};
use usage_core::model::{Budget, Config, Refusal, build};
use usage_core::browse::{Mode, View};
use usage_core::{Effect, Face, Input, Plan};

use crate::finder::{Finder, NotRevealed, Revealed};
use crate::volume::StdVolume;

/// What the view's request became.
#[derive(Debug, Clone, PartialEq)]
pub enum Routed {
    /// The Finder's answer to a Delete of `path` (`NeedsConfirm` until the person confirms).
    Delete { path: String, outcome: FsOutcome },
    /// Show `path`: the Finder lists the folder it is in ([`UsageView::reveal`] answers it).
    Reveal { path: String, folder: String },
    /// The person opened this file's kept versions (the view shows them; restoring is Quarry's / the shell's verb).
    Versions(String),
    /// The person asked to remove these candidates: the plan, for a performer. Not carried out here.
    Plan(Plan),
}

/// The by-size view of one folder or vault.
pub struct UsageView {
    pub face: Face,
    /// AMBERTHUMBS (SR1485): the folder view's pictures (none for a vault view).
    pub thumbs: Option<crate::thumbs::Thumbs>,
    /// USAGE-REVEAL (SR1595): the host root the view's paths are under (none for a vault view).
    root: Option<PathBuf>,
}

fn folder_of(path: &str) -> String {
    match path.trim_end_matches('/').rsplit_once('/') {
        Some((p, _)) => p.to_string(),
        None => String::new(),
    }
}

impl UsageView {
    /// The view of a folder under a host root (workspace-relative `rel`, `""` = the root), through the Finder's walker.
    pub fn of_folder(root: PathBuf, rel: &str, config: Config, w: i32, h: i32) -> Result<UsageView, Refusal> {
        let mut vol = StdVolume::new(root.clone());
        let usage = build(&mut vol, rel, &Budget::default(), Config { whole_volume: false, ..config })?;
        // FINDERTHUMBS (SR1499): a client of the process's ONE thumbnail service (the sidebar's browser holds another).
        let thumbs = crate::thumbs::service().client(root.clone());
        Ok(UsageView { face: Face::new(usage, w, h), thumbs: Some(thumbs), root: Some(root) })
    }

    /// The view of a whole UnaFS vault (the hidden parts included).
    pub fn of_vault<D: unafs::BlockDevice>(fs: &mut unafs::UnaFS<D>, config: Config, w: i32, h: i32) -> Result<UsageView, Refusal> {
        let usage = build(&mut usage_core::unafs_walk::UnaFsHeld::new(fs), "/", &Budget::default(), Config { whole_volume: true, ..config })?;
        Ok(UsageView { face: Face::new(usage, w, h), thumbs: None, root: None })
    }

    /// The face's frame pass (AMBERTHUMBS SR1485): the card's and the visible cells' pictures asked of the worker,
    /// never waited for. True when something on screen changed (repaint).
    pub fn frame(&mut self) -> bool {
        match self.thumbs.as_mut() {
            Some(t) => self.face.poll(t),
            None => false,
        }
    }

    /// USAGE-REVEAL (SR1595): answer a [`Routed::Reveal`]: the file browser opened on `path`, the item's row to select and
    /// the scroll that shows it (`mode`, `view`: how the browser stands). An item no longer there is refused in words
    /// and THIS view marks itself out of date. A vault's files are not in the host's browser yet (owed: VAULT-REVEAL).
    pub fn reveal(&mut self, finder: &Finder, path: &str, mode: Mode, view: View) -> Result<Revealed, NotRevealed> {
        if self.root.as_deref() != Some(finder.root()) {
            return Err(NotRevealed::Refused(String::from("The file browser cannot open this disk yet; the by-size view shows its files.")));
        }
        let r = finder.reveal(path.trim_start_matches('/'), mode, view);
        if let Err(NotRevealed::Gone(_)) = &r {
            self.face.mark_stale(path);
        }
        r
    }

    /// One event: the view's requests routed into the Finder's verbs. `confirmed` is the person's answer to the
    /// Finder's confirmation (false on every first ask).
    pub fn input(&mut self, finder: &Finder, ev: Input, confirmed: bool) -> Vec<Routed> {
        self.face.input(ev).into_iter().flat_map(|fx| route(finder, fx, confirmed)).collect()
    }
}

/// Route one effect into the Finder.
pub fn route(finder: &Finder, fx: Effect, confirmed: bool) -> Vec<Routed> {
    match fx {
        Effect::Trash(paths) => paths
            .into_iter()
            .map(|path| {
                let outcome = finder.run_verb(FsVerb::Delete, &path, None, confirmed);
                Routed::Delete { path, outcome }
            })
            .collect(),
        Effect::Reveal(path) => {
            let folder = folder_of(&path);
            vec![Routed::Reveal { path, folder }]
        }
        Effect::Versions(p) => vec![Routed::Versions(p)],
        Effect::Plan(p) => vec![Routed::Plan(p)],
    }
}
