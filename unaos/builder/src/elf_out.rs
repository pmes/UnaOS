// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFELFOUT (LEDGER SR2187): what the build made of a linked program with three LLVM tools, made here and byte for byte
// the same (LLVM 23.1.4): `llvm-objcopy --strip-all`, `llvm-nm -n -C --defined-only`, and `llvm-objcopy -O binary
// --only-section=<one>`. The reading is elf_core's, the names are demangle_core's.

use demangle_core::{Limits, demangle};
use elf_core::sections::*;

type Res<T> = Result<T, String>;

/// Room for a symbol's name: more than four times what the largest of a real program takes (measured over the 17 ring-3
/// programs and the toolchain's archives; the figures are in SR2187). A name past it is written as it stands.
const NAME: Limits = Limits { depth: 500, steps: 1 << 14 };
const NAME_BYTES: usize = 64 << 10;

/// The first place from `at` on that is `like` modulo `align`.
fn next(at: u64, align: u64, like: u64) -> Option<u64> {
    let align = align.max(1);
    let gap = (like % align + align - at % align) % align;
    at.checked_add(gap)
}

/// Where a segment or a header table lies, and what it lies in.
struct Piece {
    old: u64,
    size: u64,
    align: u64,
    vaddr: u64,
    /// The piece it is a part of (an index): it moves with that one.
    parent: Option<usize>,
    new: u64,
}

/// The image without its symbols and whatever else is not loaded, laid out as `llvm-objcopy --strip-all` lays it: every
/// segment keeps its bytes, the sections of a segment move with it, the names are written anew.
pub fn strip(file: &[u8]) -> Res<Vec<u8>> {
    let im = Image::read(file).map_err(|b| b.to_string())?;
    let far = || "a size past the end of numbers".to_string();
    let old_ph = u64::from_le_bytes(file[32..40].try_into().unwrap());
    let segments: Vec<Segment> = im.segments().collect();
    // The segments, then the ELF header and the program headers, which are laid out like them.
    let mut pieces: Vec<Piece> = segments.iter().map(|s| Piece { old: s.offset, size: s.data.len() as u64, align: s.align, vaddr: s.vaddr, parent: None, new: 0 }).collect();
    pieces.push(Piece { old: 0, size: 64, align: 1, vaddr: 0, parent: None, new: 0 });
    pieces.push(Piece { old: old_ph, size: 56 * segments.len() as u64, align: 8, vaddr: 0, parent: None, new: 0 });
    for c in 0..pieces.len() {
        let holds = |p: &usize| *p != c && (pieces[*p].old, *p) < (pieces[c].old, c) && pieces[*p].old + pieces[*p].size > pieces[c].old;
        pieces[c].parent = (0..segments.len()).filter(holds).min_by_key(|&p| (pieces[p].old, p));
    }
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    order.sort_by_key(|&i| (pieces[i].old, i));
    let mut end = 0;
    for i in order {
        let p = &pieces[i];
        let at = match p.parent {
            Some(q) => pieces[q].new + (p.old - pieces[q].old),
            None => next(end, p.align, p.vaddr).ok_or_else(far)?,
        };
        end = end.max(at.checked_add(p.size).ok_or_else(far)?);
        pieces[i].new = at;
    }

    // Which sections stay, and the segment each lies in: the one that begins first.
    let within = |s: &Section| {
        let size = s.size.max(1);
        let holds = |i: &usize| {
            let g = &segments[*i];
            if s.kind == SHT_NOBITS {
                s.flags & SHF_ALLOC != 0 && (s.flags & SHF_TLS != 0) == (g.kind == PT_TLS) && g.vaddr <= s.addr && g.vaddr + g.memsz >= s.addr.saturating_add(size)
            } else {
                g.offset <= s.offset && g.offset + g.data.len() as u64 >= s.offset.saturating_add(size)
            }
        };
        (0..segments.len()).filter(holds).min_by_key(|&i| (segments[i].offset, i))
    };
    let stays = |i: usize, s: &Section| i > 0 && (s.flags & SHF_ALLOC != 0 || i == im.name_table());
    let all: Vec<Section> = im.sections().collect();
    let kept: Vec<usize> = (0..all.len()).filter(|&i| stays(i, &all[i])).collect();
    let (names, at_name) = name_table(&kept.iter().map(|&i| all[i].name).collect::<Vec<_>>());
    let size = |i: usize| if i == im.name_table() { names.len() as u64 } else { all[i].size };
    let mut at = vec![0u64; all.len()];
    let mut loose = Vec::new();
    for &i in &kept {
        match within(&all[i]) {
            // A NOBITS section may stand before its segment's bytes; its offset is only said, never read.
            Some(g) => at[i] = pieces[g].new.wrapping_add(all[i].offset.wrapping_sub(segments[g].offset)),
            None => loose.push(i),
        }
    }
    loose.sort_by_key(|&i| all[i].offset);
    for i in loose {
        at[i] = next(end, all[i].align, 0).ok_or_else(far)?;
        end = if all[i].kind == SHT_NOBITS { at[i] } else { at[i].checked_add(size(i)).ok_or_else(far)? };
    }
    let table = next(end, 8, 0).ok_or_else(far)?;

    let total = table + 64 * (kept.len() as u64 + 1);
    let mut out = vec![0u8; usize::try_from(total).map_err(|_| far())?];
    let put = |out: &mut Vec<u8>, at: u64, b: &[u8]| out[at as usize..][..b.len()].copy_from_slice(b);
    for (i, g) in segments.iter().enumerate() {
        put(&mut out, pieces[i].new, g.data);
    }
    // What a dropped section left inside a segment is not kept.
    for s in all.iter().enumerate().filter(|(i, s)| *i > 0 && !stays(*i, s)).map(|(_, s)| s) {
        if let (Some(g), false) = (within(s), s.data.is_empty()) {
            let from = pieces[g].new + (s.offset - segments[g].offset);
            out[from as usize..][..s.data.len()].fill(0);
        }
    }
    let ph = pieces[segments.len() + 1].new;
    put(&mut out, 0, &file[..64]);
    put(&mut out, 32, &ph.to_le_bytes());
    put(&mut out, 40, &table.to_le_bytes());
    put(&mut out, 60, &(kept.len() as u16 + 1).to_le_bytes());
    let new_index = |old: usize| kept.iter().position(|&k| k == old).map(|p| p + 1);
    put(&mut out, 62, &(new_index(im.name_table()).unwrap() as u16).to_le_bytes());
    for (i, g) in segments.iter().enumerate() {
        let h = ph + 56 * i as u64;
        for (o, v) in [(8, pieces[i].new), (16, g.vaddr), (24, g.paddr), (32, g.data.len() as u64), (40, g.memsz), (48, g.align)] {
            put(&mut out, h + o, &v.to_le_bytes());
        }
        put(&mut out, h, &g.kind.to_le_bytes());
        put(&mut out, h + 4, &g.flags.to_le_bytes());
    }
    for (k, &i) in kept.iter().enumerate() {
        let (s, h) = (&all[i], table + 64 * (k as u64 + 1));
        // A link or an index into a table that goes would point at nothing.
        let link = match s.link as usize {
            0 => 0,
            l => new_index(l).ok_or_else(|| format!("section {} names a section that is stripped", String::from_utf8_lossy(s.name)))?,
        };
        if s.info != 0 {
            return Err(format!("section {} carries an index (sh_info), which this strip does not follow", String::from_utf8_lossy(s.name)));
        }
        if s.kind != SHT_NOBITS {
            put(&mut out, at[i], if i == im.name_table() { &names } else { s.data });
        }
        put(&mut out, h, &at_name[k].to_le_bytes());
        put(&mut out, h + 4, &s.kind.to_le_bytes());
        put(&mut out, h + 40, &(link as u32).to_le_bytes());
        for (o, v) in [(8, s.flags), (16, s.addr), (24, at[i]), (32, size(i)), (48, s.align), (56, s.entsize)] {
            put(&mut out, h + o, &v.to_le_bytes());
        }
    }
    Ok(out)
}

