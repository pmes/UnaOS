// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The half that reads a host's folders: a tree onto a volume (from tools/unafs), and the jobs' sources and the flights'
//! evidence in a checkout (from handlers/mica).

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::string::{String, ToString};
use std::vec::Vec;
use std::format;

use jobs_core::{self as jc, Kind, Record};
use unafs::storage::Error as DeviceError;
use unafs::{BLOCK_SIZE, BlockDevice, UnaFS};

use crate::jobs::{Sources, Witness, mem_volume, populate, read_back, size_mb_for};
use crate::volume::mkdir_p;
use crate::{Context, Result};

impl Sources {
    pub fn read(repo: &Path) -> Result<Sources> {
        let rd = |rel: &str| std::fs::read_to_string(repo.join(rel)).with_context(|| format!("read {rel}"));
        let mut s = Sources { status: rd(jc::STATUS_TSV)?, ..Sources::default() };
        for (t, rel) in jc::LEDGERS {
            s.ledgers.push((t.to_string(), rel.to_string(), rd(rel)?));
        }
        for (t, rel) in jc::QUEUES {
            s.queues.push((t.to_string(), rel.to_string(), rd(rel)?));
        }
        Ok(s)
    }
}

/// A flight's captures (status-check.py `flight_files`): `docs/dev/evidence/**/f<N>-boot*.log` and
/// `FLIGHT<a>[-<b>].md` covering N.
pub fn flight_files(repo: &Path, n: u64) -> Vec<PathBuf> {
    flight_files_of(repo, 'f', n)
}

/// STATUSORIN (B476, status-check.py `flight_files`): `kind` is `'f'` (rMBP: `f<N>-boot*.log`, `FLIGHT<a>[-<b>].md`)
/// or `'r'` (Orin render N: `orin*/**/render<N>-*.log`, `boot-render<N>-*.log`, `FLIGHT-RESULT-render<N>.md`).
pub fn flight_files_of(repo: &Path, kind: char, n: u64) -> Vec<PathBuf> {
    fn rec(dir: &Path, n: u64, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                rec(&p, n, out);
                continue;
            }
            let b = e.file_name().to_string_lossy().to_string();
            if let Some(rest) = b.strip_prefix('f') {
                let d: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                let tail = &rest[d.len()..];
                if !d.is_empty() && tail.starts_with("-boot") && tail.ends_with(".log") && !tail[5..].contains('/') && d.parse() == Ok(n) {
                    out.push(p);
                    continue;
                }
            }
            if let Some(rest) = b.strip_prefix("FLIGHT").and_then(|r| r.strip_suffix(".md")) {
                let (a, z) = rest.split_once('-').unwrap_or((rest, rest));
                if let (Ok(a), Ok(z)) = (a.parse::<u64>(), z.parse::<u64>()) {
                    if a <= n && n <= z && a.to_string() == rest.split('-').next().unwrap_or("") {
                        out.push(p);
                    }
                }
            }
        }
    }
    fn rec_orin(dir: &Path, n: u64, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                rec_orin(&p, n, out);
                continue;
            }
            let b = e.file_name().to_string_lossy().to_string();
            let want = format!("render{}-", n);
            let is_log = b.ends_with(".log") && (b.starts_with(&want) || b.strip_prefix("boot-").is_some_and(|r| r.starts_with(&want)));
            if is_log || b == format!("FLIGHT-RESULT-render{}.md", n) {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    if kind == 'r' {
        let Ok(rd) = std::fs::read_dir(repo.join("docs/dev/evidence")) else { return out };
        for e in rd.flatten() {
            if e.path().is_dir() && e.file_name().to_string_lossy().starts_with("orin") {
                rec_orin(&e.path(), n, &mut out);
            }
        }
    } else {
        rec(&repo.join("docs/dev/evidence"), n, &mut out);
    }
    out.sort();
    out
}

