use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unaos::fs::MetadataExt;
use std::path::Path;

use crate::util;

pub fn create_named(
    path: &Path,
    open_options: &mut OpenOptions,
    permissions: Option<&std::fs::Permissions>,
) -> io::Result<File> {
    if permissions.map_or(false, |p| p.readonly()) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "changing permissions is not supported on this platform",
        ));
    }
    open_options.read(true).write(true).create_new(true);
    open_options.open(path)
}

/// A file that has lost its name lives as long as it is open.
pub fn create(dir: &Path) -> io::Result<File> {
    util::create_helper(
        dir,
        OsStr::new(".tmp"),
        OsStr::new(""),
        crate::NUM_RAND_CHARS,
        |path| {
            let f = create_named(&path, &mut OpenOptions::new(), None)?;
            let _ = fs::remove_file(&path);
            Ok(f)
        },
    )
}

pub fn reopen(file: &File, path: &Path) -> io::Result<File> {
    let new_file = OpenOptions::new().read(true).write(true).open(path)?;
    let old_meta = file.metadata()?;
    let new_meta = new_file.metadata()?;
    if old_meta.volume() != new_meta.volume() || old_meta.file_id() != new_meta.file_id() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "original tempfile has been replaced",
        ));
    }
    Ok(new_file)
}

pub fn persist(old_path: &Path, new_path: &Path, overwrite: bool) -> io::Result<()> {
    if overwrite {
        fs::rename(old_path, new_path)
    } else {
        // The kernel's rename replaces, and there are no hard links to do it with.
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "UnaOS has no rename that leaves an existing file alone",
        ))
    }
}

pub fn keep(_: &Path) -> io::Result<()> {
    Ok(())
}
