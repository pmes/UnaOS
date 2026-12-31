// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Obsidian — shared-core
//!
//! SELFELF (LEDGER SR2183): the section table, the segment table and the symbol table of a linked little-endian ELF64
//! image, for whoever takes one apart: the builder's strip, symbol list and gates today. The loaders do not come here;
//! they read program headers alone ([`crate::read_phdrs`]).
//!
//! The image is not trusted. [`Image::read`] looks at every header once and refuses the file with a [`Bad`] if a table or a
//! section leaves it, two sections share bytes, a name is not in the name table, or a header size is another. After that
//! [`Image::section`] and [`Image::segment`] cannot fail for an index in range. Symbols are read one by one and each
//! answers for itself. No allocator, no `unsafe`, checked arithmetic, and work bounded by [`MAX_SECTIONS`] and
//! [`MAX_NAME`].

use core::fmt;

/// The most sections an image may have. Overlaps are looked for pair by pair, so this bounds the work; a linked image has
/// a few dozen.
pub const MAX_SECTIONS: usize = 1024;
/// The longest name. Without it a table of many names with one far NUL would cost its size once for every name.
pub const MAX_NAME: usize = 64 << 10;

pub const SHT_SYMTAB: u32 = 2;
pub const SHT_STRTAB: u32 = 3;
pub const SHT_NOBITS: u32 = 8;
pub const SHF_WRITE: u64 = 1;
pub const SHF_ALLOC: u64 = 2;
pub const SHF_EXECINSTR: u64 = 4;
pub const SHF_TLS: u64 = 0x400;
pub const PT_TLS: u32 = 7;
/// `st_shndx`: not defined here.
pub const SHN_UNDEF: u16 = 0;
/// `st_shndx` from here on is a mark, not a section.
pub const SHN_LORESERVE: u16 = 0xFF00;
pub const SHN_ABS: u16 = 0xFFF1;
pub const SHN_COMMON: u16 = 0xFFF2;
pub const STB_LOCAL: u8 = 0;
pub const STB_WEAK: u8 = 2;
pub const STT_NOTYPE: u8 = 0;
pub const STT_OBJECT: u8 = 1;
pub const STT_FUNC: u8 = 2;
pub const STT_SECTION: u8 = 3;
pub const STT_FILE: u8 = 4;

const EHDR: usize = 64;
const PHDR: usize = 56;
const SHDR: usize = 64;
const SYM: usize = 24;

/// Why an image is refused. The number is the section, segment or symbol it is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// Not a little-endian ELF64 file with a whole header.
    NotElf64,
    /// No section table.
    NoSections,
    /// `e_phentsize`, `e_shentsize` or a symbol table's `sh_entsize` is not the size of its records.
    EntrySize,
    /// More than [`MAX_SECTIONS`], or a count kept elsewhere (`SHN_XINDEX`).
    Count,
    /// The program-header or the section-header table leaves the file.
    Table,
    /// The section's bytes leave the file.
    Section(usize),
    /// The segment's bytes leave the file, or its address range the address space.
    Segment(usize),
    /// Two sections, or a section and a table of headers, share bytes.
    Overlap(usize),
    /// The section's name is not a whole string of the name table.
    Name(usize),
    /// The symbol table does not divide into symbols, or names no string table.
    Symbols,
    /// The symbol's name is not a whole string of its table, or it stands in a section there is not.
    Symbol(usize),
}

impl fmt::Display for Bad {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Bad::NotElf64 => f.write_str("not a little-endian ELF64 image"),
            Bad::NoSections => f.write_str("no section table"),
            Bad::EntrySize => f.write_str("a header size that is not ELF64's"),
            Bad::Count => write!(f, "no section count from 1 to {MAX_SECTIONS}"),
            Bad::Table => f.write_str("a header table leaves the file"),
            Bad::Section(i) => write!(f, "section {i} leaves the file"),
            Bad::Segment(i) => write!(f, "segment {i} leaves the file"),
            Bad::Overlap(i) => write!(f, "section {i} shares bytes with another"),
            Bad::Name(i) => write!(f, "section {i} has no whole name"),
            Bad::Symbols => f.write_str("a symbol table that is none"),
            Bad::Symbol(i) => write!(f, "symbol {i} is broken"),
        }
    }
}

/// A checked image. `Copy`: it is a few borrowed slices.
#[derive(Clone, Copy, Debug)]
pub struct Image<'a> {
    file: &'a [u8],
    segments: &'a [u8],
    sections: &'a [u8],
    names: &'a [u8],
    name_table: usize,
}

