//! CHARTER: Kernel — wm
//!
//! DIALOG (rmbp-ledger B395, MACPARITY rows 23/34) — THE alert widget. One anatomy for every alert the
//! desktop raises: the app's icon, a BOLD message, informative text (up to three lines, plus a countdown
//! line), one to three buttons with the DEFAULT rightmost and accent-coloured; Return answers the default,
//! Esc the cancel button. Drawn by the WM as a kernel row (owner [`OWNER`]), free-standing (centred, upper
//! third) or as a SHEET under an owner window's title bar (slid down in [`SLIDE_STEPS`] steps).
//!
//! APP-MODAL, never system-modal: while a dialog is up, a press on a window of its owner app is swallowed
//! and raises the dialog, and the owner's keys (focus on the owner) answer it; every other window, the
//! console and the shell keep their input (R88: input never falters). It TAKES focus only when the person
//! caused it (a crystal pick, `user`) or its owner app held focus — never from another app's typing
//! (`focus_theft`, counted, zero by construction).
//!
//! Posting is QUEUE-ONLY ([`post`]: `try_lock`, no heap, no `wm`) so a fault handler or a bus verb may raise
//! one; the window opens in [`service`] (the storage pass, `login::notice_service`). Shut Down / Restart /
//! Log Out confirm through [`power_confirm`] with a 60 s countdown that counts on the glass and proceeds on
//! expiry: `[power] confirm action=<a> countdown_s=60 answer=<ok/cancel/expired>`.
//!
//! TOASTCAP (rmbp-ledger B674; DESIGN-LANGUAGE §3.8, BP-bar-18, BP-video-16): ONE primary per view — [`paint`] fills
//! the default button, and only it, with `accent.fill` (`theme::accent`), and counts what it filled (`PRIMARY`);
//! Return accepts (the default), Escape cancels (the button named Cancel, else the leftmost; a one-button alert's
//! Escape dismisses it) on every view. `tests toastcap` drives [`toastcap_leg`] over every caller's button row.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use super::{metrics, theme, wm};

/// The dialog's kernel owner band (hit-tested, focusable, a control cluster whose close box cancels).
pub const OWNER: u64 = wm::KERNEL_OWNER_BASE + 0x70;
/// Logical layout.
const W: usize = 440;
const H0: usize = 168; #[allow(non_snake_case)] fn H() -> usize { DLG_H.load(Ordering::Relaxed) } // TEXTSCALE3 (B849): the height the open dialog was laid out at (`h_at`, latched at open: the surface, the row and every clip agree)
const BW: usize = 104;
const BH0: usize = 26; #[allow(non_snake_case)] fn BH() -> usize { theme::metrics().grow(BH0) } // TEXTSCALE3: the button holds the UI line
const ML: usize = 64;
const IL: usize = 3;
/// The power confirm's countdown.
pub const POWER_COUNTDOWN_S: u32 = 60;
/// The sheet's slide: this many steps of [`SLIDE_PX`] logical px, one per service pass.
const SLIDE_STEPS: u8 = 4;
const SLIDE_PX: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// A program stopped / an error.
    Stop,
    /// A caution (data loss, a refusal).
    Caution,
    /// The system's own mark (the power confirms).
    System,
}

/// What an answer does beyond closing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Act {
    None,
    /// 1 restart, 2 shut down, 3 log out, 9 the fixture's (acts on nothing).
    Power(u8),
    /// DOCK2 M6 (B394): a caller's `fn(ok: bool)` (as `usize`), run on the answer — the dock's Empty Trash. Keep it
    /// queue-only: the answer runs in the press/key route.
    Hook(usize),
    /// DIALOG2: a ring-3 (bus) dialog — the answer goes to the owner's input ring with this token.
    Reply(u8),
    /// DIALOG2: TEXTEDIT's close sheet (Don't Save · Cancel · Save).
    EditClose,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Answer {
    Default,
    Cancel,
    Expired,
    Button(u8),
}

#[derive(Clone, Copy)]
pub struct Dlg {
    pub icon: Icon,
    msg: [u8; ML],
    ml: u8,
    info: [[u8; ML]; IL],
    il: [u8; IL],
    bl: [[u8; BL]; 3],
    bll: [u8; 3],
    pub nb: u8,
    /// The cancel button's index (Esc); `None` = Esc answers the default (a one-button alert).
    pub cancel: Option<u8>,
    /// The owner app's asid (`0` = free-standing, blocks nobody).
    pub owner: u64,
    /// SHEET: the owner window it slides from (`WIN_NONE` = free-standing).
    pub sheet_win: wm::WinId,
    /// The countdown (`0` = none): the default answers itself on expiry.
    pub countdown_s: u32,
    /// The person caused it (a crystal pick): it may take focus.
    pub user: bool,
    pub act: Act,
    ttl: [u8; TL],
    tl: u8,
    /// DIALOG2: raised over the login screen (the power row): the dialog holds the modal ceiling while up.
    pub screen: bool,
    /// VUGF2 B3: the owner tenant's generation at [`post`] (x86 `SLOT_GEN[owner-1]`, aarch64 `ASID_GEN[asid]`; see
    /// [`gen_of`]). Owner `0` and the kernel band carry `0` and are never dropped by a teardown.
    pub tenant_gen: u64, // `gen` is reserved in edition 2024: the field the seat named `gen`
    /// Said once, so Log Out keeps it when nobody has answered it (`users::session_key`): shown again to that person, or to
    /// whoever logs in next (0). `None` = it goes with the session.
    pub keep: Option<u32>,
}

/// DIALOG2: a button label's and the window title's bounds (owned: a bus caller's bytes, a notice's title).
const BL: usize = 16;
const TL: usize = 24;

fn copy(dst: &mut [u8; ML], s: &[u8]) -> u8 {
    let n = s.len().min(ML);
    for (i, &b) in s[..n].iter().enumerate() {
        dst[i] = if (0x20..0x7f).contains(&b) { b } else { b'?' };
    }
    n as u8
}

impl Dlg {
    /// A dialog with `message` and up to three `\n`-separated informative lines; buttons left to right, the
    /// LAST is the default.
    pub fn new(icon: Icon, title: &[u8], message: &[u8], info: &[u8], btn: &[&[u8]]) -> Dlg {
        let mut d = Dlg { icon, msg: [0; ML], ml: 0, info: [[0; ML]; IL], il: [0; IL], bl: [[0; BL]; 3], bll: [0; 3], nb: 0, cancel: None, owner: 0, sheet_win: wm::WIN_NONE, countdown_s: 0, user: false, keep: None, act: Act::None, ttl: [0; TL], tl: 0, screen: false, tenant_gen: 0 };
        let n = title.len().min(TL);
        for (i, &b) in title[..n].iter().enumerate() {
            d.ttl[i] = if (0x20..0x7f).contains(&b) { b } else { b'?' };
        }
        d.tl = n as u8;
        d.ml = copy(&mut d.msg, message);
        for (i, line) in info.split(|&b| b == b'\n').take(IL).enumerate() {
            d.il[i] = copy(&mut d.info[i], line);
        }
        let n = btn.len().clamp(1, 3);
        for i in 0..n {
            let l: &[u8] = if i < btn.len() && !btn[i].is_empty() { btn[i] } else { b"OK" };
            let k = l.len().min(BL);
            for (j, &b) in l[..k].iter().enumerate() {
                d.bl[i][j] = if (0x20..0x7f).contains(&b) { b } else { b'?' };
            }
            d.bll[i] = k as u8;
        }
        d.nb = n as u8;
        if n >= 2 {
            d.cancel = Some((0..n as u8).find(|&i| d.btn(i) == b"Cancel").unwrap_or(0)); // DIALOG2: Esc is the button named Cancel (Don't Save · Cancel · Save), else the leftmost
        }
        d
    }
    pub fn message(&self) -> &[u8] { &self.msg[..self.ml as usize] }
    pub fn title(&self) -> &[u8] { &self.ttl[..self.tl as usize] }
    pub fn btn(&self, i: u8) -> &[u8] { &self.bl[i as usize][..self.bll[i as usize] as usize] }
    pub fn info_lines(&self) -> usize { self.il.iter().filter(|&&l| l != 0).count() }
    pub fn default_ix(&self) -> u8 { self.nb.saturating_sub(1) }
    fn resolve(&self, a: Answer) -> u8 {
        match a {
            Answer::Default | Answer::Expired => self.default_ix(),
            Answer::Cancel => self.cancel.unwrap_or(self.default_ix()),
            Answer::Button(i) => i.min(self.default_ix()),
        }
    }
}

struct St {
    cur: Option<Dlg>,
    pend: Option<Dlg>,
    /// The system's own that came while one was waiting already, in their order.
    more: [Option<Dlg>; MORE],
    win: wm::WinId,
    deadline: u64,
    shown_s: u32,
    slide: u8,
    at: (usize, usize),
}

const MORE: usize = 6;

impl St {
    /// The next one moves up.
    fn next(&mut self) {
        if self.pend.is_none() {
            self.pend = self.more[0].take();
            self.more.rotate_left(1);
            let mut n = 0;
            for i in 0..MORE {
                if let Some(d) = self.more[i].take() {
                    self.more[n] = Some(d);
                    n += 1;
                }
            }
        }
    }
}

static ST: crate::sync::Mutex<St> = crate::sync::Mutex::new(St { cur: None, pend: None, more: [None; MORE], win: wm::WIN_NONE, deadline: 0, shown_s: 0, slide: 0, at: (0, 0) });
/// The fixture's model-only mode: no `wm` row, no focus change.
static HEADLESS: AtomicBool = AtomicBool::new(false);
static OPENED: AtomicU32 = AtomicU32::new(0);
static FOCUS_THEFT: AtomicU32 = AtomicU32::new(0);
static BLOCKED: AtomicU32 = AtomicU32::new(0);
static DROPPED: AtomicU32 = AtomicU32::new(0);
/// The last answer: 0 none, 1 default/ok, 2 cancel, 3 expired, 4 another button.
static LAST: AtomicU32 = AtomicU32::new(0);
static LAST_ACT_FIRED: AtomicU64 = AtomicU64::new(0);
/// TOASTCAP (B674): the `accent.fill` buttons the last [`paint`] drew (one per view, §3.8).
static PRIMARY: AtomicU32 = AtomicU32::new(0);

static SURF_AT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
fn surf() -> &'static mut [u32] {
    let n = metrics::size(W) * metrics::size(H());
    metrics::login_surf(&SURF_AT, n) // SECREVIEW F1: grows with the live scale (was sized once, then sliced at the new scale)
}

