// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — shared-core
//!
//! `pathauth_core` — PATHAUTH (LEDGER SR10251): the pure half of the ring-3 path door's access decision. The kernel's
//! `fs::pathauth::fulfil` is the ONE body both arches' `SYS_PATH_READ` / `SYS_PATH_WRITE` call, and it always acts as
//! the CALLER's principal; the volume's ACL decides. What is decided here, with no I/O, so a host test can hold it:
//!
//! * [`parse_request`] — una-abi's PATH_IO request (header + path + data) and the path rule [`path_ok`].
//! * [`kernel_only`] — the boot FAT's principal-independent kernel-only set: the accounts file (`USERS.DAT`,
//!   `USERS.NEW`) and the ACL store (`UNAFS.ATR`) wherever named, and the holocron store's tree (`/HCRON`). The
//!   descriptor surface (`SYS_OPEN`), the aarch64 root-leaf bus verbs and the boot FAT read posture all ask it.
//! * [`boot_fat_read`] — the boot FAT's read posture for a principal other than the kernel (the kernel never reaches
//!   it), given the file's descriptor owner row as the descriptor surface's own check answered it ([`Row`]). Order:
//!   kernel-only → the owner row → the trees SECURITY.md names public → a home is its user's → a root-level file is
//!   public → anything else is the kernel's (fail closed on doubt).
//! * [`public_face`] — a path whose kernel-resident face copy (LUMENFAST) any principal may be served.
//!
//! PATHAUTH2 (LEDGER SR10257) widens it to the whole rule — a ring-3 program acts as its own principal on every door;
//! the kernel never acts on a path, name or value a program supplied or could have written with more authority than
//! that program; the kernel's own directories and files carry the kernel's owner; on doubt, refusal:
//! [`boot_fat_write`] / [`boot_fat_create`] (the descriptor surface and the bus verbs on the boot FAT),
//! [`MACHINE_OWNER`] / [`owner_reads_public`] / [`KERNEL_TREES`] / [`PUBLIC_SCRATCH`] / [`create_row`] (the kernel's
//! own directories and the row a kernel-made object takes), [`home_verdict`] (a home the kernel never hands over),
//! [`nearest_existing`] (the path door authorizes first), [`marker_verdict`] (the panic notice), [`under_home`] /
//! [`origin_stamp_ok`] (the trash), [`system_image`] (the type registry), [`kernel_record`] (the K1 ACL records).
//! Its callers are the kernel's doors only: the rule is the kernel's wall, and a ring-3 copy would be advice; the
//! one piece a ring-3 program also applies to itself, [`under_home`], is linked by `trash_core` (UNA.ELF and the kernel).
//!
//! Every comparison is ASCII case-insensitive: FAT stores 8.3 names upper-case and programs name `/system`, `/home`.
#![no_std]
#![forbid(unsafe_code)]

/// Header length of a PATH_IO request (una-abi `PATH_IO_HDR_LEN`; the kernel const-asserts the two agree).
pub const HDR_LEN: usize = 16;

/// Why a request is refused before any volume is asked (the kernel renders every one as `-EINVAL`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadRequest {
    /// Shorter than the header, or the header's path length overruns the request.
    Short,
    /// The reserved word is not zero, or the path length is zero.
    Header,
    /// The path is not UTF-8.
    NotUtf8,
    /// The path breaks [`path_ok`].
    Path,
    /// A READ request carrying data, or a flag other than LIST.
    ReadShape,
}

/// A parsed request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request<'a> {
    pub path: &'a str,
    pub flags: u16,
    pub off: u64,
    pub data: &'a [u8],
}

/// A path the door accepts: absolute, 2..=`max` bytes, no empty / `.` / `..` component.
pub fn path_ok(p: &str, max: usize) -> bool {
    p.starts_with('/') && p.len() >= 2 && p.len() <= max && p[1..].split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

/// Parse a PATH_IO request. `read` = `SYS_PATH_READ` (then: no data, the only flag `list_flag`, and `/` itself is a path
/// only for a listing); `max` = una-abi `PATH_IO_PATH_MAX`.
pub fn parse_request(inb: &[u8], read: bool, list_flag: u16, max: usize) -> Result<Request<'_>, BadRequest> {
    if inb.len() < HDR_LEN {
        return Err(BadRequest::Short);
    }
    let plen = u16::from_le_bytes([inb[0], inb[1]]) as usize;
    let flags = u16::from_le_bytes([inb[2], inb[3]]);
    let rsv = u32::from_le_bytes([inb[4], inb[5], inb[6], inb[7]]);
    let mut o8 = [0u8; 8];
    o8.copy_from_slice(&inb[8..16]);
    let off = u64::from_le_bytes(o8);
    if rsv != 0 || plen == 0 {
        return Err(BadRequest::Header);
    }
    if plen > max || inb.len() < HDR_LEN + plen {
        return Err(BadRequest::Short);
    }
    let path = core::str::from_utf8(&inb[HDR_LEN..HDR_LEN + plen]).map_err(|_| BadRequest::NotUtf8)?;
    let data = &inb[HDR_LEN + plen..];
    if read {
        if !data.is_empty() || flags & !list_flag != 0 {
            return Err(BadRequest::ReadShape);
        }
        let list = flags & list_flag != 0;
        if !(path_ok(path, max) || (list && path == "/")) {
            return Err(BadRequest::Path);
        }
    } else if !path_ok(path, max) {
        return Err(BadRequest::Path);
    }
    Ok(Request { path, flags, off, data })
}

/// The path's components, rooted (empty components dropped, so `//X` and a relative `X` both name `/X`).
fn comps(path: &str) -> impl Iterator<Item = &str> {
    path.split('/').filter(|c| !c.is_empty())
}

/// The leaves that are the kernel's wherever they are named.
pub const KERNEL_LEAVES: [&str; 3] = ["USERS.DAT", "USERS.NEW", "UNAFS.ATR"];
/// The holocron store's tree on a FAT (`fs/holocron.rs` `HCRON_PATH`).
pub const HCRON_DIR: &str = "HCRON";

/// Does `leaf` name `kernel` on a FAT volume? Any case, dots and spaces at the end (FAT keeps neither), and the short alias
/// (`USERS~1.DAT`) an entry has when another system gave it one (F56, LEDGER SR10507).
fn fat_names(leaf: &str, kernel: &str) -> bool {
    let leaf = leaf.trim_end_matches(['.', ' ']);
    if leaf.eq_ignore_ascii_case(kernel) {
        return true;
    }
    let split = |s| str::rsplit_once(s, '.').unwrap_or((s, ""));
    let ((base, ext), (kbase, kext)) = (split(leaf), split(kernel));
    let Some((stem, n)) = base.split_once('~') else { return false };
    let keep = kbase.len().min(7usize.saturating_sub(n.len()));
    (1..=6).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()) && ext.eq_ignore_ascii_case(kext) && stem.eq_ignore_ascii_case(&kbase[..keep])
}

/// Is `leaf` one of [`KERNEL_LEAVES`]?
pub fn kernel_leaf(leaf: &str) -> bool {
    KERNEL_LEAVES.iter().any(|k| fat_names(leaf, k))
}

/// The principal-independent kernel-only set of a FAT path (volume-relative or EL0-named; see the module note).
pub fn kernel_only(path: &str) -> bool {
    let mut it = comps(path);
    let first = match it.next() {
        Some(f) => f,
        None => return false,
    };
    if fat_names(first, HCRON_DIR) {
        return true;
    }
    let leaf = comps(path).last().unwrap_or(first);
    kernel_leaf(leaf)
}

/// The boot FAT's top-level trees any principal may read, and why (SECURITY.md PATHAUTH):
/// APPS / LIB — every launch reads the image AS THE CALLER (RING3EXEC); SYSTEM — the public system trees (ROOTACL:
/// `system` reads for everyone); SRC — the selfhost tree; EFI / BOOT / FIRMWARE / FW — loader, kernel and pinned
/// firmware images; DATA — `/volumes/data`; SETTINGS — the machine store, whose reads stay public (MACHINE-STORE).
pub const PUBLIC_TREES: [&str; 10] = ["APPS", "LIB", "SYSTEM", "SRC", "EFI", "BOOT", "FIRMWARE", "FW", "DATA", "SETTINGS"];
/// The homes' tree.
pub const HOME_DIR: &str = "HOME";

/// The descriptor owner row of a FAT file, as the descriptor surface's own check answered it for the principal asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// No row: the file is row-less (or absent).
    None,
    /// A row, and the asking principal is its owner or a grantee with the read right.
    Admits,
    /// A row, and the asking principal is neither.
    Refuses,
    /// The row could not be read (the volume busy, an I/O error): doubt.
    Unknown,
}

/// The verdict, with the reason the wire names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Permit(&'static str),
    Deny(&'static str),
}

impl Verdict {
    pub fn permitted(self) -> bool {
        matches!(self, Verdict::Permit(_))
    }
    pub fn reason(self) -> &'static str {
        match self {
            Verdict::Permit(r) | Verdict::Deny(r) => r,
        }
    }
}

/// The user name of an ATTRSURF principal `user:<name>#<uid>`; `None` for `anon` or anything else.
pub fn user_name_of(principal: &str) -> Option<&str> {
    let rest = principal.strip_prefix("user:")?;
    let name = match rest.find('#') {
        Some(i) => &rest[..i],
        None => rest,
    };
    if name.is_empty() { None } else { Some(name) }
}

/// QUARRYPRINCIPAL C1 (LEDGER SR10298): the names the kernel acts or stamps rows under. No new account may take one.
pub const RESERVED_NAMES: [&str; 5] = ["kernel", "anon", MACHINE_OWNER, SYSTEM_OWNER, SCRATCH_OWNER];

/// Is `n` (an account name as typed) one of [`RESERVED_NAMES`], whatever its case?
pub fn reserved_name(n: &[u8]) -> bool {
    RESERVED_NAMES.iter().any(|r| r.as_bytes().eq_ignore_ascii_case(n))
}

/// The boot FAT's read posture (see the module note). `vol_path` is the volume path (`/`-led), `is_dir` whether it
/// names a directory, `principal` the asking principal (never the kernel's: the caller short-circuits that), `row` the
/// file's descriptor owner row as the descriptor surface answered it for that principal.
pub fn boot_fat_read(vol_path: &str, is_dir: bool, principal: &str, row: Row) -> Verdict {
    if !vol_path.starts_with('/') || vol_path[1..].split('/').any(|c| c == "." || c == "..") {
        return Verdict::Deny("doubt");
    }
    if kernel_only(vol_path) {
        return Verdict::Deny("kernel-only");
    }
    if set_aside_fat(vol_path) {
        return Verdict::Deny("set-aside"); // HELDHOME (SR10305): whatever rows it has
    }
    match row {
        Row::Refuses => return Verdict::Deny("owner-row"),
        Row::Unknown => return Verdict::Deny("owner-row-unknown"),
        Row::Admits => return Verdict::Permit("owner-row"),
        Row::None => {}
    }
    let mut it = comps(vol_path);
    let first = match it.next() {
        Some(f) => f,
        None => return Verdict::Permit("root-listing"),
    };
    let second = it.next();
    if PUBLIC_TREES.iter().any(|t| t.eq_ignore_ascii_case(first)) {
        return Verdict::Permit("public-tree");
    }
    if first.eq_ignore_ascii_case(HOME_DIR) {
        let Some(owner) = second else {
            return Verdict::Permit("home-listing");
        };
        return match user_name_of(principal) {
            Some(n) if n.eq_ignore_ascii_case(owner) => Verdict::Permit("own-home"),
            _ => Verdict::Deny("another-home"),
        };
    }
    if second.is_none() && !is_dir {
        return Verdict::Permit("root-file");
    }
    Verdict::Deny("unnamed-tree")
}

/// Does [`boot_fat_read`]'s verdict for a principal with no owner row depend on `is_dir`? Only for a root-level entry the
/// named classes do not decide (a root-level FILE is public, a root-level DIRECTORY is the kernel's). The caller asks the
/// volume for the kind only then, so the common reads (`/system/…`, `/apps/…`, a home) cost no extra walk.
pub fn needs_kind(vol_path: &str) -> bool {
    let mut it = comps(vol_path);
    let (Some(first), None) = (it.next(), it.next()) else {
        return false;
    };
    !(kernel_only(vol_path)
        || first.eq_ignore_ascii_case(HOME_DIR)
        || PUBLIC_TREES.iter().any(|t| t.eq_ignore_ascii_case(first)))
}

/// May any principal be served the kernel-resident copy of the face at `path` (LUMENFAST)? Only a face under the
/// public system font trees: `/system/fonts/<leaf>` on the root, `/boot/system/fonts/<leaf>` beside it.
pub fn public_face(path: &str) -> bool {
    let c: [&str; 4] = {
        let mut a = [""; 4];
        let mut n = 0;
        for x in comps(path) {
            if n == 4 {
                return false;
            }
            a[n] = x;
            n += 1;
        }
        if !path.starts_with('/') || path[1..].split('/').any(|x| x.is_empty() || x == "." || x == "..") {
            return false;
        }
        match n {
            3 => [a[0], a[1], a[2], ""],
            4 => a,
            _ => return false,
        }
    };
    let (sys, fonts, leaf_ok) = if c[3].is_empty() { (c[0], c[1], true) } else { (c[1], c[2], c[0].eq_ignore_ascii_case("boot")) };
    leaf_ok && sys.eq_ignore_ascii_case("system") && fonts.eq_ignore_ascii_case("fonts")
}

// ======================================================================================================================
// PATHAUTH2 (LEDGER SR10257) — the rest of the one rule: the boot FAT's write and create posture for the descriptor
// surface and the bus verbs, the owner value of the kernel's own directories and files, the row a kernel-made object
// takes, a home that is not the kernel's to hand over, the path door's authorize-first target, the panic notice's only
// path, the trash's destination and origin stamps, and the images the type registry may learn from.
// ======================================================================================================================

/// The owner value of the kernel's own directories (and the kernel's files in them): READ by everyone, WRITTEN (create
/// under, write, truncate, unlink, rename, rmdir, attribute set) by the kernel principal only — the administrator
/// included. No principal is ever spelled `machine` (`user:<n>#<uid>`, `anon`, `kernel`, `prog:<NAME>`,
/// `sha256:<hex>`), so the ordinary owner rule refuses everyone else with no new arm.
pub const MACHINE_OWNER: &str = "machine";
/// The system trees' owner value (ROOTACL B456; the kernel's `rootacl::SYSTEM_OWNER` const-asserts the two agree).
pub const SYSTEM_OWNER: &str = "system";

/// Does an object whose own owner row is `row` read for everyone? (No row, `system`, `machine`.)
pub fn owner_reads_public(row: Option<&str>) -> bool {
    matches!(row, None | Some(SYSTEM_OWNER) | Some(MACHINE_OWNER) | Some(SCRATCH_OWNER)) // PATHAUTH3 R2.1: scratch reads and lists open
}

/// The kernel's own directories on a native root, stamped [`MACHINE_OWNER`] every boot (any other row replaced).
pub const KERNEL_TREES: [&str; 4] = ["/", "/home", "/var", "/var/log"];
/// The one kernel-made directory that carries NO row: the public scratch (as `/tmp` is elsewhere).
pub const PUBLIC_SCRATCH: &str = "/var/tmp";

/// PATHAUTH3 rev2 (SR10257): what the tree stamp FOUND at a kernel tree's path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeFound {
    /// It is a directory.
    Dir,
    /// It exists and is NOT a directory (positive evidence: the stat answered).
    NotDir,
    /// The volume says no such path.
    Absent,
    /// The question had no answer (a mount error, busy, an I/O error): no evidence either way.
    Unreadable,
}

/// PATHAUTH3 rev2 (SR10257): what the stamp does about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeAct {
    Keep,
    Create,
    /// Rename the tree aside and make it fresh.
    Hold,
    /// Fail closed for the boot.
    Latch,
}

/// The stamp heals ONLY on positive evidence: a tree is held aside only when the volume answered that it exists and is
/// not a directory; a question with no answer latches (never moves `/home` because the mount was busy).
pub fn tree_act(found: TreeFound) -> TreeAct {
    match found {
        TreeFound::Dir => TreeAct::Keep,
        TreeFound::Absent => TreeAct::Create,
        TreeFound::NotDir => TreeAct::Hold,
        TreeFound::Unreadable => TreeAct::Latch,
    }
}

/// `/var/log`'s listing: `Some(n)` = listed with `n` entries (positive evidence), `None` = not listed. Over `max` is
/// held aside; an unlisted directory latches.
pub fn varlog_act(listed: Option<usize>, max: usize) -> TreeAct {
    match listed {
        Some(n) if n <= max => TreeAct::Keep,
        Some(_) => TreeAct::Hold,
        None => TreeAct::Latch,
    }
}

