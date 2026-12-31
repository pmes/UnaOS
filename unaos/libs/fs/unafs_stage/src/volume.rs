// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! What the card's volume gets besides files. Moved from tools/unafs, which calls it.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use alloc::format;

use unafs::{AttributeValue, BatchFile, BlockDevice, UnaFS};

use crate::{Context, Result};

/// `mkdir -p` inside the vault: every missing component of `path` is made; returns the final id.
pub fn mkdir_p<D: BlockDevice>(fs: &mut UnaFS<D>, path: &str) -> Result<u64> {
    let mut at = String::new();
    let mut parent = fs.resolve_path("/").context("No root")?;
    for c in path.split('/').filter(|c| !c.is_empty()) {
        at.push('/');
        at.push_str(c);
        parent = match fs.resolve_path(&at) {
            Ok(id) => id,
            Err(_) => fs.mkdir(parent, c.to_string()).with_context(|| format!("mkdir {at}"))?,
        };
    }
    Ok(parent)
}

/// CARDREGISTRY (rmbp-ledger B833): the registry onto the volume as the kernel's first build leaves it — `TYPES_DIR`
/// (with `/system`), every compiled-in type's object not already there created WITH its keys in ONE
/// `create_files_batch` (the crate fn the kernel's `fs/vfs.rs` batch create calls; BP-storage-7), then the stamp on
/// the directory. Values from `type_registry_core` (`fresh_objects`, `stamp`), the kernel's own. A present object is
/// left as it is. `(types, created, stamp)`.
pub fn stage_filetypes<D: BlockDevice>(fs: &mut UnaFS<D>) -> Result<(usize, usize, String)> {
    use type_registry_core as trc;
    let dir = mkdir_p(fs, trc::TYPES_DIR)?;
    let present: Vec<String> = fs.ls(dir).map_err(|e| err!("ls {}: {e:?}", trc::TYPES_DIR))?.into_iter().map(|e| e.name).collect();
    let objs = trc::fresh_objects();
    let n = objs.len();
    let batch: Vec<BatchFile> = objs
        .into_iter()
        .filter(|(leaf, _)| !present.iter().any(|p| p == leaf))
        .map(|(name, keys)| BatchFile {
            name,
            data: Vec::new(),
            attributes: keys.into_iter().map(|(k, v)| (k.to_string(), AttributeValue::String(v))).collect(),
        })
        .collect();
    let created = batch.len();
    if created > 0 {
        fs.create_files_batch(dir, batch).map_err(|e| err!("filetypes batch: {e}"))?;
    }
    let stamp = trc::stamp();
    fs.set_attribute(dir, trc::STAMP_KEY.to_string(), AttributeValue::String(stamp.clone()))
        .context("filetypes stamp")?;
    Ok((n, created, stamp))
}
