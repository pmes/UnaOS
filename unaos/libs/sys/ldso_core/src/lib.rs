// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — shared-core
//!
//! SELFBUILD6 (rmbp-ledger B360): the ONE dynamic loader both rings link — the kernel's Linux ABI shim
//! (`arch/x86_64/linuxabi/ldso.rs`, over the process's VMAs) and the host runner (`src/bin/ldrun.rs`, over `mmap` on Linux).
//! It is not musl's `ld.so` (C; R79). The program's libc IS musl's static `libc.a`, relinked `-shared` as `libc.so`; this
//! core does the part `ld.so` would have done before entering it:
//!
//! * map the executable and every `DT_NEEDED` object (breadth-first, `DT_RPATH`/`DT_RUNPATH` with `$ORIGIN`, then the
//!   fulfiller's search list) at first-fit bases — ASLR is OFF; an `ET_EXEC` goes at its own addresses;
//! * resolve symbols by GNU hash (SysV hash as the fallback) with symbol versioning (`DT_VERSYM` / `DT_VERNEED` /
//!   `DT_VERDEF`) in load order, the loader's own table first;
//! * apply exactly the relocation types met so far (`RELATIVE GLOB_DAT JUMP_SLOT 64 TPOFF64 DTPMOD64 DTPOFF64 IRELATIVE`, and `DT_RELR`) and refuse
//!   every other one by name;
//! * lay out static TLS (variant II, [`tls`]) for every object in ONE synthetic `PT_TLS` that musl's static `__init_tls`
//!   reads from `AT_PHDR`;
//! * order constructors (dependencies first) and destructors (the reverse) for the ring-3 trampoline's start hook;
//! * keep the `dl_iterate_phdr` table and the `dlopen` / `dlsym` / `dlclose` / `dladdr` table.
//!
//! The ring-3 half is one page of position-independent machine code ([`tramp_bytes`], assembled from `src/tramp.S`)
//! plus one data page whose slots are the `DATA_*` offsets below.
//!
//! RELRO is given up by the program itself, from the trampoline (`start.rs`: the record). A `dlopen`ed object's TLS is filled by each
//! thread at its first use (`dl.rs`).
//!
//! Stays owed (said in the design doc): `dlclose` keeps the object mapped; no TLSDESC / COPY / TEXTREL (none in the payload).

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod dl;
pub mod elf;
mod start;
pub mod tls;
pub mod tramp_bytes;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use elf::*;

pub const PAGE: u64 = 4096;
pub const PROT_R: u32 = 1;
pub const PROT_W: u32 = 2;
pub const PROT_X: u32 = 4;

// ---- the trampoline's data page (offsets; `src/tramp.S` names them) ----
pub const DATA_REAL_MAIN: u64 = 0x00;
pub const DATA_LIBC_START: u64 = 0x08;
pub const DATA_INIT_LIST: u64 = 0x10;
pub const DATA_FINI_LIST: u64 = 0x18;
pub const DATA_ATEXIT: u64 = 0x20;
pub const DATA_G_OPEN: u64 = 0x28;
pub const DATA_G_SYM: u64 = 0x30;
pub const DATA_G_CLOSE: u64 = 0x38;
pub const DATA_ERRSTR: u64 = 0x40;
pub const DATA_OBJ_TAB: u64 = 0x48;
pub const DATA_OBJ_N: u64 = 0x50;
pub const DATA_PENDING: u64 = 0x58;
pub const DATA_G_ADDR: u64 = 0x60;
pub const DATA_REAL_ENTRY: u64 = 0x68;
/// The record the program's thread walked last (`start.rs`).
pub const DATA_WALK: u64 = 0x70;

/// `dlopen` flags the table honours.
pub const RTLD_GLOBAL: u64 = 0x100;
pub const RTLD_NOLOAD: u64 = 0x4;
/// `dlsym` pseudo-handles.
pub const RTLD_DEFAULT: u64 = 0;
pub const RTLD_NEXT: u64 = u64::MAX;
/// Set in what `dlsym` returns to the trampoline when it is the address of a resolver, still to be called (`t_dlsym`).
pub const DLSYM_RESOLVER: u64 = 1 << 62;

/// The kernel's private gate syscalls (the trampoline's `t_gate_*`).
pub const SYS_DLOPEN: u64 = 7504;
pub const SYS_DLSYM: u64 = 7505;
pub const SYS_DLCLOSE: u64 = 7506;
pub const SYS_DLADDR: u64 = 7507;

/// The names the loader itself defines, first in every lookup, and their trampoline entries.
pub const LOADER_SYMS: [(&[u8], u64); 8] = [
    (b"__libc_start_main", tramp_bytes::T_START_MAIN),
    (b"dlopen", tramp_bytes::T_DLOPEN),
    (b"dlsym", tramp_bytes::T_DLSYM),
    (b"dlclose", tramp_bytes::T_DLCLOSE),
    (b"dladdr", tramp_bytes::T_DLADDR),
    (b"dlerror", tramp_bytes::T_DLERROR),
    (b"__tls_get_addr", tramp_bytes::T_TLS_GET_ADDR),
    (b"dl_iterate_phdr", tramp_bytes::T_DL_ITERATE_PHDR),
];

