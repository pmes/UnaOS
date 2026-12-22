// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! COLOUR-OF-ONE-ROAD (LEDGER SR1583): every arm answers byte for byte what gneiss_pal's `colour_of` answered before the
//! arms moved here (tests/colour.golden, recorded from it). `cargo test -p trackcolour_core --features av1,h264`.
#![cfg(all(feature = "av1", feature = "h264"))]

mod arms;

#[test]
fn every_arm_answers_as_the_function_it_replaced() {
    assert_eq!(arms::rows(trackcolour_core::colour_of), include_str!("colour.golden"));
}
