// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The photo face: the crop, its save and re-open, and a measured photo laid on a stated frame (moved whole from photo.rs under the file
//! cap; no behaviour changed).

use super::*;

// ---- VUGFACEPHOTOCROPSAVE (SR640): the face's crop, its mask, its save beside the photo, the re-open (named tail block) ----
// VUG-PHOTO-CROP-META-WRITE stayed owed since SR588 measured that the face neither cropped nor saved the photo. `:crop`
// (the photo's `:` line, [`line_command`]) arms; a Left drag on the photo spans the rectangle in photo pixels ([`press`],
// [`hover`], [`release`]: the ray's paper-plane hit through `Photo.h`), [`crop_rect`] the ONE rule the mask and the save
// read; the sheet outside the crop dims through `raster::tint` ([`crop_mask`]); Return keeps it ([`crop_keep`]): the
// cropped pixels (photo_core `fixture::crop`) with photo_core's `crop_pair` as their tEXt pair through pixel_core's
// `encode_rgba_text`, written by lib.rs `write_atomic` beside the photo as `<stem>.crop.png` (never over an existing file,
// never over the original); the controller re-opens it through `Viewer::open_with` ([`follow`]). Escape cancels.

/// The face's crop road on the open photo.
#[derive(Clone, Debug, Default)]
pub struct Crop {
    /// The photo's file (lib.rs `Viewer::open_with` sets it); None for a photo opened from bytes (the save refuses by name).
    pub source: Option<std::path::PathBuf>,
    /// `:crop` armed the drag; Return keeps the rectangle, Escape cancels.
    pub armed: bool,
    /// The press corner, photo pixels (continuous: pixel i spans [i, i + 1)).
    pub from: Option<(f64, f64)>,
    /// The current corner, photo pixels.
    pub to: Option<(f64, f64)>,
    /// A Left press on the photo is held (view.rs `release` ends it through [`release`]).
    pub dragging: bool,
    /// The saved crop the controller re-opens ([`follow`], drained once).
    pub reopen: Option<std::path::PathBuf>,
    /// VUGFACEPHOTOCROPDOC (SR649): the kept rectangle's offset in the photo's pixels, set with `reopen`: the carry
    /// ([`slid`]) moves `Photo.h` by it.
    pub at: Option<(u32, u32)>,
}

/// The corner while the crop is armed with no rectangle.
pub(super) const CROP_HINT: &str = "crop: drag a rectangle on the photo, Return keeps it, Esc cancels";

/// `:crop` on the photo's line: arms the drag (a rectangle already dragged is dropped).
/// VUGFACEPHOTOCROPKEYPREF (SR645): `:crop` on the photo's line, or the `r` key ([`key`], under [`line_free`]).
pub(super) fn crop_arm(view: &mut View) -> bool {
    let Some(ph) = view.ext.photo.as_mut() else { return false };
    let source = ph.crop.source.take();
    ph.crop = Crop { source, armed: true, ..Crop::default() };
    ph.note = Some(CROP_HINT.to_string());
    true
}

/// The photo pixel under surface point (x, y): the ray's hit on the paper plane (z = 0, as [`underlay`] samples it),
/// through `Photo.h`; None when the ray misses the plane.
pub(super) fn px_at(view: &View, ph: &Photo, x: f64, y: f64) -> Option<(f64, f64)> {
    let (o, d) = view.ray_f64(x, y);
    if d[2].abs() < 1e-12 {
        return None;
    }
    let t = -o[2] / d[2];
    if !(t > 0.0) {
        return None;
    }
    let p = photo_core::homography::apply(&ph.h, Vec2::new(o[0] + d[0] * t, o[1] + d[1] * t))?;
    Some((p.x, p.y))
}

/// THE crop rectangle `[x, y, w, h]` in photo pixels: each corner clamped to the image and rounded to the nearest pixel
/// edge; None with no rectangle or an empty one. [`crop_mask`] paints it, [`crop_keep`] cuts it.
pub fn crop_rect(ph: &Photo) -> Option<[u32; 4]> {
    let (a, b) = (ph.crop.from?, ph.crop.to?);
    let (iw, ih) = (ph.image.width as f64, ph.image.height as f64);
    let edge = |v: f64, hi: f64| v.clamp(0.0, hi).round() as u32;
    let (x0, x1) = (edge(a.0.min(b.0), iw), edge(a.0.max(b.0), iw));
    let (y0, y1) = (edge(a.1.min(b.1), ih), edge(a.1.max(b.1), ih));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some([x0, y0, x1 - x0, y1 - y0])
}

