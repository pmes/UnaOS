// SPDX-License-Identifier: LGPL-3.0-or-later
//! DEMUX-READ-TABLE (LEDGER SR1476 / SR1477): a progressive MP4's sample table read where it lies
//! (`OpenOptions::paged_table`). Every progressive fixture opened with the paged table answers as the whole table does:
//! the tracks, every packet in the same merged order (ties included), every seek and position; a lying table is refused
//! by name in bounded time with no unbounded allocation; a lie in the middle of a long table plays up to it and is then
//! refused naming the sample; `share()` copies no table.

mod spans_src;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use demux_core::build::{self, Mp4Extras, Mp4Options};
use demux_core::colour::{Colour, Light, Mastering};
use demux_core::{Demuxer, Error, OpenOptions, Packet, ReadAt, ReadFault, Timebase};
use spans_src::Src;

// ---- a counting allocator (one measurement at a time: `ONE`) ----

struct Count;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static BIGGEST: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        BIGGEST.fetch_max(l.size(), Relaxed);
        let n = NOW.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(n, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        BIGGEST.fetch_max(n, Relaxed);
        let now = NOW.fetch_add(n, Relaxed) + n;
        PEAK.fetch_max(now, Relaxed);
        let r = unsafe { System.realloc(p, l, n) };
        NOW.fetch_sub(l.size(), Relaxed);
        r
    }
}
#[global_allocator]
static A: Count = Count;
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn one() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
fn mark() -> usize {
    let n = NOW.load(Relaxed);
    PEAK.store(n, Relaxed);
    BIGGEST.store(0, Relaxed);
    n
}

fn paged() -> OpenOptions {
    OpenOptions { paged_table: true, ..Default::default() }
}

/// TABLE-DEFAULT (SR1509) opt-out: the WHOLE table, the side every paged == whole comparison here holds the paged one to.
fn whole() -> OpenOptions {
    OpenOptions { paged_table: false, ..Default::default() }
}

// ---- the fixtures ----

fn video() -> build::MediaTrack {
    build::test_pattern_track(1, 32, 24, 25, 60, 12)
}
fn audio() -> build::MediaTrack {
    let pcm: Vec<i16> = (0..96_000).map(|i| (i % 300) as i16 - 150).collect();
    build::pcm16_track(2, 48_000, 1, &pcm, 960)
}
/// B pictures: pts = dts + 2 on the odd frames; `n` frames, keyframe every 10, `id`.
fn reordered(id: u32, n: i64) -> build::MediaTrack {
    let tb = Timebase { num: 1, den: 25 };
    let units = (0..n).map(|k| (k % 10 == 0, vec![k as u8; 30 + (k % 7) as usize], k, k + if k % 2 == 1 { 2 } else { 0 }));
    build::coded_video_track(build::coded_video_spec(id, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28], 64, 48, tb), tb, units)
}
/// Sizes 1..=15 (an `stz2` of 4-bit fields once rewritten).
fn tiny(id: u32, n: i64) -> build::MediaTrack {
    let tb = Timebase { num: 1, den: 50 };
    let units = (0..n).map(|k| (k % 5 == 0, vec![k as u8; 1 + (k % 15) as usize], k, k));
    build::coded_video_track(build::coded_video_spec(id, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28], 16, 16, tb), tb, units)
}
fn hevc() -> build::MediaTrack {
    let tb = Timebase { num: 1, den: 25 };
    let mut cfg = vec![1u8; 23];
    cfg[21] = 3;
    let nal = |ty: u8, k: usize| {
        let mut v = vec![0, 0, 0, 6, ty << 1, 1];
        v.extend_from_slice(&[k as u8; 4]);
        v
    };
    let mut units = Vec::new();
    for g in 0..4i64 {
        let b = g * 6;
        units.push((true, nal(21, 0), b, b + 2));
        units.push((false, nal(8, 1), b + 1, b));
        units.push((false, nal(6, 2), b + 2, b + 1));
        for j in 3..6 {
            units.push((false, nal(1, j as usize), b + j, b + j));
        }
    }
    build::coded_video_track(build::coded_video_spec(1, *b"hvc1", Some(*b"hvcC"), cfg, 64, 48, tb), tb, units)
}
fn extras() -> Mp4Extras {
    let colour = Colour {
        primaries: 9,
        transfer: 16,
        matrix: 9,
        full_range: Some(false),
        mastering: Some(Mastering { primaries: [[34000, 16000], [13250, 34500], [7500, 3000]], white: [15635, 16450], max_lum: 10_000_000, min_lum: 50 }),
        light: Some(Light { max_cll: 1000, max_fall: 400 }),
    };
    Mp4Extras {
        edit_lists: vec![(1, vec![(1000, 0, 0x10000), (500, -1, 0x10000), (1000, 2, 0)])],
        sdtp: vec![(1, (0..60).map(|k| if k % 12 == 0 { 0x20 } else { 0x10 }).collect())],
        colour: vec![(1, colour)],
        btrt: vec![(1, (1000, 2000, 1500))],
        chapters: vec![(0, "One".into(), None), (1_000_000_000, "Two".into(), None)],
        ..Default::default()
    }
}

