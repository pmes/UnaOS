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

//! The video subsystem.
//!
//! - [`framebuffer::FrameBuffer`] — the one pixel-format-aware drawing surface; every pixel on
//!   screen goes through it.
//! - [`screen::Screen`] — a double-buffered surface with damage tracking, built on two
//!   `FrameBuffer`s (the framebuffer + a cached-RAM back buffer). The steady-state GUI renderer.
//! - [`fbcon`] — the boot/panic text console (a log sink for hardware with no serial port),
//!   drawn straight to its own `FrameBuffer` handle (it runs pre-heap, so no back buffer).
//! - [`wm`] — the window table and compositor: user surfaces composited onto the panel with
//!   kernel-drawn chrome. `screen::present_surface` is a compat shim over its window 0.
//! - [`WRITER`] — the framebuffer the GUI's `Screen` flushes to and that fbcon mirrors onto.
//!
//! `WRITER` and `fbcon` are handles to the *same* physical framebuffer; they are used at
//! different times (fbcon during boot, the GUI after a successful boot repaints over it) and
//! each is serialised by its own lock.
//!
//! PANELOWN — read that paragraph as what it is: the locks serialise WITHIN a handle and not
//! BETWEEN them, so "used at different times" is a convention, not an invariant. [`PanelOwner`] is
//! the word that says which regime holds the glass, [`panel_owner`] reads it, and every handover
//! publishes it through [`publish_panel_owner`] — announced on both sides under `witness`. It
//! PANELREFUSE — and two writers now REFUSE on it: [`panel_refuse_term`], at the file tail.

pub mod fbcon;
// FONT (GR27) — the shared anti-aliased text face: the Noto Sans Mono alpha atlas plus the
// alpha-compositing blits every chrome text path (captions, menu bar, dock, crystal menu, panel
// console) draws through. Unconditional on both arches: pure rodata + pure functions.
pub mod font;
pub mod framebuffer;
// CRISPY-PI: the Crispy theme lifted from `kits/crispy/theme.json` (@ us-crispy 08b42ede) into a
// (theme is declared below with its CRISPY-PI authorship note — a duplicate declaration here was
// the MERGE-SWEEP defect: both branches added `pub mod theme;` independently and git auto-merged
// them into two declarations WITHOUT raising a conflict. One survives, with the fuller provenance.)
pub mod screen;
// WC-A: the window table + compositor. Owns which pixels of which surface reach the panel; the
// aarch64 window syscalls (WC-B) are thin fail-closed wrappers over its API.
pub mod wm;
// CURSOR-1: the system cursor sprite, drawn into the FRONT framebuffer as the last painter of a
// pass (save-under, not a recomposite) so it sits on top of both the console and every window.
// Pointer position + auto-hide state stay in `pal::cursor`; this module only paints.
pub mod cursor;
// VWIT: headless regression witness for the damage-tracked `Screen` present path (arch-neutral;
// runs only when the `tste` self-test is invoked). See `docs/dev/OS/08_VIDEO/engine.md` §7.
pub mod witness;
// WC-F: the scan-out ground-truth probe — the live FrameBuffer checked against the firmware's own
// geometry, plus a twin-pattern render (compositor addressing vs firmware-pitch addressing) that
// discriminates a blit-path defect from a scan-out one. `witness`-gated AND aarch64-only, so the
// flashable Pi media and every x86 artifact are byte-identical with it absent.
#[cfg(all(target_arch = "aarch64", feature = "witness", feature = "baremetal"))]
pub mod wcf;
// WC-G: the window PRESENT path instrumented while it runs — four checksums of one surface around
// one blit, a scan-out read-back, and the blit's duration, which together separate a source race
// from a coherency fault from a blit-path defect from an unbuffered-copy timing defect. Also carries
// WC-H's `[wc-h]` staged-composite lines and WC-K/WC-L's `[wc-k]` erase lines. `witness`-gated and
// nothing else — unlike `wcf`, which stays aarch64-only because it talks to the VideoCore mailbox —
// so every artifact stays byte-identical with the knob off, on both arches.
#[cfg(feature = "witness")]
pub mod wcg;
// VPERF instrumentation (counters, fbmem readout, PCI display probe, scripted scroll scenario).
// x86-only AND knob-gated: with the feature off — or on aarch64 regardless — nothing here
// compiles, so those artifacts stay byte-identical.
#[cfg(all(target_arch = "x86_64", feature = "videobench"))]
pub mod vperf;
// WC-X86: the compositor's ACTIVATION on the x86 panel path — the seam at the end of the Kepler
// takeover, the CONSOLE WINDOW (fbcon's glyphs routed into a compositor window), and the deferred
// launch of the DESKTOP APP — the ring-3 `STAT.ELF` that replaced the kernel-drawn demo window in
// the kernel-apps eviction. Changes nothing in `wm`
// or `cursor` (both are already arch-neutral); it only gives them a window to composite. x86-only
// AND knob-gated (`UNAOS_WC=1`): aarch64 stays BYTE-IDENTICAL (no aarch64 file is touched), and a
// knob-off x86 build carries no feature code and no behaviour change — but it is NOT byte-identical
// since the kernel-apps eviction, differing by relocated rodata immediates in
// `arch/x86_64/syscall.rs` plus symbol-string-table length. Measured, not assumed; see the `wc` knob
// comment in `arroyo` for the hashes and the byte counts.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub mod desktop_uefi;
// WCPAR — the compositor's band-worker pool (x86 + wc); see the module head.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub mod wcpar;
// DOCK: the bottom strip — one tile per live window, INCLUDING the ones that are not on the panel,
// and a press that raises and un-hides the window it names. Peter's ruling, white board Q10
// (2026-08-09): "mac has had the dock forever so we should have a doc and all macos like
// experience". A window switcher, not an app launcher — there is no app grid here and no second
// launch path.
//
// PI-DESK — the gate is no longer `desktop_uefi`'s alone. It is **the x86 panel path (`UNAOS_WC=1`) OR the Pi
// panel path (`UNAOS_PIDESK=1`)**, and the two halves are independent: a knob-off aarch64 build
// compiles nothing here and its `kernel8.img` stays BYTE-IDENTICAL, and x86 keeps exactly the `wc`
// term it always had. Nothing in this module became arch-neutral by being compiled on a second arch
// — it already was, bar one reach into `arch::x86_64::syscall` for focus, which is seamed at its own
// call site the way `wm` seams `desktop_uefi`. The same gate is on `strip`, `menubar` and `crystal` below.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod dock;
// STRIPFACTOR: the furniture-strip PRIMITIVE — edge-anchored geometry with floors, the staged
// row-run painter, the vacated-pixel erase, the damage slot, the cost ledger, and the TENANT
// REGISTRY `wm::erase_clip` walks for occlusion citizenship. Peter's direction 2026-08-11: UnaOS is
// a spatial game-engine OS and the desktop is one shell on it — "we will not always have a menu
// bar" — so the kernel's contribution is the mechanism, not any particular strip. `dock` is tenant
// #1 and `menubar` is tenant #2. Same gate as `dock` (PI-DESK: x86+`wc` OR aarch64+`desktop_firmware`).
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod strip;
// MENUBAR: the top strip — tenant #2 of `strip`, and DEFAULT OFF. Inert chrome plus the focused
// window's caption and a UTC clock; a press falls through, because opening menus belongs to the
// renderer-agnostic menu PROTOCOL whose design ledger is at the foot of that file. Deleting it costs
// one registry entry, one line of `strip::compose_all`, and this declaration. Same gate as `dock`
// (PI-DESK: x86+`wc` OR aarch64+`desktop_firmware`) — and DEFAULT OFF stays default off on the Pi too: Peter's
// "we will not always have a menu bar" is a runtime statement, and compiling the tenant does not
// enable it.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod menubar;
// CRYSTAL: the SHARD menu — UnaOS's first LIVE menu, hung off the brand crystal in the menu bar. A
// kernel-owned SYSTEM menu (About This Shard · Sleep · Restart · Shut Down), not the renderer-agnostic
// app menu PROTOCOL (whose design ledger lives at the foot of `menubar.rs`). The dropdown is a
// transient surface composited through `strip::paint` at the tail beside the dock and bar; the click
// arm lives in `arch/x86_64/syscall.rs::wc_click_route_at` — and, since PI-DESK, in
// `arch/aarch64/syscall.rs::wc_click_route`, both through the ONE shared router
// [`strip::press_route`] rather than two copies of the ordering rule. Same gate as
// `dock`/`strip`/`menubar` (x86+`wc` OR aarch64+`desktop_firmware`). WINMENU (R21) rides the same gate but is declared at the FOOT of this file, not here beside its three siblings: see the closing block — the reason is `panic::Location`, and it is the one place in this patch where the tree's grouping loses to the tree's byte-identity discipline.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod crystal;
// CRISPY-PI theme const table — carried verbatim from hw-pi4 (single-author law: edits flow
// through the pi4 seat from the taste-gate). Declared for INSTGUI's use; full chrome wiring
// (wm/fbcon reading these instead of their own constants) remains the later lockstep arc.
pub mod theme; pub mod keymap; pub mod clipboard; pub mod termsel; pub mod shortcuts; // TERMSEL — the terminal's SELECTION over the editable shell line (`LineSel`, the one `[termsel]` witness site, and the fixture), declared beside `clipboard` because `clipboard::terminal_action` is its consumer; unconditional for the reason `clipboard` is (the console, compiled on every image, holds a `LineSel`). ⚠ FOLDED onto this line, CODE FIRST (A10FIX). // APPCLIP (R61) — the CLIPBOARD and the delivery of the edit actions keymap.rs resolves, declared beside the two modules it sits between: `keymap.rs` says what a chord MEANS, `theme.rs` holds the rows, and this holds the one buffer those meanings move text through plus `terminal_action`, the shell line editor's consumer. Unconditional, for the reason `keymap` is: both HID decoders and both arches' `pack_input` call into it from unconditional code, so a knob-gated clipboard would be a compile error on the default image. ⚠ FOLDED onto the `theme`/`keymap` line and given none of its own — this module root is lexed into every image and a line added here moves every `panic::Location` below it (LEDGER P7); CODE FIRST, then the prose (A10FIX). // KEYMAP (R60) — the desktop's key BINDINGS, declared beside the theme that OWNS them, because that is the relationship: a chord is a property of the theme exactly as a colour is. `keymap.rs` holds the mechanism (the `Action` enum, `Binding`, `Table`, and the ONE resolver both HID decoders ask instead of testing chords as literals); `theme.rs` holds the rows. Unconditional, for the reason `theme` is: the decoders that call the resolver are unconditional code, so a knob-gated resolver would be a compile error on the default image. ⚠ FOLDED onto the `theme` line and given none of its own — this module root is lexed into every image and a line added here moves every `panic::Location` below it (LEDGER P7); LAWS' "a cfg'd-out `pub mod` declaration is the exception" does not apply, this declaration is not cfg'd.
// PAPER — the Crispy kit's `content_surface.Paper` material, the multi-octave noise generator
// `theme.rs` and engine.md §9 deliberately left unlifted, ported to integer Q16 (the kernel has no
// float and no libm). A CONTENT surface only — Peter's white-board ruling is that the paper is NOT
// the desktop background. Arch-neutral and unconditional: one 88 KiB `.bss` tile generated once on
// first use, blitted thereafter.
pub mod paper;
// CERAMIC — brushed anodised aluminium for the window CHROME, the counterpart to paper's content
// surface (Peter's directive 2026-08-09: "texture to the window borders scrollbars buttons etc and
// have paper for text surfaces"). DERIVED, not lifted — the kit carries no ceramic block, and the
// module header says so rather than dressing the parameters up as a citation. A per-ROW material
// (the brush runs along x), so it is 512 bytes of `.bss` and costs no per-pixel work at all: it
// reuses paper's Q16 primitives and modulates the existing theme roles, never replaces them.
pub mod ceramic;
// KNURL — the diamond crosshatch milled into the three title-bar control discs (Peter's ruling
// 2026-08-09: "same color as mac but knurled if possible to add more texture"). DERIVED, not
// lifted, on ceramic's terms. Two line families at exactly +/-45 degrees — the level sets of
// `x + y` and `x - y`, so the angles are integer expressions and cost no rotation arithmetic —
// summed through paper's shared Q16 sine. Periodic rather than noisy, because a knurl is MILLED:
// the tile is the field's fundamental domain, 64 bytes of `.bss`, one cache line.
pub mod knurl;
// INSTGUI — the first graphical installer: a kernel-owned, CRISPY-themed window over the
// installer engine (choose disk → erase warning → engine run → verdict). x86-only, and gated
// on BOTH `wc` (it is a compositor client) and `instgui` (`UNAOS_INSTGUI=1`).
#[cfg(all(target_arch = "x86_64", feature = "wc", feature = "instgui"))]
pub mod instgui;

