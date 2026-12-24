// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-EXECCOMMAND-COPY (LEDGER SR1945) and AETHER-ACTIVATION-PRESS (SR1946), by the rows of
//! evidence/wave36-seat/aetherpage/{exec_copy,exec_focus,exec_select}.txt (Chromium 158).

use aether::{api::events::Event, frames, AetherEngine};
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

const HEAD: &str = "<!doctype html><style>body{margin:0}</style><script>var out = [];
    function say(x) { top === self ? out.push('' + x) : top.postMessage('' + x, '*') } onmessage = e => out.push(e.data);
    function cp() { return document.execCommand('copy') } function sel(e) { getSelection().selectAllChildren(e) }
    function put(t) { navigator.clipboard.writeText(t).then(() => say(t + ' ok'), e => say(t + ' ' + e.name)) }
    function hear() { document.addEventListener('copy', e => say('copy@' + (e.target.id || e.target.nodeName) + ' ' + [e.isTrusted, e.bubbles, e.cancelable, e.composed, e.clipboardData.types.length])) }</script>
    <p id=q>picked words</p>";

fn load(body: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "copy_command");
    let mut e = AetherEngine::new();
    e.load_html("http://copy.test/", &format!("{HEAD}{body}"), true);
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

fn down(e: &mut AetherEngine, y: f64) {
    e.handle_event(Event::MouseMove(20.0, y));
    e.handle_event(Event::MouseDown(20.0, y));
}

fn up(e: &mut AetherEngine, y: f64) {
    e.handle_event(Event::MouseUp(20.0, y));
}

fn click(e: &mut AetherEngine, y: f64) {
    down(e, y);
    up(e, y);
}

/// What the page said since, and what the shell got.
fn after(e: &mut AetherEngine) -> (String, Option<String>) {
    quiet(e);
    let said = eval(e, "out.splice(0).join(', ')");
    let got = e.clipboard_written().map(|m| if let bandy::SMessage::BrowserClipboardSet(t) = m { t } else { panic!("{m:?}") });
    assert!(e.clipboard_written().is_none() && e.take_copied().is_none(), "once, and not as the person's own copy");
    (said, got)
}

fn is(said: &str, got: Option<&str>) -> (String, Option<String>) {
    (said.into(), got.map(Into::into))
}

/// A button at y = 100 to 150 that runs `js`.
fn button(js: &str) -> String {
    format!("<button id=b style='position:absolute;left:0;top:100px;width:100px;height:50px' onclick=\"{js}\">b</button>")
}

/// What a click on that button does.
fn pressed(html: &str, js: &str) -> (String, Option<String>) {
    let mut e = load(&format!("{html}{}", button(js)));
    click(&mut e, 120.0);
    after(&mut e)
}

const LISTEN: &str = "<script>document.addEventListener('copy', e => { SET })</script>";
const SET: &str = "e.clipboardData.setData('text/plain', 'of the listener');";

#[test]
fn the_command_copies_in_a_click() {
    assert_eq!(pressed("", "hear(); sel(q); say(cp())"), is("copy@q true,true,true,true,0, true", Some("picked words")));
    // Nothing selected. Heard where the caret is: here the press on the button put it in the text, in Chromium it did not (BODY).
    assert_eq!(pressed("", "hear(); say(cp())"), is("copy@q true,true,true,true,0, true", None));
    assert_eq!(pressed("", "sel(q); say(document.execCommand('COPY', true, 'mine'))"), is("true", Some("picked words")));
    let with = |body: &str, js: &str| pressed(&LISTEN.replace("SET", body), js);
    let both = format!("{SET} e.preventDefault()");
    assert_eq!(with(&both, "say(cp())"), is("true", Some("of the listener")), "set and canceled, nothing selected");
    assert_eq!(with(&both, "sel(q); say(cp())"), is("true", Some("of the listener")));
    assert_eq!(with(SET, "sel(q); say(cp())"), is("true", Some("picked words")), "only set");
    assert_eq!(with("e.preventDefault()", "sel(q); say(cp())"), is("true", None), "only canceled");
    assert_eq!(with("say('in ' + cp())", "sel(q); say(cp())"), is("in false, true", Some("picked words")), "the command in its own event");
    assert_eq!(pressed("<p id=r>other words</p>", "sel(q); say(cp()); sel(r); say(cp())"), is("true, true", Some("other words")), "twice");
}

