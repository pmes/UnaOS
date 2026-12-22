// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Matrix — shared-core
//!
//! `trash_core` — the ONE Trash (TRASHCORE, rmbp-ledger B449; ARCHREVIEW F5; R79). Matrix
//! (`handlers/matrix/src/trash.rs`, `VaultTrash` over a host UnaFS vault) and the kernel
//! (`unaos/crates/kernel/src/fs/trash.rs`, over the mount table) both link this crate; neither keeps a
//! Trash rule of its own. Each brings only its I/O, as an implementation of [`TrashFs`].
//!
//! # What a trashed object is — chosen in ONE function, [`store`]
//! * **attrs** — the home volume gives objects an identity (UnaFS): the object carries
//!   [`ATTR_KEY_TRASH_ORIGIN`] (the original absolute path), [`ATTR_KEY_TRASH_TIME`] (unix seconds,
//!   Int) and [`ATTR_KEY_TRASH_BY`] (the user), and is renamed into `<home>/.Trash/` (a rekey: the id
//!   survives). The listing is [`TRASH_QUERY`] scoped to the Trash's direct children; restore moves the
//!   id's CURRENT path back (a renamed trashed item still restores); empty strips the keys, then
//!   unlinks. No index file.
//! * **index** — the FAT fallback (no attributes): `.Trash/.index`, one
//!   `original-path<TAB>trashed-name<TAB>unix-time` line per item.
//!
//! # The Trash query folder (QUERYFOLDER, B420)
//! A Finder showing a folder asks [`is_trash_folder`]; its "Where from" column is [`origins`] of
//! [`entries`].
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub use una_abi::{ATTR_KEY_TRASH_BY, ATTR_KEY_TRASH_ORIGIN, ATTR_KEY_TRASH_TIME, TRASH_DIR_NAME, TRASH_QUERY};

/// The FAT fallback's index file, inside the Trash.
pub const INDEX: &str = ".index";
/// The three keys a trashed object carries.
pub const KEYS: [&str; 3] = [ATTR_KEY_TRASH_ORIGIN, ATTR_KEY_TRASH_TIME, ATTR_KEY_TRASH_BY];

/// What `stat` reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    pub dir: bool,
    /// The object id (inode) on a volume that has them; `None` on FAT.
    pub id: Option<u64>,
}

/// An attribute value as the Trash uses it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Attr {
    Str(String),
    Int(i64),
}

/// The I/O seam: the volume the Trash lives on, by absolute path.
pub trait TrashFs {
    /// `Ok(None)` when the path does not exist, `Err(why)` when it could not be read. BUSYLEFT (SR10242): absent and
    /// unreadable were one value, so a busy stat chose the index store, called a taken name free, or said "no such path".
    fn stat(&mut self, path: &str) -> Result<Option<Node>, String>;
    fn mkdir(&mut self, path: &str) -> Result<(), String>;
    fn rename(&mut self, src: &str, dst: &str) -> Result<(), String>;
    fn set_attr(&mut self, path: &str, key: &str, v: Attr) -> Result<(), String>;
    /// `Ok(None)` when the key (or the object) is absent, `Err(why)` when it could not be read (BUSYLEFT SR10242).
    fn get_attr(&mut self, path: &str, key: &str) -> Result<Option<Attr>, String>;
    /// Absent keys are not an error.
    fn remove_attr(&mut self, path: &str, key: &str);
    /// `(object id, current absolute path)` of every match.
    /// `Err(why)` when the query could not be answered: never an empty Trash (BUSYLEFT SR10242).
    fn query(&mut self, q: &str) -> Result<Vec<(u64, String)>, String>;
    /// The names in `dir` (`.`/`..` may appear; they are skipped).
    fn list(&mut self, dir: &str) -> Result<Vec<String>, String>;
    fn unlink(&mut self, path: &str) -> Result<(), String>;
    fn rmdir(&mut self, path: &str) -> Result<(), String>;
    /// The whole file, `Ok(None)` when it does not exist, or `Err(why)` when it could not be read. BUSYJOIN (SR10237):
    /// absent and unreadable were one value (`None`), so `restore` told a person "not-in-trash" for an unreadable index.
    fn read_file(&mut self, path: &str) -> Result<Option<Vec<u8>>, String>;
    /// READSIDE10 (LEDGER SR10256): the whole file handed over in pieces, in order, so an index of any size is read in
    /// bounded memory. `each(None)` = start over (the file changed under the read). `Ok(false)` = it does not exist, `Err` =
    /// it could not be read whole. Default: one piece, [`read_file`](TrashFs::read_file)'s.
    fn read_pieces(&mut self, path: &str, each: &mut dyn FnMut(Option<&[u8]>)) -> Result<bool, String> {
        Ok(self.read_file(path)?.inspect(|b| each(Some(b))).is_some())
    }
    /// Replace the file's contents (create it when absent).
    fn write_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), String>;
    /// Append to the file (create it when absent).
    fn append_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), String>;
    /// Names compare without case (FAT).
    fn case_insensitive(&self) -> bool {
        false
    }
    /// The volume can only move to 8.3 names AND `leaf` is one — so a collision suffix must go inside
    /// the stem (`TRASHF~1.TXT`) to stay representable. Default: names are free (`leaf~1`).
    fn short_names(&self, _leaf: &str) -> bool {
        false
    }
}

