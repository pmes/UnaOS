//! pj <file.jpg>...: a file cut at n/40 of its bytes, how much of the whole picture it shows.
use std::fmt::Write;
fn eoi(b: &[u8]) -> Vec<u8> { [b, &[0xFF, 0xD9]].concat() }
fn pct(a: Option<Vec<u8>>, w: &[u8]) -> String {
    a.map_or("-".into(), |a| { let n = w.len() / 4; let s = a.chunks(4).zip(w.chunks(4)).filter(|(a, b)| a.iter().zip(*b).all(|(x, y)| x.abs_diff(*y) < 6)).count(); format!("{}", s * 100 / n) })
}
fn mean(a: &Option<Vec<u8>>, w: &[u8]) -> String {
    a.as_ref().map_or("-".into(), |a| format!("{:.1}", a.iter().zip(w).map(|(x, y)| x.abs_diff(*y) as u64).sum::<u64>() as f64 / (w.len() * 3 / 4) as f64))
}
fn main() {
    let dump = std::env::var("DUMP").ok();
    for p in std::env::args().skip(1) {
        let b = std::fs::read(&p).unwrap();
        let whole = pixel_core::decode(&b).unwrap().rgba;
        assert_eq!(whole, pixel_new::decode(&b).unwrap().rgba);
        println!("{p} {} bytes", b.len());
        let (mut bad_old, mut bad_new) = (0, 0);
        for n in (64..b.len()).step_by((b.len() / 997).max(1)) {
            bad_old += pixel_core::decode(&eoi(&b[..n])).is_err() as u32;
            bad_new += pixel_new::decode(&eoi(&b[..n])).is_err() as u32;
        }
        println!("  of about a thousand cuts refused: now {bad_old}, new {bad_new}");
        let step = if b.len() < 6000 { 1 } else { (b.len() / 997).max(1) };
        let (mut all, mut stay, mut opened, mut shut, mut ff, mut yes) = (0, 0, 0, 0, 0, Vec::new());
        for n in (0..b.len()).step_by(step) {
            let (o, w) = (pixel_core::decode(&b[..n]).is_ok(), pixel_new::decode(&b[..n]).is_ok());
            all += 1;
            match (o, w) {
                (false, false) => stay += 1,
                (false, true) => opened += 1,
                (true, false) => { shut += 1; ff += (b[n - 1] == 0xFF) as u32 }
                (true, true) => yes.push(n),
            }
        }
        println!("  no end marker, every {step}: {all} cuts, refused both {stay}, refused->accepted {opened}, accepted->refused {shut} ({ff} after FF), accepted both {} {:?}", yes.len(), &yes[..yes.len().min(24)]);
        for t in 1..10 {
            let c = &b[..b.len() * t / 10];
            let old = pixel_core::decode(&eoi(c)).ok().map(|i| i.rgba);
            let new = pixel_new::decode(&eoi(c)).ok().map(|i| i.rgba);
            let im = image::load_from_memory_with_format(c, image::ImageFormat::Jpeg).ok().map(|i| i.to_rgba8().into_raw());
            let mut l = String::new();
            write!(l, "  {t}/10  now {:>3} ({:>5})  new {:>3} ({:>5})  image {:>3} ({:>5})", pct(old.clone(), &whole), mean(&old, &whole), pct(new.clone(), &whole), mean(&new, &whole), pct(im.clone(), &whole), mean(&im, &whole)).unwrap();
            println!("{l}");
            if let Some(d) = &dump { let s = std::path::Path::new(&p).file_stem().unwrap().to_str().unwrap(); std::fs::write(format!("{d}/{s}.{t}.jpg"), c).unwrap(); if let Some(x) = &new { std::fs::write(format!("{d}/{s}.{t}.new.rgba"), x).unwrap(); } if let Some(x) = &old { std::fs::write(format!("{d}/{s}.{t}.old.rgba"), x).unwrap(); } }
        }
    }
}
