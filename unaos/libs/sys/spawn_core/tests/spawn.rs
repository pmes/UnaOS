// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! SPAWNCORE against a program's memory that is one block of bytes at [`BASE`].
use spawn_core::{Refused, read};
use una_abi::*;

const BASE: u64 = 0x10_0000;

/// A request laid out as std lays it, and what the kernel read of it.
struct Prog {
    mem: Vec<u8>,
    reads: usize,
}

impl Prog {
    fn new() -> Prog {
        Prog { mem: vec![0xAA; 8], reads: 0 }
    }
    fn put(&mut self, b: &[u8]) -> u64 {
        let at = BASE + self.mem.len() as u64;
        self.mem.extend(b);
        at
    }
    fn arg(&mut self, s: &[u8]) -> [u64; 2] {
        [self.put(s), s.len() as u64]
    }
    fn nums(&mut self, w: &[u64]) -> u64 {
        let b: Vec<u8> = w.iter().flat_map(|w| w.to_le_bytes()).collect();
        self.put(&b)
    }
    fn list(&mut self, l: &[&[u8]]) -> [u64; 2] {
        let d: Vec<u64> = l.iter().flat_map(|s| self.arg(s)).collect();
        [self.nums(&d), l.len() as u64]
    }
    fn read(&mut self, va: u64, size: u64) -> Result<spawn_core::Request, Refused> {
        let (mem, reads) = (&self.mem, &mut self.reads);
        read(
            &mut |out: &mut [u8], va: u64| {
                *reads += out.len();
                let at = va.checked_sub(BASE).ok_or(EFAULT)? as usize;
                let end = at.checked_add(out.len()).ok_or(EFAULT)?;
                out.copy_from_slice(mem.get(at..end).ok_or(EFAULT)?);
                Ok(())
            },
            va,
            size,
        )
    }
    fn ask(&mut self, path: [u64; 2], args: [u64; 2], env: [u64; 2], cwd: [u64; 2]) -> Result<spawn_core::Request, Refused> {
        let w = [path, args, env, cwd].concat();
        let va = self.nums(&[&w[..], &[7, HANDLE_NULL, 9]].concat());
        self.read(va, SPAWN_REQ_LEN as u64)
    }
    fn extra(&mut self, extra: [u64; 2]) -> Result<Vec<(u64, u64)>, Refused> {
        let path = self.arg(b"/a");
        let va = self.nums(&[&path[..], &[0; 9], &extra].concat());
        self.read(va, SPAWN_REQ_EXTRA_LEN as u64).map(|r| r.extra.iter().map(|h| (h.child, h.handle)).collect())
    }
}

const NONE: [u64; 2] = [0, 0];

fn no(errno: i64, part: &'static str) -> Result<spawn_core::Request, Refused> {
    Err(Refused { errno, part })
}

#[test]
fn the_whole_request_arrives() {
    let mut p = Prog::new();
    let (path, cwd) = (p.arg(b"/apps/rustc.ELF"), p.arg(b"/home/una"));
    let (args, env) = (p.list(&[b"rustc", b"", "zwei €".as_bytes()]), p.list(&[b"A=1", b"B=", b"C=x=y"]));
    let r = p.ask(path, args, env, cwd).unwrap();
    assert_eq!((r.path.as_str(), r.cwd.as_deref()), ("/apps/rustc.ELF", Some("/home/una")));
    assert_eq!(r.args, "rustc\0\0zwei €\0".as_bytes());
    assert_eq!(r.env, b"A=1\0B=\0C=x=y\0");
    assert_eq!(r.stdio, [7, HANDLE_NULL, 9]);
    assert_eq!(r.extra, []);
}

#[test]
fn what_is_left_out_has_its_meaning() {
    let mut p = Prog::new();
    let path = p.arg(b"/a");
    let r = p.ask(path, NONE, NONE, NONE).unwrap();
    assert_eq!((r.args, r.env, r.cwd), (b"/a\0".to_vec(), vec![], None));
}

#[test]
fn more_than_one_batch_of_words_keeps_its_order() {
    let mut p = Prog::new();
    let words: Vec<String> = (0..1000).map(|i| format!("word {i}")).collect();
    let l: Vec<&[u8]> = words.iter().map(|s| s.as_bytes()).collect();
    let (path, args) = (p.arg(b"/a"), p.list(&l));
    assert_eq!(p.ask(path, args, NONE, NONE).unwrap().args, (words.join("\0") + "\0").as_bytes());
}

#[test]
fn another_size_is_refused_unread() {
    let mut p = Prog::new();
    for size in [0, 87, 89, 96, 103, 105, 1 << 32 | 88, u64::MAX] {
        assert_eq!(p.read(BASE, size), no(EINVAL, "size"));
    }
    assert_eq!(p.reads, 0);
}

#[test]
fn each_bad_pointer_is_named() {
    let mut p = Prog::new();
    let ok = p.arg(b"/a");
    let bad = [u64::MAX - 3, 2];
    assert_eq!(p.read(0, SPAWN_REQ_EXTRA_LEN as u64), no(EFAULT, "request"));
    assert_eq!(p.ask(bad, NONE, NONE, NONE), no(EFAULT, "path"));
    assert_eq!(p.ask(ok, bad, NONE, NONE), no(EFAULT, "args"));
    assert_eq!(p.ask(ok, NONE, bad, NONE), no(EFAULT, "env"));
    assert_eq!(p.ask(ok, NONE, NONE, bad), no(EFAULT, "cwd"));
    let inner = [p.nums(&bad), 1];
    assert_eq!(p.ask(ok, inner, NONE, NONE), no(EFAULT, "args"));
}

