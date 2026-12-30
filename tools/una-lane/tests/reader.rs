// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The reader over this tree's linuxabi, and over changed copies of it.

use std::path::{Path, PathBuf};
use una_lane::names;
use una_lane::read::{Kind, table};

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn crates() -> PathBuf {
    manifest().join("../../unaos/crates").canonicalize().unwrap()
}

fn hand() -> String {
    std::fs::read_to_string(manifest().join("hand.tsv")).unwrap()
}

const ABI: &str = "kernel/src/arch/x86_64/linuxabi";

/// A copy of all the reader reads, with `(file, from, to)` replaced in it.
fn changed(name: &str, edits: &[(&str, &str, &str)]) -> PathBuf {
    let to = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("reader-{name}"));
    let _ = std::fs::remove_dir_all(&to);
    let mut files: Vec<String> = std::fs::read_dir(crates().join(ABI)).unwrap().flatten().map(|e| format!("{ABI}/{}", e.file_name().to_string_lossy())).collect();
    files.extend(["kernel/src/shell.rs", "kernel/src/fs/vfs.rs", "kernel/src/fs/bootdisk.rs", "una-abi/src/lib.rs"].map(String::from));
    for f in files {
        let mut b = std::fs::read_to_string(crates().join(&f)).unwrap();
        for (_, from, with) in edits.iter().filter(|e| f == format!("{ABI}/{}", e.0)) {
            assert!(b.contains(from), "{f} has no {from:?}: this test's edit is stale");
            b = b.replacen(from, with, 1);
        }
        let p = to.join(&f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b).unwrap();
    }
    to.join(ABI)
}

#[test]
fn the_tree_is_understood_whole() {
    let t = table(&crates().join(ABI), &hand()).unwrap_or_else(|p| panic!("{} places:\n{}", p.len(), p.join("\n")));
    assert!(t.acts.len() > 100, "{}", t.acts.len());
    // figures a person can read in the source
    assert_eq!((t.limits.fds, t.limits.rw_clamp, t.limits.window_hi), (256, 1 << 20, 64 << 20));
    assert_eq!(t.sub_default[&16].0, -25);
    assert_eq!(t.sub_default[&72].0, -22);
    assert_eq!(t.uname[0], "Linux");
    assert_eq!(t.special, ["/proc/self/exe"]);
    assert_eq!(t.acts[&24].kind, Kind::Const(0));
    assert!(!t.acts.contains_key(&334), "rseq has an arm that says ENOSYS");
    for (n, e) in &t.acts {
        assert!(*n < 1000 && e.cite.contains(".rs:"), "{n} {e:?}");
    }
    for r in &t.hand {
        let (f, l) = r.cite.rsplit_once(':').unwrap();
        let p = if let Some(o) = f.strip_prefix('^') { crates().join("kernel/src").join(o) } else { crates().join(ABI).join(f) };
        let body = std::fs::read_to_string(p).unwrap();
        let line = body.lines().nth(l.parse::<usize>().unwrap() - 1).unwrap();
        if r.func != "arm" {
            assert!(line.contains(&format!("fn {}", r.func.split('#').next().unwrap())), "{}: {line}", r.cite);
        }
    }
}

/// Every answer that is not Linux's rests on the source: a shape has a line, and a shape's line says so.
#[test]
fn every_shape_is_cited() {
    let t = table(&crates().join(ABI), &hand()).unwrap();
    for (n, e) in &t.acts {
        if let Kind::Shape(s) = &e.kind {
            assert!(!e.note.is_empty(), "{n} {s}");
        }
    }
    let marked: Vec<_> = t.hand.iter().filter(|r| r.basis == "inferred").map(|r| r.keys.as_str()).collect();
    assert_eq!(marked, ["mounts"], "a line is marked as inferred or not, on purpose");
}

