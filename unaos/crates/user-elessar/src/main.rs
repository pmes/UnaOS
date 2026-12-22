// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SHELLPLAT "Elessar" (LEDGER SR10297) — `APPS/ELESSAR.ELF`, the desktop program: one per session, started by the kernel
// when the session's desktop is built and ended with it. It holds the window-manager capability (SYS_SHELL answers nobody
// else) and draws what the desktop shows around the apps: notification cards, the Notification Center and the
// brightness/volume/transport bezel. The kernel keeps the journal of posts, the input devices, the levels and every ask that
// decides something (docs/dev/blueprint/security.md BP-security-19).
//
// One wait: SYS_INPUT_WAIT returns for a pointer event over a layer, for a kernel event in the mailbox and for op WAKE. The
// program sleeps there whenever nothing on the glass is timed; while a card or the bezel is up it looks every FRAME_MS.
//
// Wire: `[elessar] ready font=<name|none>` once per start.

#![no_std]
#![no_main]

extern crate alloc;

mod draw;
mod glass;
mod text;
mod view;

use alloc::vec::Vec;
use glass::Layer;
use notice_core::lay;
use notice_core::model::{Fx, Item, Shell};
use notice_core::wire::{self, Display, Level};
use prefs_core::notify::{self, Rule};
use prefs_core::PrefValue;
use una_abi::*;
use vein_ring3::bus;
use vein_ring3::sys::{now_ms, sleep_ms, sys, write};
use view::Look;

#[global_allocator]
static HEAP: vein_ring3::heap::Heap = vein_ring3::heap::Heap::sbrk();

/// Nobody but the kernel starts it (a bare launch from the shell holds nothing and leaves at once).
#[used]
#[link_section = ".note.unaos.app"]
static APP_NOTE: AppNote = AppNote::new(APP_FLAG_RESIDENT);

const FRAME_MS: u64 = 16;
const BEZEL_MS: u64 = 1500;

fn shell(op: u64, a: u64, b: u64, c: u64) -> i64 {
    sys(SYS_SHELL, op, a, b, c)
}

fn exit(code: u64) -> ! {
    sys(SYS_EXIT, code, 0, 0, 0);
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    write(b"[elessar] panic\n");
    exit(vein_ring3::heap::exit_status(3))
}

/// The whole journal, oldest first.
fn journal() -> Vec<Item> {
    let mut v: Vec<Item> = Vec::new();
    let mut b = alloc::vec![0u8; 8192];
    loop {
        let after = v.last().map_or(0, |i| i.seq);
        let n = shell(SHELL_OP_POST_LIST, after as u64, b.as_mut_ptr() as u64, b.len() as u64);
        if n <= 0 {
            return v;
        }
        let mut rest = &b[..n as usize];
        while let Some((p, r)) = wire::post_take(rest) {
            v.push(Item::of(&p));
            rest = r;
        }
        if v.last().map_or(0, |i| i.seq) == after {
            return v;
        }
    }
}

/// The picture of post `seq`'s poster, `n` x `n` device px; empty = it has none.
pub fn icon_of(seq: u32, n: usize) -> Vec<u32> {
    let mut v = alloc::vec![0u32; n * n];
    let want = (n * n * 4) as i64;
    let got = shell(SHELL_OP_POST_LIST, seq as u64, v.as_mut_ptr() as u64, wire::POST_ICON | (n as u64) << 32 | want as u64);
    if got == want { v } else { Vec::new() }
}

/// `system.<key>` as Settings stored it; `None` = unset.
fn pref(key: &str) -> Option<PrefValue> {
    let mut b = [0u8; 64];
    let n = bus::ask(BUS_VERB_PREF_GET, alloc::format!("system.{}", key).as_bytes(), &mut b).ok()?;
    PrefValue::from_literal(core::str::from_utf8(&b[..n]).ok()?).ok()
}

