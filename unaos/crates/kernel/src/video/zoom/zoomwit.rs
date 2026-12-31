// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel. `tests zoom`: the lens at z=2 in three corners, a band, the furniture's rows; everything is put back. Test images only.
//!
//! `again=` counts the looks asked again because the pixel moved while it was looked at (SR11011), `moved=` every look at which it had
//! moved. The lens's lock does not hold the tasks that draw into its RAM frame. A pixel that stood still and is wrong fails at once.

use super::*;

/// Looks at a pixel that was not the same before and after the present.
static MOVED: AtomicU64 = AtomicU64::new(0);

/// `tests zoom`: z=2 engaged, the pointer moved to three corners, each nearest present timed and one scan-out pixel
/// read back against the RAM frame's source pixel (the pointer's own: `(p - origin) * z` on the glass, `p` in RAM);
/// one bilinear present timed; every latch, the pointer and the glass restored. Nothing is stored.
pub fn selftest() {
    let Some(fb) = crate::video::panel_snapshot().filter(|f| f.is_ready()) else {
        serial_println!(":: ZOOM: -> SKIP :: reason=no-panel");
        return;
    };
    let live0 = LIVE.load(Acquire);
    let (want0, follow0) = want();
    let info = fb.info();
    let (w, h) = (info.width, info.height);
    let (px0, py0) = crate::pal::cursor::pos(w as i32, h as i32);
    let real = if live0 == 0 { fb } else { match LENS.lock().as_ref() { Some(l) => l.real, None => fb } };
    let sweep0 = SWEEP_WHOLE.load(Relaxed);
    FOLLOW.store(0, Relaxed);
    WANT.store(2, Relaxed);
    let engaged = if live0 == 0 { engage(2) } else { LIVE.store(2, Release); Ok(0) };
    if let Err(why) = engaged {
        WANT.store(want0, Relaxed);
        FOLLOW.store(follow0, Relaxed);
        serial_println!(":: ZOOM: -> SKIP :: reason={}", why);
        return;
    }
    let abs = |v: usize, n: usize| ((v * 32767) / (n - 1).max(1)) as i32;
    let mut px_ok = 0u32;
    let mut again = 0u32;
    MOVED.store(0, Relaxed);
    let mut worst = 0u64;
    let mut why = "-";
    for (cx, cy) in [(0usize, 0usize), (w - 1, 0), (0, h - 1)] {
        let mut r = probe(cx, cy, w, h, real.info().stride);
        // ZOOMSHARED (SR11011): another task drew that pixel between the present and the look. A pixel that stood still is never asked again.
        for _ in 0..7 {
            if !matches!(r, Err((_, "moved"))) { break; }
            again += 1;
            r = probe(cx, cy, w, h, real.info().stride);
        }
        match r {
            Ok(us) => {
                worst = worst.max(us);
                px_ok += 1;
            }
            Err((us, miss)) => {
                worst = worst.max(us);
                if why == "-" {
                    why = miss;
                }
            }
        }
    }
    let smooth_us = LENS.lock().as_mut().and_then(|l| present_locked(l, true, true)).unwrap_or(0);
    // Another task's damage joins the band, and a busy core stretches it: the best of eight is the band's own.
    let (mut full_us, mut band_us, mut band_rows, mut skipped) = band_probe();
    for _ in 0..7 {
        if band_us <= BUDGET_US && band_rows > 0 && (band_rows as usize) < h { break; }
        (full_us, band_us, band_rows, skipped) = band_probe();
    }
    let (furn_cur, furn_rows, double_notes, furn_why) = furn_probe();
    let o = ORIGIN.load(Relaxed);
    serial_println!("[zoom] z=2 follow=p origin={},{} present_us={}", o >> 32, o & 0xFFFF_FFFF, worst);
    crate::pal::cursor::set_abs(abs(px0.max(0) as usize, w), abs(py0.max(0) as usize, h), w as i32, h as i32);
    WANT.store(want0, Relaxed);
    FOLLOW.store(follow0, Relaxed);
    if live0 == 0 {
        disengage();
    } else {
        LIVE.store(live0, Release);
        let _ = present(None, true);
    }
    let band_ok = band_us <= BUDGET_US && band_rows > 0 && (band_rows as usize) < h;
    if px_ok == 3 && !band_ok {
        why = "band";
    }
    let sweep_boot = SWEEP_WHOLE.load(Relaxed);
    let sweep_whole = sweep_boot.saturating_sub(sweep0);
    let furn_ok = furn_why == "-";
    let pass_notes = PASS_NOTED.load(Relaxed);
    if px_ok == 3 && band_ok && why == "-" {
        if !furn_ok {
            why = furn_why;
        } else if sweep_whole != 0 {
            why = "sweep";
        } else if pass_notes != 0 {
            why = "pass";
        }
    }
    let pass = px_ok == 3 && band_ok && furn_ok && sweep_whole == 0 && pass_notes == 0;
    serial_println!(
        ":: ZOOM: z=2 px_ok={} present_us={} -> {} :: panel={}x{} smooth_us={} engage_us={} budget_us={} under={} lost={} why={} present_full_us={} present_band_us={} rows={}/{} skipped={} furn_rows={} furn={}/{} sweep_whole={} sweep_boot={} flush_noted={} double_notes={} pass_notes={} again={} moved={}",
        px_ok, worst, if pass { "PASS" } else { "FAIL" }, w, h, smooth_us, ENGAGE_US.load(Relaxed), BUDGET_US, (worst <= BUDGET_US) as u8, PANEL_LOST.load(Relaxed), why,
        full_us, band_us, band_rows, h, skipped as u8, if furn_ok { "ok" } else { "bad" }, furn_cur, furn_rows, sweep_whole, sweep_boot, furn_cur, double_notes, pass_notes, again, MOVED.load(Relaxed)
    );
}

