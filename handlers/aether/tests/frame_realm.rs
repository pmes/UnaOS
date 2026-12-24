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
    let mut e = AetherEngine::new();
    e.load_html(url, &format!("<!doctype html><title>page</title><style>body {{ margin: 0 }} iframe {{ display: block; border: 0 }}</style><script>var hit = []</script>{body}"), true);
    quiet(&mut e);
    e
}

fn page(body: &str) -> AetherEngine {
    load("http://framerealm.localhost/", body)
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
        alone.load_html("http://framerealm.localhost/", &doc, true);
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
    e.load_html("http://framerealm.localhost/2", "<p>x</p>", true);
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
        ("/same", "<script>parent.console.log('same ' + (parent.document === frameElement.ownerDocument))</script>".into()),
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

/// Messages go both ways and between frames, with who sent them, and are read by the one they are for.
#[test]
fn messages_go_both_ways() {
    let site = serve(vec![(
        "/",
        "<script>addEventListener('message', e => {\
            if (e.data.port) { e.ports[0].postMessage([e.ports.length, 'over the port']); e.ports[0].onmessage = m => e.ports[0].postMessage(m.data + '!'); return }\
            if (e.data.kind) { e.source.postMessage({ map: e.data.map, view: new Uint8Array(e.data.view.buffer), kind: Object.prototype.toString.call(e.data.map), own: e.data instanceof Object, from: e.origin, parent: e.source === parent }, e.origin); return }\
            e.source.postMessage('echo ' + e.data, '*')\
        }); parent.postMessage('loaded ' + (parent === top) + (parent === self) + frames.length + parent.length, '*')</script>"
            .into(),
    )]);
    let mut e = page(&format!(
        "<script>addEventListener('message', e => hit.push([typeof e.data === 'string' ? e.data : 'data', e.origin === '{site}', e.source === (window.i && i.contentWindow), e.ports.length].join()))</script><iframe id=i src=\"{site}/\"></iframe>"
    ));
    assert_eq!(eval(&mut e, "hit.join('|')"), "loaded truefalse01,true,true,0");
    eval(&mut e, "hit.length = 0; var w = i.contentWindow; w.postMessage('any', '*'); w.postMessage('wrong', 'http://elsewhere.test'); w.postMessage('mine', '/'); w.postMessage('right', i.src)");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "hit.join('|')"), "echo any,true,true,0|echo right,true,true,0");
    eval(&mut e, "hit.length = 0; var got; onmessage = e => { got = e.data }; w.postMessage({ kind: 1, map: new Map([[1, { a: [undefined, 2n] }]]), view: new Uint16Array([258]) }, '*')");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "[got.kind, got.own, got.from, got.parent, got.map.get(1).a[1] === 2n, got.map instanceof Map, got.view.join()].join()"), "[object Map],true,http://framerealm.localhost,true,true,true,2,1");
    // A port goes along, and works both ways after.
    eval(&mut e, "hit.length = 0; onmessage = null; var c = new MessageChannel(); c.port1.onmessage = m => { hit.push('port ' + m.data); if (hit.length === 1) c.port1.postMessage('back') }; w.postMessage({ port: 1 }, '*', [c.port2])");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "hit.join('|')"), "port 1,over the port|port back!");
    assert_eq!(eval(&mut e, "try { w.postMessage(() => 1, '*') } catch (x) { x.name }"), "DataCloneError");
    assert_eq!(eval(&mut e, "try { w.postMessage(1, 'no origin') } catch (x) { x.name }"), "SyntaxError");
}

