//! Thread variables of loaded objects.
//!
//! The thread variables of the program itself lie right beside the thread pointer, and the threads
//! that run when an object comes have no room left there. The object is compiled for that. On x86-64
//! it calls `__tls_get_addr` with a module and an offset, and two of its relocations ask the loader
//! what to give. On aarch64 it calls the function in a descriptor of two words, which the loader
//! fills in: the function is [`descriptor`], and the second word is the address of the same module
//! and offset, an [`Index`]. Here a module is the address of a [`Module`].
//!
//! Each thread has a list of the blocks it has made. It begins at the word that the processor's ELF
//! rules give to the loader, the second from the thread pointer on x86-64 and the first on aarch64,
//! and std leaves that zero in a new thread. As modules are addresses, several loaders in one program
//! can share the list.
use core::arch::asm;
use core::ffi::{c_int, c_void};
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

// SAFETY: nobody changes one, or the bytes it points to, once an object is loaded.
unsafe impl Sync for Module {}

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
///
/// The thread's word points to the first one, and std knows this of it: it begins with the address of
/// a function that takes this pointer. When a thread ends, std calls it, and again until the word is
/// zero. That is how destructors in loaded objects get to run and the blocks are given back, whichever
/// loader made them.
#[repr(C)]
struct Block {
    /// What std calls when the thread ends. It is first, for that.
    end: unsafe extern "C" fn(*mut Block),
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

#[cfg(target_arch = "aarch64")]
impl Index {
    pub fn new(module: &Module, offset: u64) -> Index {
        Index { module, offset: offset as usize }
    }
}

#[cfg(target_arch = "aarch64")]
fn thread_pointer() -> *mut *mut Block {
    let tp: usize;
    // SAFETY: only reads the register.
    unsafe { asm!("mrs {}, TPIDR_EL0", out(reg) tp, options(nostack, preserves_flags, nomem)) };
    ptr::with_exposed_provenance_mut(tp)
}

#[cfg(target_arch = "aarch64")]
fn first() -> *mut Block {
    // SAFETY: std gives every thread a thread pointer and this word.
    unsafe { *thread_pointer() }
}

/// # Safety
/// `block` is the head of a list of this thread's blocks.
#[cfg(target_arch = "aarch64")]
unsafe fn set_first(block: *mut Block) {
    // SAFETY: as in `first`; the word is the loader's.
    unsafe { *thread_pointer() = block };
}

#[cfg(target_arch = "x86_64")]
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
#[cfg(target_arch = "x86_64")]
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

/// What an object calls with the address of a descriptor in x0, for the way from the thread pointer to
/// a thread variable. The caller counts on every other register but x30 and the flags, so nothing
/// here is an ordinary function until all of them are saved.
///
/// # Safety
/// The descriptor's second word is the address of an [`Index`], as for `__tls_get_addr`.
#[cfg(target_arch = "aarch64")]
#[unsafe(naked)]
pub unsafe extern "C" fn descriptor() {
    core::arch::naked_asm!(
        "stp x1, x2, [sp, #-32]!",
        "stp x3, x4, [sp, #16]",
        "ldr x0, [x0, #8]",
        // The thread's first block is this object's, as a rule.
        "mrs x1, TPIDR_EL0",
        "ldr x2, [x1]",
        "cbz x2, 2f",
        "ldr x3, [x2, #{block_module}]",
        "ldp x4, x0, [x0]",
        "cmp x3, x4",
        "b.ne 1f",
        "ldr x3, [x2, #{block_data}]",
        "add x0, x3, x0",
        "sub x0, x0, x1",
        "ldp x3, x4, [sp, #16]",
        "ldp x1, x2, [sp], #32",
        "ret",
        // Look for it, or make it. x4 and x0 are the module and the offset again.
        "2:",
        "ldp x4, x0, [x0]",
        "1:",
        "stp x4, x0, [sp, #-16]!",
        "stp x29, x30, [sp, #-128]!",
        "mov x29, sp",
        "stp x5, x6, [sp, #16]",
        "stp x7, x8, [sp, #32]",
        "stp x9, x10, [sp, #48]",
        "stp x11, x12, [sp, #64]",
        "stp x13, x14, [sp, #80]",
        "stp x15, x16, [sp, #96]",
        "stp x17, x18, [sp, #112]",
        "add x0, sp, #128",
        "stp q0, q1, [sp, #-512]!",
        "stp q2, q3, [sp, #32]",
        "stp q4, q5, [sp, #64]",
        "stp q6, q7, [sp, #96]",
        "stp q8, q9, [sp, #128]",
        "stp q10, q11, [sp, #160]",
        "stp q12, q13, [sp, #192]",
        "stp q14, q15, [sp, #224]",
        "stp q16, q17, [sp, #256]",
        "stp q18, q19, [sp, #288]",
        "stp q20, q21, [sp, #320]",
        "stp q22, q23, [sp, #352]",
        "stp q24, q25, [sp, #384]",
        "stp q26, q27, [sp, #416]",
        "stp q28, q29, [sp, #448]",
        "stp q30, q31, [sp, #480]",
        "bl {address}",
        "mrs x1, TPIDR_EL0",
        "sub x0, x0, x1",
        "ldp q2, q3, [sp, #32]",
        "ldp q4, q5, [sp, #64]",
        "ldp q6, q7, [sp, #96]",
        "ldp q8, q9, [sp, #128]",
        "ldp q10, q11, [sp, #160]",
        "ldp q12, q13, [sp, #192]",
        "ldp q14, q15, [sp, #224]",
        "ldp q16, q17, [sp, #256]",
        "ldp q18, q19, [sp, #288]",
        "ldp q20, q21, [sp, #320]",
        "ldp q22, q23, [sp, #352]",
        "ldp q24, q25, [sp, #384]",
        "ldp q26, q27, [sp, #416]",
        "ldp q28, q29, [sp, #448]",
        "ldp q30, q31, [sp, #480]",
        "ldp q0, q1, [sp], #512",
        "ldp x5, x6, [sp, #16]",
        "ldp x7, x8, [sp, #32]",
        "ldp x9, x10, [sp, #48]",
        "ldp x11, x12, [sp, #64]",
        "ldp x13, x14, [sp, #80]",
        "ldp x15, x16, [sp, #96]",
        "ldp x17, x18, [sp, #112]",
        "ldp x29, x30, [sp], #144",
        "ldp x3, x4, [sp, #16]",
        "ldp x1, x2, [sp], #32",
        "ret",
        block_module = const core::mem::offset_of!(Block, module),
        block_data = const core::mem::offset_of!(Block, data),
        address = sym __tls_get_addr,
    )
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
        block.write(Block { end, next: ptr::null_mut(), module, data, len });
    }
    block
}

