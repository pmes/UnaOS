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

//! WC-X86 — bring the window compositor up on the x86 panel path.
//!
//! [`super::wm`] has always been arch-neutral: it composites through the generic
//! [`super::FrameBuffer`] held in [`super::WRITER`], which on x86 already wraps the UEFI GOP
//! surface. What the x86 path lacked was not a compositor — it was an *activation*: nothing ever
//! created a window, so the table stayed empty and the pass had nothing to paint. This module is
//! that activation and nothing else. **It does not modify `wm` or `cursor` in any way**; every
//! pixel it puts on the panel goes through `wm`'s own public verbs.
//!
//! ### Where it runs, and why exactly there
//!
//! At the END of `kepler_display::takeover_display`, on the line after
//! [`super::fbcon::panel_console_resume`]. That seam is the first moment on the metal path where
//! the panel is settled: the takeover has repointed the scan-out, the calibration pattern has been
//! drawn, held and cleared, and the console has been re-homed on the real surface. Activating
//! *before* it would put windows on a surface the takeover is about to repoint — the compositor
//! would be fighting the takeover for the same pixels, and the takeover would win, silently.
//!
//! ### Console pixel ownership — RULED: the console is a WINDOW
//!
//! Peter has ruled (2026-07-26): console-becomes-a-window, not a reserved band. The provisional
//! band — a clamp on the console's row grid, with the compositor confined below it — is gone, and so
//! is the `panel_console_reserve_band` call that installed it. What replaces it is
//! [`super::fbcon::panel_console_window_open`]: the console allocates a cached-RAM surface, opens an
//! ordinary row in the window table over it, and paints its glyphs there. Z-order now does the job
//! the band was doing, which is the whole reason the band was only ever provisional.
//!
//! The console window is the only window this module creates. The SECOND window on the desktop is a
//! ring-3 PROCESS — see *The desktop's second window is a program* below — created later, by its own
//! `SYS_WIN_CREATE`, and therefore carrying the later `z`. The sitting shows two real windows, one of
//! which now has a pid.
//!
//! **It does NOT show occlusion between them, and an earlier draft of this doc claimed it did.** The
//! console is PINNED by `create_at` and the desktop app is not: it goes through the ordinary tiler,
//! which places a 128x128 surface at `(9,21)` on this panel. On the 2880x1800 bench panel the console
//! box spans x 783..2097 and the app's box spans x 8..778 — they miss by five pixels. Occlusion was
//! one of the two things the deleted demo window existed to demonstrate, and it is not demonstrated
//! any more. Deliberately NOT fixed by moving the app's row: `SPAWN-PLACE` exists because
//! create-then-move showed on the metal (s41) as a window that appears at the tiler's origin and
//! jumps, plus an abandoned box the move has to erase — re-introducing that to stage a screenshot
//! would be paying a real defect for a demonstration. Recorded as lost coverage instead.
//!
//! ### The desktop's second window is a PROGRAM (kernel-apps eviction, move #1)
//!
//! This module used to author a 96x64 calibration surface and open a kernel-owned window over it —
//! ~110 ring-0 lines that shipped on every boot. `STAT.ELF` is a ring-3 fixture of the same shape, it
//! is already staged on the DATA volume, and the x86 metal capture has it passing end-to-end 24
//! times. Peter's directive is that the apps in the kernel move into user space, and panel furniture
//! drawn by the kernel for a human to look at is an app by the boundary rule in the eviction survey.
//!
//! **What the eviction COSTS, named rather than glossed.** The deleted `paint_demo` was a calibration
//! target with four distinct diagnostic jobs, and `STAT.ELF` — which draws a pid and a frame counter
//! — replaces none of them one-for-one:
//!
//!   * *content extent vs the kernel-drawn border* — PARTLY covered. Any window's chrome is drawn by
//!     `wm` from its own constants, and the console window's `[wc-x] console-window … box=` line
//!     states the box arithmetic on the wire, so the relationship is checkable without a photograph.
//!   * *GOP channel-order survival* (the R/G/B bars) — **LOST.** Nothing else on the panel proves
//!     `put_pixel`'s per-layout re-encode by eye, and a swapped pair used to show instantly.
//!   * *isotropic nearest-neighbour upscale* (the diagonal) — **LOST as a visual check.** The app is
//!     still upscaled (128x128 at 6x here), so a gross stride error still deforms it, but there is no
//!     figure whose distortion is diagnostic.
//!   * *dropped/duplicated rows* (the single-pixel checkerboard) — **LOST as a visual check**, and
//!     this is the one with an instrumented replacement: `video/wcg.rs` checksums a surface at four
//!     moments around one blit, which asks the same question on the wire instead of on glass.
//!
//! Two of the four are genuinely gone and the eviction survey did not record it. That is a knowing
//! trade — ~110 ring-0 lines on every boot against two by-eye checks nobody has needed since the
//! panel path settled — and it is written here so it is a decision and not an accident.
//!
//! So the demo window is GONE and what replaces it is a launch. The launch cannot happen HERE:
//! [`activate`] runs mid-`takeover_display`, from inside PCI enumeration, where there is no FAT
//! volume (xHCI has not enumerated storage), no shell, and — on the SCHED-X86 split — no core yet
//! dispatching ring 3. What this module does at the seam is ARM the request and say so on the wire;
//! [`desktop_app_service`] performs it, from the device-service task, on the first pass where storage
//! is up. The two lines are deliberately distinct: `ARMED` says the compositor asked for its second
//! window, `LAUNCH`/`DECLINE` says what became of the request. Keeping the ARMED line is what
//! preserves the early-failure signal the kernel-drawn window used to give for free — a boot that
//! arms and never launches is now visibly a boot that lost its program, not a boot that lost its
//! compositor.
//!
//! Serial is unaffected by any of this: `serial_println!` still writes the UART on every line, and
//! the FTDI mirror the bench reads is unconditional in this build. The window is where the text is
//! *drawn*, not where it is *logged*.
//!
//! ### Damage-row present
//!
//! Not re-implemented here, and deliberately: `wm::composite` already presents by damage. It paints
//! only the outer boxes of the windows in its dirty set (closed upwards over occlusion), it stages
//! them in cached RAM and copies them out as full-width row runs, and it cleans exactly the row span
//! it touched via `FrameBuffer::flush_range`. Nothing about that is aarch64-specific — on x86 the
//! cache clean is the documented no-op and the row-run copy is the same code. The x86 present is
//! therefore already row-damaged; this module's contribution is to SAY SO on the wire
//! (`[wc-x] present ... rows=A..B`) so a bench photo can be checked against a row span rather than
//! against a claim.
//!
//! ### Front-buffer discipline
//!
//! This module authors NO window pixels at all any more — the calibration surface went with the demo
//! window, and the desktop's second window paints itself from ring 3. It performs no framebuffer
//! write of its own and reads the front buffer never — `wm` owns the panel writes and does them
//! through its staged path. There is no direct-front-buffer fallback in this file.
//!
//! The one exception, and its exact scope: [`activate_on`] clears the whole panel to
//! `wm::DESKTOP_BG` once, BEFORE the first window exists (see the DESKTOP-CLEAR comment there). At
//! that instant the compositor owns no pixels and no pass can be in flight, so the fill has no
//! second writer to tear against. From the moment the console window is created onward, this file
//! writes the framebuffer zero times.
//!
//! GOPIGNITEPIXEL (zenbook-ledger Z28) is the second write in that same pre-window instant, and only on the
//! GopBoot path: [`gop_ignite`] runs `gop_shot`, which paints five witness squares and reads them straight back
//! (`read_pixel`) BEFORE [`activate_on`] claims the panel; the clear (or the splash row) then covers them.
//!
//! ### SECOND-IGNITION (M-a) — one body, the surface named rather than assumed
//!
//! [`activate`] used to BE the activation. It is now a shim over [`activate_on`], which takes a
//! [`SurfaceDesc`] naming the scanout it is being asked to own. Nothing about the activation itself
//! moved: `activate_on` holds the former body verbatim, and `activate()` passes the descriptor for
//! the surface `WRITER` already carries — which on the Kepler path is, by identity, the surface the
//! takeover repointed the scan-out at (`kepler_display` locates the GOP framebuffer via
//! `fbcon::current_base()` and draws at that same address; it never re-seeds `WRITER`).
//!
//! The parameterisation is what a SECOND ignition point needs, and it needs nothing else: `wm`
//! re-reads `WRITER` live on every path it has and caches panel geometry nowhere, so "make `WRITER`
//! tell the truth before the call" is the whole of the surface question. M-a does not add that
//! second caller — there is still exactly one, in `kepler_display::takeover_display` — and it does
//! not implement the adoption of a foreign surface either: a descriptor that does not match the live
//! `WRITER` is DECLINED, fail-closed, because adopting one honestly also means re-pointing fbcon's
//! own handle and WC-typing the new aperture, and neither of those is in this milestone.

use super::wm;
use unaos_boot_info::FrameBufferInfo;

/// SECOND-IGNITION — who is asking the compositor to take a surface.
///
/// The vocabulary is fixed here rather than at the call site so the refusal line reads the same
/// whichever origin wins the latch. M-a constructs only `KeplerTakeover`.
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum Origin {
    /// The Kepler takeover seam — the one caller that exists today.
    KeplerTakeover,
    /// The iGPU scan-out, after a gmux switch. M-b's caller; named now so the latch's `owner=` /
    /// `requested=` witness has both words from the first boot that can print them.
    #[allow(dead_code)] // constructed by the M-b caller (drivers/gpu/igpu.rs), not by M-a.
    IgpuScanout,
    /// GOPIGNITE (zenbook-ledger Z10) — the post-PCI ignition on a GOP-only x86 machine (no takeover exists to call
    /// [`activate`]): the surface is the one the firmware's GOP left and `WRITER` already holds. See [`gop_ignite`].
    GopBoot,
}

