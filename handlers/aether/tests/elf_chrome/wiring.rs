// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10610): AETHER.ELF's header, painted into a surface of the test's own and clicked, by the program's own code
//! (`chrome.rs`, `paint.rs`, `main.rs`, `txt.rs`). It makes no system call on a host (`sys::sys`).
use super::*;
use crate::txt::Txt;
use layout_core::FontSel;

/// Noto Sans stands for the regular face, which is all that is there.
fn faces() -> Txt {
    let noto = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fonts/noto-sans/NotoSans-Variable.ttf")).unwrap();
    let (t, why) = crate::txt::load_by(&|path| if path == b"/system/fonts/DejaVuSans.ttf" { Ok(noto.clone()) } else { Err(una_abi::ENOENT) });
    assert!(why.is_none());
    t
}

struct Window {
    app: App,
    page: Page,
    fonts: Fonts,
    px: &'static mut [u32],
}

impl Window {
    /// One tab without a title, at `url`; the page holds one link, to `link`.
    fn at(url: &str, link: &str) -> Window {
        let px: &'static mut [u32] = Box::leak(vec![0u32; crate::STRIDE / 4 * MAX_H as usize].into_boxed_slice());
        let flags: &'static [u32] = Box::leak(vec![0u32; 1].into_boxed_slice());
        let h = MAX_H - chrome_h();
        let mut app = App {
            win: 0,
            surf: px.as_mut_ptr() as *mut u8,
            flags: flags.as_ptr(),
            w: MAX_W,
            h,
            scroll: 0.0,
            dirty: true,
            relayout: false,
            ptr: (0, 0),
            raw: None,
            buttons: 0,
            pressed: false,
            travel: 0,
            dragged: false,
            anchor: None,
            sel: None,
            hover: None,
            focus: None,
            find: None,
            flash: None,
            hist: SessionHistory::new(),
            ch: Chrome::new(),
        };
        let page = Page::open(&alloc::format!("<p><a href=\"{link}\">x</a>"), String::from(url), MAX_W, h);
        loaded(&mut app, &page, false);
        Window { app, page, fonts: Fonts::new(faces()), px }
    }
    fn paint(&mut self) -> Vec<u32> {
        self.px.fill(0);
        let mut cv = Canvas::new(self.app.w, self.app.h);
        crate::overlay(&self.app, &self.page, &mut cv, &self.fonts);
        blit(&self.app, &cv, &self.fonts);
        self.px.to_vec()
    }
    fn width(&self, s: &str) -> f32 {
        self.fonts.ui().measure(s, FontSel::default(), font())
    }
}

/// The page, the titles and the status line have spent what they may: the header is as it is alone.
#[test]
fn the_header_is_drawn_when_the_page_has_spent_its_allowance() {
    let url = "https://a.example/where";
    let alone = Window::at(url, "").paint();
    assert!(alone != Window::at("https://b.example/where", "").paint(), "the address is in the picture");
    let mut w = Window::at(url, "");
    for part in [Part::Paint, Part::Status, Part::Names] {
        w.fonts.part(part, || {
            let mut blank = 0;
            for k in 0..200 {
                let mut ink = 0;
                let mut t = if part == Part::Paint { w.fonts.0.borrow_mut() } else { w.fonts.ui() };
                t.draw(0.0, 0.0, ["A", "W", "M", "Q", "B"][k % 5], FontSel::default(), 1900.0 + (k % 7) as f32, 0, &mut |_, _, _| ink += 1);
                blank += (ink == 0) as usize;
            }
            assert!(blank > 0, "the allowance is not spent");
        });
    }
    assert!(w.paint() == alone);
}

