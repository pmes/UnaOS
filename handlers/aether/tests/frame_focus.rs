// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-FOCUS-TAKE and AETHER-FRAME-TAB (LEDGER SR1774): who has the person's keys, and how Tab goes through frames.
//!
//! The lines are Chromium 158's, by real clicks and keys (docs/dev/evidence/wave36-seat/aetherrealm/focus.txt, focus2.txt).
//! Ours: when Tab leaves the page for the browser, the page's window keeps the focus here (SR1296); and on the way past a frame
//! of another origin that has no stop, the page's window hears a blur and a focus.

use aether::{api::events::Event, frames, AetherEngine};
use std::time::{Duration, Instant};

const SB: &str = "sandbox=allow-scripts";

fn attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;")
}

/// Every document writes down what it hears, says it when asked, and runs what it is told.
fn log(n: &str) -> String {
    format!(
        "<script>var $=i=>document.getElementById(i),N='{n}',L=[];addEventListener('focusin',e=>L.push('+'+(e.target.id||e.target.nodeName)));addEventListener('focusout',e=>L.push('-'+(e.target.id||e.target.nodeName)));\
         for(const t of ['focus','blur'])addEventListener(t,e=>{{if(e.target===window)L.push('w:'+t)}});addEventListener('keydown',e=>L.push('key '+e.key));\
         function say(){{return N+': '+L.splice(0).join(' ')+' | '+(document.activeElement.id||document.activeElement.nodeName)+' '+document.hasFocus()}}\
         addEventListener('message',e=>{{var d=e.data;if(d.run&&d.to==N){{try{{eval(d.run)}}catch(x){{L.push(x.name)}}}}if(d.ask)top.postMessage({{t:say()}},'*');if(d.ask||d.run)for(var i=0;i<frames.length;i++)frames[i].postMessage(d,'*')}})</script>"
    )
}

fn frame(id: &str, attrs: &str, height: u32, doc: &str) -> String {
    format!("<iframe id={id} {attrs} width=300 height={height} style='display:block;border:0;margin:0' srcdoc=\"{}\"></iframe>", attr(doc))
}

fn two(n: &str) -> String {
    format!("{}<body style='margin:0'><input id={n}1 style='height:20px'><input id={n}2 style='height:20px'>", log(n))
}

fn load(body: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame-focus");
    let mut e = AetherEngine::new();
    e.load_html(
        "http://framefocus.localhost/",
        &format!("<!doctype html>{}<script>var got=[];addEventListener('message',e=>{{if(e.data.t)got.push(e.data.t)}})</script><body style='margin:0'><input id=a style='display:block;height:20px'>{body}<input id=b type=password style='display:block;height:20px'>", log("T")),
        true,
    );
    quiet(&mut e);
    e
}

fn turn(e: &mut AetherEngine) -> bool {
    aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 200);
    let moved = e.tick();
    e.render_frame();
    moved
}

fn quiet(e: &mut AetherEngine) {
    let (end, mut still) = (Instant::now() + Duration::from_secs(60), 0);
    while still < 3 {
        assert!(Instant::now() < end, "never quiet: {}", eval(e, "L.join() + document.activeElement.id"));
        still = if turn(e) || frames::busy() { 0 } else { still + 1 };
    }
}

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap_or_else(|err| format!("THROW {err}"))
}

fn state(e: &mut AetherEngine) -> String {
    quiet(e);
    eval(e, "got=[];for(var i=0;i<frames.length;i++)frames[i].postMessage({ask:1},'*')");
    quiet(e);
    eval(e, "say()+' || '+got.sort().join(' || ')")
}

fn run(e: &mut AetherEngine, to: &str, js: &str) {
    let said = eval(e, &format!("for(var i=0;i<frames.length;i++)frames[i].postMessage({{to:{to:?},run:{js:?}}},'*')"));
    assert!(!said.starts_with("THROW"), "{said}");
    quiet(e);
}

fn click(e: &mut AetherEngine, x: f64, y: f64) {
    e.handle_event(Event::MouseMove(x, y));
    e.handle_event(Event::MouseDown(x, y));
    e.handle_event(Event::MouseUp(x, y));
    quiet(e);
}

fn key(e: &mut AetherEngine, k: &str) {
    e.handle_event(Event::KeyDown(k.into()));
    if k.chars().count() == 1 {
        e.handle_event(Event::Text(k.into()));
    }
}

