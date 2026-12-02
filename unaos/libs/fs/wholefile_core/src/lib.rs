// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! `wholefile_core` — BUSYKERNEL (LEDGER SR10235): the ONE rule for reading a whole file and for retrying a
//! storage-busy refusal, so no reader keeps its own loop. The kernel's mount table
//! (`unaos/crates/kernel/src/fs/vfs.rs` `MountTable::read_whole` and the read-side retry `vfs_busy`) and its FAT
//! handle (`fs/fat.rs` `FatFs::read_whole`) both link it; each brings only its I/O.
//!
//! The rules, each a property the host tests pin:
//! * a whole-file read returns every byte of the size it was told, or a [`Refusal`] — never a part;
//! * a zero-length answer before the size is reached is [`Refusal::Short`], never the end of the file;
//! * a file larger than the caller's ceiling is [`Refusal::TooBig`] BEFORE any byte is read;
//! * an error at any offset is [`Refusal::Failed`] carrying that offset and the source's own error;
//! * a busy answer is retried in ONE place, [`retry_busy`], against ONE wall-clock budget and a try cap, with the
//!   pause injected (the caller decides whether this context may sleep; a refused pause ends the retry at once).

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec::Vec;

/// Why a whole-file read handed back no file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal<E> {
    /// The declared size is over the caller's ceiling; nothing was read.
    TooBig { size: u64, max: usize },
    /// The source answered fewer bytes than declared (a zero-length answer at `got`).
    Short { got: u64, size: u64 },
    /// The source answered more bytes than were asked for.
    Long { at: u64, asked: usize, got: usize },
    /// The source's own error at byte offset `at` (busy included: the retry is the caller's one layer).
    Failed { at: u64, err: E },
}

/// The I/O a whole-file read needs: up to `len` bytes at `off`.
pub trait WholeSource {
    type Err;
    fn read_at(&mut self, off: u64, len: usize) -> Result<Vec<u8>, Self::Err>;
}

/// A closure as a [`WholeSource`].
pub struct FnSource<F>(pub F);

impl<E, F: FnMut(u64, usize) -> Result<Vec<u8>, E>> WholeSource for FnSource<F> {
    type Err = E;
    fn read_at(&mut self, off: u64, len: usize) -> Result<Vec<u8>, E> {
        (self.0)(off, len)
    }
}

/// All `size` bytes from `src`, asked for in pieces of at most `chunk` (0 counts as 1), or the refusal.
pub fn read_whole<S: WholeSource>(src: &mut S, size: u64, max: usize, chunk: usize) -> Result<Vec<u8>, Refusal<S::Err>> {
    if size > max as u64 {
        return Err(Refusal::TooBig { size, max });
    }
    let chunk = chunk.max(1);
    let mut out: Vec<u8> = Vec::with_capacity(size as usize);
    while (out.len() as u64) < size {
        let at = out.len() as u64;
        let want = core::cmp::min(chunk as u64, size - at) as usize;
        let got = match src.read_at(at, want) {
            Ok(b) => b,
            Err(err) => return Err(Refusal::Failed { at, err }),
        };
        if got.is_empty() {
            return Err(Refusal::Short { got: at, size });
        }
        if got.len() > want {
            return Err(Refusal::Long { at, asked: want, got: got.len() });
        }
        out.extend_from_slice(&got);
    }
    Ok(out)
}

/// The one retry budget: whichever of the wall clock and the try count runs out first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub ms: u64,
    pub tries: u32,
}

/// The kernel's budget for a storage-busy read (the AETHERFONT numbers): 2000 ms, 1000 tries.
pub const BUSY_BUDGET: Budget = Budget { ms: 2000, tries: 1000 };

/// What [`retry_busy`] did: the final answer, how many re-asks, how long it waited (0 when the first answer stood).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retried<R> {
    pub result: R,
    pub tries: u32,
    pub waited_ms: u64,
}

