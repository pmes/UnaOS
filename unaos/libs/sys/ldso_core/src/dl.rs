// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — shared-core
//!
//! The calls the program makes back into the loader: `dlopen`, `dlsym`, `dlclose`, `dladdr`.

use super::*;

impl<F: Clone> Loader<F> {
    pub(crate) fn set_err<S: Space<File = F>>(&mut self, sp: &mut S, msg: &str) {
        if let Ok(p) = self.put_cstr(sp, msg.as_bytes()) {
            let _ = self.data_set(sp, DATA_ERRSTR, p);
        }
    }

    /// `dlopen(path, flags)` from the thread whose thread pointer is `tp`. Returns the handle (0 = error, `dlerror` set).
    /// The new objects' constructors are left in the PENDING slot for the trampoline to run on return.
    pub fn dlopen<S: Space<File = F>>(&mut self, sp: &mut S, path: Option<&[u8]>, flags: u64, tp: u64) -> u64 {
        match self.dlopen_inner(sp, path, flags, tp) {
            Ok(h) => h,
            Err(e) => {
                self.set_err(sp, &e);
                0
            }
        }
    }

    pub(crate) fn dlopen_inner<S: Space<File = F>>(&mut self, sp: &mut S, path: Option<&[u8]>, flags: u64, tp: u64) -> R<u64> {
        self.stats.dlopens += 1;
        let Some(path) = path else { return Ok(1) }; // dlopen(NULL): the program (global scope)
        if let Some(i) = self.loaded(path) {
            self.objs[i].refs += 1;
            if flags & RTLD_GLOBAL != 0 && !self.global.contains(&i) {
                self.global.push(i);
            }
            return Ok(i as u64 + 1);
        }
        if flags & RTLD_NOLOAD != 0 {
            return Err(format!("{}: not loaded (RTLD_NOLOAD)", s(path)));
        }
        let (first, tls_used, tls_next_id) = (self.objs.len(), self.tls_used, self.tls_next_id);
        let r = self.dlopen_new(sp, path, flags, tp);
        if r.is_err() {
            // What came in with a refused object goes again (its pages stay reserved): a second try must not find it "loaded".
            self.objs.truncate(first);
            self.global.retain(|&i| i < first);
            self.resolvers.clear();
            (self.tls_used, self.tls_next_id) = (tls_used, tls_next_id);
        }
        r
    }

    fn dlopen_new<S: Space<File = F>>(&mut self, sp: &mut S, path: &[u8], flags: u64, tp: u64) -> R<u64> {
        let (p, f, size) = self.find_lib(sp, path, 0)?.ok_or_else(|| format!("{}: cannot open shared object file", s(path)))?;
        let first = self.objs.len();
        let root = self.map_object(sp, &p, f, size)?;
        self.objs[root].group = root;
        self.load_deps(sp, root, root)?;
        // TLS for the new objects, from the surplus: every thread, running ones too, has that room under its tp, all zero.
        let at_once = self.objs[first..].iter().any(|o| o.static_tls);
        for i in first..self.objs.len() {
            if let Some(m) = self.objs[i].tls {
                self.late_tls(sp, i, &m, at_once)?;
            }
        }
        if flags & RTLD_GLOBAL != 0 {
            for i in self.group_scope(root) {
                if !self.global.contains(&i) {
                    self.global.push(i);
                }
            }
        }
        let order = self.init_order(root);
        for &i in &order {
            self.relocate(sp, i)?;
        }
        if at_once {
            for i in first..self.objs.len() {
                self.tls_everywhere(sp, i, tp)?;
            }
        }
        let new: Vec<usize> = order.iter().copied().filter(|&i| i >= first).collect();
        let ctors = self.ctor_list(sp, &order);
        let [record, ..] = self.put_record(sp, &new, &ctors, &[])?;
        self.publish_table(sp)?;
        self.data_set(sp, DATA_PENDING, record)?;
        Ok(root as u64 + 1)
    }

    /// The initial-exec road's second half: the relocated image of `i` into the template and into every running thread.
    fn tls_everywhere<S: Space<File = F>>(&mut self, sp: &mut S, i: usize, tp: u64) -> R<()> {
        if self.tls_bytes(sp, i)?.iter().all(|&b| b == 0) {
            return Ok(());
        }
        let who = self.objs[i].path.clone();
        let mut tps = sp.thread_pointers().ok_or_else(|| {
            format!("{}: its TLS is initial-exec with an initial image, and the threads already running are not known", s(&who))
        })?;
        if !tps.contains(&tp) {
            tps.push(tp);
        }
        let img = self.tls_image(sp, i)?;
        if !tps.iter().all(|t| sp.write(t.wrapping_sub(self.objs[i].tls_dist), &img)) {
            return Err(format!("{}: TLS block store failed", s(&who)));
        }
        Ok(())
    }