#[test]
fn a_path_is_text_of_a_bounded_length() {
    let mut p = Prog::new();
    for (b, want) in [(&b""[..], no(ENOENT, "path")), (b"/a\0b", no(EINVAL, "path")), (b"/\xff", no(EINVAL, "path"))] {
        let path = p.arg(b);
        assert_eq!(p.ask(path, NONE, NONE, NONE), want);
    }
    let long = p.arg(&[b'a'; SPAWN_PATH_MAX + 1]);
    let most = [long[0], SPAWN_PATH_MAX as u64];
    assert!(p.ask(most, NONE, NONE, most).is_ok());
    assert_eq!(p.ask(long, NONE, NONE, NONE), no(EINVAL, "path"));
    assert_eq!(p.ask(most, NONE, NONE, long), no(EINVAL, "cwd"));
}

#[test]
fn words_are_text_and_variables_have_a_name() {
    let mut p = Prog::new();
    let path = p.arg(b"/a");
    for b in [&b"a\0b"[..], b"\xc3"] {
        let l = p.list(&[b"ok", b]);
        assert_eq!(p.ask(path, l, NONE, NONE), no(EINVAL, "args"));
    }
    for b in [&b""[..], b"NAME", b"=x", b"A=\0"] {
        let l = p.list(&[b"A=1", b]);
        assert_eq!(p.ask(path, NONE, l, NONE), no(EINVAL, "env"));
    }
}

#[test]
fn a_count_or_a_length_beyond_the_bound_reads_nothing_for_it() {
    let mut p = Prog::new();
    let path = p.arg(b"/a");
    let small = SPAWN_REQ_LEN + 2;
    for n in [SPAWN_WORDS_MAX as u64 + 1, u64::MAX / 16 + 1, u64::MAX] {
        p.reads = 0;
        assert_eq!(p.ask(path, [BASE, n], NONE, NONE), no(E2BIG, "args"));
        assert_eq!(p.reads, small);
        assert_eq!(p.ask(path, NONE, [BASE, n], NONE), no(E2BIG, "env"));
    }
    for len in [SPAWN_WORDS_MAX as u64, u64::MAX] {
        let l = [p.nums(&[BASE, len]), 1];
        p.reads = 0;
        assert_eq!(p.ask(path, l, NONE, NONE), no(E2BIG, "args"));
        assert_eq!(p.reads, small + 16);
    }
}

#[test]
fn the_bound_is_one_for_words_and_variables_and_is_reached() {
    let mut p = Prog::new();
    let path = p.arg(b"/a");
    let big = p.put(&vec![b'='; SPAWN_WORDS_MAX]);
    let half = SPAWN_WORDS_MAX as u64 / 2 - 1;
    let args = [p.nums(&[big, half]), 1];
    let mut var = vec![b'v'];
    var.extend(vec![b'='; half as usize]);
    let var = p.put(&var);
    let (fits, over) = ([p.nums(&[var, half]), 1], [p.nums(&[var, half + 1]), 1]);
    assert!(p.ask(path, args, fits, NONE).is_ok());
    assert_eq!(p.ask(path, args, over, NONE), no(E2BIG, "env"));
}

#[test]
fn more_handles_come_by_their_numbers() {
    let mut p = Prog::new();
    assert_eq!(p.extra(NONE), Ok(vec![]));
    let l = p.nums(&[40, 5, 3, 0, 1023, 5]);
    assert_eq!(p.extra([l, 3]), Ok(vec![(3, 0), (40, 5), (1023, 5)]));
    let all: Vec<u64> = (3..1024).rev().flat_map(|n| [n, n + 1]).collect();
    let l = p.nums(&all);
    assert_eq!(p.extra([l, 1021]), Ok((3..1024).map(|n| (n, n + 1)).collect()));
}

#[test]
fn a_wrong_number_for_a_handle_is_named() {
    let mut p = Prog::new();
    let no = |part| Err(Refused { errno: EINVAL, part });
    for n in 0..3 {
        let l = p.nums(&[3, 9, n, 9]);
        assert_eq!(p.extra([l, 2]), no("extra-number-is-stdio"));
    }
    for n in [1024, u64::MAX] {
        let l = p.nums(&[n, 9]);
        assert_eq!(p.extra([l, 1]), no("extra-number-too-high"));
    }
    let l = p.nums(&[7, 1, 8, 1, 7, 2]);
    assert_eq!(p.extra([l, 3]), no("extra-number-twice"));
    for n in [1022, u64::MAX] {
        p.reads = 0;
        assert_eq!(p.extra([l, n]), no("extra-count"));
        assert_eq!(p.reads, SPAWN_REQ_EXTRA_LEN + 2);
    }
    assert_eq!(p.extra([8, 1]), Err(Refused { errno: EFAULT, part: "extra" }));
}
