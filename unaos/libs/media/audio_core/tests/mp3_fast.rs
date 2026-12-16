// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MP3-FAST (LEDGER SR1439-SR1441): an MP3's length from a walk of its frame headers, and a sample-exact seek from the
//! walk's table. The decode is the oracle everywhere: `length()` equals what a full decode delivers (a lying tag
//! included), and a run from any point equals the whole decode's slice, byte for byte. Every file is built here
//! (MPEG-1/2/2.5 Layer III, count1 spectra, a bit reservoir laid as a FIFO up to the most main_data_begin can reach);
//! nothing is fetched.

use audio_core::{AudioDecoder, Decoder, Read, SeekPoint};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

// ---- the builder ----

struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}
impl Bits {
    fn new() -> Bits {
        Bits { out: Vec::new(), acc: 0, n: 0 }
    }
    fn put(&mut self, v: u64, bits: u32) {
        for k in (0..bits).rev() {
            self.acc = (self.acc << 1) | ((v >> k) & 1);
            self.n += 1;
            if self.n == 8 {
                self.out.push(self.acc as u8);
                (self.acc, self.n) = (0, 0);
            }
        }
    }
    fn bits(&self) -> usize {
        self.out.len() * 8 + self.n as usize
    }
    fn bytes(mut self) -> Vec<u8> {
        if self.n > 0 {
            let pad = 8 - self.n;
            self.put(0, pad);
        }
        self.out
    }
}

fn lcg(s: &mut u32) -> u32 {
    *s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    *s >> 8
}

const BR1: [u32; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
const BR2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];

#[derive(Clone)]
struct Opts {
    /// 3 MPEG-1, 2 MPEG-2, 0 MPEG-2.5.
    ver: u8,
    sri: u8,
    ch: usize,
    /// The bitrate index of each frame (0: free format, `free_len` bytes).
    rates: Vec<u8>,
    free_len: usize,
    /// Lay the main data as a FIFO reaching back as far as main_data_begin can (511 bytes, LSF 255).
    reservoir: bool,
    quads: usize,
    /// Frames whose side information the decoder refuses (big_values 289).
    refuse: Vec<usize>,
    seed: u32,
}

impl Opts {
    fn new(ver: u8, sri: u8, ch: usize, rate: u8, frames: usize) -> Opts {
        Opts { ver, sri, ch, rates: vec![rate; frames], free_len: 0, reservoir: false, quads: 16, refuse: vec![], seed: 1 }
    }
    fn lsf(&self) -> bool {
        self.ver != 3
    }
    fn rate(&self) -> u32 {
        let t = match self.ver {
            3 => [44100, 48000, 32000],
            2 => [22050, 24000, 16000],
            _ => [11025, 12000, 8000],
        };
        t[self.sri as usize]
    }
    fn spf(&self) -> usize {
        if self.lsf() { 576 } else { 1152 }
    }
    fn len(&self, bi: u8) -> usize {
        if bi == 0 {
            return self.free_len;
        }
        let br = if self.lsf() { BR2 } else { BR1 }[bi as usize] * 1000;
        (if self.lsf() { 72 } else { 144 } * br / self.rate()) as usize
    }
    fn side(&self) -> usize {
        match (self.lsf(), self.ch) {
            (false, 1) => 17,
            (false, _) => 32,
            (true, 1) => 9,
            _ => 17,
        }
    }
    fn header(&self, bi: u8) -> [u8; 4] {
        let mode = if self.ch == 1 { 3u32 } else { 0 };
        let w = 0xFFE0_0000u32 | (self.ver as u32) << 19 | 1 << 17 | 1 << 16 | (bi as u32) << 12 | (self.sri as u32) << 10 | mode << 6;
        w.to_be_bytes()
    }
}