/// [`ACTIVATED`]'s alphabet. Kept as plain `u32` constants rather than a `repr` on [`Origin`] so the
/// "nobody has activated yet" state is a value in the same space, not a second flag that can
/// disagree with the first.
const ORIGIN_NONE: u32 = 0;
const ORIGIN_KEPLER: u32 = 1;
const ORIGIN_IGPU: u32 = 2;
const ORIGIN_GOP: u32 = 3;

impl Origin {
    const fn code(self) -> u32 {
        match self {
            Origin::KeplerTakeover => ORIGIN_KEPLER,
            Origin::IgpuScanout => ORIGIN_IGPU,
            Origin::GopBoot => ORIGIN_GOP,
        }
    }
    const fn name(self) -> &'static str {
        origin_name(self.code())
    }
}

const fn origin_name(code: u32) -> &'static str {
    match code {
        ORIGIN_KEPLER => "kepler",
        ORIGIN_IGPU => "igpu",
        ORIGIN_GOP => "gop",
        _ => "none",
    }
}

/// SECOND-IGNITION — the scan-out the compositor is being asked to own.
///
/// Every field is a fact about the SURFACE, never about the GPU that owns it: `wm` composites
/// through the generic [`super::FrameBuffer`] and asks nothing else. `origin` is carried only so the
/// witness lines can name who claimed the compositor.
pub struct SurfaceDesc {
    /// CPU-visible (identity-mapped) base of the scan-out.
    pub base: usize,
    /// Byte length of the scan-out aperture.
    pub len: usize,
    /// Width/height/stride(px)/bpp/format, as [`super::FrameBuffer`] addresses them.
    pub info: FrameBufferInfo,
    /// Who is asking.
    pub origin: Origin,
}

impl SurfaceDesc {
    /// The surface [`super::WRITER`] already describes.
    ///
    /// A SNAPSHOT: it reads the handle and re-initialises nothing, so `activate()` built on it is a
    /// pure no-op wrapper around the body that has always run. This is the whole reason the Kepler
    /// path is unchanged by M-a.
    pub fn from_writer(origin: Origin) -> Self {
        let fb = *super::WRITER.lock();
        Self { base: fb.base(), len: fb.len(), info: fb.info(), origin }
    }

    /// Is this descriptor the surface `WRITER` is live on right now?
    ///
    /// Compared field by field rather than by base alone: a same-base surface with a different
    /// stride or bpp is a different surface for every purpose `wm` has, and the stride unit is
    /// exactly the class of mistake this comparison exists to catch.
    fn is_live(&self) -> bool {
        let fb = *super::WRITER.lock();
        let i = fb.info();
        fb.base() == self.base
            && fb.len() == self.len
            && i.width == self.info.width
            && i.height == self.info.height
            && i.stride == self.info.stride
            && i.bytes_per_pixel == self.info.bytes_per_pixel
    }
}

/// ACTIVATE-ONCE — the origin that owns the compositor, or [`ORIGIN_NONE`].
///
/// This REPLACED a re-entry guard (`DEMO_WIN`) that was stored LATE — after the desktop clear, the
/// console window and the demo window — so every DECLINE path returned with it still clear. With one
/// caller that was harmless; with two it is a hole a second entry walks straight through, running a
/// second full-panel `fill_screen` over a live compositor (the exact "second writer" this module's
/// front-buffer law forbids) and then finding `panel_console_window_open` hand back the EXISTING
/// console window against the new geometry.
///
/// So the latch is claimed at the TOP and RELEASED on every decline: a genuinely-failed first
/// attempt must not permanently kill the compositor for the other origin, while a SUCCESSFUL first
/// attempt is final and the second caller is refused with one line.
///
/// ⚠ RESIDUAL, named rather than hidden — and NARROWED to one path by the kernel-apps eviction. The
/// hole is a decline reached AFTER the desktop clear, because the release then hands the next origin
/// an entry that would clear the panel underneath a live console window. There used to be three such
/// paths; deleting the demo window deleted two of them (`geometry-unavailable` and `create-failed`,
/// both of which were the demo's own `spawn_geometry`/`create_at`), and the arming that replaced them
/// cannot fail. **The one that remains is `console-window-declined`** — and it is the least harmful
/// of the three, because it fires when the window table itself refused the console, at which point
/// the compositor owns no window and has nothing to protect. A second caller must still not retry
/// past a post-console decline; the `latch=released` on the line is what tells it which decline it
/// was.
static ACTIVATED: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(ORIGIN_NONE);

/// SHELLNOTDESK — has the crispy desktop compositor taken the panel?
///
/// True from the instant [`activate_on`] claims the compositor (and stays true — the claim is never
/// released on the SUCCESS path; a late decline releases it, at which point there is no desktop) to
/// the end of the boot. It is the render service's signal that **the crispy scene owns the backdrop
/// and the text shell is no longer the desktop**: on x86-`wc` the desktop layer paints the scene, not
/// the console, once this reads true.
///
/// A plain load of [`ACTIVATED`], not a second flag: unlike [`DESKTOP_APP_ARMED`] (which must survive
/// a post-console decline that releases the latch) the backdrop question wants exactly what the latch
/// says right now — if the compositor disowned the panel, the shell IS still the desktop and should
/// keep painting it. Cheap enough to read every frame.
pub fn is_active() -> bool {
    ACTIVATED.load(core::sync::atomic::Ordering::Acquire) != ORIGIN_NONE
}

/// DESKTOP-APP — the program that IS the desktop's second window, by its 8.3 name in the root of the
/// volume `crate::fs::fat::mount()` binds (on x86 always the USB mass-storage DATA volume — the ESP
/// the firmware booted is unreachable after `ExitBootServices`, so `target/x86_64_data/` is the tree
/// that has to carry it).
///
/// Spelled in the on-disk 8.3 case, and the match is case-insensitive regardless: `DirEntry::eq_name`
/// compares with `eq_ignore_ascii_case` against the short name and the long name alike, so this
/// constant would resolve `stat.elf` as readily. Uppercase is used because it is what the directory
/// literally holds and what every other witness line in the tree quotes.
const DESKTOP_APP: &str = "STAT.ELF";

/// DESKTOP-APP — has [`activate_on`] asked for the desktop's second window yet?
///
/// The whole of the deferral. `activate_on` cannot launch a program (no FAT volume, no ELF loader
/// reachable from inside PCI enumeration, and on the SCHED-X86 split no core dispatching ring 3 yet),
/// so it sets this and prints one line; [`desktop_app_service`] watches it from the device-service
/// task and performs the launch on the first pass where storage is up.
///
/// Deliberately a SECOND flag rather than a read of [`ACTIVATED`]: the latch is RELEASED on every
/// decline path, so a boot whose activation failed late would otherwise look identical to a boot that
/// never ran the seam, and the service task would launch a window onto a desktop the compositor had
/// disowned. This is set exactly once, at the end of a SUCCESSFUL activation, and never cleared.
static DESKTOP_APP_ARMED: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// DESKTOP-APP — how long [`desktop_app_service`] waits for a block device before giving up OUT LOUD.
///
/// Generous against this bench: the deferred SCSI bring-up behind `service_storage` can run for
/// seconds after xHCI enumeration, and refusing early would turn a slow stick into a missing one.
/// The number matters far less than the fact that the wait TERMINATES in a line rather than in
/// silence — see the bounded-wait note in `desktop_app_service`.
const STORAGE_WAIT_MS: u64 = 30_000;

/// DESKTOP-APP — `ticks()` at the first service pass that found no block device, or `0` for "the
/// wait has not started". Written and read only by the single pinned service task, hence `Relaxed`.
static WAIT_SINCE_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

// DMG-REFUSE HOLD — DELETED (STARTHOLD, 2026-09-22), with `DMG_HOLD_MS = 15_000` and
// `DMG_HOLD_SINCE_MS`. It capped how long this launch deferred to the refusal witness, and flight 11
// measured what the cap bought: the hold began at 28.064s, expired at 43.069s (`waited=15005ms
// threshold=15000ms`), the launch took row 0 at 43.077s — and the witness did not enter until
// 48.074s, FIVE SECONDS LATER, found `occupied=0x01` and printed `refusal witness NOT RUN`. The full
// 15s was paid AND the witness was lost. It could not have gone otherwise: the DMG launcher is the
// TAIL of the witness ladder, whose own bounded sub-waits (U6BX 10s + U8x 5+2s + WINX-7 10s, plus
// DMG's own 5s + 10s) sum well past 15s, so the cap was smaller than the bound of the signal it
// waited on and had to expire on exactly the boots that needed it. And no QEMU leg ever ran it:
// `activate` needs the Kepler takeover, so `DESKTOP_APP_ARMED` is false on every `./arroyo test`
// boot and this hold had zero CI coverage for its whole life. A clock cannot decide which of two
// tenants takes row 0. The desktop is the product; the fixture is the guest; the ordering, if it is
// wanted, is the FIXTURE's to take. See `desktop_app_service` — it REPORTS and gates on nothing.

/// Gap in panel pixels between a pinned window's outer box and the panel edge. Matches `wm`'s own
/// tiling gap in spirit. Witness-only since the demo window went to ring 3 — the MOVE-VACATE probe is
/// the last thing in this file that pins its own geometry.
#[cfg(feature = "witness")]
const EDGE_GAP: usize = 8;

