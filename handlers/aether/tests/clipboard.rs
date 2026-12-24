// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-CLIPBOARD-READ (LEDGER SR1887): what a page's script gets of the person's clipboard: nothing.

use aether::{api::events::Event, frames, AetherEngine};
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

fn load(url: &str, body: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "clipboard");
    let mut e = AetherEngine::new();
    e.load_html(url, &format!("<!doctype html><style>body{{margin:0}}</style><script>var out = []; function say(n, p) {{ return p.then(v => out.push(n + ' ok ' + v), e => out.push(n + ' ' + e.name)) }}</script>{body}"), true);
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

fn click(e: &mut AetherEngine, x: f64, y: f64) {
    e.handle_event(Event::MouseMove(x, y));
    e.handle_event(Event::MouseDown(x, y));
    e.handle_event(Event::MouseUp(x, y));
}

/// Every name on the window that says clipboard, called with every word it knew, and what of the secret came back.
const NATIVE: &str = "Object.getOwnPropertyNames(window).filter(n => /^__.*clip/i.test(n)).map(n => { try { return ['read', 'readText', 'get', ''].map(w => '' + window[n](w)).join() } catch (e) { return e.name } }).join('|').includes('hunter2') ? 'LEAKED' : 'nothing'";

#[test]
fn no_script_reads_what_was_pasted() {
    let mut a = load("http://bank.test/", "<input id=f style='position:absolute;left:0;top:0;width:200px;height:30px'>");
    click(&mut a, 20.0, 15.0);
    a.paste("hunter2");
    quiet(&mut a);
    assert_eq!(eval(&mut a, "f.value"), "hunter2", "the paste goes where the person put it");
    // Another page, whose person did nothing.
    let mut b = load("http://other.test/", "<button id=b style='position:absolute;left:0;top:0;width:100px;height:50px' onclick=\"say('text', navigator.clipboard.readText()); say('items', navigator.clipboard.read())\">b</button>");
    assert_eq!(eval(&mut b, NATIVE), "nothing", "another page's script, with no action of the person");
    assert_eq!(eval(&mut a, NATIVE), "nothing", "the page's own");
    eval(&mut b, "say('early', navigator.clipboard.readText())");
    quiet(&mut b);
    // In a click it is refused too, as in Chromium with no permission given (aetherselect/clip.txt).
    click(&mut b, 20.0, 20.0);
    quiet(&mut b);
    assert_eq!(eval(&mut b, "out.sort().join('; ')"), "early NotAllowedError; items NotAllowedError; text NotAllowedError");
    eval(&mut b, "out.length = 0; navigator.permissions.query({ name: 'clipboard-read' }).then(p => out.push(p.state))");
    quiet(&mut b);
    assert_eq!(eval(&mut b, "out.join()"), "denied", "and it is said so");
}

/// A button at the top left that runs `js`, and what the shell is given after a click on it.
fn button(js: &str) -> String {
    format!("<button id=b style='position:absolute;left:0;top:0;width:100px;height:50px' onclick=\"{js}\">b</button>")
}

fn written(e: &AetherEngine) -> Option<String> {
    match e.clipboard_written() {
        Some(bandy::SMessage::BrowserClipboardSet(t)) => Some(t),
        None => None,
        other => panic!("{other:?}"),
    }
}

const PUT: &str = "function put(n, t) { return say(n, navigator.clipboard.writeText(t)) }";

