//! UnaOS: the kernel's random generator, at most `GETRANDOM_MAX` bytes a call.
use unaos_abi::{GETRANDOM_MAX, get_random};

pub fn fill_bytes(mut bytes: &mut [u8]) {
    while !bytes.is_empty() {
        let n = bytes.len().min(GETRANDOM_MAX);
        let r = get_random(&mut bytes[..n]);
        assert!(r > 0 && r as usize <= n, "the kernel gave no random bytes: {r}");
        bytes = &mut bytes[r as usize..];
    }
}
