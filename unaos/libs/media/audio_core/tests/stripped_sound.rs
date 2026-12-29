// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATROSKA-SOUND-PREFIX (LEDGER SR1582): a Matroska sound track whose frames are header-stripped (ContentCompAlgo 3, RFC 9559
//! §5.1.4.1.31.6: the bytes every frame starts with are written once, in the track) plays as the same track does unstripped.

use std::sync::Arc;

use audio_core::container::open_demuxed;
use audio_core::Pcm;
use demux_core::{Demuxer, OpenOptions, ReadAt, ReadFault};

/// RFC 8251's test vector 7 (opus_demo's framing: length u32 BE, range u32 BE, packet).
const OPUS: &[u8] = include_bytes!("data/opus/t07.bit");
const VORBIS: &[u8] = include_bytes!("../../demux_core/tests/data/wpt/test-av-384k-44100Hz-1ch-320x240-30fps-10kfr.webm");

fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    [id, &(body.len() as u64 | 1 << 56).to_be_bytes()[..], body].concat()
}

/// One sound track of `frames` (20 ms apart), `cut` bytes stripped from the front of each and stated in the track.
fn file(codec: &[u8], private: &[u8], delay: u64, rate: f64, bits: u8, frames: &[Vec<u8>], cut: usize) -> Vec<u8> {
    let prefix = &frames[0][..cut];
    let audio = [el(&[0xB5], &rate.to_be_bytes()), el(&[0x9F], &[1]), if bits > 0 { el(&[0x62, 0x64], &[bits]) } else { vec![] }].concat();
    let mut t = [el(&[0xD7], &[1]), el(&[0x83], &[2]), el(&[0x86], codec), el(&[0x63, 0xA2], private), el(&[0x56, 0xAA], &delay.to_be_bytes()), el(&[0xE1], &audio)].concat();
    if cut > 0 {
        let c = el(&[0x50, 0x34], &[el(&[0x42, 0x54], &[3]), el(&[0x42, 0x55], prefix)].concat());
        t.extend(el(&[0x6D, 0x80], &el(&[0x62, 0x40], &c)));
    }
    let mut cl = el(&[0xE7], &[0]);
    for (k, f) in frames.iter().enumerate() {
        assert_eq!(&f[..cut], prefix, "every frame starts with the prefix");
        cl.extend(el(&[0xA3], &[&[0x81], &(k as i16 * 20).to_be_bytes()[..], &[0x80], &f[cut..]].concat()));
    }
    let info = el(&[0x15, 0x49, 0xA9, 0x66], &el(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()));
    let seg = [info, el(&[0x16, 0x54, 0xAE, 0x6B], &el(&[0xAE], &t)), el(&[0x1F, 0x43, 0xB6, 0x75], &cl)].concat();
    [el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"matroska")), el(&[0x18, 0x53, 0x80, 0x67], &seg)].concat()
}

/// A source that never offers its bytes as a slice (ring 3's shape).
struct Src(Vec<u8>);
impl ReadAt for Src {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        self.0.read_at(offset, buf)
    }
}

/// What the door plays: the stated frames, the sound, and the sound after a seek to the middle.
fn play(d: Demuxer) -> Result<(Option<u64>, Vec<f32>, Vec<f32>), String> {
    let mut s = open_demuxed(d).map_err(|e| format!("{e:?}"))?;
    let frames = s.info().frames;
    let all = |s: &mut dyn audio_core::Source| -> Result<Vec<f32>, String> {
        let (mut pcm, mut out) = (Pcm::default(), Vec::new());
        while s.block(&mut pcm).map_err(|e| format!("{e:?}"))? {
            if pcm.flt.first().is_some_and(|c| !c.is_empty()) && pcm.int.first().is_none_or(|c| c.is_empty()) {
                out.extend_from_slice(&pcm.flt[0]);
            } else {
                out.extend(pcm.int[0].iter().map(|&v| v as f32));
            }
        }
        Ok(out)
    };
    let top = all(&mut *s)?;
    s.seek(frames.unwrap_or(0) / 2).map_err(|e| format!("{e:?}"))?;
    let mid = all(&mut *s)?;
    Ok((frames, top, mid))
}

fn same(name: &str, whole: Vec<u8>, stripped: Vec<u8>) -> bool {
    let want = play(Demuxer::open(whole).unwrap()).unwrap();
    assert!(want.1.iter().any(|v| *v != 0.0), "{name}: not silence");
    let mut ok = true;
    for (road, d) in [("memory", Demuxer::open(stripped.clone()).unwrap()), ("source", Demuxer::open_at(Arc::new(Src(stripped.clone())), OpenOptions::default()).unwrap())] {
        let got = play(d);
        let eq = got.as_ref() == Ok(&want);
        match &got {
            Ok(g) => println!("{name} over {road}: states {:?} (want {:?}), plays {} frames (want {}), equal {eq}", g.0, want.0, g.1.len(), want.1.len()),
            Err(e) => println!("{name} over {road}: refused {e}"),
        }
        ok &= eq;
    }
    ok
}

#[test]
fn a_stripped_sound_plays_as_the_whole_one() {
    // the frames that share the commonest first byte (Opus's TOC, Vorbis's mode bits): what a muxer can strip
    let common = |all: Vec<Vec<u8>>| -> Vec<Vec<u8>> {
        let b = (0..=255u8).max_by_key(|b| all.iter().filter(|f| f.first() == Some(b)).count()).unwrap();
        all.into_iter().filter(|f| f.first() == Some(&b)).take(200).collect()
    };
    let (mut all, mut p) = (Vec::new(), OPUS);
    while p.len() >= 8 {
        let n = u32::from_be_bytes(p[..4].try_into().unwrap()) as usize;
        all.push(p[8..8 + n].to_vec());
        p = &p[8 + n..];
    }
    let frames = common(all);
    println!("opus: {} frames of TOC {:#04x}", frames.len(), frames[0][0]);
    let head = [&b"OpusHead\x01\x01"[..], &[0, 0], &48_000u32.to_le_bytes(), &[0, 0, 0]].concat();
    let make = |cut| file(b"A_OPUS", &head, 0, 48_000.0, 0, &frames, cut);
    let opus = same("opus", make(0), make(1));
    let d = Demuxer::open(VORBIS.to_vec()).unwrap();
    let i = d.tracks().iter().position(|t| t.codec == demux_core::Codec::Vorbis).unwrap();
    let frames = common(d.track_samples(i).map(|s| d.sample_data(s).to_vec()).collect());
    println!("vorbis: {} frames of first byte {:#04x}", frames.len(), frames[0][0]);
    let make = |cut| file(b"A_VORBIS", &d.tracks()[i].config, 0, 44_100.0, 0, &frames, cut);
    let vorbis = same("vorbis", make(0), make(1));
    // 16-bit PCM whose every frame starts with the same two samples
    let pcm: Vec<Vec<u8>> = (0..20i16).map(|k| [0x0100i16, 0x0200].into_iter().chain((0..958).map(|j| (k * 400 + j) ^ 0x55)).flat_map(|v| v.to_le_bytes()).collect()).collect();
    let make = |cut| file(b"A_PCM/INT/LIT", &[], 0, 48_000.0, 16, &pcm, cut);
    let pcm = same("pcm", make(0), make(4));
    assert!(opus && vorbis && pcm);
}
