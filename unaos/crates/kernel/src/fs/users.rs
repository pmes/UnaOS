// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! USERS — the human-user record store and the login session (LOGIN M1, `login` knob).
//!
//! # What a user is
//!
//! RULINGS R51 (Peter, 2026-09-12): "keep working on multi-user so i can login, get a home folder
//! and all". `docs/SECURITY.md`'s POSIX hedge, taken: a user is a NAMED BUNDLE OF CAPABILITIES on
//! the same `owner`/`grants:*` attributes the U-chain and K1/K2 built. Concretely a user IS a
//! principal — kind `user`, canonical string `user:<name>` — and this module holds the three facts
//! the ruling names: the NAME, the CREDENTIAL and the HOME PATH. Nothing here is a second identity
//! machinery: the session principal is stamped into the SAME per-slot principal the loader already
//! stamps (`arch/*/syscall.rs`, `session_restamp` / `slot_user_stamp`), and the SAME `SYS_OPEN`
//! owner/grants check enforces it. This file never decides an access; it only says who is logged in.
//!
//! # Where the record lives, and why (the decision the brief asked for)
//!
//! A dedicated file, `USERS.DAT` (swapped through `USERS.NEW`). It LOADS from the ROOT DIRECTORY of the FAT
//! volume `store_mount` mounts (`try_load`; the ladder: the global slot, else the SDHC card, else the first AHCI
//! entry, LOGIN16 001521db; that volume pinned for the boot at the first load, STOREMOVE B530). The first pass
//! after the root binds SEATS it (`seat_on_root` -> `seat_with`, the `[users] seat store=` line): a FAT-root boot
//! keeps that leaf, which `USERS_PATH` (`/USERS.DAT`) spells as the mount table does; an x86 native UnaFS root (the
//! boot FAT sacred, R99) moves it to the kernel-owned leaf `/system/USERS.DAT` (`fs::sysleaf`, BOOTFATSEAM a2852510)
//! and the FAT copy stays read-only. It WAS (LOGIN M1 0a04c01b) the root of the EL0 FAT volume `fs::fat::mount()`
//! answered (SO20), chosen because on QEMU virt `bootdisk` answered `[vfs] root -> NONE` and cached it for the boot
//! (LEDGER SO33); SO20's and SO33's state at this tip: unverified (not read). NOT a class in the Holocron classed-record store
//! (`fs/holocron.rs`), for three reasons stated rather than implied:
//!   1. Holocron is the BT-BOND store: its file is `/HCRON/BTBOND.DAT`, its bound is 8 records of
//!      64 bytes, and its arming knob means "this boot may write its boot medium for a bond". A
//!      credential file has a different reader (the login screen, before any session exists), a
//!      different writer (create-first-user), and a different lifetime; coupling them makes the
//!      Bluetooth link key and the human's password hash one file with one blast radius.
//!   2. Holocron's flush is deferred to the main loop because its PRODUCER runs under a driver lock.
//!      A user is created from the login screen or a shell verb — ordinary context, no lock — so the
//!      write can be synchronous and the swap-not-overwrite discipline is applied here directly.
//!   3. The record must be readable with NO session open (that is what a login screen is), so it
//!      cannot live behind any principal-gated namespace; the root of the root volume is the one
//!      place every boot can reach before anyone is anyone.
//!
//! What an attacker holding the card can read: every user NAME, every user's 16-byte SALT, its
//! iteration count, and the 32-byte credential digest. Never a password: there is no plaintext
//! credential on disk or on the wire (the shell verb takes the password from the typed line and
//! hashes it in kernel RAM; the login screen never echoes it; no witness line prints it). What the
//! attacker CAN do with the card is an OFFLINE GUESS against the digest — since SECLOGIN M1 one
//! PBKDF2-HMAC-SHA256 run per guess at a count calibrated to ~250 ms on the CPU that created the row
//! (`PBKDF2_TARGET_MS`), never below `PBKDF2_ITERS_MIN` — so a weak password on a lost card is still a
//! weak password, slowly. Nothing is encrypted at rest and there is no hardware key store on a 2012
//! rMBP; `docs/dev/OS/04_SECURITY_IMMUNITY/multiuser.md` §1/§5 is the threat model and what that arc
//! needs.
//!
//! # On-disk format (v2 since SECLOGIN M1; v1 read and adopted) — fixed stride, CRC per row, fail-closed
//!
//! ```text
//! header (32): magic "UNAUSR1\0" | ver u8 = 2 | count u8 | seq u16 LE | next_uid u32 LE | reserved[12] | crc32 LE (over [0..28))
//! row   (128): name_len u8 | name[24] | home_len u8 | home[32] | salt[16] | hash[32]
//!              | uid u32 LE @106 | iters u32 LE @110 | kdf u8 @114 | reserved[5] | crc32 LE @120 (over [0..120)) | pad[4]
//! v1 (read only): header (16): magic | ver = 1 | count | seq | crc32 (over [0..12)); row: the same first 106 bytes, crc32 @106
//! ```
//!
//! Bad magic, unknown version, a bad header CRC, a bad row CRC, a count past the table, a short
//! file, a uid of 0, a duplicate uid, a uid at or past `next_uid`, or a PBKDF2 row under the floor
//! refuses the WHOLE image and the store starts EMPTY, witnessed — no partial adoption. A v1 image is
//! adopted into RAM as v2 (uid = index + 1, `kdf = KDF_LEGACY`, `next_uid = count + 1`) and rewritten
//! as v2 at its first flush; a legacy row is re-hashed at its next SUCCESSFUL login (`login`, the one
//! path holding a verified password). The update is a SWAP: `USERS.NEW` is written, read back and
//! parsed, and only then does `USERS.DAT` go and the temp get renamed over it; a boot that finds no
//! `USERS.DAT` but a parseable `USERS.NEW` adopts it. CRC-32 is [`crate::hash::crc32`], SHA-256 is
//! [`crate::hash::sha256`], PBKDF2 is [`crate::hash::pbkdf2_hmac_sha256`] — all arch-neutral, all in
//! every image. The FAT calls are the ones `holocron.rs`'s store helpers use (`locate_in_dir`/
//! `create_in_dir`/`write_grow`/`read_at`/`delete_located`/`rename_entry`), against parent cluster 0
//! (the root directory) and honouring `write_veto`.
//!
//! # Identity
//!
//! A row's `uid` is the user's identity on both arches (`multiuser.md` §2): allocated from `next_uid`,
//! never reissued, so a deleted user's owned files never fall to whoever next takes the row's slot or
//! the row's name. The slot index is storage.
//!
//! # Salt
//!
//! `sha256(cycle counter || name || seq)[..16]` until SECLOGIN M5 (`rand.rs`) replaces the source.
//! Its job is that two users with the same password do not share a digest and that no precomputed
//! table applies; it is not secret and is not claimed to be.

use crate::sync::Mutex;

use crate::fs::fat::{FatError, FatFs};
use crate::hash::crc32;

// =========================================================================================
// FORMAT CONSTANTS
// =========================================================================================

/// On-disk magic. ASCII so an `xxd` of the medium names the file. It names the FILE; `ver` names the
/// LAYOUT, which is why the magic did not change at v2.
pub const USERS_MAGIC: [u8; 8] = *b"UNAUSR1\0";
/// Format version written. A reader that does not know a version refuses; v1 is READ (and adopted).
pub const USERS_VER: u8 = 2;
pub const USERS_VER_V1: u8 = 1;
/// Header length and the span its CRC covers — v2 (32 bytes, `next_uid` at 12) and v1 (16 bytes).
pub const USERS_HDR_LEN: usize = 32;
const USERS_HDR_CRC_SPAN: usize = 28;
pub const USERS_HDR_LEN_V1: usize = 16;
const USERS_HDR_CRC_SPAN_V1: usize = 12;
/// One row's stride on disk and the span its CRC covers — v2 (CRC at 120) and v1 (CRC at 106).
pub const USERS_ROW_LEN: usize = 128;
const USERS_ROW_CRC_SPAN: usize = 120;
const USERS_ROW_CRC_SPAN_V1: usize = 106;
/// SECLOGIN M1: the credential KDF a row names. `KDF_LEGACY` is v1's one SHA-256 and exists only so a
/// v1 row can be verified ONCE more, at the login that migrates it.
pub const KDF_LEGACY: u8 = 1;
pub const KDF_PBKDF2: u8 = 2;
/// LOGIN14 (R65): NO credential yet — the row exists (`adduser` made it, or the boot made root's) and the
/// password is chosen at the FIRST USE: root's on the set-password screen the boot-to-root opens, a user's on
/// the same screen at the first login. `verify` never answers `true` for such a row.
pub const KDF_UNSET: u8 = 0;
/// The root credential's row name (LOGIN14). Root is still reached by BOOTING (R63); the row holds the
/// password the set-password screen asked for, so a later arc can log root in through the screen (R64).
pub const ROOT_NAME: &[u8] = b"root";
/// SECLOGIN M1: the PBKDF2 count floor, ceiling and target. A row under the floor is refused at parse
/// and at create; the count is calibrated once per boot to `PBKDF2_TARGET_MS` on this CPU.
pub const PBKDF2_ITERS_MIN: u32 = 10_000;
pub const PBKDF2_ITERS_MAX: u32 = 4_000_000;
pub const PBKDF2_TARGET_MS: u64 = 250;
/// SECLOGIN M2: the first uid a fresh store issues (0 is "no user" everywhere a uid is read).
pub const FIRST_UID: u32 = 1;
/// Bounds. `NAME_MAX` is 8 since M2: a FAT-store home is an 8.3 leaf (`HOME/<NAME>` on `store_mount`'s volume, [`ensure_home`]);
/// a native UnaFS root's `/home/<name>` (`ensure_home_native`) keeps the one bound, the same on either root volume,
/// so a name is at most 8 bytes (the on-disk row keeps its 24-byte field; `user:<name>` is at most 13, inside the 30-byte principal value field).
pub const MAX_USERS: usize = 8;
pub const NAME_MAX: usize = 8;
pub const HOME_MAX: usize = 32;
pub const SALT_LEN: usize = 16;
const HASH_LEN: usize = 32;
/// The live leaf, the swap temp, and the FAT root's mount-table spellings (a native root's are `/system/<leaf>`, `seat_with`).
pub const USERS_FILE: &str = "USERS.DAT";
pub const USERS_TMP_FILE: &str = "USERS.NEW";
pub const USERS_PATH: &str = "/USERS.DAT";
pub const USERS_TMP_PATH: &str = "/USERS.NEW";
/// The image bound: header + a full table.
pub const USERS_IMAGE_MAX: usize = USERS_HDR_LEN + USERS_ROW_LEN * MAX_USERS;
/// Where a home lands: `/home/<name>` (`home_of`) — a UnaFS directory through the mount table on a native root
/// (`ensure_home_native`), else `HOME/<NAME>` on `store_mount`'s FAT volume; made at the first login ([`ensure_home`], M2).
pub const HOME_ROOT: &str = "/home";

// =========================================================================================
// RECORDS
// =========================================================================================

/// One user, inline and `Copy` so the table is a plain array.
#[derive(Clone, Copy)]
pub struct UserRec {
    name_len: u8,
    name: [u8; NAME_MAX],
    home_len: u8,
    home: [u8; HOME_MAX],
    salt: [u8; SALT_LEN],
    hash: [u8; HASH_LEN],
    /// SECLOGIN M2: the non-recyclable identity (`multiuser.md` §2). Never 0, never reissued.
    uid: u32,
    /// SECLOGIN M1: PBKDF2 iteration count when `kdf == KDF_PBKDF2`; 1 on a legacy row.
    iters: u32,
    /// SECLOGIN M1: `KDF_LEGACY` (v1: one SHA-256) or `KDF_PBKDF2`.
    kdf: u8,
    /// FIRSTUSER (R100): `ROLE_STANDARD` or `ROLE_ADMIN` — the v2 row's byte 115 (inside the CRC span).
    role: u8,
    /// F11 (SR10462): the create-user form made this row and its password is not chosen yet — byte 116 (inside the CRC span). A
    /// row that a boot finds so was cut by a power loss: it is no account ([`parse_image`]).
    half: bool,
}

impl UserRec {
    const EMPTY: Self = UserRec {
        name_len: 0,
        name: [0; NAME_MAX],
        home_len: 0,
        home: [0; HOME_MAX],
        salt: [0; SALT_LEN],
        hash: [0; HASH_LEN],
        uid: 0,
        iters: 1,
        kdf: KDF_LEGACY,
        role: ROLE_STANDARD,
        half: false,
    };

    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_len as usize]
    }

    pub fn home(&self) -> &[u8] {
        &self.home[..self.home_len as usize]
    }

    /// The v2 row layout (`multiuser.md` §3.1). Offsets 0..106 are v1's exactly.
    fn write(&self, out: &mut [u8]) {
        out[..USERS_ROW_LEN].fill(0);
        out[0] = self.name_len;
        out[1..1 + NAME_MAX].copy_from_slice(&self.name);
        out[25] = self.home_len;
        out[26..26 + HOME_MAX].copy_from_slice(&self.home);
        out[58..58 + SALT_LEN].copy_from_slice(&self.salt);
        out[74..74 + HASH_LEN].copy_from_slice(&self.hash);
        out[106..110].copy_from_slice(&self.uid.to_le_bytes());
        out[110..114].copy_from_slice(&self.iters.to_le_bytes());
        out[114] = self.kdf;
        out[115] = self.role;
        out[116] = self.half as u8;
        let c = crc32(&out[..USERS_ROW_CRC_SPAN]);
        out[120..124].copy_from_slice(&c.to_le_bytes());
    }

    /// The fields v1 and v2 share, validated as v1 always validated them.
    fn read_common(b: &[u8]) -> Option<Self> {
        let mut r = UserRec::EMPTY;
        r.name_len = b[0];
        r.name.copy_from_slice(&b[1..1 + NAME_MAX]);
        r.home_len = b[25];
        r.home.copy_from_slice(&b[26..26 + HOME_MAX]);
        r.salt.copy_from_slice(&b[58..58 + SALT_LEN]);
        r.hash.copy_from_slice(&b[74..74 + HASH_LEN]);
        if r.name_len as usize > NAME_MAX || r.home_len as usize > HOME_MAX || r.name_len == 0 {
            return None;
        }
        if !name_ok(r.name()) {
            return None;
        }
        Some(r)
    }

    /// A v1 row (CRC at 106 over 106 bytes), ADOPTED as v2: `uid` is the caller's (index + 1, the
    /// number the x86 tables carried for it under v1), `kdf = KDF_LEGACY`, `iters = 1`.
    fn read_v1(b: &[u8], uid: u32) -> Option<Self> {
        if b.len() < USERS_ROW_LEN {
            return None;
        }
        let want = u32::from_le_bytes([b[106], b[107], b[108], b[109]]);
        if crc32(&b[..USERS_ROW_CRC_SPAN_V1]) != want {
            return None;
        }
        let mut r = Self::read_common(b)?;
        r.uid = uid;
        r.iters = 1;
        r.kdf = KDF_LEGACY;
        Some(r)
    }

    /// A v2 row. A PBKDF2 row below the floor is a BAD ROW (the whole image is refused): a floor that
    /// only applied at creation could be edited off the card.
    fn read_v2(b: &[u8]) -> Option<Self> {
        if b.len() < USERS_ROW_LEN {
            return None;
        }
        let want = u32::from_le_bytes([b[120], b[121], b[122], b[123]]);
        if crc32(&b[..USERS_ROW_CRC_SPAN]) != want {
            return None;
        }
        let mut r = Self::read_common(b)?;
        r.uid = u32::from_le_bytes([b[106], b[107], b[108], b[109]]);
        r.iters = u32::from_le_bytes([b[110], b[111], b[112], b[113]]);
        r.kdf = b[114];
        r.role = if b[115] == ROLE_ADMIN { ROLE_ADMIN } else { ROLE_STANDARD }; // FIRSTUSER (R100): every row written before the role read standard
        r.half = b[116] == 1 && r.kdf == KDF_UNSET;
        match r.kdf {
            KDF_LEGACY => {}
            KDF_UNSET => {} // LOGIN14: a row whose password is not chosen yet
            KDF_PBKDF2 if r.iters >= PBKDF2_ITERS_MIN => {}
            _ => return None,
        }
        Some(r)
    }
}

/// A user name: 1..=8 bytes of `[a-z0-9_-]`, first byte a letter. Lower-case only so the
/// principal string is canonical without a fold, and so a name is a valid 8.3 leaf on a FAT home.
pub fn name_ok(n: &[u8]) -> bool {
    if n.is_empty() || n.len() > NAME_MAX {
        return false;
    }
    if !n[0].is_ascii_lowercase() {
        return false;
    }
    n.iter().all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-')
}

/// QUARRYPRINCIPAL C1 (LEDGER SR10298): a name the kernel itself acts under (`pathauth_core::RESERVED_NAMES`, host
/// tested). Asked wherever a NEW account is made, never by the store's parser: an account that already carries such a
/// name keeps logging in (its principal is `user:<name>#<uid>`, which matches none of them).
pub fn reserved_name(n: &[u8]) -> bool {
    pathauth_core::reserved_name(n)
}

/// The credential digest for a row, by the row's own `kdf`: the legacy v1 `sha256(salt || password)`
/// (one compression per guess — the whole of what B157 gap (1) measured) or PBKDF2-HMAC-SHA256 at the
/// row's own `iters` (`hash::pbkdf2_hmac_sha256`, `2 * iters` compressions). A row's cost is the
/// row's, so a credential hashed on the rMBP verifies at the rMBP's count on any box.
fn password_hash(rec: &UserRec, password: &[u8]) -> [u8; HASH_LEN] {
    if rec.kdf == KDF_PBKDF2 {
        let mut out = [0u8; HASH_LEN];
        crate::hash::pbkdf2_hmac_sha256(password, &rec.salt, rec.iters, &mut out);
        out
    } else {
        let mut h = crate::hash::Sha256::new();
        h.update(&rec.salt);
        h.update(password);
        h.finalize()
    }
}

/// The salt for a new row. Until SECLOGIN M5 lands an entropy source this is the v1 recipe —
/// uniqueness, not secrecy (two users with one password do not share a hash; no precomputed table
/// applies). M5 replaces the body with `rand::fill` and names its source on the wire.
fn new_salt(name: &[u8], seq: u16) -> [u8; SALT_LEN] {
    // SECLOGIN M5: 32 bytes from the entropy source (`rand::fill`, which says its source on the wire
    // once per boot), folded with the cycle counter, the name and the store's seq — so even on the
    // jitter path two rows can never share a salt, and on a hardware path the salt is unpredictable.
    let mut r = [0u8; 32];
    let _ = crate::rand::fill(&mut r);
    let mut sh = crate::hash::Sha256::new();
    sh.update(&r);
    sh.update(&crate::arch::now_cycles().to_le_bytes());
    sh.update(name);
    sh.update(&seq.to_le_bytes());
    let d = sh.finalize();
    let mut s = [0u8; SALT_LEN];
    s.copy_from_slice(&d[..SALT_LEN]);
    s
}

/// SECLOGIN M5: the first uid a FRESH store issues — `FIRST_UID` plus a random 24-bit base, so a
/// rebuilt credential file (a reformat, a refused image) is improbably rather than certainly reissuing
/// a uid an old owner row on a unafs volume still names (`multiuser.md` §2).
fn fresh_uid_base() -> u32 {
    let mut r = [0u8; 32];
    let _ = crate::rand::fill(&mut r);
    FIRST_UID + (u32::from_le_bytes([r[0], r[1], r[2], 0]) & 0x00FF_FFFF)
}

/// Constant-time equality over the two digests (a fold, never an early return).
fn digest_eq(a: &[u8; HASH_LEN], b: &[u8; HASH_LEN]) -> bool {
    let mut acc = 0u8;
    for i in 0..HASH_LEN {
        acc |= a[i] ^ b[i];
    }
    acc == 0
}

// =========================================================================================
// THE TABLE (RAM) + ITS IMAGE (pure)
// =========================================================================================

struct Table {
    loaded: bool,
    seq: u16,
    count: u8,
    /// SECLOGIN M2: the next uid to issue. Only ever increases; persisted in the v2 header.
    next_uid: u32,
    /// SECLOGIN M1: the PBKDF2 count calibrated on THIS boot (0 = not yet measured).
    kdf_iters: u32,
    rows: [UserRec; MAX_USERS],
}

static TABLE: Mutex<Table> = Mutex::new(Table {
    loaded: false,
    seq: 0,
    count: 0,
    next_uid: FIRST_UID,
    kdf_iters: 0,
    rows: [UserRec::EMPTY; MAX_USERS],
});

/// Why an image was refused. Every arm refuses the WHOLE image.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UsersError {
    BadMagic,
    BadVersion,
    BadHeaderCrc,
    BadRow,
    TooMany,
    Truncated,
    /// The name is not a valid user name (see [`name_ok`]).
    BadName,
    /// QUARRYPRINCIPAL C1 (SR10298): a new account may not take a name the kernel uses as a principal ([`reserved_name`]).
    Reserved,
    /// A user of that name already exists.
    Exists,
    /// The table is full.
    Full,
    /// No such user, or the credential did not verify. ONE arm on purpose: a login refusal never
    /// says which of the two it was.
    Refused,
    /// The volume could not be reached or written; the store did not change.
    Volume,
    /// CARDACCOUNTS (SR10438): another disk holds accounts: no first account is made.
    Elsewhere,
    /// F25 (SR10460): another disk is busy, so whether it holds accounts is not known yet.
    OtherBusy,
    /// SECLOGIN M1: the calibrated iteration count is below the floor; no credential is written.
    WeakKdf,
    /// SECLOGIN M2: the user is the open session's and cannot be deleted while logged in.
    InUse,
    /// Review 844881e79, condition 4 (SR10298): the machine's only administrator is not deleted.
    LastAdmin,
}

pub fn users_reason(e: UsersError) -> &'static str {
    match e {
        UsersError::BadMagic => "bad-magic",
        UsersError::BadVersion => "bad-version",
        UsersError::BadHeaderCrc => "bad-header-crc",
        UsersError::BadRow => "bad-row",
        UsersError::TooMany => "too-many",
        UsersError::Truncated => "truncated",
        UsersError::BadName => "bad-name",
        UsersError::Reserved => "reserved",
        UsersError::Exists => "exists",
        UsersError::Full => "full",
        UsersError::Refused => "refused",
        UsersError::Volume => "volume",
        UsersError::Elsewhere => "accounts-on-another-disk",
        UsersError::OtherBusy => "another-disk-busy",
        UsersError::WeakKdf => "weak-kdf",
        UsersError::InUse => "in-use",
        UsersError::LastAdmin => "last-admin",
    }
}

/// The parsed image: what `try_load` adopts and `flush` proves readable. `ver` is the version the
/// bytes carried (1 or 2) — a v1 image is returned ALREADY ADOPTED as v2 rows (uid = index + 1,
/// `kdf = KDF_LEGACY`, `next_uid = count + 1`), which is the migration rule of `multiuser.md` §3.2.
struct Parsed {
    /// F11 (SR10462): the half-made account the image also carries. It is not in `rows`: nobody can sign in as it, and it is not
    /// one of this store's accounts.
    half: Option<UserRec>,
    ver: u8,
    seq: u16,
    count: u8,
    next_uid: u32,
    rows: [UserRec; MAX_USERS],
}

fn serialize_into(seq: u16, next_uid: u32, rows: &[UserRec], out: &mut [u8]) -> usize {
    let need = USERS_HDR_LEN + USERS_ROW_LEN * rows.len();
    debug_assert!(out.len() >= need);
    out[..USERS_HDR_LEN].fill(0);
    out[0..8].copy_from_slice(&USERS_MAGIC);
    out[8] = USERS_VER;
    out[9] = rows.len() as u8;
    out[10..12].copy_from_slice(&seq.to_le_bytes());
    out[12..16].copy_from_slice(&next_uid.to_le_bytes()); out[16..24].copy_from_slice(&store_id().to_le_bytes()); // PATHAUTH3 R2.11 (SR10269): the store's id, inside the header crc
    let c = crc32(&out[..USERS_HDR_CRC_SPAN]);
    out[28..32].copy_from_slice(&c.to_le_bytes());
    let mut at = USERS_HDR_LEN;
    for r in rows {
        r.write(&mut out[at..at + USERS_ROW_LEN]);
        at += USERS_ROW_LEN;
    }
    at
}

fn parse_image(img: &[u8]) -> Result<Parsed, UsersError> {
    if img.len() < USERS_HDR_LEN_V1 {
        return Err(UsersError::Truncated);
    }
    if img[0..8] != USERS_MAGIC {
        return Err(UsersError::BadMagic);
    }
    let ver = img[8];
    let (hdr_len, crc_span, crc_at) = match ver {
        USERS_VER_V1 => (USERS_HDR_LEN_V1, USERS_HDR_CRC_SPAN_V1, USERS_HDR_CRC_SPAN_V1),
        USERS_VER => (USERS_HDR_LEN, USERS_HDR_CRC_SPAN, USERS_HDR_CRC_SPAN),
        _ => return Err(UsersError::BadVersion),
    };
    if img.len() < hdr_len {
        return Err(UsersError::Truncated);
    }
    let want = u32::from_le_bytes([img[crc_at], img[crc_at + 1], img[crc_at + 2], img[crc_at + 3]]);
    if crc32(&img[..crc_span]) != want {
        return Err(UsersError::BadHeaderCrc);
    }
    let count = img[9] as usize;
    if count > MAX_USERS {
        return Err(UsersError::TooMany);
    }
    if img.len() < hdr_len + USERS_ROW_LEN * count {
        return Err(UsersError::Truncated);
    }
    let seq = u16::from_le_bytes([img[10], img[11]]);
    let mut rows = [UserRec::EMPTY; MAX_USERS];
    let mut next_uid = if ver == USERS_VER { u32::from_le_bytes([img[12], img[13], img[14], img[15]]) } else { count as u32 + 1 };
    if next_uid == 0 {
        return Err(UsersError::BadRow);
    }
    for i in 0..count {
        let at = hdr_len + USERS_ROW_LEN * i;
        let b = &img[at..at + USERS_ROW_LEN];
        let r = if ver == USERS_VER { UserRec::read_v2(b) } else { UserRec::read_v1(b, i as u32 + 1) }.ok_or(UsersError::BadRow)?;
        // every uid is below the counter and unique — a row that violates either would let a uid be
        // reissued, which is the one thing the counter exists to refuse
        if r.uid == 0 || r.uid >= next_uid || (0..i).any(|j| rows[j].uid == r.uid) {
            return Err(UsersError::BadRow);
        }
        rows[i] = r;
    }
    if next_uid < FIRST_UID {
        next_uid = FIRST_UID;
    }
    let (mut half, mut kept) = (None, 0);
    for i in 0..count {
        if rows[i].half {
            half = Some(rows[i]);
        } else {
            rows[kept] = rows[i];
            kept += 1;
        }
    }
    rows[kept..].fill(UserRec::EMPTY);
    Ok(Parsed { half, ver, seq, count: kept as u8, next_uid, rows })
}

// =========================================================================================
// STORAGE — load once, swap on write
// =========================================================================================

fn map_fat(e: FatError) -> UsersError {
    match e {
        FatError::NotFound => UsersError::Volume,
        _ => UsersError::Volume,
    }
}

/// The whole of root-directory file `leaf` (bounded by the image size): `Ok(None)` ONLY when it is absent;
/// `Err(Unsupported)` when it is over-long or a directory (not an image of ours); any other `Err` is a read
/// error (Busy included) — BUSYKERNEL (SR10235): a read error is never "no accounts".
fn read_root_file(fs: &FatFs, leaf: &str) -> Result<Option<alloc::vec::Vec<u8>>, FatError> { if let Some(e) = acct_inject_fat() { return Err(e); } // BUSYACCOUNTS (SR10241): the witness's injection (witness builds only; file tail). LINE-NEUTRAL fold
    let de = match fs.locate_in_dir(0, leaf) {
        Ok((de, _, _)) => de,
        Err(FatError::NotFound) => return Ok(None),
        Err(e) => return Err(e),
    };
    if de.is_dir {
        return Err(FatError::Unsupported);
    }
    fs.read_whole(&de, USERS_IMAGE_MAX).map(Some).map_err(crate::fs::fat::whole_err)
}

/// Delete root-directory file `leaf` if it exists (absent is fine; a directory is refused).
fn delete_root_file(fs: &FatFs, leaf: &str) -> Result<(), UsersError> {
    match fs.locate_in_dir(0, leaf) {
        Ok((de, dl, doff)) => {
            if de.is_dir {
                return Err(UsersError::Volume);
            }
            fs.delete_located(dl, doff, de.first_cluster()).map(|_| ()).map_err(map_fat)
        }
        Err(FatError::NotFound) => Ok(()),
        Err(e) => Err(map_fat(e)),
    }
}

/// Create root-directory file `leaf` fresh (any prior one deleted first) with `data`.
fn write_root_file(fs: &FatFs, leaf: &str, data: &[u8]) -> Result<(), UsersError> {
    if fs.write_veto().is_some() {
        screen_notice(b"Storage read-only", b"changes were not saved"); return Err(UsersError::Volume);
    }
    delete_root_file(fs, leaf)?;
    let (_, l, o) = fs.create_in_dir(0, leaf, 0x20).map_err(map_fat)?;
    let (written, _, _) = fs.write_grow(0, 0, l, o, 0, data).map_err(map_fat)?;
    if written != data.len() {
        return Err(UsersError::Volume);
    }
    Ok(())
}

/// Adopt the on-disk store into RAM, once. `USERS.DAT` first; a parseable `USERS.NEW` with no live
/// leaf is the interrupted-swap recovery. A refused image starts EMPTY and says why. Returns
/// `false` while the EL0 FAT volume is not mountable yet (the caller retries next pass).
pub fn load_once() -> bool {
    acct_known() // BUSYACCOUNTS (SR10241): a pure query — only `service`, paced by the one `Deferred`, asks the store
}


// BUSYACCOUNTS (LEDGER SR10241) — why the load reads as it does (this block keeps the lines below where they were:
// panic Locations in this file are line-pinned, LINE-NEUTRAL):
// * a read error at mount, at the directory entry, at any chunk, a short read, an allocation refusal, an over-long
//   entry or an image `parse_image` refuses is NEVER an empty store: nothing is latched, `service` hands the answer to
//   the one `Deferred` (wholefile_core) and, past the busy budget or at once for a hard error, publishes the
//   Unreadable stage (no desktop, no first-user form, no account change; the safe screen);
// * only a store volume that is not there at all (`NotFat` / `NoDisk` at mount) keeps the R77 no-store rule;
// * the seat on a native root is read OUTSIDE `TABLE` (`seat_pass`, file tail), and only when the root decision is
//   settled (`bootdisk::root_settled`): a root walk that met busy, or an inconclusive native probe, is Waiting, never
//   the FAT copy;
// * `load_once` asks nothing: the 8 callers that used to read the store on demand now ask whether it is known.
// The FAT copy is latched as read (`loaded`) before the seat is asked; until the seat is known `acct_known()` is
// false, so `verify` refuses and every account change refuses (`flush` reads nothing under the lock).
// Wire (file tail): `[users] accounts UNREADABLE store=<fat|unafs> at=<..> reason=<..>`,
// `[users] accounts readable after <ms> ms (no reboot)`.
//
//
//
/// Publish the RAM table: write the temp, read it back and parse it, then swap it over the live
/// leaf. A failure anywhere leaves the previous live leaf in place and the RAM table as written.
/// Always writes v2 (`USERS_VER`): a v1 image adopted at load goes to disk as v2 at its first flush.
fn flush(t: &mut Table) -> Result<(), UsersError> {
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))] if FLUSH_FAIL.swap(false, core::sync::atomic::Ordering::AcqRel) { return Err(UsersError::Volume); } // PATHAUTH3 R2.10: the witness's forced flush failure
    let seat = seat_with(t); if seat == SEAT_UNKNOWN { return Err(UsersError::Volume); } if seat == SEAT_UNAFS { if !native_save_ok() { return Err(UsersError::Volume); } return flush_unafs(t); } // BUSYKERNEL (SR10235): an unseated native store (its leaf unreadable) is never written through the FAT body. BOOTFATSEAM (B453, R99): on a native root the store is /system/USERS.DAT; the FAT body below is the FAT-root boot's
    let fs = store_mount_write().map_err(|_| UsersError::Volume)?; // READSIDE4 D1 (SR10256): a FAT save only to the pinned rung's pinned volume (file tail)
    store_id_ready()?;
    let mut img = [0u8; USERS_IMAGE_MAX];
    t.seq = t.seq.wrapping_add(1);
    let n = serialize_into(t.seq, t.next_uid, &t.rows[..t.count as usize], &mut img);
    // 1. a fresh temp
    write_root_file(&fs, USERS_TMP_FILE, &img[..n])?;
    // 2. prove the new generation is readable on the medium before the old one goes
    let back = read_root_file(&fs, USERS_TMP_FILE).ok().flatten().ok_or(UsersError::Volume)?;
    if back[..] != img[..n] {
        return Err(UsersError::Volume);
    }
    let p = parse_image(&back)?;
    if p.seq != t.seq || p.count + p.half.is_some() as u8 != t.count || p.next_uid != t.next_uid {
        return Err(UsersError::Volume);
    }
    // 3. swap: one directory-slot rename window
    delete_root_file(&fs, USERS_FILE)?;
    fs.rename_entry(0, USERS_TMP_FILE, USERS_FILE).map_err(map_fat)?;
    Ok(())
}

// =========================================================================================
// THE API
// =========================================================================================

/// How many users exist. `0` is the create-first-user state the login screen shows.
pub fn count() -> usize {
    TABLE.lock().count as usize
}

/// LOGIN14: how many rows are NOT root's. Root's Log Out is refused while this is 0 — a screen with only
/// `root` on it has nobody to log in as, because root is reached by booting (R63) until the screen can
/// log root in (R64, owed).
pub fn user_count() -> usize {
    let t = TABLE.lock();
    (0..t.count as usize).filter(|&i| t.rows[i].name() != ROOT_NAME).count()
}

/// LOGIN14: `Some(true)` for a row whose password is not chosen yet (`KDF_UNSET`), `Some(false)` for a
/// row with a credential, `None` for no such row. The screen asks this BEFORE `verify` so a first login
/// goes to the set-password form instead of a denial.
pub fn password_unset(name: &[u8]) -> Option<bool> {
    let t = TABLE.lock();
    (0..t.count as usize).find(|&i| t.rows[i].name() == name).map(|i| t.rows[i].kdf == KDF_UNSET)
}

/// LOGIN14: write `password` as `name`'s credential (PBKDF2 at the calibrated count, a fresh salt) and
/// publish. The store does not decide WHO may: the set-password screen calls it only for an unset row
/// (`set_first_password`), the `passwd` verb for the session's own row or, from root, any row.
pub fn set_password(name: &[u8], password: &[u8]) -> Result<(), UsersError> {
    if name == ROOT_NAME {
        return Err(root_locked_refusal("set-password")); // FIRSTUSER (R100): root has no password to set
    }
    if password.is_empty() {
        return Err(UsersError::Refused);
    }
    // KVMLAT2 (B578): the KDF runs OUTSIDE `TABLE`. Flight image-26's KVM boot held this lock 357 ms
    // (`[lock] held-too-long name=users.rs:364 at=users.rs:667`, serial.log 760; `kdf_ms=271`, 773) across the
    // calibration and the PBKDF2 stretch, and every `TABLE` reader (the login screen's painter, `whoami`) waited
    // behind it. Now: snapshot the row, the store's `seq` and the calibrated count under the lock; drop it;
    // calibrate (first use this boot) and hash; re-take it and publish ONLY if `seq` is unchanged — every write
    // to the table goes through `flush`/`flush_unafs`, which advance `seq` before anything else, so an unchanged
    // `seq` proves no row moved, was added, deleted or re-keyed meanwhile. A changed `seq` re-reads and hashes
    // again (bounded: `SETPW_TRIES`), then refuses `Volume` rather than publish over a store it did not read.
    for _ in 0..SETPW_TRIES {
        let (i, saved, seq, cached) = {
            let t = TABLE.lock();
            if !t.loaded {
                return Err(UsersError::Volume);
            }
            let Some(i) = (0..t.count as usize).find(|&i| t.rows[i].name() == name) else {
                return Err(UsersError::Refused);
            };
            (i, t.rows[i], t.seq, t.kdf_iters)
        };
        let iters = if cached != 0 { cached } else { kdf_measure() };
        if iters < PBKDF2_ITERS_MIN {
            serial_println!("[users] kdf REFUSED iters={} floor={} (a credential is never written below the floor)", iters, PBKDF2_ITERS_MIN);
            return Err(UsersError::WeakKdf);
        }
        let first = saved.kdf == KDF_UNSET;
        let mut r = saved;
        r.salt = new_salt(name, seq);
        r.kdf = KDF_PBKDF2;
        r.iters = iters;
        r.hash = password_hash(&r, password);
        r.half = false; // F11 (SR10462): the same write that brings the password makes it an account
        let mut t = TABLE.lock();
        if t.kdf_iters == 0 {
            t.kdf_iters = iters; // the measurement this call made off the lock is the boot's count
        }
        if !t.loaded || t.seq != seq || i >= t.count as usize || t.rows[i].name() != name {
            serial_println!("[users] password set retry user={} seq={}->{} (KVMLAT2: the store moved while the KDF ran off the lock)", wire_name(name), seq, t.seq);
            continue;
        }
        t.rows[i] = r;
        return match flush(&mut t) {
            Ok(()) => {
                serial_println!("[users] password set user={} first={} (LOGIN14/R65: chosen at the keyboard, never on the line or the wire)", wire_name(name), first);
                Ok(())
            }
            Err(e) => {
                t.rows[i] = saved;
                Err(e)
            }
        };
    }
    Err(UsersError::Volume)
}
/// KVMLAT2 (B578): how many times `set_password` re-hashes when the store moved under its off-lock KDF.
const SETPW_TRIES: usize = 3;

/// LOGIN14: the set-password SCREEN's entry — refused unless the row's password is unset, so the screen
/// (which anyone at the glass can reach) can only ever CHOOSE a first password, never change one.
pub fn set_first_password(name: &[u8], password: &[u8]) -> Result<(), UsersError> {
    if password_unset(name) != Some(true) {
        return Err(UsersError::Refused);
    }
    set_password(name, password)
}

/// The `uid` of `name`, or `None`. SECLOGIN M2: this is the NON-RECYCLABLE identity both arches
/// compare (x86 in its u32 tables, aarch64 inside the `user:<name>#<uid>` principal string) — never
/// the row's index, which is storage and is reused after a delete. Until M2 it was `row + 1`.
pub fn id_of(name: &[u8]) -> Option<u32> {
    let t = TABLE.lock();
    (0..t.count as usize).find(|&i| t.rows[i].name() == name).map(|i| t.rows[i].uid)
}

/// Is `name` with this `uid` an administrator? `None`: the table is in use. For a system call, which runs masked and cannot
/// wait for a holder on its own core (LEDGER SR10299).
#[cfg(target_arch = "aarch64")]
pub fn is_admin(name: &[u8], uid: u32) -> Option<bool> {
    let t = TABLE.try_lock()?;
    Some((0..t.count as usize).any(|i| t.rows[i].name() == name && t.rows[i].uid == uid && t.rows[i].role == ROLE_ADMIN))
}

/// `/home/<name>` for an existing user, copied into `out`; the length written.
pub fn home_of(name: &[u8], out: &mut [u8; HOME_MAX]) -> Option<usize> {
    let t = TABLE.lock();
    let i = (0..t.count as usize).find(|&i| t.rows[i].name() == name)?;
    let h = t.rows[i].home();
    out[..h.len()].copy_from_slice(h);
    Some(h.len())
}

/// Create a user: validate the name, refuse a duplicate or a full table, salt + hash the
/// password, publish. The first user created on an empty store is the create-first-user path
/// the login screen drives; every later one is the same call. Returns the new row's `uid`.
///
/// SECLOGIN M1/M2: the row is written `kdf = KDF_PBKDF2` at the table's calibrated iteration count
/// (refused below the floor — a count that only applied here could be edited off the card, so the
/// parser refuses it too), and its `uid` comes from `next_uid`, which only ever increases.
pub fn create_user(name: &[u8], password: &[u8]) -> Result<u32, UsersError> {
    create_row(name, Some(password), false)
}

/// LOGIN14 (R65): a row with NO credential — `kdf = KDF_UNSET`, the password chosen at the first use
/// (`set_first_password`). `adduser <name>` and the boot's root row are the two callers.
pub fn create_user_unset(name: &[u8]) -> Result<u32, UsersError> {
    create_row(name, None, false)
}

fn create_row(name: &[u8], password: Option<&[u8]>, half: bool) -> Result<u32, UsersError> {
    if name == ROOT_NAME {
        return Err(root_locked_refusal("create")); // FIRSTUSER (R100): root is a principal, never a row
    }
    if !name_ok(name) {
        return Err(UsersError::BadName);
    }
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    let past = RESERVED_PAST.swap(false, core::sync::atomic::Ordering::AcqRel);
    #[cfg(not(all(feature = "witness", feature = "tests-at-boot")))]
    let past = false;
    if reserved_name(name) && !past {
        return Err(UsersError::Reserved);
    }
    if user_count() == 0 {
        accounts_elsewhere()?; // CARDACCOUNTS (SR10438): a disk that came after the form
    }
    let mut t = TABLE.lock();
    if !t.loaded || !acct_known() { // BUSYACCOUNTS (SR10241): no account change while the store is not known
        return Err(UsersError::Volume);
    }
    if (0..t.count as usize).any(|i| t.rows[i].name() == name) {
        return Err(UsersError::Exists);
    }
    if t.count as usize >= MAX_USERS || t.next_uid == u32::MAX {
        return Err(UsersError::Full);
    }
    let iters = if password.is_some() { calibrated_iters(&mut t) } else { 1 };
    if password.is_some() && iters < PBKDF2_ITERS_MIN {
        serial_println!("[users] kdf REFUSED iters={} floor={} (a credential is never written below the floor)", iters, PBKDF2_ITERS_MIN);
        return Err(UsersError::WeakKdf);
    }
    let mut r = UserRec::EMPTY;
    r.name_len = name.len() as u8;
    r.name[..name.len()].copy_from_slice(name);
    let mut home = [0u8; HOME_MAX];
    let hl = HOME_ROOT.len() + 1 + name.len();
    home[..HOME_ROOT.len()].copy_from_slice(HOME_ROOT.as_bytes());
    home[HOME_ROOT.len()] = b'/';
    home[HOME_ROOT.len() + 1..hl].copy_from_slice(name);
    r.home_len = hl as u8;
    r.home = home;
    r.salt = new_salt(name, t.seq);
    r.uid = t.next_uid;
    match password {
        Some(pw) => {
            r.kdf = KDF_PBKDF2;
            r.iters = iters;
            r.hash = password_hash(&r, pw);
        }
        None => {
            r.kdf = KDF_UNSET;
            r.iters = 1;
            r.half = half;
        }
    }
    let i = t.count as usize;
    t.rows[i] = r;
    t.count += 1;
    t.next_uid += 1;
    match flush(&mut t) {
        Ok(()) => Ok(r.uid),
        Err(e) => {
            // the publish failed: the store did not change, so neither does RAM
            t.rows[i] = UserRec::EMPTY;
            t.count -= 1;
            t.next_uid -= 1;
            Err(e)
        }
    }
}

/// Does `password` verify for `name`? One answer for "no such user" and "wrong password".
///
/// SECLOGIN M1 — CONSTANT-TIME END TO END. The row is COPIED out of the table and the lock dropped
/// before the KDF runs (a 250 ms stretch under `TABLE` would stall the login screen's own painter,
/// which reads `name_at` under the same lock). An UNKNOWN name runs the SAME KDF, at the table's
/// calibrated count, against a fixed dummy salt and a digest that cannot match — so the clock says
/// nothing about which names exist, which is the property LOGINFLOW's one-answer denial has on the
/// glass and on the wire and would otherwise lose through timing. `digest_eq` is a fold, never an
/// early return. A legacy (v1) row is one SHA-256 until it migrates; that reveals the row's VERSION,
/// not its password, and `login` migrates it at the next success.
pub fn verify(name: &[u8], password: &[u8]) -> bool {
    let (found, rec, iters) = {
        let mut t = TABLE.lock();
        let iters = calibrated_iters(&mut t);
        match (0..t.count as usize).find(|&i| t.rows[i].name() == name) {
            Some(i) if t.rows[i].kdf != KDF_UNSET && acct_known() => (true, t.rows[i], iters), // BUSYACCOUNTS (SR10241): a store not READ (a stale FAT copy under an unread native seat) is never a credential source
            _ => (false, UserRec::EMPTY, iters), // absent, or LOGIN14 unset: the same clock, the same answer
        }
    };
    let h = if found {
        password_hash(&rec, password)
    } else {
        let mut dummy = UserRec::EMPTY;
        dummy.kdf = KDF_PBKDF2;
        dummy.iters = iters;
        password_hash(&dummy, password)
    };
    // `found` is folded in AFTER the compare so the compare always runs.
    digest_eq(&h, &rec.hash) & found
}

/// Log in: verify, then open the session under `user:<name>` — the ONE principal every program
/// launched from now on is stamped with (`arch::syscall::session_login`). Refused means no change.
///
/// SECLOGIN M1: this is ALSO the migration point. `verify` is pure (it is what the screen asks first,
/// LOGINFLOW M2); a row still carrying the v1 credential (`kdf = KDF_LEGACY`) is re-hashed HERE, on the
/// one path that holds a verified password, and the file goes to disk as v2 through the same swap.
pub fn login(name: &[u8], password: &[u8]) -> Result<(), UsersError> {
    if !verify(name, password) {
        serial_println!("[users] login refused");
        return Err(UsersError::Refused);
    }
    open_verified(name, password)
}

/// [`login`]'s second half, for the caller that has just asked [`verify`] itself (the screen's worker, whose submit may have
/// been given up on in between). Never call it on a password nobody checked.
pub fn open_verified(name: &[u8], password: &[u8]) -> Result<(), UsersError> {
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    crate::arch::linuxabi::left_behind(); // SR10528: said, never waited for
    rehash_if_legacy(name, password);
    let id = id_of(name).ok_or(UsersError::Refused)?;
    let was = SESSION_UID.swap(0, core::sync::atomic::Ordering::AcqRel); if !arch_session_login(id, name) {
        SESSION_UID.store(was, core::sync::atomic::Ordering::Release); // refused: the session that was open stays
        return Err(UsersError::Refused);
    } SESSION_UID.store(id, core::sync::atomic::Ordering::Release); crate::fs::sysdisk::signed_in(); // HELDHOME (SR10305): see `session_uid`
    keyboot_save_later();
    crate::fs::volbind::on_login(&alloc::format!("user:{}#{}", core::str::from_utf8(name).unwrap_or("?"), id)); // PATHAUTH3 R2.2 (SR10269): every unbound medium is the new session's
    // M2: `/home/<name>` exists from the first login on — created here, on the EL0 FAT volume. A volume
    // that cannot take the write (read-only, vetoed) still opens the session: the home is owed, not the
    // login, and the witness line names the refusal.
    crate::fs::pathauth::home_unverified_set(Some(alloc::format!("user:{}#{}", core::str::from_utf8(name).unwrap_or("?"), id))); linux_begin_for(&alloc::format!("user:{}#{}", core::str::from_utf8(name).unwrap_or("?"), id)); /* review C6: the ended mark is lifted; review dfa26850e C2: only after the new unverified mark is set */ let home_unset = login_home(name, id).err(); if home_unset.is_none() { crate::fs::pathauth::home_unverified_set(None); } if let Some(e) = home_unset {
        serial_println!("[users] home=/home/{} NOT created reason={} volume={}", core::str::from_utf8(name).unwrap_or("?"), users_reason(e), store_mount().map(|f| f.volume_fingerprint().0).unwrap_or(0)); home_unverified_begin(name, id); // SECLOGIN M6: the serial, 0 when the volume itself could not be mounted. Review B2 (SR10269): the home is not granted by name this session
    }
    {
        let mut s = SESSION_LOCAL.lock();
        s.0[..name.len()].copy_from_slice(name);
        s.1 = name.len() as u8;
        s.2 = id; ROOT_LIVE.store(false, core::sync::atomic::Ordering::Release); SESSION_GEN.fetch_add(1, core::sync::atomic::Ordering::AcqRel); /* SESSIONGEN (B462): under SESSION_LOCAL */ // R63 (LOGIN13): a user session SUPERSEDES the root session — root is never re-entered this boot (there is no root row in the store; root is reached by booting). See `root_session`.
    }
    let mut nb = [0u8; NAME_MAX];
    nb[..name.len()].copy_from_slice(name);
    serial_println!(
        "[users] login ok user={} id={} principal=user:{}#{}",
        core::str::from_utf8(name).unwrap_or("?"),
        id,
        core::str::from_utf8(&nb[..name.len()]).unwrap_or("?"),
        id
    ); #[cfg(all(feature = "busreg", any(target_arch = "x86_64", feature = "aarch64_el0")))] crate::bus_route::end_prelogin_fulfillers(); // PREFSELF-RELAUNCH (B1158): a Principia or Holocron fulfiller launched before login (not a program of this session) is ENDED here, never re-stamped; its teardown releases its tags, so the session's own `prefs` / HOLOCRON.ELF register (bus_route.rs tail). LINE-NEUTRAL fold.
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))] crate::video::loginitems::post_login(); // PREFSUI (B389, R91): the user's login items launch after the desktop is built (`loginitems::service`)
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))] crate::fs::nameindex::post_login(); // NAMEINDEX (B432): a volume without the name index builds it as a login task (R93), never at boot (R80)
    #[cfg(feature = "lumen")] crate::keyring::ring_login(name, password); #[cfg(feature = "lumen")] crate::keyring::after_login(name); // RINGLOGIN (B465): the ring key is derived ONCE from the verified password and posted for HOLOCRON.ELF before it starts. HOLOCRON2 (B355): the secrets handler starts with the session when the user has a ring
    Ok(())
}

/// M2: make `/home/<name>` exist — on a native root through `ensure_home_native` (cfg `unafs`), else on `store_mount`'s
/// FAT volume, `HOME/` at the root and `<NAME>` inside it — idempotent. Returns `"created"` or `"exists"`. FAT carries
/// no owner attribute: a FAT home DIRECTORY has no ACL row (LEDGER SO35); the FILES a program creates inside it are
/// owned through the SYS_OPEN owner/grants rows exactly as any private create, and that is what the home ACL proof exercises.
pub fn ensure_home(name: &[u8]) -> Result<&'static str, UsersError> {
    #[cfg(feature = "unafs")] if let Some(v) = ensure_home_native(name) { return v; } // UNAFSX86 (B298): a UnaFS `/` owns /home; the FAT body below is the fallback
    let fs = store_mount_write().map_err(|_| UsersError::Volume)?; // READSIDE4 D1 (SR10256): every FAT write goes through the pin (file tail)
    let home_fc = match fs.locate_in_dir(0, "HOME") {
        Ok((de, _, _)) if de.is_dir => de.first_cluster(),
        Ok(_) => return Err(UsersError::Volume),
        Err(FatError::NotFound) => {
            if fs.write_veto().is_some() {
                return Err(UsersError::Volume);
            }
            fs.create_dir(0, "HOME").map_err(map_fat)?.0.first_cluster()
        }
        Err(e) => return Err(map_fat(e)),
    };
    let leaf = core::str::from_utf8(name).map_err(|_| UsersError::BadName)?;
    if !crate::fs::heldhome::move_settled(&fs, leaf) { return Err(UsersError::Volume); } // HELDHOME (SR10305): this home is half of an unfinished move
    let uid = id_of(name).ok_or(UsersError::Refused)?; // PATHAUTH3 R1c (SR10269): the home is bound to this uid
    let found = match fs.locate_in_dir(home_fc, leaf) {
        Ok((de, _, _)) if de.is_dir => fat_home_judge(&fs, home_fc, leaf, uid)?, // "exists" (kept / adopted) or "held" (parked)
        Ok(_) => return Err(UsersError::Volume),
        Err(FatError::NotFound) => { parked_home_refuse(&fs, home_fc, leaf, uid)?; "absent" } // review C8 (SR10269): no fresh home while this uid's home is parked
        Err(e) => return Err(map_fat(e)),
    };
    let verdict = match found {
        "exists" => "exists",
        held => {
            if fs.write_veto().is_some() {
                return Err(UsersError::Volume);
            }
            fs.create_dir(home_fc, leaf).map_err(map_fat)?;
            homeuid_write(&fs, leaf, uid)?; // the fresh home's record, before it is handed over
            if held == "held" { "held-fresh" } else { "created" }
        }
    };
    serial_println!("[users] home=/home/{} {} volume={:08x}", leaf, verdict, fs.volume_fingerprint().0); // SECLOGIN M6: the DEVICE (the FAT volume serial the formatter stamped), not the role — a flight capture tells the card from a stick without cross-reading the block registry
    Ok(verdict)
}

/// M2 fixture: the home ACL proof where the syscall layer exists (see [`arch_session_login`]);
/// `"unlinked"` on an image with no EL0 regime.
#[cfg(feature = "loginst")]
fn home_acl_proof(name: &[u8]) -> &'static str {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    {
        let mut p = [0u8; 32];
        let pre = b"HOME/";
        p[..5].copy_from_slice(pre);
        p[5..5 + name.len()].copy_from_slice(name);
        let tail = b"/NOTES.TXT";
        p[5 + name.len()..5 + name.len() + tail.len()].copy_from_slice(tail);
        let path = core::str::from_utf8(&p[..5 + name.len() + tail.len()]).unwrap_or("HOME/X/NOTES.TXT");
        return if crate::arch::syscall::home_acl_fixture(path) { "ok" } else { "FAIL" };
    }
    #[cfg(target_arch = "x86_64")]
    {
        let id = id_of(name).unwrap_or(0);
        return if crate::arch::syscall::home_acl_fixture(id) { "ok" } else { "FAIL" };
    }
    #[cfg(not(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "aarch64_el0"))))]
    {
        let _ = name;
        "unlinked"
    }
}

/// SO37 fixture: **the session epoch, proved by refusal**, where the syscall layer exists (the same
/// dispatch [`home_acl_proof`] uses and for the same reason — an image with no EL0 regime can launch no
/// program, so there is no stamp to strand and the leg is `"unlinked"`, not a pass). Called with the
/// session OPEN; the arch fixture closes it, re-opens it as the SAME user and leaves session 2 running,
/// which [`login_fixture`]'s own `logout()` then closes.
#[cfg(feature = "loginst")]
fn epoch_proof(name: &[u8]) -> &'static str {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    {
        let mut p = [0u8; 32];
        p[..5].copy_from_slice(b"HOME/");
        p[5..5 + name.len()].copy_from_slice(name);
        let tail = b"/EPOCH.TXT";
        p[5 + name.len()..5 + name.len() + tail.len()].copy_from_slice(tail);
        let path = core::str::from_utf8(&p[..5 + name.len() + tail.len()]).unwrap_or("HOME/X/EPOCH.TXT");
        let id = id_of(name).unwrap_or(0);
        return if crate::arch::syscall::session_epoch_fixture(path, id, name) { "ok" } else { "FAIL" };
    }
    #[cfg(target_arch = "x86_64")]
    {
        let id = id_of(name).unwrap_or(0);
        return if crate::arch::syscall::session_epoch_fixture(id, name) { "ok" } else { "FAIL" };
    }
    #[cfg(not(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "aarch64_el0"))))]
    {
        let _ = name;
        "unlinked"
    }
}

/// Log out: END the session's programs (SECLOGIN M3), close the session, and BURN THE EPOCH (SO37 — see
/// `arch::syscall::session_logout`), so any stamp from the closed session that somehow survived reads
/// ANONYMOUS from `slot_ppid_of` down. Returns `(ended, windows)`; the wire carries both.
pub fn logout() -> (usize, usize) {
    // SECLOGIN M3: the session's programs are ENDED first (windows closed, then killed through the close
    // box's own path), THEN the stamps — a program cannot outlive the session that started it.
    stop_jobs(); crate::fs::pathauth::logout_step(crate::fs::pathauth::Logout::Save, &mut |_| ()); /* the settings */ #[cfg(feature = "lumen")] crate::keyring::door_logout(); let root = root_session(); if root { ROOT_LIVE.store(false, core::sync::atomic::Ordering::Release); } let closing = crate::fs::pathauth::session_principal(); let (gone, left) = closing.as_deref().map_or((0, 0), linux_end_for); /* F57 (SR10509): while the session and its disks still stand, so their changed mapped pages are written */ let (mut ended, windows) = arch_session_logout(root); #[cfg(feature = "lumen")] crate::keyring::kdf_relogout(); /* MEMROOM (CONDITIONS-R3 6): the ring KDF's run goes back and is taken again here, the session's programs ended, before the login screen takes input */ SESSION_UID.store(0, core::sync::atomic::Ordering::Release); #[cfg(feature = "lumen")] crate::keyring::door_logout(); /* SR10297: a key posted just before the uid went */ if let Some(c) = closing.as_deref() { linux_over_for(c); crate::fs::volbind::on_logout(c); } ended += gone - left; linux_end_say(gone, left); if !crate::fs::sysdisk::signed_out() { screen_notice_kept(0, pathauth_core::DISK_UNFINISHED.title.as_bytes(), pathauth_core::DISK_UNFINISHED.text.as_bytes()); } // PATHAUTH3 R2.2 (SR10269): the closing session's media end (fixed disks go back to unbound, C3). LOGIN13 M3 (R63): the ROOT session's Log Out ends ROOT's programs (uid 0, the root epoch) by the same walk, and root does not come back this boot.
    {
        let mut s = SESSION_LOCAL.lock();
        s.1 = 0;
        s.2 = 0; SESSION_GEN.fetch_add(1, core::sync::atomic::Ordering::AcqRel); // SESSIONGEN (B462): under SESSION_LOCAL
    }
    // SO37 ON THE WIRE. The epoch printed is the one now LIVE, i.e. the one that has just been opened by
    // this logout — so `epoch=N` says "every stamp carrying N-1 or older is refused from here on", and a
    // boot's session boundaries are countable on serial with no fixture armed. This is the ONE string SO37
    // adds to a shipping (`login`, no `loginst`) image; the enforcement itself is pure control flow and
    // deliberately prints nothing on the SYS_OPEN path, which is hot.
    if root { serial_println!("[users] root session closed ended={} windows={} (R63: root's programs are ended; the next session is a user's, from the login screen)", ended, windows); } serial_println!("[users] logout epoch={} ended={} windows={} (SO37: stamps from the closed session are refused; M3: its programs are ended first)", arch_session_epoch(), ended, windows);
    crate::fs::pathauth::notice_over(b"File not saved"); // LNXZEROPAGE (SR10336): it names a file of the person who leaves
    crate::fs::openobj::reap(); crate::fs::pathauth::home_unverified_set(None); // PATHAUTH3 R2.5 (SR10269): orphans the ended programs held; review B2: the unverified mark ends with the session
    // Review 844881e79, condition 1 (SR10298): what the closed session left waiting to run goes with it.
    *PROMPT.lock() = PROMPT_IDLE;
    crate::fs::pathauth::logout_step(crate::fs::pathauth::Logout::Over, &mut |_| ()); // the shell's queue, the Dock's owed launches
    (ended, windows)
}

/// Whose session it is, as one number: 0 = none, 1 = root's, else the uid (never issued again) + 1. The journal's key.
pub fn session_key() -> u32 {
    if whoami(&mut [0u8; NAME_MAX]).is_some() || root_session() { session_uid().unwrap_or(0) + 1 } else { 0 }
}

/// The logged-in user's name, copied into `out`; `None` when no session is open.
pub fn whoami(out: &mut [u8; NAME_MAX]) -> Option<usize> {
    let s = SESSION_LOCAL.lock();
    let n = s.1 as usize;
    if n == 0 {
        return None;
    }
    out[..n].copy_from_slice(&s.0[..n]);
    Some(n)
}

/// The open session as THIS module records it: (name, name_len, id; len 0 = no session). The
/// login screen and `whoami` read here; the arch mirror below is the principal machinery's copy.
static SESSION_LOCAL: crate::drivers::masklock::MaskedMutex<([u8; NAME_MAX], u8, u32)> = crate::drivers::masklock::MaskedMutex::new(([0u8; NAME_MAX], 0, 0));

/// Mirror the session into the SESSION PRINCIPAL where the syscall layer exists: x86 always,
/// aarch64 under `aarch64_el0` (the cfg on `arch/aarch64/mod.rs`'s `pub mod syscall` — the Pi's
/// `baremetal`, the Orin's `tegra_el0`, QEMU's `virt_el0`). A plain aarch64 image has no EL0
/// regime, so no program can be launched under a principal there; the store, the credential and
/// the session record still work (that is what `test-arm` without `virt_el0` proves), and the
/// principal half is proven where a regime exists (`UNAOS_VIRT_EL0=1`, the boards, x86).
fn arch_session_login(id: u32, name: &[u8]) -> bool {
    #[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
    {
        return crate::arch::syscall::session_login(id, name);
    }
    #[cfg(not(any(target_arch = "x86_64", feature = "aarch64_el0")))]
    {
        let _ = (id, name);
        true
    }
}

/// SECLOGIN M3: `(ended, windows)` — the closing session's programs that were ended and the windows
/// they held; `(0, 0)` on an image with no EL0 regime, where nothing can have been launched.
fn arch_session_logout(root: bool) -> (usize, usize) { let _ = root; // LOGIN13 M3: `root` selects the ROOT session's programs (uid 0 in the root epoch) on x86; aarch64 stamps no epoch on a non-user program (`session_restamp` is a no-op with no session), so its root arm is OWED and it ends what it always ended.
    #[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
    {
        #[cfg(target_arch = "x86_64")] return crate::arch::syscall::session_logout_as(root); #[cfg(not(target_arch = "x86_64"))] return crate::arch::syscall::session_logout();
    }
    #[cfg(not(any(target_arch = "x86_64", feature = "aarch64_el0")))]
    (0, 0)
}

/// SO37: the LIVE session epoch where the syscall layer exists (see [`arch_session_login`]); `0` on an
/// image with no EL0 regime, where no program can be launched and so no stamp can be stranded.
fn arch_session_epoch() -> u64 {
    #[cfg(any(target_arch = "x86_64", feature = "aarch64_el0"))]
    {
        return crate::arch::syscall::session_epoch();
    }
    #[cfg(not(any(target_arch = "x86_64", feature = "aarch64_el0")))]
    0
}

/// Does this image carry the session principal (see [`arch_session_login`])? On the witness line.
const fn principal_linked() -> bool {
    cfg!(any(target_arch = "x86_64", feature = "aarch64_el0"))
}

// =========================================================================================
// THE SHELL VERBS — `login <name> <password>` / `logout`
// =========================================================================================

/// Serviced from `shell.rs`'s host arm. The password arrives on the typed line (the fixture-driving
/// path the M1 brief names); it is hashed in kernel RAM and never printed. The login SCREEN (M3)
/// is the human path and does not echo.
pub fn shell_verb(verb: &str, args: &[&str], console: &mut crate::console::Console) {
    match verb {
        "login" => {
            let (name, pw) = match (args.first(), args.get(1)) {
                (Some(n), Some(p)) => (*n, *p),
                _ => return console.println("usage: login <name> <password>"),
            };
            if !load_once() {
                return console.println("login: storage is not up (-ENODEV)");
            }
            // LOGIN13 M2 (R63): `login` no longer creates the first user on an empty store — `adduser` (root
            // only, password asked for) is the one way a user is made.
            // F68 (LEDGER SR10525): over an open session, that one is logged out first, as from the menu.
            let mut nb = [0u8; NAME_MAX];
            let over = (root_session() || whoami(&mut nb).is_some()) && verify(name.as_bytes(), pw.as_bytes());
            if over && log_out_to_screen(&mut nb).is_err() {
                return console.println("login: refused (the open session could not be logged out)");
            }
            let r = login(name.as_bytes(), pw.as_bytes());
            #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
            if over {
                crate::video::crystal::login::after_shell_login(r.is_ok());
            }
            match r {
                Ok(()) => console.println(&alloc::format!("logged in as {} (user:{})", name, name)),
                Err(_) => console.println("login: refused (-EACCES)"),
            }
        }
        "logout" => {
            // LOGIN13 M3 (R63): the ROOT session logs out too, and wherever the screen is built the screen
            // comes back — the SAME `reopen_after_logout` the crystal's Log Out row calls.
            let mut nb = [0u8; NAME_MAX];
            match log_out_to_screen(&mut nb) {
                Ok(n) => console.println(&alloc::format!("logged out {}", core::str::from_utf8(&nb[..n]).unwrap_or("?"))),
                Err("refused") => console.println("logout: refused — add a user first (`adduser <name>`): the login screen would have nobody to log in as"),
                Err(_) => console.println("logout: no session is open"),
            }
        }
        "adduser" => adduser_begin(args, console), // LOGIN13 M2 (R63) — root adds a user; see `adduser_begin`
        "passwd" => passwd_begin(args, console), "users" | "deluser" | "whoami" => usermgmt_verb(verb, args, console), "homes" => crate::shell::homes::homes(args, console), // USERMGMT (tail) — LOGIN14 (R65) — the prompt: a password, twice, never echoed
        _ => {}
    }
}

// =========================================================================================
// THE SCREEN'S ENTRY POINTS (M3) — what the key routes and the desktop ignition call
// =========================================================================================

/// M3: offer a key to the login screen; `true` = consumed (the screen is up). Gated where the screen is
/// built (the crystal's gate: x86 `wc`, aarch64 `desktop_firmware`); `false` elsewhere, so a route
/// compiled without a desktop is the pre-M3 route. Every route calls this BEFORE its serial echo.
pub fn screen_key(c: u8) -> bool {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        if crate::video::dialog::over_screen() { return crate::video::dialog::screen_key(c); } if !crate::video::crystal::login::is_open() && crate::video::dialog::key(c) { return true; } // DIALOG2 (B404): the login power row's confirm, over the screen, takes every key while up. DIALOG (B395): the alert's Return/Esc — only while it (or its owner app) holds focus; the login screen first
        return crate::video::crystal::login::consume_key(c);
    }
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        let _ = c;
        false
    }
}

/// SO36 + SO44 — **THE PRESS TWIN OF [`screen_key`], and the whole of the input gate.**
///
/// `true` = the press is the SCREEN's and no window arm may run. It answers `true` for EVERY press while
/// the screen is up — inside its rectangle and outside it alike — which is the sentence the whole fix is:
///
///  * **SO44 (Peter, on the glass): *"the login window appeared over the top of the gui and when i click
///    it it went away"*.** The screen's `wm` row is minted in the shell/desktop owner band (`login::OWNER`
///    = 0), which `wm::hit_test` never names — LOGINCLOSE measured that and read it as "no press can
///    reach the row", which was true and was the wrong consequence. A press that hits NOTHING does not
///    close the window; it lands on whatever is BENEATH, which both routers then raise and focus, and the
///    screen is left behind the desktop it no longer covers. LOGINBOOT measured the miss at the screen's
///    own centre: `[login] press-probe win=1 centre=(640,331) hit=0 verdict=NOBODY`.
///  * **SO36 (the furniture half): before a login the dock's tiles, the crystal and the window menu still
///    answer the pointer,** so a program could be launched under no principal from the login screen.
///
/// ONE statement closes both, because both are the same defect: the screen is a WINDOW THAT HAPPENS TO BE
/// ON TOP where it needed to be a MODAL BARRIER. Asked FIRST in `video::strip::press_route` — ahead of
/// winmenu, crystal and dock, and therefore ahead of every window arm in both routers — the barrier is
/// what the router consults before it consults anything else, and nothing below it runs at all: no tile
/// launches, no menu opens, no window is raised, nothing takes focus.
///
/// **The alternative was considered and REJECTED** (LOGINBOOT, and this executor agrees): special-casing
/// `owner_asid == 0` in `wm::hit_test` so the screen's row names itself. That hands the screen a control
/// cluster and a close box back — the exact defect LOGINCLOSE measured and belted — and it would gate only
/// the points inside the rectangle, leaving every press outside it to the dock. Modality is a property of
/// the ROUTER, not of the row.
///
/// Same gate as [`screen_key`] (x86 `wc`, aarch64 `desktop_firmware`): `false` where no desktop is built,
/// so a router compiled without a screen is the pre-SO36 router.
pub fn screen_press(x: i32, y: i32) -> bool {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        if crate::video::dialog::over_screen() { let _ = crate::video::dialog::press(x, y); return true; } if !crate::video::crystal::login::is_open() && crate::video::dialog::press(x, y) { return true; } // DIALOG2 (B404): over the screen the dialog answers its own presses and swallows the rest. DIALOG (B395): the alert's buttons, and the app-modal block on its owner's windows; the login screen first
        return crate::video::crystal::login::press_swallow(x, y);
    }
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        let _ = (x, y);
        false
    }
}

/// M3: the desktop boots to the login screen — called once at desktop ignition; a no-op where no
/// screen is built, and idempotent (the screen keeps its own once-latch).
pub fn screen_open_once() {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    crate::video::crystal::login::open_once();
}

/// SO43 — **THE IGNITION PREDICATE, and the whole of what SO43 was.** The desktop boots to the login
/// screen iff the DESKTOP EXISTS; the console's glyph ROUTE is read, reported, and deliberately not
/// consulted.
///
/// ## The defect this function is the shape of
///
/// LOGIN M3 put the open at four ignition sites, and two of them wrote the gate as
/// `if activate() { … }`. That return value is `fbcon::console_is_routed()` — a statement about where
/// the CONSOLE's glyphs land, not about whether a desktop came up — and on a board whose panel reads
/// 0 at the first call it is `false` on a boot whose desktop came up perfectly. The Orin printed
/// exactly that, every flight
/// (`docs/dev/evidence/orin28/render14-boot1-desktop-menubar.log`, `awk 'index($0,"[deskcascade]")'`):
///
/// ```text
/// [deskcascade] -> CASCADED windows=2 bar=1 owns_pixels=1 route=ROUTED activate=false
/// ```
///
/// `bar=1` — the desktop exists. `activate=false` — the gate said no. So the first thing anyone sees
/// on this machine was gated on a flag that is false exactly where it matters, and the x86 ladder
/// never caught it because there `activate()` is true.
///
/// ## Why BOTH facts are arguments
///
/// `console_routed` is taken, printed and thrown away on purpose. LAWS §5: *"say what the check
/// measures and what the decision needs; if those are different sentences, the gap is the error"* —
/// this seam is handed both sentences so the gap is a line on the wire and a leg in the fixture
/// (`video/login.rs`'s IGNITION leg drives the Orin's own tuple, `desktop_up=true
/// console_routed=false`, and reds the instant the rule consults the second term again). A seam that
/// silently took one argument could not be told from the defect it replaces.
///
/// `desktop_up` is the CALLER's readback of the one unconditional step of its own bring-up — the menu
/// bar — never a local it inferred from control flow, which is the same discipline
/// `desktop_firmware::activate` applies to `console_is_routed` itself.
///
/// Idempotent: the screen keeps its own once-latch, so a second ignition site on the same boot is a
/// swap and a return.
pub fn screen_open_at_ignition(desktop_up: bool, console_routed: bool) {
    serial_println!(
        "[login] ignition desktop_up={} console_routed={} -> {} (SO43: the screen is gated on the DESKTOP EXISTING, never on the console route — `activate()` returns `console_is_routed()` and reads false on a board whose desktop is fully up)",
        desktop_up,
        console_routed,
        if desktop_up { "OPEN" } else { "HELD" }
    );
    if desktop_up {
        screen_open_once();
    }
}

// =========================================================================================
// SERVICE + FIXTURE
// =========================================================================================

static SERVICED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// LOGINORDER (rmbp-ledger B206; B189 finding 1) — the loginst chain is RUNNING: it opens the screen
/// (windowed and headless) and every press on the panel is the screen's while it does
/// (`press_swallow`), so a desktop press battery that overlaps it is swallowed and reads FAIL. Set for
/// the whole `Ok(())` arm of [`service`], cleared at its end.
#[cfg(feature = "loginst")]
static LOGINST_LIVE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// LOGINORDER — `true` once the loginst chain has run to its end (or was never compiled). The x86
/// desktop press battery (`winx_launcher`'s click family) waits on this, bounded, before its first press.
/// Without `loginst` there is no chain and nothing to wait for. A store that never mounts leaves the
/// chain unrun and this `false` for the boot: the battery's bound, not this predicate, ends that wait.
pub fn loginst_settled() -> bool {
    #[cfg(feature = "loginst")]
    {
        return SERVICED.load(core::sync::atomic::Ordering::Acquire) && !LOGINST_LIVE.load(core::sync::atomic::Ordering::Acquire);
    }
    #[cfg(not(feature = "loginst"))]
    true
}

/// Called from the storage-ready passes in `main.rs` (beside `holocron::service`, for the same
/// reason: which pass a build reaches depends on its knobs). Loads the store once the root volume
/// answers, then runs the M1 fixture exactly once. Costs one relaxed load per pass thereafter.
pub fn service() {
    use core::sync::atomic::Ordering;
    if SERVICED.load(Ordering::Relaxed) {
        #[cfg(all(target_arch = "x86_64", feature = "login", not(feature = "loginst")))] { if RESOLVE_WAIT_T0.load(Ordering::Acquire) != 0 && resolve_wait_over() { resolve_tail(); crate::tests::source_done(crate::tests::SRC_LOGIN); } } return; // RESOLVEHANG2 (B531): a stage-resolve held for the console runs on the pass the console comes up (or the bound expires); `source_done` is the skipped `not(loginst)` tail line of the load arm below
    }
    // STORAGE FIRST: the same predicate `holocron::load_once` waits on; until it answers, this pass costs
    // one load and prints nothing. (The VFS mount table is deliberately NOT consulted here at all —
    // LEDGER SO33: `bootdisk::bind` caches its first survey for the boot, and an early call would latch
    // an EMPTY root for every later caller, the shell's own verbs included.)
    if store_ready() {
        #[cfg(feature = "witness")] usersready_fixture(); // LOGIN15: the pure predicate against the three shapes (rMBP, QEMU, none) and the OLD guard as the go-red — once, on the first ready pass.
    }
    seat_service(); // READSIDE3 (SR10256): THE decision is `wholefile_core::seat`; this pass feeds it and does what it says (file tail)
}

/// RESOLVEHANG2 (B531): when the stage-resolve wait for the console began (0 = none). READSIDE3 (SR10256): the 4096-refusal bound that stood beside it is gone (the seat machine decides).
static RESOLVE_WAIT_T0: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0); #[cfg(all(target_arch = "x86_64", feature = "login", not(feature = "loginst")))] const RESOLVE_WAIT_MS: u64 = 8000; pub fn resolve_waiting() -> bool { RESOLVE_WAIT_T0.load(core::sync::atomic::Ordering::Acquire) != 0 } #[cfg(all(target_arch = "x86_64", feature = "login", not(feature = "loginst")))] fn resolve_wait_over() -> bool { use core::sync::atomic::Ordering::{Acquire, Release}; let now = crate::arch::ms().max(1); let t0 = match RESOLVE_WAIT_T0.load(Acquire) { 0 => { RESOLVE_WAIT_T0.store(now, Release); now } t => t }; let up = crate::drivers::xhci::ftdi::is_live(); if !up && now.saturating_sub(t0) < RESOLVE_WAIT_MS { return false; } RESOLVE_WAIT_T0.store(0, Release); serial_println!("[boot] step=stage-resolve waited_ms={} for=console console={} bound_ms={}", now.saturating_sub(t0), if up { "up" } else { "absent" }, RESOLVE_WAIT_MS); true } fn resolve_tail() { let st = crate::fs::bootstep::begin("stage-resolve", "Resolving the session"); stage_resolve("store-loaded"); st.end(stage_name()); crate::fs::bootstep::open("first-screen", "Preparing the screen"); } // RESOLVEHANG2 (B531): `RESOLVE_WAIT_T0` = when the wait began (0 = none); `resolve_waiting` holds the splash's 5 s bound (splash.rs `hold_service`); `resolve_tail` is the load arm's stage-resolve block, moved verbatim

/// LOGIN fixture (`loginst` — a BOOT-TIME WRITE: user `una` with a KNOWN password) — the one QEMU-hosted proof the executor brief names for this milestone:
/// create a user, verify ok, wrong password refused, login opens the session under `user:<name>`,
/// logout closes it. Prints ONE verdict line; the `-> FAIL —` form is a `scan_serial_faults`
/// forbid, so a red run reds the leg with no spec needed. Idempotent across boots that share a
/// card: an existing `una` is re-used (`create=exists`), and the record's own hash is what verifies.
#[cfg(feature = "loginst")]
pub fn login_fixture() {
    const NAME: &[u8] = b"una";
    const PW: &[u8] = b"correct-horse";
    let vol = "el0-fat";
    let create = match create_user(NAME, PW) {
        Ok(_) => "ok",
        Err(UsersError::Exists) => "exists",
        Err(e) => {
            serial_println!(":: LOGIN: users+session -> FAIL — create_user reason={} volume={} ::", users_reason(e), vol);
            return;
        }
    };
    let verify_ok = verify(NAME, PW);
    let wrong_refused = !verify(NAME, b"wrong-horse");
    let wrong_login_refused = login(NAME, b"wrong-horse").is_err();
    let mut nb = [0u8; NAME_MAX];
    let none_before = whoami(&mut nb).is_none();
    let login_ok = login(NAME, PW).is_ok();
    let principal_ok = matches!(whoami(&mut nb), Some(n) if &nb[..n] == NAME);
    let home = match ensure_home(NAME) { Ok(v) => v, Err(_) => "FAIL" };
    let acl = home_acl_proof(NAME);
    // SO37 — runs HERE, with the session open, because the whole claim is about what a Log Out does to a
    // stamp taken before it. It leaves a NEW session open under the same name; the `logout()` below
    // closes it, so `none_after` reads exactly as it did before this leg existed.
    let epoch = epoch_proof(NAME);
    let _ = logout();
    let none_after = whoami(&mut nb).is_none();
    let all = verify_ok && wrong_refused && wrong_login_refused && none_before && login_ok && principal_ok && none_after && home != "FAIL" && acl != "FAIL" && epoch != "FAIL";
    if all {
        serial_println!(
            ":: LOGIN: users+session create={} verify=ok wrong=refused login=ok principal=user:una#{} linked={} home={} acl={} epoch={} logout=ok users={} volume={} -> PASS ::",
            create,
            id_of(NAME).unwrap_or(0),
            principal_linked(),
            home,
            acl,
            epoch,
            count(),
            vol
        );
    } else {
        serial_println!(
            ":: LOGIN: users+session -> FAIL — create={} verify={} wrong_refused={} wrong_login_refused={} none_before={} login={} principal={} none_after={} home={} acl={} epoch={} volume={} ::",
            create,
            verify_ok,
            wrong_refused,
            wrong_login_refused,
            none_before,
            login_ok,
            principal_ok,
            none_after,
            home,
            acl,
            epoch,
            vol
        );
    }
}

// =========================================================================================
// LOGINFLOW (M1) — THE TAIL APPEND, and the two reasons it is at the TAIL and knob-gated
// =========================================================================================
//
// `fs/mod.rs:106` declares this module UNCONDITIONALLY (`pub mod users;`), so unlike `video/login.rs`
// — which `video/crystal.rs`'s tail declares under `#[cfg(feature = "login")]` and which therefore
// does not exist knob-off at all — every line of this file is in a DEFAULT image. Two consequences,
// and both are rules rather than preferences (LAWS §5, rmbp-ledger PI5):
//
//  1. **TAIL, because a panic `Location` is a line number.** An insert anywhere above shifts the
//     `Location` of every panic site below it in this file, and `./arroyo knoboff login <baseline>`
//     compares the knob-OFF image BYTE FOR BYTE. Appending below the last item shifts nothing.
//  2. **`#[cfg(feature = "login")]`, because "unreferenced, so the linker drops it" is a claim about
//     an optimiser and not about the source.** Gated, the functions below are not COMPILED knob-off,
//     which is a fact the build reproduces on every host at every opt level.

/// LOGINFLOW M1 — **the store's own name-by-row accessor, so the login screen can SHOW who lives on
/// this machine.** The screen draws one row per user and a press on a row picks that name
/// (`video/login.rs`'s `Ctl::User`), which is the gesture that makes the name field optional for the
/// person who owns the machine — the Mac model, and the only reason a first-time user is not required
/// to remember a string they typed once.
///
/// Row order is the STORE's order (creation order, as `create_user` appends and `parse_image` reads
/// back), so the index on a `[login] press … control=user-row` line reads against `/USERS.DAT`
/// directly. Returns the length written into `out`, or `None` when `i` is past the end — never a
/// partially written buffer, and never the empty name a corrupt row would carry (`UserRec::read`
/// refuses those at parse time, so a row that is present is a row that is valid).
///
/// This is `home_of`'s shape with the lookup key inverted, and it takes the same one lock for the same
/// length of time. It is deliberately NOT a slice-returning accessor: `TABLE` is behind a `crate::sync::Mutex`
/// and a borrow of a row could not outlive the guard.
#[cfg(feature = "login")]
pub fn name_at(i: usize, out: &mut [u8; NAME_MAX]) -> Option<usize> {
    let t = TABLE.lock();
    if i >= t.count as usize {
        return None;
    }
    let n = t.rows[i].name();
    if n.is_empty() {
        return None;
    }
    out[..n.len()].copy_from_slice(n);
    Some(n.len())
}

/// LOGINFLOW M1 fixture seam (`loginst`) — **route a press through the REAL router this board boots
/// with, so the fixture proves the PATH and not merely the predicate.**
///
/// `video/strip.rs::login_press_fixture` (SESSGATE) proves that `press_route` refuses to route a press
/// while the screen is up. That is the BARRIER, and it is one frame below the thing a person actually
/// touches: the arch router. B121's lesson is exactly this distance — `winmenu::selftest` was green on
/// every x86 boot for months while the metal press was inert, because the fixture called `press_at`
/// directly and the ROUTER had no arm to reach it. So the login flow's control legs are driven from
/// the top:
///
///  * **x86** takes `wc_click_route_at(Button(1), x, y)`, the coordinate-taking entry `MENUDROP`'s own
///    fixture drives, which is the LIVE router — the session gate at `arch/x86_64/syscall.rs:7452` is
///    the first statement of its press edge and `press_swallow` is reached THROUGH it.
///  * **aarch64** has no coordinate-taking router entry: `wc_click_route` reads the pointer from
///    `click_pointer_pos()`, which a fixture cannot set without moving a real pointer. It is therefore
///    driven at `strip::press_route` — the WHOLE of that router's furniture call
///    (`arch/aarch64/syscall.rs:14326` is `if strip::press_route(x, y) { … return true; }`), one call
///    below the top and above every window arm. The difference is REPORTED on the verdict line as
///    `via=`, never smoothed over: a leg that drove a different seam than it claims is the defect this
///    function exists to avoid.
///
/// Returns what the router returned: `true` = consumed, and no window arm ran.
#[cfg(all(feature = "loginst", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
pub fn screen_press_via_router(x: i32, y: i32) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        // PRESS then RELEASE, `menudrop_selftest`'s own shape: this router holds ONE outstanding press
        // (`CLICK_PRESS_TARGET`) and a fixture that left one armed would hand the next real gesture a
        // stale target. The verdict is the PRESS edge's — the release is consumed and discarded, which
        // is what `CLICK_TARGET_DROP` (stored by the session gate itself) already asks for.
        let hit = crate::arch::x86_64::syscall::wc_click_route_at(crate::pal::Event::Button(1), x, y);
        let _ = crate::arch::x86_64::syscall::wc_click_route_at(crate::pal::Event::Button(0), x, y);
        hit
    }
    #[cfg(target_arch = "aarch64")]
    {
        crate::video::strip::press_route(x, y)
    }
}

/// The seam's own name on the wire — see [`screen_press_via_router`] for why the two arches differ and
/// why the difference is printed rather than hidden.
#[cfg(all(feature = "loginst", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
pub fn screen_press_route_name() -> &'static str {
    #[cfg(target_arch = "x86_64")]
    {
        "wc_click_route_at"
    }
    #[cfg(target_arch = "aarch64")]
    {
        "strip::press_route"
    }
}

// =========================================================================================
// SECLOGIN M1 (PWHARD) — THE STRETCH: calibration, migration, delete, and the LOGIN-HARD fixture
// =========================================================================================
//
// This module is declared under `#[cfg(feature = "login")]` (fs/mod.rs:105 — B157's "declared
// UNCONDITIONALLY" was off by one line, measured by 31 red aarch64 legs when M4 first referenced it
// from the unconditional resolver), so nothing here is in an image without the knob; within the LOGIN
// line nothing is knob-gated further (LAWS §5, 2026-09-22: security is not a knob; the proof is the
// replay and the fixture's go-red, never `knoboff`). Tail-appended so nothing above moves.

/// The PBKDF2 count for THIS boot, measured once: `PBKDF2_CAL_PROBE` iterations are timed with
/// `arch::ms()` and scaled to `PBKDF2_TARGET_MS`, then clamped to `[PBKDF2_ITERS_MIN, PBKDF2_ITERS_MAX]`.
/// A probe that reads 0 ms (a coarse clock, or a very fast box) is doubled until it reads at least
/// `PBKDF2_CAL_MIN_MS`, so the scale is never a division by a rounding error. Said once on the wire.
/// What the metal will read: the rMBP's Ivy Bridge runs this SHA-256 at roughly ten times QEMU TCG's
/// rate, so a QEMU boot that calibrates to N lands the rMBP near 10N for the same 250 ms — a row
/// created on one verifies at ITS count on the other (a QEMU-created row is ~25 ms on the rMBP; an
/// rMBP-created row is ~2.5 s on QEMU, which is why the lane creates its own).
fn calibrated_iters(t: &mut Table) -> u32 {
    if t.kdf_iters != 0 {
        return t.kdf_iters;
    }
    let iters = kdf_measure();
    t.kdf_iters = iters;
    iters
}
/// The calibration itself, with no lock held (KVMLAT2 B578: `set_password` measures off `TABLE`; the other
/// callers reach it through [`calibrated_iters`], unchanged). Said once per measurement on the wire.
fn kdf_measure() -> u32 {
    let mut probe = PBKDF2_CAL_PROBE;
    let mut ms;
    loop {
        let t0 = crate::arch::ms();
        let mut out = [0u8; HASH_LEN];
        crate::hash::pbkdf2_hmac_sha256(b"calibrate", &[0u8; SALT_LEN], probe, &mut out);
        ms = crate::arch::ms().saturating_sub(t0);
        if ms >= PBKDF2_CAL_MIN_MS || probe >= PBKDF2_ITERS_MAX / 2 {
            break;
        }
        probe *= 2;
    }
    let scaled = (probe as u64).saturating_mul(PBKDF2_TARGET_MS) / core::cmp::max(ms, 1);
    let iters = scaled.clamp(PBKDF2_ITERS_MIN as u64, PBKDF2_ITERS_MAX as u64) as u32;
    serial_println!("[users] kdf calibrated iters={} ms={} (probe={} took {} ms; target {} ms; floor {})", iters, PBKDF2_TARGET_MS, probe, ms, PBKDF2_TARGET_MS, PBKDF2_ITERS_MIN);
    iters
}
/// Iterations timed by the first calibration probe (doubled until the clock reads `PBKDF2_CAL_MIN_MS`).
const PBKDF2_CAL_PROBE: u32 = 2_000;
const PBKDF2_CAL_MIN_MS: u64 = 20;

/// Rows re-hashed v1 -> v2 on this boot, for the fixture's `migrated=` term.
static REHASHED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// SECLOGIN M1: the migration. Called by `login` AFTER `verify` succeeded, so `password` is known
/// good for `name`. A legacy row is re-hashed at the calibrated count and the whole file goes to disk
/// as v2; a v2 row is left alone. A flush failure leaves the RAM row as it was (still legacy), so the
/// next successful login tries again — nothing is half-migrated.
fn rehash_if_legacy(name: &[u8], password: &[u8]) {
    let mut t = TABLE.lock();
    let Some(i) = (0..t.count as usize).find(|&i| t.rows[i].name() == name) else { return };
    if t.rows[i].kdf != KDF_LEGACY {
        return;
    }
    let iters = calibrated_iters(&mut t);
    if iters < PBKDF2_ITERS_MIN {
        serial_println!("[users] kdf REFUSED iters={} floor={} (a credential is never written below the floor)", iters, PBKDF2_ITERS_MIN);
        return;
    }
    let old = t.rows[i];
    let t0 = crate::arch::ms();
    let mut r = old;
    r.kdf = KDF_PBKDF2;
    r.iters = iters;
    r.hash = password_hash(&r, password);
    let ms = crate::arch::ms().saturating_sub(t0);
    t.rows[i] = r;
    match flush(&mut t) {
        Ok(()) => {
            REHASHED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            serial_println!("[users] rehash user={} v1->v2 iters={} ms={}", core::str::from_utf8(name).unwrap_or("?"), iters, ms);
        }
        Err(e) => {
            t.rows[i] = old;
            serial_println!("[users] rehash user={} v1->v2 NOT written reason={} (row stays legacy; retried at the next login)", core::str::from_utf8(name).unwrap_or("?"), users_reason(e));
        }
    }
}

/// SECLOGIN M2: delete a user. Refused for the open session's own user (`InUse`) and for an unknown
/// name (`Refused`). The row's SLOT is compacted away and reused by the next create; the row's UID is
/// never reissued (`next_uid` does not move), which is the whole of `multiuser.md` §2. Published
/// through the same swap; a failed publish restores the RAM table.
pub fn delete_user(name: &[u8]) -> Result<u32, UsersError> { delete_user_as(name, None) } pub(super) fn delete_user_as(name: &[u8], only: Option<u32>) -> Result<u32, UsersError> { // HELDHOME (SR10305): `only` = this uid or nobody, asked under TABLE
    let mut nb = [0u8; NAME_MAX];
    if matches!(whoami(&mut nb), Some(n) if &nb[..n] == name) {
        return Err(UsersError::InUse);
    }
    let mut t = TABLE.lock();
    if !t.loaded || !acct_known() { // BUSYACCOUNTS (SR10241): no account change while the store is not known
        return Err(UsersError::Volume);
    }
    let Some(i) = (0..t.count as usize).find(|&i| t.rows[i].name() == name) else {
        return Err(UsersError::Refused);
    };
    if !pathauth_core::leaves_an_admin(t.rows[i].role == ROLE_ADMIN, admins_in(&t)) {
        return Err(UsersError::LastAdmin);
    }
    let saved = t.rows;
    let uid = t.rows[i].uid; if only.is_some_and(|u| u != uid) { return Err(UsersError::Refused); }
    // PATHAUTH3 R2.10 (SR10269): the FAT home and its record go FIRST (parked in place, under TABLE), so a later user
    // of the same name never inherits them; a failed flush puts both back.
    let native = seat_with(&mut t) == SEAT_UNAFS;
    let parked = if native { None } else { delete_park_home(name, uid)? };
    #[cfg(feature = "unafs")]
    let sealed = if native { delete_seal_home(name, uid)? } else { None }; // HELDHOME (SR10305): a home everyone could read is closed with its account
    #[cfg(not(feature = "unafs"))]
    let sealed: Option<()> = None;
    let n = t.count as usize;
    for j in i..n - 1 {
        t.rows[j] = t.rows[j + 1];
    }
    t.rows[n - 1] = UserRec::EMPTY;
    t.count -= 1;
    match flush(&mut t) {
        Ok(()) => {
            serial_println!("[users] delete user={} uid={} home={} (slot {} freed; uid never reissued, next_uid={})", core::str::from_utf8(name).unwrap_or("?"), uid, parked.as_ref().map_or("none", |p| p.parked.as_str()), i, t.next_uid);
            DELETED_HOME.store(if native && sealed.is_none() { 1 } else if sealed.is_some() || parked.is_some() { 2 } else { 0 }, core::sync::atomic::Ordering::Release); // HELDHOME (SR10305)
            Ok(uid)
        }
        Err(e) => {
            t.rows = saved;
            t.count += 1;
            if let Some(p) = parked.as_ref() {
                delete_unpark_home(p);
            }
            #[cfg(feature = "unafs")]
            if let Some(held) = sealed.as_ref() {
                delete_unseal_home(name, &held.0, held.1.as_deref());
            }
            serial_println!("[users] delete rolled-back name={}", core::str::from_utf8(name).unwrap_or("?"));
            Err(e)
        }
    }
}

/// The row's `(uid, kdf, iters)` for a fixture's own assertions; `None` for an unknown name.
#[cfg(feature = "loginst")]
pub fn row_facts(name: &[u8]) -> Option<(u32, u8, u32)> {
    let t = TABLE.lock();
    (0..t.count as usize).find(|&i| t.rows[i].name() == name).map(|i| (t.rows[i].uid, t.rows[i].kdf, t.rows[i].iters))
}

/// Fixture-only: create a row exactly as v1 wrote it (`KDF_LEGACY`, one SHA-256), so the migration
/// can be driven on a live store rather than argued from the parser. Same create path otherwise.
#[cfg(feature = "loginst")]
fn create_user_legacy(name: &[u8], password: &[u8]) -> Result<u32, UsersError> {
    if !name_ok(name) {
        return Err(UsersError::BadName);
    }
    let mut t = TABLE.lock();
    if !t.loaded || !acct_known() { // BUSYACCOUNTS (SR10241): no account change while the store is not known
        return Err(UsersError::Volume);
    }
    if (0..t.count as usize).any(|i| t.rows[i].name() == name) {
        return Err(UsersError::Exists);
    }
    if t.count as usize >= MAX_USERS || t.next_uid == u32::MAX {
        return Err(UsersError::Full);
    }
    let mut r = UserRec::EMPTY;
    r.name_len = name.len() as u8;
    r.name[..name.len()].copy_from_slice(name);
    let hl = HOME_ROOT.len() + 1 + name.len();
    r.home[..HOME_ROOT.len()].copy_from_slice(HOME_ROOT.as_bytes());
    r.home[HOME_ROOT.len()] = b'/';
    r.home[HOME_ROOT.len() + 1..hl].copy_from_slice(name);
    r.home_len = hl as u8;
    r.salt = new_salt(name, t.seq);
    r.uid = t.next_uid;
    r.kdf = KDF_LEGACY;
    r.iters = 1;
    r.hash = password_hash(&r, password);
    let i = t.count as usize;
    t.rows[i] = r;
    t.count += 1;
    t.next_uid += 1;
    match flush(&mut t) {
        Ok(()) => Ok(r.uid),
        Err(e) => {
            t.rows[i] = UserRec::EMPTY;
            t.count -= 1;
            t.next_uid -= 1;
            Err(e)
        }
    }
}

/// LOGIN-HARD (`loginst`) — PWHARD's proof on a live store: the known answers hold; a scratch user
/// written as a v1 row verifies through the legacy path; its next successful login MIGRATES it (the
/// `[users] rehash` line) and it verifies again as v2 at the calibrated count; a wrong password is
/// refused; the scratch user is deleted so the card is left as it was found. `ms=` is one v2 verify.
/// GO-RED: `calibrated_iters` mutated to answer 1 → `create_user` refuses `weak-kdf` and the wire
/// quotes `iters=1 floor=10000`; the LOGIN fixture above reds first (`create_user reason=weak-kdf`).
#[cfg(feature = "loginst")]
pub fn login_hard_fixture() {
    const NAME: &[u8] = b"hard1";
    const PW: &[u8] = b"stretch-me";
    let kat = crate::hash::pbkdf2_kat_ok();
    // a scratch row from a previous boot on a shared card is removed first, so the leg measures a
    // fresh v1 row every time rather than a v2 one it left behind
    let _ = delete_user(NAME);
    let legacy_created = create_user_legacy(NAME, PW).is_ok();
    let legacy_facts = row_facts(NAME);
    let legacy_verify = verify(NAME, PW);
    let wrong_refused = !verify(NAME, b"wrong-horse");
    let before = REHASHED.load(core::sync::atomic::Ordering::Relaxed);
    let login_ok = login(NAME, PW).is_ok();
    let _ = logout();
    let migrated = REHASHED.load(core::sync::atomic::Ordering::Relaxed) - before;
    let v2_facts = row_facts(NAME);
    let t0 = crate::arch::ms();
    let migrated_verify = verify(NAME, PW);
    let ms = crate::arch::ms().saturating_sub(t0);
    let wrong_after = !verify(NAME, b"wrong-horse");
    let unknown_refused = !verify(b"nobody", PW);
    let deleted = delete_user(NAME).is_ok();
    let iters = TABLE.lock().kdf_iters;
    let v2_rows = { let t = TABLE.lock(); (0..t.count as usize).filter(|&i| t.rows[i].kdf == KDF_PBKDF2).count() };
    let legacy_was_v1 = matches!(legacy_facts, Some((_, KDF_LEGACY, 1)));
    let now_v2 = matches!(v2_facts, Some((_, KDF_PBKDF2, n)) if n == iters && n >= PBKDF2_ITERS_MIN);
    let ok = kat && legacy_created && legacy_was_v1 && legacy_verify && wrong_refused && login_ok && migrated == 1 && now_v2 && migrated_verify && wrong_after && unknown_refused && deleted && iters >= PBKDF2_ITERS_MIN;
    if ok {
        serial_println!(":: LOGIN-HARD: kat=ok iters={} ms={} v2_rows={} migrated={} legacy_verify=ok migrated_verify=ok wrong=refused unknown=refused floor={} -> PASS ::", iters, ms, v2_rows, migrated, PBKDF2_ITERS_MIN);
    } else {
        serial_println!(":: LOGIN-HARD: -> FAIL — kat={} legacy_created={} legacy_was_v1={} legacy_verify={} wrong_refused={} login_ok={} migrated={} now_v2={} migrated_verify={} wrong_after={} unknown_refused={} deleted={} iters={} floor={} ::", kat, legacy_created, legacy_was_v1, legacy_verify, wrong_refused, login_ok, migrated, now_v2, migrated_verify, wrong_after, unknown_refused, deleted, iters, PBKDF2_ITERS_MIN);
    }
}

/// The row's storage slot (its index in the table) for a fixture's `slot_reused=` term.
#[cfg(feature = "loginst")]
fn slot_of(name: &[u8]) -> Option<usize> {
    let t = TABLE.lock();
    (0..t.count as usize).find(|&i| t.rows[i].name() == name)
}

/// LOGIN-IDENT (`loginst`) — SECLOGIN M2, THE IDENTITY RULE ON A LIVE STORE, both arches through one
/// call. Create A; delete A; create B (which lands in A's freed SLOT, measured, and gets a NEW uid);
/// create A again (a newer uid still). Then the arch half puts A's first uid on an owned row and asks
/// the ACL about B and about the second A: both refused, the owner admitted. GO-RED: `create_user`'s
/// `r.uid = t.next_uid` mutated to `i as u32 + 1` (v1's rule) → B is issued A's number and
/// `same_slot_refused=false -> FAIL` on BOTH arches from one mutation. Leaves the store as found.
#[cfg(feature = "loginst")]
pub fn login_ident_fixture() {
    const A: &[u8] = b"identa";
    const B: &[u8] = b"identb";
    const PW: &[u8] = b"ident-pw";
    let _ = delete_user(A);
    let _ = delete_user(B);
    let uid_a = create_user(A, PW).unwrap_or(0);
    let slot_a = slot_of(A);
    let deleted_a = delete_user(A).is_ok();
    let uid_b = create_user(B, PW).unwrap_or(0);
    let slot_b = slot_of(B);
    let uid_a2 = create_user(A, PW).unwrap_or(0);
    let slot_reused = slot_a.is_some() && slot_a == slot_b;
    let uids_distinct = uid_a != 0 && uid_b != 0 && uid_a2 != 0 && uid_a != uid_b && uid_b != uid_a2 && uid_a != uid_a2;
    let (owner_ok, same_slot_refused, same_name_refused) = ident_arch(uid_a, uid_b, uid_a2);
    let cleaned = delete_user(A).is_ok() && delete_user(B).is_ok();
    let ok = deleted_a && slot_reused && uids_distinct && owner_ok && same_slot_refused && same_name_refused && cleaned;
    if ok {
        serial_println!(":: LOGIN-IDENT: a_uid={} b_uid={} a2_uid={} slot_reused=true owner_ok=true same_slot_refused=true same_name_refused=true reason=recycled-id -> PASS ::", uid_a, uid_b, uid_a2);
    } else {
        serial_println!(":: LOGIN-IDENT: -> FAIL — a_uid={} b_uid={} a2_uid={} deleted_a={} slot_a={:?} slot_b={:?} slot_reused={} uids_distinct={} owner_ok={} same_slot_refused={} same_name_refused={} cleaned={} ::", uid_a, uid_b, uid_a2, deleted_a, slot_a, slot_b, slot_reused, uids_distinct, owner_ok, same_slot_refused, same_name_refused, cleaned);
    }
}

/// The arch half of [`login_ident_fixture`] where an ACL exists; `(true, true, true)` with a printed
/// `unlinked` where no EL0 regime is built (the same dispatch `home_acl_proof` uses).
#[cfg(feature = "loginst")]
fn ident_arch(uid_a: u32, uid_b: u32, uid_a2: u32) -> (bool, bool, bool) {
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    {
        return crate::arch::syscall::ident_fixture("HOME/IDENT.TXT", b"identa", uid_a, b"identb", uid_b, uid_a2);
    }
    #[cfg(target_arch = "x86_64")]
    {
        return crate::arch::syscall::ident_fixture(uid_a, uid_b, uid_a2);
    }
    #[cfg(not(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "aarch64_el0"))))]
    {
        let _ = (uid_a, uid_b, uid_a2);
        serial_println!("[users] ident: unlinked (no EL0 regime in this image)");
        (true, true, true)
    }
}

/// LOGIN-END (`loginst`) — SECLOGIN M3, on the x86 lane: open a session, launch `STAT.ELF` under it
/// through the desktop's own launcher, Log Out through the real `logout`, and prove the pid is gone
/// from the process table and the slot holds no window — `ended=1 windows>=1 pid_gone=true
/// window_gone=true`. A launch that could not happen is a SKIP with its reason, never a PASS.
/// GO-RED: `session_end_processes` mutated to skip the kill → `ended=0 pid_gone=false -> FAIL`.
#[cfg(feature = "loginst")]
pub fn login_end_fixture() {
    #[cfg(target_arch = "x86_64")]
    {
        if login(b"una", b"correct-horse").is_err() {
            serial_println!(":: LOGIN-END: -> FAIL — session did not open ::");
            return;
        }
        let (pid, wb, ended, windows, pid_gone, window_gone, why) = crate::arch::syscall::session_end_fixture();
        if pid == 0 {
            let _ = logout();
            serial_println!(":: LOGIN-END: launch -> SKIPPED reason={} (no program to end on this medium) ::", why);
            return;
        }
        let ok = ended == 1 && windows >= 1 && wb >= 1 && pid_gone && window_gone;
        serial_println!(":: LOGIN-END: pid={} stamp={} windows_before={} ended={} windows={} pid_gone={} window_gone={} -> {} ::", pid, why, wb, ended, windows, pid_gone, window_gone, if ok { "PASS" } else { "FAIL —" });
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        serial_println!("[users] session-end fixture: x86 lane only (the aarch64 walk is compiled by the arm-virt-el0 leg and runs on every Log Out)");
    }
}

/// SECLOGIN M4: is `leaf` one of the kernel-owned credential leaves (`USERS.DAT`, `USERS.NEW`)?
/// Case-insensitive, because FAT's own lookup is (`DirEntry::eq_name`), so no spelling slips past.
/// The users service never asks this — it reads through `locate_in_dir(0, leaf)`, not the EL0
/// resolver — which is what "kernel-owned" means: reachable by the kernel's own path, by no program's.
pub fn kernel_owned_leaf(leaf: &str) -> bool {
    leaf.eq_ignore_ascii_case(USERS_FILE) || leaf.eq_ignore_ascii_case(USERS_TMP_FILE)
}

/// LOGIN-KOWN (`loginst`) — SECLOGIN M4. The predicate is asserted (both leaves, both cases, a
/// near-miss refused), and then the REAL resolver is asked: on aarch64 through `open_locate` (the
/// guarded seam every `sys_open` walks) and the answer is a verdict; on x86 through
/// `fs::vfs::el0_locate` DIRECTLY, the shared resolver the storage task's `resolve_path` calls, whose
/// guard VFSOWNED landed (B181, `multiuser.md` §6) and LOGIN13 M4 typed (`El0LocateError::KernelOwned`,
/// `-EACCES` through the storage task) — so x86 now has a VERDICT too, `:: LOGIN-KOWN:`, which passes
/// only when BOTH leaves come back as that variant (a refusal for any other reason is not this one).
#[cfg(feature = "loginst")]
pub fn login_kown_fixture() {
    let pred = kernel_owned_leaf("USERS.DAT") && kernel_owned_leaf("users.dat") && kernel_owned_leaf("USERS.NEW") && kernel_owned_leaf("Users.New") && !kernel_owned_leaf("USERS.TXT") && !kernel_owned_leaf("HELLO.BIN");
    #[cfg(all(target_arch = "aarch64", feature = "aarch64_el0"))]
    {
        let e1 = crate::arch::syscall::kernel_owned_probe("USERS.DAT");
        let e2 = crate::arch::syscall::kernel_owned_probe("/USERS.NEW");
        let refused = e1 < 0 && e2 < 0;
        serial_println!(":: LOGIN-KOWN: pred={} resolver={} errno={},{} reason=kernel-owned -> {} ::", if pred { "ok" } else { "FAIL" }, if refused { "refused" } else { "OPENED" }, e1, e2, if pred && refused { "PASS" } else { "FAIL —" });
    }
    #[cfg(target_arch = "x86_64")]
    {
        let probe = |fs: &crate::fs::fat::FatFs, path: &str| -> &'static str {
            let mut c = false;
            match crate::fs::vfs::el0_locate(fs, path, false, &mut c) {
                Ok(_) => "OPENED",
                Err(crate::fs::vfs::El0LocateError::KernelOwned) => "KernelOwned",
                Err(_) => "OTHER",
            }
        };
        let (e1, e2) = match store_mount() {
            Ok(fs) => (probe(&fs, "USERS.DAT"), probe(&fs, "/USERS.NEW")),
            Err(_) => ("no-volume", "no-volume"),
        };
        let resolver = if e1 == "OPENED" || e2 == "OPENED" { "OPENED" } else if e1 == "no-volume" { "no-volume" } else { "refused" };
        serial_println!("[users] kernel-owned pred={} resolver={} (x86: `fs::vfs::el0_locate` refuses the credential file — VFSOWNED's guard, typed `El0LocateError::KernelOwned` since LOGIN13 M4, `-EACCES` through the storage task)", if pred { "ok" } else { "FAIL" }, resolver);
        let typed = e1 == "KernelOwned" && e2 == "KernelOwned";
        serial_println!(":: LOGIN-KOWN: pred={} resolver={} err={},{} reason=kernel-owned -> {} ::", if pred { "ok" } else { "FAIL" }, resolver, e1, e2, if pred && typed { "PASS" } else { "FAIL —" });
    }
    #[cfg(not(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "aarch64_el0"))))]
    {
        serial_println!("[users] kernel-owned pred={} resolver=unlinked", if pred { "ok" } else { "FAIL" });
    }
}

/// LOGIN-RAND (`loginst`) — SECLOGIN M5. Two draws differ and neither is all-zero; the source is
/// named and matches what the probe said; two rows' salts differ (`una` and a scratch row). GO-RED:
/// `rand::jitter_fill` mutated to a constant → `distinct=false -> FAIL` (the QEMU lane runs
/// `-cpu qemu64,+x2apic`, no RDRAND, so the mutation bites there); the SOURCE FLIP is measured with
/// the builder's existing `UNAOS_CPU=qemu64,+x2apic,+rdrand` override — `source=rdrand`, no new knob.
#[cfg(feature = "loginst")]
pub fn login_rand_fixture() {
    let mut a = [0u8; 32];
    let mut b = [0u8; 32];
    let sa = crate::rand::fill(&mut a);
    let sb = crate::rand::fill(&mut b);
    let distinct = a != b;
    let nonzero = a.iter().any(|&x| x != 0) && b.iter().any(|&x| x != 0);
    let same_source = sa == sb && sa == crate::rand::source();
    const SCRATCH: &[u8] = b"randx";
    let _ = delete_user(SCRATCH);
    let salts_differ = create_user(SCRATCH, b"salt-pw").is_ok() && {
        let t = TABLE.lock();
        let una = (0..t.count as usize).find(|&i| t.rows[i].name() == b"una").map(|i| t.rows[i].salt);
        let sx = (0..t.count as usize).find(|&i| t.rows[i].name() == SCRATCH).map(|i| t.rows[i].salt);
        matches!((una, sx), (Some(u), Some(x)) if u != x)
    };
    let cleaned = delete_user(SCRATCH).is_ok();
    let ok = distinct && nonzero && same_source && salts_differ && cleaned;
    serial_println!(":: LOGIN-RAND: source={} distinct={} nonzero={} same_source={} salts_differ={} draws={} epoch_bits=64 -> {} ::", sa.name(), distinct, nonzero, same_source, salts_differ, crate::rand::draws(), if ok { "PASS" } else { "FAIL —" });
}

/// ARMUSERS (rmbp-ledger B188) — has [`service`] latched for this boot (the store loaded and, under
/// `loginst`, the fixture chain ran; or the bound of mount refusals was reached and said so)? The
/// aarch64 virt GICv3 path polls its own bounded storage pass until this answers `true`, because that
/// path diverges into the CAPSTONE terminus before any main loop exists to keep calling `service`
/// (`main.rs::virt_users_pass`). One relaxed load; tail append, so no `Location` above moves.
pub fn serviced() -> bool {
    SERVICED.load(core::sync::atomic::Ordering::Relaxed)
}

// =========================================================================================
// LOGIN13 (rmbp-ledger B189, R63) — THE ROOT SESSION, AND A BOOT THAT OPENS NO SCREEN
// =========================================================================================
//
// R63 (Peter, flight 12 on the glass): *"for boot 13 lets boot into root like we have been i will add
// my user and log out then log into the user account"*. Flight 12 booted a `login` image and the screen
// opened at 8.4 s as a WINDOW over the live desktop (`[login] screen open window=2 box=1330x764 at
// (775,345)`) and never had the keyboard. R63's shape: the machine boots to the ROOT desktop as every
// flight before it did, the person adds a user from that session (`adduser`), and Log Out closes the
// root session and puts the screen up over nothing.
//
// WHAT "ROOT" IS IN THIS CODE, named rather than invented. Before this arc the boot's session had no
// name: `SESSION_LOCAL.1 == 0` here, `SESSION_USER == 0` on x86 (`arch/x86_64/syscall.rs`, "0 = no
// session"), `PrincipalRecord::NONE` on aarch64 — the "anonymous / pre-login world" the SO37 comments
// describe. Every program launched in it is stamped uid 0, which the ACL treats as anonymous (no
// by-user admission: `owned_user_ok`'s `u != 0` guard). R63's "root" IS that state; this arc gives it a
// name and ONE bit of lifetime — [`ROOT_LIVE`] — and changes nothing about what uid 0 may open. It is
// not a row in the store and has no credential: root is reached by BOOTING, and once it is closed (its
// Log Out) or superseded (a user logged in from it) it does not come back until the next boot.

/// R63 — is the root session still the machine's session? True from boot; cleared by the root
/// session's Log Out ([`logout`]) and by a user login from it ([`login`]). Never set again this boot.
static ROOT_LIVE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(true);

/// R63 — the caller is the ROOT SESSION: no user session is open AND the root session has not been
/// closed or superseded since boot. This is how `adduser` knows its caller is root: a shell verb is a
/// kernel HOST verb with no per-caller principal of its own (`shell.rs` dispatches it on the render
/// task), so "the caller" is whoever holds the machine's one session, and this is that session's name.
pub fn root_session() -> bool {
    ROOT_LIVE.load(core::sync::atomic::Ordering::Acquire) && SESSION_LOCAL.lock().1 == 0
}

/// Is the login screen up (the form is `Open`)? `false` where no screen is built (the crystal's gate:
/// x86 `wc`, aarch64 `desktop_firmware`) — the same dispatch [`screen_key`] uses.
pub fn screen_up() -> bool {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        return crate::video::crystal::login::is_open();
    }
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    false
}

/// LOGIN13 M1 — **THE BOOT'S SCREEN DECISION, and under R63 the whole of it is "no".** This is the
/// statement `main.rs`'s two boot-time ignitions used to be (`if desktop { screen_open_once(); }`, the
/// x86 `x86_render_service` and the Pi `render_service`), moved here so a fixture can drive it with the
/// `desktop = true` a QEMU boot never presents (no Kepler takeover, so `desktop_owns_backdrop()` is
/// false on every `./arroyo test`). It opens nothing. GO-RED: put the old statement back in this body
/// (`if desktop { screen_open_once(); }`) and `:: LOGIN-BOOTROOT:` reads `desk_screen=open -> FAIL —`.
///
/// The SO43 seam ([`screen_open_at_ignition`]) is NOT this seam and is untouched: it is the Tegra desk
/// cascade's ignition (`main.rs`, `tegra_desk_cascade`) and the ARMUSERS virt pass's, and R63 is a
/// ruling about boot 13 on this bench — widening it to the Orin is a suggestion for Peter, not a
/// reading of his words.
pub fn boot_ignition(desktop: bool) {
    let _ = desktop;
}

/// LOGIN13 M1 — the boot's session, on the wire, from the two call sites that used to open the screen.
/// `desktop=` is the caller's `desktop_owns_backdrop()` (true on the metal after the Kepler takeover,
/// false on QEMU); `screen=` is READ BACK after [`boot_ignition`] ran, never assumed from it.
pub fn boot_session(desktop: bool) {
    boot_ignition(desktop);
    crate::bootlog_println!(
        "[login] boot session=root desktop={} screen={} (R63: the machine boots to the root desktop; the login screen opens at the root session's Log Out, never at boot)",
        desktop,
        if screen_up() { "open" } else { "closed" }
    );
    DESKTOP_IGNITED.store(true, core::sync::atomic::Ordering::Release);
    let _ = open_pending_root_prompt();
    open_pending_boot2(); // LOGINFLOW2 M1 — boot 2's login screen, owed when the store resolved before the glass
    open_pending_unreadable(); open_pending_create_user(); // BUSYACCOUNTS (SR10241): the unreadable screen owed before the glass. FIRSTBOOT (R77): the create-user form the store resolution owed before the glass was up
}

/// LOGIN14: the desktop is up — open the set-password screen the store's load deferred, if it did.
/// `true` when a deferred prompt was opened here. Called by `boot_session` and by the ROOTPW fixture's
/// deferred leg, so the store-first order has a runtime reading on every loginst boot.
fn open_pending_root_prompt() -> bool {
    if ROOT_PW_PENDING.swap(false, core::sync::atomic::Ordering::AcqRel) {
        serial_println!("[login] root password unset (store loaded before the desktop) -> set-password screen now (LOGIN14/R65)");
        screen_set_password(ROOT_NAME);
        return true;
    }
    false
}

// =========================================================================================
// LOGIN14 (R65) — ROOT'S PASSWORD IS CHOSEN AT THE FIRST BOOT-TO-ROOT, ON THE GLASS
// =========================================================================================
//
// Peter, 2026-09-24 (RULINGS R65): boot to root, get an alert to set root's password, add a personal
// account, log out, log in to it — and get the same alert for it. So the root credential is a ROW named
// `root` in the same store (`ROOT_NAME`), made at the first store load of a boot-to-root with NO
// credential (`KDF_UNSET`), and the set-password screen (`video/login.rs`, `open_set_password`) asks for
// the password twice and writes it through `set_first_password`. Root is still reached by BOOTING (R63):
// the row holds the credential a later arc will let the screen check (R64); the screen refuses a `root`
// login until then. Two orders are possible on the rMBP (the render service and the SD card race, §8.3
// line 1 vs 2): store first → the screen is deferred to `boot_session` through `ROOT_PW_PENDING`, so it
// is never opened headless under a desktop that is not up yet (a headless screen swallows every key and
// press with nothing on the glass); desktop first → it opens at the load.

/// The desktop ignition (`boot_session`) has run: `wm` can name a surface for the screen.
static DESKTOP_IGNITED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// Root's password is unset and the desktop was not up when the store loaded: `boot_session` opens it.
static ROOT_PW_PENDING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// At the store's load: make root's row if it is absent; open (or defer) the set-password screen if its
/// password is not chosen yet. Nothing happens in a user session (the store loaded after a login).
pub fn root_credential_ignition() {
    seat_on_root(); // BOOTFATSEAM (B453, R99): the store moves to UnaFS /system before anything here may save it
    migrate_r100(); // FIRSTUSER (R100): an R77 card (root's row, no administrator) is migrated at the store's load, before the stage is read
    if !root_session() {
        return;
    }
    // FIRSTUSER (R100) — root is LOCKED: no row is made, no password is asked for, no set-password screen opens. The
    // first boot's one prompt is the first-user form (`stage_resolve`, Installer), and that user is the administrator.
    serial_println!("[login] root locked (R100: no row, no prompt, no set-password; the first user is the administrator)");
}

fn screen_set_password(name: &[u8]) {
    FU_PROMPTS.fetch_add(1, core::sync::atomic::Ordering::Relaxed); // FIRSTUSER (R100): a boot-time set-password screen is a second prompt (never under R100)
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    crate::video::crystal::login::open_set_password(name, false);
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        let _ = name;
        serial_println!("[login] set-password screen not built in this image (LOGIN14: the credential stays unset)");
    }
}

/// LOGIN14 fixture support: put `name`'s row back to UNSET (a previous run of this image set it).
#[cfg(feature = "loginst")]
pub fn fixture_unset_password(name: &[u8]) -> bool {
    let mut t = TABLE.lock();
    if !t.loaded {
        return false;
    }
    let Some(i) = (0..t.count as usize).find(|&i| t.rows[i].name() == name) else {
        return true; // absent: the ignition creates it unset
    };
    let saved = t.rows[i];
    t.rows[i].kdf = KDF_UNSET;
    t.rows[i].iters = 1;
    t.rows[i].hash = [0; HASH_LEN];
    match flush(&mut t) {
        Ok(()) => true,
        Err(_) => {
            t.rows[i] = saved;
            false
        }
    }
}

/// LOGIN14 fixture: the set-password screen for root, driven through the LIVE key router where there is
/// one (x86 `wc`: `wc_route_event`, the path the keyboard takes), else through `screen_key`. A mismatched
/// retype keeps the screen and the row unset; a matching pair sets it, `verify` agrees, the screen is
/// down, and the session is still root's. Runs FIRST in the loginst chain: every later login fixture
/// assumes the screen is down.
#[cfg(feature = "loginst")]
pub fn login_rootpw_fixture() {
    // FIRSTUSER (R100): root is LOCKED — the ignition makes no row and opens no screen; every root-credential
    // write and root's login are refused; the session the boot began with is untouched.
    let ignited_before = screen_up();
    root_credential_ignition();
    let no_row = password_unset(ROOT_NAME).is_none();
    let no_screen = screen_up() == ignited_before && !ROOT_PW_PENDING.load(core::sync::atomic::Ordering::Acquire);
    let create_refused = create_user_unset(ROOT_NAME).is_err() && password_unset(ROOT_NAME).is_none();
    let set_refused = set_password(ROOT_NAME, b"root13-pw").is_err();
    let login_refused = login_root(b"root13-pw").is_err() && !verify(ROOT_NAME, b"root13-pw");
    let ok = no_row && no_screen && create_refused && set_refused && login_refused;
    serial_println!(
        ":: LOGIN-ROOTPW: root=locked row={} screen={} create={} set_password={} login={} -> {} ::",
        if no_row { "absent" } else { "PRESENT" }, if no_screen { "none" } else { "OPENED" }, if create_refused { "refused" } else { "ACCEPTED" },
        if set_refused { "refused" } else { "ACCEPTED" }, if login_refused { "refused" } else { "ACCEPTED" }, if ok { "PASS" } else { "FAIL —" }
    );
}

/// LOGIN-BOOTROOT (`loginst`, LOGIN13 M1) — the boot opens no screen and the session is root. Runs FIRST
/// in the `loginst` chain, before any login, because its first question is what the boot left behind:
///  * `root_at_boot` — [`root_session`] at the head of the battery: no user session, root not closed.
///  * `desk_screen` / `nodesk_screen` — [`boot_ignition`] driven with BOTH values of `desktop`; the screen
///    must be down after each. `desktop=true` is the metal's arm (flight 12's), which QEMU cannot reach
///    through the boot itself.
///  * `still_root` — the ignition left the session alone.
/// The boot's OWN line (`[login] boot session=root … screen=closed`) is printed by `main.rs`, never
/// here, so a spec pin on it cannot be satisfied by this fixture (SPECPINS2's lesson, B184).
#[cfg(feature = "loginst")]
pub fn login_bootroot_fixture() {
    let root_at_boot = root_session();
    let before = screen_up();
    boot_ignition(true);
    let desk_open = screen_up();
    boot_ignition(false);
    let nodesk_open = screen_up();
    let still_root = root_session();
    let ok = root_at_boot && !before && !desk_open && !nodesk_open && still_root;
    serial_println!(
        ":: LOGIN-BOOTROOT: session=root(uid0) root_at_boot={} desk_screen={} nodesk_screen={} still_root={} screen_built={} -> {} ::",
        root_at_boot,
        if desk_open { "open" } else { "closed" },
        if nodesk_open { "open" } else { "closed" },
        still_root,
        cfg!(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))),
        if ok { "PASS" } else { "FAIL —" }
    );
}

// =========================================================================================
// LOGIN13 M2 (rmbp-ledger B189, R63) — `adduser <name>`: ROOT ADDS A USER, AND THE PASSWORD IS ASKED FOR
// =========================================================================================
//
// R63: *"what about adduser since it's logging me in as root"*. The verb is `adduser` (R26: the standard
// name), a HOST verb beside `login`/`logout` (`shell.rs`'s arm, `midden_core::HOST_VERBS`), root-only.
//
// HOW THE PASSWORD ARRIVES, and why it is not the way `login` takes it. `login <name> <password>` reads
// the password off the TYPED LINE (this file's `shell_verb`), and that line is recorded in three places
// before any verb runs: `shell::history_record` (the `history` verb reads it back), the
// `:: [midden] cmd="…" -> Host verb=…` witness ON THE WIRE (`shell.rs`, every dispatched line), and the
// console's own scrollback. A password typed there is on the serial capture a flight is scored from. So
// `adduser` takes the NAME on the line and ASKS for the password: [`prompt_key`] is offered every key
// ahead of the shell's line editor (`main.rs::handle_key`, a line-neutral fold), holds the bytes in
// kernel RAM, echoes NOTHING (no glyph, no `current_input`, no history, no wire), asks twice, and hands
// the result to the same [`create_user`] the store has always used — the hashing path is unchanged. A
// password on the line (`adduser <name> <pw>`) is REFUSED rather than used, because by the time the
// verb sees it the line has already been recorded; the refusal says so.
//
// WHILE THE PROMPT IS LIVE the two raw-key instruments that print typed bytes are told to withhold them
// ([`secret_input`]): `USB-DEBUG: KEY` (`main.rs::usbdebug_event_print`, the `usbdebug` knob, which the
// flight images carry) and the bounded `[serialdoor] key=` witness (`arch/x86_64/syscall.rs`, `ftdirx`).
// The same predicate covers the login screen (LOGIN13 M3), which the module doc of `video/login.rs`
// promised since LOGIN M3 ("NO TYPED BYTE REACHES THE WIRE") and which `usbdebug` quietly broke.

/// The longest password the prompt holds. `login`'s screen caps a field at 32 (`video/login.rs`
/// `FIELD_MAX`); the prompt allows more, and a longer password is refused rather than truncated so
/// what verifies is exactly what was typed.
const PW_MAX: usize = 64;

/// The live `adduser` prompt: the name being added, which entry is being typed (1 = first, 2 = the
/// retype), and the two entries. Zeroed on every exit path.
struct Prompt {
    live: bool,
    stage: u8,
    name: [u8; NAME_MAX],
    nlen: usize,
    a: [u8; PW_MAX],
    alen: usize,
    b: [u8; PW_MAX],
    blen: usize,
    over: bool,
    /// RINGLOGIN2 (B479): stage 0 — the CURRENT password of a `passwd` on the session's own row (verified at its
    /// Enter, kept until the commit re-keys the ring with it, zeroed with the rest).
    o: [u8; PW_MAX],
    olen: usize,
    /// The current password verified: the commit re-keys the ring.
    rekey: bool,
    /// The login generation the prompt was opened in: it ends with that login (review 844881e79, condition 1; SR10298).
    born: u32,
    /// `homes new`: the kept folder this password's account is made for; it goes with the prompt.
    kept: Option<alloc::string::String>,
}

/// The idle prompt — every exit path writes this back, which is what zeroes both entries.
const PROMPT_IDLE: Prompt = Prompt { live: false, stage: 0, name: [0; NAME_MAX], nlen: 0, a: [0; PW_MAX], alen: 0, b: [0; PW_MAX], blen: 0, over: false, o: [0; PW_MAX], olen: 0, rekey: false, born: 0, kept: None };

static PROMPT: Mutex<Prompt> = Mutex::new(PROMPT_IDLE);

/// The last `adduser` outcome — `"created"` or the refusal's `reason=` word. The fixture reads it; the
/// wire carries the same word, so a reader of either sees one vocabulary.
static ADDUSER_LAST: Mutex<&'static str> = Mutex::new("");

/// Is an `adduser` password prompt waiting for keys?
pub fn prompt_live() -> bool {
    PROMPT.lock().live
}

/// LOGIN13 — are the keys being typed right now SECRET? True while the `adduser` prompt is live or the
/// login screen is up. The raw-key witnesses consult this and print a placeholder instead of the byte.
pub fn secret_input() -> bool {
    prompt_live() || screen_up()
}

/// The name as the wire prints it: the bytes when they are printable ASCII, `?` otherwise. A name that
/// fails `name_ok` is still NAMED on its refusal line — root typed it — but never raw.
fn wire_name(n: &[u8]) -> &str {
    if !n.is_empty() && n.iter().all(|&b| (0x21..0x7f).contains(&b)) {
        core::str::from_utf8(n).unwrap_or("?")
    } else {
        "?"
    }
}

fn adduser_refuse(name: &[u8], reason: &'static str, console: &mut crate::console::Console) {
    *ADDUSER_LAST.lock() = reason;
    serial_println!("[users] adduser REFUSED user={} reason={}", wire_name(name), reason);
    if reason == "reserved" {
        return console.println(&alloc::format!("adduser: {}: that name is reserved by the system; choose another", wire_name(name)));
    }
    console.println(&alloc::format!("adduser: {} not added (reason={})", wire_name(name), reason));
}

/// The `UsersError` a create returned, in `adduser`'s refusal vocabulary.
fn adduser_reason(e: UsersError) -> &'static str {
    match e {
        UsersError::Exists => "exists",
        UsersError::BadName => "bad-name",
        UsersError::Full => "full",
        UsersError::WeakKdf => "weak-kdf",
        UsersError::Volume => "volume",
        UsersError::Elsewhere => "accounts-on-another-disk",
        other => users_reason(other),
    }
}

/// `adduser <name>` — the checks that need no password, then the prompt. Every refusal here happens
/// BEFORE a password is asked for, so nobody types a secret into a request that was never going to run.
fn adduser_begin(args: &[&str], console: &mut crate::console::Console) {
    let Some(name) = args.first() else {
        return console.println("usage: adduser <name>   (root only; the password is asked for and never shown)");
    };
    let nb = name.as_bytes();
    if args.len() > 1 {
        // The line — password included — is already in `history` and on the wire (`[midden] cmd=`). Using
        // it would make that the normal way to add a user; refusing it makes the prompt the only way.
        return adduser_refuse(nb, "password-on-line", console);
    }
    if !privileged() { // FIRSTUSER (R100): an administrator's session, or the system principal before login
        return adduser_refuse(nb, "not-root", console);
    }
    if !load_once() {
        return adduser_refuse(nb, "storage-not-up", console);
    }
    if !name_ok(nb) {
        return adduser_refuse(nb, "bad-name", console);
    }
    if reserved_name(nb) {
        return adduser_refuse(nb, "reserved", console);
    }
    if id_of(nb).is_some() {
        return adduser_refuse(nb, "exists", console);
    }
    if count() >= MAX_USERS {
        return adduser_refuse(nb, "full", console);
    }
    // LOGIN14 (R65): the row is made with NO password; the person chooses it at their first login, on
    // the set-password screen. `passwd <name>` (root) sets one from the shell if that is wanted first.
    match adduser_commit(nb) {
        Ok((uid, created)) => console.println(&alloc::format!("adduser: added {} (uid {}, home /home/{}{}); the password is chosen at the first login", wire_name(nb), uid, wire_name(nb), if created { ", created" } else { "" })),
        Err(r) => adduser_refuse(nb, r, console),
    }
}

fn passwd_refuse(name: &[u8], reason: &'static str, console: &mut crate::console::Console) {
    *ADDUSER_LAST.lock() = reason;
    serial_println!("[users] passwd REFUSED user={} reason={}", wire_name(name), reason);
    console.println(&alloc::format!("passwd: {} not changed (reason={})", wire_name(name), reason));
}

/// THE opener of every password prompt (F9, SR10444): it starts from the idle one and always carries the login generation, without
/// which the first key drops it and the password is typed on the shell's line. No caller fills a [`Prompt`] itself.
fn prompt_open(name: &[u8], stage: u8, kept: Option<alloc::string::String>) {
    let n = name.len().min(NAME_MAX);
    let mut p = PROMPT.lock();
    *p = PROMPT_IDLE;
    p.live = true;
    p.born = crate::fs::pathauth::session_gen();
    p.stage = stage;
    p.name[..n].copy_from_slice(&name[..n]);
    p.nlen = n;
    p.kept = kept;
}

/// LOGIN14: `passwd` (the session's own password; root's in the root session) or `passwd <name>` (root
/// only). The password is asked for twice by the prompt `main.rs::handle_key` offers every key to first
/// — nothing echoed, nothing in `history`, nothing on the wire. `passwd <name> <pw>` is refused.
fn passwd_begin(args: &[&str], console: &mut crate::console::Console) {
    let mut own = [0u8; NAME_MAX];
    let target: &[u8] = match args.first() {
        Some(n) => n.as_bytes(),
        None => {
            if root_session() {
                ROOT_NAME
            } else {
                match whoami(&mut own) {
                    Some(n) => &own[..n],
                    None => return console.println("passwd: no session is open"),
                }
            }
        }
    };
    if args.len() > 1 {
        return passwd_refuse(target, "password-on-line", console);
    }
    let mut mine = [0u8; NAME_MAX];
    let is_own = matches!(whoami(&mut mine), Some(n) if &mine[..n] == target) || (root_session() && target == ROOT_NAME);
    if !is_own && !privileged() { // FIRSTUSER (R100): the administrator resets another's password
        return passwd_refuse(target, "not-root", console);
    }
    if !load_once() {
        return passwd_refuse(target, "storage-not-up", console);
    }
    if password_unset(target).is_none() {
        return passwd_refuse(target, "no-such-user", console);
    }
    let ask_old = is_own && target != ROOT_NAME; // RINGLOGIN2 (B479): your own password — the current one first (it re-keys the ring)
    prompt_open(target, if ask_old { 0 } else { 1 }, None);
    if ask_old {
        return console.println(&alloc::format!("passwd: current password for {} (not shown; Enter ends it, Ctrl-C cancels):", wire_name(target)));
    }
    console.println(&alloc::format!("passwd: new password for {} (not shown; Enter ends it, Ctrl-C cancels):", wire_name(target)));
}

/// Log Out: a `passwd` or `adduser` question left open is not the next person's to answer; what was typed goes with it.
pub fn prompt_session_end() {
    *PROMPT.lock() = PROMPT_IDLE;
}

/// LOGIN13 M2 — offer a key to the `adduser` prompt. Called FIRST in `main.rs::handle_key`, ahead of the
/// shell's line editor. `0` = no prompt is live (the key is the shell's); `1` = consumed, nothing to
/// redraw (a password byte — nothing is echoed, so there is nothing to draw); `2` = consumed and the
/// console printed a line (the caller redraws it).
pub fn prompt_key(c: u8, console: &mut crate::console::Console) -> u8 {
    if let Some(r) = crate::shell::homes::ask_key(c, console) { return r; } // HELDHOME (SR10305): `homes` asked its question
    let mut p = PROMPT.lock();
    if !p.live {
        return 0;
    }
    if p.born != crate::fs::pathauth::session_gen() {
        *p = PROMPT_IDLE;
        return 0;
    }
    match c {
        0x03 => {
            let n = p.name;
            let nl = p.nlen;
            let kept = p.kept.take();
            *p = PROMPT_IDLE;
            drop(p);
            if let Some(l) = kept { crate::shell::homes::new_password(&l, &n[..nl], Err("cancelled"), console); return 2; }
            passwd_refuse(&n[..nl], "cancelled", console);
            2
        }
        8 | 0x7f => {
            if p.stage == 0 {
                p.olen = p.olen.saturating_sub(1);
            } else if p.stage == 1 {
                p.alen = p.alen.saturating_sub(1);
            } else {
                p.blen = p.blen.saturating_sub(1);
            }
            1
        }
        b'\n' | b'\r' => {
            if p.stage == 0 {
                // RINGLOGIN2: the current password — verified with no lock held (the store's PBKDF2), kept for the
                // commit's re-key; a wrong one refuses the change here, as the Mac does.
                let (n, nl, mut o, ol, over) = (p.name, p.nlen, p.o, p.olen, p.over);
                drop(p);
                let ok = !over && ol > 0 && verify(&n[..nl], &o[..ol]);
                for x in o.iter_mut() {
                    *x = 0;
                }
                let mut p = PROMPT.lock();
                if !ok {
                    *p = PROMPT_IDLE;
                    drop(p);
                    passwd_refuse(&n[..nl], "bad-old-password", console);
                    return 2;
                }
                p.stage = 1;
                p.rekey = true;
                drop(p);
                console.println(&alloc::format!("passwd: new password for {}:", wire_name(&n[..nl])));
                return 2;
            }
            if p.stage == 1 && p.alen > 0 && !p.over {
                p.stage = 2;
                drop(p);
                console.println("passwd: retype it:");
                return 2;
            }
            // Finished (or refused at the first Enter): copy out, ZERO the prompt, then decide with no
            // lock held — `create_user` runs the calibrated KDF (~250 ms) and takes `TABLE`.
            let (n, nl, a, al, b, bl, over, stage) = (p.name, p.nlen, p.a, p.alen, p.b, p.blen, p.over, p.stage);
            let (mut o, ol, rekey, kept) = (p.o, p.olen, p.rekey, p.kept.take());
            *p = PROMPT_IDLE;
            drop(p);
            let name = &n[..nl];
            let verdict = if over {
                Err("password-too-long")
            } else if al == 0 {
                Err("empty-password")
            } else if stage != 2 || a[..al] != b[..bl] {
                Err("mismatch")
            } else {
                Ok(())
            };
            // HELDHOME (SR10305): the password of `homes new`'s account, which does not exist yet
            let homes = kept.is_some();
            if let Some(l) = kept { crate::shell::homes::new_password(&l, name, verdict.map(|_| &a[..al]), console); }
            let verdict = if homes { Err("homes") } else { verdict.and_then(|_| passwd_commit(name, &a[..al])) };
            #[cfg(not(feature = "lumen"))]
            let _ = (ol, rekey);
            #[cfg(feature = "lumen")]
            if verdict.is_ok() {
                if rekey {
                    crate::keyring::ring_rekey(name, &o[..ol], &a[..al]); keyboot_rekey(name, &o[..ol], &a[..al]); // KEYBOOT (B688): a keyed root follows the password — the slot re-wrapped (LINE-NEUTRAL append, before this comment). RINGLOGIN2 (B479): the ring follows the password
                } else {
                    crate::keyring::ring_kept_admin_reset(name);
                }
            }
            let mut a = a;
            let mut b = b;
            for x in a.iter_mut().chain(b.iter_mut()).chain(o.iter_mut()) {
                *x = 0;
            }
            match verdict {
                _ if homes => {}
                Ok(()) => console.println(&alloc::format!("passwd: password set for {}", wire_name(name))),
                Err(r) => passwd_refuse(name, r, console),
            }
            2
        }
        0x20..=0x7e => {
            if p.stage == 0 {
                if p.olen < PW_MAX { let i = p.olen; p.o[i] = c; p.olen += 1; } else { p.over = true; }
            } else if p.stage == 1 {
                if p.alen < PW_MAX { let i = p.alen; p.a[i] = c; p.alen += 1; } else { p.over = true; }
            } else if p.blen < PW_MAX {
                let i = p.blen;
                p.b[i] = c;
                p.blen += 1;
            } else {
                p.over = true;
            }
            1
        }
        _ => 1, // swallowed: nothing typed at a password prompt reaches the shell
    }
}

/// LOGIN13 M2 — create the user root asked for and make its home. Root is RE-CHECKED here, at the
/// moment of the write: the prompt may have been open across a Log Out. `Ok((uid, home_created))`;
/// the wire line is `[users] adduser user=<n> id=<uid> home=/home/<n> created=<bool>`, where `created=`
/// is the HOME's verdict (`ensure_home`, which also prints its own `[users] home=` line), `false` when
/// the directory was already there or the volume refused it (then the `NOT created reason=` line says
/// why — the user exists either way and `/home/<n>` is made again at its first login, `login`'s rule).
/// LOGIN14: the prompt's commit — the caller was checked at `passwd_begin`; checked again here at the
/// write (root, or the session's own row).
fn passwd_commit(name: &[u8], password: &[u8]) -> Result<(), &'static str> {
    let mut mine = [0u8; NAME_MAX];
    let is_own = matches!(whoami(&mut mine), Some(n) if &mine[..n] == name) || (root_session() && name == ROOT_NAME);
    if !is_own && !privileged() { // FIRSTUSER (R100): the administrator resets another's password
        return Err("not-root");
    }
    if password.is_empty() {
        return Err("empty-password");
    }
    set_password(name, password).map_err(adduser_reason)?;
    *ADDUSER_LAST.lock() = "set";
    Ok(())
}

/// LOGIN14: root adds a user with NO credential; `/home/<name>` is made at once.
pub fn adduser_commit(name: &[u8]) -> Result<(u32, bool), &'static str> {
    adduser_as(name, false)
}

/// `half`: the create-user form's account, marked on the disk until its password is chosen (F11, SR10462).
fn adduser_as(name: &[u8], half: bool) -> Result<(u32, bool), &'static str> {
    if !privileged() { // FIRSTUSER (R100)
        return Err("not-root");
    }
    let uid = create_row(name, None, half).map_err(adduser_reason)?;
    let created = match ensure_home(name) {
        Ok(v) => v == "created",
        Err(e) => {
            serial_println!("[users] home=/home/{} NOT created reason={} volume={}", wire_name(name), users_reason(e), store_mount().map(|f| f.volume_fingerprint().0).unwrap_or(0));
            false
        }
    };
    *ADDUSER_LAST.lock() = "created";
    serial_println!("[users] adduser user={} id={} home=/home/{} created={} password=unset (R63/R65: root added it; the password is chosen at the first login, never on the line)", wire_name(name), uid, wire_name(name), created);
    Ok((uid, created))
}

/// LOGIN-ADDUSER (`loginst`, LOGIN13 M2) — x86 lane. Drives the REAL verb (`shell_verb("adduser", …)`)
/// and the REAL prompt (`prompt_key`, the function `handle_key` offers every key to) on a scratch console,
/// in the root session the boot left (LOGIN-BOOTROOT ran first):
///  * `prompted` — the verb opened the prompt instead of creating anything;
///  * `echo=none` — after typing the password twice, the console's input line is EMPTY: no byte reached
///    the line editor (and so neither history nor the `[midden] cmd=` witness);
///  * `created` / `verify` — the user exists and the TYPED credential verifies (the prompt handed the
///    bytes it was given to `create_user`, not a truncation or the retype's leftovers);
///  * the four refusals, each by its wire word: `dup=exists`, `empty=empty-password`, `mismatch=mismatch`,
///    `on_line=password-on-line` — and none of them created a row.
/// Leaves `boot13` in the store: LOGIN-ROOTOUT (M3) logs in as it after the root session's Log Out.
/// GO-RED (LOGIN13 M2, run on this gate): the root check in `adduser_begin` inverted → the verb refuses
/// `reason=not-root` from root → `prompted=false created=false -> FAIL —`.
#[cfg(feature = "loginst")]
pub fn login_adduser_fixture() {
    #[cfg(target_arch = "x86_64")]
    {
        const N: &str = "boot13";
        const PW: &[u8] = b"boot13-pw";
        let mut con = crate::console::Console::new();
        let feed = |con: &mut crate::console::Console, s: &[u8]| {
            for &b in s {
                let _ = prompt_key(b, con);
            }
        };
        let root = root_session();
        // LOGIN14: `adduser` makes the row with NO password and asks for nothing
        shell_verb("adduser", &[N], &mut con);
        let prompted_at_adduser = prompt_live();
        let created = *ADDUSER_LAST.lock() == "created" && password_unset(N.as_bytes()) == Some(true);
        let uid = id_of(N.as_bytes()).unwrap_or(0);
        let unset_refused = !verify(N.as_bytes(), PW) && !verify(N.as_bytes(), b"");
        // `passwd <name>` from root: the prompt, twice, nothing echoed
        shell_verb("passwd", &[N], &mut con);
        let prompted = prompt_live();
        feed(&mut con, PW);
        feed(&mut con, b"\n");
        feed(&mut con, PW);
        feed(&mut con, b"\n");
        let echo_none = con.current_input.is_empty() && !prompt_live();
        let set = *ADDUSER_LAST.lock() == "set" && password_unset(N.as_bytes()) == Some(false);
        let verify_ok = verify(N.as_bytes(), PW);
        shell_verb("adduser", &[N], &mut con);
        let dup = if prompt_live() { "PROMPTED" } else { *ADDUSER_LAST.lock() };
        shell_verb("passwd", &[N], &mut con);
        feed(&mut con, b"\n");
        let empty = if !verify(N.as_bytes(), PW) { "CHANGED" } else { *ADDUSER_LAST.lock() };
        shell_verb("passwd", &[N], &mut con);
        feed(&mut con, b"one-pw\n");
        feed(&mut con, b"two-pw\n");
        let mismatch = if !verify(N.as_bytes(), PW) { "CHANGED" } else { *ADDUSER_LAST.lock() };
        shell_verb("adduser", &["boot13p", "on-the-line"], &mut con);
        let on_line = if prompt_live() || id_of(b"boot13p").is_some() { "ACCEPTED" } else { *ADDUSER_LAST.lock() };
        shell_verb("passwd", &[N, "on-the-line"], &mut con);
        let pw_on_line = if prompt_live() || !verify(N.as_bytes(), PW) { "ACCEPTED" } else { *ADDUSER_LAST.lock() };
        let ok = root && !prompted_at_adduser && created && unset_refused && prompted && echo_none && set && verify_ok && dup == "exists" && empty == "empty-password" && mismatch == "mismatch" && on_line == "password-on-line" && pw_on_line == "password-on-line";
        serial_println!(
            ":: LOGIN-ADDUSER: root={} created=unset:{} prompted_at_adduser={} unset_verify={} passwd_prompted={} echo={} uid={} set={} verify={} dup={} empty={} mismatch={} on_line={} passwd_on_line={} -> {} ::",
            root, created, prompted_at_adduser, if unset_refused { "refused" } else { "ACCEPTED" }, prompted, if echo_none { "none" } else { "LEAKED" }, uid, set, if verify_ok { "ok" } else { "FAIL" }, dup, empty, mismatch, on_line, pw_on_line,
            if ok { "PASS" } else { "FAIL —" }
        );
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        serial_println!("[users] adduser fixture: x86 lane only (the verb and the prompt are arch-neutral and compiled here; the leg runs on the x86 login lane)");
    }
}

// =========================================================================================
// LOGIN13 M3 (rmbp-ledger B189, R63) — LOG OUT CLOSES THE ROOT SESSION AND THE SCREEN TAKES THE INPUT
// =========================================================================================
//
// R63: *"i will add my user and log out then log into the user account"*. Two routes reach the same
// action — the shell's `logout` ([`log_out_to_screen`]) and the crystal's Log Out row
// (`video/crystal.rs` `Verb::LogOut` -> `login::reopen_after_logout`) — and both now:
//   1. refuse the ROOT session's Log Out while the store has nobody to log in as ([`root_logout_refused`]);
//   2. close the session through [`logout`], which for ROOT ends root's programs by the same walk
//      SECLOGIN M3 built for a user's (x86: `session_logout_as(true)` selects the running rows stamped
//      uid 0 in the root epoch — `arch/x86_64/syscall.rs`, `session_end_processes`), so the screen
//      comes up over nothing a program drew;
//   3. put the screen up, and the screen is the FIRST taker of every key on the x86 router
//      (`wc_route_event`, ahead of the Esc/Quarry doors, the Tab focus ring and the focused ring —
//      flight 12's keys went to `[wc-c] focus tab-cycle` and the desktop), as it already was of every
//      press (`wc_click_route_at`, SO44).

/// R63 — refuse the ROOT session's Log Out when it would strand the person at a screen with nobody to
/// log in as. Prints the refusal and answers `true`; `false` (and silent) for every other session.
pub fn root_logout_refused() -> bool {
    root_logout_reason().is_some()
}

/// LOGOUTUI (R70): [`root_logout_refused`]'s body with the reason kept, so the screen can say WHY.
/// `Some("storage-not-up" | "no-users")` (and prints the refusal) for the root session; `None` otherwise.
pub fn root_logout_reason() -> Option<&'static str> {
    if !root_session() {
        return None;
    }
    let reason = if !load_once() {
        "storage-not-up"
    } else if user_count() == 0 {
        "no-users"
    } else {
        return None;
    };
    serial_println!("[users] logout REFUSED session=root reason={} (R63: `adduser <name>` first — root's Log Out would leave a login screen with nobody to log in as)", reason);
    Some(reason)
}

/// LOGIN13 M3 — the shell's `logout`: close the open session (the root session included) and, where
/// the screen is built, put it up — the SAME `reopen_after_logout` the crystal's Log Out row calls, so
/// the two routes cannot drift. Where no screen is built (a headless image, the aarch64 `virt` lane) it
/// is the plain [`logout`]. `Ok(name)` names the session that closed (`root` for the root session).
pub fn log_out_to_screen(out: &mut [u8; NAME_MAX]) -> Result<usize, &'static str> {
    let root = root_session();
    let n = if root {
        out[..4].copy_from_slice(b"root");
        4
    } else {
        match whoami(out) {
            Some(n) => n,
            None => return Err("no-session"),
        }
    };
    if let Some(_reason) = root_logout_reason() {
        #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
        crate::video::crystal::login::refused_alert(_reason); // LOGOUTUI (R70): the shell's route says why on the glass too
        return Err("refused");
    }
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    crate::video::crystal::login::reopen_after_logout();
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    let _ = logout();
    Ok(n)
}

/// LOGIN-ROOTOUT (`loginst`, LOGIN13 M3) — x86 `wc` lane: the root session's Log Out, end to end, driven
/// through the entries a person uses. Runs after LOGIN-ADDUSER (which left `boot13` in the store) and
/// before every other `loginst` leg:
///  * `empty_refused` — with the table in memory empty for one call, the shell's `logout` from root is
///    REFUSED `reason=no-users` and root stays live;
///  * `pid` / `root_stamped` — `STAT.ELF` launched IN THE ROOT SESSION (uid 0, the root epoch — the
///    desktop's own launcher, `spawn_user_image_bg`); `others=` is every OTHER running root-session
///    program the Log Out is about to end (0 on this lane: nothing else runs at the storage pass);
///  * `root_after=false ended>=1 pid_gone window_gone` — the shell's `logout` closed root and ENDED its
///    program; `screen=up screen_window=true` — the screen came up on a real `wm` row;
///  * `not_root=not-root` — `adduser` from the screen's side of the Log Out is refused;
///  * `keys_routed=true` — EVERY key below went through the LIVE x86 key router (`wc_route_event`) and was
///    consumed there (`Event::Unknown`), never handed on; `name_typed` / `tab=password` — the bytes landed
///    in the form's name field and Tab moved the FORM's focus (not `[wc-c] focus tab-cycle`);
///    `wrong=denied` — a wrong password through the router is the one-answer denial and the screen stays;
///    `login=boot13` — the right one opens the session as the new user (its `[users] home=/home/boot13`
///    line is `login`'s); the screen goes down.
/// It then logs `boot13` out (plainly — no screen), deletes it, and resets the form, leaving the store
/// and the screen as the rest of the battery expects them.
/// GO-RED (LOGIN13 M3, run on this gate): the screen-first fold deleted from `wc_route_event` →
/// `keys_routed=false name_typed=false … -> FAIL —`.
#[cfg(feature = "loginst")]
pub fn login_rootout_fixture() {
    #[cfg(all(target_arch = "x86_64", feature = "wc"))]
    {
        use crate::video::crystal::login as screen;
        const N: &[u8] = b"boot13";
        const PW: &[u8] = b"boot13-pw";
        let mut con = crate::console::Console::new();
        let mut nb = [0u8; NAME_MAX];
        let root_before = root_session() && id_of(N).is_some();
        // 1 — the refusal: root with nobody to log in as. The table in memory is empty for this one call (r44: the lane's
        // card may hold accounts already); `loaded` is off with it, so nothing can save it so.
        let table = |on: bool, n: u8| {
            let mut t = TABLE.lock();
            t.loaded = on;
            core::mem::replace(&mut t.count, n)
        };
        let n = table(false, 0);
        shell_verb("logout", &[], &mut con);
        let refused = root_session() && !screen_up();
        table(true, n);
        let empty_refused = if refused { "no-users" } else { "NOT-REFUSED" };
        // 2 — a program of the root session.
        let (pid, slot, windowed, root_stamped) = match crate::arch::syscall::root_session_launch() {
            Ok(v) => v,
            Err(why) => {
                serial_println!(":: LOGIN-ROOTOUT: launch -> FAIL — {} (the lane carries STAT.ELF; WINX-2 loads it every boot) ::", why);
                return;
            }
        };
        let others = crate::arch::syscall::root_session_others(slot);
        // 3 — the shell's `logout`, from root.
        shell_verb("logout", &[], &mut con);
        let root_after = root_session();
        let (pid_gone, window_gone) = crate::arch::syscall::root_session_probe(pid, slot);
        let up = screen_up();
        let screen_window = screen::fixture_windowed();
        screen::swept_none(); // r44: those were the boot fixtures' windows, not a desktop built before its login (DESKTOPBUILT)
        // 4 — root is gone, so `adduser` is refused.
        shell_verb("adduser", &["boot13x"], &mut con);
        let not_root = *ADDUSER_LAST.lock();
        // 5 — the keyboard, through the LIVE x86 key router.
        let route = |b: u8| matches!(crate::arch::syscall::wc_route_event(crate::pal::Event::Key(b)), crate::pal::Event::Unknown);
        let mut routed = true;
        for &b in N {
            routed &= route(b);
        }
        let name_typed = screen::fixture_form_is(N, false);
        routed &= route(b'\t');
        let tab_pw = screen::fixture_form_is(N, true);
        for &b in b"wrong-pw" {
            routed &= route(b);
        }
        routed &= route(b'\n');
        screen::settle(); // the answer comes from a worker, and a key typed before it is dropped
        let wrong_kept = screen_up() && whoami(&mut nb).is_none();
        for &b in PW {
            routed &= route(b);
        }
        routed &= route(b'\n');
        screen::settle();
        let logged_in = !screen_up() && matches!(whoami(&mut nb), Some(n) if &nb[..n] == N);
        // 6 — put the battery's world back: session closed plainly, the scratch user gone, form reset.
        let _ = logout();
        screen::fixture_reset();
        let cleaned = delete_user(N).is_ok() && !screen_up();
        let ok = root_before && empty_refused == "no-users" && windowed && root_stamped && !root_after && pid_gone && window_gone && up && screen_window && not_root == "not-root" && routed && name_typed && tab_pw && wrong_kept && logged_in && cleaned;
        serial_println!(
            ":: LOGIN-ROOTOUT: root_before={} empty_refused={} pid={} root_stamped={} others={} root_after={} pid_gone={} window_gone={} screen={} screen_window={} not_root={} keys_routed={} name_typed={} tab={} wrong={} login={} cleaned={} -> {} ::",
            root_before, empty_refused, pid, root_stamped, others, root_after, pid_gone, window_gone,
            if up { "up" } else { "DOWN" }, screen_window, not_root, routed, name_typed,
            if tab_pw { "password" } else { "NOT-MOVED" }, if wrong_kept { "denied" } else { "NOT-DENIED" },
            if logged_in { "boot13" } else { "NONE" }, cleaned, if ok { "PASS" } else { "FAIL —" }
        );
    }
    #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
    {
        serial_println!("[users] root log-out fixture: x86 `wc` lane only (the screen and the x86 key router are what it drives)");
    }
}

// ===================== LOGIN15 (rmbp-ledger B213) — THE STORE'S READINESS IS THE STORE'S =====================
//
// Flight 13 (`docs/dev/evidence/rmbp-0915/flight13/FLIGHT13.md` §1): 205 s on the glass, ONE `[login]`
// line, ZERO `[users]`, ZERO `[rand]`. `service()` returned at `block::info().is_none()` on every pass,
// because on the rMBP nothing sets the GLOBAL `BLOCK_DEVICE`: the wire says so twice (`SDHCBLK: registered
// … (global BLOCK_DEVICE untouched)`, `AHCI: registered port=0 … (global BLOCK_DEVICE untouched)`). Under
// QEMU the test disk sets the global, so the guard opened and the login lane was green — the guard
// measured the QEMU disk's shape, not "a store can be mounted". `fat::mount()` (what `try_load` uses)
// was ASSUMED to fall back to the internal card — flight 14 §1 read that it did not (LOGIN16, below).
// So: ready when ANY registered disk can carry the store — the global slot, the SDHC handle, or an AHCI
// registry entry — and the mount's own retry bound stays the verdict on whether it actually mounts.

/// The readiness inputs as this boot has them.
pub fn store_ready() -> bool {
    store_ready_from(crate::drivers::block::info().is_some(), sdhc_registered(), ahci_registered(), nvme_registered())
}

/// The PURE predicate (unit-testable, and tested by [`usersready_fixture`]): a store can be asked for
/// when any of the three registries holds a disk.
pub fn store_ready_from(global: bool, sdhc: bool, ahci: usize, nvme: bool) -> bool {
    global || sdhc || ahci > 0 || nvme // READSIDEFIX (SR10249, H3): an NVMe-only machine's store is ready too
}

/// READSIDEFIX (SR10249, H3): the NVMe namespace is registered (`block::register_nvme`).
fn nvme_registered() -> bool {
    #[cfg(all(target_arch = "x86_64", feature = "nvme"))]
    { return crate::drivers::block::nvme_info().is_some(); }
    #[cfg(not(all(target_arch = "x86_64", feature = "nvme")))]
    false
}

fn sdhc_registered() -> bool {
    #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
    { return crate::drivers::block::sdhc_info().is_some(); }
    #[cfg(not(all(target_arch = "x86_64", feature = "sdhcblk")))]
    false
}

fn ahci_registered() -> usize {
    #[cfg(all(target_arch = "x86_64", feature = "ahci"))]
    { return crate::drivers::block::ahci_disk_count(); }
    #[cfg(not(all(target_arch = "x86_64", feature = "ahci")))]
    0
}

/// LOGIN15 fixture — the predicate against the three shapes the two benches and the harness produce,
/// and the OLD guard (`global` alone) as the go-red: it reads `false` on the rMBP shape, which is the
/// two-flight void this arc closes. Also says, once, which registries THIS boot is ready by, so a metal
/// capture names the input the guard opened on (`ready-by=`), and a boot with none says so.
#[cfg(feature = "witness")]
static USERSREADY_SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "witness")]
fn usersready_fixture() { if crate::tests::defer("usersready", usersready_fixture) { return; } // QUIETBOOT2 (B325, R80): a boot fixture — `tests usersready` fires it.
    if USERSREADY_SAID.swap(true, core::sync::atomic::Ordering::Relaxed) { return; } // once: the guard opens on every pass until the mount lands (the first QEMU run printed it 24 times)
    let (g, s, a) = (crate::drivers::block::info().is_some(), sdhc_registered(), ahci_registered());
    let rmbp = store_ready_from(false, true, 1, false);      // flight 13: SDHC + AHCI registered, global untouched
    let qemu = store_ready_from(true, true, 0, false);       // the x86 test lane: the test disk sets the global
    let none = store_ready_from(false, false, 0, false);
    let old_guard_rmbp = false;                       // `block::info().is_none()` on the rMBP shape: shut
    let ok = rmbp && qemu && !none && !old_guard_rmbp;
    serial_println!(
        ":: USERSREADY: rmbp-shape(global=0 sdhc=1 ahci=1)={} qemu-shape(global=1 sdhc=1 ahci=0)={} none={} old-guard-on-rmbp={} this-boot ready-by=global={} sdhc={} ahci={} -> {} ::",
        rmbp as u8, qemu as u8, none as u8, old_guard_rmbp as u8, g as u8, s as u8, a, if ok { "PASS" } else { "FAIL" }
    );
    // LOGIN16 (B217): the ladder on the same three shapes; the OLD mount (`BlockSource::Default`, the
    // global slot only) on the rMBP shape is the go-red — it names nothing, which is flight 14 §1.
    let (m_rmbp, m_qemu, m_none) = (store_via_from(false, true, 1, false), store_via_from(true, true, 0, false), store_via_from(false, false, 0, false)); let zen = (store_ready_from(false, false, 0, true), store_via_from(false, false, 0, true)); if !(zen.0 && zen.1 == StoreVia::Nvme) { serial_println!("[users] usersready nvme rung MISSING (READSIDEFIX H3)"); } // READSIDEFIX (SR10249, H3): the NVMe-only shape
    let old_mount = |global: bool| if global { StoreVia::Global } else { StoreVia::None }; // `BlockSource::Default` asks `block::info()` and nothing else
    let old_mount_rmbp = old_mount(false); // global=0 on the rMBP shape
    let mok = m_rmbp == StoreVia::Sdhc && m_qemu == StoreVia::Global && m_none == StoreVia::None && old_mount_rmbp == StoreVia::None;
    serial_println!(
        ":: USERSMOUNT: rmbp-shape={} qemu-shape={} none={} old-mount-on-rmbp={} this-boot via={} -> {} ::",
        m_rmbp.name(), m_qemu.name(), m_none.name(), old_mount_rmbp.name(), store_via(), if mok { "PASS" } else { "FAIL" }
    );
}

// ── LOGIN16 (rmbp-ledger B217; flight 14 §1) ─────────────────────────────────────────────────────────
// LOGIN15 opened the guard on the rMBP (`USERSREADY … ready-by=global=0 sdhc=1 ahci=1 -> PASS`) and the
// very next call, `fat::mount()` = `mount_source(BlockSource::Default)`, asked the GLOBAL slot again:
// `NoDisk` on every pass, `did not mount after 4096 passes`, no `[users] load`, no root row, no alert,
// Log Out refused for the wrong reason. The mount doc promised "the global, else the internal card" and
// the code did only the first clause. So the store's mount now walks the SAME ladder the guard reads —
// the global slot, else the SDHC card, else the first AHCI registry entry — through one resolver, and
// the fixture below proves the pure ladder on the three shapes with the old global-only mount as the
// go-red (it resolves to NOTHING on the rMBP shape, which is the void this arc closes). Every users
// mount (`try_load`, `flush`, `ensure_home`, the home witness) goes through `store_mount`, so the leaf a
// boot reads and the leaf it writes are on the same volume by construction.

/// The ladder rung the users store mounts from. `None` is "nowhere to ask" — `store_ready` false.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StoreVia { Global, Sdhc, Ahci, Nvme, None } static STORE_PIN: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0); static STORE_PIN_FP: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0); fn store_fp(fs: &FatFs) -> u64 { let (id, n) = fs.volume_fingerprint(); ((id as u64) << 32) | n as u64 } fn store_pin_holds(fs: &FatFs) -> bool { let want = STORE_PIN_FP.load(core::sync::atomic::Ordering::Acquire); let got = store_fp(fs); if want == 0 || got == want { return true; } let pin = store_via(); serial_println!("[users] store={}:{:#x} write-to={}:{:#x} -> refused (STOREMOVE B530: the store's volume is pinned at its first load)", pin, want, pin, got); false } // STOREMOVE (rmbp-ledger B530): the store's rung AND volume (FAT serial + cluster count) pinned at the first load (`try_load`), read by every later `store_via`; a mount on the pinned rung that finds ANOTHER volume is refused by name

impl StoreVia {
    pub fn name(self) -> &'static str {
        match self { StoreVia::Global => "global", StoreVia::Sdhc => "sdhc", StoreVia::Ahci => "ahci", StoreVia::Nvme => "nvme", StoreVia::None => "none" }
    }
}

/// The PURE ladder (unit-tested by [`usersready_fixture`]): the global slot wins when it exists, then
/// the card, then AHCI — the same precedence `block::program_source` gives programs, so a boot that
/// already worked mounts the store where it always did.
pub fn store_via_from(global: bool, sdhc: bool, ahci: usize, nvme: bool) -> StoreVia {
    if global { StoreVia::Global } else if sdhc { StoreVia::Sdhc } else if ahci > 0 { StoreVia::Ahci } else if nvme { StoreVia::Nvme } else { StoreVia::None } // READSIDEFIX (SR10249, H3): the NVMe rung last
}

/// The name of the rung the store is on, for the wire.
fn store_via() -> &'static str {
    (STORE_PIN.load(core::sync::atomic::Ordering::Acquire) as usize).checked_sub(1).map_or("none", |i| RUNG_NAMES[i])
}

/// Mount the store's volume: the pinned rung, and only while it holds the pinned volume; with a native seat the root's own FAT
/// (the copy, and homes set aside before the volume was native). No other disk stands in for it (F22, SR10461): a seat that
/// is only read, or none yet, has no volume here, so nothing the kernel does by itself can write to a disk it only found.
fn store_mount() -> Result<FatFs, FatError> {
    use core::sync::atomic::Ordering::Acquire;
    let i = match (STORE_PIN.load(Acquire) as usize).checked_sub(1) {
        Some(i) => i,
        None if SEAT.load(Acquire) == SEAT_UNAFS => SEAT_ROOT_RUNG.lock().ok_or(FatError::NoDisk)?,
        None => return Err(FatError::NoDisk),
    };
    let fs = crate::fs::fat::mount_source(rung_source(i).ok_or(FatError::NoDisk)?)?;
    if !store_pin_holds(&fs) {
        return Err(FatError::NoDisk); // STOREMOVE (B530): another volume on the pinned rung is refused by name
    }
    Ok(fs)
}

// =========================================================================================
// NOTICE — the OS's notice surface, reached from code that is not the screen (appended at the tail)
// ==================================================================================
/// NOTICE: queue a notice (title, up to two `\n`-separated lines) for the glass. QUEUE ONLY — no `wm`
/// call, no heap, so it is safe from the xHCI event path, a fault handler or a flush; the window opens
/// on the next key through the screen's pump. A no-op where no desktop is built.
pub fn screen_notice(title: &[u8], text: &[u8]) {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    let _ = crate::video::dialog::notice(title, text); // DIALOG2 (B404): THE router (queue-only) — an error is the alert, information a toast
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    let _ = (title, text);
}
/// [`screen_notice`] for what is said once: Log Out does not lose it (`dialog::notice_kept`).
pub fn screen_notice_kept(who: u32, title: &[u8], text: &[u8]) {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    let _ = crate::video::dialog::notice_kept(who, title, text);
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    let _ = (who, title, text);
}

/// NOTICE (`BUS_VERB_NOTICE`): a ring-3 app raises a notice; the title is the app's own name, looked up
/// by the kernel-stamped `owner` in wm's title registry (`Program` when none is armed).
pub fn screen_notice_from(owner: u64, body: &[u8]) {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        let mut t = [0u8; crate::video::wm::MAX_TITLE];
        let n = crate::video::wm::app_name_of(owner, &mut t);
        let _ = crate::callout::program_post(owner, if n == 0 { b"Program" } else { &t[..n] }, body); // DIALOG M3 (B395): an app's bus notice (the holocron client's start/answer line) is a one-line TOAST, never a dialog
    }
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    let _ = (owner, body);
}

// =========================================================================================
// USERMGMT (rmbp-0929) — `users`, `deluser <name>`, `whoami`. `passwd` (LOGIN14) and `adduser` predate this.
// =========================================================================================

/// The last USERMGMT verb's outcome word (the wire vocabulary of `adduser`/`passwd`: one word per verdict).
static USERMGMT_LAST: Mutex<&'static str> = Mutex::new("");

fn usermgmt_refuse(verb: &str, name: &[u8], reason: &'static str, console: &mut crate::console::Console) {
    *USERMGMT_LAST.lock() = reason;
    serial_println!("[users] {} REFUSED user={} reason={}", verb, wire_name(name), reason);
    console.println(&alloc::format!("{}: {} refused (reason={})", verb, wire_name(name), reason));
}

/// `whoami` prints `name uid=N`; `users` lists `name uid=N home=<path> password=set|unset` (never a hash or
/// salt); `deluser <name>` is root only, refuses the logged-in user and the last user, removes the row
/// and LEAVES the home folder (it says so).
fn usermgmt_verb(verb: &str, args: &[&str], console: &mut crate::console::Console) {
    match verb {
        "whoami" => {
            let mut nb = [0u8; NAME_MAX];
            match whoami(&mut nb) {
                Some(n) => {
                    let uid = id_of(&nb[..n]).unwrap_or(0);
                    console.println(&alloc::format!("{} uid={} stage={}", wire_name(&nb[..n]), uid, stage_name())); // LOGINFLOW2 M4
                }
                None if root_session() => console.println(&alloc::format!("root uid=0 stage={}", stage_name())),
                None => console.println(&alloc::format!("whoami: no session is open (stage={})", stage_name())),
            }
        }
        "users" => {
            if !load_once() {
                return console.println("users: storage is not up (-ENODEV)");
            }
            let mut listed = 0usize;
            let mut i = 0usize;
            let mut nb = [0u8; NAME_MAX];
            while let Some(n) = name_at(i, &mut nb) {
                i += 1;
                let nm = &nb[..n];
                let mut hb = [0u8; HOME_MAX];
                let home = home_of(nm, &mut hb).and_then(|h| core::str::from_utf8(&hb[..h]).ok()).unwrap_or("?");
                let pw = if password_unset(nm) == Some(true) { "unset" } else { "set" };
                console.println(&alloc::format!("{} uid={} home={} password={}", wire_name(nm), id_of(nm).unwrap_or(0), home, pw));
                listed += 1;
            }
            *USERMGMT_LAST.lock() = "listed";
            { let mut sb = [0u8; NAME_MAX]; let who = whoami(&mut sb).map(|n| wire_name(&sb[..n])).unwrap_or(if root_session() { "root" } else { "none" }); console.println(&alloc::format!("session={} stage={}", who, stage_name())); } // LOGINFLOW2 M4
            serial_println!("[users] users listed={}", listed);
        }
        "deluser" => {
            let Some(name) = args.first().map(|s| s.as_bytes()) else {
                return console.println("usage: deluser <name>");
            };
            let mut nb = [0u8; NAME_MAX];
            if matches!(whoami(&mut nb), Some(n) if &nb[..n] == name) {
                return usermgmt_refuse("deluser", name, "self", console);
            }
            if !privileged() { // FIRSTUSER (R100)
                return usermgmt_refuse("deluser", name, "not-root", console);
            }
            if !load_once() {
                return usermgmt_refuse("deluser", name, "storage-not-up", console);
            }
            if name == ROOT_NAME {
                return usermgmt_refuse("deluser", name, "root-row", console);
            }
            if password_unset(name).is_none() {
                return usermgmt_refuse("deluser", name, "no-such-user", console);
            }
            if user_count() <= 1 {
                return usermgmt_refuse("deluser", name, "last-user", console);
            }
            let mut hb = [0u8; HOME_MAX];
            let home = home_of(name, &mut hb).and_then(|h| core::str::from_utf8(&hb[..h]).ok()).unwrap_or("?");
            let mut homes = alloc::string::String::new();
            homes.push_str(home);
            match delete_user(name) {
                Ok(uid) => {
                    *USERMGMT_LAST.lock() = "deleted";
                    match deleted_home_words() { // HELDHOME (SR10305): what happened to the home, by the seat
                        "" => console.println(&alloc::format!("deluser: {} (uid {}) removed; the home folder {} is LEFT in place", wire_name(name), uid, homes)),
                        pathauth_core::HOME_WAS_SET_ASIDE => console.println(&alloc::format!("deluser: {} (uid {}) removed. {} Type homes to see it.", wire_name(name), uid, pathauth_core::HOME_WAS_SET_ASIDE)),
                        w => console.println(&alloc::format!("deluser: {} (uid {}) removed. {}", wire_name(name), uid, w)),
                    }
                }
                Err(e) => usermgmt_refuse("deluser", name, users_reason(e), console),
            }
        }
        _ => {}
    }
}

/// USERMGMT fixture, ROOT half (`loginst`, x86): runs right after LOGIN-ADDUSER while the root session is
/// live. On a store that came empty `boot13` is its only user, and the last user is not deleted. Results wait in `UM_ROOT` for the user half's line.
#[cfg(feature = "loginst")]
static UM_ROOT: Mutex<(bool, bool, bool, u32, u32)> = Mutex::new((false, false, false, 0, 0)); // (passwd_root_other, deluser_last, deluser_ok, users, deleted)

#[cfg(feature = "loginst")]
pub fn login_usermgmt_root_fixture() {
    #[cfg(target_arch = "x86_64")]
    {
        const N: &str = "umg2";
        let mut con = crate::console::Console::new();
        let feed = |con: &mut crate::console::Console, s: &[u8]| { for &b in s { let _ = prompt_key(b, con); } };
        if !root_session() { return; }
        let before = user_count();
        shell_verb("users", &[], &mut con);
        let users = if *USERMGMT_LAST.lock() == "listed" { user_count() as u32 } else { 0 };
        // the last user is refused: boot13 is alone, unless the store came with accounts (then nothing is asked: SR10467)
        let solo = user_count() == 1;
        if solo {
            shell_verb("deluser", &["boot13"], &mut con);
        }
        let last = !solo || (*USERMGMT_LAST.lock() == "last-user" && id_of(b"boot13").is_some());
        // root sets another user's password
        let _ = create_user_unset(N.as_bytes());
        shell_verb("passwd", &[N], &mut con);
        feed(&mut con, b"umg2-pw\n");
        feed(&mut con, b"umg2-pw\n");
        let other = verify(N.as_bytes(), b"umg2-pw");
        shell_verb("deluser", &[N], &mut con);
        let ok = *USERMGMT_LAST.lock() == "deleted" && id_of(N.as_bytes()).is_none() && user_count() == before;
        *UM_ROOT.lock() = (other, last, ok, users, if ok { 1 } else { 0 });
    }
}

/// USERMGMT fixture, USER half: after LOGIN-ROOTOUT (root gone, store empty). Logs in a scratch user,
/// asserts `deluser` self is refused and `passwd` changes the session's own password, then puts the store back.
#[cfg(feature = "loginst")]
pub fn login_usermgmt_fixture() {
    #[cfg(target_arch = "x86_64")]
    {
        const N: &str = "umg1";
        let mut con = crate::console::Console::new();
        let feed = |con: &mut crate::console::Console, s: &[u8]| { for &b in s { let _ = prompt_key(b, con); } };
        let (other, last, del_ok, users, deleted) = *UM_ROOT.lock();
        if create_user(N.as_bytes(), b"umg1-old").is_err() { return; }
        let logged = login(N.as_bytes(), b"umg1-old").is_ok();
        shell_verb("deluser", &[N], &mut con);
        let self_refused = *USERMGMT_LAST.lock() == "self" && id_of(N.as_bytes()).is_some();
        shell_verb("passwd", &[], &mut con);
        feed(&mut con, b"umg1-old\n"); // RINGLOGIN2 (B479): the current password first
        feed(&mut con, b"umg1-new\n");
        feed(&mut con, b"umg1-new\n");
        let own = logged && verify(N.as_bytes(), b"umg1-new") && !verify(N.as_bytes(), b"umg1-old");
        let _ = logout();
        let cleaned = delete_user(N.as_bytes()).is_ok();
        let ok = other && last && del_ok && own && self_refused && cleaned && users >= 1;
        serial_println!(
            ":: USERMGMT: users={} passwd_self={} passwd_root_other={} deluser_last={} deluser_self={} deluser_ok={} -> {} ::",
            users, if own { "ok" } else { "FAIL" }, if other { "ok" } else { "FAIL" }, if users != 1 { "n/a" } else if last { "refused" } else { "ACCEPTED" }, if self_refused { "refused" } else { "ACCEPTED" }, deleted, if ok { "PASS" } else { "FAIL —" }
        );
    }
}

// ==================================================================================
// FIRSTBOOT (R77) — THE FIRST BOOT IS AN INSTALLER, NOT A DESKTOP
// =========================================================================================
//
// Peter, 2026-09-29 (RULINGS R77): with no root password set NOTHING runs but the root password setter;
// with root's password set and no user rows, a create-user dialog; only then the desktop, FOR THAT USER.
// ONE predicate decides, derived from the loaded store and published once per stage change:
//   root password unset               -> Installer   (the setter is the whole glass)
//   (R100, SMALLFIX3: no root step — no user rows is the Installer, whose one screen is the first-user form)
//   else                              -> Desktop
// Every desktop tenant asks [`desktop_allowed`]: the STAT.ELF launch, the witness launcher (`winx_launcher`),
// the furniture compose (`strip::compose_all`). The store is known ~400 ms after the takeover on the rMBP
// (boot 16: activate 7546 ms, store 7973 ms), so until it is known the TENANTS WAIT (bounded, then the
// machine has no store to ask and is a Desktop). The QEMU `loginst` lane's chain seeds root's password and
// users itself, so it resolves to Desktop at the END of the chain (a Desktop-stage store).

/// The boot's stage. See the block comment above.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BootStage {
    Installer,
    Desktop, // SMALLFIX3 (B416): R100's `CreateUser` stage retired — `stage_of_store` never produced it; the first-user form IS the Installer's screen
    Unreadable, } // BUSYACCOUNTS (SR10241): the accounts store is there and could not be read — no desktop, no first-user form, the safe screen (file tail). LINE-NEUTRAL fold

impl BootStage {
    pub fn word(self) -> &'static str {
        match self {
            BootStage::Installer => "installer",
            BootStage::Desktop => "desktop", BootStage::Unreadable => "unreadable", // BUSYACCOUNTS (SR10241)
        }
    }
}

const STAGE_UNRESOLVED: u8 = 255;
static STAGE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(STAGE_UNRESOLVED);
/// The create-user form was owed before the desktop ignition could hold a window: `boot_session` opens it.
static CREATE_PENDING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// How long a tenant waits for the store before the machine is taken to have none (a Desktop).
const STAGE_WAIT_MS: u64 = 30_000;

/// The stage the LOADED store says (pure read; `Installer` while the store is not loaded).
pub fn stage_of_store() -> BootStage {
    let loaded = TABLE.lock().loaded;
    // FIRSTUSER (R100): no root step — the Installer's one screen is the first-user form, and a store with a user is a Desktop.
    if !loaded || user_count() == 0 {
        return BootStage::Installer;
    }
    BootStage::Desktop
}

/// The published stage. Unresolved (the store not read yet) reads `Installer`: nothing runs until known.
pub fn boot_stage() -> BootStage {
    match STAGE.load(core::sync::atomic::Ordering::Acquire) {
        0 => BootStage::Installer,
        1 => BootStage::Desktop, 2 => BootStage::Unreadable, // BUSYACCOUNTS (SR10241)
        _ => BootStage::Installer,
    }
}

/// Has the stage been read from the store (or the store declared absent)?
pub fn stage_resolved() -> bool {
    STAGE.load(core::sync::atomic::Ordering::Acquire) != STAGE_UNRESOLVED
}

/// **THE GATE.** May a desktop tenant run? `true` only at the Desktop stage. Before the store is read it is
/// `false` until [`STAGE_WAIT_MS`] of boot, after which a store that never answered means a machine with no
/// installer to run: the stage resolves to Desktop, said once.
pub fn desktop_allowed() -> bool {
    if !stage_resolved() {
        return false; // READSIDE3 (SR10256): only the seat machine publishes a stage (no wall here: R77's no-store Desktop is `Seat::step`'s; READSIDE4: a rung that answered and now answers absent is doubt there, on every path)
    }
    crate::boot::desktop() // INSTALLBARE (R86): the LOGIN SCREEN is not the Desktop either — the one phase gate answers
}

/// The furniture (bar, dock, strip) is HELD: the stage is known and it is not the Desktop. Unresolved is
/// not held (the first ~400 ms of a metal boot paint as before; the resolution then takes it down).
pub fn furniture_held() -> bool {
    !crate::boot::desktop() || crate::boot::shot_bare_held() || (stage_resolved() && (boot_stage() != BootStage::Desktop || stage_name() == "login-screen")) // INSTALLBARE (R86): held while UNRESOLVED too (the taskbar's shadow) and while a GLASSEYES bare shot composes // LOGINFLOW2 M1 — boot 2's screen stands over an EMPTY desktop: no furniture paints until a session opens
}

fn stage_witness(why: &str) {
    let st = boot_stage();
    let users = user_count();
    let root_set = password_unset(ROOT_NAME).is_none(); // FIRSTUSER (R100): "root=locked" — root has no row, so no password
    let login = why == "store-has-users"; // LOGINFLOW2 M1 — boot 2: the store has root's password and users, so the LOGIN SCREEN is the boot session (R64/R65/R77), not root's desktop
    let up = st == BootStage::Desktop && !login; let coh = (st == BootStage::Installer && root_set && users == 0 && !up) || (up && root_set && users > 0) || (login && st == BootStage::Desktop && root_set && users > 0) || (why == "no-store" && no_store_coherent(keyboot_was_held())) || (why == "store-unreadable" && st == BootStage::Unreadable && !up); // BUSYACCOUNTS (SR10241): the safe stage is coherent with no desktop // CONTINUEREST (rmbp-ledger B1121): the verdict first, so a coherent line may fold on the session press (an incoherent one always prints). LINE-NEUTRAL, code first
    if !coh || !crate::boot::session_fold() { serial_println!(
        ":: FIRSTBOOT: stage={} root={} users={} desktop_ignited={} why={} -> {} ::",
        if login { "login-screen" } else { st.word() }, if root_set { "locked" } else { "ROW" }, users, up, why,
        if coh { "coherent" } else { "incoherent" }
    ); } crate::bootpace::boot_line(); // QUIETBOOT M4 (R80): the boot's one measurement, after its first stage line.
}

fn stage_publish(st: BootStage, why: &str) {
    use core::sync::atomic::Ordering;
    if st == BootStage::Desktop && why != "store-has-users" { crate::boot::ignite(if why == "user-created" { "user-created" } else { "stage" }); } // INSTALLBARE M3 (R86): the Desktop phase begins BEFORE the stage word moves, so the ignition reads the phase it ends
    let prev = STAGE.swap(st as u8, Ordering::AcqRel);
    if prev == st as u8 {
        return;
    }
    crate::fs::bootstep::witness("stage-witness"); if !crate::boot::session_fold() { serial_println!("[users] stage-resolve sub=stage-witness why={} at_ms={}", why, crate::arch::ms()); } stage_witness(why); crate::fs::bootstep::witness("published"); if !crate::boot::session_fold() { serial_println!("[users] stage-resolve sub=published why={} at_ms={}", why, crate::arch::ms()); } // CONTINUEREST (B1121): both fold on the session press (boot.rs tail). RESOLVEHANG (B524): each sub-step its own wire line. SPLASHSTALL (B510)
    if why == "store-has-users" {
        serial_println!("[login] installer: stage=login-screen (R86: the login dialog only; the desktop ignites at the first login)"); // INSTALLBARE: was the stray `stage=desktop` at boot 2's login screen
    } else if !crate::boot::session_fold() { // CONTINUEREST (rmbp-ledger B1121): the user-created `stage=desktop` line folds on the session press; at boot no fold is open
    serial_println!("[login] installer: stage={} (R77: {})", st.word(), match st {
        BootStage::Installer => "R100: no user — the first-user form is the whole glass (that user is the administrator; root is locked); no desktop, no programs, no fixtures",
        BootStage::Desktop => "the desktop ignites", BootStage::Unreadable => "BUSYACCOUNTS: the accounts store cannot be read — no desktop, no first-user form, no account change; the safe screen keeps asking",
    });
    }
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        // DESKTOPBUILT (B387, R93): nothing of the desktop exists before a session, so no stage turns a bar off or sweeps
        // a window (the R86/R88 latch and sweep, and R92's unconditional enable, are gone). The Desktop stage asks for the
        // build (idempotent after `login ok` asked; the store-less Desktop's only ask); boot 2's login screen builds nothing.
        if st == BootStage::Desktop && why != "store-has-users" {
            crate::fs::bootstep::witness("desktop-build"); if !crate::boot::session_fold() { serial_println!("[users] stage-resolve sub=desktop-build why={} at_ms={}", why, crate::arch::ms()); } crate::video::desktopbuild::build("stage"); // CONTINUEREST (B1121): folds on the session press. RESOLVEHANG (B524). SPLASHSTALL (B510)
        }
        if st == BootStage::Desktop && why != "store-has-users" { crate::splash::hold_release("first-screen"); } // RESOLVEHANG (B524): NOT on boot 2's login-screen resolution — that release ran on the device-service pass INSIDE stage-resolve, before any screen existed: it zeroed HOLD_WIN (muting the B510 watchdog's panel line and the 5 s bound) and ran `wm::close`'s drain + composite from the stepping task; boot 2's screen releases from `login::open_as` after its first paint like every other screen. SPLASH2 M3: the desktop is asked for above (DESKTOPBUILT) — hand the glass over; setter / login screens release from `login::open_as` AFTER their first paint (5 s `hold_service` bound stays)
    }
}

/// Read the stage from the store and publish it; open the create-user form when that is the stage.
/// Called once at the end of [`service`]'s load arm (after the `loginst` chain), and by the advance below.
pub fn stage_resolve(why: &str) {
    let st = if why == "store-loaded" { seat_stage_now() } else { stage_of_store() }; crate::fs::bootstep::witness("store-read"); // READSIDE3 (SR10256): at boot the stage is the seat machine's, from the store as it stands after the last write (`Seat::after_writes`); the form's own advance (`user-created`) reads the store if !crate::boot::session_fold() { serial_println!("[users] stage-resolve sub=store-read why={} stage={} users={} at_ms={}", why, st.word(), user_count(), crate::arch::ms()); } // CONTINUEREST (B1121): folds on the session press. RESOLVEHANG (B524): the hang names its sub-step on the wire (store-read, stage-witness, published, desktop-build, login-screen, create-user-form, done). SPLASHSTALL (B510): the OVER line's `last=` (stage-resolve's sub-stages, here and in `stage_publish`)
    // LOGINFLOW2 M1 — BOOT 2: a store with root's password AND users resolves to the LOGIN SCREEN, over an empty desktop (R64/R65;
    // R77 "root is not the assumed login"). `user-created` is the installer's own advance (the form already logged that user in).
    let boot2 = st == BootStage::Desktop && why == "store-loaded" && user_count() > 0;
    if boot2 { BOOT2.store(true, core::sync::atomic::Ordering::Release); } // INSTALLBARE (R86): BOOT2 BEFORE the stage — no reader of `boot::phase` may see "Desktop without the login screen"
    stage_publish(st, if boot2 { "store-has-users" } else { why });
    if boot2 {
        if DESKTOP_IGNITED.load(core::sync::atomic::Ordering::Acquire) {
            crate::fs::bootstep::witness("login-screen"); serial_println!("[users] stage-resolve sub=login-screen at_ms={}", crate::arch::ms()); screen_boot2(); // RESOLVEHANG (B524). SPLASHSTALL (B510)
        } else {
            BOOT2_PENDING.store(true, core::sync::atomic::Ordering::Release);
            serial_println!("[login] boot 2: login screen deferred to the glass (the screen's window needs the surface)");
        }
    }
    if st == BootStage::Installer && TABLE.lock().loaded { // FIRSTUSER (R100): the Installer's one screen is the first-user form
        if DESKTOP_IGNITED.load(core::sync::atomic::Ordering::Acquire) {
            crate::fs::bootstep::witness("create-user-form"); serial_println!("[users] stage-resolve sub=create-user-form at_ms={}", crate::arch::ms()); screen_create_user(); // RESOLVEHANG (B524). SPLASHSTALL (B510)
        } else {
            CREATE_PENDING.store(true, core::sync::atomic::Ordering::Release);
            serial_println!("[login] installer: create-user form deferred to the glass (the setter's window needs the surface)");
        }
    } if !crate::boot::session_fold() { serial_println!("[users] stage-resolve sub=done why={} at_ms={}", why, crate::arch::ms()); } // CONTINUEREST (B1121): folds on the session press. RESOLVEHANG (B524)
}

/// The store could not be mounted after the bound: there is nothing to install into; the machine is a Desktop.
pub fn stage_no_store() {
    stage_publish(BootStage::Desktop, "no-store");
}

/// `boot_session`'s tail: open the create-user form the resolution owed before the glass was up.
fn open_pending_create_user() {
    if CREATE_PENDING.swap(false, core::sync::atomic::Ordering::AcqRel) {
        screen_create_user();
    }
}

/// LOGINFLOW2 M1 — boot 2 resolved: the store has users. `boot_session` opens the screen the resolution owed before the glass was up.
static BOOT2_PENDING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// LOGINFLOW2 — this boot resolved to the login screen (boot 2); [`stage_name`] reads it.
static BOOT2: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn open_pending_boot2() {
    if BOOT2_PENDING.swap(false, core::sync::atomic::Ordering::AcqRel) {
        screen_boot2();
    }
}

/// LOGINFLOW2 M1 — open the login screen as the boot session and sweep the desktop empty (the LOGOUTDESK state:
/// no furniture until a session opens). No session is open while it is up: root's boot session is NOT assumed
/// (`ROOT_LIVE` drops; typing `root` + its password at the screen opens root's session, `login_root`).
fn screen_boot2() {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        ROOT_LIVE.store(false, core::sync::atomic::Ordering::Release);
        crate::video::crystal::login::open_boot2();
        firstuser_witness("login-window"); // FIRSTUSER (R100): a later boot — the login window with the users, no prompt
    }
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    serial_println!("[login] boot 2: login screen not built in this image (the root session stays the boot session)");
}

/// LOGINFLOW2 M4 — the stage as `whoami`/`users` say it: `login-screen` from boot 2's resolution until a session opens.
pub fn stage_name() -> &'static str {
    let mut nb = [0u8; NAME_MAX];
    if BOOT2.load(core::sync::atomic::Ordering::Acquire) && whoami(&mut nb).is_none() && !root_session() {
        return "login-screen";
    }
    if !stage_resolved() { return "unresolved"; }
    boot_stage().word()
}

/// LOGINFLOW2 M1 — the screen logs ROOT in when its password is set and typed right (R64: root can log in too;
/// R77: it is not the assumed login). The root session is "no user session + `ROOT_LIVE`" (uid 0, the current epoch).
pub fn login_root(password: &[u8]) -> Result<(), UsersError> {
    let _ = password; // FIRSTUSER (R100): root is an internal principal with no password — never a login, whatever is typed
    serial_println!("[users] login refused user=root reason=locked (R100: root is an internal principal; no login)");
    Err(UsersError::Refused)
}

/// The root password setter (the Installer's only screen) has WRITTEN root's password: advance. A no-op
/// unless the published stage is Installer (the `loginst` chain drives the same setter mid-chain).
pub fn installer_root_password_set() {
    if !stage_resolved() || boot_stage() != BootStage::Installer {
        return;
    }
    serial_println!("[login] installer: root password set -> next stage");
    stage_resolve("root-password-set");
}

/// The create-user form's submit: the adduser path (`adduser_commit`: row, home), then the password, then
/// the session for THAT user and the desktop. `Err` is a one-line reason for the form; nothing is printed
/// of the password.
pub fn installer_create_user(name: &[u8], password: &[u8]) -> Result<(), &'static str> {
    if !matches!(boot_stage(), BootStage::Installer) || !TABLE.lock().loaded || !acct_known() { // BUSYACCOUNTS (SR10241): the store must be READ
        return Err("not the create-user stage");
    }
    #[cfg(all(target_arch = "x86_64", feature = "witness", feature = "unafs"))]
    if (name == b"busylog" || name == b"busylong") && core::arch::x86_64::__cpuid(1).ecx & (1 << 31) != 0 {
        // The lane's fault, in a guest only: Enter while others use the stick all the time, or one keeps it for longer than the form tries.
        static ONCE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
        if !ONCE.swap(true, core::sync::atomic::Ordering::Relaxed) {
            crate::fs::unafs::usbturn_wit::hold_for(if name == b"busylog" { 12_000 } else { 60_000 }, name == b"busylog");
        }
    }
    #[cfg(all(target_arch = "x86_64", feature = "witness", feature = "unafs"))]
    if name == b"cutnew" && core::arch::x86_64::__cpuid(1).ecx & (1 << 31) != 0 {
        let r = crate::fs::sysleaf::write(USERS_TMP_FILE, b"");
        serial_println!("[users] cut here: an empty USERS.NEW, no USERS.DAT ({:?})", r);
        loop {
            crate::arch::sched::sleep_ms(1_000);
        }
    }
    // F11 (SR10447): what an earlier try on this form left. An account that was finished is simply logged in; half of one goes.
    let half = FIRST_HALF.load(core::sync::atomic::Ordering::Acquire);
    if half != 0 && user_count() == 1 {
        if id_of(name) == Some(half) && password_unset(name) == Some(false) {
            return if verify(name, password) { Ok(()) } else { Err("The account exists. Type its password.") };
        }
        first_undo(half)?;
    }
    if user_count() != 0 {
        return Err("not the create-user stage");
    }
    create_user_rules(name, password)?;
    let made = adduser_as(name, true).map_err(|e| match e {
        "accounts-on-another-disk" => "Another disk holds accounts. Restart.",
        "another-disk-busy" => DISK_BUSY,
        _ => NOT_CREATED,
    })?;
    FIRST_HALF.store(made.0, core::sync::atomic::Ordering::Release);
    mark_admin(name); // FIRSTUSER (R100): the first user is the ADMINISTRATOR — the role rides the password's flush below
    if set_first_password(name, password).is_err() {
        serial_println!("[login] installer: create-user user={} row made but the password was NOT written (the form stays)", wire_name(name));
        let _ = first_undo(made.0); // a refusal is asked again at the next submit
        return Err(NOT_SAVED);
    }
    keyboot_key_root(name, password); serial_println!("[login] installer: create-user user={} id={} home_created={}", wire_name(name), made.0, made.1); // KEYBOOT (B688): the first administrator's password keys the bound native root (LINE-NEUTRAL append, before this comment; body at the tail)
    Ok(())
}

/// FORMAGAIN (LEDGER SR11149): a first account that the disk did not take is not the person's to try again: this does, for
/// [`FORM_AGAIN_MS`], and only then says it. A second try knows what the first one left.
pub fn installer_create_user_patiently(name: &[u8], password: &[u8]) -> Result<(), &'static str> {
    const FORM_AGAIN_MS: u64 = 25_000;
    let t0 = crate::arch::ms();
    let mut tries = 1u32;
    loop {
        let r = installer_create_user(name, password);
        let over = crate::arch::ms().saturating_sub(t0) >= FORM_AGAIN_MS;
        match r {
            Err(why) if disk_refused(why) && !over => {
                tries += 1;
                serial_println!("[login] installer: create-user user={} not saved ({}): the form tries again, {}", wire_name(name), why, tries);
                #[cfg(feature = "unafs")]
                crate::fs::unafs::nap(500);
            }
            _ => return r,
        }
    }
}

/// Was it the disk, not what was typed? Then the form keeps what was typed.
pub fn disk_refused(why: &str) -> bool {
    matches!(why, NOT_CREATED | NOT_SAVED | DISK_BUSY)
}
const NOT_CREATED: &str = "Could not create the user";
const NOT_SAVED: &str = "Could not save the password";
const DISK_BUSY: &str = "A disk is busy. Try again.";

/// The uid of the account the create-user form made in this boot.
static FIRST_HALF: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// F11: take away the first account whose password never reached the disk, so that the form can be used again.
fn first_undo(uid: u32) -> Result<(), &'static str> {
    let Some(name) = account_of_uid(uid) else { return Ok(()) };
    if password_unset(name.as_bytes()) != Some(true) {
        return Err("This computer has an account. Restart.");
    }
    {
        let mut t = TABLE.lock();
        if let Some(i) = (0..t.count as usize).find(|&i| t.rows[i].uid == uid) {
            t.rows[i].role = ROLE_STANDARD; // an account that was never finished is nobody's administrator
        }
    }
    let r = delete_user_as(name.as_bytes(), Some(uid));
    serial_println!("[login] installer: half-made account uid={} removed={}", uid, r.is_ok());
    r.map(|_| ()).map_err(|_| NOT_SAVED)
}

/// After the create-user form logged the new user in: the desktop ignites for them.
pub fn installer_desktop_ignite() {
    stage_resolve("user-created"); // Words the glass did not take stay: their lock is on the disk (NOLOCK, SR11149)
    firstuser_witness("first-user"); // FIRSTUSER (R100): the flow's one line, at the first user's session
}

fn screen_create_user() {
    FU_PROMPTS.fetch_add(1, core::sync::atomic::Ordering::Relaxed); // FIRSTUSER (R100): the boot's setter prompts — one, the first-user form
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    crate::video::crystal::login::open_create_user();
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    serial_println!("[login] create-user form not built in this image (R77: the stage stays create-user)");
}
/// R77 M3 — the loginst fixture chain, moved verbatim out of [`service`] so it registers with
/// `crate::tests` instead of igniting at boot. Under `tests-at-boot` `service` raises `LOGINST_LIVE`
/// before root's credential ignition (the old order); fired by the verb it raises and drops it itself,
/// so `loginst_settled()` reads true for the whole boot and nothing waits on a chain that never ran.
#[cfg(feature = "loginst")]
fn loginst_chain() {
    use core::sync::atomic::Ordering;
    #[cfg(not(feature = "tests-at-boot"))]
    LOGINST_LIVE.store(true, Ordering::Release);
    // `seat_stage` calls this in the boot's root session, which these fixtures end and several of them ask for: at boot, once.
    static RAN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if cfg!(feature = "tests-at-boot") && RAN.swap(true, Ordering::AcqRel) {
        serial_println!("[tests] login-chain has run in this boot's root session");
        LOGINST_LIVE.store(false, Ordering::Release);
        return;
    }
    { login_rootpw_fixture(); login_bootroot_fixture(); login_adduser_fixture(); login_usermgmt_root_fixture(); login_rootout_fixture(); login_usermgmt_fixture(); login_fixture(); login_hard_fixture(); login_ident_fixture(); login_end_fixture(); login_kown_fixture(); login_rand_fixture(); }
    #[cfg(all(feature = "loginst", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    crate::video::strip::login_press_fixture(b"una", b"correct-horse");
    #[cfg(all(feature = "loginst", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    crate::video::crystal::login::screen_fixture(b"una", b"correct-horse", b"wrong-horse", crate::video::crystal::logout_row_fire, screen_press_via_router, screen_press_route_name()); #[cfg(all(feature = "loginst", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] crate::video::crystal::login::lock_fixture(b"una", b"correct-horse", b"wrong-horse"); #[cfg(feature = "loginst")] LOGINST_LIVE.store(false, Ordering::Release);
    LOGINST_LIVE.store(false, Ordering::Release);
}

/// LOGINFLOW2 M1 — the boot-2 fixture entry: the login screen is up (the `store-has-users` stage); log in as the
/// lane's seeded user through it. Pinned in `x86-login.spec`.
#[cfg(all(feature = "loginst", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn boot2_login_entry() { crate::video::crystal::login::boot2_fixture(b"una", b"correct-horse"); }

/// SETTINGS2 (R75): the create-user form's validation, shared with the Settings Users tab (the same
/// words the installer form shows). `Ok` = name and password are acceptable to create with.
pub fn create_user_rules(name: &[u8], password: &[u8]) -> Result<(), &'static str> {
    if !name_ok(name) {
        return Err("Name: a-z 0-9 _ - , letter first, 8 max");
    }
    if name == ROOT_NAME {
        return Err("root is taken");
    }
    if reserved_name(name) {
        return Err("That name is reserved by the system");
    }
    if password.is_empty() {
        return Err("Type a password");
    }
    Ok(())
}

/// SETTINGS2: the reason the last `users`/`deluser` verb ended with (`listed`, `deleted`, `self`, `root-row`, `last-user`, ...).
pub fn usermgmt_last() -> &'static str {
    *USERMGMT_LAST.lock()
}

/// SETTINGS2: may the set-password screen WRITE `name`'s password? An unset row (the first choice), any row
/// from the root session (Reset password), or the session's own row (Change password).
pub fn setpw_allowed(name: &[u8]) -> bool {
    if password_unset(name) == Some(true) || privileged() { // FIRSTUSER (R100): the administrator's Reset
        return true;
    }
    let mut nb = [0u8; NAME_MAX];
    matches!(whoami(&mut nb), Some(n) if &nb[..n] == name)
}

/// SETTINGS2: write `name`'s password under [`setpw_allowed`] (the screen's entry).
pub fn set_password_checked(name: &[u8], password: &[u8]) -> Result<(), UsersError> {
    if !setpw_allowed(name) {
        return Err(UsersError::Refused);
    }
    set_password(name, password)
}

/// UNAFSX86 (rmbp-ledger B298): `/home/<name>` on whichever backend owns `/`, through the mount table.
///
/// `None` = the root is NOT the native UnaFS volume (a FAT-only card, or no root at all) — the caller
/// keeps the FAT 8.3 path (`HOME/<NAME>`), so a card with no UnaFS partition boots exactly as before.
/// `Some(..)` = the root is native: `/home` and `/home/<name>` are created as directories through
/// `MountTable::create` (idempotent), lowercase because `name_ok` admits only lowercase. THE CONTRACT
/// PREFS and every later home consumer rely on: `/home/<user>` is the same string on both roots
/// (`home_of`), and the mount table — not the caller — decides which medium it lands on.
#[cfg(feature = "unafs")]
fn ensure_home_native(name: &[u8]) -> Option<Result<&'static str, UsersError>> {
    use crate::fs::vfs::{NodeKind, VfsError, KERNEL_PRINCIPAL};
    let mt = crate::fs::bootdisk::live_table();
    if mt.volume_name("/").ok()? != "native" {
        return None;
    }
    let leaf = match core::str::from_utf8(name) {
        Ok(l) => l,
        Err(_) => return Some(Err(UsersError::BadName)),
    };
    let child = alloc::format!("{}/{}", HOME_ROOT, leaf); let owner = home_principal(name); // HOMEPRIV (B528, R109 §2): `user:<name>#<uid>`
    // PATHAUTH2 (SR10257): `/home` is the kernel's (`machine`): only the kernel creates in it, so the home is made AS
    // THE KERNEL and then given its user's row; an existing home whose rows are not the kernel's or this user's
    // (a program's squat, a deleted uid's home) is never adopted — it is held aside under its own rows and a fresh
    // home is made (`pathauth_core::home_verdict`).
    let _ = crate::fs::pathauth::stamp_trees_once(&mt); // PATHAUTH3: a failure is said by the stamp; the kernel's own write goes on (a row-less marker is never trusted)
    let mut verdict = "exists";
    match mt.stat(HOME_ROOT) {
        Ok(st) if st.kind == NodeKind::Dir => {}
        Ok(_) => return Some(Err(UsersError::Volume)),
        Err(VfsError::NoSuchPath) => {
            if mt.create(HOME_ROOT, NodeKind::Dir, KERNEL_PRINCIPAL).is_err() {
                serial_println!("[users] home=/home/{} NOT created reason=native-create volume=unafs", leaf);
                return Some(Err(UsersError::Volume));
            }
        }
        Err(_) => return Some(Err(UsersError::Volume)),
    }
    match mt.stat(&child) {
        Ok(st) if st.kind == NodeKind::Dir => {
            if let Some(want) = owner.as_deref() {
                let row_r = home_owner_of(&mt, &child); let row = row_r.as_ref().ok().cloned().flatten(); // PATHAUTH3 rev3: an unreadable row is doubt, never "no row"
                let (inside, walk) = if row.as_deref() == Some(want) { (alloc::vec::Vec::new(), pathauth_core::HomeWalk::Done) } else { home_inside_rows(&mt, &child) }; let overflow = walk == pathauth_core::HomeWalk::OverCap;
                let setup = pathauth_core::home_setup(row_r.as_ref().map(|r| r.as_deref()).map_err(|_| ()), inside.iter().map(|s| s.as_str()), walk, want);
                if setup == pathauth_core::HomeSetup::Refuse { serial_println!("[users] home=/home/{} setup refused reason=unreadable (doubt: nothing renamed; asked again at the next login)", leaf); return Some(Err(UsersError::Volume)); }
                if setup == pathauth_core::HomeSetup::Act(pathauth_core::Home::Hold) {
                    let Some(held) = (0..100).map(|k| alloc::format!("{}/.held-{}-{}", HOME_ROOT, leaf, k)).find(|h| mt.stat(h).is_err()) else {
                        serial_println!("[users] home=/home/{} NOT held reason=no-free-name (refused)", leaf);
                        return Some(Err(UsersError::Volume));
                    };
                    // HELDHOME (SR10305): closed, recorded and moved in ONE commit; a failure leaves it where it was, asked again at the next login
                    let was_uid = row.as_deref().map(home_owner_uid).and_then(|u| u.parse().ok()).or_else(|| id_of(name)).unwrap_or(0);
                    if crate::fs::heldhome::set_aside(&child, Some(&held), leaf, row.as_deref(), was_uid).is_err() || mt.create(&child, NodeKind::Dir, KERNEL_PRINCIPAL).is_err() {
                        serial_println!("[users] home=/home/{} NOT held reason=native-rename (refused)", leaf);
                        return Some(Err(UsersError::Volume));
                    }
                    serial_println!("[users] home={} held={} row={} inside_foreign={} -> fresh home", leaf, held, row.as_deref().unwrap_or("none"), overflow || inside.iter().any(|r| r != want && r != pathauth_core::MACHINE_OWNER));
                    // HELDHOME (SR10305): said on the glass too, whole (a dialog), at the login that set it aside; kept over a Log
                    // Out that comes before the answer
                    screen_notice_kept(id_of(name).map_or(0, |u| u + 1), pathauth_core::FILES_ASIDE.title.as_bytes(), pathauth_core::FILES_ASIDE.text.as_bytes());
                    verdict = "created";
                }
            }
        }
        Ok(_) => return Some(Err(UsersError::Volume)),
        Err(VfsError::NoSuchPath) => {
            if mt.create(&child, NodeKind::Dir, KERNEL_PRINCIPAL).is_err() {
                serial_println!("[users] home=/home/{} NOT created reason=native-create volume=unafs", leaf);
                return Some(Err(UsersError::Volume));
            }
            verdict = "created";
        }
        Err(_) => return Some(Err(UsersError::Volume)),
    }
    serial_println!("[users] home=/home/{} {} volume=unafs", leaf, verdict); home_owner_row(&mt, &child, leaf, owner.as_deref(), verdict); home_kernel_rows(&mt, &child, leaf, owner.as_deref()); // SMALLFIX9 (B533): the kernel-made files inside the home gain the same row. HOMEPRIV (B528): a home with no owner row gains one, once (`[users] home=<name> owner=set`). ⚠ LINE-NEUTRAL fold
    Some(Ok(verdict))
}

// =========================================================================================
// BOOT80 (rmbp-ledger B350) — the two steps between the store's load and the stage, named
// =========================================================================================

/// The root volume's first bind (the UnaFS mount on the card image) and the type database's seed
/// (FILETYPE, B307), each its own `[boot] step=` line. Boot 21 spent ~60 s silently in the seed: 54
/// UnaFS transactions, each rewriting the whole refcount map one sector per command.
fn boot80_root_and_seed() {
    let s = crate::fs::bootstep::begin("root-mount", "Mounting the system volume");
    let mt = crate::fs::bootdisk::live_table(); crate::fs::bootstep::witness("mount-table"); // SPLASHSTALL (B510): the OVER line's `last=`
    let attrs = mt.list_attrs("/", crate::fs::vfs::KERNEL_PRINCIPAL).is_ok();
    s.end(if attrs { "root=attrs" } else { "root=plain" });
    // PATHAUTH3 (SR10257): the kernel's trees are stamped HERE, the boot's own step right after the root's first bind
    // and before the stage — never on a ring-3 call's back. A failure latches (fs::pathauth::stamp_trees_once).
    let t = crate::fs::bootstep::begin("tree-stamp", "Securing the system folders");
    let _ = match crate::fs::pathauth::stamp_trees_once(&mt) {
        Ok(()) => t.end("ok"),
        Err(w) => t.end(w),
    };
    // FILETYPES (B423, R80/R93): the type registry is no longer written at boot — `login ok` builds it
    // (`assoc::owe`); before then the registrants answer from their compiled-in resources.
}

/// BOOT80 (`tests boot80`): re-read the users store from its volume — `dat` when `USERS.DAT` (or the
/// interrupted swap's `USERS.NEW`) is there, `none` when the volume has neither, `nomount` when it does not mount.
pub fn boot80_store_probe() -> &'static str {
    match store_mount() {
        Ok(fs) => match (read_root_file(&fs, USERS_FILE), read_root_file(&fs, USERS_TMP_FILE)) { (Ok(Some(_)), _) | (_, Ok(Some(_))) => "dat", (Ok(None), Ok(None)) => "none", _ => "unreadable" }, // BUSYKERNEL (SR10235): a read error is its own answer
        Err(_) => "nomount",
    }
}

/// INSTALLBARE (R86): this boot resolved to the login screen (boot 2) — `boot::phase` reads it (pure).
pub fn boot2_resolved() -> bool {
    BOOT2.load(core::sync::atomic::Ordering::Acquire)
}


// =========================================================================================
// FIRSTUSER (rmbp-ledger B409, R100) — THE MAC'S FIRST BOOT: THE FIRST USER IS THE ADMINISTRATOR
// =========================================================================================
//
// Peter, 2026-10-06 (R100, amending R77): "we can move to the mac boot process since i don't expect root will be
// used by people". The first boot's one prompt is the first-user form; that user is the ADMINISTRATOR (the row's
// role byte); root is an internal principal with no row and no password (`create_row`/`set_password` refuse the
// name, `login_root` refuses). The privileged paths ask ONE question, [`admin_authority`], and say the answer.

/// The row's role byte (offset 115). Every row written before FIRSTUSER reads `ROLE_STANDARD`.
pub const ROLE_STANDARD: u8 = 0;
pub const ROLE_ADMIN: u8 = 1;

/// A user's role (R100): the administrator may install, update, unlock the boot FAT and manage users.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Standard,
    Admin,
}

impl Role {
    pub fn word(self) -> &'static str {
        match self {
            Role::Standard => "standard",
            Role::Admin => "admin",
        }
    }
}

/// The setter prompts this boot put on the glass before its Desktop (R100: one — the first-user form; zero on a later boot).
static FU_PROMPTS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// The R77->R100 migration ran on this boot's store (said on its own line; the witness reads it).
static FU_MIGRATED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The refusal every root-credential write takes (R100), said once per caller kind.
fn root_locked_refusal(op: &str) -> UsersError {
    serial_println!("[users] {} user=root REFUSED reason=locked (R100: root is an internal principal; no row, no password)", op);
    UsersError::Refused
}

/// `name`'s role, or `None` for no such row.
pub fn role_of(name: &[u8]) -> Option<Role> {
    let t = TABLE.lock();
    (0..t.count as usize).find(|&i| t.rows[i].name() == name).map(|i| if t.rows[i].role == ROLE_ADMIN { Role::Admin } else { Role::Standard })
}

/// Mark `name` the administrator IN RAM; the next flush (the first password's) carries it to the card.
fn mark_admin(name: &[u8]) {
    let mut t = TABLE.lock();
    if let Some(i) = (0..t.count as usize).find(|&i| t.rows[i].name() == name) {
        t.rows[i].role = ROLE_ADMIN;
    }
    drop(t);
    serial_println!("[users] role user={} role=admin (R100: the first user is the administrator)", wire_name(name));
}

/// Set `name`'s role and publish (Settings > Users' Admin toggle). The last administrator is never demoted.
pub fn set_role(name: &[u8], role: Role) -> Result<(), UsersError> {
    let mut t = TABLE.lock();
    if !t.loaded || !acct_known() { // BUSYACCOUNTS (SR10241): no account change while the store is not known
        return Err(UsersError::Volume);
    }
    let Some(i) = (0..t.count as usize).find(|&i| t.rows[i].name() == name) else { return Err(UsersError::Refused) };
    if role == Role::Standard && !pathauth_core::leaves_an_admin(t.rows[i].role == ROLE_ADMIN, admins_in(&t)) {
        return Err(UsersError::Refused);
    }
    let saved = t.rows[i];
    t.rows[i].role = if role == Role::Admin { ROLE_ADMIN } else { ROLE_STANDARD };
    match flush(&mut t) {
        Ok(()) => {
            drop(t);
            serial_println!("[users] role user={} role={}", wire_name(name), role.word());
            Ok(())
        }
        Err(e) => {
            t.rows[i] = saved;
            Err(e)
        }
    }
}

fn admins_in(t: &Table) -> usize {
    (0..t.count as usize).filter(|&j| t.rows[j].role == ROLE_ADMIN && t.rows[j].name() != ROOT_NAME).count()
}

/// The first administrator's name (the store's order), copied into `out`.
pub fn admin_name(out: &mut [u8; NAME_MAX]) -> Option<usize> {
    let t = TABLE.lock();
    let i = (0..t.count as usize).find(|&i| t.rows[i].role == ROLE_ADMIN && t.rows[i].name() != ROOT_NAME)?;
    let n = t.rows[i].name();
    out[..n.len()].copy_from_slice(n);
    Some(n.len())
}

/// The open session is an administrator's (pure).
pub fn admin_session() -> bool {
    let mut nb = [0u8; NAME_MAX];
    matches!(whoami(&mut nb), Some(n) if role_of(&nb[..n]) == Some(Role::Admin))
}

/// May the caller manage users and the machine? An administrator's session, or the SYSTEM principal (the boot
/// before any login: the installer's own first-user form, the serial door before login) — the verbs that were
/// root-only read this (pure).
pub fn privileged() -> bool {
    root_session() || admin_session()
}

/// **THE ADMINISTRATOR'S AUTHORITY (R100).** Every privileged path (`install ssd --write`, Settings > Users, the
/// updater and R99's boot-FAT unlock when they land) asks this once and the wire says the answer:
/// `[auth] admin=<name> for=<action>` — or, on a machine with no administrator yet (no store, a QEMU lane, the
/// first boot before its form), `[auth] admin=system for=<action>`; else `[auth] refused … reason=…`.
pub fn admin_authority(action: &str) -> Result<(), &'static str> {
    let mut nb = [0u8; NAME_MAX];
    if let Some(n) = whoami(&mut nb) {
        if role_of(&nb[..n]) == Some(Role::Admin) {
            serial_println!("[auth] admin={} for={}", wire_name(&nb[..n]), action);
            return Ok(());
        }
        serial_println!("[auth] refused for={} principal=user:{} reason=not-admin (R100)", action, wire_name(&nb[..n]));
        return Err("not-admin");
    }
    let mut ab = [0u8; NAME_MAX];
    if TABLE.lock().loaded && admin_name(&mut ab).is_some() {
        serial_println!("[auth] refused for={} principal=system reason=no-admin-session (R100: log in as the administrator)", action);
        return Err("no-admin-session");
    }
    if nobody_refuses(action) {
        return Err(if accounts_unread(action) { UNREAD } else { "no-accounts" });
    }
    serial_println!("[auth] admin=system for={} (R100: no administrator on this machine yet)", action);
    Ok(())
}

/// R77 -> R100 at the store's load: a store with root's row, or with users and no administrator, promotes its
/// first user to administrator and drops root's row (root locked). Review 844881e79, condition 4 (SR10298): with no root
/// row the first user is promoted only while no account was ever deleted (else it is not the machine's first, and the
/// load says so and changes nothing), and whoever is promoted is told at their next login. Idempotent; the RAM table is R100's this boot
/// even when the card refuses the write (`persisted=0`: the next write carries it).
pub fn migrate_r100() {
    static REG: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if !REG.swap(true, core::sync::atomic::Ordering::AcqRel) { crate::tests::register("firstuser", firstuser_selftest); } // FIRSTUSER: `tests firstuser`, once
    let mut t = TABLE.lock();
    if !t.loaded {
        return;
    }
    let cnt = t.count as usize;
    let root_i = (0..cnt).find(|&i| t.rows[i].name() == ROOT_NAME);
    let admin_i = (0..cnt).find(|&i| t.rows[i].name() != ROOT_NAME && t.rows[i].role == ROLE_ADMIN);
    let first_i = (0..cnt).find(|&i| t.rows[i].name() != ROOT_NAME);
    if root_i.is_none() && (admin_i.is_some() || first_i.is_none()) {
        return;
    }
    if let (None, Some(i)) = (root_i, first_i) {
        if !pathauth_core::first_is_the_first(t.rows[i].uid, t.next_uid, cnt) {
            drop(t);
            serial_println!("[users] no administrator in the store and accounts were deleted: nobody is promoted (SR10298)");
            return;
        }
    }
    let pick = admin_i.or(first_i);
    let made = if admin_i.is_none() { pick.map(|i| t.rows[i].uid) } else { None };
    let mut ab = [0u8; NAME_MAX];
    let mut al = 0;
    if let Some(i) = pick {
        t.rows[i].role = ROLE_ADMIN;
        let n = t.rows[i].name();
        al = n.len();
        ab[..al].copy_from_slice(n);
    }
    if let Some(ri) = root_i {
        for j in ri..cnt - 1 {
            t.rows[j] = t.rows[j + 1];
        }
        t.rows[cnt - 1] = UserRec::EMPTY;
        t.count -= 1;
    }
    let persisted = flush(&mut t).is_ok();
    drop(t);
    if let Some(uid) = made {
        STOPPED.lock().push((uid, &pathauth_core::ADMIN_MADE));
    }
    FU_MIGRATED.store(true, core::sync::atomic::Ordering::Release);
    serial_println!(
        "[users] migrated R77->R100 admin={} root=locked persisted={} (R100: the first user is the administrator; root has no row)",
        if al == 0 { "none" } else { wire_name(&ab[..al]) }, persisted as u8
    );
}

/// The login window's word for the witness: `users` + `power` as the glass carries them (`none` with no glass).
fn login_window_word() -> (&'static str, bool) {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        crate::video::crystal::loginwindow::word()
    }
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        ("none", false)
    }
}

/// `:: FIRSTUSER: flow=mac first_user=<name> role=admin root=locked prompts=<n> login_window=<w> -> PASS ::` — at the
/// first user's session (`first-user`: one prompt), at a later boot's login window (`login-window`: none), and by `tests firstuser`.
pub fn firstuser_witness(why: &str) {
    let mut ab = [0u8; NAME_MAX];
    let an = admin_name(&mut ab);
    let root_locked = password_unset(ROOT_NAME).is_none();
    let prompts = FU_PROMPTS.load(core::sync::atomic::Ordering::Relaxed);
    let (lw, lw_ok) = login_window_word();
    let want = match why { "first-user" => Some(1), "login-window" => Some(0), _ => None };
    let prompts_ok = want.map_or(prompts <= 1, |w| prompts == w);
    let ok = an.is_some() && root_locked && prompts_ok && lw_ok;
    if !ok || !crate::boot::session_fold() { serial_println!( // CONTINUEREST (rmbp-ledger B1121): an ok line folds on the session press; a FAIL always prints
        ":: FIRSTUSER: flow=mac first_user={} role={} root={} prompts={} login_window={} migrated={} at={} -> {} ::",
        an.map(|n| wire_name(&ab[..n])).unwrap_or("none"), if an.is_some() { "admin" } else { "NONE" }, if root_locked { "locked" } else { "ROW" },
        prompts, lw, FU_MIGRATED.load(core::sync::atomic::Ordering::Acquire) as u8, why, crate::tests::boot_word(ok) // SMALLFIX7 (B501): `tests firstuser` carries the verdict
    ); }
}

fn firstuser_selftest() {
    firstuser_witness("tests");
}

/// `[serialdoor] principal=<system or name>` — the principal the serial door's shell runs as, said when it changes
/// (R100: the administrator's session once one is open; the system principal before login).
pub fn serialdoor_principal_note() {
    static LAST: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(u64::MAX);
    let mut nb = [0u8; NAME_MAX];
    let n = whoami(&mut nb);
    let mut key = 0u64;
    if let Some(n) = n {
        for &b in &nb[..n] { key = (key << 8) | b as u64; }
    }
    if LAST.swap(key, core::sync::atomic::Ordering::AcqRel) == key {
        return;
    }
    match n {
        Some(n) => serial_println!("[serialdoor] principal={} role={} (R100: the logged-in session)", wire_name(&nb[..n]), role_of(&nb[..n]).map(|r| r.word()).unwrap_or("none")),
        None => serial_println!("[serialdoor] principal=system (R100: no session is open)"),
    }
}

// ==================================================================================// BOOTFATSEAM (rmbp-ledger B453, SECREVIEW F3, R99) — the store on UnaFS `/system` (tail)
// =========================================================================================
// The store LOADS from the FAT exactly as before (`try_load`: the bare-boot path, before the root binds — the
// installer's boot reads it there). The first pass after the root binds SEATS it: on a native root (the boot FAT is
// sacred) `/system/USERS.DAT` is the store from then on — adopted when it is there (kernel-owned), else written ONCE
// from the FAT-loaded table (the migration). The FAT copy is never written again; it stays, read-only, for the
// installer's bare-boot path, and the wire says so. A FAT-root boot (no UnaFS: the FAT is `/`) keeps the FAT store.

const SEAT_UNKNOWN: u8 = 0;
const SEAT_FAT: u8 = 1;
const SEAT_UNAFS: u8 = 2;
static SEAT: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(SEAT_UNKNOWN);
/// `tests bootfatseam`: how the UnaFS store came to be (`unafs` adopted, `migrated` from the FAT, `fresh`, `-`).
static SEAT_SRC: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// The first users pass after the root binds (`root_credential_ignition`): seat the store. Idempotent.
pub fn seat_on_root() {
    use core::sync::atomic::Ordering;
    if SEAT.load(Ordering::Acquire) != SEAT_UNKNOWN {
        return;
    }
    let _ = crate::fs::bootdisk::live_table(); // binds the root (arms R99 on a native one) BEFORE the table lock is taken
    let t = TABLE.lock();
    if !t.loaded {
        return;
    }
    drop(t); // BUSYACCOUNTS (SR10241): the seat is read by `service` alone (`seat_pass`, outside the lock); nothing here reads
}

/// `tests bootfatseam`'s `users=`: `unafs`, `fat` (a FAT-root boot), or `-` (not seated yet).
pub fn seat_word() -> &'static str {
    match SEAT.load(core::sync::atomic::Ordering::Acquire) {
        SEAT_UNAFS => "unafs",
        SEAT_FAT => "fat",
        _ => "-",
    }
}

fn seat_with(t: &mut Table) -> u8 {
    use core::sync::atomic::Ordering;
    let s = SEAT.load(Ordering::Acquire);
    if s != SEAT_UNKNOWN {
        return s;
    }
    let _ = t;
    SEAT.store(SEAT_FAT, Ordering::Release); // BUSYACCOUNTS (SR10241): called by `seat_pass` ONLY when the root is settled and not native
    serial_println!("[users] seat store=fat:/USERS.DAT (no UnaFS root: the FAT is /) ::");
    SEAT_FAT
}

// BUSYACCOUNTS (SR10241): LINE-NEUTRAL pad (panic Locations below stay put)
// BUSYACCOUNTS (SR10241): LINE-NEUTRAL pad (panic Locations below stay put)
// BUSYACCOUNTS (SR10241): LINE-NEUTRAL pad (panic Locations below stay put)
// BUSYACCOUNTS (SR10241): LINE-NEUTRAL pad (panic Locations below stay put)
// BUSYACCOUNTS (SR10241): LINE-NEUTRAL pad (panic Locations below stay put)
// BUSYACCOUNTS (SR10241): LINE-NEUTRAL pad (panic Locations below stay put)
// BUSYACCOUNTS (SR10241): LINE-NEUTRAL pad (panic Locations below stay put)
// BUSYACCOUNTS (SR10241): LINE-NEUTRAL pad (panic Locations below stay put)
// BUSYACCOUNTS (SR10241): LINE-NEUTRAL pad (panic Locations below stay put)
// BUSYACCOUNTS (SR10241): LINE-NEUTRAL pad (panic Locations below stay put)
// BUSYACCOUNTS (SR10241): LINE-NEUTRAL pad (panic Locations below stay put)
// BUSYACCOUNTS (SR10241): LINE-NEUTRAL pad (panic Locations below stay put)

/// `flush` on a native root: the same image, published to `/system/USERS.DAT` (temp, read back, swap).
fn flush_unafs(t: &mut Table) -> Result<(), UsersError> {
    store_id_ready()?;
    let mut img = [0u8; USERS_IMAGE_MAX];
    t.seq = t.seq.wrapping_add(1);
    let n = serialize_into(t.seq, t.next_uid, &t.rows[..t.count as usize], &mut img);
    if let Err(why) = crate::fs::sysleaf::publish(USERS_FILE, USERS_TMP_FILE, &img[..n]) {
        serial_println!("[users] save store=unafs:/system/USERS.DAT FAILED reason={} ::", why);
        screen_notice(b"Storage error", b"changes were not saved");
        return Err(UsersError::Volume);
    }
    let p = parse_image(&img[..n])?;
    if p.seq != t.seq || p.count + p.half.is_some() as u8 != t.count || p.next_uid != t.next_uid {
        return Err(UsersError::Volume);
    }
    Ok(())
}

/// SESSIONGEN (rmbp-ledger B462, PERFREVIEW F3's follow-up) — moved under `SESSION_LOCAL` by the two writers
/// (login, logout), so a per-pass "did the session change" is one load (`prefs::SessionSeen`), not a locked
/// `whoami` and a locked compare.
pub static SESSION_GEN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

// =========================================================================================
// HOMEPRIV (rmbp-ledger B528, R109 §2) — `/home/<name>` is its user's. TAIL-APPENDED under `unafs`: this file is in
// the default image and its panic Locations are line-pinned (the LOGINFLOW note above), so the three call sites in
// `ensure_home_native` and the `tests users` registration are line-neutral folds and every body is here.
//
// The leaf is created AS `user:<name>#<uid>` (the principal both arches mint for a session user), so
// `vfs::NativeBackend::create`'s one owner-row writer records it with no `grants:` row — the private-create shape.
// A home that predates this (or that a kernel retry made) gains the row at the next `ensure_home` (login, adduser)
// through `MountTable::set_attr` at kernel authority, ROOTACL's migration shape (`rootacl::stamp`), only when the
// row is ABSENT. The refusal is not here: `unafs::read_authz` denies a principal that is neither the owner nor a
// read grantee, which is what `MountTable::list_as` / `open_read` ask. The FAT fallback never reaches this code.
// =========================================================================================

/// HOMEPRIV: the owner value of `name`'s home — `user:<name>#<uid>` — or `None` for a name with no row (root).
#[cfg(feature = "unafs")]
fn home_principal(name: &[u8]) -> Option<alloc::string::String> {
    let n = core::str::from_utf8(name).ok()?;
    id_of(name).map(|uid| alloc::format!("user:{}#{}", n, uid))
}

/// HOMEPRIV: the `owner` row on `path`, read at kernel authority: `Ok(Some(row))`, `Ok(None)` when the key is
/// absent (the native arm's `Backend("no-attr")`), `Err` for any other failure (nothing is written on that).
#[cfg(feature = "unafs")]
fn home_owner_of(mt: &crate::fs::vfs::MountTable, path: &str) -> Result<Option<alloc::string::String>, crate::fs::vfs::VfsError> {
    use crate::fs::vfs::{AttrValue, VfsError, KERNEL_PRINCIPAL};
    match mt.get_attr(path, "owner", KERNEL_PRINCIPAL) {
        Ok(AttrValue::Str(s)) => Ok(Some(s)),
        Ok(_) => Ok(Some(alloc::string::String::from("?"))), // a non-string row is still a row: never overwritten
        Err(VfsError::Backend("no-attr")) => Ok(None),
        Err(e) => Err(e),
    }
}

/// HOMEPRIV: the uid an owner value names (`user:<name>#<uid>` → `<uid>`), `"none"` when it names none.
#[cfg(feature = "unafs")]
fn home_owner_uid(row: &str) -> &str {
    match row.strip_prefix("user:").and_then(|r| r.rsplit_once('#')) {
        Some((_, uid)) if !uid.is_empty() => uid,
        _ => "none",
    }
}

/// HOMEPRIV: give the home at `path` its owner row when it has none — idempotent, said once per home. `verdict` is
/// `ensure_home_native`'s (`created` when a kernel retry made the leaf, `exists` for the migration).
#[cfg(feature = "unafs")]
fn home_owner_row(mt: &crate::fs::vfs::MountTable, path: &str, leaf: &str, owner: Option<&str>, verdict: &str) {
    use crate::fs::vfs::{AttrValue, KERNEL_PRINCIPAL};
    let Some(want) = owner else { return };
    match home_owner_of(mt, path) {
        Ok(None) => {}
        Ok(Some(r)) if r == pathauth_core::MACHINE_OWNER => {} // PATHAUTH2 (SR10257): made by the kernel under `/home` (create_row); now its user's
        _ => return, // this user's row already (a foreign one was held aside by `ensure_home_native`), or the read failed
    }
    match mt.set_attr(path, "owner", AttrValue::Str(alloc::string::String::from(want)), KERNEL_PRINCIPAL) {
        Ok(()) => serial_println!("[users] home={} owner=set uid={} was={}", leaf, home_owner_uid(want), verdict),
        Err(e) => serial_println!("[users] home={} owner=FAILED reason={:?} (the home stays public)", leaf, e),
    }
}

/// HOMEPRIV (`tests users`): the subject's home carries `owner=user:<n>#<uid>`, the owner lists it, and the
/// store's other existing user is refused the list by the ACL (`-EACCES`); no other user → that probe SKIPs.
#[cfg(feature = "unafs")]
fn homepriv_fixture() {
    use crate::fs::vfs::VfsError;
    let mt = crate::fs::bootdisk::live_table();
    if mt.volume_name("/").ok().as_deref() != Some("native") {
        serial_println!(":: HOMEPRIV: root=fat home_owner=n/a -> SKIP (a FAT root carries no owner row, SO35) ::");
        return;
    }
    let names: alloc::vec::Vec<alloc::vec::Vec<u8>> = {
        let t = TABLE.lock();
        (0..t.count as usize).map(|i| t.rows[i].name().to_vec()).filter(|n| n.as_slice() != ROOT_NAME).collect()
    };
    let mut nb = [0u8; NAME_MAX];
    let session = whoami(&mut nb).map(|n| nb[..n].to_vec()).filter(|n| id_of(n).is_some());
    let subj = session
        .or_else(|| names.iter().find(|n| n.as_slice() == b"una").cloned())
        .or_else(|| names.first().cloned());
    let Some(subj) = subj else {
        serial_println!(":: HOMEPRIV: home_owner=n/a -> SKIP (no user in the store) ::");
        return;
    };
    let leaf = core::str::from_utf8(&subj).unwrap_or("?");
    let home = alloc::format!("{}/{}", HOME_ROOT, leaf);
    let ensured = ensure_home(&subj).is_ok();
    let want = home_principal(&subj);
    let row = home_owner_of(&mt, &home).ok().flatten();
    let owned = row.is_some() && row == want;
    let uid = row.as_deref().map(home_owner_uid).unwrap_or("none");
    let self_list = want.as_deref().map(|p| mt.list_as(&home, p).is_ok()).unwrap_or(false);
    let other = names.iter().find(|n| n.as_slice() != subj.as_slice());
    let (cross, cross_ok) = match other {
        None => (alloc::string::String::from("list as <other> -> SKIP(no-second-user)"), true),
        Some(o) => {
            let on = core::str::from_utf8(o).unwrap_or("?");
            match home_principal(o) {
                None => (alloc::format!("list as {} -> SKIP(no-uid)", on), true),
                Some(op) => match mt.list_as(&home, &op) {
                    Err(VfsError::Denied) => (alloc::format!("list as {} -> EACCES", on), true),
                    Ok(_) => (alloc::format!("list as {} -> ADMITTED", on), false),
                    Err(e) => (alloc::format!("list as {} -> {:?}", on, e), false),
                },
            }
        }
    };
    let pass = ensured && owned && self_list && cross_ok;
    serial_println!(
        ":: HOMEPRIV: home=/home/{} home_owner={} self_list={} {} -> {} :: row={} ensured={} ::",
        leaf,
        uid,
        if self_list { "ok" } else { "REFUSED" },
        cross,
        if pass { "PASS" } else { "FAIL" },
        row.as_deref().unwrap_or("none"),
        ensured,
    );
}

/// SMALLFIX9 (rmbp-ledger B533, HOMEPRIV's owed note) — THE KERNEL-MADE FILES INSIDE A HOME. `NativeBackend::create`
/// writes an `owner` row only for a non-kernel creator, so what the kernel makes inside `/home/<name>` at kernel
/// authority — the settings folder and its domain files (`prefs::path`, `<home>/settings/<domain>`, R98) and Holocron's
/// store (`<home>/.holocron`, `holocron_core::root::DIR`, and its `.ring`) — carries no row, and `unafs::read_authz`
/// answers Permit for an ownerless object to every principal that knows the path. Each such object, the folder and
/// its direct children, gains `owner=<the home's owner>` through `home_owner_of` / `MountTable::set_attr` at kernel
/// authority — HOMEPRIV's own migration shape: written only where the row is ABSENT, never over a row (a user
/// program's own file already carries this user's; a deleted uid's row stays). The home's user runs as the same
/// `user:<name>#<uid>` principal (x86 `attrsurf_principal`), so the files stay its own to read and write; the kernel
/// reads them at `KERNEL_PRINCIPAL` as before. Runs at every `ensure_home` (login, adduser); a file the kernel makes
/// mid-session is stamped at the next one. One line, only when a row was written or refused:
/// `[users] home=<name> kernel-files stamped=<n> already=<n> failed=<n>`.
#[cfg(feature = "unafs")]
fn home_kernel_rows(mt: &crate::fs::vfs::MountTable, home: &str, leaf: &str, owner: Option<&str>) {
    use crate::fs::vfs::{AttrValue, NodeKind, KERNEL_PRINCIPAL};
    let Some(want) = owner else { return };
    let (mut stamped, mut already, mut failed) = (0u32, 0u32, 0u32);
    let mut one = |p: &str| match home_owner_of(mt, p) {
        Ok(None) => match mt.set_attr(p, "owner", AttrValue::Str(alloc::string::String::from(want)), KERNEL_PRINCIPAL) {
            Ok(()) => stamped += 1,
            Err(_) => failed += 1,
        },
        Ok(Some(_)) => already += 1,
        Err(_) => {}
    };
    // PATHAUTH2 (SR10257): every row-less entry of the home, a bounded walk (depth 3, at most 512 entries) — was
    // `settings` and `.holocron` only, so a kernel-made `.Trash`, `.config` or `Desktop` stayed public.
    let _ = NodeKind::Dir;
    let mut stack: alloc::vec::Vec<(alloc::string::String, u32)> = alloc::vec![(alloc::string::String::from(home), 0)];
    let mut seen = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(ents) = mt.read_dir_kinds(&dir) else { continue };
        for (n, kind) in ents {
            if seen >= HOME_WALK_MAX {
                break;
            }
            seen += 1;
            let p = alloc::format!("{}/{}", dir, n);
            one(&p);
            if kind == NodeKind::Dir && depth + 1 < HOME_WALK_DEPTH {
                stack.push((p, depth + 1));
            }
        }
    }
    if stamped + failed > 0 {
        serial_println!("[users] home={} kernel-files stamped={} already={} failed={}", leaf, stamped, already, failed);
    }
}

// =========================================================================================
// KEYBOOT (rmbp-ledger B688) — the keyed root's PRE-BOOT UNLOCK hold, the first administrator KEYS the root, and
// the recovery words' one showing. TAIL-APPENDED; the call sites are line-neutral folds: [`service`]'s store-ready
// line (the hold), [`installer_create_user`]'s witness line (the keying), `passwd`'s ring_rekey line and the login
// screen's change form (the rekey: the slot re-wrapped for the new password).
//
// THE HOLD. The users store loads from the boot FAT and the root binds after it (`boot80_root_and_seed`, the first
// `vfs_mount_table`). On the first store-ready pass [`keyboot_hold`] asks `unafs::keyboot_probe` whether the root
// candidate carries a key slot. Unkeyed (every volume before KEYBOOT): one line, no hold, the boot as before.
// Keyed: the login screen's UNLOCK form opens (it is the first screen, so the splash gives the glass up to it) and
// `service` returns on every pass until `unafs::unlock_root` has bound the root with its key — BEFORE anything
// binds the root. The hold has no bound: the person at the keyboard types. Boot order is BP-boot's, with the hold
// between the store-wait and users-load steps.
//
// THE KEYING. `installer_create_user` (R100: the first user is the administrator) writes the password, then
// [`keyboot_key_root`] seals a fresh slot with it (`keyring::volkey_seal` at `RING_KDF_*`, Argon2id on the login
// worker) and writes it through the ONE mount (`set_key_slot`: sector 0 untouched). Only a native UnaFS root that
// is bound and unkeyed, only in an image that carries the unlock form (the same gate as the hold — a build that
// could not unlock never keys). The 24 words wait here, wiped on drop, until the screen takes them ONCE.
// =========================================================================================

#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
const KB_PASS: u8 = 1;
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
const KB_HELD: u8 = 2;
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
const KB_OPENED: u8 = 3;
/// KEYBOOT: 0 unprobed, [`KB_PASS`] (unkeyed or no root: no hold), [`KB_HELD`], [`KB_OPENED`].
#[allow(dead_code)] // READSIDE3: read only by the builds that compile the unlock form
static KB_HOLD: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
#[allow(dead_code)] // READSIDE3: read only by the builds that compile the unlock form
static KB_HOLD_T0: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
/// KEYBOOT: the recovery words of the slot this boot wrote, until the screen takes them (once).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
static KB_WORDS: Mutex<Option<::unafs::RecoveryWords>> = Mutex::new(None);
/// Whose lock they open (its account name).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
static KB_WORDS_OF: Mutex<alloc::vec::Vec<u8>> = Mutex::new(alloc::vec::Vec::new());
/// KEYBOOT: how many times words were taken for the glass.
static KB_WORDS_TAKEN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// KEYBOOT: how many times words were taken for the glass this boot (`tests keyboot`'s `words_shown_once=`).
pub fn keyboot_words_taken() -> u32 {
    KB_WORDS_TAKEN.load(core::sync::atomic::Ordering::Relaxed)
}


/// KEYBOOT: the first administrator's password keys the bound native root (see the section head). Every refusal is
/// one `[keyboot] root not keyed reason=` line and leaves the volume as it was.
fn keyboot_key_root(name: &[u8], password: &[u8]) {
    #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        if !KB_FIRSTUSER { // KEYBOOT2 (B810): the image may defer the first-user keying (KEYBOOT3 B856: UNAOS_KEYBOOT_DEFER=1 -> feature keyboot_defer; the const at the file tail)
            return serial_println!("[keyboot] first-user keying=deferred user={} (UNAOS_KEYBOOT_DEFER=1: the root stays unkeyed; keying from Settings > Security is owed)", wire_name(name));
        }
        let why = |r: &str| serial_println!("[keyboot] root not keyed user={} reason={} (the volume is unchanged)", wire_name(name), r);
        if role_of(name) != Some(Role::Admin) {
            return why("not-the-administrator");
        }
        if !crate::fs::sysleaf::active() {
            return why("no-native-root");
        }
        let Some(h) = crate::fs::unafs::mount_bound_handle() else {
            return why("no-bound-root");
        };
        match crate::fs::unafs::with_unafs_read(|fs| fs.key_slot().is_some()) {
            Ok(false) => {}
            Ok(true) => return why("already-keyed"),
            Err(_) => return why("mount"),
        }
        let kdf = ::unafs::KdfParams { m_kib: una_abi::RING_KDF_M_KIB, t: una_abi::RING_KDF_T, p: una_abi::RING_KDF_P };
        let t0 = crate::arch::ms();
        let (slot, words) = match keyboot_seal(password, kdf) { // SR9675: `keyring` rides `lumen`; keyboot_seal (file tail) carries its cfg
            Some(Ok(x)) => x,
            Some(Err(::unafs::KeySlotError::NoMemory)) => return why("kdf-memory"),
            Some(Err(_)) => return why("seal"), None => return why("no-keyring"), // no `lumen`: no keyring module, so no slot is sealed
        };
        let seal_ms = crate::arch::ms().saturating_sub(t0); crate::fs::unafs::keyboot_adopt(h, slot.unwrap(&::unafs::Unlock::Recovery(words.as_str())).ok()); // crawl B 2: the open root's key, parked BEFORE the slot lands (the words' HKDF unwrap, no second Argon2id), so this boot's rebinds open the keyed root
        *KB_OWED.lock() = Some(Owed { slot, words, handle: h, name: name.to_vec() });
        if keyboot_save_owed() {
            serial_println!(
                "[keyboot] root keyed user={} handle={:?} kdf=argon2id m={}KiB t={} p={} seal_ms={} words=held-for-the-glass (shown once there; never on the wire)",
                wire_name(name), h, kdf.m_kib, kdf.t, kdf.p, seal_ms
            );
        }
    }
    #[cfg(not(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware")))))]
    let _ = (name, password);
}

/// NOLOCK (LEDGER SR11149): a lock that was made and is not known to be on the disk, with its words, until it is there or
/// this start ends.
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
struct Owed {
    slot: ::unafs::KeySlot,
    words: ::unafs::RecoveryWords,
    handle: crate::drivers::block::BlockHandle,
    name: alloc::vec::Vec<u8>,
}
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
static KB_OWED: Mutex<Option<Owed>> = Mutex::new(None);

/// Is there a lock that was not saved?
pub fn keyboot_owed() -> bool {
    #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    return KB_OWED.lock().is_some();
    #[allow(unreachable_code)]
    false
}

/// Write the owed lock, on a task that may sleep, until it is on the disk or [`KB_SAVE_MS`] are over; then its words are for the
/// glass. The disk itself says whether it is there (a paused volume reads it again when it opens), so an answer that was lost on the
/// way costs neither the lock nor the words.
pub fn keyboot_save_owed() -> bool {
    #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        const KB_SAVE_MS: u64 = 25_000;
        let Some((slot, handle, name)) = KB_OWED.lock().as_ref().map(|o| (o.slot.clone(), o.handle, o.name.clone())) else { return false };
        #[cfg(all(target_arch = "x86_64", feature = "witness", feature = "unafs"))]
        let _busy = SlotBusy::for_name(&name);
        let t0 = crate::arch::ms();
        let (mut tries, mut said) = (0u32, false);
        loop {
            tries += 1;
            let saved = crate::fs::unafs::with_unafs(|fs| match fs.key_slot() {
                Some(s) => Ok(*s == slot),
                None => fs.set_key_slot(slot.clone()).map(|()| true),
            });
            match saved {
                Ok(Ok(true)) => {
                    if let Some(o) = KB_OWED.lock().take() {
                        *KB_WORDS_OF.lock() = o.name;
                        *KB_WORDS.lock() = Some(o.words);
                    }
                    serial_println!("[keyboot] lock saved user={} tries={} ms={}", wire_name(&name), tries, crate::arch::ms().saturating_sub(t0));
                    return true;
                }
                // Another lock is on it: this one can never be.
                Ok(Ok(false)) => {
                    *KB_OWED.lock() = None;
                    crate::fs::unafs::keyboot_adopt(handle, None);
                    serial_println!("[keyboot] root not keyed user={} reason=already-keyed (the volume is unchanged)", wire_name(&name));
                    return false;
                }
                _ => {}
            }
            if crate::arch::ms().saturating_sub(t0) >= KB_SAVE_MS || crate::fs::unafs::writeheal::latched() {
                break;
            }
            if !core::mem::replace(&mut said, true) {
                serial_println!("[keyboot] lock not saved yet user={} (it is tried again for {} s)", wire_name(&name), KB_SAVE_MS / 1000);
            }
            crate::fs::unafs::nap(500);
        }
        serial_println!("[keyboot] lock NOT saved user={} tries={} ms={} (it is tried again while UnaOS runs)", wire_name(&name), tries, crate::arch::ms().saturating_sub(t0));
    }
    #[allow(unreachable_code)]
    false
}

/// NOLOCK (SR11149): a lock that is still owed is written by a task of its own, a round of tries a minute and one serial line each; nothing is
/// shown. Its words stay in memory for as long as this start lasts. Called after the first user's form and at every sign-in.
pub fn keyboot_save_later() {
    #[cfg(all(target_arch = "x86_64", feature = "login", feature = "wc", feature = "unafs"))]
    {
        static ON: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
        fn save(_: usize) {
            while keyboot_owed() && !keyboot_save_owed() && !crate::fs::unafs::writeheal::latched() {
                crate::fs::unafs::nap(60_000);
            }
            ON.store(false, core::sync::atomic::Ordering::Release);
        }
        if keyboot_owed() && !ON.swap(true, core::sync::atomic::Ordering::AcqRel) {
            crate::arch::sched::spawn_stack("lock-save", save, 0, crate::arch::smp::worker_cpu(0).unwrap_or(0), crate::arch::sched::PRIO_NORMAL, 64 * 1024);
        }
    }
}

/// The leaf that says the 24 words of this volume's lock were on the glass and answered.
const WORDS_SHOWN: &str = "words-shown";

/// Keep that they were (on a task of its own: the task that draws does not wait for the disk).
pub fn keyboot_words_seen() {
    #[cfg(feature = "unafs")]
    {
        fn keep(_: usize) {
            for _ in 0..30 {
                if crate::fs::sysleaf::write(WORDS_SHOWN, b"1\n").is_ok() {
                    return serial_println!("[keyboot] recovery words: shown and answered, kept on the disk");
                }
                crate::fs::unafs::nap(2_000);
            }
            serial_println!("[keyboot] recovery words: that they were shown could NOT be kept on the disk");
        }
        #[cfg(target_arch = "x86_64")]
        crate::arch::sched::spawn_stack("words-seen", keep, 0, crate::arch::smp::worker_cpu(0).unwrap_or(0), crate::arch::sched::PRIO_NORMAL, crate::arch::sched::STORE_STACK_SIZE);
        #[cfg(not(target_arch = "x86_64"))]
        let _ = keep;
    }
}

/// Is it on the disk that they were?
pub fn keyboot_words_were_seen() -> bool {
    matches!(crate::fs::sysleaf::read(WORDS_SHOWN, 16), crate::fs::sysleaf::Leaf::Kernel(_))
}

/// KEYBOOT: the recovery words for the glass — `Some` once after the keying, `None` ever after (the screen holds
/// them until Continue, then drops them: wiped).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn keyboot_words_take() -> Option<::unafs::RecoveryWords> {
    let w = KB_WORDS.lock().take();
    if w.is_some() {
        KB_WORDS_TAKEN.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
    w
}

/// NOLOCK (SR11149): do words wait for the glass that are this account's?
pub fn keyboot_words_wait_for(name: &[u8]) -> bool {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    return KB_WORDS.lock().is_some() && KB_WORDS_OF.lock().as_slice() == name;
    #[allow(unreachable_code)]
    {
        let _ = name;
        false
    }
}

/// KEYBOOT (`tests keyboot`): park words exactly as the keying does. `false` (nothing parked) while a real
/// keying's words still wait for the glass.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn keyboot_words_park(w: ::unafs::RecoveryWords) -> bool {
    let mut g = KB_WORDS.lock();
    if g.is_some() {
        return false;
    }
    *g = Some(w);
    true
}

/// KEYBOOT: a password change on a KEYED root — the slot's password wrap is re-made for `new`
/// (`KeySlot::rewrap_password`: the data key unwrapped with `old`, sealed under Argon2id(`new`); the recovery words
/// unchanged) and written through the ONE mount (`replace_key_slot`). Both Argon2id runs happen OFF the mount's
/// masked hold, on the caller's thread (the login worker or the `passwd` prompt); the slot is replaced only if it is
/// still the one that was read. `old` not opening the slot (another administrator keyed it) re-wraps nothing and says so.
pub fn keyboot_rekey(name: &[u8], old: &[u8], new: &[u8]) {
    #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        if role_of(name) != Some(Role::Admin) || !crate::fs::sysleaf::active() {
            return;
        }
        let Ok(Some(slot)) = crate::fs::unafs::with_unafs_read(|fs| fs.key_slot().cloned()) else {
            return; // unkeyed (or no mount): nothing follows the password
        };
        let t0 = crate::arch::ms();
        let next = slot.rewrap_password(&::unafs::Unlock::Password(old), new, &mut |b: &mut [u8]| {
            let _ = crate::rand::drbg_fill(b);
        });
        let ms = crate::arch::ms().saturating_sub(t0);
        let verdict = match next {
            Err(::unafs::KeySlotError::KeyRefused) => "kept (the old password does not open the slot: another administrator keyed this disk)",
            Err(_) => "FAILED (the KDF refused: the disk keeps the previous password)",
            Ok(n) => match crate::fs::unafs::with_unafs(|fs| if fs.key_slot() == Some(&slot) { fs.replace_key_slot(n.clone()).is_ok() } else { false }) {
                Ok(true) => "ok",
                _ => "FAILED (the slot moved or did not write: the disk keeps the previous password)",
            },
        };
        serial_println!("[keyboot] rekey user={} ms={} -> {}", wire_name(name), ms, verdict);
        if verdict != "ok" {
            screen_notice(b"Disk key unchanged", b"The disk still unlocks with your previous\npassword or your recovery words");
        }
    }
    #[cfg(not(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware")))))]
    let _ = (name, old, new);
}

// =========================================================================================
// SESSIONGENPOLL (rmbp-ledger B782) — TAIL-APPENDED: the login generation's one counted read. `prefs::session_gen` (the
// gateway every reader outside this file uses: prefs' own `SessionSeen`s, renderwedge, svclatch) calls it; the
// counter exists under `witness` only, so `tests settingsmap`'s switch leg can show that no prefs consumer read the
// generation while a session switch reached it (the switch is the reload's PrefChanged, PREFSRELOAD B763).

#[cfg(feature = "witness")]
static SESSION_GEN_READS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// [`SESSION_GEN`] (Acquire), counted under `witness` ([`session_gen_reads`]).
#[inline]
pub fn session_gen_read() -> u32 {
    #[cfg(feature = "witness")]
    SESSION_GEN_READS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    SESSION_GEN.load(core::sync::atomic::Ordering::Acquire)
}

/// Reads of the login generation through [`session_gen_read`] since boot (`tests settingsmap`'s `gen_reads=`).
#[cfg(feature = "witness")]
pub fn session_gen_reads() -> u32 {
    SESSION_GEN_READS.load(core::sync::atomic::Ordering::Relaxed)
}

// KEYBOOT2 (rmbp-ledger B810) — TAIL-APPENDED. Until the keyed root's unlock is flown on metal (FLIGHT 37 §6: Enter hung
// the machine on the first boot of a keyed root), an image can keep the root unkeyed at the first-user form. KEYBOOT3
// (B856): the knob is the positive `UNAOS_KEYBOOT_DEFER=1` -> cargo feature `keyboot_defer` (knob-parity parses only `=1`),
// which defers `keyboot_key_root` (`[keyboot] first-user keying=deferred`). Unset keys as KEYBOOT built it.
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
const KB_FIRSTUSER: bool = !cfg!(feature = "keyboot_defer");

// KEYBOOT3 (rmbp-ledger B856) — TAIL-APPENDED. The wire BEFORE the KDF: the hold has put the unlock form up and the KDF
// waits for Enter, on the core `login::kb_on` names (FLIGHT 37 §6 row a: the seat could not see the boot holding).
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn keyboot_form_up() {
    serial_println!(
        "[keyboot] unlock form up kdf_pending=1 on={} (KEYBOOT3: the boot holds here until the root's password or words; the KDF runs after Enter)",
        crate::video::crystal::login::kb_on()
    );
}

// HOLDSTAGE (rmbp-ledger B1093) — TAIL-APPENDED. FLIGHT 39 boots 2-3: with `[keyboot] hold OPEN root=keyed` (the unlock form up,
// nothing bound) a `desktop_allowed` caller at STAGE_WAIT_MS published `no-store` and ignited a desktop under the modal hold —
// but the store is BEHIND the key (`service` returns at the hold, before `try_load`), so "never answered" is the wrong
// reading while the hold is open. [`desktop_allowed`]'s bounded wait asks [`stage_wait_pending`]: held -> wait (said once);
// released -> the 30 s bound counts from the release edge (users-load, root-mount and the console wait still run after it);
// no hold -> `ms < STAGE_WAIT_MS` as before. The resolution on bind is the existing path (keyboot_hold -> KB_OPENED ->
// try_load -> resolve_tail). `stage_witness` calls a no-store after a hold `incoherent` ([`no_store_coherent`]).
/// HOLDSTAGE: when the KEYBOOT hold released (ms, `max(1)`); 0 = no release this boot.
#[allow(dead_code)] // READSIDE3: read only by the builds that compile the unlock form
static KB_HOLD_END: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// HOLDSTAGE: PURE — the keyed root's unlock hold is open (`KB_HELD`). Never probes, never opens the form (that is
/// [`keyboot_hold`]'s, on the service pass); `false` in a build without the hold.
pub fn keyboot_held() -> bool {
    #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        return KB_HOLD.load(core::sync::atomic::Ordering::Acquire) == KB_HELD;
    }
    #[cfg(not(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware")))))]
    false
}

/// HOLDSTAGE: PURE — a hold was opened this boot (held now, or opened by the key): the store answered the probe.
fn keyboot_was_held() -> bool {
    #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        let h = KB_HOLD.load(core::sync::atomic::Ordering::Acquire);
        return h == KB_HELD || h == KB_OPENED;
    }
    #[cfg(not(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware")))))]
    false
}

/// HOLDSTAGE: PURE — does the no-store bound still wait at `now`? Held: always. Otherwise `now < end + STAGE_WAIT_MS`,
/// where `end` is the hold's release (0 = none: the boot-relative bound, the old reading).
pub fn stage_wait_at(now: u64, held: bool, end: u64) -> bool {
    held || now < end.saturating_add(STAGE_WAIT_MS)
}

/// HOLDSTAGE: PURE — may a `no-store` stage be called coherent? Only when no hold was opened (a hold means the store answered).
pub fn no_store_coherent(was_held: bool) -> bool {
    !was_held
}


// ── SR9675 (L2, check leg `arm-pi`): KEYBOOT's seal call carries `keyring`'s own cfg ─────────────────────────────────
// `crate::keyring` is `#[cfg(feature = "lumen")]` (lib.rs; holocron_core is a `lumen` dependency), and
// `keyboot_key_root`'s body is compiled on `login` + (x86 `wc` + `unafs` | aarch64 `desktop_firmware`) alone, so a
// `login` build without `lumen` (the `arm-pi` check leg) named a configured-out module. With `lumen` the seal runs
// as before; without it there is no keyring and the keying refuses with `reason=no-keyring`, the volume unchanged.

/// KEYBOOT: the root's key slot sealed by `keyring::volkey_seal`; `None` when this build has no keyring (no `lumen`).
#[cfg(all(feature = "lumen", feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn keyboot_seal(password: &[u8], kdf: ::unafs::KdfParams) -> Option<Result<(::unafs::KeySlot, ::unafs::RecoveryWords), ::unafs::KeySlotError>> {
    Some(crate::keyring::volkey_seal(password, kdf))
}

/// KEYBOOT: no `lumen`, no keyring: nothing is sealed.
#[cfg(all(not(feature = "lumen"), feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
fn keyboot_seal(password: &[u8], kdf: ::unafs::KdfParams) -> Option<Result<(::unafs::KeySlot, ::unafs::RecoveryWords), ::unafs::KeySlotError>> {
    let _ = (password, kdf);
    None
}

/// PATHAUTH2 (SR10257): the bounds of a walk inside a home (`home_kernel_rows`, `home_inside_rows`).
#[cfg(feature = "unafs")]
const HOME_WALK_DEPTH: u32 = 3;
#[cfg(feature = "unafs")]
const HOME_WALK_MAX: usize = 512;

/// PATHAUTH2 (SR10257): every owner row inside the home at `home` (bounded walk), and whether the walk overflowed —
/// `pathauth_core::home_verdict`'s question before an existing home is adopted.
#[cfg(feature = "unafs")]
fn home_inside_rows(mt: &crate::fs::vfs::MountTable, home: &str) -> (alloc::vec::Vec<alloc::string::String>, pathauth_core::HomeWalk) {
    use pathauth_core::HomeWalk;
    use crate::fs::vfs::NodeKind;
    let mut rows = alloc::vec::Vec::new();
    let mut stack: alloc::vec::Vec<(alloc::string::String, u32)> = alloc::vec![(alloc::string::String::from(home), 0)];
    let mut seen = 0usize;
    // PATHAUTH3 (SR10257): every depth, under the one entry cap — a row below a depth bound was a squat the walk
    // never saw. PATHAUTH3 rev3: an unreadable directory or row is DOUBT (`Unreadable`: the caller refuses the setup and
    // renames nothing); only a count over the cap is evidence (`OverCap`).
    while let Some((dir, depth)) = stack.pop() {
        let Ok(ents) = mt.read_dir_kinds(&dir) else { return (rows, HomeWalk::Unreadable) };
        for (n, kind) in ents {
            seen += 1;
            if seen > HOME_WALK_MAX {
                return (rows, HomeWalk::OverCap);
            }
            let p = alloc::format!("{}/{}", dir, n);
            match home_owner_of(mt, &p) {
                Ok(Some(r)) => rows.push(r),
                Ok(None) => {}
                Err(_) => return (rows, HomeWalk::Unreadable),
            }
            if kind == NodeKind::Dir {
                stack.push((p, depth + 1));
            }
        }
    }
    (rows, HomeWalk::Done)
}

// =====================================================================================================================
// PATHAUTH3 R1c (LEDGER SR10269) — a FAT home is bound to the uid, by a kernel record `HCRON/HOMEUID/<NAME>` (the uid,
// little-endian). `HCRON` is kernel-only on every FAT mount, so no program reads or forges a record. A home whose record
// names another uid (or none, after the one-time migration) is parked IN PLACE as `HOME/<uid as 8 hex>.<NNN>` (a FAT
// directory cannot move to another parent; a user name has no `.`, so a parked leaf never names a live home and
// `boot_fat_read`'s own-home match never admits it) and a fresh home is made.
// =====================================================================================================================

/// The record directory's leaf, and the migration's flag in it (`$` is never in a user name).
const HOMEUID_DIR: &str = "HOMEUID";
const HOMEUID_DONE: &str = "$DONE";

/// The first cluster of directory `name` under `parent_fc`, made when `create` and absent.
fn fat_dir_fc(fs: &FatFs, parent_fc: u32, name: &str, create: bool) -> Result<Option<u32>, UsersError> {
    match fs.locate_in_dir(parent_fc, name) {
        Ok((de, _, _)) if de.is_dir => Ok(Some(de.first_cluster())),
        Ok(_) => Err(UsersError::Volume),
        Err(FatError::NotFound) if create => {
            if fs.write_veto().is_some() {
                return Err(UsersError::Volume);
            }
            Ok(Some(fs.create_dir(parent_fc, name).map_err(map_fat)?.0.first_cluster()))
        }
        Err(FatError::NotFound) => Ok(None),
        Err(e) => Err(map_fat(e)),
    }
}

/// `HCRON/HOMEUID`'s first cluster (made when `create`).
fn homeuid_fc(fs: &FatFs, create: bool) -> Result<Option<u32>, UsersError> {
    let Some(h) = fat_dir_fc(fs, 0, pathauth_core::HCRON_DIR, create)? else { return Ok(None) };
    fat_dir_fc(fs, h, HOMEUID_DIR, create)
}

/// The bytes of file `leaf` in directory `fc` (`Ok(None)` = absent; an unreadable one is an error: on doubt, refuse).
pub(super) fn fat_read_in(fs: &FatFs, fc: u32, leaf: &str, max: usize) -> Result<Option<alloc::vec::Vec<u8>>, UsersError> {
    match fs.locate_in_dir(fc, leaf) {
        Ok((de, _, _)) if !de.is_dir && de.size as usize <= max => {
            let mut out = alloc::vec::Vec::new();
            fs.read_at(de.first_cluster(), de.size, 0, &mut out, de.size as usize).map_err(map_fat)?;
            if out.len() != de.size as usize {
                return Err(UsersError::Volume);
            }
            Ok(Some(out))
        }
        Ok(_) => Err(UsersError::Volume),
        Err(FatError::NotFound) => Ok(None),
        Err(e) => Err(map_fat(e)),
    }
}

/// File `leaf` in directory `fc`, made fresh (any prior one deleted first) with `data`.
pub(super) fn fat_write_in(fs: &FatFs, fc: u32, leaf: &str, data: &[u8]) -> Result<(), UsersError> {
    if fs.write_veto().is_some() {
        return Err(UsersError::Volume);
    }
    match fs.locate_in_dir(fc, leaf) {
        Ok((de, dl, doff)) if !de.is_dir => {
            fs.delete_located(dl, doff, de.first_cluster()).map_err(map_fat)?;
        }
        Ok(_) => return Err(UsersError::Volume),
        Err(FatError::NotFound) => {}
        Err(e) => return Err(map_fat(e)),
    }
    let (_, l, o) = fs.create_in_dir(fc, leaf, 0x20).map_err(map_fat)?;
    if data.is_empty() {
        return Ok(());
    }
    let (written, _, _) = fs.write_grow(0, 0, l, o, 0, data).map_err(map_fat)?;
    if written != data.len() { Err(UsersError::Volume) } else { Ok(()) }
}

/// The record's file name for home `leaf` (the 8.3 spelling the home's own name takes).
fn homeuid_leaf(leaf: &str) -> alloc::string::String {
    leaf.to_ascii_uppercase()
}

/// What `HCRON/HOMEUID/<NAME>` holds (`Ok(None)` = no record). PATHAUTH3 R2.11: the uid and the store.
fn homeuid_read(fs: &FatFs, leaf: &str) -> Result<Option<pathauth_core::HomeRec>, UsersError> {
    let Some(fc) = homeuid_fc(fs, false)? else { return Ok(None) };
    match fat_read_in(fs, fc, &homeuid_leaf(leaf), 64)? {
        None => Ok(None),
        Some(b) => pathauth_core::homeuid_decode(&b, store_id()).map(Some).ok_or(UsersError::Volume),
    }
}

/// The record's raw bytes (kept by `delete_user` to put back on a rollback).
fn homeuid_raw(fs: &FatFs, leaf: &str) -> Option<alloc::vec::Vec<u8>> {
    let fc = homeuid_fc(fs, false).ok()??;
    fat_read_in(fs, fc, &homeuid_leaf(leaf), 64).ok()?
}

/// Write home `leaf`'s record: `uid`, issued by this store.
fn homeuid_write(fs: &FatFs, leaf: &str, uid: u32) -> Result<(), UsersError> {
    homeuid_write_rec(fs, leaf, pathauth_core::HomeRec { uid, store: store_id() })
}

fn homeuid_write_rec(fs: &FatFs, leaf: &str, rec: pathauth_core::HomeRec) -> Result<(), UsersError> {
    let fc = homeuid_fc(fs, true)?.ok_or(UsersError::Volume)?;
    fat_write_in(fs, fc, &homeuid_leaf(leaf), &pathauth_core::homeuid_encode(rec))
}

/// Park home `leaf` (in `HOME`, first cluster `home_fc`) as `<uid 8 hex>.<NNN>`, the first free; its record goes.
/// The parked leaf, or `UsersError::Volume` (all 1000 taken, or the rename refused): nothing is parked then.
/// HELDHOME (SR10305): `HCRON/HELDHOME/<parked leaf>` (name, uid, store, why, time) is written BEFORE the rename: a cut
/// between them leaves the home where it was and a record that names no folder, which is ignored. No record, no park.
fn fat_park_home(fs: &FatFs, home_fc: u32, leaf: &str, uid: u32, why: pathauth_core::HeldWhy) -> Result<alloc::string::String, UsersError> {
    let to = (0..1000u32)
        .map(|n| alloc::format!("{:08X}.{:03}", uid, n))
        .find(|t| matches!(fs.locate_in_dir(home_fc, t), Err(FatError::NotFound)))
        .ok_or_else(|| {
            serial_println!("[users] park refused home={} reason=homes-full", leaf);
            UsersError::Volume
        })?;
    if fs.write_veto().is_some() {
        return Err(UsersError::Volume);
    }
    let store = homeuid_read(fs, leaf).ok().flatten().map_or(0, |r| r.store); // the store that bound it; 0 = nothing says
    held_rec_write(fs, &to, &leaf.to_ascii_lowercase(), uid, store, why)?;
    if crate::fs::heldhome::cut(crate::fs::heldhome::CUT_PARK) {
        return Err(UsersError::Volume);
    }
    fs.rename_entry(home_fc, leaf, &to).map_err(map_fat)?;
    if let Ok(Some(fc)) = homeuid_fc(fs, false) {
        if let Ok((de, dl, doff)) = fs.locate_in_dir(fc, &homeuid_leaf(leaf)) {
            let _ = fs.delete_located(dl, doff, de.first_cluster());
        }
    }
    serial_println!("[users] home=HOME/{} parked=HOME/{} uid={} (the home's record names another user)", leaf, to, uid);
    Ok(to)
}

/// The one-time migration (R1c decision 2): every home in `HOME` whose name is a live user gets that user's record;
/// a home with no live user is parked (uid 0); then the `$DONE` flag. `Ok(true)` once it has run on this volume.
fn homeuid_migrate(fs: &FatFs, home_fc: u32) -> Result<bool, UsersError> {
    let fc = homeuid_fc(fs, true)?.ok_or(UsersError::Volume)?;
    if fat_read_in(fs, fc, HOMEUID_DONE, 16)?.is_some() {
        return Ok(true);
    }
    let ents = fs.read_dir(home_fc).map_err(map_fat)?;
    let (mut bound, mut parked) = (0u32, 0u32);
    for de in ents.iter().filter(|d| d.is_dir) {
        let name = alloc::string::String::from(de.name());
        if name == "." || name == ".." || name.contains('.') {
            continue; // the dot entries, and homes already parked
        }
        if homeuid_read(fs, &name)?.is_some() {
            continue;
        }
        match id_of(name.to_ascii_lowercase().as_bytes()) {
            Some(uid) => {
                homeuid_write(fs, &name, uid)?;
                bound += 1;
            }
            None => {
                fat_park_home(fs, home_fc, &name, 0, pathauth_core::HeldWhy::NoAccount)?;
                parked += 1;
            }
        }
    }
    fat_write_in(fs, fc, HOMEUID_DONE, b"1")?;
    serial_println!("[users] homeuid migrated bound={} parked={} (the one-time FAT home binding)", bound, parked);
    Ok(true)
}

/// `ensure_home`'s FAT judgement of an existing home `leaf` for the live `uid`: `"exists"` (kept or adopted) or
/// `"held"` (parked; the caller makes a fresh one). An error refuses this login's home setup.
fn fat_home_judge(fs: &FatFs, home_fc: u32, leaf: &str, uid: u32) -> Result<&'static str, UsersError> {
    let migrated = homeuid_migrate(fs, home_fc)?;
    if fs.locate_in_dir(home_fc, leaf).is_err() {
        return Ok("held"); // the migration parked it: a fresh one is made
    }
    let rec = homeuid_read(fs, leaf)?;
    let (v, why) = pathauth_core::fat_home_store_verdict(rec, uid, store_id(), migrated);
    match v {
        pathauth_core::FatHome::Keep => Ok("exists"),
        pathauth_core::FatHome::Adopt => homeuid_write(fs, leaf, uid).map(|_| "exists"),
        pathauth_core::FatHome::Hold => {
            serial_println!("[users] home=HOME/{} held reason={}", leaf, why);
            fat_park_home(fs, home_fc, leaf, rec.map_or(0, |r| r.uid), pathauth_core::HeldWhy::NoMatch).map(|_| "held")
        }
    }
}

/// PATHAUTH3 R1c (SR10269): the pinned store volume's block source (set with the pin).
static STORE_SRC: Mutex<Option<(crate::fs::fat::BlockSource, u64)>> = Mutex::new(None);

fn store_src_note(src: Option<crate::fs::fat::BlockSource>, vol: u64) {
    let mut at = STORE_SRC.lock();
    if at.is_none() {
        *at = src.map(|s| (s, vol));
    }
}

/// PATHAUTH3 R1c / R2.0 answer 2 (SR10269): is `fs` the ONE mount instance holding the users store — the pinned block
/// source AND the pinned FAT fingerprint? Its homes follow the boot posture, not the foreign one. A clone of the store
/// card in another reader has another source: foreign.
pub fn is_store_volume(fs: &FatFs) -> bool {
    let at = *STORE_SRC.lock();
    at.is_some_and(|(src, vol)| vol != 0 && store_fp(fs) == vol && src == fs.source())
}

/// PATHAUTH3 R1c (SR10269): the witness's `fat-home-recreated` leg — plant `HCRON/HOMEUID/<NAME>` naming `uid` on the
/// store volume (a home left by an earlier user of the same name). Test images only.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn pathwit_homeuid_plant(name: &str, uid: u32) -> bool {
    store_mount().ok().is_some_and(|fs| homeuid_write(&fs, name, uid).is_ok())
}

/// PATHAUTH3 R1c (SR10269): remove the parked homes `HOME/<uid 8 hex>.<NNN>` the witness's leg made (empty ones).
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn pathwit_unpark(uid: u32) -> usize {
    let Ok(fs) = store_mount() else { return 0 };
    let Ok(Some(home)) = fat_dir_fc(&fs, 0, "HOME", false) else { return 0 };
    (0..1000u32).map(|n| alloc::format!("{:08X}.{:03}", uid, n)).filter(|l| fs.remove_dir(home, l).is_ok()).inspect(|l| held_rec_drop(&fs, l)).take(4).count()
}

/// PATHAUTH3 R2.12 (SR10269): end the closing session's Linux programs (x86 with `linuxabi`); say how many on the wire
/// (`[users] session-end linux=<n>`). Returns (asked, left at the bound).
fn linux_end_for(closing: &str) -> (usize, usize) {
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    let (n, left) = crate::arch::linuxabi::end_for(closing);
    #[cfg(not(all(target_arch = "x86_64", feature = "linuxabi")))]
    let (n, left) = { let _ = closing; (0usize, 0usize) };
    serial_println!("[users] session-end linux={} left={}", n, left);
    (n, left.min(n))
}

/// The closing session is over: `linuxabi::session_over`.
fn linux_over_for(closing: &str) {
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    crate::arch::linuxabi::session_over(closing);
    let _ = closing;
}

fn linux_end_say(n: usize, left: usize) {
    if left > 0 {
        let n = &pathauth_core::LINUX_LEFT;
        screen_notice(n.title.as_bytes(), n.text.replace(n.fill.0, &alloc::format!("{}", left)).as_bytes());
    } else if n > 0 {
        screen_notice(pathauth_core::LINUX_ENDED.title.as_bytes(), pathauth_core::LINUX_ENDED.text.as_bytes());
    }
}

/// F57 (SR10509): what the Log Out of `who` could not save, with the words of "File not saved": told at their next sign-in, from
/// memory, and to nobody else (it names their files).
static LOST: Mutex<alloc::vec::Vec<(u32, alloc::string::String)>> = Mutex::new(alloc::vec::Vec::new());
#[allow(dead_code)] // x86 with linuxabi
pub fn lost_later(who: &str, text: alloc::string::String) {
    let Some(uid) = who.rsplit('#').next().and_then(|u| u.parse::<u32>().ok()) else { return };
    let mut t = LOST.lock();
    t.retain(|r| r.0 != uid);
    t.push((uid, text));
}

// =====================================================================================================================
// PATHAUTH3 R2.10 / R2.11 / C10 / C12 (LEDGER SR10269) — store identity and delete order.
// =====================================================================================================================

/// The users store's id: header bytes 16..24 (inside the header crc), mirrored in `HCRON/STOREID`. 0 = not settled.
static STORE_ID: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
const STOREID_LEAF: &str = "STOREID";

fn store_id() -> u64 {
    STORE_ID.load(core::sync::atomic::Ordering::Acquire)
}

/// The id a store image's header carries (0 = none: an older kernel wrote it).
fn header_store_id(img: &[u8]) -> u64 {
    if img.len() >= USERS_HDR_LEN && img[8] == USERS_VER {
        u64::from_le_bytes([img[16], img[17], img[18], img[19], img[20], img[21], img[22], img[23]])
    } else {
        0
    }
}

fn fresh_store_id() -> u64 {
    let mut r = [0u8; 32];
    let _ = crate::rand::fill(&mut r);
    u64::from_le_bytes([r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7]]) | 1
}

/// Settle the store id at load: the header's id; a header with none (an older kernel's image) ADOPTS the mirror
/// (C10), else a fresh id; `None` (a fresh or refused store) takes a fresh id. The mirror is rewritten when it
/// differs; the header takes the id at the next flush. `fs`: the store's FAT, `None` when no disk holds one (a native seat
/// alone, or one only read). On a native seat the id is the native file's, and its FAT copy is not written.
fn store_id_settle(fs: Option<&FatFs>, header: Option<u64>) {
    let hc = fs.and_then(|fs| fat_dir_fc(fs, 0, pathauth_core::HCRON_DIR, false).ok().flatten().map(|fc| (fs, fc)));
    let mirror = hc.and_then(|(fs, fc)| fat_read_in(fs, fc, STOREID_LEAF, 16).ok().flatten()).filter(|b| b.len() == 8).map(|b| u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]));
    let (id, from) = match header {
        _ if store_id() != 0 => (store_id(), "settled"),
        Some(h) if h != 0 => (h, "header"),
        Some(_) => match mirror {
            Some(m) if m != 0 => (m, "mirror"),
            _ => (fresh_store_id(), "new"),
        },
        None => (fresh_store_id(), "new"),
    };
    STORE_ID.store(id, core::sync::atomic::Ordering::Release);
    let own = SEAT.load(core::sync::atomic::Ordering::Acquire) != SEAT_UNAFS;
    if let Some(fs) = fs.filter(|fs| own && mirror != Some(id) && fs.write_veto().is_none()) {
        if let Ok(Some(fc)) = fat_dir_fc(fs, 0, pathauth_core::HCRON_DIR, true) {
            if let Ok((de, l, o)) = fs.locate_in_dir(fc, STOREID_LEAF) {
                let _ = fs.delete_located(l, o, de.first_cluster());
            }
            let _ = fat_write_in(fs, fc, STOREID_LEAF, &id.to_le_bytes());
        }
    }
    serial_println!("[users] store id={:016x} from={}{}", id, from, if fs.is_none() { " (in memory)" } else { "" });
}

/// The header id of the store the seat adopted (`Some(None)` = a fresh store), until it is settled.
static STORE_OWED: Mutex<Option<Option<u64>>> = Mutex::new(None);

/// What the store's FAT owes once the seat is published, before any login: the store id ([`store_id_settle`]) and a folder
/// move that power cut (`heldhome::move_recover`, HELDHOME SR10305). Asked at the publish; a disk that did not answer then
/// is asked again by the next sign-in and the next account deletion, never settled as "no mirror".
fn store_settle_owed() {
    let Some(header) = *STORE_OWED.lock() else { return };
    let fs = match store_mount() {
        Ok(fs) => {
            store_src_note(Some(fs.source()), store_fp(&fs)); // a native seat: the boot's FAT, as before
            Some(fs)
        }
        Err(FatError::NoDisk | FatError::NotFat) => None,
        Err(e) => {
            serial_println!("[users] store id not settled reason={:?} (asked again)", e);
            return;
        }
    };
    store_id_settle(fs.as_ref(), header);
    if let Some(fs) = fs.as_ref().filter(|fs| fs.write_veto().is_none() && (SEAT.load(core::sync::atomic::Ordering::Acquire) != SEAT_UNAFS || native_save_ok())) {
        let _ = crate::fs::heldhome::move_recover(fs);
    }
    *STORE_OWED.lock() = None;
}

/// F31 (SR10473): asked by every save before its header is written. A save that comes before the settling settles the id
/// itself; while the disk that may hold it does not answer, the save is refused. An id of 0 is never written. The accounts
/// table's lock may be held: nothing here takes it.
fn store_id_ready() -> Result<(), UsersError> {
    if store_id() != 0 {
        return Ok(());
    }
    let owed = *STORE_OWED.lock();
    let fs = match (owed, store_mount()) {
        (Some(Some(h)), _) if h != 0 => None, // the header has it: no disk is asked
        (_, Ok(fs)) => Some(fs),
        (_, Err(FatError::NoDisk | FatError::NotFat)) => None,
        (_, Err(e)) => {
            serial_println!("[users] save refused: the store id is not settled reason={:?} (nothing written)", e);
            return Err(UsersError::Volume);
        }
    };
    store_id_settle(fs.as_ref(), owed.flatten());
    Ok(())
}

/// What `delete_user` parked, to put back on a failed flush.
struct Parked {
    leaf: alloc::string::String,
    parked: alloc::string::String,
    record: Option<alloc::vec::Vec<u8>>,
}

/// R2.10 steps 1-2: park the user's FAT home in place and drop its record (kept in memory). No home: `None`.
fn delete_park_home(name: &[u8], uid: u32) -> Result<Option<Parked>, UsersError> {
    store_settle_owed();
    // Review B2 (SR10269): only "there is no home" lets the delete go on without parking; a store that does not
    // answer, or a HOME / leaf lookup that errs, refuses the delete.
    let refuse = |why: &str| {
        serial_println!("[users] delete refused reason={} name={}", why, core::str::from_utf8(name).unwrap_or("?"));
        UsersError::Volume
    };
    let fs = store_mount().map_err(|_| refuse("store-unavailable"))?;
    let leaf = core::str::from_utf8(name).map_err(|_| UsersError::BadName)?;
    let home_fc = match fs.locate_in_dir(0, "HOME") {
        Ok((de, _, _)) if de.is_dir => de.first_cluster(),
        Ok(_) | Err(FatError::NotFound) => return Ok(None),
        Err(_) => return Err(refuse("home-lookup")),
    };
    match fs.locate_in_dir(home_fc, leaf) {
        Ok((de, _, _)) if de.is_dir => {}
        Ok(_) | Err(FatError::NotFound) => return Ok(None),
        Err(_) => return Err(refuse("home-lookup")),
    }
    if !crate::fs::heldhome::move_settled(&fs, leaf) {
        return Err(refuse("unfinished-move")); // HELDHOME (SR10305)
    }
    let record = homeuid_raw(&fs, leaf);
    let parked = fat_park_home(&fs, home_fc, leaf, uid, pathauth_core::HeldWhy::Deleted).map_err(|e| {
        serial_println!("[users] delete refused reason=homes-full name={}", leaf);
        e
    })?;
    Ok(Some(Parked { leaf: alloc::string::String::from(leaf), parked, record }))
}

/// R2.10 step 4: a failed flush puts the home back under its name. Review dfa26850e C4d: the record is written FIRST, and
/// the home is renamed only when it landed. A home back at its name without its record would be held as nobody's at the
/// next login and a fresh empty one made beside it; a home still parked under its uid refuses the fresh one
/// (`parked_home_refuse`). Whenever the home stays parked, the person is told where it is.
fn delete_unpark_home(p: &Parked) {
    let r = unpark_home(p);
    serial_println!("[users] home=HOME/{} restored={} reason={}", p.leaf, r.is_ok(), r.err().unwrap_or("-"));
    if r.is_err() {
        let n = &pathauth_core::HOME_ASIDE;
        screen_notice_kept(0, n.title.as_bytes(), n.text.replace(n.fill.0, &p.parked).as_bytes());
    }
}

fn unpark_home(p: &Parked) -> Result<(), &'static str> {
    let fs = store_mount().map_err(|_| "store-unavailable")?;
    let (de, _, _) = fs.locate_in_dir(0, "HOME").map_err(|_| "home-lookup")?;
    if let Some(b) = &p.record {
        #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
        if UNPARK_REC_FAIL.swap(false, core::sync::atomic::Ordering::AcqRel) {
            return Err("record");
        }
        let fc = homeuid_fc(&fs, true).ok().flatten().ok_or("record")?;
        fat_write_in(&fs, fc, &homeuid_leaf(&p.leaf), b).map_err(|_| "record")?;
    }
    fs.rename_entry(de.first_cluster(), &p.parked, &p.leaf).map(|_| ()).map_err(|_| "rename")?;
    held_rec_drop(&fs, &p.parked);
    Ok(())
}

#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
static UNPARK_REC_FAIL: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The witness's `unpark-record-fails` leg: the next rollback cannot write the home's record.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn pathwit_unpark_rec_fail_once() {
    UNPARK_REC_FAIL.store(true, core::sync::atomic::Ordering::Release);
}

#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
static FLUSH_FAIL: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The witness's `delete-user-rollback` leg: the next store flush fails.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn pathwit_flush_fail_once() {
    FLUSH_FAIL.store(true, core::sync::atomic::Ordering::Release);
}

/// The witness's `homeuid-other-store` leg: plant a record naming `uid` issued by another store.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn pathwit_homeuid_plant_store(name: &str, uid: u32) -> bool {
    store_mount().ok().is_some_and(|fs| homeuid_write_rec(&fs, name, pathauth_core::HomeRec { uid, store: store_id() ^ 0x5a5a }).is_ok())
}

/// Does the FAT home `HOME/<name>` exist, and does its record?
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn pathwit_home_and_record(name: &str) -> (bool, bool) {
    let Ok(fs) = store_mount() else { return (false, false) };
    let home = fs.locate_in_dir(0, "HOME").ok().is_some_and(|(de, _, _)| fs.locate_in_dir(de.first_cluster(), name).is_ok());
    (home, homeuid_raw(&fs, name).is_some())
}

/// Review c10cdcc19 B2 (LEDGER SR10269): `ensure_home` failed at login — the HOMEUID judge could not decide this
/// user's boot-FAT home (an unreadable record, a store that cannot be written, a store error). The session opens, but
/// the home is not granted by name (`pathauth::home_gate`), and the person is told. A native seat's home is decided by
/// its owner rows, not this rule; the mark changes nothing there.
fn home_unverified_begin(name: &[u8], id: u32) {
    let who = alloc::format!("user:{}#{}", core::str::from_utf8(name).unwrap_or("?"), id);
    serial_println!("[users] home=/home/{} unverified principal={} (own-home refused this session)", core::str::from_utf8(name).unwrap_or("?"), who);
    crate::fs::pathauth::home_unverified_set(Some(who));
    if home_is_native() {
        return; // review dfa26850e C4a: a native home is governed by its owner rows and is still served
    }
    let standing = home_fault_stands(name, id);
    let n = if standing && home_set_aside(name, id) { &pathauth_core::HOME_CLOSED_ASIDE } else if standing { &pathauth_core::HOME_CLOSED_STANDING } else { &pathauth_core::HOME_CLOSED };
    serial_println!("[users] home notice standing={} title=\"{}\"", standing, n.title);
    screen_notice(n.title.as_bytes(), n.text.as_bytes());
}

/// Is `/home` on a native root (`ensure_home_native`'s own test)?
fn home_is_native() -> bool {
    #[cfg(feature = "unafs")]
    return crate::fs::bootdisk::live_table().volume_name("/").is_ok_and(|v| v == "native");
    #[cfg(not(feature = "unafs"))]
    false
}

/// Review dfa26850e C4b: would another login fail the same way? The store takes no writes, or this user's home is
/// parked and no home stands at its name. A store that does not answer is not a standing fault.
fn home_fault_stands(name: &[u8], uid: u32) -> bool {
    let Ok(fs) = store_mount() else { return false };
    if fs.write_veto().is_some() {
        return true;
    }
    home_set_aside(name, uid)
}

/// HELDHOME (SR10305): is this account's own FAT home the one that is set aside?
fn home_set_aside(name: &[u8], uid: u32) -> bool {
    let (Ok(fs), Ok(leaf)) = (store_mount(), core::str::from_utf8(name)) else { return false };
    let Ok((de, _, _)) = fs.locate_in_dir(0, "HOME") else { return false };
    let home_fc = de.first_cluster();
    matches!(fs.locate_in_dir(home_fc, leaf), Err(FatError::NotFound)) && parked_home_of(&fs, home_fc, uid).is_ok_and(|p| p.is_some())
}

/// The name of a parked home of `uid` in `HOME` that keeps `uid` from a fresh one, if any. HELDHOME (SR10305): one whose
/// record names another users store is another person's (uids are reissued by another store) and does not.
fn parked_home_of(fs: &FatFs, home_fc: u32, uid: u32) -> Result<Option<alloc::string::String>, UsersError> {
    let stem = alloc::format!("{:08X}.", uid);
    let ents = fs.read_dir(home_fc).map_err(map_fat)?;
    Ok(ents.iter().find(|e| e.is_dir && e.name().len() == 12 && e.name().to_ascii_uppercase().starts_with(&stem) && pathauth_core::held_blocks(held_rec_read(fs, e.name()).as_ref(), store_id())).map(|e| alloc::string::String::from(e.name())))
}

/// Review B2 witness: plant raw `bytes` as `HCRON/HOMEUID/<NAME>` on the store volume (a record the judge cannot read).
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn pathwit_homeuid_plant_raw(name: &str, bytes: &[u8]) -> bool {
    store_mount().ok().is_some_and(|fs| matches!(homeuid_fc(&fs, true), Ok(Some(fc)) if fat_write_in(&fs, fc, &homeuid_leaf(name), bytes).is_ok()))
}

/// Review B2 witness: give `HOME/<name>` a good record for `uid` from this store again.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn pathwit_homeuid_restore(name: &str, uid: u32) -> bool {
    store_mount().ok().is_some_and(|fs| homeuid_write(&fs, name, uid).is_ok())
}

/// Review c10cdcc19 C6 (SR10269): a session of `principal` opened; its Linux programs may make children again.
fn linux_begin_for(principal: &str) {
    #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
    crate::arch::linuxabi::session_begin(principal);
    #[cfg(not(all(target_arch = "x86_64", feature = "linuxabi")))]
    let _ = principal;
}

/// Review c10cdcc19 C8 (SR10269): `HOME/<uid 8 hex>.<NNN>` of THIS uid exists (a rollback that could not put a home
/// back, or a home held for this uid): no fresh home is made beside it. Uids are never reissued in one store, so a
/// parked home of a live uid is that user's own data. HELDHOME (SR10305): one from ANOTHER store with the same uid number
/// does not stand in the way (its record names the store); one with no record does. `Err(Volume)`, one serial line.
fn parked_home_refuse(fs: &FatFs, home_fc: u32, leaf: &str, uid: u32) -> Result<(), UsersError> {
    if let Some(p) = parked_home_of(fs, home_fc, uid)? {
        serial_println!("[users] home=HOME/{} refused reason=parked-home-of-this-uid parked=HOME/{}", leaf, p);
        return Err(UsersError::Volume);
    }
    Ok(())
}

/// Review C8 witness: park `HOME/<name>` in place under `uid` (what a rollback that could not put it back leaves).
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn pathwit_park(name: &str, uid: u32) -> bool {
    let Ok(fs) = store_mount() else { return false };
    let Ok(Some(home)) = fat_dir_fc(&fs, 0, "HOME", false) else { return false };
    fat_park_home(&fs, home, name, uid, pathauth_core::HeldWhy::Deleted).is_ok()
}

/// Review dfa26850e C5 (SR10269): `ensure_home` at login, asked once more after [`HOME_RETRY_MS`] when it fails: a
/// store that was busy for a moment must not close the person's home for the session. The caller has marked the home
/// unverified first and clears the mark only on `Ok`. A fault another try cannot help (`home_fault_stands`) is not retried.
fn login_home(name: &[u8], id: u32) -> Result<&'static str, UsersError> {
    store_settle_owed();
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    let first = if HOME_FAIL_ONCE.swap(false, core::sync::atomic::Ordering::AcqRel) { Err(UsersError::Volume) } else { ensure_home(name) };
    #[cfg(not(all(feature = "witness", feature = "tests-at-boot")))]
    let first = ensure_home(name);
    let Err(e) = first else {
        given_say(id); // HELDHOME (SR10305)
        return first;
    };
    if !home_is_native() && home_fault_stands(name, id) {
        return Err(e);
    }
    let t0 = crate::arch::ms();
    let mut turns = 0u32; // the clock may not move with interrupts masked: the wait is bounded by turns too
    while crate::arch::ms().saturating_sub(t0) < HOME_RETRY_MS && turns < 2_000_000 {
        crate::arch::sched::yield_now();
        turns += 1;
    }
    let second = ensure_home(name);
    serial_println!("[users] home=/home/{} retried first={} second={}", core::str::from_utf8(name).unwrap_or("?"), users_reason(e), match &second { Ok(v) => *v, Err(e) => users_reason(*e) });
    second
}

const HOME_RETRY_MS: u64 = 200;

#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
static HOME_FAIL_ONCE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The witness's `home-retry` leg: the next login's first `ensure_home` fails.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn pathwit_home_fail_once() {
    HOME_FAIL_ONCE.store(true, core::sync::atomic::Ordering::Release);
}

/// QUARRYPRINCIPAL C1 (SR10298), `tests glassauth` (test images only): one account made past [`reserved_name`], as a
/// machine that had such an account before the rule.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
static RESERVED_PAST: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
#[cfg(all(feature = "login", feature = "witness", feature = "tests-at-boot"))]
pub fn glasswit_create_reserved(name: &[u8], password: &[u8]) -> Result<u32, UsersError> {
    RESERVED_PAST.store(true, core::sync::atomic::Ordering::Release);
    let r = create_user(name, password);
    RESERVED_PAST.store(false, core::sync::atomic::Ordering::Release);
    r
}

// ── QUARRYPRINCIPAL C6 (LEDGER SR10298): a logout ends the person's export and screenshot before anything else closes ──
// They write as the person, so they are ended while the person's session still stands. Bounded: 2000 ms in total (a seat
// decision the owner may overrule); one frame of a very large export can outlast it, and then the unfinished file is kept
// and the notice says so. The outcome is told at that person's next login, from memory: a restart in between loses it.

const STOP_BOUND_MS: u64 = 2000;
/// The bound; `tests glassauth` sets 0 for its timed-out leg.
static STOP_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(STOP_BOUND_MS);
/// `(uid, notice)`: what to tell whom.
static STOPPED: Mutex<alloc::vec::Vec<(u32, &'static pathauth_core::Notice)>> = Mutex::new(alloc::vec::Vec::new());

/// Called first by [`logout`]. The root session's jobs (uid 0, before the first login) end like anyone's (review R10); only
/// with nobody logged in at all is there nothing to end.
fn stop_jobs() {
    let named = { let s = SESSION_LOCAL.lock(); (s.1 != 0).then_some(s.2) };
    let uid = match named { Some(u) => u, None if root_session() => 0, None => return };
    let (g, dl) = (crate::fs::pathauth::session_gen(), crate::arch::ms() + STOP_MS.load(core::sync::atomic::Ordering::Relaxed));
    let mut told: alloc::vec::Vec<&'static pathauth_core::Notice> = alloc::vec::Vec::new();
    crate::fs::pathauth::logout_step(crate::fs::pathauth::Logout::Stop(g, dl), &mut |n| told.push(n)); // the export and the screenshot register themselves
    if !told.is_empty() {
        let mut t = STOPPED.lock();
        for n in told {
            t.retain(|r| r.0 != uid || r.1.title != n.title);
            t.push((uid, n));
        }
    }
}

/// The login of the person whose job was ended says it, once. Nobody logs in as uid 0 again (root is locked), so what the
/// root session's logout ended is told to the next person who logs in.
pub fn stopped_say() {
    let uid = { let s = SESSION_LOCAL.lock(); if s.1 == 0 { return } s.2 };
    let mine: alloc::vec::Vec<&'static pathauth_core::Notice> = {
        let mut t = STOPPED.lock();
        let m = t.iter().filter(|r| r.0 == uid || r.0 == 0).map(|r| r.1).collect();
        t.retain(|r| r.0 != uid && r.0 != 0);
        m
    };
    let lost = { let mut t = LOST.lock(); t.iter().position(|r| r.0 == uid).map(|i| t.remove(i).1) };
    if let Some(text) = lost {
        serial_println!("[users] told uid={} \"File not saved\"", uid);
        crate::fs::pathauth::notice(b"File not saved", text.as_bytes());
    }
    for n in mine {
        serial_println!("[users] told uid={} \"{}\" \"{}\"", uid, n.title, n.text);
        crate::callout::post(b"system", n.title.as_bytes(), n.text.as_bytes(), b"", 0, b"");
    }
}

/// `tests glassauth`: the bound for the timed-out leg (`None` puts the real one back).
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn glasswit_stop_ms(ms: Option<u64>) {
    STOP_MS.store(ms.unwrap_or(STOP_BOUND_MS), core::sync::atomic::Ordering::Relaxed);
}

/// `tests glassauth`: what the next login of `uid` would be told, taken.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn glasswit_told(uid: u32) -> alloc::vec::Vec<&'static str> {
    let mut t = STOPPED.lock();
    let m = t.iter().filter(|r| r.0 == uid).map(|r| r.1.text).collect();
    t.retain(|r| r.0 != uid);
    m
}

/// PATHWALL (SR10311): [`login`] for `tests pathauth` (test images only).
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn pathwit_sign_in(name: &[u8], password: &[u8]) -> Result<(), UsersError> {
    login(name, password)
}

/// The open session's uid (0 = none), set with the arch's session record. `pathauth::session_principal` reads it instead
/// of the table: it is asked inside a mount-table build (`volbind::attach`), and the store's own save builds one under
/// `TABLE`, so on a native root every save in an open session waited for itself (HELDHOME SR10305).
static SESSION_UID: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

pub fn session_uid() -> Option<u32> {
    Some(SESSION_UID.load(core::sync::atomic::Ordering::Acquire)).filter(|&u| u != 0)
}

/// HELDHOME (LEDGER SR10305): this users store's id, for the record of a home that is set aside.
pub fn store_id_now() -> u64 {
    store_id()
}

// HELDHOME (LEDGER SR10305) — what is remembered of a FAT home that was set aside: `HCRON/HELDHOME/<parked leaf>`.
const HELD_DIR: &str = "HELDHOME";

/// `HCRON/HELDHOME`'s first cluster (made when `create`).
pub(super) fn held_dir_fc(fs: &FatFs, create: bool) -> Result<Option<u32>, UsersError> {
    let Some(h) = fat_dir_fc(fs, 0, pathauth_core::HCRON_DIR, create)? else { return Ok(None) };
    fat_dir_fc(fs, h, HELD_DIR, create)
}

fn held_rec_write(fs: &FatFs, parked: &str, name: &str, uid: u32, store: u64, why: pathauth_core::HeldWhy) -> Result<(), UsersError> {
    let mut n = name.len().min(16); // a folder a person made by hand may have a longer name: it is cut, never a reason to refuse
    while !name.is_char_boundary(n) {
        n -= 1;
    }
    let rec = pathauth_core::HeldRec::new(&name[..n], uid, store, why, crate::clock::unix_now().unwrap_or(0) as u64).ok_or(UsersError::BadName)?;
    let fc = held_dir_fc(fs, true)?.ok_or(UsersError::Volume)?;
    fat_write_in(fs, fc, &parked.to_ascii_uppercase(), &pathauth_core::held_encode(&rec))
}

/// The record of the set-aside home `parked` (`None`: none, torn, or unreadable).
pub(super) fn held_rec_read(fs: &FatFs, parked: &str) -> Option<pathauth_core::HeldRec> {
    let fc = held_dir_fc(fs, false).ok()??;
    pathauth_core::held_decode(&fat_read_in(fs, fc, &parked.to_ascii_uppercase(), 64).ok()??)
}

/// Remove the record of `parked` (its folder has gone back or away).
pub(super) fn held_rec_drop(fs: &FatFs, parked: &str) {
    if let Ok(Some(fc)) = held_dir_fc(fs, false) {
        if let Ok((de, l, o)) = fs.locate_in_dir(fc, &parked.to_ascii_uppercase()) {
            let _ = fs.delete_located(l, o, de.first_cluster());
        }
    }
}

/// `tests heldhome`: the record of the first set-aside home of `uid` as `(leaf, name, store is this one)`.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn heldwit_parked(uid: u32) -> Option<(alloc::string::String, alloc::string::String, bool)> {
    let fs = store_mount().ok()?;
    let home = fat_dir_fc(&fs, 0, "HOME", false).ok()??;
    let stem = alloc::format!("{:08X}.", uid);
    let l = fs.read_dir(home).ok()?.iter().find(|e| e.is_dir && e.name().starts_with(&stem)).map(|e| alloc::string::String::from(e.name()))?;
    let r = held_rec_read(&fs, &l)?;
    Some((l, alloc::string::String::from(r.name()), r.store == store_id()))
}

/// `tests heldhome`: is there a record `<uid>.000` at all?
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn heldwit_rec(uid: u32) -> bool {
    store_mount().ok().is_some_and(|fs| held_rec_read(&fs, &alloc::format!("{:08X}.000", uid)).is_some())
}

/// HELDHOME (LEDGER SR10305) fault 3: what the last deleted account's home became: 0 = there was none, 1 = a native
/// root's `/home/<name>`, left in place, 2 = a FAT home, set aside.
static DELETED_HOME: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// The sentence for it, where the account was deleted. Empty: the home was left in place (a native root).
pub fn deleted_home_words() -> &'static str {
    match DELETED_HOME.load(core::sync::atomic::Ordering::Acquire) {
        2 => pathauth_core::HOME_WAS_SET_ASIDE,
        1 => "",
        _ => "There was no home folder.",
    }
}

// HELDHOME (LEDGER SR10305) — what `fs::heldhome` asks the accounts store.

/// The LOGGED-IN administrator's name, asked at the moment of acting. Stricter than [`admin_authority`], which answers
/// `Ok` for the system principal while no store with an administrator is loaded: a damaged accounts file must not make
/// everyone at the screen an administrator of other people's files.
pub fn restore_authority(action: &str) -> Option<alloc::string::String> {
    let name = session_name_text()?;
    if admin_authority(action).is_err() || role_of(name.as_bytes()) != Some(Role::Admin) {
        return None;
    }
    Some(name)
}

/// The open session's account name.
pub fn session_name_text() -> Option<alloc::string::String> {
    let mut nb = [0u8; NAME_MAX];
    let n = whoami(&mut nb)?;
    core::str::from_utf8(&nb[..n]).ok().map(alloc::string::String::from)
}

/// Is the open session's own home open to it?
pub fn session_home_open() -> bool {
    let Some(p) = session_name_text().and_then(|n| id_of(n.as_bytes()).map(|u| alloc::format!("user:{}#{}", n, u))) else { return false };
    home_is_native() || !crate::fs::pathauth::home_unverified(&p)
}

/// The live account with this uid.
pub fn account_of_uid(uid: u32) -> Option<alloc::string::String> {
    let t = TABLE.lock();
    (0..t.count as usize).find(|&i| t.rows[i].uid == uid && t.rows[i].name() != ROOT_NAME).and_then(|i| core::str::from_utf8(t.rows[i].name()).ok().map(alloc::string::String::from))
}

pub fn home_is_native_now() -> bool {
    home_is_native()
}

/// The FAT volume the homes are on.
pub(super) fn store_volume() -> Result<FatFs, FatError> {
    store_mount()
}

/// `HOME`'s first cluster on it.
pub(super) fn fat_home_dir(fs: &FatFs) -> Option<u32> {
    fat_dir_fc(fs, 0, "HOME", false).ok().flatten().filter(|&c| c >= 2)
}

/// Bind home `name` to `uid` of this store (`HCRON/HOMEUID/<NAME>`).
pub(super) fn homeuid_bind(fs: &FatFs, name: &str, uid: u32) -> Result<(), UsersError> {
    homeuid_write(fs, name, uid)
}

/// Drop `name`'s home record (a restore that was undone).
pub(super) fn homeuid_unbind(fs: &FatFs, name: &str) {
    if let Ok(Some(fc)) = homeuid_fc(fs, false) {
        fat_drop_in(fs, fc, &homeuid_leaf(name));
    }
}

/// Remove file `leaf` of the kernel's directory `fc`, if it is there.
pub(super) fn fat_drop_in(fs: &FatFs, fc: u32, leaf: &str) {
    if let Ok((de, l, o)) = fs.locate_in_dir(fc, leaf) {
        if !de.is_dir {
            let _ = fs.delete_located(l, o, de.first_cluster());
        }
    }
}

/// Append `data` to file `leaf` of directory `fc` (made when absent).
pub(super) fn fat_append(fs: &FatFs, fc: u32, leaf: &str, data: &[u8]) -> Result<(), UsersError> {
    let (first, size, l, o) = match fs.locate_in_dir(fc, leaf) {
        Ok((de, l, o)) if !de.is_dir => (de.first_cluster(), de.size, l, o),
        Ok(_) => return Err(UsersError::Volume),
        Err(FatError::NotFound) => {
            let (_, l, o) = fs.create_in_dir(fc, leaf, 0x20).map_err(map_fat)?;
            (0, 0, l, o)
        }
        Err(e) => return Err(map_fat(e)),
    };
    let (n, _, _) = fs.write_grow(first, size, l, o, size, data).map_err(map_fat)?;
    if n == data.len() { Ok(()) } else { Err(UsersError::Volume) }
}

/// At `uid`'s login: say once that an administrator gave them files, and where they are.
pub fn given_say(uid: u32) {
    if let Some(folder) = crate::fs::heldhome::given_take(uid) {
        let n = &pathauth_core::FILES_ADDED;
        screen_notice(n.title.as_bytes(), n.text.replace(n.fill.0, &folder).as_bytes());
    }
}

/// `homes new <n> <name>` after its yes: ask for the new account's password with `passwd`'s prompt; the answer goes to
/// `homes::new_password`, which makes the account for the folder `leaf`.
pub fn homes_password_begin(name: &str, leaf: alloc::string::String, console: &mut crate::console::Console) {
    prompt_open(name.as_bytes(), 1, Some(leaf));
    console.println(&alloc::format!("passwd: new password for {} (not shown; Enter ends it, Ctrl-C cancels):", name));
}

/// HELDHOME (SR10305): the native home of an account being deleted. A home with no owner row (or one everyone reads by)
/// would stay readable by every account: it is set aside, sealed, before the account goes. One under its own person's
/// row stays where it is (that uid is never issued again). `Err`: it could not be asked or closed, so nothing is deleted.
#[cfg(feature = "unafs")]
fn delete_seal_home(name: &[u8], uid: u32) -> Result<Option<(alloc::string::String, Option<alloc::string::String>)>, UsersError> {
    store_settle_owed();
    use crate::fs::vfs::VfsError;
    let leaf = core::str::from_utf8(name).map_err(|_| UsersError::BadName)?;
    let refuse = |why: &str| {
        serial_println!("[users] delete refused reason={} name={}", why, leaf);
        UsersError::Volume
    };
    let mt = crate::shell::vfs_mount_table();
    let home = alloc::format!("{}/{}", HOME_ROOT, leaf);
    match mt.stat(&home) {
        Err(VfsError::NoSuchPath) => return Ok(None),
        Err(_) => return Err(refuse("home-lookup")),
        Ok(_) => {}
    }
    let row = home_owner_of(&mt, &home).map_err(|_| refuse("home-row"))?;
    if !pathauth_core::owner_reads_public(row.as_deref()) {
        return Ok(None);
    }
    let held = (0..100).map(|k| alloc::format!("{}/.held-{}-{}", HOME_ROOT, leaf, k)).find(|h| mt.stat(h).is_err()).ok_or_else(|| refuse("homes-full"))?;
    crate::fs::heldhome::set_aside(&home, Some(&held), leaf, row.as_deref(), uid).map_err(|_| refuse("home-seal"))?;
    serial_println!("[users] home={} held={} row={} (its account is deleted; everyone could read it)", home, held, row.as_deref().unwrap_or("none"));
    Ok(Some((held, row)))
}

/// A delete that failed after [`delete_seal_home`]: the home goes back under its name with the row it had. Where it cannot go back it stays set aside, and `homes` lists it.
#[cfg(feature = "unafs")]
fn delete_unseal_home(name: &[u8], held: &str, row: Option<&str>) {
    let Ok(leaf) = core::str::from_utf8(name) else { return };
    let r = crate::fs::heldhome::unset_aside(held, &alloc::format!("{}/{}", HOME_ROOT, leaf), row);
    serial_println!("[users] home={} restored={} reason={}", held, r.is_ok(), r.err().unwrap_or("-"));
}

// =========================================================================================
// BUSYACCOUNTS (LEDGER SR10241) — TAIL-APPENDED: the accounts read never fails open, never fails empty.
// The ONE asker of the store is `service`, paced by ONE `wholefile_core::Deferred` (the busy budget of the VFS retry,
// spent once; then a re-ask every `ACCT_CADENCE_MS`). The service loop must not sleep (it paints the glass), so it
// does not pause: its next pass IS the re-ask. While the read is Waiting nothing is published and the 30 s no-store
// fallback is refused (the store is present); once Unreadable the stage is `BootStage::Unreadable`: no desktop, no
// first-user form, no account change, the safe screen (video/login.rs `open_unreadable`). The first read that succeeds
// takes the screen down and resolves the stage from the REAL store, with no reboot.
// =========================================================================================


const ACCT_CADENCE_MS: u64 = 1000;
static ACCT: crate::sync::Mutex<wholefile_core::Deferred> = crate::sync::Mutex::new(wholefile_core::Deferred::new(wholefile_core::BUSY_BUDGET, ACCT_CADENCE_MS));
/// 0 = nothing seen, 1 = waiting (the store answered busy), 2 = unreadable, 3 = known.
static ACCT_STATE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
static ACCT_UNREAD_T0: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static ACCT_UNREAD_PENDING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static ACCT_SEEN_DESKTOP: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static ACCT_SEEN_FORM: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static ACCT_UNREAD_PASSES: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Is the accounts store READ (the FAT copy and, on a native root, the seat)? Every credential check and every account
/// change asks this first.
pub fn acct_known() -> bool {
    ACCT_STATE.load(core::sync::atomic::Ordering::Acquire) == 3
}






/// `service`'s Ok arm, first: the read succeeded. A store that WAS unreadable recovers here.
fn acct_on_known() {
    use core::sync::atomic::Ordering;
    let now = crate::arch::ms();
    let _ = ACCT.lock().answer(now, wholefile_core::Outcome::Ok);
    let was = ACCT_STATE.swap(3, Ordering::AcqRel);
    if was == 2 {
        ACCT_UNREAD_PENDING.store(false, Ordering::Release);
        #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
        crate::video::crystal::login::close_unreadable("the store read");
        let ms = now.saturating_sub(ACCT_UNREAD_T0.load(Ordering::Acquire));
        serial_println!("[users] accounts readable after {} ms (no reboot); the stage is read from the store now", ms);
        acct_verdict(ms);
    }
}


/// The ACCTBUSY witness's two "never while the store cannot be read" terms, sampled on every pass that met it (waiting
/// or unreadable): a desktop (or one allowed), a first-user form prompt.
fn acct_seen_sample() {
    use core::sync::atomic::Ordering;
    if crate::boot::desktop() || desktop_allowed() {
        ACCT_SEEN_DESKTOP.store(true, Ordering::Release);
    }
    if FU_PROMPTS.load(Ordering::Relaxed) != 0 {
        ACCT_SEEN_FORM.store(true, Ordering::Release);
    }
}

fn screen_unreadable() {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    crate::video::crystal::login::open_unreadable();
}

/// `boot_session`'s tail: the unreadable screen owed before the glass was up.
fn open_pending_unreadable() {
    if ACCT_UNREAD_PENDING.swap(false, core::sync::atomic::Ordering::AcqRel) && ACCT_STATE.load(core::sync::atomic::Ordering::Acquire) == 2 {
        screen_unreadable();
    }
}

/// The QEMU witness's injection (`witness` builds only): `UNAOS_ACCTBUSY=<fat|seat>:<ms>` answers that read Busy for
/// `<ms>` from its first ask. Read at build time like hw.rs's `UNAOS_PLATFORM` (not a cargo feature, not on media).
#[cfg(feature = "witness")]
const ACCT_INJECT: Option<&str> = option_env!("UNAOS_ACCTBUSY");
#[cfg(not(feature = "witness"))]
const ACCT_INJECT: Option<&str> = None;
static ACCT_INJECT_T0: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

fn acct_inject_spec() -> Option<(&'static str, u64)> {
    let v = ACCT_INJECT?;
    let (k, ms) = v.split_once(':')?;
    Some((k, ms.parse().ok()?))
}

/// `Some(busy)` while the injection for `kind` is live.
fn acct_inject(kind: &str) -> Option<()> {
    use core::sync::atomic::Ordering;
    let (k, ms) = acct_inject_spec()?;
    if k != kind {
        return None;
    }
    let now = crate::arch::ms().max(1);
    let t0 = match ACCT_INJECT_T0.compare_exchange(0, now, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => {
            serial_println!("[acctbusy] armed read={} ms={} (witness injection: the accounts read answers busy)", kind, ms);
            now
        }
        Err(t) => t,
    };
    if now.saturating_sub(t0) < ms { Some(()) } else { None }
}

/// The FAT copy's injection point (`read_root_file`).
fn acct_inject_fat() -> Option<FatError> {
    acct_inject("fat").map(|_| FatError::Busy)
}

/// The witness verdict, said at the recovery of an INJECTED unreadable stretch.
fn acct_verdict(ms: u64) {
    use core::sync::atomic::Ordering;
    let Some((k, inj)) = acct_inject_spec() else { return };
    let desk = ACCT_SEEN_DESKTOP.load(Ordering::Acquire);
    let form = ACCT_SEEN_FORM.load(Ordering::Acquire);
    let passes = ACCT_UNREAD_PASSES.load(Ordering::Relaxed);
    let walls = crate::arch::ms() >= STAGE_WAIT_MS; // READSIDE3 (SR10256): the 30 s no-store wall the old term watched is gone (the seat machine publishes R77's desktop only when it is settled that no store exists); the term now says the unreadable stretch ended past 30 s of boot (the root pass's verdict), with no desktop and no form in it — an injection armed after 30 s (the service's first ask under load) no longer reads FAIL for a wall that cannot fall
    let pass = !desk && !form && passes > 0 && walls;
    serial_println!(
        ":: ACCTBUSY: read={} injected_ms={} unreadable_ms={} passes={} stage_while=unreadable desktop_while={} first_user_while={} past_wall={} recovered=1 -> {} ::",
        k, inj, ms, passes, desk as u8, form as u8, walls as u8, if pass { "PASS" } else { "FAIL" }
    );
}

// =========================================================================================
// READSIDEFIX (LEDGER SR10249, F2) — TAIL-APPENDED: the Unreadable screen says what is wrong, in words a person can act on.
// =========================================================================================
static ACCT_CAUSE: crate::sync::Mutex<Option<wholefile_core::presence::Why>> = crate::sync::Mutex::new(None);



/// The two lines of cause the accounts screen shows (empty when not known).
pub fn unreadable_cause() -> (&'static [u8], &'static [u8]) {
    match *ACCT_CAUSE.lock() {
        Some(w) => {
            let (a, b) = wholefile_core::presence::words(w);
            (a.as_bytes(), b.as_bytes())
        }
        None => (b"", b""),
    }
}







// =========================================================================================
// READSIDEFIX (LEDGER SR10249, D1 / H3) — TAIL-APPENDED: no FAT store is not "no accounts".
// =========================================================================================





// =========================================================================================
// READSIDE3 (LEDGER SR10256) — TAIL-APPENDED: the THIN FEEDER of `wholefile_core::seat`, the one machine that decides what
// the boot shows. Each pass: ask the probes the last `Out` asked for (afresh), `Seat::step`, print the trace (witness
// builds), do what `Out` says. No decision about what to show is made here: device calls, adopting the image the machine
// named, and painting.
// =========================================================================================
use wholefile_core::seat as seatm;

static SEAT_M: Mutex<seatm::Seat> = Mutex::new(seatm::Seat::new());
static SEAT_ASKS: Mutex<seatm::Asks> = Mutex::new(seatm::Seat::FIRST_ASKS);
/// The images read this pass (the rungs, then the native seat's): the one the machine adopts is taken from here.
type SeatImgs = [Option<alloc::vec::Vec<u8>>; seatm::RUNGS + 1];
const NO_IMGS: SeatImgs = [const { None }; seatm::RUNGS + 1];
static SEAT_IMG: Mutex<SeatImgs> = Mutex::new(NO_IMGS);
/// The key candidates' handles of the last key ask.
#[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
static SEAT_KH: Mutex<[Option<crate::drivers::block::BlockHandle>; seatm::KEY_CANDS]> = Mutex::new([None; seatm::KEY_CANDS]);
static SEAT_SHOWN: Mutex<Option<seatm::Screen>> = Mutex::new(None);
/// The found root's rung and each rung's write posture, from the last store ask.
static SEAT_ROOT_RUNG: Mutex<Option<usize>> = Mutex::new(None);
static SEAT_RW: Mutex<[bool; seatm::RUNGS]> = Mutex::new([false; seatm::RUNGS]);

/// The FAT copy's load line (the shape the login specs pin): the rung, its posture, what it held.
fn load_line(i: usize, img: Option<&[u8]>, fresh_uid: u32) {
    let veto = if SEAT_RW.lock()[i] { "rw" } else { "ro" };
    let via = RUNG_NAMES[i];
    match img.and_then(|b| parse_image(b).ok()) {
        None => crate::bootlog_println!("[users] load volume=el0-fat({}) via={} src=none users=0 (fresh store) next_uid={}", veto, via, fresh_uid),
        Some(p) => crate::bootlog_println!(
            "[users] load volume=el0-fat({}) via={} src=dat users={} seq={} ver={} next_uid={} legacy_rows={}",
            veto, via, p.count, p.seq, p.ver, p.next_uid,
            (0..p.count as usize).filter(|&i| p.rows[i].kdf == KDF_LEGACY).count()
        ),
    }
}
/// The rungs' answers of the last store ask (the Desktop arm's SKIPPED/FAIL verdict reads them).
static SEAT_RUNGS: Mutex<[wholefile_core::presence::Answer; seatm::RUNGS]> = Mutex::new([wholefile_core::presence::Answer::NoDevice; seatm::RUNGS]);
#[cfg(feature = "witness")]
static SEAT_TRACE_LAST: Mutex<Option<alloc::string::String>> = Mutex::new(None);

/// The rows of a parsed image that are not root's (the `user_count` rule).
fn nonroot(p: &Parsed) -> u8 {
    (0..p.count as usize).filter(|&i| p.rows[i].name() != ROOT_NAME).count().min(255) as u8
}

/// NEVERSAVED (LEDGER SR11149): a first save that was cut before its bytes leaves an empty `USERS.NEW` and no `USERS.DAT`. It never held
/// an account, so there are none: the form, not "damaged".
fn never_saved(leaf: &str, b: &[u8]) -> bool {
    let empty = leaf == USERS_TMP_FILE && b.is_empty();
    if empty {
        serial_println!("[users] {} is empty and there is no {}: a first save was cut, no accounts", USERS_TMP_FILE, USERS_FILE);
    }
    empty
}

fn file_of_image(b: &[u8]) -> seatm::File {
    match parse_image(b) {
        Ok(p) => seatm::File::Users(nonroot(&p)),
        Err(_) => seatm::File::Bad(wholefile_core::presence::Answer::Damaged),
    }
}

/// review3 3(d): a FAT read error in the words that are true for it.
fn fat_file_err(e: FatError) -> seatm::File {
    use wholefile_core::presence::Answer;
    match e {
        FatError::Busy => seatm::File::Bad(Answer::Busy),
        FatError::Io => seatm::File::Bad(Answer::Failed),
        FatError::BadChain | FatError::OutOfVolume | FatError::Unsupported => seatm::File::Bad(Answer::Damaged),
        _ => seatm::File::Other,
    }
}

/// SEATDISKS (LEDGER SR10460): the disks the accounts question asks, one rung each. 0..4 the ladder as it was; 4 the root when
/// it is on none of the others (a second USB disk started this machine); 5..8 the other SATA disks; from 8 the UnaFS volumes
/// of the same fixed disks, which hold accounts too when they are not the one this boot opened.
const RUNG_NAMES: [&str; seatm::RUNGS] = ["global", "sdhc", "ahci", "nvme", "root-usb", "ahci1", "ahci2", "ahci3", "ahci-unafs", "ahci1-unafs", "ahci2-unafs", "ahci3-unafs", "nvme-unafs", "sdhc-unafs", "global-unafs", "-"];
const RUNG_ROOT: usize = 4;
const RUNG_VOLS: usize = 8;

#[cfg(all(target_arch = "x86_64", feature = "ahci"))]
const _: () = assert!(crate::drivers::block::MAX_AHCI_DISKS <= 4, "SEATDISKS: a SATA disk without a rung is never asked for accounts");

/// The SATA disk of registry entry `ix`.
fn sata(ix: usize) -> Option<crate::fs::fat::BlockSource> {
    #[cfg(all(target_arch = "x86_64", feature = "ahci"))]
    {
        return crate::drivers::block::ahci_port_at(ix).map(crate::fs::fat::BlockSource::Ahci);
    }
    #[allow(unreachable_code)]
    {
        let _ = ix;
        None
    }
}

/// The card in the machine's own slot, where it is not the global disk.
fn own_card() -> Option<crate::fs::fat::BlockSource> {
    #[cfg(all(target_arch = "x86_64", feature = "sdhcblk"))]
    if sdhc_registered() {
        return Some(crate::fs::fat::BlockSource::Sdhc);
    }
    #[cfg(all(target_arch = "aarch64", feature = "tegra", feature = "sdmmc"))]
    if crate::fs::fat::source_device(crate::fs::fat::BlockSource::SdMmc).is_some() {
        return Some(crate::fs::fat::BlockSource::SdMmc);
    }
    None
}

/// The FAT source of rung `i` when its registry holds a disk.
fn rung_source(i: usize) -> Option<crate::fs::fat::BlockSource> {
    match i {
        0 if crate::drivers::block::info().is_some() => Some(crate::fs::fat::BlockSource::Default),
        1 => own_card(),
        2 => sata(0),
        #[cfg(all(target_arch = "x86_64", feature = "nvme"))]
        3 if nvme_registered() => Some(crate::fs::fat::BlockSource::Nvme),
        RUNG_ROOT => *SEAT_ROOT_SRC.lock(),
        5..RUNG_VOLS => sata(i - 4),
        _ => None,
    }
}

/// The disk whose UnaFS volume rung `i` is.
fn rung_volume(i: usize) -> Option<crate::fs::fat::BlockSource> {
    match i {
        RUNG_VOLS..12 => sata(i - RUNG_VOLS),
        12 => rung_source(3),
        13 => own_card(),
        14 => rung_source(0),
        _ => None,
    }
}

/// The root's source while it is on no other rung ([`RUNG_ROOT`]).
static SEAT_ROOT_SRC: Mutex<Option<crate::fs::fat::BlockSource>> = Mutex::new(None);

/// The rung the found root is on. The first USB disk is the global one wherever that slot holds it.
fn root_rung_of(src: crate::fs::fat::BlockSource) -> usize {
    use crate::fs::fat::{source_unit, BlockSource};
    let same = |s: BlockSource| s == src || (s == BlockSource::Default && src == BlockSource::Usb && source_unit(s) == Some(0));
    if let Some(i) = (0..RUNG_VOLS).filter(|i| *i != RUNG_ROOT).find(|i| rung_source(*i).is_some_and(same)) {
        return i;
    }
    *SEAT_ROOT_SRC.lock() = Some(src);
    RUNG_ROOT
}

/// Is rung `i` asked this boot ([`seatm::asked`])? A root once found stays asked while the walk looks again.
fn rung_asked(i: usize, src: crate::fs::fat::BlockSource) -> bool {
    seatm::asked(crate::fs::fat::removable(src), *SEAT_ROOT_RUNG.lock() == Some(i))
}

fn rung_probe(i: usize) -> (seatm::Rung, Option<alloc::vec::Vec<u8>>) {
    use wholefile_core::presence::Answer;
    let kind = match i {
        2 | 3 | 5..RUNG_VOLS => seatm::RungKind::InternalBoot,
        RUNG_VOLS.. => seatm::RungKind::Volume,
        _ => seatm::RungKind::Removable,
    };
    let none = seatm::Rung { kind, ..seatm::Rung::NONE };
    if i >= RUNG_VOLS {
        return volume_probe(i, none);
    }
    let Some(src) = rung_source(i).filter(|s| rung_asked(i, *s)) else { return (none, None) };
    match crate::fs::fat::mount_source(src) {
        Err(e) => (seatm::Rung { mount: crate::fs::fat::answer_of(e), ..none }, None),
        Ok(fs) => {
            let writable = fs.write_veto().is_none();
            let r = read_root_file(&fs, USERS_FILE).and_then(|d| match d {
                Some(b) => Ok(Some(b)),
                None => read_root_file(&fs, USERS_TMP_FILE).map(|t| t.filter(|b| !never_saved(USERS_TMP_FILE, b))),
            });
            let (file, img) = match r {
                Ok(None) => (seatm::File::Absent, None),
                Ok(Some(b)) => (file_of_image(&b), Some(b)),
                Err(e) => (fat_file_err(e), None),
            };
            (seatm::Rung { mount: Answer::Read, file, writable, kind, vol: store_fp(&fs) }, img) // READSIDE4: the volume identity from THIS mount
        }
    }
}

/// The accounts file of a UnaFS volume this boot did not open. The opened one is the native seat's own question, so its rung
/// reads as a volume without accounts.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn volume_probe(i: usize, none: seatm::Rung) -> (seatm::Rung, Option<alloc::vec::Vec<u8>>) {
    use wholefile_core::presence::Answer;
    let Some(src) = rung_volume(i).filter(|s| !crate::fs::fat::removable(*s)) else { return (none, None) };
    let h = crate::fs::fat::handle_of(src);
    let read = seatm::Rung { mount: Answer::Read, ..none };
    if crate::fs::unafs::mount_bound_handle() == Some(h) {
        return (read, None);
    }
    for f in [USERS_FILE, USERS_TMP_FILE] {
        match crate::fs::unafs::read_beside(h, &alloc::format!("/system/{}", f), USERS_IMAGE_MAX) {
            Ok(Some(b)) if never_saved(f, &b) => {}
            Ok(Some(b)) => return (seatm::Rung { file: file_of_image(&b), ..read }, Some(b)),
            Ok(None) => {}
            Err(a) => return (seatm::Rung { mount: a, ..none }, None),
        }
    }
    (read, None)
}

#[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
fn volume_probe(i: usize, none: seatm::Rung) -> (seatm::Rung, Option<alloc::vec::Vec<u8>>) {
    let _ = rung_volume(i);
    (none, None)
}

fn leaf_err(w: &str) -> seatm::File {
    use wholefile_core::presence::Answer;
    match w {
        "busy" => seatm::File::Bad(Answer::Busy),
        "damaged" | "oversize" => seatm::File::Bad(Answer::Damaged),
        "read" | "owner" => seatm::File::Bad(Answer::Failed),
        _ => seatm::File::Other,
    }
}

/// The native seat: `/system/USERS.DAT`, then the interrupted swap's temp, at kernel authority. A leaf not owned by the
/// kernel is ABSENT (never adopted) — its safety depends on the path-syscall wall (exec-pathauth): stated, not fixed here.
fn native_probe() -> (seatm::Native, Option<alloc::vec::Vec<u8>>) {
    use crate::fs::sysleaf::{self, Leaf};
    if !sysleaf::active() {
        return (seatm::Native::NONE, None);
    }
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    let writable = !crate::fs::unafs::root_read_only();
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    let writable = true;
    let n = |leaf| seatm::Native { bound: true, leaf, writable };
    if acct_inject("seat").is_some() {
        return (n(seatm::File::Bad(wholefile_core::presence::Answer::Busy)), None);
    }
    for f in [USERS_FILE, USERS_TMP_FILE] {
        match sysleaf::read(f, USERS_IMAGE_MAX) {
            Leaf::Kernel(b) if never_saved(f, &b) => {}
            Leaf::Kernel(b) => return (n(file_of_image(&b)), Some(b)),
            Leaf::Error(w) => return (n(leaf_err(w)), None),
            Leaf::Foreign => serial_println!("[users] /system/{} REFUSED reason=not-kernel-owned (never adopted; read as absent) ::", f),
            Leaf::Absent => {}
        }
    }
    (n(seatm::File::Absent), None)
}

/// One accounts ask: every probe asked afresh.
fn store_probe() -> seatm::Store {
    use wholefile_core::presence::Answer;
    let _ = crate::shell::vfs_mount_table(); // a fresh bind: the root walk and the boot disk's native probe
    #[allow(unused_mut)]
    let mut readers = [seatm::Probe::Got(Answer::NoDevice); 2];
    #[cfg(all(target_arch = "x86_64", feature = "ahciroot"))]
    {
        readers[0] = crate::fs::unafs::ahci_reader_answer().map_or(seatm::Probe::NotAsked, seatm::Probe::Got);
    }
    #[cfg(all(target_arch = "x86_64", feature = "nvme", feature = "unafs"))]
    {
        readers[1] = crate::fs::unafs::nvme_reader_answer().map_or(seatm::Probe::NotAsked, seatm::Probe::Got);
    }
    let (walk_busy, root, root_pass, src) = crate::fs::bootdisk::root_seen();
    let root_rung = src.map(root_rung_of);
    if root_rung.is_some() {
        *SEAT_ROOT_RUNG.lock() = root_rung; // READSIDE5 (round 5, item 8): the native seat travels in the machine's `Out::pin`, not in a static beside it
    }
    let (mut rungs, mut imgs) = ([seatm::Rung::NONE; seatm::RUNGS], NO_IMGS);
    for i in 0..RUNG_VOLS {
        (rungs[i], imgs[i]) = rung_probe(i);
    }
    let (native, nb) = native_probe();
    let has = |f: seatm::File| matches!(f, seatm::File::Users(n) if n > 0);
    // the system's own accounts are there: no other volume is opened for the question
    if !(native.bound && has(native.leaf)) && !root_rung.is_some_and(|i| has(rungs[i].file)) {
        for i in RUNG_VOLS..seatm::RUNGS {
            (rungs[i], imgs[i]) = rung_probe(i);
        }
    }
    imgs[seatm::RUNGS] = nb;
    *SEAT_IMG.lock() = imgs;
    *SEAT_RUNGS.lock() = rungs.map(|r| r.mount);
    *SEAT_RW.lock() = rungs.map(|r| r.writable);
    let root_rung = root_rung.map(|i| i as u8);
    seatm::Store { walk_busy, root, root_pass, root_rung, native_capable: cfg!(any(target_arch = "aarch64", feature = "unafs")), readers, rungs, native }
}

/// The key probe: per candidate. A build with no unlock form reports no candidate it could unlock (a keyed root then
/// reads as the system disk "locked and its unlock form could not be opened", as before).
fn key_probe() -> [seatm::KeyCand; seatm::KEY_CANDS] {
    #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        let (c, h) = crate::fs::unafs::keyboot_cands();
        *SEAT_KH.lock() = h;
        return c;
    }
    #[allow(unreachable_code)]
    [seatm::KeyCand::Absent; seatm::KEY_CANDS]
}

/// KEYBOOT's once-line for a root that holds no key (the fold is the core's `key_of`; this only says it).
fn key_said(c: &[seatm::KeyCand]) {
    #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        use core::sync::atomic::Ordering::{Acquire, Release};
        if KB_HOLD.load(Acquire) == 0 && seatm::key_of(c) == seatm::KeyFold::Passed {
            KB_HOLD.store(KB_PASS, Release);
            serial_println!("[keyboot] root={} hold=none", if c.contains(&seatm::KeyCand::Unkeyed) { "unkeyed" } else { "none" });
        }
    }
    let _ = c;
}

fn seat_unlocked() -> bool {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        return crate::fs::unafs::root_unlocked();
    }
    #[allow(unreachable_code)]
    false
}

fn trace(p: &seatm::Pass, out: &seatm::Out) {
    #[cfg(feature = "witness")]
    {
        let line = seatm::trace::encode(p, out);
        let tail = line.split_once(' ').map(|x| x.1).unwrap_or("");
        let mut last = SEAT_TRACE_LAST.lock();
        if last.as_deref() != Some(tail) {
            *last = Some(alloc::string::String::from(tail));
            drop(last);
            serial_println!("[seat] {}", line);
        }
    }
    #[cfg(not(feature = "witness"))]
    let _ = (p, out);
}

/// THE accounts pass (`service` until the boot's screen is published).
fn seat_service() {
    #[cfg(target_arch = "x86_64")]
    if seat_awaits_starter() {
        return;
    }
    let asks = *SEAT_ASKS.lock();
    let pass = seatm::Pass {
        now: crate::arch::ms(),
        disks: store_ready(),
        unlocked: seat_unlocked(),
        key: if asks.key { seatm::Probe::Got(key_probe()) } else { seatm::Probe::NotAsked },
        store: if asks.store { seatm::Probe::Got(store_probe()) } else { seatm::Probe::NotAsked },
    };
    let out = { let mut m = SEAT_M.lock(); let o = m.step(&pass); *SEAT_ASKS.lock() = o.asks; o }; // READSIDE5 (item 11): the asks are written under SEAT_M, so a Retry pressed mid-pass (`seat_press`, same lock order) is never overwritten
    trace(&pass, &out);
    if let seatm::Probe::Got(c) = pass.key {
        key_said(&c);
    }
    // READSIDE5 (item 11): SEAT_ASKS was written above, inside SEAT_M
    seat_act(&out);
}

/// LATESTICK (SR11145): while the disk the computer started from may still come, no other disk is asked for accounts and no unlock form
/// opens. The machine begins anew when that is over, so none of its clocks has run meanwhile.
#[cfg(target_arch = "x86_64")]
fn seat_awaits_starter() -> bool {
    use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
    static WAITED: AtomicBool = AtomicBool::new(false);
    /// A stick that is only a little late is not worth a screen.
    const SAY_MS: u64 = 8_000;
    let unlocking = matches!(*SEAT_SHOWN.lock(), Some(seatm::Screen::Unlock(_)));
    if !unlocking && crate::fs::bootdisk::starter_awaited() {
        WAITED.store(true, Relaxed);
        let screen = if crate::arch::ms() < SAY_MS { seatm::Screen::Splash(seatm::Wait::SystemDisk) } else { seatm::Screen::Unreadable(wholefile_core::presence::Why::Starter) };
        seat_act(&seatm::Out { screen, adopt: seatm::Adopt::None, migrate: false, pin: seatm::Pin::None, unread: 0, asks: seatm::Asks { key: false, store: false } });
        return true;
    }
    if WAITED.swap(false, Relaxed) {
        *SEAT_M.lock() = seatm::Seat::new();
        *SEAT_ASKS.lock() = seatm::Seat::FIRST_ASKS;
    }
    false
}

/// Do what the machine said.
fn seat_act(out: &seatm::Out) {
    use core::sync::atomic::Ordering;
    use seatm::Screen;
    let prev = SEAT_SHOWN.lock().replace(out.screen);
    if prev == Some(out.screen) && !out.screen.terminal() {
        return;
    }
    // leaving the accounts screen or the splash words
    if let Some(Screen::Unreadable(_)) = prev {
        if !matches!(out.screen, Screen::Unreadable(_)) {
            // READSIDE6 (decision 2): to Splash (a Retry, or the next answer is a wait) the screen STAYS up and says
            seat_leave_unreadable(out.screen); // "Asking again…"; it closes only on Login/FirstUser/Desktop/Unlock, saying why (tail)
            // (ACCT_UNREAD_PENDING is cleared there only when the screen closes)
        }
    }
    match out.screen {
        Screen::Splash(w) => {
            let _ = ACCT_STATE.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire);
            match w {
                seatm::Wait::Disk => crate::fs::bootstep::open("store-wait", "Waiting for the disk"),
                seatm::Wait::SystemDisk => crate::fs::bootstep::open("root-wait", "Waiting for the system disk"),
                seatm::Wait::Accounts => crate::fs::bootstep::open("users-load", "Reading the volume"),
            }
            acct_seen_sample();
        }
        Screen::Unlock(i) => seat_unlock(i),
        Screen::Unreadable(why) => {
            *ACCT_CAUSE.lock() = Some(why); ACCT_ASKING.store(false, Ordering::Release); // READSIDE6: a cause again, not "Asking again…"
            let now = crate::arch::ms();
            if ACCT_STATE.swap(2, Ordering::AcqRel) != 2 {
                ACCT_UNREAD_T0.store(now, Ordering::Release);
                serial_println!("[users] accounts UNREADABLE store={} at={} (no desktop, no first-user form, no account change; asked again every {} ms)", if crate::fs::sysleaf::active() { "unafs" } else { "fat" }, crate::fs::bootdisk::settle_word(why), ACCT_CADENCE_MS);
                stage_publish(BootStage::Unreadable, "store-unreadable"); crate::fs::sysdisk::decided();
            } else {
                serial_println!("[users] accounts UNREADABLE cause now at={}", crate::fs::bootdisk::settle_word(why));
            }
            if DESKTOP_IGNITED.load(Ordering::Acquire) {
                screen_unreadable();
            } else {
                ACCT_UNREAD_PENDING.store(true, Ordering::Release);
            }
            ACCT_UNREAD_PASSES.fetch_add(1, Ordering::Relaxed);
            acct_seen_sample();
        }
        Screen::Login | Screen::FirstUser => {
            if prev.map_or(false, |p| p.terminal()) {
                return;
            }
            seat_adopt(out);
            seat_published();
        }
        Screen::Desktop => {
            if prev == Some(Screen::Desktop) {
                return;
            }
            seat_desktop();
        }
    }
}

/// The unlock form for key candidate `i` (the machine chose it), once.
fn seat_unlock(i: u8) {
    #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        use core::sync::atomic::Ordering::Release;
        if let Some(h) = SEAT_KH.lock()[i as usize] {
            crate::fs::unafs::keyboot_take(h);
        }
        KB_HOLD_T0.store(crate::arch::ms(), Release);
        KB_HOLD.store(KB_HELD, Release);
        serial_println!("[keyboot] hold OPEN root=keyed cand={} (the unlock form is up; nothing binds the root until its password or its recovery words open it)", i);
        crate::video::crystal::login::close_unreadable("the system disk is keyed: the unlock form");
        crate::video::crystal::login::open_unlock();
        keyboot_form_up();
    }
    #[cfg(not(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware")))))]
    let _ = i;
}

/// Adopt the image the machine named into TABLE and seat it; the migration if it said so. The machine has published the
/// seat; the volume a save may write is `out.pin`, checked by `save_target` at every write (`store_mount_write`).
fn seat_adopt(out: &seatm::Out) {
    use core::sync::atomic::Ordering;
    // READSIDE4 D6 (SR10256): `may_write` is gone (it was only a debug_assert); the gates are `acct_known` (RAM) and the pin
    // the keyed root was opened: say the hold's release (KEYBOOT's line)
    #[cfg(all(feature = "login", any(all(target_arch = "x86_64", feature = "wc", feature = "unafs"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    if KB_HOLD.load(Ordering::Acquire) == KB_HELD {
        KB_HOLD.store(KB_OPENED, Ordering::Release);
        KB_HOLD_END.store(crate::arch::ms().max(1), Ordering::Release);
        serial_println!("[keyboot] hold released held_ms={} (the root is bound with its key; the boot goes on: users-load, root-mount, stage-resolve)", crate::arch::ms().saturating_sub(KB_HOLD_T0.load(Ordering::Acquire)));
    }
    let imgs = core::mem::replace(&mut *SEAT_IMG.lock(), NO_IMGS);
    let (img, native, rung) = match out.adopt {
        seatm::Adopt::Native => (imgs[seatm::RUNGS].clone(), matches!(out.pin, seatm::Pin::Native), None),
        seatm::Adopt::Rung(i) => (imgs[i as usize].clone(), matches!(out.pin, seatm::Pin::Native), Some(i as usize)), // READSIDE5 (round 5, item 8): the seat IS `out.pin` (Native -> SEAT_UNAFS, Fat -> SEAT_FAT); no second encoding
        seatm::Adopt::None => (None, matches!(out.pin, seatm::Pin::Native), None),
    };
    #[cfg(feature = "witness")]
    cardaccounts_said(&imgs, img.as_deref(), out);
    if let Some(s) = rung.and_then(|i| rung_source(i).or_else(|| rung_volume(i))) {
        crate::fs::sysdisk::accounts(s, matches!(out.pin, seatm::Pin::Fat { rung: p, .. } if Some(p as usize) == rung)); // SR10494: that disk, and no other
    }
    let mut t = TABLE.lock();
    match img.as_ref().and_then(|b| parse_image(b).ok()) {
        Some(p) => {
            t.seq = p.seq;
            t.count = p.count;
            t.rows = p.rows;
            t.next_uid = p.next_uid;
        }
        None => t.next_uid = fresh_uid_base(),
    }
    t.loaded = true;
    let half = img.as_ref().and_then(|b| parse_image(b).ok()).and_then(|p| p.half);
    *STORE_OWED.lock() = Some(img.as_ref().filter(|b| parse_image(b).is_ok()).map(|b| header_store_id(b))); // before the first save of this seat (SR10473)
    if let seatm::Pin::Fat { rung: pr, vol } = out.pin {
        if Some(pr as usize) == rung { store_pin_at(pr as usize, vol); }
    }
    // READSIDE4 D1 (SR10256): the pin is the publishing pass's own volume (the mount that read the adopted image), no
    // second mount that could answer Busy or find another volume (`Out::pin`, `store_pin_at`)
    let ri = rung.or(*SEAT_ROOT_RUNG.lock());
    match (ri, out.adopt) {
        (Some(i), _) if out.adopt != seatm::Adopt::Native || imgs[i].is_some() => load_line(i, imgs[i].as_deref(), t.next_uid),
        (None, seatm::Adopt::Native) => crate::bootlog_println!("[users] load volume=none (no FAT store rung; a native root is bound: its /system/USERS.DAT is the seat) users=0"),
        _ => {}
    }
    if native {
        SEAT.store(SEAT_UNAFS, Ordering::Release);
        SEAT_SRC.store(if out.adopt == seatm::Adopt::Native { 1 } else if out.migrate { 2 } else { 3 }, Ordering::Relaxed);
        serial_println!("[users] seat store=unafs:/system/USERS.DAT src={} users={} (FAT copy read-only: installer bare-boot path, R99) ::", match out.adopt { seatm::Adopt::Native => "unafs", seatm::Adopt::Rung(_) => "fat", _ => "fresh" }, t.count);
        if out.migrate {
            let r = flush_unafs(&mut t);
            serial_println!("[users] migrate USERS.DAT fat -> unafs:/system/USERS.DAT users={} -> {} ::", t.count, if r.is_ok() { "ok" } else { "FAILED (kept in RAM; the next save retries)" });
        }
    } else {
        SEAT.store(SEAT_FAT, Ordering::Release);
        if out.pin == seatm::Pin::None {
            serial_println!("[users] seat store={} on another disk, read-only (this system's own disk holds no accounts) ::", rung.map_or("-", |i| RUNG_NAMES[i]));
        } else {
            serial_println!("[users] seat store=fat:/USERS.DAT (no UnaFS root: the FAT is /) ::");
        }
    }
    drop(t);
    if let Some(i) = rung.filter(|_| !native) {
        store_place_said(i, matches!(out.pin, seatm::Pin::Fat { .. }) && SEAT_RW.lock()[i]);
    }
    let newer = SEAT_RUNGS.lock().iter().enumerate().fold(0u16, |b, (i, a)| b | (newer_volume(i, *a) as u16) << i);
    unread_said(out.unread, newer);
    if let seatm::Pin::Fat { rung: pr, vol } = out.pin {
        store_src_note(rung_source(pr as usize), vol); // PATHAUTH3 R1c (SR10269): the store's volume, from the pin itself
    }
    store_settle_owed();
    if let Some(h) = half {
        half_gone(&h, out.pin);
    }
}

/// F11 (SR10462): a power loss cut the create-user form between the account and its password. The account was never one: it was
/// not counted when the seat asked for accounts, and here it leaves the disk, with the empty home it was given.
fn half_gone(h: &UserRec, pin: seatm::Pin) {
    let name = wire_name(h.name());
    if pin == seatm::Pin::None {
        serial_println!("[users] half-made account user={} uid={} left out (the disk is only read)", name, h.uid);
        return;
    }
    let mut t = TABLE.lock();
    let r = flush(&mut t);
    drop(t);
    let home = r.is_ok() && half_home_gone(h);
    serial_println!("[users] half-made account user={} uid={} removed={} home_removed={}", name, h.uid, r.is_ok(), home);
}

/// Its home, only when it is this uid's and empty.
fn half_home_gone(h: &UserRec) -> bool {
    let Ok(leaf) = core::str::from_utf8(h.name()) else { return false };
    #[cfg(feature = "unafs")]
    if home_is_native() {
        let (mt, home) = (crate::fs::bootdisk::live_table(), alloc::format!("{}/{}", HOME_ROOT, leaf));
        let own = matches!(home_owner_of(&mt, &home), Ok(Some(o)) if o == alloc::format!("user:{}#{}", leaf, h.uid));
        return own && matches!(mt.read_dir(&home), Ok(l) if l.is_empty()) && mt.remove_dir(&home, crate::fs::vfs::KERNEL_PRINCIPAL).is_ok();
    }
    let Ok(fs) = store_mount_write() else { return false };
    let Ok(Some(dir)) = fat_dir_fc(&fs, 0, "HOME", false) else { return false };
    if !matches!(homeuid_read(&fs, leaf), Ok(Some(r)) if r.uid == h.uid) || fs.remove_dir(dir, leaf).is_err() {
        return false;
    }
    homeuid_unbind(&fs, leaf);
    true
}

/// CARDACCOUNTS (SR10438): the accounts came from rung `i`. Said when that is not the system's own disk, or when the disk
/// cannot be written: every save then refuses by itself (`store_mount_write`), and nothing makes a second store.
fn store_place_said(i: usize, writable: bool) {
    let away = SEAT_ROOT_RUNG.lock().map_or(crate::fs::sysleaf::active(), |r| r != i);
    if !away && writable {
        return;
    }
    let line = alloc::format!("This computer's accounts are on {}.", disk_words(i));
    serial_println!("[users] accounts rung={} other_disk={} writable={} ({})", i, away as u8, writable as u8, line);
    if writable {
        screen_notice(b"Accounts", line.as_bytes());
    } else {
        screen_notice(b"Accounts are read-only", alloc::format!("{}\nChanges to accounts are not saved.", line).as_bytes());
    }
}

/// A rung's disk as a person knows it: its label, else the name the disk itself gives, else what it is.
fn disk_words(i: usize) -> alloc::string::String {
    use alloc::string::String;
    let src = rung_source(i).or_else(|| rung_volume(i));
    let label = src.filter(|_| i < RUNG_VOLS).and_then(|s| crate::fs::fat::mount_source(s).ok()).map(|f| f.label()).unwrap_or_default();
    if !label.is_empty() {
        return label;
    }
    if matches!(src, Some(s) if Some(s) == own_card()) {
        return String::from("the memory card");
    }
    let given = src.and_then(crate::fs::fat::source_product).unwrap_or_default();
    let given = given.trim();
    if given.is_empty() { String::from(if i == 0 { "another disk" } else { "the internal disk" }) } else { String::from(given) }
}

/// F34 (SR10475): a UnaFS volume of a version this build cannot open. It may hold accounts, so it is named.
fn newer_volume(i: usize, a: wholefile_core::presence::Answer) -> bool {
    i >= RUNG_VOLS && a == wholefile_core::presence::Answer::Foreign
}

/// F25 (SR10460): the disks (bit = rung) that never read: the setup goes on without them, and the person is told, once a disk.
/// `newer`: those of them that a newer UnaOS made.
fn unread_said(bits: u16, newer: u16) {
    static TOLD: Mutex<alloc::vec::Vec<crate::drivers::block::BlockHandle>> = Mutex::new(alloc::vec::Vec::new());
    for i in (0..seatm::RUNGS).filter(|i| bits & (1 << i) != 0) {
        let Some(h) = rung_source(i).or_else(|| rung_volume(i)).map(crate::fs::fat::handle_of) else { continue };
        {
            let mut t = TOLD.lock();
            if t.contains(&h) {
                continue;
            }
            t.push(h);
        }
        let line = if newer & (1 << i) != 0 {
            alloc::format!("This disk was made by a newer UnaOS and cannot be read here: {}.", disk_words(i))
        } else {
            alloc::format!("A disk in this computer cannot be read: {}. Accounts on it are not used.", disk_words(i))
        };
        serial_println!("[users] accounts rung={} unread ({})", RUNG_NAMES[i], line);
        screen_notice(b"Accounts", line.as_bytes());
    }
}

/// CARDACCOUNTS (SR10438): asked afresh before the first account of an empty store is made, for a disk that came after the
/// boot's screen. `Err(Elsewhere)`: another disk holds accounts. `Err(OtherBusy)`: one is busy, which says nothing yet. A disk
/// that only errs is asked [`CREATE_TRIES`] times and then named and passed over, as at the boot.
fn accounts_elsewhere() -> Result<(), UsersError> {
    use core::sync::atomic::Ordering::Acquire;
    use wholefile_core::presence::{is_absent, Answer};
    let own = (STORE_PIN.load(Acquire) as usize).checked_sub(1);
    let (mut busy, mut unread, mut newer) = (false, 0u16, 0u16);
    for i in (0..seatm::RUNGS).filter(|i| Some(*i) != own) {
        for turn in 1..=CREATE_TRIES {
            if turn > 1 && !crate::arch::irqs_masked() && crate::arch::sched::current_id().is_some() {
                crate::arch::sched::sleep_ticks(CREATE_WAIT_TICKS); // F34 (SR10475): a disk that is starting gets a moment
            }
            let (r, _) = rung_probe(i);
            let bad = match (r.mount, r.file) {
                (Answer::Read, seatm::File::Absent | seatm::File::Users(0)) => break,
                (Answer::Foreign, _) => {
                    newer |= (newer_volume(i, r.mount) as u16) << i;
                    break;
                }
                (Answer::Read, seatm::File::Users(_)) => {
                    serial_println!("[users] create REFUSED: rung {} holds accounts (no account is made beside another store)", RUNG_NAMES[i]);
                    screen_notice(b"Accounts", alloc::format!("This computer's accounts are on {}.", disk_words(i)).as_bytes());
                    return Err(UsersError::Elsewhere);
                }
                (Answer::Busy, _) | (Answer::Read, seatm::File::Bad(Answer::Busy)) => false,
                (a, _) if is_absent(a) => break,
                _ => true,
            };
            if turn == CREATE_TRIES {
                busy |= !bad;
                unread |= (bad as u16) << i;
            }
        }
    }
    unread_said(unread | newer, newer);
    if busy { Err(UsersError::OtherBusy) } else { Ok(()) }
}
const CREATE_TRIES: usize = 3;
/// Between two tries of one disk; the longest the form waits for one is twice this.
const CREATE_WAIT_TICKS: u64 = 25;

/// SEATDISKS (SR10460): the removable disks that are here, are not the root, and so were not asked.
fn not_asked() -> alloc::vec::Vec<&'static str> {
    (0..RUNG_VOLS).filter(|i| rung_source(*i).is_some_and(|s| !rung_asked(*i, s))).map(|i| RUNG_NAMES[i]).collect()
}

/// `:: CARDACCOUNTS: held=<disks whose store has accounts> native=<n> used=<n> from=<disk> not_asked=<removable disks that are
/// not the root> unread=<bits> screen=<s> -> PASS|FAIL|SKIP ::` when the boot's
/// screen is published: accounts that were read are used, never passed over for an empty store.
#[cfg(feature = "witness")]
fn cardaccounts_said(imgs: &SeatImgs, used: Option<&[u8]>, out: &seatm::Out) {
    let users = |b: Option<&[u8]>| b.and_then(|b| parse_image(b).ok()).map_or(0, |p| p.count as usize);
    let held: alloc::vec::Vec<&str> = (0..seatm::RUNGS).filter(|i| users(imgs[*i].as_deref()) > 0).map(|i| RUNG_NAMES[i]).collect();
    let (native, used) = (users(imgs[seatm::RUNGS].as_deref()), users(used));
    let passed = not_asked();
    let from = match out.adopt {
        seatm::Adopt::Rung(i) => RUNG_NAMES[i as usize],
        seatm::Adopt::Native => "native",
        seatm::Adopt::None => "none",
    };
    let ok = used > 0 && out.screen == seatm::Screen::Login && !passed.contains(&from);
    serial_println!(
        ":: CARDACCOUNTS: held={:?} native={} used={} from={} not_asked={:?} unread={:#x} screen={:?} -> {} ::",
        held, native, used, from, passed, out.unread, out.screen,
        if held.is_empty() && native == 0 { "SKIP" } else if ok { "PASS" } else { "FAIL" }
    );
}

/// Pin the store to the rung the machine chose (STOREMOVE: every later mount asks this rung and this volume).
fn store_pin_at(rung: usize, vol: u64) {
    use core::sync::atomic::Ordering::{Acquire, Release};
    if STORE_PIN.load(Acquire) != 0 {
        return;
    }
    STORE_PIN_FP.store(vol, Release);
    STORE_PIN.store(rung as u8 + 1, Release);
    serial_println!("[users] store pinned via={} vol={:#x} (STOREMOVE B530: chosen by the seat machine from the volume that read the image; every later save asks this rung and this volume)", RUNG_NAMES[rung], vol);
}

/// The pass after the post-read writes: the published screen from the store as it stands now (`Seat::after_writes`).
fn seat_stage_now() -> BootStage {
    let users = user_count() as u32;
    let s = SEAT_M.lock().after_writes(users);
    serial_println!("[seat] after-writes users={} screen={:?}", users, s); if let seatm::Screen::Unreadable(_) = s { seat_act(&seatm::Out { screen: s, adopt: seatm::Adopt::None, migrate: false, pin: seatm::Pin::None, unread: 0, asks: seatm::Asks { key: false, store: false } }); } // READSIDE4 D5: a read-only seat that holds no user opens the accounts screen through `seat_act`'s own arm (cause, wire line, stage `store-unreadable`)
    match s {
        seatm::Screen::Login | seatm::Screen::Desktop => BootStage::Desktop,
        seatm::Screen::Unreadable(_) => BootStage::Unreadable,
        _ => BootStage::Installer,
    }
}

/// F30 (SR10474): this boot has no accounts at all: no disk it asks holds any and none can take them. The desktop is nobody's.
static NOBODY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// NOBODYMAY (SR10480): ALL that a machine with no accounts read lets nobody do beyond reading: install, by each of its three
/// doors, the boot FAT writes of an install, and eject, which protects the disk. A new action is refused until it is written here.
const NOBODY_MAY: [&str; 5] = ["install", "install-window", "install-ssd-write", "boot-fat-write", "eject"];

/// Are accounts read on this boot, be they none yet (the first-user form)?
pub fn table_loaded() -> bool {
    TABLE.lock().loaded
}

/// THE one place that refuses (SR10480): nobody is signed in, no accounts are read (none on this machine, not decided yet, or
/// a store that cannot be read; the Pi's desktop never asks), and `action` is not in [`NOBODY_MAY`]. Said on the wire. A test
/// image's fixture, on its own marked task, is the kernel and passes.
pub fn nobody_refuses(action: &str) -> bool {
    if session_uid().is_some() || table_loaded() || crate::fs::pathauth::fixture_now() || (NOBODY_MAY.contains(&action) && !accounts_unread(action)) {
        return false;
    }
    if accounts_unread(action) {
        serial_println!("[auth] refused for={} principal=anon reason=accounts-unread: {} (SR10491)", action, UNREAD);
        return true;
    }
    serial_println!("[auth] refused for={} principal=anon reason=no-accounts (SR10480: nobody may install, read or eject a plugged disk, and look)", action);
    true
}

/// What the install doors say while the accounts of this machine are not read.
pub const UNREAD: &str = "This computer's accounts cannot be read. An administrator can install UnaOS.";

/// UNREADINSTALL (SR10491): the accounts are there, or may be, and are not read: nobody installs. The seat has asked and has
/// no answer (1) or a refusal (2); a boot FAT write waits only for the second, as the kernel makes some before the first.
fn accounts_unread(action: &str) -> bool {
    use core::sync::atomic::Ordering::Acquire;
    let s = ACCT_STATE.load(Acquire);
    !NOBODY.load(Acquire) && ((action.starts_with("install") && matches!(s, 1 | 2)) || (action == "boot-fat-write" && s == 2))
}

/// The refusal of an install door, for the person at it.
pub fn install_words(why: &'static str) -> &'static str {
    if why == UNREAD { why } else { "an administrator can install UnaOS" }
}

/// The accounts screen is up because the store cannot be read (the witness's question).
#[cfg(feature = "witness")]
pub fn unread_now() -> bool {
    ACCT_STATE.load(core::sync::atomic::Ordering::Acquire) == 2 && !NOBODY.load(core::sync::atomic::Ordering::Acquire)
}

/// Is this the desktop of a machine with no accounts and nobody signed in? It acts as `anon`, reads a disk that was plugged in
/// (`volbind::nobody_reads`), and reaches no home and no accounts file.
pub fn nobody_desktop() -> bool {
    NOBODY.load(core::sync::atomic::Ordering::Acquire) && session_uid().is_none()
}

/// R77 with no store anywhere: the Desktop, and the test lane's verdict line.
fn seat_desktop() {
    use core::sync::atomic::Ordering;
    NOBODY.store(true, Ordering::Release);
    crate::fs::sysdisk::decided();
    serial_println!("[login] nobody's desktop: files as anon, plugged disks read-only, no homes, no accounts files; removable disks not asked for accounts: {:?}", not_asked());
    SERVICED.store(true, Ordering::Relaxed);
    let rungs = *SEAT_RUNGS.lock();
    crate::fs::bootstep::close("users-load", "store=none");
    stage_no_store();
    #[cfg(feature = "loginst")]
    crate::tests::source_done(crate::tests::SRC_LOGIN);
    serial_println!("[users] no accounts store on any disk (rungs={:?}) — store unavailable this boot (R77: the desktop)", rungs);
    #[cfg(feature = "loginst")]
    if rungs.iter().all(|a| wholefile_core::presence::is_absent(*a)) {
        serial_println!(":: LOGIN: users+session -> SKIPPED — no FAT volume in this harness (last={:?}; UNAOS_FATIMG=sf attaches one) ::", rungs);
    } else {
        serial_println!(":: LOGIN: users+session -> FAIL — el0-fat volume did not mount (last={:?}) ::", rungs);
    }
}

/// READSIDE3 (SR10256): the boot's screen is published as Login or FirstUser (the machine's Out): the arm that followed a
/// successful read before — the store is adopted and seated (`seat_adopt`), so writes are allowed from here.
fn seat_published() {
    use core::sync::atomic::Ordering;
    crate::fs::sysdisk::decided();
    acct_on_known(); crate::fs::bootstep::close("users-load", &alloc::format!("store={} via={} users={}", seat_word(), store_via(), count())); // BUSYACCOUNTS (SR10241): known — a store that was unreadable recovers here (screen down, stage from the real store)
    #[cfg(all(feature = "loginst", feature = "tests-at-boot"))]
    LOGINST_LIVE.store(true, Ordering::Release); // LOGINORDER (B206): the chain is live from here to the end of this arm — the desktop press battery waits for it
    SERVICED.store(true, Ordering::Relaxed); // READSIDE7: `tests acctring` beside it. READSIDE5 (item 5): LOGINWINDOW judges the store the seat published, not the empty table of the first screen open
    root_credential_ignition(); boot80_root_and_seed(); // BOOT80 (B350): root-mount + assoc-seed, each a named step. FILETYPE (B307): the type database is written on the first boot of an attribute-bearing root (idempotent; FAT says source=builtin). LOGIN14 (R65): root's row, and the set-password screen if its password is not chosen yet
    #[cfg(all(feature = "loginst", feature = "tests-at-boot", target_arch = "x86_64"))]
    crate::tests::off_pump("login", || { let _turn = crate::tests::disk_turn("login"); seat_stage() }); // SR10540: it signs people in and out: one battery at a time, never on the pump
    #[cfg(not(all(feature = "loginst", feature = "tests-at-boot", target_arch = "x86_64")))]
    seat_stage();
}

/// [`seat_published`]'s second half: the login fixtures of a test image, then the boot's screen.
fn seat_stage() {
    use core::sync::atomic::Ordering;
    #[cfg(all(feature = "tests-at-boot", feature = "login", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] { crate::video::crystal::loginwindow::register(); crate::video::crystal::login::acct_ring_register(); }
    #[cfg(feature = "loginst")]
    loginst_chain(); // Here, in the boot's own root session, with the panel real. Each leg leaves its row closed, the screen down and no session. The Log Out route under test is the crystal menu's row and the press route the arch's live router (LOGINFLOW M1): a fixture that called `press_swallow` itself would stay green on a tree whose router gate had been deleted.
#[cfg(all(feature = "loginst", feature = "tests-at-boot"))] LOGINST_LIVE.store(true, Ordering::Release); // LOGINFLOW2 — boot 2's screen is up from the resolution to the fixtures below; the press battery waits (the chain's tail drops it)
#[cfg(all(feature = "unafs", not(feature = "loginst")))] crate::tests::register("users", homepriv_fixture); #[cfg(all(target_arch = "x86_64", feature = "login", not(feature = "loginst")))] { if !resolve_wait_over() { return; } } resolve_tail(); // SMALLFIX10 (B539 item 1): `tests users` registered on the image line (login+unafs, no loginst) BEFORE the resolve wait's early return, which skips the load arm's tail on every boot that waits for the console (f31: waited_ms=2144). // RESOLVEHANG2 (B531): stage-resolve WAITS for the FTDI console or RESOLVE_WAIT_MS — across PASSES (this pass is the one that brings the FTDI up: `service_ftdi` runs ahead of this call in the same loop, main.rs BOOTPACE CONSOLE-FIRST), so a hang in the step is on the live wire. SPLASHSTALL (B510): "Starting" is the step's own words now, and the stretch from the stage to the first painted screen is its own step (`splash::hold_release` ends it). BOOT80 (B350). FIRSTBOOT (R77): the stage, from the loaded store AFTER the loginst chain (a Desktop-stage store there); the desktop tenants wait on it
    #[cfg(all(feature = "loginst", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] crate::tests::register("boot2-login", boot2_login_entry); // LOGINFLOW2 M1/M2 — boot 2's login through the screen (BEFORE the chain's second pass: it needs the screen up), then LOGOUTUI M4
    #[cfg(feature = "loginst")] { crate::tests::register("login-chain", loginst_chain); #[cfg(feature = "unafs")] crate::tests::register("users", homepriv_fixture); crate::tests::source_done(crate::tests::SRC_LOGIN); } // R77 M3 — the loginst fixture chain is a registered test (`tests login-chain`); `tests-at-boot` runs it here, as before. Body: `loginst_chain`, this file's tail. HOMEPRIV (B528): `tests users` (unafs), body at this file's tail.
    #[cfg(not(feature = "loginst"))] crate::tests::source_done(crate::tests::SRC_LOGIN); // no loginst on the flight image: the login source has nothing to register and must not be waited on (boot 17 compile fix)
}

/// READSIDE3 (SR10256): what the accounts screen says for the cause the machine published (`wholefile_core::seat::
/// screen_text`, one table): title, cause, action, and whether UnaOS keeps trying by itself.
pub fn unreadable_text() -> Option<wholefile_core::seat::Text> {
    (*ACCT_CAUSE.lock()).map(wholefile_core::seat::screen_text)
}

// ── READSIDE4 (LEDGER SR10256) — TAIL-APPENDED: the write gate, the native seat of the pass, Retry ─────────────────────
// `store_mount_write` is THE mount every FAT write takes (`flush`, `ensure_home`'s FAT branch): the pinned rung only, its
// volume checked through the core's `save_target` (`Pin::Fat`), no ladder; nothing pinned refuses by name. The read-only
// probes (`boot80_store_probe`, the home witness, the `users_reason` lines) keep `store_mount` and its ladder.
// `native_save_ok` is the native seat's half of the same gate (`Pin::Native`: a read-only native volume writes nothing).
// The path-syscall authorization (exec-pathauth) is untouched here; a native leaf's safety still depends on it.

// READSIDE5 (round 5, item 8): SEAT_NATIVE (READSIDE4 D6's copy of the probe's native seat) is gone: `seat_adopt` reads
// the seat from `Out::pin`, the machine's own decision (one encoding, no drift between the probe and the publish).

/// Mount the store's volume for a WRITE: the pinned rung, and only while its volume is the pinned one.
fn store_mount_write() -> Result<FatFs, FatError> {
    use core::sync::atomic::Ordering::Acquire;
    let code = STORE_PIN.load(Acquire);
    let want = STORE_PIN_FP.load(Acquire);
    if code == 0 {
        serial_println!("[users] save refused: no store pinned (nothing written)");
        return Err(FatError::NoDisk);
    }
    let rung = code - 1;
    let fs = match rung_source(rung as usize) {
        Some(src) => crate::fs::fat::mount_source(src)?,
        None => {
            serial_println!("[users] save refused: the pinned rung {} holds no disk now (nothing written)", rung);
            return Err(FatError::NoDisk);
        }
    };
    let mut now = [None; seatm::RUNGS];
    now[rung as usize] = Some(store_fp(&fs));
    match seatm::save_target(seatm::Pin::Fat { rung, vol: want }, false, now) {
        seatm::SaveTo::Fat(..) => Ok(fs),
        _ => {
            serial_println!("[users] save refused: rung {} holds volume {:#x}, the store is {:#x} (STOREMOVE B530; nothing written)", rung, store_fp(&fs), want);
            Err(FatError::NoDisk)
        }
    }
}

/// The native seat's write gate: `save_target(Pin::Native, writable)`; a read-only native volume writes nothing.
fn native_save_ok() -> bool {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    let writable = !crate::fs::unafs::root_read_only();
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    let writable = true;
    if seatm::save_target(seatm::Pin::Native, writable, [None; seatm::RUNGS]) == seatm::SaveTo::Native {
        return true;
    }
    serial_println!("[users] save refused: the native seat is read-only (nothing written)");
    false
}

/// A control pressed on the accounts screen (`login::acct_fire`). What it asks is the seat machine's (`Seat::press`):
/// Retry makes the paced asks due now (the next `service` pass asks them; a published machine is not stepped); Restart
/// takes the kernel's ordinary reboot road (`power::reboot`, the desktop Restart's road); Shut Down the ordinary
/// power-off (`power::shutdown`). Peter's ruling 2026-12-14: "keep retry and shut down, add restart."
pub fn seat_press(c: seatm::Control, via: &str) {
    use core::sync::atomic::Ordering;
    let mut m = SEAT_M.lock(); let act = if c == seatm::Control::Retry && SERVICED.load(Ordering::Relaxed) { seatm::Act::Unchanged } else { m.press(c) }; if let seatm::Act::Ask(a) = act { *SEAT_ASKS.lock() = a; } drop(m); // READSIDE5 (item 11): SEAT_M then SEAT_ASKS, as `seat_service`
    match act {
        seatm::Act::Ask(a) => {
            // READSIDE5 (item 11): SEAT_ASKS = a was written above, under SEAT_M
            #[cfg(feature = "witness")]
            serial_println!("[seat] retry");
            serial_println!("[login] accounts screen retry via={} -> asked again (key={} store={})", via, a.key as u8, a.store as u8);
        }
        seatm::Act::Unchanged => serial_println!("[login] accounts screen retry via={} -> unchanged (published)", via),
        seatm::Act::Restart => {
            serial_println!("[login] accounts screen restart via={} (the ordinary reboot road: power::reboot)", via);
            crate::power::reboot();
        }
        seatm::Act::ShutDown => {
            serial_println!("[login] accounts screen shutdown via={} (the ordinary clean power-off: power::shutdown)", via);
            crate::power::shutdown();
        }
    }
}

// ── READSIDE6 (LEDGER SR10256 round 6) — TAIL-APPENDED: leaving the accounts screen ───────────────────────────────────
/// The accounts screen is waiting on a re-ask (it left Unreadable for a Splash): the screen's action line says
/// "Asking again…" instead of the cause's action, and the screen stays up (decision 2: every wait says what it waits for).
static ACCT_ASKING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Whether the accounts screen is asking again (`video/login.rs` paints "Asking again…").
pub fn accounts_asking() -> bool {
    ACCT_ASKING.load(core::sync::atomic::Ordering::Acquire)
}

/// The machine's screen left Unreadable. To a Splash (after a Retry, or a busy answer within the budget) the screen stays
/// up and asks again; to anything else it closes, and the close line names what the seat published.
fn seat_leave_unreadable(next: seatm::Screen) {
    use core::sync::atomic::Ordering;
    use seatm::Screen;
    let why = match next {
        Screen::Splash(_) => {
            ACCT_ASKING.store(true, Ordering::Release);
            #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
            crate::video::crystal::login::asking_again();
            return;
        }
        Screen::Login => "the store read: the login screen",
        Screen::FirstUser => "the store read: the first-user form",
        Screen::Desktop => "the seat decided: no accounts store on any disk, the desktop",
        Screen::Unlock(_) => "the system disk is keyed: the unlock form",
        Screen::Unreadable(_) => return,
    };
    ACCT_ASKING.store(false, Ordering::Release);
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    crate::video::crystal::login::close_unreadable(why);
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    let _ = why;
    ACCT_UNREAD_PENDING.store(false, Ordering::Release);
}

/// NOLOCK (LEDGER SR11149), the lane's fault, in a guest only: for a first user named `nolock` the disk is busy whenever the lock is written, twice.
#[cfg(all(target_arch = "x86_64", feature = "witness", feature = "unafs"))]
struct SlotBusy;

#[cfg(all(target_arch = "x86_64", feature = "witness", feature = "unafs"))]
impl SlotBusy {
    fn for_name(name: &[u8]) -> Option<SlotBusy> {
        static ROUND: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
        if name != b"nolock" || core::arch::x86_64::__cpuid(1).ecx & (1 << 31) == 0 || ROUND.fetch_add(1, core::sync::atomic::Ordering::Relaxed) >= 2 {
            return None;
        }
        crate::fs::unafs::usbturn_wit::slot_busy(true);
        Some(SlotBusy)
    }
}

#[cfg(all(target_arch = "x86_64", feature = "witness", feature = "unafs"))]
impl Drop for SlotBusy {
    fn drop(&mut self) {
        crate::fs::unafs::usbturn_wit::slot_busy(false);
    }
}
