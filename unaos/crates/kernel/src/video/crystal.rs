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

//! CRYSTAL MENU — the SHARD menu, UnaOS's first live menu, hung off the brand crystal.
//!
//! # What this is, and how it differs from the menu PROTOCOL
//!
//! The design ledger at the foot of [`super::menubar`] specifies a renderer-agnostic menu PROTOCOL:
//! apps publish a menu tree as bandy messages, picks come back principal-stamped, and no renderer is
//! privileged. That is a later, larger arc. **This module is not that.** It is the SYSTEM menu — the
//! one macOS hangs off its apple and UnaOS hangs off its crystal — and it is KERNEL-OWNED end to end:
//! no app publishes it, no principal but the kernel authors it, and the items act on the machine, not
//! on a focused program. Because the publisher and the actor are both the kernel, this menu needs
//! none of the protocol's registry, wire encoding, or cross-principal pick delivery. It follows the
//! protocol's *shape* only where it fits: a fixed TREE of items addressed by identity, a PICK that
//! fires a named action, and a witness that makes every item falsifiable.
//!
//! # The items — Peter's naming, LOCKED (2026-08-11)
//!
//! The machine is a **SHARD**; the bus carries **Shard Messages**. The menu reads:
//!
//! | # | item              | action                                                          |
//! |---|-------------------|-----------------------------------------------------------------|
//! | 0 | About This Shard  | prints the Shard identity + version to the log (REAL)           |
//! | 1 | — (separator)     | —                                                               |
//! | 2 | Sleep             | honest STUB — prints `unimplemented: Sleep` (no ACPI S3 path)    |
//! | 3 | Restart           | aarch64 non-Pi: REAL — PSCI `SYSTEM_RESET` ([`crate::power::crystal_restart`]). x86/Pi: honest STUB |
//! | 4 | Shut Down         | x86: REAL — ACPI S5 ([`crate::arch::acpi_power::poweroff`]). aarch64 non-Pi: REAL — PSCI `SYSTEM_OFF`. Pi: honest STUB |
//!
//! A34 (Peter, render7 2026-09-06: *"crystal restart/shut down not working"*) — **the RENDER and the
//! HIT-TEST cross to aarch64 whole, and so now do the ACTIONS, wherever a monitor answers PSCI.** On
//! the ORIN, ATF/BL31 at EL3 services `SYSTEM_RESET` / `SYSTEM_OFF` on the same SMC conduit
//! `smp_virt`'s `CPU_ON` proves every boot, so both verbs are REAL there. The **Pi 4** keeps its
//! honest stubs: bare-metal at EL2 with nothing behind the `smc`, its real wiring is the BCM2711
//! watchdog/`PM_RSTS` block, a driver arc. See [`fire`] for the full ledger.
//!
//! **A stub is not a no-op and not a fake success.** Sleep (and Restart where it is one) RENDER as
//! pickable items — an item that could not be shown pickable would be unfalsifiable — and the pick
//! prints one honest line naming the verb and that it is unimplemented. Peter sees on glass/serial
//! that the item is a stub, not that the menu is broken. `action=` on the pick line is arch-TRUE.
//!
//! # Destructive-action discipline
//!
//! Shut Down and Restart end or interrupt the session. Per the safety model a destructive action must
//! be either confirmed or clearly deliberate; **a menu pick IS deliberate** — the operator opened the
//! menu, moved to the item, and pressed it — so no second "really?" affordance is added this arc. What
//! is guaranteed instead is that the destructive path fires on a PICK and on nothing else: opening the
//! menu, hovering (there is no hover this arc), or dismissing never reaches [`fire`]. And the one
//! action that halts the machine — Shut Down — is fired by exactly one caller, the live press in
//! [`press_at`]; the fixture proves Shut Down's ROUTING (that a press on its row resolves to
//! [`Verb::ShutDown`]) through the pure resolver [`item_at`] and NEVER drives a press at its
//! coordinates, so no gate can power the machine off. See [`selftest`].
//!
//! # How it composites — a transient SURFACE, not a strip tenant
//!
//! The dropdown is painted through [`super::strip::paint`] and erased through [`super::strip::erase_rect`]
//! — the same front-buffer row-run discipline every non-compositor painter uses — from [`compose`],
//! which [`super::strip::compose_all`] calls at the composite tail beside the dock and the bar. It is
//! deliberately **not** a `strip::TENANTS` entry: a registered strip consumes a PERMANENT occlusion
//! slot, and this surface is modal and momentary, not standing furniture.
//!
//! # MENU-OCC — a first-class occluder while open, without a tenancy
//!
//! Being transient does NOT mean unprotected. While the menu is open it is topmost by construction —
//! [`super::wm::composite_once`] paints [`compose`] at the pass TAIL, after every window — so a window
//! whose blit crosses the dropdown must WITHHOLD its columns or it overwrites the menu mid-frame (the
//! Boot C defect, "menubar menu gets overwritten"). Two clip paths carry the menu, on opposite sides
//! of the compositor:
//!
//! * **The DESKTOP present** ([`super::screen::present_background`]) subtracts [`open_rect`] directly,
//!   so the shell's whole-panel `clear_screen` cannot flush the menu.
//! * **The WINDOW blit** ([`super::wm::occ_clip`]) now pushes [`open_rect`] into every window's clip,
//!   through a DEDICATED transient occluder slot (`wm::MENU_OCC_MAX`) rather than a strip tenancy — so
//!   no permanent slot is spent and `wm::FURNITURE_MAX == strip::STRIP_MAX` stays true, while a window
//!   moved or dragged under the open menu is clipped against it.
//!
//! On DISMISS, [`repaint_vacated`] gives the erased rect the `damage_intersecting` + full-present
//! treatment [`super::wm::reclaim`] gives a vacated window box, so the windows that had been withholding
//! those rows repaint them cleanly instead of leaving a `DESKTOP_BG` hole.
//!
//! # It is only reachable when the bar is enabled
//!
//! The crystal is part of the menu bar, which is DEFAULT OFF ([`super::menubar`]). With the bar off
//! there is no crystal to click and [`press_at`] returns `false` for every point. Disabling the bar
//! while the menu is open tears the menu down — [`super::menubar::set_enabled`] calls [`dismiss`] — so
//! the surface never outlives the mark it hangs from.

use super::{menubar, strip, wm};
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};

// ---------------------------------------------------------------------------
// The menu model — the SHARD tree
// ---------------------------------------------------------------------------

/// A menu verb: what a pick DOES. Kernel-authored, so this is a closed set, not a wire tag.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    /// About This Shard — prints the Shard identity + version. REAL.
    About,
    /// Sleep — ACPI S3 suspend. STUB: no S3 path exists; the pick prints `unimplemented`.
    Sleep,
    /// Restart — a warm reboot. REAL where PSCI answers (aarch64 non-Pi); an honest STUB elsewhere.
    Restart,
    /// Shut Down — ACPI S5 (x86) or PSCI SYSTEM_OFF (aarch64 non-Pi). The one action that halts the box.
    ShutDown, #[cfg(feature = "login")] #[doc = "Log Out (LOGIN M4, R21 + R51) — tear the session down and put the login screen back. REAL: `login::reopen_after_logout` is the action."] LogOut, #[cfg(feature = "login")] #[doc = "Lock (SCREENLOCK) — the login screen over the live session; nothing is swept. REAL: `login::lock`."] Lock, #[cfg(feature = "login")] #[doc = "Settings (SETTINGS, R75) — open the settings window. REAL on the desktop gates."] Settings, #[doc = "Force Quit... (APPMENU2, B393) — Activity on the process list, posted to the shell. REAL on the desktop gates."] ForceQuit, // LOGIN M4 — the crystal is where Log Out lives (R21: menus belong in the MENU BAR). ⚠ LINE-NEUTRAL append; an inline `#[doc]` because a `///` must PRECEDE its item and a new line would move every panic::Location below it.
}

impl Verb {
    /// The verb's name for the witness line.
    const fn name(self) -> &'static str {
        match self {
            Verb::About => "About",
            Verb::Sleep => "Sleep",
            Verb::Restart => "Restart",
            Verb::ShutDown => "ShutDown", #[cfg(feature = "login")] Verb::LogOut => "LogOut", #[cfg(feature = "login")] Verb::Lock => "Lock", #[cfg(feature = "login")] Verb::Settings => "Settings", Verb::ForceQuit => "ForceQuit", // LOGIN M4. ⚠ LINE-NEUTRAL append.
        }
    }

    /// `true` when the verb is BACKED by a real action, `false` when it is an honest stub. On the
    /// witness so a capture reads `action=real` or `action=stub` beside the pick.
    const fn real(self) -> bool {
        #[cfg(not(feature = "login"))] { return matches!(self, Verb::About) || matches!(self, Verb::ForceQuit) || (matches!(self, Verb::Restart) && cfg!(not(all(target_arch = "aarch64", feature = "pi")))) || (matches!(self, Verb::ShutDown) && !cfg!(all(target_arch = "aarch64", feature = "pi"))); } #[cfg(feature = "login")] { matches!(self, Verb::About) || matches!(self, Verb::LogOut) || matches!(self, Verb::Lock) || matches!(self, Verb::ForceQuit) || (matches!(self, Verb::Settings) && cfg!(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))) || (matches!(self, Verb::Restart) && cfg!(not(all(target_arch = "aarch64", feature = "pi")))) || (matches!(self, Verb::ShutDown) && !cfg!(all(target_arch = "aarch64", feature = "pi"))) } // LOGIN M4 — Log Out is REAL wherever the knob is on (the screen it returns to is built by the DESKTOP gate, but the teardown runs headless too), and A34's rule is why this is not left at `stub`: a verb announcing `real` and doing nothing spends the operator's trust, and so does the reverse. The knob-off arm is the original expression VERBATIM, early-returned so no line moves. ⚠ LINE-NEUTRAL fold. // A34: arch-TRUE, not arch-blind — the flat `About | ShutDown` printed `action=real` for a Shut Down that only printed a line (render7). Restart is real wherever PSCI answers; Shut Down everywhere except the Pi.
    }

    /// The verb's stable ordinal for the witness (`u8`), independent of its row index.
    const fn ord(self) -> u8 {
        match self {
            Verb::About => 0,
            Verb::Sleep => 1,
            Verb::Restart => 2,
            Verb::ShutDown => 3, #[cfg(feature = "login")] Verb::LogOut => 4, #[cfg(feature = "login")] Verb::Lock => 5, #[cfg(feature = "login")] Verb::Settings => 6, Verb::ForceQuit => 7, // LOGIN M4. ⚠ LINE-NEUTRAL append.
        }
    }
}

/// One row of the menu: an item with a label and verb, or a separator (`verb == None`).
struct Row {
    label: &'static str,
    verb: Option<Verb>,
}

/// **The SHARD tree.** Order is Peter's, LOCKED: About first, a separator, then the power verbs.
#[cfg(not(feature = "login"))] const ROWS: [Row; 6] = [
    Row { label: "About This Shard", verb: Some(Verb::About) },
    Row { label: "", verb: None },
    Row { label: "Sleep", verb: Some(Verb::Sleep) },
    Row { label: "Restart", verb: Some(Verb::Restart) },
    Row { label: "Shut Down", verb: Some(Verb::ShutDown) }, Row { label: "Force Quit...", verb: Some(Verb::ForceQuit) }, // APPMENU2 M6 — Force Quit on EVERY image (the seat)
]; #[cfg(feature = "login")] const ROWS: [Row; 11] = [ Row { label: "About This Shard", verb: Some(Verb::About) }, Row { label: "", verb: None }, Row { label: "Sleep", verb: Some(Verb::Sleep) }, Row { label: "Restart", verb: Some(Verb::Restart) }, Row { label: "Shut Down", verb: Some(Verb::ShutDown) }, Row { label: "", verb: None }, Row { label: "Log Out", verb: Some(Verb::LogOut) }, Row { label: "Lock Screen", verb: Some(Verb::Lock) }, Row { label: "", verb: None }, Row { label: "Settings", verb: Some(Verb::Settings) }, Row { label: "Force Quit...", verb: Some(Verb::ForceQuit) }, ]; // LOGIN M4 — the whole knob-on tree on ONE line beside the knob-off one, because a `const ROWS` cannot be extended in place and a SECOND ARRAY ON ITS OWN LINES WOULD MOVE EVERY panic::Location BELOW IT (LEDGER P7). Peter's LOCKED order is kept and only appended to: About, separator, the power verbs, then a separator and Log Out — the Mac shard menu's own shape. Every derived metric (`MENU_W`, `MENU_H`, `row_top`, `row_at`) walks `ROWS` in a const loop, so the menu grows by itself; `selftest` leg 3 walks it too, so the new row is resolved on every witness boot with no fixture change. ⚠ LINE-NEUTRAL fold.

// ---------------------------------------------------------------------------
// Metrics — all derived, none guessed
// ---------------------------------------------------------------------------

/// The glyph advance and cell height the menu draws text in — [`wm::TITLE_CELL_W`] /
/// [`wm::TITLE_CELL_H`], the same face metrics the bar caption and the dock tiles resolve to, so a
/// face change moves all of them together. FONT (GR27): the shared anti-aliased face's cell is not
/// square, so the two axes are named separately (the old square `CELL` and its `SCALE` are retired
/// with the 1-bit bitmap they described).
#[allow(non_snake_case)] #[inline] fn CELL_W() -> usize { wm::TITLE_CELL_W() }
#[allow(non_snake_case)] #[inline] fn CELL_H() -> usize { wm::TITLE_CELL_H() }

/// FONT-METRIC — the atlas those metrics come from, named once so the layout constants and the
/// glyph call can never disagree about which face the menu is drawing.
const FACE: super::text::Face = super::text::Face::Chrome;

/// An item row's height, px: the glyph cell plus 8 px of clearance split top and bottom, so the
/// glyph sits with 4 px of air above and below. DERIVED from the cell, so when FONT-METRIC moved
/// the chrome face from 16 to 20 px the row moved from 24 to 28 with it and the air stayed 4 —
/// which is the whole point of writing it as an expression. Bounded, not pinned, below.
#[allow(non_snake_case)] #[inline] fn ITEM_H() -> usize { CELL_H() + crate::ui::px(8) }

/// A separator row's height, px — a thin band carrying one keyline, centred. MENUSCRAFT (B642): 5 above, the
/// hairline, 5 below (DESIGN-LANGUAGE §3.7; was 7).
#[allow(non_snake_case)] #[inline] fn SEP_H() -> usize { crate::ui::px(11) }

/// The menu's 1 px keyline border, all four sides — the same [`theme::FRAME_LINE`] the window frame
/// and the bar keyline use.
const BORDER: usize = 1;

/// The horizontal inset of item text from the menu's inner edge — one [`strip::PAD`], the kit's gap.
#[allow(non_snake_case)] #[inline] fn PADX() -> usize { strip::PAD() }

/// MENUSCRAFT (B642): the container's vertical padding above the first row and below the last (§3.7 "padding 5").
#[allow(non_snake_case)] #[inline] fn PADY() -> usize { crate::ui::px(5) }

/// The longest item label in glyphs, walked at compile time so the menu width is a function of the
/// tree rather than a magic number that a relabelled item could silently overflow.
const fn max_label_glyphs() -> usize {
    let mut m = 0;
    let mut i = 0;
    while i < ROWS.len() {
        let l = ROWS[i].label.len();
        if ROWS[i].verb.is_some() && l > m {
            m = l;
        }
        i += 1;
    }
    if m < super::powerui::ARMED_LABEL_MAX { super::powerui::ARMED_LABEL_MAX } else { m } // POWERMENU: the armed "Click again to shut down" label must fit
}

/// The menu's total height, walked at compile time from the row heights plus the two borders.
fn menu_height() -> usize {
    let mut h = 2 * BORDER + 2 * PADY(); // MENUSCRAFT: the container's padding
    let mut i = 0;
    while i < ROWS.len() {
        h += if ROWS[i].verb.is_some() { ITEM_H() } else { SEP_H() };
        i += 1;
    }
    h
}

/// The menu's width, px: both borders, both insets, and the widest label.
#[allow(non_snake_case)] #[inline] fn MENU_W() -> usize { (2 * BORDER + 2 * PADX() + max_label_glyphs() * CELL_W()).max(sheet::MIN_W()) } // MENUSCRAFT: §3.7's min-width

/// The menu's height, px.
#[allow(non_snake_case)] #[inline] fn MENU_H() -> usize { menu_height() }