/// PATHAUTH3 rev3 (SR10257): why a tree stamp failed, by class. `NoAnswer` = the disk gave no answer (a stat, a row
/// read, a listing or a rename that returned an error, or any step that met a mount error): retried before the boot
/// latches, and said on the glass as "could not be checked". `OnDisk` = what is on the disk refused the stamp (a
/// create, a row write, no free held name): latched at once, said as "could not be secured".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StampFail {
    NoAnswer,
    OnDisk,
}

/// The class of a stamp failure `reason`; `mount_error` = a step of that attempt met the volume's mount error.
pub fn stamp_fail_class(reason: &str, mount_error: bool) -> StampFail {
    if mount_error {
        return StampFail::NoAnswer;
    }
    match reason {
        "tree-stat" | "tree-row-read" | "varlog-list" | "varlog-hold" => StampFail::NoAnswer,
        _ => StampFail::OnDisk,
    }
}

/// PATHAUTH3 rev3 (SR10257): how a bounded walk inside a legacy home ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeWalk {
    /// Every entry was read, with its row.
    Done,
    /// More entries than the walk's cap (positive evidence: a count was read).
    OverCap,
    /// A directory, an entry or a row could not be read: no evidence either way.
    Unreadable,
}

/// PATHAUTH3 rev3: what the login does with an existing home.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeSetup {
    /// [`home_verdict`]'s answer, on positive evidence.
    Act(Home),
    /// Doubt: this login's home setup is refused and nothing is renamed (retried at the next login).
    Refuse,
}

/// A person's legacy home is held aside ONLY on positive evidence — its own row is foreign, an entry inside carries a
/// foreign row, or the walk counted past its cap. An unreadable home row, directory, entry or row refuses the setup.
/// `row` = the home's own row (`Err` = unreadable); `inside` = the rows the walk read before it ended as `walk`.
pub fn home_setup<'a>(row: Result<Option<&str>, ()>, inside: impl IntoIterator<Item = &'a str>, walk: HomeWalk, want: &str) -> HomeSetup {
    let Ok(row) = row else { return HomeSetup::Refuse };
    match row {
        Some(r) if r == want => return HomeSetup::Act(Home::Keep),
        None | Some(MACHINE_OWNER) => {}
        Some(_) => return HomeSetup::Act(Home::Hold),
    }
    if inside.into_iter().any(|r| r != want && r != MACHINE_OWNER) {
        return HomeSetup::Act(Home::Hold);
    }
    match walk {
        HomeWalk::OverCap => HomeSetup::Act(Home::Hold),
        HomeWalk::Unreadable => HomeSetup::Refuse,
        HomeWalk::Done => HomeSetup::Act(Home::Adopt),
    }
}

/// PATHAUTH3 R2.1 (SR10269): what a write does to the object the verdict is asked about. `Modify` changes the object
/// itself (its bytes, its attributes, its rows); `Enter` makes a new entry inside a directory; `Leave` takes an entry
/// out of its directory and carries the ENTRY's own owner row (`None` at the trait = "backend, look it up").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want<'a> {
    Modify,
    Enter,
    Leave(Option<&'a str>),
}

/// PATHAUTH3 R2.1 (SR10269): the owner row of the public scratch trees (`/var/tmp`, `/var/tmp/linux`): anyone may
/// put an entry in, only that entry's owner (or the kernel) may take it out, only the kernel changes the directory.
pub const SCRATCH_OWNER: &str = "scratch";

/// PATHAUTH3 R2.1 (SR10269): the owner-row half of a write verdict for `p` wanting `want` on an object whose `owner`
/// row is `row`. A scratch row decides alone (grants never count there: [`grants_count`]); any other row: no row is
/// public, the owner and the kernel are permitted, everyone else is denied here (the kernel then reads the
/// principal's `grants:` row when [`grants_count`] says it may).
pub fn owner_write(row: Option<&str>, p: &str, want: Want) -> Verdict {
    if row == Some(SCRATCH_OWNER) {
        if p == "kernel" {
            return Verdict::Permit("kernel");
        }
        return match want {
            Want::Enter => Verdict::Permit("scratch-enter"),
            Want::Leave(Some(o)) if o == p => Verdict::Permit("scratch-own-entry"),
            Want::Leave(_) => Verdict::Deny("scratch-leave"),
            Want::Modify => Verdict::Deny("scratch-modify"),
        };
    }
    match row {
        None => Verdict::Permit("public"),
        Some(_) if p == "kernel" => Verdict::Permit("kernel"),
        Some(o) if o == p => Verdict::Permit("owner"),
        Some(_) => Verdict::Deny("not-owner"),
    }
}

/// PATHAUTH3 R2.1 (SR10269): `true` when a `grants:<p>` row may permit a write the owner row refused. Never on a
/// scratch row: a grantee of someone's scratch entry is not its owner.
pub fn grants_count(row: Option<&str>) -> bool {
    row != Some(SCRATCH_OWNER) && row != Some(SEALED_OWNER)
}

/// PATHAUTH3 R1b (SR10269): the row that governs an object — its own `owner` row, else its nearest ancestor's. The
/// index is the LEVEL the row was found at (0 = the object itself). `None`: no row anywhere up to the root (the old
/// public meaning). `Doubt`: the walk could not decide (over [`WALK_MAX`] levels, a cycle, an unreadable inode, a
/// pre-v6 object with no path) and every principal but the kernel is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eff {
    Row(usize),
    None,
    Doubt,
}

/// The longest parent walk [`nearest_row`] takes.
pub const WALK_MAX: usize = 64;

/// PATHAUTH3 R1b (SR10269): the nearest row, one level at a time (the object first): `Ok(true)` = this level carries
/// an `owner` row, `Ok(false)` = it does not, `Err(())` = the level could not be read (or names an inode already
/// seen). The walk ends at the root (the iterator ends). More than `max` levels is a Doubt.
pub fn nearest_row(levels: impl IntoIterator<Item = Result<bool, ()>>, max: usize) -> Eff {
    for (n, l) in levels.into_iter().enumerate() {
        if n >= max {
            return Eff::Doubt;
        }
        match l {
            Err(()) => return Eff::Doubt,
            Ok(true) => return Eff::Row(n),
            Ok(false) => {}
        }
    }
    Eff::None
}

/// PATHAUTH3 R2.2 (SR10269): what a removable (or fixed `/volumes`) medium's instance is bound to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolBind<'a> {
    /// Inserted with no session; the next login binds it.
    Unbound,
    /// Bound to the session present at insert (or the login that followed).
    Bound(&'a str),
    /// Its session logged out: refused until it is pulled and inserted again (a phone; a disk goes to `Unbound`, SR10503).
    Ended,
}

/// PATHAUTH3 R2.2 (SR10269): the kernel always; the bound principal; nobody else (`card-other-session`).
/// PATHAUTH3 R2.7 (SR10269): does a listing show an entry to its caller? Only when the caller may read the entry
/// itself: `Some(true)`. A refusal (`Some(false)`) or a Doubt (`None`: the walk could not decide) hides it.
pub fn list_entry_visible(read: Option<bool>) -> bool {
    read == Some(true)
}

/// PATHAUTH3 R2.7 (SR10269): does a boot-FAT root listing show `name` to its caller? The kernel sees every name;
/// anyone else never sees a kernel-only name (`USERS.DAT`, `HCRON`, …) and otherwise sees what its row lets it read.
pub fn boot_fat_list_entry(name: &str, kernel: bool, row_reads: bool) -> bool {
    kernel || (!kernel_only(name) && row_reads)
}

/// PATHAUTH3 R2.6 (SR10269): what a FAT open object was when it was pinned — its 8.3 name (raw bytes 0..11), its create
/// stamp (bytes 13..18) and its first cluster (bytes 20..22 high, 26..28 low; 0 = no cluster yet).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FatPinRec {
    pub name: [u8; 11],
    pub stamp: [u8; 5],
    pub cluster: u32,
}

impl FatPinRec {
    /// The record of the raw 32-byte directory entry `raw`.
    pub fn of(raw: &[u8; 32]) -> FatPinRec {
        let mut name = [0u8; 11];
        name.copy_from_slice(&raw[0..11]);
        let mut stamp = [0u8; 5];
        stamp.copy_from_slice(&raw[13..18]);
        FatPinRec { name, stamp, cluster: fat_raw_cluster(raw) }
    }
}

/// The first cluster of a raw FAT directory entry.
pub fn fat_raw_cluster(raw: &[u8; 32]) -> u32 {
    (u16::from_le_bytes([raw[20], raw[21]]) as u32) << 16 | u16::from_le_bytes([raw[26], raw[27]]) as u32
}

/// PATHAUTH3 R2.6 (SR10269): is the raw entry at a pinned slot still the pinned object? A free or deleted slot is not;
/// the 8.3 name and the create stamp must match; the first cluster must match unless the pin was taken when the file
/// had none (its first write gives it one). The table's `Gone` state is the kernel's half of the answer.
pub fn fat_obj_live(raw: &[u8; 32], pin: &FatPinRec) -> bool {
    if raw[0] == 0 || raw[0] == 0xE5 {
        return false;
    }
    let now = FatPinRec::of(raw);
    now.name == pin.name && now.stamp == pin.stamp && (pin.cluster == 0 || now.cluster == pin.cluster)
}

pub fn vol_bind_verdict(bind: VolBind, p: &str) -> Verdict {
    match bind {
        _ if p == "kernel" => Verdict::Permit("kernel"),
        VolBind::Bound(q) if q == p => Verdict::Permit("card-own-session"),
        VolBind::Ended => Verdict::Deny("card-ended"),
        _ => Verdict::Deny("card-other-session"),
    }
}

/// PATHAUTH3 R1c (SR10269): what `ensure_home` does with a FAT home it found, given the uid its HOMEUID record holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FatHome {
    /// The record names this user: the home is theirs.
    Keep,
    /// No record, during the one-time migration: the live user's record is written.
    Adopt,
    /// The record names another uid (or there is none after the migration): the home is parked, a fresh one made.
    Hold,
}

/// PATHAUTH3 R1c (SR10269): a FAT home is bound to the uid its kernel record holds (a name alone is reissued).
pub fn fat_home_verdict(record_uid: Option<u32>, live_uid: u32, migrated: bool) -> FatHome {
    match record_uid {
        Some(r) if r == live_uid => FatHome::Keep,
        Some(_) => FatHome::Hold,
        None if !migrated => FatHome::Adopt,
        None => FatHome::Hold,
    }
}

/// PATHAUTH3 R2.11 (SR10269): a HOMEUID record — the uid and the users store it was issued by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HomeRec {
    pub uid: u32,
    pub store: u64,
}

/// CRC-32 (IEEE, reflected) of `b` — the record's own check.
pub fn crc32_ieee(b: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &x in b {
        c ^= x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

/// The 16 bytes of a HOMEUID record: `uid u32 LE | store_id u64 LE | crc32 u32 LE` (crc over the first 12).
pub fn homeuid_encode(r: HomeRec) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[0..4].copy_from_slice(&r.uid.to_le_bytes());
    b[4..12].copy_from_slice(&r.store.to_le_bytes());
    let c = crc32_ieee(&b[0..12]);
    b[12..16].copy_from_slice(&c.to_le_bytes());
    b
}

/// A record's contents. 16 bytes with a good check: the record. 4 bytes (this series' first form, which named no
/// store): the uid, read as `live_store`'s. Anything else: `None` (not a record this kernel wrote).
pub fn homeuid_decode(b: &[u8], live_store: u64) -> Option<HomeRec> {
    match b.len() {
        16 => {
            let c = u32::from_le_bytes([b[12], b[13], b[14], b[15]]);
            (c == crc32_ieee(&b[0..12])).then(|| HomeRec {
                uid: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                store: u64::from_le_bytes([b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11]]),
            })
        }
        4 => Some(HomeRec { uid: u32::from_le_bytes([b[0], b[1], b[2], b[3]]), store: live_store }),
        _ => None,
    }
}

/// PATHAUTH3 R2.11 (SR10269): `fat_home_verdict` with the store: a record issued by another users store is another
/// person's whatever its uid (uids are reissued by a recreated store). The reason rides along for the wire.
pub fn fat_home_store_verdict(rec: Option<HomeRec>, live_uid: u32, live_store: u64, migrated: bool) -> (FatHome, &'static str) {
    match rec {
        Some(r) if r.store != live_store => (FatHome::Hold, "home-other-store"),
        _ => match fat_home_verdict(rec.map(|r| r.uid), live_uid, migrated) {
            FatHome::Keep => (FatHome::Keep, "home-own"),
            FatHome::Adopt => (FatHome::Adopt, "home-adopt"),
            FatHome::Hold => (FatHome::Hold, if rec.is_some() { "home-other-uid" } else { "home-no-record" }),
        },
    }
}

/// PATHAUTH3 R1c (SR10269): `principal` is the session's own principal (the exact `user:<n>#<uid>`; never a name).
pub fn session_only(principal: &str, session: Option<&str>) -> bool {
    session == Some(principal)
}

/// PATHAUTH3 R1c (SR10269): a read on a foreign (not the boot, not the store) FAT volume. `None` = the mount's own
/// posture answers. The kernel-only set refuses; anything under `HOME` (any case) reads only for the active session's
/// user (a name on another card names another machine's user). FIXEDREADS (SR10298): `disk_admin` is `Some(admin)` on a
/// disk that is fixed, or whose kind is not known: there a home is a person's this machine cannot name, and only an
/// administrator reads it. `None`: a medium the session's own person put in.
pub fn foreign_fat_read(vol_path: &str, principal: &str, session: Option<&str>, disk_admin: Option<bool>) -> Option<Verdict> {
    if principal == "kernel" {
        return Some(Verdict::Permit("kernel"));
    }
    if vol_path.split('/').any(|c| c == "." || c == "..") {
        return Some(Verdict::Deny("doubt")); // HELDHOME (SR10305): as [`boot_fat_read`]; `/HOME/./<parked>` is not looked through
    }
    if kernel_only(vol_path) {
        return Some(Verdict::Deny("kernel-only"));
    }
    if set_aside_fat(vol_path) {
        return Some(Verdict::Deny("set-aside"));
    }
    match comps(vol_path).next() {
        Some(f) if f.eq_ignore_ascii_case(HOME_DIR) && disk_admin == Some(false) => Some(Verdict::Deny("foreign-home")),
        Some(f) if f.eq_ignore_ascii_case(HOME_DIR) => Some(if session_only(principal, session) {
            Verdict::Permit("session-home")
        } else {
            Verdict::Deny("foreign-home")
        }),
        _ => None,
    }
}

/// PATHAUTH3 R2.9 (SR10269): may a row-cache entry filled at root generation `entry_gen` be used now (`now_gen`), or a
/// fill be made? Only with nothing staged and the same generation: every committed change flips the generation, so a
/// direct writer cannot leave a stale holder behind. The same predicate guards a fill (`cache_use(g, g, staged)`).
pub fn cache_use(entry_gen: u64, now_gen: u64, staged: bool) -> bool {
    !staged && entry_gen == now_gen
}

/// PATHAUTH3 R1b (SR10269): may a key from a home archive (program-writable data) be restored verbatim? Never the
/// ACL rows (`owner`, `grants:*`) nor the trash origin the kernel's restore follows: restored objects carry no row of
/// their own and take the home owner's by inheritance.
pub fn restore_attr_ok(key: &str) -> bool {
    !(key == "owner" || key.starts_with("grants:") || key == una_abi::attr_keys::TRASH_ORIGIN)
}

/// PATHAUTH3 R2.1 (SR10269): the named scratch trees (each carries the `scratch` row, stamped every boot).
pub const SCRATCH_TREES: [&str; 2] = [PUBLIC_SCRATCH, "/var/tmp/linux"];

/// The row an object the KERNEL creates at `path` takes, given its parent directory's own row: the parent's, except
/// under a `system` tree (the parent walk already covers it) and for [`PUBLIC_SCRATCH`] itself (no row; the stamp
/// writes `scratch`). PATHAUTH3 R2.1: under a `scratch` directory a named scratch tree takes `scratch`, anything else
/// the kernel makes there takes `machine` (public read, the kernel's to change and remove).
pub fn create_row<'a>(path: &str, parent_row: Option<&'a str>) -> Option<&'a str> {
    if same_path(path, PUBLIC_SCRATCH) {
        return None;
    }
    match parent_row {
        Some(SCRATCH_OWNER) if SCRATCH_TREES.iter().any(|t| same_path(path, t)) => Some(SCRATCH_OWNER),
        Some(SCRATCH_OWNER) => Some(MACHINE_OWNER),
        Some(SYSTEM_OWNER) | None => None,
        Some(r) => Some(r),
    }
}

fn same_path(a: &str, b: &str) -> bool {
    let mut x = comps(a);
    let mut y = comps(b);
    loop {
        match (x.next(), y.next()) {
            (None, None) => return true,
            (Some(p), Some(q)) if p == q => {}
            _ => return false,
        }
    }
}

