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

fn index_path() -> String {
    trash_core::join(&trash_dir(), INDEX)
}

use trash_core::{join, leaf, parent};

/// `trash_core`'s I/O seam over the kernel mount table (FAT and UnaFS homes alike).
pub struct Mt(pub MountTable);

impl TrashFs for Mt {
    fn stat(&mut self, path: &str) -> Result<Option<Node>, String> {
        match self.0.stat(path) {
            Ok(st) => Ok(Some(Node { dir: matches!(st.kind, NodeKind::Dir), id: st.id })),
            Err(crate::fs::vfs::VfsError::NoSuchPath | crate::fs::vfs::VfsError::NoSuchVolume) => Ok(None),
            Err(e) => Err(err_s(e)), // BUSYLEFT (SR10242): unreadable is never "absent"
        }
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
    fn get_attr(&mut self, path: &str, key: &str) -> Result<Option<Attr>, String> {
        match self.0.get_attr(path, key, P) {
            Ok(AttrValue::Str(s)) => Ok(Some(Attr::Str(s))),
            Ok(AttrValue::Int(i)) => Ok(Some(Attr::Int(i))),
            Ok(_) => Ok(None), // a value of another type is not a Trash record
            Err(crate::fs::vfs::VfsError::Backend("no-attr") | crate::fs::vfs::VfsError::Unsupported | crate::fs::vfs::VfsError::NoSuchPath) => Ok(None),
            Err(e) => Err(err_s(e)), // BUSYLEFT (SR10242): an unreadable row is never "no row"
        }
    }
    fn remove_attr(&mut self, path: &str, key: &str) {
        let _ = self.0.remove_attr(path, key, P);
    }
    fn query(&mut self, q: &str) -> Result<Vec<(u64, String)>, String> {
        self.0.query(q, P).map_err(err_s) // BUSYLEFT (SR10242): a failed query is never an empty Trash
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
    /// The whole file in memory (the trait's plain read; the index itself is read by [`read_pieces`](Self::read_pieces)).
    fn read_file(&mut self, path: &str) -> Result<Option<Vec<u8>>, String> {
        match self.0.read_whole(path, WHOLE_MAX) {
            Ok(b) => Ok(Some(b)),
            Err(crate::fs::vfs::VfsError::NoSuchPath) => Ok(None),
            Err(e) => Err(err_s(e)),
        }
    }
    /// READSIDE10 (SR10256): the index in pieces (file tail). An error is said here and carried up: never "no index".
    fn read_pieces(&mut self, path: &str, each: &mut dyn FnMut(Option<&[u8]>)) -> Result<bool, String> {
        read_in_pieces(&self.0, path, each).map_err(|e| {
            serial_println!("[trash] index unreadable path={} reason={:?} (no index write this call)", path, e);
            err_s(e)
        })
    }
    fn write_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        write_whole(&self.0, path, bytes).map(|_| ()) // FATREPLACE (SR10253): the index by the whole-file replace where the volume has it (file tail); VFSPUTONE (B964) `put_file` otherwise. READSIDE (SR10244): a failure says what became of the old index
    }
    fn append_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        let off = match self.0.stat(path) {
            Ok(st) => st.size,
            Err(crate::fs::vfs::VfsError::NoSuchPath) => { // READSIDEFIX (SR10249, F3): only a true absence creates
                self.0.create(path, NodeKind::File, P).map_err(err_s)?;
                0
            }
            Err(e) => return Err(err_s(e)), // an unreadable stat is the error, never "absent"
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
/// BUSYLEFT (SR10242): a home that cannot be stat'ed is `Err`, never the index store.
pub fn store() -> Result<Store, String> {
    trash_core::store(&mut Mt(mt()), &home_base())
}

/// The store's word for a line on the wire or a column: `unreadable` when the home could not be stat'ed.
pub fn store_name() -> &'static str {
    match store() {
        Ok(s) => s.name(),
        Err(_) => "unreadable",
    }
}

fn log(op: &str, path: &str, r: &Result<(), String>) {
    let s = store_name();
    match r {
        Ok(()) => serial_println!("[trash] store={} op={} path={} ok=1 reason=- core=trash_core", s, op, path),
        Err(e) => serial_println!("[trash] store={} op={} path={} ok=0 reason={} core=trash_core", s, op, path, e),
    }
}

/// What the Trash holds, or why it could not be read (READSIDE10 SR10256: an unreadable Trash is never an empty one).
pub fn entries() -> Result<Vec<Entry>, String> {
    let _one = one_op(OP_READ_MS)?;
    trash_core::entries(&mut Mt(mt()), &home_base())
}

/// How many items the Trash holds, or why it could not be read.
pub fn count() -> Result<usize, String> {
    let _one = one_op(OP_READ_MS)?;
    trash_core::count(&mut Mt(mt()), &home_base())
}

/// The sentence for a person when the Trash could not be read (at most 56 characters: a card's line).
pub const UNREADABLE_WORDS: &str = "The Trash can't be read right now. Nothing was deleted.";
/// [`UNREADABLE_WORDS`] for a refused Empty, else the sentence for one that stopped part way.
pub fn empty_words(why: &str) -> &'static str {
    if trash_core::is_unreadable(why) { UNREADABLE_WORDS } else { "Some items in the Trash could not be deleted." }
}

/// Move `path` into the Trash. Returns the trashed name.
pub fn trash(path: &str) -> Result<String, String> {
    let home = home_base();
    let user = session_user().unwrap_or_else(|| String::from(KERNEL_PRINCIPAL));
    let cx = Ctx { home: &home, user: &user, now: crate::clock::unix_now().unwrap_or(0) };
    let r = one_op(OP_CHANGE_MS).and_then(|_one| trash_core::trash(&mut Mt(mt()), &cx, path));
    log("trash", path, &r.clone().map(|_| ())); TRASH_GEN.fetch_add(1, core::sync::atomic::Ordering::Relaxed); // HIDSTALL (B485): the Dock reads the Trash on this change, not on a clock
    r
}

/// Move the trashed `name` back to its original path.
pub fn restore(name: &str) -> Result<String, String> {
    let r = one_op(OP_CHANGE_MS).and_then(|_one| trash_core::restore(&mut Mt(mt()), &home_base(), name));
    log("restore", name, &r.clone().map(|_| ())); TRASH_GEN.fetch_add(1, core::sync::atomic::Ordering::Relaxed); // HIDSTALL (B485): the Dock reads the Trash on this change, not on a clock
    r
}

/// Unlink everything in the Trash. Returns how many items were emptied.
pub fn empty() -> Result<usize, String> {
    let td = trash_dir();
    let r = one_op(OP_CHANGE_MS).and_then(|_one| trash_core::empty(&mut Mt(mt()), &home_base()));
    log("empty", &td, &r.clone().map(|_| ())); TRASH_GEN.fetch_add(1, core::sync::atomic::Ordering::Relaxed); // HIDSTALL (B485): the Dock reads the Trash on this change, not on a clock
    r
}

/// The shell verb: `trash <path>` · `trash ls` (or `list`) · `trash restore <name>` · `trash empty`.
pub fn shell_verb(args: &[&str], console: &mut crate::console::Console) {
    match args.first().copied() {
        None => console.println("usage: trash <path> | trash ls | trash restore <name> | trash empty"),
        Some("ls") | Some("list") => {
            let es = match entries() {
                Ok(es) => es,
                Err(e) => return console.println(&alloc::format!("trash: {} ({})", UNREADABLE_WORDS, e)),
            };
            for e in &es {
                console.println(&alloc::format!("{}  <- {}  @{}", e.name, e.orig, e.when));
            }
            console.println(&alloc::format!("{} item(s) in {} (store={})", es.len(), trash_dir(), store_name()));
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
            Err(e) => console.println(&alloc::format!("trash: {} ({})", empty_words(&e), e)),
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
fn rm_selftest() {
    let t = mt();
    let base = home_base();
    let q = join(&base, "QRMFX.TXT");
    let m = join(&base, "MRMFX.TXT");
    let now = join(&base, "NOWFX.TXT");
    let _ = empty();
    for p in [&q, &m, &now] {
        if t.stat(p).is_ok() {
            let _ = t.unlink(p, P);
        }
        let _ = t.create(p, NodeKind::File, P).and_then(|_| t.write(p, 0, p.as_bytes(), P));
    }
    let mut c = crate::console::Console::new();
    let quarry = trash(&q).is_ok() as u32; // Quarry's Delete: `ops::do_trash` -> `fs::trash::trash(&path)`
    let midden = rm_to_trash(&mut c, "rm", &[m.clone()], false, false, false) as u32; // Midden's `rm` arm without -P
    let names: Vec<String> = entries().unwrap_or_default().into_iter().filter(|e| e.orig == q || e.orig == m).map(|e| e.name).collect();
    let in_list = names.len();
    let restored = names.iter().filter(|n| restore(n).is_ok()).count();
    let back = |p: &str| t.read(p, 0, 256).map(|b| b == p.as_bytes()).unwrap_or(false);
    let paths_ok = back(&q) && back(&m) && count() == Ok(0);
    crate::shell::fs_rm(&mut c, &now, false); // `rm -P` / `rm --now`: the arm's immediate delete
    let destroyed = t.stat(&now).is_err() && entries().is_ok_and(|v| !v.iter().any(|e| e.orig == now)) && !listed(&t, &trash_dir(), "NOWFX.TXT");
    let _ = t.unlink(&q, P);
    let _ = t.unlink(&m, P);
    let pass = quarry == 1 && midden == 1 && in_list == 2 && restored == 2 && paths_ok && destroyed;
    serial_println!(
        ":: TRASH: quarry={} midden={} listed={} restored={} paths={} now_flag={} -> {} ::",
        quarry, midden, in_list, restored, if paths_ok { "ok" } else { "moved" }, if destroyed { "destroyed" } else { "kept" }, if pass { "PASS" } else { "FAIL" }
    );
}

fn listed(t: &MountTable, dir: &str, name: &str) -> bool {
    t.read_dir(dir).map(|v| v.iter().any(|e| e.name.eq_ignore_ascii_case(name))).unwrap_or(false)
}

/// `:: TRASH: store=<attrs|index> trashed= restored= emptied= query_ok= -> PASS ::` — create a
/// scratch file under home, trash it, (attrs: rename it inside the Trash,) restore it, trash it
/// again, empty; the listing and the store (the query by inode id, or the `.index`) are verified at
/// each step. Runs the UNAFSTIME fixture first (same home, same registration).
pub fn selftest() {
    let t = mt();
    let base = home_base();
    if t.stat(&base).is_err() && t.create(&base, NodeKind::Dir, P).is_err() {
        serial_println!(":: TRASH: base={} reason=no-home -> SKIP ::", base);
        return;
    }
    crate::fs::unafstime::selftest(&base);
    let s = match store() {
        Ok(s) => s,
        Err(e) => {
            serial_println!(":: TRASH: base={} reason=store-unreadable({}) -> SKIP ::", base, e);
            return;
        }
    };
    let td = trash_dir();
    let name = "TRASHFX.TXT";
    let moved = "TRASHFX2.TXT";
    let path = join(&base, name);
    let _ = empty(); // a clean slate (also creates nothing when absent)
    if t.stat(&path).is_ok() {
        let _ = t.unlink(&path, P);
    }
    let _ = t.create(&path, NodeKind::File, P).and_then(|_| t.write(&path, 0, b"trash me", P));
    let id0 = t.stat(&path).ok().and_then(|st| st.id);
    let (mut trashed, mut restored, mut emptied, mut query_ok) = (0u32, 0u32, 0u32, 0u32);
    // trash
    let mut tn = trash(&path);
    if let Ok(n) = &tn {
        let es = entries().unwrap_or_default();
        let shape = !listed(&t, &base, name) && listed(&t, &td, n) && es.len() == 1 && es[0].orig == path && es[0].name == *n;
        let store_ok = match s {
            // found by the query, as the SAME object, and no index file written
            Store::Attrs => es.first().and_then(|e| e.id) == id0 && id0.is_some() && t.stat(&index_path()).is_err(),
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
                && entries().is_ok_and(|v| v.iter().any(|e| e.name.eq_ignore_ascii_case(moved) && e.id == id0));
            if ok {
                tn = Ok(String::from(moved));
            } else {
                query_ok = 0;
            }
        }
    }
    // restore
    if let Ok(n) = &tn {
        let rs = restore(n);
        let back = rs.is_ok() && listed(&t, &base, name) && !listed(&t, &td, n) && count() == Ok(0) && t.read(&path, 0, 16).map(|b| b == b"trash me").unwrap_or(false);
        let same = match s {
            Store::Attrs => t.stat(&path).ok().and_then(|st| st.id) == id0 && t.get_attr(&path, ATTR_KEY_TRASH_ORIGIN, P).is_err(),
            Store::Index => true,
        };
        if back && same {
            restored += 1;
        }
    }
    // trash again, then empty
    let tn2 = trash(&path);
    if tn2.is_ok() && count() == Ok(1) {
        trashed += 1;
    }
    let em = empty();
    if let (Ok(n), Ok(n2)) = (&em, &tn2) {
        if *n == 1 && !listed(&t, &td, n2) && !listed(&t, &base, name) && count() == Ok(0) {
            emptied += 1;
            query_ok += 1;
        }
    }
    // a collision gets ~1
    let _ = t.create(&path, NodeKind::File, P);
    let c1 = trash(&path);
    let _ = t.create(&path, NodeKind::File, P);
    let c2 = trash(&path);
    let coll = matches!((&c1, &c2), (Ok(a), Ok(b)) if a != b && b.contains("~1")); // TESTFIX3: `TRASHF~1.TXT` on FAT
    let _ = empty();
    let none_left = match s {
        Store::Attrs => !t.query(TRASH_QUERY, P).unwrap_or_default().iter().any(|(_, p)| parent(p).eq_ignore_ascii_case(&td)),
        Store::Index => count() == Ok(0),
    };
    if none_left {
        query_ok += 1;
    }
    let pass = trashed == 2 && restored == 1 && emptied == 1 && query_ok == 3 && coll;
    serial_println!(
        ":: TRASH: store={} trashed={} restored={} emptied={} query_ok={} -> {} ::",
        s.name(), trashed, restored, emptied, query_ok, if pass { "PASS" } else { "FAIL" }
    );
    rm_selftest(); // TRASHRM (B692): Quarry's and Midden's deletes in one listing, both restored, `rm -P` destroys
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

/// What the Trash holds: `(items, bytes)` — trash_core's listing, each entry's tree measured where it lies. A Trash too long
/// to list is counted, its bytes `0` (not measured); `Err` = it could not be read.
pub fn usage() -> Result<(usize, u64), String> {
    let t = mt();
    let td = trash_dir();
    let es = match entries() {
        Ok(es) => es,
        Err(_) => return Ok((count()?, 0)),
    };
    let bytes = es.iter().map(|e| tree_bytes(&t, &join(&td, &e.name), 0)).sum();
    Ok((es.len(), bytes))
}

/// Empty the Trash through [`empty`] and say it on ONE line: `[trash] emptied items=<n> bytes=<n> ms=<n>`.
/// Returns `(items, bytes, ms)`.
pub fn empty_counted() -> Result<(usize, u64, u64), String> {
    let t0 = crate::arch::ms();
    let (_, bytes) = usage()?;
    let n = empty()?;
    let ms = crate::arch::ms().saturating_sub(t0);
    serial_println!("[trash] emptied items={} bytes={} ms={}", n, bytes, ms);
    Ok((n, bytes, ms))
}

/// [`Mt::read_file`]'s ceiling.
const WHOLE_MAX: usize = 1 << 20;
/// One piece of the index in memory.
const PIECE: usize = 128 * 1024;

/// READSIDE11 (SR10256): ONE Trash operation at a time (list, count, trash, restore, empty), so a read in pieces never
/// meets a writer, and a restore's or an empty's read and write of the index are one step. A flag, not a `Mutex`: it is held
/// across device waits, which a counted guard forbids on aarch64. Never taken twice by one caller: only the five bodies above
/// take it, each around ONE trash_core call. The kernel's roads all come through them; a program that writes the index file
/// itself does not.
/// READSIDE13: it holds the task's id ([`NO_TASK`] off a task, 0 = free), so a holder that is killed gives it back ([`op_release_dead`]).
static ONE_OP: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
const NO_TASK: u64 = u64::MAX;
/// How long a listing or a count waits for the operation before it (they run on the desktop pass), and how long a change does.
const OP_READ_MS: u64 = 20;
const OP_CHANGE_MS: u64 = 250;

struct OneOp(u64);

impl Drop for OneOp {
    fn drop(&mut self) {
        use core::sync::atomic::Ordering::{Release, Relaxed};
        let _ = ONE_OP.compare_exchange(self.0, 0, Release, Relaxed);
    }
}

/// READSIDE13 (SR10256): the death hook, both arches: task `tid` never runs again and its [`OneOp`] is never dropped. One
/// atomic. Ids are monotonic, so no live holder matches.
pub fn op_release_dead(tid: u64) {
    if tid != 0 && tid != NO_TASK {
        let _ = ONE_OP.compare_exchange(tid, 0, core::sync::atomic::Ordering::AcqRel, core::sync::atomic::Ordering::Relaxed);
    }
}

/// The turn, or a refusal that reads as "unreadable" ([`trash_core::is_unreadable`]: nothing was done).
fn one_op(wait_ms: u64) -> Result<OneOp, String> {
    use core::sync::atomic::Ordering::{AcqRel, Relaxed};
    let t0 = crate::arch::ms();
    let me = crate::arch::without_interrupts(crate::arch::sched::current_id).filter(|t| *t != 0).unwrap_or(NO_TASK);
    while ONE_OP.compare_exchange(0, me, AcqRel, Relaxed).is_err() {
        if crate::arch::ms().wrapping_sub(t0) >= wait_ms {
            return Err(String::from("trash unreadable: another Trash operation is running"));
        }
        core::hint::spin_loop();
    }
    Ok(OneOp(me))
}

/// READSIDE10 (SR10256): the whole file in [`PIECE`]s (before, an index over 1 MiB was refused and its Trash could not be
/// used). Called inside [`one_op`], so no Trash operation writes it meanwhile. A size that moved all the same (a program
/// writing the file itself), or a piece that came short, starts it over (`each(None)`), three tries, then busy.
/// `Ok(false)` = no such file.
fn read_in_pieces(mt: &MountTable, path: &str, each: &mut dyn FnMut(Option<&[u8]>)) -> Result<bool, crate::fs::vfs::VfsError> {
    use crate::fs::vfs::VfsError;
    'again: for _ in 0..3 {
        each(None);
        let size = match mt.stat(path) {
            Ok(st) => st.size,
            Err(VfsError::NoSuchPath) => return Ok(false),
            Err(e) => return Err(e),
        };
        let mut off = 0u64;
        while off < size {
            let want = (size - off).min(PIECE as u64) as usize;
            let b = mt.read(path, off, want)?;
            if b.len() != want {
                continue 'again;
            }
            each(Some(&b));
            off += want as u64;
        }
        if mt.stat(path)?.size == size {
            return Ok(true);
        }
    }
    Err(VfsError::Backend("busy"))
}

// ── FATREPLACE (LEDGER SR10253, BP-storage-14) — TAIL-APPENDED ──────────────────────────────────────────────────────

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
        ReplaceOutcome::Kept(VfsError::Unsupported) | ReplaceOutcome::Kept(VfsError::NoSuchPath) => match mt.put_file_said(path, bytes, P) {
            Ok(_) => Ok("put"),
            Err(f) if f.cut => Err(alloc::format!("{} (the old {} was already removed: it may be lost or cut)", err_s(f.err), path)), // READSIDE (SR10244): never "kept"
            Err(f) => Err(err_s(f.err)),
        },
        ReplaceOutcome::Kept(e) => Err(err_s(e)),
        ReplaceOutcome::Unsure(w) => Err(alloc::format!("unsure:{} ({} holds the old bytes or the new ones, whole)", w, path)),
    }
}
