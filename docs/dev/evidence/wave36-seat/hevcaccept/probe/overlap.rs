#[path = "/home/user/exec/hevcaccept/unaos/libs/media/hevc_core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
use common::*;
use hevc_core::{Budget, Decoder, tables::*};
/// 32x32, three pcm blocks of 16x16 (value 200), then at (16,16) one copied block; two prediction units if two.
fn stream(mvs: &[[i32; 2]], res: bool) -> Vec<u8> {
    let cfg = SpsCfg { width: 32, height: 32, log2_ctb: 4, log2_max_tb: 4, pcm: Some((8, 8, 3, 4, true)), ..Default::default() };
    let scc = SpsScc { curr_pic_ref: true, mv_res_idc: 1, ..Default::default() };
    let mut s = vps(false);
    s.extend(nal(33, &sps_rbsp_scc(&cfg, &InterSps { max_dec_pic_buffering_minus1: 1, ..Default::default() }, Some(&scc))));
    s.extend(nal(34, &pps_rbsp_scc(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() }, &PpsInter::default(), &PpsRext::default(), Some(&PpsScc { curr_pic_ref: true, ..Default::default() }))));
    let sl = SliceCfg { nal_type: 19, slice_type: 1, five_minus_max_num_merge_cand: 4, deblocking_disabled: true, ..Default::default() };
    let mut e = CabacEnc::new(slice_header_scc(&sl, &SliceScc::default()), 1, 26);
    for _ in 0..3 {
        e.split_cu(0, false);
        e.cu_skip(0, false);
        e.decision(PRED_MODE, 1);
        e.pcm_samples_fmt(4, 8, 8, &[200; 256], &[90; 64], &[90; 64], (2, 2));
        e.terminate(0);
    }
    e.split_cu(0, false);
    e.cu_skip(0, false);
    e.pred_inter();
    if mvs.len() == 1 { e.part_mode_2nx2n(); } else { e.decision(PART_MODE, 0); e.decision(PART_MODE + 1, 1); }
    let _ = res;
    for v in mvs { e.merge_flag(false); e.mvd(*v); e.mvp_flag(0); }
    e.rqt_root_cbf(false);
    s.extend(nal(19, &e.finish().out));
    s
}
fn show(name: &str, s: &[u8]) {
    let mut d = Decoder::new(Budget::for_host_of(64 << 20));
    match d.decode_annexb(s) {
        Err(e) => println!("{name}: {e}"),
        Ok(()) => { d.flush(); let f = d.take_frames(); println!("{name}: ACCEPTED, luma rows 28..32 from x 16:"); for y in 28..32 { println!("   {:?}", &f[0].planes[0][y * 32 + 16..y * 32 + 32]); } }
    }
}
fn main() {
    show("control (-16,-16)", &stream(&[[-16, -16]], false));
    show("own block whole (0,0)", &stream(&[[0, 0]], false));
    show("own block by 1 sample (-15,-15)", &stream(&[[-15, -15]], false));
    show("own first 4x4 (-12,-12)", &stream(&[[-12, -12]], false));
    show("(-11,-12), past the first 4x4", &stream(&[[-11, -12]], false));
    // the second vector is coded against the first block's as predictor: (0,16-8)=> sum -8
    show("second block from the first block of its own coding unit (0,-16) then (0,-8)", &stream(&[[0, -16], [0, 8]], false));
}
