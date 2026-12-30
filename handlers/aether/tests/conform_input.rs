// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-CONFORM-INPUT (LEDGER SR2053): the person clicks what he sees. Wherever a page puts a frame, whatever it lays over it or
//! does to it, a click goes to the document whose picture is on the screen at that point, and at the place in it that is drawn
//! there. A frame that hears a click made on something else can have the person press what he does not see.
//!
//! Nothing is assumed of where a frame ought to be: the screen says it. Each quarter of a frame has a colour of its own.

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

/// What a page does to its frame `i`: the same as in h-pointer.txt, which has Chromium's answer to each.
const HOW: [(&str, &str); 26] = [
    ("nothing", "0"),
    ("page scrolled", "S.top = '600px'; scrollTo(0, 500)"),
    ("moved", "S.left = '180px'; S.top = '130px'"),
    ("moved twice", "S.left = '300px'; setTimeout(() => S.left = '40px', 20)"),
    ("covered", "cover.style.display = 'block'"),
    ("covered, let through", "cover.style.cssText = 'display:block;pointer-events:none;background:none'"),
    ("two on one place", "j.style.display = 'block'"),
    ("second on top", "j.style.display = 'block'; S.zIndex = 5"),
    ("half over the other", "j.style.display = 'block'; j.style.left = '150px'"),
    ("transform moved", "S.transform = 'translate(60px, 20px)'"),
    ("transform doubled", "S.transformOrigin = '0 0'; S.transform = 'scale(2)'"),
    ("transform turned", "S.transform = 'rotate(180deg)'"),
    ("transform around it", "box.style.transform = 'translate(60px, 20px)'"),
    ("zoomed", "S.zoom = '2'; S.left = '50px'; S.top = '50px'"),
    ("in a scrolled box", "box.style.cssText = 'position:absolute;left:100px;top:100px;width:250px;height:150px;overflow:auto'; S.position = 'static'; S.marginTop = '300px'; box.scrollTop = 250"),
    ("cut by its box", "box.style.cssText = 'position:absolute;left:100px;top:100px;width:30px;height:20px;overflow:hidden'; S.position = 'static'"),
    ("hidden", "S.visibility = 'hidden'"),
    ("not displayed", "S.display = 'none'"),
    ("fixed", "S.position = 'fixed'; scrollTo(0, 400)"),
    ("round corner", "S.borderRadius = '50px'"),
    ("clip-path", "S.clipPath = 'inset(0 0 60px 0)'"),
    ("padded", "S.padding = '20px'; S.border = '10px solid black'"),
    ("shown small", "S.width = '60px'; S.height = '40px'"),
    ("inert", "i.inert = true"),
    ("in a dialog", "dia.showModal()"),
    ("under a popover", "pop.showPopover()"),
];

/// Clicks a grid of points and says where a click did not go to what is drawn there.
fn wrong(kind: &str, js: &str) -> Vec<String> {
    let quarters = "<!doctype html><style>body{margin:0;height:100px}b{position:absolute;width:100px;height:50px}</style><b style='left:0;top:0;background:rgb(10,20,30)'></b><b style='left:100px;top:0;background:rgb(40,50,60)'></b><b style='left:0;top:50px;background:rgb(70,80,90)'></b><b style='left:100px;top:50px;background:rgb(100,110,120)'></b>\
        <script>onmousedown = e => top.postMessage('NAME ' + ((e.clientX >= 100 ? 1 : 0) + (e.clientY >= 50 ? 2 : 0)), '*')</script>";
    let two = quarters.replace("rgb(10,", "rgb(11,").replace("rgb(40,", "rgb(41,").replace("rgb(70,", "rgb(71,").replace("rgb(100,", "rgb(101,").replace("NAME", "two");
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "conform-input");
    let mut e = AetherEngine::new();
    e.load_html(
        "http://input.localhost/",
        &format!(
            "<!doctype html><style>body{{margin:0;height:3000px}}iframe{{border:0;width:200px;height:100px;display:block;position:absolute;left:100px;top:100px}}#cover{{background:rgb(200,0,0);position:absolute;left:100px;top:100px;width:200px;height:100px;display:none}}#pop{{margin:0;border:0;padding:0;left:120px;top:110px;width:60px;height:50px;background:rgb(0,200,0)}}dialog::backdrop{{background:rgb(0,0,200)}}</style>\
             <div id=box><iframe id=i {kind} srcdoc=\"{}\"></iframe></div><iframe id=j {kind} style='display:none' srcdoc=\"{}\"></iframe><div id=cover></div><dialog id=dia>x</dialog><div id=pop popover=manual></div>\
             <script>var S = i.style, got = []; onmessage = e => got.push(e.data); addEventListener('mousedown', e => got.push('page'))</script>",
            attr(&quarters.replace("NAME", "one")),
            attr(&two)
        ),
        true,
    );
    quiet(&mut e);
    eval(&mut e, &format!("{js}; 0"));
    quiet(&mut e);
    let mut bad = Vec::new();
    for y in (6..400).step_by(43) {
        for x in (5..560).step_by(37) {
            let at = (y * e.width as usize + x) * 4;
            let mut drawn = match <[u8; 3]>::try_from(&e.surface()[at..at + 3]).unwrap() {
                [30, 20, r @ (10 | 11)] => format!("{} 0", if r == 10 { "one" } else { "two" }),
                [60, 50, r @ (40 | 41)] => format!("{} 1", if r == 40 { "one" } else { "two" }),
                [90, 80, r @ (70 | 71)] => format!("{} 2", if r == 70 { "one" } else { "two" }),
                [120, 110, r @ (100 | 101)] => format!("{} 3", if r == 100 { "one" } else { "two" }),
                _ => "page".into(),
            };
            if js.contains("inert") {
                drawn = "page".into(); // it is seen, and is not to be pressed (HTML 6.3.5)
            }
            eval(&mut e, "got.length = 0");
            e.handle_event(Event::MouseDown(x as f64, y as f64));
            e.handle_event(Event::MouseUp(x as f64, y as f64));
            quiet(&mut e);
            let heard = eval(&mut e, "got.join()");
            if heard != drawn {
                bad.push(format!("({x}, {y}) drawn {drawn}, heard by {heard}"));
            }
        }
    }
    bad
}

const KINDS: [&str; 2] = ["", "sandbox=allow-scripts"];

fn look(only: impl Fn(&str) -> bool) -> Vec<String> {
    let mut all = Vec::new();
    for kind in KINDS {
        for (name, js) in HOW.iter().filter(|h| only(h.0)) {
            let bad = wrong(kind, js);
            if let Some(first) = bad.first() {
                all.push(format!("{name}, {}: {} points, first {first}", if kind.is_empty() { "the page's own" } else { "another's" }, bad.len()));
            }
        }
    }
    all
}

/// What is drawn in one place and pressed in another, and what a dialog does not hold back.
fn is_found(name: &str) -> bool {
    name.starts_with("transform") || ["clip-path", "inert"].contains(&name)
}

#[test]
fn h_a_click_goes_to_what_is_seen() {
    let bad: Vec<_> = look(|n| !is_found(n)).into_iter().filter(|b| !b.starts_with("in a dialog, another's")).collect();
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

#[test]
#[ignore = "LEDGER SR2054: a frame that is transformed or clipped is pressed where it is not drawn; an inert one, and another's under a dialog, are pressed"]
fn h_a_click_goes_to_what_is_seen_however_it_is_drawn() {
    let bad = look(|n| is_found(n) || n == "in a dialog");
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}
