//! The dynamic section: symbols, relocations and functions to run.
use core::fmt;
use core::ops::Range;

use crate::{Error, Machine, Memory, Plan, u16_at, u32_at, u64_at};

const DT_NEEDED: u64 = 1;
const DT_PLTRELSZ: u64 = 2;
const DT_HASH: u64 = 4;
const DT_STRTAB: u64 = 5;
const DT_SYMTAB: u64 = 6;
const DT_RELA: u64 = 7;
const DT_RELASZ: u64 = 8;
const DT_RELAENT: u64 = 9;
const DT_STRSZ: u64 = 10;
const DT_SYMENT: u64 = 11;
const DT_INIT: u64 = 12;
const DT_FINI: u64 = 13;
const DT_REL: u64 = 17;
const DT_PLTREL: u64 = 20;
const DT_TEXTREL: u64 = 22;
const DT_JMPREL: u64 = 23;
const DT_INIT_ARRAY: u64 = 25;
const DT_FINI_ARRAY: u64 = 26;
const DT_INIT_ARRAYSZ: u64 = 27;
const DT_FINI_ARRAYSZ: u64 = 28;
const DT_FLAGS: u64 = 30;
const DT_RELRSZ: u64 = 35;
const DT_RELR: u64 = 36;
const DT_RELRENT: u64 = 37;
const DT_GNU_HASH: u64 = 0x6fff_fef5;

const DF_TEXTREL: u64 = 4;
const DF_STATIC_TLS: u64 = 16;

const SYMBOL_LEN: usize = 24;
const RELA_LEN: usize = 24;

const SHN_UNDEF: u16 = 0;
const SHN_ABS: u16 = 0xfff1;
const STB_GLOBAL: u8 = 1;
const STB_WEAK: u8 = 2;
const STB_GNU_UNIQUE: u8 = 10;
const STT_TLS: u8 = 6;
const STT_GNU_IFUNC: u8 = 10;

const NAMES: Error = Error::Malformed("the table of names");

fn bytes<const N: usize>(m: &impl Memory, at: u64) -> Result<[u8; N], Error> {
    let mut b = [0; N];
    if m.read(at, &mut b) { Ok(b) } else { Err(Error::Memory(at)) }
}

fn word(m: &impl Memory, at: u64) -> Result<u64, Error> {
    bytes(m, at).map(u64::from_le_bytes)
}

fn half(m: &impl Memory, at: u64) -> Result<u32, Error> {
    bytes(m, at).map(u32::from_le_bytes)
}

fn put(m: &mut impl Memory, at: u64, value: u64) -> Result<(), Error> {
    if m.write(at, &value.to_le_bytes()) { Ok(()) } else { Err(m.write_error(at)) }
}

/// Entry `i` of a table. A sum that wraps names memory the object does not have.
fn entry(table: u64, i: impl Into<u64>, size: u64) -> u64 {
    table.wrapping_add(i.into().wrapping_mul(size))
}

/// Tags and values, without the one that ends them.
fn entries<M: Memory>(
    m: &M,
    section: Range<u64>,
) -> impl Iterator<Item = Result<(u64, u64), Error>> + use<'_, M> {
    section
        .step_by(16)
        .map(move |at| Ok((word(m, at)?, word(m, entry(at, 1u32, 8))?)))
        .take_while(|e| !matches!(e, Ok((0, _))))
}

/// The hash of a name in a `DT_GNU_HASH` table.
pub fn gnu_hash(name: &[u8]) -> u32 {
    name.iter().fold(5381, |h: u32, &c| h.wrapping_mul(33).wrapping_add(c.into()))
}

/// The hash of a name in a `DT_HASH` table.
pub fn elf_hash(name: &[u8]) -> u32 {
    name.iter().fold(0, |h: u32, &c| {
        let h = (h << 4).wrapping_add(c.into());
        let top = h & 0xf000_0000;
        (h ^ (top >> 24)) & !top
    })
}

