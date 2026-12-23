// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-REALM (LEDGER SR1743): a frame of another origin has an engine of its own on a thread of its own. What the
//! person sees is what the frame shows as a page; what the page and the frame can do to each other is what letters carry.

use aether::{frame_mail::MAX_ENGINES, frames, remote_frame, AetherEngine};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

const HEAD: &str = "<!doctype html><style>body { margin: 8px; font: 14px sans-serif }</style>";

fn attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;")
}

fn load(url: &str, body: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame-realm");
    aether::js::window::frames::own_engines(true);
    let mut e = AetherEngine::new();
    e.load_html(url, &format!("<!doctype html><title>page</title><style>body {{ margin: 0 }} iframe {{ display: block; border: 0 }}</style><script>var hit = []</script>{body}"), true);
    quiet(&mut e);
    e
}

fn page(body: &str) -> AetherEngine {
    load("http://framerealm.test/", body)
}

/// Runs the page as a shell does until neither it nor its frames have anything to do, then paints.
fn quiet(e: &mut AetherEngine) {
    let end = Instant::now() + Duration::from_secs(60);
    let mut still = 0;
    while still < 3 {
        assert!(Instant::now() < end, "never quiet");
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 5000);
        let moved = e.tick();
        e.render_frame();
        still = if moved || frames::busy() { 0 } else { still + 1 };
    }
}

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap_or_else(|err| format!("THROW {err}"))
}

/// What the page's console and its frames' say, but for the engine's own lines.
fn said() -> String {
    aether::js::console_lines().into_iter().map(|l| l.1).filter(|l| !l.starts_with("Aether")).collect::<Vec<_>>().join("|")
}

/// How often a frame was named as one that runs nothing.
fn refused() -> usize {
    aether::js::console_lines().iter().filter(|l| l.1.starts_with("Aether does not run the scripts of the frame")).count()
}