/// WC-X86 — activate the compositor on the x86 panel, on whatever surface [`super::WRITER`] already
/// describes. Unchanged signature, unchanged meaning; idempotent, a second call is a no-op.
///
/// This is the Kepler-takeover call site's entry point and it is a SHIM: the descriptor it builds is
/// a snapshot of the live `WRITER`, so the reconciliation step inside [`activate_on`] can only take
/// its already-live branch and the body that runs is the body that has always run.
pub fn activate() {
    activate_on(SurfaceDesc::from_writer(Origin::KeplerTakeover));
}

/// WC-X86 — THE activation body, on a NAMED surface. One per boot, first origin wins.
///
/// Fail-closed at every step. A panel that is not ready, a console that will not yield its band, a
/// window table that will not take a row — each returns after saying which one it was, and each
/// leaves the panel exactly as the takeover left it. There is no path here that half-activates.
///
/// ### FALSIFIABLE PREDICTION (M-a, written before the boot that tests it)
///
/// M-a is a refactor with a witness, and its claim is that it changes NOTHING on a Kepler boot. On
/// `UNAOS_WC=1 UNAOS_KEPLER=1 UNAOS_KEPLER_TAKEOVER=1`, the `[wc-x]` block of the serial log is
/// line-for-line identical to the pre-change boot **except for exactly one added line**,
/// `[wc-x] surface adopt SKIP (already live)`, printed directly before `[wc-x] desktop-clear`.
/// No `REFUSE` line appears — there is still exactly one caller, so nothing can lose the latch — and
/// no `DECLINE … latch=released` line appears either. `kepler=` in the GPACE line moves by < 5 ms;
/// the prologue is two atomics and two `WRITER` reads and must not be measurable above that.
///
/// Any other diff falsifies M-a: a reordered line, a second `desktop-clear`, a changed
/// `console-window` geometry, a `REFUSE` (something double-calls), or a `DECLINE
/// reason=surface-adopt-not-implemented` (the snapshot and the live handle disagreed, which for a
/// shim over the same lock would mean `WRITER` is being re-seeded under us between the two reads).
pub fn activate_on(desc: SurfaceDesc) {
    use core::sync::atomic::Ordering;

    // ACTIVATE-ONCE — claim the compositor BEFORE touching anything, release it on every decline.
    // The claim has to be first: everything below this line is a step that a second entrant would
    // repeat, and the first of them (the desktop clear) is a full-panel front-buffer write.
    if let Err(owner) = ACTIVATED.compare_exchange(
        ORIGIN_NONE,
        desc.origin.code(),
        Ordering::AcqRel,
        Ordering::Acquire,
    ) {
        serial_println!(
            "[wc-x] activate REFUSE reason=already-active owner={} requested={} panel={}x{}",
            origin_name(owner),
            desc.origin.name(),
            desc.info.width,
            desc.info.height
        );
        return;
    }

    // The panel, as the compositor will see it. Read through the same `WRITER` handle `wm` uses, so
    // the geometry the band is computed from is the geometry the windows are placed against.
    let (pw, ph) = {
        let fb = *super::WRITER.lock();
        if !fb.is_ready() {
            ACTIVATED.store(ORIGIN_NONE, Ordering::Release);
            crate::census_println!("[wc-x] activate DECLINE reason=fb-not-ready latch=released");
            return;
        }
        let i = fb.info();
        (i.width, i.height)
    };

    // SURFACE RECONCILIATION — the ONE place a surface swap would happen, and in M-a it does not.
    //
    // `wm` reads `WRITER` live everywhere and caches panel geometry nowhere, so the entire surface
    // question is "does `WRITER` already tell the truth about the scan-out we were handed". On the
    // Kepler path it does, by identity: the takeover locates the GOP framebuffer, draws its
    // calibration pattern at that same address and keeps the scan-out there, and `WRITER` was seeded
    // from that same `BootInfo` triple — so the answer is yes on every boot, and this says so.
    //
    // The other branch is a REFUSAL, not a swap, and deliberately: adopting a foreign surface
    // honestly means re-pointing fbcon's own handle too (`panel_console_window_open` reads
    // `c.fb.info()`, a second and independent geometry source) and WC-typing the new aperture (the
    // framebuffer WC latch is a consumed one-shot — a new aperture comes up UNCACHED, which is the
    // GR15 defect by construction, 8.7–9.1x on the present path). Neither belongs to this milestone,
    // and a swap that skipped them would be the kind of half-activation the rest of this function
    // refuses to perform.
    if desc.is_live() {
        crate::census_println!("[wc-x] surface adopt SKIP (already live)");
    } else {
        ACTIVATED.store(ORIGIN_NONE, Ordering::Release);
        crate::census_println!(
            "[wc-x] activate DECLINE reason=surface-adopt-not-implemented origin={} want=base={:#x} len={} {}x{} stride={} bpp={} latch=released",
            desc.origin.name(),
            desc.base,
            desc.len,
            desc.info.width,
            desc.info.height,
            desc.info.stride,
            desc.info.bytes_per_pixel
        );
        return;
    }

    // WC-X DESKTOP-CLEAR — paint the whole panel to the desktop colour ONCE, here.
    //
    // Observed on the metal (s40 rMBP photo): everything painted to the panel BEFORE activation
    // stays on glass forever — stray direct-painted fbcon rows across the top, and the pale
    // rectangle top-left that kepler's display probe leaves behind. The compositor is not at fault
    // and cannot fix it from inside a pass: `composite` paints its windows' boxes and `erase` paints
    // boxes windows have vacated. Neither has any claim on panel pixels the window layer has never
    // owned, so the pre-activation residue is outside every damage box there is.
    //
    // Why a DIRECT fill and not a staged one: `wm` exposes no full-panel erase or desktop-repaint
    // verb (`erase` is private and box-scoped; `repaint` only re-damages existing window rows), and
    // the WC-J reclaim path is likewise reached only through a window vacating a box. Rather than
    // widen `wm`'s surface for a one-shot, this is the single case where a direct front-buffer write
    // is sound: it runs BEFORE the first window exists, so the compositor owns no pixels at this
    // instant, `STAGE` has no pass to collide with, and there is no second writer to tear against.
    // The no-direct-writes law protects compositor-owned pixels from a second writer; there are no
    // compositor-owned pixels yet. After the console window is created below, this file writes the
    // framebuffer zero times, exactly as its module docs claim.
    //
    // CURSOR-1's bracket applies here for the same reason it applies to `erase`: if the sprite is on
    // the panel, the fill would paint over it and its save-under would later restore pre-clear pixels
    // as a stale patch. Take it off first; the first composite below puts it back.
    crate::splash::hold_prepare(); // SPLASHX86: render the splash into RAM BEFORE the glass is cleared (bare-glass time = the minting below, not the ray march)
    {
        super::cursor::undraw();
        let fb = *super::WRITER.lock();
        if !crate::splash::glass_held() { fb.fill_screen(wm::DESKTOP_BG); } // SPLASH2 M2: the takeover already blitted the splash — no DESKTOP_BG flash under it
        fb.flush_all();
    }
    super::wcpar::start(); #[cfg(all(target_arch = "x86_64", feature = "nvidia-kepler-vblank"))] crate::drivers::gpu::kepler_vblank::pump_spawn_once(); // KVBLANK6 — task context; WCPAR — band workers exist before the first composite; prints `[wcpar] pool=`
    super::blitter::ignite(); // KCOMP (B321): pick the blitter in task context, beside the band workers; prints `[wc] blitter=<cpu|gpu> reason=…` once
    crate::splash::hold_open(); // SPLASHX86: the splash row goes up NOW — above every window minted below, until `users::stage_publish` releases it
    crate::census_println!(
        "[wc-x] desktop-clear panel={}x{} bg={:08X}",
        pw,
        ph,
        wm::DESKTOP_BG
    );

    // WC-BBSYNC — the glass is now `DESKTOP_BG`; make the DESKTOP LAYER agree with it.
    //
    // The desktop layer is `screen::Screen`, and at this instant it does not exist: this seam runs
    // from inside PCI enumeration (`kepler::init` -> `takeover_display`), and `kernel_main` does not
    // build the GUI loop's `Screen` until far below. A `Screen` built after a takeover allocates its
    // back store zeroed and arms FULL-PANEL damage, so the desktop layer would come up holding BLACK
    // over a panel this fill just made `DESKTOP_BG`, with the damage to ship that black already set —
    // the same shape as the s41 ghost-box finding, where the desktop repaints an unoccluded box from
    // content that predates it. (On the nominal path the shell console's first full clear happens to
    // use the same number and lands before the first present, so the black does not currently reach
    // the glass. That is a coincidence between two independently-declared constants, not a guarantee.)
    //
    // So this records the colour rather than filling a buffer: the desktop layer adopts it when it is
    // constructed and reports `[wc-x] backbuffer resync WxH` on the wire there. The colour source is
    // `wm::DESKTOP_BG` — the same constant the fill above used — and no new one is invented. The
    // adoption is a back-buffer (cached RAM) fill; nothing reads the panel back.
    super::screen::adopt_desktop_bg(wm::DESKTOP_BG);
    crate::census_println!(
        "[wc-x] backbuffer resync ARMED bg={:08X} (desktop layer not yet constructed)",
        wm::DESKTOP_BG
    );

    // CONSOLEWIN — **THE PANEL MUST BE ABLE TO HOST THE CONSOLE'S WAY BACK, OR IT GETS NO WINDOW.**
    //
    // The console window carries a MINIMISE disc (`wm::ctrls_for`), and the only route back from
    // that park is the dock: x86's `focus_ring_apps` filters the reserved kernel band out of the
    // `<TAB>` rotation, so a parked console is not in the focus ring at all. `wm::minimise`'s
    // standing precondition is that a control which hides a window with no way back is worse than
    // an inert one — so the disc may only be painted on a panel where the dock is guaranteed to
    // exist.
    //
    // It is not guaranteed by geometry alone. `dock::Layout::for_panel` returns `None` when the
    // strip will not fit, and the strip's width grows with the number of dock-addressable rows, so
    // the binding case is the WORST one — `MAX_WINDOWS` rows, the label already shrunk to a single
    // glyph. Below that width there is a live sequence with no way out: park the console, then open
    // enough windows that the dock cannot lay out, and the console is off the glass for the rest of
    // the boot with no affordance anywhere that restores it.
    //
    // Asserted HERE, once, at the seam that mints the row — rather than at the minimise disc, which
    // runs at frame rate and would have to answer "is the dock currently drawable" per pass, and
    // rather than by making `ctrls_for` panel-aware (it is `const` and takes only the row; a cluster
    // that appeared and vanished with the window COUNT would be a worse affordance than either
    // answer). The decline is total: no console window, so no minimise disc, so nothing to strand —
    // the console keeps the pre-window presentation it has at this point in the boot, which is the
    // same outcome as every other `[wc-x] console-window DECLINE` arm.
    //
    // `MAX_WINDOWS` is the count and not the live one deliberately: the check must hold for every
    // table state the boot can reach, not for the empty table it happens to be run against.
    if super::dock::Layout::for_panel(super::wincap::dock_rows(pw, ph), pw, ph).is_none() {
        ACTIVATED.store(ORIGIN_NONE, Ordering::Release);
        crate::census_println!(
            "[wc-x] activate DECLINE reason=dock-cannot-host-full-strip panel={}x{} rows={} \
             (the console's minimise disc would have no way back) latch=released",
            pw, ph, super::wincap::dock_rows(pw, ph)
        );
        return;
    }

    // RULED — the console becomes a window. Opened FIRST, so the desktop app launched below carries
    // the higher z when its own `SYS_WIN_CREATE` lands.
    // Its own witness lines (`[wc-x] console-window …`) report the geometry and the panic fallback.
    // INSTALLBARE (rmbp-ledger B364, R86): NOTHING is constructed but the setter / the login dialog until the boot's phase is
    // Desktop — no console window, no bar (the taskbar's shadow Peter saw both times was these two, painted and swept). fbcon
    // stops writing the panel (`detach`: the compositor alone owns the glass), and nothing is owed: the first
    // login (`close_into_session`) BUILDS the desktop (`desktopbuild::build`, R93); console and shell are the user's to open (R88).
    let bare = !crate::boot::desktop();
    if bare {
        super::fbcon::detach_bare(); // LOGINFURN (R88): the detach that lets a LATER console window take glyphs (flight 23: the console opened blank)
        serial_println!("[wc-x] activate bare phase={} console=none bar=none (R93: nothing of the desktop exists; it is built at login)", crate::boot::phase().word());
    }
    let cwin = if bare { wm::WIN_NONE } else { super::fbcon::panel_console_window_open() };
    if cwin == wm::WIN_NONE && !bare {
        ACTIVATED.store(ORIGIN_NONE, Ordering::Release);
        crate::census_println!("[wc-x] activate DECLINE reason=console-window-declined latch=released");
        return;
    }
    crate::census_println!("[wc-x] activate panel={}x{} console_win={}", pw, ph, cwin);

    // SHELLDESK — **THE DESKTOP SHELL ASKS FOR ITS MENU BAR. This is the seam that means
    // "desktop-ready" on x86.**
    //
    // Peter, metal Boot A: *"i cannot see the menu because a shell is still posing as the desktop"*.
    // The bar was built as a default-off TENANT (`video::menubar` — "we will not always have a menu
    // bar"), and the tenancy was never claimed: every `set_enabled(true)` in the tree was a FIXTURE's
    // (`menubar::selftest`'s legs 3-4 and its MENUBAR-OCC probe, `crystal::selftest`), and each one
    // restored the flag before it returned. A bar nothing enables is a bar the operator cannot see,
    // however correct its geometry.
    //
    // Here, and not in `main.rs`'s render service or in `menubar`'s initialiser, for two reasons.
    // The first is ownership: turning the bar on is a SHELL's decision, and this function is where
    // the crispy desktop shell is brought up — a spatial shell that never runs this seam never gets a
    // bar, which is the whole point of the tenancy. The second is ordering: everything the bar draws
    // from (the panel geometry, the compositor, the window table it reads the focused caption out of)
    // is live by this line, and every DECLINE arm above returns before it, so a boot that failed to
    // bring the compositor up does not end with a strip on the glass and nothing beneath it.
    //
    // The bar's own witness (`[menubar] rollup …`) reports what it then paints; this line is the
    // decision, so a capture separates "the shell never asked" from "the shell asked and the bar
    // declined the panel" (`geometry` answers `None` below its floors, and says so there).
    let bar_was = if bare { false } else { super::menubar::set_enabled(true) }; // DESKTOPBUILT (R93): a bare activation builds no bar — `desktopbuild::build` at login does
    crate::census_println!(
        "[wc-x] menubar ENABLED panel={}x{} rect={:?} was={} (the desktop scene owns the top of the glass)",
        pw,
        ph,
        super::menubar::strip_rect(pw, ph),
        bar_was
    );

    // SHELLDESK REVIEW — **AND COMPOSITE, HERE, SO THE ROWS THE ENABLE JUST TOOK ARE PAINTED.**
    //
    // The enable has an immediate side effect on the DESKTOP layer: from this instant
    // `Screen::present_background` subtracts the bar's rect, so those 34 rows stop being desktop
    // pixels and only `strip::compose_all` — which runs from a COMPOSITE — can put anything in them.
    // Until one runs, the band holds whatever the pre-enable glass held and nothing is coming to
    // replace it.
    //
    // The arc's own residual argued this was bounded by "the console window's own `create`, which
    // composites". It is not: `panel_console_window_open` ran ABOVE this line, so that composite is
    // already spent, and the window it made is fbcon's `KERNEL_OWNER_CONSOLE` row — a FROZEN BOOT-LOG
    // SNAPSHOT for the rest of the boot (see `arch::x86_64::syscall`'s `<F9>` note), which never
    // damages again. `wm::service_damage` returns WITHOUT compositing when no row is dirty, so on a
    // boot whose desktop app does not land and whose operator does not move the mouse there is no
    // composite after this point at all: the bar would be enabled, its rows withheld from the desktop,
    // and the bar never painted — the arc's exact symptom, reached by a new route.
    //
    // One pass, at the seam, closes it. Same call `wm::create` made two statements above, in the same
    // context and on the same lock discipline, so this is a repetition of a proven-safe step rather
    // than a new one; it is also the pass that makes the residual's "bounded by the next composite"
    // true by construction instead of by hope. Costs one composite on a table holding one row.
    wm::composite();
    // MENUFIRST — **READ the fact, do not print your own control flow.** This line said `PAINTED`
    // unconditionally: it was a statement that `wm::composite()` had been CALLED, dressed as a
    // statement that the bar was on the glass. `menubar::owns_pixels` exists for exactly this
    // question (BRINGUP-PAINT, PA41 — its own doc names this seam), and the aarch64 twin
    // `desktop_firmware::activate` has always read it back; the x86 seam never did, so a boot whose
    // `strip::paint` declined (contended scratch, a surface not yet `word4`) would print `PAINTED`
    // over 34 rows the desktop layer had already stopped owning and nothing had filled. Flight 11
    // did paint — `[27617ms] [strip] rollup tenant=menubar … paints=1 paint_px=97920 … -> CLEAN`,
    // 2880 x 34 — so this reading is `PAINTED` on that capture too and the wire shape is unchanged
    // where the claim was true. The bar's own `[menubar] first-paint` line carries what was IN it.
    //
    // ⛔ **AND THE RETRY, WHICH IS THIS SEAM'S HALF OF A HOLE THE PI SEAT HAS ALREADY CLOSED.**
    // `desktop_firmware::activate` (`:337-347`) reads the same accessor and re-runs the composite
    // when it answers `false`, and its comment names the reason in PA41's own words: `strip::paint`
    // declines the pass without touching a pixel on a contended `SCRATCH` (the dock is tenant #1 and
    // takes the same scratch in the same pass) or a surface not yet `word4`; `menubar::compose` then
    // returns `false` with its slot untouched; and the bar is left ENABLED — so
    // `screen::present_background` is ALREADY subtracting its rows from every desktop present — with
    // nothing on the glass and no damage condition able to notice. On the quiet desktop this seam
    // exists to serve, that is a bar invisible for the rest of the boot. PA41's metal reading of it
    // is a bar that *"came up INCOMPLETE"* and filled in only under pointer activity.
    //
    // That fix landed on aarch64 and the x86 twin never took it, which is precisely the parity
    // defect MENUBAR-OCC-PAR states the general form of ("an instrument present on one chip only is
    // the defect this instrument reports"). One re-run discharges it, `owns_pixels` is the same
    // packed load `compose` acts on so the retry runs iff the first pass did not land, and
    // `wm::composite()` on the line above is the proof that a second call here is safe in this
    // context and on this lock discipline. Flight 11's first pass DID land, so on that capture this
    // arm does not fire and `retried=false`.
    let repainted = if super::menubar::enabled() && !super::menubar::owns_pixels() {
        wm::composite();
        true
    } else {
        false
    };
    crate::census_println!(
        "[wc-x] menubar {} owns_pixels={} retried={} (composite at the enable seam, read back rather than assumed)",
        if super::menubar::owns_pixels() { "PAINTED" } else { "NOT-PAINTED" },
        super::menubar::owns_pixels(),
        repainted
    );

    // DESKTOP-APP — ARM the desktop's second window. It is a PROGRAM now, so it cannot be opened
    // from here; see the module docs for why this seam is structurally too early for a launch, and
    // [`desktop_app_service`] for the pass that performs it.
    //
    // Set AFTER the console window, i.e. only on a fully successful activation: every decline above
    // returns with this still clear, so the service task cannot put a window on a desktop the
    // compositor released.
    DESKTOP_APP_ARMED.store(true, Ordering::Release);
    crate::census_println!(
        "[wc-x] desktop-app ARMED name=/{} (deferred to the device-service pass — no FAT volume or ELF loader at this seam)",
        DESKTOP_APP
    );

    #[cfg(feature = "witness")]
    move_vacate_register(); // TESTFIX3 (R80): the probe runs under `tests movevacate`, never here — at this seam the splash hold covers the glass (FLIGHT 19: `painted=false desktop=0/5 stale=0/5` on all four boots)

    // INSTGUI — the graphical installer dialog, in front of everything (created last = top z).
    // Double-gated: `wc` (this module) AND `instgui` (`UNAOS_INSTGUI=1`).
    #[cfg(feature = "instgui")]
    super::instgui::open();
}

