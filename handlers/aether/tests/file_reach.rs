// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FILE-REACH (LEDGER SR2044): a page of the web reads no file of this computer, runs none and cannot tell whether there is
//! one, by any road; a page that is a file does what one does in Chromium 158 (evidence/wave36-seat/aetherwin/w5.txt).

use aether::{frames, security::initiator::Initiator, AetherEngine};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

mod loopback; // SR1885: no request leaves this computer

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3).flat_map(|c| {
        let n = c.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - c.len()));
        (0..4).map(move |i| if i <= c.len() { T[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' })
    }).collect()
}

/// The files: `file:` and the folder, with a slash at its end.
fn files() -> String {
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("file-reach");
    std::fs::create_dir_all(&d).unwrap();
    for (name, text) in [
        ("x.json", "{\"k\":\"SECRET\"}"),
        ("x.js", "window.ran = 'SECRET'; if (typeof postMessage == 'function' && typeof document == 'undefined') postMessage('SECRET')"),
        ("m.js", "export default 'SECRET'"),
        ("x.txt", "SECRET words that are no script"),
        ("x.css", "#pp { color: rgb(1, 2, 3) }"),
        ("x.vtt", "WEBVTT\n\n00:00.000 --> 00:01.000\nSECRET\n"),
    ] {
        std::fs::write(d.join(name), text).unwrap();
    }
    format!("file://{}/", d.display())
}

/// Any path answers with a module that imports a file; the page asks for it by name.
fn serve(js: String) -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}/", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let _ = c.read(&mut [0u8; 8192]);
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/javascript\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{js}", js.len());
        }
    });
    at
}

fn load(url: &str, body: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "file_reach");
    let mut e = AetherEngine::new();
    e.load_html(url, &format!("<!doctype html><p id=pp>x</p><div id=h></div><script>var out = [], ran = 'no'; function say(x) {{ out.push(String(x)) }} onerror = m => {{ say('onerror ' + m); return true }}; onmessage = e => say('message ' + e.data);
        async function kind(u) {{
            for (const type of ['', 'module']) await new Promise(r => {{ const s = document.createElement('script'); s.type = type; s.src = u; s.onload = s.onerror = e => {{ say(type + ' ' + e.type + ' ' + ran); r() }}; h.append(s) }});
            await import(u).then(m => say('import ' + m.default), e => say('import ' + e.name + ': ' + e.message));
            await import(u, {{ with: {{ type: 'json' }} }}).then(m => say('json ' + JSON.stringify(m.default)), e => say('json ' + e.name + ': ' + e.message));
            for (const type of ['classic', 'module']) await new Promise(r => {{ try {{ const w = new Worker(u, {{ type }}); w.onerror = e => {{ say(type + ' worker error ' + e.message); r() }}; w.onmessage = e => {{ say('worker ' + e.data); r() }} }} catch (e) {{ say('worker ' + e.name + ': ' + e.message); r() }} }});
        }}</script>{body}"), true);
    e
}

fn until(e: &mut AetherEngine, what: &str) -> String {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 100);
        e.tick();
        e.render_frame();
        let said = eval(e, "out.join(' | ')");
        if said.contains(what) && !frames::busy() {
            return said;
        }
        assert!(Instant::now() < end, "{what} never came: {said}");
    }
}

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap_or_else(|err| format!("THROW {err}"))
}

