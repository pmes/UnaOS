// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! DISCARD-PADDING-BOUND (LEDGER SR1581, SR1582): the lengths a sound file states are the file's to choose. None of them makes the
//! door ask for more memory than a packet is, stop on an overflow, or do more work than the file is long.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use audio_core::container::open_demuxed;
use audio_core::{Pcm, Result, Source};
use demux_core::{Demuxer, OpenOptions};

mod mkv_kit;
use mkv_kit::{Src, file, padded};

const OPUS: &[u8] = include_bytes!("data/opus/t07.bit");
const VORBIS: &[u8] = include_bytes!("../../demux_core/tests/data/wpt/test-av-384k-44100Hz-1ch-320x240-30fps-10kfr.webm");

thread_local! {
    /// Of this test's thread: the largest single request, and all of them together.
    static LARGEST: Cell<usize> = const { Cell::new(0) };
    static TOTAL: Cell<usize> = const { Cell::new(0) };
}
struct Counting;
fn note(n: usize) {
    LARGEST.with(|c| c.set(c.get().max(n)));
    TOTAL.with(|c| c.set(c.get() + n));
}
// SAFETY: forwards to the system allocator unchanged. A request no packet can need is refused, so that the old code ends the
// program here instead of taking the machine's memory.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note(l.size());
        if l.size() > 1 << 30 { std::ptr::null_mut() } else { unsafe { System.alloc(l) } }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

fn counted<T>(f: impl FnOnce() -> T) -> (T, usize, usize) {
    LARGEST.with(|c| c.set(0));
    TOTAL.with(|c| c.set(0));
    let r = f();
    (r, LARGEST.with(Cell::get), TOTAL.with(Cell::get))
}

/// Every block's first channel, as the source gives them.
fn blocks(s: &mut dyn Source) -> Result<Vec<Vec<f32>>> {
    let (mut pcm, mut out) = (Pcm::default(), Vec::new());
    while s.block(&mut pcm)? {
        out.push(if pcm.int.first().is_some_and(|c| !c.is_empty()) { pcm.int[0][..pcm.frames].iter().map(|&v| v as f32).collect() } else { pcm.flt[0][..pcm.frames].to_vec() });
    }
    Ok(out)
}

struct Sound {
    name: &'static str,
    codec: &'static [u8],
    private: Vec<u8>,
    rate: f64,
    frames: Vec<Vec<u8>>,
}

/// Twelve packets of Opus and of Vorbis.
fn sounds() -> Vec<Sound> {
    let (mut opus, mut p) = (Vec::new(), OPUS);
    while p.len() >= 8 && opus.len() < 12 {
        let n = u32::from_be_bytes(p[..4].try_into().unwrap()) as usize;
        opus.push(p[8..8 + n].to_vec());
        p = &p[8 + n..];
    }
    let head = [&b"OpusHead\x01\x01"[..], &[0, 0], &48_000u32.to_le_bytes(), &[0, 0, 0]].concat();
    let d = Demuxer::open(VORBIS.to_vec()).unwrap();
    let i = d.tracks().iter().position(|t| t.codec == demux_core::Codec::Vorbis).unwrap();
    let vorbis = d.track_samples(i).skip(10).take(12).map(|s| d.sample_data(s).to_vec()).collect();
    vec![
        Sound { name: "opus", codec: b"A_OPUS", private: head, rate: 48_000.0, frames: opus },
        Sound { name: "vorbis", codec: b"A_VORBIS", private: d.tracks()[i].config.clone(), rate: 44_100.0, frames: vorbis },
    ]
}

/// The nanoseconds of `n` samples.
fn ns(n: usize, rate: f64) -> i64 {
    (n as f64 * 1e9 / rate).round() as i64
}

