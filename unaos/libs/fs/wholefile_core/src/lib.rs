// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! `wholefile_core` — BUSYKERNEL (LEDGER SR10235), BUSYJOIN (LEDGER SR10237), carried by READSIDE (LEDGER SR10244): the
//! ONE rule for reading a whole file and for retrying a storage-busy refusal, so no reader in either ring keeps its own
//! loop. The kernel's mount table (`unaos/crates/kernel/src/fs/vfs.rs` `MountTable::read_whole` and the read-side retry
//! `vfs_busy`) and its FAT handle (`fs/fat.rs` `FatFs::read_whole`) link it; so does ring 3's one file module
//! (`unaos/libs/sys/vein_ring3/src/files.rs`: `read_whole*`, `read`, `size`, `stat`). Each caller brings only its I/O (and,
//! in ring 3, its clock and its errno numbers). Replacing a whole file is NOT here: the save rule the source branches put
//! beside this one failed review and was left out (the SAFE-SAVE plan, steps S2..S7).
//!
//! The read rules, each a property the host tests pin:
//! * a whole-file read returns every byte, or a [`Refusal`] — never a part;
//! * the end of a file is a ZERO answer and nothing else: a short non-zero answer is followed by the next read;
//! * a zero answer before a known size is [`Refusal::Short`] ([`Size::AtLeast`] is a stat's size: the floor and the
//!   allocation; growth past it is read; [`Size::Exactly`] is a size the caller trusts: the read stops there);
//! * a file larger than the caller's ceiling is [`Refusal::TooBig`] — before any byte when the size says so, else found by
//!   ONE probe byte past the ceiling (never a cut `Ok`);
//! * an answer longer than asked is [`Refusal::Long`]; an error at any offset is [`Refusal::Failed`] carrying that offset
//!   and the source's own error; an allocation that fails is [`Refusal::NoMemory`];
//! * a busy answer is retried in ONE place, [`retry_busy`], against ONE wall-clock budget and a try cap, with the clock and
//!   the pause injected (a clock that cannot be read, or a refused pause, ends the retry at once).
//!
//! READSIDEFIX (LEDGER SR10249): [`presence`] holds the ONE absence test every store reader decides by (absence is
//! never a hold; only a real read error, busy or a key on something that exists is doubt), and the two decisions on it.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod deferred;
pub use deferred::{Deferred, Outcome, Phase}; // BUSYACCOUNTS (SR10241): the busy retry for a caller that may not sleep
pub mod seat; // READSIDE3 (SR10256): THE boot's accounts decision, one pure machine (enumerated in its tests)
pub mod presence; // READSIDEFIX (SR10249): the ONE absence test, the native ACL store's hold, and the accounts seat's settle

use alloc::vec::Vec;

/// Why a whole-file read handed back no file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal<E> {
    /// The file is over the caller's ceiling (`size` = the declared size, or the bytes seen when a probe found it).
    TooBig { size: u64, max: usize },
    /// A zero answer at `got`, before the known size.
    Short { got: u64, size: u64 },
    /// The source answered more bytes than were asked for.
    Long { at: u64, asked: usize, got: usize },
    /// The source's own error at byte offset `at` (busy included: the retry is the caller's one layer).
    Failed { at: u64, err: E },
    /// The buffer for `size` bytes could not be allocated.
    NoMemory { size: u64 },
}

/// What the caller knows of the file's size before the read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    /// Nothing: read to the zero answer.
    Unknown,
    /// A stat's size: the allocation and the floor (a zero answer before it is `Short`); growth past it is read.
    AtLeast(u64),
    /// A size the caller trusts (its own directory entry): the read stops there; ending before it is `Short`.
    Exactly(u64),
}

impl Size {
    fn known(self) -> Option<u64> {
        match self {
            Size::Unknown => None,
            Size::AtLeast(s) | Size::Exactly(s) => Some(s),
        }
    }
}

/// The positional read a whole-file read needs: up to `out.len()` bytes at `off` into `out`, the count (0 = the end of
/// the file), or the source's error. One ask: a retry, if any, is inside the source (the caller's one layer).
pub trait ReadAt {
    type Err;
    fn read_at(&mut self, off: u64, out: &mut [u8]) -> Result<usize, Self::Err>;
}

/// A closure as a [`ReadAt`].
pub struct FnRead<F>(pub F);

impl<E, F: FnMut(u64, &mut [u8]) -> Result<usize, E>> ReadAt for FnRead<F> {
    type Err = E;
    fn read_at(&mut self, off: u64, out: &mut [u8]) -> Result<usize, E> {
        (self.0)(off, out)
    }
}