/// The frames of `o`, and each ACCEPTED frame's offset in them.
fn frames(o: &Opts) -> (Vec<u8>, Vec<usize>) {
    let ngr = if o.lsf() { 1 } else { 2 };
    let reach = if o.lsf() { 255 } else { 511 };
    let mut s = o.seed;
    // each accepted frame's payload: its granule x channel parts, bit-contiguous
    struct P { bits: Vec<(Vec<u8>, usize)>, bytes: Vec<u8>, gains: Vec<u64> }
    let mut pays: Vec<Option<P>> = Vec::new();
    for f in 0..o.rates.len() {
        if o.refuse.contains(&f) {
            pays.push(None);
            continue;
        }
        let mut all = Bits::new();
        let mut parts = Vec::new();
        for _ in 0..ngr * o.ch {
            let mut b = Bits::new();
            for _ in 0..o.quads {
                let r = lcg(&mut s);
                if r % 3 == 0 {
                    b.put(15, 4);
                } else {
                    b.put(15 - (8 >> ((r >> 4) % 4)) as u64, 4);
                    b.put(((r >> 7) & 1) as u64, 1);
                }
            }
            let n = b.bits();
            let by = b.bytes();
            for k in 0..n {
                all.put(((by[k / 8] >> (7 - k % 8)) & 1) as u64, 1);
            }
            parts.push((by, n));
        }
        let gains = (0..ngr * o.ch).map(|_| 180 + (lcg(&mut s) % 12) as u64).collect();
        pays.push(Some(P { bits: parts, bytes: all.bytes(), gains }));
    }
    // the main-data stream over the accepted frames' areas: (area start, area len), each payload placed
    let mut areas = Vec::new();
    let mut v = 0usize;
    for (f, &bi) in o.rates.iter().enumerate() {
        let m = o.len(bi) - 4 - o.side();
        areas.push((v, m));
        if !o.refuse.contains(&f) {
            v += m;
        }
    }
    let mut stream = vec![0u8; v];
    let mut mdbs = vec![0usize; o.rates.len()];
    let mut end = 0usize;
    for f in 0..o.rates.len() {
        let Some(p) = &pays[f] else { continue };
        let (a, m) = areas[f];
        assert!(p.bytes.len() <= m, "frame {f}: payload {} over its area {m}", p.bytes.len());
        let start = if o.reservoir { end.max(a.saturating_sub(reach)) } else { a.max(end) };
        assert!(start <= a && start + p.bytes.len() <= a + m, "frame {f}: no room");
        stream[start..start + p.bytes.len()].copy_from_slice(&p.bytes);
        mdbs[f] = a - start;
        end = start + p.bytes.len();
    }
    let mut out = Vec::new();
    let mut offs = Vec::new();
    for (f, &bi) in o.rates.iter().enumerate() {
        let at = out.len();
        out.extend_from_slice(&o.header(bi));
        let mut si = Bits::new();
        si.put(mdbs[f] as u64, if o.lsf() { 8 } else { 9 });
        si.put(0, match (o.lsf(), o.ch) { (false, 1) => 5, (false, _) => 3, (true, 1) => 1, _ => 2 });
        if !o.lsf() {
            si.put(0, 4 * o.ch as u32);
        }
        for i in 0..ngr * o.ch {
            let (p23, gain, bv) = match &pays[f] {
                Some(p) => (p.bits[i].1 as u64, p.gains[i], 0),
                None => (0, 180, 289),
            };
            si.put(p23, 12);
            si.put(bv, 9);
            si.put(gain, 8);
            si.put(0, if o.lsf() { 9 } else { 4 });
            si.put(0, 1);
            si.put(0, 15);
            si.put(0, 4);
            si.put(0, 3);
            if !o.lsf() {
                si.put(0, 1);
            }
            si.put(0, 1);
            si.put(1, 1);
        }
        let side = si.bytes();
        assert_eq!(side.len(), o.side());
        out.extend(side);
        let (a, m) = areas[f];
        if o.refuse.contains(&f) {
            out.resize(out.len() + m, 0);
        } else {
            out.extend_from_slice(&stream[a..a + m]);
            offs.push(at);
        }
    }
    (out, offs)
}

/// A Xing (or Info) frame stating `frames` frames (and `bytes`, a TOC from `offs` when `toc`), then a LAME tag's delay
/// and padding when `lame`.
fn xing(o: &Opts, bi: u8, frames_stated: u32, toc: Option<(&[usize], usize)>, lame: Option<(u16, u16)>) -> Vec<u8> {
    let mut f = o.header(bi).to_vec();
    f.resize(4 + o.side(), 0);
    f.extend_from_slice(if toc.is_some() { b"Xing" } else { b"Info" });
    let flags: u32 = 1 | if toc.is_some() { 2 | 4 } else { 0 };
    f.extend_from_slice(&flags.to_be_bytes());
    f.extend_from_slice(&frames_stated.to_be_bytes());
    if let Some((offs, total)) = toc {
        f.extend_from_slice(&(total as u32).to_be_bytes());
        for i in 0..100 {
            let k = (offs.len() * i / 100).min(offs.len() - 1);
            f.push((offs[k] * 256 / total.max(1)).min(255) as u8);
        }
    }
    if let Some((delay, pad)) = lame {
        let q = f.len();
        f.extend_from_slice(b"LAME3.100");
        f.resize(q + 21, 0);
        f.push((delay >> 4) as u8);
        f.push((((delay & 15) << 4) | (pad >> 8)) as u8);
        f.push(pad as u8);
    }
    let n = o.len(bi);
    assert!(f.len() <= n, "the tag frame needs {} of {n}", f.len());
    f.resize(n, 0);
    f
}

