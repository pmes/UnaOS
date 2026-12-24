// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Lesser General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Lesser General Public License for more details.
//
// You should have received a copy of the GNU Lesser General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! The Finder capability — matrix as a file browser.
//!
//! Where [`crate::MatrixScanner::build_genesis_tree`] produces the RECURSIVE
//! code-topology DAG (pruning empty dirs, dropping symlinks, `.rs`-aware), the
//! Finder is a NAVIGABLE CURSOR: it lists ONE directory's immediate children
//! (empty dirs included — a Finder shows what is there) and executes the Finder
//! verbs (open, new folder, rename, copy, move, delete). It never re-scans the
//! whole tree to move one level; a per-directory `read_dir` is the right weight
//! for a cursor, and it deliberately does NOT prune, because pruning is a
//! code-map concern, not a file-manager one.
//!
//! ## Security posture
//!
//! Every path is anchored under the workspace root and resolved with
//! [`Finder::resolve`], which:
//!   * rejects `..` traversal and absolute escapes (Denied), and
//!   * never follows a symlink component (the genesis scan's symlink law holds
//!     for navigation and ops too).
//!
//! Every verb is principal-attributed on the bus (`Origin`), so an in-kernel
//! fulfilment would run with the invoker's grants (ROADMAP message-security
//! law). Writes that a read-only volume refuses surface as
//! [`FsOutcome::Denied`] — the loud FAT-verb-style refusal — never a silent
//! no-op. Deletes are reversible: a confirmed Delete is the ONE Trash's `Trash` verb (the vault's
//! `trash_core` bin, SMALLFIX4 / TRASHCORE B449) — never a hard delete, and never a second bin
//! (the workspace `.una-trash/` this file kept is retired).

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use bandy::state::{BrowseEntry, BrowseKind, BrowseListing, FsOutcome, FsVerb};
use bandy::{MatrixEvent, Origin, SMessage, TabulaCommand};
use usage_core::browse::{Mode, Reveal, Row, View, reveal};
use usage_core::card::{Opener, opener_of};

use crate::bin::rename_new;
use crate::volume::StdVolume;

// MATRIXCORE (SR99): the listing (exclusion, classification, order), the sandboxed resolver, the listing frame and
// the bare-name rule are `matrix_core`'s — the Finder is their std face (outcomes, io errors, the verbs' I/O).
// The names the Finder never lists are the core's build-noise set (`matrix_core::BUILD_NOISE`).

/// USAGE-REVEAL (LEDGER SR1595; R140: "it should integrate with the file browser"): the browser opened on one item.
#[derive(Debug, Clone, PartialEq)]
pub struct Revealed {
    /// The item's folder, as [`Finder::list`] lists it.
    pub listing: BrowseListing,
    /// The same entries as the browser's rows.
    pub rows: Vec<Row>,
    /// The item's row, and the scroll that shows it whole.
    pub at: Reveal,
}

/// A listing's entries as the browser's rows.
pub fn rows_of(listing: &BrowseListing) -> Vec<Row> {
    let kind = |e: &BrowseEntry| match e.kind {
        BrowseKind::Dir => matrix_core::Kind::Dir,
        BrowseKind::File => matrix_core::Kind::File,
        BrowseKind::Other if e.is_symlink => matrix_core::Kind::Symlink,
        BrowseKind::Other => matrix_core::Kind::Other,
    };
    listing.entries.iter().map(|e| Row { path: e.path.clone(), name: e.name.clone(), kind: kind(e), depth: 0 }).collect()
}

/// Why an item could not be shown in the browser: the words a person reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotRevealed {
    /// It is not where it was: moved or removed.
    Gone(String),
    /// It is there and the browser does not show it.
    Hidden(String),
    /// The path is not this browser's to open, or its folder did not read.
    Refused(String),
}

impl NotRevealed {
    pub fn words(&self) -> &str {
        match self {
            NotRevealed::Gone(w) | NotRevealed::Hidden(w) | NotRevealed::Refused(w) => w,
        }
    }
}