/// Fill `out` from `off`: fewer bytes than `out.len()` ONLY when the source answered 0 (the end of the file).
pub fn fill_at<S: ReadAt + ?Sized>(src: &mut S, off: u64, out: &mut [u8]) -> Result<usize, Refusal<S::Err>> {
    let mut got = 0usize;
    while got < out.len() {
        let at = off + got as u64;
        let want = out.len() - got;
        let n = match src.read_at(at, &mut out[got..]) {
            Ok(n) => n,
            Err(err) => return Err(Refusal::Failed { at, err }),
        };
        if n == 0 {
            break;
        }
        if n > want {
            return Err(Refusal::Long { at, asked: want, got: n });
        }
        got += n;
    }
    Ok(got)
}

/// One byte past `at`: `Ok(None)` at the end of the file, `Ok(Some(b))` when there is more.
fn probe<S: ReadAt + ?Sized>(src: &mut S, at: u64) -> Result<Option<u8>, Refusal<S::Err>> {
    let mut one = [0u8; 1];
    Ok(if fill_at(src, at, &mut one)? == 0 { None } else { Some(one[0]) })
}

/// The whole file from `src` into `v` (cleared first), asked for in pieces of at most `step` bytes (0 counts as 1), at
/// most `max` bytes, or the refusal. With a known size `v` is ONE allocation of exactly that size when the file is that
/// size. On a refusal `v` holds what was read (the caller wipes it if it must: this crate has no `unsafe`).
pub fn read_to_end<S: ReadAt + ?Sized>(src: &mut S, v: &mut Vec<u8>, size: Size, max: usize, step: usize) -> Result<(), Refusal<S::Err>> {
    v.clear();
    let step = step.max(1);
    if let Some(s) = size.known() {
        if s > max as u64 {
            return Err(Refusal::TooBig { size: s, max });
        }
        if v.try_reserve_exact(s as usize).is_err() {
            return Err(Refusal::NoMemory { size: s });
        }
    }
    loop {
        let n = v.len();
        if let Size::Exactly(s) = size {
            if n as u64 >= s {
                break;
            }
        }
        let at_stated = matches!(size, Size::AtLeast(s) if s == n as u64) && n == v.capacity();
        if n >= max || at_stated {
            // at the ceiling, or at the stated size with the buffer full: one byte more decides end / too big / grew
            match probe(src, n as u64)? {
                None => break,
                Some(_) if n >= max => return Err(Refusal::TooBig { size: n as u64 + 1, max }),
                Some(b) => {
                    if v.try_reserve(1 + step.min(max - n)).is_err() {
                        return Err(Refusal::NoMemory { size: n as u64 + 1 });
                    }
                    v.push(b);
                    continue;
                }
            }
        }
        let mut want = step.min(max - n);
        if let Size::Exactly(s) = size {
            want = want.min((s - n as u64) as usize);
        }
        if v.capacity() - n < want && v.try_reserve(want).is_err() {
            return Err(Refusal::NoMemory { size: (n + want) as u64 });
        }
        v.resize(n + want, 0);
        let k = match src.read_at(n as u64, &mut v[n..n + want]) {
            Ok(k) => k,
            Err(err) => {
                v.truncate(n);
                return Err(Refusal::Failed { at: n as u64, err });
            }
        };
        if k > want {
            v.truncate(n);
            return Err(Refusal::Long { at: n as u64, asked: want, got: k });
        }
        v.truncate(n + k);
        if k == 0 {
            break;
        }
    }
    if let Some(s) = size.known() {
        if (v.len() as u64) < s {
            return Err(Refusal::Short { got: v.len() as u64, size: s });
        }
    }
    Ok(())
}

/// The whole file from `src` into `out` (no heap): its length, or the refusal (`TooBig` when it does not fit).
pub fn read_into<S: ReadAt + ?Sized>(src: &mut S, out: &mut [u8], size: Size) -> Result<usize, Refusal<S::Err>> {
    let max = out.len();
    if let Some(s) = size.known() {
        if s > max as u64 {
            return Err(Refusal::TooBig { size: s, max });
        }
    }
    let lim = match size {
        Size::Exactly(s) => s as usize,
        _ => max,
    };
    let n = fill_at(src, 0, &mut out[..lim])?;
    if n == max && !matches!(size, Size::Exactly(_)) && probe(src, n as u64)?.is_some() {
        return Err(Refusal::TooBig { size: n as u64 + 1, max });
    }
    if let Some(s) = size.known() {
        if (n as u64) < s {
            return Err(Refusal::Short { got: n as u64, size: s });
        }
    }
    Ok(n)
}