/// The address space the loader works in. The kernel fulfils it over a process's VMAs; the host runner over `mmap`.
/// Metadata (headers, dynamic tables, relocations) is READ FROM THE FILE, never from the mapping, so a lazy mapping is
/// only faulted in where a relocation writes.
pub trait Space {
    type File: Clone;
    /// Open `path` for reading: `Ok(Some)` the handle and the file's size, `Ok(None)` when nothing usable is there (absent,
    /// not a file), `Err(why)` when it could not be read. BUSYLEFT (SR10242): a failed read was "absent", so the search
    /// moved on and loaded a same-named library from a LATER directory.
    fn open(&mut self, path: &[u8]) -> Result<Option<(Self::File, u64)>, String>;
    /// Read exactly `buf.len()` bytes at `off`.
    fn read_file(&mut self, f: &Self::File, off: u64, buf: &mut [u8]) -> bool;
    /// Reserve `len` bytes (page multiple): first fit, or exactly at `fixed`. The range is inaccessible until mapped.
    fn reserve(&mut self, len: u64, fixed: Option<u64>) -> Result<u64, String>;
    /// Map `len` bytes of `f` at file offset `off` (both page-aligned) privately at `va`, inside a reservation.
    fn map_file(&mut self, va: u64, len: u64, f: &Self::File, off: u64, prot: u32) -> bool;
    /// Map `len` zero bytes at `va`, inside a reservation (`prot` 0 = a hole: PROT_NONE).
    fn map_anon(&mut self, va: u64, len: u64, prot: u32) -> bool;
    /// Map one page of code (read + execute) at `va` holding `bytes`.
    fn map_code(&mut self, va: u64, bytes: &[u8]) -> bool;
    /// Store `data` at `va` as the loader (protection ignored: relocations land in RELRO before the program runs).
    fn write(&mut self, va: u64, data: &[u8]) -> bool;
    /// Load `out.len()` bytes from `va`.
    fn read(&mut self, va: u64, out: &mut [u8]) -> bool;
    /// The thread pointer of every running thread of the program; `None` = this host cannot say. Asked at the `dlopen` of an
    /// object that reads its TLS by the initial-exec model: its image must be in every thread before `dlopen` returns.
    fn thread_pointers(&mut self) -> Option<Vec<u64>> {
        None
    }
}

/// GNU hash table (`DT_GNU_HASH`), resident.
#[derive(Clone, Debug, Default)]
struct Gnu {
    nbuckets: u32,
    symoffset: u32,
    shift: u32,
    bloom: Vec<u64>,
    buckets: Vec<u32>,
    chain: Vec<u32>,
}

/// SysV hash table (`DT_HASH`), resident.
#[derive(Clone, Debug, Default)]
struct Sysv {
    buckets: Vec<u32>,
    chain: Vec<u32>,
}

/// One loaded object.
#[derive(Clone)]
pub struct Obj<F> {
    /// The path it was opened by.
    pub path: Vec<u8>,
    pub soname: Vec<u8>,
    pub file: F,
    pub ty: u16,
    /// Load bias (0 for `ET_EXEC`).
    pub base: u64,
    /// The mapped span `[lo, hi)`.
    pub lo: u64,
    pub hi: u64,
    pub phdrs: Vec<Phdr>,
    /// Where its program headers are in memory (the `dl_iterate_phdr` record's `dlpi_phdr`).
    pub phdr_va: u64,
    pub entry: u64,
    dynsym: Vec<u8>,
    dynstr: Vec<u8>,
    versym: Vec<u16>,
    gnu: Option<Gnu>,
    sysv: Option<Sysv>,
    /// (vd_ndx, name) of each version definition.
    verdef: Vec<(u16, Vec<u8>)>,
    /// (vna_other, name) of each version requirement.
    verneed: Vec<(u16, Vec<u8>)>,
    strtab_va: u64,
    rela: (u64, u64),
    relr: (u64, u64),
    jmprel: (u64, u64),
    init: u64,
    init_array: (u64, u64),
    fini: u64,
    fini_array: (u64, u64),
    needed: Vec<Vec<u8>>,
    rpath: Vec<Vec<u8>>,
    runpath: Vec<Vec<u8>>,
    /// Indices of its `DT_NEEDED` objects.
    pub deps: Vec<usize>,
    pub tls: Option<tls::Mod>,
    /// Distance of its TLS block below the thread pointer (TP offset = `-tls_dist`).
    pub tls_dist: u64,
    pub tls_id: u64,
    /// The record `__tls_get_addr` finds its block by when each thread copies the initial image in itself (`dl.rs`); 0 = the
    /// image is in the template, and in every thread.
    tls_rec: u64,
    /// It says (DF_STATIC_TLS) that some TLS is reached by the initial-exec model.
    static_tls: bool,
    /// Relocations applied in it.
    pub relocs: u64,
    pub relocated: bool,
    /// Its constructors already ran (or were handed to the trampoline).
    inited: bool,
    /// libc.so runs its own constructors from `__libc_start_main`.
    is_libc: bool,
    /// The root of the `dlopen` group it came in with (`usize::MAX` = the initial load).
    group: usize,
    refs: u32,
    /// Its path as a C string in the program's memory.
    name_va: u64,
}

/// What the program is entered with.
#[derive(Clone, Copy, Debug, Default)]
pub struct Start {
    /// `AT_ENTRY` / the jump target: the trampoline's `t_entry`, which walks the record and goes on to the program's own entry.
    pub entry: u64,
    /// `AT_PHDR` / `AT_PHNUM` / `AT_PHENT`: the SYNTHETIC table musl's static start-up reads (PT_PHDR, PT_TLS, PT_GNU_STACK).
    pub phdr: u64,
    pub phnum: u64,
    pub phent: u64,
    /// `AT_BASE`: the trampoline page (there is no separate interpreter image).
    pub tramp: u64,
}

/// The numbers the wire and the doc carry.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub objects: u64,
    pub pages_mapped: u64,
    pub relocs: u64,
    pub lookups: u64,
    pub file_bytes_read: u64,
    pub dlopens: u64,
}

/// The loader: the objects, the global scope, the trampoline and its arena.
#[derive(Clone)]
pub struct Loader<F> {
    pub objs: Vec<Obj<F>>,
    /// Lookup order (indices; the loader's own table precedes it).
    pub global: Vec<usize>,
    /// Directories searched after `DT_RPATH`/`DT_RUNPATH`.
    pub search: Vec<Vec<u8>>,
    pub tramp: u64,
    pub data: u64,
    arena: (u64, u64),
    tls_template: u64,
    tls_size: u64,
    tls_used: u64,
    tls_next_id: u64,
    /// Stores the program must do itself, for the next record: {slot, resolver, addend}.
    resolvers: Vec<[u64; 3]>,
    pub stats: Stats,
}