/// Two frames of different origins speak to each other through the tree, and the page's own frame to them.
#[test]
fn frames_speak_to_each_other() {
    let talk = |name: &str| attr(&format!("<script>var log = []; addEventListener('message', e => {{ if (e.data === 'say') top.postMessage('{name}:' + log.sort().join(), '*'); else log.push(e.data + (e.source === e.source.window) + (e.source === top)) }})</script>"));
    let mut e = page(&format!(
        "<script>onmessage = e => hit.push(e.data)</script><iframe sandbox=allow-scripts srcdoc=\"{}\"></iframe><iframe sandbox=allow-scripts srcdoc=\"{}\"></iframe><iframe srcdoc=\"<script>parent.frames[0].postMessage('from the page\\'s frame', '*')</script>\"></iframe>",
        talk("a").replace("</script>", "; onload = () => setTimeout(() => parent.frames[1].postMessage(&quot;from a&quot;, &quot;*&quot;), 0)</script>"),
        talk("b")
    ));
    eval(&mut e, "frames[0].postMessage('say', '*'); frames[1].postMessage('say', '*')");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "hit.sort().join('|')"), "a:from the page's frametruefalse|b:from atruefalse");
}

/// What a page may see of a frame of another origin, and the frame of the page: thirteen names, and nothing by any other.
#[test]
fn a_window_of_another_origin_shows_little() {
    let probe = "function look(w) { var o = [];\
        for (var k of ['window', 'self', 'frames', 'location', 'closed', 'length', 'top', 'opener', 'parent', 'postMessage', 'close', 'focus', 'blur']) o.push(typeof w[k]);\
        for (var f of [() => w.document, () => w.secret, () => w.localStorage, () => w.fetch, () => w.location.href, () => w.location.hash = 'x', () => w.secret = 1, () => Object.getOwnPropertyDescriptor(w, 'document'),\
            () => Object.defineProperty(w, 'x', { value: 1 }), () => delete w.x, () => w.eval, () => w.name, () => w.constructor])\
            try { f(); o.push('OPEN ' + f) } catch (x) { o.push(x.name === 'SecurityError' ? '' : x.name) }\
        var t = g => { try { return String(g()) } catch (x) { return x.name } };\
        o.push(w.then === undefined, Object.getPrototypeOf(w) === null, Object.keys(w).join(), t(() => 'document' in w), 'top' in w, Object.prototype.toString.call(w), Object.getOwnPropertyNames(w).join('+'));\
        return o.join() }";
    let want = "object,object,object,object,boolean,number,object,object,object,function,function,function,function,,,,,,,,,,,,,,true,true,";
    let mut e = page(&format!("<script>var secret = 1; onmessage = e => hit.push(e.data); {probe}</script><iframe id=i sandbox=allow-scripts srcdoc=\"{}\"></iframe>", attr(&format!("<iframe></iframe><script>var secret = 2; {probe} parent.postMessage(look(parent), '*')</script>"))));
    assert_eq!(eval(&mut e, "hit.join()"), format!("{want}0,SecurityError,true,[object Object],0+window+self+location+closed+frames+length+top+opener+parent+blur+close+focus+postMessage+then"), "the page as the frame sees it");
    assert_eq!(eval(&mut e, "look(i.contentWindow)"), format!("{want}0,SecurityError,true,[object Object],0+window+self+location+closed+frames+length+top+opener+parent+blur+close+focus+postMessage+then"), "the frame as the page sees it");
    assert_eq!(eval(&mut e, "[i.contentWindow === frames[0], i.contentWindow.top === window, i.contentWindow.parent === window, i.contentWindow.length, i.contentWindow[0].parent === i.contentWindow].join()"), "true,true,true,1,true");
    assert_eq!(eval(&mut e, "var w = i.contentWindow; i.remove(); [w.closed, w.length, w.parent, w.top, w.postMessage('x', '*')].join()"), "true,0,,,");
}

/// The windows under another are counted in tree order and not in the order they were made, for whoever asks.
#[test]
fn windows_are_counted_in_tree_order() {
    let mut e = page("<script>onmessage = e => hit.push(e.data)</script><iframe id=i sandbox=allow-scripts srcdoc=\"<script>onmessage = () => parent.postMessage(Array.from({ length: parent.length }, (_, k) => parent.frames[k] === self).join(), '*')</script>\"></iframe>");
    eval(&mut e, "i.contentWindow.postMessage(1, '*')");
    quiet(&mut e);
    eval(&mut e, "document.body.prepend(document.createElement('iframe'))");
    quiet(&mut e);
    eval(&mut e, "i.contentWindow.postMessage(1, '*')");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "hit.join('|')"), "true|false,true");
}