/// A file-browser cursor anchored at an absolute workspace root. All paths in
/// and out of the Finder are workspace-relative (`""` = the root itself).
pub struct Finder {
    root: PathBuf,
    /// TRASHTIME M3: the Trash on a UnaFS vault (attributes, by inode id), when one is attached.
    vault: Option<std::sync::Mutex<Box<dyn crate::trash::TrashStore>>>,
}

fn deny(reason: impl Into<String>) -> FsOutcome {
    FsOutcome::Denied { reason: reason.into() }
}

/// Map a filesystem error onto an outcome. A read-only volume / permission
/// denial becomes the LOUD `Denied` refusal (the FAT-verb posture on the host);
/// everything else is a genuine `Error`.
fn io_outcome(e: &std::io::Error, verb: &str) -> FsOutcome {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        return deny(format!("read-only or permission-denied volume: {verb} refused ({e})"));
    }
    // EROFS (30) can arrive with an unmapped ErrorKind on some platforms.
    #[cfg(unix)]
    if e.raw_os_error() == Some(30) {
        return deny(format!("read-only volume: {verb} refused (EROFS)"));
    }
    FsOutcome::Error { message: format!("{verb}: {e}") }
}

/// What an outcome says, for a person.
pub(crate) fn outcome_words(o: FsOutcome) -> String {
    match o {
        FsOutcome::Denied { reason } => reason,
        FsOutcome::Error { message } => message,
        o => format!("{o:?}"),
    }
}

/// Validate a bare filename (rename target / new folder name): no separators,
/// no traversal, non-empty.
fn bare_name(name: &str) -> Result<&str, FsOutcome> {
    matrix_core::bare_name(name).ok_or_else(|| deny(format!("invalid name: {name:?}")))
}

impl Finder {
    /// Anchor a Finder at an absolute workspace root.
    pub fn new(root: PathBuf) -> Self {
        Self { root, vault: None }
    }

    /// TRASHTIME M3: a Finder whose `Trash`/`Restore`/`Empty` verbs act on a UnaFS vault's Trash
    /// (the same `una:trash-*` attributes the kernel's Quarry stamps).
    pub fn with_trash(root: PathBuf, store: Box<dyn crate::trash::TrashStore>) -> Self {
        Self { root, vault: Some(std::sync::Mutex::new(store)) }
    }

    /// Run one Trash verb against the attached vault. `path`: the vault path to trash, or the
    /// trashed name to restore; ignored by `Empty`, which requires `confirmed`.
    fn trash_verb(&self, verb: FsVerb, path: &str, confirmed: bool) -> FsOutcome {
        let Some(v) = &self.vault else {
            return deny("no UnaFS vault attached: the Trash lives in attributes");
        };
        let mut v = match v.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let r = match verb {
            FsVerb::Trash => v.trash(path),
            FsVerb::Restore => v.restore(path),
            FsVerb::Empty if !confirmed => return FsOutcome::NeedsConfirm,
            FsVerb::Empty => v.empty().map(|n| format!("{n}")),
            _ => return deny("not a trash verb"),
        };
        match r {
            Ok(p) => FsOutcome::Ok { path: p },
            Err(reason) => deny(reason),
        }
    }

    /// The absolute root this Finder is anchored at.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolve a workspace-relative path to an absolute one, enforcing the
    /// sandbox: no `..`/absolute escape, no symlink component ever followed.
    /// Intermediate components must already exist (a symlink can only be
    /// detected on a real path), so this is for EXISTING targets and existing
    /// parent directories — a create validates its parent with `resolve` and
    /// appends a `bare_name`.
    pub fn resolve(&self, rel: &str) -> Result<PathBuf, FsOutcome> {
        // WCK-REVIEW NIT: an absolute path is a caller error, not a root-relative
        // request. Refuse it explicitly rather than silently re-anchoring under root
        // (`open("/etc/passwd")` must read as a refusal, not as an in-root miss).
        // MATRIXCORE: the rules are `matrix_core::resolve`'s (absolute refused, `..` refused, ``/`.` folded,
        // an existing symlink component refused — stat'ed without following, the genesis law extended to
        // navigation and ops); the reasons are its verbatim.
        let mut vol = StdVolume::new(self.root.clone());
        let norm = matrix_core::resolve(&mut vol, rel).map_err(deny)?;
        Ok(vol.abs(&norm))
    }

