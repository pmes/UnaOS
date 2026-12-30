// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The graphics state (ISO 32000-1 §8.4, Table 52) and its text state (§9.3): what `q` saves and `Q` restores, the
//! ExtGState parameters (`gs`, §8.4.5) this arc honours, and the stroke parameters as svg_core's `StrokeStyle`.

use alloc::rc::Rc;
use alloc::vec::Vec;

use svg_core::fe::BlendMode;
use svg_core::geom::Transform;
use svg_core::raster::Mask;
use svg_core::stroke::{Cap, Join, StrokeStyle, normalize_dashes};

use super::colour::Colour;
use crate::budget::{Kept, Meter};
use crate::doc::Document;
use crate::object::{Dict, Object};

/// The longest dash array kept (a longer one is not a dash pattern anybody drew).
pub const MAX_DASH: usize = 4096;

/// A font dictionary, shared by the saved states and counted once.
pub type SharedFont = Rc<Kept<Dict>>;

const NO_FONT: &Dict = &Dict(Vec::new());

/// The text state parameters (§9.3.1, Table 104).
#[derive(Clone, Debug)]
pub struct TextState {
    pub char_spacing: f64,
    pub word_spacing: f64,
    /// Tz / 100.
    pub h_scale: f64,
    pub leading: f64,
    /// The /Font resource name `Tf` selected, and that font's dictionary (empty when absent).
    pub font_name: Rc<[u8]>,
    pub font: Option<SharedFont>,
    pub size: f64,
    pub render_mode: u8,
    pub rise: f64,
}

impl Default for TextState {
    fn default() -> Self {
        TextState {
            char_spacing: 0.0,
            word_spacing: 0.0,
            h_scale: 1.0,
            leading: 0.0,
            font_name: Rc::from(&b""[..]),
            font: None,
            size: 0.0,
            render_mode: 0,
            rise: 0.0,
        }
    }
}

impl TextState {
    /// The font's dictionary (empty when absent).
    pub fn font(&self) -> &Dict {
        self.font.as_ref().map_or(NO_FONT, |f| f)
    }
}

/// The graphics state.
#[derive(Clone, Debug)]
pub struct GState {
    pub ctm: Transform,
    /// The pattern space's parent: the CTM at the start of the current content stream (page or form).
    pub base: Transform,
    /// The clipping region as a device-space coverage mask; `None` = the whole page.
    pub clip: Option<Rc<Kept<Mask>>>,
    /// The clip could not be made: nothing is painted, rather than too much.
    pub hidden: bool,
    pub line_width: f64,
    pub cap: Cap,
    pub join: Join,
    pub miter_limit: f64,
    pub dash: Rc<[f64]>,
    pub dash_phase: f64,
    pub fill: Colour,
    pub stroke: Colour,
    /// ca and CA (§11.6.4.4 constant alpha).
    pub fill_alpha: f32,
    pub stroke_alpha: f32,
    /// The blend mode (§11.3.5; PDFTRANSPARENCY SR327), applied by `Interp::paint` through svg_core's `fe::blend`.
    pub blend: BlendMode,
    /// The soft mask (§11.6.5.2) as a device-space mask multiplied into every paint; `None` = no mask.
    pub soft_mask: Option<Rc<Kept<Mask>>>,
    pub text: TextState,
}

impl GState {
    pub fn new(ctm: Transform) -> GState {
        GState {
            ctm,
            base: ctm,
            clip: None,
            hidden: false,
            line_width: 1.0,
            cap: Cap::Butt,
            join: Join::Miter,
            miter_limit: 10.0,
            dash: Rc::from(&[][..]),
            dash_phase: 0.0,
            fill: Colour::black(),
            stroke: Colour::black(),
            fill_alpha: 1.0,
            stroke_alpha: 1.0,
            blend: BlendMode::Normal,
            soft_mask: None,
            text: TextState::default(),
        }
    }

    pub fn set_cap(&mut self, v: i64) {
        self.cap = match v {
            1 => Cap::Round,
            2 => Cap::Square,
            _ => Cap::Butt,
        };
    }

    pub fn set_join(&mut self, v: i64) {
        self.join = match v {
            1 => Join::Round,
            2 => Join::Bevel,
            _ => Join::Miter,
        };
    }

    /// The stroke as svg_core draws it. Width 0 is the thinnest line the device can draw (§8.4.3.2): one pixel.
    pub fn stroke_style(&self, ctm: &Transform) -> StrokeStyle {
        let width = if self.line_width > 0.0 { self.line_width } else { 1.0 / ctm.mean_scale().max(1e-9) };
        let dash = normalize_dashes(self.dash.to_vec()).map(|d| (d, self.dash_phase));
        StrokeStyle { width, cap: self.cap, join: self.join, miter_limit: self.miter_limit.max(1.0), dash }
    }