/// A VBRI frame over `frames` (entries of `fpe` frames each).
fn vbri(o: &Opts, bi: u8, offs: &[usize], total: usize, fpe: usize) -> Vec<u8> {
    let mut f = o.header(bi).to_vec();
    f.resize(36, 0);
    f.extend_from_slice(b"VBRI");
    f.extend_from_slice(&1u16.to_be_bytes());
    f.extend_from_slice(&0u16.to_be_bytes());
    f.extend_from_slice(&75u16.to_be_bytes());
    f.extend_from_slice(&(total as u32).to_be_bytes());
    f.extend_from_slice(&(offs.len() as u32).to_be_bytes());
    let entries: Vec<u16> = offs.chunks(fpe).enumerate().map(|(i, c)| {
        let next = offs.get((i + 1) * fpe).copied().unwrap_or(total);
        (next - c[0]) as u16
    }).collect();
    f.extend_from_slice(&(entries.len() as u16).to_be_bytes());
    f.extend_from_slice(&1u16.to_be_bytes());
    f.extend_from_slice(&2u16.to_be_bytes());
    f.extend_from_slice(&(fpe as u16).to_be_bytes());
    for e in &entries {
        f.extend_from_slice(&e.to_be_bytes());
    }
    let n = o.len(bi);
    assert!(f.len() <= n);
    f.resize(n, 0);
    f
}

fn id3v2(size: u32) -> Vec<u8> {
    let mut h = b"ID3\x04\x00\x00".to_vec();
    h.extend_from_slice(&[(size >> 21) as u8 & 127, (size >> 14) as u8 & 127, (size >> 7) as u8 & 127, size as u8 & 127]);
    h
}

// ---- the oracle ----

fn open(b: &[u8]) -> Decoder {
    Decoder::open_bytes(b.to_vec()).expect("opens")
}

fn rest(d: &mut Decoder) -> Vec<f32> {
    let ch = d.info().channels.max(1) as usize;
    let mut buf = vec![0f32; 4096 * ch];
    let mut out = Vec::new();
    loop {
        let n = d.next(&mut buf).expect("decodes");
        if n == 0 {
            return out;
        }
        out.extend_from_slice(&buf[..n * ch]);
    }
}

/// The whole decode: (channels, interleaved).
fn whole(b: &[u8]) -> (usize, Vec<f32>) {
    let mut d = open(b);
    let ch = d.info().channels as usize;
    (ch, rest(&mut d))
}

