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

//! STRIP — the furniture-strip PRIMITIVE: an edge-anchored slab that is not a window.
//!
//! # Why this module exists, and what it is NOT
//!
//! Peter's direction, 2026-08-11: **UnaOS is a spatial game-engine OS.** The desktop is one shell
//! running on it, not the OS's identity — *"we will not always have a menu bar"*. So the kernel does
//! not get a menu bar as a feature. It gets the MECHANISM a menu bar is one instance of, and the
//! desktop shell's dock is another, and a game's HUD band or an in-world status overlay is a third.
//!
//! Everything an edge strip needs and a window does not have is here, and exactly once:
//!
//!  * **geometry with floors** — [`frame_centred`] and [`frame_flush`], the two anchorings, each
//!    returning `None` rather than a squeezed rectangle on a panel that cannot host the strip;
//!  * **the front-buffer painter** — [`paint`], the row-run staged copy the WC-H/WC-K/WC-L law
//!    requires of every non-compositor painter, plus [`erase_rect`] for the pixels a strip vacates;
//!  * **the damage slot** — [`Slot`], one `u64` signature and one packed rect, which is the whole of
//!    "did anything change, and what did I last own";
//!  * **occlusion citizenship** — [`TENANTS`] and [`rects`], the registry `wm::erase_clip` walks so
//!    that a strip is a first-class occluder instead of a special case bolted onto the erase;
//!  * **the cost ledger** — [`Ledger`], so every strip's per-pass and per-repaint cost reaches the
//!    metal image on the same terms the dock's already did.
//!
//! What is NOT here is any strip's *content*: tiles, captions, clocks, menus, meters. A tenant owns
//! its own layout arithmetic and its own row composer, and hands this module a closure. That split is
//! deliberate — it is what lets a tenant be deleted without touching the primitive, and the primitive
//! be reused without inheriting a desktop's vocabulary.
//!
//! # The registry, and what ABSENT costs
//!
//! [`TENANTS`] is a `const` array of `STRIP_MAX` entries, each a name, an edge, and one function
//! pointer that answers *"what rectangle do you occupy on a `pw` x `ph` panel right now, if any?"*.
//!
//! A tenant that answers `None` is **absent, and absent is free**:
//!
//!  * it pushes no box into the erase clip, so it consumes no [`wm`]-side capacity at runtime;
//!  * its `compose` returns before reading a pixel (each tenant's own first line);
//!  * it owns no panel rows, so no other painter is clipped against it.
//!
//! The static sizing is the worst case and the runtime occupancy is what the panel pays. `STRIP_MAX`
//! is what `wm::OCC_MAX` reserves; a `const` assertion in `wm` ties the two together so a tenant
//! added here without widening the clip fails the BUILD rather than dropping an occluder on a
//! non-witness image — the exact silent hole the WCK4 review named.
//!
//! # Two panels now, and gated on each
//!
//! `#[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature =
//! "desktop_firmware")))]` at the `mod` declaration in [`super`] — the same gate [`super::dock`],
//! [`super::menubar`] and [`super::crystal`] carry. It used to be the x86 term alone; PI-DESK added
//! the second half, and the two are independent.
//!
//! **A knob-off aarch64 build is still BYTE-IDENTICAL with this file present** — measured against the
//! pre-arc `kernel8.img` by sha256, not asserted — because it is not compiled there, `wm`'s compose
//! seam and `erase_clip`'s furniture arm carry the same gate, and the aarch64 erase path keeps the
//! pixel-identity `pi4-regression.spec` pins on `[wc-k]`. Knob ON, this module composes at the tail of
//! `wm::composite_once` on the BCM2711 panel exactly as it does on the x86 one.
//!
//! Nothing here had to become arch-neutral to cross: the geometry, the row-run painter, the damage
//! slot and the registry were always integer arithmetic over `wm` and the materials. The single
//! exception is [`cycles_to_us`], whose input `arch::now_cycles()` is arch-neutral but whose RATE is
//! not — see its own note for why the aarch64 arm reads CNTFRQ_EL0 instead of inheriting x86's
//! uncalibrated-TSC guess.

use super::{theme, wm};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

// ---------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------

/// A rectangle on the panel: `(x, y, w, h)`. The same shape `wm`'s clip boxes use, so a strip's rect
/// crosses into the occlusion machinery with no conversion.
pub type Rect = (usize, usize, usize, usize);

/// Which edge a strip is anchored to.
///
/// Only the two horizontal edges exist, and that is a statement rather than an omission: a strip's
/// whole affordance is that it is a full-width-or-centred BAND, and the row-run painter below is
/// built on a band's rows being contiguous in the framebuffer. A vertical rail is a different object
/// with a different cost model (every row a separate short run) and would be a different primitive.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
}

/// The margin a centred strip keeps off its edge, and the padding tenants lay out inside themselves —
/// [`theme::GAP`], the kit's one "standard gap between controls".
#[allow(non_snake_case)] #[inline] pub fn PAD() -> usize { theme::GAP() }

/// The widest strip this module will compose, in panel pixels — the scratch row's length.
///
/// **Raised from the dock's own 2048 to cover a FLUSH strip**, and the derivation is stated because
/// the number moved: a centred strip is sized by its contents (the dock's worst case is 1980 px, see
/// its `const` block), but a flush strip is the panel's full width, and the panels this kernel drives
/// go up to the bench rMBP's 2880. 4096 covers every panel up to 4K wide; above it [`paint`] declines
/// once, loudly, rather than truncating a strip to a width the operator did not ask for.
///
/// Two scratch rows of `u32` = 32 KiB of `.bss`, up from 16.
pub const MAX_STRIP_W: usize = 4096;

/// The geometry of a strip that is **centred** on its edge with a [`PAD`] margin — the dock's shape.
///
/// `w` and `h` are the strip's own size, computed by the tenant from its contents. `None` when the
/// panel cannot host it: too short for the strip and its two margins, too narrow for the strip and
/// its two margins, or wider than the scratch can compose. A `None` here is the tenant's cue to draw
/// NOTHING — never to squeeze, because a squeezed strip is a strip whose painter and router have
/// stopped agreeing about where its contents are.
pub fn frame_centred(edge: Edge, w: usize, h: usize, pw: usize, ph: usize) -> Option<Rect> {
    if w == 0 || h == 0 || w > MAX_STRIP_W {
        return None;
    }
    if ph < h + 2 * PAD() || w + 2 * PAD() > pw {
        return None;
    }
    let y = match edge {
        Edge::Top => PAD(),
        Edge::Bottom => ph - PAD() - h,
    };
    Some(((pw - w) / 2, y, w, h))
}

/// The geometry of a strip that runs **flush** to its edge, corner to corner — a menu bar's shape,
/// and a HUD band's.
///
/// No margin and no centring: the strip owns the full panel width and sits at `y = 0` (top) or
/// `y = ph - h` (bottom). That is the DENSITY case the taste law asks for — one band serving every
/// client, with no cosmetic air around it — and it is why this is a second constructor rather than
/// `frame_centred` with a zero margin: the two differ in what they do with the leftover width, not
/// merely in a number.
///
/// `None` when the panel is shorter than `reserve` (the strip plus whatever the tenant declares it
/// must leave for the rest of the furniture) or wider than the scratch can compose.
pub fn frame_flush(edge: Edge, h: usize, reserve: usize, pw: usize, ph: usize) -> Option<Rect> {
    if h == 0 || pw == 0 || pw > MAX_STRIP_W {
        return None;
    }
    if ph < reserve.max(h) {
        return None;
    }
    let y = match edge {
        Edge::Top => 0,
        Edge::Bottom => ph - h,
    };
    Some((0, y, pw, h))
}

/// Is `(i, j)` outside the rounded corner of a `w` x `h` box with radius `r`?
///
/// All four corners, unlike `wm::corner_outside` (which cuts only the two TOP corners of a window
/// head): a centred strip is a free-floating slab, so it is rounded all the way round. Integer only —
/// `dx*dx + dy*dy > r*r` against the corner-circle centre. A flush strip passes `r == 0` and pays one
/// compare.
#[inline]
pub fn corner_cut(i: usize, j: usize, w: usize, h: usize, r: usize) -> bool {
    if r == 0 || w < 2 * r || h < 2 * r {
        return false;
    }
    let (cx, cy) = if i < r {
        (r, if j < r { r } else if j >= h - r { h - r - 1 } else { return false })
    } else if i >= w - r {
        (w - r - 1, if j < r { r } else if j >= h - r { h - r - 1 } else { return false })
    } else {
        return false;
    };
    let dx = if i > cx { i - cx } else { cx - i };
    let dy = if j > cy { j - cy } else { cy - j };
    dx * dx + dy * dy > r * r
}

/// The keyline follows the ROUNDED edge, not just the four straight sides: a pixel that is inside the
/// box but whose neighbour one step outward is cut belongs to the outline. One test, no second radius
/// table.
#[inline]
pub fn edge_ring(i: usize, j: usize, w: usize, h: usize, r: usize) -> bool {
    corner_cut(i.wrapping_sub(1).min(w - 1), j, w, h, r)
        || corner_cut((i + 1).min(w - 1), j, w, h, r)
        || corner_cut(i, j.wrapping_sub(1).min(h - 1), w, h, r)
        || corner_cut(i, (j + 1).min(h - 1), w, h, r)
}

/// Is `(i, j)` inside the filled disc of diameter `d` whose top-left is `(bx, by)`? Mirrors
/// `wm::in_circle`'s integer form; the dock's running pip and any tenant's status dot share it.
#[inline]
pub fn in_disc(i: usize, j: usize, bx: usize, by: usize, d: usize) -> bool {
    if d == 0 || i < bx || j < by || i >= bx + d || j >= by + d {
        return false;
    }
    let (u, v) = (2 * (i - bx) + 1, 2 * (j - by) + 1);
    let (du, dv) = (
        if u > d { u - d } else { d - u },
        if v > d { v - d } else { d - v },
    );
    du * du + dv * dv <= d * d
}

/// Does `r` contain the panel point, with its corners cut at radius `rad`?
///
/// A press on a cut corner is a press on whatever is BEHIND the strip, exactly as `wm::hit_test`
/// treats a window's cut head corners — so a tenant that routes presses gets the same answer its
/// painter drew.
#[inline]
pub fn contains(r: Rect, rad: usize, px: usize, py: usize) -> bool {
    let (x, y, w, h) = r;
    px >= x && px < x + w && py >= y && py < y + h && !corner_cut(px - x, py - y, w, h, rad)
}

// ---------------------------------------------------------------------------
// The damage slot
// ---------------------------------------------------------------------------

/// What a strip last put on the panel: one signature and one rectangle.
///
/// The signature is the tenant's whole "has anything changed?" test reduced to an integer, and the
/// rect is what the strip must ERASE if it shrinks or goes away — because `wm::erase` cleans the
/// boxes of WINDOWS and a strip is not one, so no other painter knows its pixels are stale.
///
/// A tenant declares one of these as a `static`. `0` in either field means "nothing painted", which
/// is the state a teardown, a first boot, and a disabled tenant all leave.
pub struct Slot {
    sig: AtomicU64,
    rect: AtomicU64,
}

impl Slot {
    pub const fn new() -> Slot {
        Slot { sig: AtomicU64::new(0), rect: AtomicU64::new(0) }
    }

    /// The signature the strip on the panel was painted from.
    #[inline]
    pub fn sig(&self) -> u64 {
        self.sig.load(Ordering::Acquire)
    }

    /// The rect currently on the panel, unpacked; `(0,0,0,0)` for none.
    #[inline]
    pub fn rect(&self) -> Rect {
        unpack_rect(self.rect.load(Ordering::Acquire))
    }

    /// The rect currently on the panel, still packed — for the `!= 0` and `!=` tests the vacate rule
    /// makes, which want identity rather than fields.
    #[inline]
    pub fn packed(&self) -> u64 {
        self.rect.load(Ordering::Acquire)
    }

    /// Publish what was just painted. Both fields move together, always.
    #[inline]
    pub fn store(&self, sig: u64, r: Option<Rect>) {
        self.sig.store(sig, Ordering::Release);
        self.rect.store(pack_rect(r), Ordering::Release);
    }

    /// Publish "nothing is on the panel".
    #[inline]
    pub fn clear(&self) {
        self.store(0, None);
    }
}

/// Pack a rect into one `u64`, `y<<48 | x<<32 | h<<16 | w`. A zero-area rect packs to `0`, which is
/// the "none" sentinel — so "no strip" and "a strip of no size" are the same state, deliberately.
#[inline]
pub fn pack_rect(r: Option<Rect>) -> u64 {
    match r {
        Some((x, y, w, h)) if w != 0 && h != 0 => {
            ((y as u64 & 0xFFFF) << 48)
                | ((x as u64 & 0xFFFF) << 32)
                | ((h as u64 & 0xFFFF) << 16)
                | (w as u64 & 0xFFFF)
        }
        _ => 0,
    }
}

/// The inverse of [`pack_rect`].
#[inline]
pub fn unpack_rect(v: u64) -> Rect {
    (
        ((v >> 32) & 0xFFFF) as usize,
        ((v >> 48) & 0xFFFF) as usize,
        (v & 0xFFFF) as usize,
        ((v >> 16) & 0xFFFF) as usize,
    )
}

/// FNV-1a 64, the hash every tenant's signature is built with. Exposed as a byte-at-a-time step so a
/// tenant folds exactly the fields its painter reads and nothing else — a field the painter uses and
/// the signature omits is a field whose change leaves a stale strip on the panel.
#[inline]
pub fn fnv1a(h: u64, b: u8) -> u64 {
    (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01B3)
}

/// The FNV-1a offset basis — a signature's starting value.
pub const FNV_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

/// Fold a `u64`'s eight bytes into a running signature, little end first.
#[inline]
pub fn fnv1a_u64(mut h: u64, v: u64) -> u64 {
    for k in 0..8 {
        h = fnv1a(h, ((v >> (k * 8)) & 0xFF) as u8);
    }
    h
}

/// A signature can never be `0` — that value is reserved for "nothing painted", and a real model
/// colliding with it would leave the strip un-repainted forever.
#[inline]
pub fn seal(h: u64) -> u64 {
    seal_with(h, super::theme::epoch(), wall_gen()) // APPEARANCE (B408): a theme switch changes every strip's signature, so the bar, dock and menus repaint once. MENUS2 (B652): so does a wallpaper install (`wall_gen`, MENUSCRAFT §6) — a sheet's band blends over the picture, so the picture is part of what it painted; the pure body is `seal_with` at the file's tail (appended there so no line above it moves). ⚠ LINE-NEUTRAL: 1 line out, 1 line in.
}

// ---------------------------------------------------------------------------
// The painter — front-buffer discipline, shared
// ---------------------------------------------------------------------------

