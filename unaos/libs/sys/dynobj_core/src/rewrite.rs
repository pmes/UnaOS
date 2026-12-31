//! What is done to a linked program before it is installed or booted. The results are the same, byte
//! for byte, as those of llvm-objcopy and llvm-nm.
use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};
use core::cmp::Reverse;

use crate::section::{SECTION_LEN, SHT_NOBITS};
use crate::{Error, FileHeader, Headers, Machine, Section, Sections, Segment, StaticSymbol, demangle};

const SEGMENT_LEN: usize = 56;

const PT_TLS: u32 = 7;
const SHT_SYMTAB: u32 = 2;

const TOO_BIG: Error = Error::Malformed("something past the end of the file");

/// A piece of the file that a loader sees, and where it goes.
struct Piece {
    segment: Segment,
    /// The number of the piece it is in, if it is in one, and moves with.
    parent: Option<usize>,
    offset: u64,
}

fn len(n: u64) -> Result<usize, Error> {
    usize::try_from(n).map_err(|_| TOO_BIG)
}

/// The first place from `at` on that is `like` a multiple of `align`.
fn aligned(at: u64, align: u64, like: u64) -> Result<u64, Error> {
    let align = align.max(1);
    let (at, like) = (u128::from(at), u128::from(like % align));
    let align = u128::from(align);
    let place = (at + align - 1).saturating_sub(like) / align * align + like;
    u64::try_from(place).map_err(|_| TOO_BIG)
}

/// Whether `section` is in `segment`. An empty one counts as a byte, so on a border it is in the
/// segment that starts there.
fn is_in(section: &Section, segment: &Segment) -> bool {
    let within = |start: u64, len: u64, at: u64| {
        start <= at && (u128::from(start) + u128::from(len)) >= u128::from(at) + u128::from(section.len.max(1))
    };
    if section.has_contents() {
        return within(segment.offset, segment.file_len, section.offset);
    }
    section.flags & Section::ALLOC != 0
        && (section.flags & Section::TLS != 0) == (segment.kind == PT_TLS)
        && within(segment.address, segment.mem_len, section.address)
}

/// The segment that `section` belongs to: of those it is in, the one that starts first in the file.
fn owner(section: &Section, segments: &[Segment]) -> Option<usize> {
    (0..segments.len()).filter(|&i| is_in(section, &segments[i])).min_by_key(|&i| segments[i].offset)
}

/// The segments, then the file header and the table of segments, each with its new place. A segment
/// moves only if something between two of them is gone.
fn pieces(headers: &Headers<'_>) -> Result<Vec<Piece>, Error> {
    let table = headers.file.table()?;
    let mut all: Vec<Segment> = headers.segments().collect();
    let count = all.len();
    let part = |offset, len, align| Segment {
        kind: 0,
        flags: 0,
        offset,
        address: offset,
        physical: 0,
        file_len: len,
        mem_len: len,
        align,
    };
    all.push(part(0, FileHeader::LEN as u64, 0));
    all.push(part(table.start, table.end - table.start, 8));
    // One that starts at the same place as another holds it if it has the greater alignment.
    let order = |i: usize| (all[i].offset, Reverse(all[i].align), i);
    let holds = |outer: &Segment, inner: &Segment| {
        outer.offset <= inner.offset && inner.offset - outer.offset < outer.file_len
    };
    let parents: Vec<Option<usize>> = (0..all.len())
        .map(|i| {
            let outer = (0..count).filter(|&o| holds(&all[o], &all[i]) && order(o) < order(i));
            outer.min_by_key(|&o| order(o))
        })
        .collect();
    let mut sorted: Vec<usize> = (0..all.len()).collect();
    sorted.sort_by_key(|&i| order(i));
    let mut pieces: Vec<Piece> = all
        .iter()
        .zip(parents)
        .map(|(&segment, parent)| Piece { segment, parent, offset: segment.offset })
        .collect();
    let mut end = 0;
    for i in sorted {
        let Piece { segment, parent, .. } = pieces[i];
        pieces[i].offset = match parent {
            Some(p) => pieces[p].offset + (segment.offset - pieces[p].segment.offset),
            None => aligned(end, segment.align, segment.address)?,
        };
        end = end.max(pieces[i].offset.checked_add(segment.file_len).ok_or(TOO_BIG)?);
    }
    Ok(pieces)
}

/// The names one after the other, and where each one starts. A name that is the end of another has no
/// place of its own.
fn name_table(names: &[&[u8]]) -> (Vec<u8>, Vec<u32>) {
    let mut sorted: Vec<usize> = (0..names.len()).collect();
    // From the last letter to the first, and backwards, so an end comes right after what it ends.
    sorted.sort_by(|&a, &b| names[b].iter().rev().cmp(names[a].iter().rev()));
    let mut table = vec![0];
    let mut places = vec![0; names.len()];
    let mut before: &[u8] = &[];
    for i in sorted {
        if !before.ends_with(names[i]) {
            table.extend_from_slice(names[i]);
            table.push(0);
            before = names[i];
        }
        places[i] = (table.len() - names[i].len() - 1) as u32;
    }
    (table, places)
}

