// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! HELDHOME (LEDGER SR10305) — home folders that were set aside: how they are closed, what is remembered about them, and
//! how an administrator gives them back.
//!
//! On a native root a set-aside home is `/home/.held-<name>-<k>`. [`set_aside`] makes it one: in ONE commit the folder's
//! owner row becomes `pathauth_core::SEALED_OWNER` (which governs everything below it, `unafs::effective_row`), its
//! `grants:` rows go, the `una:held-*` attributes record whose it was, and it takes its new name. On a FAT a set-aside
//! home is `HOME/<uid 8 hex>.<NNN>`; `pathauth_core::set_aside_fat` refuses it for every principal before any row is read.

#[cfg(feature = "unafs")]
use crate::fs::vfs::{AttrValue, MountTable, NodeKind, VfsError, KERNEL_PRINCIPAL as K};
#[cfg(feature = "unafs")]
use ::unafs::inode::AttributeValue;
#[cfg(feature = "unafs")]
use alloc::string::String;

/// What a native set-aside home's top folder remembers. Shown to an administrator, never trusted.
#[cfg(feature = "unafs")]
pub const KEY_NAME: &str = "una:held-name";
/// The owner row the seal replaced (`none` for a folder without one).
#[cfg(feature = "unafs")]
pub const KEY_ROW: &str = "una:held-row";
#[cfg(feature = "unafs")]
pub const KEY_UID: &str = "una:held-uid";
#[cfg(feature = "unafs")]
pub const KEY_STORE: &str = "una:held-store";
#[cfg(feature = "unafs")]
pub const KEY_TIME: &str = "una:held-time";

/// Set the home at `from` aside as `to` (`None`: it already lies aside, close it where it is). `was` = the folder's own
/// owner row; `uid` = the account it belonged to. All of it lands in one commit or none does.
#[cfg(feature = "unafs")]
pub fn set_aside(from: &str, to: Option<&str>, name: &str, was: Option<&str>, uid: u32) -> Result<(), &'static str> {
    let text = |s: &str| Some(AttributeValue::String(String::from(s)));
    let kv = [
        (String::from("owner"), text(pathauth_core::SEALED_OWNER)),
        (String::from(KEY_NAME), text(name)),
        (String::from(KEY_ROW), text(was.unwrap_or("none"))),
        (String::from(KEY_UID), Some(AttributeValue::Int(uid as i64))),
        (String::from(KEY_STORE), Some(AttributeValue::Int(crate::fs::users::store_id_now() as i64))),
        (String::from(KEY_TIME), Some(AttributeValue::Int(crate::clock::unix_now().unwrap_or(0) as i64))),
    ];
    crate::fs::unafs::relabel_move(from, to, &kv)
}

/// Undo [`set_aside`]: `held` goes back to `to` with the owner row it had, in one commit.
#[cfg(feature = "unafs")]
pub fn unset_aside(held: &str, to: &str, row: Option<&str>) -> Result<(), &'static str> {
    let mut kv: alloc::vec::Vec<(String, Option<AttributeValue>)> = alloc::vec![(String::from("owner"), row.map(|r| AttributeValue::String(String::from(r))))];
    kv.extend([KEY_NAME, KEY_ROW, KEY_UID, KEY_STORE, KEY_TIME].map(|k| (String::from(k), None)));
    crate::fs::unafs::relabel_move(held, Some(to), &kv)
}

/// The boot's own step (`pathauth::stamp_trees`): close every home an earlier kernel set aside without a seal. A folder
/// that cannot be closed is said on the wire and tried again at the next boot.
#[cfg(feature = "unafs")]
pub fn seal_older(mt: &MountTable) {
    let Ok(ents) = mt.read_dir("/home") else {
        serial_println!("[heldhome] older homes NOT looked at reason=home-listing");
        return;
    };
    let (mut sealed, mut failed) = (0u32, 0u32);
    for e in ents.iter().filter(|e| e.name.starts_with(".held-")) {
        let p = alloc::format!("/home/{}", e.name);
        if !matches!(mt.stat(&p), Ok(s) if s.kind == NodeKind::Dir) {
            continue;
        }
        let was = match mt.get_attr(&p, "owner", K) {
            Ok(AttrValue::Str(s)) if s == pathauth_core::SEALED_OWNER => continue,
            Ok(AttrValue::Str(s)) => Some(s),
            Ok(_) | Err(VfsError::Backend("no-attr")) => None,
            Err(_) => {
                failed += 1;
                continue;
            }
        };
        // `.held-<name>-<k>`; the uid is the old row's, when it names one
        let rest = &e.name[6..];
        let name = rest.rsplit_once('-').map_or(rest, |(n, _)| n);
        let uid = was.as_deref().and_then(|r| r.rsplit_once('#')).and_then(|(_, u)| u.parse().ok()).unwrap_or(0);
        match set_aside(&p, None, name, was.as_deref(), uid) {
            Ok(()) => sealed += 1,
            Err(_) => failed += 1,
        }
    }
    if sealed + failed > 0 {
        serial_println!("[heldhome] older homes sealed={} failed={}", sealed, failed);
    }
}

/// A planned stop at a named point, for the witness's power-cut legs: `true` once after [`cut_at`] armed it. Always
/// `false` in a shipped image.
pub fn cut(_point: u32) -> bool {
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    return CUT.compare_exchange(_point, 0, core::sync::atomic::Ordering::AcqRel, core::sync::atomic::Ordering::Relaxed).is_ok();
    #[cfg(not(all(feature = "witness", feature = "tests-at-boot")))]
    false
}

#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
static CUT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Arm [`cut`] at `point` (0 = disarm).
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn cut_at(point: u32) {
    CUT.store(point, core::sync::atomic::Ordering::Release);
}

/// FAT: the record of a home being set aside is written, its rename is not.
pub const CUT_PARK: u32 = 1;
/// Native: before the strip's second batch; before the one last commit.
pub const CUT_STRIP: u32 = 2;
pub const CUT_FINAL: u32 = 3;
/// FAT Put Back: the home's record is written, the rename is not.
pub const CUT_BACK: u32 = 4;
/// FAT folder move, after: the journal; `..`; the new entry; the old entry's delete; (11..=14).
pub const CUT_MOVE: u32 = 10;

// =====================================================================================================================
// The kept folders: the list an administrator sees, and the one body that acts on one of them (`kept_apply`).
//
// Who: a LOGGED-IN administrator, asked by this body itself, at the start and again at the last write
// (`users::restore_authority`; `admin_authority` alone answers yes on a machine with no store loaded). No syscall and no
// bus verb reaches it: the check is of the session, not of a caller.
// How: check everything read-only; take every owner row and grant off while the folder is still closed; check again;
// then one last write makes it the receiver's (UnaFS: one commit; FAT: see `fat_*` below).
// =====================================================================================================================

use crate::fs::fat::FatFs;
use crate::fs::users;
use alloc::string::String as Text;
use alloc::vec::Vec as List;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use pathauth_core::{Back, KeptAsk, KeptFacts, KeptNo, Offers};

/// One kept folder.
#[derive(Clone)]
pub struct Kept {
    /// Its name now, in `/home` (native) or `HOME` (FAT).
    pub leaf: Text,
    pub native: bool,
    /// `false`: a deleted account's native home, which was left at `/home/<name>`.
    pub aside: bool,
    /// The old account's name as its record gives it, made printable and at most 8 characters; empty = not known.
    pub name: Text,
    pub uid: u32,
    /// When it was set aside (unix seconds; 0 = not known).
    pub time: u64,
    /// The live account Put Back would give it to.
    pub owner: Option<Text>,
    pub offers: Offers,
}

/// What to do with a kept folder.
#[derive(Clone)]
pub enum Choice {
    Back,
    Give(Text),
    /// A new account of this name; the password, or `None` when it is chosen next (`passwd`'s prompt, or the first login).
    New(Text, Option<List<u8>>),
    Trash,
}

/// A name from the disk as it may be shown: printable ASCII, `?` for the rest, at most 8 characters.
fn shown(n: &str) -> Text {
    n.chars().take(8).map(|c| if ('!'..='~').contains(&c) { c } else { '?' }).collect()
}

fn home_native() -> bool {
    users::home_is_native_now()
}