    /// Set the dash array.
    pub fn set_dash(&mut self, a: &[Object], phase: f64, num: impl Fn(&Object) -> Option<f64>) {
        if a.len() <= MAX_DASH {
            self.dash = a.iter().filter_map(num).collect::<Vec<f64>>().into();
            self.dash_phase = phase;
        }
    }

    /// Apply an ExtGState dictionary. /BM sets the blend mode (an unrecognised one is refused by name and drawn
    /// Normal); /SMask /None clears the soft mask, and an /SMask dictionary is RETURNED for the interpreter to render
    /// (`Interp::soft_mask`, PDFTRANSPARENCY SR327).
    pub fn apply_ext(&mut self, d: &Dict, doc: &Document, m: &Rc<Meter>, refused: &mut Vec<&'static str>) -> Option<Dict> {
        let num = |k: &[u8]| d.get(k).map(|o| doc.get(o)).and_then(|o| o.as_f64());
        if let Some(v) = num(b"LW") {
            self.line_width = v.abs();
        }
        if let Some(v) = num(b"LC") {
            self.set_cap(v as i64);
        }
        if let Some(v) = num(b"LJ") {
            self.set_join(v as i64);
        }
        if let Some(v) = num(b"ML") {
            self.miter_limit = v;
        }
        if let Some(v) = num(b"CA") {
            self.stroke_alpha = v.clamp(0.0, 1.0) as f32;
        }
        if let Some(v) = num(b"ca") {
            self.fill_alpha = v.clamp(0.0, 1.0) as f32;
        }
        if let Some(Object::Array(a)) = d.get(b"D").map(|o| doc.get(o)) {
            if let (Some(arr), Some(ph)) = (a.first().map(|o| doc.get(o)), a.get(1).and_then(|o| doc.get(o).as_f64())) {
                if let Some(arr) = arr.as_array() {
                    self.set_dash(arr, ph, |o| doc.get(o).as_f64());
                }
            }
        }
        if let Some(Object::Array(a)) = d.get(b"Font").map(|o| doc.get(o)) {
            if let (Some(Object::Dict(f)), Some(sz)) = (a.first().map(|o| doc.get(o)), a.get(1).and_then(|o| doc.get(o).as_f64())) {
                let held = f.weight().held();
                self.text.font = m.keep(f, held).map(Rc::new);
                self.text.font_name = Rc::from(&b""[..]);
                self.text.size = sz;
            }
        }
        if let Some(o) = d.get(b"BM").map(|o| doc.get(o)) {
            match super::blend::parse(&o, doc) {
                Some(m) => self.blend = m,
                None => {
                    self.blend = BlendMode::Normal;
                    refuse(refused, "blend mode");
                }
            }
        }
        match d.get(b"SMask").map(|o| doc.get(o)) {
            None => None,
            Some(Object::Dict(m)) => Some(m),
            Some(Object::Null) => {
                self.soft_mask = None;
                None
            }
            Some(Object::Name(n)) if n == b"None" => {
                self.soft_mask = None;
                None
            }
            Some(_) => {
                self.soft_mask = None;
                refuse(refused, "soft mask");
                None
            }
        }
    }
}

/// Note a refused feature once, by name.
pub fn refuse(refused: &mut Vec<&'static str>, what: &'static str) {
    if !refused.contains(&what) {
        refused.push(what);
    }
}

/// The text matrices (§9.4.2): not part of the graphics state (`q` does not save them).
#[derive(Clone, Copy, Debug)]
pub struct TextMatrices {
    pub tm: Transform,
    pub tlm: Transform,
}

impl Default for TextMatrices {
    fn default() -> Self {
        TextMatrices { tm: Transform::IDENTITY, tlm: Transform::IDENTITY }
    }
}

impl TextMatrices {
    /// `Td`: a new line offset from the start of the current one.
    pub fn td(&mut self, tx: f64, ty: f64) {
        self.tlm = self.tlm.then_pre(&Transform::translate(tx, ty));
        self.tm = self.tlm;
    }
    /// `Tm`.
    pub fn set(&mut self, m: Transform) {
        self.tm = m;
        self.tlm = m;
    }
    /// Move the pen `tx` along the baseline (text space).
    pub fn advance(&mut self, tx: f64) {
        self.tm = self.tm.then_pre(&Transform::translate(tx, 0.0));
    }
}
