// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFVENDOR (LEDGER SR2193): `builder vendor-along <folder>` puts the crates a card build needs beside SRC.TGZ, as VENDOR.TGZ and
// VENDOR.SHA, so that the source builds where there is no network. It starts no program and fetches nothing.
//
// What goes in is said by the lock files of every workspace below unaos/ (all a card build opens) and by the one of the
// standard library, whose crates `build-std` asks for too. A crate comes out of cargo's cache as the archive it was
// downloaded as, held to the lock's checksum before it is opened; or, with `--from`, out of an unpacked pack, which is
// all a machine that was built from one has. Both give the same bytes: times are fixed and modes are not kept, so the
// pack is a function of the locks and of the toolchain's pin (rust-toolchain.toml).
//
// Unpacked, `cargo-home/` is a CARGO_HOME: its config names the crates' folder beside it.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crypto_core::sha2::sha256;

const HOME: &str = "cargo-home";
const MANIFEST: &str = ".vendor-manifest";
const SUMS: &str = ".cargo-checksum.json";
const REGISTRY: &str = "registry+https://github.com/rust-lang/crates.io-index";
/// The kernel's reader stops at this size (pixel_core `inflate::MAX_OUTPUT`), as for SRC.TGZ.
const ROOM: u64 = 512 << 20;
/// 1980-01-01, the first day every file system here can hold.
const TIME: u64 = 315_532_800;
/// A path in a config file is taken from the folder above the one the file is in.
const CONFIG: &str = "[source.crates-io]\nreplace-with = \"vendor\"\n\n[source.vendor]\ndirectory = \"cargo-home/vendor\"\n";

type Res<T> = Result<T, String>;
/// A crate's files by path, below its own folder.
type Files = BTreeMap<String, Vec<u8>>;

fn io(p: &Path, e: std::io::Error) -> String {
    format!("{}: {e}", p.display())
}
fn text(p: &Path) -> Res<String> {
    fs::read_to_string(p).map_err(|e| io(p, e))
}
fn hex(d: &[u8]) -> String {
    sha256(d).iter().map(|b| format!("{b:02x}")).collect()
}

/// A package of a lock file that comes from the registry. The key it is known by is its folder's name.
#[derive(Clone, Debug, PartialEq)]
struct Crate {
    checksum: String,
    ours: bool,
    std: bool,
}

/// The value of `key = "value"`.
fn value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.strip_prefix(key)?.trim_start().strip_prefix('=')?.trim().strip_prefix('"')?.strip_suffix('"')
}

/// The registry's packages of a lock file, as `name-version` and checksum.
fn packages(lock: &str, of: &str) -> Res<Vec<(String, String)>> {
    let mut v = Vec::new();
    for p in lock.split("[[package]]").skip(1) {
        let get = |k| p.lines().find_map(|l| value(l, k));
        let (Some(name), Some(version)) = (get("name"), get("version")) else { return Err(format!("{of}: a package without a name or a version")) };
        let key = format!("{name}-{version}");
        match get("source") {
            None => continue, // a crate of the tree
            Some(REGISTRY) => {}
            Some(s) => return Err(format!("{of}: {key} comes from {s}, and only crates.io can be packed")),
        }
        let sum = get("checksum").filter(|c| c.len() == 64 && c.bytes().all(|b| b.is_ascii_hexdigit())).ok_or(format!("{of}: {key} has no checksum"))?;
        if !tar_core::safe_path(&key) || key.contains('/') {
            return Err(format!("{of}: {key:?} is no name of a folder"));
        }
        v.push((key, sum.to_string()));
    }
    Ok(v)
}

