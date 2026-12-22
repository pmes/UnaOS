// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Matrix — shared-core (TRASHCORE B449: trash_core is the one Trash; handlers/matrix/src/trash.rs is its other I/O)
//!
//! TRASH (R75) — a desktop Trash. `/home/<user>/.Trash/` is created on first use through the mount
//! table under the user's namespace (DIRNS); `trash` MOVES an entry there with the same `rename`
//! the shell's `mv` uses (LFNMV2). Quarry's menu, the Dock's Trash tile (DOCK2), the Trash query
//! folder (QUERYFOLDER) and the shell's `trash` verb call these same bodies.
//!
//! TRASHCORE (B449, ARCHREVIEW F5, R79): every Trash RULE lives in `trash_core`
//! (`unaos/libs/fs/trash_core`), the `no_std` core Matrix's `VaultTrash` links too — what a trashed
//! object is (TRASHTIME B308: `una:trash-origin`/`una:trash-time`/`una:trash-by` on a volume with
//! object ids, found by `TRASH_QUERY` scoped to the Trash, restored by id; the FAT `.Trash/.index`
//! fallback), the store choice, refusals, collision names (TESTFIX3's 8.3 form), restore and empty.
//! This file is only the core's I/O over the [`MountTable`] ([`Mt`]), the session user, the clock,
//! the shell verb and the `tests trash` fixture.
//!
//! Each op prints `[trash] store=attrs|index op=trash|restore|empty path= ok= reason= core=trash_core`.

use crate::fs::vfs::{AttrValue, MountTable, NodeKind, KERNEL_PRINCIPAL};
use alloc::string::String;
use alloc::vec::Vec;
use trash_core::{Attr, Ctx, Node, TrashFs, ATTR_KEY_TRASH_ORIGIN, INDEX, TRASH_QUERY};
pub use trash_core::{Entry, Store};

const P: &str = KERNEL_PRINCIPAL;
/// The kernel stack bounds how deep `empty` descends.
const MAX_TREE_DEPTH: usize = 6;

fn mt() -> MountTable {
    crate::shell::vfs_mount_table()
}

fn err_s(e: crate::fs::vfs::VfsError) -> String {
    alloc::format!("{:?}", e)
}

fn session_user() -> Option<String> {
    #[cfg(all(target_arch = "x86_64", feature = "login"))]
    {
        let mut b = [0u8; 32];
        let n = crate::arch::x86_64::syscall::session_name(&mut b)?;
        return core::str::from_utf8(&b[..n]).ok().map(String::from);
    }
    #[allow(unreachable_code)]
    None
}

/// `/home/<user>` (or `/home` with no session).
pub fn home_base() -> String {
    match session_user() {
        Some(u) => alloc::format!("/home/{}", u),
        None => String::from("/home"),
    }
}

/// The Trash folder path.
pub fn trash_dir() -> String {
    trash_core::trash_dir(&home_base())
}

use trash_core::{join, leaf, parent};

/// `trash_core`'s I/O seam over the kernel mount table (FAT and UnaFS homes alike).
pub struct Mt(pub MountTable);

impl Mt {
    fn read_all(&self, p: &str) -> Vec<u8> {
        let mut out = Vec::new();
        let mut off = 0u64;
        if let Ok(c) = self.0.read(p, 0, ONE_READ) { if c.len() < ONE_READ { return c; } off = c.len() as u64; out = c; } // FATREPLACE (SR10253): the index in ONE read (one call is whole-old or whole-new against a replace); past 1 MiB the old loop
        while let Ok(c) = self.0.read(p, off, 16 * 1024) {
            if c.is_empty() {
                break;
            }
            off += c.len() as u64;
            out.extend_from_slice(&c);
        }
        out
    }
}