// PRTSCR — the screen capture. `png` is the pure, kernel-dependency-free stored-deflate encoder (so
// it is testable as a function on the host); `prtscr` is the panel read, the free-name search, the
// FAT write, and the Print Screen key's deferred-work flag. Both are arch-neutral and ungated: the
// capture and the `screenshot` verb work wherever there is a panel and a writable FAT volume, with
// or without the compositor. Only the KEY hook is x86 today — see `prtscr`'s module note.
pub mod png;
pub mod prtscr;

pub use framebuffer::FrameBuffer;
pub use screen::Screen;

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, Ordering};
use crate::sync::Mutex;
use unaos_boot_info::FrameBufferInfo;

/// The primary display surface. The GUI renderer (`pal::TargetPal` → `console`) draws here.
/// Initialised once in `kernel_main` from `BootInfo` (UEFI GOP, or the Pi mailbox framebuffer).
pub static WRITER: HeldMutex<FrameBuffer> = HeldMutex::new(FrameBuffer::new()); // MENULOCK (rmbp-ledger B200) — WAS a bare `Mutex<FrameBuffer>`; now the same spin lock carrying WHO holds it (the `#[track_caller]` site, the core, since when, masked or open), so a refused paint can NAME its holder. Same `lock`/`try_lock` surface, same guard semantics; see [`HeldMutex`] at the file tail. ⚠ SAME-LINE fold, line-neutral (B94).

// ── PANELOWN — who owns the panel, as a word rather than as a sentence ───────────────────────────
//
// The module header above states the panel-ownership discipline as PROSE: `WRITER` and `fbcon` are
// two handles onto one physical framebuffer, "used at different times", "each serialised by its own
// lock". Both halves of that are true and neither is an invariant. The locks give mutual exclusion
// WITHIN a handle and none BETWEEN them; the only thing keeping two writers off the glass is the
// temporal convention, which nothing enforces and — until this word existed — nothing witnessed.
//
// A survey of the Orin panel path found 16 distinct panel writers across 14 transitions where the
// writer changes. Exactly ONE of the 14 announced itself in both directions; the rest announced the
// ARRIVING writer only (the departing one fell silent silently) or said nothing at all. So a serial
// capture of a boot that painted over itself could not be read for WHO painted over WHOM.
//
// This is that word, and nothing more. **It PUBLISHES; it does not REFUSE.** No writer consults it
// before painting, no path declines, defers or asserts on it, and no pixel moves because of it. A
// refusal is a change to x86 paint order and belongs to a design that gets reviewed before it is
// written; what is here is the statement of record that such a design would need, plus the read
// point ([`panel_owner`]) it would consult.
//
// THREE PROPERTIES, EACH LOAD-BEARING:
//
//  1. **The STORE is unconditional; only the EMIT is gated.** [`publish_panel_owner`] carries no
//     `cfg` at all — every build, both arches, knob on or off, stores the word. Only the
//     `serial_println!` sits behind `feature = "witness"`. An arch- or feature-gated STORE would
//     make the default image structurally different from the witness image at exactly this site,
//     which is a fresh unpaired arch gate in a directory that already carries ~224 x86-only gates
//     against 63 aarch64-only. An atomic RMW costs a handful of cycles; pay it everywhere and keep
//     the two images the same shape.
//
//  2. **ATOMIC ONLY — never published under a panel lock.** See the LOCKFIX block immediately
//     below. Panel handovers can and do fire ON the input path (a click that raises a window, a
//     console takeover racing a repaint), and that band runs preemptible on the core that also
//     carries the IRQ-context printer: a *blocking* panel acquire there can be preempted while
//     holding, and the next MASKED acquirer on that core spins forever. That is the boot-8 wedge.
//     So this word is a bare `AtomicU8` and every publish site sits OUTSIDE both `WRITER` and
//     `FBCON`. Nothing here takes a lock, and nothing here extends an existing hold.
//
//  3. **`Unknown` is a real state, not a default.** A boot that never reaches a publish site must
//     be distinguishable from one that published a real owner. Absence and a default looking alike
//     is the exact ambiguity this word exists to remove, so the initial value names itself as
//     never-published and NO SITE EVER STORES IT BACK.
//
// AND THE WORD EARNED ITS KEEP BEFORE THE COMMIT THAT ADDED IT WAS FINISHED. A sixth state,
// `Firmware`, was written first — `init_panel` was assumed to be the kernel taking the firmware's
// surface ahead of any console. The first armed boot's wire refuted it: `fbcon::init` claims the
// panel from `main.rs:120` and `init_panel` does not run until `main.rs:1335`, so the "firmware"
// claim was landing on a console that had owned the glass for an entire boot log — and it corrupted
// the departing side of `fbcon::detach`, the one transition the module header's prose is about.
// The state was deleted and that site is now an OVER-PAINT note instead ([`note_panel_overpaint`]).
// The full refutation is recorded at the site, in `init_panel`, where the next person to reach for
// a `Firmware` state will read it before writing one.

/// PANELOWN — the panel's owner of record: which of the tree's panel writers is entitled to the
/// glass right now.
///
/// Deliberately COARSER than the writer census: these are the ownership REGIMES a capture needs to
/// tell apart, not the 16 functions that paint. Two writers inside one regime (fbcon's `draw_fb`
/// and its scroll memmove, say) are serialised by that regime's own lock and were never the
/// problem; the problem is a writer from regime A landing pixels while regime B believes it holds
/// the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PanelOwner {
    /// Never published on this boot. This is the state's ONLY meaning: no publish site has run.
    /// It is not a stand-in for "the firmware's panel", it is not a default answer, and nothing
    /// ever stores it back — reading `owner-unknown` at a paint means the publish site for that
    /// path is MISSING, full stop.
    ///
    /// ⚠ DO NOT GIVE THIS A PUBLISHER, and do not fold it into whichever owner happens to be first
    /// on the board you are looking at. The moment something stores `Unknown`, "the instrument
    /// never ran" and "the instrument ran and reported its default" print the same word, and an
    /// instrument that cannot distinguish its own absence from its own answer is the exact failure
    /// this arc exists to remove. It is the same failure an unconditional entry print in
    /// `tegra_desk_furn` caught, where a MEASURED conviction that the furniture faulted at the
    /// terminus turned out to be the function never having been called at all. The state costs one
    /// byte and one match arm; the ambiguity costs a wrong conviction in a ladder document.
    Unknown = 0,
    /// The boot/panic text console owns panel rows directly, drawing through its own `FrameBuffer`
    /// handle. The GUI is not up (or has been torn back down by a panic).
    ///
    /// THE FIRST OWNER OF EVERY BOOT, measured rather than assumed — see the note on the absent
    /// `Firmware` state under [`init_panel`].
    Fbcon = 1,
    /// The GUI's `Screen` / the compositor owns the panel; fbcon has detached and mirrors nothing.
    Gui = 2,
    /// The compositor owns the panel AND the console is live but INDIRECT: its glyphs are routed
    /// into a window surface (`CONSOLE_WIN`), so the console is no longer a panel writer at all.
    /// Distinct from [`PanelOwner::Gui`], where the console is simply silent.
    ConsoleWindow = 3,
    /// The panic path has RECLAIMED the panel: the compositor is out of the loop by law, the route
    /// is torn down, and fbcon paints the backdrop straight to the glass.
    Panic = 4,
}