/// Every workspace in or below `dir`: a Cargo.toml with a `[workspace]` of its own, and the lock beside it.
fn workspaces(root: &Path, at: &str, found: &mut Vec<String>) -> Res<()> {
    let dir = root.join(at);
    let manifest = dir.join("Cargo.toml");
    if manifest.is_file() && text(&manifest)?.lines().any(|l| l.split('#').next().unwrap_or_default().trim() == "[workspace]") {
        if !dir.join("Cargo.lock").is_file() {
            return Err(format!("{at}: a workspace without a Cargo.lock: nothing says which crates it needs"));
        }
        found.push(format!("{at}/Cargo.lock"));
    }
    let mut below = Vec::new();
    for e in fs::read_dir(&dir).map_err(|e| io(&dir, e))? {
        let e = e.map_err(|e| io(&dir, e))?;
        if e.file_type().map_err(|x| io(&e.path(), x))?.is_dir() {
            below.push(e.file_name().into_string().map_err(|n| format!("{at}/{}: the name is not UTF-8", n.to_string_lossy()))?);
        }
    }
    below.sort();
    below.iter().filter(|n| *n != "target" && !n.starts_with('.')).try_for_each(|n| workspaces(root, &format!("{at}/{n}"), found))
}

/// Where the crates' bytes are.
enum From {
    /// The folders of cargo's cache, each a registry's.
    Cache(Vec<PathBuf>),
    /// `cargo-home/vendor` of an unpacked pack.
    Folder(PathBuf),
}

/// Taken by its name before it is opened, so that all that are missing are named at once.
fn there(from: &From, key: &str) -> Option<PathBuf> {
    match from {
        From::Cache(c) => c.iter().map(|d| d.join(format!("{key}.crate"))).find(|p| p.is_file()),
        From::Folder(d) => Some(d.join(key)).filter(|p| p.is_dir()),
    }
}

/// The files of a downloaded archive. What is hashed is what is opened.
fn from_archive(p: &Path, key: &str, sum: &str, room: u64) -> Res<Files> {
    let packed = fs::read(p).map_err(|e| io(p, e))?;
    if hex(&packed) != sum {
        return Err(format!("{key}: {} is not the archive the lock names (its sha256 is another)", p.display()));
    }
    let bad = |e: tar_core::Refusal| format!("{key}: {e}");
    let tar = tar_core::gunzip(&packed, room).map_err(bad)?;
    let mut files = Files::new();
    for m in tar_core::read(&tar).map_err(bad)?.members {
        let path = m.path.strip_prefix(key).and_then(|p| p.strip_prefix('/')).ok_or_else(|| format!("{key}: {:?} is outside the crate's folder", m.path))?;
        match m.kind {
            tar_core::Kind::Folder => continue,
            tar_core::Kind::Link => return Err(format!("{key}: {path} is a link, which a crate has no use for")),
            tar_core::Kind::File => {}
        }
        if path == SUMS || files.insert(path.into(), m.data.to_vec()).is_some() {
            return Err(format!("{key}: {path} twice"));
        }
    }
    Ok(files)
}

/// The files of a crate's folder, held to the list in it, and the list to the lock.
fn from_folder(dir: &Path, key: &str, sum: &str) -> Res<Files> {
    fn walk(dir: &Path, at: &str, files: &mut Files) -> Res<()> {
        for e in fs::read_dir(dir).map_err(|e| io(dir, e))? {
            let e = e.map_err(|e| io(dir, e))?;
            let name = e.file_name().into_string().map_err(|n| format!("{at}{}: the name is not UTF-8", n.to_string_lossy()))?;
            let (path, ty) = (format!("{at}{name}"), e.file_type().map_err(|x| io(&e.path(), x))?);
            if ty.is_dir() {
                walk(&e.path(), &format!("{path}/"), files)?;
            } else if ty.is_file() {
                files.insert(path, fs::read(e.path()).map_err(|x| io(&e.path(), x))?);
            } else {
                return Err(format!("{path} is neither a file nor a folder"));
            }
        }
        Ok(())
    }
    let mut files = Files::new();
    walk(dir, "", &mut files).map_err(|e| format!("{key}: {e}"))?;
    let list = files.remove(SUMS).ok_or(format!("{key}: no {SUMS}"))?;
    let (named, package) = String::from_utf8(list).ok().and_then(|l| sums(&l)).ok_or(format!("{key}: {SUMS} does not parse"))?;
    if package != sum {
        return Err(format!("{key}: its {SUMS} is of another package than the lock's"));
    }
    if let Some(p) = files.keys().find(|p| !named.contains_key(*p)) {
        return Err(format!("{key}: {p} is a file its {SUMS} does not name"));
    }
    for (p, want) in &named {
        match files.get(p) {
            None => return Err(format!("{key}: {p} is missing")),
            Some(d) if hex(d) != *want => return Err(format!("{key}: {p} was changed")),
            _ => {}
        }
    }
    Ok(files)
}

