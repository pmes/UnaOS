// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-CONFORM-DEPTH (LEDGER SR2051): how much stack each walk over a deep tree takes. One measurement a process, by hand:
//! `N=512 WAY=parse ACT=load STACK=64`.

use aether::{api::events::Event, frames, AetherEngine};
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

unsafe extern "C" {
    fn madvise(at: *mut u8, len: usize, advice: i32) -> i32;
}

/// The mapping this thread's stack is in.
fn mapping() -> (usize, usize) {
    let x = 0u8;
    let here = std::hint::black_box(&x) as *const u8 as usize;
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
    maps.lines().find_map(|l| {
        let (a, b) = l.split(' ').next()?.split_once('-')?;
        let r = (usize::from_str_radix(a, 16).ok()?, usize::from_str_radix(b, 16).ok()?);
        (r.0 <= here && here < r.1).then_some(r)
    }).unwrap()
}

/// Bytes of the stack that were touched since the last call.
fn high() -> usize {
    let x = 0u8;
    let here = std::hint::black_box(&x) as *const u8 as usize;
    let (a, b) = mapping();
    let smaps = std::fs::read_to_string("/proc/self/smaps").unwrap();
    let at = smaps.find(&format!("{a:x}-{b:x}")).unwrap();
    let rss: usize = smaps[at..].lines().find_map(|l| l.strip_prefix("Rss:")).unwrap().trim().trim_end_matches(" kB").parse().unwrap();
    let to = (here - (40 << 10)) & !4095;
    unsafe { madvise(a as *mut u8, to - a, 4) };
    rss * 1024
}