/// What the kernel does with an existing `/home/<n>` before it is `want`'s home.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Home {
    /// Its row is `want`: nothing to do.
    Keep,
    /// No row, or `machine` (the kernel made it before the row landed), and nothing inside carries another's row:
    /// the row is written.
    Adopt,
    /// Any other row on it or inside it (a program's, a deleted uid's), or the inside walk overflowed: never adopted —
    /// held aside under its own rows and a fresh home made.
    Hold,
}

/// `row` = the home's own row; `inside` = every row found inside it by a bounded walk (`overflow` when the walk hit its
/// bound); `want` = `user:<n>#<uid>`.
pub fn home_verdict<'a>(row: Option<&str>, inside: impl IntoIterator<Item = &'a str>, overflow: bool, want: &str) -> Home {
    match row {
        Some(r) if r == want => return Home::Keep,
        None | Some(MACHINE_OWNER) => {}
        Some(_) => return Home::Hold,
    }
    if overflow {
        return Home::Hold;
    }
    for r in inside {
        if r != want && r != MACHINE_OWNER {
            return Home::Hold;
        }
    }
    Home::Adopt
}

/// The nearest existing path at or above `path` (`/` at worst), by the caller's `exists` probe. The path door
/// authorizes THERE before it says anything about `path`.
pub fn nearest_existing<'a>(path: &'a str, mut exists: impl FnMut(&str) -> bool) -> &'a str {
    let mut p = path;
    loop {
        if p.len() <= 1 || exists(p) {
            return if p.is_empty() { "/" } else { p };
        }
        p = match p.rfind('/') {
            Some(0) => "/",
            Some(i) => &p[..i],
            None => "/",
        };
    }
}

/// The root names (and only these) where a principal with no home of its own may create on the boot FAT, and whose
/// row-less copies it may write: every EL0 fixture name in the tree (the aarch64 battery's `.ascii` operands, the
/// user-blob fixtures, ABIPROBE). No firmware, loader or kernel reads any of them. A host test holds this list to the
/// sources: a new fixture name reds it until it is listed.
///
/// Convention the test relies on: a fixture's file name is written as an `.ascii` operand or a `const <X>: &str`
/// in `arch/aarch64/syscall.rs`, or as a quoted literal in the user-blob / ABIPROBE sources — never a literal passed
/// straight into a request builder (the test could not see it).
pub const FIXTURE_LEAVES: [&str; 24] = [
    "SCRATCH.BIN", "GROW.BIN", "FRESH.BIN", "DELME.BIN", "A11.BIN", "B11.BIN", "DEFER.BIN", "DEFER2.BIN", "OWNED.BIN",
    "S2MVA.BIN", "S2MVB.BIN", "S2MVC.BIN", "S2MVD.BIN", "LongNameViaSysRename.txt", "K2PRIV.BIN", "MIDTXT.TXT",
    "MIDCPY.TXT", "WRT.TXT", "MVA.TXT", "MVB.TXT", "BUSPRIV.BIN", "STOLEN.BIN", "ABIPROBE.CFG", "GRNT.BIN",
];

fn root_fixture(vol_path: &str, fixtures: &[&str]) -> bool {
    let mut it = comps(vol_path);
    match (it.next(), it.next()) {
        (Some(leaf), None) => fixtures.iter().any(|f| f.eq_ignore_ascii_case(leaf)),
        _ => false,
    }
}

/// Is `vol_path` inside `principal`'s own boot-FAT home (`/HOME/<n>/…`, the home itself excluded)?
fn own_fat_home(vol_path: &str, principal: &str) -> bool {
    let mut it = comps(vol_path);
    match (it.next(), it.next(), it.next(), user_name_of(principal)) {
        (Some(h), Some(n), Some(_), Some(me)) => h.eq_ignore_ascii_case(HOME_DIR) && n.eq_ignore_ascii_case(me),
        _ => false,
    }
}

/// The boot FAT's WRITE posture for an EXISTING file (descriptor surface and bus verbs; the path door never writes a
/// FAT for ring 3): written, replaced, unlinked or renamed by a non-kernel principal only when the descriptor owner
/// row admits it for that right — or, row-less, inside the caller's own home (the home rule: a FAT keeps no owner
/// attribute, so a home file is its user's by name) or a root fixture leaf. "No owner row" never means "anyone".
///
/// `fixtures` is the root fixture list the CALLER passes: [`FIXTURE_LEAVES`] in a test image, `&[]` in every shipped
/// image (PATHAUTH3: no test name decides posture in a shipped kernel).
pub fn boot_fat_write(vol_path: &str, principal: &str, row: Row, fixtures: &[&str]) -> Verdict {
    if !vol_path.starts_with('/') || vol_path[1..].split('/').any(|c| c.is_empty() || c == "." || c == "..") {
        return Verdict::Deny("doubt");
    }
    if kernel_only(vol_path) {
        return Verdict::Deny("kernel-only");
    }
    if set_aside_fat(vol_path) {
        return Verdict::Deny("set-aside"); // HELDHOME (SR10305): whatever rows it has
    }
    match row {
        Row::Admits => Verdict::Permit("owner-row"),
        Row::Refuses => Verdict::Deny("owner-row"),
        Row::Unknown => Verdict::Deny("owner-row-unknown"),
        Row::None if own_fat_home(vol_path, principal) => Verdict::Permit("own-home"),
        Row::None if root_fixture(vol_path, fixtures) => Verdict::Permit("root-fixture"),
        Row::None => Verdict::Deny("rowless"),
    }
}

/// Where a non-kernel principal may CREATE on the boot FAT: inside its own home, or a root fixture leaf. Nothing else
/// (no directory of the boot chain or the system, no other root name: an absent `recovery.bin`, `kernel8.img`,
/// `*.dtb`, `KERNEL.NEW` or `/APPS/X.ELF` is never planted).
/// `fixtures` as for [`boot_fat_write`].
pub fn boot_fat_create(vol_path: &str, principal: &str, fixtures: &[&str]) -> Verdict {
    if !vol_path.starts_with('/') || vol_path[1..].split('/').any(|c| c.is_empty() || c == "." || c == "..") {
        return Verdict::Deny("doubt");
    }
    if kernel_only(vol_path) {
        return Verdict::Deny("kernel-only");
    }
    if set_aside_fat(vol_path) {
        return Verdict::Deny("set-aside"); // HELDHOME (SR10305): whatever rows it has
    }
    if own_fat_home(vol_path, principal) {
        return Verdict::Permit("own-home");
    }
    if root_fixture(vol_path, fixtures) {
        return Verdict::Permit("root-fixture");
    }
    Verdict::Deny("not-a-create-place")
}

/// The only file the "Last session" notice opens: `/var/log/panic-<n>.txt`, `n` decimal.
pub fn panic_log_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/var/log/panic-") else { return false };
    let Some(n) = rest.strip_suffix(".txt") else { return false };
    !n.is_empty() && n.len() <= 20 && n.bytes().all(|b| b.is_ascii_digit())
}

/// The marker's verdict: trusted only when the kernel wrote it (its own row `machine`), and then only its path field
/// when [`panic_log_path`] admits it.
pub fn marker_verdict(marker_row: Option<&str>, path: &str) -> Verdict {
    if marker_row != Some(MACHINE_OWNER) {
        return Verdict::Deny("marker-not-the-kernels");
    }
    if !panic_log_path(path) {
        return Verdict::Deny("marker-path");
    }
    Verdict::Permit("kernel-marker")
}

/// Is `path` strictly under `home` (whole components, ASCII case-insensitive, no empty / `.` / `..` component)?
pub fn under_home(path: &str, home: &str) -> bool {
    if !path.starts_with('/') || !home.starts_with('/') {
        return false;
    }
    if path[1..].split('/').any(|c| c.is_empty() || c == "." || c == "..") {
        return false;
    }
    let mut p = comps(path);
    for h in comps(home) {
        match p.next() {
            Some(c) if c.eq_ignore_ascii_case(h) => {}
            _ => return false,
        }
    }
    p.next().is_some()
}

/// May a non-kernel principal stamp `una:trash-origin` = `value` on the object at `target`? Only its own current path
/// (what `trash_core::trash` writes immediately before its rename), exactly.
pub fn origin_stamp_ok(target: &str, value: &str) -> bool {
    !value.is_empty() && value == target
}

/// May the type registry learn from (publish, cache attributes for) the image at `path`? Only an image in a system
/// tree (`/apps`, `/lib`: placed by the kernel or the administrator, ROOTACL), never one a program put in a home.
pub fn system_image(path: &str) -> bool {
    let mut it = comps(path);
    let ok_tree = matches!(it.next(), Some(t) if t.eq_ignore_ascii_case("apps") || t.eq_ignore_ascii_case("lib"));
    ok_tree && it.next().is_some() && path.starts_with('/') && !path[1..].split('/').any(|c| c.is_empty() || c == "." || c == "..")
}

/// A kernel record on the native root no principal but the kernel touches: the aarch64 K1 persisted descriptor ACL
/// rows `/acl-<lba>-<off>` (their `owner`, `name`, `fc` are DATA the kernel rebuilds owner rows from).
pub fn kernel_record(vol_path: &str) -> bool {
    let mut it = comps(vol_path);
    match (it.next(), it.next()) {
        (Some(leaf), None) => leaf.len() > 4 && leaf[..4].eq_ignore_ascii_case("acl-"),
        _ => false,
    }
}

/// Review c10cdcc19 B2 (SR10269): a boot-FAT home is its user's BY NAME only after the kernel's HOMEUID judge decided
/// it this session. While the judge could not decide (`unverified`), the own-home arms of [`boot_fat_read`],
/// [`boot_fat_write`] and [`boot_fat_create`] refuse; every other verdict passes through unchanged.
pub fn home_unverified_gate(v: Verdict, unverified: bool) -> Verdict {
    if unverified && v.permitted() && v.reason() == "own-home" {
        Verdict::Deny("home-unverified")
    } else {
        v
    }
}

/// Where a notice is shown. The kernel's `video/dialog.rs` and `video/toast.rs` const-assert these sizes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Surface {
    /// Three `\n`-separated lines of [`DIALOG_LINE`] characters.
    Dialog,
    /// One line of [`TOAST_LINE`] characters.
    Toast,
}
pub const NOTICE_TITLE: usize = 24;
pub const DIALOG_LINE: usize = 64;
pub const DIALOG_LINES: usize = 3;
pub const TOAST_LINE: usize = 52;

/// A notice the file-authority code raises (review dfa26850e C3, C4). `fill` is a token in `text` the kernel replaces,
/// with the most characters its value takes (`("", 0)`: none).
pub struct Notice {
    pub title: &'static str,
    pub text: &'static str,
    pub surface: Surface,
    pub fill: (&'static str, usize),
}

pub const HOME_CLOSED: Notice = Notice {
    title: "Home folder not opened",
    text: "Your home folder could not be checked, so it stays closed.\nNothing in it was changed. Log out and log in to try again.\nIf this comes back, the disk may need checking.",
    surface: Surface::Dialog,
    fill: ("", 0),
};
/// [`HOME_CLOSED`] when another login cannot help: the store takes no writes (C4b). A parked home: [`HOME_CLOSED_ASIDE`].
pub const HOME_CLOSED_STANDING: Notice = Notice {
    title: "Home folder not opened",
    text: "Your home folder could not be opened, so it stays closed.\nNothing in it was changed. Logging in again will not help.\nAn administrator of this computer can check it.",
    surface: Surface::Dialog,
    fill: ("", 0),
};
pub const FILE_CLOSED: Notice = Notice {
    title: "File not opened",
    text: "UnaOS could not tell who this file belongs to.\nIt was left as it is.\nAn administrator of this computer can check it.",
    surface: Surface::Dialog,
    fill: ("", 0),
};
/// `<parked>` is `<uid 8 hex>.<NNN>`.
pub const HOME_ASIDE: Notice = Notice {
    title: "Home folder set aside",
    text: "An account was not fully deleted. Its files are safe.\nThey are in HOME/<parked> on the system disk.\nAn administrator can restore them in Settings > Users.",
    surface: Surface::Dialog,
    fill: ("<parked>", 12),
};
/// HELDHOME (SR10305): a native home was set aside at login and a fresh one made.
pub const FILES_ASIDE: Notice = Notice {
    title: "Files set aside",
    text: "Your earlier files could not be matched to this account.\nThey were set aside. You have a new home folder.\nAn administrator can restore them in Settings > Users.",
    surface: Surface::Dialog,
    fill: ("", 0),
};
/// HELDHOME (SR10305): [`HOME_CLOSED`] when this person's own home folder is the one that was set aside.
pub const HOME_CLOSED_ASIDE: Notice = Notice {
    title: "Home folder not opened",
    text: "Your home folder was set aside. Your files are still there.\nLogging in again will not help.\nAn administrator can put it back in Settings > Users.",
    surface: Surface::Dialog,
    fill: ("", 0),
};
/// HELDHOME (SR10305): at the receiver's next login. `<folder>` is the name the files were put under.
pub const FILES_ADDED: Notice = Notice {
    title: "Files added",
    text: "An administrator gave you files from an earlier account.\nThey are in your home folder, in <folder>.",
    surface: Surface::Dialog,
    fill: ("<folder>", 24),
};
pub const LINUX_ENDED: Notice = Notice {
    title: "Linux programs ended",
    text: "Closed at logout. Unsaved work in them is lost.",
    surface: Surface::Toast,
    fill: ("", 0),
};
/// Some were still running at logout's bound.
pub const LINUX_LEFT: Notice = Notice {
    title: "Linux programs ended",
    text: "<n> still closing. Unsaved work in them is lost.",
    surface: Surface::Toast,
    fill: ("<n>", 5),
};
/// F59 (SR10510): at Log Out a disk of the person's could not be finished.
pub const DISK_UNFINISHED: Notice = Notice {
    title: "Disk still in use",
    text: "Its last change may be missing. Check its files.",
    surface: Surface::Toast,
    fill: ("", 0),
};
pub const CARD_IN_USE: Notice = Notice {
    title: "Card in use",
    text: "This card was inserted by another user.\nRemove it and insert it again to use it.",
    surface: Surface::Dialog,
    fill: ("", 0),
};
// QUARRYPRINCIPAL C6 (SR10298): what a login says when the logout before it stopped a job. "removed" only after an unlink
// that succeeded; "stopped" alone when the job had made no file.
const fn stopped(title: &'static str, text: &'static str) -> Notice {
    Notice { title, text, surface: Surface::Toast, fill: ("", 0) }
}
pub const EXPORT_STOPPED: Notice = stopped("Export stopped", "An export was stopped when you logged out.");
pub const EXPORT_REMOVED: Notice = stopped("Export stopped", "You logged out; the unfinished file was removed.");
pub const EXPORT_KEPT: Notice = stopped("Export stopped", "You logged out; the unfinished file was kept.");
pub const SHOT_STOPPED: Notice = stopped("Screenshot stopped", "A screenshot was stopped when you logged out.");
pub const SHOT_REMOVED: Notice = stopped("Screenshot stopped", "You logged out; the unfinished file was removed.");
pub const SHOT_KEPT: Notice = stopped("Screenshot stopped", "You logged out; the unfinished file was kept.");
/// Told to the account a store's load made the administrator (R100), at its next login.
pub const ADMIN_MADE: Notice = stopped("Administrator", "Your account now manages this computer.");

/// A kernel tree at `/.held-<tag>-<nn>`.
pub const SYSTEM_ASIDE: Notice = Notice {
    title: "System folder set aside",
    text: "A system folder could not be used. It was set aside at\n<held>.\nA fresh one was made.",
    surface: Surface::Dialog,
    fill: ("<held>", 40),
};
pub const NOTICES: [&Notice; 19] = [
    &DISK_UNFINISHED,
    &HOME_CLOSED, &HOME_CLOSED_STANDING, &HOME_CLOSED_ASIDE, &FILES_ASIDE, &FILES_ADDED, &FILE_CLOSED, &HOME_ASIDE, &LINUX_ENDED, &LINUX_LEFT, &CARD_IN_USE, &SYSTEM_ASIDE,
    &EXPORT_STOPPED, &EXPORT_REMOVED, &EXPORT_KEPT, &SHOT_STOPPED, &SHOT_REMOVED, &SHOT_KEPT, &ADMIN_MADE,
];

/// A refusal that names one file: `<before>"<leaf>"<after>: <why>.` On one line in a status bar; in a dialog the clause
/// goes on the second line and the name is cut to [`Says::room`].
pub struct Says {
    pub before: &'static str,
    pub after: &'static str,
}
impl Says {
    /// The most characters of the name a dialog's first line takes.
    pub const fn room(&self) -> usize {
        DIALOG_LINE - 3 - self.before.len() - self.after.len()
    }
}
pub const NOT_CHANGED: Says = Says { before: "", after: " wasn't changed" };
pub const NOT_TRASHED: Says = Says { before: "", after: " wasn't moved to the Trash" };
pub const NOT_SAVED: Says = Says { before: "", after: " wasn't saved" };
pub const NOT_COPIED: Says = Says { before: "Nothing was copied to ", after: "" };
pub const NOT_OPENED: Says = Says { before: "", after: " can't be opened" };
pub const NOT_PLAYED: Says = Says { before: "", after: " can't be played" };
pub const NOT_LISTED: Says = Says { before: "You can't see what's in ", after: "" };
pub const NO_LOOK: Says = Says { before: "Quick Look can't show ", after: "" };
pub const NO_INFO: Says = Says { before: "Info about ", after: " isn't available" };
pub const NOT_EXPORTED: Says = Says { before: "The export wasn't saved to ", after: "" };
pub const NOT_EJECTED: Says = Says { before: "", after: " wasn't ejected" };
pub const NOT_RESTORED: Says = Says { before: "", after: " wasn't put back" };
pub const SAYS: [&Says; 12] = [&NOT_CHANGED, &NOT_TRASHED, &NOT_SAVED, &NOT_COPIED, &NOT_OPENED, &NOT_PLAYED, &NOT_LISTED, &NO_LOOK, &NO_INFO, &NOT_EXPORTED, &NOT_EJECTED, &NOT_RESTORED];

/// Every clause that says why.
pub const WHY_PERMISSION: &str = "you don't have permission";
pub const WHY_DOUBT: &str = "its permissions could not be checked";
pub const WHY_ABSENT: &str = "it is not there";
pub const WHY_VOLUME: &str = "this volume does not allow it";
pub const WHY_FOLDER: &str = "it is a folder";
pub const WHY_NOT_FOLDER: &str = "it is not a folder";
pub const WHY_TAKEN: &str = "the name is taken";
pub const WHY_DISK: &str = "the disk reported an error";
pub const WHY_FULL: &str = "the disk is full";
pub const WHY_BUSY: &str = "it is in use; try again";
/// The volume could not be asked (SR10244, SR10299): not the same as a file a program holds open.
pub const WHY_DISK_BUSY: &str = "the disk is busy; try again";
pub const WHY_OPEN: &str = "it is open in a program";
pub const WHY_TWO_NAMES: &str = "it may be under both names; delete neither";
pub const WHY_MEMORY: &str = "there is not enough memory";
pub const WHY_NOT_EMPTY: &str = "the folder is not empty";
pub const WHY_NO_ATTR: &str = "it has no such attribute";
pub const WHY_BAD_ATTR: &str = "that attribute name or value can't be used";
pub const WHY_LONG: &str = "the value is too long";
pub const WHY_SHORT: &str = "only part of it was written";
pub const WHY_READ_BACK: &str = "the disk did not keep what was written";
pub const WHY_UNREAD: &str = "it could not be read";
pub const WHY_NOT_OPEN: &str = "the disk could not be opened";
pub const WHY_DAMAGED: &str = "the disk's file table is damaged";
pub const WHY_BAD_NAME: &str = "that name can't be used";
pub const WHY_DEEP: &str = "it holds too many folders inside each other";
pub const WHY_ITSELF: &str = "a folder can't go into itself";
pub const WHY_GONE: &str = "the disk is no longer attached";
pub const WHY_OTHERS: &str = "it belongs to another session";
/// Why a kept version of a file was not put back.
pub const WHY_VERSION_READONLY: &str = "a newer UnaOS made this volume; read-only here";
pub const WHY_VERSION_DAMAGED: &str = "part of that version is damaged";
pub const WHY_VERSION_REFUSED: &str = "the file system refused the restore";
pub const WHY_NO_VERSIONS: &str = "this volume keeps no versions";
pub const WHY_VERSION_GONE: &str = "that version is no longer kept";
/// Quarry changes files only inside the person's home (`video/quarry/ops.rs`, `ns_check`).
pub const WHY_OUTSIDE: &str = "it is outside your home folder";
pub const WHY_HOME: &str = "your home folder itself can't be changed";
pub const WHY_DOTS: &str = "its path leaves your home folder";
pub const WHYS: [&str; 37] = [WHY_DISK_BUSY, WHY_OPEN, WHY_TWO_NAMES, WHY_MEMORY,
    WHY_PERMISSION, WHY_DOUBT, WHY_ABSENT, WHY_VOLUME, WHY_FOLDER, WHY_NOT_FOLDER, WHY_TAKEN, WHY_DISK, WHY_GONE, WHY_OTHERS,
    WHY_FULL, WHY_BUSY, WHY_NOT_EMPTY, WHY_NO_ATTR, WHY_BAD_ATTR, WHY_LONG, WHY_SHORT, WHY_READ_BACK, WHY_UNREAD, WHY_NOT_OPEN,
    WHY_DAMAGED, WHY_BAD_NAME, WHY_DEEP, WHY_ITSELF, WHY_FAILED, WHY_VERSION_READONLY, WHY_VERSION_DAMAGED,
    WHY_VERSION_REFUSED, WHY_NO_VERSIONS, WHY_VERSION_GONE, WHY_OUTSIDE, WHY_HOME, WHY_DOTS,
];

/// QUARRYPRINCIPAL review R9 (SR10298): a backend's own reason word (`VfsError::Backend`), or a file operation's, and the
/// clause a person reads for it. A word with no row is said as its code ([`why_code`]), never as another one's reason.
pub const WHY_WORDS: [(&str, &str); 33] = [
    ("in-use", WHY_OPEN), ("half-moved", WHY_TWO_NAMES), ("no-memory", WHY_MEMORY), ("no memory to hold it", WHY_MEMORY),
    ("unafs-damaged", WHY_DAMAGED), ("unafs-versions", WHY_UNREAD), ("short-read", WHY_UNREAD), ("read-only", WHY_VOLUME), ("owner-row", WHY_DOUBT),
    ("exists", WHY_TAKEN), ("not-empty", WHY_NOT_EMPTY), ("no-attr", WHY_NO_ATTR), ("bad-key", WHY_BAD_ATTR),
    ("bad-mime", WHY_BAD_ATTR), ("bad-query", WHY_BAD_ATTR), ("attr-too-big", WHY_LONG), ("nospace", WHY_FULL),
    ("busy", WHY_DISK_BUSY), ("staged", WHY_BUSY), ("short-write", WHY_SHORT), ("read-back", WHY_READ_BACK), ("io", WHY_DISK),
    ("block I/O error", WHY_DISK), ("unafs-read", WHY_UNREAD), ("unafs-getattr", WHY_UNREAD), ("unafs-mount", WHY_NOT_OPEN),
    ("inode-gone", WHY_ABSENT), ("no USB block device", WHY_GONE), ("corrupt FAT chain", WHY_DAMAGED),
    ("unsupported sector geometry", WHY_VOLUME), ("bad-name", WHY_BAD_NAME), ("too-deep", WHY_DEEP), ("into-itself", WHY_ITSELF),
];

pub fn why_word(word: &str) -> Option<&'static str> {
    WHY_WORDS.iter().find(|r| r.0 == word).map(|r| r.1)
}

