// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-LIVE-VALUE (LEDGER SR1740): what a person or a script puts into a control of a page inside a page is drawn.
//!
//! Each content is shown twice, as a page of its own and in an `<iframe>` of the same size at the same place, and is driven
//! the same way in both: the two pictures must be the same to the byte, as they are in Chromium 158.

use aether::{AetherEngine, api::events::Event};

const HEAD: &str = "<!doctype html><style>body { margin: 8px; font: 14px sans-serif }</style>";

/// The page of `content`, 800 x 600, alone or in a frame.
fn load(content: &str, framed: bool) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame-values");
    let mut e = AetherEngine::new();
    let html = if framed {
        let doc = format!("{HEAD}{content}").replace('&', "&amp;").replace('"', "&quot;");
        format!("<!doctype html><style>body {{ margin: 0 }} iframe {{ display: block; border: 0; width: {}px; height: {}px }}</style><iframe id=\"i\" srcdoc=\"{doc}\"></iframe>", e.width, e.height)
    } else {
        format!("{HEAD}{content}")
    };
    e.load_html("http://framevalues.test/", &html, true);
    aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 1000);
    e.relayout();
    e.tick();
    e.render_frame();
    e
}

/// Runs `js` with `d` the content's document, then paints.
fn run(e: &mut AetherEngine, framed: bool, js: &str) -> Vec<u8> {
    let d = if framed { "document.getElementById('i').contentDocument" } else { "document" };
    let r = e.js_engine.as_mut().unwrap().eval_string(&format!("(function (d, f) {{ {js} }})({d}, {d}.getElementById('f')); 'ok'"));
    assert_eq!(r.as_deref(), Ok("ok"), "{js}");
    e.tick();
    e.render_frame();
    e.surface().to_vec()
}

fn text(e: &mut AetherEngine, t: &str) -> Vec<u8> {
    e.handle_event(Event::Text(t.into()));
    e.render_frame();
    e.surface().to_vec()
}

/// How many pixels differ, and the first.
fn differ(a: &[u8], b: &[u8], width: u32) -> Option<String> {
    let bad: Vec<usize> = a.chunks(4).zip(b.chunks(4)).enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| i).collect();
    bad.first().map(|i| format!("{} pixels, first at ({}, {})", bad.len(), *i as u32 % width, *i as u32 / width))
}

