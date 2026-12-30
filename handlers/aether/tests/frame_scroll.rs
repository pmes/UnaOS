// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-SCROLL (LEDGER SR1772): the wheel and the scroll keys over a page inside the page. The numbers are Chromium
//! 158's, by real wheel and key events (docs/dev/evidence/wave36-seat/aetherrealm/scroll.txt), one list for a frame of the
//! page's origin and for one of another. One thing is ours: after a key of a sandboxed frame went on to the page, Chromium
//! gives the next ones to nobody or to the page; here they are the frame's again, as in a frame of the page's origin there.

use aether::{api::events::Event, frames, AetherEngine};
use std::time::{Duration, Instant};

fn attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;")
}

const KINDS: [&str; 2] = ["", "sandbox='allow-scripts'"];

fn load(html: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame-scroll");
    let mut e = AetherEngine::new();
    e.handle_event(Event::Resize(800, 400));
    e.load_html("http://framescroll.test/", html, true);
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
        assert!(Instant::now() < end, "never quiet");
        still = if turn(e) || frames::busy() { 0 } else { still + 1 };
    }
}

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap_or_else(|err| format!("THROW {err}"))
}

fn wheel(e: &mut AetherEngine, x: f64, y: f64, dy: f64) {
    e.handle_event(Event::MouseMove(x, y));
    e.handle_event(Event::Scroll(0.0, dy));
}

fn key(e: &mut AetherEngine, k: &str) {
    e.handle_event(Event::KeyDown(k.into()));
    if k.chars().count() == 1 {
        e.handle_event(Event::Text(k.into()));
    }
}

fn click(e: &mut AetherEngine, x: f64, y: f64) {
    e.handle_event(Event::MouseMove(x, y));
    e.handle_event(Event::MouseDown(x, y));
    e.handle_event(Event::MouseUp(x, y));
}

/// The page of `cr/scroll.py`: a frame of 300 by 200 at (100, 50) with 900 px in it, in a page of 3000.
fn page(attrs: &str, css: &str, inner: &str, body: &str) -> AetherEngine {
    let doc = format!(
        "<!doctype html><style>body{{margin:0}}{css}</style>{inner}{body}<script>var L=[];addEventListener('wheel',e=>L.push('F:wheel'),{{passive:true}});addEventListener('scroll',e=>L.push('F:scroll'));\
         addEventListener('message',e=>{{var b=document.getElementById('b');e.source.postMessage([scrollY,b?b.scrollTop:'-',L.splice(0).filter((x,i,a)=>x!==a[i-1]).join(' ')],'*')}})</script>"
    );
    load(&format!(
        "<!doctype html><style>body{{margin:0}}iframe{{position:absolute;left:100px;top:50px;width:300px;height:200px;border:0}}</style><iframe id=i {attrs} srcdoc=\"{}\"></iframe><div style='height:3000px'></div>\
         <script>var L=[],got;addEventListener('wheel',e=>L.push('T:wheel'),{{passive:true}});addEventListener('scroll',e=>L.push('T:scroll'));addEventListener('message',e=>got=e.data)</script>",
        attr(&doc)
    ))
}

const TALL: &str = "<div style='height:900px'>tall</div>";

/// The page's offset, the frame's, a box's in it | who heard what.
fn state(e: &mut AetherEngine) -> String {
    quiet(e);
    eval(e, "got=['?'];i.contentWindow.postMessage(1,'*')");
    quiet(e);
    eval(e, "[scrollY,got[0],got[1]].join() + ' | ' + L.splice(0).filter((x,i,a)=>x!==a[i-1]).concat(got[2]||[]).join(' ')")
}