type R<T> = Result<T, String>;

fn s(b: &[u8]) -> &str {
    core::str::from_utf8(b).unwrap_or("?")
}

fn page_down(v: u64) -> u64 {
    v & !(PAGE - 1)
}
fn page_up(v: u64) -> u64 {
    (v + PAGE - 1) & !(PAGE - 1)
}

fn basename(p: &[u8]) -> &[u8] {
    match p.iter().rposition(|&c| c == b'/') {
        Some(i) => &p[i + 1..],
        None => p,
    }
}

fn dirname(p: &[u8]) -> &[u8] {
    match p.iter().rposition(|&c| c == b'/') {
        Some(0) => b"/",
        Some(i) => &p[..i],
        None => b".",
    }
}

impl<F: Clone> Loader<F> {
    pub fn new(search: Vec<Vec<u8>>) -> Self {
        Loader {
            objs: Vec::new(),
            global: Vec::new(),
            search,
            tramp: 0,
            data: 0,
            arena: (0, 0),
            tls_template: 0,
            tls_size: 0,
            tls_used: 0,
            tls_next_id: 1,
            resolvers: Vec::new(),
            stats: Stats::default(),
        }
    }

    // ---------------------------------------------------------------------------------------------
    // reading the file
    // ---------------------------------------------------------------------------------------------

    fn fread<S: Space<File = F>>(&mut self, sp: &mut S, f: &F, off: u64, len: u64) -> R<Vec<u8>> {
        if len > (256 << 20) {
            return Err(format!("table of {} bytes refused", len));
        }
        let mut v = vec![0u8; len as usize];
        if !sp.read_file(f, off, &mut v) {
            return Err(format!("read of {} bytes at {} failed", len, off));
        }
        self.stats.file_bytes_read += len;
        Ok(v)
    }

    /// `len` bytes of the object at link-time address `vaddr`, from the file.
    fn vread<S: Space<File = F>>(&mut self, sp: &mut S, f: &F, phdrs: &[Phdr], vaddr: u64, len: u64) -> R<Vec<u8>> {
        let off = file_off(phdrs, vaddr, len).ok_or_else(|| format!("vaddr {:#x}+{} is not in the file", vaddr, len))?;
        self.fread(sp, f, off, len)
    }

    // ---------------------------------------------------------------------------------------------
    // mapping one object
    // ---------------------------------------------------------------------------------------------

    /// Map the object at `path` and read its dynamic tables. Returns its index.
    pub fn map_object<S: Space<File = F>>(&mut self, sp: &mut S, path: &[u8], file: F, size: u64) -> R<usize> {
        let mut head = self.fread(sp, &file, 0, size.min(PAGE))?;
        let need = head_len(&head).map_err(|e| format!("{}: {}", s(path), e))?;
        let phoff = u64_at(&head, 32).unwrap_or(0);
        if need > head.len() as u64 {
            if need > size || need - phoff > 65536 {
                return Err(format!("{}: program-header table out of range", s(path)));
            }
            // The table may be anywhere in the file (BOLT leaves it in the segment it added, 92 MB into rustc's driver): `parse` is
            // given the header with the table right behind it.
            let table = self.fread(sp, &file, phoff, need - phoff)?;
            head.truncate(64);
            head[32..40].copy_from_slice(&64u64.to_le_bytes());
            head.extend_from_slice(&table);
        }
        let mut eh = parse(&head, size).map_err(|e| format!("{}: {}", s(path), e))?;
        eh.phoff = phoff;
        let loads: Vec<Phdr> = eh.phdrs.iter().copied().filter(|p| p.ty == PT_LOAD).collect();
        let lo = loads.iter().map(|p| page_down(p.vaddr)).min().unwrap_or(0);
        let hi = loads.iter().map(|p| page_up(p.vaddr + p.memsz)).max().unwrap_or(0);
        // Segments must not share a page (lld and the payload never do; a shared page would need an eager merge).
        let mut spans: Vec<(u64, u64)> = loads.iter().map(|p| (page_down(p.vaddr), page_up(p.vaddr + p.memsz))).collect();
        spans.sort();
        for w in spans.windows(2) {
            if w[1].0 < w[0].1 {
                return Err(format!("{}: two PT_LOAD segments share a page", s(path)));
            }
        }
        let fixed = if eh.ty == ET_EXEC { Some(lo) } else { None };
        let at = sp.reserve(hi - lo, fixed).map_err(|e| format!("{}: {}", s(path), e))?;
        let base = if eh.ty == ET_EXEC { 0 } else { at - lo };
        // Segments, then the holes between them (PROT_NONE, owned by the object).
        let mut cur = lo;
        for &(a, b) in &spans {
            if a > cur && !sp.map_anon(base + cur, a - cur, 0) {
                return Err(format!("{}: hole mapping failed", s(path)));
            }
            cur = cur.max(b);
        }
        for p in &loads {
            let prot = (if p.flags & PF_R != 0 { PROT_R } else { 0 })
                | (if p.flags & PF_W != 0 { PROT_W } else { 0 })
                | (if p.flags & PF_X != 0 { PROT_X } else { 0 });
            let fstart = page_down(p.vaddr);
            let fend = p.vaddr + p.filesz;
            let mend = page_up(p.vaddr + p.memsz);
            let file_pages_end = if p.filesz > 0 { page_up(fend) } else { fstart };
            if file_pages_end > fstart {
                if !sp.map_file(base + fstart, file_pages_end - fstart, &file, page_down(p.off), prot) {
                    return Err(format!("{}: segment mapping failed at {:#x}", s(path), base + fstart));
                }
                // The page holding the file bytes' end: what follows them in the file is other sections, never .bss.
                if p.memsz > p.filesz && fend & (PAGE - 1) != 0 {
                    let z = vec![0u8; (file_pages_end - fend) as usize];
                    if !sp.write(base + fend, &z) {
                        return Err(format!("{}: .bss head zeroing failed", s(path)));
                    }
                }
            }
            if mend > file_pages_end && !sp.map_anon(base + file_pages_end, mend - file_pages_end, prot) {
                return Err(format!("{}: .bss mapping failed", s(path)));
            }
        }
        self.stats.pages_mapped += (hi - lo) / PAGE;
        self.stats.objects += 1;
        // Program headers in memory: where a segment holds them, else a copy (dl_iterate_phdr's callers read them).
        let mut phdr_va = match eh.phdrs.iter().find(|p| p.ty == PT_PHDR) {
            Some(p) => base + p.vaddr,
            None => loads
                .iter()
                .find(|p| eh.phoff >= p.off && eh.phoff + eh.phnum as u64 * 56 <= p.off + p.filesz)
                .map(|p| base + p.vaddr + (eh.phoff - p.off))
                .unwrap_or(0),
        };
        if phdr_va == 0 {
            let at = u64_at(&head, 32).unwrap_or(0) as usize;
            phdr_va = self.put(sp, &head[at..at + eh.phdrs.len() * 56], 8)?;
        }
        let mut o = Obj {
            path: path.to_vec(),
            soname: Vec::new(),
            file: file.clone(),
            ty: eh.ty,
            base,
            lo: base + lo,
            hi: base + hi,
            phdrs: eh.phdrs.clone(),
            phdr_va,
            entry: base + eh.entry,
            dynsym: Vec::new(),
            dynstr: Vec::new(),
            versym: Vec::new(),
            gnu: None,
            sysv: None,
            verdef: Vec::new(),
            verneed: Vec::new(),
            strtab_va: 0,
            rela: (0, 0),
            relr: (0, 0),
            jmprel: (0, 0),
            init: 0,
            init_array: (0, 0),
            fini: 0,
            fini_array: (0, 0),
            needed: Vec::new(),
            rpath: Vec::new(),
            runpath: Vec::new(),
            deps: Vec::new(),
            tls: None,
            tls_dist: 0,
            tls_id: 0,
            tls_rec: 0,
            static_tls: false,
            relocs: 0,
            relocated: false,
            inited: false,
            is_libc: false,
            group: usize::MAX,
            refs: 1,
            name_va: 0,
        };
        if let Some(t) = eh.phdrs.iter().find(|p| p.ty == PT_TLS) {
            o.tls = Some(tls::Mod { vaddr: t.vaddr, filesz: t.filesz, memsz: t.memsz, align: t.align });
        }
        if let Some(d) = eh.phdrs.iter().find(|p| p.ty == PT_DYNAMIC) {
            self.read_dynamic(sp, &mut o, d.off, d.filesz)?;
        }
        self.objs.push(o);
        Ok(self.objs.len() - 1)
    }

