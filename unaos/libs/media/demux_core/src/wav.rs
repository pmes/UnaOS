// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAIMPORTWAV (LEDGER SR889) — RIFF/WAVE as a one-track PCM table.
//!
//! CHARTER: Stria — shared-core. The editor's reel open reads a `.wav` as the same [`Track`] / [`Sample`] shape the MP4 and
//! Matroska arms produce (one `Codec::Pcm` audio track, packets of [`FRAMES`] sample frames), so its PCM decoder and mix
//! need no second road. It is reached ONLY through [`Demuxer::open_wav`]: [`crate::probe`] and [`Demuxer::open`] stay
//! WAV-blind, because a player plays a bare WAV through audio_core's own reader exactly when the demuxer refuses it.
//! Accepted: `fmt ` tag 1 (8-bit unsigned, 16 / 24 / 32-bit integer), tag 3 (32 / 64-bit float), and WAVE_FORMAT_EXTENSIBLE
//! whose SubFormat is one of those with valid bits at or below the container (decoded at the container width), RF64 / BW64 with its `ds64` data size (STRIAWAVVALIDBITS, SR937) and a non-data chunk's 0xFFFFFFFF size from the ds64 table (STRIAWAVVALIDBITSNEXT, SR982); 1..=8 channels; a `data` size 0 / 0xFFFFFFFF (streamed) runs to the end of the file (STRIAIMPORTWAVWIDE, SR920); a file cut short opens to its cut through Demuxer::open_wav_partial (STRIAWAVPARTIAL, SR9951). Everything else is refused by name (`wav: ...`).

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::at::Fetch;
use crate::{Codec, Demuxer, Error, Format, Parsed, Sample, Timebase, Track, TrackKind};

/// Sample frames per packet (the last packet is shorter).
pub const FRAMES: u64 = 1024;

/// True when `b` starts with a RIFF/WAVE header (`RIFF` at 0, `WAVE` at 8).
pub fn is_wav(b: &[u8]) -> bool {
    b.len() >= 12 && (&b[0..4] == b"RIFF" || &b[0..4] == b"RF64" || &b[0..4] == b"BW64") && &b[8..12] == b"WAVE" // STRIAWAVVALIDBITS (SR937): RF64 / BW64 (EBU Tech 3306 / ITU-R BS.2088) are WAV too
}

impl Demuxer {
    /// STRIAIMPORTWAV (SR889): open a RIFF/WAVE file as a one-track PCM demuxer (the editor's door; [`Demuxer::open`]
    /// refuses a WAV). Not RIFF/WAVE: [`Error::UnknownFormat`].
    pub fn open_wav(data: Vec<u8>) -> Result<Demuxer, Error> {
        if !is_wav(&data) {
            return Err(Error::UnknownFormat);
        }
        Demuxer::open_with(data, false, true)
    }
}

fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// The `fmt ` chunk's body as (bits, float, channels, rate), or the refusal by name.
fn fmt_of(f: &[u8]) -> Result<(u16, bool, u16, u32), Error> {
    if f.len() < 16 {
        return Err(Error::Invalid("wav: short fmt chunk"));
    }
    let mut tag = le16(f, 0);
    let ch = le16(f, 2);
    let rate = le32(f, 4);
    let align = le16(f, 12);
    let bits = le16(f, 14);
    if tag == 0xFFFE {
        if f.len() < 40 {
            return Err(Error::Invalid("wav: short WAVE_FORMAT_EXTENSIBLE"));
        }
        let valid = le16(f, 18);
        if valid > bits { // STRIAWAVVALIDBITS (SR937): valid bits at or below the container are left-justified, decoded at the container width
            return Err(Error::Unsupported("wav: sample layout (8/16/24/32-bit integer or 32/64-bit float)"));
        }
        tag = le16(f, 24); // the SubFormat GUID's first two bytes are the format tag
    }
    let float = match (tag, bits) {
        (1, 8 | 16 | 24 | 32) => false,
        (3, 32 | 64) => true,
        (1, _) | (3, _) => return Err(Error::Unsupported("wav: sample layout (8/16/24/32-bit integer or 32/64-bit float)")),
        _ => return Err(Error::Unsupported("wav: compressed format tag")),
    };
    if !(1..=8).contains(&ch) {
        return Err(Error::Unsupported("wav: channels"));
    }
    if rate == 0 {
        return Err(Error::Invalid("wav: sample rate 0"));
    }
    if align as u32 != ch as u32 * (bits as u32 / 8) {
        return Err(Error::Invalid("wav: block align"));
    }
    Ok((bits, float, ch, rate))
}

