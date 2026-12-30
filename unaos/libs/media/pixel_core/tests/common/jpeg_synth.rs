// SPDX-License-Identifier: LGPL-3.0-or-later
// JPEG-DCT-SCALE (LEDGER SR1489): a small JPEG WRITER for the tests, so every JPEG a test needs is made in the test
// (no fetched files): baseline (SOF0) or progressive (SOF2: DC first and refine, AC first, spectral bands), any of
// 4:2:0 / 4:2:2 / 4:4:0 / 4:4:4 / grey / Adobe CMYK, restart intervals, an EXIF orientation, odd sizes. The FDCT is
// the float definition (T.81 A.3.3); the tables are Annex K's (K.1, K.2 scaled; K.3-K.6 Huffman). `dc_only` writes
// every block as its mean (no FDCT): the fast road for 100-megapixel files.
// (include!-able: no inner attributes; the includer allows dead code.)

/// What a component's sample is at (x, y) of its own plane, given the picture's size.
pub type Content = fn(usize, usize, usize, usize, usize) -> u8;

#[derive(Clone)]
pub struct Spec {
    pub w: usize,
    pub h: usize,
    /// (h, v) sampling of each component (1, 3 or 4 of them).
    pub sampling: Vec<(usize, usize)>,
    pub progressive: bool,
    /// PIXELSIZE (SR10620): a progressive one's AC comes in three passes, the last two refinements, as cameras' tools write.
    pub refine: bool,
    /// MCUs per restart interval (0: none).
    pub restart: usize,
    /// Adobe APP14 transform (Some(0): CMYK / RGB untouched; Some(2): YCCK).
    pub adobe: Option<u8>,
    pub orientation: Option<u8>,
    pub quality: u32,
    pub dc_only: bool,
    /// The sample of component `c` at (x, y) of a `w x h` picture (full-resolution coordinates).
    pub content: Content,
}

impl Spec {
    pub fn new(w: usize, h: usize, sampling: &[(usize, usize)], content: Content) -> Spec {
        Spec { w, h, sampling: sampling.to_vec(), progressive: false, refine: false, restart: 0, adobe: None, orientation: None, quality: 85, dc_only: false, content }
    }
}

pub const S420: &[(usize, usize)] = &[(2, 2), (1, 1), (1, 1)];
pub const S422: &[(usize, usize)] = &[(2, 1), (1, 1), (1, 1)];
pub const S440: &[(usize, usize)] = &[(1, 2), (1, 1), (1, 1)];
pub const S444: &[(usize, usize)] = &[(1, 1), (1, 1), (1, 1)];
pub const GREY: &[(usize, usize)] = &[(1, 1)];
pub const CMYK: &[(usize, usize)] = &[(1, 1), (1, 1), (1, 1), (1, 1)];

// ---- contents ----

pub fn hash(x: usize, y: usize, c: usize) -> u32 {
    let mut s = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ (c as u32).wrapping_mul(0xC2B2_AE3D);
    s ^= s >> 15;
    s = s.wrapping_mul(0x2C1B_3C6D);
    s ^= s >> 12;
    s
}
/// A photo-like picture: smooth light, a few hard edges, fine texture, saturated colour patches.
pub fn photo(c: usize, x: usize, y: usize, w: usize, h: usize) -> u8 {
    let (fx, fy) = (x as f64 / w.max(1) as f64, y as f64 / h.max(1) as f64);
    let light = 110.0 + 70.0 * (fx * 3.1).sin() * (fy * 2.3).cos();
    let edge = if (fx - 0.35).abs() < 0.12 && (fy - 0.6).abs() < 0.2 { 60.0 } else { 0.0 };
    let tex = (hash(x / 2, y / 2, 9) % 24) as f64 - 12.0;
    let v = match c {
        0 => light + edge + tex,
        1 => 128.0 + 50.0 * (fx * 6.0).sin() + if edge > 0.0 { -60.0 } else { 0.0 },
        2 => 128.0 + 45.0 * (fy * 5.0).cos() + if edge > 0.0 { 70.0 } else { 0.0 },
        _ => 100.0 + 80.0 * fx,
    };
    v.clamp(0.0, 255.0) as u8
}
pub fn gradient(c: usize, x: usize, y: usize, w: usize, h: usize) -> u8 {
    let v = (x * 255 / w.max(1) + y * 64 / h.max(1) + c * 40) % 256;
    v as u8
}
/// The adversarial picture: a 1-pixel checkerboard, opposite phases per component.
pub fn checker(c: usize, x: usize, y: usize, _w: usize, _h: usize) -> u8 {
    if (x + y + c) % 2 == 0 { 235 } else { 20 }
}
pub fn noise(c: usize, x: usize, y: usize, _w: usize, _h: usize) -> u8 {
    (hash(x, y, c) >> 24) as u8
}