// ---- an MP4 box tree (32-bit sizes; the writer's files) ----
#[derive(Clone)]
struct Bx {
    kind: [u8; 4],
    body: Vec<u8>,
    kids: Option<Vec<Bx>>,
}
const CONT: [&[u8; 4]; 7] = [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"edts", b"udta"];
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
/// Every `stbl` box named `kind`, in trak order.
fn lists<'a>(v: &'a mut [Bx], kind: &[u8; 4]) -> Vec<&'a mut Bx> {
    let mut out = Vec::new();
    for b in v.iter_mut() {
        if &b.kind == kind {
            out.push(b);
        } else if let Some(k) = b.kids.as_mut() {
            out.extend(lists(k, kind));
        }
    }
    out
}
fn be32(v: &mut [u8], o: usize, x: u32) {
    v[o..o + 4].copy_from_slice(&x.to_be_bytes());
}
fn u32at(v: &[u8], o: usize) -> u32 {
    u32::from_be_bytes(v[o..o + 4].try_into().unwrap())
}
/// Edit the moov's tree with `f`, then move every chunk offset by what the moov grew (the writer puts the mdat after it).
fn remoov(file: &[u8], f: impl FnOnce(&mut Vec<Bx>)) -> Vec<u8> {
    let mut t = parse(file);
    let before = ser(&t).len() as i64;
    f(&mut t);
    let delta = ser(&t).len() as i64 - before;
    for b in lists(&mut t, b"stco") {
        for k in 0..(u32at(&b.body, 4) as usize).min((b.body.len() - 8) / 4) {
            let o = 8 + 4 * k;
            let x = u32at(&b.body, o) as i64 + delta;
            be32(&mut b.body, o, x as u32);
        }
    }
    for b in lists(&mut t, b"co64") {
        for k in 0..(u32at(&b.body, 4) as usize).min((b.body.len() - 8) / 8) {
            let o = 8 + 8 * k;
            let x = u64::from_be_bytes(b.body[o..o + 8].try_into().unwrap()) as i64 + delta;
            b.body[o..o + 8].copy_from_slice(&(x as u64).to_be_bytes());
        }
    }
    ser(&t)
}
/// Track `ti`'s `stsz` as one constant size (its samples must all be that size), or as an `stz2` of `bits`-wide fields.
fn resize(file: &[u8], ti: usize, bits: u32) -> Vec<u8> {
    remoov(file, |t| {
        let mut l = lists(t, b"stsz");
        let b = &mut l[ti];
        let n = u32at(&b.body, 8) as usize;
        let sizes: Vec<u32> = (0..n).map(|k| u32at(&b.body, 12 + 4 * k)).collect();
        if bits == 0 {
            assert!(sizes.iter().all(|&s| s == sizes[0]));
            b.body = [vec![0, 0, 0, 0], sizes[0].to_be_bytes().to_vec(), (n as u32).to_be_bytes().to_vec()].concat();
        } else {
            b.kind = *b"stz2";
            let mut v = vec![0, 0, 0, 0, 0, 0, 0, bits as u8];
            v.extend_from_slice(&(n as u32).to_be_bytes());
            match bits {
                4 => v.extend(sizes.chunks(2).map(|c| (c[0] << 4 | c.get(1).copied().unwrap_or(0)) as u8)),
                8 => v.extend(sizes.iter().map(|&s| s as u8)),
                _ => v.extend(sizes.iter().flat_map(|&s| (s as u16).to_be_bytes())),
            }
            b.body = v;
        }
    })
}

/// Every progressive fixture: the writer's shapes (chunked, co64, edits, sdtp + colour + chapters, B pictures held whole
/// and paged, HEVC open GOP, three tracks tied in time, constant sizes, stz2 at 4 / 8 / 16 bits), the four committed
/// `.m4a` files, and a cut file (refused alike).
pub fn fixtures() -> Vec<(String, Vec<u8>)> {
    let o = Mp4Options::default;
    let mut out: Vec<(String, Vec<u8>)> = vec![
        ("prog".into(), build::mp4(&[video(), audio()], &o())),
        ("prog-chunk3-co64".into(), build::mp4(&[video(), audio()], &Mp4Options { chunk: 3, co64: true, ..o() })),
        ("prog-chunk7".into(), build::mp4(&[audio(), video()], &Mp4Options { chunk: 7, ..o() })),
        ("prog-edits".into(), build::mp4(&[video(), audio()], &Mp4Options { edits: vec![(1, 500, 0), (2, 0, 960)], ..o() })),
        ("prog-extras".into(), build::mp4_with(&[video(), audio()], &o(), &extras())),
        ("prog-reordered".into(), build::mp4(&[reordered(1, 40)], &o())),
        ("prog-reordered-paged-ctts".into(), build::mp4(&[reordered(1, 12_000), audio()], &Mp4Options { chunk: 5, ..o() })),
        ("prog-hevc-open-gop".into(), build::mp4(&[hevc(), audio()], &o())),
        ("prog-ties".into(), build::mp4(&[video(), reordered(3, 60), audio(), tiny(4, 120)], &o())),
    ];
    let pcm = build::mp4(&[audio(), video()], &o());
    out.push(("prog-fixed-size".into(), resize(&pcm, 0, 0)));
    let t = build::mp4(&[tiny(1, 301), audio()], &Mp4Options { chunk: 4, ..o() });
    for bits in [4, 8, 16] {
        out.push((format!("prog-stz2-{bits}"), resize(&t, 0, bits)));
    }
    let prog = out[0].1.clone();
    out.push(("prog-cut-half".into(), prog[..prog.len() / 2].to_vec()));
    for n in ["m01", "m04", "m07", "m10"] {
        let p = format!("{}/../audio_core/tests/data/aac/{n}.m4a", env!("CARGO_MANIFEST_DIR"));
        out.push((format!("{n}.m4a"), std::fs::read(&p).unwrap_or_else(|e| panic!("{p}: {e}"))));
    }
    out
}

/// A file whose moov and mdat lie past 4 GiB: a 4 GiB `free` box (largesize) after the ftyp, every `co64` entry moved by it.
/// Served without the hole: it reads as zeros.
struct Far {
    head: Vec<u8>,
    rest: Vec<u8>,
    hole: u64,
}
impl ReadAt for Far {
    fn len(&self) -> u64 {
        self.head.len() as u64 + self.hole + self.rest.len() as u64
    }
    fn read_at(&self, o: u64, b: &mut [u8]) -> Result<usize, ReadFault> {
        let h = self.head.len() as u64;
        let n = b.len().min(32 * 1024);
        let mut done = 0;
        while done < n && o + (done as u64) < self.len() {
            let p = o + done as u64;
            if p < h {
                b[done] = self.head[p as usize];
            } else if p < h + self.hole {
                b[done] = if p - h < 16 { [0, 0, 0, 1, b'f', b'r', b'e', b'e'].get((p - h) as usize).copied().unwrap_or_else(|| self.hole.to_be_bytes()[(p - h - 8) as usize]) } else { 0 };
            } else {
                b[done] = self.rest[(p - h - self.hole) as usize];
            }
            done += 1;
        }
        Ok(done)
    }
}
fn far() -> Arc<Far> {
    let f = build::mp4(&[video(), audio()], &Mp4Options { co64: true, chunk: 2, ..Default::default() });
    let ftyp = u32at(&f, 0) as usize;
    let hole = (1u64 << 32) + 4096;
    let mut t = parse(&f[ftyp..]);
    for b in lists(&mut t, b"co64") {
        for k in 0..u32at(&b.body, 4) as usize {
            let o = 8 + 8 * k;
            let x = u64::from_be_bytes(b.body[o..o + 8].try_into().unwrap()) + hole;
            b.body[o..o + 8].copy_from_slice(&x.to_be_bytes());
        }
    }
    Arc::new(Far { head: f[..ftyp].to_vec(), rest: ser(&t), hole })
}

