// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! LOGIN M3 — the login screen (`login` knob, RULINGS R51). SINCE LOGIN13 (R63) THE DESKTOP DOES NOT
//! BOOT TO IT: the machine boots to the ROOT desktop (`fs::users::boot_session`), and the screen opens
//! at the root session's Log Out ([`reopen_after_logout`]) and after every Log Out from then on. A successful
//! login opens the session under `user:<name>` (`fs::users::login`, which also makes `/home/<name>`),
//! and Log Out (M4: the crystal menu's own row, `crystal::Verb::LogOut`) returns to it, where a second
//! login opens a NEW session under the same or another principal. Self-drawn, the Mac model: a name field, a
//! password field, Enter = log in — in the shape of `video/instgui.rs`: one cached-RAM surface, one
//! `wm` window, and every key route in `main.rs` offers the key to [`consume_key`] BEFORE its own
//! serial echo and before the console's `handle_key`, so while the screen is up the keyboard belongs
//! to it: the shell gets nothing and NO TYPED BYTE REACHES THE WIRE (a password is typed here).
//!
//! ONE OS: declared from `video/crystal.rs`'s tail under the same gate as the crystal (x86 `wc` or
//! aarch64 `desktop_firmware`); no board name, no `target_arch` of its own. The routes reach it through
//! `fs::users::screen_key` / `screen_open_once`, which are `false`/no-op where no desktop is built.
//!
//! The screen creates nobody (LOGIN13 M1, R63: *"this is more an installer thing anyway"*): root adds a
//! user with the `adduser` shell verb, and an empty store has nobody for the form to verify — the root
//! session's Log Out is refused until a user exists (M3). R24: Esc does nothing here — it dismisses
//! menus only, and this is not a menu; it never closes an app window. Tab moves between the two fields
//! of ONE form (a form control inside one window, not the retired window focus-cycle).
//!
//! LOGIN14 (R65, 2026-09-24) — THE SAME WINDOW IS THE SET-PASSWORD SCREEN. A row whose password is not
//! chosen yet (`users::KDF_UNSET`: root's row at the first boot-to-root, a row `adduser` made) is asked for
//! it HERE, twice, and the pair is written through `users::set_first_password` — which refuses a row that
//! already has one, so this face can only ever choose a first password. Two entries: [`open_set_password`]
//! from the boot (root's; the screen closes back onto the root desktop) and from [`submit`] when the name
//! typed at the login form is an unset user's (the screen switches form in place and, once the password is
//! written, logs that user in). `root` typed at the login form is denied: root is reached by booting (R63)
//! until the screen can check root's row (R64, owed). The form is one `State` and one `Focus` more, the
//! layout stays behind the ONE accessor ([`ctl_rect`], now told which form it is drawing).
//!
//! HEADLESS: where `wm` can name no surface (`spawn_geometry` = None), or under the fixture, the screen
//! runs its state machine without a window — the fixture drives it through the same [`consume_key`]
//! the routes call and the witness says `window=no`. The fixture NEVER opens a window: on the shared
//! QEMU ladder a window and a console-present suspend mid-battery would perturb the compositor legs,
//! so the drawing is proven on the glass and the state machine on the ladder — with the ONE exception
//! the CLOSE leg below states and pays for, because a claim about a `wm` ROW cannot be proven without
//! one.
//!
//! LOGINCLOSE (SO36's card-blocker half) — **THE SCREEN CANNOT BE CLOSED BY THE POINTER, AND THAT IS
//! A PROPERTY OF THE ROW, NOT OF A ROUTE.** The screen's three pieces of state — the `wm` row
//! ([`WIN`]), [`FORM`]`.state`, and `fbcon`'s console-present suspension — are set together by
//! [`open`] and cleared together by [`take_down`]. Anything that moves ONE of them alone leaves the
//! machine with no login screen drawn, no console presented and every keystroke still swallowed by
//! [`consume_key`]: dead to the user, on the first thing anyone sees. The obvious such thing is a
//! CLOSE BOX — `wm::close` runs `winid_holders_clear`, which resets [`WIN`] to `WIN_NONE` and touches
//! neither of the other two.
//!
//! So the screen is minted in the SHELL/DESKTOP owner band ([`OWNER`] = 0) — the same band the desktop
//! itself is in — and that band is refused BOTH halves of a pointer close:
//!  * `wm::controls` returns `None` for `owner_asid == 0` (`video/wm.rs`, *"the shell/desktop row
//!    (CLICK-SHELL), which `hit_test` never names at all"*), so `control_disc` — the ONE accessor the
//!    painter and `control_hit` share — has no slot to offer and NO control cluster is drawn: no close
//!    disc, no minimise, no zoom. The caption is still drawn; there are simply no buttons.
//!  * `wm::hit_test` skips `owner_asid == 0` rows outright, so the routers' second question
//!    (`close_box_hit` / `control_hit`, asked ONLY after `hit_test` has named an id — x86's
//!    `wc_click_route_at`, aarch64's `wc_click_route`) is never asked about this row at all. Neither
//!    is the title-bar drag, the raise, or the minimise.
//!
//! That property was TRUE and UNWRITTEN at 80070464 — inherited from `instgui.rs:480`, which mints its
//! modal the same way — and an unwritten load-bearing property is one edit from deletion (LAWS §5:
//! *"an undocumented true property is load-bearing and deletable at once: write the contract down"*).
//! It is written here, it is named at the create site, and it is MEASURED every witness boot by the
//! fixture's CLOSE leg against an ARMED CONTROL ROW that differs from the screen's row in exactly one
//! argument — the owner — so "no close box" is a verdict about the BAND and not about the fixture's
//! arithmetic.
//!
//! And the belt, because what matters is the invariant and not the one route that would have broken
//! it: [`heal_if_row_gone`] runs at the head of every key offer. If the row is gone while the form is
//! still `Open` — a close from ANY route, present or future, including one that reaches `wm::close`
//! without a pointer ever passing through `hit_test` — the screen is put back before the key is read,
//! and the three pieces are coherent again. It is a repair-on-use check and NOT a reopen latch:
//! nothing is queued, nothing is re-minted from a remembered id, no route drains it, and no tile
//! launches it (R49 retired exactly that machinery and this does not bring it back). Esc already does
//! not close the screen (R24, proven by M3's `esc_kept` leg); the close box is the same kind of no,
//! and now so is every other way the row could go.
//!
//! LOGINFLOW (SO44's second sentence) — **THE PRESS IS THE SCREEN'S, AND A SCREEN THAT ONLY SWALLOWS
//! IS A WALL.** SO44's rule is two sentences: *a press outside the rectangle belongs to nobody* **and**
//! *a press inside it belongs to IT*. SESSGATE landed the first — [`press_swallow`] answered `true`
//! for every point, both routers stopped there, no tile launched and no row was raised — and that is
//! the whole of the barrier and none of the screen. To the person in front of it the two are not
//! distinguishable from a machine that has hung: press the password field and the caret does not move,
//! press where a button should be and there is no button, and nothing anywhere says why.
//!
//! So the coordinates [`press_swallow`] has always taken and thrown away are USED. [`local_of`] maps
//! the panel point through the row's own `wm` geometry, [`ctl_at`] asks which control is there, and the
//! control acts: the two fields focus, the button submits (the SAME [`submit`] Enter calls — there is
//! no second path to keep in step), a user's row picks that name out of the STORE and moves to the
//! password. The return value is unchanged and MUST stay unchanged: `true` for EVERY press while the
//! screen is up, hit or miss, because the modality is the ROUTER's contract and is not conditioned on
//! there being a control under the point.
//!
//! The screen therefore SHOWS who lives on this machine (`users::name_at`, the Mac model) and carries
//! a button, because Enter is not discoverable and a person who has just chosen a password has no
//! reason to know it is the only way in. The painter and the press read ONE accessor, [`ctl_rect`] —
//! `wm::control_disc`'s discipline, for LOGINCLOSE's reason one layer out: a control drawn from one
//! rect and hit-tested from another is one edit from being drawn where it cannot be pressed.
//!
//! And the DENIAL says one thing. [`submit`] asks `users::verify` — *"one answer for 'no such user'
//! and 'wrong password'"* — rather than reading a `UsersError`, so neither the glass nor the wire can
//! grow a reason that tells someone at the keyboard which names exist on the machine. The gate is
//! [`control_leg`], which drives the LIVE arch router on a real row and never [`press_swallow`]
//! directly (B121: a fixture that calls the predicate stays green on a tree whose router arm is gone).

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::super::{fbcon, font, theme, wm};
use crate::fs::users;

const W: usize = 440;
const H0: usize = 300; #[allow(non_snake_case)] fn H() -> usize { CARD_H.load(Ordering::Relaxed) } // TEXTSCALE3 (B849): the height the open card was laid out at (`h_at`, latched at open: the surface, the row and every clip agree). DIALOG2 (B404): +60 for the power row (Sleep · Restart · Shut Down) under the form
/// LOGINFONT (R64: *"the font in the login window was super huge and blocky"*) — the screen's text is the
/// shared anti-aliased face (`video/font.rs`, the one Quarry took in QUARRYFONT), not font8x8 at 2x. The
/// vertical rhythm stays 16 px (`Face::Body.cell_h()` is `CELL_H` = 16, what the 2x cell was); the
/// horizontal arithmetic moves to the face's own advance, as `font::draw_text`'s doc says a conversion must.
const FACE: crate::video::text::Face = crate::video::text::Face::Ui; // KERNELFONT (B359): the login screen's text is DejaVu Sans (proportional) through `video::text`; the bitmap face is its fallback
#[allow(non_snake_case)] fn CELL() -> usize { theme::metrics().grow(font::Face::Body.cell_h()) } // TEXTSCALE3 (B849): the UI line (`theme::metrics`, TEXTSCALE's one reader); 16 at the default size
#[allow(dead_code)] const CW: usize = font::Face::Body.cell_w(); // KERNELFONT: layout measures with `text::advance` now; the bitmap advance kept for the fallback's docs
const FIELD_MAX: usize = 32;

/// LOGINCLOSE — **the owner band the screen's row is minted in, and the whole of why the screen has no
/// close box.** `0` is the SHELL/DESKTOP band: `wm::controls` declines it a control cluster and
/// `wm::hit_test` never names it, so no press can reach this row and there is no disc drawn to press.
/// See the LOGINCLOSE section of this module's doc for the two citations and for why this is a `const`
/// with a name rather than the bare `0` `instgui.rs:480` passes — a literal in an argument list is a
/// property nobody can grep for, and this one is the difference between a login screen and a machine
/// the first click kills.
const OWNER: u64 = 0;

/// UIMETRICS (B372): the screen is a NATIVE window — `W x H` is its LOGICAL layout and the surface is that at the
/// panel's dpi scale (1100x600 at 2.5), allocated once on first use and never freed (the static it replaces was
/// never freed either), so a 4.0 panel does not cost every image 6.7 MB of .bss.
static SURF_AT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
/// SAFETY: written only from `repaint` on the thread that owns keys (the route that called
/// `consume_key`, or the ignition that called `open_once`), read by `wm`'s composite — the same benign
/// present-tear every app surface shares (instgui's contract).
fn surf() -> &'static mut [u32] { super::super::metrics::login_surf(&SURF_AT, super::super::metrics::size(W) * super::super::metrics::size(H())) } // SECREVIEW F1: grows with the live scale (was sized once, then sliced at the new scale)

#[derive(Clone, Copy, PartialEq)]
enum State {
    Closed,
    /// The form is up (log in only since LOGIN13 M1; a user is created by root's `adduser`).
    Open,
    /// A session is open; the screen is down until Log Out.
    Session,
    /// LOGIN14: the set-password form is up for `Form::name` (root's at boot, a user's at first login).
    SetPw,
    /// FIRSTBOOT (R77): the create-user form — name, password, retype — the Installer's second screen.
    CreateUser, Unlock, Words, Unreadable, // BUSYACCOUNTS (SR10241): the accounts store cannot be read — a message, nothing to type. KEYBOOT (B688): the keyed root's pre-boot unlock form; the recovery words shown once (this file's tail)
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Name,
    Password,
    /// LOGIN14: the retype field of the set-password form.
    Retype,
    /// SETTINGSREKEY (B483): the change form's current-password field (own row, from Settings).
    Old,
}

struct Form {
    state: State,
    focus: Focus,
    name: [u8; FIELD_MAX],
    name_len: usize,
    pw: [u8; FIELD_MAX],
    pw_len: usize,
    /// LOGIN14: the retype of the set-password form.
    pw2: [u8; FIELD_MAX],
    pw2_len: usize,
    /// LOGIN14: after the password is written, log `name` in (a user's first login) rather than close
    /// back onto the root desktop (root's boot prompt).
    setpw_login: bool,
    /// SETTINGSREKEY (B483): the set form's mode ([`CHG_FIRST`], [`CHG_OWN`], [`CHG_RESET`]) and the change
    /// form's current password (own row only; zeroed with the others).
    chg: u8,
    old: [u8; FIELD_MAX],
    old_len: usize,
    message: &'static str,
    /// The screen was drawn with a real `wm` window (else headless).
    windowed: bool,
}

static FORM: crate::sync::Mutex<Form> = crate::sync::Mutex::new(Form {
    state: State::Closed,
    focus: Focus::Name,
    name: [0; FIELD_MAX],
    name_len: 0,
    pw: [0; FIELD_MAX],
    pw_len: 0,
    pw2: [0; FIELD_MAX],
    pw2_len: 0,
    setpw_login: false,
    chg: CHG_FIRST,
    old: [0; FIELD_MAX],
    old_len: 0,
    message: "",
    windowed: false,
});
static WIN: AtomicU32 = AtomicU32::new(wm::WIN_NONE);
static OPENED_ONCE: AtomicBool = AtomicBool::new(false);
/// Set for the fixture's duration: `open` never names a surface (see the module doc).
static HEADLESS: AtomicBool = AtomicBool::new(false);
/// Sessions opened through this screen (a counter for the witness).
static LOGINS: AtomicU32 = AtomicU32::new(0);
/// LOGINCLOSE — how many times [`heal_if_row_gone`] has put a stranded screen back (a counter for the
/// witness). NON-ZERO ON A REAL BOOT IS A FINDING: it means something closed the screen's row, and the
/// route that did it has to be named and shut. Zero is the expected reading everywhere except the
/// fixture's own CLOSE leg, which drives `wm::close` at the row on purpose.
static HEALS: AtomicU32 = AtomicU32::new(0);
/// LOGINFLOW — presses the screen ANSWERED (a control was hit) and presses it merely SWALLOWED. The
/// pair is the witness for SO44's second half: `swallowed` alone proves the BARRIER, and only
/// `answered` proves the screen is a screen rather than a wall.
static PRESS_ANSWERED: AtomicU32 = AtomicU32::new(0);
static PRESS_SWALLOWED: AtomicU32 = AtomicU32::new(0);
/// One `control=none` press line per open, not one per press: a trackpad resting on the glass emits
/// presses a human never counts, and a witness that scrolls the boot log away is not a witness. A hit
/// on a CONTROL always prints — those are countable by construction, because a person made each one.
static MISS_SAID: AtomicBool = AtomicBool::new(false);
/// LOGIN13 M3 — one `[login] key taken by the screen` line per open: the metal capture's evidence that
/// the keyboard reached the screen (flight 12's never did) without ever printing what was typed.
static KEY_SAID: AtomicBool = AtomicBool::new(false);

// ---------------------------------------------------------------------------
// LAYOUT — **ONE accessor, read by the painter AND by the press.**
// ---------------------------------------------------------------------------
//
// LOGINFLOW M1 — `wm::control_disc`'s discipline applied to the screen's own face, and it is the same
// argument LOGINCLOSE's doc makes about the window chrome one layer out: *a control DRAWN from one
// rect and HIT-TESTED from another is one edit away from being drawn where it cannot be pressed*, and
// nothing on the glass would say so — the button would simply be dead under the pointer, on the first
// thing anyone sees. So [`repaint`] and [`ctl_at`] both go through [`ctl_rect`] and neither carries a
// literal of its own.

/// The screen's pressable controls, in the order [`ctl_at`] asks about them.
#[derive(Clone, Copy, PartialEq)]
enum Ctl {
    /// The name field — a press focuses it.
    NameField,
    /// The password field — a press focuses it.
    PwField,
    /// Log In / Set — a press IS [`submit`], the same call Enter makes.
    Button,
    /// LOGIN14: the retype field of the set-password form (that form only).
    Pw2Field,
    /// SETTINGSREKEY (B483): the change form's current-password field (that form only).
    OldField,
    /// A user's row: the screen SHOWS who lives on this machine (the Mac model), and a press picks
    /// that name into the field and moves to the password. The `usize` is the store's row index.
    User(usize),
    /// DIALOG2 (B404, MACPARITY row 33): the power row under the password field — 0 Sleep, 1 Restart, 2 Shut Down.
    Power(u8), Kb(u8), // KEYBOOT (B688): 0 the unlock form's password/words switch, 1 the words screen's Continue
}

const LX: usize = 24;
/// User rows drawn. Four fit the 392 px of content width at `USER_W` + `USER_GAP`; the store holds up
/// to `users::MAX_USERS` (8). A machine with more users than fit still LOGS IN — the name field is the
/// general answer and the rows are the shortcut — so this is a drawing bound and not a limit on
/// anything the flow can do.
const USER_MAX: usize = 4;
const USER_W: usize = 92;
const USER_GAP: usize = 8;
const FIELD_X: usize = LX + 100;
const FIELD_W: usize = W - 2 * LX - 100;
#[allow(non_snake_case)] fn FIELD_H() -> usize { CELL() + 8 }
const BTN_W: usize = 120;
#[allow(non_snake_case)] fn BTN_H() -> usize { theme::metrics().grow(28) }
/// DIALOG2: the power row — three buttons centred along the bottom of the log-in form.
const PWR_W: usize = 96;
#[allow(non_snake_case)] fn PWR_H() -> usize { theme::metrics().grow(26) }
const PWR_GAP: usize = 12;
const PWR_X: usize = (W - (3 * PWR_W + 2 * PWR_GAP)) / 2;
#[allow(non_snake_case)] fn PWR_Y() -> usize { gy(238) } // TEXTSCALE3: the power row's band (`BANDS`)
const PWR_LABEL: [&[u8]; 3] = [b"Sleep", b"Restart", b"Shut Down"];

/// SECLOGIN M6 — THE ROSTER POLICY. Names on the pre-session glass are a THEME/POLICY choice, not a
/// mechanism: the Mac model shows who lives on the machine (the name field becomes optional for the
/// person who owns it); the Windows-style "type your name" posture shows nobody. B157 gap 7 named the
/// disclosure — anyone in front of the machine reads the roster — and this predicate is where the
/// choice lives, so flipping it is one constant and not a redesign. The WIRE never carried names either
/// way (`[login] press … control=user-row` prints an index). Default: as LOGINFLOW built it.
pub const ROSTER_ON_GLASS: bool = true;

/// The policy predicate `user_rows` consults. A function rather than a bare constant so a theme table
/// (R60/R61) can own the answer later without touching the geometry below.
pub fn roster_on_glass() -> bool {
    ROSTER_ON_GLASS
}

/// How many user rows the screen draws. Zero on an empty store, by construction, and
/// zero under the "type your name" policy (`roster_on_glass() == false`).
fn user_rows() -> usize {
    if roster_on_glass() { users::count().min(USER_MAX) } else { 0 }
}

/// The rect of one control, in SURFACE pixels. The ONE place any of these numbers exists.
/// `setpw` selects the form (LOGIN14): the set-password form has the password field where the login form
/// has the name, the retype where the login form has the password, no roster and no name field. A control
/// the current form does not carry has an EMPTY rect, so `ctl_at` cannot hit it and the painter draws nothing.
fn ctl_rect(c: Ctl, setpw: bool) -> (usize, usize, usize, usize) {
    match (c, setpw) {
        (Ctl::User(i), false) => (LX + i * (USER_W + USER_GAP), gy(46), USER_W, FIELD_H()),
        (Ctl::NameField, false) => (FIELD_X, gy(76), FIELD_W, FIELD_H()),
        (Ctl::PwField, false) => (FIELD_X, gy(112), FIELD_W, FIELD_H()),
        (Ctl::PwField, true) => (FIELD_X, gy(76), FIELD_W, FIELD_H()),
        (Ctl::Pw2Field, true) => (FIELD_X, gy(112), FIELD_W, FIELD_H()),
        (Ctl::Button, _) => (W - LX - BTN_W, gy(150), BTN_W, BTN_H()),
        (Ctl::Power(i), false) if i < 3 => (PWR_X + i as usize * (PWR_W + PWR_GAP), PWR_Y(), PWR_W, PWR_H()),
        _ => (0, 0, 0, 0),
    }
}

/// FIRSTBOOT (R77): the create-user form's rects — name, password, retype stacked, the button where every form has it.
fn cu_rect(c: Ctl) -> (usize, usize, usize, usize) {
    match c {
        Ctl::NameField => (FIELD_X, gy(46), FIELD_W, FIELD_H()),
        Ctl::PwField => (FIELD_X, gy(82), FIELD_W, FIELD_H()),
        Ctl::Pw2Field => (FIELD_X, gy(118), FIELD_W, FIELD_H()),
        Ctl::Button => (W - LX - BTN_W, gy(150), BTN_W, BTN_H()),
        _ => (0, 0, 0, 0),
    }
}

fn cu_form() -> bool {
    FORM.lock().state == State::CreateUser
}

fn setpw_form() -> bool {
    FORM.lock().state == State::SetPw
}

/// Which control is at a SURFACE point, if any — the press's half of [`ctl_rect`], with no rect of its
/// own. The fields and the button are asked first and the user rows last: the rows are the only
/// controls whose COUNT varies, so asking them last keeps a store that grows from moving the answer
/// anywhere the fixed controls already claim.
fn ctl_at(lx: i32, ly: i32, setpw: bool) -> Option<Ctl> {
    let inside = |c: Ctl| {
        let (rx, ry, rw, rh) = ctl_rect(c, setpw);
        rw > 0 && lx >= rx as i32 && lx < (rx + rw) as i32 && ly >= ry as i32 && ly < (ry + rh) as i32
    };
    if let Some(k) = kb_ctl_at(lx, ly) { return k; } if cu_form() { // KEYBOOT (B688): the unlock and words forms answer from their own rects (this file's tail)
        return [Ctl::NameField, Ctl::PwField, Ctl::Pw2Field, Ctl::Button].into_iter().find(|&c| {
            let (rx, ry, rw, rh) = cu_rect(c);
            rw > 0 && lx >= rx as i32 && lx < (rx + rw) as i32 && ly >= ry as i32 && ly < (ry + rh) as i32
        });
    }
    if setpw && chg_form() {
        return [Ctl::OldField, Ctl::PwField, Ctl::Pw2Field, Ctl::Button].into_iter().find(|&c| {
            let (rx, ry, rw, rh) = chg_rect(c);
            rw > 0 && lx >= rx as i32 && lx < (rx + rw) as i32 && ly >= ry as i32 && ly < (ry + rh) as i32
        });
    }
    if setpw {
        return [Ctl::PwField, Ctl::Pw2Field, Ctl::Button].into_iter().find(|&c| inside(c));
    }
    for c in [Ctl::NameField, Ctl::PwField, Ctl::Button, Ctl::Power(0), Ctl::Power(1), Ctl::Power(2)] {
        if inside(c) {
            return Some(c);
        }
    }
    (0..user_rows()).map(Ctl::User).find(|&c| inside(c))
}

/// The control's name on the wire. NEVER the user's own name: a login screen's serial log must not be
/// a roster, and the row index is enough to read the line back against the store.
fn ctl_name(c: Option<Ctl>) -> &'static str {
    match c {
        Some(Ctl::NameField) => "name-field",
        Some(Ctl::PwField) => "password-field",
        Some(Ctl::Button) => "button",
        Some(Ctl::Pw2Field) => "retype-field",
        Some(Ctl::OldField) => "old-password-field",
        Some(Ctl::User(_)) => "user-row",
        Some(Ctl::Power(0)) => "power-sleep",
        Some(Ctl::Power(1)) => "power-restart",
        Some(Ctl::Power(_)) => "power-shutdown", Some(Ctl::Kb(0)) => "unlock-mode", Some(Ctl::Kb(_)) => "words-continue", // KEYBOOT (B688)
        None => "none",
    }
}

/// PANEL pixels -> SURFACE pixels, through the row's own `wm` geometry (origin AND integer upscale), or
/// `None` where there is no row (headless) or the point lies outside the surface. The subtraction
/// happens FIRST and its sign is checked BEFORE the divide: Rust's integer division truncates toward
/// zero, so `-1 / 2` reads as `0` and a press one pixel ABOVE the window would land inside its first
/// row.
fn local_of(x: i32, y: i32) -> Option<(i32, i32)> {
    let id = WIN.load(Ordering::Relaxed);
    if id == wm::WIN_NONE {
        return None;
    }
    let info = wm::info(id)?;
    let (dx, dy) = (x - info.x as i32, y - info.y as i32);
    if dx < 0 || dy < 0 {
        return None;
    }
    let s = info.scale.max(1) as i32;
    let (lx, ly) = (super::super::metrics::to_logical((dx / s) as usize) as i32, super::super::metrics::to_logical((dy / s) as usize) as i32); // UIMETRICS: physical surface px -> the logical layout
    if lx >= W as i32 || ly >= H() as i32 {
        return None;
    }
    Some((lx, ly))
}

// ---------------------------------------------------------------------------
// drawing (the instgui primitives, on this surface)
// ---------------------------------------------------------------------------

fn fill(px: &mut [u32], x: usize, y: usize, w: usize, h: usize, c: u32) {
    // UIMETRICS (B372): the rect is LOGICAL px, clipped to the logical W x H; the surface is the physical one.
    let (w, h) = (w.min(W.saturating_sub(x)), h.min(H().saturating_sub(y)));
    super::super::metrics::fill(px, super::super::metrics::size(W), x, y, w, h, c);
}

#[allow(dead_code)] fn rect(px: &mut [u32], x: usize, y: usize, w: usize, h: usize, c: u32) {
    fill(px, x, y, w, 1, c);
    fill(px, x, y + h - 1, w, 1, c);
    fill(px, x, y, 1, h, c);
    fill(px, x + w - 1, y, 1, h, c);
}

fn text(px: &mut [u32], x: usize, y: usize, s: &[u8], fg: u32) {
    // LOGINFONT: the shared face, clipped to the surface; all-or-nothing per glyph (its contract).
    let _ = super::super::metrics::text(px, super::super::metrics::size(W), super::super::metrics::size(H()), W, x, y, s, fg, false, FACE); // UIMETRICS: logical origin, dpi-sized face
}

fn field(px: &mut [u32], x: usize, y: usize, w: usize, content: &[u8], focused: bool, secret: bool) {
    craft_box(px, x, y, w, FIELD_H(), Craft::Field, focused); // DESKTOPCRAFT (B631): the kit's text field — rounded, a control-edge hairline, the accent ring outside when focused (was a flat box in a 1 px frame)
    let n = content.len().min(FIELD_MAX);
    if secret {
        let dots = [b'*'; FIELD_MAX];
        text(px, x + 6, y + 4, &dots[..n], theme::text_primary());
    } else {
        text(px, x + 6, y + 4, content, theme::text_primary());
    }
    if focused {
        let cx = x + 6 + if secret { super::super::metrics::ladvance(&[b'*'; FIELD_MAX][..n], false, FACE) } else { super::super::metrics::ladvance(&content[..n], false, FACE) }; // KERNELFONT: the caret sits at the shaped advance. LOGINFONT: the caret sits at the face's advance, not the old square cell
        fill(px, cx, y + 4, 2, CELL(), theme::text_primary());
    }
}

/// LOGINFLOW M1 — the push button, drawn from [`ctl_rect`] like every other control. A bevel, a frame
/// and a centred caption in the `theme`'s own button colours: the point is not the styling, it is that
/// there IS a thing to press, because Enter is not discoverable and a person who has just created a
/// password has no reason to know it is the only way in.
fn button(px: &mut [u32], c: Ctl, label: &[u8], primary: bool, setpw: bool) {
    let (x, y, w, h) = ctl_rect(c, setpw);
    craft_box(px, x, y, w, h, if primary { Craft::Primary } else { Craft::Button }, false); // DESKTOPCRAFT (B631): the kit's push button (rounded, soft shadow, hairline)
    let tw = super::super::metrics::ladvance(label, false, FACE); // KERNELFONT: the shaped width. LOGINFONT
    let tx = x + w.saturating_sub(tw) / 2;
    let ty = y + h.saturating_sub(CELL()) / 2;
    text_to(px, tx, ty, label, if primary { theme::surface_raised() } else { theme::text_primary() }, x + w); // TEXTSCALE3 (B849): the caption stays inside its box
}

/// LOGINFLOW M1 — one user's row. The screen says WHO lives on this machine, which is the Mac model
/// and is also the only affordance that makes the name field optional for the person who owns the
/// machine. The name is drawn TRUNCATED to the cell rather than clipped mid-glyph, and it is the only
/// place a user's name is put on the glass before a session exists — deliberate, and the reason the
/// wire line for a press on one says `user-row` and an INDEX, never the name.
fn user_row(px: &mut [u32], i: usize, name: &[u8], picked: bool) {
    let (x, y, w, h) = ctl_rect(Ctl::User(i), false);
    craft_box(px, x, y, w, h, if picked { Craft::Picked } else { Craft::Tile }, false); // DESKTOPCRAFT (B631): the user card — an accent pill when picked, a raised rounded tile otherwise
    let max = crate::video::text::fit(name, false, FACE, super::super::metrics::size(w - 12)); // UIMETRICS: the physical width // KERNELFONT: whole glyphs that fit. LOGINFONT
    let ax = super::loginwindow::tile_avatar(&mut |d| tile_draw(px, d), name, x + 3, y + 3, h.saturating_sub(6), picked); // LOGINWINDOW (B430): the user's own avatar (`una:icon` or initials). FIRSTUSER (R100): the generic avatar on every user tile (`loginwindow.rs`)
    let max = max.min(crate::video::text::fit(name, false, FACE, super::super::metrics::size(w.saturating_sub(12 + ax)))); // FIRSTUSER: the name fits beside the avatar
    let n = name.len().min(max);
    text(px, x + 6 + ax, y + 4, &name[..n], if picked { theme::surface_raised() } else { theme::text_primary() });
}

fn repaint() {
    let f = FORM.lock();
    if !f.windowed {
        return; // headless: the state machine is the whole screen
    }
    // SAFETY: see `SURF`.
    let px: &mut [u32] = surf();
    CIVIL_MIN.store(crate::clock::try_unix_now().map_or(u64::MAX, |u| u / 60), Ordering::Relaxed); // CLOCKPAINTERS (B719): the minute this paint shows (`civil_tick`)
    fill(px, 0, 0, W, H(), theme::surface_window());
    // DESKTOPCRAFT (B631): no inner 1 px frame — the window's own chrome (rounded head, shadowed band) is the card's edge.
    if f.state == State::Unreadable { unreadable_paint(px); drop(f); let id = WIN.load(Ordering::Relaxed); if id != wm::WIN_NONE { let _ = wm::present(id); } return; } if matches!(f.state, State::Unlock | State::Words) { kb_paint(px, &f); drop(f); let id = WIN.load(Ordering::Relaxed); if id != wm::WIN_NONE { let _ = wm::present(id); } return; } if f.state == State::CreateUser { // KEYBOOT (B688): the unlock and words forms (this file's tail)
        // FIRSTBOOT (R77): "Create your account" — name, password, retype, Create.
        text(px, LX, gy(14), b"Create your administrator account", theme::text_primary()); // FIRSTUSER (R100): the first user is the administrator
        craft_rule(px, LX, gy(36), W - 2 * LX); // DESKTOPCRAFT (B631): a one-device-px hairline (was a 2 px frame line)
        let (nx, ny, nw, _) = cu_rect(Ctl::NameField);
        text_to(px, LX, ny + 4, b"Name", theme::text_secondary(), FIELD_X - 4);
        field(px, nx, ny, nw, &f.name[..f.name_len], f.focus == Focus::Name, false);
        let (pxf, py, pwf, _) = cu_rect(Ctl::PwField);
        text_to(px, LX, py + 4, b"Password", theme::text_secondary(), FIELD_X - 4);
        field(px, pxf, py, pwf, &f.pw[..f.pw_len], f.focus == Focus::Password, true);
        let (p2x, p2y, p2w, _) = cu_rect(Ctl::Pw2Field);
        text_to(px, LX, p2y + 4, b"Retype", theme::text_secondary(), FIELD_X - 4);
        field(px, p2x, p2y, p2w, &f.pw2[..f.pw2_len], f.focus == Focus::Retype, true);
        let (bx, by, _, _) = cu_rect(Ctl::Button);
        let _ = (bx, by);
        button(px, Ctl::Button, b"Create", true, false);
        text(px, LX, gy(186), b"Enter or Create   Tab switches", theme::text_secondary());
        if !f.message.is_empty() {
            text(px, LX, gy(212), f.message.as_bytes(), theme::accent());
        }
        drop(f);
        let id = WIN.load(Ordering::Relaxed);
        if id != wm::WIN_NONE {
            let _ = wm::present(id);
        }
        return;
    }
    if f.state == State::SetPw && f.chg == CHG_OWN {
        paint_change(px, &f);
        drop(f);
        let id = WIN.load(Ordering::Relaxed);
        if id != wm::WIN_NONE {
            let _ = wm::present(id);
        }
        return;
    }
    if f.state == State::SetPw {
        // LOGIN14: the set-password form — "Set a password for <name>", the password, its retype, Set.
        let mut title = [0u8; 19 + users::NAME_MAX];
        title[..19].copy_from_slice(b"Set a password for ");
        let n = f.name_len.min(users::NAME_MAX);
        title[19..19 + n].copy_from_slice(&f.name[..n]);
        text(px, LX, gy(14), &title[..19 + n], theme::text_primary());
        craft_rule(px, LX, gy(36), W - 2 * LX); // DESKTOPCRAFT (B631): a one-device-px hairline (was a 2 px frame line)
        let (pxf, py, pwf, _) = ctl_rect(Ctl::PwField, true);
        text_to(px, LX, py + 4, b"Password", theme::text_secondary(), FIELD_X - 4);
        field(px, pxf, py, pwf, &f.pw[..f.pw_len], f.focus == Focus::Password, true);
        let (p2x, p2y, p2w, _) = ctl_rect(Ctl::Pw2Field, true);
        text_to(px, LX, p2y + 4, b"Retype", theme::text_secondary(), FIELD_X - 4);
        field(px, p2x, p2y, p2w, &f.pw2[..f.pw2_len], f.focus == Focus::Retype, true);
        button(px, Ctl::Button, b"Set", true, true);
        let hint: &[u8] = b"Enter or Set   Tab switches";
        text(px, LX, gy(186), hint, theme::text_secondary());
        if !f.message.is_empty() {
            text(px, LX, gy(212), f.message.as_bytes(), theme::accent());
        }
        drop(f);
        let id = WIN.load(Ordering::Relaxed);
        if id != wm::WIN_NONE {
            let _ = wm::present(id);
        }
        return;
    }
    // LOGIN13 M1 (R63) — ONE face: the screen only logs in (`adduser` creates; see `submit`), so the
    // create-first-user title, button label and hint that keyed on `users::count() == 0` are gone.
    let locked = LOCKED.load(Ordering::Relaxed);
    let title: &[u8] = if locked { b"Locked" } else { b"Log in to UnaOS" };
    text(px, LX, gy(14), title, theme::text_primary()); if locked { if let Some(secs) = crate::clock::try_unix_now() { let mut c = [b' '; 8]; let n = crate::clock::locale::fmt_time(crate::clock::locale::Painter::Bar, secs, &mut c).min(8); let t = &c[8 - n..]; let t = &t[t.iter().position(|&b| b != b' ').unwrap_or(t.len())..]; text(px, (W - LX).saturating_sub(super::super::metrics::ladvance(t, false, FACE)), gy(14), t, theme::text_secondary()); } } // LOCK2 (B728): the locked card shows the civil clock (the bar's text through `clock::locale::fmt_time`, the one formatter; `video::lock::clock_tick` repaints it once a minute) beside the title; the session's name is the tile and the read-only field below. LINE-NEUTRAL fold, code first.
    craft_rule(px, LX, gy(36), W - 2 * LX); // DESKTOPCRAFT (B631): a one-device-px hairline (was a 2 px frame line)
    // The user rows, when there are users. `name_at` is the store's own accessor, so the row a press
    // picks and the row the painter draws are the same row by construction — the `ctl_rect` argument
    // one layer up, applied to the CONTENT as well as to the geometry.
    let mut nb = [0u8; users::NAME_MAX];
    for i in 0..(if locked { 0 } else { user_rows() }) { // SCREENLOCK: no roster on a locked screen — the name is the session's
        if let Some(n) = users::name_at(i, &mut nb) {
            user_row(px, i, &nb[..n], f.name_len == n && f.name[..n] == nb[..n]);
        }
    }
    if locked { if let Some(n) = users::whoami(&mut nb) { user_row(px, 0, &nb[..n], true); } } // FIRSTUSER (R100): the lock screen has the login window's look — the session's own tile and avatar
    let (nx, ny, nw, _) = ctl_rect(Ctl::NameField, false);
    text_to(px, LX, ny + 4, b"Name", theme::text_secondary(), FIELD_X - 4);
    field(px, nx, ny, nw, &f.name[..f.name_len], f.focus == Focus::Name, false);
    let (pxf, py, pwf, _) = ctl_rect(Ctl::PwField, false);
    text_to(px, LX, py + 4, b"Password", theme::text_secondary(), FIELD_X - 4);
    field(px, pxf, py, pwf, &f.pw[..f.pw_len], f.focus == Focus::Password && PFOCUS.load(Ordering::Relaxed) == 0, true);
    button(px, Ctl::Button, if locked { b"Unlock" } else { b"Log In" }, true, false);
    power_row(px, f.state == State::Open); // RESOLVEHANG2 (B531): the caller holds FORM — pass the state in, never re-lock
    let hint: &[u8] = b"Enter or Log In   Tab switches";
    text(px, LX, gy(186), hint, theme::text_secondary());
    let civil_w = civil_line(px); // CLOCKPAINTERS (B719): the civil clock under the card, right of the footer
    if !f.message.is_empty() {
        text(px, LX, gy(212), f.message.as_bytes(), theme::accent());
    } else if !locked {
        // BRIGHTFLOOR M5 — the safe-mode escape, in small text on the footer (`settings::safe_mode_check`).
        let fy = H().saturating_sub(super::super::metrics::lcell_h(crate::video::text::Face::Chrome) + 4); // UIMETRICS: the chrome cell in logical px
        const LONG: &[u8] = b"hold Shift after login to reset display settings";
        const SHORT: &[u8] = b"Shift after login: reset display";
        let msg = if LX + super::super::metrics::ladvance(LONG, false, crate::video::text::Face::Chrome) + civil_w <= W { LONG } else { SHORT };
        let _ = super::super::metrics::text(px, super::super::metrics::size(W), super::super::metrics::size(H()), W, LX, fy, msg, theme::text_secondary(), false, crate::video::text::Face::Chrome);
    }
    drop(f);
    let id = WIN.load(Ordering::Relaxed);
    if id != wm::WIN_NONE {
        let _ = wm::present(id);
    }
}