/// `.cargo-checksum.json`: `files` with a sha256 each, and `package`. Only strings and objects are known; a string's
/// escapes are those of a quote, a slash and a backslash. `None`: it is anything else.
fn sums(json: &str) -> Option<(BTreeMap<String, String>, String)> {
    struct At<'a>(&'a str);
    impl At<'_> {
        fn eat(&mut self, c: char) -> Option<()> {
            self.0 = self.0.trim_start().strip_prefix(c)?;
            Some(())
        }
        fn string(&mut self) -> Option<String> {
            self.eat('"')?;
            let (mut s, mut c) = (String::new(), self.0.char_indices());
            loop {
                match c.next()? {
                    (i, '"') => {
                        self.0 = &self.0[i + 1..];
                        return Some(s);
                    }
                    (_, '\\') => s.push(c.next().map(|c| c.1).filter(|c| "\"\\/".contains(*c))?),
                    (_, c) => s.push(c),
                }
            }
        }
        /// The members of an object, each read by `f`.
        fn object(&mut self, mut f: impl FnMut(&mut Self, String) -> Option<()>) -> Option<()> {
            self.eat('{')?;
            if self.eat('}').is_some() {
                return Some(());
            }
            loop {
                let k = self.string()?;
                self.eat(':')?;
                f(self, k)?;
                if self.eat(',').is_none() {
                    return self.eat('}');
                }
            }
        }
    }
    let (mut files, mut package, mut at) = (BTreeMap::new(), None, At(json));
    at.object(|a, k| match k.as_str() {
        "files" => a.object(|a, k| files.insert(k, a.string()?).is_none().then_some(())),
        "package" => package.replace(a.string()?).is_none().then_some(()),
        _ => a.string().map(drop),
    })?;
    at.0.trim().is_empty().then_some((files, package?))
}

/// The list cargo asks of a crate's folder.
fn write_sums(files: &Files, sum: &str) -> String {
    let list: Vec<String> = files.iter().map(|(p, d)| format!("\"{p}\":\"{}\"", hex(d))).collect();
    format!("{{\"files\":{{{}}},\"package\":\"{sum}\"}}", list.join(","))
}

/// The toolchain's pin, from the file arroyo and rustup read it from.
fn channel(root: &Path) -> Res<String> {
    let p = root.join("rust-toolchain.toml");
    text(&p)?.lines().find_map(|l| value(l.trim(), "channel")).filter(|c| !c.is_empty()).map(String::from).ok_or(format!("{}: no channel", p.display()))
}

/// The source of the standard library of that channel, and how it was found.
struct Where {
    /// UNAOS_RUST_SRC: `library` itself, for a machine without rustup.
    given: Option<OsString>,
    rustup: Option<PathBuf>,
}

impl Where {
    fn here() -> Where {
        let set = |k| std::env::var_os(k).filter(|v| !v.is_empty());
        Where { given: set("UNAOS_RUST_SRC"), rustup: set("RUSTUP_HOME").map(PathBuf::from).or_else(|| std::env::home_dir().map(|h| h.join(".rustup"))) }
    }
    fn library(&self, channel: &str) -> Res<PathBuf> {
        let whole = |p: &Path| p.join("Cargo.lock").is_file() && p.join("vendor").is_dir();
        if let Some(g) = &self.given {
            let p = PathBuf::from(g);
            return if whole(&p) { Ok(p) } else { Err(format!("UNAOS_RUST_SRC={}: no Cargo.lock and vendor/ of the standard library there", p.display())) };
        }
        let all = self.rustup.as_deref().unwrap_or(Path::new("")).join("toolchains");
        let mut fit: Vec<PathBuf> = fs::read_dir(&all).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&format!("{channel}-")))).collect();
        fit.sort();
        let none = format!("no rust-src of the toolchain {channel} (rust-toolchain.toml) below {}; UNAOS_RUST_SRC can name its library folder", all.display());
        fit.iter().map(|t| t.join("lib/rustlib/src/rust/library")).find(|p| whole(p)).ok_or(none)
    }
}

