// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Lesser General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Lesser General Public License for more details.
//
// You should have received a copy of the GNU Lesser General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! VOLKEY (rmbp-ledger B684) M1 — the volume KEY SLOT: encryption with the key the user holds (BP-bar-15).
//!
//! CHARTER: Matrix (the filesystem) — shared-core. The slot is part of the UnaFS on-disk format, so the ONE
//! implementation lives in this crate and the kernel, `tools/unafs` and the installer call it (BP-storage-7);
//! the arithmetic is `crypto_core`'s (Holocron's shared-core), nothing here is a second primitive.
//!
//! # What is on the disk (unafs-records.md §R2a)
//!
//! Block 0, SECTOR 1 (bytes 512..764 of the volume): a hand-packed, magic-discriminated record. Sector 0
//! (the 37-byte superblock, §R2) is never changed by a new password — the slot write rewrites block 0 with sector 0
//! byte-identical, so a torn write cannot reach the superblock.
//!
//! Slot version 2 (DISKCIPHER) holds two random keys, never in the clear:
//!
//! * the VOLUME KEY (32 bytes), drawn when the volume is made and never changed: every block but block 0 is
//!   XTS-AES-256 (IEEE 1619, `crypto_core::xts`) under two keys HKDF-SHA256 expands from it, the tweak the block number
//!   ([`crate::storage::VolumeCipher`], §R2b). It is wrapped by the slot key.
//! * the SLOT KEY (32 bytes), drawn when a password is first set, wrapped twice:
//!   * by the LOGIN SECRET: Argon2id v1.3 (RFC 9106; `crypto_core::argon2`, the exact call `SYS_KDF`'s body makes) over the
//!     password, a 16-byte random salt and the costs recorded in the slot (bounded to `SYS_KDF`'s own range, so a hostile
//!     slot cannot ask for 4 GiB);
//!   * by the RECOVERY KEY: 24 words from [`WORDS`] (256 words, 8 bits each) = 22 random bytes + a 2-byte checksum;
//!     HKDF-SHA256(salt = 16 random bytes, ikm = the 22 bytes, info = `UnaFS volkey recovery v1`). 176 bits need no
//!     stretching. The words are shown ONCE by whoever made the slot and are never written: [`RecoveryWords`] wipes itself.
//!
//! The layer between is what lets an installed disk have a volume key of its own and still open with the same password and the
//! same words ([`KeySlot::for_new_volume`]), and a new password cost one sector ([`KeySlot::rewrap_password`]).
//!
//! Each wrap is ChaCha20-Poly1305 (RFC 8439) with a random 96-bit nonce and AAD = a role label ‖ the slot header, so a flipped
//! parameter, a swapped salt or a wrap moved between roles is refused by the tag before any key is released. A wrong password
//! and a wrong recovery key read ONE answer: [`KeySlotError::KeyRefused`].
//!
//! # Enciphered, not yet locked
//!
//! A volume is enciphered from its first write, before anyone has a password. Until then the slot is OPEN
//! ([`KeySlot::is_open`], `kdf = 0`): the slot key is a constant everybody can read below, so ANYONE WITH THE MEDIUM CAN READ
//! THE VOLUME, and a copy of block 0 taken then opens the volume for ever. [`KeySlot::lock`] draws a real slot key for the
//! first password; no block is written again. From then on a zeroed slot, like a wrong password, leaves the volume closed.
//!
//! # Volumes of before (slot version 1)
//!
//! `cipher = 0` ([`CIPHER_NONE`]): LOCKED, NOT ENCIPHERED. The data blocks are plain; the slot makes this crate ask for the
//! password, a raw read of the medium does not. `cipher = 1`: enciphered, the password wrapping the volume key itself. Both
//! still open; nothing makes one any more. No slot at all: a plain volume, which also still opens.

use alloc::vec::Vec;
use crypto_core::ct::Zeroize;

