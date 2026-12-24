// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-SELECT (LEDGER SR1886): a person selects and copies text in a page inside the page. Each document keeps a
//! selection of its own, whatever another does; a drag stays in the document it began in; Ctrl+A and Ctrl+C are those of the
//! document that has the focus.
//!
//! The rows are Chromium 158's, by real mouse and key events (docs/dev/evidence/wave36-seat/aetherrealm/focus.txt).

use aether::{api::events::Event, frames, AetherEngine};
use bandy::SMessage;
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

fn attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;")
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

/// Text at the top of the page (line y = 15) and a frame of 400 x 100 at y = 100 with a line at 115 and, 400 px down, another.
fn page(frame: &str, inner: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame-select");
    let style = "<style>body{margin:0;font:20px monospace}p{margin:0;height:30px;line-height:30px;white-space:nowrap}</style>";
    let doc = format!("<!doctype html>{style}<p id=q>frame words here</p>{inner}<div style='height:370px'></div><p id=z>last line</p>");
    let mut e = AetherEngine::new();
    e.load_html("http://frameselect.test/", &format!("<!doctype html>{style}<p id=p>page words there</p><div style='height:70px'></div><iframe id=i {frame} style='display:block;border:0;width:400px;height:100px' srcdoc=\"{}\"></iframe>", attr(&doc)), true);
    quiet(&mut e);
    e
}

fn at(e: &mut AetherEngine, ev: fn(f64, f64) -> Event, p: (f64, f64)) {
    e.handle_event(ev(p.0, p.1));
}

fn press(e: &mut AetherEngine, p: (f64, f64)) {
    at(e, Event::MouseDown, p);
    at(e, Event::MouseUp, p);
}