/// The poster's rule, read when it posts: what Settings shows is what the next post meets.
fn rule_of(app: &[u8]) -> Rule {
    let mut r = notify::DEFAULT;
    if let Some(app) = core::str::from_utf8(app).ok().filter(|a| prefs_core::valid_segment(a) && !notify::RESERVED.contains(a)) {
        for f in 0..notify::FIELDS.len() {
            if let Some(v) = pref(&notify::key_of(app, f)) {
                notify::apply(&mut r, f, &v);
            }
        }
    }
    r
}

/// Do Not Disturb now: the switch, or its hours.
fn dnd(d: &Display) -> bool {
    let hour = |k: &str| match pref(k) {
        Some(PrefValue::Int(v)) => v.clamp(0, 23) as u32,
        _ => 0,
    };
    pref("notify.dnd") == Some(PrefValue::Bool(true)) || d.local_min != u32::MAX && notify::in_window(d.local_min / 60, hour("notify.dnd_from"), hour("notify.dnd_until"))
}

struct Shown {
    seq: u32,
    /// `None`: there was no memory for it; it still takes its turn.
    layer: Option<Layer>,
    hover: bool,
}

struct Desk {
    look: Look,
    model: Shell,
    /// The cards on the glass, by slot (newest first).
    cards: Vec<Shown>,
    center: Option<Layer>,
    stale: bool,
    bezel: Option<(Option<Layer>, u64)>,
    /// The layer row the pointer is over and where on it (device px).
    at: Option<(u16, usize, usize)>,
    down: bool,
    badge: u64,
}

impl Desk {
    fn new() -> Desk {
        Desk { look: Look::new(), model: Shell::new(false), cards: Vec::new(), center: None, stale: false, bezel: None, at: None, down: false, badge: 0 }
    }

    /// The panel, the scale and the look, as they are now.
    fn display(&mut self) {
        let mut b = [0u8; wire::DISPLAY_LEN];
        if shell(SHELL_OP_DISPLAY_GET, b.as_mut_ptr() as u64, b.len() as u64, 0) == b.len() as i64 {
            if let Some(d) = Display::parse(&b) {
                let at = (self.look.d.center_x, self.look.d.center_y);
                let redraw = self.look.take(d);
                if redraw {
                    self.cards.clear();
                }
                if redraw || at != (d.center_x, d.center_y) {
                    self.center = None;
                    self.stale = true;
                }
            }
        }
    }

    fn tell(&mut self, fx: Vec<Fx>) {
        for f in fx {
            match f {
                Fx::Shown(s) => shell(SHELL_OP_POST_READ, s as u64, wire::HOW_SHOWN, 0),
                Fx::Read(s) => shell(SHELL_OP_POST_READ, s as u64, wire::HOW_READ, 0),
                Fx::Dismiss(s) => shell(SHELL_OP_POST_READ, s as u64, wire::HOW_DISMISS, 0),
                Fx::Clear => shell(SHELL_OP_POST_READ, 0, wire::HOW_CLEAR, 0),
                Fx::Act(s) => shell(SHELL_OP_POST_ACT, s as u64, 0, 0),
                Fx::Tone => shell(SHELL_OP_TONE, 0, 0, 0),
            };
        }
    }

    /// Read the journal and show what is new.
    fn posts(&mut self) {
        self.display();
        let quiet = dnd(&self.look.d);
        let fx = self.model.sync(journal(), rule_of, quiet, now_ms());
        self.tell(fx);
        self.stale = true;
    }

    fn event(&mut self, kind: u8, p: &[u8]) {
        match (kind, p) {
            (SHELL_EV_SESSION, [1, restart, ..]) => {
                self.model = Shell::new(*restart != 0);
                self.posts();
            }
            // The kernel's own test (BP-video-43): stop taking events and keep asking, as a program stuck in a loop would.
            (SHELL_EV_SESSION, [0xFF, ..]) => loop {
                shell(SHELL_OP_WAKE, 0, 0, 0);
                sleep_ms(20);
            },
            (SHELL_EV_POST | SHELL_EV_RESYNC, _) => self.posts(),
            (SHELL_EV_DISPLAY, _) => self.display(),
            (SHELL_EV_BELL, [what, ..]) => {
                let open = match *what {
                    wire::BELL_TOGGLE => !self.model.center,
                    w => w == wire::BELL_OPEN,
                };
                if open != self.model.center {
                    self.display();
                    let fx = if open { self.model.open() } else { self.model.close(now_ms()) };
                    self.tell(fx);
                    self.stale = true;
                }
            }
            (SHELL_EV_ALERT, _) => {
                // A dialog went up: it is its own surface, so only its sound is asked, by the rule of `system`.
                self.display();
                if notify::route(&rule_of(b"system"), true, dnd(&self.look.d)).2 {
                    self.tell(alloc::vec![Fx::Tone]);
                }
            }
            (SHELL_EV_LEVEL, p) => {
                if let Some(v) = Level::parse(p) {
                    self.level(v);
                }
            }
            _ => {}
        }
    }