/// The kept folders on the volume `/home` is on (a folder kept on the other volume cannot be moved here and is not
/// shown). Administrators only.
pub fn list() -> Result<List<Kept>, KeptNo> {
    users::restore_authority("home-list").ok_or(KeptNo::NotAdmin)?;
    let mut v = kept_all()?;
    v.sort_by(|a, b| a.leaf.cmp(&b.leaf));
    Ok(v)
}

fn kept_all() -> Result<List<Kept>, KeptNo> {
    let admin_open = users::session_home_open();
    let facts = KeptFacts {
        native: home_native(),
        store: 0,
        live_store: users::store_id_now(),
        uid_live: false,
        home_standing: false,
        accounts: users::user_count(),
        max_accounts: users::MAX_USERS,
        admin_home_open: admin_open,
    };
    if facts.native {
        #[cfg(feature = "unafs")]
        return native_kept(facts);
        #[cfg(not(feature = "unafs"))]
        return Ok(List::new());
    }
    fat_kept(facts)
}

/// Bytes and items in a kept folder, or `None` when it is damaged or holds more than `limit` items.
pub fn size_of(k: &Kept, limit: usize) -> Option<(u64, usize)> {
    if k.native {
        #[cfg(feature = "unafs")]
        return native_walk(&alloc::format!("/home/{}", k.leaf), Pass::Look, false, limit).ok();
        #[cfg(not(feature = "unafs"))]
        return None;
    }
    let fs = users::store_volume().ok()?;
    let top = fs.locate_in_dir(users::fat_home_dir(&fs)?, &k.leaf).ok()?.0.first_cluster();
    fat_walk(&fs, top, limit).ok().map(|w| (w.bytes, w.items))
}

/// The question for `c` on `k`: `(title, ask, lines, first button)`; the other button is Cancel, the default.
pub fn question(k: &Kept, c: &Choice) -> (&'static str, Text, Text, &'static str) {
    let me = users::session_name_text();
    let (ask, name) = match c {
        Choice::Back => (if k.offers.back == Back::Unchecked { KeptAsk::BackUnchecked } else { KeptAsk::Back }, k.owner.clone().unwrap_or_default()),
        Choice::Give(n) => (if me.as_deref() == Some(n.as_str()) { KeptAsk::GiveSelf } else { KeptAsk::Give }, n.clone()),
        Choice::New(n, _) => (KeptAsk::New, n.clone()),
        Choice::Trash => (KeptAsk::Trash, Text::new()),
    };
    let q = pathauth_core::kept_question(ask);
    (q.title, q.ask.replace("<name>", &name), q.lines.replace("<name>", &name), q.yes)
}

/// One restore at a time.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// 0 = nothing running, 1 = checking files, 2 = moving files (Settings shows it).
static STAGE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// The longest slice of the last walk, in ms.
static SLICE_MS: AtomicU64 = AtomicU64::new(0);

pub fn stage() -> u8 {
    STAGE.load(Ordering::Acquire)
}

struct Turn;

/// What the record gets when the choice that has its entry there ends badly. Asked while [`Turn`] is held: a second
/// restore, refused at once, has no part in the first one's entry.
fn record_end(r: &Result<Text, KeptNo>) {
    match r {
        _ if !RECORDED.swap(false, Ordering::AcqRel) => {}
        Ok(_) => {}
        Err(KeptNo::Unfinished) => {
            record_add("The entry above is not finished yet."); // [`move_recover`] adds how it ended
        }
        Err(_) => {
            record_add("The entry above did not finish.");
        }
    }
}

impl Turn {
    fn take() -> Option<Turn> {
        RUNNING.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).ok()?;
        SLICE_MS.store(0, Ordering::Relaxed);
        STAGE.store(1, Ordering::Release);
        Some(Turn)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        STAGE.store(0, Ordering::Release);
        RUNNING.store(false, Ordering::Release);
    }
}

/// Between two pieces of a walk: note how long the piece took and let others run.
struct Slice(u64);

impl Slice {
    fn new() -> Slice {
        Slice(crate::arch::ms())
    }
    /// A piece of work ended; breathe when the slice is past 20 ms (`always`: a native transaction just ended).
    fn edge(&mut self, always: bool) {
        let ms = crate::arch::ms().saturating_sub(self.0);
        if always || ms >= 20 {
            SLICE_MS.fetch_max(ms, Ordering::Relaxed);
            crate::arch::sched::yield_now();
            self.0 = crate::arch::ms();
        }
    }
}

/// The receiver of a folder: a live account.
#[derive(Clone)]
struct To {
    name: Text,
    uid: u32,
}

impl To {
    fn live(name: &str) -> Result<To, KeptNo> {
        users::id_of(name.as_bytes()).filter(|_| name.as_bytes() != b"root").map(|uid| To { name: Text::from(name), uid }).ok_or(KeptNo::NoSuchAccount)
    }
    #[cfg(feature = "unafs")]
    fn principal(&self) -> Text {
        alloc::format!("user:{}#{}", self.name, self.uid)
    }
    /// Asked again at the last write (measure condition 3): the same administrator session and the same account.
    fn still(&self, admin: &str) -> Result<(), KeptNo> {
        if users::restore_authority("home-restore").as_deref() != Some(admin) {
            return Err(KeptNo::NotAdmin);
        }
        if users::id_of(self.name.as_bytes()) != Some(self.uid) {
            return Err(KeptNo::NoSuchAccount);
        }
        Ok(())
    }
}

/// THE one body: give the kept folder `leaf` as `choice` says. `Ok` = the sentence to show.
pub fn kept_apply(leaf: &str, choice: Choice) -> Result<Text, KeptNo> {
    kept_apply_ref(leaf, &choice)
}

/// [`kept_apply`] for a caller that wipes the choice's password afterwards.
pub fn kept_apply_ref(leaf: &str, choice: &Choice) -> Result<Text, KeptNo> {
    let word = match choice { Choice::Back => "back", Choice::Give(_) => "give", Choice::New(..) => "new", Choice::Trash => "trash" };
    let r = apply(leaf, choice);
    let who = users::session_name_text().unwrap_or_default();
    let to = match choice { Choice::Give(n) | Choice::New(n, _) => n.as_str(), _ => "-" };
    serial_println!(
        "[heldhome] {} folder={} by={} to={} max_slice_ms={} -> {}",
        word, leaf, if who.is_empty() { "-" } else { &who }, if users::name_ok(to.as_bytes()) { to } else { "-" }, SLICE_MS.load(Ordering::Relaxed),
        match &r { Ok(_) => "ok", Err(e) => e.reason() }
    );
    r
}

fn apply(leaf: &str, choice: &Choice) -> Result<Text, KeptNo> {
    let admin = users::restore_authority("home-restore").ok_or(KeptNo::NotAdmin)?;
    let _turn = Turn::take().ok_or(KeptNo::Running)?;
    let r = apply_held(leaf, choice, &admin);
    record_end(&r);
    r
}

/// The body, with the turn held and `admin` an administrator.
fn apply_held(leaf: &str, choice: &Choice, admin: &str) -> Result<Text, KeptNo> {
    let k = kept_all()?.into_iter().find(|k| k.leaf == leaf).ok_or(KeptNo::Gone)?;
    let offered = match choice {
        Choice::Back => k.offers.back != Back::No,
        Choice::Give(_) => k.offers.give,
        Choice::New(..) if !k.offers.new => return Err(KeptNo::NoRoom),
        Choice::New(n, _) => {
            if !users::name_ok(n.as_bytes()) || n == "root" {
                return Err(KeptNo::NotOffered);
            }
            if users::id_of(n.as_bytes()).is_some() {
                return Err(KeptNo::NameTaken);
            }
            true
        }
        Choice::Trash => k.offers.trash,
    };
    if !offered {
        return Err(KeptNo::NotOffered);
    }
    let to = match choice {
        Choice::Back => To::live(k.owner.as_deref().ok_or(KeptNo::NotOffered)?)?,
        Choice::Give(n) => To::live(n)?,
        Choice::Trash => To::live(admin)?,
        Choice::New(..) => To { name: Text::new(), uid: 0 }, // made just before the last write
    };
    if k.native {
        #[cfg(feature = "unafs")]
        return native_apply(&k, choice, admin, to);
        #[cfg(not(feature = "unafs"))]
        return Err(KeptNo::NotOffered);
    }
    fat_apply(&k, choice, admin, to)
}

