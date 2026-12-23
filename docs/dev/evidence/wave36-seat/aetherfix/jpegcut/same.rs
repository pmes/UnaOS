#[path = "../jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;
use jpeg_synth::*;
use std::collections::BTreeMap;
type Tally = BTreeMap<String, u32>;
fn says(d: &[u8], _key: &str, what: &str, progressive: bool, t: &mut Tally) {
    for at in [(0, 0), (30, 30), (60, 60), (1, 1)] {
        macro_rules! ask { ($c:ident) => {{ let l = $c::jpeg::ScaleLimits { max_coef_bytes: 1 << 24, max_out_pixels: 1 << 20 };
            (if at == (0, 0) { $c::jpeg::decode(d) } else { $c::jpeg::decode_scaled(d, at, l).map(|s| s.image) }).map(|i| (i.width, i.height, i.rgba)).map_err(|e| format!("{e:?}")) }} }
        let (o, n) = (ask!(pixel_core), ask!(pixel_new));
        let kind = match (&o, &n) { _ if o == n => "the same".into(), (Ok(_), Ok(_)) => "another picture".into(), (Ok(_), Err(e)) => format!("a picture -> {e}"), (Err(e), Ok(_)) => format!("{e} -> A PICTURE"), (Err(a), Err(b)) => format!("{a} -> {b}") };
        let ff = if kind != "the same" { if d.last() == Some(&0xFF) { ", ends in FF" } else { ", does not end in FF" } } else { "" };
        *t.entry(format!("{} {what}: {kind}{ff}", if progressive { "progressive" } else { "baseline" })).or_default() += 1;
    }
}
fn main() {
    let mut tally = Tally::new();
    let mut s = 0x1616_5EEDu64;
    let mut rnd = |n: usize| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 20) as usize % n
    };
    let (mut whole, mut bad) = (0, 0);
    for (name, smp) in [("420", S420), ("422", S422), ("440", S440), ("444", S444), ("grey", GREY), ("cmyk", CMYK)] {
        for (kind, w, h, progressive, restart, quality) in [("base", 192, 128, false, 0, 85), ("odd", 157, 131, false, 0, 97), ("rst", 133, 90, false, 3, 60), ("prog", 141, 99, true, 0, 85), ("fine", 96, 64, false, 5, 100)] {
            let key = format!("{name}-{kind}");
            let adobe = (name == "cmyk").then_some(2);
            let d = write(&Spec { progressive, restart, quality, adobe, orientation: Some(6), ..Spec::new(w, h, smp, photo) });
            
            says(&d, &key, "whole", progressive, &mut tally);
            whole += 1;
            for k in 0..60 {
                let mut m = d.clone();
                if k % 3 == 0 {
                    m.truncate(rnd(d.len()));
                } else {
                    for _ in 0..1 + rnd(4) {
                        let i = if k % 3 == 1 { d.len() / 3 + rnd(d.len() * 2 / 3) } else { rnd(d.len()) };
                        m[i] ^= 1 << rnd(8);
                    }
                }
                says(&m, &key, if k % 3 == 0 { "cut" } else { "flipped" }, progressive, &mut tally);
                bad += 1;
            }
            // Ending inside its last scan's last bytes, with no EOI: where the refill decides the verdict.
            for cut in 0..14 {
                says(&d[..d.len() - cut], &key, "last bytes", progressive, &mut tally);
                bad += 1;
            }

        }
    }
    println!("{whole} files, {bad} copies");
    for (k, n) in tally { println!("{n:>6}  {k}"); }
}
