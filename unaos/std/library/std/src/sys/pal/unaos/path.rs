//! UnaOS paths. The kernel takes only whole paths: absolute, UTF-8, at most 255 bytes, with no
//! empty, `.` or `..` part. The current folder is therefore this program's own state, as is the
//! reading of `..`: UnaOS has no symbolic links, so dropping the part before a `..` names the same
//! place.

use unaos_abi::PATH_IO_PATH_MAX;

use super::{home, os_err};
use crate::io;
use crate::path::Path;
use crate::sync::Mutex;

static CWD: Mutex<Option<String>> = Mutex::new(None);

/// The current folder: the user's home until `chdir`.
pub fn cwd() -> io::Result<String> {
    match &*CWD.lock().unwrap() {
        Some(p) => Ok(p.clone()),
        None => home(),
    }
}

/// Whether a child, which starts in the home folder, starts where this program is. Without a login
/// neither has a folder.
pub fn at_home() -> io::Result<bool> {
    match &*CWD.lock().unwrap() {
        Some(p) => Ok(*p == home()?),
        None => Ok(true),
    }
}

pub fn set_cwd(p: String) {
    *CWD.lock().unwrap() = Some(p);
}

/// A path the kernel takes.
pub struct Abs {
    pub path: String,
    /// The caller wrote a trailing `/`, `/.` or `/..`, so it names a folder or nothing.
    pub folder: bool,
}

pub fn absolute(p: &Path) -> io::Result<Abs> {
    let Ok(s) = crate::str::from_utf8(p.as_os_str().as_encoded_bytes()) else {
        return Err(io::const_error!(io::ErrorKind::InvalidFilename, "UnaOS file names are UTF-8"));
    };
    if s.is_empty() {
        return Err(os_err(unaos_abi::ENOENT));
    }
    if s.contains('\0') {
        return Err(io::const_error!(
            io::ErrorKind::InvalidInput,
            "file name contained an unexpected NUL byte",
        ));
    }
    // The kernel lists a folder as one name a line: it would show this name as two.
    if s.contains('\n') {
        return Err(io::const_error!(
            io::ErrorKind::InvalidFilename,
            "UnaOS file names cannot contain a line break",
        ));
    }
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
    if path.len() > PATH_IO_PATH_MAX {
        return Err(io::const_error!(
            io::ErrorKind::InvalidFilename,
            "the path is longer than UnaOS takes (255 bytes)",
        ));
    }
    Ok(Abs { path, folder: matches!(s.rsplit('/').next(), Some("" | "." | "..")) })
}