    fn level(&mut self, v: Level) {
        self.display();
        let d = self.look.d;
        let n = d.px(lay::BEZEL);
        let mut l = self.bezel.take().and_then(|b| b.0).filter(|l| l.w == n);
        if l.is_none() {
            l = Layer::open(n, n, (d.panel_w as usize).saturating_sub(n) / 2, (d.panel_h as usize).saturating_sub(n + d.px(lay::BEZEL_LIFT)));
        }
        if let Some(l) = l.as_mut() {
            self.look.bezel(l, v);
            l.present();
        }
        self.bezel = Some((l, now_ms() + BEZEL_MS));
    }

    fn input(&mut self, ev: u64) {
        match input_ev_type(ev) {
            INPUT_EV_LAYER_PTR => {
                let (row, x, y) = input_ev_layer_ptr(ev);
                self.at = (x >= 0 && y >= 0).then_some((row, x as usize, y as usize));
            }
            INPUT_EV_BUTTON => {
                let down = input_ev_payload(ev) & 1 != 0;
                if down && !self.down {
                    self.press();
                }
                self.down = down;
            }
            _ => {}
        }
    }

    /// The point on layer `l`, in logical px.
    fn on(&self, l: &Option<Layer>) -> Option<(usize, usize)> {
        let (row, x, y) = self.at?;
        let k = self.look.d.scale_x100.max(100) as usize;
        l.as_ref().filter(|l| l.row == row).map(|_| (x * 100 / k, y * 100 / k))
    }

    fn press(&mut self) {
        let now = now_ms();
        let fx = if let Some((x, y)) = self.on(&self.center) {
            self.stale = true;
            self.model.press_center(x, y, now)
        } else if let Some((seq, (x, y))) = self.cards.iter().find_map(|c| Some((c.seq, self.on(&c.layer)?))) {
            self.model.press_card(seq, x, y, now)
        } else {
            return;
        };
        self.tell(fx);
    }

    fn slot(&self, i: usize) -> (usize, usize) {
        let d = &self.look.d;
        let (w, h) = (d.px(lay::CARD.0), d.px(lay::CARD.1));
        ((d.panel_w as usize).saturating_sub(w + d.px(lay::EDGE)), d.work_top as usize + d.px(lay::GAP) + i * (h + d.px(lay::GAP)))
    }