/// The address field, a tab without a title and the status line show where an address leads and not what it calls itself.
#[test]
fn every_place_shows_the_real_host() {
    let path = alloc::format!("/{}/accounts/login", "x".repeat(5000));
    let said = alloc::format!("https://bank.example-{}@evil.example{path}", "x".repeat(5000));
    let real = alloc::format!("https://evil.example{path}");
    let bank = alloc::format!("https://bank.example{path}");
    for side in [false, true] {
        let shot = |url: &str, link: &str, hover: bool| {
            let mut w = Window::at(url, link);
            if side {
                w.app.ch.layout = TabLayout::Side;
                refit(&mut w.app);
            }
            if hover {
                w.app.hover = Some(w.page.links[0]);
            }
            w.paint()
        };
        assert!(shot(&said, "", false) == shot(&real, "", false), "side {side}: the header");
        assert!(shot(&bank, "", false) != shot(&real, "", false));
        let at = "https://page.example/";
        assert!(shot(at, &said, true) == shot(at, &real, true), "side {side}: the status line");
        assert!(shot(at, &bank, true) != shot(at, &real, true) && shot(at, &real, true) != shot(at, &real, false));
    }
    // A flash that names a link.
    let mut w = Window::at("https://page.example/", &said);
    let mut v = Window::at("https://page.example/", &real);
    for (w, link) in [(&mut w, &said), (&mut v, &real)] {
        w.app.flash_address("cannot open ", link.clone(), base_of(&w.page));
    }
    assert!(w.paint() == v.paint());
    // The texts the browser writes into its own pages.
    w.app.ch.visits = vec![(said.clone(), String::new())];
    let html = newtab_html(&w.app);
    let label = html.split("example").last().unwrap();
    assert!(html.contains(">https://evil.example/xxx") && label.contains("/accounts/login</a>"), "{label}");
}

/// Two hosts that end alike are two pictures, in the field, in the tab and in the status line.
#[test]
fn a_host_that_ends_like_another_looks_different() {
    let page = "https://page.example/";
    for (a, b) in [("https://notmybank.com/login", "https://signin.bank.com/login"), ("https://wwwwebay.com/login", "https://login.ebay.com/login")] {
        assert!(Window::at(a, "").paint() != Window::at(b, "").paint());
        let shown = Window::at(a, "");
        let t = address(&shown.fonts, a, 114.0);
        assert!(t.contains(a.split('/').nth(2).unwrap()), "{t}");
        let hover = |link: &str| {
            let mut w = Window::at(page, link);
            w.app.hover = Some(w.page.links[0]);
            w.paint()
        };
        assert!(hover(a) != hover(b));
    }
}

/// A click into a long address that is scrolled to its middle puts the caret where the click is, in the whole text.
#[test]
fn a_click_lands_in_the_whole_address() {
    let url: String = "https://a.example/".chars().chain((0..5000u32).map(|k| char::from(b'a' + (k * 7 % 26) as u8))).collect();
    let mut w = Window::at(&url, "");
    w.app.ch.focus_omni();
    w.app.ch.omni.as_mut().unwrap().buf.set_cursor(2500);
    w.paint();
    let (from, scroll) = {
        let o = w.app.ch.omni.as_ref().unwrap();
        (o.from.get(), o.scroll.get())
    };
    assert!(from > 1500 && from < 2500, "{from}");
    let g = geo(&w.app.ch);
    for dx in [30, 90, 5] {
        let (x, y) = (g.omni.0 + FIELD_PAD + dx, w.app.ch.bar_y() + ctl() / 2);
        for ev in [input_ev_pack(INPUT_EV_MOUSE_ABS, una_abi::input_ev_xy_payload(x, y)), input_ev_pack(INPUT_EV_BUTTON, 1), input_ev_pack(INPUT_EV_BUTTON, 0)] {
            input(&mut w.app, &mut w.page, &mut w.fonts, ev);
        }
        let o = w.app.ch.omni.as_ref().unwrap();
        let at = o.buf.selections()[0].head;
        assert!(at > from && at < from + 1024, "{at}");
        assert!((w.width(&url[from..at]) - scroll - dx as f32).abs() <= 6.0, "{dx}: {at}");
        assert_eq!(o.buf.text().to_string(), url);
    }
}
