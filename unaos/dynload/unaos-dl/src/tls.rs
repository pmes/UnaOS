//! Thread variables of loaded objects.
//!
//! The thread variables of the program itself lie right below the thread pointer, and the threads
//! that run when an object comes have no room left there. The object is compiled for that: it calls
//! `__tls_get_addr` with a module and an offset, and two of its relocations ask the loader what to
//! give. Here a module is the address of a [`Module`].
//!
//! Each thread has a list of the blocks it has made, beginning at the second word from the thread
//! pointer. The ELF rules for x86-64 give that word to the loader, and std leaves it zero in a new
//! thread. As modules are addresses, several loaders in one program can share the list.
use core::arch::asm;
use core::ptr;

use dynobj_core::Tls;
use unaos_abi::{self as abi, PAGE, PROT_READ, PROT_WRITE};

/// What each thread's copy of an object's variables is made from.
#[repr(C)]
pub struct Module {
    start: *const u8,
    file_len: usize,
    mem_len: usize,
    align: usize,
}

impl Module {
    pub fn new(tls: &Tls, bias: u64) -> Module {
        Module {
            start: ptr::with_exposed_provenance(tls.start.wrapping_add(bias) as usize),
            file_len: tls.file_len as usize,
            mem_len: tls.mem_len as usize,
            align: tls.align as usize,
        }
    }
}

/// One thread's copy of one object's variables. It begins the pages that the copy is in.
#[repr(C)]
struct Block {
    next: *mut Block,
    module: *const Module,
    data: *mut u8,
    /// The length of the pages, for whoever gives them back.
    len: usize,
}

/// What the compiler passes, by the ELF rules.
#[repr(C)]
pub struct Index {
    module: *const Module,
    offset: usize,
}

fn first() -> *mut Block {
    let first;
    // SAFETY: std gives every thread a thread pointer and this word.
    unsafe {
        asm!("mov {}, fs:[8]", out(reg) first, options(nostack, preserves_flags, readonly));
    }
    first
}

/// # Safety
/// `block` is the head of a list of this thread's blocks.
unsafe fn set_first(block: *mut Block) {
    // SAFETY: as in `first`; the word is the loader's.
    unsafe { asm!("mov fs:[8], {}", in(reg) block, options(nostack, preserves_flags)) };
}

/// The address of a thread variable in the calling thread.
///
/// # Safety
/// `index` is one that this loader or one like it has relocated.
pub unsafe extern "C" fn __tls_get_addr(index: *const Index) -> *mut u8 {
    // SAFETY: the caller's. Blocks belong to this thread, which only here changes the list.
    unsafe {
        let Index { module, offset } = index.read();
        let head = first();
        if !head.is_null() && (*head).module == module {
            return (*head).data.add(offset);
        }
        find(module, head).add(offset)
    }
}

/// The calling thread's copy of the variables of `module`, which after this is first in the list.
///
/// # Safety
/// `module` is a loaded object's, and `head` this thread's list.
#[cold]
unsafe fn find(module: *const Module, head: *mut Block) -> *mut u8 {
    // SAFETY: the caller's.
    unsafe {
        let mut before = head;
        while !before.is_null() {
            let block = (*before).next;
            if !block.is_null() && (*block).module == module {
                (*before).next = (*block).next;
                (*block).next = head;
                set_first(block);
                return (*block).data;
            }
            before = block;
        }
        let block = new_block(module);
        (*block).next = head;
        set_first(block);
        (*block).data
    }
}

/// A new copy in pages of its own. Nothing here may use thread variables or the program's allocator,
/// which may use some.
///
/// # Safety
/// `module` is a loaded object's.
unsafe fn new_block(module: *const Module) -> *mut Block {
    // SAFETY: the caller's.
    let Module { start, file_len, mem_len, align } = unsafe { module.read() };
    let room = || {
        let len = size_of::<Block>().checked_add(mem_len)?.checked_add(align.checked_mul(2)?)?;
        len.checked_next_multiple_of(PAGE)
    };
    let len = room().unwrap_or(usize::MAX & !(PAGE - 1));
    let r = abi::map(len, PROT_READ | PROT_WRITE);
    if r < 0 {
        // The compiler's call has no way to fail, here as on every system.
        abi::write_console(b"no memory for a loaded object's thread variables\n");
        abi::exit(1);
    }
    let block = ptr::with_exposed_provenance_mut::<Block>(r as usize);
    // SAFETY: the pages are new, zero and long enough: the copy begins after the header at the next
    // address that has the same remainder by `align` as in the object.
    unsafe {
        let remainder = start.addr() & (align - 1);
        let after = block.add(1).cast::<u8>();
        let data = after.map_addr(|a| a.next_multiple_of(align) + remainder);
        ptr::copy_nonoverlapping(start, data, file_len);
        block.write(Block { next: ptr::null_mut(), module, data, len });
    }
    block
}
