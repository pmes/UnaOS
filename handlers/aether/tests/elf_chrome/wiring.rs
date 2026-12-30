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
        assert_eq!(t, a.split('/').nth(2).unwrap());
        let hover = |link: &str| {
            let mut w = Window::at(page, link);
            w.app.hover = Some(w.page.links[0]);
            w.paint()
        };
        assert!(hover(a) != hover(b));
    }
}

/// What the address field says, and the room it has for it.
fn field(w: &mut Window) -> (String, i32) {
    w.paint();
    let g = geo(&w.app.ch);
    let room = g.omni.1 - 2 * FIELD_PAD;
    (address(&w.fonts, &w.app.ch.url, room as f32), room)
}

/// The buttons make room for a registrable domain of 32 characters, and go to the menu; for one that does not fit without them all
/// they stay, and the field shows the mark alone until it has the keys.
#[test]
fn the_field_has_room_for_whose_page_it_is() {
    let all = field(&mut Window::at("https://a.example/", "")).1;
    for own in ["the-ordinary-name-of-a-shop.info", "the-ordinary-name-of-shop.org.uk", "an-old-bookshop-in-a-town.com.au"] {
        assert_eq!(own.len(), 32);
        for host in [String::from(own), alloc::format!("www.shop.{own}")] {
            let mut w = Window::at(&alloc::format!("https://{host}/a/b"), "");
            let (t, room) = field(&mut w);
            println!("{host}: {} px of {room} (all buttons: {all}): {t}", w.width(&t));
            assert!(t.ends_with(own) && room > all, "{t}");
            // What left the bar is in the menu.
            let b = w.app.ch.bar();
            let gone = [b.reload, b.fwd, b.back].iter().filter(|b| !**b).count();
            assert_eq!(w.app.ch.menu_n(), MENU.len() - 3 + gone);
            let names: Vec<&str> = w.app.ch.menu_rows().iter().map(|&i| MENU[i].0).collect();
            assert_eq!(names[..gone], ["Back", "Forward", "Reload"][3 - gone..]);
            assert_eq!(names[gone], "New tab");
            assert!(!b.star && (b.reload || !b.star) && (b.fwd || !b.reload) && (b.back || !b.fwd));
            // Every button the bar has answers where it stands, and nothing stands on the field.
            let (g, y) = (geo(&w.app.ch), w.app.ch.bar_y() + 1);
            for (r, h) in [(g.back, Hot::Back), (g.fwd, Hot::Fwd), (g.reload, Hot::Reload), (Some(g.omni), Hot::Omni), (Some(g.menu), Hot::Menu)] {
                assert!(r.is_none_or(|r| hit(&w.app.ch, r.0, y) == h && hit(&w.app.ch, r.0 + r.1 - 1, y) == h));
            }
            assert!(g.omni.0 + g.omni.1 <= g.menu.0);
        }
    }
    let url = alloc::format!("https://{}.com/login", "a-bank-".repeat(8));
    let mut w = Window::at(&url, "");
    let (t, room) = field(&mut w);
    assert!(t == "\u{2026}" && room == all, "{t} {room}");
    let mark = w.paint();
    w.app.ch.focus_omni();
    assert_eq!(w.app.ch.omni.as_ref().unwrap().buf.text().to_string(), url);
    assert!(w.paint() != mark);
    // The narrowest window the compositor lets a person make.
    let mut w = Window::at("https://notmybank.com/login", "");
    w.app.ch.pw = 160;
    refit(&mut w.app);
    let (t, room) = field(&mut w);
    println!("160 px: {t} in {room}");
    assert!(t == "notmybank.com" || t == "\u{2026}", "{t}");
}

/// Back out of the bar is the menu's first row, on view, and a click there is Back.
#[test]
fn back_is_the_menu_s_first_row() {
    let mut w = Window::at("https://www.shop-of-nineteen.com/", "");
    w.app.ch.pw = 200;
    refit(&mut w.app);
    w.paint();
    assert!(!w.app.ch.bar().back);
    menu_toggle(&mut w.app.ch, &w.fonts);
    w.paint();
    let (x, y, mw, _) = w.app.ch.menu_rect();
    let at = |ch: &Chrome, k: i32| hit(ch, x + mw / 2, y + MENU_PAD + k * menu_row(ch) + 2);
    let name = |h: Hot| if let Hot::MenuItem(i) = h { MENU[i].0 } else { "" };
    assert_eq!([0, 1, 2, 3].map(|k| name(at(&w.app.ch, k))), ["Back", "Forward", "Reload", "New tab"]);
}