impl TrashFs for Mt {
    fn stat(&mut self, path: &str) -> Option<Node> {
        self.0.stat(path).ok().map(|st| Node { dir: matches!(st.kind, NodeKind::Dir), id: st.id })
    }
    fn mkdir(&mut self, path: &str) -> Result<(), String> {
        self.0.create(path, NodeKind::Dir, P).map(|_| ()).map_err(err_s)
    }
    fn rename(&mut self, src: &str, dst: &str) -> Result<(), String> {
        let before = crate::fs::fat::sector_write_count();
        let r = self.0.rename(src, dst, P);
        if crate::fs::fat::is_long_name(leaf(dst)) {
            serial_println!("[fs] mv {} -> {} lfn=1 ok={} sectors_written={}", src, dst, r.is_ok(), crate::fs::fat::sector_write_count().wrapping_sub(before));
        }
        r.map_err(err_s)
    }
    fn set_attr(&mut self, path: &str, key: &str, v: Attr) -> Result<(), String> {
        let v = match v {
            Attr::Str(s) => AttrValue::Str(s),
            Attr::Int(i) => AttrValue::Int(i),
        };
        self.0.set_attr(path, key, v, P).map_err(err_s)
    }
    fn get_attr(&mut self, path: &str, key: &str) -> Option<Attr> {
        match self.0.get_attr(path, key, P) {
            Ok(AttrValue::Str(s)) => Some(Attr::Str(s)),
            Ok(AttrValue::Int(i)) => Some(Attr::Int(i)),
            _ => None,
        }
    }
    fn remove_attr(&mut self, path: &str, key: &str) {
        let _ = self.0.remove_attr(path, key, P);
    }
    fn query(&mut self, q: &str) -> Vec<(u64, String)> {
        self.0.query(q, P).unwrap_or_default()
    }
    fn list(&mut self, dir: &str) -> Result<Vec<String>, String> {
        Ok(self.0.read_dir(dir).map_err(err_s)?.into_iter().map(|e| e.name).collect())
    }
    fn unlink(&mut self, path: &str) -> Result<(), String> {
        self.0.unlink(path, P).map_err(err_s)
    }
    fn rmdir(&mut self, path: &str) -> Result<(), String> {
        self.0.remove_dir(path, P).map_err(err_s)
    }
    fn read_file(&mut self, path: &str) -> Option<Vec<u8>> {
        self.0.stat(path).ok()?;
        Some(self.read_all(path))
    }
    fn write_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        write_whole(&self.0, path, bytes).map(|_| ()) // FATREPLACE (SR10253): the index by the whole-file replace where the volume has it (file tail); VFSPUTONE (B964) `put_file` otherwise
    }
    fn append_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        let off = match self.0.stat(path) {
            Ok(st) => st.size,
            Err(_) => {
                self.0.create(path, NodeKind::File, P).map_err(err_s)?;
                0
            }
        };
        self.0.write_all_at(path, off, bytes, P).map(|_| ()).map_err(err_s) // VFSPUTREST (rmbp-ledger B969): the append completes or says `short-write`
    }
    fn case_insensitive(&self) -> bool {
        true // FAT homes fold case; the kernel has always compared Trash names without it
    }
    fn short_names(&self, leaf: &str) -> bool {
        !crate::fs::fat::is_long_name(leaf) // TESTFIX3: keep a collision name 8.3 when the leaf is
    }
    fn max_depth(&self) -> usize {
        MAX_TREE_DEPTH
    }
}

/// THE one choice (TRASHTIME, now `trash_core::store`): attributes where the home volume gives
/// objects an identity, else the `.index` fallback.
pub fn store() -> Store {
    trash_core::store(&mut Mt(mt()), &home_base())
}

fn log(op: &str, path: &str, r: &Result<(), String>) {
    let s = store().name();
    match r {
        Ok(()) => serial_println!("[trash] store={} op={} path={} ok=1 reason=- core=trash_core", s, op, path),
        Err(e) => serial_println!("[trash] store={} op={} path={} ok=0 reason={} core=trash_core", s, op, path, e),
    }
}

/// What the Trash holds. Empty when there is nothing.
pub fn entries() -> Vec<Entry> {
    trash_core::entries(&mut Mt(mt()), &home_base())
}

/// How many items the Trash holds.
pub fn count() -> usize {
    entries().len()
}

/// Move `path` into the Trash. Returns the trashed name.
pub fn trash(path: &str) -> Result<String, String> {
    trash_at(&home_base(), path)
}

