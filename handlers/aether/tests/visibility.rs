// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-PAGE-VISIBILITY (LEDGER SR1947), by the rows of evidence/wave36-seat/aetherpage/{visible,visible2}.txt (Chromium 158).

use aether::{api::events::Event, frames, AetherEngine};
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

const HEAD: &str = "<!doctype html><style>body{margin:0} #f{position:absolute;left:0;top:0;width:100px;height:30px}</style><script>var out = [];
    function say(x) { top === self ? out.push('' + x) : top.postMessage('' + x, '*') } onmessage = e => { if (typeof e.data == 'string') out.push(e.data) };
    var st = () => document.visibilityState + '/' + document.hidden + '/' + document.hasFocus();
    document.addEventListener('visibilitychange', e => say('change ' + [e.target === document, e.isTrusted, e.bubbles, e.cancelable] + ' ' + st()));
    addEventListener('visibilitychange', () => say('window'));
    for (const t of ['blur', 'focus']) addEventListener(t, () => say(t + ' ' + st())); say('first ' + st());
    function hear() { for (const t of ['focus', 'blur', 'focusin', 'focusout', 'change']) f.addEventListener(t, () => say(t + '@f ' + (document.activeElement === f) + ' ' + f.value)) }</script>";

fn quiet(e: &mut AetherEngine) {
    let end = Instant::now() + Duration::from_secs(60);
    let mut still = 0;
    while still < 3 {
        assert!(Instant::now() < end, "never quiet");
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 50);
        let moved = e.tick();
        e.render_frame();
        still = if moved || frames::busy() { 0 } else { still + 1 };
    }
}

fn show(e: &mut AetherEngine, body: &str) {
    e.load_html("http://seen.test/", &format!("{HEAD}{body}"), true);
    quiet(e);
}

fn load(body: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "visibility");
    let mut e = AetherEngine::new();
    show(&mut e, body);
    e
}

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap_or_else(|err| format!("THROW {err}"))
}

fn said(e: &mut AetherEngine) -> String {
    quiet(e);
    eval(e, "out.splice(0).join(' | ')")
}

fn click(e: &mut AetherEngine, y: f64) {
    e.handle_event(Event::MouseMove(20.0, y));
    e.handle_event(Event::MouseDown(20.0, y));
    e.handle_event(Event::MouseUp(20.0, y));
}

fn typed(e: &mut AetherEngine, t: &str) {
    e.handle_event(Event::KeyDown(t.into()));
    e.handle_event(Event::Text(t.into()));
    quiet(e);
}

fn set(e: &mut AetherEngine, shown: bool) -> String {
    e.set_shown(shown);
    said(e)
}

const HIDDEN: &str = "change true,true,true,false hidden/true/false | window";
const SHOWN: &str = "change true,true,true,false visible/false/true | window";

/// Nobody told this engine anything: it is in front, and being told so changes nothing.
#[test]
fn an_engine_is_in_front_until_told() {
    let mut e = load("<p>x");
    assert_eq!(said(&mut e), "first visible/false/true");
    assert_eq!(set(&mut e, true), "", "told what it is already");
    assert_eq!(eval(&mut e, "st()"), "visible/false/true");
    assert_eq!(eval(&mut e, "var d = document.implementation.createHTMLDocument(); d.visibilityState + d.hidden"), "hiddentrue", "a document in no window");
}

#[test]
fn a_page_hears_that_it_goes_and_comes() {
    let mut e = load("<p>x");
    said(&mut e);
    assert_eq!(set(&mut e, false), format!("blur visible/false/false | {HIDDEN}"));
    assert_eq!(set(&mut e, false), "", "once");
    assert_eq!(eval(&mut e, "st()"), "hidden/true/false");
    assert_eq!(set(&mut e, true), format!("{SHOWN} | focus visible/false/true"));
    // A page loaded behind another tab is there from its first script on.
    e.set_shown(false);
    show(&mut e, "<p>next");
    assert_eq!(said(&mut e), "first hidden/true/false");
    assert_eq!(set(&mut e, true), format!("{SHOWN} | focus visible/false/true"));
    show(&mut e, "<p>third");
    assert_eq!(said(&mut e), "first visible/false/true");
}

/// The field keeps the focus and what is in it; what is typed after the tab came back goes on there.
#[test]
fn a_field_goes_on_where_it_was() {
    let mut e = load("<input id=f><script>hear()</script>");
    click(&mut e, 15.0);
    typed(&mut e, "a");
    said(&mut e);
    assert_eq!(set(&mut e, false), format!("change@f true a | blur@f true a | focusout@f true a | blur visible/false/false | {HIDDEN}"));
    assert_eq!(eval(&mut e, "document.activeElement.id"), "f");
    assert_eq!(set(&mut e, true), format!("{SHOWN} | focus visible/false/true | focus@f true a | focusin@f true a"));
    typed(&mut e, "b");
    assert_eq!(eval(&mut e, "f.value"), "ab");
    said(&mut e);
    assert_eq!(set(&mut e, false).split(" | ").next(), Some("change@f true ab"), "and it was not said twice");
}