    fn read_dynamic<S: Space<File = F>>(&mut self, sp: &mut S, o: &mut Obj<F>, off: u64, len: u64) -> R<()> {
        let d = self.fread(sp, &o.file.clone(), off, len)?;
        let mut tags: Vec<(u64, u64)> = Vec::new();
        let mut i = 0;
        while i + 16 <= d.len() {
            let t = u64_at(&d, i).unwrap_or(0);
            let v = u64_at(&d, i + 8).unwrap_or(0);
            if t == DT_NULL {
                break;
            }
            tags.push((t, v));
            i += 16;
        }
        let get = |t: u64| tags.iter().find(|x| x.0 == t).map(|x| x.1);
        let p = o.path.clone();
        if get(DT_TEXTREL).is_some() || get(DT_FLAGS).is_some_and(|f| f & DF_TEXTREL != 0) {
            return Err(format!("{}: text relocations refused", s(&p)));
        }
        if get(DT_REL).is_some() {
            return Err(format!("{}: DT_REL refused (x86-64 is RELA)", s(&p)));
        }
        if get(DT_RELRENT).is_some_and(|e| e != 8) || get(DT_RELAENT).is_some_and(|e| e != 24) || get(DT_SYMENT).is_some_and(|e| e != 24) {
            return Err(format!("{}: odd RELAENT/RELRENT/SYMENT", s(&p)));
        }
        o.static_tls = get(DT_FLAGS).is_some_and(|f| f & DF_STATIC_TLS != 0);
        let phdrs = o.phdrs.clone();
        let f = o.file.clone();
        let strtab = get(DT_STRTAB).ok_or_else(|| format!("{}: no DT_STRTAB", s(&p)))?;
        let strsz = get(DT_STRSZ).unwrap_or(0);
        o.dynstr = self.vread(sp, &f, &phdrs, strtab, strsz)?;
        o.strtab_va = o.base + strtab;
        let symtab = get(DT_SYMTAB).ok_or_else(|| format!("{}: no DT_SYMTAB", s(&p)))?;
        // The symbol count: from the GNU hash chains, else the SysV hash's nchain.
        let mut nsyms = 0u64;
        if let Some(gh) = get(DT_GNU_HASH) {
            let h = self.vread(sp, &f, &phdrs, gh, 16)?;
            let (nb, so, bs, sh) = (u32_at(&h, 0).unwrap(), u32_at(&h, 4).unwrap(), u32_at(&h, 8).unwrap(), u32_at(&h, 12).unwrap());
            if nb == 0 || bs == 0 || !bs.is_power_of_two() {
                return Err(format!("{}: bad DT_GNU_HASH", s(&p)));
            }
            let body = self.vread(sp, &f, &phdrs, gh + 16, bs as u64 * 8 + nb as u64 * 4)?;
            let bloom: Vec<u64> = (0..bs as usize).map(|k| u64_at(&body, k * 8).unwrap()).collect();
            let buckets: Vec<u32> = (0..nb as usize).map(|k| u32_at(&body, bs as usize * 8 + k * 4).unwrap()).collect();
            let chain_va = gh + 16 + bs as u64 * 8 + nb as u64 * 4;
            let maxb = buckets.iter().copied().max().unwrap_or(0);
            let mut chain = Vec::new();
            if maxb >= so {
                // Chains run from symoffset to the end of the last bucket's chain.
                let mut n = (maxb - so) as u64;
                let mut buf = self.vread(sp, &f, &phdrs, chain_va, (n + 1) * 4)?;
                loop {
                    let v = u32_at(&buf, n as usize * 4).unwrap();
                    if v & 1 != 0 {
                        break;
                    }
                    n += 1;
                    if (n as usize + 1) * 4 > buf.len() {
                        // Read on in steps, never past the segment's file bytes.
                        let at = chain_va + buf.len() as u64;
                        let left = phdrs
                            .iter()
                            .filter(|q| q.ty == PT_LOAD && at >= q.vaddr && at < q.vaddr + q.filesz)
                            .map(|q| q.vaddr + q.filesz - at)
                            .next()
                            .unwrap_or(0)
                            & !3;
                        if left == 0 || buf.len() > (1 << 24) {
                            return Err(format!("{}: GNU hash chain runs off", s(&p)));
                        }
                        let more = self.vread(sp, &f, &phdrs, at, left.min(4096))?;
                        buf.extend_from_slice(&more);
                    }
                }
                chain = (0..=n as usize).map(|k| u32_at(&buf, k * 4).unwrap()).collect();
                nsyms = so as u64 + n + 1;
            } else {
                nsyms = so as u64;
            }
            o.gnu = Some(Gnu { nbuckets: nb, symoffset: so, shift: sh, bloom, buckets, chain });
        }
        if let Some(hh) = get(DT_HASH) {
            let h = self.vread(sp, &f, &phdrs, hh, 8)?;
            let (nb, nc) = (u32_at(&h, 0).unwrap() as u64, u32_at(&h, 4).unwrap() as u64);
            if o.gnu.is_none() {
                let body = self.vread(sp, &f, &phdrs, hh + 8, (nb + nc) * 4)?;
                let buckets = (0..nb as usize).map(|k| u32_at(&body, k * 4).unwrap()).collect();
                let chain = (0..nc as usize).map(|k| u32_at(&body, (nb as usize + k) * 4).unwrap()).collect();
                o.sysv = Some(Sysv { buckets, chain });
            }
            nsyms = nsyms.max(nc);
        }
        if nsyms == 0 && o.gnu.is_none() && o.sysv.is_none() {
            // No hash table: the symbols still serve this object's own relocations (count bounded by the strtab start).
            if strtab > symtab {
                nsyms = (strtab - symtab) / 24;
            }
        }
        o.dynsym = self.vread(sp, &f, &phdrs, symtab, nsyms * 24)?;
        if let Some(vs) = get(DT_VERSYM) {
            let b = self.vread(sp, &f, &phdrs, vs, nsyms * 2)?;
            o.versym = (0..nsyms as usize).map(|k| u16_at(&b, k * 2).unwrap()).collect();
        }
        if let (Some(vd), Some(n)) = (get(DT_VERDEF), get(DT_VERDEFNUM)) {
            let mut at = vd;
            for _ in 0..n.min(4096) {
                let e = self.vread(sp, &f, &phdrs, at, 20)?;
                let ndx = u16_at(&e, 4).unwrap();
                let aux = u32_at(&e, 12).unwrap() as u64;
                let next = u32_at(&e, 16).unwrap() as u64;
                let a = self.vread(sp, &f, &phdrs, at + aux, 8)?;
                let name = cstr(&o.dynstr, u32_at(&a, 0).unwrap() as usize).to_vec();
                o.verdef.push((ndx, name));
                if next == 0 {
                    break;
                }
                at += next;
            }
        }
        if let (Some(vn), Some(n)) = (get(DT_VERNEED), get(DT_VERNEEDNUM)) {
            let mut at = vn;
            for _ in 0..n.min(4096) {
                let e = self.vread(sp, &f, &phdrs, at, 16)?;
                let cnt = u16_at(&e, 2).unwrap();
                let aux = u32_at(&e, 8).unwrap() as u64;
                let next = u32_at(&e, 12).unwrap() as u64;
                let mut a_at = at + aux;
                for _ in 0..cnt {
                    let a = self.vread(sp, &f, &phdrs, a_at, 16)?;
                    let other = u16_at(&a, 6).unwrap();
                    let name = cstr(&o.dynstr, u32_at(&a, 8).unwrap() as usize).to_vec();
                    o.verneed.push((other, name));
                    let an = u32_at(&a, 12).unwrap() as u64;
                    if an == 0 {
                        break;
                    }
                    a_at += an;
                }
                if next == 0 {
                    break;
                }
                at += next;
            }
        }
        let str_of = |v: u64, o: &Obj<F>| cstr(&o.dynstr, v as usize).to_vec();
        for &(t, v) in &tags {
            match t {
                DT_NEEDED => {
                    let n = str_of(v, o);
                    o.needed.push(n);
                }
                DT_SONAME => o.soname = str_of(v, o),
                DT_RPATH => o.rpath = str_of(v, o).split(|&c| c == b':').map(|x| x.to_vec()).collect(),
                DT_RUNPATH => o.runpath = str_of(v, o).split(|&c| c == b':').map(|x| x.to_vec()).collect(),
                _ => {}
            }
        }
        o.relr = (get(DT_RELR).unwrap_or(0), get(DT_RELRSZ).unwrap_or(0));
        o.rela = (get(DT_RELA).unwrap_or(0), get(DT_RELASZ).unwrap_or(0));
        if get(DT_JMPREL).is_some() {
            if get(DT_PLTREL).is_some_and(|k| k != DT_RELA) {
                return Err(format!("{}: DT_PLTREL is not RELA", s(&p)));
            }
            o.jmprel = (get(DT_JMPREL).unwrap_or(0), get(DT_PLTRELSZ).unwrap_or(0));
        }
        o.init = get(DT_INIT).map_or(0, |v| o.base + v);
        o.fini = get(DT_FINI).map_or(0, |v| o.base + v);
        o.init_array = (get(DT_INIT_ARRAY).map_or(0, |v| o.base + v), get(DT_INIT_ARRAYSZ).unwrap_or(0) / 8);
        o.fini_array = (get(DT_FINI_ARRAY).map_or(0, |v| o.base + v), get(DT_FINI_ARRAYSZ).unwrap_or(0) / 8);
        Ok(())
    }

