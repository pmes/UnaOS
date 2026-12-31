// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The jobs on a volume (UNAOSVOLUME, rmbp-ledger B427): one file per record under `/jobs`, their fields typed attributes.
//! Moved from handlers/mica, which stays their only writer and calls this; the builder calls it for the card.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use alloc::{format, vec};

use jobs_core::{self as jc, Record};
use unafs::{AttributeValue, BlockDevice, FileKind, MemDevice, UnaFS};

use crate::{Context, Error, Result};

fn fe<E: core::fmt::Debug>(e: E) -> Error {
    err!("unafs: {e:?}")
}

/// The git text the volume is built from (and exported back to).
#[derive(Clone, Debug, Default)]
pub struct Sources {
    pub status: String,
    /// (track, repo-relative path, text)
    pub ledgers: Vec<(String, String, String)>,
    pub queues: Vec<(String, String, String)>,
}

impl Sources {
    /// Every record the repo's text holds: claims, then ledger rows, then queue items.
    pub fn records(&self) -> Result<Vec<Record>> {
        let mut out = jc::parse_status_tsv(&self.status).map_err(|e| err!(e))?;
        for (t, _, md) in &self.ledgers {
            out.extend(jc::parse_ledger(t, md));
        }
        for (t, _, md) in &self.queues {
            out.extend(jc::parse_queue(t, md));
        }
        Ok(out)
    }

    /// The volume's EXPORT of `records`: (repo-relative path, bytes) for STATUS.tsv and every ledger.
    pub fn export(&self, records: &[Record]) -> Vec<(String, String)> {
        let mut out = vec![(jc::STATUS_TSV.to_string(), jc::export_status_tsv(records))];
        for (t, rel, md) in &self.ledgers {
            out.push((rel.clone(), jc::export_ledger(t, md, records)));
        }
        out
    }

    /// Is the export of `records` the git text byte for byte?
    pub fn identical(&self, records: &[Record]) -> bool {
        self.export(records).iter().all(|(rel, body)| {
            if rel == jc::STATUS_TSV {
                *body == self.status
            } else {
                self.ledgers.iter().any(|(_, r, md)| r == rel && md == body)
            }
        })
    }
}

/// `mkdir -p` on the volume; returns the leaf's inode.
pub fn mkdirs<D: BlockDevice>(fs: &mut UnaFS<D>, path: &str) -> Result<u64> {
    let mut parent = fs.resolve_path("/").map_err(fe)?;
    let mut at = String::new();
    for c in path.split('/').filter(|c| !c.is_empty()) {
        at.push('/');
        at.push_str(c);
        parent = match fs.resolve_path(&at) {
            Ok(id) => id,
            Err(_) => fs.mkdir(parent, c.to_string()).map_err(fe).with_context(|| format!("mkdir {at}"))?,
        };
    }
    Ok(parent)
}

/// The folders' ATTRCOLUMNS view (`una:view`), so Quarry opens `/jobs/...` with the job columns shown.
fn view_for(dir: &str) -> String {
    // SMALLFIX4 item 13 (ATTRKEYS): the columns are the registered keys, joined — no `job:` literal.
    let cols: &[&str] = if dir.ends_with(jc::STATUS_DIR) {
        &[jc::K_STATUS, jc::K_FLIGHT, jc::K_SET_BY, jc::K_REFS]
    } else if dir.contains("/ledger/") {
        &[jc::K_STATUS, jc::K_OWNER, jc::K_ARC, jc::K_REFS]
    } else {
        &[jc::K_STATUS, jc::K_ARC, jc::K_REFS]
    };
    cols.join(",")
}