/// Where a trashed object's record lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    /// On the object: the `una:trash-*` attributes.
    Attrs,
    /// The FAT fallback: `.Trash/.index`.
    Index,
}

impl Store {
    pub fn name(self) -> &'static str {
        match self {
            Store::Attrs => "attrs",
            Store::Index => "index",
        }
    }
}

/// One trashed item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// `una:trash-origin` (or the index's first column).
    pub orig: String,
    /// The name it carries inside the Trash now.
    pub name: String,
    /// Unix seconds (0 when unknown).
    pub when: u64,
    /// `una:trash-by` (empty on the index fallback).
    pub by: String,
    /// The object id on an attribute store (`None` on the index fallback).
    pub id: Option<u64>,
}

/// Who trashes, where, and when — the facts the caller's ring knows.
#[derive(Clone, Copy, Debug)]
pub struct Ctx<'a> {
    /// `/home/<user>` (or `/home` with no session).
    pub home: &'a str,
    /// Stamped as `una:trash-by`.
    pub user: &'a str,
    /// Unix seconds.
    pub now: u64,
}

pub fn join(d: &str, n: &str) -> String {
    if d.ends_with('/') { format!("{d}{n}") } else { format!("{d}/{n}") }
}

pub fn leaf(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

pub fn parent(p: &str) -> &str {
    match p.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &p[..i],
    }
}

fn eq(ci: bool, a: &str, b: &str) -> bool {
    if ci { a.eq_ignore_ascii_case(b) } else { a == b }
}

/// `path` is `prefix` or below it (component-wise).
fn under(ci: bool, path: &str, prefix: &str) -> bool {
    path.len() >= prefix.len()
        && eq(ci, &path[..prefix.len()], prefix)
        && (path.len() == prefix.len() || path.as_bytes()[prefix.len()] == b'/')
}

/// The Trash folder of `home`.
pub fn trash_dir(home: &str) -> String {
    join(home, TRASH_DIR_NAME)
}

fn index_path(home: &str) -> String {
    join(&trash_dir(home), INDEX)
}

/// QUERYFOLDER: is `cwd` the Trash of `home`?
pub fn is_trash_folder(fs: &impl TrashFs, cwd: &str, home: &str) -> bool {
    eq(fs.case_insensitive(), cwd.trim_end_matches('/'), &trash_dir(home))
}

/// QUERYFOLDER: the Trash folder's `(name, origin)` pairs, for its "Where from" column.
pub fn origins(es: &[Entry]) -> Vec<(String, String)> {
    es.iter().map(|e| (e.name.clone(), e.orig.clone())).collect()
}

