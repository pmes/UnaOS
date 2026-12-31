// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SOURCE-ALONG without git, tar or gzip (SELFSRC, LEDGER SR2162): `builder src-along <folder>` packs the source that
// builds the media onto it, as SRC.TGZ and SRC.SHA (docs/dev/OS/10_INSTALL/source_along.md). It starts no program.
//
// The list of files comes from one of two places:
//   * a checkout (a `.git` at the source root itself): the files of HEAD's commit. The worktree is only looked at to
//     stamp SRC.SHA `-dirty`; what is ignored or untracked never enters.
//   * an unpacked SRC.TGZ: `.src-manifest`, which every archive carries as its last file. Modes and link targets are the
//     manifest's, because the file systems a source tree is unpacked on may keep neither. A file whose blob id is
//     another, a new file that no .gitignore excludes, and a missing file make the tree EDITED: it is packed as it
//     stands and stamped `-dirty`, there and in every archive made from it.
// With neither it refuses.
//
// The archive is `git archive HEAD`'s, byte for byte, with the manifest added, so it is a function of the commit alone
// (time = the commit's, owner root). The branch is not in it: it stands in SRC.SHA, and is `-` where nobody knows it.
//
// What stands below a LEFT_OUT prefix is not packed (SR2181). The run, SRC.SHA and the manifest each name the prefix with
// the files and bytes that stood there.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use git_core::ignore::{Ignore, PatternList};
use git_core::object::hash_object;
use git_core::{Commit, HashKind, Kind, ObjectId, Repository};

const MANIFEST: &str = ".src-manifest";
/// The parts of the tree that stay off the card, each a folder with its last slash. Nothing else is ever dropped.
const LEFT_OUT: &[&str] = &["docs/dev/evidence/"];
const FILE: u32 = 0o100644;
const EXEC: u32 = 0o100755;
const LINK: u32 = 0o120000;
/// The room of the unpacked archive. The kernel's reader stops at the same size (pixel_core `inflate::MAX_OUTPUT`), so a
/// larger one would go onto the card and be refused there.
const ROOM: u64 = 512 << 20;

struct Item {
    mode: u32,
    id: ObjectId,
    /// A link's target.
    target: String,
}

/// What stood below one LEFT_OUT prefix in the commit.
#[derive(Clone, Debug, PartialEq)]
struct Left {
    prefix: String,
    files: usize,
    bytes: u64,
}

fn left_out(path: &str) -> Option<usize> {
    LEFT_OUT.iter().position(|p| path.starts_with(p))
}

enum Bytes {
    Git(Repository),
    Folder(PathBuf),
}

/// The files to pack and what is known of them.
struct Source {
    commit: String,
    time: u64,
    /// The files are not that commit's any more.
    edited: bool,
    /// The worktree differs from the commit that is packed (a checkout only).
    dirty: bool,
    branch: String,
    files: BTreeMap<String, Item>,
    /// One for each LEFT_OUT prefix, in its order.
    left: Vec<Left>,
    from: Bytes,
}

type Res<T> = Result<T, String>;

fn blob(kind: HashKind, data: &[u8]) -> ObjectId {
    hash_object(kind, Kind::Blob, data)
}

fn io(what: &Path, e: std::io::Error) -> String {
    format!("{}: {e}", what.display())
}

impl Source {
    fn open(root: &Path) -> Res<Source> {
        if root.join(".git").exists() {
            Self::checkout(root)
        } else if root.join(MANIFEST).is_file() {
            Self::unpacked(root)
        } else {
            Err(format!("{} has neither a .git nor a {MANIFEST}: nothing says which files are the source", root.display()))
        }
    }