    /// Workspace-relative form of an absolute path under the root.
    fn rel_of(&self, abs: &Path) -> String {
        abs.strip_prefix(&self.root)
            .unwrap_or(abs)
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/")
    }

    // --- NAVIGATION ---------------------------------------------------------

    /// List one directory's immediate children as a browse-view [`BrowseListing`].
    /// Dirs first, then files, each alphabetical. Build-noise and the trash bin
    /// are excluded; symlinks are shown (flagged) but classified without being
    /// followed.
    pub fn list(&self, rel: &str) -> Result<BrowseListing, FsOutcome> {
        let dir = self.resolve(rel)?;
        let meta = std::fs::symlink_metadata(&dir).map_err(|e| io_outcome(&e, "list"))?;
        if !meta.file_type().is_dir() {
            return Err(deny("not a directory"));
        }

        // MATRIXCORE: the core lists (build noise excluded, links classified by their OWN type and never
        // followed, dirs first then the rest, each by name) and frames (parent, breadcrumbs: root first, then
        // each descended segment with its rel path).
        let rel_norm = self.rel_of(&dir);
        let mut vol = StdVolume::new(self.root.clone());
        let items = matrix_core::list_dir(&mut vol, &rel_norm, &matrix_core::Ignore::build_noise())
            .map_err(|e| io_outcome(&e, "list"))?;
        let entries = items
            .into_iter()
            .map(|it| {
                let (kind, is_symlink) = match it.kind {
                    matrix_core::Kind::Dir => (BrowseKind::Dir, false),
                    matrix_core::Kind::File => (BrowseKind::File, false),
                    matrix_core::Kind::Symlink => (BrowseKind::Other, true),
                    matrix_core::Kind::Other => (BrowseKind::Other, false),
                };
                BrowseEntry { path: it.path, name: it.name, kind, size: it.size, is_symlink }
            })
            .collect();
        let (parent, breadcrumbs) = matrix_core::breadcrumbs(&rel_norm);

        Ok(BrowseListing { path: rel_norm, parent, breadcrumbs, entries })
    }

    /// USAGE-REVEAL (SR1595): open the browser on `path` (relative to the root) in `view`: its folder listed by the ONE
    /// [`Finder::list`], and usage_core's reveal rule for the row and the scroll. An item no longer there is refused in
    /// words, never answered with a neighbour. Nothing is opened or followed: a link is shown as the row it is.
    pub fn reveal(&self, path: &str, mode: Mode, view: View) -> Result<Revealed, NotRevealed> {
        let path = path.trim_end_matches('/');
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let gone = || NotRevealed::Gone(usage_core::words::gone(name));
        let dir = self.resolve(folder).map_err(|o| NotRevealed::Refused(outcome_words(o)))?;
        let there = |p: &Path| std::fs::symlink_metadata(p).is_ok();
        if name.is_empty() || !there(&dir.join(name)) {
            return Err(gone());
        }
        let listing = self.list(folder).map_err(|o| NotRevealed::Refused(outcome_words(o)))?;
        let rows = rows_of(&listing);
        match reveal(&rows, path, mode, view) {
            Some(at) => Ok(Revealed { listing, rows, at }),
            // Listed a moment after it was seen: gone in between, or one of the names the browser leaves out.
            None if there(&dir.join(name)) => Err(NotRevealed::Hidden(format!("The file browser does not show \u{201c}{name}\u{201d}: it leaves out folders of build output."))),
            None => Err(gone()),
        }
    }

    // --- FILE OPERATIONS ----------------------------------------------------

