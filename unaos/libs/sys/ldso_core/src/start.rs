// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — shared-core
//!
//! What the program is started with: the loader's memory in it (the arena), the TLS template, the constructor and destructor lists,
//! the `dl_iterate_phdr` table, and `load_program`, which puts them together and hands over to the trampoline.
//!
//! The RECORD (LDSORELRO, SR2138). What is left to do in the program itself, before any of its code runs, is written into pages of
//! its own: the resolvers of indirect functions still to call, the RELRO ranges to give up write access to, the
//! constructors and destructors. The program's thread walks it from the trampoline (`t_walk` in `src/tramp.S`) at its entry and after
//! each `dlopen`, by plain `mprotect`; the last range is the record's own pages. It cannot be done from here: a resolver is code of
//! the program, the kernel may not call it, and what it answers is stored inside RELRO.

use super::*;

impl<F: Clone> Loader<F> {
    pub(crate) fn alloc<S: Space<File = F>>(&mut self, sp: &mut S, len: u64, align: u64) -> R<u64> {
        let a = (self.arena.0 + align - 1) & !(align - 1);
        if self.arena.0 != 0 && a + len <= self.arena.1 {
            self.arena.0 = a + len;
            return Ok(a);
        }
        let chunk = page_up((len + align).max(64 * 1024));
        let at = sp.reserve(chunk, None)?;
        if !sp.map_anon(at, chunk, PROT_R | PROT_W) {
            return Err(String::from("loader arena mapping failed"));
        }
        self.stats.pages_mapped += chunk / PAGE;
        self.arena = (at, at + chunk);
        let a = (at + align - 1) & !(align - 1);
        self.arena.0 = a + len;
        Ok(a)
    }

    pub(crate) fn put<S: Space<File = F>>(&mut self, sp: &mut S, bytes: &[u8], align: u64) -> R<u64> {
        let a = self.alloc(sp, bytes.len().max(1) as u64, align)?;
        if !sp.write(a, bytes) {
            return Err(String::from("loader arena store failed"));
        }
        Ok(a)
    }

    pub(crate) fn put_cstr<S: Space<File = F>>(&mut self, sp: &mut S, b: &[u8]) -> R<u64> {
        let mut v = b.to_vec();
        v.push(0);
        self.put(sp, &v, 1)
    }

    /// The pages of `o` that PT_GNU_RELRO names, rounded as glibc rounds them (both ends down): what shares a page with
    /// what follows stays writable.
    fn relro(o: &Obj<F>) -> Option<(u64, u64)> {
        let p = o.phdrs.iter().find(|p| p.ty == PT_GNU_RELRO)?;
        let at = page_down(o.base + p.vaddr);
        let end = page_down(o.base + p.vaddr + p.memsz);
        (end > at).then(|| (at, end - at))
    }

    /// Write the record `t_walk` walks for the objects of `order`: `{resolvers, ranges, constructors.., 0, destructors.., 0}` and the two
    /// lists behind them. Returns the addresses of the record, the constructors and the destructors.
    pub(crate) fn put_record<S: Space<File = F>>(&mut self, sp: &mut S, order: &[usize], ctors: &[u64], dtors: &[u64]) -> R<[u64; 3]> {
        let resolvers = core::mem::take(&mut self.resolvers);
        let ranges: Vec<(u64, u64)> = order.iter().filter_map(|&i| Self::relro(&self.objs[i])).collect();
        let c = 2;
        let d = c + ctors.len() + 1;
        let r = d + dtors.len() + 1;
        let g = r + (resolvers.len() + 1) * 3;
        let words = g + (ranges.len() + 2) * 2;
        let len = page_up(words as u64 * 8);
        let at = sp.reserve(len, None)?;
        let mut w: Vec<u64> = Vec::with_capacity(words);
        w.extend([at + r as u64 * 8, at + g as u64 * 8]);
        w.extend(ctors.iter().chain([&0]).chain(dtors).chain([&0]));
        w.extend(resolvers.iter().chain([&[0; 3]]).flatten());
        for (a, n) in ranges.into_iter().chain([(at, len), (0, 0)]) {
            w.extend([a, n]);
        }
        let bytes: Vec<u8> = w.iter().flat_map(|x| x.to_le_bytes()).collect();
        if !sp.map_anon(at, len, PROT_R | PROT_W) || !sp.write(at, &bytes) {
            return Err(String::from("start-up record mapping failed"));
        }
        self.stats.pages_mapped += len / PAGE;
        Ok([at, at + c as u64 * 8, at + d as u64 * 8])
    }