// ---------------------------------------------------------------------------
// lifecycle
// ---------------------------------------------------------------------------

/// Open the screen at desktop ignition, once per boot; later opens are Log Out's (`reopen`).
pub fn open_once() {
    if OPENED_ONCE.swap(true, Ordering::AcqRel) {
        return;
    }
    open();
}

fn open() {
    open_as(State::Open);
}

/// LOGIN14: open the set-password form for `name`. From the login form (a first login) the window is
/// already up and the form switches IN PLACE; from the boot (root's) a window is made. `login_after`
/// says what happens once the password is written: log `name` in, or close back onto the root desktop.
pub fn open_set_password(name: &[u8], login_after: bool) {
    let n = name.len().min(FIELD_MAX);
    let switched = {
        let mut f = FORM.lock();
        f.name = [0; FIELD_MAX];
        f.name[..n].copy_from_slice(&name[..n]);
        f.name_len = n;
        f.setpw_login = login_after;
        f.chg = CHG_FIRST; // SETTINGSREKEY: `open_change_password` sets its mode after this
        f.old = [0; FIELD_MAX];
        f.old_len = 0;
        if f.state == State::Open {
            f.state = State::SetPw;
            f.focus = Focus::Password;
            f.pw = [0; FIELD_MAX];
            f.pw2 = [0; FIELD_MAX];
            f.pw_len = 0;
            f.pw2_len = 0;
            f.message = "Choose a password and retype it";
            true
        } else {
            false
        }
    };
    if !switched {
        open_as(State::SetPw);
    }
    serial_println!(
        "[login] set-password screen open user={} login_after={} in_place={} (LOGIN14/R65: the password is typed twice here and never printed)",
        core::str::from_utf8(&name[..n]).unwrap_or("?"),
        login_after,
        switched
    );
    repaint();
}

/// FIRSTBOOT (R77): the create-user form — the Installer's second screen, after root's password is set. The
/// setter's window is gone by now (`take_down`), so a fresh window is made.
pub fn open_create_user() {
    FORM.lock().state = State::Closed;
    open_as(State::CreateUser);
    serial_println!("[login] installer: first-user form open (R100: name, password, retype; that user is the administrator; root is locked; the desktop ignites for them)");
    repaint();
}