/// THE one choice: attributes where the home volume gives objects an identity, else the index.
/// BUSYLEFT (SR10242): a home that could not be stat'ed is `Err`, never the index store.
pub fn store(fs: &mut impl TrashFs, home: &str) -> Result<Store, String> {
    match fs.stat(home).map_err(|why| format!("trash home unreadable: {why}"))? {
        Some(n) if n.id.is_some() => Ok(Store::Attrs),
        _ => Ok(Store::Index),
    }
}

/// The `n`th collision name for `leaf`: `<leaf>~<n>`, or inside an 8.3 stem (`TRASHF~1.TXT`) when the
/// volume can only move to short names (TESTFIX3: FAT's cross-directory move refuses a long name).
pub fn collision_name(leaf: &str, n: u32, short: bool) -> String {
    let suffix = format!("~{n}");
    if !short {
        return format!("{leaf}{suffix}");
    }
    let (stem, ext) = match leaf.find('.') {
        Some(i) => (&leaf[..i], &leaf[i..]),
        None => (leaf, ""),
    };
    let keep = stem.len().min(8usize.saturating_sub(suffix.len()));
    format!("{}{}{}", &stem[..keep], suffix, ext)
}

/// The index fallback's lines.
pub fn parse_index(text: &str) -> Vec<Entry> {
    let mut v = Vec::new();
    for l in text.lines() {
        let mut it = l.split('\t');
        if let (Some(o), Some(n), Some(w)) = (it.next(), it.next(), it.next()) {
            if !o.is_empty() && !n.is_empty() {
                v.push(Entry { orig: o.to_string(), name: n.to_string(), when: w.trim().parse().unwrap_or(0), by: String::new(), id: None });
            }
        }
    }
    v
}

pub fn render_index(es: &[Entry]) -> String {
    let mut s = String::new();
    for e in es {
        s.push_str(&format!("{}\t{}\t{}\n", e.orig, e.name, e.when));
    }
    s
}

/// What the Trash of `home` holds, or why it could not be read (BUSYJOIN SR10237: an unreadable index is said, never
/// an empty Trash).
pub fn entries(fs: &mut impl TrashFs, home: &str) -> Result<Vec<Entry>, String> {
    match store(fs, home)? {
        Store::Attrs => attr_entries(fs, home),
        Store::Index => {
            let mut v = Vec::new();
            let n = index_rows(fs, home, &mut |e| match e {
                Some(e) if v.len() < ROWS_MAX => v.push(e),
                Some(_) => {}
                None => v.clear(),
            })?;
            if n > ROWS_MAX {
                return Err(format!("trash index unreadable: {n} items, over the {ROWS_MAX} a listing holds (emptying it works)"));
            }
            Ok(v)
        }
    }
}

/// READSIDE10: the rows a listing holds in memory (a FAT folder has no more entries than this). [`count`] and [`empty`]
/// hold none, so a Trash past it can still be counted and emptied.
pub const ROWS_MAX: usize = 65_536;
/// A longer line is not a row (two paths of a kilobyte and a number): it is skipped, never held.
const ROW_MAX: usize = 4096;

/// How many items the Trash of `home` holds, or why it could not be read.
pub fn count(fs: &mut impl TrashFs, home: &str) -> Result<usize, String> {
    match store(fs, home)? {
        Store::Attrs => Ok(attr_entries(fs, home)?.len()),
        Store::Index => index_rows(fs, home, &mut |_| {}),
    }
}

/// Does `why` (an `Err` of this crate) mean the Trash could not be READ, so nothing was done to it?
pub fn is_unreadable(why: &str) -> bool {
    why.starts_with("trash ") && why.contains("unreadable: ")
}