/// Where the slot sits in block 0 (sector 1).
pub const SLOT_OFFSET: usize = 512;
/// The slot's magic.
pub const SLOT_MAGIC: [u8; 8] = *b"UNAFSKS1";
/// The slot's encoded length.
pub const SLOT_LEN: usize = 252;
/// The length of a version 1 slot.
const SLOT_LEN_V1: usize = 184;
/// The slot format this build writes; it reads version 1 too.
pub const SLOT_VERSION: u32 = 2;
/// A version 1 slot over plain blocks: locked, not enciphered. Read, never made.
pub const CIPHER_NONE: u32 = 0;
/// XTS (B689, VOLKEY M2): every block but block 0 AES-256-XTS from the data key (§R2b).
pub const CIPHER_AES256_XTS: u32 = 1;
/// RESERVED, refused by this build ([`KeySlotError::Unsupported`]): a cipher for processors without AES instructions that
/// enciphers a whole unit at once. Its units are fixed now, for a volume cannot change them later: 512 bytes in block 1, whose
/// single sector the commit writes, and 4 KiB in every other block (§R2a).
pub const CIPHER_WHOLE_UNIT: u32 = 2;
/// XTS (B689): the superblock version a `cipher = 1` volume carries on the disk (§R2 `version`, bytes 5..9 of
/// block 0). The layout under the cipher is v7's; 8 is the INCOMPAT stamp (BP-storage-6) that makes every
/// reader built before XTS — which mounts 3..=7 and has never heard of sector 1 — refuse the volume rather than
/// take ciphertext for maps. `UnaFS::mount_with` accepts it only beside a `cipher = 1` slot and reads the v7
/// layout through the cipher.
pub const VERSION_CIPHERED: u32 = 8;
/// The password KDF a slot names: Argon2id v1.3.
pub const KDF_ARGON2ID: u32 = 2;
/// No password yet: the slot key is [`OPEN_SLOT_KEY`].
pub const KDF_OPEN: u32 = 0;
/// The slot key of a volume without a password. Not a secret: anyone can open such a volume.
const OPEN_SLOT_KEY: [u8; KEY_LEN] = *b"UnaFS: no password on this disk.";
/// The data key's length.
pub const KEY_LEN: usize = 32;
/// Words in a recovery key.
pub const RECOVERY_WORDS: usize = 24;
/// Random bytes behind a recovery key (the other 2 of the 24 are its checksum).
pub const RECOVERY_ENTROPY: usize = 22;

const AAD_PW: &[u8] = b"UnaFS volkey password v1";
const AAD_RC: &[u8] = b"UnaFS volkey recovery v1";
const AAD_VK: &[u8] = b"UnaFS volkey volume v2";
const HDR_LEN: usize = 48;

/// Argon2id costs recorded in a slot. Bounds = `SYS_KDF`'s (una-abi `KDF_*_MIN`/`MAX`): the floor is the OWASP
/// 2023 Argon2id floor, the ceiling RFC 9106's second recommended option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KdfParams {
    /// Memory in KiB.
    pub m_kib: u32,
    /// Passes.
    pub t: u32,
    /// Lanes.
    pub p: u32,
}

impl KdfParams {
    /// The floor (19 MiB, t 2, p 1) — `tests volkey` and nothing on a real volume below it.
    pub const FLOOR: KdfParams = KdfParams { m_kib: 19 * 1024, t: 2, p: 1 };
    /// The host tool's default (RFC 9106 §4 second option: 64 MiB, t 3, p 4).
    pub const HOST: KdfParams = KdfParams { m_kib: 64 * 1024, t: 3, p: 4 };

    /// Inside `SYS_KDF`'s range.
    pub fn valid(&self) -> bool {
        (19 * 1024..=64 * 1024).contains(&self.m_kib)
            && (2..=10).contains(&self.t)
            && (1..=8).contains(&self.p)
            && self.m_kib >= 8 * self.p
    }
}

/// Why a slot refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySlotError {
    /// The password or the recovery key does not unwrap the data key (one answer for both, and for a
    /// tampered slot).
    KeyRefused,
    /// The recovery words are not 24 words of the list, or their checksum is wrong (a typo, said before any
    /// key work).
    BadRecovery,
    /// The slot names a version, cipher or KDF this build does not implement, or parameters outside the
    /// bounds: refused, never guessed at.
    Unsupported,
    /// The KDF's memory could not be reserved.
    NoMemory,
    /// The volume already has a password (a new one goes through the old one or the words).
    AlreadyKeyed,
    /// No random bytes to make a key of.
    NoEntropy,
    /// The volume is not enciphered, so a password would protect nothing: none is set.
    NotEnciphered,
}

impl core::fmt::Display for KeySlotError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            KeySlotError::KeyRefused => "the key does not unlock this volume",
            KeySlotError::BadRecovery => "not a recovery key (24 words of the list, checksum)",
            KeySlotError::Unsupported => "key slot version, cipher or KDF not supported by this build",
            KeySlotError::NoMemory => "no memory for the key derivation",
            KeySlotError::AlreadyKeyed => "the volume already has a password",
            KeySlotError::NoEntropy => "no random bytes to make a key of",
            KeySlotError::NotEnciphered => "the volume is not enciphered",
        })
    }
}

