// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// Framebuffer console — a log sink for hardware bring-up.
//
// Every diagnostic in this kernel goes through `serial_println!`, which writes to the 16550
// UART at I/O port 0x3F8 (x86) / the PL011 (aarch64). Real laptops (the 2012 MacBook Retina,
// the Zenbook S16) and the Pi 4 over HDMI have NO serial port there, so on metal that output —
// including panics and the double-fault handler — vanishes and you debug blind. This module
// can mirror that output onto the UEFI/mailbox framebuffer: a tiny wrap-around text terminal
// (8x8 font, never scrolls, never reads the surface back) drawn through the shared `FrameBuffer`
// surface. QUIET-PANEL policy (x86): headless/test builds paint nothing (serial is the witness),
// GUI boots paint only the boot-milestone lines until the handoff, the `bootlog` build keeps the
// full mirror, and panics force the mirror back on. aarch64 keeps the full mirror.
//
// It owns its own `FrameBuffer` handle (addressed by physical address, so the state is `Send`)
// and renders with the same font8x8 glyphs the GUI console uses. It is initialised as early as
// possible in `kernel_main` (before the heap, before the GUI), so it captures the whole boot.
// On a successful boot the GUI later repaints over it; if anything wedges or panics first, the
// log (or a red panic screen) stays up.

use crate::video::FrameBuffer;
// PANELOWN — the panel's owner of record lives beside `WRITER` in the parent module, because the
// invariant it publishes is about the TWO handles onto one framebuffer and neither file owns both.
// Unconditional import on purpose: the STORE is unconditional on every build and both arches (only
// the `witness` emit is gated), so a `cfg` here would be the arch gate that constraint exists to
// avoid. See the PANELOWN block in `video/mod.rs`.
use crate::video::{PanelOwner, publish_panel_owner};
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
use crate::video::wm;
#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "desktop_firmware")))] // CONSWIN-PI: the routed console's surface store is a `Vec` on the Pi too
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use crate::sync::Mutex;
use unaos_boot_info::FrameBufferInfo;

/// Once the GUI takes ownership of the screen (the double-buffered `Screen`), fbcon must stop
/// mirroring serial output onto the framebuffer — otherwise post-boot diagnostics (e.g. the
/// xHCI enumeration the main loop drives) would scribble over the GUI, and the damage-tracked
/// flush would not repaint over them. Set by `detach()`; cleared by `panic_screen()` so a panic
/// is still drawn on hardware with no serial port. Serial output itself is unaffected.
static GUI_ACTIVE: AtomicBool = AtomicBool::new(false);

/// QUIET-PANEL (x86): the full serial stream no longer mirrors onto the panel by default —
/// headless/test builds (usbdebug, the witness batteries) paint nothing (serial carries the
/// evidence) and GUI boots paint only the boot-milestone lines (`milestone`, fed by
/// `bootlog::record`) until the handoff. This flag is the panic override: `panic_screen` sets it
/// so the panic text that `serial_println!` emits next still lands on the red backdrop on
/// serial-less metal, whatever the build.
#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "desktop_firmware")))] // CONSWIN-PI: the PANIC PATH LAW's belt (see `draw_fb`) needs this flag on the Pi's routed console too
static PANIC_MIRROR: AtomicBool = AtomicBool::new(false);

/// PANEL-CONSOLE (x86, kepler-takeover lane only): the QUIET-PANEL override. When set, `_print`
/// mirrors onto the panel again on builds that otherwise paint nothing (the metal `usbdebug` media
/// is exactly that build — see `_print`), so kernel console text lands on glass after the Kepler
/// takeover's calibration draw has finished with the surface. Set ONLY by `panel_console_resume`,
/// which is called from one seam at the end of `kepler_display::takeover_display`; every other boot
/// path leaves it false and is byte-for-byte unchanged in behaviour.
#[cfg(target_arch = "x86_64")]
static PANEL_CONSOLE: AtomicBool = AtomicBool::new(false);

/// CONSOLE-WINDOW (x86, `wc`) — the compositor window the console paints into, or [`wm::WIN_NONE`]
/// when the console owns panel rows directly (every build without `wc`, and every moment before
/// [`panel_console_window_open`] and after [`panic_screen`]).
///
/// Kept OUTSIDE the `FBCON` mutex on purpose. The damage declaration that follows a paint
/// ([`route_present`]) runs with the lock released and interrupts enabled — a composite must never
/// execute under the console lock — so the id it needs has to be readable without that lock.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
static CONSOLE_WIN: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(wm::WIN_NONE);

/// CONSOLE-WINDOW re-entry guard. `wm::composite` prints on witness builds, and a print on a routed
/// console would ask for another composite from inside the one already running. The guard makes the
/// inner request a no-op; the glyphs it painted are carried by the NEXT line's present.
///
/// FBCON-DMG — that last clause used to rest on "a present repaints the window's whole content
/// rather than a sub-rectangle", and it does not any more. What carries the inner request's rows now
/// is [`PEND`]: the band is merged into the pending set BEFORE this guard is tested, so a declined
/// present owes those rows to the next one instead of dropping them. Nothing else about the guard
/// changed, and the re-entrant print is still a no-op.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
static ROUTE_BUSY: AtomicBool = AtomicBool::new(false);

/// CONSOLE-WINDOW — has the first routed paint been announced yet? One-shot witness latch.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
static ROUTE_ANNOUNCED: AtomicBool = AtomicBool::new(false);

/// Base font cell (font8x8). The live cell is `FbCon::cell_w/cell_h` = this times the scale.
const CELL_W: usize = 8;
const CELL_H: usize = 8;

/// PANEL-CONSOLE glyph scale. The 2012 rMBP panel is 2880 px across ~286 mm (~0.1 mm/px), so an
/// unscaled 8x8 cell is ~0.8 mm — metal (sitting #30) confirmed marks that small are simply not
/// visible to the naked eye at bench distance. 6x was tried and judged "great, slightly large"
/// (metal s34); 4x — a 32x32 px cell, ~3.2 mm, 0.4 mm stroke — was then CONFIRMED legible on glass.
///
/// WHY IT IS NOW 2. Legibility stopped being the only constraint once the console became a WINDOW.
/// The routed surface is 1312x736, so a 32x32 cell buys 41 columns by 23 rows = 943 characters —
/// fewer than six of the compositor's own 110-200 character witness lines, i.e. the whole console is
/// overwritten every ~6 printed lines. And a line that STRADDLES the row-ring wrap dirties
/// `{row 22, row 0}`, over which `mark_rows`' min/max bounding box IS the whole surface: at 23 rows
/// the console saturates its own damage band by construction, roughly every 23rd newline.
///
/// A 16x16 cell gives 82x46 = 3772 characters — 4x the capacity and half the wrap rate — and costs
/// LESS to paint, not more: `draw_glyph` pokes `scale²` pixels per set font bit, so the same text is
/// a quarter of the pixel work and each line's damage band is half as tall.
///
/// LEGIBILITY AT 2x IS UNPROVEN. 8x8 is known invisible and 32x32 is known good; 16x16 (~1.6 mm
/// cell, ~0.2 mm stroke) has never been on this glass. That is a bench judgement, not a code one,
/// and this constant is the single knob that reverses it — everything downstream (cell size, grid,
/// window extent, damage rows, the panic re-derive) is computed from it, never assumed.
///
/// FONT (GR27) — the scale is RETIRED as the panel console's legibility knob: the takeover seam
/// now arms the shared anti-aliased face (`video::font`, 7x16 cell — the SAME 16 px height the
/// 2x cell drew, so the row arithmetic above still holds; columns roughly double). The whole
/// ledger above stands as the record of how the 16 px height was chosen, and the open bench
/// judgement transfers to the face unchanged; reversing it is `video::font::SIZE` now.

const FG_DEFAULT: u32 = crate::video::theme::CONSOLE_TEXT; // light grey text
const BG_DEFAULT: u32 = crate::video::theme::CONSOLE_BG; // black background
const PANIC_BG: u32 = crate::video::theme::PANEL_BG; // PANICSCREEN (B406, R95): the panel's dark neutral, never the midnight red (theme::PANIC_BG is retired)

/// A unit of PIXEL work, produced by the layout pass and executed by the paint pass. Splitting
/// the two is what lets the expensive half run outside the interrupt-masked region (see `_print`).
/// Coordinates are absolute pixels on the draw surface.
#[derive(Clone, Copy)]
enum Op {
    Glyph { ch: u8, x: usize, y: usize },
    Fill { y0: usize, y1: usize },
}

/// Worst case ops emitted by one byte: a wrap `\n` (two band fills) plus the glyph itself.
const OPS_PER_BYTE: usize = 3;

/// A fixed-capacity op buffer — no allocation (fbcon runs pre-heap and from panic context).
/// Overflow drops ops rather than growing; callers size `N` at `OPS_PER_BYTE * bytes`.
struct OpList<const N: usize> {
    ops: [Op; N],
    n: usize,
}

impl<const N: usize> OpList<N> {
    fn new() -> Self {
        OpList { ops: [Op::Fill { y0: 0, y1: 0 }; N], n: 0 }
    }
    fn push(&mut self, op: Op) {
        if self.n < N {
            self.ops[self.n] = op;
            self.n += 1;
        }
    }
    fn as_slice(&self) -> &[Op] {
        &self.ops[..self.n]
    }
}

/// Paint one glyph's foreground pixels at (cx, cy). Cells are background-clean when first
/// reached (initial fill / post-newline band fill), so no per-cell clear is needed.
///
/// FONT (GR27) — two faces, one invariant. When `aa` is set (the x86 PANEL/window console after
/// the takeover seam) the glyph is the shared anti-aliased Noto face, alpha-composited against
/// the KNOWN background `bg` — computed, never read, so the path stays write-only on VRAM and
/// the same background-clean invariant carries the blend. When `aa` is clear (early boot, the
/// aarch64 console, any pre-takeover x86 print) this is the font8x8 path, byte for byte.
fn draw_glyph(surf: &FrameBuffer, ch: u8, cx: usize, cy: usize, fg: u32, bg: u32, s: usize, aa: bool) {
    if aa {
        crate::video::text::draw_glyph_fb(surf, ch, cx, cy, fg, bg, false, crate::video::text::Face::Grid); // KERNELFONT2 (B363): the console cell is the dpi-scaled grid
        return;
    }
    let bitmap = font8x8::legacy::BASIC_LEGACY[ch as usize];
    // VPERF M4 / PARITY §6.5 — hoist the pixel-format decode out of the 8x8 bit loop: encode the fg
    // ONCE, write RUNS of set bits as word SPANS. On BOTH arches now: §6.5 found x86 poking pre-encoded
    // words here while the Pi fell to `put_pixel` — a format `match` plus three byte stores, per pixel —
    // on the one text surface that draws on every printed line of every boot. `encode4`/`fill_span4` are
    // arch-neutral (the aarch64 compositor hoists through them already); `word4` is the `+strict-align`
    // guard, and without it the loop below still runs. ⚠ LINE-NEUTRAL edit — see `draw_fb`'s note.
    if let (true, Some(raw)) = (surf.word4(), surf.encode4(fg)) {
        for (ry, byte) in bitmap.iter().enumerate() {
            let mut rx = 0usize;
            while rx < 8 {
                if byte & (1 << rx) == 0 { rx += 1; continue; }
                let (x0, y0) = (cx + rx * s, cy + ry * s);
                while rx < 8 && byte & (1 << rx) != 0 { rx += 1; }
                for dy in 0..s { surf.fill_span4(x0, y0 + dy, cx + rx * s - x0, raw); }
            }
        }
        return;
    }
    for (ry, byte) in bitmap.iter().enumerate() {
        for rx in 0..8 {
            if byte & (1 << rx) != 0 {
                for dy in 0..s {
                    for dx in 0..s {
                        surf.put_pixel(cx + rx * s + dx, cy + ry * s + dy, fg);
                    }
                }
            }
        }
    }
}

/// Execute a planned op list against a surface. Touches ONLY pixels — no console state — so it is
/// safe to run without the `FBCON` lock once the layout pass has reserved the cells.
fn paint_ops(surf: &FrameBuffer, ops: &[Op], fg: u32, bg: u32, scale: usize, aa: bool) {
    for op in ops {
        match *op {
            Op::Glyph { ch, x, y } => draw_glyph(surf, ch, x, y, fg, bg, scale, aa),
            Op::Fill { y0, y1 } => surf.fill_rows(y0, y1, bg),
        }
    }
}

struct FbCon {
    fb: FrameBuffer,
    /// VPERF M2 (videocap bench lever): `fb` above is HEIGHT-CAPPED (its `info.height` is
    /// shrunk, so `scroll_up` — which sizes its memmove from that height — moves proportionally
    /// fewer bytes). This uncapped twin exists so full-surface paints (init fill, `clear`, the
    /// panic backdrop) still cover the whole real panel.
    #[cfg(all(target_arch = "x86_64", feature = "videocap"))]
    fb_full: FrameBuffer,
    /// VPERF M3 (x86 only): the cached-RAM shadow. On the 2012 rMBP every CPU *read* of the
    /// GOP framebuffer is an uncached PCIe round trip, and `scroll_up`'s memmove READS the whole
    /// surface — ~28 MiB read + ~28 MiB written per 8-px text line. Once attached (late, at the
    /// post-heap usbdebug seam — fbcon initialises pre-heap by design, so init-time allocation is
    /// impossible), all text drawing and scrolling go to this heap store and VRAM only ever
    /// receives whole rows as sequential write-only blits (`flush_dirty`). `None` = direct-VRAM
    /// (boot-early, GUI builds — which never attach; the `Screen` back buffer owns the heap
    /// budget — and the panic path, which forcibly detaches).
    #[cfg(target_arch = "x86_64")]
    shadow_store: Option<Vec<u8>>,
    /// A surface handle pointing into `shadow_store` (same geometry as `fb`, including a
    /// videocap'd height). SAFETY/INVARIANT: the store is allocated once at its final size in
    /// `attach_shadow` and never grown/shrunk, so its heap buffer never moves (the `Screen`
    /// back-store idiom).
    #[cfg(target_arch = "x86_64")]
    shadow: FrameBuffer,
    /// CONSOLE-WINDOW (x86, `wc`): the console window's ARGB8888 surface, in kernel-owned cached
    /// RAM. `Some` exactly while the console is routed into the compositor; the compositor reads it
    /// as a window source and fbcon is its only writer.
    ///
    /// SAFETY/INVARIANT: allocated once at its final size in [`panel_console_window_open`] and never
    /// grown or shrunk, so the heap buffer never moves and the raw address `wm` holds stays valid —
    /// the same idiom `shadow_store` and the `Screen` back store use.
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    win_store: Option<Vec<u8>>,
    /// A surface handle over `win_store`. Its layout is `Bgr`/4 bytes, which makes `put_pixel` store
    /// the little-endian word `0x00RRGGBB` — precisely the ARGB8888 pixel `wm::draw_window` reads
    /// back. Nothing converts between the two representations; they are the same bytes.
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    win_fb: FrameBuffer, #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] win_cells: Option<Vec<u8>>, #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] cell_cols: usize, #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] cell_rows: usize, // CONSOLETEXT — the console window's GLYPH CELL STORE and the store's own grid, declared under `win_store`'s exact predicate and beside it because they share its whole lifetime: allocated together in `panel_console_window_open`, retained together across a close, `mem::forget`-dropped together by `panic_screen`. `cell_cols`/`cell_rows` are the STORE's dimensions, NOT the console's — the two coincide while routed and deliberately do not between a panel-grid re-derive and the next mint, which is what makes `cell_put`'s bounds test sound. See the CONSOLETEXT block at this file's tail for the defect (render8: a re-minted console came back exactly black) and for why a copy of the retained PIXELS was the wrong source. ⚠ SAME-LINE fold, line-NEUTRAL: a line added to this file renumbers every panic `Location` below it.
    cols: usize,
    rows: usize,
    /// Live glyph cell size in pixels. `CELL_W`/`CELL_H` (the raw font8x8 cell) everywhere by
    /// default; PANEL-CONSOLE multiplies both by `PANEL_SCALE` so text is legible on a Retina panel.
    cell_w: usize,
    cell_h: usize,
    /// Integer glyph magnification (1 = raw font8x8). Each set font bit paints a `scale`x`scale`
    /// block, so no font data or new asset is needed.
    scale: usize,
    /// FONT (GR27) — draw with the shared anti-aliased face (`video::font`) instead of font8x8.
    /// Armed only by the x86 `panel_console_resume` seam (where `PANEL_SCALE` used to arm); every
    /// re-init clears it, so early boot and aarch64 keep the raw 8x8 path unchanged.
    aa: bool,
    col: usize,
    row: usize,
    fg: u32,
    bg: u32,
    ready: bool,
    /// Accumulated dirty pixel-row band `[dirty_y0, dirty_y1)` since the last flush; empty when
    /// `dirty_y0 >= dirty_y1`. Lets a print clean only the rows it drew, instead of sweeping the
    /// whole surface each line (a real cost on the Pi's cacheable framebuffer; a no-op elsewhere).
    dirty_y0: usize,
    dirty_y1: usize,
}

impl FbCon {
    const fn new() -> Self {
        FbCon {
            fb: FrameBuffer::new(),
            #[cfg(all(target_arch = "x86_64", feature = "videocap"))]
            fb_full: FrameBuffer::new(),
            #[cfg(target_arch = "x86_64")]
            shadow_store: None,
            #[cfg(target_arch = "x86_64")]
            shadow: FrameBuffer::new(),
            #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
            win_store: None,
            #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
            win_fb: FrameBuffer::new(), #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] win_cells: None, #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] cell_cols: 0, #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] cell_rows: 0, // CONSOLETEXT — `None`/0 until the first mint, which is what makes a first mint report `from=none` and repaint nothing without needing a latch to tell it from a re-mint. `const fn`-compatible, like every initialiser here. ⚠ SAME-LINE fold, line-NEUTRAL.
            cols: 0,
            rows: 0,
            cell_w: CELL_W,
            cell_h: CELL_H,
            scale: 1,
            aa: false,
            col: 0,
            row: 0,
            fg: FG_DEFAULT,
            bg: BG_DEFAULT,
            ready: false,
            dirty_y0: 0,
            dirty_y1: 0,
        }
    }

    /// The surface for FULL-SURFACE paints (init fill / `clear` / panic backdrop): the uncapped
    /// handle under the videocap bench lever, `fb` itself otherwise. Text drawing and scrolling
    /// always go through the (possibly capped) `fb`.
    #[cfg(all(target_arch = "x86_64", feature = "videocap"))]
    #[inline]
    fn full_fb(&self) -> &FrameBuffer {
        &self.fb_full
    }
    #[cfg(not(all(target_arch = "x86_64", feature = "videocap")))]
    #[inline]
    fn full_fb(&self) -> &FrameBuffer {
        &self.fb
    }

    /// The surface text drawing and scrolling target: the console WINDOW's surface while the console
    /// is routed into the compositor, the cached-RAM shadow once attached (VRAM then only ever sees
    /// write-only blits), the framebuffer itself before/without either.
    ///
    /// PANIC PATH LAW. The routed branch is guarded by `PANIC_MIRROR` as well as by the route's own
    /// existence, and the two guards are independent on purpose: [`panic_screen`] tears the route
    /// down (so `win_store` is `None`), and this test is the belt to that braces — a panic that
    /// reaches the console without going through `panic_screen` still paints the PANEL. Panic output
    /// therefore never depends on the compositor running, on a window existing, or on `wm`'s locks
    /// being takeable.
    #[cfg(target_arch = "x86_64")]
    #[inline]
    fn draw_fb(&self) -> &FrameBuffer {
        #[cfg(feature = "wc")]
        if self.win_store.is_some() && !PANIC_MIRROR.load(Ordering::Relaxed) {
            return &self.win_fb;
        }
        if self.shadow_store.is_some() { &self.shadow } else { &self.fb }
    }
    #[cfg(not(target_arch = "x86_64"))]
    #[inline]
    fn draw_fb(&self) -> &FrameBuffer {
        #[cfg(all(target_arch = "aarch64", feature = "desktop_firmware"))] if self.win_store.is_some() && !PANIC_MIRROR.load(Ordering::Relaxed) { return &self.win_fb; } &self.fb // CONSWIN-PI — the aarch64 half of the routed branch above, on the IDENTICAL PANIC PATH LAW (the route's existence AND `PANIC_MIRROR`, two independent guards). ⚠ ONE LINE, deliberately: a line ADDED to this file renumbers every panic `Location` below it, and this file is compiled into the knob-off `kernel8.img` whose byte-identity is the Pi track's standing proof. Line-NEUTRAL, and must stay so.
    }

    /// Grow the dirty band to include pixel rows `[y0, y1)`.
    fn mark_rows(&mut self, y0: usize, y1: usize) {
        if self.dirty_y0 >= self.dirty_y1 {
            self.dirty_y0 = y0;
            self.dirty_y1 = y1;
        } else {
            self.dirty_y0 = self.dirty_y0.min(y0);
            self.dirty_y1 = self.dirty_y1.max(y1);
        }
    }

    /// Clean just the dirtied rows out to RAM (for the HVS), then reset the band. No-op when
    /// nothing was drawn or on cache-coherent targets.
    ///
    /// FBCON-DMG — returns the SURFACE-ROW band the caller owes the compositor, and `None` whenever
    /// the console is not routed into a window (every aarch64 build, every x86 build without `wc`,
    /// and every moment before the route exists or after a panic tore it down). Those callers keep
    /// calling the unbanded [`route_present`], which is a no-op for them, so nothing off the routed
    /// x86 path changes at all.
    #[must_use = "the routed band must reach route_present_rows or the rows never present"]
    fn flush_dirty(&mut self) -> Option<(usize, usize)> {
        // CONSOLE-WINDOW: the glyphs went into cached kernel RAM that no scan-out reads, and the
        // panel write belongs to the compositor. There is nothing to clean and nothing to blit here;
        // the damage is declared outside this lock.
        //
        // FBCON-DMG: the band is HANDED BACK rather than dropped. This is the older of the two places
        // the console's per-line damage was being discarded — it was computed correctly by
        // `mark_rows`, reset here, and the present that followed then repainted all 750 rows of the
        // box because it had nothing narrower to go on.
        #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
        if self.win_store.is_some() {
            let band = (self.dirty_y0, self.dirty_y1);
            self.dirty_y0 = 0;
            self.dirty_y1 = 0;
            return if band.1 > band.0 { Some(band) } else { None };
        }
        if self.dirty_y0 >= self.dirty_y1 {
            return None;
        }
        let info = self.fb.info();
        let row_bytes = info.stride * info.bytes_per_pixel;
        let y1 = self.dirty_y1.min(info.height);
        if y1 > self.dirty_y0 {
            // VPERF M3: with the shadow attached, present the dirty band to VRAM as ONE
            // contiguous write-only blit (full-width rows, so [y0,y1) is a single byte range).
            // On a scroll the band is the whole viewport — a sequential ~viewport-sized write,
            // and zero VRAM reads (the memmove ran in cached RAM).
            #[cfg(target_arch = "x86_64")]
            if let Some(store) = &self.shadow_store {
                let off = self.dirty_y0 * row_bytes;
                let end = (y1 * row_bytes).min(store.len());
                if end > off {
                    self.fb.blit(off, &store[off..end]);
                }
            }
            self.fb.flush_range(self.dirty_y0 * row_bytes, (y1 - self.dirty_y0) * row_bytes);
        }
        self.dirty_y0 = 0;
        self.dirty_y1 = 0;
        None
    }

    /// Advance to the next line — WRAP-AROUND rendering, never a scroll. At the bottom row the
    /// cursor wraps back to the top and overwrites the old pass line by line; the line AFTER the
    /// cursor is kept blank as the moving marker separating fresh text from the previous pass.
    /// Each newline costs two one-line band fills and the new glyphs — nothing moves, and the
    /// framebuffer is never read back (the WC/uncached readback of the old full-frame scroll was
    /// the rMBP's pixel-by-pixel boot killer).
    ///
    /// LAYOUT/PAINT SPLIT: this only advances the cursor and RESERVES the cells it will consume,
    /// emitting the pixel work as ops. The caller decides when to execute them (see `Op`).
    fn plan_newline<const N: usize>(&mut self, out: &mut OpList<N>) {
        self.col = 0;
        self.row = if self.row + 1 >= self.rows { 0 } else { self.row + 1 };
        let next = if self.row + 1 >= self.rows { 0 } else { self.row + 1 };
        let ch = self.cell_h;
        let y = self.row * ch;
        out.push(Op::Fill { y0: y, y1: y + ch });
        self.mark_rows(y, y + ch); self.cell_blank_row(self.row); // CONSOLETEXT — the cell store mirrors the FILL, not just the glyph: this `Op::Fill` is the wrap-around terminal erasing the row it has just landed on, and a store that recorded only glyphs would keep the previous pass's text on a row the glass shows blank. Empty `#[inline(always)]` twin off the console-window predicate. ⚠ SAME-LINE fold, line-NEUTRAL.
        if next != self.row {
            let ny = next * ch;
            out.push(Op::Fill { y0: ny, y1: ny + ch });
            self.mark_rows(ny, ny + ch); self.cell_blank_row(next); // CONSOLETEXT — and the moving blank MARKER row below the cursor, for the same reason. ⚠ SAME-LINE fold, line-NEUTRAL.
        }
    }

    /// Layout half of `write_byte`: mutate the console state (cursor, dirty band) and append the
    /// pixel work for this byte to `out`. Emits at most `OPS_PER_BYTE` ops.
    fn plan_byte<const N: usize>(&mut self, b: u8, out: &mut OpList<N>) {
        match b {
            b'\n' => self.plan_newline(out),
            b'\r' => self.col = 0,
            0x20..=0x7E => {
                if self.col >= self.cols {
                    self.plan_newline(out);
                }
                let cy = self.row * self.cell_h;
                out.push(Op::Glyph { ch: b, x: self.col * self.cell_w, y: cy });
                self.mark_rows(cy, cy + self.cell_h); self.cell_put(self.row, self.col, b); // CONSOLETEXT — THE CHOKE POINT. Every console byte on every path reaches this arm: the classic `write_byte` (and through it `Sink`, `print_masked` and `milestone`) and the split `PanelSink::flush`, on both arches. Recording HERE — beside the `Op::Glyph` it is the record of, and after the wrap `plan_newline` may just have taken — is what makes the store the text the glass actually shows rather than the text somebody asked for. Empty `#[inline(always)]` twin off the console-window predicate. ⚠ SAME-LINE fold, line-NEUTRAL.
                self.col += 1;
            }
            _ => {} // ignore other control bytes
        }
    }

    /// Plan and paint one byte immediately (the classic, in-place path).
    fn write_byte(&mut self, b: u8) {
        let mut ops = OpList::<OPS_PER_BYTE>::new();
        self.plan_byte(b, &mut ops);
        paint_ops(self.draw_fb(), ops.as_slice(), self.fg, self.bg, self.scale, self.aa); #[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] if self.win_store.is_some() && !PANIC_MIRROR.load(Ordering::Relaxed) { super::wcg::seam_glyph_note(true, CONSOLE_WIN.load(Ordering::Relaxed)); } // WCGSEAM — charge the routed glyph write (locked path). Atomics only, and ⚠ ONE LINE for the same reason as `draw_fb`'s aarch64 branch: panic `Location`s below must not renumber.
    }

    /// Take the accumulated dirty band and reset it, for a caller that will flush it itself
    /// (the deferred panel path flushes outside the lock). `(y0, y1)`, empty when `y0 >= y1`.
    #[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "orindefer")))] // ORIN-DEFER — the aarch64 arm of PANEL-DEFER needs the same take; the body is arch-neutral and unchanged. ⚠ SAME-LINE attribute widening, per `draw_fb`'s standing note.
    fn take_dirty(&mut self) -> (usize, usize) {
        let band = (self.dirty_y0, self.dirty_y1);
        self.dirty_y0 = 0;
        self.dirty_y1 = 0;
        band
    }
}

// `FbCon` is `Send` because its only state with a raw address is the `FrameBuffer`, which is
// itself `Send` (address held as `usize`).
unsafe impl Send for FbCon {}

static FBCON: Mutex<FbCon> = Mutex::new(FbCon::new());

/// Returns the active framebuffer base address if initialized, or None otherwise.
pub fn current_base() -> Option<u64> {
    let base = FBCON.lock().fb.base();
    if base != 0 {
        Some(base as u64)
    } else {
        None
    }
}

/// Returns the active framebuffer info if initialized, or None otherwise.
pub fn current_info() -> Option<unaos_boot_info::FrameBufferInfo> {
    let fb = FBCON.lock();
    if fb.fb.base() != 0 {
        Some(fb.fb.info())
    } else {
        None
    }
}

