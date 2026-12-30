// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFVENDOR (LEDGER SR2193): the pack on a small tree of its own, then on this one, against cargo's own word.
use super::*;
use std::process::Command;

fn put(f: PathBuf, data: impl AsRef<[u8]>) {
    fs::create_dir_all(f.parent().unwrap()).unwrap();
    fs::write(f, data).unwrap();
}

/// A crate's archive with these files (paths from the archive's top), and its checksum.
fn archive(files: &[(&str, &str)]) -> (Vec<u8>, String) {
    let mut w = tar_core::Writer::new(1, 1 << 20);
    files.iter().for_each(|(p, d)| w.file(p, d.as_bytes(), false, "id").unwrap());
    let gz = tar_core::gzip(&w.finish(), 6);
    let sum = hex(&gz);
    (gz, sum)
}

fn lock(crates: &[(&str, &str, &str)]) -> String {
    let own = "version = 4\n\n[[package]]\nname = \"own\"\nversion = \"0.1.0\"\n".to_string();
    crates.iter().fold(own, |l, (n, v, sum)| format!("{l}\n[[package]]\nname = \"{n}\"\nversion = \"{v}\"\nsource = \"{REGISTRY}\"\nchecksum = \"{sum}\"\n"))
}

const CARGO_ONE: &str = "[package]\nname = \"one\"\nversion = \"1.0.0\"\nedition = \"2021\"\n";
const CARGO_TWO: &str = "[package]\nname = \"two\"\nversion = \"2.0.0-a.1+b\"\nedition = \"2021\"\n";

/// A tree that needs `one` in unaos/ and `two` in a program's workspace, cargo's cache, and two toolchains whose std needs
/// `one` and a crate of its own.
struct Small {
    dir: PathBuf,
    one: String,
    two: String,
}

