// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The ONE door every thumbnail reads through: a [`ReadAt`] over the face's source that counts what it reads, refuses
//! the first read that would pass its cap, and refuses every read once the face's cancel flag is set. A refusal is
//! demux_core's own `ReadFault::Gone` (the demuxer and the bare reader stop at it), and [`Counted::stopped`] says which
//! it was, so the core names it ([`crate::Why`]). The flag is read before each read: work stops within one read of it.

use alloc::string::String;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};

use demux_core::{ReadAt, ReadFault};

use crate::Why;

const RUNNING: u8 = 0;
const CANCELLED: u8 = 1;
const OVER: u8 = 2;

/// A source read within a cap, stoppable by a flag.
pub struct Counted {
    src: Arc<dyn ReadAt>,
    cap: u64,
    cancel: Arc<AtomicBool>,
    read: AtomicU64,
    reads: AtomicU64,
    stop: AtomicU8,
}

impl Counted {
    pub fn new(src: Arc<dyn ReadAt>, cap: u64, cancel: Arc<AtomicBool>) -> Arc<Counted> {
        Arc::new(Counted { src, cap, cancel, read: AtomicU64::new(0), reads: AtomicU64::new(0), stop: AtomicU8::new(RUNNING) })
    }
    /// Bytes read so far.
    pub fn bytes(&self) -> u64 {
        self.read.load(Relaxed)
    }
    /// Reads asked so far (refused ones included).
    pub fn reads(&self) -> u64 {
        self.reads.load(Relaxed)
    }
    /// Why reading stopped, if it did.
    pub fn stopped(&self) -> Option<Why> {
        match self.stop.load(Relaxed) {
            CANCELLED => Some(Why::Cancelled),
            OVER => Some(Why::OverBudget),
            _ => None,
        }
    }
    /// The cancel flag as it stands (checked between stages that read nothing).
    pub fn cancelled(&self) -> bool {
        if self.cancel.load(Relaxed) {
            self.stop.store(CANCELLED, Relaxed);
            return true;
        }
        false
    }
}

impl ReadAt for Counted {
    fn len(&self) -> u64 {
        self.src.len()
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        self.reads.fetch_add(1, Relaxed);
        if self.cancelled() {
            return Err(ReadFault::Gone(String::from("cancelled")));
        }
        let ask = buf.len().min(self.src.len().saturating_sub(offset) as usize) as u64;
        if self.read.load(Relaxed).saturating_add(ask) > self.cap {
            self.stop.store(OVER, Relaxed);
            return Err(ReadFault::Gone(String::from("over the thumbnail's budget")));
        }
        let n = self.src.read_at(offset, buf)?;
        self.read.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}

