//! One thread's `#[thread_local]` data, laid out as the x86-64 ELF rules say (their variant II):
//! the data ends at the thread pointer, and the word at the thread pointer is its own address. C
//! and C++ objects in the same program find theirs the same way.
use crate::{mem, ptr, slice};

/// What the program file says of its thread-local data.
#[derive(Clone, Copy)]
struct Template {
    start: *const u8,
    /// The bytes the file has.
    filled: usize,
    /// From the start of the data to the thread pointer. What the file does not have is zero.
    below: usize,
    align: usize,
}

#[repr(C)]
struct FileHeader {
    ident: [u8; 16],
    kind: u16,
    machine: u16,
    version: u32,
    entry: u64,
    program_headers: u64,
    section_headers: u64,
    flags: u32,
    size: u16,
    program_header_size: u16,
    program_header_count: u16,
}

#[repr(C)]
struct ProgramHeader {
    kind: u32,
    flags: u32,
    offset: u64,
    address: u64,
    physical: u64,
    filled: u64,
    size: u64,
    align: u64,
}

const LOAD: u32 = 1;
const TLS: u32 = 7;

fn template() -> Template {
    unsafe extern "C" {
        /// The program's own file header, which the linker puts at the start of what is loaded.
        static __ehdr_start: FileHeader;
    }
    // SAFETY: the kernel loaded the header, and the table after it, with the first segment.
    let (base, table) = unsafe {
        let base = &raw const __ehdr_start;
        let at = base.byte_add((*base).program_headers as usize).cast::<ProgramHeader>();
        (base.addr(), slice::from_raw_parts(at, (*base).program_header_count as usize))
    };
    let Some(tls) = table.iter().find(|p| p.kind == TLS) else {
        return Template { start: ptr::dangling(), filled: 0, below: 0, align: 1 };
    };
    // How far the program was moved from the addresses in its file.
    let first = table.iter().find(|p| p.kind == LOAD && p.offset == 0);
    let moved = base.wrapping_sub(first.map_or(0, |p| p.address as usize));
    let (address, size) = (tls.address as usize, tls.size as usize);
    let align = tls.align.max(1) as usize;
    Template {
        start: ptr::with_exposed_provenance(moved.wrapping_add(address)),
        filled: tls.filled as usize,
        below: size + (0usize.wrapping_sub(address).wrapping_sub(size) & (align - 1)),
        align,
    }
}

/// From the thread pointer on: its own address, then zeros. Compiled C may look for its stack guard
/// in the sixth word.
const ABOVE: usize = 64;

/// The bytes `init` needs, wherever they begin.
pub fn room() -> usize {
    let t = template();
    t.below + t.align.max(mem::align_of::<usize>()) + ABOVE
}

/// Lay a thread's data out in the `room()` bytes at `at`. Its thread pointer.
///
/// # Safety
/// `at` is writable for `room()` bytes, all of them zero, and nobody else uses them.
pub unsafe fn init(at: *mut u8) -> u64 {
    let t = template();
    let align = t.align.max(mem::align_of::<usize>());
    // SAFETY: `room` counted all of this.
    unsafe {
        let tp = at.add(t.below).map_addr(|a| a.next_multiple_of(align));
        ptr::copy_nonoverlapping(t.start, tp.sub(t.below), t.filled);
        tp.cast::<usize>().write(tp.expose_provenance());
        tp.addr() as u64
    }
}
