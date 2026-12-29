//! CHARTER: Kernel — fs-core
//!
//! ATTRSURF (B299) — the ONE fulfiller of the typed-attribute surface above the VFS.
//!
//! Every consumer reaches attributes through here or through `MountTable` directly: the shell verbs
//! (`setfattr`, `getfattr`, `query`, `stat`), `SYS_ATTR_SET/GET/LIST`, `SYS_QUERY`, `SYS_STAT` on both
//! arches, and the bus verbs `BUS_VERB_ATTR_*` on both arches. The syscall arm and the bus arm of a
//! verb call the SAME function here with the SAME bytes (una-abi's ATTRSURF block: the syscall input
//! is the bus request body, the syscall output is the bus reply body), so the two cannot drift, and
//! the errno a program gets is the errno the shell verb prints ([`errno_of`] / [`errno_name`]).
//!
//! Design and wire: `docs/dev/evidence/rmbp-1001/ATTRSURF.md`.
use alloc::string::String;
use alloc::vec::Vec;

use crate::fs::vfs::{AttrValue, VfsError};

/// The errno a VFS refusal becomes on the wire. `Backend` spellings the attribute surface owns are
/// mapped by name; every other backend string is `-EIO`.
pub fn errno_of(e: &VfsError) -> i64 {
    match e {
        VfsError::NoSuchVolume => una_abi::ENODEV,
        VfsError::NoSuchPath => una_abi::ENOENT,
        VfsError::NotADirectory => una_abi::ENOTDIR,
        VfsError::IsADirectory => una_abi::EISDIR,
        VfsError::Denied => una_abi::EACCES,
        VfsError::Unsupported => una_abi::ENOTSUP,
        VfsError::Backend("no-attr") => una_abi::ENODATA,
        VfsError::Backend("nomem") => una_abi::ENOMEM, // MEMROOM: a refused `try_reserve` of a result set
        VfsError::Backend("bad-query") | VfsError::Backend("bad-key") | VfsError::Backend("attr-too-big") => una_abi::EINVAL,
        VfsError::Backend("busy") => una_abi::EAGAIN, // BLKBUSY (SR10274): the device or the volume stayed busy past the wait; nothing was written, retry (`fat_err` names FatError::Busy "busy")
        VfsError::Backend("nospace") => una_abi::ENOSPC, // DISKFULL (B699): a full volume (`fs::unafs::diskfull::NOSPACE`) — the one VFS -> errno point every path syscall reads
        VfsError::Backend(crate::fs::vfs::BUSY) => una_abi::EAGAIN, // MASKEDBIND (SR10299): nothing changed, ask again
        VfsError::Backend(crate::fs::vfs::IN_USE) => una_abi::EBUSY, // SR10299: a program has the file open
        VfsError::Backend(_) => una_abi::EIO,
    }
}

/// The errno's name as the verbs print it (`-ENOTSUP`, ...).
pub fn errno_name(e: i64) -> &'static str {
    match e {
        una_abi::ENODEV => "-ENODEV",
        una_abi::ENOENT => "-ENOENT",
        una_abi::ENOTDIR => "-ENOTDIR",
        una_abi::EISDIR => "-EISDIR",
        una_abi::EACCES => "-EACCES",
        una_abi::ENOTSUP => "-ENOTSUP",
        una_abi::ENODATA => "-ENODATA",
        una_abi::EINVAL => "-EINVAL",
        una_abi::ERANGE => "-ERANGE",
        una_abi::EFAULT => "-EFAULT",
        una_abi::ENOSPC => "-ENOSPC",
        una_abi::EAGAIN => "-EAGAIN", // BLKBUSY (SR10274)
        una_abi::EBUSY => "-EBUSY",
        _ => "-EIO",
    }
}

