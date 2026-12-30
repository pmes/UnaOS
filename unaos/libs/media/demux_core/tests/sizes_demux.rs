// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2060..SR2063): the container readers against a number of the FILE that sizes a buffer, a loop, an index or
//! a sum. Each file is built from bytes here; each test expects a clean answer inside the stated time and memory.

mod sizes_kit;
use demux_core::{Demuxer, facts, fragment::SourceBufferModel, heif, mime, vtt};
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

fn bx(k: &[u8; 4], b: &[u8]) -> Vec<u8> {
    [&(b.len() as u32 + 8).to_be_bytes()[..], k, b].concat()
}
fn be(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}
/// A trak with one table; `extra` boxes sit beside its mdia.
fn trak(id: u32, handler: &[u8; 4], extra: &[u8], stbl: &[u8]) -> Vec<u8> {
    let hdlr = [&[0u8; 8][..], handler].concat();
    let minf = bx(b"minf", &bx(b"stbl", stbl));
    let mdia = [bx(b"mdhd", &be(&[0, 0, 0, 1000, 0])), bx(b"hdlr", &hdlr), minf].concat();
    bx(b"trak", &[bx(b"tkhd", &be(&[0, 0, 0, id])), extra.to_vec(), bx(b"mdia", &mdia)].concat())
}
fn moov(kids: &[Vec<u8>]) -> Vec<u8> {
    bx(b"moov", &[bx(b"mvhd", &be(&[0, 0, 0, 1000, 0])), kids.concat()].concat())
}
/// An EBML element with an 8-byte size.
fn el(id: &[u8], b: &[u8]) -> Vec<u8> {
    [id, &(b.len() as u64 | 1 << 56).to_be_bytes()[..], b].concat()
}
/// EBML header, Segment of unknown size, one Tracks and one Cluster.
fn webm(tracks: &[u8], cluster: &[u8]) -> Vec<u8> {
    let head = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"webm"));
    let seg = [0x18, 0x53, 0x80, 0x67, 1, 255, 255, 255, 255, 255, 255, 255];
    [&head[..], &seg, &el(&[0x16, 0x54, 0xAE, 0x6B], tracks), &el(&[0x1F, 0x43, 0xB6, 0x75], cluster)].concat()
}

/// The control: an honest fragment goes through the same runner and the same doors, and its two frames come out.
#[test]
fn an_honest_fragment_is_read() {
    within("an_honest_fragment_is_read", 10, 64, || fragment(2, 4, &[7; 8]), |b| {
        let mut s = SourceBufferModel::new("video/mp4");
        assert_eq!(s.append(b).unwrap().frames, 2);
        assert_eq!(mime::mime_of(b), Some("video/mp4"));
    });
}

fn fragment(count: u32, size: u32, data: &[u8]) -> Vec<u8> {
    let trex = bx(b"mvex", &bx(b"trex", &be(&[0, 1, 1, 40, 0, 0])));
    let init = moov(&[trak(1, b"vide", &[], &[]), trex]);
    let traf = [bx(b"tfhd", &be(&[0x02_0010, 1, size])), bx(b"tfdt", &be(&[0, 0])), bx(b"trun", &be(&[0, count]))].concat();
    [init, bx(b"moof", &bx(b"traf", &traf)), bx(b"mdat", data)].concat()
}

// ---- SR2060: mime.rs `mime_of`: `p + size` of a 64-bit box size wraps; the slice then runs backwards (kernel, release too) ----

#[test]
#[ignore = "SR2060 open: a 64-bit box size wraps mime_of's end and the slice panics"]
fn a_box_size_that_wraps_is_not_a_slice() {
    let make = || [bx(b"ftyp", b"isom\0\0\0\0"), be(&[1]), b"moov".to_vec(), (16u64.wrapping_neg()).to_be_bytes().to_vec()].concat();
    within("a_box_size_that_wraps_is_not_a_slice", 5, 16, make, |b| {
        let _ = mime::mime_of(b);
    });
}

// ---- SR2061: frames out of nothing: a run's stated count and a stripped prefix, copied per frame ----

#[test]
#[ignore = "SR2061 open: a trun's sample count with no bytes per sample is taken up to 1 GiB of table"]
fn a_run_of_ten_million_empty_samples_is_refused() {
    within("a_run_of_ten_million_empty_samples_is_refused", 10, 256, || fragment(10_000_000, 0, &[]), |b| {
        let _ = SourceBufferModel::new("video/mp4").append(b);
    });
}