    // ---------------------------------------------------------------------------------------------
    // finding and loading dependencies
    // ---------------------------------------------------------------------------------------------

    fn loaded(&self, name: &[u8]) -> Option<usize> {
        self.objs.iter().position(|o| o.soname == name || o.path == name || (!name.contains(&b'/') && basename(&o.path) == name))
    }

    /// BUSYLEFT (SR10242): `Err` at the FIRST candidate that could not be read — the search never continues past it.
    fn find_lib<S: Space<File = F>>(&self, sp: &mut S, name: &[u8], needer: usize) -> R<Option<(Vec<u8>, F, u64)>> {
        if name.contains(&b'/') {
            return Ok(sp.open(name)?.map(|(f, n)| (name.to_vec(), f, n)));
        }
        let mut dirs: Vec<Vec<u8>> = Vec::new();
        let expand = |d: &[u8], who: &Obj<F>| -> Vec<u8> {
            let mut out = Vec::new();
            let origin = dirname(&who.path);
            let mut i = 0;
            while i < d.len() {
                if d[i..].starts_with(b"$ORIGIN") {
                    out.extend_from_slice(origin);
                    i += 7;
                } else if d[i..].starts_with(b"${ORIGIN}") {
                    out.extend_from_slice(origin);
                    i += 9;
                } else {
                    out.push(d[i]);
                    i += 1;
                }
            }
            out
        };
        let n = &self.objs[needer];
        if n.runpath.is_empty() {
            for d in &n.rpath {
                dirs.push(expand(d, n));
            }
            if needer != 0 && !self.objs.is_empty() && self.objs[0].runpath.is_empty() {
                for d in &self.objs[0].rpath {
                    dirs.push(expand(d, &self.objs[0]));
                }
            }
        } else {
            for d in &n.runpath {
                dirs.push(expand(d, n));
            }
        }
        dirs.extend(self.search.iter().cloned());
        for d in dirs {
            let mut p = d.clone();
            if !p.ends_with(b"/") {
                p.push(b'/');
            }
            p.extend_from_slice(name);
            if let Some((f, size)) = sp.open(&p)? {
                return Ok(Some((p, f, size)));
            }
        }
        Ok(None)
    }