/// One operator line for a refusal: `<reason> (<errno>)`.
pub fn refusal(e: &VfsError) -> String {
    let n = errno_of(e);
    let why = match n {
        una_abi::ENODEV => "no such volume",
        una_abi::ENOENT => "no such file or directory",
        una_abi::ENOTDIR => "not a directory",
        una_abi::EISDIR => "is a directory",
        una_abi::EACCES => "permission denied",
        una_abi::ENOTSUP => "this volume carries no typed attributes",
        una_abi::ENODATA => "no such attribute",
        una_abi::ENOSPC => "the volume is full",
        una_abi::EAGAIN => crate::fs::vfs::BUSY_WORDS,
        una_abi::EINVAL => match e { VfsError::Backend(s) => s, _ => "invalid argument" },
        _ => match e { VfsError::Backend(s) => s, _ => "i/o error" },
    };
    alloc::format!("{} ({})", why, errno_name(n))
}

// --- the wire: AttrValue <-> una-abi value wire ---------------------------------------------------

/// Append `v`'s value wire (header + payload) to `out`.
pub fn value_to_wire(v: &AttrValue, out: &mut Vec<u8>) {
    let (tag, len) = match v {
        AttrValue::Int(_) => (una_abi::ATTR_TAG_INT, 8),
        AttrValue::Float(_) => (una_abi::ATTR_TAG_FLOAT, 8),
        AttrValue::Str(s) => (una_abi::ATTR_TAG_STR, s.len()),
        AttrValue::Blob(b) => (una_abi::ATTR_TAG_BLOB, b.len()),
        AttrValue::Vector(x) => (una_abi::ATTR_TAG_VECTOR, x.len() * 4),
    };
    out.extend_from_slice(&una_abi::AttrWireHdr { tag, _rsv: [0; 3], len: len as u32 }.to_bytes());
    match v {
        AttrValue::Int(i) => out.extend_from_slice(&i.to_le_bytes()),
        AttrValue::Float(f) => out.extend_from_slice(&f.to_le_bytes()),
        AttrValue::Str(s) => out.extend_from_slice(s.as_bytes()),
        AttrValue::Blob(b) => out.extend_from_slice(b),
        AttrValue::Vector(x) => {
            for f in x {
                out.extend_from_slice(&f.to_le_bytes());
            }
        }
    }
}

/// The bytes [`value_to_wire`] writes for `v` (header + payload), without writing them.
pub fn value_wire_len(v: &AttrValue) -> usize {
    una_abi::AttrWireHdr { tag: 0, _rsv: [0; 3], len: 0 }.to_bytes().len()
        + match v {
            AttrValue::Int(_) | AttrValue::Float(_) => 8,
            AttrValue::Str(s) => s.len(),
            AttrValue::Blob(b) => b.len(),
            AttrValue::Vector(x) => x.len() * 4,
        }
}

/// Decode a validated `(tag, payload)` (from `una_abi::attr_wire_parse`) into a value.
pub fn value_from_wire(tag: u8, p: &[u8]) -> Result<AttrValue, i64> {
    let w8 = |p: &[u8]| { let mut a = [0u8; 8]; a.copy_from_slice(&p[..8]); a };
    Ok(match tag {
        una_abi::ATTR_TAG_INT => AttrValue::Int(i64::from_le_bytes(w8(p))),
        una_abi::ATTR_TAG_FLOAT => AttrValue::Float(f64::from_le_bytes(w8(p))),
        una_abi::ATTR_TAG_STR => AttrValue::Str(String::from(core::str::from_utf8(p).map_err(|_| una_abi::EINVAL)?)),
        una_abi::ATTR_TAG_BLOB => AttrValue::Blob(p.to_vec()),
        una_abi::ATTR_TAG_VECTOR => AttrValue::Vector(p.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()),
        _ => return Err(una_abi::EINVAL),
    })
}

/// A caller-supplied namespace path: UTF-8, absolute, no `.`/`..` component, no NUL. Anything else is
/// `-EINVAL` before the mount table is consulted (the resolver is lexical; ring 3 does not get to
/// lean on it).
fn user_path(b: &[u8]) -> Result<&str, i64> {
    let s = core::str::from_utf8(b).map_err(|_| una_abi::EINVAL)?;
    if s.is_empty() || s.len() > una_abi::ATTR_PATH_MAX || !s.starts_with('/') || s.contains('\0')
        || s.split('/').any(|c| c == "." || c == "..")
    {
        return Err(una_abi::EINVAL);
    }
    Ok(s)
}