// ---- the comparison ----

fn next(d: &mut Demuxer) -> Result<Option<Packet>, String> {
    d.try_next_packet().map_err(|e| e.to_string())
}

/// `n` packets (or to the end) with the cursor's position before each.
fn run(d: &mut Demuxer, n: usize) -> Vec<(usize, Result<Option<Packet>, String>)> {
    let mut v = Vec::new();
    for _ in 0..n {
        let at = d.position();
        let p = next(d);
        let end = !matches!(p, Ok(Some(_)));
        v.push((at, p));
        if end {
            break;
        }
    }
    v
}

/// The paged open of `src` answers as its whole-table open: tracks, every packet, seeks, positions, a share; at `cache`
/// pages per list. Returns the packet count.
fn equal_to_the_whole(name: &str, src: Arc<dyn ReadAt>, cache: u32) -> usize {
    let whole = Demuxer::open_at(src.clone(), whole());
    let pg = Demuxer::open_at(src.clone(), OpenOptions { page_cache: cache, ..paged() });
    let (mut w, mut p) = match (whole, pg) {
        (Ok(w), Ok(p)) => (w, p),
        (w, p) => {
            let (w, p) = (w.err().map(|e| e.to_string()), p.err().map(|e| e.to_string()));
            // a file cut short: the whole table refuses its last samples as truncated after expanding them; the paged
            // open refuses the same file at its last-chunk check, by name
            let cut = w.as_deref() == Some("truncated container") && p.as_deref() == Some("invalid container: the sample table names bytes past the end of the file");
            assert!(w == p || cut, "{name}: the same refusal: {w:?} {p:?}");
            assert!(w.is_some() && p.is_some(), "{name}: both refuse");
            return 0;
        }
    };
    if !p.paged() {
        // a fragmented file (m07.m4a holds moofs): the option opens it exactly as before
        assert_eq!((w.samples(), w.tracks()), (p.samples(), p.tracks()), "{name}: not progressive, opened as before");
        return 0;
    }
    assert!(!w.paged(), "{name}");
    assert_eq!(format!("{:?}", w.tracks()), format!("{:?}", p.tracks()), "{name}: tracks");
    assert_eq!((w.format(), w.duration_ns(), w.declared_duration_ns(), w.index()), (p.format(), p.duration_ns(), p.declared_duration_ns(), p.index()), "{name}");
    for ti in 0..w.tracks().len() {
        assert_eq!(w.edit_list(ti), p.edit_list(ti), "{name}: edits {ti}");
    }
    let total = w.samples().len();
    let all = run(&mut w, usize::MAX);
    assert_eq!(all, run(&mut p, usize::MAX), "{name}: every packet, in the merged order");
    assert_eq!(all.len(), total + 1, "{name}: the stream ends");
    // seeks on every track, then the packets after
    for ti in 0..w.tracks().len() {
        for t in [i64::MIN, -1, 0, 1_000_000, 40_000_000, 333_000_000, 1_000_000_000, 1_700_000_000, 7_000_000_000, i64::MAX] {
            assert_eq!(w.seek_track(ti, t), p.seek_track(ti, t), "{name}: seek {ti} {t}");
            assert_eq!(run(&mut w, 40), run(&mut p, 40), "{name}: after seek {ti} {t}");
        }
    }
    assert_eq!(w.seek(900_000_000), p.seek(900_000_000), "{name}: seek");
    assert_eq!(run(&mut w, 25), run(&mut p, 25), "{name}: after seek");
    for at in [0, 1, 7, total / 3, total / 2, total.saturating_sub(1), total, total + 5] {
        w.set_position(at);
        p.set_position(at);
        assert_eq!(run(&mut w, 20), run(&mut p, 20), "{name}: from position {at}");
    }
    w.rewind();
    p.rewind();
    assert_eq!(run(&mut w, 10), run(&mut p, 10), "{name}: rewound");
    let mut ws = w.share();
    let mut ps = p.share();
    assert!(ps.paged());
    assert_eq!(run(&mut ws, 60), run(&mut ps, 60), "{name}: a share");
    assert_eq!(run(&mut w, 10), run(&mut p, 10), "{name}: the cursor a share left");
    total
}

#[test]
fn every_progressive_fixture_answers_alike_paged_and_whole() {
    let _one = one();
    let mut n = 0;
    for (name, f) in fixtures() {
        for max in [32 * 1024, 7] {
            let got = equal_to_the_whole(&name, Src::new(f.clone(), max), demux_core::table_at::PAGE_CACHE);
            n += (got > 0) as usize;
        }
        // the fragmented files and Matroska never take the paged table: the option opens them as before
    }
    assert!(n >= 2 * 16, "{n} fixtures compared");
    assert!(equal_to_the_whole("co64 past 4 GiB", far(), 1) > 100);
}

#[test]
fn the_page_cache_size_changes_no_answer() {
    let _one = one();
    for (name, f) in fixtures().into_iter().filter(|f| f.0.starts_with("prog-")) {
        for cache in [0, 2, 4] {
            equal_to_the_whole(&format!("{name} cache {cache}"), Src::new(f.clone(), 32 * 1024), cache);
        }
    }
}

#[test]
fn a_file_that_is_not_progressive_opens_as_before_with_the_option() {
    let _one = one();
    let frag = build::mp4_with(&[video(), audio()], &Mp4Options { fragment: 12, ..Default::default() }, &Mp4Extras { mfra: true, ..Default::default() });
    let mkv = build::mkv(&[video(), audio()], &build::MkvOptions::default());
    for f in [frag, mkv] {
        let a = Demuxer::open_at(Src::new(f.clone(), 32 * 1024), OpenOptions::default()).unwrap();
        let b = Demuxer::open_at(Src::new(f.clone(), 32 * 1024), paged()).unwrap();
        assert!(!b.paged());
        assert_eq!(a.samples(), b.samples());
        let c = Demuxer::open_indexed_at(Src::new(f, 32 * 1024), paged()).unwrap();
        assert!(!c.paged());
    }
    // an index open of a progressive file opens it whole: with the option, paged
    let p = build::mp4(&[video(), audio()], &Mp4Options::default());
    assert!(Demuxer::open_indexed_at(Src::new(p.clone(), 32 * 1024), paged()).unwrap().paged());
    // a partial open keeps the whole table (its rule drops the samples past the cut)
    assert!(!Demuxer::open_partial_at(Src::new(p, 32 * 1024), paged()).unwrap().paged());
}