fn open_as(state: State) {
    {
        let mut f = FORM.lock();
        if f.state == State::Open || f.state == State::SetPw || f.state == State::CreateUser || f.state == State::Unlock || f.state == State::Words || f.state == State::Unreadable { // KEYBOOT (B688): the two forms are screens too
            return;
        }
        f.state = state;
        f.focus = if state == State::SetPw || state == State::Unlock { Focus::Password } else { Focus::Name }; // KEYBOOT (B688): the unlock form's one field
        if state != State::SetPw {
            f.name_len = 0; // the set-password form is opened WITH its name (`open_set_password`)
        }
        f.pw_len = 0;
        f.pw2_len = 0;
        f.message = "";
        f.windowed = false;
    }
    if state == State::Open { let _ = super::loginwindow::resolve(); #[cfg(not(feature = "tests-at-boot"))] super::loginwindow::register(); ARMED.store(false, Ordering::Relaxed); } veil_reduce_boot(); // READSIDE5 (item 5): under tests-at-boot `tests loginwindow` runs from `users::seat_published`, once the store is read. VEIL-REDUCE-BOOT-STORE (rmbp-ledger B1140): the machine copy latched before any login (file tail). LOGINWINDOW (B430): each user's `una:icon` read once per opening; `tests loginwindow`
    MISS_SAID.store(false, Ordering::Relaxed); // LOGINFLOW — the one miss line is per OPEN, not per boot
    KEY_SAID.store(false, Ordering::Relaxed); // LOGIN13 M3 — and so is the one key line
    if HEADLESS.load(Ordering::Relaxed) {
        crate::bootlog_println!("[login] screen open window=no (fixture — headless form)");
        crate::splash::hold_release("first-screen");
        return;
    }
    CARD_H.store(h_at(theme::metrics()), Ordering::Relaxed); seat_open(); let Some((_s, ow, oh)) = wm::spawn_geometry_native(super::super::metrics::size(W), super::super::metrics::size(H())) else { // TEXTSCALE3 (B849): the height this card lays out at, latched before the row exists
        crate::bootlog_println!("[login] screen open window=no (no surface yet — headless form)");
        crate::splash::hold_release("first-screen");
        return;
    };
    let (pw, ph) = {
        let fb = *super::super::WRITER.lock();
        let i = fb.info();
        (i.width, i.height)
    };
    let ox = pw.saturating_sub(ow) / 2;
    let oy = ph.saturating_sub(oh) / 3; // upper-third centre: reads as a dialog (instgui's placement)
    // Paint the form BEFORE the window names the surface (instgui's order), so the first composite
    // never shows a blank box.
    FORM.lock().windowed = true;
    repaint();
    let (sw, sh) = (super::super::metrics::size(W), super::super::metrics::size(H())); let surf = surf().as_mut_ptr() as usize; // UIMETRICS: the native surface
    // LOGINCLOSE — the row is minted under [`OWNER`], the shell/desktop band, and THAT is what makes
    // the screen unclosable by the pointer: no control cluster is drawn for it and `wm::hit_test`
    // never names it, so neither router can ask the close question about this row. Changing this
    // argument gives the login screen a close box and gives a one-click route to a machine with no
    // screen, no console and a swallowed keyboard. The fixture's CLOSE leg measures it every witness
    // boot, against a control row that differs only here.
    let title: &[u8] = if LOCKED.load(Ordering::Relaxed) { b"Locked" } else if state == State::SetPw { b"Set password" } else if state == State::Unlock { b"Unlock" } else if state == State::CreateUser { b"Create account" } else if state == State::Unreadable { b"Accounts" } else { b"Log in" }; *CARD_TITLE.lock() = title;
    let id = wm::create_at_native(OWNER, surf, sw * super::super::metrics::size(CARD_CAP.load(Ordering::Relaxed)) * 4, sw as u32, sh as u32, (sw * 4) as u32, title, ox + wm::BORDER(), oy + wm::TITLE_H() + wm::BORDER()); super::super::metrics::leaked_surf_retire(&SURF_AT, "login"); // RETIREDRAIN (rmbp-ledger B1055) / RETIREDRAINREST (B1060): the close-drain door is inside `metrics::leaked_surf_retire` (metrics.rs file tail); a refused wait leaves the block for the next re-mint
    if id == wm::WIN_NONE {
        FORM.lock().windowed = false;
        serial_println!("[login] screen open window=no (create refused — headless form)");
        crate::splash::hold_release("first-screen");
        return;
    }
    WIN.store(id, Ordering::Relaxed); #[cfg(feature = "facet")] { crate::video::wallpaper::veil_login_raise(); } crate::boot::note_screen(true); #[cfg(feature = "facet")] { wm::desktop_repaint(); } wm::set_modal_top(id); PFOCUS.store(0, Ordering::Relaxed); /* VEIL-LOGIN (B1116): the backdrop turns to the VEIL, the whole desktop layer once; VEIL-LOGIN-HELD (B1128): a dropped field is rebuilt before the screen is up */ // DIALOG2 (B404): the login Alert window is gone, so every row this opens is the screen. LOGINZ (B223): the screen and the alert are the ceiling — a later create or focus-raise cannot pass them (flight 15 §2: "the pw dialog got covered up")
    wm::winid_register_holder(&WIN, "login");
    // Modal over the glass: the console keeps taking glyphs, serial keeps every line, but it stops
    // presenting until the session opens (instgui's rule and reason).
    fbcon::console_present_suspend(true);
    serial_println!("[login] screen open window={} box={}x{} at ({},{}) modal=true power_row={}", id, ow, oh, ox, oy, (state == State::Open) as u8); if state == State::Open { super::loginwindow::LOGIN_FORM_OPENED.store(true, Ordering::Release); } // UIREDS26 (B571): FIRSTUSER owes the power row once this form opened. SMALLFIX10 (B539 item 2): was `bootlog_println!`, which compiles to nothing without `bootlog`/`tests-at-boot` (bootlog.rs:119) — the image line carries neither, so RESOLVEHANG2's promised row never printed on flight 31. Once per screen open: not chatty
    repaint();
    crate::splash::hold_release("first-screen"); #[cfg(target_arch = "x86_64")] { let _ = crate::video::wm::fbdirect::expose_all("screen-open"); } // FBDIRECT (B536): the screen is up and the splash released — every direct-paint rect still on the glass (the stage word, an OVER line, a PUMPWEDGE/TESTWATCH band) is handed back to the compositor once. SPLASH2 M3: the first real screen (setter / create-user / login) is PAINTED — the splash gives the glass up now
}

fn take_down() {
    LOCKED.store(false, Ordering::Relaxed); // SCREENLOCK: the locked mode ends with the row, whichever way it ends
    let id = WIN.swap(wm::WIN_NONE, Ordering::Relaxed);
    if id != wm::WIN_NONE {
        crate::boot::note_screen(false); #[cfg(feature = "facet")] { crate::video::wallpaper::veil_login_down(); } #[cfg(feature = "facet")] { wm::desktop_repaint(); } wm::clear_modal_top(id); close_or_owe(id); /* VEIL-LOGIN (B1116): the backdrop back to the picture, the whole desktop layer once; VEIL-LOGIN-HELD (B1128): the field freed unless its rebuild is over the raise budget */ // LOGINZ (B223): the ceiling goes with the row // seat fold (B1128 + B1129): the veil down and the owed close on the one take_down line
        fbcon::console_present_suspend(false);
    }
    let mut f = FORM.lock();
    f.windowed = false;
    f.pw = [0; FIELD_MAX];
    f.pw2 = [0; FIELD_MAX];
    f.pw_len = 0;
    f.pw2_len = 0;
    f.old = [0; FIELD_MAX]; // SETTINGSREKEY
    f.old_len = 0;
    f.chg = CHG_FIRST;
}

fn close_into_session() {
    OWE_CLOSE.store(true, Ordering::Relaxed); take_down(); OWE_CLOSE.store(false, Ordering::Relaxed); // CONTINUE-CLOSE-DRAIN (rmbp-ledger B1129): the session press hides the login row and owes its close to the device-service pass (`close_or_owe`, file tail), so the press never waits in `close`'s DrainBarrier. LINE-NEUTRAL, code first
    crate::boot::session_opened(); // INSTALLBARE M3 (R86): the Desktop phase begins here; the services open when the shell has launched (or the bound)
    if SWEPT.swap(false, Ordering::AcqRel) {
        REIGNITED.fetch_add(1, Ordering::Relaxed); // LOGINFURN (R88): a session opened over a swept desktop — and it stays BARE: nothing is posted
    }
    crate::loginfurn::desktop_bare("session"); // LOGINFURN (R88): no console, no shell, no STAT at login — the user opens what they want
    take_down();
    FORM.lock().state = State::Session;
    crate::fs::assoc::owe(); crate::fs::users::stopped_say(); // QUARRYPRINCIPAL C6 (SR10298): an export or a screenshot the last logout ended
    crate::video::desktopbuild::build("login ok"); #[cfg(target_arch = "x86_64")] { let _ = crate::video::wm::fbdirect::expose_all("desktop-built"); } // FBDIRECT (B536): the desktop's first pass repaints any direct-paint band left from the login screen. DESKTOPBUILT (B387, R93): the desktop — bar with its battery, dock with its pins, the wallpaper (rearmed by the build) — is BUILT here and painted in one pass
    #[cfg(feature = "unafs")]
    crate::fs::jobs::owe(); // JOBSCAN (B497): the scan is owed — a worker task, after the bar, one directory per chunk. UNAOSVOLUME (B427, R93): the one `[jobs] volume=/jobs records=<n> …` line — a count, no test (R80)
}

/// M4: Log Out — close the session and put the screen back up. LOGIN13 M3 (R63): the ROOT session's
/// Log Out comes here too (the crystal's row and the shell's `logout`), and is refused while the store
/// has nobody to log in as (`users::root_logout_refused`, which prints why).
/// LOGOUTDESK: set when Log Out swept the desktop; the next login's [`close_into_session`] re-mints the furniture once.
static SWEPT: AtomicBool = AtomicBool::new(false);
/// LOGINFLOW2 M3: how many windows the last sweep closed, and how many times a session re-minted the furniture after one.
static SWEPT_N: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static REIGNITED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

pub fn reopen_after_logout() {
    if let Some(reason) = users::root_logout_reason() {
        refused_alert(reason);
        return;
    }
    drop_submit();
    #[cfg(all(target_arch = "x86_64", feature = "wc"))] crate::video::desktopbuild::logout_census(); crate::video::deskprog::end("logout") /* ELESSAR (SR10297): the desktop program ends before the session's sweep */; users::logout(); crate::video::notify::session_closed(); // MEMLINE-LOGOUT (B1032): the census's BEFORE at the Log Out's first line (the session as held). LINE-NEUTRAL append, code first
    take_down(); // LOGOUTUI: an alert left up by an earlier refusal goes with the session (no-op with no window)
    let (closed, kernel) = wm::close_all_furniture(); // LOGOUTDESK (R69): the desktop closes down COMPLETELY — every row, kernel furniture included
    crate::video::desktopbuild::teardown("logout"); // DESKTOPBUILT (R93): the desktop object goes with the session; the next login builds it fresh
    SWEPT.store(true, Ordering::Release); SWEPT_N.store(closed as u32, Ordering::Relaxed);
    let remaining = wm::live_window_count();
    serial_println!(":: LOGOUTDESK: closed={} kernel={} remaining={} -> {} ::", closed, kernel, remaining, if remaining == 0 { "PASS" } else { "FAIL" });
    FORM.lock().state = State::Closed;
    serial_println!("[login] logged out — screen returns");
    open();
}

/// Log Out: a submit in flight was the leaver's (an unlock, a new password from Settings) and is given up with the session:
/// its worker may begin nothing, and its outcome is dropped. One that has begun to open a session is not given up: the
/// person at the screen typed a right password, and the outcome signs them in.
fn drop_submit() {
    let n = loop {
        let l = LIVE.load(Ordering::Acquire);
        if l == 0 || (l & 1 != 0 && OPENS.load(Ordering::Acquire)) {
            return;
        }
        if LIVE.compare_exchange(l, 0, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            break l >> 1;
        }
    };
    *WORK.lock() = None; // dropped in its place: wiped
    let _ = DONE.lock().take();
    kb_released();
    BUSY.store(false, Ordering::Release);
    serial_println!("[login] submit n={} dropped reason=logout", n);
}

pub fn is_open() -> bool {
    let s = FORM.lock().state; matches!(s, State::Open | State::SetPw | State::CreateUser | State::Unlock | State::Words | State::Unreadable) // KEYBOOT (B688): the unlock and words forms take every key and press. DIALOG2 (B404): the Alert state is deleted — a notice is the dialog or a toast, never the screen
}

/// SO36 + SO44 — **the screen's answer to a PRESS, and it is the same answer everywhere.**
///
/// `true` while the screen is up, for every `(x, y)` on the panel. Reached from
/// `fs::users::screen_press`, which `video::strip::press_route` asks FIRST — ahead of the window menu,
/// the crystal and the dock, and therefore ahead of every window arm in both routers. See
/// [`crate::fs::users::screen_press`] for the derivation; what belongs HERE is why the coordinates are
/// taken and then not used:
///
///  * **Inside the rectangle** the press must not reach the row beneath. The screen's row is minted under
///    [`OWNER`] (the shell/desktop band), which `wm::hit_test` never names, so a press on the screen's own
///    pixels resolves to whatever is BEHIND it and the router raises that — Peter's *"i click it and it
///    went away"*. Nothing in this module can make the row hit-test without also giving it a close box
///    (LOGINCLOSE's measured defect), so the press is stopped at the router instead.
///  * **Outside the rectangle** the press must not reach the DOCK, the crystal or a window menu (SO36):
///    the Mac model is that the login screen owns the whole glass, and a tile that launches a program with
///    no session open launches it under NO principal.
///
/// So the honest signature is a predicate over the screen's state, and the coordinates are taken only so
/// that a screen which one day grows a live region (a "switch user" affordance, say) narrows this in place
/// rather than through a new seam. There is no press this function may decline while the screen is up.
///
/// It does NOT swallow keys — [`consume_key`] is that seam, unchanged.
///
/// # LOGINFLOW M1 — **AND THEN THE PRESS IS THE SCREEN'S, WHICH IS THE HALF SO44 ASKED FOR.**
///
/// SESSGATE stopped the press at the router and stopped it there COMPLETELY: `true` for every point,
/// nothing raised, nothing focused, nothing launched. That closed SO36's furniture half and the
/// stranding half of SO44 — and it left the screen a WALL. SO44's rule is two sentences and only the
/// second one had landed: *a press outside the rectangle belongs to nobody* **and** *a press inside it
/// BELONGS TO IT*. A barrier that answers every press with silence is indistinguishable, to the person
/// sitting in front of it, from a machine that has hung: Peter presses the password field and the
/// caret does not move, presses where a button should be and there is no button. So the coordinates
/// this function has always taken and thrown away are now USED — translated through the row's own `wm`
/// geometry ([`local_of`]) and asked of [`ctl_at`], the press half of the painter's [`ctl_rect`].
///
/// **The return value does not change and MUST not.** It is still `true` for every press while the
/// screen is up, including a press that hits no control — the modality is the ROUTER's contract and it
/// is not conditioned on the screen having a control under the point. `answered` and `swallowed` are
/// counted separately so the wire can tell a screen that is answering from a barrier that is merely
/// holding; `PRESS_ANSWERED` staying 0 across a boot with presses on it is the reading that means the
/// controls have come unstuck from the paint.
///
/// **Headless is NOT a special case and takes no branch of its own**: [`local_of`] answers `None`
/// where there is no row, `ctl_at` is never asked, and the press is swallowed exactly as before — which
/// is what the ladder's legs have always measured and must keep measuring.
///
/// The RELEASE is still the router's to drop (`CLICK_TARGET_DROP`), so a control fires on the press
/// edge, once, the grammar the close disc and every furniture arm already follow.
pub fn press_swallow(x: i32, y: i32) -> bool {
    if !is_open() {
        return false; // DIALOG2: no session notice lives here any more (the dialog answers its own presses)
    } if FORM.lock().state == State::Unreadable { acct_press(x, y); return true; } // BUSYACCOUNTS (SR10241): every press is the screen's; READSIDE4 (SR10256): a press on Retry, Restart or Shut Down presses it (this file's tail), every other press does nothing. LINE-NEUTRAL fold
    // LOGINCLOSE — the same belt [`consume_key`] runs, for the same reason and one layer earlier: a
    // press routed into a screen that is not on the glass is a press into nothing, and the row's
    // geometry is exactly what [`local_of`] is about to read.
    heal_if_row_gone();
    let hit = local_of(x, y).and_then(|(lx, ly)| ctl_at(lx, ly, setpw_form()));
    if matches!(hit, Some(Ctl::NameField | Ctl::PwField | Ctl::Pw2Field | Ctl::OldField | Ctl::User(_))) {
        PFOCUS.store(0, Ordering::Relaxed); // DIALOG2: a press on a field takes the keyboard back from the power row
    }
    match hit {
        Some(Ctl::NameField) if LOCKED.load(Ordering::Relaxed) => FORM.lock().focus = Focus::Password, // SCREENLOCK: read-only name
        Some(Ctl::User(_)) if LOCKED.load(Ordering::Relaxed) => {} // SCREENLOCK: no user switching while locked
        Some(Ctl::NameField) => FORM.lock().focus = Focus::Name,
        Some(Ctl::PwField) => FORM.lock().focus = Focus::Password,
        Some(Ctl::Pw2Field) => FORM.lock().focus = Focus::Retype,
        Some(Ctl::OldField) => FORM.lock().focus = Focus::Old,
        // A press on the button IS Enter. One call, so the two routes into a session cannot drift:
        // there is no second submit path to keep in step with `consume_key`'s.
        Some(Ctl::Button) => { if !submit_busy() { submit() } }
        Some(Ctl::User(i)) => pick_user(i),
        Some(Ctl::Power(i)) => power_pick(i, "click"), Some(Ctl::Kb(i)) => kb_press(i), // KEYBOOT (B688)
        None => {}
    }
    if hit.is_some() {
        PRESS_ANSWERED.fetch_add(1, Ordering::Relaxed);
    } else {
        PRESS_SWALLOWED.fetch_add(1, Ordering::Relaxed);
    }
    // A CONTROL always says so; a miss says so once per open (see `MISS_SAID`). Neither line carries a
    // typed byte, a user's name or a field length — the whole point of this screen is that what is
    // typed into it does not reach the wire.
    if hit.is_some() || !MISS_SAID.swap(true, Ordering::Relaxed) {
        serial_println!(
            "[login] press at=({},{}) control={} answered={} swallowed={} (SO44: while the screen is open every press is the screen's — the router stops it and THIS decides what it means)",
            x, y, ctl_name(hit),
            PRESS_ANSWERED.load(Ordering::Relaxed),
            PRESS_SWALLOWED.load(Ordering::Relaxed)
        );
    }
    repaint();
    true
}

/// LOGINFLOW M1 — a press on a user's row picks that name. The password is cleared with it and the
/// focus moves to the password field, which is the whole gesture a Mac login is: point at yourself,
/// type the password, Enter. The name is copied from the STORE (`users::name_at`), never from the
/// glass, so a row that cannot be read picks nothing rather than picking a truncated name.
fn pick_user(i: usize) {
    let mut nb = [0u8; users::NAME_MAX];
    let Some(n) = users::name_at(i, &mut nb) else {
        return;
    };
    let mut f = FORM.lock();
    f.name[..n].copy_from_slice(&nb[..n]);
    f.name_len = n;
    for b in f.pw.iter_mut() {
        *b = 0;
    }
    f.pw_len = 0;
    f.focus = Focus::Password;
    f.message = "";
    drop(f);
    ARMED.store(false, Ordering::Relaxed); // LOGINWINDOW: a click opens the field at once
    super::loginwindow::glass_line(&nb[..n]); // LOGINWINDOW (B430): `[login] window users= picked= avatar=`
}

/// LOGINCLOSE — **the three pieces of the screen's state move together, or the machine is dead.**
///
/// `WIN`, `FORM.state` and `fbcon`'s console-present suspension are set by [`open`] and cleared by
/// [`take_down`]; nothing else may move one alone. One thing in the tree can, without knowing it does:
/// `wm::close` calls `winid_holders_clear`, which finds the `"login"` holder registered at
/// [`open`]'s tail and resets `WIN` to `WIN_NONE`. The form is then still `Open` — so [`consume_key`]
/// keeps swallowing every keystroke — with no window drawn and the console still suspended. That is a
/// machine with no screen, no console and a dead keyboard, and it is what this function refuses to let
/// stand.
///
/// It is a REPAIR-ON-USE CHECK, not a reopen latch. Nothing is queued, no id is remembered, no service
/// drains it and no tile launches it — R49 retired that machinery for the console and the shell and
/// this does not smuggle it back. The screen is simply re-opened, in place, by the next key offer,
/// which is the first moment the stranding can be OBSERVED by the only party that cares.
///
/// The suspension has no getter, and it does not need one: [`open`] and [`take_down`] are the only two
/// callers of `console_present_suspend` in this module, so the flag is `true` exactly when
/// `WIN != WIN_NONE`, and re-opening restores the pair together. `open` stores `true` again on a flag
/// that is already `true` — idempotent, one relaxed store.
///
/// Returns `true` when it repaired something, which is only ever a finding outside the fixture.
fn heal_if_row_gone() -> bool {
    let state = {
        let f = FORM.lock();
        if !matches!(f.state, State::Open | State::SetPw | State::CreateUser | State::Unlock | State::Words) || !f.windowed { // KEYBOOT (B688)
            return false;
        }
        f.state
    };
    if WIN.load(Ordering::Relaxed) != wm::WIN_NONE {
        return false;
    }
    HEALS.fetch_add(1, Ordering::Relaxed);
    serial_println!("[login] row closed under an open screen — reopening (heals={})", HEALS.load(Ordering::Relaxed));
    // `open` refuses a form that is already `Open` (it is the boot-ignition guard), so the state is
    // walked back one step first. Every field is cleared by `open` anyway, which is what a person
    // whose login screen just vanished and came back should get: an empty form, focus on Name.
    FORM.lock().state = State::Closed;
    open_as(state);
    true
}

/// Keys are offered here first on every route; `true` = consumed (the screen is up).
pub fn consume_key(c: u8) -> bool {
    if !is_open() {
        return false;
    } if FORM.lock().state == State::Unreadable { acct_key(c); return true; } // BUSYACCOUNTS (SR10241): every key is the screen's (no form, no submit); READSIDE4 (SR10256): Tab/Left/Right move between Retry, Restart and Shut Down, Return or Space presses (this file's tail). LINE-NEUTRAL fold
    // LOGINCLOSE — ahead of reading the key, because a key read into a screen that is not on the glass
    // is a key typed into nothing. See [`heal_if_row_gone`]; on every ordinary press this is one
    // mutex take and one relaxed load, and it answers `false`.
    heal_if_row_gone();
    crate::boot::key_taken(); // INSTALLBARE M2 (R86): `[login] key latency ms=` — the EHCI decode's stamp to here
    kb_drain_key(); kb_words_key_gap(); // WORDSPOINTER (B1094): the gap before this key, stamped on EVERY key incl. a busy one (tail). LINE-NEUTRAL fold, code first. INPUTSTALL M5: an outcome that landed since the last pass applies before this key is read. KEYBOOT4 (B864): `submit_drain` labelled `on=key` (tail)
    if submit_busy() {
        #[cfg(all(target_arch = "x86_64", feature = "wc"))] { crate::video::lag::consumed(); } return true; // LOGINBUSYNODRAW (B1115): a key taken while a submit is on the worker draws nothing — its lag timing ends at the route (lag.rs LOGINNODRAW), never a 3 s timeout. LINE-NEUTRAL, code first. INPUTSTALL M5: a submit is on the worker — the form takes no keys until its outcome lands
    }
    if !KEY_SAID.swap(true, Ordering::Relaxed) {
        serial_println!("[login] key taken by the screen (the first of this open — LOGIN13/R63: while the screen is up it is the only thing taking input; no typed byte is ever printed)");
    }
    if kb_key(c) { return true; } let echo0 = echo_snapshot(c); // KEYBOOT (B688): the unlock and words forms read their own keys (this file's tail). // LOGINECHO (B611): taken before the key moves anything — a text edit that moves nothing else is echoed into its field's rect
    if (0x20..=0x7e).contains(&c) && PFOCUS.load(Ordering::Relaxed) == 0 && ARMED.swap(false, Ordering::Relaxed) { FORM.lock().focus = Focus::Password; } // LOGINWINDOW: typing on an arrow-picked tile opens its field
    match c {
        b'\t' if power_tab() => {} // DIALOG2: Tab walks Name -> Password -> Sleep -> Restart -> Shut Down -> Name
        b'\n' | b'\r' | b' ' if PFOCUS.load(Ordering::Relaxed) != 0 => power_pick(PFOCUS.load(Ordering::Relaxed) - 1, "key"),
        0x20..=0x7e | 8 | 0x7f if PFOCUS.load(Ordering::Relaxed) != 0 => {} // a power button has the keyboard: it takes no text
        una_abi::KEY_RIGHT | una_abi::KEY_LEFT if arrow_pick(c == una_abi::KEY_RIGHT) => {} // LOGINWINDOW (B430): Right/Left pick the next/previous user tile
        b'\x1b' if esc_back() => {} // LOGINWINDOW: Esc from the password field goes back to picking a tile
        b'\n' | b'\r' if return_opens() => {} // LOGINWINDOW: Return on an arrow-picked tile opens its password field
        b'\x1b' => {} // R24: Esc dismisses menus only; the screen stays
        b'\t' if LOCKED.load(Ordering::Relaxed) => {} // SCREENLOCK: one editable field
        b'\t' => {
            let mut f = FORM.lock();
            f.focus = match (f.state, f.focus) {
                (State::SetPw, Focus::Old) => Focus::Password,
                (State::SetPw, Focus::Password) => Focus::Retype,
                (State::SetPw, Focus::Retype) if f.chg == CHG_OWN => Focus::Old, // SETTINGSREKEY: Old -> New -> Verify -> Old
                (State::SetPw, _) => Focus::Password,
                (State::CreateUser, Focus::Name) => Focus::Password,
                (State::CreateUser, Focus::Password) => Focus::Retype,
                (State::CreateUser, _) => Focus::Name,
                (_, Focus::Name) => Focus::Password,
                _ => Focus::Name,
            };
        }
        8 | 0x7f => {
            let mut f = FORM.lock();
            match f.focus {
                Focus::Name if LOCKED.load(Ordering::Relaxed) => {} // SCREENLOCK: read-only name
                Focus::Name => f.name_len = f.name_len.saturating_sub(1),
                Focus::Password => f.pw_len = utf8_back(&f.pw, f.pw_len), // KEYCHARS (B718): a whole UTF-8 character
                Focus::Retype => f.pw2_len = utf8_back(&f.pw2, f.pw2_len),
                Focus::Old => f.old_len = utf8_back(&f.old, f.old_len),
            }
        }
        b'\n' | b'\r' => submit(),
        0x20..=0x7e => {
            let mut f = FORM.lock();
            match f.focus {
                Focus::Name if LOCKED.load(Ordering::Relaxed) => {} // SCREENLOCK: read-only name
                Focus::Name => {
                    if f.name_len < FIELD_MAX {
                        let i = f.name_len;
                        f.name[i] = c;
                        f.name_len += 1;
                    }
                }
                Focus::Password => {
                    if f.pw_len < FIELD_MAX {
                        let i = f.pw_len;
                        f.pw[i] = c;
                        f.pw_len += 1;
                    }
                }
                Focus::Retype => {
                    if f.pw2_len < FIELD_MAX {
                        let i = f.pw2_len;
                        f.pw2[i] = c;
                        f.pw2_len += 1;
                    }
                }
                Focus::Old => {
                    if f.old_len < FIELD_MAX {
                        let i = f.old_len;
                        f.old[i] = c;
                        f.old_len += 1;
                    }
                }
            }
        }
        _ => {}
    }
    if !echo_after(echo0) {
        repaint();
    }
    true
}

fn clear_passwords(f: &mut Form) {
    f.pw = [0; FIELD_MAX];
    f.pw2 = [0; FIELD_MAX];
    f.pw_len = 0;
    f.pw2_len = 0;
    f.old = [0; FIELD_MAX]; // SETTINGSREKEY: the current password goes with the others
    f.old_len = 0;
    f.focus = if f.state == State::SetPw && f.chg == CHG_OWN { Focus::Old } else { Focus::Password };
}

/// LOGIN14: the set-password form's Enter/Set. Empty and mismatched pairs write nothing and keep the
/// form; a matching pair goes through `users::set_first_password` (refused unless the row is unset), then
/// either logs the user in (a first login) or closes back onto the root desktop (root's boot prompt).
fn submit_setpw() {
    let f = FORM.lock();
    let (pw, pw2, old) = (Typed(f.pw), Typed(f.pw2), Typed(f.old));
    let (name, nlen, plen, p2len, login_after, chg, olen) = (f.name, f.name_len, f.pw_len, f.pw2_len, f.setpw_login, f.chg, f.old_len);
    drop(f);
    if chg == CHG_OWN && olen == 0 {
        let mut f = FORM.lock();
        f.message = "Type your current password";
        f.focus = Focus::Old;
        return;
    }
    let n = &name[..nlen];
    let who = core::str::from_utf8(n).unwrap_or("?");
    if plen == 0 {
        FORM.lock().message = "Type a password";
        return;
    }
    if pw[..plen] != pw2[..p2len] {
        serial_println!("[login] set-password user={} retype mismatch (nothing written; the form stays)", who);
        let mut f = FORM.lock();
        f.message = "Passwords do not match";
        clear_passwords(&mut f);
        return;
    }
    dispatch_old(Job::SetPw { login_after, chg }, n, &pw[..plen], &old[..olen]);
}

/// INPUTSTALL M5: the set-password form's outcome, applied on the render task (the worker computed it).
fn apply_setpw(n: &[u8], login_after: bool, written: Result<(), &'static str>, session: bool) {
    let who = core::str::from_utf8(n).unwrap_or("?");
    // Its form may be gone, and a locked screen or the login screen up in its place: neither is this outcome's to take down.
    let form = setpw_form();
    if let Err(reason) = written {
        serial_println!("[login] set-password user={} NOT written reason={} (the form stays)", who, reason);
        if !form {
            return;
        }
        let mut f = FORM.lock();
        f.message = if reason == "bad-old-password" { "Current password is wrong" } else { "Could not save the password" }; // SETTINGSREKEY
        clear_passwords(&mut f);
        return;
    }
    if !login_after {
        if form {
            take_down();
            FORM.lock().state = State::Closed;
        }
        serial_println!("[login] set-password screen closed user={} (the root desktop continues)", who);
        if n == users::ROOT_NAME {
            users::installer_root_password_set(); // FIRSTBOOT (R77): the Installer advances — create-user, or the desktop
        }
        return;
    }
    match session {
        true => {
            LOGINS.fetch_add(1, Ordering::Relaxed);
            serial_println!("[login] session open user={} (first login: the password was chosen here)", who);
            close_into_session(); session_line(); // CONTINUEREST (rmbp-ledger B1121): the press's ONE `[session] opened` line (file tail). LINE-NEUTRAL, code first
        }
        false => {
            serial_println!("[login] password written but the session did not open — storage or slot refusal, NOT a credential refusal");
            let mut f = FORM.lock();
            f.state = State::Open;
            f.message = "Could not open the session";
            clear_passwords(&mut f);
        }
    }
}

/// FIRSTBOOT (R77): the create-user form's Enter/Create. Empty/mismatched/bad-name pairs keep the form; a good
/// one goes through `users::installer_create_user` (the adduser path), then the session opens for THAT user
/// (`users::login`, the call Log Out -> screen -> login makes) and the desktop ignites for them.
fn submit_create() {
    let f = FORM.lock();
    let (pw, pw2) = (Typed(f.pw), Typed(f.pw2));
    let (name, nlen, plen, p2len) = (f.name, f.name_len, f.pw_len, f.pw2_len);
    drop(f);
    let n = &name[..nlen];
    let who = core::str::from_utf8(n).unwrap_or("?");
    if pw[..plen] != pw2[..p2len] {
        serial_println!("[login] installer: create-user user={} retype mismatch (nothing written; the form stays)", who);
        let mut f = FORM.lock();
        f.message = "Passwords do not match";
        clear_passwords(&mut f);
        return;
    }
    dispatch(Job::Create, n, &pw[..plen]);
}

/// INPUTSTALL M5: the create-user form's outcome, applied on the render task.
fn apply_create(n: &[u8], made: Result<(), &'static str>, session: bool) {
    let who = core::str::from_utf8(n).unwrap_or("?");
    if let Err(why) = made {
        serial_println!("[login] installer: create-user user={} refused ({})", who, why);
        let mut f = FORM.lock();
        f.message = why;
        clear_passwords(&mut f);
        return;
    }
    match session {
        true => {
            LOGINS.fetch_add(1, Ordering::Relaxed);
            serial_println!("[login] session open user={} role=admin (R100: the first user is the administrator; root is locked)", who);
            if kb_words_pending(KB_AFTER_CREATE) { return; } close_into_session(); // KEYBOOT (B688): a root keyed by this password shows its 24 words first; Continue closes into the session
            users::installer_desktop_ignite(); session_line(); // CONTINUEREST (rmbp-ledger B1121): the press's ONE `[session] opened` line (file tail). LINE-NEUTRAL, code first
        }
        false => {
            serial_println!("[login] installer: user created but the session did not open — storage or slot refusal");
            let mut f = FORM.lock();
            f.message = "Could not open the session";
            clear_passwords(&mut f);
        }
    }
}

fn submit() {
    if kb_submit() { return; } if cu_form() { // KEYBOOT (B688): Enter on the unlock form unlocks; on the words screen it does nothing
        return submit_create();
    }
    if setpw_form() {
        return submit_setpw();
    }
    let f = FORM.lock();
    let pw = Typed(f.pw);
    let (name, nlen, plen) = (f.name, f.name_len, f.pw_len);
    drop(f);
    if !users::load_once() {
        FORM.lock().message = "Storage is not ready yet";
        return;
    }
    let n = &name[..nlen];
    let p = &pw[..plen];
    if LOCKED.load(Ordering::Relaxed) {
        return submit_unlock(n, p);
    }
    if n == users::ROOT_NAME {
        return dispatch(Job::Root, n, p);
    }
    if users::password_unset(n) == Some(true) {
        serial_println!("[login] first login user={} -> set password (LOGIN14/R65: the row has no credential yet)", core::str::from_utf8(n).unwrap_or("?"));
        open_set_password(n, true);
        return;
    }
    dispatch(Job::User, n, p);
}

/// INPUTSTALL M5: root's outcome, applied on the render task.
fn apply_root(ok: bool) {
    {
        // LOGINFLOW2 M1 (R64/R77): root logs in at the screen like anyone — by typing `root` and its password. Same one answer on a refusal.
        if !ok {
            serial_println!("[login] denied user=root (one answer for every refusal: `users::verify` decides)");
            let mut f = FORM.lock();
            f.message = "Login failed";
            clear_passwords(&mut f);
            f.focus = Focus::Password;
            return;
        }
        LOGINS.fetch_add(1, Ordering::Relaxed);
        serial_println!("[login] session open user=root");
        close_into_session(); session_line(); // CONTINUEREST (rmbp-ledger B1121): the press's ONE `[session] opened` line (file tail). LINE-NEUTRAL, code first
    }
}

/// F68 (SR10525): the shell's `login` logged the open session out, which put this screen up, and signed in or was refused.
pub fn after_shell_login(ok: bool) {
    if !is_open() {
        return;
    }
    if ok {
        LOGINS.fetch_add(1, Ordering::Relaxed);
        close_into_session();
        session_line();
    } else {
        FORM.lock().message = "Could not open the session";
        repaint();
    }
}

/// A pressed button's sign-in runs on a worker, and the form takes no key until its outcome is applied: waited for, 5 s at most.
#[cfg(feature = "loginst")]
fn submit_settle() {
    let t0 = crate::arch::ms();
    while submit_busy() && crate::arch::ms().saturating_sub(t0) < 5_000 {
        submit_drain();
        crate::arch::sched::yield_now();
    }
}

/// INPUTSTALL M5: a user's outcome (`verified`, then `session`), applied on the render task.
fn apply_user(n: &[u8], verified: bool, session: bool) {
    // LOGIN13 M1 (R63: *"this is more an installer thing anyway"*) — the screen CREATES NOBODY. Until this
    // arc an empty store turned the two fields into create-first-user (`users::create_user`, then log in),
    // which is how flight 12 put a create form over a live desktop. A user is made by root with `adduser`
    // (`fs::users::shell_verb`); the screen only logs in, so an empty store simply has nobody to verify and
    // the attempt is the same one-answer denial as any other. The root session's Log Out is refused while
    // the store is empty (LOGIN13 M3, `fs::users::root_logout_refused`), so a person is never left at a screen with
    // nobody to log in as.
    // LOGINFLOW M2 — **THE DENIAL IS DECIDED BY ONE PREDICATE AND IT GIVES ONE ANSWER.**
    //
    // `users::verify` is documented as *"one answer for 'no such user' and 'wrong password'"*, and
    // asking it HERE — ahead of `users::login`, which asks it again internally — is what keeps that
    // property reachable from this screen. The alternative (deciding from `login`'s `UsersError`) puts
    // a variant in the hand of the code that writes the message, and `users_reason` exists and is
    // helpful and would eventually be used: `Refused` vs `Volume` vs `Exists` on the glass tells an
    // attacker at the keyboard which names exist on the machine. There is no cost worth counting — a
    // second salted SHA-256 on the ONE path a human takes a few times a day.
    //
    // So: ONE message, ONE wire line, and NEITHER carries a reason. The name IS on the wire (it is
    // what was typed into a plain field, not a credential, and without it the line cannot be read
    // against the store); nothing else about the attempt is, and the password never touches a serial
    // route on any path — see this module's header.
    if !verified {
        serial_println!(
            // ⚠ THE SUFFIX MAY NOT SPELL OUT THE CASES IT REFUSES TO DISTINGUISH, and this line learned
            // that from its own gate. The first wording named them — and `x86-login.spec` §7's FORBID,
            // which exists so that a REASON can never reach this tag, matched the EXPLANATION and
            // reddened an otherwise green run. The spec was right and the line was wrong: a rule that
            // has to tell prose from payload is not a rule. Why the refusal gives nothing away is
            // `submit`'s comment and the module doc's business; what belongs HERE is the refusal, the
            // name that was typed, and the predicate that decided.
            "[login] denied user={} (one answer for every refusal: `users::verify` decides and no error variant reaches the glass or the wire)",
            core::str::from_utf8(n).unwrap_or("?")
        );
        let mut f = FORM.lock();
        f.message = "Login failed";
        for b in f.pw.iter_mut() {
            *b = 0;
        }
        f.pw_len = 0;
        f.focus = Focus::Password;
        return;
    }
    match session {
        true => {
            LOGINS.fetch_add(1, Ordering::Relaxed);
            serial_println!("[login] session open user={}", core::str::from_utf8(n).unwrap_or("?"));
            ring_refused_words(); // MEMROOM (CONDITIONS-R3 6): a keyring the memory could not open is said on this screen and as a notice
            close_into_session(); session_line(); // CONTINUEREST (rmbp-ledger B1121): the press's ONE `[session] opened` line (file tail). LINE-NEUTRAL, code first
        }
        false => {
            // The credential VERIFIED one line above and the session still did not open — a storage or
            // slot-stamp refusal, which is not a denial and must not be reported as one. Said
            // differently on the glass for the same reason the denial is said identically: a person
            // who typed the right password must not be sent to look for a typo.
            serial_println!("[login] verified but the session did not open — storage or slot refusal, NOT a credential refusal");
            let mut f = FORM.lock();
            f.message = "Could not open the session";
            for b in f.pw.iter_mut() {
                *b = 0;
            }
            f.pw_len = 0;
            f.focus = Focus::Password;
        }
    }
}

// ---------------------------------------------------------------------------
// fixture (`loginst`) — drives the same consume_key the routes call, headless
// ---------------------------------------------------------------------------

/// SO43 — **the IGNITION leg: the screen comes up because the DESKTOP exists, and for no other
/// reason.** The leg that would have caught SO43 before five flights did.
///
/// It drives [`crate::fs::users::screen_open_at_ignition`] — the seam every ignition site now calls —
/// with the tuples the two arches actually present, and asserts the CONSEQUENCE ([`is_open`]), never
/// the seam's own return:
///
///  1. **`(desktop_up = false, console_routed = true)`** — a machine with a routed console and no
///     desktop. The screen must stay DOWN. This is the arm that keeps the new rule from being "always
///     open": a check whose corpus can only produce one outcome is not a check (LAWS §5).
///  2. **`(desktop_up = true, console_routed = false)`** — **THE ORIN'S OWN TUPLE**, read off the
///     wire rather than imagined (`docs/dev/evidence/orin28/render14-boot1-desktop-menubar.log`,
///     `awk 'index($0,"[deskcascade]")'`):
///     `[deskcascade] -> CASCADED windows=2 bar=1 owns_pixels=1 route=ROUTED activate=false`
///     — `bar=1` is `desktop_up`, `activate=false` is `console_routed`. The screen MUST open.
///
/// Arm 2 is the go-red: put `console_routed` back into the rule inside `screen_open_at_ignition`
/// (`if desktop_up` -> `if desktop_up && console_routed`) and this leg reads
/// `tegra_opened=false -> FAIL —`, which is a `mbench` DEFAULT_FORBID and reds the run. That is the
/// pre-fix kernel, reproduced and refused, on the ladder — no tegra hardware in the loop, because the
/// seam is arch-neutral by construction and the board only supplies the tuple.
///
/// Headless throughout and side-effect free: the once-latch, the `HEADLESS` flag and the form state
/// are saved and put back, so the real ignition later in the boot is the one that counts.
#[cfg(feature = "loginst")]
fn ignition_leg() -> bool {
    let was_headless = HEADLESS.swap(true, Ordering::Relaxed);
    let was_once = OPENED_ONCE.swap(false, Ordering::Relaxed);
    FORM.lock().state = State::Closed;

    // 1 — a routed console is not a desktop.
    users::screen_open_at_ignition(false, true);
    let no_desktop_held = !is_open();

    // 2 — THE ORIN: the desktop exists and `activate()` returned false.
    users::screen_open_at_ignition(true, false);
    let tegra_opened = is_open();

    take_down();
    FORM.lock().state = State::Closed;
    OPENED_ONCE.store(was_once, Ordering::Relaxed);
    HEADLESS.store(was_headless, Ordering::Relaxed);

    let ok = no_desktop_held && tegra_opened;
    serial_println!(
        ":: LOGIN-IGNITION: no_desktop_held={} tegra_opened={} tuple=desktop_up:true,console_routed:false (render14 `bar=1 … activate=false`) -> {} ::",
        no_desktop_held,
        tegra_opened,
        if ok { "PASS" } else { "FAIL —" }
    );
    ok
}

/// LOGINCLOSE — **the CLOSE leg, and it is the one claim in this file that CANNOT be made headless.**
///
/// "The login screen has no close box and no pointer route" is a statement about a `wm` ROW: every
/// predicate that decides it (`controls`, `control_disc`, `hit_test`) reads a row and nothing else, so
/// with no row there is nothing to ask and a headless leg could only re-assert the source. This leg
/// therefore mints the REAL screen — one window, for the length of the leg — which is the exception to
/// this module's "the fixture NEVER opens a window" rule, and it pays for the exception by putting the
/// panel back exactly as it found it (`take_down`, which also resumes the console) before it returns.
///
/// It answers four questions, in the order a press would ask them:
///  1. **Is a cluster DRAWN?** `close_box_rect` and `control_disc_rect` are the painter's own accessor
///     — a control that is drawn is a control that can be pressed, and the inverse. All three must be
///     `None`.
///  2. **Can a press REACH the row?** `hit_test` is swept over the whole outer box on a 4 px grid,
///     chrome included, and must never name this window; `close_box_hit` is asked at every one of
///     those points and must never say yes. That is both routers' entire path to a close
///     (`wc_click_route_at` on x86, `wc_click_route` on aarch64 both ask `hit_test` FIRST).
///  3. **Could the questions have said YES?** An ARMED CONTROL ROW is minted through the SAME
///     `wm::create_at` call with ONE argument changed — the owner — and every predicate above must
///     answer yes about IT. A check whose corpus can only produce one outcome is not a check
///     (LAWS §5); this is what makes the three `None`s above a fact about the BAND.
///  4. **And if something closes the row anyway?** The leg then does the damage itself — `wm::close`
///     straight at the screen's window, which is exactly what any close route ends in and what runs
///     `winid_holders_clear` — confirms the machine really is stranded (row gone, form still `Open`),
///     and requires the next key offer to put it back ([`heal_if_row_gone`]).
///
/// Returns `(route, reopened)`. `route` is `refused` (the expected reading), `REACHABLE` (the defect:
/// a pointer can close the login screen), or `no-window` where `wm` could name no surface in this
/// harness — never a silent pass, and `no-window` is the reading on the aarch64 `virt` leg, which
/// builds no desktop. The x86 WC ladder is where the claim is proven.
#[cfg(feature = "loginst")]
fn close_leg() -> (&'static str, bool) {
    /// The sweep's pitch in panel pixels. The close disc is `theme::CONTROL_BOX` across (24 px at the
    /// current metrics) and the discs sit a `GAP` apart, so 4 px cannot step over one.
    const STEP: usize = 4;
    // The REAL screen, not the headless form. `open` refuses a form that is already `Open` (the
    // ignition guard), so a screen the boot already put up — headless, because the panel may not have
    // existed then — is walked back one step first and re-opened against the panel that exists now.
    HEADLESS.store(false, Ordering::Relaxed);
    FORM.lock().state = State::Closed;
    open();
    let win = WIN.load(Ordering::Relaxed);
    let Some(info) = wm::info(win) else {
        take_down();
        FORM.lock().state = State::Closed;
        return ("no-window", false);
    };
    let bx = info.x.saturating_sub(wm::BORDER());
    let by = info.y.saturating_sub(wm::TITLE_H() + wm::BORDER());
    let bw = info.w.saturating_mul(info.scale).saturating_add(2 * wm::BORDER());
    let bh = info
        .h
        .saturating_mul(info.scale)
        .saturating_add(wm::TITLE_H() + 2 * wm::BORDER());
    // 1 — nothing is drawn to press.
    let no_cluster = wm::close_box_rect(win).is_none()
        && wm::control_disc_rect(win, wm::Ctrl::Minimise).is_none()
        && wm::control_disc_rect(win, wm::Ctrl::Zoom).is_none();
    // 2 — and no press reaches the row, anywhere on it.
    let (mut named, mut disc, mut samples) = (false, false, 0usize);
    let mut y = by;
    while y < by + bh {
        let mut x = bx;
        while x < bx + bw {
            samples += 1;
            if matches!(wm::hit_test(x as i32, y as i32), Some((w, _, _)) if w == win) {
                named = true;
            }
            if wm::close_box_hit(win, x as i32, y as i32) {
                disc = true;
            }
            x += STEP;
        }
        y += STEP;
    }
    // 3 — THE ARMED CONTROL. One argument different from the screen's own create: the owner. `1` is an
    // ordinary user ASID (the `slot + 1` bias user owners are built from), so it is neither the
    // shell/desktop band nor the kernel band `close_owner` refuses, and it is the row every app on the
    // glass is. It shares the screen's surface for the instant it exists — it is a stand-in for the
    // ROW, not for the app — and it is closed before anything else happens.
    let ctrl = wm::create_at_native(
        1,
        surf().as_mut_ptr() as usize,
        super::super::metrics::size(W) * super::super::metrics::size(H()) * 4,
        super::super::metrics::size(W) as u32,
        super::super::metrics::size(H()) as u32,
        (super::super::metrics::size(W) * 4) as u32,
        b"Log in",
        info.x,
        info.y,
    );
    let control_armed = match wm::close_box_rect(ctrl) {
        Some((cx, cy, d)) => {
            let (hx, hy) = ((cx + d / 2) as i32, (cy + d / 2) as i32);
            wm::close_box_hit(ctrl, hx, hy)
                && matches!(wm::hit_test(hx, hy), Some((w, _, _)) if w == ctrl)
        }
        None => false,
    };
    if ctrl != wm::WIN_NONE {
        wm::close(ctrl);
    }
    let route = if !control_armed {
        // The control could not answer YES about a row that HAS a close box, so this run's three
        // `None`s prove nothing at all. Said as its own token rather than folded into a pass.
        "no-control"
    } else if no_cluster && !named && !disc {
        "refused"
    } else {
        "REACHABLE"
    };
    // SO44 — **AND WHAT DOES A PRESS AT THE CENTRE OF THIS ROW ACTUALLY DO?** LOGINCLOSE asked "can
    // the pointer CLOSE this row" and never asked this one, and the two answers are not the same
    // answer: a press that reaches nothing does not stop, it falls to whatever is UNDERNEATH, and the
    // row under a centred login screen is the desktop's own console/shell window. Both arch routers
    // then RAISE and FOCUS that row (`wc_click_route_at` on x86, `wc_click_route` on aarch64, each
    // after `hit_test` names an id), which puts it above the screen — Peter, render14: *"the login
    // window appeared over the top of the gui and when i click it it went away."*
    //
    // READ-ONLY and no verdict: `hit_test` is a pure read over the window table; nothing is pressed,
    // raised or focused by this line.
    //
    // ⚠ **`FALLS-THROUGH` IS THE EXPECTED READING AND IT IS NOT THE DEFECT ANY MORE — READ THIS BEFORE
    // "FIXING" IT.** When LOGINBOOT printed this probe the reading WAS the defect, because nothing
    // stopped the press. Two arcs have landed since and neither one changed this line, deliberately:
    //  * SESSGATE made the screen MODAL AT THE ROUTER (`fs::users::screen_press`, asked first in
    //    `video/strip.rs:780` and repeated at `arch/x86_64/syscall.rs:7452`), so the press never
    //    reaches `hit_test` at all while the screen is up.
    //  * LOGINFLOW made the press the SCREEN'S (`press_swallow` -> `ctl_at`), so it now lands on a
    //    control instead of on nothing.
    // The ROW still does not hit-test, and MUST NOT: `wm::hit_test` naming an `owner_asid == 0` row is
    // the REJECTED alternative both SO36 and SO44 record, because it hands the screen a close box back
    // (LOGINCLOSE's measured defect) and gates only the points INSIDE the rectangle. So `MODAL` here
    // would mean the belt had been cut. What this line is for now is the standing proof of WHY the
    // modality has to live at the router: it names, every witness boot, the row that WOULD have taken
    // the press. The claim about what the press actually does is [`control_leg`]'s, which drives the
    // live router and asks the screen what it heard.
    let (cxp, cyp) = (
        info.x.saturating_add(info.w.saturating_mul(info.scale) / 2) as i32,
        info.y.saturating_add(info.h.saturating_mul(info.scale) / 2) as i32,
    );
    let beneath = wm::hit_test(cxp, cyp);
    serial_println!(
        "[login] press-probe win={} centre=({},{}) hit={} verdict={} (SO44: the ROW under the screen's own centre — FALLS-THROUGH/NOBODY is the EXPECTED reading and names the row a press WOULD have reached; the screen's modality is the ROUTER's, not the row's, so MODAL here would mean the hit_test band skip had been cut and the close box was back)",
        win,
        cxp,
        cyp,
        match beneath {
            Some((w, _, _)) => w,
            None => wm::WIN_NONE,
        },
        match beneath {
            Some((w, _, _)) if w == win => "MODAL",
            Some(_) => "FALLS-THROUGH",
            None => "NOBODY",
        }
    );
    // 4 — the belt. `wm::close` at the screen's own row is what every close route ends in, and it is
    // what runs `winid_holders_clear` on the `"login"` holder.
    wm::close(win);
    let stranded = WIN.load(Ordering::Relaxed) == wm::WIN_NONE && is_open();
    let _ = consume_key(b'\t'); // any key: the offer is where the repair runs
    let reopened = stranded
        && is_open()
        && WIN.load(Ordering::Relaxed) != wm::WIN_NONE
        && FORM.lock().windowed;
    serial_println!(
        "[login] close-leg win={} box={}x{} at ({},{}) samples={} cluster_drawn={} hit_named={} close_disc={} control_armed={} stranded={} reopened={} route={}",
        win, bw, bh, bx, by, samples, !no_cluster, named, disc, control_armed, stranded, reopened, route
    );
    // The panel goes back exactly as it was found: the row freed, the console resumed, the form down.
    take_down();
    FORM.lock().state = State::Closed;
    (route, reopened)
}

/// LOGINFLOW M1/M2/M3 — **THE CONTROL LEG: the three milestones driven through the LIVE ROUTER, with
/// the pointer, on a real row.**
///
/// Everything else in this file is measured on the headless form, which is right for a state machine
/// and cannot say anything at all about the thing Peter is about to do — put a finger on the glass.
/// `login_press_fixture` (SESSGATE) proved the BARRIER at `strip::press_route`; this leg proves the
/// CONSEQUENCE one frame higher, at the entry the board's own input path calls, and it proves the
/// other half of SO44's rule: *a press inside the rectangle belongs to the screen*.
///
/// B121's lesson is the reason it is driven from the top and not from `press_swallow`:
/// `winmenu::selftest` was green on every x86 boot for months while the metal press was inert, because
/// the fixture called `press_at` directly and the ROUTER had no arm that reached it. A leg that calls
/// `press_swallow` itself would pass on a tree whose router gate had been deleted. `press` here is
/// `fs::users::screen_press_via_router` — `wc_click_route_at` on x86, `strip::press_route` on aarch64
/// (see that function for why the two differ) — and `route` names which, on the verdict line.
///
/// The legs, in the order a person performs them:
///  1. **ROUND TRIP.** `panel_of` (surface -> panel) is the inverse of [`local_of`] (panel -> surface),
///     and a fixture that computed its press points with arithmetic of its own would be measuring that
///     arithmetic. So every point is round-tripped through BOTH before it is used: the panel point for
///     a control must map back to exactly that control. If this term is false the leg's own coordinates
///     are wrong and nothing below it means anything.
///  2. **OUTSIDE — the control, and it is what keeps `answered` from being a constant.** A press at
///     `(0, 0)`, the FITTS corner the crystal claims, must be CONSUMED (SO36: no furniture answers
///     before a session) and must answer NO control. A `ctl_at` that said yes to everything would pass
///     every leg below and fail this one.
///  3. **THE FIELDS.** A press on the password field focuses the password field; a press on the name
///     field focuses the name field. This is the caret that did not move.
///  4. **THE USER ROW.** A press on row 0 picks row 0's name OUT OF THE STORE and moves to the
///     password — asserted against `users::name_at(0)`, not against a name the fixture chose, so the
///     leg cannot pass by agreeing with itself. Skipped, reported `rows=0`, where the store is empty.
///  5. **THE BUTTON IS THE WAY IN.** The credential is typed with the keys and submitted with the
///     POINTER — `Ctl::Button`, never Enter, because Enter is `consume_key`'s path and is already
///     proven by [`screen_fixture`]. A session must open under the typed name.
///  6. **AND THE WAY OUT.** `logout` (the crystal's own Log Out row) must bring the screen back, and a
///     press on the returned screen must be OWNED again — the round trip closed, which is the thing a
///     second person sitting down at this machine depends on.
///
/// GO-RED, by re-opening SO44's seam: delete the `#[cfg(feature = "login")] if
/// crate::fs::users::screen_press(x, y) { … return true; }` statement from either router and the press
/// falls through to the window arm, which raises the row BENEATH the screen. The router still answers
/// `true` (it consumed the press for that row), so `*_press` stays true — and `pw_focus`, `nm_focus`
/// and `opened` all go false, because `press_swallow` was never called. The leg names it and reds.
///
/// Side-effect free by the same contract as [`close_leg`]: it mints the real screen, and it puts the
/// panel back exactly as it found it — row closed, console resumed, form down, no session.
#[cfg(feature = "loginst")]
fn control_leg(
    name: &[u8],
    password: &[u8],
    press: fn(i32, i32) -> bool,
    route: &'static str,
    logout: fn() -> bool,
) -> bool {
    // The REAL screen, on the panel that exists now — `close_leg`'s own preamble and for its reason.
    HEADLESS.store(false, Ordering::Relaxed);
    FORM.lock().state = State::Closed;
    open();
    let win = WIN.load(Ordering::Relaxed);
    if wm::info(win).is_none() {
        take_down();
        FORM.lock().state = State::Closed;
        serial_println!(
            ":: LOGIN-CONTROL: route={} -> SKIP — `wm` named no surface in this harness (the aarch64 `virt` leg builds no desktop; the x86 WC ladder is where this claim is proven) ::",
            route
        );
        return true;
    }
    /// SURFACE -> PANEL, the inverse of [`local_of`], used ONLY to aim the press.
    fn panel_of(c: Ctl) -> Option<(i32, i32)> {
        let info = wm::info(WIN.load(Ordering::Relaxed))?;
        let (rx, ry, rw, rh) = ctl_rect(c, false);
        let s = info.scale.max(1);
        Some((
            (info.x + super::super::metrics::edge(rx + rw / 2) * s) as i32,
            (info.y + super::super::metrics::edge(ry + rh / 2) * s) as i32,
        ))
    }
    // 1 — the leg's own arithmetic, checked before it is trusted.
    let round_trip = [Ctl::NameField, Ctl::PwField, Ctl::Button].iter().all(|&c| {
        matches!(panel_of(c), Some((x, y)) if local_of(x, y).and_then(|(lx, ly)| ctl_at(lx, ly, false)) == Some(c))
    });
    // 2 — OUTSIDE: consumed, and no control answered.
    let a0 = PRESS_ANSWERED.load(Ordering::Relaxed);
    let out_press = press(0, 0);
    let out_quiet = PRESS_ANSWERED.load(Ordering::Relaxed) == a0;
    // 3 — the two fields.
    let (pw_press, pw_focus) = match panel_of(Ctl::PwField) {
        Some((x, y)) => (press(x, y), FORM.lock().focus == Focus::Password),
        None => (false, false),
    };
    let (nm_press, nm_focus) = match panel_of(Ctl::NameField) {
        Some((x, y)) => (press(x, y), FORM.lock().focus == Focus::Name),
        None => (false, false),
    };
    // 4 — the user row, against the STORE's own name.
    let rows = user_rows();
    let row_ok = if rows == 0 {
        true
    } else {
        match panel_of(Ctl::User(0)) {
            Some((x, y)) => {
                let _ = press(x, y);
                let mut nb = [0u8; users::NAME_MAX];
                match users::name_at(0, &mut nb) {
                    Some(n) => {
                        let f = FORM.lock();
                        f.name_len == n && f.name[..n] == nb[..n] && f.focus == Focus::Password
                    }
                    None => false,
                }
            }
            None => false,
        }
    };
    // 5 — the credential typed, and submitted WITH THE POINTER.
    if let Some((x, y)) = panel_of(Ctl::NameField) {
        let _ = press(x, y);
    }
    for _ in 0..FIELD_MAX {
        let _ = consume_key(8); // clear whatever step 4 picked: this leg types its own name
    }
    for &b in name {
        let _ = consume_key(b);
    }
    if let Some((x, y)) = panel_of(Ctl::PwField) {
        let _ = press(x, y);
    }
    for &b in password {
        let _ = consume_key(b);
    }
    let btn_press = match panel_of(Ctl::Button) {
        Some((x, y)) => press(x, y),
        None => false,
    };
    settle();
    let mut nb = [0u8; users::NAME_MAX];
    submit_settle();
    let opened = !is_open() && matches!(users::whoami(&mut nb), Some(n) if &nb[..n] == name);
    // 6 — the way out, and the screen owning the pointer again on the other side of it.
    let logout_ok = logout();
    let back = is_open() && users::whoami(&mut nb).is_none();
    let (back_press, back_focus) = match panel_of(Ctl::PwField) {
        Some((x, y)) => (press(x, y), FORM.lock().focus == Focus::Password),
        None => (false, false),
    };
    let ok = round_trip
        && out_press
        && out_quiet
        && pw_press
        && pw_focus
        && nm_press
        && nm_focus
        && row_ok
        && btn_press
        && opened
        && logout_ok
        && back
        && back_press
        && back_focus;
    serial_println!(
        ":: LOGIN-CONTROL: route={} win={} round_trip={} outside_consumed={} outside_quiet={} pw_press={} pw_focus={} nm_press={} nm_focus={} rows={} row_picked={} button_press={} opened={} logout={} screen_back={} back_press={} back_focus={} answered={} swallowed={} -> {} ::",
        route, win, round_trip, out_press, out_quiet, pw_press, pw_focus, nm_press, nm_focus, rows,
        row_ok, btn_press, opened, logout_ok, back, back_press, back_focus,
        PRESS_ANSWERED.load(Ordering::Relaxed), PRESS_SWALLOWED.load(Ordering::Relaxed),
        if ok { "PASS" } else { "FAIL —" }
    );
    // The panel goes back exactly as it was found (`close_leg`'s contract).
    users::logout();
    take_down();
    FORM.lock().state = State::Closed;
    ok
}

/// The fixtures' wait for a submit's answer: its password work runs on another core and the form takes no key meanwhile.
/// Without it each leg read the form before the answer, and every later login of the lane met a busy form.
#[cfg(feature = "loginst")]
pub fn settle() {
    while submit_busy() {
        submit_drain(); // its own bound ends the wait
        #[cfg(target_arch = "x86_64")]
        crate::arch::sched::sleep_ms(5);
        #[cfg(target_arch = "aarch64")]
        crate::arch::sched::yield_now();
    }
}
/// A person signs in at the screen that is up, and again while it says "Could not finish - try again" (another fixture may
/// hold the password worker's core past the form's 15 s). `true` = `name`'s session is open.
#[cfg(feature = "loginst")]
pub fn sign_in(name: &[u8], password: &[u8]) -> bool {
    for _ in 0..6 {
        type_in(name, password);
        enter();
        if FORM.lock().message != "Could not finish - try again" || !is_open() {
            break;
        }
    }
    let mut nb = [0u8; users::NAME_MAX];
    !is_open() && matches!(users::whoami(&mut nb), Some(n) if &nb[..n] == name)
}
/// Both fields, typed.
#[cfg(feature = "loginst")]
fn type_in(name: &[u8], password: &[u8]) {
    { let mut f = FORM.lock(); f.name_len = 0; f.pw_len = 0; f.focus = Focus::Name; }
    name.iter().for_each(|&b| { let _ = consume_key(b); });
    let _ = consume_key(b'\t');
    password.iter().for_each(|&b| { let _ = consume_key(b); });
}

/// BP-security-20's leg: a submit that is right for one person but slow, given up on, and then a wrong password for another.
#[cfg(feature = "loginst")]
pub mod late {
    use super::*;
    /// A worker whose number is this or later waits after its password check (0 = none waits).
    static HOLD: AtomicU32 = AtomicU32::new(0);
    static CHECKED: AtomicU32 = AtomicU32::new(0);
    pub(super) static ENDED: AtomicU32 = AtomicU32::new(0);
    pub(super) static BOUND: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(SUBMIT_BOUND_MS);

    fn nap() {
        #[cfg(target_arch = "x86_64")]
        crate::arch::sched::sleep_ms(5);
        #[cfg(target_arch = "aarch64")]
        crate::arch::sched::yield_now();
    }
    pub(super) fn hold(n: u32) {
        CHECKED.store(n, Ordering::Release);
        while n != 0 && (1..=n).contains(&HOLD.load(Ordering::Acquire)) {
            nap();
        }
    }
    fn wait(bound: u64, f: impl Fn() -> bool) -> bool {
        let t0 = crate::arch::ms();
        while !f() {
            if crate::arch::ms().saturating_sub(t0) > bound {
                return false;
            }
            nap();
        }
        true
    }

    /// The screen is up. `ok` = the late worker opened nothing and the second submit got its own answer.
    pub fn leg(name: &[u8], password: &[u8], other: &[u8], wrong: &[u8]) -> &'static str {
        let mut word = "no-turn"; // another fixture kept the worker's core: nothing was tried
        for _ in 0..6 {
            let slow = NUMBER.load(Ordering::Acquire) + 1;
            HOLD.store(slow, Ordering::Release);
            type_in(name, password);
            let _ = consume_key(b'\n');
            if !wait(SUBMIT_BOUND_MS, || CHECKED.load(Ordering::Acquire) == slow) {
                HOLD.store(0, Ordering::Release);
                settle();
                if !is_open() {
                    return "early"; // it got its turn at the last moment, and signed in
                }
                continue;
            }
            BOUND.store(0, Ordering::Relaxed);
            settle(); // the form gives up while the worker waits
            BOUND.store(SUBMIT_BOUND_MS, Ordering::Relaxed);
            let gave_up = is_open() && FORM.lock().message == "Could not finish - try again";
            type_in(other, wrong);
            let _ = consume_key(b'\n');
            HOLD.store(slow + 1, Ordering::Release); // the slow one goes on, with the second submit in flight
            let ended = wait(SUBMIT_BOUND_MS, || ENDED.load(Ordering::Acquire) == slow);
            submit_drain();
            HOLD.store(0, Ordering::Release);
            settle();
            if users::session_key() != 0 || !is_open() {
                return "fail";
            }
            word = if !gave_up { "not-given-up" } else if !ended { "stuck" } else { "ok" };
            if FORM.lock().message == "Login failed" {
                return word;
            }
            word = "no-answer"; // the second one had no turn in its 15 s: again
        }
        word
    }

    /// The screen is up with nobody logged in, and is again after it. `name` unlocks, then changes the password, and Log Out
    /// comes while the worker computes. `ok` = the late outcome left the login screen up, with its keys, and wrote nothing.
    pub fn logout_leg(name: &[u8], password: &[u8]) -> &'static str {
        for setpw in [false, true] {
            let mut turn = false;
            for _ in 0..6 {
                if !sign_in(name, password) {
                    return "no-login";
                }
                let up = if setpw { let _ = open_change_password(name); setpw_form() } else { lock() };
                if !up {
                    reopen_after_logout();
                    return "no-form";
                }
                let slow = NUMBER.load(Ordering::Acquire) + 1;
                HOLD.store(slow, Ordering::Release);
                let feed = |s: &[u8]| s.iter().for_each(|&b| { let _ = consume_key(b); });
                feed(password);
                if setpw {
                    feed(b"\tin-flight-pw\tin-flight-pw");
                }
                feed(b"\n");
                turn = wait(SUBMIT_BOUND_MS, || CHECKED.load(Ordering::Acquire) == slow);
                reopen_after_logout();
                HOLD.store(0, Ordering::Release);
                let ended = !turn || wait(SUBMIT_BOUND_MS, || ENDED.load(Ordering::Acquire) == slow);
                settle();
                if !is_open() || users::session_key() != 0 || !consume_key(b'x') {
                    open(); // nobody is logged in and no screen is up: the rest of the lane needs one
                    return if setpw { "setpw-down" } else { "unlock-down" };
                }
                if !ended {
                    return "stuck";
                }
                if turn {
                    break; // else another fixture kept the worker's core: again
                }
            }
            if !turn {
                return "no-turn";
            }
        }
        if users::verify(name, password) { "ok" } else { "written" }
    }
}
/// Return, and its answer.
#[cfg(feature = "loginst")]
fn enter() {
    let _ = consume_key(b'\n');
    settle();
}