/// What opens a keyed volume.
#[derive(Clone, Copy)]
pub enum Unlock<'a> {
    /// The login secret.
    Password(&'a [u8]),
    /// The 24 recovery words (whitespace-separated; case-insensitive; a word may be cut to its first four
    /// letters).
    Recovery(&'a str),
}

/// The keys of an open volume: the volume key ([`crate::storage::VolumeCipher::new`] reads with it) and the slot key it is
/// wrapped under. Wiped on drop.
#[derive(Clone)]
pub struct VolumeKey {
    volume: [u8; KEY_LEN],
    slot: [u8; KEY_LEN],
}

impl VolumeKey {
    /// The volume key's bytes (the block path's HKDF; `tests volkey`'s never-on-disk scan).
    pub fn bytes(&self) -> &[u8; KEY_LEN] {
        &self.volume
    }
}

impl Drop for VolumeKey {
    fn drop(&mut self) {
        self.volume.zeroize();
        self.slot.zeroize();
    }
}

/// The recovery words, shown once. ASCII lowercase words separated by single spaces. Wiped on drop.
pub struct RecoveryWords(Vec<u8>);

impl RecoveryWords {
    /// The words as one line.
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.0).unwrap_or("")
    }

    /// The `i`-th word (0-based).
    pub fn word(&self, i: usize) -> Option<&str> {
        self.as_str().split(' ').nth(i)
    }
}

impl Drop for RecoveryWords {
    fn drop(&mut self) {
        self.0.as_mut_slice().zeroize();
    }
}

/// The key slot (§R2a). Holds only wrapped material, salts and nonces: nothing in it is secret.
#[derive(Clone, PartialEq, Eq)]
pub struct KeySlot {
    /// [`CIPHER_AES256_XTS`], or [`CIPHER_NONE`] on a version 1 slot.
    pub cipher: u32,
    /// The password KDF's costs (zero while [`is_open`](Self::is_open)).
    pub kdf: KdfParams,
    version: u32,
    /// The version and cipher of the header the password and the words were wrapped under: of a version 1 slot's, on the
    /// volume installed from it ([`for_new_volume`](Self::for_new_volume)).
    sealed_as: (u32, u32),
    salt: [u8; 16],
    pw_nonce: [u8; 12],
    pw_wrapped: [u8; KEY_LEN],
    pw_tag: [u8; 16],
    rc_salt: [u8; 16],
    rc_nonce: [u8; 12],
    rc_wrapped: [u8; KEY_LEN],
    rc_tag: [u8; 16],
    vk_nonce: [u8; 12],
    vk_wrapped: [u8; KEY_LEN],
    vk_tag: [u8; 16],
}

impl core::fmt::Debug for KeySlot {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.is_open() {
            return write!(f, "KeySlot {{ v{} cipher: {}, no password }}", self.version, self.cipher);
        }
        write!(f, "KeySlot {{ v{} cipher: {}, kdf: argon2id m={}KiB t={} p={} }}", self.version, self.cipher, self.kdf.m_kib, self.kdf.t, self.kdf.p)
    }
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn arr<const N: usize>(b: &[u8], o: usize) -> [u8; N] {
    let mut a = [0u8; N];
    a.copy_from_slice(&b[o..o + N]);
    a
}

/// Argon2id(password, salt, kdf) → the password KEK. The same `crypto_core::argon2` call `SYS_KDF`'s body
/// makes (Argon2id, v1.3, no secret, no associated data, 32-byte output); memory reserved fallibly and zeroed
/// before it is freed.
pub fn password_kek(password: &[u8], salt: &[u8; 16], kdf: KdfParams) -> Result<[u8; KEY_LEN], KeySlotError> {
    use crypto_core::argon2::{argon2, Block, Params, Variant, Version};
    if !kdf.valid() {
        return Err(KeySlotError::Unsupported);
    }
    let params = Params { variant: Variant::Argon2id, version: Version::V0x13, m_kib: kdf.m_kib, t: kdf.t, p: kdf.p };
    let n = params.blocks();
    let mut mem: Vec<Block> = Vec::new();
    if mem.try_reserve_exact(n).is_err() {
        return Err(KeySlotError::NoMemory);
    }
    mem.resize(n, Block::ZERO);
    let mut out = [0u8; KEY_LEN];
    let r = argon2(&params, password, salt, &[], &[], &mut mem, &mut out);
    for b in mem.iter_mut() {
        b.0.zeroize();
    }
    match r {
        Ok(()) => Ok(out),
        Err(_) => Err(KeySlotError::Unsupported),
    }
}

fn recovery_kek(entropy: &[u8; RECOVERY_ENTROPY], salt: &[u8; 16]) -> [u8; KEY_LEN] {
    let mut out = [0u8; KEY_LEN];
    // 32 bytes of HKDF-SHA256 output is always inside RFC 5869's 255 × 32 bound.
    let _ = crypto_core::hkdf::hkdf::<crypto_core::sha2::Sha256>(salt, entropy, AAD_RC, &mut out);
    out
}

