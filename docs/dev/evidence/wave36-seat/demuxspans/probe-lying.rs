// DEMUX-READ-SPANS design probe: lying files against TODAY's reader (demux_core at 33fc0ac51).
// Each case is run as its own child process by run.sh (a panic, an abort or a hang is that case's verdict).
// The allocator refuses any single allocation above CAP (1 GiB): an over-allocation is an abort, never a machine OOM.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use demux_core::build::{self, Mp4Extras, Mp4Options};
use demux_core::{Demuxer, Timebase};

const CAP: usize = 1 << 30;
struct Capped;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static BIGGEST_ASK: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Capped {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        BIGGEST_ASK.fetch_max(l.size(), Relaxed);
        if l.size() > CAP {
            return std::ptr::null_mut();
        }
        let n = NOW.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(n, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        BIGGEST_ASK.fetch_max(n, Relaxed);
        if n > CAP {
            return std::ptr::null_mut();
        }
        let now = NOW.fetch_add(n, Relaxed) + n;
        PEAK.fetch_max(now, Relaxed);
        let r = unsafe { System.realloc(p, l, n) };
        NOW.fetch_sub(l.size(), Relaxed);
        r
    }
}
#[global_allocator]
static A: Capped = Capped;

// ---- an MP4 box tree (32-bit sizes; the writer's files) ----
#[derive(Clone)]
struct Bx {
    kind: [u8; 4],
    body: Vec<u8>,
    kids: Option<Vec<Bx>>,
}
const CONT: [&[u8; 4]; 11] = [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"edts", b"mvex", b"moof", b"traf", b"udta", b"dinf"];
fn parse(b: &[u8]) -> Vec<Bx> {
    let mut out = Vec::new();
    let mut p = 0;
    while p + 8 <= b.len() {
        let size = u32::from_be_bytes(b[p..p + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = b[p + 4..p + 8].try_into().unwrap();
        let body = b[p + 8..p + size].to_vec();
        let kids = CONT.contains(&&kind).then(|| parse(&body));
        out.push(Bx { kind, body, kids });
        p += size;
    }
    out
}
fn ser(v: &[Bx]) -> Vec<u8> {
    let mut out = Vec::new();
    for b in v {
        let body = match &b.kids {
            Some(k) => ser(k),
            None => b.body.clone(),
        };
        out.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
        out.extend_from_slice(&b.kind);
        out.extend_from_slice(&body);
    }
    out
}
fn at<'a>(v: &'a mut [Bx], path: &[&[u8; 4]]) -> &'a mut Bx {
    let b = v.iter_mut().find(|b| &b.kind == path[0]).unwrap_or_else(|| panic!("probe: no {:?}", String::from_utf8_lossy(path[0])));
    if path.len() == 1 { b } else { at(b.kids.as_mut().unwrap(), &path[1..]) }
}
fn edit(file: &[u8], path: &[&[u8; 4]], f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut t = parse(file);
    f(&mut at(&mut t, path).body);
    ser(&t)
}

fn pattern(opts: &Mp4Options) -> Vec<u8> {
    build::mp4(&[build::test_pattern_track(1, 16, 16, 25, 10, 5)], opts)
}
fn reordered(opts: &Mp4Options, x: &Mp4Extras) -> Vec<u8> {
    let tb = Timebase { num: 1, den: 25 };
    let units = (0..10).map(|k| (k % 5 == 0, vec![k as u8; 40], k as i64, k as i64 + if k % 2 == 1 { 2 } else { 0 }));
    let t = build::coded_video_track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28], 64, 64, tb), tb, units);
    build::mp4_with(&[t], opts, x)
}
fn be32(v: &mut [u8], o: usize, x: u32) {
    v[o..o + 4].copy_from_slice(&x.to_be_bytes());
}
fn be64(v: &mut [u8], o: usize, x: u64) {
    v[o..o + 8].copy_from_slice(&x.to_be_bytes());
}

