#[path = "/home/user/exec/thumbmore/unaos/libs/media/pixel_core/tests/common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;
use std::time::{Duration, Instant};
use jpeg_synth::*;
use matrix::thumbs::{Config, ThumbService};
use usage_core::card::*;
fn main() {
    let d = std::env::temp_dir().join("one-maker"); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap();
    let a = |p: &str| Ask { path: p.into(), kind: kind_of(p).unwrap(), max_w: 96, max_h: 72, max_bytes: 4096, max_lines: 8 };
    let base = write(&Spec::new(4000, 3000, S420, photo));
    let mut s = Spec::new(4000, 3000, S420, photo); s.progressive = true; let prog = write(&s);
    println!("baseline {} KB, progressive {} KB", base.len()/1000, prog.len()/1000);
    for (what, bytes) in [("baseline 12 MP", &base), ("progressive 12 MP", &prog)] {
        std::fs::write(d.join("a.jpg"), bytes).unwrap();
        let svc = ThumbService::new(Config { workers: 1, ..Config::default() });
        let mut c = svc.client(d.clone());
        let t = Instant::now(); c.pass();
        while c.preview(&a("a.jpg")) == Preview::Pending { std::thread::sleep(Duration::from_millis(1)); c.pass(); }
        let whole = t.elapsed();
        println!("{what}: made in {:.0} ms", whole.as_secs_f64()*1e3);
        for part in [10, 30, 50, 70, 90] {
            let name = format!("p{part}.jpg"); std::fs::write(d.join(&name), bytes).unwrap();
            c.pass(); c.preview(&a(&name));
            let n = svc.started().len();
            while svc.started().iter().filter(|p| p.ends_with(&name)).count() == 0 { std::thread::sleep(Duration::from_micros(200)); }
            let _ = n;
            std::thread::sleep(whole * part / 100);
            let t = Instant::now(); c.pass(); c.pass();
            while !svc.idle() { std::thread::sleep(Duration::from_micros(200)); }
            println!("  stopped at {part}%: idle {:.1} ms after", t.elapsed().as_secs_f64()*1e3);
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}