/// FIXTURESAFE (SR10275): [`trash`] into the Trash of `home` (the session home for every caller but the `tests
/// trash` fixture, which works in a home of its own inside its own folder).
fn trash_at(home: &str, path: &str) -> Result<String, String> {
    let user = session_user().unwrap_or_else(|| String::from(KERNEL_PRINCIPAL));
    let cx = Ctx { home, user: &user, now: crate::clock::unix_now().unwrap_or(0) };
    let r = trash_core::trash(&mut Mt(mt()), &cx, path);
    log("trash", path, &r.clone().map(|_| ())); TRASH_GEN.fetch_add(1, core::sync::atomic::Ordering::Relaxed); // HIDSTALL (B485): the Dock reads the Trash on this change, not on a clock
    r
}

/// Move the trashed `name` back to its original path.
pub fn restore(name: &str) -> Result<String, String> {
    restore_at(&home_base(), name)
}

/// FIXTURESAFE (SR10275): [`restore`] out of the Trash of `home`.
fn restore_at(home: &str, name: &str) -> Result<String, String> {
    let r = trash_core::restore(&mut Mt(mt()), home, name);
    log("restore", name, &r.clone().map(|_| ())); TRASH_GEN.fetch_add(1, core::sync::atomic::Ordering::Relaxed); // HIDSTALL (B485): the Dock reads the Trash on this change, not on a clock
    r
}

/// Unlink everything in the Trash. Returns how many items were emptied.
pub fn empty() -> Result<usize, String> {
    empty_at(&home_base())
}

/// FIXTURESAFE (SR10275): [`empty`] on the Trash of `home`. The fixture calls it only on the Trash inside its own
/// folder, never on the person's.
fn empty_at(home: &str) -> Result<usize, String> {
    let td = trash_core::trash_dir(home);
    let r = trash_core::empty(&mut Mt(mt()), home);
    log("empty", &td, &r.clone().map(|_| ())); TRASH_GEN.fetch_add(1, core::sync::atomic::Ordering::Relaxed); // HIDSTALL (B485): the Dock reads the Trash on this change, not on a clock
    r
}

/// The shell verb: `trash <path>` · `trash ls` (or `list`) · `trash restore <name>` · `trash empty`.
pub fn shell_verb(args: &[&str], console: &mut crate::console::Console) {
    match args.first().copied() {
        None => console.println("usage: trash <path> | trash ls | trash restore <name> | trash empty"),
        Some("ls") | Some("list") => {
            let es = entries();
            for e in &es {
                console.println(&alloc::format!("{}  <- {}  @{}", e.name, e.orig, e.when));
            }
            console.println(&alloc::format!("{} item(s) in {} (store={})", es.len(), trash_dir(), store().name()));
        }
        Some("restore") => match args.get(1) {
            Some(n) => match restore(n) {
                Ok(p) => console.println(&alloc::format!("restored {}", p)),
                Err(e) => console.println(&alloc::format!("trash: restore refused ({})", e)),
            },
            None => console.println("usage: trash restore <name>"),
        },
        Some("empty") => match empty() {
            Ok(n) => console.println(&alloc::format!("emptied {} item(s)", n)),
            Err(e) => console.println(&alloc::format!("trash: empty failed ({})", e)),
        },
        Some(p) => {
            let full = if p.starts_with('/') { String::from(p) } else { join(&home_base(), p) };
            match trash(&full) {
                Ok(n) => console.println(&alloc::format!("trashed {} as {}", full, n)),
                Err(e) => console.println(&alloc::format!("trash: refused ({})", e)),
            }
        }
    }
}