/// Make the account for [`Choice::New`]. Its home's name was found free before this is called.
fn make_account(name: &str, pw: &Option<List<u8>>, admin: &str) -> Result<To, KeptNo> {
    if users::restore_authority("home-restore").as_deref() != Some(admin) {
        return Err(KeptNo::NotAdmin);
    }
    let r = match pw {
        Some(p) => users::create_user(name.as_bytes(), p),
        None => users::create_user_unset(name.as_bytes()),
    };
    match r {
        Ok(uid) => Ok(To { name: Text::from(name), uid }),
        Err(users::UsersError::Exists) => Err(KeptNo::NameTaken),
        Err(users::UsersError::Full) => Err(KeptNo::NoRoom),
        Err(_) => Err(KeptNo::Busy),
    }
}

/// The last write for a new account failed: take the account away again, so that the same thing can be asked again (its
/// name would be taken). When that fails too, the account stands without the files, and the person is told what to do.
fn unmake(to: &To, why: KeptNo) -> KeptNo {
    // the account that was made here and no other: the name may be somebody else's by now
    let r = users::delete_user_as(to.name.as_bytes(), Some(to.uid));
    let gone = r.is_ok() || users::id_of(to.name.as_bytes()) != Some(to.uid);
    serial_println!("[heldhome] new account={} uid={} last write failed reason={} account_removed={} gone={}", to.name, to.uid, why.reason(), r.is_ok(), gone);
    if gone { KeptNo::Undone } else { KeptNo::AccountOnly }
}

/// The sentence for a finished choice.
fn done(choice: &Choice, to: &To, folder: &str) -> Text {
    match choice {
        Choice::Back if users::session_name_text().as_deref() == Some(to.name.as_str()) => alloc::format!("Done. {} has the home folder back. Log out and log in to open it.", to.name),
        Choice::Back => alloc::format!("Done. {} has the home folder back.", to.name),
        Choice::Give(_) => alloc::format!("Done. {} has the files in {}.", to.name, folder),
        Choice::New(..) => alloc::format!("Done. The account {} was created.", to.name),
        Choice::Trash => Text::from("Done. The files are in your Trash."),
    }
}

// ---- a native root ---------------------------------------------------------------------------------------------------

#[cfg(feature = "unafs")]
fn native_kept(facts: KeptFacts) -> Result<List<Kept>, KeptNo> {
    let mt = crate::shell::vfs_mount_table();
    let mut out = List::new();
    for (leaf, kind) in mt.read_dir_kinds("/home").map_err(|_| KeptNo::Busy)? {
        if kind != NodeKind::Dir || leaf == "." || leaf == ".." {
            continue;
        }
        let aside = leaf.starts_with(".held-");
        // a standing folder of no live account's name: a deleted account's home, left in place
        if !aside && (!users::name_ok(leaf.as_bytes()) || users::id_of(leaf.as_bytes()).is_some()) {
            continue;
        }
        let p = alloc::format!("/home/{}", leaf);
        let text = |k: &str| match mt.get_attr(&p, k, K) { Ok(AttrValue::Str(s)) => Some(s), _ => None };
        let int = |k: &str| match mt.get_attr(&p, k, K) { Ok(AttrValue::Int(i)) => i, _ => 0 };
        let (name, uid, time) = if aside {
            (text(KEY_NAME).unwrap_or_default(), int(KEY_UID) as u32, int(KEY_TIME) as u64)
        } else {
            (leaf.clone(), text("owner").as_deref().and_then(|r| r.rsplit_once('#')).and_then(|(_, u)| u.parse().ok()).unwrap_or(0), 0)
        };
        out.push(Kept { name: shown(&name), native: true, aside, uid, time, owner: None, offers: pathauth_core::kept_offers(&facts), leaf });
    }
    Ok(out)
}

#[cfg(feature = "unafs")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    /// Read-only: is everything in it its own, and is nothing open?
    Look,
    /// The same questions, and every owner row and grant goes, in the same transaction.
    Strip,
    /// Read-only again, right before the last write: and nothing carries a row.
    Bare,
}

/// Entries handled in one transaction.
#[cfg(feature = "unafs")]
const NATIVE_BATCH: usize = 8;

/// Walk the tree under `top` (the top itself is only looked up). `(bytes, items)`.
#[cfg(feature = "unafs")]
fn native_walk(top: &str, pass: Pass, put_back: bool, limit: usize) -> Result<(u64, usize), KeptNo> {
    use crate::fs::unafs::{batch_write, with_unafs_read};
    use ::unafs::FileKind;
    let id = tries(|| with_unafs_read(|fs| fs.resolve_path(top)).ok())?.map_err(|_| KeptNo::Gone)?;
    if crate::fs::openobj::native_pins(id).0 != 0 {
        return Err(KeptNo::InUse);
    }
    let mut todo: List<(u64, usize)> = alloc::vec![(id, 0)];
    let mut unlinked: alloc::collections::BTreeSet<u64> = alloc::collections::BTreeSet::new(); // objects with no parent recorded
    let (mut bytes, mut items, mut batches) = (0u64, 0usize, 0usize);
    let mut slice = Slice::new();
    while let Some((dir, depth)) = todo.pop() {
        let ents = tries(|| with_unafs_read(|fs| fs.ls(dir)).ok())?.map_err(|_| KeptNo::Damaged)?;
        slice.edge(true);
        // the same object twice in one folder (in two folders its own parent tells)
        let mut ids: List<u64> = ents.iter().map(|e| e.inode_id).collect();
        ids.sort_unstable();
        if ids.windows(2).any(|w| w[0] == w[1]) {
            return Err(KeptNo::Damaged);
        }
        for part in ents.chunks(NATIVE_BATCH) {
            // one transaction: `(id, is folder, size, has no parent)` of each entry, or why the whole folder is refused
            let look = |fs: &mut crate::fs::unafs::KernelUnaFS, strip: bool| -> Result<List<(u64, bool, u64, bool)>, KeptNo> {
                let old_volume = !fs.superblock().indexed();
                let mut out = List::new();
                for e in part {
                    let ino = fs.read_inode(e.inode_id).map_err(|_| KeptNo::Damaged)?;
                    let plain = ino.kind == e.kind && matches!(ino.kind, FileKind::File | FileKind::Directory);
                    if let Err(why) = pathauth_core::inner_link(dir, &e.name, e.inode_id, ino.parent, ino.name.as_deref(), plain) {
                        serial_println!("[heldhome] check refused id={} dir={} reason={}", e.inode_id, dir, why);
                        return Err(KeptNo::Damaged);
                    }
                    if crate::fs::openobj::native_pins(e.inode_id).0 != 0 {
                        return Err(KeptNo::InUse);
                    }
                    let gone: List<Text> = ino.attributes.keys().chain(ino.large_attributes.keys()).filter(|k| pathauth_core::inner_strip(k, put_back)).cloned().collect();
                    if pass == Pass::Bare && (!gone.is_empty() || (ino.parent == 0 && !old_volume)) {
                        return Err(KeptNo::Busy); // a row came back since the strip
                    }
                    if strip {
                        for k in &gone {
                            fs.remove_attribute(e.inode_id, k).map_err(|_| KeptNo::Full)?;
                        }
                        if ino.parent == 0 && !old_volume {
                            fs.relink(e.inode_id, dir, &e.name).map_err(|_| KeptNo::Full)?;
                        }
                    }
                    out.push((e.inode_id, ino.kind == FileKind::Directory, ino.size, ino.parent == 0));
                }
                Ok(out)
            };
            let got = if pass == Pass::Strip {
                if batches == 1 && cut(CUT_STRIP) {
                    return Err(KeptNo::Unfinished);
                }
                batches += 1;
                tries(|| batch_write(|fs| look(fs, true)))?
            } else {
                tries(|| with_unafs_read(|fs| look(fs, false)).ok())?
            }?;
            slice.edge(true);
            for (id, folder, size, no_parent) in got {
                if no_parent && !unlinked.insert(id) {
                    return Err(KeptNo::Damaged);
                }
                items += 1;
                if items > limit {
                    return Err(KeptNo::Busy);
                }
                if folder {
                    if depth + 1 >= pathauth_core::KEPT_DEPTH {
                        return Err(KeptNo::Damaged);
                    }
                    todo.push((id, depth + 1));
                } else {
                    bytes += size;
                }
            }
        }
    }
    Ok((bytes, items))
}