// ---- tables ----

const ZZ: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23,
    30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
const QL: [u32; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35,
    55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];
const QC: [u32; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99, 47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];
const DC_L_BITS: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
const DC_C_BITS: [u8; 16] = [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0];
const DC_VALS: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
const AC_L_BITS: [u8; 16] = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d];
const AC_L_VALS: [u8; 162] = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1,
    0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39,
    0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75,
    0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7,
    0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8,
    0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
];
const AC_C_BITS: [u8; 16] = [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77];
const AC_C_VALS: [u8; 162] = [
    0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09,
    0x23, 0x33, 0x52, 0xf0, 0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38,
    0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74,
    0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5,
    0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6,
    0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
];

/// Annex C: (code, length) by symbol.
fn codes(bits: &[u8; 16], vals: &[u8]) -> [(u16, u8); 256] {
    let mut out = [(0u16, 0u8); 256];
    let (mut code, mut k) = (0u16, 0usize);
    for (l, &n) in bits.iter().enumerate() {
        for _ in 0..n {
            out[vals[k] as usize] = (code, l as u8 + 1);
            code += 1;
            k += 1;
        }
        code <<= 1;
    }
    out
}

struct Bw {
    out: Vec<u8>,
    acc: u32,
    n: u32,
}
impl Bw {
    fn put(&mut self, v: u32, len: u32) {
        for i in (0..len).rev() {
            self.acc = (self.acc << 1) | ((v >> i) & 1);
            self.n += 1;
            if self.n == 8 {
                let b = self.acc as u8;
                self.out.push(b);
                if b == 0xFF {
                    self.out.push(0);
                }
                self.acc = 0;
                self.n = 0;
            }
        }
    }
    fn align(&mut self) {
        while self.n != 0 {
            self.put(1, 1);
        }
    }
}

fn mag(v: i32) -> (u32, u32) {
    if v == 0 {
        return (0, 0);
    }
    let s = 32 - v.unsigned_abs().leading_zeros();
    let bits = if v < 0 { (v - 1) as u32 & ((1 << s) - 1) } else { v as u32 };
    (s, bits)
}

fn seg(out: &mut Vec<u8>, m: u8, body: &[u8]) {
    out.extend_from_slice(&[0xFF, m]);
    out.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(body);
}

