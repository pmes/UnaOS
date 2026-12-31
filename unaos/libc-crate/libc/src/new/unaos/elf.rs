//! Header: `elf.h`

pub type Elf64_Addr = u64;
pub type Elf64_Half = u16;
pub type Elf64_Off = u64;
pub type Elf64_Word = u32;
pub type Elf64_Xword = u64;

s! {
    pub struct Elf64_Phdr {
        pub p_type: Elf64_Word,
        pub p_flags: Elf64_Word,
        pub p_offset: Elf64_Off,
        pub p_vaddr: Elf64_Addr,
        pub p_paddr: Elf64_Addr,
        pub p_filesz: Elf64_Xword,
        pub p_memsz: Elf64_Xword,
        pub p_align: Elf64_Xword,
    }
}

pub const PF_R: u32 = 0x4;
pub const PF_W: u32 = 0x2;
pub const PF_X: u32 = 0x1;
pub const PT_DYNAMIC: u32 = 2;
pub const PT_GNU_EH_FRAME: u32 = 0x6474e550;
pub const PT_GNU_PROPERTY: u32 = 0x6474e553;
pub const PT_GNU_RELRO: u32 = 0x6474e552;
pub const PT_GNU_STACK: u32 = 0x6474e551;
pub const PT_HIOS: u32 = 0x6fffffff;
pub const PT_HIPROC: u32 = 0x7fffffff;
pub const PT_INTERP: u32 = 3;
pub const PT_LOAD: u32 = 1;
pub const PT_LOOS: u32 = 0x60000000;
pub const PT_LOPROC: u32 = 0x70000000;
pub const PT_NOTE: u32 = 4;
pub const PT_NULL: u32 = 0;
pub const PT_PHDR: u32 = 6;
pub const PT_SHLIB: u32 = 5;
pub const PT_TLS: u32 = 7;