/// The window a page holds stays the same object whatever it shows; the document it had is over when the origin changes.
#[test]
fn the_window_stays_the_same() {
    let site = serve(vec![("/", "<script>parent.postMessage('other', '*')</script>".into())]);
    let mine = "<script>var secret = 7; parent.hit.push('mine'); var page = parent; setInterval(() => page.hit.push('old ticks'), 10); (function f() { requestAnimationFrame(f) })(); function inside() { return typeof document + secret }</script>";
    let mut e = page("<script>onmessage = e => hit.push(e.data)</script><iframe id=i></iframe>");
    eval(&mut e, &format!("var w = i.contentWindow, seen = [w.document === i.contentDocument, w === i.contentWindow]; i.srcdoc = {mine:?}"));
    let end = Instant::now() + Duration::from_secs(20);
    while !eval(&mut e, "hit.join()").contains("ticks") {
        assert!(Instant::now() < end);
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 20);
    }
    assert_eq!(eval(&mut e, "var kept = w.inside; [seen.join(), w === i.contentWindow, w.secret, w.document === i.contentDocument, w.document.defaultView === w, w.eval('globalThis') === w, kept()].join()"), "true,true,true,7,true,true,true,object7");
    eval(&mut e, &format!("hit.length = 0; i.removeAttribute('srcdoc'); i.src = '{site}/'"));
    quiet(&mut e);
    assert!(eval(&mut e, "hit.join()").trim_end_matches("other").split(',').all(|x| x == "old ticks" || x.is_empty()), "{}", eval(&mut e, "hit.join()"));
    eval(&mut e, "hit.length = 0");
    aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 200);
    assert_eq!(eval(&mut e, "[hit.join(), w === i.contentWindow, i.contentDocument, (() => { try { return w.secret } catch (x) { return x.name } })(), (() => { try { return kept() } catch (x) { return 'no' } })()].join('|')"), "|true||SecurityError|object7");
    eval(&mut e, "i.srcdoc = '<p id=p>here</p><script>var again = 1</' + 'script>'");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "[w === i.contentWindow, w.again, typeof w.secret, w.document.getElementById('p').textContent, w.eval('globalThis') === w, w.document.defaultView === w, i.contentDocument === w.document].join()"), "true,1,undefined,here,true,true,true");
}