impl PanelOwner {
    /// The wire name. Every token is deliberately LONGER THAN 8 BYTES: a shorter mark can be
    /// LLVM-immediate-encoded — present in the code, reachable at run time, and ABSENT from
    /// `.rodata` — which makes it invisible to an artifact grep while appearing to work.
    pub const fn name(self) -> &'static str {
        match self {
            PanelOwner::Unknown => "owner-unknown",
            PanelOwner::Fbcon => "owner-fbcon-panel",
            PanelOwner::Gui => "owner-gui-screen",
            PanelOwner::ConsoleWindow => "owner-console-window",
            PanelOwner::Panic => "owner-panic-screen",
        }
    }

    /// Total on the stored byte: an unrecognised word reads back as [`PanelOwner::Unknown`] rather
    /// than trapping. The word is instrumentation; it may never be the thing that kills a boot.
    const fn from_u8(v: u8) -> Self {
        match v {
            1 => PanelOwner::Fbcon,
            2 => PanelOwner::Gui,
            3 => PanelOwner::ConsoleWindow,
            4 => PanelOwner::Panic,
            _ => PanelOwner::Unknown,
        }
    }
}

/// PANELOWN — the owner word itself. Initialised to [`PanelOwner::Unknown`], which no publish site
/// ever stores back, so reading it means "no handover has been announced on this boot".
static PANEL_OWNER: AtomicU8 = AtomicU8::new(PanelOwner::Unknown as u8);

/// PANELOWN — read the panel's owner of record.
///
/// `Acquire`, paired with the `AcqRel` swap in [`publish_panel_owner`]: a reader that sees an owner
/// also sees the writes the publishing side made before announcing it. Free of every lock in the
/// video subsystem, so it is callable from a masked context, from an ISR, and from the input path.
///
/// The counterpart to fbcon's `GUI_ACTIVE`, which is a private `AtomicBool` with no public getter
/// anywhere in the tree — the closest thing to an owner bit before this, and unreadable from
/// outside the file that declares it.
pub fn panel_owner() -> PanelOwner {
    PanelOwner::from_u8(PANEL_OWNER.load(Ordering::Acquire))
}

/// PANELOWN — publish a handover, and (with `witness`) state BOTH of its sides on the wire.
///
/// `swap`, not `store`, and the reason is the emit's contract rather than taste: a bare store
/// cannot name the DEPARTING owner, and a `load`-then-`store` pair can be interleaved by a second
/// publisher into a line that names a side that never held the panel. One `AcqRel` RMW gets the
/// previous owner and the release publication in a single lock-free instruction (`xchg` on x86,
/// `swpalb` / an LL-SC pair on aarch64). It is not a lock, it cannot block, and it is bounded — so
/// it is legal everywhere the LOCKFIX rule below forbids a panel acquire.
///
/// The emit fires only on an ACTUAL change of owner. Re-publishing the sitting owner (a second
/// `fbcon::init`, say) is a no-op on the wire: "one line per transition" means transitions.
///
/// CALLER'S OBLIGATION, and it is the whole hazard: **call this with no panel lock held.** Not
/// `WRITER`, not `FBCON`. The store itself could not care, but the emit is a `serial_println!` and
/// fbcon's `_print` mirror reaches `FBCON.try_lock()` — so a publish made from inside the `FBCON`
/// critical section would put a witness build's serial line through a lock its own caller holds.
/// Every site in this arc publishes after the relevant `without_interrupts`/lock scope has closed.
pub(crate) fn publish_panel_owner(next: PanelOwner, site: &'static str) {
    // UNCONDITIONAL. No `cfg` on this line, on either arch, in either polarity of the knob.
    let prev = PANEL_OWNER.swap(next as u8, Ordering::AcqRel);
    #[cfg(feature = "witness")]
    if prev != next as u8 {
        crate::bootlog_println!(
            "[panel-owner] panel-ownership-handover from={} to={} site={}",
            PanelOwner::from_u8(prev).name(),
            next.name(),
            site
        );
    }
    #[cfg(not(feature = "witness"))]
    let _ = (prev, site);
}

/// PANELOWN — **a whole-panel paint by something that is not the owner.** Not a handover: it stores
/// nothing and changes nothing, it only names who was holding the glass when the paint landed.
///
/// Deliberately a SEPARATE line kind from `panel-ownership-handover`, because the two say opposite
/// things — a handover is the discipline working, an over-paint is the discipline being ignored —
/// and folding them into one tag would make a capture read as if the panel had changed hands when
/// it did not. The reader wants to count these, not skim past them.
#[cfg(feature = "witness")]
pub(crate) fn note_panel_overpaint(site: &'static str) {
    crate::bootlog_println!(
        "[panel-owner] panel-repaint-over-owner owner={} site={} (whole-surface fill; the owner word is NOT changed)",
        panel_owner().name(),
        site
    );
}

// ── LOCKFIX — the two ways to take [`WRITER`] without becoming the boot-8 wedge ─────────────────
//
// INWEDGE stated the rule and fixed one pair of call sites; this states it once, in the module that
// owns the lock, and gives every path that must obey it a single implementation.
//
// THE RULE: **a raw panel lock may not be held across a dispatch, and may not be blocked on from a
// context that cannot be preempted.** Two disjoint populations violate it, and they need different
// answers:
//
//  1. **The input path** (`quarry::live::wheel_route`, `syscall::click_pointer_pos`, the router's
//     `pal_*_hint` geometry reads). These run on the preemptible `usb-pump`/`input` band, on the one
//     core that also carries the kernel's IRQ-context printer. A *blocking* acquire here can be
//     preempted while holding, and the next masked acquirer on that core then spins forever — the
//     boot-8 capture. [`panel_info_nonblocking`] is their only door: masked (so the hold cannot span
//     a dispatch), non-blocking (so they can never be the spinner), and COUNTED, because a refusal
//     is the wedge window entered and survived and is the `[inwedge]` witness's whole subject.
//
//  2. **The paint path** (`cursor`'s locked helpers). These legitimately want the panel and, when
//     interrupts are ENABLED, may legitimately wait for it — a preemptible waiter costs nothing the
//     holder cannot repay. What they may not do is wait while MASKED, which is exactly the policy
//     `cursor::claim_bounded` already applies to the SPRITE lock. [`panel_snapshot`] extends that
//     same intent to `WRITER`: block when unmasked, `try_lock` when masked, and let the caller take
//     its documented `owe_repaint` degradation on a refusal.
//
// Neither helper is arch-gated: both populations exist on x86 too (the compositor's masked present
// chains reach `cursor`'s locked helpers there), and the rule is not a property of the hardware.

/// LOCKFIX/INWEDGE — panel reads the input path completed. The denominator, so a refusal rate is
/// readable rather than an unanchored count.
static PANEL_READ: AtomicU32 = AtomicU32::new(0);

/// LOCKFIX/INWEDGE — panel reads the input path refused rather than block on. Nonzero means the
/// window that killed boot 8 was entered on this boot; the machine kept running instead of wedging.
static PANEL_REFUSED: AtomicU32 = AtomicU32::new(0);

/// LOCKFIX/INWEDGE — `(read, refused)` for the input path's panel reads.
pub fn panel_census() -> (u32, u32) {
    (PANEL_READ.load(Ordering::Relaxed), PANEL_REFUSED.load(Ordering::Relaxed))
}

/// LOCKFIX/INWEDGE — the ONE panel acquisition the input path makes: masked, non-blocking, counted.
///
/// `None` when the lock is held elsewhere at that instant (or the framebuffer is unset). Every
/// caller degrades rather than waits: the router's hints clamp to 0, `wheel_route` DECLINES the
/// event (it does not consume what it could not place), `click_pointer_pos` takes the same clamp an
/// unset framebuffer has always given it.
pub fn panel_info_nonblocking() -> Option<FrameBufferInfo> {
    crate::arch::without_interrupts(|| match WRITER.try_lock() {
        Some(fb) => {
            PANEL_READ.fetch_add(1, Ordering::Relaxed);
            Some(fb.info())
        }
        None => {
            PANEL_REFUSED.fetch_add(1, Ordering::Relaxed);
            None
        }
    })
}

/// SETTINGS-PANELBUSY (rmbp-ledger B1105) — the LAST GOOD panel geometry this door returned, packed
/// `w << 32 | h`, 0 for "never read". Lock-free; written only by [`panel_wh_held`] on a nonzero read.
static PANEL_HELD_WH: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// SETTINGS-PANELBUSY (B1105) — the panel's `(w, h)` through [`panel_info_nonblocking`], holding the
/// last good read across a refusal (B134's PTRLAG rule: only a nonzero read is held, so one bad read
/// cannot poison the cell). `(0, 0)` only when no read has ever succeeded. A painter that captions the
/// panel reads this, so a refused try_lock between two paints never rewrites the caption (flight 39:
/// Settings' Resolution and Panel lines flickering to "panel busy").
/// PANEL-HELD-ONE (rmbp-ledger B1110) — the ONE held panel read: the third field is `refused`, true when
/// THIS call's try_lock was refused and the answer is the hold (a degenerate read also answers the hold,
/// with `refused` false). Its readers (DOOR-DOC, rmbp-ledger B1126): `video/settings.rs::display_modes`, `main.rs::ptrlag_panel_wh`
/// (which charges `refused` to its `panel_busy=` count), and both arches' `click_pointer_pos` (`arch/aarch64/syscall.rs`, and
/// `arch/x86_64/syscall.rs` since CLICK-X86-HELD B1117, whose `lockfix_b1_selftest` also reads it); `PTRI_PANEL_WH` and `GEOM` are retired.
pub fn panel_wh_held() -> (u32, u32, bool) {
    let read = panel_info_nonblocking();
    let refused = read.is_none();
    match read {
        Some(i) if i.width != 0 && i.height != 0 => {
            let (w, h) = (i.width as u32, i.height as u32);
            PANEL_HELD_WH.store(((w as u64) << 32) | h as u64, Ordering::Relaxed);
            (w, h, false)
        }
        _ => {
            let v = PANEL_HELD_WH.load(Ordering::Relaxed);
            ((v >> 32) as u32, (v & 0xFFFF_FFFF) as u32, refused)
        }
    }
}

