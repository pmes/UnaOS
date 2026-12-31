// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The answers. Each is the layer's own, from the function its table line cites; each difference from Linux has a name that
//! can be waived.

use crate::names;
use crate::read::{Entry, Kind};
use crate::sup::{Call, Live, Reply, Sup};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};

const EPERM: i64 = 1;
const ENOENT: i64 = 2;
const E2BIG: i64 = 7;
const ENOEXEC: i64 = 8;
const EBADF: i64 = 9;
const EAGAIN: i64 = 11;
const EACCES: i64 = 13;
const EFAULT: i64 = 14;
const EBUSY: i64 = 16;
const EEXIST: i64 = 17;
const ENOTDIR: i64 = 20;
const EISDIR: i64 = 21;
const EINVAL: i64 = 22;
const ENOTTY: i64 = 25;
const EFBIG: i64 = 27;
const ENOSYS: i64 = 38;
const ENOTSOCK: i64 = 88;
const EOPNOTSUPP: i64 = 95;
const EAFNOSUPPORT: i64 = 97;
const AT_FDCWD: i64 = -100;

/// `ino_of` (sys.rs): an inode number is a hash of the path.
pub fn ino_of(path: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in path.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    (h >> 1) | 1
}

/// `normalize_path` (shell.rs): by the letters alone.
pub fn normalize(base: &str, path: &str) -> String {
    let mut v: Vec<&str> = Vec::new();
    for p in (if path.starts_with('/') { "" } else { base }).split('/').chain(path.split('/')) {
        match p {
            "" | "." => {}
            ".." => {
                v.pop();
            }
            p => v.push(p),
        }
    }
    if v.is_empty() { "/".into() } else { v.iter().map(|p| format!("/{p}")).collect() }
}

/// The three trees no mount of UnaOS serves.
fn hidden(path: &str) -> bool {
    ["/dev", "/proc", "/sys"].iter().any(|p| path == *p || path.strip_prefix(p).is_some_and(|r| r.starts_with('/')))
}

/// `/proc/123/fd/7` -> `/proc/N/fd/N`: the name a path is counted under.
fn plain(path: &str) -> String {
    path.split('/').map(|p| if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) { "N" } else { p }).collect::<Vec<_>>().join("/")
}

/// Seconds and nanoseconds of a file's access, contents and record.
type Times = [(u64, u32); 3];

struct Meta {
    mode: u32,
    size: u64,
    ino: u64,
    times: Times,
    real_mode: u32,
    file: bool,
}

/// `struct stat` as `put_stat` (sys.rs) writes it.
fn stat_bytes(m: &Meta, mode: u32, times: Times) -> Vec<u8> {
    let mut s = vec![0u8; 144];
    s[8..16].copy_from_slice(&m.ino.to_le_bytes());
    s[16..24].copy_from_slice(&1u64.to_le_bytes());
    s[24..28].copy_from_slice(&mode.to_le_bytes());
    s[48..56].copy_from_slice(&m.size.to_le_bytes());
    s[56..64].copy_from_slice(&4096u64.to_le_bytes());
    s[64..72].copy_from_slice(&m.size.div_ceil(512).to_le_bytes());
    for (o, t) in [72, 88, 104].into_iter().zip(times) {
        s[o..o + 8].copy_from_slice(&t.0.to_le_bytes());
        s[o + 8..o + 16].copy_from_slice(&(t.1 as u64).to_le_bytes());
    }
    s
}

/// `struct statx` as `statx` (sys3.rs) writes it.
fn statx_bytes(m: &Meta, mode: u32, times: Times) -> Vec<u8> {
    let mut s = vec![0u8; 256];
    s[0..4].copy_from_slice(&0x7ffu32.to_le_bytes());
    s[4..8].copy_from_slice(&4096u32.to_le_bytes());
    s[16..20].copy_from_slice(&1u32.to_le_bytes());
    s[28..30].copy_from_slice(&(mode as u16).to_le_bytes());
    s[32..40].copy_from_slice(&m.ino.to_le_bytes());
    s[40..48].copy_from_slice(&m.size.to_le_bytes());
    s[48..56].copy_from_slice(&m.size.div_ceil(512).to_le_bytes());
    for (o, t) in [64, 112, 96].into_iter().zip(times) {
        s[o..o + 8].copy_from_slice(&t.0.to_le_bytes());
        s[o + 8..o + 12].copy_from_slice(&t.1.to_le_bytes());
    }
    s
}

fn quoted(b: &[u8]) -> String {
    format!("\"{}\"", String::from_utf8_lossy(b))
}

fn request_name(nr: u32, r: u64) -> String {
    match (nr, r) {
        (16, 0x5421) => "FIONBIO".into(),
        (16, 0x541b) => "FIONREAD".into(),
        (16, 0x5451) => "FIOCLEX".into(),
        (16, 0x5401) => "TCGETS".into(),
        (16, 0x5413) => "TIOCGWINSZ".into(),
        (72, 5) => "F_GETLK".into(),
        (72, 6) => "F_SETLK".into(),
        (72, 7) => "F_SETLKW".into(),
        (72, 1032) => "F_GETPIPE_SZ".into(),
        (72, 1031) => "F_SETPIPE_SZ".into(),
        _ => format!("{r:#x}"),
    }
}

fn times_of(m: &std::fs::Metadata) -> Times {
    [(m.atime() as u64, m.atime_nsec() as u32), (m.mtime() as u64, m.mtime_nsec() as u32), (m.ctime() as u64, m.ctime_nsec() as u32)]
}

/// `runs` (dev.rs at e565e58a3): would `execve` there run the file? By its name, then its first bytes.
fn runs(path: &str) -> bool {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let named = match path.rsplit('/').next().unwrap_or("").rsplit_once('.') {
        None => true,
        Some((stem, ext)) => !stem.is_empty() && !["rs", "rlib", "rmeta", "o", "a", "d", "h", "c", "toml", "lock", "json", "txt", "md"].iter().any(|e| ext.eq_ignore_ascii_case(e)),
    };
    let mut b = Vec::new();
    // the lane's own look must not move the access time the program is told
    let f = || std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOATIME).open(path);
    named && f().is_ok_and(|f| f.take(4).read_to_end(&mut b).is_ok()) && (b.starts_with(b"\x7fELF") || b.starts_with(b"#!"))
}

fn uptime() -> (u64, u64) {
    clock_ms(libc::CLOCK_MONOTONIC)
}

fn clock_ms(id: libc::clockid_t) -> (u64, u64) {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(id, &mut t) };
    (t.tv_sec as u64, t.tv_nsec as u64 / 1_000_000)
}

