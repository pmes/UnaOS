// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZECURE (LEDGER SR2085): an archive's stated sizes and counts against the bytes it holds. The runner is demux_core's `sizes_kit`.

#[path = "../../../media/demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use sizes_kit::within;
use zip_core::{Method, Refusal, Writer, read};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// An archive of one entry, "a", of `data`, whose directory says `size` bytes.
fn says(data: &[u8], size: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.add("a", data, Method::Deflated).unwrap();
    let mut b = w.finish();
    let at = b.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap() + 24;
    b[at..at + 4].copy_from_slice(&size.to_le_bytes());
    b
}

/// The control: a megabyte of zeros is read in the room of one, and not in less.
#[test]
fn an_entry_is_read_in_its_room() {
    within("an_entry_is_read_in_its_room", 10, 4, || says(&vec![0; 1 << 20], 1 << 20), |b| {
        let z = read(b).unwrap();
        assert_eq!(z.entries()[0].data(1 << 20).unwrap().len(), 1 << 20);
        assert_eq!(z.entries()[0].data((1 << 20) - 1), Err(Refusal::TooLarge { name: "a".into(), size: 1 << 20 }));
    });
}

/// A size of 4 GiB on a few bytes: 64 MiB were taken before the first was made.
#[test]
fn a_stated_size_takes_no_memory() {
    within("a_stated_size_takes_no_memory", 10, 1, || says(b"hello, zip", u32::MAX - 1), |b| {
        let z = read(b).unwrap();
        assert_eq!(z.entries()[0].data(u64::MAX), Err(Refusal::SizeMismatch { name: "a".into() }));
    });
}

/// An end record alone that says 65,534 entries: four megabytes were taken for its directory of none.
#[test]
fn a_stated_count_takes_no_memory() {
    let make = || {
        let mut b = Writer::new().finish();
        let at = b.len() - 22;
        b[at + 8..at + 12].copy_from_slice(&[0xFE, 0xFF, 0xFE, 0xFF]);
        b
    };
    within("a_stated_count_takes_no_memory", 10, 1, make, |b| {
        assert_eq!(read(b), Err(Refusal::Truncated { what: "central directory" }));
    });
}