/// TRASHRM (rmbp-ledger B692, R130: nothing the user did not ask for is destroyed): Midden's `rm` / `rmdir`
/// without `-P`. Each target (absolute, globs already expanded by the shell arm) MOVES to the Trash through
/// [`trash`] — the same body Quarry's Delete calls (`video/quarry/ops.rs` `do_trash`), so both rings' deletes
/// land in one listing and `trash restore <name>` puts each back at its path. The shell's refusals keep their
/// errno shape: absent `-ENOENT` (quiet under `-f`), a directory without `-r` `-EISDIR`, `rmdir` of a file
/// `-ENOTDIR` and of a non-empty folder `-ENOTEMPTY`. A path trash_core refuses (outside the home, the home
/// itself, already in the Trash) is NOT deleted: the line says why and names `rm -P`, the one immediate delete.
/// Returns how many targets went to the Trash.
pub fn rm_to_trash(console: &mut crate::console::Console, verb: &str, paths: &[String], recursive: bool, force: bool, dir_only: bool) -> usize {
    let t = mt();
    let mut moved = 0usize;
    for p in paths {
        let st = match t.stat(p) {
            Ok(st) => st,
            Err(_) => {
                if !force {
                    console.println(&alloc::format!("{}: {}: not found (-ENOENT)", verb, p));
                }
                continue;
            }
        };
        let dir = matches!(st.kind, NodeKind::Dir);
        if p == "/" {
            console.println(&alloc::format!("{}: /: cannot remove the root directory (-EBUSY)", verb));
            continue;
        }
        if dir_only && !dir {
            console.println(&alloc::format!("{}: {}: not a directory (-ENOTDIR)", verb, p));
            continue;
        }
        if dir_only && t.read_dir(p).map(|v| v.iter().any(|e| e.name != "." && e.name != "..")).unwrap_or(false) {
            console.println(&alloc::format!("{}: {}: directory not empty (-ENOTEMPTY)", verb, p));
            continue;
        }
        if !dir_only && dir && !recursive {
            console.println(&alloc::format!("{}: {}: is a directory (-EISDIR; `rm -r` moves the tree to the Trash)", verb, p));
            continue;
        }
        match trash(p) {
            Ok(n) => {
                moved += 1;
                console.println(&alloc::format!("{}: moved {} to the Trash as {} (`trash restore {}` puts it back)", verb, p, n, n));
            }
            Err(e) => console.println(&alloc::format!("{}: {}: not deleted ({}); `{} -P {}` deletes it now", verb, p, e, verb, p)),
        }
    }
    moved
}

/// TRASHRM (B692): `:: TRASH: quarry=1 midden=1 listed=2 restored=2 paths=ok now_flag=destroyed -> PASS ::` — one
/// scratch file deleted through Quarry's Delete body ([`trash`]), one through Midden's `rm` body ([`rm_to_trash`]);
/// both must appear in ONE listing ([`entries`]) with their original paths, both restore to those paths with their
/// bytes, and a third file given to `rm -P`'s body (`shell::fs_rm`, the arm's immediate delete) is gone from its
/// folder AND absent from the Trash. Runs after the TRASH legs above, on the same home.
///
/// FIXTURESAFE (SR10275): the three files are made inside the fixture's own fresh folder `<home>/RMFX`
/// ([`crate::fs::fixture::Fx`]); a taken name SKIPs. The person's Trash is never emptied: the two files go into it and
/// come back out by the names the Trash gave them (items already there before the fixture are never looked at), and
/// "nothing left" means none of the fixture's own items is left.
fn rm_selftest(plant: Plant) {
    let t = mt();
    let base = home_base();
    let mut fx = match crate::fs::fixture::Fx::open(&t, &base, "RMFX") {
        Ok(f) => f,
        Err(why) => {
            let (planted, item) = plant_end(&t, &base, plant); // laid before the TRASH legs: read back here too
            let word = if planted == "LOST" || item == "LOST" { "FAIL" } else { "SKIP" };
            serial_println!(":: TRASH: quarry=0 midden=0 listed=0 restored=0 paths=- now_flag=- -> {} reason={} :: planted={} trash_item={} ::", word, why, planted, item);
            return;
        }
    };
    let q = fx.at("QRMFX.TXT");
    let m = fx.at("MRMFX.TXT");
    let now = fx.at("NOWFX.TXT");
    for p in [&q, &m, &now] {
        let _ = fx.file_at(&t, p, p.as_bytes());
    }
    let before: Vec<String> = entries().into_iter().map(|e| e.name).collect();
    let mut c = crate::console::Console::new();
    let quarry = trash(&q).is_ok() as u32; // Quarry's Delete: `ops::do_trash` -> `fs::trash::trash(&path)`
    let midden = rm_to_trash(&mut c, "rm", &[m.clone()], false, false, false) as u32; // Midden's `rm` arm without -P
    let names: Vec<String> = entries().into_iter().filter(|e| (e.orig == q || e.orig == m) && !before.contains(&e.name)).map(|e| e.name).collect();
    let in_list = names.len();
    let restored = names.iter().filter(|n| restore(n).is_ok()).count();
    let back = |p: &str| t.read(p, 0, 256).map(|b| b == p.as_bytes()).unwrap_or(false);
    let paths_ok = back(&q) && back(&m) && !entries().iter().any(|e| names.contains(&e.name));
    crate::shell::fs_rm(&mut c, &now, false); // `rm -P` / `rm --now`: the arm's immediate delete
    let destroyed = t.stat(&now).is_err() && !entries().iter().any(|e| e.orig == now) && !listed(&t, &trash_dir(), "NOWFX.TXT");
    fx.forget(&now);
    let left_in_trash: Vec<String> = entries().into_iter().filter(|e| names.contains(&e.name)).map(|e| e.name).collect();
    if !left_in_trash.is_empty() {
        serial_println!("[trash] the fixture's own items left in the Trash: {:?} (the person's items were not touched)", left_in_trash);
    }
    let _ = fx.close(&t);
    let (planted, item) = plant_end(&t, &base, plant);
    let pass = quarry == 1 && midden == 1 && in_list == 2 && restored == 2 && paths_ok && destroyed && planted != "LOST" && item != "LOST";
    // a plant that could not be laid tested nothing about the person's files: never a PASS
    let word = if !pass { "FAIL" } else if planted == "unlaid" || item == "unlaid" { "SKIP reason=plant-not-laid" } else { "PASS" };
    serial_println!(
        ":: TRASH: quarry={} midden={} listed={} restored={} paths={} now_flag={} -> {} :: planted={} trash_item={} ::",
        quarry, midden, in_list, restored, if paths_ok { "ok" } else { "moved" }, if destroyed { "destroyed" } else { "kept" }, word, planted, item
    );
}