pub const WHY_FAILED: &str = "it failed";
/// The clause of an error nothing above names, by its number (the errno without its sign).
pub const WHY_CODES: [(i64, &str); 4] = [(5, "it failed (code 5)"), (22, "it failed (code 22)"), (28, "it failed (code 28)"), (61, "it failed (code 61)")];

pub fn why_code(errno: i64) -> &'static str {
    let n = if errno < 0 { -errno } else { errno };
    WHY_CODES.iter().find(|r| r.0 == n).map_or(WHY_FAILED, |r| r.1)
}

/// What failed, where no file is named: a dialog's first line or a status line's start (`<lead>: <why>.`) ...
pub const ATTR_NOT_CHANGED: &str = "The attribute wasn't changed";
pub const VERSION_NOT_RESTORED: &str = "The version wasn't restored";
pub const LEADS: [&str; 2] = [ATTR_NOT_CHANGED, VERSION_NOT_RESTORED];
/// ... and a toast's title, whose line is `<why>.`
pub const REPORT_FAILED: &str = "Hardware report failed";
pub const SHOT_NOT_SAVED: &str = "Screenshot not saved";
pub const VERSION_KEPT: &str = "Version not restored";
pub const TITLES: [&str; 3] = [REPORT_FAILED, SHOT_NOT_SAVED, VERSION_KEPT];

/// The most characters of a name one status line shows.
pub const STATUS_NAME: usize = 40;

/// Review R8 (SR10298): `name` in at most `room` characters, as three parts to print together. A longer one loses its middle, so that its start, its end and
/// its extension stay, and what follows it on the line is never pushed off.
pub fn shorten(name: &str, room: usize) -> (&str, &str, &str) {
    let n = name.chars().count();
    let at = |i: usize| name.char_indices().nth(i).map_or(name.len(), |c| c.0);
    if n <= room {
        return (name, "", "");
    }
    if room < 8 {
        return (&name[..at(room)], "", "");
    }
    let keep = room - 3;
    let ext = name.rfind('.').map_or(0, |i| name[i..].chars().count());
    let tail = if ext + 3 <= keep / 2 { (ext + 3).max(keep / 3) } else { keep / 3 };
    (&name[..at(keep - tail)], "...", &name[at(n - tail)..])
}

/// Does the notice reach the person whole: printable ASCII, the title and every line within its surface?
pub fn notice_fits(n: &Notice) -> bool {
    let (lines, width) = match n.surface {
        Surface::Dialog => (DIALOG_LINES, DIALOG_LINE),
        Surface::Toast => (1, TOAST_LINE),
    };
    let ascii = |s: &str| s.bytes().all(|b| (0x20..0x7f).contains(&b));
    let len = |l: &str| if !n.fill.0.is_empty() && l.contains(n.fill.0) { l.len() - n.fill.0.len() + n.fill.1 } else { l.len() };
    n.title.len() <= NOTICE_TITLE
        && ascii(n.title)
        && n.text.split('\n').count() <= lines
        && n.text.split('\n').all(|l| !l.is_empty() && ascii(l) && len(l) <= width)
}

// ======================================================================================================================
// HELDHOME (LEDGER SR10305) — a home folder that was set aside is closed to every principal but the kernel.
// ======================================================================================================================

/// The owner value of a set-aside home's top folder on a native root. No principal is spelled `sealed`, it does not read
/// publicly, and grants never count under it. Unlike every other row it governs the WHOLE tree below it: an object
/// inside that carries a row of its own is governed by the seal, not by that row (`unafs::effective_row`).
pub const SEALED_OWNER: &str = "sealed";
/// The longest climb that looks for a seal above an object (a longer one, or a cycle, is a doubt).
pub const SEAL_WALK_MAX: usize = 512;

/// Is `leaf` the name of a set-aside FAT home, `<uid as 8 hex>.<NNN>`? (An account name has no `.`.)
pub fn parked_leaf(leaf: &str) -> bool {
    parked_uid(leaf).is_some()
}

/// The uid a set-aside FAT home's name carries.
pub fn parked_uid(leaf: &str) -> Option<u32> {
    let (uid, n) = leaf.split_once('.')?;
    if uid.len() != 8 || n.len() != 3 || !uid.bytes().all(|b| b.is_ascii_hexdigit()) || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    u32::from_str_radix(uid, 16).ok()
}

/// Is the volume path a set-aside FAT home, or inside one? Decided before any owner row is looked at.
pub fn set_aside_fat(vol_path: &str) -> bool {
    let mut it = comps(vol_path);
    matches!((it.next(), it.next()), (Some(h), Some(l)) if h.eq_ignore_ascii_case(HOME_DIR) && parked_leaf(l))
}

/// Why a home was set aside (the record's byte).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldWhy {
    /// Its account was deleted.
    Deleted,
    /// It did not match the account that asked for it.
    NoMatch,
    /// The one-time binding found no account of its name.
    NoAccount,
}

/// What `HCRON/HELDHOME/<uid 8 hex>.<NNN>` remembers of a FAT home that was set aside. `store` 0 = not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeldRec {
    name: [u8; 16],
    nlen: u8,
    pub uid: u32,
    pub store: u64,
    pub why: HeldWhy,
    pub time: u64,
}

impl HeldRec {
    /// `None` for a name of more than 16 bytes, or none at all.
    pub fn new(name: &str, uid: u32, store: u64, why: HeldWhy, time: u64) -> Option<HeldRec> {
        if name.is_empty() || name.len() > 16 {
            return None;
        }
        let mut b = [0u8; 16];
        b[..name.len()].copy_from_slice(name.as_bytes());
        Some(HeldRec { name: b, nlen: name.len() as u8, uid, store, why, time })
    }
    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.nlen as usize]).unwrap_or("?")
    }
}

/// `version 1 | why | name length | 0 | uid u32 | store u64 | time u64 | name [16] | crc32 of the first 40`, LE.
pub const HELD_REC_LEN: usize = 44;

pub fn held_encode(r: &HeldRec) -> [u8; HELD_REC_LEN] {
    let mut b = [0u8; HELD_REC_LEN];
    b[0] = 1;
    b[1] = match r.why { HeldWhy::Deleted => 1, HeldWhy::NoMatch => 2, HeldWhy::NoAccount => 3 };
    b[2] = r.nlen;
    b[4..8].copy_from_slice(&r.uid.to_le_bytes());
    b[8..16].copy_from_slice(&r.store.to_le_bytes());
    b[16..24].copy_from_slice(&r.time.to_le_bytes());
    b[24..40].copy_from_slice(&r.name);
    let c = crc32_ieee(&b[..40]);
    b[40..].copy_from_slice(&c.to_le_bytes());
    b
}

/// A record's contents; `None` = torn, or not one this kernel wrote (the folder then counts as one without a record).
pub fn held_decode(b: &[u8]) -> Option<HeldRec> {
    let u32_ = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    if b.len() != HELD_REC_LEN || b[0] != 1 || u32_(40) != crc32_ieee(&b[..40]) {
        return None;
    }
    let why = match b[1] { 1 => HeldWhy::Deleted, 2 => HeldWhy::NoMatch, 3 => HeldWhy::NoAccount, _ => return None };
    let name = core::str::from_utf8(b.get(24..24 + b[2] as usize)?).ok()?;
    let u64_ = |i: usize| u32_(i) as u64 | (u32_(i + 4) as u64) << 32;
    HeldRec::new(name, u32_(4), u64_(8), why, u64_(16))
}

/// Does a set-aside home under a live account's uid keep that account from getting a fresh one? Yes when its record
/// names this users store, or nothing says which store it is from; no when it is another store's.
pub fn held_blocks(rec: Option<&HeldRec>, live_store: u64) -> bool {
    rec.is_none_or(|r| r.store == 0 || r.store == live_store)
}

/// Said where an account was deleted and its FAT home set aside (`deluser`, Settings > Users).
pub const HOME_WAS_SET_ASIDE: &str = "The home folder was set aside.";

/// How the question "delete this account?" is answered from the keyboard and the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskInput {
    /// Return with nothing chosen (the default button).
    Return,
    Escape,
    /// The Delete key pressed again.
    DeleteKey,
    PressDelete,
    PressCancel,
}

/// `Some(true)` = delete, `Some(false)` = do nothing and close the question, `None` = keep asking. Only choosing the
/// Delete button deletes; the default never destroys.
pub fn delete_ask(i: AskInput) -> Option<bool> {
    match i {
        AskInput::PressDelete => Some(true),
        AskInput::Return | AskInput::Escape | AskInput::PressCancel => Some(false),
        AskInput::DeleteKey => None,
    }
}

// ---- giving a set-aside home back: who may be offered what, the words, and the checks of what is inside ----------------

/// Is Put Back offered?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Back {
    No,
    /// The folder's record names a live account of this users store that has no home.
    Yes,
    /// Nothing says which users store the folder is from; its uid is a live account's that has no home. Offered with a
    /// question that says it could not be checked (else that person stays locked out).
    Unchecked,
}

/// What the kernel knows about one kept folder when it asks what may be offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeptFacts {
    /// On a native root (never Put Back: the login that set the home aside made a fresh one at once).
    pub native: bool,
    /// The store id its record names (0 = no record, or none in it).
    pub store: u64,
    pub live_store: u64,
    /// The folder's uid is a live account's.
    pub uid_live: bool,
    /// That account has a home standing.
    pub home_standing: bool,
    pub accounts: usize,
    pub max_accounts: usize,
    /// The administrator's own home is open.
    pub admin_home_open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offers {
    pub back: Back,
    pub give: bool,
    pub new: bool,
    pub trash: bool,
}

pub fn kept_offers(f: &KeptFacts) -> Offers {
    let back = if f.native || !f.uid_live || f.home_standing {
        Back::No
    } else if f.store == 0 {
        Back::Unchecked
    } else if f.store == f.live_store {
        Back::Yes
    } else {
        Back::No
    };
    Offers { back, give: f.accounts > 0, new: f.accounts < f.max_accounts, trash: f.admin_home_open }
}

/// The most numbered names tried for a folder that is given.
pub const EARLIER_MAX: u32 = 99;

/// The FAT name a given folder takes: `EARLIER.001` and up. Never the old account's name: `settings` is a legal one, and
/// `<home>/settings` holds the receiver's login items and permissions. One 8.3 slot, so its entry is one sector write.
pub fn earlier_leaf(n: u32) -> [u8; 11] {
    let mut b = *b"EARLIER.000";
    b[8] = b'0' + (n / 100 % 10) as u8;
    b[9] = b'0' + (n / 10 % 10) as u8;
    b[10] = b'0' + (n % 10) as u8;
    b
}