fn checksum(entropy: &[u8; RECOVERY_ENTROPY]) -> [u8; 2] {
    let mut h = crypto_core::sha2::Sha256::new();
    h.update(b"UnaFS volkey words v1");
    h.update(entropy);
    let d = h.finalize();
    [d[0], d[1]]
}

/// The 24 words for `entropy` (22 bytes, then the 2 checksum bytes, one word per byte).
pub fn recovery_words(entropy: &[u8; RECOVERY_ENTROPY]) -> RecoveryWords {
    let c = checksum(entropy);
    let mut out = Vec::with_capacity(RECOVERY_WORDS * 7);
    for (i, b) in entropy.iter().chain(c.iter()).enumerate() {
        if i > 0 {
            out.push(b' ');
        }
        out.extend_from_slice(WORDS[*b as usize].as_bytes());
    }
    RecoveryWords(out)
}

/// One typed word → its byte: an exact (case-insensitive) match, or a unique first-four-letter prefix.
fn word_index(w: &str) -> Option<u8> {
    let w = w.as_bytes();
    if w.is_empty() || w.len() > 16 {
        return None;
    }
    let mut lower = [0u8; 16];
    for (d, s) in lower.iter_mut().zip(w) {
        *d = s.to_ascii_lowercase();
    }
    let w = &lower[..w.len()];
    if let Some(i) = WORDS.iter().position(|x| x.as_bytes() == w) {
        return Some(i as u8);
    }
    // A cut word: at least its first four letters, and a prefix of exactly one word (the list is
    // four-letter-unique, `words_ok`, so at most one word can match).
    if w.len() >= 4 {
        return WORDS.iter().position(|x| x.as_bytes().starts_with(w)).map(|i| i as u8);
    }
    None
}

/// The 22 random bytes behind typed recovery words, or [`KeySlotError::BadRecovery`].
pub fn parse_recovery(words: &str) -> Result<[u8; RECOVERY_ENTROPY], KeySlotError> {
    let mut raw = [0u8; RECOVERY_WORDS];
    let mut n = 0usize;
    for w in words.split_whitespace() {
        if n == RECOVERY_WORDS {
            raw.zeroize();
            return Err(KeySlotError::BadRecovery);
        }
        match word_index(w) {
            Some(b) => raw[n] = b,
            None => {
                raw.zeroize();
                return Err(KeySlotError::BadRecovery);
            }
        }
        n += 1;
    }
    let mut e: [u8; RECOVERY_ENTROPY] = arr(&raw, 0);
    let ok = n == RECOVERY_WORDS && checksum(&e) == [raw[22], raw[23]];
    raw.zeroize();
    if !ok {
        e.zeroize();
        return Err(KeySlotError::BadRecovery);
    }
    Ok(e)
}

/// `key` under `kek` for `role`.
fn wrap(kek: &[u8; KEY_LEN], nonce: &[u8; 12], aad: &[u8], key: &[u8; KEY_LEN]) -> Result<([u8; KEY_LEN], [u8; 16]), KeySlotError> {
    let mut buf = *key;
    match crypto_core::chacha20poly1305::seal_in_place(kek, nonce, aad, &mut buf) {
        Ok(tag) => Ok((buf, tag)),
        Err(_) => {
            buf.zeroize();
            Err(KeySlotError::Unsupported)
        }
    }
}

fn open_wrap(kek: &[u8; KEY_LEN], nonce: &[u8; 12], aad: &[u8], wrapped: &[u8; KEY_LEN], tag: &[u8; 16]) -> Result<[u8; KEY_LEN], KeySlotError> {
    let mut buf = *wrapped;
    match crypto_core::chacha20poly1305::open_in_place(kek, nonce, aad, &mut buf, tag) {
        Ok(()) => Ok(buf),
        Err(_) => {
            buf.zeroize();
            Err(KeySlotError::KeyRefused)
        }
    }
}