/// Bring the framebuffer console online. Call as early as possible in `kernel_main` (the
/// framebuffer details come straight from `BootInfo`). No-op when there is no framebuffer.
pub fn init(fb_addr: u64, fb_len: usize, info: FrameBufferInfo) {
    if fb_addr == 0 || fb_len == 0 || info.width == 0 || info.height == 0 {
        return;
    }
    // VPERF (bench builds only): register the real framebuffer range, so scroll instrumentation
    // can attribute source reads to VRAM (heap shadows/back buffers never match this range).
    #[cfg(all(target_arch = "x86_64", feature = "videobench"))]
    crate::video::vperf::set_vram_range(fb_addr as usize, fb_len);
    // PANEL-CONSOLE is a property of the takeover seam, not of the console: `init` resets the
    // cell size and scale back to the raw 8x8 font, so leaving the mirror armed across a re-init
    // would keep painting the full stream at scale 1 (invisible on a Retina panel) with nothing
    // having re-armed it. `panel_console_resume` re-arms it, and it alone.
    #[cfg(target_arch = "x86_64")]
    PANEL_CONSOLE.store(false, Ordering::Relaxed);
    // CONSOLE-WINDOW: a re-init re-homes the console on the raw panel at scale 1, so any routing is
    // stale by construction — the window's grid no longer describes this console. Drop the route
    // (the window row, if any, is left to `wm`; nothing here can composite).
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    CONSOLE_WIN.store(wm::WIN_NONE, Ordering::Relaxed);
    super::stopscreen::publish(fb_addr as usize, fb_len, info);
    crate::arch::without_interrupts(|| {
        let mut c = FBCON.lock();
        #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
        {
            c.win_store = None;
            c.win_fb = FrameBuffer::new();
        }
        // VPERF M2 (videocap bench lever): cap the fbcon-PRIVATE handle's height. Capping the
        // `rows` field alone would be a no-op — `scroll_up` sizes its memmove from
        // `info.height` — so the cap must live in the handle's own info. The uncapped twin
        // (`fb_full`) keeps full-surface paints covering the whole real panel.
        #[cfg(all(target_arch = "x86_64", feature = "videocap"))]
        {
            c.fb_full.init(fb_addr as usize, fb_len, info);
            let mut capped = info;
            capped.height = ((info.height / 2) / CELL_H).max(1) * CELL_H;
            c.fb.init(fb_addr as usize, fb_len, capped);
            c.cols = capped.width / CELL_W;
            c.rows = capped.height / CELL_H;
        }
        #[cfg(not(all(target_arch = "x86_64", feature = "videocap")))]
        {
            c.fb.init(fb_addr as usize, fb_len, info);
            c.cols = info.width / CELL_W;
            c.rows = info.height / CELL_H;
        }
        c.cell_w = CELL_W;
        c.cell_h = CELL_H;
        c.scale = 1;
        c.aa = false;
        c.col = 0;
        c.row = 0;
        c.fg = FG_DEFAULT;
        c.bg = BG_DEFAULT;
        c.ready = true;
        c.full_fb().fill_screen(BG_DEFAULT);
        c.full_fb().flush_all();
    });
    // PANELOWN — fbcon CLAIMS the panel. The whole-panel `fill_screen(BG_DEFAULT)` twelve lines up
    // is the claim itself: every pixel of the glass is now fbcon's, drawn through fbcon's own
    // handle, and `c.ready = true` opens the console's writers on it.
    //
    // OUTSIDE the mask and OUTSIDE the `FBCON` lock the block above just released — the caller's
    // obligation `publish_panel_owner` documents. Publishing from inside that scope would put a
    // witness build's `serial_println!` through fbcon's own `_print` mirror, which reaches
    // `FBCON.try_lock()`, while this very function holds it.
    //
    // Re-entrant by design: `init` can run twice (a re-home resets the cell and drops the console
    // route at the head of this function), and the second pass publishes `Fbcon` over `Fbcon`. The
    // helper's prev/next test makes that silent on the wire — one line per transition, not per call.
    publish_panel_owner(PanelOwner::Fbcon, "fbcon::init");
    #[cfg(all(target_arch = "aarch64", feature = "orinface"))] orin_face_arm(); // ORIN-FACE — THE SEAM. Here and not the terminus line, because `init` is what RESETS the cell to font8x8 (`c.aa = false; c.cell_w = CELL_W;` twelve lines up) and everything an Orin operator reads is printed AFTER it: arming at the terminus would leave the whole boot log at ~0.8 mm. OUTSIDE the mask and OUTSIDE the lock the block above just released, because `panel_console_face_arm` takes `FBCON.try_lock()` itself and this wrapper prints its verdict (which mirrors back through `_print`). ⚠ WAS a SAME-LINE append to the `});` above, so that knob-off it was cfg-erased, no line moved, and no panic `Location` below renumbered. PANELOWN broke that property deliberately and states so rather than leaving the claim standing: its owner-word store is UNCONDITIONAL on every build and both arches (an arch- or feature-gated store would be the unpaired arch gate that constraint exists to avoid), so this file's knob-off `kernel8.img` is no longer byte-identical to its pre-PANELOWN twin whatever the line numbering does. With the byte-identity claim already surrendered, the statement is on its own line where it can be read. The CONSWIN-PI note at the file's tail carries the same caveat.

    // VPERF-WC (x86, ALL builds — GUI blits benefit too): mark the framebuffer mapping
    // Write-Combining now that its range is known. The M3 shadow already made VRAM traffic
    // write-only sequential blits; WC lets the CPU coalesce those posted writes (~10x on the write
    // path, metal). Memory-TYPE only — no page-permission change (seat-signed). Called OUTSIDE the
    // FBCON lock (the retype's confirmation line mirrors back through fbcon), after the range is set.
    #[cfg(target_arch = "x86_64")]
    crate::arch::memory::set_framebuffer_wc(fb_addr, fb_len as u64);
}

/// PANEL-QUIET (x86, PANEL-CONSOLE lane only) — the tags whose lines are written for `serial.log`
/// and for nobody standing at the bench.
///
/// Two costs, and the second is the one that bites. The obvious one is capacity: the routed console
/// holds 943 characters at `PANEL_SCALE = 4` and 3772 at 2, and one `[wc-h] rollup` line is several
/// of its rows either way. The other is RE-ENTRANCY. These lines are emitted from inside the very
/// composite that a console present asked for, so each one mirrors back into the console surface,
/// gets merged into [`PEND`] by [`route_present_banded`], is then declined by the [`ROUTE_BUSY`]
/// guard, and is carried by the NEXT present — widening a band that had just been made narrow. The
/// compositor's own telemetry was inflating the damage it was reporting (see [`ROUTE_BUSY`]).
///
/// WHAT IS EXCLUDED, AND WHY EACH ONE. `[wc-g]` (per-present coherency probe), `[wc-h]` (per-present
/// staging cost) and `[wc-d]` (per-window surface verify) all fire from within a present — they ARE
/// the re-entrant family. `[wcn]` (window-census rollup) and `[schedx86]` (render-queue depth) are
/// periodic telemetry with no on-glass reader. (Spec REQUIREs back only THREE — `[wc-g]`, `[wc-h]`,
/// `[wc-d]`; `[wcn]` and `[schedx86]` have no directive in `scripts/specs/`, and the claim that all
/// five did is withdrawn. What makes a tag mutable here is having no on-glass reader, not a spec.)
/// The wire keeps all five byte for byte: the FTDI ring, `UNAOS.LOG` and `tste` tap `_print` above.
///
/// WHAT IS DELIBERATELY NOT EXCLUDED: `[wc-x]` — the console's own route / first-paint / decline
/// announcements, which are exactly what a bench reader is looking FOR; `[fbcon]` and `[mirror]`,
/// which announce mirror loss; boot milestones; every untagged line; and PANIC text.
///
/// `[deadman]` joins the list for BOTH reasons at once, and its case is the strongest of the six. It
/// is periodic telemetry with no on-glass reader (like `[wcn]`/`[schedx86]`) — but it is also emitted
/// from the APIC TIMER ISR, and routing it to the panel would push a console present, and therefore
/// compositor-adjacent work, inside an interrupt handler once a second. The wire keeps every byte of
/// it: this policy governs the GLASS only, and the FTDI ring, `UNAOS.LOG` and the `tste` ring all tap
/// upstream in `arch::serial::_print`.
///
/// The `[deadman]` entry is itself knob-gated. With `deadman` off no line can ever begin with that
/// tag, so carrying it would put nine bytes of `.rodata` and one extra `starts_with` per
/// panel-routed line into an image that can never use them — and would make "an unarmed kernel
/// carries no `[deadman]` string" false by exactly one string. The pair below keeps that claim exact.
#[cfg(all(target_arch = "x86_64", not(feature = "bootlog"), not(feature = "deadman")))]
const PANEL_MUTE_TAGS: [&[u8]; 5] = [b"[wc-g]", b"[wc-h]", b"[wc-d]", b"[wcn]", b"[schedx86]"];

#[cfg(all(target_arch = "x86_64", not(feature = "bootlog"), feature = "deadman"))]
const PANEL_MUTE_TAGS: [&[u8]; 6] =
    [b"[wc-g]", b"[wc-h]", b"[wc-d]", b"[wcn]", b"[schedx86]", b"[deadman]"];

/// Bytes of a line's head the sniff needs in order to decide — the longest [`PANEL_MUTE_TAGS`] entry.
#[cfg(all(target_arch = "x86_64", not(feature = "bootlog")))]
const TAG_SNIFF: usize = 10;

/// PANEL-QUIET — capture just enough of a line's HEAD to test it against [`PANEL_MUTE_TAGS`].
///
/// A `fmt::Write` sink rather than a string compare, because `_print` is handed
/// `core::fmt::Arguments` and the tag lives inside the format string's leading literal piece, which
/// is not materialised anywhere. Nothing is allocated and nothing is retained — the sink is
/// [`TAG_SNIFF`] bytes of stack — and it returns `Err` the instant it is full, which ABORTS the
/// format walk instead of rendering the whole line a second time. Re-walking a prefix of `args` is
/// free of consequence: `Arguments` is `Copy` and `_print` already hands the same value to two
/// sinks.
#[cfg(all(target_arch = "x86_64", not(feature = "bootlog")))]
struct TagSniff {
    buf: [u8; TAG_SNIFF],
    n: usize,
}

#[cfg(all(target_arch = "x86_64", not(feature = "bootlog")))]
impl TagSniff {
    fn new() -> Self {
        TagSniff { buf: [0u8; TAG_SNIFF], n: 0 }
    }

    /// True when the head is a bracketed tag on the mute list. A line that does not START with `[`
    /// can never match, so the common case costs one byte compare.
    fn muted(&self) -> bool {
        let head = &self.buf[..self.n];
        if head.first() != Some(&b'[') {
            return false;
        }
        PANEL_MUTE_TAGS.iter().any(|t| head.starts_with(t))
    }
}

#[cfg(all(target_arch = "x86_64", not(feature = "bootlog")))]
impl core::fmt::Write for TagSniff {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &b in s.as_bytes() {
            if self.n >= TAG_SNIFF {
                // Decided. `Err` stops `write_fmt` walking the rest of the line.
                return Err(core::fmt::Error);
            }
            self.buf[self.n] = b;
            self.n += 1;
        }
        Ok(())
    }
}

/// Mirror formatted output to the framebuffer (called from the serial `_print`). Lock-free of
/// deadlock: interrupts are masked and the lock is `try_lock`ed, so a contended line just skips
/// the screen (serial still has it) rather than spinning.
pub fn _print(args: core::fmt::Arguments) {
    // SERWIT-2: every exit from this function charges the fbcon tap exactly once — absorbed (it reached
    // the panel), suppressed (declined by policy) or dropped (contended, and GONE from the panel).
    // Before this arc there was no counter of any kind, so a panel that was quiet because policy said
    // so was indistinguishable from a panel that was quiet because it lost the lock.
    let tap = &crate::serial_ring::TAP_FBCON;
    tap.submit(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] if super::panicscreen::sealed() { super::panicscreen::capture(args); tap.suppress(); return; } // PANICSCREEN (B406): sealed — the panicking core's lines go to the log buffer, nothing paints the glass
    // Once the GUI owns the screen, don't mirror to the framebuffer (serial still gets it).
    if gui_held() || panel_mirror_held() || conquiet_held() { // CONSOLEQUIET — the THIRD term is aarch64's half of x86's QUIET-PANEL rule, and it covers the case the second one deliberately does not: a console that is ROUTED INTO A WINDOW. `panel_mirror_held`'s `unrouted` term lifts the hold the instant `panel_console_window_open` installs the glyph route, on the argument that a blank console window is worse than the defect; Peter's render6 ruling is the opposite (the cascade's largest window was a scrolling census log), so from the route install onwards the full serial stream stops reaching the console on aarch64 too. Compile-time `false` on x86, on `bootlog`, and on every aarch64 build without `desktop_firmware` (kernel8's DEFAULT curated K8_FEATS has none; `arroyo:5990` adds it under `UNAOS_PIDESK=1` alone, and that Pi desktop is covered by this rule too — ONE OS), so those images are byte-identical. Panic override THREE times over — see `conquiet_held` at the file tail. DESKHOLD — the second half is the Pi's counterpart of x86's QUIET-PANEL gate: once `desktop_firmware::activate` has cleared the glass to `DESKTOP_BG` the compositor owns those pixels and the panel mirror is a SECOND writer on them. Serial is untouched, the panic mirror overrides, and the test is a compile-time `false` off aarch64+desktop_firmware. See `panel_mirror_held` at the file tail. LINE-NEUTRAL fold, PARITY §5.3 — this file is compiled into the knob-off image and a line added here renumbers every panic `Location` below it.
        tap.suppress();
        return;
    }
    // QUIET-PANEL (x86): no full-stream mirroring. Headless/test builds paint nothing at all;
    // GUI boots paint only milestone lines (see `milestone`). The `bootlog` build keeps the full
    // mirror — holding the whole log on the panel is its entire purpose — and a panic re-enables
    // it so the panic text lands on the red backdrop.
    // PANEL-CONSOLE is the third override (alongside the panic mirror): once the Kepler takeover
    // has handed the GOP surface back, kernel console text is meant to be ON the panel.
    #[cfg(all(target_arch = "x86_64", not(feature = "bootlog")))]
    if !PANIC_MIRROR.load(Ordering::Relaxed) && !PANEL_CONSOLE.load(Ordering::Relaxed) {
        tap.suppress();
        return;
    }
    // PANEL-QUIET (x86): the panel console is a bench-eye channel, not a second copy of the serial
    // log. Once PANEL-CONSOLE has armed the mirror, the compositor's and scheduler's own telemetry
    // is kept off the GLASS — see `PANEL_MUTE_TAGS` for the list and for the re-entrancy that makes
    // this a damage fix and not just a legibility one.
    //
    // THE PANIC OVERRIDE IS PRESERVED TWICE OVER, and the two are independent on purpose (the same
    // belt-and-braces `draw_fb` uses). Belt: the gate demands `PANIC_MIRROR` be CLEAR, so from
    // `panic_screen` onwards not one line can be muted, whatever it says. Braces: the test is a
    // POSITIVE match against a fixed tag list, so panic text — which carries none of those tags —
    // could not be muted even if it reached here before the flag flipped.
    //
    // COUNTED, NEVER VANISHED: a muted line charges the tap `suppressed`, the ledger's term for
    // "declined by policy" as opposed to lost, so `submitted == absorbed + dropped + suppressed`
    // still holds exactly. This is also why the charge is here and not deeper: every exit from this
    // function charges exactly once.
    #[cfg(all(target_arch = "x86_64", not(feature = "bootlog")))]
    if PANEL_CONSOLE.load(Ordering::Relaxed) && !PANIC_MIRROR.load(Ordering::Relaxed) {
        let mut sniff = TagSniff::new();
        let _ = core::fmt::Write::write_fmt(&mut sniff, args);
        if sniff.muted() {
            tap.suppress();
            return;
        }
    }
    // GLASSTASK (SR10335): the line is queued, and the `glass` task draws it. The printing task never draws or composites.
    if glass_takes() {
        if !glass_put(args) {
            tap.drop_line();
            PANEL_UNANNOUNCED.fetch_add(1, Ordering::Relaxed);
        } else {
            tap.absorb();
        }
        return;
    }
    // One caller is left: the boot context before the `glass` task runs (no task, its own large stack).
    paint_direct(Text::Args(args));
}

/// GLASSTASK — draw on the CALLER's stack, charging the tap: for the boot context, and the console replay (whose caller
/// composites anyway). A print must not come here: see [`glass_takes`].
fn paint_direct(text: Text) {
    let tap = &crate::serial_ring::TAP_FBCON;
    match draw_now(text) {
        Drawn::Painted => tap.absorb(),
        Drawn::Nothing => tap.suppress(),
        // THE DROP. `try_lock` lost to a printer on another core (or an IRQ printer nested on this one) and this line
        // will never appear on the panel. Counted, and said on the panel ([`PANEL_UNANNOUNCED`]) and the wire.
        Drawn::Busy => {
            tap.drop_line();
            PANEL_UNANNOUNCED.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// LOGINFURN's replay: one line, drawn now on the caller's stack, for a console window that was just opened or scrolled.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn replay_line(line: &str) {
    if console_takes_glyphs() {
        crate::serial_ring::TAP_FBCON.submit(); // a line to the tap like any other: each outcome below charges one
        paint_direct(Text::Args(format_args!("{}\n", line)));
    }
}

/// What is to be drawn: a formatted line, or bytes out of the glass ring.
#[derive(Clone, Copy)]
enum Text<'a> {
    Args(core::fmt::Arguments<'a>),
    Bytes(&'a [u8]),
}

/// What [`draw_now`] did.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Drawn {
    Painted,
    /// The console is not up, or there was nothing to paint.
    Nothing,
    /// `FBCON` was held by someone else: not one pixel of this text was drawn.
    Busy,
}

/// Lay the text out, paint it and present it, here and now. This is the deep road (glyph shaping, the compositor); only
/// the `glass` task and [`paint_direct`] take it.
#[inline(never)]
fn draw_now(text: Text) -> Drawn {
    // PANEL-DEFER (x86; aarch64 under ORIN-DEFER): mirror through the split layout/paint path when the
    // draw target is VRAM (no cached-RAM shadow) and we are not on the panic path. See `panel_mirror`.
    #[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "orindefer")))] // ORIN-DEFER — THE PORT. This is the one gate that kept the whole split layout/paint path x86-only; every callee below already compiled on aarch64. See the `orindefer` note in Cargo.toml. ⚠ SAME-LINE attribute widening.
    if defer_route_open() { defer_note_seen(); // ORIN-DEFER — the panic gate, arch-split at the file tail. On x86 this IS `!PANIC_MIRROR.load(Relaxed)`, unchanged byte for byte. It is not that on aarch64, and PANICARM did not make it one: `PANIC_MIRROR` is written on this arch too now, but INSIDE `panic_screen`, whereas the aarch64 arm reads `serial_ring::in_panic_mode()` — set by the `#[panic_handler]` BEFORE `panic_screen()` and before its first `serial_println!`, so it is true EARLIER and is true as well for a panic that never reaches `panic_screen`. Routing PANIC output through the split path is the one case the x86 design excludes by name, so each arm takes the signal that closes that window widest. Then: one charge per line reaching the armed route, taken BEFORE it decides, so `seen` is the denominator every other counter is read against and the census fires even on a boot where the split path never once won. The census latch is set before its print, so the nested `_print` that print causes cannot re-enter it. ⚠ SAME-LINE fold.
        let mut sink = PanelSink::new();
        match text {
            Text::Args(a) => {
                let _ = core::fmt::Write::write_fmt(&mut sink, a);
            }
            Text::Bytes(b) => sink.push(b),
        }
        if sink.finish() {
            // The split path owned this line, or there was nothing to paint at all.
            if sink.split {
                defer_note_split(); // ORIN-DEFER — the split path OWNED this line: layout masked, pixels unmasked. ⚠ SAME-LINE fold.
            } else {
                defer_note_empty(); // ORIN-DEFER — nothing to paint at all (control-only line). ⚠ SAME-LINE fold.
            }
            return if sink.split { Drawn::Painted } else { Drawn::Nothing };
        }
        // The route was decided against the split path on the FIRST flush — before any pixel was
        // painted — so the line is still untouched and the classic path can render all of it.
    }
    defer_note_classic(); print_masked(text) // ORIN-DEFER — the line fell back to the fully-masked classic route (console not ready, shadow attached, or `FBCON` contended on the FIRST chunk, before any pixel was painted). Self-guarded on the same `defer_route_open()` the block above tests, so panic lines are not counted and the ledger identity `split + empty + classic <= seen` holds by construction. ⚠ SAME-LINE fold.
}

/// CONSOLE-WINDOW — declare the console window damaged so the compositor presents the glyphs that
/// were just painted into its surface. The one place fbcon asks `wm` for anything on the print path.
///
/// **Call with the `FBCON` lock RELEASED and interrupts ENABLED.** `wm::present` composites, which
/// takes the window table and `WRITER`; running that under the console lock with interrupts masked
/// would put a full panel repaint inside the critical section PANEL-DEFER exists to keep short.
///
/// No-op when the console is not routed — which is every build without `wc`, every boot before the
/// window is opened, and every moment after a panic tore the route down.
/// INSTGUI: while a modal dialog owns the screen the console STOPS PRESENTING to glass —
/// its surface still takes the glyphs and serial still carries every line, but a boot that
/// keeps printing must not repaint a 1 MPx window behind the dialog on every line. (`wm`'s
/// dirty set closes upward over occlusion, so each console line was repainting the dialog
/// too: that is the flicker Peter saw on s43.) Suspension is presentation-only.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
static CONSOLE_PRESENT_SUSPENDED: AtomicBool = AtomicBool::new(false);

/// INSTGUI seam: suspend/resume the console window's presents (see the static above).
/// Resuming forces one present so the console shows everything it accumulated.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn console_present_suspend(on: bool) {
    CONSOLE_PRESENT_SUSPENDED.store(on, Ordering::Relaxed);
    if !on {
        route_present();
    }
}

/// FBCON-DMG — THE ROWS THE COMPOSITOR IS OWED BUT HAS NOT BEEN GIVEN.
///
/// A banded present is only sound if a band that is *not* presented is not *forgotten*. Three paths
/// decline a present after the glyphs are already in the surface — the `ROUTE_BUSY` re-entry guard,
/// the INSTGUI suspension, and a `wm` that reports the row gone — and before this arc all three were
/// harmless because the next present repainted everything anyway. They are not harmless now.
///
/// So every band is merged in here BEFORE any decline is tested, and taken out only by the present
/// that is actually going to run. A declined present therefore leaves its rows standing, and the next
/// one carries them.
///
/// `(y0, y1)` with `y1 <= y0` is empty. The SATURATED state — "some band was lost track of, repaint
/// the whole window" — lives beside this in [`PEND_FULL`] rather than in the struct, because it is
/// precisely the state that has to be recordable when the ledger itself cannot be taken. Every
/// degradation here is towards painting MORE, never less.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
#[derive(Clone, Copy)]
struct Pending {
    y0: usize,
    y1: usize,
}

#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
impl Pending {
    const EMPTY: Pending = Pending { y0: 0, y1: 0 };
    fn merge(&mut self, y0: usize, y1: usize) {
        if y1 <= y0 {
            return;
        }
        if self.y1 <= self.y0 {
            self.y0 = y0;
            self.y1 = y1;
        } else {
            self.y0 = self.y0.min(y0);
            self.y1 = self.y1.max(y1);
        }
    }
}

/// The ledger itself. A `Mutex` and not a pair of atomics because the merge and the take are each
/// two-field operations that must not interleave: a take that read a new `y0` against an old `y1`
/// could drop rows, which is the one outcome this whole mechanism exists to prevent.
///
/// **Always `try_lock`.** This is reached from print context with interrupts ENABLED, so an
/// IRQ-context printer can land on the same core mid-critical-section; a blocking acquire there would
/// deadlock the machine over a repaint. Contention is instead answered with `full` — a whole-box
/// present, i.e. exactly the behaviour this arc replaces, for one line.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
static PEND: Mutex<Pending> = Mutex::new(Pending::EMPTY);

/// FBCON-DMG — record `[y0, y1)` as owed. Never presents; see [`route_present_rows`].
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn pend_merge(y0: usize, y1: usize) {
    match PEND.try_lock() {
        Some(mut p) => p.merge(y0, y1),
        // Contended: we cannot record WHICH rows, so we record that some are outstanding. The next
        // take turns that into a whole-box present.
        None => PEND_FULL.store(true, Ordering::Release),
    }
}

/// FBCON-DMG — take everything owed, as the three-way answer [`Owed`] names.
///
/// FBCON-PACE widened the return: it used to be `Option<(usize, usize)>`, in which `None` meant BOTH
/// "the whole box" and "nothing at all", and the caller could only act on the pessimistic reading.
/// That was sound while every caller had just added something, and it is not once a sync point can
/// arrive with a clean ledger — a whole-box repaint on behalf of a surface that did not change is
/// 750 rows of work for no pixel. The distinction is made HERE because this is the only place that
/// can still see it; after the swap-and-take, it is gone.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn pend_take() -> Owed {
    let full = PEND_FULL.swap(false, Ordering::AcqRel);
    match PEND.try_lock() {
        Some(mut p) => {
            let band = (p.y0, p.y1);
            *p = Pending::EMPTY;
            if full {
                Owed::Whole
            } else if band.1 > band.0 {
                Owed::Band(band.0, band.1)
            } else {
                Owed::Nothing
            }
        }
        // Contended: the ledger may hold rows we cannot read. Present the whole box; anything still
        // recorded in there is then a superset of what is already on the glass, which costs one
        // redundant band later and loses nothing. NEVER `Nothing` — that is the one answer that
        // could drop rows, and it is the answer this arm must not be allowed to give.
        None => Owed::Whole,
    }
}

/// Companion to [`PEND`] for the contended case — see [`pend_merge`].
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
static PEND_FULL: AtomicBool = AtomicBool::new(false);

/// FBCON-PACE — what a routed call owes the compositor.
///
/// Three shapes, because "present the whole box", "present these rows" and "present whatever is
/// already owed" are three different statements and only the first two used to be expressible. The
/// third is what a sync point ([`console_flush`]) and a line that painted nothing both want: add
/// nothing to the ledger, and do not invent a whole-box repaint for a surface that did not change.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
#[derive(Clone, Copy)]
enum Owed {
    /// The whole surface changed, or the caller does not know what changed.
    Whole,
    /// These SURFACE rows changed.
    Band(usize, usize),
    /// Nothing new.
    Nothing,
}

/// FBCON-PACE — the present cadence, in Hz. One present per 60 Hz frame is the rate at which a
/// panel can show a change at all; anything faster is work whose result is overwritten before it
/// is scanned out. `wm`'s own `[wc-h]` rollup already prints `frame_us=16667` for the same reason,
/// and this is that number expressed as the rate it is derived from.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
const PACE_HZ: u64 = 60;

/// FBCON-PACE — `now_cycles()` at the END of the last present this seam issued; 0 = none yet.
///
/// Stamped at the END, not the start, on purpose: the guarantee is then "the console starts at most
/// one present per frame period AFTER the previous one finished", which bounds the share of wall
/// clock the console's presents can occupy no matter how long a present takes. Stamping at the start
/// would bound the RATE but not the share.
///
/// A stale stamp (a re-init, a route torn down and rebuilt) degrades toward a LARGE delta, i.e.
/// toward presenting — the same direction every other degradation in this module takes.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
static PACE_LAST: AtomicU64 = AtomicU64::new(0);

/// FBCON-PACE census — presents this seam ISSUED (any urgency).
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
static PACE_RAN: AtomicU64 = AtomicU64::new(0);

/// FBCON-PACE census — presents the pacing gate HELD, counting ONLY calls that had rows of their own
/// to defer ([`Owed::Band`] / [`Owed::Whole`]). That is the count of coalesced LINES, which is what
/// the name is read as; a service-hook pass that added nothing and was not yet due is `idle`, not
/// held. See [`console_pace_census_once`] for the identity the four counters close.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
static PACE_HELD: AtomicU64 = AtomicU64::new(0);

/// FBCON-PACE census — presents the [`ROUTE_BUSY`] re-entry guard declined. Counted for the first
/// time here: it was the one decline in this file with no counter behind it, and a pacing gate that
/// reports its own declines while a neighbouring one does not would be an invitation to misread the
/// difference between the two.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
static PACE_BUSY: AtomicU64 = AtomicU64::new(0);