/// Ask a busy volume a few times (`None` = no answer).
#[cfg(feature = "unafs")]
fn tries<R>(mut f: impl FnMut() -> Option<R>) -> Result<R, KeptNo> {
    for n in 0..5u64 {
        if let Some(r) = f() {
            return Ok(r);
        }
        let until = crate::arch::ms() + 20 * (n + 1);
        let mut turns = 0u32;
        while crate::arch::ms() < until && turns < 1_000_000 {
            crate::arch::sched::yield_now();
            turns += 1;
        }
    }
    Err(KeptNo::Busy)
}

#[cfg(feature = "unafs")]
fn native_apply(k: &Kept, choice: &Choice, admin: &str, mut to: To) -> Result<Text, KeptNo> {
    let mt = crate::shell::vfs_mount_table();
    if !matches!(mt.write_veto("/home"), Ok(None)) {
        return Err(KeptNo::ReadOnly);
    }
    // 1. closed first: a deleted account's home that was left in place, or one an earlier kernel did not seal
    let mut at = alloc::format!("/home/{}", k.leaf);
    let was = match mt.get_attr(&at, "owner", K) {
        Ok(AttrValue::Str(s)) => Some(s),
        Ok(_) | Err(VfsError::Backend("no-attr")) => None,
        Err(_) => return Err(KeptNo::Busy),
    };
    if was.as_deref() != Some(pathauth_core::SEALED_OWNER) {
        let held = if k.aside { None } else { Some((0..100).map(|n| alloc::format!("/home/.held-{}-{}", k.leaf, n)).find(|h| mt.stat(h).is_err()).ok_or(KeptNo::Full)?) };
        set_aside(&at, held.as_deref(), &k.name, was.as_deref(), k.uid).map_err(|_| KeptNo::Busy)?;
        at = held.unwrap_or(at);
    }
    // 2. everything in it is its own, and nothing is open
    let (bytes, items) = native_walk(&at, Pass::Look, false, usize::MAX)?;
    // 3. the receiver's place
    let place = match choice {
        Choice::Back => return Err(KeptNo::NotOffered), // never on a native root (`kept_offers`)
        Choice::New(n, _) => {
            if !matches!(mt.stat(&alloc::format!("/home/{}", n)), Err(VfsError::NoSuchPath)) {
                return Err(KeptNo::NameTaken); // a deleted account's folder may stand there
            }
            Text::from("/home")
        }
        Choice::Give(_) | Choice::Trash => {
            users::ensure_home(to.name.as_bytes()).map_err(|_| KeptNo::HomeClosed)?;
            let home = alloc::format!("/home/{}", to.name);
            if matches!(choice, Choice::Trash) {
                let td = trash_core::trash_dir(&home);
                match mt.stat(&td) {
                    Ok(s) if s.kind == NodeKind::Dir => {}
                    Err(VfsError::NoSuchPath) => mt.create(&td, NodeKind::Dir, K).map(|_| ()).map_err(|_| KeptNo::Busy)?,
                    _ => return Err(KeptNo::HomeClosed),
                }
                td
            } else {
                home
            }
        }
    };
    // 4. every row inside goes, while the folder is still closed
    STAGE.store(2, Ordering::Release);
    native_walk(&at, Pass::Strip, false, usize::MAX)?;
    if let Choice::New(..) = choice {
        native_settings_aside(&mt, &at)?;
    }
    native_walk(&at, Pass::Bare, false, usize::MAX)?;
    // 5. the name it takes
    let base = if k.name.is_empty() { Text::from("Files from earlier") } else { alloc::format!("Files from {}", k.name) };
    let (leaf, dst) = match choice {
        Choice::New(n, _) => (n.clone(), alloc::format!("/home/{}", n)),
        _ => (1..=pathauth_core::EARLIER_MAX)
            .map(|n| if n == 1 { base.clone() } else { alloc::format!("{} ({})", base, n) })
            .map(|l| (l.clone(), alloc::format!("{}/{}", place, l)))
            .find(|(_, p)| matches!(mt.stat(p), Err(VfsError::NoSuchPath)))
            .ok_or(KeptNo::NameTaken)?,
    };
    if let Choice::New(n, pw) = choice {
        to = make_account(n, pw, admin)?;
    }
    // 6. asked again, then ONE commit: the receiver's row and the new place
    let mut kv: List<(String, Option<AttributeValue>)> = alloc::vec![(String::from("owner"), Some(AttributeValue::String(to.principal())))];
    kv.extend([KEY_NAME, KEY_ROW, KEY_UID, KEY_STORE, KEY_TIME].map(|k| (String::from(k), None)));
    if let Choice::Trash = choice {
        use trash_core::{ATTR_KEY_TRASH_BY, ATTR_KEY_TRASH_ORIGIN, ATTR_KEY_TRASH_TIME};
        kv.push((String::from(ATTR_KEY_TRASH_ORIGIN), Some(AttributeValue::String(alloc::format!("/home/{}/{}", to.name, leaf)))));
        kv.push((String::from(ATTR_KEY_TRASH_TIME), Some(AttributeValue::Int(crate::clock::unix_now().unwrap_or(0) as i64))));
        kv.push((String::from(ATTR_KEY_TRASH_BY), Some(AttributeValue::String(to.name.clone()))));
    }
    let last = || -> Result<(), KeptNo> {
        to.still(admin)?;
        record(k, choice, admin, &to)?;
        if cut(CUT_FINAL) {
            return Err(KeptNo::Unfinished);
        }
        crate::fs::unafs::relabel_move(&at, Some(&dst), &kv).map_err(|e| match e {
            "exists" => KeptNo::NameTaken,
            "write" => KeptNo::Full,
            _ => KeptNo::Busy,
        })
    };
    if let Err(e) = last() {
        return Err(if matches!(choice, Choice::New(..)) { unmake(&to, e) } else { e });
    }
    serial_println!("[heldhome] moved from={} to={} owner={} items={} bytes={} commits=1", at, dst, to.principal(), items, bytes);
    if let Choice::Trash = choice {
        crate::fs::trash::changed();
    }
    if let (Choice::Give(_), true) = (choice, to.name != admin) {
        given_note(to.uid, &leaf);
    }
    Ok(done(choice, &to, &leaf))
}

/// A new account does not start with the old one's settings folder: it holds login items, trusted programs and network
/// permissions. The folder is kept beside it as `settings.old`.
#[cfg(feature = "unafs")]
fn native_settings_aside(mt: &MountTable, at: &str) -> Result<(), KeptNo> {
    let s = alloc::format!("{}/settings", at);
    match mt.stat(&s) {
        Err(VfsError::NoSuchPath) => return Ok(()),
        Ok(_) => {}
        Err(_) => return Err(KeptNo::Busy),
    }
    let to = (1..100).map(|n| if n == 1 { alloc::format!("{}.old", s) } else { alloc::format!("{}.old{}", s, n) }).find(|p| matches!(mt.stat(p), Err(VfsError::NoSuchPath))).ok_or(KeptNo::NameTaken)?;
    mt.rename(&s, &to, K).map_err(|_| KeptNo::Busy)
}

// ---- a FAT -----------------------------------------------------------------------------------------------------------

fn fat_kept(facts: KeptFacts) -> Result<List<Kept>, KeptNo> {
    let fs = users::store_volume().map_err(|_| KeptNo::Busy)?;
    let Some(home) = users::fat_home_dir(&fs) else { return Ok(List::new()) };
    let mut out = List::new();
    for e in fs.read_dir(home).map_err(|_| KeptNo::Busy)? {
        let Some(uid) = pathauth_core::parked_uid(e.name()).filter(|_| e.is_dir) else { continue };
        let rec = users::held_rec_read(&fs, e.name());
        let owner = users::account_of_uid(uid);
        let f = KeptFacts {
            store: rec.as_ref().map_or(0, |r| r.store),
            uid_live: owner.is_some(),
            home_standing: owner.as_deref().is_some_and(|n| !matches!(fs.locate_in_dir(home, n), Err(crate::fs::fat::FatError::NotFound))),
            ..facts
        };
        let offers = pathauth_core::kept_offers(&f);
        out.push(Kept {
            leaf: Text::from(e.name()),
            native: false,
            aside: true,
            name: rec.as_ref().map(|r| shown(r.name())).unwrap_or_default(),
            uid,
            time: rec.as_ref().map_or(0, |r| r.time),
            owner: owner.filter(|_| offers.back != Back::No),
            offers,
        });
    }
    Ok(out)
}

/// What a walk of a FAT folder found.
struct FatTree {
    bytes: u64,
    items: usize,
    /// One bit per cluster that holds directory entries of the tree.
    dirs: List<u64>,
}

