// SPDX-License-Identifier: LGPL-3.0-or-later
//! THUMB-FIRST-SCREEN (LEDGER SR1616), K3: the table inflater against the bit-by-bit one it replaced
//! (`oracle/inflate_before.rs`), stream for stream: the same output bytes, the same error, the same report, and the
//! same count of source bytes pulled at EVERY output byte and at the return (a git pack and an HTTP body go on past the
//! stream: a byte pulled ahead is a byte stolen from what follows). Over generated streams of every block type with
//! random code tables (codes up to 15 bits), ending at each bit offset of a byte, each followed by bytes that are not
//! its own; cut at every length; with bits flipped; and with a sink that refuses at a random byte.

extern crate alloc;
mod crc {
    pub use pixel_core::crc::Crc32;
}
#[path = "oracle/inflate_before.rs"]
#[allow(dead_code)]
mod before;

use pixel_core::inflate as after;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 16) as usize % n
    }
}

/// An LSB-first bit writer.
#[derive(Default)]
struct W {
    out: Vec<u8>,
    n: usize,
}
impl W {
    fn bits(&mut self, v: u32, n: u32) {
        for i in 0..n {
            if self.n % 8 == 0 {
                self.out.push(0);
            }
            *self.out.last_mut().unwrap() |= ((v >> i & 1) as u8) << (self.n % 8);
            self.n += 1;
        }
    }
    /// A Huffman code: its bits most significant first.
    fn code(&mut self, c: (u32, u32)) {
        for i in (0..c.1).rev() {
            self.bits(c.0 >> i & 1, 1);
        }
    }
}

/// The canonical codes of `lengths`: (code, length), length 0 for none.
fn codes(lengths: &[u8]) -> Vec<(u32, u32)> {
    let mut next = [0u32; 17];
    let mut count = [0u32; 17];
    lengths.iter().filter(|&&l| l > 0).for_each(|&l| count[l as usize] += 1);
    for l in 1..16 {
        next[l + 1] = (next[l] + count[l]) << 1;
    }
    lengths
        .iter()
        .map(|&l| {
            let c = next[l as usize];
            next[l as usize] += 1;
            (c, l as u32)
        })
        .collect()
}

/// Random complete code lengths for `used` of `n` symbols, at most `max` bits: a leaf split at random until there are enough.
fn lengths(r: &mut Rng, n: usize, must: &[usize], used: usize, max: u8) -> Vec<u8> {
    let mut leaves = vec![1u8, 1];
    while leaves.len() < used {
        // Splitting the newest leaf often makes deep trees (codes past the table's 9 bits).
        let i = if r.below(3) > 0 { leaves.len() - 1 } else { r.below(leaves.len()) };
        let i = if leaves[i] < max { i } else { leaves.iter().position(|&l| l < max).unwrap() };
        let l = leaves.remove(i) + 1;
        leaves.push(l);
        leaves.push(l);
    }
    let mut syms: Vec<usize> = must.to_vec();
    while syms.len() < used {
        let s = r.below(n);
        if !syms.contains(&s) {
            syms.push(s);
        }
    }
    let mut out = vec![0u8; n];
    for &s in &syms {
        out[s] = leaves.swap_remove(r.below(leaves.len()));
    }
    out
}

const LEN: [(u32, u32); 29] = [
    (3, 0), (4, 0), (5, 0), (6, 0), (7, 0), (8, 0), (9, 0), (10, 0), (11, 1), (13, 1), (15, 1), (17, 1), (19, 2), (23, 2), (27, 2), (31, 2), (35, 3), (43, 3), (51, 3),
    (59, 3), (67, 4), (83, 4), (99, 4), (115, 4), (131, 5), (163, 5), (195, 5), (227, 5), (258, 0),
];
const DIST: [(u32, u32); 30] = [
    (1, 0), (2, 0), (3, 0), (4, 0), (5, 1), (7, 1), (9, 2), (13, 2), (17, 3), (25, 3), (33, 4), (49, 4), (65, 5), (97, 5), (129, 6), (193, 6), (257, 7), (385, 7), (513, 8),
    (769, 8), (1025, 9), (1537, 9), (2049, 10), (3073, 10), (4097, 11), (6145, 11), (8193, 12), (12289, 12), (16385, 13), (24577, 13),
];