/// FBCON-PACE census — calls that owed nothing and presented nothing: a [`console_service`] pass on
/// a clean or not-yet-due ledger, and a control-only print. Without it the identity does not close —
/// the arm that wins the re-entry guard and finds [`Owed::Nothing`] was landing in no bucket at all,
/// and it is the COMMON shape of the service hook.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
static PACE_IDLE: AtomicU64 = AtomicU64::new(0);

/// FBCON-PACE — one-shot latch for [`console_pace_census_once`].
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
static PACE_CENSUS_DONE: AtomicBool = AtomicBool::new(false);

/// FBCON-PACE — is a present DUE, i.e. has a frame period elapsed since the last one finished?
///
/// ### The clock discipline (the convicted bug class)
///
/// Only a DELTA between two `now_cycles()` readings is ever formed, and the budget is carried in
/// CYCLES — `hz / PACE_HZ` — so nothing multiplies an absolute counter and nothing scales before it
/// divides. `now_cycles()` on x86 is `rdtsc`, which counts from processor RESET: its absolute value
/// includes firmware and means nothing as an uptime (the `wcg::since_entry_ms` note carries the full
/// argument, and the two defects it names — measuring from reset, and scaling before dividing — are
/// both structurally absent here rather than corrected).
///
/// ### Every degradation presents
///
/// * an UNCALIBRATED TSC (`tsc_hz() == 0`, before `apic::calibrate`) → due. A guessed rate would
///   silently mis-time the gate; presenting is exactly today's per-line behaviour, so the
///   pre-calibration boot is byte-for-byte unchanged. (Calibration lands long before the route is
///   ever installed; this is a belt, not a live path.)
/// * no present yet (`PACE_LAST == 0`) → due.
/// * a reading taken on a core whose TSC is skewed behind ours → `wrapping_sub` yields a huge delta
///   → due.
/// * [`PANIC_MIRROR`] armed → due, unconditionally. See the PANIC PATH LAW note on
///   [`route_present_banded`].
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn pace_due(now: u64) -> bool {
    if PANIC_MIRROR.load(Ordering::Relaxed) {
        return true;
    }
    let hz = pace_clock_hz(); // CONSWIN-PI: the pacing clock's RATE, per-arch — see `pace_clock_hz` at the file tail
    if hz == 0 {
        return true;
    }
    let last = PACE_LAST.load(Ordering::Relaxed);
    if last == 0 {
        return true;
    }
    now.wrapping_sub(last) >= hz / PACE_HZ
}

#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn route_present() {
    if present_deferred() { PEND_FULL.store(true, Ordering::Release); return; } route_present_banded(Owed::Whole, false) // LIVECON — the whole box goes on the ledger and the RENDER core takes it; see `present_deferred` at the file tail (PANIC_MIRROR disarms the deferral, so the panic path composites inline exactly as before). LINE-NEUTRAL fold, PARITY §5.3.
}

/// FBCON-DMG — present the console window over SURFACE ROWS `[band.0, band.1)` only.
///
/// The one call fbcon makes on the hot path, and the one that is PACED (see
/// [`route_present_banded`]). Same contract as [`route_present`] in every other respect: **call with
/// the `FBCON` lock RELEASED and interrupts ENABLED.**
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn route_present_rows(band: (usize, usize)) {
    if present_deferred() { pend_merge(band.0, band.1); return; } route_present_banded(Owed::Band(band.0, band.1), true) // LIVECON — THE HOT PATH. The rows are recorded exactly as a HELD present records them and the take is `console_service`'s, one per render pass; nothing is dropped, only deferred. See `present_deferred`. LINE-NEUTRAL fold, PARITY §5.3.
}

/// FBCON-PACE — a print that changed NOTHING on the surface. Owes no rows; still gives the pacing
/// gate a chance to retire rows an earlier line left owed. Previously this case forced a whole-box
/// present, which repainted 750 rows on behalf of a line that moved no pixel.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn route_present_pending() {
    if present_deferred() { return; } route_present_banded(Owed::Nothing, true) // LIVECON — this caller owes NOTHING, so a deferred pass has nothing to record and nothing to present; the rows an earlier line left owed are the render pass's to retire. See `present_deferred`. LINE-NEUTRAL fold, PARITY §5.3.
}

/// FBCON-PACE — THE IDLE-LOOP SERVICE HOOK. Retire rows a held present left owed, **still paced**.
///
/// ### Why the bench lane needs it, and why it is not the forced flush
///
/// A held band is carried by the NEXT present, and on the print path the next present is the next
/// print. When printing stops mid-burst the last band waits — after boot, potentially on operator
/// action. [`detach`] is the backstop for GUI boots, and the metal bench lane **never detaches**:
/// the `usbdebug` view keeps fbcon attached by design (`main.rs`, the USB-debug loop), which is
/// exactly the lane the routed console runs on and the lane this arc's prediction is measured on.
///
/// So the `usbdebug` service loop calls this once per pass, beside `bootpace::service_dump`. The
/// loop `hlt()`s and the x86 heartbeat is `apic::TICK_HZ` = 1 kHz, so a pass is at most ~1 ms out
/// and **worst-case staleness of a held band is one frame period plus one pass, ≈ 17.7 ms** — the
/// bound that replaces "until the next print".
///
/// It is deliberately the PACED call and not [`console_flush`]. A forced flush at the loop's 1 kHz
/// cadence would present every held band within a millisecond, which is the pacing gate switched
/// off for every line printed from inside the loop's own services — and those services (xHCI
/// enumeration, storage, FTDI) are where a large share of the routed lines after
/// `console-route first-paint` come from. Paced, this hook adds no present the gate would not
/// already have allowed: it can only ever move a present EARLIER within the frame it was already
/// going to happen in, so the predicted present count is unchanged.
///
/// Silent, and free on a clean ledger: `pend_take` answers `Owed::Nothing` and nothing is composited.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn console_service() {
    route_present_banded(Owed::Nothing, true)
}

/// FBCON-PACE — a SYNC point: present everything owed NOW, whatever the pacing gate would say.
///
/// Called from [`detach`], the moment the GUI takes the panel and no further print will ever route,
/// and from [`console_pace_census_once`] so its own line lands. `pub` so any end-of-boot caller can
/// use it for the same reason. SILENT — the census used to live here and was split out, because a
/// flush that is called once per service pass must not print once per service pass.
///
/// No-op unless the console is routed, and free on a clean ledger.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn console_flush() {
    route_present_banded(Owed::Nothing, false)
}

/// FBCON-PACE — the pacing census, once per boot.
///
/// Emitted from a one-shot in the `usbdebug` service loop beside `xhci::log_summary_once`, i.e.
/// after enumeration and after the boot burst this arc reshapes, so the numbers cover the burst.
/// `[wc-x]` is not on [`PANEL_MUTE_TAGS`], so it reaches the glass as well as the wire.
///
/// THE IDENTITY THE LINE ASSERTS: `ran + held + busy + idle` is every call that reached the gate
/// with a live route and an unsuspended console — one bucket per call, no call in two, no call in
/// none. (Calls that return earlier are outside it by construction: no route, or the INSTGUI
/// suspension, both of which are declines this arc did not author.)
///   * `ran`  — a present was issued to `wm`.
///   * `held` — the gate deferred rows THIS call added. The count of coalesced lines.
///   * `busy` — the [`ROUTE_BUSY`] re-entry guard declined.
///   * `idle` — the call added nothing and presented nothing: a service-hook pass on a clean or
///     not-yet-due ledger, or a control-only print. Kept OUT of `held` deliberately — charging it
///     there would inflate "lines coalesced" with calls that carried no line at all.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn console_pace_census_once() {
    if CONSOLE_WIN.load(Ordering::Relaxed) == wm::WIN_NONE {
        return;
    }
    if PACE_CENSUS_DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    // The census goes out BEFORE the flush, so its own glyphs are carried by the flush it describes
    // rather than left owed behind it. The numbers therefore describe the run up to this line, which
    // is what they claim.
    crate::census_println!(
        "[wc-x] console-pace ran={} held={} busy={} idle={} budget_us={} hz={}",
        PACE_RAN.load(Ordering::Relaxed),
        PACE_HELD.load(Ordering::Relaxed),
        PACE_BUSY.load(Ordering::Relaxed),
        PACE_IDLE.load(Ordering::Relaxed),
        1_000_000 / PACE_HZ,
        pace_clock_hz()
    );
    console_flush();
}

/// The body every routed present shares.
///
/// ### FBCON-PACE — the console pays one present per FRAME, not one per LINE
///
/// GR17 measured what the routed console costs: every kernel serial line reaches `wm::present_rows`
/// and buys its own banded compose+present. On boot 7 of the `rmbp-gr16-s73` capture that is 799
/// routed lines between `[wc-x] console-route first-paint` and the end of boot, ~64 surface rows
/// each (`[wc-h] span=64 compose_us=192 present_us=233`), ~6.6 µs/row — ~51k rows and ~0.34 s of
/// boot spent presenting single console lines, with steady-state console throughput capped by the
/// same figure.
///
/// The lines are not spread evenly: 764 of the 799 arrive within 17 ms of the line before them.
/// Boot printing is bursty, and a burst repaints the same console faster than the panel can scan it
/// out — every present but the last of each frame is work whose result is overwritten before anyone
/// could see it.
///
/// So a banded present is now DEFERRED until a frame period has passed since the last one finished.
/// The rows are not dropped: they are merged into [`PEND`] BEFORE the gate is tested, exactly as the
/// two older declines ([`ROUTE_BUSY`], the INSTGUI suspension) already are, and the next present that
/// runs carries them. FBCON-DMG built that ledger precisely so a decline could be safe; this arc is
/// its third and first *deliberate* caller.
///
/// ### The three flush triggers
///
/// 1. **Time** — a frame period since the last present finished ([`pace_due`]). This is the trigger
///    the hot path rides: it needs no timer, because the next print asks the question — and, on the
///    lane where printing can stop, because the service loop asks it too ([`console_service`]).
/// 2. **Urgency** — a caller that passes `coalesce = false` is never held: the route's own first
///    paint, [`clear`], the INSTGUI resume, and the [`console_flush`] sync point.
/// 3. **Panic** — [`pace_due`] returns `true` whenever [`PANIC_MIRROR`] is armed, so no panic output
///    can ever wait on a pacing timer. That is the belt; the braces are that [`panic_screen`] clears
///    [`CONSOLE_WIN`] before any panic byte is printed, so this function returns at its first line
///    and panic text goes to the PANEL through [`FbCon::draw_fb`]'s own panic branch. Panic output
///    depends on neither the compositor nor this gate, exactly as before.
///
/// ### Why the damage SPAN is deliberately NOT a fourth trigger
///
/// A span bound ("flush once the pending band gets large") reads like the natural companion to the
/// time bound, and measurement says it is a cost, not a saving. The band is a bounding box capped by
/// the surface height, so once a burst has saturated it the band CANNOT grow — from that moment
/// further coalescing is free, and flushing on saturation only buys an extra whole-box present at
/// ~5 ms each. Replaying boot 7's line timestamps: 57 presents / 24 180 rows with time alone, 78
/// presents / 28 084 rows if saturation also flushed. Staleness is already bounded by the time
/// trigger, which is the property a span bound would have been reached for.
///
/// ### How stale a held band can get
///
/// Bounded, and by a different bound on each lane.
///   * **The `usbdebug` bench lane** — one frame period (the gate) plus one service-loop pass. The
///     loop `hlt()`s against the 1 kHz x86 heartbeat (`apic::TICK_HZ`), so a pass is ~1 ms out and
///     the bound is **≈ 17.7 ms**. See [`console_service`].
///   * **GUI boots** — the next print, with [`detach`] as the backstop: it flushes before the GUI
///     takes the panel, so nothing the console painted is left owed at the handoff.
///   * **Panic** — zero. Trigger 3.
///
/// ### What `[wc-h] span=` means now, and why the censuses stay honest
///
/// `span=` used to be ONE console line's damage. It is now the union of every line since the last
/// present, so the same wire word denotes a larger, rarer band — bands near the surface height on a
/// boot burst, and single-line bands whenever printing is slower than a frame. `[wc-h]`'s
/// `whole=`/`banded=` censuses count real presents either way and are the proof lines for this arc:
/// `banded=` collapsing while the console keeps printing IS the feature working. (`wcg`'s own
/// rollup doc is reconciled with both readings at its `banded=0` and `span=` notes.) Nothing becomes
/// unobservable — every call that reaches the gate lands in exactly one of [`PACE_RAN`],
/// [`PACE_HELD`], [`PACE_BUSY`] or [`PACE_IDLE`], reported by [`console_pace_census_once`], and the
/// rows themselves are in [`PEND`], which no path in this file drops.
///
/// The `[wc-d]` reference discipline is untouched: WCD-PRE takes its reference from the composite
/// loop before the blit, and the print hazard it exists for is a print that MERGES and DECLINES —
/// which is what a held present does, and what the re-entry guard already did.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn route_present_banded(owed_now: Owed, coalesce: bool) {
    let id = CONSOLE_WIN.load(Ordering::Relaxed);
    if id == wm::WIN_NONE {
        return;
    }
    // OWE FIRST, DECLINE SECOND. Every return below happens with the rows recorded, so none can lose
    // them. A whole-box caller saturates the ledger for the same reason.
    match owed_now {
        Owed::Band(y0, y1) => pend_merge(y0, y1),
        Owed::Whole => PEND_FULL.store(true, Ordering::Release),
        Owed::Nothing => {}
    }
    if irq_present_hold() || CONSOLE_PRESENT_SUSPENDED.load(Ordering::Relaxed) { // PREEMPTOFFARMWMTABLEROUTE (zenbook-ledger Z97): from IRQ context the rows owed above are HELD, never presented (`irq_present_hold`, file tail). LINE-NEUTRAL
        return;
    }
    // FBCON-PACE: the gate. Rows stay owed; the next present carries them. The clock is read only on
    // the coalescing path — a caller that will present regardless has no question to ask it.
    if coalesce && !pace_due(crate::arch::now_cycles()) {
        // `held` means "this call's own rows were deferred". A caller that brought no rows brought
        // no line, so it is `idle` — see the identity on `console_pace_census_once`.
        match owed_now {
            Owed::Nothing => PACE_IDLE.fetch_add(1, Ordering::Relaxed),
            _ => PACE_HELD.fetch_add(1, Ordering::Relaxed),
        };
        return;
    }
    // Re-entry: see `ROUTE_BUSY`.
    if ROUTE_BUSY
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        PACE_BUSY.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // Everything owed, including bands from presents that declined earlier.
    let owed = pend_take();
    let ok = match owed {
        // Nothing is owed at all — a sync point, or a line that moved no pixel, arriving on a clean
        // ledger. There is no such thing as an honest whole-box present here: the surface has not
        // changed. (`pend_take`'s CONTENDED arm answers `Whole`, never `Nothing`, so a ledger that
        // MIGHT hold rows still repaints; degradation stays in the paint-MORE direction.)
        Owed::Nothing => {
            PACE_IDLE.fetch_add(1, Ordering::Relaxed);
            ROUTE_BUSY.store(false, Ordering::Release);
            return;
        }
        // NORMALWIN — **the RECYCLED-ID FENCE, and the console now needs it.** `id` was snapshotted
        // from `CONSOLE_WIN` at the head of this function, outside any lock. Until this arc that
        // snapshot could not go stale: nothing could close the console row (`close_owner` refuses the
        // kernel band, and furniture carried no close disc), so the id named the same row forever.
        // The close disc changes that — `wc_close_furniture` clears `CONSOLE_WIN` and then frees the
        // row, and `wm::close` hands the slot straight back to the next `SYS_WIN_CREATE`. A print
        // that stalled between the load above and this line would otherwise present a ring-3 app's
        // window under the console's damage band, through the fence-FREE `expect_owner = None` path
        // whose doc says kernel/furniture callers "have no recycle race". They do now, so this path
        // carries the fence: `KERNEL_OWNER_CONSOLE` is the owner `panel_console_window_open` minted
        // the row with, and a slot that has been re-issued to anyone else declines `NoRow` and takes
        // the rows-go-back arm below. Same three outcomes as the `bool` verbs (`!= NoRow` is exactly
        // their body), so nothing else here moves.
        Owed::Band(y0, y1) => {
            PACE_RAN.fetch_add(1, Ordering::Relaxed);
            wm::present_rows_outcome_owned(id, y0, y1, wm::KERNEL_OWNER_CONSOLE)
                != wm::Presented::NoRow
        }
        Owed::Whole => {
            PACE_RAN.fetch_add(1, Ordering::Relaxed);
            wm::present_outcome_owned(id, wm::KERNEL_OWNER_CONSOLE) != wm::Presented::NoRow
        }
    };
    if ok {
        // The frame window opens when the present FINISHES — see `PACE_LAST`. Not stamped on a
        // failed present: the rows go back below, and a failure must not buy the retry a frame of
        // delay.
        PACE_LAST.store(crate::arch::now_cycles(), Ordering::Relaxed);
    } else {
        // The row is gone (a panic tore the route down, or the window was closed underneath us).
        // Put the rows back rather than dropping them: if a route is ever re-established they are
        // still owed, and if it is not, nothing reads the ledger again.
        match owed {
            Owed::Band(y0, y1) => pend_merge(y0, y1),
            _ => PEND_FULL.store(true, Ordering::Release),
        }
    }
    if ok && !ROUTE_ANNOUNCED.swap(true, Ordering::Relaxed) {
        crate::census_println!(
            "[wc-x] console-route first-paint win={} (glyphs -> window surface, damage-limited)",
            id
        );
    }
    ROUTE_BUSY.store(false, Ordering::Release);
}

#[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
#[inline]
fn route_present() {}

/// No-op off the routed x86 path: `flush_dirty` returns `None` there, so this is never reached with
/// a real band. Defined so the shared print paths need no `cfg` of their own.
#[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
#[inline]
fn route_present_rows(_band: (usize, usize)) {}

/// No-op off the routed x86 path (see the x86 definition). There is no pacing gate to give a chance
/// to, because there is no present.
#[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
#[inline]
fn route_present_pending() {}

/// No-op off the routed x86 path (see the x86 definition). `detach` calls this on every arch; off
/// the routed path there is nothing owed and nothing printed.
#[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
#[inline]
pub fn console_flush() {}

/// No-op off the routed x86 path (see the x86 definition). The `usbdebug` service loop calls this
/// on every arch and every build; off the routed path there is no ledger to service.
#[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
#[inline]
pub fn console_service() {}

/// No-op off the routed x86 path (see the x86 definition). There is no pacing gate to report on.
#[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
#[inline]
pub fn console_pace_census_once() {}

/// No-op off the wc path (see the x86 definition).
#[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
#[inline]
pub fn console_present_suspend(_on: bool) {}

/// The classic mirror: format straight into the console with interrupts masked for the whole
/// line. Kept verbatim for the PANIC path and for aarch64.
fn print_masked(text: Text) -> Drawn {
    let mut drew = false;
    let mut ready = false;
    let mut yielded = false;
    let mut band = None;
    crate::arch::without_interrupts(|| {
        if let Some(mut c) = FBCON.try_lock() {
            ready = true;
            yielded = c.ready && c.window_on_panel();
            if c.ready && !yielded {
                // SERWIT-2: the panel's OWN announcement channel. A reader looking at the glass cannot
                // see a counter, so the gap is named where the gap is — one marker per burst, painted
                // ahead of the line that finally got the lock.
                let missed = PANEL_UNANNOUNCED.swap(0, Ordering::Relaxed);
                if missed > 0 {
                    let _ = core::fmt::Write::write_fmt(
                        &mut Sink { con: &mut c },
                        format_args!("[fbcon] {} line(s) missed the panel\n", missed),
                    );
                }
                let held = YIELD_UNANNOUNCED.swap(0, Ordering::Relaxed);
                if held > 0 {
                    let _ = core::fmt::Write::write_fmt(
                        &mut Sink { con: &mut c },
                        format_args!("[fbcon] {} line(s) went to serial only while a window was up\n", held),
                    );
                }
                match text {
                    Text::Args(a) => {
                        let _ = core::fmt::Write::write_fmt(&mut Sink { con: &mut c }, a);
                    }
                    Text::Bytes(b) => b.iter().for_each(|&b| c.write_byte(b)),
                }
                // Clean just the freshly-drawn rows out to RAM (no-op off the Pi). fbcon pokes
                // pixels directly rather than via `blit`, so this is what keeps the boot log visible
                // on the HVS-scanned framebuffer — but only the touched rows, not the whole surface.
                band = c.flush_dirty();
                drew = true;
            }
        }
    });
    // CONSOLE-WINDOW: outside the mask and the lock, per `route_present`'s contract. Not reached on
    // the panic path in any meaningful sense — `panic_screen` has already cleared `CONSOLE_WIN`.
    // FBCON-DMG: the whole LINE's band, presented once. `None` is either "not routed" (where both
    // calls are no-ops) or "routed and nothing to say".
    // FBCON-PACE: the second of those used to force a WHOLE-BOX present — 750 rows on behalf of a
    // line that moved no pixel. It now asks the pacing gate to retire whatever an earlier line left
    // owed and adds nothing of its own; `pend_take` answering `Owed::Nothing` presents nothing at all.
    if drew {
        match band {
            Some(b) => route_present_rows(b),
            None => route_present_pending(),
        }
        Drawn::Painted
    } else if ready {
        // Lock taken, console not up yet, or a window is on the panel. Declined by policy, not lost.
        if yielded {
            let lines = match text {
                Text::Args(_) => 1,
                Text::Bytes(b) => b.iter().filter(|&&b| b == b'\n').count() as u32, // GLASSTASK's 16-byte steps: a line is counted at its end
            };
            YIELDED.fetch_add(lines, Ordering::Relaxed);
            YIELD_UNANNOUNCED.fetch_add(lines, Ordering::Relaxed);
        }
        Drawn::Nothing
    } else {
        Drawn::Busy // `paint_direct` counts the drop; the `glass` task keeps the text and tries again
    }
}

/// Panel misses not yet announced ON THE PANEL. Separate from the tap ledger's own pending counter so
/// the glass and the wire do not consume each other's news — the person at the bench sees only the
/// glass, and the person reading `serial.log` sees only the wire.
static PANEL_UNANNOUNCED: AtomicU64 = AtomicU64::new(0);

/// Bytes buffered before one layout/paint round-trip. Bounds the stack cost of the op buffer
/// (`CHUNK * OPS_PER_BYTE` ops), which matters because an IRQ-context printer can nest inside the
/// paint pass — see the invariant below.
#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "orindefer")))] // ORIN-DEFER — see the knob note in Cargo.toml. ⚠ SAME-LINE attribute widening.
const CHUNK: usize = 16;

/// PANEL-DEFER sink (finding: scale²-amplified VRAM pokes ran with IRQs masked).
///
/// THE MASK INVARIANT. The old `_print` held `without_interrupts` across the whole line, which on
/// a PANEL_CONSOLE boot meant 10–20k uncached VRAM pokes per line with interrupts off — bad for the
/// same boots that drive wall-clock USB pumps. What the mask actually protected was NOT the pixels:
/// the lock is `try_lock`ed, so an IRQ-context printer could never deadlock on it in the first
/// place. The mask bought exactly two things:
///   (a) console STATE (cursor, grid, dirty band) is mutated atomically w.r.t. an IRQ-context
///       printer on this CPU — two printers must not both believe they own the same cell;
///   (b) a line contended by an IRQ printer was deferred rather than dropped from the panel.
/// Only (a) is a correctness property, and it needs the mask for the LAYOUT half only. So layout
/// (cursor advance + cell reservation + dirty-band accumulation) still runs masked and under the
/// lock; the pixel work it plans runs afterwards with interrupts enabled and NO lock held.
/// (b) is preserved too: an IRQ printer that lands mid-paint takes the lock (we are not holding
/// it), reserves its OWN cells, and paints them — so the two paints touch DISJOINT pixels and
/// merely interleave visually. Nothing re-enters the console state unserialised, so no re-entry
/// AtomicBool is needed.
///
/// Two cases stay on the classic fully-masked path deliberately:
///   * the PANIC path (`PANIC_MIRROR`) — a panic must never find the `FBCON` lock held by a
///     preempted paint, so panic-path behaviour is byte-for-byte unchanged;
///   * a cached-RAM shadow being attached — drawing then goes to cached RAM (cheap; the cost this
///     fix targets does not exist) and presenting it needs the store, i.e. the lock, held anyway.
///
/// ### FBCON-DMG — ONE PRESENT PER LINE, NOT ONE PER CHUNK
///
/// `write_str` flushes every [`CHUNK`] (16) bytes, and each flush used to end in its own
/// `route_present`. On the routed console that meant an 80-column line paid FIVE full-box composites
/// and presents — the 24 ms measured in `[wc-h] win=1` multiplied by the line length, for a line
/// whose glyphs occupy one cell row. The chunking exists to bound the stack cost of the op buffer
/// under a nesting IRQ printer; it was never meant to be a present cadence.
///
/// So the paint half still runs per chunk (it is cheap — cached RAM, no lock, no mask) and the
/// PRESENT is deferred to [`PanelSink::finish`], over the union of every chunk's band. The two
/// savings compose: one present per line instead of ~five, and a few rows per present instead of 750.
#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "orindefer")))] // ORIN-DEFER — the type is arch-neutral; every field and every callee it names already compiles on aarch64. ⚠ SAME-LINE attribute widening.
struct PanelSink {
    buf: [u8; CHUNK],
    n: usize,
    /// `false` until the first flush decides the route; `true` = split path owns this line.
    split: bool,
    /// Route decided yet?
    decided: bool,
    /// FBCON-DMG — the union of every routed chunk's dirty band, in surface rows; empty when this
    /// line painted nothing routed. Presented once, by `finish`.
    band: (usize, usize),
    /// FBCON-DMG — did any chunk of this line paint into the console WINDOW? Distinguishes "routed
    /// and nothing changed" from "not routed at all", which owe different things at `finish`.
    routed: bool,
}

#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "orindefer")))] // ORIN-DEFER. ⚠ SAME-LINE attribute widening.
impl PanelSink {
    fn new() -> Self {
        PanelSink {
            buf: [0u8; CHUNK],
            n: 0,
            split: false,
            decided: false,
            band: (0, 0),
            routed: false,
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.buf[self.n] = b;
            self.n += 1;
            if self.n == CHUNK {
                self.flush();
            }
        }
    }

    /// FBCON-DMG — union a chunk's dirty band into the line's.
    fn note(&mut self, band: (usize, usize)) {
        if band.1 <= band.0 {
            return;
        }
        if self.band.1 <= self.band.0 {
            self.band = band;
        } else {
            self.band = (self.band.0.min(band.0), self.band.1.max(band.1));
        }
    }

