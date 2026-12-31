//! The headers at the start of the file, and what they say about memory.
use core::ops::Range;

use crate::{Error, Machine, Protection, u16_at, u32_at, u64_at};

/// The most program headers a file may have. Linkers make about a dozen, and some questions go
/// through all of them for every relocation.
pub const MAX_SEGMENTS: u16 = 64;

const SEGMENT_LEN: usize = 56;

const ET_EXEC: u16 = 2;
const ET_DYN: u16 = 3;
const EM_X86_64: u16 = 62;
const EM_AARCH64: u16 = 183;

const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;
const PT_INTERP: u32 = 3;
const PT_TLS: u32 = 7;
const PT_GNU_RELRO: u32 = 0x6474_e552;

const PF_X: u32 = 1;
const PF_W: u32 = 2;
const PF_R: u32 = 4;

const PAST_THE_END: Error = Error::Malformed("something past the end of memory");

/// One program header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub kind: u32,
    pub flags: u32,
    pub offset: u64,
    pub address: u64,
    /// Where a loader without virtual memory puts it.
    pub physical: u64,
    pub file_len: u64,
    pub mem_len: u64,
    pub align: u64,
}

impl Segment {
    fn parse(b: &[u8]) -> Option<Segment> {
        Some(Segment {
            kind: u32_at(b, 0)?,
            flags: u32_at(b, 4)?,
            offset: u64_at(b, 8)?,
            address: u64_at(b, 16)?,
            physical: u64_at(b, 24)?,
            file_len: u64_at(b, 32)?,
            mem_len: u64_at(b, 40)?,
            align: u64_at(b, 48)?,
        })
    }

    fn addresses(&self) -> Result<Range<u64>, Error> {
        Ok(self.address..self.address.checked_add(self.mem_len).ok_or(PAST_THE_END)?)
    }
}

/// The file header.
#[derive(Clone, Copy, Debug)]
pub struct FileHeader {
    pub machine: Machine,
    /// Linked for the addresses in the file and no others. Its bias is zero.
    pub fixed: bool,
    pub entry: u64,
    table: u64,
    segments: u16,
}

impl FileHeader {
    pub const LEN: usize = 64;

    /// From the first [`FileHeader::LEN`] bytes of the file.
    pub fn parse(b: &[u8]) -> Result<FileHeader, Error> {
        let short = Error::Malformed("the file header is cut short");
        if !b.starts_with(b"\x7fELF") {
            return Err(Error::NotElf);
        }
        let b = b.first_chunk::<{ FileHeader::LEN }>().ok_or(short)?;
        if b[4] != 2 || b[5] != 1 {
            return Err(Error::WrongClass);
        }
        let machine = match u16_at(b, 18).ok_or(short)? {
            EM_X86_64 => Machine::X86_64,
            EM_AARCH64 => Machine::Aarch64,
            other => return Err(Error::WrongMachine(other)),
        };
        let fixed = match u16_at(b, 16).ok_or(short)? {
            ET_EXEC => true,
            ET_DYN => false,
            other => return Err(Error::WrongKind(other)),
        };
        if u16_at(b, 54) != Some(SEGMENT_LEN as u16) {
            return Err(Error::Malformed("the size of a program header"));
        }
        let segments = u16_at(b, 56).ok_or(short)?;
        if segments > MAX_SEGMENTS {
            return Err(Error::Malformed("too many program headers"));
        }
        let (entry, table) = (u64_at(b, 24).ok_or(short)?, u64_at(b, 32).ok_or(short)?);
        Ok(FileHeader { machine, fixed, entry, table, segments })
    }

    /// Where in the file the program headers are.
    pub fn table(&self) -> Result<Range<u64>, Error> {
        let len = u64::from(self.segments) * SEGMENT_LEN as u64;
        let end = self.table.checked_add(len);
        Ok(self.table..end.ok_or(Error::Malformed("the place of the program headers"))?)
    }
}