/// DESKTOP-APP — perform the deferred launch of the desktop's second window. **One shot per boot**,
/// and a no-op on every pass but one.
///
/// ### Where this must be called from, and why it is not a choice
///
/// From `x86_usb_pump`, the SCHED-X86 DEVICE-SERVICE task, beside `fat::probe_once`. Three
/// constraints pick that site and together they leave no other:
///
///  1. **It reads the FAT volume**, and a FAT read takes `XHCI_CONTROLLER` — a raw `crate::sync::Mutex`.
///     `main.rs`'s placement rule is explicit that no xHCI taker may be added to the RENDER core, so
///     the render/shell task is out; the service core is where the xHCI takers live.
///  2. **It spawns a ring-3 task**, and `spawn_user_image_bg` places it on `bg_place_cpu()` = the
///     CALLER's core. That is only correct from a context that is itself dispatching. The BSP's
///     inline GUI loop never enters the scheduler — the exact defect SCHED-X86 named, where two BGRUN
///     spawns produced zero `SYS_WIN_CREATE` — so the call must come from a scheduled task, and this
///     task is one. Nothing here fires on the inline-loop fallback, and that is deliberate rather
///     than an omission: a launch there would be a job that never runs.
///  3. **It must WAIT for storage.** The seam that arms it runs during PCI enumeration, long before
///     xHCI has enumerated a mass-storage device. A service pass repeats, so "not yet" costs one
///     atomic load and the launch lands on the first pass that can serve it.
///
/// ### Failure is one line and boot continues
///
/// Every exit after the storage gate prints exactly one `[wc-x] desktop-app …` line naming the
/// reason, and the one-shot is consumed either way — a volume with no `STAT.ELF` refuses once, not
/// once per millisecond. Nothing else about the boot changes: the compositor, the console window and
/// the desktop are already up, and the panel simply carries one window instead of two.
pub fn desktop_app_service() {
    use core::sync::atomic::Ordering;
    static DONE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

    // WPACE-PANEL — the present pacer's tail drain rides this pass, for PAYGO-TERM's exact reason:
    // this is the `wc`-gated body the ~1 kHz device-service task calls on EVERY pass (the one-shot
    // below early-returns; this must run ahead of it), and a coalesced present whose stream stopped
    // needs a taker that is not a present. One relaxed load per pass when nothing is pending; a due
    // drain is an ordinary unmasked composite, the same call `service_damage` and the paygo taker
    // already make from this lane. See `wm::pace_service`.
    super::wm::pace_service(); #[cfg(all(target_arch = "x86_64", feature = "facet"))] super::wm::svc_redrive(); // SVCREDRIVE (B859): a COMP_PENDING left by a one-pass holder is re-driven by this lane's own drain present, before the idle seat could carry it (wm.rs tail). LINE-NEUTRAL fold, code first.
    crate::splash::hold_service(); #[cfg(all(target_arch = "x86_64", feature = "facet"))] super::wm::desktop::shimmer_idle(); // SPLASHX86: the 5 s bound on the boot splash hold. SHIMMERIDLE (B663): the idle desktop's twinkle — at most one tick per 33 ms, only when the gate is free and nothing is owed, never under reduce motion or the hold (desktop.rs `shimmer_idle`). ⚠ LINE-NEUTRAL append, code before this line's first `//`
    #[cfg(all(target_arch = "x86_64", feature = "wc"))] super::dock::dockpin_service(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] super::desktopbuild::service(); // DESKTOPBUILT (B387): the desktop's build at login, its first paint's read-back, the battery follow. DOCKPIN — the owed `<home>/.dock` load (login) and save (a Keep/Remove press), VFS work that cannot run in the click router.
    #[cfg(all(target_arch = "x86_64", feature = "wc"))] crate::fs::assoc::service(); #[cfg(all(target_arch = "x86_64", feature = "wc", feature = "quarry"))] super::dnd::service(); // FILETYPES (B423): the registry `login ok` owes, built off the click path

    // MENUSTAT — the desktop STATUS MODEL's poll, here and for `pace_service`'s reason: this is the
    // `wc`-gated body the ~1 kHz device-service task calls on EVERY pass, and it must run AHEAD of
    // the one-shot below, which early-returns on every boot that never armed a desktop app.
    //
    // ### Why this task and not another
    //
    // The poll can spend six bounded SMC transactions (~200 µs each on the 2012 rMBP — the
    // measurement is in `drivers/smc.rs`'s MENUSTAT block). Two placements are therefore excluded
    // outright. It may not run from `strip::compose_all`, which is MASKED and is where the menu bar
    // itself runs — the WEDGE-8 rule. And it may not go on the RENDER core, which is `main.rs`'s
    // standing placement rule for anything that can wait on a device. The device-service task is
    // where the port-I/O takers already live (`fat::probe_once`, `service_ehci_hid`, and the
    // battery ACCOUNTANT `smc::battery::refresh_if_due` in `main.rs`'s own body for this task), so
    // the status poll is a peer of the calls beside it rather than a new kind of thing.
    //
    // ### Why it is not inside the ARMED gate below
    //
    // The bar is a tenant of the desktop shell and the shell is what enables it — but the shell
    // does that in `activate`, which has already run by the time anything arms the desktop APP.
    // Gating the poll on `DESKTOP_APP_ARMED` would tie the status item's liveness to whether a
    // `STAT.ELF` was found on a stick, which is an unrelated fact about storage.
    //
    // It self-throttles to `status::POLL_MS` (10 s) and costs one clock read and one relaxed load on
    // the ~999 passes in between. The FIRST pass finds `LAST_POLL_MS == 0` and sweeps immediately,
    // so the item is resolved before the bar reaches the glass rather than ten seconds after.
    super::status::poll(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] super::brightkeys::service(); crate::drivers::ec::qevent_service(); // ZENBOOKECQEVENTS (zenbook-ledger Z30): the EC `_Qxx` drain, self-throttled to the battery sweep's 10 s, silent off `hw::gate(Probe::Ec)` (drivers/ec.rs tail); LINE-NEUTRAL, code before the first `//`. BRIGHTKEYS — applies a pending backlight step (gmux port I/O belongs on this pass, not in the decoder). ⚠ SAME-LINE fold.
    super::status::poll(); super::status::tray_publish(); super::powerui::lowbat_service(); #[cfg(feature = "wc")] super::dock::lp_service(crate::arch::ms()); // DOCKRUN — 600 ms hold on a running dock tile opens its menu.

    // Not armed = the activation never completed. Cheapest test first, and it is the one that is
    // false on every boot without the Kepler takeover.
    if !DESKTOP_APP_ARMED.load(Ordering::Acquire) {
        return;
    }
    if DONE.load(Ordering::Relaxed) {
        return;
    }
    if crate::loginfurn::stat_held() { DONE.store(true, Ordering::Relaxed); return; } // LOGINFURN (R88): on a `login` build nothing opens itself at login — STAT.ELF is the user's to open
    // FIRSTBOOT (R77): STAT.ELF is desktop furniture — held until the boot stage is Desktop (no root password
    // -> nothing but the setter; no user -> the create-user form; the desktop ignites for that user).
    #[cfg(feature = "login")]
    if !crate::fs::users::desktop_allowed() {
        return;
    }
    crate::boot::note_start("stat"); crate::loginfurn::self_launch("stat"); // INSTALLBARE: the census — a STAT launch before the Desktop is a FAIL of `tests installbare`
    // The same storage gate `fat::probe_once` uses, for the same reason: `mount()` on a boot whose
    // xHCI has not yet enumerated a stick is a "no volume" that means "not yet", not "not ever", and
    // consuming the one-shot on it would refuse a launch the media could have served.
    //
    // BOUNDED, not open-ended. Waiting forever was the honest-looking version and it is the weakest
    // form of evidence this tree accepts: on a boot where nothing ever enumerates, an unbounded wait
    // discharges the ARMED line's stated job — "a boot that arms and never launches is visibly a boot
    // that lost its program" — purely by ABSENCE. So the wait gives up OUT LOUD. The clock starts at
    // the first pass rather than at boot, so a late activation does not eat the budget, and
    // `.max(1)` keeps `0` meaning "not started" even in the vanishing case where `ticks()` reads 0.
    //
    // APPLOAD: `program_source()`, not `info()`. `info()` reads the GLOBAL handle alone, so a machine
    // booted from the INTERNAL SD reader with no USB stick declined here — for thirty seconds and
    // then permanently — while `:: SDHCBLK: … STAT.ELF …` sat a few lines up in the same capture,
    // naming the very file this launch wanted. The question this gate asks is "can I load a program
    // from anywhere", and that question has a block-layer answer now.
    if crate::drivers::block::program_source().is_none() {
        let now = crate::arch::ticks();
        let started = WAIT_SINCE_MS.load(Ordering::Relaxed);
        if started == 0 {
            WAIT_SINCE_MS.store(now.max(1), Ordering::Relaxed);
            return;
        }
        let waited = now.saturating_sub(started);
        if waited < STORAGE_WAIT_MS {
            return;
        }
        DONE.store(true, Ordering::Relaxed);
        // `waited`, the MEASUREMENT — not `STORAGE_WAIT_MS`, the threshold. At the 1 kHz service
        // pass the two differ by a millisecond, so printing the constant was accurate and still
        // wrong in kind: a constant sitting in a measurement field is the exact shape this tree's
        // instrument laws exist to catch, and the real value was already computed one line up. If
        // this ever reads far above the threshold, the service pass itself stalled — which the
        // constant could never have told anyone.
        //
        // APPLOAD: the census, not a boot-wide claim. The old tail read "no block device ever
        // enumerated" — an assertion about the whole machine drawn from ONE of three registry slots,
        // and it was false on the boot that exposed this. `handles=` says what was actually
        // inspected, so this refusal is falsifiable by the capture it appears in.
        crate::census_println!(
            "[wc-x] desktop-app DECLINE reason=no-storage name=/{} waited={}ms threshold={}ms handles={} — no handle offered a program source; the desktop keeps the console window only",
            DESKTOP_APP, waited, STORAGE_WAIT_MS, crate::drivers::block::source_census()
        );
        return;
    }
    // DMG-REFUSE ORDER — MEASURED AND REPORTED, NEVER GATED. The refusal witness requires the window
    // table EMPTY at entry and this launch is permanent, so the two contend for row 0. Until STARTHOLD
    // a 15s wall-clock cap arbitrated that contest, and flight 11 is the capture that shows a clock
    // cannot: `[27617ms] … desktop-app ARMED`, the hold from 28.064s, `[43069ms] [wc-x] desktop-app
    // HOLD-EXPIRED reason=dmg-refuse-unsettled name=/STAT.ELF waited=15005ms threshold=15000ms`,
    // `[43077ms] … LAUNCH`, and the witness entering only at `[48074ms] :: DMG-REFUSE: the window
    // table was not empty at entry (occupied=0x01) — refusal witness NOT RUN ::`. Fifteen seconds
    // bought the witness nothing and cost the desktop everything the operator could see: the bar held
    // `cap_owner=0 boxes=0 items=none` from `menubar ENABLED` at 27.616s to 43.363s — the whole of
    // MENUFIRST's 15746 ms, which it measured and correctly named as not the bar's. So the launch is
    // no longer deferred. `held_ms=0` is a FACT about this seam, not a threshold that happened not to
    // be reached, and the settle state is published beside it so that a later `NOT RUN` naming an
    // occupied table has this line as the row's provenance. On the default `esp-x86` media (`wc` on,
    // `witness` off) the flag is born `true` and this reads `dmg=settled`: the fixture is not in the
    // image and the desktop pays nothing for it, which is now STATED at the seam instead of inferred
    // from a `cfg!` inside an atomic initialiser in another file. The ordering the hold reached for is
    // real, but it is the FIXTURE's to take — `arch/x86_64/syscall.rs`'s `dmg_refuse_witness` is what
    // knows when its own entry is, and it can yield to an already-launched app instead of demanding an
    // empty table. That change is not this seam's and is not made here.
    serial_println!(
        "[wc-x] desktop-app HOLD-NONE name=/{} held_ms=0 dmg={} — the launch is not gated on the DMG-REFUSE settle; a clock cannot arbitrate row 0, and flight 11 paid waited=15005ms to lose the witness anyway",
        DESKTOP_APP,
        if crate::arch::syscall::DMG_REFUSE_SETTLED.load(Ordering::Acquire) { "settled" } else { "unsettled" }
    );
    DONE.store(true, Ordering::Relaxed);

    // APPLOAD: the same handle ladder the storage gate above cleared — mounting `Default` here after
    // clearing the gate on `program_source` would be the identical defect one line later.
    let Ok(fs) = crate::fs::rootdisk::program_source() else {
        crate::census_println!(
            "[wc-x] desktop-app DECLINE reason=no-fat-volume name=/{} handles={} — the desktop keeps the console window only",
            DESKTOP_APP, crate::drivers::block::source_census()
        );
        return;
    };
    let Ok(de) = fs.find_app(DESKTOP_APP) else {
        // Name the VOLUME, not "the boot volume": `fat::mount()` binds the USB mass-storage device
        // xHCI enumerated, and the volume UEFI booted from is a different thing the kernel cannot
        // read after `ExitBootServices`. The WINX-2 witness learned this the hard way on an attended
        // rMBP boot and its message is the model for this one.
        crate::census_println!(
            "[wc-x] desktop-app DECLINE reason=absent name=/apps/{} — not in APPS/ on the mounted DATA volume (the USB mass-storage device, NOT the UEFI boot volume); stage target/x86_64_data/ onto it",
            DESKTOP_APP
        );
        return;
    };
    // A DIRECTORY called `STAT.ELF` would otherwise reach `read_file`, come back `IsDirectory`, and
    // be reported as `read-failed` — contained, but mislabelled, and the operator would go looking
    // for a bad volume instead of a bad name.
    if de.is_dir {
        crate::census_println!(
            "[wc-x] desktop-app DECLINE reason=is-directory name=/apps/{}", DESKTOP_APP
        );
        return;
    }
    let cap = crate::arch::syscall::user_image_cap(); // RING3WIN: the image cap (4 MiB); the loader decides the model
    if de.size == 0 || de.size as usize > cap {
        crate::census_println!(
            "[wc-x] desktop-app DECLINE reason=size name=/{} bytes={} cap={} (the ring-3 program window)",
            DESKTOP_APP, de.size, cap
        );
        return;
    }
    let mut bytes = alloc::vec![0u8; de.size as usize];
    if fs.read_file(&de, &mut bytes, cap).is_err() {
        serial_println!("[wc-x] desktop-app DECLINE reason=read-failed name=/apps/{}", DESKTOP_APP);
        return;
    }
    // SHORT READ. `read_file`'s own doc: a file whose cluster chain ends before `de.size` yields a
    // SHORT READ rather than an error. FATREAD-1 was exactly this class of silent mismatch — it is
    // what blocked `bg /apps/STAT.ELF` on x86 — and the shell's `read_el0_image` carries this check
    // for that reason. Without it the loader gets a truncated image and reports something unrelated.
    if bytes.len() != de.size as usize {
        crate::census_println!(
            "[wc-x] desktop-app DECLINE reason=short-read name=/{} got={} want={}",
            DESKTOP_APP, bytes.len(), de.size
        );
        return;
    }
    if !(bytes.len() >= 4 && bytes[0..4] == [0x7F, b'E', b'L', b'F']) {
        // The loader would otherwise take this down its FLAT-blob path. Same refusal, and the same
        // reason, as the shell's BARE-EXEC arm: a name launches ELF programs, nothing else.
        //
        // `not-elf64-MAGIC`, not `not-elf64`. The bare form is a strict PREFIX of the
        // `not-elf64-class` reason below, and this tree reads captures with `awk '/pattern/'` — so
        // `awk '/reason=not-elf64/'` would match BOTH refusals and an analyst counting them after
        // the flight would silently conflate "not an ELF at all" with "an ELF32". It was the only
        // prefix collision among the image's `reason=` literals; every one is now independently
        // greppable, which is a property worth keeping as reasons are added.
        crate::census_println!(
            "[wc-x] desktop-app DECLINE reason=not-elf64-magic name=/{} bytes={}",
            DESKTOP_APP, bytes.len()
        );
        return;
    }
    // THE HEADER CHECKS THE SIBLING LOADER PATH ALREADY MAKES — `read_el0_image`'s, verbatim in
    // meaning if not in wording. The `e_machine` one is the load-bearing addition and the reason this
    // block exists at all: **both arches stage a file called `STAT.ELF`**, so an aarch64 image on x86
    // media is the single most likely media mistake this arc will meet, and it is precisely the
    // mistake the eviction's whole failure story is about. Without these it lands as
    // `reason=spawn-rejected why=<loader string>` — contained, but naming the loader's complaint
    // rather than the operator's error.
    if bytes.len() < 20 {
        crate::census_println!(
            "[wc-x] desktop-app DECLINE reason=truncated-header name=/{} bytes={} (need >= 20 for e_machine)",
            DESKTOP_APP, bytes.len()
        );
        return;
    }
    if bytes[4] != 2 {
        crate::census_println!(
            "[wc-x] desktop-app DECLINE reason=not-elf64-class name=/{} ei_class={} (want 2)",
            DESKTOP_APP, bytes[4]
        );
        return;
    }
    if bytes[5] != 1 {
        crate::census_println!(
            "[wc-x] desktop-app DECLINE reason=not-little-endian name=/{} ei_data={} (want 1)",
            DESKTOP_APP, bytes[5]
        );
        return;
    }
    let machine = u16::from_le_bytes([bytes[18], bytes[19]]);
    if machine != 62 {
        // 62 = EM_X86_64; 183 = EM_AARCH64, i.e. the Pi's STAT.ELF staged on x86 media.
        crate::census_println!(
            "[wc-x] desktop-app DECLINE reason=wrong-arch name=/{} e_machine={} (want 62 = EM_X86_64; 183 = EM_AARCH64 means the aarch64 STAT.ELF is on this stick)",
            DESKTOP_APP, machine
        );
        return;
    }

    // THE SAME LOADER `bg` AND BARE-EXEC TAKE. Not a new path: per-segment W^X, the ring-3 window
    // bound and the fault-kill net are whatever `spawn_user_image_bg` already enforces, and the slot
    // is marked DETACHED before the task can run, so the program's first `SYS_WIN_CREATE` sees the
    // flag exactly as a `bg`'d one does.
    //
    // The ONE divergence, and it is the difference between furniture and a launch the operator asked
    // for: `..._no_autofocus` suppresses the first-window focus GRANT. `sys_win_create` hands the
    // keyboard to any program that opens a window while nobody holds focus — which the shell, at
    // boot, definitionally does not — and `STAT.ELF` has no `SYS_INPUT_POLL` at all, so an
    // unqualified launch here would end the boot with the keyboard published to a program that
    // cannot read it. The window this replaces was `KERNEL_OWNER_DESKTOP` and was outside the focus
    // ring by construction; this is that property carried across the eviction. The app stays
    // hittable and stays in the TAB ring — only the automatic grant is withheld.
    match crate::arch::syscall::spawn_user_image_bg_no_autofocus(&alloc::format!("/apps/{}", DESKTOP_APP), &bytes) {
        Ok((pid, slot, entry)) => {
            // Register it in the shell's job table, under the same canonical path a typed launch
            // would record. `jobs` must list the desktop app and `kill <pid>` must reach it: the
            // verb resolves a pid through that table and refuses one it cannot find, so skipping
            // this would leave a ring-3 program running that the operator can neither see nor stop.
            // Unlike BARE-EXEC this does NOT kill the job when the table is full — the table is
            // empty at boot so it cannot happen, and killing the desktop's only window over a
            // bookkeeping failure would be the worse outcome if it somehow did. Say so instead.
            // WINTITLE — and its NAME, under the same rule a typed launch gets: this is a launch,
            // so its window is titled `STAT` rather than the window seam's generated `el0 win N`.
            // The focus exemption above is about the KEYBOARD and says nothing about the caption:
            // furniture the operator did not ask for still has to be identifiable on the glass.
            crate::video::wm::app_name_arm(crate::video::wm::owner_of_launch(slot), DESKTOP_APP);
            let tracked = crate::shell::adopt_bg_job(pid, slot, "/STAT.ELF");
            crate::census_println!(
                "[wc-x] desktop-app LAUNCH name=/{} bytes={} entry={:#x} pid={} slot={} DETACHED, left RUNNING, tracked={}",
                DESKTOP_APP, bytes.len(), entry, pid, slot, tracked
            );
        }
        Err(why) => crate::census_println!(
            "[wc-x] desktop-app DECLINE reason=spawn-rejected name=/{} why={}",
            DESKTOP_APP, why
        ),
    }
}