/// VERIFY one claim's quoted line against its flight's captures. `None` = the claim quotes no line.
pub fn verify(repo: &Path, r: &Record) -> Option<bool> {
    let (line, fl) = (r.get(jc::K_LINE), r.get(jc::K_FLIGHT));
    if line.is_empty() {
        return None;
    }
    if !jc::flight_ok(fl) {
        return Some(false);
    }
    let n: u64 = fl[1..].parse().ok()?;
    let blobs: Vec<Vec<u8>> = flight_files_of(repo, fl.chars().next().unwrap_or('f'), n).iter().filter_map(|p| std::fs::read(p).ok()).collect();
    let refs: Vec<&[u8]> = blobs.iter().map(Vec::as_slice).collect();
    Some(jc::verify_line(line, &refs))
}

/// VERIFY every claim: (verified, quoted, the ids that failed).
pub fn verify_all(repo: &Path, records: &[Record]) -> (usize, usize, Vec<String>) {
    let (mut ok, mut n, mut bad) = (0, 0, Vec::new());
    for r in records.iter().filter(|r| r.kind == Kind::Claim) {
        match verify(repo, r) {
            Some(true) => {
                ok += 1;
                n += 1
            }
            Some(false) => {
                n += 1;
                bad.push(r.id.clone())
            }
            None => {}
        }
    }
    (ok, n, bad)
}

/// Round-trip the repo through a volume (`fs`, already holding the records or about to): load back, export, compare.
pub fn witness_on<D: BlockDevice>(repo: &Path, src: &Sources, fs: &mut UnaFS<D>) -> Result<Witness> {
    let (back, w) = read_back(src, fs)?;
    let (verified, quoted, failed) = verify_all(repo, &back);
    Ok(Witness { verified, quoted, failed, ..w })
}

/// `mica jobs witness`: the whole round trip in memory.
pub fn witness(repo: &Path) -> Result<Witness> {
    let src = Sources::read(repo)?;
    let recs = src.records()?;
    let mut fs = mem_volume(size_mb_for(&recs))?;
    populate(&mut fs, &recs)?;
    witness_on(repo, &src, &mut fs)
}

/// The FLIGHT<n>.md that covers `want` (exact `FLIGHT<n>.md` first, else a `FLIGHT<a>-<b>.md` range), or with
/// `None` the newest flight the evidence folder holds: (n, path).
pub fn flight_md(repo: &Path, want: Option<u64>) -> Option<(u64, PathBuf)> {
    fn rec(dir: &Path, out: &mut Vec<(u64, u64, PathBuf)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                rec(&p, out);
                continue;
            }
            let b = e.file_name().to_string_lossy().to_string();
            if let Some(rest) = b.strip_prefix("FLIGHT").and_then(|r| r.strip_suffix(".md")) {
                let (a, z) = rest.split_once('-').unwrap_or((rest, rest));
                if let (Ok(a), Ok(z)) = (a.parse::<u64>(), z.parse::<u64>()) {
                    out.push((a, z, p));
                }
            }
        }
    }
    let mut all = Vec::new();
    rec(&repo.join("docs/dev/evidence"), &mut all);
    all.sort();
    match want {
        Some(n) => all
            .iter()
            .find(|(a, z, _)| *a == n && *z == n)
            .or_else(|| all.iter().find(|(a, z, _)| *a <= n && n <= *z))
            .map(|(_, _, p)| (n, p.clone())),
        None => all.into_iter().max_by_key(|(_, z, _)| *z).map(|(_, z, p)| (z, p)),
    }
}

/// The flight's §3 names off the repo: (`f<n>`, names).
pub fn owed_from_repo(repo: &Path, want: Option<u64>) -> Result<(String, Vec<String>)> {
    let Some((n, p)) = flight_md(repo, want) else {
        return match want {
            Some(n) => return Err(err!("no FLIGHT{n}.md under docs/dev/evidence")),
            None => Ok((String::new(), Vec::new())),
        };
    };
    let md = std::fs::read_to_string(&p).with_context(|| format!("read {}", p.display()))?;
    Ok((format!("f{n}"), jc::owed_names(&md)))
}

