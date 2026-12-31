// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFTAR-GNU (LEDGER SR2192): the archives cargo writes. What is wrong with one is a refusal by name and never a panic;
// what is right is read as Python's tarfile reads it.
use std::path::PathBuf;
use std::process::Command;

use tar_core::{Kind, LONG_NAME, Refusal, gunzip, read};

#[path = "../../../test_fetch.rs"]
mod test_fetch;

/// A GNU header and its data, padded.
fn member(kind: u8, name: &[u8], data: &[u8]) -> Vec<u8> {
    let mut h = vec![0u8; 512];
    h[..name.len()].copy_from_slice(name);
    h[100..108].copy_from_slice(b"0000755\0");
    h[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
    h[136..148].copy_from_slice(b"10445403000\0");
    h[156] = kind;
    h[257..265].copy_from_slice(b"ustar  \0");
    sum(&mut h);
    h.extend_from_slice(data);
    h.resize(h.len().next_multiple_of(512), 0);
    h
}

fn sum(h: &mut [u8]) {
    h[148..156].fill(b' ');
    let s: u32 = h[..512].iter().map(|&b| b as u32).sum();
    h[148..156].copy_from_slice(format!("{s:06o}\0 ").as_bytes());
}

fn archive(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut b = parts.concat();
    b.resize(b.len() + 1024, 0);
    b
}

fn long(name: &str) -> Vec<u8> {
    member(b'L', b"././@LongLink", format!("{name}\0").as_bytes())
}

#[test]
fn a_long_name_is_its_members() {
    let deep = format!("a-1.0/{}/lib.rs", "d".repeat(150));
    let mut odd = member(b'0', b"a-1.0/gnu", b"2");
    odd[345..357].copy_from_slice(b"15000000000\0"); // GNU's access time stands where POSIX has a prefix
    sum(&mut odd);
    let b = archive(&[member(b'0', b"a-1.0/Cargo.toml", b"x"), long(&deep), member(b'0', &deep.as_bytes()[..100], b"yz"), odd]);
    let a = read(&b).unwrap();
    let got: Vec<_> = a.members.iter().map(|m| (m.path.as_str(), m.data, m.kind, m.executable)).collect();
    assert_eq!(got, [("a-1.0/Cargo.toml", &b"x"[..], Kind::File, true), (&deep, b"yz", Kind::File, true), ("a-1.0/gnu", b"2", Kind::File, true)]);
    let most = format!("a/{}", "n".repeat(LONG_NAME - 2));
    assert_eq!(read(&archive(&[long(&most), member(b'0', b"cut", b"")])).unwrap().members[0].path, most);
}

#[test]
fn what_is_wrong_is_refused_by_name() {
    let file = || member(b'0', b"a/f", b"data");
    let refused = |parts: &[Vec<u8>]| read(&archive(parts)).unwrap_err();
    let lone = Refusal::BadLongName { at: 0 };
    for (name, bad) in [("", true), ("a\0b", true), (&*"n".repeat(LONG_NAME + 1), true), ("a/ok", false)] {
        assert_eq!(read(&archive(&[long(name), file()])).err(), bad.then(|| lone.clone()), "{:?}", &name[..name.len().min(9)]);
    }
    assert_eq!(refused(&[member(b'L', b"l", b"a/no-nul"), file()]), lone);
    assert_eq!(refused(&[member(b'L', b"l", b"a/\xff\xfe\0"), file()]), lone);
    // Followed by nothing, by another long name, by what is no member.
    assert_eq!(refused(&[long("a/b")]), lone);
    assert_eq!(refused(&[long("a/b"), long("a/c"), file()]), lone);
    for t in *b"xgLKSV" {
        assert_eq!(refused(&[long("a/b"), member(t, b"a/f", b"")]), lone, "{}", t as char);
    }
    assert_eq!(read(&long("a/b")), Err(lone.clone()), "cut off after the long name");
    assert_eq!(read(&[long("a/b"), file()[..100].to_vec()].concat()), Err(lone.clone()));
    // Names that leave the folder, short and long.
    for bad in ["/etc/passwd", "../x", "a/../../x", "a//b", "a/./b", "a\\b", "."] {
        assert_eq!(refused(&[member(b'0', bad.as_bytes(), b"")]), Refusal::UnsafePath(bad.into()));
        assert_eq!(refused(&[long(bad), file()]), Refusal::UnsafePath(bad.into()));
    }
    // Every other type, by its letter: hard links, devices, pipes, GNU's long link, multi-volume, sparse, old names.
    for t in *b"13467KDMNSVZ" {
        assert_eq!(refused(&[member(t, b"a/f", b"")]), Refusal::UnknownType(t), "{}", t as char);
    }
    // A long name in a POSIX archive is no member of that form.
    let mut posix = long("a/b");
    posix[257..265].copy_from_slice(b"ustar\x0000");
    sum(&mut posix);
    assert_eq!(refused(&[posix, file()]), Refusal::UnknownType(b'L'));
    // Sizes: past the end, past all numbers, in GNU's binary form, and none.
    for (size, why) in [
        (&b"00000100000\0"[..], Refusal::Truncated),
        (b"77777777777\0", Refusal::Truncated),
        (b"777777777777", Refusal::Truncated),
        (b"\x80\0\0\0\xff\xff\xff\xff\xff\xff\xff\xff", Refusal::BadHeader { at: 0 }),
        (b"\0\0\0\0\0\0\0\0\0\0\0\0", Refusal::BadHeader { at: 0 }),
        (b"00000000009\0", Refusal::BadHeader { at: 0 }),
    ] {
        for kind in [b'0', b'L'] {
            let mut m = member(kind, b"a/f", b"data");
            m[124..136].copy_from_slice(size);
            sum(&mut m);
            assert_eq!(refused(&[m, file()]), why, "{size:?}");
        }
    }
    let mut m = file();
    m[262] = b'x';
    sum(&mut m);
    assert_eq!(refused(&[m]), Refusal::BadHeader { at: 0 }, "neither form");
}

fn cache() -> Vec<PathBuf> {
    let home = std::env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| std::env::home_dir().map(|h| h.join(".cargo")));
    let list = |d: PathBuf| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let mut v: Vec<PathBuf> = home.map(|h| h.join("registry/cache")).into_iter().flat_map(list).flat_map(list).filter(|p| p.extension().is_some_and(|x| x == "crate")).collect();
    v.sort();
    v
}