/// Queue a dialog (QUEUE ONLY: `try_lock`, no heap, no `wm`). One pending behind the one on the glass; the system's own wait behind
/// that one ([`MORE`]), any other is dropped, counted.
pub fn post(mut d: Dlg) -> bool {
    crate::procslot::on_tenant_gone(owner_gone, gone_service); // JOINHOOK (SR10295): the teardown listener, registered before the first dialog can exist
    d.tenant_gen = gen_of(d.owner); // VUGF2 B3: every user-owned dialog reaches the queue here (bus_fulfil, refused_by, notice, the apptrust net ask), so the stamp is taken once, at post
    let Some(mut g) = ST.try_lock() else {
        DROPPED.fetch_add(1, Ordering::Relaxed);
        return false;
    };
    // LNXZEROPAGE (SR10336): a queued "File not saved" gives way to a newer one, which names its files too.
    g.next();
    if g.pend.as_ref().is_some_and(|p| !(p.title() == b"File not saved" && d.title() == p.title())) {
        let same = |o: &Dlg| o.title() == d.title() && o.message() == d.message() && o.info == d.info;
        if d.owner == 0 && matches!(d.act, Act::None) {
            if g.pend.as_ref().is_some_and(same) || g.more.iter().flatten().any(same) {
                return true;
            }
            if let Some(free) = g.more.iter_mut().find(|m| m.is_none()) {
                *free = Some(d);
                return true;
            }
        }
        DROPPED.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    g.pend = Some(d);
    if !HEADLESS.load(Ordering::Relaxed) { super::notify::alert(); } // an alert sounds (latched; the desktop program decides, by the rule of `system`)
    true
}

/// Is a dialog on the glass (or in the model, headless)?
pub fn is_up() -> bool {
    ST.lock().cur.is_some()
}

/// The focus rule (Mac's): an alert takes focus only when the person caused it or its own app held focus.
pub fn should_focus(user: bool, focus: u64, owner: u64) -> bool {
    user || (owner != 0 && focus == owner)
}

/// App-modal: does the dialog up now block presses on `owner`'s windows? Never the console, never another app.
pub fn blocks_owner(owner: u64) -> bool {
    ST.lock().cur.map(|d| d.owner != 0 && d.owner == owner).unwrap_or(false)
}

/// VUGF2 B1 (CLOSEHOLD): does `owner` have a dialog of its own up OR queued? `bus_fulfil` answers 0 for a sheet that
/// [`post`] queued behind another owner's, so the app holds "my sheet is up" while it waits in `pend`; the close bound
/// (x86 `appquit_bound_task`) asks this, not [`blocks_owner`], so a queued sheet holds the close as a shown one does.
pub fn asks_owner(owner: u64) -> bool {
    if owner == 0 {
        return false;
    }
    let tg = gen_of(owner); // VUGF2 B3: a dead tenant's dialog in a reused slot is not this tenant's ask
    let g = ST.lock();
    let mine = |d: &Dlg| d.owner == owner && d.tenant_gen == tg;
    g.cur.as_ref().map_or(false, mine) || g.pend.as_ref().map_or(false, mine)
}

/// VUGF2 B3: the CURRENT generation of the tenant the wm key `owner` names (x86 `SLOT_GEN[owner-1]`, aarch64
/// `ASID_GEN[asid]`: on aarch64 the wm owner IS the asid). `0` for owner `0`, the kernel band and any build
/// without the arch's ring-3 table.
pub(super) fn gen_of(owner: u64) -> u64 {
    if owner == 0 || owner >= wm::KERNEL_OWNER_BASE {
        return 0;
    }
    #[cfg(target_arch = "x86_64")]
    let g = crate::arch::x86_64::syscall::owner_gen(owner);
    #[cfg(all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra_el0")))]
    let g = crate::arch::aarch64::syscall::owner_gen(owner);
    #[cfg(all(target_arch = "aarch64", not(any(feature = "baremetal", feature = "tegra_el0"))))]
    let g = 0;
    g
}

// VUGF2 condition 1: an owner's dialogs die with its process. Each arch's slot teardown (`clear_handle_row`, the path
// `exit`, the KillSwitch reap, the close box's kill and Activity's kill all funnel through) calls [`owner_gone`],
// which only records the owner: it takes no lock and touches no `wm` row, because teardown runs under callers that may
// hold either. [`gone_service`] then drops the owner's `cur` and `pend` through [`drop_owner`] on its next pass. Eight
// slots: more than eight teardowns between two passes are counted in `GONE_LOST`, never blocked on.
// VUGF2 B3: each record is the pair (owner, the DYING tenant's generation), packed owner in the low 16 bits and the
// generation (its low 48 bits) above, so a later tenant of the same slot never loses its own dialog to the record.
const GONE_N: usize = 8;
static GONE: [AtomicU64; GONE_N] = [const { AtomicU64::new(0) }; GONE_N];
static GONE_LOST: AtomicU32 = AtomicU32::new(0);
const OWNER_MASK: u64 = 0xFFFF;
const GEN_MASK: u64 = (1 << 48) - 1;

/// VUGF2 C1: drain the teardown records (task context only, never IRQ: [`drop_owner`] closes `wm` rows and may open
/// the pending dialog). Called from every render pass a `wc` or `desktop_firmware` build runs (main.rs: x86
/// `x86_render_service`, the Pi's `render_pass`, Orin's `orin_render_service`, each beside `wm::scroll_service`)
/// and from [`service`].
pub fn gone_service() {
    withdraw_service();
    for g in &GONE {
        let r = g.swap(0, Ordering::AcqRel);
        if r != 0 {
            drop_owner(r & OWNER_MASK, r >> 16);
        }
    }
}

/// Record that `owner`'s process is gone (lock-free; teardown-safe). See the note above.
pub fn owner_gone(owner: u64, tg: u64) {
    if owner == 0 || owner >= wm::KERNEL_OWNER_BASE {
        return;
    }
    if owner > OWNER_MASK {
        GONE_LOST.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let rec = ((tg & GEN_MASK) << 16) | owner;
    for s in &GONE {
        if s.compare_exchange(0, rec, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            return;
        }
    }
    GONE_LOST.fetch_add(1, Ordering::Relaxed);
}

/// Drop `owner`'s dialog on the glass (closing its row, as [`answer`] does, but with NO reply: the poster is gone) and its
/// queued one, only when it is the DYING tenant's (`d.tenant_gen & GEN_MASK == tg`, VUGF2 B3). Each removed dialog is SETTLED
/// (VUGF2 B2): an `Act::Hook` is answered as [`answer`]`(Answer::Cancel)` would (LAST_IX/LAST to the cancel, `h(false)`,
/// after ST is released) minus any reply; `Act::Reply` and `Act::None` are dropped with no reply (`Power` and `EditClose`
/// carry kernel owners and never match). A dropped `cur` lets the pending dialog rise at once. Returns (cur, pend) dropped.
pub fn drop_owner(owner: u64, tg: u64) -> (bool, bool) {
    if owner == 0 || owner >= wm::KERNEL_OWNER_BASE {
        return (false, false);
    }
    let (cur, pend) = drop_where(&|d: &Dlg| d.owner == owner && (d.tenant_gen & GEN_MASK) == (tg & GEN_MASK));
    if cur || pend {
        serial_println!("[dialog] owner-gone owner={} gen={} cur={} pend={} lost={}", owner, tg, cur as u8, pend as u8, GONE_LOST.load(Ordering::Relaxed));
    }
    (cur, pend)
}

/// UNWINDPOISON (SR10338): the titles whose notice is no longer true, by their row in [`SORTED`] (one bit each).
static WITHDRAWN: AtomicU32 = AtomicU32::new(0);

/// What a notice said is over: take it off the glass (queue-only; [`gone_service`] does it on its next pass).
pub fn withdraw(title: &[u8]) {
    if let Some(i) = SORTED.iter().position(|e| e.0 == title) {
        WITHDRAWN.fetch_or(1 << i, Ordering::AcqRel);
    }
}

fn withdraw_service() {
    if WITHDRAWN.load(Ordering::Relaxed) == 0 {
        return;
    }
    let w = WITHDRAWN.swap(0, Ordering::AcqRel);
    for (i, (title, _)) in SORTED.iter().enumerate().filter(|(i, _)| w & (1 << i) != 0) {
        let (cur, pend) = drop_where(&|d: &Dlg| d.owner == 0 && d.title() == *title);
        KEPT.lock().retain(|d| d.title() != *title); // nor is it shown again at the next login
        serial_println!("[dialog] withdrawn title={} row={} cur={} pend={}", core::str::from_utf8(title).unwrap_or("?"), i, cur as u8, pend as u8);
    }
}

/// Remove the dialogs `dead` names, each settled. Returns (cur, pend) dropped.
fn drop_where(dead: &dyn Fn(&Dlg) -> bool) -> (bool, bool) {
    let (cur, pend, win) = {
        let mut g = ST.lock();
        let pend = g.pend.filter(|d| dead(d));
        for m in g.more.iter_mut() {
            if m.as_ref().is_some_and(|d| dead(d)) {
                *m = None;
            }
        }
        if pend.is_some() {
            g.pend = None;
        }
        let cur = g.cur.filter(|d| dead(d));
        let win = if cur.is_some() {
            g.cur = None;
            g.deadline = 0;
            core::mem::replace(&mut g.win, wm::WIN_NONE)
        } else {
            wm::WIN_NONE
        };
        (cur, pend, win)
    };
    if win != wm::WIN_NONE {
        wm::clear_modal_top(win);
        wm::close(win);
    }
    #[cfg(feature = "login")]
    if cur.is_some_and(|d| d.screen) {
        crate::video::crystal::login::screen_regain();
    }
    for d in [cur, pend].into_iter().flatten() {
        settle_dropped(&d);
    }
    if cur.is_some() {
        open_pending();
    }
    (cur.is_some(), pend.is_some())
}

/// VUGF2 B2: settle a dialog removed without an answer (ST is NOT held here). A hook is told "cancel" exactly as
/// [`answer`]`(Answer::Cancel)` tells it, so the hook's own state (apptrust's `NET_ASKING`) is released.
fn settle_dropped(d: &Dlg) {
    if let Act::Hook(f) = d.act {
        let ix = d.resolve(Answer::Cancel);
        LAST_IX.store(ix as u32, Ordering::Relaxed);
        LAST.store(2, Ordering::Relaxed);
        serial_println!("[dialog] answer=cancel button={} title={} (owner gone)", core::str::from_utf8(d.btn(ix)).unwrap_or("?"), core::str::from_utf8(d.title()).unwrap_or("?"));
        // SAFETY: only `Act::Hook` producers store here, always a valid `fn(bool)` cast to `usize`.
        if f != 0 { let h: fn(bool) = unsafe { core::mem::transmute::<usize, fn(bool)>(f) }; h(false); }
    }
}

/// Button `i` of `nb` in logical px: right-aligned, the default (last) rightmost.
fn btn_rect(i: u8, nb: u8) -> (usize, usize, usize, usize) {
    let from_right = (nb - 1 - i) as usize;
    let x = W - 20 - BW - from_right * (BW + 12);
    (x, H() - 20 - BH(), BW, BH())
}

fn text(px: &mut [u32], x: usize, y: usize, s: &[u8], ink: u32, bold: bool) {
    let _ = metrics::text(px, metrics::size(W), metrics::size(H()), W, x, y, s, ink, bold, crate::video::text::Face::Ui);
}
fn fill(px: &mut [u32], x: usize, y: usize, w: usize, h: usize, c: u32) {
    let (w, h) = (w.min(W.saturating_sub(x)), h.min(H().saturating_sub(y)));
    metrics::fill(px, metrics::size(W), x, y, w, h, c);
}

fn paint(d: &Dlg, left_s: u32) {
    let px = surf();
    fill(px, 0, 0, W, H(), theme::surface_window());
    // the icon: the app's mark (a rounded tile and its glyph)
    let (ic, glyph): (u32, &[u8]) = match d.icon { Icon::Stop => (theme::ctrl_close(), b"!"), Icon::Caution => (theme::ctrl_min(), b"!"), Icon::System => (theme::accent(), b"U") };
    fill(px, 22, 22, 48, 48, ic);
    fill(px, 22, 22, 48, 1, theme::surface_window());
    fill(px, 22, 69, 48, 1, theme::surface_window());
    let gw = metrics::ladvance(glyph, true, crate::video::text::Face::Ui);
    text(px, 22 + 24usize.saturating_sub(gw / 2), 36, glyph, theme::surface_raised(), true);
    // the bold message, then the informative text
    text(px, 88, 22, d.message(), theme::text_primary(), true);
    let mut y = gy(48, 1); // TEXTSCALE3 (B849): under the grown message line
    for i in 0..IL {
        if d.il[i] != 0 {
            text(px, 88, y, &d.info[i][..d.il[i] as usize], theme::text_primary(), false);
            y += theme::metrics().grow(18);
        }
    }
    if d.countdown_s != 0 {
        let line = alloc::format!("automatically in {} second{}.", left_s, if left_s == 1 { "" } else { "s" });
        text(px, 88, y, line.as_bytes(), theme::text_primary(), false);
    }
    let mut primary = 0u32;
    for i in 0..d.nb {
        let (x, by, w, h) = btn_rect(i, d.nb);
        let def = i == d.default_ix();
        let face = if def { theme::accent() } else { theme::surface_raised() };
        if face == theme::accent() {
            primary += 1; // TOASTCAP (B674): counted by the ink painted, not by the intent
        }
        fill(px, x, by, w, h, face);
        fill(px, x, by, w, 1, theme::line_subtle());
        fill(px, x, by + h - 1, w, 1, theme::line_subtle());
        fill(px, x, by, 1, h, theme::line_subtle());
        fill(px, x + w - 1, by, 1, h, theme::line_subtle());
        let l = d.btn(i);
        let tw = metrics::ladvance(l, false, crate::video::text::Face::Ui);
        text_to(px, x + w.saturating_sub(tw) / 2, by + h.saturating_sub(metrics::lcell_h(crate::video::text::Face::Ui)) / 2, l, if def { theme::surface_raised() } else { theme::text_primary() }, x + w); // TEXTSCALE3 (B849): centred on the UI line, clipped at the box
    }
    PRIMARY.store(primary, Ordering::Relaxed);
}

fn left_s(deadline: u64) -> u32 {
    let now = crate::arch::ms();
    (deadline.saturating_sub(now).div_ceil(1000)) as u32
}

/// The title bar has room for [`wm::MAX_TITLE`] characters; a longer title stands whole in the dialog itself.
fn bar_title(d: &Dlg) -> &[u8] {
    if d.title().len() > wm::MAX_TITLE { b"UnaOS" } else { d.title() }
}

/// Open the pending dialog (window-safe callers): the row, its placement, the focus rule, the witness.
fn open_pending() {
    let (d, deadline) = {
        let Some(mut g) = ST.try_lock() else { return };
        g.next();
        if g.cur.is_some() || g.pend.is_none() {
            return;
        }
        let d = g.pend.take().unwrap();
        g.cur = Some(d);
        g.deadline = if d.countdown_s != 0 { crate::arch::ms().saturating_add(d.countdown_s as u64 * 1000) } else { 0 };
        g.shown_s = d.countdown_s;
        g.win = wm::WIN_NONE;
        g.slide = 0;
        (d, g.deadline)
    };
    OPENED.fetch_add(1, Ordering::Relaxed);
    let focus0 = wm::focus_asid();
    let mut win = wm::WIN_NONE;
    let mut sheet = false;
    if !HEADLESS.load(Ordering::Relaxed) {
        DLG_H.store(h_at(theme::metrics()), Ordering::Relaxed); DLG_SEEN.store(face_seen(), Ordering::Relaxed); seat_open(); if let Some((_s, ow, oh)) = wm::spawn_geometry_native(metrics::size(W), metrics::size(H())) { // TEXTSCALE3 (B849): the height this dialog lays out at, latched before the row exists
            let (pw, ph) = { let i = super::WRITER.lock().info(); (i.width, i.height) };
            let (mut x, mut y) = (pw.saturating_sub(ow) / 2 + wm::BORDER(), ph.saturating_sub(oh) / 4 + wm::TITLE_H() + wm::BORDER());
            let mut slide = 0u8;
            if d.sheet_win != wm::WIN_NONE {
                if let Some((fx, fy, fw, _)) = wm::frame_of(d.sheet_win) {
                    x = fx + fw.saturating_sub(ow) / 2 + wm::BORDER();
                    y = fy + 2 * wm::TITLE_H() + wm::BORDER();
                    sheet = true;
                    slide = SLIDE_STEPS;
                }
            }
            paint(&d, d.countdown_s);
            let (sw, sh) = (metrics::size(W), metrics::size(H()));
            let start_y = y.saturating_sub(slide as usize * metrics::size(SLIDE_PX));
            win = wm::create_at_native(OWNER, surf().as_mut_ptr() as usize, sw * metrics::size(DLG_CAP.load(Ordering::Relaxed)) * 4, sw as u32, sh as u32, (sw * 4) as u32, bar_title(&d), x, start_y); metrics::leaked_surf_retire(&SURF_AT, "dialog");
            if win != wm::WIN_NONE {
                if d.screen {
                    wm::set_modal_top(win); // DIALOG2: over the login screen — the ceiling is the dialog's while it is up
                    let _ = wm::raise_one(win);
                }
                let _ = wm::present(win);
                let mut g = ST.lock();
                g.win = win;
                g.slide = slide;
                g.at = (x, y);
            }
        }
    }
    let take = should_focus(d.user, focus0, d.owner);
    if take && win != wm::WIN_NONE {
        wm::focus_changed(OWNER);
    }
    if take && !d.user && focus0 != 0 && focus0 != d.owner {
        FOCUS_THEFT.fetch_add(1, Ordering::Relaxed); // unreachable by `should_focus`; counted so a regression reads on the wire
    }
    let _ = deadline;
    let kind = match d.act { Act::Power(_) => "power", Act::None | Act::Hook(_) => "alert", Act::Reply(_) => "bus", Act::EditClose => "save" };
    let action = power_word(d.act);
    serial_println!(
        "[dialog] open kind={} action={} owner={} sheet={} focus={} countdown_s={} buttons={} default=right screen={} win={}",
        kind, action, d.owner, sheet as u8, if take { "taken" } else { "kept" }, d.countdown_s, d.nb, d.screen as u8, win
    );
}

fn power_word(a: Act) -> &'static str {
    match a {
        Act::Power(1) => "restart",
        Act::Power(2) => "shutdown",
        Act::Power(3) => "logout",
        Act::Power(4) => "sleep",
        Act::Power(_) => "fixture",
        Act::None | Act::Hook(_) | Act::Reply(_) | Act::EditClose => "-",
    }
}

/// Answer the dialog on the glass: close its row, say it, act.
pub fn answer(a: Answer) {
    let (d, win) = {
        let mut g = ST.lock();
        let Some(d) = g.cur.take() else { return };
        let w = core::mem::replace(&mut g.win, wm::WIN_NONE);
        g.deadline = 0;
        (d, w)
    };
    if win != wm::WIN_NONE {
        wm::clear_modal_top(win);
        wm::close(win);
    }
    #[cfg(feature = "login")]
    if d.screen {
        crate::video::crystal::login::screen_regain(); // DIALOG2: the login screen takes its ceiling back
    }
    let ix = d.resolve(a); LAST_IX.store(ix as u32, Ordering::Relaxed);
    let ok = ix == d.default_ix() && !(a == Answer::Cancel && d.cancel.is_some());
    LAST.store(match a { Answer::Expired => 3, _ if ok => 1, Answer::Cancel => 2, _ => if Some(ix) == d.cancel { 2 } else { 4 } }, Ordering::Relaxed);
    let word = match a { Answer::Expired => "expired", _ if ok => "ok", _ => "cancel" };
    match d.act {
        Act::Power(k) => {
            serial_println!("[power] confirm action={} countdown_s={} answer={}", power_word(d.act), d.countdown_s, word);
            if ok && k != 9 {
                LAST_ACT_FIRED.store(k as u64, Ordering::Relaxed);
                crate::video::crystal::power_fire(k); // Shut Down / Restart do not return
            }
        }
        Act::None => {
            serial_println!("[dialog] answer={} button={} title={}", word, core::str::from_utf8(d.btn(ix)).unwrap_or("?"), core::str::from_utf8(d.title()).unwrap_or("?")); #[cfg(target_arch = "x86_64")] if ok && d.title() == super::panicscreen::DLG_TITLE { super::panicscreen::show_log(); } // PANICSCREEN (B406): `Show log`
        }
        Act::Hook(f) => {
            serial_println!("[dialog] answer={} button={} title={}", word, core::str::from_utf8(d.btn(ix)).unwrap_or("?"), core::str::from_utf8(d.title()).unwrap_or("?"));
            // SAFETY: only `Act::Hook` producers store here, always a valid `fn(bool)` cast to `usize`.
            if f != 0 { let h: fn(bool) = unsafe { core::mem::transmute::<usize, fn(bool)>(f) }; h(ok); }
        }
        Act::Reply(token) => {
            let _ = reply(d.owner, d.tenant_gen, token, ix, word);
        }
        Act::EditClose => {
            serial_println!("[dialog] answer={} button={} title={}", word, core::str::from_utf8(d.btn(ix)).unwrap_or("?"), core::str::from_utf8(d.title()).unwrap_or("?"));
            crate::video::textedit::close_answer(ix);
        }
    }
    open_pending();
}

/// Log Out: what is up and what waits was put to the person who leaves; the next one sees neither, and neither can block their
/// dialogs. A question's asker hears no (with no button named, so nothing is kept as an answer); a program's has ended.
pub fn session_end() {
    let (d, more, win) = {
        let mut g = ST.lock();
        g.deadline = 0;
        ([g.cur.take(), g.pend.take()], core::mem::replace(&mut g.more, [None; MORE]), core::mem::replace(&mut g.win, wm::WIN_NONE))
    };
    if win != wm::WIN_NONE {
        wm::clear_modal_top(win);
        wm::close(win);
    }
    for d in d.into_iter().chain(more).flatten() {
        if d.keep.is_some() {
            let mut k = KEPT.lock();
            if !k.iter().any(|o| o.keep == d.keep && o.title() == d.title() && o.message() == d.message() && o.info == d.info) {
                k.push(Dlg { owner: 0, tenant_gen: 0, sheet_win: wm::WIN_NONE, user: false, screen: false, ..d });
            }
            drop(k);
            serial_println!("[dialog] kept title={} reason=logout", core::str::from_utf8(d.title()).unwrap_or("?"));
            continue;
        }
        serial_println!("[dialog] ended title={} reason=logout", core::str::from_utf8(d.title()).unwrap_or("?"));
        LAST_IX.store(NO_BUTTON, Ordering::Relaxed);
        if let Act::Hook(f) = d.act {
            // SAFETY: as in [`answer`].
            if f != 0 { let h: fn(bool) = unsafe { core::mem::transmute::<usize, fn(bool)>(f) }; h(false); }
        }
    }
}
const NO_BUTTON: u32 = 0xFF;

/// Alerts with [`Dlg::keep`] that Log Out took off the glass unanswered.
static KEPT: crate::sync::Mutex<alloc::vec::Vec<Dlg>> = crate::sync::Mutex::new(alloc::vec::Vec::new());

/// The next kept alert that the person logged in is to see, once nothing else is up or waiting.
fn kept_due() {
    let Some(mut k) = KEPT.try_lock() else { return };
    if k.is_empty() {
        return;
    }
    let Some(mut g) = ST.try_lock() else { return };
    let who = super::notify::person(); // under ST: the session's end empties ST again after it has cleared this
    if who == 0 || g.cur.is_some() || g.pend.is_some() {
        return;
    }
    let Some(i) = k.iter().position(|d| matches!(d.keep, Some(w) if w == 0 || w == who)) else { return };
    let d = k.remove(i);
    g.pend = Some(d);
    drop(g);
    drop(k);
    serial_println!("[dialog] again title={} reason=login", core::str::from_utf8(d.title()).unwrap_or("?"));
    if !HEADLESS.load(Ordering::Relaxed) { super::notify::alert(); }
}
/// A fixture starts with nothing up, waiting or kept.
#[cfg(feature = "witness")]
pub fn fixture_clear() {
    session_end();
    KEPT.lock().clear();
}
/// A fixture's count of the alerts kept for a later session.
#[cfg(feature = "witness")]
pub fn kept() -> usize {
    KEPT.lock().len()
}

/// The service (the storage pass): open a pending dialog, slide a sheet, count down, expire.
pub fn service() {
    #[cfg(all(target_arch = "x86_64", feature = "installdemo", feature = "ahci-write"))]
    crate::install::selfinstall::ending_tell();
    crate::fs::pathauth::on_notice(notice, notice_kept, withdraw); // PATHWALL (SR10311)
    gone_service(); // VUGF2 condition 1: the teardown's records, acted on here too (window-safe)
    kept_due();
    open_pending(); root_refused_notice(); // SR10302 (LINE-NEUTRAL)
    let (cur, win, deadline, shown, slide, at) = {
        let Some(g) = ST.try_lock() else { return };
        (g.cur, g.win, g.deadline, g.shown_s, g.slide, g.at)
    };
    let Some(d) = cur else { return }; font_follow(&d, win, shown); drag_follow(&d, shown); // TEXTSCALE3 (B849): a restyle repaints the open dialog once (its own pass; it is not in `font_repaint_pass`)
    if slide != 0 && win != wm::WIN_NONE {
        let s = slide - 1;
        let _ = wm::move_to(win, at.0, at.1.saturating_sub(s as usize * metrics::size(SLIDE_PX)));
        ST.lock().slide = s;
        if s == 0 {
            serial_println!("[dialog] sheet slid steps={} win={}", SLIDE_STEPS, win);
        }
    }
    if deadline != 0 {
        if crate::arch::ms() >= deadline {
            answer(Answer::Expired);
            return;
        }
        let l = left_s(deadline);
        if l != shown {
            ST.lock().shown_s = l;
            if win != wm::WIN_NONE {
                paint(&d, l);
                let _ = wm::present(win);
            }
        }
    }
}

fn route_key(c: u8, focused: bool) -> bool {
    if !focused || ST.lock().cur.is_none() {
        return false;
    }
    match c {
        b'\r' | b'\n' => answer(Answer::Default),
        0x1b => answer(Answer::Cancel),
        _ => {} // an alert takes no text: the key is the dialog's and goes nowhere
    }
    true
}

/// A key (every key route asks `users::screen_key` first, and it asks this): the dialog's only while it — or its
/// owner app — holds focus. Return answers the default, Esc the cancel.
pub fn key(c: u8) -> bool {
    let owner = match ST.try_lock() { Some(g) => match g.cur { Some(d) => d.owner, None => return false }, None => return false };
    let f = wm::focus_asid();
    route_key(c, f == OWNER || (owner != 0 && f == owner))
}

/// A press (asked from `users::screen_press`, ahead of the router's window arms): a press on the dialog's content
/// is its own (a button answers); its close box cancels; a press on an OWNER window is swallowed and raises the
/// dialog (app-modal). Everything else is not ours.
pub fn press(x: i32, y: i32) -> bool {
    let (cur, win) = match ST.try_lock() { Some(g) => (g.cur, g.win), None => return false };
    let Some(d) = cur else { return false };
    match wm::hit_test(x, y) {
        Some((w, _, _)) if w == win && win != wm::WIN_NONE => {
            if wm::close_box_hit(win, x, y) {
                answer(Answer::Cancel);
                return true;
            }
            let Some(info) = wm::info(win) else { return false };
            if x < info.x as i32 || y < info.y as i32 {
                return false; // the title bar: the WM's (a drag)
            }
            let (lx, ly) = (metrics::to_logical(x as usize - info.x), metrics::to_logical(y as usize - info.y));
            if lx >= W || ly >= H() {
                return false;
            }
            if wm::focus_asid() != OWNER {
                wm::focus_changed(OWNER);
            }
            for i in 0..d.nb {
                let (bx, by, bw, bh) = btn_rect(i, d.nb);
                if lx >= bx && lx < bx + bw && ly >= by && ly < by + bh {
                    answer(if i == d.default_ix() { Answer::Default } else { Answer::Button(i) });
                    break;
                }
            }
            true
        }
        Some((_, o, _)) if d.owner != 0 && o == d.owner => {
            BLOCKED.fetch_add(1, Ordering::Relaxed);
            serial_println!("[dialog] blocked press owner={} (app-modal: the alert answers first)", o);
            if win != wm::WIN_NONE {
                wm::focus_changed(OWNER);
            }
            true
        }
        _ => false,
    }
}

// ── the unsaved-state hook (Log Out lists what would be lost) ───────────────────────────────────────────

const UN_CAP: usize = 8;
const UN_NAME: usize = 20;
static UNSAVED: crate::sync::Mutex<[(u64, [u8; UN_NAME], u8); UN_CAP]> = crate::sync::Mutex::new([(0, [0; UN_NAME], 0); UN_CAP]);

/// An app declares (`dirty`) or clears its unsaved state; the Log Out confirm lists the declared names. TEXTEDIT's hook.
pub fn unsaved_declare(owner: u64, name: &[u8], dirty: bool) {
    let mut t = UNSAVED.lock();
    if let Some(e) = t.iter_mut().find(|e| e.0 == owner && owner != 0) {
        if !dirty {
            e.0 = 0;
        }
        return;
    }
    if dirty {
        if let Some(e) = t.iter_mut().find(|e| e.0 == 0) {
            let n = name.len().min(UN_NAME);
            e.0 = owner;
            e.1[..n].copy_from_slice(&name[..n]);
            e.2 = n as u8;
        }
    }
}

/// `Unsaved: a, b` (empty when nobody declared).
fn unsaved_line(out: &mut [u8; ML]) -> usize {
    let t = UNSAVED.lock();
    let mut n = 0usize;
    for e in t.iter().filter(|e| e.0 != 0) {
        let pre: &[u8] = if n == 0 { b"Unsaved: " } else { b", " };
        for &b in pre.iter().chain(e.1[..e.2 as usize].iter()) {
            if n < ML {
                out[n] = b;
                n += 1;
            }
        }
    }
    n
}

/// SHUT DOWN / RESTART / LOG OUT (`kind` 1/2/3, 9 = the fixture's, which acts on nothing): the confirm, with its
/// 60 s countdown, opened now (window-safe callers: the crystal's press). `true` when it was raised.
pub fn power_confirm(kind: u8) -> bool {
    power_confirm_at(kind, false)
}

/// DIALOG2: the same confirm, raised OVER the login screen (its power row): the dialog holds the modal ceiling.
pub fn power_confirm_on_screen(kind: u8) -> bool {
    power_confirm_at(kind, true)
}

/// INSTALLSTAYS (SR11147): does an install write to a disk now? Restart, Shut Down and Log Out would leave half a system there.
pub fn install_goes_on() -> bool {
    #[cfg(target_arch = "x86_64")]
    return crate::drivers::diskcmd::installing();
    #[cfg(not(target_arch = "x86_64"))]
    false
}

fn power_confirm_at(kind: u8, screen: bool) -> bool {
    if (1..=3).contains(&kind) && install_goes_on() {
        // Refused, with the sentence Ctrl-C gets in the terminal.
        serial_println!("[power] kind={} refused: an install is running", kind);
        let mut d = Dlg::new(Icon::System, b"UnaOS", b"The install cannot be stopped halfway.", b"It goes on.", &[b"OK"]);
        d.user = true;
        d.screen = screen;
        let up = post(d);
        open_pending();
        return up;
    }
    let (msg, info, verb): (&[u8], &[u8], &'static str) = match kind {
        1 => (b"Are you sure you want to restart your computer now?", b"If you do nothing, the computer will restart", "Restart"),
        2 => (b"Are you sure you want to shut down your computer now?", b"If you do nothing, the computer will shut down", "Shut Down"),
        3 => (b"Are you sure you want to quit all apps and log out now?", b"If you do nothing, you will be logged out", "Log Out"),
        _ => (b"Fixture: confirm a power action?", b"If you do nothing, the fixture proceeds", "Proceed"),
    };
    let mut d = Dlg::new(Icon::System, b"UnaOS", msg, info, &[b"Cancel", verb.as_bytes()]);
    if kind == 3 {
        let mut l = [0u8; ML];
        let n = unsaved_line(&mut l);
        if n != 0 {
            d.il[1] = copy(&mut d.info[1], &l[..n]);
        }
    }
    d.countdown_s = POWER_COUNTDOWN_S;
    d.user = true;
    d.act = Act::Power(kind);
    d.screen = screen;
    if !post(d) {
        serial_println!("[power] confirm action={} refused (a dialog is already pending)", power_word(d.act));
        return false;
    }
    open_pending();
    true
}

/// `Program stopped` for a program the person launched from the glass (queue-only: the fault path).
pub fn post_program_stopped(name: &[u8]) -> bool {
    let mut m = [0u8; ML];
    let mut n = 0usize;
    for &b in b"\"".iter().chain(name.iter().take(40)).chain(b"\" quit unexpectedly.".iter()) {
        if n < ML {
            m[n] = b;
            n += 1;
        }
    }
    post(Dlg::new(Icon::Stop, b"Program stopped", &m[..n], b"The program was stopped by a fault.\nIts windows have closed.", &[b"OK"]))
}

// ── `tests notice` (M4): the anatomy, the default on the right, Esc, app-modal, the focus rule, the confirm ──

/// Model-only (no `wm` row, no focus change, no power action): returns the `:: DIALOG:` fields' verdicts.
pub fn fixture() -> (bool, bool, bool, bool, u32, bool) {
    let was = HEADLESS.swap(true, Ordering::Relaxed);
    let saved = { let mut g = ST.lock(); (g.cur.take(), g.pend.take(), core::mem::replace(&mut g.win, wm::WIN_NONE), g.deadline) };
    let theft0 = FOCUS_THEFT.load(Ordering::Relaxed);
    // anatomy + default=right
    let d = Dlg::new(Icon::Caution, b"Fixture", b"Bold message", b"informative one\ninformative two", &[b"Cancel", b"OK"]);
    let anatomy = d.icon == Icon::Caution && d.message() == b"Bold message" && d.info_lines() == 2 && d.nb == 2 && d.cancel == Some(0);
    let right = btn_rect(d.default_ix(), d.nb).0 > btn_rect(0, d.nb).0 && btn_rect(d.default_ix(), d.nb).0 + BW + 20 == W;
    // Esc = cancel, Return = default
    let _ = post(d);
    open_pending();
    let esc = route_key(0x1b, true) && LAST.load(Ordering::Relaxed) == 2 && !is_up();
    let _ = post(d);
    open_pending();
    let ret = route_key(b'\r', true) && LAST.load(Ordering::Relaxed) == 1 && !is_up();
    // unfocused: the key is not the dialog's (typing elsewhere is untouched)
    let _ = post(d);
    open_pending();
    let passes = !route_key(b'a', false) && is_up();
    answer(Answer::Cancel);
    // app-modal: the owner's windows are blocked, nobody else's
    let mut s = d;
    s.owner = 0x4242;
    let _ = post(s);
    open_pending();
    let modal = blocks_owner(0x4242) && !blocks_owner(0x4343) && !blocks_owner(0);
    answer(Answer::Cancel);
    // the focus rule: another app's typing keeps focus; the person's pick and the owner's own sheet take it
    let rule = !should_focus(false, 0x4343, 0x4242) && !should_focus(false, 0, 0) && should_focus(true, 0x4343, 0) && should_focus(false, 0x4242, 0x4242);
    let theft = FOCUS_THEFT.load(Ordering::Relaxed) - theft0;
    // the confirm: a fixture power action (acts on nothing), its countdown expires -> proceeds; another is cancelled
    let fired0 = LAST_ACT_FIRED.load(Ordering::Relaxed);
    let up = power_confirm(9) && is_up() && ST.lock().deadline != 0 && ST.lock().cur.map(|d| d.countdown_s) == Some(POWER_COUNTDOWN_S);
    ST.lock().deadline = 1;
    service();
    let expired = !is_up() && LAST.load(Ordering::Relaxed) == 3;
    let _ = power_confirm(9);
    let _ = route_key(0x1b, true);
    let cancelled = !is_up() && LAST.load(Ordering::Relaxed) == 2 && LAST_ACT_FIRED.load(Ordering::Relaxed) == fired0;
    let confirm = up && expired && cancelled;
    {
        let mut g = ST.lock();
        g.cur = saved.0;
        g.pend = saved.1;
        g.win = saved.2;
        g.deadline = saved.3;
    }
    HEADLESS.store(was, Ordering::Relaxed);
    (anatomy && passes, right, esc && ret, modal && rule, theft, confirm)
}

// ── DIALOG2 (rmbp-ledger B404) — every notice SORTED: errors are this alert, information is a toast ──────────
//
// The login screen's Alert window is gone. Every caller that used it (`users::screen_notice` for the paths that
// may not open a window — xHCI, a fault, the store, wincap — and the window-safe Quarry / prtscr / powerui /
// refused Log Out) calls [`notice`], which reads the ONE sorting table [`SORTED`]. Queue-only on every path.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An operation failed or was refused: the alert, app-modal to the owner it concerns.
    Error,
    /// Something happened: a toast (5 s, top right, no focus; TOASTCAP B674).
    Info,
}