/// The probe surface for [`move_vacate_probe`] — one flat colour, chosen to be nothing else on the
/// panel: not [`wm::DESKTOP_BG`], not the chrome, not any bar the desktop app draws.
#[cfg(feature = "witness")]
const PROBE_COL: u32 = crate::video::theme::fixture::MAGENTA;
#[cfg(feature = "witness")]
#[repr(align(4))]
struct ProbeSurface([u32; 64]);
#[cfg(feature = "witness")]
static mut PROBE_SURF: ProbeSurface = ProbeSurface([PROBE_COL; 64]);

/// MOVE-VACATE — does a moved window's vacated box actually reach the glass on x86?
///
/// The s41 metal sitting reported the panel keeping a moved window's old pixels while the wire said
/// the erase was staged and delivered (`[wc-k] erase box=1314x750 staged=yes … -> BUFFERED`). The two
/// statements cannot both be about the same instant, and the wire alone cannot say which one is
/// wrong: `[wc-k]` reports that [`wm`]'s staged fill ran and copied its rows, not that those rows are
/// what the scan-out is showing when the shutter opens. This probe closes that gap the way the
/// compositor's other verdicts close theirs — by READING THE PANEL BACK.
///
/// Three answers, and they are mutually exclusive:
///   * `desktop=5/5` — the erase reached the framebuffer. Any residue in a bench photo is then a
///     LATER writer repainting those rows (the desktop's own damage-limited present is the candidate:
///     `screen::flush` subtracts the window layer's occluders from its damage, so a box no window
///     covers any more is a box the desktop layer is free to paint from its back buffer), not a
///     failure of the erase, and the fix belongs on that path.
///   * `desktop=0/5` with `painted=true` — the window's own pixels are still there: the erase's rows
///     never landed where the window's rows landed, i.e. the two disagree about the box, and the fix
///     belongs in `wm::erase`/`stage_fill`.
///   * `painted=false` — the probe never owned its box in the first place; the leg proves nothing and
///     says so rather than reporting a false PASS.
///
/// Deliberately a SCRATCH window rather than a move of the demo: the windows this module activates
/// are now created in place and never move (SPAWN-PLACE), and moving one to test the move path would
/// re-introduce on every witness boot exactly the defect that change removes. The probe opens its
/// own 8x8 window in a clear corner, moves it once, reads back, and closes it — so it is also the
/// only thing on the panel that a `move_to` disturbs.
///
/// Witness builds only, and one-shot.
#[cfg(feature = "witness")]
fn move_vacate_probe(pw: usize, ph: usize) {
    let (scale, ow, oh) = match wm::spawn_geometry(8, 8) {
        Some(g) => g,
        None => return,
    };
    // Two disjoint boxes along the top edge of the WORK AREA, clear of the centred console, the corner demo — and of the FURNITURE. BOOTFAILS: `create_at` clamps a pinned content origin to `work_top + TITLE_H + BORDER`, so `EDGE_GAP` alone lands the box under the menu bar, the clamp MOVES it, and every read-back below then samples coordinates the window never occupied — rMBP flights 8, 9 and 10 each printed `painted=false desktop=4/5 stale=0/5` (the 4th sample is the BAR's own pixels: neither `DESKTOP_BG` nor `PROBE_COL`), so the leg proved nothing on three metal boots. Reproduced at 1280x800 in QEMU with the bar forced on, fields identical: this was never panel geometry, it is the bar, which only `activate` enables and which the QEMU lane therefore never has up. Ask the furniture where it ends, through the SAME accessor `wm::work_top` asks — a bar that is off, or that declines the panel, answers `0` and the layout is byte-for-byte what it was.
    let step = ow + 2 * EDGE_GAP;
    let (ax, ay) = (EDGE_GAP, EDGE_GAP.max(crate::ui_status::top_chrome_h(pw, ph)));
    if pw < 2 * step + EDGE_GAP || ph < ay + oh + EDGE_GAP {
        crate::census_println!("[wc-x] move-vacate SKIP (panel {}x{} too small)", pw, ph);
        return;
    }
    let bx = EDGE_GAP + step;

    let surf = core::ptr::addr_of_mut!(PROBE_SURF) as usize;
    let id = wm::create_at(
        0,
        surf,
        core::mem::size_of::<ProbeSurface>(),
        8,
        8,
        32,
        b"vacate",
        ax + wm::BORDER(),
        ay + wm::TITLE_H() + wm::BORDER(),
    );
    if id == wm::WIN_NONE {
        crate::census_println!("[wc-x] move-vacate SKIP (create declined)");
        return;
    }
    wm::present(id);

    let read = |x: usize, y: usize| super::WRITER.lock().read_pixel(x, y).unwrap_or(0);
    let (cx, cy) = (ax + wm::BORDER(), ay + wm::TITLE_H() + wm::BORDER());
    let painted = read(cx + 1, cy + 1) == PROBE_COL;

    // The move. Same verb an app's `WIN_MOVE` takes, so the path under test is the real one.
    wm::move_to(id, bx + wm::BORDER(), ay + wm::TITLE_H() + wm::BORDER());

    // Five points inside the box just vacated: content origin, two content diagonals, the title
    // strip and the lower border — `vacate_selftest`'s sample set, for the same reason (a fill that
    // covers the content but not the chrome is a different bug from one that covers neither).
    let pts = [
        (cx + 1, cy + 1),
        (cx + 2, cy + 2),
        (cx + 5, cy + 5),
        (ax + ow / 2, ay + wm::TITLE_H() / 2),
        (ax + ow / 2, ay + oh - 1),
    ];
    let mut clean = 0usize;
    let mut stale = 0usize;
    for &(x, y) in pts.iter() {
        let px = read(x, y);
        if px == wm::DESKTOP_BG {
            clean += 1;
        } else if px == PROBE_COL {
            stale += 1;
        }
    }
    wm::close(id);
    crate::census_println!(
        "[wc-x] move-vacate win={} scale={}x from=({},{}) to=({},{}) box={}x{} painted={} desktop={}/5 stale={}/5 -> {}",
        id, scale, ax, ay, bx, ay, ow, oh, painted, clean, stale,
        if painted && clean == pts.len() { "PASS" } else { "FAIL" }
    );
}