/// The same in a frame of the page's origin and in one of another: both hear, and the field in the frame goes on.
#[test]
fn a_frame_hears_and_goes_on() {
    let inner = format!("{HEAD}<input id=f><script>addEventListener('message', () => {{ var f = document.getElementById('f'); say('value ' + f.value + ' ' + (document.activeElement === f)) }})</script>").replace('&', "&amp;").replace('"', "&quot;");
    for attrs in ["", "sandbox=allow-scripts"] {
        let mut e = load(&format!("<iframe id=i {attrs} style='position:absolute;left:0;top:100px;border:0;width:200px;height:100px' srcdoc=\"{inner}\"></iframe>"));
        click(&mut e, 115.0);
        typed(&mut e, "a");
        said(&mut e);
        let gone = set(&mut e, false);
        assert_eq!((gone.matches("change true,true,true,false hidden/true/false").count(), gone.matches("blur visible/false/false").count()), (2, 1), "{attrs}: {gone}");
        // A frame made while the tab is behind is behind from its first script on.
        eval(&mut e, "var n = i.cloneNode(); n.id = 'n'; n.style.top = '300px'; document.body.appendChild(n); 0");
        assert_eq!(said(&mut e), "first hidden/true/false", "{attrs}");
        let back = set(&mut e, true);
        assert_eq!((back.matches("visible/false/").count() >= 3, back.contains("hidden")), (true, false), "{attrs}: {back}");
        typed(&mut e, "b");
        said(&mut e);
        eval(&mut e, "i.contentWindow.postMessage(1, '*'); 0");
        assert_eq!(said(&mut e), "value ab true", "{attrs}");
        // Not displayed is not hidden.
        if attrs.is_empty() {
            assert_eq!(eval(&mut e, "i.style.display = 'none'; i.contentDocument.visibilityState"), "visible");
        }
    }
}

/// Behind, 1.5 s after a click: nothing on the clipboard, by no road, and no full screen.
#[test]
fn behind_nothing_of_the_persons_act_is_left() {
    let mut e = load("<p id=q>words</p><button style='position:absolute;left:0;top:100px;width:100px;height:50px'>b</button>");
    click(&mut e, 120.0);
    said(&mut e);
    set(&mut e, false);
    eval(&mut e, "getSelection().selectAllChildren(q); say(document.execCommand('copy')); navigator.clipboard.writeText('x').then(() => say('wrote'), e => say(e.name)); document.body.requestFullscreen().then(() => say('full'), e => say('full ' + e.name)); 0");
    let mut got: Vec<String> = said(&mut e).split(" | ").map(String::from).collect();
    got.sort();
    assert_eq!(got, ["NotAllowedError", "false", "full TypeError"]);
    assert!(e.clipboard_written().is_none());
}

/// `ms` of the page's time, a frame of the screen at a time.
fn live(e: &mut AetherEngine, ms: u64) {
    for _ in 0..ms / 10 {
        aether::event_loop::advance_clock(10);
        e.tick();
    }
}

/// Behind, timers run once a second and no animation frame does; none is lost and none runs twice, going or coming back.
#[test]
fn timers_run_once_a_second_behind() {
    let mut e = load("<p>x");
    eval(&mut e, "var raf = 0, iv = 0, chain = 0, once = [], at = []; setInterval(() => { iv++; at.push(Math.round(performance.now())) }, 100); (function g() { chain++; setTimeout(g, 20) })(); (function r() { raf++; requestAnimationFrame(r) })(); 0");
    live(&mut e, 1000);
    let n = |e: &mut AetherEngine, x: &str| eval(e, &format!("'' + {x}")).parse::<i64>().unwrap();
    assert!(n(&mut e, "iv") >= 9 && n(&mut e, "chain") > 30 && n(&mut e, "raf") > 30, "in front: {} {} {}", n(&mut e, "iv"), n(&mut e, "chain"), n(&mut e, "raf"));
    // One of each kind of moment: due before it goes, while it is behind, and after it is back.
    eval(&mut e, "for (const ms of [0, 50, 500, 1500, 1501, 2999, 9000]) setTimeout(() => once.push(ms), ms); 0");
    e.set_shown(false);
    eval(&mut e, "raf = iv = chain = 0; at.length = 0; 0");
    live(&mut e, 6000);
    let (iv, chain) = (n(&mut e, "iv"), n(&mut e, "chain"));
    assert!((6..=7).contains(&iv) && (6..=7).contains(&chain), "6 s behind: {iv} {chain}");
    assert_eq!(n(&mut e, "Math.min(...at.slice(1).map((t, i) => t - at[i])) >= 1000 ? 1 : 0"), 1, "{}", eval(&mut e, "at.join()"));
    assert_eq!(n(&mut e, "raf"), 0);
    assert_eq!(eval(&mut e, "once.join()"), "0,50,500,1500,1501,2999", "each once, in order");
    e.set_shown(true);
    eval(&mut e, "raf = iv = chain = 0; 0");
    live(&mut e, 1000);
    assert!(n(&mut e, "iv") >= 9 && n(&mut e, "chain") > 30 && n(&mut e, "raf") > 30, "in front again");
    live(&mut e, 3000);
    assert_eq!(eval(&mut e, "once.join()"), "0,50,500,1500,1501,2999,9000");
}