/// THE sorting table. An untabled title is INFORMATION (the Trash two-step, Get Info).
pub const SORTED: [(&[u8], Kind); 21] = [
    (crate::fs::mountcache::REFUSED_TITLE.as_bytes(), Kind::Error),
    (b"Quarry", Kind::Error),
    (b"Storage read-only", Kind::Error),
    (b"Saving is paused", Kind::Error), // UNWINDPOISON (SR10338)
    (b"File not saved", Kind::Error), // LNXZEROPAGE (SR10336)
    (b"Accounts are read-only", Kind::Error), // CARDACCOUNTS (SR10438)
    (b"Two disks with UnaOS", Kind::Error), // TWINROOT (SR11118): three lines, not a toast
    (b"UnaOS is installed", Kind::Error), // INSTALLEND (SR11140): stays until it is answered
    (b"Log Out", Kind::Error),
    (b"Update", Kind::Error), // SR10499: a waiting update was refused
    (b"Screenshot saved", Kind::Info),
    (b"USB stick removed", Kind::Info),
    (b"Low Battery", Kind::Info),
    (b"Too many windows", Kind::Info),
    // PATHAUTH3 (SR10269, review dfa26850e C3): a toast would cut these to one line of 52 characters
    (pathauth_core::HOME_CLOSED.title.as_bytes(), Kind::Error),
    (pathauth_core::FILE_CLOSED.title.as_bytes(), Kind::Error),
    (pathauth_core::HOME_ASIDE.title.as_bytes(), Kind::Error),
    (pathauth_core::CARD_IN_USE.title.as_bytes(), Kind::Error),
    // HELDHOME (SR10305): two and three lines each
    (pathauth_core::FILES_ASIDE.title.as_bytes(), Kind::Error),
    (pathauth_core::FILES_ADDED.title.as_bytes(), Kind::Error),
    (pathauth_core::SYSTEM_ASIDE.title.as_bytes(), Kind::Error),
];