/// TESTFIX3 (R80) — `tests movevacate`. FLIGHT 19 printed `[wc-x] move-vacate … painted=false
/// desktop=0/5 stale=0/5 -> FAIL` on every boot: the probe ran inside `activate`, one second after
/// `[splash] hold OPEN win=1 2880x1800` pinned the full-panel splash as the modal top, so every sample
/// read the SPLASH's pixels (neither the probe colour nor the desktop) — a fixture-ordering fault, not
/// a vacate bug. It is now a registered fixture fired by `tests`, and it SKIPs (by name) if a modal row
/// (the splash, the login screen, an alert) still holds the top, since such a row occludes the probe
/// box by design. Witness shape unchanged.
#[cfg(feature = "witness")]
fn move_vacate_register() {
    static ONCE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if !ONCE.swap(true, core::sync::atomic::Ordering::AcqRel) {
        crate::tests::register("movevacate", move_vacate_test);
    }
}

#[cfg(feature = "witness")]
fn move_vacate_test() {
    let (pw, ph) = {
        let fb = *super::WRITER.lock();
        if !fb.is_ready() {
            crate::census_println!("[wc-x] move-vacate SKIP (framebuffer not ready)");
            return;
        }
        let i = fb.info();
        (i.width, i.height)
    };
    if wm::modal_top_held() {
        crate::census_println!("[wc-x] move-vacate SKIP (a modal row holds the top — splash, login screen or alert)");
        return;
    }
    move_vacate_probe(pw, ph);
}

