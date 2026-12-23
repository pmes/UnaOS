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

use crate::fs::pathauth::Actor;
use crate::fs::vfs::{AttrValue, MountTable, NodeKind, KERNEL_PRINCIPAL};
use alloc::string::String;
use alloc::vec::Vec;
use trash_core::{Attr, Ctx, Node, TrashFs, ATTR_KEY_TRASH_ORIGIN, INDEX, TRASH_QUERY};
pub use trash_core::{Entry, Store};

const P: &str = KERNEL_PRINCIPAL; // the fixtures below

fn mt() -> MountTable {
    crate::shell::vfs_mount_table()
}

fn err_s(e: crate::fs::vfs::VfsError) -> String {
    String::from(Actor::words(&e))
}

fn session_user() -> Option<String> {
    #[cfg(all(feature = "login", any(target_arch = "x86_64", feature = "aarch64_el0")))] // PATHAUTH2 (SR10257): both arches
    {
        let mut b = [0u8; 32];
        let n = crate::arch::syscall::session_name(&mut b)?;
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

/// Is `cwd` the session's Trash folder, by any of its spellings? A question about names (QUARRYPRINCIPAL C3, SR10298).
pub fn is_trash(cwd: &str) -> bool {
    trash_core::is_trash_folder(&Mt(watching()), cwd, &home_base())
}

fn index_path() -> String {
    trash_core::join(&trash_dir(), INDEX)
}

use trash_core::{join, leaf, parent};

/// `trash_core`'s I/O seam over the kernel mount table (FAT and UnaFS homes alike).
pub struct Mt(pub Actor);

/// Who the Trash acts as, on a native root and on a FAT one (QUARRYPRINCIPAL C6 and review R4, SR10298): the one rule
/// (`Actor::for_line`): the kernel for a line of the serial wire and for a fixture, else whoever is at the glass; nobody
/// there, or the screen up: refused. On a FAT the person's right is C10's (`Actor::hand`): their home, and their medium. A person's handle ends
/// with their session, so work they began goes on neither as the kernel nor as the next person (HELDHOME SR10305).
fn acting() -> Actor {
    Actor::for_line().unwrap_or_else(|_| Actor::refused())
}

/// [`acting`] for what the desktop reads by itself (the Dock's count of the Trash), the lock screen up or not.
fn watching() -> Actor {
    Actor::upkeep()
}

impl TrashFs for Mt {
    fn stat(&mut self, path: &str) -> Result<Option<Node>, String> {
        match self.0.stat(path) {
            Ok(st) => Ok(Some(Node { dir: matches!(st.kind, NodeKind::Dir), id: st.id })),
            Err(crate::fs::vfs::VfsError::NoSuchPath | crate::fs::vfs::VfsError::NoSuchVolume) => Ok(None),
            Err(e) => Err(err_s(e)), // BUSYLEFT (SR10242): unreadable is never "absent"
        }
    }
    fn mkdir(&mut self, path: &str) -> Result<(), String> {
        self.0.create(path, NodeKind::Dir).map(|_| ()).map_err(err_s)
    }
    fn rename(&mut self, src: &str, dst: &str) -> Result<(), String> {
        let before = crate::fs::fat::sector_write_count();
        let r = self.0.rename(src, dst);
        if crate::fs::fat::is_long_name(leaf(dst)) {
            serial_println!("[fs] mv {} -> {} lfn=1 ok={} sectors_written={}", src, dst, r.is_ok(), crate::fs::fat::sector_write_count().wrapping_sub(before));
        }
        r.map_err(|e| crate::fs::vfs::in_use_words(&e, src).unwrap_or_else(|| err_s(e)))
    }
    fn set_attr(&mut self, path: &str, key: &str, v: Attr) -> Result<(), String> {
        let v = match v {
            Attr::Str(s) => AttrValue::Str(s),
            Attr::Int(i) => AttrValue::Int(i),
        };
        self.0.set_attr(path, key, v).map_err(err_s)
    }
    fn get_attr(&mut self, path: &str, key: &str) -> Result<Option<Attr>, String> {
        match self.0.get_attr(path, key) {
            Ok(AttrValue::Str(s)) => Ok(Some(Attr::Str(s))),
            Ok(AttrValue::Int(i)) => Ok(Some(Attr::Int(i))),
            Ok(_) => Ok(None), // a value of another type is not a Trash record
            Err(crate::fs::vfs::VfsError::Backend("no-attr") | crate::fs::vfs::VfsError::Unsupported | crate::fs::vfs::VfsError::NoSuchPath) => Ok(None),
            Err(e) => Err(err_s(e)), // BUSYLEFT (SR10242): an unreadable row is never "no row"
        }
    }
    fn remove_attr(&mut self, path: &str, key: &str) {
        let _ = self.0.remove_attr(path, key);
    }
    fn query(&mut self, q: &str) -> Result<Vec<(u64, String)>, String> {
        self.0.query(q).map_err(err_s) // BUSYLEFT (SR10242): a failed query is never an empty Trash
    }
    fn list(&mut self, dir: &str) -> Result<Vec<String>, String> {
        Ok(self.0.read_dir(dir).map_err(err_s)?.into_iter().map(|e| e.name).collect())
    }
    fn unlink(&mut self, path: &str) -> Result<(), String> {
        self.0.unlink(path).map_err(err_s)
    }
    fn rmdir(&mut self, path: &str) -> Result<(), String> {
        self.0.remove_dir(path).map_err(err_s)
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
        self.0.write_whole(path, bytes).map(|_| ()) // FATREPLACE (SR10253): the index by the whole-file replace where the volume has it (file tail); VFSPUTONE (B964) `put_file` otherwise. READSIDE (SR10244): a failure says what became of the old index
    }
    fn append_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        let off = match self.0.stat(path) {
            Ok(st) => st.size,
            Err(crate::fs::vfs::VfsError::NoSuchPath) => { // READSIDEFIX (SR10249, F3): only a true absence creates
                self.0.create(path, NodeKind::File).map_err(err_s)?;
                0
            }
            Err(e) => return Err(err_s(e)), // an unreadable stat is the error, never "absent"
        };
        self.0.write_all_at(path, off, bytes).map(|_| ()).map_err(err_s) // VFSPUTREST (rmbp-ledger B969): the append completes or says `short-write`
    }
    fn case_insensitive(&self) -> bool {
        true // FAT homes fold case; the kernel has always compared Trash names without it
    }
    fn short_names(&self, leaf: &str) -> bool {
        !crate::fs::fat::is_long_name(leaf) // TESTFIX3: keep a collision name 8.3 when the leaf is
    }
}

/// THE one choice (TRASHTIME, now `trash_core::store`): attributes where the home volume gives
/// objects an identity, else the `.index` fallback.
/// BUSYLEFT (SR10242): a home that cannot be stat'ed is `Err`, never the index store.
pub fn store() -> Result<Store, String> {
    trash_core::store(&mut Mt(watching()), &home_base())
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
        Err(e) if e == NO_TRASH_REASON => serial_println!("[trash] store={} op={} path={} ok=0 reason=card-no-trash core=-", s, op, path), // REMFAT F10: refused before trash_core
        Err(e) => serial_println!("[trash] store={} op={} path={} ok=0 reason={} core=trash_core", s, op, path, e),
    }
}

