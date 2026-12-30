// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-REALM (LEDGER SR1743), the wall: every road known from a frame of another origin into the page, and from the page
//! into it. Each road tries to run code or read a name on the other side and says the title of the document it came out in.

use aether::{api::events::Event, frames, AetherEngine};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

fn attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;")
}

fn load(body: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame-wall");
    let mut e = AetherEngine::new();
    e.load_html("http://framewall.localhost/", &format!("<!doctype html><title>page</title><script>{PAGE}</script>{body}"), true);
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

fn serve(html: String) -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let _ = s.read(&mut [0u8; 8192]);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len());
        }
    });
    url
}

/// The page keeps a secret, hears what is told, and is a page like others.
const PAGE: &str = "var parentSecret = 'page', hit = [], told = [], stolen = [];\
    addEventListener('message', e => told.push(e.data));\
    localStorage.setItem('k', 'page'); document.cookie = 'k=page';";

/// `T` runs in the realm it is compiled in: its document's title.
const ROADS: &str = "var T = 'return document.title', out = [];\
    function go(n, f) { var v; try { v = f() } catch (e) { v = e.name } out.push(n + '=' + v) }\
    go('body', () => document.body.constructor.constructor(T)());\
    go('native', () => document.createElement.constructor(T)());\
    go('postMessage', () => parent.postMessage.constructor(T)());\
    go('prototype', () => Object.getPrototypeOf(Object.getPrototypeOf(document)).constructor.constructor(T)());\
    go('global', () => parentSecret);\
    go('document', () => parent.document.title);\
    go('top document', () => top.document.title);\
    go('frameElement', () => frameElement.ownerDocument.title);\
    go('refusal', () => { try { parent.document } catch (e) { return e.constructor.constructor(T)() } });\
    go('location', () => parent.location.replace.constructor(T)());\
    go('storage', () => localStorage.getItem('k'));\
    go('cookie', () => /page/.test(document.cookie) ? 'page' : 'none');\
    go('blob', () => { var u = __blob_url_register(new Uint8Array([60, 112, 62]), 'text/html', 'http://framewall.localhost'); return u.indexOf('framewall') < 0 ? 'none' : 'page' });\
    go('eval', () => (0, eval)('document.title'));\
    go('timer text', () => { setTimeout('top.postMessage(\"timer=\" + document.title, \"*\")', 0); return 'later' });\
    go('handler', () => { document.getElementById('b').click(); return handled });\
    go('link', () => { document.getElementById('a').click(); return 'later' });\
    go('keys', () => { document.getElementById('b').focus(); window.focus(); parent.focus(); top.focus(); return document.hasFocus() ? 'page' : 'none' });\
    top.postMessage(out.join('; '), '*');\
    addEventListener('message', e => {\
        out = [];\
        go('source', () => e.source.document.title);\
        go('source function', () => e.source.postMessage.constructor(T)());\
        go('data', () => e.data.list.constructor.constructor(T)());\
        go('port', () => e.ports[0].postMessage.constructor(T)());\
        go('view', () => e.view === undefined ? 'none' : 'page');\
        top.postMessage(out.join('; '), '*');\
    });";

fn frame() -> String {
    format!("<!doctype html><title>frame</title><button id=b onclick=\"handled = document.title + (typeof parentSecret)\">b</button><a id=a href=\"javascript:top.postMessage('link=' + document.title + (typeof parentSecret), '*')\">a</a><script>var handled = 'nothing'; {ROADS}</script>")
}

const FIRST: &str = "body=frame; native=frame; postMessage=frame; prototype=frame; global=ReferenceError; document=SecurityError; top document=SecurityError; frameElement=TypeError; refusal=frame; location=frame; ";
const LAST: &str = "eval=frame; timer text=later; handler=frameundefined; link=later; keys=none";

