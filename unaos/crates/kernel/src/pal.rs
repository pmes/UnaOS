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

use crate::video::Screen;
use lazy_static::lazy_static;
use crate::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Timer,
    Key(u8),
    /// HID-KEYS: a key-RELEASE edge (payload = the ASCII the matching `Key` press carried).
    /// The HID decoders track each keyboard slot's previous boot report and emit this when a
    /// keycode leaves the pressed set. Consumers that only act on presses ignore it (they match
    /// `Key` and fall through the wildcard); held-state consumers can pair it with `Key`.
    KeyUp(u8),
    Mouse { x: i32, y: i32 },
    MouseAbsolute { x: i32, y: i32 },
    /// CLICK-1 / GUI-CLICK-2 / HID-KEYS: a pointer button EDGE — BOTH directions. Payload is the report's CURRENT
    /// button bitmask (bit 0 = primary), so a press carries the newly-set bit and the matching
    /// release carries the mask with that bit cleared, usually 0.
    ///
    /// The HID decoders (xhci, ehci) edge-detect against the previous report's mask and emit on any
    /// CHANGE; an unchanged mask — a held button — does not re-fire. HID-KEYS added the release edge
    /// the press-only decode used to swallow, so the doc that said "release emits nothing" no longer
    /// describes any path.
    ///
    /// Press-only consumers stay correct without a change: they test the mask (`m & 0x01 != 0`) and
    /// fall through on the release. Held-state and drag consumers pair the two edges — see
    /// `pal::cursor`'s drag seam and `CLICK1_PREV_MASK`, which does its OWN press-edge filtering on
    /// the consumer side precisely because this event is now both edges.
    Button(u8),
    /// WHEEL: one scroll-wheel report, carrying the HID boot-mouse wheel byte as a SIGNED delta —
    /// POSITIVE is scroll-up / away from the user, negative is scroll-down. This is a DELTA, not an
    /// edge and not a level: consecutive detents arrive as consecutive events and a consumer
    /// accumulates them.
    ///
    /// Emitted ONLY for a nonzero delta, and ONLY from a relative boot report that actually carried
    /// a fourth byte. A boot mouse whose interrupt-IN endpoint delivers a 3-byte report has NO wheel
    /// byte, and the decoders emit nothing for it rather than reading past the report and inventing
    /// a delta out of whatever the DMA buffer held from the previous transfer.
    ///
    /// Consumers that do not scroll ignore it through their existing wildcard arm, exactly as they
    /// ignore `KeyUp`.
    Wheel(i8),
    /// APPCLIP (R61): a RESOLVED DESKTOP ACTION — `⌘C`/`⌘V`/`⌘X`/`⌘A` and whatever chords a future
    /// theme binds. **A THIRD KIND of event, neither a key nor a pointer report**, and that is a
    /// property rather than an accident: an action has already been JUDGED
    /// (`video::keymap::resolve` turned a modifier byte and a usage into a MEANING at the decoder),
    /// so nothing downstream re-derives it from a keystroke and nothing treats it as motion.
    ///
    /// The two HID decoders push it on the NON-capture arm of the chord they already resolve; the
    /// capture arm still calls `video::prtscr::request()` and is untouched. Consumers that do not
    /// act on actions ignore it through the same wildcard arm they already use for `KeyUp` and
    /// `Wheel`.
    ///
    /// `Ctrl-C` can never arrive here: the table never claims it (keymap.md §4), so
    /// `hid_key_ascii` still hands the shell `0x03` and no terminal special case exists on this
    /// path. The first consumer is `video::clipboard::terminal_action`.
    ///
    /// ⚠ **DELIBERATELY OUTSIDE THE UVUG-10 CENSUS, ON BOTH SIDES** — see [`push_locked`]'s
    /// classification and [`pop_event`].
    Action(crate::video::keymap::Action),
    None,
    Unknown, Char(char), // KEYCHARS (rmbp-ledger B718): a typed CHARACTER at or above U+0080 from the live layout (`keymap::layout_report`, KEYMAPS B704) — `ü`, a dead-key `é`, AltGr `€`; a layout char below 0x80 still rides `Key` (its one-byte form; the 0x80.. Ctrl-chord bytes stay unforgeable). Routed to the focused ring-3 window as `una_abi::INPUT_EV_CHAR`; the kernel text fields (login password, Settings search, Quarry's edit field) take it; every other consumer ignores it through its wildcard arm. ⚠ LINE-NEUTRAL: appended on the last variant's line.
}

pub trait GneissPal {
    fn draw_pixel(&mut self, x: u32, y: u32, color: u32);

    /// CURSOR-SAVE-UNDER: read one pixel back from this surface's own BACK buffer, if it has
    /// one. Default `None` — a surface with no back buffer cannot offer a cheap read, and the
    /// front framebuffer is NEVER read back (the WC/write-only VRAM contract). `TargetPal`
    /// overrides via `Screen::read_back_pixel` (cached heap RAM), which is what lets
    /// `pal::cursor` stash-and-restore the pixels under the sprite on every surface.
    fn read_pixel(&self, _x: u32, _y: u32) -> Option<u32> {
        None
    }

    fn poll_event(&mut self) -> Event;
    fn render(&mut self);

    fn width(&self) -> u32;
    fn height(&self) -> u32;

    /// UI-1: the scale-derived UI geometry for this surface (THE METRICS RULE — no absolute
    /// pixel sizes in UI code; everything derives from these). A pure function of the panel
    /// height, so deriving per call is cheap and can never go stale.
    fn metrics(&self) -> crate::ui::Metrics {
        crate::ui::Metrics::panel() // UIMETRICS (B372): the panel's dpi metrics; a window surface the compositor magnifies overrides with `for_scale(1)`
    }

    fn clear_screen(&mut self, color: u32) {
        for y in 0..self.height() {
            for x in 0..self.width() {
                self.draw_pixel(x, y, color);
            }
        }
    }

    fn draw_rect(&mut self, x: usize, y: usize, w: usize, h: usize, color: u32) {
        for row in 0..h {
            for col in 0..w {
                self.draw_pixel((x + col) as u32, (y + row) as u32, color);
            }
        }
    }

    /// Draw a line between two signed pixel points. Default walks Bresenham through `draw_pixel`;
    /// `TargetPal` overrides it to draw into the damage-tracked back buffer. The `vug` wireframe op.
    fn draw_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let (mut x, mut y) = (x0, y0);
        loop {
            if x >= 0 && y >= 0 {
                self.draw_pixel(x as u32, y as u32, color);
            }
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    /// Fill a triangle given three signed pixel points. Default is a scanline fill through
    /// `draw_line`; `TargetPal` overrides it with the back buffer's rasteriser. The `vug` facet op.
    fn fill_triangle(&mut self, a: (i32, i32), b: (i32, i32), c: (i32, i32), color: u32) {
        let mut p = [a, b, c];
        p.sort_unstable_by_key(|v| v.1);
        let (p0, p1, p2) = (p[0], p[1], p[2]);
        let edge_x = |q: (i32, i32), r: (i32, i32), y: i32| -> i32 {
            if r.1 == q.1 { q.0 } else { q.0 + (r.0 - q.0) * (y - q.1) / (r.1 - q.1) }
        };
        let mut y = p0.1;
        while y <= p2.1 {
            let xa = edge_x(p0, p2, y);
            let xb = if y < p1.1 { edge_x(p0, p1, y) } else { edge_x(p1, p2, y) };
            self.draw_line(xa, y, xb, y, color);
            y += 1;
        }
    }

    /// Draw `text` with the 8×8 base font, scale-aware (UI-1): each glyph pixel renders as a
    /// `scale`×`scale` block and the advance is one metrics cell, so text set at any panel
    /// size keeps its proportions. At scale 1 this is the classic per-pixel path, unchanged.
    fn draw_text(&mut self, x: usize, y: usize, text: &str, color: u32) {
        let m = self.metrics();
        let s = m.scale;
        let mut curr_x = x;
        for ch in text.chars() {
            if ch.is_ascii() {
                let glyph = font8x8::legacy::BASIC_LEGACY[ch as usize];
                for (row, byte) in glyph.iter().enumerate() {
                    for col in 0..crate::ui::BASE_CELL {
                        if (byte & (1 << col)) != 0 {
                            if s == 1 {
                                self.draw_pixel((curr_x + col) as u32, (y + row) as u32, color);
                            } else {
                                self.draw_rect(curr_x + col * s, y + row * s, s, s, color);
                            }
                        }
                    }
                }
            }
            curr_x += m.cell_w;
        }
    }
}

// --- CURSOR ---------------------------------------------------------------------------------
//
// CURSOR-VIS (metal defect fix): the one shared mouse-cursor sprite + position. Before this, the
// GUI console loop drew a bare 10×10 unscaled square and the full-screen views (vug crystal /
// pulse) drew NOTHING — they clear the frame every iteration and consumed mouse events without a
// sprite, so on metal the trackpad decoded (serial MOUSE dx/dy) while no cursor was ever visible.
// Now every screen-owning loop shares this position and draws the same metrics-scaled arrow.
pub mod cursor {
    use super::GneissPal;
    use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use crate::sync::Mutex;

    /// 8×8 arrow mask, MSB = leftmost pixel.
    const ARROW: [u8; 8] = [
        0b1000_0000,
        0b1100_0000,
        0b1110_0000,
        0b1111_0000,
        0b1111_1000,
        0b1111_1100,
        0b1101_1000,
        0b1000_1100,
    ];
    const FILL: u32 = crate::video::theme::POINTER_FILL; // white arrow
    const SHADOW: u32 = crate::video::theme::POINTER_SHADOW; // near-black drop shadow — visible on any light content

    /// Hot-spot position (arrow tip), lazily centred on first use. One shared position: the
    /// console loop and the full-screen demos all move/draw the same cursor.
    ///
    /// ── POSFIX — every taker of this lock is MASKED, and that is the whole discipline ─────────
    ///
    /// INWEDGE / LOCKFIX state the rule this obeys: *a lock the input path touches may not be held
    /// across a dispatch.* Before POSFIX this lock broke it in INWEDGE's exact shape, with the roles
    /// of the two populations exchanged relative to the panel lock:
    ///
    /// * [`move_rel`] / [`set_abs`] reach [`set_clamped`] from inside the router's masked
    ///   keep-alive span — so those takes were already MASKED, and could not be preempted.
    /// * [`pos`] was taken UNMASKED and PREEMPTIBLE from `quarry::live::wheel_route` and
    ///   `syscall::click_pointer_pos` (both on the `usb-pump`/`input` band), and from the
    ///   compositor's hit-test helpers. A quantum tick inside that blocking acquire leaves the
    ///   reader off-CPU **holding POS**, and the next masked pointer report on that core spins on it
    ///   forever. That is boot 8, one lock over.
    ///
    /// **Why mask-everywhere and not try_lock-and-decline.** LOCKFIX gave the PANEL lock the
    /// decline treatment because its critical section is a lock over a whole framebuffer handle,
    /// held by painters that copy megabytes — a waiter there can be made to wait arbitrarily long,
    /// so refusing is the only bounded answer. This lock is the opposite object: **both** critical
    /// sections are constant-time and call nothing — [`pos`] is a `get_or_insert` of an `(i32, i32)`
    /// and [`set_clamped`] is a store of one. With every taker masked, no holder can be preempted,
    /// so the hold is bounded by a handful of instructions and a blocking acquire cannot outlive a
    /// bounded spin. That is `sched::rq`'s precedent applied unchanged, and it is strictly better
    /// here than a decline: a refused position read has no honest degradation (a cursor that does
    /// not move for this event, or a click hit-tested at a stale point), and expressing one would
    /// have to change the eight `pos()` call sites in `video/wm.rs` — a file this arc may not touch.
    ///
    /// **The invariant, for anyone adding a taker:** this lock is acquired only inside
    /// `arch::without_interrupts`, and nothing but arithmetic runs inside it. Both properties are
    /// load-bearing — masking a long critical section would move the wedge rather than close it.
    static POS: Mutex<Option<(i32, i32)>> = Mutex::new(None);

    // --- CURSOR-X86 (metal defect fix: the pointer moved at PRESENT rate) ----------------------
    //
    // WHO OWNS THE POINTER'S PIXELS. Everything above this line is the pointer's *state* — position,
    // activity clock, auto-hide — and that is arch-neutral and stays where it is. What was NOT
    // arch-neutral, and what this flag names, is where the arrow's pixels are written.
    //
    // The x86 path drew the arrow into the `Screen` BACK BUFFER (`draw`/`draw_over` below, through
    // `GneissPal::draw_rect`), with a save-under stashed from the same back buffer. A back-buffer
    // pixel is not on the panel: it reaches glass only when somebody calls `Screen::flush`. Two
    // consequences followed, and both are on the s45 rMBP bench record:
    //
    //   1. **The cursor could not move faster than the desktop could PRESENT.** Inside a full-screen
    //      app the present is the frame, and the frame on that panel is expensive — `[vugfps4]` puts
    //      `flush` at 69–86% of the whole frame budget at 10.9 MB/frame, and the panel's measured
    //      write bandwidth (`[wc-h] win=2 … bytes=1620080 present_us=9858`) is ~150 MB/s. So the arrow
    //      advanced once per 25–80 ms frame while the trackpad reported every 8 ms: the pointer
    //      travelled in visible jumps and lagged the finger by a whole frame plus its flush. That is
    //      the "slow as molasses" verdict, and it is a structural property of painting into the back
    //      buffer, not a cost that any amount of tuning inside the sprite could remove.
    //   2. **The sprite was BELOW the window layer.** `Screen::present_background` subtracts the
    //      compositor's occluder boxes from the desktop's damage (WC-I), so back-buffer pixels are
    //      deliberately never copied where a window is. The arrow therefore vanished under every
    //      window it crossed — correct behaviour for the desktop layer, wrong behaviour for a system
    //      cursor, which is by definition the last painter of the panel.
    //
    // `video::cursor` is the fix, and it was already here: a front-buffer sprite with its own
    // colour-guarded, painted-pixels-only save-under (~200 reads at this panel's 2x block scale), a
    // repair hand-off to the compositor, and CURSOR-8's rate floor on that repair. The Pi's render
    // task has driven it since CURSOR-1 (`main.rs`: `move_rel` … then `video::cursor::repaint()`,
    // with the pass deliberately NOT marked dirty — "a pointer report costs a save + a few small
    // fills over one cell, not a `Screen::flush` of the sprite's damage box"). On x86 it was fully
    // lifted and completely dormant: the s45 wire reads `[cursor3] planned=0 offers=0 ensure=177`
    // and `[wc-i] cursor_brackets=0` — the machinery was compiled, linked, and never once asked to
    // paint.
    //
    // WHERE THE SWITCH IS MADE, AND WHY HERE RATHER THAN AT THE CALL SITES. Every pointer report on
    // every x86 path — the console loop, the user input router, any full-redraw loop's own drain —
    // funnels through `move_rel`/`set_abs`, and every paint request funnels through `draw`/
    // `draw_over`/`restore`. Folding the delegation into those six functions moves the whole target
    // onto the compositor sprite without a single call-site change: a caller keeps calling
    // `cursor::draw(pal)` once a frame and simply stops putting pixels in the back buffer, while the
    // ARROW now tracks the pointer at report rate because `move_rel` repaints it the moment the
    // report lands.
    //
    // The back-buffer sprite is kept, unchanged, for every other target: aarch64's `virt`/UEFI GUI
    // console has no compositor-sprite driver of its own, and the bare-metal Pi render task already
    // drives `video::cursor` explicitly. Nothing on those paths changes.
    /// Whether the SYSTEM COMPOSITOR SPRITE (`video::cursor`, front buffer, above the window layer)
    /// owns the arrow's pixels on this target, rather than the back-buffer sprite below.
    ///
    /// FLICKER-4 — `pub(crate)` because [`draw`]/[`draw_over`]/[`restore`] and `move_rel`/`set_abs`
    /// read it to pick the model. The paragraph above promises a full-redraw loop can "simply stop
    /// putting pixels in the back buffer"; that is true of the PAINT, which `draw`/`draw_over`
    /// delegate away.
    ///
    /// It was NOT true of the per-frame back-buffer ERASE the full-screen demo loops ran to clear
    /// the sprite's own trail — under the front-buffer model that erase restored pixels nobody had
    /// written and marked damage over a live arrow, which was the x86 flicker. Those loops (the
    /// in-kernel `vug` crystal and `pulse` monitor) no longer exist, so the companion
    /// `BACKBUF_SPRITE_NEEDS_ERASE` predicate they were the sole readers of is gone with them. **If
    /// a full-redraw loop is ever reintroduced, it must erase the arrow's previous footprint only
    /// when this constant is `false` (the back-buffer sprite model — aarch64 / the Pi in-kernel
    /// path); under the front-buffer model (x86) `video::cursor`'s own save-under owns the trail
    /// and a back-buffer erase does active harm.**
    pub(crate) const SPRITE_OWNS_PAINT: bool = cfg!(target_arch = "x86_64") || cfg!(feature = "desktop_firmware"); // PTRLOST/SO46 — `desktop_firmware` is the knob that compiles the FURNITURE subtraction into `video::screen::present_background` (the strips and the open dropdown join the window boxes in `occ`, screen.rs `ptrown_pass`), and over furniture `video::wm::composite_inner`'s `hit` set — window TABLE rows only — never plans the compositor arrow, so the back-buffer arrow was subtracted away with NOTHING taking its place and the wire read `[cursor12] … -> nohit` with no pointer on the glass. Wherever that subtraction is compiled the COMPOSITOR sprite owns the paint, which also makes every pointer report repaint the arrow (`repaint_on_move`) instead of one desktop present in a hundred. Enforced at compile time by `video::screen::PTR_OWNER_INVARIANT`. Line-neutral by construction: this arc adds no line to this file.

    // CURSOR-HIDE (metal verdict, 2026-07-18): the cursor auto-hides after ~1.5 s without pointer
    // input and reappears instantly on the next report (`move_rel`/`set_abs` stamp the activity
    // clock, and every draw site runs AFTER the frame's input drain). It also starts hidden — no
    // arrow parked mid-screen on a keyboard-only session. `draw()` self-gates on `visible()`, so
    // every existing call site inherits the behaviour without changes.
    /// Auto-hide delay in ms without pointer input.
    const HIDE_AFTER_MS: u64 = 1500;
    /// ms() timestamp of the last pointer report; 0 = never (cursor starts hidden).
    static LAST_INPUT_MS: AtomicU64 = AtomicU64::new(0);

    // --- DRAGREL (metal defect fix: a title-bar drag never ended) -----------------------------
    //
    // THE POINTER'S BUTTON **LEVEL**, published beside its position, and it is here for the same
    // reason the position is: it is pointer STATE, every producer already writes it, and more than
    // one consumer needs to ask "is the button down RIGHT NOW?" without waiting for an event.
    //
    // Why an event was not enough. The HID pointer paths deliver `Event::Button` on EDGES, and the
    // interrupt endpoint is armed for ONE report per service pass (see the CLICK-3 ledger in
    // `drivers/ehci/mod.rs`): a report is a LEVEL, so a release that lands between two service
    // passes is superseded by whatever the pad reports next and its EDGE is simply gone. A gesture
    // whose END is carried only by that edge — a title-bar drag — then never ends, and the window
    // follows the pointer for the rest of the boot. The release EDGE is still emitted (it gives the
    // exact release position, unthrottled); this level is the BELT under it, consulted by the
    // routing tail on every motion report, and it cannot be missed because every report writes it.
    /// Whether the pointer's PRIMARY button is currently held, as of the most recent HID report.
    /// Written by `push_locked` for every queued `Event::Button` (DRAGNOMOVE), and per report by EHCI.
    static BUTTON_DOWN: AtomicBool = AtomicBool::new(false);