/// Write one record (create or replace): the body as the file's data, every `job:*` as an attribute, `job:seq`
/// an Int, `una:type` text. An attribute the record no longer carries is removed.
pub fn store<D: BlockDevice>(fs: &mut UnaFS<D>, r: &Record) -> Result<u64> {
    let dir = r.dir();
    let parent = mkdirs(fs, &dir)?;
    let path = r.path();
    let id = match fs.resolve_path(&path) {
        Ok(id) => {
            fs.truncate_data(id, 0).map_err(fe)?;
            id
        }
        Err(_) => {
            let name = path.rsplit('/').next().unwrap_or_default().to_string();
            let id = fs.create_file(parent, name).map_err(fe).with_context(|| format!("create {path}"))?;
            fs.set_attribute(id, jc::TYPE_KEY.into(), AttributeValue::String(jc::RECORD_TYPE.into())).map_err(fe)?;
            id
        }
    };
    fs.write_data(id, 0, r.body.as_bytes()).map_err(fe)?;
    let want = r.volume_attrs();
    for k in jc::STRING_KEYS {
        if !want.iter().any(|(a, _)| a == k) && fs.get_attribute(id, k).map_err(fe)?.is_some() {
            fs.remove_attribute(id, k).map_err(fe)?;
        }
    }
    for (k, v) in want {
        fs.set_attribute(id, k, AttributeValue::String(v)).map_err(fe)?;
    }
    fs.set_attribute(id, jc::K_SEQ.into(), AttributeValue::Int(r.seq)).map_err(fe)?;
    Ok(id)
}

