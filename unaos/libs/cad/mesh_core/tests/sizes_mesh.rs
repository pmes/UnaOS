// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2074, cured by SR2082): a mesh file's counts and references against the bytes it holds. The runner is demux_core's
//! `sizes_kit`.

#[path = "../../../media/demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use mesh_core::threemf::ThreeMfError;
use mesh_core::{Budget, Over, ply, threemf};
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
    within("a_hundred_parts_are_read", 10, 32, || parts(3, 10), |b| assert_eq!(threemf::read(b, &Budget::for_host()).unwrap().parts.len(), 100));
}

#[test]
fn a_part_of_parts_is_bounded() {
    within("a_part_of_parts_is_bounded", 10, 256, || parts(12, 10), |b| {
        assert_eq!(threemf::read(b, &Budget::for_host()), Err(ThreeMfError::Over(Over::Parts)));
    });
}

#[test]
fn a_chain_of_parts_does_not_end_the_stack() {
    within("a_chain_of_parts_does_not_end_the_stack", 20, 512, || parts(100_000, 1), |b| {
        assert!(matches!(threemf::read(b, &Budget::for_host()), Err(ThreeMfError::TooDeep { .. })));
    });
}

#[test]
fn an_element_of_nothing_is_not_counted() {
    let make = || format!("ply\nformat ascii 1.0\nelement vertex 1\nproperty int x\nproperty int y\nproperty int z\nelement a {}\nproperty int b\nelement c {}\nend_header\n0 0 0\n", 0, u64::MAX).into_bytes();
    within("an_element_of_nothing_is_not_counted", 5, 32, make, |b| {
        assert_eq!(ply::read(b).unwrap().positions.len(), 1, "the element of nothing is passed over");
    });
}

/// SR2082: components that come to nothing are steps all the same, and the last depth that is read is the last.
#[test]
fn parts_of_nothing_are_counted() {
    let make = || {
        let mut m = String::from("<model xmlns='http://schemas.microsoft.com/3dmanufacturing/core/2015/02'><resources><object id='1' type='support'/>");
        for i in 2..=12 {
            m += &format!("<object id='{i}'><components>{}</components></object>", format!("<component objectid='{}'/>", i - 1).repeat(10));
        }
        m += "</resources><build><item objectid='12'/></build></model>";
        let mut w = Writer::new();
        w.add("3D/3dmodel.model", m.as_bytes(), Method::Deflated).unwrap();
        w.finish()
    };
    within("parts_of_nothing_are_counted", 30, 64, make, |b| {
        assert_eq!(threemf::read(b, &Budget::for_host()), Err(ThreeMfError::Over(Over::Work)));
    });
    // Object 1 is the mesh: 64 components deep is read, 65 is not.
    assert_eq!(threemf::read(&parts(65, 1), &Budget::for_host()).unwrap().parts.len(), 1);
    assert_eq!(threemf::read(&parts(66, 1), &Budget::for_host()), Err(ThreeMfError::TooDeep { id: 2 }));
}

/// SR2082: the largest a person opens, in a desktop's room: ten thousand parts, and a plate of a hundred copies of 100,000 triangles.
#[test]
fn a_plate_and_an_assembly_are_read() {
    let small = Budget { max_bytes: 8192, ..Budget::for_host() };
    assert_eq!(threemf::read(&parts(4, 10), &small), Err(ThreeMfError::Over(Over::Bytes)), "the bytes are asked, a thousand parts' of nothing too");
    let less = Budget { max_bytes: 100, ..Budget::for_host() };
    assert!(matches!(threemf::read(&parts(2, 1), &less), Err(ThreeMfError::Zip(zip_core::Refusal::TooLarge { .. }))), "and the text's before it is unpacked");
    assert_eq!(threemf::read(&parts(5, 10), &Budget::for_host()).unwrap().parts.len(), 10_000);
    let side = 223; // 224 x 224 points, 99,458 triangles
    let mut m = String::from("<model xmlns='http://schemas.microsoft.com/3dmanufacturing/core/2015/02'><resources><object id='1'><mesh><vertices>");
    for i in 0..=side {
        for j in 0..=side {
            m += &format!("<vertex x='{i}' y='{j}' z='0'/>");
        }
    }
    m += "</vertices><triangles>";
    for i in 0..side {
        for j in 0..side {
            let a = i * (side + 1) + j;
            m += &format!("<triangle v1='{a}' v2='{}' v3='{}'/><triangle v1='{}' v2='{}' v3='{}'/>", a + 1, a + side + 1, a + 1, a + side + 2, a + side + 1);
        }
    }
    m += "</triangles></mesh></object></resources><build>";
    m += &"<item objectid='1'/>".repeat(100);
    m += "</build></model>";
    let mut w = Writer::new();
    w.add("3D/3dmodel.model", m.as_bytes(), Method::Deflated).unwrap();
    let plate = threemf::read(&w.finish(), &Budget::for_host()).unwrap();
    assert_eq!((plate.parts.len(), plate.parts[99].mesh.triangles.len()), (100, 2 * side * side));
}
