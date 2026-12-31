// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SELFFAT (LEDGER SR2163), `std` only: a host's folders as a [`Tree`], for `tools/una-card` and the builder's VM image.
//! Several folders are laid over one another; a later file replaces an earlier one of its name.

extern crate std;

use std::format;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::string::String;
use std::vec::Vec;

use crate::block::Block;
use crate::fat32_check;
use crate::fat32_format::FormatParams;
use crate::fat32_tree::{Laid, Planned, Tree, TreeError};

enum Source {
    File(PathBuf, u64),
    Bytes(Vec<u8>),
}

/// A tree and where its bytes are.
#[derive(Default)]
pub struct HostTree {
    tree: Tree,
    sources: Vec<Source>,
}

impl HostTree {
    pub fn new() -> Self {
        Self::default()
    }

    /// [`Tree::date`].
    pub fn date(&mut self, unix: u64) {
        self.tree.date(unix);
    }

    /// [`Tree::salt`].
    pub fn salt(&mut self, salt: [u8; 4]) {
        self.tree.salt(salt);
    }

    /// Everything in `dir`, except the names `skip` answers true for at its top. What macOS leaves beside files (`._name`,
    /// `.DS_Store`) stays out.
    pub fn add_folder(&mut self, dir: &Path, skip: &dyn Fn(&str) -> bool) -> Result<(), String> {
        self.add(dir, "", skip)
    }

    fn add(&mut self, dir: &Path, at: &str, skip: &dyn Fn(&str) -> bool) -> Result<(), String> {
        let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
        for e in fs::read_dir(dir).map_err(|e| io(dir, e))? {
            let p = e.map_err(|e| io(dir, e))?.path();
            let name = p.file_name().and_then(|n| n.to_str()).ok_or_else(|| format!("{}: the name is not UTF-8", p.display()))?;
            if name.starts_with("._") || name == ".DS_Store" || skip(name) {
                continue;
            }
            let path = if at.is_empty() { name.into() } else { format!("{at}/{name}") };
            let md = fs::metadata(&p).map_err(|e| io(&p, e))?;
            if md.is_dir() {
                self.tree.folder(&path).map_err(|e| format!("{e}"))?;
                self.add(&p, &path, &|_| false)?;
            } else {
                self.tree.file(&path, md.len(), self.sources.len()).map_err(|e| format!("{e}"))?;
                self.sources.push(Source::File(p, md.len()));
            }
        }
        Ok(())
    }

    /// A file made here.
    pub fn add_bytes(&mut self, path: &str, data: Vec<u8>) -> Result<(), String> {
        self.tree.file(path, data.len() as u64, self.sources.len()).map_err(|e| format!("{e}"))?;
        self.sources.push(Source::Bytes(data));
        Ok(())
    }

    /// [`Tree::plan`].
    pub fn plan(&self, sectors: u64, p: &FormatParams) -> Result<Planned, TreeError> {
        self.tree.plan(sectors, p)
    }

    /// Lay the plan on `vol`, then read the volume back and judge it ([`fat32_check::check`]).
    pub fn write(&self, plan: &Planned, vol: &mut dyn Block) -> Result<Laid, String> {
        let mut open: Option<(usize, File)> = None;
        let laid = plan
            .write(vol, &mut |id, at, buf| match &self.sources[id] {
                Source::Bytes(d) => {
                    buf.copy_from_slice(&d[at as usize..][..buf.len()]);
                    true
                }
                Source::File(p, len) => {
                    if open.as_ref().is_none_or(|(i, _)| *i != id) {
                        open = File::open(p).ok().map(|f| (id, f));
                    }
                    let Some((_, f)) = &mut open else { return false };
                    let end = at + buf.len() as u64 == *len;
                    f.seek(SeekFrom::Start(at)).is_ok() && f.read_exact(buf).is_ok() && (!end || matches!(f.read(&mut [0]), Ok(0)))
                }
            })
            .map_err(|e| format!("{e}"))?;
        fat32_check::check(vol).map_err(|e| format!("the volume read back is wrong: {e}"))?;
        Ok(laid)
    }
}