#[test]
fn comments_and_moved_lines_do_not_count() {
    let d = changed("comment", &[("sys.rs", "fn do_read(", "// a new remark\n\n\nfn do_read("), ("sys.rs", "let nb = d.nonblock();", "let nb = d.nonblock(); // said again")]);
    let a = table(&crates().join(ABI), &hand()).unwrap();
    let b = table(&d, &hand()).unwrap_or_else(|p| panic!("{}", p.join("\n")));
    assert_eq!(a.acts.len(), b.acts.len());
}

#[test]
fn a_changed_constant_is_simply_read() {
    let d = changed("const", &[("thread.rs", "MAX_THREADS: usize = 12", "MAX_THREADS: usize = 64")]);
    assert_eq!(table(&d, &hand()).unwrap().limits.threads, 64);
}

/// Three things the lane does not know, in one copy: all three are named at once, and nothing else.
#[test]
fn all_that_is_not_understood_is_named_at_once() {
    let d = changed("three", &[
        ("sys3.rs", "332 => statx(p, a),", "332 => statx(p, a),\n        137 => statfs(p, a),"),
        ("sys.rs", "2 => fsize(path) as i64,", "2 => fsize(path) as i64 + 1,"),
        ("sys.rs", "        _ => -EINVAL,\n    }\n}\n\n/// poll revents", "        6 => do_lock(p, fd, arg),\n        _ => -EINVAL,\n    }\n}\n\n/// poll revents"),
    ]);
    let p = table(&d, &hand()).unwrap_err();
    let has = |w: &[&str]| p.iter().any(|l| w.iter().all(|w| l.contains(w)));
    assert!(has(&["sys3.rs:", "call 137 (statfs)"]), "{p:#?}");
    assert!(has(&["fn do_lseek changed", "`8`"]), "{p:#?}");
    assert!(has(&["fcntl", "0x6"]), "{p:#?}");
    // the function that holds the new fcntl arm has changed too, for each line that rests on it
    assert_eq!(p.len(), 5, "{p:#?}");
    // and the binary says the same, with its own exit code
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_una-lane")).args(["table", "--linuxabi"]).arg(&d).output().unwrap();
    assert_eq!(o.status.code(), Some(3));
    let s = String::from_utf8_lossy(&o.stderr);
    assert!(s.contains("holds 5 things") && p.iter().all(|l| s.contains(l.as_str())), "{s}");
    // one pass over hand.tsv cures it
    let mut h = hand();
    for l in &p {
        if let Some((a, b)) = l.split_once('(').and_then(|x| x.1.split_once(')')).and_then(|x| x.0.split_once(" -> ")) {
            h = h.replace(a, b);
        }
    }
    h.push_str("72/6\tlinux\tsys.rs:1\tdo_fcntl\tSAME\t-\tlocks\n137\tlinux\tsys3.rs:1\tstatx\tSTATX\t-\tstatfs\n");
    let of = |k: &str| h.lines().find(|l| l.starts_with(k)).unwrap().split('\t').nth(4).unwrap().to_string();
    let h = h.replace("SAME", &of("72\t")).replace("STATX", &of("332\t"));
    let t = table(&d, &h).unwrap_or_else(|p| panic!("{}", p.join("\n")));
    assert_eq!(t.acts[&137].kind, Kind::Linux);
    assert_eq!(t.sub[&(72, 6)].kind, Kind::Linux);
}

#[test]
fn a_shape_the_reader_cannot_follow_is_named() {
    let d = changed("arm", &[("sys.rs", "24 => 0, // sched_yield", "n if n == 24 => 0,"), ("fd.rs", "/// A fresh pipe:", "pub const RANDOM: &str = \"/dev/urandom\";\n/// A fresh pipe:")]);
    let p = table(&d, &hand()).unwrap_err();
    assert!(p.iter().any(|l| l.contains("an arm of the syscall table the reader does not know: `n if n == 24")), "{p:#?}");
    assert!(p.iter().any(|l| l.contains("/dev/urandom")), "{p:#?}");
}

#[test]
fn names_are_in_order() {
    assert_eq!((names::name(0), names::name(332), names::name(435), names::name(999)), ("read", "statx", "clone3", "?"));
    assert!((0..=names::LAST).filter(|n| names::name(*n) != "?").count() > 370);
}