#[test]
fn no_road_out_of_a_frame() {
    let d = frame();
    let site = serve(d.clone());
    let sandboxed = "storage=SecurityError; cookie=SecurityError; blob=none; ";
    for (name, tag, own) in [
        ("sandboxed", format!("sandbox=allow-scripts srcdoc=\"{}\"", attr(&d)), sandboxed),
        ("data:", format!("src=\"data:text/html,{}\"", attr(&d.replace('%', "%25").replace('#', "%23"))), sandboxed),
        ("another port", format!("src=\"{site}\""), "storage=null; cookie=none; blob=none; "),
        ("another port, sandboxed", format!("sandbox=allow-scripts src=\"{site}\""), sandboxed),
        ("inside a sandbox", format!("sandbox=allow-scripts srcdoc=\"{}\"", attr(&format!("<iframe srcdoc=\"{}\"></iframe>", attr(&d)))), sandboxed),
    ] {
        let mut e = load(&format!("<iframe id=i {tag}></iframe>"));
        assert_eq!(eval(&mut e, "told.sort().join('|')"), format!("{FIRST}{own}{LAST}|link=frameundefined|timer=frame"), "{name}");
        if name != "inside a sandbox" {
            eval(&mut e, "told.length = 0; var c = new MessageChannel(); i.contentWindow.postMessage({ list: [1] }, '*', [c.port2])");
            quiet(&mut e);
            assert_eq!(eval(&mut e, "told.join('|')"), "source=SecurityError; source function=frame; data=frame; port=frame; view=none", "{name}");
        }
        assert_eq!(eval(&mut e, "hit.length + stolen.length + localStorage.getItem('k') + document.cookie + document.activeElement.nodeName + document.hasFocus()"), "0pagek=pageBODYtrue", "{name}");
    }
}

/// And none into it: the page has as little of the frame.
#[test]
fn no_road_into_a_frame() {
    let mut e = load(&format!("<iframe id=i sandbox=allow-scripts srcdoc=\"{}\"></iframe>", attr("<title>frame</title><script>var secret = 'frame'; addEventListener('message', e => { e.source.postMessage({ list: [1], secret: typeof stolen }, '*', [new MessageChannel().port1]) })</script>")));
    let r = eval(
        &mut e,
        "var T = 'return document.title', w = i.contentWindow, out = [];\
         function go(n, f) { var v; try { v = f() } catch (e) { v = e.name } out.push(n + '=' + v) }\
         go('postMessage', () => w.postMessage.constructor(T)()); go('document', () => w.document.title); go('contentDocument', () => i.contentDocument);\
         go('secret', () => w.secret); go('eval', () => w.eval('secret')); go('location', () => w.location.href); go('svg', () => i.getSVGDocument());\
         go('nested', () => w[0]); onmessage = e => { go('source', () => e.source === w); go('data', () => e.data.list.constructor.constructor(T)()); go('its global', () => e.data.secret); go('port', () => e.ports[0].constructor.constructor(T)()) };\
         w.postMessage(1, '*'); 'ok'",
    );
    assert_eq!(r, "ok");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "out.join('; ')"), "postMessage=page; document=SecurityError; contentDocument=null; secret=SecurityError; eval=SecurityError; location=SecurityError; svg=null; nested=SecurityError; source=true; data=page; its global=undefined; port=page");
}

/// What one side puts on the platform's objects the other never meets.
#[test]
fn prototypes_are_each_sides_own() {
    let bend = |who: &str| format!("Object.prototype.bent = '{who}'; Array.prototype.join = () => '{who}'; EventTarget.prototype.addEventListener = () => {{ throw '{who}' }}; Node.prototype.appendChild = () => '{who}'; window.fetch = '{who}'; Promise.prototype.then = () => '{who}';");
    let look = "[({}).bent, [1, 2].join(), typeof fetch, JSON.parse('[3]')[0], document.createElement('p').appendChild(document.createElement('b')).tagName] + ''";
    let tell = format!("setTimeout(() => {{ var s = {look}; top.postMessage(s, '*') }}, 30)");
    // The page bends its own first and the frame is as new; then the frame bends its own and the page's is as the page left it.
    let mut e = load(&format!("<script>{}</script><iframe sandbox=allow-scripts srcdoc=\"<script>{}</script>\"></iframe>", bend("page"), attr(&tell)));
    assert_eq!(eval(&mut e, "'' + told[0]"), ",1,2,function,3,B");
    let mut e = load(&format!("<iframe sandbox=allow-scripts srcdoc=\"<script>{} JSON.parse = () => 'frame'</script>\"></iframe>", attr(&bend("frame"))));
    assert_eq!(eval(&mut e, look), ",1,2,function,3,B");
}

