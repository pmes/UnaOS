// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-POINTER (LEDGER SR1744): a person points, clicks and types in a page inside the page. Each document hears its own
//! events, at points counted from its own corner, and nothing of the other's but that a window lost or got the focus.
//!
//! The rows are Chromium 158's, by real mouse and key events (docs/dev/evidence/wave36-seat/aetherrealm/pointer2.txt), for a frame
//! of the page's origin and for one of another, which are one list there. One thing is ours: Chromium tells a frame that the
//! pointer has left at some later moment or never; here it is told at once.

use aether::{api::events::Event, frames, AetherEngine};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

fn attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;")
}

const LOG: &str = "<script>var L = []; (function (w) { for (const t of ['mousedown', 'mouseup', 'click', 'dblclick', 'focusin', 'focusout', 'keydown', 'keyup', 'input', 'change', 'mouseover', 'mouseout', 'mousemove'])\
    w.addEventListener(t, e => L.push(t + '@' + (e.target.id || e.target.nodeName) + (('clientX' in e) ? '(' + e.clientX + ',' + e.clientY + ')' : '')), true);\
    for (const t of ['focus', 'blur']) w.addEventListener(t, e => { if (e.target === w) L.push('window ' + t) }) })(window)</script>";
const TELL: &str = "<script>addEventListener('message', e => { var f = document.getElementById('f'), c = document.getElementById('c'); e.source.postMessage(L.splice(0).join(' ') + ' | ' + (document.activeElement.id || document.activeElement.nodeName) + ' ' + f.value + ' ' + c.checked + ' ' + document.hasFocus(), '*') })</script>";

fn load(html: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame-pointer");
    let mut e = AetherEngine::new();
    e.load_html("http://framepointer.test/", html, true);
    quiet(&mut e);
    e
}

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

fn go(e: &mut AetherEngine, x: f64, y: f64) {
    e.handle_event(Event::MouseMove(x, y));
}

fn click(e: &mut AetherEngine, x: f64, y: f64) {
    go(e, x, y);
    e.handle_event(Event::MouseDown(x, y));
    e.handle_event(Event::MouseUp(x, y));
}

fn key(e: &mut AetherEngine, k: &str) {
    e.handle_event(Event::KeyDown(k.into()));
    e.handle_event(Event::Text(k.into()));
}

/// A frame of the page's origin, and one of another.
const KINDS: [&str; 2] = ["", "sandbox='allow-scripts allow-forms'"];

