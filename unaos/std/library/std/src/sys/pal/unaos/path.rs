//! UnaOS paths. `File`s, folders and programs are named to the kernel by whole paths: absolute,
//! UTF-8, with no empty, `.` or `..` part. UnaOS has no symbolic links, so dropping the part before
//! a `..` names the same place.
use unaos_abi::{self as abi, ENOENT, ENOSYS};

use super::{NO_USER, cvt, home, os_err, text};
use crate::io;
use crate::path::Path;

pub fn cwd() -> io::Result<String> {
    match text(|b| match abi::cwd(b) {
        // A kernel that keeps none starts every program in the user's home.
        ENOSYS => 0,
        r => r,
    }) {
        Ok(p) if p.is_empty() => home(),
        Ok(p) => String::from_utf8(p)
            .map_err(|_| io::const_error!(io::ErrorKind::InvalidData, "the folder is not UTF-8")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(NO_USER),
        Err(e) => Err(e),
    }
}

pub fn set_cwd(p: &Path) -> io::Result<()> {
    cvt(abi::set_cwd(&absolute(p)?.path)).map(drop)
}

/// A path the kernel takes.
pub struct Abs {
    pub path: String,
    /// The caller wrote a trailing `/`, `/.` or `/..`, so it names a folder or nothing.
    pub folder: bool,
}

pub fn absolute(p: &Path) -> io::Result<Abs> {
    let s = checked(p)?;
    let base = if s.starts_with('/') { String::new() } else { cwd()? };
    let mut parts: Vec<&str> = Vec::new();
    for c in base.split('/').chain(s.split('/')) {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            c => parts.push(c),
        }
    }
    let mut path = String::with_capacity(base.len() + s.len() + 1);
    for c in &parts {
        path.push('/');
        path.push_str(c);
    }
    if path.is_empty() {
        path.push('/');
    }
    Ok(Abs { path, folder: names_folder(s) })
}

/// A path from a folder's handle, as the kernel takes it: `path` is empty for the folder itself.
pub fn relative(p: &Path) -> io::Result<Abs> {
    let s = checked(p)?;
    let mut parts: Vec<&str> = Vec::new();
    for c in s.split('/') {
        match c {
            "" | "." => {}
            ".." if parts.pop().is_none() => {
                return Err(io::const_error!(
                    io::ErrorKind::InvalidInput,
                    "the path leads out of the folder",
                ));
            }
            ".." => {}
            c => parts.push(c),
        }
    }
    Ok(Abs { path: parts.join("/"), folder: names_folder(s) })
}

fn checked(p: &Path) -> io::Result<&str> {
    let Ok(s) = crate::str::from_utf8(p.as_os_str().as_encoded_bytes()) else {
        return Err(io::const_error!(io::ErrorKind::InvalidFilename, "UnaOS file names are UTF-8"));
    };
    if s.is_empty() {
        return Err(os_err(ENOENT));
    }
    if s.contains('\0') {
        return Err(io::const_error!(
            io::ErrorKind::InvalidInput,
            "file name contained an unexpected NUL byte",
        ));
    }
    Ok(s)
}

fn names_folder(s: &str) -> bool {
    matches!(s.rsplit('/').next(), Some("" | "." | ".."))
}
