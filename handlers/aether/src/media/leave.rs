// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-MEDIA-CORS (LEDGER SR2022): the film of an element that says `crossorigin`, into the cache.
//!
//! CHARTER: Aether, the web platform's security model.

use super::{content_range, own_mark, FetchReport, FETCH_MAX};
use crate::api::asking::Asking;
use std::path::Path;

/// [`super::fetch_to_cache`] with CORS: every part is asked for with CORS, and
/// one part without leave ends it, as in Chromium 158 (w13.txt). What is in the cache then is the page's to read.
pub(super) fn fetch(src: &str, dest: &Path, chunk: u64, asking: Asking) -> Result<FetchReport, String> {
    use std::io::Write;
    std::fs::create_dir_all(dest.parent().unwrap_or(dest)).map_err(|e| e.to_string())?;
    let part = gneiss_pal::fs::part(dest);
    let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let (mut rep, mut have) = (FetchReport::default(), 0u64);
    loop {
        let got = asking.get(src, Some(&format!("bytes={have}-{}", have + chunk - 1)))?;
        rep.requests += 1;
        let total = match got.status {
            206 => {
                rep.ranged = true;
                let range = got.headers.iter().find(|h| h.0 == "content-range").and_then(|h| content_range(&h.1));
                let (from, _, total) = range.ok_or("a part that does not say which")?;
                if from != have {
                    return Err(format!("asked for byte {have}, got a part from {from}"));
                }
                total
            }
            200 if have == 0 => Some(got.body.len() as u64),
            n => return Err(format!("HTTP {n}")),
        };
        file.write_all(&got.body).map_err(|e| e.to_string())?;
        have += got.body.len() as u64;
        if have > FETCH_MAX {
            return Err(format!("larger than the {} MiB cache limit", FETCH_MAX >> 20));
        }
        if got.body.is_empty() || total.map_or((got.body.len() as u64) < chunk, |t| have >= t) {
            break;
        }
    }
    rep.bytes = have;
    drop(file);
    std::fs::write(own_mark(dest), "").map_err(|e| e.to_string())?;
    gneiss_pal::fs::land(dest).map_err(|e| e.to_string())?;
    Ok(rep)
}