#[test]
fn a_fault_at_any_call_refuses_or_keeps_the_cursor() {
    let _one = one();
    let f = fixtures().into_iter().find(|f| f.0 == "prog-reordered-paged-ctts").unwrap().1;
    let calls = {
        let s = Src::new(f.clone(), 32 * 1024);
        let mut d = Demuxer::open_at(s.clone(), paged()).unwrap();
        while d.try_next_packet().unwrap().is_some() {}
        s.calls()
    };
    let want: Vec<_> = {
        let mut d = Demuxer::open_at(Src::new(f.clone(), 32 * 1024), whole()).unwrap();
        run(&mut d, usize::MAX)
    };
    for k in (0..calls).step_by(3) {
        for busy in [true, false] {
            let s = Src::failing(f.clone(), 32 * 1024, k, busy);
            let mut d = match Demuxer::open_at(s, paged()) {
                Ok(d) => d,
                Err(e) => {
                    assert!(matches!(e, Error::Read(_)), "call {k}: {e}");
                    continue;
                }
            };
            let mut got = Vec::new();
            let mut faults = 0;
            loop {
                let at = d.position();
                match d.try_next_packet() {
                    Ok(p) => {
                        let end = p.is_none();
                        got.push((at, Ok(p)));
                        if end {
                            break;
                        }
                    }
                    Err(Error::Read(_)) => {
                        faults += 1;
                        assert_eq!(d.position(), at, "call {k}: a fault keeps the cursor");
                        assert!(faults == 1, "call {k}: one fault only");
                    }
                    Err(e) => panic!("call {k}: {e}"),
                }
            }
            assert_eq!(got, want, "call {k} busy={busy}: asked again, the same stream");
        }
    }
}

// ---- lying tables ----

fn pattern(n: u32, opts: &Mp4Options) -> Vec<u8> {
    build::mp4(&[build::test_pattern_track(1, 16, 16, 25, n, 5)], opts)
}
fn stbl_body(file: &[u8], kind: &[u8; 4], f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    remoov(file, |t| f(&mut lists(t, kind)[0].body))
}

/// The lying-table cases a paged open meets, each with the answer (`Ok(packets played)` or the refusal) it must give.
fn lying() -> Vec<(&'static str, Vec<u8>, Result<usize, &'static str>)> {
    let p = || pattern(10, &Mp4Options::default());
    let len = p().len() as u32;
    vec![
        ("control", p(), Ok(10)),
        ("stsz count past its box", stbl_body(&p(), b"stsz", |b| be32(b, 8, 1_000_000)), Err("truncated container")),
        ("stsz count u32::MAX", stbl_body(&p(), b"stsz", |b| be32(b, 8, u32::MAX)), Err("a sample table of 240518168520 B is above the cap of 1073741824 B")),
        ("stsz fixed count u32::MAX", stbl_body(&p(), b"stsz", |b| {
            be32(b, 4, 1);
            be32(b, 8, u32::MAX);
            b.truncate(12);
        }), Err("a sample table of 240518168520 B is above the cap of 1073741824 B")),
        ("stco count past its box", stbl_body(&p(), b"stco", |b| be32(b, 4, 1_000_000)), Err("truncated container")),
        ("ctts count past its box", stbl_body(&build::mp4(&[reordered(1, 10)], &Mp4Options::default()), b"ctts", |b| be32(b, 4, 1_000_000)), Err("truncated container")),
        ("stsc first_chunk does not increase", stbl_body(&p(), b"stsc", |b| {
            *b = [vec![0, 0, 0, 0], 2u32.to_be_bytes().to_vec(), [1u32, 1, 1, 1, 1, 1].iter().flat_map(|x| x.to_be_bytes()).collect()].concat();
        }), Err("invalid container: stsc first_chunk does not increase")),
        ("stsc describes fewer samples", stbl_body(&p(), b"stsc", |b| {
            *b = [vec![0, 0, 0, 0], 2u32.to_be_bytes().to_vec(), [1u32, 1, 1, 9, 0, 1].iter().flat_map(|x| x.to_be_bytes()).collect()].concat();
        }), Err("invalid container: stsc/stco describe fewer samples than stsz")),
        ("stsc samples per chunk u32::MAX", stbl_body(&p(), b"stsc", |b| be32(b, 12, u32::MAX)), Ok(10)),
        ("the last chunk past the file", stbl_body(&p(), b"stco", |b| be32(b, 8 + 4 * 9, len + 100)), Err("invalid container: the sample table names bytes past the end of the file")),
        ("a middle chunk past the file", stbl_body(&p(), b"stco", |b| be32(b, 8 + 4 * 4, len + 100)), Ok(4)),
        ("a middle chunk at u32::MAX", stbl_body(&p(), b"stco", |b| be32(b, 8 + 4 * 6, u32::MAX)), Ok(6)),
        ("a size past the file", stbl_body(&p(), b"stsz", |b| be32(b, 12 + 4 * 5, 0x7FFF_FFFF)), Ok(5)),
        ("stts deltas near i64", stbl_body(&p(), b"stts", |b| {
            *b = [vec![0, 0, 0, 0], 1u32.to_be_bytes().to_vec(), 10u32.to_be_bytes().to_vec(), u32::MAX.to_be_bytes().to_vec()].concat();
        }), Ok(10)),
        ("stss naming no sample", stbl_body(&p(), b"stss", |b| be32(b, 8, u32::MAX)), Ok(10)),
        ("sdtp shorter than the table", stbl_body(&build::mp4_with(&[build::test_pattern_track(1, 16, 16, 25, 10, 5)], &Mp4Options::default(), &Mp4Extras { sdtp: vec![(1, vec![0x10; 10])], ..Default::default() }), b"sdtp", |b| b.truncate(6)), Ok(10)),
        ("stsz box cut to its header", stbl_body(&p(), b"stsz", |b| b.truncate(6)), Err("truncated container")),
    ]
}

