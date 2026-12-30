// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-CONFORM-LETTERS (LEDGER SR2053): every kind of letter that a frame's engine may send the page (`frame_mail::Mail`), written
//! here by hand as an engine that keeps to no rule would write it. The page has to go by its own record: whose engine it is, what
//! was asked, once. No script has a road to these letters; this is what stands behind the wall if an engine's own code does wrong.
//! And the caps: a frame at each of them leaves the page working (row I).

use aether::frame_mail::{Letter, Mail, Wid};
use aether::{api::events::Event, frames, AetherEngine};
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

fn quiet(e: &mut AetherEngine) {
    let end = Instant::now() + Duration::from_secs(90);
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

fn attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;")
}

fn load(body: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "conform-letters");
    let mut e = AetherEngine::new();
    e.load_html("http://letters.localhost/", &format!("<!doctype html><title>page</title><style>body{{margin:0;height:3000px}}iframe{{display:block;border:0;width:200px;height:100px}}</style><script>var got = [], loads = 0; addEventListener('message', e => got.push(e.origin + ' ' + e.data))</script>{body}"), true);
    quiet(&mut e);
    e
}

/// A page with two frames of nobody's origin, each in an engine of its own.
fn two() -> AetherEngine {
    let f = attr("<p>words</p><script>onmessage = e => top.postMessage('heard ' + e.data, '*')</script>");
    load(&format!("<iframe id=i sandbox=allow-scripts srcdoc=\"{f}\"></iframe><iframe id=j sandbox=allow-scripts srcdoc=\"{f}\"></iframe><script>i.onload = () => loads++</script>"))
}

/// The windows of the page and its two frames, and the number of each frame's engine.
fn who() -> (Wid, [Wid; 2], [u64; 2]) {
    let (top, kids) = frames::with_post(|p| (p.hub.top, p.hub.children(p.hub.top)));
    let engine = |w| frames::remote(frames::by_wid(w).unwrap(), |r| r.engine).unwrap();
    (top, [kids[0], kids[1]], [engine(kids[0]), engine(kids[1])])
}

fn put(from: Wid, to: Wid, engine: u64, mail: Mail) {
    frames::with_post(|p| p.hub.send(Letter { from, to, engine, mail }, &p.address));
}

fn lines() -> usize {
    aether::js::console_lines().len()
}

/// The kinds there are. A new one fails here until this file asks of it what it asks of the others.
#[test]
fn g_every_kind_of_letter_has_a_row() {
    let kinds = |src: &str, name: &str| -> Vec<String> {
        let at = src.find(&format!("pub enum {name} {{")).expect(name);
        let body = &src[at..at + src[at..].find("\n}").unwrap()];
        body.lines().filter_map(|l| l.strip_prefix("    ")).filter(|l| l.starts_with(|c: char| c.is_ascii_uppercase())).map(|l| l.chars().take_while(|c| c.is_ascii_alphanumeric()).collect()).collect()
    };
    // To the page: `Message` and `Navigate` in the row's own rows (c-*, d-navigate, f-nested) and below, the others below.
    assert_eq!(kinds(include_str!("../src/frame_mail.rs"), "Mail").join(" "), "Message Navigate Loaded NotUsed Copied Wrote Open Focus Failed Console");
    // To the frame: what the person did there, the size, in front or not, and that there is something to look at. What each says is
    // seen by `the_frame_is_told_no_more` below.
    assert_eq!(kinds(include_str!("../src/remote_frame.rs"), "Order").join(" "), "Event Key Tab Wheel SelectAll Copy Paste Leave Focus Shown Size Look Wake");
}

/// What answers something counts for the frame's own engine alone, and only when it was asked.
#[test]
fn g_an_answer_nobody_asked_for_does_nothing() {
    let mut e = two();
    let (_, [i, j], [ei, ej]) = who();
    for (from, to, engine) in [(i, i, ei), (j, i, ej), (i, i, ej), (i, i, 0), (i, 1 << 40, ei)] {
        for n in 0..40 {
            put(from, to, engine, Mail::NotUsed(n));
            put(from, to, engine, Mail::Copied(n, "taken".into()));
        }
        put(from, to, engine, Mail::Wrote("taken".into(), false));
        put(from, to, engine, Mail::Wrote("taken".into(), true));
        put(from, to, engine, Mail::Focus);
        put(from, to, engine, Mail::Open { url: "http://letters.localhost/tab".into(), origin: "http://letters.localhost".into() });
        quiet(&mut e);
        assert!(e.take_new_tabs().is_empty(), "nobody clicked in {from}");
        assert_eq!(eval(&mut e, "[scrollY, document.activeElement.nodeName, document.hasFocus(), got.length].join()"), "0,BODY,true,0", "{from} {to} {engine}");
        assert!(e.take_copied().is_none() && e.clipboard_written().is_none());
    }
    // The page gives the focus to a frame: the other cannot take it, nor say anything for it.
    e.handle_event(Event::MouseDown(50.0, 50.0));
    e.handle_event(Event::MouseUp(50.0, 50.0));
    quiet(&mut e);
    assert_eq!(eval(&mut e, "document.activeElement.id"), "i");
    put(j, j, ej, Mail::Focus);
    put(j, i, ej, Mail::Wrote("of the other".into(), true));
    put(i, i, ej, Mail::Wrote("of the other".into(), true));
    put(i, j, ej, Mail::Focus);
    put(j, i, ej, Mail::Open { url: "http://letters.localhost/tab".into(), origin: "null".into() });
    put(i, i, ej, Mail::Open { url: "http://letters.localhost/tab".into(), origin: "null".into() });
    quiet(&mut e);
    assert!(e.take_new_tabs().is_empty(), "the person clicked in the other");
    assert_eq!((eval(&mut e, "document.activeElement.id").as_str(), e.clipboard_written().is_none()), ("i", true));
}