    /// DRAGREL — publish the primary button's CURRENT level. Called from every pointer report,
    /// pressed or not, edge or no edge.
    // ARC D M1 — **THE RELEASE GENERATION IS GONE.** `BUTTON_UP_GEN` counted down -> up transitions
    // so a consumer could tell "a new press" from "the same press, re-reported" — a question only
    // worth asking because the input path could re-report one. It cannot any more: the quiet-gap
    // recovery in `ehci::note_buttons` fires only on a MOTIONLESS report and synthesises the missing
    // release before it re-opens, and the x86 router's stale-latch arm is deleted. Its one consumer
    // (`video::crystal`'s CLICK-HOLD guard) went with it. The LEVEL below stays — the drag belt
    // reads it, and that is a different question.
    pub fn set_button_level(down: bool) {
        BUTTON_DOWN.store(down, Ordering::Relaxed);
    }

    /// DRAGREL — the primary button's level as of the last pointer report. `false` when no pointer
    /// has ever reported, which is the correct reading for "nothing is being held".
    pub fn button_down() -> bool {
        BUTTON_DOWN.load(Ordering::Relaxed)
    }

    /// Stamp the pointer-activity clock (a real report just arrived).
    fn touch() {
        // `.max(1)` keeps 0 reserved as the "never" sentinel even if ms() is still 0 at boot.
        LAST_INPUT_MS.store(crate::arch::ms().max(1), Ordering::Relaxed);
    }

    /// Whether the cursor should currently be on screen: some pointer input has ever arrived and
    /// the last report is younger than the auto-hide delay.
    pub fn visible() -> bool {
        let t = LAST_INPUT_MS.load(Ordering::Relaxed);
        t != 0 && (crate::arch::ms().wrapping_sub(t) < HIDE_AFTER_MS || super::cursor_pin_held()) // WORDSPOINTER (rmbp-ledger B1094): while the recovery-words sheet is on the glass the idle expiry is suspended (`cursor_pin`, file tail); the start-hidden half (`t != 0`) stands. LINE-NEUTRAL fold, code first.
    }

    /// FOCUS-VIS — whether a REAL pointer report has ever arrived this boot (the `visible()` predicate
    /// without the auto-hide half). Distinct from `visible()` because it answers a different question:
    /// "does this machine have a working pointer?", not "should the arrow be on screen right now?".
    ///
    /// It was introduced so the user input router could keep the sprite alive while an app holds focus
    /// WITHOUT arming a cursor that never existed (QEMU raspi4b delivers no HID pointer, but the
    /// boot-time `input_router_selftest` pushes a synthetic `Event::Mouse` through the real router).
    ///
    /// EL0IN-FOCUS retired that use: this latch can only ever be SET by the very code it was gating, so
    /// on a boot where a user app took focus before the first real pointer report it stayed false
    /// forever and the cursor was dead until the operator TAB'd back to the shell. The router now
    /// scopes the guard to the selftest's own call instead (`ROUTER_SELFTEST` in `main.rs`). Kept as the
    /// honest "does this machine have a working pointer?" predicate, distinct from `visible()`.
    pub fn has_reported() -> bool {
        LAST_INPUT_MS.load(Ordering::Relaxed) != 0
    }

    /// Sprite magnification: one step above the text scale so the cursor reads at a glance
    /// (16 px at the 480p QEMU panel, 24 px on the 2880×1800 Retina).
    fn sprite_scale(pal: &impl GneissPal) -> usize {
        pal.metrics().scale + 1
    }

    /// The sprite's full bounding square in pixels, INCLUDING the (s, s)-offset drop shadow:
    /// 8·s of arrow plus s of shadow overhang = 9·s. (The old erase used 8·s — the shadow's
    /// right/bottom overhang was never cleaned, one root cause of the midden cursor trails.)
    pub fn extent(pal: &impl GneissPal) -> usize {
        9 * sprite_scale(pal)
    }

    // --- CURSOR-SAVE-UNDER (metal defect fix: cursor trails across midden) -----------------
    //
    // The console (midden) loop repaints nothing per frame, so the old erase pass painted a
    // FLAT color rect over the sprite's previous position — wrong wherever the sprite crossed
    // text (grey boxes punched through the prompt), and sized 8·s so the drop shadow's overhang
    // was never erased at all: motion smeared. Save-under fixes the class for every surface:
    // before the sprite paints, the pixels beneath its full 9·s bounding box are stashed from
    // the surface's OWN BACK buffer (cached RAM — `GneissPal::read_pixel`; the front VRAM is
    // never read back, keeping the WC write-only path), and `restore` puts them back on
    // move/hide. Full-redraw surfaces (vug/pulse clear every frame) keep the plain `draw`,
    // which just invalidates the stash — their frame repaint IS the restore.

    /// Stash capacity: the sprite bbox at the max metrics scale (9·(SCALE_MAX+1) per side).
    const SAVE_SPAN: usize = 9 * (crate::ui::SCALE_MAX + 1);

    struct Saved {
        valid: bool,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
        px: [u32; SAVE_SPAN * SAVE_SPAN],
    }

    static SAVED: Mutex<Saved> =
        Mutex::new(Saved { valid: false, x: 0, y: 0, w: 0, h: 0, px: [0; SAVE_SPAN * SAVE_SPAN] });

    /// VUGRAS: the `[lo, hi)` byte span of the cursor save-under pixel stash (`SAVED.px`, a static in
    /// kernel .bss — NOT heap). The RAS localizer names it in the decode table so a fault ADDR inside
    /// it is attributable to the cursor stash write rather than a heap store. The lock is taken only to
    /// read the buffer's address; the address itself is stable for the life of the kernel.
    pub fn saved_pa() -> (usize, usize) {
        let s = SAVED.lock();
        let lo = s.px.as_ptr() as usize;
        (lo, lo + core::mem::size_of_val(&s.px))
    }

    /// Restore the pixels stashed under the sprite (the trail-free replacement for the old
    /// flat-color `erase`). No-op when nothing is stashed. Call before moving the position and
    /// when the auto-hide expires; the restored pixels come from the stash, never from VRAM.
    pub fn restore(pal: &mut impl GneissPal) {
        // CURSOR-X86: the compositor sprite has its own save-under, in the FRONT buffer, and this
        // verb means exactly "take the arrow off the panel" — so it delegates rather than no-ops.
        // Both of this function's callers want that: the console loop's per-report restore → move →
        // draw sequence, and the auto-hide transition, which is the ONE place the sprite must come
        // down and stay down. Nothing was ever stashed in the back buffer on this target, so there
        // is no local state to unwind.
        if SPRITE_OWNS_PAINT {
            crate::video::cursor::undraw();
            return;
        }
        let mut s = SAVED.lock();
        if !s.valid {
            return;
        }
        for row in 0..s.h {
            for col in 0..s.w {
                pal.draw_pixel(
                    (s.x + col) as u32,
                    (s.y + row) as u32,
                    s.px[row * SAVE_SPAN + col],
                );
            }
        }
        s.valid = false;
    }

    /// Draw the sprite OVER a surface that does not repaint per frame (the midden/console
    /// path): stash the back-buffer pixels under the sprite's full bounding box first, then
    /// paint. `restore` undoes it exactly. On a surface with no back buffer (`read_pixel` =
    /// `None`) the stash is skipped and this degrades to a plain draw — no such surface exists
    /// on the GUI path today (`TargetPal` is always `Screen`-backed).
    pub fn draw_over(pal: &mut impl GneissPal) {
        // CURSOR-X86: the arrow is already on the panel — `move_rel`/`set_abs` put it there the
        // instant the report landed, which is the whole point. `ensure_drawn` is the cheap
        // idempotent tail (one lock acquisition and a boolean in the common case, per WC-I); it does
        // real work only when something took the sprite down and owes it back, e.g. the `restore`
        // above or a compositor erase.
        if SPRITE_OWNS_PAINT {
            crate::video::cursor::ensure_drawn();
            return;
        }
        if !visible() {
            return;
        }
        let (x, y) = pos(pal.width() as i32, pal.height() as i32);
        let (x, y) = (x.max(0) as usize, y.max(0) as usize);
        let e = extent(pal);
        let w = e.min((pal.width() as usize).saturating_sub(x));
        let h = e.min((pal.height() as usize).saturating_sub(y));
        {
            let mut s = SAVED.lock();
            s.valid = false;
            if w > 0 && h > 0 && pal.read_pixel(x as u32, y as u32).is_some() {
                for row in 0..h {
                    for col in 0..w {
                        s.px[row * SAVE_SPAN + col] = pal
                            .read_pixel((x + col) as u32, (y + row) as u32)
                            .unwrap_or(0);
                    }
                }
                s.x = x;
                s.y = y;
                s.w = w;
                s.h = h;
                s.valid = true;
            }
        }
        paint(pal);
    }

    /// Current position, centring on first use.
    ///
    /// POSFIX — masked, because this is the reader the preemptible input path uses (see [`POS`]).
    /// Unmasked, a tick inside the acquire parks the holder off-CPU and the next masked pointer
    /// report on that core spins forever.
    pub fn pos(w: i32, h: i32) -> (i32, i32) {
        // PIWM (PI22): a caller with no panel yet (a refused geometry read: 0x0) must not seed the boot's
        // pointer at (0,0) — the first real geometry seeds it at the panel centre.
        crate::arch::without_interrupts(|| {
            let mut p = POS.lock();
            match *p {
                Some(v) => v,
                None if w > 0 && h > 0 => *p.insert((w / 2, h / 2)),
                None => (0, 0),
            }
        })
    }

    /// Apply a relative motion report (trackpad/mouse dx,dy), clamped to the panel.
    pub fn move_rel(dx: i32, dy: i32, w: i32, h: i32) {
        touch();
        let (x, y) = pos(w, h);
        set_clamped(x + dx, y + dy, w, h);
        repaint_on_move();
    }

    /// Apply an absolute report in the 0..=32767 HID coordinate space, scaled to the panel.
    pub fn set_abs(ax: i32, ay: i32, w: i32, h: i32) {
        touch();
        let x = ((ax as i64 * w as i64) / 32767) as i32;
        let y = ((ay as i64 * h as i64) / 32767) as i32;
        set_clamped(x, y, w, h);
        repaint_on_move();
    }

    /// CURSOR-VUG — the SYSTEM pointer follows a report a ring-3 app consumed.
    ///
    /// ### The defect this closes
    /// `arch::x86_64::syscall::user_input_route` hands every packable event to the FOCUSED app's
    /// ring and returns `Event::Unknown`, and the shell's drain then falls through its catch-all
    /// arm. `Event::Mouse`/`Event::MouseAbsolute` are packable, so from the instant a vug takes
    /// focus **no pointer report reaches [`move_rel`]/[`set_abs`] at all**. Three consequences, all
    /// of them Peter's "vug blocks mouse cursor" (Boots AL/AO) stated from a different side:
    ///
    /// * The sprite stops moving. The arrow is frozen wherever it was when the click landed.
    /// * [`visible`] goes false 1.5 s later ([`HIDE_AFTER_MS`]), and `refresh_locked` undraws
    ///   unconditionally while redrawing only while visible — so the next composite tail over the
    ///   arrow's box TAKES IT OFF THE PANEL and nothing puts it back. Over a static desktop nothing
    ///   composites there and the frozen arrow simply sits; over a PRESENTING vug a tail runs within
    ///   a frame, which is exactly why the arrow vanishes over a vug and nowhere else.
    /// * Every cursor witness goes silent, because [`rollup_tick`] hangs off the motion path. That
    ///   is the 725 s of silence after `144821ms` in the GR21 rmbp capture — the last live
    ///   `[cursor12]` block sits between two trackpad clicks, and the one that raised a window is
    ///   the last pointer report the kernel sprite ever saw.
    ///
    /// ### Why the ABSOLUTE update belongs here and not in the drain
    /// The drain already calls [`set_abs`] for events the router did NOT take. Doing it there for
    /// taken events too would need the taken/not-taken answer at four separate drains. Applied at
    /// the router, on the consumed branch only, each absolute report moves the pointer exactly once.
    ///
    /// ### PTRINSTALL2 (rmbp-ledger B117) — RELATIVE reports are no longer this function's
    /// A relative report is installed by its PRODUCER, `x86_input_service` (`main.rs`,
    /// `x86_ptr_install`), the instant it is taken off `EVENT_QUEUE` and before it is offered to the
    /// render channel — so the arrow tracks the pad at HID rate through a render-core stall, whoever
    /// holds focus. This function therefore returns on `Event::Mouse`: installing it here too would
    /// double the motion on the consumed branch, the doubling PTRINSTALL measured and stopped on.
    /// `MouseAbsolute` keeps its two-branch shape (idempotent, and the tablet fixtures pin its
    /// resting coordinate). The app still receives every report unchanged: on x86 `SPRITE_OWNS_PAINT`
    /// is true and the compositor owns the only pointer on the panel.
    ///
    /// Panel geometry is resolved from `video::WRITER` rather than passed in, because the router has
    /// no `pal` in hand; a framebuffer that is not ready yet, or a degenerate panel, is a no-op. Lock
    /// discipline is the drain's: unmasked, holding none of `SPRITE`/`WRITER`/`TABLE`.
    #[cfg(target_arch = "x86_64")]
    pub fn track_routed(ev: &super::Event) {
        let (ax, ay) = match *ev {
            super::Event::MouseAbsolute { x, y } => (x, y),
            // PTRINSTALL2: `Event::Mouse` was installed by its producer; a second install doubles it.
            _ => return,
        };
        let (w, h) = {
            let fb = *crate::video::WRITER.lock();
            if !fb.is_ready() {
                return;
            }
            let i = fb.info();
            (i.width as i32, i.height as i32)
        };
        if w <= 0 || h <= 0 {
            return;
        }
        // Absolute only. The relative arm that stood here (`move_rel(dx, dy, w, h)`) is the producer's
        // now — `main.rs::x86_ptr_install` — and the render service's `Mouse` arm dropped its own
        // `move_rel` in the same commit, so exactly one install per relative report survives.
        // ⚠ LINE-NEUTRAL: this fn keeps its line count so no `Location` below it moves on either arch.
        set_abs(ax, ay, w, h);
    }

    /// CURSOR-X86 — put the compositor sprite where the pointer now is, on the report that moved it.
    ///
    /// THE ONE CHOKE POINT. `move_rel` and `set_abs` are the only two functions in the kernel that
    /// change the pointer's position, so a repaint here is a repaint on every pointer report of every
    /// x86 path — the console loop's drain, the full-screen demos' own drain, and the user input
    /// router's keep-alive — without any of them being touched. That is what decouples the arrow's
    /// cadence from the panel present: `video::cursor::repaint` is a restore → save → draw over one
    /// glyph cell in the FRONT buffer (~200 read-backs at this panel's 2x block scale, then the same
    /// number of writes), so it costs single-digit microseconds and is affordable at the trackpad's
    /// full ~125 Hz, where a `Screen::flush` of the same box was gated behind a 25–80 ms frame.
    ///
    /// Self-gating, twice over: `repaint` does nothing while `visible()` is false (before the first
    /// report of the boot, and again ~1.5 s after the last one), and nothing at all on a target where
    /// the back-buffer sprite still owns the paint. The headless QEMU gates deliver no pointer report
    /// at all, so this never runs there and the regression suite sees no change.
    ///
    /// Lock discipline: `repaint` takes `SPRITE` → `WRITER`, and its `repair` tail takes `TABLE` with
    /// `SPRITE` already released (the module's stated `SPRITE` → `TABLE` order). Every caller of
    /// `move_rel`/`set_abs` is an input drain holding none of the three, so no new order is created.
    #[inline]
    fn repaint_on_move() {
        if SPRITE_OWNS_PAINT {
            #[cfg(all(target_arch = "x86_64", feature = "wc"))] let _ = crate::video::cursor::repaint_nowait(); #[cfg(not(all(target_arch = "x86_64", feature = "wc")))] crate::video::cursor::repaint(); // PTRPAINT (B141): the wc arm is the no-wait door, every other build keeps the ungated repaint (aarch64 desktop_firmware included) — the seat's first placement at c1ee6955 named only the wc callee and did not compile on the non-wc x86 leg nor on aarch64 (NEUTRAL found it at its cut). the ONE token the arc could not place — pal.rs was outside its files; the seat placed it at the fold. Never the bounded spin on the input band.
        }
        rollup_tick();
    }

    /// CURSOR-12 — how long between two live cursor rollups, in milliseconds.
    ///
    /// 5 s, matching `[sched6]`'s window, so a bench capture interleaves the two at the same cadence
    /// and an operator can read "what the pointer cost" against "what the render loop did" without
    /// aligning timestamps by hand. Short enough that a 30-second sitting yields several samples;
    /// long enough that the block (six lines) cannot become the load it is measuring.
    #[cfg(feature = "witness")]
    const ROLLUP_EVERY_MS: u64 = 5_000;

    /// CURSOR-12 — wall-clock reading of the last live rollup, or 0 for "never".
    #[cfg(feature = "witness")]
    static ROLLUP_LAST_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

    /// CURSOR-12 — print the cursor rollup block on the pointer's own cadence, rate-limited.
    ///
    /// ### Why the pointer path is the right place, stated once
    /// The block's only other caller is a boot-time fixture in `arch::aarch64::syscall`, which fires
    /// before any pointer report has arrived and does not exist on x86 at all
    /// (`wm::wci_rollup_live` documents both consequences). An instrument for a pointer mechanism has
    /// to sample while the pointer is moving, and this is the one function every x86 motion path goes
    /// through — the console loop's drain, the demos' drain, and the user router's keep-alive.
    ///
    /// Self-gating three times over, which is what keeps it off every gate: witness builds only, and
    /// it is unreachable without a real HID report, so both QEMU suites (which deliver no pointer)
    /// print nothing and their line counts are unchanged.
    ///
    /// **`swap`, not a read-then-write.** Two cores can drain input concurrently; a compare-and-set on
    /// the deadline means a race produces one rollup rather than two, and the loser simply returns.
    /// The failure mode of this limiter is a skipped sample, never a duplicated block.
    ///
    /// ### CURSOR-14 — the FIRST report ARMS the window; it does not print one
    ///
    /// It used to print. `ROLLUP_LAST_MS` starts at 0, the limiter's `last != 0` guard let a zero
    /// through, and so the very first pointer report of the boot emitted a block — from inside
    /// `repaint_on_move`, i.e. one call after the `repaint` that draws the sprite for the first time.
    /// Every composite that block reported therefore ran BEFORE the sprite had ever existed, so
    /// `cursor::sprite_plan()` was `None` on all of them **by construction, on any kernel, with or
    /// without a fix**. `[cursor12] … nosprite=N/N -> nosprite` was the only reading that block could
    /// ever produce.
    ///
    /// That is not a hypothetical. It is s48 (42/42), s49 (47/47) and s50 (69/69) — three boots, three
    /// different boot-era composite totals, all of them first blocks, read across the seats as "the
    /// mechanism is pinned and the fix changed nothing". The tell is in the capture itself: the
    /// `[cursor] armed x=… y=…` line (emitted once, at the first draw) sits immediately above the
    /// block, because both come from the same pointer report.
    ///
    /// So the first report now stores the deadline and returns. Every block that prints covers at
    /// least [`ROLLUP_EVERY_MS`] of real pointer activity, with the sprite alive throughout — which is
    /// the only condition under which any term in it means what its name says. The cost is one lost
    /// sample per boot, and what it buys is that no sample is a lie.
    #[inline]
    fn rollup_tick() {
        #[cfg(feature = "witness")]
        {
            use core::sync::atomic::Ordering::Relaxed;
            let now = crate::arch::ms();
            let last = ROLLUP_LAST_MS.load(Relaxed);
            // `now` can legitimately be 0 for the first few ms of a boot; `swap` below would then
            // store a 0 and re-arm on the next report, which costs one deferred sample and nothing
            // else. Biased that way deliberately: never print an unarmed window.
            if last == 0 {
                let _ = ROLLUP_LAST_MS.compare_exchange(0, now, Relaxed, Relaxed);
                return;
            }
            if now.wrapping_sub(last) < ROLLUP_EVERY_MS {
                return;
            }
            // Claim the slot before printing, so a second core arriving inside the same window sees
            // the new deadline and declines.
            if ROLLUP_LAST_MS.swap(now, Relaxed) != last {
                return;
            }
            crate::video::wm::wci_rollup_live();
        }
    }