/// LOCKFIX — a copy of the panel handle for a painter, with the WEDGE-8 rule applied to `WRITER`.
///
/// Blocking when interrupts are enabled (the caller is preemptible, so the holder can run), a bare
/// `try_lock` when they are MASKED — where a wait can neither be preempted nor take a timer tick,
/// and is therefore the F4 death outright. `None` is only ever the masked-and-contended case; the
/// `cursor` callers answer it with `owe_repaint`, which re-establishes the whole sprite from the
/// finished front at the next composite tail.
///
/// Not counted in [`panel_census`]: that census measures the INPUT path's refusals, which is what
/// the `[inwedge]` witness reports on. Paint-path refusals are already counted by `[wedge9]`
/// (`owe_repaint` is their sink), and mixing the two would make both unreadable.
///
/// PANELOWN/PANELREFUSE — **the READ point, and the refusal deliberately does NOT live here.** Every
/// compositor and cursor writer that reaches the panel comes through here, which is why PANELOWN
/// named this as the one place an ownership CHECK would ever need to live. PANELREFUSE reviewed that
/// and chose against it: this door cannot tell a READ from a WRITE, so a refusal on this line would
/// also refuse `prtscr::capture` — making the one screen an operator most wants a PNG of, the panic,
/// the one screen that cannot be captured. The refusal sits at [`panel_refuse_term`]'s two callers.
/// THIS FUNCTION consults [`PanelOwner`] nowhere; its body is byte-for-byte the pre-PANELOWN body.
#[track_caller] pub(crate) fn panel_snapshot() -> Option<FrameBuffer> { // MENULOCK (B200) — `#[track_caller]` so a paint that takes the panel through this door is recorded as ITS OWN site, not this line. ⚠ SAME-LINE fold.
    if crate::arch::irqs_masked() {
        WRITER.try_lock().map(|fb| *fb)
    } else {
        Some(*WRITER.lock())
    }
}

/// The panel background the GUI paints over — Can-Am dark grey, `#1E1E1E`.
pub const PANEL_BG: u32 = crate::video::theme::PANEL_BG;

/// Paint the panel background once at boot, and witness the framebuffer geometry the bootloader
/// handed us.
///
/// Called from `kernel_main` immediately after [`WRITER`] is attached, on both arches. The serial
/// lines are the FB-geometry witness a metal capture reads before any GUI exists — they are the
/// first independent statement of what the firmware actually gave us (size, stride, pixel format),
/// so a wrong-geometry boot is nameable from the log alone. The paint goes through a plain
/// [`FrameBuffer`] handle rather than `WRITER` so format and bounds are handled in exactly one
/// place and no lock is held across the fill.
pub fn init_panel(base: usize, len: usize, info: FrameBufferInfo) {
    crate::bootlog_println!(":: FB Init ::");
    crate::bootlog_println!(":: FB Size: {}x{} (stride {}) ::", info.width, info.height, info.stride);
    crate::bootlog_println!(":: FB Format: {:?} ::", info.pixel_format);

    let mut surface = FrameBuffer::new();
    surface.init(base, len, info);
    surface.fill_screen(PANEL_BG);

    crate::bootlog_println!(":: Framebuffer painted #1E1E1E ::");

    // PANELOWN — THIS SITE IS AN OVER-PAINT, NOT A HANDOVER, AND THE FIRST THING THE OWNER WORD
    // MEASURED WAS THAT THE OPPOSITE ASSUMPTION IS FALSE.
    //
    // The word was first written here as a `Firmware` claim, on the reading that `init_panel` is
    // where the kernel takes the firmware's surface before any console or GUI exists. The aarch64
    // QEMU wire refuted it on the first armed boot:
    //
    //     [panel-owner] ... from=owner-unknown      to=owner-fbcon-panel site=fbcon::init
    //     [panel-owner] ... from=owner-fbcon-panel  to=owner-firmware    site=video::init_panel
    //     [panel-owner] ... from=owner-firmware     to=owner-gui-screen  site=fbcon::detach
    //
    // `fbcon::init` runs from `main.rs:120` and this function from `main.rs:1335` — 1215 lines and
    // an entire boot log later. So there is no firmware-owned epoch to claim: by the time the fill
    // above runs, fbcon has owned the glass since before the heap existed, and the fill overwrites
    // every pixel of the boot log it has been printing. Worse for the record, publishing `Firmware`
    // here made the handover that MATTERS — `fbcon::detach`, the one the module header's prose is
    // actually about — report its departing side as `owner-firmware` when the writer that departed
    // was fbcon. An instrument that corrupts the one transition it exists to describe is worse than
    // no instrument, so the claim was deleted and the `Firmware` state with it.
    //
    // What is left is the truth: a whole-surface fill landing on a panel somebody else owns. It
    // publishes NOTHING (the owner word is untouched — fbcon still owns the panel after this line,
    // and keeps printing to it) and it changes no pixel that was not already being changed. It just
    // says whose pixels those were. If a board ever does seed the panel before the console, this
    // same line reports `owner-unknown` and says so — no state has to be invented for that case.
    //
    // Not reached on the Orin at all: the tegra path seeds its panel from `display_tegra` and never
    // calls `init_panel` (that file's own note at its line 313 says so, and the whole function is
    // absent from a `tegra` artifact — `:: FB Init ::` greps zero there).
    //
    // No lock is held: `surface` is a private `FrameBuffer` handle, not `WRITER` (LOCKFIX, and
    // property 2 of the PANELOWN block above).
    #[cfg(feature = "witness")]
    note_panel_overpaint("video::init_panel");

    // WEDGE-12 (F6) — size the compositor's staging buffer HERE, where the panel's geometry has just
    // become known, IRQs are live and no composite pass exists yet. `wm`'s staged presents run inside
    // `SYS_WIN_PRESENT`'s IRQ mask, so a buffer that grew on the pass would be a masked acquisition of
    // the global heap `Mutex` — the F1-F5 family defect with the widest-shared lock in the kernel.
    // Growing it once, from here, is what lets the masked paths be allocation-free. WEDGE-12 M2:
    // this now sizes ONE ENTRY PER LIVE CORE, not just the BSP's — which is sound at this call
    // site precisely because SMP bring-up has already published its core set several hundred lines
    // above (see `wm::live_core_count` for the ordering argument and the count's source,
    // `wm::stage_secondary_target` for the per-arch heap arithmetic, and `[wedge12]` for the
    // per-entry census).
    wm::reserve_stage(&info);
}

// ---------------------------------------------------------------------------------------------
// EDID-CARRY — the panel's own descriptor, from firmware to the display lane.
//
// The UEFI bootloader has always read the panel's EDID (EFI_EDID_ACTIVE_PROTOCOL, falling back to
// EFI_EDID_DISCOVERED_PROTOCOL) and then thrown the bytes away, keeping only the native width and
// height for the mode-selection branch. Width and height cannot program a display pipe: the pixel
// clock and the h/v blanking and sync numbers live in the block and were discarded with it. The
// bootloader now carries the 128-byte base block through `BootInfo::edid_block`; this module is
// where it lands, is checked, and is published.
//
// The block is stored raw and validated on the way out, so the wire and the consumers disagree
// only in the direction that is safe: [`init_edid`]'s witness line reports exactly what arrived
// (including a bad header or a bad checksum), while [`edid_block`] — the accessor a mode-set is
// meant to build on — returns nothing unless the block passed both checks.
// ---------------------------------------------------------------------------------------------

/// EDID 1.x fixed header pattern — the first eight bytes of every base block.
const EDID_HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];

/// The raw base block as it arrived from the bootloader. `None` until [`init_edid`] runs, and after
/// it whenever the firmware exposed no EDID at all.
static EDID_BLOCK: Mutex<Option<[u8; 128]>> = Mutex::new(None);

/// Set only when the stored block's header magic AND 128-byte checksum both passed.
static EDID_OK: AtomicBool = AtomicBool::new(false);

/// The firmware-reported size of the whole EDID in bytes (0 = none). Greater than 128 means
/// extension blocks exist and were NOT carried — only the base block is.
static EDID_TOTAL_LEN: AtomicU16 = AtomicU16::new(0);

/// The panel's EDID base block, or `None` if this boot has no trustworthy one.
///
/// **This is the supported reader.** `BootInfo` is consumed by `arch::memory::init` early in
/// `kernel_main`, so after that point nothing but this static can answer the question.
///
/// Fail-closed: the 128 bytes come back only when the EDID header magic matched and the block's
/// bytes summed to 0 mod 256. `None` therefore means one of — no EDID protocol on the firmware's
/// GOP handle, a non-UEFI boot (aarch64 bare-metal), a bad header, or a bad checksum. Which one it
/// was is on the serial wire, in [`init_edid`]'s `:: video: edid ... ::` line; use
/// [`edid_block_raw`] if the bytes themselves are what you need to look at.
///
/// **For the iGPU display lane (Flight 1c).** The bytes are the EDID BASE block, verbatim. The
/// offsets a mode-set wants, all inside the first Detailed Timing Descriptor at `[54..72]`:
/// `[54..56]` pixel clock in 10 kHz units, little-endian (0 there means the descriptor is a monitor
/// descriptor, not a timing); `[56]`/`[58]>>4` horizontal active; `[57]`/`[58]&0xF` horizontal
/// blanking; `[59]`/`[61]>>4` vertical active; `[60]`/`[61]&0xF` vertical blanking; `[62..66]` the
/// four sync numbers (h offset, h width, then v offset and v width as the two nibbles of `[64]`,
/// with every high bit pair packed into `[65]`). Byte `[126]` is the extension-block count — see
/// [`edid_total_len`] for whether any existed.
///
/// This block is the FIRMWARE's view of the panel. A rung-3 I2C-over-AUX read talks to the panel
/// directly; the two agreeing is a result, and the two disagreeing is a finding.
pub fn edid_block() -> Option<[u8; 128]> {
    if !EDID_OK.load(Ordering::Relaxed) {
        return None;
    }
    *EDID_BLOCK.lock()
}

/// The EDID base block exactly as it was carried, **without** the header/checksum gate that
/// [`edid_block`] applies. For diagnosis only: a block that reaches here but not `edid_block` is
/// one whose own integrity checks failed, and nothing may be programmed into a display pipe from it.
pub fn edid_block_raw() -> Option<[u8; 128]> {
    *EDID_BLOCK.lock()
}

/// The firmware-reported size of the whole EDID in bytes; 0 when none was read. A value above 128
/// means the panel published extension blocks (CEA-861 timings and the like) which this path does
/// NOT carry — only the base block crosses `BootInfo`.
pub fn edid_total_len() -> u16 {
    EDID_TOTAL_LEN.load(Ordering::Relaxed)
}