/// ROOTDISK2 (B401): the recursive `put` — the CONTENTS of host directory `src` into vault directory
/// `dest` (made if missing). A file of the same name is replaced (unlink + create, so the old blocks are
/// released); a directory is merged. One commit per directory, so a large tree (LIB/rustc, ~420 MB) never
/// stages more than one directory's files. Returns (directories made or merged, files, bytes).
pub fn put_tree<D: BlockDevice>(fs: &mut UnaFS<D>, src: &Path, dest: &str) -> Result<(usize, usize, u64)> {
    fs.set_autocommit(false);
    let mut queue = std::collections::VecDeque::new();
    queue.push_back((src.to_path_buf(), dest.trim_end_matches('/').to_string()));
    let (mut dirs, mut files, mut bytes) = (0usize, 0usize, 0u64);
    while let Some((host, vault)) = queue.pop_front() {
        let dir_id = mkdir_p(fs, if vault.is_empty() { "/" } else { &vault })?;
        dirs += 1;
        let mut rows: Vec<_> = std::fs::read_dir(&host)
            .with_context(|| format!("read_dir {}", host.display()))?
            .collect::<std::io::Result<Vec<_>>>()?;
        rows.sort_by_key(|e| e.file_name());
        let existing = fs.ls(dir_id).map_err(|e| err!("ls {vault}: {e:?}"))?;
        for e in rows {
            let ft = e.file_type()?;
            let name = e.file_name().to_string_lossy().to_string();
            if ft.is_symlink() {
                continue; // never followed (the scan_tree rule)
            }
            if ft.is_dir() {
                queue.push_back((e.path(), format!("{}/{}", vault, name)));
            } else if ft.is_file() {
                if let Some(old) = existing.iter().find(|x| x.name == name) {
                    if old.kind == unafs::FileKind::Directory {
                        return Err(err!("{vault}/{name} is a directory in the vault and a file on the host"));
                    }
                    fs.unlink(dir_id, &name).map_err(|e| err!("replace {vault}/{name}: {e:?}"))?;
                }
                let data = std::fs::read(e.path()).with_context(|| format!("read {}", e.path().display()))?;
                let fid = fs.create_file(dir_id, name.clone()).with_context(|| format!("create {vault}/{name}"))?;
                if !data.is_empty() {
                    fs.write_data(fid, 0, &data).with_context(|| format!("write {vault}/{name}"))?;
                }
                files += 1;
                bytes += data.len() as u64;
            }
        }
        fs.commit().with_context(|| format!("commit {vault}"))?;
    }
    fs.set_autocommit(true);
    Ok((dirs, files, bytes))
}

/// A volume in a file. unafs has one of its own behind its `std` feature, which the machine cannot build (Cargo.toml).
pub struct FileVolume {
    file: File,
    blocks: u64,
}

impl FileVolume {
    /// A new file of `bytes`, all holes.
    pub fn create(path: &Path, bytes: u64) -> io::Result<FileVolume> {
        let file = File::options().read(true).write(true).create(true).truncate(true).open(path)?;
        file.set_len(bytes)?;
        Ok(FileVolume { file, blocks: bytes / BLOCK_SIZE })
    }
    /// One that is there.
    pub fn open(path: &Path) -> io::Result<FileVolume> {
        let file = File::options().read(true).write(true).open(path)?;
        let blocks = file.metadata()?.len() / BLOCK_SIZE;
        Ok(FileVolume { file, blocks })
    }
    /// The file at block `id`, for a buffer of one block. Nothing is read or written past the end: the file never grows.
    fn at(&mut self, id: u64, len: usize) -> core::result::Result<&mut File, DeviceError> {
        if len as u64 != BLOCK_SIZE {
            return Err(DeviceError::BadBlockSize(len, BLOCK_SIZE));
        }
        if id >= self.blocks {
            return Err(DeviceError::OutOfBounds(id));
        }
        self.file.seek(SeekFrom::Start(id * BLOCK_SIZE)).map_err(told)?;
        Ok(&mut self.file)
    }
}

fn told(e: io::Error) -> DeviceError {
    DeviceError::Io(e.to_string())
}

impl BlockDevice for FileVolume {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> core::result::Result<(), DeviceError> {
        self.at(id, buf.len())?.read_exact(buf).map_err(told)
    }
    fn write_block(&mut self, id: u64, buf: &[u8]) -> core::result::Result<(), DeviceError> {
        self.at(id, buf.len())?.write_all(buf).map_err(told)
    }
    fn block_count(&self) -> u64 {
        self.blocks
    }
    fn flush(&mut self) -> core::result::Result<(), DeviceError> {
        self.file.sync_all().map_err(told)
    }
}
