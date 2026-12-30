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

//! Quartzite: The Diplomat's Bridge.
//!
//! This library acts as the universal translator between UnaOS's pure logic
//! and the messy, host-specific realities of the outside world. We do not
//! emulate the host; we abstract it. We are polite guests, but we maintain
//! our architectural purity.

#[cfg(test)]
#[path = "../../../unaos/libs/test_fetch.rs"]
mod test_fetch;

pub mod platforms;
pub mod spline;
pub mod surface;
pub mod damage; // AETHERMACGPU-ENGINEDAMAGE (SR341): the damage rect geometry (host-testable)
pub mod text;
pub mod tetra;
pub mod widgets;

// Re-export specific logic types that UI might need directly
pub use bandy::ontology::Shard;
pub use spline::{Spline, BootstrapPayload, Event};
pub use surface::Surface;

// -----------------------------------------------------------------------------
// THE DIPLOMAT'S BRIDGE: NATIVE ABSTRACTIONS
// -----------------------------------------------------------------------------
// These type aliases allow our core applications to write unified bootstrap
// closures while quartzite handles the platform-specific memory and types.
// We strictly enforce target OS and feature flags to ensure zero cross-contamination.

// --- macOS (AppKit) ---
#[cfg(target_os = "macos")]
pub type NativeWindow = objc2_app_kit::NSWindow;
#[cfg(target_os = "macos")]
pub type NativeView = objc2::rc::Retained<objc2_app_kit::NSView>;
#[cfg(target_os = "macos")]
pub use platforms::macos::Backend;
#[cfg(target_os = "macos")]
pub use platforms::macos::meter;
#[cfg(target_os = "macos")]

// --- Windows 11+ (WinUI/Win32) ---
#[cfg(target_os = "windows")]
pub type NativeWindow = (); // Stub pending implementation
#[cfg(target_os = "windows")]
pub type NativeView = (); // Stub pending implementation
#[cfg(target_os = "windows")]
pub use platforms::windows::Backend;

// --- Linux (*nix) / GTK4 ---
#[cfg(all(target_os = "linux", feature = "gtk"))]
pub type NativeWindow = gtk4::ApplicationWindow;
#[cfg(all(target_os = "linux", feature = "gtk"))]
pub type NativeView = gtk4::Widget;
#[cfg(all(target_os = "linux", feature = "gtk"))]
pub use platforms::gtk::Backend;
/// The Console-app summon (GTK): wire the Ctrl+` gesture that opens the live,
/// read-only system-log window. A vessel calls this on its host window; a shell
/// tile/menu can call [`platforms::gtk::console_view::open_console_window`]
/// directly. Summoned facade-natively — never a command-line flag.
#[cfg(all(target_os = "linux", feature = "gtk"))]
pub use platforms::gtk::console_view::{install_console_summon, open_console_window};
#[cfg(all(target_os = "linux", feature = "gtk"))]

// --- Linux (*nix) / Qt ---
#[cfg(all(target_os = "linux", feature = "qt"))]
pub struct NativeWindow {
    pub ptr: *mut std::ffi::c_void,
}
#[cfg(all(target_os = "linux", feature = "qt"))]
pub struct NativeView {
    pub ptr: cxx::UniquePtr<platforms::qt::ffi::LumenMainWindow>,
}
#[cfg(all(target_os = "linux", feature = "qt"))]
pub use platforms::qt::Backend;

// --- Fallback (Headless / Testing) ---
#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    all(target_os = "linux", feature = "gtk"),
    all(target_os = "linux", feature = "qt")
)))]
pub type NativeWindow = ();
#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    all(target_os = "linux", feature = "gtk"),
    all(target_os = "linux", feature = "qt")
)))]
pub type NativeView = ();
#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    all(target_os = "linux", feature = "gtk"),
    all(target_os = "linux", feature = "qt")
)))]
pub struct Backend;

#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    all(target_os = "linux", feature = "gtk"),
    all(target_os = "linux", feature = "qt")
)))]
impl Backend {
    pub fn new<F>(_app_id: &str, _bootstrap: F) -> Self {
        Backend
    }
    /// Headless no-op mirror of the GTK/macOS tetra-vessel constructor, so
    /// vessels that summon a tetra UI (aether-shell) still type-check on
    /// backends without a glass layer.
    pub fn new_tetra_vessel(
        _app_id: &str,
        _title: &str,
        _content_size: (f64, f64),
        _tetra_node: crate::tetra::TetraNode,
        _synapse: bandy::Synapse,
    ) -> Self {
        Backend
    }
    pub fn run(&self) {}
}

/// No-op Console summon for backends without the GTK gesture layer (headless,
/// Qt, Windows, macOS). Keeps the vessel wiring uniform across platforms; the
/// live Console window is a GTK capability today.
#[cfg(not(all(target_os = "linux", feature = "gtk")))]
pub fn install_console_summon(_window: &NativeWindow, _synapse: bandy::Synapse) {}

// -----------------------------------------------------------------------------
// ASSET DEPLOYMENT & INITIALIZATION
// -----------------------------------------------------------------------------

#[cfg(all(target_os = "linux", feature = "gtk"))]
const EMBEDDED_RESOURCE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/quartzite.gresource"));

#[cfg(all(target_os = "linux", feature = "gtk"))]
pub fn deploy_assets(path: &std::path::Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, EMBEDDED_RESOURCE)
}

#[cfg(all(target_os = "linux", feature = "gtk"))]
pub fn init_with_path(path: &std::path::Path) {
    println!(":: QUARTZITE :: Loading assets from: {}", path.display());

    let resource = gtk4::gio::Resource::load(path).expect("Failed to load GResource from path");
    gtk4::gio::resources_register(&resource);

    if let Some(display) = gtk4::gdk::Display::default() {
        let theme = gtk4::IconTheme::for_display(&display);
        theme.add_resource_path("/org/unaos/lumen/icons");
        println!(":: QUARTZITE :: Search Path Added: /org/unaos/lumen/icons");
    }
}

#[cfg(all(target_os = "linux", feature = "gtk"))]
pub fn init() {
    let res_bytes = glib::Bytes::from_static(EMBEDDED_RESOURCE);
    let resource = gtk4::gio::Resource::from_data(&res_bytes).expect("Failed to load GResource");

    gtk4::gio::resources_register(&resource);

    if let Some(display) = gtk4::gdk::Display::default() {
        let theme = gtk4::IconTheme::for_display(&display);
        theme.add_resource_path("/org/unaos/lumen/icons");
    }
}

// --- No-Op Fallbacks for Non-GTK Targets ---

#[cfg(not(all(target_os = "linux", feature = "gtk")))]
pub fn init() {
    // Handled natively by the host OS bundle (e.g., macOS App Bundle)
}

#[cfg(not(all(target_os = "linux", feature = "gtk")))]
pub fn deploy_assets(_path: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(not(all(target_os = "linux", feature = "gtk")))]
pub fn init_with_path(_path: &std::path::Path) {
    // No-op
}
