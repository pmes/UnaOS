// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The f32 vector maths the camera and the raster read (VUGFACECORE, LEDGER SR1326): a TRANSCRIPTION, op for op, of
//! the subset of euclase's `Vec3` / `Vec4` / `Mat4` that `vessels/vug-view`'s view.rs and raster.rs called, so the
//! frame is the same bytes it was (the cube PNG of `cube_front_view_pixels_and_png` byte-identical).
//!
//! CHARTER: Vug — shared-core. A child of the face core. Why a transcription and not a link: euclase links wgpu and
//! transmutes in `Mat4::to_cols_array` (`libs/euclase/src/mat4.rs:197`), so a no_std core cannot link it, and
//! geom_core's `Vec3` is f64 (it would move the reference image). This module is the ONE f32 camera maths of Vug (the
//! host face no longer links euclase). Owed VUG-FACE-MATH-ONE: euclase's maths split into a no_std crate both link,
//! after which this module is proved equivalent fn by fn and deleted. Each fn names its euclase source line.
//! `magnitude` takes `libm::sqrtf` exactly as euclase does (`libs/euclase/src/vec3.rs:113`).

use core::ops::{Add, Div, Mul, Neg, Sub};

/// A 3-vector of f32 (euclase `Vec3`, `libs/euclase/src/vec3.rs:27-31`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    /// `libs/euclase/src/vec3.rs:36`.
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    /// `libs/euclase/src/vec3.rs:42`.
    pub const fn zero() -> Self {
        Self { x: 0.0, y: 0.0, z: 0.0 }
    }

    /// `libs/euclase/src/vec3.rs:85`.
    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    /// `libs/euclase/src/vec3.rs:94` (right-handed).
    pub fn cross(self, other: Self) -> Self {
        Self {
            x: self.y * other.z - self.z * other.y,
            y: self.z * other.x - self.x * other.z,
            z: self.x * other.y - self.y * other.x,
        }
    }

    /// `libs/euclase/src/vec3.rs:106`.
    pub fn mag_sq(self) -> f32 {
        self.dot(self)
    }

    /// `libs/euclase/src/vec3.rs:112`.
    pub fn magnitude(self) -> f32 {
        libm::sqrtf(self.mag_sq())
    }

    /// `libs/euclase/src/vec3.rs:126`: the zero vector for a zero-length input.
    pub fn normalize(self) -> Self {
        let m = self.magnitude();
        if m > 0.0 { self / m } else { Self::zero() }
    }
}

/// `libs/euclase/src/vec3.rs:140`.
impl Default for Vec3 {
    fn default() -> Self {
        Self::zero()
    }
}

/// `libs/euclase/src/vec3.rs:147`.
impl Add for Vec3 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

/// `libs/euclase/src/vec3.rs:162`.
impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

/// `libs/euclase/src/vec3.rs:177`.
impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, rhs: f32) -> Self {
        Self::new(self.x * rhs, self.y * rhs, self.z * rhs)
    }
}

/// `libs/euclase/src/vec3.rs:216`.
impl Div<f32> for Vec3 {
    type Output = Self;
    fn div(self, rhs: f32) -> Self {
        Self::new(self.x / rhs, self.y / rhs, self.z / rhs)
    }
}

/// `libs/euclase/src/vec3.rs:246`.
impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

/// A 4-vector of f32, the lanes `Mat4` reads (euclase `Vec4`, `libs/euclase/src/vec4.rs:28-33`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Vec4 {
    /// `libs/euclase/src/vec4.rs:38`.
    pub const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    /// `libs/euclase/src/vec4.rs:44`.
    pub const fn from_vec3(v: Vec3, w: f32) -> Self {
        Self { x: v.x, y: v.y, z: v.z, w }
    }

    /// `libs/euclase/src/vec4.rs:55`.
    pub const fn xyz(self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }
}

/// `libs/euclase/src/vec4.rs:122`.
impl Add for Vec4 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z, self.w + rhs.w)
    }
}

/// `libs/euclase/src/vec4.rs:162`.
impl Mul<f32> for Vec4 {
    type Output = Self;
    fn mul(self, rhs: f32) -> Self {
        Self::new(self.x * rhs, self.y * rhs, self.z * rhs, self.w * rhs)
    }
}

/// A column-major 4x4 matrix of f32 (euclase `Mat4`, `libs/euclase/src/mat4.rs:30-32`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4 {
    pub cols: [Vec4; 4],
}

impl Mat4 {
    /// The right-handed look-at view matrix: camera space looks down -Z (`libs/euclase/src/mat4.rs:159-172`).
    pub fn look_at_rh(eye: Vec3, center: Vec3, up: Vec3) -> Self {
        let f = (center - eye).normalize();
        let s = f.cross(up).normalize();
        let u = s.cross(f);
        Self {
            cols: [
                Vec4::new(s.x, u.x, -f.x, 0.0),
                Vec4::new(s.y, u.y, -f.y, 0.0),
                Vec4::new(s.z, u.z, -f.z, 0.0),
                Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
            ],
        }
    }

    /// `libs/euclase/src/mat4.rs:176`.
    pub fn mul_vec4(self, v: Vec4) -> Vec4 {
        self.cols[0] * v.x + self.cols[1] * v.y + self.cols[2] * v.z + self.cols[3] * v.w
    }

    /// A point (w = 1) with the perspective divide (`libs/euclase/src/mat4.rs:182-185`).
    pub fn transform_point3(self, v: Vec3) -> Vec3 {
        let res = self.mul_vec4(Vec4::from_vec3(v, 1.0));
        res.xyz() / res.w
    }
}