#[test]
fn a_page_of_the_web_reads_no_file() {
    let f = files();
    let plain = f.trim_start_matches("file://").to_string();
    // What the page hears is one and the same, whatever the address is of, and names nothing.
    let hears = |url: &str| {
        let mut e = load("http://127.0.0.1/page", &format!("<script>kind({url:?}).then(() => say('done'))</script>"));
        until(&mut e, "done")
    };
    let none = hears(&format!("{f}none.js"));
    assert!(none.starts_with(" error no | module error no | import TypeError: Failed to load the script. | json TypeError: Failed to load the script. | "), "{none}");
    for url in ["x.js", "m.js", "x.json", "x.txt", "x.css", ""].map(|n| format!("{f}{n}")).into_iter().chain([format!("FILE://{plain}x.js"), format!("file:{plain}x.js"), format!("file://localhost{plain}x.js"), format!("file:///..{plain}x.js"), "chrome://version/".into(), "about:blank".into(), "nosuch:x".into()]) {
        assert_eq!(hears(&url), none, "{url}");
    }
    // In the page as it comes, in frames of it, and what a script of the web itself imports.
    let site = serve(format!("import x from '{f}m.js'; say('ran ' + x)"));
    for body in [
        format!("<script src='{f}x.js' onload=\"say('GOT')\" onerror=\"say('refused')\"></script>"),
        format!("<script type=module src='{f}x.js' onload=\"say('GOT')\" onerror=\"say('refused')\"></script>"),
        format!("<script type=module src='{site}m.js' crossorigin onload=\"say('GOT')\" onerror=\"say('refused')\"></script>"),
        format!("<iframe srcdoc=\"<script src='{f}x.js' onload='parent.say(`GOT`)' onerror='parent.say(`refused`)'></script>\"></iframe>"),
        format!("<iframe sandbox=allow-scripts srcdoc=\"<script src='{f}x.js' onload='top.postMessage(`GOT`, `*`)' onerror='top.postMessage(`refused`, `*`)'></script>\"></iframe>"),
        format!("<script>var w = new Worker(URL.createObjectURL(new Blob([`try {{ importScripts('{f}x.js'); postMessage('GOT') }} catch (e) {{ postMessage('refused ' + e.message) }}`]))); w.onmessage = e => say(e.data)</script>"),
        format!("<script>var w = new Worker(URL.createObjectURL(new Blob([`import('{f}m.js').then(m => postMessage('GOT ' + m.default), e => postMessage('refused ' + e.message))`])), {{ type: 'module' }}); w.onmessage = e => say(e.data)</script>"),
        format!("<script>var w = new Worker('data:text/javascript,' + encodeURIComponent(`import x from '{f}m.js'; postMessage('GOT ' + x)`), {{ type: 'module' }}); w.onmessage = e => say(e.data); w.onerror = () => say('refused')</script>"),
    ] {
        let mut e = load(if body.contains("crossorigin") { "http://127.0.0.1/page" } else { "http://web.localhost/page" }, &body);
        let said = until(&mut e, if body.contains("crossorigin") { "" } else { "refused" });
        assert!(!said.contains("GOT") && !said.contains("SECRET") && !said.contains("file-reach") && !said.contains("ran "), "{body}: {said}");
        assert_eq!(eval(&mut e, "ran"), "no", "{body}");
    }
}