// ---- Matroska by hand (8-byte sizes everywhere) ----
fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    let mut v = id.to_vec();
    v.push(0x01);
    v.extend_from_slice(&(body.len() as u64).to_be_bytes()[1..]);
    v.extend_from_slice(body);
    v
}
fn u(x: u64) -> Vec<u8> {
    x.to_be_bytes().to_vec()
}
fn mkv(scale: u64, dd: Option<u64>, clusters: &[Vec<u8>]) -> Vec<u8> {
    let mut f = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"webm"));
    let info = el(&[0x15, 0x49, 0xA9, 0x66], &el(&[0x2A, 0xD7, 0xB1], &u(scale)));
    let mut te = [el(&[0xD7], &u(1)), el(&[0x83], &u(1)), el(&[0x86], b"V_VP8")].concat();
    if let Some(d) = dd {
        te.extend(el(&[0x23, 0xE3, 0x83], &u(d)));
    }
    let tracks = el(&[0x16, 0x54, 0xAE, 0x6B], &el(&[0xAE], &te));
    let mut seg = [info, tracks].concat();
    for c in clusters {
        seg.extend_from_slice(c);
    }
    f.extend(el(&[0x18, 0x53, 0x80, 0x67], &seg));
    f
}
fn cluster(ts: u64, blocks: &[Vec<u8>]) -> Vec<u8> {
    let mut b = el(&[0xE7], &u(ts));
    for x in blocks {
        b.extend_from_slice(x);
    }
    el(&[0x1F, 0x43, 0xB6, 0x75], &b)
}
fn simple(rel: i16, flags: u8, rest: &[u8]) -> Vec<u8> {
    let mut b = vec![0x81];
    b.extend_from_slice(&rel.to_be_bytes());
    b.push(flags);
    b.extend_from_slice(rest);
    el(&[0xA3], &b)
}

fn case(name: &str) -> Option<Vec<u8>> {
    let d = Mp4Options::default();
    Some(match name {
        // MP4, progressive
        "mp4-control" => pattern(&d),
        "mp4-top-largesize-2^63" => {
            let f = pattern(&d);
            let mut v = vec![0, 0, 0, 1, b'f', b't', b'y', b'p'];
            v.extend_from_slice(&(1u64 << 63).to_be_bytes());
            v.extend_from_slice(&f[8..]);
            v
        }
        "mp4-stsz-fixed1-count-u32max" => edit(&pattern(&d), &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsz"], |b| {
            be32(b, 4, 1);
            be32(b, 8, u32::MAX);
            b.truncate(12);
        }),
        "mp4-co64-offset-u64max" => edit(&pattern(&Mp4Options { co64: true, ..Default::default() }), &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"co64"], |b| {
            be64(b, 8, u64::MAX - 4)
        }),
        "mp4-ctts-count-u32max" => edit(&reordered(&d, &Mp4Extras::default()), &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"ctts"], |b| {
            let n = u32::from_be_bytes(b[4..8].try_into().unwrap()) as usize;
            for k in 0..n {
                be32(b, 8 + 8 * k, u32::MAX);
            }
        }),
        "mp4-elst-empty-sum-overflow" => edit(&pattern(&Mp4Options { edits: vec![(1, 0, 0)], ..Default::default() }), &[b"moov", b"trak", b"edts", b"elst"], |b| {
            let mut v = vec![1, 0, 0, 0];
            v.extend_from_slice(&3u32.to_be_bytes());
            for (dur, mt) in [(i64::MAX as u64, -1i64), (i64::MAX as u64, -1), (10, 0)] {
                v.extend_from_slice(&dur.to_be_bytes());
                v.extend_from_slice(&mt.to_be_bytes());
                v.extend_from_slice(&0x10000u32.to_be_bytes());
            }
            *b = v;
        }),
        "mp4-elst-media-time-i64min" => edit(&pattern(&Mp4Options { edits: vec![(1, 0, 0)], ..Default::default() }), &[b"moov", b"trak", b"edts", b"elst"], |b| {
            let mut v = vec![1, 0, 0, 0];
            v.extend_from_slice(&1u32.to_be_bytes());
            v.extend_from_slice(&10u64.to_be_bytes());
            v.extend_from_slice(&i64::MIN.to_be_bytes());
            v.extend_from_slice(&0x10000u32.to_be_bytes());
            *b = v;
        }),
        // MP4, fragmented
        "fmp4-control" => pattern(&Mp4Options { fragment: 5, ..Default::default() }),
        "fmp4-tfdt-near-i64max" => edit(&pattern(&Mp4Options { fragment: 5, ..Default::default() }), &[b"moof", b"traf", b"tfdt"], |b| {
            let mut v = vec![1, 0, 0, 0];
            v.extend_from_slice(&(i64::MAX as u64 - 4).to_be_bytes());
            *b = v;
        }),
        "fmp4-tfhd-base-u64max" => edit(&pattern(&Mp4Options { fragment: 5, ..Default::default() }), &[b"moof", b"traf", b"tfhd"], |b| {
            let id = u32::from_be_bytes(b[4..8].try_into().unwrap());
            let mut v = vec![0, 0, 0, 1];
            v.extend_from_slice(&id.to_be_bytes());
            v.extend_from_slice(&(u64::MAX - 4).to_be_bytes());
            *b = v;
        }),
        "fmp4-trun-count-u32max" => edit(&pattern(&Mp4Options { fragment: 5, ..Default::default() }), &[b"moof", b"traf", b"trun"], |b| be32(b, 4, u32::MAX)),
        // Matroska / WebM
        "mkv-control" => mkv(1_000_000, None, &[cluster(0, &[simple(0, 0x80, &[1, 2, 3]), simple(40, 0, &[4, 5])])]),
        "mkv-cluster-ts-i64max-plus-rel" => mkv(1_000_000, None, &[cluster(i64::MAX as u64, &[simple(1, 0x80, &[1, 2, 3])])]),
        "mkv-ebml-lace-size-sum" => {
            let mut rest = vec![255u8];
            let big = [0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE];
            for _ in 0..255 {
                rest.extend_from_slice(&big);
            }
            rest.extend_from_slice(&[9, 9, 9]);
            mkv(1_000_000, None, &[cluster(0, &[simple(0, 0x80 | (3 << 1), &rest)])])
        }
        "mkv-defaultduration-2^62-laced" => mkv(1_000_000, Some(1 << 62), &[cluster(0, &[simple(0, 0x80 | (1 << 1), &[3, 1, 1, 1, 7, 7, 7, 7])])]),
        "mkv-pts-min-and-max-fill" => mkv(1, None, &[cluster(1 << 63, &[simple(0, 0x80, &[1])]), cluster(i64::MAX as u64, &[simple(0, 0x80, &[2])])]),
        "mkv-segment-size-past-end" => {
            let mut f = mkv(1_000_000, None, &[cluster(0, &[simple(0, 0x80, &[1])])]);
            let k = f.windows(4).position(|w| w == [0x18, 0x53, 0x80, 0x67]).unwrap();
            f[k + 4..k + 12].copy_from_slice(&[0x01, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE]);
            f
        }
        _ => return None,
    })
}

