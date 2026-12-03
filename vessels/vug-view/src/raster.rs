// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The software rasteriser (VUGFACE1, LEDGER SR470): the honest first face, measured — quartzite's gpu_view forwards
//! no input to a vessel and euclase has no depth / lit-mesh pipeline yet (VUG-FACE-GPU owed). One pass over the model's
//! f32 buffers: back-face cull, edge-function fill with a perspective-correct 1/z buffer, flat shading (one
//! camera-relative key light, a hemisphere ambient, silhouette darkening), the picked triangle in the accent; then the
//! ground grid (10 mm lines, 1 mm sub-lines, footprint-weighted and faded with distance, depth-tested against the
//! model); then the axis triad. Every colour is palette_core's (the dark rows).

//!
//! The primitives (the frame, the palette inks, lines, the profile tint, the bitmap font, the edge-function fill) live in
//! the face core since VUGFACECORE (SR1326), re-exported here; render / fill / grid / triad / shade stay with the View.

use crate::model::Model;
use crate::view::View;
pub use vugface_core::raster::*;
use vugface_core::math::Vec3;

/// The flat shade of a face with unit normal `n` seen along unit `dir` (eye -> face), as RGBA: hemisphere ambient
/// (ground 0.22 to sky 0.38 on n.Z) + a key light from the camera's upper left (0.62 n.L) times the silhouette term
/// 1 - 0.45 (1 - |n.dir|)^2 (grazing faces darken), on `ALBEDO`.
pub fn shade(view: &View, n: Vec3, dir: Vec3) -> [u8; 4] {
    shade_on(view, n, dir, ALBEDO)
}

/// VUGFACEDEVIATION (SR525): [`shade`] on any albedo (`0x00RRGGBB`): the deviation map's per-triangle colour.
pub fn shade_on(view: &View, n: Vec3, dir: Vec3, albedo: u32) -> [u8; 4] {
    let (r, u, f) = view.camera.basis();
    let light = (r * -0.45 + u * 0.75 - f * 0.5).normalize();
    let hemi = 0.22 + 0.16 * (n.z * 0.5 + 0.5);
    let key = 0.62 * n.dot(light).max(0.0);
    let g = 1.0 - n.dot(dir).abs();
    let sil = 1.0 - 0.45 * g * g;
    let k = (hemi + key) * sil;
    let a = rgba(albedo);
    let c = [0, 1, 2].map(|i| (a[i] as f32 * k).round().clamp(0.0, 255.0) as u8);
    [c[0], c[1], c[2], 255]
}

/// The colour `render` paints triangle `tri` with (its flat shade, or the accent when picked); `None` when the
/// triangle is degenerate or out of range.
pub fn tri_colour(model: &Model, view: &View, tri: u32) -> Option<[u8; 4]> {
    if view.picked == Some(tri) {
        return Some(rgba(ACCENT));
    }
    let [a, b, c] = corners(model, tri)?;
    let n = (b - a).cross(c - a).normalize();
    if n == Vec3::zero() {
        return None;
    }
    let centroid = (a + b + c) / 3.0;
    let dir = (centroid - view.camera.eye).normalize();
    Some(shade_on(view, n, dir, crate::deviation::albedo(view, tri).unwrap_or(ALBEDO))) // VUGFACEDEVIATION (SR525): the map's albedo
}

/// Render the model under the view.
pub fn render(model: &Model, view: &View) -> Frame {
    // VUGFACE2 (SR485): the design's body (or the pull's preview) replaces the opened mesh.
    let shown = view.design.shown();
    let model = shown.as_deref().unwrap_or(model);
    let (w, h) = view.size;
    let n = w as usize * h as usize;
    let bg = rgba(BACKGROUND);
    let mut fr = Frame { width: w, height: h, rgba: bg.repeat(n), inv_z: vec![0.0; n], id: vec![u32::MAX; n] };
    fill(model, view, &mut fr);
    grid(model, view, &mut fr);
    // VUGFACEPHOTO (SR506): the rectified photo under the sketch, dimmed, and the outline's sigma band.
    crate::photo::underlay(view, &mut fr);
    triad(view, &mut fr);
    // VUGFACE2 (SR485): the sketch overlay (profile tint, entities, glyphs, dof) over everything.
    view.overlay(&mut fr);
    fr
}

