//! The ELF objects that a program is made of: the one the kernel started, and those that it has
//! loaded into itself since.
//!
//! The kernel knows of no loaded objects, so only their loader can list them. It does that with the
//! function that ELF systems have for it, `dl_iterate_phdr`, and gives that to the objects as well.
//! Where nobody has it, or it lacks this object, there is still what an object knows of itself.
use crate::ffi::{CStr, c_char, c_int, c_void};
use crate::ops::ControlFlow;
use crate::ptr;
use crate::sys::pal::linked;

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
pub struct Phdr {
    pub p_type: u32,
    pub p_flags: u32,
    pub p_offset: u64,
    pub p_vaddr: u64,
    pub p_paddr: u64,
    pub p_filesz: u64,
    pub p_memsz: u64,
    pub p_align: u64,
}

pub const PT_LOAD: u32 = 1;
pub const PT_GNU_EH_FRAME: u32 = 0x6474_e550;
const PF_W: u32 = 2;
const PF_R: u32 = 4;

/// `struct dl_phdr_info`, without its later fields.
#[repr(C)]
struct Info {
    dlpi_addr: u64,
    dlpi_name: *const c_char,
    dlpi_phdr: *const Phdr,
    dlpi_phnum: u16,
}

/// An object, which stays where it is until the program ends.
#[derive(Clone, Copy)]
pub struct Object {
    /// How far it is from the addresses in its headers.
    pub bias: usize,
    pub headers: &'static [Phdr],
    /// The path of its file. `None` for the program, and for an object that knows only itself.
    pub name: Option<&'static CStr>,
}

impl Object {
    /// The object that this copy of std is in. The linker defines `__ehdr_start` in each, and puts
    /// the program headers right behind it.
    pub fn this() -> Option<Object> {
        unsafe extern "C" {
            static __ehdr_start: Ehdr;
        }
        let ehdr = &raw const __ehdr_start;
        // SAFETY: both are at the start of the first segment, which is mapped readable for as long
        // as this code is.
        let headers = unsafe {
            let first = ehdr.cast::<u8>().add((*ehdr).e_phoff as usize).cast::<Phdr>();
            &*ptr::slice_from_raw_parts(first, (*ehdr).e_phnum as usize)
        };
        let first = headers.iter().find(|p| p.p_type == PT_LOAD && p.p_offset == 0)?;
        let bias = ehdr.addr().wrapping_sub(first.p_vaddr as usize);
        Some(Object { bias, headers, name: None })
    }

    pub fn address(&self, header: &Phdr) -> usize {
        self.bias.wrapping_add(header.p_vaddr as usize)
    }

    pub fn segments(&self) -> impl Iterator<Item = &'static Phdr> + use<> {
        self.headers.iter().filter(|p| p.p_type == PT_LOAD)
    }

    pub fn contains(&self, address: usize) -> bool {
        self.segments().any(|p| address.wrapping_sub(self.address(p)) < p.p_memsz as usize)
    }

    /// The beginning of its file as it is in memory: the file header, the program headers, and what
    /// else the linker put into the first segment. `None` if that can be written to.
    pub fn start(&self) -> Option<&'static [u8]> {
        let first = self.segments().find(|p| p.p_offset == 0)?;
        if first.p_flags & (PF_R | PF_W) != PF_R {
            return None;
        }
        let start = ptr::with_exposed_provenance(self.address(first));
        // SAFETY: the segment is mapped readable, and nobody writes to it.
        Some(unsafe { &*ptr::slice_from_raw_parts(start, first.p_filesz as usize) })
    }
}

/// Calls `f` with each object until it breaks off. It takes no lock and no memory: it is used while
/// a thread unwinds.
pub fn each<B>(mut f: impl FnMut(Object) -> ControlFlow<B>) -> Option<B> {
    type Callback = unsafe extern "C" fn(*const Info, usize, *mut c_void) -> c_int;
    unsafe extern "C" {
        #[linkage = "extern_weak"]
        static dl_iterate_phdr: Option<unsafe extern "C" fn(Callback, *mut c_void) -> c_int>;
    }

    struct State<F, B> {
        f: F,
        result: Option<B>,
    }

    unsafe extern "C" fn next<B, F: FnMut(Object) -> ControlFlow<B>>(
        info: *const Info,
        _: usize,
        state: *mut c_void,
    ) -> c_int {
        // SAFETY: the state is what `each` gives below, and nobody else uses it now. The
        // information is good for this call, and what it points to for as long as the object,
        // which stays.
        let (info, state) = unsafe { (&*info, &mut *state.cast::<State<F, B>>()) };
        if info.dlpi_phdr.is_null() {
            return 0;
        }
        let object = unsafe {
            Object {
                bias: info.dlpi_addr as usize,
                headers: &*ptr::slice_from_raw_parts(info.dlpi_phdr, info.dlpi_phnum.into()),
                name: (!info.dlpi_name.is_null())
                    .then(|| CStr::from_ptr(info.dlpi_name))
                    .filter(|name| !name.is_empty()),
            }
        };
        match (state.f)(object) {
            ControlFlow::Continue(()) => 0,
            ControlFlow::Break(b) => {
                state.result = Some(b);
                1
            }
        }
    }

    fn callback<B, F: FnMut(Object) -> ControlFlow<B>>(_: &State<F, B>) -> Callback {
        next::<B, F>
    }

    let this = Object::this();
    let mut listed = false;
    let mut state = State {
        f: |object: Object| {
            listed |= this.is_some_and(|this| {
                this.bias == object.bias && ptr::eq(this.headers, object.headers)
            });
            f(object)
        },
        result: None,
    };
    // SAFETY: the function of a loader or a C library, and what it asks for.
    unsafe {
        if let Some(iterate) = linked(&raw const dl_iterate_phdr) {
            iterate(callback(&state), (&raw mut state).cast());
        }
    }
    let result = state.result;
    if result.is_none()
        && !listed
        && let Some(this) = this
    {
        return f(this).break_value();
    }
    result
}
