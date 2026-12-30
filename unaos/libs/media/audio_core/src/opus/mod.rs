//! Opus, RFC 6716 with the RFC 8251 updates: the range decoder, SILK, CELT and the hybrid/transition logic
//! of the reference `opus_decoder.c`, fixed point and bit-exact with the normative reference decoder
//! (RFC 6716 §1 makes the reference implementation the specification); plus the Ogg Opus mapping
//! (RFC 7845: `OpusHead`, pre-skip, output gain, end trimming by granule position).
pub mod celt;
pub mod decoder;
pub mod range;
pub mod silk;

pub use decoder::OpusDecoder;

use crate::ogg::OggReader;
use crate::{Codec, Error, Format, Info, Pcm, Result, SeekPoint, Source};
use alloc::vec;
use alloc::vec::Vec;

/// RFC 7845 §5.1 identification header.
#[derive(Debug, Clone)]
pub struct OpusHead {
    pub channels: usize,
    pub pre_skip: u32,
    pub input_rate: u32,
    pub output_gain: i16,
    pub mapping_family: u8,
}

impl OpusHead {
    pub fn parse(d: &[u8]) -> Result<OpusHead> {
        if d.len() < 19 || &d[..8] != b"OpusHead" { return Err(Error::Invalid("OpusHead")); }
        if d[8] >> 4 != 0 { return Err(Error::Unsupported("OpusHead major version")); }
        let h = OpusHead {
            channels: d[9] as usize,
            pre_skip: u16::from_le_bytes([d[10], d[11]]) as u32,
            input_rate: u32::from_le_bytes([d[12], d[13], d[14], d[15]]),
            output_gain: i16::from_le_bytes([d[16], d[17]]),
            mapping_family: d[18],
        };
        if h.channels == 0 { return Err(Error::Invalid("OpusHead channel count")); }
        if h.mapping_family == 0 && h.channels > 2 { return Err(Error::Invalid("OpusHead family 0 with > 2 channels")); }
        if h.mapping_family != 0 { return Err(Error::Unsupported("Opus multistream (channel mapping family 1/255, owed)")); }
        Ok(h)
    }
}

/// An Ogg Opus stream (channel mapping family 0: mono/stereo).
pub struct OggOpus {
    r: OggReader,
    head: OpusHead,
    dec: OpusDecoder,
    skip: u64,
    /// Samples (per channel) handed out so far, after pre-skip.
    emitted: u64,
    /// Samples decoded including the pre-skip (to place the granule).
    decoded: u64,
    /// Granule of the first decoded sample (RFC 7845 §4.5: a stream may start at a granule > 0).
    granule_base: Option<i64>,
    buf: Vec<i16>,
    done: bool,
    /// SEEKTABLE2 (rmbp B469): the first audio page (after OpusHead/OpusTags, which end their pages).
    data_start: Option<u64>,
    /// The output length, once a seek has read the last page's granule.
    total: Option<u64>,
}

/// RFC 7845 §4.6: decode at least 80 ms (3840 samples at 48 kHz) before the target so the decoder converges.
pub const SEEK_PREROLL: u64 = 3840;

impl OggOpus {
    pub fn new(mut r: OggReader, first: &[u8]) -> Result<OggOpus> {
        let head = OpusHead::parse(first)?;
        // comment header
        let tags = r.next_packet()?.ok_or(Error::Eof)?;
        if !tags.data.starts_with(b"OpusTags") { return Err(Error::Invalid("OpusTags")); }
        let mut dec = OpusDecoder::new(head.channels);
        dec.decode_gain = head.output_gain as i32;
        let ch = head.channels;
        let data_start = r.at_page_boundary();
        Ok(OggOpus { r, skip: head.pre_skip as u64, head, dec, emitted: 0, decoded: 0, granule_base: None, buf: vec![0; 5760 * ch], done: false, data_start, total: None })
    }
}

