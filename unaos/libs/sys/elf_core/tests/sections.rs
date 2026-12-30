// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFELF (LEDGER SR2183): what `elf_core::sections` reads out of an image, and that a broken one is an error and never a panic.
use elf_core::sections::*;

/// Where things stand in [`image`].
const PH: usize = 64;
const TEXT: usize = 176; // 32 bytes
const SYMS: usize = 208; // 4 symbols
const STRS: usize = 304; // 16 bytes
const NAMES: usize = 320; // 40 bytes
const SH: usize = 360;
const END: usize = SH + 6 * 64;

fn put(b: &mut [u8], at: usize, n: usize, v: u64) {
    b[at..at + n].copy_from_slice(&v.to_le_bytes()[..n]);
}

/// Header, two segments, `.text`, `.symtab`, `.strtab`, `.shstrtab`, the section table; `.bss` has a size and no bytes.
fn image() -> Vec<u8> {
    let mut b = vec![0u8; END];
    b[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    for (at, n, v) in [(16, 2, 2), (18, 2, 62), (24, 8, 0x1000), (32, 8, PH as u64), (40, 8, SH as u64), (54, 2, 56), (56, 2, 2), (58, 2, 64), (60, 2, 6), (62, 2, 5)] {
        put(&mut b, at, n, v);
    }
    let segment = |b: &mut [u8], i: usize, f: [u64; 8]| {
        for (k, (at, n)) in [(0, 4), (4, 4), (8, 8), (16, 8), (24, 8), (32, 8), (40, 8), (48, 8)].into_iter().enumerate() {
            put(b, PH + i * 56 + at, n, f[k]);
        }
    };
    segment(&mut b, 0, [1, 5, TEXT as u64, 0x1000, 0x1000, 32, 32, 4096]);
    segment(&mut b, 1, [1, 6, SYMS as u64, 0x2000, 0x2000, 0, 64, 4096]);
    b[TEXT..TEXT + 32].fill(0x90);
    // name, info, section, value, size
    for (i, s) in [[0; 5], [1, 0x12, 1, 0x1000, 32], [6, 0x01, 2, 0x2000, 8], [10, 0x10, 0xFFF1, 7, 0]].into_iter().enumerate() {
        for ((at, n), v) in [(0, 4), (4, 1), (6, 2), (8, 8), (16, 8)].into_iter().zip(s) {
            put(&mut b, SYMS + i * 24 + at, n, v);
        }
    }
    b[STRS..STRS + 14].copy_from_slice(b"\0main\0big\0abs\0");
    b[NAMES..NAMES + 38].copy_from_slice(b"\0.text\0.bss\0.symtab\0.strtab\0.shstrtab\0");
    // name, kind, flags, addr, offset, size, link, info, align, entsize
    let rows: [[u64; 10]; 6] = [
        [0; 10],
        [1, 1, 6, 0x1000, TEXT as u64, 32, 0, 0, 16, 0],
        [7, 8, 3, 0x2000, SYMS as u64, 64, 0, 0, 8, 0],
        [12, 2, 0, 0, SYMS as u64, 96, 4, 1, 8, 24],
        [20, 3, 0, 0, STRS as u64, 14, 0, 0, 1, 0],
        [28, 3, 0, 0, NAMES as u64, 38, 0, 0, 1, 0],
    ];
    for (i, r) in rows.into_iter().enumerate() {
        for ((at, n), v) in [(0, 4), (4, 4), (8, 8), (16, 8), (24, 8), (32, 8), (40, 4), (44, 4), (48, 8), (56, 8)].into_iter().zip(r) {
            put(&mut b, SH + i * 64 + at, n, v);
        }
    }
    b
}

#[test]
fn an_image_is_read_as_it_is_written() {
    let b = image();
    let im = Image::read(&b).unwrap();
    assert_eq!((im.kind(), im.machine(), im.entry(), im.name_table()), (2, 62, 0x1000, 5));
    let names: Vec<_> = im.sections().map(|s| String::from_utf8_lossy(s.name).into_owned()).collect();
    assert_eq!(names, ["", ".text", ".bss", ".symtab", ".strtab", ".shstrtab"]);
    let text = im.named(b".text").unwrap();
    assert_eq!(text, Section { name: b".text", kind: 1, flags: SHF_ALLOC | SHF_EXECINSTR, addr: 0x1000, offset: TEXT as u64, size: 32, link: 0, info: 0, align: 16, entsize: 0, data: &[0x90; 32] });
    let bss = im.named(b".bss").unwrap();
    assert_eq!((bss.kind, bss.size, bss.data.len()), (SHT_NOBITS, 64, 0));
    let seg: Vec<_> = im.segments().collect();
    assert_eq!(seg[0], Segment { kind: 1, flags: 5, offset: TEXT as u64, vaddr: 0x1000, paddr: 0x1000, memsz: 32, align: 4096, data: &[0x90; 32] });
    assert_eq!((seg.len(), seg[1].memsz, seg[1].data.len()), (2, 64, 0));
    let t = im.symbols().unwrap().unwrap();
    let s: Vec<_> = t.iter().map(Result::unwrap).collect();
    assert_eq!(s[1], Symbol { name: b"main", value: 0x1000, size: 32, bind: 1, kind: STT_FUNC, section: 1 });
    assert_eq!(s[2], Symbol { name: b"big", value: 0x2000, size: 8, bind: STB_LOCAL, kind: STT_OBJECT, section: 2 });
    assert_eq!((s.len(), t.len(), s[3].name, s[3].section), (4, 4, &b"abs"[..], SHN_ABS));
    assert_eq!(t.get(4), Err(Bad::Symbol(4)));
    assert!(im.section(6).is_none() && im.section(usize::MAX).is_none() && im.segment(2).is_none() && im.named(b".data").is_none());
}

#[test]
fn a_broken_table_is_refused_by_name() {
    let row = |i: usize, at: usize| SH + i * 64 + at;
    let far = u64::MAX;
    for (at, n, v, why) in [
        (4, 1, 1, Bad::NotElf64),
        (5, 1, 2, Bad::NotElf64),
        (40, 8, 0, Bad::NoSections),
        (40, 8, far, Bad::Table),
        (40, 8, END as u64 - 6 * 64 + 1, Bad::Table),
        (32, 8, far, Bad::Table),
        (56, 2, 0xFFFF, Bad::Table),
        (54, 2, 55, Bad::EntrySize),
        (58, 2, 40, Bad::EntrySize),
        (60, 2, 0, Bad::Count),
        (60, 2, 0xFFFF, Bad::Count),
        (60, 2, MAX_SECTIONS as u64, Bad::Table),
        (62, 2, 6, Bad::Name(6)),
        (62, 2, 0xFFFF, Bad::Name(0xFFFF)),
        (62, 2, 1, Bad::Name(1)), // .text is no string table
        (row(1, 24), 8, far, Bad::Section(1)),
        (row(1, 32), 8, far, Bad::Section(1)),
        (row(1, 32), 8, END as u64, Bad::Section(1)),
        (row(1, 0), 4, 38, Bad::Name(1)),
        (row(1, 0), 4, 0xFFFF_FFFF, Bad::Name(1)),
        (row(5, 32), 8, 37, Bad::Name(5)), // the last name without its NUL
        (row(3, 24), 8, SYMS as u64 - 1, Bad::Overlap(3)),
        (row(1, 24), 8, 63, Bad::Overlap(1)),
        (row(4, 24), 8, SH as u64 - 13, Bad::Overlap(4)),
        (PH + 8, 8, far, Bad::Segment(0)),
        (PH + 32, 8, END as u64, Bad::Segment(0)),
        (PH + 40, 8, far, Bad::Segment(0)),
    ] {
        let mut b = image();
        put(&mut b, at, n, v);
        assert_eq!(Image::read(&b).err(), Some(why), "{v:#x} at {at}");
    }
    for (at, n, v, why) in [(row(3, 56), 8, 23, Bad::EntrySize), (row(3, 32), 8, 95, Bad::Symbols), (row(3, 40), 4, 1, Bad::Symbols), (row(3, 40), 4, 0xFFFF_FFFF, Bad::Symbols)] {
        let mut b = image();
        put(&mut b, at, n, v);
        assert_eq!(Image::read(&b).unwrap().symbols().err(), Some(why), "{v:#x} at {at}");
    }
    for (at, n, v) in [(SYMS + 24, 4, 14), (SYMS + 24, 4, 0xFFFF_FFFF), (SYMS + 24 + 6, 2, 6), (SYMS + 24 + 6, 2, 0xFEFF)] {
        let mut b = image();
        put(&mut b, at, n, v);
        let t = Image::read(&b).unwrap().symbols().unwrap().unwrap();
        assert_eq!(t.iter().filter_map(Result::err).collect::<Vec<_>>(), [Bad::Symbol(1)], "{v:#x} at {at}");
    }
    let mut stripped = image();
    put(&mut stripped, row(3, 4), 4, 1);
    assert!(Image::read(&stripped).unwrap().symbols().unwrap().is_none());
    assert_eq!(Bad::Overlap(3).to_string(), "section 3 shares bytes with another");
}

/// A name of MAX_NAME bytes is read, one of a byte more is not looked for to its end.
#[test]
fn a_name_has_a_longest_length() {
    for (len, ok) in [(MAX_NAME, true), (MAX_NAME + 1, false)] {
        let mut b = image();
        let at = b.len() as u64;
        b.extend(core::iter::repeat_n(b'n', len));
        b.push(0);
        put(&mut b, SH + 4 * 64 + 24, 8, at); // .strtab
        put(&mut b, SH + 4 * 64 + 32, 8, len as u64 + 1);
        for i in 0..4 {
            put(&mut b, SYMS + i * 24, 4, 0);
        }
        let t = Image::read(&b).unwrap().symbols().unwrap().unwrap();
        assert_eq!(t.get(1).map(|s| s.name.len()).ok(), ok.then_some(len));
    }
}

/// Everything that can be asked of a file, so that a panic anywhere shows.
fn ask(b: &[u8]) -> bool {
    let Ok(im) = Image::read(b) else { return false };
    let inside = |d: &[u8]| d.is_empty() || (b.as_ptr_range().contains(&d.as_ptr()) && d.len() <= b.len());
    assert!(im.sections().all(|s| inside(s.data) && inside(s.name)) && im.segments().all(|s| inside(s.data)));
    if let Ok(Some(t)) = im.symbols() {
        assert!(t.iter().flatten().all(|s| inside(s.name)));
        assert_eq!(t.is_empty(), t.len() == 0);
    }
    true
}

/// Built with overflow checks (a debug build): every length the file can be cut to, and every byte and every eight bytes changed.
#[test]
fn a_hostile_image_never_panics() {
    assert!(cfg!(debug_assertions), "this pass is worth nothing without overflow checks");
    let good = image();
    for n in 0..good.len() {
        assert!(!ask(&good[..n]), "cut at {n} and still read");
    }
    let (mut read, mut refused) = (0, 0);
    let mut count = |b: &[u8]| if ask(b) { read += 1 } else { refused += 1 };
    for at in 0..good.len() {
        for v in [0u8, 1, 2, 7, 8, 0x3F, 0x40, 0x7F, 0x80, 0xFE, 0xFF, good[at] ^ 1, good[at].wrapping_add(1), good[at].wrapping_sub(1)] {
            let mut b = good.clone();
            b[at] = v;
            count(&b);
        }
        for v in [u64::MAX, u64::MAX - 63, i64::MAX as u64, 1 << 63, 1 << 32, 0xFFFF_FFFF, END as u64, 0] {
            let mut b = good.clone();
            let n = (b.len() - at).min(8);
            put(&mut b, at, n, v);
            count(&b);
        }
    }
    println!("{read} read, {refused} refused");
    assert!(read > 1000 && refused > 1000, "{read} read, {refused} refused");
}

/// The program that runs this test, as the linker left it: a few dozen sections, some thousand symbols.
#[test]
fn a_linked_program_is_read_whole() {
    let b = std::env::current_exe().and_then(std::fs::read).unwrap();
    if !b.starts_with(b"\x7fELF\x02\x01") {
        return test_fetch::skipped("this machine's programs are not little-endian ELF64");
    }
    let im = Image::read(&b).unwrap();
    assert!(im.named(b".text").unwrap().flags & SHF_EXECINSTR != 0);
    let Some(t) = im.symbols().unwrap() else { return test_fetch::skipped("the test program is stripped") };
    let all: Vec<_> = t.iter().map(Result::unwrap).collect();
    assert!(all.iter().any(|s| s.name == b"main" && s.kind == STT_FUNC));
    println!("{} sections, {} symbols", im.sections().count(), all.len());
}

#[path = "../../../test_fetch.rs"]
mod test_fetch;