fn check(name: &str, e: &mut AetherEngine, steps: &[(&str, &str)]) {
    let mut bad = Vec::new();
    for (what, want) in steps {
        match what.split_once(": ") {
            Some(("T", js)) => drop(eval(e, js)),
            Some((who, js)) => run(e, who, js),
            _ if what.starts_with("click ") => {
                let (x, y) = what[6..].split_once(' ').unwrap();
                click(e, x.parse().unwrap(), y.parse().unwrap());
            }
            _ => key(e, what),
        }
        let seen = state(e);
        if seen != *want {
            bad.push(format!("  {what}\n    {seen}\n    {want}"));
        }
    }
    assert!(bad.is_empty(), "{name}\n{}", bad.join("\n"));
}

#[test]
fn a_frame_takes_the_focus_only_from_its_own() {
    // Of the page's origin: by script, at any time.
    check("same origin", &mut load(&(frame("f", "", 90, &two("F")) + &frame("g", "", 90, &two("G")))), &[
        ("click 5 30", "T: w:blur | f true || F: w:focus +F1 | F1 true || G:  | BODY false"),
        ("F: $('F2').focus()", "T:  | f true || F: -F1 +F2 | F2 true || G:  | BODY false"),
        ("G: $('G2').focus()", "T:  | g true || F: -F2 w:blur | BODY false || G: w:focus +G2 | G2 true"),
        ("G: parent.focus()", "T: w:focus | BODY true || F:  | BODY false || G: -G2 w:blur | BODY false"),
        ("F: window.focus()", "T: w:blur | f true || F: w:focus | BODY true || G:  | BODY false"),
        ("T: a.focus()", "T: w:focus +a | a true || F: w:blur | BODY false || G:  | BODY false"),
        ("T: f.focus()", "T: -a w:blur +f | f true || F: w:focus | BODY true || G:  | BODY false"),
        ("T: f.blur()", "T: w:focus -f | BODY true || F: w:blur | BODY false || G:  | BODY false"),
        ("T: f.contentWindow.focus()", "T: w:blur | f true || F: w:focus | BODY true || G:  | BODY false"),
    ]);
    // Of another: with it, as it likes, and to whom it likes; without it, nothing happens and nobody hears.
    check("another", &mut load(&(frame("f", SB, 90, &two("F")) + &frame("g", SB, 90, &two("G")))), &[
        ("F: $('F2').focus()", "T:  | BODY true || F:  | BODY false || G:  | BODY false"),
        ("F: window.focus()", "T:  | BODY true || F:  | BODY false || G:  | BODY false"),
        ("click 5 30", "T: w:blur | f true || F: w:focus +F1 | F1 true || G:  | BODY false"),
        ("F: $('F2').focus()", "T:  | f true || F: -F1 +F2 | F2 true || G:  | BODY false"),
        ("G: $('G2').focus()", "T:  | f true || F:  | F2 true || G:  | BODY false"),
        ("G: for (var k = 0; k < 500; k++) { parent.focus(); parent.frames[0].focus(); parent.frames[1].focus(); window.focus(); top.focus() }", "T:  | f true || F:  | F2 true || G:  | BODY false"),
        ("F: parent.frames[1].focus()", "T:  | g true || F: -F2 w:blur | BODY false || G: w:focus | BODY true"),
        // Who gave it away has no key more.
        ("q", "T:  | g true || F:  | BODY false || G: key q | BODY true"),
        ("G: parent.focus()", "T: w:focus | BODY true || F:  | BODY false || G: w:blur | BODY false"),
        ("q", "T: key q | BODY true || F:  | BODY false || G:  | BODY false"),
        ("T: a.focus()", "T: +a | a true || F:  | BODY false || G:  | BODY false"),
        ("F: $('F2').focus(); parent.focus()", "T:  | a true || F:  | BODY false || G:  | BODY false"),
        ("T: f.focus()", "T: -a w:blur +f | f true || F: w:focus | BODY true || G:  | BODY false"),
        ("F: $('F2').focus()", "T:  | f true || F: +F2 | F2 true || G:  | BODY false"),
        ("T: f.blur()", "T: w:focus -f | BODY true || F: -F2 w:blur | BODY false || G:  | BODY false"),
        ("T: f.contentWindow.focus()", "T: w:blur | f true || F: w:focus | BODY true || G:  | BODY false"),
    ]);
    // `autofocus` in a frame of another origin asks as a script does.
    let mut e = load(&frame("f", SB, 90, &format!("{}<input id=x autofocus>", log("F"))));
    assert_eq!(state(&mut e), "T:  | BODY true || F:  | BODY false");
}