/// How many pickable ITEMS the tree carries (separators excluded) — for the witness `items=` term.
const fn item_count() -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < ROWS.len() {
        if ROWS[i].verb.is_some() {
            n += 1;
        }
        i += 1;
    }
    n
}
const ITEM_COUNT: usize = item_count();

// ── THE DROPDOWN PRIMITIVE, RE-EXPORTED ──────────────────────────────────────────────────────────
//
// WINMENU (R21) — a window's menus are drawn by [`super::winmenu`] as a SECOND dropdown, and Peter's
// ruling is that it must be the SAME dropdown: *"menus belong in the menu bar"* is one surface with
// one look, not two that resemble each other. So the row metrics leave this module by name rather
// than being restated over there. A second copy of "how tall is a menu row" is two things that can
// drift, and they drift SILENTLY — the only symptom is a pick landing one row off the item the
// operator pressed.
//
// Deliberately NOT re-exported: `ROWS`, `menu_rect`, `item_at`, `OPEN`. Those are the SHARD menu's
// own model and its own modal state; sharing them would make the two surfaces one surface with two
// names, which is the opposite of what a second publisher needs.

/// WINMENU — the dropdown's keyline border, px. See the block above.
pub const DROP_BORDER: usize = BORDER;
/// WINMENU — an item row's height, px.
#[allow(non_snake_case)] #[inline] pub fn DROP_ITEM_H() -> usize { ITEM_H() }
/// MENUSCRAFT (B642) — the container's vertical padding, px.
#[allow(non_snake_case)] #[inline] pub fn DROP_PADY() -> usize { PADY() }
/// WINMENU — a separator band's height, px.
#[allow(non_snake_case)] #[inline] pub fn DROP_SEP_H() -> usize { SEP_H() }
/// WINMENU — the horizontal inset of item text from the inner edge, px.
#[allow(non_snake_case)] #[inline] pub fn DROP_PADX() -> usize { PADX() }
/// WINMENU — the glyph advance the dropdown draws at.
#[allow(non_snake_case)] #[inline] pub fn DROP_CELL_W() -> usize { CELL_W() }
/// WINMENU — the glyph cell height the dropdown draws at.
#[allow(non_snake_case)] #[inline] pub fn DROP_CELL_H() -> usize { CELL_H() }
/// WINMENU — the atlas the dropdown draws from.
pub const DROP_FACE: super::text::Face = FACE;

/// WINMENU — **is the SHARD menu dropped?**
///
/// Read by [`super::winmenu::press_at`]'s CLOSED arm, which declines every point while this is
/// `true` so the press reaches [`press_at`]'s own dismiss-outside arm. That decline is the whole of
/// the one-dropdown-at-a-time invariant `wm::MENU_OCC_MAX == 1` depends on — see `winmenu`'s header.
/// One relaxed load; nothing else in this module is exposed.
#[inline]
pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

#[allow(dead_code)] pub(crate) fn uimetrics_sanity(ck: &mut super::metrics::Sane) {
    // The row height must clear the glyph it centres, or the label is cut.
    ck.t(ITEM_H() >= CELL_H());
    // FONT-METRIC — was `ITEM_H == 24`, a pin on the 16 px face's arithmetic that a face change is
    // SUPPOSED to move. What actually has to hold is the clearance the row was designed around: 4 px
    // of air above and below the cell, exactly, whatever the cell is.
    ck.t(ITEM_H() == CELL_H() + crate::ui::px(8) && (ITEM_H() - CELL_H()) % 2 == 0);
    // The separator band must hold its keyline with air either side.
    ck.t(SEP_H() >= 3);
    // A menu with no pickable item would be a surface with nothing to pick.
    const _: () = assert!(ITEM_COUNT >= 1);
    // The menu must fit the strip painter's scratch, exactly as any strip must.
    ck.t(MENU_W() <= strip::MAX_STRIP_W);
    // The widest label must be representable — a sanity floor, not a real bound.
    ck.t(max_label_glyphs() >= 1);
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

/// Is the menu open? The whole of the modal state. `false` at boot and after every dismissal.
static OPEN: AtomicBool = AtomicBool::new(false);

/// What the dropdown last put on the panel — one signature, one packed rect. The strip primitive's
/// damage slot, so the menu repaints only when it opens, moves, or closes.
static SLOT: strip::Slot = strip::Slot::new();

/// The cost ledger, on the dock's and bar's precedent: NOT `witness`-gated, because the metal image
/// is built without `witness` and a cost claim absent from it is not a claim.
static LEDGER: strip::Ledger = strip::Ledger::new();

/// Falsifiable counters. `opens`/`dismisses` bracket the modal life; `picks` counts fired actions and
/// `last_verb` (a [`Verb::ord`], or `0xFF` for none) names the last one — so a capture reads the flow
/// without a debugger.
static OPENS: AtomicU64 = AtomicU64::new(0);
static DISMISSES: AtomicU64 = AtomicU64::new(0);
static PICKS: AtomicU64 = AtomicU64::new(0);
static LAST_VERB: AtomicU8 = AtomicU8::new(0xFF);

/// CLICK-BAND — **what the LAST consumed press did.** [`press_at`] answers the router `true`, and a
/// caller that could not say WHAT the menu did with the press could name the band and nothing else —
/// which is exactly the reading gap PA41's "the crystal ignores clicks" round was built on. Written by
/// every consuming arm of [`press_at`], read by [`last_press_outcome`] immediately after the call on
/// the same task; no cross-core reader.
static PRESS_OUTCOME: AtomicU8 = AtomicU8::new(0);
const OUT_OPEN: u8 = 1;
const OUT_PICK: u8 = 2;
const OUT_KEPT: u8 = 3;
const OUT_DISMISS: u8 = 4;
// ARC D M1 — **THE CLICK-HOLD DUPLICATE GUARD IS GONE FROM THIS FILE.** `ACTED_GEN`, `OUT_DUP` and
// the `dup-hold` outcome word existed because the input path could deliver TWO press edges for one
// physical click: `ehci::note_buttons`'s quiet-gap arm manufactured a press out of a drifting hold,
// and the x86 router's stale-latch arm routed it. This menu was the only press target where that was
// visible — every other one is idempotent, while a TOGGLE opened and immediately closed, "1 click to
// activate and 1 to open" (bench, 2026-08-18).
//
// The producer now guarantees one press edge per gesture (motion discriminates a drift from a
// re-landed finger, and a recovered press synthesises its own missing release first), so a second
// edge inside one hold cannot be produced and this guard could never fire again. A guard that cannot
// fire is not protection, it is a claim that the bug is still there — so it comes out with the bug.

/// CLOBBER-REPAIR (PA41) — passes in which a window the compositor painted had intersected the rows
/// the OPEN dropdown last painted. The bar's and the dock's counter, on the same terms; `clob=` on the
/// `[crystal]` ledger line is the falsifier for "the menu survives a window blit crossing it".
static CLOBBERS: AtomicU64 = AtomicU64::new(0);

/// CLICK-BAND — the last consumed press's outcome, as the witness word.
pub fn last_press_outcome() -> &'static str {
    match PRESS_OUTCOME.load(Ordering::Relaxed) {
        OUT_OPEN => "open",
        OUT_PICK => "pick",
        OUT_KEPT => "kept-open",
        OUT_DISMISS => "dismiss",
        _ => "none",
    }
}


// ---------------------------------------------------------------------------
// Geometry — the dropdown rect, and the row layout inside it
// ---------------------------------------------------------------------------

/// **The dropdown's rect on a `pw` x `ph` panel, or `None`.** Its left edge is the PANEL's left edge,
/// `x = 0`; its top is the bar's bottom edge, so the menu hangs directly off the bar with nothing
/// between it and the strip above.
///
/// # The dropdown's `x` is DECOUPLED from the glyph's, and that decoupling IS the fix
///
/// Peter, render9 (2026-09-07): *"the drop down part of the crystal menu is the only fucking thing
/// that ever needed to move. how i never once said to move the fucking crystal yet here it is jammed
/// right up to the edge."* Two numbers, one of which moves:
///
/// * the GLYPH keeps its one [`strip::PAD`] inset (`menubar::crystal_offset`), where it has always
///   been and where the Mac's apple is;
/// * the DROPDOWN goes flush to `0`, which is the gap he named on render7.
///
/// Those two facts are UNSATISFIABLE while the menu is derived from the mark, and every earlier cut
/// derived it: render7's `mx = cx` gave `menu=170x121+12+34` — the mark's inset showing up under it —
/// and `1046f81c` kept the same pass-through and got the menu to 0 only by dragging the GLYPH to 0
/// with it. So the anchor rule changes here rather than the mark moving again: **the menu is
/// panel-left-anchored, not crystal-anchored.** `bb513370`'s right-edge cut is the third rejected
/// state, re-ruled R25.
///
/// The bar is `frame_flush(Top)`, so the bar's left edge IS the panel's and this `0` is both. No
/// clamp is needed on the right: `MENU_W > pw` is refused above, so `0 + MENU_W <= pw` holds by
/// construction.
///
/// `None` when the bar is absent (no bar, no crystal, so nothing to drop from — the query is kept as
/// the guard even though its `x` is no longer read) or the panel is too small to hold the menu below
/// the bar at all: the same decline-rather-than-squeeze rule the strip constructors follow.
fn menu_rect(pw: usize, ph: usize) -> Option<strip::Rect> {
    if super::powerui::panel_open() { return panel_rect(pw, ph); } // POWERMENU M2: the battery panel mode
    // The crystal must EXIST for its menu to drop — but its `x` is deliberately not read. Binding it
    // to `_` rather than deleting the call keeps the "no mark, no menu" precondition, and keeps the
    // decoupling visible at the one place a future reader would be tempted to re-couple it.
    let (_cx, _cy, _cw, _ch) = menubar::crystal_box_abs(pw, ph)?;
    let (_bx, by, _bw, bh) = menubar::strip_rect(pw, ph)?;
    let my = by + bh; // flush under the bar
    if MENU_W() + sheet::BAND() > pw || my + MENU_H() + sheet::BAND() > ph {
        return None; // panel cannot host the menu (and its shadow band, MENUSCRAFT) below the bar
    }
    // PANEL-LEFT-FLUSH: the literal 0 is the whole ruling. It is written here rather than derived
    // from the glyph precisely so that moving the mark can never move the menu again.
    let mx = 0;
    Some((mx, my, MENU_W() + sheet::BAND(), MENU_H() + sheet::BAND())) // MENUSCRAFT: the published rect carries the shadow's band; `sheet::body` is what a press hits
}

/// MENUFIT — **the dropdown's LIVE extent: its rect while the menu is open, `None` while it is not.**
///
/// The one accessor every other writer asks "where is the SHARD menu". The dropdown is a TRANSIENT
/// surface and deliberately not a [`strip::TENANTS`] member (it takes no occlusion slot), so
/// `strip::rects` does not report it and the desktop layer's whole-panel writes — `console::draw`
/// opens every repaint with a `clear_screen` — flushed the shell's background straight over an open
/// menu. `Screen::present_background` now subtracts this rect alongside the strips, which closes it.
///
/// Published from [`menu_rect`], the same function [`compose`] paints from and [`press_at`] hit-tests
/// against, for the reason the SHELLDESK review gave when it recorded this defect: re-deriving the
/// menu's geometry in `screen.rs` is precisely the drift the registry exists to prevent, so the fix
/// is an accessor here, not a second copy there.
///
/// `None` while closed, so a boot that never opens the menu pays one relaxed load per desktop
/// present and computes no geometry at all. It reports the rect from the instant [`open`] flips
/// `OPEN`, which can be one composite before [`compose`] has PAINTED those pixels — the same bounded
/// residual the strips carry, and bounded the same way: the desktop withholds rows the menu is about
/// to own rather than rows it has stopped owning, and `compose` runs on the next composite.
pub fn open_rect(pw: usize, ph: usize) -> Option<strip::Rect> {
    if !OPEN.load(Ordering::Relaxed) {
        return None;
    }
    menu_rect(pw, ph)
}

/// MENU-DRIVE / REVIEW — **does the SHARD menu owe a paint or an erase that only a composite can
/// discharge?** The third term in [`super::wm::composite`]'s "is anything OWED" tests, beside
/// `any_damaged` (a dirty window) and `deferred_owed` (a queued erase box).
///
/// Two relaxed loads, no lock — the same shape and cost as `deferred_owed`, and for the same reason:
/// it runs on the re-run loop and the lost-wakeup gate of every present, on every core.
///
/// ### The gap it closes, and why the in-place retry could not
///
/// [`open`]/[`dismiss`] flip `OPEN` and then call `wm::composite()` themselves, with one verified
/// retry. That retry recovers the case where the FIRST pass declined but the holder released before
/// the second — but if a holder keeps `COMP_GATE` for milliseconds (a `[wc-d] verify` on a witness
/// build holds it over a second), BOTH the pass and its retry decline, `COMP_PENDING` is published,
/// and the holder runs its re-run loop. That loop is the guaranteed painter for a dirty window or a
/// queued erase — but an open menu is NEITHER, so before this term the loop's `if !dmg && !owed`
/// broke and the menu stayed open-in-state, invisible on glass: the exact pre-fix Boot B signature
/// (`crystal_press=open`, no `[crystal]` rollup), reachable by Boot B's own gesture — close the last
/// window (that close is the gate holder), then immediately press the crystal.
///
/// The condition is the paint contract [`compose`] itself acts on, read the other way round:
///  * **OPEN and the slot is EMPTY** — the dropdown is in state but not yet on the panel: a PAINT is
///    owed.
///  * **CLOSED and the slot is NON-EMPTY** — the dropdown was dismissed but its pixels are still on
///    the panel: an ERASE is owed.
/// Either way the next `compose` discharges it; this makes the gate holder run that `compose`.
pub fn paint_owed() -> bool {
    let open = OPEN.load(Ordering::Relaxed);
    let owns_pixels = SLOT.packed() != 0;
    open != owns_pixels
}

/// MENU-DRIVE / REVIEW — count a composite the gate holder ran ONLY because the SHARD menu owed a
/// paint or erase, and name the first one on the wire. The `wcg::erase_wakeup_rescue` precedent: a
/// rescue is the mechanism working (not a FORBID), but it must be shown REACHABLE — a boot with
/// `menu_rescues=0` never exercised the holder-paints-the-menu path, and one with `>0` is a boot
/// where the pre-fix in-place retry would have stranded the menu.
#[cfg(feature = "witness")]
static MENU_RESCUES: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "witness")]
pub fn menu_wakeup_rescue() {
    let n = MENU_RESCUES.fetch_add(1, Ordering::Relaxed) + 1;
    if n == 1 {
        serial_println!("[crystal] rollup scope=wakeup menu_rescues={} -> RESCUED", n);
    }
}
#[cfg(not(feature = "witness"))]
#[inline]
pub fn menu_wakeup_rescue() {}

/// The top of row `idx` as an offset from the menu's top edge, in px — border plus every earlier row.
fn row_top(idx: usize) -> usize {
    let mut y = BORDER + PADY(); // MENUSCRAFT: below the container's padding
    let mut i = 0;
    while i < idx {
        y += if ROWS[i].verb.is_some() { ITEM_H() } else { SEP_H() };
        i += 1;
    }
    y
}

/// Which row, if any, the menu-local vertical offset `ly` falls inside. Borders and out-of-range
/// answer `None`.
fn row_at(ly: usize) -> Option<usize> {
    if ly < BORDER || ly >= MENU_H() - BORDER {
        return None;
    }
    for i in 0..ROWS.len() {
        let top = row_top(i);
        let h = if ROWS[i].verb.is_some() { ITEM_H() } else { SEP_H() };
        if ly >= top && ly < top + h {
            return Some(i);
        }
    }
    None
}

/// **The pure hit resolver: which VERB does panel point `(px, py)` land on, if any.**
///
/// The whole of the routing decision, factored out with NO side effect precisely so the fixture can
/// prove that a press on the Shut Down row resolves to [`Verb::ShutDown`] WITHOUT firing it. A press
/// inside the menu but on a separator, a border, or the inner padding answers `None`; a press outside
/// the menu answers `None`.
fn item_at(r: strip::Rect, px: usize, py: usize) -> Option<Verb> {
    let (mx, my, mw, mh) = sheet::body(r); // MENUSCRAFT: the shadow band is outside the menu
    if px < mx || px >= mx + mw || py < my || py >= my + mh {
        return None;
    }
    let row = row_at(py - my)?;
    ROWS[row].verb
}