/// The sizes `pathauth_core::notice_fits` checks its notices against are this dialog's.
const _: () = assert!(TL == pathauth_core::NOTICE_TITLE && ML == pathauth_core::DIALOG_LINE && IL == pathauth_core::DIALOG_LINES);

pub fn kind_of(title: &[u8]) -> Kind {
    SORTED.iter().find(|e| e.0 == title).map(|e| e.1).unwrap_or(Kind::Info)
}

static TO_DIALOG: AtomicU32 = AtomicU32::new(0);
static TO_TOAST: AtomicU32 = AtomicU32::new(0);

/// The owner (and sheet window) an error concerns: a Quarry refusal is a sheet on the Quarry window.
fn owner_of_error(title: &[u8]) -> (u64, wm::WinId, bool) {
    #[cfg(feature = "quarry")]
    if title == b"Quarry" {
        return (super::quarry::live::OWNER, super::quarry::live::win(), false);
    }
    (0, wm::WIN_NONE, title == b"Log Out") // the refused Log Out: the person's own pick (crystal or `logout`) — it may take focus
}

/// THE notice entry (queue-only: no heap, no `wm`): `text` is up to three `\n` lines. `Program stopped` keeps
/// DIALOG's rule (a dialog only for a program the person launched from the glass), read from the explicit origin.
pub fn notice(title: &[u8], text: &[u8]) -> bool {
    route(title, text, None)
}

