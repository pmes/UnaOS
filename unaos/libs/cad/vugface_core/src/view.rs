// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The navigation (VUGFACE1, LEDGER SR470; moved into the face core by VUGFACECORE, SR1326): the camera, the four
//! presets as tables of (button, modifiers) -> action, orbit about the cursor's hit point (else the model's centre), pan
//! that keeps the grabbed point under the cursor, zoom to the cursor, Home and the three standard views. Inertia off. Z
//! is up (the printers', Onshape's, Blender's). The camera is f32 ([`crate::math`], the transcription of euclase's);
//! the picks are the model seam's (mesh_core's BVH).
//!
//! THE INPUT VOCABULARY. A face maps its platform's input onto these names: the modifier bits and the button numbers
//! below carry bandy's wire values (`libs/bandy/src/signals.rs:702-713`), so the host face's mapping is the identity
//! (vessels/vug-view view.rs asserts each equal at compile time); the UnaOS face maps its input ring onto the same.

use crate::math::{Mat4, Vec3};

/// Shift held (the surface wire's bit 0).
pub const MOD_SHIFT: u8 = 1 << 0;
/// Control held (bit 1).
pub const MOD_CONTROL: u8 = 1 << 1;
/// Alt / Option held (bit 2).
pub const MOD_ALT: u8 = 1 << 2;
/// The right button's number on the wire (the left is 0).
pub const BUTTON_RIGHT: u8 = 1;
/// The middle button's number on the wire.
pub const BUTTON_MIDDLE: u8 = 2;

/// A mouse button. The surface wire carries the left button as `BrowserButton` and the right and middle as
/// `BrowserAuxButton` (VUG-FACE-BUTTONS, LEDGER SR477: quartzite image_view's `rightMouse*:` / `otherMouse*:`); Alt+Left
/// stays the middle button for a trackpad or a one-button mouse (`Preset::resolve`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

impl Button {
    /// The button a `BrowserButton` (0) or `BrowserAuxButton` number names; `None` for the extra buttons (3 and up).
    pub fn from_wire(button: u8) -> Option<Button> {
        match button {
            0 => Some(Button::Left),
            BUTTON_RIGHT => Some(Button::Right),
            BUTTON_MIDDLE => Some(Button::Middle),
            _ => None,
        }
    }
}

/// What a drag (or a click) does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Orbit,
    Pan,
    Zoom,
    /// The context menu (owed: nothing opens yet).
    Menu,
    /// A click selects what is under the cursor.
    Pick,
    None,
}

/// The navigation presets. `Una` is the default (the Blender table): menu and orbit never share a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Una,
    SolidWorks,
    Fusion,
    Blender,
    Onshape,
}

pub const PRESETS: [Preset; 5] = [Preset::Una, Preset::SolidWorks, Preset::Fusion, Preset::Blender, Preset::Onshape];

/// A press that moves less than this (in surface pixels) before its release is a click.
pub const CLICK_PX: f64 = 4.0;

impl Preset {
    /// The table: (button, modifiers among Shift / Control) -> action; the first matching row wins. The wheel zooms to
    /// the cursor in every preset.
    pub fn table(self) -> &'static [(Button, u8, Action)] {
        use Action::*;
        use Button::*;
        match self {
            Preset::Una | Preset::Blender => &[(Middle, 0, Orbit), (Middle, MOD_SHIFT, Pan), (Middle, MOD_CONTROL, Zoom), (Right, 0, Menu)],
            Preset::SolidWorks => &[(Middle, 0, Orbit), (Middle, MOD_CONTROL, Pan), (Middle, MOD_SHIFT, Zoom), (Right, 0, Menu)],
            Preset::Fusion => &[(Middle, MOD_SHIFT, Orbit), (Middle, 0, Pan), (Right, 0, Menu)],
            // Onshape shares the right button between orbit (a drag) and the menu (a click): `click_menu` names it.
            Preset::Onshape => &[(Right, 0, Orbit), (Middle, 0, Pan), (Right, MOD_CONTROL, Pan), (Right, 0, Menu)],
        }
    }

    /// The button whose CLICK (a press that never moved `CLICK_PX`) is the menu while its drag orbits — Onshape's
    /// convention, the one preset where menu and orbit share a button; `None` everywhere else.
    pub fn click_menu(self) -> Option<Button> {
        match self {
            Preset::Onshape => Some(Button::Right),
            _ => None,
        }
    }

    /// The action of a press: Alt+Left is read as Middle first (the one-button / trackpad rows, Blender's emulated
    /// three-button mouse); a bare Left is a pick.
    pub fn resolve(self, button: Button, mods: u8) -> Action {
        let (button, mods) = if button == Button::Left && mods & MOD_ALT != 0 { (Button::Middle, mods & !MOD_ALT) } else { (button, mods) };
        let m = mods & (MOD_SHIFT | MOD_CONTROL);
        if let Some(&(_, _, a)) = self.table().iter().find(|(b, bm, _)| *b == button && *bm == m) {
            return a;
        }
        if button == Button::Left && m == 0 { Action::Pick } else { Action::None }
    }

    pub fn name(self) -> &'static str {
        match self {
            Preset::Una => "una",
            Preset::SolidWorks => "solidworks",
            Preset::Fusion => "fusion",
            Preset::Blender => "blender",
            Preset::Onshape => "onshape",
        }
    }

    pub fn parse(s: &str) -> Option<Preset> {
        PRESETS.iter().copied().find(|p| p.name().eq_ignore_ascii_case(s))
    }

    pub fn next(self) -> Preset {
        let i = PRESETS.iter().position(|p| *p == self).unwrap_or(0);
        PRESETS[(i + 1) % PRESETS.len()]
    }
}

pub const UP: Vec3 = Vec3::new(0.0, 0.0, 1.0);
pub const PITCH_MAX: f32 = 89.5 * core::f32::consts::PI / 180.0;
/// Radians of orbit per pixel of drag.
pub const ORBIT_PER_PX: f32 = 0.008;

/// The camera: an eye, a turntable orientation (yaw about +Z, pitch above the horizon) and a vertical field of view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y: f32,
}

impl Camera {
    /// The orthonormal basis (right, up, forward).
    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let (sy, cy) = (libm::sinf(self.yaw), libm::cosf(self.yaw));
        let (sp, cp) = (libm::sinf(self.pitch), libm::cosf(self.pitch));
        let f = Vec3::new(cp * cy, cp * sy, sp);
        let r = f.cross(UP).normalize();
        let u = r.cross(f);
        (r, u, f)
    }

    /// The view matrix (euclase's right-handed look-at: camera space looks down -Z).
    pub fn view(&self) -> Mat4 {
        let (_, _, f) = self.basis();
        Mat4::look_at_rh(self.eye, self.eye + f, UP)
    }
}
