// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! `crypto_core` — the cryptographic primitives UnaOS owns (CRYPTOCORE, LEDGER SR27).
//!
//! CHARTER: Holocron — shared-core. Holocron (CODEX §2, Secrets: keyring, SSH agent, wallet) owns keys
//! and their policy; this crate is the arithmetic both rings link (the kernel's credential store and
//! entropy pool, ring 3's TLS and Holocron itself). It holds no keys of its own and no bus surface.
//!
//! Peter (2026-10-04): "security executors so that when we need some cryptographic related need or
//! whathaveyou it is already there." Every primitive here is written from its specification, in
//! `no_std`, with no third-party crate under it, and is proven by the official known-answer vectors
//! (`tools/crypto-check`, its tests and its program).
//!
//! | module | primitive | specification |
//! |---|---|---|
//! | [`sha2`] | SHA-224/256/384/512 | FIPS 180-4 |
//! | [`sha1`] | SHA-1 (git object ids only — broken for collisions) | FIPS 180-4 |
//! | [`hmac`] | HMAC over any [`Digest`] | RFC 2104 / FIPS 198-1 |
//! | [`hkdf`] | HKDF extract/expand | RFC 5869 |
//! | [`tls12_prf`] | the TLS 1.2 PRF (P_SHA256 / P_SHA384) | RFC 5246 §5 |
//! | [`sha1`] | SHA-1 — OCSP CertID matching only, never a signature | FIPS 180-4 §6.1 |
//! | [`pbkdf2`] | PBKDF2-HMAC | RFC 8018 §5.2 |
//! | [`chacha20`], [`poly1305`], [`chacha20poly1305`] | ChaCha20, Poly1305, the AEAD | RFC 8439 |
//! | [`aes`], [`gcm`] | AES-128/192/256 (bitsliced; forward and inverse cipher), GCM/GMAC | FIPS 197, SP 800-38D |
//! | [`xts`] | XTS-AES-128/256 (ciphertext stealing; whole-block slices of a data unit) | IEEE Std 1619-2007, SP 800-38E |
//! | [`prf80211`] | the 802.11 PRF-n (HMAC-SHA-1, counter octet) — the RSN key hierarchy's PRF | IEEE Std 802.11-2020 §12.7.1.2 |
//! | [`ccm`] | AES-CCM (generic M and L; 802.11 CCMP is M=8, L=2) | RFC 3610, SP 800-38C |
//! | [`ctr`] | CTR mode with an n-bit counter (1..=128 bits) — GCM's GCTR, CCM's A_i, WebCrypto AES-CTR | SP 800-38A §6.5 / B.1 |
//! | [`keywrap`] | AES Key Wrap (default IV, unwrap integrity check) | RFC 3394 |
//! | [`cbc`] | CBC mode over AES (whole blocks, PKCS #7 unpad) — PDF's AESV2/AESV3 crypt filters | SP 800-38A §6.2 |
//! | [`md5`] | MD5 — LEGACY-ONLY (broken): PDF's standard security handler and FLAC's STREAMINFO checksum only | RFC 1321 |
//! | [`rc4`] | RC4 — LEGACY-ONLY (broken, not constant-time): PDF's standard security handler only | RFC 6229 (vectors) |
//! | [`x25519`] | X25519 | RFC 7748 |
//! | [`ed25519`] | Ed25519 | RFC 8032 |
//! | [`p256`] | P-256 ECDH + ECDSA | SP 800-186, FIPS 186-5, RFC 6979, SEC 1 |
//! | [`p384`] | P-384 ECDH + ECDSA | SP 800-186, FIPS 186-5, RFC 6979, SEC 1 |
//! | [`rsa`] | RSASSA-PSS + RSASSA-PKCS1-v1_5 VERIFY | RFC 8017 (PKCS #1 v2.2) |
//! | [`rsa_private`] | RSA key generation, CRT private operations, PKCS #1 v1.5 / PSS signing, OAEP | RFC 8017, FIPS 186-5 A.1.3 / B.3 |
//! | [`blake2b`], [`argon2`] | BLAKE2b, Argon2id/i/d | RFC 7693, RFC 9106 |
//! | [`sha3`] | SHA3-224/256/384/512, SHAKE128/256 | FIPS 202 |
//! | [`mlkem`] | ML-KEM-512/768/1024 (KeyGen, Encaps, Decaps; K-PKE, NTT) | FIPS 203 |
//! | [`drbg`] | ChaCha20 fast-key-erasure DRBG over a [`drbg::Entropy`] | this crate (documented) |
//! | [`ct`] | `ct_eq`, `ct_select`, [`ct::Zeroize`] | — |
//!
//! # Constant-time discipline
//!
//! Every public function says, in its doc comment, whether it runs in time independent of its SECRET
//! inputs and why. The rules used throughout: no branch and no memory index depends on a secret; a
//! secret-dependent choice is a mask (`ct::Choice`), a secret table lookup scans the whole table; the
//! only multiplications are on `u64`/`u128` operands, which are constant-time on x86_64 and AArch64
//! (the two UnaOS architectures — NOT on some 32-bit cores such as Cortex-M3, where `umull` exits early).
//! Lengths of messages, of keys and of associated data are public everywhere.
//!
//! Key-bearing types zeroize on drop ([`ct::Zeroize`]).
#![no_std]
#![deny(unsafe_code)]
#![warn(missing_docs)]

