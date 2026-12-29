// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-ERROR-PAGE (LEDGER SR2016): the page Aether writes when a load fails prints the address and the reason as text, whatever is
//! in them, and is nobody's; and a page of the web does not lead the tab to a `data:` address (Chromium 158:
//! evidence/wave36-seat/aetherwin/w8.txt).

use aether::AetherEngine;
use std::time::Duration;

mod loopback; // SR1885: no request leaves this computer

const MARKUP: [&str; 4] = [
    "<title>x</title></p><script>window.ran = 1</script><img src=x onerror='window.ran = 2'>",
    "\"'><svg onload=window.ran=3><iframe srcdoc='<script>top.ran=4</script>'></iframe>",
    "</title></head><body onload=window.ran=5><meta http-equiv=refresh content='0;url=http://127.0.0.1:1/went'>",
    "&lt;script&gt;window.ran = 6&lt;/script&gt; &#60;b&#62; &amp;",
];

fn eval(e: &mut AetherEngine, src: &str) -> String {
    e.js_engine.as_mut().unwrap().eval_string(src).unwrap()
}

fn settle(e: &mut AetherEngine) {
    for _ in 0..5 {
        aether::event_loop::settle(e.js_engine.as_mut().unwrap(), 50);
        e.tick();
        e.render_frame();
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_failed_address_is_printed_and_does_nothing() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "error_page");
    for m in MARKUP {
        for (url, error) in [(format!("data:text/html,{m}"), "no".to_string()), ("http://127.0.0.1:1/x".into(), format!("said {m}")), (m.to_string(), m.to_string())] {
            for again in [false, true] {
                let mut e = AetherEngine::new();
                if again {
                    e.load_error_page_again(&url, &error);
                } else {
                    e.load_error_page(&url, &error);
                }
                settle(&mut e);
                let at = format!("{url} | {error} | again {again}");
                assert_eq!(eval(&mut e, "String(window.ran)"), "undefined", "{at}");
                assert_eq!(eval(&mut e, "[...document.querySelectorAll('*')].map(n => n.localName).join(' ')"), "html head title body h1 p", "{at}");
                assert_eq!(eval(&mut e, "document.querySelector('p').textContent"), format!("Failed to load {url}: {error}"), "{at}");
                assert!(e.take_pending_nav().is_none(), "{at}");
                // Nor does anything put into it later: it has no scripts and names nothing.
                eval(&mut e, "document.body.insertAdjacentHTML('beforeend', '<p onclick=\"window.ran=7\" id=q>q</p>'); var s = document.createElement('script'); s.textContent = 'window.ran=8'; document.body.append(s); q.click(); ''");
                settle(&mut e);
                assert_eq!(eval(&mut e, "String(window.ran)"), "undefined", "{at}");
            }
        }
    }
}

#[test]
fn a_page_does_not_lead_the_tab_to_data() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "error_page");
    let to = "data:text/html,<b>went";
    for (way, script) in [
        ("location", format!("location = '{to}'")),
        ("replace", format!("location.replace('{to}')")),
        ("spelled otherwise", " location = ' \\x01DA\\tTA:text/html,went'".to_string()),
        ("a link", format!("var a = document.createElement('a'); a.href = '{to}'; document.body.append(a); a.click()")),
        ("a form", "document.body.insertAdjacentHTML('beforeend', '<form method=post action=\"data:text/html,went\"><button id=b>'); b.click()".to_string()),
        ("a frame", format!("var f = document.createElement('iframe'); f.srcdoc = '<script>top.location = \"{to}\"<\\/script>'; document.body.append(f)")),
        ("an address that is none", "var a = document.createElement('a'); a.setAttribute('href', 'http://[x/<b>'); document.body.append(a); a.click()".to_string()),
    ] {
        let mut e = AetherEngine::new();
        e.load_html("http://127.0.0.1:1/p", "<!doctype html><body>here", true);
        eval(&mut e, &format!("{script}; ''"));
        settle(&mut e);
        let nav = e.take_pending_nav().map(|n| n.url);
        assert_eq!(nav, None, "{way}");
        assert_eq!(e.current_url(), "http://127.0.0.1:1/p", "{way}");
    }
}
