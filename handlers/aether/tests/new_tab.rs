// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-NEW-TAB (LEDGER SR1949, SR1950): which click, key and script of a page opens a tab, and where it comes, by the rows of
//! evidence/wave36-seat/aetherwin/{w1,w2,w3}.txt (Chromium 158).

use aether::{api::events::Event, frames, AetherEngine};
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

const CTRL: u8 = if cfg!(target_os = "macos") { bandy::MOD_SUPER } else { bandy::MOD_CONTROL };
const SHIFT: u8 = bandy::MOD_SHIFT;
const HEAD: &str = "<!doctype html><style>body{margin:0}a,button{position:absolute;left:0;width:200px;height:50px}#b{top:0}#l{top:60px}#m{top:120px}iframe{position:absolute;left:0;top:200px;border:0;width:300px;height:180px}</style><script>var out = [];
    function say(x) { top === self ? out.push('' + x) : top.postMessage('' + x, '*') } onmessage = e => out.push(e.data);
    function go(u, t, f) { var w = window.open(u, t, f); say(w === null ? 'null' : 'a window'); return w }</script>";

fn load_at(url: &str, body: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "new_tab");
    let mut e = AetherEngine::new();
    e.load_html(url, &format!("{HEAD}{body}"), true);
    quiet(&mut e);
    e
}