/// The index's rows, one at a time (`None` = start over), and how many there are. No row is ever made of a part of a line.
fn index_rows(fs: &mut impl TrashFs, home: &str, each: &mut dyn FnMut(Option<Entry>)) -> Result<usize, String> {
    let (mut line, mut long, mut n) = (Vec::<u8>::new(), false, 0usize);
    let row = |line: &[u8], long: bool, n: &mut usize, each: &mut dyn FnMut(Option<Entry>)| {
        if !long {
            for e in parse_index(&String::from_utf8_lossy(line)) {
                *n += 1;
                each(Some(e));
            }
        }
    };
    fs.read_pieces(&index_path(home), &mut |p| {
        let Some(p) = p else {
            line.clear();
            (long, n) = (false, 0);
            each(None);
            return;
        };
        for part in p.split_inclusive(|b| *b == b'\n') {
            if line.len() + part.len() > ROW_MAX {
                line.clear();
                long = true;
            } else if !long {
                line.extend_from_slice(part);
            }
            if part.ends_with(b"\n") {
                row(&line, long, &mut n, each);
                line.clear();
                long = false;
            }
        }
    })
    .map_err(|why| format!("trash index unreadable: {why}"))?;
    row(&line, long, &mut n, each);
    Ok(n)
}

fn attr_entries(fs: &mut impl TrashFs, home: &str) -> Result<Vec<Entry>, String> {
    let td = trash_dir(home);
    let ci = fs.case_insensitive();
    let mut v = Vec::new();
    for (id, path) in fs.query(TRASH_QUERY).map_err(|why| format!("trash query unreadable: {why}"))? {
        if !eq(ci, parent(&path), &td) {
            continue; // another user's Trash, or a stamped object moved out by hand
        }
        let mut get = |k| fs.get_attr(&path, k).map_err(|why| format!("trash item unreadable: {why}"));
        let orig = match get(ATTR_KEY_TRASH_ORIGIN)? {
            Some(Attr::Str(s)) if !s.is_empty() => s,
            _ => continue,
        };
        let when = match get(ATTR_KEY_TRASH_TIME)? {
            Some(Attr::Int(i)) if i > 0 => i as u64,
            _ => 0,
        };
        let by = match get(ATTR_KEY_TRASH_BY)? {
            Some(Attr::Str(s)) => s,
            _ => String::new(),
        };
        v.push(Entry { orig, name: leaf(&path).to_string(), when, by, id: Some(id) });
    }
    Ok(v)
}

fn ensure_dir(fs: &mut impl TrashFs, path: &str, depth: usize) -> Result<(), String> {
    match fs.stat(path)? {
        Some(n) if n.dir => Ok(()),
        Some(_) => Err(format!("{} is a file", leaf(path))),
        None if depth > 16 || path == "/" => Err(format!("cannot create {path}")),
        None => {
            ensure_dir(fs, parent(path), depth + 1)?;
            fs.mkdir(path)
        }
    }
}

fn strip(fs: &mut impl TrashFs, path: &str) {
    for k in KEYS {
        fs.remove_attr(path, k);
    }
}

fn stamp(fs: &mut impl TrashFs, path: &str, cx: &Ctx) -> Result<(), String> {
    fs.set_attr(path, ATTR_KEY_TRASH_ORIGIN, Attr::Str(path.to_string()))?;
    fs.set_attr(path, ATTR_KEY_TRASH_TIME, Attr::Int(cx.now as i64))?;
    fs.set_attr(path, ATTR_KEY_TRASH_BY, Attr::Str(cx.user.to_string()))
}