fn bit(b: &[u64], c: u32) -> bool {
    b.get(c as usize / 64).is_some_and(|w| w >> (c % 64) & 1 == 1)
}

/// Read-only: every folder and file under the folder at cluster `top` has clusters of its own. No cluster twice (two
/// names on one chain, a loop), no folder at cluster 0, names that are names.
fn fat_walk(fs: &FatFs, top: u32, limit: usize) -> Result<FatTree, KeptNo> {
    let words = fs.volume_fingerprint().1 as usize / 64 + 2;
    if words > 512 * 1024 {
        return Err(KeptNo::NotOffered); // over 33 million clusters: the check would need more than 4 MB twice
    }
    let bits = || -> Result<List<u64>, KeptNo> {
        let mut v = List::new();
        v.try_reserve_exact(words).map_err(|_| KeptNo::Busy)?; // no memory: refused, never an allocation panic
        v.resize(words, 0);
        Ok(v)
    };
    let mut seen = bits()?;
    let mut t = FatTree { bytes: 0, items: 0, dirs: bits()? };
    let bad = |why: &str, name: &str| {
        serial_println!("[heldhome] check refused name={} reason={}", shown(name), why);
        KeptNo::Damaged
    };
    let mut todo: List<(u32, usize)> = alloc::vec![(top, 0)];
    let mut slice = Slice::new();
    while let Some((dir, depth)) = todo.pop() {
        if !fs.dir_names_itself(dir) {
            return Err(bad("not-a-folder", "."));
        }
        for c in fs.chain_clusters(dir).map_err(|_| bad("chain", "."))? {
            if bit(&seen, c) || c as usize / 64 >= words {
                return Err(bad("cluster-twice", "."));
            }
            seen[c as usize / 64] |= 1 << (c % 64);
            t.dirs[c as usize / 64] |= 1 << (c % 64);
        }
        for e in fs.read_dir(dir).map_err(|_| KeptNo::Damaged)? {
            let n = e.name();
            if n == "." || n == ".." {
                continue;
            }
            if !pathauth_core::inner_name_ok(n) {
                return Err(bad("bad-name", n));
            }
            t.items += 1;
            if t.items > limit {
                return Err(KeptNo::Busy);
            }
            let fc = e.first_cluster();
            if e.is_dir {
                if fc < 2 || bit(&seen, fc) {
                    return Err(bad("folder-loop", n));
                }
                if depth + 1 >= pathauth_core::KEPT_DEPTH {
                    return Err(bad("too-deep", n));
                }
                todo.push((fc, depth + 1));
                continue;
            }
            t.bytes += e.size as u64;
            if fc == 0 && e.size == 0 {
                continue;
            }
            let chain = if fc < 2 { List::new() } else { fs.chain_clusters(fc).map_err(|_| bad("chain", n))? };
            if (chain.len() as u64) * (fs.cluster_size() as u64) < e.size as u64 {
                return Err(bad("short-chain", n));
            }
            for c in chain {
                if bit(&seen, c) || c as usize / 64 >= words {
                    return Err(bad("cluster-twice", n));
                }
                seen[c as usize / 64] |= 1 << (c % 64);
            }
            slice.edge(false);
        }
        slice.edge(false);
    }
    Ok(t)
}

fn fat_no(e: crate::fs::fat::FatError) -> KeptNo {
    match e {
        crate::fs::fat::FatError::NoSpace => KeptNo::Full,
        crate::fs::fat::FatError::BadChain => KeptNo::Damaged,
        _ => KeptNo::Busy,
    }
}

fn fat_apply(k: &Kept, choice: &Choice, admin: &str, mut to: To) -> Result<Text, KeptNo> {
    let fs = users::store_volume().map_err(|_| KeptNo::Busy)?;
    if fs.write_veto().is_some() {
        return Err(KeptNo::ReadOnly);
    }
    if !move_recover(&fs) {
        return Err(KeptNo::Unfinished);
    }
    let home = users::fat_home_dir(&fs).ok_or(KeptNo::Gone)?;
    let top = fs.locate_in_dir(home, &k.leaf).map_err(|_| KeptNo::Gone)?.0.first_cluster();
    crate::fs::fat::flush_pending_dirent();
    // 1. everything in it is its own, and nothing is open
    let tree = fat_walk(&fs, top, usize::MAX)?;
    let inside = |lba: u64| fs.lba_cluster(lba).is_some_and(|c| bit(&tree.dirs, c));
    if crate::fs::openobj::fat_pinned(fs.source()).iter().any(|&(lba, cl)| cl == top || inside(lba)) {
        return Err(KeptNo::InUse);
    }
    // 2. the receiver's place is ready
    let trash = matches!(choice, Choice::Trash);
    let mut place = 0u32;
    match choice {
        Choice::Back => {}
        Choice::New(n, _) => {
            if !matches!(fs.locate_in_dir(home, n), Err(crate::fs::fat::FatError::NotFound)) {
                return Err(KeptNo::NameTaken);
            }
        }
        Choice::Give(_) | Choice::Trash => {
            users::ensure_home(to.name.as_bytes()).map_err(|_| KeptNo::HomeClosed)?;
            place = fs.locate_in_dir(home, &to.name).ok().filter(|(d, _, _)| d.is_dir).ok_or(KeptNo::HomeClosed)?.0.first_cluster();
            if trash {
                place = match fs.locate_in_dir(place, trash_core::TRASH_DIR_NAME) {
                    Ok((d, _, _)) if d.is_dir => d.first_cluster(),
                    Err(crate::fs::fat::FatError::NotFound) => fs.create_dir(place, trash_core::TRASH_DIR_NAME).map_err(fat_no)?.0.first_cluster(),
                    _ => return Err(KeptNo::HomeClosed),
                };
            }
            if place < 2 {
                return Err(KeptNo::HomeClosed);
            }
        }
    }
    // 3. the rows that name a file in it by its place in its folder (aarch64) go while it is still closed
    STAGE.store(2, Ordering::Release);
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    if fs.source() == crate::fs::fat::BlockSource::Default && !crate::arch::syscall::owned_rows_clear(&fs, &inside) {
        return Err(KeptNo::Busy);
    }
    // 4. asked again, then the move
    let leaf = match choice {
        Choice::Back => {
            to.still(admin)?;
            record(k, choice, admin, &to)?;
            users::homeuid_bind(&fs, &to.name, to.uid).map_err(|_| KeptNo::Busy)?;
            if cut(CUT_BACK) {
                return Err(KeptNo::Unfinished);
            }
            fs.rename_entry(home, &k.leaf, &to.name).map_err(fat_no)?;
            users::held_rec_drop(&fs, &k.leaf);
            to.name.clone()
        }
        Choice::New(n, pw) => {
            to = make_account(n, pw, admin)?;
            let (mut settings, mut bound): (Option<Text>, bool) = (None, false);
            let mut last = || -> Result<(), KeptNo> {
                to.still(admin)?;
                record(k, choice, admin, &to)?;
                settings = fat_settings_aside(&fs, top)?;
                bound = true;
                users::homeuid_bind(&fs, &to.name, to.uid).map_err(|_| KeptNo::Busy)?;
                if cut(CUT_FINAL) {
                    return Err(KeptNo::Unfinished);
                }
                fs.rename_entry(home, &k.leaf, &to.name).map(|_| ()).map_err(fat_no)
            };
            if let Err(e) = last() {
                // a rename that answered with an error may still have landed: then the restore is done
                if !fs.locate_in_dir(home, &to.name).is_ok_and(|(d, _, _)| d.is_dir && d.first_cluster() == top) {
                    if let Some(s) = settings {
                        if fs.rename_entry(top, &s, "SETTINGS").is_err() {
                            serial_println!("[heldhome] settings NOT put back folder={} name={}", k.leaf, s);
                        }
                    }
                    if bound {
                        users::homeuid_unbind(&fs, &to.name);
                    }
                    return Err(unmake(&to, e));
                }
            }
            users::held_rec_drop(&fs, &k.leaf);
            to.name.clone()
        }
        Choice::Give(_) | Choice::Trash => {
            let leaf = (1..=pathauth_core::EARLIER_MAX)
                .map(|n| Text::from_utf8_lossy(&pathauth_core::earlier_leaf(n)).into_owned())
                .find(|l| matches!(fs.locate_in_dir(place, l), Err(crate::fs::fat::FatError::NotFound)))
                .ok_or(KeptNo::NameTaken)?;
            to.still(admin)?;
            record(k, choice, admin, &to)?;
            fat_move(&fs, home, &k.leaf, top, &to.name, trash, place, &leaf)?;
            leaf
        }
    };
    serial_println!("[heldhome] moved from=HOME/{} to={} account={} uid={} items={} bytes={}", k.leaf, leaf, to.name, to.uid, tree.items, tree.bytes);
    if trash {
        let h = alloc::format!("/home/{}", to.name);
        let line = trash_core::render_index(&[trash_core::Entry { orig: alloc::format!("{}/{}", h, leaf), name: leaf.clone(), when: crate::clock::unix_now().unwrap_or(0), by: Text::new(), id: None }]);
        if users::fat_append(&fs, place, trash_core::INDEX, line.as_bytes()).is_err() {
            serial_println!("[heldhome] trash index NOT written name={} (the files are there; the Trash cannot say where they came from)", leaf);
        }
        crate::fs::trash::changed();
    }
    if let (Choice::Give(_), true) = (choice, to.name != admin) {
        given_note(to.uid, &leaf);
    }
    Ok(done(choice, &to, &leaf))
}