/// GOPIGNITE (zenbook-ledger Z10) — light the compositor on a GOP-only x86 machine, where no Kepler takeover exists to
/// run [`activate`]. ONE call site: `main.rs`'s `arch::pci::init` line (a LINE-NEUTRAL fold, `wc` + x86 only), i.e.
/// the same instant the Kepler seam runs at — inside the post-PCI window, before the `pci-usb` bootpace stamp.
///
/// SILENT unless `hw::platform()` (resolved in `pci.rs init`) is the Zenbook UM5606W: QEMU, the rMBP and unknown
/// machines return before any line, so their wire is unchanged. On the Zenbook it repeats the Kepler seam's ORDER LAW
/// with the existing verbs and nothing else: `fbcon::panel_console_resume` (re-home the glyph grid, splash or clear,
/// `PANEL_CONSOLE`) and then [`activate_on`] on [`SurfaceDesc::from_writer`] — `WRITER` was seeded from the same
/// BootInfo triple at `main.rs` WRITER-SEED, so the reconciliation takes its `adopt SKIP (already live)` arm, and the
/// aperture is already write-combined by `main.rs`'s generic `set_framebuffer_wc`. A second origin is refused by the
/// existing `ACTIVATED` latch (`requested=gop`).
/// GOPIGNITEPIXEL (zenbook-ledger Z28): between the two, `gop_shot` paints the witness squares and reads them back
/// (`[gop] shot … -> PASS|FAIL`), still before any window exists.
pub fn gop_ignite() {
    let plat = crate::hw::platform();
    if !matches!(plat, crate::hw::Platform::ZenbookUm5606w) {
        return;
    }
    let (w, h) = {
        let fb = *super::WRITER.lock();
        let i = fb.info();
        (i.width, i.height)
    };
    crate::census_println!("[wc-x] gop-ignite platform={} fb={}x{}", plat.token(), w, h);
    super::fbcon::panel_console_resume();
    gop_shot();
    activate_on(SurfaceDesc::from_writer(Origin::GopBoot));
}

