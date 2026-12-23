// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FINDERTHUMBS (SR1499, SR1500): a folder of `n` synthetic photos written inside a FRESH test directory with
//! pixel_core's in-tree JPEG writer (SR1489's `jpeg_synth`, reused by path). Eight distinct JPEGs, every other name
//! a hard link to one of them: 5,000 names cost eight files of bytes. Since THUMB-STORE-TRAIT (LEDGER SR1787) the names of
//! one file share its one picture, so at most eight are ever made: what is asked and when is each name's own still.

#[path = "../../../../unaos/libs/media/pixel_core/tests/common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;

use std::path::Path;

/// `IMG_0000.jpg` .. in `dir` (which must exist), `w x h` photos.
pub fn folder(dir: &Path, n: usize, w: usize, h: usize) -> Vec<String> {
    use jpeg_synth::*;
    let firsts: Vec<std::path::PathBuf> = (0..8.min(n))
        .map(|i| {
            let p = dir.join(format!("IMG_{i:04}.jpg"));
            // Eight looks: the writer's photo, gradient and checker contents, some turned by their EXIF orientation.
            let content: Content = [photo, gradient, photo, checker, photo, gradient, photo, photo][i];
            let orientation = [None, Some(3), Some(6), None, Some(8), Some(6), Some(3), None][i];
            std::fs::write(&p, jpeg_synth::write(&Spec { quality: 70 + 3 * i as u32, orientation, ..Spec::new(w, h, S420, content) })).unwrap();
            p
        })
        .collect();
    for i in 8..n {
        std::fs::hard_link(&firsts[i % 8], dir.join(format!("IMG_{i:04}.jpg"))).unwrap();
    }
    (0..n).map(|i| format!("IMG_{i:04}.jpg")).collect()
}