    pub(crate) fn data_set<S: Space<File = F>>(&mut self, sp: &mut S, slot: u64, v: u64) -> R<()> {
        if !sp.write(self.data + slot, &v.to_le_bytes()) {
            return Err(String::from("trampoline data store failed"));
        }
        Ok(())
    }

    pub(crate) fn read_u64<S: Space<File = F>>(sp: &mut S, va: u64) -> u64 {
        let mut b = [0u8; 8];
        if sp.read(va, &mut b) { u64::from_le_bytes(b) } else { 0 }
    }

    /// Constructors of `order` (dependencies first): DT_INIT, then DT_INIT_ARRAY, as relocated in memory.
    pub(crate) fn ctor_list<S: Space<File = F>>(&mut self, sp: &mut S, order: &[usize]) -> Vec<u64> {
        let mut v = Vec::new();
        for &i in order {
            let o = &self.objs[i];
            if o.is_libc || o.inited {
                continue;
            }
            if o.init != 0 {
                v.push(o.init);
            }
            let (a, n) = o.init_array;
            for k in 0..n {
                let f = Self::read_u64(sp, a + k * 8);
                if f != 0 && f != u64::MAX {
                    v.push(f);
                }
            }
        }
        for &i in order {
            self.objs[i].inited = true;
        }
        v
    }

    /// Destructors, the reverse: per object (last first) DT_FINI_ARRAY backwards, then DT_FINI.
    pub(crate) fn dtor_list<S: Space<File = F>>(&self, sp: &mut S, order: &[usize]) -> Vec<u64> {
        let mut v = Vec::new();
        for &i in order.iter().rev() {
            let o = &self.objs[i];
            if o.is_libc {
                continue;
            }
            let (a, n) = o.fini_array;
            for k in (0..n).rev() {
                let f = Self::read_u64(sp, a + k * 8);
                if f != 0 && f != u64::MAX {
                    v.push(f);
                }
            }
            if o.fini != 0 {
                v.push(o.fini);
            }
        }
        v
    }

    /// Post-order (dependencies first) over the dependency graph from `root`.
    pub(crate) fn init_order(&self, root: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut seen = vec![false; self.objs.len()];
        let mut stack: Vec<(usize, usize)> = vec![(root, 0)];
        seen[root] = true;
        while let Some(&mut (o, ref mut k)) = stack.last_mut() {
            if *k < self.objs[o].deps.len() {
                let d = self.objs[o].deps[*k];
                *k += 1;
                if !seen[d] {
                    seen[d] = true;
                    stack.push((d, 0));
                }
            } else {
                out.push(o);
                stack.pop();
            }
        }
        out
    }

    /// The TLS initial image of object `i`, from its mapping: relocated, as a `thread_local` pointer needs it.
    pub(crate) fn tls_bytes<S: Space<File = F>>(&mut self, sp: &mut S, i: usize) -> R<Vec<u8>> {
        let mut img = vec![0u8; self.objs[i].tls.map_or(0, |m| m.filesz) as usize];
        let at = self.objs[i].base + self.objs[i].tls.map_or(0, |m| m.vaddr);
        if !img.is_empty() && !sp.read(at, &mut img) {
            return Err(format!("{}: TLS image not readable", s(&self.objs[i].path)));
        }
        Ok(img)
    }