impl Small {
    fn new(tag: &str) -> Small {
        let d = std::env::temp_dir().join(format!("vendor-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let (one_gz, one) = archive(&[("one-1.0.0/Cargo.toml", CARGO_ONE), ("one-1.0.0/src/lib.rs", "pub const N: u32 = 7;\n"), ("one-1.0.0/src/deep/er/x", "x"), ("one-1.0.0/run.sh", "")]);
        let (two_gz, two) = archive(&[("two-2.0.0-a.1+b/Cargo.toml", CARGO_TWO), ("two-2.0.0-a.1+b/src/lib.rs", "")]);
        put(d.join("home/registry/cache/index/one-1.0.0.crate"), one_gz);
        put(d.join("home/registry/cache/other/two-2.0.0-a.1+b.crate"), two_gz);
        put(d.join("tree/rust-toolchain.toml"), "# the pin\n[toolchain]\nchannel = \"nightly-2001-01-01\"\n");
        put(d.join("tree/Cargo.toml"), "[workspace]\n");
        put(d.join("tree/Cargo.lock"), lock(&[("three", "3.0.0", &"3".repeat(64))]));
        put(d.join("tree/unaos/Cargo.toml"), "[workspace] # with a word\nmembers = [\"builder\"]\n");
        put(d.join("tree/unaos/Cargo.lock"), lock(&[("one", "1.0.0", &one)]));
        // A member has no lock that is read, and a build's output is no source.
        put(d.join("tree/unaos/builder/Cargo.toml"), "[package]\nname = \"own\"\n");
        put(d.join("tree/unaos/builder/Cargo.lock"), "not read");
        put(d.join("tree/unaos/target/package/Cargo.toml"), "[workspace]\n");
        put(d.join("tree/unaos/crates/user-x/Cargo.toml"), "[workspace]\n[package]\nname = \"own\"\n");
        put(d.join("tree/unaos/crates/user-x/Cargo.lock"), lock(&[("two", "2.0.0-a.1+b", &two)]));
        for day in ["nightly-2001-01-01", "nightly-2001-01-02"] {
            let lib = d.join(format!("rustup/toolchains/{day}-host/lib/rustlib/src/rust/library"));
            let own: Files = [("src/lib.rs".to_string(), day.as_bytes().to_vec()), (".github/x".to_string(), b"kept".to_vec())].into();
            let sum = "a".repeat(64);
            for (p, data) in &own {
                put(lib.join("vendor/stdown-0.1.0").join(p), data);
            }
            put(lib.join("vendor/stdown-0.1.0").join(SUMS), write_sums(&own, &sum));
            put(lib.join("Cargo.lock"), lock(&[("stdown", "0.1.0", &sum), ("one", "1.0.0", &one)]));
        }
        Small { dir: d, one, two }
    }
    fn at(&self, p: &str) -> PathBuf {
        self.dir.join(p)
    }
    fn cache(&self) -> From {
        From::Cache(vec![self.at("home/registry/cache/index"), self.at("home/registry/cache/other")])
    }
    fn gather(&self, from: From) -> Res<Pack> {
        let root = self.at("tree");
        gather(&Ask { root: &root, all: false, from, toolchain: Where { given: None, rustup: Some(self.at("rustup")) }, room: 1 << 20 })
    }
    fn refused(&self, from: From) -> String {
        self.gather(from).map(|_| ()).expect_err("packed")
    }
    /// The pack unpacked into `to`.
    fn unpack(&self, tar: &[u8], to: &str) -> PathBuf {
        unpack(tar, &self.at(to));
        self.at(to).join("cargo-home/vendor")
    }
}

impl Drop for Small {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn unpack(tar: &[u8], to: &Path) {
    for m in tar_core::read(tar).unwrap().members {
        match m.kind {
            tar_core::Kind::Folder => fs::create_dir_all(to.join(&m.path)).unwrap(),
            tar_core::Kind::File => fs::write(to.join(&m.path), m.data).unwrap(),
            tar_core::Kind::Link => panic!("{}: a link", m.path),
        }
    }
}

fn manifest(p: &Pack) -> String {
    let a = tar_core::read(&p.tar).unwrap();
    String::from_utf8(a.members.last().filter(|m| m.path.ends_with(MANIFEST)).unwrap().data.to_vec()).unwrap()
}

#[test]
fn the_pack_is_the_locks_and_comes_again_from_itself() {
    let s = Small::new("same");
    let p = s.gather(s.cache()).unwrap();
    assert!(p.tar == s.gather(s.cache()).unwrap().tar, "packed twice, two packs");
    let m = manifest(&p);
    let lines: Vec<&str> = m.lines().filter(|l| l.starts_with("crate ")).collect();
    assert_eq!(lines, [format!("crate one-1.0.0 {} both", s.one), format!("crate stdown-0.1.0 {} std", "a".repeat(64)), format!("crate two-2.0.0-a.1+b {} lock", s.two)]);
    assert!(m.starts_with("unaos-vendor 1\nchannel nightly-2001-01-01\nstd ") && m.contains(" unaos/Cargo.lock\n") && m.contains(" unaos/crates/user-x/Cargo.lock\n"), "{m}");
    assert_eq!(m.lines().filter(|l| l.starts_with("lock ")).count(), 2, "{m}");

    let vendor = s.unpack(&p.tar, "out");
    assert_eq!(fs::read_to_string(vendor.join("stdown-0.1.0/.github/x")).unwrap(), "kept");
    let again = s.gather(From::Folder(vendor)).unwrap();
    assert!(again.tar == p.tar, "packed from the pack, another pack");

    // Written, read back, and said. The next refusal leaves neither.
    let root = s.at("tree");
    let ask = |room, from| Ask { root: &root, all: false, from, toolchain: Where { given: None, rustup: Some(s.at("rustup")) }, room };
    let size = p.tar.len() as u64;
    let said = pack(&ask(size + 5, s.cache()), &s.dir).unwrap();
    assert!(said.contains(&format!("3 crates, 2 of them std's of nightly-2001-01-01")) && said.contains(&format!("unpacked {size} bytes, 5 left of")), "{said}");
    let gz = fs::read(s.at("VENDOR.TGZ")).unwrap();
    assert!(tar_core::gunzip(&gz, size).unwrap() == p.tar);
    assert!(fs::read_to_string(s.at("VENDOR.SHA")).unwrap().starts_with(&format!("{}  VENDOR.TGZ\nchannel  nightly-2001-01-01\n", hex(&gz))));
    let e = pack(&ask(size - 1, s.cache()), &s.dir).unwrap_err();
    assert!(e.contains("room") && !s.at("VENDOR.TGZ").exists() && !s.at("VENDOR.SHA").exists(), "{e}");
}

#[test]
fn a_small_crate_builds_from_the_pack_alone() {
    let s = Small::new("build");
    s.unpack(&s.gather(s.cache()).unwrap().tar, "out");
    put(s.at("app/Cargo.toml"), "[workspace]\n[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\none = \"1\"\n");
    put(s.at("app/Cargo.lock"), format!("version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\ndependencies = [\n \"one\",\n]\n\n[[package]]\nname = \"one\"\nversion = \"1.0.0\"\nsource = \"{REGISTRY}\"\nchecksum = \"{}\"\n", s.one));
    put(s.at("app/src/main.rs"), "fn main() { println!(\"{}\", one::N * 6); }\n");
    let cargo = || {
        let o = Command::new(env!("CARGO")).args(["run", "-q", "--offline", "--locked"]).current_dir(s.at("app")).env("CARGO_HOME", s.at("out/cargo-home")).env("CARGO_TARGET_DIR", s.at("app/target")).output().unwrap();
        (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
    };
    let (ok, said) = cargo();
    assert!(ok && said.trim() == "42", "{said}");
    // The list is one cargo believes: a changed file stops it.
    put(s.at("out/cargo-home/vendor/one-1.0.0/src/lib.rs"), "pub const N: u32 = 8;\n");
    fs::remove_dir_all(s.at("app/target")).unwrap();
    let (ok, said) = cargo();
    assert!(!ok && said.contains("checksum"), "{said}");
}

#[test]
fn what_cannot_be_packed_is_named() {
    let s = Small::new("refused");
    let tar = s.gather(s.cache()).unwrap().tar;
    let tree = |p: &str| s.at("tree").join(p);

    // The archives: all that are missing at once, another's bytes, a file outside, a link, a file twice, the list itself.
    let (one, two) = (s.at("home/registry/cache/index/one-1.0.0.crate"), s.at("home/registry/cache/other/two-2.0.0-a.1+b.crate"));
    let good = fs::read(&one).unwrap();
    fs::rename(&two, s.at("two")).unwrap();
    fs::remove_file(&one).unwrap();
    let e = s.refused(s.cache());
    assert!(e.starts_with("2 of 3 crates are not in cargo's cache") && e.ends_with("nothing is fetched here: one-1.0.0, two-2.0.0-a.1+b"), "{e}");
    fs::rename(s.at("two"), &two).unwrap();
    let mut other = good.clone();
    *other.last_mut().unwrap() ^= 1;
    put(one.clone(), &other);
    let e = s.refused(s.cache());
    assert!(e.contains("one-1.0.0: ") && e.contains("not the archive the lock names"), "{e}");
    let std_lock = |sum: &str| lock(&[("stdown", "0.1.0", &"a".repeat(64)), ("one", "1.0.0", sum)]);
    let lib = "rustup/toolchains/nightly-2001-01-01-host/lib/rustlib/src/rust/library";
    let mut put_one = |gz: &[u8]| {
        put(one.clone(), gz);
        put(tree("unaos/Cargo.lock"), lock(&[("one", "1.0.0", &hex(gz))]));
        put(s.at(lib).join("Cargo.lock"), std_lock(&hex(gz)));
    };
    for (files, why) in [
        (vec![("one-1.0.1/x", "")], "outside the crate's folder"),
        (vec![("one-1.0.0", "")], "outside the crate's folder"),
        (vec![("one-1.0.0/x", "1"), ("one-1.0.0/x", "2")], "x twice"),
        (vec![("one-1.0.0/.cargo-checksum.json", "{}")], "twice"),
        (vec![("one-1.0.0/a\"b", "")], "cannot stand in"),
    ] {
        put_one(&archive(&files).0);
        let e = s.refused(s.cache());
        assert!(e.contains("one-1.0.0") && e.contains(why), "{why}: {e}");
    }
    let mut w = tar_core::Writer::new(1, 1 << 20);
    w.link("one-1.0.0/l", "/etc/passwd", "").unwrap();
    put_one(&tar_core::gzip(&w.finish(), 6));
    assert!(s.refused(s.cache()).contains("l is a link"));
    put_one(b"no archive");
    assert!(s.refused(s.cache()).contains("one-1.0.0: the gzip stream is damaged"));
    put_one(&good);
    assert!(s.gather(s.cache()).unwrap().tar == tar);

    // The locks.
    let own = "[[package]]\nname = \"g\"\nversion = \"1.0.0\"\n";
    for (l, why) in [
        (format!("{own}source = \"git+https://example.invalid/g#1\"\n"), "only crates.io can be packed"),
        (format!("{own}source = \"{REGISTRY}\"\n"), "no checksum"),
        (format!("{own}source = \"{REGISTRY}\"\nchecksum = \"12\"\n"), "no checksum"),
        ("[[package]]\nname = \"g\"\n".into(), "without a name or a version"),
        (lock(&[("../g", "1", &s.one)]), "no name of a folder"),
        (lock(&[("one", "1.0.0", &s.two)]), "one-1.0.0 has another checksum"),
    ] {
        put(tree("unaos/crates/user-x/Cargo.lock"), l);
        let e = s.refused(s.cache());
        assert!(e.contains("unaos/crates/user-x/Cargo.lock") && e.contains(why), "{why}: {e}");
    }
    put(tree("unaos/crates/user-x/Cargo.lock"), lock(&[("two", "2.0.0-a.1+b", &s.two)]));

    // A workspace that is new is covered, or its lack of a lock is named.
    put(tree("unaos/new/deep/Cargo.toml"), "[workspace]\n");
    let e = s.refused(s.cache());
    assert!(e.contains("unaos/new/deep: a workspace without a Cargo.lock"), "{e}");
    put(tree("unaos/new/deep/Cargo.lock"), lock(&[("four", "4.0.0", &s.one)]));
    assert!(s.refused(s.cache()).ends_with(": four-4.0.0"));
    fs::remove_dir_all(tree("unaos/new")).unwrap();

    // The root's crates only when asked for.
    let root = s.at("tree");
    let e = gather(&Ask { root: &root, all: true, from: s.cache(), toolchain: Where { given: None, rustup: Some(s.at("rustup")) }, room: 1 << 20 }).map(|_| ()).unwrap_err();
    assert!(e.ends_with(": three-3.0.0"), "{e}");

    // A pack that was touched.
    let v = s.unpack(&tar, "out");
    let from = || From::Folder(v.clone());
    let lib_rs = v.join("one-1.0.0/src/lib.rs");
    let was = fs::read(&lib_rs).unwrap();
    put(lib_rs.clone(), "changed");
    assert!(s.refused(from()).ends_with("one-1.0.0: src/lib.rs was changed"));
    fs::remove_file(&lib_rs).unwrap();
    assert!(s.refused(from()).ends_with("one-1.0.0: src/lib.rs is missing"));
    put(lib_rs.clone(), &was);
    put(v.join("one-1.0.0/src/more.rs"), "");
    assert!(s.refused(from()).contains("one-1.0.0: src/more.rs is a file its .cargo-checksum.json does not name"));
    fs::remove_file(v.join("one-1.0.0/src/more.rs")).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("lib.rs", v.join("one-1.0.0/src/l")).unwrap();
        assert!(s.refused(from()).contains("neither a file nor a folder"));
        fs::remove_file(v.join("one-1.0.0/src/l")).unwrap();
    }
    let list = v.join("one-1.0.0").join(SUMS);
    let was = fs::read_to_string(&list).unwrap();
    put(list.clone(), was.replace(&s.one, &s.two));
    assert!(s.refused(from()).contains("another package than the lock's"));
    put(list.clone(), &was[1..]);
    assert!(s.refused(from()).contains("does not parse"));
    fs::remove_file(&list).unwrap();
    assert!(s.refused(from()).contains("no .cargo-checksum.json"));
    fs::remove_dir_all(v.join("one-1.0.0")).unwrap();
    let e = s.refused(from());
    assert!(e.starts_with("1 of 3 crates are not in ") && e.ends_with(": one-1.0.0"), "{e}");
}

/// The toolchain is the pin's and no other: the pack moves with it, and a pin that has no rust-src is refused by its name.
#[test]
fn the_pack_follows_the_pin() {
    let s = Small::new("pin");
    let pin = |c: &str| put(s.at("tree/rust-toolchain.toml"), format!("[toolchain]\nchannel = \"{c}\"\n"));
    let first = s.gather(s.cache()).unwrap();
    pin("nightly-2001-01-02");
    let next = s.gather(s.cache()).unwrap();
    assert!(next.channel == "nightly-2001-01-02" && manifest(&next).contains("channel nightly-2001-01-02\n") && next.tar != first.tar);
    let v = s.unpack(&next.tar, "next");
    assert_eq!(fs::read_to_string(v.join("stdown-0.1.0/src/lib.rs")).unwrap(), "nightly-2001-01-02");
    // The day of another toolchain is not a near miss.
    for c in ["nightly-2001-01-03", "nightly-2001-01-0"] {
        pin(c);
        let e = s.refused(s.cache());
        assert!(e.contains(&format!("no rust-src of the toolchain {c} (rust-toolchain.toml) below ")) && e.contains("rustup/toolchains"), "{e}");
    }
    put(s.at("tree/rust-toolchain.toml"), "[toolchain]\n");
    assert!(s.refused(s.cache()).contains("no channel"));
    fs::remove_file(s.at("tree/rust-toolchain.toml")).unwrap();
    assert!(s.refused(s.cache()).contains("rust-toolchain.toml"));
    // Named by hand, for a machine without rustup.
    let lib = s.at("rustup/toolchains/nightly-2001-01-02-host/lib/rustlib/src/rust/library");
    let given = |p: &Path| Where { given: Some(p.into()), rustup: None }.library("any");
    assert_eq!(given(&lib).unwrap(), lib);
    assert!(given(&s.at("tree")).unwrap_err().contains("UNAOS_RUST_SRC="));
}

#[test]
fn a_list_is_read_as_written_or_not_at_all() {
    let h = "0".repeat(64);
    let files: Files = [("a b".to_string(), vec![1]), ("src/ü.rs".to_string(), vec![])].into();
    let (read, package) = sums(&write_sums(&files, &h)).unwrap();
    assert!(package == h && read.len() == 2 && files.iter().all(|(p, d)| read[p] == hex(d)));
    assert_eq!(sums("{\"$comment\":\"a \\\"b\\\" \\/\", \"files\" : { } ,\n\"package\":\"x\"}"), Some((BTreeMap::new(), "x".into())));
    let bad = ["", "{}", "[]", "{\"files\":{}}", "{\"package\":\"x\",\"package\":\"x\"}", "{\"files\":{\"a\":1},\"package\":\"x\"}", "{\"files\":{\"a\":\"1\",\"a\":\"2\"},\"package\":\"x\"}", "{\"files\":{},\"package\":\"x\"} x", "{\"files\":{\"a\\u0041\":\"1\"},\"package\":\"x\"}", "{\"package\":\"x", "{\"package\":\"x\",}"];
    for b in bad {
        assert_eq!(sums(b), None, "{b}");
    }
}

/// This tree: cargo's own word on which workspace each crate below unaos/ belongs to, and `cargo vendor`'s on their files.
#[test]
fn this_repository_as_cargo_sees_it() {
    let root = fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    let mut locks = Vec::new();
    workspaces(&root, "unaos", &mut locks).unwrap();
    // Every crate the tree builds for the machine, those of unaos/libs that are the root's aside.
    let mut crates = vec![root.join("unaos/Cargo.toml"), root.join("unaos/builder/Cargo.toml")];
    crates.extend(fs::read_dir(root.join("unaos/crates")).unwrap().map(|e| e.unwrap().path().join("Cargo.toml")).filter(|p| p.is_file()));
    assert!(crates.len() > 20);
    for c in &crates {
        let o = Command::new(env!("CARGO")).args(["locate-project", "--workspace", "--message-format", "plain", "--offline", "--manifest-path"]).arg(c).output().unwrap();
        let ws = PathBuf::from(String::from_utf8(o.stdout).unwrap().trim());
        let of = ws.parent().unwrap().strip_prefix(&root).unwrap().join("Cargo.lock");
        assert!(locks.iter().any(|l| Path::new(l) == of), "{}: cargo opens {}, which is not packed", c.display(), of.display());
    }

    let ask = Ask { root: &root, all: false, from: cache(), toolchain: Where::here(), room: ROOM };
    let p = match gather(&ask) {
        Ok(p) => p,
        Err(e) if e.contains("nothing is fetched here") || e.contains("no rust-src") => return crate::test_fetch::skipped(&e),
        Err(e) => panic!("{e}"),
    };
    let d = std::env::temp_dir().join(format!("vendor-cargo-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    let mut c = Command::new(env!("CARGO"));
    c.args(["vendor", "--offline", "--locked", "--versioned-dirs", "-q", "--manifest-path"]).arg(root.join(&locks[0]).with_file_name("Cargo.toml"));
    for l in &locks[1..] {
        c.arg("-s").arg(root.join(l).with_file_name("Cargo.toml"));
    }
    let o = c.arg(d.join("theirs")).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    unpack(&p.tar, &d.join("ours"));
    let ours = d.join("ours/cargo-home/vendor");
    let (mut files, mut left) = (0, Vec::new());
    let mut theirs: Vec<String> = fs::read_dir(d.join("theirs")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    theirs.sort();
    assert_eq!(theirs, p.crates.iter().filter(|(_, c)| c.ours).map(|(k, _)| k.clone()).collect::<Vec<_>>());
    for (k, c) in p.crates.iter().filter(|(_, c)| c.ours) {
        // Each held to its own list, so equal lists are equal files.
        let (a, b) = (from_folder(&d.join("theirs").join(k), k, &c.checksum).unwrap(), from_folder(&ours.join(k), k, &c.checksum).unwrap());
        for (f, data) in &a {
            assert!(b.get(f) == Some(data), "{k}/{f}");
        }
        files += a.len();
        left.extend(b.keys().filter(|f| !a.contains_key(*f)).map(|f| format!("{k}/{f}")));
    }
    let _ = fs::remove_dir_all(&d);
    println!("{} crates of ours, {files} files as cargo vendor writes them; it leaves out {}: {}", theirs.len(), left.len(), left.join(" "));
    let names = [".gitignore", ".gitattributes", ".cargo_vcs_info.json", ".cargo-ok"];
    assert!(left.iter().all(|f| names.contains(&f.rsplit('/').next().unwrap())), "{left:?}");
}