fn listed(t: &MountTable, dir: &str, name: &str) -> bool {
    t.read_dir(dir).map(|v| v.iter().any(|e| e.name.eq_ignore_ascii_case(name))).unwrap_or(false)
}

/// `:: TRASH: store=<attrs|index> trashed= restored= emptied= query_ok= -> PASS ::` — create a
/// scratch file under home, trash it, (attrs: rename it inside the Trash,) restore it, trash it
/// again, empty; the listing and the store (the query by inode id, or the `.index`) are verified at
/// each step. Runs the UNAFSTIME fixture first (same home, same registration).
///
/// FIXTURESAFE (SR10275): every leg runs in a home of the fixture's own, the fresh folder `<home>/TRASHFX`
/// ([`crate::fs::fixture::Fx`]; a taken name SKIPs), so the Trash it fills, renames inside and EMPTIES is
/// `<home>/TRASHFX/.Trash`, which it made. The person's Trash is never emptied, read or written by these legs. The
/// store is the same one the person's home gets: it is chosen by the volume (object ids or not), and the folder is on
/// the home's volume.
pub fn selftest() {
    let t = mt();
    let base = home_base();
    if t.stat(&base).is_err() && t.create(&base, NodeKind::Dir, P).is_err() {
        serial_println!(":: TRASH: base={} reason=no-home -> SKIP ::", base);
        return;
    }
    // FIXTURESAFE (SR10275): the person's stand-ins, laid before the FIRST leg of any kind and read back after the last
    // (`rm_selftest`), so an empty() of the session home's Trash anywhere below reads `trash_item=LOST` -> FAIL.
    let plant = plant_begin(&t, &base);
    crate::fs::unafstime::selftest(&base);
    let mut fx = match crate::fs::fixture::Fx::open(&t, &base, "TRASHFX") {
        Ok(f) => f,
        Err(why) => {
            serial_println!(":: TRASH: base={} -> SKIP reason={} ::", base, why);
            rm_selftest(plant);
            return;
        }
    };
    let home = String::from(fx.dir());
    let s = trash_core::store(&mut Mt(mt()), &home);
    let td = trash_core::trash_dir(&home);
    let ix = trash_core::join(&td, INDEX);
    let ents = || trash_core::entries(&mut Mt(mt()), &home);
    let name = "TRASHFX.TXT";
    let moved = "TRASHFX2.TXT";
    let path = join(&home, name);
    let _ = fx.file_at(&t, &path, b"trash me");
    // the Trash the core makes inside the fixture's folder, and its index, are the fixture's own (made below)
    fx.own(&td, true);
    fx.own(&ix, false);
    let id0 = t.stat(&path).ok().and_then(|st| st.id);
    let (mut trashed, mut restored, mut emptied, mut query_ok) = (0u32, 0u32, 0u32, 0u32);
    // trash
    let mut tn = trash_at(&home, &path);
    if let Ok(n) = &tn {
        let es = ents();
        let shape = !listed(&t, &home, name) && listed(&t, &td, n) && es.len() == 1 && es[0].orig == path && es[0].name == *n;
        let store_ok = match s {
            // found by the query, as the SAME object, and no index file written
            Store::Attrs => es.first().and_then(|e| e.id) == id0 && id0.is_some() && t.stat(&ix).is_err(),
            Store::Index => true,
        };
        if shape && store_ok {
            trashed += 1;
            query_ok += 1;
        }
    }
    // attrs: a rename INSIDE the Trash keeps the object restorable (identity, not name)
    if s == Store::Attrs {
        if let Ok(n) = &tn {
            let ok = t.rename(&join(&td, n), &join(&td, moved), P).is_ok()
                && ents().iter().any(|e| e.name.eq_ignore_ascii_case(moved) && e.id == id0);
            if ok {
                tn = Ok(String::from(moved));
            } else {
                query_ok = 0;
            }
        }
    }
    // restore
    if let Ok(n) = &tn {
        let rs = restore_at(&home, n);
        let back = rs.is_ok() && listed(&t, &home, name) && !listed(&t, &td, n) && ents().is_empty() && t.read(&path, 0, 16).map(|b| b == b"trash me").unwrap_or(false);
        let same = match s {
            Store::Attrs => t.stat(&path).ok().and_then(|st| st.id) == id0 && t.get_attr(&path, ATTR_KEY_TRASH_ORIGIN, P).is_err(),
            Store::Index => true,
        };
        if back && same {
            restored += 1;
        }
    }
    // trash again, then empty (the fixture's own Trash)
    let tn2 = trash_at(&home, &path);
    if tn2.is_ok() && ents().len() == 1 {
        trashed += 1;
    }
    let em = empty_at(&home);
    if let (Ok(n), Ok(n2)) = (&em, &tn2) {
        if *n == 1 && !listed(&t, &td, n2) && !listed(&t, &home, name) && ents().is_empty() {
            emptied += 1;
            query_ok += 1;
        }
    }
    // a collision gets ~1
    let _ = fx.file_at(&t, &path, b"");
    let c1 = trash_at(&home, &path);
    let _ = fx.file_at(&t, &path, b"");
    let c2 = trash_at(&home, &path);
    let coll = matches!((&c1, &c2), (Ok(a), Ok(b)) if a != b && b.contains("~1")); // TESTFIX3: `TRASHF~1.TXT` on FAT
    let _ = empty_at(&home);
    let none_left = match s {
        Store::Attrs => !t.query(TRASH_QUERY, P).unwrap_or_default().iter().any(|(_, p)| parent(p).eq_ignore_ascii_case(&td)),
        Store::Index => ents().is_empty(),
    };
    if none_left {
        query_ok += 1;
    }
    let _ = fx.close(&t);
    let pass = trashed == 2 && restored == 1 && emptied == 1 && query_ok == 3 && coll;
    serial_println!(
        ":: TRASH: store={} trashed={} restored={} emptied={} query_ok={} -> {} ::",
        s.name(), trashed, restored, emptied, query_ok, if pass { "PASS" } else { "FAIL" }
    );
    rm_selftest(plant); // TRASHRM (B692): Quarry's and Midden's deletes in one listing, both restored, `rm -P` destroys
}