/// [`native_settings_aside`]'s FAT twin: `SETTINGS` in the folder at `top` becomes `SETTINGS.OLD`. The name it took, if
/// there was one.
fn fat_settings_aside(fs: &FatFs, top: u32) -> Result<Option<Text>, KeptNo> {
    use crate::fs::fat::FatError;
    match fs.locate_in_dir(top, "settings") {
        Err(FatError::NotFound) => return Ok(None),
        Ok(_) => {}
        Err(e) => return Err(fat_no(e)),
    }
    let to = (0..100).map(|n| if n == 0 { Text::from("SETTINGS.OLD") } else { alloc::format!("SETTINGS.O{:02}", n) }).find(|l| matches!(fs.locate_in_dir(top, l), Err(FatError::NotFound))).ok_or(KeptNo::NameTaken)?;
    fs.rename_entry(top, "settings", &to).map_err(fat_no)?;
    Ok(Some(to))
}

const JOURNAL: &str = "$MOVE";

/// The account whose home stays closed while a folder move cannot be finished (`Some("")`: any restore waits).
static MOVE_WAITS: crate::sync::Mutex<Option<Text>> = crate::sync::Mutex::new(None);

/// May `name`'s home be used: no unfinished folder move ends in it? Tries to finish one first.
pub fn move_settled(fs: &FatFs, name: &str) -> bool {
    if !MOVE_WAITS.lock().as_ref().is_some_and(|w| w.is_empty() || w.eq_ignore_ascii_case(name)) {
        return true;
    }
    move_recover(fs)
}

/// Move the folder `old` (first cluster `top`) from `HOME` into the folder at `place` as `leaf`. Its clusters never move
/// and are never freed. The journal goes first; every state after it is finished or undone by [`move_recover`].
#[allow(clippy::too_many_arguments)]
fn fat_move(fs: &FatFs, home: u32, old: &str, top: u32, acct: &str, trash: bool, place: u32, leaf: &str) -> Result<(), KeptNo> {
    let rec = pathauth_core::MoveRec::new(old, acct, trash, leaf, top).ok_or(KeptNo::NotOffered)?;
    fs.reserve_slot(place).map_err(fat_no)?; // a full disk is met here, before anything changes
    let dir = users::held_dir_fc(fs, true).ok().flatten().ok_or(KeptNo::Busy)?;
    let steps = || -> Result<bool, crate::fs::fat::FatError> {
        use crate::fs::fat::FatError;
        if users::fat_write_in(fs, dir, JOURNAL, &rec.encode()).is_err() {
            return Err(FatError::Io);
        }
        if cut(CUT_MOVE + 1) {
            return Ok(false);
        }
        fs.set_dotdot(top, place)?;
        if cut(CUT_MOVE + 2) {
            return Ok(false);
        }
        let (_, lba, off) = fs.locate_in_dir(home, old)?;
        fs.link_dir(place, leaf, lba, off)?;
        if cut(CUT_MOVE + 3) {
            return Ok(false);
        }
        fs.mark_dir_deleted(lba, off)?;
        if cut(CUT_MOVE + 4) {
            return Ok(false);
        }
        users::fat_drop_in(fs, dir, JOURNAL);
        users::held_rec_drop(fs, old);
        Ok(true)
    };
    match steps() {
        Ok(true) => return Ok(()),
        Ok(false) => return Err(KeptNo::Unfinished), // the witness's planned stop
        Err(e) => serial_println!("[heldhome] move step failed reason={:?} (finished or undone now)", e),
    }
    if !recover(fs, false) {
        return Err(KeptNo::Unfinished); // the entry is ended by the caller, or later by [`move_recover`]
    }
    match fs.locate_in_dir(place, leaf) {
        Ok((d, _, _)) if d.first_cluster() == top => Ok(()),
        _ => Err(KeptNo::Busy),
    }
}

/// Finish or undo a folder move that was cut (`users::store_settle_owed`, before any login; and before any new restore). The
/// journal is trusted for nothing that can be looked at: the first clusters are compared, the folder must name itself,
/// only a name of a set-aside home's shape is ever marked deleted, and no cluster is freed. `false`: it has to wait; new
/// restores are refused and the receiver's home stays closed (deleting there would free clusters the old name holds).
pub fn move_recover(fs: &FatFs) -> bool {
    recover(fs, true)
}

/// `say`: the record is told how the move ended (not when the restore that began it is still running: it says so itself).
fn recover(fs: &FatFs, say: bool) -> bool {
    use crate::fs::fat::FatError;
    use pathauth_core::MoveFix;
    let done = |fix: &str| {
        *MOVE_WAITS.lock() = None;
        if !fix.is_empty() {
            serial_println!("[heldhome] move recovered fix={}", fix);
        }
        true
    };
    // the move began in this run of the system, or before it started
    let when = if MOVE_WAITS.lock().is_some() { "later" } else { "after a restart" };
    let tell = |dir: u32, what: Text| {
        if say && record_put(fs, dir, &record_line(&what)).is_err() {
            serial_println!("[heldhome] record NOT written: {}", what); // the folder comes first: nobody's home waits for the record
        }
    };
    let wait = |acct: &str, why: &str| {
        serial_println!("[heldhome] move NOT recovered reason={} (kept as it is; restores wait)", why);
        *MOVE_WAITS.lock() = Some(Text::from(acct));
        false
    };
    let dir = match users::held_dir_fc(fs, false) {
        Ok(Some(d)) => d,
        Ok(None) => return done(""),
        Err(_) => return wait("", "store"),
    };
    let raw = match users::fat_read_in(fs, dir, JOURNAL, 4096) {
        Ok(None) => return done(""),
        Ok(Some(b)) => b,
        Err(_) => return wait("", "journal-read"),
    };
    let Some(rec) = pathauth_core::MoveRec::decode(&raw) else {
        // torn: it is written before anything changes, so nothing moved
        if fs.write_veto().is_none() {
            tell(dir, alloc::format!("Nothing was moved: undone {}.", when));
            users::fat_drop_in(fs, dir, JOURNAL);
        }
        return done("torn-journal-dropped");
    };
    if fs.write_veto().is_some() {
        return wait(rec.acct(), "read-only");
    }
    let Some(home) = users::fat_home_dir(fs) else { return wait(rec.acct(), "home") };
    let find = |d: Option<u32>, l: &str| -> Result<Option<(u32, u64, usize)>, FatError> {
        match d {
            None => Ok(None),
            Some(d) => match fs.locate_in_dir(d, l) {
                Ok((e, lba, off)) => Ok(e.is_dir.then_some((e.first_cluster(), lba, off))),
                Err(FatError::NotFound) => Ok(None),
                Err(e) => Err(e),
            },
        }
    };
    let look = || -> Result<_, FatError> {
        let old = find(Some(home), rec.old())?;
        let mut d = find(Some(home), rec.acct())?.map(|e| e.0);
        if rec.trash {
            d = find(d, trash_core::TRASH_DIR_NAME)?.map(|e| e.0);
        }
        Ok((old, find(d, rec.new_leaf())?))
    };
    let Ok((old, new)) = look() else { return wait(rec.acct(), "lookup") };
    let fix = pathauth_core::move_fix(&rec, old.map(|e| e.0), new.map(|e| e.0), fs.dir_names_itself(rec.cluster));
    let ok = match (fix, old) {
        (MoveFix::Keep, _) => return wait(rec.acct(), "folder-unsound"),
        (MoveFix::SetBack, _) => fs.set_dotdot(rec.cluster, home).is_ok(),
        (MoveFix::FinishDelete, Some((_, lba, off))) => fs.mark_dir_deleted(lba, off).is_ok(),
        _ => true,
    };
    if !ok {
        return wait(rec.acct(), "write");
    }
    // told before the journal goes: a power cut between the two says it twice, never not at all
    tell(dir, match fix {
        MoveFix::SetBack => alloc::format!("The files for {} were not moved: undone {}.", rec.acct(), when),
        MoveFix::Drop if new.map(|e| e.0) != Some(rec.cluster) => alloc::format!("The files for {} are at neither place: looked for {}.", rec.acct(), when),
        _ => alloc::format!("The files for {} were moved: finished {}.", rec.acct(), when),
    });
    users::fat_drop_in(fs, dir, JOURNAL);
    if fix != MoveFix::SetBack && matches!(fs.locate_in_dir(home, rec.old()), Err(FatError::NotFound)) {
        users::held_rec_drop(fs, rec.old());
    }
    done(match fix { MoveFix::SetBack => "set-back", MoveFix::FinishDelete => "finished", _ => "journal-dropped" })
}

