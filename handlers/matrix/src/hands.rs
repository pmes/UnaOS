// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Matrix — shared-core's host face. MATRIX-RENAME (LEDGER SR1917): the host's disk under the file window's [`Hands`]: another name, a new
//! folder, and a lot to copy or move (MATRIX-CARRY, SR1918), which a thread does ([`crate::carry`]). Every one is a single call that finds a place taken and says so ([`rename_new`]); no link is followed on the way to a thing or at it;
//! nothing here removes anything of a person's.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use usage_core::carry::{Carrying, Give};
use usage_core::name::{self, Hands, Holds, NEW_FOLDER, nth, refused};

use crate::bin::{inside, rename_new, words};
use crate::carry::Job;

/// How many names a new folder tries.
const TRIES: usize = 10_000;

/// The hands of a window on `root`.
pub struct HostHands {
    root: PathBuf,
    job: Option<Job>,
}

impl HostHands {
    pub fn new(root: PathBuf) -> HostHands {
        HostHands { root: std::fs::canonicalize(&root).unwrap_or(root), job: None }
    }
}

/// What the disk that `folder` is on can have in a name, as far as its kind says.
pub(crate) fn holds(folder: &Path) -> Holds {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if let Ok(s) = rustix::fs::statfs(folder) {
        // vfat, exfat, and the two drivers for NTFS.
        if matches!(s.f_type as u64 & 0xffff_ffff, 0x4d44 | 0x2011_bab0 | 0x5346_544e | 0x7366_746e) {
            return Holds::Windows;
        }
    }
    let _ = folder;
    Holds::Any
}

/// Why something could not get its name, for a person.
pub(crate) fn no_name(e: std::io::Error) -> String {
    match e.kind() {
        ErrorKind::AlreadyExists => name::TAKEN.into(),
        ErrorKind::NotFound => "it is no longer there".into(),
        ErrorKind::InvalidFilename => "this name is too long for a disk".into(),
        ErrorKind::InvalidInput => "the disk it is on cannot have this name".into(),
        _ => words(e),
    }
}

impl Hands for HostHands {
    fn rename(&mut self, path: &str, name: &str) -> Result<String, String> {
        let abs = inside(&self.root, path)?;
        let folder = abs.parent().ok_or("it is the disk itself")?;
        if let Some(why) = refused(name, holds(folder)) {
            return Err(why);
        }
        rename_new(&abs, &folder.join(name)).map_err(no_name)?;
        Ok(beside(path, name))
    }

    fn new_folder(&mut self, folder: &str) -> Result<String, String> {
        for n in 1..=TRIES {
            let name = nth(NEW_FOLDER, true, n);
            let path = matrix_core::join(folder, &name);
            match std::fs::create_dir(inside(&self.root, &path)?) {
                Ok(()) => return Ok(path),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(words(e)),
            }
        }
        Err("there are too many new folders here already".into())
    }

    fn carry(&mut self, what: Vec<Give>) -> Result<(), String> {
        if self.job.is_some() {
            return Err("one lot is still on its way".into());
        }
        self.job = Some(Job::begin(self.root.clone(), what, None)?);
        Ok(())
    }
    fn carried(&mut self) -> Option<Carrying> {
        let far = self.job.as_ref()?.far();
        if matches!(far, Carrying::Ended(_)) {
            self.job = None;
        }
        Some(far)
    }
    fn stop(&mut self) {
        if let Some(j) = &self.job {
            j.stop();
        }
    }
}

/// `path`'s folder's `name`, as the window names things.
fn beside(path: &str, name: &str) -> String {
    match path.trim_end_matches('/').rsplit_once('/') {
        Some((folder, _)) => format!("{folder}/{name}"),
        None => name.into(),
    }
}