/// Does panel point `(px, py)` fall anywhere inside the menu rect (border included)?
fn menu_contains(r: strip::Rect, px: usize, py: usize) -> bool {
    let (mx, my, mw, mh) = sheet::body(r); // MENUSCRAFT: the shadow band is outside the menu
    px >= mx && px < mx + mw && py >= my && py < my + mh
}

// ---------------------------------------------------------------------------
// Open / dismiss / pick
// ---------------------------------------------------------------------------

/// Open the menu. Idempotent: opening an open menu is a no-op that neither re-counts nor repaints.
/// Fixture-direct callers come through here; the live press arm calls [`open_via`] so the witness
/// names WHERE in the press cell the click landed.
fn open(pw: usize, ph: usize) {
    open_via(pw, ph, "fixture-direct");
}

/// [`open`], with the press's provenance on the wire. FITTS-CORNER: the open line's `via=` word says
/// whether the consumed press hit the painted glyph itself (`crystal-glyph`), the widened corner
/// cell around it (`corner-zone` — the new pixels this arc claims, so a capture can tell a flick
/// into the corner from an aimed click), or no press at all (`fixture-direct`).
fn open_via(pw: usize, ph: usize, via: &str) { crate::video::lag::menu_opened(); WALK.reset(); // GLASSLAG M1 (B370) · F39MENUKEYSONE (B1123): the walk starts at page 0, nothing lit (LINE-NEUTRAL)
    if OPEN.swap(true, Ordering::AcqRel) {
        return;
    }
    OPENS.fetch_add(1, Ordering::Relaxed);
    let (mw, mh, mx, my) = menu_rect(pw, ph).map(|(x, y, w, h)| (w, h, x, y)).unwrap_or((0, 0, 0, 0));
    serial_println!(
        ":: SHARD-MENU: crystal_press=open via={} menu={}x{}+{}+{} items={} ::",
        via, mw, mh, mx, my, ITEM_COUNT
    );
    // ─── THE GEOMETRY WITNESS — TWO INDEPENDENT X's, AND THAT IS THE POINT ──────────────────────────
    //
    // Written in the family that OWNS the geometry. Render9 cost a flight because "the menu moved" and
    // "the crystal moved" were read off ONE number, so this line states them apart and names which is
    // which, in terms a reader cannot conflate:
    //
    //   * `menu_x=`  — the DROPDOWN's left edge. Ruled 0 (panel-left-flush). This is the only thing
    //                  that was ever supposed to move.
    //   * `glyph_x=` — the CRYSTAL MARK's left edge. Ruled one `strip::PAD` (12) in from the panel.
    //                  It has never been asked to change and must never read 0.
    //
    // `menu=WxH+X+Y` and `glyph=WxH+X` keep their render7/8 shapes so old captures stay comparable,
    // and `anchor=` states the RULE the rect came from — now `panel-left` rather than
    // `left-flush-under-crystal`, because the menu is no longer derived from the mark at all. The
    // token change is deliberate: a capture that still says `under-crystal` is a stale artifact.
    // `gap_left=` is the dropdown's gap (0) and `glyph_gap_left=` the mark's (12) — the two halves of
    // Peter's complaint as two falsifiable integers.
    let (cbx, _cby, cbw, cbh) = menubar::crystal_box_abs(pw, ph).unwrap_or((0, 0, 0, 0));
    crate::bootlog_println!(
        "[menubar] crystal menu={}x{}+{}+{} anchor=panel-left glyph={}x{}+{} bar_w={} \
         menu_x={} glyph_x={} gap_left={} glyph_gap_left={} ::",
        mw, mh, mx, my, cbw, cbh, cbx, pw, mx, cbx, mx, cbx
    );
    // MENU-DRIVE (x86 trunk 122ed63e, ported; PA41 on the Pi) — **an open menu must DRIVE the pass
    // that paints it.** [`compose`] runs only from `strip::compose_all` at the tail of
    // `wm::composite_once`, and every OTHER state-changing gesture (a close, a drag, a zoom, a
    // minimise, a dock raise) runs a composite itself — this one did not. On the emptied late-boot
    // desktop nothing else composites (the render lane blocks on its channel, the backdrop's timer
    // flush carries no damage, `wm::service_damage` returns with no damaged row), so the operator's
    // presses opened the menu IN STATE while the glass never changed: on x86 that read as
    // `crystal_press=open` with no `[crystal]` rollup for the next 30 s; on the Pi, where the mouse
    // itself drives composites, it read as a menu that appeared only if you kept moving the pointer.
    // Task context only (the click router, `key_escape`, `set_enabled(false)` and the fixtures), so
    // the composite is taken directly.
    super::wm::composite();
    // BELT-AND-BRACES retry, and it is NOT dead weight on aarch64 even though `wm::composite` has no
    // decline path there (it IS `composite_once`): `strip::paint` can still decline the pass on a
    // contended SCRATCH or a surface that is not yet `word4`, and then the slot is untouched and the
    // menu is open with nothing on the glass. [`paint_owed`] is the same test `compose` acts on, so a
    // retry runs iff the first pass did not land. On x86 this also closes the narrow window where the
    // pass was declined into a concurrent `COMP_GATE` holder that has since released.
    if paint_owed() {
        super::wm::composite();
    }
}

/// Dismiss the menu. Idempotent. The next [`compose`] erases whatever rect the dropdown owned — the
/// strip primitive's vacate rule — so dismissal leaves the panel exactly as it was before the open.
/// `reason` names WHY on the witness (`outside` / `pick` / `escape` / `bar-off`) so a capture can tell
/// a cancel from a selection.
fn dismiss(reason: &str) {
    if !OPEN.swap(false, Ordering::AcqRel) {
        return;
    }
    super::powerui::panel_clear(); super::powerui::disarm(); super::statusmenu::closed(); // STATUSTRAY // POWERMENU
    DISMISSES.fetch_add(1, Ordering::Relaxed);
    serial_println!(":: SHARD-MENU: crystal_press=dismiss reason={} ::", reason);
    // MENU-DRIVE — the mirrored half of [`open`]'s rule. The erase ([`compose`]'s closed path, which
    // also hands the vacated rows back to their owners through [`repaint_vacated`]) runs only from a
    // composite, and on a static desktop no other pass is coming — an on-glass dropdown would outlive
    // its Escape. A dismiss of a menu that never painted erases nothing (the slot is clear) and the
    // pass is one bounded walk.
    super::wm::composite();
    if paint_owed() {
        super::wm::composite();
    }
}

/// **Public dismissal**, for [`super::menubar::set_enabled`]: turning the bar off must tear the menu
/// down, or the dropdown would outlive the crystal it hangs from with nothing left to dismiss it.
pub fn dismiss_for_bar_off() {
    dismiss("bar-off");
}

/// **Fire a verb's action.** THE ONE PLACE an action happens, and the only caller of the halting
/// Shut Down path.
///
/// - `About`    — prints the Shard identity + version (REAL).
/// - `Sleep`    — honest STUB: prints `unimplemented: Sleep`, no side effect.
/// - `Restart`  — aarch64 non-Pi: REAL, [`crate::power::crystal_restart`] (PSCI `SYSTEM_RESET`). Else STUB.
/// - `ShutDown` — x86: REAL, [`crate::arch::acpi_power::poweroff`]. aarch64 non-Pi: REAL, PSCI `SYSTEM_OFF`.
///
/// ⛔ The fixture must NEVER drive a verb that ACTS. It drives Shut Down never, and A34 widens the ban
/// to Restart on any board where PSCI answers — leg 4 tests [`Verb::real`], the same predicate the arms
/// below dispatch on, so the ban cannot drift away from the wiring it is protecting against.
///
/// # A34 — why these two verbs were INERT, and what they call now
///
/// render7, 2026-09-06: the wire carried `crystal_pick verb=ShutDown action=real`, and the Orin stayed
/// up another twelve minutes until Peter cut the power. Nothing in the menu was broken — the pick
/// resolved, the dropdown dismissed, `fire` ran. What `fire` ran was a PRINT. Both aarch64 arms held a
/// Pi-era `unimplemented:` line written when the Pi was the only aarch64 desktop, and `#[cfg(target_arch
/// = "aarch64")]` cannot tell a Pi from an Orin. The Orin's chain is ATF/BL31 + OP-TEE: an EL3 monitor
/// servicing PSCI on the same SMC conduit `smp_virt`'s `CPU_ON` proves every boot. The MECHANISM was
/// never missing — [`crate::power`] has carried `SYSTEM_RESET` (0x8400_0009) and `SYSTEM_OFF`
/// (0x8400_0008) since ORIN-REBOOT. The CALL was. So both arms split on `feature = "pi"`, not on arch.
///
/// [`Verb::real`] was the other half and is fixed with it: a flat `About | ShutDown` match printed
/// `action=real` beside a Shut Down that only printed a line. A verb announcing `real` and doing
/// nothing is worse than one announcing `stub` — it spends the operator's trust in the witness — so
/// `real` is computed from the same `cfg` the arms dispatch on. The Pi's lines and image are untouched.
fn fire(verb: Verb) {
    match verb {
        Verb::About => {
            // A minimal, honest About: the Shard identity and the kernel crate version, to the log.
            // A crispy About *panel* (a small centred surface with the crystal mark and these facts)
            // is the natural next step and is DESIGNED at the foot of this file; this arc prints it.
            serial_println!(
                ":: SHARD: about name=UnaOS shard=this version={} ::",
                env!("CARGO_PKG_VERSION")
            );
        }
        Verb::Sleep => {
            serial_println!(":: SHARD: unimplemented: Sleep (no ACPI S3 suspend path) ::");
        }
        Verb::Restart => {
            #[cfg(target_arch = "x86_64")]
            { serial_println!(":: SHARD: restart — the clean reboot path ::"); crate::power::reboot(); } // POWERMENU M1: the FADT/8042 ladder behind the clean prelude
            // A34 — the ACTION, at last: `power::crystal_restart` announces `[crystal] verb=restart ->
            // PSCI SYSTEM_RESET`, hands the board to ATF/BL31, and returns only to name the refusal code.
            #[cfg(all(target_arch = "aarch64", not(feature = "pi")))]
            { crate::power::prelude("reboot"); crate::power::crystal_restart(); }
            #[cfg(all(target_arch = "aarch64", feature = "pi"))]
            serial_println!(":: SHARD: unimplemented: Restart (no PSCI SYSTEM_RESET — Pi 4 bare-metal runs at EL2 with no secure monitor; a BCM2711 watchdog reset is the wiring this needs) ::");
        }
        Verb::ShutDown => {
            // Deliberate and destructive: the operator opened the menu and pressed Shut Down. Say so
            // once, then hand off to the real ACPI S5 soft-off, which either powers the machine off
            // mid-instruction or parks in `hlt` with its own witness. Never returns.
            #[cfg(target_arch = "x86_64")]
            {
                serial_println!(":: SHARD: shut down — entering ACPI S5 soft-off ::");
                crate::power::shutdown(); // POWERMENU M1: flush + close windows + stop HDA, then acpi_power::poweroff
            }
            // A34 — the ACTION. Twelve minutes of an Orin that had been told to shut down (render7)
            // is what this line closes: `power::crystal_shutdown` announces `[crystal] verb=shutdown
            // -> PSCI SYSTEM_OFF` and calls it. The Pi keeps its honest line — there is no EL3 PSCI monitor in the Pi's CURRENT boot chain (spin-table release, no BL31 — a boot-chain consequence, not a BCM2711 property)
            // behind its `smc`, and a verb that cannot act must not park the desktop to look decisive.
            #[cfg(all(target_arch = "aarch64", not(feature = "pi")))]
            { crate::power::prelude("shutdown"); crate::power::crystal_shutdown(); }
            #[cfg(all(target_arch = "aarch64", feature = "pi"))]
            serial_println!(":: SHARD: unimplemented: Shut Down (no PSCI SYSTEM_OFF — Pi 4 bare-metal runs at EL2 with no secure monitor; PM_RSTS/watchdog halt is the wiring this needs) ::");
        } #[cfg(feature = "login")] Verb::LogOut => { serial_println!(":: SHARD: log out — the session closes and the login screen returns ::"); login::reopen_after_logout(); } #[cfg(feature = "login")] Verb::Lock => { serial_println!(":: SHARD: lock — the login screen covers the live session ::"); let _ = login::lock(); } #[cfg(feature = "login")] Verb::Settings => { serial_println!(":: SHARD: settings — the settings window opens ::"); #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] crate::video::settings::request_open(); } Verb::ForceQuit => { serial_println!(":: SHARD: force quit — Activity opens on the process list ::"); super::sysmenu::force_quit("crystal"); } // LOGIN M4 — the ACTION, not a print: `reopen_after_logout` calls `fs::users::logout()` (the session principal is dropped, so every later launch is anonymous and every owned file is refused it) and puts the screen back up, where a second login opens a NEW session. ⚠ LINE-NEUTRAL append.
    }
}

// ---------------------------------------------------------------------------
// The click arm — reached from `wc_click_route_at`, ahead of the dock and window arms
// ---------------------------------------------------------------------------

/// **Route a PRESS at panel `(x, y)` to the crystal menu.** Returns `true` iff the press was CONSUMED
/// by the menu (opened it, dismissed it, or picked an item), in which case the caller drops the
/// matching release, exactly as the dock and close arms do.
///
/// The rule:
///  * **menu OPEN, press on an item** — pick it: fire the action and dismiss. Consumed.
///  * **menu OPEN, press inside on a separator/border/padding** — consumed, menu stays open.
///  * **menu OPEN, press outside** — dismiss (a first click outside a menu closes it). Consumed.
///  * **menu CLOSED, press in the corner cell** — open. Consumed. FITTS-CORNER: the cell is the
///    bar's whole upper-left corner ([`menubar::crystal_corner_abs`]), not just the painted glyph.
///  * **menu CLOSED, press elsewhere** — not ours; `false`, so the dock and window arms get their say.
///
/// Judged before the dock and window arms because an open dropdown is a modal surface composited on
/// top of everything; when closed, the only points it claims lie inside the bar's corner cell, which
/// the bar owns anyway (the bar composites above the windows).
pub fn press_at(x: i32, y: i32) -> bool {
    if x < 0 || y < 0 {
        return false;
    }
    let (px, py) = (x as usize, y as usize);
    let (pw, ph) = {
        let fb = *super::WRITER.lock();
        if !fb.is_ready() {
            return false;
        }
        (fb.width(), fb.height())
    };

    // ARC D M1 — every press that reaches this function is a press. The duplicate guard that used
    // to stand here (a release-generation comparison against the live hold) is gone: the input
    // producer no longer emits two edges for one click. See the section above the constants.
    if OPEN.load(Ordering::Acquire) {
        if let Some(r) = menu_rect(pw, ph) {
            if menu_contains(r, px, py) {
                if super::powerui::panel_open() { let (rx, ry, rw, _) = sheet::body(r); let row = py.saturating_sub(ry + BORDER + PADY()) / ITEM_H(); let _ = super::statusmenu::panel_press(row, px.saturating_sub(rx + BORDER + PADX()), rw.saturating_sub(2 * (BORDER + PADX()))); PRESS_OUTCOME.store(OUT_KEPT, Ordering::Relaxed); return true; } // STATUSTRAY (B426): a press on a status menu's row acts through the owner's seam (slider, mute, the table toggle); the panel stays open // POWERMENU M2: a press inside the battery panel is swallowed
                return match item_at(r, px, py) {
                    Some(verb) if verb.real() && power_ask(verb) => { // DIALOG (B395): Restart / Shut Down / Log Out ASK — the confirm dialog with its 60 s countdown (was POWERMENU M1's click-again arming)
                        PRESS_OUTCOME.store(OUT_PICK, Ordering::Relaxed); PICKS.fetch_add(1, Ordering::Relaxed);
                        dismiss("confirm");
                        true
                    }
                    Some(verb) => {
                        PICKS.fetch_add(1, Ordering::Relaxed);
                        LAST_VERB.store(verb.ord(), Ordering::Relaxed);
                        PRESS_OUTCOME.store(OUT_PICK, Ordering::Relaxed);
                        serial_println!(
                            ":: SHARD-MENU: crystal_pick verb={} action={} ::",
                            verb.name(),
                            if verb.real() { "real" } else { "stub" }
                        );
                        dismiss("pick");
                        fire(verb); // ShutDown does not return; every other verb does
                        true
                    }
                    // Inside the menu but not on an item (separator / border / padding): swallow the
                    // press and keep the menu open, as a real menu does.
                    None => {
                        PRESS_OUTCOME.store(OUT_KEPT, Ordering::Relaxed);
                        true
                    }
                };
            }
        }
        // A press anywhere outside the open menu dismisses it, and the click is spent doing so.
        if let Some(i) = super::statusmenu::item_at(pw, ph, px, py) { if i != super::statusmenu::open_item() { PRESS_OUTCOME.store(OUT_OPEN, Ordering::Relaxed); return super::statusmenu::open(i, pw, ph); } PRESS_OUTCOME.store(OUT_DISMISS, Ordering::Relaxed); dismiss("status-item"); return true; } // STATUSTRAY (B426): a press on ANOTHER status item switches menus (winmenu's sticky rule); on the open one, closes it
        PRESS_OUTCOME.store(OUT_DISMISS, Ordering::Relaxed);
        dismiss("outside");
        return true;
    }

    // Closed: the press cell we own is the bar's whole upper-LEFT corner — FITTS-CORNER
    // ([`menubar::crystal_corner_abs`]): the crystal's full left slot (the glyph with BOTH of its
    // PADs) by the bar's full height, anchored at the bar's origin so panel pixel (0,0) opens the
    // menu with zero aim even though the mark itself starts one PAD in. Every pixel of the cell is
    // bar chrome composited above the windows, so this claims nothing a window's own chrome could
    // own. The DROPDOWN's position is NOT read from the glyph — [`menu_rect`] anchors it at the
    // panel's left edge independently (render9).
    if let Some(i) = super::statusmenu::item_at(pw, ph, px, py) { PRESS_OUTCOME.store(OUT_OPEN, Ordering::Relaxed); return super::statusmenu::open(i, pw, ph); } // STATUSTRAY (B426): every status item (input, network, volume, battery, clock) opens its menu; the battery's is POWERMENU M2's panel, opened by its own path
    if let Some((zx, zy, zw, zh)) = menubar::crystal_corner_abs(pw, ph) {
        if px >= zx && px < zx + zw && py >= zy && py < zy + zh {
            // The witness's `via=` word: on the painted glyph itself, or in the widened cell.
            let on_glyph = menubar::crystal_box_abs(pw, ph)
                .map(|(cx, cy, cw, ch)| px >= cx && px < cx + cw && py >= cy && py < cy + ch)
                .unwrap_or(false);
            PRESS_OUTCOME.store(OUT_OPEN, Ordering::Relaxed);
            open_via(pw, ph, if on_glyph { "crystal-glyph" } else { "corner-zone" });
            return true;
        }
    }
    false
}