    /// POSFIX — masked for the same reason [`pos`] is: the writer must be the reader's equal, or
    /// "every taker is masked" is not true and the discipline buys nothing. The clamp is computed
    /// outside the mask; only the store is inside it.
    fn set_clamped(x: i32, y: i32, w: i32, h: i32) {
        let cx = x.clamp(0, (w - 1).max(0));
        let cy = y.clamp(0, (h - 1).max(0));
        crate::arch::without_interrupts(|| *POS.lock() = Some((cx, cy)));
    }

    /// Draw the arrow sprite at the current position: a one-block-offset drop shadow first, then
    /// the white fill — visible over dark and light content alike. No-op while auto-hidden
    /// (CURSOR-HIDE): call sites need no gating of their own.
    ///
    /// Cost note (metal verdict): each glyph row draws as merged horizontal RUNS (≤2 rects/row)
    /// rather than one rect per set bit — the sprite is a handful of small back-buffer fills per
    /// frame, and inside the full-screen demos (which clear + full-flush every frame anyway) it
    /// adds no flush area at all. The vug slowdown observed alongside CURSOR-VIS was NOT this
    /// sprite: it was the SMC battery sweep the same commit hung on the meter cadence, which on a
    /// non-answering SMC spun multi-second bounded handshake timeouts every second (fixed in
    /// drivers/smc.rs: stuck-sweep early-abort + failure backoff).
    pub fn draw(pal: &mut impl GneissPal) {
        // CURSOR-SAVE-UNDER: a full-redraw surface just repainted the whole frame beneath the
        // sprite — any stash is stale; invalidate it so a later `restore` (back on the console)
        // can never paint old pixels over a fresh frame.
        SAVED.lock().valid = false;
        // CURSOR-X86: a full-redraw surface (vug/pulse clear + flush every frame) has just repainted
        // the back buffer; the front-buffer sprite is unaffected by that and only needs putting back
        // if the frame's own present took it down. `TargetPal::render`'s bracket does exactly that,
        // so in practice this is the idempotent no-op and the arrow's real cadence is the report
        // rate, not the frame rate.
        if SPRITE_OWNS_PAINT {
            crate::video::cursor::ensure_drawn();
            return;
        }
        paint(pal);
    }

    /// The sprite paint itself (shared by `draw` and `draw_over`). No-op while auto-hidden.
    fn paint(pal: &mut impl GneissPal) {
        if !visible() {
            return;
        }
        let (x, y) = pos(pal.width() as i32, pal.height() as i32);
        let s = sprite_scale(pal);
        for &(ox, oy, color) in &[(s, s, SHADOW), (0, 0, FILL)] {
            for (row, bits) in ARROW.iter().enumerate() {
                let mut col = 0usize;
                while col < 8 {
                    if bits & (0x80 >> col) != 0 {
                        let mut run = 1usize;
                        while col + run < 8 && bits & (0x80 >> (col + run)) != 0 {
                            run += 1;
                        }
                        pal.draw_rect(
                            (x as usize) + col * s + ox,
                            (y as usize) + row * s + oy,
                            run * s,
                            s,
                            color,
                        );
                        col += run;
                    } else {
                        col += 1;
                    }
                }
            }
        }
    }
}

// --- EVENT QUEUE ---
const QUEUE_SIZE: usize = 64;
/// UVUG-6 — public mirror of the ring capacity so the QEMU typematic selftest can size its fill relative to
/// the real backpressure threshold (`QUEUE_SIZE / 2`) instead of a magic number.
pub const QUEUE_SIZE_PUB: usize = QUEUE_SIZE;

struct EventQueue {
    buffer: [Event; QUEUE_SIZE],
    head: usize,
    tail: usize,
}

impl EventQueue {
    const fn new() -> Self {
        Self {
            buffer: [Event::None; QUEUE_SIZE],
            head: 0,
            tail: 0,
        }
    }
    /// Returns `true` if the event was stored, `false` if the ring was full and it was dropped.
    /// UVUG-10 — the drop verdict used to be swallowed here; it is now reported so `push_event`
    /// can account for it (see `EVQ_*`).
    fn push(&mut self, event: Event) -> bool {
        let next = (self.head + 1) % QUEUE_SIZE;
        if next != self.tail {
            self.buffer[self.head] = event;
            self.head = next;
            // GHOST-DRAG — the IN-RING release census, maintained on the ring PRIMITIVES (see
            // [`RELEASE_EDGE_IN_RING`]). Here rather than in `push_locked` so it is symmetric with
            // `pop` by construction: the re-circulation seam (`peek_event_uncounted` /
            // `requeue_event`) bypasses `push_locked` entirely, and a census that missed its
            // re-pushes would drift to zero under a full-screen app's ~250/s peek loop and silently
            // disarm the guard.
            if matches!(event, Event::Button(m) if m & 0x01 == 0) {
                RELEASE_EDGE_IN_RING.fetch_add(1, core::sync::atomic::Ordering::Release);
            }
            true
        } else {
            false
        }
    }
    fn pop(&mut self) -> Option<Event> {
        if self.head == self.tail {
            None
        } else {
            let event = self.buffer[self.tail];
            self.tail = (self.tail + 1) % QUEUE_SIZE;
            // GHOST-DRAG — the edge has LEFT the ring. Saturating for the same reason
            // `note_release_edge_drained` is: the census must never be able to wrap under a
            // consumer that took an entry by some path this ring did not hand out.
            if matches!(event, Event::Button(m) if m & 0x01 == 0) {
                let _ = RELEASE_EDGE_IN_RING.fetch_update(
                    core::sync::atomic::Ordering::AcqRel,
                    core::sync::atomic::Ordering::Acquire,
                    |n| Some(n.saturating_sub(1)),
                );
            }
            Some(event)
        }
    }
    /// UVUG-6 — current occupancy (0..QUEUE_SIZE-1). `head - tail` modulo the ring size; correct across wrap
    /// because 2^bits ≡ 0 (mod QUEUE_SIZE) makes the wrapping subtraction agree with the true difference.
    fn len(&self) -> usize {
        self.head.wrapping_sub(self.tail) % QUEUE_SIZE
    }

    /// PTRDEAD — **fold a RELATIVE motion into the ring's newest entry when that entry is also a
    /// relative motion.** Returns `true` when it was folded (no slot taken).
    ///
    /// Relative pointer deltas are ADDITIVE: `Mouse{a}` then `Mouse{b}` moves the cursor exactly as
    /// far as one `Mouse{a+b}`, because the only consumer of either is `cursor::move_rel`, which
    /// adds. So a BACKLOG of relative motion is compressible without losing a pixel — and it is the
    /// backlog, not the report rate, that the operator feels.
    ///
    /// **Why it exists — metal, boot 10, the post-drop dead zone.** The x86 pointer pipeline is
    /// EHCI -> this ring -> `GUI_CHANNEL_X86` -> the render service, and the render service is where
    /// every queued motion is charged a full `wc_route_event` + witness line + `wc_route_tail`. At a
    /// drop that core stalls for the length of the drop's own witness burst (`[dragrel]` + `[drag]` +
    /// `[drag-occ]` + `[dropwake]`, and a five-second `[cursor*]` rollup if one lands there); the pad
    /// keeps reporting at ~125 Hz; and when the core comes back it REPLAYS the backlog one event at a
    /// time, each costing another line on the wire. The arrow then crawls along a path the hand left
    /// long ago — which is what "the cursor is frozen for the first fifth of the pad" is: not lost
    /// travel, a queue being walked. Folding the backlog into ONE entry makes the catch-up a single
    /// `move_rel` to where the hand actually is.
    ///
    /// It also removes the only way relative travel can be LOST outright: a ring that fills
    /// (`EVQ_DROP_PTR`) throws away deltas nothing can reconstruct. Motion that folds cannot fill it.
    ///
    /// **Only the NEWEST entry, and only `Event::Mouse`.** Anything else in front of it (a `Button`,
    /// a key, an absolute report) blocks the fold, so no event ever crosses another and the order the
    /// ring hands back is the order it took in. `MouseAbsolute` is deliberately NOT folded: absolute
    /// positions are not additive, and the QEMU fixtures that assert exact resting coordinates drive
    /// that variant.
    ///
    /// `saturating_add` because the fold is unbounded in principle — a long enough stall could sum
    /// past `i32`, and a wrapped delta would throw the arrow across the panel.
    fn coalesce_relative_motion(&mut self, dx: i32, dy: i32) -> bool {
        if self.head == self.tail {
            return false; // empty ring: nothing to fold into
        }
        let last = (self.head + QUEUE_SIZE - 1) % QUEUE_SIZE;
        if let Event::Mouse { x, y } = self.buffer[last] {
            self.buffer[last] = Event::Mouse {
                x: x.saturating_add(dx),
                y: y.saturating_add(dy),
            };
            return true;
        }
        false
    }