/// Publish the panel's EDID base block from `BootInfo`, and witness it.
///
/// Called from `kernel_main` alongside the framebuffer handoff, before `arch::memory::init`
/// consumes `BootInfo`, on both arches and in every build. The one serial line it prints is the
/// only independent statement of what the firmware knew about the panel, and it is written so that
/// it can say NO: `present=0` when nothing was carried, `hdr=BAD` when the 128 bytes are not an
/// EDID base block, `sum=BAD` when they are one but corrupt. On QEMU, where no EDID protocol is
/// published, `present=0` is the expected reading and is not a fault.
///
/// `valid` is the bootloader's "I copied 128 bytes from firmware" flag — it says nothing about the
/// content, which is what this function is here to check.
pub fn init_edid(block: &[u8; 128], valid: bool, total_len: u16) {
    if !valid {
        serial_println!(":: video: edid present=0 hdr=- sum=- native=- len=0 ::"); // KFONTPPI (B382): every build
        return;
    }

    let hdr_ok = block[0..8] == EDID_HEADER;
    // EDID 1.x §3.1: the 128 bytes of the base block sum to 0 mod 256, checksum byte included.
    let sum_ok = block.iter().fold(0u8, |acc, b| acc.wrapping_add(*b)) == 0;

    // First Detailed Timing Descriptor, offset 54. A zero pixel clock marks it a monitor descriptor
    // rather than a timing, and then there is no native mode to report.
    let d = &block[54..72];
    let pclk_khz = ((d[0] as u32) | ((d[1] as u32) << 8)) * 10;
    let (nat_w, nat_h) = if pclk_khz == 0 {
        (0u32, 0u32)
    } else {
        (
            (d[2] as u32) | (((d[4] as u32) >> 4) << 8),
            (d[5] as u32) | (((d[7] as u32) >> 4) << 8),
        )
    };
    let ext = block[126];

    *EDID_BLOCK.lock() = Some(*block);
    EDID_OK.store(hdr_ok && sum_ok, Ordering::Relaxed);
    EDID_TOTAL_LEN.store(total_len, Ordering::Relaxed);
    if hdr_ok && sum_ok {
        edidsrc::set(edidsrc::SRC_FW); // KFONTPPI (B382): the published block's source
    }

    let yn = |b: bool| if b { "OK" } else { "BAD" };
    serial_println!( // KFONTPPI (B382): every build, one line — the next wire says what the firmware carried
        ":: video: edid present=1 hdr={} sum={} native={}x{} pclk_khz={} ext={} len={} ::",
        yn(hdr_ok),
        yn(sum_ok),
        nat_w,
        nat_h,
        pclk_khz,
        ext,
        total_len
    );
}

// ── CONSWIN-PI / MENUBAR-PI ─────────────────────────────────────────────────────────────────────
// The Pi's DESKTOP-READY seam — the aarch64 counterpart of `desktop_uefi`'s activation, and the module that
// finally claims `menubar`'s tenancy on this arch. Declared at the FILE TAIL, not beside its sibling
// tenants above, for the reason this track has proved twice over: a `mod` line inserted higher up
// renumbers every panic `Location` recorded below it in this file, and those records live in the
// loadable image whose knob-off byte-identity is the Pi track's standing proof. Nothing is below
// this, so nothing moves. `desktop_firmware` off is a compile-time absence and the image never contains it.
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware"))]
pub mod desktop_firmware;

// ── PULSEWIN ────────────────────────────────────────────────────────────────────────────────────
// The core-load instrument in a compositor WINDOW, whose menu switches between the Pi's LED lamp
// face and the x86 app's ten-segment face. Gated like the furniture family — `wc` on x86, `desktop_firmware`
// on the Pi — and deliberately NOT on an arch: it is experience-layer code with no hardware in it,
// so it builds once and runs on every chip. Appended below `desktop_firmware` for `desktop_firmware`'s own reason, five
// lines up: it went in BELOW every existing item, so nothing moved. Later appends ride the same rule.
#[cfg(any(
    all(target_arch = "x86_64", feature = "wc"),
    all(target_arch = "aarch64", feature = "desktop_firmware")
))]
pub mod pulsewin;
// ── QUARRY ──────────────────────────────────────────────────────────────────────────────────────
// UnaOS's FILE MANAGER (Peter, 2026-08-17: "Tree on left and start with detailed list view on
// right"). A kernel-owned compositor window over the VFS mount table — tree of the mounted volumes on
// the left, name/size/modified list on the right, and the first scrolling anything in this tree has
// had. Same gate as the furniture family above (x86 `wc` OR aarch64 `desktop_firmware`) so BOTH arches
// type-check it, with the implementation armed separately by `UNAOS_QUARRY=1`; see `quarry.rs` for
// why the knob lives inside the module rather than on this line, and
// `docs/dev/OS/05_USER_EXPERIENCE/quarry.md` for the design of record — including why it is a kernel
// window today and exactly what the ring-3 port is waiting on.
//
// Declared BELOW `desktop_firmware` for `desktop_firmware`'s own reason, restated because it is the trap: a `mod` line
// inserted higher up renumbers every panic `Location` recorded below it in this file. Nothing is
// below this, so nothing moves, and a knob-off `kernel8.img` is byte-identical.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod quarry; #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] pub mod fileview; #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] pub mod textedit; #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] pub mod activity; // ACTIVITY (R75) — the load/process/heap window; code before comment. // TEXTEDIT (R75) — the editor window beside FILEVIEW, same gate; code before comment. // FILEVIEW — the read-only text viewer window Quarry opens `.TXT`/`.MD`/`.LOG`/`.SPEC`/extensionless files in; same gate as `quarry` (its only door). ⚠ FOLDED onto the `quarry` line, code before comment: this module root is lexed into every image and a line added here moves every `panic::Location` below it.

// ── REALDESK — THE DESKTOP SCENE'S TENANCY OF THE BACKDROP ──────────────────────────────────────
//
// Peter, 2026-08-17: *"WHEN WILL THE REAL DESKTOP APPEAR?! SHELL IS STILL THERE. OLD EMBEDDED PULSE
// AND INFO BAR"*. SHELLNOTDESK/SHELLWIN-PI took the live text shell off the Pi's glass and put it in
// a window; what stayed behind were the two bands `ui_status` draws STRAIGHT INTO THE DESKTOP back
// buffer — the per-core LED instrument (`draw_panel_at(pal, None)`) and the host/ip/UTC status line.
// Neither exists on x86: `x86_render_service` calls `screen.paint_desktop_scene()` and never touches
// `ui_status` at all. So they were an aarch64-ONLY desktop, which is exactly what the ONE OS law
// ("arch gates in the experience layer are defects") forbids, and they are what Peter is looking at.
//
// This latch is the retirement, and it is a RUNTIME one for the reason `desktop_firmware::armed` is: the
// tenants may only leave when something else has taken the glass. It is armed by `main.rs`'s render
// service in the SAME statement as the backdrop hand-off (`pal.clear_screen(DESKTOP_BG)`), i.e. only
// on the pass where `open_shell_window` actually returned a window. On a panel where that decline
// fires the shell legitimately still owns the backdrop, and a desktop with no scene on it must keep
// its instrument — so the tenants stay, and the boot is byte-for-byte what it is today.
//
// It lives HERE, at the tail of this file, and not in `ui_status` — PARITY.md §5.3. `ui_status.rs`
// is compiled into the knob-off `kernel8.img` whose byte-identity is this track's standing proof,
// and panic `Location` records embed line numbers, so a static and three functions added there would
// move the hash for a feature the image does not contain. Appended below `quarry` for `quarry`'s own
// reason: it went in BELOW every existing item, so no existing line moved. PANELREFUSE rides it too. The static and all
// three accessors carry the furniture gate, and `ui_status`'s three call sites carry it too, so a
// knob-off build compiles NONE of this and that file's diff reduces to line-neutral comment text.
// MEASURED rather than reasoned, as §5.3 requires: knob-off `kernel8.img` is
// `2d9f9ab347106102ce2b4a26eca71c0e54970e875f5600de38b0e7264c81557d` with this arc applied and with
// it reverted — same tree, same host, minutes apart, and stable across three consecutive rebuilds.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
static DESKTOP_SCENE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// REALDESK — **the desktop scene has taken the backdrop; the legacy chrome tenants retire.**
///
/// Called once, from the render service's backdrop hand-off. Idempotent (a second call stores the
/// same value and says so with `was=true`), and one-way by construction: there is no un-retire,
/// because there is no path back from a windowed shell to a shell that is the wallpaper.
///
/// The witness reports the reservation it just changed rather than asserting the retirement, so a
/// capture can read the tiler's new bottom budget without inferring it — `bottom_reserved=104->64`
/// on the 1920x1200 bench panel is the instrument band (92) plus the status line (12) giving way to
/// the dock's own rows (`strip::PAD + dock::STRIP_H`), which is what still has to be kept clear.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn retire_desktop_chrome(pw: usize, ph: usize) {
    let before = crate::ui_status::chrome_h(ph);
    let was = DESKTOP_SCENE.swap(true, core::sync::atomic::Ordering::Release);
    serial_println!(
        "[realdesk] backdrop=desktop-scene retired=pulse-band,status-line bottom_reserved={}->{} panel={}x{} menubar={:?} dock_h={} was={} == witness ::",
        before,
        crate::ui_status::chrome_h(ph),
        pw,
        ph,
        menubar::strip_rect(pw, ph),
        dock_reserve_h(),
        was
    );
}

/// REALDESK — does the desktop SCENE own the backdrop on this boot, as of now?
///
/// `false` until [`retire_desktop_chrome`], and a compile-time `false` on any build without the
/// furniture family (every knob-off Pi image, every x86 build without `wc`). Read by `ui_status` at
/// its three seams: the two band painters and the tiler's bottom reservation.
///
/// `Acquire` pairs with the setter's `Release` so a reader that sees `true` also sees the
/// whole-panel `DESKTOP_BG` fill the same statement published.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn desktop_scene_owns_backdrop() -> bool {
    DESKTOP_SCENE.load(core::sync::atomic::Ordering::Acquire)
}

