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
// It also holds the notification rules for the session (`notice_core::rules`): what the store says, what the person chose in
// Settings since, whichever is later. Settings draws the table this program reports and stores what was chosen.
//
// Wire: `[elessar] ready font=<inter|dejavu-sans|bitmap>` once per start; `[notify] post app= title= dnd= -> <banner|collected|
// blocked(allow=0)>`, `[notify] queued title= waiting=`, `[notify] show win= slot= app= title= line= ms=`, `[notify] closed
// by=<timeout|press|button|overflow> title=`, `[notify] toast close reason=timeout after_ms=`, `[notify] center open items=
// unread= apps= shown= by=<bell|clock>`, `[notify] center close by=<bell|clock|outside|action>`, `[notify] center dismiss title=
// left=`, `[bezel] show kind= level=<n>/16 ms= win=`, `[bezel] faded kind= after_ms=`.

#![no_std]
#![no_main]

extern crate alloc;

mod draw;
mod glass;
mod text;
mod view;

use alloc::string::String;
use alloc::vec::Vec;
use glass::Layer;
use notice_core::lay;
use notice_core::model::{word, Fx, Item, Shell, CARD_MS};
use notice_core::rules::{self, Rules};
use notice_core::wire::{self, Display, Level, LEVELS};
use prefs_core::notify;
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

/// What the store holds of the rules, as `system.<key> = <literal>` lines. A store too big for one reply is asked key by key
/// for the posters in `r`.
fn stored(r: &Rules) -> String {
    let mut b = alloc::vec![0u8; BUS_BODY_MAX];
    if let Ok(n) = bus::ask(BUS_VERB_PREF_LIST, b"system", &mut b) {
        return String::from_utf8_lossy(&b[..n]).into_owned();
    }
    let mut keys: Vec<String> = [rules::KEY_DND, rules::KEY_DND_FROM, rules::KEY_DND_UNTIL].map(String::from).into();
    keys.extend(r.apps.iter().flat_map(|a| (0..notify::FIELDS.len()).map(move |f| notify::key_of(&a.0, f))));
    let mut out = String::new();
    for k in keys {
        if let Ok(n) = bus::ask(BUS_VERB_PREF_GET, alloc::format!("system.{}", k).as_bytes(), &mut b) {
            out += &alloc::format!("{} = {}\n", k, String::from_utf8_lossy(&b[..n]));
        }
    }
    out
}

struct Shown {
    seq: u32,
    /// `None`: there was no memory for it; it still takes its turn.
    layer: Option<Layer>,
    hover: bool,
}

/// The bezel on the glass.
struct Bezel {
    layer: Option<Layer>,
    kind: &'static str,
    since: u64,
}

struct Desk {
    look: Look,
    model: Shell,
    rules: Rules,
    /// The table the kernel was last given.
    told: Vec<u8>,
    /// The cards on the glass, by slot (newest first).
    cards: Vec<Shown>,
    center: Option<Layer>,
    stale: bool,
    bezel: Option<Bezel>,
    /// The layer row the pointer is over and where on it (device px).
    at: Option<(u16, usize, usize)>,
    down: bool,
    badge: u64,
}

impl Desk {
    fn new() -> Desk {
        Desk { look: Look::new(), model: Shell::new(false), rules: Rules::default(), told: Vec::new(), cards: Vec::new(), center: None, stale: false, bezel: None, at: None, down: false, badge: 0 }
    }

    /// The panel, the scale and the look, as they are now.
    fn display(&mut self) {
        let mut b = [0u8; wire::DISPLAY_LEN];
        if shell(SHELL_OP_DISPLAY_GET, b.as_mut_ptr() as u64, b.len() as u64, 0) == b.len() as i64 {
            if let Some(d) = Display::parse(&b) {
                let at = self.center_at();
                let redraw = self.look.take(d);
                if redraw {
                    self.cards.clear();
                }
                if redraw || at != self.center_at() {
                    self.center = None;
                    self.stale = true;
                }
            }
        }
    }

    /// Where the Center goes and how it takes presses: beside the clock's calendar it is that flyout's, else a press outside it
    /// closes it.
    fn center_at(&self) -> ((usize, usize), u64) {
        let d = &self.look.d;
        (lay::center_at(d), if d.cal_x == u32::MAX { wire::POPUP } else { 0 })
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
        let list = journal();
        list.iter().for_each(|i| self.rules.seen(&i.app));
        self.reload();
        let rules = &self.rules;
        let fx = self.model.sync(list, |app| rules.of(app), rules.quiet(self.look.d.local_min), now_ms());
        self.tell(fx);
        self.stale = true;
    }