/// ZOOMCOST (B835): `tests zoom` M3 under ONE waiting `LENS` hold — a whole present, a 16-source-row band owed at the
/// lens centre (nearest, so `16 * z` destination rows), then a present with nothing owed (skipped; reported, not
/// gated). Returns `(present_full_us, present_band_us, band_rows, skipped)`.
fn band_probe() -> (u64, u64, u64, bool) {
    let mut g = LENS.lock();
    let Some(l) = g.as_mut() else { return (0, 0, 0, false) };
    let full_us = present_locked(l, false, true).unwrap_or(0);
    let z = (LIVE.load(Acquire) as usize).max(2);
    let oy = (ORIGIN.load(Relaxed) & 0xFFFF_FFFF) as usize;
    set_rows(&OWED_ROWS, (oy + l.h.div_ceil(z) / 2).saturating_sub(8), 16);
    let band = present_locked(l, false, false);
    let band_rows = if band.is_some() { PRESENT_ROWS.load(Relaxed) } else { 0 };
    let _ = present_locked(l, false, false);
    (full_us, band.unwrap_or(0), band_rows, SKIPPED.load(Relaxed))
}

/// ZOOMFURN (B848): `tests zoom` M3 under ONE waiting `LENS` hold — a whole nearest present (the glass known), a REAL
/// cursor write (`cursor::repaint`: its `flush_box`/`flush_rect` flushes note [`SRC_FLUSH`]; its `on_pointer` kick loses the
/// try-lock to this hold), then [`on_damage`]`(true)` (the dirty rule under test: a noted write came, so no whole
/// owe), then a present that must write rows, not the panel: `0 < rows < h`. Returns `(cursor rows noted, destination
/// rows written, why)`; why `-` = ok, `furn` = the cursor noted nothing, `furn-whole` = the noted dirty owed whole,
/// `furn-rows` = the present wrote none or every row. ZOOMFLUSH (B859): the cursor's rows are its flush's (`SRC_FLUSH`), and
/// (ZOOMFLUSH2 B868) a note from any other source during the write is a double (`double`, returned third).
fn furn_probe() -> (u64, u64, u64, &'static str) {
    let mut g = LENS.lock();
    let Some(l) = g.as_mut() else { return (0, 0, 0, "furn") };
    let _ = present_locked(l, false, true);
    let c0 = NOTED[SRC_FLUSH as usize].load(Relaxed); let d0 = noted_others(); // ZOOMFLUSH2 (B868): the cursor write is noted by its flush; a note from ANY other source is a double
    DRAWN.store(false, Release);
    crate::video::cursor::repaint();
    let cur = NOTED[SRC_FLUSH as usize].load(Relaxed).saturating_sub(c0); let double = noted_others().saturating_sub(d0);
    let whole0 = OWED.swap(false, AcqRel);
    on_damage(true);
    let whole = OWED.load(Acquire);
    if whole0 {
        OWED.store(true, Release); // an owe raised elsewhere during the probe is kept for the next present
    }
    let rows = match present_locked(l, false, false) {
        Some(_) => PRESENT_ROWS.load(Relaxed),
        None => 0,
    };
    let why = if cur == 0 {
        "furn"
    } else if whole {
        "furn-whole"
    } else if rows == 0 || rows as usize >= l.h {
        "furn-rows"
    } else if double != 0 {
        "double"
    } else {
        "-"
    };
    (cur, rows, double, why)
}