/// REALDESK — **the bottom rows a retired desktop still owes the DOCK**, and why the reservation does
/// not simply go to zero.
///
/// `ui_status::chrome_h` reserved the last 104 rows of the bench panel from `wm::place` for the pulse
/// instrument. Those rows also happen to contain the dock (`frame_centred(Edge::Bottom, …)` seats it
/// at `ph - PAD - STRIP_H`), so the instrument's reservation has been doing the dock's protection for
/// free. Returning `0` here would hand the dock's own rows to the tiler on the one arch where
/// `wm::occ_clip` is structurally `OccClip::none` (PARITY §6.2) — a window blit would paint straight
/// over the dock. So the reservation SHRINKS to what the dock actually occupies instead of vanishing:
/// 40 rows of the bench panel come back to the work area, and the furniture keeps its floor.
///
/// Stated as the dock's own two constants rather than as a number, and height-only because
/// `chrome_h` is: the dock is unconditionally PRESENT (it is the console's only way back), so there
/// is no arm in which the panel has a desktop and no dock to keep clear.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn dock_reserve_h() -> usize {
    strip::PAD() + dock::STRIP_H()
}

// ── PANELREFUSE — the panel REFUSES a write once the machine is dying ────────────────────────────
//
// PANELOWN published the owner word and deliberately refused on nothing. This is the refusal, in
// the shape the rmbp seat reviewed and accepted (their lane owns `wm`/`cursor`; the grant is theirs
// and its conditions are honoured here, each named at its site).
//
// It lives HERE, at the tail of this file, under the same append rule `quarry` and REALDESK state above:
// a block added BELOW every existing item moves no existing line in it. Line-neutrality
// is not decoration in this arc — panic `Location` records embed line numbers, and the whole change
// (this file, `video/wm.rs`, `video/cursor.rs`) is line-neutral by construction. See the SAME-LINE
// folds at `wm::composite` and at `cursor`'s `sprite_panel`.

/// PANELREFUSE — witness bookkeeping only: one bit per tier, "this tier has already said it".
///
/// Never read by the refusal itself. A refused pass is refused whether or not it was announced, so
/// this cannot become a gate by accident — and the latch is what keeps a panic log from being
/// buried under one line per declined pass on a machine that is composing at 60 Hz into a corpse.
#[cfg(feature = "witness")]
static PANEL_REFUSE_SAID: AtomicU8 = AtomicU8::new(0);

/// PANELREFUSE — Tier 1, the whole compositor pass (`wm::composite`).
pub(crate) const REFUSE_TIER_PASS: u8 = 0;

/// PANELREFUSE — Tier 2, the cursor sprite (`video::cursor`).
pub(crate) const REFUSE_TIER_SPRITE: u8 = 1;

/// PANELREFUSE — **must a panel WRITE be refused right now, and by WHICH term?**
///
/// `None` means paint exactly as today; `Some(term)` means decline, and `term` names the predicate
/// that fired. Two terms, OR'd:
///
///   1. `owner-word-panic` — [`panel_owner`] reads [`PanelOwner::Panic`]. Published from one site,
///      inside `panic_screen`, whose one caller is the `#[panic_handler]`. There is no path that
///      reaches it without a real panic, so a legitimate writer cannot be refused by this term.
///   2. `serial-panic-mode` — `serial_ring::in_panic_mode()`. The `#[panic_handler]` sets this
///      BEFORE it calls `panic_screen`, so it is true strictly EARLIER; nothing in the tree ever
///      clears it; and it is also true for a panic that never reaches `panic_screen` at all.
///
/// **Why the OR, and why there is no latch on [`publish_panel_owner`].** The owner word is a plain
/// `swap`, so four fbcon sites (`detach`, `panel_console_window_closed`/`_open`, `init`) can move it
/// OFF `Panic` after a panic — and one of them is on the INPUT path, reached on x86 from a press of
/// the console window's close disc. A click after a panic would un-refuse the check and let the
/// desktop grow back over the panic text: the original defect, now intermittent and therefore harder
/// to convict than when it was unconditional. Term 2 is MONOTONE and closes that hole without
/// touching a publish path that runs on the input band. A terminal-`Panic` latch was designed and
/// offered; the reviewing seat did not require it and it is not taken, so no compare-exchange of any
/// shape lands on that band.
///
/// **Why the term is returned rather than a `bool`.** Without the latch, [`panel_owner`] can
/// legitimately read something other than `Panic` while term 2 is what refused. A witness line
/// saying `owner=owner-panic-screen` would then be FALSE on the wire — a prose invariant with an
/// atomic in it. The caller prints the term it was handed, so the wire names the predicate that
/// actually fired and prints the owner word SEPARATELY, as read.
///
/// LOCKFIX — two atomic loads (`Acquire` on the owner word, `Relaxed` on the panic flag). Not a
/// lock, cannot block, bounded. Legal on the preemptible input band, inside a masked present, and
/// from an ISR alike — the same argument [`publish_panel_owner`]'s `swap` makes, one weaker. A
/// refusing call is strictly LESS lock traffic than today: it returns before any `WRITER` acquire.
pub(crate) fn panel_refuse_term() -> Option<&'static str> {
    // Terms are tried in this order, so a state where BOTH hold names the owner word — the stronger
    // statement, and the one a capture can cross-check against the `[panel-owner]` handover line.
    // Both tokens are longer than 8 bytes, per [`PanelOwner::name`]'s LLVM-immediate rule.
    if panel_owner() == PanelOwner::Panic {
        Some("owner-word-panic")
    } else if crate::serial_ring::in_panic_mode() {
        Some("serial-panic-mode")
    } else {
        #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] if crate::video::dimidle::blanked() { return Some("idle-blank"); } #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] if crate::video::lidsleep::asleep() { return Some("sleep-panel-off"); } None // DIMIDLE — the idle blank is a third refusal term (same-line fold). SLEEP (B691): the sleep state holds the panel, a fourth term (same-line fold, code before the comment)
    }
}

/// PANELREFUSE — say ONCE PER TIER PER BOOT that a panel write was refused, and by which term.
///
/// A no-op on a default image: the body is `witness`-gated in full, so a knob-off build carries no
/// static, no atomic and no string. Under `witness` the shape matches the existing `[panel-owner]`
/// tags, and it is a THIRD line kind beside `panel-ownership-handover` and `panel-repaint-over-owner`
/// on purpose — a handover is the discipline working, an over-paint is the discipline being ignored,
/// and a refusal is the discipline being ENFORCED. Folding any two of them would make a capture read
/// as if the panel had changed hands when it did not.
///
/// `owner=` is the word as READ at this instant, not a restatement of the term: on a `serial-panic-
/// mode` refusal it will legitimately print something other than `owner-panic-screen`, and that
/// divergence is the finding, not a bug in the line.
#[inline]
pub(crate) fn note_panel_write_refused(_tier: u8, _term: &'static str, _site: &'static str) {
    #[cfg(feature = "witness")]
    {
        let bit = 1u8 << _tier;
        if PANEL_REFUSE_SAID.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
            serial_println!(
                "[panel-owner] panel-write-refused term={} owner={} site={}",
                _term,
                panel_owner().name(),
                _site
            );
        }
    }
    #[cfg(not(feature = "witness"))]
    let _ = (_tier, _term, _site);
}

// ── WINMENU (R21, Peter 2026-09-06) — declared HERE, at the foot, and that is the point ─────────
//
// **A window's menus live in the MENU BAR.** `winmenu` is the registry a kernel window publishes a
// `&'static` menu tree to, the bar's title layout right of the caption slot, and the dropdown those
// titles open — the SHARD dropdown's own metrics and paint discipline, imported from `crystal`
// rather than restated. It is the second half of the answer `pulsewin`'s header got half right: the
// premise ("this kernel has one menu framework") was true, the conclusion (draw a private strip
// inside the window) was not.
//
// **Why it is not up beside `dock`/`strip`/`menubar`/`crystal`, where it belongs by grouping.**
// This file is compiled into EVERY image, the knob-off Pi `kernel8.img` included — `panel_owner`,
// `publish_panel_owner`, `panel_snapshot`, `panel_info_nonblocking` and `note_panel_write_refused`
// all live below the declaration block. Sixteen lines inserted at the crystal declaration renumber
// every one of them, and `core::panic::Location` embeds the source LINE, so the Pi's knob-off
// baseline would move for a module that build does not even contain. Declaring it at the tail costs
// the reader one pointer (folded onto the `crystal` comment above, 1↔1) and buys a byte-identical
// `kernel8.img`. Grouping is a convenience; a moving baseline is a gate nobody can trust.
//
// FC-2 — **the gate, and why it is this one.** The file itself is ARCH-NEUTRAL: `winmenu.rs`
// contains no `target_arch` anywhere, and the gate below has no arch-only arm — both arches are in
// it, on the identical knob pair every other furniture module rides. It is not written
// `pub mod winmenu;` bare because the module is a CLIENT of `strip`, `menubar` and `crystal`, all
// three of which ride exactly this gate; an unconditional declaration would not resolve
// `super::strip` on a build without the desktop and would be a compile error rather than a wider
// feature. So the gate is a DEPENDENCY fact, not a policy one, and it moves the day the furniture
// family's does — together, in one place.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod winmenu; #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] pub mod appmenu; #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] pub mod winlist; #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] pub mod sysmenu; // WINDOWLIST (R75) // APPMENU2 (B393): the WM default menus' actions + the system chords

// ── FACET (`facet` / UNAOS_FACET=1, implied by `deskcascade`) — the IMAGE VIEWER ────────────────
//
// Peter, 2026-09-08: *"i was tempted to double click on one of the screenshots … i believe we
// already have an image viewer in the vessels can we compile it for UnaOS?"* — `docs/CODEX.md` §2's
// **Facet — Images — "The Canvas"**, as a kernel desktop tenant. The host-native `vessels/facet`
// cannot be compiled for this target (Tokio + WGPU + the `png` crate are three `std` trees) and an
// EL0 program cannot host the decoder either — DEFLATE's history window is 32 KiB and every EL0 task
// in this kernel gets 16 KiB — so it takes `quarry`'s shape: a `wm` row over a cached-RAM ARGB8888
// surface it owns. `video/facet.rs`'s header carries both measurements.
//
// DECLARED AT THE TAIL, below `winmenu`, for `winmenu`'s own reason restated because it is the trap:
// this file is compiled into EVERY image including the knob-off Pi `kernel8.img`, and a `mod` line
// inserted anywhere above renumbers `panel_info_nonblocking` and its neighbours, which
// `core::panic::Location` embeds. An APPEND moves nothing.
//
// The gate is `quarry`'s furniture gate AND the module's own knob. Both halves are load-bearing:
// the furniture gate because Facet is a client of `wm` and of `quarry` (its only door is a
// double-click in the file manager — no file manager, no viewer, which is why Cargo has
// `facet = ["quarry"]`), and the knob because the DECODER is real code (`selfhost::inflate` plus
// this module's unfilter and box filter) that a desktop build should not carry unasked.
// DEFAULT OFF => the module is not compiled, `quarry`'s two hook lines are `#[cfg]`-erased, and
// every image is byte-identical to baseline.
#[cfg(all(
    feature = "facet",
    any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))
))]
pub mod facet;