    /// Write the image of object `i` where new threads copy it from: the template.
    pub(crate) fn tls_image<S: Space<File = F>>(&mut self, sp: &mut S, i: usize) -> R<Vec<u8>> {
        let img = self.tls_bytes(sp, i)?;
        if img.is_empty() {
            return Ok(img);
        }
        let at = self.tls_template + self.tls_size - self.objs[i].tls_dist;
        if !sp.write(at, &img) {
            return Err(String::from("TLS template store failed"));
        }
        Ok(img)
    }

    /// Rewrite the `dl_iterate_phdr` table (64-byte `dl_phdr_info` records) and publish it.
    pub(crate) fn publish_table<S: Space<File = F>>(&mut self, sp: &mut S) -> R<()> {
        for i in 0..self.objs.len() {
            if self.objs[i].name_va == 0 {
                let nm = if i == 0 { Vec::new() } else { self.objs[i].path.clone() };
                self.objs[i].name_va = self.put_cstr(sp, &nm)?;
            }
        }
        let n = self.objs.len() as u64;
        let mut v = Vec::with_capacity(self.objs.len() * 64);
        for o in &self.objs {
            v.extend_from_slice(&o.base.to_le_bytes());
            v.extend_from_slice(&o.name_va.to_le_bytes());
            v.extend_from_slice(&o.phdr_va.to_le_bytes());
            v.extend_from_slice(&(o.phdrs.len() as u64).to_le_bytes());
            v.extend_from_slice(&n.to_le_bytes()); // dlpi_adds
            v.extend_from_slice(&0u64.to_le_bytes()); // dlpi_subs
            v.extend_from_slice(&o.tls_id.to_le_bytes());
            v.extend_from_slice(&0u64.to_le_bytes()); // dlpi_tls_data
        }
        let tab = self.put(sp, &v, 8)?;
        self.data_set(sp, DATA_OBJ_TAB, tab)?;
        self.data_set(sp, DATA_OBJ_N, n)
    }

