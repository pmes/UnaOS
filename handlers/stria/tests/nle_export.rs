// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! NLE5 (SR204): the editor export. Over NLE1's two synthetic sources (utp1 + PCM16 MP4) the exported PNG sequence
//! decodes back to the render's frames (counters equal the schedule's), the raw stream is the render's bytes, the WAV
//! and the PCM16 MP4 carry the render's samples; the WAV header and the f32 -> i16 quantiser are known answers.
//! NLE5B (SR206): the H.264 export's movie decodes, sample by sample, to the encoder's reconstruction.
//! NLE-EXPORT-PINS-REPIN (SR1051): the h264 fnv pins below move with h264enc_core's coded bytes (SR844 moved seven unseen). No fold leg runs
//! `cargo test -p stria --test nle_export` on an h264enc_core fold: foldleg.sh builds the kernel only, ./arroyo check's GATE-HOSTTESTS -p list
//! omits stria, scripts/tests.registry registers stria::unit RED (alsa-sys). Owed: STRIA-NLE-EXPORT-FOLD-LEG.

use std::path::PathBuf;

use gneiss_pal::dsp::demux::{Codec, Demuxer, TrackKind};
use gneiss_pal::dsp::image::decode_png;
use gneiss_pal::dsp::video::{Pixels, TestPattern, decoder_for};
use h264enc_core::yuv::I420;
use h264enc_core::{Config, Encoder, RateControl, RcMode};
use stria::nle::{RenderSink, SYNTH_RATE, Sources, render, synth_sample, synth_source};
use stria::nle_export::{AudioOut, H264Encoder, PngSequence, RawSequence, export, pcm16, wav_header};
use timeline_core::schedule::schedule;
use timeline_core::{Clip, Kind, SourceId, Timeline};
mod common; use common::*; // NLE6-UTP1 (LEDGER SR729): tests/common, the ONE fixture / log / feed helper set the four binaries share

const TICKS: i64 = 35; // H264ENCCOLOURHOST (SR377): HOST_VUI, the export's VUI colour, the fresh encoders' too (test tail)