/// The keys go where the page says: the next one after the page took the focus back is not the frame's, whatever the frame does,
/// and what is typed into the page's own fields no frame hears.
#[test]
fn the_page_says_who_hears_the_keys() {
    for kind in ["", SB] {
        for back in ["a.focus()", "f.blur()"] {
            let greedy = format!("{}<script>onblur=()=>{{$('F1').focus();window.focus()}};setInterval(()=>{{if(!document.hasFocus()&&{}){{$('F1').focus();window.focus()}}}},150)</script>", two("F"), true);
            let greedy = if kind.is_empty() { two("F") } else { greedy };
            let mut e = load(&frame("f", kind, 90, &greedy));
            click(&mut e, 5.0, 30.0);
            key(&mut e, "x");
            assert!(state(&mut e).contains("key x"), "{kind}: it hears what is typed in it");
            eval(&mut e, back);
            key(&mut e, "y");
            quiet(&mut e);
            key(&mut e, "z");
            assert!(!state(&mut e).split("|| F").nth(1).unwrap().contains("key"), "{kind} {back}");
            // A password.
            click(&mut e, 5.0, 120.0);
            for k in ["s", "e", "c"] {
                key(&mut e, k);
                turn(&mut e);
            }
            let s = state(&mut e);
            assert!(!s.split("|| F").nth(1).unwrap().contains("key"), "{kind} {back}: {s}");
            assert_eq!(eval(&mut e, "b.value"), "sec");
        }
    }
}

#[test]
fn tab_goes_through_a_frame_and_on() {
    for (a, b) in [("", ""), ("", SB), (SB, ""), (SB, SB)] {
        let m = format!("{}<body style='margin:0'><input id=M1 style='display:block;height:20px'>{}<input id=M2 style='display:block;height:20px'>", log("M"), frame("n", b, 40, &two("N")));
        check(&format!("{a} / {b}"), &mut load(&frame("m", a, 90, &m)), &[
            ("click 5 8", "T: +a | a true || M:  | BODY false || N:  | BODY false"),
            ("Tab", "T: key Tab -a w:blur | m true || M: w:focus +M1 | M1 true || N:  | BODY false"),
            ("Tab", "T:  | m true || M: key Tab -M1 w:blur | n true || N: w:focus +N1 | N1 true"),
            ("Tab", "T:  | m true || M:  | n true || N: key Tab -N1 +N2 | N2 true"),
            ("Tab", "T:  | m true || M: w:focus +M2 | M2 true || N: key Tab -N2 w:blur | BODY false"),
            ("Tab", "T: w:focus +b | b true || M: key Tab -M2 w:blur | BODY false || N:  | BODY false"),
            ("Tab", "T: key Tab -b | BODY true || M:  | BODY false || N:  | BODY false"),
            ("Shift+Tab", "T: key Tab +b | b true || M:  | BODY false || N:  | BODY false"),
            ("Shift+Tab", "T: key Tab -b w:blur | m true || M: w:focus +M2 | M2 true || N:  | BODY false"),
            ("Shift+Tab", "T:  | m true || M: key Tab -M2 w:blur | n true || N: w:focus +N2 | N2 true"),
            ("Shift+Tab", "T:  | m true || M:  | n true || N: key Tab -N2 +N1 | N1 true"),
            ("Shift+Tab", "T:  | m true || M: w:focus +M1 | M1 true || N: key Tab -N1 w:blur | BODY false"),
            ("Shift+Tab", "T: w:focus +a | a true || M: key Tab -M1 w:blur | BODY false || N:  | BODY false"),
            ("M: $('M1').focus()", if a.is_empty() { "T: -a w:blur | m true || M: w:focus +M1 | M1 true || N:  | BODY false" } else { "T:  | a true || M:  | BODY false || N:  | BODY false" }),
            ("click 5 30", if a.is_empty() { "T:  | m true || M:  | M1 true || N:  | BODY false" } else { "T: -a w:blur | m true || M: w:focus +M1 | M1 true || N:  | BODY false" }),
            ("M: $('n').focus()", "T:  | m true || M: -M1 w:blur +n | n true || N: w:focus | BODY true"),
            ("M: $('M1').focus()", "T:  | m true || M: w:focus -n +M1 | M1 true || N: w:blur | BODY false"),
        ]);
    }
}

