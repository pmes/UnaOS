//! A partition table is whatever was on the stick. None of these may cost more than a small buffer, or panic (the test build
//! checks arithmetic).
use amber_core::crc32;
use amber_core::gpt::{read_table_with, Entry, GptError, Header, MAX_ARRAY_BYTES, SECTOR};

const DISK: u64 = 64 << 21; // 64 GB: the array's own bound by the disk's size is no bound

/// The largest read that was asked for (the buffer is allocated before it), and the answer. The array is `entry` repeated.
fn read(h: &Header, total: u64, entry: &[u8]) -> (usize, Result<usize, GptError>) {
    let head = h.encode();
    let mut most = 0;
    let r = read_table_with(total, |lba, buf: &mut [u8]| {
        most = most.max(buf.len());
        if lba == 1 && buf.len() == SECTOR {
            buf.copy_from_slice(&head);
        } else {
            for (i, b) in buf.iter_mut().enumerate() {
                *b = entry[i % entry.len()];
            }
        }
        true
    });
    (most, r.map(|t| t.entries.len()))
}

fn header(entries_lba: u64, num: u32, size: u32, entry: &[u8]) -> Header {
    let n = num as usize * size as usize;
    let crc = if n <= 1 << 20 { crc32(&(0..n).map(|i| entry[i % entry.len()]).collect::<Vec<u8>>()) } else { 0 };
    Header { num_entries: num, entry_size: size, ..Header::standard(1, DISK - 1, 34, DISK - 34, [9; 16], entries_lba, crc) }
}

fn entry(first: u64, last: u64) -> [u8; 128] {
    let mut e = [0u8; 128];
    Entry::new([1; 16], [2; 16], first, last, "x").encode_into(&mut e);
    e
}

#[test]
fn a_huge_array_is_refused_before_it_is_allocated() {
    let e = entry(40, 50);
    for (num, size) in [(512, 1 << 27), (512, u32::MAX - 7), (1, u32::MAX - 7), (512, 4096), (u32::MAX, 128), (513, 128), (0, 128), (128, 0), (128, 120), (128, 136), (128, 1024)] {
        let (most, r) = read(&header(2, num, size, &e), DISK, &e);
        assert_eq!((most, r), (SECTOR, Err(GptError::BadGeometry)), "num={num} size={size}");
    }
    for size in [128, 256, 512] {
        let (most, r) = read(&header(2, 512, size, &e), DISK, &e);
        assert!(most <= MAX_ARRAY_BYTES && r == Ok(512), "size={size} most={most} {r:?}");
    }
}

#[test]
fn places_off_the_disk_or_round_the_end_of_the_numbers_are_refused() {
    let e = entry(40, 50);
    for at in [0, 1, DISK - 31, DISK, u64::MAX, u64::MAX - 31, u64::MAX - 32, 1 << 63] {
        assert_eq!(read(&header(at, 128, 128, &e), DISK, &e), (SECTOR, Err(GptError::BadGeometry)), "at={at}");
    }
    for (first, last) in [(50, 40), (0, 50), (33, 50), (40, DISK), (40, u64::MAX), (u64::MAX, u64::MAX), (0, u64::MAX), (u64::MAX, 0)] {
        let e = entry(first, last);
        assert!(matches!(read(&header(2, 128, 128, &e), DISK, &e).1, Err(GptError::EntryOutOfBounds(0))), "{first}..{last}");
    }
    for (first, last) in [(0, u64::MAX), (u64::MAX, u64::MAX), (50, 40), (40, DISK)] {
        let h = Header { first_usable: first, last_usable: last, ..header(2, 128, 128, &e) };
        assert_eq!(read(&h, DISK, &e).1, Err(GptError::BadGeometry), "usable {first}..{last}");
    }
    for total in 0..40 {
        assert!(read(&header(2, 128, 128, &e), total, &e).1.is_err(), "a disk of {total} sectors");
    }
}

/// Every field of a valid header set to the numbers that hurt, two at a time, with a right checksum.
#[test]
fn no_header_panics_or_asks_for_more_than_the_bound() {
    let odd = [0u64, 1, 2, 33, 34, 127, 128, 129, 512, 4096, DISK - 1, DISK, u32::MAX as u64, 1 << 32, 1 << 63, u64::MAX - 1, u64::MAX];
    let set = |h: &mut Header, f: usize, v: u64| match f {
        0 => h.header_size = v as u32,
        1 => h.current_lba = v,
        2 => h.backup_lba = v,
        3 => h.first_usable = v,
        4 => h.last_usable = v,
        5 => h.entries_lba = v,
        6 => h.num_entries = v as u32,
        _ => h.entry_size = v as u32,
    };
    let e = entry(40, 50);
    let mut n = 0;
    for f in 0..8 {
        for g in 0..f {
            for a in odd {
                for b in odd {
                    let mut h = header(2, 128, 128, &e);
                    set(&mut h, f, a);
                    set(&mut h, g, b);
                    assert!(read(&h, DISK, &e).0 <= MAX_ARRAY_BYTES, "{h:?}");
                    n += 1;
                }
            }
        }
    }
    assert_eq!(n, 28 * 17 * 17);
}
