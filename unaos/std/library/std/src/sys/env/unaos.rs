//! UnaOS: a program is started with its environment, which from then on is its own.
use unaos_abi::{START_ENV, start_info};

pub use super::common::Env;
use crate::collections::BTreeMap;
use crate::ffi::{OsStr, OsString};
use crate::io;
use crate::sync::{Mutex, MutexGuard, OnceLock};
use crate::sys::pal;

type Vars = BTreeMap<OsString, OsString>;

fn vars() -> MutexGuard<'static, Vars> {
    static VARS: OnceLock<Mutex<Vars>> = OnceLock::new();
    VARS.get_or_init(|| Mutex::new(at_start())).lock().unwrap()
}

/// What the program was started with: nothing, on a kernel that cannot pass it.
fn at_start() -> Vars {
    // SAFETY: on this target an OsStr is any bytes.
    let os = |b: &[u8]| unsafe { OsStr::from_encoded_bytes_unchecked(b) }.to_owned();
    let all = pal::text(|b| start_info(START_ENV, b)).unwrap_or_default();
    all.split(|&b| b == 0)
        .filter_map(|v| {
            // A name may begin with a `=`, as on Unix.
            let at = 1 + v.get(1..)?.iter().position(|&b| b == b'=')?;
            Some((os(&v[..at]), os(&v[at + 1..])))
        })
        .collect()
}

pub fn env() -> Env {
    Env::new(vars().iter().map(|(k, v)| (k.clone(), v.clone())).collect())
}

pub fn getenv(k: &OsStr) -> Option<OsString> {
    vars().get(k).cloned()
}

pub unsafe fn setenv(k: &OsStr, v: &OsStr) -> io::Result<()> {
    let bad =
        |s: &OsStr, eq: bool| s.as_encoded_bytes().iter().any(|&b| b == 0 || (eq && b == b'='));
    if k.is_empty() || bad(k, true) || bad(v, false) {
        return Err(io::const_error!(io::ErrorKind::InvalidInput, "bad environment name or value"));
    }
    vars().insert(k.to_owned(), v.to_owned());
    Ok(())
}

pub unsafe fn unsetenv(k: &OsStr) -> io::Result<()> {
    vars().remove(k);
    Ok(())
}