    fn checkout(root: &Path) -> Res<Source> {
        let g = |e: git_core::Error| format!("git: {e}");
        let repo = Repository::discover(root).map_err(g)?;
        let (branch, id) = repo.head().map_err(g)?;
        let id = id.ok_or("git: HEAD has no commit yet")?;
        let commit = Commit::parse(repo.hash, &repo.read(&id).map_err(g)?.1).map_err(g)?;
        let tree = commit.tree().ok_or("git: a commit without a tree")?;
        let time = commit.committer().ok_or("git: a commit without a committer")?.time;
        let mut files = BTreeMap::new();
        let mut left: Vec<Left> = LEFT_OUT.iter().map(|p| Left { prefix: p.to_string(), files: 0, bytes: 0 }).collect();
        for (path, (mode, id)) in repo.flatten_tree(&tree).map_err(g)? {
            let path = String::from_utf8(path).map_err(|e| format!("{}: the name is not UTF-8", String::from_utf8_lossy(e.as_bytes())))?;
            if let Some(i) = left_out(&path) {
                left[i].files += 1;
                left[i].bytes += repo.read(&id).map_err(g)?.1.len() as u64;
                continue;
            }
            let target = match mode {
                LINK => String::from_utf8(repo.read(&id).map_err(g)?.1).map_err(|_| format!("{path}: the link's target is not UTF-8"))?,
                0o160000 => return Err(format!("{path}: a submodule; its source would be missing from the archive")),
                _ => String::new(),
            };
            // Old trees carry 100664; git archive writes it as any other file.
            let mode = if mode == LINK { LINK } else if mode & 0o100 != 0 { EXEC } else { FILE };
            files.insert(path, Item { mode, id, target });
        }
        let dirty = repo.is_dirty().map_err(g)?;
        let branch = branch.map_or("HEAD".into(), |b| b.trim_start_matches("refs/heads/").to_string());
        Ok(Source { commit: id.to_hex(), time: time.max(0) as u64, edited: false, dirty, branch, files, left, from: Bytes::Git(repo) })
    }

    fn unpacked(root: &Path) -> Res<Source> {
        let root = root.canonicalize().map_err(|e| io(root, e))?;
        let text = fs::read_to_string(root.join(MANIFEST)).map_err(|e| io(&root.join(MANIFEST), e))?;
        let mut s = parse(&text).map_err(|e| format!("{MANIFEST}: {e}"))?;
        let hash = s.kind();
        let mut edited = s.edited;
        let mut gone = Vec::new();
        for (path, item) in s.files.iter_mut() {
            let on_disk = root.join(path);
            if let Ok(t) = fs::read_link(&on_disk).map(|t| t.to_string_lossy().into_owned()) {
                if item.mode != LINK {
                    return Err(format!("{path}: a link stands where the source has a file"));
                }
                if t != item.target {
                    *item = Item { mode: LINK, id: blob(hash, t.as_bytes()), target: t };
                    edited = true;
                }
                continue;
            }
            match read_inside(&root, path)? {
                Some(d) => {
                    let id = blob(hash, &d);
                    if id != item.id {
                        // Where links cannot be kept, a file holding the target is the link: its id is the same.
                        *item = Item { mode: if item.mode == LINK { FILE } else { item.mode }, id, target: String::new() };
                        edited = true;
                    }
                }
                None if item.mode == LINK => {} // the kernel's extractor leaves links out; the manifest has it
                None => gone.push(path.clone()),
            }
        }
        edited |= !gone.is_empty();
        for p in gone {
            s.files.remove(&p);
        }
        let mut new = BTreeMap::new();
        new_files(&root, "", &s.files, &mut Ignore::default(), hash, &mut new)?;
        edited |= !new.is_empty();
        s.files.extend(new);
        s.edited = edited;
        s.from = Bytes::Folder(root);
        Ok(s)
    }

    fn kind(&self) -> HashKind {
        if self.commit.len() == 64 { HashKind::Sha256 } else { HashKind::Sha1 }
    }

    /// The bytes of a regular file, and only the bytes that were listed.
    fn read(&self, path: &str, item: &Item) -> Res<Vec<u8>> {
        let d = match &self.from {
            Bytes::Git(repo) => repo.read(&item.id).map_err(|e| format!("git: {path}: {e}"))?.1,
            Bytes::Folder(root) => read_inside(root, path)?.unwrap_or_default(),
        };
        if blob(self.kind(), &d) != item.id {
            return Err(format!("{path}: it changed while the source was packed"));
        }
        Ok(d)
    }

    fn manifest(&self) -> String {
        let mut m = format!("unaos-src 2\ncommit {}\ntime {}\nedited {}\n", self.commit, self.time, if self.edited { "yes" } else { "no" });
        for l in &self.left {
            m += &format!("left-out {} {} {}\n", l.files, l.bytes, l.prefix);
        }
        m += &format!("files {}\n", self.files.len());
        for (path, i) in &self.files {
            m += &format!("{:o} {} {path}", i.mode, i.id);
            if i.mode == LINK {
                m += &format!("\t{}", i.target);
            }
            m.push('\n');
        }
        m
    }