impl KeySlot {
    /// The slot of a new volume nobody has a password for: a fresh volume key under [`KDF_OPEN`]. `rng` fills buffers from the
    /// caller's entropy source ([`crate::entropy::fill`]).
    pub fn open(rng: &mut dyn FnMut(&mut [u8])) -> Result<(KeySlot, VolumeKey), KeySlotError> {
        let mut key = VolumeKey { volume: [0; KEY_LEN], slot: OPEN_SLOT_KEY };
        rng(&mut key.volume);
        let mut slot = KeySlot {
            cipher: CIPHER_AES256_XTS,
            kdf: KdfParams { m_kib: 0, t: 0, p: 0 },
            version: SLOT_VERSION,
            sealed_as: (SLOT_VERSION, CIPHER_AES256_XTS),
            salt: [0; 16],
            pw_nonce: [0; 12],
            pw_wrapped: [0; KEY_LEN],
            pw_tag: [0; 16],
            rc_salt: [0; 16],
            rc_nonce: [0; 12],
            rc_wrapped: [0; KEY_LEN],
            rc_tag: [0; 16],
            vk_nonce: [0; 12],
            vk_wrapped: [0; KEY_LEN],
            vk_tag: [0; 16],
        };
        slot.wrap_volume(&key, rng)?;
        Ok((slot, key))
    }

    /// No password yet: anyone can open the volume.
    pub fn is_open(&self) -> bool {
        self.version != 1 && self.kdf.m_kib == 0
    }

    /// Are the volume's blocks ciphertext?
    pub fn enciphered(&self) -> bool {
        self.cipher == CIPHER_AES256_XTS
    }

    /// A password for the volume `held` opens: a fresh slot key wrapped by `password` (Argon2id at `kdf`) and by a fresh
    /// recovery key, the volume key unchanged under it. Returns the slot, the recovery words (show them ONCE, then drop them)
    /// and the keys as they are once the slot is written ([`crate::UnaFS::replace_key_slot`]). Only from an open slot.
    pub fn lock(
        &self,
        held: &VolumeKey,
        password: &[u8],
        kdf: KdfParams,
        rng: &mut dyn FnMut(&mut [u8]),
    ) -> Result<(KeySlot, RecoveryWords, VolumeKey), KeySlotError> {
        if !self.enciphered() {
            return Err(KeySlotError::NotEnciphered);
        }
        if !self.is_open() {
            return Err(KeySlotError::AlreadyKeyed);
        }
        if !kdf.valid() {
            return Err(KeySlotError::Unsupported);
        }
        let mut key = held.clone();
        rng(&mut key.slot);
        let mut s = self.clone();
        s.kdf = kdf;
        rng(&mut s.salt);
        rng(&mut s.rc_salt);
        rng(&mut s.rc_nonce);
        let mut entropy = [0u8; RECOVERY_ENTROPY];
        rng(&mut entropy);
        let mut kek = recovery_kek(&entropy, &s.rc_salt);
        let words = recovery_words(&entropy);
        entropy.zeroize();
        let r = wrap(&kek, &s.rc_nonce, &aad(AAD_RC, &s.sealed_header(), &s.rc_salt), &key.slot);
        kek.zeroize();
        (s.rc_wrapped, s.rc_tag) = r?;
        s.wrap_password(password, &key.slot, rng)?;
        s.wrap_volume(&key, rng)?;
        Ok((s, words, key))
    }

    /// The slot of a volume that has a password from its first write: [`open`](Self::open), then [`lock`](Self::lock).
    pub fn seal_ciphered(
        password: &[u8],
        kdf: KdfParams,
        rng: &mut dyn FnMut(&mut [u8]),
    ) -> Result<(KeySlot, RecoveryWords, VolumeKey), KeySlotError> {
        let (slot, key) = Self::open(rng)?;
        slot.lock(&key, password, kdf, rng)
    }

    /// The slot of ANOTHER volume that opens as this one does: a fresh volume key of its own under the slot key `held` has, so
    /// the same password and the same words (or nobody's, when this slot is open) open both. The copy an install makes. From a
    /// version 1 slot too, plain or enciphered: what its password released is the new volume's slot key. `again`: the key the
    /// copy already has, when this slot changed while it was made (a new password meanwhile).
    pub fn for_new_volume(&self, held: &VolumeKey, again: Option<&VolumeKey>, rng: &mut dyn FnMut(&mut [u8])) -> Result<(KeySlot, VolumeKey), KeySlotError> {
        self.release(&held.slot)?;
        let mut key = held.clone();
        match again {
            Some(k) => key.volume = k.volume,
            None => rng(&mut key.volume),
        }
        let mut s = self.clone();
        s.version = SLOT_VERSION;
        s.cipher = CIPHER_AES256_XTS;
        s.wrap_volume(&key, rng)?;
        Ok((s, key))
    }

    fn wrap_password(&mut self, password: &[u8], slot_key: &[u8; KEY_LEN], rng: &mut dyn FnMut(&mut [u8])) -> Result<(), KeySlotError> {
        rng(&mut self.pw_nonce);
        let mut kek = password_kek(password, &self.salt, self.kdf)?;
        let r = wrap(&kek, &self.pw_nonce, &aad(AAD_PW, &self.sealed_header(), &[]), slot_key);
        kek.zeroize();
        (self.pw_wrapped, self.pw_tag) = r?;
        Ok(())
    }

