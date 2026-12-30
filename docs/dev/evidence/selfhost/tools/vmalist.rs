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

fn main() {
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