/// One section header with its name and its bytes (none for `SHT_NOBITS`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Section<'a> {
    pub name: &'a [u8],
    pub kind: u32,
    pub flags: u64,
    pub addr: u64,
    pub offset: u64,
    pub size: u64,
    pub link: u32,
    pub info: u32,
    pub align: u64,
    pub entsize: u64,
    pub data: &'a [u8],
}

/// One program header with its bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Segment<'a> {
    pub kind: u32,
    pub flags: u32,
    pub offset: u64,
    pub vaddr: u64,
    pub paddr: u64,
    pub memsz: u64,
    pub align: u64,
    pub data: &'a [u8],
}

/// One symbol. `section` is an index, or a mark from [`SHN_LORESERVE`] on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Symbol<'a> {
    pub name: &'a [u8],
    pub value: u64,
    pub size: u64,
    pub bind: u8,
    pub kind: u8,
    pub section: u16,
}

/// The symbol table of an [`Image`].
#[derive(Clone, Copy, Debug)]
pub struct Symbols<'a> {
    table: &'a [u8],
    names: &'a [u8],
    sections: usize,
}

fn le(b: &[u8], at: usize, n: usize) -> Option<u64> {
    Some(b.get(at..at.checked_add(n)?)?.iter().rev().fold(0, |v, &c| v << 8 | c as u64))
}
fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    le(b, at, 2).map(|v| v as u16)
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    le(b, at, 4).map(|v| v as u32)
}
fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    le(b, at, 8)
}

/// `count` records of `each` bytes at `at`.
fn table(file: &[u8], at: u64, count: usize, each: usize) -> Option<&[u8]> {
    bytes(file, at, count.checked_mul(each)? as u64)
}
fn bytes(file: &[u8], at: u64, len: u64) -> Option<&[u8]> {
    file.get(usize::try_from(at).ok()?..usize::try_from(at.checked_add(len)?).ok()?)
}
fn record(table: &[u8], i: usize, each: usize) -> Option<&[u8]> {
    let at = i.checked_mul(each)?;
    table.get(at..at.checked_add(each)?)
}
/// The string at `at`, only with its NUL inside the table and within [`MAX_NAME`].
fn string(names: &[u8], at: u32) -> Option<&[u8]> {
    let s = names.get(usize::try_from(at).ok()?..)?;
    s.get(..s.iter().take(MAX_NAME + 1).position(|&c| c == 0)?)
}
/// Two ranges that each lie in the file share a byte.
fn share(a: (u64, u64), b: (u64, u64)) -> bool {
    a.1 > 0 && b.1 > 0 && a.0 < b.0.saturating_add(b.1) && b.0 < a.0.saturating_add(a.1)
}

impl<'a> Image<'a> {
    pub fn read(file: &'a [u8]) -> Result<Image<'a>, Bad> {
        let h = file.get(..EHDR).filter(|h| h.starts_with(b"\x7fELF\x02\x01")).ok_or(Bad::NotElf64)?;
        let (phoff, shoff) = (u64_at(h, 32).ok_or(Bad::NotElf64)?, u64_at(h, 40).ok_or(Bad::NotElf64)?);
        let half = |at| u16_at(h, at).map(usize::from).ok_or(Bad::NotElf64);
        let (phent, phnum, shent, shnum, name_table) = (half(54)?, half(56)?, half(58)?, half(60)?, half(62)?);
        if shoff == 0 {
            return Err(Bad::NoSections);
        }
        if shent != SHDR || (phnum > 0 && phent != PHDR) {
            return Err(Bad::EntrySize);
        }
        if shnum == 0 || shnum > MAX_SECTIONS {
            return Err(Bad::Count);
        }
        let segments = table(file, phoff, phnum, PHDR).ok_or(Bad::Table)?;
        let sections = table(file, shoff, shnum, SHDR).ok_or(Bad::Table)?;
        let mut im = Image { file, segments, sections, names: &[], name_table };
        for i in 0..phnum {
            let s = im.segment(i).ok_or(Bad::Segment(i))?;
            s.vaddr.checked_add(s.memsz).ok_or(Bad::Segment(i))?;
        }
        let names = im.section(name_table).filter(|s| s.kind == SHT_STRTAB).ok_or(Bad::Name(name_table))?;
        im.names = names.data;
        for i in 0..shnum {
            let s = im.section(i).ok_or(Bad::Section(i))?;
            record(sections, i, SHDR).and_then(|r| string(im.names, u32_at(r, 0)?)).ok_or(Bad::Name(i))?;
            let own = (s.offset, s.data.len() as u64);
            let tables = [(0, EHDR as u64), (phoff, segments.len() as u64), (shoff, sections.len() as u64)];
            if tables.into_iter().any(|t| share(own, t)) || im.sections().take(i).any(|o| share(own, (o.offset, o.data.len() as u64))) {
                return Err(Bad::Overlap(i));
            }
        }
        Ok(im)
    }

    pub fn file(&self) -> &'a [u8] {
        self.file
    }
    /// `e_type`.
    pub fn kind(&self) -> u16 {
        u16_at(self.file, 16).unwrap_or_default()
    }
    /// `e_machine`.
    pub fn machine(&self) -> u16 {
        u16_at(self.file, 18).unwrap_or_default()
    }
    /// `e_entry`.
    pub fn entry(&self) -> u64 {
        u64_at(self.file, 24).unwrap_or_default()
    }
    /// The section that holds the section names.
    pub fn name_table(&self) -> usize {
        self.name_table
    }