/// BUILD: every record onto the volume, the folders' views, the saved queries. One commit at the end.
pub fn populate<D: BlockDevice>(fs: &mut UnaFS<D>, records: &[Record]) -> Result<()> {
    fs.set_autocommit(false);
    let mut dirs: Vec<String> = Vec::new();
    for r in records {
        store(fs, r)?;
        let d = r.dir();
        if !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    for d in &dirs {
        let id = fs.resolve_path(d).map_err(fe)?;
        fs.set_attribute(id, jc::VIEW_KEY.into(), AttributeValue::String(view_for(d).into())).map_err(fe)?;
    }
    let qdir = format!("{}/{}", jc::ROOT, jc::QUERIES_DIR);
    let qid = mkdirs(fs, &qdir)?;
    for (name, text) in jc::saved_queries() { // SMALLFIX4 item 13: built from the registered key
        let id = match fs.resolve_path(&format!("{qdir}/{name}")) {
            Ok(id) => {
                fs.truncate_data(id, 0).map_err(fe)?;
                id
            }
            Err(_) => fs.create_file(qid, name.to_string()).map_err(fe)?,
        };
        fs.write_data(id, 0, text.as_bytes()).map_err(fe)?;
        fs.set_attribute(id, jc::TYPE_KEY.into(), AttributeValue::String(jc::QUERY_TYPE.into())).map_err(fe)?;
    }
    fs.commit().map_err(fe)?;
    fs.set_autocommit(true);
    Ok(())
}

/// A record as the volume holds it; `None` for a file that is none.
pub fn read_record<D: BlockDevice>(fs: &mut UnaFS<D>, id: u64) -> Result<Option<Record>> {
    let ino = fs.read_inode(id).map_err(fe)?;
    let mut keys: Vec<String> = ino.attributes.keys().cloned().collect();
    keys.extend(ino.large_attributes.keys().cloned());
    let mut attrs: Vec<(String, String)> = Vec::new();
    let mut seq = 0i64;
    for k in keys.iter().filter(|k| k.starts_with(jc::job_ns())) {
        match fs.get_attribute(id, k).map_err(fe)? {
            Some(AttributeValue::String(s)) => attrs.push((k.clone(), s)),
            Some(AttributeValue::Int(i)) if k == jc::K_SEQ => seq = i,
            _ => {}
        }
    }
    let body = fs.read_data(id, 0, ino.size).map_err(fe)?;
    let body = String::from_utf8(body).map_err(|_| err!("inode {id}: body is not UTF-8"))?;
    Ok(jc::record_from_volume(&attrs, seq, body))
}

fn walk<D: BlockDevice>(fs: &mut UnaFS<D>, dir: &str, out: &mut Vec<Record>) -> Result<()> {
    let Ok(id) = fs.resolve_path(dir) else { return Ok(()) };
    for e in fs.ls(id).map_err(fe)? {
        match e.kind {
            FileKind::Directory => walk(fs, &format!("{dir}/{}", e.name), out)?,
            FileKind::File => {
                if let Some(r) = read_record(fs, e.inode_id)? {
                    out.push(r);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// LOAD: every record the volume holds (claims, ledger rows, queue items), in source order per kind.
pub fn load<D: BlockDevice>(fs: &mut UnaFS<D>) -> Result<Vec<Record>> {
    let mut out = Vec::new();
    for sub in [jc::STATUS_DIR, jc::LEDGER_DIR, jc::QUEUE_DIR] {
        walk(fs, &format!("{}/{}", jc::ROOT, sub), &mut out)?;
    }
    out.sort_by(|a, b| (a.kind as u8, a.track.as_str(), a.seq).cmp(&(b.kind as u8, b.track.as_str(), b.seq)));
    Ok(out)
}

/// A fresh in-memory volume (the witness and the tests).
pub fn mem_volume(size_mb: u64) -> Result<UnaFS<MemDevice>> {
    let mut dev = MemDevice::with_blocks(size_mb * 1024 * 1024 / unafs::BLOCK_SIZE);
    unafs::format(&mut dev, &unafs::FormatParams::sized_mb(size_mb)).map_err(fe)?;
    UnaFS::mount(dev).map_err(fe)
}

/// The volume size a build of `records` asks for (bodies + an inode block each + headroom), floor 32 MiB.
pub fn size_mb_for(records: &[Record]) -> u64 {
    let bytes: u64 = records.iter().map(|r| r.body.len() as u64 + r.get(jc::K_LINE).len() as u64 + 3 * 4096).sum();
    (bytes * 3 / (1024 * 1024) + 16).max(32)
}

/// The host witness: repo → volume → export, compared byte for byte; every quoted line verified.
pub struct Witness {
    pub census: jc::Census,
    pub identical: bool,
    pub verified: usize,
    pub quoted: usize,
    pub failed: Vec<String>,
}

impl Witness {
    pub fn line(&self) -> String {
        jc::witness(&self.census, self.identical, self.verified, self.quoted)
    }
}

/// The volume's records read back, and the witness of them without a look at the quoted lines: none is counted, none failed.
pub fn read_back<D: BlockDevice>(src: &Sources, fs: &mut UnaFS<D>) -> Result<(Vec<Record>, Witness)> {
    let back = load(fs)?;
    let w = Witness { census: jc::census(&back), identical: src.identical(&back), verified: 0, quoted: 0, failed: Vec::new() };
    Ok((back, w))
}

fn owed_path() -> String {
    format!("{}/{}", jc::ROOT, jc::OWED_FILE)
}

/// Write `/jobs/owed`: the names one per line, `job:flight` = the flight, typed text.
pub fn write_owed<D: BlockDevice>(fs: &mut UnaFS<D>, flight: &str, names: &[String]) -> Result<()> {
    let root = mkdirs(fs, jc::ROOT)?;
    let path = owed_path();
    let id = match fs.resolve_path(&path) {
        Ok(id) => {
            fs.truncate_data(id, 0).map_err(fe)?;
            id
        }
        Err(_) => {
            let id = fs.create_file(root, jc::OWED_FILE.to_string()).map_err(fe)?;
            fs.set_attribute(id, jc::TYPE_KEY.into(), AttributeValue::String(jc::RECORD_TYPE.into())).map_err(fe)?;
            id
        }
    };
    let mut body = names.join("\n");
    if !body.is_empty() {
        body.push('\n');
    }
    fs.write_data(id, 0, body.as_bytes()).map_err(fe)?;
    fs.set_attribute(id, jc::K_FLIGHT.into(), AttributeValue::String(flight.into())).map_err(fe)?;
    fs.commit().map_err(fe)?;
    Ok(())
}

/// Read `/jobs/owed` back: (`f<n>`, names), or `None` when the volume predates it.
pub fn read_owed<D: BlockDevice>(fs: &mut UnaFS<D>) -> Result<Option<(String, Vec<String>)>> {
    let Ok(id) = fs.resolve_path(&owed_path()) else { return Ok(None) };
    let ino = fs.read_inode(id).map_err(fe)?;
    let body = String::from_utf8(fs.read_data(id, 0, ino.size).map_err(fe)?).map_err(|_| err!("/jobs/owed is not UTF-8"))?;
    let flight = match fs.get_attribute(id, jc::K_FLIGHT).map_err(fe)? {
        Some(AttributeValue::String(s)) => s,
        _ => String::new(),
    };
    Ok(Some((flight, body.lines().filter(|l| !l.is_empty()).map(str::to_string).collect())))
}