fn user_key(b: &[u8]) -> Result<&str, i64> {
    let k = core::str::from_utf8(b).map_err(|_| una_abi::EINVAL)?;
    if k.is_empty() || k.contains('\0') {
        return Err(una_abi::EINVAL);
    }
    Ok(k)
}

macro_rules! tryi {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(n) => return n,
        }
    };
}

/// The namespace every consumer resolves through — the shell's table, so a program and the shell
/// see the same mounts.
fn table() -> crate::fs::vfs::MountTable {
    crate::shell::vfs_mount_table()
}

/// `SYS_ATTR_SET` / `BUS_VERB_ATTR_SET`: `req` is a request whose remainder is one value wire.
pub fn do_set(req: &[u8], principal: &str) -> i64 {
    let (p, k, rest) = tryi!(una_abi::attr_req_parse(req));
    let (tag, payload, used) = tryi!(una_abi::attr_wire_parse(rest));
    if used != rest.len() {
        return una_abi::EINVAL;
    }
    let (path, key) = (tryi!(user_path(p)), tryi!(user_key(k)));
    let v = tryi!(value_from_wire(tag, payload));
    // PATHAUTH2 (SR10257): `una:trash-origin` is where the kernel's restore puts an item back; a program may stamp it on
    // an object only as that object's own current path (what `trash_core::trash` writes just before its rename).
    if key == una_abi::ATTR_KEY_TRASH_ORIGIN && principal != crate::fs::vfs::KERNEL_PRINCIPAL && !matches!(&v, AttrValue::Str(o) if pathauth_core::origin_stamp_ok(path, o)) {
        return una_abi::EACCES;
    }
    // SMALLFIX4 item 12: SECREVIEW F2's path check is gone — ROOTACL (B456) stamps the system trees `system`-owned and
    // `vfs::native_write_authz` -> `rootacl::write_verdict` refuses the set below (EACCES) for all but kernel + administrator.
    let mt = table();
    match mt.set_attr(path, key, v, principal) {
        Ok(()) => 0,
        Err(e) => crate::fs::pathauth::hide_absent(&mt, path, principal, errno_of(&e)), // PATHAUTH2 (SR10257): no existence oracle
    }
}

/// `SYS_ATTR_GET` / `BUS_VERB_ATTR_GET`: `out` receives one value wire.
pub fn do_get(req: &[u8], principal: &str, out: &mut Vec<u8>) -> i64 {
    do_get_cap(req, principal, out, una_abi::ATTR_OUT_MAX)
}

/// MEMROOM (SBRKCEIL D4): `do_get` for a caller buffer of `cap` bytes — a value whose wire is over
/// `min(cap, ATTR_OUT_MAX)` is `-ERANGE` before a byte of it is copied to `out`; `out` is reserved once, fallibly.
pub fn do_get_cap(req: &[u8], principal: &str, out: &mut Vec<u8>, cap: usize) -> i64 {
    let (p, k, rest) = tryi!(una_abi::attr_req_parse(req));
    if !rest.is_empty() {
        return una_abi::EINVAL;
    }
    let (path, key) = (tryi!(user_path(p)), tryi!(user_key(k)));
    let mt = table();
    match mt.get_attr(path, key, principal) {
        Ok(v) => {
            let n = value_wire_len(&v);
            if n > cap.min(una_abi::ATTR_OUT_MAX) {
                return una_abi::ERANGE;
            }
            if out.try_reserve_exact(n).is_err() {
                return una_abi::ENOMEM;
            }
            value_to_wire(&v, out);
            0
        }
        Err(e) => crate::fs::pathauth::hide_absent(&mt, path, principal, errno_of(&e)), // PATHAUTH2 (SR10257)
    }
}

/// `SYS_ATTR_LIST` / `BUS_VERB_ATTR_LIST`: `out` receives `[key_len u16][key][value wire]` rows.
pub fn do_list(path: &[u8], principal: &str, out: &mut Vec<u8>) -> i64 {
    do_list_cap(path, principal, out, una_abi::ATTR_OUT_MAX)
}

