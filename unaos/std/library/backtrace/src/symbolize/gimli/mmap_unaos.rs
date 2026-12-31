use core::ops::Deref;
use core::{ptr, slice};

use super::mystd::fs::File;
use super::mystd::os::unaos::io::AsRawHandle;

pub struct Mmap {
    ptr: *mut u8,
    len: usize,
}

impl Mmap {
    pub unsafe fn map(file: &File, len: usize, offset: u64) -> Option<Mmap> {
        let pages = len.checked_next_multiple_of(unaos_abi::PAGE)?;
        let at = unaos_abi::map_file(file.as_raw_handle(), offset, pages, unaos_abi::PROT_READ);
        let ptr = ptr::with_exposed_provenance_mut(usize::try_from(at).ok()?);
        Some(Mmap { ptr, len })
    }
}

impl Deref for Mmap {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        unsafe { slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl Drop for Mmap {
    fn drop(&mut self) {
        let pages = self.len.next_multiple_of(unaos_abi::PAGE);
        unsafe {
            let r = unaos_abi::unmap(self.ptr.addr(), pages);
            debug_assert_eq!(r, 0);
        }
    }
}