    /// Resolve, validate as a file, and answer `Ok` — the vessel routes the
    /// path to the editor. Opening a directory is refused (navigate instead).
    pub fn open(&self, rel: &str) -> FsOutcome {
        let abs = match self.resolve(rel) {
            Ok(p) => p,
            Err(o) => return o,
        };
        match std::fs::symlink_metadata(&abs) {
            Ok(m) if m.file_type().is_file() => FsOutcome::Ok { path: self.rel_of(&abs) },
            Ok(_) => deny("open targets a file; use BrowseTo to open a directory"),
            Err(e) => io_outcome(&e, "open"),
        }
    }

    /// Create a new directory `name` inside `parent_rel`.
    pub fn new_folder(&self, parent_rel: &str, name: &str) -> FsOutcome {
        let parent = match self.resolve(parent_rel) {
            Ok(p) => p,
            Err(o) => return o,
        };
        if !parent.is_dir() {
            return deny("parent is not a directory");
        }
        let name = match bare_name(name) {
            Ok(n) => n,
            Err(o) => return o,
        };
        let target = parent.join(name);
        crate::bin::just_before(&target);
        match std::fs::create_dir(&target) {
            Ok(()) => FsOutcome::Ok { path: self.rel_of(&target) },
            Err(e) if e.kind() == ErrorKind::AlreadyExists => deny(format!("already exists: {name}")),
            Err(e) => io_outcome(&e, "new_folder"),
        }
    }

    /// Rename `path_rel` to the bare name `new_name` within the same parent.
    pub fn rename(&self, path_rel: &str, new_name: &str) -> FsOutcome {
        let src = match self.resolve(path_rel) {
            Ok(p) => p,
            Err(o) => return o,
        };
        if src == self.root {
            return deny("cannot rename the workspace root");
        }
        if !src.exists() {
            return deny(format!("no such path: {path_rel}"));
        }
        let name = match bare_name(new_name) {
            Ok(n) => n,
            Err(o) => return o,
        };
        let Some(parent) = src.parent() else {
            return deny("cannot rename the workspace root");
        };
        let dst = parent.join(name);
        // FINDER-NOT-OVER (LEDGER SR1919): the look and the rename are one step, so nothing that came in between is lost, nor a link to nowhere.
        match rename_new(&src, &dst) {
            Ok(()) => FsOutcome::Ok { path: self.rel_of(&dst) },
            Err(e) if e.kind() == ErrorKind::AlreadyExists => deny(format!("target already exists: {name}")),
            Err(e) => io_outcome(&e, "rename"),
        }
    }

    /// Copy `src_rel` into the directory `dst_dir_rel`.
    pub fn copy(&self, src_rel: &str, dst_dir_rel: &str) -> FsOutcome {
        let src = match self.resolve(src_rel) {
            Ok(p) => p,
            Err(o) => return o,
        };
        let dst_dir = match self.resolve(dst_dir_rel) {
            Ok(p) => p,
            Err(o) => return o,
        };
        if src == self.root {
            return deny("cannot copy the workspace root");
        }
        if !src.exists() {
            return deny(format!("no such path: {src_rel}"));
        }
        if !dst_dir.is_dir() {
            return deny("destination is not a directory");
        }
        // Refuse copying a directory into itself or a descendant.
        if dst_dir == src || dst_dir.starts_with(&src) {
            return deny("cannot copy a directory into itself");
        }
        let Some(name) = src.file_name() else {
            return deny("source has no file name");
        };
        let dst = dst_dir.join(name);
        let res = if src.is_dir() { copy_dir_new(&src, &dst) } else { copy_new(&src, &dst) };
        match res {
            Ok(()) => FsOutcome::Ok { path: self.rel_of(&dst) },
            Err(e) if e.kind() == ErrorKind::AlreadyExists => deny(format!("target already exists: {}", name.to_string_lossy())),
            Err(e) => io_outcome(&e, "copy"),
        }
    }

