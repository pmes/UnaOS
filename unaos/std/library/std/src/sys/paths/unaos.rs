//! UnaOS: the list syntax is `:`-separated, as in the shell; the rest is `pal::path` and the
//! kernel's answers.
use unaos_abi::{START_PROGRAM, START_TEMP, start_info};

use crate::ffi::{OsStr, OsString};
use crate::path::{self, Path, PathBuf};
use crate::sys::pal;
use crate::{fmt, io, iter, slice};

const SEPARATOR: u8 = b':';

pub type SplitPaths<'a> = iter::Map<slice::Split<'a, u8, fn(&u8) -> bool>, fn(&[u8]) -> PathBuf>;
pub type SplitPathsRef<'a> = iter::Map<slice::Split<'a, u8, fn(&u8) -> bool>, fn(&[u8]) -> &Path>;

fn is_separator(b: &u8) -> bool {
    *b == SEPARATOR
}

fn as_path(b: &[u8]) -> &Path {
    // SAFETY: on this target an OsStr is any bytes.
    Path::new(unsafe { OsStr::from_encoded_bytes_unchecked(b) })
}

fn to_path(b: &[u8]) -> PathBuf {
    as_path(b).to_owned()
}

pub fn split_paths(unparsed: &OsStr) -> SplitPaths<'_> {
    unparsed
        .as_encoded_bytes()
        .split(is_separator as fn(&u8) -> bool)
        .map(to_path as fn(&[u8]) -> PathBuf)
}

pub fn split_paths_ref(unparsed: &OsStr) -> Option<SplitPathsRef<'_>> {
    Some(
        unparsed
            .as_encoded_bytes()
            .split(is_separator as fn(&u8) -> bool)
            .map(as_path as fn(&[u8]) -> &Path),
    )
}

#[derive(Debug)]
pub struct JoinPathsError;

pub fn join_paths<I, T>(paths: I) -> Result<OsString, JoinPathsError>
where
    I: Iterator<Item = T>,
    T: AsRef<OsStr>,
{
    let mut joined = OsString::new();
    for (i, path) in paths.enumerate() {
        let path = path.as_ref();
        if i > 0 {
            joined.push(":");
        }
        if path.as_encoded_bytes().contains(&SEPARATOR) {
            return Err(JoinPathsError);
        }
        joined.push(path);
    }
    Ok(joined)
}

impl fmt::Display for JoinPathsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "path segment contains separator `{}`", char::from(SEPARATOR))
    }
}

impl crate::error::Error for JoinPathsError {}

pub fn getcwd() -> io::Result<PathBuf> {
    pal::path::cwd().map(PathBuf::from)
}

pub fn chdir(p: &path::Path) -> io::Result<()> {
    pal::path::set_cwd(p)
}

pub fn home_dir() -> Option<PathBuf> {
    pal::home().ok().map(PathBuf::from)
}

pub fn current_exe() -> io::Result<PathBuf> {
    pal::text(|b| start_info(START_PROGRAM, b)).map(|p| to_path(&p))
}

/// The kernel has a folder for each user, and says which. Where it has none, or cannot say, it
/// is the text that this function cannot do without: making a file there is then an error.
pub fn temp_dir() -> PathBuf {
    crate::env::var_os("TMPDIR").map(PathBuf::from).unwrap_or_else(|| {
        pal::text(|b| start_info(START_TEMP, b))
            .map_or_else(|_| PathBuf::from("/var/tmp"), |p| to_path(&p))
    })
}