    /// DRAGGLIDE — put the just-pushed release BUTTON ahead of the MOTION immediately behind it.
    ///
    /// The two newest entries only, and only in the one shape this is written for: a pointer motion
    /// followed by a `Button`. Answers whether the swap happened, because the caller publishes that
    /// as the per-gesture witness bit.
    fn swap_release_ahead_of_lift(&mut self) -> bool {
        if self.len() < 2 {
            return false;
        }
        let last = (self.head + QUEUE_SIZE - 1) % QUEUE_SIZE;
        let prev = (self.head + QUEUE_SIZE - 2) % QUEUE_SIZE;
        let shape = matches!(self.buffer[last], Event::Button(_))
            && matches!(
                self.buffer[prev],
                Event::Mouse { .. } | Event::MouseAbsolute { .. }
            );
        if shape {
            self.buffer.swap(last, prev); #[cfg(all(target_arch = "x86_64", feature = "wc"))] k2p::on_swap(last, prev); // K2P (B671): the stamps follow their events (file tail). ⚠ LINE-NEUTRAL fold, code before the comment.
        }
        shape
    }
}

lazy_static! {
    static ref EVENT_QUEUE: Mutex<EventQueue> = Mutex::new(EventQueue::new());
}

// --- UVUG-10: EVENT_QUEUE PRODUCER/CONSUMER ACCOUNTING ---
//
// P55b read `[uvug9] shell-path input key=<climbing> ptr=0` on metal for the whole boot, while the xHCI
// `MOUSE-1` witness reported a live pointer with real deltas.
//
// THE LOSS IS AT OR AFTER THIS QUEUE — that much is now settled, not suspected. `push_event(Event::Mouse)`
// (drivers/xhci/mod.rs:2278/2286) precedes the `MOUSE-1` print in straight-line code with no platform fork
// between them, so P55b's `last dx=3 dy=5` is direct proof that pointer events WERE pushed. The earlier
// all-zero-report-buffer theory is refuted by that same fact.
//
// LEADING THEORY (unified, and the one UVUG-10's fixture gate already kills): the boot `input_launcher`
// fixture's orphan held `user_input_active()` for the entire boot, so the router's user branch
// (`route_input_to_active_el0`, main.rs) swallowed the whole queue into a ring nothing would ever read —
// while KEYS still reached the shell, because `input_service`'s UART path calls `gui_send` DIRECTLY and
// never touches EVENT_QUEUE at all. That single mechanism explains "ptr=0 but key climbs", explains "from
// boot", and requires no defect anywhere else. If it is right, gating the fixture off metal is also the
// mouse fix.
//
// These counters exist to prove or refute that in ONE boot rather than by argument. They sit at the one
// choke point every producer must pass, are classified (pointer vs key), and count DROPS separately:
// `EventQueue::push` silently discards on a full ring, and pointer traffic (~125 reports/s from a moving
// mouse) outnumbers keystrokes by two orders of magnitude, so a stalled drain starves the very class under
// investigation — invisibly, before this arc. Re-circulated events are deliberately EXCLUDED (see
// `requeue_event`). Plain relaxed atomics, no lock, no cfg gate: arch-neutral, one `fetch_add` on a path
// that already takes a spinlock.
//
// BASELINE — the boot selftests are producers too. `main::input_router_selftest` pushes a synthetic
// `Mouse{3,-4}` plus two `Key`s, and the typematic/uvug6 selftests push more keys, all before any HID
// traffic exists. So "nothing was ever produced" reads as **`push ptr=1`**, NOT `push ptr=0`; the QEMU
// battery's own line is `push ptr=1 key=38 / drop ptr=0 key=0 / pop=40`. Read the pointer counter against
// that floor of 1, or a healthy zero-HID boot looks like a live pointer.
//
// P56 VERDICT TABLE — read `[uvug10] evq` against `[uvug9] shell-path`, with the fixture now gated off
// metal (so no orphan should exist and `user_input_active()` should be 0 all boot):
//   * EXPECTED: `[uvug9] ptr` climbs normally with a moving mouse and `push ptr` climbs with it. The orphan
//     theory was right and the fixture gate was the fix; nothing further is owed.
//   * `[uvug9] ptr=0` STILL, with no orphan alive -> the orphan theory is refuted and the hunt RESUMES at
//     or after this queue. These counters then discriminate:
//       - `push ptr > 1` with `drop ptr ≈ push ptr` -> produced, then discarded by a saturated ring: the
//         drain is not keeping up (check `depth` and the `[click2]` channel depth alongside).
//       - `push ptr > 1` with `drop ptr = 0` -> produced and stored, then consumed by SOMEONE ELSE before
//         the shell drain. `pop` far above the router's own `[uvug9]` totals names that second consumer;
//         the candidates are a user focus ring and `user_input_set_active`'s pre-launch discard.
//       - `push ptr = 1` (the selftest floor, unmoved) -> against the settled xHCI finding this should be
//         unreachable; if it happens, the pointer endpoint itself stopped completing this boot and the
//         question is back in the driver lane. Confirm against `MOUSE-1`'s report count before concluding.
/// Pointer-class events (Mouse / MouseAbsolute / Button) offered to the queue.
static EVQ_PUSH_PTR: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// Key-class events (Key / KeyUp) offered to the queue.
static EVQ_PUSH_KEY: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// Pointer-class events DROPPED because the ring was full.
static EVQ_DROP_PTR: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// Key-class events DROPPED because the ring was full.
static EVQ_DROP_KEY: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// Events successfully popped by ANY consumer (the router drain, a user focus discard, `pump_and_poll`, …).
static EVQ_POP: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// PTRDEAD — relative-motion reports FOLDED into the ring's newest entry rather than given a slot
/// of their own (see [`EventQueue::coalesce_relative_motion`]).
///
/// Deliberately NOT counted in `EVQ_PUSH_PTR`, and the reason is the conservation law: `push - drop
/// - pop` is read as the live ring OCCUPANCY, and a folded report never becomes an entry, so
/// counting it as a push would drift that reading permanently high — exactly the hole
/// `note_uncounted_discard` exists to keep out of the ledger. It gets its own term instead, which is
/// also the one that answers the operator's question: a nonzero reading means the drain fell behind
/// the pad and the arrow was handed the whole backlog at once instead of walking it.
static EVQ_COALESCE_PTR: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// APPCLIP — `Event::Action`s OFFERED to the queue. Its own term, outside `push - drop - pop`
/// entirely (the class is uncounted on the pop side too), so no existing reading of `[uvug10]`
/// moves when the operator uses the clipboard. See [`push_locked`]'s classification.
static EVQ_ACT_PUSH: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// APPCLIP — `Event::Action`s the ring was too full to take. Nonzero is a LOST CHORD: unlike a
/// dropped motion, nothing later re-carries the intent.
static EVQ_ACT_DROP: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// APPCLIP — `(pushed, dropped)` desktop actions. The clipboard's witness reads this; no other
/// instrument does, which is why the class could be given its own term without moving any line.
pub fn action_queue_stats() -> (u64, u64) {
    use core::sync::atomic::Ordering::Relaxed;
    (EVQ_ACT_PUSH.load(Relaxed), EVQ_ACT_DROP.load(Relaxed))
}

/// PTRDEAD — relative-motion reports folded into a queued motion instead of taking a ring slot
/// (see [`EVQ_COALESCE_PTR`]). Monotonic; 0 on a boot where the drain never fell behind the pad.
pub fn pointer_motion_coalesced() -> u64 {
    EVQ_COALESCE_PTR.load(core::sync::atomic::Ordering::Relaxed)
}

/// UVUG-10 — `(push_ptr, push_key, drop_ptr, drop_key, pop)`. Read by the router's `[uvug10] evq` witness.
pub fn event_queue_stats() -> (u64, u64, u64, u64, u64) {
    use core::sync::atomic::Ordering::Relaxed;
    (
        EVQ_PUSH_PTR.load(Relaxed),
        EVQ_PUSH_KEY.load(Relaxed),
        EVQ_DROP_PTR.load(Relaxed),
        EVQ_DROP_KEY.load(Relaxed),
        EVQ_POP.load(Relaxed),
    )
}

/// DRAGSETTLE — **release EDGES that were queued and have not yet been drained by the router.**
///
/// The belt in [`cursor::button_down`] is published by the HID parse path the instant a report is
/// decoded, but the `Event::Button` that carries the same release travels through this QUEUE and is
/// judged one drain tick later. So on every ordinary release the LEVEL reads up while the EDGE is
/// still in flight, and any consumer that samples the level alone will act first and leave the edge
/// arm dead — which is exactly what a GR24 capture shows (every gesture ends `release-level`, the
/// delivered-release arm never once).
///
/// This counter is the ordering the level cannot carry on its own: nonzero means "a release edge is
/// coming, wait for it"; zero means "no edge is coming, the belt is the only end there will be".
/// It is not a substitute for the belt and it cannot wedge one on — the consumer pairs it with a
/// deadline (see `RELEASE_EDGE_GRACE_MS` in the x86 router), so an edge that is queued and then
/// eaten by some other pop still ends the gesture, only later.
static RELEASE_EDGES_PENDING: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// DRAGSETTLE — the button mask of the last `Event::Button` this seam PUSHED, so the count above is
/// made on the same EDGE its consumer decrements on.
///
/// Review defect this closes: the first cut counted on the raw mask property `mask & 0x01 == 0`,
/// while the only decrementer (`wc_click_route_at`'s release arm) fires on any bit going 1 -> 0
/// against its OWN previous mask. xHCI pushes a `Button` on any mask change, so the two disagreed on
/// real input in two ways that both mattered: a right-click with the primary already up counted a
/// release nothing would ever consume (a residue surviving until the next primary press), and a
/// SECONDARY-button press on a title bar — which does start a drag, since the press arm arms on any
/// NEW bit — armed a phantom pending release for its own PRESS, holding that drag for the whole
/// grace and ending it `level-late`. Tracking the primary transition here, in the producer, makes
/// the count and the consumption the same event by construction.
static PREV_BTN_MASK: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// GHOST-DRAG — release `Button` entries currently in the ring (see [`release_edge_in_ring`]).
static RELEASE_EDGE_IN_RING: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// DRAGGLIDE — **the lift motion must not be drained BEFORE the release edge it belongs to.**
///
/// Every HID pointer path in this kernel decodes one report into, in this order, an `Event::Mouse` /
/// `Event::MouseAbsolute` for the report's dx/dy (pushed only when nonzero) and then an
/// `Event::Button` for a mask change. On the RELEASE report that means the lift's own last fraction
/// of travel is queued AHEAD of the release edge, and any consumer that treats "a motion drained
/// while a release edge is still queued" as pre-release hand travel — which is exactly what the drag
/// tail must now do to kill the glide — would steer the window by it. That motion is the ~1px the
/// DRAGSETTLE arc removed and metal confirmed gone; it must not come back.
///
/// So the producer puts the edge in front of its own lift, here, at the one seam every pointer path
/// already passes. Ordering the two events *relative to each other* is a producer decision (they came
/// out of one report; nothing downstream can reconstruct that), and it is made where the report's
/// structure is still knowable rather than guessed at from the drain.
///
/// **Which lift, decided by the DECODE SITE and not by inference.** Every production pointer path
/// pushes its report through [`push_pointer_report`], which carries both events into the ring under
/// one lock and tells the reorder, as a fact, whether this button has its own lift behind it
/// ([`LiftHint`]). The sequence-and-time heuristic below survives only as the [`LiftHint::Unknown`]
/// fallback, for a bare `Button` pushed by something that is not a decoded report — a selftest, a
/// synthesiser, a future producer. In every case the SHAPE test in
/// [`EventQueue::swap_release_ahead_of_lift`] has the last word: it is what stops a
/// Button-behind-Button (a secondary release sitting between a primary press and its release) from
/// being swapped, and what keeps the `Unknown` sequence comparison honest before any motion has ever
/// been pushed.
///
/// **The residue that remains, and the direction it is biased in.** On the `Unknown` path a release
/// with no lift of its own can still hoist the edge over the PREVIOUS event's motion if that motion
/// is the immediately preceding push and landed inside [`LIFT_ADJACENCY_MS`], ending the drag one
/// report of hand travel early. The opposite error — declining a swap that was owed — lets the lift
/// steer the window, which is the ~1px hop DRAGSETTLE removed and metal confirmed gone. Both are
/// bounded by a single report's dx/dy and neither is a jump, but the second is the one Peter would
/// recognise, so the slack is sized to make MISSES impossible rather than false swaps impossible.
/// `swap=` on the `[dragrel]` line makes the choice visible on a capture rather than a matter of
/// trust.
///
/// **This latch is a WITNESS BIT, not a control input** — nothing in the kernel branches on it; the
/// `[dragrel]` line and `wmdirect_selftest` are its only readers. It is global rather than
/// per-gesture, so with two pointers live (the rMBP's EHCI pad and an xHCI mouse) a release from the
/// OTHER device between a gesture's press and its release overwrites it, and `swap=` then describes
/// that device's report rather than the dragged gesture's. The reorder itself is unaffected — it is
/// decided per push, under the lock, from the pushing report's own hint — so the misreport costs a
/// capture one ambiguous field and costs the window nothing.
static RELEASE_EDGE_REORDERED: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// DRAGGLIDE — count of STORED pushes, so "the immediately preceding push" is an exact test.
static PUSH_SEQ: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// DRAGGLIDE — [`PUSH_SEQ`] as of the last STORED pointer-motion push.
static MOTION_SEQ: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// DRAGGLIDE — `ms()` as of the last STORED pointer-motion push.
static MOTION_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// DRAGGLIDE — how far apart a motion and a release button may be pushed and still be read as ONE
/// report (see [`RELEASE_EDGE_REORDERED`]).
///
/// Sized from both sides. It must exceed the jitter WITHIN a service pass — the two pushes are
/// microseconds apart, but `ms()` is a 1 kHz tick and can roll over between them, and an interrupt
/// can land in the gap — or a swap that was owed is missed and the lift steers the window. It must
/// stay well under one HID report interval (~8 ms at 125 Hz; the rMBP's internal pad is slower still)
/// or a motion from the PREVIOUS report is mistaken for this report's lift. 2 ms clears a tick
/// boundary with a whole tick to spare and is a quarter of the interval it must not reach.
const LIFT_ADJACENCY_MS: u64 = 2;

/// DRAGSETTLE — release edges queued and not yet drained (see [`RELEASE_EDGES_PENDING`]).
pub fn release_edge_pending() -> u32 {
    RELEASE_EDGES_PENDING.load(core::sync::atomic::Ordering::Acquire)
}

/// GHOST-DRAG — **release `Button` entries physically PRESENT IN THE RING right now.**
///
/// [`RELEASE_EDGES_PENDING`] counts an edge from its push until a ROUTER routes it
/// (`note_release_edge_drained`, called from `wc_click_route_at`'s release arm). Between the POP and
/// that route the edge is out of the ring but still counted — and that gap is not theoretical on this
/// arch. Both x86 drains (the BSP GUI loop and the SCHED-X86 render service) pop from this one ring
/// and popping is serialised while ROUTING is not, exactly as [`RELEASE_EDGE_REORDERED`]'s
/// `DRAG_LAST_LEAD` note in `syscall.rs` describes: consumer A pops the release edge, consumer B pops
/// the motion BEHIND it, and B routes its motion first — reading `pend != 0` and concluding, wrongly,
/// that its motion was produced before the release.
///
/// That wrong conclusion is GHOST-DRAG. The drag tail's lead-motion branch steers with a motion whose
/// button level reads UP on the strength of `pend`, and the strength of `pend` is a FIFO argument:
/// "the edge is still queued behind me, so I was pushed before it." The argument is sound only while
/// the edge is still IN THE RING. Once it has been popped, a motion popped after it was pushed after
/// it — post-release hand travel — and steering with it drags the window along behind the pointer
/// after the hand let go.
///
/// So this is the census the FIFO argument actually needs, and the drag tail takes it in conjunction
/// with `pend` rather than in place of it: `pend` still says an edge is unaccounted for, and this
/// says the edge is still ahead of nothing that has been popped. Maintained on `EventQueue::push` /
/// `EventQueue::pop` — the ring primitives themselves — so the re-circulation peek balances
/// automatically and no producer or consumer can be added that forgets it.
///
/// Deliberately COARSER than `RELEASE_EDGES_PENDING`: it counts any `Button` whose primary bit is
/// clear, not only a primary 1 -> 0 transition, because the ring primitive has no mask history to
/// consult. Coarser is the safe direction under a conjunction — it can only ever leave the existing
/// `pend` test in charge, never overrule it.
pub fn release_edge_in_ring() -> u32 {
    RELEASE_EDGE_IN_RING.load(core::sync::atomic::Ordering::Acquire)
}

/// DRAGGLIDE — whether the LIVE gesture's release edge was reordered ahead of its own lift motion
/// (see [`RELEASE_EDGE_REORDERED`]). Cleared by the next primary PRESS, so it reads per gesture.
pub fn release_edge_reordered() -> bool {
    RELEASE_EDGE_REORDERED.load(core::sync::atomic::Ordering::Acquire)
}

/// DRAGSETTLE — a router drained one release edge. Saturating, because the counter is advisory: a
/// selftest that drives the router directly (no `push_event`) must not be able to push it negative,
/// and an edge popped by some consumer other than the router simply ages out against the deadline.
pub fn note_release_edge_drained() {
    let _ = RELEASE_EDGES_PENDING.fetch_update(
        core::sync::atomic::Ordering::AcqRel,
        core::sync::atomic::Ordering::Acquire,
        |n| Some(n.saturating_sub(1)),
    );
}

/// DRAGGLIDE — what the PRODUCER knows about the lift motion belonging to a `Button` it is pushing.
///
/// The reorder in [`push_locked`] has to answer "is the entry behind this release edge the SAME HID
/// REPORT's lift?" — and only the decode site knows. This carries that answer instead of guessing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LiftHint {
    /// This button is being pushed as one report together with a motion, and that motion was STORED.
    /// The entry behind the edge is that lift, by construction — swap, no heuristic.
    Paired,
    /// This report carried NO motion of its own (or the ring dropped it). Whatever is behind the edge
    /// belongs to an earlier report and must NOT be jumped — no swap, and no heuristic either, which
    /// is the whole reason a decode site says so explicitly.
    NoLift,
    /// The caller is not a paired pointer report (a selftest, a synthesiser, any future producer that
    /// pushes a bare `Button`). Fall back to the adjacency heuristic.
    Unknown,
}

/// The body of [`push_event`], with the ring lock already held.
///
/// DRAGSETTLE — the ring push and the pending-release accounting happen under the SAME
/// interrupt-free section. Review defect this closes: with the `fetch_add` outside it, a drain could
/// pop the release and saturating-sub the count BEFORE the producer had added it, leaving a phantom
/// `pend=1` with nothing queued — which costs the next gesture a full grace and a `level-late` end.
///
/// DRAGGLIDE — the REORDER joins them, and it must: it reads the two newest ring entries and the
/// push-adjacency record, both of which a concurrent producer would move under it.
///
/// PTRDEAD — `coalesce` says this push MAY be folded into a queued relative motion (see
/// [`EventQueue::coalesce_relative_motion`]). It is a parameter and not a property of the event
/// because the decision belongs to the CALLER's shape, not to the event's type: only a motion-ONLY
/// pointer report may fold. A motion pushed as half of a paired report must keep its own slot, or
/// the DRAGGLIDE reorder would hoist the release edge over travel from EARLIER reports as well as
/// over its own lift and end the drag short; and `push_event`'s callers (the boot selftests, the
/// typematic injector, any synthesiser) keep the exact shape they had before this arc.
fn push_locked(q: &mut EventQueue, event: Event, lift: LiftHint, coalesce: bool) -> bool {
    use core::sync::atomic::Ordering::Relaxed;
    let is_ptr = matches!(
        event,
        Event::Mouse { .. } | Event::MouseAbsolute { .. } | Event::Button(_) | Event::Wheel(_)
    );
    let is_key = matches!(event, Event::Key(_) | Event::KeyUp(_) | Event::Char(_)); if let Event::Button(mask) = event { cursor::set_button_level(mask & 0x01 != 0); } // DRAGNOMOVE (rmbp-ledger B620) — THE ONE SEAM FOR THE PRIMARY LEVEL. Every `Event::Button` any producer queues (xHCI boot mouse/tablet, BT HID, the trackpad gesture taps, the EHCI paths, the synthesised releases) publishes `mask & 1` HERE, BEFORE `q.push` below — the ARC D M1 order (level first, then the edge; a synthesised release lowers it first because its own `Button(0)` passes this line first). Flight 34 boot 2 (USB mouse on xHCI): only `ehci::note_buttons` ever wrote the level, so it read UP from the first motion after a mouse press and the x86 drag belt cancelled every grab `release-level` before one steer (two grabs then read as a title double-click: Lumen zoomed). In `push_locked` and not `EventQueue::push`, so the re-circulation seam (`requeue_event`) never re-publishes a stale level. ⚠ LINE-NEUTRAL fold, code before the comment.
    // APPCLIP — **THE THIRD KIND.** `Event::Action` is neither `is_ptr` nor `is_key`, and it is
    // counted in NEITHER of the UVUG-10 class counters — nor, symmetrically, in `EVQ_POP` when it is
    // drained (see [`pop_event`]). That symmetry is the whole of the decision and it is the
    // conservation law that forces it: `push - drop - pop` is read as the LIVE RING OCCUPANCY, so an
    // event counted on exactly one side of the pipeline drifts that reading permanently — this one
    // would drive it NEGATIVE, one per chord, which is the same hole `note_uncounted_discard` and
    // `EVQ_COALESCE_PTR` were each written to keep out of the ledger. Counting it in `push_key`
    // instead was the other candidate and is wrong for a different reason: `[uvug10] key=` is read
    // against `[uvug9]`'s keystroke totals to name a second consumer of the KEYBOARD, and an action
    // is not a keystroke — the two would stop agreeing exactly when the operator started using the
    // clipboard. Actions get their own term, [`EVQ_ACT`], which no existing witness reads.
    let is_act = matches!(event, Event::Action(_));
    // PTRDEAD — the fold, taken BEFORE the push accounting so a folded report is never counted as an
    // entry that exists (see [`EVQ_COALESCE_PTR`] for the conservation argument). The adjacency
    // record is still advanced: the newest ring entry is still a motion, and it is still the one an
    // `Unknown`-hinted `Button` pushed next would have to get in front of, so the sequence and the
    // stamp must describe THIS push or the heuristic would judge against a stale one.
    if coalesce {
        if let Event::Mouse { x, y } = event {
            if q.coalesce_relative_motion(x, y) {
                EVQ_COALESCE_PTR.fetch_add(1, Relaxed);
                let seq = PUSH_SEQ.fetch_add(1, Relaxed);
                MOTION_SEQ.store(seq, Relaxed);
                MOTION_MS.store(crate::arch::ms(), Relaxed);
                crate::rtwit::note_input_enqueued();
                return true;
            }
        }
    }
    if is_ptr {
        EVQ_PUSH_PTR.fetch_add(1, Relaxed);
    } else if is_key {
        EVQ_PUSH_KEY.fetch_add(1, Relaxed);
    } else if is_act {
        EVQ_ACT_PUSH.fetch_add(1, Relaxed);
    }
    let stored = {
        let stored = q.push(event); #[cfg(all(target_arch = "x86_64", feature = "wc"))] if stored { k2p::on_push(q); } // K2P (B671): the slot the event landed in takes the decode stamp (file tail), BEFORE the DRAGGLIDE swap below moves it. ⚠ LINE-NEUTRAL fold, code before the comment.
        // DRAGGLIDE — the adjacency record. The sequence is bumped on EVERY push, stored or not:
        // review defect this closes — with the bump conditional on `stored`, an event the full ring
        // dropped left the push BEFORE it looking adjacent to the push AFTER it, manufacturing
        // exactly the false adjacency the record exists to rule out (a dropped lift would hand the
        // PREVIOUS report's motion to the swap). `MOTION_SEQ` is still only written for motions that
        // were actually stored — an entry that is not in the ring can neither be the lift nor sit
        // behind the edge.
        let seq = PUSH_SEQ.fetch_add(1, Relaxed);
        if stored && matches!(event, Event::Mouse { .. } | Event::MouseAbsolute { .. }) {
            MOTION_SEQ.store(seq, Relaxed);
            // The clock is read HERE and in the release arm below, not once per `push_event`:
            // `arch::ms()` is a 64-bit division on aarch64 (CNTVCT / (CNTFRQ/1000)), and this seam
            // carries every keystroke and timer event on both arches. Only pointer traffic can ever
            // consult the stamp, so only pointer traffic pays for it.
            MOTION_MS.store(crate::arch::ms(), Relaxed);
        }
        if let Event::Button(mask) = event {
            let prev = PREV_BTN_MASK.swap(mask, Relaxed);
            if prev & 0x01 != 0 && mask & 0x01 == 0 {
                // The PRIMARY release edge, and the only thing counted: exactly the edge
                // `wc_click_route_at` consumes. Counted only if the ring took it — an edge dropped by
                // a full ring will never be drained, and holding the belt off for it would cost the
                // one occasion the belt is the only end there is.
                if stored {
                    RELEASE_EDGES_PENDING.fetch_add(1, core::sync::atomic::Ordering::Release);
                    // DRAGGLIDE — and it goes AHEAD of its own lift motion (see
                    // [`RELEASE_EDGE_REORDERED`]). The producer's own answer first; the heuristic
                    // only when there is no producer to ask.
                    let adjacent = match lift {
                        LiftHint::Paired => true,
                        LiftHint::NoLift => false,
                        LiftHint::Unknown => {
                            MOTION_SEQ.load(Relaxed) == seq.wrapping_sub(1)
                                && crate::arch::ms().wrapping_sub(MOTION_MS.load(Relaxed))
                                    <= LIFT_ADJACENCY_MS
                        }
                    };
                    // The SHAPE test is the last word in every case, including `Paired`: it is what
                    // stops a Button-behind-Button (a secondary release landing between a primary
                    // press and its release) from being swapped, and what keeps the `Unknown`
                    // sequence comparison honest before any motion has ever been pushed
                    // (`MOTION_SEQ` still 0, when it can match by accident).
                    let swapped = adjacent && q.swap_release_ahead_of_lift();
                    RELEASE_EDGE_REORDERED
                        .store(swapped, core::sync::atomic::Ordering::Release);
                }
            } else if prev & 0x01 == 0 && mask & 0x01 != 0 {
                // A primary PRESS opens a new gesture: whatever release was still counted belongs to
                // a gesture that is over, and carrying it forward would hold the next drag for the
                // whole grace.
                RELEASE_EDGES_PENDING.store(0, core::sync::atomic::Ordering::Release);
                RELEASE_EDGE_REORDERED.store(false, core::sync::atomic::Ordering::Release);
            }
        }
        stored
    };
    if !stored {
        if is_ptr {
            EVQ_DROP_PTR.fetch_add(1, Relaxed);
        } else if is_key {
            EVQ_DROP_KEY.fetch_add(1, Relaxed);
        } else if is_act {
            // APPCLIP — a chord the ring was too full to take. It is its OWN term and not a warning
            // in passing: a dropped action is a `⌘V` the operator pressed and the machine lost, and
            // unlike a dropped motion there is no later report that carries the same intent again.
            EVQ_ACT_DROP.fetch_add(1, Relaxed);
        }
    }
    // R0 / rtwit — input→present proxy: stamp the arrival of this input at the enqueue funnel. Only
    // the FIRST input since the last composite claims the pending slot, so `in2present` reports the
    // age of the OLDEST un-presented input. A no-op inline shim when `rtwit` is off. This is the
    // single enqueue chokepoint (`push_event` and `push_pointer_report` both land here).
    if stored {
        crate::rtwit::note_input_enqueued(); crate::video::lag::on_enqueue(&event); // GLASSLAG M1 (B370): the [lag] timing starts at the enqueue funnel (same-line fold).
    }
    stored
}