    /// Move `src_rel` into the directory `dst_dir_rel`.
    pub fn mv(&self, src_rel: &str, dst_dir_rel: &str) -> FsOutcome {
        let src = match self.resolve(src_rel) {
            Ok(p) => p,
            Err(o) => return o,
        };
        let dst_dir = match self.resolve(dst_dir_rel) {
            Ok(p) => p,
            Err(o) => return o,
        };
        if src == self.root {
            return deny("cannot move the workspace root");
        }
        if !src.exists() {
            return deny(format!("no such path: {src_rel}"));
        }
        if !dst_dir.is_dir() {
            return deny("destination is not a directory");
        }
        if dst_dir == src || dst_dir.starts_with(&src) {
            return deny("cannot move a directory into itself");
        }
        let Some(name) = src.file_name() else {
            return deny("source has no file name");
        };
        let dst = dst_dir.join(name);
        match rename_new(&src, &dst) {
            Ok(()) => FsOutcome::Ok { path: self.rel_of(&dst) },
            Err(e) if e.kind() == ErrorKind::AlreadyExists => deny(format!("target already exists: {}", name.to_string_lossy())),
            Err(e) => io_outcome(&e, "move"),
        }
    }

    /// Delete `path_rel`. Requires `confirmed` (else `NeedsConfirm`). A confirmed delete is
    /// REVERSIBLE and goes to the ONE Trash (the attached vault's, `trash_core`): with no vault
    /// attached it is refused loudly rather than hard-deleted or parked in a second bin.
    pub fn delete(&self, path_rel: &str, confirmed: bool) -> FsOutcome {
        if !confirmed {
            return FsOutcome::NeedsConfirm;
        }
        self.trash_verb(FsVerb::Trash, path_rel, true)
    }

    /// Run one verb by tag. `arg` is the second operand (new name / dest dir).
    pub fn run_verb(&self, verb: FsVerb, path: &str, arg: Option<&str>, confirmed: bool) -> FsOutcome {
        match verb {
            FsVerb::Open => self.open(path),
            FsVerb::NewFolder => match arg {
                Some(name) => self.new_folder(path, name),
                None => deny("new_folder requires a name"),
            },
            FsVerb::Rename => match arg {
                Some(name) => self.rename(path, name),
                None => deny("rename requires a new name"),
            },
            FsVerb::Copy => match arg {
                Some(dst) => self.copy(path, dst),
                None => deny("copy requires a destination directory"),
            },
            FsVerb::Move => match arg {
                Some(dst) => self.mv(path, dst),
                None => deny("move requires a destination directory"),
            },
            FsVerb::Delete => self.delete(path, confirmed),
            FsVerb::Trash | FsVerb::Restore | FsVerb::Empty => self.trash_verb(verb, path, confirmed),
        }
    }

    /// The directory whose listing should refresh after a successful `verb`.
    fn refresh_dir(&self, verb: FsVerb, path: &str, arg: Option<&str>) -> String {
        match verb {
            // NewFolder's `path` IS the parent directory.
            FsVerb::NewFolder => path.to_string(),
            // Copy/Move land in the destination directory (`arg`).
            FsVerb::Copy | FsVerb::Move => arg.unwrap_or("").to_string(),
            // Rename/Delete change the target's own parent.
            FsVerb::Rename | FsVerb::Delete => parent_rel(path),
            FsVerb::Open => path.to_string(),
            // The Trash verbs act on the vault, not the workspace: nothing to refresh here.
            FsVerb::Trash | FsVerb::Restore | FsVerb::Empty => String::new(),
        }
    }

    /// Translate a Finder request event into the events to publish. Returns
    /// empty for events this handler does not own. This is the pure seam the
    /// async `ignite` loop fires onto the bus, and the unit tests drive
    /// directly.
    pub fn dispatch(&self, event: &MatrixEvent) -> Vec<MatrixEvent> {
        match event {
            MatrixEvent::BrowseTo { principal, path } => match self.list(path) {
                Ok(listing) => vec![MatrixEvent::DirListed(listing)],
                Err(outcome) => vec![MatrixEvent::FsOpResult {
                    principal: principal.clone(),
                    verb: FsVerb::Open,
                    path: path.clone(),
                    outcome,
                }],
            },
            MatrixEvent::FileOp { principal, verb, path, arg, confirmed } => {
                let outcome = self.run_verb(*verb, path, arg.as_deref(), *confirmed);
                let mut out = vec![MatrixEvent::FsOpResult {
                    principal: principal.clone(),
                    verb: *verb,
                    path: path.clone(),
                    outcome: outcome.clone(),
                }];
                // A successful mutation refreshes the affected directory so the
                // browse view stays live without the UI re-requesting it.
                if verb.is_write() && !matches!(verb, FsVerb::Trash | FsVerb::Restore | FsVerb::Empty) {
                    if let FsOutcome::Ok { .. } = outcome {
                        let dir = self.refresh_dir(*verb, path, arg.as_deref());
                        if let Ok(listing) = self.list(&dir) {
                            out.push(MatrixEvent::DirListed(listing));
                        }
                    }
                }
                out
            }
            _ => Vec::new(),
        }
    }
}