const CASES: [&str; 18] = [
    "mp4-control",
    "mp4-top-largesize-2^63",
    "mp4-stsz-fixed1-count-u32max",
    "mp4-co64-offset-u64max",
    "mp4-ctts-count-u32max",
    "mp4-elst-empty-sum-overflow",
    "mp4-elst-media-time-i64min",
    "fmp4-control",
    "fmp4-tfdt-near-i64max",
    "fmp4-tfhd-base-u64max",
    "fmp4-trun-count-u32max",
    "mkv-control",
    "mkv-cluster-ts-i64max-plus-rel",
    "mkv-ebml-lace-size-sum",
    "mkv-defaultduration-2^62-laced",
    "mkv-pts-min-and-max-fill",
    "mkv-segment-size-past-end",
    "wav-none",
];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (name, open) = (args.get(1).map(String::as_str).unwrap_or("list"), args.get(2).map(String::as_str).unwrap_or("open"));
    if name == "list" {
        for c in CASES.iter().filter(|c| **c != "wav-none") {
            println!("{c}");
        }
        return;
    }
    let file = case(name).expect("unknown case");
    let len = file.len();
    let t0 = std::time::Instant::now();
    let r = match open {
        "open" => Demuxer::open(file).map(|d| d.samples().len()),
        "partial" => Demuxer::open_partial(file).map(|d| d.samples().len()),
        "indexed" => Demuxer::open_indexed(file).map(|d| d.samples().len()),
        _ => panic!("open kind"),
    };
    println!(
        "case={name} open={open} file_bytes={len} result={} ms={} peak_heap={} biggest_ask={}",
        match r {
            Ok(n) => format!("ok samples={n}"),
            Err(e) => format!("refused \"{e}\""),
        },
        t0.elapsed().as_millis(),
        PEAK.load(Relaxed),
        BIGGEST_ASK.load(Relaxed)
    );
}