/// Ask `op`; while its answer `is_busy`, the budget lasts and `pause()` agrees (it returns `false` where this context
/// may not wait), pause and ask again. The deadline is read before every re-ask, so an inner bounded wait inside `op`
/// is spent once against this one budget, never multiplied. A non-busy answer (success or another error) stands at
/// once. Only the caller decides that `op` is safe to repeat (a read); nothing here knows what it does.
pub fn retry_busy<T, E>(
    budget: Budget,
    mut now_ms: impl FnMut() -> u64,
    mut pause: impl FnMut() -> bool,
    is_busy: impl Fn(&E) -> bool,
    mut op: impl FnMut() -> Result<T, E>,
) -> Retried<Result<T, E>> {
    let mut r = op();
    if !matches!(&r, Err(e) if is_busy(e)) {
        return Retried { result: r, tries: 0, waited_ms: 0 };
    }
    let t0 = now_ms();
    let mut tries = 0u32;
    while matches!(&r, Err(e) if is_busy(e)) && tries < budget.tries && now_ms().saturating_sub(t0) < budget.ms {
        if !pause() {
            break;
        }
        tries += 1;
        r = op();
    }
    let waited_ms = now_ms().saturating_sub(t0);
    Retried { result: r, tries, waited_ms }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use core::cell::Cell;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum E {
        Busy,
        Io,
    }

    /// A file of `n` bytes (byte i = i as u8) answering per a script of per-call faults.
    struct Fake {
        data: Vec<u8>,
        fail_at: Option<(u64, E)>,
        short_at: Option<u64>,
        long: bool,
        calls: u32,
    }

    fn fake(n: usize) -> Fake {
        Fake { data: (0..n).map(|i| i as u8).collect(), fail_at: None, short_at: None, long: false, calls: 0 }
    }

    impl WholeSource for Fake {
        type Err = E;
        fn read_at(&mut self, off: u64, len: usize) -> Result<Vec<u8>, E> {
            self.calls += 1;
            if let Some((at, e)) = &self.fail_at {
                if off >= *at {
                    return Err(e.clone());
                }
            }
            if let Some(at) = self.short_at {
                if off >= at {
                    return Ok(Vec::new());
                }
            }
            let end = core::cmp::min(self.data.len(), off as usize + len);
            let mut v = self.data[off as usize..end].to_vec();
            if self.long {
                v.push(0xEE);
            }
            Ok(v)
        }
    }

    #[test]
    fn whole_file_in_pieces_is_every_byte() {
        let mut f = fake(10_000);
        let got = read_whole(&mut f, 10_000, 1 << 20, 4096).unwrap();
        assert_eq!(got, f.data);
        assert_eq!(f.calls, 3);
    }

    #[test]
    fn empty_file_reads_nothing() {
        let mut f = fake(0);
        assert_eq!(read_whole(&mut f, 0, 16, 16).unwrap(), Vec::<u8>::new());
        assert_eq!(f.calls, 0);
    }

    #[test]
    fn oversize_is_refused_before_any_read() {
        let mut f = fake(100);
        assert_eq!(read_whole(&mut f, 100, 99, 16), Err(Refusal::TooBig { size: 100, max: 99 }));
        assert_eq!(f.calls, 0);
    }

    #[test]
    fn busy_mid_file_is_a_refusal_never_a_part() {
        let mut f = fake(10_000);
        f.fail_at = Some((8192, E::Busy));
        assert_eq!(read_whole(&mut f, 10_000, 1 << 20, 4096), Err(Refusal::Failed { at: 8192, err: E::Busy }));
    }

    #[test]
    fn error_mid_file_is_a_refusal_never_a_part() {
        let mut f = fake(10_000);
        f.fail_at = Some((4096, E::Io));
        assert_eq!(read_whole(&mut f, 10_000, 1 << 20, 4096), Err(Refusal::Failed { at: 4096, err: E::Io }));
    }

    #[test]
    fn error_at_offset_zero() {
        let mut f = fake(10);
        f.fail_at = Some((0, E::Io));
        assert_eq!(read_whole(&mut f, 10, 16, 16), Err(Refusal::Failed { at: 0, err: E::Io }));
    }

    #[test]
    fn short_read_is_never_end_of_file() {
        let mut f = fake(10_000);
        f.short_at = Some(4096);
        assert_eq!(read_whole(&mut f, 10_000, 1 << 20, 4096), Err(Refusal::Short { got: 4096, size: 10_000 }));
    }

    #[test]
    fn a_file_shorter_than_declared_is_short() {
        let mut f = fake(50);
        assert_eq!(read_whole(&mut f, 60, 100, 100), Err(Refusal::Short { got: 50, size: 60 }));
    }

    #[test]
    fn a_source_that_answers_more_is_refused() {
        let mut f = fake(10);
        f.long = true;
        assert_eq!(read_whole(&mut f, 10, 16, 16), Err(Refusal::Long { at: 0, asked: 10, got: 11 }));
    }

    #[test]
    fn small_answers_are_continued() {
        // a source that answers at most 3 bytes per call is still read whole
        let data: Vec<u8> = (0..20u8).collect();
        let mut src = FnSource(|off: u64, len: usize| -> Result<Vec<u8>, E> {
            let end = core::cmp::min(20, off as usize + core::cmp::min(len, 3));
            Ok(data[off as usize..end].to_vec())
        });
        assert_eq!(read_whole(&mut src, 20, 64, 64).unwrap(), (0..20u8).collect::<Vec<_>>());
    }

    /// A clock that advances `step` ms per pause.
    struct Clock {
        t: Cell<u64>,
    }

    #[test]
    fn busy_then_ok_is_retried_to_ok() {
        let c = Clock { t: Cell::new(0) };
        let left = Cell::new(3u32);
        let r = retry_busy(BUSY_BUDGET, || c.t.get(), || { c.t.set(c.t.get() + 2); true }, |e: &E| *e == E::Busy, || {
            if left.get() > 0 {
                left.set(left.get() - 1);
                Err(E::Busy)
            } else {
                Ok(7)
            }
        });
        assert_eq!(r.result, Ok(7));
        assert_eq!(r.tries, 3);
        assert_eq!(r.waited_ms, 6);
    }

    #[test]
    fn first_answer_ok_costs_nothing() {
        let pauses = Cell::new(0);
        let r = retry_busy(BUSY_BUDGET, || 0, || { pauses.set(pauses.get() + 1); true }, |e: &E| *e == E::Busy, || Ok::<u8, E>(1));
        assert_eq!((r.result, r.tries, r.waited_ms, pauses.get()), (Ok(1), 0, 0, 0));
    }

    #[test]
    fn other_errors_are_never_retried() {
        let calls = Cell::new(0);
        let r = retry_busy(BUSY_BUDGET, || 0, || true, |e: &E| *e == E::Busy, || { calls.set(calls.get() + 1); Err::<u8, E>(E::Io) });
        assert_eq!((r.result, r.tries, calls.get()), (Err(E::Io), 0, 1));
    }

    #[test]
    fn persistent_busy_stops_at_the_wall_clock() {
        let c = Clock { t: Cell::new(0) };
        let r = retry_busy(BUSY_BUDGET, || c.t.get(), || { c.t.set(c.t.get() + 2); true }, |e: &E| *e == E::Busy, || Err::<u8, E>(E::Busy));
        assert_eq!(r.result, Err(E::Busy));
        assert_eq!(r.tries, 1000); // 1000 pauses of 2 ms reach 2000 ms exactly as the try cap does
        assert!(r.waited_ms <= 2000);
    }

    #[test]
    fn slow_inner_calls_spend_the_one_budget() {
        // each ask itself takes 500 ms (an inner bounded wait): the budget is spent once, not per try
        let c = Clock { t: Cell::new(0) };
        let r = retry_busy(BUSY_BUDGET, || c.t.get(), || true, |e: &E| *e == E::Busy, || { c.t.set(c.t.get() + 500); Err::<u8, E>(E::Busy) });
        assert_eq!(r.result, Err(E::Busy));
        assert_eq!(r.tries, 4);
        assert!(r.waited_ms <= 2000 + 500);
    }

    #[test]
    fn the_try_cap_binds_when_the_clock_does_not_move() {
        let r = retry_busy(Budget { ms: 2000, tries: 5 }, || 0, || true, |e: &E| *e == E::Busy, || Err::<u8, E>(E::Busy));
        assert_eq!(r.tries, 5);
    }

    #[test]
    fn a_refused_pause_answers_busy_at_once() {
        let calls = Cell::new(0);
        let r = retry_busy(BUSY_BUDGET, || 0, || false, |e: &E| *e == E::Busy, || { calls.set(calls.get() + 1); Err::<u8, E>(E::Busy) });
        assert_eq!((r.result, r.tries, calls.get()), (Err(E::Busy), 0, 1));
    }

    #[test]
    fn whole_read_over_a_retried_source() {
        // the kernel shape: each piece asked through the retry; a busy that clears mid-file still yields the whole file
        let mut f = fake(9000);
        let busy_left = Cell::new(2u32);
        let mut src = FnSource(|off: u64, len: usize| {
            retry_busy(BUSY_BUDGET, || 0, || true, |e: &E| *e == E::Busy, || {
                if off == 4096 && busy_left.get() > 0 {
                    busy_left.set(busy_left.get() - 1);
                    return Err(E::Busy);
                }
                f.read_at(off, len)
            })
            .result
        });
        let got = read_whole(&mut src, 9000, 1 << 20, 4096).unwrap();
        assert_eq!(got.len(), 9000);
        assert_eq!(got, (0..9000).map(|i| i as u8).collect::<Vec<_>>());
        let _ = vec![0u8; 0];
    }
}
