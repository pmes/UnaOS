// STRIAEXPORT DEMUX-STREAM-TABLE design probe: the heap Mp4Stream holds per sample (before any change).
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use demux_core::build::{self, Mp4Extras, Mp4Options, Mp4Stream, Sink};

struct Count;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { let n = NOW.fetch_add(l.size(), Relaxed) + l.size(); PEAK.fetch_max(n, Relaxed); unsafe { System.alloc(l) } }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { NOW.fetch_sub(l.size(), Relaxed); unsafe { System.dealloc(p, l) } }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 { let now = NOW.fetch_add(n, Relaxed) + n; PEAK.fetch_max(now, Relaxed); let r = unsafe { System.realloc(p, l, n) }; NOW.fetch_sub(l.size(), Relaxed); r }
}
#[global_allocator]
static A: Count = Count;

/// A sink that keeps only the length (the file is not the index).
struct Len(u64);
impl Sink for Len {
    type Error = core::convert::Infallible;
    fn write_at(&mut self, off: u64, b: &[u8]) -> Result<(), Self::Error> { self.0 = self.0.max(off + b.len() as u64); Ok(()) }
}

/// The 2-hour shape scaled to `vn` video samples: 25 fps video (IDR every 25, `bframes` alternating ctts), 48 kHz AAC
/// (1024-frame samples, sizes 300..400), interleaved at each frame's end. Returns (heap after pushes, push peak, finish peak, moov bytes).
fn run(vn: u64, bframes: bool) -> (usize, usize, usize, u64) {
    let tb = demux_core::Timebase { num: 1, den: 25 };
    let base = NOW.load(Relaxed);
    PEAK.store(base, Relaxed);
    let mut st = Mp4Stream::begin(Len(0)).unwrap();
    let v = st.track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 2, 3], 1920, 1080, tb));
    let a = st.track(build::mp4a_spec(2, 48_000, 2, &[0x11, 0x90], 400, 128_000));
    let mut ai = 0u64;
    for i in 0..vn {
        let (d, p) = if bframes { (i as i64, if i == 0 { 0 } else if i % 2 == 1 { i as i64 + 1 } else { i as i64 - 1 }) } else { (i as i64, i as i64) };
        st.push(v, build::coded_video_sample(tb, i % 25 == 0, vec![0u8; 1], d, p)).unwrap();
        while ai * 1024 * 25 < (i + 1) * 48_000 {
            st.push(a, build::mp4a_sample(ai, vec![0u8; 1 + (ai % 3) as usize])).unwrap();
            ai += 1;
        }
    }
    let after = NOW.load(Relaxed) - base;
    let push_peak = PEAK.load(Relaxed) - base;
    PEAK.store(NOW.load(Relaxed), Relaxed);
    let end = st.len();
    let (s, total) = st.finish(&Mp4Options::default(), &Mp4Extras::default()).unwrap();
    let fin_peak = PEAK.load(Relaxed) - base;
    let _ = s;
    (after, push_peak, fin_peak, total - end)
}

/// The same shape through MkvStream: heap after the pushes and the finish peak.
fn mkv(vn: u64) -> (usize, usize) {
    let tb = demux_core::Timebase { num: 1, den: 25 };
    let base = NOW.load(Relaxed);
    PEAK.store(base, Relaxed);
    let mut st = build::MkvStream::begin(Len(0)).unwrap();
    let v = st.track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 2, 3], 1920, 1080, tb)).unwrap();
    let a = st.track(build::pcm16_spec(2, 48_000, 2)).unwrap();
    let mut ai = 0u64;
    for i in 0..vn {
        st.push(v, build::coded_video_sample(tb, i % 25 == 0, vec![0u8; 1], i as i64, i as i64)).unwrap();
        while ai * 1024 * 25 < (i + 1) * 48_000 {
            st.push(a, build::pcm16_sample(ai * 1024, &[0i16; 4], 2)).unwrap();
            ai += 1;
        }
    }
    let after = NOW.load(Relaxed) - base;
    let _ = st.finish().unwrap();
    (after, PEAK.load(Relaxed) - base)
}

fn main() {
    for vn in [1_000u64, 180_000] {
        let (after, peak) = mkv(vn);
        println!("mkv video={vn}: after_push={after} B ({:.2} B/video sample) peak={peak} B", after as f64 / vn as f64);
    }
    for (vn, b) in [(1_000u64, false), (100_000, false), (180_000, false), (180_000, true)] {
        let n = vn + (vn * 48_000).div_ceil(25 * 1024);
        let (after, pp, fp, moov) = run(vn, b);
        println!("video={vn} samples={n} bframes={b}: after_push={after} B ({:.1} B/sample) push_peak={pp} B ({:.1} B/sample) finish_peak={fp} B ({:.1} B/sample) moov={moov} B ({:.1} B/sample)",
            after as f64 / n as f64, pp as f64 / n as f64, fp as f64 / n as f64, moov as f64 / n as f64);
    }
}