    fn wrap_volume(&mut self, key: &VolumeKey, rng: &mut dyn FnMut(&mut [u8])) -> Result<(), KeySlotError> {
        rng(&mut self.vk_nonce);
        (self.vk_wrapped, self.vk_tag) = wrap(&key.slot, &self.vk_nonce, &aad(AAD_VK, &self.header(), &self.rest()), &key.volume)?;
        Ok(())
    }

    /// The keys, given the slot key.
    fn release(&self, slot_key: &[u8; KEY_LEN]) -> Result<VolumeKey, KeySlotError> {
        if self.version == 1 {
            return Ok(VolumeKey { volume: *slot_key, slot: *slot_key });
        }
        let volume = open_wrap(slot_key, &self.vk_nonce, &aad(AAD_VK, &self.header(), &self.rest()), &self.vk_wrapped, &self.vk_tag)?;
        Ok(VolumeKey { volume, slot: *slot_key })
    }

    /// Does this slot, once written, still lead to the volume key `held` has? (A version 1 slot cannot be asked: `true`.)
    pub fn leads_to(&self, held: &VolumeKey) -> bool {
        self.release(&held.slot).is_ok_and(|k| crypto_core::ct::ct_eq(&k.volume, &held.volume))
    }

    /// The keys of an OPEN slot, which need nothing.
    pub fn unwrap_open(&self) -> Result<VolumeKey, KeySlotError> {
        if !self.is_open() {
            return Err(KeySlotError::KeyRefused);
        }
        self.release(&OPEN_SLOT_KEY)
    }

    /// Unwrap the keys with `unlock`. A wrong password, a wrong (but well-formed) recovery key and a tampered slot all answer
    /// [`KeySlotError::KeyRefused`]. An open slot asks nothing.
    pub fn unwrap(&self, unlock: &Unlock<'_>) -> Result<VolumeKey, KeySlotError> {
        if self.is_open() {
            return self.unwrap_open();
        }
        if !cipher_known(self.cipher) || !self.kdf.valid() {
            return Err(KeySlotError::Unsupported);
        }
        let hdr = self.sealed_header();
        let (mut kek, nonce, wrapped, tag, a) = match unlock {
            Unlock::Password(pw) => (password_kek(pw, &self.salt, self.kdf)?, self.pw_nonce, self.pw_wrapped, self.pw_tag, aad(AAD_PW, &hdr, &[])),
            Unlock::Recovery(words) => {
                let mut e = parse_recovery(words)?;
                let k = recovery_kek(&e, &self.rc_salt);
                e.zeroize();
                (k, self.rc_nonce, self.rc_wrapped, self.rc_tag, aad(AAD_RC, &hdr, &self.rc_salt))
            }
        };
        let r = open_wrap(&kek, &nonce, &a, &wrapped, &tag);
        kek.zeroize();
        let mut slot_key = r?;
        let keys = self.release(&slot_key);
        slot_key.zeroize();
        keys
    }

    /// KEYBOOT (B688): the same slot with its PASSWORD wrap re-made for `new` — the slot key unwrapped with `old` (the current
    /// password or the recovery words; a wrong one answers [`KeySlotError::KeyRefused`]) and sealed under Argon2id(`new`) with
    /// a fresh nonce. The salt and the costs are kept, because the recovery wrap's AAD binds them: the recovery words and the
    /// volume key are unchanged. An open slot has no password to change: [`lock`](Self::lock).
    pub fn rewrap_password(&self, old: &Unlock<'_>, new: &[u8], rng: &mut dyn FnMut(&mut [u8])) -> Result<KeySlot, KeySlotError> {
        if self.is_open() {
            return Err(KeySlotError::Unsupported);
        }
        let key = self.unwrap(old)?;
        let mut s = self.clone();
        s.wrap_password(new, &key.slot, rng)?;
        // The volume wrap's AAD holds the password wrap: made again.
        if s.version != 1 {
            s.wrap_volume(&key, rng)?;
        }
        Ok(s)
    }

    /// The password KDF's salt (not secret: it is on the disk) — `tests volkey` derives the same KEK through
    /// `SYS_KDF`'s body with it.
    pub fn salt(&self) -> &[u8; 16] {
        &self.salt
    }

    /// The first 48 bytes (magic … password salt).
    fn header(&self) -> [u8; HDR_LEN] {
        self.header_as(self.version, self.cipher)
    }

    /// The header the password's and the words' wraps are bound to.
    fn sealed_header(&self) -> [u8; HDR_LEN] {
        self.header_as(self.sealed_as.0, self.sealed_as.1)
    }