/// The file header and the program headers.
#[derive(Clone, Copy, Debug)]
pub struct Headers<'a> {
    pub file: FileHeader,
    table: &'a [u8],
}

impl<'a> Headers<'a> {
    /// From the file header and the bytes at [`FileHeader::table`].
    pub fn new(file: FileHeader, table: &'a [u8]) -> Result<Headers<'a>, Error> {
        let len = usize::from(file.segments) * SEGMENT_LEN;
        let table =
            table.get(..len).ok_or(Error::Malformed("the program headers are cut short"))?;
        Ok(Headers { file, table })
    }

    /// From a file that is in memory as a whole, or as much of it as holds the headers.
    pub fn parse(start: &'a [u8]) -> Result<Headers<'a>, Error> {
        let file = FileHeader::parse(start)?;
        let table = usize::try_from(file.table()?.start).ok().and_then(|at| start.get(at..));
        Headers::new(file, table.unwrap_or(&[]))
    }

    pub fn segments(&self) -> impl Iterator<Item = Segment> + use<'a> {
        self.table.chunks_exact(SEGMENT_LEN).filter_map(Segment::parse)
    }

    /// Where everything goes, for a file of `file_len` bytes and pages of `page` bytes.
    pub fn plan(&self, file_len: u64, page: u64) -> Result<Plan<'a>, Error> {
        if !page.is_power_of_two() {
            return Err(Error::Malformed("the size of a page"));
        }
        let mut plan = Plan {
            headers: *self,
            page,
            start: 0,
            len: 0,
            align: page,
            dynamic: None,
            tls: None,
            relro: None,
            interpreter: false,
        };
        let mut before: Option<u64> = None;
        for s in self.segments() {
            match s.kind {
                PT_LOAD if s.mem_len == 0 => {}
                PT_LOAD => {
                    let load = Load::new(&s, page)?;
                    let in_file = s.offset.checked_add(s.file_len).is_some_and(|e| e <= file_len);
                    if s.file_len > s.mem_len || !in_file {
                        return Err(Error::Malformed("a segment longer than what is there"));
                    }
                    if load.protection.write && load.protection.execute {
                        return Err(Error::WritableCode);
                    }
                    if s.align > 1 && !s.align.is_power_of_two() {
                        return Err(Error::Malformed("the alignment of a segment"));
                    }
                    match before {
                        Some(end) if s.address < end => {
                            return Err(Error::Malformed("segments out of order"));
                        }
                        Some(_) => {}
                        None => plan.start = load.pages.start,
                    }
                    before = Some(s.address + s.mem_len);
                    plan.len = load.pages.end - plan.start;
                    plan.align = plan.align.max(s.align);
                }
                PT_DYNAMIC => {
                    plan.dynamic = Some(Segment { mem_len: s.file_len, ..s }.addresses()?);
                }
                PT_INTERP => plan.interpreter = true,
                PT_TLS => {
                    let align = s.align.max(1);
                    if !align.is_power_of_two() || s.file_len > s.mem_len {
                        return Err(Error::Malformed("the thread variables"));
                    }
                    let start = s.addresses()?.start;
                    let (file_len, mem_len) = (s.file_len, s.mem_len);
                    plan.tls = Some(Tls { start, file_len, mem_len, align });
                }
                PT_GNU_RELRO => {
                    let r = s.addresses()?;
                    // Whole pages only: what follows in the last one stays writable.
                    let r = r.start & !(page - 1)..r.end & !(page - 1);
                    plan.relro = Some(r).filter(|r| !r.is_empty());
                }
                _ => {}
            }
        }
        if before.is_none() {
            return Err(Error::Malformed("no segments to load"));
        }
        // The range begins at a multiple of the largest alignment, so that every segment has its own.
        let below = plan.start & (plan.align - 1);
        plan.start -= below;
        plan.len = plan.len.checked_add(below).ok_or(PAST_THE_END)?;
        let tls = plan.tls.map(|t| t.start..t.start + t.file_len);
        if [&plan.dynamic, &tls].into_iter().flatten().any(|r| !plan.is_in_file(r)) {
            return Err(Error::Malformed("a segment outside of what is loaded"));
        }
        let writable = |r: &Range<u64>| {
            let mut loads = plan.loads().filter(|l| l.protection.write);
            loads.any(|l| l.pages.start <= r.start && r.end <= l.pages.end)
        };
        if plan.relro.as_ref().is_some_and(|r| !writable(r)) {
            return Err(Error::Malformed("the pages to make read-only"));
        }
        Ok(plan)
    }
}