/// ZOOMFLUSH2 (B868): source rows noted since boot by every source but `flush` — the one note door is the flush, so any
/// of these moving is a double note (`double_notes=`, [`furn_probe`]).
fn noted_others() -> u64 {
    NOTED.iter().enumerate().filter(|&(k, _)| k != SRC_FLUSH as usize).map(|(_, n)| n.load(Relaxed)).sum()
}

/// ZOOM2 (B829): one fixture present + its read-back under ONE waiting `LENS` hold. The pointer is moved to the corner
/// `(cx, cy)` OUTSIDE the hold (the cursor's `on_pointer` kick try-locks the lens), then the hold is TAKEN — the
/// waiting acquire `engage` / `disengage` take from task context — so a present running on another core (a
/// composite pass's `on_damage`) is waited out, never lost to, and no other present moves `ORIGIN` or the glass
/// between `present_locked` and the two probe reads: the RAM frame's pixel under the pointer (`p`) and the scan-out's
/// at `(p - origin) * 2`. `Ok(us)` on a match; `Err((us, why))` names the miss (`no-lens`, `no-present`, `edge`,
/// `pixel`; `moved` = the pixel was another one before the present).
fn probe(cx: usize, cy: usize, w: usize, h: usize, stride: usize) -> Result<u64, (u64, &'static str)> {
    let abs = |v: usize, n: usize| ((v * 32767) / (n - 1).max(1)) as i32;
    crate::pal::cursor::set_abs(abs(cx, w), abs(cy, h), w as i32, h as i32);
    let mut g = LENS.lock();
    let Some(l) = g.as_mut() else { return Err((0, "no-lens")) };
    let at = || { let (x, y) = crate::pal::cursor::pos(w as i32, h as i32); (x.max(0) as usize, y.max(0) as usize) };
    // SAFETY: inside the RAM frame (checked); volatile, for every task may draw into it: the lens's lock does not hold them.
    let drawn = |l: &Lens, (x, y): (usize, usize)| (x < l.w && y < l.h && l.shadow.len() >= l.w * l.h).then(|| unsafe { core::ptr::read_volatile(l.shadow.as_ptr().add(y * l.w + x)) });
    let (p0, before) = (at(), drawn(l, at()));
    let Some(us) = present_locked(l, false, true) else { return Err((0, "no-present")) };
    let (x, y) = at();
    let o = ORIGIN.load(Relaxed);
    let (ox, oy) = ((o >> 32) as usize, (o & 0xFFFF_FFFF) as usize);
    let (dx, dy) = ((x - ox.min(x)) * 2, (y - oy.min(y)) * 2);
    if x >= l.w || y >= l.h || dx >= l.w || dy >= l.h || l.shadow.len() < l.w * l.h {
        return Err((us, "edge"));
    }
    let got = drawn(l, (x, y));
    let moved = (x, y) != p0 || got != before;
    MOVED.fetch_add(moved as u64, Relaxed);
    let want_px = got.unwrap_or(0);
    // SAFETY: `(dx, dy)` is inside the scan-out (bounded above by its geometry, `stride` its pitch); 4-byte pixels.
    let got_px = unsafe { core::ptr::read_volatile((l.real.base_addr() + (dy * stride + dx) * 4) as *const u32) };
    if want_px == got_px { Ok(us) } else { Err((us, if moved { "moved" } else { "pixel" })) }
}