    /// Make the glass say what the model says.
    fn show(&mut self) {
        let now = now_ms();
        let hover = self.cards.iter().find(|c| self.on(&c.layer).is_some()).map(|c| c.seq);
        let fx = self.model.tick(now, hover);
        self.tell(fx);
        if self.bezel.as_ref().is_some_and(|b| now >= b.1) {
            self.bezel = None;
        }
        // Cards: those gone close, those staying move in one step, a new one opens on top.
        let was: Vec<u32> = self.cards.iter().map(|c| c.seq).collect();
        let want: Vec<u32> = self.model.cards.iter().map(|c| c.item.seq).collect();
        if was != want {
            self.cards.retain(|c| want.contains(&c.seq));
            // The row under the pointer may have gone: the next layer to take its number is not under it until the kernel says so.
            let up = |l: &Option<Layer>, row| l.as_ref().is_some_and(|l| l.row == row);
            if self.at.is_some_and(|(row, ..)| !up(&self.center, row) && !self.cards.iter().any(|c| up(&c.layer, row))) {
                self.at = None;
            }
            let mut old = core::mem::take(&mut self.cards);
            let mut moves: Vec<usize> = Vec::new();
            for (i, seq) in want.iter().enumerate() {
                let kept = old.iter().position(|c| c.seq == *seq).map(|k| old.remove(k));
                if kept.is_some() && was.get(i) != Some(seq) {
                    moves.push(i);
                }
                self.cards.push(kept.unwrap_or(Shown { seq: 0, layer: None, hover: false }));
            }
            let n = moves.len();
            for (k, i) in moves.into_iter().enumerate() {
                let (x, y) = self.slot(i);
                if let Some(l) = &self.cards[i].layer {
                    l.place(x, y, k + 1 < n);
                }
            }
            for i in 0..self.cards.len() {
                if self.cards[i].seq == 0 {
                    let (x, y) = self.slot(i);
                    let d = &self.look.d;
                    let mut layer = Layer::open(d.px(lay::CARD.0), d.px(lay::CARD.1), x, y);
                    if let Some(l) = layer.as_mut() {
                        self.look.card(l, &self.model.cards[i].item, false);
                        l.take_input();
                        l.present();
                    }
                    self.cards[i] = Shown { seq: want[i], layer, hover: false };
                }
            }
        }
        for (c, m) in self.cards.iter_mut().zip(&self.model.cards) {
            let hot = hover == Some(c.seq);
            if c.hover != hot {
                c.hover = hot;
                if let Some(l) = c.layer.as_mut() {
                    self.look.card(l, &m.item, hot);
                    l.present();
                }
            }
        }
        if core::mem::take(&mut self.stale) {
            if self.model.center {
                let fx = self.model.see();
                self.tell(fx);
                let d = &self.look.d;
                let fresh = self.center.is_none();
                if fresh {
                    self.center = Layer::open(d.px(lay::CENTER.0), d.px(lay::CENTER.1), d.center_x as usize, d.center_y as usize);
                }
                if let Some(l) = self.center.as_mut() {
                    self.look.center(l, &self.model, now);
                    if fresh {
                        l.take_input();
                    }
                    l.present();
                }
            }
        }
        if !self.model.center {
            self.center = None;
        }
        let badge = (self.model.unread() as u64) << 1 | self.model.center as u64;
        if badge != self.badge {
            self.badge = badge;
            shell(SHELL_OP_BADGE, badge >> 1, badge & 1, 0);
        }
    }

    fn busy(&self) -> bool {
        !self.model.idle() || self.bezel.is_some()
    }
}

#[no_mangle]
#[link_section = ".text.entry"]
pub extern "C" fn _start() -> ! {
    if shell(SHELL_OP_WAKE, 0, 0, 0) != 0 {
        write(b"elessar: the desktop starts this program\n");
        exit(1);
    }
    let mut d = Desk::new();
    d.display();
    let font = d.look.text.as_ref().map_or("none", |t| t.name);
    write(alloc::format!("[elessar] ready font={}\n", font).as_bytes());
    shell(SHELL_OP_READY, 0, 0, 0);
    let mut rx = alloc::vec![0u8; BUS_FRAME_MAX];
    loop {
        loop {
            let ev = sys(SYS_INPUT_POLL, 0, 0, 0, 0);
            if ev < 0 {
                break;
            }
            d.input(ev as u64);
        }
        loop {
            let n = mbox_recv(&mut rx, MRECV_NOWAIT, bus::keep(), sys);
            if n < BUS_HDR_LEN as i64 {
                break;
            }
            let f = &rx[..n as usize];
            if f[..4] == BUS_MAGIC && f[6] == BUS_VERB_SHELL_EVENT {
                if let Some((kind, _, p)) = wire::event_parse(&f[BUS_HDR_LEN..]) {
                    d.event(kind, p);
                }
            }
        }
        d.show();
        if d.busy() {
            sleep_ms(FRAME_MS);
        } else {
            sys(SYS_INPUT_WAIT, 0, 0, 0, 0);
        }
    }
}