    fn flush(&mut self) {
        if self.n == 0 {
            return;
        }
        let n = self.n;
        self.n = 0;
        if self.decided && !self.split {
            return; // classic route already handled the whole line
        }
        let bytes = &self.buf[..n];
        // MASKED + LOCKED: layout only. No VRAM writes happen in here.
        let plan = crate::arch::without_interrupts(|| {
            let mut c = match FBCON.try_lock() {
                Some(c) => c,
                None => return None,
            };
            if !c.ready || c.shadowed() { // ORIN-DEFER — `shadow_store` is an x86-only FIELD (the cached-RAM shadow the 2012 rMBP's uncached GOP reads need); `shadowed()` is its arch-split accessor at the file tail, `false` on aarch64 where the field does not exist. Same predicate on x86, byte for byte. ⚠ SAME-LINE fold.
                return None;
            }
            if c.window_on_panel() {
                return None; // the first chunk: `print_masked` declines the line; a later one: the tear below counts it
            }
            let mut ops = OpList::<{ CHUNK * OPS_PER_BYTE }>::new();
            for &b in bytes {
                c.plan_byte(b, &mut ops);
            }
            // CONSOLE-WINDOW: `draw_fb` has already chosen the window surface if the console is
            // routed; the flag only tells the paint half how the result reaches the panel — a
            // compositor present instead of a cache clean of the panel's own rows.
            #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] // ORIN-DEFER — the SAME predicate `win_store`/`win_fb` are declared under, so the routed branch is reachable on an aarch64 build that has a console window and the field reference cannot outlive the field. Unchanged on x86 (`wc` is x86-only in effect). ⚠ SAME-LINE attribute widening.
            let routed = c.win_store.is_some();
            #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] // ORIN-DEFER — the complement of the line above. ⚠ SAME-LINE attribute widening.
            let routed = false;
            let band = c.take_dirty();
            if !routed {
                PANEL_PAINTERS.fetch_add(1, Ordering::SeqCst); // under the lock: `panel_yield` sees it once it has had the lock
            }
            Some((*c.draw_fb(), c.fg, c.bg, c.scale, c.aa, ops, band, routed))
        });
        let Some((surf, fg, bg, scale, aa, ops, band, routed)) = plan else {
            if !self.decided {
                self.decided = true;
                self.split = false;
            } else if self.split {
                // SERWIT-2 — THE MID-LINE TEAR. The FIRST chunk of this line won the lock and painted;
                // a LATER one lost it, so the panel now shows a line that stops in the middle with no
                // indication that it does. `_print`'s fallback to `print_masked` cannot rescue this
                // one: that fallback is sound only while the route is undecided (nothing painted yet),
                // and re-running the whole line here would DUPLICATE the part already on the glass.
                //
                // So the tail is legitimately lost, and — like every other loss in this arc — it is
                // counted and announced rather than left to look like a short line.
                crate::serial_ring::TAP_FBCON.tear(); defer_note_tear(); // ORIN-DEFER — charge the mid-line tear to this arc's OWN ledger as well as the tap's, so the `[condefer] census` can report it beside the split/classic split it is drawn from. No-op (an `#[inline(always)]` empty fn) knob-off and on x86. ⚠ SAME-LINE fold.
                PANEL_UNANNOUNCED.fetch_add(1, Ordering::Relaxed);
            }
            return;
        };
        self.decided = true;
        self.split = true;
        // UNMASKED, UNLOCKED: the expensive half.
        paint_ops(&surf, ops.as_slice(), fg, bg, scale, aa);
        if routed {
            // No direct front-buffer write on this path: the surface is cached RAM and `wm` owns
            // the panel.
            //
            // FBCON-DMG — the damage is RECORDED here and declared in `finish`. Presenting per chunk
            // was costing a full composite every 16 bytes; see the type's docs. Nothing is at risk in
            // deferring it: the glyphs are in cached RAM that only the compositor reads, `finish` runs
            // before `_print` returns, and the band accumulated here is exactly what the compositor
            // is then told.
            self.routed = true; #[cfg(all(feature = "witness", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] super::wcg::seam_glyph_note(false, CONSOLE_WIN.load(Ordering::Relaxed)); // WCGSEAM — charge the routed glyph write (unlocked split path). PARFB: `all(witness, x86_64, wc)` was never a legitimate pair, and ORIN-DEFER turned that from cosmetic into a LIVE UNDERCOUNT. The sibling charge in `write_byte` (the LOCKED path) already carries the widened predicate, and so does the `routed` test twelve lines up — so on a `witness` + `desktop_firmware` + `orindefer` build the console reaches THIS branch, paints, and charges nothing, while the classic path it no longer takes still charges. The gate is now the same predicate as the `routed` flag it sits under. ⚠ ONE LINE, line-NEUTRAL, per `draw_fb`'s standing note.
            self.note(band);
            return;
        }
        if band.1 > band.0 {
            let info = surf.info();
            let row_bytes = info.stride * info.bytes_per_pixel;
            let y1 = band.1.min(info.height);
            if y1 > band.0 {
                surf.flush_range(band.0 * row_bytes, (y1 - band.0) * row_bytes);
            }
        }
        PANEL_PAINTERS.fetch_sub(1, Ordering::SeqCst);
    }

    /// Returns true when the split path owned this line (nothing more to do).
    ///
    /// FBCON-DMG — and this is where the line's accumulated damage reaches the compositor: once, over
    /// the union of every chunk's band, outside the `FBCON` lock and outside the interrupt mask,
    /// which is `route_present`'s standing contract and is unchanged.
    fn finish(&mut self) -> bool {
        self.flush();
        if self.routed {
            if self.band.1 > self.band.0 {
                route_present_rows(self.band);
            } else {
                // An empty band on a routed line means the bytes were `\r`/control only — no glyph
                // moved, so this line owes no rows of its own.
                //
                // FBCON-PACE: it must still reach the gate. This is the DOMINANT routed print path,
                // and returning here without asking would mean a run of control-only lines gave a
                // band an earlier line left held no chance to retire — compounding staleness on the
                // one path that prints most. `route_present_pending` adds nothing and presents only
                // what is already owed and due, which is what `print_masked` and `milestone` do with
                // the same case.
                route_present_pending();
            }
            self.band = (0, 0);
            self.routed = false;
        }
        self.split || !self.decided
    }
}

#[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "orindefer")))] // ORIN-DEFER. ⚠ SAME-LINE attribute widening.
impl core::fmt::Write for PanelSink {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.push(s.as_bytes());
        Ok(())
    }
}

/// GUI-WITNESS on-panel milestone (QUIET-PANEL companion): paint ONE short line for a recorded
/// boot milestone. On a quiet GUI boot these lines are the ONLY thing the panel shows before the
/// handoff — the bench witness channel the full-log mirror used to provide, at a per-milestone
/// cost instead of a per-serial-line cost. No-op on headless/test builds (usbdebug/witness —
/// nothing paints there), after the GUI handoff, and off x86 (aarch64 keeps its full mirror).
pub fn milestone(ms: u64, tag: &str) {
    #[cfg(all(target_arch = "x86_64", not(any(feature = "usbdebug", feature = "witness"))))]
    {
        if GUI_ACTIVE.load(Ordering::Relaxed) {
            return;
        }
        // SPLASH-SEAMLESS (metal defect fix): once the crystal splash owns the pre-GUI panel,
        // milestone lines go serial/ring-only. They used to text-paint straight over the splash
        // — the "jolting flash of text between splash and midden" Peter saw at the end of B5
        // boot (the last one, gui:handoff, landed in the very frame before the GUI repainted).
        // The ring still records every milestone (the `bootlog` shell verb shows them), serial
        // still carries them, and a panic bypasses this via its own red backdrop + PANIC_MIRROR.
        if crate::splash::active() {
            return;
        }
        if glass_takes() { // GLASSTASK (SR10335): a milestone is a print like any other
            if !glass_put(format_args!(":: [{:>8} ms] {} ::\n", ms, tag)) {
                PANEL_UNANNOUNCED.fetch_add(1, Ordering::Relaxed);
            }
            return;
        }
        let mut band = None;
        crate::arch::without_interrupts(|| {
            if let Some(mut c) = FBCON.try_lock() {
                if c.ready && !c.window_on_panel() {
                    let _ = core::fmt::Write::write_fmt(
                        &mut Sink { con: &mut c },
                        format_args!(":: [{:>8} ms] {} ::\n", ms, tag),
                    );
                    band = c.flush_dirty();
                } else if c.ready {
                    YIELDED.fetch_add(1, Ordering::Relaxed);
                    YIELD_UNANNOUNCED.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
        // CONSOLE-WINDOW: same contract as `print_masked` — present outside the lock and the mask.
        // FBCON-DMG: a milestone is one line, so it damages one cell row like any other.
        // FBCON-PACE: paced like any other line. Milestones are seconds apart on any real boot, so
        // the gate is due for every one of them in practice; the `None` arm presents nothing rather
        // than the whole box, for the reason `print_masked` gives.
        match band {
            Some(b) => route_present_rows(b),
            None => route_present_pending(),
        }
    }
    #[cfg(not(all(target_arch = "x86_64", not(any(feature = "usbdebug", feature = "witness")))))]
    let _ = (ms, tag);
}

struct Sink<'a> {
    con: &'a mut FbCon,
}

impl core::fmt::Write for Sink<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &b in s.as_bytes() {
            self.con.write_byte(b);
        }
        Ok(())
    }
}

/// Hand the framebuffer to the GUI: stop mirroring serial output onto it. Call once the GUI has
/// painted its first frame. Serial output is unaffected; panics re-enable the mirror.
///
/// FBCON-PACE — THE SYNC POINT ON THE BOOTS THAT REACH IT. This is the last moment a routed console
/// line can reach glass: from the store below onwards `_print` returns at its first test and no
/// further print will ever ask for a present. Anything the pacing gate is still holding is flushed
/// FIRST, so the guarantee the gate makes ("a held band is carried by the next present") has a next
/// present to be carried by even when the printing simply stops.
///
/// It is NOT the bench lane's backstop and must not be mistaken for one: the metal `usbdebug` view
/// keeps fbcon attached and never calls this at all. That lane is served per pass by
/// [`console_service`]. No-op unless the console is routed into a window, so aarch64 and every x86
/// build without `wc` reach the store exactly as before.
pub fn detach() {
    glass_sync();
    console_flush();
    GUI_ACTIVE.store(true, Ordering::Relaxed);
    // PANELOWN — THE ONE HANDOVER THE PROSE AT THE HEAD OF `video/mod.rs` IS ABOUT: "fbcon during
    // boot, the GUI after a successful boot repaints over it". This is the instant that sentence
    // names, and until now it passed with nothing on the wire from the DEPARTING side — `GUI_ACTIVE`
    // went true and fbcon simply stopped, privately, in an `AtomicBool` with no public getter.
    //
    // After the `GUI_ACTIVE` store on purpose. From that store onwards `_print` returns at its first
    // test, so the emit below cannot mirror onto the glass the GUI has just taken — the handover
    // line goes to serial and nowhere else, which is the only place it is wanted.
    //
    // No lock is held: `console_flush` has returned and this function takes nothing of its own.
    publish_panel_owner(PanelOwner::Gui, "fbcon::detach");
    #[cfg(feature = "witness")]
    serial_println!("[fbcon] panel-yield lines={} gaveup={} (console lines kept off the panel while a window was on it)", YIELDED.load(Ordering::Relaxed), YIELD_GAVE_UP.load(Ordering::Relaxed));
}

/// Clear the framebuffer console to the default background and home the cursor. Used to give the
/// USB-debug boot mode a clean screen so the (post-boot) hot-plug enumeration and live input aren't
/// buried under the boot spam on serial-less hardware. No-op if the console isn't ready.
pub fn clear() {
    glass_forget();
    crate::arch::without_interrupts(|| {
        if let Some(mut c) = FBCON.try_lock() {
            if c.ready {
                c.col = 0;
                c.row = 0; c.cell_clear(); // CONSOLETEXT — "clear the console" clears the STORE too, on both arms below: the routed arm fills the window surface and the panel arm fills the panel, and either way the screenful the next mint would repaint is gone from the glass and must be gone from the record. Empty `#[inline(always)]` twin off the console-window predicate. ⚠ SAME-LINE fold, line-NEUTRAL.
                // CONSOLE-WINDOW: "clear the console" means clear the CONSOLE, and while the console
                // is a window that is its surface — not the panel, which now belongs to the
                // compositor and holds other windows' pixels. Presented after the lock drops.
                #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
                if c.win_store.is_some() {
                    c.win_fb.fill_screen(BG_DEFAULT);
                    return;
                }
                // VPERF M3: with the shadow attached, clear the WHOLE store in cached RAM (a
                // full-geometry handle over the same bytes — the capped `shadow` handle would
                // leave a videocap'd below-cap band unfilled) and present it as one write-only
                // blit. VRAM is never read either way.
                #[cfg(target_arch = "x86_64")]
                {
                    let full_info = c.full_fb().info();
                    let fb = *c.full_fb();
                    if let Some(store) = &mut c.shadow_store {
                        let mut whole = FrameBuffer::new();
                        whole.init(store.as_mut_ptr() as usize, store.len(), full_info);
                        whole.fill_screen(BG_DEFAULT);
                        fb.blit(0, store);
                        return;
                    }
                }
                // Whole real surface, even when the videocap lever caps the text viewport.
                c.full_fb().fill_screen(BG_DEFAULT);
            }
        }
    });
    // CONSOLE-WINDOW: outside the lock and the mask, per `route_present`'s contract. No-op unless
    // the console is routed.
    route_present();
}

/// VPERF M3 — attach the cached-RAM shadow (x86 only; LATE-ATTACH by design). fbcon initialises
/// pre-heap, so this runs at the post-heap seam instead (the usbdebug path calls it right before
/// its `clear()`). From here on, text drawing and scrolling happen in cached RAM and the real
/// framebuffer only ever receives sequential write-only blits — eliminating the uncached VRAM
/// *reads* that made `scroll_up` nightmarishly slow on the rMBP's PCIe-scanned surface.
///
/// The shadow is NEVER seeded from VRAM (reading the surface back is the exact cost being
/// removed): the store starts blank, the cursor is homed, and the panel is repainted from the
/// blank store, so screen and shadow are coherent from the first byte. GUI builds never call
/// this (they `detach()` fbcon; the `Screen` back buffer owns the heap budget) and a
/// belt-and-braces GUI_ACTIVE check keeps it a no-op even if one did. Idempotent.
#[cfg(target_arch = "x86_64")] // PARFB KEPT — HARDWARE, and the reason is a MEMORY-TYPE fact. The shadow exists to remove uncached VRAM *reads* on the rMBP's PCIe-scanned GOP surface. The Pi/Orin scanout is mapped Normal-WB CACHEABLE, so the read cost this spends ~28 MiB of heap to avoid DOES NOT EXIST there; porting it would buy them nothing and take the heap. (This gate's own doc adds that even on x86 the shadow's original reason retired with the wrap-around scroll.) ⚠ The prose deliberately avoids the other arch's literal spelling: the drift tool pairs on that literal within 25 lines, and a KEPT gate must stay VISIBLE in its count rather than be argued out of it by a comment.
pub fn attach_shadow() {
    // QUIET-PANEL: headless/test builds never paint the boot log any more, so don't spend
    // ~28 MiB of heap on a shadow nothing draws to. (And with wrap-around rendering the console
    // never reads the surface anyway — the shadow's original reason has retired with the scroll.)
    if cfg!(all(any(feature = "usbdebug", feature = "witness"), not(feature = "bootlog"))) {
        return;
    }
    let mut attached = false;
    crate::arch::without_interrupts(|| {
        if let Some(mut c) = FBCON.try_lock() {
            if !c.ready || c.shadow_store.is_some() || GUI_ACTIVE.load(Ordering::Relaxed) {
                return;
            }
            let len = c.fb.len();
            if len == 0 {
                return;
            }
            let mut store: Vec<u8> = alloc::vec![0u8; len];
            let mut sh = FrameBuffer::new();
            // INVARIANT: the store is at its final size and never grows, so this captured heap
            // address stays valid for the shadow's lifetime (the Screen back-store idiom).
            sh.init(store.as_mut_ptr() as usize, len, c.fb.info());
            c.shadow = sh;
            c.shadow_store = Some(store);
            c.col = 0;
            c.row = 0;
            // Present the blank store once (write-only), so the panel matches the shadow.
            let fb = c.fb;
            if let Some(store) = &c.shadow_store {
                fb.blit(0, store);
            }
            attached = true;
        }
    });
    if attached {
        serial_println!(":: fbcon: cached-RAM shadow attached — VRAM is now write-only ::");
    }
}

/// PANEL-CONSOLE — put the kernel console back on glass after the Kepler takeover.
///
/// ROOT CAUSE this exists for: fbcon's geometry was never wrong (its `current_info()` already
/// matches the scanned GOP surface — stride 4096 px / 16384 B rows). fbcon simply never DREW on
/// the metal media build. QUIET-PANEL makes `_print` return early on x86 builds without `bootlog`,
/// and `milestone` — the one remaining on-panel leg — is `cfg`'d out entirely when `usbdebug` or
/// `witness` is on. The metal Kepler media is a `usbdebug` build, so after the initial black fill
/// fbcon painted exactly zero pixels for the whole boot. Nothing about the framebuffer, the stride
/// or the takeover was hiding the text; there was no text.
///
/// This call is the seam that turns it back on, once — at the END of
/// `kepler_display::takeover_display`, after its calibration pattern has been drawn, held and
/// photographed. It:
///   1. drops the cached-RAM shadow if one is attached, so drawing goes straight at the surface
///      the panel is scanning (no stale full-surface blit can resurrect the calibration pattern);
///   2. re-homes the glyph cell on the anti-aliased face (8x8 font8x8 is ~0.8 mm on this panel — invisible, per
///      metal sitting #30) and recomputes the column/row grid;
///   3. clears the panel (removing the calibration pattern) and homes the cursor;
///   4. flips `PANEL_CONSOLE`, so every subsequent `serial_println!` mirrors onto the panel;
///   5. replays the boot-milestone ring so the panel carries the boot's history, not just whatever
///      happens to print next.
///
/// Returns the number of text rows painted by the replay. Gated to the Kepler-takeover call site,
/// so no other boot path changes behaviour.
///
/// ### SECOND-IGNITION guard (M-a)
///
/// Steps 1 and 3 above write `c.full_fb()` — the PANEL handle — unconditionally. Once the console is
/// a compositor window its glyphs belong in `c.win_fb`, and a second resume would clear the glass and
/// re-home the grid underneath a live compositor. The `desktop_uefi` activation latch cannot reach that: it
/// refuses the second ACTIVATION, and this function runs BEFORE the activation, from its own call
/// site. So the skip lives here. On the Kepler path `CONSOLE_WIN` is still `wm::WIN_NONE` when this
/// runs (resume, then activate — that is the seam's ordering law), so this guard cannot fire on any
/// boot that exists today and the Kepler wire is unchanged.
#[cfg(target_arch = "x86_64")] // PARFB KEPT — HARDWARE, but only after SPLITTING the item, and the split is why this gate is honest rather than lazy. Steps (1) and (3) undo the KEPLER TAKEOVER's calibration draw and drop the x86-only cached-RAM shadow; neither has an analogue on the other chip, whose display engine this kernel does not drive at all. Step (2) — the FACE ARMING — is platform-agnostic and is NOT kept: it is `panel_console_face_arm` at the file tail, which ORIN-FACE already ported and armed. The duplication between the two bodies is deliberate for now: folding step (2) into a call would take the `FBCON` lock TWICE on the Kepler seam, and a contended second `try_lock` there lands on this function's ABORT arm — a real regression risk on the one seam that puts console text back on the metal panel.
pub fn panel_console_resume() -> usize {
    #[cfg(feature = "wc")]
    if CONSOLE_WIN.load(Ordering::Relaxed) != wm::WIN_NONE {
        serial_println!(":: fbcon: glyphs-active SKIP console-already-windowed ::");
        return 0;
    }
    let mut base = 0u64;
    let mut pitch = 0usize;
    let mut cell = (0usize, 0usize);
    let mut grid = (0usize, 0usize);
    GUI_ACTIVE.store(false, Ordering::Relaxed);
    crate::arch::without_interrupts(|| {
        if let Some(mut c) = FBCON.try_lock() {
            if !c.ready {
                return;
            }
            // (1) direct-VRAM from here on.
            c.shadow_store = None;
            // (2) legible cell. FONT (GR27): the legibility knob used to be `PANEL_SCALE`
            // magnifying the 1-bit 8x8 cell; the panel console now arms the shared anti-aliased
            // face instead — the same 16 px cell height `PANEL_SCALE = 2` produced, with the
            // face's own 7 px advance (more columns, same rows) and alpha edges against `bg`.
            // Legibility at this size is the SAME open bench judgement the 16x16 cell carried;
            // reversing it is `video::font::SIZE` (one constant) rather than this scale.
            c.scale = 1;
            c.aa = true;
            c.cell_w = crate::video::text::arm_grid(c.fb.info().width).0; // KERNELFONT2 (B363): the dpi-scaled grid cell (7x16 x ppi/96 at the half pixel); latches video::dpi
            c.cell_h = crate::video::text::grid_cell().1;
            let info = c.fb.info();
            c.cols = (info.width / c.cell_w).max(1);
            c.rows = (info.height / c.cell_h).max(1);
            // (3) clear the calibration pattern off the whole real surface, home the cursor.
            c.col = 0;
            c.row = 0;
            c.fg = FG_DEFAULT;
            c.bg = BG_DEFAULT;
            #[cfg(all(target_arch = "x86_64", feature = "wc"))]
            let spl = crate::splash::takeover_blit(&c.full_fb()); // SPLASH2 M2: the first frame after the takeover IS the splash
            #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
            let spl = false;
            if !spl {
                c.full_fb().fill_screen(BG_DEFAULT);
                c.full_fb().flush_all();
            } else {
                PANEL_MIRROR_HOLD.store(true, Ordering::Relaxed); // no console glyphs over the splash; lifts when the console window route installs
            }
            base = c.fb.base() as u64;
            pitch = info.stride * info.bytes_per_pixel;
            cell = (c.cell_w, c.cell_h);
            grid = (c.cols, c.rows);
        }
    });
    if base == 0 {
        serial_println!(":: fbcon: glyphs-active ABORT console-not-ready ::");
        return 0;
    }
    // (4) from this line on, serial output is mirrored onto the panel — this marker is itself the
    // first thing drawn, so seeing it on glass is the proof that glyph rendering reaches the panel.
    PANEL_CONSOLE.store(true, Ordering::Relaxed);
    serial_println!(
        ":: fbcon: glyphs-active base={:08X} pitch={} cell={}x{} cols={} rows={} face=noto16-aa ::",
        base, pitch, cell.0, cell.1, grid.0, grid.1
    );
    // (5) replay the boot-milestone ring.
    let mut buf = [(0u64, ""); crate::bootlog::capacity()];
    let n = crate::bootlog::snapshot(&mut buf);
    for (ms, tag) in &buf[..n] {
        serial_println!(":: [{:>8} ms] {} ::", ms, tag);
    }
    n + 1
}

/// CONSOLE-WINDOW — the compositor's staged-present budget, in PANEL PIXELS, as the console window
/// may spend it.
///
/// `wm::stage_window` composes a window's clipped outer box in cached RAM and presents it as
/// contiguous row copies; a box larger than its private `MAX_STAGE_BYTES` (4 MiB) declines the
/// staged path and falls back to poking the front buffer pixel by pixel. On the rMBP's WC-mapped GOP
/// surface that fallback is the regime the whole cached-RAM discipline exists to avoid, and the
/// console is the one window that presents on every printed line — it is the last window that should
/// be paying for it.
///
/// So the console's size is chosen against this budget rather than against taste. The number is
/// `MAX_STAGE_BYTES / 4` restated in pixels; it is duplicated here because it is `wm`-private and
/// `wm` is not this arc's to change. If `wm` ever raises its cap, this constant follows it — the
/// console simply gets more generous, and nothing breaks in the meantime.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
const WIN_BOX_BUDGET_PX: usize = 4 * 1024 * 1024 / 4;

/// CONSOLE-WINDOW — pick the console window's CONTENT extent for a `pw x ph` panel.
///
/// Generous first, budgeted second, aligned last:
///  1. start at 7/8 of the panel in each axis, less BOTH chromes `ui_status` owns — the bottom
///     instrument band (PULSE-2) and, MENUFIT, the top furniture band (SHELLDESK's
///     `top_chrome_h`). The tiler's reservations do not apply to a pinned window, so they are
///     honoured here or not at all, and after SHELLDESK enabled the menu bar by default the top one
///     was not: the frozen boot-log window's first rows composited under the bar;
///  2. shrink both axes together — aspect preserved, 15/16 at a time so no float is needed — until
///     the OUTER box fits [`WIN_BOX_BUDGET_PX`];
///  3. round down to whole glyph cells, so the console's grid tiles its surface exactly and no
///     partial cell column can be left holding stale pixels.
///
/// On the 640x480 gate panel step 2 never fires and the console is the full 7/8. On a 1920x1200
/// bench panel it settles near 1200x760; on the rMBP's 2880x1800 near 1280x800. The window is
/// therefore "as much of the panel as the compositor can present cheaply", which is what the
/// generous default actually means once the present path is priced.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn win_content_extent(pw: usize, ph: usize, wbot: usize, cell_w: usize, cell_h: usize) -> (usize, usize) {
    // MENUFIT — the work area's HEIGHT: panel less the top furniture, less the bottom instrument.
    let wtop = crate::ui_status::top_chrome_h(pw, ph); let avail_h = ph.saturating_sub(wtop).saturating_sub(crate::ui_status::chrome_h(ph)).max(1); // ⚠ SAME-LINE fold, line-NEUTRAL (PARITY.md §5.3): unchanged expression, `wtop` merely named because the cap below needs it too.
    // CASCADEFIT — THE HEIGHT CAP, and deliberately ONLY the height: the tallest CONTENT whose outer box still ends above the keep-out published by a boot window below (`wbot` = [`console_work_bottom`], this file's tail).
    // ⚠ It is applied AFTER the budget loop, at the return, and NOT folded into `avail_h` above — the loop shrinks both axes together, so a shorter work area handed in at the top would make it terminate earlier and the console would come out WIDER and somewhere else in `x`: a placement fix that moved the axis it was not about. Capped afterwards, `w` is derived from the panel exactly as before and only the height can move. MEASURED (`UNAOS_PIDESK=1 ./arroyo kernel8-test`, this arc): at 1920x1200 the cap is 868 content rows against a console that wants 736, so it does not bind and the whole correction is in the centring below; at 640x480 it is 176 against 352, and it binds.
    let cap = wbot.saturating_sub(wtop).saturating_sub(wm::TITLE_H() + 2 * wm::BORDER()); // Never negative: saturating, and `.max(1)` at the return keeps at least one glyph row.
    let mut w = (pw * 7 / 8).max(cell_w);
    let mut h = (avail_h * 7 / 8).max(cell_h);
    // Outer box = content + chrome. Budget the box, not the content: the box is what gets staged.
    let box_px = |w: usize, h: usize| {
        (w + 2 * wm::BORDER()).saturating_mul(h + wm::TITLE_H() + 2 * wm::BORDER())
    };
    while box_px(w, h) > WIN_BOX_BUDGET_PX && w > cell_w && h > cell_h {
        w = (w * 15 / 16).max(cell_w);
        h = (h * 15 / 16).max(cell_h);
    }
    ((w / cell_w).max(1) * cell_w, (h.min(cap) / cell_h).max(1) * cell_h)
}