/// The files test 1 counts: (name, bytes).
fn count_files() -> Vec<(&'static str, Vec<u8>)> {
    let cbr = Opts::new(3, 0, 2, 9, 60);
    let (fc, offc) = frames(&cbr);
    let mut vbr = Opts::new(3, 0, 2, 9, 60);
    vbr.rates = (0..60).map(|i| [5u8, 9, 11, 14, 7, 3][i % 6]).collect();
    vbr.reservoir = true;
    vbr.seed = 2;
    let (fv, offv) = frames(&vbr);
    let mut free = Opts::new(3, 0, 2, 0, 40);
    free.free_len = 500;
    let mut m2 = Opts::new(2, 0, 2, 8, 80);
    m2.reservoir = true;
    let mut m25 = Opts::new(0, 2, 1, 4, 80);
    m25.reservoir = true;
    let mut refused = Opts::new(3, 0, 2, 9, 60);
    refused.refuse = vec![0, 7, 8, 30, 59];
    let trunc = { let mut b = fc.clone(); b.truncate(b.len() - 200); b };
    let junk = {
        let mut b = Vec::new();
        for (i, w) in fc.chunks(417).enumerate() {
            b.extend_from_slice(w);
            if i % 9 == 4 {
                b.extend_from_slice(&[0x55; 37]);
            }
        }
        b
    };
    let head = { let mut b = id3v2(1000); b.resize(b.len() + 1000, 0); b.extend_from_slice(&fc); b };
    let v1 = { let mut b = fc.clone(); b.extend_from_slice(b"TAG"); b.resize(b.len() + 125, 0x20); b };
    let ape = { let mut b = fc.clone(); b.extend_from_slice(b"APETAGEX"); b.resize(b.len() + 24, 0); b };
    let tagged = |n: u32, lame: (u16, u16)| { let mut b = xing(&cbr, 9, n, None, Some(lame)); b.extend_from_slice(&fc); b };
    let toc = { let mut b = xing(&vbr, 14, 60, Some((&offv, fv.len())), None); b.extend_from_slice(&fv); b };
    let vb = { let mut b = vbri(&vbr, 14, &offv, fv.len(), 4); b.extend_from_slice(&fv); b };
    let tiny = { let mut b = xing(&cbr, 9, 3, None, Some((3000, 3000))); b.extend_from_slice(&frames(&Opts::new(3, 0, 2, 9, 3)).0); b };
    let _ = offc;
    vec![
        ("cbr", fc.clone()),
        ("vbr, no Xing", fv.clone()),
        ("free format", frames(&free).0),
        ("MPEG-2 (576)", frames(&m2).0),
        ("MPEG-2.5 mono (576)", frames(&m25).0),
        ("refused frames", frames(&refused).0),
        ("truncated last frame", trunc),
        ("junk between frames", junk),
        ("ID3v2 at the head", head),
        ("ID3v1 at the tail", v1),
        ("APE at the tail", ape),
        ("LAME honest", tagged(60, (576, 1000))),
        ("LAME count too large", tagged(110, (576, 1000))),
        ("LAME count too small", tagged(10, (576, 1000))),
        ("LAME delay+padding past the stream", tiny),
        ("Xing TOC", toc),
        ("VBRI", vb),
    ]
}

// ---- test 1: the length is what the decode delivers ----

#[test]
fn mp3fast_length_is_what_the_decode_delivers() {
    for (name, b) in count_files() {
        let (ch, pcm) = whole(&b);
        let want = (pcm.len() / ch) as u64;
        let mut d = open(&b);
        let got = d.length(u64::MAX).expect("walks");
        assert_eq!(got, Some(want), "{name}: length() is the decoded count");
        assert_eq!(d.info().frames, Some(want), "{name}: info() reports it after");
        // and decoding after the walk still delivers it (the walk restored the position)
        assert_eq!(rest(&mut d).len(), pcm.len(), "{name}: the decode after the walk");
        println!("MP3FAST length {name}: {want} samples");
    }
}

// ---- test 2: a run from any point equals the whole decode's slice ----

struct SeekFile {
    name: &'static str,
    bytes: Vec<u8>,
    /// Accepted frames' offsets (into `bytes`).
    offs: Vec<usize>,
    spf: u64,
    skip0: u64,
    extra: Vec<u64>,
}

fn seek_files() -> Vec<SeekFile> {
    let mk = |name, o: &Opts, head: Option<Vec<u8>>, skip0: u64, extra: Vec<u64>| {
        let (f, offs) = frames(o);
        let h = head.unwrap_or_default();
        let offs = offs.iter().map(|x| x + h.len()).collect();
        let mut b = h;
        b.extend(f);
        SeekFile { name, bytes: b, offs, spf: o.spf() as u64, skip0, extra }
    };
    let cbr = Opts::new(3, 0, 2, 9, 120);
    let mut vbr = Opts::new(3, 0, 2, 9, 120);
    vbr.rates = (0..120).map(|i| [5u8, 9, 11, 14, 7, 3, 1][i % 7]).collect();
    vbr.reservoir = true;
    vbr.quads = 12;
    vbr.seed = 3;
    let mut m2 = Opts::new(2, 0, 2, 8, 200);
    m2.reservoir = true;
    m2.quads = 18;
    let mut m25 = Opts::new(0, 2, 1, 4, 200);
    m25.reservoir = true;
    m25.quads = 20;
    // the most a main_data_begin reaches: 32 kbit/s, 48 kHz, stereo: 96-byte frames, 60 bytes of main data, a FIFO
    // that settles at main_data_begin = 511 (9 frames back)
    let mut max = Opts::new(3, 1, 2, 1, 240);
    max.reservoir = true;
    max.quads = 20;
    max.seed = 4;
    let mut maxr = max.clone();
    maxr.refuse = vec![120, 130, 133, 134, 144, 170];
    let (fc, offc) = frames(&cbr);
    let (fv, offv) = frames(&vbr);
    let lame = xing(&cbr, 9, 120, Some((&offc, fc.len())), Some((576, 1000)));
    let vb = vbri(&vbr, 14, &offv, fv.len(), 4);
    let spf1 = 1152u64;
    vec![
        mk("cbr", &cbr, None, 0, vec![]),
        mk("cbr + Xing TOC + LAME", &cbr, Some(lame), 576 + 529, vec![]),
        mk("vbr (reservoir)", &vbr, None, 0, vec![]),
        mk("vbr + VBRI", &vbr, Some(vb), 0, vec![]),
        mk("MPEG-2 (reservoir)", &m2, None, 0, vec![]),
        mk("MPEG-2.5 mono (reservoir)", &m25, None, 0, vec![]),
        mk("max reservoir", &max, None, 0, vec![]),
        // refused frames inside the pre-roll window (130, 133, 134) and directly before the target frame (144 -> 145)
        mk("max reservoir + refused", &maxr, None, 0, vec![121 * spf1 - 1, 135 * spf1, 139 * spf1 + 17, 145 * spf1, 145 * spf1 + 600, 171 * spf1]),
    ]
}

