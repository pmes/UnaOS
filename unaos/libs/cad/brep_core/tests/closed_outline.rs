// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! ONE-CORNER-OUTLINE (LEDGER SR1934): a cut round face whose outline is one closed curve, cut again by another closed curve inside it.

#[path = "common/ball.rs"]
mod ball;

use ball::*;
use brep_core::*;

/// On a plain round wall: a patch whose outline is one closed curve, a second closed curve cut into it beside the outline's corner
/// or away from it. The patch is what a round bar takes of a pipe's side; the cut, a narrower bar.
#[test]
fn a_patch_with_one_closed_outline_is_parted() {
    let pipe = bar(Vec3::Z * -30.0, Vec3::Z, 20.0, 60.0, 0.0);
    for start in [0.0, 1.0, 2.0, 3.0, 4.0, 5.0] {
        let plug = intersection(&pipe, &bar(Vec3::ZERO, Vec3::X, 8.0, 40.0, start), T).unwrap();
        for (y, z) in [(0.0, 0.0), (0.0, 4.0), (0.0, -4.0), (3.0, 1.0)] {
            let pin = bar(v(0.0, y, z), Vec3::X, 2.0, 40.0, 0.4);
            let what = format!("start {start}, a pin at {y}, {z}");
            let cut = difference(&plug, &pin, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
            let core = intersection(&plug, &pin, T).unwrap_or_else(|e| panic!("{what}, both: {e:?}"));
            near(volume(&cut).unwrap() + volume(&core).unwrap(), volume(&plug).unwrap(), 1e-13, &what);
        }
    }
}