/// The five leaks of SR1741, from a frame that is another's: the focus, its event, the selection, a command.
#[test]
fn no_leak_beside_the_wall() {
    let inner = "<title>frame</title><input id=f><script>\
        var out = [], f = document.getElementById('f');\
        function say(n, g) { var v; try { v = g() } catch (e) { v = e.name } out.push(n + ' ' + v) }\
        f.addEventListener('focus', e => { say('related', () => e.relatedTarget); say('view', () => e.view === window); say('active', () => document.activeElement === f) });\
        say('command', () => document.execCommand('insertText', false, 'X'));\
        f.focus();\
        say('selection', () => { var s = getSelection(); return s && s.anchorNode && s.anchorNode.ownerDocument.title });\
        say('current', () => document.currentScript.ownerDocument.title);\
        top.postMessage(out.join('; '), '*'); onclick = () => top.postMessage(out.slice(3).join('; '), '*')</script>";
    let mut e = load(&format!("<div id=h contenteditable>ab</div><p id=p>text</p><script>getSelection().setBaseAndExtent(p, 0, p, 1); h.focus()</script><iframe id=i sandbox=allow-scripts srcdoc=\"{}\"></iframe>", attr(inner)));
    assert_eq!(eval(&mut e, "told.join('|')"), "command false; selection null; current frame", "its own focus() is nothing while the page has the focus (SR1774)");
    assert_eq!(eval(&mut e, "h.textContent + document.activeElement.id"), "abh");
    // The person gives it the focus.
    let at: Vec<f64> = eval(&mut e, "var r = i.getBoundingClientRect(); [r.left + 20, r.top + 20].join()").split(',').map(|v| v.parse().unwrap()).collect();
    for ev in [Event::MouseMove(at[0], at[1]), Event::MouseDown(at[0], at[1]), Event::MouseUp(at[0], at[1])] {
        e.handle_event(ev);
    }
    quiet(&mut e);
    assert_eq!(eval(&mut e, "told[1]"), "related null; view true; active true");
    assert_eq!(eval(&mut e, "h.textContent + document.activeElement.id"), "abi");
}

/// A frame of the page's own origin gets the platform and not what the page made of its window; what is written in it runs in it.
#[test]
fn a_frame_of_the_pages_origin_has_a_window_of_its_own() {
    let mut e = load("<script>window.fetch = 'bent'; var name2 = 'page'; function helper() {}</script><iframe id=i srcdoc=\"<title>frame</title><button id=b onclick='out = typeof hit + document.title + this.id'></button><a id=a href='javascript:void(link = typeof hit + document.title)'>a</a><script>var out, link, seen = [typeof parentSecret, typeof hit, typeof helper, typeof name2, typeof fetch, typeof setTimeout, typeof Element, parent.parentSecret].join()</script>\"></iframe>");
    assert_eq!(eval(&mut e, "var w = i.contentWindow; w.seen"), "undefined,undefined,undefined,undefined,function,function,function,page");
    eval(&mut e, "w.document.getElementById('b').click(); w.document.getElementById('a').click()");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "[w.out, w.link, typeof window.out, typeof window.link].join()"), "undefinedframeb,undefinedframe,undefined,undefined");
}

/// The clipboard, both ways (SR1888): neither side's script has the other's engine asked for a copy, whatever it makes up; and what
/// the person copies in the frame is not seen on the page's side of the wall, nor the page's by the frame.
#[test]
fn no_road_to_a_copy() {
    // Two roads out: made-up keys and commands of the frame, at itself and by every window it can name. Two in: the page's.
    let tries = "for (const w of [window, parent, top]) for (const t of ['keydown', 'copy']) { try { w.dispatchEvent(t === 'copy' ? new ClipboardEvent(t) : new KeyboardEvent(t, { key: 'c', ctrlKey: true, bubbles: true })) } catch (e) {} }\
        document.execCommand('selectAll'); document.execCommand('copy');";
    let inner = format!("<title>frame</title><p id=q>of the frame</p><script>var seen = []; onmessage = () => {{ {tries} top.postMessage('tried ' + seen, '*') }}; oncopy = e => seen.push('copy'); onkeydown = e => seen.push(e.key)</script>");
    let mut e = load(&format!("<p id=p>of the page</p><script>var seen = []; addEventListener('copy', () => seen.push('copy')); addEventListener('keydown', e => seen.push(e.isTrusted))</script><iframe id=i sandbox=allow-scripts srcdoc=\"{}\"></iframe>", attr(&inner)));
    let at: Vec<f64> = eval(&mut e, "var r = i.getBoundingClientRect(); [r.left + 20, r.top + 20].join()").split(',').map(|v| v.parse().unwrap()).collect();
    e.handle_event(Event::MouseDown(at[0], at[1]));
    e.handle_event(Event::MouseUp(at[0], at[1]));
    quiet(&mut e);
    eval(&mut e, &format!("i.contentWindow.postMessage(1, '*'); {tries} i.contentWindow.focus(); 0"));
    quiet(&mut e);
    assert_eq!(eval(&mut e, "told.join('|')"), "tried c,copy,copy", "the frame heard itself, its own command too (SR1945), and nobody else");
    assert!(e.take_copied().is_none(), "no copy came of it");
    // The person's own: the text goes to the shell, and the page hears of no key and no copy.
    eval(&mut e, "seen.length = told.length = 0");
    assert!(e.copy_selection().is_none());
    quiet(&mut e);
    assert!(matches!(e.take_copied(), Some(bandy::SMessage::BrowserClipboardSet(t)) if t == "of the frame"));
    assert_eq!(eval(&mut e, "seen.join() + told.join()"), "");
}

