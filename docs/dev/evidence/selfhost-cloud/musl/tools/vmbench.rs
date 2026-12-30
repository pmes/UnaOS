// The map list of linuxabi/vm.rs (its own lines, included as they are: vmbench.sh cuts them out) driven by the calls a musl rustc made: what the list alone costs.
use std::{collections::BTreeMap, time::Instant};
mod part {
    use std::{cell::Cell, sync::Arc};
    include!("vm_part.rs");
    impl Vm {
        pub fn prot(&mut self, a: u64, b: u64) {
            self.protect(a, b, true, true, false)
        }
        /// `insert`, joined to a neighbour of the same rights: not in vm.rs, tried here.
        pub fn insert_joined(&mut self, mut v: Vma) {
            let like = |a: &Vma, b: &Vma| (a.r, a.w, a.x, a.shared) == (b.r, b.w, b.x, b.shared) && a.file.is_none() && b.file.is_none();
            let i = self.vmas.partition_point(|x| x.start < v.start);
            if i < self.vmas.len() && self.vmas[i].start == v.end && like(&self.vmas[i], &v) {
                v.end = self.vmas.remove(i).end;
            }
            if i > 0 && self.vmas[i - 1].end == v.start && like(&self.vmas[i - 1], &v) {
                self.vmas[i - 1].end = v.end;
            } else {
                self.vmas.insert(i, v);
            }
        }
    }
}
use part::*;
fn main() {
    run(false);
    run(true);
}

fn run(join: bool) {
    let text = std::fs::read_to_string(std::env::args().nth(1).unwrap()).unwrap();
    let ev: Vec<(u8, u64, u64)> = text.lines().map(|l| { let v: Vec<&str> = l.split(' ').collect(); (v[0].as_bytes()[0], u64::from_str_radix(v[1], 16).unwrap(), v[2].parse::<u64>().unwrap()) }).collect();
    let (mut vm, mut at, mut t, mut peak) = (Vm::default(), BTreeMap::<u64, (u64, u64)>::new(), [0u128; 2], 0);
    let (lo, hi) = (0x0000_0100_4000_0000u64, 0x0000_017F_0000_0000u64);
    let place = |at: &BTreeMap<u64, (u64, u64)>, a: u64| at.range(..=a).next_back().filter(|(k, v)| a < *k + v.0).map(|(k, v)| v.1 + (a - k));
    let mut n_ = [0u32; 2];
    for (k, a, n) in ev {
        let n = (n + 4095) & !4095;
        match k {
            b'm' => { let s = Instant::now(); let b = vm.gap(n, lo, hi).unwrap(); let v = Vma::anon(b, b + n, true); if join { vm.insert_joined(v) } else { vm.insert(v) } t[0] += s.elapsed().as_nanos(); n_[0] += 1; at.insert(a, (n, b)); peak = peak.max(vm.vmas.len()); }
            // munmap also looks for a shared file map to write back (vm.rs writeback): the filter below is that look
            b'u' => if let Some(b) = place(&at, a) { let s = Instant::now(); std::hint::black_box(vm.vmas.iter().filter(|v| v.shared && v.file.is_some() && v.end > b && v.start < b + n).count()); vm.remove(b, b + n); t[1] += s.elapsed().as_nanos(); n_[1] += 1; },
            _ => if let Some(b) = place(&at, a) { vm.prot(b, b + n); },
        }
    }
    println!("{}: entries at most {peak}; the list alone: {} mmap {:.1} s, {} munmap {:.1} s", if join { "joined to a neighbour" } else { "as vm.rs keeps them" }, n_[0], t[0] as f64 / 1e9, n_[1], t[1] as f64 / 1e9);
}
