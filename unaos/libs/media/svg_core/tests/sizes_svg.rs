// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2073): an SVG picture of under a kilobyte against the work it may ask for. The runner is demux_core's
//! `sizes_kit`.

#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use sizes_kit::within;
use svg_core::{Options, Svg};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

fn draw(b: &[u8]) {
    let _ = Svg::parse(b).map(|s| s.render(16, 16, &Options::default()));
}

/// `levels` groups, each naming the one before it ten times.
fn uses(levels: usize) -> Vec<u8> {
    let mut s = String::from("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9'><defs><rect id='a0' width='9' height='9'/>");
    for i in 1..=levels {
        s += &format!("<g id='a{i}'>{}</g>", format!("<use href='#a{}'/>", i - 1).repeat(10));
    }
    s += &format!("</defs><use href='#a{levels}'/></svg>");
    s.into_bytes()
}

/// The control: two levels of the same picture are drawn.
#[test]
fn a_hundred_uses_are_drawn() {
    within("a_hundred_uses_are_drawn", 10, 32, || uses(2), |b| {
        let p = Svg::parse(b).unwrap().render(16, 16, &Options::default()).unwrap();
        assert_eq!(p.data[3], 255, "the square is drawn");
    });
}

#[test]
#[ignore = "SR2073 open: a use of uses is held to a depth of 48 and to no count"]
fn a_use_of_uses_is_bounded() {
    within("a_use_of_uses_is_bounded", 10, 64, || uses(12), draw);
}

#[test]
#[ignore = "SR2073 open: a line is cut into as many dashes as its length says"]
fn a_long_line_of_short_dashes_is_bounded() {
    let make = || b"<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9'><path d='M0 5H9e6' stroke='red' stroke-dasharray='1e-6'/></svg>".to_vec();
    within("a_long_line_of_short_dashes_is_bounded", 10, 256, make, draw);
}