/// **The Escape arm**, for `wc_route_event`: a bare `Esc` (0x1b) while the menu is open dismisses it
/// and is consumed. Returns `false` for every other event and for `Esc` when the menu is closed, so
/// Escape reaches an app normally when no menu is up.
///
/// Only the press edge is taken. The matching `KeyUp(0x1b)` — arriving with the menu already closed —
/// flows on untouched: no drain acts on a lone key release, so consuming it would buy nothing and
/// would need a scrap of state to remember the press. The Tab seam swallows its release because it
/// pairs with a focus move; a dismissal has no such pairing.
pub fn key_escape(ev: crate::pal::Event) -> bool {
    const K_ESC: u8 = 0x1b;
    match ev {
        crate::pal::Event::Key(K_ESC) if OPEN.load(Ordering::Acquire) => {
            dismiss("escape");
            true
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// The composite seam — a transient surface through the strip painter
// ---------------------------------------------------------------------------

/// **MENU-OCC dismiss repaint — hand a just-vacated dropdown rect back to its OWNERS.**
///
/// The open menu is an [`wm::occ_clip`] citizen (§`MENU_OCC_MAX`): every window under it WITHHELD the
/// dropdown's rows while it was open, so [`strip::erase_rect`]'s `DESKTOP_BG` does not restore those
/// windows or the desktop content beneath — it stamps a HOLE over them, exactly the "menu-dismiss hole"
/// the SHELLDESK review recorded (a window would show desktop background until it next repainted on its
/// own). [`wm::damage_intersecting`] marks every window overlapping the vacated rect dirty and
/// [`super::screen::request_full_present`] asks the desktop layer to repaint its own rows — the same
/// `damage_intersecting` + full-present pair [`wm::reclaim`] gives a vacated WINDOW box, driven here by
/// the dismissal.
///
/// Runs from [`compose`] at the composite TAIL, where `composite_inner` has already returned and the
/// window-table lock is released, so the damage lock is taken cleanly. The residual is one frame of
/// `DESKTOP_BG` before the owners repaint — the bounded vacate residual the strips already carry, in
/// the safe direction (a hole that fills, never stale menu pixels that linger).
fn repaint_vacated(r: strip::Rect) {
    let (x, y, w, h) = r;
    if w == 0 || h == 0 {
        return;
    }
    wm::damage_intersecting(x, y, w, h);
    super::screen::request_full_present();
}

/// **Paint or erase the dropdown.** Called from [`super::strip::compose_all`] at the composite tail.
///
/// Returns `true` iff it painted or erased (the caller then owes the sprite a `Repaint`, as every
/// strip does). Damage-driven: an open menu whose rect is unchanged repaints nothing; a dismissal
/// erases the owned rect exactly once and clears the slot.
///
/// The disabled/closed path is the first line — one relaxed load and one packed check — so a boot
/// that never opens the menu pays two atomics per composite for its existence and touches no lock, no
/// framebuffer, and no allocation.
pub fn compose() -> bool {
    if !OPEN.load(Ordering::Relaxed) {
        // Closed. Owe the pixels of a menu just dismissed, once — and hand them back to their OWNERS.
        //
        // CRYSTAL-DISMISS (metal boot 8 review) — the ERASE lands before the slot is cleared, not
        // after. `strip::erase_rect` can DECLINE (a contended scratch under storm load, a surface
        // that is not ready), and clearing first turned that decline into a silent loss: the slot
        // read empty, [`paint_owed`] answered "nothing owed", and the dismissed dropdown's pixels
        // stood on the glass with no pass ever coming back for them — the state machine right and
        // the glass wrong, the mirror image of the boot-8 leak. Keeping the slot until the erase
        // has PAINTED keeps the debt visible: `paint_owed` stays true, and the gate holder's re-run
        // loop / the next composite retries the erase.
        if SLOT.packed() != 0 {
            let r = SLOT.rect();
            if !strip::erase_rect(r) {
                return false; // erase declined: still owed, still in the slot — the next pass retries
            }
            SLOT.clear();
            repaint_vacated(r);
            return true;
        }
        return false;
    }

    let t0 = crate::arch::now_cycles();
    let (pw, ph) = {
        // LOCKFIX B1 — WAS `let fb = *super::WRITER.lock();` plus a separate `is_ready` arm; the third of the three `compose` twins (`dock`, `menubar`, here) and identical in every term. The crystal's dropdown is composed from the PRESENT TAIL with interrupts MASKED, and WEDGE-8 forbids a blocking acquire from a context that cannot be preempted. `panel_snapshot` is LOCKFIX's PAINT-path door — it BLOCKS when interrupts are enabled, so nothing about the uncontended path or the fixture path moves — and `.filter(is_ready)` folds the readiness arm into the same `else` so a held panel declines the way an unready surface always has. The menu is not lost by a decline: the slot still holds what it owes and the next composite retries, which is the contract the erase arm thirty lines above states in its own words. No counter, no new print: LAWS §1(e). ⚠ LINE-NEUTRAL: 5 lines out, 5 in.
        let Some(fb) = super::panel_snapshot().filter(|f| f.is_ready()) else {
            LEDGER.pass(crate::arch::now_cycles().saturating_sub(t0));
            return false;
        };
        (fb.width(), fb.height())
    };
    let rect = menu_rect(pw, ph);
    LEDGER.pass(crate::arch::now_cycles().saturating_sub(t0));
    LEDGER.tick(
        "crystal",
        format_args!(
            "state=open opens={} dismisses={} picks={} clob={}",
            OPENS.load(Ordering::Relaxed),
            DISMISSES.load(Ordering::Relaxed),
            PICKS.load(Ordering::Relaxed),
            CLOBBERS.load(Ordering::Relaxed)
        ),
    );

    // The menu cannot be placed on this panel (too small) — erase anything we owed and stand down.
    // CRYSTAL-DISMISS — erase-then-clear, as on the dismissed path above and for the same reason: a
    // declined erase must stay owed, not be silently forgotten with its pixels still on the glass.
    let Some(r) = rect else {
        if SLOT.packed() != 0 {
            let old = SLOT.rect();
            if !strip::erase_rect(old) {
                return false;
            }
            SLOT.clear();
            repaint_vacated(old);
            return true;
        }
        return false;
    };

    // CLOBBER-REPAIR (PA41) — the dropdown's signature is a pure function of its RECT, so a window
    // that painted over the open menu changes nothing this test can see and the menu would stay
    // half-overwritten until it was dismissed. `wm::occ_clip` withholds the menu's columns from a
    // window blit on x86 and is `x86_64`-only, so on the Pi that protection does not exist at all and
    // this is the only thing standing between an open menu and a window's pixels. The dock's WCK5
    // condition, asked the dock's way: one bounded table scan, and only while the menu is OPEN — the
    // closed path returned above without reaching it.
    let mut rows = super::dock::ModelBuf::take(); // WINDOWCAP-2: a warm, growable model buffer
    let (_, clobbered) = wm::dock_scan(&mut rows, SLOT.rect());
    if clobbered {
        CLOBBERS.fetch_add(1, Ordering::Relaxed);
    }
    let hov = sheet_hover(r, pw, ph); // MENUSCRAFT (B642): the hovered row lights its pill, so it is part of what was painted
    let sig = strip::seal(strip::fnv1a_u64(strip::fnv1a_u64(strip::fnv1a_u64(strip::FNV_BASIS, strip::pack_rect(Some(r))), super::powerui::armed_code() as u64 | ((super::powerui::panel_open() as u64) << 8) | (super::statusmenu::generation() << 16)), hov as u64)); // POWERMENU: the armed label / panel mode repaint
    if sig == SLOT.sig() && SLOT.packed() == strip::pack_rect(Some(r)) && !clobbered {
        return false;
    }

    // Vacate the old rect first if the menu moved (a panel resize under an open menu), so the two
    // never race to own an overlapping pixel — the strip primitive's rule.
    let old = SLOT.packed();
    let new = strip::pack_rect(Some(r));
    if old != 0 && old != new {
        strip::erase_rect(strip::unpack_rect(old));
    }

    let t1 = crate::arch::now_cycles();
    let under = sheet::Under::scan(&rows[..]); // MENUSCRAFT: the scene the shadow band blends over
    if !strip::paint("crystal", r, |out, j| {
        sheet::row(out, r, j, &under, true);
        compose_row(out, r, j);
        sheet::seal_row(out);
    }) {
        return false;
    }
    LEDGER.paint(crate::arch::now_cycles().saturating_sub(t1), (r.2 * r.3) as u64);
    SLOT.store(sig, Some(r));
    true
}

/// Compose panel row `j` (0..MENU_H) of the dropdown into `out[0..MENU_W]` as logical colours.
///
/// A field pass — the menu face, the keyline border, and per-row content — then the item labels
/// overlaid by index. The dock's and bar's shape: an overlay keeps the inner loop a handful of
/// integer compares rather than a scan over every label at every pixel.
fn compose_row(out: &mut [u32], r: strip::Rect, j: usize) {
    // MENUSCRAFT (B642) — the field pass (face, keylines) is [`sheet::row`]'s now, painted first into the same
    // row; this overlays the content in BODY coordinates (the body's origin is the rect's, the band is right and
    // below), so every row offset below is the one it always was, plus the container's padding.
    let (_mx, _my, w, h) = sheet::body(r);
    // MENU-UNDER load-bearing palette fact (review, 2026-08-18): no colour this function emits may
    // be pure white 0x00FF_FFFF — that is the sprite's FILL, and `cursor::undraw_locked`'s colour
    // guard is what stops a stale save-under from stamping over a menu that opened mid-pass
    // (the open-direction residual the MENU-UNDER decline cannot see). MENUSCRAFT: every sheet
    // colour goes through `sheet::unfill` and the finished row through `sheet::seal_row`.
    if j < BORDER + PADY() || j + BORDER + PADY() >= h {
        return; // the hairline, the padding, or the shadow band — nothing else on it
    }

    if super::powerui::panel_open() { // POWERMENU M2: one text line per ITEM_H band
        let li = (j - BORDER - PADY()) / ITEM_H();
        let sy = (j - BORDER - PADY()) % ITEM_H();
        { let mut b = [0u8; 4]; let n = super::powerui::panel_line(li, &mut b); if n > 0 && b[0] == super::statusmenu::SLIDER_MARK { super::statusmenu::paint_slider(out, w, BORDER + PADX(), w.saturating_sub(2 * (BORDER + PADX())), sy, ITEM_H(), &b[..n]); return; } } // STATUSTRAY: the volume slider row
        if sy >= (ITEM_H() - CELL_H()) / 2 && sy < (ITEM_H() - CELL_H()) / 2 + CELL_H() {
            let mut buf = [0u8; 48];
            let n = super::powerui::panel_line(li, &mut buf);
            if n > 0 && buf[0] == super::statusmenu::GRID_MARK { super::statusmenu::paint_grid(out, w, BORDER + PADX(), w.saturating_sub(2 * (BORDER + PADX())), sy - (ITEM_H() - CELL_H()) / 2, &buf[1..n]); return; } // STATUSTRAY: the clock's month glance
            super::text::draw_row(out, w, &buf[..n], BORDER + PADX(), sy - (ITEM_H() - CELL_H()) / 2, sheet::text_primary(), false, FACE);
        }
        return;
    }
    let Some(row) = row_at(j) else {
        return;
    };
    let top = row_top(row);

    match ROWS[row].verb {
        // A separator: one `line.subtle` hairline centred in the band, inset `sheet::SEP_INSET` (MENUSCRAFT).
        None => sheet::separator(out, w, j, top + SEP_H() / 2),
        // An item: the accent pill under the pointer (MENUSCRAFT), then its label, vertically centred in the row,
        // at PADX from the inner edge.
        Some(_) => {
            let lit = HOVER.load(Ordering::Relaxed) == row + 1;
            if lit {
                sheet::pill(out, w, j, top, ITEM_H());
            }
            let vpad = (ITEM_H() - CELL_H()) / 2;
            let gtop = top + vpad;
            if j < gtop || j >= gtop + CELL_H() {
                return;
            }
            let sy = j - gtop;
            // FONT (GR27) — the shared anti-aliased face, blended over the row the sheet painted (RAM scratch —
            // the blend's read is cached). Regular weight: menu items are body text, not a caption.
            let label = match ROWS[row].verb { Some(Verb::Restart) => super::powerui::armed_label(1), Some(Verb::ShutDown) => super::powerui::armed_label(2), _ => None }.unwrap_or(ROWS[row].label).as_bytes(); // POWERMENU M1: the armed row re-reads
            super::text::draw_row(out, w, label, BORDER + PADX(), sy, if lit { sheet::on_accent() } else { sheet::text_primary() }, false, FACE);
        }
    }
}

/// The crystal menu's ledger line, on the dock's/bar's terms plus this surface's own tail.
pub fn rollup(scope: &str) {
    LEDGER.rollup(
        "crystal",
        scope,
        format_args!(
            "opens={} dismisses={} picks={} clob={} last_verb={}",
            OPENS.load(Ordering::Relaxed),
            DISMISSES.load(Ordering::Relaxed),
            PICKS.load(Ordering::Relaxed),
            CLOBBERS.load(Ordering::Relaxed),
            LAST_VERB.load(Ordering::Relaxed)
        ),
    );
}

// ---------------------------------------------------------------------------
// Witness
// ---------------------------------------------------------------------------

/// CRYSTAL-MENU fixture — **the SHARD menu opens on the crystal, resolves every item, fires a pick,
/// dismisses three ways, and NEVER powers the machine off.**
///
/// Each leg can FAIL on its own, and the fixture restores the bar and the menu to their prior state
/// before it returns.
///
/// 1. **closed by default** — `OPEN` is observed `false` before the fixture touches it.
/// 2. **a crystal press OPENS** — with the bar enabled, a press at the crystal box centre opens the
///    menu and [`menu_rect`] is placeable. And FITTS-CORNER: a press at panel pixel `(0,0)` — the
///    zero-aim corner flick, a MISS before the corner cell existed — opens it too.
/// 3. **every item resolves to its verb** — [`item_at`] at each item row's centre answers About,
///    Sleep, Restart, Shut Down in tree order. This is the leg that proves Shut Down is REACHABLE as
///    a pick, and it does so WITHOUT firing it — the whole guard.
/// 4. **a SAFE pick fires and dismisses** — a press on the About row increments `picks`, prints the
///    identity, and leaves the menu closed. Sleep and Restart are driven too, so the wire carries
///    their honest `unimplemented` lines. Shut Down is NEVER driven.
/// 5. **click-outside dismisses** — reopened, a press well outside the menu closes it and is consumed.
/// 6. **Escape dismisses** — reopened, [`key_escape`] on `Esc` closes it and is consumed.
///
/// ⛔ **The Shut Down guard is structural, not a comment.** This function calls [`item_at`] at the
/// Shut Down row (a pure resolver) but never [`press_at`] there, and [`fire`] reaches
/// `acpi_power::poweroff` only from the live press. A gate that ran this fixture and lost the serial
/// tail would be the signature of that guard having failed — so the PASS line printing AFTER all legs
/// is itself the proof the machine stayed up.
#[cfg(feature = "witness")]
pub fn selftest() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }

    let (pw, ph) = {
        let fb = *super::WRITER.lock();
        (fb.width(), fb.height())
    };
    let saved_bar = menubar::enabled();

    // Leg 1 — closed by default, observed before any mutation.
    let start_closed = !OPEN.load(Ordering::Acquire);

    // The menu only exists when the bar is present; enable it for the battery.
    menubar::set_enabled(true);
    let cbox = menubar::crystal_box_abs(pw, ph);

    // Leg 2 — a crystal press opens.
    let opened = match cbox {
        Some((cx, cy, cw, ch)) => {
            let hit = press_at((cx + cw / 2) as i32, (cy + ch / 2) as i32);
            hit && OPEN.load(Ordering::Acquire)
        }
        None => false,
    };
    // Leg 2b — FITTS-CORNER: panel pixel (0,0), the zero-aim flick target, opens too. This is the
    // corner principle asserted at its extreme point, not a sample inside the glyph: (0,0) was a MISS
    // before the corner cell existed, and it is also the pixel the 2026-09-06 re-ruling names — the
    // crystal is the Mac menu, so the Mac menu's corner must be live. Dismiss first so the press is
    // judged by the CLOSED arm; the reopened menu is exactly the state leg 3 wants.
    dismiss("corner-leg");
    let corner_ok = press_at(0, 0) && OPEN.load(Ordering::Acquire);

    let mr = menu_rect(pw, ph);
    let placed = mr.is_some();

    // Leg 3 — every item resolves to its verb (Shut Down included, via the PURE resolver only).
    let mut resolve_ok = placed;
    if let Some(r) = mr {
        for row in 0..ROWS.len() {
            if let Some(want) = ROWS[row].verb {
                let cy = r.1 + row_top(row) + ITEM_H() / 2;
                let cx = r.0 + r.2 / 2;
                if item_at(r, cx, cy) != Some(want) {
                    resolve_ok = false;
                }
            }
        }
    }

    // Leg 4 — a SAFE pick fires and dismisses. About, Sleep, then Restart ONLY where A34 left it a stub:
    // where PSCI answers, driving that row would RESET the board mid-fixture (Shut Down's ban, widened).
    let drive_restart = !Verb::Restart.real();
    let picks_before = PICKS.load(Ordering::Relaxed);
    let pick_safe = |verb: Verb| -> bool {
        // Reopen and press the row that carries `verb`.
        open(pw, ph);
        let Some(r) = menu_rect(pw, ph) else { return false };
        let mut ok = false;
        for row in 0..ROWS.len() {
            if ROWS[row].verb == Some(verb) {
                let cy = r.1 + row_top(row) + ITEM_H() / 2;
                let cx = r.0 + r.2 / 2;
                let consumed = press_at(cx as i32, cy as i32);
                ok = consumed && !OPEN.load(Ordering::Acquire);
            }
        }
        ok
    };
    let about_fired = pick_safe(Verb::About);
    let sleep_fired = pick_safe(Verb::Sleep);
    let restart_fired = !drive_restart || pick_safe(Verb::Restart);
    let picks_counted = PICKS.load(Ordering::Relaxed) == picks_before + if drive_restart { 3 } else { 2 };
    let pick_ok = about_fired && sleep_fired && restart_fired && picks_counted;

    // Leg 5 — click-outside dismisses.
    open(pw, ph);
    // A point guaranteed outside the menu: the panel's far bottom-right corner.
    let outside_consumed = press_at((pw - 1) as i32, (ph - 1) as i32);
    let outside_ok = outside_consumed && !OPEN.load(Ordering::Acquire);

    // Leg 6 — Escape dismisses.
    open(pw, ph);
    let esc_consumed = key_escape(crate::pal::Event::Key(0x1b));
    let esc_ok = esc_consumed && !OPEN.load(Ordering::Acquire);

    // Leg 7 — MENU-OCC: the open dropdown is a first-class OCCLUDER. A window whose blit crosses it
    // must have the menu's columns WITHHELD, or the dropdown is overwritten mid-frame (Boot C,
    // operator: "menubar menu gets overwritten"). The occlusion is the present's own arithmetic —
    // [`wm::occ_menu_probe`] delegates to the proven [`wm::occ_bar_probe`], run against a synthetic
    // window that crosses the OPEN menu: the PROTECTED walk withholds the menu's columns (`px_prot>0`)
    // and the FAULT walk (clip empty) collapses to `px_fault==0`, so the leg is falsifiable rather
    // than trusted. Meaningful only on x86 + `wc`, where [`wm::occ_clip`] pushes the menu; off that
    // arch there is no window-blit occlusion path to protect and the leg trivially holds.
    open(pw, ph);
    let menu_occ_ok;
    #[cfg(target_arch = "x86_64")]
    {
        menu_occ_ok = match menu_rect(pw, ph) {
            Some((mx, my, mw, mh)) => {
                // A window box crossing the whole dropdown: its columns, spanning past it top and bottom.
                let win = (mx, my.saturating_sub(20), mw, mh + 40);
                let p = wm::occ_menu_probe((mx, my, mw, mh), win);
                let leg = p.pop_prot > 0 && p.px_prot > 0 && p.px_fault == 0;
                serial_println!(
                    ":: MENU-OCC: menu={}x{}+{}+{} win={}x{}+{}+{} occ={} occ_px={} fault_px={} :: {} ::",
                    mw, mh, mx, my, win.2, win.3, win.0, win.1,
                    p.pop_prot, p.px_prot, p.px_fault,
                    if leg { "PASS" } else { "FAIL" }
                );
                leg
            }
            None => false,
        };
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        menu_occ_ok = true;
    }
    dismiss("menu-occ");

    // Restore: ensure closed, and put the bar back the way we found it.
    dismiss("selftest");
    menubar::set_enabled(saved_bar);

    let (rw, rh, rx, ry) = mr.map(|(x, y, w, h)| (w, h, x, y)).unwrap_or((0, 0, 0, 0));
    let ok = start_closed
        && opened
        && corner_ok
        && placed
        && resolve_ok
        && pick_ok
        && outside_ok
        && esc_ok
        && menu_occ_ok;
    serial_println!(
        ":: CRYSTAL-MENU: menu={}x{}+{}+{} panel={}x{} items={} start_closed={} opened={} \
         corner={} placed={} resolve={} pick={} outside={} escape={} menu_occ={} :: {} ::",
        rw, rh, rx, ry, pw, ph, ITEM_COUNT,
        start_closed, opened, corner_ok, placed, resolve_ok, pick_ok, outside_ok, esc_ok, menu_occ_ok,
        if ok { "PASS" } else { "FAIL" }
    );
    rollup("selftest");
    // WINMENU (R21/MENUBAR2) — the window-menu fixture chains from here, exactly as
    // `dock::selftest` chains `menubar::selftest`: the x86 battery names ONE furniture fixture and
    // the family reaches the rest, so a surface added to `video/` never needs a line in
    // `arch/x86_64/syscall.rs`, which another lane owns. It runs AFTER this one because it needs the
    // SHARD menu closed — `winmenu::press_at`'s closed arm declines every point while the crystal is
    // up, which is the one-dropdown-at-a-time invariant — and this function's restore above has just
    // guaranteed that.
    super::winmenu::selftest();
    // QUARRYDOOR (KEYDOORS F1) — the file manager's KEY DOOR fixture, chained here for the same
    // reason `winmenu::selftest` is: the x86 battery names ONE furniture fixture and the family
    // reaches the rest. Chained from THIS tail rather than from `winmenu::selftest`'s, because that
    // function has three early SKIP returns (no panel, full window table) and a door fixture that
    // silently vanished with them would be a proof that stops existing exactly when the tree gets
    // interesting. It runs LAST because it opens and closes a real `wm` row, and both neighbours
    // above want the desktop quiet.
    #[cfg(all(feature = "quarry", feature = "witness"))]
    super::quarry::door_selftest();
}

/// The longest a person waits for the menu to appear or go before it feels slow.
#[cfg(feature = "witness")]
const PRESS_MS: u64 = 100;

/// Whether the menu's slot is (or becomes, within 250 ms of `t0`) filled or empty, and how long after `t0` that was seen. A press whose pass meets another core's pass
/// folds into it (`compgate`), and the holder's re-run does the paint a moment after the press has returned.
#[cfg(feature = "witness")]
fn slot_becomes(filled: bool, t0: u64) -> (bool, u64) {
    while (SLOT.packed() != 0) != filled {
        let ms = crate::arch::ms().saturating_sub(t0);
        if ms > 250 {
            return (false, ms);
        }
        core::hint::spin_loop();
    }
    (true, crate::arch::ms().saturating_sub(t0))
}

/// SHARD-PRESS fixture (PA41) — **a press on the crystal, through the LIVE furniture router, puts the
/// dropdown ON THE GLASS; the next press takes it off again.**
///
/// # Why this exists, and why [`selftest`] could not answer it
///
/// [`selftest`] calls [`press_at`] DIRECTLY, so it proves the hit-test and the modal state machine and
/// nothing about either seam that matters on metal: not the router arm that reaches the menu, and not
/// the paint. On the Pi, PA41's operator pressed the crystal and saw nothing happen, and the only
/// witness terms available said `crystal_press=open` (the state DID change) beside a `[menubar]` line
/// whose `press=` word was a stale hardcode. Both halves of that gap are closed here:
///
/// 1. **the press is ROUTED** — driven through [`strip::press_route`], the ONE shared furniture router
///    both `arch/aarch64/syscall.rs::wc_click_route` and x86's `wc_click_route_at` call ahead of every
///    window arm. What is not covered is per-arch and named rather than implied: the button-mask edge
///    detection, the press-target latch and the input rings all sit ABOVE this seam.
/// 2. **and the menu is PAINTED** — `SLOT` non-empty, i.e. [`compose`] actually ran and landed pixels.
///    This is the leg that reds without MENU-DRIVE: before [`open`] drove its own composite, the state
///    flipped and the slot stayed empty, because on a quiet desktop no other pass was coming.
/// 3. **a press outside DISMISSES, and the ERASE lands** — the mirrored claim, `SLOT` back to empty.
///    Leg 3 is also what keeps the fixture side-effect-free: while the menu is open the crystal
///    consumes EVERY point, so the press that would otherwise reach the dock or a window is spent on
///    the dismissal. It is skipped entirely if leg 1 did not open, so a declined crystal can never
///    turn this fixture into an unsolicited dock press.
///
/// The bar is restored to whatever state it arrived in and the menu is left closed.
#[cfg(feature = "witness")]
pub fn routed_selftest() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let (pw, ph) = {
        let fb = *super::WRITER.lock();
        (fb.width(), fb.height())
    };
    let saved_bar = menubar::enabled();
    dismiss("routed-selftest"); // idempotent: a menu left open by anything above must not skew leg 1
    menubar::set_enabled(true);

    // Legs 1-2 — the crystal, through the router, and the paint that press owes.
    let (routed, open_word, opened, (painted, paint_ms)) = match menubar::crystal_box_abs(pw, ph) {
        Some((cx, cy, cw, ch)) => {
            let t0 = crate::arch::ms();
            let hit = strip::press_route((cx + cw / 2) as i32, (cy + ch / 2) as i32);
            (hit, last_press_outcome(), OPEN.load(Ordering::Acquire), slot_becomes(true, t0))
        }
        None => (false, "no-crystal", false, (false, 0)),
    };
    let (mw, mh, mx, my) = menu_rect(pw, ph).map(|(x, y, w, h)| (w, h, x, y)).unwrap_or((0, 0, 0, 0));

    // Leg 3 — a press outside the OPEN menu dismisses it, and the erase lands. Only reachable when
    // leg 1 opened; otherwise this point belongs to the dock and the fixture declines to press it.
    let (dismissed_hit, dismiss_word, closed, (erased, erase_ms)) = if opened {
        let t0 = crate::arch::ms();
        let hit = strip::press_route((pw - 1) as i32, (ph - 1) as i32);
        (hit, last_press_outcome(), !OPEN.load(Ordering::Acquire), slot_becomes(false, t0))
    } else {
        (false, "not-open", false, (false, 0))
    };

    dismiss("routed-selftest");
    menubar::set_enabled(saved_bar);

    let ok = routed
        && open_word == "open"
        && opened
        && painted
        && dismissed_hit
        && dismiss_word == "dismiss"
        && closed
        && erased
        && paint_ms <= PRESS_MS
        && erase_ms <= PRESS_MS;
    serial_println!(
        ":: SHARD-PRESS: menu={}x{}+{}+{} panel={}x{} routed={}({}) opened={} painted={} \
         dismissed={}({}) closed={} erased={} paint_ms={} erase_ms={} bound_ms={} :: {} ::",
        mw, mh, mx, my, pw, ph,
        routed, open_word, opened, painted,
        dismissed_hit, dismiss_word, closed, erased, paint_ms, erase_ms, PRESS_MS,
        if ok { "PASS" } else { "FAIL" }
    );
}