/// Move `path` into the Trash. Returns the trashed name.
pub fn trash(fs: &mut impl TrashFs, cx: &Ctx, path: &str) -> Result<String, String> {
    let ci = fs.case_insensitive();
    let home = cx.home;
    if path.split('/').any(|c| c == "..") {
        return Err("a path with .. leaves the home folder".into());
    }
    if !under(ci, path, home) {
        return Err(format!("files are trashed only under {home}"));
    }
    if path.trim_end_matches('/').len() == home.len() {
        return Err("the home folder itself cannot be trashed".into());
    }
    let td = trash_dir(home);
    if under(ci, path, &td) {
        return Err("already in the trash".into());
    }
    let lf = leaf(path);
    if lf.is_empty() || lf.contains('\t') || lf.contains('\n') {
        return Err("bad-name".into());
    }
    if fs.stat(path)?.is_none() {
        return Err(format!("no such path: {path}"));
    }
    ensure_dir(fs, &td, 0)?;
    let short = fs.short_names(lf);
    let mut name = lf.to_string();
    let mut n = 0u32;
    while fs.stat(&join(&td, &name))?.is_some() {
        n += 1;
        if n > 99 {
            return Err("too-many-collisions".into());
        }
        name = collision_name(lf, n, short);
    }
    let dst = join(&td, &name);
    match store(fs, home)? {
        Store::Attrs => {
            // The record goes ON the object first, then the rekeying rename: a failure between the two
            // leaves a stamped object outside the Trash, which the scoped query ignores and the strip
            // removes.
            if let Err(why) = stamp(fs, path, cx) {
                strip(fs, path);
                return Err(format!("attrs: {why}"));
            }
            if let Err(why) = fs.rename(path, &dst) {
                strip(fs, path);
                return Err(why);
            }
        }
        Store::Index => {
            fs.rename(path, &dst)?;
            let e = Entry { orig: path.to_string(), name: name.clone(), when: cx.now, by: String::new(), id: None };
            if let Err(why) = fs.append_file(&index_path(home), render_index(&[e]).as_bytes()) {
                // Never leave an unindexed item; if it cannot go back, say where it is.
                return Err(match fs.rename(&dst, path) {
                    Ok(()) => format!("index: {why}"),
                    Err(back) => format!("index: {why}; {dst} could not be moved back: {back}"),
                });
            }
        }
    }
    Ok(name)
}

/// Move the trashed `name` back to its original path. Returns that path.
pub fn restore(fs: &mut impl TrashFs, home: &str, name: &str) -> Result<String, String> {
    let ci = fs.case_insensitive();
    let mut es = entries(fs, home)?;
    let i = es.iter().position(|e| eq(ci, &e.name, name)).ok_or_else(|| String::from("not-in-trash"))?;
    let orig = es[i].orig.clone();
    // PATHAUTH2 (SR10257): an item goes back only under the restoring person's home (whole components, no `..`), and
    // the index store's name is one component — a forged origin or name never moves an object anywhere else.
    if !pathauth_core::under_home(&orig, home) {
        return Err(format!("origin {orig} is outside {home}"));
    }
    if es[i].name.is_empty() || es[i].name.contains('/') || es[i].name == "." || es[i].name == ".." {
        return Err("bad-trash-name".into());
    }
    let pd = parent(&orig);
    match fs.stat(pd)? {
        Some(n) if n.dir => {}
        _ => return Err(format!("the original folder {pd} is gone")),
    }
    if fs.stat(&orig)?.is_some() {
        return Err(format!("{orig} already exists"));
    }
    let cur = join(&trash_dir(home), &es[i].name);
    match es[i].id {
        Some(id) => {
            // The id's CURRENT path, from the query that just named it (renamed items included).
            if fs.stat(&cur)?.and_then(|n| n.id) != Some(id) {
                return Err("trashed object moved".into());
            }
            fs.rename(&cur, &orig)?;
            strip(fs, &orig);
        }
        None => {
            fs.rename(&cur, &orig)?;
            es.remove(i);
            fs.write_file(&index_path(home), render_index(&es).as_bytes())?;
        }
    }
    Ok(orig)
}

/// The most child folders of one folder remembered at a time (the rest are found by listing it again).
const BATCH: usize = 64;
/// A real tree is never this deep: past it the folders form a loop (a damaged FAT), and the walk stops.
const LOOP_GUARD: usize = 4096;