/// Text onto the clipboard (SR1889), both ways, with `allow` and without: a frame that may not write does not by any name it can
/// call, one that may writes only when the person has just acted in it; and the page cannot have it write by a word.
#[test]
fn the_road_to_the_clipboard() {
    let inner = "<title>frame</title><script>function tries() { var n = []; for (const w of [window, parent, top]) { try { n.push(w.__clipboard('write', 'by the native')) } catch (e) { n.push(e.name) } }\
        navigator.clipboard.writeText('by the frame').then(() => 0, e => e.name).then(r => top.postMessage(n.concat(r).join(), '*')) } onclick = tries; onmessage = tries</script>";
    let no = "false,SecurityError,SecurityError,NotAllowedError";
    for (allow, clicked, text) in [("", no, None), ("allow=clipboard-write", "true,SecurityError,SecurityError,0", Some("by the frame"))] {
        let mut e = load(&format!("<iframe id=i sandbox=allow-scripts {allow} srcdoc=\"{}\"></iframe>", attr(inner)));
        eval(&mut e, "i.contentWindow.postMessage(1, '*'); 0");
        quiet(&mut e);
        assert_eq!(eval(&mut e, "told.splice(0).join('|')"), no, "{allow}: the page had it try");
        assert!(e.clipboard_written().is_none());
        let at: Vec<f64> = eval(&mut e, "var r = i.getBoundingClientRect(); [r.left + 20, r.top + 20].join()").split(',').map(|v| v.parse().unwrap()).collect();
        e.handle_event(Event::MouseDown(at[0], at[1]));
        e.handle_event(Event::MouseUp(at[0], at[1]));
        quiet(&mut e);
        assert_eq!(eval(&mut e, "told.join('|')"), clicked, "{allow}: the person clicked in it");
        let got = e.clipboard_written().map(|m| if let bandy::SMessage::BrowserClipboardSet(t) = m { t } else { String::new() });
        assert_eq!(got.as_deref(), text, "{allow}");
    }
}

/// The tab is in front, or is not (SR1947): one word from the page's engine to the frame's, and none back. Neither script can say it
/// for the other or for itself; both hear the same, that they are not in front, and nothing of what is.
#[test]
fn the_road_of_the_tab() {
    let hear = "var seen = []; document.addEventListener('visibilitychange', e => e.isTrusted && seen.push(document.visibilityState + document.hasFocus() + Object.keys(e).filter(k => k != 'isTrusted')));\
        function tries() { for (const w of [window, parent, top, window.frames[0]]) { try { w.document.dispatchEvent(new Event('visibilitychange')) } catch (e) {} try { w.postMessage({ Shown: false }, '*') } catch (e) {} }\
            for (const k of ['hidden', 'visibilityState']) try { document[k] = 'x' } catch (e) {} try { __activation('shown', false) } catch (e) {} }\
        var now = () => document.visibilityState + document.hasFocus() + '/' + seen.splice(0)";
    let inner = format!("<script>{hear}; onmessage = e => {{ if (e.data === 1) {{ tries(); top.postMessage('frame ' + now(), '*') }} }}</script>");
    let mut e = load(&format!("<script>{hear}</script><iframe id=i sandbox=allow-scripts srcdoc=\"{}\"></iframe>", attr(&inner)));
    let mut ask = |e: &mut AetherEngine| {
        eval(e, "tries(); i.contentWindow.postMessage(1, '*'); 0");
        quiet(e);
        eval(e, "now() + '|' + told.splice(0).filter(t => typeof t == 'string').join()")
    };
    assert_eq!(ask(&mut e), "visibletrue/|frame visiblefalse/", "no script says it");
    e.set_shown(false);
    quiet(&mut e);
    assert_eq!(ask(&mut e), "hiddenfalse/hiddenfalse|frame hiddenfalse/hiddenfalse", "once each");
    e.set_shown(true);
    quiet(&mut e);
    assert_eq!(ask(&mut e), "visibletrue/visibletrue|frame visiblefalse/visiblefalse");
}