/// What the Trash holds, or why it could not be read (READSIDE10 SR10256: an unreadable Trash is never an empty one).
pub fn entries() -> Result<Vec<Entry>, String> {
    let _one = one_op(OP_READ_MS)?;
    trash_core::entries(&mut Mt(watching()), &home_base())
}

/// How many items the Trash holds, or why it could not be read.
pub fn count() -> Result<usize, String> {
    let _one = one_op(OP_READ_MS)?;
    trash_core::count(&mut Mt(watching()), &home_base())
}

/// The sentence for a person when the Trash could not be read (at most 56 characters: a card's line).
pub const UNREADABLE_WORDS: &str = "The Trash can't be read right now. Nothing was deleted.";
/// [`UNREADABLE_WORDS`] for a refused Empty, else the sentence for one that stopped part way.
pub fn empty_words(why: &str) -> &'static str {
    if trash_core::is_unreadable(why) { UNREADABLE_WORDS } else { "Some items in the Trash could not be deleted." }
}

/// REMFAT (SR10272): the reason every Trash door answers for a path on a removable card — the card has no Trash, and
/// nothing was moved. Doors compare against this exact string (Quarry, the Dock, Facet; the shell's `rm` prints it).
pub const NO_TRASH_REASON: &str = "the card has no Trash";