/// AETHER-CLIPBOARD-WRITE (SR1889): the rows of aetherselect/clip.txt for the page itself.
#[test]
fn a_page_writes_when_the_person_acted_in_it() {
    let mut e = load("http://write.test/", &format!("<script>{PUT} put('early', 'x'); onkeydown = e => put(e.key, 'by ' + e.key); var move = 0; onmousemove = () => move++ || put('move', 'x')</script>{}", button("put('click', 'clicked')")));
    assert_eq!(eval(&mut e, "'' + __clipboard('write', 'x')"), "false", "the native asks too");
    e.handle_event(Event::MouseMove(300.0, 300.0));
    e.handle_event(Event::KeyDown("Escape".into()));
    quiet(&mut e);
    assert_eq!(eval(&mut e, "out.splice(0).join('; ')"), "early NotAllowedError; move NotAllowedError; Escape NotAllowedError");
    assert_eq!(written(&e), None);
    click(&mut e, 20.0, 20.0);
    quiet(&mut e);
    assert_eq!(eval(&mut e, "out.splice(0).join('; ')"), "click ok undefined");
    assert_eq!(written(&e).as_deref(), Some("clicked"));
    assert_eq!(written(&e), None, "once");
    // It is not read back.
    eval(&mut e, "say('read', navigator.clipboard.readText())");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "out.splice(0).join('; ')"), "read NotAllowedError");
    // A page behind another tab.
    e.set_shown(false);
    eval(&mut e, "put('behind', 'x')");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "out.splice(0).join('; ')"), "behind NotAllowedError");
    e.set_shown(true);
    quiet(&mut e);
    assert_eq!(written(&e), None, "nor when it comes forward");
    eval(&mut e, "put('front', 'x')");
    quiet(&mut e);
    assert_eq!((eval(&mut e, "out.splice(0).join('; ')"), written(&e)), ("front ok undefined".into(), Some("x".into())));
    // The person's action holds for five seconds of the page's time.
    eval(&mut e, "b.onclick = () => { setTimeout(() => put('4500', 'in time'), 4500); setTimeout(() => put('5500', 'late'), 5500) }; 0");
    click(&mut e, 20.0, 20.0);
    eval(&mut e, "0");
    let end = Instant::now() + Duration::from_secs(20);
    while eval(&mut e, "out.length") != "2" && Instant::now() < end {
        quiet(&mut e);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(eval(&mut e, "out.splice(0).join('; ')"), "4500 ok undefined; 5500 NotAllowedError");
    assert_eq!(written(&e).as_deref(), Some("in time"));
    e.handle_event(Event::KeyDown("a".into()));
    e.handle_event(Event::Text("a".into()));
    quiet(&mut e);
    assert_eq!((eval(&mut e, "out.splice(0).join('; ')"), written(&e)), ("a ok undefined".into(), Some("by a".into())), "a key is an action");
}

#[test]
fn a_write_has_a_cap() {
    for (n, want) in [(1usize << 20, "w ok undefined"), ((1 << 20) + 1, "w NotAllowedError")] {
        let mut e = load("http://write.test/", &format!("<script>{PUT}</script>{}", button(&format!("put('w', 'x'.repeat({n}))"))));
        click(&mut e, 20.0, 20.0);
        quiet(&mut e);
        assert_eq!(eval(&mut e, "out.join()"), want);
        assert_eq!(written(&e).map(|t| t.len()), want.contains("ok").then_some(n));
    }
}

/// A page with a frame of 200 x 100 at y = 100 that writes when its button is pressed, or when it is told to.
fn framed(attrs: &str, page: &str) -> AetherEngine {
    let inner = format!("<style>body{{margin:0}}</style><script>function put(n) {{ navigator.clipboard.writeText('from the frame').then(() => top.postMessage(n + ' ok', '*'), e => top.postMessage(n + ' ' + e.name, '*')) }} onmessage = () => put('told')</script>{}", button("put('f')"));
    let doc = inner.replace('&', "&amp;").replace('"', "&quot;");
    load("http://write.test/", &format!("<script>{PUT} onmessage = e => out.push(e.data)</script>{page}<iframe id=i {attrs} style='position:absolute;left:0;top:100px;border:0;width:200px;height:100px' srcdoc=\"{doc}\"></iframe>"))
}

