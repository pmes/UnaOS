// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Aether — shared-core. PDFTRANSPARENCY (SR327): transparency groups (ISO 32000-1 §11.4, §11.6.6) and soft
//! masks (§11.6.5.2) for the content interpreter. Both render a form into an OFFSCREEN canvas (the interpreter's one
//! canvas swapped out and back) through the interpreter's own `nested`, under the group's initial state (blend Normal,
//! alpha 1, no soft mask). A group composites back ONCE: isolated through svg_core's `Pixmap::draw_pixmap` (Normal) or
//! [`super::blend::composite`] (any other mode); non-isolated as lerp(backdrop, group, ca x mask), exact for an
//! opaque backdrop and group BM Normal. Knockout groups are drawn non-knockout and refused by name. A soft mask's form is
//! drawn over its /BC backdrop (Luminosity: 0.30 R + 0.59 G + 0.11 B, §11.5.3) or transparent (Alpha), mapped through
//! /TR, and becomes the graphics state's device-space soft mask that `Interp::paint` multiplies into every coverage.

use alloc::rc::Rc;
use alloc::vec::Vec;

use svg_core::fe::{BlendMode, IRect};
use svg_core::geom::Transform;
use svg_core::budget::cost as px;
use svg_core::raster::{FillRule, Pixmap, div255};

use super::colour::ColourSpace;
use super::function::Function;
use super::state::refuse;
use super::{Interp, Parts, blend, rect_path};
use crate::budget::Kept;
use crate::object::{Dict, Object, Stream};

fn to8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

impl Interp<'_, '_> {
    /// Run `f` with the canvas replaced by `init`; return what it drew and put the canvas back.
    fn offscreen(&mut self, init: Kept<Pixmap>, f: impl FnOnce(&mut Self)) -> Kept<Pixmap> {
        let saved = core::mem::replace(&mut self.canvas, init);
        f(self);
        core::mem::replace(&mut self.canvas, saved)
    }

    /// Run a form under a group's initial state (§11.6.6: blend Normal, CA = ca = 1, no soft mask), the clip kept or not.
    fn initial_run(&mut self, p: Parts, keep_clip: bool) {
        let saved = (self.gs.blend, self.gs.fill_alpha, self.gs.stroke_alpha, self.gs.soft_mask.take(), self.gs.clip.clone(), self.gs.hidden);
        self.gs.blend = BlendMode::Normal;
        self.gs.fill_alpha = 1.0;
        self.gs.stroke_alpha = 1.0;
        if !keep_clip {
            self.gs.clip = None;
            self.gs.hidden = false;
        }
        self.nested(p);
        self.gs.blend = saved.0;
        self.gs.fill_alpha = saved.1;
        self.gs.stroke_alpha = saved.2;
        self.gs.soft_mask = saved.3;
        self.gs.clip = saved.4;
        self.gs.hidden = saved.5;
    }

    /// The device pixel bounds of a form's /BBox under `m` x CTM (the whole canvas without one).
    fn device_rect(&self, m: Transform, bbox: Option<[f64; 4]>) -> IRect {
        let (w, h) = (self.canvas.w, self.canvas.h);
        let all = IRect { x0: 0, y0: 0, x1: w, y1: h };
        let Some(b) = bbox else { return all };
        let ctm = self.gs.ctm.then_pre(&m);
        match self.region(&rect_path(b[0], b[1], b[2] - b[0], b[3] - b[1]).transform(&ctm), FillRule::NonZero) {
            Some(c) => IRect { x0: c.x, y0: c.y, x1: c.x + c.w, y1: c.y + c.h },
            None => IRect { x0: 0, y0: 0, x1: 0, y1: 0 },
        }
    }

