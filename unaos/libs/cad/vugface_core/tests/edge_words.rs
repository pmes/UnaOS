// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! EDGE-TOOL-LETTERS (LEDGER SR1694): every letter the rounding tool says is drawn. The screen's font is capitals; the tool's words were
//! handed to it small, and most letters drew nothing. A frame with the tool's words is the frame without them and those words in capitals.

mod study_common;

use study_common::*;
use vugface_core::raster::{self, rgba};
use vugface_core::sketch::{ACTIVE, REFUSED};

fn block() -> F {
    open(&format!("{HEAD}{}extrude b sketch=s1 outer=s1l1 dir=[0 0 1] length=10\n", rect("s1", 30.0, 20.0)))
}

/// Letters drawn by `raster::text`, all of them in the font.
fn say(fr: &mut raster::Frame, s: &str, x: f32, y: f32, col: [u8; 4]) {
    assert!(s.chars().all(raster::has_glyph), "{s}");
    raster::text(fr, s, x, y, col);
}

#[test]
fn every_letter_the_rounding_tool_says_is_drawn() {
    // Off the part: what to do.
    let mut f = block();
    f.hover(2.0, 2.0);
    let mut want = f.frame();
    assert!(f.key("f") && f.v.fillet.as_ref().is_some_and(|t| t.edge.is_none()));
    say(&mut want, "PICK AN EDGE", 6.0, 20.0, rgba(ACTIVE));
    assert!(f.frame().rgba == want.rgba, "PICK AN EDGE");
    // On the top's front edge: the letter before the figure, for a round and for a chamfer.
    let mid = [15.0, 0.0, 10.0];
    for (key, letter) in [("f", "R=12"), ("F", "D=12")] {
        let mut f = block();
        let (x, y) = f.v.project_f64(mid).expect("in view");
        f.hover(x, y + 1.0);
        assert!(f.key(key) && f.v.fillet.as_ref().is_some_and(|t| t.edge.is_some()), "{key}");
        let mut want = f.frame(); // "R=" is there already; drawn again it is the same dots
        f.typed("12");
        let (x, y) = (x as f32, y as f32);
        say(&mut want, letter, x + 6.0, y - 14.0, rgba(ACTIVE));
        assert!(f.frame().rgba == want.rgba, "{letter}");
        // Too large: the document's sentence, from the top left, and its place marked.
        let mut want = f.frame();
        f.key("Return");
        say(&mut want, "!", x + 6.0, y + 4.0, rgba(REFUSED));
        say(&mut want, "RADIUSTOOLARGE: THE ROUNDING OR CHAMFER RUNS INTO ANOTHER EDGE THERE", 6.0, 36.0, rgba(REFUSED));
        say(&mut want, "KEEP IT UNDER 10 MM", 6.0, 50.0, rgba(REFUSED));
        assert!(f.frame().rgba == want.rgba, "{:?}", f.v.fillet.as_ref().and_then(|t| t.note.clone()));
    }
}