/// What is asked of a run.
struct Ask<'a> {
    root: &'a Path,
    /// The root workspace too, for a host.
    all: bool,
    from: From,
    toolchain: Where,
    room: u64,
}

/// The pack, and what is said of it.
struct Pack {
    tar: Vec<u8>,
    channel: String,
    crates: BTreeMap<String, Crate>,
    files: usize,
}

fn gather(a: &Ask) -> Res<Pack> {
    let channel = channel(a.root)?;
    let library = a.toolchain.library(&channel)?;
    let mut locks = Vec::new();
    workspaces(a.root, "unaos", &mut locks)?;
    if a.all {
        locks.insert(0, "Cargo.lock".into());
    }
    let std_lock = text(&library.join("Cargo.lock"))?;
    let mut manifest = format!("unaos-vendor 1\nchannel {channel}\nstd {}\n", hex(std_lock.as_bytes()));
    let mut crates: BTreeMap<String, Crate> = BTreeMap::new();
    let mut take = |list: Vec<(String, String)>, of: &str, ours: bool| {
        for (key, checksum) in list {
            let c = crates.entry(key.clone()).or_insert(Crate { checksum: checksum.clone(), ours: false, std: false });
            if c.checksum != checksum {
                return Err(format!("{of}: {key} has another checksum than in the locks before it"));
            }
            c.ours |= ours;
            c.std |= !ours;
        }
        Ok(())
    };
    for l in &locks {
        let t = text(&a.root.join(l))?;
        take(packages(&t, l)?, l, true)?;
        manifest += &format!("lock {} {l}\n", hex(t.as_bytes()));
    }
    take(packages(&std_lock, "the standard library's lock")?, "the standard library's lock", false)?;
    // Ours come from where the caller says, those of std alone from rust-src.
    let std_from = From::Folder(library.join("vendor"));
    let source = |c: &Crate| if c.ours { &a.from } else { &std_from };
    let missing: Vec<&str> = crates.iter().filter(|(k, c)| there(source(c), k).is_none()).map(|(k, _)| k.as_str()).collect();
    if !missing.is_empty() {
        let place = match &a.from {
            From::Cache(_) => "cargo's cache".to_string(),
            From::Folder(d) => d.display().to_string(),
        };
        return Err(format!("{} of {} crates are not in {place} (or, std's own, in rust-src), and nothing is fetched here: {}", missing.len(), crates.len(), missing.join(", ")));
    }
    manifest += &format!("crates {}\n", crates.len());
    let t = |e: tar_core::Refusal| e.to_string();
    let mut w = tar_core::Writer::new(TIME, a.room);
    w.folder(HOME).map_err(t)?;
    w.file(&format!("{HOME}/config.toml"), CONFIG.as_bytes(), false, "").map_err(t)?;
    w.folder(&format!("{HOME}/vendor")).map_err(t)?;
    let mut n = 0;
    for (key, c) in &crates {
        let at = there(source(c), key).ok_or(format!("{key}: it went away"))?;
        let files = match source(c) {
            From::Cache(_) => from_archive(&at, key, &c.checksum, a.room)?,
            From::Folder(_) => from_folder(&at, key, &c.checksum)?,
        };
        if let Some(p) = files.keys().find(|p| p.contains(['"', '\\']) || p.chars().any(char::is_control)) {
            return Err(format!("{key}: {p:?} cannot stand in its {SUMS}"));
        }
        let list = write_sums(&files, &c.checksum);
        let top = format!("{HOME}/vendor/{key}");
        w.folder(&top).map_err(t)?;
        let mut folders = BTreeSet::new();
        for (p, d) in files.iter().map(|(p, d)| (p.as_str(), &d[..])).chain([(SUMS, list.as_bytes())]) {
            for (i, _) in p.match_indices('/') {
                if folders.insert(p[..i].to_string()) {
                    w.folder(&format!("{top}/{}", &p[..i])).map_err(t)?;
                }
            }
            w.file(&format!("{top}/{p}"), d, false, &hex(d)[..40]).map_err(t)?;
            n += 1;
        }
        let of = match (c.ours, c.std) {
            (true, true) => "both",
            (true, false) => "lock",
            _ => "std",
        };
        manifest += &format!("crate {key} {} {of}\n", c.checksum);
    }
    w.file(&format!("{HOME}/{MANIFEST}"), manifest.as_bytes(), false, "").map_err(t)?;
    Ok(Pack { tar: w.finish(), channel, crates, files: n })
}

