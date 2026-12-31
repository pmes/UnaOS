//! Where the unwinder finds the tables of the code it unwinds.
//!
//! Every program and every loaded object with std in it has its own copy of std, of the unwinder,
//! and of this. A copy looks only at the object it is part of, which it finds through its own ELF
//! header: the linker defines `__ehdr_start` in each, and the header is mapped with the rest. So
//! this needs nothing from the kernel or from whoever loaded the object, and keeps no state that
//! threads would share.
use crate::ptr;

struct Finder;

static FINDER: Finder = Finder;

/// A constructor, because it is what runs both in a program, also in one where a C library has its
/// own `_start`, and in a loaded object. The number puts it before those that have none.
#[used]
#[unsafe(link_section = ".init_array.00099")]
static SET_FINDER: extern "C" fn() = set_finder;

extern "C" fn set_finder() {
    // It fails only if a finder is set already, and nothing else in this copy of std sets one.
    let _ = unwind::set_custom_eh_frame_finder(&FINDER);
}

// The parts of the ELF-64 file header and program header that are read here.
#[repr(C)]
struct Ehdr {
    e_ident: [u8; 16],
    e_type: u16,
    e_machine: u16,
    e_version: u32,
    e_entry: u64,
    e_phoff: u64,
    e_shoff: u64,
    e_flags: u32,
    e_ehsize: u16,
    e_phentsize: u16,
    e_phnum: u16,
    e_shentsize: u16,
    e_shnum: u16,
    e_shstrndx: u16,
}

#[repr(C)]
struct Phdr {
    p_type: u32,
    p_flags: u32,
    p_offset: u64,
    p_vaddr: u64,
    p_paddr: u64,
    p_filesz: u64,
    p_memsz: u64,
    p_align: u64,
}

const PT_LOAD: u32 = 1;
const PT_GNU_EH_FRAME: u32 = 0x6474_e550;

// SAFETY: what it answers is the `.eh_frame_hdr` that the linker made for the code at `pc`.
unsafe impl unwind::EhFrameFinder for Finder {
    fn find(&self, pc: usize) -> Option<unwind::FrameInfo> {
        unsafe extern "C" {
            static __ehdr_start: Ehdr;
        }
        let ehdr = &raw const __ehdr_start;
        // SAFETY: the linker puts the ELF header and the program headers at the start of the first
        // segment, which is mapped readable for as long as this code is.
        let (start, phdrs) = unsafe {
            let first = ehdr.cast::<u8>().add((*ehdr).e_phoff as usize).cast::<Phdr>();
            (ehdr.addr(), &*ptr::slice_from_raw_parts(first, (*ehdr).e_phnum as usize))
        };
        // How far the object is from the addresses in its headers.
        let header = phdrs.iter().find(|p| p.p_type == PT_LOAD && p.p_offset == 0)?;
        let bias = start.wrapping_sub(header.p_vaddr as usize);
        let at = |p: &Phdr| bias.wrapping_add(p.p_vaddr as usize);
        let ours = |p: &Phdr| p.p_type == PT_LOAD && pc.wrapping_sub(at(p)) < p.p_memsz as usize;
        if !phdrs.iter().any(ours) {
            return None;
        }
        let table = phdrs.iter().find(|p| p.p_type == PT_GNU_EH_FRAME)?;
        Some(unwind::FrameInfo {
            text_base: None,
            kind: unwind::FrameInfoKind::EhFrameHdr(at(table)),
        })
    }
}