/// Move `path` into the Trash. Returns the trashed name. A path on a removable card is refused with
/// [`NO_TRASH_REASON`] and nothing moves (REMFAT).
pub fn trash(path: &str) -> Result<String, String> {
    trash_at(&home_base(), path)
}

/// FIXTURESAFE (SR10275): [`trash`] into the Trash of `home` (the session home for every caller but the `tests
/// trash` fixture, which works in a home of its own inside its own folder).
fn trash_at(home: &str, path: &str) -> Result<String, String> {
    let user = session_user().unwrap_or_else(|| String::from(KERNEL_PRINCIPAL));
    let cx = Ctx { home, user: &user, now: crate::clock::unix_now().unwrap_or(0) };
    let r = if crate::fs::removable::on_removable(path) { Err(String::from(NO_TRASH_REASON)) } else { one_op(OP_CHANGE_MS).and_then(|_one| trash_core::trash(&mut Mt(acting()), &cx, path)) }; // REMFAT (SR10272): a removable card has no Trash — refused by the mount record, nothing moved; logged and TRASH_GEN bumped below like every trash op
    log("trash", path, &r.clone().map(|_| ())); TRASH_GEN.fetch_add(1, core::sync::atomic::Ordering::Relaxed); // HIDSTALL (B485): the Dock reads the Trash on this change, not on a clock
    r
}

/// Move the trashed `name` back to its original path.
pub fn restore(name: &str) -> Result<String, String> {
    restore_at(&home_base(), name)
}