#[test]
fn it_needs_the_person_the_focus_and_the_front() {
    let mut e = load(&button("sel(q)"));
    assert_eq!(eval(&mut e, "sel(q); [cp(), document.queryCommandEnabled('copy')].join()"), "false,false", "no action");
    e.handle_event(Event::KeyDown("Escape".into()));
    assert_eq!(eval(&mut e, "'' + cp()"), "false", "Escape is none");
    click(&mut e, 120.0);
    quiet(&mut e);
    e.set_shown(false);
    assert_eq!(eval(&mut e, "'' + cp()"), "false", "behind another tab");
    e.set_shown(true);
    assert_eq!(after(&mut e), is("", None), "nor when it comes forward");
    assert_eq!(eval(&mut e, "document.implementation.createHTMLDocument().execCommand('copy') + ''"), "false", "a document in no window");
    assert_eq!(eval(&mut e, "[cp(), document.queryCommandEnabled('copy')].join()"), "true,true");
    assert_eq!(after(&mut e), is("", Some("picked words")));
}

#[test]
fn a_field_is_copied_from() {
    let ta = "var t = document.createElement('textarea'); t.value = 'of a field'; document.body.appendChild(t);";
    // What most copy buttons do: no focus().
    assert_eq!(pressed("", &format!("{ta} hear(); t.select(); say(cp()); t.remove()")), is("copy@TEXTAREA true,true,true,true,0, true", Some("of a field")));
    assert_eq!(pressed("", &format!("{ta} t.style.cssText = 'position:fixed;left:-9999px'; t.focus(); t.select(); say(cp()); t.remove()")), is("true", Some("of a field")));
    let f = "<input id=f value=abcdef><input id=g value=second>";
    let ae = "say((document.activeElement.id || document.activeElement.nodeName) + ' ' + cp())";
    assert_eq!(pressed("<input id=f readonly value='read only'>", "f.select(); say(cp())"), is("true", Some("read only")));
    assert_eq!(pressed(f, "f.focus(); f.setSelectionRange(1, 3); say(cp())"), is("true", Some("bc")));
    assert_eq!(pressed(f, &format!("f.select(); {ae}")), is("f true", Some("abcdef")), "select() focuses");
    assert_eq!(pressed(f, &format!("f.setSelectionRange(1, 3); {ae}")), is("b true", None), "setSelectionRange() does not");
    assert_eq!(pressed(f, &format!("g.focus(); g.select(); f.setSelectionRange(1, 3); {ae}")).0, "g true");
    assert_eq!(pressed(f, &format!("f.select(); sel(q); {ae}")), is("f true", Some("picked words")), "text picked since");
    assert_eq!(pressed(f, &format!("sel(q); f.select(); {ae}")), is("f true", Some("abcdef")), "and the other way round");
    assert_eq!(pressed("<input id=i value=abc>", "hear(); sel(q); i.focus(); i.setSelectionRange(1, 1); say(cp())"), is("copy@i true,true,true,true,0, true", None), "nothing selected in it");
    assert_eq!(pressed("<div id=h contenteditable>edit <b>me</b></div>", &format!("h.focus(); sel(h); {ae}")), is("h true", Some("edit me")));
}

/// Of a password nothing is copied, the page hears nothing, and a listener cannot turn a copy into one.
#[test]
fn a_password_is_not_copied() {
    let i = "<input id=i type=password value=secret>";
    assert_eq!(pressed(i, "hear(); i.select(); say(cp())"), is("true", None));
    assert_eq!(pressed(&format!("{i}{}", LISTEN.replace("SET", "i.select()")), "sel(q); say(cp())"), is("true", None));
    assert_eq!(pressed(i, "i.select(); say(document.queryCommandEnabled('copy'))"), is("false", None));
}