/// Write the pair onto `dest`. An old pair goes first: a refusal must not leave another build's crates there.
fn pack(a: &Ask, dest: &Path) -> Res<String> {
    let (tgz, sha) = (dest.join("VENDOR.TGZ"), dest.join("VENDOR.SHA"));
    for old in [&tgz, &sha] {
        match fs::remove_file(old) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(io(old, e)),
            _ => {}
        }
    }
    let p = gather(a)?;
    let size = p.tar.len() as u64;
    let packed = tar_core::gzip(&p.tar, 9);
    if tar_core::gunzip(&packed, size).as_ref() != Ok(&p.tar) {
        return Err("VENDOR.TGZ reads back differently".into());
    }
    let std = p.crates.values().filter(|c| c.std).count();
    let digest = hex(&packed);
    fs::write(&tgz, &packed).map_err(|e| io(&tgz, e))?;
    fs::write(&sha, format!("{digest}  VENDOR.TGZ\nchannel  {}\ncrates   {} of them std {std}\n", p.channel, p.crates.len())).map_err(|e| io(&sha, e))?;
    Ok(format!("VENDOR.TGZ: {} crates, {std} of them std's of {}, {} files, sha256 {digest}\n  unpacked {size} bytes, {} left of {}; packed {}", p.crates.len(), p.channel, p.files, a.room - size, a.room, packed.len()))
}

/// The folders of cargo's cache.
fn cache() -> From {
    let home = std::env::var_os("CARGO_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| std::env::home_dir().map(|h| h.join(".cargo")));
    let mut v: Vec<PathBuf> = home.into_iter().flat_map(|h| fs::read_dir(h.join("registry/cache")).into_iter().flatten().flatten()).map(|e| e.path()).collect();
    v.sort();
    From::Cache(v)
}

/// `builder vendor-along <folder> [--root] [--from <vendor folder>]`: true if this was that command.
pub fn command() -> bool {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().map(String::as_str) != Some("vendor-along") {
        return false;
    }
    let (mut dest, mut from, mut all, mut rest) = (None, None, false, a[1..].iter());
    let mut known = true;
    while let Some(x) = rest.next() {
        match x.as_str() {
            "--root" => all = true,
            "--from" => from = rest.next().map(PathBuf::from),
            x if !x.starts_with('-') && dest.is_none() => dest = Some(PathBuf::from(x)),
            _ => known = false,
        }
    }
    let (Some(dest), true, false) = (dest, known, a.last().is_some_and(|x| x == "--from")) else {
        eprintln!("usage: builder vendor-along <folder> [--root] [--from <an unpacked pack's cargo-home/vendor>]");
        std::process::exit(2);
    };
    // The builder runs in unaos/builder, two below the source root.
    let ask = Ask { root: Path::new("../.."), all, from: from.map_or_else(cache, From::Folder), toolchain: Where::here(), room: ROOM };
    match pack(&ask, &dest) {
        Ok(said) => println!("{said}"),
        Err(e) => {
            eprintln!("vendor-along: {e}; no VENDOR.TGZ written");
            std::process::exit(1);
        }
    }
    true
}

#[cfg(test)]
#[path = "vendor_along_tests.rs"]
mod tests;
