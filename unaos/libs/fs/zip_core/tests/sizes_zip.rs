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

// ---- SIZEREAD-2: the cure read again by another hand ----

/// SR2110: an entry stored as it is that says one byte and names eight million: all of them are copied before the two are compared,
/// past the caller's room.
#[test]
#[ignore = "red: LEDGER SR2110"]
fn a_stored_entry_is_compared_before_it_is_copied() {
    let make = || {
        let mut w = Writer::new();
        w.add("a", &vec![7; 8 << 20], Method::Stored).unwrap();
        let mut b = w.finish();
        let at = b.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap() + 24;
        b[at..at + 4].copy_from_slice(&1u32.to_le_bytes());
        b
    };
    within("a_stored_entry_is_compared_before_it_is_copied", 10, 1, make, |b| {
        assert_eq!(read(b).unwrap().entries()[0].data(16), Err(Refusal::SizeMismatch { name: "a".into() }));
    });
}

/// SR2085 on good input: what a program writes that does not know its sizes yet (general purpose bit 3, a local header of zeros, a data
/// descriptor after the data), and one whose local header says ZIP64 where its directory does not need to. Both are read.
#[test]
fn a_writer_that_streams_is_read() {
    let data = b"<model/>".repeat(1000);
    let mut w = Writer::new();
    w.add("a", &data, Method::Deflated).unwrap();
    let b = w.finish();
    let cd = b.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    let local = |sizes: [u8; 4], extra: &[u8]| {
        let mut o = b[..31].to_vec(); // the header and the name, "a"
        o[6] |= 8;
        o[14..18].fill(0);
        o[18..22].copy_from_slice(&sizes);
        o[22..26].copy_from_slice(&sizes);
        o[28..30].copy_from_slice(&(extra.len() as u16).to_le_bytes());
        o.extend(extra);
        o.extend(&b[31..cd]);
        o.extend([&b"PK\x07\x08"[..], &b[cd + 16..cd + 28]].concat()); // crc, stored size, size
        let at = o.len() as u32;
        o.extend(&b[cd..]);
        o[at as usize + 8] |= 8;
        let end = o.len() - 6;
        o[end..end + 4].copy_from_slice(&at.to_le_bytes());
        o
    };
    for z in [local([0; 4], &[]), local([0xFF; 4], &[&[1, 0, 16, 0][..], &[0; 16]].concat())] {
        assert_eq!(read(&z).unwrap().by_name("a").unwrap().data(1 << 20).unwrap(), data);
    }
}
