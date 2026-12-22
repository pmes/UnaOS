// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Stria — shared-core. COLOUR-OF-ONE-ROAD (LEDGER SR1583): the colour a video track's own bitstream states. The
//! host's face (`gneiss_pal::dsp::video::colour_of` is this function) and ring-3 Stria hand it to
//! `demux_core::Demuxer::try_fill_colour` by name, so a film with no container colour is the same picture on both.
#![no_std]
#![forbid(unsafe_code)]

use demux_core::colour::Colour;
use demux_core::{Codec, Track};

/// NLEPROBEHDRWIRE (LEDGER SR305): the bitstream's colour of a video track, read by its codec core from the track's decoder
/// configuration — what `Demuxer::fill_colour` takes as the fallback for what the container did not say (NLEPROBEHDR SR226;
/// demux_core links no decoder). `first`: the track's first sample, empty when the caller has none.
/// - H.264 (feature `h264`): `h264_core::ps::avcc_sps`'s VUI, only when video_signal_type is present.
/// - AV1 (feature `av1`): `av1_core::image::stream_codes` (the av1C configOBUs, else `first`'s in-band sequence header,
///   AV1INBANDCOLOUR SR366) mapped by `Colour::from_av1` (KERNELCOLOUR B952: color_config, plus the METADATA OBUs' content
///   light levels and mastering display).
/// - VP9: `vp9_core::header::header_codes` (the first key frame's color_space / color_range, AV1INBANDSIZE SR379).
/// - Anything else: `None`. VP8 states none; HEVC-VUI is owed (hevc_core's SPS carries the VUI colour, but its hvcC SPS
///   reader is still the depth's own walk).
pub fn colour_of(track: &Track, first: &[u8]) -> Option<Colour> {
    match &track.codec {
        #[cfg(feature = "h264")]
        Codec::Avc => {
            let s = h264_core::ps::avcc_sps(&track.config)?;
            if !s.video_signal_type {
                return None;
            }
            Some(Colour {
                primaries: s.colour_primaries,
                transfer: s.transfer_characteristics,
                matrix: s.matrix_coefficients,
                full_range: Some(s.full_range),
                mastering: None,
                light: None,
            })
        }
        #[cfg(feature = "av1")]
        Codec::Av1 => av1_core::image::stream_codes(&track.config, first).map(|(c, l, m)| Colour::from_av1(c, l, m)),
        Codec::Vp9 => vp9_core::header::header_codes(first).map(|(primaries, transfer, matrix, full)| Colour { primaries, transfer, matrix, full_range: Some(full), mastering: None, light: None }),
        _ => None,
    }
}
