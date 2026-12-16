// DEMUX-READ-SPANS design probe: the 2-hour shape (180,000 avc1 frames at 25 fps, an IDR every 25; 337,500 AAC units;
// payloads 1-3 B, as reader.md's probe) in each container, and the structure a spans open must read: top-level boxes /
// Segment children by kind (count, bytes), the biggest one, and the index. Payload bytes do not change any of these
// sizes except the mdat's / Clusters' (co64 is forced on, as an 8 Mb/s file would need).
use demux_core::build::{self, MediaTrack, Mp4Extras, Mp4Options, MkvOptions};

fn tracks(v: usize) -> Vec<MediaTrack> {
    let tb = demux_core::Timebase { num: 1, den: 25 };
    let units = (0..v).map(|k| (k % 25 == 0, vec![k as u8; 1 + k % 3], k as i64, k as i64));
    let video = build::coded_video_track(build::coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x64, 0, 0x28], 1920, 1080, tb), tb, units);
    let na = v * 1920 / 1024;
    let audio = MediaTrack { spec: build::mp4a_spec(2, 48_000, 2, &[0x11, 0x90], 3, 128_000), samples: (0..na).map(|a| build::mp4a_sample(a as u64, vec![a as u8; 1 + a % 3])).collect() };
    vec![video, audio]
}

fn mp4_top(name: &str, f: &[u8]) {
    let mut kinds: Vec<([u8; 4], u64, u64, u64)> = Vec::new(); // kind, count, bytes, biggest
    let mut p = 0usize;
    let mut n = 0;
    while p + 8 <= f.len() {
        let s32 = u32::from_be_bytes(f[p..p + 4].try_into().unwrap()) as u64;
        let kind: [u8; 4] = f[p + 4..p + 8].try_into().unwrap();
        let size = if s32 == 1 { u64::from_be_bytes(f[p + 8..p + 16].try_into().unwrap()) } else { s32 };
        match kinds.iter_mut().find(|k| k.0 == kind) {
            Some(k) => {
                k.1 += 1;
                k.2 += size;
                k.3 = k.3.max(size);
            }
            None => kinds.push((kind, 1, size, size)),
        }
        p += size as usize;
        n += 1;
    }
    println!("{name}: file {} B, {n} top-level boxes", f.len());
    for (k, c, b, m) in kinds {
        println!("  {} x{c} bytes={b} biggest={m}", String::from_utf8_lossy(&k));
    }
}

fn vint(f: &[u8], p: usize) -> (u64, usize) {
    let len = f[p].leading_zeros() as usize + 1;
    let mut v = (f[p] as u64) & (0xFF >> len);
    for i in 1..len {
        v = (v << 8) | f[p + i] as u64;
    }
    (v, len)
}
fn id(f: &[u8], p: usize) -> (u32, usize) {
    let len = f[p].leading_zeros() as usize + 1;
    let mut v = 0u32;
    for i in 0..len {
        v = (v << 8) | f[p + i] as u32;
    }
    (v, len)
}

fn mkv_top(name: &str, f: &[u8]) {
    let (_, il) = id(f, 0);
    let (hs, sl) = vint(f, il);
    let mut p = il + sl + hs as usize;
    let (_, il) = id(f, p);
    let (_, sl) = vint(f, p + il);
    p += il + sl;
    let mut kinds: Vec<(u32, u64, u64, u64, u64)> = Vec::new(); // id, count, bytes, biggest, children (blocks)
    while p < f.len() {
        let (eid, il) = id(f, p);
        let (sz, sl) = vint(f, p + il);
        let total = (il + sl) as u64 + sz;
        let mut kids = 0u64;
        if eid == 0x1F43_B675 {
            let mut q = p + il + sl;
            let end = q + sz as usize;
            while q < end {
                let (_, a) = id(f, q);
                let (s, b) = vint(f, q + a);
                q += a + b + s as usize;
                kids += 1;
            }
        }
        match kinds.iter_mut().find(|k| k.0 == eid) {
            Some(k) => {
                k.1 += 1;
                k.2 += total;
                k.3 = k.3.max(total);
                k.4 += kids;
            }
            None => kinds.push((eid, 1, total, total, kids)),
        }
        p += total as usize;
    }
    println!("{name}: file {} B", f.len());
    for (k, c, b, m, kids) in kinds {
        println!("  0x{k:X} x{c} bytes={b} biggest={m} children={kids}");
    }
}

fn main() {
    let t = tracks(180_000);
    let co = Mp4Options { co64: true, ..Default::default() };
    mp4_top("mp4 progressive (co64)", &build::mp4(&t, &co));
    let fr = Mp4Options { co64: true, fragment: 25, ..Default::default() };
    mp4_top("mp4 fragmented 1 s + sidx", &build::mp4_with(&t, &fr, &Mp4Extras { sidx: true, ..Default::default() }));
    mp4_top("mp4 fragmented 1 s + mfra", &build::mp4_with(&t, &fr, &Mp4Extras { mfra: true, ..Default::default() }));
    let k = MkvOptions { cluster_blocks: 72, ..Default::default() };
    mkv_top("webm, ~1 s Clusters, no Cues", &build::mkv(&t, &k));
    mkv_top("webm, ~1 s Clusters, Cues", &build::mkv(&t, &MkvOptions { cues: true, ..k }));
}
