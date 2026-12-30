// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620): the steps the decoders' loops take, counted by the crate's own tests and by nothing else. A
//! hostile file's cost is a number here, the same on any machine; the `tests/sizes_*` runner's clock only stops a hang.

#[cfg(not(test))]
#[inline(always)]
pub(crate) fn tick(_: u64) {}

#[cfg(test)]
pub(crate) use counted::tick;

#[cfg(test)]
mod counted {
    use crate::jpeg;
    use alloc::vec::Vec;
    use alloc::vec;
    use std::cell::Cell;

    std::thread_local!(static STEPS: Cell<u64> = const { Cell::new(0) });

    pub(crate) fn tick(n: u64) {
        STEPS.with(|s| s.set(s.get() + n));
    }

    fn steps<T>(f: impl FnOnce() -> T) -> (T, u64) {
        STEPS.with(|s| s.set(0));
        let t = f();
        (t, STEPS.with(|s| s.get()))
    }

    fn seg(m: u8, b: &[u8]) -> Vec<u8> {
        [&[0xFF, m][..], &(b.len() as u16 + 2).to_be_bytes(), b].concat()
    }
    /// A one-component progressive frame whose one AC code is `0` = the end of a band run of 16,384 blocks and more.
    fn progressive(side: u16) -> Vec<u8> {
        let sof = [&[8][..], &side.to_be_bytes(), &side.to_be_bytes(), &[1, 1, 0x11, 0]].concat();
        let dht = [&[0x10, 1][..], &[0; 15], &[0xE0]].concat();
        [vec![0xFF, 0xD8], seg(0xDB, &[&[0][..], &[1; 64]].concat()), seg(0xC4, &dht), seg(0xC2, &sof)].concat()
    }
    fn scans(side: u16, before: &[u8], ah_al: u8, data: &[u8], n: usize) -> Vec<u8> {
        let scan = [seg(0xDA, &[1, 1, 0, 1, 63, ah_al]), data.to_vec()].concat();
        [progressive(side), before.to_vec(), scan.repeat(n), vec![0xFF, 0xD9]].concat()
    }
    /// Three runs of 27,306 blocks: 0 10101010101010, three times.
    const RUNS: [u8; 6] = [0x55, 0x54, 0xAA, 0xA9, 0x55, 0x57];

    /// A scan costs its bytes: less than a step for each byte of the file, whatever the picture's blocks (65,536 here).
    #[test]
    fn a_scan_costs_its_data() {
        for (name, b) in [
            ("empty scans", scans(2048, &[], 0, &[], 2_000)),
            ("runs of empty blocks", scans(2048, &[], 0, &RUNS, 2_000)),
            ("a restart interval that never comes", scans(2048, &seg(0xDD, &[0, 1]), 0, &[0x2A, 0xAA], 2_000)),
        ] {
            let (r, n) = steps(|| jpeg::decode(&b));
            assert_eq!(r.unwrap().width, 2048, "{name}");
            assert!(n <= b.len() as u64, "{name}: {n} steps for {} bytes", b.len());
        }
    }

    /// Refinements walk every block they pass; they are refused at sixteen walks of the picture and 64 for a byte.
    #[test]
    fn refinements_are_counted() {
        let b = scans(1024, &[], 0x10, &RUNS, 2_000);
        let (r, n) = steps(|| jpeg::decode(&b));
        assert_eq!(r.map(|i| i.width), Err(crate::Error::OverBudget(crate::Limit::Work)));
        assert!(n <= (1024 * 1024 * 16 + b.len() as u64 * 64) * 2, "{n} steps");
    }

    #[test]
    fn a_profile_in_pieces_is_added_up_a_few_times() {
        let b = [progressive(8), seg(0xE2, b"ICC_PROFILE\0\x01\x01x").repeat(20_000), seg(0xDA, &[1, 1, 0, 1, 63, 0]), vec![0xFF, 0xD9]].concat();
        let (r, n) = steps(|| jpeg::decode(&b));
        assert_eq!(r.unwrap().width, 8);
        assert!(n <= b.len() as u64, "{n} steps for {} bytes", b.len());
    }

    /// The inflater stops at the byte past the cap.
    #[test]
    fn a_strip_of_one_byte_inflates_two() {
        let z = crate::deflate::compress(&vec![0; 1 << 20]).unwrap();
        let (r, n) = steps(|| crate::zlib_decompress(&z, 1));
        assert_eq!((r.unwrap(), n), (vec![0], 2));
    }

    /// Dynamic blocks of nothing, about twelve bytes each: the tables of a few are made, then the stream is refused.
    #[test]
    fn blocks_of_nothing_are_refused() {
        let mut bits: Vec<u8> = Vec::new();
        let mut put = |v: u32, n: u32| (0..n).for_each(|i| bits.push((v >> i & 1) as u8));
        put(0x0178, 16);
        for _ in 0..20_000 {
            put(0b100, 3); // not the last, dynamic
            put(0, 5); // 257 literal codes
            put(1, 5); // 2 distance codes
            put(14, 4); // 18 code lengths, in the order 16 17 18 0 8 7 9 6 10 5 11 4 12 3 13 2 14 1
            for l in [0u32, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1] {
                put(l, 3);
            }
            // The codes: `1` = 0, `18` = 1. Symbols 0 and 256 and both distances have a code of one bit.
            put(0, 1);
            put(1, 1);
            put(127, 7); // 138 zeros
            put(1, 1);
            put(106, 7); // 117 more
            put(0, 1);
            put(0, 1);
            put(0, 1);
            put(1, 1); // the end of the block
        }
        let z: Vec<u8> = bits.chunks(8).map(|c| c.iter().rev().fold(0, |a, b| a << 1 | b)).collect();
        let (r, n) = steps(|| crate::zlib_decompress(&z, 10));
        assert_eq!(r, Err(crate::Error::Inflate(crate::inflate::InflateError::BadBlock)));
        assert!(n <= (4096 + z.len() as u64 / 32 + 1) * 512, "{n} steps");
    }
}
