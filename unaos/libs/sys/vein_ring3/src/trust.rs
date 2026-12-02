// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The trust store (VEINTLS, SR36): `/system/trust/roots.pem`, the Mozilla CA bundle `tools/trust-bundle`
//! fetches and the builder stages onto the boot volume and the data volume (sha256 pinned in
//! `system/trust/roots.pem.sha256`). Read once, whole, through `files::read_whole` and parsed by
//! `tls_core::x509::TrustStore::from_pem`; the PEM text is freed after parsing.
//!
//! The path is 23 bytes, inside SYS_OPEN's 40-byte name bound (`MAX_NAME` on both arches, DIRNS SO20);
//! the kernel walks it on the mounted FAT volume as `SYSTEM/TRUST/ROOTS.PEM` (every component is 8.3).

use alloc::vec::Vec;
use tls_core::x509::{LoadReport, TrustStore};

/// Where the builder puts the bundle.
pub const ROOTS_PATH: &str = "/system/trust/roots.pem";
/// SYS_OPEN's name bound — the kernel's `MAX_NAME` (x86_64 and aarch64 `syscall.rs`, DIRNS SO20).
pub const SYS_OPEN_NAME_MAX: usize = 40;
const _: () = assert!(ROOTS_PATH.len() <= SYS_OPEN_NAME_MAX);
/// A bundle larger than this is not the Mozilla bundle (today 240 KB): refused rather than read.
pub const ROOTS_MAX: usize = 1024 * 1024;

/// Why there is no trust store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustFail {
    /// SYS_OPEN refused (`-ENOENT`: the builder staged none — run `tools/trust-bundle`, rebuild).
    Open(i64),
    Read(i64),
    TooLarge,
    /// The file parsed to zero usable anchors.
    Empty,
}

impl TrustFail {
    pub fn why(&self) -> &'static str {
        match self {
            TrustFail::Open(_) => "no trust store at /system/trust/roots.pem (run tools/trust-bundle, rebuild the image)",
            TrustFail::Read(_) => "the trust store could not be read",
            TrustFail::TooLarge => "the trust store is over 1 MiB: not the Mozilla bundle",
            TrustFail::Empty => "the trust store holds no certificate",
        }
    }

    /// AETHERNET2 (LEDGER SR187): the reader's errno for a caller's wire (`code=`): `Open`/`Read` carry the verb's
    /// answer (`-2` from SYS_PATH_READ = the builder staged no bundle on the volume), the others 0.
    pub fn errno(&self) -> i64 {
        match self {
            TrustFail::Open(e) | TrustFail::Read(e) => *e,
            TrustFail::TooLarge | TrustFail::Empty => 0,
        }
    }
}

/// CTCORE (SR60): Google's CT log list as `tools/trust-bundle` stages it (8.3: SYSTEM/TRUST/CTLOGS.JSN).
pub const CT_LOGS_PATH: &str = "/system/trust/ctlogs.jsn";
const _: () = assert!(CT_LOGS_PATH.len() <= SYS_OPEN_NAME_MAX);
/// Today's list is 50 KB.
pub const CT_LOGS_MAX: usize = 512 * 1024;

/// CTCORE (SR60): Mozilla's CCADB intermediates, an UNTRUSTED pool (8.3: SYSTEM/TRUST/INTERS.PEM).
pub const INTERS_PATH: &str = "/system/trust/inters.pem";
const _: () = assert!(INTERS_PATH.len() <= SYS_OPEN_NAME_MAX);
/// The CCADB set is a few MB; a bigger file is refused (the pool is optional).
pub const INTERS_MAX: usize = 8 * 1024 * 1024;

/// Load and parse the bundle at [`ROOTS_PATH`], plus the intermediate pool at [`INTERS_PATH`] when staged.
///
/// BUSYAPPS (LEDGER SR10236): every trust file is read WHOLE through the one ring-3 reader ([`crate::files::read_whole`]) or
/// not at all — a partial bundle is never parsed (before, a short read was taken as the end of roots.pem and a cut bundle
/// loaded fewer anchors with no word). What the program does on each refusal:
/// * roots.pem refused: no trust store ([`TrustFail`]: `-ENOENT` `Open`, over [`ROOTS_MAX`] `TooLarge`, else `Read(code)`);
///   every https server is then refused with that reason (`Verify::NoTrustStore`).
/// * inters.pem absent (`-ENOENT`): no pool, as staged. Any OTHER refusal: no pool AND the wire line
///   `:: VEIN: trust inters=unread code=<e> -> no intermediate pool ::`. Verification stays closed: a missing
///   intermediate can only make a chain fail, never pass.
/// The setup is read once per program (`TlsSetup::load`): a refusal holds until the program is started again.
pub fn load() -> Result<(TrustStore, LoadReport), TrustFail> {
    let (mut store, rep) = parse(&read_file(ROOTS_PATH, ROOTS_MAX)?)?;
    match crate::files::read_whole(INTERS_PATH.as_bytes(), INTERS_MAX) {
        Ok(text) => {
            if let Ok(t) = core::str::from_utf8(&text) {
                store.add_intermediates_pem(t);
            }
        }
        Err(e) if e == una_abi::ENOENT => {}
        Err(e) => unread(b"inters", e, b"no intermediate pool"),
    }
    Ok((store, rep))
}

