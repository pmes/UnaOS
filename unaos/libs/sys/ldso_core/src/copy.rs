// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A copy of the loader's state for a fork's child, which can say no: the kernel's heap has a floor, and `clone` stops the kernel there
//! (LEDGER SR11150).

use crate::{Gnu, Loader, Obj, Sysv};
use alloc::vec::Vec;

/// `v`, each entry by `f`.
fn each<T>(v: &[T], f: impl Fn(&T) -> Option<T>) -> Option<Vec<T>> {
    let mut c = Vec::new();
    c.try_reserve_exact(v.len()).ok()?;
    for x in v {
        c.push(f(x)?);
    }
    Some(c)
}

fn list<T: Copy>(v: &[T]) -> Option<Vec<T>> {
    each(v, |x| Some(*x))
}

fn names(v: &[Vec<u8>]) -> Option<Vec<Vec<u8>>> {
    each(v, |x| list(x))
}

fn versions(v: &[(u16, Vec<u8>)]) -> Option<Vec<(u16, Vec<u8>)>> {
    each(v, |(n, x)| Some((*n, list(x)?)))
}

impl<F: Clone> Obj<F> {
    fn try_clone(&self) -> Option<Self> {
        Some(Obj {
            path: list(&self.path)?,
            soname: list(&self.soname)?,
            file: self.file.clone(),
            phdrs: list(&self.phdrs)?,
            dynsym: list(&self.dynsym)?,
            dynstr: list(&self.dynstr)?,
            versym: list(&self.versym)?,
            gnu: match &self.gnu {
                Some(g) => Some(Gnu { bloom: list(&g.bloom)?, buckets: list(&g.buckets)?, chain: list(&g.chain)?, ..*g }),
                None => None,
            },
            sysv: match &self.sysv {
                Some(h) => Some(Sysv { buckets: list(&h.buckets)?, chain: list(&h.chain)? }),
                None => None,
            },
            verdef: versions(&self.verdef)?,
            verneed: versions(&self.verneed)?,
            needed: names(&self.needed)?,
            rpath: names(&self.rpath)?,
            runpath: names(&self.runpath)?,
            deps: list(&self.deps)?,
            // The rest are numbers.
            ..*self
        })
    }
}

impl<F: Clone> Loader<F> {
    /// `None`: the heap has nothing, and nothing is left of the copy. `F` is a handle, whose own copy asks for nothing.
    pub fn try_clone(&self) -> Option<Self> {
        Some(Loader {
            objs: each(&self.objs, Obj::try_clone)?,
            global: list(&self.global)?,
            search: names(&self.search)?,
            resolvers: list(&self.resolvers)?,
            ..*self
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{elf::Phdr, Gnu, Loader, Obj, Stats, Sysv};
    use core::cell::Cell;
    use std::alloc::{GlobalAlloc, Layout, System};

    thread_local! { static LEFT: Cell<usize> = const { Cell::new(usize::MAX) }; static OUT: Cell<isize> = const { Cell::new(0) }; }
    struct Heap;
    #[global_allocator]
    static HEAP: Heap = Heap;
    // SAFETY: the system's allocator, which this thread can tell to have nothing more.
    unsafe impl GlobalAlloc for Heap {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            let n = LEFT.get();
            if n == 0 {
                return core::ptr::null_mut();
            }
            LEFT.set(if n == usize::MAX { n } else { n - 1 });
            OUT.set(OUT.get() + l.size() as isize);
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            OUT.set(OUT.get() - l.size() as isize);
            unsafe { System.dealloc(p, l) }
        }
    }

    /// An object with something in every list. Each value is another, so that one that is forgotten or in another's place shows.
    fn obj(k: u8) -> Obj<u8> {
        let (n, w) = (k as u64 * 100, vec![vec![k, 9], vec![k]]);
        Obj {
            path: vec![k, 1], soname: vec![k, 2], file: k, ty: 3, base: n + 1, lo: n + 2, hi: n + 3, phdrs: vec![Phdr { ty: k as u32, ..Default::default() }],
            phdr_va: n + 4, entry: n + 5, dynsym: vec![k, 3], dynstr: vec![k, 4], versym: vec![k as u16, 5],
            gnu: Some(Gnu { nbuckets: 1, symoffset: 2, shift: 3, bloom: vec![n + 6], buckets: vec![7], chain: vec![8, 9] }),
            sysv: Some(Sysv { buckets: vec![10], chain: vec![11, 12] }), verdef: vec![(1, vec![k, 13])], verneed: vec![(2, vec![k, 14])],
            strtab_va: n + 15, rela: (n + 16, 1), relr: (n + 17, 2), jmprel: (n + 18, 3), init: n + 19, init_array: (n + 20, 4), fini: n + 21,
            fini_array: (n + 22, 5), needed: w.clone(), rpath: w.clone(), runpath: w, deps: vec![k as usize],
            tls: Some(crate::tls::Mod { vaddr: n + 23, filesz: 1, memsz: 2, align: 8 }), tls_dist: n + 24, tls_id: n + 25, tls_rec: n + 26, static_tls: true,
            relocs: n + 27, relocated: true, inited: true, is_libc: k == 2, group: k as usize, refs: k as u32, name_va: n + 28,
        }
    }

    /// Every field in words; the two that `Obj` keeps to itself are named here, and `obj` fails to compile when one is added.
    fn words(l: &Loader<u8>) -> String {
        let o = |o: &Obj<u8>| {
            format!("{:?}", (
                (&o.path, &o.soname, o.file, o.ty, o.base, o.lo, o.hi, &o.phdrs, o.phdr_va, o.entry, &o.dynsym, &o.dynstr),
                (&o.versym, &o.gnu, &o.sysv, &o.verdef, &o.verneed, o.strtab_va, o.rela, o.relr, o.jmprel, o.init, o.init_array, o.fini),
                (o.fini_array, &o.needed, &o.rpath, &o.runpath, &o.deps, o.tls, o.tls_dist, o.tls_id, o.tls_rec, o.static_tls, o.relocs, o.relocated),
                (o.inited, o.is_libc, o.group, o.refs, o.name_va),
            ))
        };
        format!("{:?} {:?}", l.objs.iter().map(o).collect::<Vec<_>>(), (&l.global, &l.search, l.tramp, l.data, l.arena, (l.tls_template, l.tls_size, l.tls_used, l.tls_next_id), &l.resolvers, l.stats))
    }

    #[test]
    fn a_copy_is_refused_at_every_place_and_else_whole() {
        let l = Loader {
            objs: vec![obj(1), obj(2)], global: vec![0, 1], search: vec![b"/lib".to_vec(), b"/apps".to_vec()], tramp: 1, data: 2, arena: (3, 4), tls_template: 5,
            tls_size: 6, tls_used: 7, tls_next_id: 8, resolvers: vec![[9, 10, 11]], stats: Stats { objects: 12, ..Default::default() },
        };
        for n in 0.. {
            let out = OUT.get();
            LEFT.set(n);
            let c = l.try_clone();
            LEFT.set(usize::MAX);
            match c {
                Some(c) => {
                    assert!(n > 40, "{n} places");
                    assert_eq!(words(&c), words(&l));
                    return;
                }
                None => assert_eq!(OUT.get(), out, "refused at {n}: something is left"),
            }
        }
    }
}