// ═════════════════════════════════════════════════════════════════════════════════════════════════
// DESIGNED, NOT BUILT — the rest of the SHARD menu, recorded beside the first cut.
//
// ── A HOVER HIGHLIGHT ────────────────────────────────────────────────────────────────────────────
// This arc's menu fires on the PRESS edge and draws no hovered row: reaching a hover highlight means
// tracking pointer MOTION over the open menu, which is the drag-motion path (`wc_route_tail` ->
// `wc_drag_motion`) — a lane this arc does not touch. The next arc adds a `HOVER: AtomicU8` (the
// highlighted row index, or NONE), folds it into the damage signature so only the two changed rows
// repaint, and paints the hovered ITEM row in `theme::ACCENT` with `theme::BEVEL_LIGHT` ink. The
// press then fires the hovered row rather than the row under the cursor, matching press-drag-release
// menu behaviour.
//
// ── THE ABOUT PANEL ──────────────────────────────────────────────────────────────────────────────
// About prints the identity this arc. The crispy About PANEL is a second transient surface, minted the
// same way this dropdown is (a `strip::paint` rect, its own `Slot`, its own dismiss-on-click), centred
// on the panel: the brand crystal drawn large (reuse `menubar`'s `crystal_facet`), the name "UnaOS",
// the Shard version, and the build. It is a SECOND modal, so it wants the same press-outside/Escape
// dismissal this menu has — which is the argument for factoring open/dismiss/compose into a tiny modal
// surface primitive that both the menu and the About panel are tenants of, rather than copying them.
//
// ── SLEEP AND RESTART, MADE REAL ─────────────────────────────────────────────────────────────────
// Both are honest stubs today because neither op exists. RESTART is the nearer one: a warm reboot via
// the 8042 pulse (`0xFE` -> port `0x64`) or the PCI reset control register (`0xCF9`), each a real,
// small, discoverable action in the `acpi_power` idiom — refuse rather than guess, one witness line,
// fall back to a triple-fault only as a last resort. SLEEP is ACPI S3 (suspend-to-RAM), which needs
// the DSDT `\_S3_` package read the exact way `scan_s5` reads `\_S5_`, plus a resume vector and a
// register save/restore the kernel has no machinery for yet — a genuine subsystem, correctly a stub
// until that machinery exists. When each lands, its `Verb::_::real()` flips to `true` and its `fire`
// arm calls the op; the menu, the routing, and this fixture are unchanged.
// ═════════════════════════════════════════════════════════════════════════════════════════════════