/// The scratch every strip composes in — CACHED RAM, never the scan-out. One row of logical colours
/// and one of pre-encoded framebuffer words; the encode is hoisted out of the pixel loop through a
/// tiny memo, exactly as `FrameBuffer::encode4` was built for.
///
/// **One scratch for every tenant, not one each.** `try_lock`, never `lock`: a contended pass
/// declines and repaints on the next one rather than spinning inside a composite — `wm::stage_fill`'s
/// own rule for `STAGE`. Two strips wanting to repaint in the same pass therefore serialise, and the
/// loser repaints one pass later, which is the behaviour a shared 32 KiB buffer buys over 32 KiB per
/// tenant.
struct Scratch {
    log: [u32; MAX_STRIP_W],
    raw: [u32; MAX_STRIP_W],
}

static SCRATCH: super::HeldMutex<Scratch> = super::HeldMutex::new(Scratch { // MENULOCK (B200) — WAS `crate::sync::Mutex`; the same lock plus a holder record, so a refused paint names who holds it (`super::HeldMutex`). ⚠ SAME-LINE fold.
    log: [0; MAX_STRIP_W],
    raw: [0; MAX_STRIP_W],
});

/// One-shot: no strip can be composed on this surface (not a 4-byte word-aligned layout), said once
/// for the whole primitive rather than once per tenant per pass.
static NOWORD_SAID: AtomicBool = AtomicBool::new(false);

/// **Paint a strip.** `compose_row(out, j)` fills `out[0..w]` with panel row `j` of the strip as
/// logical `0x00RRGGBB` colours; this function does everything else.
///
/// Returns `false` without touching the panel if it could not paint (surface not ready, a layout the
/// row-run path does not cover, a rect off the panel, or a contended scratch).
///
/// The one framebuffer writer in the strip stack, and it writes the way the subsystem's law requires:
/// compose a row in cached RAM, copy it out with one `blit`, clean the whole rect once at the end.
/// Nothing here reads the front buffer and nothing writes it per-pixel.
///
/// **The sprite bracket** is opened here and closed by the caller: [`super::cursor::undraw`] takes
/// the arrow off the panel BEFORE the first byte lands, and a `true` return is the caller's
/// obligation to upgrade the pass's cursor tail to `Repaint`. Without it these rows would overwrite
/// the sprite and the save-under would later restore pre-strip pixels over a freshly painted strip.
pub fn paint(name: &str, r: Rect, mut compose_row: impl FnMut(&mut [u32], usize)) -> bool {
    let (x, y, w, h) = r;
    if w == 0 || h == 0 || w > MAX_STRIP_W {
        return bar_decline(name, DECL_GEOM); // TEARSCOPE — counted, still `false`
    }
    super::held_core_arm(); let Some(fb) = super::panel_snapshot() else { return lock_decline(name, LOCK_PANEL); }; // MENULOCK (B200): the panel refusal is counted AS BEFORE and now NAMED (`lock_decline`, file tail); ⚠ SAME-LINE fold. LOCKFIX B1 — WAS `*super::WRITER.lock()`, a BLOCKING acquire, and this primitive runs in the PRESENT TAIL with interrupts MASKED (`wcg`'s composite chain), which is the one context the WEDGE-8 rule forbids waiting in: a masked waiter can neither be preempted nor take a timer tick, so it is the F4 death outright. `panel_snapshot` is LOCKFIX's PAINT-path door (`video/mod.rs`) and keeps the uncontended path byte-for-byte what it was — it BLOCKS when interrupts are enabled, exactly as this line always did, and only `try_lock`s when masked. A refusal is a contended LEAF lock, which is precisely what `DECL_LOCK` already counts and what `decl_lock=` in this file's own `scope=bar` rollup already prints, so no counter, no array widening and no new per-pass print is added (LAWS §1(e)). The decline is the one this primitive already owes on contention: `false`, signature still unmatched, the next composite pass repaints. ⚠ LINE-NEUTRAL: 1 line out, 1 line in.
    if !fb.is_ready() {
        return bar_decline(name, DECL_READY); // TEARSCOPE
    }
    if !fb.word4() {
        // Said ONCE for the whole primitive rather than once per tenant: the condition is a property
        // of the SURFACE, not of the strip that happened to notice it first, so a second tenant
        // repeating it every pass would be noise about the same fact. The name of the tenant that
        // noticed goes on the line so the reader knows which path reached it first.
        if !NOWORD_SAID.swap(true, Ordering::Relaxed) {
            serial_println!(
                "[strip] decline reason=not-word4 first={} — no strip composed on this surface",
                name
            );
        }
        return bar_decline(name, DECL_WORD); // TEARSCOPE
    }
    let info = fb.info();
    if x + w > info.width || y + h > info.height {
        return bar_decline(name, DECL_GEOM); // TEARSCOPE
    }
    let Some(mut s) = SCRATCH.try_lock() else {
        // contended: the next pass repaints (the signature is still unmatched).
        return lock_decline(name, LOCK_SCRATCH); // TEARSCOPE — MENULOCK (B200): counted as before, and named
    }; s.tag(bar_slot(name) + 1); // MENULOCK — the scratch's holder record names this TENANT, not just this line. ⚠ SAME-LINE fold.

    // CURSOR — take the arrow off the panel before the first byte lands. `wm::erase`'s bracket, and
    // for its reason: without it these rows would overwrite the sprite and the save-under would later
    // restore pre-strip pixels over a freshly painted strip. The caller restores it (we return
    // `true`, which upgrades the pass's cursor tail to `Repaint`).
    super::cursor::undraw();

    // TEARSCOPE — the PRESENT clock opens here, at the first byte, and closes after `flush_rect`.
    // It brackets exactly what reaches the SCAN-OUT and nothing else: the compose of each row happens
    // inside it because a strip composes row-by-row INTO the panel, which is the whole reason a bar's
    // present can outrun the beam where a window's staged blit cannot. See [`bar_painted`].
    // BEAM (orin 26) — hold clear of the beam BEFORE the present clock opens (the wait is the
    // hold's, not the paint's), publish inside the bracket, release after the clean below.
    let hb = band_hold(y, y + h, info.height); // BEAMSPLIT (B860): `beam::hold(.., false, true)` as before, skipped only while a span bracket is open on THIS core (`band_hold`, file tail). ⚠ LINE-NEUTRAL: 1 line out, 1 line in.
    let tp0 = crate::arch::now_cycles();
    let stride_b = info.stride * 4;
    for j in 0..h {
        compose_row(&mut s.log[..w], j);
        // Encode logical colours to this surface's words, with a two-entry memo: a strip row is long
        // runs of very few colours, so the memo hits on nearly every pixel and `encode4`'s match runs
        // a handful of times per row instead of `w` times.
        let (mut mc, mut mr) = (u32::MAX, 0u32);
        for i in 0..w {
            let c = s.log[i];
            if c != mc {
                mc = c;
                mr = fb.encode4(super::blitter::a11yfilter::color(c)).unwrap_or(0); // A11YFILTERS (B705): the logical colour filtered once per memo miss, at the copy (BP-video-25)
            }
            s.raw[i] = mr;
        }
        let off = (y + j) * stride_b + x * 4;
        // SAFETY: `raw` is a live `[u32; MAX_STRIP_W]` and `w <= MAX_STRIP_W` (checked above); the
        // byte view is `4 * w` bytes of it, correctly aligned and initialised. `blit` bounds-checks
        // the destination itself and is a no-op on an overrun.
        let bytes = unsafe { core::slice::from_raw_parts(s.raw.as_ptr() as *const u8, w * 4) };
        fb.blit(off, bytes);
    }
    fb.flush_rect(x, y, w, h);
    let _ = super::beam::settle(hb);
    // TEARSCOPE — record what this present cost against what the beam spends on the same rows.
    bar_painted(name, r, crate::arch::now_cycles().saturating_sub(tp0), info.height); overlay_note(name, r, info.width, info.height); // ZOOMFLUSH2 (B868): no note here — the `flush_rect` above IS the lens note (`zoom::flushed_rows`, src flush; ZOOMFURN's `zoom_note` retired, file tail). PERFHUD2 (B828): a strip painted over the HUD owes it a full repaint (`overlay_note`, file tail). ⚠ LINE-NEUTRAL fold, code first.
    true
}

/// Fill a vacated strip rect with the desktop colour, through the SAME staged row-run path [`paint`]
/// uses. Returns `true` if it painted (so the caller owes the sprite a `Repaint`).
///
/// **A strip owes its own vacated pixels.** `wm::erase` cleans the boxes of WINDOWS; a strip is not a
/// window and no other painter knows its rect, so a strip that shrinks or goes away would leave its
/// old ends standing on the panel until something else happened to paint over them. The rule is the
/// one `wm::close` follows: erase what you vacate, in the same pass, through the same staged path.
///
/// `wm::erase` would be the natural call and is not used: it is private, it takes a slice of boxes,
/// and it opens and closes its own cursor bracket, which re-entering from the tail of a composite
/// pass would nest inside the one this module already holds. One row-blit loop over `DESKTOP_BG` is
/// the smaller thing.
pub fn erase_rect(r: Rect) -> bool {
    let (x, y, w, h) = r;
    if w == 0 || h == 0 || w > MAX_STRIP_W {
        return false;
    }
    let Some(fb) = super::panel_snapshot() else { return erase_declined(LOCK_PANEL); }; // MENULOCK (B200) — still `false`, now named once per holder. LOCKFIX B1 — the `erase_rect` twin of the acquire in `paint` above, same door and same reason: this runs from the composite tail (`crystal::compose`'s vacate arm calls it MASKED) and a blocking wait there is the F4 death. UNCOUNTED on purpose, unlike `paint`'s: `erase_rect` has no `name` and no census row — it is the raw primitive under `vacate`, and `vacate` IS the counted wrapper (`strip::vacate` = this plus the census, as `menubar::compose` states at its own call). Adding a census here would double-count every vacate the wrapper already records. The refusal returns the `false` every other decline in this function returns, which callers already read as "still owed, still in the slot — the next pass retries" (`crystal::compose`'s erase arm says exactly that). ⚠ LINE-NEUTRAL: 1 line out, 1 line in.
    if !fb.is_ready() || !fb.word4() {
        return false;
    }
    let info = fb.info();
    if x >= info.width || y >= info.height {
        return false;
    }
    let (w, h) = (w.min(info.width - x), h.min(info.height - y));
    let Some(mut s) = SCRATCH.try_lock() else {
        return erase_declined(LOCK_SCRATCH); // MENULOCK (B200) — still `false`, now named once per holder
    }; s.tag(TAG_ERASE); // MENULOCK — ⚠ SAME-LINE fold
    super::cursor::undraw();
    let raw = fb.encode4(super::blitter::a11yfilter::color(wm::DESKTOP_BG)).unwrap_or(0); overlay_note("", (x, y, w, h), info.width, info.height); // PERFHUD2 (B828): an erase over the HUD owes it a full repaint (`overlay_note`, file tail). A11YFILTERS (B705): the vacated rect in the filtered desktop colour
    for i in 0..w {
        s.raw[i] = raw;
    }
    let stride_b = info.stride * 4;
    // BEAM (orin 26) — bracketed like `paint`, UNRECORDED: no witness reads this erase, and a
    // recorded observation nobody takes would be handed to the next `bar_painted` on this core.
    let hb = super::beam::hold(y, y + h, info.height, false, false);
    for j in 0..h {
        // SAFETY: as in `paint` — `raw` is a live `[u32; MAX_STRIP_W]`, `w <= MAX_STRIP_W`, and
        // `blit` bounds-checks its destination.
        let bytes = unsafe { core::slice::from_raw_parts(s.raw.as_ptr() as *const u8, w * 4) };
        fb.blit((y + j) * stride_b + x * 4, bytes);
    }
    fb.flush_rect(x, y, w, h); // ZOOMFLUSH2 (B868): this clean IS the lens note (`zoom::flushed_rows`, src flush); ZOOMFURN's `zoom_note` retired (file tail). ⚠ LINE-NEUTRAL: 1 line out, 1 line in.
    let _ = super::beam::settle(hb);
    true
}

// ---------------------------------------------------------------------------
// The cost ledger
// ---------------------------------------------------------------------------

/// **What a strip cost, and what it drew.** One per tenant, declared as a `static`.
///
/// Deliberately NOT `witness`-gated, on `ceramic::witness`'s and the dock's precedent: the metal
/// image is built WITHOUT `witness`, and a cost claim absent from the only artifact that matters is
/// not a claim.
///
/// `scan_cyc` is what EVERY composite pass pays for the strip existing (the model scan, the hash and
/// the compare). `paint_cyc` is what a repaint costs, and `paints/passes` is the repaint RATE — the
/// number that says whether the strip is damage-driven or is quietly redrawing every frame. A strip
/// that repainted per frame would print `paints == passes`, so the claim is falsifiable from the wire.
pub struct Ledger {
    passes: AtomicU64,
    paints: AtomicU64,
    scan_cyc: AtomicU64,
    paint_cyc: AtomicU64,
    paint_px: AtomicU64,
    rollup_last: AtomicU64,
}

/// How often a live ledger speaks. 5 s, matching `wm`'s own `WCN_ROLLUP_MS` so a capture carries
/// every strip's line at the same cadence as the compositor's and they can be read side by side.
const ROLLUP_PERIOD_US: u64 = 5_000_000;

impl Ledger {
    pub const fn new() -> Ledger {
        Ledger {
            passes: AtomicU64::new(0),
            paints: AtomicU64::new(0),
            scan_cyc: AtomicU64::new(0),
            paint_cyc: AtomicU64::new(0),
            paint_px: AtomicU64::new(0),
            rollup_last: AtomicU64::new(0),
        }
    }

    /// Charge one composite pass, and the cycles its scan half took.
    #[inline]
    pub fn pass(&self, scan_cyc: u64) {
        self.passes.fetch_add(1, Ordering::Relaxed);
        self.scan_cyc.fetch_add(scan_cyc, Ordering::Relaxed);
    }

    /// Charge one repaint: its cycles and its pixels.
    #[inline]
    pub fn paint(&self, cyc: u64, px: u64) {
        self.paints.fetch_add(1, Ordering::Relaxed);
        self.paint_cyc.fetch_add(cyc, Ordering::Relaxed);
        self.paint_px.fetch_add(px, Ordering::Relaxed);
    }

