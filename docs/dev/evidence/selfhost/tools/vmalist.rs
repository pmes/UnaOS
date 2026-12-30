// The range list of linuxabi/vm.rs (its own lines, cut out by vmalist.sh) against a plain map of pages: some 400,000 random calls, the
// two compared after each; then what 43,684 maps at one time cost.
use std::{collections::BTreeMap, time::Instant};
mod fs { pub mod openobj { pub type ObjRef = std::sync::Arc<u8>; } }
mod part {
    use std::{cell::Cell, sync::Arc};
    include!("vm_part.rs");
    impl Vm {
        pub fn prot(&mut self, a: u64, b: u64, w: bool) {
            self.protect(a, b, true, w, false)
        }
        pub fn gaps(&self, a: u64, b: u64) -> Vec<(u64, u64)> {
            self.holes(a, b)
        }
    }
}
use part::*;
const P: u64 = 4096;

/// The recorded calls of a rustc (docs/dev/evidence/selfhost-cloud/musl/vmbench/ on exec-rmbp-unite): `m|u|p <address> <bytes>`, placed
/// as the other seat's vmbench.rs places them: one window, first fit, all of it readable and writable memory.
fn replay(path: &str) {
    let text = std::fs::read_to_string(path).unwrap();
    let (mut vm, mut at, mut peak, mut n, mut ns) = (Vm::default(), BTreeMap::<u64, (u64, u64)>::new(), 0, [0u32; 2], [0u128; 2]);
    for l in text.lines() {
        let f: Vec<&str> = l.split(' ').collect();
        let (a, len) = (u64::from_str_radix(f[1], 16).unwrap(), f[2].parse::<u64>().unwrap().next_multiple_of(P));
        let place = at.range(..=a).next_back().filter(|(k, v): &(&u64, &(u64, u64))| a < *k + v.0).map(|(k, v)| v.1 + (a - k));
        match (f[0], place) {
            ("m", _) => {
                let t = Instant::now();
                assert!(vm.grow());
                let b = vm.gap(len, 0x100_4000_0000, 0x17F_0000_0000).unwrap();
                vm.insert(Vma::anon(b, b + len, true));
                ns[0] += t.elapsed().as_nanos();
                n[0] += 1;
                at.insert(a, (len, b));
                peak = peak.max(vm.vmas.len());
            }
            ("u", Some(b)) => {
                let t = Instant::now();
                std::hint::black_box(vm.vmas.iter().filter(|v| v.shared && v.file.is_some() && v.end > b && v.start < b + len).count()); // writeback's look
                assert!(vm.grow());
                vm.remove(b, b + len);
                ns[1] += t.elapsed().as_nanos();
                n[1] += 1;
            }
            ("p", Some(b)) => vm.prot(b, b + len, true),
            _ => {}
        }
    }
    println!("recorded calls: entries at most {peak}; {} mmap {:.2} s, {} munmap {:.2} s", n[0], ns[0] as f64 / 1e9, n[1], ns[1] as f64 / 1e9);
}

fn main() {
    if let Some(path) = std::env::args().nth(1) {
        return replay(&path);
    }
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut rnd = |n: u64| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x % n };
    for round in 0..400 {
        let n = if round % 2 == 0 { 24 } else { 200 };
        let (mut vm, mut model) = (Vm::default(), BTreeMap::<u64, (bool, bool)>::new()); // page -> (writable, shared)
        for _ in 0..1000 {
            let (a, l) = (rnd(n), 1 + rnd(9));
            let (lo, hi) = (a * P, (a + l) * P);
            assert!(vm.grow());
            match rnd(4) {
                0 | 1 => {
                    let (w, shared) = (rnd(2) == 0, rnd(5) == 0);
                    vm.remove(lo, hi);
                    vm.insert(Vma { shared, w, ..Vma::anon(lo, hi, w) });
                    (a..a + l).for_each(|p| { model.insert(p, (w, shared)); });
                }
                2 => { vm.remove(lo, hi); (a..a + l).for_each(|p| { model.remove(&p); }); }
                _ => { let w = rnd(2) == 0; vm.prot(lo, hi, w); (a..a + l).for_each(|p| { if let Some(m) = model.get_mut(&p) { m.0 = w; } }); }
            }
            for p in 0..n + 10 {
                assert_eq!(vm.find(p * P + 7).map(|v| (v.w, v.shared)), model.get(&p).copied(), "page {p}");
            }
            assert!(vm.vmas.windows(2).all(|v| v[0].end <= v[1].start), "in order");
            assert!(vm.vmas.windows(2).all(|v| v[0].end < v[1].start || v[0].w != v[1].w || v[0].shared || v[1].shared), "alike and not joined");
            assert_eq!(vm.overlaps(lo, hi), (a..a + l).any(|p| model.contains_key(&p)));
            assert_eq!(vm.gaps(lo, hi).iter().map(|h| (h.1 - h.0) / P).sum::<u64>(), (a..a + l).filter(|p| !model.contains_key(p)).count() as u64);
        }
    }
    println!("400,000 random calls: the list and the map of pages agree");
    let (lo, hi) = (0x100_4000_0000u64, 0x17F_0000_0000u64);
    let (mut vm, mut live, mut peak) = (Vm::default(), Vec::new(), 0);
    let t = Instant::now();
    for i in 0..213_000u64 {
        assert!(vm.grow());
        let l = (1 + rnd(8)) * P;
        let b = vm.gap(l, lo, hi).unwrap();
        vm.insert(Vma::anon(b, b + l, true));
        live.push((b, l));
        peak = peak.max(vm.vmas.len());
        if i >= 43_684 {
            let (b, l) = live.swap_remove(rnd(live.len() as u64) as usize);
            vm.remove(b, b + l);
        }
    }
    println!("43,684 maps at one time, 213,000 made: entries at most {peak}, {:.2} s in all", t.elapsed().as_secs_f64());
}
