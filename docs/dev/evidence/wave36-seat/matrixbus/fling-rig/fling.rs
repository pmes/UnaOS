use std::time::Duration;
use bandy::SMessage;
use matrix::face::FinderFace;
use text_host::line::*;
use usage_core::model::Config;
fn cpu() -> f64 { let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime); t.tv_sec as f64*1e3 + t.tv_nsec as f64/1e6 }
fn stat() -> (u64, u64) { let s = std::fs::read_to_string("/proc/thread-self/stat").unwrap(); let f: Vec<&str> = s.rsplit(')').next().unwrap().split_whitespace().collect(); (f[7].parse().unwrap(), f[12].parse().unwrap()) }
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (long, kind) = (a[2] == "long", a[2].clone());
    let name = |i: usize| if kind == "cjk" { format!("{i:04}夏休みの海辺の写真その一二三四五六七八九十{i:04}.jpg") } else if kind == "ends" { format!("{i:04} holiday at the lake house, edited copy {i:04}.jpg") } else if long { format!("Holiday at the lake house {i:04} (edited copy).jpg") } else { format!("IMG_{i:04}.jpg") };
    let st = TextStyle::new(&["Inter","sans"], 11.0);
    if a[1] == "parts" {
        st.shape("warm");
        println!("primary {:?}", st.primary().map(|f| f.family.clone()));
        let ns: Vec<String> = (0..1000).map(name).collect();
        let t = |what: &str, f: &mut dyn FnMut(&str)| { let c = cpu(); ns.iter().for_each(|n| f(n)); println!("{what}: {:.4} ms a name", (cpu()-c)/1000.0) };
        t("metrics", &mut |_| { std::hint::black_box(st.metrics()); });
        t("run_faces", &mut |n| { std::hint::black_box(st.run_faces(n)); });
        let faces = st.run_faces("a"); let fonts: Vec<_> = faces.iter().map(|f| &f.font).collect();
        t("shape_fallback", &mut |n| { std::hint::black_box(font_core::shape::shape_fallback(&fonts, n, &font_core::shape::ShapeOptions{kerning:true,ligatures:true}, font_core::bidi::Direction::Auto)); });
        t("shape whole", &mut |n| { std::hint::black_box(st.shape(n)); });
        let mut px = vec![255u8; 200*20*4];
        let lines: Vec<Line> = ns.iter().map(|n| st.shape(n)).collect();
        for _ in 0..2 { let c = cpu(); for l in &lines { l.paint(&mut px, 200, 20, 800, PixelOrder::Rgba, 3.3, 13.0, [0,0,0,255], (0,200)); } println!("paint: {:.4} ms a line", (cpu()-c)/1000.0); }
        return;
    }
    let d = std::path::PathBuf::from(&a[3]).join(&a[2]);
    if !d.exists() { std::fs::create_dir_all(&d).unwrap(); for i in 0..5000 { std::fs::write(d.join(name(i)), b"x").unwrap(); } }
    let size = if a.len() > 4 { (900, 600) } else { (1920, 1000) };
    let mut f = FinderFace::open(d, Config { now: 2_000_000_000, old_days: None, old_min_blocks: 0, whole_volume: false }, size.0, size.1).unwrap();
    f.on(&SMessage::BrowserKey("g".into()));
    let mut open = vec![]; for _ in 0..3 { f.on(&SMessage::SurfaceResend { url: matrix::face::SURFACE.into() }); let c = cpu(); f.frame(); open.push(format!("{:.1}", cpu()-c)); }
    let mut v = vec![]; let mut lag = 0;
    let (cols, rows) = if size.0 == 900 { (8, 5) } else { (17, 9) }; let steps = 5000/cols/rows;
    for i in 0..steps { f.on(&SMessage::BrowserScroll(0.0, rows as f64*112.0, 0)); let (c, m) = (cpu(), stat().0); if f.frame().is_some() { v.push(cpu()-c); } if false { println!("  frame {i}: {:.1} ms, {} pages touched for the first time", v[v.len()-1], stat().0 - m); }  std::thread::sleep(Duration::from_millis(1)); }
    f.on(&SMessage::BrowserScroll(0.0, -2016.0, 0)); while f.frame().is_some() { lag += 1; if lag > 200 { break; } }
    println!("frames until every name is there after a jump: {lag}");
    if std::env::var("ALL").is_ok() { println!("{}", v.iter().map(|m| format!("{m:.1}")).collect::<Vec<_>>().join(" ")); }
    println!("opening: {}", open.join(" "));
    v.sort_by(f64::total_cmp);
    println!("{} frames of all-new names: middle {:.1} longest {:.1} ms, {} over 16", v.len(), v[v.len()/2], v[v.len()-1], v.iter().filter(|m| **m>16.0).count());
}
