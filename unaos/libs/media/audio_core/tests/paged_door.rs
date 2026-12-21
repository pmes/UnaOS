// SPDX-License-Identifier: LGPL-3.0-or-later
//! TABLE-CALLERS (LEDGER SR1487): audio_core's ONE container door (`container::open_demuxed`) over a demuxer whose
//! progressive MP4 table is PAGED (demux_core's `OpenOptions::paged_table`: its `track_samples` is EMPTY). Before, the
//! door collected `track_samples` and a paged open's sound had NO units. Every MP4 door (AAC: the committed .m4a vectors
//! and an AAC track beside video; MP3 beside video; PCM beside video) decodes block for block what the whole-table open
//! decodes; a read fault anywhere is `Error::Io` and the same call asked again continues equal.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use audio_core::container::open_demuxed;
use audio_core::{Error, Pcm, Source};
use demux_core::build::{self, MediaTrack, Mp4Options, SampleSpec, TrackSpec};
use demux_core::{Demuxer, OpenOptions, ReadAt, ReadFault};

/// A source that never offers its bytes as one slice, at most 32 KiB a call, failing call `fail` once.
struct Src {
    b: Vec<u8>,
    fail: u64,
    calls: AtomicU64,
}
impl Src {
    fn new(b: &[u8], fail: u64) -> Arc<Src> {
        Arc::new(Src { b: b.to_vec(), fail, calls: AtomicU64::new(0) })
    }
}
impl ReadAt for Src {
    fn len(&self) -> u64 {
        self.b.len() as u64
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        let k = self.calls.fetch_add(1, Relaxed);
        if k == self.fail {
            return Err(ReadFault::Gone(format!("gone at {k}")));
        }
        let o = off as usize;
        let n = buf.len().min(32 * 1024).min(self.b.len().saturating_sub(o));
        buf[..n].copy_from_slice(&self.b[o..o + n]);
        Ok(n)
    }
}

fn paged() -> OpenOptions {
    OpenOptions { paged_table: true, ..Default::default() }
}

/// Every block as its exact bits: the layout and every sample.
fn blocks(src: &mut dyn Source) -> Vec<(bool, usize, Vec<u32>)> {
    let mut pcm = Pcm::default();
    let mut out = Vec::new();
    while src.block(&mut pcm).expect("block") {
        out.push(take(&pcm));
    }
    out
}
fn take(p: &Pcm) -> (bool, usize, Vec<u32>) {
    let ch = if p.float { p.flt.len() } else { p.int.len() };
    let mut v = Vec::new();
    for c in 0..ch {
        if p.float {
            v.extend(p.flt[c][..p.frames].iter().map(|x| x.to_bits()));
        } else {
            v.extend(p.int[c][..p.frames].iter().map(|&x| x as u32));
        }
    }
    (p.float, p.frames, v)
}

/// The door over a paged open decodes exactly what it decodes over the whole table (bytes in hand, and a source).
fn paged_equals_whole(name: &str, f: &[u8]) -> usize {
    let want = blocks(&mut *open_demuxed(Demuxer::open(f.to_vec()).unwrap()).unwrap());
    // The whole side takes the explicit opt-out (TABLE-DEFAULT SR1509 made the default paged; TEST-TRUTH SR1526).
    let whole = Demuxer::open_at(Src::new(f, u64::MAX), OpenOptions { paged_table: false, ..Default::default() }).unwrap();
    assert!(!whole.paged() && !whole.samples().is_empty(), "{name}: the whole side holds its whole table");
    assert_eq!(blocks(&mut *open_demuxed(whole.share()).unwrap()), want, "{name}: the whole table over a source");
    let p = Demuxer::open_at(Src::new(f, u64::MAX), paged()).unwrap();
    assert!(p.paged() && p.samples().is_empty(), "{name}: a paged open");
    let got = blocks(&mut *open_demuxed(p.share()).expect("the door opens a paged table"));
    assert!(!want.is_empty(), "{name}: sound");
    assert_eq!(got, want, "{name}: the paged door, block for block");
    want.len()
}

fn aac_vector(n: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/data/aac/{n}.m4a"))).unwrap()
}