/// A name in the object's table of strings.
#[derive(Debug)]
pub struct Name<'m, M> {
    memory: &'m M,
    at: u64,
    end: u64,
}

impl<M: Memory> Name<'_, M> {
    /// Its bytes. A name that runs out of the table ends there.
    pub fn bytes(&self) -> impl Iterator<Item = u8> {
        (self.at..self.end).map_while(|at| {
            let mut b = [0];
            (self.memory.read(at, &mut b) && b[0] != 0).then_some(b[0])
        })
    }

    pub fn is(&self, name: &[u8]) -> bool {
        self.bytes().eq(name.iter().copied())
    }
}

impl<M: Memory> fmt::Display for Name<'_, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.bytes().try_for_each(|b| write!(f, "{}", b.escape_ascii()))
    }
}

/// One entry of the symbol table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Symbol {
    name: u32,
    info: u8,
    section: u16,
    pub value: u64,
    pub len: u64,
}

impl Symbol {
    fn parse(b: &[u8; SYMBOL_LEN]) -> Option<Symbol> {
        Some(Symbol {
            name: u32_at(b, 0)?,
            info: b[4],
            section: u16_at(b, 6)?,
            value: u64_at(b, 8)?,
            len: u64_at(b, 16)?,
        })
    }

    pub fn is_defined(&self) -> bool {
        self.section != SHN_UNDEF
    }

    fn is_weak(&self) -> bool {
        self.info >> 4 == STB_WEAK
    }

    /// Others may use it.
    fn is_offered(&self) -> bool {
        self.is_defined() && matches!(self.info >> 4, STB_GLOBAL | STB_WEAK | STB_GNU_UNIQUE)
    }

    /// Where a function or a variable is once the object is loaded. A thread variable is in no one
    /// place, and an indirect function is found by running it.
    pub fn address(&self, bias: u64) -> Result<u64, Error> {
        match (self.info & 15, self.section) {
            (STT_TLS, _) => Err(Error::Malformed("a thread variable where a place is wanted")),
            (STT_GNU_IFUNC, _) => Err(Error::IndirectFunction),
            (_, SHN_ABS) => Ok(self.value),
            _ => Ok(self.value.wrapping_add(bias)),
        }
    }
}

/// What a loader puts into an object from outside of it.
pub trait Outside {
    /// The address of a symbol the object itself does not define.
    fn symbol<M: Memory>(&mut self, name: Name<'_, M>) -> Option<u64>;

    /// What `__tls_get_addr` is to be given as this object's module.
    fn tls_module(&mut self) -> Option<u64> {
        None
    }

    /// The two words of a TLS descriptor for this object's thread variable at `offset`: a function
    /// with the calling convention of descriptors, and what it finds in the second word.
    fn tls_descriptor(&mut self, _offset: u64) -> Option<[u64; 2]> {
        None
    }
}

/// How many relocations there were.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Relocated {
    pub relative: u64,
    pub symbol: u64,
    pub tls: u64,
}

/// One entry of a table of relocations.
struct Rela {
    place: u64,
    symbol: u32,
    kind: u32,
    addend: u64,
}

enum Kind {
    None,
    /// The bias and the addend.
    Relative,
    /// The symbol, and the addend if `true`.
    Symbol(bool),
    TlsModule,
    TlsOffset,
    TlsDescriptor,
}

