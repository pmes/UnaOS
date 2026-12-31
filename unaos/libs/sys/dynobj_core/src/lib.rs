//! What a loader has to know about an ELF shared object or program, for x86-64 and AArch64: where
//! its segments go, what to relocate, where a symbol is and what to run first.
//!
//! The crate never touches memory itself. It works through [`Memory`], in the addresses that are
//! written in the file, so a program can use it on its own address space and a kernel on that of
//! somebody else. It allocates nothing, has no `unsafe` code, does not panic whatever the file says,
//! and does no more work than the length of the file allows.
//!
//! A kernel that loads a program which relocates only itself calls [`relocate_program`], once to
//! check the file and once to write.
//!
//! A loader of shared objects goes through these steps:
//!
//! 1. [`Headers::parse`] on the start of the file, then [`Headers::plan`].
//! 2. Reserve [`Plan::len`] bytes at a multiple of [`Plan::align`]. What must be added to an address
//!    in the file to get the one in memory is the *bias*: the place of the range less [`Plan::start`].
//! 3. Copy each of [`Plan::loads`] and give the ones that are not writable their final protection.
//! 4. [`Dynamic::parse`], [`Dynamic::relocate`], and make [`Plan::relro`] read-only.
//! 5. Run the [`Dynamic::initialisers`]. Then [`Dynamic::lookup`] finds what is wanted.

#![no_std]
#![forbid(unsafe_code)]

mod dynamic;
mod file;
mod program;

use core::fmt;

pub use dynamic::{Dynamic, Name, Outside, Relocated, Symbol, elf_hash, gnu_hash};
pub use file::{
    FileHeader, Headers, Load, MAX_SEGMENTS, PF_R, PF_W, PF_X, PT_DYNAMIC, PT_GNU_RELRO, PT_INTERP,
    PT_LOAD, PT_TLS, Plan, Segment, Tls,
};
pub use program::{Bytes, File, relocate_file, relocate_program};

/// The memory an object is loaded in, at the addresses that are written in its file.
pub trait Memory {
    /// Fills `out`, or answers `false` if any of it is outside the object.
    fn read(&self, at: u64, out: &mut [u8]) -> bool;
    /// Writes all of `bytes`, or answers `false` if any of the place is not writable.
    fn write(&mut self, at: u64, bytes: &[u8]) -> bool;
    /// Why the word at `at` was not written, asked right after [`Memory::write`] answered `false`.
    fn write_error(&self, at: u64) -> Error {
        Error::Memory(at)
    }
}

/// A loaded image in one buffer.
pub struct Image<'a> {
    /// The address in the file of the first byte.
    pub start: u64,
    pub bytes: &'a mut [u8],
}

impl Image<'_> {
    fn place(&self, at: u64, len: usize) -> Option<core::ops::Range<usize>> {
        let from = usize::try_from(at.checked_sub(self.start)?).ok()?;
        Some(from..from.checked_add(len)?)
    }
}

impl Memory for Image<'_> {
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        let from = self.place(at, out.len()).and_then(|r| self.bytes.get(r));
        from.map(|b| out.copy_from_slice(b)).is_some()
    }

    fn write(&mut self, at: u64, bytes: &[u8]) -> bool {
        let to = self.place(at, bytes.len()).and_then(|r| self.bytes.get_mut(r));
        to.map(|b| b.copy_from_slice(bytes)).is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Machine {
    X86_64,
    Aarch64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Protection {
    pub read: bool,
    pub write: bool,
    pub execute: bool,
}

/// Why a file is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    NotElf,
    /// Not 64-bit little-endian.
    WrongClass,
    WrongMachine(u16),
    /// Neither a program nor a shared object.
    WrongKind(u16),
    /// The headers, a segment or a table do not fit together or are cut short.
    Malformed(&'static str),
    /// A segment that is to be writable and executable.
    WritableCode,
    /// It has relocations in memory that is not writable.
    RelocatedCode,
    /// It has no dynamic section.
    NotDynamic,
    /// It asks for a dynamic linker to load it.
    Interpreter,
    /// It asks for other libraries.
    Needed,
    /// A relocation of this type is not known, or not one this loader applies.
    Relocation(u32),
    /// A relative relocation that names a symbol, the one of this number. It has no use for one.
    RelativeSymbol(u32),
    /// Thread variables at a fixed distance from the thread pointer. There is no room there for an
    /// object that comes late.
    InitialExecTls,
    /// The place of a function is to be asked of a function.
    IndirectFunction,
    /// Nobody defines the symbol of this number. [`Dynamic::name`] has its name.
    Undefined(u32),
    /// The caller has no thread variables to give.
    NoTls,
    /// The memory at this address cannot be read or written.
    Memory(u64),
    /// A relocation of a program is to change this address, which is in a segment that is not
    /// writable.
    ReadOnlyTarget(u64),
    /// The caller's `put` did not write the word at this address.
    PutRefused(u64),
}

impl Error {
    pub const fn as_str(self) -> &'static str {
        match self {
            Error::NotElf => "not an ELF file",
            Error::WrongClass => "not a 64-bit little-endian ELF file",
            Error::WrongMachine(_) => "for another processor",
            Error::WrongKind(_) => "neither a program nor a shared object",
            Error::Malformed(what) => what,
            Error::WritableCode => "a segment is both writable and executable",
            Error::RelocatedCode => "it has relocations in read-only memory",
            Error::NotDynamic => "it has no dynamic section",
            Error::Interpreter => "it needs a dynamic linker",
            Error::Needed => "it needs other libraries",
            Error::Relocation(_) => "an unsupported relocation type",
            Error::RelativeSymbol(_) => "a relative relocation with a symbol",
            Error::InitialExecTls => {
                "its thread variables are for a program loaded together with it"
            }
            Error::IndirectFunction => "it has indirect functions",
            Error::Undefined(_) => "a symbol that nobody defines",
            Error::NoTls => "it has thread variables",
            Error::Memory(_) => "an address outside its memory",
            Error::ReadOnlyTarget(_) => "a relocation in a read-only segment",
            Error::PutRefused(_) => "a word that could not be written",
        }
    }

    /// The number that goes with it, if there is one.
    pub const fn value(self) -> Option<u64> {
        match self {
            Error::WrongMachine(n) | Error::WrongKind(n) => Some(n as u64),
            Error::Relocation(n) | Error::RelativeSymbol(n) | Error::Undefined(n) => Some(n as u64),
            Error::Memory(n) | Error::ReadOnlyTarget(n) | Error::PutRefused(n) => Some(n),
            _ => None,
        }
    }
}

impl core::error::Error for Error {}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Error::Malformed(_) = self {
            f.write_str("damaged file: ")?;
        }
        f.write_str(self.as_str())?;
        self.value().map_or(Ok(()), |v| write!(f, " ({v:#x})"))
    }
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*b.get(at..)?.first_chunk()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*b.get(at..)?.first_chunk()?))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(*b.get(at..)?.first_chunk()?))
}