/// M3 fixture: the screen is driven by keys exactly as a route offers them. Esc must leave the form up;
/// a wrong password must leave it up with a message and the session closed; the right password must
/// open the session and take the screen down; with the screen down a key must pass through; Log Out
/// must put the screen back with the session closed; and (M4) a SECOND login through the same form
/// must open a NEW session. Headless throughout (module doc) EXCEPT [`close_leg`], which runs first,
/// needs one real `wm` row to make a claim about, and puts the panel back before the rest begins;
/// leaves the
/// screen CLOSED and no session open, so the rest of the boot is exactly the pre-fixture world.
/// `logout` is the Log Out route under test — M4 hands in `crystal::logout_row_fire`, which finds the
/// **Log Out row** in the SHARD tree, resolves it through the menu's own pure `item_at`, and fires it.
#[cfg(feature = "loginst")]
pub fn screen_fixture(
    name: &[u8],
    password: &[u8],
    wrong: &[u8],
    logout: fn() -> bool,
    press: fn(i32, i32) -> bool,
    route: &'static str,
) -> bool {
    // SO43 — the IGNITION leg goes FIRST OF ALL: it is headless, it drives the ignition seam rather
    // than the form, and it saves and restores the once-latch, so it must run before anything else
    // has touched either. Its own `:: LOGIN-IGNITION:` line carries its verdict; it is folded into
    // `ok` below as well, because a screen that never ignites makes every leg under it moot.
    let ignition_ok = ignition_leg();
    // LOGINCLOSE — FIRST, because it is the only leg that needs a real window and the rest of the
    // fixture must run on the headless form the ladder expects. It leaves the screen down and the
    // console resumed, which is the state `open` below assumes.
    let (close_route, reopened) = close_leg();
    // LOGINFLOW — the CONTROL leg goes SECOND, for close_leg's own two reasons and one of its own: it
    // needs the REAL row (so it belongs beside the only other leg that mints one), it leaves the panel
    // exactly as close_leg does (row closed, console resumed, form down, no session), and it must run
    // BEFORE the headless battery below, which takes the form away from the glass for the rest of the
    // fixture. It carries its own `:: LOGIN-CONTROL:` verdict; it is folded into `ok` as well, because
    // a screen whose controls do not answer is a screen nobody can use whatever the state machine says.
    let control_ok = control_leg(name, password, press, route, logout);
    HEADLESS.store(true, Ordering::Relaxed);
    open();
    let feed = |s: &[u8]| {
        for &b in s {
            let _ = consume_key(b);
        }
    };
    let _ = consume_key(b'\x1b');
    let esc_kept = is_open();
    feed(name);
    let _ = consume_key(b'\t');
    feed(wrong);
    enter();
    let mut nb = [0u8; users::NAME_MAX];
    let wrong_kept = is_open() && users::whoami(&mut nb).is_none() && FORM.lock().message == "Login failed";
    submit_settle(); // the button the control leg pressed
    // The keys before this may have gone to a picked user tile: the form is set, not typed.
    ARMED.store(false, Ordering::Relaxed);
    PFOCUS.store(0, Ordering::Relaxed);
    {
        let mut f = FORM.lock();
        f.name[..name.len()].copy_from_slice(name);
        f.name_len = name.len();
        clear_passwords(&mut f);
        f.focus = Focus::Password;
    }
    feed(password);
    enter();
    let opened = !is_open() && matches!(users::whoami(&mut nb), Some(n) if &nb[..n] == name);
    let passes_through = !consume_key(b'x'); // with the screen down, keys reach the console again
    let logout_ok = logout();
    let back = is_open() && users::whoami(&mut nb).is_none();
    // M4 — a SECOND login opens a NEW session. Driven through the SAME form the first one used:
    // Log Out left the fields cleared and the focus on Name (`open`), so this is exactly what a
    // person does. Another principal is the same path — `submit` re-reads `users::count()` and calls
    // the same `users::login`, which stamps the session principal and ensures that name's home.
    feed(name);
    let _ = consume_key(b'\t');
    feed(password);
    enter();
    let second = !is_open()
        && matches!(users::whoami(&mut nb), Some(n) if &nb[..n] == name)
        && LOGINS.load(Ordering::Relaxed) >= 2;
    users::logout();
    // teardown: the screen closed, nothing open, the once-latch left for the real ignition
    take_down();
    FORM.lock().state = State::Closed;
    HEADLESS.store(false, Ordering::Relaxed);
    // LOGINCLOSE — `close_box_refused` is the CLOSE leg's verdict as a boolean the scorer can read:
    // TRUE means the pointer was measured to have no way in (`route=refused`), and it is also true for
    // `no-window`, where there was no row to make a claim about at all — the route token on the same
    // line says WHICH, so a harness that wants the strong reading asks for `close_route=refused`, and
    // a leg the harness could not run never reds a board it did not run on. `REACHABLE` and
    // `no-control` — a defect, and a control that could not fire — are the two readings that FAIL.
    let close_box_refused = matches!(close_route, "refused" | "no-window");
    // And the belt is required exactly where it could run: a harness that had a row must have seen the
    // stranded screen put back by the next key (`reopened`); one that had none has nothing to show.
    let heal_ok = close_route == "no-window" || reopened;
    let ok = esc_kept && wrong_kept && opened && passes_through && logout_ok && back && second && close_box_refused && heal_ok && ignition_ok && control_ok; #[cfg(feature = "loginst")] notice_fixture(); // NOTICE (same-line fold, own witness)
    serial_println!(
        ":: LOGIN-SCREEN: window=no esc_kept={} wrong_kept={} opened={} passes_through={} logout={} back_after_logout={} second_login={} logins={} close_box_refused={} close_route={} reopened={} heals={} ignition={} control={} -> {} ::",
        esc_kept, wrong_kept, opened, passes_through, logout_ok, back, second, LOGINS.load(Ordering::Relaxed), close_box_refused, close_route, reopened, HEALS.load(Ordering::Relaxed), ignition_ok, control_ok, if ok { "PASS" } else { "FAIL —" }
    );
    ok
}

/// LOGIN13 M3 fixture (`loginst`): did the screen get a REAL `wm` row this open (not the headless form)?
#[cfg(feature = "loginst")]
pub fn fixture_windowed() -> bool {
    FORM.lock().windowed && WIN.load(Ordering::Relaxed) != wm::WIN_NONE
}

/// LOGIN13 M3 fixture (`loginst`): is the form open with exactly `name` in the name field and the focus
/// on the password field (`password = true`) or the name field? What the router's keys must have done.
#[cfg(feature = "loginst")]
pub fn fixture_form_is(name: &[u8], password: bool) -> bool {
    let f = FORM.lock();
    f.state == State::Open && f.name_len == name.len() && f.name[..name.len()] == *name && (f.focus == Focus::Password) == password
}

/// LOGIN13 M3 fixture (`loginst`): put the screen back where the rest of the battery expects it — no
/// row, console resumed, form `Closed` (a login leaves it `Session`, which no later leg starts from).
/// LOGIN14 fixture: the set-password form is up for `name`.
#[cfg(feature = "loginst")]
pub fn fixture_setpw_for(name: &[u8]) -> bool {
    let f = FORM.lock();
    f.state == State::SetPw && f.name_len == name.len() && f.name[..name.len()] == *name
}

#[cfg(feature = "loginst")]
pub fn fixture_reset() {
    take_down();
    FORM.lock().state = State::Closed;
}

// ---------------------------------------------------------------------------
// LOGOUTUI (R70) — the refused Log Out says why. DIALOG2 (B404): through the alert widget, not a login window
// ---------------------------------------------------------------------------

/// LOGOUTUI: the refused Log Out's alert plus its witness — the ONE call both refusal routes make
/// (`reopen_after_logout`, and the shell's `logout` through `users::log_out_to_screen`). DIALOG2: an ERROR, so it
/// is the alert widget (`dialog::notice` sorts `Log Out` as an error), opened at once (both callers are window-safe).
pub fn refused_alert(reason: &'static str) {
    let text: &[u8] = match reason {
        "no-users" => b"add a user first (adduser <name>)",
        "storage-not-up" => b"the user store is not mounted",
        _ => b"Log Out was refused",
    };
    let _ = crate::video::dialog::notice(b"Log Out", text);
    crate::video::dialog::open_now();
    serial_println!(":: LOGOUTUI: reason={} alert=open -> PASS ::", reason);
}

/// NOTICE fixture (DIALOG2): two notices through THE router — information becomes a toast, an error the alert
/// (app-modal, answered by its default) — and the login screen never opens for either.
#[cfg(feature = "loginst")]
fn notice_fixture() {
    let dwas = crate::video::dialog::headless(true);
    let held = crate::video::notify::fixture_hold();
    FORM.lock().state = State::Closed;
    let t0 = crate::video::notify::queued();
    let _ = crate::video::dialog::notice(b"Fixture-A", b"first line\nsecond line");
    let to_toast = crate::video::notify::queued() == t0 + 1 && !crate::video::dialog::is_up();
    let _ = crate::video::dialog::notice(b"Storage read-only", b"changes were not saved");
    crate::video::dialog::open_now();
    let to_dialog = crate::video::dialog::is_up();
    crate::video::dialog::answer(crate::video::dialog::Answer::Default);
    let dismissed = !crate::video::dialog::is_up();
    let screen = is_open();
    crate::video::notify::fixture_drain();
    crate::video::notify::fixture_hold_restore(held);
    crate::video::dialog::headless(dwas);
    let ok = to_toast && to_dialog && dismissed && !screen;
    serial_println!(
        ":: NOTICE: title=Fixture-A to=toast:{} error=dialog:{} dismissed={} screen={} -> {} ::",
        to_toast as u8, to_dialog as u8, dismissed as u8, screen as u8, if ok { "PASS" } else { "FAIL" }
    );
}

// ---------------------------------------------------------------------------
// SCREENLOCK — lock the session without ending it
// ---------------------------------------------------------------------------

/// SCREENLOCK: the screen is up in LOCKED mode (name read-only, title "Locked"). Set by [`lock`], cleared by [`take_down`].
static LOCKED: AtomicBool = AtomicBool::new(false);
static UNLOCKS: AtomicU32 = AtomicU32::new(0);
/// SCREENLOCK: [`close_into_session`]'s furniture branch was taken (`SWEPT` was set) — the unlock path must leave this untouched.
static LOCK_REIGNITED: AtomicU32 = AtomicU32::new(0);

/// **Lock the session.** The login screen comes up over the live desktop, in locked mode: the name is the
/// session user's and cannot be edited, the modal pin (LOGINZ) keeps it on top, and NOTHING is swept — the
/// session's programs and windows stay alive beneath. A correct password closes the screen back onto the
/// session ([`submit_unlock`]); a wrong one is the login screen's own "Login failed".
///
/// Refused (`false`) when there is no session, when the screen is already up, or when the session's row has
/// no credential to unlock with (a lock nobody can lift is a dead machine).
pub fn lock() -> bool { crate::video::lock::enter(crate::video::lock::Cause::Key) } #[doc = "AUTOLOCK (B712): THE SHARED PASSWORD FIELD — the locked screen (the session's name read-only, the password field, its verdict through `apply_unlock`) with no veil of its own; `video::lock::enter` opens it, then veils the window table. Every other caller asks [`lock`], so every lock is AUTOLOCK's (cause, count, veil). LINE-NEUTRAL fold, code first."] pub fn lock_screen() -> bool {
    let mut nb = [0u8; users::NAME_MAX];
    let Some(n) = users::whoami(&mut nb) else {
        serial_println!("[login] lock refused (no session)");
        return false;
    };
    if is_open() || users::password_unset(&nb[..n]) != Some(false) {
        serial_println!("[login] lock refused (screen already up, or the session user has no password to unlock with)");
        return false;
    }
    {
        let mut f = FORM.lock();
        f.state = State::Closed; // `open_as` starts from a down screen; the session state is restored by the unlock
    }
    LOCKED.store(true, Ordering::Relaxed); #[cfg(feature = "lumen")] crate::keyring::door_lock("lock-screen"); // RINGLOGIN (B465): the ring locks with the screen
    open_as(State::Open);
    let mut f = FORM.lock();
    f.name[..n].copy_from_slice(&nb[..n]);
    f.name_len = n;
    f.focus = Focus::Password;
    drop(f);
    serial_println!("[login] screen locked user={} (the session stays open; nothing swept)", core::str::from_utf8(&nb[..n]).unwrap_or("?"));
    repaint();
    true
}

/// SCREENLOCK: the locked screen's Enter. Verify against the store; right closes back onto the session
/// WITHOUT `users::login` (the session never ended: no new epoch, no re-stamp) and without the
/// furniture branch of [`close_into_session`]; wrong is the login screen's answer.
fn submit_unlock(n: &[u8], p: &[u8]) {
    dispatch(Job::Unlock, n, p);
}

/// INPUTSTALL M5: the lock screen's outcome, applied on the render task.
fn apply_unlock(n: &[u8], verified: bool) {
    if !LOCKED.load(Ordering::Relaxed) || !session_is(n) {
        serial_println!("[login] unlock dropped user={} reason=session-gone", core::str::from_utf8(n).unwrap_or("?"));
        return;
    }
    if !verified { crate::video::lock::wrong(WIN.load(Ordering::Relaxed)); // AUTOLOCK (B712): counted, the card shakes (video/lock.rs). LINE-NEUTRAL fold, code first.
        serial_println!("[login] denied user={} (locked; one answer for every refusal)", core::str::from_utf8(n).unwrap_or("?"));
        let mut f = FORM.lock();
        f.message = "Login failed";
        clear_passwords(&mut f);
        return;
    }
    UNLOCKS.fetch_add(1, Ordering::Relaxed);
    serial_println!("[login] unlocked user={}", core::str::from_utf8(n).unwrap_or("?"));
    ring_refused_words(); // MEMROOM (CONDITIONS-R3 6): said on the lock screen's line and as a notice
    take_down(); // clears LOCKED, closes the row, resumes the console
    if SWEPT.load(Ordering::Acquire) {
        LOCK_REIGNITED.fetch_add(1, Ordering::Relaxed); // never on this path: a lock sweeps nothing
    }
    FORM.lock().state = State::Session; crate::video::lock::opened(); // AUTOLOCK (B712): the row is down — the veil lifts, every row repaints in one composite (video/lock.rs). LINE-NEUTRAL fold, code first.
}

/// MEMROOM (SBRKCEIL §S2, CONDITIONS-R3 6): the login's ring KDF found no memory in one piece (`keyring`): the
/// person is signed in and the keyring stays locked. Said on this surface's own status line and as one notice.
fn ring_refused_words() {
    #[cfg(feature = "lumen")]
    if let Some(m) = crate::keyring::door_refused_take() {
        // REVIEW-0f144c0c4 condition 2: a busy run (the press waited up to a minute for it) has its own words.
        FORM.lock().message = if m & crate::keyring::DOOR_BUSY != 0 {
            "Your keyring is busy; it stays locked. Lock and unlock to try again."
        } else {
            "Your keyring did not open: not enough memory in one piece. You are signed in; it stays locked."
        };
        // REVIEW 3: the row comes down in this same press, so the words go where the person will look next — a notice
        // posted once the desktop is built (`post_keyring_words`, from `desktopbuild`), or now when it already is (unlock).
        KEYRING_WORDS.store(m, Ordering::Release);
        if crate::video::desktopbuild::built() {
            post_keyring_words();
        }
    }
}

/// The keyring words waiting for a desktop to be drawn on (`m_kib`; 0 = none).
#[cfg(feature = "lumen")]
static KEYRING_WORDS: AtomicU32 = AtomicU32::new(0);

/// Post the waiting keyring words as one notice (called when the desktop is built, and at unlock). One line on the wire.
#[cfg(feature = "lumen")]
pub fn post_keyring_words() {
    let m = KEYRING_WORDS.swap(0, Ordering::AcqRel);
    if m == 0 {
        return;
    }
    let mut l = [0u8; 128];
    let busy = m & crate::keyring::DOOR_BUSY != 0;
    let m = m & !crate::keyring::DOOR_BUSY;
    let (title, n): (&[u8], usize) = if busy {
        (b"Your keyring is busy", crate::usermem::fill(&mut l, format_args!("It waited a minute and the keyring was still busy. You are signed in; it stays locked. Lock and unlock to try again.")))
    } else {
        (b"Your keyring did not open", crate::usermem::fill(&mut l, format_args!("It needs {} MB in one piece and this computer could not set that aside. You are signed in; your keyring stays locked.", m.div_ceil(1024))))
    };
    let posted = crate::callout::post(b"system", title, &l[..n], b"", 0, b"");
    serial_println!("[login] keyring words posted={} m_kib={} busy={}", posted, m, busy);
}

/// SCREENLOCK: is the locked screen up?
pub fn is_locked() -> bool {
    LOCKED.load(Ordering::Relaxed) && is_open()
}

/// SCREENLOCK witness (`loginst`, headless form): log `name` in, lock, prove the name is read-only, a wrong
/// password refused, the right one back to the session, the windows untouched and the furniture not re-lit.
#[cfg(feature = "loginst")]
pub fn lock_fixture(name: &[u8], password: &[u8], wrong: &[u8]) -> bool {
    let was_headless = HEADLESS.swap(true, Ordering::Relaxed);
    let mut nb = [0u8; users::NAME_MAX];
    let feed = |s: &[u8]| { for &b in s { let _ = consume_key(b); } };
    let mut ok = users::whoami(&mut nb).is_none() && !is_open();
    if ok {
        open_as(State::Open);
        feed(name); let _ = consume_key(b'\t'); feed(password); enter();
        ok = users::whoami(&mut nb).is_some();
    }
    let windows_before = wm::live_window_count();
    let reignite_before = LOCK_REIGNITED.load(Ordering::Relaxed);
    let locked = ok && lock() && is_locked() && { let f = FORM.lock(); f.name_len == name.len() && f.name[..name.len()] == *name && f.focus == Focus::Password };
    // The field with the keyboard is set here, not by Tab: Tab goes on to the power row, which takes no text and no Return.
    let focus = |to: Focus| {
        PFOCUS.store(0, Ordering::Relaxed);
        let mut f = FORM.lock();
        f.focus = to;
        clear_passwords(&mut f);
    };
    focus(Focus::Name);
    feed(b"zz"); let _ = consume_key(8); // the name is read-only
    let name_kept = { let f = FORM.lock(); f.name_len == name.len() && f.name[..name.len()] == *name };
    focus(Focus::Password);
    let (wrong0, unlocks0) = (crate::video::lock::wrong_count(), UNLOCKS.load(Ordering::Relaxed));
    feed(wrong);
    let typed = { let f = FORM.lock(); f.pw_len == wrong.len() && f.pw[..wrong.len()] == *wrong };
    enter();
    // Two separate readings: the lock's own record of a refusal (one more, and no unlock), and the desktop still locked.
    let records = crate::video::lock::wrong_count().wrapping_sub(wrong0);
    let refused = typed && records == 1 && UNLOCKS.load(Ordering::Relaxed) == unlocks0 && FORM.lock().message == "Login failed";
    let still_locked = is_locked() && crate::video::lock::active() && matches!(users::whoami(&mut nb), Some(k) if &nb[..k] == name);
    let word = if refused { "refused" } else if UNLOCKS.load(Ordering::Relaxed) != unlocks0 { "ACCEPTED" } else { "NOT-ASKED" };
    if still_locked {
        focus(Focus::Password);
        feed(password); enter();
    }
    let unlocked = still_locked && !is_open() && !is_locked() && matches!(users::whoami(&mut nb), Some(k) if &nb[..k] == name) && UNLOCKS.load(Ordering::Relaxed) == unlocks0.wrapping_add(1);
    let kept = wm::live_window_count().saturating_sub(windows_before); // no window the lock made survives; none of the session's was closed
    let reignited = LOCK_REIGNITED.load(Ordering::Relaxed) - reignite_before;
    users::logout();
    take_down();
    FORM.lock().state = State::Closed;
    HEADLESS.store(was_headless, Ordering::Relaxed);
    let pass = ok && locked && name_kept && refused && still_locked && unlocked && kept == 0 && reignited == 0;
    serial_println!("[login] screenlock typed={} refusal_records={} still_locked={} name_kept={}", typed as u8, records, still_locked as u8, name_kept as u8);
    serial_println!(
        ":: SCREENLOCK: user={} locked={} windows_kept={} wrong={} unlock={} furniture_reignited={} -> {} ::",
        core::str::from_utf8(name).unwrap_or("?"), locked as u32, windows_before, word, if unlocked { "ok" } else { "FAIL" }, reignited, if pass { "PASS" } else { "FAIL —" }
    );
    pass
}

/// LOGINFLOW2 M1 — BOOT 2: the store has users, so the login screen is the boot session. Opens the screen, then
/// sweeps the desktop empty (no furniture until a session opens — the LOGOUTDESK state); the next login re-mints it.
pub fn open_boot2() {
    FORM.lock().state = State::Closed;
    OPENED_ONCE.store(true, Ordering::Release);
    open();
    serial_println!("[login] boot 2: the login screen is the boot session (R64/R65/R77: root is not the assumed login; the desktop is built when a session opens)");
}

/// LOGINFLOW2 M1 fixture (`loginst`): the boot-2 screen is up with no session; `root` with a wrong password and
/// `name` with a wrong one are refused with one answer, `name`'s password opens THAT user's session, and the swept
/// furniture is re-minted (`LOGOUTDESK`). Skipped (no verdict) when no screen is up (a human already logged in).
#[cfg(feature = "loginst")]
pub fn boot2_fixture(name: &[u8], password: &[u8]) {
    let mut nb = [0u8; users::NAME_MAX];
    if FORM.lock().state != State::Open {
        serial_println!("[login] boot2-login skipped (no login screen is up: a session is already open)");
        return;
    }
    let screen_first = users::whoami(&mut nb).is_none() && !users::root_session();
    SWEPT.store(true, Ordering::Release); // this leg opens over a swept desktop: the fixture before it may have used the mark up
    let r0 = REIGNITED.load(Ordering::Relaxed);
    let feed = |s: &[u8]| { for &b in s { let _ = consume_key(b); } };
    feed(users::ROOT_NAME); let _ = consume_key(b'\t'); feed(b"wrong-horse-root"); enter();
    let root_refused = is_open() && !users::root_session() && users::whoami(&mut nb).is_none() && FORM.lock().message == "Login failed";
    // the name field is cleared by hand: Enter on a refusal keeps it, and the form holds the typed root
    { let mut f = FORM.lock(); f.name_len = 0; f.pw_len = 0; f.focus = Focus::Name; }
    feed(name); let _ = consume_key(b'\t'); feed(b"wrong-horse"); enter();
    let wrong_refused = is_open() && users::whoami(&mut nb).is_none();
    feed(password); enter();
    let opened = !is_open() && matches!(users::whoami(&mut nb), Some(n) if &nb[..n] == name) && !users::root_session();
    let reignited = REIGNITED.load(Ordering::Relaxed).wrapping_sub(r0) == 1 && crate::loginfurn::nothing_posted(); // LOGINFURN (R88): the session opened over the swept desktop BARE
    let ok = screen_first && root_refused && wrong_refused && opened && reignited;
    serial_println!(
        ":: FIRSTBOOT-LOGIN: user={} screen_first={} root_wrong={} wrong={} opened={} desktop_bare={} -> {} ::",
        core::str::from_utf8(name).unwrap_or("?"), screen_first, if root_refused { "refused" } else { "ACCEPTED" }, if wrong_refused { "refused" } else { "ACCEPTED" }, opened, reignited, if ok { "PASS" } else { "FAIL —" }
    );
}

/// LOGINFLOW2 M2 (LOGOUTUI M4) fixture (`loginst`): (1) a refused Log Out's alert opens and OK/Enter closes it
/// (`:: LOGOUTUI: close=ok`); (2) an accepted Log Out (session open as `name`) puts the screen back over an empty
/// desktop, and logging in again re-mints the furniture. Registered in `tests` as "logout".
#[cfg(feature = "loginst")]
pub fn logout_fixture(name: &[u8], password: &[u8]) {
    let was = HEADLESS.swap(true, Ordering::Relaxed);
    let mut nb = [0u8; users::NAME_MAX];
    // 1 — the refused Log Out's alert
    FORM.lock().state = State::Closed;
    let dwas = crate::video::dialog::headless(true); // DIALOG2: the refusal is the alert widget now — model-only here
    refused_alert("no-users");
    let alert_up = crate::video::dialog::is_up() && !is_open();
    let passes = !consume_key(b'\n'); crate::video::dialog::answer(crate::video::dialog::Answer::Default); // the screen takes nothing; OK closes the alert
    let alert_closed = passes && !is_open() && !crate::video::dialog::is_up();
    crate::video::dialog::headless(dwas);
    FORM.lock().state = State::Closed;
    // 2 — the accepted Log Out round trip
    let _ = users::logout();
    let in_ok = users::login(name, password).is_ok();
    let r0 = REIGNITED.load(Ordering::Relaxed);
    reopen_after_logout();
    let screen_back = is_open() && users::whoami(&mut nb).is_none() && SWEPT.load(Ordering::Relaxed);
    let feed = |s: &[u8]| { for &b in s { let _ = consume_key(b); } };
    feed(name); let _ = consume_key(b'\t'); feed(password); enter();
    let back_in = !is_open() && matches!(users::whoami(&mut nb), Some(n) if &nb[..n] == name);
    let furniture = REIGNITED.load(Ordering::Relaxed).wrapping_sub(r0) == 1 && !SWEPT.load(Ordering::Relaxed) && crate::loginfurn::nothing_posted(); // LOGINFURN (R88): relogin is BARE too
    let _ = users::logout();
    take_down();
    FORM.lock().state = State::Closed;
    HEADLESS.store(was, Ordering::Relaxed);
    let ok = alert_up && alert_closed && in_ok && screen_back && back_in && furniture;
    serial_println!(
        ":: LOGOUT: alert_open={} alert_ok_closes={} session={} screen_back_empty={} relogin={} desktop_bare={} -> {} ::",
        alert_up, alert_closed, in_ok, screen_back, back_in, furniture, if ok { "PASS" } else { "FAIL —" }
    );
}

/// GLASSEYES (B343) — set by [`shot_lock`] when the shot verb itself put the lock screen up, so [`shot_release`]
/// can only ever take down a lock IT made (never one the user or the idle timer made).
static SHOT_LOCKED: AtomicBool = AtomicBool::new(false);

/// GLASSEYES — `shot login`: put the login screen up over the session (SCREENLOCK's [`lock`], unchanged) for one
/// capture. `false` when [`lock`] refuses (no session, screen already up, no password to unlock with).
pub fn shot_lock() -> bool {
    let ok = lock();
    SHOT_LOCKED.store(ok, Ordering::Release);
    ok
}

/// GLASSEYES — after the capture: take down the lock [`shot_lock`] made, back onto the same session (the unlock
/// path's own close, without a password: the session never ended and the lock was the kernel's, seconds old).
/// A no-op when the shot did not lock, or the screen is no longer the shot's lock.
pub fn shot_release() -> bool {
    if !SHOT_LOCKED.swap(false, Ordering::AcqRel) || !is_locked() {
        return false;
    }
    take_down();
    FORM.lock().state = State::Session;
    serial_println!("[login] shot lock released (the shot's own lock; the session never ended)");
    true
}

/// KERNELFONT2 (B363) M4: the faces loaded or were restyled — the login window (usually the first thing on the
/// glass, painted before the volume was up) repaints once in DejaVu Sans.
pub fn font_repaint() {
    if is_open() {
        if !reseat() { repaint(); }
    }
}

// ── INSTALLBARE (rmbp-ledger B364, R86) ─────────────────────────────────────────────────────────────────────────

/// INSTALLBARE M4 (GLASSEYES `shot setter` / `shot login`): which form the bare shot put up, so [`shot_bare_close`]
/// only ever takes down a screen IT opened.
static SHOT_BARE_OPEN: AtomicBool = AtomicBool::new(false);

/// INSTALLBARE M4: open the setter (`setter = true`: "Set password" for root, as boot 1 shows it) or the login form
/// ("Log in", as boot 2 shows it) over the session for one capture. `false` when a screen is already up. Typed keys go
/// into the form and are discarded with it; Enter on the setter would try root's FIRST password, which is refused once
/// root has one.
pub fn shot_bare_open(setter: bool) -> bool {
    if is_open() {
        return false;
    }
    FORM.lock().state = State::Closed;
    if setter {
        open_create_user(); // FIRSTUSER (R100): boot 1's one screen is the first-user form (root has no setter)
    } else {
        open_as(State::Open);
        repaint();
    }
    let ok = is_open();
    SHOT_BARE_OPEN.store(ok, Ordering::Release);
    ok
}

/// INSTALLBARE M4: take the shot's form down, back onto the same session (no login, no logout happened).
pub fn shot_bare_close() -> bool {
    if !SHOT_BARE_OPEN.swap(false, Ordering::AcqRel) {
        return false;
    }
    take_down();
    FORM.lock().state = State::Session;
    serial_println!("[login] shot form released (the bare shot's own form; the session never ended)");
    true
}

/// INSTALLBARE M4: the password field's panel rectangle while the form is up (masked in the golden: the caret blinks).
pub fn field_rect_panel() -> Option<(usize, usize, usize, usize)> {
    let (x, y, w, h) = wm::frame_of(WIN.load(Ordering::Relaxed))?;
    let top = wm::TITLE_H().min(h);
    Some((x, y + top + (h - top) / 3, w, (h - top) / 3))
}

// ---------------------------------------------------------------------------
// CONSOLEFIX M2 (rmbp-ledger B365) — A NOTICE NEVER TAKES THE CONSOLE'S KEYS. DIALOG2 (B404): and never a login window
// ---------------------------------------------------------------------------
//
// Flight 22: every notice was the login screen's `State::Alert`; CONSOLEFIX made the session notice non-modal.
// DIALOG2 deleted that window kind: an error is the alert widget (`video/dialog.rs`, app-modal to its owner,
// focus taken only by the person's own act) and information a post (`video/notify.rs`; the desktop program shows it, never focused). The
// service below is theirs; the login screen is only the screen.

/// The notice service (the storage passes, beside `users::service`): the dialog's open/slide/countdown and the
/// posts, on the same window-safe pass.
pub fn notice_service() {
    #[cfg(feature = "lumen")] crate::keyring::holocron_backstop(); // MEMROOM (SBRKCEIL R8, 2): Holocron closed by memory is started again here
    #[cfg(target_arch = "x86_64")] { crate::video::panicscreen::register(); crate::video::panicscreen::next_boot_service(); } crate::video::dialog::service(); #[cfg(target_arch = "x86_64")] kb_inline_drain(); crate::video::deskprog::service(); crate::video::notifypane::service(); /* ELESSAR (SR10297) */ // PANICSCREEN (B406): `tests panicscreen` and the previous boot's panic line + dialog, once. DIALOG (B395): the alert's open/slide/countdown and the toast's show/expire, on the same window-safe pass
}

/// `tests notice` (CONSOLEFIX M2, on DIALOG2's surfaces): an ERROR alert (owned by nobody the console is) and an
/// INFORMATION toast are up, and a console line typed THROUGH them on the route every key path asks first
/// (`users::screen_key`) comes back whole: nothing taken, nothing modal, the alert still up after the line's own
/// `\r` and an Esc (no flash). Model-only, so it runs on any build with the screen.
pub fn notice_typing_fixture() {
    let was = HEADLESS.swap(true, Ordering::Relaxed);
    let prev_state = FORM.lock().state;
    let dwas = crate::video::dialog::headless(true);
    let held = crate::video::notify::fixture_hold();
    FORM.lock().state = State::Session;
    let _ = crate::video::dialog::notice(b"Storage read-only", b"fixture.elf");
    crate::video::dialog::open_now();
    let _ = crate::video::dialog::notice(b"Fixture notice", b"fixture.elf");
    let up = crate::video::dialog::is_up() && crate::video::notify::queued() == 1;
    let modal = users::screen_up() || users::secret_input();
    const LINE: &[u8] = b"echo typed-through-notice\r\x1b";
    let mut got = [0u8; 32];
    let mut n = 0usize;
    for &b in LINE {
        if !users::screen_key(b) && n < got.len() {
            got[n] = b;
            n += 1;
        }
    }
    let typed = &got[..n] == LINE;
    let flash = !crate::video::dialog::is_up();
    crate::video::dialog::answer(crate::video::dialog::Answer::Default);
    let closed = !crate::video::dialog::is_up();
    crate::video::notify::fixture_hold_restore(held);
    crate::video::dialog::headless(dwas);
    FORM.lock().state = prev_state;
    HEADLESS.store(was, Ordering::Relaxed);
    serial_println!("[notice] fixture up={} typed={}/{} closed={}", up, n, LINE.len(), closed);
    let ok = up && !modal && typed && !flash && closed;
    serial_println!(
        ":: NOTICE: typed_through={} modal={} flash={} -> {} ::",
        if typed { "ok" } else { "lost" }, if modal { "screen" } else { "none" }, if flash { "yes" } else { "none" }, if ok { "PASS" } else { "FAIL" }
    );
    dialog_fixture();
    dialog2_fixture(); acct_ctl_fixture(); // READSIDE4 (SR10256): the accounts screen's three controls, headless (this file's tail)
}