/// The one-track table of a RIFF/WAVE file (the caller checked [`is_wav`]).
pub(crate) fn parse(f: &mut Fetch, partial: bool) -> Result<Parsed, Error> {
    // DEMUX-READ-SPANS (SR1424): the chunk walk through the window; `fmt ` and the ds64 head read as regions.
    let flen = f.len();
    let riff = f.get(0, 4)? == b"RIFF";
    let mut fmt: Option<(u16, bool, u16, u32)> = None;
    let mut p = 12usize;
    let mut table: Option<BTreeMap<[u8; 4], usize>> = None; // DEMUXSIZE (SR10603): the ds64 table, read once
    loop {
        if p.checked_add(8).is_none_or(|e| e > flen) {
            return Err(Error::Invalid(if fmt.is_none() { "wav: no fmt chunk" } else { "wav: no samples" }));
        }
        let h: [u8; 8] = f.get(p, 8)?.try_into().map_err(|_| Error::Truncated)?;
        let id = &h[0..4];
        let len = match le32(&h, 4) { 0xFFFF_FFFF if id != b"data" && !riff => {
                if table.is_none() {
                    table = Some(rf64_table(&ds64_head(f)?)?);
                }
                table.as_ref().and_then(|t| t.get(id)).copied().ok_or(MISS)?
            }, l => l as usize }; // STRIAWAVVALIDBITSNEXT (SR982): an RF64 / BW64 non-data chunk sized 0xFFFFFFFF takes its size from the ds64 table
        let body = p + 8;
        match id {
            b"fmt " => {
                let end = body.checked_add(len).filter(|&e| e <= flen).ok_or(Error::Truncated)?;
                fmt = Some(fmt_of(&f.region(body, end - body, "fmt chunk")?)?);
            }
            b"data" => {
                let (bits, float, ch, rate) = fmt.ok_or(Error::Invalid("wav: no fmt chunk"))?;
                let len = if len == 0xFFFF_FFFF && !riff { rf64_data_len(&ds64_head(f)?)? } else if len == 0 || len == 0xFFFF_FFFF { flen - body } else { len }; // STRIAWAVVALIDBITS (SR937): an RF64 / BW64 data size comes from ds64. STRIAIMPORTWAVWIDE (SR920): a streamed data size runs to the end of the file
                let len = if partial { len.min(flen - body) } else { len }; // STRIAWAVPARTIAL (SR9951): a WAV cut short opens to its cut (body <= flen: the walk checked p + 8)
                if !body.checked_add(len).is_some_and(|e| e <= flen) {
                    return Err(Error::Invalid("wav: data chunk runs past the end of the file"));
                }
                let fb = ch as u64 * (bits as u64 / 8);
                let frames = len as u64 / fb;
                if frames == 0 {
                    return Err(Error::Invalid("wav: no samples"));
                }
                let mut samples = Vec::new();
                crate::grow(&mut samples, frames.div_ceil(FRAMES) as usize)?; // at most the data chunk's bytes / 1024
                let mut at = 0u64;
                while at < frames {
                    let n = FRAMES.min(frames - at);
                    samples.push(Sample {
                        track_index: 0,
                        offset: body as u64 + at * fb,
                        size: (n * fb) as u32,
                        pts: at as i64,
                        dts: at as i64,
                        duration: n,
                        keyframe: true,
                        discard_ns: 0,
                        depends: 0,
                    });
                    at += n;
                }
                let track = Track {
                    id: 1,
                    kind: TrackKind::Audio,
                    codec: Codec::Pcm { bits, float, big_endian: false },
                    codec_name: String::from(if float { "WAVE_FORMAT_IEEE_FLOAT" } else { "WAVE_FORMAT_PCM" }),
                    config: Vec::new(),
                    timebase: Timebase { num: 1, den: rate as u64 },
                    width: 0,
                    height: 0,
                    sample_rate: rate,
                    channels: ch,
                    codec_delay_ns: 0,
                    sample_count: 0,
                    duration_ns: 0,
                    frame_prefix: Vec::new(),
                    trim_start_ns: 0,
                    play_ns: None,
                    edit: None,
                    smpb: None, colour: None, btrt: None,
                };
                return Ok(Parsed { format: Format::Wav, tracks: alloc::vec![track], samples: alloc::vec![samples], declared_duration_ns: None, edits: alloc::vec![Vec::new()] });
            }
            _ => {}
        }
        p = body.checked_add(len).and_then(|e| e.checked_add(len & 1)).ok_or(Error::Truncated)?;
    }
}

// ---- STRIAWAVVALIDBITS (LEDGER SR937): RF64 / BW64 ds64 data size (named tail block) ----

/// STRIAWAVVALIDBITS (SR937): the 64-bit `data` size of an RF64 / BW64 file, read from its `ds64` chunk, which must be
/// the first chunk (offset 12: riffSize u64, dataSize u64, sampleCount u64, tableLength u32). A size past `usize` is
/// `usize::MAX`, which the caller refuses as running past the end of the file.
fn rf64_data_len(data: &[u8]) -> Result<usize, Error> {
    if data.len() < 20 + 28 || &data[12..16] != b"ds64" || le32(data, 16) < 28 {
        return Err(Error::Invalid("wav: RF64 without a ds64 chunk"));
    }
    let mut b = [0u8; 8];
    b.copy_from_slice(&data[28..36]);
    Ok(usize::try_from(u64::from_le_bytes(b)).unwrap_or(usize::MAX))
}

