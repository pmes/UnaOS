//! A program that needs nobody: a kernel relocates it from the file, before or while it maps it.
use crate::{Dynamic, Error, Headers, Load, Memory, Plan, Relocated};

/// A file as it will be in memory. Reads come from the file, writes go to `put` as single words and
/// only to where the program may write.
pub struct File<'a, F> {
    pub plan: &'a Plan<'a>,
    pub bytes: &'a [u8],
    pub put: F,
}

impl<F: FnMut(u64, u64) -> bool> Memory for File<'_, F> {
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        let mut read = || {
            let end = at.checked_add(out.len() as u64)?;
            let mut loads = self.plan.loads();
            let l = loads.find(|l| l.address <= at && end - l.address <= l.mem_len)?;
            let within = at - l.address;
            let filled = l.file_len.saturating_sub(within).min(out.len() as u64) as usize;
            let (head, tail) = out.split_at_mut(filled);
            if filled != 0 {
                let from = usize::try_from(l.offset.checked_add(within)?).ok()?;
                head.copy_from_slice(self.bytes.get(from..)?.get(..filled)?);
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

impl<F> File<'_, F> {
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
    let plan = Headers::parse(file)?.plan(file.len() as u64, page)?;
    if plan.interpreter {
        return Err(Error::Interpreter);
    }
    if plan.dynamic.is_none() {
        return Ok(Relocated::default());
    }
    let mut memory = File { plan: &plan, bytes: file, put };
    let dynamic = Dynamic::parse(&plan, &memory)?;
    if dynamic.needed(&memory).next().is_some() {
        return Err(Error::Needed);
    }
    dynamic.relocate_relative(&mut memory, bias)
}