/// LOGIN M3 (`login` knob, RULINGS R51): the login screen — declared from this file's tail under the
/// crystal's own gate (x86 `wc` or aarch64 `desktop_firmware`), so no line of `video/mod.rs` moves;
/// `#[path]` resolves beside this file, so the module is `video/login.rs`. `#[cfg]`-erased knob-off.
#[cfg(feature = "login")]
#[path = "login.rs"]
pub mod login;

/// **LOGIN M4's route under test: the crystal's Log Out ROW.** Handed to [`login::screen_fixture`] as
/// its `logout`, so the fixture's teardown leg is driven by THE MENU, not by a bare call to the
/// teardown function. The row is found in the SHARD tree, resolved through the PURE [`item_at`] at the
/// row's own centre — the same resolver a live press routes by, on a synthetic rect so the fixture
/// needs no panel, no menu bar and no glass (the row's real PLACEMENT is [`selftest`] leg 3, which
/// walks `ROWS` and therefore walks this row on every witness boot) — and only then [`fire`]d. So the
/// wire proves ROW -> VERB -> ACTION. Answers `true` when the session is gone and the screen is back.
#[cfg(all(feature = "login", feature = "loginst"))]
pub fn logout_row_fire() -> bool {
    let mut found: Option<usize> = None;
    for i in 0..ROWS.len() {
        if ROWS[i].verb == Some(Verb::LogOut) {
            found = Some(i);
        }
    }
    let Some(row) = found else {
        serial_println!(":: LOGIN-LOGOUT: no Log Out row in the SHARD tree -> FAIL — ::");
        return false;
    };
    let r: strip::Rect = (0, 0, MENU_W(), MENU_H());
    let resolves = item_at(r, MENU_W() / 2, row_top(row) + ITEM_H() / 2) == Some(Verb::LogOut);
    let real = Verb::LogOut.real();
    let sep_above = row > 0 && ROWS[row - 1].verb.is_none();
    fire(Verb::LogOut);
    let mut nb = [0u8; crate::fs::users::NAME_MAX];
    let session_closed = crate::fs::users::whoami(&mut nb).is_none();
    let screen_up = login::is_open();
    let ok = resolves && real && sep_above && session_closed && screen_up;
    serial_println!(
        ":: LOGIN-LOGOUT: row={}/{} label={} resolves={} action={} sep_above={} session_closed={} screen_up={} -> {} ::",
        row, ROWS.len(), ROWS[row].label, resolves, if real { "real" } else { "stub" }, sep_above, session_closed, screen_up,
        if ok { "PASS" } else { "FAIL —" }
    );
    ok
}


// ── POWERMENU (R75) M2 — the battery panel, a second MODE of this dropdown ─────────────────────
/// The panel's rect: right-flush under the bar (the battery item lives at the bar's right), one text line per ITEM_H.
fn panel_rect(pw: usize, ph: usize) -> Option<strip::Rect> {
    let (_bx, by, _bw, bh) = menubar::strip_rect(pw, ph)?;
    let w = 2 * BORDER + 2 * PADX() + super::powerui::PANEL_GLYPHS * CELL_W() + sheet::BAND(); // MENUSCRAFT: the shadow band
    let h = 2 * BORDER + 2 * PADY() + super::powerui::panel_rows().max(1) * ITEM_H() + sheet::BAND();
    let my = by + bh;
    if w > pw || my + h > ph { return None; }
    let x = super::statusmenu::anchor_x().map(|ax| ax.min(pw - w)).unwrap_or(pw - w); // STATUSTRAY: hang under the pressed item (right-clamped)
    Some((x, my, w, h))
}

/// Open the battery panel (a click on the menubar battery item). A SHARD menu already open is dismissed first.
pub fn open_battery_panel(pw: usize, ph: usize) {
    if OPEN.load(Ordering::Acquire) { dismiss("battery"); }
    let n = super::powerui::panel_fill();
    super::powerui::panel_set();
    serial_println!(":: POWER-UI: battery panel open rows={} ::", n);
    open_via(pw, ph, "battery-item");
}

/// `tests power` leg: a forced reading, the panel opened through the real path, its rows resolved, then closed.
#[cfg(feature = "witness")]
pub fn power_panel_selftest() -> bool {
    let saved = super::status::snapshot_state();
    super::status::inject(Some(super::status::Battery { percent: 7, charging: false, minutes: None, ma: -1200, mv: 11800 }));
    let n = super::powerui::panel_fill();
    let fb = super::panel_snapshot().filter(|f| f.is_ready());
    let mut ok = n >= 5;
    if let Some(fb) = fb {
        let (pw, ph) = (fb.width(), fb.height());
        open_battery_panel(pw, ph);
        let rect = menu_rect(pw, ph);
        let mut row = [0u32; 512];
        let drew = rect.map(|r| { let mut any = false; if r.2 <= row.len() { let jj = BORDER + PADY() + (ITEM_H() - CELL_H()) / 2 + CELL_H() / 2; sheet::row(&mut row, r, jj, &sheet::Under::none(), true); compose_row(&mut row, r, jj); any = row[BORDER + PADX()..sheet::body(r).2 - BORDER].iter().any(|&c| c != sheet::surface_overlay()); } any }).unwrap_or(false);
        ok = ok && OPEN.load(Ordering::Relaxed) && super::powerui::panel_open() && rect.is_some() && drew;
        dismiss("fixture");
        ok = ok && !OPEN.load(Ordering::Relaxed) && !super::powerui::panel_open();
    } else {
        super::powerui::panel_clear(); // no panel on this lane: the text model alone is the leg
    }
    super::status::restore_state(saved);
    ok
}
#[cfg(not(feature = "witness"))]
pub fn power_panel_selftest() -> bool { false }

// ── DIALOG (B395, MACPARITY row 34) — Restart / Shut Down / Log Out ASK first ─────────────────────────────

/// The press arm's guard: a pick of Restart / Shut Down / Log Out opens the confirm dialog (60 s countdown)
/// instead of acting; `true` when the dialog took the pick (the menu then dismisses). Every other verb: `false`.
fn power_ask(verb: Verb) -> bool {
    let kind = match verb { Verb::Restart => 1, Verb::ShutDown => 2, _ if verb.name() == "LogOut" => 3, _ => return false };
    serial_println!(":: SHARD-MENU: crystal_pick verb={} action=confirm ::", verb.name());
    super::dialog::power_confirm(kind);
    true
}

/// The confirm's OK (or its countdown's expiry): the verb fires through [`fire`], the one place an action happens.
pub fn power_fire(kind: u8) {
    if kind != 4 && super::dialog::install_goes_on() {
        return power_confirm_again(kind); // it began after the question was asked
    }
    match kind {
        1 => fire(Verb::Restart),
        2 => fire(Verb::ShutDown),
        #[cfg(feature = "login")]
        3 => fire(Verb::LogOut),
        4 => fire(Verb::Sleep), _ => {} // DIALOG2 (B404): 4 = the login power row's Sleep (instant, no confirm)
    }
}

fn power_confirm_again(kind: u8) {
    let _ = super::dialog::power_confirm_on_screen(kind);
}

/// APPMENU2 (B393) — does the system menu carry a row labelled `label`? The `tests appmenu` probe.
pub fn has_row(label: &str) -> bool {
    ROWS.iter().any(|r| r.label == label)
}
/// FIRSTUSER (B409, R100): the login window's users list — the generic avatar, the lock screen's look, the power-row hook.
/// Beside `login`, under its gate; `#[path]` resolves to `video/loginwindow.rs`.
#[cfg(feature = "login")]
#[path = "loginwindow.rs"]
pub mod loginwindow;

// ── STATUSTRAY (B426) — the status items' menus ride THIS panel mode (statusmenu.rs decides which) ─────────

/// Close whatever is down before a status menu opens (the switch is one press).
pub fn dismiss_for_switch() {
    if OPEN.load(Ordering::Acquire) { dismiss("switch"); }
}

/// Open the panel with the rows `statusmenu` just filled (`via` = `status-<item>` on the SHARD-MENU line).
pub fn open_status_panel(pw: usize, ph: usize, via: &'static str) {
    if OPEN.load(Ordering::Acquire) { dismiss("switch"); }
    super::powerui::panel_set();
    open_via(pw, ph, via);
}

// ═════════════════════════════════════════════════════════════════════════════════════════════════
// MENUSCRAFT (rmbp-ledger B642, DESIGN-LANGUAGE §3.7) — THE DROPDOWNS ON THE KIT
// ═════════════════════════════════════════════════════════════════════════════════════════════════
//
// Every dropdown this file and `winmenu` paint — the SHARD menu, its panel mode (the battery panel and every status
// item's menu, STATUSTRAY) and a window's menus — is one SHEET: a rounded `surface.overlay` body under an `elev.2`
// shadow, a `line.subtle` hairline, the accent item pill under the pointer, inset separators and keycap hints. The
// geometry the routers read is unchanged in kind: the published rect (the strip rect, the MENU-OCC occluder, the
// vacate rect) grows by [`sheet::BAND`] on the right and at the foot to hold the shadow, and every hit test reads
// [`sheet::body`] — the rect minus that band — so a press on the shadow is a press outside the menu.
//
// THE BAND AND THE COMPOSITOR. A strip writes the front buffer and nothing reads it back (VRAM), so the band cannot
// blend over what is really under it. It blends over a SCENE ESTIMATE ([`sheet::Under`]): the windows' boxes from
// the compositor's own table (title band = `chrome_face`, content = `content_fill`, frame band = the wallpaper) and
// the wallpaper elsewhere. The windows under the open menu withhold the whole published rect (MENU-OCC), so the
// estimate is what the glass shows there until the menu goes. Exact pixels under a shadow need the compositor to
// hand an overlay the composed scene beneath it — the window shadow's owed margin (DESKTOPCRAFT.md), the same change.

/// MENUSCRAFT — the SHARD menu's hovered item row + 1 (`0` = none), latched by [`compose`] for [`compose_row`].
static HOVER: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// MENUSCRAFT — the item row under the pointer (+1), latched; folded into the damage signature by [`compose`] so a
/// hover change repaints the sheet. The panel mode (information rows, a slider, a month grid) lights no row.
fn sheet_hover(r: strip::Rect, pw: usize, ph: usize) -> usize {
    let hot = if super::powerui::panel_open() {
        0
    } else {
        let (cx, cy) = crate::pal::cursor::pos(pw as i32, ph as i32);
        let (bx, by, bw, bh) = sheet::body(r);
        let inset = sheet::INSET();
        if cx < 0 || cy < 0 {
            0
        } else {
            let (px, py) = (cx as usize, cy as usize);
            if px >= bx + inset && px + inset < bx + bw && py >= by && py < by + bh {
                row_at(py - by).filter(|&i| ROWS[i].verb.is_some()).map_or(0, |i| i + 1)
            } else {
                0
            }
        }
    };
    let hot = walk_lit(hot); HOVER.store(hot, Ordering::Relaxed); // F39MENUKEYSONE (B1123): the walk's sel is the lit row (LINE-NEUTRAL)
    hot
}

/// MENUSCRAFT — **the sheet every dropdown is painted on** (this file's SHARD menu and panel mode, `winmenu`'s
/// window menus). Paint only, plus the two geometry facts the routers share: [`BAND`] and [`body`].
pub mod sheet {
    use crate::video::draw::{self, Ink, Radii, Rect, Surf};
    use crate::video::{strip, text, theme, wm};

    // ── the palette seam: DESIGN-LANGUAGE §2.3's token names over today's palette API ─────────────────────────────
    // DESIGNAPPLY (B639) re-points these at the OKLCH table; nothing below names a colour any other way.

    /// `surface.overlay` — menus, popovers, toasts (the toast card's own face, so the two overlays agree).
    #[inline]
    pub fn surface_overlay() -> u32 {
        unfill(theme::group_fill())
    }
    /// `line.subtle` — separators and the sheet's hairline (straight ARGB).
    #[inline]
    pub fn line_subtle() -> u32 {
        theme::hairline()
    }
    /// `line.control` — a keycap's outline (straight ARGB).
    #[inline]
    pub fn line_control() -> u32 {
        theme::control_edge()
    }
    /// `text.primary` — an item's label (the bar's own ink: the dropdown is the bar's text hanging below it).
    #[inline]
    pub fn text_primary() -> u32 {
        unfill(theme::text_primary())
    }
    /// `text.secondary` — the shortcut keycaps.
    #[inline]
    pub fn text_secondary() -> u32 {
        unfill(theme::ink_secondary())
    }
    /// `text.disabled` — a disabled item.
    #[inline]
    pub fn text_disabled() -> u32 {
        unfill(theme::text_disabled())
    }
    /// `accent.fill` — the hovered item's pill.
    #[inline]
    pub fn accent_fill() -> u32 {
        unfill(theme::accent())
    }
    /// The label on `accent.fill` (white in the Una look: the Mac idiom §3.7 keeps).
    #[inline]
    pub fn on_accent() -> u32 {
        unfill(theme::ink_on_accent())
    }

    /// MENU-UNDER load-bearing palette fact (crystal `compose_row`'s note, kept): no colour a dropdown emits may be
    /// pure white — that is the cursor sprite's FILL, and `cursor::undraw_locked`'s colour guard is what keeps a
    /// stale save-under off a menu that opened mid-pass. One step off white is invisible and keeps the guard true.
    #[inline]
    fn unfill(c: u32) -> u32 {
        let c = c & 0x00FF_FFFF;
        if c == theme::pure_white() { theme::off_white() } else { c }
    }

    /// The same rule over a finished row (a blend of two near-whites can round to white).
    pub fn seal_row(out: &mut [u32]) {
        for p in out.iter_mut() {
            if *p & 0x00FF_FFFF == theme::pure_white() {
                *p = (*p & 0xFF00_0000) | theme::off_white();
            }
        }
    }

    // ── the lengths (DESIGN-LANGUAGE §3.7, Una column; logical px at the panel's scale) ───────────────────────────

    #[inline]
    fn px(n: usize) -> usize {
        crate::ui::px(n)
    }
    /// `radius.overlay` (10).
    #[allow(non_snake_case)]
    #[inline]
    pub fn RADIUS() -> i32 {
        px(10) as i32
    }
    /// `radius.item` (5 = overlay − inset).
    #[allow(non_snake_case)]
    #[inline]
    pub fn ITEM_RADIUS() -> i32 {
        px(5) as i32
    }
    /// The item pill's inset from the body's sides (5).
    #[allow(non_snake_case)]
    #[inline]
    pub fn INSET() -> usize {
        px(5)
    }
    /// A separator's inset from the body's sides (10).
    #[allow(non_snake_case)]
    #[inline]
    pub fn SEP_INSET() -> usize {
        px(10)
    }
    /// The container's minimum width (180).
    #[allow(non_snake_case)]
    #[inline]
    pub fn MIN_W() -> usize {
        px(180)
    }
    /// `radius.small` (4) — a keycap.
    #[allow(non_snake_case)]
    #[inline]
    fn KEY_RADIUS() -> i32 {
        px(4) as i32
    }
    /// A keycap's horizontal padding and the gap between two keycaps.
    #[allow(non_snake_case)]
    #[inline]
    fn KEY_PAD() -> usize {
        px(4)
    }
    #[allow(non_snake_case)]
    #[inline]
    fn KEY_GAP() -> usize {
        px(3)
    }
    /// **The shadow's band** on the body's right and at its foot (8): the `elev.2` shadow held inside the published
    /// rect, the way DESKTOPCRAFT holds a window's shadow inside its frame band. No band on the left or the top: a
    /// bar-dropped sheet's top meets the bar, the SHARD menu's left meets the panel edge, and the light reads from
    /// the upper left.
    #[allow(non_snake_case)]
    #[inline]
    pub fn BAND() -> usize {
        px(8)
    }
    /// How far the wide shadow falls below the body.
    #[allow(non_snake_case)]
    #[inline]
    fn DROP() -> i32 {
        px(3) as i32
    }

    // ELEV-ONE (rmbp-ledger B1116): `elev.2` (DESIGN-LANGUAGE §2.4) is held once, `theme::ELEV2` / `theme::elev2()`:
    // `0 0 2pt @ 12 %` + `0 8 24pt @ 18 %` (light), `@ 30 %` + `@ 45 %` (dark), as `(tight, wide)` peak opacities of
    // 255; the wide layer's blur is held to the band. This sheet's own copy retired here; five comment lines keep
    // every line below where it was.
    //
    /// `rim.dark` (`#FFFFFF @ 8 %`): the dark sheet's inner rim, so its edge survives a dark wallpaper.
    const RIM_DARK: u32 = 20;