#[test]
fn a_copy_has_a_cap() {
    let big = |n: usize| pressed(&LISTEN.replace("SET", &format!("e.clipboardData.setData('text/plain', 'x'.repeat({n})); e.preventDefault()")), "say(cp())");
    let (said, got) = big(1 << 20);
    assert_eq!((said.as_str(), got.map(|t| t.len())), ("true", Some(1 << 20)));
    assert_eq!(big((1 << 20) + 1), is("false", None));
}

#[test]
fn the_page_can_ask_what_it_may() {
    let js = "var c = () => document.queryCommandSupported('copy') + '/' + document.queryCommandEnabled('copy'); say(c()); sel(q); say(c()); i.select(); say(c()); i.setSelectionRange(1, 1); say(c())";
    assert_eq!(pressed("<input id=i value=v>", js).0, "true/false, true/true, true/true, true/false");
}

/// select() moves the focus within the document that has it, and takes it from no other.
#[test]
fn select_pulls_the_focus_into_no_other_document() {
    let inner = "<input id=f value=inside style='position:absolute;left:0;top:0;width:100px;height:30px'><script>onmessage = () => { var f = document.getElementById('f'); f.select(); top.postMessage('f ' + (document.activeElement == f) + ' ' + document.hasFocus(), '*') }</script>";
    for attrs in ["", "sandbox=allow-scripts"] {
        let mut e = load(&format!("<input id=p value=page style='position:absolute;left:0;top:50px;width:100px;height:30px'><iframe id=i {attrs} style='position:absolute;left:0;top:200px;border:0;width:200px;height:100px' srcdoc=\"{inner}\"></iframe>"));
        click(&mut e, 65.0);
        quiet(&mut e);
        eval(&mut e, "i.contentWindow.postMessage(1, '*'); 0");
        quiet(&mut e);
        assert_eq!(eval(&mut e, "out.splice(0).join() + '|' + document.activeElement.id"), "f false false|p", "{attrs}: the frame's select() leaves the page's field its focus");
        // The other way: the focus in the frame, and the page selects.
        click(&mut e, 215.0);
        quiet(&mut e);
        eval(&mut e, "p.select(); 0");
        quiet(&mut e);
        assert_eq!(eval(&mut e, "document.activeElement.id"), "i", "{attrs}: the person types on in the frame");
    }
}

/// A frame of the page's origin: the document that has the focus, and the ones around it.
#[test]
fn a_frame_of_the_origin() {
    let frame = |inner: &str| format!("<iframe id=i style='position:absolute;left:0;top:200px;border:0;width:200px;height:100px' srcdoc=\"{inner}\"></iframe>");
    let there = "var w = i.contentWindow; w.getSelection().selectAllChildren(w.document.getElementById('q'));";
    let words = frame("<p id=q>of the frame</p>");
    assert_eq!(pressed(&words, &format!("{there} say(w.document.execCommand('copy'))")), is("false", None), "it has not the focus");
    assert_eq!(pressed(&words, &format!("{there} w.focus(); say(w.document.execCommand('copy'))")), is("true", Some("of the frame")));
    // The focus in the frame since: the page has it still.
    let mut e = load(&format!("{words}{}", button("")));
    click(&mut e, 120.0);
    click(&mut e, 290.0);
    quiet(&mut e);
    assert_eq!(eval(&mut e, "sel(q); [document.hasFocus(), cp()].join()"), "true,true");
    assert_eq!(after(&mut e).1.as_deref(), Some("picked words"));
}

