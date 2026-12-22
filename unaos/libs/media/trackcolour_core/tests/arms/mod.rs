// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! COLOUR-OF-ONE-ROAD (LEDGER SR1583): what a `colour_of` answers, as text, over every tracked film and over each arm's own
//! bytes. tests/colour.golden is this text recorded from gneiss_pal's `colour_of` at f6aed4cdd, BEFORE the arms moved here
//! (never re-made from the function under test). Two tests hold it: this crate's tests/golden.rs, and gneiss_pal's
//! tests/track_colour.rs through its re-export.

use demux_core::colour::Colour;
use demux_core::{Codec, Demuxer, Track, TrackKind};

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

/// Parameter sets written by demux_core's tests/seek_index.rs (its own bit writer).
const AVCC: [(&str, &str); 4] = [
    ("9/16/9 limited", "014d001effe1000c674d001eed88f4d42440240801000468ce3880"),
    ("1/1/1 full, reorder hint", "014d001effe10010674d001eed88f4dc0404041e1108b24001000468ce3880"),
    ("no video_signal_type", "014d001effe1000c674d001eed88f403c221164801000468ce3880"),
    ("not an avcC", "010203"),
];
const AV1C_HDR: &str = "81000c000a08181dcfcbc00000002a050103e801902a1902b53f4ac12b85cc0821890bc7500d54390003e80000000052";
const AV1C_BARE: &str = "81000c00";
/// A temporal unit: the delimiter, a sequence header stating 1/1/6 full, padding.
const AV1_TU: &str = "12000a0a181dcfcbc0202020d0807a02aa55";

pub fn rows(colour_of: impl Fn(&Track, &[u8]) -> Option<Colour>) -> String {
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().map(|a| a.join("unaos/libs/media/demux_core/tests/data/wpt")).find(|p| p.is_dir()).expect("the tracked films");
    let mut files: Vec<_> = std::fs::read_dir(data).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "mp4" || x == "webm")).collect();
    files.sort();
    let mut out = String::new();
    let mut vp9 = None;
    let mut any: Option<Track> = None;
    for p in &files {
        let d = Demuxer::open(std::fs::read(p).unwrap()).unwrap();
        let name = p.file_name().unwrap().to_string_lossy();
        for (i, t) in d.tracks().iter().enumerate() {
            let samples: Vec<_> = d.samples().iter().filter(|s| s.track_index == i).collect();
            let first = d.sample_data(samples[0]);
            out += &format!("{name} track {} {:?}: {:?}; no sample: {:?}\n", t.id, t.codec, colour_of(t, first), colour_of(t, &[]));
            let later: Vec<_> = samples.iter().map(|s| colour_of(t, d.sample_data(s))).collect();
            out += &format!("  by sample: {} of {} state one\n", later.iter().flatten().count(), later.len());
            if t.codec == Codec::Vp9 && vp9.is_none() {
                vp9 = Some((t.clone(), first.to_vec()));
            }
            if t.kind == TrackKind::Video {
                any.get_or_insert_with(|| t.clone());
            }
        }
    }
    let track = |codec: Codec, config: Vec<u8>| Track { codec, config, ..any.clone().unwrap() };
    for (name, c) in AVCC {
        out += &format!("avcC {name}: {:?}\n", colour_of(&track(Codec::Avc, hex(c)), &[]));
    }
    for (name, c, first) in [("hdr metadata", AV1C_HDR, ""), ("the record wins", AV1C_HDR, AV1_TU), ("in-band", AV1C_BARE, AV1_TU), ("nothing", AV1C_BARE, "")] {
        out += &format!("av1C {name}: {:?}\n", colour_of(&track(Codec::Av1, hex(c)), &hex(first)));
    }
    let (t, f) = vp9.expect("a tracked VP9 film");
    for cs in 0..8u8 {
        for full in [0u8, 1] {
            let mut f = f.clone();
            f[4] = (f[4] & 0x0F) | cs << 5 | full << 4; // profile 0: color_space at bits 32-34, color_range at 35
            out += &format!("vp9 color_space {cs} range {full}: {:?}\n", colour_of(&t, &f));
        }
    }
    for codec in [Codec::Vp8, Codec::Hevc, Codec::Aac, Codec::TestPattern] {
        out += &format!("{codec:?}: {:?}\n", colour_of(&track(codec.clone(), hex(AV1C_HDR)), &hex(AV1_TU)));
    }
    out
}