/// The CT log list at [`CT_LOGS_PATH`] (report mode): `None` when absent or unparseable — the handshake then reports
/// `ct=off`, it does not fail. A refusal other than `-ENOENT` is also `ct=off`, said once on the wire
/// (`:: VEIN: trust ctlogs=unread code=<e> -> ct=off ::`, BUSYAPPS SR10236).
pub fn load_ct(p: &dyn tls_core::CryptoProvider) -> Option<tls_core::ct::CtConfig> {
    let text = match crate::files::read_whole(CT_LOGS_PATH.as_bytes(), CT_LOGS_MAX) {
        Ok(t) => t,
        Err(e) => {
            if e != una_abi::ENOENT {
                unread(b"ctlogs", e, b"ct=off");
            }
            return None;
        }
    };
    let list = tls_core::ct::LogList::parse_v3(p, &text, tls_core::ct::LIST_GOOGLE).ok()?;
    Some(tls_core::ct::CtConfig { list, mode: tls_core::ct::CtMode::Report })
}

/// `:: VEIN: trust <what>=unread code=<e> -> <then> ::` on the wire.
fn unread(what: &[u8], e: i64, then: &[u8]) {
    let mut b = [0u8; 96];
    let mut n = 0;
    for part in [b":: VEIN: trust " as &[u8], what, b"=unread code=-"] {
        b[n..n + part.len()].copy_from_slice(part);
        n += part.len();
    }
    n += dec(e.unsigned_abs(), &mut b[n..]);
    for part in [b" -> " as &[u8], then, b" ::\n"] {
        b[n..n + part.len()].copy_from_slice(part);
        n += part.len();
    }
    crate::sys::write(&b[..n]);
}

/// `v` in decimal into `out`; the length.
fn dec(mut v: u64, out: &mut [u8]) -> usize {
    let mut t = [0u8; 20];
    let mut k = 0;
    loop {
        t[k] = b'0' + (v % 10) as u8;
        k += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    for i in 0..k {
        out[i] = t[k - 1 - i];
    }
    k
}

/// A trust file whole through [`crate::files::read_whole`] (SYS_PATH_READ, the handle verbs only on `-ENOSYS`; busy
/// asked again within `files::BUSY_BUDGET_MS`): its refusal named as a [`TrustFail`].
fn read_file(path: &str, max: usize) -> Result<Vec<u8>, TrustFail> {
    crate::files::read_whole(path.as_bytes(), max).map_err(fail_of)
}

/// The refusal's [`TrustFail`]: absent is `Open`, over the cap `TooLarge`, anything else `Read`.
fn fail_of(e: i64) -> TrustFail {
    if e == una_abi::ENOENT {
        TrustFail::Open(e)
    } else if e == una_abi::E2BIG {
        TrustFail::TooLarge
    } else {
        TrustFail::Read(e)
    }
}

/// Parse a PEM bundle (split out so the host test runs the same rule on the real bundle).
pub fn parse(text: &[u8]) -> Result<(TrustStore, LoadReport), TrustFail> {
    let s = core::str::from_utf8(text).map_err(|_| TrustFail::Empty)?;
    let (store, rep) = TrustStore::from_pem(s);
    if store.anchors.is_empty() {
        return Err(TrustFail::Empty);
    }
    Ok((store, rep))
}

#[cfg(test)]
mod tests {
    //! The trust reader's chunk loop moved to the one ring-3 reader (BUSYAPPS SR10236; its tests are files.rs's: whole
    //! multi-chunk file, refusal mid-file, oversize). Here: the refusal -> `TrustFail` naming, and a junk bundle.
    use super::*;

    #[test]
    fn refusals_are_named() {
        assert_eq!(fail_of(una_abi::ENOENT), TrustFail::Open(una_abi::ENOENT));
        assert_eq!(fail_of(una_abi::E2BIG), TrustFail::TooLarge);
        assert_eq!(fail_of(una_abi::EIO), TrustFail::Read(una_abi::EIO));
        assert_eq!(fail_of(una_abi::EAGAIN), TrustFail::Read(una_abi::EAGAIN));
        assert_eq!(TrustFail::Open(una_abi::ENOENT).errno(), una_abi::ENOENT);
        assert_eq!(TrustFail::TooLarge.errno(), 0);
        let mut b = [0u8; 20];
        let n = dec(1234567, &mut b);
        assert_eq!(&b[..n], b"1234567");
        assert_eq!(dec(0, &mut b), 1);
    }

    #[test]
    fn junk_is_not_a_store() {
        assert_eq!(parse(b"not a pem bundle").err(), Some(TrustFail::Empty));
    }
}