/// F46: the header of a page that is not secure has the browser's mark at every width and zoom, in both layouts, with the keys in the
/// field and without, and whatever the address; and no other page has it.
#[test]
fn a_page_that_is_not_secure_is_marked() {
    assert!(insecure("http://a.example/") && insecure("HTTP://a.example/") && insecure("ftp://a/"));
    assert!(!insecure("https://a.example/") && !insecure("HTTPS://a.example/") && !insecure("file:///a") && !insecure(""));
    let red = 0xff00_0000 | crate::theme::cur().warn;
    let long = alloc::format!("{}.com/login", "a-bank-".repeat(8));
    for rest in ["notmybank.com/login", "a.example/", "www.the-ordinary-name-of-a-shop.info/", &long] {
        for (side, zoom, keys, typed) in [(false, 100, false, ""), (false, 100, true, ""), (false, 300, false, ""), (false, 300, true, "https://bank.com"), (true, 100, false, ""), (true, 300, true, "")] {
            for pw in (160..=MAX_W).step_by(16) {
                let shot = |scheme: &str| {
                    let mut w = Window::at(&alloc::format!("{scheme}://{rest}"), "");
                    if side {
                        w.app.ch.layout = TabLayout::Side;
                    }
                    w.app.ch.zoom = zoom;
                    w.app.ch.pw = pw;
                    refit(&mut w.app);
                    if keys {
                        w.app.ch.focus_omni();
                        if !typed.is_empty() {
                            w.app.ch.omni.as_mut().unwrap().buf.insert(typed);
                        }
                    }
                    let px = w.paint();
                    let (g, by) = (geo(&w.app.ch), w.app.ch.bar_y());
                    // The mark's own place, and what is of its colour outside it.
                    let inside = |x: i32, y: i32| x >= g.omni.0 + FIELD_PAD - 3 && x < g.omni.0 + FIELD_PAD + WARN_W - 4 && y >= by && y < by + ctl();
                    let (mut own, mut other) = (Vec::new(), 0);
                    for y in 0..w.app.ch.page_y() {
                        for x in 0..pw {
                            let c = px[(y * MAX_W + x) as usize];
                            if inside(x, y) {
                                own.push(c);
                            } else {
                                other += (c == red) as usize;
                            }
                        }
                    }
                    (own, other)
                };
                let (mark, other) = shot("http");
                let n = mark.iter().filter(|&&c| c == red).count();
                let (none, elsewhere) = shot("https");
                let what = alloc::format!("{rest} side={side} zoom={zoom} keys={keys} {pw}: {n}");
                assert!(n >= 8 && other == 0, "{what}, {other}");
                assert!(!none.contains(&red) && elsewhere == 0, "{what}");
            }
        }
    }
}