// ── HIDSTALL (rmbp-ledger B485): the Trash's change generation ───────────────────────────────────────────────────────
//
// Flight 26: the Dock re-read the Trash every 2 s (`fs::trash::count()`, a query over the volume), and on a UnaFS home
// every UnaFS transaction is IRQ-masked — 49 ms of no HID pass on the service core every 2 s. The Dock now reads the
// Trash when this generation moves: bumped by every trash / restore / empty here (Quarry, Facet, the Dock, the shell
// verb all come through these bodies), and folded with the session's home so a login reads it once.

static TRASH_GEN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// The Trash's change generation: the op count in the high half, the session home's FNV-1a in the low half.
pub fn generation() -> u64 {
    let mut h: u32 = 0x811c_9dc5;
    for b in home_base().bytes() {
        h = (h ^ b as u32).wrapping_mul(0x0100_0193);
    }
    ((TRASH_GEN.load(core::sync::atomic::Ordering::Relaxed) as u64) << 32) | h as u64
}

// ── TRASHBATCHDOCK (rmbp-ledger B762): what the Trash holds in bytes, and the counted empty ──────────────────────────
// Appended at the file's tail (nothing above moves). The dock's off-pump read asks [`usage`] for its confirm's words;
// its Empty Trash runs [`empty_counted`], the one `[trash] emptied` line. The shell verb and the fixtures keep `empty`.