fn fill(model: &Model, view: &View, fr: &mut Frame) {
    let vm = view.camera.view();
    let eye = view.camera.eye;
    let fp = view.focal_px();
    let (cx, cy) = (fr.width as f32 * 0.5, fr.height as f32 * 0.5);
    let near = model.radius() * 1e-3;
    let pos = model.positions();
    // Every vertex once: view space (euclase's look-at: the camera looks down -Z) to the surface.
    let proj: Vec<Option<Sv>> = (0..pos.len() / 3)
        .map(|i| {
            let p = vm.transform_point3(v3(pos, i as u32));
            let z = -p.z;
            (z > near).then(|| Sv { x: cx + p.x / z * fp, y: cy - p.y / z * fp, iz: 1.0 / z })
        })
        .collect();
    let idx = model.indices();
    for t in 0..idx.len() / 3 {
        let [i0, i1, i2] = [idx[t * 3], idx[t * 3 + 1], idx[t * 3 + 2]];
        let (Some(Some(a)), Some(Some(b)), Some(Some(c))) = (proj.get(i0 as usize), proj.get(i1 as usize), proj.get(i2 as usize)) else {
            continue; // a corner behind the near plane (no clipping: the triangle is dropped) or out of range
        };
        // Back faces off, decided in world space (independent of the surface's y-down handedness).
        let Some([wa, wb, wc]) = corners(model, t as u32) else { continue };
        let nrm = (wb - wa).cross(wc - wa);
        if nrm.dot(wa - eye) >= 0.0 {
            continue;
        }
        let Some(col) = tri_colour(model, view, t as u32) else { continue };
        raster_tri(fr, [*a, *b, *c], col, t as u32);
    }
}

fn grid(model: &Model, view: &View, fr: &mut Frame) {
    let z0 = model.bounds().0[2];
    let eye = view.camera.eye;
    let (r, u, f) = view.camera.basis();
    let fp = view.focal_px();
    let (cx, cy) = (fr.width as f32 * 0.5, fr.height as f32 * 0.5);
    let (major, minor) = (rgba(GRID_MAJOR), rgba(GRID_MINOR));
    for y in 0..fr.height {
        let b = -(y as f32 + 0.5 - cy) / fp;
        for x in 0..fr.width {
            let a = (x as f32 + 0.5 - cx) / fp;
            let d = f + r * a + u * b; // d . f = 1: the ray parameter is the view depth
            if d.z.abs() < 1e-6 {
                continue;
            }
            let t = (z0 - eye.z) / d.z;
            if t <= 0.0 {
                continue;
            }
            let i = (y * fr.width + x) as usize;
            if 1.0 / t <= fr.inv_z[i] {
                continue; // the model is in front
            }
            let p = eye + d * t;
            // The pixel's footprint on the ground: depth / focal, stretched at grazing angles.
            let slope = (d.z.abs() / d.magnitude()).max(0.08);
            let fw = t / fp / slope;
            let a_minor = (1.0 - fw / (0.5 * MINOR_MM)).clamp(0.0, 1.0);
            let a_major = (1.0 - fw / (0.5 * MAJOR_MM)).clamp(0.0, 1.0);
            let cmaj = line_cover(p.x, MAJOR_MM, fw).max(line_cover(p.y, MAJOR_MM, fw)) * a_major;
            let cmin = line_cover(p.x, MINOR_MM, fw).max(line_cover(p.y, MINOR_MM, fw)) * a_minor;
            let px = &mut fr.rgba[i * 4..i * 4 + 4];
            if cmin > 0.0 {
                blend(px, minor, cmin * 0.8);
            }
            if cmaj > 0.0 {
                blend(px, major, cmaj * 0.9);
            }
        }
    }
}

/// The axis triad in the lower-left corner: the world axes turned by the camera, X / Y / Z lines from one origin.
fn triad(view: &View, fr: &mut Frame) {
    let (r, u, _) = view.camera.basis();
    let len = (fr.width.min(fr.height) as f32 * 0.1).max(8.0);
    let o = (len + 6.0, fr.height as f32 - len - 6.0);
    let axes = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0)];
    for (k, ax) in axes.iter().enumerate() {
        let e = (o.0 + ax.dot(r) * len, o.1 - ax.dot(u) * len);
        line(fr, o, e, rgba(AXIS[k]));
    }
}