fn stripped() -> Vec<u8> {
    let comp = [el(&[0x42, 0x54], &[3]), el(&[0x42, 0x55], &vec![0u8; 256 << 10])].concat();
    let enc = el(&[0x6D, 0x80], &el(&[0x62, 0x40], &el(&[0x50, 0x34], &comp)));
    let t = el(&[0xAE], &[el(&[0xD7], &[1]), el(&[0x83], &[1]), el(&[0x86], b"V_VP8"), enc].concat());
    // A SimpleBlock of five bytes, fixed lacing, 256 laces of nothing.
    let blocks: Vec<u8> = (0..1000).flat_map(|_| el(&[0xA3], &[0x81, 0, 0, 0x84, 255])).collect();
    webm(&t, &[el(&[0xE7], &[0]), blocks].concat())
}

#[test]
#[ignore = "SR2061 open: a stripped header prefix is copied into every frame of an append"]
fn a_stripped_prefix_is_not_multiplied_by_empty_laces() {
    within("a_stripped_prefix_is_not_multiplied_by_empty_laces", 10, 256, stripped, |b| {
        let _ = SourceBufferModel::new("video/webm").append(b);
    });
}

#[test]
#[ignore = "SR2061 open: chapter titles are read once per stated sample, all from the same bytes"]
fn chapters_over_the_same_bytes_are_bounded() {
    let make = || {
        const N: u32 = 20_000;
        let data = bx(b"mdat", &[&[0xFF, 0xFF][..], &[0x80; 65_535]].concat());
        let stco = [be(&[0, N]), be(&[8; N as usize])].concat();
        let stbl = [bx(b"stsz", &be(&[0, 65_537, N])), bx(b"stco", &stco), bx(b"stsc", &be(&[0, 1, 1, 1, 1])), bx(b"stts", &be(&[0, 1, N, 1]))].concat();
        let tref = bx(b"tref", &bx(b"chap", &be(&[2])));
        [data, moov(&[trak(1, b"vide", &tref, &[]), trak(2, b"text", &[], &stbl)])].concat()
    };
    within("chapters_over_the_same_bytes_are_bounded", 10, 256, make, |b| {
        let _ = facts::chapters_of(b);
    });
}

// ---- SR2062: HEIF item locations and properties: counts that cost the file no bytes ----

fn heic(iloc_items: u16, hvcc: usize, assoc: usize) -> Vec<u8> {
    let infe = |id: u16| bx(b"infe", &[&[2, 0, 0, 0][..], &id.to_be_bytes(), &[0, 0], b"hvc1"].concat());
    let iinf = [&[0u8; 4][..], &iloc_items.to_be_bytes(), &(1..=iloc_items).flat_map(infe).collect::<Vec<u8>>()].concat();
    // iloc v0, offset, length and base sizes all 0: 65,535 extents of an item take no bytes, each is "to the end of the file".
    let loc = |id: u16| [id.to_be_bytes(), [0, 0], [0xFF, 0xFF]].concat();
    let iloc = [&[0u8; 6][..], &iloc_items.to_be_bytes(), &(1..=iloc_items).flat_map(loc).collect::<Vec<u8>>()].concat();
    let ipma = [be(&[0, assoc as u32]), (0..assoc).flat_map(|_| [&[0, 1, 255][..], &[1; 255]].concat()).collect()].concat();
    let iprp = [bx(b"ipco", &bx(b"hvcC", &vec![0; hvcc])), bx(b"ipma", &ipma)].concat();
    let hdlr = [&[0u8; 8][..], b"pict"].concat();
    let pitm = [0, 0, 0, 0, 0, 1];
    let meta = [&[0u8; 4][..], &bx(b"hdlr", &hdlr), &bx(b"pitm", &pitm), &bx(b"iinf", &iinf), &bx(b"iloc", &iloc), &bx(b"iprp", &iprp)].concat();
    [bx(b"ftyp", b"heic\0\0\0\0heic"), bx(b"meta", &meta)].concat()
}

#[test]
#[ignore = "SR2062 open: 65,535 zero-width extents per item are listed at 1 MiB an item"]
fn extents_that_take_no_bytes_are_bounded() {
    within("extents_that_take_no_bytes_are_bounded", 10, 256, || heic(2000, 8, 0), |b| {
        let _ = heif::parse_heif(b);
    });
}

#[test]
#[ignore = "SR2062 open: an item's extents may each be the whole file, and data() joins them all"]
fn an_item_is_not_the_file_65535_times() {
    within("an_item_is_not_the_file_65535_times", 10, 256, || heic(1, 64 << 10, 0), |b| {
        let h = heif::parse_heif(b).unwrap();
        let _ = h.data(b, &h.items[0]);
    });
}

#[test]
#[ignore = "SR2062 open: an item property is copied once per association naming it"]
fn a_property_is_not_copied_per_association() {
    within("a_property_is_not_copied_per_association", 10, 64, || heic(1, 4 << 20, 4000), |b| {
        let _ = heif::parse_heif(b);
    });
}