// ── BEAM (orin 26) — presents ordered against the scan-out's raster position ────────────────────
//
// Peter, render11 and render12 (2026-09-09): "THERE'S A LOT OF TEARING", while every `torn=` on
// the wire read 0. TEAR-DIAG (`docs/dev/evidence/orin24/TEAR-DIAG.md`) showed why: the four tear
// counters ask a DURATION question of a PHASE defect. `video/beam.rs` is the phase half — a hold
// around every panel present until the beam is clear of the rows it is about to write, and the
// observation of whether the beam crossed them anyway, which is what `torn=` now reads where a
// beam source exists. UNCONDITIONAL, because it is the MECHANISM and not an instrument; on a
// platform whose `arch::scanout_beam()` is `None` (x86, Pi, QEMU — every image but an Orin with
// `UNAOS_BEAM=1`) every entry point folds to a no-op and the panel writes are what they were.
//
// DECLARED AT THE TAIL, below `facet`, for `facet`'s reason: this file is compiled into every
// image including the knob-off Pi `kernel8.img`, and a `mod` line inserted anywhere above
// renumbers `panel_info_nonblocking` and its neighbours, which `core::panic::Location` embeds.
// An append moves nothing.
pub mod beam;

// ── STATUS (MENUSTAT) — the desktop's STATUS MODEL, and the seam that keeps a board out of the bar ─
//
// `menubar` draws the status area at the right end of the bar; this is what that area states. One
// item this arc — `battery` — and the whole point of the module is that the BAR never names a
// driver: `drivers::smc` is `all(x86_64, smc)` and `menubar` is compiled on the Pi too, so a bar
// that reached for the SMC would not build there, and a `cfg` fork inside `compose_row` would put a
// board fact in a painter both arches compile (LAWS §4). The item is `battery`, its source is
// `status::Source`, and the source is resolved by MEASUREMENT — QEMU's `isa-applesmc` carries no
// battery keys, so that boot's item is the measured absence and not a compiled-out feature.
//
// Same furniture gate as `strip`/`menubar`/`crystal`/`winmenu`: the module is a client of `menubar`'s
// family and has no consumer without it, so the gate is a DEPENDENCY fact exactly as `winmenu`'s is.
//
// DECLARED AT THE TAIL, below `beam`, for `winmenu`'s and `facet`'s stated reason — this file is
// compiled into EVERY image including the knob-off Pi `kernel8.img`, and a `mod` line inserted
// anywhere above renumbers `panel_info_nonblocking` and its neighbours, which `core::panic::Location`
// embeds. An append moves nothing, and `./arroyo knoboff wc` is where that is measured rather than
// reasoned about.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod status;

// ═════════════════════════════════════════════════════════════════════════════════════════════════
// MENULOCK (rmbp-ledger B200) — A SPIN LOCK THAT KNOWS WHO HOLDS IT.
//
// Flight 12's menubar census moved `decl_lock` 0 -> 16 across the menubar fixture and the wire could
// not say WHICH lock refused (the panel, `WRITER`; or the strip scratch, `strip::SCRATCH`) nor WHO
// held it. Both are plain `crate::sync::Mutex`es: nothing about a refused `try_lock` names the holder. This
// type is that `crate::sync::Mutex` plus a holder record written on every successful acquire and cleared on
// release: the acquiring SITE (`#[track_caller]`, so every existing `WRITER.lock()` call site names
// itself with no edit there), a caller-supplied TAG (the strip scratch sets its tenant), the CORE,
// the acquire time in `arch::now_cycles()` units, and whether interrupts were MASKED at acquire — an
// open (preemptible) holder can be descheduled with the lock held, a masked one cannot.
//
// The record is advisory and racy by construction (five relaxed words, written after the lock is
// taken and cleared before it is released): a reader can see `site == 0` for a lock that is held —
// printed `holder=released` — but can never see a site that did not hold the lock since the last
// clear. The lock itself is untouched: `lock`, `try_lock` and the guard's release are `spin`'s.
//
// The core is recorded only once [`held_core_arm`] has run (the first strip paint): `WRITER` is taken
// in `kernel_main` before the per-core block exists (`percpu::init_cpu`), and the core read is a
// per-core self-lookup that is only valid after it. Before the arm, `core` reads `-`.
// Tail-appended (B94): nothing above moves.
// ═════════════════════════════════════════════════════════════════════════════════════════════════

/// MENULOCK — the core is recorded from this point on. See the block above.
static HELD_CORE_LIVE: AtomicBool = AtomicBool::new(false);

/// MENULOCK — arm the core read. Called from `strip::paint` (the compositor era: every core that can
/// take a panel lock by then has its per-core block).
#[inline]
pub(crate) fn held_core_arm() {
    if !HELD_CORE_LIVE.load(Ordering::Relaxed) {
        HELD_CORE_LIVE.store(true, Ordering::Relaxed);
    }
}

/// MENULOCK — a `crate::sync::Mutex` with a holder record. See the block above.
pub struct HeldMutex<T> {
    inner: Mutex<T>,
    /// `&'static Location` of the acquiring call, as an address; `0` = free (or not yet recorded).
    site: core::sync::atomic::AtomicUsize,
    /// Caller-supplied tag, `0` = none. `strip` stores its tenant here.
    tag: core::sync::atomic::AtomicUsize,
    /// Holder core + 1; `0` = unrecorded.
    core: core::sync::atomic::AtomicUsize,
    /// `arch::now_cycles()` at acquire.
    since: core::sync::atomic::AtomicU64,
    /// Interrupts were masked when the holder acquired.
    masked: AtomicBool,
    /// Acquisitions made with interrupts ENABLED — the holds a timer tick can deschedule.
    open_holds: core::sync::atomic::AtomicU64,
}

/// MENULOCK — one reading of a [`HeldMutex`]'s holder record.
#[derive(Clone, Copy)]
pub struct Holder {
    pub site: Option<&'static core::panic::Location<'static>>,
    pub tag: usize,
    pub core: Option<usize>,
    pub since_cyc: u64,
    pub masked: bool,
}

/// MENULOCK — the guard: `spin`'s guard plus the record's release.
pub struct HeldGuard<'a, T> {
    lock: &'a HeldMutex<T>,
    g: crate::sync::MutexGuard<'a, T, spin::Spin>,
}

impl<T> HeldMutex<T> {
    pub const fn new(v: T) -> HeldMutex<T> {
        HeldMutex {
            inner: Mutex::new(v),
            site: core::sync::atomic::AtomicUsize::new(0),
            tag: core::sync::atomic::AtomicUsize::new(0),
            core: core::sync::atomic::AtomicUsize::new(0),
            since: core::sync::atomic::AtomicU64::new(0),
            masked: AtomicBool::new(false),
            open_holds: core::sync::atomic::AtomicU64::new(0),
        }
    }

    #[inline]
    fn note(&self, at: &'static core::panic::Location<'static>) {
        let masked = crate::arch::irqs_masked();
        if !masked {
            self.open_holds.fetch_add(1, Ordering::Relaxed);
        }
        let core = if HELD_CORE_LIVE.load(Ordering::Relaxed) {
            crate::arch::sched::meter_current_cpu() + 1
        } else {
            0
        };
        self.since.store(crate::arch::now_cycles(), Ordering::Relaxed);
        self.core.store(core, Ordering::Relaxed);
        self.masked.store(masked, Ordering::Relaxed);
        self.tag.store(0, Ordering::Relaxed);
        self.site.store(at as *const _ as usize, Ordering::Release);
    }

    /// `crate::sync::Mutex::lock`, recording the caller as the holder.
    #[track_caller]
    #[inline]
    pub fn lock(&self) -> HeldGuard<'_, T> {
        let at = core::panic::Location::caller();
        let g = self.inner.lock();
        self.note(at);
        HeldGuard { lock: self, g }
    }

    /// `crate::sync::Mutex::try_lock`, recording the caller as the holder on success.
    #[track_caller]
    #[inline]
    pub fn try_lock(&self) -> Option<HeldGuard<'_, T>> {
        let at = core::panic::Location::caller();
        let g = self.inner.try_lock()?;
        self.note(at);
        Some(HeldGuard { lock: self, g })
    }

    /// The holder record as it stands (advisory — see the block above).
    pub fn holder(&self) -> Holder {
        let site = self.site.load(Ordering::Acquire);
        let core = self.core.load(Ordering::Relaxed);
        Holder {
            // SAFETY: a non-zero `site` is only ever stored from a `&'static Location` in `note`.
            site: if site == 0 { None } else { Some(unsafe { &*(site as *const core::panic::Location<'static>) }) },
            tag: self.tag.load(Ordering::Relaxed),
            core: if core == 0 { None } else { Some(core - 1) },
            since_cyc: self.since.load(Ordering::Relaxed),
            masked: self.masked.load(Ordering::Relaxed),
        }
    }

    /// Acquisitions made with interrupts enabled, lifetime.
    pub fn open_holds(&self) -> u64 {
        self.open_holds.load(Ordering::Relaxed)
    }
}

impl<'a, T> HeldGuard<'a, T> {
    /// Tag this hold (e.g. the strip tenant that took the scratch). `0` is "none".
    #[inline]
    pub fn tag(&self, t: usize) {
        self.lock.tag.store(t, Ordering::Relaxed);
    }
}

impl<T> core::ops::Deref for HeldGuard<'_, T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        &self.g
    }
}

impl<T> core::ops::DerefMut for HeldGuard<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        &mut self.g
    }
}

