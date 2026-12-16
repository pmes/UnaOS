// SPDX-License-Identifier: LGPL-3.0-or-later
//! DEMUX-READ-SPANS (LEDGER SR1426): audio_core's ONE container door (`container::open_demuxed`) over a demuxer that
//! reads its file through a face's source. Every door — AAC in MP4, Opus and Vorbis in WebM, PCM in WAV and in Matroska
//! — decodes block for block what it decodes over the bytes in hand; a read fault mid-stream is `Error::Io` and the
//! SAME `block()` asked again after the source recovers continues sample-exact (the cursor did not move). Fixtures are
//! the committed vectors only (data/aac, data/opus, data/vorbis): nothing staged, nothing fetched.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use audio_core::container::open_demuxed;
use audio_core::{Error, Pcm, Source};
use demux_core::build::{self, MediaTrack, MkvOptions, SampleSpec, TrackSpec};
use demux_core::{Demuxer, OpenOptions, ReadAt, ReadFault};

fn data() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

/// A source over bytes in hand that never offers them as a slice, at most 32 KiB a call, failing call `fail` once.
struct Src {
    b: Vec<u8>,
    fail: u64,
    busy: bool,
    calls: AtomicU64,
}
impl Src {
    fn new(b: Vec<u8>, fail: u64, busy: bool) -> Arc<Src> {
        Arc::new(Src { b, fail, busy, calls: AtomicU64::new(0) })
    }
}
impl ReadAt for Src {
    fn len(&self) -> u64 {
        self.b.len() as u64
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let k = self.calls.fetch_add(1, Relaxed);
        if k == self.fail {
            return Err(if self.busy { ReadFault::Busy(format!("busy at {k}")) } else { ReadFault::Gone(format!("gone at {k}")) });
        }
        let o = off as usize;
        let n = buf.len().min(32 * 1024).min(self.b.len().saturating_sub(o));
        buf[..n].copy_from_slice(&self.b[o..o + n]);
        Ok(n)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Door {
    Container,
    Wav,
}

fn demux_mem(door: Door, b: &[u8]) -> Demuxer {
    match door {
        Door::Container => Demuxer::open(b.to_vec()).unwrap(),
        Door::Wav => Demuxer::open_wav(b.to_vec()).unwrap(),
    }
}
fn demux_at(door: Door, s: Arc<Src>) -> Demuxer {
    match door {
        Door::Container => Demuxer::open_at(s, OpenOptions::default()).unwrap(),
        Door::Wav => Demuxer::open_wav_at(s, OpenOptions::default()).unwrap(),
    }
}

/// One block as text: its layout and the frames it holds.
fn block_text(p: &Pcm) -> String {
    let ch = if p.float { p.flt.len() } else { p.int.len() };
    let mut s = format!("{} {} {} {ch}:", p.bits, p.float, p.frames);
    for c in 0..ch {
        if p.float {
            s += &format!("{:?}", &p.flt[c][..p.frames]);
        } else {
            s += &format!("{:?}", &p.int[c][..p.frames]);
        }
    }
    s
}

fn blocks(src: &mut dyn Source) -> Vec<String> {
    let mut pcm = Pcm::default();
    let mut out = Vec::new();
    while src.block(&mut pcm).expect("block") {
        out.push(block_text(&pcm));
    }
    out
}

/// The Matroska WebM of one audio track, by the writer.
fn webm(codec_id: &'static str, fourcc: [u8; 4], config: Vec<u8>, rate: u32, ch: u16, packets: Vec<(Vec<u8>, u32)>) -> Vec<u8> {
    let mut t = 0i64;
    let samples = packets
        .into_iter()
        .map(|(data, d)| {
            let s = SampleSpec { data, dts: t, pts: t, duration: d, keyframe: true };
            t += d as i64;
            s
        })
        .collect();
    let spec = TrackSpec {
        id: 1, kind: demux_core::TrackKind::Audio, fourcc, config_box: None, codec_id, config,
        timescale: rate, width: 0, height: 0, sample_rate: rate, channels: ch, bit_depth: 0, default_duration_ns: 0,
    };
    build::mkv(&[MediaTrack { spec, samples }], &MkvOptions::default())
}

fn opus_webm() -> Vec<u8> {
    let bits = std::fs::read(data().join("opus/t01.bit")).unwrap();
    let mut pk = Vec::new();
    let mut p = 0;
    while p + 8 <= bits.len() {
        let n = u32::from_be_bytes(bits[p..p + 4].try_into().unwrap()) as usize;
        p += 8;
        if n == 0 || p + n > bits.len() {
            break;
        }
        let pkt = bits[p..p + n].to_vec();
        p += n;
        let (toc, _, sizes) = audio_core::opus::decoder::parse_packet(&pkt).unwrap();
        let d = sizes.len() as u32 * audio_core::opus::decoder::packet_samples_per_frame(toc, 48_000) as u32;
        pk.push((pkt, d));
        if pk.len() == 200 {
            break;
        }
    }
    let mut head = b"OpusHead".to_vec();
    head.extend_from_slice(&[1, 2, 0, 0]);
    head.extend_from_slice(&48_000u32.to_le_bytes());
    head.extend_from_slice(&[0, 0, 0]);
    webm("A_OPUS", *b"Opus", head, 48_000, 2, pk)
}

fn vorbis_webm() -> Vec<u8> {
    let b = std::fs::read(data().join("vorbis/v01.ogg")).unwrap();
    let mut r = audio_core::ogg::OggReader::new(audio_core::io::ByteStream::new(Box::new(audio_core::io::VecReader::new(b))));
    let mut pk = Vec::new();
    while let Some(p) = r.next_packet().unwrap() {
        pk.push(p.data);
    }
    let mut cfg = vec![2u8];
    for h in &pk[..2] {
        let mut n = h.len();
        while n >= 255 {
            cfg.push(255);
            n -= 255;
        }
        cfg.push(n as u8);
    }
    for h in &pk[..3] {
        cfg.extend_from_slice(h);
    }
    let rate = audio_core::vorbis::Setup::parse(&pk[0], &pk[2]).unwrap().rate;
    webm("A_VORBIS", *b"vorb", cfg, rate, 2, pk[3..].iter().map(|p| (p.clone(), 1)).collect())
}

fn wav16() -> Vec<u8> {
    let pcm: Vec<u8> = (0..40_000u32).flat_map(|i| (((i * 37) % 65_536) as i16).to_le_bytes()).collect();
    let mut f = b"RIFF".to_vec();
    f.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    f.extend_from_slice(b"WAVEfmt ");
    f.extend_from_slice(&16u32.to_le_bytes());
    f.extend_from_slice(&[1, 0, 2, 0]);
    f.extend_from_slice(&44_100u32.to_le_bytes());
    f.extend_from_slice(&(44_100u32 * 4).to_le_bytes());
    f.extend_from_slice(&[4, 0, 16, 0]);
    f.extend_from_slice(b"data");
    f.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    f.extend_from_slice(&pcm);
    f
}

fn fixtures() -> Vec<(String, Door, Vec<u8>)> {
    let mut v: Vec<(String, Door, Vec<u8>)> = ["m01", "m04", "m07", "m10"]
        .iter()
        .map(|n| (format!("{n}.m4a"), Door::Container, std::fs::read(data().join(format!("aac/{n}.m4a"))).unwrap()))
        .collect();
    v.push(("opus-t01-in-webm".into(), Door::Container, opus_webm()));
    v.push(("vorbis-v01-in-webm".into(), Door::Container, vorbis_webm()));
    let pcm: Vec<i16> = (0..30_000).map(|i| (i % 1000) as i16 - 500).collect();
    v.push(("pcm16-in-mkv".into(), Door::Container, build::mkv(&[build::pcm16_track(1, 48_000, 2, &pcm, 960)], &MkvOptions::default())));
    v.push(("pcm16-wav".into(), Door::Wav, wav16()));
    v
}

#[test]
fn every_door_decodes_alike_over_bytes_and_over_a_source() {
    for (name, door, b) in fixtures() {
        let want = blocks(&mut *open_demuxed(demux_mem(door, &b)).unwrap());
        assert!(want.len() > 3, "{name}: {} blocks", want.len());
        let got = blocks(&mut *open_demuxed(demux_at(door, Src::new(b.clone(), u64::MAX, false))).unwrap());
        assert!(got == want, "{name}: the door over a source decodes differently");
    }
}

#[test]
fn a_fault_mid_stream_is_io_and_the_same_block_asked_again_continues_sample_exact() {
    for (name, door, b) in fixtures() {
        let clean = Src::new(b.clone(), u64::MAX, false);
        let mut src = open_demuxed(demux_at(door, clean.clone())).unwrap();
        let opened = clean.calls.load(Relaxed);
        let want = blocks(&mut *src);
        let total = clean.calls.load(Relaxed);
        assert!(total > opened, "{name}: the door read nothing while playing");
        let step = ((total - opened) / 40).max(1);
        for k in (opened..total).step_by(step as usize) {
            for busy in [false, true] {
                let s = Src::new(b.clone(), k, busy);
                let mut src = open_demuxed(demux_at(door, s)).unwrap();
                let mut pcm = Pcm::default();
                let (mut got, mut faults) = (Vec::new(), 0);
                loop {
                    match src.block(&mut pcm) {
                        Ok(true) => got.push(block_text(&pcm)),
                        Ok(false) => break,
                        Err(Error::Io) => faults += 1,
                        Err(e) => panic!("{name}: {e:?} at call {k}"),
                    }
                }
                assert_eq!(faults, 1, "{name}: the fault at call {k} (busy={busy}) is Error::Io once");
                assert!(got == want, "{name}: after the fault at call {k} the stream is not the clean one ({} vs {} blocks)", got.len(), want.len());
            }
        }
    }
}