/// CONSOLE-WINDOW — turn the panel console into a WINDOW: allocate its surface, open a row in the
/// window table, and route every subsequent glyph into it. Returns the window id, or
/// [`wm::WIN_NONE`] if anything declined. Idempotent — a second call returns the existing id.
///
/// ### What changes, and what does not
///
/// Not one line of the console's *rendering* changes. Glyph drawing, the wrap-around line advance,
/// the layout/paint split and the dirty band are all expressed against `draw_fb()` and the `cols` /
/// `rows` grid; this call re-points the first at the window's surface and re-derives the second from
/// the window's extent. `PANEL_SCALE` is untouched, so a glyph is the same size on glass it was —
/// the window is composited at scale 1 (the surface is far too large for `wm`'s scale rule to
/// magnify), so a surface pixel is a panel pixel and the console's own `PANEL_SCALE` cell is the
/// whole of the magnification, exactly as before.
///
/// ### Front-buffer discipline
///
/// The console stops writing the panel here. Its pixels go to cached kernel RAM and reach glass only
/// through `wm`'s staged present. That is the point of the routing, and it is why the panic path is
/// arranged the way it is: see [`panic_screen`] and [`FbCon::draw_fb`].
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn panel_console_window_open() -> wm::WinId {
    let existing = CONSOLE_WIN.load(Ordering::Relaxed);
    if existing != wm::WIN_NONE {
        return existing;
    }

    // Geometry, read from the console's own panel handle — the same surface `wm` composites onto.
    let (pw, ph, cell_w, cell_h) = {
        let mut got = None;
        crate::arch::without_interrupts(|| {
            if let Some(c) = FBCON.try_lock() {
                if c.ready && c.cell_w != 0 && c.cell_h != 0 {
                    let i = c.fb.info();
                    got = Some((i.width, i.height, c.cell_w, c.cell_h));
                }
            }
        });
        match got {
            Some(g) => g,
            None => {
                crate::census_println!("[wc-x] console-window DECLINE reason=console-not-ready");
                return wm::WIN_NONE;
            }
        }
    };
    let wbot = console_work_bottom(pw, ph); let (cw, ch) = win_content_extent(pw, ph, wbot, cell_w, cell_h); // CASCADEFIT — the work area's bottom is asked for ONCE, here, and is then the only bottom this function knows: the SIZE below and the PLACEMENT thirty lines down must agree about it or the box would be sized to fit above the pulse window and then centred over it anyway. ⚠ SAME-LINE fold, line-NEUTRAL — `fbcon.rs` is compiled into the knob-off `kernel8.img` whose byte-identity is the Pi track's standing proof and panic `Location` records embed line numbers (PARITY.md §5.3), so this arc adds no line to this file above its tail.
    let stride = cw * 4;
    let len = ch * stride;

    // Allocated OUTSIDE the console lock and the interrupt mask: this is a multi-megabyte heap
    // request and the allocator is not something to enter with interrupts off.
    let mut store: Vec<u8> = alloc::vec::Vec::new();
    if store.try_reserve_exact(len).is_err() {
        crate::census_println!("[wc-x] console-window DECLINE reason=alloc len={}", len);
        return wm::WIN_NONE;
    }
    store.resize(len, 0);
    let mut surf_fb = FrameBuffer::new();
    // `Bgr` + 4 bytes: `put_pixel` stores b,g,r at bytes 0,1,2 and leaves byte 3 as the zero the
    // allocation gave it — i.e. the little-endian word `0x00RRGGBB`, which is the ARGB8888 pixel
    // `wm::draw_window` reads. Same bytes, not a conversion.
    // INVARIANT: `store` is at its final size and never grows, so this address stays valid for the
    // route's lifetime (the `attach_shadow` / `Screen` back-store idiom).
    surf_fb.init(
        store.as_mut_ptr() as usize,
        len,
        FrameBufferInfo {
            width: cw,
            height: ch,
            stride: cw,
            bytes_per_pixel: 4,
            pixel_format: unaos_boot_info::PixelFormat::Bgr,
        },
    );
    surf_fb.fill_screen(BG_DEFAULT);

    // SPAWN-PLACE — the OUTER box is centred on the panel and the row is created THERE, pinned.
    // `wm::create` + `wm::move_to` reached the same place, but `create` composites the new row before
    // it returns, so the console was shown once at the tiler's top-left origin and then jumped
    // (observed on the metal, s41), leaving a 1314x750 box the move had to erase. `spawn_geometry`
    // gives the box size before any row exists — the console's surface is far too large for the
    // scale rule to magnify, so this is `scale = 1` and `ow`/`oh` are the surface plus chrome, as
    // before. Pinning still keeps the tiler from walking the console around underneath the text.
    let (_scale, ow, oh) = match wm::spawn_geometry(cw, ch) {
        Some(g) => g,
        None => {
            crate::census_println!("[wc-x] console-window DECLINE reason=geometry-unavailable");
            return wm::WIN_NONE;
        }
    };
    // MENUFIT — centred in the WORK AREA, not on the panel: the same two reservations
    // `win_content_extent` sized against, translated so the offset is taken below the top furniture.
    // At `top_chrome_h == 0` (aarch64, every x86 build without `wc`, and any boot whose shell has not
    // enabled a bar) this is the pre-MENUFIT expression unchanged.
    let wtop = crate::ui_status::top_chrome_h(pw, ph);
    let ox = pw.saturating_sub(ow) / 2;
    let oy = wtop
        + wbot // CASCADEFIT — centred in the area the HEIGHT CAP was taken from, not in the panel's
            .saturating_sub(wtop) // own work area: `wbot` is `ph - chrome_h(ph)` less any keep-out a
            .saturating_sub(oh) // boot window below published, so it is where this box must END.
            / 2;
    // CLICK-X86 — owner [`wm::KERNEL_OWNER_CONSOLE`]: the console still belongs to the KERNEL, and
    // both properties owner 0 was chosen for hold unchanged — it is out of `focus_ring` (which skips
    // the reserved band) and out of `close_owner`'s reach (which refuses it). What changes is the
    // third, unargued consequence of owner 0: `hit_test` skipped it, so the largest object on the
    // panel — the console the operator types into — resolved to `None` for every pointer press and
    // could not be clicked at all. A kernel row is furniture, and furniture is clickable.
    let id = wm::create_at(
        wm::KERNEL_OWNER_CONSOLE,
        surf_fb.base(),
        len,
        cw as u32,
        ch as u32,
        stride as u32,
        b"Console",
        ox + wm::BORDER(),
        oy + wm::TITLE_H() + wm::BORDER(),
    );
    if id == wm::WIN_NONE {
        serial_println!("[wc-x] console-window DECLINE reason=create-failed");
        return wm::WIN_NONE;
    }

    // Install the route. From the store's move into `FbCon` onwards, every glyph lands in the
    // window's surface.
    let mut installed = false; let mut retained = false; let (rgc, rgr) = ((cw / cell_w).max(1), (ch / cell_h).max(1)); let mut rm = cells_remint(&surf_fb, rgc, rgr, cell_w, cell_h); // CONSOLETEXT — THE REPAINT, placed HERE and not one statement earlier: every decline above this line (`console-not-ready`, `alloc`, `geometry-unavailable`, `create-failed`) returns without a window, and a mint that never happened must not consume the retained text. The one decline BELOW it, `install-contended`, does consume it — it is refusing the window as well, and the retention goes down with the window it refused. `surf_fb` is `create_at`'s row source but nothing is routed at it yet (`CONSOLE_WIN` is stored after the install block), so the whole-screenful repaint runs unmasked and unlocked against a surface no other writer can reach. ⚠ SAME-LINE fold, line-NEUTRAL.
    crate::arch::without_interrupts(|| {
        if let Some(mut c) = FBCON.try_lock() {
            if !c.ready {
                return;
            }
            c.win_fb = surf_fb;
            c.win_store = Some(core::mem::take(&mut store));
            c.cols = (cw / c.cell_w).max(1);
            c.rows = (ch / c.cell_h).max(1);
            c.col = rm.col; c.win_cells = rm.store.take(); c.cell_cols = rgc; c.cell_rows = rgr; retained = c.win_cells.is_some(); // CONSOLETEXT — adopt the cell store and the CURSOR the repaint hands back. `rm.col`/`rm.row` are `(0, 0)` verbatim whenever nothing was repainted (a first mint, a blank previous screenful, a contended take), so every boot that is not a re-mint homes the cursor exactly as it always did; on a re-mint they are the retained cursor clamped to the new grid, so the next printed line continues where the console left off instead of overwriting its own restored top row. ⚠ SAME-LINE fold, line-NEUTRAL.
            c.row = rm.row;
            installed = true;
        }
    });
    if !installed {
        // Fail closed and leave no orphan row: the window is closed and the surface is dropped with
        // `store` at the end of this scope.
        wm::close(id);
        crate::census_println!("[wc-x] console-window DECLINE reason=install-contended");
        return wm::WIN_NONE;
    }

    CONSOLE_WIN.store(id, Ordering::Relaxed); wm::winid_register_holder(&CONSOLE_WIN, "console"); // WINID (SO1(b)) — ⚠ SAME-LINE fold, line-NEUTRAL. Registering the route cell means `wm::close` clears it on EVERY close path, not only the one that remembers to call `panel_console_window_closed`. That hook stays the primary writer and is unchanged (it is the only one that also publishes the `Gui` panel-owner handover); this is the backstop, and the `route=dropped` reading in `wm::close`'s WINID witness is precisely the wire signature of a close path that reached the console row WITHOUT the hook. Idempotent by cell address, so the second boot-time open costs a pointer scan.
    // PANELOWN — the console's glyphs LEAVE THE PANEL for a window surface. From the store above,
    // `draw_fb` lands every cell in `win_fb` (cached RAM) and the compositor decides which of those
    // pixels reach the glass, so the console has stopped being a panel writer entirely. That is a
    // regime of its own and not `Gui`: the console is live here, merely indirect, where under `Gui`
    // it is silent. A capture that cannot tell the two apart cannot tell a routed console from a
    // detached one, which is the difference between text that is being composited and text that is
    // being dropped.
    //
    // The `without_interrupts` install block above has closed and this line holds no lock, which is
    // also why the two `[wc-x]` lines that follow are safe here — same context, same rule.
    publish_panel_owner(PanelOwner::ConsoleWindow, "fbcon::panel_console_window_open");
    let (gcols, grows) = ((cw / cell_w).max(1), (ch / cell_h).max(1));
    crate::census_println!(
        "[wc-x] console-window win={} panel={}x{} surf={}x{} box={}x{} at ({},{}) cell={}x{} cols={} rows={}",
        id, pw, ph, cw, ch, ow, oh, ox, oy, cell_w, cell_h, gcols, grows
    );
    crate::census_println!(
        "[wc-x] console-window panic-fallback armed win={} (panic paints the PANEL, not the window)",
        id
    );
    crate::bootlog_println!("[fbcon] remint win={} repainted_rows={} from={} grid={}x{} was={}x{} cursor={},{} retain={}", id, rm.repainted_rows, if rm.had { "cells" } else { "none" }, rgc, rgr, rm.was.0, rm.was.1, rm.col, rm.row, if retained { "ok" } else { "declined" }); route_present(); cascadefit_witness(pw, ph, ox, oy, ow, oh); route_present(); // CONSOLETEXT — the witness, on EVERY mint and UNGATED (no `witness` knob): this is the one line that separates "the console came back with its text" from "the console came back black", and the second is the defect render8 caught on the glass with nothing on the wire to name it. `from=none repainted_rows=0` is a FIRST mint; `from=cells repainted_rows=<n>` is a re-mint that restored `n` rows; `from=cells repainted_rows=0` is a re-mint whose previous screenful was genuinely blank. `retain` reads `ok` when the store was adopted by the install block — read back from `c.win_cells` inside the install block itself — and `declined` when the allocation was refused, i.e. when the NEXT mint will have nothing to repaint from. Emitted before `route_present` and outside every lock, per this function's standing rule for its two `[wc-x]` lines. ⚠ SAME-LINE fold, line-NEUTRAL. ‖ CASCADEFIT — the fit is MEASURED here, after the row exists and against the box that was actually created, and never asserted: both windows' geometry is a runtime function of the furniture, so `overlap_rows=` is the only honest statement of the rule. ⚠ SAME-LINE fold, line-NEUTRAL (PARITY.md §5.3).
    crate::loginfurn::console_prefill(id, grows, rm.repainted_rows); id // LOGINFURN (R88): the fresh console opens on the current boot's text, never blank. SAME-LINE fold
}

/// NORMALWIN — **the console window was CLOSED by the operator: stop routing presents at it.**
///
/// Peter's 2026-08-11 ruling makes the console window a normal app window with all three normal
/// buttons, so the close disc is live and this is the console side of it. Called from x86's
/// `wc_close_furniture` BEFORE `wm::close(id)` frees the row, so no present can be aimed at a slot
/// that is mid-free.
///
/// ### What is dropped, and what deliberately is NOT
/// Only [`CONSOLE_WIN`] is cleared, which is the single test every `route_present*` path takes
/// first — after this they all return without touching `wm`. The glyph ROUTE stays installed:
/// `c.win_fb` / `c.win_store` are left alone on purpose, so console text keeps landing in the
/// cached-RAM surface. Tearing the route down instead would make [`FbCon::draw_fb`] fall back to the
/// PANEL handle, and the panel belongs to the compositor — every subsequent console line would paint
/// over the desktop. Writing into an unwatched store is the harmless direction of that choice; the
/// text is on serial and in `TERM_RING` regardless, which is where the boot log actually lives.
///
/// The surface allocation therefore outlives the window, which is also what keeps this free of a
/// use-after-free: `wm::close` explicitly does not touch the surface, and `store` is owned by
/// `FbCon`, not by the table row.
///
/// Idempotent and id-checked: returns `true` only if `id` was in fact the routed console window, so
/// a stale or foreign id cannot silently unroute the live console. The panic path clears the same
/// cell independently ([`panic_screen`]) and is unaffected either way.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn panel_console_window_closed(id: wm::WinId) -> bool {
    if id == wm::WIN_NONE {
        return false;
    }
    let unrouted = CONSOLE_WIN
        .compare_exchange(id, wm::WIN_NONE, Ordering::AcqRel, Ordering::Relaxed)
        .is_ok();
    // PANELOWN — the route is TORN DOWN, so the `ConsoleWindow` regime ends and the compositor is
    // left holding the panel alone: `Gui`. Only on a SUCCESSFUL exchange — a stale or foreign id
    // did not unroute anything and must not be allowed to announce a handover that did not happen.
    // A false line here is worse than no line, because the word's only value is that it can be
    // trusted against the paint.
    //
    // ⚠ THIS SITE IS ON THE INPUT PATH — it is called from x86's `wc_close_furniture`, i.e. from a
    // pointer press on the console window's close disc. That is exactly the preemptible band the
    // LOCKFIX rule governs, so the publish is a bare atomic RMW and takes NO panel lock: not
    // `WRITER` (the boot-8 wedge is a blocking acquire from this band) and not `FBCON`. The emit
    // that follows is `witness`-gated, so a default build adds not one byte of serial traffic to a
    // click; and on a witness build `GUI_ACTIVE` is true here, so `_print` returns at its first test
    // and never reaches the mirror's `FBCON.try_lock()` at all.
    if unrouted {
        publish_panel_owner(PanelOwner::Gui, "fbcon::panel_console_window_closed");
    }
    unrouted
}

/// The stop screen: take the glass from whoever had it and paint `what` happened in words a person reads (`stopscreen`),
/// with `detail` below for whoever repairs it. What is printed after this goes to serial only. On x86 `wc`, `panicscreen`
/// paints its own noted reason instead. The words need no lock; the console's route is dropped if its lock is free.
pub fn panic_screen(what: core::fmt::Arguments, detail: core::fmt::Arguments) {
    // PANELOWN — the panic RECLAIMS the panel, stated before anything else is attempted: everything
    // below is best-effort on a dying machine (`FBCON.try_lock()`), so a capture reads the seizure
    // even from a boot whose backdrop never painted. One added statement, no lock held, no
    // restructuring of this function — the `without_interrupts` block is below, untouched.
    publish_panel_owner(PanelOwner::Panic, "fbcon::panic_screen"); #[cfg(all(target_arch = "x86_64", feature = "wc"))] super::panicscreen::seal(); // PANICSCREEN (B406): the console is detached from the glass before any panic byte prints
    GUI_ACTIVE.store(false, Ordering::Relaxed);
    // Re-arm the full mirror on quiet-panel builds: the panic text must paint whatever the build.
    #[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "desktop_firmware")))] // PANICARM — the store now matches `PANIC_MIRROR`'s OWN declaration predicate (line 44), which the CONSWIN-PI arc widened without widening this writer. The bare `x86_64` term left the flag DECLARED-BUT-UNWRITABLE on every aarch64 `desktop_firmware` build — permanently `false`, with four readers compiled there reading it: `draw_fb`'s belt, `pace_due`, `panel_mirror_held`'s `overridden`, `present_deferred`. THE ONE THAT BIT: `desktop_firmware::activate` arms `PANEL_MIRROR_HOLD` at DESKTOP-CLEAR and never clears it, and the `CONSOLE_WIN` store on the line below flips `panel_mirror_held()`'s `unrouted` term back TRUE — so on a routed desk boot every panic line was suppressed in `_print` before it touched the console lock. Red backdrop, no words, on the one path that has to work. No lock and no compositor is added here: one relaxed store on the panicking core, ahead of the `try_lock`, so the PANIC PATH LAW and LOCKFIX both stand. `defer_route_open`'s aarch64 arm deliberately stays on `in_panic_mode()` — set EARLIER, in the `#[panic_handler]` before this call, and it also covers a panic that never reaches `panic_screen`. ⚠ SAME-LINE fold, line-NEUTRAL: a line added to this file renumbers every panic `Location` below it.
    PANIC_MIRROR.store(true, Ordering::Relaxed);
    // PANIC PATH LAW — the panic path does not go through the compositor. `CONSOLE_WIN` is cleared
    // FIRST, before any panic byte can be printed, so `route_present` can never ask a dying machine
    // for a composite; the route's surface is then dropped below and `draw_fb` falls back to the
    // panel handle, which is the pre-window path verbatim. Nothing about panic output depends on
    // `wm` having a live window, on its locks being takeable, or on the compositor running at all.
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    CONSOLE_WIN.store(wm::WIN_NONE, Ordering::Relaxed);
    crate::arch::without_interrupts(|| {
        if let Some(mut c) = FBCON.try_lock() {
            if c.ready {
                // VPERF M3: force DIRECT-VRAM for the whole panic path. A panic mid-blit (or
                // mid-allocation) must still paint the red screen and its text, so the shadow is
                // dropped WITHOUT freeing (`mem::forget`) — touching the allocator from a panic
                // context that may already hold its lock would deadlock a dying machine.
                #[cfg(target_arch = "x86_64")]
                if let Some(s) = c.shadow_store.take() {
                    core::mem::forget(s);
                }
                // PANIC PATH LAW: drop the console-window route the same way and for the same
                // reason — `mem::forget` rather than a free, because the allocator's lock may
                // already be held by whatever is panicking. The grid is re-derived from the PANEL,
                // since the window's smaller `cols`/`rows` no longer describe the surface the panic
                // text is about to land on.
                #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
                {
                    if let Some(s) = c.win_store.take() {
                        core::mem::forget(s);
                    }
                    c.win_fb = FrameBuffer::new(); if let Some(k) = c.win_cells.take() { core::mem::forget(k); } c.cell_cols = 0; c.cell_rows = 0; // CONSOLETEXT — the cell store goes down with the surface it records, by `mem::forget` and for the IDENTICAL reason given two statements up: this is a panic context that may already hold the allocator's lock, and a free here would deadlock a dying machine. Zeroing the store's dims is what keeps `cell_put` from indexing a store that is gone once the grid below is re-derived against the PANEL. ⚠ SAME-LINE fold, line-NEUTRAL.
                    if c.cell_w != 0 && c.cell_h != 0 {
                        let info = c.fb.info();
                        c.cols = (info.width / c.cell_w).max(1);
                        c.rows = (info.height / c.cell_h).max(1);
                    }
                }
                c.bg = PANIC_BG;
                c.fg = crate::video::theme::CONSOLE_BRIGHT;
                c.col = 0;
                c.row = 0;
            }
        }
    });
    crate::arch::without_interrupts(|| {
        #[cfg(all(target_arch = "x86_64", feature = "wc"))]
        {
            let _ = (what, detail);
            super::panicscreen::draw_panic(&super::stopscreen::panel());
        }
        #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
        super::stopscreen::stop(what, detail);
    });
}

// ── CONSWIN-PI ──────────────────────────────────────────────────────────────────────────────────
// The Pi 4 half of CONSOLE-WINDOW / FBCON-DMG / FBCON-PACE. Everything above this line is the x86
// code UNCHANGED: this arc widened 49 `cfg` attributes in place — `all(x86_64, wc)` became
// `any(all(x86_64, wc), all(aarch64, desktop_firmware))` — and added exactly ONE statement to a function body
// (`draw_fb`'s aarch64 arm), written on the line it shares so the file's line numbering is untouched.
// That is not style. `wm.rs` proved this track that panic `Location` RECORDS EMBED LINE NUMBERS, so a
// line added to any file in the knob-off `kernel8.img` breaks its byte-identity proof; this file is
// one of them. Everything genuinely NEW therefore lives HERE, at the tail, where nothing is below it.
//
// ⚠ PANELOWN (this commit) DELIBERATELY BREAKS THAT PROPERTY FOR THIS FILE, and says so rather than
// quietly leaving the claim to be believed. Its panel-owner publishes are five ordinary statements
// in five function bodies above, each with its comment on its own lines, and its store carries no
// `cfg` on either arch or in either polarity of the `witness` knob — an arch- or feature-gated store
// would make the default image structurally different from the witness image at exactly those five
// sites, which is precisely the unpaired arch gate this directory has too many of already. So the
// knob-off `kernel8.img` built from this file is no longer byte-identical to its pre-PANELOWN twin,
// by the STORE and not merely by the line numbering; with that identity already surrendered on
// purpose, preserving the numbering would buy nothing and cost every reader of these five sites.
// The tail-only rule still stands for any arc that DOES want byte-identity; it just no longer has
// anything to protect in this particular file's default aarch64 image.
//
// What the widening buys, and what it does not. The Pi now has the same three things x86 has: a
// cached-RAM ARGB8888 console surface, a `wm` row over it (`KERNEL_OWNER_CONSOLE`), and the damage
// ledger + pacing gate that keep a per-line present from costing a whole-box repaint. What it does
// NOT buy is a second implementation of any of them — there is one `route_present_banded`, one
// `Pending`, one `panel_console_window_open`, and both arches run those same bytes.

/// CONSWIN-PI — **the pacing gate's clock RATE, in ticks per second, per architecture.**
///
/// [`pace_due`] forms a DELTA between two [`crate::arch::now_cycles`] readings and compares it to a
/// budget of `hz / PACE_HZ` ticks. `now_cycles` is `rdtsc` on x86 and `CNTVCT_EL0` on aarch64, so the
/// rate that converts those ticks to a frame period is `apic::tsc_hz()` on the one and `CNTFRQ_EL0`
/// on the other. Reading the rate through one accessor is what lets `pace_due` stay a single body:
/// before this it named `apic::tsc_hz` directly, which does not exist on aarch64 at all.
///
/// **Every degradation returns 0, and 0 means PRESENT.** That is [`pace_due`]'s uncalibrated arm —
/// it gives up on pacing and presents per line, which is precisely the pre-pacing behaviour, so a
/// board whose clock rate cannot be read is slower but never wrong. On the Pi 4 `CNTFRQ_EL0` is
/// 54 MHz and is readable from the first instruction of the kernel (it is architectural state the
/// firmware programmes, not a calibration this kernel performs), so the degraded arm is a belt on
/// aarch64 rather than a boot-early window the way it is on x86.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
#[inline]
fn pace_clock_hz() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        crate::arch::apic::tsc_hz()
    }
    #[cfg(target_arch = "aarch64")]
    {
        crate::arch::timer::cntfrq()
    }
}

/// CONSWIN-PI — **is the console ROUTED into a compositor window right now?**
///
/// The one question the Pi's activation seam ([`super::desktop_firmware::activate`]) has to ask that x86 never
/// needed to, and the reason is a real difference between the two boots rather than a port detail.
///
/// On x86 the routed console lives on the `usbdebug` bench lane, which never calls [`detach`] at all.
/// On the Pi the GUI handoff in `main.rs` ALWAYS called it — and `detach` sets `GUI_ACTIVE`, after
/// which [`_print`] returns at its first test and not one further kernel line reaches the console by
/// any path. A console window opened before that detach would hold the boot log and then never change
/// again: the frozen snapshot the PI-DESK M4 assessment predicted, and — worth saying plainly —
/// exactly what x86's own desktop lane ships today (`desktop_uefi.rs` calls its row "a FROZEN BOOT-LOG
/// SNAPSHOT for the rest of the boot").
///
/// The Pi does not have to inherit that, because the REASON for the detach is discharged by the route
/// itself. `detach` exists so that exactly one core writes the PANEL once the GUI owns it — and a
/// routed console does not write the panel: [`FbCon::draw_fb`] hands back `win_fb`, which is kernel
/// RAM no scan-out reads, and the pixels reach glass only through `wm`'s staged present. So on a boot
/// where the route was installed, the handoff SKIPS the detach and the console window stays LIVE:
/// every kernel line printed after the desktop comes up lands in it and is composited, damage-limited
/// and paced at 60 Hz, by the machinery the widening above brought over.
///
/// Fail-closed by construction: this answers `false` for every decline arm the open path has (console
/// not ready, allocation refused, geometry unavailable, create failed, install contended), and the
/// caller then detaches exactly as it always did. `desktop_firmware` off is a compile-time absence, so the
/// knob-off image never contains this at all.
///
/// PARFB — widened from `all(aarch64, desktop_firmware)` to the ROUTE's OWN condition on both arches.
/// "Is the console routed right now?" is not a Pi question; it is the routed console's question, and
/// x86's `wc` desktop has the same route and reads it from the same `CONSOLE_WIN` cell. The gate now
/// names exactly where a route can exist, which is the only honest gate for a query about the route.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] // PARFB
pub fn console_is_routed() -> bool {
    CONSOLE_WIN.load(Ordering::Relaxed) != wm::WIN_NONE
}

// ⚠ APPEND-ONLY TAIL. Everything below is deliberately at the END of this file. `draw_fb`'s standing
// note (see its one-line aarch64 branch) is that a line ADDED to this file renumbers every panic
// `Location` below it, and this file is compiled into the knob-off `kernel8.img` whose byte-identity
// is the Pi track's standing proof. Adding at the tail adds no line above any existing statement, so
// no `Location` moves. New fbcon code on this track goes here unless it cannot.

/// FONT-PI — **arm the shared anti-aliased face for the Pi's console.**
///
/// ### The gap this closes
///
/// The GR27 fonts merge left `FbCon::aa` with exactly one writer, [`panel_console_resume`], which is
/// `#[cfg(target_arch = "x86_64")]` and reached only from the Kepler takeover. Its own doc said the
/// arrangement was intentional — *"early boot and aarch64 keep the raw 8x8 path unchanged"* — and for
/// early boot it still is. For aarch64 it was not a decision so much as the absence of one: there was
/// no aarch64 seam to put the arming in when that arc was written. [`super::desktop_firmware::activate`] is now
/// that seam, and this is the Pi's half of what `panel_console_resume` does on x86.
///
/// So a Pi desktop boot no longer carries two faces side by side: the captions, the bar, the crystal
/// menu and the dock were already the anti-aliased face (their metrics resolve through
/// `wm::TITLE_CELL_*`, which is arch-neutral), while the console INSIDE those windows was an 8x8
/// bitmap at scale 1 — ~0.8 mm on the 1920x1200 bench panel, the size metal sitting #30 recorded as
/// simply not visible.
///
/// ### What it does NOT do, and why
///
/// It does not clear the panel and it does not replay the boot ring. `panel_console_resume` does both
/// because on x86 it is undoing a calibration pattern the takeover drew; the Pi arrives here having
/// already had its panel cleared by PIDESK DESKTOP-CLEAR one step earlier, and its boot log is going
/// into a window that is about to be created empty. Re-homing the CELL is the whole job.
///
/// ### Ordering
///
/// Must run BEFORE [`panel_console_window_open`], which reads `c.cell_w`/`c.cell_h` to size the
/// console window's surface in whole cells. Called unconditionally at the seam — before the dock's
/// host check, not after — so the face is armed even on a panel too small to be given a console
/// WINDOW: on that path the boot log stays on the glass, and legible boot text on the glass is worth
/// more there, not less. Idempotent: re-arming sets the same three fields to the same values.
///
/// Returns the armed `(cell_w, cell_h)`, or `None` if the console was not ready to be re-homed.
#[cfg(all(target_arch = "aarch64", any(feature = "desktop_firmware", feature = "orinface")))] // ORIN-FACE — the `pidesk` gate was INCIDENTAL, not load-bearing: this body names `FBCON`, four `FbCon` fields and `video::font::CELL_W`/`CELL_H`, and `video::font` is declared unconditionally on both arches (`video/mod.rs`). Nothing in it reaches `pidesk`, `dock`, `wm` or the compositor — the gate recorded where the code was WRITTEN (the Pi's desktop seam), not what it needs. Widened, never moved: every `pidesk` build sees exactly the function it saw before. ⚠ SAME-LINE attribute widening, per `draw_fb`'s standing note.
pub fn panel_console_face_arm() -> Option<(usize, usize)> {
    let mut armed = None;
    crate::arch::without_interrupts(|| {
        if let Some(mut c) = FBCON.try_lock() {
            if !c.ready {
                return;
            }
            // The face's own advance and cell height replace the 1-bit cell and its integer
            // magnification, exactly as the x86 seam does it — `scale` is retired here too, since a
            // magnified alpha raster is not what any of this wants.
            c.scale = 1;
            c.aa = true;
            c.cell_w = crate::video::text::arm_grid(c.fb.info().width).0; // KERNELFONT2 (B363): the dpi-scaled grid cell, as the x86 seam
            c.cell_h = crate::video::text::grid_cell().1;
            // The grid follows the cell. If the console is subsequently routed into a window,
            // `panel_console_window_open` recomputes both against the WINDOW's extent; until then
            // these are the panel's, which is the surface the console is still drawing on.
            let info = c.fb.info();
            c.cols = (info.width / c.cell_w).max(1);
            c.rows = (info.height / c.cell_h).max(1);
            // Home the cursor: the cell just changed size under a grid whose current (col, row) was
            // counted in the OLD one, so leaving it alone would place the next glyph off its cell.
            c.col = 0;
            c.row = 0;
            armed = Some((c.cell_w, c.cell_h));
        }
    });
    armed
}

