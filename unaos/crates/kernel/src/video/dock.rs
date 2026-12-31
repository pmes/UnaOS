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

//! DOCK — the bottom strip, and the guarantee that **every window has a way back**.
//!
//! # Why it exists
//!
//! Peter's ruling, white board Q10, 2026-08-09, verbatim:
//!
//! > *"i guess mac has had the dock forever so we should have a doc and all macos like experience.
//! > remember we are trying to make mac users comfortable with unaos/crispy we are pretending to be
//! > a normal OS. crispy is meant to be an amalgamation of macos over the years"*
//!
//! and the standing performance priority from the same board: *"just make the os high performance
//! if looks a little off we will change it"*.
//!
//! # What it is, and what it deliberately is NOT
//!
//! It is a **window switcher**. One tile per live window — *including the windows that are not on
//! the panel* — with a press that raises and un-hides the window it names. That is the load-bearing
//! job: [`super::wm`] expresses "minimised" as a POSITION (a row whose `z` is below
//! [`super::wm::shell_z`] does not composite at all, see `wm::above_shell`), and until this module
//! there was no gesture that could bring such a row back except `<TAB>`. A window the operator can
//! send away and cannot call back is a window they have lost.
//!
//! It **carries no app grid.** `docs/dev/OS/ARCHITECTURE.md` is explicit that UnaOS avoids
//! fixed-feature apps, and the standing instruction is not to build them. What it does carry, since
//! R49/R50 (2026-09-12), is a fixed set of PINNED APPS — Quarry (the Finder), the console and the
//! shell — whose tiles launch a fresh instance through each app's own mint seam; see APPPIN below.
//!
//! # Two panels now, and gated on each (PI-DESK)
//!
//! `#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature =
//! "desktop_firmware")))]` at the `mod` declaration in [`super`]. The composite seam in `wm::composite_once`
//! and the press seam in each arch's `syscall.rs` carry the same gate, so a knob-off build of EITHER
//! arch has neither — and a knob-off `kernel8.img` is byte-identical to the pre-arc image, measured.
//!
//! **The dock on the Pi is the dock, not a port of it.** One file, one tile model, one press rule.
//! What crossing cost was a single seam — [`focus_set`]/[`focus_get`] below, because the keyboard
//! designation lives in the per-arch syscall layer where the input rings are — and one line of the
//! router, which both arches reach through ONE shared entry point in [`super::strip`] rather than
//! through two copies of the ordering rule.
//!
//! Peter's Q10 ruling travels with it unchanged: **a window switcher with pinned apps, no app
//! grid.** The pinned set is the same on every board, and each tile launches through the seam the
//! app's own boot bring-up used — there is no dock-private launch path on either arch.
//!
//! # Materials and metrics — every value is a Crispy role or a Crispy metric
//!
//! **No new theme role was needed and none was invented.** The strip is the same object as the
//! window chrome and is machined from the same material:
//!
//! | element | colour | metric |
//! |---|---|---|
//! | strip face | [`theme::CHROME_FACE`] under [`ceramic::shade`] | height `2*GAP + BUTTON_HEIGHT` |
//! | strip keyline | [`theme::FRAME_LINE`] | 1 px, radius [`theme::CORNER_RADIUS`] |
//! | strip top bevel | [`theme::BEVEL_LIGHT`] | [`theme::BEVEL`] px |
//! | tile face | [`theme::BUTTON_FACE`] / [`theme::BUTTON_FACE_PRESSED`] under [`ceramic::shade_gain`] at [`ceramic::CONTROL_GAIN_Q16`] | [`theme::BUTTON_HEIGHT`] x auto, radius [`theme::WIDGET_RADIUS`] |
//! | caption ink | [`theme::TITLE_TEXT_ACTIVE`] / [`theme::TITLE_TEXT_INACTIVE`] | [`super::wm::TITLE_CELL`] |
//! | running indicator | [`theme::ACCENT`] (on the panel) / [`theme::SCROLL_THUMB`] (minimised) | `theme::GAP / 2` |
//! | padding, gaps, bottom margin | — | [`theme::GAP`] |
//!
//! The two DERIVED numbers, both stated here rather than buried: the indicator's diameter is
//! `theme::GAP / 2` (half the padding band the pip sits in — the dot is a status pip, not a
//! control, and must not read as one; see [`IND_D`] for why KNURL moved it off `CONTROL_BOX`);
//! and the tile takes the material at [`ceramic::CONTROL_GAIN_Q16`] rather than full gain, for
//! ceramic's own stated reason — a tile is a small saturated object and the grain competes with it.
//! Neither is dressed up as a kit citation. `kits/crispy/` is not in this repo and nothing here
//! pretends to have read it.
//!
//! # STRIPFACTOR — the dock is now TENANT #1 of [`super::strip`], and unchanged by being one
//!
//! Peter's 2026-08-11 direction (*"UnaOS is a spatial game-engine OS … we will not always have a
//! menu bar"*) made the kernel's contribution the STRIP MECHANISM rather than any particular strip.
//! Everything below that was general — edge-anchored geometry with floors, the staged row-run
//! painter, the vacated-pixel erase, the damage slot, the cost ledger, the rounded-corner and disc
//! arithmetic, and occlusion citizenship — moved to [`super::strip`] and is shared with
//! [`super::menubar`]. What stayed here is everything a DOCK is and a strip is not: the tile model,
//! the tile arithmetic, the caption budget, the running pip, and the raise-and-unhide press.
//!
//! **Nothing about the dock's behaviour moved with it.** The tile geometry, the damage conditions,
//! the paint order, the colours, and the press routing are the same code reading the same constants;
//! the primitive received the machinery verbatim rather than a reimplementation of it. Two things
//! about the ARTIFACT did change, and are disclosed rather than implied away:
//!
//!  * the not-word4 decline line is emitted by the primitive for every tenant, so it reads
//!    `[strip] decline reason=not-word4` where it read `[dock] decline reason=not-word4`;
//!  * [`super::strip::MAX_STRIP_W`] is 4096, not this module's old 2048, because a FLUSH tenant is
//!    the panel's full width and the bench panels reach 2880. The scratch is 32 KiB of `.bss`, up
//!    from 16. The dock's own `const` proof that its worst-case layout fits is unchanged and still
//!    checked below.
//!
//! # Performance — damage-driven, and measured
//!
//! **The dock does not repaint per frame.** [`compose`] runs at the tail of every composite pass and
//! repaints only when one of two things is true:
//!
//!  1. the tile model CHANGED — a different window set, a different caption, a different
//!     visible/focused/pressed state. Reduced to one `u64` FNV-1a signature, so the test is an
//!     integer compare against the last painted state, not a redraw;
//!  2. the pass PAINTED OVER the strip — a damaged, visible window whose outer box intersects the
//!     dock rect. That question is answered inside `wm`'s own table scan
//!     ([`super::wm::dock_scan`]), so it costs no second lock and no second walk.
//!
//! A quiet desktop therefore pays exactly: one `wm::dock_scan` (a bounded `MAX_WINDOWS` row scan,
//! the same shape as `focus_ring`), one signature hash over at most 12 short rows, one compare, and
//! a return. No framebuffer read, no framebuffer write, no allocation.
//!
//! The cost of both halves is COUNTED, in cycles, and put on the wire by [`rollup`] — `scan_cyc` is
//! what every pass pays, `paint_cyc` what a repaint costs — so "what did the dock cost per
//! composite" is a number in the capture rather than an estimate.
//!
//! # Front-buffer discipline (WC-H / WC-K / WC-L)
//!
//! The standing law in this subsystem is that nothing writes the live scan-out per-pixel: a painter
//! composes in CACHED RAM and copies out as contiguous row runs. The dock honours it. Each panel row
//! of the strip is composed into a cached scratch row and copied out with one `FrameBuffer::blit`
//! (a row of the strip is contiguous), and the whole strip is cleaned once with `flush_rect`. That
//! is `wm::stage_fill`'s shape at one-row granularity; the scratch is 2 x 6.4 KiB of `.bss` rather
//! than a whole-strip buffer, which is what keeps it affordable.
//!
//! The sprite is bracketed the way every other non-compositor painter in this subsystem brackets it
//! ([`super::wm::erase`]'s rule): [`compose`] takes the arrow off the panel with `cursor::undraw()`
//! BEFORE the first byte lands, and reports `true` so its caller upgrades the pass's cursor tail to
//! `Repaint`. A dock repaint therefore can never leave the sprite's save-under holding dock pixels.
//!
//! # Hit-testing follows drawing BY CONSTRUCTION
//!
//! There is exactly ONE tile-geometry accessor, [`Layout`], and both the painter ([`paint`]) and the
//! click router ([`press_at`]) obtain their rectangles from it. There is no second copy of the tile
//! arithmetic to drift — the law crispywire established after `controls` and `paint_window` disagreed
//! by one `GAP`. [`selftest`] asserts the two agree by driving a synthetic press at a tile centre
//! that [`Layout`] itself computed and checking WHICH window came back.
//!
//! # APPPIN — the console and the shell are APPS with PERMANENT tiles (R49 / R50, 2026-09-12)
//!
//! Peter, verbatim in RULINGS.md R49: *"console should be an app that is pinned to the taskbar not
//! this mystery thing that appears"* · *"same with shell"*; R50: *"quarry is our finder."*
//!
//! The model is macOS's. A pinned app's tile is ALWAYS on the strip. While the app has a live window
//! the tile IS that window's row (pip lit; a press raises it through the ordinary kernel-owner arm).
//! While it has none, the tile is a synthetic PIN in the same slot ([`SHELL_PIN_ID`],
//! [`CONSOLE_PIN_ID`], [`QUARRY_PIN_ID`]; pip in the minimised ink), and a press on it LAUNCHES a
//! fresh instance. Closing a window — the red disc, the app menu's Quit, `wc_close_furniture` — is a
//! QUIT: `wm::close` frees the row, and the body that owns the instance's state (its surface store,
//! its `Console`, its `Screen`/`TargetPal`) tears that state down on its next pass when it sees the
//! row gone. Nothing is kept back for a "reopen": there is no reopen route, no re-mint over old
//! pixels, no latch that remembers a dead id. A relaunch mints a NEW window with a NEW id and
//! generation through the SAME function the boot used for the first one — `open_shell_window` /
//! `shellwin_window_open` for the shell, `fbcon::panel_console_window_open` for the console —
//! exactly as QUARRY-LAUNCH mints a program's window through the seam `bg` takes.
//!
//! What this module owns of that: the tiles ([`pin_console`], [`pin_shell`], [`pin_quarry`]); the
//! press ([`press_at`] POSTS a launch for the app the tile names — [`PinnedApp`], [`take_launch`]);
//! the console's launch service ([`console_launch_service`], arch-neutral because the console's mint
//! seam is `fbcon`'s); and the ACCOUNTING every launch and quit reports through ([`app_launched`],
//! [`app_quit`]), so one wire grammar covers all three render bodies:
//!
//! ```text
//! [dock] press at (x,y) tile=t/n app=shell -> launch
//! [dock] launch app=shell by=x86_render_service win=3 gen=2 tries=1 -> LAUNCHED
//! [dock] quit app=shell by=x86_render_service win=3 gen=2 -> TORN-DOWN
//! ```
//!
//! Why the press POSTS rather than mints: it runs inside the click router, which may neither take a
//! blocking panel lock nor allocate a multi-megabyte surface (LOCKFIX `7847ceea`); Quarry's tile
//! defers the same way (`quarry::request_open` → `quarry::service`). A posted launch is a queue of
//! one per app, not a state machine: it carries no window id and no "was open".
//!
//! Quarry is the Finder (R50): its tile is permanent for the same reason, its module owns its request
//! seam and its window, and this arc changed nothing there.
//!
//! The pinned tiles' occlusion accounting — `wm::dock_tiles` counting every pin the painter paints,
//! through the one [`pins_applied`] fold — is the `4c6ca42d` fix and still holds.

use super::{ceramic, strip, theme, wm};

// ---------------------------------------------------------------------------
// PI-DESK — the ONE arch seam this module carries
// ---------------------------------------------------------------------------
//
// A tile press hands the KEYBOARD to the window it raised, and the keyboard designation lives in the
// per-arch syscall layer (`USER_INPUT_ACTIVE`) because that is where the input rings are. Every other
// line of this file is arithmetic over `wm` and the materials, and is arch-neutral by construction;
// these two functions are the whole of what is not. They are seamed HERE, at the one call site each,
// rather than by inventing a `crate::arch::user_input_*` re-export — the same shape `wm` uses for its
// `desktop_uefi` reach, and it keeps the fact that the two arches have separate input tables visible instead of
// papering over it.
//
// The contract is identical on both sides: `0` means the SHELL (a kernel-owned row has no input ring,
// so the router's furniture rule hands the keyboard to the shell rather than to a program that cannot
// read it), and any other value is an owning ASID.
//
// ⚠ **THERE ARE THREE STATES HERE, NOT TWO — and writing only two is what broke the build (SMALLS3).**
// The seam was written as an exhaustive `x86_64` / `aarch64` pair on the unstated premise that every
// build of one of those arches HAS a `syscall` module. On aarch64 that is false: `arch/aarch64/mod.rs`
// gates `pub mod syscall;` behind `any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0")` — the input rings
// belong to the EL0 layer, and a build without it has no ring table to designate into. So this module's
// own gate (`desktop_firmware`) armed with NONE of those three features named the module path in a
// build where the module does not exist, and both functions failed E0433. No coverage leg reached the
// combination (`arm-pi` always carries `baremetal`, `arm-tegra-desk` always carries `tegra_el0`), which
// is how it shipped.
//
// The third arm is a NO-OP, and that is the correct semantics rather than a placeholder: with no input
// ring table there is no keyboard destination to move, and the read side's `0` is not a stand-in — `0`
// IS the contract's value for "the shell has it", which is exactly true when no program can be handed
// a keystroke. The same shape and the same reasoning are already in `wm::vugmin_publish` (per-arch
// dispatch arms, each naming the feature that owns that arch's info page, plus a fall-through that
// consumes the argument) and in `wm::repaint`'s `focused` (`0` where the router is not compiled), so
// this follows the file next door instead of inventing a third convention.
//
// The two live arms are UNCHANGED in every configuration that compiled before: the conjunct added here
// is the module's own gate, verbatim, so the emitted code on `arm-pi`, `arm-tegra-desk` and every x86
// build is byte-identical.

// The conjunct is spelled out twice below rather than aliased — `cfg` attributes cannot be given a
// name — and the two copies must stay identical to EACH OTHER. `arch/aarch64/mod.rs` now gates
// `pub mod syscall;` behind `aarch64_el0`, which BOTH longhand terms imply, so the spelling here can
// only under-claim the module's presence, never name a module that is absent. A narrower copy
// silently stops designating focus on a board that has a ring table; a wider one is the E0433
// above, back again.

/// Designate `asid` as the keyboard's destination (`0` = the shell).
#[inline]
fn focus_set(asid: u64) {
    #[cfg(target_arch = "x86_64")]
    crate::arch::x86_64::syscall::user_input_set_active(asid);
    #[cfg(all(
        target_arch = "aarch64",
        any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0") // EL0-NAMING: POSITIVE LEG PAIRED WITH A NEGATED TWIN — KEPT LONGHAND ON PURPOSE. The negated three-state twin below must stay longhand (Cargo feature implication is ONE-WAY: `baremetal`/`tegra_el0` imply `aarch64_el0`, not the reverse, so `not(aarch64_el0)` would diverge from that predicate for anyone who enabled `aarch64_el0` ALONE), and this pair's correctness rests on the two spellings staying byte-identical — renaming this leg alone would split them. So it follows its twin, not the rename.
    ))]
    crate::arch::aarch64::syscall::user_input_set_active(asid);
    // No ring table in this build: nothing to designate into, and the argument still has to be consumed.
    #[cfg(not(any(
        target_arch = "x86_64",
        all(
            target_arch = "aarch64",
            any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0") // EL0-NAMING: NEGATED/RUNTIME — KEPT LONGHAND ON PURPOSE. Cargo feature implication is ONE-WAY: `baremetal`/`tegra_el0` imply `aarch64_el0`, not the reverse, so `not(aarch64_el0)` would diverge from this predicate for anyone who enabled `aarch64_el0` ALONE. No gate leg builds that combination, which is the trap — a byte-identity check over the legs would PASS while the hazard shipped. Positive sites are safe because implication runs their way; these are not.
        )
    )))]
    let _ = asid;
}

/// The ASID the keyboard is currently designated to (`0` = the shell) — the read side of
/// [`focus_set`], used by the fixture to save and restore the standing designation.
#[cfg(feature = "witness")]
#[inline]
fn focus_get() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        crate::arch::x86_64::syscall::user_input_active()
    }
    #[cfg(all(
        target_arch = "aarch64",
        any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0") // EL0-NAMING: POSITIVE LEG PAIRED WITH A NEGATED TWIN — KEPT LONGHAND ON PURPOSE. The negated three-state twin below must stay longhand (Cargo feature implication is ONE-WAY: `baremetal`/`tegra_el0` imply `aarch64_el0`, not the reverse, so `not(aarch64_el0)` would diverge from that predicate for anyone who enabled `aarch64_el0` ALONE), and this pair's correctness rests on the two spellings staying byte-identical — renaming this leg alone would split them. So it follows its twin, not the rename.
    ))]
    {
        crate::arch::aarch64::syscall::user_input_active()
    }
    // No ring table in this build: `0` is the contract's own value for "the shell holds it", which is
    // what "no program can be handed a keystroke" means. The save/restore the fixture does around this
    // is then a well-typed round trip of the shell designation, not a lie about a table that is absent.
    #[cfg(not(any(
        target_arch = "x86_64",
        all(
            target_arch = "aarch64",
            any(feature = "baremetal", feature = "tegra_el0", feature = "virt_el0") // EL0-NAMING: NEGATED/RUNTIME — KEPT LONGHAND ON PURPOSE. Cargo feature implication is ONE-WAY: `baremetal`/`tegra_el0` imply `aarch64_el0`, not the reverse, so `not(aarch64_el0)` would diverge from this predicate for anyone who enabled `aarch64_el0` ALONE. No gate leg builds that combination, which is the trap — a byte-identity check over the legs would PASS while the hazard shipped. Positive sites are safe because implication runs their way; these are not.
        )
    )))]
    {
        0
    }
}

// ---------------------------------------------------------------------------
// Metrics — every one a `theme` name, or derived from one with the derivation
// written out. Nothing here is a bare literal with a look chosen for it.
// ---------------------------------------------------------------------------

/// Padding inside the strip, gap between tiles, and the strip's margin off the panel's bottom edge —
/// all [`theme::GAP`], the kit's one "standard gap between controls", by way of the primitive's
/// [`strip::PAD`] so a strip's margin and a tenant's padding cannot drift apart.
#[allow(non_snake_case)] #[inline] fn PAD() -> usize { strip::PAD() }

/// A tile's height — [`theme::BUTTON_HEIGHT`]. A dock tile IS a button by the kit's own taxonomy: a
/// raised control with a label that does something when pressed.
#[allow(non_snake_case)] #[inline] fn TILE_H() -> usize { theme::BUTTON_HEIGHT() }

/// A tile's corner radius — [`theme::WIDGET_RADIUS`], the kit's radius "for widgets (buttons and
/// other raised controls)".
#[allow(non_snake_case)] #[inline] fn TILE_R() -> usize { theme::WIDGET_RADIUS() }

/// The strip's corner radius — [`theme::CORNER_RADIUS`], the same radius the window head is cut with,
/// so the dock reads as the same fabrication as the chrome.
#[allow(non_snake_case)] #[inline] fn STRIP_R() -> usize { theme::CORNER_RADIUS() }

/// The strip's height: a tile with the standard gap above and below it.
///
/// `pub` since STRIPFACTOR: [`super::menubar`]'s floor is derived from it (the bar must not crowd the
/// dock off a short panel), and a second copy of this arithmetic there is exactly the drift the
/// single-accessor law forbids.
#[allow(non_snake_case)] #[inline] pub fn STRIP_H() -> usize { TILE_H() + 2 * PAD() }

/// The running indicator's diameter, px.
///
/// DERIVED, and stated as derived: `theme::GAP / 2` — half the padding band the pip sits in.
///
/// ⚠ **RE-DERIVED, same VALUE (6 px), by KNURL.** It was `theme::CONTROL_BOX / 2`, on the argument
/// that *"a pip the size of a control READS as a control, and a dot the operator tries to click is
/// worse than no dot"*. Peter's size ruling then took `CONTROL_BOX` from 12 to 24, which broke that
/// derivation in both directions at once: arithmetically it violated the `IND_D < PAD` assertion
/// below (12 is not less than `GAP` = 12, a BUILD failure), and semantically it produced a pip of
/// exactly the OLD control's diameter — i.e. the one outcome the halving existed to prevent.
///
/// So the pip is now derived from the band that actually bounds it, `PAD` = `theme::GAP`, which is
/// the constraint the assertion states and is independent of how large a control disc becomes. The
/// rendered pip is unchanged at 6 px; only its provenance moved. This is the sole line of the dock
/// module the size ruling touched, and it was touched because the alternative was a red tree.
#[allow(non_snake_case)] #[inline] fn IND_D() -> usize { theme::GAP() / 2 }

/// The glyph advance and cell height the caption is drawn at — [`wm::TITLE_CELL_W`] /
/// [`wm::TITLE_CELL_H`], the shared anti-aliased face's own metrics, exactly as the window caption
/// resolves them. One definition, so a face change moves the window caption and the dock caption
/// together. FONT (GR27): the cell stopped being square with the 1-bit bitmap's retirement, so the
/// two axes are named separately — widths budget in `CELL_W`, vertical centring in `CELL_H`.
#[allow(non_snake_case)] #[inline] fn CELL_W() -> usize { wm::TITLE_CELL_W() }
#[allow(non_snake_case)] #[inline] fn CELL_H() -> usize { wm::TITLE_CELL_H() }

/// FONT-METRIC — the atlas those metrics come from, named once so the tile's width budget and its
/// glyph call can never disagree about which face the caption is drawn in.
const FACE: super::text::Face = super::text::Face::Chrome;

/// The longest caption a tile will ever show, in glyphs. Bounded by [`wm::MAX_TITLE`]; capped at 8
/// because a dock is a row of many small things and a tile wide enough for a whole 16-byte title
/// would let four windows fill a 1920 panel.
const LABEL_MAX: usize = 8;

/// The widest strip the primitive will compose — [`strip::MAX_STRIP_W`], shared with every tenant.
///
/// The dock's own worst case is unchanged and is still what the `const` proof below checks: a full
/// table of [`wm::MAX_WINDOWS`] tiles at [`LABEL_MAX`] glyphs is
/// `2*PAD + 12*(2*PAD + 8*CELL_W) + 11*PAD` px — comfortably inside the shared bound at the
/// face's 7 px advance. STRIPFACTOR raised the
/// shared bound to 4096 for the flush tenants; the dock neither needs nor is affected by the extra
/// width, and it no longer owns the scratch that provides it.
const MAX_STRIP_W: usize = strip::MAX_STRIP_W;

/// The layout cannot ask for a strip the scratch cannot hold. A `const` proof rather than a runtime
/// clamp, so a future `LABEL_MAX` or `MAX_WINDOWS` raise fails the BUILD. WINDOWCAP (B378, R90): the proof is for the pins + the eleven app windows R90 promises; past that the dock row count is `wincap::dock_rows`, whose `for_panel` refuses (via `strip::frame_centred`) any strip wider than the scratch — so the id space (32) at scale 4 is never asked for.
#[allow(dead_code)] pub(crate) fn uimetrics_sanity(ck: &mut super::metrics::Sane) {
    ck.t(2 * PAD() + (super::wincap::DOCK_PINS + 11) * (2 * PAD() + CELL_W()) + ((super::wincap::DOCK_PINS + 11) - 1) * PAD()
        <= MAX_STRIP_W); // UIMETRICS (B372): ONE-glyph tiles — at a large scale `Layout::for_panel` steps the caption down to fit, so the full-caption worst case (3318 px at 2.5) is no longer the bound; a full table of one-glyph tiles is
    // The caption must fit inside the tile it is centred in, or there is nothing to draw.
    ck.t(CELL_H() <= TILE_H());
    // The indicator must fit in the padding band below the tile.
    ck.t(IND_D() < PAD());
    // Both of a tile's corners must fit within its own height — the kit asserts this for buttons and
    // a tile IS a button; restated here because the tile is the object being cut.
    ck.t(2 * TILE_R() <= TILE_H());
    ck.t(2 * STRIP_R() <= STRIP_H());
    const _: () = assert!(LABEL_MAX <= wm::MAX_TITLE);
}

// ---------------------------------------------------------------------------
// Layout — THE ONE geometry accessor. Painter and router both read it.
// ---------------------------------------------------------------------------

/// The dock's geometry for a given tile count and panel.
///
/// **The single source of tile arithmetic.** [`paint`] draws from it and [`press_at`] routes from it;
/// neither computes a rectangle of its own. Copy this arithmetic into a second place and the painter
/// and the router can disagree, which is exactly the defect crispywire convicted in `wm` (`controls`
/// and `paint_window` kept separate copies and differed by one `GAP`, so the threshold admitted
/// strips the painter then gave a zero-glyph budget).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    /// The strip's outer box on the panel.
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    /// Tiles across.
    pub n: usize,
    /// One tile's width.
    pub tile_w: usize,
    /// Caption budget in glyphs, chosen so the strip fits the panel.
    pub glyphs: usize,
    /// WINDOWCAP-2 (R90) — model rows folded into the right-edge `+<k>` tile (tile `n - 1`), or 0 when
    /// every row has its own tile. The dock shows what fits and overflows the rest; it never refuses a
    /// window and never caps the table, so every "can the dock host the table" check holds for any
    /// live count a panel can show one tile for.
    pub overflow: usize,
    /// DOCK2 (B394) — a left/right dock (`system.dock.position`): the tiles stack DOWN the strip.
    pub vert: bool,
}

/// The fewest glyphs an overflow layout keeps per tile, so `+<k>` reads (`+9`, `+99`).
const OVERFLOW_GLYPHS: usize = 3;

impl Layout {
    /// The layout for `n` model rows on a `pw` x `ph` panel, or `None` when there is nothing to draw
    /// (no rows) or nowhere to draw it (a panel too narrow for even one tile, or too short for the
    /// strip and its margin).
    ///
    /// The caption budget is chosen by trying [`LABEL_MAX`] glyphs and stepping down until the whole
    /// strip fits between two [`PAD`] margins — auto-sizing to the CONTENTS. WINDOWCAP-2: when even
    /// one-glyph tiles do not fit every row, the strip keeps the most tiles that fit at
    /// [`OVERFLOW_GLYPHS`] and the last one becomes the `+<k>` group of the rest ([`Layout::overflow`]);
    /// the panel's width bounds what is SHOWN, never what may be OPEN.
    pub fn for_panel(n: usize, pw: usize, ph: usize) -> Option<Layout> {
        if n == 0 {
            return None;
        }
        if position() != 0 { return Self::for_panel_vert(n, pw, ph); } // DOCK2 (B394): a left/right dock
        if let Some(l) = Self::fit(n, 1, pw, ph) {
            return Some(l);
        }
        let floor = OVERFLOW_GLYPHS.min(LABEL_MAX);
        let mut k = n - 1;
        while k >= 1 {
            if let Some(mut l) = Self::fit(k, floor, pw, ph) {
                l.overflow = n - (k - 1);
                return Some(l);
            }
            k -= 1;
        }
        None // not even one tile fits the panel: draw no dock at all.
    }

    /// `tiles` tiles at the widest caption between [`LABEL_MAX`] and `min_glyphs` that fits.
    fn fit(tiles: usize, min_glyphs: usize, pw: usize, ph: usize) -> Option<Layout> {
        let mut glyphs = LABEL_MAX;
        loop {
            let tile_w = 2 * PAD() + glyphs * CELL_W();
            let w = 2 * PAD() + tiles * tile_w + (tiles - 1) * PAD();
            // STRIPFACTOR — the anchoring, the margin and BOTH floors are the primitive's
            // `frame_centred`: `ph < STRIP_H + 2*PAD`, `w + 2*PAD > pw` and `w > MAX_STRIP_W` were
            // three separate tests here and are the same three there, in the same order, against the
            // same constants. The step-down loop stays, because auto-sizing the caption to the panel
            // is the DOCK's arithmetic, not any strip's.
            if let Some((x, y, w, h)) = strip::frame_centred(strip::Edge::Bottom, w, STRIP_H(), pw, ph)
            {
                return Some(Layout { x, y, w, h, n: tiles, tile_w, glyphs, overflow: 0, vert: false });
            }
            if glyphs <= min_glyphs.max(1) {
                return None;
            }
            glyphs -= 1;
        }
    }

    /// WINDOWCAP-2 — is tile `t` the overflow group?
    #[inline]
    pub fn is_overflow(&self, t: usize) -> bool {
        self.overflow > 0 && t + 1 == self.n
    }

    /// Tile `i`'s box on the panel, or `None` for an index past the tile count.
    #[inline]
    pub fn tile(&self, i: usize) -> Option<(usize, usize, usize, usize)> {
        if i >= self.n {
            return None;
        }
        if self.vert { return Some((self.x + PAD(), self.y + PAD() + i * (TILE_H() + PAD()), self.tile_w, TILE_H())); } // DOCK2: stacked
        Some((
            self.x + PAD() + i * (self.tile_w + PAD()),
            self.y + PAD(),
            self.tile_w,
            TILE_H(),
        ))
    }

    /// The tile index containing the panel point, or `None`. The ROUTER's whole geometry question,
    /// answered from the same fields the painter draws from.
    ///
    /// A point inside the STRIP but between two tiles answers `None` for the index while the caller's
    /// `contains` still answers `true` — the press is consumed by the dock (it landed on the dock)
    /// and raises nothing, which is what a press on the dock's own background should do.
    #[inline]
    pub fn tile_at(&self, px: usize, py: usize) -> Option<usize> {
        for i in 0..self.n {
            let (tx, ty, tw, th) = self.tile(i)?;
            if px >= tx && px < tx + tw && py >= ty && py < ty + th {
                return Some(i);
            }
        }
        None
    }

    /// Does the strip contain this panel point? Rounded corners included: a press on a cut corner is
    /// a press on whatever is behind the dock, exactly as `wm::hit_test` treats a window's cut head
    /// corners.
    #[inline]
    pub fn contains(&self, px: usize, py: usize) -> bool {
        strip::contains(self.rect(), STRIP_R(), px, py)
    }

    /// The strip as a plain rect, for the damage question.
    #[inline]
    pub fn rect(&self) -> (usize, usize, usize, usize) {
        (self.x, self.y, self.w, self.h)
    }
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// APPPIN — the pinned shell tile's synthetic window id.
///
/// Real ids are `1..=wm::MAX_WINDOWS` and `wm::WIN_NONE` is 0 — which is also [`PRESSED`]'s idle
/// value, so a pinned tile carrying `WIN_NONE` would paint PRESSED on every quiet pass. `u32::MAX`
/// collides with neither and can never name a live row, which is the point: a press that resolves to
/// this id has nothing to raise and is a LAUNCH of the shell app instead.
const SHELL_PIN_ID: wm::WinId = wm::WinId::MAX;

/// QUARRY-PIN — the pinned file-manager tile's synthetic window id. One below [`SHELL_PIN_ID`] on the
/// same argument: real ids are `1..=wm::MAX_WINDOWS` and `wm::WIN_NONE` is 0, so neither sentinel can
/// ever name a live row or collide with [`PRESSED`]'s idle value. Declared in both feature polarities
/// (a `const` costs nothing) so the press arm below reads the same either way.
const QUARRY_PIN_ID: wm::WinId = wm::WinId::MAX - 1; const PULSE_PIN_ID: wm::WinId = wm::WinId::MAX - 2; // A30 — the pulse instrument's pinned reopen id, one below quarry's on the same argument (real ids are 1..=wm::MAX_WINDOWS, WIN_NONE is 0, so no sentinel can name a live row or collide with PRESSED's idle value). Folded, not added — PARITY.md §5.3.

// ---------------------------------------------------------------------------
// APPPIN — the pinned apps and their launch requests (R49 / R50, 2026-09-12)
// ---------------------------------------------------------------------------

/// APPPIN — the pinned apps this module launches and accounts for.
///
/// Quarry is the third pinned tile and the Finder (R50) — its module owns its request seam
/// (`quarry::request_open` / `quarry::service`) and its window, so it is not in this enum; nor is
/// the pulse instrument's tile (`pulsewin::arm`). The two here are the apps whose windows are minted
/// by a RENDER BODY that owns their state, which is why their launch is posted here and drained
/// there, and why the accounting that names both halves lives in one place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PinnedApp {
    /// The console — the kernel log in a window. Mint seam `fbcon::panel_console_window_open`.
    Console,
    /// The shell — a `wm::KERNEL_OWNER_DESKTOP` window over the render body's own `Console`.
    /// Mint seam `open_shell_window` (x86, Pi) / `shellwin_window_open` (the cascaded scene).
    Shell,
}

impl PinnedApp {
    /// The request bit in [`LAUNCH_OWED`].
    fn bit(self) -> u32 {
        match self {
            PinnedApp::Console => 1,
            PinnedApp::Shell => 2,
        }
    }
    /// The accounting slot in [`APP_LAUNCHES`] / [`APP_QUITS`].
    fn slot(self) -> usize {
        match self {
            PinnedApp::Console => 0,
            PinnedApp::Shell => 1,
        }
    }
    /// The app's name on the wire — also its tile caption and, per R36, its window title's stem.
    pub fn word(self) -> &'static str {
        match self {
            PinnedApp::Console => "console",
            PinnedApp::Shell => "shell",
        }
    }
}

/// APPPIN — launches posted by a tile press and not yet drained: one bit per app.
///
/// A queue of ONE per app, deliberately: two presses before the owning body's next pass are one
/// launch, not two (one live instance per pinned app — the x86 render service owns exactly one shell
/// tuple, the console has exactly one route). It remembers nothing about any window: there is no id
/// in it, no generation, no "was open" — the reopen latches this replaced (`SHELL_REOPEN`,
/// `CONSOLE_REOPEN`, SO1/SO10/SO13/SO17) are gone, not renamed.
static LAUNCH_OWED: AtomicU32 = AtomicU32::new(0);

/// APPPIN — post a launch for `app`. Called by [`press_at`] on the app's pin tile, inside the click
/// router, which may neither allocate a surface nor take a panel lock (LOCKFIX `7847ceea`) — so the
/// mint waits for the owning body's next pass, the same deferral Quarry's tile takes.
pub(crate) fn post_launch(app: PinnedApp) {
    LAUNCH_OWED.fetch_or(app.bit(), Ordering::AcqRel);
}

/// APPPIN — take (and clear) a posted launch for `app`. One `AcqRel` RMW on a quiet pass.
///
/// Drained by the body that owns the app's instance: the console by [`console_launch_service`]
/// (every render body calls it, it is arch-neutral); the shell by the render body that owns the
/// shell tuple (`x86_render_service`, the Pi `render_service` mint arm, the cascaded scene's console
/// pump), each of which mints through the SAME function its own bring-up used.
pub fn take_launch(app: PinnedApp) -> bool {
    LAUNCH_OWED.fetch_and(!app.bit(), Ordering::AcqRel) & app.bit() != 0
}

/// LOGOUTDESK (R69): after a Log Out swept every row, the next login posts the console's and the shell's
/// launches — the SAME latches a pin-tile press posts, drained by the render bodies (`console_launch_service`;
/// the shell's owning body, which clears its stale tuple when the row is gone and mints on `take_launch`).
pub fn relaunch_furniture() {
    crate::loginfurn::self_launch("furniture"); // LOGINFURN (R88): no caller is left on the login path; a regression is counted by `tests loginfurn`
    post_launch(PinnedApp::Console);
    post_launch(PinnedApp::Shell);
    dp_request_load(); // DOCKPIN — a fresh session reads ITS `system.dock.pins` (the service pass drains it).
    serial_println!("[dock] furniture relaunch posted console+shell (LOGOUTDESK/R69: a fresh session gets a fresh desktop)");
}

/// SHELLPIN — append the PERMANENT shell tile to a scanned model, iff no live row already carries
/// `wm::KERNEL_OWNER_DESKTOP` (one live shell window max — a live shell's REAL tile is its raise
/// route and a second tile would be a second shell). Returns the new count. Applied by every reader
/// of the model — [`compose`], [`press_at`], [`strip_rect`] — so painter, router and occlusion
/// registry cannot disagree about the tile count.
fn pin_shell(rows: &mut Model, n: usize) -> usize {
    // PINCOUNT — the condition lives ONCE (`pin_shell_wanted`, this file's tail); this is its only
    // mutator, and `pins_applied` folds the same predicate for the two count-only readers.
    if !pin_shell_wanted(n, &|o| rows[..n].iter().any(|r| r.owner_asid == o)) {
        return n;
    }
    let mut e = wm::DockEntry::empty();
    e.id = SHELL_PIN_ID;
    e.owner_asid = wm::KERNEL_OWNER_DESKTOP;
    e.title[..5].copy_from_slice(b"shell");
    e.title_len = 5;
    // `visible: false` — the closed shell is OFF the panel, so the pip takes the minimised ink
    // (`theme::SCROLL_THUMB`), which is the honest state and the same read a parked window gives.
    e.visible = false;
    e.focused = false;
    rows.truncate(n); rows.push(e); // WINDOWCAP-2: the model grows
    n + 1
}

/// QUARRY-PIN — the FILE MANAGER's permanent tile, and the dock's first PINNED APP.
///
/// Peter's direction, 2026-08-17: Quarry is *"pinned to the left side of the taskbar/dock so it opens
/// like Mac's Finder"*. So this one PREPENDS rather than appends — Finder is the leftmost tile on
/// macOS and the ask names that position specifically — and it is applied after [`pin_shell`] so the
/// settled strip reads `[quarry] [live windows…] [shell]`, which is the macOS order (leftmost pinned
/// app, switcher in the middle, the permanent tail on the right).
///
/// ### This does not make the dock a launcher
///
/// The module header's ruling stands and is not being quietly reversed: there is exactly one launch
/// path in this kernel (the shell's program source / `bg`) and this adds no second one. Quarry is not
/// a program — it is a KERNEL-OWNED window, the same class of furniture as the console window, and
/// this tile is its REOPEN route for exactly the reason [`pin_shell`] is the shell's: a window an
/// operator can close and cannot call back is a window they have lost. When Quarry is LIVE its real
/// row is dock-addressable (kernel owners are), so the model is unchanged and no pin is added — the
/// pin exists only while it is closed, precisely as the shell's does.
///
/// Returns the new count. Applied by every reader of the model — [`compose`], [`press_at`],
/// [`strip_rect`] — so painter, router and occlusion registry cannot disagree about the tile count.
#[cfg(feature = "quarry")]
fn pin_quarry(rows: &mut Model, n: usize) -> usize {
    // PINCOUNT — the condition lives ONCE (`pin_quarry_wanted`, this file's tail); this is its only
    // mutator, and `pins_applied` folds the same predicate for the two count-only readers.
    if !pin_quarry_wanted(n, &|o| rows[..n].iter().any(|r| r.owner_asid == o)) {
        return n;
    }
    let mut e = wm::DockEntry::empty();
    e.id = QUARRY_PIN_ID;
    e.owner_asid = crate::video::quarry::OWNER;
    e.title[..6].copy_from_slice(b"quarry");
    e.title_len = 6;
    // Closed => OFF the panel, so the pip takes the minimised ink, the same honest read a parked
    // window gives. `pin_shell`'s rule, unchanged.
    e.visible = false;
    e.focused = false;
    // Prepend: shift the scanned rows right by one and take slot 0. Bounded by `n < MAX_WINDOWS`
    // above, so the shift can never write past the array.
    rows.truncate(n); rows.insert(0, e); // WINDOWCAP-2: prepend into a growable model
    n + 1
}

#[cfg(not(feature = "quarry"))]
#[inline(always)]
fn pin_quarry(_rows: &mut Model, n: usize) -> usize {
    n
}

/// STRIPFACTOR — the tenant's registry hook: **the dock's rect on this panel, or `None`.**
///
/// Registered as [`strip::TENANTS`]`[strip::DOCK_SLOT]`, so this is what `wm::erase_clip` reads. It
/// is [`Layout::for_panel`] and nothing else — the dock's one source of tile arithmetic, reached
/// through the tile count [`wm::dock_scan`] reports — which is the same expression the erase clip
/// used to inline. The dock is unconditionally PRESENT (there is no disable for it: it is the
/// console's only way back), so `None` here means only that the panel cannot host it.
pub fn strip_rect(pw: usize, ph: usize) -> Option<strip::Rect> {
    if super::look::is_softy() { return super::softy::taskbar::rect(pw, ph); } let mut tiles = ModelBuf::take(); // SOFTY (B629): under the Softy look this tenancy hosts the taskbar band; LINE-NEUTRAL fold, code first
    // A zero rect asks the damage question nothing; only the tile count is wanted here.
    let (n, _) = wm::dock_scan(&mut tiles, (0, 0, 0, 0));
    // PINCOUNT — the registry must report the strip the painter will paint, pinned tiles included,
    // and it wants the COUNT and nothing else — so it asks for the count rather than assembling the
    // pinned model. `pins_applied` is the ONE definition of that arithmetic: the same four pins, in
    // the same order, under the same per-pin `n < MAX_WINDOWS` cap `compose`'s chain applies.
    let n = pins_applied(n, |o| tiles[..n].iter().any(|r| r.owner_asid == o)) + thumb_copies_of(tiles[..n].iter().filter(|r| row_running(r) && !r.visible).map(|r| r.owner_asid)); // DOCK2 M6: the thumbnail copies
    Layout::for_glass(n, pw, ph).map(|l| l.rect())
}

/// What the dock last put on the panel — signature and rect, in the primitive's [`strip::Slot`].
/// The rect is read by [`compose`] to ask `wm` the damage question BEFORE it knows this pass's
/// layout; a stale rect is safe, because a layout change is also a signature change and repaints
/// regardless.
static SLOT: strip::Slot = strip::Slot::new();

/// The window id whose tile is held down, or `wm::WIN_NONE`. Cleared by the raise that follows.
static PRESSED: AtomicU32 = AtomicU32::new(wm::WIN_NONE);

/// Cost ledger — the primitive's [`strip::Ledger`]. Not `witness`-gated: the metal image is built
/// WITHOUT `witness`, and a performance claim that is absent from the only artifact that matters is
/// not a claim.
static LEDGER: strip::Ledger = strip::Ledger::new();

/// The dock's own vocabulary, appended to the ledger's common terms so the line is unchanged.
static PRESSES_N: AtomicU64 = AtomicU64::new(0);
static RAISES: AtomicU64 = AtomicU64::new(0);
static UNHIDES: AtomicU64 = AtomicU64::new(0);

/// CLICK-BAND — what the LAST consumed press did, for the router's `band=dock` witness line (the
/// crystal's `PRESS_OUTCOME` twin; see `crystal.rs`). Written by every consuming arm of
/// [`press_at`], read by [`last_press_outcome`] immediately after the call on the same task.
static PRESS_OUTCOME: AtomicU64 = AtomicU64::new(0);
const DOCK_OUT_BACKGROUND: u64 = 1; const DOCK_OUT_LAUNCH_PIN: u64 = 6; // DOCKPIN — a table app's pin tile posted a launch

const DOCK_OUT_LAUNCH_SHELL: u64 = 2;
const DOCK_OUT_RAISE: u64 = 3; const DOCK_OUT_LAUNCH_CONSOLE: u64 = 4; #[cfg(feature = "quarry")] const DOCK_OUT_OPEN_REQUESTED: u64 = 5; // APPPIN — one outcome word per pinned app, so the router's `band=dock` witness tells a console launch from a shell launch. DOCKPRESS (rmbp-ledger B129, the finding QUARRYCLICK handed on rather than took) — **the QUARRY PIN needs a FIFTH word, and none of the four above can be borrowed.** Measured on `~/unaos-bench/scratch/rmbp-0915/quarryclick-logs/serial-caps.log`: line 2058 `[dock] press at (424,762) tile=0/5 quarry=pin -> open requested` and line 2059, ONE LINE UNDER IT, `[clickroute] press at (424,762) band=dock -> launch-console deliver=0`. The router's CLICK-BAND witness and the dock's own line disagree about the SAME press, because the `QUARRY_PIN_ID` arm in [`press_at`] returns consumed WITHOUT writing `PRESS_OUTCOME` — so [`last_press_outcome`] hands back whatever the previous consumed press left, and on that capture the previous one was the CONSOLE pin at (640,762) (line 1798, `-> launch-console`). A STALE word, not a wrong constant: the arm launches nothing (`post_launch` is never called), raises nothing, and is not the dock's background, so each of the four is a different lie about it, and `none` would read as "no arm consumed this press" when an arm did. `quarry`-gated, and the gate is the arm's own, so the DEFAULT image — the one `./arroyo knoboff` measures — gains no byte. ⚠ FOLDED onto this const line, onto the match arm below and onto the arm's existing `request_open()` call; CODE BEFORE COMMENT (LEDGER P7), line count unchanged.

/// CLICK-BAND — the last consumed press's outcome, as the witness word.
pub fn last_press_outcome() -> &'static str {
    match PRESS_OUTCOME.load(Ordering::Relaxed) {
        DOCK_OUT_BACKGROUND => "background",
        DOCK_OUT_LAUNCH_SHELL => "launch-shell", DOCK_OUT_LAUNCH_CONSOLE => "launch-console", #[cfg(feature = "quarry")] DOCK_OUT_OPEN_REQUESTED => "open-requested", // DOCKPRESS — the word is the dock's OWN sentence, hyphenated to this witness's vocabulary: `[dock] … quarry=pin -> open requested` becomes `band=dock -> open-requested`, so the two adjacent lines now say the same thing about the same press and a reader needs neither to interpret the other.
        DOCK_OUT_RAISE => "raise", DOCK_OUT_LAUNCH_PIN => "launch-pin",
        _ => "none",
    }
}
/// WCK5 — **passes in which a window had painted over the strip.** The repaint this arc is removing.
///
/// `paints` conflates the two damage conditions: a MODEL change (a window opened, closed, was renamed
/// or changed focus — a repaint the dock owes and always will) and a CLOBBER (a window blit published
/// over the strip, so the strip has to put itself back). During a sustained drag the model does not
/// change at all, so before WCK5 every paint of a drag was a clobber and the strip was being redrawn
/// at motion rate — Peter's "it goes away dragging any window", from the panel's own ledger.
///
/// `occclip_dock_px` proves the withholding on a `witness` build; this proves the CONSEQUENCE on the
/// metal image, which is built without `witness` and is the only artifact the symptom was ever seen
/// on. Deliberately counted at the damage question rather than at the paint, so it stays readable
/// when a model change and a clobber coincide.
static CLOBBERS: AtomicU64 = AtomicU64::new(0);

/// The dock's tail on every ledger line: the WCK5 clobber count, presses, and what they did. A macro
/// rather than a function because `format_args!` borrows its arguments and the result cannot outlive
/// the call.
///
/// STRIPFACTOR × WCK5 — `clob=` is dock-specific (WCK5's "a window painted over the strip" counter)
/// and rides the tail rather than the primitive's common terms, because the menu bar has no such
/// counter and a shared field would print a meaningless `clob=0` for it. It moved from between
/// `paints=` and `rate=` (WCK5's inline `serial_println!`) to the tail when the rollup folded onto
/// `strip::Ledger`; no spec pins its position, so the reconciliation is a field reorder the analyzer
/// and the FORBIDs (which match `clob=` anywhere) do not see.
macro_rules! dock_tail {
    () => {
        format_args!(
            "clob={} presses={} raises={} unhides={}",
            CLOBBERS.load(Ordering::Relaxed),
            PRESSES_N.load(Ordering::Relaxed),
            RAISES.load(Ordering::Relaxed),
            UNHIDES.load(Ordering::Relaxed)
        )
    };
}

/// FNV-1a 64 over the tile model — the whole "has anything changed?" test, reduced to one integer.
///
/// Everything the painter reads goes in: the window id, the owner, the caption bytes, the
/// visible/focused bits, the pressed id, and the layout (which folds in the panel geometry and the
/// glyph budget). A field the painter uses and this hash omits is a field whose change would leave a
/// stale strip on the panel, so the two lists are the same list on purpose.
fn signature(e: &[wm::DockEntry], l: &Layout, pressed: u32) -> u64 {
    // STRIPFACTOR — the same FNV-1a 64, from the primitive, over the same fields in the same order.
    let mut h = strip::FNV_BASIS;
    for v in [
        l.x as u64, l.y as u64, l.w as u64, l.h as u64,
        l.n as u64, l.tile_w as u64, l.glyphs as u64, pressed as u64, l.overflow as u64, // WINDOWCAP-2
    ] {
        h = strip::fnv1a_u64(h, v);
    }
    for r in e {
        for k in 0..4 {
            h = strip::fnv1a(h, ((r.id >> (k * 8)) & 0xFF) as u8);
        }
        h = strip::fnv1a_u64(h, r.owner_asid);
        h = strip::fnv1a(h, r.visible as u8);
        h = strip::fnv1a(h, r.focused as u8);
        h = strip::fnv1a(h, r.title_len as u8);
        for &b in r.title[..r.title_len.min(wm::MAX_TITLE)].iter() {
            h = strip::fnv1a(h, b);
        }
    }
    // A zero signature means "nothing painted"; fold it away so a real model can never collide with
    // the empty state.
    strip::seal(h)
}

// ---------------------------------------------------------------------------
// The composite seam
// ---------------------------------------------------------------------------

/// **The dock's whole per-composite cost.** Called from `wm::composite_once` at the tail of every
/// pass, AFTER the window loop and BEFORE the cursor tail.
///
/// Returns `true` iff it painted, in which case the caller owes the sprite a `Repaint` tail — this
/// function has already taken the arrow off the panel.
///
/// The quiet path is one `wm::dock_scan`, one hash and a compare. See the module header.
pub fn compose() -> bool {
    if super::look::is_softy() { return vacate_off() | super::softy::taskbar::compose(); } let t0 = crate::arch::now_cycles(); wm::desktop::hover_track(); // DESKTOPCRAFT (B631): the Una disc group's hover, once per pass (Softy's twin is the taskbar's). SOFTY (B629): the taskbar paints in the dock's place (the dock's own pixels vacated once); LINE-NEUTRAL fold, code first
    let mut rows = ModelBuf::take();
    // Ask `wm` for the tile model AND the damage question in ONE table scan: "were any of the
    // windows that intersect the strip I last painted damaged in the pass that just ran?"
    let (n, clobbered) = wm::dock_scan(&mut rows, SLOT.rect()); dp_refresh(&rows, n); // DOCKPIN — learn which owners are the table's ring-3 apps BEFORE the pins read `present`.
    // SHELLPIN — the permanent shell tile, appended before the signature so a shell close (the row
    // vanishing, the pin appearing) is a MODEL change and repaints on its own.
    let n = pin_console(&mut rows, n); let n = pin_shell(&mut rows, n); // CONSOLEPIN — the CONSOLE window's own reopen tile, applied FIRST so the settled strip reads `[quarry] [live rows…] [console] [shell] [pulse]`: the console's pin sits where its live row sat, immediately left of the permanent shell tail. Permanent since APPPIN (R49): the console is a pinned app and its tile is always on the strip. Folded, not added — PARITY.md §5.3.
    // QUARRY-PIN — after the shell pin, and PREPENDING (see `pin_quarry`): the settled strip is
    // `[quarry] [live windows…] [shell]`, the macOS order Peter's direction names.
    let n = pin_quarry(&mut rows, n); let n = pin_pulse(&mut rows, n); settle(&mut rows, n, true); pins_census_once(&rows, n); // QUARRYDOCK — the pin census, ONCE, on the settled model this line just produced: the flight-8 capture's 287 `[dock]` lines could not say whether the image carried a Quarry tile at all, and the only wire answer was another subsystem's `APPQUIT: app=quarry not compiled`. See the QUARRYDOCK block at this file's tail for why the latch is spent on the first NON-EMPTY strip and why `quarry_compiled=` is a separate field. ⚠ FOLDED onto this line rather than added below it, code BEFORE comment — PARITY.md §5.3. // A30 — the pulse instrument's reopen tile, APPENDED after the shell's so the settled strip reads quarry, live rows, shell, pulse. A no-op unless `pulsewin::ever_armed()`, i.e. on every desktop that never had the window. Folded, not added — PARITY.md §5.3. DOCKID — the model is SETTLED here and only here: reconcile the tile registry against the assembled model (the one mutating call in the block, so the registry has exactly one writer), then sort into strip order. Ordering is what render11's defect was — `[dock] press … tile=4/5 pulse=pin` and `tile=4/5 win=8` one pixel apart, because reopening the furniture teleported win 8's tile from index 1 to index 4. See the DOCKID block at this file's tail. ⚠ FOLDED onto this line rather than added below it — PARITY.md §5.3.
    // WCK5 — one relaxed add on the pass that was clobbered, and nothing at all on the quiet pass.
    if clobbered {
        CLOBBERS.fetch_add(1, Ordering::Relaxed);
    }
    let (pw, ph) = {
        // LOCKFIX B1 — WAS `let fb = *super::WRITER.lock();` plus a separate `is_ready` arm. `compose` is the dock's PRESENT TAIL and runs MASKED inside `wcg`'s composite chain, where the WEDGE-8 rule forbids waiting: a masked waiter can neither be preempted nor take a timer tick, so a contended blocking acquire here is the F4 death outright. `panel_snapshot` is LOCKFIX's PAINT-path door (`video/mod.rs`) and leaves the uncontended path byte-for-byte what it was — it still BLOCKS when interrupts are ENABLED, exactly as this line always did, and only `try_lock`s when masked. `.filter(is_ready)` folds the old readiness arm into the same `else`, so BOTH refusals (panel held, surface unready) take the arm the unready case has always taken and the two stay indistinguishable to every caller, which they already were. No counter and no print is added — LAWS §1(e) on per-pass witnesses; the effect a reader can see is the one this pass already had on a decline: nothing painted, signature unmatched, next composite repaints. ⚠ LINE-NEUTRAL: 5 lines out, 5 in.
        let Some(fb) = super::panel_snapshot().filter(|f| f.is_ready()) else {
            LEDGER.pass(crate::arch::now_cycles().saturating_sub(t0));
            return false;
        };
        (fb.width(), fb.height())
    };
    let layout = Layout::for_glass(n, pw, ph); // DOCK2: `None` while auto-hidden
    let pressed = PRESSED.load(Ordering::Acquire);
    let mnu = layout.as_ref().and_then(|l| menu_geo(l, &rows[..n], Some((pw, ph)))); // DOCKRUN — the open menu's geometry (and hover), or None.
    group_witness(&rows[..n]); // DOCK2: `[dock] group …` on a change
    let sig = match layout {
        Some(l) => signature(&rows[..n], &l, pressed),
        None => 0,
    };
    let sig = match mnu { Some(g) => strip::fnv1a_u64(strip::fnv1a_u64(sig, g.mx as u64 + 1), (g.hover as u64) << 8 | g.keep as u64), None => sig };
    let sig = if sig == 0 { 0 } else { strip::seal(strip::fnv1a_u64(sig, dock2_sig() ^ craft_hover(layout.as_ref(), pw, ph))) }; // DESKTOPCRAFT (B631): the hovered tile is part of what was painted. DOCK2: Trash state, launch pulse phase
    let painted_sig = SLOT.sig();
    LEDGER.pass(crate::arch::now_cycles().saturating_sub(t0));

    // The ledger reaches the METAL image, or it is not a performance claim.
    //
    // `rollup` is not `witness`-gated, but a function with no caller outside `witness` is not in the
    // artifact either — the linker drops it and the claim evaporates exactly where it matters. So the
    // live emitter is HERE, on the path every pass takes, rate-limited by the primitive's `tick`.
    // Cost on a pass that does not print: one relaxed load and a compare.
    LEDGER.tick("dock", dock_tail!());

    // The two damage conditions, and nothing else. Note the ordering: a signature that MATCHES and a
    // pass that did not touch the strip is the common case and returns here having read no pixel.
    if sig == painted_sig && !clobbered {
        return side_menu_pass(layout.as_ref(), mnu, &rows[..n]); // DOCK2: a side dock's menu is its own rect, kept on top every pass
    }
    // THE STRIP OWES ITS OWN VACATED PIXELS. `wm::erase` cleans the boxes of WINDOWS; the dock is not
    // a window and no other painter knows its rect, so a strip that shrinks (a window closed, so the
    // tiles are fewer and the strip is narrower) or goes away entirely (the last window closed) would
    // leave its old ends standing on the panel until something else happened to paint over them. The
    // rule is the one `wm::close` follows: erase what you vacate, in the same pass, through the same
    // staged path.
    let old = SLOT.packed();
    let mb = mnu.map_or(0, |g| g.band); let new = strip::pack_rect(layout.map(|l| ext_rect(&l, mb)));
    let vacated = if old != 0 && old != new { Some(strip::unpack_rect(old)) } else { None };

    let Some(l) = layout else {
        SLOT.clear();
        return match vacated {
            // TEARSCOPE — `strip::vacate` IS `strip::erase_rect` plus the census; it returns exactly
            // what the erase returned and this arm behaves as it did. `owed=false`: the slot was
            // cleared above, so a declined erase is a span nothing comes back for.
            Some(v) => { strip::settle("dock", None); gone_note(v, if autohide() { "autohide" } else { "unhostable" }); strip::vacate_by("dock", v, None, false, "dock::compose", if autohide() { "autohide" } else { "unhostable" }) } // B74: pay any owed vacate first
            None => false,
        };
    };

    let t1 = crate::arch::now_cycles(); strip::settle("dock", Some(ext_rect(&l, mb))); // B74: a vacate that declined on an earlier pass is retried here, before this pass's own
    thumbs_refresh(&l, &rows[..n]); // DOCK2: the minimised tiles' surfaces, sampled once per repaint
    // DOCKGONE (B498) — PAINT FIRST, then vacate only the ENDS the new strip no longer owns
    // (`strip::vacate_by` erases `old` minus `old ∩ new`, never a pixel this paint just laid). WAS: erase
    // the whole old box, then paint — and a paint that declined (a contended panel/scratch `try_lock`,
    // composites run masked) left the strip flat with nothing owing it a pass: flight 27's "the taskbar
    // disappeared". A declined paint now vacates NOTHING (the old strip stays on the glass, the slot keeps
    // the old rect so the next pass retries both) and arms `PASS_OWED`, which `dock2_service` takes.
    if !paint(&l, &rows[..n], pressed, mnu) {
        gone_paint_declined(vacated.is_some());
        return false;
    }
    PAINTS.fetch_add(1, Ordering::Relaxed);
    if let Some(v) = vacated {
        // TEARSCOPE — `owed=false` because `SLOT.store` below re-publishes this tenant's rect whatever the
        // erase returned; a decline is remembered by `strip` and paid by `settle` on a later pass.
        strip::vacate_by("dock", v, Some(ext_rect(&l, mb)), false, "dock::compose", "shrink");
    }
    LEDGER.paint(
        crate::arch::now_cycles().saturating_sub(t1),
        (l.w * l.h) as u64,
    );
    SLOT.store(sig, Some(ext_rect(&l, mb)));
    side_menu_pass(Some(&l), mnu, &rows[..n]);
    true
}

/// Paint the strip. Returns `false` without touching the panel if it could not (no scratch, or a
/// surface whose layout the row-run path does not cover).
///
/// The one framebuffer writer in this module, and it writes the way the subsystem's law requires:
/// compose a row in cached RAM, copy it out with one `blit`, clean the whole rect once at the end.
fn paint(l: &Layout, rows: &[wm::DockEntry], pressed: u32, mnu: Option<MenuGeo>) -> bool {
    // STRIPFACTOR — the whole body moved to `strip::paint`: the readiness and word4 checks, the
    // bounds check, the scratch `try_lock`, the cursor bracket, the per-row encode memo, the row
    // `blit` and the single `flush_rect`. This function is now the dock's row composer and nothing
    // else, which is exactly the split that lets a second tenant exist.
    let mb = mnu.map_or(0, |g| g.band);
    let under = if mb > 0 { super::crystal::sheet::Under::scan(rows) } else { super::crystal::sheet::Under::none() }; // MENUS2 (B652): the scene under the menu's band, scanned once per paint and only while a menu is open
    strip::paint("dock", ext_rect(l, mb), |out, j| if j < mb { menu_row(out, l, mnu, j, &under) } else { compose_row(out, l, rows, pressed, j - mb) })
}

/// Compose panel row `j` of the strip into `out[0..l.w]` as logical `0x00RRGGBB` colours.
///
/// Two halves, in this order: a field pass (strip face, keyline, bevel, tile faces, the indicator
/// pips, the cut corners), then the caption glyphs overlaid by index. The glyphs are an overlay
/// rather than a per-pixel test so the inner loop stays a handful of integer compares instead of a
/// scan over every tile's caption at every pixel.
///
/// **The curvature is paid for only where there IS curvature.** The first cut ran `corner_cut` — and
/// through [`edge_ring`], four more of them — at EVERY pixel of the strip, which measured at ~95
/// cycles a pixel and made the dock the most expensive thing in the pass by an order of magnitude. A
/// rounded rectangle is straight everywhere except inside `r` of a corner, so the row is laid down as
/// flat spans first and the two `STRIP_R`-wide end bands are patched per-pixel, and only on the
/// `2*STRIP_R` rows that have a corner in them at all. Same pixels, same shape; the shape test runs
/// `4 * (2*STRIP_R)^2` times per repaint instead of `5 * w * h`.
fn compose_row(out: &mut [u32], l: &Layout, rows: &[wm::DockEntry], pressed: u32, j: usize) { if craft_row(out, l, rows, pressed, j) { return; } // DESKTOPCRAFT (B631): the Una plate and tiles (`craft_row`, this file's tail); LINE-NEUTRAL fold, code first
    // The strip's material is anchored to the STRIP, not to the panel: index ceramic by the row's
    // offset inside the box, exactly as the window chrome indexes it by the row's offset inside the
    // window. The grain then belongs to the object.
    let face = ceramic::shade(theme::surface_window(), j);
    let line = ceramic::shade(theme::line_subtle(), j);
    // The row's interior colour: the top bevel hairline for the first `BEVEL` rows under the keyline,
    // the chrome face everywhere else.
    let fill = if j >= 1 && j < 1 + theme::BEVEL() { theme::surface_raised() } else { face };
    if j == 0 || j + 1 == l.h {
        for i in 0..l.w {
            out[i] = line;
        }
    } else {
        out[0] = line;
        out[l.w - 1] = line;
        for i in 1..l.w - 1 {
            out[i] = fill;
        }
    }
    // The corner bands — the only pixels whose membership is in question.
    if j < STRIP_R() || j + STRIP_R() >= l.h {
        for i in (0..STRIP_R()).chain(l.w - STRIP_R()..l.w) {
            if strip::corner_cut(i, j, l.w, l.h, STRIP_R()) {
                // The pixels the painter cuts out of the corners are filled with the DESKTOP, exactly
                // as `wm::paint_window` fills a window's cut head corners. Same rule, same colour,
                // and `Layout::contains` declines the same pixels so a press there falls through.
                out[i] = wm::DESKTOP_BG;
            } else if strip::edge_ring(i, j, l.w, l.h, STRIP_R()) {
                out[i] = line;
            }
        }
    }
    // Tiles.
    for (t, r) in rows.iter().enumerate().take(l.n) {
        let Some((tx, ty, tw, th)) = l.tile(t) else { continue };
        let (bx, by) = (tx - l.x, ty - l.y);
        // The indicator band: the PAD below the tile, inside the strip.
        if j >= by + th && j < by + th + PAD() {
            let d = IND_D();
            let px0 = bx + tw / 2 - d / 2;
            let py0 = by + th + (PAD() - d) / 2;
            let ink = if r.visible { theme::accent() } else { theme::line_strong() };
            for i in px0..(px0 + d).min(l.w) {
                if strip::in_disc(i, j, px0, py0, d) {
                    out[i] = ink;
                }
            }
            continue;
        }
        if j < by || j >= by + th {
            continue;
        }
        // The tile face — the material at the CONTROL gain (see the module header).
        let base = if r.id == pressed || dnd_app_lit(r.id) {
            theme::surface_sunken()
        } else {
            theme::surface_raised()
        };
        let tface = ceramic::shade_gain(base, j, ceramic::CONTROL_GAIN_Q16);
        // Same span-then-patch shape as the strip: the tile's straight middle is a flat run, and the
        // two `TILE_R` end bands are tested per-pixel only on the rows that actually have a corner.
        // A cut tile corner shows the STRIP's face — the tile is a slab lying ON the strip, so what a
        // cut corner reveals is what is behind it, not the desktop.
        let (lo, hi) = (bx.min(l.w), (bx + tw).min(l.w));
        let corner_row = (j - by) < TILE_R() || (j - by) + TILE_R() >= th;
        if !corner_row {
            for i in lo..hi {
                out[i] = tface;
            }
        } else {
            let mid0 = (bx + TILE_R()).min(hi);
            let mid1 = (bx + tw - TILE_R()).max(mid0).min(hi);
            for i in lo..mid0 {
                if !strip::corner_cut(i - bx, j - by, tw, th, TILE_R()) {
                    out[i] = tface;
                }
            }
            for i in mid0..mid1 {
                out[i] = tface;
            }
            for i in mid1..hi {
                if !strip::corner_cut(i - bx, j - by, tw, th, TILE_R()) {
                    out[i] = tface;
                }
            }
        }
        if crate::fs::appres::dock_icon_row(out, l.w, r.id, &r.title[..r.title_len.min(r.title.len())], bx, by, tw, th, j) { continue; } // APPRES (B398): the app's icon owns the tile; a tile naming no known program keeps its caption. // The caption, overlaid. Vertically centred in the tile, left-padded by one `PAD`, and
        // truncated to the layout's glyph budget — the budget the layout SIZED the tile from, so the
        // text can never overrun the box it is in.
        let ty0 = by + (th - CELL_H()) / 2;
        if j < ty0 || j >= ty0 + CELL_H() {
            continue;
        }
        let sy = j - ty0;
        let ink = if r.focused {
            theme::text_primary()
        } else {
            theme::text_secondary()
        };
        // FONT (GR27) — the shared anti-aliased face, alpha-composited over the tile face the row
        // loop above just painted (a RAM scratch row, so the blend's read is cached). Regular
        // weight: a dock label is a secondary surface beside the caption and the bar.
        let mut ob = [0u8; 8]; let (cap, cap_len) = if l.is_overflow(t) { let k = overflow_label(l.overflow, &mut ob); (&ob[..], k) } else { (&r.title[..], r.title_len) }; // WINDOWCAP-2: the right-edge group reads `+<k>`
        let cols = super::text::fit(&cap[..l.glyphs.min(cap_len)], false, FACE, l.glyphs * FACE.cell_w()); // KERNELFONT: whole glyphs inside the tile's budget
        super::text::draw_row(out, l.w, &cap[..cols], bx + PAD(), sy, ink, false, FACE);
    }
    dock2_overlay(out, l, rows, j); // DOCK2 (B394): separator, thumbnails, the Trash glyph, the launch pulse
}

// STRIPFACTOR — `edge_ring` moved to `strip::edge_ring`, which takes the radius as an argument
// rather than closing over this module's `STRIP_R`. Same four probes, same order, same result for
// the dock's radius; a flush tenant passes 0 and pays one compare.

// ---------------------------------------------------------------------------
// The press seam
// ---------------------------------------------------------------------------

/// **Route a press at a panel point.** Returns `true` iff the DOCK consumed it.
///
/// Called from the head of `wc_click_route_at`'s press edge, ahead of every window arm, because the
/// dock is composited ON TOP of the window layer: a point the dock covers is a point the operator can
/// see the dock at, and `wm::hit_test` — which knows nothing of this strip — would otherwise hand it
/// to the window underneath. That is the fall-through this ordering forbids.
///
/// On a TILE it does exactly what the router's own raise arm does, through the same two primitives
/// and in the same order (`user_input_set_active`, then `wm::focus_changed`) — no second focus
/// mechanism is invented here. `focus_changed` is what makes this a RESTORE: it takes a fresh `z` off
/// the same monotonic allocator for every window the owner has, which lifts a row that was sitting
/// below `SHELL_Z` back over the shell, and it publishes the owner's UNHIDE to the syscall layer,
/// which is the wake edge a parked vug needs. One gesture, both halves.
///
/// A kernel-owned row (the panel console) hands the KEYBOARD to the shell instead of to a program
/// with no input ring — the rule the router's furniture arm already states.
pub fn press_at(x: i32, y: i32) -> bool {
    if super::look::is_softy() { return super::softy::taskbar::press_at(x, y); } if x < 0 || y < 0 { // SOFTY (B629): the taskbar's press arm in the dock's place; LINE-NEUTRAL fold, code first
        return false;
    }
    let (px, py) = (x as usize, y as usize);
    let mut rows = ModelBuf::take();
    let (n, _) = wm::dock_scan(&mut rows, (0, 0, 0, 0)); dp_refresh(&rows, n);
    // SHELLPIN — the router routes over the same pinned model the painter drew.
    let n = pin_console(&mut rows, n); let n = pin_shell(&mut rows, n); // CONSOLEPIN — the CONSOLE window's own reopen tile, applied FIRST so the settled strip reads `[quarry] [live rows…] [console] [shell] [pulse]`: the console's pin sits where its live row sat, immediately left of the permanent shell tail. Permanent since APPPIN (R49): the console is a pinned app and its tile is always on the strip. Folded, not added — PARITY.md §5.3.
    // QUARRY-PIN — after the shell pin, and PREPENDING (see `pin_quarry`): the settled strip is
    // `[quarry] [live windows…] [shell]`, the macOS order Peter's direction names.
    let n = pin_quarry(&mut rows, n); let n = pin_pulse(&mut rows, n); settle(&mut rows, n, false); // A30 — the pulse instrument's reopen tile, APPENDED after the shell's so the settled strip reads quarry, live rows, shell, pulse. A no-op unless `pulsewin::ever_armed()`, i.e. on every desktop that never had the window. Folded, not added — PARITY.md §5.3. DOCKID — the ROUTER routes over the order the painter painted. `reconciling=false`: this is the click path, and the registry's writer is `compose` alone (LOCKFIX's rule for this router — it allocates nothing and takes no panel lock), so this is a pure sort over the published ranks. ⚠ FOLDED onto this line — PARITY.md §5.3.
    let (pw, ph) = {
        let fb = *super::WRITER.lock();
        if !fb.is_ready() {
            return false;
        }
        (fb.width(), fb.height())
    };
    let Some(l) = Layout::for_glass(n, pw, ph) else {
        return false;
    };
    if !l.contains(px, py) {
        return false;
    }
    PRESSES_N.fetch_add(1, Ordering::Relaxed);
    let Some(t) = l.tile_at(px, py) else {
        PRESS_OUTCOME.store(DOCK_OUT_BACKGROUND, Ordering::Relaxed);
        serial_println!("[dock] press at ({},{}) -> strip tiles={} raised=none", x, y, n);
        return true; // the dock's own background: consumed, raises nothing.
    };
    if l.is_overflow(t) { return overflow_press(x, y, t, &rows[t..n]); } // WINDOWCAP-2 (R90): the `+<k>` group lists the rest
    let r = rows[t]; crate::video::lag::launch_routed(); // GLASSLAG M1 (B370): a tile press is a launch, an open request or a raise.
    if r.id == TRASH_PIN_ID { return trash_press(x, y, t, n); } if shift_new_press(&r, x, y, t, n) { return true; } // DOCK2 (B394): the Trash opens in Quarry. ONEINSTANCE (B734): Shift on a running program's tile launches ANOTHER copy (new=1), file tail; LINE-NEUTRAL fold, code before this line's first `//`
    if pin_press_defer(&r, x, y) { return true; } // DOCK2 M6: a pin launches on RELEASE (a moved press is a drag)
    reorder_arm(&r); launch_arm(&r); // DOCK2: an app-band tile can be dragged to a new place; a pin press starts the launch pulse
    // APPPIN — a PIN tile names no row: nothing to raise, nothing to focus yet. POST a launch for the
    // app it names and consume the press; the body that owns that app's instance drains the post on
    // its next pass and mints a fresh window through the app's own mint seam (see the header). Focus
    // hand-back (`user_input_set_active(0)`) happens at the launch itself, keyed to the NEW window.
    // QUARRY-PIN — the file manager's tile names no row while it is closed. LATCH the open rather
    // than performing it: this runs inside a click router, and Quarry's open READS DIRECTORIES —
    // `crate::video::quarry::service()` drains the latch from the arch's input-drain task, which is
    // where a volume read belongs. Consumed either way, so the press never falls through to a window.
    #[cfg(feature = "quarry")]
    if r.id == QUARRY_PIN_ID {
        PRESS_OUTCOME.store(DOCK_OUT_OPEN_REQUESTED, Ordering::Relaxed); crate::video::quarry::request_open(); // DOCKPRESS — **THE STORE THIS ARM NEVER MADE, and it goes BEFORE the latch, not after.** Every other consuming arm of this function writes `PRESS_OUTCOME` (background, the two app pins, the raise tail); this one did not, so the router's `band=dock` word was the PREVIOUS consumed press's for the whole of the Quarry gesture — `launch-console` on the capture this row was measured from. Written ahead of `request_open()` for the same reason SERIALDOOR's `note_origin` goes ahead of its `push_event` (`drivers/xhci/ftdi.rs:705`): the latch is drained by `quarry::service()` on the arch's input-drain task, which can be running on another core the instant this store's cache line is visible, and the router reads the word on ITS task straight after `press_at` returns — a store after the latch is a word that can be read stale by exactly the reader it exists for. Writing first can only ever be early, and early is harmless: the arm below returns `true` unconditionally, so a word written here is always a word this press earned. ⚠ FOLDED onto the existing call, CODE BEFORE COMMENT (LEDGER P7).
        serial_println!(
            "[dock] press at ({},{}) tile={}/{} quarry=pin -> open requested",
            x, y, t, n
        );
        return true;
    }
    if r.id == PULSE_PIN_ID { crate::video::pulsewin::arm(); serial_println!("[dock] press at ({},{}) tile={}/{} pulse=pin -> rearmed (render pass opens it)", x, y, t, n); return true; } // A30 — the pulse instrument's pinned tile. Unlike Quarry's this needs no latch and no deferral: `pulsewin::arm()` is two release stores and touches no device, and `service()`'s open arm on the next render pass is what actually mints the window — the same split that keeps the create on the compositor's own core (see that arm's readback). So the router re-arms and is done, and the press is consumed so it never falls through to a window beneath.
    if let Some(i) = dp_pin_index(r.id) { PRESS_OUTCOME.store(DOCK_OUT_LAUNCH_PIN, Ordering::Relaxed); let how = dp_launch(i); serial_println!("[dock] press at ({},{}) tile={}/{} app={} -> launch {}", x, y, t, n, DP_PINS[i].name, how); return true; } // DOCKPIN — the table apps' pin tiles (activity, settings, editor): one arm, `dp_launch` is the seam.
    let app = if r.id == CONSOLE_PIN_ID {
        Some((PinnedApp::Console, DOCK_OUT_LAUNCH_CONSOLE))
    } else if r.id == SHELL_PIN_ID {
        Some((PinnedApp::Shell, DOCK_OUT_LAUNCH_SHELL))
    } else {
        None
    };
    if let Some((app, out)) = app {
        PRESS_OUTCOME.store(out, Ordering::Relaxed);
        post_launch(app);
        serial_println!(
            "[dock] press at ({},{}) tile={}/{} app={} -> launch",
            x, y, t, n, app.word()
        );
        return true;
    }
    PRESS_OUTCOME.store(DOCK_OUT_RAISE, Ordering::Relaxed); lp_arm(t, r.owner_asid);
    let was_hidden = !r.visible;
    PRESSED.store(r.id, Ordering::Release);
    if crate::video::wm::is_kernel_owner(r.owner_asid) {
        focus_set(0);
    } else {
        focus_set(r.owner_asid);
    }
    let wgen = wm::winid_gen(r.id); // DOCKID — the OTHER half of the tile's identity, taken from the scan this press routed over and re-checked below: a close-and-recycle between the scan and the raise must not let this press land on the window that took the slot.
    wm::focus_changed(r.owner_asid);
    // DOCKID — and then THIS window, specifically. `focus_changed` is keyed by ASID and raises every
    // window the owner has, deliberately; a tile names ONE window, so with two windows under one owner
    // the topmost after the raise was whichever row sat later in the table, not the one pressed. See
    // `wm::raise_one`. Gated on the generation: a stale tile raises NOTHING rather than the wrong thing.
    let raised_one = wm::winid_gen(r.id) == wgen && wm::raise_one(r.id);
    PRESSED.store(wm::WIN_NONE, Ordering::Release);
    RAISES.fetch_add(1, Ordering::Relaxed);
    if was_hidden {
        UNHIDES.fetch_add(1, Ordering::Relaxed);
    }
    let now_visible = wm::info(r.id).map(|i| i.z > wm::shell_z()).unwrap_or(false);
    serial_println!(
        "[dock] press at ({},{}) tile={}/{} win={} owner={:#x} was_hidden={} -> raised={} unhid={}",
        x, y, t, n, r.id, r.owner_asid, was_hidden, now_visible,
        was_hidden && now_visible
    );
    // DOCKID — the IDENTITY witness, beside the geometry one above: which tile, which window, which
    // generation, and whether THAT window was brought forward. `raised=no` is the honest reading for a
    // tile whose window went away under the press, and it is a reading the older line cannot produce —
    // it reports `raised=` from `z > shell_z()`, which a DIFFERENT window in the same slot satisfies
    // just as well.
    serial_println!(
        "[dock] press tile={}/{} -> win={} gen={} raised={}",
        t, n, r.id, wgen,
        if raised_one { "yes" } else { "no" }
    );
    true
}

// ---------------------------------------------------------------------------
// Witness
// ---------------------------------------------------------------------------

/// **What the dock cost, and what it drew.** One bounded line; the caller decides how often.
///
/// Deliberately NOT `witness`-gated, on `ceramic::witness`'s precedent: the metal image is built
/// without `witness`, and a cost claim absent from that artifact is not a claim.
///
/// `scan_cyc` is what EVERY composite pass pays for the dock existing (the model scan, the hash and
/// the compare). `paint_cyc` is what a repaint costs, and `paints/passes` is the repaint RATE — the
/// number that says whether the strip is damage-driven or is quietly redrawing every frame. A dock
/// that repainted per frame would show `paints == passes`, so the claim is falsifiable from the wire.
pub fn rollup(scope: &str) {
    // STRIPFACTOR × WCK5 — the common terms come from the primitive's `Ledger`; the dock's own four
    // (WCK5's clobber count, presses, raises, unhides) are its tail. Every field WCK5's inline line
    // carried survives — `clob=` moved from between `paints=` and `rate=` to the tail, which no spec
    // pins.
    LEDGER.rollup("dock", scope, dock_tail!());
}


/// DOCK fixture — **a minimised window is restorable, and the tile that restores it is the tile the
/// painter drew.**
///
/// Five legs, each able to FAIL on its own:
///
/// ### CONSOLEWIN — the restored window is KERNEL FURNITURE, and that is what this fixture is for
/// The third row carries a reserved kernel owner rather than an ordinary ASID. It is the same row
/// legs 1-4 already minimised and brought back, so the shape of the fixture is unchanged; what
/// changes is that the claim now covers the one window whose reversibility has no other route.
/// `<TAB>` cannot restore a parked console — x86's `focus_ring_apps` filters the reserved band out
/// of the focus rotation — so the dock IS the console's way back, and `wm::minimise`'s standing
/// precondition ("a control that hides a window with no way back is worse than an inert one") rests
/// on this leg for every kernel row. `wm::dock_scan` has included kernel-owned rows since the module
/// landed; what did not exist was a leg that would notice if that stopped being true.
///
/// It also means the row must be parked EXPLICITLY (see the `wm::minimise` call below): furniture is
/// exempt from the shell raise, so `focus_changed(0)` no longer puts it under, and the fixture uses
/// the gesture the operator's minimise disc actually calls.
///
/// 1. **the model** — three windows are minted (three distinct owners), `focus_changed(0)` pushes
///    every row below the shell, two raises bring two of them back, and the third is minimised. The
///    dock must report exactly THREE tiles, of which exactly ONE is not visible. A dock that
///    enumerated only the windows on the panel would report two here, which is the whole defect this
///    module exists to prevent — a minimised window with no way back.
/// 2. **geometry agreement** — the press point is TILE `k`'s centre as [`Layout`] computes it, and
///    `Layout::tile_at` must answer `k` for it. Painter and router share the accessor, so this leg
///    fails only if the accessor is internally inconsistent.
/// 3. **the restore** — a synthetic press at the HIDDEN window's tile centre must be CONSUMED, and
///    the window must come back: `z > shell_z()` where it was `<` before. This is the load-bearing
///    claim.
/// 4. **specificity** — the press must have raised THAT window and not merely raised something. The
///    other hidden-then-raised rows are checked by identity, so an off-by-one in `tile_at` (the
///    classic painter/router drift) fails here rather than passing by luck.
/// 5. **the miss** — a press one pixel ABOVE the strip must NOT be consumed. Without this leg the
///    module could consume the whole panel and still pass legs 1-4; with it, "the dock does not
///    swallow the desktop" is checked rather than asserted.
///
/// Self-cleaning: the three rows are closed and the focus state is restored. Runs on the real panel,
/// so it belongs after every one-shot per-window latch — the same ordering rule
/// `wm::hittest_selftest` states at its own call site.
#[cfg(feature = "witness")]
pub fn selftest() {
    let _imm = Immediate::on(); // DOCK2 M6: a fixture's pin press launches at once (no release follows)
    use core::sync::atomic::AtomicBool as OnceBool;
    static DONE: OnceBool = OnceBool::new(false);
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }

    // STRIPFACTOR — the STRIP battery runs as one battery, and the menu bar's fixture is driven from
    // here rather than from its own call site.
    //
    // ⚠ Stated plainly, because it is a compromise and not a design: the natural home is beside
    // `dock::selftest`'s own invocation in `arch/x86_64/syscall.rs`, and that file is owned by a
    // concurrent arc and outside this arc's lane. Driving it here buys the identical preconditions —
    // the same `witness` gate, the same real panel, the same "after every one-shot per-window latch"
    // ordering — at the cost of coupling two fixtures that are not otherwise related.
    //
    // It runs BEFORE this fixture mints its rows, deliberately: the bar's legs are about the registry
    // and the panel's edges, not about the window table, and running first means they cannot be
    // perturbed by three synthetic windows — nor skipped by the `SKIP` return below if the table is
    // full.
    //
    // ⚠ **FOR THE INTEGRATOR — re-seat this in `arch/x86_64/syscall.rs` once that lane frees.** The
    // canonical home is line ~15477 there, immediately after `crate::video::dock::selftest();`, as
    // its own statement: `crate::video::menubar::selftest();`. It belongs beside the dock's call, not
    // nested inside the dock fixture — the two fixtures are unrelated and this nesting is a lane
    // compromise, not a design. When moved, DELETE this call and this comment block; nothing in either
    // fixture depends on the coupling, and `menubar::selftest`'s own one-shot `DONE` latch makes the
    // move idempotent (a double-drive from a botched move runs once, not twice).
    super::menubar::selftest();
    // STRIPVAC — the vacate handback's fixture, seated here on the identical compromise the block
    // above documents (same `witness` gate, same real panel, same "after every one-shot per-window
    // latch" ordering) and ahead of this fixture's own rows for the same reason: its subject is the
    // strip PRIMITIVE's census, not the window table. It scores under the catch-all census slot, so
    // it cannot move the `tenant=dock` counters the legs below drive. ⚠ Re-seat it in
    // `arch/x86_64/syscall.rs` beside `crate::video::dock::selftest();` when that lane frees, exactly
    // as the menu bar's call above is owed; its own `DONE` latch makes the move idempotent.
    super::strip::vacate_selftest();

    /// Three 8x8 ARGB8888 surfaces in rodata — read-only, because the compositor only reads.
    static SURF: [[u32; 64]; 3] = [[crate::video::theme::fixture::BLUE; 64], [crate::video::theme::fixture::GREEN; 64], [crate::video::theme::fixture::RED; 64]];
    /// CONSOLEWIN — the THIRD owner is kernel FURNITURE, and it is the row leg 3 restores.
    ///
    /// It was an ordinary ASID (`0xD0C3`). The change is what makes this fixture the x86 witness for
    /// the arc's reopen claim, and it costs nothing: `w[2]` is already the row the legs minimise and
    /// bring back, so the only thing that moves is WHICH owner is being proved restorable.
    ///
    /// Why it has to be this row and not an extra fourth one: the console's route back is the only
    /// one in the system that `<TAB>` cannot serve — x86's `focus_ring_apps` filters the reserved
    /// band out of the focus rotation, so a parked kernel row is not in the ring at all. The dock is
    /// therefore not a convenience for it, it is the whole of its reversibility, and
    /// `wm::minimise`'s precondition ("a control that hides a window with no way back is worse than
    /// an inert one") rests on THIS leg for furniture. `dock_scan` includes kernel-owned rows by
    /// design and has since the module landed; what was missing was a leg that would notice if that
    /// stopped being true.
    ///
    /// Deliberately NOT `KERNEL_OWNER_CONSOLE`: the real console row carries that owner on a live
    /// x86 boot, and a fixture sharing it would make `owner_hidden` and every owner-scoped raise
    /// ambiguous between the operator's console and a synthetic 8x8 square. Any value in the
    /// reserved band satisfies `is_kernel_owner`, which is the arm under test.
    const OWNER_FURNITURE: u64 = wm::KERNEL_OWNER_BASE + 0x50;
    const OWNERS: [u64; 3] = [0xD0C1, 0xD0C2, OWNER_FURNITURE];
    const NAMES: [&[u8]; 3] = [b"dockA", b"dockB", b"dockC"];

    let saved_focus = focus_get();
    let mut w = [wm::WIN_NONE; 3];
    for k in 0..3 {
        w[k] = wm::create(
            OWNERS[k],
            SURF[k].as_ptr() as usize,
            core::mem::size_of_val(&SURF[k]),
            8,
            8,
            // STRIDE IS IN BYTES, not pixels — `create_inner`'s extent contract is
            // `w * 4 <= stride` and `h * stride <= surf_len`. 8 px * 4 B = 32 B a row, 8 rows = the
            // whole 256-byte surface.
            32,
            NAMES[k],
        );
    }
    if w.iter().any(|&i| i == wm::WIN_NONE) {
        serial_println!(
            ":: DOCK: fixture — table full, wins={:?} :: SKIP ::",
            w
        );
        for &i in w.iter() {
            if i != wm::WIN_NONE {
                wm::close(i);
            }
        }
        return;
    }

    // Every row below the shell, then bring TWO of the three back: w[2] stays minimised.
    wm::focus_changed(0);
    wm::focus_changed(OWNERS[0]);
    wm::focus_changed(OWNERS[1]);
    // CONSOLEWIN — **and w[2] is parked EXPLICITLY, because the shell raise no longer parks it.**
    //
    // `w[2]` is kernel furniture now, and furniture is exempt from the incidental hide: a shell raise
    // sweeping past it leaves it composited, which is the whole of the CLOSEISO fix and is asserted
    // by `wm::closeiso_selftest` leg 1. So the `focus_changed(0)` above — which used to be what put
    // this row under — does nothing to it, and legs 1 and 3 would be reading a VISIBLE row and
    // proving nothing.
    //
    // The fix is not to weaken the exemption, it is to use the gesture the arc actually wired: an
    // operator pressing this window's own minimise disc. `wm::minimise` is what that disc calls, and
    // it is a DELIBERATE park, which `wm::above_shell` honours for furniture where it ignores the
    // shell raise. The outcome token is asserted rather than discarded — `parked` means the row went
    // down AND its owner is hidden, so a `declined` or an `already` from a future guard that started
    // refusing kernel rows again fails here loudly instead of leaving legs 1-4 to fail obscurely.
    let park = wm::minimise(w[2]);
    let park_ok = park == "parked";

    // Leg 1 — the model. Ours are the three rows we just made; the live console/desktop rows are in
    // the table too, so the assertions are made about OUR ids rather than about the total.
    let mut rows = ModelBuf::take();
    let (n, _) = wm::dock_scan(&mut rows, (0, 0, 0, 0));
    // SHELLPIN — the fixture routes over the PINNED model, because the router does (the module's
    // founding law: painter and router share the accessor, and this fixture is what asserts it).
    // On a witness gate no KERNEL_OWNER_DESKTOP row exists (desktop_uefi never activates without a Kepler),
    // so the raw count is one tile short of the strip press_at lays out: every boundary shifts, the
    // probe centre lands off its tile — and can land ON the pin tile, latching a spurious reopen.
    let n = pin_console(&mut rows, n); let n = pin_shell(&mut rows, n); // CONSOLEPIN — the CONSOLE window's own reopen tile, applied FIRST so the settled strip reads `[quarry] [live rows…] [console] [shell] [pulse]`: the console's pin sits where its live row sat, immediately left of the permanent shell tail. Permanent since APPPIN (R49): the console is a pinned app and its tile is always on the strip. Folded, not added — PARITY.md §5.3.
    // QUARRY-PIN — after the shell pin, and PREPENDING (see `pin_quarry`): the settled strip is
    // `[quarry] [live windows…] [shell]`, the macOS order Peter's direction names.
    let n = pin_quarry(&mut rows, n); let n = pin_pulse(&mut rows, n); settle(&mut rows, n, false); // A30 — the pulse instrument's reopen tile, APPENDED after the shell's so the settled strip reads quarry, live rows, shell, pulse. A no-op unless `pulsewin::ever_armed()`, i.e. on every desktop that never had the window. Folded, not added — PARITY.md §5.3. DOCKID — the FIXTURE routes over the same order, or leg 2's `tile_at(centre of tile k) == Some(k)` would be checking a tile index the router never computes. ⚠ FOLDED onto this line — PARITY.md §5.3.
    let mine: [Option<usize>; 3] = [
        rows[..n].iter().position(|r| r.id == w[0]),
        rows[..n].iter().position(|r| r.id == w[1]),
        rows[..n].iter().position(|r| r.id == w[2]),
    ];
    let model_ok = mine.iter().all(|m| m.is_some())
        && mine[0].map(|i| rows[i].visible) == Some(true)
        && mine[1].map(|i| rows[i].visible) == Some(true)
        // THE leg: the minimised window is IN the model, and is marked as off the panel.
        && mine[2].map(|i| rows[i].visible) == Some(false);

    let (pw, ph) = {
        let fb = *super::WRITER.lock();
        (fb.width(), fb.height())
    };
    let layout = Layout::for_panel(n, pw, ph);

    // Legs 2-5.
    let (geom_ok, restore_ok, specific_ok, miss_ok, probe) = match (layout, mine[2]) {
        (Some(l), Some(k)) => {
            let (tx, ty, tw, th) = l.tile(k).unwrap_or((0, 0, 0, 0));
            let (cx, cy) = (tx + tw / 2, ty + th / 2);
            // Leg 2 — the accessor agrees with itself: the centre of tile k IS in tile k.
            let geom = l.tile_at(cx, cy) == Some(k) && l.contains(cx, cy);
            // The window is below the shell before the press, or leg 3 proves nothing.
            let below_before = wm::info(w[2]).map(|i| i.z < wm::shell_z()).unwrap_or(false);
            // Leg 3 — the synthetic press.
            let consumed = press_at(cx as i32, cy as i32);
            let back = wm::info(w[2]).map(|i| i.z > wm::shell_z()).unwrap_or(false);
            let restore = consumed && below_before && back;
            // Leg 4 — it raised THAT window: w[2] is now the topmost of the three.
            let z = |id| wm::info(id).map(|i| i.z).unwrap_or(0);
            let specific = z(w[2]) > z(w[0]) && z(w[2]) > z(w[1]);
            // Leg 5 — one pixel above the strip is NOT the dock's.
            let miss = !press_at(l.x as i32 + 1, l.y as i32 - 1);
            (geom, restore, specific, miss, Some((cx, cy)))
        }
        _ => (false, false, false, false, None),
    };

    // Leg 6 — THE STRIP OWES ITS VACATED PIXELS. Closing three windows makes the dock narrower (or
    // removes it), and the rect it reports as painted must FOLLOW: a strip that shrank without
    // erasing what it vacated would still be claiming — and still be showing — the wide rect. This is
    // the defect the leg was written for, found by review rather than by the panel.
    let (rect_before, before_ok) = vacate_settle(pw, ph, "before"); // DOCKVAC2 (SR10247 round 3) — ⚠ SAME-LINE fold, line-NEUTRAL (B94). WAS `SLOT.packed()`, the same Class 6 read DOCKVAC cured for the after-sample: a pass that declined at `compose`'s `panel_snapshot` refusal (after its `census` printed) or no pass at all left [`SLOT`] holding the strip from BEFORE this fixture's three windows (measured: slot x=310 w=660, model x=148 w=984), so the after-settle was met at once by that same stale rect and the leg scored `vacate=false` on a strip that had never been published wide. Settled against the live model here too; the verdict expression below is unchanged.
    for &i in w.iter() {
        wm::close(i);
    }
    let (rect_after, after_ok) = vacate_settle(pw, ph, "after"); // DOCKVAC — ⚠ SAME-LINE fold, line-NEUTRAL (B94). WAS `SLOT.packed()` read straight after the three closes, and that read is FIXTURE_FLAKES §1e's red (rmbp-ledger B187): each `wm::close` ends in `wm::composite()`, which on x86 DECLINES when a sibling core holds `COMP_GATE` and returns identically whether a pass ran or not, so with all three declined [`compose`] never re-packed the strip and the after-sample WAS the before-sample. Class 6 — the fixture scored the value a declined step was to publish. [`vacate_settle`] waits the holder out, bounded, until [`SLOT`] holds the rect the post-close model demands; the verdict expression on the next line is unchanged, so a strip that repacks WITHOUT re-publishing its rect still reds.
    let vacate_ok = before_ok && after_ok && rect_before != 0 && rect_after != rect_before; // DOCKVAC2 (SR10247 round 3, review): a sample the strip never published reds the leg — WAS `rect_before == 0 || rect_after != rect_before`, which passed an unpublished slot vacuously and scored an UNSETTLED sample as if it were the strip's
    focus_set(saved_focus);
    wm::focus_changed(saved_focus);

    let ok = model_ok && geom_ok && restore_ok && specific_ok && miss_ok && vacate_ok && park_ok;
    let (px, py) = probe.unwrap_or((0, 0));
    let (lx, lw, lg) = layout.map(|l| (l.x, l.w, l.glyphs)).unwrap_or((0, 0, 0));
    if ok {
        serial_println!(
            ":: DOCK: strip tiles={} at x={} w={} glyphs={}, probe=({},{}) model={} geom={} restore={} specific={} miss={} vacate={} furniture park={}/{} :: PASS ::",
            n, lx, lw, lg, px, py, model_ok, geom_ok, restore_ok, specific_ok, miss_ok, vacate_ok,
            park, park_ok
        );
    } else {
        serial_println!(
            ":: DOCK: strip tiles={} at x={} w={} glyphs={}, probe=({},{}) model={} geom={} restore={} specific={} miss={} vacate={} furniture park={}/{} :: FAIL ::",
            n, lx, lw, lg, px, py, model_ok, geom_ok, restore_ok, specific_ok, miss_ok, vacate_ok,
            park, park_ok
        );
    }
    rollup("selftest"); dockid_selftest(); #[cfg(feature = "witness")] dockrun_selftest(); dock2_selftest(); // DOCKID — the tile-IDENTITY battery, driven from here on `menubar::selftest`'s precedent (same `witness` gate, same real panel, same ordering) because this module's own call site is `arch/x86_64/syscall.rs`, outside this arc's lane. It runs LAST: it mints six rows of its own and closes them, and the legs above must not see them. Its own one-shot `DONE` latch makes a future move to the canonical call site idempotent. ⚠ FOLDED onto this line — PARITY.md §5.3.
}

// ------------------------------------------------------------------------------------------------
// A30 — the pulse instrument's pinned reopen tile (TAIL-APPENDED: nothing above this line moved, so
// knob-off panic `Location` line numbers are untouched; PARITY.md §5.3)
// ------------------------------------------------------------------------------------------------

/// A30-PIN — the PULSE instrument's permanent tile, on `pin_shell`'s and [`pin_quarry`]'s precedent.
///
/// **Why it has to exist.** `pulsewin::close` now clears the window's ARMED latch, which is A30's
/// actual fix: before it, `pulsewin::service`'s open arm re-opened the window on the very next render
/// pass and the operator's close disc did nothing that lasted (render7 caught it twice, and it is why
/// A18's cascade census counted three opens of one window). But a close that is final and has no way
/// back is the failure the shell's and Quarry's pins were minted to prevent — "a window an operator
/// can close and cannot call back is a window they have lost". So the close is final AGAINST THE
/// RENDER PASS and reversible BY THE OPERATOR, and this tile is the whole of the second half.
///
/// **This is not a launcher and it is not a new tile model.** Same rule as Quarry's pin: the pulse
/// window is kernel-owned furniture, its LIVE row is already dock-addressable (kernel owners are), so
/// this pin exists only while the window is closed and adds nothing while it is up. It APPENDS rather
/// than prepending — Quarry is the leftmost pinned app by Peter's direction and the shell is the
/// permanent tail, so the settled strip reads `quarry | live rows | shell | pulse`, with the
/// instrument at the far end where a status item belongs.
///
/// **It is a no-op on every board that has no pulse window.** The guard is
/// `pulsewin::ever_armed()` — a runtime fact, not a `cfg`. `pulsewin::arm()`'s only non-dock caller
/// is `desktop_firmware::activate`, the Pi/Orin seam, so an x86 `desktop_uefi` desktop never arms it
/// and this returns `n` untouched: the x86 dock's tile model, layout, damage signature and occlusion
/// clip are all byte-identical to what they were.
///
/// Returns the new count. Applied by every reader of the model — `compose`, [`press_at`],
/// [`strip_rect`], `selftest` — so painter, router, registry and self-test cannot disagree about the
/// tile count, which is the invariant `pin_shell`'s header states and `selftest` checks.
fn pin_pulse_only(rows: &mut Model, n: usize) -> usize {
    // PINCOUNT — the condition lives ONCE (`pin_pulse_wanted`, this file's tail); this is its only
    // mutator, and `pins_applied` folds the same predicate for the two count-only readers. This one
    // takes NO row census: `ever_armed`/`is_open` are runtime cells, not a scan of the model.
    if !pin_pulse_wanted(n) {
        return n;
    }
    let mut e = wm::DockEntry::empty();
    e.id = PULSE_PIN_ID;
    e.owner_asid = crate::video::pulsewin::OWNER;
    e.title[..5].copy_from_slice(b"pulse");
    e.title_len = 5;
    // Closed => OFF the panel, so the pip takes the minimised ink — `pin_shell`'s rule, unchanged.
    e.visible = false;
    e.focused = false;
    rows.truncate(n); rows.push(e); // WINDOWCAP-2: the model grows
    n + 1
}

// ------------------------------------------------------------------------------------------------
// CONSOLEPIN / APPPIN — the CONSOLE app's permanent tile, the console's launch service, and the
// launch/quit accounting every pinned app reports through.
// ------------------------------------------------------------------------------------------------

/// CONSOLEPIN — the pinned console tile's synthetic window id. One below [`PULSE_PIN_ID`], on the
/// argument [`SHELL_PIN_ID`] states: real ids are `1..=wm::MAX_WINDOWS` and `wm::WIN_NONE` is 0, so
/// no sentinel in this descending run can ever name a live row or collide with [`PRESSED`]'s idle
/// value.
const CONSOLE_PIN_ID: wm::WinId = wm::WinId::MAX - 3;

/// APPPIN — **the console app's PERMANENT tile, on [`pin_shell`]'s and [`pin_quarry`]'s shape.**
///
/// The console window is kernel-owned furniture whose LIVE row is already dock-addressable
/// (`dock_scan` includes kernel owners), so this pin exists only while the window is CLOSED and the
/// model is unchanged while it is up. Applied FIRST — before `pin_shell` — so the settled strip reads
/// `[quarry] [live rows…] [console] [shell] [pulse]`: the pin lands where the live console row sat.
///
/// It is PERMANENT (R49). The "has a console window ever existed on this boot" latch that used to
/// gate it (`CONSOLE_WINDOWED`, SO13) is gone: a pinned app's tile is on the strip whether or not the
/// app has run yet, and pressing it launches the app — `fbcon::panel_console_window_open` is the
/// console's mint seam on every board that has a dock, and it names its own decline on the wire.
///
/// Returns the new count. Applied by every reader of the model — [`compose`], [`press_at`],
/// [`strip_rect`], [`selftest`] — so painter, router, occlusion registry and self-test cannot
/// disagree about the tile count, which is the invariant `pin_shell`'s header states.
fn pin_console(rows: &mut Model, n: usize) -> usize {
    // PINCOUNT — the condition lives ONCE (`pin_console_wanted`, this file's tail); this is its only
    // mutator, and `pins_applied` folds the same predicate for the two count-only readers.
    if !pin_console_wanted(n, &|o| rows[..n].iter().any(|r| r.owner_asid == o)) {
        return n;
    }
    let mut e = wm::DockEntry::empty();
    e.id = CONSOLE_PIN_ID;
    e.owner_asid = wm::KERNEL_OWNER_CONSOLE;
    e.title[..7].copy_from_slice(b"console");
    e.title_len = 7;
    // Closed => OFF the panel, so the pip takes the minimised ink — `pin_shell`'s rule, unchanged.
    e.visible = false;
    e.focused = false;
    rows.truncate(n); rows.push(e); // WINDOWCAP-2: the model grows
    n + 1
}

/// APPPIN — a posted console launch that `fbcon` declined is retried on the next passes, this many
/// times, before it is dropped and reported. `panel_console_window_open` declines for TRANSIENT
/// reasons as well as permanent ones — `console-not-ready` and `install-contended` are both a
/// `FBCON.try_lock()` that lost to the console's own glyph painter, which on a board whose render
/// body shares a core with its console pump is a race the operator's press can lose (render13's
/// `route=declined` had no reason line in the capture; this is the shape that produces one). A
/// permanent decline (`alloc`, `geometry-unavailable`, `create-failed`) costs 32 quiet passes and then
/// one line naming the count; nothing is minted twice, because a success clears the counter.
const CONSOLE_LAUNCH_TRIES: u32 = 32;
static CONSOLE_LAUNCH_TRIED: AtomicU32 = AtomicU32::new(0);

/// APPPIN — **drain a posted console launch: mint the console window, or raise the live one.**
///
/// Called from a RENDER body, never from the click router: `fbcon::panel_console_window_open`
/// allocates a surface, takes the window TABLE and takes the panel locks (`WRITER`, `FBCON`), and the
/// input path is held to LOCKFIX `7847ceea` — *"nothing here takes a blocking panel lock"*. Every
/// render body calls this (x86, the Pi, the cascaded scene) through `main.rs`'s `console_launch_drain`
/// wrapper; it costs one relaxed RMW on a quiet pass.
///
/// Two arms, one live console window max:
///
///  * **already live** — the scan-to-press race (the window came back between the model the press
///    routed over and this pass). Raise it through the pair the router's furniture arm uses
///    (`focus_set(0)` then `wm::focus_changed`): a kernel-owned row has no input ring, so the
///    keyboard goes to the shell. Never a second window. Reported as `-> RAISED`.
///  * **closed** — LAUNCH through `fbcon::panel_console_window_open`, the ONE function that mints
///    this window anywhere in the tree (`desktop_uefi::activate` on x86, the cascade's
///    `desktop_firmware::activate` on aarch64 reach the same one). It allocates a fresh surface, mints
///    a fresh row (new id, new generation), re-installs the glyph route and repaints the retained
///    cell store (CONSOLETEXT, SO17) — the app's document survives a quit, the window does not.
///
/// Arch-neutral: this module's own gate (x86 + `wc` OR aarch64 + `desktop_firmware`) is exactly the
/// gate on every `fbcon` entry point it calls, so there is no `target_arch` test here and none is
/// needed — x86 has the same dock, the same pin and the same console window.
pub fn console_launch_service(who: &'static str) -> bool { dp_window_service(who); // DOCKSHELL2 (B621): an owed settings/activity open, on the render pass (SHELLTASK2's rule: a kernel window is the render pass's)
    if !take_launch(PinnedApp::Console) {
        return false;
    }
    if crate::video::fbcon::console_is_routed() {
        let id = crate::video::fbcon::console_win();
        CONSOLE_LAUNCH_TRIED.store(0, Ordering::Relaxed);
        focus_set(0);
        wm::focus_changed(wm::KERNEL_OWNER_CONSOLE);
        app_raised(PinnedApp::Console, id, who);
        return true;
    }
    let id = crate::video::fbcon::panel_console_window_open();
    if id == wm::WIN_NONE {
        let tries = CONSOLE_LAUNCH_TRIED.fetch_add(1, Ordering::Relaxed) + 1;
        if tries < CONSOLE_LAUNCH_TRIES {
            post_launch(PinnedApp::Console);
            return false;
        }
        CONSOLE_LAUNCH_TRIED.store(0, Ordering::Relaxed);
        serial_println!(
            "[dock] launch app=console by={} win=0 gen=0 tries={} -> DECLINE (fbcon named the reason on its `[wc-x] console-window DECLINE` line each try; the tile stays for the next press)",
            who, tries
        );
        return false;
    }
    let tries = CONSOLE_LAUNCH_TRIED.swap(0, Ordering::Relaxed) + 1;
    focus_set(0);
    wm::focus_changed(wm::KERNEL_OWNER_CONSOLE);
    app_launched(PinnedApp::Console, id, who, tries);
    true
}

// ------------------------------------------------------------------------------------------------
// APPPIN — the launch / quit accounting: one grammar for every pinned app and every render body.
// ------------------------------------------------------------------------------------------------

/// APPPIN — launches and quits per app, cumulative from boot. Read by [`apppin_selftest`] to wait on
/// the render body it drives (the body runs on its own core and services the post on its own pass),
/// and by nothing else; always compiled because the writers are the shipping launch and quit paths,
/// and a counter the fixture can read is the same counter a bench capture can reconstruct from the
/// lines below.
static APP_LAUNCHES: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static APP_QUITS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

/// APPPIN — **a pinned app's window was minted in answer to a launch.** Called by the body that
/// minted it, AFTER the row exists and the first frame is presented, with the id it minted, so
/// `win=`/`gen=` name a row `[wm] alloc` has already announced. `tries=` is the number of passes the
/// launch took (1 unless the mint declined transiently — see [`CONSOLE_LAUNCH_TRIES`]).
pub fn app_launched(app: PinnedApp, id: wm::WinId, by: &'static str, tries: u32) {
    serial_println!(
        "[dock] launch app={} by={} win={} gen={} tries={} -> LAUNCHED",
        app.word(),
        by,
        id,
        wm::winid_gen(id),
        tries
    );
    APP_LAUNCHES[app.slot()].fetch_add(1, Ordering::Release);
    if app == PinnedApp::Shell {
        crate::boot::furniture_ready(); // INSTALLBARE M3 (R86): the shell window is the last furniture the first login mints — the services may start now
    }
}

/// APPPIN — **a launch found the app already live and raised it instead** (the scan-to-press race).
/// Not a launch: the count does not move, so a fixture waiting on [`app_launches`] cannot mistake a
/// raise for a fresh instance.
pub fn app_raised(app: PinnedApp, id: wm::WinId, by: &'static str) {
    serial_println!(
        "[dock] launch app={} by={} win={} gen={} tries=0 -> RAISED",
        app.word(),
        by,
        id,
        wm::winid_gen(id)
    );
}

/// APPPIN — **a pinned app's window is gone and its owning body has torn the instance down.**
/// Called by that body on the pass it noticed the row missing (the disc, Quit or `wc_close_furniture`
/// freed it through `wm::close`; the body finds it gone, frees the surface store and drops the
/// `Console`). `win=`/`gen=` are the id and generation the body RECORDED at the mint — the row is
/// already freed, so they are not re-read from the table, where the slot may already be somebody
/// else's.
pub fn app_quit(app: PinnedApp, id: wm::WinId, generation: u32, by: &'static str) {
    serial_println!(
        "[dock] quit app={} by={} win={} gen={} -> TORN-DOWN",
        app.word(),
        by,
        id,
        generation
    );
    APP_QUITS[app.slot()].fetch_add(1, Ordering::Release);
}

/// APPPIN — launches of `app` since boot (see [`app_launched`]).
pub fn app_launches(app: PinnedApp) -> u64 {
    APP_LAUNCHES[app.slot()].load(Ordering::Acquire)
}

/// APPPIN — quits of `app` since boot (see [`app_quit`]).
pub fn app_quits(app: PinnedApp) -> u64 {
    APP_QUITS[app.slot()].load(Ordering::Acquire)
}

// ------------------------------------------------------------------------------------------------
// APPPIN — the fixture: press the shell tile, get a fresh window; close it, see the teardown and the
// tile still there; press again, get ANOTHER fresh window; and the sprite composes over it.
// ------------------------------------------------------------------------------------------------

/// APPPIN — **the pinned-app round trip, driven through the shipping seams end to end.**
///
/// Every leg goes through the code the operator's click takes: the press is [`press_at`] at the
/// pin tile's own centre (the [`Layout`] the painter uses), the launch is drained by the REAL render
/// body on ITS core and ITS pass (this fixture only waits — the shell tuple is that body's, and a
/// fixture that minted the row itself would prove its own arithmetic and nothing about the path the
/// tile takes), the quit is `wm::close` (the disc's and Quit's path), and the teardown is the body's
/// own — observed through [`app_quits`]. So a body that stopped draining the post, a launch that
/// re-minted an old row instead of a fresh one, a quit that left the tile behind or took it away,
/// and a relaunch whose window the sprite no longer composes over all read as `:: FAIL ::` here.
///
/// ### The sprite leg (the LOST POINTER, render13 boot 1)
///
/// After the old shell RE-MINT (`[realdesk] shell-remint … -> MINTED`, evidence
/// `docs/dev/evidence/orin27/render13-boot1-comp.log:604`) every `[comp2] rollup` read
/// `sprite_us=1` and `[cursor12] offer … -> nohit`: the sprite was on the panel but no composite
/// offered it to the re-minted window. The leg parks the REAL sprite at the relaunched window's
/// centre (dmgovlp's `set_abs` idiom, so the panel position is the shipping conversion), presents the
/// window six times, and reads `wm::cursor12_offer_counts`: the offer must have been PLANNED for a
/// window at least once and `nohit` must not have moved. A relaunch that minted a row the offer
/// cannot see fails this leg and only this leg.
///
/// ### What it deliberately does NOT do
///
/// It does not press the console tile: on this gate the console is the PANEL (no Kepler, no
/// `desktop_uefi::activate`), and launching it would route the boot log into a window for the rest
/// of the run — the console's launch service is the same code path in [`console_launch_service`] and
/// is proven on the bench, where the console IS a window. It closes every window it caused to exist
/// and waits for the quit, so the ladder after it sees the table it started with.
///
/// Verdict grammar (no numerics pinned but the counts the legs themselves fold):
/// ```text
/// :: APPPIN: press1=launch-shell launch1=3:2 quit1=torn-down tile=kept press2=launch-shell launch2=3:3 fresh=true sprite planned=6 nohit=0 cleanup=quit :: PASS ::
/// ```
#[cfg(feature = "witness")]
pub fn apppin_selftest() {
    let _imm = Immediate::on(); // DOCK2 M6: a fixture's pin press launches at once (no release follows)
    use core::sync::atomic::AtomicBool as OnceBool;
    static DONE: OnceBool = OnceBool::new(false);
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    /// The bound on each wait, in scheduler ticks (1 kHz on x86: 4 s). The render body's pulse is
    /// `X86_GUI_PULSE_MS` (250 ms) and a mint is one allocation, so a wait that reaches this is a
    /// body that is not draining, not a slow one.
    const WAIT_TICKS: u64 = 4000;
    /// Presents driven under the parked sprite. The first pass or two can be excluded by the WC-G
    /// probe / VERIFIED bit (`excl_probe`, `excl_unverified`) on a freshly minted window; six leaves
    /// room for both and still needs only ONE planned offer to pass.
    const SPRITE_PASSES: usize = 6;

    /// The live shell row — `(id, gen)` of the unique `KERNEL_OWNER_DESKTOP` row, from the same
    /// census the tiles are built from.
    fn shell_row() -> Option<(wm::WinId, u32)> {
        let mut rows = ModelBuf::take();
        let (n, _) = wm::dock_scan(&mut rows, (0, 0, 0, 0));
        rows[..n]
            .iter()
            .find(|r| r.owner_asid == wm::KERNEL_OWNER_DESKTOP)
            .map(|r| (r.id, wm::winid_gen(r.id)))
    }
    /// Poll `pred` until it holds or the bound passes. Yields between polls: the body this waits on
    /// may share a core with the ladder.
    fn wait_until(pred: &mut dyn FnMut() -> bool) -> bool {
        let deadline = crate::arch::ticks() + WAIT_TICKS;
        loop {
            if pred() {
                return true;
            }
            if crate::arch::ticks() >= deadline {
                return false;
            }
            crate::arch::sched::yield_now();
        }
    }
    /// The settled strip model, exactly as `press_at` routes over it.
    fn strip_model(rows: &mut Model) -> usize {
        let (n, _) = wm::dock_scan(rows, (0, 0, 0, 0));
        let n = pin_console(rows, n);
        let n = pin_shell(rows, n);
        let n = pin_quarry(rows, n);
        let n = pin_pulse(rows, n);
        settle(rows, n, false);
        n
    }
    /// Is the shell PIN on the strip right now?
    fn shell_pin_present() -> bool {
        let mut rows = ModelBuf::take();
        let n = strip_model(&mut rows);
        rows[..n].iter().any(|r| r.id == SHELL_PIN_ID)
    }
    /// Press the shell PIN at its own tile centre through the router's seam, and report the outcome
    /// word — or why no press could be made.
    fn press_shell_pin() -> &'static str {
        let mut rows = ModelBuf::take();
        let n = strip_model(&mut rows);
        let Some(t) = rows[..n].iter().position(|r| r.id == SHELL_PIN_ID) else {
            return "no-pin";
        };
        let (pw, ph) = {
            let fb = *super::WRITER.lock();
            (fb.width(), fb.height())
        };
        let Some(l) = Layout::for_panel(n, pw, ph) else {
            return "no-layout";
        };
        let Some((tx, ty, tw, th)) = l.tile(t) else {
            return "no-tile";
        };
        if !press_at((tx + tw / 2) as i32, (ty + th / 2) as i32) {
            return "unconsumed";
        }
        last_press_outcome()
    }
    /// Wait for the body to answer a press with a FRESH launch (the count moves AND a row exists).
    fn await_launch(before: u64) -> Option<(wm::WinId, u32)> {
        if !wait_until(&mut || app_launches(PinnedApp::Shell) > before && shell_row().is_some()) {
            return None;
        }
        shell_row()
    }
    /// Quit through the disc's path and wait for the body's teardown.
    fn quit_and_await(id: wm::WinId) -> bool {
        let before = app_quits(PinnedApp::Shell);
        wm::close(id);
        wait_until(&mut || app_quits(PinnedApp::Shell) > before && shell_row().is_none())
    }
    /// The sprite leg: `(planned, nohit)` deltas over `SPRITE_PASSES` presents with the sprite parked
    /// at the window's centre.
    fn sprite_leg(id: wm::WinId) -> (u64, u64) {
        let Some(i) = wm::info(id) else {
            return (0, u64::MAX);
        };
        let (pw, ph) = {
            let fb = *super::WRITER.lock();
            (fb.width(), fb.height())
        };
        let (cx, cy) = (i.x + (i.w * i.scale) / 2, i.y + (i.h * i.scale) / 2);
        // `set_abs` takes HID space (0..=32767) — dmgovlp's and wmdirect's conversion, so the panel
        // position the sprite lands on is derived by the shipping code, not by this witness.
        let hid = |v: usize, span: usize| -> i32 {
            ((v as i64 * 32767) / (span as i64 - 1).max(1)) as i32
        };
        let (hx, hy) = (hid(cx, pw), hid(cy, ph));
        let (_, planned0, nohit0) = wm::cursor12_offer_counts();
        for _ in 0..SPRITE_PASSES {
            crate::pal::cursor::set_abs(hx, hy, pw as i32, ph as i32);
            super::cursor::ensure_drawn();
            let _ = wm::present_outcome_owned(id, wm::KERNEL_OWNER_DESKTOP);
        }
        let (_, planned1, nohit1) = wm::cursor12_offer_counts();
        (planned1.saturating_sub(planned0), nohit1.saturating_sub(nohit0))
    }

    // Leg 0 — the precondition: no shell instance is live. On this gate none can be (no desktop
    // takeover, so no bring-up mint), so a live one is a FAIL, not a SKIP: it would mean an earlier
    // fixture leaked a `KERNEL_OWNER_DESKTOP` row, and a skip here would hide that.
    let pre = shell_row();
    // Leg 1 — press the pin, get a fresh window from the real render body.
    let l0 = app_launches(PinnedApp::Shell);
    let press1 = if pre.is_none() { press_shell_pin() } else { "live-shell-precondition" };
    let win1 = if press1 == "launch-shell" { await_launch(l0) } else { None };
    // Leg 2 — quit it; the body tears the instance down; the tile is still there.
    let quit1 = match win1 {
        Some((id, _)) => quit_and_await(id),
        None => false,
    };
    let tile_kept = quit1 && shell_pin_present();
    // Leg 3 — press again: ANOTHER fresh window, never the old row.
    let l1 = app_launches(PinnedApp::Shell);
    let press2 = if tile_kept { press_shell_pin() } else { "skipped" };
    let win2 = if press2 == "launch-shell" { await_launch(l1) } else { None };
    let fresh = matches!((win1, win2), (Some(a), Some(b)) if a != b);
    // Leg 4 — the sprite composes over the relaunched window.
    let (planned, nohit) = match win2 {
        Some((id, _)) => sprite_leg(id),
        None => (0, u64::MAX),
    };
    // Leg 5 — leave the table as it was found.
    let cleanup = match win2 {
        Some((id, _)) => quit_and_await(id),
        None => false,
    };
    let ok = press1 == "launch-shell"
        && win1.is_some()
        && quit1
        && tile_kept
        && press2 == "launch-shell"
        && win2.is_some()
        && fresh
        && planned >= 1
        && nohit == 0
        && cleanup;
    let (w1, g1) = win1.unwrap_or((wm::WIN_NONE, 0));
    let (w2, g2) = win2.unwrap_or((wm::WIN_NONE, 0));
    serial_println!(
        ":: APPPIN: press1={} launch1={}:{} quit1={} tile={} press2={} launch2={}:{} fresh={} sprite planned={} nohit={} cleanup={} :: {} ::",
        press1,
        w1,
        g1,
        if quit1 { "torn-down" } else { "no-teardown" },
        if tile_kept { "kept" } else { "lost" },
        press2,
        w2,
        g2,
        fresh,
        planned,
        nohit,
        if cleanup { "quit" } else { "leaked" },
        if ok { "PASS" } else { "FAIL" }
    );
}

// ------------------------------------------------------------------------------------------------
// DOCKID — TILE IDENTITY: one tile per live window, keyed by (win id, generation), in a position
// that does not move under the operator's hand.  (TAIL-APPENDED: nothing above this line moved, so
// knob-off panic `Location` line numbers are untouched; PARITY.md §5.3)
// ------------------------------------------------------------------------------------------------
//
// # The defect, and where it actually was
//
// Peter, render11, verbatim: *"there's something weird going on with the opening and closing of
// windows who is who between what is open and what is showing in the taskbar. it's all crazy mixed
// up"*.
//
// The tile MODEL was never wrong. [`wm::dock_scan`] re-derives it from the window table on every
// pass, so the SET of tiles has always matched the set of live windows exactly. What was wrong is the
// ORDER, and the order is what an operator's hand knows a tile by. Two independent instabilities,
// both measured on `boot-render11-B-full.log`:
//
//  1. **A pin and its window occupy different positions.** `pin_quarry` PREPENDS, `pin_console`,
//     `pin_shell` and `pin_pulse` APPEND — but when those windows are LIVE their rows come from the
//     scan and sort by WINDOW ID, in the middle. So the settled strip `[quarry] [live rows…]
//     [console] [shell] [pulse]` that those four headers describe is only true while all four are
//     CLOSED. Opening one teleports its tile across the strip.
//
//  2. **Live rows are ordered by a RECYCLED SLOT ALIAS.** `create_inner` mints `id = slot + 1` and
//     takes the lowest free slot, so closing a low-id window and opening another puts the NEW window
//     in the MIDDLE of the strip and shifts every tile to its right by one.
//
// The wire shows both in four consecutive lines. With only win 8 (an app) live the strip was
// `[quarry] [win8] [console] [shell] [pulse]` and win 8's tile was index 1:
//
// ```text
// [dock] press at (792,1166)  tile=1/6 win=8 owner=0x4 …
// [dock] press at (974,1157)  tile=2/5 console=pin -> reopen requested
// [dock] press at (1077,1165) tile=3/5 shell=pin   -> reopen requested
// [dock] press at (1181,1162) tile=4/5 pulse=pin   -> rearmed
// [dock] press at (1182,1161) tile=4/5 win=8 owner=0x4 …      <-- ONE PIXEL later
// ```
//
// Reopening the three furniture windows moved win 8's tile from index 1 to index 4 without the
// operator touching it: two presses one pixel apart resolved to two different windows. That is the
// whole of "who is who … all crazy mixed up", and no amount of correctness in the tile SET fixes it.
//
// A third defect is in the press itself and is fixed with [`wm::raise_one`]: `press_at` raised by
// OWNER (`wm::focus_changed(r.owner_asid)`), which by design raises every window that owner has, so
// with two windows under one owner the tile pressed and the window that came forward were not the
// same window.
//
// # The model this installs
//
// A tile has an IDENTITY, and its identity fixes its position:
//
//  * **Furniture** (quarry, console, shell, pulse) is identified by its OWNER, and the pin and the
//    live row are THE SAME TILE. Its position is a constant ([`fixed_rank`]), so it is the same tile
//    in the same place whether the window is open or closed. This is what makes the four pin headers'
//    "settled strip" claim true in every state instead of only in the all-closed one.
//  * **Everything else** is identified by `(win id, generation)` — `wm::winid_gen`'s per-slot reuse
//    counter, which exists precisely so a capture "can tell the console that was win 1 from the
//    quarry that is win 1 now". Its position is its ARRIVAL RANK, allocated once when the tile is
//    created and held until the window closes. A recycled slot id therefore gets a NEW tile at the
//    END of the app run, never the closed window's old position.
//
// The registry is the dock's own belief about what is open, held ACROSS passes, so "the taskbar
// disagrees with the window manager" becomes a statement two lines of the same capture can settle
// ([`census`] beside `[wm] alloc`/`[wm] close`) instead of an inference from behaviour.
//
// # What did NOT change
//
// The tile SET is still `wm::dock_scan` plus the four pins, unchanged and in the same order of
// application — this block sorts what they produce and does not decide membership. `strip_rect` is
// untouched: the occlusion registry sizes the strip from the tile COUNT, which ordering cannot
// change. The signature, the damage conditions, the painter and the geometry are all unchanged.
//
// # Cost
//
// One extra bounded pass over at most `MAX_WINDOWS` model rows per composite (a key per row, each a
// linear probe of a 12-entry relaxed-atomic table) plus an insertion sort of at most 12 elements over
// precomputed keys. No lock, no allocation, no framebuffer access. The reconcile — which is the only
// mutating half, and the only one that can print — runs from [`compose`] alone on a shipped image
// (the `witness` fixture drives it too; see `reconcile`).

/// DOCKID — the registry's capacity. One entry per non-furniture window the table can hold; furniture
/// is never registered because its position is a constant rather than an arrival rank.
// WINDOWCAP-2: `MAX_TILES` is gone — the registry is a `rowstore::SegVec`, grown on first use of a cell.

/// DOCKID — the arrival counter. Monotonic, never reused, so a tile's rank is unique for the boot and
/// a window that closes can never hand its position to the window that recycles its slot.
static NEXT_SEQ: AtomicU64 = AtomicU64::new(1); static RECONCILES: AtomicU64 = AtomicU64::new(0); // DOCKID2 — ⚠ SAME-LINE fold, line-NEUTRAL (B94). **THE RECONCILE THAT ACTUALLY RAN.** Incremented by [`reconcile`] at the END of every completed pass, and read by nothing on a shipped image: it exists so a fixture can tell "the registry says X" from "NO PASS EVER WROTE THE REGISTRY", which is the Class 6 distinction all three metal DOCKID sightings turn on (FIXTURE_FLAKES §1d). A GLOBAL total rather than a per-caller one, deliberately — the fixture does not care WHICH core reconciled, only THAT a pass wrote the registry while its windows were live. See the DOCKID2 block at this file's tail.

/// DOCKID — registry column: the window id this slot's tile names, or `wm::WIN_NONE` for a free slot.
static TILE_ID: super::rowstore::SegVec<AtomicU32> = super::rowstore::SegVec::new(|| AtomicU32::new(wm::WIN_NONE));
/// DOCKID — registry column: the SLOT GENERATION the tile was created at. Half of the identity: a
/// tile whose id is live but whose generation has moved names a window that no longer exists.
static TILE_GEN: super::rowstore::SegVec<AtomicU32> = super::rowstore::SegVec::new(|| AtomicU32::new(0));
/// DOCKID — registry column: the owning ASID, for the remove witness (the row is gone by then, so it
/// cannot be asked).
static TILE_OWNER: super::rowstore::SegVec<AtomicU64> = super::rowstore::SegVec::new(|| AtomicU64::new(0));
/// DOCKID — registry column: the arrival rank, which IS the tile's position among the app tiles.
static TILE_SEQ: super::rowstore::SegVec<AtomicU64> = super::rowstore::SegVec::new(|| AtomicU64::new(0));

/// DOCKID — order key: the leftmost position, Quarry's, whether it is open or closed.
const RANK_QUARRY: u64 = 0;
/// DOCKID — order key base for the app run: `RANK_APPS + seq`, i.e. arrival order.
const RANK_APPS: u64 = 1;
/// DOCKID — order key base for a tile the registry has not seen yet (a window minted since the last
/// [`compose`]). It sorts after every registered app tile and before the permanent tail, by id, so a
/// press that lands between an alloc and the next composite still routes deterministically — and one
/// pass later the tile has its real rank and never moves again.
const RANK_UNSEEN: u64 = 0x4000_0000_0000_0000;
/// DOCKID — the permanent tail, in the order the pin headers name: console, shell, pulse.
/// DOCKPIN — the table apps' band: above `RANK_UNSEEN`, below the permanent tail.
const RANK_EXTRA: u64 = 0x7000_0000_0000_0000;
const RANK_CONSOLE: u64 = u64::MAX - 2;
const RANK_SHELL: u64 = u64::MAX - 1;
const RANK_PULSE: u64 = u64::MAX;

/// DOCKID — **is this owner FURNITURE with a fixed position, and which?**
///
/// The four owners that have a pin. Their tile is the same tile open or closed, which is the whole
/// point: the pin is not a substitute for the window's tile, it IS the window's tile with the window
/// away. Any other owner — an app, or a kernel row with no pin such as the window menu — is ranked by
/// arrival instead.
fn fixed_rank(owner: u64) -> Option<u64> {
    if let Some(i) = dp_extra_of_owner(owner) { return Some(RANK_EXTRA + extra_rank(i)); } // DOCKPIN — a pinned table app keeps ONE tile open or closed, in the band between the arrival run and the permanent tail.
    #[cfg(feature = "quarry")]
    if owner == crate::video::quarry::OWNER {
        return Some(RANK_QUARRY);
    }
    match owner {
        wm::KERNEL_OWNER_CONSOLE => Some(RANK_CONSOLE),
        wm::KERNEL_OWNER_DESKTOP => Some(RANK_SHELL),
        _ if owner == crate::video::pulsewin::OWNER => Some(RANK_PULSE),
        _ => None,
    }
}

/// DOCKID — the registry slot holding `(id, gen)`, or `None`.
fn tile_slot(id: wm::WinId, wgen: u32) -> Option<usize> {
    (0..TILE_ID.hwm()).find(|&s| {
        TILE_ID.get(s).load(Ordering::Relaxed) == id && TILE_GEN.get(s).load(Ordering::Relaxed) == wgen
    })
}

/// DOCKID — **the order key for one model row.** Pure: it reads the registry and never writes it, so
/// [`press_at`] and `selftest` can order the model without racing [`compose`]'s reconcile.
fn order_key(e: &wm::DockEntry) -> u64 {
    if let Some(k) = fixed_rank(e.owner_asid) {
        return k;
    }
    match tile_slot(e.id, wm::winid_gen(e.id)) {
        Some(s) => RANK_APPS + TILE_SEQ.get(s).load(Ordering::Relaxed),
        None => RANK_UNSEEN + e.id as u64,
    }
}

/// DOCKID — **sort the assembled model into strip order.** The one place tile POSITION is decided;
/// [`compose`], [`press_at`] and `selftest` all call it on the same model, so painter, router and
/// fixture cannot disagree about which tile is where — the invariant `pin_shell`'s header states for
/// the tile COUNT, extended to the tile ORDER, which is the half the operator's hand actually uses.
///
/// Insertion sort over PRECOMPUTED keys: `n <= MAX_WINDOWS` (12), the keys are unique by construction
/// (a unique arrival rank, four distinct constants, or `RANK_UNSEEN + id`), and the sort is therefore
/// total and deterministic rather than merely stable.
fn order_model(rows: &mut Model, n: usize) {
    let mut key: alloc::vec::Vec<(u8, u64)> = alloc::vec::Vec::with_capacity(n); // WINDOWCAP-2
    for i in 0..n {
        key.push((dock2_group(&rows[i]), order_key(&rows[i]))); // DOCK2 (B394): left group | minimised | Trash
    }
    for i in 1..n {
        let mut j = i;
        while j > 0 && key[j - 1] > key[j] {
            rows.swap(j - 1, j);
            key.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// DOCKID — a tiny fixed formatting buffer, so [`census`] reaches the wire as ONE `serial_println!`.
/// A census built out of a run of `serial_print!`s could interleave with another core's line, and the
/// standing law in this tree is that the transport is held to a stricter standard than what it
/// reports on: a census that can be cut in half is not evidence.
struct Census {
    b: [u8; 224],
    n: usize,
}

impl core::fmt::Write for Census {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &c in s.as_bytes() {
            if self.n < self.b.len() {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
        Ok(())
    }
}

/// DOCKID — the word a PIN tile carries on the wire, or `None` for a real window id.
fn pin_word(id: wm::WinId) -> Option<&'static str> {
    match id {
        SHELL_PIN_ID => Some("shell"),
        QUARRY_PIN_ID => Some("quarry"),
        PULSE_PIN_ID => Some("pulse"),
        CONSOLE_PIN_ID => Some("console"),
        _ => dp_pin_word(id),
    }
}

/// DOCKID — **the taskbar's belief, on the wire, in strip order.**
///
/// `[dock] census tiles=3 win:gen=1:2,8:1,shell:pin` — every tile, left to right, named by the same
/// `(id, gen)` pair `[wm] alloc` and `[wm] close` name windows by. A capture can then settle "does the
/// dock agree with the window manager" by reading two lines, which is exactly what could not be done
/// on render11: the wm's belief was on the wire and the dock's was not.
///
/// Emitted only when the tile SET changed (see [`reconcile`]), so a quiet desktop prints nothing.
fn census(rows: &[wm::DockEntry], n: usize) {
    use core::fmt::Write;
    let mut c = Census { b: [0u8; 224], n: 0 };
    let _ = write!(c, "[dock] census tiles={} win:gen=", n);
    for (i, r) in rows[..n].iter().enumerate() {
        if i > 0 {
            let _ = write!(c, ",");
        }
        match pin_word(r.id) {
            Some(w) => {
                let _ = write!(c, "{}:pin", w);
            }
            None => {
                let _ = write!(c, "{}:{}", r.id, wm::winid_gen(r.id));
            }
        }
    }
    serial_println!("{}", core::str::from_utf8(&c.b[..c.n]).unwrap_or("[dock] census <unprintable>"));
}

/// DOCKID — **make the registry agree with the model, and say so on the wire.** Returns `true` iff
/// the tile set changed.
///
/// The only mutating half of this block. On a shipped image it runs from [`compose`] ALONE — the
/// pass-driven path — so the registry has exactly one writer and [`order_key`]'s readers never race a
/// partial update. ⚠ Stated exactly: the `witness` fixture [`dockid_selftest`] also drives it, which
/// is a second writer on a `witness` build and is why the claim above is scoped to the metal image
/// rather than made unconditionally. The fixture runs on the boot task and drives the composites it
/// races, so the two are serialised in practice; that is an argument, not a guarantee, and it buys a
/// fixture that asserts the registry rather than a mock of it.
///
/// Two arms, in this order:
///
///  * **retire** — a registered `(id, gen)` that is no longer in the model. `reason=reuse` when the
///    id is back in the model under a DIFFERENT generation (the slot was recycled by
///    `create_inner`), `reason=close` otherwise. The distinction is the one `wm::winid_gen` exists to
///    make and is why the tile cannot outlive its window: a recycled id retires the old tile and
///    admits a new one, rather than silently re-pointing a stale tile at a new window.
///  * **admit** — a model row with no registry entry takes a free slot and the next arrival rank.
///
/// Furniture is skipped by both arms: its rank is a constant, it has no arrival order, and its tile
/// is permanent by design (that is what a pin IS).
fn reconcile() -> bool {
    let mut changed = false; let mut scan = ModelBuf::take(); let (n, _) = wm::dock_scan(&mut scan, (0, 0, 0, 0)); let rows = &scan; // DOCKID2 — ⚠ SAME-LINE fold, line-NEUTRAL (B94). **THE WRITER TAKES ITS MODEL WHEN IT MUTATES.** This function USED to be handed `(rows, n)` by [`settle`] — the model its CALLER scanned, before the pin chain, before anything else the pass did — and that is the whole of the defect §1d measured on `x86bind-logs/gored-b3-serial.log:1219..1238`: `idC` was allocated at `1219`, the reconcile at `1224` had been handed a model scanned BEFORE that allocation and did not admit it, the census at `1227` published `tiles=4` with `idC` live and TILELESS, and the next pass admitted `idD` at `seq=17` and `idC` at `seq=18` — the ELDER window given the LATER rank, against a green boot of the same six windows where `idC` takes 17 and `idD` 18 (`logs/foldgate/g2-test-x86-wc.log:2022/2032`). A tile's rank was therefore not its window's ARRIVAL but the arrival of the first reconcile pass that happened to SEE it, which is precisely what [`NEXT_SEQ`]'s header says the counter exists to prevent. ⚠ A READER-SIDE SNAPSHOT CANNOT FIX THIS and one was deliberately not written (B159): at `1242` the census is complete, internally consistent and STABLE — the registry is not TORN under the reader, it is stably and permanently WRONG, and a generation/seqlock hands the reader an unimpeachable view of an answer decided incorrectly one pass earlier. THE SCAN IS THE FIX. The pins are dropped with the caller's model and that costs nothing: both arms below skip every row [`fixed_rank`] answers for, and a pin's sentinel id (`wm::WinId::MAX - 3 ..= MAX`) can never equal a live window id, so the pinned model and the bare scan were always the same INPUT to this function. SINGLE WRITER UNCHANGED — [`compose`]'s `settle(.., true)` is still the one caller on a shipped image, and the router still reaches [`settle`] with `reconciling=false`, so LOCKFIX's rule for `press_at` (allocates nothing, takes no panel lock) is untouched: this scan is on the COMPOSE path only. COST, stated rather than hidden: one EXTRA `wm::dock_scan` per composite pass, i.e. a second acquire of the window table on a path that already takes it once — the same lock, the same masked context, no new wait CLASS, and the `[dock]` ledger tail is the measurement.
    for s in 0..TILE_ID.hwm() {
        let id = TILE_ID.get(s).load(Ordering::Relaxed);
        if id == wm::WIN_NONE {
            continue;
        }
        let tgen = TILE_GEN.get(s).load(Ordering::Relaxed);
        let live = rows[..n]
            .iter()
            .any(|r| r.id == id && fixed_rank(r.owner_asid).is_none() && wm::winid_gen(r.id) == tgen);
        if live {
            continue;
        }
        let reuse = rows[..n].iter().any(|r| r.id == id);
        serial_println!(
            "[dock] tile remove win={} gen={} owner={:#x} reason={}",
            id,
            tgen,
            TILE_OWNER.get(s).load(Ordering::Relaxed),
            if reuse { "reuse" } else { "close" }
        );
        TILE_ID.get(s).store(wm::WIN_NONE, Ordering::Relaxed);
        changed = true;
    }
    let mut ord: alloc::vec::Vec<usize> = (0..n).collect(); /* WINDOWCAP-2 */ for i in 1..n { let mut j = i; while j > 0 && (rows[ord[j]].stamp, rows[ord[j]].id) < (rows[ord[j - 1]].stamp, rows[ord[j - 1]].id) { ord.swap(j, j - 1); j -= 1; } } for r in ord[..n].iter().map(|&i| &rows[i]) { // DOCKSTAMP — ⚠ SAME-LINE fold, line-NEUTRAL (B94). **THE ADMIT ARM WALKS IN ALLOCATION ORDER, NEVER IN TABLE ORDER — that is the residual DOCKID2 named, and this is the line that closes it.** This loop used to be `for r in rows[..n].iter()`, i.e. the scan's own order, and [`wm::dock_scan`] scans in `id` order BY CONSTRUCTION (its closing `debug_assert!` says so). `id` is a RECYCLED SLOT ALIAS, so when TWO windows are allocated between one reconcile and the next they are admitted in ONE pass and [`NEXT_SEQ`] handed the LOWER rank to the lower SLOT — a window that reused a freed low id took the elder's place in the strip, which is the operator-visible half of FIXTURE_FLAKES §1d reached by a different route than the one DOCKID2 fixed (rmbp-ledger B165: "two windows allocated between one reconcile and the next are still admitted in one pass in table order"). Sorting by [`wm::DockEntry::stamp`] makes the rank MONOTONE IN ALLOCATION BY CONSTRUCTION rather than by timing: the tile order no longer depends on how many windows a pass happens to admit at once, which was the last place that dependence lived. DOCKID2 shrank the miss window; this removes the consequence of missing it at all. `(stamp, id)` and not `stamp` alone — the tie is UNSTAMPED rows (`stamp == 0`, reachable only from `wm::DockEntry::empty` scratch), and breaking it on `id` degrades this loop to EXACTLY its old behaviour rather than to an arbitrary one. INSERTION SORT over an index PERMUTATION and not over `rows`: `rows` is this reconcile's own scan and the retire arm above has already read it, `MAX_WINDOWS` is 12, and the cost is a bounded ≤66-comparison pass on the admit path — no allocation, no lock, no recursion, and STABLE, so equal keys keep scan order. Indexed rather than copied because a `DockEntry` carries `MAX_TITLE` bytes of caption and this is the hot tail of every composite. The RETIRE arm above is deliberately NOT reordered: it neither reads nor mints a rank, and a retire is idempotent in any order.
        if fixed_rank(r.owner_asid).is_some() {
            continue;
        }
        let wgen = wm::winid_gen(r.id);
        if tile_slot(r.id, wgen).is_some() {
            continue;
        }
        let Some(s) = (0..=TILE_ID.hwm()).find(|&s| TILE_ID.get(s).load(Ordering::Relaxed) == wm::WIN_NONE) // WINDOWCAP-2: a free cell, else the next new one
        else {
            // The registry is exactly as large as the window table, so this is unreachable by
            // construction — and it is reported rather than assumed, because "unreachable by
            // construction" is the claim a future MAX_WINDOWS change would silently falsify.
            serial_println!("[dock] tile add win={} gen={} -> DECLINED (registry full)", r.id, wgen);
            continue;
        };
        let seq = NEXT_SEQ.fetch_add(1, Ordering::Relaxed);
        TILE_GEN.get(s).store(wgen, Ordering::Relaxed);
        TILE_OWNER.get(s).store(r.owner_asid, Ordering::Relaxed);
        TILE_SEQ.get(s).store(seq, Ordering::Relaxed);
        TILE_ID.get(s).store(r.id, Ordering::Relaxed);
        serial_println!(
            "[dock] tile add win={} gen={} owner={:#x} seq={} label={}",
            r.id,
            wgen,
            r.owner_asid,
            seq,
            core::str::from_utf8(&r.title[..r.title_len.min(wm::MAX_TITLE)]).unwrap_or("?")
        );
        changed = true;
    }
    RECONCILES.fetch_add(1, Ordering::Relaxed); changed // DOCKID2 — ⚠ SAME-LINE fold, line-NEUTRAL (B94). The pass is over and the registry is written; SAY SO. At the END rather than the top, and `Relaxed` rather than `Release`, because the one reader is a fixture on the boot task that drives its own composites and re-reads the registry through the same `Relaxed` columns the rest of this block uses — it is a LIVENESS witness ("a pass ran"), not a publication fence.
}

/// DOCKID — the model assembly every reader shares: reconcile (compose only), then ORDER.
///
/// Split from the pin applications rather than folded into them so the three call sites read the same
/// two lines, and so `strip_rect` — which wants the tile COUNT and nothing else — is not made to pay
/// for an ordering it cannot use.
fn settle(rows: &mut Model, n: usize, reconciling: bool) {
    if reconciling && reconcile() { // DOCKID2 — [`reconcile`] takes NO model any more: it scans for itself, at the moment it mutates. `rows`/`n` still feed the two lines below, which ORDER and PRINT the model this pass will paint — that model is correctly the caller's scan (it is what the strip shows), and only the RANK's provenance moved. ⚠ SAME-LINE fold, line-NEUTRAL (B94).
        order_model(rows, n);
        census(rows, n);
        return;
    }
    order_model(rows, n);
}

/// DOCKID — **the fixture: a tile is the window it names, and it stays where the operator left it.**
///
/// Peter's report was about a SEQUENCE — open some windows, close one, open another — and no leg in
/// this module drove one. `selftest` mints three rows and never closes one mid-flight, so both halves
/// of the render11 defect were invisible to it: the tile-position instabilities only appear ACROSS a
/// close, and the wrong-window raise only appears with two windows under ONE owner.
///
/// Six legs. Legs 1-5 are red on the pre-DOCKID tree; leg 6 is red on the pre-PINCOUNT tree:
///
/// 1. **recycle** — the fixture's own precondition, asserted rather than assumed. Closing the MIDDLE
///    window and opening another must hand the new window the CLOSED one's id (`create_inner` takes
///    the lowest free slot), or legs 2 and 3 prove nothing about recycled ids. A boot where the table
///    happens not to recycle SKIPs rather than passing vacuously.
/// 2. **arrival order** — the new window's tile is to the RIGHT of the older survivor's. On the base
///    tree the model is ordered by WINDOW ID, so a recycled low id puts the newest window in the
///    MIDDLE of the strip and shifts every tile right of it — the second of the two instabilities in
///    this block's header, and the one an operator experiences as their tiles moving by themselves.
/// 3. **set** — the dock's registry and the window table agree: every non-furniture tile names a live
///    window at the generation the tile was created at, and every live dock-addressable non-furniture
///    window has exactly one tile. A tile that outlived its window or predates it fails here.
/// 4. **identity of the press** — two windows under ONE owner, and pressing the LOWER-id one's tile
///    must leave THAT window on top. On the base tree `press_at` raises by ASID alone, and
///    `focus_changed` hands out `z` in table order, so the higher-id sibling always ends in front —
///    the tile pressed and the window raised are not the same window. `wm::raise_one` is the fix and
///    this is its gate.
/// 5. **furniture is anchored** — the four pinned owners rank by [`fixed_rank`] and never by arrival,
///    so a furniture tile is in the same place whether its window is open or closed. Checked against
///    the ordered model rather than against the constants, so a future pin added to `settle` without
///    a rank fails here.
/// 6. **one count, five readers** — two halves. `count=` is the LIVE agreement: the two count-only
///    readers of the model, `wm::dock_tiles` (the occlusion clip's) and [`strip_rect`] (the tenant
///    registry's), report the tile count the pin CHAIN this fixture just ran produced. `pins=` is the
///    STRUCTURAL one: the chain and the [`pins_applied`] fold, over the same empty census, know about
///    the same pins. The second half exists because the first is only conviction-bearing where a
///    SECOND pin is live, and on the x86 `witness` desktop none can be (no `quarry` feature, console
///    routed, `pulsewin::ever_armed()` false) — so on this board `count=` is a regression guard and
///    `pins=` is the leg that convicts. See the PINCOUNT block at this file's tail.
///
/// Self-cleaning: every row it mints is closed and the focus owner is restored. Driven from the tail
/// of [`selftest`] on `menubar::selftest`'s precedent — same `witness` gate, same real panel, same
/// "after every one-shot per-window latch" ordering — because this module's call site lives in
/// `arch/x86_64/syscall.rs`, which is outside this arc's lane.
#[cfg(feature = "witness")]
pub fn dockid_selftest() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }

    /// Six 8x8 ARGB8888 surfaces in rodata — read-only, because the compositor only reads.
    static SURF: [[u32; 64]; 6] = [
        [crate::video::theme::fixture::BLUE; 64], [crate::video::theme::fixture::GREEN; 64], [crate::video::theme::fixture::RED; 64],
        [crate::video::theme::fixture::YELLOW; 64], [crate::video::theme::fixture::CYAN; 64], [crate::video::theme::fixture::PINK; 64],
    ];
    /// Four distinct app owners for legs 1-3, then ONE owner shared by the last two rows for leg 4.
    /// Ordinary ASIDs, deliberately outside the reserved kernel band: [`fixed_rank`] must rank these
    /// by ARRIVAL, and a kernel-band owner would be ranked by constant and prove nothing.
    const OWNERS: [u64; 6] = [0xD1D1, 0xD1D2, 0xD1D3, 0xD1D4, 0xD1D5, 0xD1D5];
    const NAMES: [&[u8]; 6] = [b"idA", b"idB", b"idC", b"idD", b"idE", b"idF"];

    let mint = |k: usize| {
        wm::create(
            OWNERS[k],
            SURF[k].as_ptr() as usize,
            core::mem::size_of_val(&SURF[k]),
            8,
            8,
            // STRIDE IS IN BYTES — `create_inner`'s extent contract, exactly as `selftest` states it.
            32,
            NAMES[k],
        )
    };
    /// The ordered strip model, and the index of `id` in it — the router's own view, assembled
    /// EXACTLY the way [`press_at`] assembles it (scan, pins, `settle(.., false)`), so a leg cannot
    /// pass against an order the router never computes.
    ///
    /// ⚠ **It drives `wm::composite()` first and reconciles NOTHING itself, and that is the point.**
    /// The registry's writer on a shipped image is [`compose`]; if this fixture assembled the ranks
    /// itself it would prove its own arithmetic and nothing about the path the operator's clicks take.
    /// This cost one real defect before it was written this way: the three `settle` calls were folded
    /// onto their lines to the RIGHT of an existing `//`, so every one of them was commented out —
    /// `compose` and `press_at` shipped unfixed, `strings kernel.elf` found no `[dock] census` in the
    /// artifact, and a fixture that assembled its own model reported PASS over the top of it. With the
    /// reconcile left to `compose`, a dead fold empties the registry, every app tile falls back to
    /// `RANK_UNSEEN + id`, the strip returns to WINDOW-ID order, and legs 2 and 3 go red.
    fn strip_model(rows: &mut Model) -> usize {
        composite_reconciled(); // DOCKID2 — WAS a bare `wm::composite();`, and that bare call is the whole of the Class 6 half of §1d. `composite()` returns IDENTICALLY whether it ran a pass or was DECLINED by `COMP_GATE`, so on the three rMBP metal sightings this fixture drove six composites, reached `dock::compose` NOT ONCE (`gmux8-logs/f11.log:3256..3298` — six `[wm] alloc` lines and ZERO `[dock] tile add`/`remove`/`census` between them and the verdict, where `compose` reconciles UNCONDITIONALLY ahead of the panel snapshot's early-out and PRINTS on every admit) and then scored a registry no pass had ever written. The helper drives the same `composite()`, asks [`RECONCILES`] whether it reached the dock, waits the holder out BOUNDED and retries, and counts drives/runs/folds for the verdict. DMGFLAKE's `composite_live` (B158, `video/wm.rs` `dmgovlp_selftest`) is the same shape one layer up; it is a non-capturing CLOSURE local to that fixture and cannot be called from here, so this is the pattern reused, not the code. ⚠ SAME-LINE fold, line-NEUTRAL (B94).
        let (n, _) = wm::dock_scan(rows, (0, 0, 0, 0));
        let n = pin_console(rows, n);
        let n = pin_shell(rows, n);
        let n = pin_quarry(rows, n);
        let n = pin_pulse(rows, n);
        settle(rows, n, false);
        n
    }

    let saved_focus = focus_get();
    let mut w = [wm::WIN_NONE; 6];
    for k in 0..3 {
        w[k] = mint(k);
    }
    if w[..3].iter().any(|&i| i == wm::WIN_NONE) {
        for &i in w.iter() {
            if i != wm::WIN_NONE {
                wm::close(i);
            }
        }
        serial_println!(":: DOCKID: fixture — table full, wins={:?} :: SKIP ::", &w[..3]);
        return;
    }
    // Register the three arrivals before anything closes: the arrival ranks are what leg 2 reads.
    let mut rows = ModelBuf::take();
    let _ = strip_model(&mut rows);

    // Close the MIDDLE window and open another. This is Peter's sequence, and `create_inner` hands
    // the new window the closed one's slot id.
    wm::close(w[1]);
    w[3] = mint(3);
    if w[3] == wm::WIN_NONE {
        for &i in [w[0], w[2]].iter() {
            wm::close(i);
        }
        serial_println!(":: DOCKID: fixture — table full at the reopen :: SKIP ::");
        return;
    }
    let recycle_ok = w[3] == w[1];

    let n = strip_model(&mut rows);
    let at = |rows: &[wm::DockEntry], n: usize, id: wm::WinId| {
        rows[..n].iter().position(|r| r.id == id)
    };
    // Leg 2 — arrival order: the survivor A, then the survivor C, then the NEW window D. On the base
    // tree D carries B's recycled id and lands between A and C.
    let order_ok = match (at(&rows, n, w[0]), at(&rows, n, w[2]), at(&rows, n, w[3])) {
        (Some(a), Some(c), Some(d)) => a < c && c < d,
        _ => false,
    };
    // Leg 3 — the registry and the table agree, in both directions.
    let mut set_ok = true;
    for s in 0..TILE_ID.hwm() {
        let id = TILE_ID.get(s).load(Ordering::Relaxed);
        if id == wm::WIN_NONE {
            continue;
        }
        if wm::winid_gen(id) != TILE_GEN.get(s).load(Ordering::Relaxed) || wm::info(id).is_none() {
            set_ok = false; // a tile that outlived its window, or names a recycled slot
        }
    }
    for r in rows[..n].iter() {
        // a live window with no tile fails; the Trash is a tile with no window
        set_ok &= r.id == TRASH_PIN_ID || fixed_rank(r.owner_asid).is_some() || tile_slot(r.id, wm::winid_gen(r.id)).is_some();
    }
    // Leg 5 — furniture is anchored: every pinned owner in the model carries its constant rank, and
    // the model is sorted by it (so the tail really is the tail).
    let mut furniture_ok = true;
    let mut last = (0, 0);
    for r in rows[..n].iter() {
        let k = (dock2_group(r), order_key(r)); // DOCK2 (B394): the ranks order a tile inside its group
        // a pin with no fixed rank would float on arrival order
        furniture_ok &= k >= last && (pin_word(r.id).is_none() || fixed_rank(r.owner_asid).is_some());
        last = k;
    }

    // Leg 6 — PINCOUNT: FOUR pins, ONE count, FIVE readers. The two COUNT-ONLY readers must report
    // the strip the painter will paint. `wm::dock_tiles` is the one that mirrored `pin_shell` alone
    // and therefore ran up to two tiles short whenever the console, Quarry or pulse pin was up — it
    // sizes `occ_clip`'s per-blit dock term and `erase_clip`'s strip rect, so short means a strip
    // tail nothing clips and a drag across it clobbers. `strip_rect` is the tenant-registry hook that
    // publishes the rect. Both are scored against `n`, the settled model this fixture assembled
    // through the mutating pin chain itself — so the leg compares the FOLD against the CHAIN, which
    // is the equivalence `pins_applied`'s header claims, rather than one copy against another.
    let tiles_probe = wm::dock_tiles_probe();
    let (cw, ch) = {
        let fb = *super::WRITER.lock();
        (fb.width(), fb.height())
    };
    let count_ok =
        tiles_probe == n && strip_rect(cw, ch) == Layout::for_panel(n, cw, ch).map(|l| l.rect());
    // ...and the half that does NOT depend on which pins happen to be up. The comparison above is
    // only conviction-bearing when a SECOND pin is live, and on the x86 `witness` desktop none can
    // be: there is no `quarry` feature in this leg, the console is routed (so its pin is suppressed
    // by design) and `pulsewin::ever_armed()` is false on every `desktop_uefi` boot. So the count
    // path is also gated STRUCTURALLY: run the mutating pin CHAIN over an empty census and the
    // `pins_applied` FOLD over the same census, and require the same answer. A pin added to the
    // chain without a `*_wanted` predicate in the fold — which is precisely what `wm::dock_tiles`
    // carried for three pins — makes the chain count higher than the fold and reds this leg on any
    // board. Local scratch, so nothing global moves: the one write in the chain is `pin_console`'s
    // `CONSOLE_WINDOWED` latch, which is idempotent and is the state `compose` already published.
    let mut probe = ModelBuf::take();
    let chain = {
        let m = pin_console(&mut probe, 0);
        let m = pin_shell(&mut probe, m);
        let m = pin_quarry(&mut probe, m);
        pin_pulse(&mut probe, m)
    };
    let chain_ok = chain == pins_applied(0, |_| false);

    // Leg 4 — the identity of the press, with TWO windows under ONE owner.
    w[4] = mint(4);
    w[5] = mint(5);
    let press_ok = if w[4] == wm::WIN_NONE || w[5] == wm::WIN_NONE {
        true // no room to run the leg; legs 1-3 and 5 still stand. Reported as `press=skip` below.
    } else {
        // Press the LOWER-id sibling's tile: `focus_changed`'s ASID raise walks the table in array
        // order, so on the base tree the HIGHER id always ends on top and this leg is deterministic.
        let (lo, hi) = if w[4] < w[5] { (w[4], w[5]) } else { (w[5], w[4]) };
        let n2 = strip_model(&mut rows);
        let (pw, ph) = {
            let fb = *super::WRITER.lock();
            (fb.width(), fb.height())
        };
        match (Layout::for_panel(n2, pw, ph), at(&rows, n2, lo)) {
            (Some(l), Some(k)) => match l.tile(k) {
                Some((tx, ty, tw, th)) => {
                    let consumed = press_at((tx + tw / 2) as i32, (ty + th / 2) as i32);
                    let z = |id| wm::info(id).map(|i| i.z).unwrap_or(0);
                    consumed && z(lo) > z(hi)
                }
                None => false,
            },
            _ => false,
        }
    };
    let press_ran = w[4] != wm::WIN_NONE && w[5] != wm::WIN_NONE;

    for &i in [w[0], w[2], w[3], w[4], w[5]].iter() {
        if i != wm::WIN_NONE {
            wm::close(i);
        }
    }
    focus_set(saved_focus);
    wm::focus_changed(saved_focus);

    let ok =
        recycle_ok && order_ok && set_ok && furniture_ok && count_ok && chain_ok && press_ok; let (drives, ran, folds) = (DOCKID_DRIVES.load(Ordering::Relaxed), DOCKID_RAN.load(Ordering::Relaxed), DOCKID_FOLDS.load(Ordering::Relaxed)); if ran < drives { serial_println!(":: DOCKID: declined drives={} ran={} folds={} budget_ms={} reconciled=false — a composite this fixture DROVE never reached `dock::compose` within the budget, so the tile registry the six legs below read was never written by a pass and is NOT SCORED. A stated skip is a property (LAWS §5): scored as a FAIL this convicts the kernel of a defect the capture does not show, and scored as a PASS it certifies a registry nothing produced. FIXTURE_FLAKES §1d Class 6, the three rMBP metal sightings (flights 8 and 11) -> SKIP ::", drives, ran, folds, DOCKID_FOLD_WAIT_MS); } // DOCKID2 — ⚠ SAME-LINE fold, line-NEUTRAL (B94). The REASON goes on its own line and the verdict below keeps its grammar: `:: DOCKID: .* reconciled=false` is the FORBID that closes this arm on the lanes where a reconcile must run (x86-wc.spec), the REQUIRE-or-skip + FORBID-the-skip shape pi4-regression.spec:2032/2052 states.
    serial_println!(
        ":: DOCKID: tiles={} closed=win{} reopened=win{} recycle={} order={} set={} furniture={} count={}/{} pins={}/{} press={} reconciled={}/{} folds={} :: {} ::",
        n,
        w[1],
        w[3],
        recycle_ok,
        order_ok,
        set_ok,
        furniture_ok,
        count_ok,
        tiles_probe,
        chain_ok,
        chain,
        if press_ran { if press_ok { "yes" } else { "no" } } else { "skip" },
        ran, drives, folds, if ran < drives { "SKIP" } else if ok { "PASS" } else { "FAIL" } // DOCKID2 — ⚠ SAME-LINE fold, line-NEUTRAL (B94). `reconciled=<ran>/<drives>` is the leg the three metal sightings were missing: it says how many of the composites this fixture DROVE actually reached `dock::compose`. `folds=` is the wall it spent waiting a `COMP_GATE` holder out — REPORTED, never gated (LAWS §5); it bounds a RETRY and no verdict term reads it. SKIP dominates PASS and FAIL because an unwritten registry leaves every leg beside it UNMEASURED, not failed.
    );
}

// ------------------------------------------------------------------------------------------------
// PINCOUNT — FOUR pins, ONE count, FIVE readers (TAIL-APPENDED: nothing above this line moved, so
// knob-off panic `Location` line numbers are untouched; PARITY.md §5.3)
// ------------------------------------------------------------------------------------------------
//
// # The defect
//
// This module grew four pins one at a time — [`pin_shell`] (appends), [`pin_quarry`] (prepends,
// `quarry`-gated), [`pin_pulse`] (appends, gated on the runtime `pulsewin::ever_armed()`) and
// [`pin_console`] (appends first, gated on the `CONSOLE_WINDOWED` latch) — and each one's header
// carries the same promise: *"applied by every reader of the model, so painter, router and occlusion
// registry cannot disagree about the tile count."*
//
// Four of the five readers kept it. [`compose`], [`press_at`], [`strip_rect`] and `dockid_selftest`
// all apply the pins. The FIFTH is `wm::dock_tiles`, which feeds `wm::occ_clip`'s per-window-blit
// dock term and `wm::erase_clip`'s strip rect, and it mirrored **`pin_shell` alone** — by hand, with
// its own transcription of that pin's condition and its own `+ 1`. So on any desktop where the
// console, Quarry or the pulse instrument is CLOSED, the occlusion clip was sized for a strip up to
// two tiles narrower than the one the painter drew, and a window dragged across the uncovered tail
// clobbered it until the next damage pass repainted the strip. Exactly the defect the `SHELLPIN`
// `+ 1` was added to fix, re-entered once per pin added after it.
//
// # The fix, and why it is not a fifth transcription
//
// [`pins_applied`] is the ONE definition of the pin arithmetic: the four conditions, in application
// order, under the same per-pin `n < MAX_WINDOWS` cap the mutating chain applies. Each pin's
// condition is stated ONCE, in a `*_wanted` predicate that the pin itself consults, so a pin and the
// count cannot drift — changing a pin's rule changes both, or compiles as neither.
//
// `wm::dock_tiles` calls it on the rows its caller already holds; [`strip_rect`], which wants the
// count and nothing else, calls it instead of assembling a model it then throws away. The other
// three readers need the pinned ROWS (to paint them, to route a press to them, to order them), so
// they keep the mutating chain — which is the same fold, and the predicates are shared.
//
// ## The lock hazard this shape exists to respect
//
// `wm::dock_tiles` may NOT call `wm::dock_scan`: its callers (`occ_clip` inside the blit loop, and
// `erase_clip`) are already holding the window TABLE, and `dock_scan` takes it. That is why the
// census is passed in as a CLOSURE over rows the caller has in hand rather than gathered here, and
// why [`pins_applied`] is pure — it reads runtime cells (`pulsewin::ever_armed`, `console_is_routed`,
// `CONSOLE_WINDOWED`) and writes none. The one write in the pin chain, `pin_console`'s latch of
// `CONSOLE_WINDOWED`, stays in `pin_console` and runs from `compose` alone.
//
// ## Why a fold over the bare scan equals the mutating chain
//
// The pins do not interact. Each tests a DISTINCT owner — `KERNEL_OWNER_CONSOLE`,
// `KERNEL_OWNER_DESKTOP`, `quarry::OWNER` — or, for pulse, no owner at all (`is_open()` is a runtime
// cell, not a row scan). A pin therefore cannot see, or be suppressed by, a row an earlier pin
// inserted, so applying the four to a bare `dock_scan` census gives the same count as applying them
// to the progressively pinned model. Only the per-pin cap is order-sensitive, and [`pins_applied`]
// applies it in the same order for the same reason.

/// PINCOUNT — the census a pin's condition asks its caller: **is there a live dock-addressable row
/// with this owner?** A closure rather than a slice because the two count-only readers hold
/// different things — `strip_rect` a scanned `DockEntry` model, `wm::dock_tiles` the raw window
/// table it may not re-scan under the lock its caller holds.
type Present<'a> = &'a dyn Fn(u64) -> bool;

/// PINCOUNT — [`pin_console`]'s condition, stated once. The `console_is_routed()` term is the LIVE
/// arm (a live console row is its own raise route and a second tile would be a second console).
/// APPPIN: no "has a console window ever existed" term — the console is a pinned app and its tile is
/// permanent, on every desktop, whether or not this boot has minted its window yet.
fn pin_console_wanted(n: usize, present: Present<'_>) -> bool {
    true /* WINDOWCAP-2: no strip cap — the layout overflows */
        && dp_is_pinned(0)
        && !crate::video::fbcon::console_is_routed()
        && !present(wm::KERNEL_OWNER_CONSOLE)
}

/// PINCOUNT — [`pin_shell`]'s condition, stated once: one live shell window max.
fn pin_shell_wanted(n: usize, present: Present<'_>) -> bool {
    true /* WINDOWCAP-2: no strip cap — the layout overflows */ && dp_is_pinned(1) && !present(wm::KERNEL_OWNER_DESKTOP)
}

/// PINCOUNT — [`pin_quarry`]'s condition, stated once. `cfg`-gated in both polarities exactly as the
/// pin is, so a build without the file manager counts no tile for it and compiles no reference to it.
#[cfg(feature = "quarry")]
fn pin_quarry_wanted(n: usize, present: Present<'_>) -> bool {
    true /* WINDOWCAP-2: no strip cap — the layout overflows */ && dp_is_pinned(2) && !present(crate::video::quarry::OWNER)
}

/// PINCOUNT — the erasing twin. No file manager, no tile, and the count is unchanged.
#[cfg(not(feature = "quarry"))]
#[inline(always)]
fn pin_quarry_wanted(_n: usize, _present: Present<'_>) -> bool {
    false
}

/// PINCOUNT — [`pin_pulse`]'s condition, stated once. It takes no census: the instrument's presence
/// is two runtime cells, and `ever_armed()` is false on every board that never had the window (every
/// x86 `desktop_uefi` desktop), which is what keeps this pin off those images entirely.
fn pin_pulse_wanted(n: usize) -> bool {
    true /* WINDOWCAP-2: no strip cap — the layout overflows */
        && crate::video::pulsewin::ever_armed()
        && !crate::video::pulsewin::is_open()
}

/// PINCOUNT — **how many tiles the four pins add to a census of `n` dock-addressable rows.**
///
/// The one place the pin arithmetic lives. Pure: no lock, no allocation, no store — see the block
/// header for why `wm::dock_tiles` could not have called `dock_scan` instead, and for why folding
/// over a bare census is equivalent to the mutating chain [`compose`] runs.
///
/// Never a hand-rolled `+ N`: a pin added to the chain above without a `*_wanted` predicate here is
/// a pin the occlusion clip cannot see, which is the defect this exists to close.
pub(super) fn pins_applied(n: usize, present: impl Fn(u64) -> bool) -> usize {
    let mut n = n;
    if pin_console_wanted(n, &present) {
        n += 1;
    }
    if pin_shell_wanted(n, &present) {
        n += 1;
    }
    if pin_quarry_wanted(n, &present) {
        n += 1;
    }
    if pin_pulse_wanted(n) {
        n += 1;
    }
    for i in DP_FIRST_EXTRA..DP_PINS.len() { if dp_extra_wanted(i, n, &present) { n += 1; } } n += TRASH_TILES; // DOCKPIN — the three table-driven pins (activity, settings, editor), folded through the SAME predicate `pin_pulse` (the chain's tail) applies, so `wm::dock_tiles` and `strip_rect` count the strip the painter paints.
    n
}

// =================================================================================================
// QUARRYDOCK (2026-09-16) — **the pin set, named on the wire, once per boot.**
// =================================================================================================
//
// Peter, flights 8 and 9 on the rMBP: *"there is no quarry"* — both boots. The flight-8 capture
// (`~/unaos-bench/capture/rmbp12-flight8/ttyUSB0.log`) could not say WHY, and that is the gap this
// block closes. It holds 287 `[dock]` lines; every census among them reads `tiles=3` and names the
// live rows by `(id, gen)` — `[dock] census tiles=3 win:gen=3:1,1:1,2:2` — so a reader learns the
// strip had three tiles and learns NOTHING about which pins the image was built to carry. The one
// line on that wire that answers the question is not a dock line at all:
//
//     :: APPQUIT: app=quarry not compiled (UNAOS_QUARRY unset) — no window to quit :: SKIP ::
//
// A taskbar census that cannot state its own pin set sends the next reader to another subsystem's
// witness to find out what the taskbar contains. So this prints, once, on the first composed strip:
//
//     [dock] pins=2 quarry=no console=yes shell=yes pulse=no tiles=3 quarry_compiled=no ::
//
// `quarry_compiled` is `cfg!(feature = "quarry")` and is the field that separates the two failures
// a bare `quarry=no` conflates: **not in the image** (the flight-8 answer — the module is absent,
// `pin_quarry` is its `#[cfg(not(feature = "quarry"))]` twin, and no press can ever mint a tile) from
// **in the image and not pinned right now** (a live Quarry window owns its own row, or the pin was
// declined). Those two want opposite repairs, and the flight capture forced a guess between them.
//
// ONE-SHOT, and the latch is spent on the first NON-EMPTY strip rather than the first call: `compose`
// runs before there is anything to compose (flight 8's first `[dock] live` reports `passes=1
// paints=0`), and a census of an empty model would report `console=no shell=no` about a desktop that
// simply had not been built yet. Cost on every later pass is one relaxed load, the same toll
// `pin_pulse_wanted` already pays.
//
// Arch-neutral by construction — it reads the settled model `compose` assembled, which is the same
// model on both chips (R16: subsystem, never board). The go-red is the brief's: drop `pin_quarry`
// from `compose`'s chain and this line reads `quarry=no` with `quarry_compiled=yes`, which is the
// second of the two failures above and is distinguishable on the wire from the first.
static PINS_CENSUS_DONE: AtomicBool = AtomicBool::new(false);

/// QUARRYDOCK — the file manager's owner id, or `None` when the module is not in this image.
///
/// `cfg`-gated in both polarities exactly as [`pin_quarry`] and `pin_quarry_wanted` are, so a build
/// without the file manager compiles no reference to `quarry::OWNER` and the census still answers.
#[cfg(feature = "quarry")]
#[inline(always)]
fn quarry_owner() -> Option<u64> {
    Some(crate::video::quarry::OWNER)
}

/// QUARRYDOCK — the erasing twin. No file manager, no owner, and no live row can be one.
#[cfg(not(feature = "quarry"))]
#[inline(always)]
fn quarry_owner() -> Option<u64> {
    None
}

/// QUARRYDOCK — the three-letter answer, so the line is greppable rather than parsed.
#[inline(always)]
fn yn(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

/// QUARRYDOCK — **print the pin census once, on the first strip that has tiles.**
///
/// Takes the SETTLED model (after `settle`), so the counts are the ones the painter paints and the
/// router routes over — not the pre-pin scan. A pinned tile is recognised by [`pin_word`], the same
/// accessor [`census`] names tiles with; a LIVE window belonging to one of the three apps is
/// recognised by its owner, so `quarry=yes` is true whether the file manager is up or pinned closed.
fn pins_census_once(rows: &[wm::DockEntry], n: usize) {
    if n == 0 || PINS_CENSUS_DONE.load(Ordering::Relaxed) {
        return;
    }
    if PINS_CENSUS_DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let qown = quarry_owner();
    let mut pins = 0usize;
    let (mut quarry, mut console, mut shell, mut pulse) = (false, false, false, false);
    for r in rows[..n].iter() {
        match pin_word(r.id) {
            Some(w) => {
                pins += 1;
                match w {
                    "quarry" => quarry = true,
                    "console" => console = true,
                    "shell" => shell = true,
                    _ => pulse = true,
                }
            }
            None => {
                if qown == Some(r.owner_asid) {
                    quarry = true;
                }
                if r.owner_asid == wm::KERNEL_OWNER_CONSOLE {
                    console = true;
                }
                if r.owner_asid == wm::KERNEL_OWNER_DESKTOP {
                    shell = true;
                }
            }
        }
    }
    crate::bootlog_println!(
        "[dock] pins={} quarry={} console={} shell={} pulse={} tiles={} quarry_compiled={} ::",
        pins,
        yn(quarry),
        yn(console),
        yn(shell),
        yn(pulse),
        n,
        yn(cfg!(feature = "quarry"))
    );
}

// ------------------------------------------------------------------------------------------------
// DOCKID2 — WHERE A RANK COMES FROM, and a fixture that knows whether the pass it drove ever RAN
// (TAIL-APPENDED: nothing above this line moved, so knob-off panic `Location` line numbers are
// untouched; PARITY.md §5.3, B94)
// ------------------------------------------------------------------------------------------------
//
// Two defects, measured separately, priced separately, fixed separately. Both are DOCKID's, neither
// is the one B150's brief specified, and the diagnosis that replaced it is FLAKEFIX2's (rmbp-ledger
// B159, FIXTURE_FLAKES §1d) read off the wire rather than inferred.
//
// # 1. The writer ranked against a model it had already stopped holding
//
// [`reconcile`] was handed `(rows, n)` by [`settle`] — the model [`compose`] scanned at the TOP of
// the pass. Anything allocated after that scan was invisible to the reconcile that followed it, and
// was admitted by the NEXT pass instead, walked in window-table order beside whatever had arrived
// since. `gored-b3-serial.log:1219..1238` is the whole defect in five lines: `idC` allocated at
// `1219`, the reconcile at `1224` admitting `idA` and `idB` and not `idC`, the census at `1227`
// publishing `tiles=4` with `idC` live and TILELESS, then `idD` at `seq=17` and `idC` at `seq=18` —
// the ELDER window given the LATER rank. The same six windows on a green boot
// (`g2-test-x86-wc.log:2022/2032`) give `idC` 17 and `idD` 18. `order_ok` asserts `a < c && c < d`
// and `c < d` is exactly what the reversal breaks.
//
// **The fix is one word: the writer SCANS.** [`reconcile`] takes no model at all now; it calls
// `wm::dock_scan` itself, immediately before it mutates, so the rows it ranks are the rows as they
// stand AT ADMISSION. A window created between the caller's scan and this one is admitted by THIS
// pass, in its own arrival order, and a window created after this scan is admitted by the next pass
// — after every window this one admitted. Ranks are therefore monotone in the order the reconciles
// SEE arrivals, and the interval in which an arrival can be missed collapses from a whole composite
// pass (scan → pins → layout → settle) to the few instructions between `dock_scan` returning and the
// admit loop reading it.
//
// **The residual, named rather than left for the next reader to find.** Two windows allocated
// between one reconcile and the next are still admitted in ONE pass, and that pass walks them in
// window-table (id) order, so a recycled low id can still take the lower rank of the two. Closing
// THAT needs an allocation stamp the window table does not carry — `wm::DockEntry` has `id`,
// `owner_asid`, `title`, `title_len`, `visible`, `focused` and nothing monotone — so it is a
// `video/wm.rs` change and is not this branch's. What it is NOT is the measured defect: in the
// capture the two windows were eleven lines and one whole reconcile apart.
//
// **What did NOT move.** The single-writer rule: [`compose`]'s `settle(.., true)` is still the only
// caller that reconciles on a shipped image. LOCKFIX's rule for the router: [`press_at`] reaches
// [`settle`] with `reconciling=false`, allocates nothing and takes no panel lock, and this scan is on
// the compose path only. The cost that DID move is one extra `wm::dock_scan` per composite pass — a
// second acquire of the window table on a path that already takes it once, the same lock in the same
// masked context, no new wait CLASS — and the `[dock]` ledger tail is where it is measured.
//
// # 2. The fixture scored a registry that no pass had written
//
// `dock::compose` reconciles UNCONDITIONALLY, ahead of the panel snapshot's early-out, and PRINTS on
// every admit and every retire. So an ABSENCE of `[dock] tile add` over a whole fixture is not a
// quiet reconcile — it is NO reconcile. `gmux8-logs/f11.log:3256..3298` has six `[wm] alloc` lines,
// zero `[dock]` lines, and then `:: DOCKID: … order=false set=false … :: FAIL ::`. `wm::composite()`
// had been DECLINED — `COMP_GATE` held by a sibling core, five real ones on the rMBP — and the
// fixture scored the registry that call was supposed to publish. That is Class 6 word for word, and
// it is the mechanism DMGFLAKE (B158) found and closed in `[dmgovlp]` one layer up.
//
// [`composite_reconciled`] is that cure here. It is DMGFLAKE's shape and not DMGFLAKE's code:
// `composite_live` is a non-capturing closure local to `wm::dmgovlp_selftest` and nothing exports
// it, so the pattern is reused from the outside. The witness is different too, and deliberately —
// `WCSER_DECLINED` answers "did `COMP_GATE` turn a pass away", [`RECONCILES`] answers the question
// the fixture actually has, "did the registry get written", which is also false when a pass is
// refused for a reason `COMP_GATE` knows nothing about (PANELREFUSE Tier 1 declines the whole pass
// above the gate, on both arches).
//
// The verdict gains `reconciled=<ran>/<drives> folds=<n>`, and `ran < drives` makes it `:: SKIP ::`
// with its own witness line carrying `reconciled=false`. Never a PASS — nothing was measured. Never
// a FAIL — a FAIL here convicts the kernel of a defect the capture does not show, which is what all
// three metal sightings did. A stated skip is a property (LAWS §5), and the spec closes the arm
// where it must not fire: `x86-wc.spec` FORBIDs `:: DOCKID: .* reconciled=false` beside a REQUIRE
// that accepts PASS or SKIP — pi4-regression.spec:2032/2052's shape, where the REQUIRE catches the
// ABSENCE that `mbench`'s DEFAULT_FORBIDS structurally cannot see and the FORBID catches the skip.

/// DOCKID2 — the fixture's fold budget in milliseconds. DMGFLAKE's `FOLD_WAIT_MS` reasoning, applied
/// to this fixture's own pass: comfortably over the worst honest TCG composite tail (`[comp2]
/// pass_us` means ~4 ms, 170 ms observed tail) and far under any wedge threshold, so waiting a
/// holder out can never mask a hang — a hang exhausts the budget and SKIPs, which is a report.
#[cfg(feature = "witness")]
const DOCKID_FOLD_WAIT_MS: u64 = 250;
/// DOCKID2 — spins between wall re-reads while a holder is waited out. `wm`'s `COMP_GATE` is private
/// to that module, so unlike `composite_live` this loop cannot watch the gate itself; it paces on the
/// wall alone and simply re-drives. Conservative in the only direction that matters: it costs a
/// re-composite, never a verdict.
#[cfg(feature = "witness")]
const DOCKID_FOLD_SPIN_MAX: u32 = 4096;
/// DOCKID2 — composites [`dockid_selftest`] drove.
#[cfg(feature = "witness")]
static DOCKID_DRIVES: AtomicU64 = AtomicU64::new(0);
/// DOCKID2 — of those, the ones that reached [`reconcile`]. `ran < drives` is the SKIP.
#[cfg(feature = "witness")]
static DOCKID_RAN: AtomicU64 = AtomicU64::new(0);
/// DOCKID2 — re-drives spent waiting a holder out. REPORTED on the verdict, never gated on.
#[cfg(feature = "witness")]
static DOCKID_FOLDS: AtomicU64 = AtomicU64::new(0);

/// DOCKID2 — **drive a composite and know whether it reconciled.** Returns `true` iff the registry
/// was written by a pass during this call.
///
/// `wm::composite()` returns identically whether it ran or was declined, so the answer comes from
/// [`RECONCILES`] instead: a delta means `dock::compose` ran its `settle(.., true)`. A SIBLING core's
/// compose moves the same counter and is counted as success — correctly, because the fixture's
/// question is whether the registry was written while its windows were live, not by whom. The
/// declined pass CLEARS NOTHING, so the damage it did not service is still on the table and the
/// re-drive carries it.
#[cfg(feature = "witness")]
fn composite_reconciled() -> bool {
    DOCKID_DRIVES.fetch_add(1, Ordering::Relaxed);
    let w0 = crate::arch::ms();
    loop {
        let r0 = RECONCILES.load(Ordering::Relaxed);
        wm::composite();
        if RECONCILES.load(Ordering::Relaxed) != r0 {
            DOCKID_RAN.fetch_add(1, Ordering::Relaxed);
            return true;
        }
        DOCKID_FOLDS.fetch_add(1, Ordering::Relaxed);
        if crate::arch::ms().wrapping_sub(w0) >= DOCKID_FOLD_WAIT_MS {
            return false;
        }
        let mut spins = 0u32;
        while spins < DOCKID_FOLD_SPIN_MAX && crate::arch::ms().wrapping_sub(w0) < DOCKID_FOLD_WAIT_MS {
            spins += 1;
            core::hint::spin_loop();
        }
    }
}

// ------------------------------------------------------------------------------------------------
// DOCKVAC — leg 6's after-sample waits for the strip's own re-pack (TAIL-APPENDED: nothing above this
// block moved, so knob-off panic `Location` line numbers are untouched; B94, PARITY.md §5.3)
// ------------------------------------------------------------------------------------------------
//
// FIXTURE_FLAKES §1e, rmbp-ledger B187. `selftest` leg 6 sampled [`SLOT`] before and after closing
// its three rows and required the packed rect to CHANGE. [`SLOT`] has exactly one writer, [`compose`]
// (its `SLOT.store` / `SLOT.clear`), and `compose` runs only inside a composite pass. The fixture's
// passes were the three `wm::composite()` calls at the tail of each `wm::close`, and on x86 each of
// those compare-exchanges `COMP_GATE` and takes the DECLINE arm when a sibling core holds it: stores
// `COMP_PENDING`, composites nothing, returns — identically to a pass that ran. gate10's red
// (`logs/foldgate/g10-test-x86-wc.log:2127..2147`) is that event on the wire: a sibling core's pass
// printed `[dock] tile remove win=1 … reason=close` BETWEEN the row free and `[wc-a] close win=1`,
// then did not print its `[dock] census` until AFTER the verdict, and no `tile remove` for win 2 or 3
// appears before the verdict at all — the fixture's own three passes were all turned away while that
// holder was stalled. Every green in the corpus shows `tile remove` + `census` after EACH close,
// before the verdict. The red's `[strip] vacate tenant=dock … -> SCENE-RESTORE` line is NOT the
// fixture's vacate: that line is latched once per boot (`SAID_RESTORE` in `strip::vacate`) and in
// every capture it is the boot's FIRST dock shrink, ~230 lines ahead of the fixture.
//
// The cure is DMGFLAKE's (B158) and DOCKID2's (B165) shape, not their code: re-drive the pass,
// bounded, until the thing the fixture reads has been written by a pass that saw the closes. The
// settle predicate is "[`SLOT`] holds the rect the CURRENT model demands" — [`strip_rect`], the
// tenant registry's own reader of the pinned count — and NOT "the rect changed", because a wait on
// the leg's own inequality would stop the moment any pass moved the rect and would be the verdict
// wearing a loop. The verdict (since DOCKVAC2: both samples SETTLED, `rect_before != 0`, `rect_after != rect_before`): under the defect the leg
// was written for — a strip that shrinks without re-publishing its rect — the slot never reaches the
// model's rect, the budget runs out, and the leg reds — now also when either sample did not settle.
//
// The wait is REPORTED (LAWS §5), and since DOCKVAC2 the verdict reads its outcome: one line per sample, `[dock] vacate settle leg=<before|after> folds=<n>
// wait_ms=<ms> reconciles=<r> budget_ms=250 -> SETTLED | UNSETTLED why=…`. `reconciles=` is the
// [`RECONCILES`] delta across the wait — how many passes reached `compose` while the fixture waited,
// on ANY core — so an exhausted budget names which of the two it was: `why=no-pass` (the gate was
// held for the whole budget: a new and reportable fact, read `[wcser]` beside it) or `why=pass-ran`
// (passes reached `compose` and the slot still did not follow: the STRIP's defect, never re-run
// away). The line carries no `FAIL`, `SKIP` or `PASS` token, so it trips no DEFAULT_FORBID and
// satisfies no REQUIRE; the `:: DOCK: strip` line and its `x86-witness.spec` pin are unchanged.

/// DOCKVAC — **wait out the strip's re-pack around leg 6's closes; return the sample and whether it settled** (`leg` = `before`, DOCKVAC2, or `after`).
///
/// Budget is DOCKID2's [`DOCKID_FOLD_WAIT_MS`]; pacing is one parked tick per fold (DOCKVAC2; was [`DOCKID_FOLD_SPIN_MAX`] spins),
/// reused and not re-derived: the same pass, the same TCG tail, the same wedge margin. DOCKID2's
/// counters are NOT touched — `:: DOCKID:`'s `reconciled=`/`folds=` fields are scored by the spec and
/// must keep counting that fixture's drives alone.
#[cfg(feature = "witness")]
fn vacate_settle(pw: usize, ph: usize, leg: &'static str) -> (u64, bool) {
    let w0 = crate::arch::ms();
    let r0 = RECONCILES.load(Ordering::Relaxed);
    let settled = || SLOT.packed() == strip::pack_rect(strip_rect(pw, ph));
    let mut folds = 0u64;
    let mut ok = settled();
    while !ok && crate::arch::ms().wrapping_sub(w0) < DOCKID_FOLD_WAIT_MS {
        folds += 1;
        wm::composite();
        ok = settled();
        if !ok {
            // DOCKVAC2 (SR10247 round 3, review): park one tick between folds — WAS a DOCKID_FOLD_SPIN_MAX
            // `spin_loop` busy-wait on this core; the holder it waits for may need this core's tick to finish.
            crate::arch::sched::sleep_ticks(1);
        }
    }
    let ran = RECONCILES.load(Ordering::Relaxed).wrapping_sub(r0);
    serial_println!(
        "[dock] vacate settle leg={} folds={} wait_ms={} reconciles={} budget_ms={} -> {}",
        leg, folds,
        crate::arch::ms().wrapping_sub(w0),
        ran,
        DOCKID_FOLD_WAIT_MS,
        if ok { "SETTLED" } else if ran == 0 { "UNSETTLED why=no-pass" } else { "UNSETTLED why=pass-ran" }
    );
    (SLOT.packed(), ok)
}

// ---------------------------------------------------------------------------
// DOCKRUN — the dock as a person expects it (R49). M1 pip, M2 running tile and M3 raise already exist
// (every live window IS a tile; `paint` lights the pip; `press_at` raises). This block adds M4: the
// running tile's menu (Quit, Keep in Dock / Remove from Dock), opened by a right-click or a 600 ms hold.
// The menu RECT is exposed ([`menu_rect`]); painting it is the compositor's (not wired here).
// ---------------------------------------------------------------------------

/// Hold time that turns a press on a running tile into the menu, ms.
const LONGPRESS_MS: u64 = 600;
const MENU_ITEMS: usize = 6; // DOCK2 (B394): Keep in Dock, Open at Login, Show in Quarry, Show All Windows, Hide, Quit (PREFSUI R91 added Open at Login)
static MENU_OPEN: AtomicBool = AtomicBool::new(false);
static MENU_OWNER: AtomicU64 = AtomicU64::new(0);
static MENU_TILE: AtomicU64 = AtomicU64::new(0);
/// Long-press arm: owner held down (0 = none), tile index, press time.
static LP_OWNER: AtomicU64 = AtomicU64::new(0);
static LP_TILE: AtomicU64 = AtomicU64::new(0);
static LP_T0: AtomicU64 = AtomicU64::new(0);
/// Owners kept in the dock for this boot (0 = empty slot). A toggle, not persisted past the boot.
static KEPT: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
/// Arch-registered quit path (the close-box's `wc_close_click`); `0` = fall back to `wm::close_owner`.
static QUIT_HOOK: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Register the close-box's owner-kill path so a menu Quit does exactly what the close box does.
pub fn set_quit_hook(f: fn(wm::WinId, u64) -> &'static str) { QUIT_HOOK.store(f as usize, Ordering::Release); }

/// Is this scan row a real window (not a synthetic pin)? The running indicator's predicate.
fn row_running(r: &wm::DockEntry) -> bool { r.id != wm::WIN_NONE && r.id < wm::WIN_ID_SENTINEL_FLOOR } // WINDOWCAP-2: a real id, not a pin sentinel

pub fn is_kept(owner: u64) -> bool { if let Some(i) = dp_spec_of_owner(owner) { return dp_is_pinned(i); } KEPT.iter().any(|k| k.load(Ordering::Relaxed) == owner) }

/// Toggle the pin flag for `owner`; returns the new state.
pub fn toggle_keep(owner: u64) -> bool {
    if let Some(i) = dp_spec_of_owner(owner) { return dp_toggle(i); } // DOCKPIN — a table app: the pin set is the state, and it is saved to `system.dock.pins` by the service pass.
    for k in KEPT.iter() {
        if k.compare_exchange(owner, 0, Ordering::AcqRel, Ordering::Relaxed).is_ok() { return false; }
    }
    for k in KEPT.iter() {
        if k.compare_exchange(0, owner, Ordering::AcqRel, Ordering::Relaxed).is_ok() { return true; }
    }
    false
}

/// Quit `owner` through the close-box path when registered, else `wm::close_owner`.
pub fn quit_owner(win: wm::WinId, owner: u64) -> &'static str {
    if let Some(s) = super::sysmenu::quit_request(win, owner, "dock") { return s; } // APPMENU2 M6 — a ring-3 app is ASKED first (close request, kill after the bound)
    let h = QUIT_HOOK.load(Ordering::Acquire);
    if h != 0 {
        // SAFETY: only `set_quit_hook` stores here, always a valid `fn(WinId, u64) -> &'static str`.
        let f: fn(wm::WinId, u64) -> &'static str = unsafe { core::mem::transmute(h) };
        return f(win, owner);
    }
    if wm::close_owner(owner) > 0 { "closed" } else { "norow" }
}

/// The strip model exactly as the router assembles it, plus the layout.
fn router_model(rows: &mut Model) -> Option<(usize, Layout)> {
    let (n, _) = wm::dock_scan(rows, (0, 0, 0, 0)); dp_refresh(&*rows, n);
    let n = pin_console(rows, n); let n = pin_shell(rows, n); let n = pin_quarry(rows, n); let n = pin_pulse(rows, n);
    settle(rows, n, false);
    let (pw, ph) = { let fb = *super::WRITER.lock(); if !fb.is_ready() { return None; } (fb.width(), fb.height()) };
    Some((n, Layout::for_glass(n, pw, ph)?))
}

/// The strip rect grown upward by the menu band `mb` (0 = the plain strip).
fn ext_rect(l: &Layout, mb: usize) -> (usize, usize, usize, usize) { (l.x, l.y - mb, l.w, l.h + mb) }

/// The open menu, placed in a band above the strip. `band` rows tall (menu + one PAD gap).
#[derive(Clone, Copy)]
struct MenuGeo { mx: usize, my: usize, mw: usize, mh: usize, band: usize, hover: usize, keep: bool, rows: usize, owner: u64 }

/// Geometry of the open menu over `rows`, clamped inside the strip's width; closes the menu when its
/// tile no longer names the owner that opened it. `hover` is the row under the pointer (`MENU_ITEMS` =
/// none) and is read only when `dims` is given.
fn menu_geo(l: &Layout, rows: &[wm::DockEntry], dims: Option<(usize, usize)>) -> Option<MenuGeo> {
    if !MENU_OPEN.load(Ordering::Acquire) { return None; }
    let (t, owner) = (MENU_TILE.load(Ordering::Relaxed) as usize, MENU_OWNER.load(Ordering::Relaxed));
    if t >= rows.len() || rows[t].owner_asid != owner { MENU_OPEN.store(false, Ordering::Release); return None; }
    let (tx, ty, _, _) = l.tile(t)?;
    let band_px = super::crystal::sheet::BAND(); // MENUS2 (B652): the published rect is the OUTER one — the sheet's shadow band on the body's right and at its foot (MENUSCRAFT §2); every hit test below reads `sheet::body`
    let mw = (18 * CELL_W() + 2 * PAD() + band_px).min(if l.vert { MAX_STRIP_W } else { l.w }); // PREFSUI: `[x] Open at Login` is the widest row
    let nrows = if owner == TRASH_OWNER { 1 } else { MENU_ITEMS + menu_win_rows(owner) + menu_new_rows(owner) }; // ONEINSTANCE (B734): + the `New Window` row after the window rows (file tail). WINDOWLIST M3; DOCK2 M6 the Trash's one item — one extra row per window when the app has more than one
    let mh = nrows * TILE_H() + band_px;
    let band = if l.vert { 0 } else { mh + PAD() }; // DOCK2: a side dock's menu stands BESIDE the tile, as its own rect
    if l.y < band { return None; }
    let (mx, my) = if l.vert { (if position() == 1 { l.x + l.w + PAD() } else { l.x.saturating_sub(PAD() + mw) }, ty.min((l.y + l.h).saturating_sub(mh))) } else { (tx.min(l.x + l.w - mw), l.y - band) };
    let mut hover = nrows;
    if let Some((pw, ph)) = dims {
        let (cx, cy) = crate::pal::cursor::pos(pw as i32, ph as i32);
        let (cx, cy) = (cx.max(0) as usize, cy.max(0) as usize);
        let (bx0, by0, bw, bh) = super::crystal::sheet::body((mx, my, mw, mh)); // MENUS2: the hover lives in the body, never on the band
        if cx >= bx0 && cx < bx0 + bw && cy >= by0 && cy < by0 + bh { hover = (cy - my) / TILE_H(); }
    }
    let hover = if dims.is_some() { walk_lit(hover, nrows) } else { hover }; Some(MenuGeo { mx, my, mw, mh, band, hover, keep: is_kept(owner), rows: nrows, owner }) // F39MENUKEYSONE (B1123): the walk's sel is the lit row (LINE-NEUTRAL)
}

/// Menu band row `j` (0 = top of the band) as logical colours into `out[0..l.w]`: the desktop where the
/// menu is not (the tenant's convention for pixels it does not own), the SHEET where it is (MENUS2, B652:
/// `crystal::sheet`, MENUSCRAFT's one painter for every menu); the hovered row on the accent pill.
fn menu_row(out: &mut [u32], l: &Layout, g: Option<MenuGeo>, j: usize, under: &super::crystal::sheet::Under) {
    for i in 0..l.w { out[i] = wm::DESKTOP_BG; }
    let Some(g) = g else { return };
    menu_box(out, l.w, g.mx - l.x, g, j, under);
}

/// The menu box's row `j` drawn at `bx` in a row `ow` wide (the band above a bottom dock, or a side dock's own rect).
///
/// MENUS2 (B652) — MENUSCRAFT §9's change, exactly: the row is `sheet::row` first (all four corners round, because a
/// context menu floats; the `under` is the scene estimate the SHARD and window menus blend their band over), then the
/// hovered item's `sheet::pill`, the label in the sheet's inks (`on_accent` on the pill), and `seal_row` over the menu's
/// span so no pixel is pure white (MENU-UNDER's cursor-FILL guard). The face panel, its keyline and the full-width
/// accent row are gone.
fn menu_box(out: &mut [u32], ow: usize, bx: usize, g: MenuGeo, j: usize, under: &super::crystal::sheet::Under) {
    use super::crystal::sheet;
    if j >= g.mh || bx + g.mw > out.len() { return; }
    let r: strip::Rect = (g.mx, g.my, g.mw, g.mh);
    let (_, _, bw, bh) = sheet::body(r);
    sheet::row(&mut out[bx..bx + g.mw], r, j, under, false);
    if j < bh {
        let (row, sy0) = (j / TILE_H(), (j % TILE_H()) as isize - ((TILE_H() - CELL_H()) / 2) as isize);
        let hot = row == g.hover;
        if hot { sheet::pill(&mut out[bx..bx + g.mw], bw, j, row * TILE_H(), TILE_H()); }
        let ink = if hot { sheet::on_accent() } else { sheet::text_primary() };
        let mut wbuf = [0u8; wm::MAX_TITLE];
        let label: &[u8] = if g.owner == TRASH_OWNER { b"Empty Trash..." } else if row < MENU_ITEMS { menu_label(row, g.keep, open_at_login(g.owner)) } else if row - MENU_ITEMS >= menu_win_rows(g.owner) { b"New Window" } else { let (_, n) = menu_win_row(g.owner, row - MENU_ITEMS, &mut wbuf); &wbuf[..n] }; // ONEINSTANCE (B734): the row after the window rows is `New Window`. WINDOWLIST M3; DOCK2 the six items
        if sy0 >= 0 { super::text::draw_row(out, (bx + bw).min(ow), label, bx + sheet::INSET() + PAD(), sy0 as usize, ink, false, FACE); }
    }
    sheet::seal_row(&mut out[bx..bx + g.mw]);
}

/// MENUS2 (B652) — `tests menuscraft`'s `dock_menu=` leg: the tile menu's painter over a synthetic one-row (Trash)
/// geometry and the flat scene, read off the SAME `menu_box` the live band paints through. True when the body's
/// top-left corner pixel is not the face (rounded: a floating sheet), the hovered row carries the accent pill inside
/// the inset and not outside it, the band row under the body is darker than the scene (the `elev.2` lift), and no
/// painted pixel is pure white.
pub fn sheet_probe() -> bool {
    use super::crystal::sheet;
    let band = sheet::BAND();
    let g = MenuGeo { mx: 0, my: 0, mw: 18 * CELL_W() + 2 * PAD() + band, mh: TILE_H() + band, band: 0, hover: 0, keep: false, rows: 1, owner: TRASH_OWNER };
    let (_, _, bw, bh) = sheet::body((g.mx, g.my, g.mw, g.mh));
    let under = sheet::Under::none();
    let mut out = alloc::vec![0u32; g.mw];
    let mut white = 0usize;
    let mut paint = |j: usize, out: &mut alloc::vec::Vec<u32>| { out.fill(0); menu_box(out, g.mw, 0, g, j, &under); white += out.iter().filter(|&&c| c & 0x00FF_FFFF == theme::pure_white()).count(); };
    paint(0, &mut out);
    let corner = out[0] != sheet::surface_overlay();
    paint(bh / 2, &mut out);
    let probe_x = bw - sheet::INSET() - 2; // past the label, inside the pill
    let pill = out[probe_x] == sheet::accent_fill() && out[sheet::INSET() / 2] != sheet::accent_fill();
    paint(bh + 1, &mut out);
    let luma = |c: u32| (((c >> 16) & 255) * 77 + ((c >> 8) & 255) * 150 + (c & 255) * 29) >> 8;
    let shadow = luma(out[bw / 2]) < luma(theme::DESKTOP_BG);
    super::crystal::walk::probe() & (corner && pill && shadow && white == 0) // F39MENUKEYSONE (B1123): the menu key walker's KAT rides this leg (`[menu] walk`, printed every run)
}

/// The open menu's box (x, y, w, h), or `None` when closed. Same geometry the painter draws from.
pub fn menu_rect() -> Option<(usize, usize, usize, usize)> {
    let mut rows = ModelBuf::take();
    let (n, l) = router_model(&mut rows)?;
    menu_geo(&l, &rows[..n], None).map(|g| (g.mx, g.my, g.mw, g.mh))
}

pub fn menu_open() -> bool { MENU_OPEN.load(Ordering::Acquire) }
pub fn menu_close() { MENU_OPEN.store(false, Ordering::Release); }

fn menu_open_at(t: usize, owner: u64) { crate::video::lag::menu_opened(); WALK.reset(); // GLASSLAG M1 (B370) · F39MENUKEYSONE (B1123): the walk starts at page 0, nothing lit (LINE-NEUTRAL)
    MENU_OWNER.store(owner, Ordering::Relaxed); MENU_TILE.store(t as u64, Ordering::Relaxed);
    MENU_OPEN.store(true, Ordering::Release);
    serial_println!("[dock] menu open tile={} owner={:#x} keep={}", t, owner, is_kept(owner));
}

/// Right-click on a RUNNING tile opens the menu. Consumes the press iff it landed on one.
pub fn right_press_at(x: i32, y: i32) -> bool {
    if x < 0 || y < 0 { return false; }
    let mut rows = ModelBuf::take();
    let Some((_, l)) = router_model(&mut rows) else { return false };
    let Some(t) = l.tile_at(x as usize, y as usize) else { return false };
    if rows[t].id == TRASH_PIN_ID { menu_open_at(t, TRASH_OWNER); return true; } // DOCK2 M6: the Trash's own menu (Empty Trash…)
    if !row_running(&rows[t]) && pin_word(rows[t].id).is_none() { return false; } // DOCKPIN — a closed PIN tile opens the menu too, so a default tile can be removed without opening its app first.
    menu_open_at(t, rows[t].owner_asid);
    true
}

/// A left press on a running tile starts the hold timer (called from [`press_at`]'s raise arm).
fn lp_arm(t: usize, owner: u64) {
    if wm::is_kernel_owner(owner) && owner == 0 { return; }
    LP_TILE.store(t as u64, Ordering::Relaxed); LP_T0.store(crate::arch::ms(), Ordering::Relaxed);
    LP_OWNER.store(owner, Ordering::Release);
}
/// The button came up: the hold ends.
pub fn lp_release() { LP_OWNER.store(0, Ordering::Release); }
/// Poll from the input-drain task: after [`LONGPRESS_MS`] of hold the menu opens. Returns true when it did.
pub fn lp_service(now_ms: u64) -> bool { dockgone_register(); dockpins_register(); // DOCKGONE (B498): `tests dockgone`, registered once from the service pass
    dock2_service(now_ms); pin_timeout_service(now_ms); // HIDSTALL (B485): DOCKRELEASE. DOCK2 (B394): the launch pulse and its bound, auto-hide's reveal
    let o = LP_OWNER.load(Ordering::Acquire);
    if o == 0 || now_ms.wrapping_sub(LP_T0.load(Ordering::Relaxed)) < LONGPRESS_MS { return false; }
    LP_OWNER.store(0, Ordering::Release);
    menu_open_at(LP_TILE.load(Ordering::Relaxed) as usize, o);
    true
}

/// A press while the menu is open. Item 0 = Quit, item 1 = Keep in Dock / Remove from Dock. Any press
/// closes the menu; a press inside the box is consumed. Returns whether it was consumed.
pub fn menu_press(x: i32, y: i32) -> bool {
    let Some((mx, my, mw, mh)) = menu_rect() else { menu_close(); return false };
    menu_close();
    if x < 0 || y < 0 { return false; }
    let (px, py) = (x as usize, y as usize);
    let (mx, my, mw, mh) = super::crystal::sheet::body((mx, my, mw, mh)); // MENUS2 (B652): a press on the shadow band is a press outside the menu (MENUSCRAFT §2)
    if px < mx || px >= mx + mw || py < my || py >= my + mh { return false; }
    let owner = MENU_OWNER.load(Ordering::Relaxed);
    let prow = (py - my) / TILE_H();
    if owner == TRASH_OWNER { empty_trash_ask(); return true; } if prow >= MENU_ITEMS && prow - MENU_ITEMS >= menu_win_rows(owner) { menu_new_window(owner); return true; } // ONEINSTANCE (B734): `New Window` (file tail). DOCK2 M6
    if prow >= MENU_ITEMS { // WINDOWLIST M3 — a per-window row raises and focuses that window
        let mut wb = [0u8; wm::MAX_TITLE];
        let (win, _) = menu_win_row(owner, prow - MENU_ITEMS, &mut wb);
        let ok = win != wm::WIN_NONE && menu_win_focus(win);
        serial_println!("[dock] menu window owner={:#x} win={} focused={}", owner, win, ok);
        return true;
    }
    if prow == MENU_QUIT {
        let mut rows = ModelBuf::take();
        let (n, _) = wm::dock_scan(&mut rows, (0, 0, 0, 0));
        let win = rows[..n].iter().find(|r| r.owner_asid == owner).map(|r| r.id).unwrap_or(wm::WIN_NONE);
        let how = quit_owner(win, owner);
        serial_println!("[dock] menu quit owner={:#x} -> {}", owner, how);
    } else if prow >= 2 { menu_item(prow, owner); // DOCK2 (B394): Show in Quarry, Show All Windows, Hide
    } else if prow == 1 { // PREFSUI (R91): the same `system.login.items` the Settings Login Items tab edits
        match dp_spec_of_owner(owner) {
            Some(i) => { let on = crate::video::loginitems::edit("toggle", DP_PINS[i].name, "dock") && crate::video::loginitems::contains(DP_PINS[i].name); serial_println!("[dock] menu open-at-login owner={:#x} app={} -> {}", owner, DP_PINS[i].name, if on { "on" } else { "off" }); }
            None => serial_println!("[dock] menu open-at-login owner={:#x} -> no-app (not in the dock's app table)", owner),
        }
    } else {
        let now = toggle_keep(owner);
        serial_println!("[dock] menu {} owner={:#x}", if now { "keep-in-dock" } else { "remove-from-dock" }, owner);
    }
    true
}

/// DOCKRUN fixture: mint an owner with a window, see its running tile (dot predicate), raise it, open
/// the menu, press Quit, see the tile leave.
#[cfg(feature = "witness")]
pub fn dockrun_selftest() {
    if no_desktop("DOCKRUN") {
        return;
    }
    static SURF: [u32; 64] = [crate::video::theme::fixture::SKY; 64];
    const OWNER: u64 = 0xD2D1;
    let census = |rows: &mut Model| -> Option<(usize, usize, usize, Layout)> {
        composite_reconciled();
        let (n, l) = router_model(rows)?;
        let running = rows[..n].iter().filter(|r| row_running(r)).count();
        Some((n, running, n - running, l))
    };
    let mut rows = ModelBuf::take();
    let saved_focus = focus_get();
    let win = wm::create(OWNER, SURF.as_ptr() as usize, core::mem::size_of_val(&SURF), 8, 8, 32, b"runA");
    if win == wm::WIN_NONE { serial_println!(":: DOCKRUN: fixture — table full :: SKIP ::"); return; }
    let Some((n0, run0, _, _)) = census(&mut rows) else { wm::close(win); serial_println!(":: DOCKRUN: fixture — no panel :: SKIP ::"); return };
    let t = rows[..n0].iter().position(|r| r.id == win);
    let tile_ok = t.is_some() && t.map(|i| row_running(&rows[i]) && wm::info(win).is_some()).unwrap_or(false);
    // M3 raise: a press at the tile centre.
    let mut raise = false;
    if let Some(i) = t {
        let (pw, ph) = { let fb = *super::WRITER.lock(); (fb.width(), fb.height()) };
        if let Some(l) = Layout::for_panel(n0, pw, ph) {
            if let Some((tx, ty, tw, th)) = l.tile(i) {
                raise = press_at((tx + tw / 2) as i32, (ty + th / 2) as i32) && last_press_outcome() == "raise";
                lp_release();
            }
        }
    }
    // M4 quit: right-click, then the Quit item's centre.
    let mut quit = false; let mut drawn = false;
    if let Some((_, _, _, l)) = census(&mut rows) {
        if let Some(i) = rows.iter().position(|r| r.id == win) {
            if let Some((tx, ty, tw, th)) = l.tile(i) {
                let opened = right_press_at((tx + tw / 2) as i32, (ty + th / 2) as i32);
                if let (true, Some((mx, my, _, _))) = (opened, menu_rect()) {
                    composite_reconciled(); drawn = SLOT.rect().1 < l.y && SLOT.rect().3 > l.h; // the tenant's published rect grew by the menu band

                    let hit = menu_press((mx + PAD() + 1) as i32, (my + MENU_QUIT * TILE_H() + TILE_H() / 2) as i32); // DOCK2: Quit is the last of the six
                    let (n1, _, _, _) = census(&mut rows).map(|c| (c.0, c.1, c.2, c.3)).unwrap_or((usize::MAX, 0, 0, l));
                    quit = hit && wm::info(win).is_none() && !rows[..n1.min(rows.len())].iter().any(|r| r.owner_asid == OWNER);
                }
            }
        }
    }
    menu_close(); if wm::info(win).is_some() { wm::close(win); }
    focus_set(saved_focus);
    let (pins, kept_ok) = (n0 - run0.min(n0), !is_kept(OWNER));
    let ok = tile_ok && raise && quit && kept_ok && drawn;
    serial_println!(":: DOCKRUN: tiles={} running={} pinned={} raise={} quit={} menu_drawn={} -> {} ::", n0, run0, pins,
        if raise { "ok" } else { "no" }, if quit { "ok" } else { "no" }, drawn as u8, if ok { "PASS" } else { "FAIL" });
}

/// LOGINFLOW2 M3 — is a launch for `app` posted and not yet drained (a read; clears nothing)?
pub fn launch_posted(app: PinnedApp) -> bool {
    LAUNCH_OWED.load(Ordering::Acquire) & app.bit() != 0
}

// =================================================================================================
// DOCKPIN (R75, 2026-09-29) — **the dock's pinned apps are a TABLE, and the table is a file.**
// =================================================================================================
//
// Before: `PinnedApp` named exactly Console and Shell, Quarry and the pulse instrument were two more
// hand-written pins, and DOCKRUN's "Keep in Dock" flag was boot-scoped and drove nothing. New windows
// this wave (Activity, Settings, the editor) had no tile. Now: [`DP_PINS`] is one row per pinned app
// (name, initial, kind, launch verb, sentinel id), the pin SET is a bitmask over it ([`DP_MASK`]),
// "Keep in Dock" / "Remove from Dock" toggle a bit and the service pass persists the set as
// `system.dock.pins` (comma-joined names) in PRINCIPIA'S store (`crate::prefs`, PREFS B300 — the private
// `<home>/.dock` is gone, imported once and deleted). A login reads it back
// (`relaunch_furniture` -> [`dp_request_load`] -> [`dockpin_service`]). Default = all six.
//
// LAUNCH goes through the SAME seams the shell verbs use: quarry -> `quarry::request_open` (the existing
// tile arm); editor -> `textedit::request_open` (an untitled buffer, `<home>/untitled.txt`, a missing path
// being a new buffer; drained by `quarry::live::service`, so the editor tile needs the `quarry` feature to
// launch); activity / settings -> RETIRED shape (verb latched, shell window posted, `take_verb_launch`): since
// DOCKSHELL2 (B621) they open their kernel window directly on the render pass (`dp_window_service`, file tail);
// the verb seam survives only for a console program, which needs a console. Same line count as the text it
// replaces (this module is lexed on every desktop build).
//
// RUNNING / RAISE: a table app's live window is an ordinary dock row (every window is a tile). Kernel-
// window apps are matched by owner (console, shell, quarry, editor); ring-3 apps (activity, settings) by
// `wm::app_name_of(owner)` == the verb name, cached by [`dp_refresh`] into [`DP_PROG_OWNER`] so the pin
// predicates (which only get `present(owner)`, and run under the window-table lock via `wm::dock_tiles`)
// take no lock. While pinned, the app's tile has a FIXED rank (`RANK_EXTRA + i`) open or closed, so it
// never moves; the DOCKID arrival-order stamp is untouched. While NOT pinned its window is an ordinary
// arrival-ranked tile and no pin tile exists.
//
// M3 (reorder by drag) is NOT done: the dock has no drag seam (`[wm-act]` drag belongs to window moves,
// press_at consumes presses only), and the tile order is rank-derived by DOCKID; see DOCKPIN.md.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DpKind { KernelWindow, Ring3Program }

pub struct DpSpec { pub name: &'static str, pub initial: u8, pub kind: DpKind, pub verb: &'static str, pub id: wm::WinId }

pub const DP_PINS: [DpSpec; 11] = [
    DpSpec { name: "console",  initial: b'C', kind: DpKind::KernelWindow, verb: "",         id: CONSOLE_PIN_ID },
    DpSpec { name: "shell",    initial: b'S', kind: DpKind::KernelWindow, verb: "",         id: SHELL_PIN_ID },
    DpSpec { name: "quarry",   initial: b'Q', kind: DpKind::KernelWindow, verb: "",         id: QUARRY_PIN_ID },
    DpSpec { name: "activity", initial: b'A', kind: DpKind::Ring3Program, verb: "activity", id: wm::WinId::MAX - 4 },
    DpSpec { name: "settings", initial: b'G', kind: DpKind::Ring3Program, verb: "settings", id: wm::WinId::MAX - 5 },
    DpSpec { name: "editor",   initial: b'E', kind: DpKind::KernelWindow, verb: "edit",     id: wm::WinId::MAX - 6 },
    DpSpec { name: "lumen",    initial: b'L', kind: DpKind::Ring3Program, verb: "/apps/LUMEN.ELF", id: wm::WinId::MAX - 7 }, DpSpec { name: "aether", initial: b'W', kind: DpKind::Ring3Program, verb: "/apps/AETHER.ELF", id: wm::WinId::MAX - 9 }, DpSpec { name: "midden", initial: b'M', kind: DpKind::Ring3Program, verb: "/apps/MIDDEN.ELF", id: wm::WinId::MAX - 10 }, DpSpec { name: "una", initial: b'U', kind: DpKind::Ring3Program, verb: "/apps/UNA.ELF", id: wm::WinId::MAX - 11 }, DpSpec { name: "stria", initial: b'S', kind: DpKind::Ring3Program, verb: "/apps/STRIA.ELF", id: wm::WinId::MAX - 12 }, /* STRIAMETAL (LEDGER SR139): index 10, the A/V handler; default-pinned only on a `stria` build */ /* DOCKPINS (rmbp-ledger B546): indices 7/8/9, the lumen shape — the launch line is the program path, matched by `app_name_of` == name; MAX - 8 is TRASH_PIN_ID, so the three take MAX - 9/10/11 */ // EXECNAME (B322): the launch line is the PROGRAM PATH, dispatched by `shell::dispatch_command` exactly as typed — midden_core resolves it (Plan::Exec) and its note detaches it; one launch path, the shell's. LUMENBIN (B305): LUMEN.ELF, the ring-3 chat window, matched by `app_name_of` == "lumen". Index 6, default-pinned only under `lumen` (DP_ALL).
];
const DP_FIRST_EXTRA: usize = 3;
/// A pin row's synthetic owner for a ring-3 app with no live window: never a real owner id.
const DP_PIN_OWNER: u64 = 0xD0C0_0000;
const DP_ALL: u32 = ((1 << DP_PINS.len()) - 1) & !(if cfg!(feature = "lumen") { 0 } else { 1 << 6 }) & !(if cfg!(feature = "aether") { 0 } else { 1 << 7 }) & !(if cfg!(feature = "midden") { 0 } else { 1 << 8 }) & !(if cfg!(feature = "una") { 0 } else { 1 << 9 }) & !(if cfg!(feature = "stria") { 0 } else { 1 << 10 }); /* DOCKPINS (B546): aether/midden/una join the DEFAULT set only on their own builds */ // LUMENBIN: the lumen pin (index 6) joins the DEFAULT set only on a `lumen` build; any build pins it on request
static DP_MASK: AtomicU32 = AtomicU32::new(DP_ALL);
static DP_PROG_OWNER: [AtomicU64; DP_PINS.len()] = [const { AtomicU64::new(0) }; DP_PINS.len()];
static DP_VERB_OWED: AtomicU32 = AtomicU32::new(0);
static DP_SAVE_OWED: AtomicBool = AtomicBool::new(false);
static DP_LOAD_OWED: AtomicBool = AtomicBool::new(true); // true at boot: the first service pass loads (or keeps the default)
static DP_LOADED: AtomicU32 = AtomicU32::new(0);
static DP_SAVED: core::sync::atomic::AtomicI64 = core::sync::atomic::AtomicI64::new(0);

fn dp_available(i: usize) -> bool { i != 2 || cfg!(feature = "quarry") }
pub fn dp_is_pinned(i: usize) -> bool { i < DP_PINS.len() && DP_MASK.load(Ordering::Relaxed) & (1 << i) != 0 }
fn dp_pin_word(id: wm::WinId) -> Option<&'static str> { dp_pin_index(id).filter(|&i| i >= DP_FIRST_EXTRA).map(|i| DP_PINS[i].name) }
fn dp_pin_index(id: wm::WinId) -> Option<usize> { (DP_FIRST_EXTRA..DP_PINS.len()).find(|&i| DP_PINS[i].id == id) }

/// Does `owner` own the table app `i`'s window (or is it app `i`'s synthetic pin owner)?
fn dp_owner_is(i: usize, o: u64) -> bool {
    if o == 0 { return false; }
    match i {
        0 => o == wm::KERNEL_OWNER_CONSOLE,
        1 => o == wm::KERNEL_OWNER_DESKTOP,
        2 => quarry_owner() == Some(o),
        5 => o == crate::video::textedit::OWNER,
        _ => o == DP_PIN_OWNER + i as u64 || o == DP_PROG_OWNER[i].load(Ordering::Relaxed) || o == dp_window_owner(i), // DOCKSHELL2 (rmbp-ledger B621): activity/settings are KERNEL windows (owner `KERNEL_OWNER_BASE + 7`), which `dp_refresh` skips, so the pin never saw its own window
    }
}
fn dp_spec_of_owner(o: u64) -> Option<usize> { (0..DP_PINS.len()).find(|&i| dp_owner_is(i, o)) }
/// The extra index (0-based within the extras) whose PINNED app owns `o`, for [`fixed_rank`].
fn dp_extra_of_owner(o: u64) -> Option<usize> {
    (DP_FIRST_EXTRA..DP_PINS.len()).find(|&i| dp_is_pinned(i) && dp_owner_is(i, o)).map(|i| i - DP_FIRST_EXTRA)
}
fn dp_extra_wanted(i: usize, n: usize, present: &dyn Fn(u64) -> bool) -> bool {
    let o = match i { 5 => crate::video::textedit::OWNER, _ if dp_window_owner(i) != 0 => dp_window_owner(i), _ => DP_PROG_OWNER[i].load(Ordering::Relaxed) }; // DOCKSHELL2 (B621): a live settings/activity window replaces its pin tile
    true /* WINDOWCAP-2: no strip cap — the layout overflows */ && dp_is_pinned(i) && !(o != 0 && present(o))
}

/// The table pins, appended after the pulse pin (the chain's tail). Same shape as `pin_pulse_only`.
fn pin_extras(rows: &mut Model, n: usize) -> usize {
    let mut n = n;
    for i in DP_FIRST_EXTRA..DP_PINS.len() {
        if !dp_extra_wanted(i, n, &|o| rows[..n].iter().any(|r| r.owner_asid == o)) { continue; }
        let sp = &DP_PINS[i];
        let mut e = wm::DockEntry::empty();
        e.id = sp.id;
        e.owner_asid = if i == 5 { crate::video::textedit::OWNER } else { DP_PIN_OWNER + i as u64 };
        let b = sp.name.as_bytes();
        e.title[..b.len()].copy_from_slice(b);
        e.title_len = b.len();
        e.visible = false;
        e.focused = false;
        rows.truncate(n); rows.push(e); // WINDOWCAP-2: the model grows
        n += 1;
    }
    n
}
fn pin_pulse(rows: &mut Model, n: usize) -> usize {
    let n = pin_pulse_only(rows, n);
    let n = pin_extras(rows, n);
    pin_trash(rows, n) // DOCK2 (B394): the Trash tile, the chain's new tail (counted by `pins_applied`)
}

/// Cache the owner of each ring-3 table app's live window (by `app_name_of` == name), from a scan.
fn dp_refresh(rows: &[wm::DockEntry], n: usize) {
    for i in DP_FIRST_EXTRA..DP_PINS.len() {
        if DP_PINS[i].kind != DpKind::Ring3Program { continue; }
        let mut found = 0u64;
        for r in rows[..n].iter() {
            let o = r.owner_asid;
            if o == 0 || wm::is_kernel_owner(o) { continue; }
            let mut nm = [0u8; wm::MAX_TITLE];
            let l = wm::app_name_of(o, &mut nm);
            if l > 0 && nm[..l].eq_ignore_ascii_case(DP_PINS[i].name.as_bytes()) { found = o; break; }
        }
        if DP_PROG_OWNER[i].load(Ordering::Relaxed) != found { DP_PROG_OWNER[i].store(found, Ordering::Relaxed); }
    }
}

/// Toggle table app `i`; latches a save. Returns the new pinned state.
fn dp_toggle(i: usize) -> bool {
    let bit = 1u32 << i;
    let now = DP_MASK.fetch_xor(bit, Ordering::AcqRel) & bit == 0;
    DP_SAVE_OWED.store(true, Ordering::Release);
    serial_println!("[dock] dockpin {} {}", DP_PINS[i].name, if now { "pinned" } else { "unpinned" });
    now
}

fn dp_untitled() -> Option<alloc::string::String> { dp_home().map(|h| alloc::format!("{}untitled.txt", h)) }

/// POST (never perform) the launch of table app `i`: this runs inside the click router. Returns the word.
fn dp_launch(i: usize) -> &'static str {
    match i {
        5 => match dp_untitled() {
            Some(p) => { crate::video::textedit::request_open(&p); "editor-requested" }
            None => "editor-no-home",
        },
        _ if dp_is_direct(i) => dp_direct_post(i), _ if dp_is_window(i) => dp_window_post(i), _ => { // DOCKSHELL2 (rmbp-ledger B621): a word-verb pin whose verb opens a KERNEL window (activity, settings) posts that window's open, drained on the render pass (`dp_window_service`), never a shell window; the verb arm below is left for a console program only. DOCKSHELL (rmbp-ledger B555): a ring-3 pin whose verb is a PROGRAM PATH spawns it directly (the service pass, `dp_direct_service`), never a shell window; only a word verb (activity, settings) still rides the shell seam below
            owed_stamp();
            DP_VERB_OWED.fetch_or(1 << i, Ordering::AcqRel);
            post_launch(PinnedApp::Shell); // the verb needs a shell window to run in; a live one just raises
            "verb-posted"
        }
    }
}

/// Drained by the render body that owns the shell `Console` AFTER its shell launch arm: the verb line of
/// the next owed ring-3 table app, or `None`.
pub fn take_verb_launch() -> Option<&'static str> {
    owed_drop_stale();
    if let Some(l) = take_line_launch() { return Some(l); } // DIALOG (B395): a glass launch, armed for the spawn's provenance. RING3ABI2 M6 (B333): a posted shell line (Quarry's `run <path>`) first
    let m = DP_VERB_OWED.load(Ordering::Acquire);
    let i = (DP_FIRST_EXTRA..DP_PINS.len()).find(|&i| m & (1 << i) != 0)?;
    DP_VERB_OWED.fetch_and(!(1 << i), Ordering::AcqRel);
    Some(DP_PINS[i].verb) // DIALOG (B395): a glass launch, armed for the spawn's provenance
}
/// Is a verb launch owed (read; clears nothing)? The shell-owning body runs it only once its window is live.
pub fn verb_launch_posted() -> bool { DP_VERB_OWED.load(Ordering::Acquire) != 0 || LINE_OWED.load(Ordering::Acquire) }

fn dp_request_load() { DP_LOAD_OWED.store(true, Ordering::Release); }

/// The session user's home with a trailing `/`, from the users table (never a `/home/<name>` literal).
fn dp_home() -> Option<alloc::string::String> { crate::prefs::home().map(|h| alloc::format!("{}/", h)) }

/// Parse a pin list (comma- or newline-separated names): the mask of known names. Pure.
pub fn dp_parse(text: &[u8]) -> (u32, u32) {
    let (mut mask, mut count) = (0u32, 0u32);
    for item in text.split(|&b| b == b',' || b == b'\n') {
        let l = core::str::from_utf8(item).unwrap_or("").trim();
        if let Some(i) = DP_PINS.iter().position(|s| s.name.eq_ignore_ascii_case(l)) {
            if mask & (1 << i) == 0 { mask |= 1 << i; count += 1; }
        }
    }
    (mask, count)
}
/// Render a mask as the `system.dock.pins` value (comma-joined; TOML arrays are outside prefs_core's subset). Pure.
pub fn dp_render(mask: u32) -> alloc::string::String {
    let mut s = alloc::string::String::new();
    for (i, sp) in DP_PINS.iter().enumerate() { if mask & (1 << i) != 0 { if !s.is_empty() { s.push(','); } s.push_str(sp.name); } }
    s
}

/// Persist `mask` as `system.dock.pins`. `Ok(bytes of the value)`.
fn dp_write(mask: u32) -> Result<usize, alloc::string::String> {
    let v = dp_render_ordered(mask); // DOCK2: the app band in the dock's (reorderable) order
    let n = v.len();
    crate::prefs_client::pref_set(crate::prefs::NS, crate::prefs::key::DOCK_PINS, crate::prefs::PrefValue::Str(v)).map(|_| n).map_err(|e| alloc::format!("bus status {}", e)) // SETTINGSBUS (B337): a PrefSet over the bus
}

/// UNINSTALL (rmbp-ledger B679): the stored `system.dock.pins` text, or the default set rendered when the key is
/// unset — the list a pin edit starts from (read through the bus, as [`dp_load`]).
pub fn pins_text() -> alloc::string::String {
    crate::prefs_client::sys_text(crate::prefs::key::DOCK_PINS).unwrap_or_else(|| dp_render(DP_ALL))
}

/// UNINSTALL (rmbp-ledger B679): the dock forgets app `name` — its table bit cleared (a table app) and its item
/// dropped from the stored `system.dock.pins` text (any app: the text is the store, the mask only its parse), the
/// rest of the list kept in its order. Persisted through the bus like [`dp_write`]. `true` = a pin was removed.
pub fn unpin_app(name: &str) -> bool {
    let bit = DP_PINS.iter().position(|s| s.name.eq_ignore_ascii_case(name)).map(|i| 1u32 << i).unwrap_or(0);
    let had_bit = bit != 0 && DP_MASK.fetch_and(!bit, Ordering::AcqRel) & bit != 0;
    let text = pins_text();
    let kept: alloc::vec::Vec<&str> = text.split(|c| c == ',' || c == '\n').map(|t| t.trim()).filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case(name)).collect();
    let had_text = text.split(|c| c == ',' || c == '\n').any(|t| t.trim().eq_ignore_ascii_case(name));
    let saved = if had_text || had_bit { crate::prefs_client::pref_set(crate::prefs::NS, crate::prefs::key::DOCK_PINS, crate::prefs::PrefValue::Str(kept.join(","))).is_ok() } else { true };
    serial_println!("[dock] uninstall unpin app={} table={} listed={} saved={}", name, had_bit as u8, had_text as u8, saved as u8);
    (had_bit || had_text) && saved
}

/// Read `system.dock.pins` into the mask. Unset or no known name = the default set. Returns names loaded (0 = default).
fn dp_load() -> u32 {
    // SETTINGSBUS (B337): the pins are read with a PrefGet over the bus (the store loads on its first verb).
    match crate::prefs_client::sys_text(crate::prefs::key::DOCK_PINS) {
        Some(t) => {
            let (m, c) = dp_parse(t.as_bytes()); dp_order_from(t.as_bytes()); // DOCK2: the app band's saved order
            if c == 0 { DP_MASK.store(DP_ALL, Ordering::Release); 0 } else { DP_MASK.store(m, Ordering::Release); c }
        }
        None => { DP_MASK.store(DP_ALL, Ordering::Release); 0 }
    }
}

/// The witness: tiles on the strip, pinned set, running windows, names loaded, bytes saved (-1 = failed).
fn dp_witness(why: &str) {
    let mut rows = ModelBuf::take();
    let Some((n, _)) = router_model(&mut rows) else { return };
    let running = rows[..n].iter().filter(|r| row_running(r)).count();
    let mut pinned = 0usize; let mut shown = 0usize;
    for i in 0..DP_PINS.len() {
        if !dp_available(i) || !dp_is_pinned(i) || (i == 0 && crate::video::fbcon::console_is_routed()) { continue; }
        pinned += 1;
        if rows[..n].iter().any(|r| r.id == DP_PINS[i].id || dp_owner_is(i, r.owner_asid)) { shown += 1; }
    }
    let saved = DP_SAVED.load(Ordering::Relaxed);
    // `shown < pinned` only legitimately happens when the strip is full (n == MAX_WINDOWS).
    let ok = saved >= 0 && shown == pinned; // WINDOWCAP-2: no full strip — a pin is always in the model
    serial_println!("[dock] dockpin {}", why);
    let (left, minz) = (rows[..n].iter().filter(|r| dock2_group(r) == 0).count(), rows[..n].iter().filter(|r| dock2_group(r) == 1).count());
    serial_println!(":: DOCKPIN: left={} minimized={} pinned={} running={} loaded={} saved={} -> {} ::", left, minz, pinned, running, DP_LOADED.load(Ordering::Relaxed), saved, if ok { "held" } else { "short" });
}

/// The service pass (called from `desktop_app_service`, never from a click path): drain an owed load
/// and an owed save, each followed by the witness line.
pub fn dockpin_service() {
    empty_trash_service(); dock2_store_service(); dp_direct_service(); // DOCK2 (B394): the Trash's state, the Quarry opens, the edge/auto-hide save. DOCKSHELL (B555): an owed direct pin launch, off the pump's core
    if DP_LOAD_OWED.swap(false, Ordering::AcqRel) {
        dock2_load(); // DOCK2: `system.dock.position` / `system.dock.autohide`, with the pins
        let c = dp_load();
        DP_LOADED.store(c, Ordering::Relaxed);
        DP_SAVED.store(0, Ordering::Relaxed);
        dp_witness("login");
    }
    if DP_SAVE_OWED.swap(false, Ordering::AcqRel) {
        let m = DP_MASK.load(Ordering::Acquire);
        #[cfg(all(feature = "witness", feature = "wc", feature = "unafs", feature = "quarry", feature = "tests-at-boot", target_arch = "x86_64"))]
        let t0 = crate::arch::ms();
        let r = dp_write(m).map(|b| b as i64);
        #[cfg(all(feature = "witness", feature = "wc", feature = "unafs", feature = "quarry", feature = "tests-at-boot", target_arch = "x86_64"))]
        crate::prefs::queuewit::pumped(crate::arch::ms().saturating_sub(t0));
        match r {
            Ok(b) => DP_SAVED.store(b, Ordering::Relaxed),
            Err(e) => { DP_SAVED.store(-1, Ordering::Relaxed); serial_println!("[dock] dockpin save failed: {}", e); }
        }
        dp_witness("change");
    }
}

/// `tests savequeue` (SR11074): the first pin turned over (`true`) or put back, and the save owed to the pump.
#[cfg(all(feature = "witness", feature = "wc", feature = "unafs", feature = "quarry", feature = "tests-at-boot", target_arch = "x86_64"))]
pub(crate) fn savequeue_ask(over: bool) {
    static WAS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    if over {
        let m = DP_MASK.fetch_xor(1, Ordering::AcqRel);
        WAS.store(m, Ordering::Release);
    } else {
        DP_MASK.store(WAS.load(Ordering::Acquire), Ordering::Release);
    }
    DP_SAVE_OWED.store(true, Ordering::Release);
}

/// `tests dockpin` — pin, save, re-read, unpin; pure parse legs plus the real round trip through Principia's store.
#[cfg(feature = "witness")]
pub fn dockpin_selftest() {
    let _imm = Immediate::on(); // DOCK2 M6: a fixture's pin press launches at once (no release follows)
    let saved_mask = DP_MASK.load(Ordering::Relaxed);
    // Leg 1 — pure: render/parse round trip, unknown names ignored, duplicates folded.
    let (m, c) = dp_parse(b"shell,bogus,editor,shell");
    let parse_ok = m == (1 << 1 | 1 << 5) && c == 2 && dp_parse(&*dp_render(DP_ALL).into_bytes()) == (DP_ALL, DP_ALL.count_ones()); // LUMENBIN: the count is DERIVED (6, or 7 with the lumen pin)
    // Leg 2 — pin/unpin changes the model: unpin editor -> its tile (pin or live) leaves; pin -> returns.
    let has = |i: usize| -> Option<bool> {
        let mut rows = ModelBuf::take();
        let (n, _) = router_model(&mut rows)?;
        Some(rows[..n].iter().any(|r| r.id == DP_PINS[i].id))
    };
    DP_MASK.store(DP_ALL, Ordering::Release);
    let on = has(5); // None = no panel
    DP_MASK.store(DP_ALL & !(1 << 5), Ordering::Release);
    let off = has(5);
    DP_MASK.store(DP_ALL, Ordering::Release);
    let toggle_ok = match (on, off) { (Some(a), Some(b)) => a && !b, _ => true };
    // Leg 3 — store round trip: `system.dock.pins` set, the preferences FILE re-read through the VFS and
    // parsed with prefs_core, the mask reloaded from it; the operator's own set is left behind.
    let (mut file_ok, mut bytes, skip) = (true, 0i64, false);
    let want = DP_ALL & !(1 << 4);
    match dp_write(want) {
        Ok(b) => {
            bytes = b as i64;
            let in_file = matches!(crate::prefs::read_file(), Some(Ok(t)) if t.get(crate::prefs::NS, crate::prefs::key::DOCK_PINS).and_then(|v| v.as_str()).map(|s| dp_parse(s.as_bytes())) == Some((want, want.count_ones())));
            DP_MASK.store(DP_ALL, Ordering::Release);
            let c = dp_load();
            file_ok = in_file && c == want.count_ones() && DP_MASK.load(Ordering::Relaxed) == want;
        }
        Err(_) => file_ok = false,
    }
    let _ = dp_write(saved_mask);
    DP_MASK.store(saved_mask, Ordering::Release);
    let ok = parse_ok && toggle_ok && file_ok;
    serial_println!(":: DOCKPIN: left={} minimized={} pinned={} running={} loaded={} saved={} fixture parse={} toggle={} file={} -> {} ::",
        DP_PINS.len(), 0, DP_ALL.count_ones(), 0, want.count_ones(), bytes, parse_ok as u8, toggle_ok as u8, if skip { "skip" } else if file_ok { "ok" } else { "no" }, if ok { "PASS" } else { "FAIL" });
}

// WINDOWLIST M3 (R75) — TAIL-APPENDED. The running tile's menu lists the app's windows (one row each) when it has more than one.
// `dock` is a bare `pub mod`, the window-list helpers exist only on the desktop families: the fallbacks list nothing.
/// How many per-window rows `owner`'s tile menu gains: its live window count when that is two or more, else none.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn menu_win_rows(owner: u64) -> usize {
    let mut wr: alloc::vec::Vec<wm::WlRow> = alloc::vec::Vec::new(); // WINDOWCAP-2
    let n = wm::wl_rows(&mut wr);
    let c = wr[..n].iter().filter(|r| r.owner == owner).count();
    if c >= 2 { c } else { 0 }
}
#[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn menu_win_rows(_owner: u64) -> usize { 0 }

/// The `k`-th window row of `owner`'s menu: its id and the label bytes (title) written into `buf`, returning `(id, len)`.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn menu_win_row(owner: u64, k: usize, buf: &mut [u8; wm::MAX_TITLE]) -> (wm::WinId, usize) {
    let mut wr: alloc::vec::Vec<wm::WlRow> = alloc::vec::Vec::new(); // WINDOWCAP-2
    let n = wm::wl_rows(&mut wr);
    match wr[..n].iter().filter(|r| r.owner == owner).nth(k) {
        Some(r) => { buf[..r.len].copy_from_slice(&r.title[..r.len]); (r.id, r.len) }
        None => (wm::WIN_NONE, 0),
    }
}
#[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn menu_win_row(_owner: u64, _k: usize, _buf: &mut [u8; wm::MAX_TITLE]) -> (wm::WinId, usize) { (wm::WIN_NONE, 0) }

/// Raise and focus `win` (the cycle's own commit). `false` where the helper does not exist.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn menu_win_focus(win: wm::WinId) -> bool { wm::wl_focus(win) }
#[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn menu_win_focus(_win: wm::WinId) -> bool { false }

// =================================================================================================
// RING3ABI2 M6 (rmbp-ledger B333) — a SHELL LINE posted by another launcher (Quarry's double-click on a
// console program: `run <path>`), drained through the DOCKPIN verb seam above (`take_verb_launch`, run by
// the render body that owns the shell `Console` as `shell::dispatch_command(line, ..)`, exactly as typed).
// Lines are interned (`&'static str`, the seam's type): one leaked copy per DISTINCT line, so the table is
// bounded by the programs an operator double-clicks, never by the number of clicks. One line is owed at a
// time; a second post before the drain replaces the first (two double-clicks between render passes are
// the operator's latest intent). OWED: only the x86 render body drains the verb seam today.
// =================================================================================================

/// Does a render body on THIS build drain the verb seam (and so a posted line)? Today only
/// `x86_render_service` (main.rs, x86 + `wc`) does; a launcher on any other build must not post a line
/// nobody will run — Quarry keeps detaching there.
pub const LINE_LAUNCH_DRAINED: bool = cfg!(all(target_arch = "x86_64", feature = "wc"));
static LINE_OWED: AtomicBool = AtomicBool::new(false);
static LINE_SLOT: crate::sync::Mutex<Option<&'static str>> = crate::sync::Mutex::new(None);
static LINE_INTERN: crate::sync::Mutex<alloc::vec::Vec<&'static str>> = crate::sync::Mutex::new(alloc::vec::Vec::new());
const LINE_INTERN_MAX: usize = 64;

/// POST (never perform) `line` for the shell window, and the shell launch it needs (a live shell raises).
/// `false` when the intern table is full (the line is refused with a wire line, nothing is leaked).
pub fn post_line_launch(line: &str) -> bool { if let Some(r) = line_direct(line) { return r; } line_seam_post(line) } fn line_seam_post(line: &str) -> bool { // DOCKSHELL2 (B621): a line naming a GUI launch (a kernel-window verb, a program path) launches directly; only a console line (`run <path>`) still takes the shell seam
    let interned = {
        let mut t = LINE_INTERN.lock();
        match t.iter().find(|l| **l == line) {
            Some(l) => *l,
            None if t.len() < LINE_INTERN_MAX => {
                let l: &'static str = alloc::boxed::Box::leak(alloc::string::String::from(line).into_boxed_str());
                t.push(l);
                l
            }
            None => {
                serial_println!("[dock] line launch REFUSED reason=intern-full line={}", line);
                return false;
            }
        }
    };
    owed_stamp();
    *LINE_SLOT.lock() = Some(interned);
    LINE_OWED.store(true, Ordering::Release);
    post_launch(PinnedApp::Shell);
    serial_println!("[dock] line launch posted line={}", interned);
    true
}

fn take_line_launch() -> Option<&'static str> {
    if !LINE_OWED.swap(false, Ordering::AcqRel) { return None; }
    LINE_SLOT.lock().take()
}


// ---------------------------------------------------------------------------------------------------
// WINDOWCAP-2 (B378, R90) — the right-edge `+<k>` overflow group
// ---------------------------------------------------------------------------------------------------
//
// A panel's width is not a window limit (Peter: "no hardcoding!!!"; the seat: "a panel's width is a hard
// cap in disguise"). When the model has more rows than the strip can show one-glyph tiles for,
// `Layout::for_panel` keeps the most tiles that fit and the LAST becomes `+<k>` — `k` the rows it stands
// for. A press on it opens the bar's Window menu (`winlist`: one row per live app window, rebuilt from
// the live table at open), which IS the list of the rest; with no Window box on the bar it raises the
// overflowed rows in turn, so every window stays reachable from the dock either way.

/// `+<k>` into `out`; returns its length.
fn overflow_label(k: usize, out: &mut [u8; 8]) -> usize {
    out[0] = b'+';
    let mut d = [0u8; 7];
    let (mut v, mut n) = (k, 0usize);
    loop {
        d[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 || n == d.len() {
            break;
        }
    }
    for i in 0..n {
        out[1 + i] = d[n - 1 - i];
    }
    1 + n
}

static OVERFLOW_TURN: AtomicU64 = AtomicU64::new(0);

/// The `+<k>` tile was pressed: `rest` are the model rows it stands for.
fn overflow_press(x: i32, y: i32, t: usize, rest: &[wm::DockEntry]) -> bool {
    PRESSES_N.fetch_add(1, Ordering::Relaxed);
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    if let Some((bx, by)) = super::winmenu::wl_box_center() {
        let opened = super::winmenu::press_at(bx, by);
        serial_println!("[dock] press at ({},{}) tile={} overflow={} -> window-list opened={} (WINDOWCAP-2)", x, y, t, rest.len(), opened);
        if opened {
            return true;
        }
    }
    let live: alloc::vec::Vec<&wm::DockEntry> = rest.iter().filter(|r| row_running(r)).collect();
    if live.is_empty() {
        serial_println!("[dock] press at ({},{}) tile={} overflow={} -> nothing running (WINDOWCAP-2)", x, y, t, rest.len());
        return true;
    }
    let k = (OVERFLOW_TURN.fetch_add(1, Ordering::Relaxed) as usize) % live.len();
    let r = *live[k];
    focus_set(if wm::is_kernel_owner(r.owner_asid) { 0 } else { r.owner_asid });
    wm::focus_changed(r.owner_asid);
    let raised = wm::raise_one(r.id);
    serial_println!("[dock] press at ({},{}) tile={} overflow={} -> raised win={} ({}/{}) ok={} (WINDOWCAP-2)", x, y, t, rest.len(), r.id, k + 1, live.len(), raised);
    true
}


// ---------------------------------------------------------------------------------------------------
// WINDOWCAP-2 — the dock model's buffer, growable and warm
// ---------------------------------------------------------------------------------------------------

/// The dock model: one entry per dock-addressable row plus the pins. Grows with the table.
pub(crate) type Model = alloc::vec::Vec<wm::DockEntry>;

const MODEL_POOL_N: usize = 3;

/// Warm buffers for the per-pass model (`compose` runs every composite tail): a steady desktop reuses
/// their capacity and never touches the allocator.
static MODEL_POOL: [crate::sync::Mutex<Model>; MODEL_POOL_N] = [const { crate::sync::Mutex::new(alloc::vec::Vec::new()) }; MODEL_POOL_N];

/// A model buffer: a claimed pool buffer, or an owned one when the pool is busy.
pub(crate) struct ModelBuf {
    g: Option<crate::sync::MutexGuard<'static, Model>>,
    own: Model,
}

impl ModelBuf {
    pub(crate) fn take() -> ModelBuf {
        for c in MODEL_POOL.iter() {
            if let Some(mut g) = c.try_lock() {
                g.clear();
                return ModelBuf { g: Some(g), own: alloc::vec::Vec::new() };
            }
        }
        ModelBuf { g: None, own: alloc::vec::Vec::new() }
    }
}

impl core::ops::Deref for ModelBuf {
    type Target = Model;
    fn deref(&self) -> &Model {
        match self.g.as_ref() {
            Some(g) => g,
            None => &self.own,
        }
    }
}

impl core::ops::DerefMut for ModelBuf {
    fn deref_mut(&mut self) -> &mut Model {
        match self.g.as_mut() {
            Some(g) => g,
            None => &mut self.own,
        }
    }
}

/// DESKTOPBUILT (B387, R93): has the dock put pixels on the panel? One packed load (`menubar::owns_pixels`'s twin).
pub fn owns_pixels() -> bool {
    SLOT.packed() != 0
}

/// DESKTOPBUILT: how many pins the dock carries (the `<home>/.dock` set, or the default set).
pub fn pins_pinned() -> u32 {
    DP_MASK.load(Ordering::Relaxed).count_ones()
}

/// DESKTOPBUILT: the desktop is not built (before a session, after Log Out) — the dock owns no pixels. Erases the rect
/// it last painted, once (the slot is cleared by it); `false` and nothing done when it holds none.
pub fn vacate_off() -> bool {
    if SLOT.packed() == 0 {
        return false;
    }
    let r = SLOT.rect();
    SLOT.clear();
    gone_note(r, "logout");
    strip::vacate_by("dock", r, None, false, "dock::vacate_off", "logout")
}

/// No desktop, or a locked one: the strip of either look leaves the glass (the Softy taskbar stayed up over a locked
/// session, LEDGER SR10715).
pub fn off() -> bool {
    vacate_off() | super::softy::taskbar::vacate()
}

// ── PREFSUI (rmbp-ledger B389, R91) — login items launch through the dock's own seams ──────────────────────────

/// Is the table app behind `owner` a login item? (The menu's checkbox; never blocks.)
fn open_at_login(owner: u64) -> bool {
    dp_spec_of_owner(owner).map(|i| crate::video::loginitems::contains(DP_PINS[i].name)).unwrap_or(false)
}

/// The programs this build can launch from the dock's table (what a login item may name).
pub fn installed_names() -> alloc::vec::Vec<&'static str> {
    (0..DP_PINS.len()).filter(|&i| dp_available(i)).map(|i| DP_PINS[i].name).collect()
}

/// Launch the table app `name` exactly as its pin tile would (a POST drained by the owning body). `None` for a
/// name the table does not carry.
pub fn launch_named(name: &str) -> Option<&'static str> {
    let i = (0..DP_PINS.len()).find(|&i| dp_available(i) && DP_PINS[i].name.eq_ignore_ascii_case(name))?;
    Some(match i {
        0 => { post_launch(PinnedApp::Console); "console-posted" }
        1 => { post_launch(PinnedApp::Shell); "shell-posted" }
        2 => {
            #[cfg(feature = "quarry")]
            { crate::video::quarry::request_open(); "quarry-requested" }
            #[cfg(not(feature = "quarry"))]
            { return None; }
        }
        _ => dp_launch(i),
    })
}

// =================================================================================================
// DOCK2 (rmbp-ledger B394; MACPARITY rows 6, 7, 25) — the right group, the launch pulse, the six-item
// tile menu, the dock's edge and auto-hide, reorder by drag. Design: docs/dev/evidence/rmbp-1005/dock2.md.
// =================================================================================================
//
// * RIGHT GROUP — [`order_model`] sorts by `(group, rank)`: group 0 is today's strip (DOCKID's ranks), group 1
//   the minimised windows (`visible == false` on a real row) in arrival order, group 2 the Trash. A separator
//   keyline stands in the gap before the first right-group tile. A minimised tile paints a scaled copy of the
//   window's own surface ([`wm::thumb`]); its press is the ordinary raise arm. Count-neutral: a minimised window
//   MOVES right (its pin does not reappear — the app has a row), so only the Trash adds a tile, counted by
//   `pins_applied` for the two count-only readers.
// * LAUNCH — a pin press records `(app, t0)`; the tile's pip pulses until a row of that app is on the strip,
//   then `[dock] launch app=<a> first_window_ms=<ms>`; past [`LAUNCH_BOUND_MS`] a notice and `=timeout`.
// * POSITION / AUTOHIDE — Principia's `system.dock.position` / `system.dock.autohide`, loaded with the pins at
//   login, set live by Settings ([`set_position`], [`set_autohide`]) and saved on the service pass.
// * REORDER — PREFSUI's capture seam: a press on an app-band tile captures; the release over another app-band
//   tile moves the app there; the pin list is saved IN THAT ORDER as `system.dock.pins`.

const TRASH_PIN_ID: wm::WinId = wm::WinId::MAX - 8;
/// The Trash tile's synthetic owner (no process; never a real ASID, never a kernel-furniture slot).
const TRASH_OWNER: u64 = 0xD0C2_0000;
/// Tiles the Trash adds to every model (the count readers' term).
const TRASH_TILES: usize = 1;
/// The Quit row of the tile menu (the last of the six).
const MENU_QUIT: usize = 5;
/// A launch that has not shown a window this long is called on the glass.
const LAUNCH_BOUND_MS: u64 = 10_000;
/// The launch pulse's half period.
const PULSE_MS: u64 = 300;
/// HIDSTALL (B485): the generation of the Trash last read (`fs::trash::generation()`; it was a 2 s clock — a masked UnaFS query that held the HID pass 49 ms every 2 s on flight 26).
static TRASH_SEEN: AtomicU64 = AtomicU64::new(u64::MAX);

static TRASH_FULL: AtomicBool = AtomicBool::new(false);
/// TRASHBATCHDOCK (B762): the Trash's item count and bytes, from the off-pump read (`trash_read`, `fs::trash::usage`);
/// the glyph and the Empty Trash confirm read them, the router never reads the volume. (It was the 2 s poll's clock.)
static TRASH_POLLED: AtomicU64 = AtomicU64::new(0);
static TRASH_BYTES: AtomicU64 = AtomicU64::new(0);
/// READSIDE10 (SR10256): when to read the Trash again after a read that was refused (ms; 0 = the last read was answered).
static TRASH_UNREAD_UNTIL: AtomicU64 = AtomicU64::new(0);
static TRASH_OPEN_OWED: AtomicBool = AtomicBool::new(false);
static REVEAL_OWED: crate::sync::Mutex<Option<alloc::string::String>> = crate::sync::Mutex::new(None);
static POSITION: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
static AUTOHIDE: AtomicBool = AtomicBool::new(false);
static REVEALED: AtomicBool = AtomicBool::new(false);
static PREFS_SAVE_OWED: AtomicBool = AtomicBool::new(false);
static PASS_OWED: AtomicBool = AtomicBool::new(false);
static SIDE_RECT: AtomicU64 = AtomicU64::new(0);
/// The pending launch: table index + 1 (0 = none), its press time, and the last measured result (ms; `u64::MAX` = timeout).
static LAUNCH_APP: AtomicU32 = AtomicU32::new(0);
static LAUNCH_T0: AtomicU64 = AtomicU64::new(0);
static LAUNCH_LAST: AtomicU64 = AtomicU64::new(0);
static LAUNCH_PHASE: AtomicU32 = AtomicU32::new(0);
static GROUP_SEEN: AtomicU64 = AtomicU64::new(u64::MAX);
/// The app-band order: `EXTRA_POS[i]` is table app `i`'s place among the extras (reorder writes it).
static EXTRA_POS: [core::sync::atomic::AtomicU8; DP_PINS.len()] = {
    let mut a = [const { core::sync::atomic::AtomicU8::new(0) }; DP_PINS.len()];
    let mut i = 0;
    while i < DP_PINS.len() { a[i] = core::sync::atomic::AtomicU8::new(i as u8); i += 1; }
    a
};
static DRAG_FROM: AtomicU32 = AtomicU32::new(u32::MAX);
static THUMBS: crate::sync::Mutex<alloc::vec::Vec<(wm::WinId, usize, usize, alloc::vec::Vec<u32>)>> = crate::sync::Mutex::new(alloc::vec::Vec::new());

const POSITIONS: [&str; 3] = ["bottom", "left", "right"];

/// 0 bottom, 1 left, 2 right.
pub fn position() -> u8 { POSITION.load(Ordering::Relaxed).min(2) }
pub fn position_word() -> &'static str { POSITIONS[position() as usize] }
pub fn autohide() -> bool { AUTOHIDE.load(Ordering::Relaxed) }

/// Is the strip on the glass now? Always, unless auto-hide is on and the pointer has not called it.
fn shown() -> bool { !super::look::is_softy() && (!autohide() || REVEALED.load(Ordering::Relaxed) || MENU_OPEN.load(Ordering::Relaxed)) } // SOFTY (B629): no dock layout under the Softy look, so every dock router (the tile menu, a right press) declines

/// Settings (and the fixture): put the dock on edge `p` (bottom/left/right) now; `save` latches the store write.
pub fn set_position(p: &str, save: bool) -> bool {
    let Some(i) = POSITIONS.iter().position(|&w| w == p) else { return false };
    if POSITION.swap(i as u8, Ordering::AcqRel) != i as u8 { menu_close(); PASS_OWED.store(true, Ordering::Release); }
    if save { PREFS_SAVE_OWED.store(true, Ordering::Release); }
    true
}

/// Settings (and the fixture): auto-hide on/off now; `save` latches the store write.
pub fn set_autohide(on: bool, save: bool) {
    if AUTOHIDE.swap(on, Ordering::AcqRel) != on { REVEALED.store(false, Ordering::Release); PASS_OWED.store(true, Ordering::Release); }
    if save { PREFS_SAVE_OWED.store(true, Ordering::Release); }
}

/// The sort group of a model row: 0 the left group, 1 a minimised window, 2 the Trash.
fn dock2_group(r: &wm::DockEntry) -> u8 {
    if r.id == TRASH_PIN_ID { 2 } else if r.stamp == THUMB_COPY || (row_running(r) && !r.visible && !pinned_app(r.owner_asid)) { 1 } else { 0 }
}

/// The Trash tile, appended at the chain's tail (the sort puts it last).
fn pin_trash(rows: &mut Model, n: usize) -> usize {
    let n = pin_thumb_copies(rows, n); // DOCK2 M6: a minimised PINNED app keeps its left tile; its window is ALSO a thumbnail on the right
    let mut e = wm::DockEntry::empty();
    e.id = TRASH_PIN_ID;
    e.owner_asid = TRASH_OWNER;
    e.title[..5].copy_from_slice(b"Trash");
    e.title_len = 5;
    e.visible = true;
    e.focused = false;
    rows.truncate(n); rows.push(e);
    n + TRASH_TILES
}

/// The first right-group tile, when the left group is not empty (the separator stands before it).
fn sep_index(rows: &[wm::DockEntry], n: usize) -> Option<usize> {
    let k = rows[..n.min(rows.len())].iter().position(|r| dock2_group(r) != 0)?;
    if k == 0 { None } else { Some(k) }
}

impl Layout {
    /// [`Layout::for_panel`] as the GLASS has it: `None` while auto-hide keeps the strip off the panel. The painter,
    /// the router and the occlusion readers ask this; "could the panel host the strip" questions ask `for_panel`.
    pub fn for_glass(n: usize, pw: usize, ph: usize) -> Option<Layout> {
        if !shown() { return None; }
        Self::for_panel(n, pw, ph)
    }

    /// A left/right dock: tiles stacked down a strip centred on that edge, overflowing like the bottom one.
    fn for_panel_vert(n: usize, pw: usize, ph: usize) -> Option<Layout> {
        let fit = |k: usize| -> Option<Layout> {
            let glyphs = LABEL_MAX;
            let tile_w = 2 * PAD() + glyphs * CELL_W();
            let w = 2 * PAD() + tile_w;
            let h = 2 * PAD() + k * TILE_H() + (k - 1) * PAD();
            if w > MAX_STRIP_W || w + 2 * PAD() > pw || h + 2 * PAD() > ph { return None; }
            let x = if position() == 1 { PAD() } else { pw - PAD() - w };
            Some(Layout { x, y: (ph - h) / 2, w, h, n: k, tile_w, glyphs, overflow: 0, vert: true })
        };
        if let Some(l) = fit(n) { return Some(l); }
        let mut k = n - 1;
        while k >= 1 {
            if let Some(mut l) = fit(k) { l.overflow = n - (k - 1); return Some(l); }
            k -= 1;
        }
        None
    }
}

/// Everything DOCK2 paints that the model rows do not already say, folded into the damage signature.
fn dock2_sig() -> u64 {
    let pend = LAUNCH_APP.load(Ordering::Relaxed) as u64;
    let phase = if pend != 0 { LAUNCH_PHASE.load(Ordering::Relaxed) as u64 & 1 } else { 0 };
    (position() as u64) | (TRASH_FULL.load(Ordering::Relaxed) as u64) << 2 | phase << 3 | (DND_HOT.load(Ordering::Relaxed) as u64) << 4 | pend << 8 | (DND_APP.load(Ordering::Relaxed) & 0xFFFF) << 40 ^ wm::attention_sig() // FOCUSSTEAL (B698): the refused window's one-beat pulse is part of what was painted (LINE-NEUTRAL append). DRAGDROP (B440): the hovered Trash relights
}

/// The pin id of the pending launch's tile, or `WIN_NONE`.
fn launch_pending_id() -> wm::WinId {
    match LAUNCH_APP.load(Ordering::Relaxed) { 0 => wm::WIN_NONE, k => DP_PINS[(k - 1) as usize].id }
}

/// `[dock] group left=<n> minimized=<n> trash=<empty|full>` when the triple changes.
fn group_witness(rows: &[wm::DockEntry]) {
    let left = rows.iter().filter(|r| dock2_group(r) == 0).count() as u64;
    let min = rows.iter().filter(|r| dock2_group(r) == 1).count() as u64;
    let full = TRASH_FULL.load(Ordering::Relaxed) as u64;
    let k = left | min << 24 | full << 48;
    if GROUP_SEEN.swap(k, Ordering::Relaxed) != k {
        serial_println!("[dock] group left={} minimized={} trash={} separator={} position={} autohide={}", left, min, if full != 0 { "full" } else { "empty" }, (left > 0) as u8, position_word(), autohide() as u8);
    }
}

/// Sample every minimised tile's window into the cache the row composer reads (once per repaint).
fn thumbs_refresh(l: &Layout, rows: &[wm::DockEntry]) {
    let Some(mut th) = THUMBS.try_lock() else { return };
    th.clear();
    let (w, h) = (l.tile_w.saturating_sub(4), TILE_H().saturating_sub(4));
    if w == 0 || h == 0 { return; }
    for (t, r) in rows.iter().enumerate().take(l.n) {
        if dock2_group(r) != 1 || l.is_overflow(t) { continue; }
        let mut px = alloc::vec::Vec::new();
        if px.try_reserve_exact(w * h).is_err() { continue; }
        px.resize(w * h, ceramic::shade_gain(theme::surface_raised(), 0, ceramic::CONTROL_GAIN_Q16));
        if wm::thumb(r.id, &mut px, w, h) { th.push((r.id, w, h, px)); }
    }
}

/// DOCK2's part of strip row `j`: the separator, the minimised tiles' thumbnails, the Trash glyph, the launch pulse.
fn dock2_overlay(out: &mut [u32], l: &Layout, rows: &[wm::DockEntry], j: usize) {
    let n = l.n.min(rows.len());
    if let Some(s) = sep_index(rows, n) {
        if let Some((tx, ty, tw, th)) = l.tile(s) {
            let (bx, by) = (tx - l.x, ty - l.y);
            if l.vert {
                let sy = by.saturating_sub((PAD() / 8).max(1) + 1);
                if j == sy { for i in bx..(bx + tw).min(l.w) { out[i] = theme::line_subtle(); } }
            } else if j >= by && j < by + th {
                let sx = bx.saturating_sub(PAD() / 2 + 1);
                if sx < l.w { out[sx] = theme::line_subtle(); }
            }
        }
    }
    let pend = launch_pending_id();
    let thumbs = THUMBS.try_lock();
    for (t, r) in rows.iter().enumerate().take(n) {
        if l.is_overflow(t) { continue; }
        let Some((tx, ty, tw, th)) = l.tile(t) else { continue };
        let (bx, by) = (tx - l.x, ty - l.y);
        let pip_band = j >= by + th && j < by + th + PAD();
        if pip_band && row_running(r) && !r.visible && dock2_group(r) == 0 { // DOCK2 M6: a minimised pinned app is still RUNNING
            let d = IND_D();
            let (px0, py0) = (bx + tw / 2 - d / 2, by + th + (PAD() - d) / 2);
            for i in px0..(px0 + d).min(l.w) { if strip::in_disc(i, j, px0, py0, d) { out[i] = theme::accent(); } }
            continue;
        }
        if pip_band && (r.id == TRASH_PIN_ID || (pend != wm::WIN_NONE && r.id == pend) || wm::attention_lit(r.owner_asid)) { // FOCUSSTEAL (B698): a window refused focus pulses its tile once (`wm::attention`; LINE-NEUTRAL append)
            let d = IND_D();
            let (px0, py0) = (bx + tw / 2 - d / 2, by + th + (PAD() - d) / 2);
            let lit = LAUNCH_PHASE.load(Ordering::Relaxed) & 1 == 0 && !wm::attention_lit(r.owner_asid); // FOCUSSTEAL (B698): the pulse is the running dot DIMMED for one beat (LINE-NEUTRAL append)
            let ink = if r.id == TRASH_PIN_ID { ceramic::shade(theme::surface_window(), j) } else if lit { theme::accent() } else { theme::line_strong() };
            for i in px0.saturating_sub(1)..(px0 + d + 1).min(l.w) {
                if strip::in_disc(i, j, px0, py0, d) || r.id == TRASH_PIN_ID { out[i] = ink; }
            }
            continue;
        }
        if j < by + 2 || j + 2 >= by + th { continue; }
        let v = j - by - 2;
        if r.id == TRASH_PIN_ID {
            let (kx, kw, kh, kr) = (bx + 2, tw.saturating_sub(4), th.saturating_sub(4), super::draw::icon_radius(th.saturating_sub(4))); let keep = super::draw::row_keep(out, kx, kw, kr); trash_glyph_row(out, bx, tw, th, j - by, TRASH_POLLED.load(Ordering::Relaxed) > 0, ceramic::shade_gain(dnd_face(), j, ceramic::CONTROL_GAIN_Q16)); super::draw::row_round(out, &keep, kx, kw, kh, j - by - 2, kr); // GLASSKIT (B628): the Trash tile's plate rounded and anti-aliased by the kit — the glyph itself untouched (LINE-NEUTRAL, code before comment). DRAGDROP (B440): the selection face while a drag hovers it
        } else if dock2_group(r) == 1 {
            if let Some(g) = thumbs.as_ref() {
                if let Some((_, w, h, px)) = g.iter().find(|e| e.0 == r.id) {
                    if v < *h { for u in 0..*w { if bx + 2 + u < l.w { out[bx + 2 + u] = px[v * w + u]; } } }
                }
            }
        }
    }
}

/// Our Trash glyph, one row: a lid with a handle over a can; FULL fills the can, EMPTY draws its ribs.
fn trash_glyph_row(out: &mut [u32], bx: usize, tw: usize, th: usize, y: usize, full: bool, face: u32) {
    let ink = theme::text_primary();
    for i in bx + 2..bx + tw - 2 { if i < out.len() { out[i] = face; } }
    let gh = (th * 2 / 3).max(8);
    let gw = (gh * 3 / 4).max(6);
    let (gx, gy) = (bx + (tw - gw) / 2, (th - gh) / 2);
    if y < gy || y >= gy + gh { return; }
    let r = y - gy;
    let s = (gh / 12).max(1);
    let lid = gh / 6;
    let put = |out: &mut [u32], a: usize, b: usize| { for i in a..b { if i < out.len() { out[i] = ink; } } };
    if r < s { put(out, gx + gw / 3, gx + gw - gw / 3); return; } // the handle
    if r < lid { if r >= lid - s { put(out, gx.saturating_sub(s), gx + gw + s); } else { put(out, gx + gw / 3, gx + gw / 3 + s); put(out, gx + gw - gw / 3 - s, gx + gw - gw / 3); } return; }
    let inset = (r - lid) * s / gh.max(1); // the can tapers by one stroke toward its foot
    let (a, b) = (gx + s + inset, gx + gw - s - inset);
    if r + s >= gh { put(out, a, b); return; }
    put(out, a, a + s); put(out, b - s, b);
    if full { put(out, a + s + 1, b - s - 1); } else { let c = (a + b) / 2; put(out, c, c + s); }
}

/// A side dock's menu, painted as its own rect over everything each pass while it is open; its last rect is
/// vacated (and the windows under it re-damaged) the pass after it closes. Returns whether it painted.
fn side_menu_pass(l: Option<&Layout>, mnu: Option<MenuGeo>, rows: &[wm::DockEntry]) -> bool {
    if let (Some(l), Some(g)) = (l, mnu) {
        if l.vert {
            let r = (g.mx, g.my, g.mw, g.mh);
            let under = super::crystal::sheet::Under::scan(rows); // MENUS2 (B652): the scene the sheet's band blends over
            let ok = strip::paint("dock", r, |out, j| { for i in 0..g.mw { out[i] = wm::DESKTOP_BG; } menu_box(out, g.mw, 0, g, j, &under); });
            if ok { SIDE_RECT.store(strip::pack_rect(Some(r)), Ordering::Relaxed); }
            return ok;
        }
    }
    let old = SIDE_RECT.swap(0, Ordering::Relaxed);
    if old != 0 {
        let (x, y, w, h) = strip::unpack_rect(old);
        strip::erase_rect((x, y, w, h));
        wm::damage_intersecting(x, y, w, h);
        PASS_OWED.store(true, Ordering::Release);
    }
    false
}

/// The tile menu's six labels.
fn menu_label(row: usize, keep: bool, at_login: bool) -> &'static [u8] {
    match row {
        0 => if keep { b"Remove from Dock" } else { b"Keep in Dock" },
        1 => if at_login { b"[x] Open at Login" } else { b"[ ] Open at Login" },
        2 => b"Show in Quarry",
        3 => b"Show All Windows",
        4 => b"Hide",
        _ => b"Quit",
    }
}

/// The owner's real windows on the strip's scan.
fn owner_windows(owner: u64) -> alloc::vec::Vec<wm::WinId> {
    let mut rows = ModelBuf::take();
    let (n, _) = wm::dock_scan(&mut rows, (0, 0, 0, 0));
    rows[..n].iter().filter(|r| r.owner_asid == owner && row_running(r)).map(|r| r.id).collect()
}

/// Menu rows 2..=4: Show in Quarry (latched for the service pass), Show All Windows (raise every one), Hide (park every one).
fn menu_item(prow: usize, owner: u64) {
    match prow {
        2 => {
            let app = dp_spec_of_owner(owner);
            let dir = match app.map(|i| DP_PINS[i].verb) {
                Some(v) if v.starts_with('/') => v.rsplit_once('/').map(|(d, _)| if d.is_empty() { "/" } else { d }).unwrap_or("/apps"),
                _ => "/apps",
            };
            *REVEAL_OWED.lock() = Some(alloc::string::String::from(dir));
            serial_println!("[dock] menu show-in-quarry owner={:#x} app={} dir={} -> requested", owner, app.map(|i| DP_PINS[i].name).unwrap_or("program"), dir);
        }
        3 => {
            let w = owner_windows(owner);
            if !w.is_empty() { focus_set(if wm::is_kernel_owner(owner) { 0 } else { owner }); wm::focus_changed(owner); }
            serial_println!("[dock] menu show-all owner={:#x} -> raised={}", owner, w.len());
        }
        _ => {
            let w = owner_windows(owner);
            let mut parked = 0usize;
            for id in w.iter() { if matches!(wm::minimise(*id), "parked" | "parked-visible") { parked += 1; } }
            serial_println!("[dock] menu hide owner={:#x} windows={} -> parked={}", owner, w.len(), parked);
        }
    }
}

/// The Trash tile's press: open the user's Trash in Quarry (latched; the service pass reads the directory).
fn trash_press(x: i32, y: i32, t: usize, n: usize) -> bool {
    TRASH_OPEN_OWED.store(true, Ordering::Release);
    PRESS_OUTCOME.store(DOCK_OUT_BACKGROUND, Ordering::Relaxed);
    serial_println!("[dock] press at ({},{}) tile={}/{} trash={} -> open requested", x, y, t, n, if TRASH_FULL.load(Ordering::Relaxed) { "full" } else { "empty" });
    true
}

/// A press on a pin tile (no window yet) starts the launch pulse for its app.
fn launch_arm(r: &wm::DockEntry) {
    if row_running(r) { return; }
    let Some(i) = (0..DP_PINS.len()).find(|&i| DP_PINS[i].id == r.id) else { return };
    LAUNCH_T0.store(crate::arch::ms(), Ordering::Relaxed);
    LAUNCH_PHASE.store(0, Ordering::Relaxed);
    LAUNCH_APP.store(i as u32 + 1, Ordering::Release);
}

/// Has app `i` a real row on the strip? (Its first window is present.)
fn launch_landed(i: usize) -> bool {
    let mut rows = ModelBuf::take();
    let (n, _) = wm::dock_scan(&mut rows, (0, 0, 0, 0));
    dp_refresh(&rows, n);
    rows[..n].iter().any(|r| row_running(r) && dp_owner_is(i, r.owner_asid))
}

/// The service pass's DOCK2 half (from [`lp_service`]): the pending launch (landed / pulse phase / bound), the
/// auto-hide reveal, and a composite when any of it changed what the strip shows.
fn dock2_service(now: u64) {
    let k = LAUNCH_APP.load(Ordering::Acquire);
    if k != 0 {
        let i = (k - 1) as usize;
        let dt = now.wrapping_sub(LAUNCH_T0.load(Ordering::Relaxed));
        if launch_landed(i) {
            LAUNCH_APP.store(0, Ordering::Release);
            LAUNCH_LAST.store(dt, Ordering::Relaxed);
            serial_println!("[dock] launch app={}{} first_window_ms={}", DP_PINS[i].name, if dp_direct_take_done(i) { " by=dock direct=1" } else { "" }, dt); // DOCKSHELL (B555): a direct pin launch says so
            PASS_OWED.store(true, Ordering::Release);
        } else if dt >= LAUNCH_BOUND_MS {
            LAUNCH_APP.store(0, Ordering::Release);
            LAUNCH_LAST.store(u64::MAX, Ordering::Relaxed);
            serial_println!("[dock] launch app={} first_window_ms=timeout bound_ms={}", DP_PINS[i].name, LAUNCH_BOUND_MS);
            let mut body = alloc::string::String::from(DP_PINS[i].name);
            body.push_str(" did not open a window in 10 s.");
            let _ = crate::video::dialog::notice(b"Dock", body.as_bytes()); // DIALOG2 (B404): THE router; notice_post retired
            PASS_OWED.store(true, Ordering::Release);
        } else {
            let ph = (dt / PULSE_MS) as u32;
            if LAUNCH_PHASE.swap(ph, Ordering::Relaxed) & 1 != ph & 1 { PASS_OWED.store(true, Ordering::Release); }
        }
    }
    if autohide() {
        if let Some(p) = crate::video::panel_info_nonblocking() {
            let (pw, ph) = (p.width, p.height);
            let (cx, cy) = crate::pal::cursor::pos(pw as i32, ph as i32);
            let (cx, cy) = (cx.max(0) as usize, cy.max(0) as usize);
            let at_edge = match position() { 1 => cx <= 2, 2 => cx + 3 >= pw, _ => cy + 3 >= ph };
            let (sx, sy, sw, sh) = SLOT.rect();
            let m = PAD();
            let over = sw != 0 && cx + m >= sx && cx < sx + sw + m && cy + m >= sy && cy < sy + sh + m;
            let want = at_edge || (REVEALED.load(Ordering::Relaxed) && over) || MENU_OPEN.load(Ordering::Relaxed);
            if REVEALED.swap(want, Ordering::AcqRel) != want {
                if !want && sw != 0 { wm::damage_intersecting(sx, sy, sw, sh); }
                PASS_OWED.store(true, Ordering::Release);
            }
        }
    }
    if wm::attention_tick(now) { PASS_OWED.store(true, Ordering::Release); } if PASS_OWED.swap(false, Ordering::AcqRel) { wm::composite(); } // FOCUSSTEAL (B698): the pulse's start and end owe the strip a pass (LINE-NEUTRAL append)
}

/// The dock's service pass, DOCK2's half (from [`dockpin_service`]): the Trash's state, the Trash / Show in
/// Quarry opens, the position/auto-hide save.
fn dock2_store_service() {
    let now = crate::arch::ms();
    let tgen = crate::fs::trash::generation(); let tseen = TRASH_SEEN.load(Ordering::Relaxed); let unread = TRASH_UNREAD_UNTIL.load(Ordering::Relaxed);
    if (tgen != tseen || (unread != 0 && now >= unread)) && !TRASH_READER.load(Ordering::Acquire) { TRASH_SEEN.store(tgen, Ordering::Relaxed);
        if !trash_read_off_pump(tseen == u64::MAX) { trash_read(tseen == u64::MAX, "pump"); } // HIDSTALL2 (B509): the read runs on a worker core, off the hid pump's
    }
    let reveal = REVEAL_OWED.lock().take();
    let open = if TRASH_OPEN_OWED.swap(false, Ordering::AcqRel) { Some(crate::fs::trash::trash_dir()) } else { reveal };
    if let Some(dir) = open {
        #[cfg(feature = "quarry")]
        let ok = crate::video::quarry::live::open_at(&dir);
        #[cfg(not(feature = "quarry"))]
        let ok = false;
        serial_println!("[dock] quarry open dir={} -> {}", dir, if ok { "shown" } else if cfg!(feature = "quarry") { "declined" } else { "quarry-not-compiled" });
    }
    if PREFS_SAVE_OWED.swap(false, Ordering::AcqRel) {
        use crate::prefs::{key, PrefValue as P};
        let a = crate::prefs_client::pref_set(crate::prefs::NS, key::DOCK_POSITION, P::Str(alloc::string::String::from(position_word())));
        let b = crate::prefs_client::pref_set(crate::prefs::NS, key::DOCK_AUTOHIDE, P::Bool(autohide()));
        serial_println!("[dock] prefs position={} autohide={} via=settings saved={}", position_word(), autohide() as u8, if a.is_ok() && b.is_ok() { "ok" } else { "-1" });
    }
}

// ── HIDSTALL2 (rmbp-ledger B509): the Trash read off the hid pump's core ────────────────────────────────────────────────
//
// Flight 27: `[dock] trash state why=change full=1 took_ms=1145` beside `[lag] stall … stage=hid stage_ms=447 … pump=desktop-app
// pump_ms=1147.3 masked_ms=151` — `trash::count()` is a run of IRQ-masked UnaFS transactions, and this service pass runs on
// the `usb-pump`, which shares its core with the `hid-pump` task: every masked span was a span with no HID pass. The read now
// runs as a one-shot `dock-trash` task on a worker core that is neither the render core nor the service core
// (`smp::xhci_worker_cpu`: UnaFS may take the storage loan, so the render/service exclusion that rule enforces applies); with
// no such core it runs inline as before and says `on=pump`. `TRASH_READER` keeps one read in flight; a change during the
// read is picked up by the next pass (TRASH_SEEN was stored before the spawn).

static TRASH_READER: AtomicBool = AtomicBool::new(false);

/// The Trash's full/empty read, its glass relight and its line.
fn trash_read(first: bool, on: &str) {
    let t0 = crate::arch::ms();
    let (items, bytes) = match crate::fs::trash::usage() { // TRASHBATCHDOCK (B762): the count and bytes, one walk, for the glyph and the confirm
        Ok(u) => u,
        Err(e) => {
            // READSIDE10 (SR10256): unreadable is not empty: the glyph and the count stay, the read is asked again.
            TRASH_UNREAD_UNTIL.store(crate::arch::ms() + 5_000, Ordering::Relaxed);
            serial_println!("[dock] trash state unreadable: {} (kept full={}; asked again in 5 s)", e, TRASH_FULL.load(Ordering::Relaxed) as u8);
            return;
        }
    };
    TRASH_UNREAD_UNTIL.store(0, Ordering::Relaxed);
    let full = items > 0;
    TRASH_BYTES.store(bytes, Ordering::Relaxed);
    let moved = TRASH_POLLED.swap(items as u64, Ordering::Relaxed) != items as u64;
    if TRASH_FULL.swap(full, Ordering::Relaxed) != full || moved { PASS_OWED.store(true, Ordering::Release); }
    serial_println!("[dock] trash state why={} full={} took_ms={} on={} (HIDSTALL2: read on a change, off the hid pump's core)", if first { "first" } else { "change" }, full as u8, crate::arch::ms().saturating_sub(t0), on);
}

/// Spawn the read on a worker core; `false` = no worker core apart from the pump's (the caller reads inline).
fn trash_read_off_pump(first: bool) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        let Some(cpu) = crate::arch::smp::xhci_worker_cpu(0).filter(|&c| c != crate::hidstall::pump_cpu()) else { return false };
        if TRASH_READER.swap(true, Ordering::AcqRel) {
            return true;
        }
        crate::arch::sched::spawn_stack("dock-trash", trash_reader, first as usize, cpu, crate::arch::sched::PRIO_NORMAL, crate::arch::sched::DOCK_TRASH_STACK_SIZE); // UNLOCKSTACK (B1092): off the blanket 16 KiB (flight 39: high=21576 in the keyed walk); the numbers are at sched.rs's tail
        true
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = first;
        false
    }
}

#[cfg(target_arch = "x86_64")]
fn trash_reader(first: usize) {
    trash_read(first != 0, "worker");
    TRASH_READER.store(false, Ordering::Release);
}

/// `system.dock.position` / `system.dock.autohide` at login (with the pins).
fn dock2_load() {
    let p = crate::prefs_client::sys_text(crate::prefs::key::DOCK_POSITION);
    let a = crate::prefs_client::sys_flag(crate::prefs::key::DOCK_AUTOHIDE).unwrap_or(false);
    if !set_position(p.as_deref().unwrap_or("bottom"), false) { set_position("bottom", false); }
    set_autohide(a, false);
    serial_println!("[dock] prefs position={} autohide={} via=login", position_word(), a as u8);
}

/// The app-band rank of extra `k` (0-based within the extras), for [`fixed_rank`].
fn extra_rank(k: usize) -> u64 { EXTRA_POS[k + DP_FIRST_EXTRA].load(Ordering::Relaxed) as u64 }

/// The extras in their current order.
fn extras_ordered() -> alloc::vec::Vec<usize> {
    let mut v: alloc::vec::Vec<usize> = (DP_FIRST_EXTRA..DP_PINS.len()).collect();
    v.sort_by_key(|&i| EXTRA_POS[i].load(Ordering::Relaxed));
    v
}

fn set_order(v: &[usize]) { for (p, &i) in v.iter().enumerate() { EXTRA_POS[i].store((DP_FIRST_EXTRA + p) as u8, Ordering::Relaxed); } }

/// The pin list as saved: the fixed three in table order, then the app band in the dock's order. Pure on the mask.
fn dp_render_ordered(mask: u32) -> alloc::string::String {
    let mut s = alloc::string::String::new();
    let order: alloc::vec::Vec<usize> = (0..DP_FIRST_EXTRA).chain(extras_ordered()).collect();
    for i in order { if mask & (1 << i) != 0 { if !s.is_empty() { s.push(','); } s.push_str(DP_PINS[i].name); } }
    s
}

/// The app band's order from a saved pin list: listed extras first, in list order; the rest after, in table order.
fn dp_order_from(text: &[u8]) {
    let mut v: alloc::vec::Vec<usize> = alloc::vec::Vec::new();
    for item in text.split(|&b| b == b',' || b == b'\n') {
        let l = core::str::from_utf8(item).unwrap_or("").trim();
        if let Some(i) = (DP_FIRST_EXTRA..DP_PINS.len()).find(|&i| DP_PINS[i].name.eq_ignore_ascii_case(l)) { if !v.contains(&i) { v.push(i); } }
    }
    for i in DP_FIRST_EXTRA..DP_PINS.len() { if !v.contains(&i) { v.push(i); } }
    set_order(&v);
}

/// The table extra a tile names (its pin, or a pinned app's live window).
fn tile_extra(r: &wm::DockEntry) -> Option<usize> {
    dp_pin_index(r.id).or_else(|| dp_extra_of_owner(r.owner_asid).map(|k| k + DP_FIRST_EXTRA))
}

/// A press on an app-band tile captures the pointer for a reorder (x86's drain feeds the capture; see `capture`).
fn reorder_arm(r: &wm::DockEntry) {
    if !cfg!(target_arch = "x86_64") || !row_running(r) { return; } // a PIN's drag is `pin_release`'s // aarch64 feeds no capture (PREFSUI's owed line)
    let Some(i) = tile_extra(r) else { return };
    DRAG_FROM.store(i as u32, Ordering::Release);
    crate::video::capture::begin(|_, _| {}, reorder_release);
}

/// The capture's release: over another app-band tile, move the dragged app to that place and latch the save.
fn reorder_release(x: i32, y: i32) {
    let from = DRAG_FROM.swap(u32::MAX, Ordering::AcqRel);
    if from == u32::MAX || x < 0 || y < 0 { return; }
    let mut rows = ModelBuf::take();
    let Some((n, l)) = router_model(&mut rows) else { return };
    let Some(t) = l.tile_at(x as usize, y as usize) else { return };
    if t >= n || l.is_overflow(t) { return; }
    let Some(to) = tile_extra(&rows[t]) else { return };
    if to == from as usize { return; }
    reorder(from as usize, to);
}

/// Move extra `from` to `to`'s place in the app band; latch the save. `[dock] reorder app=<a> to=<i> pins=<list>`.
fn reorder(from: usize, to: usize) {
    let mut v = extras_ordered();
    let Some(a) = v.iter().position(|&i| i == from) else { return };
    let Some(b) = v.iter().position(|&i| i == to) else { return };
    let x = v.remove(a);
    v.insert(b, x);
    set_order(&v);
    DP_SAVE_OWED.store(true, Ordering::Release);
    PASS_OWED.store(true, Ordering::Release);
    serial_println!("[dock] reorder app={} to={} pins={}", DP_PINS[from].name, b, dp_render_ordered(DP_MASK.load(Ordering::Relaxed)));
}

/// `tests dock` — DOCK2's witness: the right group (separator, Trash, a minimised fixture window's thumbnail and its
/// raise), the launch pulse to a landed window, the six menu items, the edge and auto-hide applied live.
#[cfg(feature = "witness")]
pub fn dock2_selftest() {
    static SURF: [u32; 64] = [crate::video::theme::fixture::LEAF; 64];
    let owner = DP_PIN_OWNER + 3; // the `activity` pin's owner: a window under it is "activity's first window"
    let Some(fb) = super::panel_snapshot().filter(|f| f.is_ready()) else { serial_println!(":: DOCK2: no panel :: SKIP ::"); return };
    let (pw, ph) = (fb.width(), fb.height());
    let (pos0, ah0, focus0) = (position_word(), autohide(), focus_get());
    set_position("bottom", false); set_autohide(false, false);
    // Launch: the pulse starts on a pin press for activity, and lands on the fixture window.
    LAUNCH_T0.store(crate::arch::ms(), Ordering::Relaxed); LAUNCH_APP.store(4, Ordering::Release);
    let pend_ok = launch_pending_id() == DP_PINS[3].id;
    let win = wm::create(owner, SURF.as_ptr() as usize, core::mem::size_of_val(&SURF), 8, 8, 32, b"dock2");
    if win == wm::WIN_NONE { LAUNCH_APP.store(0, Ordering::Release); serial_println!(":: DOCK2: fixture — table full :: SKIP ::"); return; }
    dock2_service(crate::arch::ms());
    let launch_ok = pend_ok && LAUNCH_APP.load(Ordering::Acquire) == 0 && LAUNCH_LAST.load(Ordering::Relaxed) != u64::MAX;
    // The right group: park the fixture; its tile moves past the separator and carries a thumbnail.
    let parked = wm::minimise(win);
    let mut rows = ModelBuf::take();
    let (sep, trash, min, thumb, raised) = match router_model(&mut rows) {
        Some((n, l)) => {
            let sep = sep_index(&rows, n);
            let trash = rows[..n].last().map(|r| r.id == TRASH_PIN_ID).unwrap_or(false) && l.tile(n - 1).is_some();
            let min = rows[..n].iter().filter(|r| dock2_group(r) == 1).count();
            let mut px = [0u32; 16];
            let thumb = wm::thumb(win, &mut px, 4, 4) && px.iter().all(|&p| p == crate::video::theme::fixture::LEAF);
            let t = rows[..n].iter().position(|r| r.id == win && dock2_group(r) == 1);
            let left_kept = !pinned_app(owner) || rows[..n].iter().any(|r| r.id == win && dock2_group(r) == 0);
            let mut raised = false;
            if let (Some(t), Some(s)) = (t, sep) {
                if t >= s {
                    if let Some((tx, ty, tw, th)) = l.tile(t) { raised = press_at((tx + tw / 2) as i32, (ty + th / 2) as i32) && wm::info(win).map(|i| i.z > wm::shell_z()).unwrap_or(false); lp_release(); crate::video::capture::cancel(); DRAG_FROM.store(u32::MAX, Ordering::Release); }
                }
            }
            (sep.is_some(), trash && left_kept && menu_label_trash_ok(), min, thumb, raised)
        }
        None => (false, false, 0, false, false),
    };
    let left = rows.iter().filter(|r| dock2_group(r) == 0).count();
    // The menu: six items, the Quit row last.
    let items = (0..MENU_ITEMS).map(|r| menu_label(r, false, false)).filter(|s| !s.is_empty()).count();
    let menu_ok = items == 6 && menu_label(MENU_QUIT, false, false) == b"Quit";
    // The edge, live: a left dock stacks its tiles down the left edge; auto-hide takes the strip off the glass.
    set_position("left", false);
    let vert_ok = Layout::for_panel(4, pw, ph).map(|l| l.vert && l.x == PAD() && l.tile(1).map(|t| t.1 > l.tile(0).map(|u| u.1).unwrap_or(0)).unwrap_or(false)).unwrap_or(false);
    set_position("bottom", false);
    set_autohide(true, false); REVEALED.store(false, Ordering::Relaxed); MENU_OPEN.store(false, Ordering::Relaxed);
    let hide_ok = Layout::for_glass(4, pw, ph).is_none() && Layout::for_panel(4, pw, ph).is_some();
    set_autohide(false, false);
    wm::close(win);
    set_position(pos0, false); set_autohide(ah0, false); focus_set(focus0);
    let ok = sep && trash && min >= 1 && thumb && raised && launch_ok && menu_ok && vert_ok && hide_ok && matches!(parked, "parked" | "parked-visible");
    serial_println!("[dock] dock2 legs park={} thumb={} raise={} launch_ms={} vert={} hide={}", parked, thumb as u8, raised as u8, LAUNCH_LAST.load(Ordering::Relaxed), vert_ok as u8, hide_ok as u8);
    serial_println!(":: DOCK2: left={} separator={} trash={} minimized={} launch_indicator={} menu_items={} position={} autohide={} -> {} ::",
        left, sep as u8, trash as u8, min, if launch_ok { "ok" } else { "no" }, if menu_ok { items } else { 0 }, position_word(), autohide() as u8, if ok { "PASS" } else { "FAIL" });
}

// ── DOCK2 M6 (seat's answers): the Mac shape for a minimised pinned app, pins launch on RELEASE, Empty Trash… ──────
//
// * A minimised window of a PINNED app keeps the app's left tile (running pip) and adds a THUMBNAIL COPY of the
//   window in the right group (`stamp == THUMB_COPY`); an unpinned app's minimised window is only the thumbnail.
//   The copies are counted for the two count-only readers by [`thumb_copies_of`] (`wm::dock_tiles`, `strip_rect`).
// * A press on a pin tile CAPTURES and launches nothing; the release launches (the pulse starts then) unless the
//   pointer moved past [`PIN_DRAG_PX`] — a drag, which reorders the app band when it ends on another app tile.
// * The Trash tile's right-click menu: one item, Empty Trash…, through DIALOG's confirm; the empty runs on the
//   service pass. `[dock] menu empty-trash answer=<ok|cancel> removed=<n>`.

/// The `stamp` that marks a model row as a thumbnail COPY (real stamps are allocation ordinals, never this).
const THUMB_COPY: u64 = u64::MAX;

/// Is `owner` a pinned app of the dock's table (it keeps its left tile while minimised)?
fn pinned_app(owner: u64) -> bool { dp_spec_of_owner(owner).map(dp_is_pinned).unwrap_or(false) }

/// How many thumbnail copies a set of minimised owners adds (one per minimised window of a pinned app). Lock-free.
pub(super) fn thumb_copies_of(owners: impl Iterator<Item = u64>) -> usize { owners.filter(|&o| pinned_app(o)).count() }

/// Append a thumbnail copy of every minimised pinned-app window.
fn pin_thumb_copies(rows: &mut Model, n: usize) -> usize {
    let mut n = n;
    rows.truncate(n);
    for k in 0..n {
        let r = rows[k];
        if row_running(&r) && !r.visible && r.stamp != THUMB_COPY && pinned_app(r.owner_asid) {
            let mut c = r;
            c.stamp = THUMB_COPY;
            rows.push(c);
            n += 1;
        }
    }
    n
}

/// RAII: while held, a pin press launches at once (the fixtures press without a release).
struct Immediate;
static IMMEDIATE: AtomicU32 = AtomicU32::new(0);
impl Immediate { fn on() -> Immediate { IMMEDIATE.fetch_add(1, Ordering::AcqRel); Immediate } }
impl Drop for Immediate { fn drop(&mut self) { IMMEDIATE.fetch_sub(1, Ordering::AcqRel); } }

/// Pointer travel (panel px, either axis summed) past which a pin press is a drag.
#[allow(non_snake_case)] fn PIN_DRAG_PX() -> i32 { (2 * PAD()) as i32 }
static PIN_X0: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);
static PIN_Y0: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);
static PIN_IX: AtomicU32 = AtomicU32::new(u32::MAX);
static PIN_DRAG: AtomicBool = AtomicBool::new(false);
static PIN_BYPASS: AtomicBool = AtomicBool::new(false);

/// A press on a closed PIN tile: capture, launch nothing (x86 — aarch64 feeds no capture and keeps launch-on-press).
fn pin_press_defer(r: &wm::DockEntry, x: i32, y: i32) -> bool {
    if !cfg!(target_arch = "x86_64") || row_running(r) || PIN_BYPASS.load(Ordering::Acquire) || IMMEDIATE.load(Ordering::Acquire) != 0 { return false; }
    let Some(i) = (0..DP_PINS.len()).find(|&i| DP_PINS[i].id == r.id) else { return false };
    PIN_X0.store(x, Ordering::Relaxed); PIN_Y0.store(y, Ordering::Relaxed);
    PIN_DRAG.store(false, Ordering::Relaxed);
    PIN_T0.store(crate::arch::ms().max(1), Ordering::Relaxed); PIN_LANE_SAID.store(false, Ordering::Relaxed); PIN_IX.store(i as u32, Ordering::Release); // HIDSTALL (B485): the press time the release timeout reads. HIDSTALL2 (B509): the in-lane line re-armed
    crate::video::capture::begin(pin_motion, pin_release);
    serial_println!("[dock] press at ({},{}) app={} -> armed (launches on release)", x, y, DP_PINS[i].name);
    true
}

fn pin_motion(x: i32, y: i32) {
    if (x - PIN_X0.load(Ordering::Relaxed)).abs() + (y - PIN_Y0.load(Ordering::Relaxed)).abs() > PIN_DRAG_PX() { PIN_DRAG.store(true, Ordering::Relaxed); }
}

/// The pin's release: no travel = the launch (the same arm a press used to take, pulse from now); travel = a drag.
fn pin_release(x: i32, y: i32) {
    pin_motion(x, y);
    let i = PIN_IX.swap(u32::MAX, Ordering::AcqRel);
    if i == u32::MAX { return; }
    let i = i as usize;
    if !PIN_DRAG.load(Ordering::Relaxed) {
        PIN_BYPASS.store(true, Ordering::Release);
        let ok = press_at(PIN_X0.load(Ordering::Relaxed), PIN_Y0.load(Ordering::Relaxed));
        PIN_BYPASS.store(false, Ordering::Release);
        // HIDSTALL2 (B509): the release's own line — how long after the press it was routed, and how long it sat in the pal
        // ring (`lane_ms=`, push to route); `waited=1` when the timeout held off for it.
        let now = crate::arch::ms();
        let lane = crate::hidstall::release_lane_ms(now);
        let after = now.saturating_sub(PIN_T0.load(Ordering::Relaxed));
        let waited = after >= crate::hidstall::DOCK_RELEASE_TIMEOUT_MS;
        if waited { crate::hidstall::note_release_waited(lane); }
        serial_println!("[dock] press at ({},{}) app={} release=edge after_ms={} lane_ms={} waited={} -> {}", PIN_X0.load(Ordering::Relaxed), PIN_Y0.load(Ordering::Relaxed), DP_PINS[i].name, after, lane, waited as u8, if ok { "launched" } else { "declined" });
        return;
    }
    let mut to = None;
    if i >= DP_FIRST_EXTRA && x >= 0 && y >= 0 {
        let mut rows = ModelBuf::take();
        if let Some((n, l)) = router_model(&mut rows) {
            if let Some(t) = l.tile_at(x as usize, y as usize) { if t < n && !l.is_overflow(t) { to = tile_extra(&rows[t]).filter(|&k| k != i); } }
        }
    }
    serial_println!("[dock] pin drag app={} -> {} launch=0", DP_PINS[i].name, if to.is_some() { "reorder" } else { "none" });
    if let Some(k) = to { reorder(i, k); }
}

static EMPTY_OWED: AtomicBool = AtomicBool::new(false);

/// The Trash menu's one item: the confirm (DIALOG's alert, Cancel left, Empty Trash the default on the right). It names
/// what goes (TRASHBATCHDOCK B762): the count and bytes the off-pump read left (`TRASH_POLLED`, `TRASH_BYTES`).
fn empty_trash_ask() {
    if TRASH_UNREAD_UNTIL.load(Ordering::Relaxed) != 0 {
        trash_notice(crate::fs::trash::UNREADABLE_WORDS); // READSIDE10 (SR10256): no confirm over a count nobody could read
        serial_println!("[dock] menu empty-trash asked=0 (unreadable)");
        return;
    }
    let n = TRASH_POLLED.load(Ordering::Relaxed);
    let msg = alloc::format!("Permanently erase {} {} ({}) in the Trash?", n, if n == 1 { "item" } else { "items" }, size_words(TRASH_BYTES.load(Ordering::Relaxed)));
    let mut d = crate::video::dialog::Dlg::new(crate::video::dialog::Icon::Caution, b"Trash", msg.as_bytes(), b"You can't undo this action.", &[b"Cancel", b"Empty Trash"]);
    d.user = true;
    d.act = crate::video::dialog::Act::Hook(empty_trash_answer as fn(bool) as usize);
    let posted = crate::video::dialog::post(d);
    serial_println!("[dock] menu empty-trash asked={}", posted as u8);
}

/// DIALOG's answer (press/key route): latch the empty for the service pass, or say the cancel.
fn empty_trash_answer(ok: bool) {
    if ok { EMPTY_OWED.store(true, Ordering::Release); } else { serial_println!("[dock] menu empty-trash answer=cancel removed=0"); }
}

/// Log Out: an answer no pass has acted on yet would empty the next person's Trash.
pub fn session_end() {
    EMPTY_OWED.store(false, Ordering::Release);
}

/// The service pass's Empty Trash (a directory walk; never in the router). Called from [`dockpin_service`].
fn empty_trash_service() {
    if !EMPTY_OWED.swap(false, Ordering::AcqRel) { return; }
    if let Err(e) = empty_trash_now() {
        serial_println!("[dock] menu empty-trash answer=ok error={}", e);
        trash_notice(crate::fs::trash::empty_words(&e));
    }
}

/// READSIDE10 (SR10256): a refused Empty, said on a card.
fn trash_notice(line: &str) {
    let _ = crate::video::notify::post_full(b"Trash", b"Trash not emptied", line.as_bytes(), b"", crate::video::notify::ACT_NONE, &[]);
}

/// Toasts `Trash emptied` posted this boot — `tests trashtoast`'s `empty=` leg.
static EMPTIED_TOASTS: AtomicU64 = AtomicU64::new(0);

/// TRASHBATCHDOCK (B762) — THE Empty Trash body (the service pass after the confirm, and `tests trashtoast`): empty
/// through `fs::trash::empty_counted` (the one `[trash] emptied items= bytes= ms=` line), drop the undo journal's
/// entries that reach into the Trash (nothing there can be undone), zero the tile's state, and post ONE toast
/// `Trash emptied` with no action. Returns `(items, bytes, ms, journal entries dropped)`.
pub(crate) fn empty_trash_now() -> Result<(usize, u64, u64, usize), alloc::string::String> {
    let who = crate::video::notify::person(); // whose toast it is: the delete may outlast their session
    empty_trash_finish(who, crate::fs::trash::empty_counted())
}

/// FIXTURESAFE (SR10275): the Empty Trash's after-part — the undo entries dropped, the tile's counters, the one toast —
/// over the delete's own answer. [`empty_trash_now`] hands it the whole Trash emptied; the `tests trashtoast` fixture
/// hands it `fs::trash::purge_counted` over only its own items, so the person's Trash is never emptied by a fixture.
pub(crate) fn empty_trash_finish(who: u32, r: Result<(usize, u64, u64), alloc::string::String>) -> Result<(usize, u64, u64, usize), alloc::string::String> {
    let (n, bytes, ms) = r?;
    #[cfg(feature = "quarry")]
    let dropped = crate::video::quarry::undo::drop_trash_entries();
    #[cfg(not(feature = "quarry"))]
    let dropped = 0usize;
    TRASH_POLLED.store(0, Ordering::Relaxed);
    TRASH_BYTES.store(0, Ordering::Relaxed);
    TRASH_FULL.store(false, Ordering::Relaxed);
    PASS_OWED.store(true, Ordering::Release);
    let line = alloc::format!("{} {}, {} erased", n, if n == 1 { "item" } else { "items" }, size_words(bytes));
    EMPTIED_TOASTS.fetch_add(1, Ordering::Relaxed);
    let _ = crate::video::notify::post_for(who, b"Trash", b"Trash emptied", line.as_bytes(), b"", crate::video::notify::ACT_NONE, &[]);
    Ok((n, bytes, ms, dropped))
}

/// `Trash emptied` toasts posted so far this boot.
pub(crate) fn emptied_toasts() -> u64 {
    EMPTIED_TOASTS.load(Ordering::Relaxed)
}

/// Bytes in the words a person reads: `512 bytes`, `12 KB`, `3.4 MB`, `1.2 GB`.
fn size_words(b: u64) -> alloc::string::String {
    const K: u64 = 1024;
    let tenth = |unit: u64| (b * 10 + unit / 2) / unit;
    if b < K {
        alloc::format!("{} {}", b, if b == 1 { "byte" } else { "bytes" })
    } else if b < K * K {
        alloc::format!("{} KB", (b + K / 2) / K)
    } else if b < K * K * K {
        let t = tenth(K * K);
        alloc::format!("{}.{} MB", t / 10, t % 10)
    } else {
        let t = tenth(K * K * K);
        alloc::format!("{}.{} GB", t / 10, t % 10)
    }
}

/// The fixture's leg for the Trash menu: one row, the right label.
fn menu_label_trash_ok() -> bool {
    MENU_OPEN.load(Ordering::Relaxed) || {
        MENU_OWNER.store(TRASH_OWNER, Ordering::Relaxed);
        let mut rows = ModelBuf::take();
        match router_model(&mut rows) {
            Some((n, l)) => { MENU_TILE.store((n - 1) as u64, Ordering::Relaxed); MENU_OPEN.store(true, Ordering::Release); let g = menu_geo(&l, &rows[..n], None); MENU_OPEN.store(false, Ordering::Release); g.map(|g| g.rows == 1).unwrap_or(false) }
            None => false,
        }
    }
}

// ── DRAGDROP (rmbp-ledger B440, MACPARITY row 18) — the Trash tile as a drop target ──────────────────────────────
// The session (`video::dnd`) asks `dnd_drop_ok` at the pointer on every motion (the dock first: the strip composites
// over the windows); a yes lights the tile (`dnd_hover`, the selection token on the glyph's face, folded into
// `dock2_sig` so the strip repaints); the release calls `dnd_drop` — DOCK2's own trash path, `fs::trash::trash`.

static DND_HOT: AtomicBool = AtomicBool::new(false);

/// Is the dock's Trash tile at panel `(x, y)` (and the drag a file)? Read on every motion of a started drag.
pub(crate) fn dnd_drop_ok(x: i32, y: i32, file: bool) -> bool {
    if x < 0 || y < 0 || !file {
        return false;
    }
    let mut rows = ModelBuf::take();
    let Some((n, l)) = router_model(&mut rows) else { return false };
    matches!(l.tile_at(x as usize, y as usize), Some(t) if t < n && !l.is_overflow(t) && rows[t].id == TRASH_PIN_ID)
}

/// The session's hover moved on or off the Trash tile: relight it on the next pass.
pub(crate) fn dnd_hover(on: bool) {
    if DND_HOT.swap(on, Ordering::AcqRel) != on {
        PASS_OWED.store(true, Ordering::Release);
    }
}

/// The Trash glyph's face while a drag hovers it.
fn dnd_face() -> u32 {
    if DND_HOT.load(Ordering::Relaxed) { theme::selection() } else { theme::surface_raised() }
}

/// A drop on the Trash tile: DOCK2's trash path for one item. `Ok(<name in the Trash>)`.
pub(crate) fn dnd_drop(path: &str) -> Result<alloc::string::String, alloc::string::String> {
    let r = crate::fs::trash::trash(path);
    if matches!(&r, Err(e) if e == crate::fs::trash::NO_TRASH_REASON) { card_no_trash(path, true); } // REMFAT F11 (SR10272): a card item is refused and kept; the person is told (file tail)
    if r.is_ok() {
        TRASH_POLLED.fetch_add(1, Ordering::Relaxed); // TRASHBATCHDOCK (B762): one more item until the generation's re-read gives the exact count and bytes
        TRASH_FULL.store(true, Ordering::Relaxed);
        PASS_OWED.store(true, Ordering::Release);

    }
    r
}

// ── DRAGDROP2 (rmbp-ledger B470, MACPARITY row 18) — an APP tile as a drop target ─────────────────────────────────
// A tile names its program (`appres::key_of_title`, the same key its icon is drawn from); the program's resources
// declare its document types (FILETYPES' registrants); a drag whose every file is of a declared type may drop
// there, and the drop opens each file with that program (`video::dnd` runs the one dispatch). The hovered tile
// takes the pressed face.

/// The hovered app tile's row id + 1 (`0` = none).
static DND_APP: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// The last answer, so a drag resting on a tile reads the types once: `(tile id, first path, n, answer)`.
static DND_APP_MEMO: crate::sync::Mutex<Option<(wm::WinId, alloc::string::String, usize, Option<(alloc::string::String, alloc::string::String)>)>> = crate::sync::Mutex::new(None);

fn dnd_app_lit(id: wm::WinId) -> bool {
    DND_APP.load(Ordering::Relaxed) == id as u64 + 1
}

/// Does a program declaring `doctypes` take a file of type `mime`? Exact, `type/*`, or `*/*`.
pub(crate) fn dnd_takes(doctypes: &[alloc::string::String], mime: &str) -> bool {
    doctypes.iter().any(|d| {
        let d = d.trim();
        d == mime || d == "*/*" || (d.ends_with("/*") && mime.len() > d.len() - 1 && mime.as_bytes()[..d.len() - 1].eq_ignore_ascii_case(d[..d.len() - 1].as_bytes()))
    })
}

/// The app tile at panel `(x, y)` that takes every one of `paths`: `(tile id, app key, opener)`.
pub(crate) fn dnd_app_at(x: i32, y: i32, paths: &[alloc::string::String]) -> Option<(wm::WinId, alloc::string::String, alloc::string::String)> {
    if x < 0 || y < 0 || paths.is_empty() {
        return None;
    }
    let (id, title) = {
        let mut rows = ModelBuf::take();
        let (n, l) = router_model(&mut rows)?;
        let t = l.tile_at(x as usize, y as usize)?;
        if t >= n || l.is_overflow(t) || rows[t].id == TRASH_PIN_ID {
            return None;
        }
        let r = &rows[t];
        (r.id, alloc::vec::Vec::from(&r.title[..r.title_len.min(r.title.len())]))
    };
    if let Some((mid, mp, mn, ans)) = DND_APP_MEMO.lock().as_ref() {
        if *mid == id && *mn == paths.len() && *mp == paths[0] {
            return ans.clone().map(|(k, o)| (id, k, o));
        }
    }
    let ans = (|| {
        let key = crate::fs::appres::key_of_title(&title)?;
        let app = crate::fs::appres::app(&key)?;
        let opener = if app.path.starts_with("builtin:") { key.clone() } else { app.path.clone() };
        #[cfg(feature = "quarry")] if !crate::video::quarry::live::openers::available(&opener) { return None; }
        #[cfg(not(feature = "quarry"))] { let _ = (&opener, dnd_takes); None } // no file manager, no opener to hand a drop to
        #[cfg(feature = "quarry")] paths.iter().all(|p| dnd_takes(&app.doctypes, &crate::video::dnd::type_seen(p))).then_some((key, opener))
    })();
    *DND_APP_MEMO.lock() = Some((id, paths[0].clone(), paths.len(), ans.clone()));
    ans.map(|(k, o)| (id, k, o))
}

/// The session's hover moved on or off an app tile (`WIN_NONE` = off): relight on the next pass.
pub(crate) fn dnd_app_hover(tile: wm::WinId) {
    let v = if tile == wm::WIN_NONE { 0 } else { tile as u64 + 1 };
    if DND_APP.swap(v, Ordering::AcqRel) != v {
        PASS_OWED.store(true, Ordering::Release);
    }
}

// ── HIDSTALL (rmbp-ledger B485): DOCKRELEASE ─────────────────────────────────────────────────────────────────────────
//
// Flight 26: `[dock] press … app=console -> armed (launches on release)` and the release never came (a halted or
// late pointer button; boot 3's came 3 s later as a drag), so the Dock launched nothing until the power dialog's
// capture swap delivered a synthetic one. A pin press that has seen neither its release nor travel past
// `PIN_DRAG_PX` within `hidstall::DOCK_RELEASE_TIMEOUT_MS` is a click: the capture is let go and the launch is taken
// here, on the service pass (`lp_service`, the same pass that opens the hold menu). A press that has travelled stays
// a drag and waits for its release. The CAS on `PIN_IX` makes the release and the timeout take the press once.

static PIN_T0: AtomicU64 = AtomicU64::new(0);

fn pin_timeout_service(now: u64) {
    let i = PIN_IX.load(Ordering::Acquire);
    if i == u32::MAX || PIN_DRAG.load(Ordering::Relaxed) {
        return;
    }
    let t0 = PIN_T0.load(Ordering::Relaxed);
    if t0 == 0 || crate::hidstall::dock_release_wait_ms(t0, now) < crate::hidstall::DOCK_RELEASE_TIMEOUT_MS {
        return;
    }
    // HIDSTALL2 (B509): this pass runs on the `usb-pump`; the release is ROUTED by the render task. A release pushed and not
    // yet routed is IN THE LANE — late, not lost (flight 27: the render lane was busy, `comp=2816`) — so the press waits for
    // it, bounded by `DOCK_RELEASE_LANE_CAP_MS`; only a press with no release in the lane times out.
    let (pend, lane) = (crate::pal::release_edge_pending(), crate::hidstall::release_lane_ms(now));
    if pend > 0 && now.saturating_sub(t0) < crate::hidstall::DOCK_RELEASE_LANE_CAP_MS {
        if !PIN_LANE_SAID.swap(true, Ordering::AcqRel) {
            serial_println!(
                "[dock] press at ({},{}) app={} release=in-lane pend={} after_ms={} lane_ms={} -> waiting (HIDSTALL2: the release is queued in the pal ring; it launches when routed)",
                PIN_X0.load(Ordering::Relaxed), PIN_Y0.load(Ordering::Relaxed), DP_PINS[i as usize].name, pend, now.saturating_sub(t0), lane
            );
        }
        return;
    }
    if PIN_IX.compare_exchange(i, u32::MAX, Ordering::AcqRel, Ordering::Relaxed).is_err() {
        return;
    }
    crate::video::capture::cancel();
    let (x, y) = (PIN_X0.load(Ordering::Relaxed), PIN_Y0.load(Ordering::Relaxed));
    PIN_BYPASS.store(true, Ordering::Release);
    let ok = press_at(x, y);
    PIN_BYPASS.store(false, Ordering::Release);
    crate::hidstall::note_dock_timeout();
    serial_println!(
        "[dock] press at ({},{}) app={} release=timeout after_ms={} pend={} lane_ms={} -> {}",
        x, y, DP_PINS[i as usize].name, now.saturating_sub(t0), pend, lane, if ok { "launched" } else { "declined" }
    );
}

// ── DOCKGONE (rmbp-ledger B498) — the dock never leaves the glass on its own ─────────────────────────────────
//
// Flight 27: `[strip] vacate tenant=dock box=2770x130+55+1640 … -> SCENE-RESTORE` inside `tests winmemory` (the
// 10-tile dock shrinking to 9 as its two `wmtest` windows closed), and Peter: "the taskbar disappeared". The
// vacate rect was the dock's own previous geometry; what it did with it was the defect — the whole box erased
// before a paint that could decline. See `compose` and `strip::vacate_by`; the design is
// docs/dev/evidence/rmbp-1005/dockgone.md.

/// Dock paints that landed (any reason), for `tests dockgone`'s `paints=`.
static PAINTS: AtomicU64 = AtomicU64::new(0);
/// WHOLE-strip vacates with the desktop built and auto-hide OFF — the Mac's dock never does this; must stay 0.
static GONE: AtomicU64 = AtomicU64::new(0);
/// The `paint declined -> OWED` line, said once per boot.
static DECLINE_SAID: AtomicBool = AtomicBool::new(false);

/// A whole-strip vacate: printed every time (it is rare by construction), counted in [`GONE`] when it is
/// neither the user's auto-hide nor a Log Out.
fn gone_note(r: strip::Rect, reason: &str) {
    let built = {
        #[cfg(feature = "login")]
        { super::desktopbuild::built() }
        #[cfg(not(feature = "login"))]
        { true }
    };
    let defect = built && reason != "autohide" && reason != "logout";
    if defect {
        GONE.fetch_add(1, Ordering::Relaxed);
    }
    static SAID: AtomicBool = AtomicBool::new(false);
    if !defect && SAID.swap(true, Ordering::Relaxed) {
        return; // the user's own hide / a Log Out: said once; a DEFECT is said every time
    }
    serial_println!(
        "[dock] gone box={}x{}+{}+{} reason={} session={} -> {}",
        r.2, r.3, r.0, r.1, reason, if built { "open" } else { "closed" }, if defect { "DEFECT" } else { "ok" }
    );
}

/// A paint that declined: nothing was vacated, and the service pass owes the strip a composite.
fn gone_paint_declined(had_vacate: bool) {
    PASS_OWED.store(true, Ordering::Release);
    if !DECLINE_SAID.swap(true, Ordering::Relaxed) {
        serial_println!(
            "[dock] paint declined after={} -> OWED (service pass repaints; nothing vacated)",
            if had_vacate { "shrink" } else { "change" }
        );
    }
}

fn dockgone_register() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.load(Ordering::Relaxed) && !DONE.swap(true, Ordering::AcqRel) {
        crate::tests::register("dockgone", dockgone_selftest);
    }
}

/// The dock's own fixtures need one on the glass: a login build has none until a session's desktop is built.
fn no_desktop(what: &str) -> bool {
    #[cfg(feature = "login")]
    if !super::desktopbuild::built() {
        serial_println!(":: {}: -> SKIP :: reason=no-desktop (the furniture is built at login)", what);
        return true;
    }
    let _ = what;
    false
}

/// `tests dockgone` — 180 simulated seconds of the dock's service passes (one per second: the owed-pass taker
/// and `wm::service_damage`, with a forced dock pass every 20 s), then: no whole-strip vacate with the session
/// open, the strip painted (slot holds a signature and the rect the registry reports), and the ends arithmetic
/// on flight 27's own rects (the 10-tile dock 2770 at +55 shrinking to the 9-tile 2496 at +192: two 137-px ends,
/// 35620 px, neither touching the new strip).
pub fn dockgone_selftest() {
    if no_desktop("DOCKGONE") {
        return;
    }
    let n = |a: &AtomicU64| a.load(Ordering::Relaxed);
    let (g0, p0) = (n(&GONE), n(&PAINTS));
    for s in 0..180u32 {
        if PASS_OWED.swap(false, Ordering::AcqRel) || s % 20 == 0 {
            wm::composite();
            // Another core's pass may hold the gate, and this one is then owed to it. (x86: a sleeper on the Pi's QEMU never wakes.)
            #[cfg(target_arch = "x86_64")]
            crate::arch::sched::sleep_ms(20);
        }
        wm::service_damage();
    }
    let vac = n(&GONE) - g0;
    let paints = n(&PAINTS) - p0;
    let reg = crate::video::panel_info_nonblocking().and_then(|p| strip_rect(p.width, p.height));
    let present = SLOT.sig() != 0 && SLOT.packed() != 0 && (autohide() || reg.is_none_or(|(x, y, w, h)| {
        let s = SLOT.rect();
        s.0 <= x && s.1 <= y && s.0 + s.2 >= x + w && s.1 + s.3 >= y + h
    }));
    let (ends, ends_px, ends_ok) = strip::bands_check((55, 1640, 2770, 130), (192, 1640, 2496, 130));
    serial_println!(
        ":: DOCKGONE: vacates={} paints={} present={} ends={} ends_px={} -> {} ::",
        vac, paints, present as u8, ends, ends_px, if vac == 0 && present && ends == 2 && ends_px == 35620 && ends_ok { "PASS" } else { "FAIL" }
    );
}

/// HIDSTALL2 (B509): the in-lane line is said once per press (re-armed by the press).
static PIN_LANE_SAID: AtomicBool = AtomicBool::new(false);

// =================================================================================================
// DOCKSHELL (rmbp-ledger B555; parent B546 DOCKPINS) — TAIL-APPENDED: no line above moves. Flight 33, Peter: "aether
// launches from taskbar by launching shell and then launching aether from there. why?" The wire (f33-boot2.log
// 06:08:36): `tile=5/11 app=aether -> launch verb-posted`, `[dock] launch app=shell … -> LAUNCHED`, `[shelltask]
// dockpin verb=/apps/AETHER.ELF`, `BAREXEC: … DETACHED`. [`dp_launch`]'s ring-3 arm latched the VERB and posted the
// SHELL's launch, because the verb seam's only drain is the render body that owns the shell `Console`
// (`take_verb_launch`, main.rs's DOCKPIN fold) — so a shell window opened on the glass before every path pin's
// program (lumen, aether, midden, una: one arm, four pins).
//
// Now a Ring3Program pin whose verb is a PROGRAM PATH ([`dp_is_direct`]) is spawned DIRECTLY, Quarry's model
// (`quarry::live::launch`: read, check, spawn detached, name the window): the press POSTS a bit ([`dp_direct_post`],
// inside the click router — never perform); the service pass ([`dp_direct_service`], from `dockpin_service`) runs the
// launch as a one-shot `dock-launch` task on a worker core (HIDSTALL2's Trash rule: the image read is UnaFS, never on
// the hid pump's core; inline `on=pump` only with no such core). The launch ([`dp_direct_launch`]) is the shell's
// path-launch checks, in the shell's order: stat, the image cap (`user_image_cap`), APPTRUST's door
// (`fs::apptrust::launch_gate`, SHELLTRUST B527 — a foreign program posts the ask and nothing runs), the read, the
// x86-64 ELF64 pre-checks, the program's note through EXECNAME's rule (`arch::elf::app_flags` -> `midden_core::
// launch_mode`, B322 — the program decides), APPRES's sight FIRST (LUMENFAST B507), the spawn
// (`spawn_user_image_bg_argv`, `bg`'s seam, argv[0] = the path, inside `origin::with(Glass, …)` — DIALOG2's
// provenance), then the launch name (`wm::app_name_arm_launch`), so `app_name_of` == the pin's name and
// [`dp_refresh`]'s running-window join is untouched. A CONSOLE program (no windowed/resident note) cannot run without
// a console: it alone falls back to the verb seam, said `-> foreground (verb seam)`.
// Wire: `[dock] direct app=<a> path=<p> bytes=<n> note=<f> pid=<p> slot=<s> sight_ms=<n> spawn_ms=<n> on=<worker|pump>
// -> started` (or `-> refused=<why>`), then DOCK2's `[dock] launch app=<a> by=dock direct=1 first_window_ms=<n>`.
// Fixture: `tests dockpins` -> `:: DOCKPINS: pins=<n> direct=<n> landed=<n> shell_windows=<a>-><b> shell_posted=<n>
// verb_posted=<n> -> PASS|FAIL|SKIP ::`.
// =================================================================================================

/// QUARRYPRINCIPAL, review 844881e79 condition 1 (SR10298): the login generation of the last launch posted here. A press
/// posts and a later pass performs; a press never starts a program in the next person's session.
static OWED_GEN: AtomicU32 = AtomicU32::new(0);

fn owed_stamp() {
    crate::fs::pathauth::on_logout(at_logout);
    owed_drop_stale(); // what an ended login left is not carried under this one's stamp
    OWED_GEN.store(crate::fs::pathauth::session_gen(), Ordering::Release);
}

/// Drop every owed launch when the login that posted them is over.
fn owed_drop_stale() {
    if OWED_GEN.load(Ordering::Acquire) == crate::fs::pathauth::session_gen() {
        return;
    }
    let bits = DP_VERB_OWED.swap(0, Ordering::AcqRel) | DP_DIRECT_OWED.swap(0, Ordering::AcqRel);
    let line = LINE_OWED.swap(false, Ordering::AcqRel);
    let path = DP_PATH_FLAG.swap(false, Ordering::AcqRel);
    *LINE_SLOT.lock() = None;
    *DP_PATH_OWED.lock() = None;
    if bits != 0 || line || path {
        serial_println!("[dock] owed launches dropped pins={:#x} line={} path={} reason=session-ended", bits, line as u8, path as u8);
    }
}

/// `users::logout`, once the generation has moved.
fn at_logout(s: crate::fs::pathauth::Logout) -> Option<&'static pathauth_core::Notice> {
    if matches!(s, crate::fs::pathauth::Logout::Over) {
        session_ended();
    }
    None
}

fn session_ended() {
    owed_drop_stale();
    DP_WINDOW_OWED.store(0, Ordering::Release);
}

/// Path pins owed a direct launch (bit = table index); set by the press, taken by the service pass.
static DP_DIRECT_OWED: AtomicU32 = AtomicU32::new(0);
/// Path pins whose last launch was direct (read once by DOCK2's first-window line).
static DP_DIRECT_DONE: AtomicU32 = AtomicU32::new(0);
/// One `dock-launch` task in flight.
static DP_DIRECT_RUNNER: AtomicBool = AtomicBool::new(false);
/// The last direct launch's (pid, slot) per pin — the fixture's kill handle.
static DP_DIRECT_PID: [AtomicU64; DP_PINS.len()] = [const { AtomicU64::new(0) }; DP_PINS.len()];
static DP_DIRECT_SLOT: [AtomicU64; DP_PINS.len()] = [const { AtomicU64::new(0) }; DP_PINS.len()];

/// Is table app `i` a ring-3 pin whose launch line is a program path (spawned directly, no shell)? x86 only: the
/// aarch64 desktop has no direct ring-3 spawn here and keeps the verb seam.
fn dp_is_direct(i: usize) -> bool {
    cfg!(target_arch = "x86_64") && i < DP_PINS.len() && DP_PINS[i].kind == DpKind::Ring3Program && DP_PINS[i].verb.starts_with('/')
}

/// POST a direct launch of path pin `i` (click router: never perform). No shell launch is posted.
fn dp_direct_post(i: usize) -> &'static str {
    owed_stamp();
    DP_DIRECT_OWED.fetch_or(1 << i, Ordering::AcqRel);
    "direct-posted"
}

/// Pins whose last direct launch was refused (`tests dockpins` waits for no window then).
static DP_REFUSED: AtomicU32 = AtomicU32::new(0);

/// Was pin `i`'s last launch direct? Clears the mark.
fn dp_direct_take_done(i: usize) -> bool {
    DP_DIRECT_DONE.fetch_and(!(1u32 << i), Ordering::AcqRel) & (1 << i) != 0
}

/// Take the lowest owed direct pin.
fn dp_direct_take() -> Option<usize> {
    loop {
        let m = DP_DIRECT_OWED.load(Ordering::Acquire);
        if m == 0 { return None; }
        let i = m.trailing_zeros() as usize;
        if DP_DIRECT_OWED.compare_exchange(m, m & !(1 << i), Ordering::AcqRel, Ordering::Acquire).is_ok() { return Some(i); }
    }
}

/// Every owed direct launch, in table order.
fn dp_direct_drain(on: &str) {
    owed_drop_stale();
    while let Some(i) = dp_direct_take() {
        let _ = dp_path_launch(Some(i), DP_PINS[i].verb, on);
    }
    while DP_PATH_FLAG.swap(false, Ordering::AcqRel) {
        let p = DP_PATH_OWED.lock().take();
        if let Some(p) = p { let _ = dp_path_launch(None, &p, on); } // DOCKSHELL2 (B621): a launcher/menu program path, no pin
    }
}

/// The service pass's half (from [`dockpin_service`]): an owed direct launch runs on a worker core; inline only
/// when the machine has no worker apart from the pump's.
fn dp_direct_service() {
    if DP_DIRECT_OWED.load(Ordering::Acquire) == 0 && !DP_PATH_FLAG.load(Ordering::Acquire) { return; }
    #[cfg(target_arch = "x86_64")]
    {
        if let Some(cpu) = crate::arch::smp::xhci_worker_cpu(0).filter(|&c| c != crate::hidstall::pump_cpu()) {
            if !DP_DIRECT_RUNNER.swap(true, Ordering::AcqRel) {
                crate::arch::sched::spawn("dock-launch", dp_direct_runner, 0, cpu, crate::arch::sched::PRIO_NORMAL);
            }
            return;
        }
    }
    dp_direct_drain("pump");
}

#[cfg(target_arch = "x86_64")]
fn dp_direct_runner(_arg: usize) {
    dp_direct_drain("worker");
    DP_DIRECT_RUNNER.store(false, Ordering::Release); // a bit posted after the drain is taken by the next service pass
}

/// The direct launch of path pin `i` — the shell's path-launch checks and `bg`'s spawn, no console, no shell window.
/// `Ok((pid, slot))` once the program is running and named.
#[cfg(target_arch = "x86_64")]
fn dp_path_launch(pin: Option<usize>, path: &str, on: &str) -> Result<(u64, u64), &'static str> { // DOCKSHELL2 (B621): `pin` None = a launcher/menu program path (no pin bookkeeping)
    use crate::fs::vfs::NodeKind;
    let name = match pin { Some(i) => DP_PINS[i].name, None => path.rsplit('/').next().unwrap_or(path) };
    let refuse = |why: &'static str| -> Result<(u64, u64), &'static str> {
        serial_println!("[dock] direct app={} path={} on={} -> refused={}", name, path, on, why);
        if let Some(i) = pin { DP_REFUSED.fetch_or(1 << i, Ordering::AcqRel); }
        Err(why)
    };
    let mt = match crate::fs::pathauth::Actor::person() { Ok(a) => a, Err(w) => return refuse(w.word()) }; // QUARRYPRINCIPAL C5 (SR10298): as the person
    let st = match mt.stat(path) { Ok(s) => s, Err(_) => return refuse("stat") };
    if matches!(st.kind, NodeKind::Dir) { return refuse("is-a-directory"); }
    if st.size == 0 { return refuse("empty"); }
    if st.size > crate::arch::syscall::user_image_cap() as u64 { return refuse("over-image-cap"); }
    if !mt.launch_gate(path) { return refuse("apptrust"); } // SHELLTRUST (B527): a foreign program posts the ask; nothing runs
    let bytes = match mt.read(path, 0, st.size as usize) { Ok(b) => b, Err(_) => return refuse("read") };
    if bytes.len() as u64 != st.size { return refuse("short-read"); }
    if !(bytes.len() >= 20 && bytes[0..4] == [0x7F, b'E', b'L', b'F'] && bytes[4] == 2 && bytes[5] == 1 && u16::from_le_bytes([bytes[18], bytes[19]]) == 62) {
        return refuse("not-x86-64-elf64");
    }
    let flags = crate::arch::elf::app_flags(&bytes); // EXECNAME (B322): the program decides
    if midden_core::launch_mode(flags) != midden_core::LaunchMode::Detach {
        // A console program needs a console: the verb seam (the shell window runs it, as typed). None of the four pins.
        match pin { Some(i) => { DP_VERB_OWED.fetch_or(1 << i, Ordering::AcqRel); post_launch(PinnedApp::Shell); } None => { let _ = line_seam_post(path); } }
        serial_println!("[dock] direct app={} path={} note={} on={} -> foreground (verb seam)", name, path, flags, on);
        return Err("foreground");
    }
    let t_sight = crate::arch::ms();
    crate::fs::appres::sight(path); // LUMENFAST (B507): the sight first, so the name arm below finds its stamp cached
    let sight_ms = crate::arch::ms().saturating_sub(t_sight);
    crate::prof::launching(path);
    if let Some(i) = pin { DP_DIRECT_DONE.fetch_or(1 << i, Ordering::AcqRel); } // before the spawn: the child may land its window before we return
    let t_spawn = crate::arch::ms();
    match crate::origin::with(crate::origin::Origin::Glass, || dp_spawn(pin, &bytes, path)) {
        Ok((pid, slot, _entry)) => {
            let spawn_ms = crate::arch::ms().saturating_sub(t_spawn);
            wm::app_name_arm_launch(wm::owner_of_launch(slot), path);
            if let Some(i) = pin { DP_DIRECT_PID[i].store(pid, Ordering::Release); DP_DIRECT_SLOT[i].store(slot, Ordering::Release); }
            serial_println!("[dock] direct app={} path={} bytes={} note={} pid={} slot={} sight_ms={} spawn_ms={} on={} -> started", name, path, bytes.len(), flags, pid, slot, sight_ms, spawn_ms, on);
            Ok((pid, slot))
        }
        Err(e) => {
            if let Some(i) = pin { DP_DIRECT_DONE.fetch_and(!(1u32 << i), Ordering::AcqRel); }
            serial_println!("[dock] direct app={} path={} on={} -> refused=spawn ({})", name, path, on, e);
            Err("spawn")
        }
    }
}

/// aarch64: never reached ([`dp_is_direct`] is false there); the verb seam is that desktop's launch.
#[cfg(not(target_arch = "x86_64"))]
fn dp_path_launch(_pin: Option<usize>, _path: &str, _on: &str) -> Result<(u64, u64), &'static str> { #[cfg(feature = "aarch64_el0")] if let Some(i) = _pin.filter(|&i| DP_DIRECT_NEW.load(Ordering::Acquire) & (1 << i) != 0) { return dp_new_launch(i, _path, _on); } Err("no-direct-spawn") } // QUARRYLAUNCH (B754): a pin posted `new=1` (Shift-click, `New Window`) launches directly (file tail); every other aarch64 pin stays on the verb seam; LINE-NEUTRAL fold

/// Register `tests dockpins` once (from the service pass, DOCKGONE's shape).
fn dockpins_register() {
    #[cfg(target_arch = "x86_64")]
    {
        static DONE: AtomicBool = AtomicBool::new(false);
        if !DONE.swap(true, Ordering::AcqRel) {
            crate::tests::register_root("dockpins", dockpins_selftest); // r44: two of its programs are files, and one asks for a home
        }
    }
}

/// `tests dockpins` — DOCKSHELL2 (rmbp-ledger B621, R115): EVERY built table pin but the shell's own (console, quarry,
/// activity, settings, editor, and the path pins lumen/aether/midden/una/stria, each on its own knob) launched exactly
/// as its tile does (`launch_named`, the seam the press arm, login items and the launcher share), drained, its window
/// awaited (`launch_landed`, the dock's own first-window join), and a ring-3 job killed. Per pin: the launch answered a
/// DIRECT word (never `verb-posted`), posted NO shell launch and NO verb, the window landed, and the shell's window count
/// did not move (`shell_windows=<a>-><b>` on the per-pin line). A pin already running is skipped (its tile would only
/// raise). A kernel window the fixture opened is left open (`kill=kept`).
#[cfg(target_arch = "x86_64")]
fn dockpins_selftest() {
    const WAIT_MS: u64 = 10_000;
    let shell_windows = || -> usize {
        let mut rows = ModelBuf::take();
        let (n, _) = wm::dock_scan(&mut rows, (0, 0, 0, 0));
        rows[..n].iter().filter(|r| row_running(r) && dp_owner_is(1, r.owner_asid)).count()
    };
    let (mut pins, mut direct, mut landed, mut shell_posted, mut verb_posted, mut moved) = (0u32, 0u32, 0u32, 0u32, 0u32, 0u32);
    let s0 = shell_windows();
    for i in 0..DP_PINS.len() {
        if i == 1 || !dp_available(i) || DP_ALL & (1 << i) == 0 || (i == 5 && !cfg!(feature = "quarry")) || launch_landed(i) { continue; }
        pins += 1;
        let shell_was = launch_posted(PinnedApp::Shell);
        let how = launch_named(DP_PINS[i].name).unwrap_or("refused");
        let posted = !shell_was && launch_posted(PinnedApp::Shell);
        let verb = DP_VERB_OWED.load(Ordering::Acquire) & (1 << i) != 0;
        let word = matches!(how, "direct-posted" | "console-posted" | "quarry-requested" | "editor-requested");
        if word && !posted && !verb { direct += 1; }
        if posted { shell_posted += 1; let _ = take_launch(PinnedApp::Shell); }
        if verb { verb_posted += 1; DP_VERB_OWED.fetch_and(!(1 << i), Ordering::AcqRel); }
        DP_DIRECT_PID[i].store(0, Ordering::Release);
        DP_REFUSED.fetch_and(!(1 << i), Ordering::AcqRel);
        if dp_is_direct(i) { dp_direct_drain("fixture"); } // the service pass may have taken it first; either way one launch
        let t0 = crate::arch::ms();
        let mut up = false;
        while crate::arch::ms().saturating_sub(t0) < WAIT_MS {
            if launch_landed(i) { up = true; break; }
            if DP_REFUSED.load(Ordering::Acquire) & (1 << i) != 0 || how == "editor-no-home" { break; } // nothing was started: no window will come (SR10667)
            crate::arch::sched::sleep_ms(20);
        }
        if up { landed += 1; }
        let shell_now = shell_windows();
        if shell_now != s0 { moved += 1; }
        let pid = DP_DIRECT_PID[i].load(Ordering::Acquire);
        let kill = if pid != 0 { crate::arch::syscall::bg_kill(pid, DP_DIRECT_SLOT[i].load(Ordering::Acquire)) } else if dp_is_direct(i) { "no-pid" } else { "kept" };
        let _ = dp_direct_take_done(i);
        serial_println!("[dockpins] app={} how={} shell_posted={} verb_posted={} landed={} ms={} shell_windows={}->{} pid={} kill={}",
            DP_PINS[i].name, how, posted as u8, verb as u8, up as u8, crate::arch::ms().saturating_sub(t0), s0, shell_now, pid, kill);
    }
    let s1 = shell_windows();
    let v = if pins == 0 { "SKIP" } else if direct == pins && landed == pins && shell_posted == 0 && verb_posted == 0 && moved == 0 && s1 == s0 { "PASS" } else { "FAIL" };
    serial_println!(":: DOCKPINS: pins={} direct={} landed={} shell_windows={}->{} shell_posted={} verb_posted={} -> {} ::", pins, direct, landed, s0, s1, shell_posted, verb_posted, v);
}

// =================================================================================================
// DOCKSHELL2 (rmbp-ledger B621, R115) — TAIL-APPENDED. Flight 34, Peter: "opening settings from taskbar opens shell to
// open settings … shell should not be opening to open gui apps from the gui actions". The wire (f34-boot1.log
// 15:05:31Z): `tile=2/11 app=settings -> launch verb-posted`, `[dock] launch app=shell … -> LAUNCHED`, `[shelltask]
// dockpin verb=settings`, `[settings] open win=3` (owner 0xffffff07), then 15:05:41Z `[dock] launch app=settings
// first_window_ms=timeout`. The verb RAN and the window OPENED; the timeout was the dock's join: settings and activity
// are KERNEL windows (`settings::OWNER` = `activity::OWNER` = `KERNEL_OWNER_BASE + 7`), [`dp_refresh`] skips kernel
// owners, so [`dp_owner_is`] never matched the window, the pin tile stayed beside it (`settings:pin` in the census) and
// the bound fired a false "did not open a window" notice.
//
// Now: [`dp_launch`]'s arm for a word-verb pin whose verb opens a kernel window ([`dp_is_window`]) POSTS a bit
// ([`dp_window_post`], click router: never perform) and the render pass ([`dp_window_service`], from
// [`console_launch_service`], every render body on both arches) calls the ONE function the shell verb lands in —
// `settings::open` (shell.rs `settings_verb`), `activity::open` (shell.rs's `activity` arm) — so no shell window is
// posted. [`dp_window_owner`] joins the live window to its pin (first window, running dot, pin tile hidden). A line
// posted by another GUI launcher ([`post_line_launch`]: the system menu's Force Quit -> `activity`, the launcher's
// program paths) is launched directly by [`line_direct`]; only a console line (`run <path>`, Quarry's console
// program) and a console program's fallback still take the shell seam ([`line_seam_post`]).
// Wire: `[dock] press … app=settings -> launch direct-posted`, `[dock] direct app=settings window=settings by=<who>
// open_ms=<n> -> opened` (or `-> refused=<why>`), then DOCK2's `[dock] launch app=settings by=dock direct=1
// first_window_ms=<n>`; a menu line `[dock] line launch line=activity app=activity -> direct-posted`.
// =================================================================================================

/// Word-verb pins owed a kernel-window open (bit = table index); set by the press, taken by the render pass.
static DP_WINDOW_OWED: AtomicU32 = AtomicU32::new(0);
/// Consecutive `panel busy` declines of the owed open (re-posted until the bound).
static DP_WINDOW_TRIED: AtomicU32 = AtomicU32::new(0);
const DP_WINDOW_TRIES: u32 = 32;
/// A program path posted by a launcher with no pin (one owed at a time: a second post replaces the first).
static DP_PATH_OWED: crate::sync::Mutex<Option<alloc::string::String>> = crate::sync::Mutex::new(None);
static DP_PATH_FLAG: AtomicBool = AtomicBool::new(false);

/// Is table app `i` a word-verb pin whose verb opens a KERNEL window (activity, settings)?
fn dp_is_window(i: usize) -> bool {
    i < DP_PINS.len() && matches!(DP_PINS[i].verb, "activity" | "settings")
}

/// The owner of kernel-window pin `i`'s LIVE window, or 0 (atomic reads only: called under the window-table lock).
/// Settings (`KERNEL_OWNER_BASE + 7`) and Activity (`+ 8` since A11YTREE B675; they shared `+ 7` before) each answer through their own module's `is_open`.
fn dp_window_owner(i: usize) -> u64 {
    match DP_PINS.get(i).map(|s| s.verb) {
        Some("activity") if crate::video::activity::is_open() => crate::video::activity::OWNER,
        Some("settings") if crate::video::settings::is_open() => crate::video::settings::OWNER,
        _ => 0,
    }
}

/// POST the kernel-window open of pin `i` (click router: never perform). No shell launch is posted.
fn dp_window_post(i: usize) -> &'static str {
    crate::fs::pathauth::on_logout(at_logout);
    DP_WINDOW_OWED.fetch_or(1 << i, Ordering::AcqRel);
    "direct-posted"
}

/// The render pass's half (from [`console_launch_service`]): each owed kernel window opened by the function its shell
/// verb calls. A `panel busy` decline re-posts, bounded by [`DP_WINDOW_TRIES`].
fn dp_window_service(who: &str) {
    if DP_WINDOW_OWED.load(Ordering::Acquire) == 0 { return; }
    let m = DP_WINDOW_OWED.swap(0, Ordering::AcqRel);
    for i in 0..DP_PINS.len() {
        if m & (1 << i) == 0 || !dp_is_window(i) { continue; }
        DP_DIRECT_DONE.fetch_or(1 << i, Ordering::AcqRel); // before the open: DOCK2's first-window line may read it the same pass
        let t0 = crate::arch::ms();
        let r: Result<(), alloc::string::String> = match DP_PINS[i].verb {
            "activity" => crate::video::activity::open().map_err(alloc::string::String::from),
            _ => crate::video::settings::open(),
        };
        let open_ms = crate::arch::ms().saturating_sub(t0);
        match r {
            Ok(()) => {
                DP_WINDOW_TRIED.store(0, Ordering::Relaxed);
                serial_println!("[dock] direct app={} window={} by={} open_ms={} -> opened", DP_PINS[i].name, DP_PINS[i].verb, who, open_ms);
            }
            Err(e) => {
                DP_DIRECT_DONE.fetch_and(!(1u32 << i), Ordering::AcqRel);
                let tries = DP_WINDOW_TRIED.fetch_add(1, Ordering::Relaxed) + 1;
                if e == "panel busy" && tries < DP_WINDOW_TRIES { DP_WINDOW_OWED.fetch_or(1 << i, Ordering::AcqRel); continue; }
                DP_WINDOW_TRIED.store(0, Ordering::Relaxed);
                serial_println!("[dock] direct app={} window={} by={} tries={} -> refused={}", DP_PINS[i].name, DP_PINS[i].verb, who, tries, e);
            }
        }
    }
}

/// [`post_line_launch`]'s direct arm: `Some(posted)` when `line` names a GUI launch — a kernel-window verb (the system
/// menu's Force Quit posts `activity`) or, on x86, a bare program path (the launcher's `/apps/*.ELF`; a pin's own path
/// takes that pin's direct arm) — and `None` for every other line (a console line such as Quarry's `run <path>`).
fn line_direct(line: &str) -> Option<bool> {
    let l = line.trim();
    if let Some(i) = (DP_FIRST_EXTRA..DP_PINS.len()).find(|&i| dp_is_window(i) && DP_PINS[i].verb == l) {
        let how = dp_window_post(i);
        serial_println!("[dock] line launch line={} app={} -> {}", l, DP_PINS[i].name, how);
        return Some(true);
    }
    if !cfg!(target_arch = "x86_64") || !l.starts_with('/') || l.contains(char::is_whitespace) { return None; }
    let how = match (DP_FIRST_EXTRA..DP_PINS.len()).find(|&i| dp_is_direct(i) && DP_PINS[i].verb.eq_ignore_ascii_case(l)) {
        Some(i) => dp_direct_post(i),
        None => {
            owed_stamp();
            *DP_PATH_OWED.lock() = Some(alloc::string::String::from(l));
            DP_PATH_FLAG.store(true, Ordering::Release);
            "direct-posted"
        }
    };
    serial_println!("[dock] line launch line={} -> {}", l, how);
    Some(true)
}

// ── DESKTOPCRAFT (rmbp-ledger B631) — the dock's Una paint ────────────────────────────────────────────────────────
// Paint only: the layout, the tile boxes, the menu band and every router are untouched. The row composer above
// hands each row here first; the plate (the face at 72 % over the VEIL, rounded, a hairline round it), the tiles
// (rounded squares at the kit's icon radius, a 4 % ink tint under the pointer, the pressed face) and the 2 px
// running dot are `wm::desktop`'s, the app icon and the caption are this file's as before, and `dock2_overlay`
// (the separator, thumbnails, Peter's Trash stick figure) runs last exactly as it did. No magnification.

/// The tile under the pointer + 1 (`0` = none), latched by [`craft_hover`] for [`craft_row`].
static CRAFT_HOVER: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// The pointer's tile, latched; returned folded into the strip's signature so a hover change repaints it.
fn craft_hover(l: Option<&Layout>, pw: usize, ph: usize) -> u64 {
    let Some(l) = l else {
        CRAFT_HOVER.store(0, Ordering::Relaxed);
        return 0;
    };
    let (cx, cy) = crate::pal::cursor::pos(pw as i32, ph as i32);
    let (cx, cy) = (cx.max(0) as usize, cy.max(0) as usize);
    let hot = (0..l.n).find(|&t| matches!(l.tile(t), Some((tx, ty, tw, th)) if cx >= tx && cx < tx + tw && cy >= ty && cy < ty + th)).map_or(0, |t| t + 1);
    CRAFT_HOVER.store(hot, Ordering::Relaxed);
    (hot as u64) << 48
}

/// A live window's row (the pins carry sentinel ids at the top of the id space): it gets the running dot.
fn craft_running(id: wm::WinId) -> bool {
    id != wm::WIN_NONE && id < wm::WinId::MAX - 15
}

/// **Row `j` of the strip in the Una look.** `false` = not taken (the stock row paints).
fn craft_row(out: &mut [u32], l: &Layout, rows: &[wm::DockEntry], pressed: u32, j: usize) -> bool {
    if l.w == 0 || out.len() < l.w {
        return false;
    }
    wm::desktop::dock_field_row(out, l.x, l.y, l.w, l.h, j);
    let hot = CRAFT_HOVER.load(Ordering::Relaxed);
    for (t, r) in rows.iter().enumerate().take(l.n) {
        let Some((tx, ty, tw, th)) = l.tile(t) else { continue };
        let (bx, by) = (tx - l.x, ty - l.y);
        let lit = r.id == pressed || dnd_app_lit(r.id);
        wm::desktop::dock_tile_row(out, l.w, j, bx, by, tw, th, PAD(), hot == t + 1, lit, craft_running(r.id));
        if j < by || j >= by + th {
            continue;
        }
        if crate::fs::appres::dock_icon_row(out, l.w, r.id, &r.title[..r.title_len.min(r.title.len())], bx, by, tw, th, j) {
            continue;
        }
        let ty0 = by + (th - CELL_H()) / 2;
        if j < ty0 || j >= ty0 + CELL_H() {
            continue;
        }
        let ink = if r.focused { theme::text_primary() } else { theme::text_secondary() };
        let mut ob = [0u8; 8];
        let (cap, cap_len) = if l.is_overflow(t) { let k = overflow_label(l.overflow, &mut ob); (&ob[..], k) } else { (&r.title[..], r.title_len) };
        let cols = super::text::fit(&cap[..l.glyphs.min(cap_len)], false, FACE, l.glyphs * FACE.cell_w());
        super::text::draw_row(out, l.w, &cap[..cols], bx + PAD(), j - ty0, ink, false, FACE);
    }
    dock2_overlay(out, l, rows, j);
    true
}

// A11YTREE (rmbp-ledger B675, BP-bar-22) — the dock's tiles for the accessibility tree (`wm::a11y`): the SAME settled
// model `press_at` routes over (scan, pins, `settle` without reconciling) laid out by the SAME `Layout::for_glass`, so a
// reader's tile box is the box the painter drew and the router hits. Captions are the painter's (`+<k>` for the overflow
// group). TAIL-APPENDED: no line above moves.

/// The dock's tiles on a `pw` x `ph` panel as `(caption, caption length, box)`, written into `out` (cleared here). `false`
/// with nothing written under the Softy look (the taskbar's tiles are its own) or when there is no strip to lay out.
pub fn a11y_tiles(pw: usize, ph: usize, out: &mut alloc::vec::Vec<([u8; wm::MAX_TITLE], usize, (usize, usize, usize, usize))>) -> bool {
    out.clear();
    if super::look::is_softy() {
        return false;
    }
    let mut rows = ModelBuf::take();
    let (n, _) = wm::dock_scan(&mut rows, (0, 0, 0, 0)); dp_refresh(&rows, n);
    let n = pin_console(&mut rows, n); let n = pin_shell(&mut rows, n);
    let n = pin_quarry(&mut rows, n); let n = pin_pulse(&mut rows, n); settle(&mut rows, n, false);
    let Some(l) = Layout::for_glass(n, pw, ph) else { return false };
    for t in 0..l.n.min(n) {
        let Some(bx) = l.tile(t) else { break };
        let mut cap = [0u8; wm::MAX_TITLE];
        let len = if l.is_overflow(t) {
            let mut ob = [0u8; 8];
            let k = overflow_label(l.overflow, &mut ob).min(8);
            cap[..k].copy_from_slice(&ob[..k]);
            k
        } else {
            let k = rows[t].title_len.min(wm::MAX_TITLE);
            cap[..k].copy_from_slice(&rows[t].title[..k]);
            k
        };
        out.push((cap, len, bx));
    }
    true
}

// ONEINSTANCE (rmbp-ledger B734; BP-ring3-18, BP-video-23) — TAIL-APPENDED. The kernel launches a running program ONCE per
// user verb (`arch::syscall`'s one check: a second launch raises the running instance and hands it the argument); the
// dock is where the user asks for ANOTHER copy (`new=1`): Shift held on a running program's tile, or the tile menu's
// `New Window` row (after the window rows; path pins only — a program the dock launches directly). Both POST the pin's
// direct launch with its `DP_DIRECT_NEW` bit; the drain spawns through `spawn_user_image_bg_argv_new`.
// Wire: `[dock] press at (<x>,<y>) tile=<t>/<n> app=<a> shift=1 -> launch new-posted`, `[dock] menu new-window
// owner=<o> app=<a> -> new-posted`, then the kernel's `[app] launch path=<p> instance=new arg=0 new=1`.

/// Path pins whose next direct launch is `new=1` (bit = table index); set with the post, taken by the drain.
static DP_DIRECT_NEW: AtomicU32 = AtomicU32::new(0);

/// The path pin `o`'s program is (a live owner, never a pin tile's synthetic one): the pin's own cached owner, else the
/// armed program name (a second copy's owner is not the pin's cache).
fn dp_direct_of_owner(o: u64) -> Option<usize> {
    if o == 0 || (o >= DP_PIN_OWNER && o < DP_PIN_OWNER + DP_PINS.len() as u64) {
        return None;
    }
    if let Some(i) = dp_spec_of_owner(o).filter(|&i| dp_new_capable(i)) { // QUARRYLAUNCH (B754): `dp_new_capable` (file tail) — x86's `dp_is_direct`, plus aarch64's path pins
        return Some(i);
    }
    let mut b = [0u8; wm::MAX_TITLE];
    let n = wm::app_name_of(o, &mut b);
    if n == 0 {
        return None;
    }
    (0..DP_PINS.len()).find(|&i| dp_available(i) && dp_new_capable(i) && DP_PINS[i].name.as_bytes().eq_ignore_ascii_case(&b[..n]))
}

/// POST path pin `i`'s launch as `new=1`.
fn dp_new_post(i: usize) -> &'static str {
    DP_DIRECT_NEW.fetch_or(1 << i, Ordering::AcqRel);
    let _ = dp_direct_post(i);
    "new-posted"
}

/// The direct launch's spawn: `new=1` when pin `pin`'s bit is set (taken), else the ordinary launch.
#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "aarch64_el0")))] // QUARRYLAUNCH (B754): aarch64's `new=1` launch (`dp_new_launch`, file tail) spawns here too
fn dp_spawn(pin: Option<usize>, bytes: &[u8], path: &str) -> Result<(u64, u64, u64), &'static str> {
    #[cfg(any(feature = "wc", target_arch = "aarch64"))]
    if let Some(i) = pin {
        if DP_DIRECT_NEW.fetch_and(!(1u32 << i), Ordering::AcqRel) & (1 << i) != 0 {
            return crate::arch::syscall::spawn_user_image_bg_argv_new(bytes, &[path]);
        }
    }
    #[cfg(not(any(feature = "wc", target_arch = "aarch64")))]
    let _ = pin;
    crate::arch::syscall::spawn_user_image_bg_argv(bytes, &[path])
}

/// Shift held on a running program's tile: `new=1` (the press is consumed; nothing is raised).
fn shift_new_press(r: &wm::DockEntry, x: i32, y: i32, t: usize, n: usize) -> bool {
    if !cfg!(any(feature = "wc", all(target_arch = "aarch64", feature = "aarch64_el0"))) || !row_running(r) || !crate::video::keymap::shift_held() { // QUARRYLAUNCH (B754): aarch64 with the EL0 layer too
        return false;
    }
    let Some(i) = dp_direct_of_owner(r.owner_asid) else { return false };
    PRESS_OUTCOME.store(DOCK_OUT_LAUNCH_PIN, Ordering::Relaxed);
    let how = dp_new_post(i);
    serial_println!("[dock] press at ({},{}) tile={}/{} app={} shift=1 -> launch {}", x, y, t, n, DP_PINS[i].name, how);
    true
}

/// The tile menu's `New Window` row: 1 for a running path-pin program, else 0.
fn menu_new_rows(owner: u64) -> usize {
    if cfg!(any(feature = "wc", all(target_arch = "aarch64", feature = "aarch64_el0"))) && owner != TRASH_OWNER && dp_direct_of_owner(owner).is_some() { 1 } else { 0 } // QUARRYLAUNCH (B754): aarch64 with the EL0 layer too
}

/// `New Window` pressed: `new=1`.
fn menu_new_window(owner: u64) {
    match dp_direct_of_owner(owner).filter(|_| menu_new_rows(owner) == 1) {
        Some(i) => {
            let how = dp_new_post(i);
            serial_println!("[dock] menu new-window owner={:#x} app={} -> {}", owner, DP_PINS[i].name, how);
        }
        None => serial_println!("[dock] menu new-window owner={:#x} -> no-app", owner),
    }
}

// ── DNDTRASH (rmbp-ledger B753) — a Trash-tile drop routed through Quarry's journal still owes the dock its re-poll ──
// `video::dnd::deliver` trashes through `quarry::undo` (one entry, one toast per drop); this is `dnd_drop`'s tail
// without the move: the Trash tile's fullness is re-read on the next service pass and the strip owes a composite.
#[cfg(feature = "quarry")]
pub(crate) fn dnd_trashed() {
    TRASH_POLLED.store(0, Ordering::Relaxed);
    PASS_OWED.store(true, Ordering::Release);
}

// QUARRYLAUNCH (rmbp-ledger B754; BP-ring3-18) — TAIL-APPENDED, so no line above moves. `new=1` on aarch64. The aarch64
// dock launches its pins through the verb seam (`dp_is_direct` is x86's), so ONEINSTANCE's Shift-click and `New Window`
// had no launch to post there. With the EL0 layer a Ring3Program PATH pin is now new-capable (the Shift-click and the
// menu row exist), and its `new=1` post reaches [`dp_new_launch`] from the aarch64 `dp_path_launch` line: the shell's
// path-launch checks, then `dp_spawn` (which takes the `DP_DIRECT_NEW` bit and calls the arch's
// `spawn_user_image_bg_argv_new`) under the glass's origin, then the name arm. The pin's ordinary launch is unchanged.
// Wire: `[dock] direct app=<a> path=<p> bytes=<n> pid=<p> slot=<s> on=<on> new=1 -> started` (or `-> refused=<why>`),
// after the kernel's `[app] launch path=<p> instance=new arg=0 new=1`.

/// Can path pin `i` take a `new=1` launch? x86: exactly the direct pins. aarch64 with the EL0 layer: a Ring3Program pin
/// whose verb is a program path (the direct shape, launched directly only for `new=1`).
fn dp_new_capable(i: usize) -> bool {
    dp_is_direct(i) || (cfg!(all(target_arch = "aarch64", feature = "aarch64_el0")) && i < DP_PINS.len() && DP_PINS[i].kind == DpKind::Ring3Program && DP_PINS[i].verb.starts_with('/'))
}

/// aarch64's `new=1` launch of path pin `i` (see the block above). `Ok((pid, slot))` once the copy is running and named.
#[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
fn dp_new_launch(i: usize, path: &str, on: &str) -> Result<(u64, u64), &'static str> {
    use crate::fs::vfs::NodeKind;
    let name = DP_PINS[i].name;
    let refuse = |why: &'static str| -> Result<(u64, u64), &'static str> {
        DP_DIRECT_NEW.fetch_and(!(1u32 << i), Ordering::AcqRel);
        serial_println!("[dock] direct app={} path={} on={} new=1 -> refused={}", name, path, on, why);
        Err(why)
    };
    let mt = match crate::fs::pathauth::Actor::person() { Ok(a) => a, Err(w) => return refuse(w.word()) }; // QUARRYPRINCIPAL C5 (SR10298): as the person
    let st = match mt.stat(path) { Ok(s) => s, Err(_) => return refuse("stat") };
    if matches!(st.kind, NodeKind::Dir) { return refuse("is-a-directory"); }
    if st.size == 0 { return refuse("empty"); }
    if st.size > crate::arch::syscall::user_image_cap() as u64 { return refuse("over-image-cap"); }
    if !mt.launch_gate(path) { return refuse("apptrust"); }
    let bytes = match mt.read(path, 0, st.size as usize) { Ok(b) => b, Err(_) => return refuse("read") };
    if bytes.len() as u64 != st.size { return refuse("short-read"); }
    if !(bytes.len() >= 20 && bytes[0..4] == [0x7F, b'E', b'L', b'F'] && bytes[4] == 2 && bytes[5] == 1 && u16::from_le_bytes([bytes[18], bytes[19]]) == 183) {
        return refuse("not-aarch64-elf64");
    }
    if midden_core::launch_mode(midden_core::app_note_flags(&bytes).unwrap_or(0)) != midden_core::LaunchMode::Detach {
        return refuse("foreground");
    }
    match crate::origin::with(crate::origin::Origin::Glass, || dp_spawn(Some(i), &bytes, path)) {
        Ok((pid, slot, _entry)) => {
            wm::app_name_arm_launch(wm::owner_of_launch(slot), path);
            serial_println!("[dock] direct app={} path={} bytes={} pid={} slot={} on={} new=1 -> started", name, path, bytes.len(), pid, slot, on);
            Ok((pid, slot))
        }
        Err(e) => {
            serial_println!("[dock] direct app={} path={} on={} new=1 -> refused=spawn ({})", name, path, on, e);
            Err("spawn")
        }
    }
}

// ── F39MENUKEYSONE (rmbp-ledger B1123): the tile menu on THE menu key walker (`crystal::walk`) ────────────────────────

/// F39MENUKEYSONE — the open tile menu's walk (lock-free: [`compose`] reads it from the present tail).
static WALK: super::crystal::walk::Cell = super::crystal::walk::Cell::new();

/// F39MENUKEYSONE — the lit row after the pointer's row `hover` (`nrows` = none): a CROSSING writes the walk's sel, a
/// still pointer leaves the keys' sel. `nrows` = nothing lit.
fn walk_lit(hover: usize, nrows: usize) -> usize {
    WALK.cross((hover < nrows).then_some(hover)).filter(|&i| i < nrows).unwrap_or(nrows)
}

/// F39MENUKEYSONE — a key while the tile menu is open: the walk's act. `true` = consumed. Escape closes the menu (it
/// had no key at all); Return presses the lit row through [`menu_press`] at the row's centre (the fixture's own shape,
/// the pick road a click takes). Task context only (the key seam).
pub fn menu_key(ev: crate::pal::Event) -> bool {
    let crate::pal::Event::Key(c) = ev else { return false };
    if !menu_open() {
        return false;
    }
    let geo = {
        let mut rows = ModelBuf::take();
        router_model(&mut rows).and_then(|(n, l)| menu_geo(&l, &rows[..n], None))
    };
    let Some(g) = geo else { return false };
    let (mx, my, _, _) = super::crystal::sheet::body((g.mx, g.my, g.mw, g.mh));
    match WALK.update(g.rows, (g.rows, false), |w| w.key(c, |_| true)) {
        super::crystal::walk::Act::Pass => false,
        super::crystal::walk::Act::Held => true,
        super::crystal::walk::Act::Moved | super::crystal::walk::Act::Paged => {
            wm::composite(); // the lit row is in `compose`'s damage sig
            true
        }
        super::crystal::walk::Act::Dismiss => {
            menu_close();
            wm::composite();
            true
        }
        super::crystal::walk::Act::Press(i) => {
            menu_press((mx + PAD() + 1) as i32, (my + i * TILE_H() + TILE_H() / 2) as i32);
            wm::composite();
            true
        }
    }
}

// ── REMFAT (LEDGER SR10272, REMFAT-R2 F11) — a drop of a card's item on the Trash tile — TAIL-APPENDED ──────────────
// A removable card has no Trash: `fs::trash::trash` refuses the item with `NO_TRASH_REASON` and nothing moves or is
// deleted. Before this the refusal reached only the wire (`[dnd] trash path= error=`); the person saw nothing happen.

/// REMFAT F11: say that `path` (on a removable card) was not moved: one `[dock] drop path=<p> -> refused card-no-trash`
/// line, and (when `toast`) one toast. Nothing is deleted.
pub(crate) fn card_no_trash(path: &str, toast: bool) {
    serial_println!("[dock] drop path={} -> refused card-no-trash", path);
    if toast {
        let _ = crate::callout::post(b"dock", b"The card has no Trash", crate::fs::trash::card_refusal_line(path).as_bytes(), b"", 0, b""); // REMFAT C3: the line true for this card (read-only, its root, or writable)
    }
}