// ---- STRIAWAVVALIDBITSNEXT (LEDGER SR982): RF64 / BW64 ds64 table sizes (named tail block) ----

/// STRIAWAVVALIDBITSNEXT (SR982): the 64-bit size of an RF64 / BW64 non-data chunk whose 32-bit size is 0xFFFFFFFF, read
/// from the `ds64` chunk's table (EBU Tech 3306: tableLength u32 at offset 44, entries of chunkId[4] + chunkSize u64 from
/// offset 48, inside the ds64 chunk). A size past `usize` is `usize::MAX`, which the walk then stops on.
/// DEMUXSIZE (SR10603): the whole table by chunk id (an id's first entry is its size).
fn rf64_table(data: &[u8]) -> Result<BTreeMap<[u8; 4], usize>, Error> {
    if data.len() < 48 || &data[12..16] != b"ds64" || le32(data, 16) < 28 {
        return Err(MISS);
    }
    let end = (20usize.saturating_add(le32(data, 16) as usize)).min(data.len());
    let n = le32(data, 44) as usize;
    let mut out = BTreeMap::new();
    for e in data.get(48..end).unwrap_or(&[]).chunks_exact(12).take(n) {
        let size = u64::from_le_bytes([e[4], e[5], e[6], e[7], e[8], e[9], e[10], e[11]]);
        out.entry([e[0], e[1], e[2], e[3]]).or_insert(usize::try_from(size).unwrap_or(usize::MAX));
    }
    Ok(out)
}

const MISS: Error = Error::Invalid("wav: RF64 chunk size not in the ds64 table");

// ---- STRIAWAVPARTIAL (LEDGER SR9951): a WAV cut short opens to its cut (named tail block) ----

impl Demuxer {
    /// STRIAWAVPARTIAL (SR9951): the WAV twin of [`Demuxer::open_partial`]. A RIFF/WAVE file cut short (a partial copy, an
    /// interrupted download) opens up to its cut: a `data` chunk that runs past the end is clamped to it and a partial last
    /// frame is dropped, where [`Demuxer::open_wav`] refuses the file. A whole file opens exactly as with
    /// [`Demuxer::open_wav`]; a cut before the first sample frame is still refused by name. No caller in the tree but its
    /// tests: the consumer is audio_core's container open (owed NLE-WAV-PARTIAL-PLAYER). Not RIFF/WAVE: [`Error::UnknownFormat`].
    pub fn open_wav_partial(data: Vec<u8>) -> Result<Demuxer, Error> {
        if !is_wav(&data) {
            return Err(Error::UnknownFormat);
        }
        Demuxer::open_with(data, true, true)
    }
}

// ---- DEMUX-READ-SPANS (LEDGER SR1424): a WAV over a face's source (named tail block) ----

/// The file's head the ds64 readers see: its first min(length, max(48, 20 + the ds64 chunk's size)) bytes, so their
/// length checks read exactly what the whole file gave them (a region: capped by the open's `head_max` over a source).
fn ds64_head<'a>(f: &mut Fetch<'a>) -> Result<alloc::borrow::Cow<'a, [u8]>, Error> {
    let len = f.len();
    let size = if len >= 20 { le32(f.get(16, 4)?, 0) as usize } else { 0 };
    let n = len.min(48usize.max(20usize.saturating_add(size)));
    f.region(0, n, "ds64 chunk")
}

/// DEMUX-READ-SPANS (SR1424): [`is_wav`] over a face's source (its first 12 bytes; a fault refuses).
pub fn is_wav_at(src: &dyn crate::ReadAt) -> Result<bool, Error> {
    if src.len() < 12 {
        return Ok(false);
    }
    let mut b = [0u8; 12];
    crate::at::read_exact(src, 0, &mut b)?;
    Ok(is_wav(&b))
}

impl Demuxer {
    /// DEMUX-READ-SPANS (SR1424): [`Demuxer::open_wav`] over a face's source.
    pub fn open_wav_at(src: alloc::sync::Arc<dyn crate::ReadAt>, opts: crate::OpenOptions) -> Result<Demuxer, Error> {
        if !is_wav_at(&*src)? {
            return Err(Error::UnknownFormat);
        }
        Demuxer::open_store(crate::at::Store::At(src), opts, false, true)
    }
    /// DEMUX-READ-SPANS (SR1424): [`Demuxer::open_wav_partial`] over a face's source.
    pub fn open_wav_partial_at(src: alloc::sync::Arc<dyn crate::ReadAt>, opts: crate::OpenOptions) -> Result<Demuxer, Error> {
        if !is_wav_at(&*src)? {
            return Err(Error::UnknownFormat);
        }
        Demuxer::open_store(crate::at::Store::At(src), opts, true, true)
    }
}