    /// Emit the ledger. `tail` is the tenant's own vocabulary — presses, raises, picks — appended to
    /// the common terms so one line carries both halves and a capture has one line per strip.
    pub fn rollup(&self, name: &str, scope: &str, tail: core::fmt::Arguments<'_>) {
        let passes = self.passes.load(Ordering::Relaxed).max(1);
        let paints = self.paints.load(Ordering::Relaxed);
        let scan = self.scan_cyc.load(Ordering::Relaxed) / passes;
        let paint = self.paint_cyc.load(Ordering::Relaxed) / paints.max(1);
        crate::census_println!(
            "[{}] {} passes={} paints={} rate={}/1k scan={}cyc/{}us paint={}cyc/{}us px/paint={} {}",
            name,
            scope,
            self.passes.load(Ordering::Relaxed),
            paints,
            (paints * 1000) / passes,
            scan,
            cycles_to_us(scan),
            paint,
            cycles_to_us(paint),
            self.paint_px.load(Ordering::Relaxed) / paints.max(1),
            tail,
        );
    }

    /// Emit the live ledger if this pass is the one that owes it.
    ///
    /// Rate-limited on the free-running counter rather than on a pass count, so the cadence is the
    /// same whether the panel is idle or busy. The `compare_exchange` is what keeps two cores from
    /// printing the same interval twice; a loser simply skips, which is correct — the counters are
    /// cumulative and the next interval reports everything.
    ///
    /// A `rollup_last` of `0` means "never", which makes the FIRST pass print — deliberately: a boot
    /// whose strip never speaks is then distinguishable from a boot whose strip never ran.
    pub fn tick(&self, name: &str, tail: core::fmt::Arguments<'_>) {
        let now = crate::arch::now_cycles();
        let last = self.rollup_last.load(Ordering::Relaxed);
        if last != 0 && cycles_to_us(now.saturating_sub(last)) < ROLLUP_PERIOD_US {
            return;
        }
        if self
            .rollup_last
            .compare_exchange(last, now, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        self.rollup(name, "live", tail);
    }
}

/// `rdtsc` ticks to microseconds, at the rate `apic::calibrate` measured against the ACPI PM timer.
///
/// The same arithmetic and the same uncalibrated fallback `wcg::cycles_to_us` uses — restated here
/// rather than called, because `wcg` is `witness`-gated and this ledger deliberately is not (the
/// metal image is built without `witness`). Two consumers of an unknown TSC rate in this kernel, one
/// guess: 1.25 GHz, which is what `arch::HW_WAIT_BUDGET` already assumes.
///
/// PI-DESK — `now_cycles()` is arch-neutral but its RATE is not, and this is the one place in the
/// family that has to know it. On x86 it is the calibrated TSC (`apic::tsc_hz`, `0` until
/// `apic::calibrate` has run, hence the guess). On aarch64 `now_cycles()` is CNTVCT_EL0, whose rate
/// is CNTFRQ_EL0 — 54 MHz on the BCM2711, ~62.5 MHz under QEMU — and it is EXACT and available from
/// the first instruction, so the fallback arm is dead there rather than merely unlikely. Reading the
/// register (via `timer::cntfrq`, the one accessor the arch already publishes) instead of assuming
/// 1.25 GHz is the difference between a `[dock] paint=` in microseconds and one 23x too small.
#[inline]
pub fn cycles_to_us(dt: u64) -> u64 {
    #[cfg(target_arch = "x86_64")]
    let hz = crate::arch::apic::tsc_hz();
    #[cfg(target_arch = "aarch64")]
    let hz = crate::arch::timer::cntfrq();
    let hz = if hz == 0 { 1_250_000_000 } else { hz };
    dt.saturating_mul(1_000_000) / hz
}

// ---------------------------------------------------------------------------
// The registry — occlusion citizenship
// ---------------------------------------------------------------------------

/// How many furniture strips the panel can carry at once.
///
/// **This is the number `wm::OCC_MAX` reserves capacity for**, and `wm` asserts the two agree at
/// compile time. Raising it here without widening the clip is a BUILD failure rather than an
/// occluder silently dropped on a non-witness image — which is the failure mode the WCK4 review named
/// and the reason the registry exists at all instead of a hand-written arm per strip.
pub const STRIP_MAX: usize = 3; // PERFHUD2 (B828): the third tenant is the performance overlay (`OVERLAY_SLOT`, file tail), so every registry reader withholds its rect. ⚠ LINE-NEUTRAL: 1 line out, 1 line in.

/// A registered furniture strip.
///
/// One function pointer, and it is the tenant's OWN single geometry accessor — never a second copy of
/// the strip's arithmetic living in `wm`. `rect(pw, ph)` answers `None` for a tenant that is absent
/// on this panel (too short, nothing to show) or absent by configuration (disabled), and `None` is
/// the whole of "costs nothing": no box in the clip, no capacity consumed, no pixel owned.
pub struct Tenant {
    /// The name that appears on this strip's ledger and witness lines.
    pub name: &'static str,
    /// Which edge it anchors to. Carried for the witness rather than the geometry — the tenant has
    /// already applied it — so a capture says WHERE a strip claimed to be without re-deriving it.
    pub edge: Edge,
    /// The tenant's rect on a `pw` x `ph` panel right now, or `None` when absent.
    pub rect: fn(usize, usize) -> Option<Rect>,
}

/// The dock's slot in [`TENANTS`] and in [`rects`]'s output.
pub const DOCK_SLOT: usize = 0;

/// The menu bar's slot in [`TENANTS`] and in [`rects`]'s output.
///
/// Named rather than written as `1` at each use: a witness asserting membership must index the slot
/// its tenant actually occupies, and a registry reordered without moving the index is a fixture that
/// silently starts asserting about the wrong strip.
pub const MENUBAR_SLOT: usize = 1;

/// **The registry.** Order is the composite order: earlier tenants are painted first, so a later one
/// wins an overlap. Today they do not overlap (opposite edges), and `frame_flush`'s `reserve`
/// argument is what keeps that true as tenants are added.
pub static TENANTS: [Tenant; STRIP_MAX] = [
    Tenant {
        name: "dock",
        edge: Edge::Bottom,
        rect: super::dock::strip_rect,
    },
    Tenant {
        name: "menubar",
        edge: Edge::Top,
        rect: super::menubar::strip_rect,
    }, Tenant { name: "perfhud", edge: Edge::Top, rect: super::perfhud::strip_rect }, // PERFHUD2 (B828): the HUD at `OVERLAY_SLOT` (file tail); its rect is what it last painted (lock-free), `None` hidden. ⚠ LINE-NEUTRAL fold, code first.
];

/// Every PRESENT strip's rect on this panel, in registry order, written into `out`.
///
/// Returns how many were present. **The one call `wm::erase_clip` makes** — it replaces the
/// hand-written dock arm that used to be the only furniture the erase knew about, and it is why a
/// second strip is a registry entry rather than a second special case in the occlusion machinery.
///
/// An absent tenant contributes nothing and is not counted, so the runtime occupancy of the clip is
/// the number of strips actually on the glass, not `STRIP_MAX`.
pub fn rects(pw: usize, ph: usize, out: &mut [Option<Rect>; STRIP_MAX]) -> usize {
    let mut n = 0;
    for (k, t) in TENANTS.iter().enumerate() {
        let r = (t.rect)(pw, ph);
        out[k] = r;
        if r.is_some() {
            n += 1;
        }
    }
    n
}

/// The composite seam: every tenant's `compose`, in registry order.
///
/// Returns `true` iff ANY strip painted, which is the caller's obligation to upgrade the pass's
/// cursor tail to `Repaint` — each tenant has already taken the arrow off the panel. The `|` is
/// deliberately not `||`: both tenants must run, because a short-circuit would let the first
/// repainting strip starve the second's damage test for the whole pass.
pub fn compose_all() -> bool {
    // DESKTOPBUILT (B387, R93): the bar, dock and menus are the DESKTOP, an object built at `login ok`
    // (`desktopbuild::build`) — before it is built (the setter, the create-user form, the login screen, after Log
    // Out) nothing of it paints, and what it last painted is vacated. A GLASSEYES bare shot holds the strips as before.
    #[cfg(feature = "login")]
    if crate::boot::shot_bare_held() {
        return false;
    }
    #[cfg(feature = "login")]
    if !super::desktopbuild::built() {
        let a = super::dock::vacate_off();
        let b = if super::menubar::enabled() { false } else { super::menubar::compose() }; // OFF: its own one-shot erase
        return a | b;
    }
    #[cfg(feature = "login")] if super::lock::veiled() { let a = super::dock::vacate_off(); let b = super::menubar::compose(); bar_rollup_tick(); return a | b; } let a = super::dock::compose(); // crawl A 13: under the session lock (BP-video-28) the dock is vacated and no dropdown composes; the bar paints its clock only (menubar's model fold)
    let b = super::menubar::compose();
    // CRYSTAL — the SHARD menu's dropdown is a TRANSIENT surface, not a registered strip tenant (it
    // takes no occlusion slot), so it is not in `TENANTS`/`rects`; but its per-pass compose belongs
    // exactly here, at the furniture tail, so it composites on top of the windows and beside the bar
    // it hangs from. Cheap when closed: two relaxed atomics and a return. The `|` is still not `||`
    // for the same reason — every furniture surface must get its damage test in every pass.
    let c = super::crystal::compose();
    // WINMENU (R21) — the FOCUSED WINDOW's dropdown, on the crystal's exact terms and for the same
    // reason, painted AFTER it so a window menu is the topmost surface on the panel while it is down.
    // Cheap when closed: two relaxed atomics and a return. The `|` is still not `||`.
    let d = super::winmenu::compose();
    // TEARSCOPE — the bar's census speaks from here, at the furniture tail, AFTER every tenant has
    // had its damage test. Rate- and delta-gated (see `bar_rollup_one`), so a pass that changed
    // nothing costs five relaxed loads and five compares.
    bar_rollup_tick();
    a | b | c | d
}

/// **The press seam: every furniture surface's press arm, in COMPOSITE-INVERSE order.** The twin of
/// [`compose_all`], and the one place the furniture layer's routing rule lives.
///
/// Returns `true` iff the press was CONSUMED by furniture, in which case the caller must drop the
/// matching RELEASE (store its DROP sentinel) and return without consulting the window table. `false`
/// means no furniture claimed the point and the window arms get their say.
///
/// # Why this function exists at all (PI-DESK, and the extraction it chose)
///
/// The Pi has a live mouse, so the aarch64 router owed the same two arms x86's
/// `wc_click_route_at` already carried. Two options: copy the arms, or extract them. Copying would
/// have put the ORDERING RULE — the whole content of this seam — in two files that are edited by two
/// different lanes on two different schedules, free to drift, and drifting SILENTLY (the symptom of a
/// stale order is a press landing on the wrong layer, which no gate asserts). So the core is
/// extracted here, arch-neutral, beside `compose_all` — because the order below is not a routing
/// preference, it is the INVERSE of the paint order that function fixes, and the two belong within
/// one screen of each other or they will disagree.
///
/// Both arch routers now call this and neither owns a copy. What stays per-arch is exactly what is
/// per-arch: the edge detection, the press-target latch, and the input rings.
///
/// # The order, and why neither arm can starve the other
///
///  1. **CRYSTAL first**, ahead of the dock and every window arm. An OPEN dropdown is a modal surface
///     composited at the pass tail, on top of everything, so its press must be judged before any
///     layer beneath it. CLOSED, the only points it claims lie in the bar's upper-left corner cell
///     (FITTS-CORNER, `menubar::crystal_corner_abs`) — pixels the bar owns anyway — and it declines
///     every other point, so nothing below it is starved.
///  2. **DOCK second**, still ahead of every window arm, because the dock is composited on top of
///     them: `wm::hit_test` knows nothing of the strip, so a window lying under the dock would
///     otherwise take a press the operator can see landed on a tile. The dock declines every point
///     outside its own strip (`Layout::contains`, the SAME accessor its painter draws from — corners
///     included, which is why a corner hit-tests as desktop), and the strip is auto-sized to its tiles
///     and drawn only when there is at least one, so a bare desktop has no dock to swallow anything.
///
/// There is no point at which two arms both answer "mine". That is a property of the accessors, not a
/// tie-break policy: each arm asks the same rect its own painter drew.
///
/// # The click grammar is NOT relaxed here
///
/// A furniture press is an instruction to the WINDOW SYSTEM, never app input — the same law the close
/// and chrome arms follow — so it is consumed and its release is dropped rather than delivered into
/// whatever holds focus after the raise. A dock press SELECTS (raises, un-hides, hands over the
/// keyboard) and acknowledges on the wire; it does not stop, start or kill anything. Nothing in this
/// seam touches a running program's execution.
///
/// # WINMENU (R21) — a THIRD arm, and it goes FIRST
///
/// The window-menu dropdown is the same kind of modal surface the SHARD menu is, composited after it,
/// so by the rule above it must be judged before it. But the ordering is load-bearing for a second,
/// sharper reason: `wm::MENU_OCC_MAX` reserves capacity for exactly ONE open dropdown. Putting
/// `winmenu` second would let a press land on the crystal's CLOSED corner arm while a window menu was
/// still down — two modal surfaces, one occluder slot. First, it consumes every press while its menu
/// is open, so that cannot happen; and its own CLOSED arm declines every point while the SHARD menu
/// is open, so the crystal keeps its dismiss-outside press. The invariant is therefore a property of
/// this order plus those two declines, and it is what `menubar::open_dropdown_rect` reads.
#[inline]
pub fn press_route(x: i32, y: i32) -> bool {
    #[cfg(feature = "login")] if crate::fs::users::screen_press(x, y) { return true; } super::notify::bell_press_at(x, y) || super::winmenu::press_at(x, y) || super::crystal::press_at(x, y) || super::dock::press_at(x, y) // SO36/SO44 — THE SESSION GATE, a NEW FIRST TERM ahead of the three furniture arms and therefore ahead of every window arm in both routers. Written as a short-circuiting `if` rather than a fourth `||` operand for one reason: `#[cfg]` cannot gate an operand of `||`, and the whole session model must vanish knob-off (`./arroyo knoboff login`). The semantics are the OR-chain's exactly — first term true, nothing below it is evaluated. ⚠ LINE-NEUTRAL fold, statement BEFORE the line's first `//` (LEDGER P7).
}

/// **The KEY seam: every furniture surface's `<Esc>` arm.** The twin of [`press_route`], extracted for
/// its reason.
///
/// Both arch routers asked `crystal::key_escape` by name, ahead of the focus ring, because a modal
/// surface must get Escape before the focus ring can TAB the desktop out from under it. R21 gives the
/// panel a SECOND modal surface, and a second name at each of two call sites in two files edited by
/// two lanes is the drift `press_route`'s own header was written about. So the question moves here and
/// the routers ask one thing.
///
/// Consumes a bare `Esc` while a menu is open, and the walk keys while a menu sheet is open (F39MENUKEYSONE); the rest, and keys with
/// nothing down, falls straight through, so a boot that never opens a menu is byte-alike in behaviour.
#[inline]
pub fn key_escape(ev: crate::pal::Event) -> bool {
    super::crystal::key_escape(ev) || super::winmenu::key_escape(ev) || super::crystal::key_walk(ev) || super::winmenu::key_walk(ev) || super::dock::menu_key(ev) // F39MENUKEYSONE (B1123): Up/Down/PageUp/PageDown/Return walk an open menu sheet on ONE walker (`crystal::walk`); the dock tile menu gains Escape
}

// ---------------------------------------------------------------------------
// Compile-time sanity
// ---------------------------------------------------------------------------

#[allow(dead_code)] pub(crate) fn uimetrics_sanity(ck: &mut super::metrics::Sane) {
    // A registry with no room for the tenants declared above is a registry that silently drops one.
    const _: () = assert!(STRIP_MAX >= 1);
    // Every named slot must be inside the registry, or a witness indexes past its own tenant table.
    const _: () = assert!(DOCK_SLOT < STRIP_MAX);
    const _: () = assert!(MENUBAR_SLOT < STRIP_MAX);
    const _: () = assert!(DOCK_SLOT != MENUBAR_SLOT);
    // The scratch must hold the widest strip any constructor can hand the painter. `frame_flush`
    // returns the panel's full width, so this is the panel bound the painter declines above.
    const _: () = assert!(MAX_STRIP_W >= 2048);
    // A margin of zero would make `frame_centred` and `frame_flush` the same function.
    ck.t(PAD() > 0);
}