/// One random bare DEFLATE stream of `blocks` blocks of about `syms` symbols, and the bytes it says.
fn stream(r: &mut Rng, blocks: usize, syms: usize) -> (W, Vec<u8>) {
    let (mut w, mut said) = (W::default(), Vec::<u8>::new());
    for b in 0..blocks {
        w.bits((b + 1 == blocks) as u32, 1);
        let kind = r.below(5).min(2) as u32;
        w.bits(kind, 2);
        if kind == 0 {
            while w.n % 8 != 0 {
                w.bits(r.below(2) as u32, 1); // the padding is anything
            }
            let n = r.below(syms * 2) as u32;
            w.bits(n, 16);
            w.bits(!n & 0xFFFF, 16);
            for _ in 0..n {
                let v = r.below(256) as u32;
                w.bits(v, 8);
                said.push(v as u8);
            }
            continue;
        }
        let (lit, dist) = if kind == 1 {
            let l: Vec<u8> = (0..288).map(|i| match i { 0..=143 => 8, 144..=255 => 9, 256..=279 => 7, _ => 8 }).collect();
            (l, vec![5u8; 32])
        } else {
            let used = 3 + r.below(200);
            let must = [256, 257 + r.below(29), r.below(256)];
            let lit = lengths(r, 286, &must, used, 15);
            let dist = match r.below(6) {
                0 => vec![0u8; 1], // literals only: no distance code at all
                1 => vec![1u8; 1], // the one legal incomplete table
                _ => { let u = 2 + r.below(28); lengths(r, 30, &[0], u, 15) }
            };
            // The two tables' lengths back to back, through a code-length code of 4 and 5 bits (complete: 13 x 4 + 6 x 5).
            let cl: Vec<u8> = (0..19).map(|i| if i < 13 { 4 } else { 5 }).collect();
            let cc = codes(&cl);
            w.bits(286 - 257, 5);
            w.bits(dist.len() as u32 - 1, 5);
            w.bits(15, 4);
            for s in [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15] {
                w.bits(cl[s] as u32, 3);
            }
            let all: Vec<u8> = lit.iter().chain(&dist).copied().collect();
            let mut i = 0;
            while i < all.len() {
                let run = all[i..].iter().take_while(|&&l| l == all[i]).count();
                if all[i] == 0 && run >= 3 && r.below(4) > 0 {
                    let n = run.min(138);
                    if n >= 11 { w.code(cc[18]); w.bits(n as u32 - 11, 7) } else { w.code(cc[17]); w.bits(n as u32 - 3, 3) }
                    i += n;
                } else if i > 0 && all[i] == all[i - 1] && run >= 3 && r.below(4) > 0 {
                    let n = run.min(6);
                    w.code(cc[16]);
                    w.bits(n as u32 - 3, 2);
                    i += n;
                } else {
                    w.code(cc[all[i] as usize]);
                    i += 1;
                }
            }
            (lit, dist)
        };
        let (lc, dc) = (codes(&lit), codes(&dist));
        let lits: Vec<usize> = (0..256).filter(|&s| lit[s] > 0).collect();
        let lens: Vec<usize> = (257..286).filter(|&s| lit[s] > 0).collect();
        let dists: Vec<usize> = (0..dist.len().min(30)).filter(|&s| dist[s] > 0).collect();
        for _ in 0..r.below(syms) + 1 {
            let reach: Vec<usize> = dists.iter().copied().filter(|&d| (DIST[d].0 + (1 << DIST[d].1) - 1) as usize <= said.len().min(32768)).collect();
            if r.below(3) == 0 && !reach.is_empty() && !lens.is_empty() {
                let (l, d) = (lens[r.below(lens.len())], reach[r.below(reach.len())]);
                let (le, de) = (r.below(1 << LEN[l - 257].1) as u32, r.below(1 << DIST[d].1) as u32);
                w.code(lc[l]);
                w.bits(le, LEN[l - 257].1);
                w.code(dc[d]);
                w.bits(de, DIST[d].1);
                let far = (DIST[d].0 + de) as usize;
                for _ in 0..LEN[l - 257].0 + le {
                    said.push(said[said.len() - far]);
                }
            } else {
                let s = lits[r.below(lits.len())];
                w.code(lc[s]);
                said.push(s as u8);
            }
        }
        w.code(lc[256]);
    }
    (w, said)
}

