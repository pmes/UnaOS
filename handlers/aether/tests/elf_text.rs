// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10610): AETHER.ELF's text (`unaos/crates/user-aether/src/txt.rs`, the file itself) on the host, its system calls
//! answered here: whatever a page does with its fonts and its allowance, the address bar's text is drawn.
#![allow(dead_code)]
extern crate alloc;
// The names txt.rs has for its other crates.
extern crate self as font8x8;
extern crate self as una_abi;
extern crate self as vein_ring3;
#[path = "../../../unaos/crates/user-aether/src/txt.rs"]
mod txt;

use layout_core::FontSel;
use std::sync::atomic::{AtomicU64, Ordering};
use txt::{Fonts, Part};

pub const ENOENT: i64 = -2;
pub mod legacy {
    pub static BASIC_LEGACY: [[u8; 8]; 128] = [[0; 8]; 128];
}
pub mod files {
    /// Noto Sans stands for the regular face, which is all that is there.
    pub fn read_whole(path: &[u8], _: usize) -> Result<Vec<u8>, i64> {
        if path != b"/system/fonts/DejaVuSans.ttf" {
            return Err(super::ENOENT);
        }
        Ok(std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fonts/noto-sans/NotoSans-Variable.ttf")).unwrap())
    }
}
static NOW: AtomicU64 = AtomicU64::new(1);
fn now_ms() -> u64 {
    NOW.load(Ordering::Relaxed)
}

const URL: &str = "https://example.com/where-am-i?q=1";
fn ink(t: &mut txt::Txt, s: &str, size: f32) -> Vec<(i32, i32, u8)> {
    let mut px = Vec::new();
    t.draw(0.0, 100.0, s, FontSel::default(), size, 0, &mut |x, y, a| px.push((x, y, a)));
    px
}
/// The review's page: large letters laid over each other, each larger than the cache keeps, until its allowance is gone.
fn page(fonts: &Fonts) -> usize {
    let mut blank = 0;
    for k in 0..120 {
        blank += ink(&mut fonts.0.borrow_mut(), ["A", "W", "M", "Q", "B"][k % 5], 1900.0 + (k % 7) as f32).is_empty() as usize;
    }
    blank
}

#[test]
fn a_page_cannot_blank_the_address() {
    let (t, why) = txt::load();
    assert!(why.is_none());
    let whole = ink(&mut Fonts::new(txt::load().0).ui(), URL, 13.0);
    assert!(whole.len() > 500);
    let fonts = Fonts::new(t);
    for paint in 0..4 {
        let blank = fonts.part(Part::Paint, || {
            let blank = page(&fonts);
            // The same words asked of the page's engine now are blank: its allowance is gone.
            assert!(paint > 0 || ink(&mut fonts.0.borrow_mut(), URL, 13.0).is_empty());
            blank
        });
        assert!(paint > 0 || blank > 0, "the page did not spend its allowance");
        // Titles the pages chose spend theirs.
        fonts.part(Part::Names, || {
            for k in 0..300 {
                ink(&mut fonts.ui(), &format!("{k} \u{416}\u{3a9}{}", char::from_u32(0x100 + k % 400).unwrap()), 600.0 + (k % 50) as f32);
            }
        });
        assert!(fonts.part(Part::Bar, || ink(&mut fonts.ui(), URL, 13.0)) == whole, "paint {paint}: the address is not all there");
        NOW.fetch_add(16, Ordering::Relaxed);
    }
    assert!(fonts.owed_paint());
}

/// The browser's own text is asked of its own engine everywhere.
#[test]
fn the_bar_never_asks_the_pages_engine() {
    let chrome = include_str!("../../../unaos/crates/user-aether/src/chrome.rs");
    assert!(!chrome.contains("fonts.0") && chrome.contains("Part::Bar"));
    let paint = include_str!("../../../unaos/crates/user-aether/src/paint.rs");
    let status = &paint[paint.find("pub fn status(").unwrap()..];
    assert!(!status[..status.find("\n}\n").unwrap()].contains("fonts.0"));
}