// ---------------------------------------------------------------------------
// TEARSCOPE — the BAR's own census
// ---------------------------------------------------------------------------
//
// # Why this exists, and what the render9 capture proved was missing
//
// Peter, at the bench on the render9 flight, 2026-09-07: *"there was major tearing on the ends of the
// taskbar when i closed pulse that went away when i reopened"*. The capture
// (`~/unaos-bench/capture/line-acm0/orin.log`, boot at lines 106765..126738) carries 530
// `scope=window` rollups, 363 `scope=live`, 5 `scope=desktop` and ONE `scope=fills`. **There is no
// `bar` scope and there never was.** The only `torn=` counter on the wire for that boot belonged to
// `[wc-h] rollup … scope=window`, which measures a WINDOW's staged present: torn=0 across the
// close (emits 22/23), torn=1 at emits 30-36 ~20 s later. `[wc-k] rollup scope=fills`, which does
// carry a `torn=` over the DESKTOP-erase path, is a one-shot at its fourth sample: it printed at
// line 108593 and the close happened at 111570, ~3000 lines later, with nothing to re-read it.
//
// So the bar had no instrument at all, and this is it.
//
// # What owns the bar's pixels, and why the metrics are the ones they are
//
// [`paint`] is the single front-buffer writer for every furniture surface — dock, menubar, and the
// two transient dropdowns. It composes each row in cached RAM and `blit`s it straight into the
// SCAN-OUT; there is no back buffer and no compositor present in front of it. That is the
// load-bearing difference from a window, and it is why `torn=` here is a stronger claim than the
// `[wc-h]` one rather than a weaker one: a window's pixels are staged and published, a strip's are
// written under the beam. The definition is `wcg::erase_note`'s, unchanged — a present whose
// wall-clock duration exceeds the time the beam spends on the rows it covered
// (`rectscan_us = FRAME_US * h / panel_h`) could have been overtaken.
//
// **`torn=` is nevertheless not the metric that scores Peter's episode, and saying so is the point.**
// A bar is short. The dock on the bench panel is ~64 rows of 1200, so `rectscan_us` is ~889 µs and
// the measured `paint=124us` on the render9 `[dock] live` lines sits comfortably under it. `torn=` on
// a healthy bar reads 0 STRUCTURALLY, and an instrument whose headline number cannot move is the
// defect this arc was sent to remove. It is kept because it is honest, cheap, and the one thing that
// would catch a genuinely slow bar paint — but the census below carries the fields that actually
// distinguish *"repainted correctly"* from *"left stale"* over the span a shrinking strip uncovers.
//
// # The uncovered span, which is what "the ends of the taskbar" names
//
// The dock is `frame_centred(Edge::Bottom, …)` (`super::dock::Layout::for_panel`, via
// [`frame_centred`]) and is AUTO-SIZED TO ITS TILES. Close a window and the tile count changes, so
// the strip narrows — and because it is CENTRED, the pixels it stops owning are at BOTH ENDS.
// `dock`'s own comment names the symptom, written before any instrument could see it: *"a strip that
// shrinks … would leave its old ends standing on the panel until something else happened to paint
// over them"*. [`erase_rect`] is the only thing that repaints them, and it can DECLINE (a contended
// [`SCRATCH`], a surface that is not ready).
//
// [`vacate`] is [`erase_rect`] with that question asked out loud. It computes the UNCOVERED area —
// the part of the old rect the new rect does not cover — so a strip that GROWS (old inside new, the
// common case through a boot) correctly owes nothing, and only a shrink or a move can move the
// counters that matter. `owed=` records whether the CALLER keeps the debt when the erase declines: a
// site that re-publishes its slot regardless has FORGOTTEN the span, and no later pass is coming
// back for it.
//
// # What is deliberately NOT claimed
//
// `flat=` counts an uncovered span that WAS erased, successfully, to flat `wm::DESKTOP_BG` — which is
// the only colour [`erase_rect`] paints — with no backdrop repaint requested.
//
// # CURSORBG — the render11 capture answered the question this paragraph left open
//
// The sentence above used to end: *"whether it is what Peter saw is a question for the next capture,
// not for this comment. `super::crystal` and `super::winmenu` already call their own
// `repaint_vacated` after an erase and are the precedent; `dock` and `menubar` do not."*
//
// The next capture came (`boot-render11-B-full.log`, 2026-09-08) and it reads
// `[strip] rollup tenant=dock scope=bar … scene=yes … uncovered=6 uncovered_px=33696 unerased=0
// forgotten=0 flat=6 flat_px=33696 -> FLAT-VACATE`: six shrinks, every erase successful, 33 696
// panel pixels painted flat desktop colour with nothing told. Peter, the same boot: *"tearing and
// background drawing issue"*. So the two named tenants got the `repaint_vacated` the other two
// already had — [`restore_vacated`], called from [`vacate`] — and `flat=` became the counter for a
// span that could NOT be handed back rather than for one nobody tried to hand back.
//
// **This module still only counts on the paths it counted before.** [`vacate`] returns exactly what
// [`erase_rect`] returned, and every caller uses it exactly as it used the call it replaced; what is
// new is the damage propagation the erase always owed and never made.

/// One 60 Hz frame, in microseconds — the constant `[wc-h]` and `[wc-k]` both print as `frame_us=`.
///
/// Duplicated rather than imported: `super::wcg` is `#[cfg(feature = "witness")]` and this module is
/// not, and the bar's census has to reach the METAL image — which is built WITHOUT `witness` — or it
/// is not a claim about the panel Peter watches. `wcg::FRAME_US` is the original; the two must stay
/// equal, and this is the only copy.
const FRAME_US: u64 = 16_667;

/// Decline reason: a LEAF lock this pass needs was contended, so it painted nothing — the shared [`SCRATCH`], or (since LOCKFIX B1) the PANEL itself, refused by `video::panel_snapshot` because this primitive runs MASKED in the present tail and may not wait there. One bucket for both deliberately: the operator-visible effect is identical (nothing painted, signature unmatched, next pass repaints) and splitting it would add a counter and a rollup field for a distinction no reader acts on.
const DECL_LOCK: usize = 0;
/// Decline reason: the surface is not ready.
const DECL_READY: usize = 1;
/// Decline reason: the surface is not the 4-byte word layout the row-run path covers.
const DECL_WORD: usize = 2;
/// Decline reason: a zero, oversized, or off-panel rect.
const DECL_GEOM: usize = 3;

/// How many decline reasons [`paint`] has. One per arm, and the array is indexed by the constants
/// above, so an arm added without a constant fails the BUILD rather than landing in the wrong bucket.
const DECL_KINDS: usize = 4;

/// How many tenants the census tracks: the two registered strips, the two transient dropdowns that
/// also paint through [`paint`], and a catch-all.
const BAR_SLOTS: usize = 5;

/// The census slot names, in slot order. Slot [`BAR_OTHER`] catches a name this table does not know,
/// so a furniture surface added without touching this array is REPORTED under `tenant=other` rather
/// than silently dropped.
const BAR_NAMES: [&str; BAR_SLOTS] = ["dock", "menubar", "crystal", "winmenu", "other"];

/// The catch-all slot. See [`BAR_NAMES`].
const BAR_OTHER: usize = 4;

/// How often a tenant's `scope=bar` rollup may speak. The [`Ledger`]'s own cadence, so a capture
/// carries the census and the cost ledger for the same strip side by side and at the same rate.
const BAR_ROLLUP_US: u64 = ROLLUP_PERIOD_US;

/// One-shot latch: the STALE-ENDS evidence line has been printed for this tenant.
///
/// The rollup is rate-limited to [`BAR_ROLLUP_US`] and Peter's episode is instantaneous, so the COUNT
/// lives on the rollup and the EVIDENCE gets its own line at the moment it happens. That is
/// `[wc-k] rollup scope=starve`'s precedent, adopted for its reason: a verdict is only worth having
/// if the boot can still trip it after the rollup has spoken.
const SAID_STALE: u64 = 1;
/// One-shot latch for the retryable half of the same fault.
const SAID_UNERASED: u64 = 2;
/// One-shot latch for a bar present that outran the beam.
const SAID_TORN: u64 = 4;
/// CURSORBG — one-shot latch for the first uncovered span this tenant handed back to its owners.
/// The positive twin of [`SAID_STALE`], and it is on the wire for the same reason: the rollup is
/// rate-limited, so the moment the mechanism first runs gets its own line.
const SAID_RESTORE: u64 = 8;
/// B74 — one-shot latch for the first debt a tenant paid: a vacate that declined was retried on a
/// later pass and erased. The wire shows the mechanism ran, once, beside the UNERASED/STALE lines.
const SAID_SETTLED: u64 = 16;

/// Per-tenant bar census.
///
/// Every field is a MONOTONE TOTAL, incremented once per event at record time; nothing here is a
/// delta and printing does not reset it. A rollup line is therefore a snapshot, and the reader's rule
/// is `[wc-h]`'s: take the GREATEST `emit=` for each `tenant=`, never sum lines.
struct BarCensus {
    paints: AtomicU64,
    paint_px: AtomicU64,
    maxpaint_us: AtomicU64,
    minpaint_us: AtomicU64,
    scan_us: AtomicU64,
    torn: AtomicU64,
    declines: AtomicU64,
    decl: [AtomicU64; DECL_KINDS],
    vacates: AtomicU64,
    uncovered: AtomicU64,
    uncovered_px: AtomicU64,
    unerased: AtomicU64,
    unerased_px: AtomicU64,
    forgotten: AtomicU64,
    flat: AtomicU64,
    flat_px: AtomicU64,
    /// CURSORBG — uncovered spans handed back to their owners (window damage + a desktop present
    /// request) rather than left standing as flat desktop colour. `restored + flat == uncovered`
    /// over every span whose erase succeeded.
    restored: AtomicU64,
    restored_px: AtomicU64, owed_rect: AtomicU64, settled: AtomicU64, // B74: the one vacate this tenant still OWES (packed rect, 0 = none) and how many debts were paid
    /// BEAM (orin 26) — paints with a beam observation, microseconds the hold spun for them, and
    /// the exposure census `wcg` keeps for windows (see `H_BEAMCROSS`), here for the bars.
    beamobs: AtomicU64,
    beamwait_us: AtomicU64,
    beamcross_ppk: AtomicU64,
    rect: AtomicU64,
    emit: AtomicU64,
    t0: AtomicU64,
    last: AtomicU64,
    lastcensus: AtomicU64,
    said: AtomicU64,
}

impl BarCensus {
    const fn new() -> BarCensus {
        BarCensus {
            paints: AtomicU64::new(0),
            paint_px: AtomicU64::new(0),
            maxpaint_us: AtomicU64::new(0),
            // `u64::MAX` is the "no sample yet" sentinel, printed as `0`. A real present cannot reach
            // it, so the sentinel is unambiguous — `wcg::H_MINPRES`'s convention.
            minpaint_us: AtomicU64::new(u64::MAX),
            scan_us: AtomicU64::new(0),
            torn: AtomicU64::new(0),
            declines: AtomicU64::new(0),
            decl: [
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
            ],
            vacates: AtomicU64::new(0),
            uncovered: AtomicU64::new(0),
            uncovered_px: AtomicU64::new(0),
            unerased: AtomicU64::new(0),
            unerased_px: AtomicU64::new(0),
            forgotten: AtomicU64::new(0),
            flat: AtomicU64::new(0),
            flat_px: AtomicU64::new(0),
            restored: AtomicU64::new(0),
            restored_px: AtomicU64::new(0), owed_rect: AtomicU64::new(0), settled: AtomicU64::new(0),
            beamobs: AtomicU64::new(0),
            beamwait_us: AtomicU64::new(0),
            beamcross_ppk: AtomicU64::new(0),
            rect: AtomicU64::new(0),
            emit: AtomicU64::new(0),
            t0: AtomicU64::new(0),
            last: AtomicU64::new(0),
            lastcensus: AtomicU64::new(0),
            said: AtomicU64::new(0),
        }
    }

    /// Every event this tenant has had. The quantity the rollup's delta gate is taken over — "nothing
    /// new to say, say nothing", which is what keeps an idle desktop silent.
    fn total(&self) -> u64 {
        self.paints
            .load(Ordering::Relaxed)
            .wrapping_add(self.declines.load(Ordering::Relaxed))
            .wrapping_add(self.vacates.load(Ordering::Relaxed))
    }
}

/// One census per tenant slot. `static` rather than per-tenant declarations for the reason
/// [`TENANTS`] is a registry: a tenant added without a census would be invisible, and the catch-all
/// slot makes that impossible.
static BARS: [BarCensus; BAR_SLOTS] = [
    BarCensus::new(),
    BarCensus::new(),
    BarCensus::new(),
    BarCensus::new(),
    BarCensus::new(),
];

/// Which census slot a tenant name occupies.
///
/// Four short byte-slice comparisons on a `&'static str` literal, on a path that runs only when a
/// strip actually paints, declines or vacates — never per pixel, never per row, and never on the pass
/// that finds its signature unchanged.
fn bar_slot(name: &str) -> usize {
    let mut k = 0;
    while k < BAR_OTHER {
        if BAR_NAMES[k].as_bytes() == name.as_bytes() {
            return k;
        }
        k += 1;
    }
    BAR_OTHER
}

