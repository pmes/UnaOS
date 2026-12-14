// STREAM-FMP4 design probe (question 7): the READER's heap for the 2-hour shape, full open vs open_indexed (mfra), and
// after load_at to the middle; what one sample costs in the reader (size_of Sample).
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use demux_core::build::{self, MediaTrack, Mp4Extras, Mp4Options};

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

fn tracks(v: usize) -> Vec<MediaTrack> {
    let tb = demux_core::Timebase { num: 1, den: 25 };
    let units = (0..v).map(|k| (k % 25 == 0, vec![k as u8; 1 + k % 3], k as i64, k as i64));
    let video = build::coded_video_track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28], 1920, 1080, tb), tb, units);
    let na = v * 1920 / 1024;
    let audio = MediaTrack { spec: build::mp4a_spec(2, 48_000, 2, &[0x11, 0x90], 3, 128_000), samples: (0..na).map(|a| build::mp4a_sample(a as u64, vec![a as u8; 1 + a % 3])).collect() };
    vec![video, audio]
}

fn main() {
    println!("size_of::<demux_core::Sample>() = {}", std::mem::size_of::<demux_core::Sample>());
    let t = tracks(180_000);
    for (name, o, x) in [
        ("progressive", Mp4Options::default(), Mp4Extras::default()),
        ("fragmented 25, mfra", Mp4Options { fragment: 25, ..Default::default() }, Mp4Extras { mfra: true, ..Default::default() }),
        ("fragmented 25, sidx", Mp4Options { fragment: 25, ..Default::default() }, Mp4Extras { sidx: true, ..Default::default() }),
    ] {
        let f = build::mp4_with(&t, &o, &x);
        let len = f.len();
        let base = NOW.load(Relaxed); PEAK.store(base, Relaxed);
        let mut d = demux_core::Demuxer::open_indexed(f).unwrap();
        let held = NOW.load(Relaxed) - base - len; let peak = PEAK.load(Relaxed) - base - len;
        let idx = d.index().len();
        PEAK.store(NOW.load(Relaxed), Relaxed); let b2 = NOW.load(Relaxed);
        d.load_at(0, 3_600_000_000_000).unwrap();
        let loaded: usize = d.samples().len();
        let held2 = NOW.load(Relaxed) as isize - b2 as isize; let peak2 = PEAK.load(Relaxed) - b2;
        println!("{name}: file {len} B; open_indexed indexed={} index points {idx}: held {held} B (peak {peak}) over the file; load_at(1 h): {loaded} samples in the window, heap {held2:+} B (peak +{peak2})", d.indexed());
    }
}