/// The roads that are no script's: a picture inside a picture, a font, a film, a text track, a sheet, the tab itself.
#[test]
fn nor_by_any_other_road() {
    let f = files();
    let mut e = load("http://127.0.0.1/page", &format!("<style>@import url({f}x.css); @font-face {{ font-family: q; src: url({f}x.ttf) }}</style><link rel=stylesheet href={f}x.css><video id=v src={f}x.mp4 poster={f}x.png></video><video><track default kind=subtitles src={f}x.vtt></video><script>
        var t = document.querySelector('track'); t.onload = () => say('track load'); t.onerror = () => say('track error'); t.track.mode = 'hidden'; v.play().catch(() => 0);
        fetch('{f}x.json').then(r => r.text()).then(say, e => say('fetch ' + e.name)); location = '{f}x.txt'</script>"));
    let said = until(&mut e, "fetch TypeError");
    until(&mut e, "track error");
    assert!(!said.contains("SECRET") && !said.contains("track load"), "{said}");
    assert_ne!(eval(&mut e, "getComputedStyle(pp).color"), "rgb(1, 2, 3)");
    let asked = format!("{:?}", e.take_media_requests());
    assert!(!asked.contains("file-reach"), "no player is given a file by a page of the web: {asked}");
    assert!(e.take_pending_nav().is_none(), "nor does the tab go there");
    assert!(aether::js::console_lines().iter().any(|l| l.1.contains("Not allowed to load local resource")), "the person's console says it");
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let page = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("file-reach/page.html");
    std::fs::write(&page, "<title>mine</title>").unwrap();
    assert!(rt.block_on(aether::net::fetch_page_from(&format!("file://{}", page.display()), &Initiator::person())).is_ok(), "the person opens their own files");
}

/// The page is a file: scripts of the old kind, and what is shown; no module and no worker.
#[test]
fn a_page_that_is_a_file() {
    let f = files();
    let mut e = load(&format!("{f}page.html"), &format!("<link rel=stylesheet href={f}x.css><script>kind('{f}x.js').then(() => say('done'))</script>"));
    let said = until(&mut e, "done");
    assert!(said.starts_with(" load SECRET | module error SECRET | import TypeError: Failed to load the script. | json TypeError: Failed to load the script. | "), "{said}");
    assert!(!said.contains("worker SECRET"), "{said}");
}

/// An `<image href>` in a picture that is one itself reads nothing from the disk.
#[test]
fn a_picture_in_a_picture() {
    let f = files();
    let path = format!("{}red.png", f.trim_start_matches("file://"));
    std::fs::write(&path, [137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 0, 0, 3, 1, 1, 0, 201, 254, 146, 239, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130]).unwrap();
    for at in ["http://web.localhost/", f.as_str()] {
        for href in [path.clone(), format!("file://{path}")] {
            let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' width='40' height='40'><image href='{href}' width='40' height='40'/><image xlink:href='{href}' width='40' height='40'/></svg>");
            let mut e = load(at, &format!("<script>var im = new Image(); im.onload = im.onerror = () => {{ const c = document.createElement('canvas'); c.width = c.height = 40; const x = c.getContext('2d'); x.drawImage(im, 0, 0); say('px ' + x.getImageData(20, 20, 1, 1).data) }}; im.src = 'data:image/svg+xml,' + encodeURIComponent(`{svg}`)</script>"));
            assert_eq!(until(&mut e, "px "), "px 0,0,0,0", "{at} {href}");
            // As a background, in the page's own markup, in a frame, in frames of their own engines: nothing red is painted.
            let uri = format!("data:image/svg+xml;base64,{}", base64(svg.as_bytes()));
            let quoted = svg.replace('\'', "&quot;");
            for body in [
                format!("<img src=\"{uri}\"><div style=\"width:40px;height:40px;background:url({uri})\"></div><picture><source srcset=\"{uri}\"><img></picture>"),
                svg.clone(),
                format!("<iframe srcdoc='{quoted}'></iframe><iframe sandbox srcdoc='{quoted}'></iframe><iframe src='{uri}'></iframe>"),
            ] {
                let mut e = load(at, &format!("{body}<script>setTimeout(() => say('painted'), 300)</script>"));
                until(&mut e, "painted");
                assert_eq!(e.surface().chunks(4).filter(|p| p[0] > 200 && p[1] < 60 && p[2] < 60).count(), 0, "{at} {href}: {body}");
            }
        }
    }
}

/// The same address written so that only the URL standard's reading sees what it is: no road of a page of the web is taken in by it.
#[test]
fn an_address_that_hides_its_scheme() {
    let f = files();
    // As script writes them: a control character before it, a tab in it, a line's end before and in it.
    for hidden in [format!("\\x01{f}"), f.replacen("file:", "fi\\tle:", 1), format!(" \\n{}", f.replacen("file:", "FI\\nLE:", 1))] {
        let mut e = load("http://127.0.0.1/page", &format!("<video id=v></video><script>
            var u = '{hidden}', v = document.getElementById('v');
            (async () => {{
                await kind(u + 'x.js'); await kind(u + 'm.js'); await kind(u + 'x.json');
                await new Promise(r => {{ var w = new Worker(URL.createObjectURL(new Blob(['try {{ importScripts(' + JSON.stringify(u + 'x.js') + '); postMessage(\"GOT\") }} catch (e) {{ postMessage(\"no\") }}']))); w.onmessage = e => {{ say(e.data); r() }} }});
                var l = document.createElement('link'); l.rel = 'stylesheet'; l.href = u + 'x.css'; h.append(l);
                var s = document.createElement('style'); s.textContent = '@font-face {{ font-family: q; src: url(\"' + new URL(u + 'x.ttf').href + '\") }} #pp {{ font-family: q }}'; h.append(s);
                var i = new Image(); i.onload = () => say('GOT picture'); i.src = u + 'red.png'; h.append(i);
                v.poster = u + 'red.png'; v.src = u + 'x.mp4'; v.play().catch(() => 0);
                var a = document.createElement('a'); a.href = u + 'x.txt'; h.append(a); a.click();
                say('done') }})()</script>"));
        until(&mut e, "done");
        for _ in 0..5 {
            aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 100);
            e.tick();
            e.render_frame();
        }
        let said = eval(&mut e, "out.join(' | ')");
        assert!(!said.contains("SECRET") && !said.contains("GOT") && !said.contains(" load no"), "{hidden:?}: {said}");
        assert_eq!(eval(&mut e, "ran + getComputedStyle(pp).color"), "norgb(0, 0, 0)", "{hidden:?}");
        let asked = format!("{:?}", e.take_media_requests());
        assert!(!asked.contains("file-reach"), "{hidden:?}: the player is given it: {asked}");
        assert!(e.take_pending_nav().is_none(), "{hidden:?}: the tab goes there");
    }
}

/// The rule itself, given an address that nobody parsed.
#[test]
#[ignore = "AETHER-ELF-REACH-MERGE: may_name reads the scheme after a plain trim until reach::scheme arrives with exec-aetherfile"]
fn the_rule_reads_a_scheme_as_the_standard_does() {
    use aether::security::reach::{may_name, Road};
    for road in [Road::Script, Road::Module, Road::Worker, Road::Other] {
        for url in ["\u{1}file:///x", "fi\tle:///x", "\n fi\r\nle:///x", "\u{1f}FILE:///x"] {
            assert!(!may_name("https://a.test/", url, road), "{url:?} {road:?}");
        }
    }
}