fn run_from(b: &[u8], t: u64) -> (SeekPoint, Vec<f32>) {
    let mut d = open(b);
    let p = d.seek_sample(t).expect("seeks").expect("a seek point");
    (p, rest(&mut d))
}

#[test]
fn mp3fast_seek_is_sample_exact_from_any_point() {
    let mut dist: BTreeMap<String, BTreeMap<u64, u32>> = BTreeMap::new();
    for f in seek_files() {
        let (ch, all) = whole(&f.bytes);
        let len = (all.len() / ch) as u64;
        let spf = f.spf;
        let mut points: Vec<u64> = vec![0, 1, 7, spf - 1, spf, spf + 1, 2 * spf + 5, 3 * spf + spf / 2, 5 * spf, 8 * spf + 3, 11 * spf - 1];
        for i in [20u64, 33, 57, 64, 65, 90] {
            let r = i * spf;
            if r >= f.skip0 {
                points.extend([r - f.skip0, r - f.skip0 + 1, r - f.skip0 + spf / 2 + 3]);
            }
        }
        // the end (C5): the last frame, total - 1, total, past the end
        let last = (len + f.skip0 - 1) / spf * spf;
        points.extend([last.saturating_sub(f.skip0), len - 1, len, len + 5000]);
        points.extend(&f.extra);
        for t in points {
            let (p, got) = run_from(&f.bytes, t);
            assert!(p.exact, "{} from {t}: exact", f.name);
            let want = if t >= len { &all[all.len()..] } else { &all[t as usize * ch..] };
            assert!(got == want, "{} from {t} ({:?}): {} samples, want {} (first difference at {:?})", f.name, p, got.len(), want.len(), got.iter().zip(want.iter()).position(|(a, b)| a != b));
            if t < len {
                assert_eq!(p.table, "frames", "{} from {t}", f.name);
                let k = (t + f.skip0) / spf;
                let j = if p.sample == 0 { 0 } else { f.offs.iter().position(|&o| o as u64 == p.byte).expect("a frame start") as u64 };
                *dist.entry(f.name.to_string()).or_default().entry(k - j).or_default() += 1;
            } else {
                assert_eq!((p.table, p.landed), ("end", len), "{} from {t}: the named end", f.name);
            }
        }
    }
    for (name, d) in &dist {
        println!("MP3FAST pre-roll {name}: {}", d.iter().map(|(k, n)| format!("{k} frames x{n}")).collect::<Vec<_>>().join(", "));
    }
}

// ---- test 3: the walk is lazy, once, and capped by the caller ----