impl Rela {
    fn kind(&self, machine: Machine) -> Result<Kind, Error> {
        Ok(match (machine, self.kind) {
            (_, 0) => Kind::None,
            // R_X86_64_64, GLOB_DAT, JUMP_SLOT, RELATIVE, DTPMOD64, DTPOFF64, TLSDESC.
            (Machine::X86_64, 1) => Kind::Symbol(true),
            (Machine::X86_64, 6 | 7) => Kind::Symbol(false),
            (Machine::X86_64, 8) if self.symbol == 0 => Kind::Relative,
            (Machine::X86_64, 16) => Kind::TlsModule,
            (Machine::X86_64, 17) => Kind::TlsOffset,
            (Machine::X86_64, 36) => Kind::TlsDescriptor,
            // TPOFF64 and IRELATIVE.
            (Machine::X86_64, 18) => return Err(Error::InitialExecTls),
            (Machine::X86_64, 37) => return Err(Error::IndirectFunction),
            // R_AARCH64_ABS64, GLOB_DAT, JUMP_SLOT, RELATIVE, TLS_DTPMOD, TLS_DTPREL, TLSDESC.
            (Machine::Aarch64, 257 | 1025 | 1026) => Kind::Symbol(true),
            (Machine::Aarch64, 1027) if self.symbol == 0 => Kind::Relative,
            (Machine::Aarch64, 1028) => Kind::TlsModule,
            (Machine::Aarch64, 1029) => Kind::TlsOffset,
            (Machine::Aarch64, 1031) => Kind::TlsDescriptor,
            // TLS_TPREL and IRELATIVE.
            (Machine::Aarch64, 1030) => return Err(Error::InitialExecTls),
            (Machine::Aarch64, 1032) => return Err(Error::IndirectFunction),
            (Machine::X86_64, 8) | (Machine::Aarch64, 1027) => {
                return Err(Error::RelativeSymbol(self.symbol));
            }
            (_, other) => return Err(Error::Relocation(other)),
        })
    }
}

/// The dynamic section of a loaded object.
#[derive(Clone, Debug)]
pub struct Dynamic {
    machine: Machine,
    section: Range<u64>,
    strings: Range<u64>,
    symbols: u64,
    /// The most symbols the file has room for.
    most_symbols: u64,
    gnu_hash: Option<u64>,
    hash: Option<u64>,
    /// `DT_RELA` and `DT_JMPREL`.
    rela: [Range<u64>; 2],
    relr: Range<u64>,
    init: Option<u64>,
    init_array: Range<u64>,
    fini: Option<u64>,
    fini_array: Range<u64>,
}

impl Dynamic {
    pub fn parse(plan: &Plan<'_>, m: &impl Memory) -> Result<Dynamic, Error> {
        let section = plan.dynamic.clone().ok_or(Error::NotDynamic)?;
        // Every table comes from the file, so none is longer than that.
        let table = |(start, len): (Option<u64>, u64), entry: u64| {
            let Some(start) = start.filter(|_| len != 0) else {
                return if len == 0 { Ok(0..0) } else { Err(Error::Malformed("a table nowhere")) };
            };
            let r = start.checked_add(len).map(|end| start..end).filter(|r| plan.is_in_file(r));
            match r {
                Some(r) if len % entry == 0 => Ok(r),
                _ => Err(Error::Malformed("a table that is not in the file")),
            }
        };
        let mut d = Dynamic {
            machine: plan.headers().file.machine,
            section,
            strings: 0..0,
            symbols: 0,
            most_symbols: 0,
            gnu_hash: None,
            hash: None,
            rela: [0..0, 0..0],
            relr: 0..0,
            init: None,
            init_array: 0..0,
            fini: None,
            fini_array: 0..0,
        };
        let (mut strings, mut rela, mut jmprel, mut relr) =
            ((None, 0), (None, 0), (None, 0), (None, 0));
        let (mut init, mut fini) = ((None, 0), (None, 0));
        for e in entries(m, d.section.clone()) {
            let (tag, value) = e?;
            match tag {
                DT_STRTAB => strings.0 = Some(value),
                DT_STRSZ => strings.1 = value,
                DT_SYMTAB => d.symbols = value,
                DT_GNU_HASH => d.gnu_hash = Some(value),
                DT_HASH => d.hash = Some(value),
                DT_RELA => rela.0 = Some(value),
                DT_RELASZ => rela.1 = value,
                DT_JMPREL => jmprel.0 = Some(value),
                DT_PLTRELSZ => jmprel.1 = value,
                DT_RELR => relr.0 = Some(value),
                DT_RELRSZ => relr.1 = value,
                DT_INIT if value != 0 => d.init = Some(value),
                DT_FINI if value != 0 => d.fini = Some(value),
                DT_INIT_ARRAY => init.0 = Some(value),
                DT_INIT_ARRAYSZ => init.1 = value,
                DT_FINI_ARRAY => fini.0 = Some(value),
                DT_FINI_ARRAYSZ => fini.1 = value,
                DT_TEXTREL => return Err(Error::RelocatedCode),
                DT_FLAGS if value & DF_TEXTREL != 0 => return Err(Error::RelocatedCode),
                DT_FLAGS if value & DF_STATIC_TLS != 0 => return Err(Error::InitialExecTls),
                DT_REL => return Err(Error::Malformed("relocations without addends")),
                DT_PLTREL if value != DT_RELA => {
                    return Err(Error::Malformed("relocations without addends"));
                }
                DT_SYMENT if value != SYMBOL_LEN as u64 => {
                    return Err(Error::Malformed("the size of a symbol"));
                }
                DT_RELAENT if value != RELA_LEN as u64 => {
                    return Err(Error::Malformed("the size of a relocation"));
                }
                DT_RELRENT if value != 8 => {
                    return Err(Error::Malformed("the size of a relocation"));
                }
                _ => {}
            }
        }
        d.most_symbols = plan.file_len_from(d.symbols) / SYMBOL_LEN as u64;
        d.strings = table(strings, 1)?;
        d.rela = [table(rela, RELA_LEN as u64)?, table(jmprel, RELA_LEN as u64)?];
        d.relr = table(relr, 8)?;
        d.init_array = table(init, 8)?;
        d.fini_array = table(fini, 8)?;
        Ok(d)
    }