    /// Load every `DT_NEEDED` of `from..` breadth-first (new objects join `group`).
    fn load_deps<S: Space<File = F>>(&mut self, sp: &mut S, from: usize, group: usize) -> R<()> {
        let mut q = from;
        while q < self.objs.len() {
            let needed = self.objs[q].needed.clone();
            for n in needed {
                let idx = match self.loaded(&n) {
                    Some(i) => {
                        if self.objs[i].group != usize::MAX && group != self.objs[i].group {
                            self.objs[i].refs += 1;
                        }
                        i
                    }
                    None => {
                        let (p, f, size) = self.find_lib(sp, &n, q)?.ok_or_else(|| {
                            format!("{}: needed {} not found (search: {})", s(&self.objs[q].path), s(&n), self.search_str())
                        })?;
                        let i = self.map_object(sp, &p, f, size)?;
                        self.objs[i].group = group;
                        i
                    }
                };
                if !self.objs[q].deps.contains(&idx) {
                    self.objs[q].deps.push(idx);
                }
            }
            q += 1;
        }
        Ok(())
    }

    fn search_str(&self) -> String {
        let mut o = String::new();
        for (i, d) in self.search.iter().enumerate() {
            if i > 0 {
                o.push(':');
            }
            o.push_str(s(d));
        }
        o
    }

    // ---------------------------------------------------------------------------------------------
    // symbols
    // ---------------------------------------------------------------------------------------------

    /// The version a reference at `idx` in `o` requires (`None` = unversioned).
    fn want_version(o: &Obj<F>, idx: usize) -> Option<&[u8]> {
        let v = *o.versym.get(idx)? & 0x7FFF;
        if v <= 1 {
            return None;
        }
        // One numbering for both: a symbol it needs from another object, or one of its own that it reaches through its GOT.
        o.verneed.iter().chain(&o.verdef).find(|x| x.0 == v).map(|x| x.1.as_slice())
    }

    fn version_ok(o: &Obj<F>, i: usize, want: Option<&[u8]>) -> bool {
        let Some(&vs) = o.versym.get(i) else { return true };
        let idx = vs & 0x7FFF;
        match want {
            None => vs & 0x8000 == 0,
            Some(w) => {
                if idx <= 1 {
                    return true;
                }
                match o.verdef.iter().find(|x| x.0 == idx) {
                    Some((_, n)) => n.as_slice() == w,
                    None => true,
                }
            }
        }
    }