/// That it has loaded, and that it failed, a frame's own engine says and no other.
#[test]
fn g_only_its_engine_speaks_for_a_frame() {
    let mut e = two();
    let (top, [i, j], [ei, ej]) = who();
    eval(&mut e, "loads = 0");
    for (from, to, engine) in [(j, i, ej), (i, i, ej), (i, i, 0), (i, top, ei), (j, top, ej)] {
        put(from, to, engine, Mail::Loaded);
        put(from, to, engine, Mail::Failed("not true".into()));
    }
    quiet(&mut e);
    assert_eq!((eval(&mut e, "loads").as_str(), frames::with_post(|p| p.hub.engines())), ("0", 2));
    eval(&mut e, "i.contentWindow.postMessage('still', '*')");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "got.join()"), "null heard still");
}

/// An engine that was replaced has nothing to say any more.
#[test]
fn g_the_engine_before_is_not_heard() {
    let mut e = two();
    let (_, [i, _], [old, _]) = who();
    eval(&mut e, "i.srcdoc = '<p>another</p><script>onmessage = e => top.postMessage(\"new \" + e.data, \"*\")</' + 'script>'");
    quiet(&mut e);
    eval(&mut e, "loads = 0");
    assert_ne!(who().2[0], old);
    let was = lines();
    for mail in [Mail::Loaded, Mail::Failed("not true".into()), Mail::Navigate { url: "http://letters.localhost/x".into(), origin: "null".into() }, Mail::Copied(1, "x".into()), Mail::Wrote("x".into(), true), Mail::NotUsed(1), Mail::Focus, Mail::Open { url: "http://letters.localhost/tab".into(), origin: "null".into() }] {
        put(i, i, old, mail);
    }
    quiet(&mut e);
    eval(&mut e, "i.contentWindow.postMessage('one', '*')");
    quiet(&mut e);
    assert_eq!((eval(&mut e, "got.join() + loads"), lines() - was), ("null new one0".into(), 0));
    assert!(e.take_new_tabs().is_empty());
}

/// SR2046: no two origins of nobody's have one name, in one page or in two; the names are the page's record of its frames, by which a
/// letter is let through. That a frame's own engine has the same name for itself: `frame_identity` `a_frame_is_known_by_one_name`.
#[test]
fn g_a_nameless_origin_has_a_name_of_its_own() {
    let names = || {
        let _e = two();
        who().1.map(|w| frames::get(frames::by_wid(w).unwrap()).unwrap().origin)
    };
    let mut all: Vec<String> = names().into_iter().chain(std::thread::spawn(names).join().unwrap()).collect();
    for n in &all {
        let hex = n.strip_prefix("null#").expect(n);
        assert!(hex.len() == 32 && hex.chars().all(|c| c.is_ascii_hexdigit()), "{n}");
    }
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 4, "{all:?}");
}

/// A frame says who it is; the page has it written down.
#[test]
#[ignore = "LEDGER SR2050: the page takes the origin of a message from the letter, not from its own record"]
fn g_a_letter_does_not_choose_its_origin() {
    let mut e = two();
    let (top, [i, _], [ei, _]) = who();
    put(i, top, ei, Mail::Message { origin: "https://bank.example".into(), wanted: None, data: "\"x\"".into(), ports: String::new() });
    quiet(&mut e);
    assert!(!eval(&mut e, "got.join()").contains("bank"), "{}", eval(&mut e, "got.join()"));
}