/// What a caller can see of a run.
#[derive(Debug, PartialEq)]
struct Seen {
    out: Vec<u8>,
    /// The source bytes pulled when each output byte arrived.
    at: Vec<usize>,
    pulled: usize,
    end: Result<(u64, u64, u32), String>,
}

macro_rules! run {
    ($m:ident, $door:ident, $sum:expr, $data:expr, $refuse:expr) => {{
        use std::cell::Cell;
        struct Src<'a>(&'a [u8], &'a Cell<usize>);
        impl $m::ByteSource for Src<'_> {
            fn next(&mut self) -> Option<u8> {
                let i = self.1.get();
                self.1.set(i + 1);
                self.0.get(i).copied()
            }
        }
        struct Out<'a>(Vec<u8>, Vec<usize>, &'a Cell<usize>, usize);
        impl $m::Sink for Out<'_> {
            fn push(&mut self, b: u8) -> Result<(), ()> {
                if self.0.len() == self.3 {
                    return Err(());
                }
                self.0.push(b);
                self.1.push(self.2.get());
                Ok(())
            }
        }
        let n = Cell::new(0);
        let mut out = Out(Vec::new(), Vec::new(), &n, $refuse);
        let r = $m::$door(&mut Src($data, &n), &mut out);
        let end = r.map(|r| (r.uncompressed, r.compressed, $sum(&r))).map_err(|e| format!("{e:?}"));
        Seen { out: out.0, at: out.1, pulled: n.get(), end }
    }};
}

/// The in-memory road: a source that shows what is ahead, a sink that takes all.
struct Slice<'a>(&'a [u8], usize);
impl after::ByteSource for Slice<'_> {
    fn next(&mut self) -> Option<u8> {
        self.1 += 1;
        self.0.get(self.1 - 1).copied()
    }
    fn ahead(&self) -> &[u8] {
        self.0.get(self.1..).unwrap_or(&[])
    }
    fn skip(&mut self, n: usize) {
        assert!(n <= self.ahead().len(), "never past what was shown");
        self.1 += n;
    }
}
struct All(Vec<u8>);
impl after::Sink for All {
    const TAKES_ALL: bool = true;
    fn push(&mut self, b: u8) -> Result<(), ()> {
        self.0.push(b);
        Ok(())
    }
    fn push_slice(&mut self, b: &[u8]) -> Result<(), ()> {
        self.0.extend_from_slice(b);
        Ok(())
    }
}

/// The same run on the in-memory road ends with the same output, error, report and pulls.
macro_rules! slice_road {
    ($door:ident, $sum:expr, $data:expr, $want:expr, $what:expr) => {{
        let (mut src, mut out) = (Slice($data, 0), All(Vec::new()));
        let end = after::$door(&mut src, &mut out).map(|r| (r.uncompressed, r.compressed, $sum(&r))).map_err(|e| format!("{e:?}"));
        assert!(out.0 == $want.out && src.1 == $want.pulled && end == $want.end, "{}: the slice road {end:?} pulled {} out {}, before {:?} pulled {} out {}", $what, src.1, out.0.len(), $want.end, $want.pulled, $want.out.len());
    }};
}

fn same(data: &[u8], refuse: usize, what: &str) -> Seen {
    let a = run!(before, inflate_raw, |_: &before::RawReport| 0, data, refuse);
    let b = run!(after, inflate_raw, |_: &after::RawReport| 0, data, refuse);
    assert!(a == b, "{what}: before {:?} pulled {} out {}, after {:?} pulled {} out {}", a.end, a.pulled, a.out.len(), b.end, b.pulled, b.out.len());
    if refuse > data.len() * 1100 {
        slice_road!(inflate_raw, |_: &after::RawReport| 0, data, a, what);
    }
    b
}