/// F47: the field that gets the keys shows the start of the address, all of it selected; what is typed replaces it.
#[test]
fn a_focused_field_shows_the_start() {
    let url = alloc::format!("https://{}.com/-----https://bank.com", "a-bank-".repeat(8));
    for url in [url.as_str(), "http://a.example/", &alloc::format!("https://a.example/{}", "x".repeat(5000))] {
        let mut w = Window::at(url, "");
        w.app.ch.focus_omni();
        w.paint();
        let o = w.app.ch.omni.as_mut().unwrap();
        assert!(o.scroll.get() == 0.0 && o.from.get() == 0);
        assert_eq!(o.buf.selections()[0].range(), 0..url.len());
        o.buf.insert("b");
        assert_eq!(o.buf.text().to_string(), "b");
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

// ---- round 11 -------------------------------------------------------------------------------------------------------

use crate::net::stand::{asked, network, sent, Answer};

fn page_at(url: &str, html: &str) -> Answer {
    Answer { url: String::from(url), to: None, body: html.as_bytes().to_vec(), cookie: None }
}
fn sent_on(url: &str, to: &str) -> Answer {
    Answer { url: String::from(url), to: Some(String::from(to)), body: Vec::new(), cookie: None }
}
fn picture(url: &str) -> Answer {
    Answer { url: String::from(url), to: None, body: pixel_core::png::encode::encode_rgba(2, 2, &[200; 16]).unwrap(), cookie: None }
}

impl Window {
    fn load(&mut self, url: &str) {
        crate::load(&mut self.app, &mut self.page, &mut self.fonts, url, b"test", true);
    }
    /// How many of the page's pictures came, and how many failed (their `alt` stands for them).
    fn pictures(&self) -> (usize, usize) {
        let doc = self.page.doc;
        let of = |s: layout_core::ImgState| {
            let all = doc.descendants(html_core::Document::ROOT).map(|id| crate::style::N { doc, id });
            all.filter(crate::style::img_fetched).filter(|n| crate::style::img_state_of(n) == s).count()
        };
        (of(layout_core::ImgState::Loaded), of(layout_core::ImgState::Failed))
    }
    fn icon(&self) -> bool {
        self.app.ch.icons.iter().any(|(id, _)| *id == self.app.ch.strip.active())
    }
    fn send(&mut self, ev: u64) {
        input(&mut self.app, &mut self.page, &mut self.fonts, ev);
    }
    fn point(&mut self, x: i32, y: i32) {
        self.send(input_ev_pack(INPUT_EV_MOUSE_ABS, una_abi::input_ev_xy_payload(x, y)));
    }
    fn click(&mut self) {
        self.send(input_ev_pack(INPUT_EV_BUTTON, 1));
        self.send(input_ev_pack(INPUT_EV_BUTTON, 0));
    }
}

/// F52: each kind of thing a page holds, on a page that came over `https`: no request is made over `http`, whatever the page names and
/// wherever the answers send it; what answers over `https` is shown, and what does not has failed.
#[test]
fn an_https_page_asks_for_nothing_over_http() {
    let page = "https://a.example/";
    let kinds: [(&str, &str); 3] = [("img", "<img alt=x src=\"@\">"), ("image input", "<input type=image alt=x src=\"@\">"), ("icon", "<link rel=icon href=\"@\">")];
    // What the page names, the answers there are, what is asked for, and whether it comes.
    let http = "http://b.example/p.png?q=1";
    let https = "https://b.example/p.png?q=1";
    let cases: Vec<(&str, Vec<Answer>, Vec<&str>, bool)> = vec![
        (http, vec![picture(http), picture(https)], vec![https], true),
        (http, vec![picture(http)], vec![https], false),
        ("HTTP://b.example:80/p.png?q=1", vec![picture(https)], vec![https], true),
        ("http://b.example:8080/p.png", vec![picture("http://b.example:8080/p.png")], vec!["https://b.example:8080/p.png"], false),
        (https, vec![picture(https)], vec![https], true),
        ("//b.example/p.png?q=1", vec![picture(https)], vec![https], true),
        // Sent on to `http`: by another host, and by the host itself, which would send it round for ever.
        ("https://c.example/", vec![sent_on("https://c.example/", http), picture(http), picture(https)], vec!["https://c.example/", https], true),
        ("https://c.example/", vec![sent_on("https://c.example/", http), picture(http)], vec!["https://c.example/", https], false),
        (https, vec![sent_on(https, http), picture(http)], vec![https], false),
        (http, vec![sent_on(https, "ftp://b.example/"), picture(http)], vec![https], false),
    ];
    for (kind, tag) in kinds {
        for (named, answers, asks, comes) in &cases {
            let copy = |a: &Answer| Answer { url: a.url.clone(), to: a.to.clone(), body: a.body.clone(), cookie: a.cookie.clone() };
            let html = alloc::format!("<p>text</p>{}", tag.replace('@', named));
            let mut all: Vec<Answer> = answers.iter().map(copy).collect();
            all.push(page_at(page, &html));
            let net = network(all);
            let mut w = Window::at("https://start.example/", "");
            w.load(page);
            let got = asked();
            let what = alloc::format!("{kind}: {named}: {got:?}");
            assert!(got.iter().all(|u| u.starts_with("https://")), "{what}");
            let mut want = vec![page];
            want.extend(asks);
            if kind != "icon" {
                want.push("https://a.example/favicon.ico");
                assert_eq!(w.pictures(), if *comes { (1, 0) } else { (0, 1) }, "{what}");
            } else {
                assert_eq!(w.icon(), *comes, "{what}");
            }
            assert_eq!(got, want, "{what}");
            assert!(!w.app.ch.marked(), "{what}");
            drop(net);
        }
    }
}

/// A page that came over `http` is marked, and what it holds is asked for as it says.
#[test]
fn an_http_page_is_as_it_was() {
    let (page, pic) = ("http://a.example/", "http://b.example/p.png");
    let _net = network(vec![page_at(page, &alloc::format!("<img src={pic}><link rel=icon href={pic}>")), picture(pic)]);
    let mut w = Window::at("https://start.example/", "");
    w.load(page);
    assert_eq!(asked(), [page, pic, pic]);
    assert!(w.pictures() == (1, 0) && w.icon() && w.app.ch.marked());
}

/// F54: the pages the browser writes carry no mark: the one for an `http` address that did not answer, and a new tab; and each tab has
/// its own answer when it is chosen again.
#[test]
fn the_browser_s_own_pages_are_not_marked() {
    let (there, gone) = ("http://a.example/", "http://gone.example/");
    let _net = network(vec![page_at(there, "<p>text")]);
    let mut w = Window::at("https://start.example/", "");
    w.load(there);
    assert!(w.app.ch.marked());
    let first = w.app.ch.strip.active();
    new_tab(&mut w.app, &mut w.page, &mut w.fonts);
    assert!(!w.app.ch.marked());
    w.app.ch.omni = None;
    w.load(gone);
    assert!(!w.app.ch.marked() && w.app.ch.url == gone);
    let red = 0xff00_0000 | crate::theme::cur().warn;
    assert!(!w.paint()[..(MAX_W * w.app.ch.page_y()) as usize].contains(&red));
    let second = w.app.ch.strip.active();
    select_tab(&mut w.app, &mut w.page, first);
    assert!(w.app.ch.marked());
    select_tab(&mut w.app, &mut w.page, second);
    assert!(!w.app.ch.marked());
    w.load(there);
    assert!(w.app.ch.marked());
}

/// F53: the pointer on the mark, and a click on it, show what it means, whole, at every width and in both layouts; a click elsewhere or
/// a key puts it away, and what is being typed stays.
#[test]
fn the_mark_says_what_it_means() {
    for side in [false, true] {
        for pw in (160..=MAX_W).step_by(32) {
            for keys in [false, true] {
                let mut w = Window::at("http://a.example/", "");
                w.app.ch.pw = pw;
                if side {
                    w.app.ch.layout = TabLayout::Side;
                }
                refit(&mut w.app);
                if keys {
                    w.app.ch.focus_omni();
                    w.app.ch.omni.as_mut().unwrap().buf.insert("typed");
                }
                let bare = w.paint();
                let (x, y) = (geo(&w.app.ch).omni.0 + FIELD_PAD + 3, w.app.ch.bar_y() + ctl() / 2);
                w.point(x, y);
                assert!(w.app.ch.hot == Hot::Warn);
                let over = w.paint();
                assert!(over != bare, "side={side} {pw}");
                // The note holds every word, on lines that fit it.
                let room = (pw - w.app.ch.page_x() - 4 * EDGE) as f32;
                let lines = note_lines(room, &mut |s| w.width(s));
                assert!(lines.join(" ") == NOT_SECURE && lines.iter().all(|l| w.width(l) <= room), "{pw}: {lines:?}");
                assert!(w.app.ch.page_y() + lines.len() as i32 * note_row(font()) + 2 * MENU_PAD < w.app.ch.ph);
                w.click();
                let (mx, my) = (w.app.ch.page_x() + pw / 3, w.app.ch.page_y() + 150);
                w.point(mx, my);
                assert!(w.app.ch.note && w.paint() == over, "a click holds it");
                assert_eq!(w.app.ch.omni.as_ref().map(|o| o.buf.text().to_string()), keys.then(|| String::from("typed")));
                w.send(input_ev_pack(INPUT_EV_BUTTON, 1));
                assert!(!w.app.ch.note);
                // A key does the same.
                w.app.ch.note = true;
                w.send(input_ev_pack(INPUT_EV_KEY_DOWN, b'a' as u64));
                assert!(!w.app.ch.note);
            }
        }
    }
    // No mark, no note.
    let mut w = Window::at("https://a.example/", "");
    w.point(geo(&w.app.ch).omni.0 + FIELD_PAD + 3, w.app.ch.bar_y() + ctl() / 2);
    assert!(w.app.ch.hot == Hot::Omni);
}

/// F55: what is typed is seen while it is typed, with the caret: at every width, in both layouts, marked and not, at any zoom.
#[test]
fn what_is_typed_is_always_seen() {
    let long = alloc::format!("{}.com/login", "a-bank-".repeat(8));
    let mut least = i32::MAX;
    for (side, from) in [(false, 64), (true, 160)] {
        for scheme in ["http", "https"] {
            for rest in ["a.example/", &long] {
                for zoom in [100, 300] {
                    for pw in (from..=MAX_W).step_by(8) {
                        let shot = |typed: &str| {
                            let mut w = Window::at(&alloc::format!("{scheme}://{rest}"), "");
                            if side {
                                w.app.ch.layout = TabLayout::Side;
                            }
                            w.app.ch.zoom = zoom;
                            w.app.ch.pw = pw;
                            refit(&mut w.app);
                            w.app.ch.focus_omni();
                            w.app.ch.omni.as_mut().unwrap().buf.insert(typed);
                            let px = w.paint();
                            let g = geo(&w.app.ch);
                            let (x0, x1) = (g.omni.0 + w.app.ch.field_x(), g.omni.0 + g.omni.1 - FIELD_PAD);
                            assert!(g.omni.0 >= w.app.ch.page_x() && g.omni.0 + g.omni.1 <= pw);
                            // The text's own place in the field.
                            let by = w.app.ch.bar_y();
                            let text: Vec<u32> = (by + 5..by + ctl() - 5).flat_map(|y| (x0..=x1).map(move |x| (x, y))).map(|(x, y)| px[(y * MAX_W + x) as usize]).collect();
                            (text, x1 - x0, w.app.ch.mark(), w.width(typed))
                        };
                        let what = alloc::format!("side={side} {scheme}://{rest} zoom={zoom} {pw}");
                        let (a, room, mark, _) = shot("bank.com/ab");
                        let (b, _, _, _) = shot("bank.com/xy");
                        let caret = 0xff00_0000 | skin().accent;
                        assert!(a != b && a.contains(&caret) && b.contains(&caret), "{what}");
                        // Three letters and the caret at the least, and the mark wherever the window can be made this narrow.
                        let (_, _, _, three) = shot("abc");
                        assert!(room as f32 > three + 2.0, "{what}: {room} for {three}");
                        assert_eq!(mark, scheme == "http" && (pw >= 160 || mark), "{what}");
                        if pw >= 160 {
                            least = least.min(room);
                        }
                    }
                }
            }
        }
    }
    println!("the least room for typed text from 160 px up: {least} px");
}

// ---- round 12 -------------------------------------------------------------------------------------------------------

/// F56: Ctrl+S asks for nothing: the bytes that made the page are what is saved, whatever its server would say now. A page that did
/// not load says so.
#[test]
fn saving_a_page_makes_no_request() {
    let url = "https://a.example/report";
    let mut net = vec![page_at(url, "<p>as it came")];
    let one = network(core::mem::take(&mut net));
    let mut w = Window::at("https://start.example/", "");
    w.app.ch.home = Some(String::from("/home/x"));
    w.load(url);
    assert_eq!(w.page.source.as_deref(), Some(b"<p>as it came".as_slice()));
    drop(one);
    let _two = network(vec![sent_on(url, "http://a.example/report"), page_at("http://a.example/report", "<p>other")]);
    let save = input_ev_pack(INPUT_EV_KEY_DOWN, 0x13);
    w.send(save);
    // A host has no Desktop to look on, so the road ends at the name; what it would write is what `save` is given.
    assert_eq!(asked(), [""; 0]);
    let mut given = Vec::new();
    save_with(&mut w.app, url, w.page.source.as_deref(), &mut given);
    assert_eq!(given, b"<p>as it came");
    // One that did not load.
    w.load("https://gone.example/");
    assert_eq!(asked(), ["https://gone.example/"]);
    w.send(save);
    assert_eq!(asked(), [""; 0]);
    assert!(w.app.flash.as_ref().unwrap().text.starts_with("not saved, did not load"));
}

/// What the read step of a save yields.
fn save_with(app: &mut App, path: &str, held: Option<&[u8]>, given: &mut Vec<u8>) {
    save(app, path, b"test", || {
        let b = held.ok_or(una_abi::ENOENT)?;
        given.extend_from_slice(b);
        Ok(Cow::Borrowed(b))
    });
}

/// F57: a host that gives no answer is asked once for a page's parts, with a short wait; the other hosts are asked, another port of it
/// too, and the next page asks again.
#[test]
fn a_silent_host_is_asked_once() {
    let page = "https://a.example/";
    let mut html = String::new();
    for k in 0..12 {
        html.push_str(&alloc::format!("<img src=http://drops.example/{k}.png><img src=http://quiet.example/{k}.png>"));
    }
    html.push_str("<img src=http://drops.example:8443/x.png><img src=https://b.example/p.png><img src=https://b.example/none.png><img src=https://c.example/p.png>");
    html.push_str("<link rel=icon href=http://drops.example/i.png>");
    let _net = network(vec![page_at(page, &html), picture("https://b.example/p.png"), picture("https://c.example/p.png")]);
    let mut w = Window::at("https://start.example/", "");
    let want = [
        page,
        "https://drops.example/0.png",
        "https://quiet.example/0.png",
        "https://drops.example:8443/x.png",
        "https://b.example/p.png",
        "https://b.example/none.png",
        "https://c.example/p.png",
    ];
    for _ in 0..2 {
        w.load(page);
        assert_eq!(asked(), want);
        assert_eq!(w.pictures(), (2, 26));
        assert!(!w.icon());
        let waits: Vec<u64> = sent().iter().map(|s| s.2).collect();
        assert!(waits[0] == crate::net::FETCH_MS && waits[1..].iter().all(|&w| w <= 5_000), "{waits:?}");
    }
}

/// S51: a picture there is no memory for says nothing of its host: the host's other pictures are asked for.
#[test]
fn a_picture_without_memory_does_not_silence_its_host() {
    let page = "http://a.example/";
    let of = |k| alloc::format!("http://long.example/{k}.png");
    let html: String = (0..3).map(|k| alloc::format!("<img src={}>", of(k))).collect();
    let _net = network(vec![page_at(page, &html)]);
    let mut w = Window::at("http://start.example/", "");
    w.load(page);
    assert_eq!(asked()[1..4], [of(0), of(1), of(2)]);
}

/// F58: a press on the note is the browser's: it puts the note away and no link under it is followed. The next one is the page's.
#[test]
fn a_press_on_the_note_is_not_the_page_s() {
    let mut w = Window::at("http://a.example/", "");
    w.paint();
    w.point(geo(&w.app.ch).omni.0 + FIELD_PAD + 3, w.app.ch.bar_y() + ctl() / 2);
    w.click();
    w.paint();
    let (x, y, nw, nh) = w.app.ch.note_at.get();
    let (px, py) = (x + nw / 2, y + nh / 2);
    assert!(w.app.ch.note && py > w.app.ch.page_y());
    let mut to_page = |w: &mut Window, ev: u64| input(&mut w.app, &mut w.page, &mut w.fonts, ev).is_some();
    let (down, up) = (input_ev_pack(INPUT_EV_BUTTON, 1), input_ev_pack(INPUT_EV_BUTTON, 0));
    assert!(!to_page(&mut w, input_ev_pack(INPUT_EV_MOUSE_ABS, una_abi::input_ev_xy_payload(px, py))));
    assert!(!to_page(&mut w, down) && !w.app.ch.note);
    assert!(!to_page(&mut w, up));
    assert!(to_page(&mut w, input_ev_pack(INPUT_EV_MOUSE_ABS, una_abi::input_ev_xy_payload(px, py))));
    assert!(to_page(&mut w, down));
}

/// F59: an `https` picture that sends to itself is asked again, as often as any redirect.
#[test]
fn an_address_that_sends_to_itself_is_a_loop() {
    let (page, pic) = ("https://a.example/", "https://b.example/p.png");
    let _net = network(vec![page_at(page, &alloc::format!("<img src={pic}>")), sent_on(pic, pic)]);
    let mut w = Window::at("https://start.example/", "");
    w.load(page);
    let n = asked().iter().filter(|u| *u == pic).count();
    assert_eq!(n, http_core::redirect::MAX_REDIRECTS + 1);
    assert_eq!(w.pictures(), (0, 1));
}

/// F60: another site's pictures carry only the cookies that site gave for such use, the second as the first, and what the page's own
/// site gets, and the next page, is as if they had not been asked for.
#[test]
fn a_picture_carries_no_cookie_of_a_visit() {
    let bank = "https://bank60.example/";
    let with = |url: &str, c: &str| Answer { cookie: Some(String::from(c)), ..page_at(url, "<p>text<img src=/own.png>") };
    let evil = "https://evil60.example/";
    let pics = "<img src=https://bank60.example/1.png><img src=https://bank60.example/2.png>";
    let _net = network(vec![
        with(bank, "strict=1; SameSite=Strict; Secure"),
        with("https://bank60.example/lax", "lax=1; SameSite=Lax; Secure"),
        with("https://bank60.example/plain", "plain=1"),
        with("https://bank60.example/none", "none=1; SameSite=None; Secure"),
        page_at(evil, pics),
        picture("https://bank60.example/own.png"),
        Answer { cookie: Some(String::from("sly=1; Secure")), ..picture("https://bank60.example/1.png") },
        picture("https://bank60.example/2.png"),
    ]);
    let mut w = Window::at("https://start.example/", "");
    for p in ["", "lax", "plain", "none"] {
        w.load(&alloc::format!("{bank}{p}"));
    }
    let of = |url: &str| {
        let all = sent();
        let mut c: Vec<String> = all.iter().rfind(|s| s.0 == url).unwrap().1.split("; ").map(String::from).collect();
        c.sort();
        c.join(" ")
    };
    assert_eq!(of("https://bank60.example/own.png"), "lax=1 none=1 plain=1 strict=1");
    w.load(evil);
    let all = sent();
    for p in ["1.png", "2.png"] {
        assert_eq!(all.iter().find(|s| s.0.ends_with(p)).unwrap().1, "none=1", "{p}");
    }
    // From there to the bank: a visit from another site.
    w.load(bank);
    let first = sent().into_iter().find(|s| s.0 == bank).unwrap().1;
    assert!(first.contains("lax=1") && !first.contains("strict=1") && !first.contains("sly"), "{first}");
}

/// AETHER-ELF-FILE-REACH (SR10590): a page of the web reads no file by a picture, an image input or its icon, however it spells the
/// address; the same page on the volume does.
#[test]
fn a_page_of_the_web_holds_no_file() {
    use crate::net::stand::{file, volume_read};
    let at = "/home/u/x.png";
    for href in ["file:///home/u/x.png", "FiLe:/home/u/x.png", "file:\\\\\\home\\u\\x.png", "file://localhost/home/u/x.png", " fi&#9;le:///home/u/x.png", "file:///home/u/%78.png"] {
        let html = alloc::format!("<link rel=icon href=\"{href}\"><p>x<img src=\"{href}\"><input type=image src=\"{href}\">");
        for url in ["http://a.example/", "https://a.example/d/", "/home/u/a.html"] {
            let _one = network(vec![page_at(url, &html)]);
            file(at, picture("").body);
            let mut w = Window::at("https://start.example/", "");
            if crate::net::is_net(url) {
                w.load(url);
                assert_eq!(asked(), [url], "{href}");
                assert_eq!(volume_read(), [""; 0], "{url} {href}");
                assert_eq!((w.pictures(), w.icon()), ((0, 2), false), "{url} {href}");
            } else {
                file(url, html.clone().into_bytes());
                w.page = Page::open(&html, String::from(url), MAX_W, w.app.h);
                crate::image_inputs(&w.page);
                crate::favicon(&mut w.app, &w.page);
                assert_eq!(volume_read(), [at; 3], "{href}");
                assert_eq!((w.pictures(), w.icon()), ((2, 0), true), "{href}");
            }
        }
    }
}