    /// The defined symbol `name` in object `oi` (index into its dynsym).
    fn find_in(&self, oi: usize, name: &[u8], gh: u32, eh: u32, want: Option<&[u8]>) -> Option<usize> {
        let o = &self.objs[oi];
        let check = |i: usize| -> bool {
            let Some(sym) = Sym::at(&o.dynsym, i) else { return false };
            sym.defined() && cstr(&o.dynstr, sym.name as usize) == name && Self::version_ok(o, i, want)
        };
        if let Some(g) = &o.gnu {
            let bits = 64u32;
            let word = g.bloom[((gh / bits) as usize) & (g.bloom.len() - 1)];
            let mask = (1u64 << (gh % bits)) | (1u64 << ((gh >> g.shift) % bits));
            if word & mask != mask {
                return None;
            }
            let mut i = g.buckets[(gh % g.nbuckets) as usize];
            if i < g.symoffset {
                return None;
            }
            loop {
                let ch = *g.chain.get((i - g.symoffset) as usize)?;
                if (ch | 1) == (gh | 1) && check(i as usize) {
                    return Some(i as usize);
                }
                if ch & 1 != 0 {
                    return None;
                }
                i += 1;
            }
        }
        if let Some(h) = &o.sysv {
            if h.buckets.is_empty() {
                return None;
            }
            let mut i = h.buckets[(eh as usize) % h.buckets.len()];
            let mut guard = 0;
            while i != 0 && guard < h.chain.len() + 1 {
                if check(i as usize) {
                    return Some(i as usize);
                }
                i = *h.chain.get(i as usize)?;
                guard += 1;
            }
            return None;
        }
        (0..o.dynsym.len() / 24).find(|&i| check(i))
    }

    /// The scope a reference from object `oi` searches after the global one: its `dlopen` group, breadth-first.
    fn group_scope(&self, root: usize) -> Vec<usize> {
        let mut out = vec![root];
        let mut q = 0;
        while q < out.len() {
            for &d in &self.objs[out[q]].deps {
                if !out.contains(&d) {
                    out.push(d);
                }
            }
            q += 1;
        }
        out
    }

    /// Resolve `name` (version `want`) in `scope`; the loader's own table first unless `skip_loader`.
    /// `Some((usize::MAX, addr, sym))` is a loader symbol.
    fn lookup(&mut self, scope: &[usize], name: &[u8], want: Option<&[u8]>, skip_loader: bool) -> Option<(usize, u64, Sym)> {
        self.stats.lookups += 1;
        if !skip_loader && self.tramp != 0 {
            if let Some(&(_, off)) = LOADER_SYMS.iter().find(|x| x.0 == name) {
                return Some((usize::MAX, self.tramp + off, Sym::default()));
            }
        }
        let gh = gnu_hash(name);
        let eh = elf_hash(name);
        for &oi in scope {
            if let Some(i) = self.find_in(oi, name, gh, eh, want) {
                let sym = Sym::at(&self.objs[oi].dynsym, i).unwrap_or_default();
                let addr = if sym.kind() == STT_TLS { sym.value } else { self.objs[oi].base + sym.value };
                return Some((oi, addr, sym));
            }
        }
        None
    }

    // ---------------------------------------------------------------------------------------------
    // relocation
    // ---------------------------------------------------------------------------------------------

    fn relocate<S: Space<File = F>>(&mut self, sp: &mut S, oi: usize) -> R<()> {
        if self.objs[oi].relocated {
            return Ok(());
        }
        let mut scope = self.global.clone();
        let g = self.objs[oi].group;
        if g != usize::MAX {
            for x in self.group_scope(g) {
                if !scope.contains(&x) {
                    scope.push(x);
                }
            }
        }
        let nsyms = self.objs[oi].dynsym.len() / 24;
        // Per symbol index: (defining object or usize::MAX for the loader / u32::MAX-ish for unresolved weak, value, is it a resolver).
        let mut cache: Vec<Option<(usize, u64, bool)>> = vec![None; nsyms];
        let base = self.objs[oi].base;
        let f = self.objs[oi].file.clone();
        let phdrs = self.objs[oi].phdrs.clone();
        let path = self.objs[oi].path.clone();
        let tables = [self.objs[oi].rela, self.objs[oi].jmprel];
        const CHUNK: u64 = 2730;
        let mut n = self.relocate_relr(sp, oi)?;
        for (va, size) in tables {
            if size == 0 {
                continue;
            }
            let off = file_off(&phdrs, va, size).ok_or_else(|| format!("{}: relocation table not in the file", s(&path)))?;
            let total = size / 24;
            let mut k = 0u64;
            while k < total {
                let cnt = (total - k).min(CHUNK);
                let buf = self.fread(sp, &f, off + k * 24, cnt * 24)?;
                for e in 0..cnt as usize {
                    let r_off = u64_at(&buf, e * 24).unwrap();
                    let info = u64_at(&buf, e * 24 + 8).unwrap();
                    let addend = u64_at(&buf, e * 24 + 16).unwrap();
                    let t = (info & 0xFFFF_FFFF) as u32;
                    let si = (info >> 32) as usize;
                    let at = base + r_off;
                    let val: u64 = match t {
                        R_X86_64_NONE => continue,
                        R_X86_64_RELATIVE => base.wrapping_add(addend),
                        R_X86_64_IRELATIVE => {
                            self.resolvers.push([at, base.wrapping_add(addend), 0]);
                            n += 1;
                            continue;
                        }
                        R_X86_64_64 | R_X86_64_GLOB_DAT | R_X86_64_JUMP_SLOT | R_X86_64_DTPMOD64 | R_X86_64_DTPOFF64 | R_X86_64_TPOFF64 => {
                            let (def, sval, resolver) = if si == 0 {
                                (oi, 0, false)
                            } else {
                                match cache.get(si).copied().flatten() {
                                    Some(c) => c,
                                    None => {
                                        let c = self.resolve_sym(oi, si, &scope)?;
                                        if si < cache.len() {
                                            cache[si] = Some(c);
                                        }
                                        c
                                    }
                                }
                            };
                            if resolver {
                                // An indirect function: what the slot gets is the answer of a call only the program can make.
                                let add = match t {
                                    R_X86_64_64 => addend,
                                    R_X86_64_GLOB_DAT | R_X86_64_JUMP_SLOT => 0,
                                    _ => return Err(format!("{}: TLS relocation against an indirect function", s(&path))),
                                };
                                self.resolvers.push([at, sval, add]);
                                n += 1;
                                continue;
                            }
                            match t {
                                R_X86_64_64 => sval.wrapping_add(addend),
                                R_X86_64_GLOB_DAT | R_X86_64_JUMP_SLOT => sval,
                                R_X86_64_DTPMOD64 => {
                                    // The loader's own __tls_get_addr reads this slot: the module's TP offset (never positive), or its
                                    // record's address; not an id.
                                    let d = self.tls_def(def, &path)?;
                                    match self.objs[def].tls_rec {
                                        0 => 0u64.wrapping_sub(d),
                                        rec => rec,
                                    }
                                }
                                R_X86_64_DTPOFF64 => {
                                    self.tls_def(def, &path)?;
                                    sval.wrapping_add(addend)
                                }
                                _ => {
                                    let d = self.tls_def(def, &path)?;
                                    if self.objs[def].tls_rec != 0 {
                                        return Err(format!("{}: initial-exec access to the TLS of {}, which each thread fills at its first use", s(&path), s(&self.objs[def].path)));
                                    }
                                    sval.wrapping_add(addend).wrapping_sub(d)
                                }
                            }
                        }
                        other => {
                            return Err(format!("{}: relocation R_X86_64_{} ({}) refused — not in the probed set", s(&path), rel_name(other), other));
                        }
                    };
                    if !sp.write(at, &val.to_le_bytes()) {
                        return Err(format!("{}: relocation store at {:#x} failed", s(&path), at));
                    }
                    n += 1;
                }
                k += cnt;
            }
        }
        self.objs[oi].relocs = n;
        self.objs[oi].relocated = true;
        self.stats.relocs += n;
        Ok(())
    }