fn load(body: &str) -> AetherEngine {
    load_at("http://opens.test/dir/", body)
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

fn click(e: &mut AetherEngine, y: f64, mods: u8) {
    e.handle_event(Event::Held(mods));
    e.handle_event(Event::MouseDown(20.0, y));
    e.handle_event(Event::MouseUp(20.0, y));
}

/// The tabs asked for since, each `address front|behind`, and what the page said. The page itself stays where it is.
fn after(e: &mut AetherEngine) -> String {
    quiet(e);
    assert!(e.take_pending_nav().is_none(), "the page stays");
    let tabs: Vec<String> = e.take_new_tabs().into_iter().map(|t| format!("{:?} {} {}", t.nav.method, t.nav.url, if t.front { "front" } else { "behind" })).collect();
    assert!(e.take_new_tabs().is_empty(), "once");
    let said = eval(e, "out.splice(0).join()");
    format!("{}|{said}", tabs.join(" ; "))
}

const BLOCKED: Option<&str> = Some("This page tried to open a window. Aether did not let it.");

#[test]
fn a_link_opens_a_tab() {
    let one = |body: &str, act: &dyn Fn(&mut AetherEngine)| {
        let mut e = load(body);
        act(&mut e);
        after(&mut e)
    };
    let front = "Get http://opens.test/dir/n front|";
    let behind = "Get http://opens.test/dir/n behind|";
    let plain = "<a id=b href=n>x</a>";
    let hear = "<script>for (const t of ['mousedown', 'click', 'auxclick']) addEventListener(t, e => say(t + e.button + (e.ctrlKey || e.metaKey ? 'c' : '') + (e.shiftKey ? 's' : '') + e.isTrusted))</script>";
    let middle = |m: u8| move |e: &mut AetherEngine| e.handle_event(Event::Middle(20.0, 20.0, m));
    let left = |m: u8| move |e: &mut AetherEngine| click(e, 20.0, m);
    for (what, body, act, want) in [
        ("_blank", "<a id=b href=n target=_blank>x</a>", &left(0) as &dyn Fn(&mut AetherEngine), front),
        ("_BLANK, opener", "<a id=b href=n target=_BLANK rel=opener>x</a>", &left(0), front),
        ("a name", "<a id=b href=n target=kid>x</a>", &left(0), front),
        ("<base target>", "<base target=_blank><a id=b href=n>x</a>", &left(0), front),
        ("middle", plain, &middle(0), behind),
        ("middle and Shift", plain, &middle(SHIFT), front),
        ("Ctrl", plain, &left(CTRL), behind),
        ("Ctrl and Shift", plain, &left(CTRL | SHIFT), front),
        ("Shift", plain, &left(SHIFT), front),
        ("Ctrl, _blank", "<a id=b href=n target=_blank>x</a>", &left(CTRL), behind),
        ("middle, auxclick prevented", "<script>addEventListener('auxclick', e => e.preventDefault())</script><a id=b href=n>x</a>", &middle(0), "|"),
        ("middle, click prevented", "<script>addEventListener('click', e => e.preventDefault())</script><a id=b href=n>x</a>", &middle(0), behind),
        ("middle, mousedown prevented", "<script>addEventListener('mousedown', e => e.preventDefault())</script><a id=b href=n>x</a>", &middle(0), behind),
        ("Ctrl, click prevented", "<script>addEventListener('click', e => e.preventDefault())</script><a id=b href=n>x</a>", &left(CTRL), "|"),
        ("middle, no link", "<button id=b>x</button>", &middle(0), "|"),
        ("a form", "<form action=n target=_blank><button id=b>x</button></form>", &left(0), "Get http://opens.test/dir/n? front|"),
        ("formtarget", "<form action=n><button id=b formtarget=_blank>x</button></form>", &left(0), "Get http://opens.test/dir/n? front|"),
        ("a POST form", "<form action=n method=post target=_blank><button id=b>x</button></form>", &left(0), "Post http://opens.test/dir/n front|"),
        ("Ctrl on a form's button", "<form action=n method=post><button id=b>x</button></form>", &left(CTRL), "Post http://opens.test/dir/n behind|"),
        ("Enter", "<a id=b href=n target=_blank>x</a>", &|e| { eval(e, "b.focus()"); e.handle_event(Event::KeyDown("Return".into())) }, front),
        ("Ctrl+Enter", plain, &|e| { eval(e, "b.focus()"); e.handle_event(Event::KeyDown(if cfg!(target_os = "macos") { "Meta+Return" } else { "Ctrl+Return" }.into())) }, behind),
    ] {
        assert_eq!(one(body, act), want, "{what}");
    }
    // What the events say of the keys and the button.
    assert_eq!(one(&format!("{hear}{plain}"), &middle(SHIFT)), format!("{front}mousedown1strue,auxclick1strue"));
    assert_eq!(one(&format!("{hear}{plain}"), &left(CTRL)), format!("{behind}mousedown0ctrue,click0ctrue"));
    // The keys of one click are not those of the next, nor of a script that runs later.
    let mut e = load("<button id=b>x</button><a id=l href=n>x</a>");
    click(&mut e, 20.0, CTRL);
    eval(&mut e, "l.click()");
    e.tick();
    assert_eq!((e.take_pending_nav().map(|n| n.url), e.take_new_tabs().len()), (Some("http://opens.test/dir/n".into()), 0));
}

/// The addresses a tab is not opened for. Chromium refuses all of them but a plain `_blank` click on `data:` and `javascript:`.
#[test]
fn an_address_that_is_not_the_webs() {
    for url in ["javascript:say('ran')", "data:text/html,hi", "file:///etc/hostname", "chrome://version", "mailto:a@b", "about:blank", "ftp://opens.test/"] {
        for (what, target, mods, middle) in [("_blank", "_blank", 0, false), ("Ctrl", "", CTRL, false), ("middle", "", 0, true)] {
            let mut e = load(&format!("<a id=b href=\"{url}\" target='{target}'>x</a>"));
            if middle { e.handle_event(Event::Middle(20.0, 20.0, 0)) } else { click(&mut e, 20.0, mods) }
            assert_eq!(after(&mut e), "|", "{what} {url}");
            assert_eq!(e.notice(), None, "{url}: nothing was blocked");
        }
    }
    let open = |at: &str, url: &str| {
        let mut e = load_at(at, &format!("<button id=b onclick=\"go('{url}')\">x</button>"));
        click(&mut e, 20.0, 0);
        after(&mut e)
    };
    for (url, want) in [("file:///etc/hostname", "|null"), ("chrome://version", "|null"), ("mailto:a@b", "|null"), ("data:text/html,hi", "|a window"), ("about:blank", "|a window")] {
        assert_eq!(open("http://opens.test/", url), want, "{url}");
    }
    assert_eq!(open("file:///pages/a.html", "b.html"), "Get file:///pages/b.html front|a window", "a file's own");
}

#[test]
fn a_script_opens_one_for_each_act() {
    let n = "Get http://opens.test/dir/n front|";
    let two = "<a id=l href=n target=_blank>x</a><a id=m href=n2 target=_blank>x</a>";
    let told = BLOCKED.map(String::from);
    for (js, more, want, notice) in [
        ("go('n')", "", format!("{n}a window"), None),
        ("go('n'); go('n2')", "", format!("{n}a window,null"), told.clone()),
        ("go('n'); l.click()", two, format!("{n}a window"), told.clone()),
        ("l.click(); m.click()", two, n.to_string(), told.clone()),
        ("l.click(); go('n2')", two, format!("{n}null"), told.clone()),
        ("go('n', '_blank', 'noopener')", "", format!("{n}null"), None),
        ("go('n', '_blank', 'width=300,height=200')", "", format!("{n}a window"), None),
        ("var w = go('about:blank'); setTimeout(() => { w.location = 'http://other.test/x' }, 300)", "", "Get http://other.test/x front|a window".into(), None),
        // The window it got is over when the tab is there, as one that Chromium cuts from its opener.
        ("var w = go('n'); say(w.closed); setTimeout(() => { say(w.closed); w.location = 'http://other.test/' }, 300)", "", format!("{n}a window,false,true"), None),
        ("setTimeout(() => go('n'), 1000)", "", format!("{n}a window"), None),
        ("setTimeout(() => go('n'), 5500)", "", "|null".into(), told.clone()),
    ] {
        let got = {
            let mut e = load(&format!("<button id=b onclick=\"{js}\">x</button>{more}"));
            click(&mut e, 20.0, 0);
            let mut all = after(&mut e);
            if js.contains("setTimeout") {
                let wait = if js.contains("5500") { 5600 } else if js.contains("1000") { 1100 } else { 400 };
                aether::event_loop::advance_clock(wait);
                let late = after(&mut e);
                let (t, s) = late.split_once('|').unwrap();
                let (t0, s0) = all.split_once('|').unwrap();
                all = format!("{t0}{t}|{}", [s0, s].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(","));
            }
            (all, e.notice())
        };
        assert_eq!(got, (want, notice), "{js}");
    }
    // No act at all, by every road; and the line comes once however often it is tried.
    for js in ["go('n')", "l.click()", "f.submit()", "f.requestSubmit()", "p.submit()"] {
        let mut e = load("<a id=l href=n target=_blank>x</a><form id=f action=n target=_blank></form><form id=p method=post action=n target=_blank></form>");
        eval(&mut e, &format!("for (let i = 0; i < 50; i++) {{ {js} }} out.length = 0"));
        assert_eq!((after(&mut e), e.notice().as_deref()), ("|".into(), BLOCKED), "{js}");
        assert_eq!(aether::js::console_lines().iter().filter(|l| l.1.contains("did not open a window")).count(), 1, "{js}");
    }
    // Keys: a letter is an act, Escape and Shift are none.
    for (key, want) in [("a", format!("{n}a window")), ("Escape", "|null".into()), ("Shift", "|null".into())] {
        let mut e = load("<script>onkeydown = () => { go('n') }</script>");
        e.handle_event(Event::KeyDown(key.into()));
        assert_eq!(after(&mut e), want, "{key}");
    }
    // The press opens one, and the click it ends in no other.
    let mut e = load("<button id=b onmousedown=\"go('n')\" onclick=\"go('n2')\">x</button>");
    click(&mut e, 20.0, 0);
    assert_eq!(after(&mut e), format!("{n}a window,null"));
    // Script in a click with Ctrl held, or of the middle button: behind.
    let mut e = load("<button id=b onclick=\"go('n')\" onauxclick=\"go('n')\">x</button>");
    click(&mut e, 20.0, CTRL);
    assert_eq!(after(&mut e), "Get http://opens.test/dir/n behind|a window");
    e.handle_event(Event::Middle(20.0, 20.0, 0));
    assert_eq!(after(&mut e), "Get http://opens.test/dir/n behind|a window");
    // Behind another tab nothing opens.
    let mut e = load("<button id=b onclick=\"go('n')\">x</button>");
    e.set_shown(false);
    click(&mut e, 20.0, 0);
    assert_eq!(after(&mut e), "|null");
}

/// A frame of the page's origin, one of another origin, and sandboxes. `cause`: whose it is.
#[test]
fn a_frame_opens_a_tab_by_its_own_act() {
    let attr = |s: &str| s.replace('&', "&amp;").replace('"', "&quot;");
    let link = "<a id=b href=http://opens.test/n target=_blank>x</a>";
    let plain = "<a id=b href=http://opens.test/n>x</a>";
    let button = "<button id=b onclick=\"go('http://opens.test/n')\">x</button>";
    let (front, behind) = ("Get http://opens.test/n front|", "Get http://opens.test/n behind|");
    let boxed = "sandbox='allow-scripts allow-forms'";
    let popups = "sandbox='allow-scripts allow-popups'";
    let free = "sandbox='allow-scripts allow-popups allow-popups-to-escape-sandbox'";
    for (kind, inner, middle, want) in [
        ("", link, false, front.to_string()),
        ("", button, false, format!("{front}a window")),
        ("", plain, true, behind.into()),
        (boxed, link, false, "|".into()),
        (boxed, button, false, "|null".into()),
        (boxed, plain, true, behind.into()),
        (popups, link, false, "|".into()),
        (popups, button, false, "|null".into()),
        (free, link, false, front.into()),
        (free, button, false, format!("{front}a window")),
        (free, plain, true, behind.into()),
        ("sandbox", plain, true, behind.into()),
        ("sandbox", link, false, "|".into()),
    ] {
        let mut e = load(&format!("<button id=b>x</button><iframe {kind} srcdoc=\"{}\"></iframe>", attr(&format!("{HEAD}{inner}"))));
        if middle { e.handle_event(Event::Middle(20.0, 220.0, 0)) } else { click(&mut e, 220.0, 0) }
        quiet(&mut e);
        assert_eq!(after(&mut e), want, "{kind}: {inner} {middle}");
    }
    // A press on the page is no act of the frame's, nor one in the frame an act of the page's; and page and frame have one between them.
    for kind in ["", free] {
        let inner = attr(&format!("{HEAD}<button id=b onclick=\"go('http://opens.test/n'); top.postMessage('do', '*')\">x</button><script>addEventListener('message', () => go('http://opens.test/f'))</script>"));
        let mut e = load(&format!("<script>addEventListener('message', e => {{ if (e.data === 'do') go('http://opens.test/p') }})</script><button id=b onclick=\"i.contentWindow.postMessage('x', '*')\">x</button><iframe id=i {kind} srcdoc=\"{inner}\"></iframe>"));
        click(&mut e, 220.0, 0);
        assert_eq!(after(&mut e).split('|').next().unwrap(), "Get http://opens.test/n front", "{kind}: one press, one tab");
        if !kind.is_empty() {
            aether::event_loop::advance_clock(6000);
            click(&mut e, 20.0, 0);
            assert_eq!(after(&mut e).split('|').next().unwrap(), "", "{kind}: the page was pressed, not the frame");
        }
    }
}

/// Who caused it goes with it: the page, the frame, or nobody with a name. No opener and no more than that.
#[test]
fn the_cause_goes_with_the_tab() {
    let cause = |body: &str, y: f64| {
        let mut e = load(body);
        click(&mut e, y, 0);
        quiet(&mut e);
        let t = e.take_new_tabs().pop().expect("a tab");
        let c = t.from.context();
        (c.has_page, c.client_url, c.top_site)
    };
    let link = "<a id=b href=http://opens.test/n target=_blank>x</a>";
    assert_eq!(cause(link, 20.0).1, "http://opens.test/dir/");
    let framed = |kind: &str| cause(&format!("<iframe {kind} srcdoc=\"<style>*{{margin:0}}a{{position:absolute;left:0;top:0;width:200px;height:50px}}</style>{link}\"></iframe>"), 220.0);
    assert!(framed("").1.starts_with("http://opens.test"), "{:?}", framed(""));
    let (has, url, _) = framed("sandbox='allow-popups allow-popups-to-escape-sandbox'");
    assert_eq!((has, url.as_str()), (true, ""), "a sandboxed frame is nobody, and not a person");
}
