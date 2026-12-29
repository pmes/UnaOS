// SPDX-License-Identifier: LGPL-3.0-or-later
//! AMBERTHUMBS (SR1483) test kit: the face's `Host` over the host's decoders, sources that count and can set the
//! cancel flag mid-read, the virtual 7 GB film and the virtual 2-hour sound (committed vectors only, stretched in memory).
#![allow(dead_code)]

#[path = "../../../../test_fetch.rs"]
pub mod test_fetch;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use gneiss_pal::dsp::video::{VideoDecoder, decoder_for};
use thumb_core::{FirstPicture, Host, Packet, ReadAt, Rgba, Track};
use demux_core::ReadFault;

pub fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../..").join(rel)
}
pub fn read(rel: &str) -> Vec<u8> {
    std::fs::read(repo(rel)).unwrap()
}

/// Whether audio_core's fetched `vectors` are staged; the test is NOT RUN, by name, when one is not (TEST-COUNT-NOT-RUN, SR10581).
pub fn staged(vectors: &[&str]) -> bool {
    let missing = vectors.iter().find(|v| !repo("unaos/libs/media/audio_core/tests/vectors").join(v).exists());
    if let Some(v) = missing {
        test_fetch::skipped(&format!("audio_core's vector {v} is not here"));
    }
    missing.is_none()
}

/// The VP9 film WPT ships (moov at the END: the worst case for a reader from the front).
pub const FILM: &str = "unaos/libs/media/demux_core/tests/data/wpt/vp9.mp4";
/// Chromium's 10-second CBR MP3 (ID3, an Info frame with its TOC, then 128 kb/s frames).
pub const MP3: &str = "unaos/libs/media/audio_core/tests/vectors/lossy/chromium-bear-audio-10s-CBR-has-TOC.mp3";
/// The same, as [`staged`] names it.
pub const MP3_VECTOR: &str = "lossy/chromium-bear-audio-10s-CBR-has-TOC.mp3";
pub const M4A: &str = "unaos/libs/media/audio_core/tests/vectors/aac/chromium-sfx.m4a";
pub const JPEG: &str = "tools/eyes/suites/facet/fixtures/photo-o6.jpg";

/// The host's decoders, as Matrix's worker supplies them.
pub struct TestHost {
    pub decodes: Arc<AtomicU64>,
    pub refuse_all: bool,
    pub error_first: bool,
    /// The most it was told a making holds.
    pub held: u64,
}
impl TestHost {
    pub fn new() -> TestHost {
        TestHost { decodes: Arc::new(AtomicU64::new(0)), refuse_all: false, error_first: false, held: 0 }
    }
}
struct Pic {
    d: Box<dyn VideoDecoder>,
    decodes: Arc<AtomicU64>,
    refuse_all: bool,
    error_first: bool,
}
impl FirstPicture for Pic {
    fn decode(&mut self, pkt: &Packet) -> Result<Option<Rgba>, ()> {
        let n = self.decodes.fetch_add(1, Relaxed);
        if self.error_first && n == 0 {
            return Err(());
        }
        if self.refuse_all {
            return Ok(None);
        }
        match self.d.decode(pkt) {
            Ok(Some(f)) => Ok(Some(Rgba { w: f.width, h: f.height, rgba: f.to_rgba() })),
            Ok(None) => Ok(None),
            Err(_) => Err(()),
        }
    }
    fn held(&mut self) -> Option<Rgba> {
        if self.refuse_all {
            return None;
        }
        self.d.flush().into_iter().next().map(|f| Rgba { w: f.width, h: f.height, rgba: f.to_rgba() })
    }
}
impl Host for TestHost {
    fn video(&mut self, t: &Track) -> Option<Box<dyn FirstPicture>> {
        let d = decoder_for(t).ok()?;
        Some(Box::new(Pic { d, decodes: self.decodes.clone(), refuse_all: self.refuse_all, error_first: self.error_first }))
    }
    fn still(&mut self, item: &thumb_core::HeifItem, colour: Option<thumb_core::Nclx>, data: &[u8]) -> Option<Rgba> {
        self.decodes.fetch_add(1, Relaxed);
        gneiss_pal::dsp::image::decode_heif_item(item, data, colour).ok().map(|(w, h, rgba)| Rgba { w, h, rgba })
    }
    fn colours(&mut self, item: &thumb_core::HeifItem, data: &[u8]) -> Option<(u16, u16)> {
        gneiss_pal::dsp::image::coded_colours(item, data).map(|c| (c.0, c.1))
    }
    fn hold(&mut self, bytes: u64) {
        self.held = self.held.max(bytes);
    }
    fn bare_audio(&mut self, src: Arc<dyn ReadAt>) -> Box<dyn audio_core::io::Read> {
        Box::new(gneiss_pal::dsp::file_at::Reader::new(src, Default::default()))
    }
}

/// A source that counts what the face's file gave and, after `trip` reads, sets the cancel flag (the face's worker
/// doing it from another thread, in order); every read after the flag is counted in `after`.
pub struct Probe {
    pub src: Arc<dyn ReadAt>,
    pub reads: AtomicU64,
    pub bytes: AtomicU64,
    pub trip: u64,
    pub flag: Arc<AtomicBool>,
    pub after: AtomicU64,
}
impl Probe {
    pub fn new(src: Arc<dyn ReadAt>, trip: u64, flag: Arc<AtomicBool>) -> Arc<Probe> {
        Arc::new(Probe { src, reads: 0.into(), bytes: 0.into(), trip, flag, after: 0.into() })
    }
}
impl ReadAt for Probe {
    fn len(&self) -> u64 {
        self.src.len()
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        if self.flag.load(Relaxed) {
            self.after.fetch_add(1, Relaxed);
        }
        let n = self.src.read_at(off, buf)?;
        self.bytes.fetch_add(n as u64, Relaxed);
        if self.reads.fetch_add(1, Relaxed) + 1 == self.trip {
            self.flag.store(true, Relaxed);
        }
        Ok(n)
    }
}

