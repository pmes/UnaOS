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

// ---- SIZEREAD-2: the cure read again by another hand ----

fn model(x: &str) -> Vec<u8> {
    let mut w = Writer::new();
    w.add("3D/3dmodel.model", x.as_bytes(), Method::Deflated).unwrap();
    w.finish()
}

/// SR2111: a tag of 200,000 attributes: each is looked for among all before it (svg_core's xml.rs), and no step is counted.
#[test]
#[ignore = "red: LEDGER SR2111"]
fn a_tag_of_many_names_is_bounded() {
    let make = || model(&format!("<model {}><build/></model>", (0..200_000).map(|k| format!("a{k}='' ")).collect::<String>()));
    within("a_tag_of_many_names_is_bounded", 10, 512, make, |b| {
        let _ = threemf::read(b, &Budget::for_host());
    });
}

/// SR2111: a print of a million triangles is a file people have (a scan, a figure); the XML reader's limit of nodes, made for
/// pictures, refuses it whatever the caller's room.
#[test]
#[ignore = "red: LEDGER SR2111"]
fn a_model_of_a_million_triangles_is_read() {
    let make = || {
        let side = 710;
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
        model(&(m + "</triangles></mesh></object></resources><build><item objectid='1'/></build></model>"))
    };
    within("a_model_of_a_million_triangles_is_read", 120, 2048, make, |b| {
        assert_eq!(threemf::read(b, &Budget::for_host()).map(|m| m.parts[0].mesh.triangles.len()), Ok(2 * 710 * 710));
    });
}

/// SR2082, held: components that go round, by one step and by many, end as a cycle or by a count, and never by the stack; and what a
/// document builds is counted over all its items.
#[test]
fn parts_that_go_round_end() {
    let head = "<model xmlns='http://schemas.microsoft.com/3dmanufacturing/core/2015/02'><resources>";
    let one = format!("{head}<object id='1'><components><component objectid='1'/></components></object></resources><build><item objectid='1'/></build></model>");
    assert_eq!(threemf::read(&model(&one), &Budget::for_host()), Err(ThreeMfError::ComponentCycle { id: 1 }));
    let ring = |n: usize| {
        let o: String = (0..n).map(|i| format!("<object id='{i}'><components><component objectid='{}'/></components></object>", (i + 1) % n)).collect();
        model(&format!("{head}{o}</resources><build><item objectid='0'/></build></model>"))
    };
    assert_eq!(threemf::read(&ring(64), &Budget::for_host()), Err(ThreeMfError::ComponentCycle { id: 0 }));
    assert_eq!(threemf::read(&ring(1000), &Budget::for_host()), Err(ThreeMfError::TooDeep { id: 64 }));
    // Rings within rings: every object names all of them.
    let all: String = (0..40).map(|i| format!("<component objectid='{i}'/>")).collect();
    let o: String = (0..40).map(|i| format!("<object id='{i}'><components>{all}</components></object>")).collect();
    assert_eq!(threemf::read(&model(&format!("{head}{o}</resources><build><item objectid='0'/></build></model>")), &Budget::for_host()), Err(ThreeMfError::ComponentCycle { id: 0 }));
    // 70,000 items of one part: past the parts, item by item.
    let many = format!("{head}<object id='1'/></resources><build>{}</build></model>", "<item objectid='1'/>".repeat(70_000));
    assert_eq!(threemf::read(&model(&many), &Budget::for_host()), Err(ThreeMfError::Over(Over::Parts)));
}