#[test]
fn a_discard_padding_is_never_more_than_its_packet() {
    let mut wrong = Vec::new();
    for s in sounds() {
        let last = s.frames.len() - 1;
        let make = |at: usize, pad: Vec<u8>| padded(s.codec, &s.private, 0, s.rate, 0, &s.frames, 0, &[(at, pad)]);
        let clean = blocks(&mut *open_demuxed(Demuxer::open(file(s.codec, &s.private, 0, s.rate, 0, &s.frames, 0)).unwrap()).unwrap()).unwrap();
        let whole: usize = clean.iter().map(Vec::len).sum();
        let own = clean.last().unwrap().len();
        // the packet before the last gives a block of its own in both, and so is `clean[len - 2]`
        let before = clean[clean.len() - 2].len();
        for (at, own) in [(last, own), (last - 1, before)] {
            for (what, pad, kept) in [
                ("nothing", 0i64, Some(own)),
                ("half", ns(own / 2, s.rate), Some(own - own / 2)),
                ("all of it", ns(own, s.rate), Some(0)),
                ("one sample more", ns(own + 1, s.rate), None),
                ("two packets", ns(own * 2, s.rate), None),
                ("one more than the sound", ns(whole + 1, s.rate), None),
                ("ten hours", 36_000_000_000_000, None),
                ("the most an i64 is", i64::MAX, None),
                ("the most a u64 is", u64::MAX as i64, Some(own)), // read as -1
                ("the least an i64 is", i64::MIN, Some(own)),
                ("less than nothing", -1_000_000, Some(own)),
            ] {
                let bytes = make(at, pad.to_be_bytes().to_vec());
                for road in ["memory", "source"] {
                    let name = format!("{} packet {at} over {road}, padding {what}", s.name);
                    let b = bytes.clone();
                    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let d = if road == "memory" { Demuxer::open(b).unwrap() } else { Demuxer::open_at(Arc::new(Src(b)), OpenOptions::default()).unwrap() };
                        counted(|| {
                            let mut o = open_demuxed(d).unwrap();
                            let said = o.info().frames.unwrap() as usize;
                            let got = blocks(&mut *o).unwrap();
                            // to every place the file has or says, and past it
                            for t in [0, said as u64 / 2, said as u64, whole as u64, u64::MAX] {
                                o.seek(t).unwrap();
                                blocks(&mut *o).unwrap();
                            }
                            (said, got)
                        })
                    }));
                    let Ok(((said, got), largest, _)) = run else {
                        wrong.push(format!("{name}: stopped"));
                        continue;
                    };
                    let (want, played) = (whole - own + kept.unwrap_or(own), got.iter().map(Vec::len).sum::<usize>());
                    println!("{name}: states {said}, plays {played}, want {want}; the largest request {largest} B");
                    // what is before the packet is what the clean file has there
                    let (flat, all): (Vec<f32>, Vec<f32>) = (got.concat(), clean.concat());
                    let head = if at == last { whole - own } else { whole - own - clean.last().unwrap().len() };
                    if said != want || played != want || largest > 1 << 20 || flat[..head] != all[..head] {
                        wrong.push(format!("{name}: states {said}, plays {played}, want {want}, {largest} B"));
                    }
                    // Vorbis: a packet that lies is silence for its own time (SR1581); Opus conceals it
                    if kept.is_none() && s.name == "vorbis" && flat[head..head + own].iter().any(|v| *v != 0.0) {
                        wrong.push(format!("{name}: not silence"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A prefix is written once and is part of every packet: the open's work is the file's length, not the product; and one above
/// the bound is refused by name.
#[test]
fn a_large_prefix_is_copied_once_at_open() {
    let opus = &sounds()[0];
    let (prefix, n) = (64usize << 10, 20_000usize);
    // code 0 packets of one frame: the TOC, then any bytes
    let packet = |cut: usize, k: usize| [&vec![opus.frames[0][0] & !3; cut][..], &[k as u8]].concat();
    let make = |cut: usize, n: usize| file(b"A_OPUS", &opus.private, 0, 48_000.0, 0, &(0..n).map(|k| packet(cut, k)).collect::<Vec<_>>(), cut);
    for road in ["memory", "source"] {
        let open = |b: Vec<u8>| if road == "memory" { Demuxer::open(b).unwrap() } else { Demuxer::open_at(Arc::new(Src(b)), OpenOptions::default()).unwrap() };
        let mut asked = Vec::new();
        for n in [n / 2, n] {
            let d = open(make(prefix, n));
            let (r, _, total) = counted(|| open_demuxed(d).map(|s| s.info().frames));
            assert!(r.unwrap().unwrap() > 0);
            println!("{road}: {n} packets behind a prefix of {prefix} B: {total} B asked for at open");
            asked.push(total);
        }
        assert!(asked[1] < 16 << 20 && asked[1] < 3 * asked[0], "{road}: {asked:?} B asked for");
        let r = open_demuxed(open(make(prefix + 1, 3)));
        assert!(matches!(r, Err(audio_core::Error::Unsupported(_))), "{road}: a prefix above the bound opened");
    }
}

/// CodecDelay and an MP4's edit list, 64 bits wide each: the sound says what is left, and a seek is no overflow.
#[test]
fn a_delay_of_any_size_is_no_overflow() {
    let s = &sounds()[0];
    for delay in [1, 6_500_000, u64::MAX / 48, u64::MAX / 48 + 1, i64::MAX as u64, u64::MAX] {
        let mut o = open_demuxed(Demuxer::open(file(s.codec, &s.private, delay, s.rate, 0, &s.frames, 0)).unwrap()).unwrap();
        let said = o.info().frames.unwrap();
        let played: usize = blocks(&mut *o).unwrap().iter().map(Vec::len).sum();
        println!("CodecDelay {delay}: states {said}, plays {played}");
        assert_eq!(played as u64, said, "CodecDelay {delay}");
        for t in [0, said, u64::MAX] {
            o.seek(t).unwrap();
            blocks(&mut *o).unwrap();
        }
    }
    let m4a = include_bytes!("data/aac/m01.m4a");
    let u32_at = |b: &[u8], at: usize| u32::from_be_bytes(b[at..at + 4].try_into().unwrap());
    // its edit list, one entry, written again as version 1 (64-bit times): eight bytes more in each box around it
    let of = |t: &[u8; 4]| m4a.windows(4).position(|w| w == t).unwrap();
    let edited = |dur: u64, time: i64| -> Vec<u8> {
        let (mut b, at) = (m4a.to_vec(), of(b"elst"));
        for t in [b"elst", b"edts", b"trak", b"moov"] {
            let p = of(t) - 4;
            let n = u32_at(&b, p) + 8;
            b[p..p + 4].copy_from_slice(&n.to_be_bytes());
        }
        let stco = of(b"stco");
        assert!(stco < of(b"mdat"));
        for k in 0..u32_at(&b, stco + 8) as usize {
            let p = stco + 12 + 4 * k;
            let n = u32_at(&b, p) + 8;
            b[p..p + 4].copy_from_slice(&n.to_be_bytes());
        }
        assert_eq!(u32_at(&b, at + 8), 1);
        b[at + 4] = 1;
        b.splice(at + 12..at + 20, [dur.to_be_bytes(), time.to_be_bytes()].concat());
        b
    };
    let mut opened = 0;
    for time in [0, 1024, 1 << 47, i64::MAX / 96_000 * 2, i64::MAX] {
        for dur in [1, 30_000, 1 << 50, i64::MAX as u64, u64::MAX] {
            let d = match Demuxer::open(edited(dur, time)) {
                Ok(d) => d,
                Err(e) => {
                    println!("media_time {time}, segment {dur}: the demuxer refuses it: {e:?}");
                    continue;
                }
            };
            let mut o = open_demuxed(d).unwrap();
            println!("media_time {time}, segment {dur}: {:?}", o.info().frames);
            opened += 1;
            blocks(&mut *o).unwrap();
            for t in [0, 5000, u64::MAX] {
                o.seek(t).unwrap();
                blocks(&mut *o).unwrap();
            }
        }
    }
    assert!(opened > 4, "{opened}");
}