    fn string<'m, M: Memory>(&self, m: &'m M, offset: u64) -> Name<'m, M> {
        Name { memory: m, at: self.strings.start.saturating_add(offset), end: self.strings.end }
    }

    /// The libraries that must be loaded with it.
    pub fn needed<'m, M: Memory>(&'m self, m: &'m M) -> impl Iterator<Item = Name<'m, M>> {
        let names = entries(m, self.section.clone())
            .filter_map(Result::ok)
            .filter(|&(tag, _)| tag == DT_NEEDED);
        names.map(move |(_, offset)| self.string(m, offset))
    }

    fn symbol(&self, m: &impl Memory, i: u32) -> Result<Symbol, Error> {
        let at = entry(self.symbols, i, SYMBOL_LEN as u64);
        if u64::from(i) >= self.most_symbols {
            return Err(Error::Memory(at));
        }
        Symbol::parse(&bytes(m, at)?).ok_or(Error::Memory(at))
    }

    /// The name of the symbol of this number, as in [`Error::Undefined`].
    pub fn name<'m, M: Memory>(&self, m: &'m M, symbol: u32) -> Result<Name<'m, M>, Error> {
        Ok(self.string(m, self.symbol(m, symbol)?.name.into()))
    }

    /// The symbol of this name that the object offers to others.
    pub fn lookup(&self, m: &impl Memory, name: &[u8]) -> Result<Option<Symbol>, Error> {
        match (self.gnu_hash, self.hash) {
            (Some(table), _) => self.lookup_gnu(m, table, name),
            (None, Some(table)) => self.lookup_sysv(m, table, name),
            (None, None) => Err(Error::Malformed("no table of names")),
        }
    }

    fn wanted(&self, m: &impl Memory, i: u32, name: &[u8]) -> Result<Option<Symbol>, Error> {
        let s = self.symbol(m, i)?;
        Ok(Some(s).filter(|s| s.is_offered() && self.string(m, s.name.into()).is(name)))
    }

    fn lookup_gnu(&self, m: &impl Memory, t: u64, name: &[u8]) -> Result<Option<Symbol>, Error> {
        let hash = gnu_hash(name);
        let (buckets, first) = (half(m, t)?, half(m, entry(t, 1u32, 4))?);
        let (bloom, shift) = (half(m, entry(t, 2u32, 4))?, half(m, entry(t, 3u32, 4))?);
        if buckets == 0 || bloom == 0 {
            return Err(NAMES);
        }
        let filter = entry(t, 2u32, 8);
        let bits = word(m, entry(filter, hash / 64 % bloom, 8))?;
        let second = hash.checked_shr(shift).unwrap_or(0);
        if (bits >> (hash % 64)) & (bits >> (second % 64)) & 1 == 0 {
            return Ok(None);
        }
        let bucket = entry(filter, bloom, 8);
        let chain = entry(bucket, buckets, 4);
        let start = half(m, entry(bucket, hash % buckets, 4))?;
        if start < first {
            return Ok(None);
        }
        for i in (start..=u32::MAX).take(self.most_symbols as usize) {
            let h = half(m, entry(chain, i - first, 4))?;
            if h | 1 == hash | 1
                && let Some(s) = self.wanted(m, i, name)?
            {
                return Ok(Some(s));
            }
            if h & 1 != 0 {
                return Ok(None);
            }
        }
        Err(NAMES)
    }

    fn lookup_sysv(&self, m: &impl Memory, t: u64, name: &[u8]) -> Result<Option<Symbol>, Error> {
        let buckets = half(m, t)?;
        if buckets == 0 {
            return Err(NAMES);
        }
        let bucket = entry(t, 2u32, 4);
        let chain = entry(bucket, buckets, 4);
        let mut i = half(m, entry(bucket, elf_hash(name) % buckets, 4))?;
        // A chain that is longer than all there is goes in a circle.
        for _ in 0..self.most_symbols {
            if i == 0 {
                return Ok(None);
            }
            if let Some(s) = self.wanted(m, i, name)? {
                return Ok(Some(s));
            }
            i = half(m, entry(chain, i, 4))?;
        }
        Err(NAMES)
    }

    fn relas(&self, m: &impl Memory, at: u64) -> Result<Rela, Error> {
        let b: [u8; RELA_LEN] = bytes(m, at)?;
        let read = || {
            let info = u64_at(&b, 8)?;
            let (symbol, kind) = ((info >> 32) as u32, info as u32);
            Some(Rela { place: u64_at(&b, 0)?, symbol, kind, addend: u64_at(&b, 16)? })
        };
        read().ok_or(Error::Memory(at))
    }

    fn rela_places(&self) -> impl Iterator<Item = u64> + use<> {
        self.rela.clone().into_iter().flat_map(|t| t.step_by(RELA_LEN))
    }

    /// Applies every relocation, for an object that is `bias` away from the addresses in its file.
    pub fn relocate(
        &self,
        m: &mut impl Memory,
        bias: u64,
        outside: &mut impl Outside,
    ) -> Result<Relocated, Error> {
        let mut done = Relocated { relative: self.relocate_relr(m, bias)?, ..Default::default() };
        for at in self.rela_places() {
            let r = self.relas(m, at)?;
            match r.kind(self.machine)? {
                Kind::None => {}
                Kind::Relative => {
                    put(m, r.place, bias.wrapping_add(r.addend))?;
                    done.relative += 1;
                }
                Kind::Symbol(add) => {
                    let value = self.resolve(m, bias, r.symbol, outside)?;
                    put(m, r.place, value.wrapping_add(if add { r.addend } else { 0 }))?;
                    done.symbol += 1;
                }
                Kind::TlsModule => {
                    self.tls_offset(m, r.symbol)?;
                    put(m, r.place, outside.tls_module().ok_or(Error::NoTls)?)?;
                    done.tls += 1;
                }
                Kind::TlsOffset => {
                    put(m, r.place, self.tls_offset(m, r.symbol)?.wrapping_add(r.addend))?;
                    done.tls += 1;
                }
                Kind::TlsDescriptor => {
                    let offset = self.tls_offset(m, r.symbol)?.wrapping_add(r.addend);
                    let [f, arg] = outside.tls_descriptor(offset).ok_or(Error::NoTls)?;
                    put(m, r.place, f)?;
                    put(m, r.place.wrapping_add(8), arg)?;
                    done.tls += 1;
                }
            }
        }
        Ok(done)
    }

    /// Applies relative relocations and refuses all others.
    pub fn relocate_relative(&self, m: &mut impl Memory, bias: u64) -> Result<Relocated, Error> {
        let mut relative = self.relocate_relr(m, bias)?;
        for at in self.rela_places() {
            let r = self.relas(m, at)?;
            match r.kind(self.machine) {
                Ok(Kind::None) => {}
                Ok(Kind::Relative) => {
                    put(m, r.place, bias.wrapping_add(r.addend))?;
                    relative += 1;
                }
                Err(e @ Error::RelativeSymbol(_)) => return Err(e),
                _ => return Err(Error::Relocation(r.kind)),
            }
        }
        Ok(Relocated { relative, ..Default::default() })
    }

    /// The short form of relative relocations: an even word is a place, an odd one says which of
    /// the 63 words after the last place are others.
    fn relocate_relr<M: Memory>(&self, m: &mut M, bias: u64) -> Result<u64, Error> {
        let mut done = 0;
        let mut add = |m: &mut M, at| {
            done += 1;
            let addend = word(m, at)?;
            put(m, at, addend.wrapping_add(bias))
        };
        let mut next = 0u64;
        for at in self.relr.clone().step_by(8) {
            let e = word(m, at)?;
            if e & 1 == 0 {
                add(m, e)?;
                next = e.wrapping_add(8);
            } else {
                for i in (0..63u32).filter(|i| (e >> (i + 1)) & 1 != 0) {
                    add(m, entry(next, i, 8))?;
                }
                next = entry(next, 63u32, 8);
            }
        }
        Ok(done)
    }

    fn resolve(
        &self,
        m: &impl Memory,
        bias: u64,
        index: u32,
        outside: &mut impl Outside,
    ) -> Result<u64, Error> {
        if index == 0 {
            return Ok(0);
        }
        let s = self.symbol(m, index)?;
        if s.is_defined() {
            return s.address(bias);
        }
        match outside.symbol(self.string(m, s.name.into())) {
            Some(address) => Ok(address),
            None if s.is_weak() => Ok(0),
            None => Err(Error::Undefined(index)),
        }
    }

    /// Where one of the object's own thread variables is among them. Symbol 0 is their start.
    fn tls_offset(&self, m: &impl Memory, index: u32) -> Result<u64, Error> {
        if index == 0 {
            return Ok(0);
        }
        let s = self.symbol(m, index)?;
        if !s.is_defined() {
            return Err(Error::Undefined(index));
        }
        if s.info & 15 != STT_TLS {
            return Err(Error::Malformed("a relocation of a thread variable that is none"));
        }
        Ok(s.value)
    }

    /// The functions to run once the object is relocated, in their order, at their final addresses.
    pub fn initialisers<M: Memory>(
        &self,
        m: &M,
        bias: u64,
    ) -> impl Iterator<Item = Result<u64, Error>> {
        functions(m, self.init, bias, self.init_array.clone())
    }

    /// The functions to run before the object goes away, in the order of the file: a loader runs
    /// them from the last to the first.
    pub fn finalisers<M: Memory>(
        &self,
        m: &M,
        bias: u64,
    ) -> impl Iterator<Item = Result<u64, Error>> {
        functions(m, self.fini, bias, self.fini_array.clone())
    }
}

/// One function by its place in the file, and the addresses in a relocated table. There, both 0 and
/// -1 stand for none.
fn functions<'m, M: Memory>(
    m: &'m M,
    first: Option<u64>,
    bias: u64,
    table: Range<u64>,
) -> impl Iterator<Item = Result<u64, Error>> + use<'m, M> {
    let table = table.step_by(8).map(move |at| word(m, at));
    let table = table.filter(|f| !matches!(f, Ok(0 | u64::MAX)));
    first.map(|f| Ok(f.wrapping_add(bias))).into_iter().chain(table)
}