#[test]
fn inflate_same_output_errors_and_pulls_as_the_bit_by_bit_one() {
    let mut r = Rng(0x5EED_1608);
    let mut offsets = [0usize; 8];
    let (mut bytes, mut longest) = (0usize, 0usize);
    for k in 0..400 {
        let blocks = 1 + r.below(4);
        let syms = [20, 300, 3000][k % 3];
        let (w, said) = stream(&mut r, blocks, syms);
        offsets[w.n % 8] += 1;
        let own = w.out.len();
        let mut data = w.out;
        data.extend((0..24).map(|_| r.below(256) as u8)); // what follows the stream is not the stream's
        let s = same(&data, usize::MAX, &format!("stream {k}"));
        assert_eq!(s.out, said, "stream {k}: what the generator wrote");
        assert_eq!((s.pulled, s.end), (own, Ok((said.len() as u64, own as u64, 0))), "stream {k}: nothing past its last byte");
        bytes += said.len();
        longest = longest.max(said.len());
        // Bits flipped anywhere: whatever the old one says, the new one says.
        for _ in 0..12 {
            let mut bad = data.clone();
            for _ in 0..1 + r.below(3) {
                let i = r.below(own);
                bad[i] ^= 1 << r.below(8);
            }
            same(&bad, usize::MAX, &format!("stream {k} flipped"));
        }
        // A sink that refuses at a random byte.
        if !said.is_empty() {
            let at = r.below(said.len());
            assert_eq!(same(&data, at, &format!("stream {k} refused at {at}")).end, Err("SinkRejected".into()));
        }
    }
    println!("MEASURE inflate differential: 400 streams, {bytes} B said, longest {longest} B, ending at each bit offset {offsets:?}");
    assert!(offsets.iter().all(|&n| n >= 20), "every end offset covered: {offsets:?}");
}

#[test]
fn inflate_cut_at_every_byte_is_the_same_refusal() {
    let mut r = Rng(0xC07);
    for k in 0..24 {
        let (w, _) = stream(&mut r, 3, 60);
        for cut in 0..w.out.len() {
            let s = same(&w.out[..cut], usize::MAX, &format!("stream {k} cut at {cut}"));
            assert_eq!(s.end, Err("TruncatedInput".into()));
            assert_eq!(s.pulled, cut + 1, "asked once past the end");
        }
    }
}

#[test]
fn inflate_random_bytes_are_the_same() {
    let mut r = Rng(0xBAD);
    for k in 0..20_000 {
        let n = 1 + r.below(200);
        let mut d: Vec<u8> = (0..n).map(|_| r.below(256) as u8).collect();
        d[0] = d[0] & !6 | [2u8, 4, 4, 0][k % 4]; // the block type: fixed, dynamic, stored
        same(&d, usize::MAX, &format!("random {k}"));
    }
}