    pub fn segment(&self, i: usize) -> Option<Segment<'a>> {
        let r = record(self.segments, i, PHDR)?;
        let (offset, filesz) = (u64_at(r, 8)?, u64_at(r, 32)?);
        Some(Segment {
            kind: u32_at(r, 0)?,
            flags: u32_at(r, 4)?,
            offset,
            vaddr: u64_at(r, 16)?,
            paddr: u64_at(r, 24)?,
            memsz: u64_at(r, 40)?,
            align: u64_at(r, 48)?,
            data: bytes(self.file, offset, filesz)?,
        })
    }
    pub fn segments(&self) -> impl Iterator<Item = Segment<'a>> + 'a {
        let im = *self;
        (0..im.segments.len() / PHDR).map_while(move |i| im.segment(i))
    }

    pub fn section(&self, i: usize) -> Option<Section<'a>> {
        let r = record(self.sections, i, SHDR)?;
        let (kind, offset, size) = (u32_at(r, 4)?, u64_at(r, 24)?, u64_at(r, 32)?);
        // Section 0 is a blank row, and a NOBITS section has a size and no bytes.
        let data = if kind == 0 || kind == SHT_NOBITS { &[] } else { bytes(self.file, offset, size)? };
        Some(Section {
            name: string(self.names, u32_at(r, 0)?).unwrap_or_default(),
            kind,
            flags: u64_at(r, 8)?,
            addr: u64_at(r, 16)?,
            offset,
            size,
            link: u32_at(r, 40)?,
            info: u32_at(r, 44)?,
            align: u64_at(r, 48)?,
            entsize: u64_at(r, 56)?,
            data,
        })
    }
    pub fn sections(&self) -> impl Iterator<Item = Section<'a>> + 'a {
        let im = *self;
        (0..im.sections.len() / SHDR).map_while(move |i| im.section(i))
    }
    /// The first section of that name.
    pub fn named(&self, name: &[u8]) -> Option<Section<'a>> {
        self.sections().find(|s| s.name == name)
    }

    /// The symbol table (`None`: the image is stripped).
    pub fn symbols(&self) -> Result<Option<Symbols<'a>>, Bad> {
        let Some(s) = self.sections().find(|s| s.kind == SHT_SYMTAB) else { return Ok(None) };
        if s.entsize != SYM as u64 {
            return Err(Bad::EntrySize);
        }
        let names = usize::try_from(s.link).ok().and_then(|i| self.section(i)).filter(|n| n.kind == SHT_STRTAB);
        let names = names.filter(|_| s.data.len() % SYM == 0).ok_or(Bad::Symbols)?.data;
        Ok(Some(Symbols { table: s.data, names, sections: self.sections.len() / SHDR }))
    }
}

impl<'a> Symbols<'a> {
    pub fn len(&self) -> usize {
        self.table.len() / SYM
    }
    pub fn is_empty(&self) -> bool {
        self.table.is_empty()
    }
    pub fn get(&self, i: usize) -> Result<Symbol<'a>, Bad> {
        self.at(i).ok_or(Bad::Symbol(i))
    }
    fn at(&self, i: usize) -> Option<Symbol<'a>> {
        let r = record(self.table, i, SYM)?;
        let (info, section) = (*r.get(4)?, u16_at(r, 6)?);
        if section < SHN_LORESERVE && usize::from(section) >= self.sections {
            return None;
        }
        Some(Symbol {
            name: string(self.names, u32_at(r, 0)?)?,
            value: u64_at(r, 8)?,
            size: u64_at(r, 16)?,
            bind: info >> 4,
            kind: info & 0xF,
            section,
        })
    }
    pub fn iter(&self) -> impl Iterator<Item = Result<Symbol<'a>, Bad>> + 'a {
        let t = *self;
        (0..t.len()).map(move |i| t.get(i))
    }
}