/// [`press`] first while armed: a Left press on the photo starts the rectangle (both corners at the press); every press is
/// the crop's while it is armed. None when not armed.
pub(super) fn crop_press(view: &mut View, x: f64, y: f64) -> Option<bool> {
    let ph = view.ext.photo.as_ref()?;
    if !ph.crop.armed {
        return None;
    }
    let p = px_at(view, ph, x, y);
    let ph = view.ext.photo.as_mut()?;
    let Some(p) = p else { return Some(false) };
    ph.crop.from = Some(p);
    ph.crop.to = Some(p);
    ph.crop.dragging = true;
    Some(true)
}

/// [`hover`] first: while a crop drag is held its corner follows the cursor (true: a frame); false otherwise.
pub(super) fn crop_motion(view: &mut View, x: f64, y: f64) -> bool {
    let Some(ph) = view.ext.photo.as_ref() else { return false };
    if !ph.crop.dragging {
        return false;
    }
    let p = px_at(view, ph, x, y);
    let Some(ph) = view.ext.photo.as_mut() else { return false };
    if let Some(p) = p {
        ph.crop.to = Some(p);
    }
    true
}

/// The view's release, first (view.rs `release`): a held crop drag ends at (x, y) and the corner names the rectangle.
/// None (the release goes on) when no crop drag is held.
pub fn release(view: &mut View, x: f64, y: f64) -> Option<bool> {
    let ph = view.ext.photo.as_ref()?;
    if !ph.crop.dragging {
        return None;
    }
    let p = px_at(view, ph, x, y);
    let ph = view.ext.photo.as_mut()?;
    if let Some(p) = p {
        ph.crop.to = Some(p);
    }
    ph.crop.dragging = false;
    ph.note = Some(match crop_rect(ph) {
        Some([x0, y0, w, h]) => format!("crop {x0},{y0} {w}x{h} px: Return keeps it, Esc cancels"),
        None => CROP_HINT.to_string(),
    });
    Some(true)
}

/// [`key`] first while armed (under its gate: no pull or dimension edit): Return keeps the crop ([`crop_keep`]), Escape
/// cancels it; any other key goes on. None when not armed.
pub(super) fn crop_key(view: &mut View, k: &str) -> Option<bool> {
    let ph = view.ext.photo.as_ref()?;
    if !ph.crop.armed || view.design.pull.is_some() || view.design.face.as_ref().is_some_and(|f| f.edit.is_some()) {
        return None;
    }
    match crate::sketch::FieldKey::of(k) {
        Some(crate::sketch::FieldKey::Enter) => Some(crop_keep(view)),
        Some(crate::sketch::FieldKey::Escape) => {
            let ph = view.ext.photo.as_mut()?;
            let source = ph.crop.source.take();
            ph.crop = Crop { source, ..Crop::default() };
            ph.note = Some("crop cancelled".to_string());
            Some(true)
        }
        _ => None,
    }
}

/// Return on an armed crop: refused by name (the corner, nothing written, still armed) with no rectangle, with no file,
/// or when `<stem>.crop.png` exists; else the crop is written ([`crop_write`]) and queued for the controller ([`follow`]:
/// a document holding statements, saved or not, is carried onto the crop, VUGFACEPHOTOCROPDOC SR649), the corner
/// `saved <name>`.
pub(super) fn crop_keep(view: &mut View) -> bool {
    let Some(ph) = view.ext.photo.as_mut() else { return false };
    let out = match (crop_rect(ph), ph.crop.source.clone()) {
        (None, _) => Err("refused crop: drag a rectangle on the photo".to_string()),
        (Some(_), None) => Err("refused crop: the photo has no file (open it by its path)".to_string()),
        (Some(r), Some(src)) => crop_write(&ph.image, r, &src, ph.prefs.principal_px), // VUGFACEPHOTOCROPPREFFRAC (SR648): the pref the photo was measured about
    };
    match out {
        Ok(out) => {
            let source = ph.crop.source.take();
            ph.note = Some(format!("saved {}", file_name(&out)));
            let at = crop_rect(ph).map(|[x, y, _, _]| (x, y)); // VUGFACEPHOTOCROPDOC (SR649): the offset the carry moves H by
            ph.crop = Crop { source, reopen: Some(out), at, ..Crop::default() };
        }
        Err(e) => ph.note = Some(e),
    }
    true
}