/// Receipts Matrix stamps on what it asks Facet to open: `'M'` in the top byte, a counter
/// below, so an answer on the shared Synapse is recognisably Matrix's.
pub const FACET_RECEIPT_TAG: u64 = (b'M' as u64) << 56;

/// WHO OPENS IT (SR29; MATRIX-IGNITE-OPEN, LEDGER SR1838): a successful `FsVerb::Open` is DELEGATED to the one program
/// [`usage_core::card::opener_of`] names for the file (a picture Facet, a film or a sound Stria, a text Tabula), for the
/// same principal: Matrix answers the Finder with its `FsOpResult` as always, and opens nothing itself (the by-size
/// view's small pictures are thumb_core's, made in Matrix's own worker: AMBERTHUMBS SR1485, `crate::thumbs`). `None` for
/// a file nobody opens and for every other event.
pub fn delegation(root: &Path, event: &MatrixEvent, receipt_id: u64) -> Option<SMessage> {
    match event {
        MatrixEvent::FsOpResult { principal, verb: FsVerb::Open, outcome: FsOutcome::Ok { path }, .. } => {
            Some(open_with(opener_of(usage_core::words::name_of(path))?, root, path, principal, receipt_id))
        }
        _ => None,
    }
}

fn facet_open(root: &Path, path: &str, principal: &Origin, receipt_id: u64) -> bandy::FacetCommand {
    bandy::FacetCommand::ImageOpen { receipt_id, principal: principal.clone(), path: root.join(path).to_string_lossy().into_owned() }
}

/// MATRIX-VIEW-OPEN (LEDGER SR1833): the ONE message that asks `who` to open the file `path` under `root`, as each reads it:
/// Facet the absolute path and answers by the receipt (handlers/facet/src/lib.rs `dispatch`), Tabula the absolute path and
/// answers by it (handlers/tabula/src/bus.rs `serve_cmd`), Stria a `file://` url and answers by that
/// (handlers/stria/src/media_bus.rs `local_path`, which takes what follows as it is).
pub fn open_with(who: Opener, root: &Path, path: &str, principal: &Origin, receipt_id: u64) -> SMessage {
    let abs = || root.join(path).to_string_lossy().into_owned();
    match who {
        Opener::Facet => SMessage::Facet(facet_open(root, path, principal, receipt_id)),
        Opener::Tabula => SMessage::Tabula(TabulaCommand::EditorOpen { principal: principal.clone(), path: abs() }),
        Opener::Stria => SMessage::PlayMedia {
            url: format!("file://{}", abs()),
            title: usage_core::words::name_of(path).to_string(),
            mime: usage_core::card::mime_of(path).unwrap_or_default().to_string(),
        },
    }
}

/// Where the link `path` (relative to `root`) leads: the relative path of a thing under `root`, reached by no link, or why it
/// may not be opened.
pub fn link_target(root: &Path, path: &str) -> Result<String, &'static str> {
    let to = std::fs::canonicalize(root.join(path)).map_err(|_| usage_core::words::LINK_NOWHERE)?;
    let root = std::fs::canonicalize(root).map_err(|_| usage_core::words::LINK_NOWHERE)?;
    let rel = to.strip_prefix(&root).map_err(|_| usage_core::words::LINK_OUTSIDE)?;
    Ok(rel.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/"))
}