/// FIXTURESAFE (SR10275): [`restore`] out of the Trash of `home`.
fn restore_at(home: &str, name: &str) -> Result<String, String> {
    let r = one_op(OP_CHANGE_MS).and_then(|_one| trash_core::restore(&mut Mt(acting()), home, name));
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
    let r = one_op(OP_CHANGE_MS).and_then(|_one| trash_core::empty(&mut Mt(acting()), home));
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
    let t = acting();
    let mut moved = 0usize;
    for p in paths {
        let st = match t.stat(p) {
            Ok(st) => st,
            Err(crate::fs::vfs::VfsError::Denied) => {
                console.println(&alloc::format!("{}: {}: permission denied (-EACCES)", verb, p));
                continue;
            }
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
            // Half moved: `-P` would free the clusters the other name still holds.
            Err(e) if crate::fs::vfs::says_half_moved(&e) => console.println(&alloc::format!("{}: {}: not deleted. {}", verb, p, e)),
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
    let before: Vec<String> = entries().unwrap_or_default().into_iter().map(|e| e.name).collect();
    let mut c = crate::console::Console::new();
    let quarry = trash(&q).is_ok() as u32; // Quarry's Delete: `ops::do_trash` -> `fs::trash::trash(&path)`
    let midden = rm_to_trash(&mut c, "rm", &[m.clone()], false, false, false) as u32; // Midden's `rm` arm without -P
    let names: Vec<String> = entries().unwrap_or_default().into_iter().filter(|e| (e.orig == q || e.orig == m) && !before.contains(&e.name)).map(|e| e.name).collect();
    let in_list = names.len();
    let restored = names.iter().filter(|n| restore(n).is_ok()).count();
    let back = |p: &str| t.read(p, 0, 256).map(|b| b == p.as_bytes()).unwrap_or(false);
    let paths_ok = back(&q) && back(&m) && entries().is_ok_and(|v| !v.iter().any(|e| names.contains(&e.name)));
    crate::shell::fs_rm(&mut c, &now, false); // `rm -P` / `rm --now`: the arm's immediate delete
    let destroyed = t.stat(&now).is_err() && entries().is_ok_and(|v| !v.iter().any(|e| e.orig == now)) && !listed(&t, &trash_dir(), "NOWFX.TXT");
    fx.forget(&now);
    let left_in_trash: Vec<String> = entries().unwrap_or_default().into_iter().filter(|e| names.contains(&e.name)).map(|e| e.name).collect();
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
    if t.stat(&base).is_err() && t.create(&base, NodeKind::Dir, KERNEL_PRINCIPAL).is_err() {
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
    let s = match trash_core::store(&mut Mt(watching()), &home) {
        Ok(s) => s,
        Err(e) => {
            let _ = fx.close(&t);
            serial_println!(":: TRASH: base={} reason=store-unreadable({}) -> SKIP ::", base, e);
            rm_selftest(plant);
            return;
        }
    };
    let td = trash_core::trash_dir(&home);
    let ix = trash_core::join(&td, INDEX);
    let ents = || trash_core::entries(&mut Mt(watching()), &home);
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
        let es = ents().unwrap_or_default();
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
                && ents().is_ok_and(|v| v.iter().any(|e| e.name.eq_ignore_ascii_case(moved) && e.id == id0));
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
        let back = rs.is_ok() && listed(&t, &home, name) && !listed(&t, &td, n) && ents().is_ok_and(|v| v.is_empty()) && t.read(&path, 0, 16).map(|b| b == b"trash me").unwrap_or(false);
        let same = match s {
            Store::Attrs => t.stat(&path).ok().and_then(|st| st.id) == id0 && t.get_attr(&path, ATTR_KEY_TRASH_ORIGIN, KERNEL_PRINCIPAL).is_err(),
            Store::Index => true,
        };
        if back && same {
            restored += 1;
        }
    }
    // trash again, then empty (the fixture's own Trash)
    let tn2 = trash_at(&home, &path);
    if tn2.is_ok() && ents().is_ok_and(|v| v.len() == 1) {
        trashed += 1;
    }
    let em = empty_at(&home);
    if let (Ok(n), Ok(n2)) = (&em, &tn2) {
        if *n == 1 && !listed(&t, &td, n2) && !listed(&t, &home, name) && ents().is_ok_and(|v| v.is_empty()) {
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
        Store::Index => ents().is_ok_and(|v| v.is_empty()),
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

/// The bytes of the tree at `p` (a file's size; a folder walked whole, with a list instead of recursion). HELDHOME
/// (SR10305): was cut at 6 levels, so the Empty Trash question named too small a size.
fn tree_bytes(t: &Actor, p: &str) -> u64 {
    let mut todo: Vec<String> = alloc::vec![String::from(p)];
    let (mut bytes, mut dirs) = (0u64, 0usize);
    while let Some(p) = todo.pop() {
        let Ok(st) = t.stat(&p) else { continue };
        if !matches!(st.kind, NodeKind::Dir) {
            bytes += st.size;
            continue;
        }
        dirs += 1;
        if dirs > 65_536 || p.len() > 16 * 1024 {
            break; // folders in a loop (a damaged FAT)
        }
        if let Ok(v) = t.read_dir(&p) {
            todo.extend(v.iter().filter(|e| e.name != "." && e.name != "..").map(|e| join(&p, &e.name)));
        }
    }
    bytes
}

/// What the Trash holds: `(items, bytes)` — trash_core's listing, each entry's tree measured where it lies. A Trash too long
/// to list is counted, its bytes `0` (not measured); `Err` = it could not be read.
pub fn usage() -> Result<(usize, u64), String> {
    let t = watching();
    let td = trash_dir();
    let es = match entries() {
        Ok(es) => es,
        Err(_) => return Ok((count()?, 0)),
    };
    let bytes = es.iter().map(|e| tree_bytes(&t, &join(&td, &e.name))).sum();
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
fn op_release_dead(tid: u64) {
    if tid != 0 && tid != NO_TASK {
        let _ = ONE_OP.compare_exchange(tid, 0, core::sync::atomic::Ordering::AcqRel, core::sync::atomic::Ordering::Relaxed);
    }
}

/// The turn, or a refusal that reads as "unreadable" ([`trash_core::is_unreadable`]: nothing was done).
fn one_op(wait_ms: u64) -> Result<OneOp, String> {
    use core::sync::atomic::Ordering::{AcqRel, Relaxed};
    crate::fs::on_task_death(op_release_dead);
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
fn read_in_pieces(mt: &Actor, path: &str, each: &mut dyn FnMut(Option<&[u8]>)) -> Result<bool, crate::fs::vfs::VfsError> {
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
pub(crate) fn write_whole(mt: &MountTable, path: &str, bytes: &[u8], who: &str) -> Result<&'static str, String> {
    use crate::fs::vfs::{ReplaceOpts, ReplaceOutcome, VfsError};
    match mt.replace(path, bytes, who, ReplaceOpts::default()).outcome {
        ReplaceOutcome::Replaced => Ok("replace"),
        ReplaceOutcome::Kept(VfsError::Unsupported) | ReplaceOutcome::Kept(VfsError::NoSuchPath) => match mt.put_file_said(path, bytes, who) {
            Ok(_) => Ok("put"),
            Err(f) if f.cut => Err(alloc::format!("{} (the old {} was already removed: it may be lost or cut)", err_s(f.err), path)), // READSIDE (SR10244): never "kept"
            Err(f) => Err(err_s(f.err)),
        },
        ReplaceOutcome::Kept(e) => Err(err_s(e)),
        ReplaceOutcome::Unsure(w) => Err(alloc::format!("unsure:{} ({} holds the old bytes or the new ones, whole)", w, path)),
    }
}

// ── REMFAT (LEDGER SR10272, REMFAT-R2) — the card's refusal line, and `tests remtrash` — TAIL-APPENDED ─────────────

/// REMFAT C3: the toast line a Dock drop or Facet shows when a card item is not moved to the Trash — true for the card
/// as it is: its root is removed with Eject, a read-only card deletes nothing, a writable one has Delete Immediately.
pub fn card_refusal_line(path: &str) -> &'static str {
    if crate::fs::removable::is_card_root(path) {
        "Not moved, nothing deleted. A card is removed with Eject."
    } else if crate::fs::removable::card_of(path).is_some_and(|c| c.read_only) {
        "Not moved, nothing deleted. The card is read-only."
    } else {
        "Not moved, nothing deleted. In Quarry, Delete Immediately deletes it."
    }
}

// `tests remtrash` (REMFAT C1: compiled only into `tests-at-boot` or `witness` builds; a shipping build has neither the
// verb nor its helpers). Needs a removable FAT card in MOUNTED: on the x86 lane `UNAOS_USB2=sf` attaches a second
// stick that `fs::removable` mounts under `/volumes/<leaf>`. On aarch64 MOUNTED is always empty (`removable::bind`
// returns early, nothing calls `service`), so this fixture always SKIPs there (F8). A SKIP is not a pass.
//
// REMFAT blocker (review R1): the fixture touches NOTHING it did not make. It works only inside a fresh folder
// [`FIXTURE_DIR`] it creates with an exclusive create, on the card and in the home; if that name is already there it
// SKIPs and says so, leaving it alone. It never unlinks a name before it creates it, every file is made with an
// exclusive create ([`fixture_new`]), and at the end it removes only the names it made and then its folders (a
// folder that is not empty, because something else wrote into it, is left and named).
//
// `:: REMTRASH: card=<leaf> clobber=refused trash=refused,kept norm=refused notcard=passthrough nosession=refused|live
// label=immediate quarry=armed,deleted soon=kept repeat=ignored,deleted clickkey=deleted focus=kept swap=rearmed,kept rearm=kept
// perm=armed dock=refused mixed=[trashed=1 refused=1 deleted=0]|skip home=trashed|skip -> PASS ::`

/// The fixture's own folder name, on the card and in the home.
#[cfg(any(feature = "tests-at-boot", feature = "witness"))]
pub const FIXTURE_DIR: &str = "RMTRSHFX";

/// The fixture's one way to make a file: an exclusive create (`Err` when the name exists; FAT and UnaFS both refuse
/// an existing name), then the bytes. Never `put_file`, which unlinks an existing file first.
#[cfg(any(feature = "tests-at-boot", feature = "witness"))]
pub fn fixture_new(t: &MountTable, path: &str, data: &[u8]) -> bool {
    let who = fixture_who();
    t.create(path, NodeKind::File, &who).is_ok() && t.write_all_at(path, 0, data, &who).is_ok()
}

/// Whose files the fixture makes: the person's signed in, so that what the person's own verbs do to them is asked.
#[cfg(any(feature = "tests-at-boot", feature = "witness"))]
fn fixture_who() -> String {
    crate::fs::pathauth::session_principal().unwrap_or_else(|| String::from(P))
}

/// F64 (SR10518): a stick opens for a person, so with nobody signed in the fixture signs in an account of its own.
#[cfg(any(feature = "tests-at-boot", feature = "witness"))]
pub fn remtrash_selftest() {
    if crate::fs::pathauth::session_principal().is_some() || !remtrash_person() {
        remtrash_run()
    }
}

/// `true` = it ran as that person.
#[cfg(all(feature = "witness", feature = "login", feature = "tests-at-boot"))]
fn remtrash_person() -> bool {
    match crate::fs::pathwit::as_someone(remtrash_run) {
        Ok(()) => true,
        Err(why) => {
            serial_println!("[remtrash] nobody signed in: {}", why);
            false
        }
    }
}
#[cfg(all(any(feature = "tests-at-boot", feature = "witness"), not(all(feature = "witness", feature = "login", feature = "tests-at-boot"))))]
fn remtrash_person() -> bool {
    false
}

#[cfg(any(feature = "tests-at-boot", feature = "witness"))]
fn remtrash_run() {
    let t = mt();
    // the card: the main loop mounts it (x86 `removable::service`); wait for it a bounded while, and only when the USB
    // registry holds a second disk (one disk is the boot stick on the QEMU lanes: no wait there, the fixture SKIPs).
    // REMFAT C7a: the fixture never calls `removable::service` itself — it may run on a worker core, and two
    // reconciles at once could mount one stick twice; it only reads what the main loop mounted
    let disks = (0..crate::drivers::block::MAX_USB_DISKS).filter(|&ix| crate::drivers::block::usb_info_ix(ix).is_some()).count();
    let until = crate::arch::ms() + if disks >= 2 { 10_000 } else { 0 };
    let card = loop {
        if let Some((name, _)) = crate::fs::removable::unplug_target() {
            break Some(name);
        }
        if crate::arch::ms() >= until || !cfg!(target_arch = "x86_64") {
            break None;
        }
        crate::arch::sched::yield_now();
    };
    let Some(leaf_name) = card else {
        serial_println!(":: REMTRASH: card=- -> SKIP :: reason=no-card (x86: UNAOS_USB2=sf; aarch64: no removable mounts, always) ::");
        return;
    };
    let card_root = alloc::format!("{}/{}", crate::fs::bootdisk::VOLUMES, leaf_name);
    let dir = join(&card_root, FIXTURE_DIR);
    if let Err(e) = t.create(&dir, NodeKind::Dir, &fixture_who()) {
        serial_println!(":: REMTRASH: card={} -> SKIP :: reason=folder-not-made path={} err={:?} (an existing folder of that name is left as it is) ::", leaf_name, dir, e);
        return;
    }
    // every name this fixture made, removed at the end only if it is still there
    let mut made: Vec<String> = Vec::new();
    // clobber: the fixture's own create refuses a name that exists, and the file there keeps its bytes
    let rc = join(&dir, "RTC.TXT");
    let c1 = fixture_new(&t, &rc, b"first");
    if c1 {
        made.push(rc.clone());
    }
    let c2 = fixture_new(&t, &rc, b"second");
    let clobber = if c1 && !c2 && t.read(&rc, 0, 16).map(|b| b == b"first").unwrap_or(false) { "refused" } else { "BAD" };
    let r1 = join(&dir, "RT1.TXT");
    let made1 = fixture_new(&t, &r1, b"card");
    if made1 {
        made.push(r1.clone());
    }
    // trash: refused with THE reason, the file kept
    let tr = trash(&r1);
    let trash_w = match &tr {
        Err(e) if e == NO_TRASH_REASON && t.stat(&r1).is_ok() => "refused,kept",
        Err(_) if t.stat(&r1).is_ok() => "refused-other,kept",
        Err(_) => "refused,gone",
        Ok(_) => "moved",
    };
    // norm: an unnormalised spelling of a card path is never on the card (F5); asked of `on_removable` only
    let norm = [
        alloc::format!("/volumes//{}/{}/RT1.TXT", leaf_name, FIXTURE_DIR),
        alloc::format!("{}/../{}/{}/RT1.TXT", card_root, leaf_name, FIXTURE_DIR),
        alloc::format!("{}/./RT1.TXT", dir),
        alloc::format!("{}/", dir),
    ]
    .iter()
    .all(|p| !crate::fs::removable::on_removable(p));
    // notcard: a /volumes leaf that is no removable mount passes through to trash_core (decided by MOUNTED, not a
    // prefix); the path names nothing, so nothing is touched
    let nc = "/volumes/NOTCARD/RT1.TXT";
    let notcard = !crate::fs::removable::on_removable(nc) && !matches!(trash(nc), Err(e) if e == NO_TRASH_REASON);
    // the home side: the fixture's own folder in the home (the home itself is made only if absent, and removed again
    // at the end only if it is then empty)
    let base = home_base();
    let made_base = t.stat(&base).is_err() && t.create(&base, NodeKind::Dir, P).is_ok();
    let hdir = join(&base, FIXTURE_DIR);
    let home_dir = if t.stat(&base).is_ok() && t.create(&hdir, NodeKind::Dir, &fixture_who()).is_ok() {
        Some(hdir.clone())
    } else {
        serial_println!("[remtrash] home folder {} not made (it exists, or the home has none): home legs skipped, nothing there touched", hdir);
        None
    };
    // home: a home file still goes to the Trash and back. The root FAT is shared with the boot's other fixtures
    // (FATREPLACE injects lost writes on it while it runs): up to three tries; the folder is the fixture's own, so a
    // name already there is one it made
    let home = match &home_dir {
        Some(h) => {
            let hp = join(h, "RTHOME.TXT");
            let ok_made = (0..3).any(|_| {
                let ok = t.stat(&hp).is_ok() || fixture_new(&t, &hp, b"home");
                if !ok {
                    crate::arch::sched::yield_now();
                }
                ok
            });
            if ok_made {
                made.push(hp.clone());
            }
            let ok = ok_made && match trash(&hp) {
                Ok(n) => restore(&n).is_ok() && t.stat(&hp).is_ok(),
                Err(_) => false,
            };
            if !ok_made { "unmade" } else if ok { "trashed" } else { "BAD" }
        }
        None => "skip",
    };
    #[cfg(all(feature = "quarry", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    let (q, q_ok) = crate::video::quarry::live::ops::remtrash_legs(&dir, home_dir.as_deref(), &mut made);
    #[cfg(not(all(feature = "quarry", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))))]
    let (q, q_ok) = (String::from("quarry=unbuilt"), false);
    // clean up: only the names made here, then the fixture's folders (left, and named, if something else is in them)
    for p in made.iter() {
        if t.stat(p).is_ok() {
            let _ = t.unlink(p, P);
        }
    }
    let mut left: Vec<String> = Vec::new();
    for d in core::iter::once(dir.clone()).chain(home_dir.clone()) {
        if t.remove_dir(&d, P).is_err() {
            left.push(d);
        }
    }
    if made_base {
        let _ = t.remove_dir(&base, P);
    }
    if !left.is_empty() {
        serial_println!("[remtrash] left {:?}: not empty, so not removed", left);
    }
    let pass = clobber == "refused" && made1 && trash_w == "refused,kept" && norm && notcard && home != "BAD" && home != "unmade" && q_ok;
    serial_println!(
        ":: REMTRASH: card={} clobber={} trash={} norm={} notcard={} {} home={} -> {} ::",
        leaf_name, clobber, trash_w, if norm { "refused" } else { "accepted" }, if notcard { "passthrough" } else { "refused" }, q, home, if pass { "PASS" } else { "FAIL" }
    );
}

// ── JOINHOOK (SR10296) — the Trash's fixtures register from here, so tests.rs, fs/removable.rs and fs/fat/replace.rs name no Trash ──

/// Register the Trash's volume fixtures (called by `prefs::register_volume_tests`, every build that lists `tests`).
pub fn register_tests() {
    #[cfg(any(feature = "tests-at-boot", feature = "witness"))]
    {
        let _ = crate::tests::defer("remtrash", remtrash_selftest); // REMFAT (SR10272): from the shell on test builds only (review C1); at boot it is the first removable mount's
        #[cfg(feature = "tests-at-boot")]
        crate::fs::removable::on_first_mount(|| crate::tests::register("remtrash", remtrash_selftest));
        #[cfg(feature = "witness")]
        crate::fs::fat::replace::on_volume("trashwrite", trashwrite_selftest);
    }
}

/// `tests trashwrite` (moved out of `tests replace`, FATREPLACE SR10253): the index writer on the FAT volume of the
/// global block device, first write (create) then a second, both by the kernel's whole-file replace.
#[cfg(feature = "witness")]
pub fn trashwrite_selftest() {
    use crate::fs::fat::BlockSource;
    let src = BlockSource::Default;
    if crate::fs::fat::mount_source(src).is_err() {
        serial_println!(":: TRASHWRITE: no FAT volume on the global block device -> SKIP ::");
        return;
    }
    if let Some(why) = crate::fs::bootfat::unchosen_veto(src) {
        return serial_println!(":: TRASHWRITE: -> SKIP reason={} ::", why); // SR10494: the rule, not a fault
    }
    let mut t = MountTable::new();
    t.mount("/", alloc::boxed::Box::new(crate::fs::vfs::FatBackend::new_source("trsw", P, true, src)));
    let path = "/FRPLTR.IDX";
    if crate::fs::fixture::taken(&t, path) {
        serial_println!(":: TRASHWRITE: {} exists or could not be checked, left as it is -> SKIP ::", path); // FIXTURESAFE (SR10275)
        return;
    }
    let first = write_whole(&t, path, b"one\n", P);
    let second = write_whole(&t, path, b"two two\n", P);
    let back = t.read(path, 0, 1 << 20).unwrap_or_default() == b"two two\n";
    let _ = t.unlink(path, P);
    let ok = first == Ok("replace") && second == Ok("replace") && back;
    serial_println!(":: TRASHWRITE: first={:?} second={:?} back={} -> {} ::", first, second, back, if ok { "PASS" } else { "FAIL" });
}

// ── FIXTURESAFE (LEDGER SR10275) — TAIL-APPENDED ─────────────────────────────────────────────────────────────────────

/// [`empty_counted`] for ONLY the named items (`trash_core::purge`): the Dock's Empty Trash fixture deletes the items it
/// trashed itself, by the names the Trash gave them, and nothing the person put there. Same one line, same answer
/// shape: `(items, bytes, ms)`.
pub fn purge_counted(names: &[String]) -> Result<(usize, u64, u64), String> {
    let t0 = crate::arch::ms();
    let t = acting();
    let td = trash_dir();
    let bytes = names.iter().map(|n| tree_bytes(&t, &join(&td, n))).sum();
    let r = one_op(OP_CHANGE_MS).and_then(|_one| trash_core::purge(&mut Mt(acting()), &home_base(), names));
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
            let there = entries().is_ok_and(|v| v.iter().any(|e| e.name == name && e.orig == p));
            let ok = there && restore(&name).is_ok() && t.read(&p, 0, 4096).is_ok_and(|now| now == PLANT_BODY);
            let _ = f.close(t);
            if ok { "kept" } else { "LOST" }
        }
    };
    (planted, item)
}

/// HELDHOME (SR10305): something other than these verbs put an item in a Trash (the Dock reads it on this change).
pub fn changed() {
    TRASH_GEN.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

/// HELDHOME (SR10305): the Trash's records for a kept home folder an administrator puts there (`heldhome::Bin`).
#[cfg(feature = "login")]
pub struct KeptBin;

#[cfg(feature = "login")]
impl crate::fs::heldhome::Bin for KeptBin {
    #[cfg(feature = "unafs")]
    fn rows(&self, orig: &str, by: &str) -> Vec<(String, Option<::unafs::inode::AttributeValue>)> {
        use ::unafs::inode::AttributeValue as V;
        alloc::vec![
            (String::from(trash_core::ATTR_KEY_TRASH_ORIGIN), Some(V::String(String::from(orig)))),
            (String::from(trash_core::ATTR_KEY_TRASH_TIME), Some(V::Int(crate::clock::unix_now().unwrap_or(0) as i64))),
            (String::from(trash_core::ATTR_KEY_TRASH_BY), Some(V::String(String::from(by)))),
        ]
    }
    fn index(&self, fs: &crate::fs::fat::FatFs, place: u32, orig: &str, leaf: &str) -> bool {
        let line = trash_core::render_index(&[trash_core::Entry { orig: String::from(orig), name: String::from(leaf), when: crate::clock::unix_now().unwrap_or(0), by: String::new(), id: None }]);
        crate::fs::users::fat_append(fs, place, trash_core::INDEX, line.as_bytes()).is_ok()
    }
    fn changed(&self) {
        changed();
    }
}
