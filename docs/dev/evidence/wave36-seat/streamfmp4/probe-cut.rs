// STREAM-FMP4 design probe: a fragmented MP4 (the one-shot's, fragment 25) cut at EVERY byte offset from the start of its
// last fragment to its end: what Demuxer::open / open_partial / open_indexed do (no panic? the whole fragments read?).
use demux_core::build::{self, MediaTrack, Mp4Extras, Mp4Options};
use std::panic::{catch_unwind, AssertUnwindSafe};

fn tracks(v: usize, b: bool) -> Vec<MediaTrack> {
    let tb = demux_core::Timebase { num: 1, den: 25 };
    let units = (0..v).map(move |k| {
        let pts = if !b || k % 25 == 0 { k } else if k % 2 == 1 { k + 1 } else { k - 1 };
        (k % 25 == 0, vec![k as u8; 20 + k % 7], k as i64, pts as i64)
    });
    let video = build::coded_video_track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28], 64, 48, tb), tb, units);
    let na = v * 1920 / 1024;
    let audio = MediaTrack { spec: build::mp4a_spec(2, 48_000, 2, &[0x11, 0x90], 9, 128_000), samples: (0..na).map(|a| build::mp4a_sample(a as u64, vec![a as u8; 5 + a % 3])).collect() };
    vec![video, audio]
}

fn tops(f: &[u8]) -> Vec<(usize, [u8; 4], usize)> {
    let mut p = 0; let mut v = Vec::new();
    while p + 8 <= f.len() { let n = u32::from_be_bytes(f[p..p+4].try_into().unwrap()) as usize; v.push((p, f[p+4..p+8].try_into().unwrap(), n)); p += n.max(8); }
    v
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    for (name, x) in [("plain", Mp4Extras::default()), ("mfra", Mp4Extras { mfra: true, ..Default::default() })] {
        let t = tracks(100, true);
        let total: usize = t.iter().map(|t| t.samples.len()).sum();
        let f = build::mp4_with(&t, &Mp4Options { fragment: 25, ..Default::default() }, &x);
        let top = tops(&f);
        let moofs: Vec<usize> = top.iter().filter(|b| &b.1 == b"moof").map(|b| b.0).collect();
        let last = *moofs.last().unwrap();
        let whole_before = demux_core::Demuxer::open(f[..last].to_vec()).map(|d| (0..d.tracks().len()).map(|i| d.track_samples(i).count()).sum::<usize>());
        println!("[{name}] file {} B, {} samples, {} fragments, last moof at {}; the file cut at the last moof opens: {:?}", f.len(), total, moofs.len(), last, whole_before);
        let mut tally = std::collections::BTreeMap::<String, (usize, usize, usize)>::new();
        for cut in last..f.len() {
            let d = f[..cut].to_vec();
            for (how, r) in [
                ("open", catch_unwind(AssertUnwindSafe(|| demux_core::Demuxer::open(d.clone()).map(|d| (0..d.tracks().len()).map(|i| d.track_samples(i).count()).sum::<usize>())))),
                ("open_partial", catch_unwind(AssertUnwindSafe(|| demux_core::Demuxer::open_partial(d.clone()).map(|d| (0..d.tracks().len()).map(|i| d.track_samples(i).count()).sum::<usize>())))),
                ("open_indexed", catch_unwind(AssertUnwindSafe(|| demux_core::Demuxer::open_indexed(d.clone()).map(|d| (0..d.tracks().len()).map(|i| d.track_samples(i).count()).sum::<usize>())))),
            ] {
                let key = match r { Err(_) => format!("{how}: PANIC"), Ok(Err(e)) => format!("{how}: Err({e:?})"), Ok(Ok(n)) => format!("{how}: Ok({n} samples)") };
                let e = tally.entry(key).or_insert((0, usize::MAX, 0));
                e.0 += 1; e.1 = e.1.min(cut - last); e.2 = e.2.max(cut - last);
            }
        }
        for (k, (n, lo, hi)) in tally { println!("  {k}: {n} cuts (offsets +{lo}..=+{hi} into the last fragment)"); }
    }
}
