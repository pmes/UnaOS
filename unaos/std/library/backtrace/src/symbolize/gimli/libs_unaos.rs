// The kernel puts a program in memory as one object, with nothing shared, and
// tells it the path of its file. An object that the program loads by itself
// later is not in the kernel's knowledge, and has its own copy of this code,
// which looks only at that object: so the list has one entry at most, the
// object that this code is in, which it finds through the ELF header that the
// linker names `__ehdr_start`.

use alloc::vec;
use alloc::vec::Vec;
use core::{mem, slice};

use object::NativeEndian;
use object::elf::{FileHeader64, PT_LOAD, ProgramHeader64};

use super::mystd::env;
use super::mystd::fs::File;
use super::mystd::io::Read;
use super::{Library, LibrarySegment};

const HEADER: usize = mem::size_of::<FileHeader64<NativeEndian>>();

pub(super) fn native_libraries() -> Vec<Library> {
    this_object().map_or_else(Vec::new, |library| vec![library])
}

fn this_object() -> Option<Library> {
    unsafe extern "C" {
        static __ehdr_start: FileHeader64<NativeEndian>;
    }
    let start = &raw const __ehdr_start;

    // The program's file is only of use if it is what this code came from. It
    // is not in a loaded object, or if there is another file by that name now.
    let name = env::current_exe().ok()?;
    let mut in_file = [0; HEADER];
    File::open(&name).ok()?.read_exact(&mut in_file).ok()?;
    // SAFETY: the ELF header is mapped readable for as long as this code is.
    if in_file != unsafe { *start.cast::<[u8; HEADER]>() } {
        return None;
    }

    // SAFETY: the program headers are mapped with the ELF header.
    let headers = unsafe {
        let header = &*start;
        let first = start.byte_add(header.e_phoff.get(NativeEndian) as usize);
        slice::from_raw_parts(
            first.cast::<ProgramHeader64<NativeEndian>>(),
            header.e_phnum.get(NativeEndian).into(),
        )
    };
    let loads = || headers.iter().filter(|h| h.p_type.get(NativeEndian) == PT_LOAD);
    let stated = loads().find(|h| h.p_offset.get(NativeEndian) == 0)?.p_vaddr.get(NativeEndian);
    Some(Library {
        name: name.into_os_string(),
        segments: loads()
            .map(|h| LibrarySegment {
                stated_virtual_memory_address: h.p_vaddr.get(NativeEndian) as usize,
                len: h.p_memsz.get(NativeEndian) as usize,
            })
            .collect(),
        bias: start.addr().wrapping_sub(stated as usize),
    })
}