/// The kernel's I/O shape: up to `len` bytes at `off`, as a fresh vector.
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

/// A [`WholeSource`] seen as a [`ReadAt`] (an answer longer than asked is passed up as its length, so the rule refuses it).
struct Pieces<'a, S: ?Sized>(&'a mut S);

impl<S: WholeSource + ?Sized> ReadAt for Pieces<'_, S> {
    type Err = S::Err;
    fn read_at(&mut self, off: u64, out: &mut [u8]) -> Result<usize, S::Err> {
        let b = self.0.read_at(off, out.len())?;
        if b.len() <= out.len() {
            out[..b.len()].copy_from_slice(&b);
        }
        Ok(b.len())
    }
}

/// All `size` bytes from `src` (a size the caller trusts), in pieces of at most `chunk`, or the refusal: [`read_to_end`]
/// with [`Size::Exactly`].
pub fn read_whole<S: WholeSource>(src: &mut S, size: u64, max: usize, chunk: usize) -> Result<Vec<u8>, Refusal<S::Err>> {
    let mut v = Vec::new();
    read_to_end(&mut Pieces(src), &mut v, Size::Exactly(size), max, chunk)?;
    Ok(v)
}

/// The one retry budget: whichever of the wall clock and the try count runs out first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub ms: u64,
    pub tries: u32,
}

/// The kernel's budget for a storage-busy read (the AETHERFONT numbers): 2000 ms, 1000 tries.
pub const BUSY_BUDGET: Budget = Budget { ms: 2000, tries: 1000 };

/// Ring 3's ONE budget, for the verbs the kernel does not retry (busykernel's errno contract R7: SYS_STAT, the handle
/// verbs, SYS_PATH_WRITE): 1000 ms of wall clock, 1000 tries as a backstop. Never applied to SYS_PATH_READ, whose
/// `-EAGAIN` means the kernel already spent [`BUSY_BUDGET`].
pub const RING3_BUSY_BUDGET: Budget = Budget { ms: 1000, tries: 1000 };

/// What [`retry_busy`] did: the final answer, how many re-asks, how long it waited (0 when the first answer stood).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retried<R> {
    pub result: R,
    pub tries: u32,
    pub waited_ms: u64,
}

