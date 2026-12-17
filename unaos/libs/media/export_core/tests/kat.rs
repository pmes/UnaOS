// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT (SR1365): the files beside the mux (G), the AAC cap (I), the refusals' sentences (condition 3) and the
//! size estimate (condition 6), as known answers.

mod common;
use common::*;

use export_core::{AudioOut, Codec, Container, DriveFail, Fail, H264Encoder, Options, PngSequence, RawSequence, aac_max_bitrate, estimate};

/// G: a PNG per frame named `%06d.png`, the WAV header patched with the frames written, the raw stream's sidecar text.
#[test]
fn striaexport_wav_raw_png_files() {
    let tl = timeline();
    let (f, rep, _) = run(&tl, &mut Synth::default(), opts(Box::new(PngSequence), AudioOut::Wav, Container::Mp4));
    let names = f.names();
    assert_eq!(names.len(), 31, "30 PNGs and the WAV: {names:?}");
    assert_eq!(names[0], "000000.png");
    assert_eq!(names[29], "000029.png");
    let wav = f.get("audio.wav");
    assert_eq!(wav[..44], export_core::wav_header(RATE, 2, 30 * 1920));
    assert_eq!(wav.len(), 44 + 30 * 1920 * 4);
    assert_eq!((rep.frames, rep.files, rep.pcm_frames), (30, 31, 30 * 1920));
    let (f, rep, _) = run(&tl, &mut Synth::default(), opts(Box::new(RawSequence), AudioOut::None, Container::Mp4));
    let json = "{\"format\":\"rgba\",\"fourcc\":\"raw \",\"w\":64,\"h\":48,\"fps_num\":25,\"fps_den\":1,\"frames\":30}\n";
    assert_eq!(f.get("video.json"), json.as_bytes());
    assert_eq!(rep.bytes, 30 * 64 * 48 * 4 + json.len() as u64);
}

/// I: the AAC-LC cap at 48 kHz stereo is 569156 b/s; `aac:600` is refused by name at the first audio.
#[test]
fn striaexport_aac_cap_is_refused() {
    assert_eq!(aac_max_bitrate(48_000, 2), Some(569_156));
    assert_eq!(aac_max_bitrate(48_000, 1), Some(281_156));
    let tl = timeline();
    let mut src = Synth::default();
    let mut r = renderer(&tl, &src);
    let mut x = export_core::Export::new(MemFiles::default(), opts(Box::new(PngSequence), AudioOut::Aac(600), Container::Mp4), tl.tb);
    let e = export_core::drive(&mut r, &mut src, &mut x, &mut |_, _| true).unwrap_err();
    assert!(matches!(e, DriveFail::Export(Fail::Codec(Codec::AacCap { kbps: 600, cap_kbps: 569, rate: 48_000, channels: 2 }))), "{e}");
}

/// Condition 3: every refusal is a person's sentence (the face prints it on the band).
#[test]
fn striaexport_refusals_read_as_sentences() {
    let cap: Fail<String> = Fail::Codec(Codec::AacCap { kbps: 600, cap_kbps: 569, rate: 48_000, channels: 2 });
    assert_eq!(cap.to_string(), "aac: aac:600 is above the AAC-LC cap of 569 kb/s for 2 channels at 48000 Hz (6144 bits a channel a frame)");
    assert_eq!(Fail::<String>::Write(String::from("disk full")).to_string(), "the export could not write its file: disk full");
    assert_eq!(Fail::<String>::Mux(String::from("track 2: an edit list (the AAC priming) has no Matroska form here (CodecDelay owed)")).to_string(), "track 2: an edit list (the AAC priming) has no Matroska form here (CodecDelay owed)");
    use timeline_core::render::Error as R;
    let d = |e: R| DriveFail::<String>::Render(e).to_string();
    assert_eq!(d(R::Room { what: "picture", need: 10, free: 3 }), "the export needs 10 bytes for the picture and 3 are free");
    assert_eq!(d(R::NoSize), "the timeline has no picture size to export");
    assert_eq!(d(R::Short(timeline_core::SourceId(1))), "source 1 ended before the timeline did");
    assert_eq!(d(R::Format { src: timeline_core::SourceId(0), rate: 44_100, channels: 9 }), "source 0 has 9 channels at 44100 Hz: no downmix for 9 channels (1 to 8 play in any project)"); // STRIA-CHANNEL-MAP (SR1394); RENDER-CHANNEL-MAP-ALL (SR1463): was 4 channels and "mono, stereo and 5.1"
    assert_eq!(DriveFail::<String>::Stopped.to_string(), "the export was stopped");
}

/// Condition 6: the size an export will write, before it runs: CBR kbit/s x the duration plus the audio; None for a
/// quality stream or PCM with no format.
#[test]
fn striaexport_estimate_is_closed_form() {
    let tb = demux_core::Timebase { num: 1, den: 25 };
    let cbr = || Box::new(H264Encoder::new(26, 25).with_bitrate(1000, 25, 1));
    assert_eq!(estimate(&Options::new(cbr(), AudioOut::Aac(128)), 250, tb), Some(1_250_000 + 160_000), "10 s: 1000 kb/s + 128 kb/s");
    assert_eq!(estimate(&Options { audio_fmt: Some((48_000, 2)), ..Options::new(cbr(), AudioOut::Mp4) }, 250, tb), Some(1_250_000 + 1_920_000), "PCM16 stereo 48 kHz");
    assert_eq!(estimate(&Options::new(cbr(), AudioOut::Wav), 250, tb), None, "PCM with no format");
    assert_eq!(estimate(&Options::new(Box::new(H264Encoder::new(26, 25).with_quality(23, 25, 1)), AudioOut::None), 250, tb), None, "a quality stream");
    assert_eq!(estimate(&Options::new(Box::new(PngSequence), AudioOut::None), 250, tb), None, "stills");
}

/// STRIAEXPORT (SR1376): the host's f32 -> i16 (`nle_export::pcm16`, as written before it called the core: f32 x 32768,
/// `round`, clamp, `as i16`) is THE rule `timeline_core::render::to_i16` (f64, `libm::round`): equal over a sweep of
/// ~1.05 M f32 bit patterns (every sign, exponent and a spread of mantissas) and the edges, NaN and the infinities.
#[test]
fn striaexport_host_pcm16_is_to_i16() {
    let host = |x: f32| (x * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
    let mut n = 0u64;
    for bits in (0u32..=u32::MAX).step_by(4099).chain([0, 0x8000_0000, 0x3f80_0000, 0xbf80_0000, 0x7f80_0000, 0xff80_0000, 0x7fc0_0000, 1, 0x3800_0000, 0xb800_0000]) {
        let x = f32::from_bits(bits);
        assert_eq!(timeline_core::render::to_i16(x) as i16, host(x), "{x:e} ({bits:#010x})");
        assert_eq!(timeline_core::render::to_i16(x), host(x) as i64, "{x:e}: in range, the i64 is the i16");
        n += 1;
    }
    assert!(n > 1_000_000);
}