    /// Load the program at `path` and everything it needs; relocate; lay out TLS; build the trampoline and its tables.
    /// `gates` = the host runner's (dlopen, dlsym, dlclose, dladdr) functions; `None` = the kernel's syscall gates.
    pub fn load_program<S: Space<File = F>>(&mut self, sp: &mut S, path: &[u8], gates: Option<[u64; 4]>) -> R<Start> {
        let (f, size) = sp.open(path)?.ok_or_else(|| format!("{}: cannot open", s(path)))?;
        let exe = self.map_object(sp, path, f, size)?;
        if exe != 0 {
            return Err(String::from("load_program on a used loader"));
        }
        self.load_deps(sp, 0, usize::MAX)?;
        self.global = (0..self.objs.len()).collect();
        // A libc made to be loaded by its own ld.so (glibc's libc.so.6) starts from tables that ld.so has filled. This loader takes a
        // STATIC libc relinked as an object; the other would fault before it could say anything (SR2144).
        let scope = self.global.clone();
        if let Some((i, ..)) = self.lookup(&scope, b"_rtld_global", None, true) {
            return Err(format!("{}: the program's libc needs its own ld.so to have run (_rtld_global); a static libc relinked -shared is what this loader starts", s(&self.objs[i].path)));
        }
        // TLS: the executable first, then load order.
        let mods: Vec<Option<tls::Mod>> = self.objs.iter().map(|o| o.tls).collect();
        let lay = tls::layout(&mods).ok_or("TLS layout refused (a module's alignment exceeds 64)")?;
        for (i, d) in lay.dist.iter().enumerate() {
            if let Some(d) = d {
                self.objs[i].tls_dist = *d;
                self.objs[i].tls_id = self.tls_next_id;
                self.tls_next_id += 1;
            }
        }
        self.tls_used = lay.used;
        self.tls_size = lay.size;
        // The trampoline: one code page, one data page.
        let at = sp.reserve(2 * PAGE, None)?;
        let mut code = vec![0xCCu8; PAGE as usize];
        code[..tramp_bytes::TRAMP_CODE.len()].copy_from_slice(&tramp_bytes::TRAMP_CODE);
        if !sp.map_code(at, &code) || !sp.map_anon(at + PAGE, PAGE, PROT_R | PROT_W) {
            return Err(String::from("trampoline mapping failed"));
        }
        self.stats.pages_mapped += 2;
        self.tramp = at;
        self.data = at + PAGE;
        // The TLS template and the synthetic program headers musl's static __init_tls reads.
        self.tls_template = self.alloc(sp, self.tls_size, PAGE)?;
        let ph = self.alloc(sp, 3 * 56, 8)?;
        let mut t = Vec::with_capacity(3 * 56);
        let mut phdr = |ty: u32, flags: u32, va: u64, filesz: u64, memsz: u64, align: u64| {
            t.extend_from_slice(&ty.to_le_bytes());
            t.extend_from_slice(&flags.to_le_bytes());
            t.extend_from_slice(&0u64.to_le_bytes());
            t.extend_from_slice(&va.to_le_bytes());
            t.extend_from_slice(&va.to_le_bytes());
            t.extend_from_slice(&filesz.to_le_bytes());
            t.extend_from_slice(&memsz.to_le_bytes());
            t.extend_from_slice(&align.to_le_bytes());
        };
        phdr(PT_PHDR, PF_R, ph, 3 * 56, 3 * 56, 8);
        phdr(PT_TLS, PF_R, self.tls_template, self.tls_size, self.tls_size, tls::ALIGN);
        phdr(PT_GNU_STACK, PF_R | PF_W, 0, 0, 0, 16);
        if !sp.write(ph, &t) {
            return Err(String::from("synthetic phdr store failed"));
        }
        // libc: the object whose real __libc_start_main the trampoline's hook hands on to.
        let (lc, start, _) = self
            .lookup(&scope, b"__libc_start_main", None, true)
            .ok_or("no __libc_start_main in any loaded object (is libc.so a DT_NEEDED?)")?;
        self.objs[lc].is_libc = true;
        let atexit = self.lookup(&scope, b"atexit", None, true).map_or(0, |x| x.1);
        // Relocate, dependencies first.
        let order = self.init_order(0);
        for &i in &order {
            self.relocate(sp, i)?;
        }
        for i in 0..self.objs.len() {
            self.tls_image(sp, i)?;
        }
        let ctors = self.ctor_list(sp, &order);
        let dtors = self.dtor_list(sp, &order);
        let [record, il, fl] = self.put_record(sp, &order, &ctors, &dtors)?;
        self.data_set(sp, DATA_LIBC_START, start)?;
        self.data_set(sp, DATA_INIT_LIST, il)?;
        self.data_set(sp, DATA_FINI_LIST, if dtors.is_empty() { 0 } else { fl })?;
        self.data_set(sp, DATA_REAL_ENTRY, self.objs[0].entry)?;
        self.data_set(sp, DATA_WALK, record)?;
        self.data_set(sp, DATA_ATEXIT, atexit)?;
        let g = gates.unwrap_or([
            self.tramp + tramp_bytes::T_GATE_OPEN,
            self.tramp + tramp_bytes::T_GATE_SYM,
            self.tramp + tramp_bytes::T_GATE_CLOSE,
            self.tramp + tramp_bytes::T_GATE_ADDR,
        ]);
        self.data_set(sp, DATA_G_OPEN, g[0])?;
        self.data_set(sp, DATA_G_SYM, g[1])?;
        self.data_set(sp, DATA_G_CLOSE, g[2])?;
        self.data_set(sp, DATA_G_ADDR, g[3])?;
        self.publish_table(sp)?;
        Ok(Start { entry: self.tramp + tramp_bytes::T_ENTRY, phdr: ph, phnum: 3, phent: 56, tramp: self.tramp })
    }
}