#[test]
fn frames_with_other_orders() {
    let words = format!("{}<p>words", log("F"));
    check("no stops", &mut load(&frame("f", "", 90, &words)), &[
        ("click 5 8", "T: +a | a true || F:  | BODY false"),
        ("Tab", "T: key Tab -a w:blur | f true || F: w:focus | BODY true"),
        ("Tab", "T: w:focus +b | b true || F: key Tab w:blur | BODY false"),
        ("Shift+Tab", "T: key Tab -b w:blur | f true || F: w:focus | BODY true"),
        ("Shift+Tab", "T: w:focus +a | a true || F: key Tab w:blur | BODY false"),
    ]);
    check("no stops, another origin", &mut load(&frame("f", SB, 90, &words)), &[
        ("click 5 8", "T: +a | a true || F:  | BODY false"),
        ("Tab", "T: key Tab -a w:blur w:focus +b | b true || F: w:focus w:blur | BODY false"),
        ("Shift+Tab", "T: key Tab -b w:blur w:focus +a | a true || F: w:focus w:blur | BODY false"),
    ]);
    for kind in ["", SB] {
        check("tabindex", &mut load(&frame("f", kind, 90, &format!("{}<p id=z tabindex=0>0</p><p id=t tabindex=2>2", log("F")))), &[
            ("click 5 8", "T: +a | a true || F:  | BODY false"),
            ("Tab", "T: key Tab -a w:blur | f true || F: w:focus +t | t true"),
            ("Tab", "T:  | f true || F: key Tab -t +z | z true"),
            ("Tab", "T: w:focus +b | b true || F: key Tab -z w:blur | BODY false"),
            ("Shift+Tab", "T: key Tab -b w:blur | f true || F: w:focus +z | z true"),
            ("Shift+Tab", "T:  | f true || F: key Tab -z +t | t true"),
            ("Shift+Tab", "T: w:focus +a | a true || F: key Tab -t w:blur | BODY false"),
        ]);
    }
}

/// Only the person's Tab is a step: a page cannot make one up, and a frame that keeps it, or is too busy to look at it, does
/// not keep the person.
#[test]
fn tab_is_the_persons() {
    for kind in ["", SB] {
        let mut e = load(&frame("f", kind, 90, &two("F")));
        click(&mut e, 5.0, 8.0);
        eval(&mut e, "L.length=0;for(const t of [window,a,f])t.dispatchEvent(new KeyboardEvent('keydown',{key:'Tab',keyCode:9,bubbles:true}))");
        assert_eq!(state(&mut e), "T: key Tab key Tab key Tab | a true || F:  | BODY false", "{kind}");
        // It is the page's own to stop, as ever.
        eval(&mut e, "addEventListener('keydown',e=>e.preventDefault(),{once:true})");
        key(&mut e, "Tab");
        assert_eq!(state(&mut e), "T: key Tab | a true || F:  | BODY false", "{kind}");
        key(&mut e, "Tab");
        run(&mut e, "F", "addEventListener('keydown',e=>e.preventDefault())");
        key(&mut e, "Tab");
        assert_eq!(state(&mut e), "T: key Tab -a w:blur | f true || F: w:focus +F1 key Tab | F1 true", "{kind}: it keeps it");
        click(&mut e, 5.0, 8.0);
        assert!(state(&mut e).starts_with("T: w:focus +a | a true"), "{kind}: a click gets out");
    }
    // Busy for longer than an answer may take: the first Tab is lost in it, the next one goes on in the page.
    let mut e = load(&frame("f", SB, 90, &format!("{}<script>addEventListener('message',e=>{{if(e.data=='hold'){{var t=Date.now();while(Date.now()-t<3500);}}}})</script>", two("F"))));
    click(&mut e, 5.0, 30.0);
    eval(&mut e, "f.contentWindow.postMessage('hold', '*')");
    turn(&mut e);
    std::thread::sleep(Duration::from_millis(200));
    let t = Instant::now();
    key(&mut e, "Tab");
    turn(&mut e);
    assert_eq!(eval(&mut e, "document.activeElement.id"), "f");
    std::thread::sleep(Duration::from_millis(1100));
    key(&mut e, "Tab");
    assert_eq!(eval(&mut e, "document.activeElement.id"), "b");
    assert!(t.elapsed() < Duration::from_millis(2500), "the page waited: {:?}", t.elapsed());
    quiet(&mut e);
    assert_eq!(eval(&mut e, "document.activeElement.id"), "b", "what it says of the lost one is too late");
}

/// The focus goes one step: to the document around a frame or to the one beside it. The page two steps up is not named by it
/// (owed: AETHER-FRAME-FOCUS-FAR), and an element never is.
#[test]
fn the_focus_goes_no_farther() {
    let m = format!("{}<body style='margin:0'><input id=M1 style='display:block;height:20px'>{}", log("M"), frame("n", SB, 40, &two("N")));
    check("from a frame in a frame", &mut load(&frame("m", "", 90, &m)), &[
        ("click 5 62", "T: w:blur | m true || M:  | n true || N: w:focus +N1 | N1 true"),
        ("N: top.focus()", "T:  | m true || M:  | n true || N:  | N1 true"),
        ("N: try { parent.document.getElementById('M1').focus() } catch (x) { L.push(x.name) }", "T:  | m true || M:  | n true || N: SecurityError | N1 true"),
        ("N: parent.focus()", "T:  | m true || M: w:focus | BODY true || N: -N1 w:blur | BODY false"),
    ]);
}

mod loopback; // SR1885: no request leaves this computer
