// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DEMUX-READ-SPANS-PLAYER (LEDGER SR1435): what the host Player plays from, opened ONCE.
//!
//! A file is opened through its source (`stria::file_at`, the face's `ReadAt`), never read into memory whole: a container
//! through `Demuxer::open_at` (the twin of the Player's `Demuxer::open`: every top-level box walked, the sample tables
//! held, each sample's bytes read when played), else a bare audio file through audio_core's own decoder over
//! [`crate::file_at::Reader`]. Bytes in hand ([`Opened::from_bytes`], `Player::open`) take the same two doors, the bare
//! one over the same Reader (a `Vec<u8>` is a `ReadAt`). The bus asks [`Opened::audio_rate`] of the one open it then
//! plays: the file is parsed once, not twice. A read fault at open is a named refusal (`OpenError::Container` of
//! `Error::Read`), never a fall through to "not media".

use std::sync::Arc;

use gneiss_pal::dsp::audio::{self as ac, AudioDecoder};
use gneiss_pal::dsp::demux::{Codec, Demuxer, Error as DemuxError, OpenOptions, ReadAt, ReadFault};
use gneiss_pal::dsp::video::{colour_of, reorder_depth};

use crate::file_at::{FaultSlot, Reader};
use crate::media::OpenError;

/// SR1435: a bare audio file's bytes, read through the ONE [`Reader`]; the fault that ended a decode kept by name.
/// PLAYERFACE (SR1453): cloned into the editor's Sources (the same source and fault slot: one file, one Reader kind).
#[derive(Clone)]
pub struct BareSrc {
    src: Arc<dyn ReadAt>,
    fault: FaultSlot,
}

impl BareSrc {
    pub fn new(src: Arc<dyn ReadAt>) -> BareSrc {
        BareSrc { src, fault: Default::default() }
    }
    /// A fresh decoder from the top of the file (each one its own [`Reader`], all sharing this source's fault slot).
    pub(crate) fn decoder(&self) -> ac::Result<ac::Decoder> {
        <ac::Decoder as AudioDecoder>::open(Box::new(Reader::new(self.src.clone(), self.fault.clone())))
    }
    /// DEMUX-READ-SPANS-PLAYER (LEDGER SR1437): a fresh decoder whose next block starts at output sample `at`, and `at`:
    /// through audio_core's seek (`Decoder::seek_sample`) when the codec restarts there sample-exactly (FILEFACTS's ONE
    /// predicate, `nle::bare_seeks`: PCM, FLAC, Vorbis, MP3 by MP3-FAST's walk table, AAC-LC; not HE-AAC, not Opus) and the
    /// point it lands on is exact, so `at` = `target`; otherwise from the top (`at` = 0) and the caller decodes and drops
    /// up to `target`, as the Player always did. Either way every sample from `at` on is the whole decode's own: the seek
    /// keeps today's accuracy, and reads only what the restart needs.
    pub fn open_at_sample(&self, target: u64) -> ac::Result<(ac::Decoder, u64)> {
        let mut dec = self.decoder()?;
        if target == 0 {
            return Ok((dec, 0));
        }
        let info = dec.info();
        let sbr = info.format == ac::Format::Adts && crate::nle::adts_rate(&self.head(3)).is_some_and(|r| info.rate == 2 * r);
        if !crate::nle::bare_seeks(info.codec, sbr) {
            return Ok((dec, 0));
        }
        match dec.seek_sample(target)? {
            Some(p) if p.exact => Ok((dec, p.landed)),
            Some(_) => Ok((self.decoder()?, 0)), // an estimate: from the top, exact as before
            None => Ok((dec, 0)),                // no table: nothing moved
        }
    }
    /// The read fault that ended the last failed decode, taken (`None`: the decoder's own refusal, not the file's).
    pub(crate) fn take_fault(&self) -> Option<ReadFault> {
        self.fault.lock().ok().and_then(|mut s| s.take())
    }
    /// The first `n` bytes (fewer at a shorter file); empty on a fault (the next decode names it).
    pub(crate) fn head(&self, n: usize) -> Vec<u8> {
        let mut b = vec![0u8; (self.src.len().min(n as u64)) as usize];
        if crate::file_at::read_exact(&*self.src, 0, &mut b).is_err() {
            b.clear();
        }
        b
    }
}