/// The bytes of the tree at `p` (a file's size; a folder walked to the depth `empty` descends to).
fn tree_bytes(t: &MountTable, p: &str, depth: usize) -> u64 {
    let Ok(st) = t.stat(p) else { return 0 };
    if !matches!(st.kind, NodeKind::Dir) {
        return st.size;
    }
    if depth >= MAX_TREE_DEPTH {
        return 0;
    }
    t.read_dir(p).map(|v| v.iter().filter(|e| e.name != "." && e.name != "..").map(|e| tree_bytes(t, &join(p, &e.name), depth + 1)).sum()).unwrap_or(0)
}

/// What the Trash holds: `(items, bytes)` — trash_core's listing, each entry's tree measured where it lies.
pub fn usage() -> (usize, u64) {
    let t = mt();
    let td = trash_dir();
    let es = entries();
    let bytes = es.iter().map(|e| tree_bytes(&t, &join(&td, &e.name), 0)).sum();
    (es.len(), bytes)
}

/// Empty the Trash through [`empty`] and say it on ONE line: `[trash] emptied items=<n> bytes=<n> ms=<n>`.
/// Returns `(items, bytes, ms)`.
pub fn empty_counted() -> Result<(usize, u64, u64), String> {
    let t0 = crate::arch::ms();
    let (_, bytes) = usage();
    let n = empty()?;
    let ms = crate::arch::ms().saturating_sub(t0);
    serial_println!("[trash] emptied items={} bytes={} ms={}", n, bytes, ms);
    Ok((n, bytes, ms))
}

// ── FATREPLACE (LEDGER SR10253, BP-storage-14) — TAIL-APPENDED ──────────────────────────────────────────────────────

/// The index's one-call read size.
const ONE_READ: usize = 1 << 20;

/// `bytes` as the whole of `path` by `MountTable::replace`: on FAT an existing file by the chain swap, an absent
/// 8.3 name by the core's create (the next reader gets the old index or the new one, or no index or the new one,
/// whole). A long name absent (the `.index` itself), a volume without the verb (UnaFS today, a removable stick)
/// or a file past the swap's cap answers Kept(Unsupported) / Kept(NoSuchPath) and goes to `put_file`
/// (create-then-write, as before: NOT atomic, a cut can leave it empty or cut).
/// `Ok("replace")` / `Ok("put")` names which road ran. Kept for another reason → that error (nothing changed);
/// Unsure → the error `unsure:<why>` and NEVER a fallback write (a late publish could revert one).
pub(crate) fn write_whole(mt: &MountTable, path: &str, bytes: &[u8]) -> Result<&'static str, String> {
    use crate::fs::vfs::{ReplaceOpts, ReplaceOutcome, VfsError};
    match mt.replace(path, bytes, P, ReplaceOpts::default()).outcome {
        ReplaceOutcome::Replaced => Ok("replace"),
        ReplaceOutcome::Kept(VfsError::Unsupported) | ReplaceOutcome::Kept(VfsError::NoSuchPath) => mt.put_file(path, bytes, P).map(|_| "put").map_err(err_s),
        ReplaceOutcome::Kept(e) => Err(err_s(e)),
        ReplaceOutcome::Unsure(w) => Err(alloc::format!("unsure:{}", w)),
    }
}