// ---- SR2063: products of two counts ----

#[test]
#[ignore = "SR2063 open: every chunk searches every stsc entry"]
fn a_chunk_does_not_search_every_run() {
    let make = || {
        const N: usize = 400_000;
        let stsc = [be(&[0, N as u32]), be(&[u32::MAX, 1, 1]).repeat(N)].concat();
        let stco = [be(&[0, N as u32]), be(&[0]).repeat(N)].concat();
        let stbl = [bx(b"stsz", &be(&[0, 1, 1])), bx(b"stco", &stco), bx(b"stsc", &stsc), bx(b"stts", &be(&[0, 0]))].concat();
        moov(&[trak(1, b"vide", &[], &stbl)])
    };
    within("a_chunk_does_not_search_every_run", 10, 64, make, |b| {
        let _ = Demuxer::open(b.to_vec());
    });
}

#[test]
#[ignore = "SR2063 open: every BlockGroup lists every track, and the track count has no cap"]
fn a_block_group_does_not_list_every_track() {
    let make = || {
        let t = [0xAE, 0x83, 0xD7, 0x81, 0x01].repeat(200_000);
        let g = [0xA0, 0x86, 0xA1, 0x84, 0x81, 0, 0, 0].repeat(200_000);
        webm(&t, &g)
    };
    within("a_block_group_does_not_list_every_track", 10, 256, make, |b| {
        let _ = Demuxer::open(b.to_vec());
    });
}

/// A source that is not in memory: what a file on disk is to the reader.
struct Disk(Vec<u8>);
impl demux_core::ReadAt for Disk {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, o: u64, b: &mut [u8]) -> Result<usize, demux_core::ReadFault> {
        self.0.read_at(o, b)
    }
}

#[test]
#[ignore = "SR2063 open: the ds64 table is read whole again for every RF64 chunk of size -1"]
fn a_ds64_table_is_not_read_per_chunk() {
    let make = || {
        const N: usize = 150_000;
        let table = [b"yyyy\0\0\0\0\0\0\0\0".repeat(N - 1), b"zzzz\0\0\0\0\0\0\0\0".to_vec()].concat();
        let ds64 = [&[0u8; 24][..], &(N as u32).to_le_bytes(), &table].concat();
        let head = [&b"RF64\xFF\xFF\xFF\xFFWAVEds64"[..], &(ds64.len() as u32).to_le_bytes(), &ds64].concat();
        [head, b"zzzz\xFF\xFF\xFF\xFF".repeat(N)].concat()
    };
    within("a_ds64_table_is_not_read_per_chunk", 10, 64, make, |b| {
        let _ = Demuxer::open_wav_at(std::sync::Arc::new(Disk(b.to_vec())), Default::default());
    });
}

// ---- SR2064: times summed without a check (a panic in a dev build, a wrong time in a release one) ----

#[test]
#[ignore = "SR2064 open: a cue time's hours are multiplied without a check"]
fn a_cue_of_endless_hours_is_not_a_time() {
    within("a_cue_of_endless_hours_is_not_a_time", 5, 16, || b"9000000000000000000:00:00.000".to_vec(), |b| {
        assert_eq!(vtt::timestamp(std::str::from_utf8(b).unwrap()), None);
    });
}

#[test]
#[ignore = "SR2064 open: a buffered range's end is summed without a check"]
fn a_frame_at_the_end_of_time_has_an_end() {
    let make = || {
        let t = el(&[0xAE], &[el(&[0xD7], &[1]), el(&[0x83], &[1]), el(&[0x86], b"V_VP8")].concat());
        let g = el(&[0xA0], &[el(&[0xA1], &[0x81, 0, 0, 0, 1]), el(&[0x9B], &[1])].concat());
        webm(&t, &[el(&[0xE7], &(1u64 << 62).to_be_bytes()), g].concat())
    };
    within("a_frame_at_the_end_of_time_has_an_end", 5, 16, make, |b| {
        let mut s = SourceBufferModel::new("video/webm");
        if s.append(b).is_ok() {
            assert!(s.buffered().iter().all(|r| r.0 <= r.1), "a range ends before it starts: {:?}", s.buffered());
        }
    });
}

#[test]
#[ignore = "SR2064 open: a clap offset's denominator is multiplied without a check"]
fn a_clap_of_a_large_denominator_is_refused() {
    within("a_clap_of_a_large_denominator_is_refused", 5, 16, || vec![0xFF; 4], |b| {
        let big = u32::from_be_bytes(b.try_into().unwrap());
        let c = heif::Clap { width: (1, 1), height: (1, 1), horiz_off: (0, big), vert_off: (0, 1) };
        let _ = c.rect(big, big);
    });
}