impl<T> Drop for HeldGuard<'_, T> {
    /// Clear the record BEFORE `spin` releases (`g` drops after this body), so the next holder's
    /// record can never be overwritten by this one's clear.
    #[inline]
    fn drop(&mut self) {
        self.lock.site.store(0, Ordering::Release);
        self.lock.tag.store(0, Ordering::Relaxed);
    }
}

// BRIGHTKEYS — F1/F2 step the panel backlight (gmux) and light the bar's transient level item.
// Appended, not inserted: this file is line-sensitive (panic::Location records).
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod brightkeys;
// DIMIDLE — idle screen blanking (docs/dev/evidence/rmbp-0929/DIMIDLE.md). Both desktops.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod dimidle;
// WALLPAPER (rmbp-0929) — the desktop backdrop picture; rides the `facet` decoder, so it has the same gate.
#[cfg(all(feature = "facet", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
pub mod wallpaper; #[cfg(all(target_arch = "x86_64", feature = "wc", feature = "facet"))] pub mod veilcost; // VEILCOST (B696, BP-bar-23): the VEIL's cost against a solid fill, `[veil] cost`, `tests veilcost`. LINE-NEUTRAL append, code before the comment.
// SETTINGS (R75) — the settings window: sliders/toggles over the knobs the OS already has; same gate as fileview.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod settings;
// SHOTREGION (R75) — region/window capture selection mode (x86 `wc`: its door is the x86 router's).
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub mod shotsel;

// POWERMENU (R75): the power UI state (two-step confirm, battery panel text, low-battery notice). Same gate as `crystal`.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod powerui;

// BRIGHTFLOOR (B312): THE one backlight writer — floor, gmux register, readback. Same gate as brightkeys.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod backlight;

// KCOMP (B321): the compositor's one blitter interface — CpuBlitter (WCPAR inside) today, the Kepler
// copy engine's GpuBlitter when KBLIT lands. Every compositing build; see the module head.
pub mod blitter;
// GLASSEYES (B343): `shot <state>` — compose a named state, settle, capture through PRTSCR, write the state's mask;
// and `tests shot`. Desktop family only (it opens desktop windows); nothing at boot.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod shotmask;
// KERNELFONT (B359): `video::text` — the ONE text-drawing seam (font_core faces off /system/fonts, the bitmap
// atlases as the fallback). Unconditional: fbcon and the boot label call it on every image; the engine half
// inside it is desktop-gated, so no other image links font_core.
pub mod text;
// KERNELFONT2 (B363, R85 item 11): `video::dpi` — the panel's effective ppi and the half-pixel scale the console
// grid (and, owed, the rest of the theme) follows. Unconditional: fbcon arms the grid on every image; without the
// desktop engine it answers 1.0.
pub mod dpi; pub mod metrics; pub mod lag; pub mod loginrender; // LOGINRENDER (B514): the render handler's holder stamp and `tests loginrender`; // GLASSLAG M1 (B370): the per-event [lag] latency + the 5 s :: LAG: rollup; // UIMETRICS (B372): the ui::Metrics ignition check, witness and `tests metrics` — folded onto the `dpi` line, code first (module root, LEDGER P7).
pub mod wincap; pub mod rowstore; pub mod renderwedge; // RENDERWEDGE (B520): the render task's bounded waits, its watch, `tests renderwedge` (same-line fold, code first); // WINDOWCAP (B378, R90): the one dynamic limit on running apps — windows and ring-3 processes (new file, tail-neutral)
// KFONTPPI (B382): `video::edidsrc` — the EDID carry's source tag (fw / aux / none), the iGPU lane's AUX offer
// into `EDID_BLOCK`, and the `:: KFONTPPI:` witness. Unconditional; at the tail so no line above moves.
pub mod edidsrc;
// DESKTOPBUILT (B387, R93): the desktop object — built at `login ok`, torn down at Log Out. Same gate as `strip`; at the tail so no line above moves.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod desktopbuild;
// PREFSUI (B389, R91/R93): the pointer capture a slider drag holds, and Principia's login items. Same gate as settings.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod capture;
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod loginitems;
// DIALOG (B395, MACPARITY rows 23/34): THE alert widget (app-modal, sheets, the power confirms) and the one-line toast NOTIFY grows from. Same gate as crystal; at the tail so no line above moves.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod dialog;
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod toast; #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] pub mod notify; #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] pub mod notifypane; // NOTIFYPANE (B435): the per-app rules, the DND schedule, the alert sound. NOTIFY (B418, MACPARITY row 24): the stack, the Center, the bell's count — the toast's queue grows into it. Same-line fold, code before comment.
// BEZEL (B405, MACPARITY row 26): the brightness / volume bezel — a compositor draw (the toast's row), armed by the keys. Same gate as brightkeys; at the tail so no line above moves.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod bezel;
// PANICSCREEN (B406, MACPARITY row 37, R95): the plain panic screen, the panic log, the restart. At the tail so no line above moves.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub mod panicscreen;
// SETTINGSFILES (B407, R98): the Settings panel's `Stored in settings/<domain>` link and Quarry's Show Info pane for a settings file. Same gate as settings; at the tail so no line above moves.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod settingsfiles;
// APPEARANCE (B408, MACPARITY rows 21/22): Principia's `system.appearance.*` applied — Light/Dark, the accent, the highlight, one repaint. Same gate as settings; at the tail so no line above moves.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod appearance;
// LAUNCHER (B417, MACPARITY row 36): Cmd-Space — one field over programs, files, settings and math. x86 `wc` (the overlay row and the key door are x86's); at the tail so no line above moves.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub mod launcher;
// PLAYER (B419, MACPARITY row 30): the audio player window Quarry's `play` opener opens (transport, scrubber, volume). Same gate as fileview; at the tail so no line above moves.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod player;

/// NOTIFY (B418): post a notification from anywhere (a driver, the net stack, the panic marker) — QUEUE ONLY, no heap,
/// no `wm`; a no-op on a build without the notification module. `act` is a `postbox::ACT_*` code (0 = no button).
#[allow(unused_variables)]
pub fn notify(app: &[u8], title: &[u8], line: &[u8], label: &[u8], act: u8, arg: &[u8]) -> bool {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    return postbox::post_full(app, title, line, label, act, arg);
    #[allow(unreachable_code)]
    false
}
// STATUSTRAY (B426, MACPARITY row 3): the status items' menus (input, network, volume, battery, clock) through the SHARD dropdown's panel mode. Same gate as crystal/status; at the tail so no line above moves.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod statusmenu;
// XHCIMEDIA (B438): THE fn-row router both HID pumps call (F1/F2, F7–F9, F10–F12). Same gate as brightkeys; at the tail so no line above moves.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod fnrow;
// APPSWITCH (B428, MACPARITY row 10): Cmd-Tab cycles apps on one strip of icons. x86 `wc` (the key door and the overlay row are x86's, as LAUNCHER's); at the tail so no line above moves.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub mod appswitch;

// LIDSLEEP (B431): the lid read (MSLD, rung 0, knob `lidsleep`) and the backlight-only sleep. Same gate as backlight.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod lidsleep;
// DRAGDROP (B440, MACPARITY row 18): the WM drag session (rides PREFSUI's capture; Quarry and the dock participate). At the tail so no line above moves.
#[cfg(all(feature = "quarry", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
pub mod dnd;
// VIDEOPLAYER (B434, MACPARITY row 30): the Player's video job — Stria's fulfiller over demux_core + vp8_core + av1_core (UNAOS_VIDEO). x86 `wc` (the Player's window and the worker pool); at the tail so no line above moves.
#[cfg(all(target_arch = "x86_64", feature = "wc", feature = "videoplayer"))]
pub mod vplay; #[cfg(all(target_arch = "x86_64", feature = "wc", feature = "videoplayer"))] pub mod export; // NLE6EXPORT (rmbp-ledger B959): the editor's export on UnaOS (`nle export`), vplay's EDL job in its Encode sink; same gate as vplay. LINE-NEUTRAL append, code before the comment.
// SVCLATCH (B462, PERFREVIEW F8): the service passes' latches, a posted flag checked before the lock; `tests svclatch`. See video/svclatch.rs.
pub mod svclatch;
// GLASSKIT (B628): the glass's drawing kit — anti-aliased rounded rects, strokes, shadows, dithered gradients, circles, lines and the control set; `tests glasskit`. Same gate as dock; at the tail so no line above moves.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod draw;
// SOFTY (B629): the desktop's second LOOK (`video::softy`: the taskbar, Start, the chrome at the right) and its switch (`video::look`, Principia's `system.look`). Same gate as the dock; at the tail so no line above moves.
// LOOKSHIM: text.rs asks `look::is_softy()` on every build; without the desktop the answer is "no" (the plain `kernel8` verb, no PIDESK, was red: E0433 at text.rs:309).
#[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
pub mod look { #[inline] pub fn is_softy() -> bool { false } }
// ZOOM (B713): the screen magnifier — the panel composed unfiltered in a RAM frame `WRITER` points at, presented through a lens (x2/x3/x4) that follows the pointer or the focus. x86 `wc` (the compositor it sits under); at the tail so no line above moves.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub mod zoom;

#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod look; #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] pub mod softy; #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] pub mod perfhud; #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] pub mod lock; // AUTOLOCK (B712): the session lock (video/lock.rs) — the login screen's gate. LINE-NEUTRAL fold, code first. // PERFHUD (B710): the performance overlay (Win+F12, Settings > Accessibility > Show performance); the toggle on both desktop families, the glass half x86 `wc`. LINE-NEUTRAL fold, code first

#[cfg(feature = "dicc")] pub mod colour; // KERNEL-DISPLAY-ICC (LEDGER SR372): the panel's display transform (icc_core `DisplayTransform` from the EDID), the scanout copy filter's LAST stage (BP-video-25). Tail-appended so no line above moves

// WMCAP (SHELLPLAT "Elessar", SR10297): the desktop program's capability — holder record, pin, `SYS_SHELL`, the wake word.
// Compiled on every image (the spawn door's refusal and the -EACCES answer); the holder half is the desktop builds'.
pub mod wmcap;
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod elessarapp;
// POSTBOX (SHELLPLAT S3): the posts' queue, journal and actions, out of `notify` and `toast`.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub mod postbox;