/// A frame of another origin copies by the command when the person acted in it, `allow` or not; writeText() needs `allow`; and
/// without the person neither does.
#[test]
fn a_frame_of_another_origin() {
    let inner = "<body style='margin:0'><p id=q style='margin:0'>of the frame</p><script>function go() { getSelection().selectAllChildren(q); var c = document.execCommand('copy'); navigator.clipboard.writeText('written').then(() => 'ok', e => e.name).then(r => top.postMessage(c + ' ' + r, '*')) } onclick = go; onmessage = go</script>";
    for (allow, clicked, got) in [("", "true NotAllowedError", "of the frame"), ("allow=\"clipboard-write 'none'\"", "true NotAllowedError", "of the frame"), ("allow=clipboard-write", "true ok", "written")] {
        let mut e = load(&format!("<iframe id=i sandbox=allow-scripts {allow} style='position:absolute;left:0;top:200px;border:0;width:200px;height:100px' srcdoc=\"{inner}\"></iframe>{}", button("i.contentWindow.postMessage(1, '*')")));
        eval(&mut e, "i.contentWindow.postMessage(1, '*'); 0");
        assert_eq!(after(&mut e), is("false NotAllowedError", None), "{allow}: nobody clicked");
        click(&mut e, 120.0);
        assert_eq!(after(&mut e), is("false NotAllowedError", None), "{allow}: a click in the page is none in it");
        click(&mut e, 220.0);
        quiet(&mut e);
        let (said, text) = after(&mut e);
        assert_eq!((said.as_str(), text.as_deref()), (clicked, Some(got)), "{allow}");
        e.set_shown(false);
        eval(&mut e, "i.contentWindow.postMessage(1, '*'); 0");
        assert_eq!(after(&mut e).1, None, "{allow}: behind another tab");
    }
}

/// The press is the act, the click after it none (exec_copy.txt, "the press").
#[test]
fn a_press_is_the_act() {
    let mut e = load(&format!("<script>for (const t of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click']) addEventListener(t, () => say(t + ' ' + navigator.userActivation.isActive), true)</script>{}", button("")));
    assert_eq!(eval(&mut e, "'' + navigator.userActivation.hasBeenActive"), "false");
    click(&mut e, 120.0);
    assert_eq!(after(&mut e).0, "pointerdown true, mousedown true, pointerup true, mouseup true, click true");
    let mut e = load(&format!("<script>onmousedown = e => {{ e.preventDefault(); sel(q); say(cp()) }}</script>{}", button("")));
    down(&mut e, 120.0);
    assert_eq!(after(&mut e), is("true", Some("picked words")), "the button is still down, the press canceled");
    // Pressed on one thing and released on another: no click, and the act counts.
    let mut e = load(&format!("<script>addEventListener('mouseup', () => put('released'))</script>{}", button("say('click')")));
    down(&mut e, 120.0);
    e.handle_event(Event::MouseUp(300.0, 300.0));
    assert_eq!(after(&mut e), is("released ok", Some("released")));
    // Moving and the wheel are none.
    let mut e = load("<script>onmousemove = () => say(cp()); onwheel = () => say(cp())</script><p style='height:3000px'>");
    e.handle_event(Event::MouseMove(20.0, 200.0));
    e.handle_event(Event::Scroll(0.0, 40.0));
    let said = after(&mut e);
    assert!(said.0.contains("false") && !said.0.contains("true") && said.1.is_none(), "{said:?}");
}

/// Five seconds are counted from the press: 4.5 s after it the act holds, 5.5 s after it not, and the click does not count anew.
#[test]
fn the_time_runs_from_the_press() {
    for (held, want) in [(4500, is("true true", Some("picked words"))), (5500, is("false false", None))] {
        let mut e = load(&button("sel(q); say(navigator.userActivation.isActive + ' ' + cp())"));
        down(&mut e, 120.0);
        aether::event_loop::advance_clock(held); // the page's own time
        up(&mut e, 120.0);
        assert_eq!(after(&mut e), want, "the click {held} ms after its press");
    }
    // A click that no press was heard of (its press was on nothing, or a driver made it) is an act of its own.
    let mut e = load(&button("sel(q); say(cp())"));
    up(&mut e, 120.0);
    assert_eq!(after(&mut e), is("true", Some("picked words")));
    // So is a key, before the click it makes.
    let mut e = load(&button("sel(q); say(cp())"));
    eval(&mut e, "b.focus()");
    quiet(&mut e);
    e.handle_event(Event::KeyDown("Enter".into()));
    assert_eq!(after(&mut e), is("true", Some("picked words")));
}
