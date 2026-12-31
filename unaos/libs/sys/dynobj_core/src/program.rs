//! A program that needs nobody: a kernel relocates it from the file, before or while it maps it.
use crate::{Dynamic, Error, Headers, Load, Memory, Plan, Relocated};

/// The bytes of a file: all of them in memory, or read by pieces.
pub trait Bytes {
    /// Fills `out` from `from` on, or answers `false` if the file does not have all of it.
    fn copy(&self, from: u64, out: &mut [u8]) -> bool;
}

impl Bytes for &[u8] {
    fn copy(&self, from: u64, out: &mut [u8]) -> bool {
        let from = usize::try_from(from).ok().and_then(|from| self.get(from..)?.get(..out.len()));
        from.map(|b| out.copy_from_slice(b)).is_some()
    }
}

impl<B: Bytes + ?Sized> Bytes for &B {
    fn copy(&self, from: u64, out: &mut [u8]) -> bool {
        (**self).copy(from, out)
    }
}

/// A file as it will be in memory. Reads come from the file, writes go to `put` as single words and
/// only to where the program may write.
pub struct File<'a, B, F> {
    pub plan: &'a Plan<'a>,
    pub bytes: B,
    pub put: F,
}

impl<B: Bytes, F: FnMut(u64, u64) -> bool> Memory for File<'_, B, F> {
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        let mut read = || {
            let end = at.checked_add(out.len() as u64)?;
            let mut loads = self.plan.loads();
            let l = loads.find(|l| l.address <= at && end - l.address <= l.mem_len)?;
            let within = at - l.address;
            let filled = l.file_len.saturating_sub(within).min(out.len() as u64) as usize;
            let (head, tail) = out.split_at_mut(filled);
            if filled != 0 {
                self.bytes.copy(l.offset.checked_add(within)?, head).then_some(())?;
            }
            tail.fill(0);
            Some(())
        };
        read().is_some()
    }

    fn write(&mut self, at: u64, bytes: &[u8]) -> bool {
        let Ok(word) = bytes.try_into().map(u64::from_le_bytes) else { return false };
        self.segment(at).is_some_and(|l| l.protection.write) && (self.put)(at, word)
    }

    fn write_error(&self, at: u64) -> Error {
        match self.segment(at) {
            Some(l) if l.protection.write => Error::PutRefused(at),
            Some(_) => Error::ReadOnlyTarget(at),
            None => Error::Memory(at),
        }
    }
}

impl<B, F> File<'_, B, F> {
    /// The segment that has the whole word at `at`.
    fn segment(&self, at: u64) -> Option<Load> {
        let end = at.checked_add(8)?;
        self.plan.loads().find(|l| l.address <= at && end - l.address <= l.mem_len)
    }
}

/// Relocates a program that is `bias` away from the addresses in its file and uses no other object:
/// `put` is given each address in the file and the word to write there, and answers whether it could.
///
/// A `put` that only answers `true` makes this the check of the whole file, to be done before any
/// memory is taken. Only relative relocations are applied. A program that asks for an interpreter, a
/// library or any other relocation is refused.
pub fn relocate_program(
    file: &[u8],
    page: u64,
    bias: u64,
    put: impl FnMut(u64, u64) -> bool,
) -> Result<Relocated, Error> {
    relocate_file(&Headers::parse(file)?.plan(file.len() as u64, page)?, bias, file, put)
}

/// [`relocate_program`] for a file that is not in memory as a whole.
pub fn relocate_file(
    plan: &Plan<'_>,
    bias: u64,
    bytes: impl Bytes,
    put: impl FnMut(u64, u64) -> bool,
) -> Result<Relocated, Error> {
    if plan.interpreter {
        return Err(Error::Interpreter);
    }
    if plan.dynamic.is_none() {
        return Ok(Relocated::default());
    }
    let mut memory = File { plan, bytes, put };
    let dynamic = Dynamic::parse(plan, &memory)?;
    if dynamic.needed(&memory).next().is_some() {
        return Err(Error::Needed);
    }
    dynamic.relocate_relative(&mut memory, bias)
}