/// Who may send a window elsewhere: whoever is around it; the frame itself; the page only by its sandbox's word.
#[test]
fn who_may_navigate_whom() {
    let site = serve(vec![
        ("/", "<script>parent.postMessage('first', '*')</script>".into()),
        ("/two", "<script>parent.postMessage('second ' + location.pathname, '*')</script>".into()),
        ("/self", "<script>location = '/two'</script>".into()),
        ("/up", "<script>top.location = '/taken'</script>".into()),
        ("/open", "<script>open('/taken', '_top')</script>".into()),
        ("/beside", "<script>parent.frames[0].location.replace('{}/two')</script>".into()),
        ("/blank", "<script>if (!name) { name = 'x'; location = 'about:blank' }</script>".into()),
    ]);
    let hear = "<script>onmessage = e => hit.push(e.data)</script>";
    let mut e = page(&format!("{hear}<iframe id=i src=\"{site}/\"></iframe>"));
    eval(&mut e, &format!("i.contentWindow.location = '{site}/two'"));
    quiet(&mut e);
    eval(&mut e, &format!("i.contentWindow.location.replace('{site}/self')"));
    quiet(&mut e);
    assert_eq!(eval(&mut e, "hit.join('|')"), "first|second /two|second /two");
    assert_eq!(eval(&mut e, "['javascript:parent.hit.push(1)', 'http://['].map(u => { try { i.contentWindow.location = u } catch (x) { return x.name } }).join()"), "SecurityError,SyntaxError");
    quiet(&mut e);
    assert_eq!((eval(&mut e, "hit.length").as_str(), e.take_pending_nav().is_none()), ("3", true));
    let refused = || aether::js::console_lines().iter().filter(|l| l.1.contains("Unsafe attempt to initiate navigation")).count();
    for path in ["up", "open"] {
        let mut e = page(&format!("<iframe src=\"{site}/{path}\"></iframe>"));
        assert_eq!((e.take_pending_nav().map(|n| n.url), refused()), (None, 1), "{path}");
        let mut e = page(&format!("<iframe sandbox='allow-scripts allow-same-origin' src=\"{site}/{path}\"></iframe>"));
        assert_eq!((e.take_pending_nav().map(|n| n.url), refused()), (None, 1), "{path}, sandboxed");
        let mut e = page(&format!("<iframe sandbox='allow-scripts allow-top-navigation' src=\"{site}/{path}\"></iframe>"));
        assert_eq!((e.take_pending_nav().map(|n| n.url), refused()), (Some(format!("{site}/taken")), 0), "{path}, allowed");
    }
    // A frame beside it: one of its own origin, and not from a sandbox; one of another origin never.
    let third = serve(vec![("/beside", format!("<script>parent.frames[0].location.replace('{site}/two')</script>"))]);
    for (beside, went) in [(format!("src=\"{site}/beside\""), true), (format!("sandbox='allow-scripts allow-same-origin' src=\"{site}/beside\""), false), (format!("src=\"{third}/beside\""), false)] {
        let mut e = page(&format!("{hear}<iframe src=\"{site}/\"></iframe>"));
        eval(&mut e, &format!("var f = document.createElement('div'); f.innerHTML = {:?}; document.body.append(f)", format!("<iframe {beside}></iframe>")));
        quiet(&mut e);
        assert_eq!((eval(&mut e, "hit.join()"), refused()), if went { ("first,second /two".into(), 0) } else { ("first".into(), 1) }, "{beside}");
    }
    // `about:blank` is of the origin of whoever asked: the frame's own, so not the page's; the page's when the page asks.
    let mut e = page(&format!("<iframe id=i src=\"{site}/blank\"></iframe>"));
    assert_eq!(eval(&mut e, "String(i.contentDocument)"), "null");
    eval(&mut e, "i.contentWindow.location = 'about:blank'");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "i.contentDocument.URL + i.contentWindow.origin"), "about:blankhttp://framerealm.localhost");
}

/// AETHER-REALM-LEFT (LEDGER SR1775): a listener of a frame of the page's origin has run, last of all: by a message, a click, a
/// key. The page's next script is the page's.
#[test]
fn the_page_stays_the_page() {
    use aether::api::events::Event;
    let mut out = Vec::new();
    for road in ["message", "click", "key"] {
        let mut e = page("<iframe id=i srcdoc=\"<title>frame</title><body style='margin:0'><input style='height:20px'><script>for (const t of ['message', 'mousedown', 'mouseup', 'click', 'keydown', 'keyup']) addEventListener(t, () => 0)</script>\"></iframe>");
        if road != "message" {
            for ev in [Event::MouseMove(9.0, 9.0), Event::MouseDown(9.0, 9.0), Event::MouseUp(9.0, 9.0)] {
                e.handle_event(ev);
            }
        }
        if road == "key" {
            quiet(&mut e);
            e.handle_event(Event::KeyDown("Down".into()));
        }
        if road == "message" {
            eval(&mut e, "i.contentWindow.postMessage(1, '*')");
            quiet(&mut e);
        }
        out.push(format!("{road}: {} {}", eval(&mut e, "document.title"), eval(&mut e, "document.title")));
    }
    assert_eq!(out.join("; "), "message: page page; click: page page; key: page page");
}

mod loopback; // SR1885: no request leaves this computer