impl Source for OggOpus {
    fn info(&self) -> Info {
        Info { rate: 48000, channels: self.head.channels as u16, bits: 16, frames: self.total, format: Format::Ogg, codec: Codec::Opus, float: false }
    }
    fn block(&mut self, pcm: &mut Pcm) -> Result<bool> {
        let ch = self.head.channels;
        loop {
            if self.done { return Ok(false); }
            let Some(p) = self.r.next_packet()? else { self.done = true; return Ok(false); };
            let n = match self.dec.decode(Some(&p.data), &mut self.buf, 5760) {
                Ok(n) => n,
                Err(_) => {
                    // a corrupt packet: conceal one 20 ms frame rather than stop
                    self.dec.decode(None, &mut self.buf, 960)?
                }
            };
            let mut start = 0usize;
            let mut end = n;
            self.decoded += n as u64;
            if self.skip > 0 {
                let s = (self.skip as usize).min(n);
                start = s;
                self.skip -= s as u64;
            }
            // the first page that completes a packet fixes the granule of sample 0 (RFC 7845 §4.5); a
            // later start is valid (a stream cut from a longer one) and only shifts the end limit
            if let (None, Some(g)) = (self.granule_base, p.granule) {
                self.granule_base = Some((g as i64 - self.decoded as i64).max(0));
            }
            // end trimming: the last page's granule bounds the total (RFC 7845 §4.4)
            if p.eos {
                if let Some(g) = p.granule {
                    let limit = g as i64 - self.granule_base.unwrap_or(0);
                    if limit < self.decoded as i64 {
                        let cut = (self.decoded as i64 - limit) as usize;
                        end = end.saturating_sub(cut).max(start);
                    }
                }
            }
            let frames = end - start;
            if frames == 0 { if p.eos { self.done = true; } continue; }
            pcm.set_int(ch, frames, 16);
            for c in 0..ch {
                for i in 0..frames { pcm.int[c][i] = self.buf[(start + i) * ch + c] as i32; }
            }
            self.emitted += frames as u64;
            if p.eos { self.done = true; }
            return Ok(true);
        }
    }
    /// SEEKTABLE2 (rmbp B469): the page granule bisection ([`OggReader::bisect`]) to the last page ending at or before
    /// the target granule less the 80 ms pre-roll; a fresh decoder starts with the packet after it, at that page's
    /// granule — known exactly, so `exact`; the pre-roll's PCM is the residual [`crate::Decoder::seek`] drops.
    fn seek(&mut self, t: u64) -> Result<Option<SeekPoint>> {
        let Some(start) = self.data_start else { return Ok(None) };
        if !self.r.can_seek() { return Ok(None); }
        if self.granule_base.is_none() {
            // the first audio page fixes where granule 0 lies (RFC 7845 §4.5): decode it once
            let mut scratch = Pcm::default();
            while self.granule_base.is_none() && !self.done { if !self.block(&mut scratch)? { break; } }
        }
        let base = self.granule_base.unwrap_or(0).max(0) as u64;
        let pre = self.head.pre_skip as u64;
        if let Some((_, g)) = self.r.bisect(start, u64::MAX)? { self.total = Some(g.saturating_sub(base + pre)); }
        let t = self.total.map_or(t, |n| t.min(n));
        let want = (t + pre + base).saturating_sub(SEEK_PREROLL);
        self.dec = OpusDecoder::new(self.head.channels);
        self.dec.decode_gain = self.head.output_gain as i32;
        self.done = false;
        if let Some((pb, g)) = self.r.bisect(start, want)?.filter(|&(_, g)| g >= base + pre) {
            self.r.resume(pb)?;
            self.skip = 0;
            self.decoded = g - base;
            self.emitted = g - base - pre;
            return Ok(Some(SeekPoint { byte: pb, sample: self.emitted, exact: true, table: "ogg", landed: self.emitted }));
        }
        // the target lies within the first 80 ms: from the top (the pre-skip is the convergence there)
        if !self.r.reposition(start)? { return Ok(None); }
        self.skip = pre;
        self.decoded = 0;
        self.emitted = 0;
        Ok(Some(SeekPoint { byte: start, sample: 0, exact: true, table: "ogg", landed: 0 }))
    }
}

// ---------------------------------------------------------------- Opus outside Ogg (SEEKTABLE2, rmbp B469)

/// A container's Opus packets, in decode order (Matroska/WebM's track through demux_core —
/// [`crate::container::open_demuxed`]; any other packet container). `None` = end of the track.
pub trait Packets: Send {
    fn next_packet(&mut self) -> Option<Vec<u8>>;
    /// DEMUX-READ-SPANS (SR1426): the last [`Packets::next_packet`] answered `None` because its source failed (a read
    /// fault: `Error::Io`; no memory), nothing consumed, not because the stream ended: the block is refused so and asked again.
    fn fault(&self) -> Option<Error> { None }
    /// DEMUXSIZE (SR10603): samples (48 kHz) of silence to give before the next packet; asked again before each one until it is 0.
    fn silence(&mut self) -> usize { 0 }
    /// VPLAYAUDIO (rmbp B475): samples (48 kHz) to cut from the END of the last returned packet's output — Matroska
    /// `DiscardPadding` (RFC 9559 §5.1.3.5.6). 0 = none.
    fn discard(&self) -> u64 { 0 }
    /// VPLAYAUDIO (rmbp B475): reposition at the last packet that starts at or before decoded sample `at` (48 kHz,
    /// counted from the track's first packet, pre-skip included); `Some((its start, its byte offset))`. `None` = no
    /// index here (nothing moved).
    fn seek_packet(&mut self, _at: u64) -> Option<(u64, u64)> { None }
    /// Whether the last [`Packets::seek_packet`]'s place is the packet's own, to the sample (else as near as the times say).
    fn exact(&self) -> bool { true }
    /// The decoded length (48 kHz, pre-skip included, the end padding cut) when the index knows it.
    fn total(&self) -> Option<u64> { None }
    /// The index that answers [`Packets::seek_packet`] (`matroska`).
    fn table(&self) -> &'static str { "packets" }
}