pub fn push_event(event: Event) { if let Event::Action(a) = event { if a.is_brightness() { return; } } // XHCIMEDIA (B438): a brightness Action is DROPPED here — `video::fnrow::fn_row_usage` stepped it on the raw usage, from both pumps. BRIGHTKEYS — backlight keys are consumed HERE (never queued): one seam for the xHCI and EHCI decoders. ⚠ SAME-LINE fold, line-neutral.
    crate::arch::without_interrupts(|| {
        let mut q = EVENT_QUEUE.lock();
        // R0 / rtwit — EVENT_QUEUE max-hold. Declared AFTER the guard so it drops FIRST (just before
        // release), timing the acquire→release critical section (the push plus the DRAGGLIDE reorder
        // under `push_locked`). No-op inline shim when `rtwit` is off; no change to lock semantics.
        let _evh = crate::rtwit::hold(crate::rtwit::Lock::Evq);
        // PTRDEAD — `coalesce: false`. This is the generic seam (selftests, synthesisers, any
        // producer that is not a decoded pointer report); it keeps the exact one-event-one-slot shape
        // it had before the fold existed, so no fixture's event count moves.
        push_locked(&mut q, event, LiftHint::Unknown, false);
    });
}

/// DRAGGLIDE — **push ONE HID pointer report as ONE thing.**
///
/// Every pointer decode site in this kernel produces at most two events from a single report: the
/// report's dx/dy (only when nonzero) and a `Button` (only on a mask change). Pushed separately they
/// are two independent trips through the ring lock, and the reorder that must put a release edge in
/// front of its own lift then has to INFER that the two belong together. That inference is not sound
/// on this machine: the rMBP runs an EHCI trackpad and an xHCI port as concurrent producers, so a
/// foreign `Mouse` from the other controller can land in the gap microseconds apart — inside any
/// time window worth having — and the swap fires on the WRONG entry, hoisting the real lift AHEAD of
/// the edge where the drag tail's lead branch steers the window by it. That is the ~1px DRAGSETTLE
/// removed, returning with `swap=1` reporting success.
///
/// So the pairing is made at the decode site, where it is a fact rather than a guess, and this is
/// the seam that carries it: one lock, both events, [`LiftHint::Paired`] for the button. A report
/// with no motion of its own passes `motion: None` and the button is judged [`LiftHint::NoLift`] —
/// equally a fact, and the case a heuristic gets WRONG in the other direction (it would hoist the
/// edge over the previous report's motion and end the drag a report early).
///
/// `wmdirect_selftest` drives this same function for the same reason, one layer up: it asserts an
/// EXACT resting coordinate, and a consumer popping the lift out of the gap made it read the very
/// ~1px it exists to forbid — measured at one run in 25 of the wc QEMU gate before this landed.
pub fn push_pointer_report(motion: Option<Event>, button: Option<Event>) {
    match (motion, button) {
        (None, None) => {}
        // PTRDEAD — a motion-ONLY report is the one shape that may FOLD into a queued relative
        // motion. Nothing is behind it that a later edge has to be told apart from it, so summing it
        // into the entry in front changes neither order nor total travel — and it is the shape the
        // pad emits between the edges of a gesture, i.e. the whole backlog.
        (Some(m), None) => crate::arch::without_interrupts(|| {
            let mut q = EVENT_QUEUE.lock();
            // R0 / rtwit — EVENT_QUEUE max-hold (see `push_event`).
            let _evh = crate::rtwit::hold(crate::rtwit::Lock::Evq);
            push_locked(&mut q, m, LiftHint::Unknown, true);
        }),
        (None, Some(b)) => crate::arch::without_interrupts(|| {
            let mut q = EVENT_QUEUE.lock();
            // R0 / rtwit — EVENT_QUEUE max-hold (see `push_event`).
            let _evh = crate::rtwit::hold(crate::rtwit::Lock::Evq);
            push_locked(&mut q, b, LiftHint::NoLift, false);
        }),
        (Some(m), Some(b)) => crate::arch::without_interrupts(|| {
            let mut q = EVENT_QUEUE.lock();
            // R0 / rtwit — EVENT_QUEUE max-hold (see `push_event`).
            let _evh = crate::rtwit::hold(crate::rtwit::Lock::Evq);
            // A lift the ring DROPPED is not behind the edge, so the pairing claim dies with it.
            //
            // PTRDEAD — `coalesce: false`, and it is load-bearing. This motion is the release
            // report's own LIFT, and the reorder below is about to put the edge in FRONT of it
            // precisely so the lift cannot steer. Folded into an earlier motion the two would be one
            // entry, and hoisting the edge over it would carry pre-release hand travel behind the
            // edge as well — the drag would end short, which is the glide DRAGGLIDE removed.
            let hint = if push_locked(&mut q, m, LiftHint::Unknown, false) {
                LiftHint::Paired
            } else {
                LiftHint::NoLift
            };
            push_locked(&mut q, b, hint, false);
        }),
    }
}

// =================================================================================================
// WHEEL — the scroll-wheel census
// =================================================================================================
//
// The wheel byte was decoded nowhere in this OS until this arc: every HID pointer decoder read
// `[buttons, dx, dy]` and left byte 3 on the floor, so `pal::Event` had no wheel variant, `una-abi`
// had no `INPUT_EV_WHEEL`, and no ring-3 program could be sent a scroll no matter how it asked.
// Adding the decode is cheap; PROVING it end to end is not, because the three ways a wheel report
// can die are all silent and all look identical from the outside (nothing scrolls):
//
//   1. the byte is never decoded — a 3-byte report, or a pointer that never took the relative path;
//   2. the delta is decoded but nothing is focused, so the router has no ring to put it in;
//   3. the delta is decoded and routed, and the APP ignores it.
//
// These three counters separate those cases at a glance. They are plain relaxed atomics on a path
// that already does MMIO and DMA, bumped only when a wheel is actually in play (`note_decoded` is
// called for nonzero deltas only), so an idle boot and a boot with no wheel at all pay nothing. The
// PRINTING is knob-gated at the call site (`desktop_firmware`); the COUNTING is unconditional, so a metal
// capture can read the census from any build that can reach a witness.

/// Nonzero wheel deltas decoded out of HID pointer reports since boot.
static WHEEL_DECODED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// Wheel events the router successfully queued into a focused EL0 app's input ring.
static WHEEL_ROUTED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// Wheel events that reached a router seam with NO EL0 app focused (or a full ring) and were
/// dropped. Case (2) above: the decode works, the delivery has nowhere to go.
static WHEEL_NO_FOCUS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// The most recent nonzero delta, sign preserved — so the witness can show DIRECTION, not just that
/// something moved. Stored as i32 because there is no `AtomicI8`.
static WHEEL_LAST: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);

/// Record one nonzero wheel delta decoded from a HID report. Called by the HID decoders, from the
/// interrupt-service path — lock-free and safe from any context.
pub fn wheel_note_decoded(delta: i8) {
    use core::sync::atomic::Ordering::Relaxed;
    WHEEL_DECODED.fetch_add(1, Relaxed);
    WHEEL_LAST.store(delta as i32, Relaxed);
}

/// Record that a wheel event was queued into the focused app's ring.
pub fn wheel_note_routed() {
    WHEEL_ROUTED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

/// Record that a wheel event was dropped for want of a focused EL0 target.
pub fn wheel_note_no_focus() {
    WHEEL_NO_FOCUS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

/// `(decoded, routed, dropped-for-no-focus, last delta)` — the `[wheel1]` census.
pub fn wheel_census() -> (u32, u32, u32, i32) {
    use core::sync::atomic::Ordering::Relaxed;
    (
        WHEEL_DECODED.load(Relaxed),
        WHEEL_ROUTED.load(Relaxed),
        WHEEL_NO_FOCUS.load(Relaxed),
        WHEEL_LAST.load(Relaxed),
    )
}

/// UVUG-6 — live EVENT_QUEUE occupancy, read by the host-side typematic backpressure guard so a synthesised
/// key repeat is never injected while the ring is past half full (a stuck/phantom repeat must not be able to
/// starve real HID edges — the self-sustaining wedge symptom).
pub fn event_queue_depth() -> usize {
    crate::arch::without_interrupts(|| EVENT_QUEUE.lock().len())
}

/// UVUG-5 — monotonically bumped every time a HID keyboard slot is torn down (a detach / disconnect /
/// enumeration-recovery teardown), read by the host-side typematic tracker so it can drop a held key that
/// will NEVER see its `Event::KeyUp`. A boot keyboard under `SET_IDLE(0)` sends one press and no further
/// reports until release, so if the device is UNPLUGGED mid-hold there is no release edge — without this the
/// typematic synthesiser would inject `Event::Key` forever at the repeat rate. The xHCI teardown chokepoint
/// (`Slot::reset_soft_state`) bumps this for any slot that was a keyboard; the consumer clears its state when
/// the generation advances. Arch-neutral (a plain counter); harmless on targets with no typematic consumer.
static KEYBOARD_DETACH_GEN: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Record that a HID keyboard slot was torn down (see [`KEYBOARD_DETACH_GEN`]). Called from the xHCI slot
/// teardown path; idempotent and lock-free, safe from any context.
pub fn note_keyboard_detached() {
    KEYBOARD_DETACH_GEN.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

/// The current keyboard-detach generation. The host-side typematic tracker compares this against the value it
/// last observed and, on a change, drops any held key (whose `KeyUp` a detach guarantees will never arrive).
pub fn keyboard_detach_gen() -> u64 {
    KEYBOARD_DETACH_GEN.load(core::sync::atomic::Ordering::Relaxed)
}

// --- UVUG-6: host-side typematic key-repeat tracker (HID-report-level) ---
//
// UVUG-5 synthesised a held key's repeat by tracking Key/KeyUp edges as they were DRAINED out of EVENT_QUEUE.
// That was the hole behind the P51 boot wedge: `EventQueue::push` silently DROPS on a full ring, so a `KeyUp`
// pushed while the 64-slot queue was saturated was never enqueued — hence never drained, never observed. The
// tracker then held the key forever and injected `Event::Key` every RATE_MS, which kept the queue full, which
// dropped every subsequent real edge (including new keys and their releases): a self-sustaining wedge that
// exactly matches the capture (keyboard events stop, no detach, key repeat broken).
//
// UVUG-6 moves the observation to the HID REPORT level, BEFORE any EVENT_QUEUE push. The xHCI HID decode calls
// `typematic_note_report` once per keyboard report with the newest press and the FULL currently-held ascii set.
// A release is now learned by the armed key being ABSENT from the latest report's held set — a fact that can
// never be dropped by the queue. Three independent safety layers close every remaining miss class:
//   1. report-level release: armed key not in `held` -> disarm (covers a dropped/missed KeyUp on the queue);
//   2. keyboard-detach generation (UVUG-5): an unplug mid-hold never sends a release report -> disarm;
//   3. positive liveness: no HID report from the keyboard for ~1 s while a key is still "held" -> disarm
//      (covers a release report that never reached the decode at all, or a wedged endpoint).
// Plus a backpressure guard: `typematic_tick` refuses to inject while EVENT_QUEUE is past half full, so even a
// momentarily-stuck repeat can never saturate the ring and starve real input.
//
// State lives HERE (the kernel lib) rather than in the `main` binary so the xHCI decode — which is in the lib
// and cannot call into `main` — can feed it directly at the report level. `main`'s pump calls `typematic_tick`.
//
// UVUG-9 — LIVENESS IS NOW EVIDENCE-GATED (the ~10-repeat stop, P54b metal fact 3).
//
// UVUG-6 flagged this exact failure as a "benign, self-correcting degradation" and shipped it. P54b measured
// it: holding a key at the shell repeated about ten times and then stopped dead. That is layer 3 firing on a
// perfectly healthy keyboard, and the arithmetic matches the constants precisely — a strict SET_IDLE(0) boot
// keyboard sends ONE report on the press and then nothing at all while the key is held still, so
// `LAST_REPORT_MS` freezes at the press. Repeats begin at `DELAY_MS` (400 ms) and run every `RATE_MS` (40 ms)
// until `now - last > LIVENESS_MS` (1000 ms) disarms the key: the window is 400..1000 ms, i.e. ~15 repeats,
// and shorter once the press report's own latency is counted. "About ten, then it stops" is not a mystery
// symptom; it is this guard's designed behaviour meeting hardware the guard was never valid for.
//
// The flaw is that layer 3 infers "the keyboard is wedged" from silence, on a device class whose CORRECT
// behaviour under SET_IDLE(0) is silence. Silence carries no information here, so the guard cannot be sound.
//
// Fix: only trust silence from a keyboard that has DEMONSTRATED it does not stay silent. `typematic_note_report`
// sets `STREAMS_WHILE_HELD` when it sees a report that is not a fresh press while the armed key is still down —
// positive proof that this device re-reports during a hold, which is exactly the P51-class hardware layer 3 was
// written for. With that evidence the 1 s window applies unchanged and the P51 wedge stays shut. Without it,
// silence is expected and the bound becomes `HOLD_MAX_MS`, a coarse backstop that still keeps the catastrophic
// case finite while letting a held key repeat for as long as anyone actually holds one.
//
// Layers 1 and 2 are untouched and are the real release paths for a SET_IDLE(0) keyboard: the release EDGE does
// produce a report (that is what ends a hold), layer 1 reads it directly from the report's held set, and a
// mid-hold unplug is layer 2's. Layer 3 only ever covered the residue where a release report never reaches the
// decode at all — and the backpressure guard independently prevents a stuck repeat from starving real input in
// the meantime. The evidence gate is cleared on a keyboard detach, so a swapped device re-earns its own verdict.
//
// PAL-TYPEMATIC — CHAIN B CLOSED: THE LAPSE NOW RE-ARMS, AND THE VERDICT IS SCOPED TO ITS HOLD.
//
// KEYSTAT (audit arc, commit 3b5cd2e5) traced the surviving "key repeat times out" report to two predicates in
// this file and specified the repair for whoever owned `pal.rs`. Both halves land here, verbatim to that spec.
//
//   1. THE LAPSE DID NOT RE-ARM. Every disarm above stores `KEY_P1 = 0`, and the ONLY writer that puts a key
//      back is the PRESS-edge arm at the bottom of `typematic_note_report` (`newest_press != 0`). So a report
//      that positively proves the key is STILL HELD — `held.contains(&k)`, the strongest evidence the tracker
//      ever receives — could not restart the repeat: the operator had to lift and re-press. The liveness guard
//      disarmed on SILENCE and then ignored the very evidence that refuted its own inference. Fixed: a lapse
//      parks the key in `LAPSED_P1` instead of forgetting it, and the next report whose held set still contains
//      it re-arms at `DELAY_MS` (a fresh initial delay, so a re-arm feels like the hold it is and cannot
//      free-run). A report WITHOUT the key clears the parked slot — a real release ends the hold for good, and
//      layers 1/2 keep their absolute authority: detach and release both clear `LAPSED_P1` outright, so this
//      can never resurrect the P51 stuck-repeat wedge.
//
//   2. THE STREAMING VERDICT WAS BOOT-WIDE. `STREAMS_WHILE_HELD` latched on the first hold that produced
//      `IDLE_RUN_TO_LATCH` idle re-reports and was STICKY until detach, so ONE streaming hold imposed the tight
//      `LIVENESS_MS` window on EVERY later hold of that boot — including holds during which the device happens
//      not to re-report at all, which then stopped after ~15 repeats, SILENTLY (the tight window's disarm is
//      deliberately quiet, so it is indistinguishable at the bench from the ~10-repeat stop UVUG-9 exists to
//      have removed). Fixed: the verdict is scoped to the hold that earned it. A report with an EMPTY held set
//      is the end of the hold, and it clears the verdict and its evidence. The P51 protection is not weakened:
//      a genuinely streaming keyboard re-earns the latch within `IDLE_RUN_TO_LATCH` report periods (tens of ms
//      at any real polling interval), i.e. long before `DELAY_MS` has even elapsed and the first repeat is due.
//
// Witness (`[keystat]`): a re-arm names itself for the first few per hold, and every hold that produced repeats
// closes with one rollup line — repeats, re-arms, and which window was in force. Bounded by human key holds.
//
// ── KEYREPEAT-X86 (Boot AL): THE TRACKER IS NOW COMPILED ON x86 TOO ────────────────────────────────
//
// Peter, at the bench on Boot AL: *"so far so good with keys except no key repeat."* Everything else the
// GR21 EHCI arc landed passes on metal — caps lock, Ctrl+letter, no stuck keys, kill works — and repeat is
// the one thing that does not, because on x86 the ONLY keyboard the operator can reach is the rMBP's
// INTERNAL one, which is an EHCI device decoded by `drivers/ehci`, and this module was
// `#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]`. The EHCI decoder therefore had no host
// repeat available to it at all and said so in its own doc block ("repeat on this arch is the DEVICE's,
// carried by the re-reported level"). Metal refutes the premise that sentence rests on: the device does
// NOT re-report a key held still — no SET_IDLE is sent on that path, and the keyboard's default idle
// behaviour is report-on-change — so "the device's" repeat is no repeat.
//
// The cfg is widened to `x86_64 + ehcihid` rather than a second implementation being written, because this
// tracker was PURPOSE-BUILT for exactly this hardware behaviour. Its whole design premise (UVUG-6/UVUG-9)
// is a keyboard that goes SILENT while a key is held: report-level arm/disarm so no dropped `KeyUp` can
// strand a hold (P51), an evidence-gated liveness window so silence is never misread as a wedge (the
// ~10-repeat stop), and a detach layer for the hold that ends by unplug. Every one of those wedge classes
// is already cured here, on metal, on the Pi. A private x86 copy would re-open all of them.
//
// WHAT DOES NOT CHANGE. On aarch64 the predicate below is still satisfied by the same arm it always was,
// the module's contents are untouched, and no aarch64 call site moves — so aarch64 codegen is unaffected.
// The x86 wiring is entirely outside this file: `drivers/ehci` feeds `typematic_note_report` from
// `decode_boot_keyboard` and `note_keyboard_detached` from `flush_held_releases`, and `main`'s x86 pump
// loops call `typematic_tick` exactly where the aarch64 pump does — before the drain, so a synthesised
// repeat rides the SAME EVENT_QUEUE routing (asid focus, compositor, shell) a real press takes, and the
// backpressure guard still refuses to inject past a half-full ring.
#[cfg(any(
    all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra")),
    all(target_arch = "x86_64", feature = "ehcihid")
))]
mod typematic {
    use core::sync::atomic::{AtomicU32, AtomicU64};
    /// The key TOKEN eligible to repeat, +1 (0 = none): an ascii byte, or `TYPEMATIC_CHAR | c` (CHARREPEAT). Newest wins.
    pub(super) static KEY_P1: AtomicU32 = AtomicU32::new(0);
    /// `ms()` at which the next repeat is due.
    pub(super) static NEXT_MS: AtomicU64 = AtomicU64::new(0);
    /// `ms()` of the most recent HID keyboard report seen (0 = none yet) — the liveness signal.
    pub(super) static LAST_REPORT_MS: AtomicU64 = AtomicU64::new(0);
    /// Last `keyboard_detach_gen()` folded by `typematic_tick`; an advance means an unplug -> drop held key.
    pub(super) static SEEN_DETACH_GEN: AtomicU64 = AtomicU64::new(0);
    /// Hold time before the FIRST synthesised repeat (~desktop feel; a tap never repeats).
    pub(super) const DELAY_MS: u64 = 400;
    /// Repeat period once repeating (~25 chars/s).
    pub(super) const RATE_MS: u64 = 40;
    /// Liveness window for a keyboard PROVEN to re-report during a hold (see `STREAMS_WHILE_HELD`): silence
    /// this long from such a device is genuinely anomalous -> drop the held key.
    pub(super) const LIVENESS_MS: u64 = 1000;
    /// UVUG-9 — the backstop window for a keyboard that has NOT proven it re-reports during a hold (a strict
    /// `SET_IDLE(0)` device, whose correct behaviour is total silence while a key is held still). Silence says
    /// nothing about health there, so it cannot be read as a wedge; this bound exists only so the pathological
    /// case stays finite. Thirty seconds is far longer than any real key hold and far shorter than forever.
    pub(super) const HOLD_MAX_MS: u64 = 30_000;
    /// UVUG-9 — sticky evidence that THIS keyboard emits genuine IDLE RE-REPORTS while a key is held down
    /// (0 = not yet observed, 1 = observed). Cleared on a keyboard detach so a newly attached device re-earns
    /// the verdict. See `typematic_note_report` for why the test is "held set byte-identical to the previous
    /// report" and not merely "no press edge".
    pub(super) static STREAMS_WHILE_HELD: AtomicU32 = AtomicU32::new(0);
    /// UVUG-9 — the PREVIOUS report's held-ascii set, packed (see `pack_held`), so an idle re-report can be
    /// told apart from a report that merely carried no PRESS edge. Bit 63 marks the value valid (no previous
    /// report yet == 0). Cleared on detach alongside the verdict it feeds.
    pub(super) static PREV_HELD: AtomicU64 = AtomicU64::new(0);
    /// UVUG-9 — how many CONSECUTIVE reports have arrived with the held set unchanged and no press edge. Reset
    /// by any change to the held set. See `IDLE_RUN_TO_LATCH`.
    pub(super) static IDLE_RUN: AtomicU32 = AtomicU32::new(0);
    /// UVUG-9 — consecutive unchanged-held reports required before believing this keyboard idle-re-reports.
    ///
    /// One such report is not proof, and the residual case the byte-identical test alone cannot see is a key
    /// that maps to ascii 0 (F-keys, and anything else absent from `HID_SCANCODE_TO_ASCII`) being tapped while
    /// another key is held: the ascii projection this function receives discards the very keycode that changed,
    /// so press and release both look like unchanged-held reports. Closing that properly would mean feeding the
    /// tracker raw KEYCODES, which is a `drivers::xhci` signature change and outside this arc's lane. A run
    /// threshold closes it from this side instead: a tap yields two such reports, whereas a keyboard that truly
    /// idle-re-reports produces them continuously for as long as the key is held. Four is comfortably above a
    /// tap (or a double-tap) and is reached within a few report periods of a genuine hold.
    pub(super) const IDLE_RUN_TO_LATCH: u32 = 4;