/// An entry name found inside a kept folder: not empty, not `.` or `..`, no `/`, no control character.
pub fn inner_name_ok(n: &str) -> bool {
    !n.is_empty() && n != "." && n != ".." && n.len() <= 1024 && !n.chars().any(|c| c == '/' || c.is_control())
}

/// Folders deeper than this inside a kept folder are refused (owners are found by a climb of [`WALK_MAX`] levels).
pub const KEPT_DEPTH: usize = WALK_MAX - 8;

/// One entry of a native kept folder, against the object it names. `parent`/`name` are the object's own (0 / `None` =
/// not recorded: an object from an earlier volume version, or a name too long for its record).
pub fn inner_link(dir: u64, entry: &str, child: u64, parent: u64, name: Option<&str>, file_or_folder: bool) -> Result<(), &'static str> {
    if !inner_name_ok(entry) {
        Err("bad-name")
    } else if !file_or_folder {
        Err("not-a-file-or-folder")
    } else if child == dir || (parent != 0 && parent != dir) {
        Err("wrong-parent")
    } else if name.is_some_and(|n| n != entry) {
        Err("wrong-name")
    } else {
        Ok(())
    }
}

/// Must this attribute of an object inside a kept folder go before the folder is anybody's? The rows always; what the
/// Trash wrote unless the folder goes back to its own person; what was remembered of an earlier setting-aside.
pub fn inner_strip(key: &str, put_back: bool) -> bool {
    key == "owner" || key.starts_with("grants:") || key.starts_with(una_abi::attr_keys_held::PREFIX) || (!put_back && key.starts_with(trash_keys()))
}

/// What every key the Trash writes starts with: the registry's own key without its last word.
fn trash_keys() -> &'static str {
    let k = una_abi::attr_keys::TRASH_ORIGIN;
    k.strip_suffix("origin").unwrap_or(k)
}

/// Why nothing was done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptNo {
    NotAdmin,
    Running,
    Gone,
    NotOffered,
    InUse,
    Damaged,
    Full,
    ReadOnly,
    Busy,
    NameTaken,
    NoRoom,
    NoSuchAccount,
    HomeClosed,
    /// The change was begun and its end is not known: it is finished or undone at the next start.
    Unfinished,
    /// New Account: the last write failed after the account was made, and the account was taken away again.
    Undone,
    /// The same, but the account could not be taken away: it stands, empty, and Give finishes the restore.
    AccountOnly,
}

impl KeptNo {
    pub const ALL: [KeptNo; 16] = [KeptNo::NotAdmin, KeptNo::Running, KeptNo::Gone, KeptNo::NotOffered, KeptNo::InUse, KeptNo::Damaged, KeptNo::Full, KeptNo::ReadOnly, KeptNo::Busy, KeptNo::NameTaken, KeptNo::NoRoom, KeptNo::NoSuchAccount, KeptNo::HomeClosed, KeptNo::Unfinished, KeptNo::Undone, KeptNo::AccountOnly];
    pub fn words(self) -> &'static str {
        match self {
            KeptNo::NotAdmin => "Only an administrator can do this.",
            KeptNo::Running => "Another restore is running. Try again when it is done.",
            KeptNo::Gone => "That folder is no longer in the list.",
            KeptNo::NotOffered => "That cannot be done with this folder.",
            KeptNo::InUse => "A file in this folder is in use. Close it and try again.",
            KeptNo::Damaged => "This folder is damaged. It stays closed and was not moved.",
            KeptNo::Full => "The disk is full. Nothing was moved.",
            KeptNo::ReadOnly => "This disk cannot be written. Nothing was moved.",
            KeptNo::Busy => "The disk is busy. Try again.",
            KeptNo::NameTaken => "That name is taken.",
            KeptNo::NoRoom => "There is no room for another account.",
            KeptNo::NoSuchAccount => "There is no account of that name.",
            KeptNo::HomeClosed => "The home folder of that account is closed.",
            KeptNo::Unfinished => "The move was not finished. Restart to finish it.",
            KeptNo::Undone => "Nothing was moved and no account was made. Try again.",
            KeptNo::AccountOnly => "The account was made without the files. Use Give for them.",
        }
    }
    pub fn reason(self) -> &'static str {
        match self {
            KeptNo::NotAdmin => "not-admin",
            KeptNo::Running => "running",
            KeptNo::Gone => "gone",
            KeptNo::NotOffered => "not-offered",
            KeptNo::InUse => "in-use",
            KeptNo::Damaged => "damaged",
            KeptNo::Full => "full",
            KeptNo::ReadOnly => "read-only",
            KeptNo::Busy => "busy",
            KeptNo::NameTaken => "name-taken",
            KeptNo::NoRoom => "no-room",
            KeptNo::NoSuchAccount => "no-such-account",
            KeptNo::HomeClosed => "home-closed",
            KeptNo::Unfinished => "unfinished",
            KeptNo::Undone => "undone",
            KeptNo::AccountOnly => "account-only",
        }
    }
}

/// What an administrator asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptAsk {
    Back,
    BackUnchecked,
    Give,
    /// Give, where the receiver is the administrator who gives.
    GiveSelf,
    New,
    Trash,
}

/// A question: `<name>` in `ask` and `lines` is an account name (at most 8 characters). The last button is Cancel and is
/// the default; the first does it.
pub struct Question {
    pub title: &'static str,
    pub ask: &'static str,
    pub lines: &'static str,
    pub yes: &'static str,
}

pub const CANCEL: &str = "Cancel";

pub fn kept_question(a: KeptAsk) -> Question {
    match a {
        KeptAsk::Back => Question { title: "Put Back", ask: "Put this folder back for <name>?", lines: "It becomes the home folder of <name> again.", yes: "Put Back" },
        KeptAsk::BackUnchecked => Question {
            title: "Put Back",
            ask: "Put this folder back for <name>?",
            lines: "UnaOS could not check that it belongs to <name>.\nIt becomes their home folder, with everything in it.",
            yes: "Put Back",
        },
        KeptAsk::Give => Question {
            title: "Give Files",
            ask: "Give these files to <name>?",
            lines: "They go in a new folder in the home of <name>.\nNothing already there is changed.",
            yes: "Give Files",
        },
        KeptAsk::GiveSelf => Question {
            title: "Give Files",
            ask: "Give these files to yourself?",
            lines: "They go in a new folder in your own home, and you can read them.\nNothing already there is changed.",
            yes: "Give Files",
        },
        KeptAsk::New => Question {
            title: "New Account",
            ask: "Make a new account with these files?",
            lines: "<name> will be a standard account with a new password.\nOld settings, login items and permissions are set aside.\nSaved passwords need the old password.",
            yes: "Create Account",
        },
        KeptAsk::Trash => Question { title: "Move to Trash", ask: "Move these files to your Trash?", lines: "They stay there until you empty the Trash.", yes: "Move to Trash" },
    }
}

/// The FAT folder move's journal `HCRON/HELDHOME/$MOVE`, written before anything changes:
/// `version 1 | place (0 home, 1 its Trash) | account length | 0 | first cluster u32 | old leaf [12] | account [8] |
/// new leaf [12] | crc32 of the first 40`, LE.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoveRec {
    pub trash: bool,
    acct: [u8; 8],
    alen: u8,
    pub cluster: u32,
    old: [u8; 12],
    new: [u8; 12],
}

pub const MOVE_REC_LEN: usize = 44;

impl MoveRec {
    pub fn new(old: &str, acct: &str, trash: bool, new: &str, cluster: u32) -> Option<MoveRec> {
        if !parked_leaf(old) || acct.is_empty() || acct.len() > 8 || new.len() != 11 || cluster < 2 {
            return None;
        }
        let (mut a, mut o, mut n) = ([0u8; 8], [0u8; 12], [0u8; 12]);
        a[..acct.len()].copy_from_slice(acct.as_bytes());
        o.copy_from_slice(old.as_bytes());
        n[..11].copy_from_slice(new.as_bytes());
        Some(MoveRec { trash, acct: a, alen: acct.len() as u8, cluster, old: o, new: n })
    }
    pub fn acct(&self) -> &str {
        core::str::from_utf8(&self.acct[..self.alen as usize]).unwrap_or("")
    }
    pub fn old(&self) -> &str {
        core::str::from_utf8(&self.old).unwrap_or("")
    }
    pub fn new_leaf(&self) -> &str {
        core::str::from_utf8(&self.new[..11]).unwrap_or("")
    }
    pub fn encode(&self) -> [u8; MOVE_REC_LEN] {
        let mut b = [0u8; MOVE_REC_LEN];
        b[0] = 1;
        b[1] = self.trash as u8;
        b[2] = self.alen;
        b[4..8].copy_from_slice(&self.cluster.to_le_bytes());
        b[8..20].copy_from_slice(&self.old);
        b[20..28].copy_from_slice(&self.acct);
        b[28..40].copy_from_slice(&self.new);
        let c = crc32_ieee(&b[..40]);
        b[40..].copy_from_slice(&c.to_le_bytes());
        b
    }
    /// `None`: torn, or not a journal. It is written before anything changes, so then nothing moved.
    pub fn decode(b: &[u8]) -> Option<MoveRec> {
        if b.len() != MOVE_REC_LEN || b[0] != 1 || u32::from_le_bytes([b[40], b[41], b[42], b[43]]) != crc32_ieee(&b[..40]) {
            return None;
        }
        let acct = core::str::from_utf8(b.get(20..20 + b[2] as usize)?).ok()?;
        MoveRec::new(core::str::from_utf8(&b[8..20]).ok()?, acct, b[1] == 1, core::str::from_utf8(&b[28..39]).ok()?, u32::from_le_bytes([b[4], b[5], b[6], b[7]]))
    }
}

/// What the start does with a journal it finds. `old`/`new` = the first cluster of the folder entry at the old name in
/// `HOME` and at the new name in the receiver's home (`None` = no such folder); `sound` = the folder's cluster is in use
/// and its `.` names itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveFix {
    /// Nothing is half done: remove the journal.
    Drop,
    /// Only the old name: point the folder's `..` at `HOME` again, then remove the journal.
    SetBack,
    /// Both names on one chain: mark the OLD one deleted (its clusters are never freed), then remove the journal.
    FinishDelete,
    /// Touch nothing, keep the journal, refuse new moves and keep the receiver's home closed.
    Keep,
}

pub fn move_fix(rec: &MoveRec, old: Option<u32>, new: Option<u32>, sound: bool) -> MoveFix {
    let (o, n) = (old == Some(rec.cluster), new == Some(rec.cluster));
    match (o, n) {
        (true, _) if !sound => MoveFix::Keep,
        (true, true) => MoveFix::FinishDelete,
        (true, false) => MoveFix::SetBack,
        (false, _) => MoveFix::Drop, // the old name is gone (or is another folder by now): no chain has two names
    }
}

// ── QUARRYPRINCIPAL C2 (LEDGER SR10298): who a line or a press at the glass acts as ──────────────────────────────────

/// Why the glass has no principal to act as.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlassWhy {
    /// The login or lock screen is up.
    Screen,
    /// Nobody is logged in.
    NoSession,
    /// The shell line was typed in a login that is over ([`line_live`]).
    Ended,
}

impl GlassWhy {
    /// The wire's word.
    pub fn word(self) -> &'static str {
        match self {
            GlassWhy::Screen => "screen",
            GlassWhy::NoSession => "no-session",
            GlassWhy::Ended => "ended",
        }
    }
    /// The words a person reads.
    pub fn clause(self) -> &'static str {
        match self {
            GlassWhy::Screen => "the screen is locked",
            GlassWhy::NoSession => "no one is logged in",
            GlassWhy::Ended => "it was typed before a logout",
        }
    }
}

/// The principal of the person at the glass. A build with no accounts, or with no login screen, has one console: the
/// machine's own, and it is the kernel. Otherwise: nobody while the screen is up, then the session's
/// `user:<name>#<uid>`, then `anon` in the root session, else nobody.
pub fn glass_principal(login_built: bool, screen_built: bool, screen_up: bool, session: Option<&str>, root_live: bool) -> Result<&str, GlassWhy> {
    if !login_built || !screen_built {
        return Ok("kernel");
    }
    if screen_up {
        return Err(GlassWhy::Screen);
    }
    match session {
        Some(s) => Ok(s),
        None if root_live => Ok("anon"),
        None => Err(GlassWhy::NoSession),
    }
}

/// May a shell line typed in login generation `typed` still act, now that the generation is `now`? `None`: a line of the
/// serial wire, which is the machine's console and no person's, so no logout ends it (review 844881e79, condition 1).
pub fn line_live(typed: Option<u32>, now: u32) -> bool {
    typed.is_none_or(|t| t == now)
}

/// May an account lose its administrator's role, or be deleted, on a machine with `admins` administrators? Never the only
/// one (review 844881e79, condition 4).
pub fn leaves_an_admin(is_admin: bool, admins: usize) -> bool {
    !is_admin || admins > 1
}

/// A store with accounts and no administrator: is its first account the machine's first, which R100 makes the
/// administrator? Uids are given in order and never again, so it is when no account was ever deleted. After a deletion
/// the account that is left is somebody else, and no load promotes it.
pub fn first_is_the_first(first_uid: u32, next_uid: u32, accounts: usize) -> bool {
    next_uid.checked_sub(first_uid).is_some_and(|given| given as usize == accounts)
}

/// The wire mark's rest value: no line of the serial wire is running.
pub const WIRE_NONE: u64 = u64::MAX;