/// Who may send the page elsewhere is asked where the letter is read, too.
#[test]
#[ignore = "LEDGER SR2050: the page follows a navigation by the letter alone; only the engine that writes it asks whether it may"]
fn g_a_letter_does_not_send_the_page_elsewhere() {
    let mut e = two();
    let (top, [i, j], [ei, _]) = who();
    put(i, j, ei, Mail::Navigate { url: "about:blank".into(), origin: "http://letters.localhost".into() });
    quiet(&mut e);
    let beside = eval(&mut e, "j.contentDocument === null");
    put(i, top, ei, Mail::Navigate { url: "http://letters.localhost/taken".into(), origin: "null".into() });
    quiet(&mut e);
    assert_eq!((beside.as_str(), e.take_pending_nav().map(|n| n.url)), ("true", None), "the frame beside it stays another's, and the page stays");
}

/// Lines for the console.
#[test]
#[ignore = "LEDGER SR2050: a line for the console is taken from any engine, one that is over too, and has no size"]
fn g_a_line_for_the_console_is_the_frames_own() {
    let mut e = two();
    let (_, [i, j], [ei, ej]) = who();
    let was = lines();
    put(j, i, ej, Mail::Console(0, "in the other's name".into()));
    put(i, i, ei + 1000, Mail::Console(0, "of an engine there is not".into()));
    quiet(&mut e);
    let more = lines() - was;
    put(i, i, ei, Mail::Console(0, "x".repeat(16 << 20)));
    quiet(&mut e);
    let longest = aether::js::console_lines().iter().map(|l| l.1.len()).max().unwrap();
    assert!((more, longest <= 1 << 20) == (0, true), "{more} lines of others; the longest has {longest} bytes");
}

/// What the frame's engine hears of the page is what its document hears: while the person works in the page, nothing.
#[test]
fn g_the_frame_is_told_no_more() {
    let all = "mousedown mouseup click dblclick mousemove mouseover mouseout wheel keydown keyup input change focus blur focusin focusout scroll resize copy paste selectionchange select visibilitychange pointerdown pointermove pointerup contextmenu message storage hashchange popstate online offline";
    let f = attr(&format!("<script>var L = []; '{all}'.split(' ').forEach(t => {{ addEventListener(t, e => t == 'message' ? e.source.postMessage(L.splice(0).join(), '*') : L.push(t), true); document.addEventListener(t, () => 0) }})</script>"));
    let mut e = load(&format!("<div style='height:120px'><input id=t style='width:200px;height:40px'><p id=p>some words</p></div><iframe id=i sandbox=allow-scripts srcdoc=\"{f}\"></iframe>"));
    let told = |e: &mut AetherEngine| {
        eval(e, "got.length = 0; i.contentWindow.postMessage(1, '*')");
        quiet(e);
        eval(e, "got.join()")
    };
    told(&mut e);
    for ev in [Event::MouseMove(20.0, 20.0), Event::MouseDown(20.0, 20.0), Event::MouseUp(20.0, 20.0), Event::KeyDown("s".into()), Event::Text("s".into())] {
        e.handle_event(ev);
        quiet(&mut e);
    }
    e.paste("a secret");
    e.select_all();
    let _ = e.copy_selection();
    eval(&mut e, "history.pushState(1, '', '/elsewhere?secret'); location.hash = 'x'; localStorage.setItem('k', 'v'); getSelection().selectAllChildren(p); scrollTo(0, 10); 0");
    quiet(&mut e);
    assert_eq!((eval(&mut e, "t.value"), told(&mut e)), ("sa secret".into(), "null ".into()));
}