// ---- the receiver is told at the next login ------------------------------------------------------------------------------

fn given_leaf(uid: u32) -> Text {
    alloc::format!("{:08X}.GIV", uid)
}

/// Remember that `uid` was given `folder` (kernel-only: a leaf of `/system` on a native root, `HCRON/HELDHOME` on a FAT).
fn given_note(uid: u32, folder: &str) {
    let ok = if home_native() {
        crate::fs::sysleaf::write(&given_leaf(uid), folder.as_bytes()).is_ok()
    } else {
        users::store_volume().ok().is_some_and(|fs| matches!(users::held_dir_fc(&fs, true), Ok(Some(d)) if users::fat_write_in(&fs, d, &given_leaf(uid), folder.as_bytes()).is_ok()))
    };
    if !ok {
        serial_println!("[heldhome] note NOT kept uid={} (the receiver is not told at login)", uid);
    }
}

/// At `uid`'s login: say once that an administrator gave them files, and where they are.
pub fn given_say(uid: u32) {
    let leaf = given_leaf(uid);
    let got = if home_native() {
        match crate::fs::sysleaf::read(&leaf, 64) {
            crate::fs::sysleaf::Leaf::Kernel(b) => {
                let _ = crate::fs::sysleaf::unlink(&leaf);
                Some(b)
            }
            _ => None,
        }
    } else {
        users::store_volume().ok().and_then(|fs| {
            let d = users::held_dir_fc(&fs, false).ok()??;
            let b = users::fat_read_in(&fs, d, &leaf, 64).ok()??;
            users::fat_drop_in(&fs, d, &leaf);
            Some(b)
        })
    };
    let Some(b) = got else { return };
    let folder: Text = Text::from_utf8_lossy(&b).chars().take(24).map(|c| if (' '..='~').contains(&c) { c } else { '?' }).collect();
    let n = &pathauth_core::FILES_ADDED;
    serial_println!("[heldhome] given said uid={} folder={}", uid, folder);
    users::screen_notice(n.title.as_bytes(), n.text.replace(n.fill.0, &folder).as_bytes());
}

// ---- the shell's `homes` ----------------------------------------------------------------------------------------------

/// Items counted for a size before the list says nothing about it.
pub const SIZE_LIMIT: usize = 20_000;

/// `12 KB`, `3.4 MB`.
pub fn size_text(b: u64) -> Text {
    const K: u64 = 1024;
    let t = |u: u64, w: &str| alloc::format!("{}.{} {}", b / u, b % u * 10 / u, w);
    if b < K * K { alloc::format!("{} KB", b.div_ceil(K)) } else if b < K * K * K { t(K * K, "MB") } else { t(K * K * K, "GB") }
}

/// The three parts of a row: the account it was, its size (empty = not known), when it was set aside (empty = it was
/// not, or there was no clock).
pub fn row_text(k: &Kept, size: Option<(u64, usize)>) -> (Text, Text, Text) {
    let name = if k.name.is_empty() { Text::from("Unknown account") } else { k.name.clone() };
    let when = if k.aside && k.time > 0 {
        let (y, m, d, _, _, _) = crate::clock::civil_from_unix(k.time);
        alloc::format!("set aside {}-{:02}-{:02}", y, m, d)
    } else {
        Text::new()
    };
    (name, size.map(|s| size_text(s.0)).unwrap_or_default(), when)
}

/// The shell's open question: who was asked, the folder, the choice, and what has been typed.
struct Waiting {
    admin: Text,
    leaf: Text,
    choice: Choice,
    typed: Text,
}

static ASKED: crate::sync::Mutex<Option<Waiting>> = crate::sync::Mutex::new(None);
/// `homes new` after its yes: the folder, while the password prompt is up.
static NEW_LEAF: crate::sync::Mutex<Option<Text>> = crate::sync::Mutex::new(None);

pub const NOTHING_CHANGED: &str = "Nothing was changed.";
const USAGE: &str = "usage: homes | homes back <n> | homes give <n> <account> | homes new <n> <name> | homes trash <n> | homes log";

fn row_line(i: usize, k: &Kept) -> Text {
    let (name, size, when) = row_text(k, size_of(k, SIZE_LIMIT));
    let mut l = alloc::format!("{}  {}", i + 1, name);
    for p in [size, when] {
        if !p.is_empty() {
            l.push_str("  ");
            l.push_str(&p);
        }
    }
    l
}

/// `homes`: the kept folders; `homes back|give|new|trash <n> ...` asks its question, and only `yes` goes on.
pub fn homes(args: &[&str], console: &mut crate::console::Console) {
    let kept = match list() {
        Ok(v) => v,
        Err(e) => return console.println(e.words()),
    };
    let Some(word) = args.first() else {
        if kept.is_empty() {
            return console.println("No kept folders.");
        }
        console.println(&alloc::format!("Kept folders ({})", kept.len()));
        for (i, k) in kept.iter().enumerate() {
            console.println(&row_line(i, k));
        }
        return;
    };
    if *word == "log" && args.len() == 1 {
        return match record_read() {
            Ok(b) if b.is_empty() => console.println("Nothing has been given back yet."),
            Ok(b) => b.lines().rev().take(20).collect::<List<_>>().into_iter().rev().for_each(|l| console.println(l)),
            Err(e) => console.println(e.words()),
        };
    }
    let who = args.get(2).map(|n| Text::from(*n));
    let choice = match (*word, who, args.len()) {
        ("back", None, 2) => Choice::Back,
        ("give", Some(n), 3) => Choice::Give(n),
        ("new", Some(n), 3) => Choice::New(n, None),
        ("trash", None, 2) => Choice::Trash,
        _ => return console.println(USAGE),
    };
    let Some((i, k)) = args[1].parse::<usize>().ok().and_then(|n| n.checked_sub(1)).and_then(|i| kept.get(i).map(|k| (i, k))) else {
        return console.println(KeptNo::Gone.words());
    };
    let no = match &choice {
        Choice::Back if k.offers.back == Back::No => Some(KeptNo::NotOffered),
        Choice::Give(n) if To::live(n).is_err() => Some(KeptNo::NoSuchAccount),
        Choice::New(..) if !k.offers.new => Some(KeptNo::NoRoom),
        Choice::New(n, _) if users::id_of(n.as_bytes()).is_some() || n == "root" => Some(KeptNo::NameTaken),
        Choice::New(n, _) if !users::name_ok(n.as_bytes()) => return console.println("Name: a-z 0-9 _ - , letter first, 8 max"),
        Choice::Trash if !k.offers.trash => return console.println(NO_TRASH),
        _ => None,
    };
    if let Some(no) = no {
        return console.println(no.words());
    }
    let Some(admin) = users::session_name_text() else { return console.println(KeptNo::NotAdmin.words()) };
    let (_, ask, lines, _) = question(k, &choice);
    console.println(&row_line(i, k));
    console.println(&ask);
    for l in lines.split('\n') {
        console.println(l);
    }
    console.println("Type yes to go on:");
    *ASKED.lock() = Some(Waiting { admin, leaf: k.leaf.clone(), choice, typed: Text::new() });
}

pub const NO_TRASH: &str = "Trash is not available while your own home is closed.";