fn check(name: &str, e: &mut AetherEngine, steps: &[(&str, &str)]) {
    let mut bad = Vec::new();
    for (what, want) in steps {
        match what.split_once(' ') {
            Some(("wheel", v)) => wheel(e, 200.0, 100.0, v.parse().unwrap()),
            // Over the frame where it still is when the page has scrolled by 100.
            Some(("wheel60", v)) => wheel(e, 200.0, 60.0, v.parse().unwrap()),
            Some(("key", k)) => key(e, if k == "Space" { " " } else { k }),
            _ if *what == "top" => drop(eval(e, "scrollTo(0,0)")),
            _ => click(e, 200.0, 100.0),
        }
        let seen = state(e);
        if seen != *want {
            bad.push(format!("  {what}:\n    {seen}\n    {want}"));
        }
    }
    assert!(bad.is_empty(), "{name}\n{}", bad.join("\n"));
}

#[test]
fn a_step_is_spent_in_the_frame_or_goes_on_whole() {
    for kind in KINDS {
        check(kind, &mut page(kind, "", "", TALL), &[
            ("wheel 120", "0,120,- | F:wheel F:scroll"),
            ("wheel 5000", "0,700,- | F:wheel F:scroll"),
            ("wheel 100", "100,700,- | T:scroll F:wheel"),
            ("wheel60 -60", "100,640,- | F:wheel F:scroll"),
            ("top", "0,640,- | T:scroll"),
            ("click", "0,640,- | "),
            ("key Home", "0,0,- | F:scroll"),
            ("key Down", "0,40,- | F:scroll"),
            ("key PageDown", "0,215,- | F:scroll"),
            ("key Space", "0,390,- | F:scroll"),
            ("key End", "0,700,- | F:scroll"),
            ("key Down", "40,700,- | T:scroll"),
            ("key PageDown", "390,700,- | T:scroll"),
            ("key Space", "390,700,- | "),
            ("key Up", "390,660,- | F:scroll"),
            ("key Home", "390,0,- | F:scroll"),
            ("key Up", "350,0,- | T:scroll"),
        ]);
    }
}

#[test]
fn overscroll_behavior_keeps_it_in() {
    for kind in KINDS {
        check(kind, &mut page(kind, "html{overscroll-behavior:contain}", "", TALL), &[
            ("wheel 120", "0,120,- | F:wheel F:scroll"),
            ("wheel 5000", "0,700,- | F:wheel F:scroll"),
            ("wheel 100", "0,700,- | F:wheel"),
            ("wheel -60", "0,640,- | F:wheel F:scroll"),
        ]);
    }
}

/// `overflow: hidden` on the root, `scrolling=no` on the `<iframe>`, and a document that fits: the person scrolls the page.
#[test]
fn a_frame_that_does_not_scroll_lets_the_page() {
    let wheel = [("wheel 120", "120,0,- | T:scroll F:wheel"), ("wheel60 -60", "60,0,- | T:scroll F:wheel"), ("top", "0,0,- | T:scroll")];
    let keys = [("click", "0,0,- | "), ("key Home", "0,0,- | "), ("key Down", "40,0,- | T:scroll"), ("key PageDown", "390,0,- | T:scroll"), ("key Space", "390,0,- | "), ("key End", "2600,0,- | T:scroll"), ("key Down", "2600,0,- | "), ("key Up", "2560,0,- | T:scroll"), ("key Home", "0,0,- | T:scroll")];
    for kind in KINDS {
        for (attrs, css, body) in [("", "html{overflow:hidden}", TALL), ("scrolling=no", "", TALL), ("", "", "<p>short</p>")] {
            let mut e = page(&format!("{kind} {attrs}"), css, "", body);
            check(&format!("{kind} {attrs} {css} {body}"), &mut e, &wheel);
            check(&format!("{kind} {attrs} {css} {body}"), &mut e, &keys);
        }
        // A script may still scroll what the person may not.
        let mut e = page(kind, "html{overflow:hidden}", "", &format!("{TALL}<script>addEventListener('message', e => {{ if (e.data == 'go') scrollTo(0, 90) }}, true)</script>"));
        eval(&mut e, "i.contentWindow.postMessage('go', '*')");
        assert_eq!(state(&mut e), "0,90,- | F:scroll", "{kind}");
    }
}