    /// The archive, not yet compressed.
    fn tar(&self, room: u64) -> Res<Vec<u8>> {
        let t = |e: tar_core::Refusal| e.to_string();
        let mut w = tar_core::Writer::new(self.time, room);
        if !self.edited {
            w.comment(&self.commit).map_err(t)?;
        }
        let mut folders = BTreeSet::new();
        for (path, i) in &self.files {
            if path == MANIFEST {
                return Err(format!("{MANIFEST} is a file of the source itself; the name is the archive's own"));
            }
            if path.contains(['\n', '\t']) || i.target.contains(['\n', '\t']) {
                return Err(format!("{path:?}: a line end or a tab in a name cannot stand in {MANIFEST}"));
            }
            for (at, _) in path.match_indices('/') {
                if folders.insert(&path[..at]) {
                    w.folder(&path[..at]).map_err(t)?;
                }
            }
            if i.mode == LINK {
                w.link(path, &i.target, &i.id.to_hex()).map_err(t)?;
                continue;
            }
            let d = self.read(path, i)?;
            if path.rsplit('/').next() == Some(".gitattributes") {
                let s = String::from_utf8_lossy(&d);
                if let Some(a) = ["export-ignore", "export-subst"].into_iter().find(|a| s.contains(a)) {
                    return Err(format!("{path} uses {a}, which this packer does not carry out"));
                }
            }
            w.file(path, &d, i.mode == EXEC, &i.id.to_hex()).map_err(t)?;
        }
        w.file(MANIFEST, self.manifest().as_bytes(), false, "").map_err(t)?;
        Ok(w.finish())
    }

    /// `git describe --always --dirty` in a tree without tags, at a length that is the commit's alone.
    fn describe(&self) -> String {
        format!("{}{}", &self.commit[..12], if self.edited || self.dirty { "-dirty" } else { "" })
    }

    /// Every file of `tar` is the one listed, and none is missing.
    fn check(&self, tar: &[u8]) -> Res<()> {
        let a = tar_core::read(tar).map_err(|e| e.to_string())?;
        let mut n = 0;
        for m in a.members.iter().filter(|m| m.kind != tar_core::Kind::Folder && m.path != MANIFEST) {
            let d = if m.kind == tar_core::Kind::Link { m.target.as_bytes() } else { m.data };
            if self.files.get(&m.path).map(|i| i.id) != Some(blob(self.kind(), d)) {
                return Err(format!("{}: read back differently", m.path));
            }
            n += 1;
        }
        if n == self.files.len() { Ok(()) } else { Err(format!("{n} files read back of {}", self.files.len())) }
    }
}

/// When the source was committed, in seconds since 1970: HEAD's commit in a checkout, the manifest's in an unpacked tree.
pub fn commit_time(root: &Path) -> Res<u64> {
    if !root.join(".git").exists() {
        let at = root.join(MANIFEST);
        let text = fs::read_to_string(&at).map_err(|e| io(&at, e))?;
        return parse(&text).map(|s| s.time).map_err(|e| format!("{MANIFEST}: {e}"));
    }
    let g = |e: git_core::Error| format!("git: {e}");
    let repo = Repository::discover(root).map_err(g)?;
    let id = repo.head().map_err(g)?.1.ok_or("git: HEAD has no commit yet")?;
    let commit = Commit::parse(repo.hash, &repo.read(&id).map_err(g)?.1).map_err(g)?;
    Ok(commit.committer().ok_or("git: a commit without a committer")?.time.max(0) as u64)
}