/// The crop `[x, y, w, h]` of `img` as PNG beside `src`: `<stem>.crop.png` (`Path::with_extension`: a .jpg / .webp / .png
/// photo alike), refused when it exists; the cropped pixels carry photo_core's `crop_pair_with` as their one tEXt pair
/// (VUGFACEPHOTOCROPPREFFRAC SR648: under `principal_px`, the pref a meta-free photo was measured about, carried as the
/// pair's point so the re-open measures about it less the offset).
pub(super) fn crop_write(img: &pixel_core::Image, [x, y, w, h]: [u32; 4], src: &std::path::Path, principal_px: Option<Vec2>) -> Result<std::path::PathBuf, String> {
    let out = src.with_extension("crop.png");
    if out.exists() {
        return Err(format!("refused crop: {} exists", file_name(&out)));
    }
    let c = photo_core::fixture::crop(img, x, y, w, h);
    let (key, value) = photo_core::crop_pair_with(img, x, y, principal_px); // VUGFACEPHOTOCROPPREFFRAC (SR648): the one writer, the pref's point carried
    let png = pixel_core::png::encode::encode_rgba_text(c.width, c.height, &c.rgba, &[(key.as_str(), value.as_str())]).map_err(|e| format!("refused crop: {}", photo_core::words::png(&e)))?;
    crate::write_atomic(&out, &png).map_err(|e| format!("refused crop: {e}"))?;
    Ok(out)
}

pub(super) fn file_name(p: &std::path::Path) -> String {
    p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string()
}

/// The sheet outside an armed crop's rectangle dims toward the background once more (the underlay's own [`DIM`]):
/// `raster::tint` even-odd over the sheet and the rectangle's quad (its photo corners through H⁻¹ onto the paper, then
/// the view), its edge in `ACTIVE`. Nothing with no rectangle or a corner off the view.
pub(super) fn crop_mask(view: &View, ph: &Photo, fr: &mut Raster) {
    if !ph.crop.armed {
        return;
    }
    let Some([x, y, w, h]) = crop_rect(ph) else { return };
    let Ok(inv) = photo_core::homography::invert(&ph.h) else { return };
    let (x0, y0, x1, y1) = (x as f64, y as f64, (x + w) as f64, (y + h) as f64);
    let quad: Option<Vec<(f32, f32)>> = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
        .iter()
        .map(|&(u, v)| {
            let q = photo_core::homography::apply(&inv, Vec2::new(u, v))?;
            view.project_f64([q.x, q.y, 0.0]).map(|(sx, sy)| (sx as f32, sy as f32))
        })
        .collect();
    let Some(quad) = quad else { return };
    let (fw, fh) = (fr.width as f32, fr.height as f32);
    let sheet = vec![(0.0, 0.0), (fw, 0.0), (fw, fh), (0.0, fh)];
    raster::tint(fr, &[sheet, quad.clone()], rgba(raster::BACKGROUND), 1.0 - DIM);
    for i in 0..4 {
        raster::line(fr, quad[i], quad[(i + 1) % 4], rgba(ACTIVE));
    }
}

/// The controller's re-open of a saved crop (lib.rs `Viewer::key`'s last line, as `deviation::follow`): the saved file
/// through THE open road `Viewer::open_with` (read back from disk, measured again under the photo's prefs), the `:` line
/// carried over, the corner `saved <name>`; a saved crop that does not measure keeps the face and names why.
pub fn follow(v: &mut crate::Viewer) {
    let Some(path) = v.view.ext.photo.as_mut().and_then(|ph| ph.crop.reopen.take()) else { return };
    let prefs = v.view.ext.photo.as_ref().map(|ph| ph.prefs).unwrap_or_default();
    let name = file_name(&path); if carry(v, &path, &name) { return; } // VUGFACEPHOTOCROPDOC (SR649): a document holding statements stays; the crop slides under it
    match crate::Viewer::open_with(&path.to_string_lossy(), v.view.size, v.view.preset, prefs) {
        Ok(mut next) => {
            next.view.ext.entry = std::mem::take(&mut v.view.ext.entry);
            if let Some(ph) = next.view.ext.photo.as_mut() {
                ph.note = Some(format!("saved {name}"));
            }
            *v = next;
        }
        Err(e) => {
            if let Some(ph) = v.view.ext.photo.as_mut() {
                ph.note = Some(format!("refused the saved crop {e} (saved {name})"));
            }
        }
    }
}