/// DIALOG M4 (B395): `tests notice`'s second line — the alert widget's anatomy, the default on the right, Esc,
/// app-modal, the focus rule, the power confirm's countdown (a fixture action; nothing powers off) and a
/// notice that is queued with its first line.
fn dialog_fixture() {
    let (anatomy, right, esc, modal, theft, confirm) = crate::video::dialog::fixture();
    let held = crate::video::notify::fixture_hold();
    let toast = crate::video::notify::post(b"holocron", b"holocron start: ok\nsecond line dropped")
        && matches!(&crate::video::notify::fixture_take()[..], [n] if n.line() == b"holocron start: ok");
    crate::video::notify::fixture_hold_restore(held);
    let ok = anatomy && right && esc && modal && theft == 0 && confirm && toast;
    serial_println!(
        ":: DIALOG: anatomy={} default={} esc={} modal={} focus_theft={} confirm={} toast={} -> {} ::",
        if anatomy { "ok" } else { "FAIL" }, if right { "right" } else { "FAIL" }, if esc { "cancel" } else { "FAIL" }, if modal { "app" } else { "FAIL" },
        theft, if confirm { "ok" } else { "FAIL" }, if toast { "ok" } else { "FAIL" }, if ok { "PASS" } else { "FAIL" }
    );
}

// ── INPUTSTALL M5 (rmbp-ledger B375, R88): THE SUBMIT RUNS OFF THE INPUT TASK ───────────────────────────
//
// FLIGHT 23: root's Set took `[lag] key→echo ms=1601.8 … comp=1600.3` and the create-user Enter
// `ms=2175.6 … comp=2174.4` — the KDF (`[users] kdf calibrated … ms=250`, run twice on a create: adduser's
// hash, then `login`'s verify) and the UnaFS home + store writes, all inside `consume_key` on the RENDER
// task, which is also the one consumer of the input channel. For those seconds no key, no press and no frame
// moved. Now the Enter (or the button) COPIES the form, marks it busy ("Working...", painted at once) and hands
// the slow half to a `login-submit` kernel task on a worker core (`smp::worker_cpu(0)` — never the render
// core). The worker only COMPUTES (`users::*`: KDF, adduser, verify, login); it touches no window. Its
// [`Done`] is posted to [`DONE`] and the RENDER task applies it — the same messages, the same take-down /
// session / installer advance as before — at its next pass (`submit_drain`: the 250 ms pulse, or the next
// key or press, whichever is first). The worker never paints and the render task never waits.
//
// Witness, once per submit: `[login] submit kdf_ms=<n> adduser_ms=<n> on=<worker|render> input_blocked_ms=<n>
// kind=<root|user|setpw|create|unlock>` — `input_blocked_ms` is the time the RENDER task spent on the submit
// (the hand-off; the whole submit when it ran inline). Inline (`on=render`) only where no worker core exists,
// on a non-x86 build, or for a headless form (the `loginst` fixtures drive `consume_key` and read the result
// synchronously).

#[derive(Clone, Copy)]
enum Job {
    SetPw { login_after: bool, chg: u8 },
    Create,
    Root,
    User,
    Unlock, VolUnlock { words: bool }, // KEYBOOT (B688): the keyed root's unlock, by password or by the recovery words
}

#[derive(Clone, Copy)]
enum Outcome {
    SetPw { login_after: bool, written: Result<(), &'static str>, session: bool },
    Create { made: Result<(), &'static str>, session: bool },
    Root { ok: bool },
    User { verified: bool, session: bool },
    Unlock { verified: bool }, VolUnlock { ok: bool, why: &'static str }, // KEYBOOT (B688)
}

/// A typed secret in this module's hands; wiped where it lies when it goes out of scope.
struct Typed([u8; FIELD_MAX]);
impl core::ops::Deref for Typed {
    type Target = [u8; FIELD_MAX];
    fn deref(&self) -> &[u8; FIELD_MAX] {
        &self.0
    }
}
impl Typed {
    fn wipe(&mut self) {
        for b in self.0.iter_mut() {
            // SAFETY: a store into our own array; volatile, so that nothing the compiler sees unread is left unwritten.
            unsafe { core::ptr::write_volatile(b, 0) };
        }
        core::sync::atomic::compiler_fence(Ordering::SeqCst);
    }
}
impl Drop for Typed {
    fn drop(&mut self) {
        self.wipe();
    }
}

/// Never moved with a secret in it (a move leaves the bytes behind): filled in its place ([`Work::fill`]), and the slot it
/// waits in is wiped under its lock when the worker takes it ([`work_take`]) or the submit is dropped (`*WORK.lock() = None`).
struct Work {
    n: u32, // its number ([`LIVE`]); 0 = computed inline, nobody waits for it elsewhere
    job: Job,
    name: [u8; FIELD_MAX],
    nlen: usize,
    pw: Typed,
    plen: usize,
    /// SETTINGSREKEY (B483): the change form's current password (empty for every other job).
    old: Typed,
    olen: usize,
}

impl Work {
    fn empty(job: Job) -> Work {
        Work { n: 0, job, name: [0; FIELD_MAX], nlen: 0, pw: Typed([0; FIELD_MAX]), plen: 0, old: Typed([0; FIELD_MAX]), olen: 0 }
    }
    fn fill(&mut self, n: &[u8], p: &[u8], o: &[u8]) {
        fn put(to: &mut [u8; FIELD_MAX], s: &[u8]) -> usize {
            let k = s.len().min(FIELD_MAX);
            to[..k].copy_from_slice(&s[..k]);
            k
        }
        self.nlen = put(&mut self.name, n);
        self.plen = put(&mut self.pw.0, p);
        self.olen = put(&mut self.old.0, o);
    }
    fn wipe(&mut self) {
        self.pw.wipe();
        self.old.wipe();
    }
}

/// The waiting submit, copied into `w`; its slot is wiped before the lock is let go. `false` = none waits.
#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "baremetal")))]
fn work_take(w: &mut Work) -> bool {
    let mut g = WORK.lock();
    let Some(s) = g.as_ref() else { return false };
    (w.n, w.job) = (s.n, s.job);
    w.fill(&s.name[..s.nlen], &s.pw[..s.plen], &s.old[..s.olen]);
    *g = None;
    true
}

#[derive(Clone, Copy)]
struct Done {
    n: u32,
    out: Outcome,
    name: [u8; FIELD_MAX],
    nlen: usize,
    kdf_ms: u64,
    adduser_ms: u64,
    on_worker: bool,
    blocked_ms: u64, masked_ms: u64, on_cpu: usize, pump_cpu: usize, masked_by: crate::hidstall::MaskedBy, // MASKCENSUS (B1028): `masked_by` = who held that span (`submit_place`). LOGINSTALL (B1008): the submit's longest masked UnaFS span (any core) and where it ran vs the hid pump (`submit_place`, tail)
}

static WORK: crate::sync::Mutex<Option<Work>> = crate::sync::Mutex::new(None);
static DONE: crate::sync::Mutex<Option<Done>> = crate::sync::Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);
static BUSY_T0_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// The longest a submit may be on the worker before the form is released (adduser + two KDFs measured 2.2 s).
const SUBMIT_BOUND_MS: u64 = 15_000;
/// BP-security-20: the submit the form waits for, `number << 1 | begun`; 0 = none. Only the live number's worker may begin
/// what lasts (a session, a written password), and only its outcome is applied. Once begun, the form waits it out.
static LIVE: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// The live submit opens a session when it is right (a sign-in, not an unlock or a password change).
static OPENS: AtomicBool = AtomicBool::new(false);
/// The last number given.
static NUMBER: AtomicU32 = AtomicU32::new(0);

fn live(n: u32) -> bool {
    LIVE.load(Ordering::Acquire) >> 1 == n as u64
}
/// The worker of submit `n`, before the first thing that lasts: `false` = the form has given up on it, nothing may be done.
fn claim(n: u32) -> bool {
    let w = (n as u64) << 1;
    n == 0 || LIVE.compare_exchange(w, w | 1, Ordering::AcqRel, Ordering::Acquire).is_ok()
}

/// The open session is `n`'s.
fn session_is(n: &[u8]) -> bool {
    let mut nb = [0u8; users::NAME_MAX];
    matches!(users::whoami(&mut nb), Some(k) if &nb[..k] == n)
}

/// Submits said on the wire.
static SUBMITS: AtomicU32 = AtomicU32::new(0);

/// A submit is on the worker (its outcome has not been applied yet).
pub fn submit_busy() -> bool {
    BUSY.load(Ordering::Acquire)
}

fn job_word(j: Job) -> &'static str {
    match j {
        Job::SetPw { .. } => "setpw",
        Job::Create => "create",
        Job::Root => "root",
        Job::User => "user",
        Job::Unlock => "unlock", Job::VolUnlock { .. } => "volunlock", // KEYBOOT (B688)
    }
}

/// The slow half: `users::*` only — no window, no `FORM` (the worker never paints). Returns the outcome and
/// the time spent in the KDF calls and in adduser.
fn compute(w: &Work) -> (Outcome, u64, u64) {
    let n = &w.name[..w.nlen];
    let p = &w.pw[..w.plen];
    let ms = crate::arch::ms;
    match w.job {
        Job::SetPw { login_after, chg } => {
            let t = ms();
            #[cfg(feature = "loginst")]
            late::hold(w.n);
            let written = if claim(w.n) { setpw_change(n, p, &w.old[..w.olen], chg) } else { Err("given-up") }; // SETTINGSREKEY (B483): verify -> write -> re-key, as `passwd`
            let kdf1 = ms().saturating_sub(t);
            let t = ms();
            let session = written.is_ok() && login_after && users::login(n, p).is_ok();
            (Outcome::SetPw { login_after, written, session }, kdf1 + ms().saturating_sub(t), 0)
        }
        Job::Create => {
            let t = ms();
            let made = if claim(w.n) { users::installer_create_user(n, p) } else { Err("given up") };
            let add = ms().saturating_sub(t);
            let t = ms();
            let session = made.is_ok() && users::login(n, p).is_ok();
            (Outcome::Create { made, session }, ms().saturating_sub(t), add)
        }
        Job::Root => {
            let t = ms();
            let ok = users::password_unset(n) == Some(false) && users::login_root(p).is_ok();
            (Outcome::Root { ok }, ms().saturating_sub(t), 0)
        }
        Job::User => {
            let t = ms();
            let verified = users::verify(n, p);
            #[cfg(feature = "loginst")]
            late::hold(w.n);
            let session = verified && claim(w.n) && users::open_verified(n, p).is_ok();
            (Outcome::User { verified, session }, ms().saturating_sub(t), 0)
        }
        Job::VolUnlock { words } => kb_compute(w, words), Job::Unlock => { // KEYBOOT (B688): the Argon2id of the unlock runs here, on the worker
            let t = ms();
            let verified = users::verify(n, p);
            #[cfg(feature = "loginst")]
            late::hold(w.n);
            #[cfg(feature = "lumen")] if verified && claim(w.n) { crate::keyring::ring_login(n, p); } // RINGLOGIN (B465): the screen's unlock opens the ring again
            (Outcome::Unlock { verified }, ms().saturating_sub(t), 0)
        }
    }
}

/// The render task's half: apply an outcome exactly as the inline submit used to.
fn apply(d: &Done) {
    let n = &d.name[..d.nlen];
    if matches!(d.out, Outcome::SetPw { session: true, .. } | Outcome::Create { session: true, .. } | Outcome::User { session: true, .. }) && !session_is(n) {
        // The session it opened has been logged out since: the screen that is up stays up.
        serial_println!("[login] submit kind={} dropped reason=session-gone", outcome_word(&d.out));
        clear_passwords(&mut FORM.lock());
        return;
    }
    match d.out {
        Outcome::SetPw { login_after, written, session } => apply_setpw(n, login_after, written, session),
        Outcome::Create { made, session } => apply_create(n, made, session),
        Outcome::Root { ok } => apply_root(ok),
        Outcome::User { verified, session } => apply_user(n, verified, session),
        Outcome::Unlock { verified } => apply_unlock(n, verified), Outcome::VolUnlock { ok, why } => kb_apply(ok, why), // KEYBOOT (B688)
    }
}

fn say(d: &Done, job: &str) {
    SUBMITS.fetch_add(1, Ordering::Relaxed);
    serial_println!(
        "[login] submit kdf_ms={} adduser_ms={} on={} input_blocked_ms={} kind={} masked_ms={} masked_by={} on_cpu={} pump_cpu={}",
        d.kdf_ms, d.adduser_ms, if d.on_worker { "worker" } else { "render" }, d.blocked_ms, job, d.masked_ms, d.masked_by, d.on_cpu, PumpCpu(d.pump_cpu)
    );
}

fn outcome_word(o: &Outcome) -> &'static str {
    match o {
        Outcome::SetPw { .. } => "setpw",
        Outcome::Create { .. } => "create",
        Outcome::Root { .. } => "root",
        Outcome::User { .. } => "user",
        Outcome::Unlock { .. } => "unlock", Outcome::VolUnlock { .. } => "volunlock", // KEYBOOT (B688)
    }
}

/// Hand a submit over: to the worker when the form is on the glass and a worker core exists, else inline.
fn dispatch(job: Job, n: &[u8], p: &[u8]) {
    dispatch_old(job, n, p, &[]);
}

/// [`dispatch`] with the change form's current password (SETTINGSREKEY); it travels and is scrubbed with `pw`.
fn dispatch_old(job: Job, n: &[u8], p: &[u8], o: &[u8]) {
    let t0 = crate::arch::ms();
    if submit_busy() {
        return; // one at a time: its worker may have begun a session
    }
    let windowed = FORM.lock().windowed || kb_off_render(job); // KEYBOOT2 (B810): the unlock's KDF takes the worker windowed or headless, never the render/input task (LINE-NEUTRAL fold, code first; body at the tail)
    if windowed && kb_worker(job).is_some() && !BUSY.swap(true, Ordering::AcqRel) { // KEYBOOT3 (B856): `kb_worker` — x86 `worker_core()` for every job (unchanged); the Pi's unlock on a worker core (tail). LINE-NEUTRAL
        let _ = DONE.lock().take(); kb_woke_clear(); // a late outcome of a released submit is never applied to this one. KEYBOOT4 (B864): nor labelled by its late wake (LINE-NEUTRAL, body at the tail)
        BUSY_T0_MS.store(t0, Ordering::Relaxed);
        let num = NUMBER.fetch_add(1, Ordering::Relaxed).wrapping_add(1).max(1);
        OPENS.store(matches!(job, Job::User | Job::Create | Job::Root | Job::SetPw { login_after: true, .. }), Ordering::Release);
        LIVE.store((num as u64) << 1, Ordering::Release);
        {
            let mut g = WORK.lock();
            *g = None;
            let w = g.insert(Work::empty(job));
            w.n = num;
            w.fill(n, p, o);
        }
        FORM.lock().message = "Working...";
        repaint();
        #[cfg(target_arch = "x86_64")]
        if let Some(cpu) = worker_core() {
            crate::arch::sched::spawn_stack("login-submit", submit_worker, 0, cpu, crate::arch::sched::PRIO_NORMAL, crate::arch::sched::STORE_STACK_SIZE); // X86STACKPAPER (SR10335): 32,232 B by direct calls, so 48 KiB. STACKGUARD3 (B832): the bind path's measured 32 KiB (RENDSTACK's rule; the render task ran it before KEYBOOT2 moved it here), never 16 KiB under a masked CARD/MOUNT hold
        }
        kb_spawn_arm(job); return; // KEYBOOT3 (B856): the Pi's `login-submit` spawn (tail; a no-op on x86, which spawned above). LINE-NEUTRAL
    }
    let mut w = Work::empty(job);
    w.fill(n, p, o);
    let _ = crate::hidstall::scope_masked_take(); let _ = crate::hidstall::scope_masked_by(); let (out, kdf_ms, adduser_ms) = compute(&w); let (masked_ms, masked_by, on_cpu, pump_cpu) = submit_place(); // MASKCENSUS (B1028): the holder's window opens with the scope's. LOGINSTALL (B1008): the scope opened before the slow half, read after it (LINE-NEUTRAL fold, code first; body at the tail)
    w.wipe();
    let mut d = Done { n: 0, out, name: w.name, nlen: w.nlen, kdf_ms, adduser_ms, on_worker: false, blocked_ms: crate::arch::ms().saturating_sub(t0), masked_ms, on_cpu, pump_cpu, masked_by };
    if kb_inline_busy(&mut d, t0) {
        return; // the disk was in use: the loop's next passes try again, as for a worker's outcome
    }
    say(&d, job_word(job));
    apply(&d);
}

/// The worker core a submit runs on — never the render core (`smp::worker_cpu`). `None` off x86.
fn worker_core() -> Option<usize> {
    #[cfg(target_arch = "x86_64")]
    {
        crate::arch::smp::worker_cpu(0)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        None
    }
}

/// `login-submit`: compute one submit and post its outcome. Exits when done (the task is freed).
#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "baremetal")))] // KEYBOOT3 (B856): widened in place — the Pi's unlock runs it too
fn submit_worker(_: usize) {
    let mut w = Work::empty(Job::User);
    if !work_take(&mut w) {
        return; // its submit was released, or another worker took this one's: BUSY is that submit's, and its answer is due
    }
    let _ = crate::hidstall::scope_masked_take(); let _ = crate::hidstall::scope_masked_by(); let (out, kdf_ms, adduser_ms) = compute(&w); let (masked_ms, masked_by, on_cpu, pump_cpu) = submit_place(); // MASKCENSUS (B1028): the holder's window opens with the scope's. LOGINSTALL (B1008): as the inline arm (LINE-NEUTRAL fold, code first; body at the tail)
    w.wipe();
    let landed = kb_port_held(matches!(out, Outcome::VolUnlock { ok: true, .. }), || {
        let mut g = DONE.lock();
        let yes = live(w.n);
        if yes {
            *g = Some(Done { n: w.n, out, name: w.name, nlen: w.nlen, kdf_ms, adduser_ms, on_worker: true, blocked_ms: 0, masked_ms, on_cpu, pump_cpu, masked_by });
        }
        yes
    });
    if !landed {
        serial_println!("[login] submit n={} kind={} came late -> dropped (the form had given up on it)", w.n, job_word(w.job));
    }
    #[cfg(feature = "loginst")]
    late::ENDED.store(w.n, Ordering::Release);
    if landed { kb_wake(); } // KEYBOOT4 (B864): posted, THEN the render task woken (the Pi's registered hook; none on x86). LINE-NEUTRAL, body at the tail
}

/// The render task's drain: apply a landed outcome (called from the render loop's pulse and ahead of every
/// key the screen reads). One relaxed load when nothing is in flight.
pub fn submit_drain() { crate::video::lock::service(); civil_tick(); // CLOCKPAINTERS (B719): the civil line's minute. AUTOLOCK (B712): the render pulse — the lock policy, the idle lock, the shake (video/lock.rs). LINE-NEUTRAL fold, code first.
    if !BUSY.load(Ordering::Acquire) {
        return;
    }
    let landed = DONE.lock().take().filter(|d| live(d.n)); // a late outcome never answers a newer submit
    let Some(d) = landed else {
        // A worker that never answers must not leave the form dead: past the bound the form is released and
        // says so (the late outcome, if it ever lands, is dropped with the busy flag already down).
        let t0 = BUSY_T0_MS.load(Ordering::Relaxed); kb_tick(); // KEYBOOT2 (B810): the unlock form's progress repaints each pulse (LINE-NEUTRAL fold, code first; body at the tail)
        #[cfg(not(feature = "loginst"))]
        let bound = SUBMIT_BOUND_MS;
        #[cfg(feature = "loginst")]
        let bound = late::BOUND.load(Ordering::Relaxed);
        if crate::arch::ms().saturating_sub(t0) > bound {
            let l = LIVE.load(Ordering::Acquire);
            if l == 0 {
                return; // its dispatch is still filling it in
            }
            if l & 1 != 0 || LIVE.compare_exchange(l, 0, Ordering::AcqRel, Ordering::Acquire).is_err() {
                static SAID: AtomicU32 = AtomicU32::new(0);
                if SAID.swap((l >> 1) as u32, Ordering::Relaxed) != (l >> 1) as u32 {
                    serial_println!("[login] submit n={} past {} ms, begun -> the form waits for it", l >> 1, bound);
                }
                return;
            }
            *WORK.lock() = None; kb_released(); // KEYBOOT2 (B810): a parked unlock key no outcome will bind is dropped, wiped (LINE-NEUTRAL fold, code first)
            serial_println!("[login] submit on=worker NO OUTCOME after {} ms — the form is released (INPUTSTALL M5)", bound);
            BUSY.store(false, Ordering::Release);
            let mut f = FORM.lock();
            f.message = "Could not finish - try again";
            clear_passwords(&mut f);
            drop(f);
            repaint();
        }
        return;
    };
    {
        let mut f = FORM.lock();
        if f.message == "Working..." {
            f.message = "";
        }
    }
    if matches!(d.out, Outcome::VolUnlock { ok: true, .. }) && !kb_bind_try(&d) {
        return; // UNLOCKBUSY (SR10666): the disk was in use; the next pulse tries again
    }
    LIVE.store(0, Ordering::Release);
    say(&d, outcome_word(&d.out)); kb_drained(&d.out); // KEYBOOT4 (B864): `[login] unlock drained on=<wake|tick|key>` (LINE-NEUTRAL, body at the tail)
    apply(&d);
    BUSY.store(false, Ordering::Release);
    repaint();
}

/// DESKTOPBUILT (B387): how many windows the last sweep closed (Log Out's LOGOUTDESK sweep; nothing else sweeps).
pub fn swept_n() -> u32 {
    SWEPT_N.load(Ordering::Relaxed)
}

// ── DIALOG2 (rmbp-ledger B404, MACPARITY row 33) — the login screen's POWER ROW ─────────────────────────────────
//
// Sleep · Restart · Shut Down along the bottom of the log-in form (and the Locked screen), the Mac's login window.
// Clicked (the `Ctl::Power` rects, one accessor for paint and press) and KEYED: Tab walks Name -> Password ->
// Sleep -> Restart -> Shut Down -> Name, Return or Space presses the one with the keyboard. Sleep is instant (the
// crystal's own `fire`); Restart and Shut Down CONFIRM through DIALOG's 60 s countdown, raised over the screen
// (`dialog::power_confirm_on_screen`: the dialog holds the modal ceiling while up, [`screen_regain`] after).
// Witness: `[login] power row pick=<sleep/restart/shutdown> via=<click/key>`.

/// The power button holding the keyboard: 0 none (a field has it), 1 Sleep, 2 Restart, 3 Shut Down.
static PFOCUS: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// The row is on this form: the log-in form (and Locked), not the setter or the create-user form.
fn power_row_on() -> bool {
    FORM.lock().state == State::Open
}

fn power_row(px: &mut [u32], on: bool) { // RESOLVEHANG2 (B531): `on` from the caller (FORM is held there)
    if !on {
        return;
    }
    super::loginwindow::POWER_ROW.store(true, Ordering::Release); // SMALLFIX3 (B416): FIRSTUSER's `login_window=users+power` reads DIALOG2's row
    let k = PFOCUS.load(Ordering::Relaxed);
    for i in 0..3u8 {
        let (x, y, w, h) = ctl_rect(Ctl::Power(i), false);
        craft_box(px, x, y, w, h, Craft::Button, k == i + 1); // DESKTOPCRAFT (B631): the kit's button; the keyboard ring is the accent focus ring outside it
        let l = PWR_LABEL[i as usize];
        let tw = super::super::metrics::ladvance(l, false, FACE);
        let ink = if i == 0 && !crate::power::sleep_armed() { theme::text_secondary() } else { theme::text_primary() }; // LOGINWINDOW (B430): Sleep greys until LIDSLEEP (B431) arms the lane
        text_to(px, x + w.saturating_sub(tw) / 2, y + h.saturating_sub(CELL()) / 2, l, ink, x + w); // TEXTSCALE3 (B849): inside its box
    }
}

/// Tab on the log-in form: `true` when the power row took it (Password -> Sleep, along the row, Shut Down -> Name).
fn power_tab() -> bool {
    if !power_row_on() {
        return false;
    }
    let k = PFOCUS.load(Ordering::Relaxed);
    let pw = FORM.lock().focus == Focus::Password;
    let next = match k {
        0 if pw => 1,
        0 => return false,
        3 => {
            FORM.lock().focus = Focus::Name;
            0
        }
        n => n + 1,
    };
    PFOCUS.store(next, Ordering::Relaxed);
    true
}

/// HEADLESS model: the action is said, not done (the fixture walks the row; nothing sleeps or powers off).
static POWER_PICKED: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// A power button pressed (`i`: 0 Sleep, 1 Restart, 2 Shut Down).
fn power_pick(i: u8, via: &str) {
    let word = match i { 0 => "sleep", 1 => "restart", _ => "shutdown" };
    serial_println!("[login] power row pick={} via={}{}", word, via, if i == 0 && !crate::power::sleep_armed() { " -> unarmed (LIDSLEEP B431)" } else { "" });
    POWER_PICKED.store(i + 1, Ordering::Relaxed);
    if HEADLESS.load(Ordering::Relaxed) {
        return;
    }
    match i {
        0 => { let _ = crate::power::sleep_request(); } // LOGINWINDOW (B430): Sleep is LIDSLEEP's lane (`power::sleep_request`, `unarmed` until it lands): instant, as on the Mac
        1 => { let _ = crate::video::dialog::power_confirm_on_screen(1); }
        _ => { let _ = crate::video::dialog::power_confirm_on_screen(2); }
    }
}

/// The power confirm raised over the screen was answered: the screen takes its modal ceiling back.
pub fn screen_regain() {
    let id = WIN.load(Ordering::Relaxed);
    if id != wm::WIN_NONE && is_open() {
        wm::set_modal_top(id);
        let _ = wm::raise_one(id);
        repaint();
    }
}

/// DIALOG2 M6: the power row's proof (headless form): three rects inside the window, each a press target of its own
/// name; Tab from Password reaches all three and wraps to Name; Return presses the keyed one (said, not done).
fn power_row_fixture() -> bool {
    let was = HEADLESS.swap(true, Ordering::Relaxed);
    let prev = FORM.lock().state;
    FORM.lock().state = State::Open;
    let rects = (0..3u8).all(|i| {
        let (x, y, w, h) = ctl_rect(Ctl::Power(i), false);
        w > 0 && x + w <= W && y + h <= H() && ctl_at((x + w / 2) as i32, (y + h / 2) as i32, false) == Some(Ctl::Power(i))
    }) && ctl_rect(Ctl::Power(0), true).2 == 0;
    FORM.lock().focus = Focus::Password;
    PFOCUS.store(0, Ordering::Relaxed);
    let walk = [power_tab(), PFOCUS.load(Ordering::Relaxed) == 1, power_tab(), power_tab(), PFOCUS.load(Ordering::Relaxed) == 3];
    POWER_PICKED.store(0, Ordering::Relaxed);
    power_pick(PFOCUS.load(Ordering::Relaxed) - 1, "key");
    let keyed = POWER_PICKED.load(Ordering::Relaxed) == 3;
    let wrapped = power_tab() && PFOCUS.load(Ordering::Relaxed) == 0 && FORM.lock().focus == Focus::Name;
    FORM.lock().state = State::SetPw;
    let setter_free = !power_tab();
    FORM.lock().state = prev;
    PFOCUS.store(0, Ordering::Relaxed);
    HEADLESS.store(was, Ordering::Relaxed);
    rects && walk.iter().all(|&b| b) && keyed && wrapped && setter_free
}

/// DIALOG2 M6 (B404): `tests notice`'s third line.
fn dialog2_fixture() {
    let (errs, infos, verbs) = crate::video::dialog::fixture2();
    let row = power_row_fixture();
    let origin = crate::origin::fixture();
    let alert_window = "deleted"; // the `State::Alert` variant, `Ctl::AlertOk` and the notice queue are gone: this line compiles only without them
    let ok = errs == 12 && infos == 4 && row && verbs == 3 && origin;
    serial_println!(
        ":: DIALOG2: alert_window={} errors_to_dialog={} info_to_toast={} login_power_row={} bus_verbs={} origin={} -> {} ::",
        alert_window, errs, infos, row as u8, verbs, if origin { "explicit" } else { "FAIL" }, if ok { "PASS" } else { "FAIL" }
    );
}

// ── LOGINWINDOW (rmbp-ledger B430, MACPARITY row 33) — the avatars' painter and the window's keyboard ─────────────
//
// Left/Right pick the previous/next user tile (the name is copied from the STORE, as a click's is) and leave the
// password field closed; Return opens it (focus to Password), typing opens it too; Esc from the password field
// clears it and goes back to picking. Not on the setter, the create-user form or the Locked screen. Witness on every
// pick: `[login] window users=<n> picked=<name> avatar=<attr:KEY or initials>` (`loginwindow::glass_line`).

/// A tile picked by an arrow, its password field not yet open.
static ARMED: AtomicBool = AtomicBool::new(false);

/// `loginwindow::tile_avatar`'s drawing steps onto the screen's surface (logical px, the surface's clipping).
fn tile_draw(px: &mut [u32], d: super::loginwindow::Draw) -> bool {
    use super::loginwindow::Draw;
    match d {
        Draw::Fill(x, y, w, h, c) => { fill(px, x, y, w, h, c); true }
        Draw::TextIn(x, y, w, h, s, c) => {
            let tw = super::super::metrics::ladvance(s, false, FACE);
            text(px, x + w.saturating_sub(tw) / 2, y + h.saturating_sub(CELL()) / 2, s, c);
            true
        }
        Draw::Icon(x, y, d, key) => {
            use super::super::metrics::size;
            crate::fs::appres::blit_icon_known(px, size(W), size(H()), size(x), size(y), size(d), key)
        }
    }
}

/// Is the log-in form taking tile picks? (Open, not Locked, no power button holding the keyboard, a roster on glass.)
fn picks_on() -> bool {
    FORM.lock().state == State::Open && !LOCKED.load(Ordering::Relaxed) && PFOCUS.load(Ordering::Relaxed) == 0 && user_rows() > 0
}

/// The roster index of the name in the form, if it is a tile's.
fn picked_ix() -> Option<usize> {
    let f = FORM.lock();
    let mut nb = [0u8; users::NAME_MAX];
    (0..user_rows()).find(|&i| users::name_at(i, &mut nb).map_or(false, |n| n == f.name_len && f.name[..n] == nb[..n]))
}

/// Right (`next`) / Left: pick the neighbouring tile, wrapping; the field stays closed until Return. `true` = taken.
fn arrow_pick(next: bool) -> bool {
    if !picks_on() {
        return false;
    }
    let rows = user_rows();
    let i = match (picked_ix(), next) {
        (None, true) => 0,
        (None, false) => rows - 1,
        (Some(i), true) => (i + 1) % rows,
        (Some(i), false) => (i + rows - 1) % rows,
    };
    let mut nb = [0u8; users::NAME_MAX];
    let Some(n) = users::name_at(i, &mut nb) else { return false };
    {
        let mut f = FORM.lock();
        f.name = [0; FIELD_MAX];
        f.name[..n].copy_from_slice(&nb[..n]);
        f.name_len = n;
        clear_passwords(&mut f);
        f.focus = Focus::Name;
        f.message = "";
    }
    ARMED.store(true, Ordering::Relaxed);
    super::loginwindow::glass_line(&nb[..n]);
    true
}

/// Return on an arrow-picked tile: open its password field. `true` = taken (Return did not submit).
fn return_opens() -> bool {
    if !ARMED.load(Ordering::Relaxed) || !picks_on() || FORM.lock().focus != Focus::Name || picked_ix().is_none() {
        return false;
    }
    ARMED.store(false, Ordering::Relaxed);
    FORM.lock().focus = Focus::Password;
    true
}

/// Esc in a picked tile's password field: clear it and go back to picking. `true` = taken.
fn esc_back() -> bool {
    if !picks_on() || FORM.lock().focus != Focus::Password || picked_ix().is_none() {
        return false;
    }
    {
        let mut f = FORM.lock();
        clear_passwords(&mut f);
        f.focus = Focus::Name;
    }
    ARMED.store(true, Ordering::Relaxed);
    true
}

/// `tests loginwindow`'s power-row leg: DIALOG2's headless fixture (three rects, the Tab walk, the keyed press —
/// said, not done). The Sleep lane is only ASKED (`sleep_armed`), never requested: a test sleeps nothing.
pub fn power_row_selftest() -> bool {
    power_row_fixture()
}

/// `tests loginwindow`'s keyboard leg (headless; the form is saved and restored): Right picks tile 0 with the field
/// closed, Return opens it, Esc goes back, Left wraps to the last tile. Needs a roster (`false` on an empty store).
pub fn keys_selftest() -> bool {
    if user_rows() == 0 {
        return false;
    }
    let was = HEADLESS.swap(true, Ordering::Relaxed);
    let saved = { let f = FORM.lock(); (f.state, f.focus, f.name, f.name_len) };
    let pf = PFOCUS.swap(0, Ordering::Relaxed);
    let lk = LOCKED.load(Ordering::Relaxed);
    FORM.lock().state = State::Open;
    FORM.lock().name_len = 0;
    let rows = user_rows();
    let right = arrow_pick(true) && picked_ix() == Some(0) && FORM.lock().focus == Focus::Name && ARMED.load(Ordering::Relaxed);
    let opened = return_opens() && FORM.lock().focus == Focus::Password && !ARMED.load(Ordering::Relaxed);
    let back = esc_back() && FORM.lock().focus == Focus::Name && ARMED.load(Ordering::Relaxed);
    let left = arrow_pick(false) && picked_ix() == Some(rows - 1);
    ARMED.store(false, Ordering::Relaxed);
    {
        let mut f = FORM.lock();
        clear_passwords(&mut f);
        f.state = saved.0;
        f.focus = saved.1;
        f.name = saved.2;
        f.name_len = saved.3;
    }
    PFOCUS.store(pf, Ordering::Relaxed);
    HEADLESS.store(was, Ordering::Relaxed);
    !lk && right && opened && back && left
}

