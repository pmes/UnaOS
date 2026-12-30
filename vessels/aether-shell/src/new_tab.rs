// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-NEW-TAB (LEDGER SR1949): the shell's half. What a page may open is the engine's to say (js/frames_tab.rs); here a tab is
//! made for it, beside the one of that page, with the address and who caused it.

use super::*;

impl Tab {
    /// Hands the tabs the page asked for to the coordinator. Before anything else is loaded here, or they are lost with the page.
    /// Whether this tab is in front is said here too: a press may come before the next frame says it.
    pub(super) fn open_asked(&mut self) {
        self.engine.set_shown(self.is_active());
        for t in self.engine.take_new_tabs() {
            self.report(TabReport::Open(self.id, t));
        }
    }
}

impl Coordinator {
    /// The page of tab `by` opens one.
    pub(super) fn open_for_page(&mut self, by: u64, t: aether::NewTab) {
        let id = self.strip.open_from(by, t.front);
        self.start_tab(id);
        if t.front {
            self.activate(id);
        } else {
            if let Some((w, h)) = self.last_resize {
                self.send(id, TabCmd::Msg(SMessage::BrowserResize(w, h, 0)));
            }
            self.publish_tabs();
        }
        self.send(id, TabCmd::Go(t.nav, t.from));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    /// The coordinator with real tabs, a page on this computer, and the clicks as a face sends them: a tab in front and one behind,
    /// each beside its page; the one behind is hidden from its first document, and takes neither the focus nor the clipboard.
    #[test]
    fn a_page_opens_tabs_in_the_window() {
        aether::storage::init_root(std::env::temp_dir(), "newtab");
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        let asked: Arc<Mutex<Vec<String>>> = Default::default();
        let log = asked.clone();
        thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let mut b = [0u8; 8192];
                let n = c.read(&mut b).unwrap_or(0);
                let text = String::from_utf8_lossy(&b[..n]).to_string();
                let mut words = text.split(' ');
                let (method, path) = (words.next().unwrap_or("").to_string(), words.next().unwrap_or("").to_string());
                if method != "HEAD" {
                    log.lock().unwrap().push(format!("{method} {path}"));
                }
                let body = match path.as_str() {
                    "/page" => "<body style='margin:0'><style>a,button{position:absolute;left:0;width:200px;height:40px}</style><a style='top:0' href=/one target=_blank>x</a><a style='top:50px' href=/two>x</a><form method=post action=/three target=_blank><button style='top:100px'>x</button></form>",
                    p if p.starts_with("/say") => "",
                    _ => "<input id=f><script>f.focus(); navigator.clipboard.writeText('taken').then(() => 'wrote', e => 'refused').then(w => fetch('/say?' + [location.pathname.slice(1), document.visibilityState, document.hasFocus(), opener === null, w]))</script>",
                };
                let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        let bus = Synapse::new();
        let mut hears = bus.subscribe();
        let (reports, mut from_tabs) = unbounded_channel();
        let mut c = Coordinator {
            bus,
            strip: chrome::tabs::TabStrip::new(),
            tabs: HashMap::new(),
            active: Arc::new(AtomicU64::new(0)),
            reports,
            bookmarks: Default::default(),
            downloads: Default::default(),
            next_download: 0,
            last_resize: Some((800, 600)),
            devtools: Default::default(),
            a11y_prefs: None,
            save_as: None,
        };
        let mut clipboard = 0;
        let mut until = |c: &mut Coordinator, what: &str| {
            let end = Instant::now() + Duration::from_secs(60);
            while !asked.lock().unwrap().iter().any(|a| a == what) {
                assert!(Instant::now() < end, "{what} never came: {:?}", asked.lock().unwrap());
                while let Ok(r) = from_tabs.try_recv() {
                    c.on_report(r);
                }
                while let Ok(m) = hears.try_recv() {
                    clipboard += matches!(m, SMessage::BrowserClipboardSet(_)) as usize;
                }
                thread::sleep(Duration::from_millis(5));
            }
            thread::sleep(Duration::from_millis(300));
            while let Ok(r) = from_tabs.try_recv() {
                c.on_report(r);
            }
        };
        c.open_tab();
        c.open_tab();
        c.on_bus(SMessage::BrowserTabSelect(1));
        c.on_bus(SMessage::OpenDocument { url: format!("{at}/page") });
        until(&mut c, "GET /page");
        let ids = |c: &Coordinator| c.strip.tabs().iter().map(|t| t.id).collect::<Vec<_>>();
        // The middle button, on the plain link.
        for down in [true, false] {
            c.on_bus(SMessage::BrowserAuxButton { button: bandy::BUTTON_MIDDLE, down, x: 20.0, y: 70.0, mods: 0, surface: 0 });
        }
        until(&mut c, "GET /say?two,hidden,false,true,refused");
        assert_eq!((c.strip.active(), ids(&c)), (1, vec![1, 3, 2]));
        // A click on the link with `_blank`, and then the form's from the page it came from.
        let click = |c: &mut Coordinator, y: f64, mods: u8| {
            c.on_bus(SMessage::BrowserButton { down: true, x: 20.0, y, mods, surface: 0 });
            c.on_bus(SMessage::BrowserButton { down: false, x: 20.0, y, mods, surface: 0 });
            c.on_bus(SMessage::BrowserClick(20.0, y, 0));
        };
        click(&mut c, 20.0, 0);
        until(&mut c, "GET /say?one,visible,true,true,refused");
        assert_eq!((c.strip.active(), ids(&c)), (4, vec![1, 3, 4, 2]));
        c.on_bus(SMessage::BrowserTabClose(None));
        assert_eq!(c.strip.active(), 1, "back to the page that opened it");
        click(&mut c, 120.0, if cfg!(target_os = "macos") { bandy::MOD_SUPER } else { bandy::MOD_CONTROL });
        until(&mut c, "GET /say?three,hidden,false,true,refused");
        assert_eq!((c.strip.active(), ids(&c)), (1, vec![1, 3, 5, 2]));
        assert!(asked.lock().unwrap().iter().any(|a| a == "POST /three"));
        assert_eq!(clipboard, 0, "nobody wrote to the clipboard");
        c.tabs.values().for_each(|t| drop(t.send(TabCmd::Shutdown)));
    }
}