/// Opus from bare packets: the Matroska codec mapping (CodecPrivate = the `OpusHead` of RFC 7845 §5.1, CodecDelay =
/// the pre-skip in ns). The same decoder, output gain and pre-skip rule as [`OggOpus`]; the end trim is the
/// container's (`Packets::discard`, Matroska DiscardPadding); a seek is the container's packet index with the RFC 7845
/// §4.6 pre-roll (VPLAYAUDIO, rmbp B475).
pub struct OpusPackets {
    head: OpusHead,
    dec: OpusDecoder,
    src: alloc::boxed::Box<dyn Packets>,
    skip: u64,
    skip0: u64,
    buf: Vec<i16>,
}

impl OpusPackets {
    /// `head`: the `OpusHead` bytes; `codec_delay_ns`: the container's own pre-skip (0 = take `OpusHead`'s).
    pub fn new(head: &[u8], codec_delay_ns: u64, src: alloc::boxed::Box<dyn Packets>) -> Result<OpusPackets> {
        let head = OpusHead::parse(head)?;
        let mut dec = OpusDecoder::new(head.channels);
        dec.decode_gain = head.output_gain as i32;
        let skip = if codec_delay_ns > 0 { codec_delay_ns * 48 / 1_000_000 } else { head.pre_skip as u64 };
        let ch = head.channels;
        Ok(OpusPackets { head, dec, src, skip, skip0: skip, buf: vec![0; 5760 * ch] })
    }
}

impl Source for OpusPackets {
    fn info(&self) -> Info {
        let frames = self.src.total().map(|t| t.saturating_sub(self.skip0));
        Info { rate: 48000, channels: self.head.channels as u16, bits: 16, frames, format: Format::Unknown, codec: Codec::Opus, float: false }
    }
    fn block(&mut self, pcm: &mut Pcm) -> Result<bool> {
        let ch = self.head.channels;
        loop {
            let quiet = self.src.silence();
            if quiet > 0 {
                let s = (self.skip as usize).min(quiet);
                self.skip -= s as u64;
                if quiet == s { continue; }
                pcm.set_int(ch, quiet - s, 16);
                return Ok(true);
            }
            let fault = self.src.fault();
            let Some(p) = self.src.next_packet() else { return self.src.fault().or(fault).map_or(Ok(false), Err) }; // DEMUX-READ-SPANS (SR1426)
            let n = match self.dec.decode(Some(&p), &mut self.buf, 5760) {
                Ok(n) => n,
                Err(_) => self.dec.decode(None, &mut self.buf, 960)?, // a corrupt packet: conceal one 20 ms frame
            };
            let s = (self.skip as usize).min(n);
            self.skip -= s as u64;
            let e = n.saturating_sub(self.src.discard() as usize).max(s); // DiscardPadding: the tail is padding
            if e == s { continue; }
            pcm.set_int(ch, e - s, 16);
            for c in 0..ch {
                for i in 0..e - s { pcm.int[c][i] = self.buf[(s + i) * ch + c] as i32; }
            }
            return Ok(true);
        }
    }
    /// VPLAYAUDIO (rmbp B475): the container's packet index. A fresh decoder restarts at the last packet starting
    /// 80 ms (RFC 7845 §4.6) before the target; its start is known exactly (the index counts each packet's samples
    /// from its TOC), so `exact`; the pre-roll's PCM is the residual [`crate::Decoder::seek`] drops. A target in the
    /// first 80 ms restarts from the top with the pre-skip.
    fn seek(&mut self, t: u64) -> Result<Option<SeekPoint>> {
        let want = (t + self.skip0).saturating_sub(SEEK_PREROLL);
        let Some((start, byte)) = self.src.seek_packet(want) else { return self.src.fault().map_or(Ok(None), Err) }; // DEMUXSIZE (SR10603)
        self.dec = OpusDecoder::new(self.head.channels);
        self.dec.decode_gain = self.head.output_gain as i32;
        let table = self.src.table();
        if start >= self.skip0 {
            self.skip = 0;
            let sample = start - self.skip0;
            return Ok(Some(SeekPoint { byte, sample, exact: self.src.exact(), table, landed: sample }));
        }
        let Some((_, byte)) = self.src.seek_packet(0) else { return self.src.fault().map_or(Ok(None), Err) };
        self.skip = self.skip0;
        Ok(Some(SeekPoint { byte, sample: 0, exact: true, table, landed: 0 }))
    }
}