fn put(out: &mut [u8], at: u64, bytes: &[u8]) -> Result<(), Error> {
    let place = out.get_mut(len(at)?..).and_then(|b| b.get_mut(..bytes.len()));
    place.map(|b| b.copy_from_slice(bytes)).ok_or(TOO_BIG)
}

/// The program without everything that it does not need to run: symbols, debug information and notes
/// about its making. What `llvm-objcopy --strip-all` writes.
pub fn strip(file: &[u8]) -> Result<Vec<u8>, Error> {
    let headers = Headers::parse(file)?;
    let sections = Sections::parse(file)?;
    let pieces = pieces(&headers)?;
    let segments: Vec<Segment> = headers.segments().collect();
    let place_of = |i: usize| pieces[i].offset;

    /// A section that stays.
    struct Kept<'a> {
        section: Section,
        number: usize,
        owner: Option<usize>,
        contents: &'a [u8],
    }
    let mut kept = Vec::new();
    for (number, section) in sections.iter().enumerate().skip(1) {
        let owner = owner(&section, &segments);
        let name = sections.name(&section)?;
        if number == sections.names()
            || name.starts_with(b".gnu.warning")
            || name.starts_with(b".gnu_debuglink")
            || owner.is_some()
            || section.flags & Section::ALLOC != 0
        {
            kept.push(Kept { section, number, owner, contents: sections.contents(&section)? });
        }
    }

    let names: Vec<&[u8]> =
        kept.iter().map(|k| sections.name(&k.section)).collect::<Result<_, _>>()?;
    let (name_table, name_places) = name_table(&names);
    let numbers: Vec<usize> = kept.iter().map(|k| k.number).collect();
    let new_number = |old: usize| numbers.iter().position(|&n| n == old).map_or(0, |at| at as u32 + 1);

    // Sections in a segment stay where they are in it. The others follow, in their old order.
    let mut end = 0;
    for piece in &pieces {
        end = end.max(piece.offset + piece.segment.file_len);
    }
    let mut outside = Vec::new();
    for (i, k) in kept.iter_mut().enumerate() {
        if k.number == sections.names() {
            k.contents = &name_table;
            k.section.len = name_table.len() as u64;
        }
        k.section.name = name_places[i];
        let link = sections.get(k.section.link as usize);
        k.section.link = match link {
            Some(l) if l.kind != SHT_SYMTAB => new_number(k.section.link as usize),
            _ => 0,
        };
        match k.owner {
            Some(o) => {
                let old = segments[o].offset;
                k.section.offset = place_of(o).wrapping_add(k.section.offset.wrapping_sub(old));
            }
            None => outside.push(i),
        }
    }
    outside.sort_by_key(|&i| kept[i].section.offset);
    for i in outside {
        let section = &mut kept[i].section;
        section.offset = aligned(end, section.align, 0)?;
        end = section.offset;
        if section.has_contents() {
            end = end.checked_add(section.len).ok_or(TOO_BIG)?;
        }
    }
    let table = aligned(end, 8, 0)?;

    let mut out = vec![0; len(table)?.checked_add((kept.len() + 1) * SECTION_LEN).ok_or(TOO_BIG)?];
    for (i, segment) in segments.iter().enumerate() {
        let from = file.get(len(segment.offset)?..).and_then(|b| b.get(..len(segment.file_len).ok()?));
        put(&mut out, place_of(i), from.ok_or(TOO_BIG)?)?;
    }
    let segment_table = place_of(segments.len() + 1);
    let mut head = *file.first_chunk::<{ FileHeader::LEN }>().ok_or(Error::NotElf)?;
    head[9..16].fill(0);
    head[32..40].copy_from_slice(&segment_table.to_le_bytes());
    head[40..48].copy_from_slice(&table.to_le_bytes());
    head[60..62].copy_from_slice(&(kept.len() as u16 + 1).to_le_bytes());
    head[62..64].copy_from_slice(&(new_number(sections.names()) as u16).to_le_bytes());
    put(&mut out, 0, &head)?;
    let from = len(headers.file.table()?.start)?;
    for i in 0..segments.len() {
        let old = from + i * SEGMENT_LEN;
        let old = file.get(old..old + SEGMENT_LEN).ok_or(TOO_BIG)?;
        let at = segment_table + (i * SEGMENT_LEN) as u64;
        put(&mut out, at, old)?;
        put(&mut out, at + 8, &place_of(i).to_le_bytes())?;
    }
    for (i, Kept { section: s, contents, .. }) in kept.iter().enumerate() {
        put(&mut out, s.offset, contents)?;
        let at = table + ((i + 1) * SECTION_LEN) as u64;
        let long = [s.flags, s.address, s.offset, s.len];
        put(&mut out, at, &s.name.to_le_bytes())?;
        put(&mut out, at + 4, &s.kind.to_le_bytes())?;
        for (n, value) in long.iter().enumerate() {
            put(&mut out, at + 8 + 8 * n as u64, &value.to_le_bytes())?;
        }
        put(&mut out, at + 40, &s.link.to_le_bytes())?;
        put(&mut out, at + 44, &s.info.to_le_bytes())?;
        put(&mut out, at + 48, &s.align.to_le_bytes())?;
        put(&mut out, at + 56, &s.entry_len.to_le_bytes())?;
    }
    Ok(out)
}

