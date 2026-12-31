use std::fs::File;
use std::io;
use std::os::unaos::io::AsRawHandle;
use unaos_abi::{PAGE, PROT_READ, PROT_WRITE};

/// The kernel refuses these two by not having them: its file mappings are read-only or private, and
/// no memory of a program becomes code.
fn no_shared_write() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "UnaOS has no shared writable memory maps of a file",
    )
}

fn no_exec() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "UnaOS has no executable memory maps",
    )
}

fn too_long() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "memory map is too long")
}

/// A call's answer: zero or more, or an errno as a negative number.
fn cvt(answer: i64) -> io::Result<usize> {
    if answer < 0 {
        Err(io::Error::from_raw_os_error(-answer as i32))
    } else {
        Ok(answer as usize)
    }
}

pub struct MmapInner {
    ptr: *mut u8,
    len: usize,
}

impl MmapInner {
    /// Maps the whole pages that hold `len` bytes from `offset` on. `map` gets the offset of the
    /// first page and the length of them all.
    fn new(len: usize, offset: u64, map: impl FnOnce(u64, usize) -> i64) -> io::Result<MmapInner> {
        if len == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "memory map must have a non-zero length",
            ));
        }
        let alignment = (offset % PAGE as u64) as usize;
        let mapped = whole_pages(alignment, len).ok_or_else(too_long)?;
        let start = cvt(map(offset - alignment as u64, mapped))?;
        Ok(MmapInner {
            ptr: (start + alignment) as *mut u8,
            len,
        })
    }

    /// With `PROT_WRITE` the pages that are written become this program's own; the file never
    /// changes. The mapping holds the file open.
    fn map_file(len: usize, file: &File, offset: u64, prot: u64) -> io::Result<MmapInner> {
        MmapInner::new(len, offset, |offset, len| {
            unaos_abi::map_file(file.as_raw_handle(), offset, len, prot)
        })
    }

    pub fn map(len: usize, file: &File, offset: u64, _: bool, _: bool) -> io::Result<MmapInner> {
        MmapInner::map_file(len, file, offset, PROT_READ)
    }

    pub fn map_exec(_: usize, _: &File, _: u64, _: bool, _: bool) -> io::Result<MmapInner> {
        Err(no_exec())
    }

    pub fn map_mut(_: usize, _: &File, _: u64, _: bool, _: bool) -> io::Result<MmapInner> {
        Err(no_shared_write())
    }

    pub fn map_copy(
        len: usize,
        file: &File,
        offset: u64,
        _: bool,
        _: bool,
    ) -> io::Result<MmapInner> {
        MmapInner::map_file(len, file, offset, PROT_READ | PROT_WRITE)
    }

    pub fn map_copy_read_only(
        len: usize,
        file: &File,
        offset: u64,
        _: bool,
        _: bool,
    ) -> io::Result<MmapInner> {
        MmapInner::map_file(len, file, offset, PROT_READ)
    }

    /// Open an anonymous memory map.
    pub fn map_anon(len: usize, _: bool, _: bool, _: Option<u8>, _: bool) -> io::Result<MmapInner> {
        MmapInner::new(len, 0, |_, len| unaos_abi::map(len, PROT_READ | PROT_WRITE))
    }

    /// No map is both writable and shared with its file, so nothing is ever waiting to be written.
    pub fn flush(&self, _offset: usize, _len: usize) -> io::Result<()> {
        Ok(())
    }

    pub fn flush_async(&self, _offset: usize, _len: usize) -> io::Result<()> {
        Ok(())
    }

    /// The address and the length of the pages this map is made of.
    fn pages(&self) -> (usize, usize) {
        let alignment = self.ptr as usize % PAGE;
        let len = whole_pages(alignment, self.len).expect("the map was made with this length");
        (self.ptr as usize - alignment, len)
    }

    fn protect(&mut self, prot: u64) -> io::Result<()> {
        let (at, len) = self.pages();
        // The pages are this map's, and the caller has it alone.
        cvt(unsafe { unaos_abi::protect(at, len, prot) }).map(drop)
    }

    pub fn make_read_only(&mut self) -> io::Result<()> {
        self.protect(PROT_READ)
    }

    pub fn make_exec(&mut self) -> io::Result<()> {
        Err(no_exec())
    }

    /// The kernel refuses this for a read-only map of a file.
    pub fn make_mut(&mut self) -> io::Result<()> {
        self.protect(PROT_READ | PROT_WRITE)
    }

    #[inline]
    pub fn ptr(&self) -> *const u8 {
        self.ptr
    }

    #[inline]
    pub fn mut_ptr(&mut self) -> *mut u8 {
        self.ptr
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }
}

impl Drop for MmapInner {
    fn drop(&mut self) {
        let (at, len) = self.pages();
        // The pages are this map's, and nothing borrows them any more.
        // An error could only be reported by a panic, which a Drop must not do.
        unsafe { unaos_abi::unmap(at, len) };
    }
}

unsafe impl Sync for MmapInner {}
unsafe impl Send for MmapInner {}

pub fn file_len(file: &File) -> io::Result<u64> {
    Ok(file.metadata()?.len())
}

fn whole_pages(alignment: usize, len: usize) -> Option<usize> {
    let end = len.checked_add(alignment)?.checked_add(PAGE - 1)?;
    Some(end / PAGE * PAGE)
}