// ── GOPIGNITEPIXEL (zenbook-ledger Z28) — the GopBoot surface's pixel witness ───────────────────────────────────────────
//
// `[wc-x] gop-ignite` proves the latch path ran and what `WRITER` says the geometry is; it proves no pixel. `gop_shot`
// paints FIVE s x s squares in named colours (s = 32, bounded to a third of the GOP mode) — the four corners exercise
// width / height / stride, red / green / blue / orange exercise `put_pixel`'s per-layout encode (the "GOP channel-order
// survival" check the eviction note above lists as LOST, restored on the wire) — and reads each square's centre back
// through `FrameBuffer::read_pixel` (WC-D: the volatile, witness-only VRAM read, the exact inverse of the encode). It
// runs in the one instant this module may write the front buffer directly: after `panel_console_resume`, before
// `activate_on` claims the panel (no window, no band worker, no pass). The aperture is write-combined, so a full fence
// drains the WC buffers before the reads. The result is LATCHED; `tests gopshot` re-reports it and never re-paints (a
// paint under a live compositor is the second writer this module's law forbids). The monitor is the metal witness.

/// Witness colours (0x00RRGGBB), in wire order: centre, tl, tr, bl, br. Orange has R != B, so a channel swap reads 0080ff.
const GOP_SHOT_COLOURS: [u32; 5] = [crate::video::theme::fixture::RGB_ORANGE, crate::video::theme::fixture::RGB_RED, crate::video::theme::fixture::RGB_GREEN, crate::video::theme::fixture::RGB_BLUE, crate::video::theme::fixture::WHITE]; // GATEREDS (rmbp-ledger B1096): the five witness colours through theme::fixture (palette_core), same values and order
/// The wire names of the five squares, in [`GOP_SHOT_COLOURS`]'s order.
const GOP_SHOT_NAMES: [&str; 5] = ["centre", "tl", "tr", "bl", "br"];
/// The latch: 0 not run, 1 PASS, 2 FAIL, 3 SKIP.
static GOP_SHOT: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// The five read-backs (0x00RRGGBB; `u32::MAX` = no read), in [`GOP_SHOT_COLOURS`]'s order.
static GOP_SHOT_PX: [core::sync::atomic::AtomicU32; 5] = [const { core::sync::atomic::AtomicU32::new(u32::MAX) }; 5];

/// Six hex digits for a read-back, or `------` when the read returned nothing.
struct Hex6(u32);

impl core::fmt::Display for Hex6 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.0 == u32::MAX {
            f.write_str("------")
        } else {
            write!(f, "{:06x}", self.0 & 0x00FF_FFFF)
        }
    }
}

/// GOPIGNITEPIXEL (Z28) — paint the five witness squares on the GopBoot surface, read them back, latch and print.
/// Called once, from [`gop_ignite`] (the Zenbook only), between `panel_console_resume` and [`activate_on`].
fn gop_shot() {
    use core::sync::atomic::Ordering;
    let fb = *super::WRITER.lock();
    let skip = |why: &str| {
        GOP_SHOT.store(3, Ordering::Release);
        serial_println!("[gop] shot -> SKIP reason={}", why);
    };
    if !fb.is_ready() {
        return skip("fb-not-ready");
    }
    if let Some(term) = super::panel_refuse_term() {
        return skip(term);
    }
    let i = fb.info();
    if !matches!(i.pixel_format, unaos_boot_info::PixelFormat::Rgb | unaos_boot_info::PixelFormat::Bgr) {
        return skip("format");
    }
    let (w, h) = (i.width, i.height);
    let s = 32usize.min(w / 3).min(h / 3).max(1);
    let origins = [((w - s) / 2, (h - s) / 2), (0, 0), (w - s, 0), (0, h - s), (w - s, h - s)];
    super::cursor::undraw();
    for (k, &(x, y)) in origins.iter().enumerate() {
        fb.fill_rect(x, y, s, s, GOP_SHOT_COLOURS[k]);
    }
    fb.flush_all();
    core::sync::atomic::fence(Ordering::SeqCst); // mfence: drain the WC buffers before the volatile reads
    let mut pass = true;
    for (k, &(x, y)) in origins.iter().enumerate() {
        let got = fb.read_pixel(x + s / 2, y + s / 2).map(|v| v & 0x00FF_FFFF).unwrap_or(u32::MAX);
        pass &= got == GOP_SHOT_COLOURS[k];
        GOP_SHOT_PX[k].store(got, Ordering::Relaxed);
    }
    GOP_SHOT.store(if pass { 1 } else { 2 }, Ordering::Release);
    let px = |k: usize| Hex6(GOP_SHOT_PX[k].load(Ordering::Relaxed));
    serial_println!(
        "[gop] shot {}={} {}={} {}={} {}={} {}={} -> {}",
        GOP_SHOT_NAMES[0], px(0), GOP_SHOT_NAMES[1], px(1), GOP_SHOT_NAMES[2], px(2),
        GOP_SHOT_NAMES[3], px(3), GOP_SHOT_NAMES[4], px(4),
        if pass { "PASS" } else { "FAIL" }
    );
}

/// GOPIGNITEPIXEL (Z28) — **`tests gopshot`**: the ignite read-back, re-reported from the latch (never re-painted).
/// `:: GOPSHOT: ignite=<pass|fail> centre=<rrggbb> tl= tr= bl= br= -> PASS|FAIL ::`, `:: GOPSHOT: ignite=skip -> SKIP ::`,
/// or `:: GOPSHOT: -> SKIP reason=no-gop-ignite ::` on every boot that is not the GopBoot path (QEMU plain, the rMBP).
pub fn gopshot_selftest() {
    use core::sync::atomic::Ordering;
    let v = GOP_SHOT.load(Ordering::Acquire);
    let px = |k: usize| Hex6(GOP_SHOT_PX[k].load(Ordering::Relaxed));
    match v {
        1 | 2 => serial_println!(
            ":: GOPSHOT: ignite={} centre={} tl={} tr={} bl={} br={} -> {} ::",
            if v == 1 { "pass" } else { "fail" },
            px(0), px(1), px(2), px(3), px(4),
            if v == 1 { "PASS" } else { "FAIL" }
        ),
        3 => serial_println!(":: GOPSHOT: ignite=skip -> SKIP ::"),
        _ => serial_println!(":: GOPSHOT: -> SKIP reason=no-gop-ignite ::"),
    }
}