#[cfg(feature = "alloc")]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod ct;
pub mod sha2;
pub mod sha1;
pub mod hmac;
pub mod hkdf;
pub mod tls12_prf;
pub mod pbkdf2;
pub mod chacha20;
pub mod poly1305;
pub mod chacha20poly1305;
pub mod aes;
pub mod aes_hw; // DISKCIPHER: AES-NI / ARMv8 AES under `xts`, off until `enable`
pub mod gcm;
pub mod xts; // XTS (rmbp-ledger B689): IEEE 1619 XTS-AES over `aes::Aes` — the UnaFS volume cipher
pub mod prf80211; // WPA2CRYPTO (rmbp-ledger B882): the IEEE 802.11 PRF-n over HMAC-SHA-1
pub mod ccm; // WPA2CRYPTO (rmbp-ledger B882): AES-CCM, RFC 3610 / SP 800-38C (802.11 CCMP: M=8, L=2)
pub mod keywrap; // WPA2CRYPTO (rmbp-ledger B882): AES Key Wrap, RFC 3394
pub mod cbc; // PDFCRYPT (LEDGER SR315): AES-CBC, SP 800-38A §6.2 (PDF's AESV2 / AESV3, /UE, the R6 hash)
pub mod md5; // PDFCRYPT (LEDGER SR315): MD5, RFC 1321 — LEGACY-ONLY, PDF's standard security handler
pub mod rc4; // PDFCRYPT (LEDGER SR315): RC4 — LEGACY-ONLY, PDF's standard security handler
mod field25519;
pub mod x25519;
pub mod ed25519;
mod bigint;
pub mod p256;
mod bignum;
pub mod p384;
pub mod rsa;
pub mod rsa_private;
pub mod blake2b;
pub mod argon2;
pub mod drbg;
pub mod sha3;
pub mod mlkem;
pub mod ctr; // CRYPTOONE-2 (LEDGER SR342): CTR with an n-bit counter, SP 800-38A §6.5 — under gcm, ccm and WebCrypto AES-CTR

pub use sha1::Sha1;
pub use sha2::{Digest, Sha224, Sha256, Sha384, Sha512};

/// The one error type: what failed, never why in secret-dependent detail (an AEAD that fails to
/// authenticate says only `Error::Auth`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Authentication failed (AEAD tag, MAC, signature).
    Auth,
    /// A length is outside what the specification allows.
    Length,
    /// An encoding (point, scalar, signature, key) is malformed or non-canonical.
    Encoding,
    /// A parameter is outside what the specification allows (Argon2 costs, HKDF output length…).
    Param,
    /// The result would be a forbidden value (an all-zero X25519 secret, the point at infinity).
    Degenerate,
    /// The entropy source failed.
    Entropy,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Error::Auth => "authentication failed",
            Error::Length => "length out of range",
            Error::Encoding => "malformed encoding",
            Error::Param => "parameter out of range",
            Error::Degenerate => "degenerate result",
            Error::Entropy => "entropy source failed",
        })
    }
}
