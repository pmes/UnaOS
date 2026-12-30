// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10625): what is read of a file is about the file, whichever way its rows lie, and is charged; a small
//! picture is shown on a heap in use; a TIFF that is not read says which kind it is.

#[path = "sizes_kit/mod.rs"]
mod sizes_kit;
use pixel_core::{Budget, Error, Heap, Limit, Source, decode_reduced_from, decode_reduced_within, show_on};
use sizes_kit::within;
use std::cell::Cell;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// A file of `len` bytes that begins with these; the rest is zeros. Counts what is read of it, and how often.
struct File<'a> {
    b: &'a [u8],
    len: u64,
    bytes: Cell<u64>,
    reads: Cell<u64>,
}
impl<'a> File<'a> {
    fn new(b: &'a [u8], len: u64) -> Self {
        File { b, len: len.max(b.len() as u64), bytes: Cell::new(0), reads: Cell::new(0) }
    }
}
impl Source for File<'_> {
    fn len(&self) -> u64 {
        self.len
    }
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        self.bytes.set(self.bytes.get() + out.len() as u64);
        self.reads.set(self.reads.get() + 1);
        out.fill(0);
        let from = &self.b[(at as usize).min(self.b.len())..];
        let n = from.len().min(out.len());
        out[..n].copy_from_slice(&from[..n]);
        at + out.len() as u64 <= self.len
    }
}