/// Is `event` a Finder request this handler should service?
pub fn is_finder_request(event: &MatrixEvent) -> bool {
    matches!(event, MatrixEvent::BrowseTo { .. } | MatrixEvent::FileOp { .. })
}

/// Convenience: the principal an event carries (for logging/attribution).
pub fn event_principal(event: &MatrixEvent) -> Option<&Origin> {
    match event {
        MatrixEvent::BrowseTo { principal, .. }
        | MatrixEvent::FileOp { principal, .. }
        | MatrixEvent::FsOpResult { principal, .. } => Some(principal),
        _ => None,
    }
}

/// Workspace-relative parent of a `/`-joined relative path (`""` for a
/// top-level entry or the root itself).
fn parent_rel(rel: &str) -> String {
    matrix_core::parent_rel(rel)
}

/// Recursively copy `src` dir to `dst` (created fresh). Symlinks encountered
/// inside are skipped (never followed), consistent with the Finder's law.
fn copy_dir_new(src: &Path, dst: &Path) -> std::io::Result<()> {
    crate::bin::just_before(dst);
    std::fs::create_dir(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        if ft.is_symlink() {
            continue;
        }
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if ft.is_dir() {
            copy_dir_new(&from, &to)?;
        } else if ft.is_file() {
            copy_new(&from, &to)?;
        }
    }
    Ok(())
}

/// A file copied into a new one: never into something that is there, nor through a link that is.
fn copy_new(src: &Path, dst: &Path) -> std::io::Result<()> {
    let mut from = std::fs::File::open(src)?;
    let mode = from.metadata()?.permissions();
    crate::bin::just_before(dst);
    let mut to = std::fs::OpenOptions::new().write(true).create_new(true).open(dst)?;
    std::io::copy(&mut from, &mut to)?;
    to.set_permissions(mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bin::JUST_BEFORE;

    /// FINDER-NOT-OVER (LEDGER SR1919): what comes to the place in the last moment, or is a link to nowhere, is there afterwards as it was, and the
    /// verb says no.
    #[test]
    fn findernotover_nothing_is_lost_to_a_verb() {
        type Verb = fn(&Finder) -> FsOutcome;
        let verbs: [(&str, Verb); 5] = [
            ("to.txt", |f| f.rename("from.txt", "to.txt")),
            ("dir/from.txt", |f| f.mv("from.txt", "dir")),
            ("dir/from.txt", |f| f.copy("from.txt", "dir")),
            ("dir/deep", |f| f.copy("deep", "dir")),
            ("new", |f| f.new_folder("", "new")),
        ];
        for (place, verb) in verbs {
            for link in [false, true] {
                let d = tempfile::tempdir().unwrap();
                let top = std::fs::canonicalize(d.path()).unwrap();
                for p in ["dir", "deep"] {
                    std::fs::create_dir(top.join(p)).unwrap();
                }
                std::fs::write(top.join("from.txt"), "mine").unwrap();
                std::fs::write(top.join("deep/x"), "mine").unwrap();
                let (at, outside) = (top.join(place), top.join("nowhere"));
                if link {
                    std::os::unix::fs::symlink(&outside, &at).unwrap();
                } else {
                    let at = at.clone();
                    JUST_BEFORE.set(Some(Box::new(move |p| if p == at { std::fs::write(p, "theirs").unwrap() })));
                }
                let said = verb(&Finder::new(top.clone()));
                JUST_BEFORE.set(None);
                assert!(matches!(&said, FsOutcome::Denied { reason } if reason.contains("already exists")), "{place}, a link {link}: {said:?}");
                if link {
                    assert_eq!(std::fs::read_link(&at).unwrap(), outside, "{place}");
                    assert!(!outside.exists(), "{place}: written through the link");
                } else {
                    assert_eq!(std::fs::read_to_string(&at).unwrap(), "theirs", "{place}");
                }
                assert_eq!(std::fs::read_to_string(top.join("from.txt")).unwrap(), "mine", "{place}");
                assert_eq!(std::fs::read_to_string(top.join("deep/x")).unwrap(), "mine", "{place}");
            }
        }
    }
}