/// Opens with the paged table and plays to the end: `Ok(packets)` or the first refusal (the open's, or the stream's).
fn paged_answer(file: &[u8], max: usize) -> (Result<usize, String>, Option<Demuxer>) {
    let mut d = match Demuxer::open_at(Src::new(file.to_vec(), max), paged()) {
        Ok(d) => d,
        Err(e) => return (Err(e.to_string()), None),
    };
    let mut n = 0;
    loop {
        match d.try_next_packet() {
            Ok(Some(_)) => n += 1,
            Ok(None) => return (Ok(n), Some(d)),
            Err(e) => {
                if n == 0 {
                    return (Err(e.to_string()), Some(d));
                }
                return (Ok(n), Some(d));
            }
        }
        assert!(n < 10_000_000, "a stream that ends");
    }
}

#[test]
fn every_lying_table_is_answered_by_name_in_bounded_time() {
    let _one = one();
    let cases = lying();
    for (name, file, want) in cases {
        for max in [32 * 1024, 1] {
            mark();
            let t0 = std::time::Instant::now();
            let (got, d) = paged_answer(&file, max);
            let ms = t0.elapsed().as_millis();
            let big = BIGGEST.load(Relaxed);
            assert!(ms < 2_000, "{name}: {ms} ms");
            assert!(big <= 64 * 1024 + 2 * file.len(), "{name}: an allocation of {big} B for a file of {} B", file.len());
            assert_eq!(got, want.map_err(String::from), "{name} max={max}");
            if let (Ok(n), Some(d)) = (&got, &d) {
                if *n < 10 {
                    assert!(!d.index_trusted(), "{name}: a table that lied is not trusted");
                    let (t, k, off) = d.table_refusal().expect("the refusal names the sample");
                    assert_eq!((t, k), (0, *n as u64), "{name}: {off}");
                }
            }
        }
    }
}

/// C8: a lie at 50 % of a long table: playback up to it equals the honest file's, then the refusal names the sample
/// and its offset, and the table is no longer trusted.
#[test]
fn a_lie_in_the_middle_of_a_long_table_plays_up_to_it_then_names_the_sample() {
    let _one = one();
    let honest = build::mp4(&[build::test_pattern_track(1, 16, 16, 25, 20_000, 25)], &Mp4Options::default());
    let len = honest.len() as u32;
    let lie = stbl_body(&honest, b"stco", |b| be32(b, 8 + 4 * 10_000, len + 7));
    let mut want = Demuxer::open_at(Src::new(honest, 32 * 1024), whole()).unwrap();
    assert!(Demuxer::open_at(Src::new(lie.clone(), 32 * 1024), whole()).is_err(), "the whole table refuses it at open");
    let mut d = Demuxer::open_at(Src::new(lie, 32 * 1024), paged()).unwrap();
    for k in 0..10_000 {
        assert_eq!(d.try_next_packet().unwrap(), want.try_next_packet().unwrap(), "packet {k}");
    }
    assert!(d.index_trusted());
    let e = d.try_next_packet().unwrap_err();
    assert_eq!(e, Error::Invalid(demux_core::table_at::PAST));
    assert_eq!(d.table_refusal(), Some((0, 10_000, len as u64 + 7)));
    assert!(!d.index_trusted());
    assert_eq!(d.position(), 10_000, "the cursor stays at the sample it refused");
    assert!(d.try_next_packet().is_err(), "asked again, the same refusal");
    // a seek past it plays on
    assert!(d.seek_track(0, 600_000_000_000).is_some());
    assert!(d.try_next_packet().unwrap().is_some());
}

/// share() hands the tables through an Arc: a share allocates its cursor (a few hundred bytes), never a table.
#[test]
fn a_share_copies_no_table() {
    let _one = one();
    let f = build::mp4(&[reordered(1, 30_000), audio()], &Mp4Options::default());
    let d = Demuxer::open_at(Src::new(f, 32 * 1024), paged()).unwrap();
    let base = mark();
    let s = d.share();
    let (held, big) = (NOW.load(Relaxed) - base, BIGGEST.load(Relaxed));
    assert!(s.paged());
    assert!(held <= 2048 && big <= 1024, "a share held {held} B, its biggest allocation {big} B");
    drop(s);
}

// ---- SR1477: the fallible accessors and demux_core's own readers answer wholly ----