/// [`notice`] for what is said once a boot or once ever: Log Out keeps it for `who` (0 = whoever logs in next) until it is
/// answered. The producer says so; the title does not (a failed save says "Storage read-only" too, each time).
pub fn notice_kept(who: u32, title: &[u8], text: &[u8]) -> bool {
    route(title, text, Some(who))
}

fn route(title: &[u8], text: &[u8], keep: Option<u32>) -> bool {
    if title == b"Program stopped" {
        let glass = super::notify::current_is_glass();
        serial_println!("[dialog] program-stopped glass={} -> {}", glass as u8, if glass { "dialog" } else { "toast" });
        return if glass { post_program_stopped(text) } else { super::notify::post(title, text) };
    }
    let kind = kind_of(title);
    if let Some(i) = SORTED.iter().position(|e| e.0 == title) {
        WITHDRAWN.fetch_and(!(1 << i), Ordering::AcqRel); // it is true again
    }
    serial_println!("[notice] route title={} kind={} -> {}", core::str::from_utf8(title).unwrap_or("?"), if kind == Kind::Error { "error" } else { "info" }, if kind == Kind::Error { "dialog" } else { "toast" });
    match kind {
        Kind::Error => {
            TO_DIALOG.fetch_add(1, Ordering::Relaxed);
            let icon = if title == b"UnaOS is installed" || title == b"Two disks with UnaOS" { Icon::System } else { Icon::Caution };
            let mut d = Dlg::new(icon, title, title, text, &[b"OK"]);
            let (owner, sheet, user) = owner_of_error(title);
            d.owner = owner;
            d.sheet_win = sheet;
            d.user = user;
            d.keep = keep;
            post(d)
        }
        Kind::Info => {
            TO_TOAST.fetch_add(1, Ordering::Relaxed);
            super::notify::post(title, text)
        }
    }
}

/// Model-only mode for another module's fixture (the LOGOUT fixture): returns the previous setting.
pub fn headless(on: bool) -> bool {
    HEADLESS.swap(on, Ordering::Relaxed)
}

/// A fixture's look for the dialog it caused, up or pending (model only).
#[cfg(feature = "witness")]
pub fn pending(title: &[u8]) -> bool {
    let g = ST.lock();
    g.cur.iter().chain(g.pend.iter()).any(|d| d.message() == title)
}
/// A fixture sets aside what is up and waiting (`None`), and puts it back.
#[cfg(feature = "witness")]
pub fn aside(back: Option<[Option<Dlg>; 2]>) -> [Option<Dlg>; 2] {
    let mut g = ST.lock();
    let [cur, pend] = back.unwrap_or([None; 2]);
    [core::mem::replace(&mut g.cur, cur), core::mem::replace(&mut g.pend, pend)]
}

/// Open what is pending now (window-safe callers that must see it up at once: the refused Log Out, fixtures).
pub fn open_now() {
    open_pending();
}

/// The dialog on the glass, if any: (title, owner, sheet).
pub fn current() -> Option<([u8; TL], usize, u64, bool)> {
    ST.lock().cur.map(|d| (d.ttl, d.tl as usize, d.owner, d.sheet_win != wm::WIN_NONE))
}

// ── over the login screen (the power row's confirm) ──

/// A dialog raised over the login screen is up: every key and press is its (the screen is modal anyway).
pub fn over_screen() -> bool {
    ST.try_lock().map(|g| g.cur.map(|d| d.screen).unwrap_or(false)).unwrap_or(false)
}

/// The screen's keys while [`over_screen`]: Return / Esc answer; the rest is swallowed (an alert takes no text).
pub fn screen_key(c: u8) -> bool {
    let _ = route_key(c, true);
    true
}

// ── the bus verbs: a ring-3 program raises its OWN alert / sheet / toast ──

static BUS_POSTED: [AtomicU32; 3] = [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)];

/// `BUS_VERB_DIALOG` / `SHEET` / `TOAST` for the kernel-stamped `owner` (the wm key: x86 slot+1, aarch64 asid;
/// `0` = the door). The reply is status-only and immediate; a dialog's ANSWER arrives later as
/// `INPUT_EV_DIALOG_ANSWER` on the owner's input ring. `-16` while another dialog is pending, `-22` malformed.
pub fn bus_fulfil(verb: u8, owner: u64, body: &[u8]) -> i64 {
    let Some(r) = una_abi::dialog_parse(body) else { return -22 };
    let mut name = [0u8; wm::MAX_TITLE];
    let n = if owner != 0 { wm::app_name_of(owner, &mut name) } else { 0 };
    let title: &[u8] = if n == 0 { b"Program" } else { &name[..n] };
    let vw = match verb { una_abi::BUS_VERB_SHEET => "sheet", una_abi::BUS_VERB_TOAST => "toast", _ => "dialog" };
    serial_println!("[dialog] bus verb={} owner={} token={} buttons={}", vw, owner, r.token, r.nb);
    let ix = match verb { una_abi::BUS_VERB_DIALOG => 0, una_abi::BUS_VERB_SHEET => 1, _ => 2 };
    BUS_POSTED[ix].fetch_add(1, Ordering::Relaxed);
    if verb == una_abi::BUS_VERB_TOAST {
        let posted = super::notify::post_program(owner, title, r.message, (r.nb > 0).then(|| (r.buttons[r.nb as usize - 1], r.token, r.nb - 1))); return if posted { 0 } else { -16 }; // REFUSALUI (B468): the default button rides the toast; its press answers the poster
    }
    let mut d = Dlg::new(Icon::Caution, title, r.message, r.info, &r.buttons[..(r.nb.max(1) as usize)]);
    d.owner = owner;
    d.act = Act::Reply(r.token);
    if verb == una_abi::BUS_VERB_SHEET {
        d.sheet_win = front_of(owner);
    }
    if post(d) { 0 } else { -16 }
}

/// The owner's frontmost window (the sheet's anchor), `WIN_NONE` when it has none (the sheet is then free-standing).
fn front_of(owner: u64) -> wm::WinId {
    if owner == 0 {
        return wm::WIN_NONE;
    }
    wm::front_of_owner(owner).unwrap_or(wm::WIN_NONE)
}

static REPLIED: AtomicU32 = AtomicU32::new(0);

/// Deliver a bus dialog's answer to its poster's input ring (by identity, never to the focused slot). `false` = the program
/// that asked (its generation `tg`, VUGF2 B3) has ended; whoever has its slot now is told nothing.
fn reply(owner: u64, tg: u64, token: u8, ix: u8, word: &str) -> bool {
    if gen_of(owner) != tg {
        serial_println!("[dialog] answer={} button={} token={} owner={} refused=poster-ended", word, ix, token, owner);
        return false;
    }
    let ev = una_abi::dialog_answer_pack(token, ix);
    let user = owner != 0 && owner < wm::KERNEL_OWNER_BASE;
    #[cfg(target_arch = "x86_64")]
    let delivered = user && !HEADLESS.load(Ordering::Relaxed) && crate::arch::x86_64::syscall::user_input_push_owner(owner, ev);
    #[cfg(all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra_el0")))]
    let delivered = user && !HEADLESS.load(Ordering::Relaxed) && crate::arch::aarch64::syscall::user_input_push_owner(owner, ev);
    #[cfg(all(target_arch = "aarch64", not(any(feature = "baremetal", feature = "tegra_el0"))))]
    let delivered = { let _ = (user, ev); false };
    REPLIED.fetch_add(1, Ordering::Relaxed);
    serial_println!("[dialog] answer={} button={} token={} owner={} delivered={}", word, ix, token, owner, delivered as u8);
    true
}