#[test]
fn the_inner_box_first() {
    for kind in KINDS {
        check(kind, &mut page(kind, "", "<div id=b style='height:100px;overflow:auto'><div style='height:250px'>in</div></div>", TALL), &[
            ("wheel60 120", "0,0,120 | F:wheel"),
            ("wheel60 5000", "0,0,150 | F:wheel"),
            ("wheel60 100", "0,100,150 | F:wheel F:scroll"),
            ("wheel60 -60", "0,40,150 | F:wheel F:scroll"),
        ]);
        // What is laid out again is where it was.
        let mut e = page(kind, "", "<div id=b style='height:100px;overflow:auto'><div style='height:250px'>in</div></div>", TALL);
        wheel(&mut e, 200.0, 60.0, 70.0);
        assert_eq!(state(&mut e), "0,0,70 | F:wheel", "{kind}");
        eval(&mut e, "document.body.append('more'); i.style.width = '280px'");
        assert_eq!(state(&mut e), "0,0,70 | ", "{kind}: after a layout");
    }
}

/// `scrollTo` and its like in a frame move the frame; nothing of it reaches the page's offset (it did: they were the page's).
#[test]
fn a_frames_script_scrolls_the_frame() {
    for kind in KINDS {
        let mut e = page(kind, "", "", &format!("{TALL}<script>addEventListener('message',e=>{{if(!e.data.run)return;e.stopImmediatePropagation();var r;try{{r=eval(e.data.run)}}catch(x){{r=''+x}}e.source.postMessage([String(r)],'*')}},true)</script>"));
        eval(&mut e, "scrollTo(0, 30)");
        quiet(&mut e);
        eval(&mut e, "L.length = 0");
        for (run, want) in [
            ("scrollTo(0, 100); [scrollX, scrollY, pageXOffset, pageYOffset, document.documentElement.scrollTop].join()", "0,100,0,100,100"),
            ("scrollBy(0, 50); scrollBy({top: 25}); [scrollY, document.scrollingElement.scrollTop].join()", "175,175"),
            ("scroll({top: 60}); scrollY", "60"),
            ("scrollTo(NaN, -20); scrollY", "0"),
            ("document.documentElement.scrollTop = 210; scrollY", "210"),
            ("document.documentElement.scrollBy(0, -10); document.documentElement.scrollTo({top: document.documentElement.scrollTop + 40}); scrollY", "240"),
            ("scrollTo(0, 1e9); scrollY", "700"),
        ] {
            eval(&mut e, &format!("got=null;i.contentWindow.postMessage({{run:{run:?}}},'*')"));
            quiet(&mut e);
            assert_eq!(eval(&mut e, "got + ' ' + scrollY + ' ' + L"), format!("{want} 30 "), "{kind}: {run}");
        }
    }
}

/// A frame that gets bigger, or a document that gets shorter, is not left scrolled past its end.
#[test]
fn the_offset_is_clamped_again() {
    for kind in KINDS {
        let mut e = page(kind, "", "", "<div id=d style='height:900px'>tall</div><script>addEventListener('message',e=>{if(e.data.h)document.getElementById('d').style.height=e.data.h+'px'},true)</script>");
        wheel(&mut e, 200.0, 100.0, 5000.0);
        assert_eq!(state(&mut e), "0,700,- | F:wheel F:scroll", "{kind}");
        eval(&mut e, "i.style.height = '300px'");
        assert_eq!(state(&mut e), "0,600,- | F:scroll", "{kind}: a bigger frame");
        eval(&mut e, "i.contentWindow.postMessage({h: 500}, '*')");
        assert_eq!(state(&mut e), "0,200,- | F:scroll", "{kind}: a shorter document");
        eval(&mut e, "i.contentWindow.postMessage({h: 100}, '*')");
        assert_eq!(state(&mut e), "0,0,- | F:scroll", "{kind}: one that fits");
    }
}