/// `head`, then a `free` box of `pad` bytes (a 64-bit size; zeros), then `tail`: a film stretched without a copy.
pub struct Stretched {
    pub head: Vec<u8>,
    pub pad: u64,
    pub tail: Vec<u8>,
}
impl ReadAt for Stretched {
    fn len(&self) -> u64 {
        self.head.len() as u64 + self.pad + self.tail.len() as u64
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let n = buf.len().min(self.len().saturating_sub(off) as usize);
        let h = self.head.len() as u64;
        let mut hdr = [0u8; 16];
        hdr[..4].copy_from_slice(&1u32.to_be_bytes());
        hdr[4..8].copy_from_slice(b"free");
        hdr[8..].copy_from_slice(&self.pad.to_be_bytes());
        for (i, b) in buf[..n].iter_mut().enumerate() {
            let p = off + i as u64;
            *b = if p < h {
                self.head[p as usize]
            } else if p < h + self.pad {
                if p - h < 16 { hdr[(p - h) as usize] } else { 0 }
            } else {
                self.tail[(p - h - self.pad) as usize]
            };
        }
        Ok(n)
    }
}

/// The VP9 film stretched to about 7 GB: its bytes up to moov, a 7e9-byte `free` box, then moov.
pub fn film_7gb() -> Arc<Stretched> {
    let f = read(FILM);
    let m = (0..f.len() - 4).find(|&i| &f[i..i + 4] == b"moov").unwrap() - 4;
    Arc::new(Stretched { head: f[..m].to_vec(), pad: 7_000_000_000, tail: f[m..].to_vec() })
}

/// The CBR MP3's frames repeated to two hours, its Info frame kept and stating two hours (frames and bytes), as an
/// encoder writes a long CBR file: the length is the file's own statement.
pub struct Repeated {
    pub head: Vec<u8>,
    pub body: Vec<u8>,
    pub len: u64,
}
impl ReadAt for Repeated {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let n = buf.len().min(self.len.saturating_sub(off) as usize);
        let h = self.head.len() as u64;
        for (i, b) in buf[..n].iter_mut().enumerate() {
            let p = off + i as u64;
            *b = if p < h { self.head[p as usize] } else { self.body[((p - h) % self.body.len() as u64) as usize] };
        }
        Ok(n)
    }
}
/// Frames of 1152 samples at 44.1 kHz in two hours.
pub const FRAMES_2H: u32 = 7200 * 44_100 / 1152;
pub fn sound_2h() -> Arc<Repeated> {
    let b = read(MP3);
    let id3 = 10 + (((b[6] as usize & 0x7f) << 21) | ((b[7] as usize & 0x7f) << 14) | ((b[8] as usize & 0x7f) << 7) | (b[9] as usize & 0x7f));
    let first = id3 + 417; // the Info frame: 128 kb/s at 44.1 kHz, no padding
    // Whole frames only, walked by their headers (128 kb/s at 44.1 kHz: 417 bytes, 418 with the padding bit).
    let mut end = first;
    let mut count = 0usize;
    while end + 4 <= b.len() && b[end] == 0xff && b[end + 1] & 0xe0 == 0xe0 {
        let size = 417 + ((b[end + 2] >> 1) & 1) as usize;
        if end + size > b.len() {
            break;
        }
        end += size;
        count += 1;
    }
    let body = b[first..end].to_vec();
    assert!(count > 300, "{count} frames");
    let len = first as u64 + body.len() as u64 * (FRAMES_2H as u64 / count as u64);
    let mut head = b[..first].to_vec();
    let info = (id3..first).find(|&i| &head[i..i + 4] == b"Info").unwrap();
    let flags = u32::from_be_bytes(head[info + 4..info + 8].try_into().unwrap());
    assert_eq!(flags & 3, 3, "the Info frame states frames and bytes");
    let frames = (FRAMES_2H as u64 / count as u64 * count as u64) as u32;
    head[info + 8..info + 12].copy_from_slice(&frames.to_be_bytes());
    head[info + 12..info + 16].copy_from_slice(&((len - id3 as u64) as u32).to_be_bytes());
    Arc::new(Repeated { head, body, len })
}

/// A PNG `w x h` drawn as a gradient, by pixel_core's own encoder.
pub fn png(w: u32, h: u32) -> Vec<u8> {
    let mut e = pixel_core::png::encode::PngEncoder::new_rgba(w, h).unwrap();
    let (mut out, mut piece) = (Vec::new(), Vec::new());
    for y in 0..h {
        let row: Vec<u8> = (0..w).flat_map(|x| [(x * 255 / w.max(1)) as u8, (y * 255 / h.max(1)) as u8, 128, 255]).collect();
        e.push_row(&row).unwrap();
        while e.next_piece(&mut piece) {
            out.extend_from_slice(&piece);
        }
    }
    e.finish().unwrap();
    while e.next_piece(&mut piece) {
        out.extend_from_slice(&piece);
    }
    out
}

/// A PNG's signature and IHDR claiming `w x h`, then `body` zeros (a picture whose body is never needed).
pub fn png_header(w: u32, h: u32, body: usize) -> Vec<u8> {
    let mut v = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&w.to_be_bytes());
    v.extend_from_slice(&h.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0]);
    v.extend_from_slice(&[0, 0, 0, 0]);
    v.resize(v.len() + body, 0);
    v
}
