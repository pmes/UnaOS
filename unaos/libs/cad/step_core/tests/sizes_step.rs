// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2074): a STEP file's lists against the bytes it holds. The runner is demux_core's
//! `sizes_kit`.

#[path = "../../../media/demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use brep_core::Tol;
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// The fixture cube with each shell, face and loop list of one entity said `n` times over.
fn cube(n: usize) -> Vec<u8> {
    let s = String::from_utf8(std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/cube.step")).unwrap()).unwrap();
    let many = |one: &str| vec![one; n].join(",");
    s.replace("#100,#110,#120,#130,#140,#150", &format!("{},#110,#120,#130,#140,#150", many("#100")))
        .replace("(#101)", &format!("({})", many("#101")))
        .replace("(#103,#104,#105,#106)", &format!("({})", many("#103,#104,#105,#106")))
        .into_bytes()
}

fn read(b: &[u8]) -> bool {
    step_core::read(std::str::from_utf8(b).unwrap(), Tol::DEFAULT).is_ok()
}

/// The control: the cube said once is read.
#[test]
fn the_cube_said_once_is_read() {
    within("the_cube_said_once_is_read", 10, 64, || cube(1), |b| assert!(read(b)));
}

#[test]
#[ignore = "SR2074 open: a shell, a face and a loop that name the same thing many times are read as many times"]
fn a_list_of_the_same_thing_is_bounded() {
    within("a_list_of_the_same_thing_is_bounded", 10, 256, || cube(2_000), |b| {
        read(b);
    });
}