/// Where a file goes. All addresses are those of the file.
#[derive(Clone, Debug)]
pub struct Plan<'a> {
    headers: Headers<'a>,
    page: u64,
    /// The lowest address of the range, a multiple of `align`.
    pub start: u64,
    pub len: u64,
    /// What the place of the range in memory must be a multiple of. At least a page.
    pub align: u64,
    pub dynamic: Option<Range<u64>>,
    pub tls: Option<Tls>,
    /// Whole pages that are to be read-only once the relocations are done.
    pub relro: Option<Range<u64>>,
    /// The file names a dynamic linker that is to load it.
    pub interpreter: bool,
}

impl<'a> Plan<'a> {
    pub fn headers(&self) -> &Headers<'a> {
        &self.headers
    }

    /// The segments to load, in the order of their addresses.
    pub fn loads(&self) -> impl Iterator<Item = Load> + use<'a> {
        let page = self.page;
        self.headers
            .segments()
            .filter(|s| s.kind == PT_LOAD && s.mem_len != 0)
            .filter_map(move |s| Load::new(&s, page).ok())
    }

    /// Whether no page has parts of two segments, for a loader that gives each its own protection.
    pub fn has_separate_pages(&self) -> bool {
        self.loads().zip(self.loads().skip(1)).all(|(a, b)| a.pages.end <= b.pages.start)
    }

    /// The address of the file header, if it and all program headers are loaded.
    pub fn headers_address(&self) -> Option<u64> {
        let end = self.headers.file.table().ok()?.end.max(FileHeader::LEN as u64);
        self.loads().find(|l| l.offset == 0 && l.file_len >= end).map(|l| l.address)
    }

    /// How many bytes from `at` on are filled from the file, by one segment.
    pub(crate) fn file_len_from(&self, at: u64) -> u64 {
        let filled = |l: Load| (l.address + l.file_len).checked_sub(at).filter(|_| l.address <= at);
        self.loads().find_map(filled).unwrap_or(0)
    }

    /// Whether all of `r` is filled from the file, by one segment.
    pub(crate) fn is_in_file(&self, r: &Range<u64>) -> bool {
        let filled = |l: Load| l.address <= r.start && r.end <= l.address + l.file_len;
        r.is_empty() || self.loads().any(filled)
    }
}

/// One segment to load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Load {
    /// Its pages. What the file does not fill is zero.
    pub pages: Range<u64>,
    /// Where the bytes of the file go.
    pub address: u64,
    pub offset: u64,
    pub file_len: u64,
    pub mem_len: u64,
    pub protection: Protection,
}

impl Load {
    fn new(s: &Segment, page: u64) -> Result<Load, Error> {
        let r = s.addresses()?;
        Ok(Load {
            pages: r.start & !(page - 1)
                ..r.end.checked_next_multiple_of(page).ok_or(PAST_THE_END)?,
            address: s.address,
            offset: s.offset,
            file_len: s.file_len,
            mem_len: s.mem_len,
            protection: Protection {
                read: s.flags & PF_R != 0,
                write: s.flags & PF_W != 0,
                execute: s.flags & PF_X != 0,
            },
        })
    }
}

/// The initial values of the object's thread variables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tls {
    pub start: u64,
    /// The bytes that are there. The rest is zero.
    pub file_len: u64,
    pub mem_len: u64,
    /// A thread's copy has the same remainder by this as `start` has.
    pub align: u64,
}