/// Every accessor of a paged open equals the whole table's answer (and the whole table's twins equal its infallible ones).
fn accessors_equal(name: &str, f: &[u8]) {
    let src = Src::new(f.to_vec(), 32 * 1024);
    let (Ok(mut w), Ok(mut p)) = (Demuxer::open_at(src.clone(), whole()), Demuxer::open_at(src.clone(), paged())) else { return };
    if !p.paged() {
        return;
    }
    for ti in 0..w.tracks().len() {
        let ws: Vec<_> = w.track_samples(ti).copied().collect();
        assert_eq!(w.try_track_samples(ti).collect::<Result<Vec<_>, _>>().unwrap(), ws, "{name} {ti}: the twin over the whole table");
        assert_eq!(p.try_track_samples(ti).collect::<Result<Vec<_>, _>>().unwrap(), ws, "{name} {ti}: try_track_samples");
        let n = ws.len() as u64;
        for k in [0, 1, n / 3, n / 2, n.saturating_sub(1), n, n + 5] {
            assert_eq!(p.sample(ti, k).unwrap(), w.sample(ti, k).unwrap(), "{name} {ti} sample {k}");
            assert_eq!(w.sample(ti, k).unwrap(), ws.get(k as usize).copied(), "{name} {ti} sample {k} of the whole");
        }
        assert_eq!(p.track_bytes(ti).unwrap(), ws.iter().map(|s| s.size as u64).sum::<u64>(), "{name} {ti}: bytes");
        assert_eq!(p.track_bytes(ti).unwrap(), w.track_bytes(ti).unwrap(), "{name} {ti}: bytes, asked again");
        for t in [i64::MIN, -1, 0, 1, 20_000_000, 40_000_000, 333_000_000, 1_000_000_000, 1_700_000_000, i64::MAX] {
            assert_eq!(p.count_before(ti, t).unwrap(), w.count_before(ti, t).unwrap(), "{name} {ti} count_before {t}");
            let key = w.keyframe_at_or_before(ti, t).unwrap();
            assert_eq!(p.keyframe_at_or_before(ti, t).unwrap(), key, "{name} {ti} key {t}");
            assert_eq!(key.map(|x| x.1), w.keyframe_before(ti, t).map(|x| x.1), "{name} {ti} key {t}: keyframe_before's pts");
            let reads: Vec<_> = w.samples_from(ti, t).collect();
            assert_eq!(w.try_samples_from(ti, t).collect::<Result<Vec<_>, _>>().unwrap(), reads, "{name} {ti} from {t}: the whole twin");
            assert_eq!(p.try_samples_from(ti, t).collect::<Result<Vec<_>, _>>().unwrap(), reads, "{name} {ti} from {t}");
            assert_eq!(demux_core::key::keyframe_ns(&p, ti, t), demux_core::key::keyframe_ns(&w, ti, t), "{name} {ti} key::keyframe_ns {t}");
        }
    }
    let all: Vec<usize> = (0..w.tracks().len()).collect();
    assert_eq!(demux_core::key::duration_ns(&p, &all), demux_core::key::duration_ns(&w, &all), "{name}: key::duration_ns");
    assert_eq!(p.survey(), w.survey(), "{name}: survey");
    assert_eq!(p.try_survey().unwrap(), w.try_survey().unwrap(), "{name}: try_survey");
    let colour_of = |_: &demux_core::Track, b: &[u8]| Some(Colour { primaries: b.len() as u8, transfer: b.first().copied().unwrap_or(0), matrix: 1, full_range: None, mastering: None, light: None });
    assert_eq!(p.try_fill_colour(colour_of).unwrap(), w.try_fill_colour(colour_of).unwrap(), "{name}: fill_colour");
    assert_eq!(format!("{:?}", p.tracks()), format!("{:?}", w.tracks()), "{name}: the colour from the first sample");
}

#[test]
fn every_accessor_answers_wholly_on_a_paged_open() {
    let _one = one();
    for (name, f) in fixtures() {
        accessors_equal(&name, &f);
    }
    // an index open holds a window: refused by name, never a partial answer
    let frag = build::mp4_with(&[video(), audio()], &Mp4Options { fragment: 12, ..Default::default() }, &Mp4Extras { mfra: true, ..Default::default() });
    let d = Demuxer::open_indexed(frag).unwrap();
    assert!(d.indexed());
    let refused = Error::Unsupported(demux_core::table_at::WINDOW);
    assert_eq!(d.try_track_samples(0).next(), Some(Err(refused.clone())));
    assert_eq!(d.sample(0, 0), Err(refused.clone()));
    assert_eq!(d.count_before(0, 0), Err(refused.clone()));
    assert_eq!(d.keyframe_at_or_before(0, 0), Err(refused.clone()));
    assert_eq!(d.track_bytes(0), Err(refused.clone()));
    assert_eq!(d.try_samples_from(0, 0).next(), Some(Err(refused)));
}

