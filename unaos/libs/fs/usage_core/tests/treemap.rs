// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE GEOMETRY (T5): the squarified cells tile the rectangle exactly (areas sum to it, no two overlap, none leaves
//! it), each cell's area is its share within its edges' rounding, a point hits the cell that holds it, the same
//! input gives the same layout, and the aspect ratios and the movement under a 1 % change are MEASURED and pinned.

use usage_core::treemap::{Rect, hit, merge_small, squarify};
use usage_core::Cell;

/// A deterministic spread of sizes (a linear congruential sequence, cubed so a few items are large).
fn sizes(n: usize, seed: u64) -> Vec<u64> {
    let mut x = seed;
    (0..n)
        .map(|_| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let r = (x >> 40) % 1000 + 1;
            r * r * r / 1000 + 1
        })
        .collect()
}

fn check_tiling(w: &[u64], r: Rect) -> f64 {
    let rects = squarify(w, r);
    let total: u128 = w.iter().map(|&x| x as u128).sum();
    let sum: i64 = rects.iter().map(|q| q.area()).sum();
    assert_eq!(sum, r.area(), "the cells tile the rectangle");
    let mut worst = 1.0f64;
    for (i, a) in rects.iter().enumerate() {
        assert!(a.x >= r.x && a.y >= r.y && a.x + a.w <= r.x + r.w && a.y + a.h <= r.y + r.h, "inside: {a:?}");
        for b in &rects[i + 1..] {
            assert!(!(a.area() > 0 && b.area() > 0 && a.intersects(b)), "overlap {a:?} {b:?}");
        }
        let share = w[i] as f64 * r.area() as f64 / total as f64;
        let err = (a.area() as f64 - share).abs();
        assert!(err <= (a.w + a.h + 1) as f64, "area {} vs share {share:.1} for {a:?}", a.area());
        if a.area() > 0 {
            worst = worst.max(a.aspect());
        }
    }
    worst
}

#[test]
fn the_cells_tile_the_rectangle_exactly() {
    let rects = [Rect::new(0, 0, 800, 500), Rect::new(10, 22, 333, 77), Rect::new(0, 0, 1, 1000), Rect::new(5, 5, 50, 50)];
    for (k, r) in rects.into_iter().enumerate() {
        for n in [1usize, 2, 3, 7, 20, 60] {
            check_tiling(&sizes(n, 17 + k as u64 * 31 + n as u64), r);
        }
    }
}

/// The worst aspect ratio squarified reaches on these inputs, measured at authoring and pinned (an empirical
/// property of the algorithm, not a bound it proves).
#[test]
fn aspect_ratios_are_measured_and_pinned() {
    let r = Rect::new(0, 0, 800, 500);
    let mut got = Vec::new();
    for n in [7usize, 20, 60] {
        let w = sizes(n, 99 + n as u64);
        let (kept, _, _) = merge_small(&w, r.area(), 6);
        let kw: Vec<u64> = kept.iter().map(|&i| w[i]).collect();
        got.push((check_tiling(&kw, r) * 1000.0).round() / 1000.0);
    }
    println!("worst aspects {got:?}");
    assert_eq!(got, PINNED_ASPECTS.to_vec());
}

/// Measured at authoring (20 items: one long thin last cell — squarified promises no bound).
const PINNED_ASPECTS: [f64; 3] = [7.0, 31.0, 2.4];

#[test]
fn a_point_hits_the_cell_that_holds_it() {
    let r = Rect::new(0, 0, 640, 400);
    let w = sizes(30, 5);
    let rects = squarify(&w, r);
    let cells: Vec<Cell> = rects.iter().enumerate().map(|(i, &rect)| Cell { rect, key: i, depth: 0 }).collect();
    for (i, c) in cells.iter().enumerate() {
        if c.rect.area() == 0 {
            continue;
        }
        let (x, y) = c.rect.centre();
        assert_eq!(hit(&cells, x, y), Some(i));
    }
    assert_eq!(hit(&cells, -1, 0), None);
    assert_eq!(hit(&cells, 640, 0), None);
}

#[test]
fn the_same_input_gives_the_same_layout() {
    let w = sizes(40, 7);
    let r = Rect::new(0, 0, 900, 600);
    assert_eq!(squarify(&w, r), squarify(&w, r));
}

#[test]
fn small_items_merge_into_one_exact_cell() {
    let w = vec![5_000u64, 3_000, 1_000, 1, 1, 2, 3];
    let (kept, sw, sc) = merge_small(&w, 400 * 300, 6);
    // 3 / 9007 of 120,000 px is 40 px (kept, above 6 x 6); 2, 1 and 1 are below it.
    assert_eq!(kept, vec![0, 1, 2, 6]);
    assert_eq!((sw, sc), (4, 3));
    // One small item alone keeps its own name.
    let (kept, sw, sc) = merge_small(&[5_000, 1], 400 * 300, 6);
    assert_eq!((kept, sw, sc), (vec![0, 1], 0, 0));
}

/// How far the other cells move when one item grows by 1 %: measured and pinned (no stronger claim).
#[test]
fn a_one_percent_change_is_measured() {
    let r = Rect::new(0, 0, 800, 500);
    let w = sizes(25, 11);
    let a = squarify(&w, r);
    let mut w2 = w.clone();
    let k = w.iter().enumerate().max_by_key(|(_, x)| **x).unwrap().0;
    w2[k] += w2[k] / 100;
    let b = squarify(&w2, r);
    let mut moved = 0i32;
    for i in 0..w.len() {
        if i == k {
            continue;
        }
        let (p, q) = (a[i], b[i]);
        moved = moved.max((p.x - q.x).abs()).max((p.y - q.y).abs()).max((p.x + p.w - q.x - q.w).abs()).max((p.y + p.h - q.y - q.h).abs());
    }
    println!("max edge shift {moved}px");
    assert_eq!(moved, PINNED_SHIFT);
}

/// Measured at authoring.
const PINNED_SHIFT: i32 = 1;