/// Note that this tenant has been seen, so `age_ms=` has an origin.
///
/// `compare_exchange` from `0`, never a plain store: the origin must be the FIRST record, and a later
/// store would silently reset the age and make every subsequent rollup read like a startup burst.
#[inline]
fn bar_seen(c: &BarCensus) {
    if c.t0.load(Ordering::Relaxed) == 0 {
        let _ =
            c.t0.compare_exchange(0, crate::arch::now_cycles(), Ordering::Relaxed, Ordering::Relaxed);
    }
}

/// TEARSCOPE — record a [`paint`] that declined, and return the `false` the caller was already
/// returning.
///
/// **The return value is the whole contract.** This function exists so a decline can be counted
/// without an `if` appearing at four arms of [`paint`], and it changes nothing about what [`paint`]
/// does: every arm that called it returned `false` before this arc and returns `false` now.
fn bar_decline(name: &str, reason: usize) -> bool {
    let c = &BARS[bar_slot(name)];
    bar_seen(c);
    c.declines.fetch_add(1, Ordering::Relaxed);
    c.decl[reason].fetch_add(1, Ordering::Relaxed);
    false
}

/// TEARSCOPE — record a completed [`paint`]: what it covered, what the present cost, and whether that
/// present outran the beam over the rows it wrote.
fn bar_painted(name: &str, r: Rect, cyc: u64, panel_h: usize) {
    let (_, _, w, h) = r;
    let c = &BARS[bar_slot(name)];
    bar_seen(c);
    let present_us = cycles_to_us(cyc);
    // `wcg::erase_note`'s arithmetic, and its deliberate bias toward NOT reporting a tear: `FRAME_US`
    // includes blanking the beam does not spend on visible rows, so the real scan time of these rows
    // is SHORTER than the figure the present is compared against, and a `torn=0` near the threshold
    // is not a proof of safety.
    let rectscan_us = if panel_h == 0 { 0 } else { FRAME_US * h as u64 / panel_h as u64 };
    c.paints.fetch_add(1, Ordering::Relaxed);
    c.paint_px.fetch_add((w as u64) * (h as u64), Ordering::Relaxed);
    c.maxpaint_us.fetch_max(present_us, Ordering::Relaxed);
    c.minpaint_us.fetch_min(present_us, Ordering::Relaxed);
    c.scan_us.store(rectscan_us, Ordering::Relaxed);
    c.rect.store(pack_rect(Some(r)), Ordering::Relaxed);
    // BEAM (orin 26) — the exposure on every paint, and the observation `paint`'s bracket
    // recorded, which decides `torn=` where it exists; the duration predicate only where it does
    // not. The same split `wcg::stage_note` makes, for the same reason (TEAR-DIAG).
    c.beamcross_ppk.fetch_add(super::beam::exposure_ppk(present_us, rectscan_us), Ordering::Relaxed);
    let obs = super::beam::take_last();
    let torn = match obs {
        Some(o) => {
            c.beamobs.fetch_add(1, Ordering::Relaxed);
            c.beamwait_us.fetch_add(o.waited_us as u64, Ordering::Relaxed);
            o.torn
        }
        None => present_us > rectscan_us,
    };
    if torn {
        let n = c.torn.fetch_add(1, Ordering::Relaxed) + 1;
        if c.said.fetch_or(SAID_TORN, Ordering::Relaxed) & SAID_TORN == 0 {
            serial_println!(
                "[strip] paint tenant={} box={}x{} present_us={} rectscan_us={} beam={} torn={} -> AT-RISK",
                name,
                w,
                h,
                present_us,
                rectscan_us,
                match obs { Some(o) => BeamFmt(Some((o.vs, o.ve, o.vt))), None => BeamFmt(None) },
                n
            );
        }
    }
}

/// BEAM — `beam=` for the strip's lines: `vs..ve/vt` observed, `blind` otherwise.
struct BeamFmt(Option<(u32, u32, u32)>);

impl core::fmt::Display for BeamFmt {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some((vs, ve, vt)) => write!(f, "{}..{}/{}", vs, ve, vt),
            None => f.write_str("blind"),
        }
    }
}

/// The area of `old` that `new` does not cover — the span a shrinking or moving strip UNCOVERS, in
/// pixels. `0` for a strip that grew over its own old rect, which owes nothing.
///
/// Both rects are axis-aligned, so the uncovered area is exactly `area(old) - area(old ∩ new)`. A
/// `new` of `None` is a strip going away entirely, which uncovers all of `old`.
fn bar_uncovered(old: Rect, new: Option<Rect>) -> u64 {
    let (ox, oy, ow, oh) = old;
    let area = (ow as u64) * (oh as u64);
    let Some((nx, ny, nw, nh)) = new else {
        return area;
    };
    let x0 = ox.max(nx);
    let y0 = oy.max(ny);
    let x1 = (ox + ow).min(nx + nw);
    let y1 = (oy + oh).min(ny + nh);
    if x1 <= x0 || y1 <= y0 {
        return area;
    }
    area - ((x1 - x0) as u64) * ((y1 - y0) as u64)
}

/// CURSORBG — **hand a just-vacated span back to its OWNERS.** The pair every other `DESKTOP_BG`
/// writer in this subsystem already makes, brought to the two strips that did not make it.
///
/// # What [`erase_rect`] cannot do, and why nobody noticed
///
/// `erase_rect` paints flat [`wm::DESKTOP_BG`] and returns. That is the right colour for the pixels a
/// strip vacated **only if nothing was under the strip**, and on this arch something routinely is:
/// `wm::occ_clip` is structurally `OccClip::none` on aarch64 (PARITY §6.2), so a window blit paints
/// straight over the dock and a window may legitimately lie under the strip's ends. Painting those
/// ends flat stamps a HOLE over that window, and no later pass is coming for it — `damage_intersecting`
/// was never called, so the compositor does not know the row is dirty, and no desktop present was
/// requested, so the backdrop layer does not know either.
///
/// This is not a new mechanism; it is the one three other sites already use, written down once:
///
/// ```text
///   wm.rs        drain_deferred      stage_fill(DESKTOP_BG) -> damage_intersecting + request_present_rect
///   crystal.rs   repaint_vacated     erase_rect             -> damage_intersecting + request_full_present
///   winmenu.rs   repaint_vacated     erase_rect             -> damage_intersecting + request_full_present
/// ```
///
/// `crystal`'s own header states the argument verbatim for its dropdown: *"`strip::erase_rect`'s
/// `DESKTOP_BG` does not restore those windows or the desktop content beneath — it stamps a HOLE over
/// them"*. A dock that shrinks uncovers its ends for exactly the same reason a dismissed dropdown
/// uncovers its box, and this module's own census note named `dock` and `menubar` as the two tenants
/// that had no such call.
///
/// # Rect, not flag
///
/// `request_present_rect` is DRAG-PI M1's narrow twin of `request_full_present`, and `drain_deferred`
/// is the precedent that chose it: the desktop content that needs restoring is the content the erase
/// just covered, which is this box and nothing outside it. The queue MERGES on overflow rather than
/// dropping, so the desktop layer is always asked for a superset of the vacated span and never for
/// less — no span can be lost to queue pressure.
///
/// Returns whether the handback was made. `false` only for a degenerate rect, and it is what keeps
/// `flat=` a live counter rather than a field this arc retired: a span erased with no handback behind
/// it is still reportable, and the rollup still fails it.
fn restore_vacated(r: Rect) -> bool {
    let (x, y, w, h) = r;
    if w == 0 || h == 0 {
        return false;
    }
    // Order is `drain_deferred`'s: the window layer first, then the backdrop. Neither call blocks on
    // a lock this module holds — `SCRATCH` was released by `erase_rect` before it returned, and the
    // two locks these take (`wm::TABLE`, `screen::PRESENT_RECTS`) are the same pair the compositor's
    // own drain takes from inside a masked present.
    wm::damage_intersecting(x, y, w, h);
    super::screen::request_present_rect(x, y, w, h);
    true
}

/// **Erase a rect a strip has VACATED, and say what became of the span it uncovered.**
///
/// A thin accounting wrapper over [`erase_rect`]: it calls it, returns exactly what it returned, and
/// counts. `new` is the rect this tenant is about to own (`None` when the strip is going away
/// entirely), and only the part of `old` that `new` does not cover can be left stale.
///
/// `owed` is the CALLER's debt policy, and it is what separates a latency cost from a defect:
///
///  * `owed = true` — the caller keeps its [`Slot`] until the erase has actually painted, so a
///    decline stays visible and the next pass retries. `super::crystal`'s dismiss arm is the
///    precedent, and its own comment is the argument: clearing the slot first *"turned that decline
///    into a silent loss"*.
///  * `owed = false` — the caller re-publishes its slot regardless of what this returned, so a
///    decline here is a span nothing is coming back for. That is `forgotten=`, and it is the field
///    Peter's episode is scored on.
///
/// **This function does not retry, defer, or hold anything.** Making a declined vacate arrive is a
/// change to the damage discipline and belongs to a different arc; this one measures.
pub fn vacate(name: &str, old: Rect, new: Option<Rect>, owed: bool) -> bool {
    vacate_by(name, old, new, owed, "vacate", "-")
}

/// DOCKGONE (B498) — [`vacate`] with its CALLER named on the wire (`by=`, `reason=`), and the erase cut to the
/// UNCOVERED BANDS: `old` minus `old ∩ new` ([`uncovered_bands`]), never a pixel `new` owns. Flight 27's dock vacate
/// erased its whole 2770-wide box, the 2496 it was about to repaint included; a paint that then declined left the
/// strip flat with nothing owing it a pass. A grow uncovers nothing and now erases nothing.
pub fn vacate_by(name: &str, old: Rect, new: Option<Rect>, owed: bool, by: &str, reason: &str) -> bool {
    let c = &BARS[bar_slot(name)];
    bar_seen(c);
    c.vacates.fetch_add(1, Ordering::Relaxed);
    let px = bar_uncovered(old, new);
    let (bands, nb) = match new { Some(n) => uncovered_bands(old, n), None => ([old, (0, 0, 0, 0), (0, 0, 0, 0), (0, 0, 0, 0)], 1) };
    let mut erased = true;
    for b in bands[..nb].iter() {
        erased &= erase_rect(*b);
    }
    if px == 0 {
        // A grow: the new rect covers every pixel the old one held, so nothing is uncovered and a
        // declined erase costs the panel nothing. Counted as a vacate and excluded from every risk
        // field — which is also why a boot's dock, which grows tile by tile, cannot spend the
        // evidence latches before the operator's first close.
        return erased;
    }
    c.uncovered.fetch_add(1, Ordering::Relaxed);
    c.uncovered_px.fetch_add(px, Ordering::Relaxed);
    let (ox, oy, ow, oh) = old;
    if !erased {
        c.unerased.fetch_add(1, Ordering::Relaxed); c.owed_rect.store(pack_rect(Some(old)), Ordering::Relaxed); // B74: the debt is REMEMBERED here, whatever `owed` says — `settle` retries it on the tenant's next paint pass
        c.unerased_px.fetch_add(px, Ordering::Relaxed);
        if !owed {
            let n = c.forgotten.fetch_add(1, Ordering::Relaxed) + 1;
            if c.said.fetch_or(SAID_STALE, Ordering::Relaxed) & SAID_STALE == 0 {
                serial_println!(
                    "[strip] vacate tenant={} box={}x{}+{}+{} uncovered_px={} erased=no owed=no forgotten={} by={} reason={} -> STALE-ENDS",
                    name, ow, oh, ox, oy, px, n, by, reason
                );
            }
        } else if c.said.fetch_or(SAID_UNERASED, Ordering::Relaxed) & SAID_UNERASED == 0 {
            serial_println!(
                "[strip] vacate tenant={} box={}x{}+{}+{} uncovered_px={} erased=no owed=yes by={} reason={} -> UNERASED",
                name, ow, oh, ox, oy, px, by, reason
            );
        }
        return erased;
    }
    // Erased — to flat `wm::DESKTOP_BG`, which is the only colour [`erase_rect`] paints.
    //
    // CURSORBG — **and now HANDED BACK, which is what render10's census asked for and render11
    // convicted.** `flat=` used to be the end of this path: the span was painted flat and nothing was
    // told, so `[strip] rollup tenant=dock … flat_px=33696 -> FLAT-VACATE` on the render11 boot
    // described 33 696 panel pixels of desktop colour standing where the layers underneath belong.
    // [`restore_vacated`] is the pair every other `DESKTOP_BG` writer in this subsystem already makes
    // (`wm::drain_deferred`, `crystal::repaint_vacated`, `winmenu::repaint_vacated`); the dock and the
    // menu bar were the two that did not, which is exactly what this module's own census note said.
    //
    // The counters split on the ANSWER rather than on the board: `restored` is a span handed back,
    // `flat` is a span left flat. So `flat=0` is the fixed state on every board, and `flat > 0` means
    // a handback was asked for and could not be made — which is a defect the rollup must still be
    // able to report, not a case this arc made unreachable.
    let mut handed = nb > 0;
    for b in bands[..nb].iter() {
        handed &= restore_vacated(*b);
    }
    if handed {
        c.restored.fetch_add(1, Ordering::Relaxed);
        c.restored_px.fetch_add(px, Ordering::Relaxed);
        if c.said.fetch_or(SAID_RESTORE, Ordering::Relaxed) & SAID_RESTORE == 0 {
            serial_println!(
                "[strip] vacate tenant={} box={}x{}+{}+{} uncovered_px={} erased=yes src={} by={} reason={} -> SCENE-RESTORE",
                name, ow, oh, ox, oy, px,
                if super::desktop_scene_owns_backdrop() { "scene" } else { "flat" }, by, reason
            );
        }
    } else {
        c.flat.fetch_add(1, Ordering::Relaxed);
        c.flat_px.fetch_add(px, Ordering::Relaxed);
    }
    erased
}

/// B74 — pay the debt a declined `vacate` left. A tenant calls this on EVERY paint pass, before its
/// own vacate: if a previous pass's erase declined (panel or scratch lock busy, `-> UNERASED` /
/// `-> STALE-ENDS` on the wire), the old box is retried against the tenant's current rect with
/// `owed = true`; success clears the debt and says so once (`-> DEBT-PAID`), a second decline leaves
/// it for the next pass. Before this the return of `vacate` was discarded at both furniture call
/// sites and the uncovered pixels stayed stale (TEARSCOPE's finding, rmbp-ledger B74 → A5).
pub fn settle(name: &str, new: Option<Rect>) -> bool {
    let c = &BARS[bar_slot(name)];
    let v = c.owed_rect.load(Ordering::Relaxed);
    if v == 0 {
        return false;
    }
    let old = unpack_rect(v);
    if !vacate_by(name, old, new, true, "strip::settle", "debt") {
        return false;
    }
    c.owed_rect.store(0, Ordering::Relaxed);
    c.settled.fetch_add(1, Ordering::Relaxed);
    if c.said.fetch_or(SAID_SETTLED, Ordering::Relaxed) & SAID_SETTLED == 0 {
        serial_println!(
            "[strip] settle tenant={} box={}x{}+{}+{} erased=yes -> DEBT-PAID",
            name, old.2, old.3, old.0, old.1
        );
    }
    true
}