/// DESKHOLD — **is the panel mirror being held off the glass right now?**
///
/// ### The defect this closes, and why it is a ONE OS one
///
/// On x86 the panel console mirror is OFF by default: `_print`'s QUIET-PANEL gate returns at its
/// first test unless `bootlog` or `PANEL_CONSOLE` (the Kepler takeover's own seam) says otherwise,
/// so a `wc` desktop NEVER has fbcon as a second writer on compositor-owned pixels. aarch64 has no
/// such gate — `_print` mirrors the whole serial stream onto the panel, from every core, until
/// `GUI_ACTIVE`. That was harmless while the Pi's glass WAS the console. It stopped being harmless
/// the moment `desktop_firmware::activate` cleared the panel to `DESKTOP_BG` and started compositing windows
/// onto it, because from that line until [`panel_console_window_open`] installs the glyph route
/// there are two writers on the same pixels, and the compositor is not the loud one:
///
///   * every newline plans two FULL-PANEL-WIDTH `Op::Fill` bands one cell tall (`plan_newline`), so
///     a printing core repaints `2 * cell_h` rows of the glass, edge to edge, per line;
///   * FONT-PI took that cell from 8x8 to 7x16, doubling the rows blacked per line and halving the
///     lines needed to sweep the whole panel (60 -> 30) — and it arms the face at the TOP of
///     `activate`, i.e. INSIDE the two-writer window;
///   * with the anti-aliased face every glyph also paints its full opaque cell rather than ~22 set
///     bits, so the sweep now leaves alpha-blended `FG_DEFAULT` on the glass as well as black.
///
/// Measured consequences on the armed gate, all three of them the same second writer:
/// `[wc-d] verify win=1 band=0..80 … got=0x1b1b1b want=0x000000` (an anti-aliased `0xc0c0c0` edge
/// over `BG_DEFAULT`, a value the pre-FONT-PI 1-bit face could not produce — the tree's own record of
/// this class reads `got=0xc0c0c0`); `[wc-f] twin … comp_bad=4096 direct_bad=4096 got=0x000000`, both
/// probe blocks wholly `BG_DEFAULT` between the probe's paint and its read-back; and
/// `[wc-x] console-window DECLINE reason=install-contended`, which is `FBCON.try_lock()` losing to a
/// printing core in the same window.
///
/// ### What the hold does, and what it deliberately does not
///
/// Held, `_print` charges the tap `suppressed` and returns before it touches the console lock at all.
/// SERIAL IS UNTOUCHED — every line is on the wire, which is where this kernel's evidence lives; what
/// stops is the second writer on pixels the compositor owns. It is armed once, by `desktop_firmware::activate`
/// at the DESKTOP-CLEAR that takes the glass, and it covers exactly the gap between that line and the
/// route install below it: from the route onwards the console's way to glass is its WINDOW, exactly
/// as on x86. On the decline path there is no window, so the hold stands for the boot and the log is
/// serial-only — also exactly as on x86, and the honest reading of "the desktop owns the glass"
/// rather than a second class of Pi-only desktop.
///
/// THE PANIC OVERRIDE IS EXPLICIT: a held mirror is ignored while `PANIC_MIRROR` is set, so
/// `panic_screen`'s red backdrop and its text reach the panel whatever the desktop had claimed. That
/// is the same belt-and-braces `_print`'s x86 mute gate keeps, for the same reason.
///
/// PARFB — BOTH GATE TERMS WERE INCIDENTAL, on ORIN-FACE's own argument. The `feature` term is the
/// one that costs: `desktop_firmware` was never the only desk. The Orin comes up through `orindesk`,
/// and the two-writer window this closes — a desk clears the glass, and `_print` keeps painting on it
/// until the glyph route installs — is that desk's window too, verbatim. With the knob term in place
/// the mechanism could not be armed there at all, because it did not exist to arm. The `target_arch`
/// term went with it: this body names `FBCON` and one `AtomicBool`, and x86 has both. On x86 the
/// QUIET-PANEL gate still makes the hold redundant on every path that exists today, so the widening
/// buys x86 an ARMABLE mechanism and changes no x86 boot — nothing calls `panel_mirror_hold`, so the
/// flag reads false forever and `_print`'s test short-circuits on its first relaxed load.
///
/// ⚠ ARMING IT IS A CALL SITE, AND THE CALL SITE IS NOT IN THIS FILE. See the report's out-of-lane
/// coordinates for the `orindesk` DESKTOP-CLEAR seam that has to call `panel_mirror_hold(true)`.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))] // PARFB
static PANEL_MIRROR_HOLD: AtomicBool = AtomicBool::new(false);

/// DESKHOLD — arm the hold described above. Called by `desktop_firmware::activate`'s DESKTOP-CLEAR.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))] // PARFB
pub fn panel_mirror_hold(on: bool) {
    if on {
        glass_sync(); // what was printed before the hold is drawn before it, not over the desktop
    }
    PANEL_MIRROR_HOLD.store(on, Ordering::Relaxed);
}

/// DESKHOLD — the test `_print` folds into its `GUI_ACTIVE` gate. Compile-time `false` everywhere the
/// hold does not exist, so x86 and every knob-off Pi build reach that gate exactly as before.
///
/// THREE terms, and the third is what keeps this a PANEL hold rather than a console mute. Once the
/// glyph route is installed `draw_fb()` is the window's surface and `_print` writes no panel pixel at
/// all, so there is nothing left for the hold to protect — and holding on would leave the console
/// WINDOW blank for the rest of the boot, which is the one outcome worse than the defect. The hold
/// therefore lifts exactly when the route makes it redundant, and stays armed forever on the decline
/// path, where there is no window and the panel is the only thing a print could reach.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))] // PARFB — see the static's note.
fn panel_mirror_held() -> bool {
    #[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "desktop_firmware")))] let overridden = PANIC_MIRROR.load(Ordering::Relaxed); #[cfg(not(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "desktop_firmware"))))] let overridden = false; // PARFB — `PANIC_MIRROR`'s OWN predicate, quoted rather than assumed. Where the flag does not exist there is no panic mirror that could override the hold, so the term is a compile-time `false`. ⚠ SAME-LINE fold, line-NEUTRAL.
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] let unrouted = CONSOLE_WIN.load(Ordering::Relaxed) == wm::WIN_NONE; #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] let unrouted = true; // PARFB — `CONSOLE_WIN`'s own predicate. A build with no glyph ROUTE has no window for the hold to become redundant against, so the third term is a compile-time `true` there rather than a missing static. ⚠ SAME-LINE fold, line-NEUTRAL.
    PANEL_MIRROR_HOLD.load(Ordering::Relaxed) && !overridden && unrouted
}

/// DESKHOLD — the arm for an arch this kernel does not build. See the sibling above.
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
fn panel_mirror_held() -> bool {
    false
}

/// LIVECON — **are the console window's presents DEFERRED to a service pass?**
///
/// ### The one fact that separates a live console from a reverted one
///
/// `detach()` is not what makes the desktop's console window a frozen snapshot; it is only the last
/// of two things that do. The route itself already discharges the detach's reason
/// ([`console_is_routed`] carries that argument in full), and the previous arc duly implemented the
/// skip — and then MEASURED it, at bench geometry, and reverted it. The measurement is quoted in
/// `super::desktop_firmware::activate`'s live-console ledger and the verdict is one sentence: *discharging "who
/// writes the PANEL" does not discharge "who drives the COMPOSITOR"*. A routed console presents from
/// PRINT context, on whatever core printed, and after the handoff the Pi prints from every core it
/// has — so the console became an unsynchronised compositor client, `[wc-g] … slow=yes -> RACE-BLIT`,
/// `[wc-d] verify … -> FAIL`, and a synchronous exception.
///
/// ### What this latch changes, and what it deliberately does not
///
/// Armed, the three PRINT-CONTEXT entries ([`route_present`], [`route_present_rows`],
/// [`route_present_pending`]) record their rows in [`PEND`] exactly as they always did and then
/// RETURN, without taking `wm`'s window table and without compositing. Nothing else moves: the
/// ledger, the `Owed` three-way, the [`PACE_HZ`] gate, the [`ROUTE_BUSY`] guard and the recycled-id
/// fence are all untouched, and the rows a deferred call recorded are exactly the rows the next take
/// carries — which is the SAME guarantee the pacing gate has always made about a held band, reached
/// by the same path.
///
/// The take is then made by [`console_service`], from the render service's per-pass body, and that is
/// the whole of the port: the console stops being an N-core client at line cadence and becomes a
/// single-core one at frame cadence, which is the shape the witness battery can survive. It is the
/// hook x86's bench lane has called for exactly this reason since FBCON-PACE; this arc gives it its
/// second caller rather than inventing a second mechanism.
///
/// ### Every degradation presents
///
/// * **THE PANIC PATH LAW is preserved, and preserved HERE rather than downstream.** A deferred
///   present that waited for a render pass would be a present the panic path never gets — the render
///   task is not scheduled again after a panic. So `PANIC_MIRROR` disarms the deferral outright, and
///   every print from `panic_screen` onwards composites inline on the panicking core exactly as it
///   does today. (`panic_screen` also clears `CONSOLE_WIN`, so this is the second of two independent
///   guards, the same belt-and-braces `draw_fb` and `panel_mirror_held` keep.)
/// * A service pass that never comes (a wedged render core) leaves rows OWED, not lost: they sit in
///   `PEND` and the next take — a pass, a [`console_flush`], or [`detach`]'s sync point — carries
///   them. Staleness, never a dropped band.
/// * Knob off, this is an `#[inline(always)] false` and the three entries fold back to the bare
///   `route_present_banded` call they have always been.
///
/// Arch-neutral on purpose: the gate is `feature = "livecon"` and nothing else, so the x86 wire-in is
/// a `console_present_defer(true)` at `desktop_uefi::activate` whenever that arc wants it.
#[cfg(all(
    feature = "livecon",
    any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))
))]
static PRESENT_DEFERRED: AtomicBool = AtomicBool::new(false);

/// LIVECON — arm/disarm the deferral described above. Called by `super::desktop_firmware::activate` once the
/// desktop is up and the route is installed, i.e. at the last instant the boot is still single-core
/// through this seam; everything `activate` itself printed has already reached the window inline.
#[cfg(all(
    feature = "livecon",
    any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))
))]
pub fn console_present_defer(on: bool) {
    PRESENT_DEFERRED.store(on, Ordering::Relaxed);
}

/// LIVECON — the test the three print-context entries fold in. See [`PRESENT_DEFERRED`].
#[cfg(all(
    feature = "livecon",
    any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))
))]
#[inline]
fn present_deferred() -> bool {
    PRESENT_DEFERRED.load(Ordering::Relaxed) && !PANIC_MIRROR.load(Ordering::Relaxed)
}

/// LIVECON — presents the RENDER service actually issued for the console window since the deferral
/// was armed, i.e. since the GUI handoff. On a frozen-snapshot boot this number does not exist,
/// because there is no caller: `detach` has stopped every print and the window never changes again.
#[cfg(all(
    feature = "livecon",
    any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))
))]
static LIVE_PRESENTS: AtomicU64 = AtomicU64::new(0);

/// LIVECON — one-shot latch for the census line below.
#[cfg(all(
    feature = "livecon",
    any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))
))]
static LIVE_CENSUS_DONE: AtomicBool = AtomicBool::new(false);

/// LIVECON — how many render-service presents the census waits for before it speaks.
///
/// Not 1. One present proves the hook is wired, which is the weaker claim and the one a boot could
/// satisfy by accident on the pass that happens to straddle the handoff. Eight proves the console is
/// being SERVICED — that print context kept feeding the ledger and the render core kept taking it,
/// repeatedly, after the point at which the frozen boot stops forever.
#[cfg(all(
    feature = "livecon",
    any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))
))]
const LIVE_CENSUS_AT: u64 = 8;

/// LIVECON — **the render service's console pass, and the one line that proves the port.**
///
/// A thin bracket around [`console_service`] and nothing more: the service call is unchanged, still
/// paced, still free on a clean ledger, still a no-op when the console is not routed. What the
/// bracket adds is a READBACK — it watches [`PACE_RAN`] across the call, so it counts presents that
/// actually happened rather than passes that asked for one, which is the same "read it back, do not
/// infer it from having called it" discipline `super::desktop_firmware::activate` applies to its own composite.
///
/// The census it emits is the arc's evidence, in terms the ledger already keeps:
///
/// * `presents=` — presents issued FROM THIS SERVICE, after the handoff. A frozen console's is 0 and
///   this line never appears at all, which is what makes its presence the proof rather than its
///   contents.
/// * `held=` — the print-context calls the pacing gate deferred. Under LIVECON this is where every
///   deferred line lands, so a nonzero `held` beside a climbing `presents` is the mechanism stated as
///   two numbers: text arrived on N cores, pixels left on one.
/// * `busy=` — [`ROUTE_BUSY`] declines. This is the number the reverted cut made large; a routed
///   console driven from one core cannot contend with itself.
///
/// Silent until the count is reached, and silent forever after: one line per boot.
#[cfg(all(
    feature = "livecon",
    any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))
))]
pub fn console_live_service() {
    if !PRESENT_DEFERRED.load(Ordering::Relaxed) {
        return;
    }
    let before = PACE_RAN.load(Ordering::Relaxed);
    console_service();
    if PACE_RAN.load(Ordering::Relaxed) == before {
        return;
    }
    let n = LIVE_PRESENTS.fetch_add(1, Ordering::Relaxed) + 1;
    if n >= LIVE_CENSUS_AT && !LIVE_CENSUS_DONE.swap(true, Ordering::Relaxed) {
        crate::census_println!(
            "[wc-x] livecon census presents={} ran={} held={} busy={} idle={} (the console window presented {} times FROM THE RENDER SERVICE after the GUI handoff — a frozen snapshot presents none and prints no such line)",
            n,
            PACE_RAN.load(Ordering::Relaxed),
            PACE_HELD.load(Ordering::Relaxed),
            PACE_BUSY.load(Ordering::Relaxed),
            PACE_IDLE.load(Ordering::Relaxed),
            n
        );
    }
}

/// LIVECON — the absent-knob arm. Compile-time `false`, so the deferral folds out entirely.
#[cfg(not(all(
    feature = "livecon",
    any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))
)))]
#[allow(dead_code)]
#[inline(always)]
fn present_deferred() -> bool {
    false
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════════
// FBCONPAR — the two aarch64 halves of a `video/` parity survey (orin 8, 2026-08-26). Both live HERE,
// in the APPEND-ONLY TAIL, for the reason stated at the tail marker above: a line ADDED anywhere else
// in this file renumbers every panic `Location` below it, and this file is compiled into the knob-off
// `kernel8.img` whose byte-identity is the Pi track's standing proof. Every wire-in above is a
// SAME-LINE fold or a SAME-LINE attribute widening; nothing in this arc moved a line.
//
// NOTHING HERE HAS BEEN ON HARDWARE. Both knobs are default OFF and UNFLOWN.
// ═══════════════════════════════════════════════════════════════════════════════════════════════════

/// ORIN-DEFER — is the cached-RAM shadow attached?
///
/// `FbCon::shadow_store` is an x86-ONLY field (the 2012 rMBP's uncached-GOP shadow), so
/// [`PanelSink::flush`]'s own decline test could not survive the widening as a bare field read. This
/// is that test, arch-split: the identical predicate on x86, a compile-time `false` on aarch64 where
/// the field does not exist and the cost it exists to avoid does not either.
impl FbCon {
    #[cfg(target_arch = "x86_64")]
    #[inline]
    fn shadowed(&self) -> bool {
        self.shadow_store.is_some()
    }
    /// The absent-field arm. See the sibling above.
    #[cfg(not(target_arch = "x86_64"))]
    #[allow(dead_code)]
    #[inline(always)]
    fn shadowed(&self) -> bool {
        false
    }
}

// ─── ITEM 1 · ORIN-FACE ────────────────────────────────────────────────────────────────────────────

/// ORIN-FACE — **arm the anti-aliased console face on an ordinary Orin boot.**
///
/// ### The parity gap, with both sides named
///
/// x86 arms the face in [`panel_console_resume`] (`#[cfg(target_arch = "x86_64")]`, this file), from
/// the end of `drivers/gpu/kepler_display.rs::takeover_display`: `c.scale = 1; c.aa = true;
/// c.cell_w = font::CELL_W; c.cell_h = font::CELL_H;` and a regrid. aarch64's counterpart
/// [`panel_console_face_arm`] performs exactly those four writes and the same regrid — and was gated
/// `all(target_arch = "aarch64", feature = "desktop_firmware")`, with two callers, NEITHER of which an ordinary
/// Orin boot reaches:
///
///   * `video/pidesk.rs::activate` — its `pidesk` + `baremetal` gate is UNSATISFIABLE on this board
///     (`baremetal = ["pi"]`, and `pi` + `tegra` is a hard `compile_error!` in
///     `arch/aarch64/serial.rs`); and
///   * `arch/aarch64/display_tegra.rs::orin_conwin` — which DECLINES with
///     `reason=ordering-rule` unless `orindesk` AND `orinclick` are armed too (the §6.1 rule), and
///     which in any case only exists on an image built with `UNAOS_ORINCONWIN=1`.
///
/// So the cure was present, compiled, type-checked and unreachable, and the Orin console kept the raw
/// font8x8 cell at scale 1 — ~0.8 mm on the 1920x1200 bench panel, the size metal sitting #30
/// recorded as simply not visible. That is the one item in this survey an operator can SEE.
///
/// ### Why a new knob rather than widening `pidesk`
///
/// `pidesk` on this board pulls in the whole desktop cascade — `dock::focus_set` reaches
/// `arch::aarch64::syscall`, the module `arch/aarch64/mod.rs` gates behind `aarch64_el0` (the named
/// EL0 capability; the dock seam itself keeps the implying longhand `any(baremetal, tegra_el0)`
/// spelling, byte-identical to its negated no-op twin — see the EL0-NAMING markers there) — and
/// §5.2's stop-line stands over it
/// (a 16 KiB stack overflow on two consecutive Pi metal boots that no QEMU gate in this tree can
/// reproduce). Arming a FONT must not require crossing that. `orinface` is standalone, mirroring
/// `orindesk`/`orinclick`'s spelling: no window, no `wm` lock, no `dock`, no syscall surface. The
/// `pidesk` gate on `panel_console_face_arm` was INCIDENTAL — it recorded where the code was written,
/// not what it needs — so it is WIDENED (`any(feature = "desktop_firmware", feature = "orinface")`) and every
/// `pidesk` build, Pi included, sees exactly the function it saw before.
///
/// ### The seam, and why it is `init` and not the terminus line
///
/// [`init`] is what RESETS the cell to font8x8 (`c.aa = false; c.cell_w = CELL_W;`), and everything an
/// Orin operator reads is printed after it. Arming at `tegra_early_stop`'s terminus would leave the
/// entire boot log at 0.8 mm and fix only what prints afterwards. This runs on `init`'s closing line,
/// OUTSIDE the interrupt mask and OUTSIDE the `FBCON` lock that block just released — required, since
/// [`panel_console_face_arm`] takes `FBCON.try_lock()` itself and this wrapper then prints.
///
/// Idempotent, and composes with rung 4: with `orinconwin` also armed, `orin_conwin` re-arms the same
/// four fields to the same values before it sizes the console window, exactly as it does today.
///
/// ### THE VERDICT, AND THE FALSE PASS IT MAKES IMPOSSIBLE
///
/// A wrapper that printed `ARMED` because it CALLED the arming function would be the same defect this
/// whole item is about: a claim standing in for a fact. So the line is derived from a READBACK — the
/// console state is re-taken after the arm and the fields are read out of it — and the verdict
/// crosses that readback against `video::font`'s own constants:
///
///   * `[conface] ARMED …` — read back `aa=1` and the cell equal to `font::CELL_W`x`CELL_H`.
///   * `[conface] MISMATCH …` — the arm returned a cell but the readback disagrees with it or with
///     the face. This is the state that used to be indistinguishable from a pass.
///   * `[conface] DECLINE reason=console-not-ready …` — `panel_console_face_arm` answered `None`
///     (`!c.ready`, or `FBCON` contended). The console keeps font8x8; the boot is otherwise unchanged.
///   * `[conface] DECLINE reason=readback-contended …` — the arm reported a cell but the lock could
///     not be retaken to prove it. Reported as a decline, never as a pass.
///
/// One line per call, on every polarity, so a silent decline can never look like "never ran".
#[cfg(all(target_arch = "aarch64", feature = "orinface"))]
static ORINFACE_RUNS: AtomicU64 = AtomicU64::new(0);

/// ORIN-FACE — runs whose READBACK confirmed the face. Drained by the `serial_println!` in
/// [`orin_face_arm`], which is the only reader and ships in the same commit.
#[cfg(all(target_arch = "aarch64", feature = "orinface"))]
static ORINFACE_ARMED: AtomicU64 = AtomicU64::new(0);

/// ORIN-FACE — the seam. See [`ORINFACE_RUNS`] for the whole argument.
#[cfg(all(target_arch = "aarch64", feature = "orinface"))]
pub fn orin_face_arm() {
    let runs = ORINFACE_RUNS.fetch_add(1, Ordering::Relaxed) + 1;
    let asked = panel_console_face_arm();
    // THE READBACK. Re-take the console and read the fields out of it, rather than trusting the
    // values we asked for — `orin_conwin`'s standing "read it back, do not infer it from having
    // called it" discipline. `try_lock`, so a contended readback is reported as one.
    let mut seen: Option<(bool, usize, usize, usize, usize, usize, usize)> = None;
    crate::arch::without_interrupts(|| {
        if let Some(c) = FBCON.try_lock() {
            let info = c.fb.info();
            seen = Some((c.aa, c.cell_w, c.cell_h, c.cols, c.rows, info.width, info.height));
        }
    });
    let want = crate::video::text::grid_cell(); // KERNELFONT2 (B363): the armed cell is the dpi-scaled grid (font::CELL_W x CELL_H at scale 1.0)
    match (asked, seen) {
        (None, _) => serial_println!(
            "[conface] DECLINE reason=console-not-ready runs={} armed={} want={}x{} (panel_console_face_arm answered None — the console was not ready or FBCON was contended; the console keeps font8x8 at scale 1 and nothing else about this boot changes)",
            runs,
            ORINFACE_ARMED.load(Ordering::Relaxed),
            want.0,
            want.1
        ),
        (Some((aw, ah)), None) => serial_println!(
            "[conface] DECLINE reason=readback-contended runs={} armed={} asked={}x{} want={}x{} (the arm reported a cell but FBCON could not be retaken to prove it — reported as a decline, never as a pass)",
            runs,
            ORINFACE_ARMED.load(Ordering::Relaxed),
            aw,
            ah,
            want.0,
            want.1
        ),
        (Some((aw, ah)), Some((aa, cw, ch, cols, rows, pw, ph))) => {
            if aa && cw == want.0 && ch == want.1 && (cw, ch) == (aw, ah) {
                let armed = ORINFACE_ARMED.fetch_add(1, Ordering::Relaxed) + 1;
                serial_println!(
                    "[conface] ARMED runs={} armed={} panel={}x{} cell={}x{} grid={}x{} aa=1 face=noto16-aa (READ BACK from the console after the arm, not asserted from the call: the aarch64 counterpart of x86's panel_console_resume now runs on an ordinary Orin boot, at fbcon::init, with no desktop and no compositor window involved) -> ARMED",
                    runs, armed, pw, ph, cw, ch, cols, rows
                );
            } else {
                serial_println!(
                    "[conface] MISMATCH runs={} armed={} panel={}x{} asked={}x{} readback={}x{} aa={} grid={}x{} want={}x{} (the arm returned but the console does not hold the face — this is the state that used to be indistinguishable from a pass) -> MISMATCH",
                    runs,
                    ORINFACE_ARMED.load(Ordering::Relaxed),
                    pw, ph, aw, ah, cw, ch, aa as u8, cols, rows, want.0, want.1
                );
            }
        }
    }
}

// ─── ITEM 2 · ORIN-DEFER ───────────────────────────────────────────────────────────────────────────

/// ORIN-DEFER — **is the split layout/paint route open for this line?**
///
/// The panic gate, arch-split because the two arches do not have the same EARLIEST panic signal.
/// Sending PANIC output down the split path is what the x86 design excludes by name ("a panic must
/// never find the `FBCON` lock held by a preempted paint"), so each arm takes whichever signal is
/// already true by the time the first panic line reaches `_print`. On x86 that is
/// `!PANIC_MIRROR.load(Relaxed)` — the exact expression [`_print`] carried before this arc, unchanged
/// byte for byte. On aarch64 it is [`crate::serial_ring::in_panic_mode`], set by the
/// `#[panic_handler]` BEFORE [`panic_screen`] and before its first `serial_println!` — EARLIER than
/// `PANIC_MIRROR` (which PANICARM now writes on this arch too), and true for a panic that never reaches `panic_screen` at all. The arm that closes the window widest wins; the two do NOT merge.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn defer_route_open() -> bool {
    !PANIC_MIRROR.load(Ordering::Relaxed)
}

/// ORIN-DEFER — the aarch64 arm. See the sibling above for why it is not `PANIC_MIRROR`.
#[cfg(all(target_arch = "aarch64", feature = "orindefer"))]
#[inline(always)]
fn defer_route_open() -> bool {
    !crate::serial_ring::in_panic_mode()
}

/// ORIN-DEFER — the absent-knob arm: no split route exists, so it is never open.
#[cfg(not(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "orindefer"))))]
#[allow(dead_code)]
#[inline(always)]
fn defer_route_open() -> bool {
    false
}

/// ORIN-DEFER — **lines that reached the armed split route.** The denominator.
///
/// ### The ledger, and the false PASS it makes impossible
///
/// The defect this whole survey is about is a feature that is compiled, banner-visible and never
/// actually reached. Porting PANEL-DEFER to aarch64 could reproduce it exactly: `orindefer` in the
/// `⚡ kernel features:` banner, `PanelSink` linked into the image, and every line still falling to
/// `print_masked` because the console was never ready, a shadow was attached, or `FBCON` lost its
/// first chunk every time — with nothing on the wire to say so.
///
/// So the census fires on [`DEFER_SEEN`], never on [`DEFER_SPLIT`], and its verdict is DERIVED from
/// the split count rather than from the feature being on:
///
///   * `-> DEFERRED` — `split > 0`. Lines were laid out masked and PAINTED UNMASKED. The claim.
///   * `-> CLASSIC-ONLY` — `split == 0`. The route was armed, reached, and never once taken. This is
///     the polarity that used to be silent, and it is now a named verdict on the wire.
///   * `-> LEDGER-MISMATCH` — `split + empty + classic > seen`, which the wire-in makes impossible by
///     construction (every charge is taken inside the same `defer_route_open()` test as `seen`).
///     Recordable so that it cannot become unrecordable.
///
/// `unaccounted = seen - (split + empty + classic)` is the lines in flight on other cores at the
/// instant of the read; it is expected to be small and non-negative, never zero-by-law.
///
/// One line per boot, at [`DEFER_CENSUS_AT`] lines. The latch is taken with `swap` BEFORE the print,
/// so the nested `_print` the census line itself causes is bounded at depth one and cannot recurse.
#[cfg(all(target_arch = "aarch64", feature = "orindefer"))]
static DEFER_SEEN: AtomicU64 = AtomicU64::new(0);

/// ORIN-DEFER — lines the split path OWNED: layout masked + locked, pixels unmasked + unlocked.
#[cfg(all(target_arch = "aarch64", feature = "orindefer"))]
static DEFER_SPLIT: AtomicU64 = AtomicU64::new(0);

/// ORIN-DEFER — lines the route accepted that painted nothing (control-only: `\r`, ignored bytes).
#[cfg(all(target_arch = "aarch64", feature = "orindefer"))]
static DEFER_EMPTY: AtomicU64 = AtomicU64::new(0);

/// ORIN-DEFER — lines that fell back to the fully-masked classic route, untouched and whole.
#[cfg(all(target_arch = "aarch64", feature = "orindefer"))]
static DEFER_CLASSIC: AtomicU64 = AtomicU64::new(0);

/// ORIN-DEFER — mid-line tears: the first chunk won `FBCON` and painted, a later one lost it. The
/// tail is legitimately lost (see [`PanelSink::flush`]); this arc's own count of it, beside the tap's.
#[cfg(all(target_arch = "aarch64", feature = "orindefer"))]
static DEFER_TEAR: AtomicU64 = AtomicU64::new(0);

/// ORIN-DEFER — one-shot latch for the census.
#[cfg(all(target_arch = "aarch64", feature = "orindefer"))]
static DEFER_CENSUS_DONE: AtomicBool = AtomicBool::new(false);

/// ORIN-DEFER — lines seen before the census speaks.
///
/// Not 1, and not 8. One line proves the wire-in compiled. This threshold has to be past the point
/// where the console is unambiguously up and printing steadily, so that a `split == 0` reading is a
/// real `CLASSIC-ONLY` verdict about a working console and not an artefact of counting the handful of
/// lines that legitimately precede `fbcon::init`'s completion.
#[cfg(all(target_arch = "aarch64", feature = "orindefer"))]
const DEFER_CENSUS_AT: u64 = 64;

