//! What an engine of its own costs, on the page's thread and on one of its own (measurement for AETHER-FRAME-REALM).
use aether::AetherEngine;
fn rss() -> f64 {
    let s = std::fs::read_to_string("/proc/self/statm").unwrap();
    s.split(' ').nth(1).unwrap().parse::<f64>().unwrap() * 4096.0 / 1048576.0
}
fn make(n: usize) -> AetherEngine {
    let mut e = AetherEngine::new();
    e.handle_event(aether::api::events::Event::Resize(300, 250));
    e.load_html(&format!("http://f{n}.test/"), "<!doctype html><style>body { font: 14px sans-serif }</style><body><p>An advertisement.</p><script>var a = 1; document.body.appendChild(document.createElement('b')).textContent = 'x'</script>", true);
    aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 100);
    e.relayout();
    e.tick();
    e.render_frame();
    e
}
#[test]
fn cost() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "bench-engine");
    let t = std::time::Instant::now();
    let first = make(0);
    eprintln!("BENCH first engine {:.1} ms, {:.1} MB", t.elapsed().as_secs_f64() * 1e3, rss());
    let (r0, mut times, mut keep) = (rss(), vec![], vec![first]);
    for n in 1..=10 {
        let t = std::time::Instant::now();
        keep.push(make(n));
        times.push(t.elapsed().as_secs_f64() * 1e3);
    }
    times.sort_by(f64::total_cmp);
    eprintln!("BENCH same thread: median {:.1} ms ({:.1} to {:.1}), {:.2} MB each", times[5], times[0], times[9], (rss() - r0) / 10.0);
    let r0 = rss();
    let (tx, rx) = std::sync::mpsc::channel();
    let (mut stop, mut times) = (vec![], vec![]);
    for n in 11..=20 {
        let (tx, (s, wait)) = (tx.clone(), std::sync::mpsc::channel::<()>());
        let t = std::time::Instant::now();
        std::thread::Builder::new().stack_size(16 << 20).spawn(move || {
            let _e = make(n);
            tx.send(()).unwrap();
            let _ = wait.recv();
        }).unwrap();
        rx.recv().unwrap();
        times.push(t.elapsed().as_secs_f64() * 1e3);
        stop.push(s);
    }
    times.sort_by(f64::total_cmp);
    eprintln!("BENCH own thread: median {:.1} ms ({:.1} to {:.1}), {:.2} MB each", times[5], times[0], times[9], (rss() - r0) / 10.0);
    // A realm in a page that has one, as frames get today.
    let frames: String = (0..10).map(|_| "<iframe srcdoc=\"<body><p>x</p>\"></iframe>").collect();
    let r0 = rss();
    let t = std::time::Instant::now();
    keep[0].load_html("http://f0.test/", &format!("<!doctype html>{frames}"), true);
    for _ in 0..4 { aether::event_loop::settle(keep[0].js_engine.as_mut().unwrap(), 100); keep[0].tick(); }
    keep[0].relayout();
    keep[0].render_frame();
    eprintln!("BENCH a page of ten frames as today: {:.1} ms, {:.2} MB", t.elapsed().as_secs_f64() * 1e3, rss() - r0);
}
