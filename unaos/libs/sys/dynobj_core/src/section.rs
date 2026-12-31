//! The section headers, which a linker, a debugger and `strip` go by. A loader does not need them.
use crate::{Error, FileHeader, u16_at, u32_at, u64_at};

pub(crate) const SECTION_LEN: usize = 64;
const SYMBOL_LEN: usize = 24;

const SHT_SYMTAB: u32 = 2;
pub(crate) const SHT_NOBITS: u32 = 8;

const SHN_LORESERVE: u16 = 0xff00;
const SHN_ABS: u16 = 0xfff1;

const CUT_SHORT: Error = Error::Malformed("a section is cut short");

/// One section header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    /// Where its name starts in the section of the names.
    pub name: u32,
    pub kind: u32,
    pub flags: u64,
    pub address: u64,
    pub offset: u64,
    pub len: u64,
    pub link: u32,
    pub info: u32,
    pub align: u64,
    pub entry_len: u64,
}

impl Section {
    pub const WRITE: u64 = 1;
    /// It is in memory when the program runs.
    pub const ALLOC: u64 = 2;
    pub const EXECUTE: u64 = 4;
    pub const TLS: u64 = 0x400;

    fn parse(b: &[u8]) -> Option<Section> {
        Some(Section {
            name: u32_at(b, 0)?,
            kind: u32_at(b, 4)?,
            flags: u64_at(b, 8)?,
            address: u64_at(b, 16)?,
            offset: u64_at(b, 24)?,
            len: u64_at(b, 32)?,
            link: u32_at(b, 40)?,
            info: u32_at(b, 44)?,
            align: u64_at(b, 48)?,
            entry_len: u64_at(b, 56)?,
        })
    }

    /// Whether the file has bytes for it. If not, its memory starts as zeros.
    pub const fn has_contents(&self) -> bool {
        self.kind != SHT_NOBITS
    }
}

/// A symbol of the table for debuggers, as opposed to [`crate::Symbol`] of the one for loaders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaticSymbol<'a> {
    pub name: &'a [u8],
    pub value: u64,
    pub len: u64,
    pub kind: u8,
    pub binding: u8,
    section: u16,
}

impl StaticSymbol<'_> {
    pub const OBJECT: u8 = 1;
    /// The symbol is the section itself.
    pub const SECTION: u8 = 3;
    /// The name is that of a source file.
    pub const FILE: u8 = 4;
    pub const INDIRECT_FUNCTION: u8 = 10;

    pub const LOCAL: u8 = 0;
    pub const GLOBAL: u8 = 1;
    pub const WEAK: u8 = 2;

    pub const fn is_defined(&self) -> bool {
        self.section != 0
    }

    /// Its value is a number and not a place in a section.
    pub const fn is_absolute(&self) -> bool {
        self.section == SHN_ABS
    }

    /// The number of the section it is in.
    pub const fn section(&self) -> Option<usize> {
        if self.section == 0 || self.section >= SHN_LORESERVE {
            return None;
        }
        Some(self.section as usize)
    }
}

/// The sections of a file that is in memory as a whole.
#[derive(Clone, Copy, Debug)]
pub struct Sections<'a> {
    file: &'a [u8],
    table: &'a [u8],
    /// The number of the section that has the names.
    names: usize,
}

impl<'a> Sections<'a> {
    pub fn parse(file: &'a [u8]) -> Result<Sections<'a>, Error> {
        FileHeader::parse(file)?;
        let wrong = Error::Malformed("the section headers");
        let count = u16_at(file, 60).ok_or(wrong)?;
        if count == 0 || u16_at(file, 58) != Some(SECTION_LEN as u16) {
            return Err(Error::Malformed("no section headers, or not of this size"));
        }
        let start = u64_at(file, 40).and_then(|at| usize::try_from(at).ok()).ok_or(wrong)?;
        let table = file.get(start..).and_then(|b| b.get(..usize::from(count) * SECTION_LEN));
        let names = usize::from(u16_at(file, 62).ok_or(wrong)?);
        let sections = Sections { file, table: table.ok_or(wrong)?, names };
        if names == 0 || names >= usize::from(count) {
            return Err(Error::Malformed("the names of the sections are missing"));
        }
        Ok(sections)
    }

    /// All of them. The first is always empty.
    pub fn iter(&self) -> impl Iterator<Item = Section> + use<'a> {
        self.table.chunks_exact(SECTION_LEN).filter_map(Section::parse)
    }

    pub fn get(&self, number: usize) -> Option<Section> {
        Section::parse(self.table.get(number.checked_mul(SECTION_LEN)?..)?)
    }

    /// The number of the section that has the names.
    pub const fn names(&self) -> usize {
        self.names
    }

    /// Its bytes in the file. A section without any has an empty slice, whatever its length.
    pub fn contents(&self, section: &Section) -> Result<&'a [u8], Error> {
        if !section.has_contents() {
            return Ok(&[]);
        }
        let start = usize::try_from(section.offset).map_err(|_| CUT_SHORT)?;
        let len = usize::try_from(section.len).map_err(|_| CUT_SHORT)?;
        self.file.get(start..).and_then(|b| b.get(..len)).ok_or(CUT_SHORT)
    }

    pub fn name(&self, section: &Section) -> Result<&'a [u8], Error> {
        let names = self.get(self.names).ok_or(CUT_SHORT)?;
        text(self.contents(&names)?, section.name)
    }

    pub fn find(&self, name: &[u8]) -> Option<Section> {
        self.iter().find(|s| self.name(s) == Ok(name))
    }

    /// The symbols for debuggers, without the empty one at the start. A stripped file has none.
    pub fn symbols(
        &self,
    ) -> Result<impl Iterator<Item = Result<StaticSymbol<'a>, Error>> + use<'a>, Error> {
        let table = self.iter().find(|s| s.kind == SHT_SYMTAB);
        let names = table.map(|t| self.get(t.link as usize).ok_or(CUT_SHORT)).transpose()?;
        let names = names.map_or(Ok(&[][..]), |n| self.contents(&n))?;
        let table = table.map_or(Ok(&[][..]), |t| self.contents(&t))?;
        Ok(table.chunks_exact(SYMBOL_LEN).skip(1).map(move |b| {
            let how = b[4];
            Ok(StaticSymbol {
                name: text(names, u32_at(b, 0).ok_or(CUT_SHORT)?)?,
                value: u64_at(b, 8).ok_or(CUT_SHORT)?,
                len: u64_at(b, 16).ok_or(CUT_SHORT)?,
                kind: how & 15,
                binding: how >> 4,
                section: u16_at(b, 6).ok_or(CUT_SHORT)?,
            })
        }))
    }
}

/// A text of a string table, which a zero ends.
fn text(table: &[u8], at: u32) -> Result<&[u8], Error> {
    let rest = table.get(at as usize..).ok_or(CUT_SHORT)?;
    rest.iter().position(|&b| b == 0).map(|end| &rest[..end]).ok_or(CUT_SHORT)
}
