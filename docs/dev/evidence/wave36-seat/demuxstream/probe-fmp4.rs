// DEMUX-STREAM-TABLE SR1398: the fragmented-MP4 measure (STREAM-FMP4 owed, not built). The 2-hour shape written by the
// one-shot both ways (progressive; fragmented at one fragment per 25 samples of each track, i.e. 1 s of video), payloads
// of 1-3 bytes so the file is its boxes: the index bytes each way, the reader's heap to open each, and samples read back.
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

fn open(f: Vec<u8>) -> (usize, usize, usize) {
    let base = NOW.load(Relaxed);
    PEAK.store(base, Relaxed);
    let d = demux_core::Demuxer::open(f).unwrap();
    let held = NOW.load(Relaxed) - base;
    let peak = PEAK.load(Relaxed) - base;
    let n: usize = (0..d.tracks().len()).map(|i| d.track_samples(i).count()).sum();
    (n, held, peak)
}

fn main() {
    for v in [180_000usize] {
        let t = tracks(v);
        let n: usize = t.iter().map(|t| t.samples.len()).sum();
        let payload: usize = t.iter().flat_map(|t| t.samples.iter()).map(|s| s.data.len()).sum();
        let prog = build::mp4_with(&t, &Mp4Options::default(), &Mp4Extras::default());
        let frag = build::mp4_with(&t, &Mp4Options { fragment: 25, ..Default::default() }, &Mp4Extras::default());
        let frag_idx = build::mp4_with(&t, &Mp4Options { fragment: 25, ..Default::default() }, &Mp4Extras { sidx: true, mfra: true, ..Default::default() });
        println!("shape: {} video + {} AAC = {} samples, payload {} B", v, n - v, n, payload);
        for (name, f) in [("progressive", prog), ("fragmented (25 per track per fragment)", frag), ("fragmented + sidx + mfra", frag_idx)] {
            let len = f.len();
            let boxes = len - payload;
            let (read, held, peak) = open(f);
            println!("{name}: file {len} B, boxes {boxes} B ({:.2} B/sample), reader reads {read} samples, reader heap held {held} B ({:.1} B/sample), peak {peak} B", boxes as f64 / n as f64, held as f64 / n as f64);
        }
        let frags = v.div_ceil(25).max((n - v).div_ceil(25));
        println!("fragments: {frags}");
    }
}