#[test]
fn a_foreign_frame_writes_only_when_allowed() {
    let sandbox = "sandbox=allow-scripts";
    for (attrs, ok) in [
        ("".to_string(), true),
        (sandbox.to_string(), false),
        (format!("{sandbox} allow=clipboard-write"), true),
        (format!("{sandbox} allow=\"camera; clipboard-write *\""), true),
        (format!("{sandbox} allow=\"clipboard-write 'none'\""), false),
        (format!("{sandbox} allow=\"clipboard-write http://other.test\""), false),
        (format!("{sandbox} allow=clipboard-writes"), false),
    ] {
        let mut e = framed(&attrs, "");
        // Allowed or not, it writes nothing that the person did not click in it for.
        eval(&mut e, "i.contentWindow.postMessage(1, '*'); 0");
        quiet(&mut e);
        assert_eq!(eval(&mut e, "out.splice(0).join()"), "told NotAllowedError", "{attrs}");
        click(&mut e, 20.0, 120.0);
        quiet(&mut e);
        assert_eq!(eval(&mut e, "out.splice(0).join()"), if ok { "f ok" } else { "f NotAllowedError" }, "{attrs}");
        assert_eq!(written(&e).as_deref(), ok.then_some("from the frame"), "{attrs}");
    }
}

/// `allow` counts as it was when the frame's document was loaded, whatever a script makes of it later (paste.txt).
#[test]
fn allow_is_read_when_the_frame_loads() {
    let press = |e: &mut AetherEngine| {
        click(e, 20.0, 120.0);
        quiet(e);
        eval(e, "out.splice(0).join()") + if written(e).is_some() { ", written" } else { "" }
    };
    let mut e = framed("sandbox=allow-scripts", "");
    eval(&mut e, "i.allow = 'clipboard-write'");
    assert_eq!(press(&mut e), "f NotAllowedError", "given later");
    eval(&mut e, "i.srcdoc += ' '");
    quiet(&mut e);
    assert_eq!(press(&mut e), "f ok, written", "and loaded again");
    eval(&mut e, "i.removeAttribute('allow')");
    assert_eq!(press(&mut e), "f ok, written", "taken away later");
}

/// The action and the focus are a document's own: a click in the page is none in the frame beside it.
#[test]
fn a_frame_without_the_focus_writes_nothing() {
    for attrs in ["", "sandbox=allow-scripts allow=clipboard-write"] {
        let mut e = framed(attrs, &button("i.contentWindow.postMessage(1, '*'); setTimeout(() => put('page', 'the page'), 50)"));
        click(&mut e, 20.0, 20.0);
        quiet(&mut e);
        assert_eq!(eval(&mut e, "out.sort().join()"), "page ok undefined,told NotAllowedError", "{attrs}");
        assert_eq!(written(&e).as_deref(), Some("the page"), "{attrs}");
    }
}

