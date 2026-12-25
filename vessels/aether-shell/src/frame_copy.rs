// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-SELECT (LEDGER SR1888): what the person copies in a frame of another origin reaches the platform's clipboard.

use super::*;

/// The copy key over the bus, the frame's answer a frame or two later, and `BrowserClipboardSet` to the face: once, and from the
/// tab that is in front only.
#[tokio::test]
async fn framecopy_reaches_the_clipboard_once() {
    aether::storage::init_root(std::env::temp_dir(), "framecopy");
    for (front, want) in [(7u64, vec!["frame words".to_string()]), (8, Vec::new())] {
        let bus = Synapse::new();
        let mut hears = bus.subscribe();
        let (reports, _r) = tokio::sync::mpsc::unbounded_channel();
        let (_tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let mut tab = Tab::new(7, bus, Arc::new(AtomicU64::new(front)), reports, rx);
        tab.engine.load_html("http://framecopy.test/", "<body style='margin:0'><iframe sandbox=allow-scripts style='display:block;border:0;width:300px;height:100px' srcdoc='<p>frame words</p>'></iframe>", true);
        let mut turns = |tab: &mut Tab, n: usize| {
            for _ in 0..n {
                aether::event_loop::settle(tab.engine.js_engine.as_mut().unwrap(), 50);
                tab.frame();
            }
            let mut set = Vec::new();
            while let Ok(m) = hears.try_recv() {
                if let SMessage::BrowserClipboardSet(t) = m {
                    set.push(t);
                }
            }
            set
        };
        assert!(turns(&mut tab, 30).is_empty());
        tab.engine.handle_event(aether::api::events::Event::MouseDown(20.0, 50.0));
        tab.engine.handle_event(aether::api::events::Event::MouseUp(20.0, 50.0));
        tab.handle(SMessage::BrowserSelectAll).await;
        tab.handle(SMessage::BrowserCopy).await;
        assert_eq!(turns(&mut tab, 30), want, "tab {front} is in front");
        assert!(turns(&mut tab, 10).is_empty(), "and once");
        assert!(tab.engine.take_copied().is_none());
    }
}

/// AETHER-CLIPBOARD-WRITE (LEDGER SR1889): what a page writes in a click reaches the clipboard from the tab in front; behind another
/// one the page is refused, and nothing waits for it to come forward.
#[tokio::test]
async fn clipboardwrite_from_the_tab_in_front() {
    aether::storage::init_root(std::env::temp_dir(), "framecopy");
    let front = Arc::new(AtomicU64::new(7));
    let bus = Synapse::new();
    let mut hears = bus.subscribe();
    let (reports, _r) = tokio::sync::mpsc::unbounded_channel();
    let (_tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut tab = Tab::new(7, bus, front.clone(), reports, rx);
    tab.engine.load_html("http://writes.test/", "<body style='margin:0'><button style='position:absolute;left:0;top:0;width:100px;height:50px' onclick=\"navigator.clipboard.writeText('written').then(() => said.push('ok'), e => said.push(e.name))\">b</button><script>var said = []</script>", true);
    let mut seen = Vec::new();
    for (at, want) in [(7u64, "ok"), (8, "NotAllowedError"), (7, "ok")] {
        front.store(at, Ordering::Relaxed);
        for turn in 0..12 {
            if turn == 2 {
                tab.engine.handle_event(aether::api::events::Event::MouseDown(20.0, 20.0));
                tab.engine.handle_event(aether::api::events::Event::MouseUp(20.0, 20.0));
            }
            aether::event_loop::settle(tab.engine.js_engine.as_mut().unwrap(), 50);
            tab.frame();
        }
        while let Ok(m) = hears.try_recv() {
            if let SMessage::BrowserClipboardSet(t) = m {
                seen.push((at, t));
            }
        }
        assert_eq!(tab.engine.js_engine.as_mut().unwrap().eval_string("said.pop()").unwrap(), want);
    }
    assert_eq!(seen, [(7, "written".to_string()), (7, "written".to_string())]);
}

/// AETHER-EXECCOMMAND-COPY (LEDGER SR1945): what a copy button of a page puts on the clipboard, by the press alone, from the tab in front.
#[tokio::test]
async fn copycommand_from_the_tab_in_front() {
    aether::storage::init_root(std::env::temp_dir(), "framecopy");
    let front = Arc::new(AtomicU64::new(7));
    let bus = Synapse::new();
    let mut hears = bus.subscribe();
    let (reports, _r) = tokio::sync::mpsc::unbounded_channel();
    let (_tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut tab = Tab::new(7, bus, front.clone(), reports, rx);
    tab.engine.load_html("http://copies.test/", "<body style='margin:0'><button style='position:absolute;left:0;top:0;width:100px;height:50px' onmousedown=\"var t = document.createElement('textarea'); t.value = 'copied'; document.body.appendChild(t); t.select(); said.push(document.execCommand('copy')); t.remove()\">b</button><script>var said = []</script>", true);
    let mut seen = Vec::new();
    for (at, want) in [(7u64, "true"), (8, "false"), (7, "true")] {
        front.store(at, Ordering::Relaxed);
        for turn in 0..12 {
            if turn == 2 {
                tab.engine.handle_event(aether::api::events::Event::MouseDown(20.0, 20.0));
            }
            aether::event_loop::settle(tab.engine.js_engine.as_mut().unwrap(), 50);
            tab.frame();
        }
        tab.engine.handle_event(aether::api::events::Event::MouseUp(20.0, 20.0));
        while let Ok(m) = hears.try_recv() {
            if let SMessage::BrowserClipboardSet(t) = m {
                seen.push((at, t));
            }
        }
        assert_eq!(tab.engine.js_engine.as_mut().unwrap().eval_string("'' + said.pop()").unwrap(), want);
    }
    assert_eq!(seen, [(7, "copied".to_string()), (7, "copied".to_string())]);
}

/// AETHER-PAGE-VISIBILITY (LEDGER SR1947): two tabs of one window, as the person goes from one to the other: each page hears of itself,
/// and one that is opened behind the other starts there.
#[tokio::test]
async fn visibility_of_two_tabs() {
    aether::storage::init_root(std::env::temp_dir(), "framecopy");
    let front = Arc::new(AtomicU64::new(1));
    let bus = Synapse::new();
    let (reports, _r) = tokio::sync::mpsc::unbounded_channel();
    let tabs = [1u64, 2].map(|id| {
        let (_tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let mut tab = Tab::new(id, bus.clone(), front.clone(), reports.clone(), rx);
        tab.frame();
        tab.engine.load_html("http://tabs.test/", "<script>var seen = [document.visibilityState]; document.addEventListener('visibilitychange', () => seen.push(document.visibilityState))</script>", true);
        tab
    });
    let mut tabs = tabs;
    let mut seen = |at: u64| {
        front.store(at, Ordering::Relaxed);
        for _ in 0..3 {
            tabs.iter_mut().for_each(Tab::frame);
        }
        tabs.iter_mut().map(|t| t.engine.js_engine.as_mut().unwrap().eval_string("seen.splice(0).join()").unwrap()).collect::<Vec<_>>()
    };
    assert_eq!(seen(1), ["visible", "hidden"]);
    assert_eq!(seen(2), ["hidden", "visible"]);
    assert_eq!(seen(2), ["", ""]);
    assert_eq!(seen(1), ["visible", "hidden"]);
}

/// AETHER-ADDRESS-NOTICE (LEDGER SR1948): a page of the internet that asked for something on this computer: the status line says it, but
/// never in the place of the address of a link the pointer is on, and the page's information says it after the line has gone.
#[tokio::test]
async fn notice_in_the_line_and_in_the_page_info() {
    aether::storage::init_root(std::env::temp_dir(), "framecopy");
    let bus = Synapse::new();
    let mut hears = bus.subscribe();
    let (reports, _r) = tokio::sync::mpsc::unbounded_channel();
    let (_tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut tab = Tab::new(7, bus, Arc::new(AtomicU64::new(7)), reports, rx);
    tab.engine.load_html("http://asks.test/", "<body style='margin:0'><a href='http://there.test/x' style='position:absolute;left:0;top:0;width:100px;height:50px;display:block'>link</a><script>fetch('http://127.0.0.1:9/a-word-of-the-page').catch(() => 0)</script>", true);
    let mut turn = |tab: &mut Tab, at: (f64, f64)| {
        tab.engine.handle_event(aether::api::events::Event::MouseMove(at.0, at.1));
        for _ in 0..10 {
            aether::event_loop::settle(tab.engine.js_engine.as_mut().unwrap(), 50);
            tab.frame();
            tab.mirror_chrome();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut line = Vec::new();
        while let Ok(m) = hears.try_recv() {
            match m {
                SMessage::BrowserStatus(t) => line.push(t),
                SMessage::BrowserPageInfo { summary, .. } => line.push(summary),
                _ => {}
            }
        }
        line
    };
    const SAID: &str = "This page tried to reach a program on this computer. Aether did not let it.";
    assert_eq!(turn(&mut tab, (20.0, 20.0)), ["http://there.test/x"], "a link's address goes before it");
    assert_eq!(turn(&mut tab, (300.0, 300.0)), [SAID]);
    assert_eq!(turn(&mut tab, (20.0, 20.0)), ["http://there.test/x"]);
    assert_eq!(turn(&mut tab, (300.0, 300.0)), [SAID], "within its time");
    std::thread::sleep(std::time::Duration::from_millis(8100));
    assert_eq!(turn(&mut tab, (300.0, 300.0)), [""], "and gone");
    tab.handle(SMessage::BrowserPageInfoAsk).await;
    let info = turn(&mut tab, (300.0, 300.0)).join("|");
    assert!(info.starts_with("Connection is not secure.") && info.ends_with(SAID), "{info}");
}
