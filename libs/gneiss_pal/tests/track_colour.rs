// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! COLOUR-OF-ONE-ROAD (LEDGER SR1583): `dsp::video::colour_of` is trackcolour_core's, and answers byte for byte what
//! gneiss_pal's own did before the arms moved (the recorded text). Needs the `av1` feature, as Stria builds it.
#![cfg(feature = "av1")]

#[path = "../../../unaos/libs/media/trackcolour_core/tests/arms/mod.rs"]
mod arms;

#[test]
fn the_re_export_answers_as_the_function_it_replaced() {
    let got = arms::rows(gneiss_pal::dsp::video::colour_of);
    println!("{got}");
    assert_eq!(got, include_str!("../../../unaos/libs/media/trackcolour_core/tests/colour.golden"));
}