/// Is `cur` the task running a wire line? An unknown task (`None`), the rest value and id 0 never are.
pub fn is_wire(mark: u64, cur: Option<u64>) -> bool {
    mark != WIRE_NONE && mark != 0 && cur == Some(mark)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::format;

    const KF: KeptFacts = KeptFacts { native: false, store: 7, live_store: 7, uid_live: true, home_standing: false, accounts: 2, max_accounts: 8, admin_home_open: true };

    /// HELDHOME (SR10305) step 1: what is offered. A folder from another users store is never "put back".
    #[test]
    fn kept_offers_follow_the_record() {
        assert_eq!(kept_offers(&KF), Offers { back: Back::Yes, give: true, new: true, trash: true });
        assert_eq!(kept_offers(&KeptFacts { store: 9, ..KF }).back, Back::No);
        assert_eq!(kept_offers(&KeptFacts { store: 0, ..KF }).back, Back::Unchecked);
        assert_eq!(kept_offers(&KeptFacts { store: 0, uid_live: false, ..KF }).back, Back::No);
        assert_eq!(kept_offers(&KeptFacts { home_standing: true, ..KF }).back, Back::No);
        assert_eq!(kept_offers(&KeptFacts { native: true, ..KF }).back, Back::No);
        assert!(!kept_offers(&KeptFacts { accounts: 8, ..KF }).new && !kept_offers(&KeptFacts { admin_home_open: false, ..KF }).trash);
    }

    /// Step 1: every question fits the dialog, names its account, and its first button is not the default.
    #[test]
    fn kept_questions_fit() {
        for a in [KeptAsk::Back, KeptAsk::BackUnchecked, KeptAsk::Give, KeptAsk::GiveSelf, KeptAsk::New, KeptAsk::Trash] {
            let q = kept_question(a);
            let n = Notice { title: q.title, text: q.lines, surface: Surface::Dialog, fill: ("<name>", 8) };
            assert!(notice_fits(&n), "{a:?}");
            assert!(q.ask.len() + 2 <= DIALOG_LINE && q.yes.len() <= 16 && q.yes != CANCEL, "{a:?}");
        }
        for w in KeptNo::ALL {
            assert!(w.words().len() <= 60 && w.words().ends_with('.'), "{w:?}");
        }
    }

    #[test]
    fn a_given_folder_never_takes_an_account_name() {
        for n in 1..=EARLIER_MAX {
            let l = earlier_leaf(n);
            let l = core::str::from_utf8(&l).unwrap();
            assert!(l.starts_with("EARLIER.") && !parked_leaf(l) && !kernel_leaf(l));
        }
        assert_eq!(&earlier_leaf(42), b"EARLIER.042");
    }

    /// Step 4: an entry that names somebody else's object, a wrong kind or a bad name is refused; an object with no
    /// recorded parent or name passes (measure condition 11).
    #[test]
    fn what_is_inside_must_belong_there() {
        assert!(inner_link(10, "a", 11, 10, Some("a"), true).is_ok());
        assert!(inner_link(10, "a", 11, 0, None, true).is_ok() && inner_link(10, "a", 11, 10, None, true).is_ok());
        assert_eq!(inner_link(10, "a", 11, 12, Some("a"), true), Err("wrong-parent"));
        assert_eq!(inner_link(10, "a", 10, 0, None, true), Err("wrong-parent"));
        assert_eq!(inner_link(10, "a", 11, 10, Some("b"), true), Err("wrong-name"));
        assert_eq!(inner_link(10, "a", 11, 10, Some("a"), false), Err("not-a-file-or-folder"));
        for n in ["", ".", "..", "a/b", "a\0", "a\n", "\u{85}"] {
            assert_eq!(inner_link(10, n, 11, 10, None, true), Err("bad-name"), "{n:?}");
        }
        for k in ["owner", "grants:user:x#1", una_abi::attr_keys::TRASH_ORIGIN, una_abi::attr_keys::TRASH_TIME, una_abi::attr_keys::TRASH_BY, una_abi::attr_keys_held::NAME] {
            assert!(inner_strip(k, false), "{k}");
        }
        assert!(trash_keys().ends_with("trash-"));
        assert!(!inner_strip(una_abi::attr_keys::TRASH_ORIGIN, true) && inner_strip("owner", true) && !inner_strip(una_abi::attr_keys::TYPE, false));
    }

    /// Step 7: the journal, and what the start makes of it.
    #[test]
    fn a_folder_move_is_finished_or_undone() {
        let r = MoveRec::new("000003EA.000", "una", false, "EARLIER.001", 77).unwrap();
        let b = r.encode();
        assert_eq!(MoveRec::decode(&b), Some(r));
        assert_eq!((r.old(), r.acct(), r.new_leaf()), ("000003EA.000", "una", "EARLIER.001"));
        for i in 0..b.len() {
            let mut t = b;
            t[i] ^= 1;
            assert_eq!(MoveRec::decode(&t), None, "byte {i}");
        }
        assert!(MoveRec::new("UNA", "una", false, "EARLIER.001", 77).is_none() && MoveRec::new("000003EA.000", "una", false, "EARLIER.001", 1).is_none());
        assert_eq!(move_fix(&r, Some(77), None, true), MoveFix::SetBack);
        assert_eq!(move_fix(&r, Some(77), Some(77), true), MoveFix::FinishDelete);
        assert_eq!(move_fix(&r, None, Some(77), true), MoveFix::Drop);
        assert_eq!(move_fix(&r, Some(80), Some(77), true), MoveFix::Drop);
        assert_eq!(move_fix(&r, Some(77), None, false), MoveFix::Keep);
        assert_eq!(move_fix(&r, Some(77), Some(77), false), MoveFix::Keep);
    }

    /// HELDHOME (SR10305) fault 4: neither Return nor a second press of the Delete key deletes an account.
    #[test]
    fn the_default_never_deletes_an_account() {
        assert_eq!(delete_ask(AskInput::Return), Some(false));
        assert_eq!(delete_ask(AskInput::Escape), Some(false));
        assert_eq!(delete_ask(AskInput::PressCancel), Some(false));
        assert_eq!(delete_ask(AskInput::DeleteKey), None);
        assert_eq!(delete_ask(AskInput::PressDelete), Some(true));
    }

    /// HELDHOME (SR10305) fault 2: the record keeps the name, the uid and the store; a torn one is no record.
    #[test]
    fn a_held_record_remembers_whose_it_was() {
        let r = HeldRec::new("una", 1002, 0xdead_beef_0102_0304, HeldWhy::Deleted, 1_800_000_000).unwrap();
        let b = held_encode(&r);
        assert_eq!(held_decode(&b), Some(r));
        assert_eq!(held_decode(&b).unwrap().name(), "una");
        for i in 0..b.len() {
            let mut t = b;
            t[i] ^= 0x40;
            assert_eq!(held_decode(&t), None, "byte {i}");
        }
        assert!(held_decode(&b[..43]).is_none() && held_decode(&[]).is_none());
        assert!(HeldRec::new("", 1, 1, HeldWhy::Deleted, 0).is_none() && HeldRec::new("12345678901234567", 1, 1, HeldWhy::Deleted, 0).is_none());
        assert!(held_blocks(None, 7) && held_blocks(Some(&r), r.store) && !held_blocks(Some(&r), 7));
        assert!(held_blocks(Some(&HeldRec { store: 0, ..r }), 7));
    }

    /// HELDHOME (SR10305) fault 1: a set-aside home is closed to every principal, whatever rows it has or lacks.
    #[test]
    fn a_set_aside_home_is_sealed() {
        for p in ["/APPS/../HOME/00AB12CD.000/x", "/HOME/./00AB12CD.000/x", "/..", "."] {
            assert!(!foreign_fat_read(p, "user:una#1002", Some("user:una#1002"), None).unwrap().permitted(), "{p}");
        }
        for p in ["/HOME/000003EA.000", "/HOME/000003EA.000/notes.txt", "/home/000003ea.017/a/b"] {
            for row in [Row::None, Row::Admits, Row::Refuses, Row::Unknown] {
                assert!(!boot_fat_read(p, false, "user:una#1002", row).permitted(), "{p} {row:?}");
                assert!(!boot_fat_write(p, "user:una#1002", row, &[]).permitted(), "{p} {row:?}");
            }
            assert!(!boot_fat_create(p, "user:una#1002", &[]).permitted());
            assert!(!foreign_fat_read(p, "user:una#1002", Some("user:una#1002"), None).unwrap().permitted());
        }
        for l in ["una", "000003EA", "000003EA.00", "000003EA.0000", "00003EA.000", "000003EG.000", "000003EA.0A0", "+00003EA.000"] {
            assert!(!parked_leaf(l), "{l}");
        }
        assert_eq!(parked_uid("000003EA.000"), Some(1002));
        assert!(!owner_reads_public(Some(SEALED_OWNER)) && !grants_count(Some(SEALED_OWNER)));
        assert!(!owner_write(Some(SEALED_OWNER), "user:una#1002", Want::Modify).permitted());
        assert!(owner_write(Some(SEALED_OWNER), "kernel", Want::Modify).permitted());
    }

    /// Review dfa26850e C3: every notice fits the surface that shows it (nothing is cut).
    #[test]
    fn c3_every_notice_fits_its_surface() {
        for s in SAYS {
            assert!(s.room() >= 24, "{}...{}", s.before, s.after);
        }
        for w in WHYS.iter().copied().chain([GlassWhy::Screen.clause(), GlassWhy::NoSession.clause(), GlassWhy::Ended.clause()]) {
            assert!(w.is_ascii() && w.len() < TOAST_LINE, "{}", w);
        }
        for l in LEADS {
            assert!(l.is_ascii() && l.len() < DIALOG_LINE, "{}", l);
        }
        for l in TITLES {
            assert!(l.is_ascii() && l.len() <= NOTICE_TITLE, "{}", l);
        }
        for (n, w) in WHY_CODES {
            assert!(w.contains(&format!("(code {})", n)) && w.len() < TOAST_LINE, "{}", w);
        }
        for n in NOTICES {
            assert!(notice_fits(n), "{:?} \"{}\" does not fit: {}", n.surface, n.title, n.text);
            assert!(n.fill.0.is_empty() || n.text.contains(n.fill.0), "\"{}\" has no {}", n.title, n.fill.0);
        }
        let cut = Notice { title: "x", text: "Your home folder could not be checked, so it is not opened this session.", surface: Surface::Dialog, fill: ("", 0) };
        assert!(!notice_fits(&cut));
    }

    /// Review R9: a word with a clause has one that is under the fit test; one without is said by its number.
    #[test]
    fn every_reason_has_its_own_words() {
        for (word, why) in WHY_WORDS {
            assert!(WHYS.contains(&why), "{word}: \"{why}\" is not under the fit test");
            assert_eq!(why_word(word), Some(why), "{word} is listed twice");
        }
        assert_eq!(why_word("nospace"), Some(WHY_FULL));
        assert_eq!(why_word("unafs-rename"), None);
        assert_eq!(why_code(-5), "it failed (code 5)");
        assert_eq!(why_code(-9999), WHY_FAILED);
    }

    /// Review 844881e79, condition 1. Go-red: answer `true`.
    #[test]
    fn a_line_ends_with_the_login_it_was_typed_in() {
        assert!(line_live(Some(7), 7) && !line_live(Some(7), 8) && !line_live(Some(7), 9));
        assert!(line_live(None, 7) && line_live(None, 8), "the serial wire's");
    }

    /// Review 844881e79, condition 4. Go-red: answer `true`.
    #[test]
    fn a_machine_keeps_its_administrator() {
        assert!(!leaves_an_admin(true, 1) && leaves_an_admin(true, 2) && leaves_an_admin(false, 1) && leaves_an_admin(false, 0));
        assert!(first_is_the_first(40, 41, 1) && first_is_the_first(40, 43, 3));
        assert!(!first_is_the_first(41, 42 + 1, 1), "a later account was deleted");
        assert!(!first_is_the_first(40, 43, 2) && !first_is_the_first(9, 3, 1));
    }

    /// Review R8. Go-red: cut at the end.
    #[test]
    fn a_long_name_loses_its_middle() {
        let shorten = |n: &str, room| { let p = shorten(n, room); format!("{}{}{}", p.0, p.1, p.2) };
        assert_eq!(shorten("NOTES.TXT", 40), "NOTES.TXT");
        let long = "a very long name for a holiday picture that goes on and on 2026-12-22.jpeg";
        for room in [8, 24, 40, 61] {
            let s = shorten(long, room);
            assert_eq!(s.chars().count(), room, "{s}");
            assert!(room < 24 || (s.starts_with("a very") && s.ends_with(".jpeg") && s.contains("...")), "{s}");
        }
        let odd = "\u{e9}".repeat(90);
        assert_eq!(shorten(&odd, 40).chars().count(), 40);
        assert_eq!(shorten(&format!("x.{}", "y".repeat(90)), 40).len(), 40);
    }

    /// QUARRYPRINCIPAL C1 (SR10298): every bare principal of the kernel is refused as a new account's name.
    #[test]
    fn no_new_account_takes_a_principals_name() {
        for n in ["kernel", "anon", "machine", "system", "scratch", "Kernel", "SYSTEM"] {
            assert!(reserved_name(n.as_bytes()), "{n}");
        }
        for n in ["una", "kernel1", "kerne", "root", "systems", ""] {
            assert!(!reserved_name(n.as_bytes()), "{n}");
        }
        for n in [MACHINE_OWNER, SYSTEM_OWNER, SCRATCH_OWNER] {
            assert!(reserved_name(n.as_bytes()));
        }
    }

    /// QUARRYPRINCIPAL C2 (SR10298): the six arms, and the two builds whose console is the machine's.
    #[test]
    fn the_glass_is_the_person() {
        let g = glass_principal;
        assert_eq!(g(false, true, false, None, false), Ok("kernel"));
        assert_eq!(g(true, false, false, Some(UNA), false), Ok("kernel"));
        assert_eq!(g(true, false, true, None, false), Ok("kernel"));
        assert_eq!(g(true, true, true, Some(UNA), true), Err(GlassWhy::Screen));
        assert_eq!(g(true, true, false, Some(UNA), true), Ok(UNA));
        assert_eq!(g(true, true, false, None, true), Ok("anon"));
        assert_eq!(g(true, true, false, None, false), Err(GlassWhy::NoSession));
    }

    /// QUARRYPRINCIPAL C2 (SR10298): the mark fails closed.
    #[test]
    fn only_the_marked_task_is_the_wire() {
        for (m, c) in [(WIRE_NONE, Some(5)), (WIRE_NONE, None), (0, Some(0)), (0, None), (5, None), (5, Some(6)), (WIRE_NONE, Some(WIRE_NONE))] {
            assert!(!is_wire(m, c), "{m} {c:?}");
        }
        assert!(is_wire(5, Some(5)));
    }

    const ANON: &str = "anon";
    const UNA: &str = "user:una#1001";

    fn r(p: &str, d: bool, who: &str, row: Row) -> bool {
        boot_fat_read(p, d, who, row).permitted()
    }

    #[test]
    fn kernel_only_set() {
        for p in ["/USERS.DAT", "/users.dat", "/HCRON/BTBOND.DAT", "/hcron", "//HCRON/X", "HCRON/BTBOND.DAT", "/system/USERS.NEW", "/UNAFS.ATR", "/HOME/UNA/USERS.DAT",
            "/USERS~1.DAT", "/users~12.new", "/USER~100.DAT", "/UNAFS~2.ATR", "/HCRON~1", "/HCRON~1/X", "/USERS.DAT.", "/USERS.DAT .", "/hcron. /X"] {
            assert!(kernel_only(p), "{p}");
        }
        for p in ["/", "/SYSTEM/fonts/x.ttf", "/USERS.TXT", "/HCRONX/A", "/apps/HCRON.ELF", "/USERS~1.TXT", "/USERSL~1.DAT", "/USERS~.DAT", "/USERS~x.DAT", "/~1.DAT", "/U~1.DAT", "/USERS~1", "/HCRON~1.ELF", "/USERS~1234567.DAT"] {
            assert!(!kernel_only(p), "{p}");
        }
    }

    #[test]
    fn kernel_only_beats_an_owner_row() {
        assert!(!r("/USERS.NEW", false, UNA, Row::Admits));
        assert!(!r("/HCRON/MINE.DAT", false, UNA, Row::Admits));
    }

    #[test]
    fn owner_rows() {
        assert!(r("/OTHER.BIN", false, ANON, Row::Admits));
        assert!(!r("/OTHER.BIN", false, ANON, Row::Refuses));
        assert!(!r("/SYSTEM/doc/welcome.html", false, ANON, Row::Refuses), "a row refuses even in a public tree");
        assert!(!r("/SYSTEM/doc/welcome.html", false, ANON, Row::Unknown), "doubt is a refusal");
        assert!(r("/HOME/BOB/NOTES.TXT", false, UNA, Row::Admits), "a grantee reads a file it was granted");
    }

    #[test]
    fn public_trees_any_case() {
        for p in ["/APPS/MIDDEN.ELF", "/apps", "/lib/x.so", "/system/trust/roots.pem", "/SYSTEM/fonts/a.ttf", "/SRC/unaos/arroyo", "/EFI/BOOT/BOOTX64.EFI", "/settings/accessibility", "/data/x"] {
            assert!(r(p, false, ANON, Row::None), "{p}");
        }
    }

    #[test]
    fn homes() {
        assert!(r("/home", true, ANON, Row::None));
        assert!(r("/HOME/UNA", true, UNA, Row::None));
        assert!(r("/home/una/settings/aether", false, UNA, Row::None));
        assert!(!r("/HOME/UNA/settings/aether", false, ANON, Row::None));
        assert!(!r("/HOME/UNA", true, "user:bob#1002", Row::None));
        assert!(!r("/HOME/UNA/x", false, "user:unab#1002", Row::None));
        assert!(!r("/HOME/UNA/x", false, "user:#1", Row::None));
    }

    #[test]
    fn root_and_unnamed_trees() {
        assert!(r("/", true, ANON, Row::None));
        assert!(r("/KERNEL.ELF", false, ANON, Row::None));
        assert!(r("/TESTS.LIST", false, ANON, Row::None));
        assert!(!r("/VAR", true, ANON, Row::None));
        assert!(!r("/VAR/log/x", false, ANON, Row::None));
        assert!(!r("/overlays/a.dtbo", false, ANON, Row::None));
        assert!(!r("relative", false, ANON, Row::None));
        assert!(!r("/SYSTEM/../HCRON/X", false, ANON, Row::None));
    }

    #[test]
    fn kind_asked_only_where_it_decides() {
        for p in ["/KERNEL.ELF", "/VAR", "/overlays"] {
            assert!(needs_kind(p), "{p}");
        }
        for p in ["/", "/SYSTEM", "/system/fonts/a.ttf", "/APPS/X.ELF", "/HOME", "/HOME/UNA/x", "/USERS.DAT", "/HCRON", "/VAR/log"] {
            assert!(!needs_kind(p), "{p}");
        }
        // where it is not asked, the verdict must not depend on it
        for p in ["/", "/SYSTEM", "/system/fonts/a.ttf", "/HOME", "/USERS.DAT", "/VAR/log"] {
            assert_eq!(boot_fat_read(p, true, ANON, Row::None), boot_fat_read(p, false, ANON, Row::None), "{p}");
        }
    }

    #[test]
    fn faces() {
        assert!(public_face("/system/fonts/inter.ttf"));
        assert!(public_face("/boot/system/fonts/DejaVuSans.ttf"));
        assert!(!public_face("/system/USERS.DAT"));
        assert!(!public_face("/system/fonts"));
        assert!(!public_face("/home/una/system/fonts/x.ttf"));
        assert!(!public_face("/system/fonts/sub/x.ttf"));
        assert!(!public_face("/system/fonts/../USERS.DAT"));
        assert!(!public_face("system/fonts/x.ttf"));
        assert!(!public_face("/apps/fonts/x.ttf"));
        assert!(!public_face("/system/doc/welcome.html"));
        assert!(!public_face("/home/system/fonts/x.ttf"));
    }

    #[test]
    fn requests() {
        let mk = |path: &str, flags: u16, data: &[u8], rsv: u32| {
            let mut v = alloc_free_vec();
            v.extend_from_slice(&(path.len() as u16).to_le_bytes());
            v.extend_from_slice(&flags.to_le_bytes());
            v.extend_from_slice(&rsv.to_le_bytes());
            v.extend_from_slice(&7u64.to_le_bytes());
            v.extend_from_slice(path.as_bytes());
            v.extend_from_slice(data);
            v
        };
        let q = mk("/system/x", 0, b"", 0);
        let got = parse_request(&q, true, 1, 1024).unwrap();
        assert_eq!((got.path, got.off, got.data.len()), ("/system/x", 7, 0));
        assert_eq!(parse_request(&mk("/", 1, b"", 0), true, 1, 1024).map(|r| r.path), Ok("/"));
        assert_eq!(parse_request(&mk("/", 0, b"", 0), true, 1, 1024), Err(BadRequest::Path));
        assert_eq!(parse_request(&mk("/a", 2, b"", 0), true, 1, 1024), Err(BadRequest::ReadShape));
        assert_eq!(parse_request(&mk("/a", 0, b"x", 0), true, 1, 1024), Err(BadRequest::ReadShape));
        assert_eq!(parse_request(&mk("/a", 0, b"", 1), true, 1, 1024), Err(BadRequest::Header));
        assert_eq!(parse_request(&mk("/a/../b", 0, b"x", 0), false, 1, 1024), Err(BadRequest::Path));
        assert_eq!(parse_request(&mk("/a//b", 0, b"x", 0), false, 1, 1024), Err(BadRequest::Path));
        assert_eq!(parse_request(&mk("/abc", 0, b"x", 0), false, 1, 2), Err(BadRequest::Short));
        assert_eq!(parse_request(&[0u8; 15], false, 1, 1024), Err(BadRequest::Short));
        assert_eq!(parse_request(&mk("/a", 0, b"data", 0), false, 1, 1024).map(|r| r.data), Ok(&b"data"[..]));
    }

    extern crate std;
    fn alloc_free_vec() -> std::vec::Vec<u8> {
        std::vec::Vec::new()
    }
}