/// The coordinator's condition (2): the infallible accessors that answer EMPTY on a paged open are a closed set. Each is
/// empty here with `paged()` true; and the sources are read so that a new one cannot join unnoticed: every `pub fn` of the
/// Demuxer whose doc's first line says EMPTY on a paged open is in the set, and every `pub fn` that hands out a sample
/// without a `Result` is one of them.
#[test]
fn the_accessors_that_answer_empty_on_a_paged_open_are_a_closed_set() {
    let _one = one();
    let f = build::mp4(&[video(), audio()], &Mp4Options::default());
    let d = Demuxer::open_at(Src::new(f, 32 * 1024), paged()).unwrap();
    assert!(d.paged() && d.tracks().iter().all(|t| t.sample_count > 0));
    assert!(d.samples().is_empty());
    assert_eq!(d.track_samples(0).count(), 0);
    assert_eq!(d.samples_from(0, 0).count(), 0);
    assert_eq!(d.keyframe_before(0, 0), None);
    assert_eq!(d.first_sample(0), None);
    let set = ["samples", "track_samples", "keyframe_before", "samples_from", "first_sample"];
    let mut marked = Vec::new();
    let mut handing = Vec::new();
    for file in ["src/lib.rs", "src/at.rs", "src/table_at.rs", "src/survey.rs", "src/colour.rs", "src/key.rs"] {
        let text = std::fs::read_to_string(format!("{}/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            let Some(rest) = l.trim_start().strip_prefix("pub fn ") else { continue };
            let name = rest.split(['(', '<']).next().unwrap().to_string();
            let mut doc = i;
            while doc > 0 && lines[doc - 1].trim_start().starts_with("///") {
                doc -= 1;
            }
            if doc < i && lines[doc].contains("EMPTY on a paged open") {
                marked.push(name.clone());
            }
            let sig: String = lines[i..].iter().take(4).copied().collect::<Vec<_>>().join(" ");
            let ret = sig.split('{').next().unwrap().rsplit("->").next().unwrap_or("");
            if sig.contains("&self") && ret.contains("Sample") && !ret.contains("Result") && !ret.contains("TrackSamples") {
                handing.push(name);
            }
        }
    }
    marked.sort();
    let mut want: Vec<String> = set.iter().map(|s| s.to_string()).collect();
    want.sort();
    assert_eq!(marked, want, "the accessors marked EMPTY on a paged open");
    for h in &handing {
        assert!(want.contains(h), "{h} hands out samples without a Result and is not in the closed set");
    }
}

// ---- TABLE-DEFAULT (LEDGER SR1509): paged is the default, and no caller outside demux_core reads an EMPTY accessor ----

/// The five accessors that answer EMPTY on a paged open, as calls.
const EMPTY_SET: [&str; 5] = [".samples(", ".track_samples(", ".samples_from(", ".keyframe_before(", ".first_sample("];

/// One line's code: `//` comments and string / char literals blanked (a guard named there is no guard).
fn code_of(line: &str) -> String {
    let (mut out, mut it, mut in_str) = (String::new(), line.chars().peekable(), false);
    while let Some(c) = it.next() {
        if in_str {
            match c {
                '\\' => {
                    it.next();
                }
                '"' => {
                    in_str = false;
                    out.push('"');
                }
                _ => out.push(' '),
            }
            continue;
        }
        match c {
            '"' => {
                in_str = true;
                out.push('"');
            }
            '/' if it.peek() == Some(&'/') => break,
            _ => out.push(c),
        }
    }
    out
}

/// The lines of `text` that call one of the five without naming the open kind they hold IN CODE (`indexed()` or
/// `in_memory()`: an index open's window, a memory open's table). `#[cfg(test)]` modules are skipped.
fn unguarded(text: &str) -> Vec<(usize, String)> {
    let (mut out, mut skip_depth, mut armed, mut depth) = (Vec::new(), None::<i64>, false, 0i64);
    for (n, line) in text.lines().enumerate() {
        let code = code_of(line);
        if code.trim_start().starts_with("#[cfg(test)]") {
            armed = true;
        }
        if armed && skip_depth.is_none() && code.contains("mod ") && code.contains('{') {
            skip_depth = Some(depth);
            armed = false;
        }
        let before = depth;
        depth += code.matches('{').count() as i64 - code.matches('}').count() as i64;
        if let Some(d) = skip_depth {
            if depth <= d && before > d {
                skip_depth = None;
            }
            continue;
        }
        if EMPTY_SET.iter().any(|c| code.contains(c)) && !code.contains("indexed()") && !code.contains("in_memory()") {
            out.push((n + 1, line.trim().to_string()));
        }
    }
    out
}

#[test]
fn paged_is_the_default_and_no_caller_outside_reads_an_empty_accessor() {
    // the default: the `_at` opens read a progressive table through its pages; a memory open keeps its table
    assert!(OpenOptions::default().paged_table, "TABLE-DEFAULT: paged is the default");
    let f = build::mp4(&[video(), audio()], &Mp4Options::default());
    let d = Demuxer::open_at(Src::new(f.clone(), 32 * 1024), OpenOptions::default()).unwrap();
    assert!(d.paged() && d.samples().is_empty(), "an open_at of a progressive film is paged by default");
    let m = Demuxer::open(f).unwrap();
    assert!(!m.paged() && !m.samples().is_empty(), "a memory open is unchanged: its table in hand");
    // the scan's controls: a bare call, a guard only in a comment, a guard only in a string are each found; a real branch
    // is not; a #[cfg(test)] module is skipped
    assert_eq!(unguarded("let n = d.track_samples(0).count();").len(), 1);
    assert_eq!(unguarded("let n = d.track_samples(0).count(); // d.indexed() is checked above").len(), 1);
    assert_eq!(unguarded("let n = d.track_samples(0).count(); let w = \"indexed()\";").len(), 1);
    assert_eq!(unguarded("let n = if d.indexed() { d.track_samples(0).count() } else { 0 };").len(), 0);
    assert_eq!(unguarded("#[cfg(test)]\nmod tests {\n    fn t() { d.samples(); }\n}\nfn f() { d.first_sample(0); }").len(), 1);
    // the census: every crate outside demux_core that links it (the kernel tree is not scanned: TABLE-CALLERS-KERNEL)
    let root = format!("{}/../../../..", env!("CARGO_MANIFEST_DIR"));
    let dirs = ["handlers/stria/src", "libs/gneiss_pal/src", "unaos/libs/media/audio_core/src", "unaos/libs/media/thumb_core/src", "unaos/libs/media/export_core/src", "unaos/libs/media/timeline_core/src", "tools/nle/src", "tools/play-check/src"];
    let (mut files, mut found) = (0, Vec::new());
    let mut stack: Vec<std::path::PathBuf> = dirs.iter().map(|d| std::path::Path::new(&root).join(d)).collect();
    while let Some(p) = stack.pop() {
        if p.is_dir() {
            stack.extend(std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
            continue;
        }
        if p.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap();
        if !text.contains("Demuxer") {
            continue;
        }
        files += 1;
        found.extend(unguarded(&text).into_iter().map(|(n, l)| format!("{}:{n}: {l}", p.display())));
    }
    assert!(files >= 10, "the scan read {files} files that name Demuxer");
    assert!(found.is_empty(), "calls of an accessor that is EMPTY on a paged open, outside demux_core, with no indexed() / in_memory() branch:\n{}", found.join("\n"));
}

// ---- SR1477: the 2-hour progressive film, GENERATED (never materialised) ----

/// The 2-hour films: DEMUX-TEST-KIT (SR1488), the one kit.
use demux_core::testkit::film;
const SECONDS: i64 = demux_core::testkit::SECONDS as i64;

/// A rolling hash over packets (FNV-1a over every field and byte), the stream never collected.
fn play_hash(d: &mut Demuxer) -> (u64, u64) {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut n = 0;
    let mut eat = |x: &[u8]| {
        for &b in x {
            h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
    };
    while let Some(p) = d.try_next_packet().unwrap() {
        eat(&p.track.to_le_bytes());
        eat(&p.pts.to_le_bytes());
        eat(&p.dts.to_le_bytes());
        eat(&p.duration.to_le_bytes());
        eat(&[p.keyframe as u8]);
        eat(&p.data);
        n += 1;
    }
    (h, n)
}

/// The measured table: held bytes, open calls and bytes, calls per seek, before (the whole table) and after (paged), with
/// and without B pictures; the merged order of the paged cursor against the whole table's by a rolling hash.
#[test]
fn a_two_hour_progressive_film_holds_its_runs_not_its_table() {
    let _one = one();
    let mut rows = Vec::new();
    for b in [false, true] {
        let f = film(b);
        let len = f.len();
        // before: the whole table
        let base = mark();
        let c0 = f.at();
        let mut w = Demuxer::open_at(f.clone(), whole()).unwrap();
        let (wc, wb) = (f.at().0 - c0.0, f.at().1 - c0.1);
        let (w_held, w_peak) = (NOW.load(Relaxed) - base, PEAK.load(Relaxed) - base);
        assert_eq!(w.samples().len(), 517_500);
        // after: paged
        let base = mark();
        let c0 = f.at();
        let mut p = Demuxer::open_at(f.clone(), paged()).unwrap();
        let (pc, pb) = (f.at().0 - c0.0, f.at().1 - c0.1);
        let (p_held, p_peak) = (NOW.load(Relaxed) - base, PEAK.load(Relaxed) - base);
        assert!(p.paged());
        assert_eq!(format!("{:?}", p.tracks()), format!("{:?}", w.tracks()), "b={b}");
        // seeks: the call and the first packet (the reference track's keyframe), cold pages each time
        let mut seek_max = 0;
        let mut seek_sum = 0;
        for i in 0..20i64 {
            let t = (i * 359 + 13) * 1_000_000_000 + 500_000_000;
            let mut c = p.share();
            let c0 = f.at();
            let got = c.seek_track(0, t);
            let first = c.try_next_packet().unwrap().unwrap();
            let calls = f.at().0 - c0.0;
            assert_eq!(got, w.seek_track(0, t), "b={b} seek {t}");
            assert_eq!(Some(first), w.try_next_packet().unwrap(), "b={b} seek {t}: the first packet");
            seek_max = seek_max.max(calls);
            seek_sum += calls;
        }
        // the order: the whole stream, paged against the whole table, by a rolling hash
        w.rewind();
        p.rewind();
        let (wh, wn) = play_hash(&mut w);
        let held_play = NOW.load(Relaxed);
        let (ph, pn) = play_hash(&mut p);
        assert_eq!((ph, pn), (wh, wn), "b={b}: the merged order and every byte");
        assert!(NOW.load(Relaxed) <= held_play + 512 * 1024, "b={b}: playing held more");
        rows.push(format!(
            "2 h progressive, B pictures {b:5} (file {len} B, 517,500 samples) | whole table: open {wc} calls {wb} B, held {w_held} B, peak {w_peak} B | paged: open {pc} calls {pb} B, held {p_held} B, peak {p_peak} B | seek + first packet: max {seek_max} calls, mean {:.1}",
            seek_sum as f64 / 20.0
        ));
        assert!(p_held < 1 << 20, "b={b}: paged held {p_held} B");
        assert!(seek_max <= 4, "b={b}: a seek took {seek_max} calls");
        if !b {
            assert!(pc < 30, "the open: {pc} calls");
        }
        drop((w, p));
    }
    for r in &rows {
        println!("{r}");
    }
}

/// C10: the page cache, measured. Seek-then-play (20 seeks, 75 packets after each) and reverse scrub (from 2 h back to
/// 0, one second a step: a seek and its keyframe), at 0 / 1 / 2 / 4 pages per list; the calls and bytes.
#[test]
fn the_page_cache_is_a_measured_choice() {
    let _one = one();
    let f = film(true);
    let mut rows = Vec::new();
    let mut calls = Vec::new();
    for cache in [0u32, 1, 2, 4] {
        let mut d = Demuxer::open_at(f.clone(), OpenOptions { page_cache: cache, ..paged() }).unwrap();
        let c0 = f.at();
        for i in 0..20i64 {
            d.seek_track(0, (i * 359 + 13) * 1_000_000_000);
            for _ in 0..75 {
                d.try_next_packet().unwrap().unwrap();
            }
        }
        let play = (f.at().0 - c0.0, f.at().1 - c0.1);
        let c0 = f.at();
        let base = mark();
        for s in (0..SECONDS).rev().step_by(36) {
            d.seek_track(0, s * 1_000_000_000);
            d.try_next_packet().unwrap().unwrap();
        }
        let scrub = (f.at().0 - c0.0, f.at().1 - c0.1);
        let peak = PEAK.load(Relaxed) - base;
        rows.push(format!("cache {cache} page(s) per list | seek-then-play: {} calls {} B | reverse scrub (200 steps): {} calls {} B, peak +{peak} B", play.0, play.1, scrub.0, scrub.1));
        calls.push((cache, play.0 + scrub.0));
    }
    for r in &rows {
        println!("{r}");
    }
    let best = calls.iter().map(|c| c.1).min().unwrap();
    let chosen = calls.iter().find(|c| c.0 == demux_core::table_at::PAGE_CACHE).unwrap().1;
    assert!(chosen <= best + best / 20, "the default cache ({}) costs {chosen} calls; the fewest {best}: {calls:?}", demux_core::table_at::PAGE_CACHE);
}

// ---- SR1486: TABLE-FIRST-PTS ----

/// `pts_range` / `first_pts` equal the min (and max pts + duration) over `track_samples` on every fixture, over bytes,
/// over a source, and paged; a paged open answers them with no read; an index open is refused by name.
#[test]
fn the_first_pts_and_the_range_equal_the_walk_over_the_table() {
    let _one = one();
    let mut n = 0;
    for (name, f) in fixtures() {
        let Ok(vec) = Demuxer::open(f.clone()) else { continue };
        let src = Src::new(f.clone(), 32 * 1024);
        let w = Demuxer::open_at(src.clone(), whole()).unwrap();
        let p = Demuxer::open_at(src.clone(), paged()).unwrap();
        for ti in 0..vec.tracks().len() {
            let lo = vec.track_samples(ti).map(|s| s.pts).min();
            let hi = vec.track_samples(ti).map(|s| s.pts.saturating_add(s.duration as i64)).max();
            let want = lo.zip(hi);
            assert_eq!(vec.pts_range(ti).unwrap(), want, "{name} {ti}: Vec");
            assert_eq!(vec.first_pts(ti).unwrap(), lo, "{name} {ti}: Vec");
            assert_eq!(w.pts_range(ti).unwrap(), want, "{name} {ti}: whole over a source");
            let c0 = src.calls();
            assert_eq!(p.pts_range(ti).unwrap(), want, "{name} {ti}: paged");
            assert_eq!(p.first_pts(ti).unwrap(), lo, "{name} {ti}: paged");
            assert_eq!(src.calls(), c0, "{name} {ti}: no read");
            n += 1;
        }
        assert_eq!(vec.first_pts(vec.tracks().len()).unwrap(), None, "{name}: no such track");
    }
    assert!(n >= 30, "{n} tracks compared");
    let frag = build::mp4_with(&[video(), audio()], &Mp4Options { fragment: 12, ..Default::default() }, &Mp4Extras { mfra: true, ..Default::default() });
    assert_eq!(Demuxer::open_indexed(frag).unwrap().first_pts(0), Err(Error::Unsupported(demux_core::table_at::WINDOW)));
}