/// Ask `op`; while its answer `is_busy`, the budget lasts, the clock can be read and `pause()` agrees (it returns `false`
/// where this context may not wait), pause and ask again. The deadline counts from the first busy answer and is read
/// before every re-ask, so an inner bounded wait inside `op` is spent once against this one budget, never multiplied. A
/// non-busy answer (success or another error) stands at once; a clock that answers `None` ends the retry with the busy
/// answer. Only the caller decides that `op` is safe to repeat; nothing here knows what it does.
pub fn retry_busy<T, E>(
    budget: Budget,
    mut now_ms: impl FnMut() -> Option<u64>,
    mut pause: impl FnMut() -> bool,
    is_busy: impl Fn(&E) -> bool,
    mut op: impl FnMut() -> Result<T, E>,
) -> Retried<Result<T, E>> {
    let mut r = op();
    if !matches!(&r, Err(e) if is_busy(e)) {
        return Retried { result: r, tries: 0, waited_ms: 0 };
    }
    let Some(t0) = now_ms() else { return Retried { result: r, tries: 0, waited_ms: 0 } };
    let mut last = t0;
    let mut tries = 0u32;
    while matches!(&r, Err(e) if is_busy(e)) && tries < budget.tries {
        let Some(now) = now_ms() else { break };
        last = now;
        if now.saturating_sub(t0) >= budget.ms || !pause() {
            break;
        }
        tries += 1;
        r = op();
    }
    let waited_ms = now_ms().unwrap_or(last).saturating_sub(t0);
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

    // ---- the read rule ------------------------------------------------------------------------------------------

    /// A file of `n` bytes (byte i = i as u8) answering per a script of per-call faults (the kernel's `WholeSource`).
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
            let start = core::cmp::min(self.data.len(), off as usize);
            let end = core::cmp::min(self.data.len(), off as usize + len);
            let mut v = self.data[start..end].to_vec();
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
        assert_eq!(f.calls, 3); // a trusted size stops at it: no probe past the end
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

    /// A slice source over `f`: at most `short` bytes per answer, 0 at the end; `fail` answers an error from that offset.
    fn serve(f: &[u8], short: usize, fail: Option<u64>) -> FnRead<impl FnMut(u64, &mut [u8]) -> Result<usize, E> + '_> {
        FnRead(move |off: u64, out: &mut [u8]| {
            if fail.is_some_and(|a| off >= a) {
                return Err(E::Io);
            }
            let off = core::cmp::min(off as usize, f.len());
            let n = out.len().min(short).min(f.len() - off);
            out[..n].copy_from_slice(&f[off..off + n]);
            Ok(n)
        })
    }

    fn file(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i % 251) as u8).collect()
    }

    fn rte<S: ReadAt>(src: &mut S, size: Size, max: usize) -> Result<Vec<u8>, Refusal<S::Err>> {
        let mut v = Vec::new();
        read_to_end(src, &mut v, size, max, 1000).map(|()| v)
    }

    #[test]
    fn small_answers_are_continued_never_the_end() {
        let f = file(5000);
        assert_eq!(rte(&mut serve(&f, 3, None), Size::Unknown, 1 << 20).unwrap(), f);
        assert_eq!(rte(&mut serve(&f, 7, None), Size::AtLeast(5000), 1 << 20).unwrap(), f);
        let mut out = vec![0u8; 6000];
        assert_eq!(read_into(&mut serve(&f, 3, None), &mut out, Size::Unknown), Ok(5000));
        assert_eq!(&out[..5000], &f[..]);
        let mut out = vec![0u8; 100];
        assert_eq!(fill_at(&mut serve(&f, 9, None), 17, &mut out), Ok(100));
        assert_eq!(&out[..], &f[17..117]);
        assert_eq!(fill_at(&mut serve(&f, 9, None), 4990, &mut out), Ok(10)); // fewer only at the end
    }

    #[test]
    fn unknown_size_error_mid_file_is_a_refusal() {
        let f = file(5000);
        assert_eq!(rte(&mut serve(&f, 4096, Some(4000)), Size::Unknown, 1 << 20), Err(Refusal::Failed { at: 4000, err: E::Io }));
        let mut out = vec![0u8; 6000];
        assert_eq!(read_into(&mut serve(&f, 4096, Some(4000)), &mut out, Size::Unknown), Err(Refusal::Failed { at: 4096, err: E::Io })); // one 4096-byte answer, then the error
    }

    #[test]
    fn oversize_found_by_one_probe_never_a_cut_ok() {
        let f = file(5000);
        assert_eq!(rte(&mut serve(&f, 4096, None), Size::Unknown, 4999), Err(Refusal::TooBig { size: 5000, max: 4999 }));
        assert_eq!(rte(&mut serve(&f, 4096, None), Size::Unknown, 5000).unwrap(), f);
        assert_eq!(rte(&mut serve(&f, 4096, None), Size::AtLeast(5000), 4000), Err(Refusal::TooBig { size: 5000, max: 4000 }));
        let mut out = vec![0u8; 4999];
        assert_eq!(read_into(&mut serve(&f, 4096, None), &mut out, Size::Unknown), Err(Refusal::TooBig { size: 5000, max: 4999 }));
        let mut out = vec![0u8; 5000];
        assert_eq!(read_into(&mut serve(&f, 4096, None), &mut out, Size::Unknown), Ok(5000));
    }

    #[test]
    fn stat_floor_short_is_refused_and_growth_is_read() {
        let f = file(5000);
        assert_eq!(rte(&mut serve(&f, 4096, None), Size::AtLeast(5005), 1 << 20), Err(Refusal::Short { got: 5000, size: 5005 }));
        let mut out = vec![0u8; 6000];
        assert_eq!(read_into(&mut serve(&f, 4096, None), &mut out, Size::AtLeast(5005)), Err(Refusal::Short { got: 5000, size: 5005 }));
        assert_eq!(rte(&mut serve(&f, 4096, None), Size::AtLeast(100), 1 << 20).unwrap(), f); // grew past the stat
        let v = rte(&mut serve(&f, 4096, None), Size::AtLeast(5000), 1 << 20).unwrap();
        assert_eq!(v.capacity(), 5000); // ONE allocation of exactly the stated size
    }

    // ---- the retry rule -----------------------------------------------------------------------------------------

    struct Clock {
        t: Cell<u64>,
    }

    #[test]
    fn busy_then_ok_is_retried_to_ok() {
        let c = Clock { t: Cell::new(0) };
        let left = Cell::new(3u32);
        let r = retry_busy(BUSY_BUDGET, || Some(c.t.get()), || { c.t.set(c.t.get() + 2); true }, |e: &E| *e == E::Busy, || {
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
        let r = retry_busy(BUSY_BUDGET, || Some(0), || { pauses.set(pauses.get() + 1); true }, |e: &E| *e == E::Busy, || Ok::<u8, E>(1));
        assert_eq!((r.result, r.tries, r.waited_ms, pauses.get()), (Ok(1), 0, 0, 0));
    }

    #[test]
    fn other_errors_are_never_retried() {
        let calls = Cell::new(0);
        let r = retry_busy(BUSY_BUDGET, || Some(0), || true, |e: &E| *e == E::Busy, || { calls.set(calls.get() + 1); Err::<u8, E>(E::Io) });
        assert_eq!((r.result, r.tries, calls.get()), (Err(E::Io), 0, 1));
    }

    #[test]
    fn persistent_busy_stops_at_the_wall_clock() {
        let c = Clock { t: Cell::new(0) };
        let r = retry_busy(BUSY_BUDGET, || Some(c.t.get()), || { c.t.set(c.t.get() + 2); true }, |e: &E| *e == E::Busy, || Err::<u8, E>(E::Busy));
        assert_eq!(r.result, Err(E::Busy));
        assert_eq!(r.tries, 1000);
        assert!(r.waited_ms <= 2000);
        // ring 3's budget: 1000 ms of 5 ms pauses = 200 re-asks
        let c = Clock { t: Cell::new(0) };
        let r = retry_busy(RING3_BUSY_BUDGET, || Some(c.t.get()), || { c.t.set(c.t.get() + 5); true }, |e: &E| *e == E::Busy, || Err::<u8, E>(E::Busy));
        assert_eq!((r.tries, r.waited_ms), (200, 1000));
    }

    #[test]
    fn slow_inner_calls_spend_the_one_budget() {
        let c = Clock { t: Cell::new(0) };
        let r = retry_busy(BUSY_BUDGET, || Some(c.t.get()), || true, |e: &E| *e == E::Busy, || { c.t.set(c.t.get() + 500); Err::<u8, E>(E::Busy) });
        assert_eq!(r.result, Err(E::Busy));
        assert_eq!(r.tries, 4);
        assert!(r.waited_ms <= 2000 + 500);
    }

    #[test]
    fn the_try_cap_binds_when_the_clock_does_not_move() {
        let r = retry_busy(Budget { ms: 2000, tries: 5 }, || Some(0), || true, |e: &E| *e == E::Busy, || Err::<u8, E>(E::Busy));
        assert_eq!(r.tries, 5);
    }

    #[test]
    fn a_refused_pause_answers_busy_at_once() {
        let calls = Cell::new(0);
        let r = retry_busy(BUSY_BUDGET, || Some(0), || false, |e: &E| *e == E::Busy, || { calls.set(calls.get() + 1); Err::<u8, E>(E::Busy) });
        assert_eq!((r.result, r.tries, calls.get()), (Err(E::Busy), 0, 1));
    }

    #[test]
    fn no_clock_no_retry_and_a_clock_lost_mid_loop_stops() {
        let calls = Cell::new(0);
        let r = retry_busy(BUSY_BUDGET, || None, || true, |e: &E| *e == E::Busy, || { calls.set(calls.get() + 1); Err::<u8, E>(E::Busy) });
        assert_eq!((r.tries, calls.get()), (0, 1));
        let reads = Cell::new(0u32);
        let calls = Cell::new(0);
        let clock = || {
            reads.set(reads.get() + 1);
            if reads.get() > 3 { None } else { Some(0) }
        };
        let r = retry_busy(BUSY_BUDGET, clock, || true, |e: &E| *e == E::Busy, || { calls.set(calls.get() + 1); Err::<u8, E>(E::Busy) });
        assert_eq!((r.result, calls.get()), (Err(E::Busy), 3));
    }

    #[test]
    fn whole_read_over_a_retried_source() {
        let mut f = fake(9000);
        let busy_left = Cell::new(2u32);
        let mut src = FnSource(|off: u64, len: usize| {
            retry_busy(BUSY_BUDGET, || Some(0), || true, |e: &E| *e == E::Busy, || {
                if off == 4096 && busy_left.get() > 0 {
                    busy_left.set(busy_left.get() - 1);
                    return Err(E::Busy);
                }
                f.read_at(off, len)
            })
            .result
        });
        let got = read_whole(&mut src, 9000, 1 << 20, 4096).unwrap();
        assert_eq!(got, (0..9000).map(|i| i as u8).collect::<Vec<_>>());
    }
}
