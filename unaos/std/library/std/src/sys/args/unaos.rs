//! UnaOS: the words this program was started with. Word 0 is the name it was started by.
use unaos_abi::{START_ARGS, start_info};

pub use super::common::Args;
use crate::ffi::OsString;
use crate::sys::pal::{arg, text};

pub fn args() -> Args {
    // SAFETY: on this target an OsStr is any bytes.
    let word = |w: &[u8]| unsafe { OsString::from_encoded_bytes_unchecked(w.to_vec()) };
    let words = match text(|b| start_info(START_ARGS, b)) {
        Ok(all) => all.split_inclusive(|&b| b == 0).map(|w| word(&w[..w.len() - 1])).collect(),
        // A kernel without the call, whose words are always all on the arguments page.
        Err(_) => (0..).map_while(arg).map(word).collect(),
    };
    Args::new(words)
}
