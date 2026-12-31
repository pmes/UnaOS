// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER (SAVEDIALOG, LEDGER SR364): the ONE host file writer: the bytes go to `<to>.part`, then the part is renamed
//! over `to`, so a half-written file never carries the real name. Every save lands through it: Aether's downloads and
//! its Save / Save As (`chrome::host`), and Facet's `export`. Ungated (std::fs only), so Facet's
//! `default-features = false` links it without the network face. Naming policy (a unique `(n)` name in a folder) is
//! the caller's: this module writes where it is told. WRITEONE (SR386): Aether's bookmarks (`save_bytes`), its media cache
//! (streamed and resumed: `part` + `land`) and the HTTP cache's disk tier (`api::http`) write through it too. Two writers
//! stay their own by design: Principia's prefs (`<domain>.new` is the kernel's swap name, read back and parsed before the
//! rename) and Holocron's store (a hidden `.<name>.tmp` no secret's name can be, `0600` `create_new`, file and folder
//! fsync). SAFESAVE: every save of a person's file on the host lands here. The part is forced to the disk before the rename
//! and the folder after it, so a power cut leaves the whole old file or the whole new one.

use std::io;
use std::path::{Path, PathBuf};

/// The sibling a landing file is written to first: `<to>.part`.
pub fn part(to: &Path) -> PathBuf {
    let mut name = to.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".part");
    to.with_file_name(name)
}

/// The complete [`part`] takes its real name (a file already at `to` is replaced), forced to the disk before and after.
pub fn land(to: &Path) -> io::Result<()> {
    let p = part(to);
    std::fs::File::open(&p)?.sync_all()?;
    std::fs::rename(&p, to)?;
    #[cfg(unix)]
    {
        let dir = to.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        // The new file has the name by now: a folder that cannot be forced is no failed save.
        let _ = std::fs::File::open(dir).and_then(|d| d.sync_all());
    }
    Ok(())
}

/// Write `bytes` to `to` through [`part`] and [`land`]; on any failure the part is removed and `to` is untouched. A link is
/// followed, and the file keeps the permissions it had.
pub fn save_bytes(to: &Path, bytes: &[u8]) -> io::Result<()> {
    let real = std::fs::canonicalize(to).unwrap_or_else(|_| to.to_path_buf());
    let (to, p) = (real.as_path(), part(&real));
    let was = std::fs::metadata(to).ok();
    if was.as_ref().is_some_and(|m| !m.is_file() && !m.is_dir()) {
        return std::fs::write(to, bytes); // a device or a pipe has no contents to lose
    }
    let kept = was.map(|m| m.permissions());
    let write = || {
        std::fs::write(&p, bytes)?;
        kept.map_or(Ok(()), |k| std::fs::set_permissions(&p, k))
    };
    write().and_then(|()| land(to)).map_err(|e| {
        let _ = std::fs::remove_file(&p);
        e
    })
}

#[cfg(test)]
mod tests {
    use super::{part, save_bytes};

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("gneiss-fs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// SAVEDIALOG (SR364): the writer writes, replaces, and leaves no `.part` behind.
    #[test]
    fn savedialog_fs_write_replace() {
        let dir = scratch("write");
        let to = dir.join("form.pdf");
        assert_eq!(part(&to), dir.join("form.pdf.part"));
        save_bytes(&to, b"one").unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"one");
        save_bytes(&to, b"two").unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"two", "an existing file is replaced");
        assert!(!part(&to).exists(), "no .part left behind");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// SAFESAVE: an existing file keeps its permissions, and a link stays a link.
    #[cfg(unix)]
    #[test]
    fn savedialog_fs_keeps_mode_and_link() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("mode");
        let (to, link) = (dir.join("run.sh"), dir.join("link.sh"));
        std::fs::write(&to, b"one").unwrap();
        std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o750)).unwrap();
        std::os::unix::fs::symlink(&to, &link).unwrap();
        save_bytes(&link, b"two").unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"two");
        assert_eq!(std::fs::metadata(&to).unwrap().permissions().mode() & 0o777, 0o750);
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// SAVEDIALOG (SR364): a write into a folder that does not exist fails and leaves nothing.
    #[test]
    fn savedialog_fs_missing_folder() {
        let dir = scratch("missing");
        let to = dir.join("no-such-folder").join("x.png");
        assert!(save_bytes(&to, b"x").is_err());
        assert!(!to.exists() && !part(&to).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
