// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-LEAK (LEDGER SR1741): what the script of one document is told of another's. A page and a page inside it name
//! elements, windows and a selection of their own; across the border there is the `<iframe>` and nothing else (Chromium 158).

use aether::AetherEngine;

fn load(html: &str) -> AetherEngine {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "frame-origin");
    let mut e = AetherEngine::new();
    e.load_html("http://frameorigin.test/", html, true);
    for _ in 0..4 {
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 5000);
        e.relayout();
        e.tick();
    }
    e
}

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap_or_else(|err| format!("THROW {err}"))
}

fn attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;")
}

/// A page with field `t`, text `p` selected, and one frame made by `frame` from its document; the frame's script reports what
/// it is told when its own field `f` takes the focus from `t`.
fn page(frame: impl Fn(&str) -> String) -> AetherEngine {
    let inner = "<title>frame</title><input id=f><script>\
        var out = [], f = document.getElementById('f');\
        function say(n, g) { var v; try { v = g() } catch (e) { v = e.name } out.push(n + ' ' + v) }\
        f.addEventListener('focus', function (e) {\
            say('related', () => e.relatedTarget);\
            say('view', () => e.view === window);\
            say('active', () => document.activeElement === f);\
        });\
        f.focus();\
        say('selection', () => { var s = document.getSelection(); return s && s.anchorNode && s.anchorNode.ownerDocument.title });\
        say('window selection', () => { var s = getSelection(); return s && s.anchorNode && s.anchorNode.ownerDocument.title });\
        top.postMessage(out.join('; '), '*');\
        </script>";
    load(&format!(
        "<!doctype html><title>page</title><input id=t><p id=p>text</p><script>\
         var got = [], lost = [];\
         addEventListener('message', e => got.push(e.data));\
         t.addEventListener('focusout', e => lost.push(e.relatedTarget, e.view === window));\
         getSelection().setBaseAndExtent(p, 0, p, 1); t.focus()</script>{}",
        frame(inner)
    ))
}

#[test]
fn each_document_names_its_own() {
    let sandboxed = |d: &str| format!("<iframe id=i sandbox=allow-scripts srcdoc=\"{}\"></iframe>", attr(d));
    let data = |d: &str| format!("<iframe id=i src=\"data:text/html,{}\"></iframe>", attr(&d.replace('%', "%25").replace('#', "%23")));
    let same = |d: &str| format!("<iframe id=i srcdoc=\"{}\"></iframe>", attr(d));
    let nested = |d: &str| format!("<iframe id=i sandbox=allow-scripts srcdoc=\"{}\"></iframe>", attr(&format!("<iframe srcdoc=\"{}\"></iframe>", attr(d))));
    let told = "related null; view true; active true; selection page; window selection page";
    // Of another origin, each in an engine of its own (SR1743; SR1742 ran none of them): the page keeps its field, its own focus.
    for (name, mut e) in [("sandboxed", page(sandboxed)), ("data", page(data)), ("nested", page(nested))] {
        assert_eq!(eval(&mut e, "got.join('|') + document.activeElement.id"), "related null; view true; active true; selection null; window selection nullt", "{name}");
    }
    for (name, mut e) in [("same origin", page(same))] {
        assert_eq!(eval(&mut e, "got.join('|')"), told, "{name}: what the frame is told");
        assert_eq!(eval(&mut e, "document.activeElement.id"), "i", "{name}: what the page is told");
        assert_eq!(eval(&mut e, "lost.map(String).join()"), "null,true", "{name}: where the page's focus went");
        eval(&mut e, "t.focus()");
        assert_eq!(eval(&mut e, "document.activeElement.id"), "t", "{name}");
    }
}

/// The frame in the middle names the frame in it, not the element inside; a document beside them names nothing.
#[test]
fn a_frame_between_names_the_frame_in_it() {
    let inner = attr("<input id=f>");
    let mut e = load(&format!("<!doctype html><iframe id=i srcdoc=\"{}\"></iframe><iframe id=k srcdoc=x></iframe>", attr(&format!("<iframe id=j srcdoc=\"{inner}\"></iframe>"))));
    let r = eval(
        &mut e,
        "var a = i.contentDocument, b = a.getElementById('j').contentDocument; b.getElementById('f').focus();\
         [document, a, b, k.contentDocument].map(d => d.activeElement.id || d.activeElement.tagName).join()",
    );
    assert_eq!(r, "i,j,f,BODY");
    // The frame goes, and with it the focus.
    assert_eq!(eval(&mut e, "i.remove(); document.activeElement.tagName"), "BODY");
}

/// `execCommand` edits the document it is asked of.
#[test]
fn a_command_edits_its_own_document() {
    let mut e = load("<!doctype html><iframe id=i srcdoc=\"<div id=h contenteditable>ab</div>\"></iframe>");
    let r = eval(
        &mut e,
        "var d = i.contentDocument, h = d.getElementById('h'); h.focus();\
         [document.execCommand('insertText', false, 'X'), h.textContent, d.execCommand('insertText', false, 'Y'), h.textContent].join()",
    );
    assert_eq!(r, "false,ab,true,abY");
}