/// A BMP of 24 bits, its rows from the last to the first unless `down`.
fn bmp(w: usize, h: usize, down: bool) -> Vec<u8> {
    let row = (w * 3).next_multiple_of(4);
    let mut b = b"BM".to_vec();
    b.extend(((54 + row * h) as u32).to_le_bytes());
    b.extend([0; 4]);
    b.extend(54u32.to_le_bytes());
    b.extend(40u32.to_le_bytes());
    b.extend((w as i32).to_le_bytes());
    b.extend((if down { -(h as i32) } else { h as i32 }).to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(24u16.to_le_bytes());
    b.resize(54, 0);
    b.extend((0..row * h).map(|i| (i * 7 + i / 251) as u8));
    b
}

/// A TIFF of `w x h` grey bytes whose strips are one row each, at `places`.
fn tiff(w: u32, comp: u32, places: &[u32]) -> Vec<u8> {
    let mut b = [b"II".to_vec(), 42u16.to_le_bytes().to_vec(), 8u32.to_le_bytes().to_vec()].concat();
    let tags = [(256u16, w, 1), (257, places.len() as u32, 1), (258, 8, 1), (259, comp, 1), (262, 1, 1), (273, 0, places.len() as u32), (277, 1, 1), (278, 1, 1)];
    let list = 8 + 2 + 12 * tags.len() as u32 + 4;
    b.extend((tags.len() as u16).to_le_bytes());
    for (t, v, n) in tags {
        b.extend(t.to_le_bytes());
        b.extend(4u16.to_le_bytes());
        b.extend(n.to_le_bytes());
        b.extend(if t == 273 && n > 1 { list } else { v }.to_le_bytes());
    }
    b.extend([0; 4]);
    places.iter().for_each(|p| b.extend(p.to_le_bytes()));
    b
}

/// P34: every shape of row, near and far from the window's size, is read once and to the bit, whichever way the rows lie.
#[test]
fn a_bmp_is_read_once_from_its_end_or_its_beginning() {
    for (w, h) in [(4000, 3000), (1, 9000), (85, 700), (90_000 / 3, 40), (65_535, 9), (1365, 401)] {
        for down in [false, true] {
            let b = bmp(w, h, down);
            let f = File::new(&b, 0);
            let budget = Budget::for_host();
            let r = decode_reduced_from(&f, (512, 512), &budget).unwrap();
            let whole = decode_reduced_within(&b, (512, 512), &budget).unwrap();
            assert!(r.px == whole.px, "{w}x{h} down={down}");
            let (bytes, reads, len) = (f.bytes.get(), f.reads.get(), b.len() as u64);
            eprintln!("{w}x{h} down={down}: file {len}, read {bytes} in {reads}");
            assert!(bytes <= len + (520 << 10), "{w}x{h} down={down}: {bytes} read of {len}");
            assert!(reads <= 16 + 2 * len / (256 << 10), "{w}x{h} down={down}: {reads} reads");
        }
    }
}

/// P34: rows a megabyte apart, each its own strip. A large file's are read a little at a time and paid for; a small file's come
/// to more than the file many times over, and are refused as work.
#[test]
fn far_strips_are_paid_for() {
    within("far_strips_are_paid_for", 120, 64, Vec::new, |_| {
        let heap = Heap { free: || 256 << 20, keep: 64 << 20, cap: 128 << 20 };
        for (len, most) in [(1u64 << 30, u64::MAX), (1 << 22, (16 << 22) + (16 << 20) + (1 << 20))] {
            let places: Vec<u32> = (0..65_535u64).map(|i| ((i * 1_000_003) % (len - 300_000) + 270_000) as u32).collect();
            let b = tiff(4, 1, &places);
            let f = File::new(&b, len);
            let budget = show_on(heap);
            let r = decode_reduced_from(&f, (1920, 1200), &budget);
            let (bytes, reads) = (f.bytes.get(), f.reads.get());
            eprintln!("file of {len}: {} read in {reads}, work {}, {:?}", bytes, budget.spent(), r.as_ref().map(|r| r.denom).err());
            assert!(bytes <= most.min(1 << 30), "{bytes} bytes read");
            assert!(budget.spent() >= bytes, "what is read is charged");
            if len == 1 << 22 {
                assert_eq!(r.err(), Some(Error::OverBudget(Limit::Work)));
            }
        }
    });
}

/// P35: `max(min(free/2, free - keep, cap), min(1 MiB, free - 4 MiB))`, and a small job leaves 4 MiB as it goes on.
#[test]
fn a_heap_in_use_still_shows_a_small_picture() {
    const K: usize = 1 << 10;
    const M: usize = 1 << 20;
    let pi = |free: fn() -> usize| Heap { free, keep: 16 << 20, cap: 16 << 20 };
    let of: [(fn() -> usize, usize); 9] = [
        (|| 48 * M, 16 * M),
        (|| 24 * M, 8 * M),
        (|| 17 * M + 4 * K, M + 4 * K),
        (|| 17 * M, M),
        (|| 16 * M, M),
        (|| 6 * M, M),
        (|| 4 * M + 512 * K, 512 * K),
        (|| 4 * M, 0),
        (|| 0, 0),
    ];
    for (free, room) in of {
        assert_eq!((pi(free).share(), show_on(pi(free)).room()), (room as u64, room as u64), "{} free", free());
    }
    // The heap is asked again: 6 MiB free bear a megabyte, 4.2 do not.
    let b = show_on(pi(|| 6 * M));
    assert!(b.zeroed(M - 4 * K).is_ok());
    thread_local!(static FREE: Cell<usize> = const { Cell::new(6 << 20) });
    let b = show_on(pi(|| FREE.get()));
    FREE.set(4 * M + 200 * K);
    assert_eq!(b.zeroed(300 * K).err(), Some(pixel_core::Over(Limit::Memory)));
    assert!(b.zeroed(100 * K).is_ok());
    for (w, h) in [(64, 64), (256, 256)] {
        let file = bmp(w, h, false);
        let r = decode_reduced_from(&File::new(&file, 0), (1920, 1200), &show_on(pi(|| 6 * M))).unwrap();
        assert_eq!((r.denom, r.width as usize, r.height as usize), (1, w, h));
    }
}

/// P40: what the TIFF reader does not read it names, though the camera raw reader is asked after it.
#[test]
fn a_tiff_that_is_not_read_says_why() {
    for whole in [false, true] {
        let b = tiff(4, 5, &[200, 204]);
        let b = [b, vec![0; 64]].concat();
        let f = File::new(&b, 0);
        let r = if whole { decode_reduced_within(&b, (64, 64), &Budget::for_host()) } else { decode_reduced_from(&f, (64, 64), &Budget::for_host()) };
        assert_eq!(r.err(), Some(Error::Unsupported("compressed TIFF")));
    }
}