impl Sup<'_> {
    pub fn answer(&mut self, c: &Call) -> Reply {
        let t = self.t;
        let Some(e) = t.acts.get(&c.nr) else {
            if let (crate::stamps::UTIMENSAT, Some(set), false) = (c.nr, self.cfg.stamps, self.cfg.off) {
                return self.utimensat(set, c);
            }
            let n = names::name(c.nr);
            let id = if n == "?" { format!("nr{}", c.nr) } else { n.to_string() };
            return self.differs(&id, c, format!("{n}({:#x}, {:#x}, {:#x})", c.a[0], c.a[1], c.a[2]), -ENOSYS, "sys.rs: no arm");
        };
        match &e.kind {
            Kind::Linux => {
                if c.nr == 231 {
                    let p = self.tgid(c.tid);
                    self.peak(p, Some(c.a[0] & 0xff));
                    self.note(c.tid, &format!("exit {}", c.a[0] & 0xff));
                }
                Reply::Linux
            }
            // the session is root's on both sides
            Kind::Const(0) if matches!(c.nr, 102 | 104 | 107 | 108) => Reply::Linux,
            // the constant, where Linux would do more
            Kind::Const(v) => {
                let n = names::name(c.nr).to_string();
                self.differs(&n, c, format!("{n}({:#x}, {:#x})", c.a[0], c.a[1]), *v, &e.cite)
            }
            Kind::Shape(s) => self.shape(s, c, e),
        }
    }

    fn differs(&mut self, id: &str, c: &Call, call: String, v: i64, cite: &str) -> Reply {
        if self.rule(id, c, call, v, cite) { Reply::Value(v) } else { Reply::Linux }
    }

    /// Write an answer's bytes; `-EFAULT` if the pointer is bad.
    fn give(&self, c: &Call, va: u64, b: &[u8], ok: i64) -> Reply {
        Reply::Value(if self.poke(c, va, b) { ok } else { -EFAULT })
    }

    fn fd_path(&mut self, c: &Call, fd: u64) -> Option<String> {
        let p = self.tgid(c.tid);
        std::fs::read_link(format!("/proc/{p}/fd/{}", fd as i32)).ok().map(|p| p.to_string_lossy().into_owned())
    }

    fn fd_meta(&mut self, c: &Call, fd: u64) -> Option<std::fs::Metadata> {
        let p = self.tgid(c.tid);
        std::fs::metadata(format!("/proc/{p}/fd/{}", fd as i32)).ok()
    }

    /// `resolve` (sys.rs): the full path a string names.
    fn resolve(&mut self, c: &Call, dirfd: i64, va: u64) -> Result<String, i64> {
        let raw = self.cstr(c, va, 4096).ok_or(-EFAULT)?;
        let path = String::from_utf8(raw).map_err(|_| -EINVAL)?;
        if path.is_empty() {
            return Err(-ENOENT);
        }
        let base = if path.starts_with('/') {
            String::new()
        } else if dirfd as i32 as i64 == AT_FDCWD {
            std::fs::read_link(format!("/proc/{}/cwd", c.tid)).map(|p| p.to_string_lossy().into_owned()).unwrap_or("/".into())
        } else {
            match self.fd_meta(c, dirfd as u64) {
                Some(m) if m.is_dir() => self.fd_path(c, dirfd as u64).unwrap_or("/".into()),
                Some(_) => return Err(-ENOTDIR),
                None => return Err(-EBADF),
            }
        };
        Ok(normalize(&base, &path))
    }

    /// `may_write` (sys.rs): under the session user's home, and nowhere else.
    fn may_write(&self, path: &str) -> bool {
        let h = &self.cfg.home;
        path.len() > h.len() && path.is_char_boundary(h.len()) && path[..h.len()].eq_ignore_ascii_case(h)
    }

    /// Is the path in a tree this copy of the layer does not have?
    fn hidden(&self, path: &str) -> bool {
        hidden(path) && !self.device(path)
    }

    /// A name under /dev that this copy serves.
    fn device(&self, path: &str) -> bool {
        path.starts_with("/dev/") && self.t.special.iter().any(|s| s == path)
    }

    /// Do this copy's wall clocks tell the date?
    fn wall(&self) -> bool {
        self.t.acts.get(&228).is_some_and(|e| e.kind == Kind::Shape("clock+wall".into()))
    }

    /// `Some` = the path is in a tree UnaOS does not have, and the answer is ENOENT.
    fn absent(&mut self, c: &Call, path: &str) -> Option<Reply> {
        if !self.hidden(path) {
            return None;
        }
        let cite = self.t.extra.get("mounts").map_or("-".into(), |e| e.cite.clone());
        Some(self.differs(&format!("path.{}", plain(path)), c, format!("{} \"{path}\"", names::name(c.nr)), -ENOENT, &cite))
    }

    /// Who in the session holds `path` open or mapped.
    fn holder(&self, path: &str) -> Option<String> {
        for Live { pid, .. } in self.session() {
            let open = std::fs::read_dir(format!("/proc/{pid}/fd")).is_ok_and(|d| d.flatten().any(|e| std::fs::read_link(e.path()).is_ok_and(|p| p.as_os_str() == path)));
            let mapped = std::fs::read_to_string(format!("/proc/{pid}/maps")).is_ok_and(|m| m.lines().any(|l| l.ends_with(path)));
            if open || mapped {
                return Some(format!("{} in {pid}", if mapped { "mapped" } else { "open" }));
            }
        }
        None
    }

    /// A layer that finds an open file by its path loses one that is held (`unlinked-open`, `renamed-open`).
    fn held(&mut self, kind: &str, c: &Call, path: &str) {
        if let Some(how) = self.holder(path) {
            self.unshaped(kind, c, format!("{} \"{path}\", {how}", names::name(c.nr)));
        }
    }

    /// Nothing is there, or nothing the program is shown.
    fn missing(&self, path: &str) -> bool {
        self.hidden(path) || std::fs::symlink_metadata(path).is_err()
    }

    fn shape(&mut self, s: &str, c: &Call, e: &Entry) -> Reply {
        let t = self.t;
        let a = c.a;
        let cite = e.cite.as_str();
        let at = |n: usize| a[n] as i32 as i64;
        match s {
            "stat" | "stat+fdtime" | "stat+kept" => self.stat(c, cite, s != "stat", s == "stat+kept"),
            "open" | "open+place" => {
                let (dfd, pva, fl) = if c.nr == 2 { (AT_FDCWD, a[0], a[1]) } else { (at(0), a[1], a[2]) };
                self.open(c, dfd, pva, fl, cite, s == "open+place")
            }
            "readlink" => {
                let (dfd, pva, buf, sz) = if c.nr == 89 { (AT_FDCWD, a[0], a[1], a[2]) } else { (at(0), a[1], a[2], a[3]) };
                if (sz as i64) <= 0 {
                    return Reply::Value(-EINVAL);
                }
                if self.cstr(c, pva, 64).is_some_and(|s| s == b"/proc/self/exe") {
                    let p = self.tgid(c.tid);
                    let Ok(l) = std::fs::read_link(format!("/proc/{p}/exe")) else { return Reply::Linux };
                    let l = l.to_string_lossy().into_owned();
                    let n = l.len().min(sz.min(4096) as usize);
                    return self.give(c, buf, &l.as_bytes()[..n], n as i64);
                }
                let path = match self.resolve(c, dfd, pva) {
                    Ok(p) => p,
                    Err(e) => return Reply::Value(e),
                };
                if let Some(r) = self.absent(c, &path) {
                    return r;
                }
                match std::fs::symlink_metadata(&path) {
                    // the host has links UnaOS's tree would not: a host matter, answered as its copy would be
                    Ok(_) => Reply::Value(-EINVAL),
                    Err(_) => Reply::Value(-ENOENT),
                }
            }
            "access" => {
                let (dfd, pva, mode) = if c.nr == 21 { (AT_FDCWD, a[0], a[1]) } else { (at(0), a[1], a[2]) };
                let path = match self.resolve(c, dfd, pva) {
                    Ok(p) => p,
                    Err(e) => return Reply::Value(e),
                };
                if let Some(r) = self.absent(c, &path) {
                    return r;
                }
                let Ok(m) = std::fs::metadata(&path) else { return Reply::Value(-ENOENT) };
                if mode & 2 != 0 && !self.may_write(&path) && !self.device(&path) {
                    return self.differs("access.write", c, format!("access \"{path}\" W_OK"), -EACCES, cite);
                }
                if mode & 1 != 0 && m.is_file() && m.permissions().mode() & 0o111 == 0 {
                    return self.differs("access.exec", c, format!("access \"{path}\" X_OK"), 0, cite);
                }
                Reply::Value(0)
            }
            // the execute bit is what `stat` shows (SR10881)
            "access+mode" => {
                let (dfd, pva, mode) = if c.nr == 21 { (AT_FDCWD, a[0], a[1]) } else { (at(0), a[1], a[2]) };
                let path = match self.resolve(c, dfd, pva) {
                    Ok(p) => p,
                    Err(e) => return Reply::Value(e),
                };
                if mode & !7 != 0 {
                    return Reply::Value(-EINVAL);
                }
                if let Some(r) = self.absent(c, &path) {
                    return r;
                }
                let Ok(m) = std::fs::metadata(&path) else { return Reply::Value(-ENOENT) };
                if mode & 1 != 0 && !m.is_dir() {
                    let there = !self.device(&path) && runs(&path);
                    let v = if there { 0 } else { -EACCES };
                    if there != (m.permissions().mode() & 0o111 != 0) && self.rule("access.exec", c, format!("access \"{path}\" X_OK, by its contents"), v, cite) && !there {
                        return Reply::Value(v);
                    }
                    if !there && m.permissions().mode() & 0o111 == 0 {
                        return Reply::Value(-EACCES);
                    }
                }
                if mode & 2 != 0 && !self.may_write(&path) && !self.device(&path) {
                    return self.differs("access.write", c, format!("access \"{path}\" W_OK"), -EACCES, cite);
                }
                Reply::Value(0)
            }
            "path" => match self.resolve(c, AT_FDCWD, a[0]) {
                Ok(p) => self.absent(c, &p).unwrap_or(Reply::Linux),
                Err(e) => Reply::Value(e),
            },
            "chmod" => {
                let (dfd, pva) = if c.nr == 90 { (AT_FDCWD, a[0]) } else { (at(0), a[1]) };
                match self.resolve(c, dfd, pva) {
                    Ok(p) if self.hidden(&p) || std::fs::metadata(&p).is_err() => Reply::Value(-ENOENT),
                    Ok(p) => self.differs("chmod", c, format!("chmod \"{p}\" (no effect)"), 0, cite),
                    Err(e) => Reply::Value(e),
                }
            }
            // the mode is not kept; one that takes the owner's read or write away is refused
            "chmod+rw" | "chown" => {
                let (at_fd, dfd, pva, x, y) = match c.nr {
                    91 | 93 => (true, 0, 0, a[1], a[2]),
                    268 | 260 => (false, at(0), a[1], a[2], a[3]),
                    _ => (false, AT_FDCWD, a[0], a[1], a[2]),
                };
                let p = if at_fd {
                    match self.fd_path(c, a[0]) {
                        Some(p) => p,
                        None => return Reply::Value(-EBADF),
                    }
                } else {
                    match self.resolve(c, dfd, pva) {
                        Ok(p) if self.missing(&p) => return Reply::Value(-ENOENT),
                        Ok(p) => p,
                        Err(e) => return Reply::Value(e),
                    }
                };
                let n = names::name(c.nr);
                let mode = s == "chmod+rw";
                let ok = if mode { x & 0o600 == 0o600 } else { [x, y].iter().all(|i| matches!(*i as u32, 0 | u32::MAX)) };
                let how = if mode { format!("{x:#o}") } else { format!("{}:{}", x as i32, y as i32) };
                if ok {
                    self.differs(n, c, format!("{n} \"{p}\" {how} (no effect)"), 0, cite)
                } else {
                    self.differs(&format!("{n}.refused"), c, format!("{n} \"{p}\" {how}"), -EPERM, cite)
                }
            }
            "fdzero" => match self.fd_path(c, a[0]) {
                Some(p) => self.differs(names::name(c.nr), c, format!("{} \"{p}\" (no effect)", names::name(c.nr)), 0, cite),
                None => Reply::Value(-EBADF),
            },
            "mkdir" | "mkdir+seen" => {
                let (dfd, pva) = if c.nr == 83 { (AT_FDCWD, a[0]) } else { (at(0), a[1]) };
                let p = match self.resolve(c, dfd, pva) {
                    Ok(p) => p,
                    Err(e) => return Reply::Value(e),
                };
                if s == "mkdir+seen" && !self.missing(&p) {
                    return Reply::Value(-EEXIST); // as Linux
                }
                if !self.may_write(&p) {
                    return self.differs("mkdir.write", c, format!("mkdir \"{p}\""), -EACCES, cite);
                }
                Reply::Linux
            }
            "unlink" | "unlink+seen" => {
                let (dfd, pva) = if c.nr == 263 { (at(0), a[1]) } else { (AT_FDCWD, a[0]) };
                let p = match self.resolve(c, dfd, pva) {
                    Ok(p) => p,
                    Err(e) => return Reply::Value(e),
                };
                let seen = s == "unlink+seen";
                if seen && self.missing(&p) {
                    return Reply::Value(-ENOENT); // as Linux
                }
                if !self.may_write(&p) {
                    return self.differs("unlink.write", c, format!("{} \"{p}\"", names::name(c.nr)), -EACCES, cite);
                }
                if !seen && std::fs::metadata(&p).is_ok_and(|m| m.is_file()) {
                    self.held("unlinked-open", c, &p);
                }
                Reply::Linux
            }
            "rename" => {
                let (f, to) = match (self.resolve(c, AT_FDCWD, a[0]), self.resolve(c, AT_FDCWD, a[1])) {
                    (Ok(f), Ok(t)) => (f, t),
                    (Err(e), _) | (_, Err(e)) => return Reply::Value(e),
                };
                let call = format!("rename \"{f}\" -> \"{to}\"");
                if !self.may_write(&f) || !self.may_write(&to) {
                    return self.differs("rename.write", c, call, -EACCES, cite);
                }
                if std::fs::symlink_metadata(&f).is_err() {
                    return Reply::Value(-ENOENT);
                }
                if f != to && std::fs::symlink_metadata(&to).is_ok() {
                    let vfs = t.extra.get("rename-exists").map_or(cite.to_string(), |x| format!("{cite}, {}", x.cite));
                    if self.rule("rename.exists", c, call, -EACCES, &vfs) {
                        return Reply::Value(-EACCES);
                    }
                }
                self.held("renamed-open", c, &f);
                self.written(&to);
                Reply::Linux
            }
            // over a file, in one step; the layer keeps an open file by its identity, so only the one replaced must be free
            "rename+over" | "rename+open" => {
                let (f, to) = match (self.resolve(c, AT_FDCWD, a[0]), self.resolve(c, AT_FDCWD, a[1])) {
                    (Ok(f), Ok(t)) => (f, t),
                    (Err(e), _) | (_, Err(e)) => return Reply::Value(e),
                };
                if self.missing(&f) {
                    return Reply::Value(-ENOENT);
                }
                let call = format!("rename \"{f}\" -> \"{to}\"");
                if !self.may_write(&f) || !self.may_write(&to) {
                    return self.differs("rename.write", c, call, -EACCES, cite);
                }
                if f != to && !self.missing(&to) {
                    let file = |p: &str| std::fs::metadata(p).is_ok_and(|m| !m.is_dir());
                    if !file(&f) || !file(&to) {
                        let vfs = t.extra.get("rename-exists").map_or(cite.to_string(), |x| format!("{cite}, {}", x.cite));
                        return self.differs("rename.exists", c, call, -EACCES, &vfs);
                    }
                    if let Some(how) = self.holder(&to).filter(|_| s == "rename+over") {
                        let vfs = t.extra.get("rename-over").map_or(cite.to_string(), |x| format!("{cite}, {}", x.cite));
                        return self.differs("rename.open", c, format!("{call}, {how}"), -EBUSY, &vfs);
                    }
                }
                self.written(&to);
                Reply::Linux
            }
            "link" => {
                let (from, to, fl) = if c.nr == 86 { ((AT_FDCWD, a[0]), (AT_FDCWD, a[1]), 0) } else { ((at(0), a[1]), (at(2), a[3]), a[4]) };
                if fl & !0x400 != 0 {
                    return Reply::Value(-EINVAL);
                }
                let (f, to) = match (self.resolve(c, from.0, from.1), self.resolve(c, to.0, to.1)) {
                    (Ok(f), Ok(t)) => (f, t),
                    (Err(e), _) | (_, Err(e)) => return Reply::Value(e),
                };
                if self.missing(&f) {
                    return Reply::Value(-ENOENT);
                }
                if !self.missing(&to) {
                    return Reply::Value(-EEXIST);
                }
                self.differs("link", c, format!("{} \"{f}\" -> \"{to}\"", names::name(c.nr)), -EPERM, cite)
            }
            "utimens" => {
                let (dfd, pva, fl) = match c.nr {
                    235 => (AT_FDCWD, a[0], 0),
                    261 => (at(0), a[1], 0),
                    _ => (at(0), a[1], a[3]),
                };
                if fl & !0x100 != 0 {
                    return Reply::Value(-EINVAL);
                }
                let p = if pva == 0 {
                    if c.nr == 235 || dfd == AT_FDCWD {
                        return Reply::Value(-EFAULT);
                    }
                    match self.fd_path(c, dfd as u64) {
                        Some(p) => p,
                        None => return Reply::Value(-EBADF),
                    }
                } else {
                    match self.resolve(c, dfd, pva) {
                        Ok(p) if self.missing(&p) => return Reply::Value(-ENOENT),
                        Ok(p) => p,
                        Err(e) => return Reply::Value(e),
                    }
                };
                if !self.may_write(&p) {
                    return self.differs("utimens.write", c, format!("{} \"{p}\"", names::name(c.nr)), -EPERM, cite);
                }
                if let (Some(set), false) = (self.cfg.stamps, self.cfg.off) {
                    return self.set_file_times(set, c, &p); // this copy's checks, the set's times
                }
                Reply::Linux
            }
            "statfs" => {
                let p = if c.nr == 138 {
                    match self.fd_path(c, a[0]) {
                        Some(p) if p.starts_with('/') => p,
                        Some(p) => return self.differs("fstatfs.pipe", c, format!("fstatfs {p}"), -ENOSYS, cite),
                        None => return Reply::Value(-EBADF),
                    }
                } else {
                    match self.resolve(c, AT_FDCWD, a[0]) {
                        Ok(p) => p,
                        Err(e) => return Reply::Value(e),
                    }
                };
                if let Some(r) = self.absent(c, &p) {
                    return r;
                }
                let mut h: libc::statfs = unsafe { std::mem::zeroed() };
                let Ok(z) = std::ffi::CString::new(p.as_str()) else { return Reply::Value(-EINVAL) };
                if unsafe { libc::statfs(z.as_ptr(), &mut h) } != 0 {
                    return Reply::Value(-ENOENT);
                }
                if !self.rule("statfs.room", c, format!("{} \"{p}\": the volume's own type and room", names::name(c.nr)), 0, cite) {
                    return Reply::Linux;
                }
                let blocks = |n: u64| n * h.f_bsize as u64 / 4096;
                let v = [0x554e_4146, 4096, blocks(h.f_blocks), blocks(h.f_bfree), blocks(h.f_bfree), 0, 0, 0, 255, 4096];
                let mut b: Vec<u8> = v.iter().flat_map(|x: &u64| x.to_le_bytes()).collect();
                b.resize(120, 0);
                self.give(c, a[1], &b, 0)
            }
            "ftruncate" => {
                if c.nr == 76 {
                    match self.resolve(c, AT_FDCWD, a[0]) {
                        Ok(p) if !self.may_write(&p) => return self.differs("truncate.write", c, format!("truncate \"{p}\""), -EACCES, cite),
                        Ok(_) => {}
                        Err(e) => return Reply::Value(e),
                    }
                }
                self.file_size(c, a[1], cite)
            }
            "fallocate" => match a[1] {
                0 => self.file_size(c, a[2].saturating_add(a[3]), cite),
                1 => self.differs("fallocate", c, "fallocate(KEEP_SIZE)".into(), 0, cite),
                m => self.differs("fallocate", c, format!("fallocate(mode {m:#x})"), -EOPNOTSUPP, cite),
            },
            "execve" | "execve+mode" => self.execve(c, cite, s == "execve+mode"),
            "clone" => self.clone_call(c, cite),
            "kill" => {
                let (tid, sig) = if c.nr == 234 { (a[1], a[2]) } else { (a[0], a[1]) };
                if c.nr == 62 {
                    return Reply::Linux;
                }
                let p = self.tgid(tid as u32);
                if self.threads_of(p) <= 1 || sig == 0 {
                    return Reply::Linux;
                }
                // `kill` finds the process of the thread: whichever thread first leaves a call takes the signal
                if self.rule("tgkill", c, format!("{}(thread {tid}, signal {sig})", names::name(c.nr)), 0, cite) {
                    let r = unsafe { libc::kill(p as i32, sig as i32) };
                    return Reply::Value(if r == 0 { 0 } else { -3 });
                }
                Reply::Linux
            }
            "clock" | "clock+wall" => {
                let wall = s == "clock+wall";
                if wall && c.nr == 228 && a[0] > 11 {
                    return self.differs("clock.id", c, format!("clock_gettime({:#x})", a[0]), -EINVAL, cite);
                }
                let date = wall && (matches!(c.nr, 96 | 201) || (c.nr == 228 && matches!(a[0], 0 | 5 | 8 | 11)));
                let (sec, ms) = if date { clock_ms(libc::CLOCK_REALTIME) } else { uptime() };
                let (va, b, v) = match c.nr {
                    228 => (a[1], [sec, ms * 1_000_000], 0),
                    96 => (a[0], [sec, ms * 1000], 0),
                    229 => (a[1], [0, 1_000_000], 0),
                    _ => (a[0], [sec, 0], sec as i64),
                };
                if !self.rule("clock", c, format!("{}({:#x})", names::name(c.nr), a[0]), v, cite) {
                    return Reply::Linux;
                }
                let b: Vec<u8> = b.iter().flat_map(|x| x.to_le_bytes()).collect();
                if va == 0 { Reply::Value(v) } else { self.give(c, va, if c.nr == 201 { &b[..8] } else { &b }, v) }
            }
            "times" => {
                let (sec, ms) = uptime();
                let v = (sec * 100 + ms / 10) as i64;
                if !self.rule("times", c, "times".into(), v, cite) {
                    return Reply::Linux;
                }
                if a[0] == 0 { Reply::Value(v) } else { self.give(c, a[0], &[0; 32], v) }
            }
            "zeros" => {
                if !self.rule(names::name(c.nr), c, format!("{} (all zero)", names::name(c.nr)), 0, cite) {
                    return Reply::Linux;
                }
                self.give(c, a[1], &[0; 144], 0)
            }
            "uname" => {
                if !self.rule("uname", c, "uname".into(), 0, cite) {
                    return Reply::Linux;
                }
                let mut u = vec![0u8; 390];
                for (i, s) in t.uname.iter().enumerate() {
                    u[i * 65..i * 65 + s.len()].copy_from_slice(s.as_bytes());
                }
                self.give(c, a[0], &u, 0)
            }
            "rlimit" | "rlimit+fixed" => {
                let (res, old, new) = match c.nr {
                    97 => (a[0], a[1], 0),
                    160 => (a[0], 0, a[1]),
                    _ => (a[1], a[3], a[2]),
                };
                let v = t.rlimits.iter().find(|r| r.0 == Some(res)).or(t.rlimits.iter().find(|r| r.0.is_none())).map_or((u64::MAX, u64::MAX), |r| (r.1, r.2));
                // only the limit in force is granted
                if s == "rlimit+fixed" && (new != 0 || c.nr == 160) {
                    if res > 15 {
                        return Reply::Value(-EINVAL);
                    }
                    let Some(want) = self.u64_at(c, new).zip(self.u64_at(c, new + 8)) else { return Reply::Value(-EFAULT) };
                    if want != v && self.rule("rlimit.set", c, format!("{} sets resource {res} to {want:?}", names::name(c.nr)), -EPERM, cite) {
                        return Reply::Value(-EPERM);
                    }
                } else if new != 0 {
                    if !self.rule("rlimit.set", c, format!("prlimit64 sets resource {res} (no effect)"), 0, cite) {
                        return Reply::Linux;
                    }
                } else if !self.rule("rlimit", c, format!("limit of resource {res}"), 0, cite) {
                    return Reply::Linux;
                }
                if old == 0 {
                    return Reply::Value(0);
                }
                let b: Vec<u8> = [v.0, v.1].iter().flat_map(|x| x.to_le_bytes()).collect();
                self.give(c, old, &b, 0)
            }
            "sysinfo" => {
                self.unshaped("resident-budget", c, "sysinfo".into());
                Reply::Linux
            }
            "ioctl" | "ioctl+con" => self.ioctl(c, cite, s == "ioctl"),
            "fcntl" | "prctl" | "arch_prctl" | "futex" => self.request(s, c, cite),
            "socketpair" => {
                let ty = a[1] & 0xf;
                if a[0] != t.sock_domain {
                    return self.differs("socketpair.domain", c, format!("socketpair(domain {})", a[0]), -EAFNOSUPPORT, cite);
                }
                if !t.sock_types.contains(&ty) {
                    return self.differs("socketpair.type", c, format!("socketpair(type {ty})"), -EINVAL, cite);
                }
                if ty != 1 {
                    self.unshaped("socketpair-stream", c, format!("socketpair(type {ty})"));
                }
                Reply::Linux
            }
            "notsock" => match self.fd_path(c, a[0]) {
                Some(p) => self.differs(names::name(c.nr), c, format!("{} {p}", names::name(c.nr)), -ENOTSOCK, cite),
                None => Reply::Value(-EBADF),
            },
            "read" | "write" => self.big(s == "write", c, cite),
            "iov" => {
                self.unshaped("iov-clamp", c, format!("{}({} elements)", names::name(c.nr), a[2]));
                Reply::Linux
            }
            // the data is the file's already; nothing is asked of the disk
            "fsync" => {
                let n = names::name(c.nr);
                let p = self.fd_path(c, a[0]).unwrap_or_default();
                self.unshaped("fsync", c, format!("{n} \"{p}\""));
                self.differs(n, c, format!("{n} \"{p}\""), 0, cite)
            }
            // the disk is asked for its own flush, of a folder too (SR10880); Linux does the same, and every one is told in the log
            "fsync+flush" => {
                let (n, p) = (names::name(c.nr), self.fd_path(c, a[0]).unwrap_or_default());
                self.unshaped("fsync", c, format!("{n} \"{p}\""));
                if self.fd_meta(c, a[0]).is_some_and(|m| m.is_dir()) {
                    self.unshaped("fsync-folder", c, format!("{n} \"{p}\", a folder"));
                }
                Reply::Linux
            }
            "msync" => {
                self.unshaped("msync", c, format!("msync({} bytes, flags {:#x})", a[1], a[2]));
                Reply::Linux
            }
            "madvise" => self.differs("madvise.hint", c, format!("madvise(advice {})", a[2]), 0, cite),
            "mmap" => {
                if a[2] & 6 == 6 {
                    return self.differs("mmap.wx", c, format!("mmap({} bytes, writable and executable)", a[1]), -EACCES, cite);
                }
                if a[0] != 0 && a[3] & 0x10_0010 == 0 {
                    self.unshaped("mmap-address", c, format!("mmap(hint {:#x}, {} bytes)", a[0], a[1]));
                }
                Reply::Linux
            }
            "mprotect" => self.differs("mprotect.wx", c, format!("mprotect({} bytes, writable and executable)", a[1]), -EACCES, cite),
            "poll" => self.differs("poll.many", c, format!("poll({} fds)", a[1]), -EINVAL, cite),
            "waitid" => self.differs("waitid.idtype", c, format!("waitid(idtype {})", a[0]), -EINVAL, cite),
            "wait4" => {
                self.unshaped("wait4-rusage", c, "wait4".into());
                Reply::Linux
            }
            "lseek" => self.differs("lseek.whence", c, format!("lseek(whence {})", a[2]), -EINVAL, cite),
            "sleep" => {
                self.unshaped("sleep-absolute", c, format!("clock_nanosleep(flags {:#x})", a[1]));
                Reply::Linux
            }
            "getrandom" => {
                if !self.rule("getrandom.clamp", c, format!("getrandom({} bytes)", a[1]), 4096, cite) {
                    return Reply::Linux;
                }
                let mut b = [0u8; 4096];
                for x in b.chunks_mut(256) {
                    unsafe { libc::getentropy(x.as_mut_ptr() as *mut _, x.len()) };
                }
                self.give(c, a[0], &b, 4096)
            }
            "sigmask" => {
                let p = self.tgid(c.tid);
                if a[1] != 0 && self.threads_of(p) > 1 {
                    self.unshaped("signal-mask", c, format!("rt_sigprocmask(how {})", a[0]));
                }
                Reply::Linux
            }
            "sigreturn" => {
                self.unshaped("signal-delivery", c, "rt_sigreturn".into());
                Reply::Linux
            }
            "getdents" => {
                self.unshaped("dir-order", c, "getdents64".into());
                Reply::Linux
            }
            // one core, bound by affinity: Linux gives the layer's answer
            "affinity" | "getcpu" => Reply::Linux,
            other => unreachable!("shape {other} is in SHAPES and has no answer"),
        }
    }

    fn file_size(&mut self, c: &Call, len: u64, cite: &str) -> Reply {
        if (len as i64) >= 0 && len > self.t.limits.max_file {
            return self.differs("file.size", c, format!("{} to {len} bytes", names::name(c.nr)), -EFBIG, cite);
        }
        Reply::Linux
    }

    fn stat(&mut self, c: &Call, cite: &str, fdtime: bool, kept: bool) -> Reply {
        const EMPTY: u64 = 0x1000;
        let a = c.a;
        let (dfd, pva, fl, buf, xt) = match c.nr {
            5 => (a[0] as i32 as i64, 0, EMPTY, a[1], false),
            262 => (a[0] as i32 as i64, a[1], a[3], a[2], false),
            332 => (a[0] as i32 as i64, a[1], a[2], a[4], true),
            _ => (AT_FDCWD, a[0], 0, a[1], false),
        };
        let empty = c.nr == 5 || (fl & EMPTY != 0 && self.cstr(c, pva, 2).is_some_and(|s| s.is_empty()));
        let (mut m, ino, by_fd, what) = if empty {
            let (md, path) = if dfd == AT_FDCWD {
                (std::fs::metadata(format!("/proc/{}/cwd", c.tid)).ok(), std::fs::read_link(format!("/proc/{}/cwd", c.tid)).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default())
            } else {
                (self.fd_meta(c, dfd as u64), self.fd_path(c, dfd as u64).unwrap_or_default())
            };
            let Some(md) = md else { return Reply::Value(-EBADF) };
            let ft = md.file_type();
            let (mode, size, ino) = if self.is_console(&md) {
                (0o020620, 0, 1)
            } else if self.device(&path) {
                (0o020666, 0, 3)
            } else if ft.is_dir() {
                (0o040755, 0, ino_of(&path))
            } else if ft.is_fifo() {
                (0o010600, 0, 2)
            } else if ft.is_socket() {
                (0o140777, 0, 3)
            } else if ft.is_file() {
                (0o100644, md.len(), ino_of(&path))
            } else {
                (0o600, 0, 3)
            };
            (Meta { mode, size, ino, times: times_of(&md), real_mode: md.mode(), file: ft.is_file() }, Some(md.ino()), true, path)
        } else {
            let path = match self.resolve(c, dfd, pva) {
                Ok(p) => p,
                Err(e) => return Reply::Value(e),
            };
            if let Some(r) = self.absent(c, &path) {
                return r;
            }
            let Ok(md) = std::fs::metadata(&path) else { return Reply::Value(-ENOENT) };
            let dev = self.device(&path);
            let (mode, size) = if dev { (0o020666, 0) } else if md.is_dir() { (0o040755, 0) } else { (0o100644, md.len()) };
            (Meta { mode, size, ino: ino_of(&path), times: times_of(&md), real_mode: md.mode(), file: md.is_file() }, (!dev).then(|| md.ino()), false, path)
        };
        let call = format!("{} {}", names::name(c.nr), quoted(what.as_bytes()));
        if !self.rule("stat", c, call.clone(), 0, cite) {
            return Reply::Linux;
        }
        let disk = m.file || m.mode & 0o170000 == 0o040000;
        let mut mode = m.mode;
        if kept && disk {
            m.ino = ino.unwrap_or(m.ino); // the object's identity: it stays with a rename
            if m.file {
                mode = if runs(&what) { 0o100755 } else { 0o100644 };
            }
        }
        // what a program does with a mode is mostly to ask whether the file runs
        if m.file && (m.real_mode & 0o111 != 0) != (mode & 0o111 != 0) {
            let why = if mode & 0o111 != 0 { "shown as a program" } else { "no execute bit" };
            if !self.rule("stat.mode", c, format!("{call}: {why}"), 0, cite) {
                mode = m.real_mode;
            }
        }
        // every time of a copy that keeps none is its file's last change, in whole seconds
        let mut times = if kept { m.times } else { [(m.times[1].0, 0); 3] };
        if !disk {
            times = Times::default();
        } else if let Some(set) = self.cfg.stamps {
            // the set's one stamp stands for all three, whatever this copy keeps
            let host = m.times[1].0 as i64 * 1_000_000_000 + m.times[1].1 as i64;
            times = [self.stamp(set, &what, m.file, host); 3];
        } else if by_fd {
            if !fdtime && self.rule("stat.fdtime", c, format!("{call}: time 0 by descriptor"), 0, cite) {
                times = Times::default();
            }
        } else if !xt && !kept && self.rule("stat.time", c, format!("{call}: time 0 by path"), 0, cite) {
            times = Times::default();
        }
        let b = if xt { statx_bytes(&m, mode, times) } else { stat_bytes(&m, mode, times) };
        self.give(c, buf, &b, 0)
    }

    fn utimensat(&mut self, set: crate::stamps::Set, c: &Call) -> Reply {
        let path = if c.a[1] == 0 { self.fd_path(c, c.a[0]).ok_or(-EBADF) } else { self.resolve(c, c.a[0] as i32 as i64, c.a[1]) };
        match path {
            Ok(p) if std::fs::metadata(&p).is_err() => Reply::Value(-ENOENT),
            Ok(p) if !self.may_write(&p) => Reply::Value(-EACCES),
            Ok(p) => self.set_file_times(set, c, &p),
            Err(e) => Reply::Value(e),
        }
    }

    fn open(&mut self, c: &Call, dfd: i64, pva: u64, fl: u64, cite: &str, place: bool) -> Reply {
        const O_CREAT: u64 = 0o100;
        const O_EXCL: u64 = 0o200;
        const O_TRUNC: u64 = 0o1000;
        let path = match self.resolve(c, dfd, pva) {
            Ok(p) => p,
            Err(e) => return Reply::Value(e),
        };
        if place && fl & O_CREAT != 0 && self.hidden(&path) {
            return self.differs("open.write", c, format!("{} \"{path}\" flags {fl:#o}", names::name(c.nr)), -EACCES, cite);
        }
        if let Some(r) = self.absent(c, &path) {
            return r;
        }
        if self.device(&path) {
            return Reply::Linux;
        }
        let write = fl & 3 != 0 || fl & O_TRUNC != 0;
        if fl & 0o4010000 != 0 {
            self.unshaped("o-sync", c, format!("open \"{path}\" flags {fl:#o}"));
        }
        let call = format!("{} \"{path}\" flags {fl:#o}", names::name(c.nr));
        match std::fs::metadata(&path) {
            Ok(m) if m.is_dir() => {
                if write && fl & 0o20000000 != 0 {
                    return self.differs("open.tmpfile", c, call, -EISDIR, cite);
                }
            }
            Ok(_) if fl & O_CREAT != 0 && fl & O_EXCL != 0 => {}
            Ok(_) if write && !self.may_write(&path) => return self.differs("open.write", c, call, -EACCES, cite),
            Ok(_) if fl & O_TRUNC != 0 && !place => self.held("unlinked-open", c, &path), // the layer unlinks and creates anew
            Ok(_) => {}
            Err(_) if fl & O_CREAT != 0 && !self.may_write(&path) => return self.differs("open.write", c, call, -EACCES, cite),
            Err(_) => {}
        }
        if write || fl & O_CREAT != 0 {
            self.written(&path);
            if self.cfg.stamps == Some(crate::stamps::Set::Fat) && !std::mem::replace(&mut self.fat_warned, true) {
                eprintln!("una-lane: a Linux program writes to a FAT volume: a file changed within two seconds of a build is not built again");
            }
        }
        Reply::Linux
    }

    /// `total` is what the strings before took; the layer may count both lists together.
    fn strings(&self, c: &Call, mut va: u64, total: &mut u64) -> Result<Vec<Vec<u8>>, i64> {
        let l = &self.t.limits;
        let mut v = Vec::new();
        if !l.exec_joint {
            *total = 0;
        }
        if va == 0 {
            return Ok(v);
        }
        loop {
            let p = self.u64_at(c, va).ok_or(-EFAULT)?;
            if p == 0 {
                return Ok(v);
            }
            let s = self.cstr(c, p, l.exec_str as usize).ok_or(-EFAULT)?;
            *total += s.len() as u64 + l.exec_each;
            if v.len() as u64 >= l.exec_args || *total > l.exec_bytes {
                return Err(-E2BIG);
            }
            v.push(s);
            va += 8;
        }
    }

    /// `by_mode`: the execute bit `stat` shows is asked for, and a script is run by its first line, as Linux runs it.
    fn execve(&mut self, c: &Call, cite: &str, by_mode: bool) -> Reply {
        let p = self.tgid(c.tid);
        let me = self.cstr(c, c.a[0], 64).is_some_and(|s| s == b"/proc/self/exe");
        let path = if me {
            self.unshaped("exec-self", c, "execve \"/proc/self/exe\"".into());
            std::fs::read_link(format!("/proc/{p}/exe")).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
        } else {
            match self.resolve(c, AT_FDCWD, c.a[0]) {
                Ok(p) => p,
                Err(e) => return Reply::Value(e),
            }
        };
        if let Some(r) = self.absent(c, &path) {
            return r;
        }
        let (mut label, mut total) = (String::new(), 0);
        for (i, va) in [c.a[1], c.a[2]].into_iter().enumerate() {
            match self.strings(c, va, &mut total) {
                Ok(v) => {
                    if i == 0 {
                        label = describe(&v);
                    }
                }
                Err(e) => {
                    let what = if i == 0 { "arguments" } else { "environment" };
                    let id = if e == -E2BIG { "exec.args" } else { "exec.string" };
                    if self.rule(id, c, format!("execve \"{path}\": its {what}"), e, cite) {
                        return Reply::Value(e);
                    }
                }
            }
        }
        let Ok(m) = std::fs::metadata(&path) else { return Reply::Value(-ENOENT) };
        if by_mode && !me && (m.is_dir() || self.device(&path) || !runs(&path)) {
            // the lane's own answer where Linux says the same: no bit there, none here
            if m.is_dir() || self.device(&path) || m.permissions().mode() & 0o111 == 0 {
                return Reply::Value(-EACCES);
            }
            return self.differs("exec.mode", c, format!("execve \"{path}\", no program by its name and contents"), -EACCES, cite);
        }
        if m.is_dir() {
            return self.differs("exec.dir", c, format!("execve \"{path}\", a directory"), -ENOENT, cite);
        }
        let base = path.rsplit('/').next().unwrap_or("").to_string();
        match image(&path, self.t.limits.window_lo, self.t.limits.window_hi) {
            Image::Other if by_mode => self.note(c.tid, &format!("a script: {path}")),
            Image::Other => {
                if self.rule("exec.script", c, format!("execve \"{path}\", not an ELF program"), -ENOEXEC, cite) {
                    return Reply::Value(-ENOEXEC);
                }
            }
            Image::Window(lo, hi) => {
                if self.rule("exec.window", c, format!("execve \"{path}\" at {lo:#x}..{hi:#x}"), -ENOEXEC, &self.t.limit_cites["window"].clone()) {
                    return Reply::Value(-ENOEXEC);
                }
            }
            Image::Interpreted => self.unshaped("loader", c, format!("execve \"{path}\"")),
            Image::Static => {}
        }
        if !self.cfg.off && m.permissions().mode() & 0o111 == 0 && self.rule("exec.nobit", c, format!("execve \"{path}\", no execute bit"), 0, cite) {
            // UnaOS keeps no execute bit and starts the program all the same
            let mut pm = m.permissions();
            pm.set_mode(pm.mode() | 0o111);
            let _ = std::fs::set_permissions(&path, pm);
        }
        self.started(p, base, label.clone());
        self.note(c.tid, &format!("execve {path} {label}"));
        Reply::Linux
    }

    fn clone_call(&mut self, c: &Call, cite: &str) -> Reply {
        const VM: u64 = 0x100;
        const VFORK: u64 = 0x4000;
        const THREAD: u64 = 0x10000;
        const PIDFD: u64 = 0x1000;
        const CLEAR_SIGHAND: u64 = 0x1_0000_0000;
        let t = self.t;
        let n = names::name(c.nr);
        let flags = match c.nr {
            56 => c.a[0],
            435 => {
                if c.a[1] < 64 || c.a[1] > 4096 {
                    return Reply::Value(-EINVAL);
                }
                match self.u64_at(c, c.a[0]) {
                    Some(f) => f,
                    None => return Reply::Value(-EFAULT),
                }
            }
            58 => VM | VFORK,
            _ => 0,
        };
        let live = self.session();
        let (procs, threads) = (live.len() as u64, live.iter().map(|l| l.threads).sum::<u64>());
        let call = format!("{n}(flags {flags:#x})");
        if c.nr == 435 && flags & PIDFD != 0 {
            return self.differs("clone.pidfd", c, call, -EINVAL, cite);
        }
        if flags & THREAD != 0 {
            if flags & t.thread_flags != t.thread_flags {
                return self.differs("clone.flags", c, call, -EINVAL, cite);
            }
            let lim = self.limit("threads", t.limits.threads);
            if threads - procs >= lim && self.rule("threads", c, format!("{n}: a thread when {} others run", threads - procs), -EAGAIN, &t.limit_cites["threads"]) {
                return Reply::Value(-EAGAIN);
            }
            self.at_once(procs, threads + 1);
            return Reply::Linux;
        }
        if flags & VM != 0 && flags & VFORK == 0 {
            return self.differs("clone.vm", c, call, -ENOSYS, cite);
        }
        let lim = self.limit("procs", t.limits.procs);
        if procs >= lim && self.rule("procs", c, format!("{n}: a process when {procs} run"), -EAGAIN, &t.limit_cites["procs"]) {
            return Reply::Value(-EAGAIN);
        }
        self.at_once(procs + 1, threads + 1);
        if flags & VM != 0 {
            if c.nr != 435 {
                self.unshaped("vfork-memory", c, call);
            } else if self.rule("clone.vfork", c, format!("{call}: a plain fork"), 0, cite) {
                let f = flags & !(VM | VFORK | CLEAR_SIGHAND);
                if !self.poke(c, c.a[0], &f.to_le_bytes()) {
                    return Reply::Value(-EFAULT);
                }
            }
        }
        Reply::Linux
    }

    /// `any_std`: descriptors 0 to 2 have a window's size whatever they are.
    fn ioctl(&mut self, c: &Call, cite: &str, any_std: bool) -> Reply {
        let (fd, req) = (c.a[0], c.a[1] & 0xffff_ffff);
        let Some(m) = self.fd_meta(c, fd) else { return Reply::Value(-EBADF) };
        let con = self.is_console(&m);
        let what = if con { "the console" } else if m.file_type().is_fifo() { "a pipe" } else if m.file_type().is_socket() { "a socket" } else { "a file" };
        let name = request_name(16, req);
        let call = format!("ioctl(fd {fd}, {name}) on {what}");
        match self.t.sub.get(&(16, req)).map(|e| e.kind.clone()) {
            Some(Kind::Linux) => return Reply::Linux,
            Some(Kind::Const(v)) => return self.differs(&format!("ioctl.{name}"), c, call, v, cite),
            Some(Kind::Shape(_)) if req == 0x5401 && con => {
                if !self.rule("console", c, call, 0, cite) {
                    return Reply::Linux;
                }
                return self.give(c, c.a[2], &[0; 36], 0);
            }
            Some(Kind::Shape(_)) if req == 0x5413 && (con || (any_std && fd < 3)) => {
                if !self.rule("console", c, call, 0, cite) {
                    return Reply::Linux;
                }
                return self.give(c, c.a[2], &[25, 0, 80, 0, 0, 0, 0, 0], 0);
            }
            _ => {}
        }
        let (v, cite) = self.t.sub_default.get(&16).cloned().unwrap_or((-ENOTTY, cite.into()));
        if (0x5401..0x5421).contains(&req) && req != 0x541b && !con {
            return Reply::Value(v); // a terminal's request to what is none: Linux says the same
        }
        self.differs(&format!("ioctl.{name}"), c, call, v, &cite)
    }

    fn request(&mut self, s: &str, c: &Call, cite: &str) -> Reply {
        let t = self.t;
        let req = match s {
            "fcntl" => c.a[1],
            "futex" => c.a[1] & 0x7f,
            _ => c.a[0],
        };
        let name = request_name(c.nr, req);
        let call = format!("{}({name})", names::name(c.nr));
        match t.sub.get(&(c.nr, req)).map(|e| &e.kind) {
            Some(Kind::Linux) => {
                if s == "futex" {
                    if c.a[1] & 0x80 == 0 {
                        self.unshaped("futex-shared", c, format!("futex(op {:#x})", c.a[1]));
                    }
                    if c.a[1] & 0x100 != 0 && req == 9 && c.a[3] != 0 && !self.wall() {
                        self.unshaped("futex-realtime", c, format!("futex(op {:#x})", c.a[1]));
                    }
                }
                if s == "arch_prctl" && req == 0x1002 {
                    self.patch_clock(c);
                }
                Reply::Linux
            }
            // PR_SET_NAME: the layer forgets the name, and Linux's keeping it changes nothing the program is told
            Some(Kind::Const(0)) if s == "prctl" && req == 15 => Reply::Linux,
            Some(Kind::Const(v)) => self.differs(&format!("{s}.{name}"), c, call, *v, cite),
            Some(Kind::Shape(_)) if s == "prctl" && req == 16 => {
                if !self.rule("prctl.name", c, call, 0, cite) {
                    return Reply::Linux;
                }
                self.give(c, c.a[1], b"linuxabi\0\0\0\0\0\0\0\0", 0)
            }
            _ => {
                let (v, cite) = t.sub_default.get(&c.nr).cloned().unwrap_or((-EINVAL, cite.into()));
                self.differs(&format!("{s}.{name}"), c, call, v, &cite)
            }
        }
    }

    /// Every program sets its thread pointer once, before anything of its own runs: the place to cut its vDSO off.
    fn patch_clock(&mut self, c: &Call) {
        if self.patches.is_empty() {
            return;
        }
        let maps = std::fs::read_to_string(format!("/proc/{}/maps", c.tid)).unwrap_or_default();
        let Some(base) = maps.lines().find(|l| l.ends_with("[vdso]")).and_then(|l| l.split('-').next()).and_then(|h| u64::from_str_radix(h, 16).ok()) else { return };
        let p = std::mem::take(&mut self.patches);
        let done = p.iter().all(|(o, code)| self.poke(c, base + o, code));
        self.patches = p;
        self.st.vdso += done as u64;
        if !done {
            self.note(c.tid, "the vDSO could not be patched: this program reads Linux's clocks");
        }
    }

    /// `read`/`write` past the layer's 1 MiB, and big writes into pipes.
    fn big(&mut self, write: bool, c: &Call, cite: &str) -> Reply {
        let n = names::name(c.nr);
        let Some(m) = self.fd_meta(c, c.a[0]) else { return Reply::Value(-EBADF) };
        if m.file_type().is_fifo() || m.file_type().is_socket() {
            if write {
                self.unshaped("pipe-partial-write", c, format!("{n}({} bytes)", c.a[2]));
            }
            return Reply::Linux;
        }
        let clamp = self.t.limits.rw_clamp;
        if c.a[2] <= clamp || !m.is_file() {
            return Reply::Linux;
        }
        if !self.rule(if write { "write.clamp" } else { "read.clamp" }, c, format!("{n}({} bytes)", c.a[2]), clamp as i64, cite) {
            return Reply::Linux;
        }
        let Some(fd) = self.dup_fd(c, c.a[0]) else { return Reply::Linux };
        let mut b = vec![0u8; clamp as usize];
        if write && !self.peek(c, c.a[1], &mut b) {
            return Reply::Value(-EFAULT);
        }
        let at = matches!(c.nr, 17 | 18).then_some(c.a[3] as i64);
        let r = unsafe {
            match (write, at) {
                (false, None) => libc::read(fd.as_raw_fd(), b.as_mut_ptr() as *mut _, b.len()),
                (false, Some(o)) => libc::pread(fd.as_raw_fd(), b.as_mut_ptr() as *mut _, b.len(), o),
                (true, None) => libc::write(fd.as_raw_fd(), b.as_ptr() as *const _, b.len()),
                (true, Some(o)) => libc::pwrite(fd.as_raw_fd(), b.as_ptr() as *const _, b.len(), o),
            }
        };
        if r < 0 {
            return Reply::Value(-(std::io::Error::last_os_error().raw_os_error().unwrap_or(5) as i64));
        }
        if !write && !self.poke(c, c.a[1], &b[..r as usize]) {
            return Reply::Value(-EFAULT);
        }
        Reply::Value(r as i64)
    }
}