#[cfg(test)]
mod tests2 {
    //! PATHAUTH2 (SR10257): one test per rule; `core-mutations2.log` (evidence) records each going red.
    use super::*;
    /// Root names the EL0 fixtures only read or execute (program images). Host-test data only (PATHAUTH3).
    const READ_ONLY_LEAVES: [&str; 4] = ["HELLO.BIN", "MIDDEN.BIN", "K2OWN.BIN", "K2IMP.BIN"];
    /// Names the aarch64 fixtures handle AS THE KERNEL (`create_in_root` / `create_in_dir` / `open_locate` called
    /// directly), where no ring-3 rule applies; listed so the test still goes red on an unclassified new name.
    const KERNEL_SIDE_LEAVES: [&str; 20] = [
        "UNAFS.ATR", "PERSF.BIN", "PERSPUB.BIN", "CORRF.BIN", "K3REV.BIN", "K9PA.BIN", "K9PB.BIN", "K5LCK.BIN", "FDF.BIN",
        "FDFT.BIN", "FMA.BIN", "FMB.BIN", "FMC.BIN", "FMD.BIN", "FME.BIN", "CLK3.BIN", "ROWKEEP.BIN", "ROWKEEP2.BIN", "~BW00F3.TMP", "ROWKEEP.DIR", // the owner-row witness (SR10299)
    ];
    extern crate std;
    use std::string::String;
    use std::vec::Vec;

    const UNA: &str = "user:una#1001";

    #[test]
    fn the_stamp_heals_only_on_positive_evidence() {
        // PATHAUTH3 rev2: a stat that answers an error (a mount error arrives as Backend) latches; it never renames.
        assert_eq!(tree_act(TreeFound::Unreadable), TreeAct::Latch);
        assert_eq!(tree_act(TreeFound::NotDir), TreeAct::Hold);
        assert_eq!(tree_act(TreeFound::Absent), TreeAct::Create);
        assert_eq!(tree_act(TreeFound::Dir), TreeAct::Keep);
        assert_eq!(varlog_act(None, 512), TreeAct::Latch, "an unlisted /var/log is no evidence");
        assert_eq!(varlog_act(Some(513), 512), TreeAct::Hold);
        assert_eq!(varlog_act(Some(512), 512), TreeAct::Keep);
    }

    #[test]
    fn a_stamp_with_no_answer_is_retried_and_said_apart() {
        for r in ["tree-stat", "tree-row-read", "varlog-list", "varlog-hold"] {
            assert_eq!(stamp_fail_class(r, false), StampFail::NoAnswer, "{r}");
        }
        for r in ["tree-create", "tree-row-write", "scratch-create", "scratch-row", "varlog-create", "varlog-row-write", "hold-full", "forced"] {
            assert_eq!(stamp_fail_class(r, false), StampFail::OnDisk, "{r}");
            assert_eq!(stamp_fail_class(r, true), StampFail::NoAnswer, "a mount error under {r} is no answer");
        }
    }

    #[test]
    fn a_legacy_home_is_held_only_on_positive_evidence() {
        let want = "user:una#1001";
        assert_eq!(home_setup(Ok(Some(want)), [], HomeWalk::Unreadable, want), HomeSetup::Act(Home::Keep));
        assert_eq!(home_setup(Err(()), [], HomeWalk::Done, want), HomeSetup::Refuse, "an unreadable home row");
        assert_eq!(home_setup(Ok(None), [], HomeWalk::Unreadable, want), HomeSetup::Refuse, "an unreadable walk is doubt");
        assert_eq!(home_setup(Ok(None), [want, "machine"], HomeWalk::Unreadable, want), HomeSetup::Refuse);
        assert_eq!(home_setup(Ok(None), ["anon"], HomeWalk::Unreadable, want), HomeSetup::Act(Home::Hold), "a foreign row read before the doubt");
        assert_eq!(home_setup(Ok(Some("anon")), [], HomeWalk::Unreadable, want), HomeSetup::Act(Home::Hold));
        assert_eq!(home_setup(Ok(None), [], HomeWalk::OverCap, want), HomeSetup::Act(Home::Hold));
        assert_eq!(home_setup(Ok(Some("machine")), [want], HomeWalk::Done, want), HomeSetup::Act(Home::Adopt));
    }

    #[test]
    fn owner_write_table_every_want_by_row() {
        // PATHAUTH3 R2.1 (SR10269): every Want x row. Go-red: let a grantee Leave (see grants_count).
        let a = "user:a#1";
        let b = "user:b#2";
        let s = Some(SCRATCH_OWNER);
        assert!(owner_write(s, "anon", Want::Enter).permitted());
        assert!(owner_write(s, b, Want::Enter).permitted());
        assert!(owner_write(s, a, Want::Leave(Some(a))).permitted());
        assert!(!owner_write(s, b, Want::Leave(Some(a))).permitted());
        assert_eq!(owner_write(s, b, Want::Leave(Some(a))).reason(), "scratch-leave");
        assert!(!owner_write(s, "anon", Want::Leave(None)).permitted());
        assert!(!owner_write(s, a, Want::Modify).permitted());
        for w in [Want::Modify, Want::Enter, Want::Leave(Some(a)), Want::Leave(None)] {
            assert!(owner_write(s, "kernel", w).permitted());
            assert!(owner_write(None, "anon", w).permitted());
            assert!(owner_write(Some(a), a, w).permitted());
            assert!(!owner_write(Some(a), b, w).permitted());
            assert!(owner_write(Some(a), "kernel", w).permitted());
        }
        assert!(!grants_count(s));
        assert!(grants_count(Some(a)) && grants_count(None));
        assert!(owner_reads_public(s));
    }

    #[test]
    fn a_kernel_create_under_scratch_is_the_kernels() {
        // PATHAUTH3 R2.1 (SR10269). Go-red: a kernel file under scratch taking `scratch`.
        let s = Some(SCRATCH_OWNER);
        assert_eq!(create_row("/var/tmp/linux", s), s);
        assert_eq!(create_row("/var/tmp/unafsgrow.img", s), Some(MACHINE_OWNER));
        assert_eq!(create_row("/var/tmp/linux/x", s), Some(MACHINE_OWNER));
        assert_eq!(create_row("/var/tmp", Some(MACHINE_OWNER)), None);
    }

    #[test]
    fn the_nearest_row_governs_and_doubt_refuses() {
        // PATHAUTH3 R1b (SR10269). Go-red: an overflow answering None.
        assert_eq!(nearest_row([Ok(true)], WALK_MAX), Eff::Row(0));
        assert_eq!(nearest_row([Ok(false), Ok(false), Ok(true), Ok(true)], WALK_MAX), Eff::Row(2));
        assert_eq!(nearest_row([Ok(false), Ok(false)], WALK_MAX), Eff::None);
        assert_eq!(nearest_row([Ok(false), Err(()), Ok(true)], WALK_MAX), Eff::Doubt);
        assert_eq!(nearest_row(core::iter::repeat(Ok(false)).take(WALK_MAX + 1), WALK_MAX), Eff::Doubt);
        assert_eq!(nearest_row(core::iter::repeat(Ok(false)).take(WALK_MAX), WALK_MAX), Eff::None);
        assert!(!restore_attr_ok("owner") && !restore_attr_ok("grants:user:a#1") && !restore_attr_ok(una_abi::attr_keys::TRASH_ORIGIN));
        assert!(restore_attr_ok(una_abi::attr_keys::VERSION) && restore_attr_ok("ownerx"));
    }

    #[test]
    fn the_row_cache_is_used_only_at_its_generation_with_nothing_staged() {
        // PATHAUTH3 R2.9 (SR10269). Go-red: ignore the generation; fill while staged.
        assert!(cache_use(7, 7, false));
        assert!(!cache_use(7, 8, false));
        assert!(!cache_use(7, 7, true));
        assert!(!cache_use(8, 8, true)); // never filled while staged
    }

    #[test]
    fn a_fat_home_is_bound_to_its_uid_and_a_foreign_home_to_the_session() {
        // PATHAUTH3 R1c (SR10269). Go-red: Adopt a mismatched record; compare names instead of the principal.
        assert_eq!(fat_home_verdict(Some(7), 7, true), FatHome::Keep);
        assert_eq!(fat_home_verdict(Some(7), 7, false), FatHome::Keep);
        assert_eq!(fat_home_verdict(Some(6), 7, true), FatHome::Hold);
        assert_eq!(fat_home_verdict(Some(6), 7, false), FatHome::Hold);
        assert_eq!(fat_home_verdict(None, 7, false), FatHome::Adopt);
        assert_eq!(fat_home_verdict(None, 7, true), FatHome::Hold);
        let a = "user:alice#5";
        assert!(foreign_fat_read("/HOME/ALICE/F.TXT", a, Some(a), None).unwrap().permitted());
        assert!(!foreign_fat_read("/HOME/ALICE/F.TXT", "user:alice#9", Some(a), None).unwrap().permitted());
        assert!(!foreign_fat_read("/home/bob/x", "anon", Some(a), None).unwrap().permitted());
        assert!(!foreign_fat_read("/HOME/ALICE/F.TXT", a, None, None).unwrap().permitted());
        assert!(!foreign_fat_read("/USERS.DAT", a, Some(a), None).unwrap().permitted());
        assert!(foreign_fat_read("/HOME/X", "kernel", None, None).unwrap().permitted());
        assert!(foreign_fat_read("/PHOTOS/A.JPG", a, Some(a), None).is_none());
        assert!(session_only(a, Some(a)) && !session_only(a, None));
    }