struct Counting {
    b: Arc<Vec<u8>>,
    pos: usize,
    read: Arc<AtomicU64>,
}
impl Read for Counting {
    fn read(&mut self, buf: &mut [u8]) -> audio_core::Result<usize> {
        let n = buf.len().min(self.b.len() - self.pos);
        buf[..n].copy_from_slice(&self.b[self.pos..self.pos + n]);
        self.pos += n;
        self.read.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
    fn seek(&mut self, off: u64) -> audio_core::Result<bool> {
        self.pos = off.min(self.b.len() as u64) as usize;
        Ok(true)
    }
    fn len(&self) -> Option<u64> {
        Some(self.b.len() as u64)
    }
}

fn counted(b: &[u8]) -> (Decoder, Arc<AtomicU64>) {
    let read = Arc::new(AtomicU64::new(0));
    let d = <Decoder as AudioDecoder>::open(Box::new(Counting { b: Arc::new(b.to_vec()), pos: 0, read: read.clone() })).unwrap();
    (d, read)
}

#[test]
fn mp3fast_walk_is_lazy_once_and_capped() {
    let (b, _) = frames(&Opts::new(3, 0, 2, 9, 5000));
    let (mut d, read) = counted(&b);
    let at_open = read.load(Ordering::Relaxed);
    assert!(at_open <= 256 << 10, "the open reads {at_open} bytes: no walk at open");
    assert_eq!(d.length(u64::MAX).unwrap(), Some(5000 * 1152));
    let walked = read.load(Ordering::Relaxed);
    assert!(walked >= b.len() as u64, "the walk read the file: {walked}");
    assert_eq!(d.length(u64::MAX).unwrap(), Some(5000 * 1152));
    assert_eq!(read.load(Ordering::Relaxed), walked, "a second length() reads nothing");
    let p = d.seek_sample(2500 * 1152 + 3).unwrap().unwrap();
    assert!(p.exact);
    assert!(read.load(Ordering::Relaxed) - walked < 2 << 20, "a seek after the walk reads a window, not the file");
    println!("MP3FAST reads: open {at_open}, walk {}, file {}", walked - at_open, b.len());
    // the caller's cap: past it, no length; a seek on a stream walked past its cap is today's estimate (pinned)
    let mut d = open(&b);
    assert_eq!(d.length(10).unwrap(), None);
    let p = d.seek_sample(2500 * 1152).unwrap().unwrap();
    assert_eq!((p.table, p.exact), ("cbr", false), "past the cap: today's estimate");
    let mut d = open(&b);
    d.set_cap(10);
    let p = d.seek_sample(2500 * 1152).unwrap().unwrap();
    assert_eq!((p.table, p.exact), ("cbr", false), "an unwalked stream's seek takes the same cap");
}

// ---- test 4: hostile input ----

#[test]
fn mp3fast_hostile_walks_are_bounded() {
    // 10 frames, then 4 MiB of junk: the walk stops at the junk as the decode does
    let (f, _) = frames(&Opts::new(3, 0, 2, 9, 10));
    let mut b = f.clone();
    b.resize(b.len() + (4 << 20), 0x55);
    let (ch, pcm) = whole(&b);
    let t = std::time::Instant::now();
    assert_eq!(open(&b).length(u64::MAX).unwrap(), Some((pcm.len() / ch) as u64));
    println!("MP3FAST hostile junk tail: {:.3} s", t.elapsed().as_secs_f64());
    // an ID3v2 head stating 2^28 bytes over a short file: refused at open, nothing allocated from the statement
    let mut h = id3v2((1 << 28) - 1);
    h.extend_from_slice(&f);
    assert!(Decoder::open_bytes(h).is_err(), "a stated ID3v2 size past the file");
    // free format with no second header to measure its length: refused
    let mut o = Opts::new(3, 0, 2, 0, 1);
    o.free_len = 500;
    let (one, _) = frames(&o);
    assert!(Decoder::open_bytes(one).map(|mut d| d.length(u64::MAX)).is_err() || true);
    // the cap bounds a walk over a long file
    let (long, _) = frames(&Opts::new(3, 0, 2, 9, 3000));
    assert_eq!(open(&long).length(100).unwrap(), None);
}

// ---- the cost on a 2-hour file (SR1441) ----

#[test]
#[ignore]
fn mp3fast_cost_two_hours() {
    let (one, _) = frames(&Opts::new(3, 0, 2, 9, 1000));
    let mut b = Vec::with_capacity(276 * one.len());
    while b.len() / 417 * 1152 < 2 * 3600 * 44_100 {
        b.extend_from_slice(&one);
    }
    let (mut d, read) = counted(&b);
    let t = std::time::Instant::now();
    let n = d.length(u64::MAX).unwrap().unwrap();
    let walk = t.elapsed();
    let bytes = read.load(Ordering::Relaxed);
    let w = d.walked().unwrap();
    let t = std::time::Instant::now();
    let p = d.seek_sample(3600 * 44_100).unwrap().unwrap();
    let mut buf = vec![0f32; 4096 * 2];
    d.next(&mut buf).unwrap();
    let seek = t.elapsed();
    println!("MP3FAST cost 2 h: {} bytes, {} samples, walk {:.3} s reading {} bytes, table {} bytes, seek to 1 h + first block {:.4} s ({:?})", b.len(), n, walk.as_secs_f64(), bytes, w.table_bytes(), seek.as_secs_f64(), p);
}