/// The picture of a scrolled frame is that of the page with the same content scrolled as far; and a click finds what is there. The text is
/// the tree's face (SR2097), so that the click meets the same line on every machine: the inside of paragraph 6, which has no border, for a
/// click on a border's box is counted wrong in a frame of the page's own engine (SR2096, the test below).
#[test]
fn a_scrolled_frame_is_painted_and_hit_where_it_is() {
    let content = "<!doctype html>".to_string() + &tree_face::rules_with_the_face_inside() + "<style>body{margin:0;font-size:14px}i{display:block}p{margin:20px;padding:10px;border:1px solid #888}</style><div style='position:fixed;top:0;left:200px;width:50px;height:20px;background:#abc'></div><div style='position:sticky;top:0;height:18px;background:#fc8'>sticky</div>"
        + &(0..60).map(|n| format!("<p id=p{n}><i id=i{n}>line {n}</i></p>")).collect::<String>()
        + "<script>onclick=e=>{(parent||window).postMessage([e.target.id,e.clientY,e.pageY,e.offsetY].join(),'*')}</script>";
    let drive = |html: &str| {
        let mut e = load(html);
        eval(&mut e, "var hit;onmessage=e=>hit=e.data");
        for by in [137.0, 300.0, -100.0] {
            wheel(&mut e, 60.0, 100.0, by);
            quiet(&mut e);
        }
        // A scroll lays nothing out; the click does: both pictures.
        let scrolled = e.surface().to_vec();
        click(&mut e, 60.0, 90.0);
        quiet(&mut e);
        ([scrolled, e.surface().to_vec()].concat(), eval(&mut e, "hit"))
    };
    let page = drive(&content);
    // The page's text is in the tree's face; a frame whose picture is the same has it too.
    let list = aether::fonts::parse_family_list(tree_face::NAME).unwrap();
    tree_face::came(aether::fonts::face(&aether::fonts::FontSel::new(aether::fonts::intern_family_list(list), 400, false)).map(|f| f.family.as_str()));
    assert_eq!(page.1, "i6,90,427,12", "the inside of paragraph 6");
    for kind in KINDS {
        let frame = drive(&format!("<!doctype html><style>body{{margin:0}}iframe{{display:block;border:0;width:800px;height:400px}}</style><iframe {kind} srcdoc=\"{}\"></iframe>", attr(&content)));
        assert_eq!(frame.1, page.1, "{kind}");
        let differ = page.0.chunks(4).zip(frame.0.chunks(4)).filter(|(a, b)| a != b).count();
        assert_eq!(differ, 0, "{kind}: pixels");
    }
}

/// KNOWN DEFECT (SR2096): in a plain frame, whose document has the page's own engine, a script reads an element's place and size as nothing,
/// and a click's offset is counted from the border's outer edge. A box at (20, 20), 200 by 60, 10 of padding and 7 of border, clicked at
/// (60, 50). Chromium 158, for the page and both frames: `p 33 23 | 20 20 234 94 | 234`.
#[test]
fn a_frame_measures_its_own_boxes_known_defect() {
    const CHROMIUM: &str = "p 33 23 | 20 20 234 94 | 234";
    let inner = "<!doctype html><style>body{margin:0}#p{margin:20px;padding:10px;border:7px solid #888;height:60px;width:200px}</style><div id=p></div><script>onclick=e=>{var p=document.getElementById('p'),r=p.getBoundingClientRect();(parent||window).postMessage(`${e.target.id} ${e.offsetX} ${e.offsetY} | ${r.left} ${r.top} ${r.width} ${r.height} | ${p.offsetWidth}`,'*')}</script>";
    let frame = |kind: &str| format!("<!doctype html><style>body{{margin:0}}iframe{{display:block;border:0;width:800px;height:400px}}</style><iframe {kind} srcdoc=\"{}\"></iframe>", attr(inner));
    for (what, html, want) in [("the page", inner.to_string(), CHROMIUM), ("a sandboxed frame", frame(KINDS[1]), CHROMIUM), ("a plain frame", frame(KINDS[0]), "p 40 30 | 0 0 0 0 | 0")] {
        let mut e = load(&html);
        eval(&mut e, "var hit;onmessage=e=>hit=e.data");
        quiet(&mut e);
        click(&mut e, 60.0, 50.0);
        quiet(&mut e);
        assert_eq!(eval(&mut e, "hit"), want, "SR2096 {what}, today (Chromium 158: {CHROMIUM})");
    }
}