/// `.src-manifest`, refused by name if it does not agree with itself.
fn parse(text: &str) -> Res<Source> {
    let mut lines = text.strip_suffix('\n').ok_or("cut short")?.split('\n');
    let mut head = |key: &str| {
        let l = lines.next().unwrap_or_default();
        l.strip_prefix(key).and_then(|v| v.strip_prefix(' ')).map(str::to_string).ok_or(format!("`{key}` expected, not {l:?}"))
    };
    let version = head("unaos-src")?;
    if version != "2" {
        return Err(format!("version {version} is not known here"));
    }
    let commit = head("commit")?;
    if ObjectId::from_hex(commit.as_bytes()).is_none() {
        return Err(format!("{commit:?} is no commit id"));
    }
    let time = head("time")?.parse().map_err(|_| "the time is no number")?;
    let edited = match head("edited")?.as_str() {
        "yes" => true,
        "no" => false,
        e => return Err(format!("edited {e:?}")),
    };
    let mut left = Vec::new();
    for want in LEFT_OUT {
        let l = head("left-out")?;
        let mut f = l.splitn(3, ' ');
        let (Some(files), Some(bytes), Some(prefix)) = (f.next(), f.next(), f.next()) else { return Err(format!("{l:?} is no left-out line")) };
        let (Ok(files), Ok(bytes)) = (files.parse(), bytes.parse()) else { return Err(format!("{l:?} is no left-out line")) };
        if prefix != *want {
            return Err(format!("the archive left out {prefix:?}, this builder leaves out {want:?}"));
        }
        left.push(Left { prefix: prefix.into(), files, bytes });
    }
    let count: usize = head("files")?.parse().map_err(|_| "the count is no number")?;
    let mut s = Source { commit, time, edited, dirty: false, branch: "-".into(), files: BTreeMap::new(), left, from: Bytes::Folder(PathBuf::new()) };
    let hash = s.kind();
    for l in lines {
        let bad = || format!("{l:?} is no file line");
        let mut f = l.splitn(3, ' ');
        let (Some(mode), Some(id), Some(rest)) = (f.next(), f.next(), f.next()) else { return Err(bad()) };
        let mode = u32::from_str_radix(mode, 8).ok().filter(|m| [FILE, EXEC, LINK].contains(m)).ok_or_else(bad)?;
        let id = ObjectId::from_hex_kind(hash, id.as_bytes()).ok_or_else(bad)?;
        let (path, target) = if mode == LINK { rest.split_once('\t').ok_or_else(bad)? } else { (rest, "") };
        if !tar_core::safe_path(path) || path == MANIFEST {
            return Err(format!("the path {path:?} leaves the tree"));
        }
        if left_out(path).is_some() {
            return Err(format!("{path} is listed and left out"));
        }
        if mode == LINK && blob(hash, target.as_bytes()) != id {
            return Err(format!("{path}: the link's target is not the one of its id"));
        }
        if s.files.last_key_value().is_some_and(|(last, _)| last.as_str() >= path) {
            return Err(format!("{path} is listed twice or out of order"));
        }
        if let Some((at, _)) = path.match_indices('/').find(|(at, _)| s.files.contains_key(&path[..*at])) {
            return Err(format!("{} is a file and a folder", &path[..at]));
        }
        s.files.insert(path.into(), Item { mode, id, target: target.into() });
    }
    if s.files.len() != count {
        return Err(format!("{count} files named, {} listed", s.files.len()));
    }
    Ok(s)
}

/// A regular file below `root` (`None`: there is none). Refuses one reached through a link out of the tree, and one that
/// changes while it is read.
fn read_inside(root: &Path, path: &str) -> Res<Option<Vec<u8>>> {
    let p = root.join(path);
    let stat = || match fs::symlink_metadata(&p) {
        Ok(m) => Ok(Some(m)),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(None),
        Err(e) => Err(io(&p, e)),
    };
    let Some(before) = stat()?.filter(|m| !m.is_dir()) else { return Ok(None) };
    if !before.is_file() {
        return Err(format!("{path}: neither a file nor a folder"));
    }
    let folder = p.parent().unwrap_or(root);
    if !folder.canonicalize().map_err(|e| io(folder, e))?.starts_with(root) {
        return Err(format!("{path}: a link leads out of the tree"));
    }
    let d = fs::read(&p).map_err(|e| io(&p, e))?;
    let after = stat()?;
    let same = after.is_some_and(|a| a.len() == before.len() && a.modified().ok() == before.modified().ok());
    if !same || d.len() as u64 != before.len() {
        return Err(format!("{path}: it changed while the source was packed"));
    }
    Ok(Some(d))
}

