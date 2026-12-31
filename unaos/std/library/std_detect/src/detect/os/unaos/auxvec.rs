//! What Linux has in its auxiliary vector and UnaOS answers when asked.

use unaos_abi::{QUERY_HWCAP, QUERY_HWCAP2, query_num};

/// The hardware capabilities, with a bit only for what the kernel lets programs use.
pub(crate) struct AuxVec {
    pub hwcap: usize,
    pub hwcap2: usize,
}

/// An error on a kernel that does not say: then no feature is known beyond the target's own.
pub(crate) fn auxv() -> Result<AuxVec, ()> {
    Ok(AuxVec { hwcap: word(QUERY_HWCAP)?, hwcap2: word(QUERY_HWCAP2)? })
}

fn word(what: u64) -> Result<usize, ()> {
    match query_num(what) {
        // The words use their highest bits too, so not every negative number is an error.
        -4095..0 => Err(()),
        word => Ok(word as usize),
    }
}