#[test]
fn each_document_hears_its_own() {
    let content = format!(
        "<!doctype html><style>body{{margin:0;font:14px sans-serif}}input,textarea,button,select,label,a{{position:absolute;left:10px}}</style>{LOG}<input id=f style='top:10px' value=ab><input type=checkbox id=c style='top:40px'>\
         <label for=c style='top:40px;left:40px' id=l>label</label><a id=a href='#x' style='top:70px'>link</a><button id=b style='top:100px'>go</button><div style='height:180px'></div>{TELL}"
    );
    type Step = (&'static str, fn(&mut AetherEngine), &'static str, &'static str);
    let steps: [Step; 11] = [
        ("move border", |e| go(e, 105.0, 55.0), "mouseover@i(105,55) mousemove@i(105,55) | BODY  true", " | BODY ab false false"),
        ("move into field", |e| go(e, 130.0, 80.0), " | BODY  true", "mouseover@f(18,18) mousemove@f(18,18) | BODY ab false false"),
        ("click field", |e| click(e, 150.0, 80.0), "window blur | i  true", "mousedown@f(38,18) window focus focusin@f mouseup@f(38,18) click@f(38,18) | f ab false true"),
        ("type", |e| key(e, "Z"), " | i  true", "keydown@f input@f keyup@f | f abZ false true"),
        ("click checkbox", |e| click(e, 128.0, 112.0), " | i  true", "mouseout@f(16,50) mouseover@c(16,50) mousedown@c(16,50) change@f focusout@f focusin@c mouseup@c(16,50) click@c(16,50) input@c change@c | c abZ true true"),
        ("click label", |e| click(e, 162.0, 110.0), " | i  true", "mouseout@c(50,48) mouseover@l(50,48) mousedown@l(50,48) focusout@c mouseup@l(50,48) click@l(50,48) focusin@c click@c(50,48) input@c change@c | c abZ false true"),
        ("click button", |e| click(e, 132.0, 172.0), " | i  true", "mouseout@l(20,110) mouseover@b(20,110) mousedown@b(20,110) focusout@c focusin@b mouseup@b(20,110) click@b(20,110) | b abZ false true"),
        // Ours: the frame's `mouseout` comes with the move and not after it.
        ("click top field", |e| click(e, 20.0, 10.0), "mouseout@i(20,10) mouseover@t(20,10) mousedown@t(20,10) window focus focusin@t mouseup@t(20,10) click@t(20,10) | t  true", "mouseout@b(-92,-52) focusout@b window blur | BODY abZ false false"),
        ("type top", |e| key(e, "q"), "keydown@t input@t keyup@t | t q true", " | BODY abZ false false"),
        ("click blank in frame", |e| click(e, 200.0, 200.0), "change@t focusout@t window blur | i q true", "mouseover@DIV(88,138) mousedown@DIV(88,138) window focus mouseup@DIV(88,138) click@DIV(88,138) | BODY abZ false true"),
        ("type with nothing focused", |e| key(e, "k"), " | i q true", "keydown@BODY keyup@BODY | BODY abZ false true"),
    ];
    let mut bad = Vec::new();
    for kind in KINDS {
        let mut e = load(&format!(
            "<!doctype html><style>body{{margin:0}}iframe{{position:absolute;left:100px;top:50px;width:300px;height:200px;border:5px solid red;padding:7px}}#t{{position:absolute;top:0;left:0}}</style>{LOG}<input id=t><iframe id=i {kind} srcdoc=\"{}\"></iframe><script>var got; addEventListener('message', e => got = e.data)</script>",
            attr(&content)
        ));
        for (name, act, page, frame) in &steps {
            act(&mut e);
            quiet(&mut e);
            let seen = |s: String| if name.starts_with("move") { s } else { s.split(' ').filter(|w| !w.starts_with("mousemove@")).collect::<Vec<_>>().join(" ") };
            let t = seen(eval(&mut e, "L.splice(0).join(' ') + ' | ' + (document.activeElement.id || document.activeElement.nodeName) + ' ' + document.getElementById('t').value + ' ' + document.hasFocus()"));
            eval(&mut e, "document.getElementById('i').contentWindow.postMessage(1, '*')");
            quiet(&mut e);
            let f = seen(eval(&mut e, "got"));
            for (who, seen, want) in [("page", t, *page), ("frame", f, *frame)] {
                if seen != want {
                    bad.push(format!("{kind} {name}, {who}:\n   {seen}\n   {want}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// The caret goes where the click is, and the field is drawn with it: the frame's picture is the page's of the same content.
#[test]
fn a_click_in_a_field_puts_the_caret_there() {
    let content = "<!doctype html><style>body { margin: 8px; font: 14px sans-serif }</style><input id=f value='some words here'><textarea id=g rows=3>one\ntwo\nthree</textarea>";
    let drive = |html: &str| {
        let mut e = load(html);
        for (x, y) in [(60.0, 20.0), (250.0, 30.0)] {
            click(&mut e, x, y);
            key(&mut e, "X");
        }
        quiet(&mut e);
        e.surface().to_vec()
    };
    let page = drive(content);
    for kind in KINDS {
        let frame = drive(&format!("<!doctype html><style>body {{ margin: 0 }} iframe {{ display: block; border: 0; width: 800px; height: 600px }}</style><iframe {kind} srcdoc=\"{}\"></iframe>", attr(content)));
        // The caret blinks: the pictures may differ by it alone.
        let differ = page.chunks(4).zip(frame.chunks(4)).filter(|(a, b)| a != b).count();
        assert!(differ < 40, "{kind}: {differ} pixels");
    }
}

fn serve() -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let mut b = [0u8; 8192];
            let n = s.read(&mut b).unwrap_or(0);
            let path = String::from_utf8_lossy(&b[..n]).split(' ').nth(1).unwrap_or("/").to_string();
            let body = format!(
                "<!doctype html><style>body{{margin:0}}a,button,input{{position:absolute;left:0;width:90px;height:18px;margin:0}}</style><script>top.postMessage(location.pathname + location.search, '*')</script>\
                 <a style=top:0 href=next>x</a><a style=top:20px href=up target=_top>x</a><a style=top:40px href=blank target=_blank>x</a><a style=top:60px href=other target=other>x</a><a style=top:80px href=over target=_parent>x</a>\
                 <form action=/find style=margin:0><input name=q value='a b' style=top:100px><button style=top:120px>go</button></form><form method=post action=/post><button style=top:140px>go</button></form><p hidden>{path}</p>"
            );
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    url
}

fn console(what: &str) -> usize {
    aether::js::console_lines().iter().filter(|l| l.1.contains(what)).count()
}

/// A link and a form in a frame are the frame's: they never send the page away but by its own word, and what is not built is
/// refused by name.
#[test]
fn a_link_in_a_frame_is_the_frames() {
    let site = serve();
    for (own, kind) in [(true, ""), (true, "sandbox='allow-scripts allow-same-origin allow-forms'"), (false, ""), (false, "sandbox='allow-scripts allow-same-origin allow-forms'"), (false, "sandbox='allow-scripts allow-same-origin'"), (false, "sandbox='allow-scripts allow-same-origin allow-top-navigation'")] {
        let host = if own { site.clone() } else { "http://localhost:1".into() };
        let frame = |after: &str| {
            aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame-pointer");
            let mut e = AetherEngine::new();
            e.load_html(&format!("{host}/page"), &format!("<!doctype html><style>body{{margin:0}}iframe{{display:block;border:0;width:300px;height:200px}}</style><script>var got = []; onmessage = e => got.push(e.data)</script><iframe id=i {kind} src=\"{site}/first\"></iframe><iframe name=other {kind} src=\"{site}/second\"></iframe>{after}"), true);
            quiet(&mut e);
            eval(&mut e, "got.length = 0");
            e
        };
        let name = format!("own {own}, {kind}");
        let tabs = std::cell::RefCell::new(Vec::new());
        let at = |y: f64| {
            let mut e = frame("");
            click(&mut e, 5.0, y);
            quiet(&mut e);
            let got = eval(&mut e, "got.join()");
            tabs.replace(e.take_new_tabs());
            (got, e.take_pending_nav().map(|n| n.url.replace(&site, "")))
        };
        assert_eq!(at(5.0), ("/next".into(), None), "{name}: a link");
        let up = kind.contains("top-navigation") || kind.is_empty();
        assert_eq!(at(25.0), (String::new(), up.then(|| "/up".into())), "{name}: _top");
        assert_eq!(at(85.0), (String::new(), up.then(|| "/over".into())), "{name}: _parent");
        // SR1949: a tab, unless a sandbox forbids it; none of these has `allow-popups`.
        let tab = |path: &str, tabs: &[aether::NewTab]| if kind.is_empty() { tabs.len() == 1 && tabs[0].front && tabs[0].nav.url == format!("{site}{path}") } else { tabs.is_empty() && console("'allow-popups' permission is not set") == 1 };
        assert_eq!(at(45.0), (String::new(), None), "{name}: _blank");
        assert!(tab("/blank", &tabs.take()), "{name}: _blank");
        let named = at(65.0);
        assert!(named.1.is_none() && (named.0 == "/other" || tab("/other", &tabs.take()) || console("does not allow it") == 1), "{name}: a name: {named:?}");
        let forms = !kind.contains("sandbox") || kind.contains("forms");
        assert_eq!(at(125.0), (if forms { "/find?q=a+b".into() } else { String::new() }, None), "{name}: a form");
        let posted = at(145.0);
        assert_eq!((posted, console("does not send a POST form") + console("Blocked form submission")), ((String::new(), None), 1), "{name}: a POST form");
    }
}

/// The frame goes while the pointer is on it, or between the paint and the click: nothing is hit and nothing falls over.
#[test]
fn a_frame_removed_under_the_pointer() {
    for kind in KINDS {
        let mut e = load(&format!("<!doctype html><style>body{{margin:0}}iframe{{display:block;border:0;width:300px;height:100px}}</style><script>var hit = []; onclick = e => hit.push(e.target.nodeName)</script><iframe id=i {kind} srcdoc=\"<button style='width:90px;height:90px'>b</button>\"></iframe>"));
        go(&mut e, 20.0, 20.0);
        e.handle_event(Event::MouseDown(20.0, 20.0));
        eval(&mut e, "i.remove()");
        e.handle_event(Event::MouseUp(20.0, 20.0));
        key(&mut e, "a");
        click(&mut e, 20.0, 20.0);
        quiet(&mut e);
        assert_eq!(eval(&mut e, "hit.join() + document.activeElement.nodeName"), "HTMLBODY", "{kind}");
        // Another document in the frame: the old one's boxes are not asked.
        let mut e = load(&format!("<!doctype html><style>body{{margin:0}}iframe{{display:block;border:0;width:300px;height:100px}}</style><iframe id=i {kind} srcdoc=\"<button style='width:90px;height:90px'>b</button>\"></iframe>"));
        eval(&mut e, "i.srcdoc = 'gone'");
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 100);
        click(&mut e, 20.0, 20.0);
        quiet(&mut e);
        assert_eq!(eval(&mut e, "document.activeElement.id"), "i", "{kind}");
    }
}

/// The cursor is what the frame asks for; a frame in a frame is hit through both, whichever kind they are.
#[test]
fn a_frame_in_a_frame_is_hit_through_both() {
    let inner = "<body style='margin:0'><a href='#' id=x style='position:absolute;left:10px;top:10px;width:50px;height:20px'>x</a><script>onclick = e => top.postMessage([e.target.id, e.clientX, e.clientY].join(), '*')</script>";
    for (a, b) in [("", ""), ("", KINDS[1]), (KINDS[1], ""), (KINDS[1], KINDS[1])] {
        let middle = format!("<body style='margin:0'><iframe {b} style='position:absolute;left:30px;top:20px;border:2px solid;width:200px;height:80px' srcdoc=\"{}\"></iframe>", attr(inner));
        let mut e = load(&format!("<!doctype html><body style='margin:0'><script>var got = []; onmessage = e => got.push(e.data)</script><iframe {a} style='position:absolute;left:100px;top:50px;border:0;width:300px;height:150px' srcdoc=\"{}\"></iframe>", attr(&middle)));
        go(&mut e, 100.0 + 32.0 + 15.0, 50.0 + 22.0 + 15.0);
        quiet(&mut e);
        assert_eq!(e.cursor(), "pointer", "{a} / {b}");
        click(&mut e, 100.0 + 32.0 + 15.0, 50.0 + 22.0 + 15.0);
        quiet(&mut e);
        assert_eq!(eval(&mut e, "got.join('|')"), "x,15,15", "{a} / {b}");
        go(&mut e, 500.0, 300.0);
        quiet(&mut e);
        assert_eq!(e.cursor(), "default", "{a} / {b}");
    }
}

/// What a label passes on to its control is the person's click, whole; `label.click()` stays a script's (label.txt).
#[test]
fn a_label_passes_the_click_on() {
    let content = "<!doctype html><style>body{margin:0}*{position:absolute}</style><script>var L=[];document.addEventListener('click',e=>L.push([e.target.id,e.constructor.name,e.isTrusted,e.clientX,e.clientY,e.offsetX,e.detail,e.button,e.pointerId,e.pointerType].join()),true)</script><input type=checkbox id=c style='left:10px;top:40px;margin:0'><label for=c id=l style='left:40px;top:40px;width:60px;height:20px'>label</label><script>onmessage=e=>e.source.postMessage(L.splice(0).join(' '),'*')</script>";
    let whole = "l,PointerEvent,true,50,50,10,1,0,1,mouse c,PointerEvent,true,50,50,40,1,0,1,mouse";
    let mut e = load(content);
    click(&mut e, 50.0, 50.0);
    assert_eq!(eval(&mut e, "L.splice(0).join(' ')"), whole);
    assert_eq!(eval(&mut e, "l.click(); L.splice(0).map(x => x.split(',').filter((_, i) => i != 5).join()).join(' ')"), "l,PointerEvent,false,0,0,0,0,-1, c,PointerEvent,false,0,0,0,0,-1,");
    for kind in KINDS {
        let mut e = load(&format!("<body style='margin:0'><iframe id=i {kind} style='position:absolute;left:100px;top:50px;border:0' srcdoc=\"{}\"></iframe><script>var got;onmessage=e=>got=e.data</script>", attr(content)));
        click(&mut e, 150.0, 100.0);
        quiet(&mut e);
        eval(&mut e, "i.contentWindow.postMessage(1, '*')");
        quiet(&mut e);
        assert_eq!(eval(&mut e, "got"), whole, "{kind}");
    }
}

/// A key and its text are one order to a frame's engine: however busy the page is between them, `keyup` comes last.
#[test]
fn a_key_and_its_text_stay_together() {
    let mut e = load(&format!("<!doctype html><body style='margin:0'><iframe id=i {} style='border:0' srcdoc=\"{}\"></iframe><script>var got;onmessage=e=>got=e.data</script>", KINDS[1], attr("<body style='margin:0'><input id=f style='width:200px;height:30px'><script>var L=[];for(const t of ['keydown','input','keyup'])f.addEventListener(t,e=>L.push(t));onmessage=e=>e.source.postMessage(L.splice(0).join()+' '+f.value,'*')</script>")));
    click(&mut e, 20.0, 15.0);
    quiet(&mut e);
    for k in ["a", "b", "c", "d"] {
        e.handle_event(Event::KeyDown(k.into()));
        std::thread::sleep(Duration::from_millis(120));
        e.handle_event(Event::Text(k.into()));
    }
    // A key whose text never comes (the shell's input method took it) is still heard, and its `keyup` too.
    e.handle_event(Event::KeyDown("e".into()));
    quiet(&mut e);
    eval(&mut e, "i.contentWindow.postMessage(1, '*')");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "got"), "keydown,input,keyup,keydown,input,keyup,keydown,input,keyup,keydown,input,keyup,keydown,keyup abcd");
}

/// An event's point in a frame is the frame's, however far the page has scrolled.
#[test]
fn the_pages_scroll_is_not_the_frames() {
    for kind in KINDS {
        let mut e = load(&format!("<body style='margin:0;height:3000px'><iframe id=i {kind} style='position:absolute;left:100px;top:250px;border:0' srcdoc=\"{}\"></iframe><script>var got = 0;onmessage=e=>got=e.data</script>", attr("<body style='margin:0'><p id=p style='margin:20px;border:3px solid'>text</p><script>onclick=e=>top.postMessage([e.target.id,e.clientY,e.pageY,e.offsetX,e.offsetY,e.y].join(),'*')</script>")));
        eval(&mut e, "scrollTo(0, 200)");
        quiet(&mut e);
        click(&mut e, 150.0, 85.0);
        quiet(&mut e);
        assert_eq!(eval(&mut e, "scrollY + ' ' + got"), "200 p,35,35,27,12,35", "{kind}");
    }
}

/// A press in a frame is the frame's until the button is up, wherever the pointer goes (drag.txt); and past the kept trees a frame is only
/// a picture: the page's `<iframe>` gets the focus and nothing falls over.
#[test]
fn a_press_is_the_frames_until_it_is_released() {
    let inner = attr("<body style='margin:0'>text<script>for(const t of ['mousedown','mouseup','click'])addEventListener(t,e=>top.postMessage(t+'('+e.clientX+','+e.clientY+')','*'))</script>");
    for kind in KINDS {
        let mut e = load(&format!("<body style='margin:0'><script>var got=[], own=[];onmessage=e=>got.push(e.data);for(const t of ['mousedown','mouseup','click'])addEventListener(t,e=>own.push(t+'@'+e.target.nodeName))</script><iframe {kind} style='position:absolute;left:100px;top:50px;border:0' srcdoc=\"{inner}\"></iframe>"));
        go(&mut e, 120.0, 60.0);
        e.handle_event(Event::MouseDown(120.0, 60.0));
        go(&mut e, 20.0, 30.0);
        e.handle_event(Event::MouseUp(20.0, 30.0));
        quiet(&mut e);
        assert_eq!(eval(&mut e, "got.join() + ' | ' + own.join()"), "mousedown(20,10),mouseup(-80,-20),click(-80,-20) | ", "{kind}");
    }
    let mut e = load(&format!("<style>body{{margin:0}}iframe{{position:absolute;left:0;border:0;width:90px;height:10px}}</style><script>var got=[];onmessage=e=>got.push(e.data)</script>{}", (0..34).map(|n| format!("<iframe id=i{n} style=top:{}px srcdoc=\"{inner}\"></iframe>", n * 10)).collect::<String>()));
    for n in [0, 33] {
        click(&mut e, 5.0, n as f64 * 10.0 + 5.0);
        quiet(&mut e);
    }
    assert_eq!(eval(&mut e, "got.join() + ' | ' + document.activeElement.id"), "mousedown(5,5),mouseup(5,5),click(5,5) | i33");
}

/// A scroll key in a frame that does not scroll is the page's, whatever has the focus in it.
#[test]
fn a_scroll_key_in_a_frame_that_fits() {
    let mut e = load(&format!("<body style='margin:0'><iframe id=i style='display:block;border:0;width:300px;height:200px' srcdoc=\"{}\"></iframe><div style='height:3000px'></div>", attr("<body style='margin:0'><p>text</p><button id=b style='width:90px;height:30px'>b</button>")));
    for (x, y) in [(20.0, 60.0), (150.0, 150.0)] {
        eval(&mut e, "scrollTo(0, 0)");
        quiet(&mut e);
        click(&mut e, x, y);
        e.handle_event(Event::KeyDown("PageDown".into()));
        quiet(&mut e);
        assert_eq!(eval(&mut e, "scrollY"), "525", "{x} {y}");
    }
    // The box the frame is in comes before the page, whatever its number is in the frame's own tree.
    let mut e = load(&format!("<body style='margin:0'><div id=s style='width:400px;height:300px;overflow:auto'><iframe style='display:block;border:0;width:300px;height:200px' srcdoc=\"{}\"></iframe><div style='height:3000px'></div></div><div style='height:3000px'></div>", attr("<body style='margin:0'><p>text</p><button style='width:90px;height:30px'>b</button>")));
    click(&mut e, 20.0, 60.0);
    e.handle_event(Event::KeyDown("PageDown".into()));
    quiet(&mut e);
    assert_eq!(eval(&mut e, "s.scrollTop + ' ' + scrollY"), "262 0");
}

mod loopback; // SR1885: no request leaves this computer
