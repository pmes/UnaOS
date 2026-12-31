// Which objects there are is known to std, whose unwinder needs it too.
//
// Names are taken from a file only if it is the one that the code came from,
// which its GNU build ID says. The linker puts that where it is loaded, too. An
// object without one is left out, so its frames have addresses and no names.

use alloc::borrow::ToOwned;
use alloc::vec::Vec;
use core::ops::ControlFlow;

use object::NativeEndian;
use object::elf::{ELF_NOTE_GNU, FileHeader64, NT_GNU_BUILD_ID};
use object::read::elf::{FileHeader, ProgramHeader};

use super::mystd::env;
use super::mystd::ffi::OsStr;
use super::mystd::os::unaos::ffi::OsStrExt;
use super::mystd::sys::objects;
use super::{Library, LibrarySegment, Mapping};

pub(super) fn native_libraries() -> Vec<Library> {
    let mut libs = Vec::new();
    objects::each::<()>(|object| {
        libs.extend(library(object));
        ControlFlow::Continue(())
    });
    libs
}

fn library(object: objects::Object) -> Option<Library> {
    Some(Library {
        name: match object.name {
            Some(name) => OsStr::from_bytes(name.to_bytes()).to_owned(),
            None => env::current_exe().ok()?.into_os_string(),
        },
        build_id: build_id(object.start()?)?,
        segments: object
            .segments()
            .map(|segment| LibrarySegment {
                stated_virtual_memory_address: segment.p_vaddr as usize,
                len: segment.p_memsz as usize,
            })
            .collect(),
        bias: object.bias,
    })
}

/// Asks the file that was mapped, and not the path again, which can name
/// another one from one moment to the next.
pub(super) fn create_mapping(lib: &Library) -> Option<Mapping> {
    let mapping = Mapping::new(lib.name.as_ref())?;
    (build_id(&mapping._map) == Some(lib.build_id)).then_some(mapping)
}

/// The build ID in a file, or in as much of its beginning as there is.
fn build_id(data: &[u8]) -> Option<&[u8]> {
    let file = FileHeader64::<NativeEndian>::parse(data).ok()?;
    for header in file.program_headers(NativeEndian, data).ok()? {
        let Ok(Some(mut notes)) = header.notes(NativeEndian, data) else {
            continue;
        };
        while let Ok(Some(note)) = notes.next() {
            if note.name() == ELF_NOTE_GNU && note.n_type(NativeEndian) == NT_GNU_BUILD_ID {
                return Some(note.desc());
            }
        }
    }
    None
}