/// While a media element is being heard the timers go on as in front (from Chromium's documentation, not measured); one that is
/// there and paused, muted, turned down, held or silent changes nothing.
#[test]
fn timers_go_on_while_it_sounds() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "visibility");
    let mut e = AetherEngine::new();
    e.load_html("file:///page/sound.html", "<audio src=a.ogg></audio><script>var iv = 0, a = document.querySelector('audio'); setInterval(() => iv++, 100)</script>", true);
    quiet(&mut e);
    let url = e.media_elements()[0].url.clone();
    aether::media::note_user_activation();
    e.set_shown(false);
    let level = |e: &mut AetherEngine, l: f32| {
        e.on_media_message(&bandy::SMessage::MediaFrame { url: url.clone(), pts_ns: 0, width: 0, height: 0, rgba: Vec::new(), levels: vec![[l, l]] });
    };
    let mut ran = |e: &mut AetherEngine| {
        live(e, 1500);
        eval(e, "iv = 0; 0");
        live(e, 3000);
        eval(e, "iv").parse::<u32>().unwrap() > 20
    };
    e.on_media_message(&bandy::SMessage::MediaOpened { url: url.clone(), duration_ns: 60_000_000_000, width: 0, height: 0, video: String::new(), audio: "A_VORBIS".into(), real_video: false, audio_clock: true, info: String::new() });
    level(&mut e, 0.5);
    assert!(!ran(&mut e), "there, and not playing");
    eval(&mut e, "a.play().catch(() => 0); 0");
    level(&mut e, 0.5);
    assert!(ran(&mut e), "sounding");
    eval(&mut e, "a.muted = true; 0");
    assert!(!ran(&mut e), "muted");
    eval(&mut e, "a.muted = false; a.volume = 0; 0");
    assert!(!ran(&mut e), "turned down");
    eval(&mut e, "a.volume = 1; 0");
    level(&mut e, 0.0);
    assert!(!ran(&mut e), "silent");
    level(&mut e, 0.5);
    e.on_media_message(&bandy::SMessage::MediaWaiting { url: url.clone(), waiting: true });
    assert!(!ran(&mut e), "held at what it has");
    e.on_media_message(&bandy::SMessage::MediaWaiting { url: url.clone(), waiting: false });
    assert!(ran(&mut e), "sounding again");
    eval(&mut e, "a.pause(); 0");
    assert!(!ran(&mut e), "paused");
}

/// A frame's own thread sleeps behind another tab: with a timer of 10 ms and an animation it looks around once a second.
#[test]
fn a_frames_thread_sleeps() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "visibility");
    let mut e = AetherEngine::new();
    e.load_html("http://seen.test/", "<iframe id=i sandbox=allow-scripts srcdoc=\"<style>@keyframes k { to { width: 200px } } div { width: 10px; height: 10px; background: red; animation: k 1s infinite }</style><div></div><script>var n = 0; setInterval(() => n++, 10); (function r() { requestAnimationFrame(r) })(); onmessage = () => { top.postMessage('n ' + n, '*'); n = 0 }</script>\"></iframe>", true);
    for _ in 0..40 {
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 10);
        e.tick();
        std::thread::sleep(Duration::from_millis(10));
    }
    let id = frames::post_order()[0];
    let turns = |_: &AetherEngine| frames::remote(id, |r| r.turns()).unwrap();
    let over = |e: &mut AetherEngine, ms: u64| {
        let from = turns(e);
        std::thread::sleep(Duration::from_millis(ms));
        turns(e) - from
    };
    let front = over(&mut e, 5000);
    assert!(front > 30, "5 s in front: {front} turns");
    e.set_shown(false);
    std::thread::sleep(Duration::from_millis(1500));
    let behind = over(&mut e, 5000);
    assert!((4..=6).contains(&behind), "5 s behind: {behind} turns");
    e.set_shown(true);
    std::thread::sleep(Duration::from_millis(200));
    let again = over(&mut e, 5000);
    println!("turns in 5 s: in front {front}, behind {behind}, in front again {again}");
    assert!(again > 30, "in front again: {again} turns");
}