/// I. The caps, one frame at each: the page goes on, and so does the frame beside it.
#[test]
fn i_a_frame_at_a_cap_leaves_the_page_working() {
    let beside = attr("<script>onmessage = e => top.postMessage('beside ' + e.data, '*')</script>");
    for (name, script) in [
        ("lines for the console", "for (var n = 0; n < 5000; n++) console.log('line ' + n)"),
        ("letters", "for (var n = 0; n < 5000; n++) top.postMessage(n, '*')"),
        ("a letter of 4 MB", "top.postMessage('x'.repeat(4 << 20), '*')"),
        ("frames", "for (var n = 0; n < 300; n++) document.body.append(document.createElement('iframe'))"),
        ("frames in frames", "(function f(d, n) { if (n) { var i = d.createElement('iframe'); d.body.append(i); f(i.contentDocument, n - 1) } })(document, 40)"),
        ("engines", "for (var n = 0; n < 12; n++) { var i = document.createElement('iframe'); i.sandbox = 'allow-scripts'; i.srcdoc = '<script>1<\\/script>'; document.body.append(i) }"),
        ("boxes", "document.body.innerHTML = '<div><b>x</b></div>'.repeat(20000)"),
        ("boxes in boxes", "document.body.innerHTML = '<div>'.repeat(1000) + 'x'"),
        ("a size", "document.body.style.cssText = 'width:1e9px;height:1e9px'; document.body.scrollLeft = 1e9; scrollTo(1e9, 1e9)"),
        ("a script without an end", "(function f() { f() })()"),
        ("memory", "try { var a = []; for (var n = 0; n < 64; n++) a.push(new Uint8Array(1 << 20)) } catch (e) {}"),
        ("navigating itself", "location.reload()"),
    ] {
        let mut e = load(&format!("<iframe id=j sandbox=allow-scripts srcdoc=\"{beside}\"></iframe><input id=t style='position:absolute;left:300px;top:0;width:100px;height:30px'>"));
        eval(&mut e, &format!("var k = document.createElement('iframe'); k.id = 'i'; k.sandbox = 'allow-scripts'; k.srcdoc = {}; document.body.append(k); 0", serde_json::to_string(&format!("<body><script>{script}</script>")).unwrap().replace("</", "<\\/")));
        let start = Instant::now();
        let mut worst = Duration::ZERO;
        while start.elapsed() < Duration::from_millis(1500) {
            let t = Instant::now();
            e.tick();
            e.render_frame();
            worst = worst.max(t.elapsed());
            std::thread::sleep(Duration::from_millis(5));
        }
        eval(&mut e, "got.length = 0; j.contentWindow.postMessage('lives', '*')");
        e.handle_event(Event::MouseDown(320.0, 10.0));
        e.handle_event(Event::MouseUp(320.0, 10.0));
        e.handle_event(Event::KeyDown("a".into()));
        e.handle_event(Event::Text("a".into()));
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end && !eval(&mut e, "got.join()").contains("beside lives") {
            aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 50);
            e.tick();
        }
        println!("[cap] {name}: the page's longest turn {worst:?}, letters {}, contexts {}", eval(&mut e, "got.length"), frames::all().len());
        assert_eq!(eval(&mut e, "t.value + ' ' + got.includes('null beside lives')"), "a true", "{name}");
        assert!(frames::with_post(|p| p.hub.engines()) <= aether::frame_mail::MAX_ENGINES && frames::all().len() <= frames::MAX_CONTEXTS + 1, "{name}");
        assert!(lines() <= 600, "{name}: {} lines", lines());
        eval(&mut e, "k.remove()");
    }
}

/// Boxes in boxes, more than any page has by accident: the frame may show what it can, the program goes on. A stack that is full
/// ends the process and not the thread, so it is another process that tries.
#[test]
#[ignore = "LEDGER SR2051: boxes nested 3,000 deep in a frame, or 20,000 deep in a page, end the whole program"]
fn i_boxes_in_boxes_do_not_end_the_program() {
    const IN: &str = "CONFORM_NESTED";
    if let Ok(which) = std::env::var(IN) {
        let deep = |n: usize| "<div>".repeat(n) + "x";
        let body = if which == "frame" { format!("<iframe sandbox=allow-scripts srcdoc=\"<script>1</script>{}\"></iframe>", deep(3000)) } else { deep(20_000) };
        std::thread::Builder::new().stack_size(64 << 20).spawn(move || assert_eq!(eval(&mut load(&body), "1"), "1")).unwrap().join().unwrap();
        return;
    }
    let ends: Vec<&str> = ["frame", "page"]
        .into_iter()
        .filter(|which| {
            let me = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "i_boxes_in_boxes_do_not_end_the_program", "--include-ignored"]).env(IN, which).output().unwrap();
            !me.status.success()
        })
        .collect();
    assert!(ends.is_empty(), "the program ended by nested boxes in a {ends:?}");
}

/// A port that is given away takes with it what was sent to it (HTML 9.4.3, 9.4.5: its message queue moves along), however far that
/// had come. Written so that no engine's pace decides: the message is on its way when the port goes, always.
#[test]
fn c_a_port_takes_its_messages_along() {
    let f = attr("<script>onmessage = e => { e.ports[0].onmessage = m => top.postMessage('the port heard ' + m.data, '*'); top.postMessage('has it', '*') }</script>");
    let mut e = load(&format!("<iframe id=i sandbox=allow-scripts srcdoc=\"{f}\"></iframe>"));
    eval(&mut e, "got.length = 0; var c = new MessageChannel(); c.port1.postMessage('one'); c.port1.postMessage('two'); i.contentWindow.postMessage(1, '*', [c.port2]); c.port1.postMessage('three'); 0");
    let end = Instant::now() + Duration::from_secs(30);
    while !eval(&mut e, "got.join()").contains("three") {
        assert!(Instant::now() < end, "waited for the last message: {}", eval(&mut e, "got.join()"));
        quiet(&mut e);
    }
    assert_eq!(eval(&mut e, "got.join()"), "null has it,null the port heard one,null the port heard two,null the port heard three");
}