// ---- VUGFACEPHOTOCROPDOC (SR649): the open document carried onto the cropped photo (named tail block) ----
// SR640's keep refused while the document was unsaved because its re-open (`Viewer::open_with`) replaces the face, and a
// saved document lost its link (save_to became `<stem>.crop.vug`). Re-measuring cannot carry the sketch: photo_core
// numbers each lattice family from the first line in ITS image (grid.rs `index_family`), so the crop's paper frame is
// the old one shifted by whole pitches (or flipped). The crop is a pixel translation (`fixture::crop` copies (x + i,
// y + j) to (i, j)), so H' = T(-x, -y) · H exactly and every paper-mm thing stays valid: the sketch, the journal, the
// outline and loops, `first`, the offers, the paper model. [`carry`] takes a document holding statements onto lib.rs
// `Viewer::swap_photo` (the decoded file, [`slid`]); an empty document keeps SR640's re-open (the fresh measured sketch).

/// [`follow`]'s carry: true (handled) when the journal's document holds statements and the keep left its offset; the
/// saved file slides under the kept document (`Viewer::swap_photo`), the corner `saved <name>`, or a read / decode
/// failure keeps the face whole and is named as [`follow`] names its own.
pub(super) fn carry(v: &mut crate::Viewer, path: &std::path::Path, name: &str) -> bool {
    let at = v.view.ext.photo.as_ref().and_then(|ph| ph.crop.at);
    let Some(at) = at.filter(|_| !v.view.design.journal.doc.stmts.is_empty()) else { return false };
    let note = match v.swap_photo(path, at) {
        Ok(()) => format!("saved {name}"),
        Err(e) => format!("refused the saved crop {e} (saved {name})"),
    };
    if let Some(ph) = v.view.ext.photo.as_mut() {
        ph.note = Some(note);
    }
    true
}

/// The cropped photo under the kept measurement: `image` (the crop at offset `at` of the photo's pixels) replaces the
/// photo, `h` moves by the offset ([`cropped_h`]), the crop road restarts on `source`; everything in paper mm is kept.
pub fn slid(ph: &mut Photo, image: pixel_core::Image, at: (u32, u32), source: std::path::PathBuf) {
    ph.h = cropped_h(&ph.h, at.0, at.1);
    ph.image = image;
    ph.crop = Crop { source: Some(source), ..Crop::default() };
}

/// T(-x, -y) · H: the paper -> pixel homography of the photo cropped at offset (x, y) (rows u - x·w, v - y·w, w).
pub fn cropped_h(h: &[[f64; 3]; 3], x: u32, y: u32) -> [[f64; 3]; 3] {
    let (x, y) = (x as f64, y as f64);
    [[h[0][0] - x * h[2][0], h[0][1] - x * h[2][1], h[0][2] - x * h[2][2]], [h[1][0] - y * h[2][0], h[1][1] - y * h[2][1], h[1][2] - y * h[2][2]], h[2]]
}

// ---- VUGDOCPHOTOREFCROP (SR660): a measured photo laid on the document's stated frame (named tail block) ----
// [`slid`]'s sibling: where the carry moves H by a known offset, a re-opened document that states its frame (lib.rs
// `Viewer::photo_frame`, the .vug's `photo ... h=[..]`) takes THE photo road's measurement of the named file, whose own
// lattice numbering may differ from the document's by whole pitches or a flip, and moves it onto that frame through the
// pixels: every outline and loop point p goes to H_doc⁻¹ · H_measured · p, `h` becomes H_doc exactly, the sheet is rebuilt
// over the moved outline. `first` (the side photo's pairing, read for its lengths and pitch, which such a move keeps)
// stays in its own frame.

/// `ph` (measured) laid on the stated frame `h` (paper mm -> pixel of the same image): its outline and loops moved onto
/// `h`'s paper frame, `ph.h = h`, and the paper sheet over the moved outline at `pitch_mm`; a frame that does not invert,
/// or a point either frame does not see, is refused by name and `ph` is untouched.
pub fn framed(ph: &mut Photo, h: [[f64; 3]; 3], pitch_mm: f64) -> Result<Model, String> {
    let inv = photo_core::homography::invert(&h).map_err(|_| "the stated frame does not invert".to_string())?;
    let mv = |p: &Vec2| photo_core::homography::apply(&ph.h, *p).and_then(|u| photo_core::homography::apply(&inv, u));
    let outline: Option<Vec<Vec2>> = ph.outline.iter().map(mv).collect();
    let loops: Option<Vec<Vec<Vec2>>> = ph.loops.iter().map(|l| l.iter().map(mv).collect()).collect();
    let (Some(outline), Some(loops)) = (outline, loops) else { return Err("the stated frame does not see the measured outline".to_string()) };
    let model = paper(&outline, pitch_mm)?;
    ph.outline = outline;
    ph.loops = loops;
    ph.h = h;
    Ok(model)
}
