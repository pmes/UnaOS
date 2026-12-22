// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CRC-32/ISO-HDLC (the gzip and PNG CRC: reflected polynomial `0xEDB88320`, init all-ones, final
//! complement) as a streaming state. This is the kernel's `hash::Crc32`, restated here so the moved
//! `inflate` keeps its gzip-trailer check without reaching back into the kernel: same table, same
//! three-call API, same answers.

const TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

/// THUMB-FIRST-SCREEN (SR1616): `EIGHT[k][b]` is what byte `b` leaves after `k` more bytes, so eight bytes go through
/// at once (8 KiB of read-only data; the same CRC).
static EIGHT: [[u32; 256]; 8] = {
    let mut t = [TABLE; 8];
    let mut k = 1;
    while k < 8 {
        let mut i = 0;
        while i < 256 {
            t[k][i] = (t[k - 1][i] >> 8) ^ TABLE[(t[k - 1][i] & 0xFF) as usize];
            i += 1;
        }
        k += 1;
    }
    t
};

/// A running CRC-32.
pub struct Crc32 {
    crc: u32,
}

impl Crc32 {
    pub fn new() -> Self {
        Self { crc: 0xFFFF_FFFF }
    }

    pub fn update(&mut self, data: &[u8]) {
        let mut crc = self.crc;
        let (eights, rest) = data.as_chunks::<8>();
        for c in eights {
            let lo = crc ^ u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
            let t = |k: usize, b: u32| EIGHT[k][(b & 0xFF) as usize];
            crc = t(7, lo) ^ t(6, lo >> 8) ^ t(5, lo >> 16) ^ t(4, lo >> 24) ^ t(3, c[4] as u32) ^ t(2, c[5] as u32) ^ t(1, c[6] as u32) ^ t(0, c[7] as u32);
        }
        for &b in rest {
            crc = (crc >> 8) ^ TABLE[((crc ^ b as u32) & 0xFF) as usize];
        }
        self.crc = crc;
    }

    pub fn finish(&self) -> u32 {
        !self.crc
    }
}

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

/// CRC-32 of `data` in one call.
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = Crc32::new();
    c.update(data);
    c.finish()
}

#[cfg(test)]
mod tests {
    #[test]
    fn check_value() {
        // The CRC catalogue's check value for CRC-32/ISO-HDLC.
        assert_eq!(super::crc32(b"123456789"), 0xCBF4_3926);
    }
    #[test]
    fn eight_at_a_time_is_the_same_crc() {
        let d: std::vec::Vec<u8> = (0..300u32).map(|i| (i * i * 7 + 3) as u8).collect();
        for n in 0..d.len() {
            let mut one = super::Crc32::new();
            d[..n].iter().for_each(|&b| one.update(&[b]));
            assert_eq!(super::crc32(&d[..n]), one.finish(), "{n}");
        }
    }
}