#[test]
fn a_frame_shows_what_its_page_shows() {
    let mut bad = Vec::new();
    for (name, content, js) in [
        ("as it lies", "<input id=f value=ab><textarea>cd</textarea><input type=checkbox checked>", ""),
        ("value", "<input id=f placeholder=p>", "f.value = 'set'"),
        ("textarea", "<textarea id=f></textarea>", "f.value = 'one\\ntwo'"),
        ("password", "<input type=password id=f>", "f.value = 'abc'"),
        ("colour", "<input type=color id=f>", "f.value = '#ff0000'"),
        ("file", "<input type=file id=f>", "var t = new DataTransfer(); t.items.add(new File(['x'], 'a.txt')); f.files = t.files; d.body.id = 'b'"),
        ("checkbox", "<input type=checkbox id=f>", "f.click()"),
        ("radio", "<input type=radio name=a checked><input type=radio name=a id=f>", "f.click()"),
        ("select", "<select id=f><option>one<option>two</select>", "f.value = 'two'"),
        ("canvas", "<canvas id=f width=90 height=40></canvas>", "var x = f.getContext('2d'); x.fillStyle = 'red'; x.fillRect(5, 5, 50, 20); d.body.id = 'b'"),
        ("focus", "<input id=f value=ab>", "f.focus()"),
        ("a selection", "<input id=f value=abcd>", "f.focus(); f.setSelectionRange(1, 3)"),
        (":focus", "<style>:focus { background: yellow }</style><input id=f value=ab>", "f.focus()"),
        (":checked", "<style>:checked + p { color: red }</style><input type=checkbox id=f><p>x</p>", "f.click()"),
        (":indeterminate", "<style>:indeterminate + p { color: red }</style><input type=checkbox id=f><p>x</p>", "f.indeterminate = true"),
        (":placeholder-shown", "<style>:placeholder-shown + p { color: red }</style><input placeholder=p id=f><p>x</p>", "f.value = 'a'"),
        (":invalid", "<style>:invalid + p { color: red }</style><input required id=f><p>x</p>", "f.value = 'a'"),
    ] {
        let shown = |framed| {
            let mut e = load(content, framed);
            let was = e.surface().to_vec();
            let now = run(&mut e, framed, js);
            assert!(framed || js.is_empty() || was != now, "{name}: nothing to see");
            (now, e.width)
        };
        let ((page, w), (frame, _)) = (shown(false), shown(true));
        bad.extend(differ(&page, &frame, w).map(|d| format!("{name}: {d}")));
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Every key is drawn as it is typed, moved over and taken back.
#[test]
fn typed_in_a_frame_is_drawn() {
    for content in ["<input id=f placeholder=p>", "<textarea id=f></textarea>", "<style>form:invalid { padding: 30px }</style><form><input id=f required minlength=2></form>"] {
        let drive = |framed| {
            let mut e = load(content, framed);
            let mut out = vec![run(&mut e, framed, "f.focus()")];
            for t in ["a", "b", "W"] {
                out.push(text(&mut e, t));
            }
            for k in ["Left", "Backspace", "Home"] {
                e.handle_event(Event::KeyDown(k.into()));
                e.render_frame();
                out.push(e.surface().to_vec());
            }
            out.push(run(&mut e, framed, "f.blur()"));
            (out, e.width)
        };
        let ((page, w), (frame, _)) = (drive(false), drive(true));
        for (i, (a, b)) in page.iter().zip(&frame).enumerate() {
            assert!(i == 0 || page[i - 1] != *a, "{content}: step {i} shows nothing new");
            assert_eq!(differ(a, b, w), None, "{content}: step {i}");
        }
    }
}

/// The page, then the same page two frames deep: each copy is painted for itself and both find the page's own control.
#[test]
fn a_frame_in_a_frame() {
    let mut page = load("<input id=f placeholder=p>", false);
    let inner = format!("{HEAD}<input id=f placeholder=p>").replace('"', "&quot;");
    let mut e = load(&format!("<style>body {{ margin: 0 }} iframe {{ display: block; border: 0; width: 800px; height: 600px }}</style><iframe id=j srcdoc=\"{inner}\"></iframe>"), true);
    run(&mut page, false, "f.focus()");
    run(&mut e, true, "d.getElementById('j').contentDocument.getElementById('f').focus()");
    for t in ["a", "b"] {
        assert_eq!(differ(&text(&mut page, t), &text(&mut e, t), e.width), None);
    }
}

/// A control taken out between two paints takes its value with it, and the one that stands there next shows its own.
#[test]
fn a_field_taken_out_leaves_nothing() {
    let drive = |framed| {
        let mut e = load("<p id=p><input id=f></p>", framed);
        let mut out = vec![run(&mut e, framed, "f.value = 'gone'; f.focus()")];
        out.push(run(&mut e, framed, "f.remove()"));
        out.push(run(&mut e, framed, "d.getElementById('p').innerHTML = '<input id=f><input value=x>'"));
        out.push(run(&mut e, framed, "f.value = 'new'"));
        out
    };
    let (page, frame) = (drive(false), drive(true));
    for (i, (a, b)) in page.iter().zip(&frame).enumerate() {
        assert_eq!(differ(a, b, 800), None, "step {i}");
    }
}

/// The boxes laid out and what was damaged when the caret of the focused field has blinked once.
fn blink(e: &mut AetherEngine) -> (u64, Vec<(u32, u32, u32, u32)>) {
    e.tick();
    e.render_frame();
    let shown = e.surface().to_vec();
    aether::perf::reset();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while e.damage_rects.is_empty() {
        assert!(std::time::Instant::now() < end, "no blink");
        std::thread::sleep(std::time::Duration::from_millis(20));
        e.tick();
    }
    let damage = e.render_frame();
    assert!(e.surface() != shown, "the caret came or went");
    (aether::perf::counters().laid_out, damage)
}

/// A caret in the page paints no frame, one in a frame that frame alone.
#[test]
fn a_blinking_caret_paints_its_own_document() {
    let many = "<p>x</p>".repeat(200);
    let page = format!(
        "<!doctype html><style>body {{ margin: 0 }} iframe {{ display: block; border: 0; width: 300px; height: 100px }}</style><input id=\"t\">\
         <iframe id=\"a\" srcdoc=\"<input id=f>\"></iframe><iframe id=\"b\" srcdoc=\"{many}\"></iframe>"
    );
    let mut e = load("", false);
    e.load_html("http://framevalues.test/two", &page, true);
    aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 1000);
    e.relayout();
    run(&mut e, false, "d.getElementById('t').focus()");
    let (top, _) = blink(&mut e);
    run(&mut e, false, "d.getElementById('a').contentDocument.getElementById('f').focus()");
    let (inside, damage) = blink(&mut e);
    let frame = e.js_engine.as_mut().unwrap().eval_string("var r = document.getElementById('a').getBoundingClientRect(); [r.x, r.y, r.width, r.height].join()").unwrap();
    assert_eq!(damage.iter().map(|d| format!("{},{},{},{}", d.0, d.1, d.2, d.3)).collect::<Vec<_>>(), [frame]);
    assert!(top == 0 && (1..20).contains(&inside), "{top} and {inside} boxes laid out; the other frame has 200 paragraphs");
}

/// A copy stands for the page's nodes while it is painted and not a moment longer, however the painting ends.
#[test]
fn a_copy_stands_for_nothing_afterwards() {
    use aether::frames;
    let e = load("<input id=f>", true);
    let doc = e.document.clone().unwrap();
    let inner = frames::get(frames::post_order()[0]).unwrap().document;
    for ends_badly in [false, true] {
        let (snap, map) = frames::snapshot(&doc, inner);
        let ask = || map.iter().filter(|&&(page, copy)| frames::original(snap.arena().as_ptr(), copy) == Some(page)).count();
        let painted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _painting = frames::alias_surfaces(&doc, &snap, &map);
            assert_eq!(ask(), map.len());
            assert_eq!(frames::original(doc.arena().as_ptr(), map[0].1), None, "only the copy is one");
            assert!(!ends_badly);
        }));
        assert_eq!((painted.is_err(), ask()), (ends_badly, 0));
    }
}

mod loopback; // SR1885: no request leaves this computer