/// MEMROOM (SBRKCEIL D2): `do_list` for a caller buffer of `cap` bytes — `out` is reserved ONCE
/// (`min(cap, ATTR_OUT_MAX)`, fallibly) and the list stops with `-ERANGE` the moment the next row would pass it.
pub fn do_list_cap(path: &[u8], principal: &str, out: &mut Vec<u8>, cap: usize) -> i64 {
    let path = tryi!(user_path(path));
    let bound = cap.min(una_abi::ATTR_OUT_MAX);
    let mt = table();
    match mt.list_attrs(path, principal) {
        Ok(rows) => {
            if out.try_reserve_exact(bound).is_err() {
                return una_abi::ENOMEM;
            }
            for (k, v) in rows {
                if out.len() + 2 + k.len() + value_wire_len(&v) > bound {
                    return una_abi::ERANGE;
                }
                out.extend_from_slice(&(k.len() as u16).to_le_bytes());
                out.extend_from_slice(k.as_bytes());
                value_to_wire(&v, out);
            }
            0
        }
        Err(e) => crate::fs::pathauth::hide_absent(&mt, path, principal, errno_of(&e)), // PATHAUTH2 (SR10257)
    }
}

/// `SYS_QUERY` / `BUS_VERB_ATTR_QUERY`: `out` receives `[id u64][path_len u16][path]` rows.
pub fn do_query(expr: &[u8], principal: &str, out: &mut Vec<u8>) -> i64 {
    do_query_cap(expr, principal, out, una_abi::ATTR_OUT_MAX)
}

/// The shortest hit line on the wire: 8-byte id + 2-byte length + a 1-byte path.
pub const QUERY_HIT_MIN: usize = 8 + 2 + 1;

/// MEMROOM (SBRKCEIL D3, CONDITIONS-R3 1): `do_query` for a caller buffer of `cap` bytes. At most
/// `min(cap, ATTR_OUT_MAX) / QUERY_HIT_MIN` hits are collected (never a set sized by stored data); a further hit, or
/// an answer past the bound, is `-ERANGE` the moment it is known, with one `[mem] REFUSED what=query` line. `out` is
/// reserved once, fallibly.
pub fn do_query_cap(expr: &[u8], principal: &str, out: &mut Vec<u8>, cap: usize) -> i64 {
    let Ok(expr) = core::str::from_utf8(expr) else { return una_abi::EINVAL };
    if expr.trim().is_empty() || expr.len() > una_abi::ATTR_VALUE_MAX {
        return una_abi::EINVAL;
    }
    let bound = cap.min(una_abi::ATTR_OUT_MAX);
    let limit = bound / QUERY_HIT_MIN;
    let refuse = |bytes: usize| crate::usermem::refused(crate::usermem::caller_slot(), crate::usermem::Pool::Heap, bytes as u64, crate::usermem::Why::Cap, crate::usermem::What::Query);
    match table().query_limited(expr, principal, limit) {
        Ok((hits, more)) => {
            if more {
                let _ = refuse(bound + 1);
                return una_abi::ERANGE;
            }
            if out.try_reserve_exact(bound).is_err() {
                return refuse(bound);
            }
            for (id, p) in hits {
                if out.len() + 10 + p.len() > bound {
                    let _ = refuse(bound + 1);
                    return una_abi::ERANGE;
                }
                out.extend_from_slice(&id.to_le_bytes());
                out.extend_from_slice(&(p.len() as u16).to_le_bytes());
                out.extend_from_slice(p.as_bytes());
            }
            0
        }
        Err(e) => errno_of(&e),
    }
}

