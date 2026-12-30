//! CHARTER: Kernel — kernel-by-ruling (R82's exception, 2026-12-15: the fixtures of the desktop program's capability; `tests wmcap`, `tests elessar`)
//!
//! `tests wmcap` (S2, x86 `wc`): the pin judged on bytes, and a program that is not the holder. BIG.ELF's `shell` verb asks
//! for the powers; the spawn door's refusal is read from its own count, because -EACCES is also what an absent file answers.
//! On aarch64 the same asks are bits b20..b22 of the window-verb fixture.
//!
//! `tests postbox` (S3, both arches): the journal's bound. In a 64-entry journal one noisy app keeps its quarter, 16; the
//! other app's posts all stay; what the noisy app loses first is its own oldest READ post, then its own oldest.
//!
//! `tests elessar` (S8, both arches, a `login` build): the REAL program over the real posts, layers, presses, bell, bezel and
//! hang watch, the notification rules and the refusals (a locked glass, a post's action with no press). With no session open for it (the x86 lane waits at the login screen; QEMU raspi4b's loop has no users service, so
//! no stage is ever published there) the fixture opens the program's session itself and ends it after. That road is in
//! this function only, and the function exists under `witness` only: a shipping kernel has no such code. Not covered here: pixels behind translucent edges, a Log Out (`[elessar] exit cause=logout`
//! is `tests elessar-login`'s), metal.
//!
//! `tests elessar-login` (x86, `loginst`), two accounts. `slow`: a right password given up on, then another person's wrong one:
//! nobody is signed in. `inflight`: Log Out while an unlock, then a password change, is on the worker: the login screen stays
//! up and the password is the old one. Then one person signs in, the program starts, three cards and an unshown post are on their way, a dialog
//! is up, a screenshot is being written, Log Out; nothing of it is left (no layer, no holder, no post, no dialog), the
//! screenshot's post is still theirs (`shot`), and the other person's session shows none of it (`kept`: one post is filed as if
//! it had crossed). `stored`: a post's own "Open" reads as whoever is logged in, and as nobody when nobody is.
//! `dialogs`: of three alerts Log Out finds unanswered, the machine's comes back for the next person, the leaver's own waits
//! for them, and the one that says itself again is gone.

/// The fixtures that start a program wait for `/apps`: on a lane with a card in the reader the root pass settles on "none"
/// before the stick is there. Then for `tests pathauth`, whose own sessions would end the one these run in.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
pub fn apps_wait() {
    let t0 = crate::arch::ms();
    while crate::shell::vfs_mount_table().stat("/apps").is_err() && crate::arch::ms().saturating_sub(t0) < 60_000 {
        crate::arch::sched::sleep_ms(500);
    }
    #[cfg(feature = "tests-at-boot")] // the other images have no `tests pathauth`
    while crate::fs::pathwit::on_its_task() && crate::arch::ms().saturating_sub(t0) < 180_000 {
        crate::arch::sched::sleep_ms(500);
    }
}

