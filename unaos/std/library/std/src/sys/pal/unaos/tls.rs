//! One thread's `#[thread_local]` data, laid out as the processor's ELF rules say. C and C++
//! objects in the same program find theirs the same way.
//!
//! - x86_64, variant II: the data ends at the thread pointer. The word there is its own address,
//!   and the next is left zero for whoever loads shared objects.
//! - aarch64, variant I: two words at the thread pointer, then the data. The first is left zero for
//!   whoever loads shared objects, and nobody has the second yet.
use crate::{mem, ptr, slice};

/// What the program file says of its thread-local data.
#[derive(Clone, Copy)]
struct Template {
    start: *const u8,
    /// The bytes the file has.
    filled: usize,
    /// All of it. What the file does not have is zero.
    size: usize,
    /// How far the data's address is from a multiple of `align`, in the file and in each thread.
    skew: usize,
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
        return Template { start: ptr::dangling(), filled: 0, size: 0, skew: 0, align: 1 };
    };
    // How far the program was moved from the addresses in its file.
    let first = table.iter().find(|p| p.kind == LOAD && p.offset == 0);
    let moved = base.wrapping_sub(first.map_or(0, |p| p.address as usize));
    let address = tls.address as usize;
    let align = tls.align.max(1) as usize;
    Template {
        start: ptr::with_exposed_provenance(moved.wrapping_add(address)),
        filled: tls.filled as usize,
        size: tls.size as usize,
        skew: address & (align - 1),
        align,
    }
}

/// Where a thread's data is, as the linker counted on.
struct Layout {
    /// The bytes below the thread pointer, and from it on.
    below: usize,
    above: usize,
    /// From the start of all this to the data.
    data: usize,
    /// The thread pointer is a multiple of this.
    align: usize,
}

#[cfg(target_arch = "x86_64")]
fn layout(t: &Template) -> Layout {
    let align = t.align.max(mem::align_of::<usize>());
    let below = t.size + (0usize.wrapping_sub(t.skew).wrapping_sub(t.size) & (t.align - 1));
    // Compiled C may look for its stack guard in the sixth word from the thread pointer.
    Layout { below, above: 64, data: 0, align }
}

#[cfg(target_arch = "aarch64")]
fn layout(t: &Template) -> Layout {
    let align = t.align.max(mem::align_of::<usize>());
    let words = 2 * mem::size_of::<usize>();
    let data = words + (t.skew.wrapping_sub(words) & (t.align - 1));
    Layout { below: 0, above: data + t.size, data, align }
}

/// The bytes `init` needs, wherever they begin.
pub fn room() -> usize {
    let l = layout(&template());
    l.below + l.align + l.above
}

/// Lay a thread's data out in the `room()` bytes at `at`. Its thread pointer.
///
/// # Safety
/// `at` is writable for `room()` bytes, all of them zero, and nobody else uses them.
pub unsafe fn init(at: *mut u8) -> u64 {
    let t = template();
    let l = layout(&t);
    // SAFETY: `room` counted all of this.
    unsafe {
        let tp = at.add(l.below).map_addr(|a| a.next_multiple_of(l.align));
        ptr::copy_nonoverlapping(t.start, tp.sub(l.below).add(l.data), t.filled);
        if cfg!(target_arch = "x86_64") {
            tp.cast::<usize>().write(tp.expose_provenance());
        }
        tp.expose_provenance() as u64
    }
}

/// Give up what loaders of shared objects keep for this thread, and run the destructors in there.
///
/// A loader has one word of the thread for itself, the one that the processor's ELF rules give
/// it: the second from the thread pointer on x86_64, the first on aarch64. If it is not
/// zero it points to a structure that begins with a function, to be called with this pointer until
/// the word is zero.
///
/// # Safety
/// The thread ends, and nothing borrows thread-local data of loaded objects any more.
pub unsafe fn end_loaded() {
    type End = unsafe extern "C" fn(*mut u8);
    loop {
        let first: *mut u8;
        // SAFETY: `init` made the word, and only loaders write it.
        unsafe {
            #[cfg(target_arch = "x86_64")]
            crate::arch::asm!(
                "mov {}, fs:[8]",
                out(reg) first,
                options(nostack, preserves_flags, readonly),
            );
            #[cfg(target_arch = "aarch64")]
            crate::arch::asm!(
                "mrs {0}, TPIDR_EL0",
                "ldr {0}, [{0}]",
                out(reg) first,
                options(nostack, preserves_flags, readonly),
            );
            if first.is_null() {
                return;
            }
            first.cast::<End>().read()(first);
        }
    }
}
