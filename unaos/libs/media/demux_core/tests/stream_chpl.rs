// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT (LEDGER SR1365): the streamed MP4 (`build::Mp4Stream`) writes the chapters its extras carry, the same
//! `moov/udta/chpl` the one-shot `build::mp4_with` writes; with no chapter its bytes are the ones it wrote before the
//! fold (the digest pinned here was measured on the tree without the line).

use demux_core::build::{self, Mp4Extras, Mp4Options, Mp4Stream, MediaTrack};

fn tracks() -> Vec<MediaTrack> {
    let v = build::test_pattern_track(1, 64, 48, 25, 30, 10);
    let pcm: Vec<i16> = (0..57_600i32).map(|i| (i % 3000) as i16).collect();
    let a = build::pcm16_track(2, 48_000, 1, &pcm, 1024);
    vec![v, a]
}

/// The tracks streamed, video sample i then the audio samples due by its end (the export's interleave).
fn streamed(x: &Mp4Extras) -> Vec<u8> {
    let t = tracks();
    let mut st = Mp4Stream::begin(Vec::new()).unwrap();
    let (vi, ai) = (st.track(t[0].spec.clone()), st.track(t[1].spec.clone()));
    let mut a = 0usize;
    for (i, s) in t[0].samples.iter().enumerate() {
        st.push(vi, s.clone()).unwrap();
        while a < t[1].samples.len() && t[1].samples[a].dts * 25 < (i as i64 + 1) * 48_000 {
            st.push(ai, t[1].samples[a].clone()).unwrap();
            a += 1;
        }
    }
    for s in &t[1].samples[a..] {
        st.push(ai, s.clone()).unwrap();
    }
    st.finish(&Mp4Options::default(), x).unwrap().0
}

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

/// The `udta` box (its whole bytes) inside the file's `moov`.
fn udta(file: &[u8]) -> Option<Vec<u8>> {
    let at = file.windows(4).position(|w| w == b"udta")? - 4;
    let n = u32::from_be_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]) as usize;
    let moov = file.windows(4).position(|w| w == b"moov")? - 4;
    let mn = u32::from_be_bytes([file[moov], file[moov + 1], file[moov + 2], file[moov + 3]]) as usize;
    (at > moov && at + n <= moov + mn).then(|| file[at..at + n].to_vec())
}

/// Measured on the tree before the fold (Mp4Stream::finish without the chapters line).
const STREAM_NO_CHAPTERS: u64 = 0xdaa5_8ef0_6423_4b9e;

#[test]
fn striaexport_stream_no_chapters_bytes_unchanged() {
    let f = streamed(&Mp4Extras::default());
    assert!(udta(&f).is_none(), "no chapter: no udta");
    assert_eq!(fnv(&f), STREAM_NO_CHAPTERS, "measured {:#018x}", fnv(&f));
}

#[test]
fn striaexport_stream_and_one_shot_carry_the_same_chpl() {
    let x = Mp4Extras { chapters: vec![(0, String::from("Intro"), None), (400_000_000, String::from("Act 1"), None)], ..Mp4Extras::default() };
    let one = build::mp4_with(&tracks(), &Mp4Options::default(), &x);
    let st = streamed(&x);
    let (a, b) = (udta(&one).expect("one-shot udta"), udta(&st).expect("streamed udta inside the moov"));
    assert_eq!(a, b, "one chpl, both writers");
}