// =================================================================================================
// SETTINGSREKEY (rmbp-ledger B483) — SETTINGS' PASSWORD CHANGE RE-KEYS THE RING, AS `passwd` DOES.
//
// Settings (General's Password, the Users pane's own-row Password and other-row Reset) opened the set form,
// which asked no current password and only wrote the credential: the ring stayed under the old key and the
// next login read `ring=refused … bad-password`. Now [`open_change_password`] picks the mode: the session's OWN
// row (not root) gets the change form — Old password · New · Verify, the Mac's shape — and the worker
// ([`setpw_change`], on `login-submit`, never the render core) makes the three calls `passwd` makes: verify the
// old password (a wrong one writes nothing), write, then `keyring::ring_rekey_at(.., "settings")` (both
// Argon2id derivations, the REKEY door). Another user's row (an administrator's Reset) and root's own keep the
// set form and say so in one line; the worker says `keyring::ring_kept_admin_reset_at(.., "settings")`.
// Design: docs/dev/evidence/rmbp-1005/settingsrekey.md.
// =================================================================================================

/// The set form's modes: a first password (boot / first login), the owner's change, an administrator's reset.
const CHG_FIRST: u8 = 0;
const CHG_OWN: u8 = 1;
const CHG_RESET: u8 = 2;

/// The one line an administrator's reset says (the Settings pane carries it whole; the form, its short half).
pub const RESET_LINE: &str = "the user's secrets stay under the old password until they log in with it";

/// The change form is up (own row: Old · New · Verify).
fn chg_form() -> bool {
    let f = FORM.lock();
    f.state == State::SetPw && f.chg == CHG_OWN
}

/// The change form's rects — three fields stacked as the create-user form's, the button where every form has it.
fn chg_rect(c: Ctl) -> (usize, usize, usize, usize) {
    match c {
        Ctl::OldField => (FIELD_X, gy(46), FIELD_W, FIELD_H()),
        Ctl::PwField => (FIELD_X, gy(82), FIELD_W, FIELD_H()),
        Ctl::Pw2Field => (FIELD_X, gy(118), FIELD_W, FIELD_H()),
        Ctl::Button => (W - LX - BTN_W, gy(150), BTN_W, BTN_H()),
        _ => (0, 0, 0, 0),
    }
}

fn paint_change(px: &mut [u32], f: &Form) {
    let mut title = [0u8; 23 + users::NAME_MAX];
    title[..23].copy_from_slice(b"Change the password of ");
    let n = f.name_len.min(users::NAME_MAX);
    title[23..23 + n].copy_from_slice(&f.name[..n]);
    text(px, LX, gy(14), &title[..23 + n], theme::text_primary());
    craft_rule(px, LX, gy(36), W - 2 * LX); // DESKTOPCRAFT (B631): a one-device-px hairline (was a 2 px frame line)
    for (c, label, buf, len, focus) in [
        (Ctl::OldField, &b"Old password"[..], &f.old, f.old_len, Focus::Old),
        (Ctl::PwField, &b"New"[..], &f.pw, f.pw_len, Focus::Password),
        (Ctl::Pw2Field, &b"Verify"[..], &f.pw2, f.pw2_len, Focus::Retype),
    ] {
        let (x, y, w, _) = chg_rect(c);
        text_to(px, LX, y + 4, label, theme::text_secondary(), FIELD_X - 4);
        field(px, x, y, w, &buf[..len], f.focus == focus, true);
    }
    button(px, Ctl::Button, b"Change", true, true);
    text(px, LX, gy(186), b"Enter or Change   Tab switches", theme::text_secondary());
    if !f.message.is_empty() {
        text(px, LX, gy(212), f.message.as_bytes(), theme::accent());
    }
}

/// The mode for changing `target`'s password while `me` is the session's user — `passwd`'s rule
/// (`ask_old = is_own && target != root`): the owner (not root) changes it, anyone else resets it.
pub fn change_mode(target: &[u8], me: Option<&[u8]>) -> u8 {
    if me == Some(target) && target != users::ROOT_NAME { CHG_OWN } else { CHG_RESET }
}

/// Settings' entry (General's Password, the Users pane's Password / Reset): the change form for the session's
/// own row, the set form with the reset line for any other. Returns `true` when it is an administrator's reset.
pub fn open_change_password(name: &[u8]) -> bool {
    let mut me = [0u8; users::NAME_MAX];
    let mine = users::whoami(&mut me).map(|n| &me[..n]);
    let chg = change_mode(name, mine);
    open_set_password(name, false);
    {
        let mut f = FORM.lock();
        f.chg = chg;
        f.old = [0; FIELD_MAX];
        f.old_len = 0;
        f.focus = if chg == CHG_OWN { Focus::Old } else { Focus::Password };
        f.message = if chg == CHG_OWN { "Old password, then the new one twice" } else { "Reset: their secrets keep the old password" };
    }
    serial_println!(
        "[login] change-password screen open user={} mode={} (SETTINGSREKEY: {})",
        core::str::from_utf8(name).unwrap_or("?"),
        if chg == CHG_OWN { "own" } else { "admin-reset" },
        if chg == CHG_OWN { "the current password first; the ring is re-keyed with the change" } else { RESET_LINE }
    );
    repaint();
    chg == CHG_RESET
}

/// The worker's set/change: `passwd`'s order — the owner's current password verified FIRST (a wrong one writes
/// nothing), the credential written, then the ring re-keyed (own) or the reset said (another's). Both Argon2id
/// derivations run here, on the caller's thread: the `login-submit` worker where one exists.
fn setpw_change(n: &[u8], p: &[u8], o: &[u8], chg: u8) -> Result<(), &'static str> {
    if chg == CHG_OWN && (o.is_empty() || !users::verify(n, o)) {
        return Err("bad-old-password");
    }
    let written = users::set_password_checked(n, p).map_err(users::users_reason);
    #[cfg(feature = "lumen")]
    if written.is_ok() {
        match chg {
            CHG_OWN => { crate::keyring::ring_rekey_at(n, o, p, "settings"); users::keyboot_rekey(n, o, p) } // KEYBOOT (B688): a keyed root follows the password (the slot re-wrapped)
            CHG_RESET => crate::keyring::ring_kept_admin_reset_at(n, "settings"),
            _ => {}
        }
    }
    written
}

/// `tests ringlogin`'s `settings_rekey=`: the mode map is `passwd`'s, and the REAL worker body ([`compute`],
/// Job::SetPw in the owner's mode) with a wrong current password refuses `bad-old-password` on the session's
/// row and writes nothing (the typed new password does not verify after). `no-session` with no session user.
pub fn settings_rekey_fixture() -> &'static str {
    let map = change_mode(b"rk", Some(b"rk")) == CHG_OWN
        && change_mode(b"rk", Some(b"other")) == CHG_RESET
        && change_mode(b"rk", None) == CHG_RESET
        && change_mode(users::ROOT_NAME, Some(users::ROOT_NAME)) == CHG_RESET;
    let mut me = [0u8; users::NAME_MAX];
    let Some(ml) = users::whoami(&mut me) else { return if map { "no-session" } else { "FAIL" } };
    const OLD: &[u8] = b"\x7fsettingsrekey-wrong";
    const NEW: &[u8] = b"\x7fsettingsrekey-new";
    let mut w = Work::empty(Job::SetPw { login_after: false, chg: CHG_OWN });
    w.fill(&me[..ml], NEW, OLD);
    let refused = matches!(compute(&w).0, Outcome::SetPw { written: Err("bad-old-password"), .. });
    let unwritten = !users::verify(&me[..ml], NEW);
    if map && refused && unwritten { "ok" } else { "FAIL" }
}

// =================================================================================================
// LOGINECHO (rmbp-ledger B611) — A KEYSTROKE COSTS ITS FIELD, NOT THE FORM.
//
// Flight 33 (B557's finding): INPUTSTALL `comp_max_ms=258` was the login screen echoing typed keys, 100-258 ms per
// key — every key ended in `repaint()`, which redraws the whole dpi-scaled form (roster tiles and avatars, fields,
// button, power row, footer, all shaped text) and presents it with `wm::present` (`damage_all`: the whole box
// composited). Now a text edit that moves nothing else ([`echo_snapshot`] before the key, [`echo_after`] after it)
// redraws ONLY the focused field, through the same `field()` primitive and the same rect accessor the painter uses
// for that form ([`echo_rect`]: `ctl_rect` / `cu_rect` / `chg_rect` — LOGINFLOW's one-accessor rule), and presents
// that field's surface-row band alone (`wm::present_rows`, FBCON-DMG's banded present). One line per echo:
// `[login] key echo comp_ms=<n> rect=<w>x<h> us=<n> band=<y0>..<y1> field=<name>` (no typed byte, no length).
// `tests loginecho` drives ten keys through the live `consume_key` and asserts the bound.
// =================================================================================================

/// An echoed key over this fails `tests loginecho` (one 60 Hz frame).
pub const ECHO_BOUND_MS: u64 = 16;
/// Keys the witness drives into the password field.
const ECHO_KEYS_DRIVEN: u32 = 10;
/// Keys echoed into their field's rect (this boot).
static ECHO_KEYS: AtomicU32 = AtomicU32::new(0);
/// Text edits that had to take the whole form (the roster pick moved with the name).
static ECHO_FULL: AtomicU32 = AtomicU32::new(0);
/// The longest echo this boot, and the longest since the witness last reset it (us).
static ECHO_MAX_US: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static ECHO_WIN_MAX_US: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// The last echo's physical field rect, packed `w << 32 | h`.
static ECHO_RECT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// What a key may be echoed against: the form's state, the focused field, and (log-in form, Name) the tile the name picks.
type EchoSnap = Option<(State, Focus, Option<usize>)>;

/// Before the key: is it a text edit on a windowed form, and what does the form look like? `None` = not an echo candidate.
fn echo_snapshot(c: u8) -> EchoSnap {
    if !((0x20..=0x7e).contains(&c) || c == 8 || c == 0x7f) || PFOCUS.load(Ordering::Relaxed) != 0 {
        return None;
    }
    let (st, fo) = {
        let f = FORM.lock();
        if !f.windowed || !matches!(f.state, State::Open | State::SetPw | State::CreateUser) {
            return None;
        }
        (f.state, f.focus)
    };
    let pick = if st == State::Open && fo == Focus::Name && !LOCKED.load(Ordering::Relaxed) { picked_ix() } else { None };
    Some((st, fo, pick))
}

/// After the key: echo it into its field if nothing but that field moved. `false` = the caller repaints the whole form.
fn echo_after(s: EchoSnap) -> bool {
    let Some((st, fo, pick)) = s else { return false };
    if PFOCUS.load(Ordering::Relaxed) != 0 {
        return false;
    }
    let (st2, fo2) = {
        let f = FORM.lock();
        (f.state, f.focus)
    };
    if st2 != st || fo2 != fo {
        return false;
    }
    if st == State::Open && fo == Focus::Name && !LOCKED.load(Ordering::Relaxed) && picked_ix() != pick {
        ECHO_FULL.fetch_add(1, Ordering::Relaxed); // the name became (or stopped being) a tile's: the tile repaints too
        return false;
    }
    echo_field()
}

/// The focused field's LOGICAL rect on the form being drawn — the painter's own accessor for that form.
fn echo_rect(state: State, chg: u8, focus: Focus) -> Option<(usize, usize, usize, usize)> {
    let r = match (state, focus) {
        (State::CreateUser, Focus::Name) => cu_rect(Ctl::NameField),
        (State::CreateUser, Focus::Password) => cu_rect(Ctl::PwField),
        (State::CreateUser, Focus::Retype) => cu_rect(Ctl::Pw2Field),
        (State::SetPw, Focus::Old) if chg == CHG_OWN => chg_rect(Ctl::OldField),
        (State::SetPw, Focus::Password) if chg == CHG_OWN => chg_rect(Ctl::PwField),
        (State::SetPw, Focus::Retype) if chg == CHG_OWN => chg_rect(Ctl::Pw2Field),
        (State::SetPw, Focus::Password) => ctl_rect(Ctl::PwField, true),
        (State::SetPw, Focus::Retype) => ctl_rect(Ctl::Pw2Field, true),
        (State::Open, Focus::Name) => ctl_rect(Ctl::NameField, false),
        (State::Open, Focus::Password) => ctl_rect(Ctl::PwField, false),
        _ => return None,
    };
    if r.2 == 0 { None } else { Some(r) }
}

fn echo_field_word(f: Focus) -> &'static str {
    match f {
        Focus::Name => "name",
        Focus::Password => "password",
        Focus::Retype => "retype",
        Focus::Old => "old",
    }
}

/// Redraw ONLY the focused field and present its surface-row band. `false` = no rect for this form (repaint whole).
fn echo_field() -> bool {
    use super::super::metrics::{edge, size};
    let t0 = crate::hidstall::now_us();
    let (x, y, w, h, fo) = {
        let f = FORM.lock();
        if !f.windowed {
            return false;
        }
        let Some((x, y, w, h)) = echo_rect(f.state, f.chg, f.focus) else { return false };
        let (buf, len): (&[u8], usize) = match f.focus {
            Focus::Name => (&f.name, f.name_len),
            Focus::Password => (&f.pw, f.pw_len),
            Focus::Retype => (&f.pw2, f.pw2_len),
            Focus::Old => (&f.old, f.old_len),
        };
        // SAFETY: see `SURF` — the key-owning route, as `repaint`.
        let px: &mut [u32] = surf();
        field(px, x, y, w, &buf[..len.min(FIELD_MAX)], true, f.focus != Focus::Name); // the echo path runs only with PFOCUS == 0, so the focused frame is the painter's
        (x, y, w, h, f.focus)
    };
    let id = WIN.load(Ordering::Relaxed);
    let (y0, y1) = (edge(y), edge(y + h).min(size(H())));
    if id != wm::WIN_NONE {
        crate::video::lag::present_req(); // as `wm::present` does: INPUTSTALL's draw/pre split sees the request
        let _ = wm::present_rows(id, y0, y1);
    }
    let us = crate::hidstall::now_us().saturating_sub(t0);
    let (pw, ph) = (edge(x + w).min(size(W)).saturating_sub(edge(x)), y1.saturating_sub(y0));
    ECHO_KEYS.fetch_add(1, Ordering::Relaxed);
    ECHO_MAX_US.fetch_max(us, Ordering::Relaxed);
    ECHO_WIN_MAX_US.fetch_max(us, Ordering::Relaxed);
    ECHO_RECT.store(((pw as u64) << 32) | ph as u64, Ordering::Relaxed);
    serial_println!("[login] key echo comp_ms={} rect={}x{} us={} band={}..{} field={}", us / 1000, pw, ph, us, y0, y1, echo_field_word(fo));
    true
}

/// Register `tests loginecho` once (folded into `loginfurn::ensure_tests`).
pub fn echo_ensure() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        crate::tests::register("loginecho", echo_selftest);
    }
}

/// `tests loginecho` (R80: only when asked) — with the screen up: ten keys through the live `consume_key` into the
/// password field, each one field-sized band and under [`ECHO_BOUND_MS`]; with no screen: what the boot's keys recorded.
pub fn echo_selftest() {
    let rect = |r: u64| alloc::format!("{}x{}", r >> 32, r & 0xffff_ffff);
    let live = !cfg!(feature = "tests-at-boot")
        && is_open()
        && FORM.lock().windowed
        && WIN.load(Ordering::Relaxed) != wm::WIN_NONE
        && !submit_busy()
        && PFOCUS.load(Ordering::Relaxed) == 0;
    if !live {
        let k = ECHO_KEYS.load(Ordering::Relaxed);
        if k == 0 {
            serial_println!(":: LOGINECHO: keys=0 -> SKIP :: reason=screen-down bound_ms={} full={}", ECHO_BOUND_MS, ECHO_FULL.load(Ordering::Relaxed));
            return;
        }
        let mx = ECHO_MAX_US.load(Ordering::Relaxed);
        serial_println!(
            ":: LOGINECHO: keys={} echoed={} full={} comp_max_ms={} comp_max_us={} rect={} -> {} :: bound_ms={} mode=recorded",
            k, k, ECHO_FULL.load(Ordering::Relaxed), mx / 1000, mx, rect(ECHO_RECT.load(Ordering::Relaxed)),
            if mx < ECHO_BOUND_MS * 1000 { "PASS" } else { "FAIL" }, ECHO_BOUND_MS
        );
        return;
    }
    // Save what the drive moves: the focus, the password field, the arrow-pick latch.
    let (focus0, mut pw0, pwl0) = {
        let f = FORM.lock();
        (f.focus, f.pw, f.pw_len)
    };
    let armed = ARMED.swap(false, Ordering::Relaxed);
    FORM.lock().focus = Focus::Password;
    repaint(); // the focus move is one whole-form compose, outside the ten
    let (k0, f0) = (ECHO_KEYS.load(Ordering::Relaxed), ECHO_FULL.load(Ordering::Relaxed));
    ECHO_WIN_MAX_US.store(0, Ordering::Relaxed);
    for _ in 0..ECHO_KEYS_DRIVEN {
        let _ = consume_key(b'x');
    }
    let echoed = ECHO_KEYS.load(Ordering::Relaxed).wrapping_sub(k0);
    let full = ECHO_FULL.load(Ordering::Relaxed).wrapping_sub(f0);
    let mx = ECHO_WIN_MAX_US.load(Ordering::Relaxed);
    {
        let mut f = FORM.lock();
        f.pw = pw0;
        f.pw_len = pwl0;
        f.focus = focus0;
    }
    pw0 = [0; FIELD_MAX]; // the saved copy of a typed password does not outlive the drive
    let _ = pw0;
    ARMED.store(armed, Ordering::Relaxed);
    repaint();
    let pass = echoed == ECHO_KEYS_DRIVEN && full == 0 && mx < ECHO_BOUND_MS * 1000;
    serial_println!(
        ":: LOGINECHO: keys={} echoed={} full={} comp_max_ms={} comp_max_us={} rect={} -> {} :: bound_ms={} mode=driven",
        ECHO_KEYS_DRIVEN, echoed, full, mx / 1000, mx, rect(ECHO_RECT.load(Ordering::Relaxed)), if pass { "PASS" } else { "FAIL" }, ECHO_BOUND_MS
    );
}

// ── DESKTOPCRAFT (rmbp-ledger B631) — the login card's paint ─────────────────────────────────────────────────────
// Paint only: every `ctl_rect` (the press router's geometry) is drawn exactly where it was; the boxes are now the
// kit's (`video::draw`): rounded, anti-aliased, a hairline edge, a soft shadow under a button, and the accent focus
// ring OUTSIDE a focused field or a keyboard-focused button. The text and the caret are drawn as before.

#[derive(Clone, Copy, PartialEq)]
enum Craft {
    /// A text field (`field_bg`, a control edge).
    Field,
    /// A plain push button (`knob_face`, a soft shadow, a control edge).
    Button,
    /// The default button (the accent).
    Primary,
    /// A user's card, not picked (the raised group fill, a hairline).
    Tile,
    /// The picked user's card (the accent).
    Picked,
}

/// The logical rect `(x, y, w, h)` as a device rect on the screen's surface.
fn craft_rect(x: usize, y: usize, w: usize, h: usize) -> super::super::draw::Rect {
    let e = super::super::metrics::edge;
    let (x0, y0) = (e(x) as i32, e(y) as i32);
    super::super::draw::Rect::new(x0, y0, e(x + w) as i32 - x0, e(y + h) as i32 - y0)
}

fn craft_box(px: &mut [u32], x: usize, y: usize, w: usize, h: usize, kind: Craft, ring: bool) {
    use super::super::draw::{self, Ink, Surf, DIMS};
    let sw = super::super::metrics::size(W);
    let n = (sw * super::super::metrics::size(H())).min(px.len());
    let mut s = Surf::new(&mut px[..n], sw);
    let r = craft_rect(x, y, w, h);
    let rad = (crate::ui::px(if kind == Craft::Field { DIMS.field_radius } else { DIMS.button_radius }) as i32).min(r.h / 2);
    if matches!(kind, Craft::Button | Craft::Primary) {
        draw::shadow_rrect(&mut s, r.offset(0, crate::ui::px(DIMS.button_drop) as i32), rad, crate::ui::px(DIMS.button_blur) as i32, theme::shadow_soft());
    }
    let face = match kind {
        Craft::Field => theme::surface_content(),
        Craft::Button => theme::knob_face(),
        Craft::Primary | Craft::Picked => theme::accent(),
        Craft::Tile => theme::group_fill(),
    };
    draw::fill_rrect(&mut s, r, rad, face);
    let edge = match kind {
        Craft::Tile => Ink::argb(theme::hairline()),
        Craft::Primary | Craft::Picked => Ink::new(theme::accent(), 0),
        _ => Ink::argb(theme::control_edge()),
    };
    draw::stroke_rrect(&mut s, r, rad, 1, edge);
    if ring {
        let fw = crate::ui::px(DIMS.focus_ring) as i32;
        draw::stroke_rrect(&mut s, r.inset(-fw), rad + fw, fw, Ink::argb(theme::focus_ring()));
    }
}

/// A one-device-px hairline across the logical span `(x, y, w)`.
fn craft_rule(px: &mut [u32], x: usize, y: usize, w: usize) {
    use super::super::draw::{self, Ink, Surf};
    let sw = super::super::metrics::size(W);
    let n = (sw * super::super::metrics::size(H())).min(px.len());
    let mut s = Surf::new(&mut px[..n], sw);
    let r = craft_rect(x, y, w, 1);
    draw::hairline_h(&mut s, r.x, r.y, r.w, Ink::argb(theme::hairline()));
}

// =================================================================================================
// KEYBOOT (rmbp-ledger B688) — THE UNLOCK FORM and THE WORDS SCREEN. TAIL-APPENDED; every call site above is a
// same-line fold (`State::{Unlock, Words}`, `Ctl::Kb`, `Job/Outcome::VolUnlock`, the painter, the key and press
// routes, `submit`, `apply_create`).
//
// THE UNLOCK FORM ([`open_unlock`], from `users::keyboot_hold` before the root binds): the set-password form's
// shape with ONE field — the password, or (Tab, or the switch button) the 24 recovery words. Enter or Unlock hands
// the secret to the login worker (`Job::VolUnlock`), which calls `unafs::unlock_root` (`UnaFS::mount_with`, the
// Argon2id at the slot's costs, then the bind). A wrong password and wrong words read ONE text; the form stays and
// the person retries. Nothing typed is printed (BP-security-5); the words buffer is wiped on success and on every
// switch. The form is the boot's first screen, so the splash gives the glass up to it (`open_as`).
//
// THE WORDS SCREEN ([`kb_words_pending`], from `apply_create` once the first administrator's password keyed the
// root): the 24 words in a 4 x 6 grid, "write these down", and a Continue that only a CLICK presses — every key is
// swallowed, so a held Enter cannot skip it. Continue wipes the drawn words off the RAM surface, drops the words
// (wiped on drop) and closes into the session. `users::keyboot_words_take` hands them over once; never the wire.
// =================================================================================================

/// KEYBOOT: the words field's capacity — 24 words of at most six letters, their spaces, and slack.
const KB_WORDS_MAX: usize = 192;
/// KEYBOOT: what Continue does after the words — close into the first administrator's session.
const KB_AFTER_CREATE: u8 = 1;
/// KEYBOOT: the one refusal text (a wrong password and wrong words alike).
const KB_REFUSED: &str = "Wrong password or recovery key";

struct Kb {
    words: [u8; KB_WORDS_MAX],
    wlen: usize,
    recovery: bool,
    after: u8,
}

static KB: crate::sync::Mutex<Kb> = crate::sync::Mutex::new(Kb { words: [0; KB_WORDS_MAX], wlen: 0, recovery: false, after: 0 });
/// KEYBOOT: the words on the glass, from the take to Continue (wiped on drop).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
static KB_SHOWN: crate::sync::Mutex<Option<::unafs::RecoveryWords>> = crate::sync::Mutex::new(None);

fn kb_wipe_words(k: &mut Kb) {
    // SAFETY: a plain store into our own buffer; volatile so the scrub is not elided.
    unsafe { core::ptr::write_volatile(&mut k.words, [0; KB_WORDS_MAX]) };
    k.wlen = 0;
}

/// KEYBOOT: open the unlock form (the root is keyed; `users::keyboot_hold`).
pub fn open_unlock() {
    {
        let mut k = KB.lock();
        kb_wipe_words(&mut k);
        k.recovery = false;
    }
    open_as(State::Unlock);
    {
        let mut f = FORM.lock();
        if f.state == State::Unlock {
            f.focus = Focus::Password;
            f.message = "";
        }
    }
    serial_println!("[login] unlock form open (KEYBOOT: the root volume is keyed; its password, or Tab for the 24 recovery words; nothing typed is printed)");
    repaint();
}

/// KEYBOOT: the forms' rects — the unlock form's field, Unlock and the switch; the words screen's Continue.
fn kb_rect(c: Ctl, st: State) -> (usize, usize, usize, usize) {
    match (st, c) {
        (State::Unlock, Ctl::PwField) => (FIELD_X, gy(76), FIELD_W, FIELD_H()),
        (State::Unlock, Ctl::Button) => (W - LX - BTN_W, gy(150), BTN_W, BTN_H()),
        (State::Unlock, Ctl::Kb(0)) => (LX, gy(150), 176, BTN_H()),
        (State::Words, Ctl::Kb(1)) => (W - LX - BTN_W, gy(236), BTN_W, BTN_H()),
        _ => (0, 0, 0, 0),
    }
}

/// KEYBOOT: `Some(hit)` while one of the two forms is up (`ctl_at`'s first question), `None` otherwise.
fn kb_ctl_at(lx: i32, ly: i32) -> Option<Option<Ctl>> {
    let st = FORM.lock().state;
    let cs: &[Ctl] = match st {
        State::Unlock => &[Ctl::PwField, Ctl::Button, Ctl::Kb(0)],
        State::Words => &[Ctl::Kb(1)],
        _ => return None,
    };
    Some(cs.iter().copied().find(|&c| {
        let (rx, ry, rw, rh) = kb_rect(c, st);
        rw > 0 && lx >= rx as i32 && lx < (rx + rw) as i32 && ly >= ry as i32 && ly < (ry + rh) as i32
    }))
}

/// KEYBOOT: a push button drawn from [`kb_rect`] (the kit's button, a centred caption).
fn kb_button(px: &mut [u32], c: Ctl, st: State, label: &[u8], primary: bool) {
    let (x, y, w, h) = kb_rect(c, st);
    craft_box(px, x, y, w, h, if primary { Craft::Primary } else { Craft::Button }, false);
    let tw = super::super::metrics::ladvance(label, false, FACE);
    text_to(px, x + w.saturating_sub(tw) / 2, y + h.saturating_sub(CELL()) / 2, label, if primary { theme::surface_raised() } else { theme::text_primary() }, x + w); // TEXTSCALE3 (B849): inside its box
}

/// KEYBOOT: the painter for both forms (`repaint` holds `FORM`; this takes `KB` after it, never before).
fn kb_paint(px: &mut [u32], f: &Form) {
    if f.state == State::Words {
        return kb_paint_words(px);
    }
    let k = KB.lock();
    text(px, LX, gy(14), b"This disk is locked", theme::text_primary());
    craft_rule(px, LX, gy(36), W - 2 * LX);
    let lead: &[u8] = if k.recovery { b"Type the 24 words of your recovery key" } else { b"Type your password to start UnaOS" };
    text(px, LX, gy(46), lead, theme::text_secondary());
    let (x, y, w, _) = kb_rect(Ctl::PwField, State::Unlock);
    text_to(px, LX, y + 4, if k.recovery { b"Words" } else { b"Password" }, theme::text_secondary(), FIELD_X - 4);
    if k.recovery {
        // The tail of what was typed that fits the field (the field shows at most FIELD_MAX bytes).
        let typed = &k.words[..k.wlen];
        let mut s = k.wlen.saturating_sub(FIELD_MAX);
        while s < typed.len() && super::super::metrics::ladvance(&typed[s..], false, FACE) + 16 > w {
            s += 1;
        }
        field(px, x, y, w, &typed[s..], true, false);
        let n = typed.split(|&b| b == b' ').filter(|t| !t.is_empty()).count().min(99);
        let mut line = *b"Words typed: 00 of 24";
        line[13] = b'0' + (n / 10) as u8;
        line[14] = b'0' + (n % 10) as u8;
        text(px, FIELD_X, gy(112), &line, theme::text_secondary());
    } else {
        field(px, x, y, w, &f.pw[..f.pw_len], true, true);
    }
    kb_button(px, Ctl::Button, State::Unlock, b"Unlock", true);
    kb_button(px, Ctl::Kb(0), State::Unlock, if k.recovery { b"Use password" } else { b"Use recovery key" }, false);
    let hint: &[u8] = if k.recovery { b"Enter unlocks   Tab: password" } else { b"Enter unlocks   Tab: recovery key" };
    text(px, LX, gy(186), hint, theme::text_secondary());
    if submit_busy() { kb_progress(px); } else if !f.message.is_empty() { // KEYBOOT2 (B810): the unlock's progress while the worker runs
        text(px, LX, gy(212), f.message.as_bytes(), theme::accent());
    }
}

/// KEYBOOT: the words screen — 24 numbered words, column by column, and Continue.
fn kb_paint_words(px: &mut [u32]) {
    text(px, LX, gy(14), b"Your recovery key", theme::text_primary());
    craft_rule(px, LX, gy(36), W - 2 * LX);
    text(px, LX, gy(44), b"Write these 24 words down. They are shown once.", theme::text_secondary());
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        let g = KB_SHOWN.lock();
        if let Some(words) = g.as_ref() {
            let colw = (W - 2 * LX) / 4;
            for i in 0..::unafs::keyslot::RECOVERY_WORDS {
                let Some(wd) = words.word(i) else { break };
                let mut cell = [0u8; 16];
                let num = i + 1;
                let mut n = 0;
                if num >= 10 {
                    cell[n] = b'0' + (num / 10) as u8;
                    n += 1;
                }
                cell[n] = b'0' + (num % 10) as u8;
                cell[n + 1] = b' ';
                n += 2;
                let m = wd.len().min(cell.len() - n);
                cell[n..n + m].copy_from_slice(&wd.as_bytes()[..m]);
                n += m;
                text(px, LX + (i / 6) * colw, gy(66) + (i % 6) * theme::metrics().grow(20), &cell[..n], theme::text_primary());
                // SAFETY: our own stack buffer; volatile so the scrub of the word copy is not elided.
                unsafe { core::ptr::write_volatile(&mut cell, [0; 16]) };
            }
        }
    }
    text(px, LX, gy(192), b"Anyone with these words can open this disk.", theme::text_secondary());
    kb_button(px, Ctl::Kb(1), State::Words, b"Continue", true);
}

/// KEYBOOT: switch the unlock form between the password and the words; both buffers are wiped.
fn kb_toggle() {
    let rec = {
        let mut k = KB.lock();
        k.recovery = !k.recovery;
        kb_wipe_words(&mut k);
        k.recovery
    };
    let mut f = FORM.lock();
    f.message = "";
    clear_passwords(&mut f);
    drop(f);
    serial_println!("[login] unlock form mode={} (KEYBOOT)", if rec { "words" } else { "password" });
}

/// KEYBOOT: the two forms' keys (`consume_key`, after its belt and busy check). `false` = not one of the forms.
fn kb_key(c: u8) -> bool {
    let st = FORM.lock().state;
    match st {
        State::Words => { kb_words_key(c); true } // WORDSPOINTER (B1094): Enter/Space after the dwell and a key-quiet gap is Continue (a held key never passes, so the words are seen, never skipped); every other key is withheld (tail)
        State::Unlock => {
            match c {
                b'\t' => kb_toggle(),
                b'\n' | b'\r' => submit(),
                8 | 0x7f => {
                    let rec = KB.lock().recovery;
                    if rec {
                        let mut k = KB.lock();
                        k.wlen = k.wlen.saturating_sub(1);
                    } else {
                        let mut f = FORM.lock();
                        f.pw_len = utf8_back(&f.pw, f.pw_len); // KEYCHARS (B718)
                    }
                }
                0x20..=0x7e => {
                    let rec = KB.lock().recovery;
                    if rec {
                        let mut k = KB.lock();
                        if k.wlen < KB_WORDS_MAX {
                            let i = k.wlen;
                            k.words[i] = c;
                            k.wlen += 1;
                        }
                    } else {
                        let mut f = FORM.lock();
                        if f.pw_len < FIELD_MAX {
                            let i = f.pw_len;
                            f.pw[i] = c;
                            f.pw_len += 1;
                        }
                    }
                }
                _ => {}
            }
            repaint();
            true
        }
        _ => false,
    }
}

/// KEYBOOT: a press on one of the two forms' own controls (`press_swallow`).
fn kb_press(i: u8) {
    let st = FORM.lock().state;
    match (st, i) {
        (State::Unlock, 0) => kb_toggle(),
        (State::Words, 1) => kb_continue(),
        _ => {}
    }
}

/// KEYBOOT: `submit`'s first question. The unlock form hands its secret to the worker; the words screen ignores
/// Enter. `false` = not one of the forms.
fn kb_submit() -> bool {
    let (st, mut pw, plen) = {
        let f = FORM.lock();
        (f.state, f.pw, f.pw_len)
    };
    match st {
        State::Words => {}
        State::Unlock => {
            let (recovery, wlen) = {
                let k = KB.lock();
                (k.recovery, k.wlen)
            };
            if recovery && wlen == 0 {
                FORM.lock().message = "Type the 24 words";
            } else if !recovery && plen == 0 {
                FORM.lock().message = "Type your password";
            } else {
                let secret: &[u8] = if recovery { &[] } else { &pw[..plen] }; // the words travel in `KB`, never in the work item
                kb_dispatch(recovery, secret); // KEYBOOT2 (B810): `[login] unlock submit …`, then the same dispatch
            }
        }
        _ => return false,
    }
    // SAFETY: our own local copy of the password; volatile so the scrub is not elided.
    unsafe { core::ptr::write_volatile(&mut pw, [0; FIELD_MAX]) };
    true
}

/// KEYBOOT: the worker's half — `unafs::unlock_root` with the password (from the work item) or the words (copied
/// out of the form's buffer and wiped here). The outcome carries a word, never the secret.
fn kb_compute(w: &Work, words: bool) -> (Outcome, u64, u64) {
    let t = crate::arch::ms();
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    let (ok, why) = {
        use crate::fs::unafs::MountError;
        use ::unafs::fs::FileSystemError;
        use ::unafs::KeySlotError;
        let mine = || w.n == 0 || live(w.n); // the form gave up on it, or Log Out did: its key is not parked
        let r = if words {
            let mut buf = [0u8; KB_WORDS_MAX];
            let n = {
                let k = KB.lock();
                buf[..k.wlen].copy_from_slice(&k.words[..k.wlen]);
                k.wlen
            };
            let r = match core::str::from_utf8(&buf[..n]) {
                Ok(s) => crate::fs::unafs::keyboot_unwrap(&::unafs::Unlock::Recovery(s), &mine),
                Err(_) => Err(MountError::Fs(FileSystemError::KeySlot(KeySlotError::BadRecovery))),
            };
            // SAFETY: our own stack buffer; volatile so the scrub of the words copy is not elided.
            unsafe { core::ptr::write_volatile(&mut buf, [0; KB_WORDS_MAX]) };
            r
        } else {
            crate::fs::unafs::keyboot_unwrap(&::unafs::Unlock::Password(&w.pw[..w.plen]), &mine)
        };
        match r {
            Ok(()) => (true, ""),
            Err(MountError::Fs(FileSystemError::KeySlot(KeySlotError::KeyRefused))) => (false, "refused"),
            Err(MountError::Fs(FileSystemError::KeySlot(KeySlotError::BadRecovery))) => (false, "words"),
            Err(MountError::Fs(FileSystemError::KeySlot(KeySlotError::Unsupported))) => (false, "unsupported"),
            Err(MountError::Fs(FileSystemError::KeySlot(KeySlotError::NoMemory))) => (false, "memory"),
            Err(MountError::Busy) => (false, "busy"),
            Err(_) => (false, "disk"),
        }
    };
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    let (ok, why) = {
        let _ = (w, words);
        (false, "unbuilt")
    };
    let kdf_ms = crate::arch::ms().saturating_sub(t); kb_kdf_said(ok, why, kdf_ms); (Outcome::VolUnlock { ok, why }, kdf_ms, 0) // KEYBOOT3 (B856): the KDF's own line, on the task that ran it, BEFORE the bind (tail). LINE-NEUTRAL
}

