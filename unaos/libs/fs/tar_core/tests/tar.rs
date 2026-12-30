// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SELFTAR (LEDGER SR2161). The writer against `git archive`, byte for byte, over every shape a member takes; the
//! reader against the writer and against damage; the gzip frame against the system's gzip.
#[path = "../../../test_fetch.rs"]
mod test_fetch;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use tar_core::{Kind, Refusal, Writer, gunzip, gzip, read};

const ROOM: u64 = 1 << 26;

fn scratch(tag: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("tar-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn git(dir: &Path, args: &[&str]) -> Vec<u8> {
    let o = Command::new("git")
        .args(args)
        .current_dir(dir)
        .envs([("GIT_CONFIG_NOSYSTEM", "1"), ("HOME", dir.to_str().unwrap()), ("TZ", "UTC")])
        .envs([("GIT_AUTHOR_NAME", "a"), ("GIT_AUTHOR_EMAIL", "a@b"), ("GIT_COMMITTER_NAME", "a"), ("GIT_COMMITTER_EMAIL", "a@b")])
        .envs([("GIT_AUTHOR_DATE", "1700000000 +0130"), ("GIT_COMMITTER_DATE", "1700000100 -0500")])
        .output()
        .expect("git");
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}

#[cfg(unix)]
#[test]
fn an_archive_is_git_archives_byte_for_byte() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let d = scratch("git");
    git(&d, &["init", "-q", "-b", "main"]);
    let put = |p: &str, b: &[u8]| {
        let f = d.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, b).unwrap();
    };
    let part = "p".repeat(49);
    put("a.txt", b"plain\n");
    put("empty", b"");
    put("block", &[7u8; 512]);
    put("run.sh", b"#!/bin/sh\n");
    std::fs::set_permissions(d.join("run.sh"), PermissionsExt::from_mode(0o755)).unwrap();
    put("a/b.txt", b"a. sorts before a/\n");
    put(&format!("{}/x", "n".repeat(98)), b"path of 100");
    put(&format!("{}/x", "m".repeat(99)), b"path of 101");
    put(&format!("{part}/{part}/{part}/short"), b"prefix");
    put(&format!("{part}/{}", "q".repeat(120)), b"the name does not fit: pax");
    put(&format!("{part}/{part}/{part}/{part}/{part}/far"), b"past 255: pax");
    put("caf\u{e9}/\u{4e00}", b"UTF-8");
    symlink("a.txt", d.join("link")).unwrap();
    symlink("t".repeat(100), d.join("link100")).unwrap();
    symlink("t".repeat(150), d.join("link150")).unwrap();
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-qm", "all shapes"]);

    let commit = String::from_utf8(git(&d, &["rev-parse", "HEAD"])).unwrap();
    let mut w = Writer::new(1_700_000_100, ROOM);
    w.comment(commit.trim()).unwrap();
    let list = git(&d, &["ls-tree", "-r", "-t", "-z", "HEAD"]);
    for l in list.split(|&b| b == 0).filter(|l| !l.is_empty()) {
        let (meta, path) = std::str::from_utf8(l).unwrap().split_once('\t').unwrap();
        let m: Vec<&str> = meta.split(' ').collect();
        match m[0] {
            "040000" => w.folder(path).unwrap(),
            "120000" => w.link(path, std::str::from_utf8(&git(&d, &["cat-file", "blob", m[2]])).unwrap(), m[2]).unwrap(),
            x => w.file(path, &std::fs::read(d.join(path)).unwrap(), x == "100755", m[2]).unwrap(),
        }
    }
    let ours = w.finish();
    let theirs = git(&d, &["archive", "--format=tar", "HEAD"]);
    if let Some(i) = ours.iter().zip(&theirs).position(|(a, b)| a != b) {
        let h = &theirs[i / 512 * 512..][..100];
        panic!("byte {i} (block {}, {:?}): ours {} git's {}", i % 512, String::from_utf8_lossy(h), ours[i], theirs[i]);
    }
    assert_eq!(ours.len(), theirs.len());

    // And git's own archive reads back whole.
    let a = read(&theirs).unwrap();
    assert_eq!(a.comment.as_deref(), Some(commit.trim()));
    let of = |p: &str| a.members.iter().find(|m| m.path == p).unwrap_or_else(|| panic!("{p}"));
    assert_eq!(of("link150").target.len(), 150);
    assert!(of("run.sh").executable && !of("a.txt").executable);
    assert_eq!(of(&format!("{part}/{}", "q".repeat(120))).data, b"the name does not fit: pax");
    assert_eq!(a.members.iter().filter(|m| m.kind == Kind::File).count(), 11);
    assert!(a.members.iter().all(|m| m.mtime == 1_700_000_100));
}

