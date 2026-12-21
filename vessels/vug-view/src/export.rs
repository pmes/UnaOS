// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! EXPORT (LEDGER SR1523): the host face's half of a part leaving the program. `export <path>` on the `:` line: the path
//! by THE typed-path rule (journal.rs `beside`: relative beside the opened document), the format, the body and the
//! bytes from the face core (`vugface_core::export`, the same functions the UnaOS face calls), the bytes written by
//! gneiss_pal's ONE host file writer (`fs::save_bytes`: `<path>.part`, then renamed over the path; on any failure the
//! part is removed and the path untouched). No space check runs first: the bytes are made in memory before any is written
//! and the write is all or nothing (the seat's ruling (b); the one free-space reader is owed in gneiss_pal,
//! HOST-ROOM-ONE-READER). An existing file is refused once by name ("export again overwrites"); the arming is for that
//! exact path only and any other `:` command or another path clears it. The outcome is the save's corner line.

use crate::Viewer;
use std::path::PathBuf;

impl Viewer {
    /// `export <typed>`: the written path, or the refusal by name (nothing written).
    pub fn export_command(&mut self, typed: &str) -> Result<PathBuf, String> {
        let typed = typed.trim();
        let armed = self.export_armed.take();
        let format = vugface_core::export::format_of(typed).map_err(|e| e.to_string())?;
        let path = crate::journal::beside(self, typed);
        let tol = self.view.design.journal.doc.tol;
        let brep = vugface_core::export::chosen(self.view.design.body.as_ref(), self.view.picked).map_err(|e| e.to_string())?;
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("part").to_string();
        let out = vugface_core::export::export(brep, format, &name, &stamp(std::time::SystemTime::now()), tol).map_err(|e| e.to_string())?;
        if path.exists() && armed.as_deref() != Some(path.as_path()) {
            self.export_armed = Some(path.clone());
            return Err(format!("{} exists: export again overwrites", path.display()));
        }
        gneiss_pal::fs::save_bytes(&path, &out.bytes).map_err(|e| format!("export {}: {e}; nothing written", path.display()))?;
        let file = path.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
        self.view.design.journal.disk = Some(Ok(format!("exported {file}: {}", out.words)));
        Ok(path)
    }
}

/// `t` as ISO 8601 in UTC, to the second (STEP's FILE_NAME time stamp; the civil date by Hinnant's days-from-civil
/// inverse).
pub fn stamp(t: std::time::SystemTime) -> String {
    let s = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (days, rem) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}