/// One audio track's MediaTrack: units of (bytes, duration in `ts` ticks).
fn track(fourcc: [u8; 4], config: Vec<u8>, ts: u32, rate: u32, ch: u16, units: Vec<(Vec<u8>, u32)>) -> MediaTrack {
    let mut t = 0i64;
    let samples = units
        .into_iter()
        .map(|(data, d)| {
            let s = SampleSpec { data, dts: t, pts: t, duration: d, keyframe: true };
            t += d as i64;
            s
        })
        .collect();
    let spec = TrackSpec {
        id: 2, kind: demux_core::TrackKind::Audio, fourcc, config_box: (&fourcc == b"mp4a").then_some(*b"esds"), codec_id: "",
        config, timescale: ts, width: 0, height: 0, sample_rate: rate, channels: ch, bit_depth: 16, default_duration_ns: 0,
    };
    MediaTrack { spec, samples }
}

fn beside_video(audio: MediaTrack) -> Vec<u8> {
    let video = build::test_pattern_track(1, 32, 24, 25, 50, 10);
    build::mp4(&[video, audio], &Mp4Options { chunk: 4, ..Default::default() })
}

/// m01.m4a's AAC units beside a video track (its esds config rebuilt by the writer's mp4a spec).
fn aac_beside_video() -> Vec<u8> {
    let d = Demuxer::open(aac_vector("m01")).unwrap();
    let ai = d.tracks().iter().position(|t| t.kind == demux_core::TrackKind::Audio).unwrap();
    let t = d.tracks()[ai].clone();
    let spec = build::mp4a_spec(2, t.sample_rate, t.channels, &t.config, 4096, 128_000);
    let samples = d.track_samples(ai).enumerate().map(|(k, s)| build::mp4a_sample(k as u64, d.packet_at(s).data)).collect();
    beside_video(MediaTrack { spec, samples })
}

/// MPEG-1 Layer III frames, 44.1 kHz stereo at 128 kb/s, side information zero (each decodes as one silent granule
/// pair): the MP3-in-MP4 door's units, routed through the paged table.
fn mp3_beside_video() -> Vec<u8> {
    let frame = |k: usize| {
        let mut f = vec![0u8; 417];
        f[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
        f[416] = k as u8;
        f
    };
    beside_video(track(*b".mp3", Vec::new(), 44_100, 44_100, 2, (0..120).map(|k| (frame(k), 1152)).collect()))
}

fn pcm_beside_video() -> Vec<u8> {
    let pcm: Vec<i16> = (0..48_000).map(|i| ((i * 37) % 2000) as i16 - 1000).collect();
    beside_video(build::pcm16_track(2, 48_000, 1, &pcm, 960))
}

fn fixtures() -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = ["m01", "m04", "m10"].iter().map(|n| (format!("{n}.m4a"), aac_vector(n))).collect();
    v.push(("aac beside video".into(), aac_beside_video()));
    v.push(("mp3 beside video".into(), mp3_beside_video()));
    v.push(("pcm beside video".into(), pcm_beside_video()));
    v
}

#[test]
fn the_door_decodes_a_paged_table_as_the_whole_one() {
    for (name, f) in fixtures() {
        let n = paged_equals_whole(&name, &f);
        eprintln!("TABLE-CALLERS {name}: {n} blocks identical, paged and whole");
    }
}

/// A fault at any call of a paged open: the open, the door or a block refuses (the door's fault is Error::Io); a block
/// asked again after it continues exactly (the cursor did not move).
#[test]
fn a_fault_under_the_paged_door_is_io_and_the_same_block_continues() {
    for (name, f) in fixtures().into_iter().filter(|x| x.0 != "m04.m4a" && x.0 != "m10.m4a") {
        let want = blocks(&mut *open_demuxed(Demuxer::open(f.clone()).unwrap()).unwrap());
        let calls = {
            let s = Src::new(&f, u64::MAX);
            let d = Demuxer::open_at(s.clone(), paged()).unwrap();
            blocks(&mut *open_demuxed(d.share()).unwrap());
            s.calls.load(Relaxed)
        };
        for k in 0..calls {
            let s = Src::new(&f, k);
            let Ok(d) = Demuxer::open_at(s, paged()) else { continue };
            let mut door = match open_demuxed(d.share()) {
                Ok(x) => x,
                Err(e) => {
                    assert!(matches!(e, Error::Io), "{name} call {k}: the door's fault is Io: {e:?}");
                    continue;
                }
            };
            let mut pcm = Pcm::default();
            let mut got = Vec::new();
            let mut faults = 0;
            loop {
                match door.block(&mut pcm) {
                    Ok(true) => got.push(take(&pcm)),
                    Ok(false) => break,
                    Err(e) => {
                        assert!(matches!(e, Error::Io), "{name} call {k}: {e:?}");
                        faults += 1;
                        assert!(faults == 1, "{name} call {k}: one fault");
                    }
                }
            }
            assert_eq!(got, want, "{name} call {k}: asked again, the same sound");
        }
    }
}
