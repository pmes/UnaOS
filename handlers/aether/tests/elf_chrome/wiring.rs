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
            going: None,
            calm: 0,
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
    // An edit: until there is one the view stays at the address's own host.
    let url = alloc::format!("{}q{}", &url[..2499], &url[2499..]);
    let b = &mut w.app.ch.omni.as_mut().unwrap().buf;
    b.set_cursor(2499);
    b.insert("q");
    w.paint();
    let (from, scroll) = {
        let o = w.app.ch.omni.as_ref().unwrap();
        (o.from.get(), o.scroll.get())
    };
    assert!(from > 1500 && from < 2500, "{from}");
    let g = geo(&w.app.ch);
    for dx in [30, 90, 5] {
        let (x, y) = (g.omni.0 + w.app.ch.field_x() + dx, w.app.ch.bar_y() + ctl() / 2);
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
    /// The page is asked for.
    fn go(&mut self, url: &str) {
        crate::load(&mut self.app, &mut self.page, &mut self.fonts, url, b"test", Entry::New, Asker::Person);
    }
    /// The page as it is first shown.
    fn open(&mut self, url: &str) {
        self.go(url);
        self.arrive();
    }
    fn frame(&mut self) {
        crate::frame(&mut self.app, &mut self.page, &mut self.fonts);
    }
    /// Frames until `done`.
    fn until(&mut self, done: impl Fn(&Window) -> bool) {
        let t0 = Instant::now();
        while !done(self) {
            self.frame();
            assert!(t0.elapsed().as_secs() < 60);
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    /// Frames until the page asked for is shown.
    fn arrive(&mut self) {
        self.until(|w| w.app.going.is_none());
    }
    /// The page with all its parts.
    fn load(&mut self, url: &str) {
        self.open(url);
        self.settle();
    }
    /// Frames until nothing is on its way for the page.
    fn settle(&mut self) {
        self.arrive();
        self.until(|w| !crate::parts::owes(w.page.id));
    }
    /// One event as the program's loop has it: the chrome's, or the page's.
    fn event(&mut self, ev: u64) {
        if let Some(ev) = input(&mut self.app, &mut self.page, &mut self.fonts, ev) {
            crate::page_input(&mut self.app, &mut self.page, &mut self.fonts, ev);
        }
    }
    fn key(&mut self, k: u8) {
        self.event(input_ev_pack(INPUT_EV_KEY_DOWN, k as u64));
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
            let mut got = asked();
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
            got.sort();
            want.sort();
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
    let only = "http://a.example/icon";
    let _net = network(vec![page_at(page, &alloc::format!("<img src={pic}><link rel=icon href={pic}>")), page_at(only, &alloc::format!("<link rel=icon href={pic}>")), picture(pic)]);
    let mut w = Window::at("https://start.example/", "");
    w.load(page);
    assert_eq!(asked(), [page, pic, pic]);
    assert!(w.pictures() == (1, 0) && w.icon() && w.app.ch.marked());
    // An icon alone is drawn when it comes.
    w.open(only);
    assert!(!w.icon(), "the last page's is gone");
    w.app.dirty = false;
    w.settle();
    assert!(w.icon() && w.app.dirty);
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
    html.push_str("<img src=http://drops.example:8443/x.png><img src=https://b.example/p.png><img src=https://b.example/none.png><img src=https://c.example/p.png><img src=https://b.example/last.png>");
    html.push_str("<link rel=icon href=http://drops.example/i.png>");
    let _net = network(vec![page_at(page, &html), picture("https://b.example/p.png"), picture("https://c.example/p.png"), picture("https://b.example/last.png")]);
    let mut w = Window::at("https://start.example/", "");
    let mut want = [
        page,
        "https://drops.example/0.png",
        "https://quiet.example/0.png",
        "https://drops.example:8443/x.png",
        "https://b.example/p.png",
        "https://b.example/none.png",
        "https://c.example/p.png",
        "https://b.example/last.png",
    ];
    want[1..].sort();
    for _ in 0..2 {
        w.load(page);
        // Which of a silent host's twelve is the one asked for is as the threads run.
        let mut got: Vec<String> = asked().into_iter().map(|u| if u.contains("//drops.example/") || u.contains("//quiet.example/") { u[..u.rfind('/').unwrap()].to_string() + "/0.png" } else { u }).collect();
        got[1..].sort();
        assert_eq!(got, want);
        assert_eq!(w.pictures(), (3, 26));
        assert!(!w.icon());
        let waits: Vec<u64> = sent().iter().map(|s| s.2).collect();
        assert!(waits[0] > crate::net::FETCH_MS - 1_000 && waits[1..].iter().all(|&w| w > 3_000 && w <= 4_000), "{waits:?}");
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
    let asked = asked();
    assert!((0..3).all(|k| asked.contains(&of(k))), "{asked:?}"); // in any order: the workers ask side by side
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
    let pics = "<img src=https://bank60.example/1.png><img src=https://bank60.example/2.png><a href=https://bank60.example/>x</a>";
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
    // From there to the bank, by its link: a visit from another site.
    click_first_link(&mut w);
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
                let page = Page::open(&html, String::from(url), MAX_W, w.app.h);
                core::mem::replace(&mut w.page, page).free();
                crate::begin_parts(&w.page, true);
                w.settle();
                assert_eq!(volume_read(), [at; 3], "{href}");
                assert_eq!((w.pictures(), w.icon()), ((2, 0), true), "{href}");
            }
        }
    }
}

// ---- AETHERLOAD (SR10730) ---------------------------------------------------------------------------------------------

use std::time::{Duration, Instant};

/// `n` pictures at `host`, each 40 x 30 by its attributes, a line of text after each.
fn gallery(host: &str, n: usize) -> String {
    (0..n).map(|k| alloc::format!("<p><img alt=x width=40 height=30 src=https://{host}/{k}.png> line {k} <a href=/{k}>to {k}</a></p>")).collect()
}

/// F61: thirty pictures of a host that takes the connection and says nothing. The page is there at once with its boxes; scrolling, typing
/// in the address field, a new tab and Esc are each answered within a frame while they stall; Esc ends the loading and not the program.
#[test]
fn the_window_answers_while_pictures_stall() {
    let page = "https://a.example/";
    let _net = network(vec![page_at(page, &gallery("stalls.example", 30))]);
    let mut w = Window::at("https://start.example/", "");
    let mut worst = Duration::ZERO;
    let mut timed = |w: &mut Window, what: &str, act: &mut dyn FnMut(&mut Window)| {
        let t = Instant::now();
        act(w);
        crate::frame(&mut w.app, &mut w.page, &mut w.fonts);
        let took = t.elapsed();
        println!("{what}: {took:?}");
        worst = worst.max(took);
    };
    timed(&mut w, "the page", &mut |w| w.open(page));
    assert_eq!(w.page.links.len(), 30);
    assert!(w.page.doc_h > 30.0 * 30.0, "the boxes have their size: {}", w.page.doc_h);
    let id = w.page.id;
    let t0 = Instant::now();
    while crate::parts::now(id).0 < crate::parts::HANDS || asked().is_empty() {
        crate::frame(&mut w.app, &mut w.page, &mut w.fonts);
        assert!(t0.elapsed().as_secs() < 10);
    }
    std::thread::sleep(Duration::from_millis(50));
    timed(&mut w, "a key down", &mut |w| w.key(KEY_DOWN));
    assert_eq!(w.app.scroll, crate::STEP);
    timed(&mut w, "the wheel", &mut |w| w.event(input_ev_pack(INPUT_EV_WHEEL, -1i8 as u8 as u64)));
    assert_eq!(w.app.scroll, 4.0 * crate::STEP);
    timed(&mut w, "ctrl+l", &mut |w| w.key(0x0c));
    for c in b"b.example" {
        timed(&mut w, "a letter", &mut |w| w.key(*c));
    }
    assert_eq!(w.app.ch.omni.as_ref().unwrap().buf.text().to_string(), "b.example");
    timed(&mut w, "esc in the field", &mut |w| w.key(KEY_ESC));
    assert!(w.app.ch.omni.is_none() && crate::parts::owes(id), "the field's Esc is the field's");
    let first = w.app.ch.strip.active();
    timed(&mut w, "a new tab", &mut |w| w.key(0x14));
    timed(&mut w, "back to the first", &mut |w| select_tab(&mut w.app, &mut w.page, first));
    assert!(w.page.id == id && crate::parts::owes(id), "another tab ends nothing");
    timed(&mut w, "esc", &mut |w| w.key(KEY_ESC));
    assert!(!crate::parts::owes(id));
    assert_eq!(w.pictures(), (0, 30));
    // Esc again, a moment later, was meant for the loading too: the program is there.
    timed(&mut w, "esc again", &mut |w| w.key(KEY_ESC));
    println!("the longest: {worst:?}");
    // The host's build has no optimisation; laying the page out is most of it.
    assert!(worst < Duration::from_millis(500), "{worst:?}");
    // The workers leave, and only the first contact was ever made with the host.
    let t0 = Instant::now();
    while crate::parts::now(id).0 > 0 {
        crate::frame(&mut w.app, &mut w.page, &mut w.fonts);
        assert!(t0.elapsed().as_secs() < 10);
    }
}

/// What a page left behind is dropped: its pictures are not the next page's, whose elements have the same numbers; and a closed tab's
/// end with it.
#[test]
fn an_old_page_s_picture_is_nobody_s() {
    let (old, new) = ("https://a.example/", "https://b.example/");
    let same = |host: &str| alloc::format!("<img alt=x src=https://{host}/p.png>");
    let _net = network(vec![page_at(old, &same("stalls.example")), page_at(new, &same("none.example"))]);
    let mut w = Window::at("https://start.example/", "");
    let wait = |w: &mut Window, on: bool| {
        let t0 = Instant::now();
        while (crate::parts::now(0).0 > 0) != on {
            crate::frame(&mut w.app, &mut w.page, &mut w.fonts);
            assert!(t0.elapsed().as_secs() < 10);
        }
    };
    for how in ["a navigation", "a reload", "a closed tab"] {
        if how == "a closed tab" {
            new_tab(&mut w.app, &mut w.page, &mut w.fonts);
        }
        w.open(old);
        let id = w.page.id;
        wait(&mut w, true);
        match how {
            "a navigation" => w.open(new),
            "a reload" => {
                reload(&mut w.app, &mut w.page, &mut w.fonts);
                w.arrive();
            }
            _ => close_tab(&mut w.app, &mut w.page, &mut w.fonts),
        }
        assert!(w.page.id != id && !crate::parts::owes(id), "{how}");
        if how == "a reload" {
            assert!(crate::parts::owes(w.page.id));
            w.key(KEY_ESC);
        }
        w.settle();
        wait(&mut w, false);
        if how != "a closed tab" {
            assert_eq!(w.pictures(), (0, 1), "{how}");
        }
        // A result under the number of a page that is gone has no one to take it.
        assert!(crate::parts::take(id).is_none());
    }
}

/// The pictures come in batches and each batch lays the page out once; the reader's place and selection stay; a tab in the back keeps its
/// own pictures.
#[test]
fn pictures_come_in_batches() {
    let page = "https://a.example/";
    let tall = pixel_core::png::encode::encode_rgba(20, 60, &[200; 4800]).unwrap();
    let mut answers: Vec<Answer> = (0..30).map(|k| Answer { body: tall.clone(), ..picture(&alloc::format!("https://slow.example/{k}.png")) }).collect();
    answers.push(page_at(page, &gallery("slow.example", 30).replace(" width=40 height=30", "")));
    let _net = network(answers);
    let mut w = Window::at("https://start.example/", "");
    w.open(page);
    let bare = w.page.doc_h;
    for _ in 0..10 {
        w.key(KEY_DOWN);
    }
    w.app.sel = Some((3, 9));
    let at = w.page.boxes.iter().position(|b| b.bottom > w.app.scroll).unwrap();
    let shown = w.page.boxes[at].top - w.app.scroll;
    let t0 = Instant::now();
    let mut layouts = 0;
    while crate::parts::owes(w.page.id) {
        let was = w.pictures();
        crate::frame(&mut w.app, &mut w.page, &mut w.fonts);
        layouts += (w.pictures() != was) as usize;
        std::thread::sleep(Duration::from_millis(1));
    }
    // The first at once, one each `BATCH_MS`, and the last part at once whenever it comes (`parts::take`, `last`).
    let most = 2 + t0.elapsed().as_millis() as usize / crate::parts::BATCH_MS as usize;
    println!("30 pictures in {:?}: {layouts} layouts, {most} at most; {bare} px high, then {}", t0.elapsed(), w.page.doc_h);
    assert!(layouts <= most && layouts > 1 && w.pictures() == (30, 0) && w.page.doc_h > bare + 900.0);
    assert_eq!(w.app.sel, Some((3, 9)));
    assert!((w.page.boxes[at].top - w.app.scroll - shown).abs() < 0.5, "the line at the top stays");
    assert_eq!(crate::parts::now(w.page.id).1, 30 * 8192, "the heap's blocks");
    // Another page in another tab, and back.
    let first = w.app.ch.strip.active();
    new_tab(&mut w.app, &mut w.page, &mut w.fonts);
    w.load(page);
    select_tab(&mut w.app, &mut w.page, first);
    assert_eq!(w.pictures(), (30, 0));
    // Pictures that come while the tab is in the back are there when it is chosen.
    w.open(page);
    let second = w.app.ch.strip.tabs().iter().map(|t| t.id).find(|&t| t != first).unwrap();
    select_tab(&mut w.app, &mut w.page, second);
    let t0 = Instant::now();
    while w.app.ch.parked.iter().any(|p| crate::parts::owes(p.page.id)) {
        crate::frame(&mut w.app, &mut w.page, &mut w.fonts);
        assert!(t0.elapsed().as_secs() < 10);
    }
    select_tab(&mut w.app, &mut w.page, first);
    assert!(w.app.relayout && w.pictures() == (30, 0));
}

/// A page's parts wait 20 s together; then the rest have failed without a request, until the page is loaded again. The clock is run
/// down here to its last 300 ms.
#[test]
fn a_page_s_pictures_have_one_allowance() {
    let page = "https://a.example/";
    let html: String = (0..30).map(|k| alloc::format!("<img alt=x src=https://stalls.example:{}/p.png>", 1000 + k)).collect();
    let _net = network(vec![page_at(page, &html)]);
    let mut w = Window::at("https://start.example/", "");
    for _ in 0..2 {
        w.open(page);
        crate::parts::leave_ms(w.page.id, 300);
        let t0 = Instant::now();
        w.settle();
        assert!(t0.elapsed() > Duration::from_millis(250) && t0.elapsed() < Duration::from_secs(5), "{:?}", t0.elapsed());
        assert_eq!(w.pictures(), (0, 30));
        assert_eq!(asked().len(), 1 + crate::parts::HANDS, "the page, and what could wait side by side");
    }
}

/// No thread is to be had: the pictures have failed, a page too, and nothing is fetched on the window's thread.
#[test]
fn without_a_thread_nothing_is_fetched() {
    let page = "https://a.example/";
    let _net = network(vec![page_at(page, &gallery("p.example", 3)), picture("https://p.example/0.png")]);
    let mut w = Window::at("https://start.example/", "");
    w.open(page);
    crate::thread::NONE_LEFT.store(true, std::sync::atomic::Ordering::Relaxed);
    w.settle();
    assert_eq!(w.pictures(), (0, 3));
    assert_eq!(asked(), [page]);
    w.load(page);
    crate::thread::NONE_LEFT.store(false, std::sync::atomic::Ordering::Relaxed);
    assert!(w.page.own && asked().is_empty());
}

/// A page's pictures have one budget of memory, asked by what the file says it is; a large JPEG is made smaller and keeps its size on the
/// page. The page's memory is given back with it.
#[test]
fn a_page_s_pictures_have_one_budget() {
    let page = "https://a.example/";
    let big = |url: &str, w: u32, h: u32| Answer { body: pixel_core::png::encode::encode_rgba(w, h, &vec![7; (w * h * 4) as usize]).unwrap(), ..picture(url) };
    // 9 MiB each, and one that says it is 60000 x 60000.
    let mut lie = picture("https://p.example/2.png");
    lie.body[16..24].copy_from_slice(&[0, 0, 0xea, 0x60, 0, 0, 0xea, 0x60]);
    let _net = network(vec![page_at(page, &gallery("p.example", 3)), big("https://p.example/0.png", 1536, 1536), big("https://p.example/1.png", 1536, 1536), lie]);
    let mut w = Window::at("https://start.example/", "");
    w.load(page);
    assert_eq!(w.pictures(), (1, 2));
    let id = w.page.id;
    assert_eq!(crate::parts::now(id).1, 16 << 20, "the heap's block for 9 MiB");
    w.open("https://gone.example/");
    assert_eq!(crate::parts::now(id).1, 0);
}

/// A grey JPEG of 2400 x 1600 (one bit for each block's DC, one for its end), 15 MB in full, is held at half its size.
#[test]
fn a_large_jpeg_is_made_smaller() {
    let page = "https://a.example/";
    let mut b = vec![0xff, 0xd8, 0xff, 0xdb, 0, 67, 0];
    b.extend([1u8; 64]);
    b.extend([0xff, 0xc0, 0, 11, 8, 6, 64, 9, 96, 1, 1, 0x11, 0]);
    for class in [0u8, 0x10] {
        b.extend([0xff, 0xc4, 0, 20, class, 1]);
        b.extend([0u8; 16]);
    }
    b.extend([0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0]);
    b.extend(vec![0u8; 300 * 200 * 2 / 8]);
    b.extend([0xff, 0xd9]);
    let _net = network(vec![page_at(page, "<img src=/p.jpg>"), Answer { body: b, ..picture("https://a.example/p.jpg") }]);
    let mut w = Window::at("https://start.example/", "");
    crate::net::TRUST_BYTES.store(28 << 20, std::sync::atomic::Ordering::Relaxed); // beside a store with the staged intermediates
    w.load(page);
    crate::net::TRUST_BYTES.store(0, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(w.pictures(), (1, 0));
    assert_eq!(crate::parts::now(w.page.id).1, 4 << 20, "the heap's block for 1200 x 800");
    let scaled = crate::parts::spent(w.page.id);
    assert!(scaled > 0 && scaled < pixel_core::cost::STILL_WORK / 2, "{scaled}");
    let doc = w.page.doc;
    let img = doc.descendants(html_core::Document::ROOT).map(|id| crate::style::N { doc, id }).find(crate::style::img_fetched).unwrap();
    assert_eq!(crate::style::with_image(&img, |p| (p.size, p.img.width, p.img.height)), Some(((2400, 1600), 1200, 800)));
}

/// F66: a connection cut in the answer is that picture's fault: the others of its host are asked for.
#[test]
fn a_cut_answer_is_one_picture_s() {
    let page = "https://a.example/";
    let mut answers: Vec<Answer> = (0..20).filter(|k| *k != 3).map(|k| picture(&alloc::format!("https://p.example/{k}.png"))).collect();
    answers.push(page_at(page, &gallery("p.example", 20)));
    let _net = network(answers);
    let mut w = Window::at("https://start.example/", "");
    w.load(page);
    assert_eq!(w.pictures(), (19, 1));
    assert_eq!(asked().iter().filter(|u| u.contains("p.example/")).count(), 20);
}

/// F66: a page that loaded and could not be held says that there was no memory, not that it did not load.
#[test]
fn a_page_not_held_says_why() {
    let page = "https://a.example/";
    let _net = network(vec![page_at(page, "<p>text")]);
    let mut w = Window::at("https://start.example/", "");
    w.app.ch.home = Some(String::from("/home/x"));
    w.load(page);
    w.page.source = None;
    w.key(0x13);
    assert!(w.app.flash.as_ref().unwrap().text.starts_with("not saved, no memory"));
}

/// The cookies the last request for `url` carried, sorted.
fn cookies(all: &[(String, String, u64)], url: &str) -> String {
    let mut c: Vec<&str> = all.iter().rfind(|s| s.0 == url).unwrap_or_else(|| panic!("{url} was not asked for")).1.split("; ").collect();
    c.sort();
    c.join(" ")
}

fn click_first_link(w: &mut Window) {
    w.app.focus = Some(0);
    w.key(b'\n');
    w.settle();
}

/// F63, F64, F65: a site is its scheme too; a chain that was elsewhere stays so; a link counts from the page it stands on; what the
/// person types is its own site; a reload asks as the page was asked for.
#[test]
fn whose_page_asks_decides_the_cookies() {
    let bank = "https://bank61.example/";
    let with = |url: &str, c: &str| Answer { cookie: Some(String::from(c)), ..page_at(url, "<p>text") };
    let all = "lax=1 strict=1";
    let _net = network(vec![
        with(bank, "strict=1; SameSite=Strict; Secure"),
        with("https://bank61.example/lax", "lax=1; SameSite=Lax; Secure"),
        page_at("https://bank61.example/act", "<p>done"),
        picture("https://bank61.example/pic"),
        // F63: the same name over http, which anyone on the way can write.
        page_at("http://bank61.example/", "<img src=https://bank61.example/pic><a href=https://bank61.example/act>x</a>"),
        // F64: a picture and a link that go away and come back.
        page_at("https://bank61.example/forum", "<img src=https://evil61.example/hop><a href=https://evil61.example/hop2>x</a>"),
        sent_on("https://evil61.example/hop", "https://bank61.example/pic"),
        sent_on("https://evil61.example/hop2", "https://bank61.example/act"),
        // F65.
        page_at("https://evil61.example/", "<a href=https://bank61.example/act>x</a>"),
        page_at("https://bank61.example/own", "<img src=/pic><a href=/act>x</a>"),
    ]);
    let (act, pic) = ("https://bank61.example/act", "https://bank61.example/pic");
    let mut w = Window::at("https://start.example/", "");
    w.load(bank);
    w.load("https://bank61.example/lax");
    sent();
    // By hand, and from the site itself: every cookie.
    w.load(act);
    assert_eq!(cookies(&sent(), act), all, "typed");
    w.load("https://bank61.example/own");
    assert_eq!(cookies(&sent(), pic), all, "its own picture");
    click_first_link(&mut w);
    assert_eq!(cookies(&sent(), act), all, "its own link");
    // F63.
    w.load("http://bank61.example/");
    assert_eq!(cookies(&sent(), pic), "", "a picture on the http page");
    click_first_link(&mut w);
    assert_eq!(cookies(&sent(), act), "lax=1", "a link on the http page");
    // F64.
    w.load("https://bank61.example/forum");
    assert_eq!(cookies(&sent(), pic), "", "a picture sent away and back");
    click_first_link(&mut w);
    assert_eq!(cookies(&sent(), act), "lax=1", "a link sent away and back");
    // F65: the bank is loaded in another tab before the link is followed.
    w.load("https://evil61.example/");
    let evil = w.app.ch.strip.active();
    new_tab(&mut w.app, &mut w.page, &mut w.fonts);
    w.app.ch.omni = None;
    w.load(bank);
    select_tab(&mut w.app, &mut w.page, evil);
    sent();
    click_first_link(&mut w);
    assert_eq!(cookies(&sent(), act), "lax=1", "a link of the tab in the back");
    reload(&mut w.app, &mut w.page, &mut w.fonts);
    w.settle();
    assert_eq!(cookies(&sent(), act), "lax=1", "its reload");
}

/// F66: a page of the volume has no partition: a `Partitioned` cookie is not kept as everyone's.
#[test]
fn a_volume_page_keeps_no_partitioned_cookie() {
    let track = "https://track66.example/p.png";
    let cookie = |c: &str, url: &str| Answer { cookie: Some(String::from(c)), ..picture(url) };
    let _net = network(vec![
        cookie("chip=1; Secure; SameSite=None; Partitioned", track),
        cookie("plain=1; Secure; SameSite=None", "https://track66.example/q.png"),
    ]);
    let mut w = Window::at("https://start.example/", "");
    let html = alloc::format!("<img src={track}><img src=https://track66.example/q.png>");
    let page = Page::open(&html, String::from("/home/x/Desktop/saved.html"), w.app.w, w.app.h);
    core::mem::replace(&mut w.page, page).free();
    crate::begin_parts(&w.page, false);
    w.settle();
    assert_eq!(w.pictures(), (2, 0));
    w.load(track);
    assert_eq!(cookies(&sent(), track), "plain=1");
}

// ---- the page itself (SR10735) and the sockets (SR10736) ----------------------------------------------------------------

/// The rows of the picture `px` above the page.
fn header(w: &Window, px: &[u32]) -> Vec<u32> {
    px[..crate::STRIDE / 4 * w.app.ch.page_y() as usize].to_vec()
}

/// A page of a host that takes the connection and says nothing, asked for from a page whose pictures stall too: it gets its connection,
/// the old page stays and works, the address field stays the old page's, and Esc gives the new page up and leaves the old one loading.
#[test]
fn the_window_answers_while_a_page_stalls() {
    let (page, next) = ("https://a.example/", "https://stalls.example/next");
    let html = gallery("stalls.example", 30) + &alloc::format!("<a href={next}>x</a>");
    let _net = network(vec![page_at(page, &html)]);
    let mut w = Window::at("https://start.example/", "");
    w.open(page);
    let id = w.page.id;
    w.until(|_| crate::sockets::now().0 == crate::parts::HANDS); // and the kept one is left
    w.app.flash = None;
    let before = w.paint();
    asked();
    let mut worst = Duration::ZERO;
    let mut timed = |w: &mut Window, what: &str, act: &mut dyn FnMut(&mut Window)| {
        let t = Instant::now();
        act(w);
        w.frame();
        let took = t.elapsed();
        println!("{what}: {took:?}");
        worst = worst.max(took);
    };
    w.app.focus = Some(30);
    timed(&mut w, "a link", &mut |w| w.key(b'\n'));
    w.app.focus = None;
    w.app.scroll = 0.0;
    assert!(w.app.going.is_some() && w.page.id == id);
    let t0 = Instant::now();
    w.until(|_| asked().iter().any(|u| u == next));
    println!("the page has a connection after {:?}", t0.elapsed());
    assert!(t0.elapsed() < Duration::from_secs(2), "the pictures make way");
    let after = w.paint();
    assert!(header(&w, &after) == header(&w, &before), "the field says whose page is on view");
    assert!(after != before, "the status line says what is loading");
    // Another link under the pointer is said, the one that loads is not said twice.
    w.app.hover = Some(w.page.links[30]);
    assert!(w.paint() == after);
    w.app.hover = Some(w.page.links[0]);
    assert!(w.paint() != after);
    w.app.hover = None;
    timed(&mut w, "a key down", &mut |w| w.key(KEY_DOWN));
    assert_eq!(w.app.scroll, crate::STEP);
    timed(&mut w, "the wheel", &mut |w| w.event(input_ev_pack(INPUT_EV_WHEEL, -1i8 as u8 as u64)));
    assert_eq!(w.app.scroll, 4.0 * crate::STEP);
    timed(&mut w, "ctrl+l", &mut |w| w.key(0x0c));
    for c in b"b.example" {
        timed(&mut w, "a letter", &mut |w| w.key(*c));
    }
    timed(&mut w, "esc in the field", &mut |w| w.key(KEY_ESC));
    assert!(w.app.ch.omni.is_none() && w.app.going.is_some(), "the field's Esc is the field's");
    timed(&mut w, "esc", &mut |w| w.key(KEY_ESC));
    assert!(w.app.going.is_none() && w.page.id == id && url_of(&w.page.path) == page);
    assert!(crate::parts::owes(id) && w.pictures().1 == 0, "the pictures that made way have not failed");
    assert!(!w.app.hist.can_go(1) && w.app.hist.current().map(|e| e.url.as_str()) == Some(page));
    timed(&mut w, "esc for the pictures", &mut |w| w.key(KEY_ESC));
    assert_eq!(w.pictures(), (0, 30));
    timed(&mut w, "esc again", &mut |w| w.key(KEY_ESC));
    println!("the longest: {worst:?}");
    assert!(worst < Duration::from_millis(500), "{worst:?}");
    w.until(|_| crate::parts::now(0).0 == 0);
}

/// A new address ends the loading of the last one, whose page never comes.
#[test]
fn a_new_address_ends_the_loading() {
    let (slow, new) = ("https://slow.example/", "https://b.example/");
    let _net = network(vec![page_at(slow, "<p>slow"), page_at(new, "<p>new")]);
    let mut w = Window::at("https://start.example/", "");
    w.go(slow);
    w.until(|_| !asked().is_empty());
    w.open(new);
    assert_eq!(w.page.path, new);
    let until = Instant::now() + Duration::from_millis(150);
    w.until(|_| Instant::now() > until);
    assert_eq!(w.page.path, new);
    assert_eq!(w.app.hist.current().map(|e| e.url.as_str()), Some(new));
}

/// Back is made when its page is there; given up, the tab is where it was.
#[test]
fn back_moves_when_the_page_is_there() {
    let (one, two) = ("https://slow.example/", "https://b.example/");
    let _net = network(vec![page_at(one, "<p>one"), page_at(two, "<p>two")]);
    let mut w = Window::at("https://start.example/", "");
    w.open(one);
    w.open(two);
    traverse(&mut w.app, &mut w.page, &mut w.fonts, -1);
    assert!(w.app.going.is_some() && w.app.hist.current().map(|e| e.url.as_str()) == Some(two) && !w.app.hist.can_go(1));
    w.key(KEY_ESC);
    assert!(w.app.going.is_none() && w.page.path == two && w.app.hist.current().map(|e| e.url.as_str()) == Some(two) && !w.app.hist.can_go(1));
    traverse(&mut w.app, &mut w.page, &mut w.fonts, -1);
    w.arrive();
    assert!(w.page.path == one && w.app.hist.current().map(|e| e.url.as_str()) == Some(one) && w.app.hist.can_go(1));
}

/// A tab in the back keeps what it loads, and shows it when it is chosen; a closed one drops it. While a button is down nothing moves.
#[test]
fn a_tab_keeps_what_it_loads() {
    let slow = "https://slow.example/";
    let _net = network(vec![page_at(slow, "<p>slow")]);
    let mut w = Window::at("https://start.example/", "");
    let first = w.app.ch.strip.active();
    w.go(slow);
    new_tab(&mut w.app, &mut w.page, &mut w.fonts);
    let until = Instant::now() + Duration::from_millis(200);
    w.until(|_| Instant::now() > until);
    assert_eq!(w.page.path, NEWTAB);
    select_tab(&mut w.app, &mut w.page, first);
    assert!(w.page.path != slow && w.app.going.is_some());
    w.app.pressed = true;
    w.frame();
    assert!(w.app.going.is_some(), "the button is down");
    w.app.pressed = false;
    w.frame();
    assert!(w.page.path == slow && w.app.going.is_none());
    new_tab(&mut w.app, &mut w.page, &mut w.fonts);
    w.app.ch.omni = None;
    w.go(slow);
    let id = w.app.going.as_ref().unwrap().id;
    close_tab(&mut w.app, &mut w.page, &mut w.fonts);
    assert!(w.app.going.is_none() && !crate::parts::owes(id));
}

/// L1 of the review: on hosts that keep connections open the program holds no more sockets than it gave itself, some of them parked, and none once the
/// page is loaded, or its loading given up.
#[test]
fn no_more_sockets_than_its_own_limit() {
    let page = "http://keeps.example/";
    let hosts = ["keeps.example", "keeps.a.example", "keeps.b.example"];
    let html: String = hosts.iter().map(|h| gallery(h, 5).replace("https:", "http:")).collect();
    let mut answers = vec![page_at(page, &html)];
    answers.extend(hosts.iter().flat_map(|h| (0..5).map(move |k| picture(&alloc::format!("http://{h}/{k}.png")))));
    let _net = network(answers);
    let mut w = Window::at("https://start.example/", "");
    crate::sockets::now();
    for how in ["loaded", "given up"] {
        w.open(page);
        assert_eq!(crate::sockets::now().1, 1, "the page's connection is parked for its pictures");
        if how == "loaded" {
            w.settle();
            assert_eq!(w.pictures(), (15, 0));
        } else {
            w.key(KEY_ESC);
        }
        w.until(|_| crate::parts::now(0).0 == 0);
        w.frame(); // what came is taken
        w.frame(); // and nothing loads any more
        let (used, parked, most) = crate::sockets::now();
        assert_eq!((used, parked), (0, 0), "{how}");
        assert!(most <= crate::sockets::SOCKETS && (how == "given up" || most >= 2), "{how}: {most}");
    }
}

/// Other programs hold every socket: the page says that, and not that it was not found; a picture's host is not held to be silent for it.
#[test]
fn no_socket_is_no_silent_host() {
    let none_left = |on| crate::net::stand::NO_SOCKET.store(on, std::sync::atomic::Ordering::Relaxed);
    let (page, next) = ("https://a.example/", "https://b.example/");
    let _net = network(vec![page_at(page, &gallery("p.example", 2)), page_at(next, "<p>b"), picture("https://p.example/0.png"), picture("https://p.example/1.png")]);
    let mut w = Window::at("https://start.example/", "");
    w.open(page);
    none_left(true);
    let t0 = Instant::now();
    w.until(|_| t0.elapsed() > Duration::from_millis(450));
    none_left(false);
    w.settle();
    assert_eq!(w.pictures(), (1, 1), "the second asked again");
    none_left(true);
    w.open(next);
    none_left(false);
    let text = w.page.doc.text_content(html_core::Document::ROOT);
    assert!(w.page.own && text.contains("No connection is free") && text.contains("Closing Aether") && !text.contains("moment"), "{text}");
    assert!(w.app.flash.as_ref().unwrap().text.starts_with("no connection is free"));
    w.open(next);
    assert_eq!(w.page.path, next);
}

/// L2 of the review: the certificate store is loaded once, whoever asks first.
#[test]
fn one_store_for_all_threads() {
    let _net = network(Vec::new());
    let stores = crate::net::stand::stores;
    let (all, reads) = stores(4, 0, true);
    assert!(reads == 1 && all[0].is_ok() && all.iter().all(|s| *s == all[0]));
    assert_eq!(stores(1, una_abi::EIO, false), (vec![all[0]], 0));
}

/// L14: a volume that was busy when the program started is read again; one that has no store is not.
#[test]
fn a_store_that_could_not_be_read_is_read_again() {
    let stores = crate::net::stand::stores;
    let _net = network(Vec::new());
    assert_eq!(stores(1, una_abi::EAGAIN, true), (vec![Err(una_abi::EAGAIN)], 1));
    let (now, reads) = stores(1, 0, false);
    assert!(now[0].is_ok() && reads == 1);
    assert_eq!(stores(1, una_abi::ENOENT, true), (vec![Err(una_abi::ENOENT)], 1));
    assert_eq!(stores(1, 0, false), (vec![Err(una_abi::ENOENT)], 0));
}

/// What the address field shows: its text while it has the keys, else the page's address; and whether the page's mark is on view.
fn in_field(w: &Window) -> (String, bool) {
    let ch = &w.app.ch;
    (ch.omni.as_ref().map_or_else(|| ch.url.clone(), |o| o.buf.text().to_string()), ch.mark())
}

/// L10: when a page takes the place of another, its address and its mark come with it, whatever the person does in the field.
#[test]
fn address_mark_and_page_change_together() {
    let (safe, bare) = ("https://slow.example/", "http://slow.example/");
    let _net = network(vec![page_at(safe, "<p>safe"), page_at(bare, "<p>bare")]);
    for (old, new, marked) in [(safe, bare, true), (bare, safe, false)] {
        let mut w = Window::at("https://start.example/", "");
        let shown = |s: &str, m| (String::from(s), m);
        // The field first, then the page: untouched, or with the caret moved, it shows the new address, selected.
        for moved in [false, true] {
            w.open(old);
            w.go(new);
            w.key(0x0c);
            if moved {
                w.key(KEY_RIGHT);
            }
            assert_eq!(in_field(&w), shown(old, !marked));
            w.arrive();
            assert_eq!((w.page.path.as_str(), in_field(&w)), (new, shown(new, marked)));
            let o = w.app.ch.omni.as_ref().unwrap();
            assert_eq!(o.buf.selections()[0], edit_core::Selection::new(new.len(), 0));
            let focused = w.paint();
            w.key(KEY_ESC);
            assert_eq!(in_field(&w), shown(new, marked));
            // The picture is the one of a field focused after the page came.
            w.key(0x0c);
            let again = w.paint();
            assert!(header(&w, &focused) == header(&w, &again));
            w.key(KEY_ESC);
        }
        // What was typed stays, before and after the page came; the mark is the page's; Esc leads to its address.
        w.open(old);
        w.go(new);
        w.key(0x0c);
        w.key(b'b');
        w.arrive();
        assert_eq!((w.page.path.as_str(), in_field(&w)), (new, shown("b", marked)));
        w.key(b'c');
        assert_eq!(in_field(&w), shown("bc", marked));
        w.key(KEY_ESC);
        assert_eq!(in_field(&w), shown(new, marked));
        // A part of the old address is an edit too, and an emptied field.
        for keys in [&[KEY_RIGHT, 0x08][..], &[0x08]] {
            w.open(old);
            w.go(new);
            w.key(0x0c);
            keys.iter().for_each(|k| w.key(*k));
            let edit = in_field(&w).0;
            assert!(edit != old);
            w.arrive();
            assert_eq!(in_field(&w), shown(&edit, marked));
            w.key(KEY_ESC);
            assert_eq!(in_field(&w), shown(new, marked));
        }
        // The page first, then the field; and Esc before the page came.
        w.open(old);
        w.go(new);
        w.key(0x0c);
        w.key(KEY_ESC);
        assert_eq!(in_field(&w), shown(old, !marked));
        w.arrive();
        assert_eq!(in_field(&w), shown(new, marked));
        w.key(0x0c);
        assert_eq!(in_field(&w), shown(new, marked));
        w.key(KEY_ESC);
    }
}

/// L15: Back twice while a page loads is two entries, Back and Forward none, and more than there are changes nothing.
#[test]
fn steps_add_up_while_a_page_loads() {
    let urls = ["https://slow.example/1", "https://slow.example/2", "https://slow.example/3"];
    let _net = network(urls.iter().map(|u| page_at(u, "<p>x")).collect());
    let mut w = Window::at("https://start.example/", "");
    urls.iter().for_each(|u| w.open(u));
    let step = |w: &mut Window, d| traverse(&mut w.app, &mut w.page, &mut w.fonts, d);
    let entry = |w: &Window| w.app.hist.current().map(|e| e.url.clone()).unwrap();
    step(&mut w, -1);
    step(&mut w, -1);
    w.arrive();
    assert_eq!((w.page.path.as_str(), entry(&w).as_str()), (urls[0], urls[0]));
    step(&mut w, 1);
    step(&mut w, 1);
    step(&mut w, 1);
    w.arrive();
    assert_eq!((w.page.path.as_str(), entry(&w).as_str()), (urls[2], urls[2]));
    step(&mut w, -1);
    step(&mut w, 1);
    assert!(w.app.going.is_none() && w.page.path == urls[2] && entry(&w) == urls[2]);
}

/// M1: four tabs were left while their hosts say nothing. A click in the fifth begins in the same frame and its page comes; none of the four is
/// ended or asked again. A fifth load in the back waits its turn and is asked for once, when one of the four is done.
#[test]
fn a_click_begins_at_once_behind_four_tabs() {
    let (page, last) = ("https://b.example/", "https://c.example/");
    let _net = network(vec![page_at(page, "<p>b"), page_at(last, "<p>c")]);
    let mut w = Window::at("https://start.example/", "");
    crate::sockets::now();
    let leave = |w: &mut Window, k: usize| {
        let url = alloc::format!("https://stalls.example/{k}");
        w.go(&url);
        let seen = std::cell::Cell::new(false);
        w.until(|_| seen.replace(seen.get() || asked().contains(&url)));
        let tab = w.app.ch.strip.active();
        new_tab(&mut w.app, &mut w.page, &mut w.fonts);
        w.app.ch.omni = None;
        tab
    };
    let tabs: Vec<u64> = (0..crate::parts::BACK).map(|k| leave(&mut w, k)).collect();
    w.frame();
    assert_eq!(crate::parts::now(0).0, crate::parts::BACK);
    w.go(page);
    w.frame();
    assert!(crate::parts::now(0).0 == crate::thread::WORKERS && w.app.ch.stands.is_empty(), "it has a worker in the frame of the click");
    let t0 = Instant::now();
    w.arrive();
    assert!(w.page.path == page && t0.elapsed() < Duration::from_secs(2), "{:?}", t0.elapsed());
    assert_eq!(asked(), [page]);
    // A fifth in the back.
    let id = crate::parts::fetch_page(last, &Asker::Person);
    let t0 = Instant::now();
    w.until(|_| t0.elapsed() > Duration::from_millis(200));
    assert!(crate::parts::stands(id) && asked().is_empty() && tabs.iter().all(|t| w.app.ch.parked.iter().any(|p| p.id == *t && p.going.is_some())));
    // A fifth tab is left as well: now a page is at every worker, and the next click waits and says so.
    leave(&mut w, 4);
    w.go(page);
    let on = w.app.ch.strip.active();
    w.until(|w| w.app.ch.stands == [on]);
    let label = |w: &Window, t: u64, px| crate::chrome::tab_label(&w.app.ch, &w.fonts, w.app.ch.strip.get(t).unwrap(), px);
    assert!(label(&w, on, 900.0) == crate::WAITING.trim_end() && label(&w, tabs[0], 900.0) != label(&w, on, 900.0));
    assert!(asked().is_empty());
    // One tab is closed: the tab on view goes before the load that stood longer.
    select_tab(&mut w.app, &mut w.page, tabs[0]);
    close_tab(&mut w.app, &mut w.page, &mut w.fonts);
    select_tab(&mut w.app, &mut w.page, on);
    w.arrive();
    assert!(w.page.path == page && w.app.ch.stands.is_empty());
    assert!(asked() == [page] && crate::parts::stands(id), "four are in the back still");
    select_tab(&mut w.app, &mut w.page, tabs[1]);
    close_tab(&mut w.app, &mut w.page, &mut w.fonts);
    select_tab(&mut w.app, &mut w.page, on);
    let got = pages(&[id]);
    assert!(got[0].1.got.is_ok() && asked() == [last]);
    assert_eq!(crate::sockets::now().2, crate::sockets::SOCKETS);
}

/// M1: a tab that loads is left and chosen again: its load keeps its worker, is the one of the tab on view, and is asked for once.
#[test]
fn a_load_keeps_its_worker_when_its_tab_comes_back() {
    let pdf = "http://a.example/1.pdf";
    let _net = network(vec![file_at(pdf, long_pdf(9 << 20, b'a'))]);
    crate::spool::disk::WRITE_MS.store(8, std::sync::atomic::Ordering::Relaxed);
    let mut w = Window::at("https://start.example/", "");
    let first = w.app.ch.strip.active();
    w.go(pdf);
    w.until(|_| !crate::spool::disk::files().0.is_empty());
    let name = crate::spool::disk::files().0[0].0.clone();
    new_tab(&mut w.app, &mut w.page, &mut w.fonts);
    let back: Vec<u64> = (0..crate::parts::BACK).map(|k| crate::parts::fetch_page(&alloc::format!("https://stalls.example/{k}"), &Asker::Person)).collect();
    w.until(|_| crate::parts::stands(back[3]));
    assert!(!crate::parts::stands(back[2]), "the PDF is one of the four");
    select_tab(&mut w.app, &mut w.page, first);
    w.until(|_| !crate::parts::stands(back[3]));
    assert!(w.app.going.is_some() && crate::parts::now(0).0 == crate::thread::WORKERS, "the PDF is the kept worker's");
    w.arrive();
    assert!(w.page.pdf.is_some() && crate::spool::disk::files().0[0].0 == name);
    assert_eq!(sent().iter().filter(|s| s.0 == pdf).count(), 1);
}

/// L11, L12: a name that is not found is asked once, holds no socket, and the page says no more than is known.
#[test]
fn a_failed_lookup_holds_nothing() {
    let _net = network(Vec::new());
    let mut w = Window::at("https://start.example/", "");
    let no_name = |on| crate::net::stand::NO_NAME.store(on, std::sync::atomic::Ordering::Relaxed);
    no_name(true);
    for k in 0..6 {
        w.open(&alloc::format!("https://none{k}.example/"));
        assert_eq!(crate::sockets::now().0, 0);
    }
    no_name(false);
    let text = w.page.doc.text_content(html_core::Document::ROOT);
    assert!(w.page.own && text.contains("Not found") && !text.contains("connection"), "{text}");
}

/// L13: what the store takes beyond its room comes off the pictures' budget.
#[test]
fn the_store_takes_from_the_pictures() {
    let page = "https://a.example/";
    let body = pixel_core::png::encode::encode_rgba(1536, 1536, &vec![7; 1536 * 1536 * 4]).unwrap(); // a block of 16 MiB, and as much to decode
    let _net = network(vec![page_at(page, &gallery("p.example", 1)), Answer { body, ..picture("https://p.example/0.png") }]);
    let mut w = Window::at("https://start.example/", "");
    let bytes = |n| crate::net::TRUST_BYTES.store(n, std::sync::atomic::Ordering::Relaxed);
    for (store, shown) in [(12 << 20, (1, 0)), ((12 << 20) + 1, (0, 1))] {
        bytes(store);
        w.load(page);
        assert_eq!(w.pictures(), shown);
    }
    bytes(0);
}

// ---- round 5 --------------------------------------------------------------------------------------------------------

/// Every text the browser draws now: the page, the status line and the header.
fn drawn(w: &mut Window) -> Vec<String> {
    crate::txt::DRAWN.with_borrow_mut(Vec::clear);
    let mut cv = Canvas::new(w.app.w, w.app.h);
    if let Some(t) = w.page.tree.as_ref() {
        crate::paint::paint(&mut cv, t, 0.0, w.page.bg, &w.fonts, &w.page.inks, &crate::marks(&w.app, &w.page));
    }
    w.paint();
    crate::txt::DRAWN.with_borrow_mut(core::mem::take)
}

/// L20, the gate: on every road by which an address a page supplied is drawn, its user-info is not in any text drawn, and its host is.
#[test]
fn no_user_info_is_ever_drawn() {
    use std::sync::atomic::Ordering::Relaxed;
    let said = "https://mail.example-xxxx:secret@evil.example/there";
    let (start, link) = ("https://a.example/", alloc::format!("<a href=\"{said}\">x</a>"));
    let pdf = "https://mail.example-xxxx:secret@evil.example/broken.pdf";
    let _net = network(vec![page_at(start, &link), sent_on("https://go.example/", said), page_at(said, "<p>there"), page_at(pdf, "%PDF-1.4 broken")]);
    let check = |w: &mut Window, road: &str| {
        let all = drawn(w);
        for t in &all {
            assert!(!t.contains("mail.") && !t.contains("secret") && !t.contains("@evil"), "{road}: {t}");
        }
        assert!(all.concat().contains("evil.exam"), "{road}: {all:?}");
    };
    for side in [false, true] {
        let mut w = Window::at("https://start.example/", "");
        if side {
            w.app.ch.layout = TabLayout::Side;
            refit(&mut w.app);
        }
        w.open(start);
        w.app.hover = Some(w.page.links[0]);
        w.app.flash = None;
        check(&mut w, "a link under the pointer");
        w.app.hover = None;
        w.app.flash_address("cannot open ", String::from(said), base_of(&w.page));
        check(&mut w, "a link that is not opened");
        w.go(said);
        check(&mut w, "what loads");
        w.key(0x0c);
        w.arrive();
        // Its address came under a field with the keys that nothing was done in; the status line's own is taken away.
        w.app.flash = None;
        check(&mut w, "the field with the keys");
        let bare = "https://evil.example/there";
        assert_eq!(w.app.ch.omni.as_ref().unwrap().buf.text().to_string(), bare, "what is copied");
        w.key(KEY_RIGHT);
        check(&mut w, "the caret placed");
        w.key(KEY_ESC);
        check(&mut w, "the field, the tab without a title");
        // By a redirect.
        w.open(start);
        w.go("https://go.example/");
        w.key(0x0c);
        w.arrive();
        w.app.flash = None;
        assert!(w.page.path.contains("mail.example"));
        check(&mut w, "sent there");
        w.key(KEY_ESC);
        w.app.flash_address("", w.page.path.clone(), None);
        check(&mut w, "the page's address on the status line");
        // The browser's own lists.
        w.app.ch.visits = vec![(String::from(said), String::new())];
        w.app.ch.bookmarks.toggle(said, "");
        w.open(NEWTAB);
        check(&mut w, "the lists of the new tab");
        // The pages the browser writes when one does not come.
        let stand = [None, Some(&crate::net::stand::NO_NAME), Some(&crate::net::stand::NO_SOCKET), Some(&crate::net::stand::NO_ROOTS)];
        for (k, on) in stand.into_iter().enumerate() {
            let to = alloc::format!("https://mail.example-xxxx:secret@evil.example/gone{k}");
            on.inspect(|on| on.store(true, Relaxed));
            w.open(&to);
            on.inspect(|on| on.store(false, Relaxed));
            assert!(w.page.own);
            check(&mut w, &alloc::format!("a page that failed, {k}"));
            w.app.flash = None;
            check(&mut w, "its text");
        }
        w.open(pdf);
        check(&mut w, "a PDF that is refused");
    }
}

/// L20: a host too long for the field comes under the keys in the form for showing, its registrable domain whole or not at all; all of it is
/// selected, what is typed replaces it, and what is copied is the address.
#[test]
fn a_long_host_is_not_shown_by_its_start() {
    let long = alloc::format!("https://mail.example.{}evil.example/there", "with.many.labels.".repeat(6));
    let _net = network(vec![page_at(&long, "<p>there")]);
    let mut w = Window::at("https://start.example/", "");
    w.go(&long);
    w.key(0x0c);
    w.arrive();
    w.app.flash = None;
    let all = drawn(&mut w).concat();
    assert!(all.contains("evil.example") && !all.contains("mail"), "{all}");
    let o = w.app.ch.omni.as_ref().unwrap();
    assert!(!o.touched() && o.buf.text().to_string() == long);
    // Selected again after a step, it is shown so again.
    w.key(KEY_RIGHT);
    assert!(w.app.ch.omni.as_ref().unwrap().touched());
    w.key(0x0c);
    assert!(!drawn(&mut w).concat().contains("mail"));
    w.key(b'b');
    assert_eq!(in_field(&w).0, "b");
}

/// L25: beside a text the person typed stands the sign of an edit, never beside the page's address; the page's mark stays, to the left of it.
#[test]
fn an_edit_has_its_sign() {
    for (url, marked) in [("http://a.example/", true), ("https://a.example/", false)] {
        let mut w = Window::at(url, "");
        assert!(!w.app.ch.edits());
        w.key(0x0c);
        assert!(!w.app.ch.edits());
        let before = w.app.ch.field_x();
        w.key(b'b');
        assert!(w.app.ch.edits() && w.app.ch.mark() == marked && w.app.ch.field_x() == before + EDIT_W);
        let with = w.paint();
        // The page's mark is where it was, and only it is the page's note.
        let g = geo(&w.app.ch);
        let y = w.app.ch.bar_y() + ctl() / 2;
        assert_eq!(hit(&w.app.ch, g.omni.0 + FIELD_PAD + 2, y) == Hot::Warn, marked);
        assert!(hit(&w.app.ch, g.omni.0 + w.app.ch.sign_x() + 2, y) == Hot::Omni);
        let dim = 0xff00_0000 | skin().dim;
        let x0 = g.omni.0 + w.app.ch.sign_x();
        let n = (w.app.ch.bar_y() + 3..w.app.ch.bar_y() + ctl() - 3).flat_map(|y| (x0..x0 + EDIT_W - 2).map(move |x| (x, y))).filter(|&(x, y)| with[(y * MAX_W + x) as usize] == dim).count();
        assert!(n >= 8, "{n}");
        w.key(KEY_ESC);
        assert!(!w.app.ch.edits());
    }
}

/// L21, L22: a page that did not come for want of certificates or of a network says that, and not that connections or its name are at fault.
#[test]
fn each_want_has_its_sentence() {
    use crate::net::stand::{NO_ADAPTER, NO_PLACE, NO_ROOTS, NO_SOCKET};
    use std::sync::atomic::Ordering::Relaxed;
    let _net = network(Vec::new());
    let mut w = Window::at("https://start.example/", "");
    let mut text = |on: &[&std::sync::atomic::AtomicBool]| {
        on.iter().for_each(|b| b.store(true, Relaxed));
        w.open("https://a.example/");
        on.iter().for_each(|b| b.store(false, Relaxed));
        assert!(w.page.own);
        w.page.doc.text_content(html_core::Document::ROOT)
    };
    let t = text(&[&NO_ROOTS]);
    assert!(t.contains("certificate authorities") && !t.contains("lookup") && !t.contains("Not found"), "{t}");
    let t = text(&[&NO_ADAPTER]);
    assert!(t.contains("cable is not connected") && t.contains("no network adapter") && !t.contains("taken"), "{t}");
    let t = text(&[&NO_PLACE]);
    assert!(t.contains("could not be looked up just now") && !t.contains("taken") && !t.contains("Not found"), "{t}");
    let t = text(&[&NO_SOCKET]);
    assert!(t.contains("taken") && !t.contains("adapter"), "{t}");
}

/// L23: a store whose intermediates could not be read serves, and the next page reads again, a part of a page does not; one that cannot be read
/// at all then takes nothing away.
#[test]
fn a_store_without_its_intermediates_is_read_again() {
    let stores = crate::net::stand::stores_by;
    let _net = network(Vec::new());
    let (first, _) = stores(1, 0, true, false, true);
    assert!(first[0].is_ok());
    assert_eq!(stores(1, 0, false, true, false), (first.clone(), 0));
    assert_eq!(stores(1, una_abi::EIO, false, true, true), (first.clone(), 1));
    let (whole, reads) = stores(1, 0, false, true, true);
    assert!(whole[0].is_ok() && whole != first && reads == 1);
    assert_eq!(stores(1, 0, false, true, true), (whole, 0));
}

/// L24: where the machine has no socket for a lookup for a moment, no picture of the host is lost; a name there is not is asked for once.
#[test]
fn a_lookup_without_a_socket_costs_no_picture() {
    let page = "https://a.example/";
    let mut answers = vec![page_at(page, &gallery("p.example", 6))];
    answers.extend((0..6).map(|k| picture(&alloc::format!("https://p.example/{k}.png"))));
    let _net = network(answers);
    let no_name = |on| crate::net::stand::NO_NAME.store(on, std::sync::atomic::Ordering::Relaxed);
    let no_socket = |on| crate::net::stand::NO_PLACE.store(on, std::sync::atomic::Ordering::Relaxed);
    let mut w = Window::at("https://start.example/", "");
    w.open(page);
    no_socket(true);
    let t0 = Instant::now();
    w.until(|_| t0.elapsed() > Duration::from_millis(100));
    assert_eq!(w.pictures().1, 0);
    no_socket(false);
    w.settle();
    assert_eq!(w.pictures(), (6, 0));
    w.open(page);
    no_name(true);
    w.settle();
    no_name(false);
    assert_eq!(w.pictures().1, 6);
}

// ---- round 6 --------------------------------------------------------------------------------------------------------

/// The room for the field's text.
fn text_room(w: &Window) -> i32 {
    geo(&w.app.ch).omni.1 - FIELD_PAD - w.app.ch.field_x()
}

/// L26: the page's address with the caret in it, wherever the keys or a click put the caret: its registrable domain is in view whole, or
/// nothing of it is.
#[test]
fn the_real_host_stays_in_view_under_the_caret() {
    let a = alloc::format!("https://mail.example.{}evil.example/there", "with.many.labels.".repeat(6));
    let b = alloc::format!("https://evil.example:8080/{}/https://mail.example/inbox", "x".repeat(200));
    let far = alloc::format!("https://evil.example/{}", "https://mail.example/".repeat(300));
    let own = alloc::format!("https://www.{}.com/https://mail.example/", "a-bank-".repeat(8));
    let (mut cut, mut shown) = (0, 0);
    for (url, site) in [(&a, "evil.example"), (&b, "evil.example:8080"), (&far, "evil.example"), (&own, &own[12..own.len() - 22])] {
        assert_eq!(url[elide::site(url).0..elide::site(url).1], *site);
        for scheme in ["https", "http"] {
            for pw in [120, 160, 240, 400, MAX_W] {
                let url = url.replacen("https", scheme, 1);
                let mut w = Window::at(&url, "");
                w.app.ch.pw = pw;
                refit(&mut w.app);
                w.key(0x0c);
                w.paint();
                let mut check = |w: &mut Window, how: &str| {
                    let all = drawn(w);
                    let what = alloc::format!("{scheme} {pw} {how}: {url:.60}");
                    let o = w.app.ch.omni.as_ref().unwrap();
                    assert!(!o.edited() && !w.app.ch.edits(), "{what}");
                    if !o.touched() {
                        return;
                    }
                    let (s0, s1) = elide::site(&url);
                    let from = o.from.get();
                    if !all.iter().any(|t| t.contains(site)) {
                        assert!(w.width(site) + 2.0 > text_room(w) as f32, "{what}");
                        assert!(all.iter().all(|t| !t.contains("mail.ex")), "{what}: {all:?}");
                        cut += 1;
                        return;
                    }
                    assert!(from <= s0, "{what}");
                    let (x0, x1) = (w.width(&url[from..s0]) - o.scroll.get(), w.width(&url[from..s1]) - o.scroll.get());
                    assert!(x0 >= 0.0 && x1 <= text_room(w) as f32, "{what}: {x0}..{x1}");
                    shown += 1;
                };
                for k in [KEY_RIGHT, KEY_LEFT, KEY_UP, KEY_RIGHT, KEY_RIGHT, KEY_DOWN, KEY_LEFT, 0x05] {
                    w.key(k);
                    check(&mut w, "a key");
                }
                for act in [15, 11, 16, 10, 12] {
                    omni_action(&mut w.app, act);
                    check(&mut w, "an action");
                }
                for dx in [1, 20, 70, 5].into_iter().filter(|&dx| dx < text_room(&w)).collect::<Vec<_>>() {
                    w.key(0x0c);
                    w.paint();
                    let (x, y) = (geo(&w.app.ch).omni.0 + w.app.ch.field_x() + dx, w.app.ch.bar_y() + ctl() / 2);
                    w.point(x, y);
                    w.click();
                    let o = w.app.ch.omni.as_ref().unwrap();
                    // The caret is where the click was, in what is shown from then on.
                    if o.touched() {
                        let at = o.buf.selections()[0].head;
                        let cx = w.width(&url[o.from.get()..at]) - o.scroll.get();
                        assert!((cx - dx as f32).abs() <= 8.0, "{pw} {dx}: {cx}");
                    }
                    check(&mut w, "a click");
                }
                // From an edit on it is the person's text, around the caret.
                w.key(0x05);
                w.key(b'z');
                w.paint();
                let o = w.app.ch.omni.as_ref().unwrap();
                let t = o.buf.text().to_string();
                assert!(o.edited() && w.width(&t[o.from.get()..]) - o.scroll.get() <= text_room(&w) as f32);
            }
        }
    }
    assert!(cut > 0 && shown > 0, "{cut} {shown}");
}

/// L26: whose page it is stands in the field's ink and the rest dim, with the keys and without; what the person typed is all in ink.
#[test]
fn whose_page_it_is_stands_out() {
    let url = "https://w.ab.co/t";
    let mut w = Window::at(url, "");
    // The strongest ink in each of the three parts, measured from the field's ground; the caret at the start is left out.
    let far = |c: u32| [0, 8, 16].iter().map(|s| ((c >> s & 255) as i32 - (skin().field_bg >> s & 255) as i32).abs()).sum::<i32>();
    let (dim, ink) = (far(skin().dim), far(skin().field_ink));
    assert!(ink > dim + 60, "{dim} {ink}");
    let inks = |w: &mut Window, s: &str| {
        let px = w.paint();
        let (g, by) = (geo(&w.app.ch), w.app.ch.bar_y());
        let x = |b: usize| g.omni.0 + w.app.ch.field_x() + w.width(&s[..b]) as i32;
        let most = |a: i32, b: i32| (by + 5..by + ctl() - 5).flat_map(|y| (a..b).map(move |x| (x, y))).map(|(x, y)| far(px[(y * MAX_W + x) as usize])).max().unwrap();
        let (a, b) = elide::site(s);
        [most(x(0) + 2, x(a)), most(x(a), x(b)), most(x(b), x(s.len()))].map(|c| c > dim + 30)
    };
    assert!(drawn(&mut w).iter().any(|t| t == url), "all of it has room");
    for k in [None, Some(0x0c), Some(KEY_RIGHT)] {
        k.inspect(|&k| w.key(k));
        assert_eq!(inks(&mut w, url), [false, true, false], "{k:?}");
    }
    w.key(b'z');
    assert_eq!(inks(&mut w, url), [true; 3]);
}

/// L27: a file's address is one line in the field, as an address is written, leads to the same file, and Enter on it searches for nothing.
#[test]
fn a_file_s_address_is_written_as_one() {
    let _net = network(Vec::new());
    for path in ["/x\necho hi\n", "/my notes.html", "/a\u{202e}b", "/100% #1?.html", "/a\\b|c", "/caf\u{e9}/../x", "/https://mail.example/"] {
        let mut w = Window::at(path, "");
        w.key(0x0c);
        let t = w.app.ch.omni.as_ref().unwrap().buf.text().to_string();
        assert!(!t.contains(|c: char| c.is_control() || c == ' ' || c == '\u{202e}') && t.starts_with("file:///"), "{t:?}");
        assert!(!crate::ui::clip_text(&t).contains(&b'\n'));
        let plain = if path.contains("..") { "/x" } else { path };
        assert_eq!(crate::net::given("/elsewhere", &t).unwrap(), (String::from(plain), None), "{t}");
        w.key(KEY_RIGHT);
        assert!(!drawn(&mut w).concat().contains('\u{202e}'));
        w.key(b'\n');
        w.settle();
        assert!(w.app.ch.omni.is_none() && asked().is_empty());
        assert!(!crate::net::is_net(&w.page.path) && !w.page.path.contains("search"), "{}", w.page.path);
    }
}

/// L30: the person's text has a line under it at every width, also where the pencil has no room, and the page's address never has it.
#[test]
fn an_edit_has_its_line_at_every_width() {
    let mut bare = 0;
    for url in ["http://a.example/", "https://a.example/"] {
        for pw in (64..=MAX_W).step_by(4) {
            let mut w = Window::at(url, "");
            w.app.ch.pw = pw;
            refit(&mut w.app);
            let mut line = |w: &mut Window| {
                let px = w.paint();
                let (x0, y) = (geo(&w.app.ch).omni.0 + w.app.ch.field_x(), w.app.ch.bar_y() + ctl() - 4);
                (x0..x0 + text_room(w)).filter(|x| px[(y * MAX_W + x) as usize] == 0xff00_0000 | skin().dim).count() as i32 == text_room(w)
            };
            assert!(!line(&mut w), "{pw}");
            w.key(0x0c);
            assert!(!line(&mut w), "{pw}");
            w.key(KEY_RIGHT);
            assert!(!line(&mut w), "{pw}");
            w.key(b'b');
            assert!(line(&mut w) && text_room(&w) > 0, "{pw}");
            bare += !w.app.ch.edits() as i32;
        }
    }
    assert!(bare > 0, "the pencil had room everywhere");
}

/// L31: beside a title in the new tab's lists stands whose page it is, whatever the title says.
#[test]
fn a_title_does_not_stand_for_an_address() {
    let mut w = Window::at("https://start.example/", "");
    let long = alloc::format!("https://u:p@mail.example.{}evil.example:81/x", "with.many.labels.".repeat(20));
    let title = "\u{202e}https://mail.example/inbox";
    w.app.ch.visits = vec![(String::from("https://evil.example/"), String::from(title)), (String::from("/x"), String::new())];
    w.app.ch.visits.push((String::from("file:///a b"), String::from(title)));
    w.app.ch.bookmarks.toggle(&long, title);
    let html = newtab_html(&w.app);
    for beside in ["evil.example", "\u{2026}.evil.example:81", "file:///a b"] {
        assert!(html.contains(&alloc::format!(">https://mail.example/inbox</a> ({beside})</li>")), "{beside}: {html}");
    }
    assert!(!html.contains('\u{202e}') && !html.contains("welcome.html)"));
}

// ---- round 7 --------------------------------------------------------------------------------------------------------

/// Pictures that stall leave one socket for a page: it is there at once, and none of them has made way for it.
#[test]
fn a_socket_is_kept_for_the_page() {
    let (page, next) = ("https://a.example/", "https://b.example/");
    let _net = network(vec![page_at(page, &gallery("stalls.example", 9)), page_at(next, "<p>b")]);
    let mut w = Window::at("https://start.example/", "");
    w.open(page);
    let before = std::cell::Cell::new(0);
    w.until(|_| {
        before.set(before.get() + sent().len());
        before.get() == 1 + crate::parts::HANDS && crate::sockets::now().0 == crate::parts::HANDS
    });
    let p = crate::sockets::permit(|| crate::sockets::PAGE, || false);
    assert!(p.is_ok() && crate::sockets::now().0 == crate::sockets::PARTS);
    assert!(crate::sockets::permit(|| crate::sockets::PART, || false).is_err_and(|e| e == crate::sockets::BUSY));
    drop(p);
    w.open(next);
    assert_eq!(w.page.path, next);
    // No picture ended and stood in the queue again.
    assert!(sent().iter().all(|s| s.0.starts_with(next)));
}

/// Each of the kernel's three words has its own sentence, and no other's.
#[test]
fn the_kernel_s_words_have_their_sentences() {
    use crate::sockets::{BUSY, EMFILE, ENFILE};
    let says = |code: i64| crate::net::why(code).unwrap().1;
    assert_eq!((EMFILE, ENFILE, una_abi::ENODEV), (-24, -23, -19));
    assert!(says(-24).starts_with("Aether's own connections") && says(BUSY) == says(-24));
    assert!(says(-23).starts_with("every network connection this computer has is taken"));
    assert!(says(-19).contains("cable is not connected") && says(-19).contains("no network adapter"));
}

// ---- the join with the readers' branch (SR10656 on SR10735) ---------------------------------------------------------------

/// A PDF of one page, `n` bytes long at least: the rest is a stream nobody asks for, of `fill`.
fn long_pdf(n: usize, fill: u8) -> Vec<u8> {
    let mut b = b"%PDF-1.4\n".to_vec();
    let mut at = Vec::new();
    let pad = alloc::format!("<< /Length {n} >>\nstream\n");
    for (i, o) in ["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 >>", "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >>", &pad].iter().enumerate() {
        at.push(b.len());
        b.extend(alloc::format!("{} 0 obj\n{o}", i + 1).bytes());
        if i == 3 {
            b.extend(vec![fill; n]);
            b.extend(b"\nendstream");
        }
        b.extend(b"\nendobj\n");
    }
    let xref = b.len();
    b.extend(b"xref\n0 5\n0000000000 65535 f \n");
    at.iter().for_each(|o| b.extend(alloc::format!("{o:010} 00000 n \n").bytes()));
    b.extend(alloc::format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").bytes());
    b
}

fn file_at(url: &str, body: Vec<u8>) -> Answer {
    Answer { url: String::from(url), to: None, body, cookie: None }
}

/// What the workers brought for `ids`, each with the time it came, in the order they came.
fn pages(ids: &[u64]) -> Vec<(u64, crate::parts::Fetched, Duration)> {
    let (t0, mut got) = (Instant::now(), Vec::new());
    while got.len() < ids.len() {
        crate::parts::front(0);
        crate::parts::tend();
        got.extend(ids.iter().filter_map(|&id| crate::parts::page(id).map(|f| (id, f, t0.elapsed()))));
        assert!(t0.elapsed().as_secs() < 60);
        std::thread::sleep(Duration::from_millis(1));
    }
    got
}

/// L37: two tabs load a PDF each that is too long to hold, at the same time: each has its own file, sealed by a number of its own, and
/// gets back what it was sent; each file goes with its tab and the other stays.
#[test]
fn two_long_pdfs_at_once() {
    use pdf_core::source::Source;
    let urls = ["http://a.example/1.pdf", "http://b.example/2.pdf"];
    let sent = [long_pdf(5 << 20, b'a'), long_pdf(5 << 20, b'b')];
    let _net = network(urls.iter().zip(&sent).map(|(u, b)| file_at(u, b.clone())).collect());
    crate::spool::disk::WRITE_MS.store(2, std::sync::atomic::Ordering::Relaxed);
    let ids = urls.map(|u| crate::parts::fetch_page(u, &Asker::Person));
    let mut got = pages(&ids);
    got.sort_by_key(|g| g.0);
    let (files, most) = crate::spool::disk::files();
    assert_eq!((files.len(), most), (2, 2), "both were being written");
    assert!(files.iter().all(|(name, b)| name.starts_with("/home/x/.cache/aether/open/225-") && b.len() > 5 << 20));
    assert!(!files.iter().any(|(_, b)| b.windows(5).any(|w| w == b"%PDF-") || b.windows(64).any(|w| w.iter().all(|c| *c == w[0]))), "in clear");
    // One key, two nonces: where both hold the same bytes, the files differ.
    assert!(files[0].1[..64] != files[1].1[..64] && sent[0][..64] == sent[1][..64]);
    let mut tabs: Vec<_> = got.into_iter().map(|g| match g.1.got {
        Ok((crate::pdf::Got::File(v), _)) => v,
        _ => panic!("no file"),
    }).collect();
    for (v, sent) in tabs.iter().zip(&sent) {
        let mut b = vec![0; v.len as usize];
        assert!(v.read_at(0, &mut b) && b == *sent);
        let mut b = [0; 100];
        assert!(v.read_at(4_000_001, &mut b) && b == sent[4_000_001..4_000_101]);
    }
    // A worker removes it (M3).
    let left = |n: usize| {
        let t0 = Instant::now();
        while crate::spool::disk::files().0.len() > n {
            crate::parts::tend();
            assert!(t0.elapsed().as_secs() < 20);
            std::thread::sleep(Duration::from_millis(1));
        }
        crate::spool::disk::files().0.len()
    };
    drop(tabs.remove(0));
    assert_eq!(left(1), 1);
    let mut b = [0; 8];
    assert!(tabs[0].read_at(0, &mut b) && b == *b"%PDF-1.4");
    drop(tabs);
    assert_eq!(left(0), 0);
}

/// L37: the time of one load is not the other's: the one whose host stops half way ends when its own is over, and its file with it, while
/// the one that began later is still coming in and arrives.
#[test]
fn each_load_has_its_own_time() {
    let (late, slow) = ("http://late.example/1.pdf", "http://b.example/2.pdf");
    let _net = network(vec![file_at(late, long_pdf(9 << 20, b'a')), file_at(slow, long_pdf(5 << 20, b'b'))]);
    let first = crate::parts::fetch_page(late, &Asker::Person);
    crate::parts::tend();
    std::thread::sleep(Duration::from_millis(3_000));
    crate::spool::disk::WRITE_MS.store(20, std::sync::atomic::Ordering::Relaxed); // 160 writes: 3 s and more
    let second = crate::parts::fetch_page(slow, &Asker::Person);
    let got = pages(&[first, second]);
    println!("{:?} {:?}", got[0].2, got[1].2);
    assert_eq!((got[0].0, got[1].0), (first, second));
    assert!(got[0].1.got.is_err() && got[0].1.lost == Some("net-timeout"));
    assert!(matches!(got[1].1.got, Ok((crate::pdf::Got::File(_), _))));
    assert_eq!(crate::spool::disk::files().0.len(), 1);
}

/// L37: names are the time's, so two loads that begin in one millisecond must not share one.
#[test]
fn no_two_files_have_one_name() {
    let _net = network(Vec::new());
    let made: Vec<_> = std::thread::scope(|s| (0..4).map(|_| s.spawn(|| (0..20).map(|_| crate::spool::Own::new(0).ok().unwrap().0).collect::<Vec<_>>())).collect::<Vec<_>>().into_iter().flat_map(|t| t.join().unwrap()).collect());
    let one: std::collections::BTreeSet<_> = made.iter().collect();
    assert_eq!((made.len(), one.len()), (80, 80));
}

/// L37: Esc on a long PDF that is coming in, and the program's end meanwhile: nothing stays on the disk, and nothing is written after.
#[test]
fn a_load_that_ends_leaves_no_file() {
    let url = "http://a.example/1.pdf";
    let _net = network(vec![file_at(url, long_pdf(6 << 20, b'a'))]);
    crate::spool::disk::WRITE_MS.store(5, std::sync::atomic::Ordering::Relaxed);
    let there = || !crate::spool::disk::files().0.is_empty();
    let mut w = Window::at("http://start.example/", "");
    w.go(url);
    w.until(|_| there());
    assert!(crate::stop(&mut w.app, &w.page));
    w.until(|_| !there());
    let id = crate::parts::fetch_page(url, &Asker::Person);
    crate::parts::tend();
    while !there() {
        std::thread::sleep(Duration::from_millis(1));
    }
    crate::spool::remove_all();
    assert!(!there());
    let got = pages(&[id]);
    assert!(got[0].1.got.is_err() && got[0].1.lost == Some("net-disk") && !there());
    // Nor is another one begun.
    let id = crate::parts::fetch_page(url, &Asker::Person);
    assert!(pages(&[id])[0].1.got.is_err() && !there());
}

/// M1: a long PDF comes in in a back tab, three pictures stall in the tab on view, and a link is clicked there: a worker is
/// kept for it, so no picture makes way, and the PDF is asked for once and comes whole.
#[test]
fn a_click_does_not_begin_a_pdf_again() {
    use std::sync::atomic::Ordering::Relaxed;
    let (pdf, page, next) = ("http://a.example/1.pdf", "https://b.example/", "https://c.example/");
    let _net = network(vec![file_at(pdf, long_pdf(9 << 20, b'a')), page_at(page, &gallery("stalls.example", 9)), page_at(next, "<p>c")]);
    crate::spool::disk::WRITE_MS.store(8, Relaxed); // 290 writes
    let mut w = Window::at("https://start.example/", "");
    w.open(page);
    let stalled = std::cell::Cell::new(0);
    w.until(|_| stalled.replace(stalled.get() + asked().iter().filter(|u| u.contains("stalls")).count()) >= crate::parts::HANDS);
    let id = crate::parts::fetch_page(pdf, &Asker::Person);
    w.until(|_| !crate::spool::disk::files().0.is_empty());
    let name = crate::spool::disk::files().0[0].0.clone();
    let was = crate::parts::MADE_WAY.load(Relaxed);
    sent();
    w.open(next);
    assert_eq!((w.page.path.as_str(), crate::parts::MADE_WAY.load(Relaxed) - was), (next, 0));
    assert!(crate::parts::owes(id) && crate::spool::disk::files().0[0].1.len() < 9 << 20, "it still comes in");
    let got = pages(&[id]);
    assert!(matches!(got[0].1.got, Ok((crate::pdf::Got::File(_), _))));
    assert!(crate::spool::disk::files().0[0].0 == name && !sent().iter().any(|s| s.0 == pdf));
}

/// M2: a home that takes no files (the root is a FAT stick) is not called a full disk; there is no file, and none is asked to go.
#[test]
fn a_home_that_takes_no_files_is_said() {
    let url = "http://a.example/1.pdf";
    let _net = network(vec![file_at(url, long_pdf(5 << 20, b'a'))]);
    crate::spool::disk::REFUSES.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut w = Window::at("http://start.example/", "");
    w.load(url);
    let text = w.page.doc.text_content(html_core::Document::ROOT);
    assert!(text.contains("Aether is not allowed to write there.") && !text.contains("full"), "{text}");
    assert!(!crate::spool::waits());
}

/// M3: the disk takes half a second to let a file go: the window does not wait for it, and the file goes. If the program ends first, before
/// a worker came to it or while one is at it, it goes with the program.
#[test]
fn a_closed_pdf_does_not_hold_the_window() {
    let url = "http://a.example/1.pdf";
    let _net = network(vec![file_at(url, long_pdf(5 << 20, b'a'))]);
    let there = || !crate::spool::disk::files().0.is_empty();
    let slow = |ms| crate::spool::disk::UNLINK_MS.store(ms, std::sync::atomic::Ordering::Relaxed);
    let mut w = Window::at("http://start.example/", "");
    let mut closed = |slowly: bool| {
        slow(0);
        w.load(url);
        assert!(w.page.pdf.is_some() && there(), "{}", w.page.doc.text_content(html_core::Document::ROOT));
        slow(500);
        let t0 = Instant::now();
        crate::chrome::close_tab(&mut w.app, &mut w.page, &mut w.fonts);
        w.frame();
        assert!(t0.elapsed() < Duration::from_millis(250) && w.page.pdf.is_none() && there(), "{:?}", t0.elapsed());
        if slowly {
            w.until(|_| !there());
        }
    };
    closed(true);
    closed(false); // a worker is at it, or is about to be
    crate::spool::remove_all();
    assert!(!there());
    crate::spool::reset();
    slow(0);
    let id = crate::parts::fetch_page(url, &Asker::Person);
    drop(pages(&[id]));
    assert!(there() && crate::spool::waits(), "no worker came yet");
    crate::spool::remove_all();
    assert!(!there());
}

/// M4: two PDFs that say 300 MB each: the second is told that there is no room, and the first goes on. What the server said is given back
/// when the PDF is there. Of two that do not say, the one that comes to the limit ends, and not the other.
#[test]
fn the_second_of_two_big_pdfs_is_told() {
    let urls = ["http://huge.example/1.pdf", "http://huge.example/2.pdf"];
    let _net = network(urls.iter().map(|u| file_at(u, long_pdf(5 << 20, b'a'))).collect());
    crate::spool::disk::WRITE_MS.store(4, std::sync::atomic::Ordering::Relaxed);
    let first = crate::parts::fetch_page(urls[0], &Asker::Person);
    crate::parts::tend();
    while crate::spool::disk::files().0.is_empty() {
        std::thread::sleep(Duration::from_millis(1));
    }
    let second = crate::parts::fetch_page(urls[1], &Asker::Person);
    let got = pages(&[first, second]);
    let of = |id| &got.iter().find(|g| g.0 == id).unwrap().1;
    assert!(matches!(of(first).got, Ok((crate::pdf::Got::File(_), _))));
    assert_eq!(of(second).lost, Some("net-no-room"));
    let mb = |n: u64| n << 20;
    let (a, one) = crate::spool::Own::new(mb(300)).ok().unwrap();
    one.close(&a, true);
    let ((a, one), (b, two)) = (crate::spool::Own::new(0).ok().unwrap(), crate::spool::Own::new(0).ok().unwrap());
    assert!(one.room(&a, mb(300)) && two.room(&b, mb(200)) && !two.room(&b, mb(210)) && one.room(&a, mb(305)));
    two.close(&b, true);
    assert!(one.room(&a, mb(500)));
}

/// L33: a page of the web that names a file, by a picture, an image input, its icon and a link: nothing is queued for it, no file is read
/// and the page stays. The same names on a page of the volume are the volume's, and the person opens a file from either.
#[test]
fn a_page_of_the_web_reaches_no_file() {
    let html = "<link rel=icon href=file:///home/u/i.png><img src=file:///home/u/a.png><img src=' FI\tLE:/home/u/b.png'><input type=image src=file:///home/u/c.png><a href=file:///home/u/d.html>x</a>";
    let page = "https://a.example/";
    let _net = network(vec![page_at(page, html)]);
    let mut w = Window::at("https://start.example/", "");
    w.load(page);
    assert_eq!((w.pictures(), w.icon()), ((0, 3), false));
    assert_eq!(asked(), [page]);
    let of = |path: &str| {
        let p = crate::Page::open(html, String::from(path), 300, 200);
        let failed = crate::parts::begin(&p, true).len();
        let queued = crate::parts::queued(p.id);
        crate::parts::forget(p.id);
        (failed, queued)
    };
    assert_eq!(of(page), (3, vec![]));
    assert_eq!(of("/home/u/p.html"), (0, ["a", "b", "c", "i"].map(|k| alloc::format!("/home/u/{k}.png")).to_vec()));
    let link = w.page.links[0];
    let href = crate::ui::href(w.page.doc, link);
    crate::follow_link(&mut w.app, &mut w.page, &mut w.fonts, &href, b"click");
    assert!(w.app.going.is_none() && w.page.path == page);
    assert!(!crate::leads_to(&w.page, link, "/home/u/d.html"));
    crate::open_given(&mut w.app, &mut w.page, &mut w.fonts, &href, b"omnibox");
    assert_eq!(w.page.path, "/home/u/d.html");
}

/// M1: the pages of tabs in the back look up one name at a time too, so that two names nobody answers for do not hold up a click.
#[test]
fn tabs_in_the_back_look_up_one_name_at_a_time() {
    let urls: Vec<String> = (0..4).map(|k| alloc::format!("https://h{k}.example/")).collect();
    let _net = network(urls.iter().map(|u| page_at(u, "<p>x")).collect());
    let ids: Vec<u64> = urls.iter().map(|u| crate::parts::fetch_page(u, &Asker::Person)).collect();
    assert!(pages(&ids).iter().all(|p| p.1.got.is_ok()));
    assert_eq!(crate::net::stand::looked(), 1);
}

/// A program has two lookups at a time (SR10746): the pictures of a page have one of them, so that the other is a page's.
#[test]
fn pictures_look_up_one_name_at_a_time() {
    let page = "https://a.example/";
    let hosts: Vec<String> = (0..6).map(|k| alloc::format!("https://h{k}.example/p.png")).collect();
    let html: String = hosts.iter().map(|h| alloc::format!("<img src={h}>")).collect();
    let mut answers: Vec<Answer> = hosts.iter().map(|h| picture(h)).collect();
    answers.push(page_at(page, &html));
    let _net = network(answers);
    let mut w = Window::at("https://start.example/", "");
    w.load(page);
    assert_eq!(w.pictures(), (6, 0));
    assert_eq!(crate::net::stand::looked(), 1);
}