    /// DT_RELR: RELATIVE relocations whose addend is the word in place, packed. An even entry is an address: that word, and the next is
    /// where the bitmaps go on; an odd entry is a bitmap of the 63 words from there.
    fn relocate_relr<S: Space<File = F>>(&mut self, sp: &mut S, oi: usize) -> R<u64> {
        let o = &self.objs[oi];
        let (base, f, phdrs, path, (va, size)) = (o.base, o.file.clone(), o.phdrs.clone(), o.path.clone(), o.relr);
        if size == 0 {
            return Ok(0);
        }
        let table = self.vread(sp, &f, &phdrs, va, size & !7)?;
        let (mut n, mut at) = (0u64, 0u64);
        let mut add = |a: u64| -> R<()> {
            let mut w = [0u8; 8];
            if !sp.read(a, &mut w) || !sp.write(a, &u64::from_le_bytes(w).wrapping_add(base).to_le_bytes()) {
                return Err(format!("{}: relocation store at {:#x} failed", s(&path), a));
            }
            n += 1;
            Ok(())
        };
        for e in table.chunks_exact(8).filter_map(|c| u64_at(c, 0)) {
            if e & 1 == 0 {
                at = base.wrapping_add(e);
                add(at)?;
                at = at.wrapping_add(8);
            } else {
                for k in (0..63).filter(|k| e >> (k + 1) & 1 != 0) {
                    add(at.wrapping_add(k * 8))?;
                }
                at = at.wrapping_add(63 * 8);
            }
        }
        Ok(n)
    }

    /// The TLS distance of the module defining a TLS reference.
    fn tls_def(&self, def: usize, path: &[u8]) -> R<u64> {
        match self.objs.get(def) {
            Some(o) if o.tls.is_some() => Ok(o.tls_dist),
            _ => Err(format!("{}: TLS relocation against a module without PT_TLS", s(path))),
        }
    }

    /// Resolve symbol `si` of object `oi`: (defining object, value, is the value the address of an indirect function's resolver).
    /// TLS values are the symbol's offset in its block.
    fn resolve_sym(&mut self, oi: usize, si: usize, scope: &[usize]) -> R<(usize, u64, bool)> {
        let o = &self.objs[oi];
        let sym = Sym::at(&o.dynsym, si).ok_or_else(|| format!("{}: symbol index {} out of range", s(&o.path), si))?;
        let name = cstr(&o.dynstr, sym.name as usize).to_vec();
        if sym.bind() == STB_LOCAL && sym.shndx != SHN_UNDEF {
            let v = if sym.kind() == STT_TLS { sym.value } else { o.base + sym.value };
            return Ok((oi, v, sym.kind() == STT_GNU_IFUNC));
        }
        let want = Self::want_version(o, si).map(|w| w.to_vec());
        match self.lookup(scope, &name, want.as_deref(), false) {
            Some((d, v, def)) => Ok((d, v, def.kind() == STT_GNU_IFUNC)),
            None if sym.bind() == STB_WEAK => Ok((oi, 0, false)),
            None => Err(format!(
                "{}: undefined symbol {}{}{}",
                s(&self.objs[oi].path),
                s(&name),
                if want.is_some() { "@" } else { "" },
                want.as_deref().map_or("", s)
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes() {
        assert_eq!(gnu_hash(b""), 5381);
        assert_eq!(gnu_hash(b"printf"), 0x156b_2bb8);
        assert_eq!(elf_hash(b"printf"), 0x0779_05a6);
        assert_eq!(elf_hash(b"GCC_3.0"), 0x0b79_2650);
    }

    #[test]
    fn paths() {
        assert_eq!(basename(b"/a/b/c.so"), b"c.so");
        assert_eq!(dirname(b"/a/b/c.so"), b"/a/b");
        assert_eq!(dirname(b"c.so"), b".");
    }

    #[test]
    fn loader_syms_point_into_the_page() {
        for (_, off) in LOADER_SYMS {
            assert!((off as usize) < tramp_bytes::TRAMP_CODE.len());
        }
    }
}