    /// The rules as they are stored now, under what was chosen since the session began.
    fn reload(&mut self) {
        let list = stored(&self.rules);
        self.rules.load(&list);
        self.report();
    }

    /// Settings draws the table: told when it is not the one it has.
    fn report(&mut self) {
        let b = self.rules.to_bytes();
        if b != self.told && shell(wire::OP_RULES, b.as_ptr() as u64, b.len() as u64, 0) == 0 {
            self.told = b;
        }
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
            (SHELL_EV_POST, _) => self.posts(),
            (SHELL_EV_RESYNC, _) => {
                self.told.clear();
                self.posts();
            }
            (wire::EV_CHOICE, p) => {
                if let Some((k, v)) = rules::choice_parse(p) {
                    self.rules.choose(k, v);
                    self.told.clear();
                    self.report();
                }
            }
            (SHELL_EV_DISPLAY, _) => self.display(),
            (SHELL_EV_BELL, [what, ..]) => {
                let open = match *what {
                    wire::BELL_TOGGLE => !self.model.center,
                    w => w == wire::BELL_OPEN,
                };
                if open != self.model.center {
                    self.display();
                    let by = if *what == wire::BELL_TOGGLE { "bell" } else { "clock" };
                    let fx = if open { self.model.open(by) } else { self.model.close(by, now_ms()) };
                    self.tell(fx);
                    self.stale = true;
                }
            }
            (SHELL_EV_ALERT, _) => {
                // A dialog went up: it is its own surface, so only its sound is asked, by the rule of `system`.
                self.display();
                self.reload();
                if notify::route(&self.rules.of(b"system"), true, self.rules.quiet(self.look.d.local_min)).2 {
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
        let mut l = self.bezel.take().and_then(|b| b.layer).filter(|l| l.w == n);
        if l.is_none() {
            l = Layer::open(n, n, (d.panel_w as usize).saturating_sub(n) / 2, (d.panel_h as usize).saturating_sub(n + d.px(lay::BEZEL_LIFT)));
        }
        if let Some(l) = l.as_mut() {
            self.look.bezel(l, v);
            l.present();
        }
        let (kind, n) = match v {
            Level::Brightness(n) => ("brightness", n),
            Level::Volume(n) => ("volume", n),
            Level::Muted => ("mute", 0),
            Level::Play => ("play", 0),
            Level::Pause => ("pause", 0),
        };
        let win = l.as_ref().map_or(0, |l| l.win);
        self.model.log.push(alloc::format!("[bezel] show kind={} level={}/{} ms={} win={}", kind, n, LEVELS, BEZEL_MS, win));
        self.bezel = Some(Bezel { layer: l, kind, since: now_ms() });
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
        } else if self.at.is_none() && self.model.center {
            self.model.close("outside", now)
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
        if let Some(b) = self.bezel.take_if(|b| now >= b.since + BEZEL_MS) {
            self.model.log.push(alloc::format!("[bezel] faded kind={} after_ms={}", b.kind, now - b.since));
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
                    l.place(x, y, if k + 1 < n { wire::MORE } else { 0 });
                }
            }
            for i in 0..self.cards.len() {
                if self.cards[i].seq == 0 {
                    let (x, y) = self.slot(i);
                    let d = &self.look.d;
                    let mut layer = Layer::open(d.px(lay::CARD.0), d.px(lay::CARD.1), x, y);
                    if let Some(l) = layer.as_mut() {
                        let it = &self.model.cards[i].item;
                        self.look.card(l, it, false);
                        l.take_input();
                        l.present();
                        let said = alloc::format!("[notify] show win={} slot={} app={} title={} line={} ms={}", l.win, i, word(&it.app), word(&it.title), word(&it.line), CARD_MS);
                        self.model.log.push(said);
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
                    let ((x, y), how) = self.center_at();
                    self.center = Layer::open(d.px(lay::CENTER.0), d.px(lay::CENTER.1), x, y);
                    if let Some(l) = &self.center {
                        l.place(x, y, how);
                    }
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
        for l in core::mem::take(&mut self.model.log) {
            write(alloc::format!("{}\n", l).as_bytes());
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
    let font = d.look.text.name;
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