/// The memory of the program as it is before it runs, from its first byte to its last that is not
/// zero from the start: what a machine boots that knows nothing of ELF. With `only`, of this section
/// alone. What `llvm-objcopy -O binary` writes, with `--only-section`.
pub fn flat(file: &[u8], only: Option<&[u8]>) -> Result<Vec<u8>, Error> {
    let segments: Vec<Segment> = Headers::parse(file)?.segments().collect();
    let sections = Sections::parse(file)?;
    let mut wanted = Vec::new();
    for section in sections.iter() {
        if section.flags & Section::ALLOC == 0 || !section.has_contents() || section.len == 0 {
            continue;
        }
        if only.is_some_and(|name| sections.name(&section) != Ok(name)) {
            continue;
        }
        let address = match owner(&section, &segments) {
            Some(o) => {
                segments[o].physical.checked_add(section.offset - segments[o].offset).ok_or(TOO_BIG)?
            }
            None => section.address,
        };
        wanted.push((address, sections.contents(&section)?));
    }
    let start = wanted.iter().map(|w| w.0).min().unwrap_or(0);
    let mut end = 0;
    for (address, contents) in &wanted {
        end = end.max(len(address - start)?.checked_add(contents.len()).ok_or(TOO_BIG)?);
    }
    // A program that is in two far places has no flat form that anybody wants.
    if end / 64 > file.len() {
        return Err(Error::Malformed("its memory is far more than its file"));
    }
    let mut out = vec![0; end];
    for (address, contents) in wanted {
        put(&mut out, address - start, contents)?;
    }
    Ok(out)
}

/// One line for each symbol that the program defines, by address: the address, a letter for what it
/// is and the name as it is in the source. What `llvm-nm -n -C --defined-only` writes.
pub fn symbols(file: &[u8]) -> Result<String, Error> {
    let machine = FileHeader::parse(file)?.machine;
    let sections = Sections::parse(file)?;
    let marks: &[&[u8]] = if machine == Machine::Aarch64 { &[b"$d", b"$x"] } else { &[] };
    let mut found = Vec::new();
    for symbol in sections.symbols()? {
        let symbol = symbol?;
        let of_the_file = matches!(symbol.kind, StaticSymbol::SECTION | StaticSymbol::FILE);
        if symbol.is_defined() && !of_the_file && !marks.iter().any(|m| symbol.name.starts_with(m)) {
            found.push(symbol);
        }
    }
    found.sort_by_key(|s| (s.value, s.name, s.len));
    let mut out = String::new();
    for symbol in found {
        let letter = letter(&symbol, &sections);
        out.push_str(&format!("{:016x} {letter} ", symbol.value));
        match core::str::from_utf8(symbol.name) {
            Ok(name) => out.push_str(&demangle(name)),
            Err(_) => return Err(Error::Malformed("the name of a symbol")),
        }
        out.push('\n');
    }
    Ok(out)
}

fn letter(symbol: &StaticSymbol<'_>, sections: &Sections<'_>) -> char {
    if symbol.kind == StaticSymbol::INDIRECT_FUNCTION {
        return 'i';
    }
    if symbol.binding == StaticSymbol::WEAK {
        return if symbol.kind == StaticSymbol::OBJECT { 'V' } else { 'W' };
    }
    let letter = if symbol.is_absolute() {
        'a'
    } else {
        match symbol.section().and_then(|n| sections.get(n)) {
            None => '?',
            Some(s) if s.flags & Section::EXECUTE != 0 => 't',
            Some(s) if s.kind == SHT_NOBITS => 'b',
            Some(s) if s.flags & Section::ALLOC == 0 => {
                match sections.name(&s) {
                    Ok(name) if name.starts_with(b".debug") => 'N',
                    Ok(_) if s.flags & Section::WRITE == 0 => 'n',
                    _ => '?',
                }
            }
            Some(s) if s.flags & Section::WRITE != 0 => 'd',
            Some(_) => 'r',
        }
    };
    if symbol.binding == StaticSymbol::LOCAL { letter } else { letter.to_ascii_uppercase() }
}