    fn header_as(&self, version: u32, cipher: u32) -> [u8; HDR_LEN] {
        let mut h = [0u8; HDR_LEN];
        h[0..8].copy_from_slice(&SLOT_MAGIC);
        h[8..12].copy_from_slice(&version.to_le_bytes());
        h[12..16].copy_from_slice(&cipher.to_le_bytes());
        h[16..20].copy_from_slice(&(if self.is_open() { KDF_OPEN } else { KDF_ARGON2ID }).to_le_bytes());
        h[20..24].copy_from_slice(&self.kdf.m_kib.to_le_bytes());
        h[24..28].copy_from_slice(&self.kdf.t.to_le_bytes());
        h[28..32].copy_from_slice(&self.kdf.p.to_le_bytes());
        h[32..48].copy_from_slice(&self.salt);
        h
    }

    /// Bytes 48..184 and 244..252: the two wraps of the slot key and what they were sealed as.
    fn rest(&self) -> [u8; 144] {
        let mut r = [0u8; 144];
        r[0..12].copy_from_slice(&self.pw_nonce);
        r[12..44].copy_from_slice(&self.pw_wrapped);
        r[44..60].copy_from_slice(&self.pw_tag);
        r[60..76].copy_from_slice(&self.rc_salt);
        r[76..88].copy_from_slice(&self.rc_nonce);
        r[88..120].copy_from_slice(&self.rc_wrapped);
        r[120..136].copy_from_slice(&self.rc_tag);
        r[136..140].copy_from_slice(&self.sealed_as.0.to_le_bytes());
        r[140..144].copy_from_slice(&self.sealed_as.1.to_le_bytes());
        r
    }

    /// Write the slot into `block0` (a whole 4096-byte block 0) at [`SLOT_OFFSET`].
    pub fn encode_into(&self, block0: &mut [u8]) {
        let s = &mut block0[SLOT_OFFSET..SLOT_OFFSET + SLOT_LEN];
        let r = self.rest();
        s[0..HDR_LEN].copy_from_slice(&self.header());
        s[HDR_LEN..SLOT_LEN_V1].copy_from_slice(&r[..136]);
        if self.version != 1 {
            s[184..196].copy_from_slice(&self.vk_nonce);
            s[196..228].copy_from_slice(&self.vk_wrapped);
            s[228..244].copy_from_slice(&self.vk_tag);
            s[244..252].copy_from_slice(&r[136..]);
        }
    }

    /// Read the slot from `block0`: `Ok(None)` when the magic is absent (a plain volume of before),
    /// [`KeySlotError::Unsupported`] for a slot this build cannot read.
    pub fn parse(block0: &[u8]) -> Result<Option<KeySlot>, KeySlotError> {
        let Some(s) = block0.get(SLOT_OFFSET..SLOT_OFFSET + SLOT_LEN) else {
            return Ok(None);
        };
        if s[0..8] != SLOT_MAGIC {
            return Ok(None);
        }
        let kdf = KdfParams { m_kib: u32_at(s, 20), t: u32_at(s, 24), p: u32_at(s, 28) };
        let (version, cipher, kind) = (u32_at(s, 8), u32_at(s, 12), u32_at(s, 16));
        let sealed_as = if version == 1 { (1, cipher) } else { (u32_at(s, 244), u32_at(s, 248)) };
        let known = match version {
            1 => cipher_known(cipher),
            SLOT_VERSION => cipher == CIPHER_AES256_XTS && (1..=SLOT_VERSION).contains(&sealed_as.0) && cipher_known(sealed_as.1),
            _ => false,
        };
        let asks = match kind {
            KDF_ARGON2ID => kdf.valid(),
            KDF_OPEN => version != 1 && kdf == (KdfParams { m_kib: 0, t: 0, p: 0 }),
            _ => false,
        };
        if !known || !asks {
            return Err(KeySlotError::Unsupported);
        }
        let v2 = version != 1;
        Ok(Some(KeySlot {
            cipher,
            kdf,
            version,
            sealed_as,
            salt: arr(s, 32),
            pw_nonce: arr(s, 48),
            pw_wrapped: arr(s, 60),
            pw_tag: arr(s, 92),
            rc_salt: arr(s, 108),
            rc_nonce: arr(s, 124),
            rc_wrapped: arr(s, 136),
            rc_tag: arr(s, 168),
            vk_nonce: if v2 { arr(s, 184) } else { [0; 12] },
            vk_wrapped: if v2 { arr(s, 196) } else { [0; KEY_LEN] },
            vk_tag: if v2 { arr(s, 228) } else { [0; 16] },
        }))
    }
}