/// `SYS_STAT` / `BUS_VERB_ATTR_STAT`: the VFS OPEN contract (authorize first, then stat — a denied
/// principal never learns size or kind), answered as one `UserStat`.
pub fn do_stat(path: &[u8], principal: &str, out: &mut Vec<u8>) -> i64 {
    let path = tryi!(user_path(path));
    let mt = table();
    match mt.open_read(path, principal) {
        Ok(st) => {
            let mut flags = 0;
            if st.id.is_some() { flags |= una_abi::STAT_HAS_ID; }
            if st.mtime.is_some() { flags |= una_abi::STAT_HAS_MTIME; }
            let u = una_abi::UserStat {
                kind: if matches!(st.kind, crate::fs::vfs::NodeKind::Dir) { 1 } else { 0 },
                flags,
                size: st.size,
                id: st.id.unwrap_or(0),
                mtime: st.mtime.unwrap_or(0),
            };
            out.extend_from_slice(&u.to_bytes());
            0
        }
        Err(e) => crate::fs::pathauth::hide_absent(&mt, path, principal, errno_of(&e)), // PATHAUTH2 (SR10257)
    }
}

/// The syscall body, arch-neutral: `inb` is the already-copied-in first buffer (request / path /
/// expression). Returns `Ok(out)` for the arch arm to copy out, or the errno. The out ceiling is
/// `ATTR_OUT_MAX`; `cap` (the caller's buffer) smaller than the answer is `-ERANGE`, checked here
/// so both arches refuse identically.
pub fn syscall_fulfil(nr: u64, inb: &[u8], principal: &str, cap: usize) -> Result<Vec<u8>, i64> {
    let mut out = Vec::new();
    let r = match nr {
        una_abi::SYS_ATTR_SET => do_set(inb, principal),
        una_abi::SYS_ATTR_GET => do_get_cap(inb, principal, &mut out, cap), // MEMROOM (D4): checked before the copy
        una_abi::SYS_ATTR_LIST => do_list_cap(inb, principal, &mut out, cap), // MEMROOM (D2): stops at the caller's buffer
        una_abi::SYS_QUERY => do_query_cap(inb, principal, &mut out, cap), // MEMROOM (D3): bounded by the caller's buffer
        una_abi::SYS_STAT => do_stat(inb, principal, &mut out),
        _ => una_abi::ENOSYS,
    };
    if r < 0 {
        return Err(r);
    }
    if out.len() > una_abi::ATTR_OUT_MAX || out.len() > cap {
        return Err(una_abi::ERANGE);
    }
    Ok(out)
}

/// Upper bound on the first (input) buffer of any attribute syscall — one bus body.
pub const IN_MAX: usize = una_abi::BUS_BODY_MAX;

/// The bus arm, both arches: validate the typed body (fail-closed `-EINVAL`, the frame rule), then
/// the SAME function the syscall calls. The reply body is the syscall's output bytes.
#[cfg(any(feature = "aarch64_el0", target_arch = "x86_64"))]
pub fn bus_fulfil(verb: u8, body: &[u8], principal: &str, text: &mut Vec<u8>) -> i64 {
    if crate::bus::attr::attr_body_parse(verb, body).is_err() {
        return una_abi::EINVAL;
    }
    let nr = match verb {
        una_abi::BUS_VERB_ATTR_SET => una_abi::SYS_ATTR_SET,
        una_abi::BUS_VERB_ATTR_GET => una_abi::SYS_ATTR_GET,
        una_abi::BUS_VERB_ATTR_LIST => una_abi::SYS_ATTR_LIST,
        una_abi::BUS_VERB_ATTR_QUERY => una_abi::SYS_QUERY,
        _ => una_abi::SYS_STAT,
    };
    match syscall_fulfil(nr, body, principal, una_abi::ATTR_OUT_MAX) {
        Ok(out) => { *text = out; 0 }
        Err(e) => e,
    }
}

// --- M4: `tests attr` -----------------------------------------------------------------------------