fn quiet(e: &mut AetherEngine) {
    let end = Instant::now() + Duration::from_secs(300);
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

fn var(k: &str) -> String {
    std::env::var(k).unwrap_or_default()
}

fn work() {
    let (n, way) = (var("N").parse::<usize>().unwrap(), var("WAY"));
    let deep = "<div>".repeat(n) + "x";
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "conform-depth");
    let mut e = AetherEngine::new();
    let css = if var("CSS").is_empty() { String::new() } else { format!("<style>div{{{}}}</style>", var("CSS")) };
    let page = match way.as_str() {
        "parse" => format!("{css}{deep}"),
        "frame" => format!("<iframe sandbox=allow-scripts srcdoc=\"<script>1</script>{deep}\"></iframe>"),
        "body" => var("BODY").split('^').enumerate().map(|(i, p)| if i == 1 { p.repeat(n) } else { p.to_string() }).collect(),
        "ownframe" => format!("<iframe srcdoc=\"{deep}\"></iframe>"),
        _ => format!("{css}<p>x</p>"),
    };
    high();
    let say = |what: &str| println!("[stack] {way} {n} {what}: {} KB", high() / 1024);
    e.load_html("http://depth.localhost/", &page, true);
    say("load_html");
    quiet(&mut e);
    say("settle, tick and paint");
    let made = match way.as_str() {
        "append" => format!("var at = document.body; for (var i = 0; i < {n}; i++) {{ var d = document.createElement('div'); at.append(d); at = d }} at.append('x'); i"),
        "inside out" => format!("var at = document.createElement('div'); at.append('x'); for (var i = 1; i < {n}; i++) {{ var d = document.createElement('div'); d.append(at); at = d }} window.whole = at; document.body.append(at); i"),
        "js" => var("JS").replace("{N}", &n.to_string()),
        "innerHTML" => format!("document.body.innerHTML = '<div>'.repeat({n}) + 'x'; 1"),
        "clone" => format!("var b = document.createElement('div'); b.innerHTML = '<div>'.repeat(400) + '<i></i>'; var at = document.body; for (var i = 0; i < {n}; i += 400) {{ at.append(b.firstChild.cloneNode(true)); at = document.body.querySelector('i:empty') || at; }} i"),
        _ => "0".into(),
    };
    println!("[stack] made: {}", eval(&mut e, &made));
    say("making it by script");
    quiet(&mut e);
    say("layout and paint after that");
    println!("[stack] depth is {}", eval(&mut e, "var k = 0, a = document.querySelector('iframe') && document.querySelector('iframe').contentDocument || document; a = a.body; while (a = a.firstElementChild) k++; k"));
    let acts: Vec<(&str, Box<dyn Fn(&mut AetherEngine)>)> = vec![
        ("move and press (hit test)", Box::new(|e| { for ev in [Event::MouseMove(9.0, 9.0), Event::MouseDown(9.0, 9.0), Event::MouseUp(9.0, 9.0)] { e.handle_event(ev) } })),
        ("wheel", Box::new(|e| e.handle_event(Event::Scroll(0.0, 30.0)))),
        ("Ctrl+A, copy (selection.rs)", Box::new(|e| { e.select_all(); let _ = e.copy_selection(); })),
        ("outerHTML (js/dom.rs walk)", Box::new(|e| { eval(e, "document.body.outerHTML.length"); })),
        ("XMLSerializer", Box::new(|e| { eval(e, "new XMLSerializer().serializeToString(document.body).length"); })),
        ("innerText (js/html.rs walk)", Box::new(|e| { eval(e, "document.body.innerText"); })),
        ("textContent", Box::new(|e| { eval(e, "document.body.textContent"); })),
        ("cloneNode (js/dom.rs clone_node)", Box::new(|e| { eval(e, "window.c = document.body.cloneNode(true); 1"); })),
        ("isEqualNode (node_equals)", Box::new(|e| { eval(e, "document.body.isEqualNode(window.c)"); })),
        ("importNode", Box::new(|e| { eval(e, "document.implementation.createHTMLDocument().importNode(document.body, true); 1"); })),
        ("adoptNode of a copy", Box::new(|e| { eval(e, "document.implementation.createHTMLDocument().adoptNode(window.c); 1"); })),
        ("range clone (range.rs)", Box::new(|e| { eval(e, "var r = document.createRange(); r.setStart(document.body.firstElementChild || document.body, 0); r.setEnd(document.body, document.body.childNodes.length); r.cloneContents(); 1"); })),
        ("elementFromPoint", Box::new(|e| { eval(e, "document.elementFromPoint(9, 9)"); })),
        ("caretPositionFromPoint (caret.rs)", Box::new(|e| { eval(e, "document.caretPositionFromPoint && document.caretPositionFromPoint(9, 9)"); eval(e, "getSelection().modify && getSelection().modify('move', 'forward', 'character')"); })),
        ("dispatchEvent at the bottom", Box::new(|e| { eval(e, "var a = document.body, b; while (b = a.firstElementChild) a = b; a.dispatchEvent(new Event('x', { bubbles: true, composed: true }))"); })),
        ("a style change at the top", Box::new(|e| { eval(e, "document.body.style.color = 'red'"); quiet(e); })),
        ("a style change at the bottom", Box::new(|e| { eval(e, "a.style.color = 'blue'"); quiet(e); })),
        ("lookupPrefix (locate_prefix)", Box::new(|e| { eval(e, "a.lookupPrefix('x:y') + a.lookupNamespaceURI('q')"); })),
        ("devtools tree", Box::new(|e| { aether::devtools::elements::tree(e, 1 << 20); })),
        ("accessibility tree", Box::new(|e| { let _ = aether::dom::a11y::tree(e); })),
        ("taking it out", Box::new(|e| { eval(e, "document.body.innerHTML = ''; window.c = window.whole = null; 1"); quiet(e); })),
    ];
    for (name, act) in &acts {
        if !var("ACT").is_empty() && !name.starts_with(&var("ACT")) {
            continue;
        }
        println!("[stack] doing {name}");
        act(&mut e);
        say(name);
    }
    drop(e);
    say("dropping the engine");
}

#[test]
fn depth() {
    let mb: usize = var("STACK").parse().unwrap_or(64);
    std::thread::Builder::new().name("deep".into()).stack_size(mb << 20).spawn(work).unwrap().join().unwrap();
}
