// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The test-side CCITT ENCODER (T.4 4.2.1 / 4.2.2, T.6 2.2) of tests/fax.rs, shared with tests/scans.rs.

use pdf_core::filters::ccitt;

pub struct BitW {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl BitW {
    pub fn new() -> Self {
        BitW { out: Vec::new(), acc: 0, n: 0 }
    }
    pub fn put(&mut self, (code, len): (u16, u8)) {
        self.acc = (self.acc << len) | code as u64;
        self.n += len as u32;
        while self.n >= 8 {
            self.out.push((self.acc >> (self.n - 8)) as u8);
            self.n -= 8;
        }
        self.acc &= (1 << self.n) - 1;
    }
    pub fn align(&mut self) {
        if self.n > 0 {
            self.put((0, (8 - self.n) as u8));
        }
    }
    pub fn finish(mut self) -> Vec<u8> {
        self.align();
        self.out
    }
}

pub fn put_run(w: &mut BitW, mut run: usize, black: bool) {
    let (term, makeup) = if black { (&ccitt::BLACK_TERM, &ccitt::BLACK_MAKEUP) } else { (&ccitt::WHITE_TERM, &ccitt::WHITE_MAKEUP) };
    while run > 2560 {
        w.put(ccitt::EXT_MAKEUP[12]);
        run -= 2560;
    }
    if run >= 64 {
        let m = run / 64 * 64;
        w.put(if m >= 1792 { ccitt::EXT_MAKEUP[(m - 1792) / 64] } else { makeup[m / 64 - 1] });
        run -= m;
    }
    w.put(term[run]);
}

/// The changing elements of a row of pixels (true = black), white first.
pub fn changes(row: &[bool]) -> Vec<usize> {
    let mut c = Vec::new();
    let mut prev = false;
    for (x, &p) in row.iter().enumerate() {
        if p != prev {
            c.push(x);
            prev = p;
        }
    }
    c
}

pub fn enc_1d(w: &mut BitW, row: &[bool]) {
    let mut at = 0;
    let mut black = false;
    for c in changes(row).into_iter().chain([row.len()]) {
        put_run(w, c - at, black);
        at = c;
        black = !black;
    }
}

pub fn enc_2d(w: &mut BitW, row: &[bool], refl: &[usize]) {
    let cols = row.len();
    let cur = changes(row);
    let mut a0: isize = -1;
    let mut black = false;
    while a0 < cols as isize {
        let ai = cur.iter().position(|&c| c as isize > a0);
        let a1 = ai.map_or(cols, |i| cur[i]);
        let a2 = ai.and_then(|i| cur.get(i + 1).copied()).unwrap_or(cols);
        let bi = (0..refl.len()).find(|&i| refl[i] as isize > a0 && (i % 2 == 1) == black);
        let b1 = bi.map_or(cols, |i| refl[i]);
        let b2 = bi.and_then(|i| refl.get(i + 1).copied()).unwrap_or(cols);
        if b2 < a1 {
            w.put(ccitt::PASS);
            a0 = b2 as isize;
        } else if (a1 as isize - b1 as isize).abs() <= 3 {
            w.put(ccitt::VERTICAL[(a1 as isize - b1 as isize + 3) as usize]);
            a0 = a1 as isize;
            black = !black;
        } else {
            w.put(ccitt::HORIZONTAL);
            put_run(w, a1 - a0.max(0) as usize, black);
            put_run(w, a2 - a1, !black);
            a0 = a2 as isize;
        }
    }
}

/// Encode `rows` with /K `k`; `eol` writes an EOL before each row, `align` byte-aligns each row (before its EOL),
/// `end` writes RTC (K >= 0) or EOFB (K < 0).
pub fn ccitt_encode(rows: &[Vec<bool>], k: i64, eol: bool, align: bool, end: bool) -> Vec<u8> {
    let mut w = BitW::new();
    let mut refl: Vec<usize> = Vec::new();
    for (y, row) in rows.iter().enumerate() {
        if align {
            w.align();
        }
        if eol {
            w.put(ccitt::EOL);
        }
        let two_d = if k > 0 {
            let two = y as i64 % k != 0;
            w.put((!two as u16, 1));
            two
        } else {
            k < 0
        };
        if two_d { enc_2d(&mut w, row, &refl) } else { enc_1d(&mut w, row) }
        refl = changes(row);
    }
    if end {
        let n = if k < 0 { 2 } else { 6 };
        for _ in 0..n {
            w.put(ccitt::EOL);
            if k > 0 {
                w.put((1, 1));
            }
        }
    }
    w.finish()
}

/// Rows of pixels packed as the decoder writes them (black = 0 unless `black_is_1`).
pub fn pack(rows: &[Vec<bool>], black_is_1: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for r in rows {
        let mut row = vec![if black_is_1 { 0u8 } else { 0xFF }; r.len().div_ceil(8)];
        for (x, &p) in r.iter().enumerate() {
            if p {
                if black_is_1 { row[x / 8] |= 0x80 >> (x % 8) } else { row[x / 8] &= !(0x80 >> (x % 8)) }
            }
        }
        out.extend(row);
    }
    out
}
