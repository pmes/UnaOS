// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10610): prints, for each font under `FONT_SAME_DIR` (`:` between directories), a hash of 400 texts made of
//! the face's OWN characters, shaped at the default and at a varied instance, for a before/after compared by hand.
use font_core::{Font, ShapeOptions};
#[test]
#[ignore = "prints the hashes of FONT_SAME_DIR"]
fn each_face_in_its_own_script() {
    let Ok(dirs) = std::env::var("FONT_SAME_DIR") else { return println!("NOT RUN font_core::each_face_in_its_own_script: FONT_SAME_DIR unset") };
    let (mut todo, mut files): (Vec<std::path::PathBuf>, Vec<_>) = (dirs.split(':').map(Into::into).collect(), Vec::new());
    while let Some(d) = todo.pop() {
        for p in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
            match p.extension().and_then(|x| x.to_str()) {
                _ if p.is_dir() => todo.push(p),
                Some("ttf" | "otf" | "ttc") => files.push(p),
                _ => {}
            }
        }
    }
    files.sort();
    for p in files {
        let data = std::fs::read(&p).unwrap();
        let Ok(base) = Font::parse(&data) else { continue };
        let hi: Vec<f32> = base.axes().iter().map(|a| a.max - (a.max - a.default) * 0.3).collect();
        let faces = if base.is_variable() { vec![base.instance(&hi), base] } else { vec![base] };
        let (mut h, mut n) = (0xcbf2_9ce4_8422_2325u64, 0usize);
        for f in &faces {
            let m: Vec<char> = f.unicode_map().iter().filter_map(|e| char::from_u32(e.0)).collect();
            let mut x = 99u32;
            let mut any = |n: usize| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (x >> 8) as usize % n.max(1)
            };
            for k in 0..400 {
                let (at, chars) = (any(m.len()), [3, 12, 40, 150][k % 4]);
                let t: String = (0..chars).filter_map(|k| if k % 9 == 8 { Some(' ') } else { m.get((at + any(100)).min(m.len() - 1)).copied() }).collect();
                for g in font_core::shape(f, &t, &ShapeOptions::default()) {
                    n += 1;
                    for v in [g.glyph as i64, g.cluster as i64, g.x_advance as i64, g.x_offset as i64, g.y_offset as i64] {
                        h = (h ^ v as u64).wrapping_mul(0x100_0000_01b3);
                    }
                }
            }
        }
        println!("SCRIPT {} {n} glyphs {h:016x}", p.display());
    }
}