#[derive(Default)]
struct Collect {
    frames: Vec<Vec<u8>>,
    pcm: Vec<f32>,
    fnv: u64,
}
impl RenderSink for Collect {
    fn frame(&mut self, _out_t: i64, _w: u32, _h: u32, rgba: &[u8]) {
        for &b in rgba {
            self.fnv = (self.fnv ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.frames.push(rgba.to_vec());
    }
    fn pcm(&mut self, _out_t: i64, _rate: u32, _ch: u16, s: &[f32]) {
        self.pcm.extend_from_slice(s);
    }
}

/// The reference: the plain render of the same range.
fn reference(tl: &Timeline, src: &Sources) -> Collect {
    let mut c = Collect { fnv: 0xcbf2_9ce4_8422_2325, ..Collect::default() };
    render(tl, 0..TICKS, src, &mut c).unwrap();
    c
}

fn fresh(name: &str) -> PathBuf {
    common::fresh_dir("nle_export", name) // STRIA-TEST-TMPDIR (SR729): a per-process subdir
}

/// The schedule's synthetic sample for every output sample.
fn want_pcm(tl: &Timeline, src: &Sources) -> Vec<i16> {
    let mut want = vec![0i16; TICKS as usize * PER];
    for st in schedule(tl, 0..TICKS, src).unwrap().iter().filter(|s| s.kind == Kind::Audio) {
        if let Some(s) = st.src {
            for j in 0..st.len as usize * PER {
                want[st.out_t as usize * PER + j] = synth_sample(BASE[s.0 as usize], st.src_t as u64 * PER as u64 + j as u64);
            }
        }
    }
    want
}

#[test]
fn wav_header_kat() {
    #[rustfmt::skip]
    let want: [u8; 44] = [
        b'R', b'I', b'F', b'F', 0xC4, 0x0F, 0x00, 0x00, b'W', b'A', b'V', b'E',
        b'f', b'm', b't', b' ', 0x10, 0x00, 0x00, 0x00, 0x01, 0x00, 0x02, 0x00,
        0x44, 0xAC, 0x00, 0x00, 0x10, 0xB1, 0x02, 0x00, 0x04, 0x00, 0x10, 0x00,
        b'd', b'a', b't', b'a', 0xA0, 0x0F, 0x00, 0x00,
    ];
    assert_eq!(wav_header(44_100, 2, 1000), want);
}

#[test]
fn pcm16_kat() {
    for s in i16::MIN..=i16::MAX {
        assert_eq!(pcm16(s as f32 / 32768.0), s);
    }
    assert_eq!((pcm16(1.5), pcm16(-2.0), pcm16(1.0), pcm16(0.0)), (32767, -32768, 32767, 0));
}

#[test]
fn png_sequence_round_trip() {
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    let dir = fresh("png");
    let r = export(&tl, 0..TICKS, &src, &dir, Box::new(PngSequence), AudioOut::None).unwrap();
    assert_eq!((r.frames, r.files, r.pcm_frames), (35, 35, TICKS as u64 * PER as u64));
    assert_eq!(r.fnv, refr.fnv);
    let steps = schedule(&tl, 0..TICKS, &src).unwrap();
    let vs: Vec<_> = steps.iter().filter(|s| s.kind == Kind::Video).collect();
    let mut bytes = 0u64;
    for (i, st) in vs.iter().enumerate() {
        let file = std::fs::read(dir.join(format!("{i:06}.png"))).unwrap();
        bytes += file.len() as u64;
        let img = decode_png(&file).unwrap();
        assert_eq!((img.width, img.height), (64, 48));
        assert_eq!(img.rgba, refr.frames[i], "frame {i} differs from the render");
        let got = TestPattern::read_counter(&img.rgba, 64, 48);
        match st.src {
            Some(s) => assert_eq!(got, Some(BASE[s.0 as usize] + st.src_t as u32), "frame {i}"),
            None => assert!(img.rgba.chunks(4).all(|p| p == [0, 0, 0, 255]), "frame {i} not black"),
        }
    }
    assert_eq!(r.bytes, bytes);
    assert!(!dir.join(format!("{:06}.png", vs.len())).exists());
}

#[test]
fn raw_sequence_and_wav() {
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    let dir = fresh("raw");
    let r = export(&tl, 0..TICKS, &src, &dir, Box::new(RawSequence), AudioOut::Wav).unwrap();
    assert_eq!((r.frames, r.files, r.pcm_frames), (35, 3, 35 * PER as u64));
    assert_eq!(r.fnv, refr.fnv);
    let raw = std::fs::read(dir.join("video.rgba")).unwrap();
    assert_eq!(raw, refr.frames.concat());
    let json = std::fs::read_to_string(dir.join("video.json")).unwrap();
    assert_eq!(json, "{\"format\":\"rgba\",\"fourcc\":\"raw \",\"w\":64,\"h\":48,\"fps_num\":25,\"fps_den\":1,\"frames\":35}\n");
    let wav = std::fs::read(dir.join("audio.wav")).unwrap();
    assert_eq!(wav[..44], wav_header(SYNTH_RATE, 1, 35 * PER as u64));
    let got: Vec<i16> = wav[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    let quant: Vec<i16> = refr.pcm.iter().map(|&x| pcm16(x)).collect();
    assert_eq!(got, quant);
    assert_eq!(got, want_pcm(&tl, &src));
    assert_eq!(r.bytes, (raw.len() + json.len() + wav.len()) as u64);
}

#[test]
fn mp4_audio_round_trip() {
    let tl = timeline();
    let src = sources(&tl);
    let dir = fresh("mp4");
    let r = export(&tl, 0..TICKS, &src, &dir, Box::new(RawSequence), AudioOut::Mp4).unwrap();
    assert_eq!((r.files, r.pcm_frames), (3, 35 * PER as u64));
    let mp4 = std::fs::read(dir.join("audio.mp4")).unwrap();
    let d = Demuxer::open(mp4).unwrap();
    assert_eq!(d.tracks().len(), 1);
    let t = &d.tracks()[0];
    assert_eq!((t.kind, t.sample_rate, t.channels), (TrackKind::Audio, SYNTH_RATE, 1));
    assert_eq!(t.codec, Codec::Pcm { bits: 16, float: false, big_endian: false });
    let data: Vec<u8> = d.track_samples(0).flat_map(|s| d.packet_at(s).data).collect();
    let got: Vec<i16> = data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    assert_eq!(got, want_pcm(&tl, &src));
}

/// NLE6EXPORTAAC (rmbp-ledger B960): `AudioOut::Aac` writes `audio.mp4` with one `mp4a` AAC-LC track: the ASC is LC
/// mono at 48 kHz, the edit list skips the encoder's 1024-sample priming, every sample decodes through audio_core's
/// decoder (`gneiss_pal::dsp::audio::aac`), and the decoded sound after the priming tracks the render's samples (the
/// synthetic sawtooth at 128 kb/s: 34.2 dB measured, 67 units, 7325 bytes; the floor 30 dB).
#[test]
fn aac_audio_round_trip() {
    use gneiss_pal::dsp::audio::aac::{AacDecoder, Asc};
    use gneiss_pal::dsp::audio::bits::BitReader;
    const SNR_FLOOR: f64 = 30.0;
    let tl = timeline();
    let src = sources(&tl);
    let dir = fresh("aac");
    let r = export(&tl, 0..TICKS, &src, &dir, Box::new(RawSequence), AudioOut::Aac(128)).unwrap();
    assert_eq!((r.files, r.pcm_frames), (3, 35 * PER as u64));
    let mp4 = std::fs::read(dir.join("audio.mp4")).unwrap();
    assert_eq!(r.bytes, std::fs::metadata(dir.join("video.rgba")).unwrap().len() + std::fs::metadata(dir.join("video.json")).unwrap().len() + mp4.len() as u64);
    let d = Demuxer::open(mp4).unwrap();
    assert_eq!(d.tracks().len(), 1);
    let t = &d.tracks()[0];
    assert_eq!((t.kind, t.codec.clone(), t.sample_rate, t.channels), (TrackKind::Audio, Codec::Aac, SYNTH_RATE, 1));
    assert_eq!(t.config, vec![0x11, 0x88]);
    assert_eq!(t.edit.map(|e| e.media_time), Some(1024));
    let asc = Asc::parse(&t.config).unwrap();
    let mut dec = AacDecoder::new(asc.sf_index, asc.layout().unwrap()).unwrap();
    let want = want_pcm(&tl, &src);
    let units: Vec<Vec<u8>> = d.track_samples(0).map(|s| d.packet_at(s).data).collect();
    assert_eq!(units.len(), want.len().div_ceil(1024) + 1);
    let mut got = Vec::new();
    for u in &units {
        dec.decode_block(&mut BitReader::new(u), 0).unwrap();
        got.extend(dec.out[0].iter().map(|&v| v as f64 * 32768.0));
    }
    let (mut s, mut n) = (0f64, 0f64);
    for (i, &w) in want.iter().enumerate() {
        let e = w as f64 - got[i + 1024];
        s += w as f64 * w as f64;
        n += e * e;
    }
    let snr = 10.0 * (s / n.max(1e-9)).log10();
    println!("aac_audio_round_trip: units={} bytes={} snr={snr:.1} dB", units.len(), units.iter().map(|u| u.len()).sum::<usize>());
    assert!(snr >= SNR_FLOOR, "SNR {snr:.1} dB");
}

/// NLE5B: a fresh H264ENC encoder over the render's frames (the same converter and config): its samples, its avcC and
/// its reconstruction per frame.
fn fresh_h264(frames: &[Vec<u8>], gop: u32) -> (Vec<Vec<u8>>, Vec<u8>, Vec<[Vec<u8>; 3]>, Vec<I420>) {
    let mut enc = Encoder::new(Config { width: 64, height: 48, qp: 26, gop, colour: HOST_VUI, ..Default::default() }).unwrap();
    let (mut samples, mut recon, mut input) = (Vec::new(), Vec::new(), Vec::new());
    for f in frames {
        let yuv = I420::from_rgba(64, 48, f).unwrap();
        samples.push(enc.encode(&yuv.as_yuv420()).unwrap().avcc_sample());
        let r = enc.reconstruction();
        recon.push([r[0].to_vec(), r[1].to_vec(), r[2].to_vec()]);
        input.push(yuv);
    }
    (samples, enc.avcc(), recon, input)
}

fn psnr(a: &[&[u8]], b: &[&[u8]]) -> f64 {
    let (mut se, mut n) = (0f64, 0f64);
    for (x, y) in a.iter().zip(b) {
        assert_eq!(x.len(), y.len());
        for (&p, &q) in x.iter().zip(y.iter()) {
            se += (p as f64 - q as f64).powi(2);
            n += 1.0;
        }
    }
    if se == 0.0 { f64::INFINITY } else { 10.0 * (255.0f64 * 255.0 / (se / n)).log10() }
}

#[test]
fn h264_movie_round_trip() {
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    let dir = fresh("h264");
    let r = export(&tl, 0..TICKS, &src, &dir, Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4).unwrap();
    assert_eq!((r.frames, r.files, r.pcm_frames), (35, 1, 35 * PER as u64));
    assert_eq!(r.fnv, refr.fnv);
    let mp4 = std::fs::read(dir.join("movie.mp4")).unwrap();
    assert_eq!(r.bytes, mp4.len() as u64);
    assert!(!dir.join("audio.mp4").exists() && !dir.join("video.mp4").exists());
    let (want, avcc, recon, input) = fresh_h264(&refr.frames, 10);

    let d = Demuxer::open(mp4).unwrap();
    assert_eq!(d.tracks().len(), 2);
    let vt = &d.tracks()[0];
    assert_eq!((vt.kind, vt.codec.clone(), vt.width, vt.height), (TrackKind::Video, Codec::Avc, 64, 48));
    assert_eq!(vt.config, avcc, "the avcC box is the encoder's record");
    assert_eq!(vt.sample_count, 35);
    let mut dec = decoder_for(vt).unwrap();
    let mut frames = Vec::new();
    for (i, s) in d.track_samples(0).copied().collect::<Vec<_>>().iter().enumerate() {
        let pk = d.packet_at(s);
        assert_eq!(pk.keyframe, i % 10 == 0, "sample {i} sync flag");
        assert_eq!(pk.pts, i as i64, "sample {i} pts at the project fps");
        assert_eq!(pk.data, want[i], "sample {i} is the encoder's access unit");
        frames.extend(dec.decode(&pk).unwrap());
    }
    frames.extend(dec.flush());
    assert_eq!(frames.len(), 35);
    for (i, f) in frames.iter().enumerate() {
        let Pixels::I420 { y, u, v, .. } = &f.pixels else { panic!("frame {i} not I420") };
        assert_eq!((f.width, f.height), (64, 48));
        assert_eq!([y.clone(), u.clone(), v.clone()], recon[i], "frame {i}: decode differs from the reconstruction");
        let db = psnr(&[y, u, v], &[&input[i].y, &input[i].u, &input[i].v]);
        assert!(db >= 35.0, "frame {i}: PSNR {db:.2} dB below 35");
    }

    let at = &d.tracks()[1];
    assert_eq!((at.kind, at.sample_rate, at.channels), (TrackKind::Audio, SYNTH_RATE, 1));
    assert_eq!(at.codec, Codec::Pcm { bits: 16, float: false, big_endian: false });
    let data: Vec<u8> = d.track_samples(1).flat_map(|s| d.packet_at(s).data).collect();
    let got: Vec<i16> = data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    assert_eq!(got.len(), 35 * PER);
    assert_eq!(got, want_pcm(&tl, &src));
}

#[test]
fn h264_video_plus_wav() {
    let tl = timeline();
    let src = sources(&tl);
    let dir = fresh("h264wav");
    let r = export(&tl, 0..TICKS, &src, &dir, Box::new(H264Encoder::new(26, 25)), AudioOut::Wav).unwrap();
    assert_eq!((r.frames, r.files), (35, 2));
    let mp4 = std::fs::read(dir.join("video.mp4")).unwrap();
    let wav = std::fs::read(dir.join("audio.wav")).unwrap();
    assert_eq!(r.bytes, (mp4.len() + wav.len()) as u64);
    let d = Demuxer::open(mp4).unwrap();
    assert_eq!(d.tracks().len(), 1);
    assert_eq!((d.tracks()[0].codec.clone(), d.tracks()[0].sample_count), (Codec::Avc, 35));
    let got: Vec<i16> = wav[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    assert_eq!(got, want_pcm(&tl, &src));
}

/// H264ENCRC (SR218): `H264Encoder::with_bitrate` (`nle export --bitrate`) hands h264enc_core a CBR rate control at
/// the timeline's fps: the movie's samples are a fresh encoder's under the same `RateControl`, and every frame decodes.
#[test]
fn h264_bitrate_export_is_the_rate_controlled_encoder() {
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    let dir = fresh("h264rate");
    let enc = H264Encoder::new(26, 10).with_bitrate(40, tl.tb.den as u32, tl.tb.num as u32);
    let r = export(&tl, 0..TICKS, &src, &dir, Box::new(enc), AudioOut::None).unwrap();
    assert_eq!(r.frames, 35);
    let rate = RateControl { bits_per_second: 40_000, fps_num: 25, fps_den: 1, mode: RcMode::Cbr };
    let mut fresh = Encoder::new(Config { width: 64, height: 48, qp: 26, gop: 10, rate: Some(rate), ..Default::default() }).unwrap();
    let want: Vec<Vec<u8>> = refr.frames.iter().map(|f| fresh.encode(&I420::from_rgba(64, 48, f).unwrap().as_yuv420()).unwrap().avcc_sample()).collect();
    let d = Demuxer::open(std::fs::read(dir.join("video.mp4")).unwrap()).unwrap();
    let mut dec = decoder_for(&d.tracks()[0]).unwrap();
    let mut frames = Vec::new();
    for (i, s) in d.track_samples(0).copied().collect::<Vec<_>>().iter().enumerate() {
        let pk = d.packet_at(s);
        assert_eq!(pk.data, want[i], "sample {i} is the rate-controlled encoder's access unit");
        frames.extend(dec.decode(&pk).unwrap());
    }
    frames.extend(dec.flush());
    assert_eq!(frames.len(), 35);
    let bytes: usize = want.iter().map(|s| s.len()).sum();
    println!("h264 --bitrate 40 export: {bytes} bytes over 35 frames at 25 fps = {:.1} kbit/s", bytes as f64 * 8.0 * 25.0 / 35.0 / 1000.0);
}

/// H264ENCVBRCRF (SR383): `H264Encoder::with_quality` (`nle export --crf`) hands h264enc_core a constant-quality rate control:
/// the movie's samples are a fresh encoder's under the hand-written `RcMode::Crf` literal, and every frame decodes.
#[test]
fn h264_quality_export_is_the_crf_encoder() {
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    let dir = fresh("h264crf");
    let enc = H264Encoder::new(26, 10).with_quality(24, tl.tb.den as u32, tl.tb.num as u32);
    let r = export(&tl, 0..TICKS, &src, &dir, Box::new(enc), AudioOut::None).unwrap();
    assert_eq!(r.frames, 35);
    let rate = RateControl { bits_per_second: 0, fps_num: 25, fps_den: 1, mode: RcMode::Crf(24) };
    let mut fresh = Encoder::new(Config { width: 64, height: 48, qp: 26, gop: 10, rate: Some(rate), ..Default::default() }).unwrap();
    let want: Vec<Vec<u8>> = refr.frames.iter().map(|f| fresh.encode(&I420::from_rgba(64, 48, f).unwrap().as_yuv420()).unwrap().avcc_sample()).collect();
    let d = Demuxer::open(std::fs::read(dir.join("video.mp4")).unwrap()).unwrap();
    let mut dec = decoder_for(&d.tracks()[0]).unwrap();
    let mut frames = Vec::new();
    for (i, s) in d.track_samples(0).copied().collect::<Vec<_>>().iter().enumerate() {
        let pk = d.packet_at(s);
        assert_eq!(pk.data, want[i], "sample {i} is the crf encoder's access unit");
        frames.extend(dec.decode(&pk).unwrap());
    }
    frames.extend(dec.flush());
    assert_eq!(frames.len(), 35);
    let bytes: usize = want.iter().map(|s| s.len()).sum();
    println!("h264 --crf 24 export: {bytes} bytes over 35 frames");
}

/// H264ENCBFRAMES (SR333): `H264Encoder::with_bframes(2)` exports B pictures. The movie's samples are a fresh encoder's
/// `push` / `flush` units in decoding order; demux_core reads back the stored dts (strictly increasing) and the `ctts`
/// composition offsets (pts = display + 1, dts <= pts); the avcC's VUI gives the Player's reorder depth 1; the Player's
/// decoder (`decoder_for`) fed in decoding order outputs every frame in display order equal to the reconstruction.
#[test]
fn h264_bframes_export_writes_composition_offsets() {
    use gneiss_pal::dsp::video::reorder_depth;
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    let dir = fresh("h264bframes");
    let r = export(&tl, 0..TICKS, &src, &dir, Box::new(H264Encoder::new(26, 10).with_bframes(2)), AudioOut::Mp4).unwrap();
    assert_eq!(r.frames, 35);
    let mut enc = Encoder::new(Config { width: 64, height: 48, qp: 26, gop: 10, bframes: 2, colour: HOST_VUI, ..Default::default() }).unwrap();
    let (mut want, mut recon) = (Vec::new(), Vec::new());
    for f in &refr.frames {
        want.extend(enc.push(&I420::from_rgba(64, 48, f).unwrap().as_yuv420()).unwrap());
        recon.extend(enc.reconstructions().iter().cloned());
    }
    want.extend(enc.flush().unwrap());
    recon.extend(enc.reconstructions().iter().cloned());
    assert_eq!((want.len(), recon.len()), (35, 35));

    let d = Demuxer::open(std::fs::read(dir.join("movie.mp4")).unwrap()).unwrap();
    let vt = d.tracks()[0].clone();
    assert_eq!((vt.codec.clone(), vt.sample_count), (Codec::Avc, 35));
    assert_eq!(vt.config, enc.avcc());
    assert_eq!(reorder_depth(&vt), Some(1), "the avcC's VUI max_num_reorder_frames");
    let mut dec = decoder_for(&vt).unwrap();
    let (mut frames, mut pts, mut offsets) = (Vec::new(), Vec::new(), Vec::new());
    let mut last_dts = -1;
    for (i, s) in d.track_samples(0).copied().collect::<Vec<_>>().iter().enumerate() {
        let pk = d.packet_at(s);
        assert_eq!(pk.data, want[i].avcc_sample(), "sample {i} is the encoder's access unit");
        assert_eq!((pk.dts, pk.pts), (want[i].dts as i64, want[i].pts as i64), "sample {i} (dts, pts) at the project fps");
        assert!(pk.dts > last_dts && pk.dts <= pk.pts, "sample {i}: dts {} pts {}", pk.dts, pk.pts);
        assert_eq!(pk.keyframe, want[i].keyframe, "sample {i} sync flag");
        last_dts = pk.dts;
        pts.push(pk.pts);
        offsets.push(pk.pts - pk.dts);
        frames.extend(dec.decode(&pk).unwrap());
    }
    frames.extend(dec.flush());
    assert!(offsets.iter().any(|&o| o != offsets[0]), "the ctts carries the reorder");
    pts.sort();
    assert_eq!(pts, (1..=35).collect::<Vec<i64>>(), "every frame presented once, from tick 1");
    assert_eq!(frames.len(), 35);
    let mut order: Vec<usize> = (0..35).collect();
    order.sort_by_key(|&i| want[i].pts);
    for (k, f) in frames.iter().enumerate() {
        let Pixels::I420 { y, u, v, .. } = &f.pixels else { panic!("frame {k} not I420") };
        assert_eq!([y.clone(), u.clone(), v.clone()], recon[order[k]], "frame {k}: decode differs from the reconstruction");
    }
    let bytes: usize = want.iter().map(|a| a.avcc_sample().len()).sum();
    println!("h264 bframes 2 export: {bytes} bytes, ctts offsets {offsets:?}");
}

/// H264ENCPYRAMID (SR349): `H264Encoder::with_bframes(3)` exports h264enc_core's B pyramid. The avcC's VUI gives reorder
/// depth 2, the `ctts` offsets carry the reorder (pts = display + 2, dts <= pts), and the Player's decoder (`decoder_for`)
/// fed in decoding order outputs every frame in display order equal to the reconstruction.
#[test]
fn h264_pyramid_export_reorder_depth_two() {
    use gneiss_pal::dsp::video::reorder_depth;
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    let dir = fresh("h264pyramid");
    let r = export(&tl, 0..TICKS, &src, &dir, Box::new(H264Encoder::new(26, 10).with_bframes(3)), AudioOut::Mp4).unwrap();
    assert_eq!(r.frames, 35);
    let mut enc = Encoder::new(Config { width: 64, height: 48, qp: 26, gop: 10, bframes: 3, colour: HOST_VUI, ..Default::default() }).unwrap();
    let (mut want, mut recon) = (Vec::new(), Vec::new());
    for f in &refr.frames {
        want.extend(enc.push(&I420::from_rgba(64, 48, f).unwrap().as_yuv420()).unwrap());
        recon.extend(enc.reconstructions().iter().cloned());
    }
    want.extend(enc.flush().unwrap());
    recon.extend(enc.reconstructions().iter().cloned());
    assert_eq!((want.len(), recon.len()), (35, 35));

    let d = Demuxer::open(std::fs::read(dir.join("movie.mp4")).unwrap()).unwrap();
    let vt = d.tracks()[0].clone();
    assert_eq!(vt.config, enc.avcc());
    assert_eq!(reorder_depth(&vt), Some(2), "the avcC's VUI max_num_reorder_frames under the pyramid");
    let mut dec = decoder_for(&vt).unwrap();
    let (mut frames, mut pts, mut offsets) = (Vec::new(), Vec::new(), Vec::new());
    let mut last_dts = -1;
    for (i, s) in d.track_samples(0).copied().collect::<Vec<_>>().iter().enumerate() {
        let pk = d.packet_at(s);
        assert_eq!(pk.data, want[i].avcc_sample(), "sample {i} is the encoder's access unit");
        assert_eq!((pk.dts, pk.pts), (want[i].dts as i64, want[i].pts as i64), "sample {i} (dts, pts)");
        assert!(pk.dts > last_dts && pk.dts <= pk.pts, "sample {i}: dts {} pts {}", pk.dts, pk.pts);
        last_dts = pk.dts;
        pts.push(pk.pts);
        offsets.push(pk.pts - pk.dts);
        frames.extend(dec.decode(&pk).unwrap());
    }
    frames.extend(dec.flush());
    assert!(offsets.iter().any(|&o| o != offsets[0]), "the ctts carries the reorder");
    pts.sort();
    assert_eq!(pts, (2..=36).collect::<Vec<i64>>(), "every frame presented once, from tick 2");
    assert_eq!(frames.len(), 35);
    let mut order: Vec<usize> = (0..35).collect();
    order.sort_by_key(|&i| want[i].pts);
    for (k, f) in frames.iter().enumerate() {
        let Pixels::I420 { y, u, v, .. } = &f.pixels else { panic!("frame {k} not I420") };
        assert_eq!([y.clone(), u.clone(), v.clone()], recon[order[k]], "frame {k}: decode differs from the reconstruction");
    }
    let bytes: usize = want.iter().map(|a| a.avcc_sample().len()).sum();
    println!("h264 pyramid bframes 3 export: {bytes} bytes, ctts offsets {offsets:?}");
}

// ── H264ENCCOLOURHOST (LEDGER SR377): the host export states ONE file colour (handlers.md §5 NLEPROBE-HDR) ──
/// The VUI codes of `nle_export::RGBA_COLOUR`: the fresh encoders above state them as the export does (their avcC pins).
const HOST_VUI: Option<(u8, u8, u8, bool)> = Some((2, 2, 6, false));

/// An H.264 export states its file colour as the avc1's `colr` (`Track::colour` on a plain open) and as the avcC's SPS VUI
/// (the Player's `colour_of`): matrix 6 limited (the RGBA path's BT.601 limited, the kernel export's tag). EXPORTCOLOURPRIM
/// (rmbp-ledger B979): the primaries / transfer are the reels' one pair (`Timeline::reels_colour`, the kernel's rule too):
/// untagged reels 2/2/6, one reel tagged BT.709 (`colr` 1/1/1 limited) 1/1/6, two reels that differ (BT.709 and BT.2020)
/// 2/2/6, since the mix converts no primaries. An audio-only MP4 (no H.264) states none.
#[test]
fn h264enccolourhost_export_states_the_file_colour() {
    use gneiss_pal::dsp::demux::build::Mp4Extras;
    use gneiss_pal::dsp::demux::colour::Colour;
    use gneiss_pal::dsp::video::colour_of;
    use stria::nle::synth_source_with;
    use stria::nle_export::RGBA_COLOUR;
    assert_eq!(RGBA_COLOUR, Colour { primaries: 2, transfer: 2, matrix: 6, full_range: Some(false), mastering: None, light: None });
    let check = |label: &str, mp4: Vec<u8>, want: Colour| {
        let d = Demuxer::open(mp4).unwrap();
        let vt = &d.tracks()[0];
        assert_eq!(vt.codec, Codec::Avc, "{label}");
        assert_eq!(vt.colour, Some(want), "{label}: the colr");
        assert_eq!(colour_of(vt, &[]), Some(want), "{label}: the SPS VUI");
    };
    let tl = timeline();
    let src = sources(&tl);
    let dir = fresh("h264colour");
    export(&tl, 0..TICKS, &src, &dir, Box::new(H264Encoder::new(26, 10)), AudioOut::None).unwrap();
    check("untagged reels", std::fs::read(dir.join("video.mp4")).unwrap(), RGBA_COLOUR);

    let mut one = Timeline::new(25);
    let a = one.add_source("A", 50);
    one.add_track(Kind::Video);
    one.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
    let bt709 = Colour { primaries: 1, transfer: 1, matrix: 1, full_range: Some(false), mastering: None, light: None };
    let mut s1 = Sources::new(&one);
    s1.add(a, synth_source_with(0, 50, 25, &Mp4Extras { colour: vec![(1, bt709)], ..Mp4Extras::default() })).unwrap();
    assert_eq!(s1.open_report(a).and_then(|r| r.colour), Some(bt709), "the reel states BT.709");
    let dir = fresh("h264colour709");
    export(&one, 0..20, &s1, &dir, Box::new(H264Encoder::new(26, 10).with_bframes(2)), AudioOut::None).unwrap();
    check("one BT.709 reel", std::fs::read(dir.join("video.mp4")).unwrap(), Colour { primaries: 1, transfer: 1, ..RGBA_COLOUR });

    let mut two = Timeline::new(25);
    let a = two.add_source("A", 50);
    let b = two.add_source("B", 50);
    two.add_track(Kind::Video);
    two.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
    let bt2020 = Colour { primaries: 9, transfer: 14, matrix: 9, full_range: Some(false), mastering: None, light: None };
    let mut s2 = Sources::new(&two);
    s2.add(a, synth_source_with(0, 50, 25, &Mp4Extras { colour: vec![(1, bt709)], ..Mp4Extras::default() })).unwrap();
    s2.add(b, synth_source_with(0, 50, 25, &Mp4Extras { colour: vec![(1, bt2020)], ..Mp4Extras::default() })).unwrap();
    assert_eq!(s2.open_report(b).and_then(|r| r.colour), Some(bt2020), "the second reel states BT.2020");
    let dir = fresh("h264colourmixed");
    export(&two, 0..20, &s2, &dir, Box::new(H264Encoder::new(26, 10)), AudioOut::None).unwrap();
    check("two differing reels", std::fs::read(dir.join("video.mp4")).unwrap(), RGBA_COLOUR);

    let dir = fresh("rawcolour");
    export(&tl, 0..TICKS, &src, &dir, Box::new(RawSequence), AudioOut::Mp4).unwrap();
    let d = Demuxer::open(std::fs::read(dir.join("audio.mp4")).unwrap()).unwrap();
    assert!(d.tracks().iter().all(|t| t.kind == TrackKind::Audio && t.colour.is_none()), "no video, no colour");
}

/// NLE6EXPORTMKV (rmbp-ledger B966): `export_as(.., Container::Mkv)` writes `movie.mkv` (no `movie.mp4`) through
/// `build::mux`'s Matroska; re-demuxed it is the encoder's stream: Avc with the encoder's avcC as CodecPrivate, 35
/// samples, a keyframe every 10, pts at 40 ms per tick (Matroska stores no dts), each sample the encoder's access unit,
/// and the PCM track the render's samples.
#[test]
fn h264_movie_mkv_round_trip() {
    use stria::nle_export::{Container, export_as};
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    let dir = fresh("h264mkv");
    let r = export_as(&tl, 0..TICKS, &src, &dir, Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mkv).unwrap();
    assert_eq!((r.frames, r.files, r.pcm_frames), (35, 1, 35 * PER as u64));
    let mkv = std::fs::read(dir.join("movie.mkv")).unwrap();
    assert_eq!(r.bytes, mkv.len() as u64);
    assert!(!dir.join("movie.mp4").exists());
    let (want, avcc, _, _) = fresh_h264(&refr.frames, 10);

    let d = Demuxer::open(mkv.clone()).unwrap();
    assert_eq!(d.format(), gneiss_pal::dsp::demux::Format::Matroska);
    assert_eq!(d.tracks().len(), 2);
    let vt = &d.tracks()[0];
    assert_eq!((vt.kind, vt.codec.clone(), vt.width, vt.height), (TrackKind::Video, Codec::Avc, 64, 48));
    assert_eq!(vt.config, avcc, "CodecPrivate is the encoder's avcC record");
    let samples: Vec<_> = d.track_samples(0).copied().collect();
    assert_eq!(samples.len(), 35);
    for (i, s) in samples.iter().enumerate() {
        let pk = d.packet_at(s);
        assert_eq!(pk.keyframe, i % 10 == 0, "sample {i} keyframe flag");
        assert_eq!(vt.to_ns(pk.pts), i as i64 * 40_000_000, "sample {i} pts");
        assert_eq!(pk.data, want[i], "sample {i} is the encoder's access unit");
    }
    let at = &d.tracks()[1];
    assert_eq!((at.kind, at.sample_rate, at.channels), (TrackKind::Audio, SYNTH_RATE, 1));
    assert_eq!(at.codec, Codec::Pcm { bits: 16, float: false, big_endian: false });
    let data: Vec<u8> = d.track_samples(1).flat_map(|s| d.packet_at(s).data).collect();
    let got: Vec<i16> = data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    assert_eq!(got, want_pcm(&tl, &src));
    assert!(Demuxer::open_indexed(mkv).unwrap().indexed(), "the Cues are found");
}

// ── NLERAWEXPORT (LEDGER SR689): the raw planar exports, i420 and y4m, over the ONE converter (handlers.md §5 NLE5b's NLE5-I420, NLEPROBE-HDR's RAW-EXPORT) ──

/// The converter's planes of one 64x48 RGBA frame of the synth fixture, Y then Cb then Cr.
fn nlerawexport_planes(rgba: &[u8]) -> Vec<u8> {
    let f = I420::from_rgba(64, 48, rgba).unwrap();
    [f.y, f.u, f.v].concat()
}

#[test]
fn nlerawexport_i420_is_the_converter_planes() {
    use stria::nle_export::I420Raw;
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    let dir = fresh("i420");
    let enc = I420Raw::default();
    let size = enc.size();
    let r = export(&tl, 0..TICKS, &src, &dir, Box::new(enc), AudioOut::None).unwrap();
    assert_eq!((r.frames, r.files), (35, 2));
    assert_eq!(r.fnv, refr.fnv);
    assert_eq!(size.get(), Some((64, 48)), "the latched size");
    let raw = std::fs::read(dir.join("video.i420")).unwrap();
    assert_eq!(raw.len(), 35 * 64 * 48 * 3 / 2, "frames x w x h x 3 / 2");
    assert_eq!(raw[..64 * 48], I420::from_rgba(64, 48, &refr.frames[0]).unwrap().y[..], "frame 0's Y plane is the converter's");
    let want: Vec<u8> = refr.frames.iter().flat_map(|f| nlerawexport_planes(f)).collect();
    assert!(raw == want, "every frame's Y, Cb, Cr planes are the converter's, bit for bit");
    let json = std::fs::read_to_string(dir.join("video.json")).unwrap();
    assert_eq!(json, "{\"format\":\"i420\",\"fourcc\":\"I420\",\"w\":64,\"h\":48,\"fps_num\":25,\"fps_den\":1,\"frames\":35}\n");
    assert_eq!(r.bytes, (raw.len() + json.len()) as u64);
}

#[test]
fn nlerawexport_y4m_header_frames_planes() {
    use stria::nle_export::{I420Raw, Y4m};
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    let dir = fresh("y4m");
    let r = export(&tl, 0..TICKS, &src, &dir, Box::new(Y4m::new(tl.tb.den as u32, tl.tb.num as u32)), AudioOut::None).unwrap();
    assert_eq!((r.frames, r.files), (35, 2));
    assert_eq!(r.fnv, refr.fnv);
    let i420_dir = fresh("y4m-i420");
    export(&tl, 0..TICKS, &src, &i420_dir, Box::new(I420Raw::default()), AudioOut::None).unwrap();
    let i420 = std::fs::read(i420_dir.join("video.i420")).unwrap();
    let y4m = std::fs::read(dir.join("video.y4m")).unwrap();
    let head: &[u8] = b"YUV4MPEG2 W64 H48 F25:1 Ip A1:1 C420jpeg\n";
    assert!(y4m.starts_with(head), "{:?}", String::from_utf8_lossy(&y4m[..y4m.len().min(64)]));
    let per = 64 * 48 * 3 / 2;
    assert_eq!(y4m.len(), head.len() + 35 * (6 + per));
    let mut rest = &y4m[head.len()..];
    let mut n = 0;
    while !rest.is_empty() {
        assert!(rest.starts_with(b"FRAME\n"), "frame {n}: the FRAME marker");
        assert!(rest[6..6 + per] == i420[n * per..(n + 1) * per], "frame {n}: the i420 export's planes");
        rest = &rest[6 + per..];
        n += 1;
    }
    assert_eq!(n, 35, "one FRAME per picture");
    let json = std::fs::read_to_string(dir.join("video.json")).unwrap();
    assert_eq!(json, "{\"format\":\"y4m\",\"fourcc\":\"I420\",\"w\":64,\"h\":48,\"fps_num\":25,\"fps_den\":1,\"frames\":35}\n");
}

#[test]
fn nlerawexport_y4m_header_768x512_and_fps_reduced() {
    use stria::nle_export::{VideoEncoder, Y4m};
    let mut enc = Y4m::new(50, 2);
    let black = vec![0u8; 768 * 512 * 4];
    let per = 768 * 512 * 3 / 2;
    let first = enc.encode(768, 512, &black).unwrap();
    assert_eq!(first.len(), 1);
    let head: &[u8] = b"YUV4MPEG2 W768 H512 F25:1 Ip A1:1 C420jpeg\n";
    assert!(first[0].data.starts_with(head), "{:?}", String::from_utf8_lossy(&first[0].data[..64]));
    assert_eq!(&first[0].data[head.len()..head.len() + 6], b"FRAME\n");
    assert_eq!(first[0].data.len(), head.len() + 6 + per);
    let next = enc.encode(768, 512, &black).unwrap();
    assert!(next[0].data.starts_with(b"FRAME\n") && next[0].data.len() == 6 + per, "the header once");
}

// NLE5-RAW-SIZE-SCALE (SR10139): a second size is letterboxed into the latched size, not refused. Hand-worked: an 8x4
// frame into the 4x4 latch is yuv_core `fit(8, 4, 4, 4)`: 4*4 = 16 <= 4*8 = 32, so 4x2 at y 1; rows 0 and 3 are the
// FIELD bars [0, 0, 0, 255], rows 1-2 the picture (white). Planes 4*4*3/2 = 24 bytes.
#[test]
fn nlerawexport_second_size_letterboxed() {
    use stria::nle_export::{I420Raw, VideoEncoder, Y4m};
    let white4 = [255u8; 4 * 4 * 4];
    let white8 = [255u8; 8 * 4 * 4];
    let mut want = Vec::new();
    for row in 0..4 {
        let px: [u8; 4] = if row == 0 || row == 3 { [0, 0, 0, 255] } else { [255; 4] };
        for _ in 0..4 {
            want.extend_from_slice(&px);
        }
    }
    let f = I420::from_rgba(4, 4, &want).unwrap();
    let planes = [f.y, f.u, f.v].concat();
    assert_eq!(planes.len(), 24, "4*4*3/2");
    let raw = I420Raw::default();
    let size = raw.size();
    let y4m = Y4m::new(25, 1);
    let y4m_size = y4m.size();
    let encs: [(&str, Box<dyn VideoEncoder>); 2] = [("i420", Box::new(raw)), ("y4m", Box::new(y4m))];
    for (name, mut enc) in encs {
        enc.encode(4, 4, &white4).unwrap();
        let next = enc.encode(8, 4, &white8).unwrap();
        assert_eq!(next.len(), 1, "{name}: one unit");
        let body: &[u8] = if name == "y4m" { next[0].data.strip_prefix(b"FRAME\n").expect("the FRAME marker") } else { &next[0].data };
        assert!(body == planes, "{name}: the 8x4 frame letterboxed into 4x4, bars rows 0 and 3");
        assert_eq!(enc.coded_size(8, 4), (4, 4), "{name}: the sidecar states the latch");
    }
    assert_eq!(size.get(), Some((4, 4)), "i420: the latch holds");
    assert_eq!(y4m_size.get(), Some((4, 4)), "y4m: the latch holds");
}

// ---- NLE5DCLITABLE (LEDGER SR718): the one encoder table against tools/nle's old match (named tail block) ----
use stria::nle_export::{H264Opts, VIDEO_NAMES, video_named, video_named_with};

/// FNV-1a over everything an export takes from a video encoder: the colour call, every access unit (keyframe, time, data)
/// of every frame and of the flush, then the config (fourcc, config bytes) and the layout.
fn nle5dclitable_fnv(mut e: Box<dyn stria::nle_export::VideoEncoder>, frames: &[Vec<u8>]) -> u64 {
    fn eat(h: &mut u64, bytes: &[u8]) {
        for &b in bytes {
            *h = (*h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let _ = e.colour((2, 2));
    let mut units = Vec::new();
    for f in frames {
        units.extend(e.encode(64, 48, f).unwrap());
    }
    units.extend(e.flush().unwrap());
    for a in &units {
        eat(&mut h, &[a.keyframe as u8]);
        if let Some((d, p)) = a.time {
            eat(&mut h, &d.to_le_bytes());
            eat(&mut h, &p.to_le_bytes());
        }
        eat(&mut h, &a.data);
    }
    let c = e.config();
    eat(&mut h, &c.fourcc);
    eat(&mut h, &c.config);
    eat(&mut h, format!("{:?}", e.layout()).as_bytes());
    h
}

/// A first pass (`nle export --two-pass`'s `pass1_stats` chain: CBR 40 kbit/s at 25 fps) and its per-picture records.
fn nle5dclitable_pass1(frames: &[Vec<u8>]) -> Vec<stria::nle_export::PicStat> {
    let enc = H264Encoder::new(26, 10).with_bitrate(40, 25, 1);
    let stats = enc.stats();
    nle5dclitable_fnv(Box::new(enc), frames);
    let v = stats.borrow().clone();
    v
}

/// One `nle export` h264 option set: (qp, gop, bitrate, crf, scenecut, aq, hrd, two_pass).
type Nle5dSet = (u8, u32, Option<u32>, Option<u8>, Option<u8>, Option<u8>, bool, bool);

/// The option sets the tool accepts (and bitrate + crf, which the tool refuses before the table: the bitrate arm wins).
const NLE5DCLITABLE_SETS: [Nle5dSet; 8] = [
    (26, 10, None, None, None, None, false, false),
    (30, 5, None, None, Some(40), Some(10), false, false),
    (26, 10, Some(40), None, None, None, false, false),
    (26, 10, Some(40), None, None, None, true, false),
    (26, 10, None, Some(28), None, None, false, false),
    (26, 10, None, Some(28), None, None, true, false),
    (26, 10, Some(40), Some(28), None, None, false, false),
    (26, 10, Some(40), None, None, None, false, true),
];

/// tools/nle's encoder match before SR718 (main.rs `export_verb`), written out at the fixture's 25 fps: the oracle.
fn nle5dclitable_chain(s: Nle5dSet, stats: Vec<stria::nle_export::PicStat>) -> H264Encoder {
    let (qp, gop, bitrate, crf, scenecut, aq, hrd, two_pass) = s;
    match (bitrate, crf) {
        (Some(k), _) if two_pass => H264Encoder::new(qp, gop).with_scenecut(scenecut).with_aq(aq).with_two_pass(k, 25, 1, stats),
        (Some(k), _) => H264Encoder::new(qp, gop).with_scenecut(scenecut).with_aq(aq).with_hrd(hrd).with_bitrate(k, 25, 1),
        (None, Some(c)) => H264Encoder::new(qp, gop).with_scenecut(scenecut).with_aq(aq).with_quality(c, 25, 1),
        (None, None) => H264Encoder::new(qp, gop).with_scenecut(scenecut).with_aq(aq),
    }
}

#[test]
fn nle5dclitable_h264_table_is_the_cli_chain() {
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    let stats = nle5dclitable_pass1(&refr.frames);
    for (i, s) in NLE5DCLITABLE_SETS.iter().enumerate() {
        let (qp, gop, bitrate, crf, scenecut, aq, hrd, two_pass) = *s;
        let chain = nle5dclitable_fnv(Box::new(nle5dclitable_chain(*s, stats.clone())), &refr.frames);
        assert_eq!(chain, NLE5DCLITABLE_BEFORE[i], "set {i}: the old match's stream, pinned before SR718");
        let opts = H264Opts { qp, gop: Some(gop), bitrate, crf, scenecut, aq, min_keyint: None, hrd, two_pass_stats: two_pass.then(|| stats.clone()), qcomp: None, cplxblur: None, qblur_q8: None, qpstep: None, bframes: None };
        let table = nle5dclitable_fnv(video_named_with("h264", tl.tb, opts).unwrap(), &refr.frames);
        assert_eq!(table, chain, "set {i}: the table is the CLI's chain");
    }
}

/// The fnvs of [`nle5dclitable_chain`] over [`NLE5DCLITABLE_SETS`], measured on the tree before SR718 (the old match in place).
const NLE5DCLITABLE_BEFORE: [u64; 8] = [
    0x3a30_55bf_79db_7d59, // H264ENCPINTRA (SR759): was 0xb3c1_26d2_643f_7976
    0xd4a7_27d4_5b5d_78c5, // H264ENCPINTRA (SR759): was 0xd4a7_27d4_5b5d_78c5
    0x1841_a105_b44f_12bc /* SR1051: moved by SR844, was 0x90a9_4459_73cd_a5a0 */, // H264ENCPINTRA (SR759): was 0x050f_27c6_7cc3_2beb
    0x43b6_06e1_4241_9fe5 /* SR1051: moved by SR844, was 0x12d0_3f9f_3155_d2fd */ /* was 0xa8c4_5a90_2fdd_d16e (SR771 fold) */, // H264ENCPINTRA (SR759): was 0x7265_0fd7_6ad4_126c
    0x711d_bf3f_792b_8b5d, // H264ENCPINTRA (SR759): was 0x3657_59b8_8c60_a4d0
    0x711d_bf3f_792b_8b5d, // H264ENCPINTRA (SR759): was 0x3657_59b8_8c60_a4d0
    0x1841_a105_b44f_12bc /* SR1051: moved by SR844, was 0x90a9_4459_73cd_a5a0 */, // H264ENCPINTRA (SR759): was 0x050f_27c6_7cc3_2beb
    0xaf8e_fc96_9268_fc56 /* SR1051: moved by SR844, was 0xd4ff_03e4_a085_e72a; RAW now 0x5692_6ebd_0f59_d68f */, // H264ENCPINTRA (SR759): was 0xaae5_c049_c971_23c3; H264ENCTWOPASSBLUR (SR736): the Default Pass2Opts plan (RAW keeps 0x4f03_dbed_36e4_72d6)
];

#[test]
fn nle5dclitable_video_named_is_the_default_options() {
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    for name in VIDEO_NAMES {
        let a = nle5dclitable_fnv(video_named(name, tl.tb).unwrap(), &refr.frames);
        let b = nle5dclitable_fnv(video_named_with(name, tl.tb, H264Opts::default()).unwrap(), &refr.frames);
        assert_eq!(a, b, "{name}");
    }
    let face = nle5dclitable_fnv(video_named("h264", tl.tb).unwrap(), &refr.frames);
    assert_eq!(face, 0xb3b7_1570_5572_2a7b, "the face's h264 (SR694), pinned before SR718");
    assert_eq!(face, nle5dclitable_fnv(Box::new(H264Encoder::new(26, 25)), &refr.frames), "QP 26, a one-second GOP");
    assert!(video_named_with("vp9", tl.tb, H264Opts::default()).is_none());
}

// ---- H264ENCTWOPASSQCOMPCLI (LEDGER SR753): the table's qcomp / cplxblur against SR736's knob (named tail block) ----
use stria::nle_export::{Pass2Opts, pass2_of, qcomp_of};

/// Set 8 of [`NLE5DCLITABLE_SETS`] (the two-pass set) with `nle export --qcomp` / `--cplxblur`: the 9th set is x264's defaults
/// spelled out (SR736's bytes: the identity pin), the 10th qcomp 1 (one P QP, twopass.rs m's CQP-like plan: other bytes).
#[test]
fn h264enctwopassqcompcli_table_plans_with_the_cli_options() {
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    let stats = nle5dclitable_pass1(&refr.frames);
    let (qp, gop, bitrate, crf, scenecut, aq, hrd, _) = NLE5DCLITABLE_SETS[7];
    let opts = |qcomp, cplxblur| H264Opts { qp, gop: Some(gop), bitrate, crf, scenecut, aq, min_keyint: None, hrd, two_pass_stats: Some(stats.clone()), qcomp, cplxblur, qblur_q8: None, qpstep: None, bframes: None };
    let chain = |p: Pass2Opts| H264Encoder::new(qp, gop).with_scenecut(scenecut).with_aq(aq).with_pass2_opts(p).with_two_pass(40, 25, 1, stats.clone());
    let ninth = nle5dclitable_fnv(video_named_with("h264", tl.tb, opts(Some((3, 5)), Some(20))).unwrap(), &refr.frames);
    assert_eq!(ninth, NLE5DCLITABLE_BEFORE[7], "set 9: qcomp 0.6 + cplxblur 20 are x264's defaults, set 8's bytes");
    assert_eq!(ninth, nle5dclitable_fnv(Box::new(chain(Pass2Opts::default())), &refr.frames), "set 9: the knob's chain");
    let raw = Pass2Opts { cplxblur: 0, qblur_q8: 0, i_from_gop: false, qpstep: 0, ..Pass2Opts::default() }; // H264ENCTWOPASSQPSTEP (SR763): RAW keeps SR698's plan
    assert_eq!(nle5dclitable_fnv(Box::new(chain(raw)), &refr.frames), 0x5692_6ebd_0f59_d68f /* SR1051: moved by SR844, was 0x4f03_dbed_36e4_72d6 */, "RAW plans SR698's QPs: SR718's pin before SR736");
    let tenth = nle5dclitable_fnv(video_named_with("h264", tl.tb, opts(Some((1, 1)), None)).unwrap(), &refr.frames);
    let knob = nle5dclitable_fnv(Box::new(chain(Pass2Opts { qcomp: (1, 1), ..Pass2Opts::default() })), &refr.frames);
    assert_eq!(tenth, knob, "set 10: the table is the knob's chain");
    assert_ne!(tenth, NLE5DCLITABLE_BEFORE[7], "set 10: qcomp 1 plans other QPs than the default");
    assert_eq!(tenth, H264ENCTWOPASSQCOMPCLI_TENTH, "set 10: measured {tenth:#018x}");
}

/// The 10th set's fnv, measured on this tree by the arc's EXCEPTION run.
const H264ENCTWOPASSQCOMPCLI_TENTH: u64 = 0xe984_9dc2_0dd7_5d3f; // SR1051: moved by SR844, was 0xee63_6af6_08fc_d437

#[test]
fn h264enctwopassqcompcli_qcomp_of() {
    assert_eq!(qcomp_of("0.6"), Some((60, 100)));
    assert_eq!(qcomp_of("1"), Some((100, 100)));
    assert_eq!(qcomp_of("0"), Some((0, 100)));
    for bad in ["1.5", "-0.1", "x", "NaN", "inf", ""] {
        assert_eq!(qcomp_of(bad), None, "{bad}");
    }
    assert_eq!(pass2_of(None, None, None, None), Pass2Opts::default());
    assert_eq!(pass2_of(Some((1, 1)), Some(0), None, None), Pass2Opts { qcomp: (1, 1), cplxblur: 0, ..Pass2Opts::default() });
}

// ---- NLE5DEXPORTAUDIOOPTIONS (LEDGER SR722): the one audio table against tools/nle's old audio match (named tail block) ----
use stria::nle_export::{AUDIO_NAMES, DEFAULT_AAC_KBPS, audio_named};

/// tools/nle's `--audio` match as it stood before SR722 (main.rs `export_verb`, pinned here as SR718 pinned the h264 chain).
fn nle5daudio_cli_arm(word: &str) -> Option<AudioOut> {
    match word {
        "wav" => Some(AudioOut::Wav),
        "mp4" => Some(AudioOut::Mp4),
        "aac" => Some(AudioOut::Aac(128)),
        "none" => Some(AudioOut::None),
        _ => None,
    }
}

#[test]
fn nle5dexportaudiooptions_table_is_the_cli_arm() {
    for w in AUDIO_NAMES {
        assert!(audio_named(w).is_some(), "{w}");
        assert_eq!(audio_named(w), nle5daudio_cli_arm(w), "{w} is the CLI's old arm");
    }
    for w in ["png", "h264", "flac", "pcm"] {
        assert_eq!(audio_named(w), nle5daudio_cli_arm(w), "{w}: refused by both");
    }
    assert_eq!(DEFAULT_AAC_KBPS, 128);
    assert_eq!(audio_named("aac:96"), Some(AudioOut::Aac(96)));
    assert_eq!(audio_named("aac:128"), audio_named("aac"));
    for w in ["flac", "aac:x", "aac:", "aac:0", "wav:96", "mp4:1", "AAC", ""] {
        assert_eq!(audio_named(w), None, "{w:?} refused");
    }
    println!("nle5dexportaudiooptions: table {} words = the CLI arm; aac:96 -> {:?}", AUDIO_NAMES.len(), audio_named("aac:96"));
}

// ---- H264ENCHRDMP4 (LEDGER SR720): the H.264 movie's btrt, read back through demux_core (named tail block) ----
/// ffmpeg movenc's avgBitrate: floor(coded bits x 25 / frames) at the test timeline's 25 fps, over the demuxed samples.
fn h264enchrdmp4_avg(d: &Demuxer) -> (u32, u64) {
    let bytes: u64 = d.track_samples(0).map(|s| d.packet_at(s).data.len() as u64).sum();
    let frames = d.track_samples(0).count() as u64;
    ((bytes * 8 * 25 / frames) as u32, frames)
}

/// H264ENCHRDMP4 (SR720): a CBR 400 kbit/s export with the HRD signalled carries the bucket in the avc1's `btrt`: bufferSizeDB
/// 50000 (the one-second CPB / 8), maxBitrate 400000 (the HRD rate), avgBitrate the floored coded rate, the coded bits within one
/// CpbSize of rate x duration (the HRD's bound: the 1.4 s clip's bucket transient is about half the CPB).
#[test]
fn h264enchrdmp4_cbr_export_carries_the_hrd_btrt() {
    let tl = timeline();
    let src = sources(&tl);
    let dir = fresh("h264enchrdmp4_cbr");
    let enc = H264Encoder::new(26, 10).with_bitrate(400, tl.tb.den as u32, tl.tb.num as u32).with_hrd(true);
    let r = export(&tl, 0..TICKS, &src, &dir, Box::new(enc), AudioOut::None).unwrap();
    assert_eq!(r.frames, 35);
    let d = Demuxer::open(std::fs::read(dir.join("video.mp4")).unwrap()).unwrap();
    let (avg, frames) = h264enchrdmp4_avg(&d);
    assert_eq!(frames, 35);
    let (buffer, max, got_avg) = d.tracks()[0].btrt.expect("a CBR export carries a btrt");
    assert_eq!((buffer, max, got_avg), (50_000, 400_000, avg), "the HRD CPB / 8, the HRD rate, the floored coded rate");
    let coded: u64 = d.track_samples(0).map(|s| d.packet_at(s).data.len() as u64 * 8).sum(); assert!(coded.abs_diff(400_000 * frames / 25) <= 400_000, "coded {coded} bits (avgBitrate {avg}) within one CpbSize of 400000 x {frames} / 25 (the HRD bound; 258360 measured on this 1.4 s clip)");
}

/// H264ENCHRDMP4 (SR720): a constant-QP export has no bucket: the btrt is ffmpeg's CRF form (buffer 0, max = avg); an
/// audio-only `audio.mp4` (no video hint) carries none.
#[test]
fn h264enchrdmp4_cqp_export_carries_avg_only() {
    let tl = timeline();
    let src = sources(&tl);
    let dir = fresh("h264enchrdmp4_cqp");
    export(&tl, 0..TICKS, &src, &dir, Box::new(H264Encoder::new(26, 10)), AudioOut::None).unwrap();
    let d = Demuxer::open(std::fs::read(dir.join("video.mp4")).unwrap()).unwrap();
    let (avg, _) = h264enchrdmp4_avg(&d);
    assert!(avg > 0);
    assert_eq!(d.tracks()[0].btrt, Some((0, avg, avg)));
    let dir = fresh("h264enchrdmp4_audio");
    export(&tl, 0..TICKS, &src, &dir, Box::new(RawSequence), AudioOut::Mp4).unwrap();
    let a = Demuxer::open(std::fs::read(dir.join("audio.mp4")).unwrap()).unwrap();
    assert_eq!(a.tracks()[0].btrt, None, "no video encoder hint, no btrt");
}

// ---- NLE6UTP1 (LEDGER SR729): tests/common's NLE1 fixture is the one this file built (named tail block) ----
/// NLE6-UTP1 (SR729): FNV-1a of NLE1's timeline as CMX text and of the plain render's frame fnv over its two reels, pinned on
/// this file's own `timeline()` / `sources()` before they moved into tests/common (the test now reads tests/common's).
#[test]
fn nle6utp1_nle_export_fixture_pin() {
    let tl = timeline();
    let mut bytes = timeline_core::edl::write(&tl, "NLE1").unwrap().into_bytes();
    bytes.extend(reference(&tl, &sources(&tl)).fnv.to_le_bytes());
    let got = stria::nle_face::fnv1a(&bytes);
    assert_eq!(got, NLE6UTP1_NLE_EXPORT_PIN, "{got:#018x}");
}

/// The fnv [`nle6utp1_nle_export_fixture_pin`] reads, measured on the copies before SR729.
const NLE6UTP1_NLE_EXPORT_PIN: u64 = 0xe149_8435_238b_ff8e;

// ---- NLE5DEXPORTMESSAGEAUDIO (LEDGER SR756): the audio table's inverse round-trips (named tail block) ----

#[test]
fn nle5dexportmessageaudio_audio_word_is_the_table_inverse() {
    use stria::nle_export::audio_word;
    for w in AUDIO_NAMES.iter().copied().chain(["aac:96"]) {
        let a = audio_named(w).expect(w);
        assert_eq!(audio_word(&a), w, "{w}");
        assert_eq!(audio_named(&audio_word(&a)), Some(a), "{w}");
    }
    assert_eq!(audio_word(&audio_named("aac:128").unwrap()), "aac", "the default rate spells as the bare word");
    assert_eq!(audio_word(&AudioOut::Aac(DEFAULT_AAC_KBPS)), "aac");
    println!("nle5dexportmessageaudio: {} words and aac:96 round-trip", AUDIO_NAMES.len());
}

// ---- H264ENCTWOPASSQBLURCLI (LEDGER SR766): `--qblur F` through the table against SR736's knob (named tail block) ----
use stria::nle_export::{QBLUR_MAX, qblur_of};

#[test]
fn h264enctwopassqblurcli_qblur_of() {
    assert_eq!(QBLUR_MAX, 16.0);
    assert_eq!(qblur_of("0.5"), Some(128));
    assert_eq!(qblur_of("0"), Some(0));
    assert_eq!(qblur_of("16"), Some(4096));
    for bad in ["16.1", "-1", "nan", "inf", "x", ""] {
        assert_eq!(qblur_of(bad), None, "{bad}");
    }
    assert_eq!(pass2_of(None, None, None, None), Pass2Opts::default());
    assert_eq!(pass2_of(None, None, Some(0), None), Pass2Opts { qblur_q8: 0, ..Pass2Opts::default() });
}

/// Set 8 of [`NLE5DCLITABLE_SETS`] (the two-pass set) through the table with `nle export --qblur` as Q8, and the knob's chain
/// with the same [`Pass2Opts`]: (the table's fnv, the chain's fnv).
fn h264enctwopassqblurcli_streams(qblur_q8: u32) -> (u64, u64) {
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    let stats = nle5dclitable_pass1(&refr.frames);
    let (qp, gop, bitrate, crf, scenecut, aq, hrd, _) = NLE5DCLITABLE_SETS[7];
    let opts = H264Opts { qp, gop: Some(gop), bitrate, crf, scenecut, aq, min_keyint: None, hrd, two_pass_stats: Some(stats.clone()), qcomp: None, cplxblur: None, qblur_q8: Some(qblur_q8), qpstep: None, bframes: None };
    let table = nle5dclitable_fnv(video_named_with("h264", tl.tb, opts).unwrap(), &refr.frames);
    let knob = H264Encoder::new(qp, gop).with_scenecut(scenecut).with_aq(aq).with_pass2_opts(Pass2Opts { qblur_q8, ..Pass2Opts::default() }).with_two_pass(40, 25, 1, stats.clone());
    (table, nle5dclitable_fnv(Box::new(knob), &refr.frames))
}

/// The NAMED identity (seat ruling, SR766): on this 35-picture set x264's qblur 0.5 (Q8 128: a 3-picture window, the
/// neighbours weighted exp(-4) against 1.0) nudges no planned QP past a rounding edge, so `--qblur 0` codes the Default plan's
/// bytes (NLE5DCLITABLE_BEFORE[7]). A later blur change that moves this pin moves it consciously.
#[test]
fn h264enctwopassqblurcli_qblur_half_rounds_out_on_the_table_set() {
    let (table, knob) = h264enctwopassqblurcli_streams(0);
    assert_eq!(table, knob, "qblur 0: the table is the knob's chain");
    assert_eq!(table, NLE5DCLITABLE_BEFORE[7], "qblur 0 == the Default (qblur 0.5) on the table set: {table:#018x}");
}

/// `--qblur 2` (Q8 512: a 9-picture window, the nearest neighbours weighted exp(-1/4) ~ 0.78): the non-identity stream, other
/// bytes than the Default plan and than RAW (SR718's 0x7aca_82b3_ce88_470a), pinned as measured.
#[test]
fn h264enctwopassqblurcli_table_qblur_two_stream() {
    let (table, knob) = h264enctwopassqblurcli_streams(512);
    assert_eq!(table, knob, "qblur 2: the table is the knob's chain");
    assert_ne!(table, NLE5DCLITABLE_BEFORE[7], "qblur 2 plans other QPs than the Default (qblur 0.5)");
    assert_ne!(table, 0x7aca_82b3_ce88_470a, "qblur 2 is not RAW (cplxblur 20 and the GOP-mean I rule stay)");
    assert_eq!(table, H264ENCTWOPASSQBLURCLI_QBLUR2, "qblur 2: measured {table:#018x}");
}

/// The qblur-2 stream's fnv, measured on this tree by the arc's EXCEPTION run.
const H264ENCTWOPASSQBLURCLI_QBLUR2: u64 = 0x5686_ea89_b7b0_3ec3 /* SR1051: moved by SR844, was 0xe981_d80a_3810_9d2f */; // H264ENCPINTRA (SR759): was 0x725b_239b_2b64_f04f (re-measured at the SR790 trunk merge)

// ---- H264ENCTWOPASSQPSTEPCLI (LEDGER SR773): `--qpstep N` through the table against SR763's knob (named tail block) ----
use stria::nle_export::qpstep_of;

#[test]
fn h264enctwopassqpstepcli_qpstep_of() {
    assert_eq!(qpstep_of("4"), Some(4));
    assert_eq!(qpstep_of("0"), Some(0));
    assert_eq!(qpstep_of("51"), Some(51));
    for bad in ["52", "-1", "4.5", "x", ""] {
        assert_eq!(qpstep_of(bad), None, "{bad}");
    }
    assert_eq!(pass2_of(None, None, None, None), Pass2Opts::default());
    assert_eq!(pass2_of(None, None, None, Some(0)), Pass2Opts { qpstep: 0, ..Pass2Opts::default() });
}

/// Set 8 of [`NLE5DCLITABLE_SETS`] (the two-pass set) through the table with `nle export --qpstep`, and the knob's chain with
/// the same [`Pass2Opts`]: (the table's fnv, the chain's fnv).
fn h264enctwopassqpstepcli_streams(qpstep: u8) -> (u64, u64) {
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    let stats = nle5dclitable_pass1(&refr.frames);
    let (qp, gop, bitrate, crf, scenecut, aq, hrd, _) = NLE5DCLITABLE_SETS[7];
    let opts = H264Opts { qp, gop: Some(gop), bitrate, crf, scenecut, aq, min_keyint: None, hrd, two_pass_stats: Some(stats.clone()), qcomp: None, cplxblur: None, qblur_q8: None, qpstep: Some(qpstep), bframes: None };
    let table = nle5dclitable_fnv(video_named_with("h264", tl.tb, opts).unwrap(), &refr.frames);
    let knob = H264Encoder::new(qp, gop).with_scenecut(scenecut).with_aq(aq).with_pass2_opts(Pass2Opts { qpstep, ..Pass2Opts::default() }).with_two_pass(40, 25, 1, stats.clone());
    (table, nle5dclitable_fnv(Box::new(knob), &refr.frames))
}

/// The NAMED identity (SR773): on this 35-picture set the Default plan (cplxblur 20, qblur 0.5) holds no planned P / I more
/// than 4 QP from the next same-type one, so x264's qpstep 4 clamps nothing and `--qpstep 0` codes the Default plan's bytes
/// (NLE5DCLITABLE_BEFORE[7]). Measured by the arc's EXCEPTION run: `--qpstep 1` codes the same bytes on this set too,
/// so no non-identity stream is pinned here. A later plan change that moves this pin moves it consciously.
#[test]
fn h264enctwopassqpstepcli_qpstep_zero_is_the_default_on_the_table_set() {
    let (table, knob) = h264enctwopassqpstepcli_streams(0);
    assert_eq!(table, knob, "qpstep 0: the table is the knob's chain");
    assert_eq!(table, NLE5DCLITABLE_BEFORE[7], "qpstep 0 == the Default (qpstep 4) on the table set: {table:#018x}");
}

// ---- H264ENCTWOPASSCLITABLE (LEDGER SR790): `--pass2 k=v,...` and the four knobs as ONE `Pass2Cli` (named tail block) ----
// STRIAEXPORTWORDS (SR1419): `Pass2Cli` / `pass2_cli_of` are THE export word table's `pass2_into` now (export_core::words), the
// four knobs written straight onto `H264Opts`; these tests keep their names and pin the same values through it.
use stria::nle_export::{pass2_words, words::pass2_into};

fn pass2_of_word(s: &str) -> Result<H264Opts, String> {
    let mut o = H264Opts::default();
    pass2_into(s, &mut o).map(|()| o)
}

fn four(o: &H264Opts) -> (Option<(i64, i64)>, Option<u32>, Option<u32>, Option<u8>) {
    (o.qcomp, o.cplxblur, o.qblur_q8, o.qpstep)
}

#[test]
fn h264enctwopassclitable_pass2_cli_of_sets_the_four() {
    let all = pass2_of_word("qcomp=0.6,cplxblur=20,qblur=0.5,qpstep=4").unwrap();
    assert_eq!(four(&all), (Some((60, 100)), Some(20), Some(128), Some(4)));
    assert_eq!(four(&pass2_of_word("qblur=2").unwrap()), (None, None, Some(512), None));
    assert_eq!(pass2_of_word("qcomp=0.6,qcomp=0.7").unwrap().qcomp, Some((70, 100)), "a key written twice: the later wins");
}

#[test]
fn h264enctwopassclitable_pass2_cli_of_refusals() {
    for (word, key) in [("qpstep=52", "qpstep"), ("qcomp=2", "qcomp"), ("cplxblur=x", "cplxblur"), ("qblur=17", "qblur")] {
        let e = pass2_of_word(word).unwrap_err();
        assert!(e.starts_with(key), "{word}: {e}");
    }
    assert_eq!(pass2_of_word("foo=1").unwrap_err(), "unknown pass2 key foo (qcomp|cplxblur|qblur|qpstep)");
    assert!(pass2_of_word("qcomp").is_err(), "an item without = is refused");
}

#[test]
fn h264enctwopassclitable_over_is_last_wins() {
    let mut o = H264Opts { qcomp: Some((60, 100)), cplxblur: Some(5), ..H264Opts::default() };
    pass2_into("qcomp=0.7,qpstep=2", &mut o).unwrap();
    assert_eq!(four(&o), (Some((70, 100)), Some(5), None, Some(2)));
}

#[test]
fn h264enctwopassclitable_into_opts_sets_the_four_fields() {
    let o = pass2_of_word("qcomp=0.6,cplxblur=20,qblur=0.5,qpstep=4").unwrap();
    assert_eq!(four(&o), (Some((60, 100)), Some(20), Some(128), Some(4)));
    let d = H264Opts::default();
    assert_eq!((o.qp, o.gop, o.bitrate, o.crf, o.scenecut, o.aq, o.min_keyint, o.hrd), (d.qp, d.gop, d.bitrate, d.crf, d.scenecut, d.aq, d.min_keyint, d.hrd));
    assert!(o.two_pass_stats.is_none());
    let n = H264Opts::default();
    assert_eq!(four(&n), (None, None, None, None), "no knob keeps SR736's Default plan");
    assert_eq!(pass2_of(n.qcomp, n.cplxblur, n.qblur_q8, n.qpstep), Pass2Opts::default());
}

#[test]
fn h264enctwopassclitable_pass2_words_reads_the_default_plan() {
    let d = Pass2Opts::default();
    let want = format!("qcomp={} cplxblur={} qblur={} qpstep={}", d.qcomp.0 as f64 / d.qcomp.1 as f64, d.cplxblur, f64::from(d.qblur_q8) / 256.0, d.qpstep);
    assert_eq!(pass2_words(&H264Opts::default()), want);
    assert_eq!(pass2_words(&pass2_of_word("qcomp=0.6,cplxblur=20,qblur=0.5,qpstep=4").unwrap()), want, "x264's defaults spelled out");
    println!("h264enctwopassclitable: {want}");
}

// ---- NLE5DEXPORTMESSAGEETATOTAL (LEDGER SR820): the export's one frame count (named tail block) ----
#[test]
fn nle5dexportmessageetatotal_export_total_kat() {
    use stria::nle_export::export_total;
    let tl = timeline();
    let mut audio = tl.clone();
    audio.tracks.retain(|t| t.kind == Kind::Audio);
    assert!(!audio.tracks.is_empty() && audio.tracks.len() < tl.tracks.len(), "the fixture's audio track alone");
    let rows: [(&Timeline, std::ops::Range<i64>, u64); 5] = [(&tl, 0..tl.end(), 35), (&tl, 10..20, 10), (&tl, 5..5, 0), (&tl, 20..10, 0), (&audio, 0..tl.end(), 0)];
    for (t, r, want) in &rows {
        assert_eq!(export_total(t, r), *want, "export_total({r:?}) over {} tracks", t.tracks.len());
    }
    println!("nle5dexportmessageetatotal: export_total {} KAT rows (0..{} -> 35)", rows.len(), tl.end());
}

#[test]
fn nle5dexportmessageetatotal_thread_reports_the_seed() {
    use stria::nle_export::{Container, export_as_with, export_total};
    let tl = timeline();
    let src = sources(&tl);
    let dir = fresh("etatotal-thread");
    std::fs::create_dir_all(&dir).unwrap();
    let want = export_total(&tl, &(0..TICKS));
    let mut seen = Vec::new();
    let r = export_as_with(&tl, 0..TICKS, &src, &dir, Box::new(PngSequence), AudioOut::None, Container::Mp4, &mut |n, of| {
        seen.push((n, of));
        Ok(())
    })
    .unwrap();
    assert!(seen.iter().all(|&(_, of)| of == want), "every reading's total is the seed {want}: {seen:?}");
    assert_eq!(seen.last().map(|&(n, _)| n), Some(want), "the last reading is the seed");
    assert_eq!((r.frames, seen.len() as u64), (want, want), "one reading per frame, frames == the seed");
    let _ = std::fs::remove_dir_all(&dir);
    println!("nle5dexportmessageetatotal: {} readings, total {want} each, report.frames {}", seen.len(), r.frames);
}

// ---- NLE5DCLITABLEPASS1 (LEDGER SR10146): pass 1's encoder from the one table (named tail block) ----
use stria::nle_export::h264_with;

/// tools/nle `pass1_stats`'s old hand chain (CBR 40 kbit/s at the fixture's 25 fps) against `h264_with` with the same options:
/// the same stream and the same per-picture records; and the boxed table (`video_named_with`) codes the same stream.
#[test]
fn nle5dclitablepass1_h264_with_is_the_pass1_chain() {
    let tl = timeline();
    let src = sources(&tl);
    let refr = reference(&tl, &src);
    for (scenecut, aq) in [(None, None), (Some(40u8), Some(10u8))] {
        let old = H264Encoder::new(26, 10).with_scenecut(scenecut).with_aq(aq).with_bitrate(40, 25, 1);
        let old_stats = old.stats();
        let old_fnv = nle5dclitable_fnv(Box::new(old), &refr.frames);
        let opts = H264Opts { qp: 26, gop: Some(10), bitrate: Some(40), scenecut, aq, ..H264Opts::default() };
        let new = h264_with(tl.tb, opts.clone());
        let new_stats = new.stats();
        let new_fnv = nle5dclitable_fnv(Box::new(new), &refr.frames);
        assert_eq!(new_fnv, old_fnv, "scenecut {scenecut:?} aq {aq:?}: h264_with codes pass 1's old stream");
        assert!(!old_stats.borrow().is_empty(), "the first pass kept its records");
        assert_eq!(*new_stats.borrow(), *old_stats.borrow(), "scenecut {scenecut:?} aq {aq:?}: the same records through the stats() handle");
        let boxed = nle5dclitable_fnv(video_named_with("h264", tl.tb, opts).unwrap(), &refr.frames);
        assert_eq!(boxed, old_fnv, "scenecut {scenecut:?} aq {aq:?}: the boxed table is the same chain");
    }
}

// ---- NLE5-RAW-SIZE-SCALE-ONE (LEDGER SR10165): fit_into hands Adopt to timeline_core's one geometry (named tail block) ----
// `nle_export::fit_into` places a second-size frame by `SizePolicy::Adopt` through `Canvas::blit_policy`; this ties that
// placement to `Timeline::reel_fit`'s mix answer for an Adopt reel. Written, not run. Hand-worked: yuv_core `fit(8, 4, 4, 4)`:
// 4*4 = 16 <= 4*8 = 32, so 4x2, x 0, y (4 - 2) / 2 = 1; the whole 8x4 source sampled. The byte pin is
// `nlerawexport_second_size_letterboxed` above.
#[test]
fn nlerawsizeone_adopt_places_as_reel_fit_mix() {
    use timeline_core::SizePolicy;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let tl = tl.set_size_policy(a, SizePolicy::Adopt).unwrap();
    assert_eq!(tl.reel_fit(a, true), SizePolicy::Adopt, "alone: the frame keeps its own size");
    assert_eq!(tl.reel_fit(a, false), SizePolicy::Letterbox, "in a one-size box: Letterbox");
    let adopt = SizePolicy::Adopt.place(8, 4, 4, 4);
    assert_eq!(adopt, tl.reel_fit(a, false).place(8, 4, 4, 4), "fit_into's Adopt places as reel_fit's mix answer");
    assert_eq!((adopt.dst.w, adopt.dst.h, adopt.dst.x, adopt.dst.y), (4, 2, 0, 1), "hand-worked: 4x2 at y 1");
    assert_eq!((adopt.src.w, adopt.src.h, adopt.src.x, adopt.src.y), (8, 4, 0, 0), "the whole source");
}

/// STREAM-FMP4 (SR1406): the host's `export_as_with_layout` with export_core's one layout option: the fragmented movie holds
/// the progressive movie's samples (data, times, keyframes on both tracks), in fragments (a `moof` each), and needs no
/// write below its end; the progressive export (`export_as_with`) is unchanged.
#[test]
fn streamfmp4_host_export_fragmented_holds_the_progressive_samples() {
    use stria::nle_export::{Container, export_as_with, export_as_with_layout};
    let tl = timeline();
    let src = sources(&tl);
    let (pd, fd) = (fresh("fmp4-progressive"), fresh("fmp4-fragmented"));
    std::fs::create_dir_all(&pd).unwrap();
    std::fs::create_dir_all(&fd).unwrap();
    let p = export_as_with(&tl, 0..TICKS, &src, &pd, Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mp4, &mut |_, _| Ok(())).unwrap();
    let f = export_as_with_layout(&tl, 0..TICKS, &src, &fd, Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mp4, true, &mut |_, _| Ok(())).unwrap();
    assert_eq!((p.frames, p.pcm_frames, p.fnv), (f.frames, f.pcm_frames, f.fnv));
    let (pm, fm) = (std::fs::read(pd.join("movie.mp4")).unwrap(), std::fs::read(fd.join("movie.mp4")).unwrap());
    assert_eq!(f.bytes, fm.len() as u64);
    assert!(fm.windows(4).filter(|w| w == b"moof").count() >= 2 && pm.windows(4).all(|w| w != b"moof"), "fragmented, and the progressive file is not");
    let (dp, df) = (Demuxer::open(pm).unwrap(), Demuxer::open(fm).unwrap());
    assert_eq!(dp.tracks().len(), 2);
    for t in 0..2 {
        let a: Vec<_> = dp.track_samples(t).map(|s| (dp.packet_at(s).data, s.pts, s.dts, s.keyframe)).collect();
        let b: Vec<_> = df.track_samples(t).map(|s| (df.packet_at(s).data, s.pts, s.dts, s.keyframe)).collect();
        assert_eq!(a, b, "track {t}");
    }
}