/// A key for the open question (`users::prompt_key`, ahead of the shell's line). Its answers are `prompt_key`'s; `None` =
/// no question is open.
pub fn ask_key(c: u8, console: &mut crate::console::Console) -> Option<u8> {
    let mut g = ASKED.lock();
    let w = g.as_mut()?;
    match c {
        0x20..=0x7e if w.typed.len() < 16 => w.typed.push(c as char),
        8 | 0x7f => {
            w.typed.pop();
        }
        0x03 | 0x1b | b'\n' | b'\r' => {
            let w = g.take()?;
            drop(g);
            let yes = matches!(c, b'\n' | b'\r') && w.typed.trim() == "yes" && users::session_name_text().as_deref() == Some(w.admin.as_str());
            if !yes {
                console.println(NOTHING_CHANGED);
            } else if let Choice::New(n, _) = &w.choice {
                *NEW_LEAF.lock() = Some(w.leaf);
                users::homes_password_begin(n, console);
            } else {
                apply_said(&w.leaf, w.choice, console);
            }
            return Some(2);
        }
        _ => {}
    }
    Some(1)
}

/// Do it off the drawing task where there is a worker and the shell window takes lines from one; else here.
fn apply_said(leaf: &str, mut choice: Choice, console: &mut crate::console::Console) {
    fn said(r: Result<Text, KeptNo>) -> Text {
        r.unwrap_or_else(|e| Text::from(e.words()))
    }
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    {
        let l = Text::from(leaf);
        let job: Job = alloc::boxed::Box::new(move || {
            let r = kept_apply_ref(&l, &choice);
            wipe(&mut choice);
            crate::shelltask::out(&said(r));
        });
        if let Err(job) = post(job) {
            job();
        }
        let _ = console;
    }
    #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
    {
        let r = kept_apply_ref(leaf, &choice);
        wipe(&mut choice);
        console.println(&said(r));
    }
}

/// Work for the `kept-homes` task.
pub type Job = alloc::boxed::Box<dyn FnOnce() + Send>;
static JOB: crate::sync::Mutex<Option<Job>> = crate::sync::Mutex::new(None);

/// Run `f` on a worker core (its own task: a program's or the shell's Ctrl-C does not end it). `Err(f)`: there is no such
/// core, or its last job has not been taken yet; the caller runs it.
pub fn post(f: Job) -> Result<(), Job> {
    #[cfg(target_arch = "x86_64")]
    let cpu = crate::arch::smp::worker_cpu(0);
    #[cfg(target_arch = "aarch64")]
    let cpu = crate::arch::sched::worker_cpu_apart();
    let Some(cpu) = cpu else { return Err(f) };
    {
        let mut g = JOB.lock();
        if g.is_some() {
            return Err(f);
        }
        *g = Some(f);
    }
    fn run(_: usize) {
        let f = JOB.lock().take();
        if let Some(f) = f {
            f();
        }
    }
    #[cfg(target_arch = "x86_64")]
    crate::arch::sched::spawn("kept-homes", run, 0, cpu, crate::arch::sched::PRIO_NORMAL);
    #[cfg(target_arch = "aarch64")]
    let _ = crate::arch::sched::spawn("kept-homes", run, 0, cpu);
    Ok(())
}

/// The password prompt ended. `None`: it was not `homes new`'s. The password is `Err` when it was cancelled or did not
/// match.
pub fn new_password(name: &[u8], pw: Result<&[u8], &'static str>, console: &mut crate::console::Console) -> Option<()> {
    let leaf = NEW_LEAF.lock().take()?;
    match (core::str::from_utf8(name), pw) {
        (Ok(n), Ok(p)) => {
            apply_said(&leaf, Choice::New(Text::from(n), Some(p.to_vec())), console);
        }
        _ => console.println(NOTHING_CHANGED),
    }
    Some(())
}

/// Zero a choice's password.
pub fn wipe(c: &mut Choice) {
    if let Choice::New(_, Some(p)) = c {
        p.fill(0);
    }
}

// ---- the record an administrator can read later (`homes log`) ------------------------------------------------------------
//
// Who gave whose files to whom, an administrator to themselves too. Kernel-only, on the volume the homes are on: the leaf
// `/system/HOMES.LOG` on a native root, `HCRON/HELDHOME/HOMES.LOG` on a FAT. The entry is written BEFORE the last write:
// when it cannot be, nothing is given.

const RECORD: &str = "HOMES.LOG";
/// Past this the oldest entries go.
const RECORD_MAX: usize = 16 * 1024;
/// The choice running now has its entry.
static RECORDED: AtomicBool = AtomicBool::new(false);

fn record_bytes() -> Option<List<u8>> {
    if home_native() {
        return match crate::fs::sysleaf::read(RECORD, RECORD_MAX * 2) {
            crate::fs::sysleaf::Leaf::Kernel(b) => Some(b),
            crate::fs::sysleaf::Leaf::Absent => Some(List::new()),
            _ => None,
        };
    }
    let fs = users::store_volume().ok()?;
    match users::held_dir_fc(&fs, true).ok()? {
        Some(d) => Some(users::fat_read_in(&fs, d, RECORD, RECORD_MAX * 2).ok()?.unwrap_or_default()),
        None => None,
    }
}

/// The record's text, for an administrator.
pub fn record_read() -> Result<Text, KeptNo> {
    users::restore_authority("home-list").ok_or(KeptNo::NotAdmin)?;
    Ok(Text::from_utf8_lossy(&record_bytes().ok_or(KeptNo::Busy)?).into_owned())
}

/// `what` as a dated line.
fn record_line(what: &str) -> Text {
    let when = crate::clock::unix_now().map_or(Text::from("no clock"), |t| {
        let (y, m, d, h, mi, _) = crate::clock::civil_from_unix(t as u64);
        alloc::format!("{}-{:02}-{:02} {:02}:{:02}", y, m, d, h, mi)
    });
    alloc::format!("{}  {}\n", when, what)
}

/// `b` with `line` at its end, the older half gone when it would grow past [`RECORD_MAX`]. `true`: trimmed.
fn record_grow(b: &mut List<u8>, line: &str) -> bool {
    let trim = b.len() + line.len() > RECORD_MAX;
    if trim {
        let from = b.len() / 2;
        let cut = b[from..].iter().position(|c| *c == b'\n').map_or(b.len(), |i| from + i + 1);
        b.drain(..cut);
    }
    b.extend_from_slice(line.as_bytes());
    trim
}

/// Add `line` on a FAT, in the kernel's folder at `d`.
fn record_put(fs: &FatFs, d: u32, line: &str) -> Result<(), users::UsersError> {
    let mut b = users::fat_read_in(fs, d, RECORD, RECORD_MAX * 2)?.unwrap_or_default();
    if record_grow(&mut b, line) { users::fat_write_in(fs, d, RECORD, &b) } else { users::fat_append(fs, d, RECORD, line.as_bytes()) }
}

/// Add one dated line. `false`: it did not land.
fn record_add(what: &str) -> bool {
    let line = record_line(what);
    if home_native() {
        let Some(mut b) = record_bytes() else { return false };
        record_grow(&mut b, &line);
        return crate::fs::sysleaf::publish(RECORD, "HOMES.TMP", &b).is_ok();
    }
    let Ok(fs) = users::store_volume() else { return false };
    matches!(users::held_dir_fc(&fs, true), Ok(Some(d)) if record_put(&fs, d, &line).is_ok())
}

/// The entry of a choice about to be done.
fn record(k: &Kept, choice: &Choice, admin: &str, to: &To) -> Result<(), KeptNo> {
    let of = if k.name.is_empty() { Text::from("an unknown account") } else { k.name.clone() };
    let what = match choice {
        Choice::Back => alloc::format!("{} put back the home folder of {}.", admin, to.name),
        Choice::Give(_) if to.name == admin => alloc::format!("{} took the files of {} for their own account.", admin, of),
        Choice::Give(_) => alloc::format!("{} gave the files of {} to {}.", admin, of, to.name),
        Choice::New(..) => alloc::format!("{} made the account {} with the files of {}.", admin, to.name, of),
        Choice::Trash => alloc::format!("{} moved the files of {} to their own Trash.", admin, of),
    };
    if !record_add(&what) {
        serial_println!("[heldhome] record NOT written: nothing is given");
        return Err(KeptNo::Busy);
    }
    RECORDED.store(true, Ordering::Release);
    Ok(())
}