    // --- PAL-TYPEMATIC: the re-arm slot and the hold accounting ---

    /// PAL-TYPEMATIC — the key a LIVENESS/BACKSTOP lapse disarmed, +1 (0 = none parked). Not a second armed
    /// slot: nothing repeats off it. It exists so the next report can be asked the one question the old code
    /// never asked — "is that key STILL down?" — and re-arm if the answer is yes. Cleared by a report that
    /// does not contain it (a real release), by a fresh press, and by a detach.
    pub(super) static LAPSED_P1: AtomicU32 = AtomicU32::new(0);
    /// PAL-TYPEMATIC — the key the CURRENT hold is about, +1, kept for the hold-end rollup line (the armed
    /// slot is already 0 by the time the release report is being processed).
    pub(super) static HOLD_KEY: AtomicU32 = AtomicU32::new(0);
    /// PAL-TYPEMATIC — repeats emitted during the current hold (rollup, then reset at hold end).
    pub(super) static HOLD_REPEATS: AtomicU32 = AtomicU32::new(0);
    /// PAL-TYPEMATIC — lapse re-arms during the current hold (rollup, then reset at hold end). A non-zero
    /// value is the bench-visible proof that chain B fired AND was recovered from, rather than ending the hold.
    pub(super) static HOLD_REARMS: AtomicU32 = AtomicU32::new(0);
    /// PAL-TYPEMATIC — boot totals, carried on every rollup so a single line answers "is repeat flowing at all".
    pub(super) static BOOT_REPEATS: AtomicU64 = AtomicU64::new(0);
    pub(super) static BOOT_REARMS: AtomicU64 = AtomicU64::new(0);
    /// PAL-TYPEMATIC — how many re-arms name themselves per hold before the rollup takes over. A pathological
    /// device could re-arm on every report; the serial line must not become the new backpressure.
    pub(super) const REARM_LOG_MAX: u32 = 3;
}

/// UVUG-9 — pack a held-ascii set into one word for exact comparison against the previous report: bit 63 =
/// valid, bits 56..62 = length, bytes 0..5 = the set in report order. A HID boot report carries at most six
/// keycodes, so nothing is lost. Order-sensitive by design: a reordered set compares unequal, which only ever
/// costs a missed latch (the safe direction — the conservative `HOLD_MAX_MS` window stays in force).
#[cfg(any(
    all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra")),
    all(target_arch = "x86_64", feature = "ehcihid")
))]
fn pack_held(held: &[u32]) -> u64 {
    let n = held.len().min(6);
    let mut v: u64 = (1 << 63) | ((n as u64) << 56);
    for (i, &t) in held.iter().take(n).enumerate() {
        let b = if t & TYPEMATIC_CHAR != 0 { 0x80 | ((t ^ (t >> 7) ^ (t >> 14)) & 0x7F) } else { t & 0xFF }; v |= (b as u64) << (i * 8); // CHARREPEAT: a char token folds to one byte (equality only)
    }
    v
}

/// UVUG-6 — feed the typematic tracker one HID keyboard report at the REPORT LEVEL (before any EVENT_QUEUE
/// push). `newest_press` is an ascii that went down THIS report (0 = none); `held` is every ascii currently
/// down. Observing releases here (armed key absent from `held`) rather than from the drained event stream is
/// what closes the UVUG-5 dropped-`KeyUp` hole. A synthesised repeat never comes through here (it is not a HID
/// report), so the initial delay is honoured exactly once per physical press.
#[cfg(any(
    all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra")),
    all(target_arch = "x86_64", feature = "ehcihid")
))]
pub fn typematic_note_keys(newest_press: u32, held: &[u32]) { // CHARREPEAT: tokens (`typematic_char_key`); the u8 `typematic_note_report` is the file-tail wrapper
    use core::sync::atomic::Ordering;
    let now = crate::arch::ms();
    typematic::LAST_REPORT_MS.store(now.max(1), Ordering::Relaxed);
    // Report-level release: if the currently-armed key is not in this report's held set, it was released
    // (or was never really held) — disarm. This is the primary, queue-independent release path.
    // UVUG-9: snapshot this report's held set and the previous one, for the idle-re-report test below.
    let cur_packed = pack_held(held);
    let prev_packed = typematic::PREV_HELD.swap(cur_packed, Ordering::Relaxed);
    // UVUG-9: maintain the consecutive-idle-re-report run. Any press edge, or any change to the held set,
    // means this report carried real user action and breaks the run.
    let idle_report = newest_press == 0 && prev_packed == cur_packed;
    let idle_run = if idle_report {
        typematic::IDLE_RUN.fetch_add(1, Ordering::Relaxed) + 1
    } else {
        typematic::IDLE_RUN.store(0, Ordering::Relaxed);
        0
    };
    // PAL-TYPEMATIC (2) — the HOLD ENDED. An empty held set is the unambiguous "nothing is down any more",
    // and it is where the streaming verdict earned by THIS hold expires. Boot-wide stickiness is what let one
    // streaming hold impose the 1 s window on every later hold of the boot; scoping it here means a keyboard
    // that re-reports only sometimes gets the conservative backstop on the holds where it does not, instead of
    // a silent stop after ~15 repeats. A device that really does stream re-earns the latch within
    // `IDLE_RUN_TO_LATCH` report periods — well inside `DELAY_MS`, i.e. before the first repeat is even due —
    // so the P51 wedge guard is armed by the time there is anything for it to guard.
    if held.is_empty() {
        // Rollup FIRST: its `window=` field reads `STREAMS_WHILE_HELD`, and it must report the window that was
        // actually in force during the hold being closed, not the cleared one the next hold will start from.
        typematic_hold_rollup();
        typematic::STREAMS_WHILE_HELD.store(0, Ordering::Relaxed);
        typematic::IDLE_RUN.store(0, Ordering::Relaxed);
        typematic::LAPSED_P1.store(0, Ordering::Relaxed);
    }
    let kp1 = typematic::KEY_P1.load(Ordering::Relaxed);
    if kp1 != 0 {
        let k = kp1 - 1;
        if !held.contains(&k) {
            typematic::KEY_P1.store(0, Ordering::Relaxed);
        } else if idle_run >= typematic::IDLE_RUN_TO_LATCH {
            // UVUG-9: a TRUE IDLE RE-REPORT — the armed key is still down and this report's held set is
            // byte-identical to the previous one, so the report carried no press edge AND no release edge. It
            // conveys nothing except that the keyboard is still talking, which is precisely the evidence
            // `LIVENESS_MS` (silence == wedge) needs to be a sound inference. Sticky until the device detaches.
            //
            // "No PRESS edge" alone would NOT have been sound, and the difference is the whole point: it also
            // matches (a) a two-key rollover RELEASE (press a, press b, release a — no press edge, armed b
            // still held) and (b) tapping any key that maps to ascii 0, e.g. an F-key, while holding. Both are
            // ordinary things a strict `SET_IDLE(0)` keyboard does, and either one latching just once would
            // re-impose the 1 s window for the rest of the boot — resurrecting the exact ~10-repeat stop this
            // arc exists to remove. Requiring the held set to be UNCHANGED excludes (a) outright: a rollover
            // release shrinks the set. It does NOT by itself exclude (b) — the ascii projection this function
            // receives has already discarded the non-ascii keycode, so its press and release both arrive as
            // unchanged-held reports — which is what `IDLE_RUN_TO_LATCH` is for.
            typematic::STREAMS_WHILE_HELD.store(1, Ordering::Relaxed);
        }
    } else {
        // PAL-TYPEMATIC (1) — THE RE-ARM. Nothing is armed, but a lapse may have parked a key here. This
        // report carries the exact evidence the lapse's inference lacked: if the parked key is still in the
        // held set, the keyboard was never wedged and the operator never let go, so the repeat resumes. If it
        // is absent the hold is genuinely over and the slot is dropped — a release always wins, which is why
        // this cannot reopen the P51 hole (an armed key whose release is missed is layer 1/2's problem, and
        // both of those clear `LAPSED_P1` too).
        let lapsed = typematic::LAPSED_P1.load(Ordering::Relaxed);
        if lapsed != 0 {
            let k = lapsed - 1;
            if held.contains(&k) {
                typematic::KEY_P1.store(lapsed, Ordering::Relaxed);
                // A fresh initial delay, not the repeat rate: the re-arm re-enters the hold at its start, so a
                // device re-reporting faster than `DELAY_MS` can never turn re-arming into a free-running spew.
                typematic::NEXT_MS.store(now.wrapping_add(typematic::DELAY_MS), Ordering::Relaxed);
                let n = typematic::HOLD_REARMS.fetch_add(1, Ordering::Relaxed) + 1;
                typematic::BOOT_REARMS.fetch_add(1, Ordering::Relaxed);
                if n <= typematic::REARM_LOG_MAX {
                    serial_println!(
                        "[keystat] typematic re-arm — key={} still held after a liveness lapse; repeat resumed at delay={}ms (hold re-arms={} boot re-arms={})",
                        typematic_token_class(k), // CONSOLEFIX M3: a class, never the key
                        typematic::DELAY_MS,
                        n,
                        typematic::BOOT_REARMS.load(Ordering::Relaxed)
                    );
                }
            } else {
                typematic::LAPSED_P1.store(0, Ordering::Relaxed);
            }
        }
    }
    // Arm the newest press (newest-wins typematic) and (re)start the initial delay.
    if newest_press != 0 {
        typematic::KEY_P1.store(newest_press + 1, Ordering::Relaxed);
        typematic::NEXT_MS.store(now.wrapping_add(typematic::DELAY_MS), Ordering::Relaxed);
        // A press supersedes any parked lapse (newest-wins), and names the hold for the rollup.
        typematic::LAPSED_P1.store(0, Ordering::Relaxed);
        typematic::HOLD_KEY.store(newest_press + 1, Ordering::Relaxed);
    }
}

/// PAL-TYPEMATIC — close out a hold: if it produced anything, say so in one line, then reset the per-hold
/// counters. Called on the report that ends the hold (empty held set) and on a detach, so a hold that ends by
/// unplug is accounted exactly like one that ends by release. Silent for a hold that never repeated (a tap),
/// which is the overwhelming majority of key presses.
#[cfg(any(
    all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra")),
    all(target_arch = "x86_64", feature = "ehcihid")
))]
fn typematic_hold_rollup() {
    use core::sync::atomic::Ordering;
    let repeats = typematic::HOLD_REPEATS.swap(0, Ordering::Relaxed);
    let rearms = typematic::HOLD_REARMS.swap(0, Ordering::Relaxed);
    let key = typematic::HOLD_KEY.swap(0, Ordering::Relaxed);
    if repeats == 0 && rearms == 0 {
        return;
    }
    serial_println!(
        "[keystat] typematic hold end — key={} repeats={} re-arms={} window={}ms (boot: repeats={} re-arms={})",
        typematic_token_class(key.wrapping_sub(1)), // CONSOLEFIX M3
        repeats,
        rearms,
        if typematic::STREAMS_WHILE_HELD.load(Ordering::Relaxed) != 0 {
            typematic::LIVENESS_MS
        } else {
            typematic::HOLD_MAX_MS
        },
        typematic::BOOT_REPEATS.load(Ordering::Relaxed),
        typematic::BOOT_REARMS.load(Ordering::Relaxed)
    );
}

/// PAL-TYPEMATIC — the ONE place a liveness/backstop lapse disarms a hold (`typematic_tick`'s layer-3 arm and
/// the selftest's forced-lapse aid both go through it). Clears the armed slot and PARKS the key, so the next
/// report that still contains it re-arms instead of the operator having to lift and re-press.
#[cfg(any(
    all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra")),
    all(target_arch = "x86_64", feature = "ehcihid")
))]
fn typematic_lapse_disarm(k: u32) {
    use core::sync::atomic::Ordering;
    typematic::KEY_P1.store(0, Ordering::Relaxed);
    typematic::LAPSED_P1.store(k + 1, Ordering::Relaxed);
}

/// UVUG-6 — if a held key's repeat is due, return its event (CHARREPEAT: `Key(b)`, or `Char(c)` for a char token) and schedule the next one. Returns `None` when no
/// key is held, the repeat is not yet due, the keyboard detached, liveness lapsed, or EVENT_QUEUE is past half
/// full. Called once per USB pump pass, BEFORE the drain, by the host pump in `main`.
#[cfg(any(
    all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra")),
    all(target_arch = "x86_64", feature = "ehcihid")
))]
pub fn typematic_tick() -> Option<Event> {
    use core::sync::atomic::Ordering;
    // (2) detach guard: a keyboard unplugged mid-hold never sends its release report.
    let dg = keyboard_detach_gen();
    if typematic::SEEN_DETACH_GEN.swap(dg, Ordering::Relaxed) != dg {
        typematic::KEY_P1.store(0, Ordering::Relaxed);
        // UVUG-9: the streaming verdict belongs to the DEVICE, not the boot — a detach means the next report
        // may come from different hardware, which must earn its own verdict rather than inherit this one. The
        // evidence it was derived from goes with it, or a run straddling the detach could re-latch on a mix of
        // two keyboards' reports.
        typematic_hold_rollup(); // before the verdict is cleared — see the same ordering in `note_report`
        typematic::STREAMS_WHILE_HELD.store(0, Ordering::Relaxed);
        typematic::PREV_HELD.store(0, Ordering::Relaxed);
        typematic::IDLE_RUN.store(0, Ordering::Relaxed);
        // PAL-TYPEMATIC: a detach is layer 2 and it is ABSOLUTE — the parked lapse goes with the armed key, or
        // the next keyboard's first report could re-arm a hold that belonged to hardware no longer present.
        typematic::LAPSED_P1.store(0, Ordering::Relaxed);
        return None;
    }
    let kp1 = typematic::KEY_P1.load(Ordering::Relaxed);
    if kp1 == 0 {
        return None;
    }
    let now = crate::arch::ms();
    // (3) positive liveness, UVUG-9 evidence-gated: silence only means "wedged" on a keyboard that has PROVEN
    // it re-reports during a hold. On a strict SET_IDLE(0) device silence is the correct behaviour of a key
    // being held, and reading it as a wedge is what stopped repeat after ~10 characters on metal (P54b).
    let last = typematic::LAST_REPORT_MS.load(Ordering::Relaxed);
    let window = if typematic::STREAMS_WHILE_HELD.load(Ordering::Relaxed) != 0 {
        typematic::LIVENESS_MS
    } else {
        typematic::HOLD_MAX_MS
    };
    if last != 0 && now.wrapping_sub(last) > window && now >= last {
        // PAL-TYPEMATIC: park the key rather than forget it. Either window may be wrong about a hold that is
        // still physically in progress — that is the whole of chain B — and the cheapest possible refutation
        // is the next report's held set. `typematic_note_report` performs it.
        typematic_lapse_disarm(kp1 - 1);
        // UVUG-9: name the BACKSTOP when it is what fired. A repeat that simply stops is indistinguishable at
        // the bench from the bug this arc fixed, so the coarse 30 s bound must say so out loud — one line per
        // disarm, which is self-limiting at a minimum of `HOLD_MAX_MS` apart. The tight `LIVENESS_MS` disarm
        // stays silent: it is the ordinary, expected end of a hold on a streaming keyboard.
        if window == typematic::HOLD_MAX_MS {
            serial_println!(
                "[uvug9] typematic hold-max — key held {}s without an idle re-report from this keyboard; repeat disarmed by the BACKSTOP, not by a release (PAL-TYPEMATIC: the next report that still holds the key re-arms it)",
                typematic::HOLD_MAX_MS / 1000
            );
        }
        return None;
    }
    // backpressure guard: never inject while the ring is past half full (starvation / wedge guard).
    if event_queue_depth() > QUEUE_SIZE / 2 {
        return None;
    }
    let due = typematic::NEXT_MS.load(Ordering::Relaxed);
    // `ms()` is monotonic; guard the wrap window so a rolled clock cannot spew repeats.
    if now.wrapping_sub(due) < (1u64 << 62) && now >= due {
        typematic::NEXT_MS.store(now.wrapping_add(typematic::RATE_MS), Ordering::Relaxed);
        // PAL-TYPEMATIC witness: count every emission, per hold and for the boot. `[keystat] typematic hold
        // end` reports both, so the bench can see repeats FLOWING rather than inferring it from the screen.
        typematic::HOLD_REPEATS.fetch_add(1, Ordering::Relaxed);
        typematic::BOOT_REPEATS.fetch_add(1, Ordering::Relaxed);
        if typematic::HOLD_KEY.load(Ordering::Relaxed) == 0 {
            typematic::HOLD_KEY.store(kp1, Ordering::Relaxed);
        }
        return typematic_token_event(kp1 - 1);
    }
    None
}