/// DIALOG2's model-only proof for `tests notice`: (errors routed to the dialog, information routed to the toast,
/// the three bus verbs each raised their kind and a dialog's answer came back with its token).
pub fn fixture2() -> (u32, u32, u32) {
    let was = HEADLESS.swap(true, Ordering::Relaxed);
    let saved = { let mut g = ST.lock(); (g.cur.take(), g.pend.take(), core::mem::replace(&mut g.win, wm::WIN_NONE), g.deadline) };
    let tsaved = super::notify::fixture_hold();
    // every SORTED row: an error opens the alert (and is answered), information queues a toast
    let (mut errs, mut infos) = (0u32, 0u32);
    for (title, kind) in SORTED.iter() {
        let (d0, t0) = (TO_DIALOG.load(Ordering::Relaxed), super::notify::queued());
        let _ = notice(title, b"fixture line");
        open_pending();
        match kind {
            Kind::Error => {
                let up = matches!(current(), Some((t, n, _, _)) if &t[..n] == *title);
                if up && TO_DIALOG.load(Ordering::Relaxed) == d0 + 1 {
                    errs += 1;
                }
                answer(Answer::Default);
            }
            Kind::Info => {
                if !is_up() && super::notify::queued() == t0 + 1 {
                    infos += 1;
                }
                super::notify::fixture_drain();
            }
        }
    }
    // the three bus verbs: dialog (answered with its token), sheet, toast
    let mut verbs = 0u32;
    let mut b = [0u8; 96];
    let r0 = REPLIED.load(Ordering::Relaxed);
    if let Some(n) = una_abi::dialog_body(9, b"Save changes?", b"fixture", &[b"Don't Save", b"Cancel", b"Save"], &mut b) {
        if bus_fulfil(una_abi::BUS_VERB_DIALOG, 0x4242, &b[..n]) == 0 {
            open_pending();
            let ok = ST.lock().cur.map(|d| d.nb == 3 && d.act == Act::Reply(9) && d.btn(2) == b"Save").unwrap_or(false);
            answer(Answer::Default);
            if ok && REPLIED.load(Ordering::Relaxed) == r0 + 1 && LAST.load(Ordering::Relaxed) == 1 {
                verbs += 1;
            }
        }
        if bus_fulfil(una_abi::BUS_VERB_SHEET, 0x4242, &b[..n]) == 0 {
            open_pending();
            if ST.lock().cur.map(|d| d.owner == 0x4242).unwrap_or(false) && blocks_owner(0x4242) {
                verbs += 1;
            }
            answer(Answer::Cancel);
        }
        let t0 = super::notify::queued();
        if bus_fulfil(una_abi::BUS_VERB_TOAST, 0x4242, &b[..n]) == 0 && super::notify::queued() == t0 + 1 && !is_up() {
            verbs += 1;
        }
        super::notify::fixture_drain();
    }
    let malformed = bus_fulfil(una_abi::BUS_VERB_DIALOG, 0x4242, &[1, 3, b'x']) == -22;
    super::notify::fixture_hold_restore(tsaved);
    {
        let mut g = ST.lock();
        g.cur = saved.0;
        g.pend = saved.1;
        g.win = saved.2;
        g.deadline = saved.3;
    }
    HEADLESS.store(was, Ordering::Relaxed);
    (errs, infos, if malformed { verbs } else { 0 })
}

/// `dialog <alert|sheet|toast> <message>` — the door drives the SAME fulfiller the bus verbs reach (owner 0: the
/// answer is said on the wire, `[dialog] answer=… token=0 owner=0 delivered=0`). The shell runs on the render task
/// (window-safe), so the alert opens at once.
pub fn shell_verb(args: &[&str], console: &mut crate::console::Console) {
    let verb = match args.first().copied().unwrap_or("") {
        "alert" | "dialog" => una_abi::BUS_VERB_DIALOG,
        "sheet" => una_abi::BUS_VERB_SHEET,
        "toast" => una_abi::BUS_VERB_TOAST,
        _ => {
            console.println("usage: dialog <alert|sheet|toast> <message>");
            return;
        }
    };
    let msg = args[1..].join(" ");
    let mut b = [0u8; 192];
    let Some(n) = una_abi::dialog_body(0, msg.as_bytes(), b"raised at the door", &[b"Cancel", b"OK"], &mut b) else {
        console.println("dialog: the message is too long");
        return;
    };
    let st = bus_fulfil(verb, 0, &b[..n]);
    if st == 0 {
        open_pending();
    }
    console.println(&alloc::format!("dialog: {} status={}", args[0], st));
}

/// APPTRUST (B467): the index of the button the last answer resolved to (an `Act::Hook`'s `fn(bool)` only says
/// default-or-not; a three-button ask with Cancel the default reads which of the others was pressed here).
static LAST_IX: AtomicU32 = AtomicU32::new(0);
pub fn last_button() -> u8 {
    LAST_IX.load(Ordering::Relaxed) as u8
}
// ── REFUSALUI (rmbp-ledger B468) — ONE refusal surface; the toast verb's button answers its poster ─────────
//
// A refusal that exists only on the wire is a refusal the person never sees. [`refused`] is THE entry beside
// [`notice`]: `what` names the refusal (the table [`REFUSALS`] sorts it — information is a toast, a refusal the
// person caused is the alert, app-modal), `why` is the wire's own words. Once: the same `(what, why)` twice in a
// row is said on the wire and shown once. Queue-only (try_lock, no `wm`), safe from the VFS and the boot path.
//
// REASK (rmbp-ledger B681, R130 law 2): "once" outlives the boot. A refusal's one answer is OK, so reaching the glass
// IS the answer: it is recorded in Principia's store (`prefs::decide`, `system.decisions.<refusal_domain>.<key>`,
// subject = `why`) when it is queued, and consulted first (`prefs::decided_quiet`, try_lock only): `[refusal] what=
// why= -> remembered`. Settings > Privacy's Revoke shows it again.

/// OPENERTRUST (B447): a file's `una:preferred` named a program that is not a registrant of its type.
pub const WHAT_OPENER: &[u8] = b"Opener refused";
/// FWPIN (B455): a Wi-Fi microcode image failed its layout or its pin.
pub const WHAT_FIRMWARE: &[u8] = b"Wi-Fi firmware refused";
/// SECREVIEW F2 today, ROOTACL (B456) at its fold: a write to the root volume's system trees.
pub const WHAT_SYSTEM_FILES: &[u8] = b"System files are protected";

/// THE refusal table: `(what, kind, the person caused it)`. An untabled `what` is information (a toast).
pub const REFUSALS: [(&[u8], Kind, bool); 3] = [
    (WHAT_OPENER, Kind::Error, true),
    (WHAT_FIRMWARE, Kind::Info, false),
    (WHAT_SYSTEM_FILES, Kind::Error, false),
];

static REF_LAST: crate::sync::Mutex<([u8; 96], usize)> = crate::sync::Mutex::new(([0; 96], 0));
static REF_ALERTS: AtomicU32 = AtomicU32::new(0);
static REF_TOASTS: AtomicU32 = AtomicU32::new(0);

/// REASK (B681): the decision domain a refusal `what` records under (`prefs::decide`).
pub fn refusal_domain(what: &[u8]) -> &'static str {
    use crate::prefs::decide;
    if what == WHAT_OPENER {
        decide::OPENER
    } else if what == WHAT_FIRMWARE {
        decide::FIRMWARE
    } else if what == WHAT_SYSTEM_FILES {
        decide::SYSFILES
    } else {
        decide::NOTICE
    }
}

/// Show a refusal: the alert (an error the person caused, or one the table sorts as an error) or a toast.
/// Returns `true` when something was queued for the glass (`false`: a repeat, remembered, or the queue was full).
pub fn refused(what: &[u8], why: &[u8]) -> bool {
    refused_by(what, why, 0)
}

/// [`refused`], app-modal to `owner` (SMALLFIX5 B480 item 4: the slot that caused it — ROOTACL's writer — not owner 0;
/// `0` = free-standing). A toast has no owner.
pub fn refused_by(what: &[u8], why: &[u8], owner: u64) -> bool {
    let (kind, user) = REFUSALS.iter().find(|e| e.0 == what).map(|e| (e.1, e.2)).unwrap_or((Kind::Info, false));
    let (dom, who) = (refusal_domain(what), core::str::from_utf8(why).unwrap_or("?"));
    if crate::prefs::decided_quiet(dom, who, "-").is_some() {
        serial_println!("[refusal] what={} why={} -> remembered owner={} (REASK B681: said once; Settings > Privacy revokes)", core::str::from_utf8(what).unwrap_or("?"), who, owner);
        return false;
    }
    let mut key = [0u8; 96];
    let mut kn = 0;
    for &b in what.iter().chain(b"\x1f".iter()).chain(why.iter()).take(key.len()) {
        key[kn] = b;
        kn += 1;
    }
    let repeat = match REF_LAST.try_lock() {
        Some(mut g) => {
            let same = g.1 == kn && g.0[..kn] == key[..kn];
            *g = (key, kn);
            same
        }
        None => false,
    };
    let to = if repeat { "repeat" } else if kind == Kind::Error { "alert" } else { "toast" };
    serial_println!("[refusal] what={} why={} -> {} owner={}", core::str::from_utf8(what).unwrap_or("?"), core::str::from_utf8(why).unwrap_or("?"), to, owner);
    if repeat {
        return false;
    }
    match kind {
        Kind::Error => {
            REF_ALERTS.fetch_add(1, Ordering::Relaxed);
            let mut d = Dlg::new(Icon::Caution, what, what, why, &[b"OK"]);
            d.user = user;
            d.owner = owner;
            LAST_REF_OWNER.store(owner, Ordering::Relaxed);
            d.keep = Some(super::notify::person()); // recorded as seen once it is queued: their next login shows it
            let p = post(d);
            if p {
                crate::prefs::decide(dom, who, "-", "seen"); // REASK (B681): its one answer (OK), kept
            }
            p
        }
        Kind::Info => {
            REF_TOASTS.fetch_add(1, Ordering::Relaxed);
            let p = super::notify::post(what, why);
            if p {
                crate::prefs::decide(dom, who, "-", "seen"); // REASK (B681): FWPIN's toast, said once
            }
            p
        }
    }
}

/// REASK (B681): drop the decision a refusal `(what, why)` recorded (a fixture's own legs; Settings revokes by key).
fn forget_refusal(what: &[u8], why: &[u8]) {
    let k = crate::prefs::decision_key(refusal_domain(what), core::str::from_utf8(why).unwrap_or("?"));
    if crate::prefs::decisions().iter().any(|d| d.key == k) {
        let _ = crate::prefs::revoke(&k);
    }
}

/// REASK (B681): `tests reask`'s refusal legs — one per refusal domain, the fixture's own `why`.
#[cfg(feature = "witness")]
pub const REASK_LEGS: [(&[u8], &[u8]); 3] = [
    (WHAT_OPENER, b"preferred=/apps/REASK.ELF refused=reask-fixture"),
    (WHAT_SYSTEM_FILES, b"write id=0 principal=reask-fixture reason=system-owned"),
    (WHAT_FIRMWARE, b"reask-ucode reason=reask-fixture"),
];

/// REASK (B681): raise each [`REASK_LEGS`] refusal once, headless, as a fresh boot would (the router's RAM repeat memory
/// cleared first: only the store may remember). Returns the legs that reached the glass (bit i = leg i); an alert is
/// answered. Saves and restores the glass's dialogs and toasts as `tests refusalui` does.
#[cfg(feature = "witness")]
pub fn reask_refusals() -> u32 {
    let was = HEADLESS.swap(true, Ordering::Relaxed);
    let saved = { let mut g = ST.lock(); (g.cur.take(), g.pend.take(), core::mem::replace(&mut g.win, wm::WIN_NONE), g.deadline) };
    let tsaved = super::notify::fixture_hold();
    let rsaved = REF_LAST.lock().1;
    let mut shown = 0u32;
    for (i, (what, why)) in REASK_LEGS.iter().enumerate() {
        REF_LAST.lock().1 = 0;
        if refused(what, why) {
            shown |= 1 << i;
            open_pending();
            if is_up() {
                answer(Answer::Default);
            }
        }
    }
    super::notify::fixture_drain();
    super::notify::fixture_hold_restore(tsaved);
    {
        let mut g = ST.lock();
        g.cur = saved.0;
        g.pend = saved.1;
        g.win = saved.2;
        g.deadline = saved.3;
    }
    REF_LAST.lock().1 = rsaved;
    HEADLESS.store(was, Ordering::Relaxed);
    shown
}

