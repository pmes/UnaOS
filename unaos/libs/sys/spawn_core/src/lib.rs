// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SPAWNCORE: `SYS_SPAWN_REQ`'s request ([`una_abi::SpawnReq`]) as the kernel reads it. All of it is the caller's word, so:
//! * each byte comes through the caller's [`Memory`], once; what was judged is what is used, whatever the caller's other
//!   threads write meanwhile;
//! * a count or a length is held to what is left of [`SPAWN_WORDS_MAX`] before anything is read or made for it;
//! * a refusal says which part it was ([`Refused`]).
//!
//! What only the kernel can judge is left to it: whether the paths exist, what a relative one starts from, the handles.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use una_abi::{E2BIG, EINVAL, ENOENT, ENOMEM, FILE_HANDLES_MAX, SPAWN_PATH_MAX, SPAWN_REQ_EXTRA_LEN, SPAWN_REQ_LEN, SPAWN_WORDS_MAX, SpawnArg, SpawnHandle};

/// The calling program's memory.
pub trait Memory {
    /// Fill `out` from `va`; the errno if any of it is not the program's to read.
    fn read(&mut self, out: &mut [u8], va: u64) -> Result<(), i64>;
}

impl<F: FnMut(&mut [u8], u64) -> Result<(), i64>> Memory for F {
    fn read(&mut self, out: &mut [u8], va: u64) -> Result<(), i64> {
        self(out, va)
    }
}

/// The errno for the caller, and which part of the request it is about, for the kernel's log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused {
    pub errno: i64,
    pub part: &'static str,
}

fn refused<T>(errno: i64, part: &'static str) -> Result<T, Refused> {
    Err(Refused { errno, part })
}

/// The request, in the kernel's own memory.
#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    /// 1 to [`SPAWN_PATH_MAX`] bytes, no NUL.
    pub path: String,
    /// Each word ended by a zero byte, at least one: the path itself if the caller gave none.
    pub args: Vec<u8>,
    /// `NAME=value` with a name, each ended by a zero byte.
    pub env: Vec<u8>,
    /// As `path`; `None`: the caller named none.
    pub cwd: Option<String>,
    /// The caller's handles for the child's 0, 1 and 2, not looked at.
    pub stdio: [u64; 3],
    /// More of them, not looked at, in the order of their numbers in the child: each once, from 3 on.
    pub extra: Vec<SpawnHandle>,
}

/// Read the request of `size` bytes at `va`.
pub fn read(mem: &mut impl Memory, va: u64, size: u64) -> Result<Request, Refused> {
    let size = match usize::try_from(size) {
        Ok(n @ (SPAWN_REQ_LEN | SPAWN_REQ_EXTRA_LEN)) => n,
        _ => return refused(EINVAL, "size"),
    };
    let mut raw = [0; SPAWN_REQ_EXTRA_LEN]; // what an older request does not have is none
    mem.read(&mut raw[..size], va).map_err(|errno| Refused { errno, part: "request" })?;
    let [path_ptr, path_len, args, args_len, env, env_len, cwd_ptr, cwd_len, s0, s1, s2, extra, extra_len] = words(&raw);
    let path = path_at(mem, SpawnArg { ptr: path_ptr, len: path_len }, "path")?;
    if path.is_empty() {
        return refused(ENOENT, "path");
    }
    let cwd = path_at(mem, SpawnArg { ptr: cwd_ptr, len: cwd_len }, "cwd")?;
    let mut left = SPAWN_WORDS_MAX;
    let mut argv = Vec::new();
    list(mem, args, args_len, &mut left, "args", |s| add(&mut argv, &s, "args"))?;
    if argv.is_empty() {
        add(&mut argv, &path, "args")?;
    }
    let mut vars = Vec::new();
    list(mem, env, env_len, &mut left, "env", |s| {
        if s.find('=').is_none_or(|at| at == 0) {
            return refused(EINVAL, "env");
        }
        add(&mut vars, &s, "env")
    })?;
    Ok(Request { path, args: argv, env: vars, cwd: (!cwd.is_empty()).then_some(cwd), stdio: [s0, s1, s2], extra: handles(mem, extra, extra_len)? })
}

