// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Lesser General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Lesser General Public License for more details.
//
// You should have received a copy of the GNU Lesser General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.
#[cfg(test)]
#[path = "../../../unaos/libs/test_fetch.rs"]
mod test_fetch;

pub mod cortex;
pub mod mat4;
pub mod quad;
pub mod quat;
pub mod utils;
pub mod vec3;
pub mod vec4; // <-- Wired into the nervous system

// Alias shims for vug's import shape (`euclase::mat::Mat4`, `euclase::vec::{Vec3, Vec4}`).
pub mod mat {
    pub use crate::mat4::Mat4;
}
pub mod vec {
    pub use crate::vec3::Vec3;
    pub use crate::vec4::Vec4;
}

/// Re-export wgpu so consumers (facet) can name filter modes, colors, and
/// surface errors without carrying their own wgpu dependency line.
pub use wgpu;

pub use mat4::Mat4;
pub use quat::Quat;
pub use vec3::Vec3;
pub use vec4::Vec4;