/// Files the manifest does not know and no .gitignore of the tree excludes. Whether one may run is read from its first two
/// bytes, since the file system may not say.
fn new_files(root: &Path, rel: &str, known: &BTreeMap<String, Item>, ig: &mut Ignore, hash: HashKind, out: &mut BTreeMap<String, Item>) -> Res<()> {
    let dir = root.join(rel);
    let base = if rel.is_empty() { String::new() } else { format!("{rel}/") };
    let own = match fs::read(dir.join(".gitignore")) {
        Ok(d) => {
            ig.lists.push(PatternList::parse(&d, base.as_bytes()));
            true
        }
        Err(e) if e.kind() == ErrorKind::NotFound => false,
        Err(e) => return Err(io(&dir.join(".gitignore"), e)),
    };
    for e in fs::read_dir(&dir).map_err(|e| io(&dir, e))? {
        let e = e.map_err(|e| io(&dir, e))?;
        let ty = e.file_type().map_err(|x| io(&e.path(), x))?;
        let name = e.file_name().into_string().map_err(|n| format!("{base}{}: the name is not UTF-8", n.to_string_lossy()))?;
        let path = format!("{base}{name}");
        if (ty.is_dir() && left_out(&format!("{path}/")).is_some()) || name == ".git" || path == MANIFEST || known.contains_key(&path) || ig.is_excluded(path.as_bytes(), ty.is_dir()) {
            continue;
        }
        if ty.is_dir() {
            new_files(root, &path, known, ig, hash, out)?;
        } else if ty.is_symlink() {
            let target = fs::read_link(e.path()).map_err(|x| io(&e.path(), x))?.to_string_lossy().into_owned();
            out.insert(path, Item { mode: LINK, id: blob(hash, target.as_bytes()), target });
        } else if let Some(d) = read_inside(root, &path)? {
            out.insert(path, Item { mode: if d.starts_with(b"#!") { EXEC } else { FILE }, id: blob(hash, &d), target: String::new() });
        }
    }
    if own {
        ig.lists.pop();
    }
    Ok(())
}

/// Pack the source at `root` onto `dest`. An old pair goes first: a refusal must not leave another build's source there.
fn pack(root: &Path, dest: &Path, room: u64) -> Res<String> {
    let (tgz, sha) = (dest.join("SRC.TGZ"), dest.join("SRC.SHA"));
    for old in [&tgz, &sha] {
        match fs::remove_file(old) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(io(old, e)),
            _ => {}
        }
    }
    let s = Source::open(root)?;
    let tar = s.tar(room)?;
    let size = tar.len() as u64;
    let packed = tar_core::gzip(&tar, 9);
    drop(tar);
    s.check(&tar_core::gunzip(&packed, size).map_err(|e| e.to_string())?)?;
    let digest: String = crypto_core::sha2::sha256(&packed).iter().map(|b| format!("{b:02x}")).collect();
    fs::write(&tgz, &packed).map_err(|e| io(&tgz, e))?;
    let mut stamp = format!("{digest}  SRC.TGZ\ncommit   {}\nbranch   {}\ndescribe {}\n", s.commit, s.branch, s.describe());
    let mut said = format!("SRC.TGZ: {} files, {} sha256 {digest}\n  unpacked {size} bytes, {} left of {room}; packed {}", s.files.len(), s.describe(), room - size, packed.len());
    for l in &s.left {
        stamp += &format!("left-out {} files {} bytes {}\n", l.files, l.bytes, l.prefix);
        said += &format!("\n  left out {}: {} files, {} bytes", l.prefix, l.files, l.bytes);
    }
    fs::write(&sha, stamp).map_err(|e| io(&sha, e))?;
    Ok(said)
}

/// `builder src-along <folder> [source root]` and `builder commit-time`: true if this was one of them.
pub fn command() -> bool {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a == ["commit-time"] {
        match commit_time(Path::new("../..")) {
            Ok(t) => println!("{t}"),
            Err(e) => {
                eprintln!("commit-time: {e}");
                std::process::exit(1);
            }
        }
        return true;
    }
    if a.first().map(String::as_str) != Some("src-along") {
        return false;
    }
    let (Some(dest), true) = (a.get(1), a.len() <= 3) else {
        eprintln!("usage: builder src-along <folder> [source root]");
        std::process::exit(2);
    };
    // The builder runs in unaos/builder, two below the source root.
    let root = a.get(2).map_or("../..", String::as_str);
    match pack(Path::new(root), Path::new(dest), ROOM) {
        Ok(line) => println!("{line}"),
        Err(e) => {
            eprintln!("src-along: {e}; no SRC.TGZ written");
            std::process::exit(1);
        }
    }
    true
}

#[cfg(test)]
#[path = "src_along_tests.rs"]
mod tests;