/// A destructor to run when the thread ends, and its argument.
type AtEnd = (unsafe extern "C" fn(*mut c_void), *mut c_void);

/// The calling thread's destructors, in pages of their own.
#[repr(C)]
struct AtEnds {
    list: *mut AtEnd,
    len: usize,
    /// How many there is room for.
    room: usize,
}

/// The loader has its own thread variable the way objects have theirs. All zeros is an empty list.
static AT_ENDS: Module = Module {
    start: ptr::without_provenance(align_of::<AtEnds>()),
    file_len: 0,
    mem_len: size_of::<AtEnds>(),
    align: align_of::<AtEnds>(),
};

/// Has `f` called with `argument` when the calling thread ends, before those that were there already.
/// Not zero if there is no memory for that. C++ calls this for `thread_local`, and std does.
///
/// # Safety
/// `f` can be called with `argument` in this thread at any later time.
pub unsafe extern "C" fn __cxa_thread_atexit_impl(
    f: unsafe extern "C" fn(*mut c_void),
    argument: *mut c_void,
    // An address in the object, which is never unloaded.
    _object: *mut c_void,
) -> c_int {
    // SAFETY: the variable is this thread's, and nothing called here uses it.
    unsafe {
        let index = Index { module: &AT_ENDS, offset: 0 };
        let all = &mut *__tls_get_addr(&index).cast::<AtEnds>();
        if all.len == all.room {
            let bytes = (2 * all.room * size_of::<AtEnd>()).max(PAGE);
            let r = abi::map(bytes, PROT_READ | PROT_WRITE);
            if r < 0 {
                return -1;
            }
            let list = ptr::with_exposed_provenance_mut::<AtEnd>(r as usize);
            if !all.list.is_null() {
                ptr::copy_nonoverlapping(all.list, list, all.len);
            }
            all.give_back();
            (all.list, all.room) = (list, bytes / size_of::<AtEnd>());
        }
        all.list.add(all.len).write((f, argument));
        all.len += 1;
    }
    0
}

impl AtEnds {
    /// # Safety
    /// The list is not used after this.
    unsafe fn give_back(&mut self) {
        if !self.list.is_null() {
            let bytes = (self.room * size_of::<AtEnd>()).next_multiple_of(PAGE);
            // SAFETY: these are the pages that were mapped for it.
            unsafe { abi::unmap(self.list.expose_provenance(), bytes) };
        }
    }
}

/// The last destructor of the calling thread, taken off the list.
fn last() -> Option<AtEnd> {
    let mut block = first();
    // SAFETY: the list is this thread's, and nobody else holds a reference into it.
    unsafe {
        while !block.is_null() && !ptr::eq((*block).module, &AT_ENDS) {
            block = (*block).next;
        }
        let all = block.as_ref()?.data.cast::<AtEnds>();
        (*all).len = (*all).len.checked_sub(1)?;
        Some((*all).list.add((*all).len).read())
    }
}

/// Runs the destructors that loaded objects have for the calling thread, and then gives its blocks
/// back. If a thread variable is used after that, it is made again, and std calls this again.
///
/// # Safety
/// The thread is about to end: nothing borrows its variables any more.
unsafe extern "C" fn end(block: *mut Block) {
    // SAFETY: std gives a block that this function was written in. Its value tells this loader's.
    let ours = unsafe { (*block).end };
    while let Some((f, argument)) = last() {
        // SAFETY: whoever registered it says so. It may use every thread variable and add more
        // destructors.
        unsafe { f(argument) };
    }
    // SAFETY: the caller's. Another loader's blocks stay, with a function of its own.
    unsafe {
        let mut others = ptr::null_mut();
        let mut block = first();
        while !block.is_null() {
            let next = (*block).next;
            if ptr::fn_addr_eq((*block).end, ours) {
                if ptr::eq((*block).module, &AT_ENDS) {
                    (*(*block).data.cast::<AtEnds>()).give_back();
                }
                abi::unmap(block.expose_provenance(), (*block).len);
            } else {
                (*block).next = others;
                others = block;
            }
            block = next;
        }
        set_first(others);
    }
}