#[test]
fn inflate_the_containers_are_the_same() {
    // gzip and zlib around the same streams: the headers, the checksums (gzip's CRC, zlib's Adler over runs), and what
    // each pulled, with the trailer right and with a bit of it wrong.
    let mut r = Rng(0x617A);
    for k in 0..60 {
        let (w, said) = stream(&mut r, 3, 4000);
        let mut gz = vec![0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 3];
        gz.extend(&w.out);
        gz.extend(pixel_core::crc::crc32(&said).to_le_bytes());
        gz.extend((said.len() as u32).to_le_bytes());
        let mut z = vec![0x78, 0x01];
        z.extend(&w.out);
        let (mut a, mut b) = (1u32, 0u32);
        for &c in &said {
            a = (a + c as u32) % 65521;
            b = (b + a) % 65521;
        }
        z.extend((b << 16 | a).to_be_bytes());
        for flip in [None, Some(r.below(4))] {
            let (mut g2, mut z2) = (gz.clone(), z.clone());
            if let Some(i) = flip {
                let (n, m) = (g2.len(), z2.len());
                g2[n - 1 - i] ^= 0x10;
                z2[m - 1 - i] ^= 0x10;
            }
            g2.extend([1, 2, 3]);
            z2.extend([1, 2, 3]);
            let (x, y) = (run!(before, gunzip, |r: &before::GzipReport| r.crc, &g2, usize::MAX), run!(after, gunzip, |r: &after::GzipReport| r.crc, &g2, usize::MAX));
            assert!(x == y, "gzip {k} {flip:?}: {:?} {:?}", x.end, y.end);
            assert_eq!(y.end.is_ok(), flip.is_none());
            slice_road!(gunzip, |r: &after::GzipReport| r.crc, &g2, x, "gzip");
            let (x, y) = (run!(before, zlib_inflate, |r: &before::ZlibReport| r.adler, &z2, usize::MAX), run!(after, zlib_inflate, |r: &after::ZlibReport| r.adler, &z2, usize::MAX));
            assert!(x == y, "zlib {k} {flip:?}: {:?} {:?}", x.end, y.end);
            assert_eq!(y.end.is_ok(), flip.is_none());
            slice_road!(zlib_inflate, |r: &after::ZlibReport| r.adler, &z2, x, "zlib");
        }
    }
}

/// The fast slice sink (`zlib_decompress`) says the same bytes, whole and capped.
#[test]
fn inflate_the_slice_road_is_the_same() {
    let mut r = Rng(0x51);
    for _ in 0..40 {
        let (_, said) = stream(&mut r, 3, 5000);
        let z = pixel_core::deflate::compress(&said).unwrap();
        assert_eq!(pixel_core::zlib_decompress(&z, said.len()).unwrap(), said);
        let cap = r.below(said.len() + 1);
        assert_eq!(pixel_core::zlib_decompress(&z, cap).unwrap(), said[..cap]);
    }
}

/// The output budget holds inside a run: exactly MAX_OUTPUT bytes reach the sink, then the refusal.
#[test]
fn inflate_the_output_budget_stops_inside_a_run() {
    struct Src(Vec<u8>, usize);
    impl after::ByteSource for Src {
        fn next(&mut self) -> Option<u8> {
            self.1 += 1;
            self.0.get(self.1 - 1).copied()
        }
    }
    struct Count(u64);
    impl after::Sink for Count {
        fn push(&mut self, _: u8) -> Result<(), ()> {
            self.0 += 1;
            Ok(())
        }
        fn push_slice(&mut self, b: &[u8]) -> Result<(), ()> {
            self.0 += b.len() as u64;
            Ok(())
        }
    }
    struct Total(u64);
    impl after::Sink for Total {
        const TAKES_ALL: bool = true;
        fn push(&mut self, _: u8) -> Result<(), ()> {
            self.0 += 1;
            Ok(())
        }
        fn push_slice(&mut self, b: &[u8]) -> Result<(), ()> {
            self.0 += b.len() as u64;
            Ok(())
        }
    }
    // Fixed tables: one literal, then runs of 258 at distance 1 (13 bits each) past the budget.
    let lit = codes(&(0..288).map(|i| match i { 0..=143 => 8, 144..=255 => 9, 256..=279 => 7, _ => 8 }).collect::<Vec<u8>>());
    let mut w = W::default();
    w.bits(1, 1);
    w.bits(1, 2);
    w.code(lit[7]);
    for _ in 0..after::MAX_OUTPUT / 258 + 1 {
        w.code(lit[285]);
        w.code((0, 5));
    }
    w.code(lit[256]);
    let mut all = Total(0);
    let r = after::inflate_raw(&mut Slice(&w.out, 0), &mut all).map(|r| r.uncompressed);
    assert_eq!((r, all.0), (Err(after::InflateError::OutputBudget), after::MAX_OUTPUT), "the slice road");
    let mut n = Count(0);
    let r = after::inflate_raw(&mut Src(w.out, 0), &mut n).map(|r| r.uncompressed);
    assert_eq!((r, n.0), (Err(after::InflateError::OutputBudget), after::MAX_OUTPUT));
}
