//! The memory of one object.
use alloc::vec::Vec;
use core::ops::Range;
use core::ptr;

use dynobj_core::{Load, Memory, Plan, Protection};
use unaos_abi::{self as abi, PAGE, PROT_NONE, PROT_READ, PROT_WRITE};

use crate::{Error, File, cvt};

/// Not in `unaos_abi` yet, since std has no use for it.
const PROT_EXEC: u64 = 4;

/// A range of addresses that is the object's, and what is in it.
pub struct Place {
    /// The range the kernel gave, for giving it back.
    range: Range<usize>,
    bias: u64,
    loads: Vec<Load>,
    sealed: bool,
    keep: bool,
}

impl Place {
    /// Takes addresses for all of the object, without memory behind them.
    pub fn reserve(plan: &Plan<'_>) -> Result<Place, Error> {
        let too_large = dynobj_core::Error::Malformed("more memory than there is");
        // What the kernel gives begins at a page. A larger alignment takes room to choose in.
        let len = plan.len.checked_add(plan.align - PAGE as u64);
        let len = len.and_then(|l| usize::try_from(l).ok()).ok_or(too_large)?;
        let start = cvt("reserve memory", abi::map(len, PROT_NONE))? as usize;
        Ok(Place {
            range: start..start + len,
            bias: (start as u64).next_multiple_of(plan.align).wrapping_sub(plan.start),
            loads: Vec::new(),
            sealed: false,
            keep: false,
        })
    }

    pub fn bias(&self) -> u64 {
        self.bias
    }

    /// The object stays: its memory is not given back.
    pub fn keep(&mut self) {
        self.keep = true;
    }

    fn at(&self, address: u64) -> *mut u8 {
        ptr::with_exposed_provenance_mut(address.wrapping_add(self.bias) as usize)
    }

    fn protect(&self, pages: &Range<u64>, protection: u64) -> Result<(), Error> {
        let len = (pages.end - pages.start) as usize;
        // SAFETY: the pages are in the range, and only this loader knows of them so far.
        let r = unsafe { abi::protect(self.at(pages.start).addr(), len, protection) };
        cvt("protect memory", r).map(drop)
    }

    /// Reads one segment in. If it is not for writing, it is final after this.
    ///
    /// On aarch64 the instruction cache does not see what was written, and a program may not clean the
    /// caches on UnaOS: the call that makes pages executable does it.
    pub fn fill(&mut self, load: Load, file: &File) -> Result<(), Error> {
        self.protect(&load.pages, PROT_READ | PROT_WRITE)?;
        // SAFETY: the plan has checked that the bytes are inside the segment, and it is ours.
        unsafe { file.read_to(self.at(load.address), load.file_len as usize, load.offset)? };
        let Protection { read, write, execute } = load.protection;
        if !write {
            let allowed = |b: bool, protection| if b { protection } else { PROT_NONE };
            self.protect(&load.pages, allowed(read, PROT_READ) | allowed(execute, PROT_EXEC))?;
        }
        self.loads.push(load);
        Ok(())
    }

    /// Makes pages read-only that were writable until now. Nothing is relocated after this.
    pub fn seal(&mut self, pages: Range<u64>) -> Result<(), Error> {
        self.sealed = true;
        self.protect(&pages, PROT_READ)
    }

    fn has(&self, at: u64, len: usize, allowed: impl Fn(&Protection) -> bool) -> bool {
        let Some(end) = at.checked_add(len as u64) else { return false };
        let inside = |l: &Load| l.pages.start <= at && end <= l.pages.end && allowed(&l.protection);
        self.loads.iter().any(inside)
    }
}

impl Memory for Place {
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        let ok = self.has(at, out.len(), |p| p.read);
        if ok {
            // SAFETY: mapped and readable. Not a slice of it: the object's code may write there.
            unsafe { ptr::copy_nonoverlapping(self.at(at), out.as_mut_ptr(), out.len()) };
        }
        ok
    }

    fn write(&mut self, at: u64, bytes: &[u8]) -> bool {
        let ok = !self.sealed && self.has(at, bytes.len(), |p| p.write);
        if ok {
            // SAFETY: mapped and writable, and the object's code does not run yet.
            unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), self.at(at), bytes.len()) };
        }
        ok
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if !self.keep {
            // SAFETY: nothing of the object has run, so nobody has an address in it.
            unsafe { abi::unmap(self.range.start, self.range.len()) };
        }
    }
}