fn drag(e: &mut AetherEngine, a: (f64, f64), b: (f64, f64)) {
    at(e, Event::MouseMove, a);
    at(e, Event::MouseDown, a);
    at(e, Event::MouseMove, ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
    at(e, Event::MouseMove, b);
    at(e, Event::MouseUp, b);
    quiet(e);
}

fn copy(e: &mut AetherEngine) -> Option<String> {
    match e.copy_selection() {
        Some(SMessage::BrowserClipboardSet(t)) => Some(t),
        None => None,
        other => panic!("{other:?}"),
    }
}

/// What the page has selected, what the frame has, and where the focus is, as script sees it.
const BOTH: &str = "getSelection() + '|' + i.contentWindow.getSelection() + '|' + document.activeElement.nodeName";

/// Whether the highlight is painted in the box.
fn marked(e: &AetherEngine, (x0, y0): (usize, usize), (x1, y1): (usize, usize)) -> bool {
    let (w, s) = (e.width as usize, e.surface());
    (y0..y1).any(|y| (x0..x1).any(|x| s[(y * w + x) * 4..(y * w + x) * 4 + 3] == [209, 103, 51]))
}

const PAGE: ((usize, usize), (usize, usize)) = ((0, 0), (400, 30));
const FRAME: ((usize, usize), (usize, usize)) = ((0, 100), (400, 130));

#[test]
fn each_document_keeps_its_own() {
    let mut e = page("", "");
    assert_eq!(eval(&mut e, BOTH), "||BODY");
    drag(&mut e, (1.0, 15.0), (399.0, 15.0));
    assert_eq!(eval(&mut e, BOTH), "page words there||BODY");
    assert_eq!(copy(&mut e).as_deref(), Some("page words there"));
    assert!(marked(&e, PAGE.0, PAGE.1) && !marked(&e, FRAME.0, FRAME.1));
    // The focus goes into the frame, which has nothing selected: the page's words stay, and are not what is copied.
    press(&mut e, (5.0, 115.0));
    quiet(&mut e);
    assert_eq!(eval(&mut e, BOTH), "page words there||IFRAME");
    assert_eq!(copy(&mut e), None);
    drag(&mut e, (1.0, 115.0), (399.0, 115.0));
    assert_eq!(eval(&mut e, BOTH), "page words there|frame words here|IFRAME");
    assert_eq!(copy(&mut e).as_deref(), Some("frame words here"), "of the document that has the focus");
    assert!(marked(&e, PAGE.0, PAGE.1) && marked(&e, FRAME.0, FRAME.1), "both are shown");
    // The frame's text is under it scrolled too: the mark goes with it, and a press finds what is there.
    eval(&mut e, "i.contentWindow.scrollTo(0, 400)");
    quiet(&mut e);
    assert!(!marked(&e, FRAME.0, (400, 200)), "scrolled away");
    drag(&mut e, (1.0, 185.0), (399.0, 185.0));
    assert_eq!(copy(&mut e).as_deref(), Some("last line"));
    assert!(marked(&e, (0, 170), (400, 200)));
    // A press in the page leaves the frame's; the page has the focus again and nothing of its own.
    press(&mut e, (1.0, 15.0));
    quiet(&mut e);
    assert_eq!(eval(&mut e, BOTH), "|last line|BODY");
    assert_eq!(copy(&mut e), None);
}

/// What a foreign frame answers the person's copy with: it comes a moment later.
fn copy_far(e: &mut AetherEngine) -> Option<String> {
    assert_eq!(copy(e), None, "not at once");
    quiet(e);
    match e.take_copied() {
        Some(SMessage::BrowserClipboardSet(t)) => Some(t),
        None => None,
        other => panic!("{other:?}"),
    }
}

const FOREIGN: &str = "sandbox=allow-scripts";

/// A press in a frame of another origin leaves what the page has selected, and what is copied then is not the page's.
#[test]
fn a_press_in_a_foreign_frame_keeps_the_pages() {
    let mut e = page(FOREIGN, "");
    drag(&mut e, (1.0, 15.0), (399.0, 15.0));
    press(&mut e, (5.0, 115.0));
    quiet(&mut e);
    assert_eq!(eval(&mut e, "getSelection() + '|' + document.activeElement.nodeName"), "page words there|IFRAME");
    assert!(marked(&e, PAGE.0, PAGE.1), "and it is still shown");
    assert_eq!(copy_far(&mut e), None, "nothing is selected in the document that has the focus");
}

#[test]
fn a_foreign_frame_selects_and_copies() {
    let mut e = page(FOREIGN, "");
    drag(&mut e, (1.0, 115.0), (399.0, 115.0));
    assert!(marked(&e, FRAME.0, FRAME.1), "its own picture shows it");
    assert_eq!(copy_far(&mut e).as_deref(), Some("frame words here"));
    assert!(e.take_copied().is_none(), "once");
    e.select_all();
    quiet(&mut e);
    assert_eq!(copy_far(&mut e).as_deref(), Some("frame words here\n\nlast line"), "Ctrl+A with the focus in it");
    assert_eq!(eval(&mut e, "'' + getSelection()"), "", "and nothing of the page");
    // With the focus back in the page the copy is the page's.
    drag(&mut e, (1.0, 15.0), (399.0, 15.0));
    assert_eq!(copy(&mut e).as_deref(), Some("page words there"));
    quiet(&mut e);
    assert!(e.take_copied().is_none());
}

/// A frame of another origin in one of another origin: the step goes down and the answer comes up.
#[test]
fn a_foreign_frame_in_a_foreign_frame() {
    let deep = "<iframe sandbox=allow-scripts style='display:block;border:0;width:300px;height:40px' srcdoc=\"<style>body{margin:0;font:20px monospace}</style><p style='margin:0;line-height:30px'>deep text</p>\"></iframe>";
    let mut e = page(FOREIGN, deep);
    drag(&mut e, (1.0, 145.0), (290.0, 145.0));
    assert_eq!(copy_far(&mut e).as_deref(), Some("deep text"));
}

/// The cap is counted in the frame too: at it the text comes, one byte over nothing does.
#[test]
fn a_foreign_copy_has_a_cap() {
    let after = "\n\nlast line".len(); // what the page has below it, selected with it
    for (n, want) in [(1usize << 20, Some(1usize << 20)), ((1 << 20) + 1, None)] {
        let mut e = page(FOREIGN, &format!("<script>document.body.textContent = 'x'.repeat({})</script>", n - after));
        press(&mut e, (5.0, 115.0));
        e.select_all();
        // A debug build may be longer than an answer's second at so much text, and each copy ends the one before it: a second for
        // each, and the person asks again.
        let got = (0..20).find_map(|_| {
            assert_eq!(copy(&mut e), None);
            let end = Instant::now() + Duration::from_millis(1100);
            loop {
                aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 20);
                e.tick();
                match e.take_copied() {
                    Some(SMessage::BrowserClipboardSet(t)) => return Some(t),
                    _ if Instant::now() > end => return None,
                    _ => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        });
        assert_eq!(got.map(|t| t.len()), want, "{n} bytes");
    }
}

/// No script asks for a copy, in the page or in the frame, and none sees what a copy brought.
#[test]
fn script_copies_nothing() {
    let tries = "for (const t of ['keydown', 'keypress', 'keyup']) for (const o of [document, document.body, window]) o.dispatchEvent(new KeyboardEvent(t, { key: 'c', code: 'KeyC', ctrlKey: true, metaKey: true, bubbles: true, cancelable: true }));\
        document.execCommand('copy'); document.dispatchEvent(new ClipboardEvent('copy', { bubbles: true })); navigator.clipboard.writeText('mine').catch(() => 0);";
    let mut e = page(FOREIGN, &format!("<script>addEventListener('message', () => {{ getSelection().selectAllChildren(q); {tries} parent.postMessage('done', '*') }}); addEventListener('mousedown', () => {{ {tries} }})</script>"));
    eval(&mut e, "var got = []; onmessage = e => got.push(typeof e.data + e.data); 0");
    press(&mut e, (5.0, 115.0));
    quiet(&mut e);
    eval(&mut e, &format!("i.contentWindow.postMessage(1, '*'); {tries} 0"));
    quiet(&mut e);
    assert_eq!(eval(&mut e, "got.join()"), "stringdone", "the frame tried");
    assert!(e.take_copied().is_none(), "and nothing was copied");
    // What a page writes in a click is its own writing, on a road of its own, and no copy of the person's.
    eval(&mut e, "document.onclick = () => navigator.clipboard.writeText('mine').then(() => got.push('wrote')); 0");
    press(&mut e, (300.0, 15.0));
    quiet(&mut e);
    assert_eq!(eval(&mut e, "document.onclick = null; got.pop()"), "wrote");
    assert!(e.take_copied().is_none(), "a script's text does not pass for the person's copy");
    press(&mut e, (5.0, 115.0));
    eval(&mut e, "i.contentWindow.postMessage(1, '*'); 0"); // it selects its words again
    quiet(&mut e);
    // The person's copy now: its text is on no road a script has.
    eval(&mut e, "got.length = 0; navigator.clipboard.readText().then(t => got.push(t), e => got.push(e.name)); 0");
    let Some(t) = copy_far(&mut e) else { panic!("the person's own copy") };
    assert!(t.starts_with("frame words here"));
    quiet(&mut e);
    assert_eq!(eval(&mut e, "got.join() + (Object.getOwnPropertyNames(window).some(n => { try { return typeof window[n] === 'string' && window[n].includes('frame words') } catch (e) {} }) ? 'SEEN' : '')"), "NotAllowedError");
}

#[test]
fn a_drag_stays_where_it_began() {
    let mut e = page("", "");
    drag(&mut e, (1.0, 15.0), (399.0, 115.0));
    assert_eq!(eval(&mut e, BOTH), "page words there||BODY", "from the page over the frame");
    drag(&mut e, (1.0, 115.0), (399.0, 15.0));
    assert_eq!(eval(&mut e, "i.contentWindow.getSelection().anchorNode.data + '|' + getSelection()"), "frame words here|page words there", "from the frame over the page");
}

#[test]
fn words_blocks_and_everything() {
    let mut e = page("", "");
    (0..2).for_each(|_| press(&mut e, (20.0, 115.0)));
    assert_eq!(copy(&mut e).as_deref(), Some("frame"), "a double click: the word");
    press(&mut e, (20.0, 115.0));
    assert_eq!(copy(&mut e).as_deref(), Some("frame words here"), "a third: the block");
    e.select_all();
    assert_eq!(copy(&mut e).as_deref(), Some("frame words here\n\nlast line"), "Ctrl+A with the focus in the frame");
    assert_eq!(eval(&mut e, "'' + getSelection()"), "", "and nothing of the page");
    press(&mut e, (300.0, 15.0));
    e.select_all();
    assert_eq!(copy(&mut e).as_deref(), Some("page words there"), "with it in the page");
}

#[test]
fn script_has_a_selection_a_document() {
    let mut e = page("", "<script>var n = 0; document.addEventListener('selectionchange', () => n++)</script>");
    eval(&mut e, "var pages = 0, w = i.contentWindow, d = i.contentDocument; document.addEventListener('selectionchange', () => pages++); var q = d.getElementById('q'), s = w.getSelection();
        s.setBaseAndExtent(q.firstChild, 6, q.firstChild, 11)");
    quiet(&mut e);
    for (src, want) in [
        ("s === d.getSelection()", "true"),
        ("s === getSelection()", "false"),
        ("getSelection() === document.getSelection()", "true"),
        ("w.eval('getSelection()') === s", "true"),
        ("s + ''", "words"),
        ("s.rangeCount + ' ' + s.type + ' ' + s.direction + ' ' + getSelection().rangeCount", "1 Range forward 0"),
        ("var r = s.getRangeAt(0); r === s.getRangeAt(0)", "true"),
        ("[w.n, pages].join()", "1,0"),
        // A change to the page's leaves the frame's range the same object.
        ("getSelection().selectAllChildren(p); (r === s.getRangeAt(0)) + ' ' + getSelection()", "true page words there"),
        // A mutation of the frame moves the frame's range.
        ("q.firstChild.insertData(0, 'the '); s + ' ' + s.anchorOffset", "words 10"),
        ("s.containsNode(q, true) + ' ' + s.containsNode(p, true)", "true false"),
        // A document's selection holds its own points only.
        ("s.setBaseAndExtent(p.firstChild, 0, p.firstChild, 2); s + ''", "words"),
        ("getSelection().collapse(q, 0); getSelection() + ''", "page words there"),
        ("w.document.execCommand('selectAll'); (s + '').split('\\n')[0]", "the frame words here"),
        ("s.removeAllRanges(); s.rangeCount + ' ' + getSelection()", "0 page words there"),
    ] {
        assert_eq!(eval(&mut e, src), want, "{src}");
    }
    // The frame is gone, and its selection with it.
    eval(&mut e, "s.selectAllChildren(q); i.remove()");
    quiet(&mut e);
    assert_eq!(copy(&mut e).as_deref(), Some("page words there"));
}

#[test]
fn a_frame_in_a_frame_has_its_own() {
    let deep = "<iframe id=j style='display:block;border:0;width:300px;height:40px' srcdoc=\"<style>body{margin:0;font:20px monospace}</style><p style='margin:0;line-height:30px'>deep text</p>\"></iframe>";
    let mut e = page("", deep);
    drag(&mut e, (1.0, 145.0), (290.0, 145.0));
    assert_eq!(copy(&mut e).as_deref(), Some("deep text"));
    assert_eq!(eval(&mut e, "getSelection() + '|' + i.contentWindow.getSelection() + '|' + i.contentWindow.frames[0].getSelection()"), "||deep text");
    assert!(marked(&e, (0, 130), (300, 160)));
}

/// A frame that brings its own @font-face set is laid out again for every paint; its selection shows there too.
#[test]
fn a_frame_with_fonts_of_its_own() {
    let mut e = page("", "<style>@font-face{font-family:none;src:local('none')}</style>");
    drag(&mut e, (1.0, 115.0), (399.0, 115.0));
    assert_eq!(copy(&mut e).as_deref(), Some("frame words here"));
    assert!(marked(&e, FRAME.0, FRAME.1));
}