/// Remove the tree at `path`, folders of any depth. A loop, not recursion: HELDHOME (SR10305) fault 5 — the kernel stack
/// used to bound this at 6 levels, and a deeper folder could never be emptied. It keeps the current path and at most
/// [`BATCH`] names per level.
fn delete_tree(fs: &mut impl TrashFs, path: &str) -> Result<(), String> {
    if !fs.stat(path)?.ok_or_else(|| format!("no such path: {path}"))?.dir {
        return fs.unlink(path);
    }
    let mut cur = String::from(path);
    let mut levels: Vec<Vec<String>> = alloc::vec![Vec::new()]; // child folders still to do, one list per level
    loop {
        if let Some(c) = levels.last_mut().and_then(|l| l.pop()) {
            if levels.len() >= LOOP_GUARD {
                return Err("folder-loop".into());
            }
            cur = join(&cur, &c);
            levels.push(Vec::new());
            continue;
        }
        let mut dirs = Vec::new();
        for c in fs.list(&cur)? {
            if c == "." || c == ".." {
                continue;
            }
            let p = join(&cur, &c);
            if !fs.stat(&p)?.ok_or_else(|| format!("no such path: {p}"))?.dir {
                fs.unlink(&p)?;
            } else if dirs.len() < BATCH {
                dirs.push(c);
            }
        }
        if !dirs.is_empty() {
            if let Some(l) = levels.last_mut() {
                *l = dirs;
            }
            continue;
        }
        fs.rmdir(&cur)?;
        levels.pop();
        if levels.is_empty() {
            return Ok(());
        }
        cur.truncate(parent(&cur).len());
    }
}

/// Unlink everything in the Trash of `home`. Returns how many items were emptied. READSIDE10 (LEDGER SR10256): the Trash
/// is read first, and one that cannot be read is not emptied ([`is_unreadable`]): nobody could see what would go.
pub fn empty(fs: &mut impl TrashFs, home: &str) -> Result<usize, String> {
    let td = trash_dir(home);
    if fs.stat(&td).map_err(|why| format!("trash folder unreadable: {why}"))?.is_none() {
        return Ok(0);
    }
    let s = store(fs, home)?;
    let _ = count(fs, home)?;
    let ci = fs.case_insensitive();
    let mut n = 0usize;
    for c in fs.list(&td)? {
        if c == "." || c == ".." || (s == Store::Index && eq(ci, &c, INDEX)) {
            continue;
        }
        let p = join(&td, &c);
        if s == Store::Attrs {
            strip(fs, &p); // the keys leave the attribute index with the object
        }
        delete_tree(fs, &p)?;
        n += 1;
    }
    if s == Store::Index {
        fs.write_file(&index_path(home), b"")?;
    }
    Ok(n)
}

/// FIXTURESAFE (LEDGER SR10275): delete ONLY the named items from the Trash of `home` — the items a caller put there
/// itself, by the names the Trash gave them — and leave every other item (and, on the index store, every other index
/// line) as it was. [`empty`] deletes everything; this is the one way a fixture exercises a delete-from-the-Trash on
/// the person's own Trash. A name not in the listing is skipped. Returns how many items were deleted.
pub fn purge(fs: &mut impl TrashFs, home: &str, names: &[String]) -> Result<usize, String> {
    let td = trash_dir(home);
    let s = store(fs, home)?;
    let ci = fs.case_insensitive();
    let mut es = entries(fs, home)?;
    let mut n = 0usize;
    for name in names {
        let Some(i) = es.iter().position(|e| eq(ci, &e.name, name)) else { continue };
        let p = join(&td, &es[i].name);
        if s == Store::Attrs {
            strip(fs, &p);
        }
        delete_tree(fs, &p)?;
        es.remove(i);
        n += 1;
    }
    if s == Store::Index && n > 0 {
        fs.write_file(&index_path(home), render_index(&es).as_bytes())?;
    }
    Ok(n)
}
