// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The navigation (VUGFACE1, LEDGER SR470). The camera, the presets, the View and its ORDER (which road sees an input
//! first, which layer paints over which) live in the face core since VUGFACECORE (SR1326) / VUGFACECORE2 (SR1327):
//! `vugface_core::view`, re-exported here under the old paths. What stays in this face is its OWN state and the rows
//! of the order that answer it: [`Ext`] (the photo, the deviation map, the report sheet, the `:` line) and
//! `impl Face for Ext`, each row one call to the road that answers it today (photo.rs, deviation.rs), until those roads
//! move into the core (owed F1-PHOTO, F1-DEVIATION).

pub use vugface_core::math::Vec3;
pub use vugface_core::view::*;
use vugface_core::model::Model;

/// This face's view: the core's View over this face's own state.
pub type View = vugface_core::view::View<Ext>;

// The button numbers are bandy's wire values (the identity; a drift is a compile error). VUGFACE-KEYNAMES (SR1468): the
// modifier bits are NOT: the core's are keyname_core's, and crate::keys::mods translates each bandy bit to its own.
pub use vugface_core::keys::{ALT, CTRL, META, SHIFT};
const _: () = assert!(
    crate::keys::mods(bandy::MOD_SHIFT) == SHIFT
        && crate::keys::mods(bandy::MOD_CONTROL) == CTRL
        && crate::keys::mods(bandy::MOD_ALT) == ALT
        && crate::keys::mods(bandy::MOD_SUPER) == META
        && bandy::BUTTON_RIGHT == vugface_core::view::BUTTON_RIGHT
        && bandy::BUTTON_MIDDLE == vugface_core::view::BUTTON_MIDDLE
);

/// The host face's own state, the core View's `ext` (moved off the View's fields by VUGFACECORE2: the same four, the
/// same types; `view.photo` still reads it through the View's Deref).
#[derive(Clone, Debug, Default)]
pub struct Ext {
    /// VUGFACEPHOTO (SR506): the opened photo — its underlay, the measured outline and the offered proposals (photo.rs).
    pub photo: Option<crate::photo::Photo>,
    /// VUGFACEDEVIATION (SR525): the opened scan measured against its design — the band's colours and the corner (deviation.rs).
    pub deviation: Option<crate::deviation::Map>,
    /// VUGFACEGDTREPORTOPEN (SR581): an opened `.vugreport` shown read-only in the panel (`report open`; Escape closes).
    pub sheet: Option<crate::deviation::Sheet>,
    /// VUGFACEGDTREPORTOPEN (SR581): the `:` command line (deviation.rs `Viewer::line_key`), its last line recalled.
    pub entry: crate::deviation::Entry,
}

/// The rows of the core's order this face answers (vugface_core::view::Face): each is today's call, moved out of the
/// order's body (view.rs / raster.rs at the cut 99a98dab6) into its row.
impl Face for Ext {
    fn key_first(v: &mut View, k: &str) -> Option<bool> {
        crate::photo::key(v, k)
    }
    fn key_datum(v: &mut View, model: &Model, k: &str) -> Option<bool> {
        crate::deviation::datum_key(v, model, k)
    }
    fn key_last(v: &mut View, k: &str) -> Option<bool> {
        crate::deviation::key(v, k)
    }
    fn press_first(v: &mut View, button: Button, x: f64, y: f64) -> Option<bool> {
        crate::photo::press(v, button, x, y)
    }
    fn hover(v: &mut View, was: (f64, f64), x: f64, y: f64) -> bool {
        crate::photo::hover(v, was, x, y)
    }
    fn release_first(v: &mut View, x: f64, y: f64) -> Option<bool> {
        crate::photo::release(v, x, y)
    }
    fn click(v: &mut View, x: f64, y: f64) -> bool {
        crate::deviation::fault_click(v, x, y)
    }
    fn picked(v: &mut View, model: &Model, hit: Option<(Vec3, u32)>) -> bool {
        crate::deviation::pick(v, model, hit)
    }
    fn wheel_first(v: &mut View, dy: f64) -> Option<bool> {
        crate::photo::wheel(v, dy)
    }
    fn albedo(v: &View, tri: u32) -> Option<u32> {
        crate::deviation::albedo(v, tri)
    }
    fn underlay(v: &View, fr: &mut crate::raster::Frame) {
        crate::photo::underlay(v, fr)
    }
    fn overlay_mid(v: &View, fr: &mut crate::raster::Frame) {
        crate::photo::overlay(v, fr);
        crate::deviation::overlay(v, fr);
    }
    fn overlay_top(v: &View, fr: &mut crate::raster::Frame) {
        crate::deviation::line_overlay(v, fr)
    }
}
