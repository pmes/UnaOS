#[path = "/home/user/exec/hevcaccept/unaos/libs/media/hevc_core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
use common::*;
use std::time::Instant;
fn rss() -> u64 { std::fs::read_to_string("/proc/self/status").unwrap().lines().find(|l| l.starts_with("VmHWM")).unwrap().split_whitespace().nth(1).unwrap().parse::<u64>().unwrap() / 1024 }
/// n IDR pictures of 8x8, one intra block each, in one sample (4-byte lengths).
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let n: usize = a[2].parse().unwrap();
    let cfg = SpsCfg { width: 8, height: 8, log2_ctb: 4, log2_max_tb: 3, chroma_format_idc: 0, ..Default::default() };
    let mut e = CabacEnc::new(idr_slice_header(false, false, false, true), 0, 26);
    e.part_mode_2nx2n(); e.prev_intra(true); e.mpm_idx(1); e.cbf_luma(0, false);
    let pic = nal(19, &e.finish().out);
    let mut s = Vec::new();
    let mut put = |u: &[u8]| { let u = hevc_core::nal::annexb_units(u)[0]; s.extend((u.len() as u32).to_be_bytes()); s.extend(u); };
    put(&vps(false)); put(&sps(&cfg)); put(&pps(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() }));
    for _ in 0..n { put(&pic); }
    let before = rss();
    let t = Instant::now();
    // Stria's share for one packet of a 1080p film: 16 pictures' work
    let (r, held, k) = if a[1] == "tip" {
        let b = hevc_core::Budget::for_host_of(2 << 30).with_work(16 * hevc_core::picture_work(1920, 1088));
        let mut d = hevc_core::Decoder::new(b);
        let r = d.decode_sample(&s).err().map(|e| e.to_string());
        d.flush();
        (r, d.held_bytes(), d.take_frames().len())
    } else {
        let mut d = old::Decoder::new(old::Budget::for_host());
        let r = d.decode_sample(&s).err().map(|e| e.to_string());
        d.flush();
        (r, 0, d.take_frames().len())
    };
    println!("{} {n} pictures, {} bytes: {:?}, {k} frames, counted {held} B, resident +{} MB, {r:?}", a[1], s.len(), t.elapsed(), rss() - before);
}
