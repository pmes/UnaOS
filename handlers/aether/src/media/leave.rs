// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-MEDIA-CORS (LEDGER SR2022): the film of an element that says `crossorigin`, into the cache.
//!
//! CHARTER: Aether, the web platform's security model.

use super::{content_range, own_mark, FetchReport, FETCH_MAX};
use crate::api::asking::Asking;
use std::path::Path;

/// The pieces of one answer into the film's file as they come (LEDGER SR2106): none is kept, and the file ends where the part says it ends and at
/// the film cache's own limit. How many bytes came.
pub(super) fn pieces(mut next: impl FnMut() -> Result<Option<Vec<u8>>, String>, file: &mut std::fs::File, have: &mut u64, end: u64) -> Result<u64, String> {
    let from = *have;
    while let Some(piece) = next()? {
        *have += piece.len() as u64;
        if *have > end {
            return Err("a part longer than it says".into());
        }
        if *have > FETCH_MAX {
            return Err(format!("larger than the {} MiB cache limit", FETCH_MAX >> 20));
        }
        std::io::Write::write_all(file, &piece).map_err(|e| e.to_string())?;
    }
    Ok(*have - from)
}

/// [`super::fetch_to_cache`] with CORS: every part is asked for with CORS, and
/// one part without leave ends it, as in Chromium 158 (w13.txt). What is in the cache then is the page's to read.
pub(super) fn fetch(src: &str, dest: &Path, chunk: u64, asking: Asking) -> Result<FetchReport, String> {
    std::fs::create_dir_all(dest.parent().unwrap_or(dest)).map_err(|e| e.to_string())?;
    let part = gneiss_pal::fs::part(dest);
    let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let (mut rep, mut have) = (FetchReport::default(), 0u64);
    loop {
        let mut got = asking.get(src, Some(&format!("bytes={have}-{}", have + chunk - 1)))?;
        rep.requests += 1;
        let (end, total) = match got.status {
            206 => {
                rep.ranged = true;
                let range = got.headers.iter().find(|h| h.0 == "content-range").and_then(|h| content_range(&h.1));
                let (from, to, total) = range.ok_or("a part that does not say which")?;
                if from != have {
                    return Err(format!("asked for byte {have}, got a part from {from}"));
                }
                (to.saturating_add(1), total)
            }
            200 if have == 0 => (u64::MAX, Some(0)), // the whole of it, whatever it comes to
            n => return Err(format!("HTTP {n}")),
        };
        let n = pieces(|| got.next(), &mut file, &mut have, end)?;
        if n == 0 || total.map_or(n < chunk, |t| have >= t) {
            break;
        }
    }
    rep.bytes = have;
    drop(file);
    std::fs::write(own_mark(dest), "").map_err(|e| e.to_string())?;
    gneiss_pal::fs::land(dest).map_err(|e| e.to_string())?;
    Ok(rep)
}