/// SR1435: one stream opened once, ready for `Player::open_opened`.
pub enum Opened {
    /// A container (MP4 / Matroska / WebM) the demuxer opened: decode times derived, the colour filled.
    Demux { demux: Demuxer, file_bytes: u64 },
    /// A bare audio file (MP3 / Ogg / FLAC / WAV / AIFF / ADTS): its source and the decoder its open made.
    Bare { src: BareSrc, dec: Box<ac::Decoder>, info: ac::Info, file_bytes: u64 },
}

impl Opened {
    /// Bytes in hand: today's doors exactly (`Demuxer::open`, then audio_core's decoder over the same bytes).
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Opened, OpenError> {
        let file_bytes = bytes.len() as u64;
        match Demuxer::open(bytes.clone()) {
            Ok(mut demux) => {
                // DEMUXWIRE (SR213): a Matroska video track's decode times from its codec's reorder depth; NLEPROBEHDRWIRE (SR305): the bitstream's colour where the container states none.
                demux.derive_dts(reorder_depth);
                demux.fill_colour(colour_of);
                Ok(Opened::Demux { demux, file_bytes })
            }
            Err(container_err) => Opened::bare(BareSrc::new(Arc::new(bytes)), file_bytes, container_err),
        }
    }

    /// A file through its source, never whole: `Demuxer::open_at`, else the bare door over the same source.
    pub fn from_source(src: Arc<dyn ReadAt>) -> Result<Opened, OpenError> {
        let file_bytes = src.len();
        // NOCUES-PLAYER (LEDGER SR1535): a Matroska head opens by its head (`cueless_lazy`: an indexed open, a cue-less one
        // walked as it plays, media/walkgate.rs); every other container opens paged, as before
        let mut head = [0u8; 8];
        let n = crate::file_at::read_exact(&*src, 0, &mut head[..src.len().min(8) as usize]).map(|_| src.len().min(8) as usize).map_err(|e| OpenError::Container(DemuxError::Read(e)))?;
        let mkv = gneiss_pal::dsp::demux::probe(&head[..n]) == Some(gneiss_pal::dsp::demux::Format::Matroska);
        let opened = if mkv { Demuxer::open_indexed_at(src.clone(), OpenOptions { cueless_lazy: true, ..OpenOptions::default() }) } else { Demuxer::open_at(src.clone(), OpenOptions::default()) };
        match opened {
            Ok(mut demux) => {
                demux.derive_dts(reorder_depth);
                demux.try_fill_colour(colour_of).map_err(OpenError::Container)?;
                Ok(Opened::Demux { demux, file_bytes })
            }
            Err(e @ DemuxError::Read(_)) => Err(OpenError::Container(e)), // the file's fault, by name: never "not media"
            Err(container_err) => Opened::bare(BareSrc::new(src), file_bytes, container_err),
        }
    }

    /// The bare door, or the container's refusal when audio_core does not take the bytes either (a read fault named).
    fn bare(src: BareSrc, file_bytes: u64, container_err: DemuxError) -> Result<Opened, OpenError> {
        match src.decoder() {
            Ok(dec) => {
                let info = dec.info();
                Ok(Opened::Bare { src, dec: Box::new(dec), info, file_bytes })
            }
            Err(_) => Err(OpenError::Container(src.take_fault().map(DemuxError::Read).unwrap_or(container_err))),
        }
    }

    /// The audio sample rate this stream plays at (0: no decodable audio): what the bus opens the output with, asked of
    /// the open it then plays (`Player::probe_audio_rate`'s answer, without a second parse).
    pub fn audio_rate(&self) -> u32 {
        match self {
            Opened::Demux { demux, .. } => demux.audio_track().map(|t| if t.codec == Codec::Opus { 48_000 } else { t.sample_rate }).unwrap_or(0),
            Opened::Bare { info, .. } => info.rate,
        }
    }
}