    /// **The body of a published sheet rect** `r` (outer, band included): the rect the routers hit-test against.
    #[inline]
    pub fn body(r: strip::Rect) -> strip::Rect {
        let (x, y, w, h) = r;
        (x, y, w.saturating_sub(BAND()), h.saturating_sub(BAND()))
    }

    // ── the scene under the band ──────────────────────────────────────────────────────────────────────────────

    const UNDER_MAX: usize = 16;

    #[derive(Clone, Copy, Default)]
    struct WinBox {
        z: u32,
        /// The window's outer box (frame band included).
        o: (usize, usize, usize, usize),
        /// Its content box (`x0, y0, x1, y1`); the title band is the `TITLE_H` rows above it.
        c: (usize, usize, usize, usize),
    }

    /// **The scene estimate** under a sheet's band: the visible windows' boxes, lowest z first, and the wallpaper.
    pub struct Under {
        n: usize,
        wins: [WinBox; UNDER_MAX],
        back: Option<wm::desktop::Back<'static>>,
        title_h: usize, own: bool, // MENUBANDONE (B1112): `own` = the owner's true pixels are already in `out` ([`Under::own`])
    }

    impl Under {
        /// No windows, no wallpaper: the flat desktop colour (a fixture's row).
        pub fn none() -> Under {
            Under { n: 0, wins: [WinBox::default(); UNDER_MAX], back: None, title_h: 0, own: false }
        }

        /// From the compositor's table snapshot (`wm::dock_scan`'s rows, the scan `compose` already ran for its
        /// CLOBBER-REPAIR test): every row on the panel, by `wm::info`, z-sorted. The highest `UNDER_MAX` win.
        pub fn scan(rows: &[wm::DockEntry]) -> Under {
            let mut u = Under { n: 0, wins: [WinBox::default(); UNDER_MAX], back: wm::desktop::live_back(), title_h: wm::TITLE_H(), own: false };
            let b = wm::BORDER();
            for e in rows.iter().filter(|e| e.visible) {
                let Some(i) = wm::info(e.id) else { continue };
                let s = i.scale.max(1);
                let (ws, hs) = (i.w * s, i.h * s);
                let wb = WinBox {
                    z: i.z,
                    o: (i.x.saturating_sub(b), i.y.saturating_sub(u.title_h + b), i.x + ws + b, i.y + hs + b),
                    c: (i.x, i.y, i.x + ws, i.y + hs),
                };
                // Insert by z (ascending); full: replace the lowest when this one is higher.
                if u.n == UNDER_MAX {
                    if wb.z <= u.wins[0].z {
                        continue;
                    }
                    u.wins.copy_within(1..UNDER_MAX, 0);
                    u.n -= 1;
                }
                let mut k = u.n;
                while k > 0 && u.wins[k - 1].z > wb.z {
                    u.wins[k] = u.wins[k - 1];
                    k -= 1;
                }
                u.wins[k] = wb;
                u.n += 1;
            }
            u
        }

        /// The estimated scene colour at panel `(x, y)`.
        fn at(&self, x: usize, y: usize) -> u32 {
            for w in self.wins[..self.n].iter().rev() {
                let (ox0, oy0, ox1, oy1) = w.o;
                if x < ox0 || x >= ox1 || y < oy0 || y >= oy1 {
                    continue;
                }
                let (cx0, cy0, cx1, cy1) = w.c;
                if x >= cx0 && x < cx1 {
                    if y >= cy0 && y < cy1 {
                        return theme::surface_content();
                    }
                    if y + self.title_h >= cy0 && y < cy0 {
                        return theme::surface_window();
                    }
                }
                break; // the frame band: the wallpaper under the window's own shadow
            }
            self.back.as_ref().map_or(theme::DESKTOP_BG, |b| b.get(x, y))
        }
    }

    // ── the painters ──────────────────────────────────────────────────────────────────────────────────────────

    /// **Row `j` of the sheet** published at `r` (outer, panel px) into `out[..r.2]`: the scene under the band and
    /// the body's rounded-off corners, the two-layer `elev.2` shadow, the `surface.overlay` body (`square_top`: the
    /// top corners square, for a sheet hanging from the bar), its hairline, and in Dark the inner rim. The content
    /// painters overlay their rows afterwards, in body coordinates (the body's origin IS the rect's).
    pub fn row(out: &mut [u32], r: strip::Rect, j: usize, under: &Under, square_top: bool) {
        let (ox, oy, w, _h) = r;
        if w == 0 || out.len() < w {
            return;
        }
        let (_, _, bw, bh) = body(r);
        if bw == 0 || bh == 0 {
            return;
        }
        let rad = RADIUS().min(bw as i32 / 2).min(bh as i32 / 2).max(0);
        let ru = rad as usize;
        let corner_row = j + ru >= bh || (!square_top && j < ru);
        let out = &mut out[..w];
        for (x, p) in out.iter_mut().enumerate() {
            if (j >= bh || x >= bw || corner_row) && !under.own { // MENUBANDONE (B1112): an owner's own scene is kept
                *p = under.at(ox + x, oy + j);
            }
        }
        let mut s = Surf::new(out, w);
        let b = Rect::new(0, -(j as i32), bw as i32, bh as i32);
        let (tight, wide) = theme::elev2();
        let band = BAND() as i32;
        let drop = DROP().min(band - 1).max(0);
        draw::shadow_rrect(&mut s, b.offset(0, drop), rad, (band - drop).max(1), wide << 24);
        draw::shadow_rrect(&mut s, b, rad, (px(2) as i32).min(band).max(1), tight << 24);
        let radii = if square_top { Radii::new(0, 0, rad, rad) } else { Radii::all(rad) };
        draw::fill_rrect(&mut s, b, radii, surface_overlay());
        draw::stroke_rrect(&mut s, b, radii, 1, Ink::argb(line_subtle()));
        if theme::is_dark() {
            draw::stroke_rrect(&mut s, b.inset(1), radii.shrink(1), 1, Ink::new(theme::pure_white(), RIM_DARK));
        }
    }

    /// The accent item pill of the item whose band starts at body row `top` (`ih` tall), on body row `j`.
    pub fn pill(out: &mut [u32], bw: usize, j: usize, top: usize, ih: usize) {
        if bw == 0 || out.len() < bw || bw <= 2 * INSET() {
            return;
        }
        let mut s = Surf::new(&mut out[..bw], bw);
        let r = Rect::new(INSET() as i32, top as i32 - j as i32, (bw - 2 * INSET()) as i32, ih as i32);
        draw::fill_rrect(&mut s, r, ITEM_RADIUS(), accent_fill());
    }

    /// A separator's hairline on body row `y` (drawn when `j == y`), inset [`SEP_INSET`] from both sides.
    pub fn separator(out: &mut [u32], bw: usize, j: usize, y: usize) {
        if j != y {
            return;
        }
        let ink = Ink::argb(line_subtle());
        let end = bw.saturating_sub(SEP_INSET()).min(out.len());
        for p in out[SEP_INSET().min(end)..end].iter_mut() {
            *p = draw::blend(*p, ink.rgb, ink.a);
        }
    }

    /// Is `chord` a key chord (`cmd-x`, `cmd-alt-left`) drawn as keycaps, rather than a phrase (`F1 / F2`,
    /// `title double-click`) drawn as text?
    fn is_keys(chord: &str) -> bool {
        !chord.is_empty() && !chord.contains(' ')
    }

    /// A chord token as its keycap reads (`cmd` -> `Cmd`, `x` -> `X`), into `buf`; returns its length.
    fn cap_text(tok: &str, buf: &mut [u8; 8]) -> usize {
        let t = tok.as_bytes();
        let n = t.len().min(buf.len());
        buf[..n].copy_from_slice(&t[..n]);
        if n > 0 {
            buf[0] = buf[0].to_ascii_uppercase();
        }
        n
    }

    /// The width a chord's hint reserves, in glyph cells of the dropdown's face (keycaps pad each token; a phrase
    /// is its text). `winmenu::item_glyphs` reads this, so the reservation and the painter cannot drift.
    pub fn chord_cells(chord: &str) -> usize {
        if is_keys(chord) {
            chord.len() + chord.split('-').count()
        } else {
            chord.len()
        }
    }

    /// **The keycap hint** of `chord`, right-aligned to end at `x_end`, on body row `j` of an item whose glyph band
    /// starts at `gtop` and is `ch` tall. Each key is a `radius.small` outline (`line.control`; on the accent pill the
    /// label at half strength) around its token in `ink`; a phrase is plain `ink` text.
    #[allow(clippy::too_many_arguments)]
    pub fn keycaps(out: &mut [u32], bw: usize, j: usize, gtop: usize, ch: usize, chord: &str, x_end: usize, ink: u32, lit: bool, bold: bool, face: text::Face) {
        if bw == 0 || out.len() < bw {
            return;
        }
        let in_band = j >= gtop && j < gtop + ch;
        if !is_keys(chord) {
            if in_band {
                let x = x_end.saturating_sub(text::advance(chord.as_bytes(), bold, face));
                text::draw_row(out, bw, chord.as_bytes(), x, j - gtop, ink, bold, face);
            }
            return;
        }
        let edge = if lit { Ink::new(on_accent(), 128) } else { Ink::argb(line_control()) };
        let mut x = x_end;
        let mut first = true;
        for tok in chord.rsplit('-') {
            let mut b = [0u8; 8];
            let n = cap_text(tok, &mut b);
            let tw = text::advance(&b[..n], bold, face);
            let cw = tw + 2 * KEY_PAD();
            if !first {
                x = x.saturating_sub(KEY_GAP());
            }
            first = false;
            x = x.saturating_sub(cw);
            if j >= gtop && j < gtop + ch {
                let mut s = Surf::new(&mut out[..bw], bw);
                let r = Rect::new(x as i32, gtop as i32 - j as i32, cw as i32, ch as i32);
                draw::stroke_rrect(&mut s, r, KEY_RADIUS().min(ch as i32 / 2), 1, edge);
                text::draw_row(out, bw, &b[..n], x + KEY_PAD(), j - gtop, ink, bold, face);
            }
        }
    }

    // ── MENUBANDONE (rmbp-ledger B1112): the scene the owner already holds ──────────────────────────────────────

    impl Under {
        /// MENUBANDONE (B1112) — **the owner's own scene**: the pixels beneath the band are already in `out` (a menu
        /// painted in its owner's surface, Quarry's file-ops menu), so [`row`] leaves them and the `elev.2` band blends
        /// over the TRUE scene (MENUSCRAFT §4's exactness where the owner holds the pixels). One band painter, one ink.
        pub fn own() -> Under {
            Under { n: 0, wins: [WinBox::default(); UNDER_MAX], back: None, title_h: 0, own: true }
        }
    }
}

// ── GLYPHS (rmbp-ledger B676) — the shard menu's labels and their boxes, for `tests glyphs`' pseudo-locale pass ──
// At the FILE TAIL so no line above moves; desktop builds only (the one caller, `video::text`'s fixture, is).

/// GLYPHS (B676): every item label of the shard menu with the box it draws in, as `(surface, label, box px, bold,
/// face)` — the body's width ([`MENU_W`]; `sheet::body` of the published rect) less `BORDER + PADX()` on both sides,
/// since `compose_row` draws each label at `BORDER + PADX()`. [`MENU_W`] is sized from the labels' GLYPH COUNT x
/// `CELL_W`, not their shaped width, so a longer translation can pass it: that is what the pass measures. Measurement
/// only — no layout reads this.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn label_boxes(out: &mut alloc::vec::Vec<(&'static str, alloc::string::String, usize, bool, super::text::Face)>) {
    let inner = MENU_W().saturating_sub(2 * (BORDER + PADX()));
    for r in ROWS.iter().filter(|r| r.verb.is_some()) {
        out.push(("crystal", alloc::string::String::from(r.label), inner, false, FACE));
    }
}

// ── VEILONE (rmbp-ledger B1114, BP-video-11) — TAIL-APPENDED, so no line above moves ─────────────────────────────────
// The one VEIL painter. DESIGN-LANGUAGE §2.4: the VEIL is the wallpaper blurred ONCE (`wm::desktop::veil_gen`, sampled
// by `wm::desktop::Back::soft`) under a tinted face. Before this the tint loop was written three times — the menu bar
// (`desktop::bar_row`), the dock plate (`desktop::dock_plate_row`) and Softy's taskbar (`softy::paint::veil_row`) —
// each with its own copy of the 78 % alpha. Now each site passes its [`veil::Look`] and keeps only its own edge (the
// bar's hairline foot, the dock's rounded plate); the caches (`desktop::VeilCache`) stay the callers'.

/// CHARTER: Kernel — wm (VEILONE B1114: the VEIL's one row painter, a face at an alpha over the once-blurred wallpaper).
pub mod veil {
    use crate::video::{draw, theme, wm::desktop::Back};

    /// What one site lays over the VEIL: its face and the face's straight alpha (`255` = a plain fill, no sample).
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct Look {
        pub face: u32,
        pub a: u8,
    }

    impl Look {
        /// The Una furniture (the menu bar, the dock plate): `surface.window` at the theme's VEIL alpha (72 % / 78 %).
        #[inline]
        pub fn una() -> Look {
            Look { face: theme::surface_window(), a: theme::veil_a() }.reduced() // VEIL-REDUCE-FACE (B1134): Reduce transparency = `surface.window` at 100 % (crystal.rs tail)
        }
    }

    /// **Row `y` of the VEIL** from panel column `x0` into all of `out`: `look.face` at `look.a` over `back`'s VEIL
    /// (the flat desktop colour with no picture); at `a == 255` a plain fill, no sample taken. Lock-free, no allocation.
    #[inline]
    pub fn row(out: &mut [u32], x0: usize, y: usize, back: Option<&Back>, look: Look) {
        if look.a == 255 {
            out.fill(look.face);
            return;
        }
        match back {
            Some(b) => b.soft(out, x0, y),
            None => out.fill(theme::DESKTOP_BG),
        }
        for p in out.iter_mut() {
            *p = draw::blend(*p, look.face, look.a as u32);
        }
    }

    /// [`row`] over the live wallpaper (`wm::desktop::live_back`), read only when the look samples it (`a < 255`).
    #[inline]
    pub fn row_live(out: &mut [u32], x0: usize, y: usize, look: Look) {
        if look.a == 255 {
            out.fill(look.face);
            return;
        }
        let back = crate::video::wm::desktop::live_back();
        row(out, x0, y, back.as_ref(), look);
    }
}

// ── VEIL-LOGIN (rmbp-ledger B1116, BP-video-11) — TAIL-APPENDED so no line inside `pub mod veil` moves ─────────────────
// The login and lock backdrop's Look: the VEIL darkened 20 % (DESIGN-LANGUAGE §3.9) with the `elev.4` scrim behind the
// form (§2.4), both black, laid in one blend (`theme::login_veil_a`: 113 light, 153 dark). No `surface.window` tint:
// the login's white text sits on it. Painted by `veil::row`, kept by `desktop::LOGIN_VEIL` (wallpaper.rs selects it).
impl veil::Look {
    /// The login and lock backdrop: black at `theme::login_veil_a()` over the VEIL.
    #[inline]
    pub fn login() -> veil::Look {
        veil::Look { face: crate::video::theme::SCRIM, a: if login_reduce() { 255 } else { crate::video::theme::login_veil_a() } } // VEIL-REDUCE-ROW (B1128): Reduce transparency = the plain scrim
    }
}

// ── F39MENUKEYSONE (rmbp-ledger B1123): ONE key walker for every menu sheet ──────────────────────────────────────────
// The SHARD menu, the window menus (`winmenu`), the dock tile menu and Quarry's context menu walk their rows on one
// [`walk::Walk`]: Up/Down step the one `sel` (separators and disabled rows skipped), PageDown/PageUp turn the page,
// Return hands `Act::Press(i)` to the sheet's OWN press, Escape dismisses. Each sheet keeps its painter and its lit
// field; the walk's `sel` is written into that field on the line that already stores it. The bar sheets are asked
// from `strip::key_escape` (the one menu key seam both arch routers ask first); Quarry from `ops::key_pre`.

/// F39MENUKEYSONE — the SHARD menu's walk (lock-free: [`compose`] runs IRQ-masked from the present tail).
static WALK: walk::Cell = walk::Cell::new();

/// F39MENUKEYSONE — the lit row (+1) after the pointer's row `hot` (+1, `0` = none): a CROSSING writes the walk's sel,
/// a still pointer leaves the keys' sel. The panel mode lights nothing (unchanged).
fn walk_lit(hot: usize) -> usize {
    if super::powerui::panel_open() {
        return hot;
    }
    WALK.cross(hot.checked_sub(1)).map_or(0, |i| i + 1)
}