    /// Place the TLS of the `dlopen`ed object `i` (LDSOTLS, SR2139). Two roads:
    /// * reached through `__tls_get_addr` (general- or local-dynamic: every proc-macro measured): beside the block goes one flag word, so
    ///   each thread has its own flag for each such object, zero until that thread has copied the image in, at its first use
    ///   (`t_tls_get_addr`). Nothing is written here and the template stays zero, so a thread started now or later is the same.
    /// * `at_once`, some object of the group uses the initial-exec model and will read under tp without asking: the image goes into
    ///   the template and into every running thread before `dlopen` returns; refused if the host cannot name them and the image is not zero.
    fn late_tls<S: Space<File = F>>(&mut self, sp: &mut S, i: usize, m: &tls::Mod, at_once: bool) -> R<()> {
        let who = self.objs[i].path.clone();
        let d = tls::place(self.tls_used, m).ok_or_else(|| format!("{}: TLS alignment {} refused (the thread pointer's is {})", s(&who), m.align, tls::ALIGN))?;
        let flag = tls::flag(d);
        let end = if at_once { d } else { flag };
        if end > self.tls_size {
            return Err(format!("{}: static TLS surplus exhausted ({} of {} bytes)", s(&who), end, self.tls_size));
        }
        self.tls_used = end;
        self.objs[i].tls_dist = d;
        self.objs[i].tls_id = self.tls_next_id;
        self.tls_next_id += 1;
        if at_once {
            return Ok(()); // its image: `tls_everywhere`, once it is relocated
        }
        // The image as mapped: it lies in a segment of the object, relocated.
        let image = self.objs[i].base + m.vaddr;
        let mut rec = Vec::with_capacity(32);
        for w in [0u64.wrapping_sub(d), 0u64.wrapping_sub(flag), image, m.filesz] {
            rec.extend_from_slice(&w.to_le_bytes());
        }
        self.objs[i].tls_rec = self.put(sp, &rec, 8)?;
        Ok(())
    }

    /// `dlsym(handle, name)`. 0 = not found (`dlerror` set).
    pub fn dlsym<S: Space<File = F>>(&mut self, sp: &mut S, handle: u64, name: &[u8]) -> u64 {
        let scope = if handle == RTLD_DEFAULT || handle == RTLD_NEXT || handle == 1 {
            self.global.clone()
        } else {
            match (handle as usize).checked_sub(1).filter(|&i| i < self.objs.len()) {
                Some(i) => self.group_scope(i),
                None => {
                    self.set_err(sp, "dlsym: invalid handle");
                    return 0;
                }
            }
        };
        match self.lookup(&scope, name, None, false) {
            // An indirect function: the trampoline calls the resolver and gives the program its answer.
            Some((d, v, sym)) if d != usize::MAX && sym.kind() == STT_GNU_IFUNC => v | DLSYM_RESOLVER,
            Some((d, v, sym)) if d == usize::MAX || sym.kind() != STT_TLS => v,
            Some(_) => {
                self.set_err(sp, &format!("dlsym: {} is a TLS symbol (not served)", s(name)));
                0
            }
            None => {
                self.set_err(sp, &format!("dlsym: symbol {} not found", s(name)));
                0
            }
        }
    }

    /// `dlclose(handle)`: the reference drops; the object stays mapped (stated, owed).
    pub fn dlclose<S: Space<File = F>>(&mut self, sp: &mut S, handle: u64) -> u64 {
        match (handle as usize).checked_sub(1).and_then(|i| self.objs.get_mut(i)) {
            Some(o) => {
                o.refs = o.refs.saturating_sub(1);
                0
            }
            None => {
                self.set_err(sp, "dlclose: invalid handle");
                u64::MAX
            }
        }
    }

    /// `dladdr(addr, info)`: fills `Dl_info {dli_fname, dli_fbase, dli_sname, dli_saddr}` at `info`. 1 = found.
    pub fn dladdr<S: Space<File = F>>(&mut self, sp: &mut S, addr: u64, info: u64) -> u64 {
        let Some(i) = self.objs.iter().position(|o| addr >= o.lo && addr < o.hi) else { return 0 };
        if self.objs[i].name_va == 0 && self.publish_table(sp).is_err() {
            return 0;
        }
        let o = &self.objs[i];
        // The nearest defined symbol at or below addr.
        let (mut best, mut best_v) = (None, 0u64);
        for k in 0..o.dynsym.len() / 24 {
            if let Some(sym) = Sym::at(&o.dynsym, k) {
                if sym.shndx == SHN_UNDEF || sym.kind() == STT_TLS {
                    continue;
                }
                let v = o.base + sym.value;
                if v <= addr && v >= best_v && (sym.size == 0 || addr < v + sym.size || best.is_none()) {
                    best = Some(sym);
                    best_v = v;
                }
            }
        }
        let fname = o.name_va;
        let fbase = if o.ty == ET_EXEC { o.lo } else { o.base };
        let (sname, saddr) = match best {
            Some(sym) => (o.strtab_va + sym.name as u64, best_v),
            None => (0, 0),
        };
        // The executable's dl_iterate_phdr name is "" (as glibc's); dladdr names it by its path.
        let fname = if i == 0 {
            let p = self.objs[0].path.clone();
            match self.put_cstr(sp, &p) {
                Ok(a) => a,
                Err(_) => fname,
            }
        } else {
            fname
        };
        let mut v = Vec::with_capacity(32);
        for w in [fname, fbase, sname, saddr] {
            v.extend_from_slice(&w.to_le_bytes());
        }
        if sp.write(info, &v) { 1 } else { 0 }
    }

    /// The program's path, for dladdr of the executable (the record's name stays "" as glibc's does).
    pub fn exe_path(&self) -> &[u8] {
        self.objs.first().map_or(&[], |o| &o.path)
    }
}
