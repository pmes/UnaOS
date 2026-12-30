// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Dev tool (DOCSIZE, LEDGER SR10650): what the hostile pictures of `tests/hostile` (or the files named) use of
//! the kernel's budget (aarch64's 16 MiB with `SMALL=1`), and how long this host takes over it. `cargo run --release --example svgcost [file.svg ...]`
#[path = "../tests/hostile/mod.rs"]
mod hostile;
use std::time::Instant;
use svg_core::{Budget, Meter, Options, Svg};

fn main() {
    let files: Vec<String> = std::env::args().skip(1).collect();
    let cases: Vec<(String, Vec<u8>)> = if files.is_empty() {
        hostile::cases().into_iter().map(|(n, b)| (n.to_string(), b)).collect()
    } else {
        files.into_iter().map(|f| (f.rsplit('/').next().unwrap().to_string(), std::fs::read(&f).unwrap())).collect()
    };
    let budget = Budget::of_bytes(if std::env::var("SMALL").is_ok() { 16 << 20 } else { 128 << 20 }, Budget::PICTURE_WORK);
    println!("{:32} {:>9} {:>8} {:>8} | {:>8} {:>8} {:>7} {:>6} {}", "picture", "bytes", "parse ms", "Munits", "draw ms", "Munits", "MiB", "stack", "refused");
    let mut worst = (0.0f64, 0.0f64);
    for (name, b) in &cases {
        let m = Meter::new(budget);
        let t = Instant::now();
        let s = Svg::parse_with(b, &m);
        let parse = t.elapsed().as_secs_f64() * 1e3;
        print!("{name:32} {:>9} {parse:>8.1} {:>8.1} | ", b.len(), m.used().0 as f64 / 1e6);
        worst.0 = worst.0.max(parse);
        let Ok(s) = s else {
            println!("not read: {:?}", m.stopped());
            continue;
        };
        let read = m.used().0;
        let dec = |b: &[u8]| pixel_core::decode_first_frame_within(b, &pixel_core::Budget::for_host()).ok().map(|i| svg_core::DecodedImage { width: i.width as usize, height: i.height as usize, rgba: i.rgba });
        let opts = Options { image_decoder: Some(dec), ..Options::default() };
        let t = Instant::now();
        let r = s.render_with(s.size().0, s.size().1, &opts, &m);
        let draw = t.elapsed().as_secs_f64() * 1e3;
        let (w, mem, stack) = m.used();
        worst.1 = worst.1.max(parse + draw);
        println!("{draw:>8.1} {:>8.1} {:>7.1} {stack:>6} {:?}{}", (w - read) as f64 / 1e6, mem as f64 / 1048576.0, m.stopped(), if r.is_err() { " no canvas" } else { "" });
    }
    println!("worst: parse {:.1} ms, both {:.1} ms", worst.0, worst.1);
}
