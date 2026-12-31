use crate::FileTime;
use std::fs;
use std::io;
use std::path::Path;
use std::time::SystemTime;

/// Nothing on UnaOS is a link, so this is the file itself.
pub fn set_symlink_file_times(p: &Path, atime: FileTime, mtime: FileTime) -> io::Result<()> {
    crate::set_file_times(p, atime, mtime)
}

/// A volume that does not keep a time has nothing to say about it: 1970, as elsewhere.
fn or_zero(time: io::Result<SystemTime>) -> FileTime {
    time.map_or(FileTime::zero(), FileTime::from_system_time)
}

pub fn from_last_modification_time(meta: &fs::Metadata) -> FileTime {
    or_zero(meta.modified())
}

pub fn from_last_access_time(meta: &fs::Metadata) -> FileTime {
    or_zero(meta.accessed())
}

pub fn from_creation_time(meta: &fs::Metadata) -> Option<FileTime> {
    meta.created().ok().map(FileTime::from_system_time)
}

pub fn open(path: &Path) -> io::Result<fs::File> {
    fs::File::open(path)
}