/// Write `s` as a JPEG.
pub fn write(s: &Spec) -> Vec<u8> {
    let nc = s.sampling.len();
    let hmax = s.sampling.iter().map(|c| c.0).max().unwrap();
    let vmax = s.sampling.iter().map(|c| c.1).max().unwrap();
    let (mcux, mcuy) = (s.w.div_ceil(8 * hmax), s.h.div_ceil(8 * vmax));
    let scale = |q: u32| -> u16 {
        let f = if s.quality < 50 { 5000 / s.quality.max(1) } else { 200 - 2 * s.quality.min(100) };
        ((q * f + 50) / 100).clamp(1, 255) as u16
    };
    let ql: Vec<u16> = QL.iter().map(|&q| scale(q)).collect();
    let qc: Vec<u16> = QC.iter().map(|&q| scale(q)).collect();
    // Blocks: per component, quantised coefficients in natural order, padded to whole MCUs.
    let mut blocks: Vec<(usize, usize, Vec<[i32; 64]>)> = Vec::new();
    for (ci, &(ch, cv)) in s.sampling.iter().enumerate() {
        let (pbw, pbh) = (mcux * ch, mcuy * cv);
        let (cw, chh) = ((s.w * ch).div_ceil(hmax), (s.h * cv).div_ceil(vmax));
        let q = if ci == 0 || nc == 4 { &ql } else { &qc };
        let sample = |x: usize, y: usize| -> f64 {
            let (x, y) = (x.min(cw - 1), y.min(chh - 1));
            ((s.content)(ci, x * hmax / ch, y * vmax / cv, s.w, s.h) as f64) - 128.0
        };
        let mut bl = Vec::with_capacity(pbw * pbh);
        for by in 0..pbh {
            for bx in 0..pbw {
                let mut f = [0i32; 64];
                if s.dc_only {
                    let mut sum = 0.0;
                    for y in 0..8 {
                        for x in 0..8 {
                            sum += sample(bx * 8 + x, by * 8 + y);
                        }
                    }
                    f[0] = (sum / 8.0 / q[0] as f64).round() as i32;
                } else {
                    let mut px = [0f64; 64];
                    for y in 0..8 {
                        for x in 0..8 {
                            px[y * 8 + x] = sample(bx * 8 + x, by * 8 + y);
                        }
                    }
                    for v in 0..8 {
                        for u in 0..8 {
                            let mut acc = 0.0;
                            for y in 0..8 {
                                for x in 0..8 {
                                    acc += px[y * 8 + x] * (((2 * x + 1) as f64 * u as f64 * std::f64::consts::PI) / 16.0).cos() * (((2 * y + 1) as f64 * v as f64 * std::f64::consts::PI) / 16.0).cos();
                                }
                            }
                            let cu = if u == 0 { std::f64::consts::FRAC_1_SQRT_2 } else { 1.0 };
                            let cv2 = if v == 0 { std::f64::consts::FRAC_1_SQRT_2 } else { 1.0 };
                            f[v * 8 + u] = (0.25 * cu * cv2 * acc / q[v * 8 + u] as f64).round() as i32;
                        }
                    }
                }
                bl.push(f);
            }
        }
        blocks.push((pbw, pbh, bl));
    }
    let mut out = vec![0xFF, 0xD8];
    if nc != 4 && s.adobe.is_none() {
        seg(&mut out, 0xE0, b"JFIF\0\x01\x02\0\0\x01\0\x01\0\0");
    }
    if let Some(o) = s.orientation {
        let mut t = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
        t.extend_from_slice(&[0, o, 0, 0, 0, 0, 0, 0]);
        seg(&mut out, 0xE1, &t);
    }
    if let Some(t) = s.adobe {
        seg(&mut out, 0xEE, &[b'A', b'd', b'o', b'b', b'e', 0, 100, 0, 0, 0, 0, t]);
    }
    let mut dqt = vec![0u8];
    dqt.extend(ZZ.iter().map(|&k| ql[k] as u8));
    dqt.push(1);
    dqt.extend(ZZ.iter().map(|&k| qc[k] as u8));
    seg(&mut out, 0xDB, &dqt);
    let mut sof = vec![8];
    sof.extend_from_slice(&(s.h as u16).to_be_bytes());
    sof.extend_from_slice(&(s.w as u16).to_be_bytes());
    sof.push(nc as u8);
    for (ci, &(ch, cv)) in s.sampling.iter().enumerate() {
        let tq = if ci == 0 || nc == 4 { 0 } else { 1 };
        sof.extend_from_slice(&[ci as u8 + 1, ((ch << 4) | cv) as u8, tq]);
    }
    seg(&mut out, if s.progressive { 0xC2 } else { 0xC0 }, &sof);
    let mut dht = Vec::new();
    for (tc, th, bits, vals) in [(0u8, 0u8, &DC_L_BITS, &DC_VALS[..]), (0, 1, &DC_C_BITS, &DC_VALS[..]), (1, 0, &AC_L_BITS, &AC_L_VALS[..]), (1, 1, &AC_C_BITS, &AC_C_VALS[..])] {
        dht.push((tc << 4) | th);
        dht.extend_from_slice(bits);
        dht.extend_from_slice(vals);
    }
    seg(&mut out, 0xC4, &dht);
    if s.restart > 0 {
        seg(&mut out, 0xDD, &(s.restart as u16).to_be_bytes());
    }
    let dcl = codes(&DC_L_BITS, &DC_VALS);
    let dcc = codes(&DC_C_BITS, &DC_VALS);
    let acl = codes(&AC_L_BITS, &AC_L_VALS);
    let acc = codes(&AC_C_BITS, &AC_C_VALS);
    let tabs = |ci: usize| if ci == 0 || nc == 4 { (&dcl, &acl) } else { (&dcc, &acc) };
    // One scan: `comps`, the band ss..=se, DC with `al` / the DC refinement bit; interleaved when several comps.
    let scan = |out: &mut Vec<u8>, comps: &[usize], ss: usize, se: usize, ah: u32, al: u32| {
        let mut sos = vec![comps.len() as u8];
        for &ci in comps {
            let t = if ci == 0 || nc == 4 { 0x00 } else { 0x11 };
            sos.extend_from_slice(&[ci as u8 + 1, t]);
        }
        sos.extend_from_slice(&[ss as u8, se as u8, ((ah << 4) | al) as u8]);
        seg(out, 0xDA, &sos);
        let mut bw = Bw { out: Vec::new(), acc: 0, n: 0 };
        let mut pred = vec![0i32; nc];
        let single = comps.len() == 1;
        let units: Vec<(usize, usize)> = if single {
            let (ch, cv) = s.sampling[comps[0]];
            let (cw, chh) = ((s.w * ch).div_ceil(hmax), (s.h * cv).div_ceil(vmax));
            (0..chh.div_ceil(8)).flat_map(|y| (0..cw.div_ceil(8)).map(move |x| (x, y))).collect()
        } else {
            (0..mcuy).flat_map(|y| (0..mcux).map(move |x| (x, y))).collect()
        };
        let mut rst = 0u8;
        for (n, &(ux, uy)) in units.iter().enumerate() {
            if s.restart > 0 && n > 0 && n % s.restart == 0 {
                bw.align();
                bw.out.extend_from_slice(&[0xFF, 0xD0 + rst]);
                rst = (rst + 1) & 7;
                pred.iter_mut().for_each(|p| *p = 0);
            }
            for &ci in comps {
                let (ch, cv) = s.sampling[ci];
                let (pbw, _, bl) = &blocks[ci];
                let (dc, ac) = tabs(ci);
                let list: Vec<(usize, usize)> = if single { vec![(ux, uy)] } else { (0..cv).flat_map(|y| (0..ch).map(move |x| (ux * ch + x, uy * cv + y))).collect() };
                for (bx, by) in list {
                    let b = &bl[by * pbw + bx];
                    if ss == 0 {
                        if ah == 0 {
                            let v = b[0] >> al;
                            let d = v - pred[ci];
                            pred[ci] = v;
                            let (sz, bits) = mag(d);
                            let (c, l) = dc[sz as usize];
                            bw.put(c as u32, l as u32);
                            bw.put(bits, sz);
                        } else {
                            bw.put(((b[0] >> al) & 1) as u32, 1);
                        }
                        if se == 0 {
                            continue;
                        }
                    }
                    if ah > 0 {
                        // G.1.2.3: an earlier pass's coefficients send a bit each, among the new ones' runs.
                        let at = |k: usize| b[ZZ[k]].abs() >> al;
                        let last = (ss..=se).rev().find(|&k| at(k) == 1).unwrap_or(0);
                        let (mut run, mut more) = (0u32, Vec::new());
                        for k in ss..=se {
                            if at(k) == 0 {
                                run += 1;
                                continue;
                            }
                            while run > 15 && k <= last {
                                let (c, l) = ac[0xF0];
                                bw.put(c as u32, l as u32);
                                more.drain(..).for_each(|b| bw.put(b, 1));
                                run -= 16;
                            }
                            if at(k) > 1 {
                                more.push(at(k) as u32 & 1);
                                continue;
                            }
                            let (c, l) = ac[((run << 4) | 1) as usize];
                            bw.put(c as u32, l as u32);
                            bw.put((b[ZZ[k]] > 0) as u32, 1);
                            more.drain(..).for_each(|b| bw.put(b, 1));
                            run = 0;
                        }
                        if run > 0 || !more.is_empty() {
                            let (c, l) = ac[0x00];
                            bw.put(c as u32, l as u32);
                            more.drain(..).for_each(|b| bw.put(b, 1));
                        }
                        continue;
                    }
                    let mut run = 0u32;
                    for k in ss.max(1)..=se {
                        let v = b[ZZ[k]] >> al;
                        let v = if b[ZZ[k]] < 0 { -((-b[ZZ[k]]) >> al) } else { v };
                        if v == 0 {
                            run += 1;
                            continue;
                        }
                        while run > 15 {
                            let (c, l) = ac[0xF0];
                            bw.put(c as u32, l as u32);
                            run -= 16;
                        }
                        let (sz, bits) = mag(v);
                        let (c, l) = ac[((run << 4) | sz) as usize];
                        bw.put(c as u32, l as u32);
                        bw.put(bits, sz);
                        run = 0;
                    }
                    if run > 0 {
                        let (c, l) = ac[0x00];
                        bw.put(c as u32, l as u32);
                    }
                }
            }
        }
        bw.align();
        out.extend_from_slice(&bw.out);
    };
    let all: Vec<usize> = (0..nc).collect();
    if s.progressive {
        // DC first at Al=1 (interleaved), its refinement, then each component's AC in two bands.
        scan(&mut out, &all, 0, 0, 0, 1);
        scan(&mut out, &all, 0, 0, 1, 0);
        for ci in 0..nc {
            let al = if s.refine { 2 } else { 0 };
            scan(&mut out, &[ci], 1, 5, 0, al);
            scan(&mut out, &[ci], 6, 63, 0, al);
            for al in (0..al).rev() {
                scan(&mut out, &[ci], 1, 63, al + 1, al);
            }
        }
    } else {
        scan(&mut out, &all, 0, 63, 0, 0);
    }
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}