/// The `count` [`SpawnHandle`]s at `va`, by their numbers.
fn handles(mem: &mut impl Memory, va: u64, count: u64) -> Result<Vec<SpawnHandle>, Refused> {
    let Some(count) = usize::try_from(count).ok().filter(|n| *n <= FILE_HANDLES_MAX - 3) else {
        return refused(EINVAL, "extra-count");
    };
    let mut all = Vec::new();
    all.try_reserve_exact(count).or(refused(ENOMEM, "extra"))?;
    let mut raw = [0; 32 * core::mem::size_of::<SpawnHandle>()];
    let mut va = va;
    while all.len() < count {
        let n = (count - all.len()).min(32);
        let raw = &mut raw[..n * core::mem::size_of::<SpawnHandle>()];
        mem.read(raw, va).map_err(|errno| Refused { errno, part: "extra" })?;
        for d in raw.chunks_exact(core::mem::size_of::<SpawnHandle>()) {
            let [child, handle] = words(d);
            match child {
                0..=2 => return refused(EINVAL, "extra-number-is-stdio"),
                n if n >= FILE_HANDLES_MAX as u64 => return refused(EINVAL, "extra-number-too-high"),
                _ => all.push(SpawnHandle { child, handle }),
            }
        }
        va = va.wrapping_add(raw.len() as u64); // as in `list`
    }
    all.sort_unstable_by_key(|h| h.child);
    if all.windows(2).any(|w| w[0].child == w[1].child) {
        return refused(EINVAL, "extra-number-twice");
    }
    Ok(all)
}

/// `s` and its zero byte.
fn add(to: &mut Vec<u8>, s: &str, part: &'static str) -> Result<(), Refused> {
    to.try_reserve(s.len() + 1).or(refused(ENOMEM, part))?;
    to.extend_from_slice(s.as_bytes());
    to.push(0);
    Ok(())
}

/// `raw` as little-endian words.
fn words<const N: usize>(raw: &[u8]) -> [u64; N] {
    let mut out = [0; N];
    for (w, b) in out.iter_mut().zip(raw.chunks_exact(8)) {
        *w = b.iter().rev().fold(0, |n, &b| n << 8 | u64::from(b));
    }
    out
}

fn path_at(mem: &mut impl Memory, at: SpawnArg, part: &'static str) -> Result<String, Refused> {
    match usize::try_from(at.len) {
        Ok(n) if n <= SPAWN_PATH_MAX => text(mem, at.ptr, n, part),
        _ => refused(EINVAL, part),
    }
}

/// `len` bytes of text. The caller of this has bounded `len`.
fn text(mem: &mut impl Memory, ptr: u64, len: usize, part: &'static str) -> Result<String, Refused> {
    if len == 0 {
        return Ok(String::new()); // an empty slice's pointer means nothing
    }
    let mut b = Vec::new();
    b.try_reserve_exact(len).or(refused(ENOMEM, part))?;
    b.resize(len, 0);
    mem.read(&mut b, ptr).map_err(|errno| Refused { errno, part })?;
    match String::from_utf8(b) {
        Ok(s) if !s.contains('\0') => Ok(s),
        _ => refused(EINVAL, part),
    }
}

const ARG_LEN: usize = core::mem::size_of::<SpawnArg>();

/// The `count` strings whose [`SpawnArg`]s lie at `va`, each to `take`. Each costs its bytes and a zero byte of `left`.
fn list(
    mem: &mut impl Memory, va: u64, count: u64, left: &mut usize, part: &'static str,
    mut take: impl FnMut(String) -> Result<(), Refused>,
) -> Result<(), Refused> {
    let Some(mut count) = usize::try_from(count).ok().filter(|n| n <= left) else {
        return refused(E2BIG, part);
    };
    *left -= count;
    let mut va = va;
    let mut raw = [0; 32 * ARG_LEN];
    while count > 0 {
        let raw = &mut raw[..count.min(32) * ARG_LEN];
        mem.read(raw, va).map_err(|errno| Refused { errno, part })?;
        for d in raw.chunks_exact(ARG_LEN) {
            let [ptr, len] = words(d);
            let Some(len) = usize::try_from(len).ok().filter(|n| *n <= *left) else {
                return refused(E2BIG, part);
            };
            *left -= len;
            take(text(mem, ptr, len, part)?)?;
        }
        count -= raw.len() / ARG_LEN;
        va = va.wrapping_add(raw.len() as u64); // a list that wraps is not the program's: the next read says so
    }
    Ok(())
}