/// An engine that does not answer costs the step it was given, and nothing else: the page does not wait for it.
#[test]
fn an_engine_that_is_busy_costs_one_step() {
    let mut e = page("sandbox='allow-scripts'", "", "<p>short</p>", "<script>addEventListener('message',e=>{if(e.data=='hold'){var t=Date.now();while(Date.now()-t<2500);}})</script>");
    eval(&mut e, "i.contentWindow.postMessage('hold', '*')");
    turn(&mut e);
    std::thread::sleep(Duration::from_millis(200));
    let t = Instant::now();
    wheel(&mut e, 200.0, 100.0, 120.0);
    turn(&mut e);
    assert_eq!(eval(&mut e, "scrollY"), "0");
    wheel(&mut e, 600.0, 100.0, 70.0);
    turn(&mut e);
    turn(&mut e);
    assert_eq!(eval(&mut e, "scrollY"), "70", "the page beside it");
    assert!(t.elapsed() < Duration::from_millis(1500), "the page waited: {:?}", t.elapsed());
    std::thread::sleep(Duration::from_millis(2600));
    quiet(&mut e);
    assert_eq!(eval(&mut e, "scrollY"), "70", "the answer came too late: the step is spent");
    wheel(&mut e, 600.0, 100.0, -70.0);
    wheel(&mut e, 200.0, 100.0, 50.0);
    quiet(&mut e);
    assert_eq!(eval(&mut e, "scrollY"), "50", "the next step is asked again");
}

/// A frame in a frame, of either kind: the step goes out through both, whole.
#[test]
fn through_two_frames() {
    for (a, b) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        let inner = "<body style='margin:0'><div style='height:200px'>in</div><script>onscroll=e=>top.postMessage(['in',scrollY],'*')</script>";
        let middle = format!("<body style='margin:0'><iframe {} width=200 height=100 style='display:block;border:0' srcdoc=\"{}\"></iframe><div style='height:160px'></div><script>addEventListener('scroll',e=>top.postMessage(['mid',scrollY],'*'));</script>", KINDS[b], attr(inner));
        let mut e = load(&format!("<body style='margin:0'><iframe {} style='display:block;border:0;width:300px;height:200px' srcdoc=\"{}\"></iframe><div style='height:900px'></div><script>var at={{in:0,mid:0}};onmessage=e=>at[e.data[0]]=e.data[1]</script>", KINDS[a], attr(&middle)));
        for (by, want) in [(30.0, "30,0,0"), (500.0, "100,0,0"), (40.0, "100,40,0"), (500.0, "100,60,0"), (25.0, "100,60,25")] {
            // The inner frame goes up with the middle one: the pointer is in what is left of it at the end.
            e.handle_event(Event::MouseMove(50.0, 20.0));
            e.handle_event(Event::Scroll(0.0, by));
            quiet(&mut e);
            let seen = eval(&mut e, "[at.in, at.mid, scrollY].join()");
            assert_eq!(seen, want, "{a} {b} by {by}");
        }
    }
}

mod loopback; // SR1885: no request leaves this computer
mod tree_face; // SR2097