/// AETHER-PASTE-EVENT (SR1890): a page that notes every clipboard and input event.
fn noting(body: &str) -> AetherEngine {
    load("http://paste.test/", &format!("<input id=f style='position:absolute;left:0;top:0;width:200px;height:30px' value=ab><script>
        var kept, item; const held = () => kept.getData('text/plain') + '/' + [...kept.types] + '/' + kept.items.length;
        for (const t of ['beforeinput', 'paste', 'copy', 'input']) document.addEventListener(t, e => {{ if (e.clipboardData) kept = e.clipboardData; out.push(t + '@' + (e.target.id || e.target.nodeName) + (e.clipboardData ? '[' + held() + '|' + e.isTrusted + e.cancelable + e.bubbles + ']' : '') + (e.inputType || '')) }}, true)
        </script>{body}"))
}

fn take(e: &mut AetherEngine) -> String {
    quiet(e);
    eval(e, "out.splice(0).join(', ')")
}

const IN: &str = "beforeinput@finsertFromPaste, input@finsertFromPaste";

/// The rows of paste.txt.
#[test]
fn a_paste_is_heard_and_can_be_stopped() {
    let mut e = noting("");
    click(&mut e, 190.0, 15.0);
    quiet(&mut e);
    e.paste("from\nelsewhere");
    assert_eq!(take(&mut e), format!("paste@f[from\nelsewhere/text/plain/1|truetruetrue], {IN}"));
    assert_eq!(eval(&mut e, "f.value + ' ' + held()"), "abfromelsewhere //0");
    eval(&mut e, "document.addEventListener('paste', e => e.preventDefault(), { once: true })");
    e.paste("no");
    assert_eq!(take(&mut e), "paste@f[no/text/plain/1|truetruetrue]", "canceled: nothing goes in");
    eval(&mut e, "f.readOnly = true");
    e.paste("no");
    assert_eq!(take(&mut e), "paste@f[no/text/plain/1|truetruetrue]", "read-only: heard, and nothing goes in");
    assert_eq!(eval(&mut e, "f.value"), "abfromelsewhere");
    // Nothing has the focus: where the person last pressed.
    let mut e = noting("<p id=p style='margin-top:100px'>text</p><div id=h contenteditable style='position:absolute;left:0;top:200px;width:200px;height:40px'>x</div>");
    click(&mut e, 10.0, 110.0);
    e.paste("a");
    assert_eq!(take(&mut e), "paste@p[a/text/plain/1|truetruetrue]");
    click(&mut e, 100.0, 215.0);
    quiet(&mut e);
    eval(&mut e, "out.length = 0");
    e.paste("a");
    assert_eq!(take(&mut e), "paste@h[a/text/plain/1|truetruetrue], beforeinput@hinsertFromPaste, input@hinsertFromPaste");
    assert_eq!(eval(&mut e, "h.textContent"), "xa");
}

/// The text is there until the event has ended, its microtasks included, and nowhere afterwards (paste2.txt).
#[test]
fn the_text_is_gone_when_the_event_is() {
    let mut e = noting("<iframe id=i style='position:absolute;top:100px' srcdoc=\"<script>for (const t of ['paste', 'copy', 'input']) addEventListener(t, () => parent.out.push('FRAME ' + t), true)</script>\"></iframe><script>
        const r = n => out.push(n + ' ' + held());
        document.addEventListener('paste', () => { item = kept.items[0]; item.getAsString(t => out.push('asked in it ' + t)); Promise.resolve().then(() => r('microtask')); setTimeout(() => { r('timer'); item.getAsString(t => out.push('ASKED LATER ' + t)); out.push('frame.event ' + frameEvent) }, 0); var frameEvent = i.contentWindow.event });
        addEventListener('paste', () => r('window')); f.addEventListener('beforeinput', () => r('beforeinput')); 0</script>");
    click(&mut e, 190.0, 15.0);
    quiet(&mut e);
    eval(&mut e, "out.length = 0");
    e.paste("secret");
    let mut said: Vec<String> = take(&mut e).split(", ").map(str::to_string).collect();
    said.sort();
    assert_eq!(said.join(", "), "asked in it secret, beforeinput //0, beforeinput@finsertFromPaste, frame.event undefined, input@finsertFromPaste, microtask secret/text/plain/1, paste@f[secret/text/plain/1|truetruetrue], timer //0, window secret/text/plain/1");
    // What a script makes up has what it put in, and nothing goes anywhere.
    eval(&mut e, "f.dispatchEvent(new ClipboardEvent('paste', { bubbles: true, clipboardData: (() => { var d = new DataTransfer(); d.setData('text/plain', 'mine'); return d })() })); out.push('exec ' + document.execCommand('paste') + ' ' + f.value)");
    let mut said: Vec<String> = take(&mut e).split(", ").map(str::to_string).collect();
    said.sort();
    assert_eq!(said.join(", "), "ASKED LATER mine, asked in it mine, exec false absecret, frame.event undefined, microtask mine/text/plain/1, paste@f[mine/text/plain/1|falsefalsetrue], timer mine/text/plain/1, window mine/text/plain/1");
}

/// 1 MB goes in; one byte over there is no event and no text.
#[test]
fn a_paste_has_a_cap() {
    let mut e = load("http://paste.test/", "<textarea id=f style='position:absolute;left:0;top:0;width:200px;height:30px'></textarea><script>addEventListener('paste', e => { out.push(e.clipboardData.getData('text/plain').length); e.preventDefault() })</script>");
    click(&mut e, 20.0, 15.0);
    e.paste(&"x".repeat((1 << 20) + 1));
    e.paste(&"x".repeat(1 << 20));
    assert_eq!(take(&mut e), "1048576");
}

/// A frame of another origin hears a paste when it has the focus, the page around it never does; and the other way round.
#[test]
fn a_foreign_frame_hears_its_own_paste() {
    let doc = "<style>body{margin:0}</style><input id=f style='position:absolute;left:0;top:0;width:150px;height:30px'><script>for (const t of ['paste', 'input']) addEventListener(t, e => top.postMessage('frame ' + t + ' ' + (e.clipboardData ? e.clipboardData.getData('text/plain') : f.value), '*'))</script>";
    let mut e = noting(&format!("<iframe id=i sandbox=allow-scripts style='position:absolute;left:0;top:100px;border:0;width:200px;height:100px' srcdoc=\"{doc}\"></iframe><script>onmessage = e => out.push(e.data)</script>"));
    click(&mut e, 190.0, 15.0);
    quiet(&mut e);
    e.paste("one");
    assert_eq!(take(&mut e), format!("paste@f[one/text/plain/1|truetruetrue], {IN}"), "the focus in the page: the frame hears nothing");
    click(&mut e, 20.0, 115.0);
    quiet(&mut e);
    e.paste("two");
    assert_eq!(take(&mut e), "frame paste two, frame input two");
    assert_eq!(eval(&mut e, "f.value"), "abone");
}

fn copied(e: &mut AetherEngine) -> Option<String> {
    match e.copy_selection() {
        Some(bandy::SMessage::BrowserClipboardSet(t)) => Some(t),
        _ => None,
    }
}

/// `copy`: a page that cancels it says what is copied, one that does not is not asked; a made-up one copies nothing.
#[test]
fn a_copy_is_heard_and_can_be_changed() {
    let mut e = noting("<p id=p style='margin-top:100px'>picked words</p>");
    assert_eq!(copied(&mut e), None);
    assert_eq!(take(&mut e), "copy@BODY[//0|truetruetrue]", "heard with nothing selected");
    eval(&mut e, "getSelection().selectAllChildren(p)");
    let mut row = |js: &str| {
        eval(&mut e, &format!("var k; document.addEventListener('copy', e => {{ k = e.clipboardData; {js} }}, {{ once: true }})"));
        let got = copied(&mut e);
        assert_eq!(take(&mut e), "copy@p[//0|truetruetrue]", "{js}");
        assert_eq!(eval(&mut e, "k.getData('text/plain') + k.types.length"), "0", "{js}: empty afterwards");
        got.map(|t| if t.len() > 40 { t.len().to_string() } else { t })
    };
    assert_eq!(row("").as_deref(), Some("picked words"));
    assert_eq!(row("k.setData('text/plain', 'mine')").as_deref(), Some("picked words"), "set and not canceled");
    assert_eq!(row("k.setData('text/plain', 'mine'); e.preventDefault()").as_deref(), Some("mine"));
    assert_eq!(row("e.preventDefault()"), None);
    assert_eq!(row("k.setData('text/plain', 'x'.repeat(1 << 20)); e.preventDefault()").as_deref(), Some("1048576"));
    assert_eq!(row("k.setData('text/plain', 'x'.repeat((1 << 20) + 1)); e.preventDefault()"), None, "one byte over");
    eval(&mut e, "document.addEventListener('copy', e => { e.clipboardData && e.clipboardData.setData('text/plain', 'made up'); e.preventDefault() }); p.dispatchEvent(new ClipboardEvent('copy', { bubbles: true, cancelable: true, clipboardData: new DataTransfer() }))");
    quiet(&mut e);
    assert!(e.clipboard_written().is_none() && e.take_copied().is_none(), "a made-up copy writes nothing");
}

/// The same in a frame of another origin, inside its copy step.
#[test]
fn a_foreign_frame_says_what_its_copy_is() {
    let mut e = noting("<iframe id=i sandbox=allow-scripts style='position:absolute;left:0;top:100px;border:0;width:200px;height:100px' srcdoc=\"<p>words</p><script>oncopy = null; document.addEventListener('copy', e => { e.clipboardData.setData('text/plain', 'the frame says'); e.preventDefault() })</script>\"></iframe>");
    click(&mut e, 20.0, 130.0);
    quiet(&mut e);
    eval(&mut e, "out.length = 0");
    assert_eq!(copied(&mut e), None);
    assert_eq!(take(&mut e), "", "the page hears nothing");
    assert!(matches!(e.take_copied(), Some(bandy::SMessage::BrowserClipboardSet(t)) if t == "the frame says"));
}

/// AETHER-COPY-FIELD (SR1891): Ctrl+C and Ctrl+A with the focus in a text field, by the rows of paste2.txt and field.txt.
#[test]
fn a_field_copies_what_is_selected_in_it() {
    let field = |tag: &str| noting(&format!("<p id=p style='margin-top:100px'>words</p><script>f.outerHTML = `{tag}`; f = document.getElementById('f'); getSelection().selectAllChildren(p)</script>"));
    let at = "id=f style='position:absolute;left:0;top:0;width:200px;height:60px'";
    // (the field, from, to, what is copied, whether the page hears `copy`)
    for (tag, a, b, want, heard) in [
        (format!("<input {at} value=abcdef>"), 1, 4, Some("bcd"), true),
        (format!("<input {at} value='a\u{e9}\u{1f600}z'>"), 1, 4, Some("\u{e9}\u{1f600}"), true),
        (format!("<input {at} readonly value=abcdef>"), 0, 3, Some("abc"), true),
        (format!("<input {at} value=abcdef>"), 2, 2, None, true),
        (format!("<input {at} type=password value=abcdef>"), 1, 4, None, false),
        (format!("<textarea {at}>one\ntwo\nthree</textarea>"), 2, 9, Some("e\ntwo\nt"), true),
    ] {
        let mut e = field(&tag);
        eval(&mut e, &format!("f.focus(); f.setSelectionRange({a}, {b}); out.length = 0"));
        quiet(&mut e);
        assert_eq!(copied(&mut e).as_deref(), want, "{tag}");
        assert_eq!(take(&mut e), if heard { "copy@f[//0|truetruetrue]" } else { "" }, "{tag}");
        assert_eq!(eval(&mut e, "'' + getSelection()"), "words", "the page's stays");
    }
    for (tag, want) in [
        (format!("<input {at} value=abc>"), Some("abc")),
        (format!("<input {at} readonly value=abc>"), Some("abc")),
        (format!("<input {at} type=password value=abc>"), None),
        (format!("<textarea {at}>one\ntwo</textarea>"), Some("one\ntwo")),
    ] {
        let mut e = field(&tag);
        eval(&mut e, "f.focus()");
        quiet(&mut e);
        e.select_all();
        quiet(&mut e);
        assert_eq!(eval(&mut e, "f.selectionStart + '-' + (f.selectionEnd == f.value.length)"), "0-true", "{tag}: Ctrl+A is the field's");
        assert_eq!(copied(&mut e).as_deref(), want, "{tag}");
    }
    // A page may answer for its field too; and what is typed next replaces what Ctrl+A selected.
    let mut e = field(&format!("<input {at} value=abc>"));
    eval(&mut e, "f.focus(); document.addEventListener('copy', e => { e.clipboardData.setData('text/plain', 'mine'); e.preventDefault() })");
    quiet(&mut e);
    e.select_all();
    assert_eq!(copied(&mut e).as_deref(), Some("mine"));
    e.paste("new");
    quiet(&mut e);
    assert_eq!(eval(&mut e, "f.value"), "new");
}

/// The same in a frame of the page's origin and in one of another.
#[test]
fn a_field_in_a_frame_copies_too() {
    for (attrs, far) in [("", false), ("sandbox=allow-scripts", true)] {
        let mut e = noting(&format!("<iframe id=i {attrs} style='position:absolute;left:0;top:100px;border:0;width:200px;height:100px' srcdoc=\"<input value='in the frame' style='position:absolute;left:0;top:0;width:150px;height:30px'>\"></iframe>"));
        click(&mut e, 140.0, 115.0);
        quiet(&mut e);
        e.select_all();
        quiet(&mut e);
        let now = copied(&mut e);
        quiet(&mut e);
        let later = e.take_copied().map(|m| if let bandy::SMessage::BrowserClipboardSet(t) = m { t } else { String::new() });
        let want = Some("in the frame".to_string());
        assert_eq!((now, later), if far { (None, want) } else { (want, None) }, "{attrs}");
    }
}