/// With overflow checks: small archives of ours and three real ones, cut and changed. The caller's room holds.
#[test]
fn no_archive_panics() {
    assert!(cfg!(debug_assertions), "this pass is worth nothing without overflow checks");
    let mut all = vec![archive(&[member(b'0', b"a/x", b"1"), long(&"a/y".repeat(60)), member(b'0', b"cut", b"22"), member(b'5', b"a/", b"")])];
    let mut real = cache();
    real.sort_by_key(|p| std::fs::metadata(p).map_or(u64::MAX, |m| m.len()));
    for p in real.iter().take(3) {
        let gz = std::fs::read(p).unwrap();
        let tar = gunzip(&gz, 1 << 20).unwrap();
        assert_eq!(gunzip(&gz, tar.len() as u64).as_ref(), Ok(&tar));
        assert!(gunzip(&gz, tar.len() as u64 - 1).is_err(), "over its room");
        for i in 0..gz.len() {
            let mut b = gz.clone();
            b[i] ^= 0x55;
            if let Ok(t) = gunzip(&b, 1 << 16) {
                assert!(t.len() <= 1 << 16);
                let _ = read(&t);
            }
        }
        all.push(tar);
    }
    let (mut asked, mut good) = (0, 0);
    let mut ask = |b: &[u8]| {
        asked += 1;
        if let Ok(a) = read(b) {
            good += 1;
            assert!(a.members.iter().all(|m| tar_core::safe_path(&m.path)) && a.members.iter().map(|m| m.data.len()).sum::<usize>() <= b.len());
        }
    };
    for tar in &all {
        for cut in (0..tar.len().min(8192)).chain((0..tar.len()).step_by(512)) {
            ask(&tar[..cut]);
        }
        // Each header with a byte changed, its checksum wrong and then right.
        let headers: Vec<usize> = (0..tar.len() / 512).map(|i| i * 512).filter(|&at| &tar[at + 257..at + 262] == b"ustar").collect();
        for at in headers.into_iter().take(6) {
            for i in (0..345).filter(|i| !(148..156).contains(i)) {
                for v in [0u8, b' ', b'/', b'.', b'0', b'7', b'8', b'L', 0x80, 0xFF] {
                    let mut b = tar.clone();
                    b[at + i] = v;
                    ask(&b);
                    sum(&mut b[at..at + 512]);
                    ask(&b);
                }
            }
        }
    }
    println!("{asked} archives, {good} read; {} of them made from real crates", all.len() - 1);
    if all.len() == 1 {
        test_fetch::skipped("no crate in cargo's cache to change (our own archive was)");
    }
}

/// Every crate in cargo's cache, member for member, as Python's tarfile reads it.
#[test]
fn the_crates_of_the_cache_read_as_python_reads_them() {
    let crates = cache();
    if crates.is_empty() {
        return test_fetch::skipped("no crate in cargo's cache");
    }
    let py = "import sys,tarfile\no=sys.stdout.buffer\nfor f in sys.argv[1:]:\n t=tarfile.open(f)\n for m in t:\n  assert m.isfile(),(f,m.name)\n  o.write(('%s\\n%d %d\\n'%(m.name,bool(m.mode&0o100),m.size)).encode())\n  o.write(t.extractfile(m).read())\n";
    let (mut members, mut bytes, mut longest) = (0, 0, 0);
    for some in crates.chunks(8) {
        let Ok(o) = Command::new("python3").args(["-I", "-c", py]).args(some).output() else { return test_fetch::skipped("no python3") };
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let mut ours = Vec::with_capacity(o.stdout.len());
        for f in some {
            let tar = gunzip(&std::fs::read(f).unwrap(), 512 << 20).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            for m in read(&tar).unwrap_or_else(|e| panic!("{}: {e}", f.display())).members {
                assert_eq!(m.kind, Kind::File);
                ours.extend_from_slice(format!("{}\n{} {}\n", m.path, m.executable as u8, m.data.len()).as_bytes());
                ours.extend_from_slice(m.data);
                members += 1;
                bytes += m.data.len();
                longest = longest.max(m.path.len());
            }
        }
        assert!(ours == o.stdout, "{some:?}");
    }
    println!("{} crates, {members} files, {bytes} bytes, longest path {longest}", crates.len());
}
