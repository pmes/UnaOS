// SPDX-License-Identifier: LGPL-3.0-or-later
//! STRIACUT (LEDGER SR10301): two kernel fixtures over the test-f sounds (`$UNAOS_TESTF_DIR` or `unaos/target/testf`),
//! moved here when the Player left the kernel. `tests player`'s coded tables (kernel video/player.rs `coded_tables`,
//! SEEKTABLE2 rmbp-ledger B469): a seek to 200 ms answers from the file's own table, exactly. `tests soundopeners`
//! (kernel soundopeners.rs, rmbp-ledger B500): each of the seven sounds opens by the route `audio_core::route` names, a
//! container's through demux_core. Absent samples are SKIPPED out loud.
use audio_core::io::VecReader;
use audio_core::{AudioDecoder, Decoder};
use std::path::PathBuf;

fn sample(name: &str) -> Option<Vec<u8>> {
    let dir = std::env::var_os("UNAOS_TESTF_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/testf"));
    let b = std::fs::read(dir.join(name)).ok();
    if b.is_none() {
        eprintln!("SKIP {name}: not fetched");
    }
    b
}

#[test]
fn coded_seeks_read_their_table() {
    for (name, want) in [("TEST.OGG", "ogg"), ("TEST.OPUS", "ogg"), ("TEST.AAC", "adts")] {
        let Some(b) = sample(name) else { continue };
        let mut d = Decoder::open(Box::new(VecReader::new(b))).unwrap();
        let p = d.seek(200).unwrap().unwrap_or_else(|| panic!("{name}: no table"));
        assert_eq!((p.table, p.exact), (want, true), "{name}");
    }
}

#[test]
fn every_sound_opens() {
    for ext in ["WAV", "FLAC", "OPUS", "OGG", "MP3", "AAC", "M4A"] {
        let name = format!("TEST.{ext}");
        let Some(b) = sample(&name) else { continue };
        let info = if audio_core::route(&b[..b.len().min(64)]).is_some() {
            Decoder::open(Box::new(VecReader::new(b))).unwrap().info()
        } else {
            Decoder::from_source(audio_core::container::open_demuxed(demux_core::Demuxer::open(b).unwrap()).unwrap()).info()
        };
        assert!(info.rate > 0 && info.channels > 0, "{name}");
    }
}