/// The ciphers this build implements: none (M1) and AES-256-XTS (B689). Any other is refused, never guessed at.
fn cipher_known(cipher: u32) -> bool {
    cipher == CIPHER_NONE || cipher == CIPHER_AES256_XTS
}

fn aad(role: &[u8], hdr: &[u8; HDR_LEN], extra: &[u8]) -> Vec<u8> {
    let mut a = Vec::with_capacity(role.len() + HDR_LEN + extra.len());
    a.extend_from_slice(role);
    a.extend_from_slice(hdr);
    a.extend_from_slice(extra);
    a
}

/// The recovery word list: 256 words (one per byte value), lowercase ASCII, 3..=6 letters, sorted, every
/// word unique in its first four letters (so a word may be typed cut to four). Index = the byte.
pub const WORDS: [&str; 256] = [
    "able", "acid", "acorn", "actor", "adapt", "admit", "adobe", "adult", "agent", "agree", "alarm", "album",
    "alert", "alley", "alpha", "amber", "anchor", "angle", "ankle", "apple", "apron", "arena", "argue",
    "armor", "arrow", "aspen", "atlas", "atom", "attic", "audio", "aunt", "avoid", "awake", "bacon", "badge",
    "bagel", "baker", "banjo", "barn", "basil", "beach", "beard", "bench", "berry", "birch", "bison", "blade",
    "bloom", "blue", "board", "bonus", "boost", "brave", "bread", "brick", "broom", "brush", "cabin", "camel",
    "canoe", "cargo", "cedar", "cello", "chalk", "chess", "chief", "cider", "civic", "clay", "cliff", "clock",
    "cloud", "coast", "cocoa", "comet", "coral", "crane", "crown", "cube", "cycle", "daisy", "dance", "delta",
    "denim", "dream", "drift", "drum", "duck", "dune", "eagle", "earth", "easel", "echo", "edge", "elbow",
    "elder", "ember", "envoy", "epic", "equal", "erode", "ether", "event", "exact", "exit", "fancy", "farm",
    "fence", "ferry", "fiber", "field", "finch", "flame", "flute", "focus", "fox", "frame", "frost", "fruit",
    "gecko", "giant", "globe", "glove", "goat", "grape", "green", "gulf", "habit", "hazel", "heart", "hedge",
    "hero", "honey", "hotel", "icon", "idea", "igloo", "image", "index", "inlet", "iris", "ivory", "jelly",
    "jewel", "judge", "juice", "kayak", "kiwi", "knee", "koala", "lamp", "lava", "lemon", "lens", "lilac",
    "lime", "linen", "lion", "lunar", "mango", "maple", "melon", "menu", "metal", "mint", "model", "moose",
    "motor", "music", "navy", "nest", "noble", "north", "novel", "oasis", "ocean", "olive", "omega", "onion",
    "opera", "orbit", "otter", "oven", "owl", "panda", "paper", "peach", "piano", "pilot", "pine", "plum",
    "polar", "pony", "prism", "quail", "queen", "quiet", "quill", "radar", "radio", "raft", "raven", "razor",
    "reef", "rice", "ridge", "river", "robin", "rose", "ruby", "rugby", "sand", "satin", "scarf", "scout",
    "shell", "slate", "smile", "snow", "sofa", "solar", "spice", "spoon", "squid", "stamp", "stone", "sugar",
    "swan", "table", "tango", "tiger", "toast", "topaz", "torch", "tower", "tulip", "uncle", "union", "urban",
    "vapor", "video", "visit", "vivid", "water", "whale", "wheat", "wolf", "wool", "xenon", "yacht", "yarn",
    "yoga", "zebra", "zero", "zinc", "zone",];

const fn words_ok() -> bool {
    let mut i = 0;
    while i < WORDS.len() {
        let a = WORDS[i].as_bytes();
        if a.len() < 3 || a.len() > 6 {
            return false;
        }
        if i + 1 < WORDS.len() {
            let b = WORDS[i + 1].as_bytes();
            // strictly ascending (so unique), and different in the first four letters
            let mut j = 0;
            let mut differ_at = usize::MAX;
            while j < a.len() && j < b.len() {
                if a[j] != b[j] {
                    differ_at = j;
                    break;
                }
                j += 1;
            }
            if differ_at == usize::MAX || a[differ_at] > b[differ_at] || differ_at >= 4 {
                return false;
            }
        }
        i += 1;
    }
    true
}
const _: () = assert!(words_ok(), "VOLKEY: the recovery word list must be sorted and four-letter-unique");
const _: () = assert!(SLOT_OFFSET >= 512 && SLOT_OFFSET + SLOT_LEN <= 1024, "the slot lives in sector 1 of block 0");
