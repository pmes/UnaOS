// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! AETHER-TREE-FACE (LEDGER SR2097): a page whose whole text is drawn with one face of the tree, so that a test which measures text
//! judges the same on every machine. The face comes by the product's own road, an `@font-face` rule on a `file:` page; it is Noto Sans
//! (SIL OFL, fonts/noto-sans/LICENSE), for it has no axis but the weight. The figures of the tests that use it were read from Chromium
//! 158 on the same page with the same file: docs/dev/evidence/wave36-seat/benchjoin/tree-face.
#![allow(dead_code)]

use std::cell::Cell;

/// The family that the rule names; no installed one has this name.
pub const NAME: &str = "TreeFace";
const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fonts/noto-sans/NotoSans-Variable.ttf");

thread_local! {
    static ASKED: Cell<bool> = const { Cell::new(false) };
}

/// While it lives, [`page`] gives this thread's pages the face.
pub struct Asked(());

impl Drop for Asked {
    fn drop(&mut self) {
        ASKED.with(|a| a.set(false));
    }
}

/// The pages of this test are drawn with the tree's face, until what is answered goes.
#[must_use]
pub fn asked() -> Asked {
    ASKED.with(|a| a.set(true));
    Asked(())
}

fn rules_of(src: &str) -> String {
    format!("<style>@font-face {{ font-family: {NAME}; src: url({src}); font-weight: 100 900 }} * {{ font-family: {NAME} !important }}</style>")
}

/// The rules for the head of a `file:` page.
pub fn rules() -> String {
    rules_of(&format!("file://{}", std::fs::canonicalize(FILE).expect("the tree's face").display()))
}

/// The rules for the head of any page, with the face in them.
pub fn rules_with_the_face_inside() -> String {
    use base64::Engine;
    rules_of(&format!("data:font/ttf;base64,{}", base64::engine::general_purpose::STANDARD.encode(std::fs::read(FILE).expect("the tree's face"))))
}

/// `html` with the face and the address it must have, for a page of the web may name no file (SR2044); None when no test asked.
pub fn page(html: &str) -> Option<(&'static str, String)> {
    if !ASKED.with(Cell::get) {
        return None;
    }
    let head = ["<head>", "<html>"].into_iter().find_map(|t| html.find(t).map(|i| i + t.len())).expect("a page with a head");
    Some(("file:///tree-face.html", [&html[..head], &rules(), &html[head..]].concat()))
}

/// The page was loaded: `family` is of the face that its text gets. A fallback to an installed face is no judgement, so it ends the test.
#[track_caller]
pub fn came(family: Option<&str>) {
    assert_eq!(family, Some(NAME), "the page's text is not drawn with the tree's face");
}