// ── FIXTURESAFE (LEDGER SR10275) — TAIL-APPENDED ─────────────────────────────────────────────────────────────────────

/// [`empty_counted`] for ONLY the named items (`trash_core::purge`): the Dock's Empty Trash fixture deletes the items it
/// trashed itself, by the names the Trash gave them, and nothing the person put there. Same one line, same answer
/// shape: `(items, bytes, ms)`.
pub fn purge_counted(names: &[String]) -> Result<(usize, u64, u64), String> {
    let t0 = crate::arch::ms();
    let t = mt();
    let td = trash_dir();
    let bytes = names.iter().map(|n| tree_bytes(&t, &join(&td, n), 0)).sum();
    let r = trash_core::purge(&mut Mt(mt()), &home_base(), names);
    log("purge", &td, &r.clone().map(|_| ())); TRASH_GEN.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    let n = r?;
    let ms = crate::arch::ms().saturating_sub(t0);
    serial_println!("[trash] emptied items={} bytes={} ms={}", n, bytes, ms);
    Ok((n, bytes, ms))
}

// ── FIXTURESAFE (LEDGER SR10275) — TRASHRM's planted-file leg — TAIL-APPENDED ────────────────────────────────────────
// The old fixture unlinked `<home>/QRMFX.TXT` and emptied the person's Trash before it ran. This leg stands in for the
// person: a file at that old fixed name and an item already in the Trash, both laid before the first TRASH leg and read back
// after the last TRASHRM leg. `planted=` / `trash_item=`: `kept`, `LOST` (the verdict is then FAIL) or `unlaid` (could not
// be laid: the verdict is a SKIP). The other Trash fixtures (TRASHTOAST, UNDOMOVE) run outside its span.
// Everything it lays is its own (an exclusive create); a QRMFX.TXT the person has is not touched, and is itself the plant.

const PLANT_LEAF: &str = "QRMFX.TXT";
const PLANT_BODY: &[u8] = b"FIXTURESAFE: a file of the person's at a fixture's old fixed name\n";

struct Plant {
    fx: crate::fs::fixture::Fx,              // `<home>/QRMFX.TXT`, recorded only when this run made it
    body: Option<Vec<u8>>,                   // the bytes there before the legs
    item: Option<(crate::fs::fixture::Fx, String, String)>, // the folder the Trash item came from, its Trash name, its path
}

fn plant_begin(t: &MountTable, base: &str) -> Plant {
    let mut fx = crate::fs::fixture::Fx::names_in(base, KERNEL_PRINCIPAL);
    let path = fx.at(PLANT_LEAF);
    if !crate::fs::fixture::taken(t, &path) {
        let _ = fx.file_at(t, &path, PLANT_BODY);
    }
    let body = t.read(&path, 0, 4096).ok();
    let item = crate::fs::fixture::Fx::open(t, base, "RMPLANT").ok().and_then(|mut f| {
        let p = f.at("KEEP.TXT");
        let laid = if f.file_at(t, &p, PLANT_BODY) { trash(&p).ok() } else { None }; // the name THIS trash gave it
        match laid {
            Some(name) => Some((f, name, p)),
            None => {
                let _ = f.close(t);
                None
            }
        }
    });
    Plant { fx, body, item }
}

fn plant_end(t: &MountTable, base: &str, plant: Plant) -> (&'static str, &'static str) {
    let path = crate::fs::fixture::join(base, PLANT_LEAF);
    let planted = match &plant.body {
        None => "unlaid",
        Some(b) if t.read(&path, 0, 4096).is_ok_and(|now| now == *b) => "kept",
        Some(_) => "LOST",
    };
    let _ = plant.fx.close(t);
    let item = match plant.item {
        None => "unlaid",
        Some((f, name, p)) => {
            let there = entries().iter().any(|e| e.name == name && e.orig == p);
            let ok = there && restore(&name).is_ok() && t.read(&p, 0, 4096).is_ok_and(|now| now == PLANT_BODY);
            let _ = f.close(t);
            if ok { "kept" } else { "LOST" }
        }
    };
    (planted, item)
}