/// TEARSCOPE — emit every tenant's `scope=bar` rollup that owes one.
///
/// ### Reachability, and how it is guaranteed rather than assumed
///
/// [`compose_all`] is the sole call site, and it has itself exactly one caller —
/// `wm::composite_pass_half`, the furniture seam, the pass's last layer under the sprite. So this
/// runs on exactly the population it reports on: a strip that is composing is a strip whose census is
/// being read. It needs no timer, no thread and no new call site.
///
/// The corollary matters as much: a board that never composites never prints a line, and on the Orin
/// the render task does not drive `wm::composite` itself. That it nevertheless runs there is not
/// assumed — the render9 capture carries 183 `[dock] live` and 184 `[menubar] live` lines in one
/// boot, and those come from [`Ledger::tick`] on this same seam.
fn bar_rollup_tick() {
    let mut k = 0;
    while k < BAR_SLOTS {
        bar_rollup_one(k);
        k += 1;
    }
}

/// One tenant's `scope=bar` line, if it owes one.
fn bar_rollup_one(k: usize) {
    let c = &BARS[k];
    // Delta gate first — nothing new to say, say nothing. One relaxed load and a compare on the
    // common case, which is an idle desktop arriving here at composite rate. A tenant that has never
    // been seen is silent for the whole boot, which is how an absent strip stays free.
    let total = c.total();
    if total == 0 || total == c.lastcensus.load(Ordering::Relaxed) {
        return;
    }
    // Rate gate, on the free-running counter rather than a pass count, so the cadence is the same
    // whether the panel is idle or busy. `last == 0` is the first line and is not held back.
    let last = c.last.load(Ordering::Relaxed);
    let now = crate::arch::now_cycles();
    if last != 0 && cycles_to_us(now.saturating_sub(last)) < BAR_ROLLUP_US {
        return;
    }
    // Arm: exactly one core proceeds. The loser observed the same `last`, its swap fails, and it
    // returns without printing — which is correct, because the counters are shared and its line would
    // have carried the same census.
    if c.last.compare_exchange(last, now, Ordering::AcqRel, Ordering::Relaxed).is_err() {
        return;
    }
    c.lastcensus.store(total, Ordering::Relaxed);
    let emit = c.emit.fetch_add(1, Ordering::Relaxed) + 1;
    let t0 = c.t0.load(Ordering::Relaxed);
    let age_ms = if t0 == 0 { 0 } else { cycles_to_us(now.saturating_sub(t0)) / 1000 };
    let (x, y, w, h) = unpack_rect(c.rect.load(Ordering::Relaxed));
    let forgotten = c.forgotten.load(Ordering::Relaxed);
    let unerased = c.unerased.load(Ordering::Relaxed);
    let torn = c.torn.load(Ordering::Relaxed);
    let flat = c.flat.load(Ordering::Relaxed);
    // CURSORBG — the two halves of "what became of every uncovered span whose erase succeeded".
    let restored = c.restored.load(Ordering::Relaxed);
    let uncovered = c.uncovered.load(Ordering::Relaxed);
    let declines = c.declines.load(Ordering::Relaxed);
    // Whether a flat `DESKTOP_BG` slab is VISIBLE at all: on a scene-owned backdrop it stands where
    // scene content belongs, and on a flat one it is the same colour as its surroundings. A field
    // rather than a term folded into the counts, because it is a property of the BOARD and everything
    // else on the line is a property of the bar.
    let scene = super::desktop_scene_owns_backdrop();
    // Precedence, worst and most specific first.
    //
    //  * STALE-ENDS — an uncovered span whose erase declined at a site that then re-published its
    //    slot. Those panel rows hold the departed strip's pixels and NO later pass is coming for
    //    them. It outranks everything below because every other term describes a repaint that
    //    happened — late, or flat, or fast; this one describes a repaint that did not happen and
    //    will not.
    //  * UNERASED — the same decline where the caller kept the debt. Still owed, so still arriving.
    //  * AT-RISK — a bar present outran the beam over its own rows. Below the two above because a
    //    torn frame is replaced by the next one and a stale span is not.
    //  * FLAT-VACATE — every uncovered span WAS erased, to flat desktop colour, on a board whose
    //    backdrop is a SCENE. Reported, never forbidden: it is a colour question, and the capture is
    //    what settles whether it is visible.
    //  * DECLINED — a paint declined. One decline is a fact to report, not a boot to fail.
    let verdict = if forgotten > 0 {
        "STALE-ENDS"
    } else if unerased > 0 {
        "UNERASED"
    } else if torn > 0 {
        "AT-RISK"
    } else if scene && restored < uncovered {
        // CURSORBG — the term MOVED, and the move is the arc. It used to be `flat > 0 && scene`: an
        // uncovered span erased to desktop colour on a scene board, reported and permitted. Now every
        // successful erase either hands its span back (`restored`) or is counted `flat`, and the
        // question the verdict asks is the one that matters — did EVERY uncovered span get an owner?
        // `restored < uncovered` catches a flat leftover, a declined erase, and a forgotten span
        // alike, and it is falsifiable by construction: revert `restore_vacated`'s call and the
        // render11 dock reads `uncovered=6 restored=0 flat=6 -> FLAT-VACATE` again.
        "FLAT-VACATE"
    } else if declines > 0 {
        "DECLINED"
    } else {
        "CLEAN"
    };
    let minp = c.minpaint_us.load(Ordering::Relaxed);
    crate::census_println!(
        "[strip] rollup tenant={} scope=bar emit={} age_ms={} rect={}x{}+{}+{} scene={} pop=all-paints paints={} paint_px={} torn={} beam={} beamobs={} beamwait_us={} beamcross_ppk={} maxpaint_us={} minpaint_us={} rectscan_us={} declines={} decl_lock={} decl_ready={} decl_word={} decl_geom={} pop=vacates vacates={} uncovered={} uncovered_px={} unerased={} unerased_px={} forgotten={} flat={} flat_px={} restored={} restored_px={} pop=constant frame_us={} -> {}",
        BAR_NAMES[k],
        emit,
        age_ms,
        w,
        h,
        x,
        y,
        if scene { "yes" } else { "no" },
        c.paints.load(Ordering::Relaxed),
        c.paint_px.load(Ordering::Relaxed),
        torn,
        if c.beamobs.load(Ordering::Relaxed) > 0 { "obs" } else { "blind" },
        c.beamobs.load(Ordering::Relaxed),
        c.beamwait_us.load(Ordering::Relaxed),
        c.beamcross_ppk.load(Ordering::Relaxed),
        c.maxpaint_us.load(Ordering::Relaxed),
        if minp == u64::MAX { 0 } else { minp },
        c.scan_us.load(Ordering::Relaxed),
        declines,
        c.decl[DECL_LOCK].load(Ordering::Relaxed),
        c.decl[DECL_READY].load(Ordering::Relaxed),
        c.decl[DECL_WORD].load(Ordering::Relaxed),
        c.decl[DECL_GEOM].load(Ordering::Relaxed),
        c.vacates.load(Ordering::Relaxed),
        c.uncovered.load(Ordering::Relaxed),
        c.uncovered_px.load(Ordering::Relaxed),
        unerased,
        c.unerased_px.load(Ordering::Relaxed),
        forgotten,
        flat,
        c.flat_px.load(Ordering::Relaxed),
        restored,
        c.restored_px.load(Ordering::Relaxed),
        FRAME_US,
        verdict
    ); lock_rollup(k); // MENULOCK (B200) — the lock-decline rollup rides this tenant's own cadence, one sibling line, only when its lock declines moved (`lock_rollup`, file tail). ⚠ SAME-LINE fold.
}

const _: () = {
    // Every decline reason must have a bucket, or a counted decline lands in the wrong one.
    assert!(DECL_LOCK < DECL_KINDS);
    assert!(DECL_READY < DECL_KINDS);
    assert!(DECL_WORD < DECL_KINDS);
    assert!(DECL_GEOM < DECL_KINDS);
    // The catch-all must be the LAST slot: `bar_slot` scans `0..BAR_OTHER` and falls through to it,
    // so a catch-all anywhere else would shadow a real tenant's name.
    assert!(BAR_OTHER == BAR_SLOTS - 1);
    // Both registered tenants must have a census slot ahead of the catch-all, or the two strips this
    // arc exists to watch would report as `tenant=other`.
    assert!(BAR_SLOTS > STRIP_MAX);
};

// =================================================================================================
// STRIPVAC — the fixture for [`restore_vacated`], and what it can and cannot claim
// =================================================================================================
//
// # What it forces
//
// A real strip vacate on the real panel: an old rect, a new one that covers only part of it, and the
// question the arc turns on — did the uncovered span get an OWNER, or was it painted flat and
// forgotten? The census is the oracle, because the census is what the bench reads: `uncovered=1
// restored=1 flat=0` is the fixed state and `uncovered=1 restored=0 flat=1` is the render11 state.
// Revert [`vacate`]'s call to [`restore_vacated`] and this fixture goes RED on its own gate, which is
// the property that makes it a gate rather than a printout.
//
// It runs under the CATCH-ALL census slot (`tenant=other`), never the dock's or the menu bar's, so it
// cannot perturb the two counters an operator reads a boot by — and `bar_slot`'s fall-through is what
// puts it there, so the isolation is a property of the naming rather than of a special case.
//
// # What it deliberately does NOT claim
//
// **It does not prove the handback reached the glass.** `damage_intersecting` marks and
// `request_present_rect` queues; whether a present then runs is the render pump's business and a
// different board's question (`screen::present_owed` and the Orin pump's `dirty` are that half). A
// fixture that asserted panel pixels here would be asserting the QEMU desktop's cadence, not this
// module's contract.
//
// **It does not exercise a CURSOR sweep**, and the reason is structural rather than an omission: on
// the x86 QEMU gate there is no HID pointer, `pal::cursor::visible()` is false for the whole boot,
// `video::cursor` writes zero pixels and `sp.drawn` is never set — so `undraw_locked` returns `None`
// at its first line, `repair` is never handed a rect, and `restore_note` cannot be reached by any
// gesture the gate can make. Synthesising one would mean driving `pal::cursor::set_abs` from a
// fixture, which arms the sprite for the REST of the boot and puts an arrow into every `[wc-c]`
// checksum and `[wc-d]` scan-out verdict downstream — the exact perturbation `cursor`'s own header
// argues the module must never make on the gate. The cursor half's witness is `[cursor] restore
// src=… -> HANDED-BACK` on the metal wire; this fixture gates the strip half, which is the half the
// render11 capture convicted.

/// STRIPVAC — force one vacate with a genuine uncovered span and score the census.
///
/// One-shot, `witness`-gated, driven from [`super::dock::selftest`] (the lane compromise that
/// function already documents for `menubar::selftest`, on the same terms and for the same reason).
#[cfg(feature = "witness")]
pub fn vacate_selftest() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let (pw, ph) = {
        let fb = *super::WRITER.lock();
        if !fb.is_ready() || !fb.word4() {
            serial_println!(":: STRIPVAC: fixture — no word4 surface :: SKIP ::");
            return;
        }
        let i = fb.info();
        (i.width, i.height)
    };
    // The smallest honest gesture: a 16x8 box at the panel's bottom-left shrinking to its left half,
    // so the uncovered span is the right 8x8 = 64 px. Bottom-left is chosen because it is outside
    // every furniture rect on this panel (the dock is CENTRED, the menu bar is the top edge), so the
    // erase cannot land on a live strip's pixels; and the handback this fixture is testing is itself
    // what asks for those 64 px back.
    if pw < 32 || ph < 16 {
        serial_println!(":: STRIPVAC: fixture — panel {}x{} too small :: SKIP ::", pw, ph);
        return;
    }
    let old: Rect = (0, ph - 8, 16, 8);
    let new: Rect = (0, ph - 8, 8, 8);
    let c = &BARS[BAR_OTHER];
    let (u0, r0, f0) = (
        c.uncovered.load(Ordering::Relaxed),
        c.restored.load(Ordering::Relaxed),
        c.flat.load(Ordering::Relaxed),
    );
    let erased = vacate("stripvac", old, Some(new), true);
    // [`erase_rect`] opens the sprite bracket (`cursor::undraw`) and every caller in the compose seam
    // closes it by returning `true` into `compose_all`'s cursor tail. This fixture is not in that
    // seam, so it closes its own: `repaint` draws only while `pal::cursor::visible()`, so it is a
    // no-op on the pointer-less QEMU gate and the correct restore anywhere else.
    super::cursor::repaint();
    let (du, dr, df) = (
        c.uncovered.load(Ordering::Relaxed) - u0,
        c.restored.load(Ordering::Relaxed) - r0,
        c.flat.load(Ordering::Relaxed) - f0,
    );
    // A declined erase is not this fixture's subject and must not be scored as its failure: the span
    // is then still OWED (`owed=true` above), which is a different, already-gated class. Said as SKIP
    // so a contended scratch cannot read as the defect.
    if !erased {
        serial_println!(
            ":: STRIPVAC: erase declined (owed, retried next pass) uncovered={} :: SKIP ::",
            du
        );
        return;
    }
    // The claim, in one line: the span was uncovered, it was handed back, and NOTHING was left flat.
    let pass = du == 1 && dr == 1 && df == 0;
    serial_println!(
        ":: STRIPVAC: box={}x{}+{}+{} -> {}x{}+{}+{} uncovered={} restored={} flat={} owed_px={} scene={} :: {} ::",
        old.2, old.3, old.0, old.1,
        new.2, new.3, new.0, new.1,
        du, dr, df,
        bar_uncovered(old, Some(new)),
        if super::desktop_scene_owns_backdrop() { "yes" } else { "no" },
        if pass { "PASS" } else { "FAIL" }
    );
    // B74 — the debt path, deterministic: plant a debt for the fixture tenant and settle it. Go-red
    // by mutation: a `settle` that does not clear `owed_rect` reads `owed_after=<nonzero>`.
    let s0 = c.settled.load(Ordering::Relaxed);
    c.owed_rect.store(pack_rect(Some(old)), Ordering::Relaxed);
    let paid = settle("stripvac", Some(new));
    let owed_after = c.owed_rect.load(Ordering::Relaxed);
    let ds = c.settled.load(Ordering::Relaxed) - s0;
    super::cursor::repaint();
    serial_println!(
        ":: STRIPVAC-DEBT: planted=1 paid={} settled={} owed_after={:#x} -> {} ::",
        paid as u8, ds, owed_after,
        if paid && ds == 1 && owed_after == 0 { "PASS" } else { "FAIL" }
    );
}