/// F39MENUKEYSONE — a key while the SHARD menu is open (not its panel mode): the walk's act. `true` = consumed.
/// Return presses the lit row through [`press_at`] at the row's centre (the pick road a click takes).
pub fn key_walk(ev: crate::pal::Event) -> bool {
    let crate::pal::Event::Key(c) = ev else { return false };
    if !OPEN.load(Ordering::Acquire) || super::powerui::panel_open() {
        return false;
    }
    let n = ROWS.len();
    match WALK.update(n, (n, false), |w| w.key(c, |i| ROWS[i].verb.is_some())) {
        walk::Act::Pass => false,
        walk::Act::Held => true,
        walk::Act::Moved | walk::Act::Paged => {
            super::wm::composite(); // MENU-DRIVE: the lit row is in `compose`'s damage sig
            true
        }
        walk::Act::Dismiss => {
            dismiss("escape");
            true
        }
        walk::Act::Press(i) => {
            let (pw, ph) = {
                let fb = *super::WRITER.lock();
                if !fb.is_ready() {
                    return true;
                }
                (fb.width(), fb.height())
            };
            if let Some(r) = menu_rect(pw, ph) {
                let (bx, by, _, _) = sheet::body(r);
                press_at((bx + BORDER + PADX() + 1) as i32, (by + row_top(i) + ITEM_H() / 2) as i32);
            }
            true
        }
    }
}

/// F39MENUKEYSONE (rmbp-ledger B1123) — **THE menu key walker**: which row is lit and which page shows, for every menu
/// sheet. F39MENUSCROLL's (B1119) page arithmetic moved here unchanged (`page` = `page_first`, `turned` = `page_turn`,
/// `back` = `page_back`, `step` = `menu_step`); a sheet with separators or disabled rows passes `ok` and the step skips
/// them. Pure data: the owner keeps it under its own lock (Quarry's `MENU`) or in a lock-free [`Cell`].
pub mod walk {
    use core::sync::atomic::{AtomicU64, Ordering};

    /// What a key did to the walk.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Act {
        /// Not a menu key: fall through.
        Pass,
        /// A menu key that changed nothing (Return with nothing lit): consumed.
        Held,
        /// The sel moved on its page.
        Moved,
        /// The page turned (PageDown / PageUp always; Up/Down when the sel crossed a page).
        Paged,
        /// Return on the lit row `i`: the sheet's own press runs it.
        Press(usize),
        /// Escape.
        Dismiss,
    }

    /// The walk: the page's first row, THE lit row, the row the pointer was last over (a crossing is a change of it),
    /// the row count and the fit (`(rows on a page, more pages)`; `(rows, false)` = one page).
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct Walk {
        pub first: usize,
        pub sel: Option<usize>,
        pub ptr: Option<usize>,
        pub rows: usize,
        pub fit: (usize, bool),
    }

    impl Walk {
        /// Page 0, nothing lit.
        pub const fn new(rows: usize, fit: (usize, bool)) -> Walk {
            Walk { first: 0, sel: None, ptr: None, rows, fit }
        }

        /// The page's first row: `first` on its page boundary, or 0 when the menu re-fit under it.
        pub fn page(&self) -> usize {
            if !self.fit.1 || self.fit.0 == 0 || self.first >= self.rows { 0 } else { self.first - self.first % self.fit.0 }
        }

        /// The page holding row `i`.
        pub fn page_of(&self, i: usize) -> usize {
            if self.fit.0 == 0 { 0 } else { i - i % self.fit.0 }
        }

        /// The page after this one, or page 0 from the last page.
        pub fn turned(&self) -> usize {
            let f = self.page();
            if !self.fit.1 || f + self.fit.0 >= self.rows { 0 } else { f + self.fit.0 }
        }

        /// The page before this one, saturating at 0.
        pub fn back(&self) -> usize {
            self.page().saturating_sub(self.fit.0)
        }

        /// One Up (`down` false) or Down step of the sel: `(first, sel)` after it. ±1 modulo the rows, the page
        /// following the sel; with nothing lit Down lights the page's first row and Up its last; a row `!ok` is skipped.
        pub fn step(&self, down: bool, ok: impl Fn(usize) -> bool) -> (usize, usize) {
            let n = self.rows;
            if n == 0 {
                return (0, 0);
            }
            let per = if self.fit.1 && self.fit.0 > 0 { self.fit.0 } else { n };
            let f = self.page();
            let mv = |s: usize| if down { (s + 1) % n } else { (s + n - 1) % n };
            let mut s = match self.sel {
                Some(s) if s < n => mv(s),
                _ => if down { f } else { (f + per).min(n) - 1 },
            };
            for _ in 0..n {
                if ok(s) {
                    break;
                }
                s = mv(s);
            }
            (if self.fit.1 { self.page_of(s) } else { 0 }, s)
        }

        /// Turn to the page `back ? back() : turned()` names: a keyboard sel moves to the page's first `ok` row, the
        /// pointer's last row is forgotten (the next crossing writes sel again). Returns the new first row.
        pub fn go(&mut self, back: bool, ok: impl Fn(usize) -> bool) -> usize {
            let f = if back { self.back() } else { self.turned() };
            self.first = f;
            self.sel = self.sel.map(|_| (f..self.rows).find(|&i| ok(i)).unwrap_or(f));
            self.ptr = None;
            f
        }

        /// The pointer is over row `hov`: a CHANGE of it writes the sel (when over a row); a still pointer leaves the
        /// keys' sel. `true` = the sel moved.
        pub fn cross(&mut self, hov: Option<usize>) -> bool {
            let was = self.sel;
            if self.ptr != hov {
                self.ptr = hov;
                if hov.is_some() {
                    self.sel = hov;
                }
            }
            self.sel != was
        }

        /// A key byte while the menu is up.
        pub fn key(&mut self, c: u8, ok: impl Fn(usize) -> bool) -> Act {
            match c {
                0x1B => Act::Dismiss,
                una_abi::KEY_DOWN | una_abi::KEY_UP => {
                    if self.rows == 0 {
                        return Act::Held;
                    }
                    let (f, s) = self.step(c == una_abi::KEY_DOWN, &ok);
                    let paged = f != self.page();
                    self.first = f;
                    self.sel = Some(s);
                    if paged { Act::Paged } else { Act::Moved }
                }
                una_abi::KEY_PGDN | una_abi::KEY_PGUP => {
                    self.go(c == una_abi::KEY_PGUP, &ok);
                    Act::Paged
                }
                b'\r' | b'\n' => match self.sel {
                    Some(i) if i < self.rows && ok(i) => Act::Press(i),
                    _ => Act::Held,
                },
                _ => Act::Pass,
            }
        }
    }

    /// A lock-free walk for a sheet composed IRQ-masked (the SHARD menu, the window menus, the dock tile menu):
    /// `first | sel+1 << 16 | ptr+1 << 32`, 16 bits each (`0` = none). The row count and fit are the caller's.
    pub struct Cell(AtomicU64);

    impl Cell {
        pub const fn new() -> Cell {
            Cell(AtomicU64::new(0))
        }

        /// Page 0, nothing lit, no pointer row: the sheet's open.
        pub fn reset(&self) {
            self.0.store(0, Ordering::Release);
        }

        fn unpack(v: u64, rows: usize, fit: (usize, bool)) -> Walk {
            let o = |s: u32| (((v >> s) & 0xFFFF) as usize).checked_sub(1);
            Walk { first: (v & 0xFFFF) as usize, sel: o(16), ptr: o(32), rows, fit }
        }

        fn pack(w: &Walk) -> u64 {
            let o = |x: Option<usize>| x.map_or(0, |i| (i as u64 + 1) & 0xFFFF);
            (w.first as u64 & 0xFFFF) | (o(w.sel) << 16) | (o(w.ptr) << 32)
        }

        /// Run `f` on the walk and store it back (a CAS loop: the key seam and the sheet's compose both write).
        pub fn update<R>(&self, rows: usize, fit: (usize, bool), mut f: impl FnMut(&mut Walk) -> R) -> R {
            let mut cur = self.0.load(Ordering::Acquire);
            loop {
                let mut w = Self::unpack(cur, rows, fit);
                let r = f(&mut w);
                match self.0.compare_exchange_weak(cur, Self::pack(&w), Ordering::AcqRel, Ordering::Acquire) {
                    Ok(_) => return r,
                    Err(v) => cur = v,
                }
            }
        }

        /// The pointer's row `hov` crossed ([`Walk::cross`]): the lit row after it.
        pub fn cross(&self, hov: Option<usize>) -> Option<usize> {
            self.update(0, (0, false), |w| {
                w.cross(hov);
                w.sel
            })
        }
    }

    /// `tests menuscraft`'s walker KAT (on `dock::sheet_probe`'s `dock_menu=` leg): four sheet shapes — Quarry's 13 items
    /// paged 9 a page (B1119), the SHARD menu's real rows with their separators, a window-menu shape [item, separator,
    /// disabled, item, item], a dock menu of 7 — driven by the five keys (Up, Down, PageDown, Return, Escape), plus the
    /// crossing (a still pointer leaves the keys' sel) and the lock-free cell. One `[menu] walk` line.
    pub fn probe() -> bool {
        use una_abi::{KEY_DOWN as D, KEY_PGDN as PD, KEY_UP as U};
        let all = |_: usize| true;
        let mut q = Walk::new(13, (9, true));
        let mut ok = q.key(D, all) == Act::Moved && q.sel == Some(0);
        ok &= q.key(PD, all) == Act::Paged && q.first == 9 && q.sel == Some(9);
        ok &= q.key(U, all) == Act::Paged && q.first == 0 && q.sel == Some(8);
        ok &= q.key(b'\r', all) == Act::Press(8) && q.key(0x1B, all) == Act::Dismiss;
        let n = super::ROWS.len();
        let pick = |i: usize| super::ROWS[i].verb.is_some();
        let mut s = Walk::new(n, (n, false));
        ok &= s.key(D, pick) == Act::Moved && s.sel == Some(0);
        ok &= s.key(D, pick) == Act::Moved && s.sel == Some(2); // row 1 is the separator
        ok &= s.key(U, pick) == Act::Moved && s.sel == Some(0);
        ok &= s.key(U, pick) == Act::Moved && s.sel == Some(n - 1);
        ok &= s.key(PD, pick) == Act::Paged && s.first == 0 && s.sel == Some(0);
        ok &= s.key(b'\r', pick) == Act::Press(0) && s.key(0x1B, pick) == Act::Dismiss;
        let wmok = |i: usize| matches!(i, 0 | 3 | 4);
        let mut w = Walk::new(5, (5, false));
        ok &= w.key(b'\r', wmok) == Act::Held && w.key(b'x', wmok) == Act::Pass;
        ok &= w.key(D, wmok) == Act::Moved && w.sel == Some(0);
        ok &= w.key(D, wmok) == Act::Moved && w.sel == Some(3); // the separator and the disabled row skipped
        ok &= w.key(PD, wmok) == Act::Paged && w.sel == Some(0);
        ok &= w.key(b'\r', wmok) == Act::Press(0) && w.key(0x1B, wmok) == Act::Dismiss;
        let mut d = Walk::new(7, (7, false));
        ok &= d.key(U, all) == Act::Moved && d.sel == Some(6);
        ok &= d.key(D, all) == Act::Moved && d.sel == Some(0);
        ok &= d.cross(Some(4)) && d.sel == Some(4) && !d.cross(Some(4));
        ok &= d.key(D, all) == Act::Moved && d.sel == Some(5) && !d.cross(Some(4)) && d.sel == Some(5);
        ok &= d.key(PD, all) == Act::Paged && d.sel == Some(0) && d.ptr.is_none();
        ok &= d.key(b'\r', all) == Act::Press(0) && d.key(0x1B, all) == Act::Dismiss;
        let c = Cell::new();
        ok &= c.cross(Some(3)) == Some(3);
        ok &= c.update(7, (7, false), |w| w.key(D, all)) == Act::Moved && c.cross(Some(3)) == Some(4);
        c.reset();
        ok &= c.cross(None).is_none();
        serial_println!("[menu] walk keys=5 sheets=4 -> {}", if ok { "ok" } else { "BAD" });
        ok
    }
}

// ── VEIL-REDUCE-ROW (rmbp-ledger B1128, BP-video-11) — TAIL-APPENDED: Reduce transparency at the login backdrop ──────
// `system.accessibility.reduce_transparency` (bool, default off; PREFS-SCHEMA.md, writer operator until a Settings row
// exists) makes `veil::Look::login` the plain scrim: black at 255, `veil::row`'s fill with no VEIL sample
// (DESIGN-LANGUAGE §2.4's Reduce transparency). Latched like SHIMMERPREF's row: read once by `settings::a11y_load`
// ("login" and "prefchanged") through [`login_reduce_load`]; painters read the atomic. A move drops the kept login
// field (`wallpaper::veil_login_stale`), so the next build composes at the new alpha. Wire: `[veil] login
// reduce_transparency=<0|1> a=<n>` on a move.

/// The applied pref (the schema's default: off).
static LOGIN_REDUCE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Reduce transparency, as applied to the login and lock backdrop.
#[inline]
pub fn login_reduce() -> bool {
    LOGIN_REDUCE.load(core::sync::atomic::Ordering::Relaxed)
}

/// `settings::a11y_load`'s read of the row (the schema's default where unset): latch it, answer 1 when it moved.
pub fn login_reduce_load() -> u8 {
    let on = crate::prefs_client::sys_flag(crate::prefs::key::A11Y_REDUCE_TRANSPARENCY).unwrap_or(false);
    login_reduce_apply(on, "load") // VEIL-REDUCE-FACE (B1134): the one apply (file tail), shared with the Settings row
}

// ── VEIL-REDUCE-FACE (rmbp-ledger B1134, BP-video-11) — TAIL-APPENDED: Reduce transparency on every VEIL ──────────────
// DESIGN-LANGUAGE §2.4: under Reduce transparency the VEIL is `surface.window` at 100 %. The ONE latch stays
// [`LOGIN_REDUCE`] (B1128); every site's Look takes it through [`veil::Look::reduced`] (`Look::una` for the menu bar and
// the dock plate, Softy's taskbar Look, and `Look::login`'s own read), so `veil::row` paints the plain fill with no
// sample. A move is applied once by [`login_reduce_apply`]: the kept login field dropped, then the covering bump
// (SHADOWDAMAGE B865's shape, as `a11yfilter::changed`): the epoch re-keys the bar and dock `VeilCache`s and re-seals
// every strip, one damage-all and a full present. Doors: `settings::a11y_load` (the store, through
// [`login_reduce_load`]) and Settings > Accessibility row 1's check (`settings::reduce_row_set`, through
// [`login_reduce_set`]). Wire on a move: `[veil] login reduce_transparency=<0|1> a=<n>` and
// `[veil] furniture reduce_transparency=<0|1> a=<n> via=<load|settings>`.

impl veil::Look {
    /// This Look under Reduce transparency: `a = 255` (the face kept, no VEIL sample) while it is on, else unchanged.
    #[inline]
    pub fn reduced(self) -> veil::Look {
        if login_reduce() { veil::Look { face: self.face, a: 255 } } else { self }
    }
}

/// Latch `on`; on a move re-lay every VEIL once and print the two lines. Answers 1 when it moved.
fn login_reduce_apply(on: bool, via: &str) -> u8 {
    if LOGIN_REDUCE.swap(on, core::sync::atomic::Ordering::Relaxed) == on {
        return 0;
    }
    #[cfg(feature = "facet")]
    {
        crate::video::wallpaper::veil_login_stale();
    }
    crate::video::wm::desktop::shadows_covered(crate::video::theme::epoch().wrapping_add(1));
    crate::video::theme::bump_epoch();
    let _ = crate::video::wm::damage_intersecting(0, 0, 1 << 16, 1 << 16);
    crate::video::screen::request_full_present();
    serial_println!("[veil] login reduce_transparency={} a={}", on as u8, veil::Look::login().a);
    serial_println!("[veil] furniture reduce_transparency={} a={} via={}", on as u8, veil::Look::una().a, via);
    1
}

/// Settings > Accessibility row 1's check: apply `on` (the store write is the pane's latched bit). Answers 1 when it moved.
pub fn login_reduce_set(on: bool) -> u8 {
    login_reduce_apply(on, "settings")
}