/// ORIN-DEFER — charge one line reaching the armed route, and emit the census when it comes due.
#[cfg(all(target_arch = "aarch64", feature = "orindefer"))]
#[inline]
fn defer_note_seen() {
    let n = DEFER_SEEN.fetch_add(1, Ordering::Relaxed) + 1;
    if n < DEFER_CENSUS_AT || DEFER_CENSUS_DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    let split = DEFER_SPLIT.load(Ordering::Relaxed);
    let empty = DEFER_EMPTY.load(Ordering::Relaxed);
    let classic = DEFER_CLASSIC.load(Ordering::Relaxed);
    let accounted = split + empty + classic;
    let verdict = if accounted > n {
        "LEDGER-MISMATCH"
    } else if split > 0 {
        "DEFERRED"
    } else {
        "CLASSIC-ONLY"
    };
    serial_println!(
        "[condefer] census seen={} split={} empty={} classic={} tear={} unaccounted={} chunk={} -> {} (DEFERRED means aarch64 console lines were laid out under the interrupt mask and PAINTED OUTSIDE it, which is x86's PANEL-DEFER shape reached on this arch; CLASSIC-ONLY means the route was armed and reached and never once taken — the compiled-but-unreachable polarity this arc exists to make speakable)",
        n,
        split,
        empty,
        classic,
        DEFER_TEAR.load(Ordering::Relaxed),
        n.saturating_sub(accounted),
        CHUNK,
        verdict
    );
}

/// ORIN-DEFER — charge a line the split path owned.
#[cfg(all(target_arch = "aarch64", feature = "orindefer"))]
#[inline]
fn defer_note_split() {
    DEFER_SPLIT.fetch_add(1, Ordering::Relaxed);
}

/// ORIN-DEFER — charge a line the route accepted that painted nothing.
#[cfg(all(target_arch = "aarch64", feature = "orindefer"))]
#[inline]
fn defer_note_empty() {
    DEFER_EMPTY.fetch_add(1, Ordering::Relaxed);
}

/// ORIN-DEFER — charge a line that fell back to the classic fully-masked route. Guarded by the same
/// [`defer_route_open`] test the block above uses, so panic lines are never counted and
/// `split + empty + classic <= seen` holds by construction.
#[cfg(all(target_arch = "aarch64", feature = "orindefer"))]
#[inline]
fn defer_note_classic() {
    if defer_route_open() {
        DEFER_CLASSIC.fetch_add(1, Ordering::Relaxed);
    }
}

/// ORIN-DEFER — charge a mid-line tear.
#[cfg(all(target_arch = "aarch64", feature = "orindefer"))]
#[inline]
fn defer_note_tear() {
    DEFER_TEAR.fetch_add(1, Ordering::Relaxed);
}

/// ORIN-DEFER — the absent-knob arms. Every wire-in above folds to nothing on x86 and on any aarch64
/// build without the knob, so those images are byte-identical to baseline.
///
/// `#[allow(dead_code)]` on four of the five, and it is load-bearing rather than cosmetic: three of
/// these (`seen`, `split`, `empty`) are called ONLY from inside `_print`'s PANEL-DEFER block, which is
/// itself `#[cfg]`'d away on an aarch64 build without the knob — so on the knob-off `arm-tegra` /
/// `arm-pi` polarity they have no caller at all and would each raise a `dead_code` warning in the
/// exact image whose byte-identity is the Pi track's standing proof. `classic` is the one that does
/// NOT need it: its call site sits outside the block and is compiled on every arch and every build.
#[cfg(not(all(target_arch = "aarch64", feature = "orindefer")))]
#[allow(dead_code)]
#[inline(always)]
fn defer_note_seen() {}

/// ORIN-DEFER — absent-knob arm. See the sibling above.
#[cfg(not(all(target_arch = "aarch64", feature = "orindefer")))]
#[allow(dead_code)]
#[inline(always)]
fn defer_note_split() {}

/// ORIN-DEFER — absent-knob arm. See the sibling above.
#[cfg(not(all(target_arch = "aarch64", feature = "orindefer")))]
#[allow(dead_code)]
#[inline(always)]
fn defer_note_empty() {}

/// ORIN-DEFER — absent-knob arm. See the sibling above. No `allow` here: this one's call site is
/// outside the cfg'd block, so it is used on every arch and every build.
#[cfg(not(all(target_arch = "aarch64", feature = "orindefer")))]
#[inline(always)]
fn defer_note_classic() {}

/// ORIN-DEFER — absent-knob arm. See the sibling above.
#[cfg(not(all(target_arch = "aarch64", feature = "orindefer")))]
#[allow(dead_code)]
#[inline(always)]
fn defer_note_tear() {}

/// CONSOLEQUIET — **the aarch64 half of x86's QUIET-PANEL rule, for a console that is a WINDOW.**
///
/// ### The defect (Orin, render6 boot 1, `docs/dev/evidence/orin15/render6-SCREEN0-small.png`)
///
/// The cascaded desktop's first and largest window — `console`, 1305x780 at (307,158),
/// `[wc-x] console-window win=1 … cols=185 rows=46` — is a scrolling kernel log for the life of the
/// boot: `[render] census …`, `[serialrx] rx=…`, `[tcu] rx-mbox …`, `[pulse5] live …`,
/// `[wc-h] rollup …`, one line per second per instrument. A user boots to a desktop and the biggest
/// thing on it is a debug log.
///
/// ### Why the two gates already in `_print` do not cover it
///
/// The file header states the split plainly: *"QUIET-PANEL policy (x86): … aarch64 keeps the full
/// mirror."* On x86 `_print`'s second gate returns before the console lock unless `bootlog`,
/// `PANIC_MIRROR` or `PANEL_CONSOLE` says otherwise, so the whole serial stream is off the glass by
/// default. aarch64 has no such gate at all.
///
/// DESKHOLD was the first half of the port and it stops one line short. `panel_mirror_held`'s THIRD
/// term is `unrouted = CONSOLE_WIN == wm::WIN_NONE`, and its own doc says why: *"Once the glyph route
/// is installed `draw_fb()` is the window's surface and `_print` writes no panel pixel at all, so
/// there is nothing left for the hold to protect — and holding on would leave the console WINDOW
/// blank for the rest of the boot, which is the one outcome worse than the defect."* On the Orin
/// `desktop_firmware::activate` arms the hold at DESKTOP-CLEAR (`video/desktop_firmware.rs:163`) and
/// then opens the window seventy lines below it (`:237`), so the hold lifts within the same call and
/// the stream that had been kept off the panel is delivered into the window instead. The hold was
/// never wrong; the judgement in its third term has been overruled. A blank console window is now
/// the intended outcome, and it is what an x86 `wc` desktop that never took the Kepler seam shows.
///
/// ### The rule
///
/// **On aarch64, from the moment the console is routed into a window, the full serial stream stops
/// mirroring into the console.** The knob is x86's own — `bootlog`, whose entire purpose is holding
/// the whole log on the glass — not a board twin. THE WIRE IS UNTOUCHED: every dropped line was
/// already written to the UART, the staging ring, `UNAOS.LOG` and the `tste` ring by
/// `arch::aarch64::serial::_print` before it ever called this file, and this gate is charged
/// `suppressed` on the SERWIT-2 tap, so `submitted == absorbed + dropped + suppressed` still holds.
///
/// ### The boundary, stated rather than implied
///
/// It is the ROUTE INSTALL, not boot. Before the window exists, aarch64's panel mirror is unchanged —
/// on this arch fbcon IS the bring-up console, and x86's replacement for the pre-GUI stream
/// (`milestone`, fed by `bootlog::record`) is `#[cfg(target_arch = "x86_64")]` and has never been
/// ported. Matching x86's boundary exactly therefore means porting `milestone` first; until then the
/// closest honest analogue is "quiet from the moment the desktop has a console window", which is the
/// whole of the window the render6 screenshot is about. See `CONSOLEQUIET.md` §6.
///
/// ### The panic override, three independent times
///
/// 1. `panic_screen` clears `CONSOLE_WIN` **first**, before any panic byte is printed (PANIC PATH
///    LAW), so the routed test below is already false on that path;
/// 2. `PANIC_MIRROR` — written on this arch since PANICARM — is tested explicitly;
/// 3. `serial_ring::in_panic_mode()` is tested as well, the signal `defer_route_open`'s aarch64 arm
///    takes for the same reason: the `#[panic_handler]` sets it EARLIER than `panic_screen`, and it
///    is true as well for a panic that never reaches `panic_screen` at all.
///
/// Each of the three alone is sufficient. Orin 10's PANICMIRROR fix stands untouched.
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware", not(feature = "bootlog")))]
static CONQUIET_DROPPED: AtomicU64 = AtomicU64::new(0);

/// CONSOLEQUIET — one-shot latch for the `mirror=off` switch line.
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware", not(feature = "bootlog")))]
static CONQUIET_ANNOUNCED: AtomicBool = AtomicBool::new(false);

/// CONSOLEQUIET — one-shot latch for the `dropped=N` census.
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware", not(feature = "bootlog")))]
static CONQUIET_CENSUS_DONE: AtomicBool = AtomicBool::new(false);

/// CONSOLEQUIET — let the switch line ITSELF through, so the window is not a mystery blank box.
///
/// The announcement is emitted with `serial_println!`, which re-enters `_print` synchronously on this
/// core; this flag makes `conquiet_held` decline for exactly that nested line, so one line — the one
/// that says why the console went quiet — lands on the glass and every line after it is dropped.
/// A concurrent line on another core may slip through in the same instant. That is harmless by
/// construction: it is bounded by the width of one `serial_println!` and every subsequent line on
/// every core is still dropped.
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware", not(feature = "bootlog")))]
static CONQUIET_PASS: AtomicBool = AtomicBool::new(false);

/// CONSOLEQUIET — drops seen before the census speaks. Not 1: the switch line already reports the
/// switch, and a census at 1 would report nothing the switch line did not. 256 is past the point
/// where a desk boot is unambiguously printing steadily, so a reading of it is a statement about a
/// running desktop rather than about the handful of lines around the route install.
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware", not(feature = "bootlog")))]
const CONQUIET_CENSUS_AT: u64 = 256;

/// CONSOLEQUIET — the armed arm. See the block above for the rule and the three panic overrides.
///
/// Called from `_print`'s first gate, AFTER `GUI_ACTIVE` and `panel_mirror_held` have both declined
/// (`||` short-circuits), so it is reached exactly once per line the desktop's console would
/// otherwise have swallowed — which makes it the natural place to count them. No lock is taken and
/// nothing is allocated: three relaxed loads on the common path.
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware", not(feature = "bootlog")))]
fn conquiet_held() -> bool {
    if CONQUIET_PASS.load(Ordering::Relaxed) {
        return false;
    }
    // Guards 2 and 3 of the panic override (guard 1 is `panic_screen`'s `CONSOLE_WIN` clear, which
    // the routed test below reads). Any one of the three alone restores the mirror.
    if PANIC_MIRROR.load(Ordering::Relaxed) || crate::serial_ring::in_panic_mode() {
        return false;
    }
    let win = CONSOLE_WIN.load(Ordering::Relaxed);
    if win == wm::WIN_NONE {
        // Not routed: the panel is still the console, and this gate has nothing to say about it.
        return false;
    }
    let n = CONQUIET_DROPPED.fetch_add(1, Ordering::Relaxed) + 1;
    if !CONQUIET_ANNOUNCED.swap(true, Ordering::Relaxed) {
        CONQUIET_PASS.store(true, Ordering::Relaxed);
        serial_println!(
            "[conquiet] mirror=off since=console-window-route win={} lines_dropped={} knob=bootlog (the full serial stream stops mirroring into the console from the route install onwards — aarch64's half of x86's QUIET-PANEL rule; the WIRE is untouched and carries every one of these lines, UNAOS_BOOTLOG=1 puts them back on the glass, and a panic overrides this three independent ways)",
            win,
            n
        );
        CONQUIET_PASS.store(false, Ordering::Relaxed);
    } else if n >= CONQUIET_CENSUS_AT && !CONQUIET_CENSUS_DONE.swap(true, Ordering::Relaxed) {
        serial_println!(
            "[conquiet] census dropped={} win={} -> QUIET (lines the desktop's console window would have scrolled and did not; every one of them is on this wire above)",
            n,
            win
        );
    }
    true
}

/// CONSOLEQUIET — the absent arm: x86, `bootlog`, and every aarch64 build without `desktop_firmware`.
/// `|| false` folds away, so `_print`'s gate is the two terms it has always been on those images.
///
/// ⚠ THE PI IS IN BOTH SETS, and the split is the knob, not the board. `kernel8()`'s curated
/// `K8_FEATS` starts `baremetal,skip_xhci` and adds `desktop_firmware` at exactly one place —
/// `arroyo:5990`, under `UNAOS_PIDESK=1`. So the DEFAULT `kernel8.img` takes the absent arm and is
/// byte-identical, and a `UNAOS_PIDESK=1` Pi image takes the ARMED arm and its console mirror
/// changes BY DESIGN: the Pi desktop routes the console into a window through the same
/// `panel_console_window_open` seam, so it has the same defect and takes the same cure. ONE OS —
/// this is a rule about a routed console, not about a board.
///
/// ⚠ WHY THE `target_arch` TERM STAYS, when PARFB argued the arch term in `panel_mirror_held` was
/// incidental. There it was: nothing on x86 called `panel_mirror_hold`, so widening changed no x86
/// boot. Here it is NOT. `_print`'s x86 QUIET-PANEL gate two statements below already returns for
/// the default build, so a widened term would be reached only on the paths that gate lets THROUGH —
/// `PANEL_CONSOLE` (the Kepler-takeover lane) and `PANIC_MIRROR` — and on the first of those it
/// would be a live behaviour change in a lane this seat does not own. Widening it is rmbp's call to
/// make, on rmbp's evidence; this patch leaves x86 byte-identical and says so.
#[cfg(not(all(target_arch = "aarch64", feature = "desktop_firmware", not(feature = "bootlog"))))]
#[inline(always)]
fn conquiet_held() -> bool {
    false
}

// =================================================================================================
// WINID (SO1(b)) — the console route's id, readable.
// =================================================================================================

/// WINID — **the window the console is routed at, or [`wm::WIN_NONE`].**
///
/// [`console_is_routed`] answers the same cell as a `bool`; this answers WHICH window, which is what
/// `wm::close`'s WINID witness needs to say `route=dropped|kept|none` — the on-the-wire answer to
/// SO1's second question (why the console's close read `route-dropped=true` while the desktop
/// furniture row's read `false`: the predicate is "was this id the ROUTED CONSOLE", and only one row
/// on the panel can be).
///
/// Read-only and lock-free by construction, for [`CONSOLE_WIN`]'s own stated reason: the cell is kept
/// outside the `FBCON` mutex so a damage declaration can read it with the console lock released.
///
/// LINE-NEUTRAL: tail append.
#[cfg(any(
    all(target_arch = "x86_64", feature = "wc"),
    all(target_arch = "aarch64", feature = "desktop_firmware")
))]
pub fn console_win() -> wm::WinId {
    CONSOLE_WIN.load(Ordering::Relaxed)
}

// ================================================================================================
// CASCADEFIT — the boot cascade may not open one window over another window's TITLE BAR.
// (TAIL-APPENDED: nothing above this line moved, so knob-off panic `Location` line numbers are
// untouched — PARITY.md §5.3. The four edits above are N->N for the same reason: two same-line
// folds, and two hunks that replace N lines with N lines. This file grows only at its end.)
// ================================================================================================
//
// THE DEFECT (render8, 1920x1200 bench panel, measured by executor SO11FIX in SCREEN3.PNG): the
// console window's outer box was `1305x780 at (307,195)`, so it ended at row 974; the pulse window's
// was `1290x212 at (10,914)`. They overlap on x 307..1299 and y 914..974 — 61 rows, of which the
// first 34 are the pulse window's ENTIRE title band. Its close disc and its drag handle were
// unreachable whenever the console was above it in z, which on a boot cascade is always, and no
// operator gesture could recover them. Neither window's chrome was wrong; the PLACEMENT was.
//
// THE RULE, one OS: **a window the desktop opens at boot ends above the next boot window's title
// band, with the desktop's own gutter between them.** It is enforced on the CONSOLE and not on the
// pulse, for a reason that is arithmetic rather than taste: with the dock reserving the last
// `dock_reserve_h()` rows, the free band under the console at 1200 rows is 161 px and the pulse's
// box is 212, so there is nowhere below the console for the pulse to go. The console is also the
// window with slack — `win_content_extent` already sizes it to 7/8 of its work area and then shrinks
// it to a staging budget, so a shorter work area is a size it was always prepared to be handed.
//
// WHAT ACTUALLY MOVES, MEASURED rather than predicted — `UNAOS_PIDESK=1 ./arroyo kernel8-test` on
// this arc's tree against the same command on `c5048fe6`, both panels, console box then pulse box:
//   1920x1200 (`UNAOS_FBW`/`UNAOS_FBH`): `1305x780 at (307,158)` -> `1305x780 at (307,66)`, pulse
//     unmoved at `(10,922)`; 16 overlapping rows -> 0. The 184-row keep-out still leaves room for a
//     780-tall box, so the CAP does not bind: same surface, same width, same `x`, only the centring.
//   640x480 (QEMU raspi4b, no override): `570x396 at (35,4)` -> `570x220 at (35,0)`, pulse unmoved at
//     `(10,230)`; 164 overlapping rows — the pulse box was ENTIRELY under the console — -> 0. Here
//     the cap DOES bind: eleven text rows go, and the width and `x` are again exactly what they were.
//
// x86 IS UNAFFECTED, by construction rather than by a `cfg`: `boot_keepout_top` is `None` unless
// `pulsewin::ever_armed()`, whose only non-dock caller is `desktop_firmware::activate` — the
// Pi/Orin seam. An x86 `desktop_uefi` desktop never arms a pulse window, so `console_work_bottom`
// returns `ph - chrome_h(ph)` and every number above is the number that was there before. The rule
// is still ONE rule: it is evaluated on both arches and is vacuously satisfied where there is no
// second boot window, which the witness states as `pulse=none`.

/// CASCADEFIT — **the last panel row + 1 the console window's work area may use.**
///
/// `ph - chrome_h(ph)` — the work area's bottom as it has always been — unless a boot window below
/// the console publishes a keep-out, in which case that keep-out wins. Panel-relative in every term,
/// so QEMU raspi4b's 640x480 and any `UNAOS_FBW`/`UNAOS_FBH` override are governed by the same
/// expression as the bench's 1920x1200.
///
/// **The floor, and why it relaxes rather than clamps to nothing.** A keep-out that would leave the
/// console less than half of its work area is refused: on such a panel the pulse window is the
/// intruder, not the console, and a two-row console is a worse desktop than an overlapping one.
/// Refusing is announced on the wire with the numbers that produced it, so an OVERLAP verdict from
/// the witness below always has a line above it saying why. The subtraction can never go negative —
/// every term is `saturating_sub` and `keep >= bottom` returns early — so there is no arm in which
/// this hands back a bottom above the top of the work area.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn console_work_bottom(pw: usize, ph: usize) -> usize {
    let wtop = crate::ui_status::top_chrome_h(pw, ph);
    let bottom = ph.saturating_sub(crate::ui_status::chrome_h(ph));
    let keep = match super::pulsewin::boot_keepout_top(pw, ph) {
        Some(k) => k,
        None => return bottom,
    };
    if keep >= bottom {
        return bottom;
    }
    if keep.saturating_sub(wtop) * 2 < bottom.saturating_sub(wtop) {
        crate::bootlog_println!(
            "[deskcascade] fit RELAXED panel={}x{} work={}..{} keepout={} -> the boot window below would leave the console less than half its work area; the console keeps the whole area and the boxes may overlap (clamped, never negative — the pulse window is the intruder on a panel this short)",
            pw, ph, wtop, bottom, keep
        );
        return bottom;
    }
    keep
}

/// CASCADEFIT — rows on which two outer boxes overlap, `0` when their x spans do not meet.
///
/// Both boxes are `(x, y, w, h)` with half-open spans, which is how `wm` states them, so two boxes
/// that touch edge to edge overlap on zero rows. The x test comes first because it is what makes the
/// number mean *"is a title bar covered"* rather than *"do these share a scanline"*: two windows in
/// different columns of the same band are not in each other's way.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn box_overlap_rows(a: (usize, usize, usize, usize), b: (usize, usize, usize, usize)) -> usize {
    let (ax, ay, aw, ah) = a;
    let (bx, by, bw, bh) = b;
    if ax.max(bx) >= (ax + aw).min(bx + bw) {
        return 0;
    }
    (ay + ah).min(by + bh).saturating_sub(ay.max(by))
}

/// CASCADEFIT — **the fit, measured and stated, at cascade time.**
///
/// `[deskcascade] fit console=WxH+X+Y pulse=WxH+X+Y overlap_rows=N -> FIT|OVERLAP`, one line, from
/// the box the console row was actually created with and the box the pulse window will be created
/// with. The rule this arc adds is `overlap_rows=0`, so the line is the gate predicate rather than a
/// description of one — a capture that says `OVERLAP` says the placement regressed, and says by how
/// many rows and against which box, which is the reading the render8 still cost a PNG decoder to get.
///
/// `pulse=none` is the honest reading on every desktop that opens no second boot window (x86's, and
/// any panel that cannot seat the pulse); it is `FIT` because the rule is satisfied, not skipped.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
fn cascadefit_witness(pw: usize, ph: usize, ox: usize, oy: usize, ow: usize, oh: usize) {
    match super::pulsewin::boot_box(pw, ph) {
        Some((px, py, pbw, pbh)) => {
            let n = box_overlap_rows((ox, oy, ow, oh), (px, py, pbw, pbh));
            crate::bootlog_println!(
                "[deskcascade] fit console={}x{}+{}+{} pulse={}x{}+{}+{} overlap_rows={} -> {}",
                ow, oh, ox, oy, pbw, pbh, px, py, n,
                if n == 0 { "FIT" } else { "OVERLAP" }
            );
        }
        None => crate::bootlog_println!(
            "[deskcascade] fit console={}x{}+{}+{} pulse=none overlap_rows=0 -> FIT (no second boot window claims a keep-out on this desktop: `pulsewin::boot_box` is None — unarmed, or the panel cannot seat it)",
            ow, oh, ox, oy
        ),
    }
}
// =================================================================================================
// CONSOLETEXT — a re-minted console repaints its retained text.
// =================================================================================================
//
// THE DEFECT, from the glass (render8, `docs/dev/evidence/orin16/PIXELS-render8.md` A26). The
// console window carried monospaced grey-on-black text at 15:43Z (SCREEN0-2: 5379 of 73204 pixels
// in its content rect were non-black) and was EXACTLY black at 15:52Z (SCREEN3: 0 of 387354) —
// after it had been closed with its own disc and re-minted. A re-minted console came back EMPTY.
//
// WHY, in three facts that are each individually correct and jointly the bug:
//
//  1. **There was no text buffer anywhere.** This console is a wrap-around GLYPH terminal that
//     "never scrolls, never reads the surface back" (the file header): `plan_byte` turns a byte
//     into `Op::Glyph`/`Op::Fill` and `paint_ops` pokes pixels. Nothing between the byte and the
//     pixel remembered the character. The one place the prose points at — "the text is on serial
//     and in `TERM_RING` regardless" (`panel_console_window_closed`) — is a bounded *transport*
//     that is DRAINED by its consumer (`termring.rs`, `LineRing::drain`), not a retained screenful,
//     and it is the terminal-output channel of the Console APP, not this mirror.
//
//  2. **`wm::close` does not free the surface** (`video/wm.rs:2219-2226` frees the table ROW only:
//     `*r = Window::empty()`), and `panel_console_window_closed` deliberately leaves `win_fb` /
//     `win_store` installed. So the pixels the operator was looking at survive the close, in cached
//     kernel RAM, and console text keeps landing in them while the window is gone.
//
//  3. **The re-mint throws them away.** `panel_console_window_open` allocates a FRESH `store`,
//     `surf_fb.fill_screen(BG_DEFAULT)`s it, moves it into `c.win_store` — dropping the old Vec
//     with every glyph in it — and homes the cursor to `(0, 0)`. Exactly black, every time.
//
// THE CURE — a cell store, not a pixel copy. The retained surface of fact (2) was the obvious
// source and is the wrong one: it is only retained by the close path's choice, `panic_screen`
// `mem::forget`s it, and it cannot survive a geometry change (a re-mint under a different panel
// mode, or after `orin_face_arm` changes the cell). So the console gets what it never had: a
// `cols x rows` byte grid, one glyph per cell, written by `plan_byte` — the SINGLE choke point
// every console byte passes through, on both the classic (`write_byte`) and split (`PanelSink`)
// paths and from every caller (`print_masked`, `milestone`, `Sink`). Blanking follows the paint
// exactly: `plan_newline` clears the cell rows it fills, `clear()` clears the grid it clears.
//
// ARCH-NEUTRAL. Every new item carries the SAME predicate `win_store`/`win_fb` are declared under —
// `any(all(x86_64, wc), all(aarch64, desktop_firmware))` — which is the console WINDOW's own
// predicate on both arches, not an arch gate: x86's `wc` desktop has the same window, the same
// re-mint and the same defect. Off that predicate `cell_put`/`cell_blank_row`/`cell_clear` are
// `#[inline(always)]` empty twins (the `shadowed()` idiom at ITEM 2), so a build with no console
// window — the default `kernel8.img` among them — gets zero bytes and zero behaviour change.
//
// FIRST MINT vs RE-MINT, and why the code needs no latch to tell them apart. The cell store is
// allocated BESIDE the window surface, in `panel_console_window_open`, so before the first mint it
// is `None` and records nothing: the first mint finds nothing retained, repaints nothing, and comes
// up exactly as black as it always did. That is deliberate and not an omission — at first mint the
// only thing a panel-grid store could hold is the pre-desktop BOOT LOG, and Peter's render6 ruling
// (see CONSOLEQUIET) is precisely that the desktop's largest window must not come up holding the
// boot-log stream. The witness fires on every mint either way and says which it was.
//
// LINE-NEUTRAL — tail append. Everything genuinely new is HERE, below every panic `Location` in the
// file; the eight touch points above are same-line folds. See the CONSWIN-PI note for the rule.

/// CONSOLETEXT — the console window's glyph cell store: `cell_rows x cell_cols` bytes, one per grid
/// cell, `0` = blank. Allocated in [`panel_console_window_open`] at the window's own grid size,
/// retained across a close exactly as `win_store` is, and `mem::forget`-dropped by [`panic_screen`]
/// for `win_store`'s stated reason (the allocator's lock may be held by whatever is panicking).
#[cfg(any(
    all(target_arch = "x86_64", feature = "wc"),
    all(target_arch = "aarch64", feature = "desktop_firmware")
))]
impl FbCon {
    /// Record one printable byte at `(row, col)`. Bounds-checked against the store's OWN dimensions
    /// rather than `self.cols`/`self.rows`: the two coincide while routed, and a print that lands
    /// between a panel-grid re-derive and the next mint must not index past the allocation.
    fn cell_put(&mut self, row: usize, col: usize, ch: u8) {
        if row >= self.cell_rows || col >= self.cell_cols {
            return;
        }
        let i = row * self.cell_cols + col;
        if let Some(k) = self.win_cells.as_mut() {
            if i < k.len() {
                k[i] = ch;
            }
        }
    }

    /// Blank one cell row — the mirror of `plan_newline`'s `Op::Fill` band, so the moving blank
    /// marker line the wrap-around terminal keeps below the cursor is blank in the store too.
    fn cell_blank_row(&mut self, row: usize) {
        if row >= self.cell_rows || self.cell_cols == 0 {
            return;
        }
        let (a, b) = (row * self.cell_cols, (row + 1) * self.cell_cols);
        if let Some(k) = self.win_cells.as_mut() {
            if b <= k.len() {
                for c in &mut k[a..b] {
                    *c = 0;
                }
            }
        }
    }

    /// Blank the whole grid — `clear()`'s mirror.
    fn cell_clear(&mut self) {
        if let Some(k) = self.win_cells.as_mut() {
            for c in k.iter_mut() {
                *c = 0;
            }
        }
    }
}

#[cfg(not(any(
    all(target_arch = "x86_64", feature = "wc"),
    all(target_arch = "aarch64", feature = "desktop_firmware")
)))]
impl FbCon {
    /// The absent-field arm. See the sibling above and the `shadowed()` idiom at ITEM 2.
    #[inline(always)]
    fn cell_put(&mut self, _row: usize, _col: usize, _ch: u8) {}
    #[inline(always)]
    fn cell_blank_row(&mut self, _row: usize) {}
    #[inline(always)]
    fn cell_clear(&mut self) {}
}

