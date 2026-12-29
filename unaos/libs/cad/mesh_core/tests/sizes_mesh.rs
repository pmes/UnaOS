// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2074): a mesh file's counts and references against the bytes it holds. The runner is demux_core's
//! `sizes_kit`.

#[path = "../../../media/demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use mesh_core::{ply, threemf};
use zip_core::{Method, Writer};
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// A 3MF of `n` objects, each made of `each` components naming the object before it; object 1 is one empty mesh.
fn parts(n: usize, each: usize) -> Vec<u8> {
    let mut x = String::from("<model xmlns='http://schemas.microsoft.com/3dmanufacturing/core/2015/02'><resources><object id='1'/>");
    for i in 2..=n {
        x += &format!("<object id='{i}'><components>{}</components></object>", format!("<component objectid='{}'/>", i - 1).repeat(each));
    }
    x += &format!("</resources><build><item objectid='{n}'/></build></model>");
    let mut w = Writer::new();
    w.add("3D/3dmodel.model", x.as_bytes(), Method::Deflated).unwrap();
    w.finish()
}

/// The control: ten times ten parts are read.
#[test]
fn a_hundred_parts_are_read() {
    within("a_hundred_parts_are_read", 10, 32, || parts(3, 10), |b| assert_eq!(threemf::read(b).unwrap().parts.len(), 100));
}

#[test]
#[ignore = "SR2074 open: components of components are expanded with no count"]
fn a_part_of_parts_is_bounded() {
    within("a_part_of_parts_is_bounded", 10, 256, || parts(12, 10), |b| {
        let _ = threemf::read(b);
    });
}

#[test]
#[ignore = "SR2074 open: a chain of components recurses once for each, with no depth"]
fn a_chain_of_parts_does_not_end_the_stack() {
    within("a_chain_of_parts_does_not_end_the_stack", 20, 512, || parts(100_000, 1), |b| {
        let _ = threemf::read(b);
    });
}

#[test]
#[ignore = "SR2074 open: an element with no property is counted to its stated count"]
fn an_element_of_nothing_is_not_counted() {
    let make = || format!("ply\nformat ascii 1.0\nelement vertex 1\nproperty int x\nproperty int y\nproperty int z\nelement a {}\nproperty int b\nelement c {}\nend_header\n0 0 0\n", 0, u64::MAX).into_bytes();
    within("an_element_of_nothing_is_not_counted", 5, 32, make, |b| {
        let _ = ply::read(b);
    });
}