// ---------------------------------------------------------------------------
// SO36 / SO44 — THE INPUT GATE, PROVED BOTH WAYS
// ---------------------------------------------------------------------------

/// The surface the fixture's stand-in row names. 64x64 is a window, not a pixel: the press points are
/// taken from `wm::info` so the size only has to be big enough to hit-test. `loginst` only.
#[cfg(feature = "loginst")]
static mut PRESS_SURF: [u32; 64 * 64] = [0; 64 * 64];

/// SO36 + SO44 fixture (`loginst`) — **a press with NO SESSION must not reach the window behind the
/// login screen, and the proof has to show that it otherwise WOULD.**
///
/// A gate that answers "consumed" for every press is indistinguishable from a router that is simply
/// broken, so this leg measures the same point twice, in the two states, against a REAL `wm` row:
///
///  1. **A window is genuinely behind.** A stand-in row is minted in the ordinary app band (`owner 1` —
///     the `slot + 1` bias every app on the glass carries, and the same control `login::close_leg`
///     mints), at the panel's own centre so no strip owns its pixels. `wm::hit_test` at its content
///     origin must NAME it (`behind_named`): without that there is no window to protect and the rest of
///     the leg is vacuous.
///  2. **SCREEN DOWN — the control that must fire.** [`press_route`] at that point must answer `false`,
///     which is the router going on to its window arm: the press reaches the row. If this reads `true`
///     the gate is a constant and the leg goes RED rather than green.
///  3. **SCREEN UP — the same point, and a point nowhere near it.** [`press_route`] must answer `true`
///     at the row's origin (SO44: the press that used to fall THROUGH the screen onto the window behind)
///     and `true` at `(0, 0)` — the FITTS-CORNER cell the crystal claims, the strongest outside-the-
///     rectangle point there is, because it is the one pixel the furniture would certainly have taken
///     (SO36: no tile, no menu, no launch with no session open).
///  4. **And the window is still there.** `wm::hit_test` at the same point still names the row, so the
///     `true` above is the GATE refusing to route it, not the row having gone away.
///
/// Then the screen is taken down the way a person takes it down — the credentials typed into the form —
/// and the session it opens is closed again, so the boot continues in the state the fixture found.
#[cfg(feature = "loginst")]
pub fn login_press_fixture(name: &[u8], password: &[u8]) -> bool {
    use super::crystal::login;
    use super::wm;
    let (pw, ph) = {
        let fb = *super::WRITER.lock();
        let i = fb.info();
        (i.width, i.height)
    };
    if pw < 256 || ph < 256 {
        serial_println!(":: LOGIN-PRESS: panel={}x{} -> SKIP — no panel to mint a row on ::", pw, ph);
        return true;
    }
    let ctrl = wm::create_at(
        1,
        core::ptr::addr_of_mut!(PRESS_SURF) as usize,
        64 * 64 * 4,
        64,
        64,
        64 * 4,
        b"behind",
        pw / 2,
        ph / 2,
    );
    let Some(info) = wm::info(ctrl) else {
        serial_println!(":: LOGIN-PRESS: no stand-in row (create refused) -> SKIP ::");
        return true;
    };
    let (px, py) = ((info.x + 4) as i32, (info.y + 4) as i32);
    let behind_named = matches!(wm::hit_test(px, py), Some((w, _, _)) if w == ctrl);
    // 2 — SCREEN DOWN. The control: this point is NOT furniture, so the router falls through to its
    // window arm and the row behind takes the press.
    let screen_was_up = login::is_open();
    let down_swallowed = crate::fs::users::screen_press(px, py);
    let down_routed = press_route(px, py);
    // 3 — SCREEN UP.
    login::reopen_after_logout();
    let up = login::is_open();
    let up_at_window = press_route(px, py);
    let up_at_corner = press_route(0, 0);
    let gone_after_logout = !matches!(wm::hit_test(px, py), Some((w, _, _)) if w == ctrl); // R69/LOGOUTDESK: Log Out closes every row, so the stand-in behind the screen is GONE
    // Down again, through the form, exactly as a person does it.
    for &b in name {
        let _ = login::consume_key(b);
    }
    let _ = login::consume_key(b'\t');
    for &b in password {
        let _ = login::consume_key(b);
    }
    let _ = login::consume_key(b'\n');
    login::settle();
    let logged_in = !login::is_open();
    let after_login = press_route(px, py);
    crate::fs::users::logout();
    if ctrl != wm::WIN_NONE {
        wm::close(ctrl);
    }
    let ok = behind_named
        && down_swallowed == screen_was_up // LOGINZ + SO44: a screen that is up is topmost and takes every press; with none up the press is the window's (the control)
        && down_routed == screen_was_up
        && up
        && up_at_window
        && up_at_corner
        && gone_after_logout
        && logged_in
        && !after_login;
    serial_println!(
        ":: LOGIN-PRESS: win={} at=({},{}) behind_named={} screen_was_up={} screen_down_routed={} screen_up={} up_at_window={} up_at_corner={} gone_after_logout={} logged_in={} after_login_routed={} -> {} ::",
        ctrl, px, py, behind_named, screen_was_up, down_routed, up, up_at_window, up_at_corner, gone_after_logout,
        logged_in, after_login,
        if ok { "PASS" } else { "FAIL —" }
    );
    ok
}

/// CRYSTAL2 (rmbp-ledger B194) — **one tenant's LEAF-LOCK decline count**, `decl_lock=` on its `scope=bar`
/// rollup, read by a fixture that must say WHY a paint it drove did not land. Flight 12's menubar
/// census moved `decl_lock` 0 -> 16 across `menubar::selftest` and nowhere else all boot, and that
/// number was only readable 5 s later on the rollup cadence. Tail-appended (B94); witness-only.
#[cfg(feature = "witness")]
pub fn bar_decl_lock(name: &str) -> u64 {
    BARS[bar_slot(name)].decl[DECL_LOCK].load(Ordering::Relaxed)
}

// =================================================================================================
// MENULOCK (rmbp-ledger B200) — EVERY LEAF-LOCK DECLINE NAMES ITS LOCK AND ITS HOLDER
// =================================================================================================
//
// Flight 12 (`hw-rmbp@6d8d3d2d`): `[strip] rollup tenant=menubar … decl_lock=16`, 0 at 48481 ms and
// 16 at 53483 ms and never again all boot, and the wire could not say WHICH lock refused nor WHO
// held it. [`paint`] declines on exactly two leaf locks and both now go through [`lock_decline`]:
//
//  * `lock=panel` — `video::WRITER`, refused by `panel_snapshot` ONLY when the caller runs MASKED
//    (an open caller blocks on it instead, so a fixture driving `compose` from a task can never be
//    refused here); a `crate::sync::Mutex` taken with `lock`/`try_lock` at ~120 sites, nearly all of them
//    copy-out (`*WRITER.lock()`, the guard dropped in the same statement).
//  * `lock=strip-scratch` — [`SCRATCH`], a `crate::sync::Mutex` taken ONLY by `try_lock` in [`paint`] and
//    [`erase_rect`] and held for one strip's compose + blit + flush, INCLUDING the beam hold
//    (`beam::hold`, which spins with the scratch held on a board that can see its raster).
//
// Both are now `video::HeldMutex`, which records the acquiring site, a tag (the scratch's is the
// TENANT), the core, the acquire time and whether the holder was masked. A decline reads that record
// and prints ONE line per (decliner, lock, holder) pair — the `[wc-d]` latch shape, never a line per
// pass — and the COUNT rides a sibling line on the tenant's own rollup cadence ([`lock_rollup`]).
//
//   [menubar] paint-declined lock=strip-scratch holder=strip:dock site=<file>:<line> core=7 irq=masked since_us=312 n=1 -> NAMED
//   [menubar] paint-declined rollup panel=0 strip-scratch=16 released=0 pairs=1 unlatched=0 scratch_open_holds=<n> erase_panel=0 erase_scratch=1 -> HELD
//
// `holder=released` (`-> UNHELD`) is the honest race: the holder let go between the refused
// `try_lock` and the record read. `scratch_open_holds` counts scratch holds taken with interrupts
// ENABLED — a hold a timer tick can deschedule, so the one kind that can outlast a single paint.
// Tail-appended (B94): nothing above moves.

/// MENULOCK — which leaf lock refused. Indexes [`LOCK_NAMES`].
const LOCK_PANEL: usize = 0;
/// MENULOCK — see [`LOCK_PANEL`].
const LOCK_SCRATCH: usize = 1;
/// MENULOCK — how many leaf locks [`paint`] can be refused on.
const LOCK_KINDS: usize = 2;
/// MENULOCK — the wire words, in lock order.
const LOCK_NAMES: [&str; LOCK_KINDS] = ["panel", "strip-scratch"];

/// MENULOCK — the scratch tag [`erase_rect`] holds under (tenants are `slot + 1`, so 1..=BAR_SLOTS).
const TAG_ERASE: usize = 0x40;
/// MENULOCK — the scratch tag the lock-check fixture holds under.
const TAG_LOCKCHECK: usize = 0x41;

/// MENULOCK — per-tenant, per-lock decline totals (monotone; a rollup is a snapshot).
static LOCKDECL: [[AtomicU64; LOCK_KINDS]; BAR_SLOTS] =
    [const { [const { AtomicU64::new(0) }; LOCK_KINDS] }; BAR_SLOTS];
/// MENULOCK — declines whose holder record read empty (the holder released inside the race window).
static LOCK_RELEASED: [AtomicU64; BAR_SLOTS] = [const { AtomicU64::new(0) }; BAR_SLOTS];
/// MENULOCK — this tenant's lock-decline total at its last rollup line (the delta gate).
static LOCK_SAID: [AtomicU64; BAR_SLOTS] = [const { AtomicU64::new(0) }; BAR_SLOTS];
/// MENULOCK — the tag / site of the LAST holder a decline of this tenant read (the fixture's probe).
static LAST_HOLDER_TAG: [core::sync::atomic::AtomicUsize; BAR_SLOTS] =
    [const { core::sync::atomic::AtomicUsize::new(0) }; BAR_SLOTS];
/// MENULOCK — see [`LAST_HOLDER_TAG`].
static LAST_HOLDER_SITE: [core::sync::atomic::AtomicUsize; BAR_SLOTS] =
    [const { core::sync::atomic::AtomicUsize::new(0) }; BAR_SLOTS];
/// MENULOCK — [`erase_rect`]'s leaf-lock refusals, per lock (it has no tenant; `vacate` is its census).
static ERASE_DECL: [AtomicU64; LOCK_KINDS] = [const { AtomicU64::new(0) }; LOCK_KINDS];

/// MENULOCK — the latch: one line per distinct (decliner, lock, holder). 32 pairs is far above any
/// capture read so far; a pair past the table is COUNTED (`unlatched=`), never printed.
const LATCH_N: usize = 32;
static LATCH: [AtomicU64; LATCH_N] = [const { AtomicU64::new(0) }; LATCH_N];
static LATCH_OVER: AtomicU64 = AtomicU64::new(0);

/// MENULOCK — `true` iff `key` was not latched before (and now is).
fn latch(key: u64) -> bool {
    let key = key | 1;
    let mut i = 0;
    while i < LATCH_N {
        let v = LATCH[i].load(Ordering::Relaxed);
        if v == key {
            return false;
        }
        if v == 0 {
            match LATCH[i].compare_exchange(0, key, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => return true,
                Err(cur) if cur == key => return false,
                Err(_) => {}
            }
        }
        i += 1;
    }
    LATCH_OVER.fetch_add(1, Ordering::Relaxed);
    false
}

/// MENULOCK — pairs latched so far.
fn latched() -> usize {
    LATCH.iter().filter(|v| v.load(Ordering::Relaxed) != 0).count()
}

/// MENULOCK — the pair key: FNV-1a over (scope, lock, holder site, holder tag). The CORE is left out
/// on purpose: the same holder on another core is the same finding, and keying it would multiply the
/// lines by the core count.
fn holder_key(scope: u64, lock: usize, h: &super::Holder) -> u64 {
    let site = h.site.map(|l| l as *const _ as u64).unwrap_or(0);
    let mut x: u64 = 0xcbf2_9ce4_8422_2325;
    for w in [scope, lock as u64, site, h.tag as u64] {
        x ^= w;
        x = x.wrapping_mul(0x0000_0100_0000_01b3);
    }
    x
}

/// MENULOCK — the holder record of leaf lock `lock`.
fn holder_of(lock: usize) -> super::Holder {
    if lock == LOCK_PANEL { super::WRITER.holder() } else { SCRATCH.holder() }
}

/// MENULOCK — the word a scratch tag names, or `None` for an untagged hold.
fn tag_word(tag: usize) -> Option<&'static str> {
    match tag {
        t if t >= 1 && t <= BAR_SLOTS => Some(BAR_NAMES[t - 1]),
        TAG_ERASE => Some("erase"),
        TAG_LOCKCHECK => Some("lock-check"),
        _ => None,
    }
}

/// MENULOCK — `holder=`: `released`, `strip:<tag>` for a tagged hold, else the acquiring site.
struct Who(super::Holder);
impl core::fmt::Display for Who {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match (self.0.site, tag_word(self.0.tag)) {
            (None, _) => f.write_str("released"),
            (Some(_), Some(w)) => write!(f, "strip:{}", w),
            (Some(l), None) => write!(f, "{}:{}", l.file(), l.line()),
        }
    }
}

/// MENULOCK — `site=` / `core=` fields: the value, or `-`.
struct Site(Option<&'static core::panic::Location<'static>>);
impl core::fmt::Display for Site {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(l) => write!(f, "{}:{}", l.file(), l.line()),
            None => f.write_str("-"),
        }
    }
}
struct Core(Option<usize>);
impl core::fmt::Display for Core {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(c) => write!(f, "{}", c),
            None => f.write_str("-"),
        }
    }
}

/// MENULOCK — how long the holder had held at this instant, µs; `0` for a released record.
fn held_us(h: &super::Holder) -> u64 {
    if h.site.is_none() {
        return 0;
    }
    cycles_to_us(crate::arch::now_cycles().saturating_sub(h.since_cyc))
}