/// CONSOLETEXT — what a mint took from the previous route, and what it owes the install block.
#[cfg(any(
    all(target_arch = "x86_64", feature = "wc"),
    all(target_arch = "aarch64", feature = "desktop_firmware")
))]
struct Remint {
    /// Cell rows that carried at least one non-blank glyph and were repainted into the new surface.
    repainted_rows: usize,
    /// The cell store to install: the retained one when the grid is unchanged (so its contents
    /// survive a SECOND close/re-mint untouched), a fresh one seeded from the retained overlap when
    /// the grid moved, `None` when the allocation was declined.
    store: Option<Vec<u8>>,
    /// Cursor for the new route: the retained one, clamped to the new grid, when something was
    /// repainted; `(0, 0)` — the pre-CONSOLETEXT behaviour verbatim — when nothing was.
    col: usize,
    row: usize,
    /// The retained store's grid, for the witness. `(0, 0)` when there was none.
    was: (usize, usize),
    /// Was there a retained store at all? Distinguishes `from=cells` (a re-mint whose previous
    /// screenful happened to be blank) from `from=none` (a first mint, or a contended take).
    had: bool,
}

/// CONSOLETEXT — **take the retained cell store, repaint its screenful into the fresh surface, and
/// hand the install block the store and cursor to adopt.**
///
/// Called from [`panel_console_window_open`] AFTER `wm::create_at` has succeeded, so a mint that
/// declines for geometry or a full window table never consumes the retained text; the one remaining
/// failure below it (`install-contended`) does, and drops the retention with the window it refused.
///
/// ### Locking — the two halves, split for the reason PANEL-DEFER exists
///
/// The take is MASKED and LOCKED and moves a `Vec` and eight `Copy` fields: no allocation, no pixel.
/// The repaint — up to a whole screenful of `draw_glyph`, which is the same order of work as the
/// hundreds of printed lines that produced it — runs UNMASKED and UNLOCKED against `surf`, a surface
/// no other writer can reach yet: it is `create_at`'s row source but the console is not routed at it
/// (`CONSOLE_WIN` is still `wm::WIN_NONE`, stored by the caller only after the install block) and no
/// present has been asked for. The allocation, when the grid moved, is outside the mask for the same
/// reason the caller allocates `store` there.
#[cfg(any(
    all(target_arch = "x86_64", feature = "wc"),
    all(target_arch = "aarch64", feature = "desktop_firmware")
))]
fn cells_remint(
    surf: &FrameBuffer,
    gcols: usize,
    grows: usize,
    cell_w: usize,
    cell_h: usize,
) -> Remint {
    let none = Remint { repainted_rows: 0, store: None, col: 0, row: 0, was: (0, 0), had: false };
    let mut taken = None;
    crate::arch::without_interrupts(|| {
        if let Some(mut c) = FBCON.try_lock() {
            let k = c.win_cells.take();
            taken = Some((k, c.cell_cols, c.cell_rows, c.col, c.row, c.fg, c.bg, c.scale, c.aa));
            c.cell_cols = 0;
            c.cell_rows = 0;
        }
    });
    let Some((old, ocols, orows, ocol, orow, fg, bg, scale, aa)) = taken else {
        // The console lock was contended. Nothing is lost that was not already unreachable: the
        // caller's install block takes the same lock two statements later and declines outright.
        return none;
    };
    let (rc, rr) = (ocols.min(gcols), orows.min(grows));
    let mut repainted_rows = 0usize;
    if let Some(k) = old.as_ref() {
        if ocols != 0 && cell_w != 0 && cell_h != 0 {
            for r in 0..rr {
                let mut any = false;
                for c in 0..rc {
                    let i = r * ocols + c;
                    let b = if i < k.len() { k[i] } else { 0 };
                    if b == 0 {
                        continue;
                    }
                    draw_glyph(surf, b, c * cell_w, r * cell_h, fg, bg, scale, aa);
                    any = true;
                }
                if any {
                    repainted_rows += 1;
                }
            }
        }
    }
    let had = old.is_some();
    let want = gcols.saturating_mul(grows);
    let store = match old {
        Some(k) if ocols == gcols && orows == grows && k.len() == want => Some(k),
        other => {
            let mut n: Vec<u8> = Vec::new();
            if want != 0 && n.try_reserve_exact(want).is_ok() {
                n.resize(want, 0);
                if let Some(k) = other.as_ref() {
                    for r in 0..rr {
                        for c in 0..rc {
                            let i = r * ocols + c;
                            if i < k.len() {
                                n[r * gcols + c] = k[i];
                            }
                        }
                    }
                }
                Some(n)
            } else {
                None
            }
        }
    };
    let (col, row) = if repainted_rows > 0 {
        (ocol.min(gcols.saturating_sub(1)), orow.min(grows.saturating_sub(1)))
    } else {
        (0, 0)
    };
    Remint { repainted_rows, store, col, row, was: (ocols, orows), had }
}

/// SPLASHRETIRE (B137) — is the PANEL CONSOLE live? The one bit `splash.rs` needs in order to know
/// that its glass is gone, exposed as a reader because the static itself is private and must stay
/// that way (it has exactly one writer, `panel_console_resume`, and that is the property the seam's
/// ordering law at `panel_console_resume`'s doc depends on).
///
/// WHAT IT MEANS, stated so it is not mistaken for "is there a GUI". True from the instant
/// `panel_console_resume` finished step (3) — `c.full_fb().fill_screen(BG_DEFAULT)` over the WHOLE
/// panel — and set the flag in step (4). So `true` is precisely "something other than the splash has
/// cleared the panel and is drawing on it", which is the question `splash::advance` has to ask
/// before it lays another frame. On the rMBP that clear is the Kepler takeover's, and under `wc` the
/// Kepler takeover IS the compositor's ignition, so the same bit marks the compositor seam.
///
/// `wc`-gated, and that is a BYTE-IDENTITY constraint rather than a claim about where the defect
/// lives: `default = []`, so a knob-off build must not contain this function at all or
/// `./arroyo knoboff bt` would convict a change that has nothing to do with Bluetooth. The same
/// reasoning gates its only caller. A non-`wc` x86 boot has the same overpaint and is B137's queue
/// row, not its fix.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub fn panel_console_live() -> bool {
    PANEL_CONSOLE.load(Ordering::Relaxed)
}

/// KERNELFONT2 (rmbp-ledger B363) M4 — **the faces just loaded (or were restyled): repaint the routed console's
/// screenful from its cell store**, so the boot log printed in the bitmap atlas before the volume was up turns into
/// DejaVu Sans Mono once, instead of only as it scrolls away. One CELL ROW per masked `FBCON` hold (the row back to
/// the ground, then its glyphs from the engine's warm cache — the same order of work as printing one line), so a
/// print on another core or from an interrupt is serialised against every row and never sees a half-repainted one;
/// interrupts are re-enabled between rows. The whole box is presented once, lock released and unmasked
/// (`route_present`'s contract). Returns the rows repainted: 0 when the console is not routed into a window, has
/// no store, or the lock stayed contended.
#[cfg(any(
    all(target_arch = "x86_64", feature = "wc"),
    all(target_arch = "aarch64", feature = "desktop_firmware")
))]
pub fn font_repaint() -> usize {
    let mut row = 0usize;
    let mut repainted = 0usize;
    let mut misses = 0u32;
    loop {
        // None = contended; Some(None) = nothing (left) to paint; Some(Some(more)) = this row painted
        let mut step: Option<Option<bool>> = None;
        crate::arch::without_interrupts(|| {
            let Some(mut c) = FBCON.try_lock() else { return };
            if c.win_store.is_none() || c.win_cells.is_none() || row >= c.cell_rows || c.cell_cols == 0 {
                step = Some(None);
                return;
            }
            let (cols, cw, ch, fg, bg, scale, aa) = (c.cell_cols, c.cell_w, c.cell_h, c.fg, c.bg, c.scale, c.aa);
            let y = row * ch;
            let mut line = [0u8; 512];
            let n = cols.min(line.len());
            if let Some(k) = c.win_cells.as_ref() {
                for (i, b) in line[..n].iter_mut().enumerate() {
                    *b = k.get(row * cols + i).copied().unwrap_or(0);
                }
            }
            {
                let surf = c.draw_fb();
                surf.fill_rows(y, y + ch, bg);
                for (i, &b) in line[..n].iter().enumerate() {
                    if b != 0 {
                        draw_glyph(surf, b, i * cw, y, fg, bg, scale, aa);
                    }
                }
            }
            c.mark_rows(y, y + ch);
            step = Some(Some(row + 1 < c.cell_rows));
        });
        match step {
            Some(Some(more)) => {
                repainted += 1;
                misses = 0;
                if !more {
                    break;
                }
                row += 1;
            }
            Some(None) => break,
            None => {
                misses += 1;
                if misses > 64 {
                    break;
                }
                core::hint::spin_loop();
            }
        }
    }
    if repainted > 0 {
        route_present();
    }
    repainted
}

/// UIMETRICS (rmbp-ledger B372; the B363 seat's "yes" to KERNELFONT2.md owed item 3) — **the console REGRIDS on a
/// `font_size` restyle.** `video::text::grid_cell` follows `system.display.font_size` (the 18x40 cell at 2.5 x
/// `font_size / 13`), and the restyle calls this once the engine's lock is released: the routed console window
/// keeps its surface (the window does not move or resize) and re-derives its grid on it — the cell store is
/// carried cell-for-cell into the new grid (columns and rows past the new extent are dropped, the cursor is
/// clamped: `cells_remint`'s rule), the surface is cleared and [`font_repaint`] redraws every row in the new
/// cell. `Some((old cols, old rows, new cols, new rows))` when it regridded; `None` when the console is not
/// routed into its window, the cell did not change, or the lock was contended (the next restyle retries).
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn regrid() -> Option<(usize, usize, usize, usize)> {
    let (gw, gh) = crate::video::text::grid_cell();
    if gw == 0 || gh == 0 {
        return None;
    }
    let mut out = None;
    crate::arch::without_interrupts(|| {
        let Some(mut c) = FBCON.try_lock() else { return };
        if c.win_store.is_none() || c.win_cells.is_none() || (c.cell_w, c.cell_h) == (gw, gh) {
            return;
        }
        let info = c.win_fb.info();
        let (nc, nr) = ((info.width / gw).max(1), (info.height / gh).max(1));
        let (oc, or) = (c.cell_cols, c.cell_rows);
        let mut new: Vec<u8> = Vec::new();
        if new.try_reserve_exact(nc * nr).is_err() {
            return;
        }
        new.resize(nc * nr, 0);
        if let Some(old) = c.win_cells.as_ref() {
            for r in 0..or.min(nr) {
                for col in 0..oc.min(nc) {
                    new[r * nc + col] = old.get(r * oc + col).copied().unwrap_or(0);
                }
            }
        }
        c.win_cells = Some(new);
        c.cell_w = gw;
        c.cell_h = gh;
        c.cols = nc;
        c.rows = nr;
        c.cell_cols = nc;
        c.cell_rows = nr;
        c.col = c.col.min(nc - 1);
        c.row = c.row.min(nr - 1);
        let bg = c.bg;
        c.draw_fb().fill_rows(0, info.height, bg);
        c.mark_rows(0, info.height);
        out = Some((oc, or, nc, nr));
    });
    if out.is_some() {
        font_repaint();
    }
    out
}

// ── LOGINFURN (rmbp-ledger B374, R88) ────────────────────────────────────────────────────────────────────────────
//
// Flight 23: "console is doubly wrong because it is blank". The R86 bare activation `detach`es fbcon (the compositor
// alone owns the glass under the setter), and nothing re-armed `_print` when the console window was minted after the
// login — every line returned at the first gate, so the routed console took no glyph at all. A BARE detach holds
// fbcon off the PANEL only: once the console is routed into a window, its glyphs land in the window's surface, which
// is the compositor's to present. Every other detach (the Pi / tegra handoffs, the bench lanes) is unchanged.

/// The activation's detach was the R86 bare one.
static BARE_DETACHED: AtomicBool = AtomicBool::new(false);

/// `desktop_uefi`'s bare activation: [`detach`], remembering that a later console window takes glyphs again.
pub fn detach_bare() {
    BARE_DETACHED.store(true, Ordering::Relaxed);
    detach();
}

/// `_print`'s first gate: the GUI holds fbcon off — except a bare-detached console that is routed into a window.
fn gui_held() -> bool {
    // A machine that is stopping prints to serial only: drawing a line here takes more stack than an emergency stack has,
    // and the stop screen would wipe it.
    if super::stopscreen::up() || crate::serial_ring::in_panic_mode() {
        return true;
    }
    if !GUI_ACTIVE.load(Ordering::Relaxed) {
        return false;
    }
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    if BARE_DETACHED.load(Ordering::Relaxed) && CONSOLE_WIN.load(Ordering::Relaxed) != wm::WIN_NONE {
        return false;
    }
    true
}

/// LOGINFURN: does a line printed now reach the console (the first two gates of `_print`)?
pub fn console_takes_glyphs() -> bool {
    !gui_held() && !panel_mirror_held()
}

/// LOGINFURN: are the console window's presents suspended (a modal is up)? The prefill restores what it found.
#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
pub fn console_present_suspended() -> bool {
    CONSOLE_PRESENT_SUSPENDED.load(Ordering::Relaxed)
}

/// KFONTPPI (B382): the full-screen panel console's cell after `video::dpi::relatch_edid` moved the scale (the
/// panel's EDID arrived over AUX after `arm_grid` latched with none). The glyphs draw at `grid_cell()`, so the
/// grid they are placed on follows it here: cell, cols and rows re-taken, the cursor clamped, the panel cleared
/// unless the splash holds it. The windowed console is `regrid`'s. `None` when there was nothing to move or
/// FBCON was contended. Returns `(old cols, old rows, new cols, new rows)`. x86 compositing builds only (the AUX
/// lane is x86's; `win_store` exists only there and on the Pi's desktop).
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub fn regrid_panel() -> Option<(usize, usize, usize, usize)> {
    let (gw, gh) = crate::video::text::grid_cell();
    if gw == 0 || gh == 0 {
        return None;
    }
    let mut out = None;
    crate::arch::without_interrupts(|| {
        let Some(mut c) = FBCON.try_lock() else { return };
        if c.win_store.is_some() || !c.aa || (c.cell_w, c.cell_h) == (gw, gh) {
            return;
        }
        let info = c.fb.info();
        let (nc, nr) = ((info.width / gw).max(1), (info.height / gh).max(1));
        let (oc, or) = (c.cols, c.rows);
        c.cell_w = gw;
        c.cell_h = gh;
        c.cols = nc;
        c.rows = nr;
        c.col = c.col.min(nc - 1);
        c.row = c.row.min(nr - 1);
        if !PANEL_MIRROR_HOLD.load(Ordering::Relaxed) {
            let bg = c.bg;
            c.full_fb().fill_screen(bg);
            c.full_fb().flush_all();
            c.col = 0;
            c.row = 0;
        }
        out = Some((oc, or, nc, nr));
    });
    out
}

// ══ PREEMPTOFFARMWMTABLEROUTE (zenbook-ledger Z97; BP-cores-23, the seat's MEASURE line) — no present from IRQ context ══
// The aarch64 timer ISR prints (`load_witness_tick`, `on_tick`), and a routed print presents into the console window
// through `wm::present_rows_outcome_owned` -> `table()`: from IRQ context that would spin on a TABLE holder it interrupted
// on its own core once TABLE is preempt-off (Z92 kept the desktops masked for exactly this). The ONE rule: in IRQ context
// `route_present_banded` returns after its OWE-FIRST block, so the rows stay in `PEND` — LIVECON's deferral write, reached
// unarmed — and the next ordinary print's take, `console_service` / `console_live_service` or `console_flush` carries
// them. The panic road is exempt (`PANIC_MIRROR`, the belt; `panic_screen` clears `CONSOLE_WIN` first, the braces).

/// PREEMPTOFFARMWMTABLEROUTE (Z97): presents held from IRQ context this boot (evidence; never reset).
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware"))]
pub static IRQ_HELD: AtomicU64 = AtomicU64::new(0);

/// PREEMPTOFFARMWMTABLEROUTE (Z97): hold this present? IRQ context (`exceptions::in_irq`: the core's mark AND PSTATE.I),
/// never on the panic path.
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware"))]
#[inline]
fn irq_present_hold() -> bool {
    let hold = crate::arch::exceptions::in_irq() && !PANIC_MIRROR.load(Ordering::Relaxed);
    if hold {
        IRQ_HELD.fetch_add(1, Ordering::Relaxed);
    }
    hold
}
/// PREEMPTOFFARMWMTABLEROUTE (Z97): x86 keeps TABLE masked (no ISR can interrupt a holder) — never held.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
#[inline(always)]
fn irq_present_hold() -> bool {
    false
}

// ══ PREEMPTOFFARMWMTABLEROUTELEG (zenbook-ledger Z110) — the route's leg door ══
// The aarch64 audit's `route_leg` (sched.rs `preemptoff`) arms this core's IRQ mark masked and calls here: the REAL
// `route_present_banded`, once, with nothing owed (no rows recorded, so a held call leaves `PEND` as it found it). Its one
// read of IRQ context is `irq_present_hold`, whose only trace is `IRQ_HELD`: held = the count moved across this call, and
// the leg's own count is given back. No console window: the route returns before its read, so `None` (`skip(no-fbcon)`).
// Residual: `IRQ_HELD` is global, so an ISR print on ANOTHER core inside the window reads as held (the one lane that runs
// the leg, `kernel8-test --desk`, delivers no live timer).

/// PREEMPTOFFARMWMTABLEROUTELEG (Z110): did the route HOLD this call? `None` = no console window.
#[cfg(all(target_arch = "aarch64", feature = "desktop_firmware", feature = "witness"))]
pub(crate) fn route_leg_probe() -> Option<bool> {
    if CONSOLE_WIN.load(Ordering::Relaxed) == wm::WIN_NONE {
        return None;
    }
    let h0 = IRQ_HELD.load(Ordering::Relaxed);
    route_present_banded(Owed::Nothing, true);
    let held = IRQ_HELD.load(Ordering::Relaxed) != h0;
    if held {
        IRQ_HELD.fetch_sub(1, Ordering::Relaxed);
    }
    Some(held)
}

// ══ GLASSTASK (LEDGER SR10335) — a print queues its text; one task draws it ═════════════════════════════════════════════
//
// A line printed by any task used to be drawn on that task's own stack: glyphs, and with the console in a window a whole
// composite, 21280 B of direct calls on the aarch64 desktop build against 16 KiB stacks. Now `_print` copies the text into
// a fixed ring and returns: no allocation, no sleep, no wake (a print may come from inside the scheduler), interrupts
// masked for the copy only. `glass` looks at the ring every 16 ms (each pass where no timer tick arrives) and draws.
//
// Who still draws in place: the boot context until `glass` runs. A TASK never does, from `glass_arm` on, even before
// `glass` has run: its text waits in the ring. A stop draws no console text at all, waiting or new: its glass is the stop
// screen, which needs neither this ring nor `glass`, and the text is on serial ([`gui_held`]).
//
// A full ring drops the whole line and counts it: the tap's `dropped=` on the wire and one "[fbcon] N line(s) missed the
// panel" on the glass when the drawing catches up. The wire itself never depends on any of this.

const GLASS_RING: usize = 64 * 1024;
/// Tries for the ring's lock, whose holder copies one line at most.
const GLASS_SPINS: u32 = 1 << 14;
/// Bytes drawn between two looks at the ring: at most [`CHUNK`], so that a contended console refuses all of them or none.
const GLASS_STEP: usize = 16;
/// How long `glass` draws before it looks at the other work it owes: a window pass declined on a small stack is to run within its
/// 16 ms, however fast the prints come.
const GLASS_SLICE_MS: u64 = 8;
/// `glass`'s stack. Measured: docs/dev/evidence/wave36-local/maskedbind/frames.txt.
pub const GLASS_STACK_SIZE: usize = 64 * 1024;

struct GlassRing {
    b: [u8; GLASS_RING],
    /// Bytes ever written and ever taken, both wrapping; their difference is what waits.
    head: usize,
    tail: usize,
    full: bool,
}

impl core::fmt::Write for GlassRing {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        if self.head.wrapping_sub(self.tail) + s.len() > GLASS_RING {
            self.full = true;
            return Err(core::fmt::Error);
        }
        for &b in s.as_bytes() {
            self.b[self.head % GLASS_RING] = b;
            self.head = self.head.wrapping_add(1);
        }
        Ok(())
    }
}

static GLASS: Mutex<GlassRing> = Mutex::new(GlassRing { b: [0; GLASS_RING], head: 0, tail: 0, full: false });
/// Tasks queue from here on.
static GLASS_ARMED: AtomicBool = AtomicBool::new(false);
/// `glass` has run: everybody queues.
static GLASS_LIVE: AtomicBool = AtomicBool::new(false);
/// One drawer at a time: `glass`, or the caller of [`glass_sync`].
static GLASS_DRAWING: AtomicBool = AtomicBool::new(false);

fn glass_panicking() -> bool {
    #[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "desktop_firmware")))]
    if PANIC_MIRROR.load(Ordering::Relaxed) {
        return true;
    }
    crate::serial_ring::in_panic_mode()
}

/// Must this print queue its text? Read before the per-CPU block exists, so [`GLASS_ARMED`] comes first.
fn glass_takes() -> bool {
    GLASS_ARMED.load(Ordering::Acquire)
        && !glass_panicking()
        && (GLASS_LIVE.load(Ordering::Acquire) || crate::arch::sched::current_id().is_some())
}

fn glass_ring<R>(f: impl FnOnce(&mut GlassRing) -> R) -> Option<R> {
    crate::arch::without_interrupts(|| {
        for _ in 0..GLASS_SPINS {
            if let Some(mut r) = GLASS.try_lock() {
                return Some(f(&mut r));
            }
            core::hint::spin_loop();
        }
        None
    })
}

/// The whole line, or nothing and `false`.
fn glass_put(args: core::fmt::Arguments) -> bool {
    glass_ring(|r| {
        let start = r.head;
        let _ = core::fmt::Write::write_fmt(r, args);
        if core::mem::take(&mut r.full) {
            r.head = start;
            return false;
        }
        true
    })
    .unwrap_or(false)
}

/// Up to [`GLASS_STEP`] waiting bytes, still in the ring, and where they start.
fn glass_peek(out: &mut [u8; GLASS_STEP]) -> (usize, usize) {
    glass_ring(|r| {
        let n = r.head.wrapping_sub(r.tail).min(GLASS_STEP);
        for (i, o) in out[..n].iter_mut().enumerate() {
            *o = r.b[r.tail.wrapping_add(i) % GLASS_RING];
        }
        (n, r.tail)
    })
    .unwrap_or((0, 0))
}

/// Draw what waits, for [`GLASS_SLICE_MS`] at most. Stops at a panic, a hold of the panel or a contended console: the text stays
/// for the next pass. `true`: the time ran out with text left, so the caller comes back without a nap.
fn glass_draw() -> bool {
    if GLASS_DRAWING.swap(true, Ordering::Acquire) {
        return false;
    }
    let mut buf = [0u8; GLASS_STEP];
    let mut more = false;
    let t0 = crate::arch::ms();
    loop {
        if glass_panicking() {
            break;
        }
        if crate::arch::ms().saturating_sub(t0) >= GLASS_SLICE_MS {
            more = true;
            break;
        }
        if !console_takes_glyphs() {
            glass_forget(); // the GUI has the panel: what was not drawn by now is on the wire only, as every later line
            break;
        }
        let (n, at) = glass_peek(&mut buf);
        if n == 0 {
            break;
        }
        let missed = PANEL_UNANNOUNCED.swap(0, Ordering::Relaxed);
        if missed > 0 && draw_now(Text::Args(format_args!("[fbcon] {} line(s) missed the panel\n", missed))) == Drawn::Busy {
            PANEL_UNANNOUNCED.fetch_add(missed, Ordering::Relaxed);
            break;
        }
        if draw_now(Text::Bytes(&buf[..n])) == Drawn::Busy {
            break;
        }
        glass_ring(|r| {
            if r.tail == at {
                r.tail = at.wrapping_add(n); // else `glass_forget` emptied the ring under us
            }
        });
    }
    GLASS_DRAWING.store(false, Ordering::Release);
    more
}

/// Drop what waits.
fn glass_forget() {
    glass_ring(|r| r.tail = r.head);
}

/// Draw everything that waits before going on, 100 ms at most. For the boot context, at the moments the panel changes hands.
fn glass_sync() {
    if !GLASS_ARMED.load(Ordering::Acquire) || !console_takes_glyphs() {
        return;
    }
    let t0 = crate::arch::ms();
    loop {
        let _ = glass_draw();
        let left = glass_ring(|r| r.head != r.tail).unwrap_or(true) || GLASS_DRAWING.load(Ordering::Acquire);
        if !left || glass_panicking() || crate::arch::ms().saturating_sub(t0) > 100 {
            return;
        }
        core::hint::spin_loop();
    }
}

/// The scheduler is about to run tasks: from here on none of them draws. Call when the per-CPU block is up.
pub fn glass_arm() {
    GLASS_ARMED.store(true, Ordering::Release);
}

/// Start the task that draws. `cpu` must run a dispatch loop.
pub fn glass_start(cpu: usize) {
    glass_arm();
    #[cfg(target_arch = "aarch64")]
    crate::arch::sched::spawn_stack("glass", glass_task, 0, cpu, GLASS_STACK_SIZE);
    #[cfg(target_arch = "x86_64")]
    crate::arch::sched::spawn_stack("glass", glass_task, 0, cpu, crate::arch::sched::PRIO_NORMAL, GLASS_STACK_SIZE);
}

/// Is the `glass` task running?
#[cfg(target_arch = "aarch64")]
pub(super) fn glass_live() -> bool {
    GLASS_LIVE.load(Ordering::Acquire)
}

fn glass_task(_: usize) {
    GLASS_LIVE.store(true, Ordering::Release);
    loop {
        let more = glass_draw();
        console_service(); // the rows a paced present still owes
        #[cfg(target_arch = "aarch64")]
        super::wm::composite_owed();
        if more {
            crate::arch::sched::yield_now();
            continue;
        }
        #[cfg(target_arch = "x86_64")]
        crate::arch::sched::sleep_ms(16);
        #[cfg(target_arch = "aarch64")]
        if crate::arch::timer::is_live() || crate::arch::timer::this_core_has_local_tick() {
            crate::arch::sched::sleep_ticks(4); // 16 ms at 250 Hz
        } else {
            crate::arch::sched::yield_now(); // no tick would wake a sleeper here (QEMU raspi4b)
        }
    }
}

// ══ PANELYIELD (LEDGER SR10304) — A WINDOW ON THE PANEL IS THE COMPOSITOR'S ══
// Until the console has a window of its own (or `detach`), every printing core drew its line straight on the panel: a
// full-width row fill, then the glyphs, over whatever window was standing there, and nothing repaired it until that
// window's next present. So while any window is open the direct painter stands down: the line goes to serial, is charged
// `suppressed`, and the console says how many when it draws again. A routed console is untouched (it draws in its own
// surface), and a panic draws whatever is open.

/// Lines kept off the panel, this boot; and those the panel has not been told about.
static YIELDED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
static YIELD_UNANNOUNCED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// Split-path painters now writing the panel outside the `FBCON` lock.
static PANEL_PAINTERS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// Times [`panel_yield`] stopped waiting with a painter still at work.
static YIELD_GAVE_UP: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

impl FbCon {
    /// Would this line land on the panel with a window open on it? Read under `FBCON`.
    fn window_on_panel(&self) -> bool {
        #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
        if self.win_store.is_some() {
            return false;
        }
        #[cfg(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "desktop_firmware")))]
        if PANIC_MIRROR.load(Ordering::Relaxed) {
            return false;
        }
        super::wm::windows_open() && !crate::serial_ring::in_panic_mode()
    }
}

/// `wm` opened the first window (its count is already up, so no new line starts): wait for a line being drawn now, so
/// that the window's first composite comes after it. Bounded: a painter preempted under a masked caller cannot finish.
/// Never call it under TABLE.
pub fn panel_yield() {
    if gui_held() {
        return; // no console line reaches the panel now; a painter killed mid-line must not cost every create the bound
    }
    for _ in 0..1_000_000 {
        if crate::arch::without_interrupts(|| FBCON.try_lock().is_some()) && PANEL_PAINTERS.load(Ordering::SeqCst) == 0 {
            return;
        }
        core::hint::spin_loop();
    }
    YIELD_GAVE_UP.fetch_add(1, Ordering::Relaxed);
}