/// KEYBOOT: the render task's half. Unwrapped: KEYBOOT2's bind runs HERE, on the render task (`unafs::keyboot_bind`,
/// RENDERWEDGE-bounded), then the form goes and the hold releases on the next storage pass. Refused: ONE text for a
/// wrong password and wrong words, the field cleared, the form kept (the words stay for a typo fix). The form is
/// touched only while it is up (`tests keyboot`'s leg runs this with no form).
fn kb_apply(ok: bool, why: &'static str) {
    let (ok, why) = if ok { KB_BOUND.lock().take().unwrap_or_else(kb_bind) } else { (false, why) };
    if !ok {
        kb_released(); // a key kept for a busy disk goes with the refusal
    }
    kb_wire(ok, why);
    let form = FORM.lock().state == State::Unlock;
    if ok {
        if form {
            {
                let mut k = KB.lock();
                kb_wipe_words(&mut k);
                k.recovery = false;
            }
            take_down();
            FORM.lock().state = State::Closed;
            serial_println!("[login] unlock form closed kdf_ms={} (KEYBOOT: the root is open; the boot goes on)", kb_kdf_ms());
        }
        return;
    }
    if !form {
        return;
    }
    serial_println!("[login] unlock refused reason={} (one text on the glass for a wrong password and wrong words)", if why == "refused" { "key" } else { why });
    let mut f = FORM.lock();
    f.message = match why {
        "refused" | "words" => KB_REFUSED,
        "unsupported" => "This disk's key needs a newer UnaOS",
        "memory" => "Not enough memory - try again",
        "busy" => "The disk is busy - try again",
        "other" => "Another disk is in use as the system disk",
        _ => "Could not read the disk - try again",
    };
    clear_passwords(&mut f);
}

/// KEYBOOT: after the create-user form's session opened — `true` when the root was just keyed and its words are now
/// on the glass (the caller returns; Continue finishes with `after`), `false` otherwise (the caller goes on).
fn kb_words_pending(after: u8) -> bool {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    if let Some(w) = users::keyboot_words_take() {
        if !FORM.lock().windowed {
            drop(w);
            serial_println!("[login] recovery words NOT shown (headless form: no glass to show them on; dropped, the password still unlocks)");
            return false;
        }
        *KB_SHOWN.lock() = Some(w);
        KB.lock().after = after; kb_words_up(true); // WORDSPOINTER (B1094): the sheet's clock, the once-per-sheet line reset, the pointer pinned visible (tail). LINE-NEUTRAL
        {
            let mut f = FORM.lock();
            f.state = State::Words;
            f.message = "";
            clear_passwords(&mut f);
        }
        serial_println!("[login] recovery words shown (KEYBOOT: 24 words, once, on the glass only; Continue: a click, or Enter/Space after 2 s; the pointer held visible)");
        repaint();
        return true;
    }
    let _ = after;
    false
}

/// KEYBOOT: the words screen is up — `prtscr` refuses every capture while it is (`reason=recovery-words`).
pub fn words_up() -> bool {
    FORM.lock().state == State::Words
}

/// KEYBOOT: Continue — the drawn words are wiped off the RAM surface (it outlives the row), the words dropped
/// (wiped), and the session the create-user form opened is closed into.
fn kb_continue() {
    if FORM.lock().windowed { fill(surf(), 0, 0, W, H(), theme::surface_window()); } crate::pal::cursor_pin(false); // WORDSPOINTER (B1094): headless drew nothing (the witness mints no login surface); the pointer pin drops on the one exit from the sheet. LINE-NEUTRAL
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    drop(KB_SHOWN.lock().take());
    let after = core::mem::replace(&mut KB.lock().after, 0);
    if after == KB_AFTER_CREATE { crate::boot::session_fold_open(); } if !crate::boot::session_fold() { serial_println!("[login] recovery words dismissed (Continue; nothing keeps them)"); } // CONTINUEREST (rmbp-ledger B1121): the Continue into a session opens the press's line fold here (boot.rs tail) and this line is one it folds. LINE-NEUTRAL, code first
    if after == KB_AFTER_CREATE {
        close_into_session();
        users::installer_desktop_ignite(); session_line(); // CONTINUEREST (rmbp-ledger B1121): the press's ONE `[session] opened` line (file tail). LINE-NEUTRAL, code first
    } else {
        take_down();
        FORM.lock().state = State::Closed;
    }
}

// KEYCHARS (rmbp-ledger B718) — TAIL-APPENDED. The PASSWORD fields take a layout CHARACTER (`pal::Event::Char`, at or
// above U+0080 — `ü`, a dead-key `é`, AltGr `€`), stored as its UTF-8 bytes (the secret is bytes; the hash reads them
// as typed). Asked by `wc_route_event`'s screen arm, the one that takes every key while the screen is up (BP-input-4),
// so a character never reaches a ring or the wire. The name field takes ASCII only (account names are), so a
// character there is swallowed. Backspace drops a whole character ([`utf8_back`]).

/// The length `n` of `buf` after one Backspace: the last UTF-8 character (its continuation bytes and its lead) removed.
fn utf8_back(buf: &[u8], n: usize) -> usize {
    let mut n = n.min(buf.len());
    while n > 0 {
        n -= 1;
        if buf[n] & 0xC0 != 0x80 {
            break;
        }
    }
    n
}

/// One typed character for the screen; `true` = consumed (the screen is up). Mirrors [`consume_key`]'s belt (the row
/// heal, the latency stamp, the submit drain and busy check); a power button holding the keyboard takes no text.
pub fn consume_char(ch: char) -> bool {
    if !is_open() {
        return false;
    }
    heal_if_row_gone();
    crate::boot::key_taken();
    kb_drain_key(); // KEYBOOT4 (B864): `submit_drain` labelled `on=key` (tail)
    if submit_busy() || PFOCUS.load(Ordering::Relaxed) != 0 {
        return true;
    }
    let mut b = [0u8; 4];
    let enc = ch.encode_utf8(&mut b).as_bytes();
    let st = FORM.lock().state;
    if st == State::Words || st == State::Unreadable || (st == State::Unlock && KB.lock().recovery) {
        return true; // the words screen swallows every key; the recovery words are ASCII. READSIDE7: the accounts screen fills no field
    }
    {
        let mut g = FORM.lock();
        let f = &mut *g;
        let unlock = st == State::Unlock;
        let (buf, len): (&mut [u8; FIELD_MAX], &mut usize) = match f.focus {
            _ if unlock => (&mut f.pw, &mut f.pw_len),
            Focus::Password => (&mut f.pw, &mut f.pw_len),
            Focus::Retype => (&mut f.pw2, &mut f.pw2_len),
            Focus::Old => (&mut f.old, &mut f.old_len),
            Focus::Name => return true,
        };
        if *len + enc.len() <= FIELD_MAX {
            buf[*len..*len + enc.len()].copy_from_slice(enc);
            *len += enc.len();
        }
    }
    repaint();
    true
}

// ── CLOCKPAINTERS (rmbp-ledger B719, BP-bar-17) — the login screen's CIVIL LINE ─────────────────────────────────────
// The first civil print before a session: the date and the clock in Principia's locale (`clock::locale::fmt_stamp`,
// the zone and the region the machine's store holds), small, right-aligned on the card's footer row on the log-in face
// (and the locked one). Unset clock: nothing is drawn. The render pulse (`submit_drain`) repaints once when the minute
// moves; the anchor is read with `try_unix_now`, never a blocking lock.

/// The UTC minute the last paint showed (`u64::MAX` = none yet).
static CIVIL_MIN: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(u64::MAX);

/// Paint the civil line on the footer row; returns the room it took (its width plus a gap, 0 when nothing drew), so
/// the safe-mode hint picks its short form beside it.
fn civil_line(px: &mut [u32]) -> usize {
    let Some(u) = crate::clock::try_unix_now() else { return 0 };
    let face = crate::video::text::Face::Chrome;
    let s = crate::clock::locale::fmt_stamp(crate::clock::locale::Painter::Login, u);
    let w = super::super::metrics::ladvance(s.as_bytes(), false, face);
    let fy = H().saturating_sub(super::super::metrics::lcell_h(face) + 4);
    let x = W.saturating_sub(LX + w);
    let _ = super::super::metrics::text(px, super::super::metrics::size(W), super::super::metrics::size(H()), W, x, fy, s.as_bytes(), theme::text_secondary(), false, face);
    w + 12
}

/// The render pulse: repaint once when the civil minute moves past the one on the glass (one try-read, one load).
fn civil_tick() {
    let last = CIVIL_MIN.load(Ordering::Relaxed);
    if last == u64::MAX || WIN.load(Ordering::Relaxed) == wm::WIN_NONE {
        return;
    }
    if crate::clock::try_unix_now().is_some_and(|u| u / 60 != last) {
        repaint();
    }
}

// ── KEYBOOT2 (rmbp-ledger B810) — THE UNLOCK OFF THE RENDER TASK, ON THE WIRE ──────────────────────────────────────────
// FLIGHT 37 §6: Enter on the unlock form hung the machine. The form's submit is INPUTSTALL M5's hand-off as before, with
// three changes: an unlock always takes the worker when a worker core exists (`kb_off_render`, folded onto
// `dispatch_old`'s `windowed` line — never the KDF inline on the render/input task); the worker half is
// `unafs::keyboot_unwrap` (the slot read, then the ONE Argon2id with interrupts live) and the bind half
// `unafs::keyboot_bind` runs from `kb_apply` on the render task (RENDERWEDGE-bounded); the form shows the elapsed time
// while the worker runs. Wire: `[login] unlock submit mode= on=` · `[keyboot] unlock kdf_ms= read_ms= bind_ms=
// masked_max_us= kdf_if= target= -> ok|refused why=` · `[login] unlock form closed kdf_ms=`. `tests keyboot`'s unlock
// leg enters through [`kb_leg_submit`], the same [`kb_dispatch`] the form's Enter makes.

/// KEYBOOT2: the jobs whose slow half never runs on the render task, windowed or headless.
fn kb_off_render(job: Job) -> bool {
    matches!(job, Job::VolUnlock { .. })
}

/// KEYBOOT2: where an unlock's slow half runs — `worker` (a worker core exists) or `inline`.
pub fn kb_on() -> &'static str {
    match kb_worker(Job::VolUnlock { words: false }) { Some(0) if cfg!(target_arch = "aarch64") => "boot-core", Some(_) => "worker", None => "inline" } // KEYBOOT3 (B856): the core `kb_worker` picks; `boot-core` = the Pi's core 0 (1-2 APs)
}

/// KEYBOOT2: the unlock form's submit (and the fixture's): said on the wire, then INPUTSTALL's dispatch.
fn kb_dispatch(words: bool, secret: &[u8]) {
    serial_println!(
        "[login] unlock submit mode={} on={} (KEYBOOT2: the KDF on the worker; nothing typed is printed)",
        if words { "words" } else { "password" },
        kb_on()
    );
    dispatch(Job::VolUnlock { words }, b"", secret);
}

/// KEYBOOT2 (`tests keyboot`): submit `pw` exactly as the unlock form's Enter does. `false` while a submit is busy.
pub fn kb_leg_submit(pw: &[u8]) -> bool {
    if submit_busy() {
        return false;
    }
    kb_dispatch(false, pw);
    true
}

/// KEYBOOT2: the render pulse while a submit is on the worker — the unlock form repaints its elapsed line (5 Hz at most).
fn kb_tick() {
    static LAST: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    if FORM.lock().state != State::Unlock {
        return;
    }
    let now = crate::arch::ms();
    if now.saturating_sub(LAST.load(Ordering::Relaxed)) < 200 {
        return;
    }
    LAST.store(now, Ordering::Relaxed);
    repaint();
}

/// KEYBOOT2: INPUTSTALL's bound released a submit — an unlock key the worker parked is dropped (wiped).
fn kb_released() {
    KB_BIND_T0.store(0, Ordering::Relaxed); // SR10695: a given-up unlock's clock is not the next one's
    let _ = KB_BOUND.lock().take();
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    crate::fs::unafs::keyboot_pending_drop();
}

/// KEYBOOT2: the unlock form's message row while the worker runs: `Unlocking the disk... <s>.<d> s`.
fn kb_progress(px: &mut [u32]) {
    let el = crate::arch::ms().saturating_sub(BUSY_T0_MS.load(Ordering::Relaxed));
    let s = alloc::format!("Unlocking the disk... {}.{} s", el / 1000, (el % 1000) / 100);
    text(px, LX, gy(212), s.as_bytes(), theme::text_secondary());
}

/// KEYBOOT2: the bind half on the render task — `(true, "")` bound, else the refusal's word.
fn kb_bind() -> (bool, &'static str) {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        match crate::fs::unafs::keyboot_bind() {
            Ok(_) => (true, ""),
            Err(crate::fs::unafs::MountError::Busy) => (false, "busy"),
            Err(crate::fs::unafs::MountError::OtherVolume) => (false, "other"),
            Err(_) => (false, "disk"),
        }
    }
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    {
        (false, "unbuilt")
    }
}

/// KEYBOOT2: the last unlock's KDF ms (0 where the unlock is not built).
fn kb_kdf_ms() -> u64 {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        crate::fs::unafs::keyboot_report().kdf_ms
    }
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    {
        0
    }
}

/// KEYBOOT2: `[keyboot] unlock kdf_ms= read_ms= bind_ms= masked_max_us= kdf_if= target= -> ok|refused why=` — once per
/// unlock outcome (a wrong password is `why=mac`: the slot's tag refused the key).
fn kb_wire(ok: bool, why: &'static str) {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        let r = crate::fs::unafs::keyboot_report();
        let w = if why == "refused" { "mac" } else { why };
        serial_println!(
            "[keyboot] unlock kdf_ms={} read_ms={} bind_ms={} masked_max_us={} kdf_if={} target={} -> {}{}",
            r.kdf_ms, r.read_ms, if ok { r.bind_ms } else { 0 }, r.masked_max_us, r.kdf_if, r.target, if ok { "ok" } else { "refused why=" }, if ok { "" } else { w }
        );
    }
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    let _ = (ok, why);
}

// ── TEXTSCALE3 (rmbp-ledger B849) — the login card reflows with the text size ───────────────────────────────────────
// The card draws the UI face (`FACE`) on bands that sat at constant logical tops on a 16 px rhythm, so the largest
// text step overwrote its own rows. Every band top is now `gy(top)`: the top at the default size grown once for each
// text band above it, the count read from ONE table (`BANDS`), and the boxes (`FIELD_H`, `BTN_H`, `PWR_H`) hold the
// UI line (`theme::metrics().grow`, TEXTSCALE's one reader). The card's height (`h_at`) is set at open (`CARD_H`) and
// RE-SEATED live (TEXTSCALERESEAT B880): the open reserves the surface for the card's LARGEST height (`h_at` at the
// cap, `CARD_CAP`) and names that capacity at create, and the restyle hook (`font_repaint` -> `reseat`) repaints at the
// new `h_at` and asks `wm::resize_kernel_row` for it; past the capacity the door refuses and the card keeps its height.
// Labels clip at the field; captions stay inside their box. The default size draws the constants.

/// THE BAND TABLE — every literal band top the card's forms use, at the default size, and the number of text bands
/// above it (each grows the top by what the UI line grew). A new band is added HERE, once; a top missing from the
/// table does not grow. 14 the title; 36 the rule, 44/46 the lead or the user row; 66/76/82 the second band (66 the
/// words' first row, under the title and the lead); 112/118 the third; 150 the button; 186 the hint; 212 the message;
/// 238 the power row; 192 and 236 the words screen's warning and Continue (under its six word rows); 300 the card.
const BANDS: [(usize, usize); 16] = [
    (14, 0), (36, 1), (44, 1), (46, 1), (66, 2), (76, 2), (82, 2), (112, 3), (118, 3), (150, 4), (186, 5), (212, 6),
    (238, 7), (192, 8), (236, 9), (H0, 9),
];
const _: () = {
    // every top maps to exactly one count
    let mut i = 0;
    while i < BANDS.len() {
        let mut j = i + 1;
        while j < BANDS.len() {
            assert!(BANDS[i].0 != BANDS[j].0);
            j += 1;
        }
        i += 1;
    }
};

/// The height the open card was laid out at (`h_at`, stored by `open_as` before the row exists).
static CARD_H: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(H0);

/// `y` (a default-size band top) at text metrics `m`: grown once per text band above it ([`BANDS`]).
fn grow_band(m: theme::TextMetrics, y: usize) -> usize {
    let k = BANDS.iter().find(|b| b.0 == y).map_or(0, |b| b.1);
    (0..k).fold(y, |a, _| m.grow(a))
}

/// A band top at the live text size.
fn gy(y: usize) -> usize {
    grow_band(theme::metrics(), y)
}

/// The card's height at text metrics `m`.
fn h_at(m: theme::TextMetrics) -> usize {
    grow_band(m, H0)
}

/// Text clipped at the logical `clip` (a label at the field, a caption at its box).
fn text_to(px: &mut [u32], x: usize, y: usize, s: &[u8], fg: u32, clip: usize) {
    let _ = super::super::metrics::text(px, super::super::metrics::size(W), super::super::metrics::size(H()), clip.min(W), x, y, s, fg, false, FACE);
}

/// `tests textscale`: the card's height at the live metrics and whether every form's bands stack without overlap —
/// the log-in form top to bottom over the footer, the words screen's rows over its warning and Continue — with each
/// box holding the UI line.
#[cfg(feature = "witness")]
pub fn textscale_rows() -> (usize, bool) {
    let m = theme::metrics();
    let lh = CELL();
    let h = h_at(m);
    let foot = h.saturating_sub(super::super::metrics::lcell_h(crate::video::text::Face::Chrome) + 4);
    let r = |c: Ctl| { let (_, y, _, hh) = ctl_rect(c, false); (y, hh) };
    let form = [(gy(14), lh), (gy(36), 1), r(Ctl::User(0)), r(Ctl::NameField), r(Ctl::PwField), r(Ctl::Button), (gy(186), lh), (gy(212), lh), r(Ctl::Power(0)), (foot, 0)];
    let words = [(gy(66) + 5 * m.grow(20), lh), (gy(192), lh), (gy(236), BTN_H()), (h, 0)];
    let stacked = |v: &[(usize, usize)]| v.windows(2).all(|p| p[0].0 + p[0].1 <= p[1].0);
    let boxes = FIELD_H() >= lh + 8 && BTN_H() >= lh && PWR_H() >= lh;
    (h, stacked(&form) && stacked(&words) && boxes)
}

// ── KEYBOOT3 (rmbp-ledger B856) — TAIL-APPENDED: the KDF's own line, and the Pi's unlock on a worker core ──────────────
// FLIGHT 37 §6: the only line after the KDF was `kb_wire`, said by `kb_apply` on the render task AFTER the bind, so a
// wedged bind hid whether the KDF had returned. `kb_kdf_said` speaks on the task that ran `keyboot_unwrap`, right after
// it returns. On the Pi `worker_core()` is `None`, so the unlock's Argon2id ran inline on the render task; `kb_worker`
// gives the unlock (only) a core through INPUTSTALL M5's own carriage (`dispatch_old`, `submit_worker`, `submit_drain`),
// and the Pi render pass drains its outcome each wake (`kb_arm_drain`, main.rs `render_pass`).

/// KEYBOOT3: the core a submit's slow half runs on. x86: `worker_core()` for every job (unchanged). The Pi
/// (`baremetal`), the unlock only: with 3+ APs the AP that is neither render (`online.first()`) nor input
/// (`online.last()`) — `o[1]`; with 1-2 APs core 0 (the BSP, which `run_bsp(0)` schedules); none: inline.
fn kb_worker(job: Job) -> Option<usize> {
    #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
    {
        if !kb_arm_job(job) { // KEYBOOT4 (B864): the unlock AND the create/verify submits (ARMSUBMIT; the audit at `kb_arm_job`)
            return None;
        }
        let o = crate::arch::smp::online_secondaries();
        match o.len() {
            0 => None,
            1 | 2 => Some(0),
            _ => Some(o[1]),
        }
    }
    #[cfg(not(all(target_arch = "aarch64", feature = "baremetal")))]
    {
        let _ = job;
        worker_core()
    }
}

/// KEYBOOT3: the stack of the Pi's `login-submit`. SR10299, off a Pi ELF with the login code (frames.txt): the unlock down to
/// argon2 is 21520 B, the deepest direct road 46096 B (a user row's flush, a USB rescue, a print that composites).
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
const KB_ARM_STACK: usize = 64 * 1024;

/// KEYBOOT3: spawn the Pi's `login-submit` on `kb_worker`'s core (x86 spawned in `dispatch_old` itself).
fn kb_spawn_arm(job: Job) {
    #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
    if let Some(cpu) = kb_worker(job) {
        crate::arch::sched::spawn_stack("login-submit", submit_worker, 0, cpu, KB_ARM_STACK);
    }
    #[cfg(not(all(target_arch = "aarch64", feature = "baremetal")))]
    let _ = job;
}

/// KEYBOOT3: `[keyboot] unlock kdf_ms=<n> -> ok|bad why=` — the KDF has returned (a wrong password reads `mac`).
fn kb_kdf_said(ok: bool, why: &str, kdf_ms: u64) {
    if ok {
        serial_println!("[keyboot] unlock kdf_ms={} -> ok (KEYBOOT3: the key is unwrapped; the bind follows on the render task)", kdf_ms);
    } else {
        serial_println!("[keyboot] unlock kdf_ms={} -> bad why={} (KEYBOOT3: the KDF returned; nothing binds)", kdf_ms, if why == "refused" { "mac" } else { why });
    }
}

/// KEYBOOT3: the Pi render pass's drain, every wake (main.rs `render_pass`): applies a worker's outcome without
/// waiting for a key. One acquire load while no submit is in flight.
pub fn kb_arm_drain() {
    if submit_busy() {
        submit_drain();
    }
}

// ── KEYBOOT4 (rmbp-ledger B864) — TAIL-APPENDED: the worker WAKES the render task; the Pi's create/verify on the worker ─
// KEYBOOT3 put the Pi's unlock on a worker core, but its outcome waited for the render task's next wake: the 250 ms
// status tick on metal, and on QEMU raspi4b (no live timer, so no `status-tick` task) the next KEY. Now the worker
// posts DONE and calls ONE registered hook — the Pi binary registers `gui_send(Event::Timer)` under `status_tick`'s
// own `SCREEN_APP_ACTIVE` gate at the render task's spawn (main.rs, the `register_fb_present_hook` shape) — so the
// render pass's `kb_arm_drain` applies it at once. The hook is copied out of `KB_WAKE` and called with NO lock held;
// it must be IRQ-safe and must never wait on the render task (`gui_send` is: one counter bump and a channel post the
// render task drains). x86 registers none (its pulse drains, X86WAKE owed). The drain says how it ran: `[login] unlock
// drained on=<wake|tick|key>`. ARMSUBMIT: on the Pi `kb_worker` admits the create/verify submits too (`kb_arm_job`).

/// KEYBOOT4: the render-task wake the worker calls after posting its outcome (`None`: nothing registered — x86).
static KB_WAKE: crate::sync::Mutex<Option<fn()>> = crate::sync::Mutex::new(None);
/// KEYBOOT4: the worker's wake was posted for the outcome now in `DONE` (swapped false by the drain's label).
static KB_WOKE: AtomicBool = AtomicBool::new(false);
/// KEYBOOT4: a drain is running ahead of a key (`consume_key` / `consume_char`).
static KB_VIA_KEY: AtomicBool = AtomicBool::new(false);

/// KEYBOOT4: register the render task's wake (the Pi binary, once, at the render task's spawn). IRQ-safe, never
/// waits on the render task.
pub fn kb_wake_hook(f: fn()) {
    *KB_WAKE.lock() = Some(f);
}

/// KEYBOOT4: the worker's half — the outcome is posted; wake the render task (copied out, called with no lock held).
fn kb_wake() {
    let f = *KB_WAKE.lock();
    if let Some(f) = f {
        KB_WOKE.store(true, Ordering::Release);
        f();
    }
}

/// KEYBOOT4: a new submit's dispatch — a released submit's late wake never labels the next drain.
fn kb_woke_clear() {
    KB_WOKE.store(false, Ordering::Release);
}

/// KEYBOOT4: the key paths' drain — `submit_drain`, labelled `on=key`.
fn kb_drain_key() {
    KB_VIA_KEY.store(true, Ordering::Relaxed);
    submit_drain();
    KB_VIA_KEY.store(false, Ordering::Relaxed);
}

/// KEYBOOT4: `[login] unlock drained on=<wake|tick|key>` — once per applied unlock outcome: `key` ahead of a key,
/// `wake` on a pass after the worker's wake was posted, else `tick` (a pulse found it).
fn kb_drained(o: &Outcome) {
    let woke = KB_WOKE.swap(false, Ordering::AcqRel);
    if !matches!(o, Outcome::VolUnlock { .. }) {
        return;
    }
    let on = if KB_VIA_KEY.load(Ordering::Relaxed) { "key" } else if woke { "wake" } else { "tick" };
    serial_println!("[login] unlock drained on={} (KEYBOOT4: the worker's outcome applied on the render task)", on);
}

/// KEYBOOT4 (ARMSUBMIT): the jobs the Pi gives a worker core — the unlock, and the create / verify submits (create-user,
/// the login screen's user, the lock screen's unlock). THE AUDIT: they take `TABLE` and `SESSION_LOCAL` (`sync::Mutex`,
/// BP-cores-20: no raw spin lock outside sync.rs, all in the death walk BP-cores-14), run PBKDF2 / Argon2id with no lock
/// held, and reach the medium only through the masked `with_unafs` (MOUNT) / `card_lock` (CARD) accessors KEYBOOT3's
/// unlock worker already takes on that core; the worker is never the input core (BP-cores-3: `online.last()`), and x86
/// has run this same `compute` on `login-submit` since INPUTSTALL M5 (B375). SetPw and Root stay inline (PISETPW owed).
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn kb_arm_job(job: Job) -> bool {
    matches!(job, Job::VolUnlock { .. } | Job::Create | Job::User | Job::Unlock)
}

// ── TEXTSCALERESEAT (rmbp-ledger B880; BP-video-40) — TAIL-APPENDED: the open card re-seats at a text step ────────────
// The open reserves the leaked surface ONCE for the card's LARGEST height (`cap_h`: `h_at` at the cap metrics, never
// below the live one) and names that capacity as the row's `surf_len`; every later `surf()` is a no-alloc slice of it
// (`leaked_surf` reuses a buffer whose cap holds `n`), so the surface is never re-allocated under the live row. The
// restyle hook (`font_repaint`) re-seats within that capacity through wm's door; past it the card keeps its height.

/// The height the open card's surface was reserved for (logical px; `cap_h` at open).
static CARD_CAP: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(H0);
/// Re-seats the door accepted (the `tests textscale` leg reads deltas).
static RESEATS: AtomicU32 = AtomicU32::new(0);

/// The card's largest height: `h_at` at the cap the restyle published (else the live panel's `cap_now`), never below
/// the live `h_at`.
fn cap_h() -> usize {
    let m = theme::metrics();
    let cap = if m.cap_css > 0 { m.cap_css } else { crate::video::text::textscale::cap_now().max(0) as u32 };
    let top = theme::TextMetrics { line: crate::video::text::textscale::line_at(cap, crate::video::dpi::s2()), cap_css: cap };
    h_at(m).max(h_at(top))
}

/// `open_as`, before the row exists: record the capacity and reserve the surface for it.
fn seat_open() {
    let cap = cap_h();
    CARD_CAP.store(cap, Ordering::Relaxed); CARD_S2.store(crate::video::dpi::s2(), Ordering::Relaxed);
    let _ = super::super::metrics::login_surf(&SURF_AT, super::super::metrics::size(W) * super::super::metrics::size(cap));
}

/// The restyle hook's re-seat: when a row is up and the card's `h_at` moved within its capacity, lay out and paint at
/// the new height, then ask wm for it. `true` = re-seated (painted); `false` = nothing to do or refused (the caller
/// repaints at the kept height).
fn reseat() -> bool {
    let id = WIN.load(Ordering::Relaxed); if id != wm::WIN_NONE && rescaled(id) { return true; }
    let h = h_at(theme::metrics());
    let old = CARD_H.load(Ordering::Relaxed);
    if id == wm::WIN_NONE || h == old || h > CARD_CAP.load(Ordering::Relaxed) {
        return false;
    }
    CARD_H.store(h, Ordering::Relaxed);
    repaint();
    if wm::resize_kernel_row(id, super::super::metrics::size(W), super::super::metrics::size(h)) == Some(true) {
        RESEATS.fetch_add(1, Ordering::Relaxed);
        return true;
    }
    CARD_H.store(old, Ordering::Relaxed);
    false
}

/// `tests textscale`: (re-seats so far, the row's height, the height the live text size wants), source px; `None` when
/// no card row is up.
#[cfg(feature = "witness")]
pub fn reseat_probe() -> Option<(u32, usize, usize)> {
    let id = WIN.load(Ordering::Relaxed);
    if id == wm::WIN_NONE {
        return None;
    }
    let i = wm::info(id)?;
    Some((RESEATS.load(Ordering::Relaxed), i.h, super::super::metrics::size(h_at(theme::metrics()))))
}

// ── TEXTSCALERESEAT2 (rmbp-ledger B886; BP-video-40) — TAIL-APPENDED: the open card re-mints at a dpi step ────────────
// A dpi-scale change since `seat_open` cannot re-seat in place (the row's stride is fixed at create), so `reseat` re-mints
// the row while it is NOT live: close it (drained), re-reserve the capacity at the new scale, create it where it stood
// under the title it opened with. The form (typed fields, LOCKED) is kept: this is not `take_down` + `open_as`. No code
// path changes the scale under an open card today (Settings sits under the modal card; `mode_at_login` runs after it).

/// The scale (`dpi::s2`) the open card's surface was reserved at (`seat_open`).
static CARD_S2: AtomicU32 = AtomicU32::new(0);
/// The title the open card's row was minted with (`open_as`).
static CARD_TITLE: crate::sync::Mutex<&'static [u8]> = crate::sync::Mutex::new(b"Log in");
/// Not-live re-mints a dpi step gave the open card.
static RESCALES: AtomicU32 = AtomicU32::new(0);

/// `reseat`'s first question: did the dpi scale move since `seat_open`? `false` = no (re-seat in place). `true` = the row
/// was re-minted at the new scale.
fn rescaled(id: wm::WinId) -> bool {
    let (a, b) = (CARD_S2.load(Ordering::Relaxed), crate::video::dpi::s2());
    if a == b {
        return false;
    }
    let Some(i) = wm::info(id) else { return false };
    wm::clear_modal_top(id);
    wm::close(id); // the WINID teardown clears `WIN`
    WIN.store(wm::WIN_NONE, Ordering::Relaxed);
    CARD_H.store(h_at(theme::metrics()), Ordering::Relaxed);
    seat_open();
    repaint();
    let (sw, sh, cap) = (super::super::metrics::size(W), super::super::metrics::size(H()), CARD_CAP.load(Ordering::Relaxed));
    let title = *CARD_TITLE.lock();
    let new = wm::create_at_native(OWNER, surf().as_mut_ptr() as usize, sw * super::super::metrics::size(cap) * 4, sw as u32, sh as u32, (sw * 4) as u32, title, i.x, i.y); super::super::metrics::leaked_surf_retire(&SURF_AT, "login"); // RETIREDRAIN (rmbp-ledger B1055) / RETIREDRAINREST (B1060): the close-drain door is inside `metrics::leaked_surf_retire` (metrics.rs file tail); a refused wait leaves the block for the next re-mint
    if new != wm::WIN_NONE {
        WIN.store(new, Ordering::Relaxed);
        wm::set_modal_top(new);
        let _ = wm::present(new);
    } else {
        FORM.lock().windowed = false;
    }
    RESCALES.fetch_add(1, Ordering::Relaxed);
    serial_println!("[textscale] rescale win=login s2={}->{} old={} new={} cap={}", a, b, id, new, cap);
    true
}

// ── LOGINSTALL (rmbp-ledger B1008): the submit line says its own masked span and placement ─────────────────────────
// Flight 38's `masked_max_ms=2940` was read as the login's KDF; the capture put it 31 s later (the `unafslock` fixture's
// fallback read, task 67 on cpu3). So the submit says what it saw: `masked_ms=` = the longest masked UnaFS attempt on ANY
// core between the take before `compute` and the take here (`hidstall::scope_masked_take`, REGISTRYCHUNK B508's scope;
// its other reader, fs/assoc.rs's registry build, runs at the desktop build after the outcome is applied), `on_cpu=` the
// core that ran the slow half, `pump_cpu=` the hid pump's (`hidstall::pump_cpu`, `none` before it starts).
// Wire: `[login] submit kdf_ms= adduser_ms= on= input_blocked_ms= kind= masked_ms=<n> masked_by=<task>@<file>:<line>@c<n>|- on_cpu=<c> pump_cpu=<c|none>`.

/// LOGINSTALL: (masked_ms, masked_by, on_cpu, pump_cpu) right after a submit's `compute`, on the task that ran it
/// (MASKCENSUS B1028: `masked_by` = the holder of the largest scoped span in the same window, `hidstall::scope_masked_by`).
fn submit_place() -> (u64, crate::hidstall::MaskedBy, usize, usize) {
    (crate::hidstall::scope_masked_take(), crate::hidstall::scope_masked_by(), crate::arch::percpu::this_cpu().cpu_index as usize, crate::hidstall::pump_cpu())
}

/// LOGINSTALL: `pump_cpu=` as a core number, `none` while no hid pump has started (`usize::MAX`).
struct PumpCpu(usize);
impl core::fmt::Display for PumpCpu {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.0 == usize::MAX { f.write_str("none") } else { write!(f, "{}", self.0) }
    }
}