/// `tests attr` — the surface end to end on a real volume, through the mount table (the path every
/// consumer takes): create a file, set int/string/vector attributes as its owner, get each back
/// typed, list, query by equality and by vector similarity, deny a foreign principal (get, set, and
/// the query hit is dropped), remove one and confirm the query no longer finds it, clean up.
///
/// The target directory is the first of `/home`, `/` whose volume carries typed attributes. A tree
/// with none (FAT only — today's rMBP until UNAFSX86) prints SKIP with `reason=no-unafs-volume`,
/// never FAIL.
///
/// Witness: `:: ATTRSURF: set=<n> get=<n> list=<n> query=<n> denied=<n> dir=<d> -> PASS|FAIL ::`.
pub fn selftest() {
    use crate::fs::vfs::KERNEL_PRINCIPAL as K;
    const A: &str = "user:attra#9001";
    const B: &str = "user:attrb#9002";
    let mt = table();
    let dir = ["/home", "/"].iter().copied().find(|d| {
        !matches!(mt.list_attrs(d, K), Err(VfsError::Unsupported) | Err(VfsError::NoSuchVolume) | Err(VfsError::NoSuchPath))
    });
    let Some(dir) = dir else {
        serial_println!(":: ATTRSURF: set=0 get=0 list=0 query=0 denied=0 reason=no-unafs-volume -> SKIP ::");
        return;
    };
    // FIXTURESAFE (SR10275): the file is an exclusive create in the fixture's own fresh folder `<dir>/ATTRFX`; a taken
    // name SKIPs and nothing is touched (before, `<dir>/ATTRSURF.T` was unlinked first).
    let mut fx = match crate::fs::fixture::Fx::open(&mt, dir, "ATTRFX") {
        Ok(f) => f,
        Err(why) => {
            serial_println!(":: ATTRSURF: set=0 get=0 list=0 query=0 denied=0 dir={} -> SKIP reason={} ::", dir, why);
            return;
        }
    };
    let path = fx.at("ATTRSURF.T");
    // Created by the kernel, then GIVEN an owner — the one place a reserved key is set, and only the
    // kernel may (a non-kernel `owner` write is refused by the adapter).
    if !fx.file_at(&mt, &path, b"") || mt.set_attr(&path, "owner", AttrValue::Str(String::from(A)), K).is_err() {
        let _ = fx.close(&mt);
        serial_println!(":: ATTRSURF: set=0 get=0 list=0 query=0 denied=0 dir={} reason=create -> FAIL ::", dir);
        return;
    }
    let vals = [
        ("attrsurf.n", AttrValue::Int(42)),
        ("attrsurf.s", AttrValue::Str(String::from("hello"))),
        ("attrsurf.v", AttrValue::Vector(alloc::vec![1.0, 0.0, 0.0])),
    ];
    let mut set = 0u32;
    let mut get = 0u32;
    for (k, v) in vals.iter() {
        if mt.set_attr(&path, k, v.clone(), A).is_ok() {
            set += 1;
        }
    }
    for (k, v) in vals.iter() {
        if mt.get_attr(&path, k, A).as_ref() == Ok(v) {
            get += 1;
        }
    }
    let list = match mt.list_attrs(&path, A) {
        Ok(rows) => rows.iter().filter(|(k, v)| vals.iter().any(|(vk, vv)| vk == k && vv == v)).count() as u32,
        Err(_) => 0,
    };
    let hits = |expr: &str, who: &str| mt.query(expr, who).map(|h| h.iter().any(|(_, p)| *p == path)).unwrap_or(false);
    let eq = "attrsurf.s == \"hello\"";
    let sim = "similarity(attrsurf.v, [1.0, 0.0, 0.0]) > 0.9";
    let query = hits(eq, A) as u32 + hits(sim, A) as u32;
    let denied = matches!(mt.get_attr(&path, "attrsurf.n", B), Err(VfsError::Denied)) as u32
        + matches!(mt.set_attr(&path, "attrsurf.n", AttrValue::Int(7), B), Err(VfsError::Denied)) as u32
        + (!hits(eq, B)) as u32;
    let removed = mt.remove_attr(&path, "attrsurf.s", A).is_ok() && !hits(eq, A);
    let _ = fx.close(&mt);
    let pass = set == 3 && get == 3 && list == 3 && query == 2 && denied == 3 && removed;
    serial_println!(
        ":: ATTRSURF: set={} get={} list={} query={} denied={} removed={} dir={} -> {} ::",
        set, get, list, query, denied, removed as u8, dir, if pass { "PASS" } else { "FAIL" }
    );
}