/// REASK (B681): the [`REASK_LEGS`] decisions leave the store.
#[cfg(feature = "witness")]
pub fn reask_forget() {
    for (what, why) in REASK_LEGS.iter() {
        forget_refusal(what, why);
    }
}

/// NOTIFY's `ACT_ANSWER`: the TOAST verb's button was pressed — the poster gets `INPUT_EV_DIALOG_ANSWER` on its own
/// ring (by identity, never the focused slot), exactly as an alert's answer.
pub fn toast_answer(owner: u64, tg: u64, token: u8, ix: u8) -> bool {
    reply(owner, tg, token, ix, "ok")
}

/// `tests refusalui` (R80: run only when asked; model-only, headless):
/// `:: REFUSALUI: opener=alert toast_action=answered fwpin=toast rootacl=alert -> PASS :: repeat=<once|why> queued=<n>`.
pub fn refusalui_selftest() {
    // REASK (B681): the legs' refusals were recorded as decisions by an earlier run — the fixture starts and ends without them.
    const OWN: [(&[u8], &[u8]); 3] = [(WHAT_OPENER, b"preferred=/apps/EVIL.ELF refused=not-a-registrant"), (WHAT_SYSTEM_FILES, b"attr-set path=/system/types refused=system-tree principal=anon"), (WHAT_FIRMWARE, b"b43-ucode reason=unpinned")];
    for (w, y) in OWN.iter() {
        forget_refusal(w, y);
    }
    let was = HEADLESS.swap(true, Ordering::Relaxed);
    let saved = { let mut g = ST.lock(); (g.cur.take(), g.pend.take(), core::mem::replace(&mut g.win, wm::WIN_NONE), g.deadline) };
    let tsaved = super::notify::fixture_hold();
    let rsaved = REF_LAST.lock().1;
    REF_LAST.lock().1 = 0;
    // an alert leg: `what` is up as an app-modal alert, answered
    let alert_leg = |what: &[u8], why: &[u8]| -> &'static str {
        let a0 = REF_ALERTS.load(Ordering::Relaxed);
        if !refused(what, why) {
            return "not-posted";
        }
        open_pending();
        let up = matches!(current(), Some((t, n, _, _)) if &t[..n] == &what[..what.len().min(TL)]); // UIREDS26 (B589): the title as `Dlg::new` stores it (cut at TL; WHAT_SYSTEM_FILES is 26 B)
        answer(Answer::Default);
        if up && REF_ALERTS.load(Ordering::Relaxed) == a0 + 1 { "alert" } else { "FAIL" }
    };
    let opener = alert_leg(WHAT_OPENER, b"preferred=/apps/EVIL.ELF refused=not-a-registrant");
    let rootacl = alert_leg(WHAT_SYSTEM_FILES, b"attr-set path=/system/types refused=system-tree principal=anon");
    // fwpin: information — a toast, no alert
    // UIREDS26 (B589): the router's OWN toast count, not `notify::queued()` — NOTIFY's live pass drains that queue
    // (`notify::drain`) between two reads, which read as a second showing.
    let t0 = REF_TOASTS.load(Ordering::Relaxed);
    let fwpin = if refused(WHAT_FIRMWARE, b"b43-ucode reason=unpinned") && REF_TOASTS.load(Ordering::Relaxed) == t0 + 1 && !is_up() { "toast" } else { "FAIL" };
    // once: the same refusal again shows nothing
    let repeat = if !refused(WHAT_FIRMWARE, b"b43-ucode reason=unpinned") && REF_TOASTS.load(Ordering::Relaxed) == t0 + 1 { "once" } else { "SHOWN-TWICE" };
    super::notify::fixture_drain();
    // the TOAST verb: its queued entry carries the button; NOTIFY's press answers the poster with the token
    let mut toast_action = "FAIL";
    let mut b = [0u8; 96];
    if let Some(n) = una_abi::dialog_body(7, b"Saved", b"fixture", &[b"Undo"], &mut b) {
        let (q0, r0) = (super::notify::queued(), REPLIED.load(Ordering::Relaxed));
        if bus_fulfil(una_abi::BUS_VERB_TOAST, 0x4242, &b[..n]) == 0 && super::notify::queued() == q0 + 1 && !is_up() {
            // the button's press, as `POST_ACT` runs it: the post's own stored action
            let n = super::notify::fixture_take().pop();
            let pressed = n.is_some_and(|n| n.act == super::notify::ACT_ANSWER && n.has_button() && { super::notify::run_action(&n); true });
            if pressed && REPLIED.load(Ordering::Relaxed) == r0 + 1 {
                toast_action = "answered";
            }
        }
        super::notify::fixture_drain();
    }
    let queued = super::notify::queued();
    super::notify::fixture_hold_restore(tsaved);
    {
        let mut g = ST.lock();
        g.cur = saved.0;
        g.pend = saved.1;
        g.win = saved.2;
        g.deadline = saved.3;
    }
    REF_LAST.lock().1 = rsaved;
    HEADLESS.store(was, Ordering::Relaxed);
    for (w, y) in OWN.iter() {
        forget_refusal(w, y);
    }
    let pass = opener == "alert" && toast_action == "answered" && fwpin == "toast" && rootacl == "alert" && repeat == "once";
    serial_println!(
        ":: REFUSALUI: opener={} toast_action={} fwpin={} rootacl={} -> {} :: repeat={} queued={}",
        opener, toast_action, fwpin, rootacl, if pass { "PASS" } else { "FAIL" }, repeat, queued
    );
}

/// SMALLFIX5 (B480): the owner the last refusal alert was posted for (`tests smallfix5` reads it after a headless leg).
static LAST_REF_OWNER: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// The owner of the last refusal alert posted.
pub fn last_refusal_owner() -> u64 {
    LAST_REF_OWNER.load(Ordering::Relaxed)
}

/// SMALLFIX5 (B480) item 4: the owner app of the slot running the caller now (the writer, in a syscall) — x86: the live
/// CR3's slot; `0` elsewhere (free-standing, as before).
pub fn caller_owner() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        crate::arch::memory::current_slot().map(|s| wm::owner_of_launch(s as u64)).unwrap_or(0)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        0
    }
}

// ── TOASTCAP (rmbp-ledger B674) — §3.8 over every view: one primary, Return accepts, Escape cancels ─────────

/// Every caller's button row (labels left to right, the default LAST), as `Dlg::new` receives it: `post_program_stopped`
/// and `notice`'s errors, PANICSCREEN, `power_confirm` (Restart; Shut Down and Log Out are the same row), the dock's
/// Empty Trash, TEXTEDIT's close sheet (the bus verbs' three-button fixture too), APPTRUST's Open With.
const VIEWS: [(&[u8], &[&[u8]]); 6] = [
    (b"Program stopped", &[b"OK"]),
    (b"Previous session stopped", &[b"OK", b"Show log"]),
    (b"UnaOS", &[b"Cancel", b"Restart"]),
    (b"Trash", &[b"Cancel", b"Empty Trash"]),
    (b"Text Editor", &[b"Don't Save", b"Cancel", b"Save"]),
    (b"Open With", &[b"Copy to Apps", b"Open", b"Cancel"]),
];

/// One view through the real paint and key route (model-only): `(primary, return_ok, esc_ok)`. `raise` posts the
/// view (`true` when it is up); Return must answer the default (`LAST` 1, the default's index), Escape the cancel
/// button (`LAST` 2, its index) or, with no cancel button, dismiss the alert.
fn view_leg(d: &Dlg, raise: &dyn Fn() -> bool) -> (u32, bool, bool) {
    paint(d, d.countdown_s);
    let primary = PRIMARY.load(Ordering::Relaxed);
    let ret = raise() && is_up() && route_key(b'\r', true) && !is_up() && LAST.load(Ordering::Relaxed) == 1 && LAST_IX.load(Ordering::Relaxed) == d.default_ix() as u32;
    let esc = raise() && is_up() && route_key(0x1b, true) && !is_up() && match d.cancel {
        Some(c) => LAST.load(Ordering::Relaxed) == 2 && LAST_IX.load(Ordering::Relaxed) == c as u32,
        None => LAST.load(Ordering::Relaxed) == 1,
    };
    (primary, ret, esc)
}

/// `tests toastcap` (B674): every caller's button row has one primary, Return accepts, Esc dismisses. (Its card half is the
/// desktop program's: `notice_core`'s host tests and `tests elessar`.)
pub fn toastcap_selftest() {
    let (dialogs, primary_max, ret, esc) = toastcap_leg();
    let ok = dialogs > 0 && primary_max == 1 && ret && esc;
    let w = |b: bool| if b { "ok" } else { "FAIL" };
    serial_println!(":: TOASTCAP: dialogs={} primary_max={} return={} esc={} -> {} ::", dialogs, primary_max, w(ret), w(esc), if ok { "PASS" } else { "FAIL" });
}

/// `tests toastcap`'s dialog half: `(views, primary_max, return_ok, esc_ok)`, primary_max read as 0 when a view
/// painted none (every view must paint exactly one). Headless; the glass's dialog is set aside and put back.
pub fn toastcap_leg() -> (usize, u32, bool, bool) {
    let was = HEADLESS.swap(true, Ordering::Relaxed);
    let saved = { let mut g = ST.lock(); (g.cur.take(), g.pend.take(), core::mem::replace(&mut g.win, wm::WIN_NONE), g.deadline) };
    let fired0 = LAST_ACT_FIRED.load(Ordering::Relaxed);
    let (mut n, mut pmax, mut pmin, mut ret, mut esc) = (0usize, 0u32, u32::MAX, true, true);
    let mut tally = |r: (u32, bool, bool)| {
        n += 1;
        pmax = pmax.max(r.0);
        pmin = pmin.min(r.0);
        ret &= r.1;
        esc &= r.2;
    };
    for (title, btns) in VIEWS.iter() {
        let d = Dlg::new(Icon::Caution, title, b"TOASTCAP fixture", b"one primary, Return, Escape", btns);
        tally(view_leg(&d, &|| { let p = post(d); open_pending(); p }));
    }
    // the real power confirm (kind 9 acts on nothing) and the real bus dialog (headless: the reply is said, not delivered)
    let _ = power_confirm(9);
    let cur = ST.lock().cur; // the guard drops here: `answer` takes ST
    if let Some(d) = cur {
        answer(Answer::Cancel);
        tally(view_leg(&d, &|| power_confirm(9)));
    }
    let mut b = [0u8; 96];
    if let Some(len) = una_abi::dialog_body(7, b"TOASTCAP bus", b"fixture", &[b"Don't Save", b"Cancel", b"Save"], &mut b) {
        if bus_fulfil(una_abi::BUS_VERB_DIALOG, 0x4242, &b[..len]) == 0 {
            open_pending();
            let cur = ST.lock().cur;
            if let Some(d) = cur {
                answer(Answer::Cancel);
                tally(view_leg(&d, &|| { let p = bus_fulfil(una_abi::BUS_VERB_DIALOG, 0x4242, &b[..len]) == 0; open_pending(); p }));
            }
        }
    }
    let acted = LAST_ACT_FIRED.load(Ordering::Relaxed) != fired0; // kind 9 never fires: a change is a fixture fault
    {
        let mut g = ST.lock();
        g.cur = saved.0;
        g.pend = saved.1;
        g.win = saved.2;
        g.deadline = saved.3;
    }
    HEADLESS.store(was, Ordering::Relaxed);
    serial_println!("[dialog] toastcap views={} primary_min={} primary_max={} return={} esc={}", n, if pmin == u32::MAX { 0 } else { pmin }, pmax, ret as u8, esc as u8);
    (n, if pmin == 1 { pmax } else { 0 }, ret && !acted, esc && !acted)
}

