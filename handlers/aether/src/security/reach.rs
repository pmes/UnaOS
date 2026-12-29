// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FILE-REACH (LEDGER SR2044, SR10590): what a page may name at all, by the scheme of the address; before a cache, the disk
//! or the network is asked.
//!
//! CHARTER: Aether, the web platform's security model.
//!
//! [`may_name`] and [`Road`] are SR2044's (e01e4e38d), word for word: one rule for both faces. This file is std-free (core + alloc):
//! APPS/AETHER.ELF links it by `#[path]` (unaos/crates/user-aether/src/main.rs). When SR2044 is merged here its file is kept, and its
//! two functions that ask the host engine's own page (`page_may_name`, `script`) go behind `#[cfg(not(target_os = "none"))]`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Road {
    /// `<script src>` without `type=module`.
    Script,
    /// A module, `import()`, what a module imports, and JSON and CSS by either.
    Module,
    /// A worker's script and all it loads.
    Worker,
    /// A picture, a sheet, a font, a film, a text track.
    Other,
}

/// Whether the document at `client` may name `url` for `road`.
pub fn may_name(client: &str, url: &str, road: Road) -> bool {
    let scheme = url.trim_start().split(':').next().unwrap_or("").to_ascii_lowercase();
    match scheme.as_str() {
        "http" | "https" | "data" | "blob" => true,
        "file" => matches!(road, Road::Script | Road::Other) && client.starts_with("file:"),
        _ => road == Road::Other,
    }
}