enum Image {
    Static,
    Interpreted,
    Window(u64, u64),
    Other,
}

fn image(path: &str, lo: u64, hi: u64) -> Image {
    use std::os::unix::fs::FileExt;
    let Ok(f) = std::fs::File::open(path) else { return Image::Other };
    let mut h = [0u8; 64];
    if f.read_exact_at(&mut h, 0).is_err() || h[..4] != *b"\x7fELF" || h[4] != 2 {
        return Image::Other;
    }
    let u = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    let (ty, off, n) = (u16::from_le_bytes([h[16], h[17]]), u(&h, 32), u16::from_le_bytes([h[56], h[57]]));
    let (mut a, mut b) = (u64::MAX, 0);
    let mut interp = false;
    for i in 0..n as u64 {
        let mut p = [0u8; 56];
        if f.read_exact_at(&mut p, off + i * 56).is_err() {
            return Image::Other;
        }
        match u32::from_le_bytes([p[0], p[1], p[2], p[3]]) {
            1 => {
                a = a.min(u(&p, 16));
                b = b.max(u(&p, 16) + u(&p, 40));
            }
            3 => interp = true,
            _ => {}
        }
    }
    if ty == 2 && (a < lo || b > hi) {
        return Image::Window(a, b);
    }
    if interp { Image::Interpreted } else { Image::Static }
}

/// A program's arguments in a few words: the crate a rustc builds, the file a linker writes.
fn describe(v: &[Vec<u8>]) -> String {
    let s: Vec<String> = v.iter().map(|x| String::from_utf8_lossy(x).into_owned()).collect();
    if let Some(i) = s.iter().position(|x| x == "--crate-name") {
        return format!("--crate-name {}", s.get(i + 1).cloned().unwrap_or_default());
    }
    if let Some(i) = s.iter().position(|x| x == "-o") {
        return format!("{} arguments, -o {}", s.len(), s.get(i + 1).cloned().unwrap_or_default());
    }
    let mut o = s.iter().skip(1).take(4).cloned().collect::<Vec<_>>().join(" ");
    if o.chars().count() > 100 {
        o = o.chars().take(100).collect();
    }
    o
}
