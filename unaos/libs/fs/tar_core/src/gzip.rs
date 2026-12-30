// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The gzip frame (RFC 1952) around `git_core`'s deflate and `pixel_core`'s inflate.

use alloc::vec::Vec;

use pixel_core::inflate::{self, ByteSource, Sink};

use crate::Refusal;

/// `data` as one gzip member at `level` (0..=9). No name, no time, no system: the bytes depend on nothing else.
pub fn gzip(data: &[u8], level: u8) -> Vec<u8> {
    let mut out = git_core::deflate::deflate(data, level);
    // The head goes in front in place: a second copy of a large body is not needed.
    let n = out.len();
    out.resize(n + 10, 0);
    out.copy_within(..n, 10);
    // Magic, method 8, flags 0, time 0, XFL 2 (slowest) at level 9, system 255 (unknown).
    out[..10].copy_from_slice(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, if level >= 9 { 2 } else { 0 }, 255]);
    out.extend_from_slice(&pixel_core::crc::crc32(data).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out
}

struct Src<'a>(&'a [u8]);

impl ByteSource for Src<'_> {
    fn next(&mut self) -> Option<u8> {
        let (&b, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(b)
    }
    fn ahead(&self) -> &[u8] {
        self.0
    }
    fn skip(&mut self, n: usize) {
        self.0 = &self.0[n..];
    }
}

struct Out {
    v: Vec<u8>,
    room: u64,
}

impl Sink for Out {
    fn push(&mut self, byte: u8) -> Result<(), ()> {
        self.push_slice(&[byte])
    }
    fn push_slice(&mut self, bytes: &[u8]) -> Result<(), ()> {
        if (self.v.len() + bytes.len()) as u64 > self.room {
            return Err(());
        }
        self.v.extend_from_slice(bytes);
        Ok(())
    }
}

/// One gzip member unpacked, its CRC-32 and length checked, never past `room` bytes.
pub fn gunzip(data: &[u8], room: u64) -> Result<Vec<u8>, Refusal> {
    let mut out = Out { v: Vec::new(), room };
    match inflate::gunzip(&mut Src(data), &mut out) {
        Ok(_) => Ok(out.v),
        Err(inflate::InflateError::SinkRejected | inflate::InflateError::OutputBudget) => Err(Refusal::OverRoom { room }),
        Err(_) => Err(Refusal::BadGzip),
    }
}