    #[test]
    fn a_home_record_names_its_store() {
        let r = HomeRec { uid: 0x0012_3456, store: 0xA1B2_C3D4_E5F6_0718 };
        let b = homeuid_encode(r);
        assert_eq!(homeuid_decode(&b, 9), Some(r));
        let mut bad = b;
        bad[5] ^= 1;
        assert_eq!(homeuid_decode(&bad, 9), None, "a damaged record is not a record");
        assert_eq!(homeuid_decode(&r.uid.to_le_bytes(), 9), Some(HomeRec { uid: r.uid, store: 9 }));
        assert_eq!(fat_home_store_verdict(Some(r), r.uid, r.store, true), (FatHome::Keep, "home-own"));
        assert_eq!(fat_home_store_verdict(Some(r), r.uid, r.store ^ 1, true), (FatHome::Hold, "home-other-store"));
        assert_eq!(fat_home_store_verdict(Some(r), r.uid + 1, r.store, true).0, FatHome::Hold);
        assert_eq!(fat_home_store_verdict(None, r.uid, r.store, false).0, FatHome::Adopt);
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn a_listing_shows_only_what_its_caller_may_read() {
        assert!(list_entry_visible(Some(true)));
        assert!(!list_entry_visible(Some(false)));
        assert!(!list_entry_visible(None), "a Doubt hides the entry");
        for n in ["USERS.DAT", "USERS.NEW", "HCRON", "UNAFS.ATR"] {
            assert!(!boot_fat_list_entry(n, false, true), "{} is listed to a program", n);
            assert!(boot_fat_list_entry(n, true, false), "{} is hidden from the kernel", n);
        }
        assert!(boot_fat_list_entry("APPS", false, true));
        assert!(!boot_fat_list_entry("K2PRIV.BIN", false, false), "a private file is listed to another program");
    }

    #[test]
    fn a_fat_pin_holds_only_its_own_entry() {
        let mut raw = [0u8; 32];
        raw[0..11].copy_from_slice(b"NOTES   TXT");
        raw[13..18].copy_from_slice(&[1, 2, 3, 4, 5]);
        raw[26] = 9; // cluster 9
        let pin = FatPinRec::of(&raw);
        assert!(fat_obj_live(&raw, &pin));
        let mut other = raw;
        other[0..11].copy_from_slice(b"OTHER   TXT");
        assert!(!fat_obj_live(&other, &pin), "a new name in the slot is another object");
        let mut del = raw;
        del[0] = 0xE5;
        assert!(!fat_obj_live(&del, &pin), "a deleted slot is not the object");
        let mut stamp = raw;
        stamp[15] = 0xAA;
        assert!(!fat_obj_live(&stamp, &pin), "another create stamp is another object");
        let mut moved = raw;
        moved[26] = 10;
        assert!(!fat_obj_live(&moved, &pin), "another chain is another object");
        let mut empty = raw;
        empty[26] = 0;
        let ep = FatPinRec::of(&empty);
        assert!(fat_obj_live(&raw, &ep), "a pinned empty file keeps its pin when its first write gives it a cluster");
        assert_eq!(fat_raw_cluster(&{ let mut r = raw; r[20] = 1; r }), (1 << 16) | 9);
    }

    #[test]
    fn a_card_is_bound_to_the_session_present_at_insert() {
        // PATHAUTH3 R2.2 (SR10269). Go-red: an unbound card served to anyone.
        let (a, b) = ("user:a#1", "user:b#2");
        assert!(vol_bind_verdict(VolBind::Bound(a), a).permitted());
        assert!(!vol_bind_verdict(VolBind::Bound(a), b).permitted());
        assert!(!vol_bind_verdict(VolBind::Bound(a), "anon").permitted());
        assert!(!vol_bind_verdict(VolBind::Unbound, a).permitted());
        assert!(!vol_bind_verdict(VolBind::Ended, a).permitted());
        for bnd in [VolBind::Unbound, VolBind::Ended, VolBind::Bound(a)] {
            assert!(vol_bind_verdict(bnd, "kernel").permitted());
        }
        assert_eq!(vol_bind_verdict(VolBind::Bound(a), b).reason(), "card-other-session");
    }

    #[test]
    fn machine_reads_public_and_rows() {
        assert!(owner_reads_public(None));
        assert!(owner_reads_public(Some("system")));
        assert!(owner_reads_public(Some("machine")));
        assert!(!owner_reads_public(Some("kernel")), "the stores' row is private");
        assert!(!owner_reads_public(Some(UNA)));
        // no principal spelling is the owner value
        for p in ["anon", "kernel", UNA, "prog:MIDDEN.BIN", "sha256:00"] {
            assert_ne!(p, MACHINE_OWNER);
        }
    }

    #[test]
    fn kernel_made_objects_take_the_parents_row() {
        assert_eq!(create_row("/var/log/panic.last", Some("machine")), Some("machine"));
        assert_eq!(create_row("/home/una/.Trash", Some(UNA)), Some(UNA));
        assert_eq!(create_row("/system/filetypes", Some("system")), None, "a system tree inherits by walk");
        assert_eq!(create_row("/var/tmp/una", None), None);
        assert_eq!(create_row("/var/tmp", Some("machine")), None, "the public scratch carries no row");
        assert_eq!(create_row("//var/tmp", Some("machine")), None);
        assert_eq!(create_row("/var/tmpx", Some("machine")), Some("machine"));
    }

    #[test]
    fn homes_are_never_handed_over() {
        let want = "user:una#1001";
        assert_eq!(home_verdict(Some(want), [], false, want), Home::Keep);
        assert_eq!(home_verdict(None, [], false, want), Home::Adopt);
        assert_eq!(home_verdict(Some("machine"), [want, "machine"], false, want), Home::Adopt);
        assert_eq!(home_verdict(Some("anon"), [], false, want), Home::Hold, "a program's squat");
        assert_eq!(home_verdict(Some("user:una#999"), [], false, want), Home::Hold, "a deleted uid's home");
        assert_eq!(home_verdict(None, ["anon"], false, want), Home::Hold, "a planted child");
        assert_eq!(home_verdict(None, [], true, want), Home::Hold, "the walk overflowed");
    }

    #[test]
    fn the_door_authorizes_at_the_nearest_existing_path() {
        let have = ["/", "/system", "/system/USERS.DAT", "/home"];
        let ex = |p: &str| have.contains(&p);
        assert_eq!(nearest_existing("/system/USERS.DAT", ex), "/system/USERS.DAT");
        assert_eq!(nearest_existing("/system/NO.DAT", ex), "/system");
        assert_eq!(nearest_existing("/system/USERS.DAT/x/y", ex), "/system/USERS.DAT");
        assert_eq!(nearest_existing("/HCRON/x/y", ex), "/");
        assert_eq!(nearest_existing("/home/bob/a/b", ex), "/home");
        assert_eq!(nearest_existing("/", ex), "/");
    }

    #[test]
    fn boot_fat_writes_need_a_row_or_the_callers_home() {
        assert!(boot_fat_write("/K2PRIV.BIN", "anon", Row::Admits, &FIXTURE_LEAVES).permitted());
        assert!(!boot_fat_write("/CONFIG.TXT", "anon", Row::None, &FIXTURE_LEAVES).permitted(), "no row never means anyone");
        assert!(!boot_fat_write("/KERNEL8.IMG", UNA, Row::None, &FIXTURE_LEAVES).permitted());
        assert!(!boot_fat_write("/APPS/MIDDEN.ELF", UNA, Row::None, &FIXTURE_LEAVES).permitted());
        assert!(!boot_fat_write("/SYSTEM/TRUST/ROOTS.PEM", UNA, Row::None, &FIXTURE_LEAVES).permitted());
        assert!(!boot_fat_write("/X.BIN", UNA, Row::Refuses, &FIXTURE_LEAVES).permitted());
        assert!(!boot_fat_write("/X.BIN", UNA, Row::Unknown, &FIXTURE_LEAVES).permitted());
        assert!(!boot_fat_write("/USERS.DAT", UNA, Row::Admits, &FIXTURE_LEAVES).permitted(), "kernel-only beats a row");
        assert!(boot_fat_write("/HOME/UNA/NOTE.TXT", UNA, Row::None, &FIXTURE_LEAVES).permitted(), "own home by name");
        assert!(!boot_fat_write("/HOME/BOB/NOTE.TXT", UNA, Row::None, &FIXTURE_LEAVES).permitted());
        assert!(!boot_fat_write("/HOME/UNA/NOTE.TXT", "anon", Row::None, &FIXTURE_LEAVES).permitted());
        assert!(boot_fat_write("/scratch.bin", "anon", Row::None, &FIXTURE_LEAVES).permitted(), "the host-planted U9 scratch");
        assert!(!boot_fat_write("/HOME/UNA/../BOB/X", UNA, Row::None, &FIXTURE_LEAVES).permitted());
    }

    #[test]
    fn boot_fat_creates_only_in_the_home_or_a_fixture_name() {
        for p in ["/RECOVERY.BIN", "/DT-BLOB.BIN", "/VL805.BIN", "/AUTOBOOT.TXT", "/TRYBOOT.TXT", "/KERNEL8.IMG", "/KERNEL.NEW",
            "/X.DTB", "/APPS/X.ELF", "/SYSTEM/X", "/CONFIG.TXT", "/HCRON/X", "/HOME/BOB/X", "/OVERLAYS/X.DTBO", "/NOTES.TXT"] {
            assert!(!boot_fat_create(p, UNA, &FIXTURE_LEAVES).permitted(), "{p}");
        }
        assert!(boot_fat_create("/HOME/UNA/NOTES.TXT", UNA, &FIXTURE_LEAVES).permitted());
        assert!(boot_fat_create("/home/una/sub/x.txt", UNA, &FIXTURE_LEAVES).permitted());
        assert!(!boot_fat_create("/HOME/UNA", UNA, &FIXTURE_LEAVES).permitted(), "the home itself is the kernel's to make");
        assert!(boot_fat_create("/FRESH.BIN", "anon", &FIXTURE_LEAVES).permitted());
        assert!(boot_fat_create("/longnameviasysrename.txt", "anon", &FIXTURE_LEAVES).permitted());
        assert!(!boot_fat_create("/SUB/FRESH.BIN", "anon", &FIXTURE_LEAVES).permitted());
        // PATHAUTH3: a shipped image passes no fixture list — every fixture name is then an ordinary root name.
        assert!(!boot_fat_create("/FRESH.BIN", "anon", &[]).permitted(), "no fixture arm in a shipped image");
        assert!(!boot_fat_write("/scratch.bin", "anon", Row::None, &[]).permitted(), "no fixture arm in a shipped image");
    }

    /// Every EL0 fixture file name in the tree is classified (FIXTURE / READ_ONLY / KERNEL_SIDE). Sources: `.ascii`
    /// operands and `const <X>: &str = "<name.ext>"` in the aarch64 syscall layer (names holding a `/` are paths of
    /// kernel-side fixtures and are skipped), and quoted names in the user-blob and ABIPROBE sources.
    #[test]
    fn every_el0_fixture_name_is_classified() {
        let k = include_str!("../../../../crates/kernel/src/arch/aarch64/syscall.rs");
        let blob = [
            include_str!("../../../../crates/user-blob/src/midden.rs"),
            include_str!("../../../../crates/user-blob/src/owner.rs"),
            include_str!("../../../../crates/user-blob/src/imp.rs"),
            include_str!("../../../../crates/user-abiprobe/src/main.rs"),
        ];
        fn is_name(s: &str) -> bool {
            let Some((stem, ext)) = s.rsplit_once('.') else { return false };
            !stem.is_empty() && stem.len() <= 24 && (1..=3).contains(&ext.len())
                && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'~')
                && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        }
        fn quoted(line: &str) -> Vec<String> {
            line.split('"').skip(1).step_by(2).filter(|q| is_name(q)).map(String::from).collect()
        }
        let mut names: Vec<String> = Vec::new();
        for l in k.lines() {
            let t = l.trim_start();
            if t.starts_with(".ascii") || (t.starts_with("const ") && t.contains(": &str = \"")) {
                names.extend(quoted(t).into_iter().take(1));
            }
        }
        for src in blob {
            for l in src.lines() {
                if l.trim_start().starts_with("//") {
                    continue;
                }
                names.extend(quoted(l).into_iter().filter(|n| n.bytes().any(|b| b.is_ascii_uppercase())));
            }
        }
        assert!(names.iter().any(|n| n == "GRNT.BIN"), "control: the extractor must see the bus fixture's const");
        assert!(names.iter().any(|n| n == "SCRATCH.BIN"), "control: the extractor must see an .ascii operand");
        let known = |n: &str| {
            FIXTURE_LEAVES.iter().chain(READ_ONLY_LEAVES.iter()).chain(KERNEL_SIDE_LEAVES.iter()).any(|f| f.eq_ignore_ascii_case(n))
        };
        let bad: Vec<&String> = names.iter().filter(|n| !known(n)).collect();
        assert!(bad.is_empty(), "unclassified EL0 fixture names: {bad:?}");
    }

    #[test]
    fn the_panic_notice_acts_only_on_the_kernels_marker_and_log() {
        assert!(panic_log_path("/var/log/panic-12.txt"));
        for p in ["/system/USERS.DAT", "/var/log/panic-.txt", "/var/log/panic-1.txt/x", "/var/log/panic-1a.txt", "/var/log/../panic-1.txt", "/home/bob/x", "/var/log/7.txt"] {
            assert!(!panic_log_path(p), "{p}");
        }
        assert!(marker_verdict(Some("machine"), "/var/log/panic-3.txt").permitted());
        assert!(!marker_verdict(None, "/var/log/panic-3.txt").permitted(), "a row-less (planted) marker");
        assert!(!marker_verdict(Some("anon"), "/var/log/panic-3.txt").permitted());
        assert!(!marker_verdict(Some("machine"), "/system/USERS.DAT").permitted());
    }

    #[test]
    fn restore_goes_only_under_the_home() {
        assert!(under_home("/home/alice/a.txt", "/home/alice"));
        assert!(under_home("/HOME/ALICE/a", "/home/alice"));
        assert!(!under_home("/home/alicex/a", "/home/alice"), "whole components");
        assert!(!under_home("/home/alice", "/home/alice"), "strictly under");
        assert!(!under_home("/home/alice/../bob/x", "/home/alice"));
        assert!(!under_home("/home/alice//x", "/home/alice"));
        assert!(!under_home("/apps/X.ELF", "/home/alice"));
        assert!(!under_home("home/alice/x", "/home/alice"));
        assert!(origin_stamp_ok("/home/a/x.txt", "/home/a/x.txt"));
        assert!(!origin_stamp_ok("/home/a/x.txt", "/apps/X.ELF"));
        assert!(!origin_stamp_ok("/home/a/x.txt", ""));
    }

    #[test]
    fn registry_learns_only_from_system_trees_and_records_are_the_kernels() {
        assert!(system_image("/apps/AETHER.ELF"));
        assert!(system_image("/lib/rust/x"));
        assert!(!system_image("/home/una/X.ELF"));
        assert!(!system_image("/apps"));
        assert!(!system_image("/apps/../home/x"));
        assert!(kernel_record("/acl-1f-20"));
        assert!(kernel_record("/ACL-1F-20"));
        assert!(!kernel_record("/home/acl-1"));
        assert!(!kernel_record("/acl-"));
    }
}

#[cfg(test)]
mod tests_b2 {
    use super::*;

    #[test]
    fn b2_an_unverified_home_is_not_granted_by_name() {
        // Review B2. Go-red: let the gate pass `own-home` while unverified.
        let me = "user:ann#7";
        let r = boot_fat_read("/HOME/ANN/x.txt", false, me, Row::None);
        assert_eq!(r.reason(), "own-home");
        assert!(!home_unverified_gate(r, true).permitted());
        assert_eq!(home_unverified_gate(r, true).reason(), "home-unverified");
        assert!(home_unverified_gate(r, false).permitted());
        let w = boot_fat_write("/HOME/ANN/x.txt", me, Row::None, &[]);
        assert!(!home_unverified_gate(w, true).permitted());
        let c = boot_fat_create("/HOME/ANN/new.txt", me, &[]);
        assert!(!home_unverified_gate(c, true).permitted());
        // Other permits are untouched.
        let pubr = boot_fat_read("/system/fonts/a.ttf", false, me, Row::None);
        assert!(home_unverified_gate(pubr, true).permitted());
        let own_row = boot_fat_read("/HOME/ANN/x.txt", false, me, Row::Admits);
        assert!(home_unverified_gate(own_row, true).permitted());
    }
}

// QUARRYPRINCIPAL C10 (LEDGER SR10298) — what the person at the glass may change on a FAT volume.

/// A FAT volume as the desktop meets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FatDesk {
    /// The boot FAT, or the volume the accounts live on: only the person's own home.
    System,
    /// Another medium. `mine`: bound to THIS session. `fixed`: an internal disk (or one of unknown kind), which binds to
    /// whoever logs in and so says nothing about whose it is. `admin`: the session is an administrator's.
    Medium { mine: bool, fixed: bool, admin: bool },
}

/// May the person `principal` change (or make) `vol_path` through the desktop's own surfaces? A FAT keeps no owner rows and
/// its mount writes as the kernel only, so the desktop asks this first and then writes as the kernel. A program is asked
/// this for one volume only, the person's own removable disk (SR10502). `exists`: the name is there now.
pub fn desk_fat_write(vol: FatDesk, vol_path: &str, principal: &str, session: Option<&str>, row: Row, exists: bool) -> Verdict {
    if !session_only(principal, session) {
        return Verdict::Deny("not-the-session");
    }
    match vol {
        FatDesk::System if exists => boot_fat_write(vol_path, principal, row, &[]),
        FatDesk::System => boot_fat_create(vol_path, principal, &[]),
        FatDesk::Medium { mine: false, .. } => Verdict::Deny("card-not-mine"),
        // Review R2 (SR10298): another disk's /EFI, /KERNEL.ELF, /APPS and homes are an administrator's to change.
        FatDesk::Medium { fixed: true, admin: false, .. } => Verdict::Deny("fixed-disk"),
        FatDesk::Medium { fixed, admin, .. } => {
            if vol_path.split('/').any(|c| c == "." || c == "..") {
                return Verdict::Deny("doubt");
            }
            foreign_fat_read(vol_path, principal, session, fixed.then_some(admin)).unwrap_or(Verdict::Permit("card-own-session"))
        }
    }
}

#[cfg(test)]
mod tests_desk_fat {
    use super::*;

    /// FIXEDREADS. Go-red: drop the `disk_admin == Some(false)` arm.
    #[test]
    fn a_home_on_another_fixed_disk_is_an_administrators_to_read() {
        let me = "user:ann#7";
        let r = |p: &str, who: &str, d| foreign_fat_read(p, who, Some(me), d);
        for p in ["/HOME", "/home/bob/X.TXT", "/HOME/ann/X.TXT", "//Home/bob"] {
            assert!(!r(p, me, Some(false)).unwrap().permitted(), "standard: {p}");
            assert!(r(p, me, Some(true)).unwrap().permitted(), "administrator: {p}");
            assert!(!r(p, "user:bob#8", Some(true)).unwrap().permitted(), "not the session's: {p}");
            assert!(r(p, me, None).unwrap().permitted(), "their own medium: {p}");
        }
        for d in [None, Some(false), Some(true)] {
            assert!(!r("/USERS.DAT", me, d).unwrap().permitted(), "the kernel's, on any disk");
            assert!(r("/PHOTOS/A.JPG", me, d).is_none(), "the rest stays readable");
        }
    }

    /// Review R2. Go-red: drop the `fixed: true, admin: false` arm.
    #[test]
    fn a_fixed_disk_is_an_administrators() {
        let me = "user:ann#7";
        let w = |mine, fixed, admin, p: &str, e| desk_fat_write(FatDesk::Medium { mine, fixed, admin }, p, me, Some(me), Row::None, e).permitted();
        for e in [false, true] {
            for p in ["/EFI/BOOT/BOOTX64.EFI", "/KERNEL.ELF", "/APPS/VUG.ELF", "/HOME/bob/x", "/HOME/ann/x", "/DATA.TXT"] {
                assert!(!w(true, true, false, p, e), "standard, fixed: {p}");
                assert!(w(true, true, true, p, e), "administrator, fixed: {p}");
                assert!(w(true, false, false, p, e), "standard, removable: {p}");
                assert!(!w(false, true, true, p, e), "administrator, bound to no session of theirs: {p}");
            }
            assert!(!w(true, true, true, "/HCRON/USERS.DAT", e), "the accounts store is the kernel's on any disk");
        }
    }

    #[test]
    fn the_person_writes_their_card_and_their_home_only() {
        let (me, other) = ("user:ann#7", "user:bob#8");
        let w = |v, p: &str, who: &str, s: Option<&str>, e| desk_fat_write(v, p, who, s, Row::None, e).permitted();
        let mine = FatDesk::Medium { mine: true, fixed: false, admin: false };
        for e in [false, true] {
            assert!(w(mine, "/DCIM/A.JPG", me, Some(me), e));
            assert!(w(mine, "/HOME/bob/x", me, Some(me), e)); // another machine's name on a card: the session's, as reads are
            assert!(!w(FatDesk::Medium { mine: false, fixed: false, admin: true }, "/DCIM/A.JPG", me, Some(me), e));
            assert!(!w(mine, "/HCRON/USERS.DAT", me, Some(me), e));
            assert!(!w(mine, "/a/../HCRON/X", me, Some(me), e));
            for v in [mine, FatDesk::System] {
                assert!(!w(v, "/HOME/ann/x", me, None, e));
                assert!(!w(v, "/HOME/ann/x", me, Some(other), e));
                assert!(!w(v, "/HOME/ann/x", "anon", Some(me), e));
            }
            assert!(w(FatDesk::System, "/HOME/ANN/Desktop/x.png", me, Some(me), e));
            for p in ["/HOME/bob/x", "/HOME/ann", "/KERNEL.ELF", "/APPS/VUG.ELF", "/HCRON/USERS.DAT", "/NEW.TXT", "/"] {
                assert!(!w(FatDesk::System, p, me, Some(me), e), "{p}");
            }
        }
        assert!(!desk_fat_write(FatDesk::System, "/HOME/ann/x", me, Some(me), Row::Refuses, true).permitted());
        assert!(!desk_fat_write(FatDesk::System, "/HOME/ann/x", me, Some(me), Row::Unknown, true).permitted());
    }
}