/// A site on a loopback port of its own: another origin. `{}` in a page is the address of the site.
fn serve(pages: Vec<(&'static str, String)>) -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let me = url.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let mut b = [0u8; 8192];
            let n = s.read(&mut b).unwrap_or(0);
            let head = String::from_utf8_lossy(&b[..n]).to_string();
            let path = head.split(' ').nth(1).unwrap_or("/").to_string();
            let body = match path.as_str() {
                "/cookies" => head.lines().find(|l| l.to_ascii_lowercase().starts_with("cookie:")).unwrap_or("none").to_string(),
                p => pages.iter().find(|x| x.0 == p).map(|x| x.1.replace("{}", &me)).unwrap_or_default(),
            };
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    url
}

fn pixel(e: &AetherEngine, x: usize, y: usize) -> [u8; 3] {
    e.surface()[(y * e.width as usize + x) * 4..][..3].try_into().unwrap()
}

/// The content alone and in a sandboxed frame of the same size, driven by a script of its own: the same picture to the byte.
#[test]
fn a_frame_shows_what_its_page_shows() {
    let mut bad = Vec::new();
    for (name, content) in [
        ("text", "<h1>Heading</h1><p>Some words that go on until the line is full, and then a good deal further than that, to the next.<ul><li>one<li>two</ul>"),
        ("made by script", "<div id=f></div><script>f.innerHTML = '<b>bold</b> ' + innerWidth + ' ' + (1 + 2)</script>"),
        ("controls", "<input id=f value=ab><textarea>cd</textarea><input type=checkbox id=c><select id=s><option>one<option>two</select><script>f.value = 'set'; c.checked = true; s.value = 'two'</script>"),
        ("canvas", "<canvas id=f width=90 height=40></canvas><script>var x = f.getContext('2d'); x.fillStyle = 'red'; x.fillRect(5, 5, 50, 20)</script>"),
        ("a timer", "<p id=f>before</p><script>setTimeout(() => { f.textContent = 'after'; f.style.color = 'green' }, 30)</script>"),
        ("a font size of the viewport", "<style>p { font-size: 5vw } @media (min-width: 700px) { p { color: blue } }</style><p>wide</p>"),
    ] {
        let doc = format!("{HEAD}{content}");
        let mut alone = AetherEngine::new();
        aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame-realm");
        alone.load_html("http://framerealm.test/", &doc, true);
        quiet(&mut alone);
        let alone = alone.surface().to_vec();
        let e = page(&format!("<style>iframe {{ width: 800px; height: 600px }}</style><iframe sandbox=allow-scripts srcdoc=\"{}\"></iframe>", attr(&doc)));
        let differ: Vec<usize> = alone.chunks(4).zip(e.surface().chunks(4)).enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| i).collect();
        if let Some(i) = differ.first() {
            bad.push(format!("{name}: {} pixels, first at ({}, {})", differ.len(), i % 800, i / 800));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// A frame of each kind that is of another origin, and the order of the loads: the frame's, the iframe's, the page's.
#[test]
fn the_page_waits_for_its_frames() {
    let doc = "<body style='margin:0;background:rgb(1, 2, 3)'><script>console.log('ran'); addEventListener('load', () => console.log('frame loaded'))</script></body>";
    let site = serve(vec![("/", doc.to_string())]);
    for (name, frame) in [
        ("sandboxed", format!("sandbox=allow-scripts srcdoc=\"{}\"", attr(doc))),
        ("data:", format!("src=\"data:text/html,{}\"", attr(doc))),
        ("another port", format!("src=\"{site}/\"")),
        ("of the page's origin in a sandbox", "sandbox=allow-scripts src=\"data:text/html,<body style='margin:0;background:rgb(1, 2, 3)'><script>console.log('ran|frame loaded')</script>\"".to_string()),
    ] {
        let e = page(&format!("<iframe id=i {frame} onload=\"console.log('iframe loaded')\"></iframe><script>addEventListener('load', () => console.log('page loaded'))</script>"));
        assert_eq!(said(), "ran|frame loaded|iframe loaded|page loaded", "{name}");
        assert_eq!((pixel(&e, 299, 149), refused()), ([3, 2, 1], 0), "{name}: painted");
        assert_eq!(e.frame_tree().len(), 2, "{name}");
    }
}

/// The frame's own size, told when the page is laid out and again when it changes.
#[test]
fn a_frame_is_as_large_as_its_box() {
    let mut e = page("<style>iframe { width: 400px; height: 100px; padding: 7px }</style><iframe id=i sandbox=allow-scripts srcdoc=\"<body style='margin:0;height:100vh;background:red'><script>var say = () => console.log(innerWidth + 'x' + innerHeight); say(); addEventListener('resize', say)</script>\"></iframe>");
    assert_eq!(said(), "400x100");
    assert_eq!((pixel(&e, 7, 7), pixel(&e, 406, 106), pixel(&e, 407, 50)), ([0, 0, 255], [0, 0, 255], [255, 255, 255]));
    eval(&mut e, "i.style.width = '200px'");
    quiet(&mut e);
    assert_eq!(said(), "400x100|200x100");
    assert_eq!((pixel(&e, 206, 50), pixel(&e, 207, 50)), ([0, 0, 255], [255, 255, 255]));
}

fn engines() -> usize {
    if frames::has_post() { frames::with_post(|p| p.hub.engines()) } else { 0 }
}

/// Waits until the page's frames have `n` engines.
fn await_engines(n: usize) {
    let end = Instant::now() + Duration::from_secs(20);
    while engines() != n {
        assert!(Instant::now() < end, "{} engines, not {n}", engines());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A frame that never ends holds up neither the page nor another frame, and stops when it is taken out.
#[test]
fn a_frame_that_loops_for_ever_stops_nobody() {
    let mut e = page("<iframe id=ok sandbox=allow-scripts srcdoc=\"<script>console.log('here')</script>\"></iframe><p id=p>0</p>");
    eval(&mut e, "var i = document.createElement('iframe'); i.sandbox = 'allow-scripts'; i.srcdoc = '<script>for (;;) { try { for (;;) {} } catch (x) {} }</' + 'script>'; document.body.append(i); setInterval(() => { p.textContent++ }, 1)");
    aether::event_loop::thaw_clock(); // `settle` leaves the page's clock standing
    e.tick();
    await_engines(2);
    let start = Instant::now();
    for _ in 0..50 {
        e.tick();
        e.render_frame();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    assert!(eval(&mut e, "p.textContent > 20").contains("true"), "the page's own timer runs");
    assert_eq!(said(), "here");
    eval(&mut e, "i.remove()");
    e.tick();
    await_engines(1);
    // A new page ends all of them.
    let hub = frames::with_post(|p| p.hub.clone());
    e.load_html("http://framerealm.test/2", "<p>x</p>", true);
    let end = Instant::now() + Duration::from_secs(20);
    while hub.engines() != 0 {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Eight have an engine. The others are painted, run nothing, and the console says why; a place that is free again is used.
#[test]
fn ten_frames_and_the_cap() {
    let f = attr("<body style='margin:0;background:rgb(1, 2, 3)'><script>console.log('ran')</script>");
    let mut e = page(&format!("<style>iframe {{ float: left; width: 100px; height: 100px }}</style>{}", format!("<iframe sandbox=allow-scripts srcdoc=\"{f}\"></iframe>").repeat(10)));
    assert_eq!((engines(), said().matches("ran").count(), refused()), (MAX_ENGINES, 8, 2));
    assert!(aether::js::console_lines().iter().any(|l| l.1.ends_with("the page's frames have all the engines a page may have.")));
    for i in 0..10 {
        assert_eq!(pixel(&e, 100 * (i % 8) + 99, 100 * (i / 8) + 99), [3, 2, 1], "frame {i}");
    }
    eval(&mut e, "document.querySelector('iframe').remove()");
    e.tick();
    await_engines(7);
    eval(&mut e, "var n = document.createElement('iframe'); n.sandbox = 'allow-scripts'; n.srcdoc = \"<script>console.log('late')</\" + 'script>'; document.body.append(n)");
    quiet(&mut e);
    assert!(said().ends_with("late"), "{}", said());
    assert_eq!(engines(), MAX_ENGINES);
}

/// No thread, a panic at the start, a panic later: the page lives, and the frame is there and runs nothing.
#[test]
fn an_engine_that_fails_leaves_the_page_alone() {
    let f = attr("<body style='margin:0;background:rgb(1, 2, 3)'><script>console.log('ran')</script><p>text</p>");
    for kind in 1..=3 {
        remote_frame::fault_next(kind);
        let mut e = page(&format!("<iframe id=i sandbox=allow-scripts srcdoc=\"{f}\"></iframe>"));
        await_engines(0);
        quiet(&mut e);
        assert_eq!(said(), if kind == 3 { "ran" } else { "" }, "{kind}");
        assert_eq!((refused(), pixel(&e, 299, 149)), (1, [3, 2, 1]), "{kind}");
        assert_eq!(eval(&mut e, "1 + 1"), "2", "{kind}");
        // The next document of the frame gets an engine again.
        eval(&mut e, "i.srcdoc = \"<script>console.log('again')</\" + 'script>'");
        quiet(&mut e);
        assert!(said().ends_with("again"), "{kind}: {}", said());
    }
}

/// A frame of the page's origin, then of another, then of the page's, then gone: each document ends with its step.
#[test]
fn there_and_back() {
    let site = serve(vec![("/", "<script>console.log('other'); setInterval(() => console.log('other ticks'), 20)</script>".into())]);
    let mut e = page("<iframe id=i srcdoc=\"<script>parent.hit.push('mine'); onunload = () => parent.hit.push('unload')</script>\"></iframe>");
    assert_eq!((eval(&mut e, "hit.join() + !!i.contentDocument").as_str(), engines()), ("minetrue", 0));
    eval(&mut e, &format!("i.removeAttribute('srcdoc'); i.src = '{site}/'"));
    let end = Instant::now() + Duration::from_secs(20);
    while !said().contains("ticks") {
        assert!(Instant::now() < end, "{}", said());
        e.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!((eval(&mut e, "hit.join() + i.contentDocument").as_str(), engines()), ("mine,unloadnull", 1));
    eval(&mut e, "i.srcdoc = \"<script>parent.hit.push('mine again')</\" + 'script>'");
    quiet(&mut e);
    await_engines(0);
    let was = said();
    std::thread::sleep(Duration::from_millis(60));
    quiet(&mut e);
    assert_eq!((said(), eval(&mut e, "hit.join() + !!i.contentDocument")), (was, "mine,unload,mine againtrue".into()));
}

/// Frames of three origins, one in the other. Each is in an engine of its own, and one more inside of the outer one's origin is
/// in that one's. All count for the page.
#[test]
fn a_frame_in_a_frame_of_a_third_origin() {
    let inner = serve(vec![("/", "<body style='margin:0;background:rgb(1, 2, 3)'><script>console.log('inner ' + location.port.length)</script>".into())]);
    let outer = serve(vec![
        ("/", format!("<body style=margin:0><iframe style='display:block;border:0;width:300px;height:100px' src=\"{inner}/\"></iframe><iframe src=\"/same\"></iframe><script>console.log('outer')</script>")),
        ("/same", "<script>parent.console.log('same ' + (parent.document === top.document))</script>".into()),
    ]);
    let mut e = page(&format!("<iframe src=\"{outer}/\"></iframe>"));
    let mut lines: Vec<_> = said().split('|').map(String::from).collect();
    lines.sort();
    assert_eq!((lines.join("|").as_str(), engines()), ("inner 5|outer|same true", 2));
    assert_eq!((pixel(&e, 299, 99), pixel(&e, 299, 101)), ([3, 2, 1], [255, 255, 255]));
    eval(&mut e, "document.querySelector('iframe').remove()");
    e.tick();
    await_engines(0);
}

/// A frame runs its requests, its cookies and its storage as the site it is of, and a sandboxed one as nobody.
#[test]
fn a_frame_is_who_it_is() {
    let look = "<script>var o = [origin, self.isSecureContext];\
        function t(n, f) { try { o.push(n + ' ' + f()) } catch (e) { o.push(n + ' ' + e.name) } }\
        t('cookie', () => (document.cookie = 'k=frame; SameSite=None; Secure', document.cookie));\
        t('storage', () => (localStorage.setItem('k', 'frame'), localStorage.length));\
        t('session', () => sessionStorage.length);\
        t('base', () => document.baseURI);\
        t('blob', () => URL.createObjectURL(new Blob(['x'])).slice(0, 10));\
        console.log(o.join('; '))</script>";
    let site = serve(vec![("/", look.to_string())]);
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame-realm");
    let mut e = page(&format!("<script>localStorage.setItem('k', 'page'); document.cookie = 'p=page'</script><iframe id=i src=\"{site}/\"></iframe>"));
    let told = said();
    assert!(told.starts_with(&format!("{site}; true; cookie k=frame; storage 1; session 0; ")) && told.contains(&format!("base {site}/; blob blob:http:")), "{told}");
    assert!(!told.contains("page"), "{told}");
    assert_eq!(eval(&mut e, "localStorage.getItem('k') + document.cookie"), "pagep=page");
    // The same site as a page of its own does not find what it kept as a frame.
    let mut own = load(&format!("{site}/"), "");
    assert_eq!(eval(&mut own, "String(localStorage.getItem('k'))"), "null");
    for frame in [format!("sandbox=allow-scripts src=\"{site}/\""), format!("sandbox=allow-scripts srcdoc=\"{}\"", attr(look))] {
        page(&format!("<iframe {frame}></iframe>"));
        let told = said();
        assert!(told.starts_with("null; true; cookie SecurityError; storage SecurityError; session SecurityError; base http://") && told.ends_with("blob blob:null/"), "{told}");
    }
}

/// `iframe.sandbox` is the attribute: set by script before the frame is there, the frame is sandboxed.
#[test]
fn script_sandboxes_a_frame() {
    let mut e = page("<iframe id=a sandbox='allow-scripts  allow-forms'></iframe>");
    let r = eval(
        &mut e,
        "var i = document.createElement('iframe'), s = i.sandbox; i.sandbox = 'allow-forms';\
         var out = [i.getAttribute('sandbox'), s === i.sandbox, s.length, a.sandbox.contains('allow-scripts'), a.sandbox.length];\
         i.sandbox.add('allow-scripts'); i.srcdoc = '<script>console.log(origin)</' + 'script>'; document.body.append(i); out.push(i.getAttribute('sandbox')); out.join()",
    );
    assert_eq!(r, "allow-forms,true,1,true,2,allow-forms allow-scripts");
    quiet(&mut e);
    assert_eq!((said().as_str(), eval(&mut e, "String(i.contentDocument)").as_str()), ("null", "null"));
}