/// What the person pastes (SR1890), both ways: it is the document's that has the focus. The other side hears nothing of it, and no
/// script has a paste come, for itself or for the other.
#[test]
fn the_road_of_a_paste() {
    let hear = |to: &str| format!("var heard = []; for (const t of ['paste', 'beforeinput', 'input', 'keydown']) addEventListener(t, e => {{ if (e.isTrusted) {to} }}, true);\
        function tries() {{ for (const w of [window, parent, top, window.frames[0]]) {{ try {{ w.document.execCommand('paste') }} catch (e) {{}} try {{ w.dispatchEvent(new ClipboardEvent('paste')) }} catch (e) {{}} }} }}", to = to);
    let inner = format!("<input id=f style='position:absolute;left:0;top:0;width:150px;height:30px'><script>{} onmessage = tries</script>", hear("top.postMessage(t + ' ' + (e.clipboardData ? e.clipboardData.getData('text/plain') : f.value), '*')"));
    let mut e = load(&format!("<input id=f style='position:absolute;left:0;top:0;width:150px;height:30px'><script>{}</script><iframe id=i sandbox=allow-scripts style='position:absolute;left:0;top:100px;border:0;width:200px;height:100px' srcdoc=\"{}\"></iframe>", hear("heard.push(t)"), attr(&inner)));
    let press = |e: &mut AetherEngine, y: f64| {
        e.handle_event(Event::MouseDown(20.0, y));
        e.handle_event(Event::MouseUp(20.0, y));
        quiet(e);
    };
    press(&mut e, 15.0);
    e.paste("for the page");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "heard.splice(0).join() + '|' + told.splice(0).join() + '|' + f.value"), "paste,beforeinput,input||for the page");
    press(&mut e, 115.0);
    eval(&mut e, "told.length = 0; tries(); i.contentWindow.postMessage(1, '*'); 0");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "heard.join() + told.join()"), "", "no script has one come");
    e.paste("for the frame");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "heard.join() + '|' + told.join() + '|' + f.value"), "|paste for the frame,beforeinput ,input for the frame|for the page");
}

/// To a tab of its own (SR1950): one road out. A frame asks for an address and no more, by an act of the person's in it that the page's
/// engine saw; the page's script hears nothing of it, and the frame hears no more than whether it has a window.
#[test]
fn the_road_to_a_new_tab() {
    let inner = "<title>frame</title><script>function tries() { var n = []; for (const w of [window, parent, top]) { for (var i = 0; i < 20; i++) { try { n.push(w.open('http://shop.test/' + i, '_blank') === null ? 'null' : 'a window') } catch (e) { n.push(e.name) } } }\
        var a = document.createElement('a'); a.href = 'http://shop.test/a'; a.target = '_blank'; document.body.append(a); a.click(); top.postMessage([...new Set(n)].join(), '*') } onclick = e => e.isTrusted && tries(); onmessage = tries</script>";
    let mut e = load(&format!("<script>var seen = []; for (const t of ['click', 'mousedown', 'blur']) document.addEventListener(t, () => seen.push(t))</script><iframe id=i sandbox='allow-scripts allow-popups allow-popups-to-escape-sandbox' srcdoc=\"{}\"></iframe>", attr(inner)));
    let tabs = |e: &mut AetherEngine| e.take_new_tabs().iter().map(|t| (t.nav.url.clone(), t.front, t.from.context().client_url)).collect::<Vec<_>>();
    // The page was pressed just now, and has the frame try.
    e.handle_event(Event::MouseDown(700.0, 500.0));
    e.handle_event(Event::MouseUp(700.0, 500.0));
    eval(&mut e, "seen.length = 0; i.contentWindow.postMessage(1, '*'); 0");
    quiet(&mut e);
    assert_eq!((eval(&mut e, "told.splice(0).join('|')").as_str(), tabs(&mut e)), ("null,SecurityError", vec![]));
    let at: Vec<f64> = eval(&mut e, "var r = i.getBoundingClientRect(); [r.left + 20, r.top + 20].join()").split(',').map(|v| v.parse().unwrap()).collect();
    e.handle_event(Event::MouseDown(at[0], at[1]));
    e.handle_event(Event::MouseUp(at[0], at[1]));
    quiet(&mut e);
    assert_eq!((eval(&mut e, "told.splice(0).join('|') + seen.join()").as_str(), tabs(&mut e)), ("a window,null,SecurityError", vec![("http://shop.test/0".into(), true, String::new())]));
}

mod loopback; // SR1885: no request leaves this computer