/// UVUG-6 test aid — force the next repeat "due" now, so the QEMU selftest can exercise the inject/suppress
/// decision deterministically without waiting out the real delay. Not used on any boot path.
#[cfg(any(all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra")), all(target_arch = "x86_64", feature = "ehcihid")))] // ORINREPEAT (SR164): + tegra, the Orin feeds it too. CHARREPEAT: the tracker's own cfg (was aarch64+baremetal), so `tests keychars` drives it on x86 too
pub fn typematic_test_force_due() {
    use core::sync::atomic::Ordering;
    typematic::NEXT_MS.store(crate::arch::ms(), Ordering::Relaxed);
    // keep liveness satisfied so the force-due path exercises the backpressure/arm logic, not the liveness drop
    typematic::LAST_REPORT_MS.store(crate::arch::ms().max(1), Ordering::Relaxed);
}

/// UVUG-9 test aid — read the `STREAMS_WHILE_HELD` verdict, so the selftest can assert that ordinary hold-time
/// traffic (a rollover release, a non-ascii tap) does NOT latch it. Not used on any boot path.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
pub fn typematic_test_streams_latched() -> bool {
    typematic::STREAMS_WHILE_HELD.load(core::sync::atomic::Ordering::Relaxed) != 0
}

/// UVUG-9 test aid — clear all typematic tracker state so a selftest leg starts from a known baseline
/// (equivalent to a fresh keyboard, without faking a detach generation). Not used on any boot path.
#[cfg(any(all(target_arch = "aarch64", any(feature = "baremetal", feature = "tegra")), all(target_arch = "x86_64", feature = "ehcihid")))] // ORINREPEAT (SR164): + tegra, the Orin feeds it too. CHARREPEAT: the tracker's own cfg (was aarch64+baremetal), so `tests keychars` drives it on x86 too
pub fn typematic_test_reset() {
    use core::sync::atomic::Ordering;
    typematic::KEY_P1.store(0, Ordering::Relaxed);
    typematic::STREAMS_WHILE_HELD.store(0, Ordering::Relaxed);
    typematic::PREV_HELD.store(0, Ordering::Relaxed);
    typematic::IDLE_RUN.store(0, Ordering::Relaxed);
    typematic::LAST_REPORT_MS.store(0, Ordering::Relaxed);
    // PAL-TYPEMATIC: the re-arm slot and the hold accounting are tracker state too — a leg that inherited a
    // parked key from the previous leg would re-arm on a key it never pressed.
    typematic::LAPSED_P1.store(0, Ordering::Relaxed);
    typematic::HOLD_KEY.store(0, Ordering::Relaxed);
    typematic::HOLD_REPEATS.store(0, Ordering::Relaxed);
    typematic::HOLD_REARMS.store(0, Ordering::Relaxed);
}

/// PAL-TYPEMATIC test aid — the currently armed repeat key, if any. Lets the selftest assert the re-arm
/// directly (state), not only through an emitted repeat (behaviour). Not used on any boot path.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
pub fn typematic_test_armed() -> Option<u8> {
    let kp1 = typematic::KEY_P1.load(core::sync::atomic::Ordering::Relaxed);
    (kp1 != 0).then(|| (kp1 - 1) as u8)
}

/// PAL-TYPEMATIC test aid — fire the LIVENESS LAPSE on whatever is armed, through the same
/// `typematic_lapse_disarm` seam `typematic_tick`'s layer-3 arm uses. Driving the lapse by the CLOCK instead
/// would mean stalling the selftest for a real `LIVENESS_MS`/`HOLD_MAX_MS`, or putting a test hook in the
/// production window comparison — this touches neither. Not used on any boot path.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
pub fn typematic_test_force_lapse() {
    let kp1 = typematic::KEY_P1.load(core::sync::atomic::Ordering::Relaxed);
    if kp1 != 0 {
        typematic_lapse_disarm(kp1 - 1);
    }
}

/// UVUG-9 — the consecutive unchanged-held reports required to latch the streaming verdict, mirrored so the
/// selftest sizes its idle-re-report run against the real threshold rather than a magic number.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
pub const TYPEMATIC_IDLE_RUN_TO_LATCH: u32 = typematic::IDLE_RUN_TO_LATCH;

fn pop_event() -> Option<Event> {
    let ev = crate::arch::without_interrupts(|| {
        let mut q = EVENT_QUEUE.lock();
        // R0 / rtwit — EVENT_QUEUE max-hold on the DRAIN side (see `push_event`).
        let _evh = crate::rtwit::hold(crate::rtwit::Lock::Evq);
        #[cfg(all(target_arch = "x86_64", feature = "wc"))] k2p::on_pop(&q); q.pop() // K2P (B671): the consume — the oldest stamp since the last pass is claimed for the compositor (file tail). ⚠ LINE-NEUTRAL fold, code before the comment.
    });
    // APPCLIP — `Event::Action` is excluded HERE for the same reason it is excluded from the push
    // classification, and the two exclusions are one decision: the class is outside `push - drop -
    // pop` on BOTH sides, so the occupancy reading is exactly what it was before actions existed.
    // Counting the pop while the push is uncounted would drive it negative, one per chord.
    if matches!(ev, Some(e) if !matches!(e, Event::Action(_))) {
        // UVUG-10: total consumption, across EVERY consumer — the router drain, the user focus-change
        // discard, `pump_and_poll`. `push - drop - pop` is the live ring occupancy; a `pop` count far
        // above the router drain's own `[uvug9]` totals names a second consumer as the thief.
        EVQ_POP.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] let ev = match ev { Some(e) if crate::video::dimidle::gate(e) => None, o => o }; ev // DIMIDLE — idle clock + waking-key swallow at the one shared drain (same-line fold)
}

/// UVUG-10 — the RE-CIRCULATION seam: pop / re-push an event WITHOUT touching the accounting counters.
///
/// `main::pump_usb_into_gui`'s `SCREEN_APP_ACTIVE` branch does a non-destructive PEEK: it drains the ring
/// into a fixed buffer to look for a pending Button, then re-pushes every event in its original order and
/// hands the queue back to the full-screen app's own drain. That is not production and not consumption —
/// the same events go round again on the next pass, ~250×/s while a kernel app owns the panel. Counted
/// through `push_event`/`pop_event` it would inflate `push`, `pop` AND (once the ring is deep) `drop` by
/// orders of magnitude, in exactly the state where a stalled drain is the thing under suspicion — the
/// witness would manufacture its own false positive. These two functions keep the peek invisible to the
/// counters, so `push`/`pop` continue to mean "entered the pipeline once" / "left the pipeline for good".
pub fn requeue_event(event: Event) {
    crate::arch::without_interrupts(|| {
        EVENT_QUEUE.lock().push(event);
    });
}

/// WC-TAB — the THIRD outcome of the re-circulation seam: an event taken with `peek_event_uncounted` that
/// is deliberately NOT returned.
///
/// The seam was written for a strict peek: pop uncounted, re-push uncounted, nothing enters or leaves the
/// pipeline. The compositor's shell-side TAB breaks that symmetry — the TAB itself is consumed by the
/// window system, and on a real focus change the events held in the peek buffer are discarded (they are
/// out of the queue only because the peek holds them; `user_input_set_active` drains `EVENT_QUEUE` on every
/// focus change and would have taken them itself). Those events entered through `push_event` and were
/// COUNTED, so leaving them uncounted on the way out drifts `[uvug10] evq`'s `push - drop - pop`
/// occupancy permanently high — by the buffer size plus one per consumed cycle. Call this with the number
/// actually dropped so `pop` keeps meaning "left the pipeline for good".
pub fn note_uncounted_discard(count: usize) {
    if count > 0 {
        EVQ_POP.fetch_add(count as u64, core::sync::atomic::Ordering::Relaxed);
    }
}

/// The pop half of the re-circulation seam (see [`requeue_event`]). Every event taken with this MUST be
/// returned with `requeue_event` — or, if it is deliberately consumed, accounted with
/// [`note_uncounted_discard`]; otherwise the accounting silently loses it.
pub fn peek_event_uncounted() -> Option<Event> {
    crate::arch::without_interrupts(|| EVENT_QUEUE.lock().pop())
}

/// Drain one queued input event without a GUI surface. Used by the `usbdebug` boot mode to print
/// live keypresses / mouse deltas straight to the framebuffer console (the normal path consumes
/// events through `TargetPal::poll_event`).
pub fn next_event() -> Option<Event> {
    pop_event()
}

/// Pump every polled input source into the event queue, then return the next queued event.
///
/// Interactive full-screen demos (e.g. `vug`) run their own animation loop *inside* a shell
/// command, so the outer console pump — which normally polls the controllers each frame — is
/// blocked. This lets such a loop keep input flowing: it polls the USB HID controller (x86 GUI +
/// the Orin panel both deliver keyboard/mouse through xHCI) and, on aarch64, drains the UART, then
/// returns one event. The bare-metal Pi routes keys through a separate scheduled input service /
/// channel rather than this queue, so that path is unaffected here.
pub fn pump_and_poll() -> Option<Event> {
    // WEDGE-8 (F3): claim, don't lock — a Busy claim (a BOT transaction in flight elsewhere)
    // skips this poll rather than spinning on a preemptible holder; the caller polls again.
    if let Ok(mut x) = crate::drivers::xhci::claim_noted() { // QUEUESLEEP (B512): a Busy skip is stamped (`pump_wait=claim-busy`); the xhci-poll task retries it next tick
        x.poll_events(); crate::video::lag::xhci_polled(); // QUEUESLEEP (B512): the poll gap is measured
    }
    // RMBP-FIX M3 (x86 EHCI): the internal rMBP keyboard/trackpad ride the EHCI HID path, not xHCI.
    // The outer console loop services them beside the xHCI hooks, but a full-screen demo (vug/pulse)
    // runs its OWN loop inside a shell command and blocks that service — so poll the EHCI HID
    // endpoints HERE too (same call the main loops make), or the built-in keyboard can never post the
    // keystroke that exits the demo. Harmless no-op in QEMU (xHCI-only): with no EHCI HID controller
    // armed the service returns immediately. Same feature gate as the main-loop call sites.
    #[cfg(all(target_arch = "x86_64", feature = "ehcihid"))]
    crate::drivers::ehci::service_ehci_hid();
    // SERIAL-FOCUS — the UART drain splits BY SOURCE here, and this is the second of the two doors a
    // serial byte could previously walk through into the focus-routed pipeline.
    //
    // On the bare-metal Pi this arm was a genuine SECOND READER of the one PL011 RX FIFO: the
    // scheduled `input_service` task drains that FIFO continuously on another core, so a full-screen
    // kernel app calling `pump_and_poll` RACED it for every byte — the doc comment above this
    // function claimed "the bare-metal Pi routes keys through a separate scheduled input service /
    // channel rather than this queue, so that path is unaffected here", and the `cfg` never actually
    // excluded it. Whichever reader won, the byte's destination was wrong: through THIS door it
    // landed in `EVENT_QUEUE`, where it is indistinguishable from a decoded USB HID key, and the
    // `[uvug9]` routing decision in `main::pump_usb_into_gui` then hands it to
    // `route_input_to_active_el0()` whenever a focused EL0 window owns input. That is the ruling
    // working exactly as designed, on a carrier it was never meant to govern.
    //
    // So on that platform the byte still leaves the FIFO (the hardware read is unchanged, and the
    // FIFO must be drained either way) but it goes to the SHELL's serial inbox instead of into
    // `EVENT_QUEUE`. Consumed before the focus decision, it can never be routed away from the shell.
    // The cost is named rather than hidden: a full-screen KERNEL app (`vug`, `pulse`) on the Pi no
    // longer sees serial keystrokes in its own drain. It only ever saw the ones it won off
    // `input_service` in a coin toss; no QEMU gate can type (raspi4b's `-serial file:` is
    // write-only, so this arm returns nothing there and the change is inert for every gate); and the
    // exit gestures those apps document are the USB key and the click. What is gained is the thing
    // the blocker was about: a command typed over the wire while an app owns the panel lands in the
    // shell the moment that app returns, instead of being raced away or stranded.
    //
    // Every other aarch64 build (QEMU `virt` via UEFI, the Orin's tegra console) keeps `push_event`
    // untouched: there is no `input_service` on those paths, so this really is their only reader and
    // `EVENT_QUEUE` really is their shell path.
    #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
    while let Some(byte) = crate::arch::poll_input() {
        crate::arch::serial::shell_inbox::offer(byte);
    }
    #[cfg(all(target_arch = "aarch64", not(feature = "baremetal")))]
    while let Some(byte) = crate::arch::poll_input() {
        push_event(Event::Key(byte));
    }
    // GUI-WIRE: liveness heartbeat for the app-input watchdog — the active full-screen app's drain
    // loop proves it is still making progress once per pass. No-op when no app owns the screen.
    crate::gui_watchdog::note_progress();
    pop_event()
}

// --- PAL IMPLEMENTATION ---
pub struct TargetPal<'a> {
    pub surface: &'a mut Screen,
}

impl<'a> TargetPal<'a> {
    pub fn new(surface: &'a mut Screen) -> Self {
        // UI-1 evidence: announce the derived metrics once per surface bring-up so headless
        // gates can verify the scale layer on every target (x86 GUI, arm virt, Pi render
        // service, Orin panel) without a screen.
        let m = crate::ui::Metrics::panel();
        crate::bootlog_println!(
            ":: UI1: scale={} cell={}x{} line={} ::",
            m.scale,
            m.cell_w,
            m.cell_h,
            m.line_h
        );
        Self { surface }
    }

    /// VUG-FPS bandwidth witness: bytes the last `render()` (flush) copied to the framebuffer.
    pub fn last_flush_bytes(&self) -> u64 {
        self.surface.last_flush_bytes()
    }

    /// VUG-PAR witness: parallel bands the last `render()` (flush) used (1 = serial / feature-off).
    pub fn last_flush_bands(&self) -> usize {
        self.surface.last_flush_bands()
    }
}

impl<'a> GneissPal for TargetPal<'a> {
    fn draw_pixel(&mut self, x: u32, y: u32, color: u32) {
        self.surface.put_pixel(x as usize, y as usize, color);
    }

    /// CURSOR-SAVE-UNDER: back-buffer read (cached RAM; the front VRAM is never read).
    fn read_pixel(&self, x: u32, y: u32) -> Option<u32> {
        self.surface.read_back_pixel(x as usize, y as usize)
    }

    // Override the trait defaults to use the surface's bulk ops: one back-buffer fill + one
    // damage union, instead of a per-pixel loop that unions a 1x1 rect a million times.
    fn clear_screen(&mut self, color: u32) {
        self.surface.fill_screen(color);
    }

    fn draw_rect(&mut self, x: usize, y: usize, w: usize, h: usize, color: u32) {
        self.surface.fill_rect(x, y, w, h, color);
    }

    fn draw_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        self.surface.draw_line(x0, y0, x1, y1, color);
    }

    fn fill_triangle(&mut self, a: (i32, i32), b: (i32, i32), c: (i32, i32), color: u32) {
        self.surface.fill_triangle(a, b, c, color);
    }

    fn poll_event(&mut self) -> Event {
        match pop_event() {
            Some(e) => e,
            None => Event::None,
        }
    }

    /// Present the frame: flush the damaged region of the back buffer to the framebuffer.
    ///
    /// CURSOR-X86 — and, where the compositor sprite owns the pointer's pixels, bracket that flush.
    ///
    /// `Screen::flush` copies back-buffer pixels over the front framebuffer's damaged rects. The
    /// front buffer is where the sprite lives, so an unbracketed flush would both erase the arrow and
    /// invalidate its save-under — the next restore would stamp pre-flush content back over whatever
    /// the desktop had just presented. The Pi's render task has always taken this bracket around its
    /// own `pal.render()` call; putting it HERE instead of at the x86 call sites is what makes it
    /// hold for every `Screen`-backed present on the target, including the ones inside the
    /// full-screen demos' frame loops, without editing any of them.
    ///
    /// `undraw` before, `ensure_drawn` after — not `repaint` after. `ensure_drawn` is WC-I's
    /// idempotent tail: it re-establishes a sprite that is down and does nothing to one that is up,
    /// so a present that ran while the pointer was hidden costs one lock acquisition and a boolean.
    /// (`repaint` would run a whole restore → save → draw cycle per present, which is the churn WC-I
    /// removed.) Both halves are no-ops before the first pointer report of the boot, which is every
    /// headless gate.
    ///
    /// ### CURSOR-14 — and the bracket is GONE, because `Screen::flush` took it
    ///
    /// The paragraphs above are the CURSOR-1 contract, and they were correct for as long as
    /// `Screen::flush` was one opaque present. CURSOR-13 split that function into its two halves and
    /// gave the DESKTOP half a bracket of its own — `undraw()` … `present_background()` …
    /// `repaint()` — so everything this one used to protect is protected one frame deeper, by the
    /// code that actually writes the pixels.
    ///
    /// What was left here is not merely redundant. It was the last caller-side bracket on this arch,
    /// and it still spanned real work:
    ///
    /// * **Cost.** Two wasted `SPRITE` acquisitions per present: this `undraw` handed the sprite back
    ///   only for `flush`'s own `undraw` to find it already down, and this `ensure_drawn` found it
    ///   already up. An earlier arc flagged that; this is the arc that can act on it, because only
    ///   now does something else own the sprite across the whole call.
    /// * **Correctness, which is why it goes rather than merely shrinks.** From this `undraw` to
    ///   `flush`'s `repaint` the arrow was off the panel for the length of the entire desktop blit —
    ///   the longest front-buffer write in the system. A composite reached during that window from
    ///   ANOTHER core, or from an IRQ-context printer on this one (the routed console:
    ///   `fbcon::route_present_rows` → `wm::present_rows` → `composite`), entered with
    ///   `sprite_plan() == None` and was starved of compose-through exactly as the flush path was
    ///   before CURSOR-13. Deleting the pair narrows that window to `present_background` alone, which
    ///   is the smallest it can be while a raw desktop blit exists at all.
    ///
    /// Nothing is left unbracketed. `self.surface` is a [`crate::video::screen::Screen`] for every
    /// construction of this type on every target, so `flush` is always the CURSOR-13 body; and that
    /// body closed UNCONDITIONALLY with a cursor draw, before the composite, so a present that
    /// composites nothing at all (`wm::service_damage` early-returns on an undamaged table) still
    /// leaves the arrow on glass. The function is now arch-neutral in shape as well as in effect.
    /// (FLICKER-3, below, made that close CONDITIONAL. The conclusion is unchanged and the argument
    /// for it is not; read the next section before relying on the word "unconditionally" here.)
    ///
    /// FLICKER-3 — the bracket is now GATED on the present's damage actually meeting the sprite
    /// ([`crate::video::screen::Screen::flush`] asks `bracket_needed` first), so `flush` does NOT
    /// close with a cursor verb on every path: it calls `repaint()` when the bracket was taken and
    /// nothing at all when it was skipped. The guarantee the paragraph above asserts survives that,
    /// but it is now carried by the GATE rather than by a closing verb. `bracket_needed` returns
    /// `true` for every class in which the arrow could be off the panel — `cursor::sprite_box()`
    /// answers `None` unless `sp.drawn`, and a lapsed `pal::cursor::visible()` is its own arm — so
    /// the skip is reachable only for a sprite that is already drawn and visible with every damage
    /// rect (and, since BRACKETQ, every queued present rect) disjoint from its box. A skipped
    /// bracket leaves an arrow that was never taken down.
    ///
    /// An `ensure_drawn()` on that skip path would be dead code rather than insurance, and it is
    /// worth writing down why, because the absence looks like an omission. `ensure_drawn` returns
    /// immediately while `sp.drawn` holds — which is precisely the state the skip is conditioned on
    /// — and `drawn` stays true even through the one race the gate can lose: a desktop blit that
    /// lands on a sprite which moved into the damage after the decision overwrites the arrow's
    /// pixels without clearing the flag. That race is a MISSED BRACKET, repaired by widening the
    /// predicate, not by adding a tail; see BRACKETQ (`80b9aab0`), which taught `bracket_needed` to
    /// peek `PRESENT_RECTS`, and `cursor::note_desktop_over_sprite`, which counts the residue and
    /// deliberately arms no repair. `wm`'s composite tail keeps its `ensure_drawn` on the false
    /// branch for the opposite reason: `wm::erase` clears `drawn` there, so that branch really can
    /// owe a draw.
    ///
    /// The history, because this paragraph used to claim the opposite and a reader is owed the
    /// reason. Two FLICKER-3 implementations existed. The x86 lift (`46f8f37e`) gated on
    /// `Screen::damage_meets`, treated `sprite_box() == None` as "no bracket owed", and therefore
    /// did need an `else { ensure_drawn() }` — that is the code this text was written against, in
    /// the same commit. The Pi implementation (`cb837f69`) put the recovery classes inside the
    /// predicate instead and needed no tail. The trunk unification merge (`47f955a3`, "pi video
    /// stack as baseline") kept the Pi shape and dropped `damage_meets` with it; `pal.rs` was not
    /// part of that resolution, so this text outlived its subject. See `Screen::flush`.
    fn render(&mut self) {
        self.surface.flush();
    }

    fn width(&self) -> u32 {
        self.surface.width() as u32
    }

    fn height(&self) -> u32 {
        self.surface.height() as u32
    }
}