fn small() -> Vec<u8> {
    let mut w = Writer::new(5, ROOM);
    w.folder("d").unwrap();
    w.file("d/f", b"bytes", false, "").unwrap();
    w.finish()
}

#[test]
fn a_damaged_or_unsafe_archive_is_refused_by_name() {
    let good = small();
    assert_eq!(good.len(), 10_240);
    assert_eq!(read(&good).unwrap().members.len(), 2);
    let hurt = |f: &dyn Fn(&mut Vec<u8>)| {
        let mut b = good.clone();
        f(&mut b);
        read(&b).unwrap_err()
    };
    // A changed header; the same with its checksum made right again.
    let resum = |b: &mut Vec<u8>, at: usize| {
        let s: u64 = b[at..at + 512].iter().enumerate().map(|(i, &x)| if (148..156).contains(&i) { 32 } else { x as u64 }).sum();
        b[at + 148..at + 156].copy_from_slice(format!("{s:07o}\0").as_bytes());
    };
    assert_eq!(hurt(&|b| b[512] ^= 1), Refusal::BadHeader { at: 512 });
    assert_eq!(hurt(&|b| b.truncate(1024 + 3)), Refusal::Truncated);
    assert_eq!(hurt(&|b| b.truncate(1536)), Refusal::NoEnd);
    assert_eq!(hurt(&|b| b.truncate(2048)), Refusal::NoEnd);
    assert_eq!(hurt(&|b| b[9000] = 1), Refusal::NoEnd);
    assert_eq!(hurt(&|b| (b[512 + 156] = b'3', resum(b, 512)).1), Refusal::UnknownType(b'3'));
    assert_eq!(hurt(&|b| (b[512..515].copy_from_slice(b"../"), resum(b, 512)).1), Refusal::UnsafePath("../".into()));
    assert_eq!(hurt(&|b| (b[512 + 124..512 + 135].copy_from_slice(b"77777777777"), resum(b, 512)).1), Refusal::Truncated);

    let mut w = Writer::new(0, ROOM);
    for p in ["", "/etc/x", "a/../b", "..", "./a", "a//b", "a/", "a\\b", "a\0"] {
        assert_eq!(w.file(p, b"", false, ""), Err(Refusal::UnsafePath(p.into())), "{p:?}");
        assert!(w.link(p, "t", "").is_err() && w.folder(p).is_err(), "{p:?}");
    }
}

#[test]
fn the_room_is_kept_to_the_byte() {
    // Two blocks of members and the two of the end fill 10,240 bytes with a file of 17 blocks at most.
    let one = |len: usize, room| Writer::new(0, room).file("f", &vec![0; len], false, "");
    assert_eq!(one(17 * 512, 10_240), Ok(()));
    assert_eq!(one(17 * 512 + 1, 10_240), Err(Refusal::OverRoom { room: 10_240 }));
    assert_eq!(one(17 * 512 + 1, 20_480), Ok(()));
}

#[test]
fn gzip_is_the_same_bytes_every_time_and_reads_back() {
    let tar = small();
    let z = gzip(&tar, 9);
    assert_eq!(z[..10], [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 2, 255]);
    assert_eq!(z, gzip(&tar, 9));
    assert_eq!(gunzip(&z, tar.len() as u64).unwrap(), tar);
    assert_eq!(gunzip(&z, tar.len() as u64 - 1), Err(Refusal::OverRoom { room: tar.len() as u64 - 1 }));
    let mut bad = z.clone();
    let n = bad.len();
    bad[n - 6] ^= 1; // the CRC-32
    assert_eq!(gunzip(&bad, ROOM), Err(Refusal::BadGzip));
    assert_eq!(gunzip(&z[..n - 1], ROOM), Err(Refusal::BadGzip));
}

#[test]
fn the_systems_gzip_and_tar_read_ours() {
    if !Command::new("tar").arg("--version").output().is_ok_and(|o| o.status.success()) {
        return test_fetch::skipped("no tar here");
    }
    let d = scratch("system");
    std::fs::write(d.join("t.tgz"), gzip(&small(), 9)).unwrap();
    let o = Command::new("tar").args(["-xzf", "t.tgz"]).current_dir(&d).stderr(Stdio::inherit()).status().unwrap();
    assert!(o.success());
    assert_eq!(std::fs::read(d.join("d/f")).unwrap(), b"bytes");
}