// ── TEXTSCALE3 (rmbp-ledger B849) — the dialog reflows with the text size ───────────────────────────────────────────
// The message, the informative lines and the button labels draw the UI face; their bands sat on a constant 16 px
// rhythm. Each band now grows by what the UI line grew (`theme::metrics().grow`, TEXTSCALE's one reader) and the
// window's height follows (`h_at`), set at open and RE-SEATED live (TEXTSCALERESEAT B880): the open reserves the
// surface for the dialog's LARGEST height (`h_at` at the cap, `DLG_CAP`) and names that capacity at create, and
// `font_follow` repaints at the new `h_at` and asks `wm::resize_kernel_row` for it; past the capacity the door refuses and
// the dialog keeps its height. The default size draws the constants.

/// The height the open dialog was laid out at (`h_at`, stored at open).
static DLG_H: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(H0);
/// The text epoch the open dialog was painted at (`font_follow`).
static DLG_SEEN: AtomicU32 = AtomicU32::new(0);
/// Repaints a restyle gave the open dialog.
static TS_FRAMES: AtomicU32 = AtomicU32::new(0);

/// A band top `y` at the default size with `k` text bands above it, grown by what the UI line grew per band.
fn gy(y: usize, k: usize) -> usize {
    let m = theme::metrics();
    (0..k).fold(y, |a, _| m.grow(a))
}

/// The dialog's height at text metrics `m`: the message, three informative lines, the countdown and the button row.
fn h_at(m: theme::TextMetrics) -> usize {
    (0..6).fold(H0, |a, _| m.grow(a))
}

/// Text clipped at the logical `clip` (a button's caption stays inside its box).
fn text_to(px: &mut [u32], x: usize, y: usize, s: &[u8], ink: u32, clip: usize) {
    let _ = metrics::text(px, metrics::size(W), metrics::size(H()), clip.min(W), x, y, s, ink, false, crate::video::text::Face::Ui);
}

/// The faces as the dialog was last painted: a restyle moves this, and so does a word that fell to the bitmap face
/// because the font lock was busy (FONTLOCKBUSY, SR10546).
fn face_seen() -> u32 {
    super::text::epoch() ^ (super::text::contended() as u32) << 12
}

/// The service pass: when the faces were restyled since the open dialog was painted, paint it once more.
fn font_follow(d: &Dlg, win: wm::WinId, shown: u32) {
    let e = face_seen();
    if win == wm::WIN_NONE || DLG_SEEN.swap(e, Ordering::Relaxed) == e {
        return;
    }
    if rescaled(d, win, shown) { return; } let h = h_at(theme::metrics());
    let old = DLG_H.load(Ordering::Relaxed);
    if h != old && h <= DLG_CAP.load(Ordering::Relaxed) {
        // TEXTSCALERESEAT (B880): lay out at the new height, then ask wm for it; refused -> back to the kept height.
        DLG_H.store(h, Ordering::Relaxed);
        paint(d, shown);
        if wm::resize_kernel_row(win, metrics::size(W), metrics::size(h)) == Some(true) {
            RESEATS.fetch_add(1, Ordering::Relaxed);
            if h < old {
                band_clear(h);
            }
        } else {
            DLG_H.store(old, Ordering::Relaxed);
            paint(d, shown);
        }
    } else {
        paint(d, shown);
    }
    let _ = wm::present(win);
    TS_FRAMES.fetch_add(1, Ordering::Relaxed);
}

/// `tests textscale`: the dialog's height at the live metrics and whether its bands stack without overlap — the
/// message over the first informative line, the third line and the countdown over the buttons, a button holding the
/// line, an informative pitch holding the line.
#[cfg(feature = "witness")]
pub fn textscale_rows() -> (usize, bool) {
    let m = theme::metrics();
    let lh = metrics::lcell_h(crate::video::text::Face::Ui);
    let h = h_at(m);
    let info0 = gy(48, 1);
    let last = info0 + 3 * m.grow(18) + lh;
    let ok = 22 + lh <= info0 && m.grow(18) >= lh && BH() >= lh && last <= h.saturating_sub(20 + BH());
    (h, ok)
}

// ── TEXTSCALERESEAT (rmbp-ledger B880; BP-video-40) — TAIL-APPENDED: the open dialog re-seats at a text step ─────────
// The open reserves the leaked surface ONCE for the dialog's LARGEST height (`cap_h`: `h_at` at the cap metrics, never
// below the live one) and names that capacity as the row's `surf_len`; every later `surf()` is a no-alloc slice of it,
// so the surface is never re-allocated under the live row. The band below `H()` holds the window's own surface colour,
// so a user edge-drag that grows the row into its capacity shows that colour, never a stale band.

/// The height the open dialog's surface was reserved for (logical px; `cap_h` at open).
static DLG_CAP: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(H0);
/// Re-seats the door accepted (the `tests textscale` leg reads deltas).
static RESEATS: AtomicU32 = AtomicU32::new(0);

/// The dialog's largest height: `h_at` at the cap the restyle published (else the live panel's `cap_now`), never below
/// the live `h_at`.
fn cap_h() -> usize {
    let m = theme::metrics();
    let cap = if m.cap_css > 0 { m.cap_css } else { crate::video::text::textscale::cap_now().max(0) as u32 };
    let top = theme::TextMetrics { line: crate::video::text::textscale::line_at(cap, crate::video::dpi::s2()), cap_css: cap };
    h_at(m).max(h_at(top))
}

/// The open, before the row exists: record the capacity, reserve the surface for it, and fill the band below `H()`.
fn seat_open() {
    DLG_CAP.store(cap_h(), Ordering::Relaxed); DLG_S2.store(crate::video::dpi::s2(), Ordering::Relaxed);
    band_clear(H());
}

/// Fill the capacity surface from logical row `from` to `DLG_CAP` with the window's surface colour.
fn band_clear(from: usize) {
    let cap = DLG_CAP.load(Ordering::Relaxed);
    let px = metrics::login_surf(&SURF_AT, metrics::size(W) * metrics::size(cap));
    metrics::fill(px, metrics::size(W), 0, from, W, cap.saturating_sub(from), theme::surface_window());
}

/// `tests textscale`: (re-seats so far, the row's height, the height the live text size wants), source px; `None` when
/// no dialog row is up.
#[cfg(feature = "witness")]
pub fn reseat_probe() -> Option<(u32, usize, usize)> {
    let win = ST.lock().win;
    if win == wm::WIN_NONE {
        return None;
    }
    let i = wm::info(win)?;
    Some((RESEATS.load(Ordering::Relaxed), i.h, metrics::size(h_at(theme::metrics()))))
}

// ── TEXTSCALERESEAT2 (rmbp-ledger B886; BP-video-40) — TAIL-APPENDED: the dialog follows a user drag and a dpi step ─────
// M1: a user edge-drag (wm's `resize_begin`/`rs_solve`, capped at the row's `surf_len` = `DLG_CAP`) changes the row's
// height; `service` -> `drag_follow` reads `wm::info().h` and re-lays the dialog to it, within `[h_at, DLG_CAP]`; after
// the gesture a height off the logical grid or below the content is asked back through B880's door. M2: a dpi-scale
// change since `seat_open` cannot re-seat in place (the row's stride is fixed at create), so the reseat re-mints the row
// while it is NOT live: close it (drained), re-reserve the capacity at the new scale, create it where it stood.

/// The scale (`dpi::s2`) the open dialog's surface was reserved at (`seat_open`).
static DLG_S2: AtomicU32 = AtomicU32::new(0);
/// Re-lays a user drag gave the open dialog.
static DRAGS: AtomicU32 = AtomicU32::new(0);
/// Not-live re-mints a dpi step gave the open dialog.
static RESCALES: AtomicU32 = AtomicU32::new(0);

/// The service pass: when the row's height is not the one the dialog laid out at (a user drag), re-lay to it.
fn drag_follow(d: &Dlg, shown: u32) {
    let Some(win) = ST.try_lock().map(|g| g.win) else { return };
    if win == wm::WIN_NONE {
        return;
    }
    let Some(i) = wm::info(win) else { return };
    let old = DLG_H.load(Ordering::Relaxed);
    if i.h == metrics::size(old) {
        return;
    }
    let cap = DLG_CAP.load(Ordering::Relaxed);
    let dragged = metrics::to_logical(i.h);
    let h = dragged.clamp(h_at(theme::metrics()).min(cap), cap);
    let live = wm::drag_active() == win;
    if live && h != dragged {
        return; // below the content floor mid-gesture: snapped after the release
    }
    DLG_H.store(h, Ordering::Relaxed);
    paint(d, shown);
    if !live && metrics::size(h) != i.h && wm::resize_kernel_row(win, i.w, metrics::size(h)) != Some(true) {
        DLG_H.store(old, Ordering::Relaxed);
        paint(d, shown);
        let _ = wm::present(win);
        return;
    }
    if h < old {
        band_clear(h);
    }
    DRAGS.fetch_add(1, Ordering::Relaxed);
    let _ = wm::present(win);
}

/// The reseat's first question: did the dpi scale move since `seat_open`? `false` = no (re-seat in place). `true` = the
/// row was re-minted at the new scale (closed, the capacity re-reserved while no row is live, created where it stood).
fn rescaled(d: &Dlg, win: wm::WinId, shown: u32) -> bool {
    let (a, b) = (DLG_S2.load(Ordering::Relaxed), crate::video::dpi::s2());
    if a == b {
        return false;
    }
    let Some(i) = wm::info(win) else { return false };
    let focused = wm::focus_asid() == OWNER;
    ST.lock().win = wm::WIN_NONE;
    wm::clear_modal_top(win);
    wm::close(win);
    DLG_H.store(h_at(theme::metrics()), Ordering::Relaxed);
    seat_open();
    paint(d, shown);
    let (sw, sh, cap) = (metrics::size(W), metrics::size(H()), DLG_CAP.load(Ordering::Relaxed));
    let new = wm::create_at_native(OWNER, surf().as_mut_ptr() as usize, sw * metrics::size(cap) * 4, sw as u32, sh as u32, (sw * 4) as u32, bar_title(d), i.x, i.y); metrics::leaked_surf_retire(&SURF_AT, "dialog");
    if new != wm::WIN_NONE {
        if d.screen {
            wm::set_modal_top(new);
            let _ = wm::raise_one(new);
        }
        ST.lock().win = new;
        if focused {
            wm::focus_changed(OWNER);
        }
        let _ = wm::present(new);
    }
    RESCALES.fetch_add(1, Ordering::Relaxed);
    TS_FRAMES.fetch_add(1, Ordering::Relaxed);
    serial_println!("[textscale] rescale win=dialog s2={}->{} old={} new={} cap={}", a, b, win, new, cap);
    true
}

/// `tests textscale`: (the dialog's row, its capacity, the height it laid out at), source px; `None` when no row is up.
#[cfg(feature = "witness")]
pub fn drag_probe() -> Option<(wm::WinId, usize, usize)> {
    let win = ST.lock().win;
    if win == wm::WIN_NONE {
        return None;
    }
    Some((win, metrics::size(DLG_CAP.load(Ordering::Relaxed)), metrics::size(DLG_H.load(Ordering::Relaxed))))
}

/// SR10302: the root's place holds another disk and was refused, so every file fails: say why, once per verdict. Waits
/// while another alert is up, so it is not lost.
fn root_refused_notice() {
    use crate::fs::mountcache as mc;
    if mc::refused_untold() && !is_up() {
        let mut text = [0u8; 80];
        let mut n = 0;
        for part in [mc::REFUSED_TEXT[0], "\n", mc::REFUSED_TEXT[1]] {
            text[n..n + part.len()].copy_from_slice(part.as_bytes());
            n += part.len();
        }
        if notice(mc::REFUSED_TITLE.as_bytes(), &text[..n]) {
            mc::refused_told();
        }
    }
}