/// PTRLEAK (rmbp-ledger B193) — **a boot fixture that drives `EVENT_QUEUE` with SYNTHETIC input
/// owns the ring for its push→pop window, and the x86 input service's drain stands down while it
/// does.** The x86 twin of `ROUTER_SELFTEST` (`main.rs`, aarch64): a fixture's synthetic pointer
/// events arm nothing, because they never reach the product.
///
/// Measured (CURSORFLK, B186): PTRDEAD pushes 192 synthetic `Mouse{1,-1}` into the live ring, and a
/// timer preemption inside its window handed the fold accumulator to `x86_input_service`, which
/// installed it on the REAL pointer (`[cursor] armed x=641 y=399` = panel centre + the stolen
/// travel). On a knob-off boot the desktop present then bracketed that arrow and `[cursor11]`
/// read `-> FLICKER`; on flight 12 it was the ONLY `[cursor] armed` of the boot.
///
/// **Why a hold and not a tag on the event.** A tag would still let the service TAKE the events —
/// the fixture would keep losing its own queued input and SKIP its verdict — and it would widen
/// `Event`, which every consumer and `pack_input` match on. The hold keeps the events where the
/// fixture pushed them, so the leak is gone AND the leg judges instead of skipping.
///
/// **Why the flag is written and read under the queue lock.** The service runs on a different
/// core from the fixture ladder (`cpu=3` against `svc=Some(5)`, SELFTEST-RACE), so a load of the
/// flag followed by a separate pop is a window a whole push can land in. Here the stand-down test
/// and the pop are ONE critical section, and the raise is its own critical section taken before the
/// fixture's first push: a service pop either precedes the raise (and took an event that was
/// already in the ring, never the fixture's) or follows it (and sees the hold). No interleaving
/// hands a synthetic event to the service.
///
/// Scope: ONE consumer stands down — [`next_event_unless_held`]'s caller, `x86_input_service`.
/// Every other drain (`next_event`, `pump_and_poll`, a focus-change discard) is untouched, which is
/// why PTRDEAD keeps its SELFTEST-RACE SKIP arm. A real HID report arriving inside the window stays
/// in the ring and is judged by the fixture, exactly as it was when the fixture out-raced the
/// service; the window is one ring's worth of pushes and pops.
static FIXTURE_HOLDS_RING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// PTRLEAK — raise (`true`) before a fixture's first synthetic push, lower (`false`) after its last
/// drain. Nothing between the two may return early. See [`FIXTURE_HOLDS_RING`].
pub fn fixture_ring_hold(held: bool) {
    crate::arch::without_interrupts(|| {
        let _q = EVENT_QUEUE.lock();
        FIXTURE_HOLDS_RING.store(held, core::sync::atomic::Ordering::Relaxed);
    });
}

/// PTRLEAK — [`next_event`] for the x86 INPUT SERVICE: `None` while a fixture holds the ring, so the
/// service's drain loop breaks and comes back on its next 1 ms pass. The hold test and the pop are
/// one critical section (see [`FIXTURE_HOLDS_RING`]); the accounting is `pop_event`'s, verbatim.
pub fn next_event_unless_held() -> Option<Event> {
    let ev = crate::arch::without_interrupts(|| {
        let mut q = EVENT_QUEUE.lock();
        let _evh = crate::rtwit::hold(crate::rtwit::Lock::Evq);
        if FIXTURE_HOLDS_RING.load(core::sync::atomic::Ordering::Relaxed) {
            None
        } else {
            q.pop()
        }
    });
    if matches!(ev, Some(e) if !matches!(e, Event::Action(_))) {
        EVQ_POP.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] let ev = match ev { Some(e) if crate::video::dimidle::gate(e) => None, o => o }; ev // DIMIDLE — the main router's drain (PTRLEAK) also passes the idle gate (compiler: it bypassed `pop_event`)
}

/// KEYREPEAT — timing witness for the host typematic engine, on the REAL clock. Presses 'k' at the report
/// level, polls `typematic_tick` for 700 ms (counting emissions and the time of the first), releases through
/// a report with an empty held set, then polls 120 ms more: `cancelled=1` iff nothing repeats after release.
/// The delay/rate printed are the engine's own constants (`typematic::DELAY_MS`/`RATE_MS`), not restated.
/// Bounded by a spin cap so a stopped clock FAILs instead of hanging the boot. `tick` only RETURNS the key
/// (the pump pushes it), so the ring is untouched. Boot-time only; runs before any real keyboard report.
#[cfg(any(
    all(target_arch = "aarch64", feature = "baremetal"),
    all(target_arch = "x86_64", feature = "ehcihid")
))]
pub fn keyrepeat_selftest() {
    let mut spins: u64 = 0;
    let cap: u64 = 400_000_000;
    let t0 = crate::arch::ms();
    typematic_note_report(b'k', &[b'k']);
    let (mut repeats, mut first) = (0u32, 0u64);
    while crate::arch::ms().wrapping_sub(t0) < 700 && spins < cap {
        if typematic_tick() == Some(Event::Key(b'k')) {
            if repeats == 0 {
                first = crate::arch::ms().wrapping_sub(t0);
            }
            repeats += 1;
        }
        spins += 1;
        core::hint::spin_loop();
    }
    typematic_note_report(0, &[]); // release
    let t1 = crate::arch::ms();
    let mut after = 0u32;
    while crate::arch::ms().wrapping_sub(t1) < 120 && spins < cap {
        if typematic_tick().is_some() {
            after += 1;
        }
        spins += 1;
        core::hint::spin_loop();
    }
    let cancelled = after == 0;
    let (d, r) = (typematic::DELAY_MS, typematic::RATE_MS);
    // 700 ms hold: repeats expected ~ (700 - delay) / rate + 1; accept +-2 for tick granularity.
    let want = ((700 - d) / r + 1) as u32;
    let ok = spins < cap
        && first >= d
        && first <= d + 2 * r
        && repeats + 2 >= want
        && repeats <= want + 2
        && cancelled;
    serial_println!(
        ":: KEYREPEAT: delay_ms={} rate_hz={} first_repeat_ms={} repeats={} cancelled={} -> {} ::",
        d,
        1000 / r,
        first,
        repeats,
        cancelled as u8,
        if ok { "PASS" } else { "FAIL" }
    );
}

// =================================================================================================
// K2P (rmbp-ledger B671, BP-bar-5, BP-input-13) — THE INPUT HALF OF THE INPUT-TO-PHOTON STAMP.
// =================================================================================================
//
// `Event` is a `Copy + Eq` enum matched in hundreds of places, so the stamp does not ride IN it: it
// rides BESIDE it, in a per-slot cycle stamp parallel to `EVENT_QUEUE`'s ring, written and read under
// the same ring lock (`push_locked` / `pop_event` / the DRAGGLIDE swap, each a same-line fold). The
// decoders mark the report's decode instant with [`k2p::decode`]; the first event the report pushes
// spends it. The compositor (`video::wm::k2p`) takes the oldest consumed stamp at each pass and records
// its age at the present. x86 + `wc` only (the compositor's build); elsewhere none of this compiles.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
pub mod k2p {
    use super::{Event, EventQueue, QUEUE_SIZE};
    use core::sync::atomic::{AtomicU64, Ordering::{AcqRel, Relaxed}};

    /// A decode stamp older than this (in us) was not taken in the push's own decode pass: the push
    /// stamps itself instead. A report's decode-to-push is microseconds.
    const FRESH_US: u64 = 200;

    #[allow(clippy::declare_interior_mutable_const)]
    const Z: AtomicU64 = AtomicU64::new(0);
    /// The cycle stamp of the event in ring slot `i` (0 = none). Written and read under `EVENT_QUEUE`.
    static SLOT: [AtomicU64; QUEUE_SIZE] = [Z; QUEUE_SIZE];
    /// The decoder's mark for the report being decoded (0 = spent).
    static DECODE: AtomicU64 = AtomicU64::new(0);
    /// The OLDEST event consumed since the last pass began: its stamp and the instant it was consumed.
    static OLDEST: AtomicU64 = AtomicU64::new(0);
    static CONS_AT: AtomicU64 = AtomicU64::new(0);
    /// The stamp of the newest consumed pointer motion — the position the cursor now holds.
    static NEWEST_PTR: AtomicU64 = AtomicU64::new(0);

    /// The decoder's stamp: called once at the top of a HID report's decode (xHCI, EHCI).
    #[inline]
    pub fn decode() {
        DECODE.store(crate::arch::now_cycles(), Relaxed);
    }

    /// `push_locked`, after a stored push: stamp the slot the event landed in.
    pub(super) fn on_push(q: &EventQueue) {
        let now = crate::arch::now_cycles();
        let d = DECODE.swap(0, Relaxed);
        let fresh = d != 0 && now >= d && crate::video::blitter::cycles_to_us(now - d) < FRESH_US;
        SLOT[(q.head + QUEUE_SIZE - 1) % QUEUE_SIZE].store(if fresh { d } else { now }, Relaxed);
    }

    /// The DRAGGLIDE reorder: the stamps follow their events.
    pub(super) fn on_swap(a: usize, b: usize) {
        let (sa, sb) = (SLOT[a].load(Relaxed), SLOT[b].load(Relaxed));
        SLOT[a].store(sb, Relaxed);
        SLOT[b].store(sa, Relaxed);
    }

    /// `pop_event`, before the pop: the event at the tail is being consumed.
    pub(super) fn on_pop(q: &EventQueue) {
        if q.head == q.tail {
            return;
        }
        let s = SLOT[q.tail].swap(0, Relaxed);
        if s == 0 {
            return;
        }
        consumed(s, &q.buffer[q.tail]);
    }

    fn consumed(stamp: u64, ev: &Event) {
        if OLDEST.compare_exchange(0, stamp, AcqRel, Relaxed).is_ok() {
            CONS_AT.store(crate::arch::now_cycles(), Relaxed);
        }
        if matches!(ev, Event::Mouse { .. } | Event::MouseAbsolute { .. }) {
            NEWEST_PTR.store(stamp, Relaxed);
        }
    }

    /// The compositor's pass-begin read: `(oldest stamp, consumed at)`, cleared; `(0, 0)` = no input.
    pub fn take() -> (u64, u64) {
        let s = OLDEST.swap(0, AcqRel);
        if s == 0 {
            return (0, 0);
        }
        (s, CONS_AT.load(Relaxed))
    }

    /// The stamp of the newest consumed pointer motion (0 = none yet).
    pub fn newest_ptr() -> u64 {
        NEWEST_PTR.load(Relaxed)
    }

    /// `tests k2p`: one zero-motion report through the REAL carriers — decode stamp, `push_locked`,
    /// the slot stamp, the pop hook — taken back under the same ring lock, and only when the ring is
    /// empty, so no other consumer can take it and the router never sees it (the cursor does not
    /// move). Returns its stamp, or 0 when the ring was busy.
    pub fn fixture_inject() -> u64 {
        crate::arch::without_interrupts(|| {
            let mut q = super::EVENT_QUEUE.lock();
            if q.len() != 0 {
                return 0;
            }
            decode();
            if !super::push_locked(&mut q, Event::Mouse { x: 0, y: 0 }, super::LiftHint::Unknown, false) {
                return 0;
            }
            let s = SLOT[q.tail].load(Relaxed);
            on_pop(&q);
            let _ = q.pop();
            super::EVQ_POP.fetch_add(1, Relaxed); // UVUG-10: it left the pipeline for good
            s
        })
    }
}

// ══════════════ CHARREPEAT (LEDGER SR156) — the typematic tracker's key TOKEN — TAIL-APPENDED ══════════════
//
// The tracker (`mod typematic`, above) arms and releases on a u32 TOKEN: an ascii / press byte `b` as `b` (the 0x80..
// Ctrl-chord bytes included: they repeat as the `Key` they were), a layout character `c` at or above U+0080 as
// `TYPEMATIC_CHAR | c`. Bit 31 is free (a scalar is at most 0x10FFFF), so the two never collide and token+1 fits the
// u32 slots. `typematic_tick` turns the due token back into the event the press pushed: KEYCHARS' rule (BP-input-19),
// below 0x80 rides `Key`, at or above rides `Char`. So a held `ü` repeats `ü`, a held German `z` repeats `z`.

/// CHARREPEAT: the tag bit of a CHARACTER token (see the block above).
pub const TYPEMATIC_CHAR: u32 = 1 << 31;

/// CHARREPEAT: the tracker token of a layout character (the HID feeds, via `drivers::xhci::hid_repeat_key`).
pub fn typematic_char_key(c: char) -> u32 {
    TYPEMATIC_CHAR | c as u32
}

/// CHARREPEAT: the event a due token repeats — `Char(c)` for a character token, `Key(b)` otherwise.
pub fn typematic_token_event(t: u32) -> Option<Event> {
    if t & TYPEMATIC_CHAR != 0 {
        char::from_u32(t & !TYPEMATIC_CHAR).map(Event::Char)
    } else {
        Some(Event::Key(t as u8))
    }
}

/// CHARREPEAT: a token's wire class (CONSOLEFIX M3: a class, never the key; a character prints `char`).
pub fn typematic_token_class(t: u32) -> &'static str {
    if t & TYPEMATIC_CHAR != 0 { "char" } else { crate::pwwire::key_class(t as u8) }
}

/// UVUG-6's byte-level feed, kept for its callers (the uvug6 selftest): an ascii `newest_press` and held set, as tokens.
#[cfg(any(
    all(target_arch = "aarch64", feature = "baremetal"),
    all(target_arch = "x86_64", feature = "ehcihid")
))]
pub fn typematic_note_report(newest_press: u8, held: &[u8]) {
    let mut t = [0u32; 6];
    let n = held.len().min(6);
    for (d, &b) in t.iter_mut().zip(held.iter()) {
        *d = b as u32;
    }
    typematic_note_keys(newest_press as u32, &t[..n]);
}

// WORDSPOINTER (rmbp-ledger B1094) — THE POINTER PIN. TAIL-APPENDED; its one reader is `cursor::visible()`'s same-line
// fold. CURSOR-HIDE hides the arrow 1.5 s after the last pointer report; on a CLICK-ONLY modal (the recovery-words sheet,
// `video::crystal::login`) that hid the one thing the person needed (flight 39 boot 1: `[cursor12] … hidden=8`, Continue
// found blind). While the pin is held the idle expiry is suspended; an arrow that never reported stays hidden. The pin
// is set by the sheet when it goes up on the glass and dropped at its Continue — login.rs is its only writer.
static CURSOR_PIN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// WORDSPOINTER: hold (`true`) or drop (`false`) the pointer pin.
pub fn cursor_pin(on: bool) {
    CURSOR_PIN.store(on, core::sync::atomic::Ordering::Relaxed);
}

/// WORDSPOINTER: whether the pointer pin is held (`cursor::visible()`'s fold; the witness reads it back).
pub fn cursor_pin_held() -> bool {
    CURSOR_PIN.load(core::sync::atomic::Ordering::Relaxed)
}

/// READSIDE6 (SR10256 round 6, the seat's decision 6): a click or key queued BEFORE the accounts screen opened (or
/// reopened) must not press one of its controls. Called at each open: every queued press edge still in the event ring —
/// a primary-button press (`Button` with bit 0) or a key press (`Key`) — becomes `Event::None` IN ITS OWN SLOT, so the
/// ring's order, its K2P stamp slots, the release census (releases stay) and the push/pop accounting are all unchanged;
/// motion, releases and actions stay. The serial inbox is not this ring (QUEUE SERIALPRESSESSEAT). Returns the count.
pub fn neuter_queued_presses() -> usize {
    crate::arch::without_interrupts(|| {
        let mut q = ring_now().lock();
        let (mut i, head, mut n) = (q.tail, q.head, 0usize);
        while i != head {
            if matches!(q.buffer[i], Event::Button(m) if m & 0x01 != 0) || matches!(q.buffer[i], Event::Key(_)) {
                q.buffer[i] = Event::None;
                n += 1;
            }
            i = (i + 1) % QUEUE_SIZE;
        }
        n
    })
}

/// READSIDE7 (review7 condition 4): the `tests acctring` seam. Interrupts stay off for the whole fixture. LEDGER SR10699:
/// the fixture's core works on a ring of its own until it ends, so that the render task of another core cannot take its
/// entries, and no entry a device queued is touched.
pub fn ring_fixture<R>(f: impl FnOnce() -> R) -> R {
    crate::arch::without_interrupts(|| {
        while FIXTURE_RING.lock().pop().is_some() {}
        FIXTURE_CPU.store(ring_cpu(), core::sync::atomic::Ordering::Release);
        let r = f();
        FIXTURE_CPU.store(0, core::sync::atomic::Ordering::Release);
        r
    })
}

lazy_static! {
    static ref FIXTURE_RING: Mutex<EventQueue> = Mutex::new(EventQueue::new());
}
/// The core whose [`ring_fixture`] runs, plus one; 0 = none.
static FIXTURE_CPU: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

fn ring_cpu() -> usize {
    crate::arch::percpu::this_cpu().cpu_index as usize + 1
}

/// The event ring, or the fixture's own on the core that runs one.
fn ring_now() -> &'static Mutex<EventQueue> {
    let f = FIXTURE_CPU.load(core::sync::atomic::Ordering::Acquire);
    if f != 0 && f == ring_cpu() { &FIXTURE_RING } else { &EVENT_QUEUE }
}

/// READSIDE7: the fixture's raw push (the ring primitive; no accounting, no brightness filter).
pub fn ring_push_raw(e: Event) -> bool {
    ring_now().lock().push(e)
}

/// READSIDE7: the fixture's raw pop.
pub fn ring_pop_raw() -> Option<Event> {
    ring_now().lock().pop()
}

/// READSIDE7: the ring's occupancy.
pub fn ring_len() -> usize {
    ring_now().lock().len()
}