#[cfg(all(target_arch = "x86_64", feature = "witness"))]
pub fn wmcap_selftest() {
    use crate::video::wmcap;
    apps_wait();
    let mt = crate::shell::vfs_mount_table();
    let full = crate::shell::vfs_path("/apps/BIG.ELF");
    let bytes = mt.stat(&full).ok().and_then(|s| mt.read(&full, 0, s.size as usize).ok().filter(|b| b.len() as u64 == s.size));
    let Some(bytes) = bytes else {
        serial_println!(":: WMCAP: reason=no-big-bin -> FAIL ::");
        return;
    };
    // The pin: a one-row table for these bytes takes them, refuses them with one bit moved, and no table refuses as unpinned.
    let row = {
        use core::fmt::Write;
        let mut s = alloc::string::String::from("elessar ");
        for b in crypto_core::sha2::sha256(&bytes) {
            let _ = write!(s, "{:02x}", b);
        }
        s
    };
    let word = |r: Result<[u8; 32], (&'static str, [u8; 32])>| r.map_or_else(|e| e.0, |_| "ok");
    let same = word(wmcap::judge_with(Some(&row), &bytes));
    let none = word(wmcap::judge_with(None, &bytes));
    let mut flipped = bytes.clone();
    let mid = flipped.len() / 2;
    flipped[mid] ^= 1;
    let flip = word(wmcap::judge_with(Some(&row), &flipped));
    drop(flipped);
    // The non-holder.
    let refused0 = wmcap::spawns_refused();
    let bits = crate::arch::syscall::run_to_exit(&bytes, &["/apps/BIG.ELF", "shell"], 10_000);
    let door = wmcap::spawns_refused().wrapping_sub(refused0);
    let b = bits.unwrap_or(0);
    let on = |m: i32| b & m == m;
    let pass = same == "ok" && flip == "pin-mismatch" && none == "unpinned" && bits == Some(0x3F) && door == 1;
    serial_println!(
        ":: WMCAP: pin={} flip={} nopin={} others={} spawn={} door={} verb30={} control={} bits={:#x} -> {} ::",
        same, flip, none,
        if on(0x07) { "eacces" } else { "fail" },
        if on(0x08) { "eacces" } else { "fail" },
        door,
        if on(0x10) { "einval" } else { "fail" },
        if on(0x20) { "ok" } else { "fail" },
        b,
        if pass { "PASS" } else { "FAIL" }
    );
}

#[cfg(feature = "witness")]
pub fn postbox_selftest() {
    use crate::video::notify as pb;
    let (inq, live) = (pb::fixture_hold(), pb::journal_hold(64));
    let mut posted = pb::post_full(b"pbquiet", b"Quiet", b"one", b"", pb::ACT_NONE, b"") & pb::post_full(b"pbquiet", b"Quiet", b"two", b"", pb::ACT_NONE, b"");
    let file = |read_at: Option<usize>| {
        let mut j = pb::journal();
        for n in pb::fixture_take() {
            j.file(n, 1);
        }
        if let Some(n) = read_at.and_then(|k| j.v.get_mut(k)) {
            n.read = true;
        }
    };
    file(None);
    let mut noisy = |k: u8| {
        posted &= pb::post_full(b"pbnoisy", b"Noisy", &[b'0' + k / 10, b'0' + k % 10], b"", pb::ACT_NONE, b"");
    };
    (0..16).for_each(|k| {
        noisy(k);
        file(None);
    });
    file(Some(2 + 5)); // the noisy app's sixth post was read
    noisy(16);
    file(None);
    let has = |l: &[u8]| pb::journal().v.iter().any(|n| n.app() == b"pbnoisy" && n.line() == l);
    let read_first = !has(b"05") && has(b"00");
    noisy(17);
    file(None);
    let then_oldest = !has(b"00") && has(b"01") && has(b"17");
    let count = |a: &[u8]| pb::journal().v.iter().filter(|n| n.app() == a).count();
    let (loud, quiet) = (count(b"pbnoisy"), count(b"pbquiet"));
    // An app named by its title's own words, and the queue's own bound.
    let named = pb::post(b"nobody knows this title", b"line\nsecond") && pb::fixture_take().first().is_some_and(|n| n.app() == b"system" && n.line() == b"line");
    // A button's answer goes to the program that asked; one that has its slot since is told nothing.
    let head = crate::video::dialog::headless(true);
    let asks = pb::post_program(0x4242, b"Asks", b"line", Some((b"Undo", 7, 0)));
    let answer = pb::fixture_take().pop().is_some_and(|mut n| {
        let live = pb::run_action(&n);
        pb::fixture_other_tenant(&mut n);
        asks && live == "answered" && pb::run_action(&n).starts_with("answer-none")
    });
    crate::video::dialog::headless(head);
    let d0 = pb::dropped();
    let held = (0..pb::IQ + 1).filter(|_| pb::post(b"q", b"q")).count();
    let queue = held == pb::IQ && pb::dropped() == d0 + 1;
    // Running programs: one posts a few at once, all of them together leave the kernel its places, and none is "system".
    pb::fixture_drain();
    let burst = (0..12).filter(|_| pb::post_program(0x4243, b"System", b"q", None)).count();
    let own = pb::fixture_take().iter().all(|n| n.app() == b"program");
    let rate = burst == pb::BURST as usize && own;
    let crowd = (0..12u64).filter(|k| pb::post_program(0x4250 + k, b"Loud", b"q", None)).count();
    let kernel = (0..pb::IQ).filter(|_| pb::post_full(b"system", b"Disk full", b"q", b"", pb::ACT_NONE, b"")).count();
    let reserve = crowd == pb::IQ_PROGRAMS && kernel == pb::IQ - pb::IQ_PROGRAMS;
    pb::fixture_drain();
    pb::journal_restore(live);
    pb::fixture_hold_restore(inq);
    let w = |b: bool| if b { "ok" } else { "fail" };
    let pass = posted && loud == 16 && quiet == 2 && read_first && then_oldest && named && answer && queue && rate && reserve;
    serial_println!(
        ":: POSTBOX: noisy={} quiet={} read_first={} then_oldest={} named={} answer={} queue={} rate={} reserve={} -> {} ::",
        loud, quiet, w(read_first), w(then_oldest), w(named), w(answer), w(queue), w(rate), w(reserve), if pass { "PASS" } else { "FAIL" }
    );
}

#[cfg(all(feature = "witness", feature = "login"))]
pub fn elessar_selftest() {
    use crate::video::{notify as pb, wm::layers, deskprog, bezel, wmcap};
    use notice_core::lay;
    let ms = crate::arch::ms;
    // The program's own service runs here too: on a boot lane this may be the very pass that drives it.
    let until = |bound: u64, f: &mut dyn FnMut() -> bool| -> bool {
        let t0 = ms();
        while !f() {
            if ms().saturating_sub(t0) > bound {
                return false;
            }
            deskprog::service();
            #[cfg(target_arch = "x86_64")]
            crate::arch::sched::sleep_ms(5);
            #[cfg(target_arch = "aarch64")]
            crate::arch::sched::yield_now(); // the Pi's loop is cooperative: the program runs in this yield
        }
        true
    };
    let owner = || wmcap::holder().unwrap_or(0);
    let up = || layers::boxes(owner()).1;
    let say = |leg: &str, ok: bool| serial_println!("[elessar] test leg={} ok={}", leg, ok as u8);
    #[cfg(target_arch = "x86_64")]
    apps_wait();
    // Held before the program starts: it shows what the boot has posted so far, and the legs count cards.
    pb::strays(true);
    let live = pb::journal_hold(64);
    let mine = !deskprog::session_open();
    if mine {
        deskprog::begin();
    }
    let holder = until(60_000, &mut || wmcap::ready() && deskprog::life().0);
    say("holder", holder);
    // What the program may not do now: read marks, a post's action and input rects while the glass is locked, and an action
    // nobody pressed for.
    let asks = [(una_abi::SHELL_OP_LAYER_INPUT, 0), (una_abi::SHELL_OP_POST_READ, notice_core::wire::HOW_CLEAR), (una_abi::SHELL_OP_POST_ACT, 0)];
    deskprog::TEST_LOCK.store(true, core::sync::atomic::Ordering::Release);
    let locked = asks.iter().all(|&(op, a)| deskprog::ask(op, 0, a, 0) == una_abi::EACCES);
    deskprog::TEST_LOCK.store(false, core::sync::atomic::Ordering::Release);
    layers::press_forget();
    let nopress = deskprog::ask(una_abi::SHELL_OP_POST_ACT, 1, 0, 0) == una_abi::EACCES;
    say("locked", locked && nopress);
    // Who else may ask (BIG.ELF, x86; on aarch64 bits b20..b22 of the window-verb fixture ask the same), and the pin.
    let (mut pin, mut flip) = ("fail", "minted");
    let (mut others, mut spawn, mut verb) = ("n/a", "n/a", "n/a");
    if let Ok((_held, mut b)) = deskprog::image() {
        pin = wmcap::judge(&b).map_or_else(|e| e.0, |_| "ok");
        let mid = b.len() / 2;
        b[mid] ^= 1;
        flip = match wmcap::judge(&b) { Err(("pin-mismatch", _)) => "refused", Err((why, _)) => why, Ok(_) => "minted" };
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mt = crate::shell::vfs_mount_table();
        let full = crate::shell::vfs_path("/apps/BIG.ELF");
        let b = mt.stat(&full).ok().and_then(|s| mt.read(&full, 0, s.size as usize).ok());
        let bits = b.and_then(|b| crate::arch::syscall::run_to_exit(&b, &["/apps/BIG.ELF", "shell"], 10_000)).unwrap_or(0);
        let w = |m: i32, t: &'static str| if bits & m == m { t } else { "fail" };
        (others, spawn, verb) = (w(0x07, "eacces"), w(0x08, "eacces"), w(0x10, "einval"));
    }
    let asked = !cfg!(target_arch = "x86_64") || (others, spawn, verb) == ("eacces", "eacces", "einval");
    say("refusals", asked && pin == "ok" && flip == "refused");

    // Four posts: three cards, one waiting; a press on the oldest card's button runs its action and lets the fourth in.
    let _ = deskprog::event(una_abi::SHELL_EV_RESYNC, &[]);
    let _ = until(8_000, &mut || pb::unread() == 0 && up() == 0);
    let app = b"elfixture";
    let mark = |n: usize| move |f: fn(&pb::Note) -> bool| pb::journal().v.iter().filter(|p| f(p)).count() == n;
    layers::restack_take();
    #[cfg(target_arch = "x86_64")]
    let flick0 = crate::video::screen::overlay_flicker_frames();
    let mut posts = 0;
    for (t, act) in [(b"One", pb::ACT_ANSWER), (b"Two", pb::ACT_NONE), (b"Thr", pb::ACT_NONE), (b"Fou", pb::ACT_NONE)] {
        posts += pb::post_full(app, t, b"A line of the desktop program's test", if act == pb::ACT_NONE { &b""[..] } else { b"Open" }, act, b"") as usize;
        let _ = until(500, &mut || pb::queued() == 0);
    }
    let stack = until(5_000, &mut || up() == 3 && mark(3)(|p| p.shown) && pb::unread() == 4);
    let (shown, waited) = (up(), posts - pb::journal().v.iter().filter(|p| p.shown).count().min(posts));
    say("stack", stack);
    let (mut read, mut wrong) = (0, 0);
    for _ in 0..8 {
        crate::video::wm::composite();
        let (r, w) = layers::readback(owner());
        (read, wrong) = (read + r, wrong + w);
        let _ = until(25, &mut || false);
    }
    say("readback", read > 0 && wrong == 0);
    // Every card has its words: ink where the title ("One" at least) and the line go.
    let scale = |v: usize| v * pb::display().scale_x100 as usize / 100;
    let ink = |at: (usize, usize)| layers::ink(owner(), (scale(at.0), scale(at.1), scale(24), scale(16)));
    let words = ink(lay::TITLE_AT).min(ink(lay::LINE_AT));
    say("words", words >= 20);
    // The person's press, as the router hands it over (the button's middle, on the lowest card).
    let (b, n) = layers::boxes(owner());
    let low = b[..n].iter().max_by_key(|b| b.1).copied().unwrap_or_default();
    let (x, y) = (low.0 + scale(lay::BUTTON.0 + lay::BUTTON.2 / 2), low.1 + scale(lay::BUTTON.1 + lay::BUTTON.3 / 2));
    let pressed = layers::press(1, x as i32, y as i32);
    layers::pointer_stale();
    let fourth = until(3_000, &mut || mark(4)(|p| p.shown) && pb::unread() == 3 && mark(1)(|p| p.read));
    // The finger comes up after the card has gone, as a person's does; the press beside the Center (below) must still count.
    let pressed = pressed && layers::grabbed(0, x as i32, y as i32);
    say("press", pressed && fourth);
    let gone = until(15_000, &mut || up() == 0);
    let restack = layers::restack_take();
    #[cfg(target_arch = "x86_64")]
    let flicker = crate::video::screen::overlay_flicker_frames().wrapping_sub(flick0);
    #[cfg(not(target_arch = "x86_64"))]
    let flicker = 0;
    // The bell: the Center opens, what it lists is read, and it goes.
    pb::request_center(true);
    let opened = until(3_000, &mut || pb::center_open() && up() == 1 && pb::unread() == 0);
    pb::request_center(false);
    let closed = until(3_000, &mut || !pb::center_open() && up() == 0);
    // A press beside it closes it and goes nowhere else.
    pb::request_center(true);
    let beside = until(3_000, &mut || pb::center_open() && up() == 1) && layers::press(1, 40, 300) && until(3_000, &mut || !pb::center_open() && up() == 0) && layers::grabbed(0, 40, 300)
        && !layers::press(1, 40, 300);
    let closed = closed && beside;
    let badge = stack && fourth && opened && closed;
    say("center", opened && closed);

    // A program that asks but takes nothing is ended; what was posted meanwhile is listed, never shown as a card.
    let (_, n0, h0) = deskprog::life();
    let t0 = ms();
    let _ = deskprog::event(una_abi::SHELL_EV_SESSION, &[0xFF]);
    let _ = pb::post_full(app, b"Gap", b"posted while it hung", b"", pb::ACT_NONE, b"") && pb::post_full(app, b"Gap", b"and another", b"", pb::ACT_NONE, b"");
    let ended = until(6_000, &mut || deskprog::life().2 == h0 + 1);
    let hang_ms = ms().saturating_sub(t0);
    let again = until(20_000, &mut || wmcap::ready() && deskprog::life() == (true, n0 + 1, h0 + 1));
    let hang = ended && again && (2_000..4_000).contains(&hang_ms);
    say("hang", hang);
    let listed = until(3_000, &mut || pb::unread() == 2);
    let cards = until(500, &mut || up() != 0);
    let gap = listed && !cards && mark(0)(|p| p.shown && !p.read);
    say("gap", gap);

    // One key's level: one bezel, gone after its time. One dialog: one tone asked for.
    bezel::arm(bezel::K_BRIGHT);
    bezel::service();
    let one = until(2_000, &mut || up() == 1);
    let t0 = ms();
    let bezel = one && until(4_000, &mut || up() == 0) && ms().saturating_sub(t0) >= 1_000;
    say("bezel", bezel);
    let tones0 = pb::tones();
    pb::alert();
    let alert = until(2_000, &mut || pb::tones() == tones0 + 1);
    say("alert", alert);

    // The rules, on the road Settings takes: a choice handed to the program (none is stored). One poster per rule.
    let _ = until(2_000, &mut || up() == 0);
    use notice_core::rules::{choice, KEY_DND};
    use prefs_core::PrefValue as V;
    let set = |k: &str, v: V| deskprog::event(notice_core::wire::EV_CHOICE, &choice(k, &v));
    let post = |a: &[u8]| pb::post_full(a, b"Rule", b"a rule's post", b"", pb::ACT_NONE, b"");
    let has = |a: &[u8]| pb::journal().v.iter().any(|p| p.app() == a);
    let chosen = set("notify.eloff.allow", V::Bool(false)) & set("notify.elctr.style", V::Str("center".into())) & set("notify.elmute.sound", V::Bool(false));
    let taken = until(2_000, &mut || crate::video::notifypane::table().is_some_and(|t| t.of(b"elmute").sound == false && t.of(b"elctr").center && !t.of(b"eloff").allow));
    let t0 = pb::tones();
    let u0 = pb::unread();
    let off = post(b"eloff") && until(2_000, &mut || pb::queued() == 0 && !has(b"eloff"));
    let ctr = post(b"elctr") && until(2_000, &mut || pb::unread() == u0 + 1) && !until(400, &mut || up() != 0) && pb::tones() == t0 + 1;
    let mute = post(b"elmute") && until(2_000, &mut || up() == 1) && pb::tones() == t0 + 1;
    // The pointer over that card holds it past its time; once the pointer has left it has the rest of its time.
    let (b, _) = layers::boxes(owner());
    let (cx, cy) = ((b[0].0 + b[0].2 / 2) as i32, (b[0].1 + b[0].3 / 2) as i32);
    let hover = mute && !until(6_500, &mut || {
        layers::pointer(cx, cy);
        up() == 0
    });
    layers::pointer_stale();
    layers::pointer(0, 0);
    let hover = hover && until(8_000, &mut || up() == 0);
    layers::pointer_stale();
    let dnd = set(KEY_DND, V::Bool(true)) && until(2_000, &mut || crate::video::notifypane::dnd()) && post(b"eldnd")
        && until(2_000, &mut || pb::unread() == u0 + 3) && !until(400, &mut || up() != 0) && pb::tones() == t0 + 1;
    let _ = set(KEY_DND, V::Bool(false));
    let _ = until(2_000, &mut || !crate::video::notifypane::dnd());
    let rules = chosen && taken && off && ctr && mute && dnd;
    say("rules", rules);
    say("hover", hover);
    // Settings' own press with a disk that takes nothing: the choice is in use and the person is told.
    let head = crate::video::dialog::headless(true);
    let others_up = crate::video::dialog::aside(None);
    let said0 = crate::video::notifypane::said();
    crate::video::notifypane::FAIL_NEXT.store(true, core::sync::atomic::Ordering::Release);
    crate::video::notifypane::choose("notify.elsave.allow", V::Bool(false));
    crate::video::notifypane::service();
    let unsaved = until(2_000, &mut || crate::video::notifypane::said() == said0 + 1 && crate::video::dialog::pending(b"Choice not saved"))
        && post(b"elsave") && until(2_000, &mut || pb::queued() == 0 && !has(b"elsave"));
    let _ = crate::video::dialog::aside(Some(others_up));
    crate::video::dialog::headless(head);
    say("unsaved", unsaved);
    let legs = locked && nopress && rules && hover && unsaved;

    pb::journal_restore(live);
    pb::strays(false);
    if mine {
        deskprog::end("fixture");
    } else {
        let _ = deskprog::event(una_abi::SHELL_EV_RESYNC, &[]);
    }
    let over = !mine || wmcap::holder().is_none();
    let w = |b: bool| if b { "ok" } else { "fail" };
    let pass = holder && pin == "ok" && asked && flip == "refused" && posts == 4 && shown == 3 && waited == 1 && badge && gone && read > 0 && wrong == 0 && words >= 20
        && flicker == 0 && restack <= 1 && hang && gap && bezel && alert && legs && over;
    serial_println!(
        ":: ELESSAR: holder={} pin={} others={} spawn={} verb30={} flip={} posts={} shown={} waited={} badge={} flicker={} restack={} hang={} gap={} bezel={} alert={} locked={} nopress={} rules={} hover={} unsaved={} -> {} :: hang_ms={} readback={} wrong={} words={} gone={} end={}",
        holder as u8, pin, others, spawn, verb, flip, posts, shown, waited, w(badge), flicker, restack, w(hang), w(gap), w(bezel), w(alert), w(locked), w(nopress), w(rules), w(hover), w(unsaved),
        if pass { "PASS" } else { "FAIL" }, hang_ms, read, wrong, words, w(gone), w(over)
    );
}

/// `tests elessar-login`: see the head of this file. It leaves the second session open.
#[cfg(all(feature = "witness", feature = "loginst", not(feature = "facet"), target_arch = "x86_64"))]
pub fn login_selftest() {
    serial_println!(":: ELESSAR-LOGIN: -> SKIP reason=no-facet ::");
}

/// `tests elessar-login`: see the head of this file. It leaves the second session open.
#[cfg(all(feature = "witness", feature = "loginst", feature = "facet", target_arch = "x86_64"))]
pub fn login_selftest() {
    use crate::video::{crystal::login, notify as pb, wm::layers, deskprog, bezel, wmcap};
    use crate::video::{dialog, facet, prtscr};
    // The first session is another person's; the second is the lane's own account's, and stays open.
    const A: (&[u8], &[u8]) = (b"elother", b"elother-pw");
    const B: (&[u8], &[u8]) = (b"una", b"correct-horse");
    apps_wait();
    let until = |bound: u64, f: &mut dyn FnMut() -> bool| -> bool {
        let t0 = crate::arch::ms();
        while !f() {
            if crate::arch::ms().saturating_sub(t0) > bound {
                return false;
            }
            crate::video::desktopbuild::service(); // this task may be the one that carries both
            deskprog::service();
            crate::arch::sched::sleep_ms(5);
        }
        true
    };
    let running = || crate::video::desktopbuild::built() && deskprog::session_open() && wmcap::ready() && deskprog::life().0;
    let post = |t: &[u8]| pb::post_full(b"ellogin", t, b"the first session's", b"", pb::ACT_NONE, b"");
    let mine = || pb::journal().v.iter().filter(|p| p.app() == b"ellogin").count();
    // A stored "Open" of `path`, run by its own service pass: why the viewer refused it ("" = it opened).
    let open = |path: &str| {
        *facet::LAST_WHY.lock() = None;
        let _ = pb::post_full(b"elstored", b"Stored", b"an open", b"Open", pb::ACT_OPEN_FILE, path.as_bytes());
        let seq = || pb::journal().v.iter().filter(|p| p.app() == b"elstored").map(|p| p.seq).last();
        let _ = until(5_000, &mut || seq().is_some()) && seq().is_some_and(pb::act) && until(20_000, &mut || {
            facet::service();
            facet::LAST_WHY.lock().is_some()
        });
        facet::LAST_WHY.lock().clone()
    };
    pb::strays(true);
    let _ = crate::fs::users::delete_user(A.0); // a run that did not come to its end
    let made = crate::fs::users::create_user(A.0, A.1).is_ok();
    login::reopen_after_logout();
    let slow = login::late::leg(B.0, B.1, A.0, b"not-theirs");
    let inflight = if made { login::late::logout_leg(A.0, A.1) } else { "no-user" };
    let first = made && login::sign_in(A.0, A.1);
    let start = first && until(90_000, &mut || running());
    let cards = start && [b"One", b"Two", b"Thr", b"Fou"].iter().all(|t| post(&t[..])) && until(5_000, &mut || mine() == 4 && layers::open_rows() == 3);
    // Theirs to read, and no picture: any reason but the permission's.
    // Their home is `/home/elother`, or on a FAT lane on the accounts' own volume.
    let mt = crate::shell::vfs_mount_table();
    let homes = mt.prefixes().into_iter().filter(|p| *p != "/").map(|p| alloc::format!("{}/HOME/elother", p));
    let home = core::iter::once(crate::fs::trash::home_base()).chain(homes).find(|h| mt.stat(h).is_ok()).unwrap_or_default();
    let file = alloc::format!("{}/ELSTORED.PNG", home);
    let put = !home.is_empty() && mt.put_file(&file, b"no picture", crate::fs::vfs::KERNEL_PRINCIPAL).is_ok();
    drop(mt);
    let own = open(&file);
    let who = pb::person();
    // Three alerts and a Log Out: the machine's is for whoever logs in next, the leaver's own for them alone, the card's goes.
    const MACHINE: &[u8] = b"Storage read-only";
    let aside = pathauth_core::FILES_ASIDE.title.as_bytes();
    let card = pathauth_core::CARD_IN_USE.title.as_bytes();
    dialog::fixture_clear();
    let mut asked = who != 0 && dialog::notice(card, b"of the first session");
    dialog::open_now();
    asked &= dialog::notice_kept(who, aside, b"of the first session") && dialog::pending(card);
    dialog::session_end();
    asked &= !dialog::pending(card) && until(5_000, &mut || { dialog::service(); dialog::is_up() && dialog::pending(aside) });
    asked &= dialog::notice_kept(0, MACHINE, b"of the first session") && dialog::is_up();
    prtscr::request();
    let shooting = until(30_000, &mut || prtscr::capturing());
    let late = post(b"Late"); // in the queue as the session closes
    let (epoch, _) = deskprog::epochs();
    login::reopen_after_logout();
    let (rows, posts, waiting) = (layers::open_rows(), mine(), pb::queued());
    let ended = asked && !dialog::is_up() && !dialog::pending(MACHINE) && dialog::kept() == 2;
    let nobody = crate::fs::pathauth::Actor::person().is_err();
    let out = rows == 0 && wmcap::holder().is_none() && posts == 0 && waiting == 0 && !deskprog::session_open() && login::is_open();
    let order = deskprog::epochs().1 == epoch && deskprog::epochs().0 != epoch; // ended while its session was still open
    // The logout ended the capture (QUARRYPRINCIPAL C6): it runs no further, and one that had just finished is the person's who pressed.
    let whose = pb::waiting_for(b"Screenshot saved");
    let shot = shooting && !prtscr::capturing() && whose.is_none_or(|w| w == who) && who != 0;
    pb::fixture_crossed(who, b"ellogin", b"Crossed");
    let second = login::sign_in(B.0, B.1);
    let again = second && until(90_000, &mut || running()) && deskprog::life().1 == 1;
    let machines = until(5_000, &mut || { dialog::service(); dialog::pending(MACHINE) });
    dialog::answer(dialog::Answer::Default);
    dialog::service();
    let dialogs = ended && machines && !dialog::pending(aside) && dialog::kept() == 1;
    dialog::fixture_clear();
    let kept = until(3_000, &mut || mine() != 0 || layers::open_rows() != 0);
    let others = open(&file);
    let denied = |r: &Option<alloc::string::String>| r.as_deref() == Some("vfs-eacces");
    let stored = put && own.is_some() && !denied(&own) && nobody && denied(&others);
    facet::close();
    let w = |b: bool| if b { "ok" } else { "fail" };
    let pass = slow == "ok" && inflight == "ok" && first && start && cards && late && out && order && dialogs && shot && second && again && !kept && stored;
    serial_println!(
        ":: ELESSAR-LOGIN: slow={} inflight={} login={} start={} cards={} logout={} order={} dialogs={} shot={} relogin={} restart={} kept={} stored={} -> {} :: rows={} posts={} waiting={} shot_of={:?}/{} opens={:?}/{:?}",
        slow, inflight, w(first), w(start), w(cards), w(out), w(order), w(dialogs), w(shot), w(second), w(again), kept as u8, w(stored), if pass { "PASS" } else { "FAIL" },
        rows, posts, waiting, whose, who, own, others
    );
    let gone = crate::fs::users::delete_user(A.0).is_ok();
    serial_println!("[elessar] test account elother deleted={}", gone as u8);
    // The dock's fixtures, on a desktop: before a login they have none (`dock::no_desktop`).
    crate::video::dock::dockgone_selftest();
    crate::video::dock::dockrun_selftest();
    pb::strays(false); // after them: a card that opens takes a freed window's number under DOCKRUN's eyes
}