    /// A form XObject whose /Group has /S /Transparency: drawn into its own canvas, composited back once with the
    /// current ca, soft mask and blend mode.
    pub(super) fn group(&mut self, s: Stream, g: &Dict) {
        let Some(parts) = self.form_parts(s) else { return };
        let (m, bbox) = (parts.m, parts.bbox);
        let flag = |k: &[u8]| matches!(g.get(k).map(|o| self.doc.get(o)), Some(Object::Bool(true)));
        let (isolated, knockout) = (flag(b"I"), flag(b"K"));
        if knockout {
            refuse(&mut self.refused, "knockout group");
        }
        let (alpha, mask, mode) = (self.gs.fill_alpha, self.gs.soft_mask.clone(), self.gs.blend);
        // A non-isolated group under a non-Normal blend mode composites as isolated (owed: the backdrop-removal form).
        let isolated = isolated || mode != BlendMode::Normal;
        // A page of pixels made (or copied) here, and gone over once more to put it back.
        let (w, h) = (self.canvas.w, self.canvas.h);
        if !self.m.spend_n(w * h, 3 * px::COMPOSITE) {
            return;
        }
        let Some(mut init) = self.m.layer(w, h) else { return };
        if !isolated {
            init.data.copy_from_slice(&self.canvas.data);
        }
        let mut layer = self.offscreen(init, |it| it.initial_run(parts, true));
        let op = (alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        let k_at = |p: usize| match &mask {
            Some(mk) => div255(op * mk.data[p] as u32),
            None => op,
        };
        if !isolated {
            for p in 0..self.canvas.w * self.canvas.h {
                let k = k_at(p);
                if k == 0 {
                    continue;
                }
                let (d, l) = (&mut self.canvas.data[p * 4..p * 4 + 4], &layer.data[p * 4..p * 4 + 4]);
                for ch in 0..4 {
                    d[ch] = div255(d[ch] as u32 * (255 - k) + l[ch] as u32 * k) as u8;
                }
            }
        } else if mode == BlendMode::Normal {
            self.canvas.draw_pixmap(&layer, alpha, mask.as_ref().map(|k| &***k));
        } else {
            for p in 0..layer.w * layer.h {
                let k = k_at(p);
                if k == 255 {
                    continue;
                }
                for ch in layer.data[p * 4..p * 4 + 4].iter_mut() {
                    *ch = div255(*ch as u32 * k) as u8;
                }
            }
            let r = self.device_rect(m, bbox);
            blend::composite(&mut self.canvas, &layer, r, mode, &self.m);
        }
    }

    /// An ExtGState /SMask dictionary (§11.6.5.2): render /G under the current CTM and make it the soft mask.
    pub(super) fn soft_mask(&mut self, d: &Dict) {
        self.gs.soft_mask = None;
        let doc = self.doc;
        let Some(Object::Stream(g)) = d.get(b"G").map(|o| doc.get(o)) else {
            refuse(&mut self.refused, "soft mask");
            return;
        };
        let group = g.dict.get(b"Group").map(|o| doc.get(o));
        let Some(parts) = self.form_parts(g) else {
            refuse(&mut self.refused, "soft mask");
            return;
        };
        let s = d.get(b"S").map(|o| doc.get(o));
        let alpha = matches!(s.as_ref().and_then(Object::as_name), Some(b"Alpha"));
        let (w, h) = (self.canvas.w, self.canvas.h);
        // A mask that cannot be made hides what it was to mask.
        let (true, Some(mut init), Some(mut mask)) = (self.m.spend_n(w * h, px::COVER), self.m.layer(w, h), self.m.mask(w, h)) else {
            self.gs.hidden = true;
            return;
        };
        if !alpha {
            let bc: Vec<f64> = match d.get(b"BC").map(|o| doc.get(o)) {
                Some(Object::Array(a)) => a.iter().take(super::colour::MAX_COMPS).filter_map(|x| doc.get(x).as_f64()).collect(),
                _ => Vec::new(),
            };
            let rgb = if bc.is_empty() {
                [0.0; 3]
            } else {
                let group_cs = match &group {
                    Some(Object::Dict(gd)) => gd.get(b"CS").and_then(|o| ColourSpace::parse(o, &parts.res, doc)),
                    _ => None,
                };
                let cs = group_cs.unwrap_or(match bc.len() {
                    3 => ColourSpace::Rgb,
                    4 => ColourSpace::Cmyk,
                    _ => ColourSpace::Gray,
                });
                cs.to_rgb(&bc)
            };
            let px = [to8(rgb[0]), to8(rgb[1]), to8(rgb[2]), 255];
            for c in init.data.chunks_exact_mut(4) {
                c.copy_from_slice(&px);
            }
        }
        let pix = self.offscreen(init, |it| it.initial_run(parts, false));
        // /TR (a function; /Identity or absent = none) as a 256-entry table on the 8-bit mask value.
        let tr = match d.get(b"TR").map(|o| doc.get(o)) {
            Some(o) if o.as_name().is_none() => Function::parse(&o, doc).filter(|f| self.m.spend_n(256, f.weight().1)),
            _ => None,
        };
        let mut lut = [0u8; 256];
        for (i, v) in lut.iter_mut().enumerate() {
            *v = match &tr {
                Some(f) => to8(f.eval(&[i as f64 / 255.0]).first().copied().unwrap_or(i as f64 / 255.0) as f32),
                None => i as u8,
            };
        }
        for (p, mv) in mask.data.iter_mut().enumerate() {
            let c = &pix.data[p * 4..p * 4 + 4];
            let v = if alpha { c[3] } else { to8((0.30 * c[0] as f32 + 0.59 * c[1] as f32 + 0.11 * c[2] as f32) / 255.0) };
            *mv = lut[v as usize];
        }
        self.gs.soft_mask = Some(Rc::new(mask));
    }
}