// =================================================================================================
// WORDSPOINTER (rmbp-ledger B1094) — THE RECOVERY-WORDS SHEET TAKES A KEY AND KEEPS ITS POINTER. TAIL-APPENDED; the
// call sites above are same-line folds (`consume_key`'s `kb_words_key_gap`, `kb_key`'s Words arm, `kb_words_pending`'s
// `kb_words_up`, `kb_continue`'s windowed wipe and unpin).
//
// Flight 39 boot 1: the sheet withheld every key and the pointer was off the glass, so Continue was found blind after
// three minutes. The pointer was hidden by CURSOR-HIDE (`pal::cursor::visible`, 1.5 s after the last report), not by
// the sheet or the modal; while the sheet is on the glass that idle expiry is suspended (`pal::cursor_pin`) — once a
// pointer has reported, the arrow stays until Continue (no arrow is invented before the first report).
//
// THE KEY: Enter or Space is the Continue press — the SAME `kb_continue` the click runs — only when the sheet has been
// up [`KB_WORDS_DWELL_MS`] AND the key follows [`KB_WORDS_QUIET_MS`] of no key offered to the screen. A held key reaches
// the screen as a typematic stream ~40 ms apart and never a release (a KeyUp is swallowed before the screen), so a held
// Enter from the create-user form never passes: KEYBOOT's "seen, never skipped" stands. Every other key is withheld and
// nothing typed is printed (BP-security-5).
// =================================================================================================

/// WORDSPOINTER: how long the sheet is up before a key may press Continue.
const KB_WORDS_DWELL_MS: u64 = 2000;
/// WORDSPOINTER: the key-quiet gap before a Continue key (a typematic stream is ~40 ms apart).
const KB_WORDS_QUIET_MS: u64 = 600;

/// WORDSPOINTER: when the sheet went up (ms).
static KB_WORDS_AT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// WORDSPOINTER: when the last key was offered to the screen (ms; 0 = never).
static KB_KEY_LAST: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// WORDSPOINTER: the gap before the key being read now (ms; `u64::MAX` = the first key of the boot).
static KB_KEY_GAP: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(u64::MAX);
/// WORDSPOINTER: the held-back line is said once per sheet.
static KB_HELD_SAID: AtomicBool = AtomicBool::new(false);

/// WORDSPOINTER: stamp the gap before this key (`consume_key`, on every key, a busy one too).
fn kb_words_key_gap() {
    let now = crate::arch::ms().max(1);
    let last = KB_KEY_LAST.swap(now, Ordering::Relaxed);
    KB_KEY_GAP.store(if last == 0 { u64::MAX } else { now.saturating_sub(last) }, Ordering::Relaxed);
}

/// WORDSPOINTER: the sheet is up — its clock, the once-per-sheet line, and (on the glass only) the pointer pin.
fn kb_words_up(windowed: bool) {
    KB_WORDS_AT.store(crate::arch::ms(), Ordering::Relaxed);
    KB_HELD_SAID.store(false, Ordering::Relaxed);
    if windowed {
        crate::pal::cursor_pin(true);
    }
}

/// WORDSPOINTER: a key on the sheet (`kb_key`'s Words arm). Enter/Space past the dwell and the quiet gap is Continue;
/// a held-back Enter/Space says why once per sheet; every other key is withheld silently.
fn kb_words_key(c: u8) {
    let key = match c {
        b'\n' | b'\r' => "enter",
        b' ' => "space",
        _ => { #[cfg(all(target_arch = "x86_64", feature = "wc"))] { crate::video::lag::consumed(); } return } // LOGINNODRAW (B1113): a withheld key is consumed and draws nothing — its lag timing ends at the route (lag.rs tail), never a 3 s timeout. LINE-NEUTRAL, code first
    };
    let up_ms = crate::arch::ms().saturating_sub(KB_WORDS_AT.load(Ordering::Relaxed));
    let gap = KB_KEY_GAP.load(Ordering::Relaxed);
    let why = if up_ms < KB_WORDS_DWELL_MS {
        "dwell"
    } else if gap < KB_WORDS_QUIET_MS {
        "repeat"
    } else {
        ""
    };
    if !why.is_empty() {
        if !KB_HELD_SAID.swap(true, Ordering::Relaxed) {
            serial_println!(
                "[login] words key held back why={} (WORDSPOINTER: Enter/Space is Continue only after the sheet has been up {} ms and {} ms after the previous key, so a held key never skips the words)",
                why, KB_WORDS_DWELL_MS, KB_WORDS_QUIET_MS
            );
        }
        #[cfg(all(target_arch = "x86_64", feature = "wc"))] { crate::video::lag::consumed(); } return; // LOGINNODRAW (B1113): a held-back Enter/Space draws nothing either. LINE-NEUTRAL, code first
    }
    PRESS_ANSWERED.fetch_add(1, Ordering::Relaxed);
    serial_println!(
        "[login] press key={} control={} answered={} swallowed={} via=key (WORDSPOINTER: Enter/Space on the recovery-words sheet is its Continue; nothing typed is printed)",
        key,
        ctl_name(Some(Ctl::Kb(1))),
        PRESS_ANSWERED.load(Ordering::Relaxed),
        PRESS_SWALLOWED.load(Ordering::Relaxed)
    );
    kb_continue();
}

/// WORDSPOINTER: `tests keyboot`'s door — the sheet's key path, headless, through [`consume_key`] (the key routes'
/// entry). Runs only on a Closed screen; never a window, never the pin, never words. Returns (held, letter, enter,
/// pin_released): held 1 = ten back-to-back Enters inside the dwell AND an Enter right after another key both left the
/// sheet up (2 = SKIP, the screen is up); letter 1 = `a` past the dwell left it up; enter 1 = an Enter after the quiet
/// gap pressed Continue. The form is put back to Closed whatever happened.
pub fn words_key_leg() -> (u8, u8, u8, bool) {
    {
        let mut f = FORM.lock();
        if f.state != State::Closed {
            return (2, 0, 0, false);
        }
        f.state = State::Words;
        f.windowed = false;
        f.message = "";
    }
    KB.lock().after = 0;
    kb_words_up(false);
    let up = || FORM.lock().state == State::Words;
    let wait = |ms: u64| {
        let t = crate::arch::ms();
        while crate::arch::ms().saturating_sub(t) < ms {
            core::hint::spin_loop();
        }
    };
    for _ in 0..10 {
        let _ = consume_key(b'\n');
    }
    let held_dwell = up();
    wait(KB_WORDS_DWELL_MS + KB_WORDS_QUIET_MS + 100);
    let _ = consume_key(b'a');
    let letter = up();
    let _ = consume_key(b'\n');
    let held_repeat = up();
    wait(KB_WORDS_QUIET_MS + 100);
    let _ = consume_key(b'\n');
    let enter = !up();
    let pin_released = !crate::pal::cursor_pin_held();
    {
        let mut f = FORM.lock();
        if f.state == State::Words {
            f.state = State::Closed;
        }
    }
    ((held_dwell && held_repeat) as u8, letter as u8, enter as u8, pin_released)
}

// CONTINUEREST (rmbp-ledger B1121) — TAIL-APPENDED. SESSION-LINE: the end of every road into a session closes the press's
// line fold (`boot::session_fold_close`) and prints ONE line for the report lines it folded:
// `[session] opened user=<u> ms=<n.n> deferred=<n> from=<route|open>`. `ms` is the routed event's age (`lag::route_age_us`,
// x86 + `wc`: the route so far, `from=route`); with no timed slot (a coalesced press, or no lag) it is the fold's own age
// from its open, said `from=open`, so a coalesced press never passes for a route time. No fold open: nothing printed.
fn session_line() {
    let Some((deferred, open_ms)) = crate::boot::session_fold_close() else { return };
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    let route_us = crate::video::lag::route_age_us();
    #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
    let route_us: Option<u64> = None;
    let (us, from) = match route_us { Some(us) => (us, "route"), None => (open_ms.saturating_mul(1000), "open") };
    let mut nb = [0u8; users::NAME_MAX];
    let who = match users::whoami(&mut nb) {
        Some(n) if n > 0 && nb[..n].iter().all(|&b| (0x21..0x7f).contains(&b)) => core::str::from_utf8(&nb[..n]).unwrap_or("?"),
        Some(_) => "?",
        None => "none",
    };
    serial_println!("[session] opened user={} ms={}.{} deferred={} from={} windowcap={}/{} diet={}", who, us / 1000, (us % 1000) / 100, deferred, from, crate::video::wincap::win_limit(), crate::video::wincap::proc_limit(), session_diet_per_min()); // SESSION-LINE-NUMBERS (B1135): the folded WINDOWCAP limit/procs and the diet rate, from their own statics (file tail)
}

// CONTINUE-CLOSE-DRAIN (rmbp-ledger B1129) — TAIL-APPENDED. The road into a session (`close_into_session`) takes the
// screen down without waiting on a compositor pass: `take_down`'s close is OWED (`wm::close_owed`: the row hidden at once by
// `above_shell`, closed on x86's next device-service pass; any other build closes at once). `OWE_CLOSE` is set only around
// that one `take_down`; every other `take_down` (the lock, the refusals, Log Out, the words sheet) closes as before.
static OWE_CLOSE: AtomicBool = AtomicBool::new(false);

/// CONTINUE-CLOSE-DRAIN: `take_down`'s close — owed on the session road, at once everywhere else.
fn close_or_owe(id: wm::WinId) {
    if OWE_CLOSE.swap(false, Ordering::Relaxed) {
        wm::close_owed(id);
    } else {
        wm::close(id);
    }
}

// SESSION-LINE-NUMBERS (rmbp-ledger B1135) — TAIL-APPENDED. SESSIONLINEFOREIGN (B1130) folded `:: WINDOWCAP:` and
// `[flightring] diet` into `[session] opened`, so their numbers left the wire on a login build; [`session_line`] carries
// them as `windowcap=<limit>/<procs>` (`wincap::win_limit` / `proc_limit`, armed by the ignition's witness before the
// line) and `diet=<per_min>` (this fn: the statics `flightring::diet_line` reads, at the line's own moment).

/// The wire's lines per minute so far: `serial_ring::SUBMITTED` over `arch::ms()` (`flightring::diet_line`'s `per_min=`).
fn session_diet_per_min() -> u64 {
    let lines = crate::serial_ring::SUBMITTED.load(Ordering::Relaxed);
    lines.saturating_mul(60_000) / crate::arch::ms().max(1)
}

// VEIL-REDUCE-BOOT-STORE (rmbp-ledger B1140, BP-video-11) — TAIL-APPENDED. Before any login there is no session store; the
// boot screen's Reduce transparency is the MACHINE copy (`/settings/general`, the no-session store `prefs::machine_mirror`
// keeps equal to the last session's value). [`open_as`] reads it once per no-session opening, ahead of the VEIL raise, through
// the latch's own door (`crystal::login_reduce_load`: the bus GET, the no-session load); with a session open it reads nothing,
// so the lock's re-raise keeps the session's latch. Wire: `[veil] login reduce_transparency=<0|1> a=<n> via=machine moved=<0|1>`.
// A11Y-BOOT-SET (rmbp-ledger B1147): the read is the WHOLE accessibility set through its one load road, `settings::a11y_load("machine")` (which holds the reduce_transparency load), over `prefs::MACHINE_KEYS`' mirror; wire `[veil] login a11y via=machine keys=<n> moved=<n>`. A11Y-BOOT-TEXT (rmbp-ledger B1153): `display.font_size` is mirrored too; the same load fills the tree `text::follow_prefs` reads, so the login form's Ui face restyles before any login; ` text_px=<n>` on the line.
fn veil_reduce_boot() {
    let mut wb = [0u8; crate::prefs::WHO_BUF];
    if crate::prefs::user_name_in(&mut wb).is_some() {
        return;
    }
    let r0 = crate::video::crystal::login_reduce(); let n = crate::video::settings::a11y_load("machine"); let moved = (crate::video::crystal::login_reduce() != r0) as u8; // A11Y-BOOT-SET (rmbp-ledger B1147): the one road latches every consumer, Reduce transparency included
    serial_println!("[veil] login reduce_transparency={} a={} via=machine moved={}", crate::video::crystal::login_reduce() as u8, crate::video::crystal::veil::Look::login().a, moved);
    serial_println!("[veil] login a11y via=machine keys={} moved={} text_px={}", crate::prefs::MACHINE_KEYS.len(), n, crate::prefs::int(crate::prefs::key::FONT_SIZE, 9, 32).unwrap_or(13)); // A11Y-BOOT-SET (rmbp-ledger B1147). A11Y-BOOT-TEXT (rmbp-ledger B1153): text_px = the mirrored display.font_size `text::follow_prefs` restyles to
}

// ── BUSYACCOUNTS (LEDGER SR10241) — TAIL-APPENDED: the accounts-unreadable screen ─────────────────────────────────────
// `fs::users` opens it when the accounts store is THERE and cannot be read (past the busy budget, or a hard error). It
// says so, takes every key and press, and is taken down by `fs::users` the moment a read succeeds (then the real store's
// stage). READSIDE4 (SR10256; Peter 2026-12-14): exactly three controls, Retry, Restart, Shut Down (this file's tail); nothing creates, skips or bypasses accounts.

/// Open the unreadable screen (once; a screen already up stays).
pub fn open_unreadable() {
    let dropped = acct_enter(); ACCT_PAINT_SAID.store(false, Ordering::Relaxed); open_as(State::Unreadable); // READSIDE4: the screen opens with Retry holding the keyboard. READSIDE6 (decision 6): presses queued before this open never press a control
    let (c1, c2) = crate::fs::users::unreadable_cause(); // READSIDEFIX (SR10249): the cause the screen shows, on the wire too
    let act = crate::fs::users::unreadable_text().filter(|t| !t.keeps_trying).map(|t| t.action); // READSIDE3 (SR10256): the action a lasting cause gives, on the wire too
    serial_println!("[login] accounts screen open state=unreadable cause=\"{}{}{}\" action=\"{}{}{}\" controls=retry,restart,shutdown (no form, no desktop; it closes by itself when the store reads) panel_centers={:?} queued_presses_dropped={}", core::str::from_utf8(c1).unwrap_or(""), if c2.is_empty() { "" } else { " " }, core::str::from_utf8(c2).unwrap_or(""), act.map_or("", |a| a.0), if act.map_or(true, |a| a.1.is_empty()) { "" } else { " " }, act.map_or("", |a| a.1), { let c = |i: u8| acct_panel_center(i).unwrap_or((-1, -1)); (c(0), c(1), c(2)) }, dropped);
    repaint();
}

/// Take the unreadable screen down (the store read). A no-op for any other screen.
pub fn close_unreadable(why: &str) {
    if FORM.lock().state != State::Unreadable {
        return;
    }
    take_down();
    FORM.lock().state = State::Closed;
    serial_println!("[login] accounts screen closed ({})", why); // READSIDE6 (decision 2): the close line says why
}

fn unreadable_paint(px: &mut [u32]) {
    // READSIDE3 (SR10256): every line from `wholefile_core::seat::screen_text` (one table, true for the cause shown): the
    // "continues by itself" sentence only for a cause that can end by itself; a lasting cause says what to do instead.
    let t = crate::fs::users::unreadable_text();
    let title: &[u8] = t.map_or(b"Accounts cannot be read", |t| t.title.as_bytes());
    text(px, LX, gy(14), title, theme::text_primary());
    craft_rule(px, LX, gy(36), W - 2 * LX);
    let (c1, c2) = crate::fs::users::unreadable_cause();
    text(px, LX, gy(60), c1, theme::text_primary());
    text(px, LX, gy(84), c2, theme::text_primary());
    match t {
        _ if crate::fs::users::accounts_asking() => text(px, LX, gy(116), "Asking again…".as_bytes(), theme::text_secondary()), // READSIDE6 (decision 2)
        Some(t) if !t.keeps_trying => { text(px, LX, gy(116), t.action.0.as_bytes(), theme::text_secondary());
            text(px, LX, gy(140), t.action.1.as_bytes(), theme::text_secondary());
        }
        _ => {
            text(px, LX, gy(116), b"UnaOS keeps trying and continues by", theme::text_secondary());
            text(px, LX, gy(140), b"itself when it can read them.", theme::text_secondary());
        }
    }
    text(px, LX, gy(198), b"No account is created or changed here.", theme::text_secondary());
    acct_paint(px); // READSIDE4 (SR10256): Retry, Restart, Shut Down
}

// ── READSIDE4 (LEDGER SR10256) — TAIL-APPENDED: the accounts screen's three controls ─────────────────────────────────
// Peter's ruling (2026-12-14): "keep retry and shut down, add restart." The controls and what a press asks are the seat
// machine's (`wholefile_core::seat::CONTROLS`, `Seat::press`); this file paints them and takes the keys and presses.
// Retry asks the seat machine for a pass now; Restart is the kernel's ordinary reboot road (`power::reboot`, the road
// the desktop's Restart takes); Shut Down the ordinary power-off (`power::shutdown`). No confirm: this screen has no
// session to lose; on the Pi Shut Down halts without cutting power (aarch64 compile-only). Keyboard: Retry has it when
// the screen opens; Tab (Shift-Tab arrives as the same Tab byte: una-abi has no distinct code) and Right move on, Left
// moves back (wrapping); Return or Space presses. Pointer: each control's rect (ONE accessor, `acct_rect`, for paint
// and press). Wire: `[login] accounts screen <retry|restart|shutdown> via=<key|click>`.

/// The control holding the keyboard: an index into `seat::CONTROLS`.
static AFOCUS: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// HEADLESS model: the control pressed last (index + 1); said, not done.
static ACCT_PICKED: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// The paint line is said once per opening.
static ACCT_PAINT_SAID: AtomicBool = AtomicBool::new(false);
const ACC_N: u8 = wholefile_core::seat::CONTROLS.len() as u8;
const ACC_W: usize = 112;
const ACC_GAP: usize = 12;

fn acct_label(c: wholefile_core::seat::Control) -> &'static [u8] {
    match c {
        wholefile_core::seat::Control::Retry => b"Retry",
        wholefile_core::seat::Control::Restart => b"Restart",
        wholefile_core::seat::Control::ShutDown => b"Shut Down",
    }
}

fn acct_word(c: wholefile_core::seat::Control) -> &'static str {
    match c {
        wholefile_core::seat::Control::Retry => "retry",
        wholefile_core::seat::Control::Restart => "restart",
        wholefile_core::seat::Control::ShutDown => "shutdown",
    }
}

/// THE rect of control `i` (surface pixels): one row under the text, on the power row's band.
fn acct_rect(i: u8) -> (usize, usize, usize, usize) {
    let n = ACC_N as usize;
    let x0 = (W - (n * ACC_W + (n - 1) * ACC_GAP)) / 2;
    (x0 + i as usize * (ACC_W + ACC_GAP), PWR_Y(), ACC_W, PWR_H())
}

/// The control under a surface point.
fn acct_at(lx: i32, ly: i32) -> Option<u8> {
    (0..ACC_N).find(|i| {
        let (x, y, w, h) = acct_rect(*i);
        lx >= x as i32 && ly >= y as i32 && lx < (x + w) as i32 && ly < (y + h) as i32
    })
}

fn acct_paint(px: &mut [u32]) {
    let k = AFOCUS.load(Ordering::Relaxed);
    for (i, c) in wholefile_core::seat::CONTROLS.iter().enumerate() {
        let (x, y, w, h) = acct_rect(i as u8);
        craft_box(px, x, y, w, h, Craft::Button, k == i as u8); // the kit's button; the keyboard ring is the accent focus ring
        let l = acct_label(*c);
        let tw = super::super::metrics::ladvance(l, false, FACE);
        text_to(px, x + w.saturating_sub(tw) / 2, y + h.saturating_sub(CELL()) / 2, l, if i == 0 && crate::fs::users::accounts_asking() { theme::text_disabled() } else { theme::text_primary() }, x + w); // READSIDE7: Retry is inactive while asking
    }
    if !ACCT_PAINT_SAID.swap(true, Ordering::Relaxed) {
        let r = |i: u8| acct_rect(i);
        serial_println!("[login] accounts screen controls painted n={} retry={:?} restart={:?} shutdown={:?} focus={}", ACC_N, r(0), r(1), r(2), acct_word(wholefile_core::seat::CONTROLS[k as usize % ACC_N as usize]));
    }
}

/// READSIDE5 (round 5, item 6): control `i`'s centre in PANEL pixels — `local_of`'s inverse (the window's origin, the
/// logical layout's physical edge, the window's integer upscale), printed on the painted line so a lane's pointer can
/// press exactly what was painted. `None` with no window (headless).
fn acct_panel_center(i: u8) -> Option<(i32, i32)> {
    let id = WIN.load(Ordering::Relaxed);
    if id == wm::WIN_NONE {
        return None;
    }
    let info = wm::info(id)?;
    let s = info.scale.max(1) as i32;
    let (x, y, w, h) = acct_rect(i);
    let m = |v: usize| super::super::metrics::edge(v) as i32 * s;
    Some((info.x as i32 + m(x + w / 2), info.y as i32 + m(y + h / 2)))
}

/// A press on the accounts screen (screen coordinates): a control's rect presses it; anything else does nothing.
fn acct_press(x: i32, y: i32) {
    if let Some(i) = local_of(x, y).and_then(|(lx, ly)| acct_at(lx, ly)) {
        AFOCUS.store(i, Ordering::Relaxed);
        acct_fire(i, "click");
    }
}

/// A key on the accounts screen.
fn acct_key(c: u8) {
    match c {
        b'\t' | una_abi::KEY_LEFT | una_abi::KEY_RIGHT => {
            let k = AFOCUS.load(Ordering::Relaxed) % ACC_N;
            AFOCUS.store(if c == una_abi::KEY_LEFT { (k + ACC_N - 1) % ACC_N } else { (k + 1) % ACC_N }, Ordering::Relaxed);
            if !HEADLESS.load(Ordering::Relaxed) {
                repaint();
            }
        }
        b'\n' | b'\r' | b' ' => acct_fire(AFOCUS.load(Ordering::Relaxed), "key"),
        _ => {}
    }
}

/// Press control `i` (an index into `seat::CONTROLS`).
fn acct_fire(i: u8, via: &str) {
    let c = wholefile_core::seat::CONTROLS[(i % ACC_N) as usize];
    ACCT_PICKED.store(i + 1, Ordering::Relaxed);
    if HEADLESS.load(Ordering::Relaxed) {
        serial_println!("[login] accounts screen {} via={} (headless: said, not done)", acct_word(c), via);
        return;
    }
    crate::fs::users::seat_press(c, via);
}

/// `tests notice`'s accounts-screen leg (headless; the form is saved and restored): the three rects inside the card,
/// each a press target of its own; a press on each rect presses it; Return presses Retry (focused first), Tab moves to
/// Restart, Return presses it, Tab moves to Shut Down, Return presses it, Left moves back to Restart. Said, not done:
/// nothing is retried, restarted or powered off.
fn acct_ctl_fixture() {
    let was = HEADLESS.swap(true, Ordering::Relaxed);
    let prev = FORM.lock().state;
    FORM.lock().state = State::Unreadable;
    let f0 = AFOCUS.swap(0, Ordering::Relaxed);
    let inside = |i: u8| {
        let (x, y, w, h) = acct_rect(i);
        w > 0 && x + w <= W && y + h <= H() && acct_at((x + w / 2) as i32, (y + h / 2) as i32) == Some(i)
    };
    let press = |i: u8| {
        let (x, y, w, h) = acct_rect(i);
        ACCT_PICKED.store(0, Ordering::Relaxed);
        if let Some(j) = acct_at((x + w / 2) as i32, (y + h / 2) as i32) {
            acct_fire(j, "click");
        }
        ACCT_PICKED.load(Ordering::Relaxed) == i + 1
    };
    let rect = [inside(0) && press(0), inside(1) && press(1), inside(2) && press(2)];
    let apart = acct_at(2, 2).is_none();
    AFOCUS.store(0, Ordering::Relaxed);
    let mut keys = true;
    for want in 1..=3u8 {
        ACCT_PICKED.store(0, Ordering::Relaxed);
        acct_key(b'\r');
        keys &= ACCT_PICKED.load(Ordering::Relaxed) == want;
        acct_key(b'\t');
    }
    keys &= AFOCUS.load(Ordering::Relaxed) == 0; // Tab wrapped from Shut Down to Retry
    acct_key(una_abi::KEY_LEFT);
    keys &= AFOCUS.load(Ordering::Relaxed) == 2; // Left wraps back to Shut Down
    FORM.lock().state = prev;
    AFOCUS.store(f0, Ordering::Relaxed);
    HEADLESS.store(was, Ordering::Relaxed);
    let ok = rect.iter().all(|b| *b) && apart && keys && ACC_N == 3;
    serial_println!(":: ACCTCTL: controls={} retry_rect={} restart_rect={} shutdown_rect={} keys={} -> {} ::", ACC_N, rect[0] as u8, rect[1] as u8, rect[2] as u8, keys as u8, if ok { "PASS" } else { "FAIL" });
}

/// READSIDE6 (SR10256 round 6, decision 2): the seat is asking again (Retry, or a busy answer inside the budget): the
/// accounts screen stays up, its action line says "Asking again…", and the wire says so. A no-op for any other screen.
pub fn asking_again() {
    if FORM.lock().state != State::Unreadable {
        return;
    }
    serial_println!("[login] accounts screen asking again (the screen stays up; action line \"Asking again…\"; Retry inactive)");
    repaint();
}

/// READSIDE7 (review7 condition 3): the accounts screen's ENTRY, only on the step from another screen to it. The presses
/// still queued from before (a primary-button press, a key press) become `Event::None` in their own slots and Retry takes
/// the keyboard. A re-open of a screen already up (back from "Asking again…", a new cause) changes neither: a press the
/// person made on the visible screen is kept, and so is the focus they moved. Returns the presses dropped.
fn acct_enter() -> usize {
    if FORM.lock().state == State::Unreadable {
        return 0;
    }
    let dropped = crate::pal::neuter_queued_presses();
    AFOCUS.store(0, Ordering::Relaxed);
    dropped
}

/// Register `tests acctring` (once). Under tests-at-boot it runs from `users::seat_published`, beside `tests loginwindow`.
pub fn acct_ring_register() {
    static REG: AtomicBool = AtomicBool::new(false);
    if !REG.swap(true, Ordering::AcqRel) {
        crate::tests::register("acctring", acct_ring_fixture);
    }
}

/// `tests acctring` (READSIDE7, review7 condition 4), headless, on the one event ring. Interrupts are off throughout, and
/// entries already queued are set aside and put back (`pal::ring_fixture`).
/// (1) From another screen, push Button(1), Button(0), Key('\r'), KeyUp('\r'), MouseAbsolute and an Action, then run
///     the screen's entry (`acct_enter`, the step `open_unreadable` takes). Two presses are dropped, the ring keeps its
///     length, and the other four are intact in their slots and in order.
/// (2) With the screen up, a Key('\r') pushed after the open and taken off the ring through `consume_key` presses
///     Retry (said, not done).
/// (3) With the screen already up and the focus moved to Shut Down, the same six and a re-entry: nothing is dropped
///     and the focus stays.
fn acct_ring_fixture() {
    use crate::pal::Event as E;
    let was = HEADLESS.swap(true, Ordering::Relaxed);
    let prev = FORM.lock().state;
    let f0 = AFOCUS.load(Ordering::Relaxed);
    let six = [E::Button(1), E::Button(0), E::Key(b'\r'), E::KeyUp(b'\r'), E::MouseAbsolute { x: 5, y: 7 }, E::Action(crate::video::keymap::Action::Screenshot)];
    let kept = [E::None, E::Button(0), E::None, E::KeyUp(b'\r'), E::MouseAbsolute { x: 5, y: 7 }, E::Action(crate::video::keymap::Action::Screenshot)];
    let drain = || {
        let mut got = [E::None; 6];
        let mut n = 0usize;
        while let Some(e) = crate::pal::ring_pop_raw() {
            if n < 6 { got[n] = e; }
            n += 1;
        }
        (got, n)
    };
    let (d1, len1, order1, fired, d2, order2, focus_kept) = crate::pal::ring_fixture(|| {
        FORM.lock().state = State::Closed;
        let pushed1 = six.iter().all(|e| crate::pal::ring_push_raw(*e));
        let d1 = acct_enter();
        FORM.lock().state = State::Unreadable; // what `open_as` sets next
        let len1 = crate::pal::ring_len();
        let (got1, n1) = drain();
        let order1 = pushed1 && n1 == 6 && got1 == kept;
        ACCT_PICKED.store(0, Ordering::Relaxed);
        let fired = crate::pal::ring_push_raw(E::Key(b'\r'))
            && matches!(crate::pal::ring_pop_raw(), Some(E::Key(c)) if consume_key(c))
            && ACCT_PICKED.load(Ordering::Relaxed) == 1;
        AFOCUS.store(2, Ordering::Relaxed); // the person Tabbed to Shut Down on the visible screen
        let pushed2 = six.iter().all(|e| crate::pal::ring_push_raw(*e));
        let d2 = acct_enter();
        let (got2, n2) = drain();
        let order2 = pushed2 && n2 == 6 && got2 == six;
        (d1, len1, order1, fired, d2, order2, AFOCUS.load(Ordering::Relaxed) == 2)
    });
    FORM.lock().state = prev;
    AFOCUS.store(f0, Ordering::Relaxed);
    ACCT_PICKED.store(0, Ordering::Relaxed);
    HEADLESS.store(was, Ordering::Relaxed);
    let ok = d1 == 2 && len1 == 6 && order1 && fired && d2 == 0 && order2 && focus_kept;
    serial_println!(
        ":: ACCTRING: dropped={} len={} rest_in_order={} key_after_open_fires={} already_up_dropped={} already_up_intact={} focus_kept={} -> {} ::",
        d1, len1, order1 as u8, fired as u8, d2, order2 as u8, focus_kept as u8, if ok { "PASS" } else { "FAIL" }
    );
}

// ── UNLOCKBUSY (LEDGER SR10666) — TAIL-APPENDED: the right password is not lost to a disk that is in use. ──────────────
// The unlock's bind runs on the render task, which never waits for a disk (DONGLEBOOT), so another task's read at that
// instant refused it, the unwrapped key was wiped and the form asked for the password again. Now the outcome stays posted
// and each render pulse tries once more, for [`KB_BIND_MS`]; the form goes on showing its progress.

/// How long a bind that meets a busy disk is tried again.
const KB_BIND_MS: u64 = 10_000;
/// The bind's result, from the pulse that got one to [`kb_apply`].
static KB_BOUND: crate::sync::Mutex<Option<(bool, &'static str)>> = crate::sync::Mutex::new(None);
/// When this unlock's first bind was refused, in ms (0 = none was).
static KB_BIND_T0: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// The least time between two tries: a try is a whole keyed mount, and a loop's pass may be much shorter.
const KB_BIND_GAP_MS: u64 = 50;
/// When the last try ended, and how many this unlock had.
static KB_BIND_LAST: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static KB_BIND_N: AtomicU32 = AtomicU32::new(0);

/// One try at the unlock's bind. `false`: the disk was busy, `d` is posted again.
fn kb_bind_try(d: &Done) -> bool {
    let t0 = KB_BIND_T0.load(Ordering::Relaxed);
    if t0 != 0 && (crate::arch::ms() as u64).saturating_sub(KB_BIND_LAST.load(Ordering::Relaxed)) < KB_BIND_GAP_MS {
        *DONE.lock() = Some(*d);
        kb_tick();
        return false;
    }
    if t0 == 0 {
        KB_BIND_N.store(0, Ordering::Relaxed);
    }
    let r = kb_bind();
    let now = (crate::arch::ms() as u64).max(1);
    KB_BIND_LAST.store(now, Ordering::Relaxed);
    let n = KB_BIND_N.fetch_add(1, Ordering::Relaxed) + 1;
    if r == (false, "busy") && (t0 == 0 || now.saturating_sub(t0) < KB_BIND_MS) {
        if t0 == 0 {
            KB_BIND_T0.store(now, Ordering::Relaxed);
            serial_println!("[login] unlock bind met a busy disk -> tried again for up to {} ms (UNLOCKBUSY SR10666)", KB_BIND_MS);
        }
        *DONE.lock() = Some(*d);
        kb_tick();
        return false;
    }
    if t0 != 0 {
        serial_println!("[login] unlock bind after a busy disk ok={} waited_ms={} tries={}", r.0 as u8, now.saturating_sub(t0), n);
    }
    kb_held_verdict(r.0, if t0 != 0 { now.saturating_sub(t0) } else { 0 }, n);
    KB_BIND_T0.store(0, Ordering::Relaxed);
    *KB_BOUND.lock() = Some(r);
    true
}

/// SR10695: the same road where no core is free for the slow half (the Orin, a machine with one core): the unlock ran in
/// the loop itself, and its outcome is posted for the loop's next passes. `true`: posted.
fn kb_inline_busy(d: &mut Done, t0: u64) -> bool {
    if !matches!(d.out, Outcome::VolUnlock { ok: true, .. }) || BUSY.swap(true, Ordering::AcqRel) {
        return false;
    }
    BUSY_T0_MS.store(t0, Ordering::Relaxed);
    d.n = NUMBER.fetch_add(1, Ordering::Relaxed).wrapping_add(1).max(1);
    OPENS.store(false, Ordering::Release);
    LIVE.store((d.n as u64) << 1, Ordering::Release);
    if !kb_bind_try(d) {
        return true;
    }
    LIVE.store(0, Ordering::Release);
    BUSY.store(false, Ordering::Release);
    false
}

/// The pass of a loop that has no render pulse of its own: an unlock waiting for its disk is tried again.
pub fn kb_inline_drain() {
    if submit_busy() && kb_worker(Job::VolUnlock { words: false }).is_none() && crate::arch::sched::current_name() != Some("usb-pump") {
        submit_drain();
    }
}

/// `UNAOS_TWOBOOT_UNLOCKBUSY=<ms>` (scripts/twoboot.sh; `witness` builds, and QEMU's own machine only): the disk's port lock
/// is held for that long from just before the first unlock's outcome is posted, so the bind meets a disk in use.
#[cfg(all(target_arch = "x86_64", feature = "ahci", feature = "witness"))]
const KB_HELD: Option<&str> = option_env!("UNAOS_TWOBOOT_UNLOCKBUSY");
#[cfg(not(all(target_arch = "x86_64", feature = "ahci", feature = "witness")))]
const KB_HELD: Option<&str> = None;

fn kb_held_ms() -> Option<u64> {
    let ms = KB_HELD?.parse().ok()?;
    (crate::hw::platform() == crate::hw::Platform::Qemu).then_some(ms)
}

/// Run `post`, with the port held around it and after it where the witness asks (once a boot).
fn kb_port_held<R>(unlocked: bool, post: impl FnOnce() -> R) -> R {
    #[cfg(all(target_arch = "x86_64", feature = "ahci", feature = "witness"))]
    if let Some(ms) = kb_held_ms().filter(|_| unlocked) {
        static ONCE: AtomicBool = AtomicBool::new(false);
        if !ONCE.swap(true, Ordering::AcqRel) {
            serial_println!("[login] the disk's port is held for {} ms (witness)", ms);
            return crate::drivers::ahci::dongle::held_for(ms, post);
        }
    }
    let _ = unlocked;
    post()
}

/// The witness's one line: the first unlock's bind met the held port, was tried again, and opened the root with no second password.
fn kb_held_verdict(ok: bool, waited: u64, tries: u32) {
    static ONCE: AtomicBool = AtomicBool::new(false);
    if let Some(ms) = kb_held_ms().filter(|_| !ONCE.swap(true, Ordering::AcqRel)) {
        let pass = ok && tries > 1 && waited + 500 >= ms && waited < KB_BIND_MS;
        serial_println!(":: UNLOCKBUSY: held_ms={} tries={} waited_ms={} ok={} -> {} ::", ms, tries, waited, ok as u8, if pass { "PASS" } else { "FAIL" });
    }
}