/// A string table of these names and the place of each: a name that ends another shares its bytes. The order is LLVM's, by
/// the names read backwards, the last first.
fn name_table(names: &[&[u8]]) -> (Vec<u8>, Vec<u32>) {
    let mut order: Vec<usize> = (0..names.len()).collect();
    order.sort_by(|&a, &b| names[b].iter().rev().cmp(names[a].iter().rev()));
    let (mut table, mut at, mut last) = (vec![0u8], vec![0u32; names.len()], &b""[..]);
    for i in order {
        let s = names[i];
        if last.ends_with(s) {
            at[i] = (table.len() - s.len() - 1) as u32;
        } else {
            at[i] = table.len() as u32;
            table.extend_from_slice(s);
            table.push(0);
            last = s;
        }
    }
    (table, at)
}

/// What `llvm-nm` calls a symbol: the letter of the section it stands in, a capital for all to see.
fn letter(s: &Symbol, im: &Image) -> char {
    if s.bind == STB_WEAK {
        return if s.kind == STT_OBJECT { 'V' } else { 'W' };
    }
    let c = match s.section {
        SHN_ABS => 'a',
        SHN_COMMON => return 'C',
        i => match im.section(i as usize) {
            Some(t) if t.flags & SHF_EXECINSTR != 0 => 't',
            Some(t) if t.kind == SHT_NOBITS => 'b',
            Some(t) if t.flags & SHF_ALLOC != 0 => if t.flags & SHF_WRITE != 0 { 'd' } else { 'r' },
            Some(t) if t.name.starts_with(b".debug") => 'N',
            Some(t) if t.flags & SHF_WRITE == 0 => 'n',
            _ => '?',
        },
    };
    if s.bind == STB_LOCAL { c } else { c.to_ascii_uppercase() }
}

/// Every defined symbol by address, one `address letter name` to a line. Refuses an image that has none.
pub fn symbols(file: &[u8]) -> Res<String> {
    let im = Image::read(file).map_err(|b| b.to_string())?;
    let table = im.symbols().map_err(|b| b.to_string())?.ok_or("no symbol table")?;
    let mut all = Vec::with_capacity(table.len());
    for s in table.iter().skip(1) {
        let s = s.map_err(|b| b.to_string())?;
        if s.section != SHN_UNDEF && s.kind != STT_SECTION && s.kind != STT_FILE {
            all.push(s);
        }
    }
    all.sort_by_key(|s| (s.value, s.name, s.size));
    let (mut out, mut buf) = (String::new(), vec![0u8; NAME_BYTES]);
    for s in &all {
        let name = match demangle(s.name, NAME, &mut buf) {
            Some(n) => n.text.into(),
            None => String::from_utf8_lossy(s.name),
        };
        out += &format!("{:016x} {} {name}\n", s.value, letter(s, &im));
    }
    Ok(out)
}

/// The bytes of one section and nothing else.
pub fn only(file: &[u8], section: &str) -> Res<Vec<u8>> {
    let im = Image::read(file).map_err(|b| b.to_string())?;
    im.named(section.as_bytes()).map(|s| s.data.to_vec()).ok_or(format!("no section {section}"))
}

#[cfg(test)]
#[path = "elf_out_tests.rs"]
pub(crate) mod tests;
