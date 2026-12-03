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

/// Is `leaf` one of [`KERNEL_LEAVES`]?
pub fn kernel_leaf(leaf: &str) -> bool {
    KERNEL_LEAVES.iter().any(|k| k.eq_ignore_ascii_case(leaf))
}

/// The principal-independent kernel-only set of a FAT path (volume-relative or EL0-named; see the module note).
pub fn kernel_only(path: &str) -> bool {
    let mut it = comps(path);
    let first = match it.next() {
        Some(f) => f,
        None => return false,
    };
    if first.eq_ignore_ascii_case(HCRON_DIR) {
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

#[cfg(test)]
mod tests {
    use super::*;

    const ANON: &str = "anon";
    const UNA: &str = "user:una#1001";

    fn r(p: &str, d: bool, who: &str, row: Row) -> bool {
        boot_fat_read(p, d, who, row).permitted()
    }

    #[test]
    fn kernel_only_set() {
        for p in ["/USERS.DAT", "/users.dat", "/HCRON/BTBOND.DAT", "/hcron", "//HCRON/X", "HCRON/BTBOND.DAT", "/system/USERS.NEW", "/UNAFS.ATR", "/HOME/UNA/USERS.DAT"] {
            assert!(kernel_only(p), "{p}");
        }
        for p in ["/", "/SYSTEM/fonts/x.ttf", "/USERS.TXT", "/HCRONX/A", "/apps/HCRON.ELF"] {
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