/// MENULOCK — a [`paint`] refused on leaf lock `lock`: counted exactly as before (`DECL_LOCK`, via
/// [`bar_decline`]) AND named — the holder read, the pair latched, the first sighting printed.
/// Returns the `false` [`paint`] was already returning.
fn lock_decline(name: &str, lock: usize) -> bool {
    let k = bar_slot(name);
    let h = holder_of(lock);
    let n = LOCKDECL[k][lock].fetch_add(1, Ordering::Relaxed) + 1;
    if h.site.is_none() {
        LOCK_RELEASED[k].fetch_add(1, Ordering::Relaxed);
    }
    LAST_HOLDER_TAG[k].store(h.tag, Ordering::Relaxed);
    LAST_HOLDER_SITE[k].store(h.site.map(|l| l as *const _ as usize).unwrap_or(0), Ordering::Relaxed);
    if latch(holder_key(k as u64 + 1, lock, &h)) {
        serial_println!(
            "[{}] paint-declined lock={} holder={} site={} core={} irq={} since_us={} n={} -> {}",
            name,
            LOCK_NAMES[lock],
            Who(h),
            Site(h.site),
            Core(h.core),
            if h.site.is_none() { "-" } else if h.masked { "masked" } else { "open" },
            held_us(&h),
            n,
            if h.site.is_none() { "UNHELD" } else { "NAMED" }
        );
    }
    bar_decline(name, DECL_LOCK)
}

/// MENULOCK — the same, for [`erase_rect`] (no tenant: `vacate` is its census). Always `false`.
fn erase_declined(lock: usize) -> bool {
    let h = holder_of(lock);
    let n = ERASE_DECL[lock].fetch_add(1, Ordering::Relaxed) + 1;
    if latch(holder_key(0, lock, &h)) {
        serial_println!(
            "[strip] erase-declined lock={} holder={} site={} core={} irq={} since_us={} n={} -> {}",
            LOCK_NAMES[lock],
            Who(h),
            Site(h.site),
            Core(h.core),
            if h.site.is_none() { "-" } else if h.masked { "masked" } else { "open" },
            held_us(&h),
            n,
            if h.site.is_none() { "UNHELD" } else { "NAMED" }
        );
    }
    false
}

/// MENULOCK — a leaf-lock refusal taken OUTSIDE [`paint`]: `menubar::compose`'s own panel read, which
/// returned `false` UNCOUNTED before this arc (its pass declined with no census line at all). Counted
/// under `DECL_LOCK` and named exactly as [`paint`]'s. Returns `false`.
pub fn panel_declined(name: &str) -> bool {
    lock_decline(name, LOCK_PANEL)
}

/// MENULOCK — this tenant's lock-decline rollup, a sibling of its `scope=bar` line and on the same
/// cadence (called from [`bar_rollup_one`] after that line), printed only when its count moved.
fn lock_rollup(k: usize) {
    let p = LOCKDECL[k][LOCK_PANEL].load(Ordering::Relaxed);
    let s = LOCKDECL[k][LOCK_SCRATCH].load(Ordering::Relaxed);
    let tot = p + s;
    if tot == 0 || LOCK_SAID[k].swap(tot, Ordering::Relaxed) == tot {
        return;
    }
    serial_println!(
        "[{}] paint-declined rollup panel={} strip-scratch={} released={} pairs={} unlatched={} scratch_open_holds={} erase_panel={} erase_scratch={} -> HELD",
        BAR_NAMES[k],
        p,
        s,
        LOCK_RELEASED[k].load(Ordering::Relaxed),
        latched(),
        LATCH_OVER.load(Ordering::Relaxed),
        SCRATCH.open_holds(),
        ERASE_DECL[LOCK_PANEL].load(Ordering::Relaxed),
        ERASE_DECL[LOCK_SCRATCH].load(Ordering::Relaxed)
    );
}

// ── DOCKGONE (rmbp-ledger B498) — the uncovered bands of a strip that moved or shrank ─────────────────────────

/// `old` minus `old ∩ new`, as at most four disjoint rects (top, bottom, then the left and right ends of the
/// overlap rows), in that order; `(bands, n)`. A disjoint `new` uncovers all of `old`; a `new` that covers `old`
/// uncovers nothing (`n = 0`). The bands' areas sum to [`bar_uncovered`]'s count, by construction.
pub fn uncovered_bands(old: Rect, new: Rect) -> ([Rect; 4], usize) {
    let z: Rect = (0, 0, 0, 0);
    let mut out = [z; 4];
    let (ox, oy, ow, oh) = old;
    let (nx, ny, nw, nh) = new;
    if ow == 0 || oh == 0 {
        return (out, 0);
    }
    let (x0, y0) = (ox.max(nx), oy.max(ny));
    let (x1, y1) = ((ox + ow).min(nx + nw), (oy + oh).min(ny + nh));
    if x1 <= x0 || y1 <= y0 {
        out[0] = old;
        return (out, 1);
    }
    let mut n = 0;
    if y0 > oy { out[n] = (ox, oy, ow, y0 - oy); n += 1; }
    if oy + oh > y1 { out[n] = (ox, y1, ow, oy + oh - y1); n += 1; }
    if x0 > ox { out[n] = (ox, y0, x0 - ox, y1 - y0); n += 1; }
    if ox + ow > x1 { out[n] = (x1, y0, ox + ow - x1, y1 - y0); n += 1; }
    (out, n)
}

/// DOCKGONE — the pure arithmetic `tests dockgone` reads on flight 27's own rects: `(bands, px, none_meets_new)`.
pub fn bands_check(old: Rect, new: Rect) -> (usize, u64, bool) {
    let (b, n) = uncovered_bands(old, new);
    let mut px = 0u64;
    let mut clear = true;
    for r in b[..n].iter() {
        px += (r.2 as u64) * (r.3 as u64);
        let meets = r.0 < new.0 + new.2 && new.0 < r.0 + r.2 && r.1 < new.1 + new.3 && new.1 < r.1 + r.3;
        clear &= !meets;
    }
    (n, px, clear && px == bar_uncovered(old, Some(new)))
}

/// MENUS2 (B652) — [`seal`]'s pure body, the fixture's read (`tests menuscraft` `wallpaper_gen=`): the theme epoch
/// at bit 40 as before (B408), then the wallpaper's install generation folded through FNV, so a new picture under a
/// sheet changes the signature exactly as a theme switch does. Never `0` (reserved for "nothing painted").
pub fn seal_with(h: u64, epoch: u32, wall: u64) -> u64 {
    let h = fnv1a_u64(h ^ ((epoch as u64) << 40), wall);
    if h == 0 { 1 } else { h }
}

/// MENUS2 (B652) — the installed wallpaper's IDENTITY, MENUSCRAFT §6's install generation without a counter in
/// `wallpaper.rs` (not in this lane): every `wallpaper::install` builds its picture in a fresh `Vec` while the one
/// before it is still alive in `WALL` and the one before that in `RETIRED` (wallpaper.rs `install`), so two
/// consecutive installs never share an address. `(px, w, h)` folded; `0` = the flat colour (none installed).
#[cfg(feature = "facet")]
pub fn wall_gen() -> u64 {
    super::wallpaper::back().map_or(0, |b| (b.px.as_ptr() as u64) ^ ((b.w as u64) << 48) ^ ((b.h as u64) << 32)) ^ fell_gen()
}
/// MENUS2 (B652) — no `facet`, no wallpaper module: the generation is constant.
#[cfg(not(feature = "facet"))]
pub fn wall_gen() -> u64 {
    fell_gen()
}
/// FONTLOCKBUSY (SR10546): a strip whose words fell to the bitmap face is painted again at its next pass (0 = none has).
fn fell_gen() -> u64 {
    super::text::contended().wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

// =================================================================================================
// PERFHUD2 (rmbp-ledger B828) — the performance overlay as the THIRD tenant, and the latch for the
// writers the registry does not clip
// =================================================================================================
//
// The HUD (`video/perfhud.rs`) is painted from a cached image and repaints only the field bands whose
// text changed. That is sound only while nothing else writes its rect: the registry readers
// (`wm::erase_clip`, the desktop present, `wm::occ_clip`'s push) withhold it as a tenant, and the
// two writers that do not consult the registry — [`paint`] for ANOTHER tenant or dropdown, and
// [`erase_rect`] (every vacate) — note here when they cross it, so the HUD's next compose repaints
// it whole. Appended at the tail so no line above moves.

/// The overlay's slot in [`TENANTS`] and in [`rects`]'s output.
pub const OVERLAY_SLOT: usize = 2;

const _: () = {
    // The overlay must sit inside the registry and apart from the two strips, or `overlay_note`
    // reads another tenant's rect as the HUD's.
    assert!(OVERLAY_SLOT < STRIP_MAX);
    assert!(OVERLAY_SLOT != DOCK_SLOT);
    assert!(OVERLAY_SLOT != MENUBAR_SLOT);
};

/// A strip paint or erase crossed the overlay's painted rect since its last compose took the latch.
static OVERLAY_HIT: AtomicBool = AtomicBool::new(false);

/// [`paint`] (`name` = the tenant) and [`erase_rect`] (`name` = `""`) wrote `r` on a `pw` x `ph` panel:
/// latch a full repaint of the overlay when `r` meets what it last painted. The overlay's own paints
/// never latch. Two atomic loads when the HUD is hidden.
fn overlay_note(name: &str, r: Rect, pw: usize, ph: usize) {
    let t = &TENANTS[OVERLAY_SLOT];
    if name.as_bytes() == t.name.as_bytes() {
        return;
    }
    let Some((ox, oy, ow, oh)) = (t.rect)(pw, ph) else { return };
    let (x, y, w, h) = r;
    if w != 0 && h != 0 && ow != 0 && oh != 0 && x < ox + ow && ox < x + w && y < oy + oh && oy < y + h {
        OVERLAY_HIT.store(true, Ordering::Release);
    }
}

/// The overlay's compose: was its rect written by another strip writer since the last take? Clears it.
pub fn overlay_take_hit() -> bool {
    OVERLAY_HIT.swap(false, Ordering::AcqRel)
}

/// The overlay's sampler: is a hit waiting for a compose (a composite is owed)?
pub fn overlay_pending() -> bool {
    OVERLAY_HIT.load(Ordering::Acquire)
}

// ZOOMFURN (rmbp-ledger B848; BP-video-26) — RETIRED by ZOOMFLUSH2 (rmbp-ledger B868). This tail held `zoom_note`, the
// body of two LINE-NEUTRAL folds in [`paint`] and [`erase_rect`] that named the rows each had just written to the lens
// (`zoom::note_drawn`, src strip|hud|dropdown by the tenant's name). Both callers already end in `fb.flush_rect` over
// the very same rect, and since ZOOMFLUSH (B859) that clean IS the note: `FrameBuffer::flush_rect` asks
// `zoom::flushed_rows`, which notes the rows (src flush) when the base is the lens's RAM frame. So every strip, HUD and
// dropdown row was noted twice; `zoom`'s `double_notes` (the `tests zoom` fixture) now counts EVERY non-flush source.
//
// One note door, attribution by base only: no source hint is threaded into the flush. The cost of that is the
// furniture line's split — `[zoom] noted=strip:,hud:,dropdown:` read 0 and the strip rows tally under `flush:` — which
// is the clause's choice (BP-video-26), not a loss: the tallies were attribution, never the owed set.
//
// Kept as a comment of the retired block's own length so no line below moves (strip.rs compiles on aarch64
// `desktop_firmware` too, where the retired fn never existed; BEAMSPLIT's fns below keep their line numbers).
//
// What a future writer to the RAM frame must do instead of a note: clean what it wrote through
// `FrameBuffer::flush_rect` / `flush_range` (the post-write clean every writer owes the non-coherent scan-out
// anyway). A writer that cannot clean is the `sweep_whole` class `zoom::on_damage` counts — and `tests zoom`
// gates `sweep_whole=0`, so it would be seen at the first boot that runs the fixture.
//
// (ZOOMFLUSHSTRIP, video §5 — closed by B868.)
//

// BEAMSPLIT (rmbp-ledger B860; BP-video-27) — ONE beam hold over a pass's dirty bands. TAIL-APPENDED body of one
// LINE-NEUTRAL fold ([`paint`]'s hold line). A painter that repaints several bands of one tenant in one pass (the HUD's
// field bands, `perfhud::glass::compose`) opens [`span_hold`] over the rows from the first band's top to the last band's
// bottom, paints each band through [`paint`] unchanged, and closes it with [`span_settle`]. While the span is open on
// the presenting core, [`paint`]'s own per-band hold is skipped THERE only (`SPAN_CPU` = core + 1); a paint on any other
// core takes its own hold as before. The span holds with `record = false` and drops its observation, so no stranger's
// verdict is parked in `beam`'s per-core slot; the bands' `bar_painted` then reads `blind` (HUDBEAMOBS owed). Knob-off
// (`beam` off) the three are `#[inline(always)]` twins of what was there — `beam::hold`'s constant `None` — so the call
// sites fold exactly as `beam`'s own twins do (`./arroyo knoboff beam`).

/// The core (+ 1) whose span bracket is open; 0 = none.
#[cfg(feature = "beam")]
static SPAN_CPU: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// [`paint`]'s hold: none while this core's span bracket is open, else the staged present's hold, recorded.
#[cfg(feature = "beam")]
fn band_hold(y0: usize, y1: usize, panel_h: usize) -> Option<super::beam::Hold> {
    if SPAN_CPU.load(Ordering::Acquire) == crate::arch::sched::meter_current_cpu() + 1 {
        return None;
    }
    super::beam::hold(y0, y1, panel_h, false, true)
}

/// Off-knob [`band_hold`]: exactly the hold [`paint`] took before (a constant `None` off-knob).
#[cfg(not(feature = "beam"))]
#[inline(always)]
fn band_hold(y0: usize, y1: usize, panel_h: usize) -> Option<super::beam::Hold> {
    super::beam::hold(y0, y1, panel_h, false, true)
}

/// Open ONE beam bracket over panel rows `[y0, y1)` for the bands painted inside it (unrecorded); [`paint`] on this
/// core skips its own hold until [`span_settle`]. `None` = no beam source (or no rows): nothing waited, nothing skipped.
#[cfg(feature = "beam")]
pub fn span_hold(y0: usize, y1: usize, panel_h: usize) -> Option<super::beam::Hold> {
    let h = super::beam::hold(y0, y1, panel_h, false, false);
    if h.is_some() {
        SPAN_CPU.store(crate::arch::sched::meter_current_cpu() + 1, Ordering::Release);
    }
    h
}

/// Close the bracket [`span_hold`] opened (its observation is dropped: `record = false`).
#[cfg(feature = "beam")]
pub fn span_settle(h: Option<super::beam::Hold>) {
    let open = h.is_some();
    let _ = super::beam::settle(h);
    if open {
        SPAN_CPU.store(0, Ordering::Release);
    }
}

/// Off-knob [`span_hold`]: no beam source exists, so no bracket does.
#[cfg(not(feature = "beam"))]
#[inline(always)]
pub fn span_hold(_y0: usize, _y1: usize, _panel_h: usize) -> Option<super::beam::Hold> {
    None
}

/// Off-knob [`span_settle`]: nothing to close.
#[cfg(not(feature = "beam"))]
#[inline(always)]
pub fn span_settle(_h: Option<super::beam::Hold>) {}
