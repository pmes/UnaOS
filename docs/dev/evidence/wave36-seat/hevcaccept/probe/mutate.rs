use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};
thread_local! { static LIVE: Cell<isize> = const { Cell::new(0) }; static PEAK: Cell<isize> = const { Cell::new(0) }; }
struct C;
fn add(n: isize) { let _ = LIVE.try_with(|l| { let v = l.get() + n; l.set(v); let _ = PEAK.try_with(|p| if v > p.get() { p.set(v) }); }); }
unsafe impl GlobalAlloc for C {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { add(l.size() as isize); unsafe { System.alloc(l) } }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 { add(l.size() as isize); unsafe { System.alloc_zeroed(l) } }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { add(-(l.size() as isize)); unsafe { System.dealloc(p, l) } }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 { add(n as isize - l.size() as isize); unsafe { System.realloc(p, l, n) } }
}
#[global_allocator]
static A: C = C;
type Pic = (i32, [Vec<u8>; 3], Option<[Vec<u16>; 3]>);
const ROOM: u64 = 64 << 20;
fn new(b: &[u8]) -> (Vec<Pic>, Option<String>, bool, bool) {
    let mut d = hevc_core::Decoder::new(hevc_core::Budget::for_host_of(2 * ROOM));
    let r = d.decode_annexb(b);
    let refused = matches!(r, Err(hevc_core::Error::Refused(_)));
    d.flush();
    let lost = d.take_lost().is_some();
    let scc = (0..16).any(|i| d.sps(i).is_some_and(|s| s.scc.curr_pic_ref_enabled_flag || s.scc.palette_mode_enabled_flag || s.scc.motion_vector_resolution_control_idc != 0))
        || (0..64).any(|i| d.pps(i).is_some_and(|p| p.scc.curr_pic_ref_enabled_flag || p.scc.residual_adaptive_colour_transform_enabled_flag));
    (d.take_frames().into_iter().map(|f| (f.poc, f.planes, f.planes16)).collect(), r.err().map(|e| e.to_string()), refused || lost, scc)
}
fn old(b: &[u8]) -> (Vec<Pic>, Option<String>, bool) {
    let mut d = old::Decoder::new(old::Budget::for_host());
    let r = d.decode_annexb(b).err().map(|e| e.to_string());
    d.flush();
    let ref_ = r.as_ref().is_some_and(|e| e.contains("HEVC-BUDGET"));
    (d.take_frames().into_iter().map(|f| (f.poc, f.planes, f.planes16)).collect(), r, ref_)
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let secs: u64 = a[2].parse().unwrap();
    let mut names: Vec<_> = std::fs::read_dir(&a[1]).unwrap().map(|e| e.unwrap().path()).collect();
    names.sort();
    let seeds: Vec<Vec<u8>> = names.iter().map(|p| std::fs::read(p).unwrap()).filter(|b| b.len() < 8192 && !b.is_empty()).collect();
    println!("{} seeds under 8 KB", seeds.len());
    std::panic::set_hook(Box::new(|i| eprintln!("PANIC {i}")));
    let end = Instant::now() + Duration::from_secs(secs);
    let ts: Vec<_> = (0..2u64).map(|t| {
        let (seeds, out) = (seeds.clone(), a[3].clone());
        std::thread::spawn(move || {
            let mut x = 0x9E3779B97F4A7C15u64 ^ (t + 1).wrapping_mul(0xD1342543DE82EF95);
            let mut r = move |n: usize| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x.wrapping_mul(0x2545F4914F6CDD1D) >> 33) as usize % n.max(1) };
            let (mut n, mut panics, mut slow, mut peak, mut differ) = (0u64, 0u64, Duration::ZERO, 0isize, 0u64);
            let mut said: BTreeMap<String, u64> = BTreeMap::new();
            let (mut same, mut framed, mut scc_n, mut scc_diff) = (0u64, 0u64, 0u64, 0u64);
            while Instant::now() < end {
                let s = r(seeds.len());
                let mut b = seeds[s].clone();
                let edits = if (n as usize) < seeds.len() { 0 } else { 1 + r(4) };
                if edits == 0 { b = seeds[n as usize].clone(); }
                for _ in 0..edits {
                    let i = if r(3) == 0 { r(b.len()) } else { let h = b.len() * 6 / 10; h + r(b.len() - h) };
                    match r(8) {
                        0..=2 => b[i] ^= 1 << r(8),
                        3 => b[i] = r(256) as u8,
                        4 => b[i] = [0, 255, 127, 128][r(4)],
                        5 => b.insert(i, r(256) as u8),
                        6 => { if b.len() > 8 { b.remove(i); } }
                        _ => { let (o, k) = (r(b.len()), 1 + r(24)); let p: Vec<u8> = b[o..(o + k).min(b.len())].to_vec(); b.splice(i..i, p); }
                    }
                }
                let base = LIVE.with(|l| l.get()); PEAK.with(|p| p.set(base));
                let at = Instant::now();
                let got = catch_unwind(AssertUnwindSafe(|| new(&b)));
                let took = at.elapsed();
                let used = PEAK.with(|p| p.get()) - base;
                if took > slow { slow = took; if took.as_secs() >= 2 { let _ = std::fs::write(format!("{out}/slow-{t}-{n}"), &b); println!("slow {t}-{n} {took:?}"); } }
                if used > peak { peak = used; let _ = std::fs::write(format!("{out}/peak-{t}"), &b); }
                n += 1;
                let Ok((f, e, refused, scc)) = got else { panics += 1; if panics < 20 { let _ = std::fs::write(format!("{out}/panic-{t}-{n}"), &b); } continue };
                framed += !f.is_empty() as u64;
                *said.entry(e.clone().unwrap_or("decoded".into())).or_default() += 1;
                scc_n += scc as u64;
                let Ok((of, oe, orefused)) = catch_unwind(AssertUnwindSafe(|| old(&b))) else { println!("OLD panics {t}-{n}"); continue };
                if refused || orefused { continue }
                if (&f, &e) == (&of, &oe) { same += 1 } else if scc { scc_diff += 1 } else { differ += 1; if differ < 20 { let _ = std::fs::write(format!("{out}/differ-{t}-{n}"), &b); println!("DIFFER {t}-{n}: {e:?} / {oe:?}, {} / {} frames", f.len(), of.len()); } }
            }
            println!("thread {t}: files {n}, with frames {framed}, panics {panics}, slowest {slow:?}, most live bytes {peak}; same as ours {same}, SCC streams {scc_n} of which other than ours {scc_diff}, others that differ {differ}");
            said
        })
    }).collect();
    let mut all: BTreeMap<String, u64> = BTreeMap::new();
    for h in ts { for (k, v) in h.join().unwrap() { *all.entry(k).or_default() += v; } }
    let mut v: Vec<_> = all.into_iter().collect(); v.sort_by_key(|x| std::cmp::Reverse(x.1));
    for (k, n) in v { println!("{n:9}  {k}"); }
}
