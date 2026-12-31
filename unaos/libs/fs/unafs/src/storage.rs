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

use alloc::string::String;
use alloc::vec::Vec;
use thiserror::Error;

#[cfg(feature = "std")]
use std::fs::{File, OpenOptions};
#[cfg(feature = "std")]
use std::io::{Read, Seek, SeekFrom, Write};
#[cfg(feature = "std")]
use std::path::Path;

/// The fundamental atomic unit of the file system.
/// All reads and writes must be aligned to this size.
pub const BLOCK_SIZE: u64 = 4096;

/// Error types related to block storage operations.
#[derive(Error, Debug)]
pub enum Error {
    /// Buffer size does not match BLOCK_SIZE.
    #[error("Buffer size {0} does not match block size {1}")]
    BadBlockSize(usize, u64),
    /// Generic IO error.
    #[error("IO Error: {0}")]
    Io(String),
    /// Attempted to access a block outside the device boundaries.
    #[error("Block out of bounds: {0}")]
    OutOfBounds(u64),
    /// A disk-derived length demanded an allocation the host refused
    /// (corrupt or hostile volume geometry). Graceful `Err`, never an abort.
    #[error("Allocation of {0} bytes refused (corrupt or hostile geometry)")]
    AllocRefused(u64),
    /// XTS (B689): the volume is ciphered (§R2b) and this device cannot carry the volume cipher — refused,
    /// never read as ciphertext.
    #[error("This block device cannot carry the volume cipher (XTS)")]
    NoCipher,
}

/// XTS (rmbp-ledger B689, VOLKEY M2): the cipher of a `cipher = 1` volume (unafs-records.md §R2b), applied in
/// the [`BlockDevice`] seam — decrypt on read, encrypt on write — so everything above the device (the CoW
/// commit, the maps, the trees, the root flip) reads and writes plaintext and never knows.
///
/// * Keys: HKDF-SHA256 (RFC 5869; salt empty — the data key is already 32 uniformly random bytes; info
///   [`XTS_INFO`]) expands the 32-byte volume data key into 64 bytes = Key1 ‖ Key2 of XTS-AES-256 (IEEE 1619,
///   `crypto_core::xts`). Equal halves (probability 2^-256) are refused, as SP 800-38E's guidance asks.
/// * Data unit = one 4096 B block; tweak = the block number (`u64`, little-endian, zero-extended to 128 bits —
///   IEEE 1619's data-unit sequence number). The block number is the volume's (a partition adapter's block 0 is
///   the volume's block 0), so a volume image enciphers the same wherever it sits.
/// * Block 0 is NEVER enciphered: it carries the superblock and the key slot, which a mount must read before it
///   has a key. Every other block is, free blocks included (the copy that makes the volume writes them all).
/// * A 512 B sector inside a block (the root flip's single-sector write) is enciphered alone at its offset
///   (`Xts::encrypt_unit_at`), byte-identical to the same sector of the whole block.
///
/// CONSTANT-TIME: `crypto_core::xts` is. The expanded key schedules live as long as the mount and are wiped
/// when the device (and so this) is dropped.
///
/// A clone shares the key schedule (DISKCIPHER): a read or a commit that goes past the mount's own device takes one.
pub struct VolumeCipher {
    xts: alloc::sync::Arc<crypto_core::xts::Xts>,
    /// Ciphertext staging for writes (the caller's buffer is borrowed immutably), made by the first. Holds no secret.
    scratch: Vec<u8>,
}

impl Clone for VolumeCipher {
    fn clone(&self) -> Self {
        Self { xts: self.xts.clone(), scratch: Vec::new() }
    }
}

/// XTS (B689): the HKDF `info` the volume's XTS keys are expanded under.
pub const XTS_INFO: &[u8] = b"UnaFS volume XTS-AES-256 v1";

impl VolumeCipher {
    /// Expand `key` (the slot's unwrapped data key) into the volume cipher.
    pub fn new(key: &crate::keyslot::VolumeKey) -> Result<Self, Error> {
        use crypto_core::ct::Zeroize;
        #[cfg(feature = "std")]
        crypto_core::aes_hw::enable(|f| f()); // a program may use the vector registers when it likes
        let mut okm = [0u8; 64];
        // 64 bytes of HKDF-SHA256 output is inside RFC 5869's 255 × 32 bound: this cannot fail.
        let _ = crypto_core::hkdf::hkdf::<crypto_core::sha2::Sha256>(&[], key.bytes(), XTS_INFO, &mut okm);
        let distinct = !crypto_core::ct::ct_eq(&okm[..32], &okm[32..]);
        let xts = crypto_core::xts::Xts::new(&okm);
        okm.zeroize();
        match xts {
            Ok(xts) if distinct => Ok(Self { xts: alloc::sync::Arc::new(xts), scratch: Vec::new() }),
            _ => Err(Error::NoCipher),
        }
    }

    /// Decrypt, in place, `buf` as read from the medium at byte `offset` of block `id` (`offset` and
    /// `buf.len()` multiples of 16 inside the block: a whole block or a sector). Block 0 is untouched.
    pub fn open(&self, id: u64, offset: usize, buf: &mut [u8]) -> Result<(), Error> {
        if id == 0 {
            return Ok(());
        }
        Self::fit(offset, buf.len())?;
        self.xts.decrypt_unit_at(id, offset, buf).map_err(|_| Error::BadBlockSize(buf.len(), BLOCK_SIZE))
    }

    /// The bytes to put on the medium for plaintext `buf` at byte `offset` of block `id`: `buf` itself for
    /// block 0, else its ciphertext (staged in this cipher's scratch).
    pub fn seal<'a>(&'a mut self, id: u64, offset: usize, buf: &'a [u8]) -> Result<&'a [u8], Error> {
        if id == 0 {
            return Ok(buf);
        }
        Self::fit(offset, buf.len())?;
        self.scratch.resize(BLOCK_SIZE as usize, 0);
        let out = &mut self.scratch[..buf.len()];
        out.copy_from_slice(buf);
        self.xts.encrypt_unit_at(id, offset, out).map_err(|_| Error::BadBlockSize(buf.len(), BLOCK_SIZE))?;
        Ok(&self.scratch[..buf.len()])
    }

    /// Do the processor's AES instructions do the work?
    pub fn hardware(&self) -> bool {
        self.xts.hardware()
    }

    fn fit(offset: usize, len: usize) -> Result<(), Error> {
        if len == 0 || offset % 16 != 0 || len % 16 != 0 || offset + len > BLOCK_SIZE as usize {
            return Err(Error::BadBlockSize(len, BLOCK_SIZE));
        }
        Ok(())
    }
}

/// A trait representing a block storage device.
///
/// This trait abstracts over physical disks, memory buffers, or network stores.
/// Implementations must enforce `BLOCK_SIZE` alignment.
///
/// THE DEVICE CONTRACT (UNAFSCONTRACT3, LEDGER SR10250; it replaces SR10246's W, F, E, R — no answer needs E, and E
/// forbade a harmless case). Every answer UnaFS gives about the medium (a commit's `Ok`, `Replaced::Landed` / `NotLanded`,
/// `Doubt::resolve`, the read view) is true only for a device that keeps these three clauses (and, after a power cut, S
/// below); the crate cannot check them:
/// * W — a write that returned Ok is what later reads of that block return until it is written again; it is durable
///   (survives a power cut) only after a flush that returned Ok (F).
/// * F — `flush` returns Ok only when every write issued before it is settled on the medium: each write that returned Ok
///   is on the medium, and each write that returned an error is on the medium in some form (whole, torn, other bytes) or
///   will never reach it. After an Ok flush nothing issued before it changes the medium. (A controller that timed a
///   write out and did not stop it, followed by a flush that answers Ok, breaks F.)
/// * R — a read returns the bytes on the medium, or the bytes of a write that returned Ok and is not yet flushed; an
///   error is an error, never other bytes (a read-ahead window filled before another device wrote the medium breaks it).
///
/// A write that RETURNS AN ERROR may leave anything over the bytes it covers (F: "in some form"): UNAFSCONTRACT4 (LEDGER
/// SR10258) makes no assumption about it. After a failed write of block 0 or of the root block the crate reads the block
/// back, puts the old bytes back if it holds neither the old nor the new bytes, and when it cannot show either it answers
/// `FileSystemError::VolumeAtRisk` (never Landed, never a plain NotLanded); a failed write of any other block leaves a
/// block no committed root reaches.
///
/// S — what the crate cannot detect, because no call returns an error: a POWER CUT during a write that leaves other bytes
/// in a sector. Crash consistency (a remount finds the old tree or the new) assumes each 512 B sector a write covers lands
/// whole (the old bytes or the new) or not at all. The sites that depend on it: the root block (on a device whose slot
/// write is the default [`write_sector_in_block`](BlockDevice::write_sector_in_block), a read-modify-write of the whole
/// block, a torn block can destroy BOTH slots; a driver must give a true single-sector write, as the kernel's sector
/// adapter does, and a sector that lands whole or not at all) and block 0 (the superblock: one copy, no backup in the
/// format; rewritten only by the v6 -> v7 migration, grow and the key slots). Every other block a commit writes is
/// unreachable until its root lands.
pub trait BlockDevice {
    /// Read a block from the device.
    ///
    /// # Arguments
    /// * `id` - The block ID to read.
    /// * `buf` - The buffer to read into. Must be exactly `BLOCK_SIZE` bytes.
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), Error>;

    /// Write a block to the device.
    ///
    /// # Arguments
    /// * `id` - The block ID to write to.
    /// * `buf` - The buffer to write. Must be exactly `BLOCK_SIZE` bytes.
    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), Error>;

    /// Return the total number of blocks in the device.
    fn block_count(&self) -> u64;

    /// Flush any buffered data to the underlying storage.
    fn flush(&mut self) -> Result<(), Error>;

    /// UNWINDPOISON (SR10338): the flush AFTER a root record landed. The commit is already the volume's state, so this
    /// never answers "busy, nothing happened": a device that can be busy waits here within a bound of its own, and an
    /// error means only that the bytes may still sit in the disk's cache.
    fn flush_landed(&mut self) -> Result<(), Error> {
        self.flush()
    }

    /// Write ONE 512 B sector inside block `id` (`sector` in `0..8`), leaving
    /// the block's other sectors untouched. This is the K8a root-flip
    /// primitive: the commit's atomic point must be a single-sector device
    /// write, not an 8-sector block rewrite. The default is a read-modify-
    /// write of the whole block (correct for host/test backends, which have
    /// no sector-tear model); the kernel's sector adapter overrides it with a
    /// true single-sector write to the medium.
    fn write_sector_in_block(
        &mut self,
        id: u64,
        sector: usize,
        buf: &[u8],
    ) -> Result<(), Error> {
        const SECTOR: usize = 512;
        if buf.len() != SECTOR {
            return Err(Error::BadBlockSize(buf.len(), SECTOR as u64));
        }
        if sector >= (BLOCK_SIZE as usize) / SECTOR {
            return Err(Error::OutOfBounds(id));
        }
        let mut block = alloc::vec![0u8; BLOCK_SIZE as usize];
        self.read_block(id, &mut block)?;
        block[sector * SECTOR..(sector + 1) * SECTOR].copy_from_slice(buf);
        self.write_block(id, &block)
    }

    /// XTS (B689): carry `cipher` from now on — every block but block 0 decrypted on read and encrypted on
    /// write ([`VolumeCipher`]); `None` removes it. `UnaFS::mount_with` installs it for a `cipher = 1` volume
    /// before it reads anything past block 0. The default REFUSES a cipher ([`Error::NoCipher`]): a device
    /// that cannot carry one never mounts a ciphered volume. `MemDevice`, `FileDevice` and `BlockAdapter`
    /// carry it.
    fn set_cipher(&mut self, cipher: Option<VolumeCipher>) -> Result<(), Error> {
        match cipher {
            None => Ok(()),
            Some(_) => Err(Error::NoCipher),
        }
    }
}

/// The file under a [`FileDevice`] (the pre-SR10250 `FileDevice`, unchanged, now private behind the latch).
#[cfg(feature = "std")]
struct FileBacking {
    file: File,
    /// XTS (B689): the volume cipher of a mounted `cipher = 1` volume.
    cipher: Option<VolumeCipher>,
}

#[cfg(feature = "std")]
impl FileBacking {
    fn open(path: impl AsRef<Path>) -> Result<Self, std::io::Error> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .open(path)?;
        Ok(Self { file, cipher: None })
    }
    fn open_read_only(path: impl AsRef<Path>) -> Result<Self, std::io::Error> {
        let file = OpenOptions::new()
            .read(true)
            .write(false)
            .create(false)
            .open(path)?;
        Ok(Self { file, cipher: None })
    }
}

#[cfg(feature = "std")]
impl BlockDevice for FileBacking {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), Error> {
        if buf.len() as u64 != BLOCK_SIZE {
            return Err(Error::BadBlockSize(buf.len(), BLOCK_SIZE));
        }

        self.file
            .seek(SeekFrom::Start(id * BLOCK_SIZE))
            .map_err(|e| Error::Io(e.to_string()))?;

        self.file
            .read_exact(buf)
            .map_err(|e| Error::Io(e.to_string()))?;

        if let Some(c) = &self.cipher {
            c.open(id, 0, buf)?;
        }
        Ok(())
    }

    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), Error> {
        if buf.len() as u64 != BLOCK_SIZE {
            return Err(Error::BadBlockSize(buf.len(), BLOCK_SIZE));
        }

        let buf = match self.cipher.as_mut() {
            Some(c) => c.seal(id, 0, buf)?,
            None => buf,
        };
        let mut file = &self.file;
        file.seek(SeekFrom::Start(id * BLOCK_SIZE))
            .map_err(|e| Error::Io(e.to_string()))?;

        file.write_all(buf).map_err(|e| Error::Io(e.to_string()))?;

        Ok(())
    }

    fn block_count(&self) -> u64 {
        self.file
            .metadata()
            .map(|m| m.len() / BLOCK_SIZE)
            .unwrap_or(0)
    }

    fn flush(&mut self) -> Result<(), Error> {
        self.file.sync_all().map_err(|e| Error::Io(e.to_string()))
    }

    fn set_cipher(&mut self, cipher: Option<VolumeCipher>) -> Result<(), Error> {
        self.cipher = cipher;
        Ok(())
    }
}

/// UNAFSCONTRACT3 (LEDGER SR10250): a device that keeps clause F for a backend whose own errors are forgotten: after the
/// first write (block or sector) or flush that answers an error, every later read, write and flush of this value answers
/// `Io("device failed earlier: <the first error>")`. Without it, a backend like a Linux file (`fsync` reports a writeback
/// error once and marks the pages clean) answers a later flush Ok with the data lost, and a resolve reading the cache
/// can answer a false Landed (the third S2 review's x1). `block_count` and `set_cipher` pass through.
pub struct Latch<D: BlockDevice> {
    inner: D,
    failed: Option<String>,
}

impl<D: BlockDevice> Latch<D> {
    /// Latch `inner`.
    pub fn new(inner: D) -> Self {
        Self { inner, failed: None }
    }

    /// The first error, once one latched.
    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// The device under the latch, shared.
    pub fn inner(&self) -> &D {
        &self.inner
    }

    /// The device under the latch, mutable (writes through it bypass the latch).
    pub fn inner_mut(&mut self) -> &mut D {
        &mut self.inner
    }

    fn check(&self) -> Result<(), Error> {
        match &self.failed {
            Some(e) => Err(Error::Io(alloc::format!("device failed earlier: {e}"))),
            None => Ok(()),
        }
    }

    fn note<T>(&mut self, r: Result<T, Error>) -> Result<T, Error> {
        if let Err(e) = &r {
            if self.failed.is_none() {
                self.failed = Some(alloc::format!("{e}"));
            }
        }
        r
    }
}

impl<D: BlockDevice> BlockDevice for Latch<D> {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), Error> {
        self.check()?;
        self.inner.read_block(id, buf)
    }

    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), Error> {
        self.check()?;
        let r = self.inner.write_block(id, buf);
        self.note(r)
    }

    fn block_count(&self) -> u64 {
        self.inner.block_count()
    }

    fn flush(&mut self) -> Result<(), Error> {
        self.check()?;
        let r = self.inner.flush();
        self.note(r)
    }

    fn write_sector_in_block(&mut self, id: u64, sector: usize, buf: &[u8]) -> Result<(), Error> {
        self.check()?;
        let r = self.inner.write_sector_in_block(id, sector, buf);
        self.note(r)
    }

    fn set_cipher(&mut self, cipher: Option<VolumeCipher>) -> Result<(), Error> {
        self.inner.set_cipher(cipher)
    }
}

/// UNAFSCONTRACT3 (SR10250): the files a `FileDevice` of this process saw fail (a write or a flush that answered an
/// error), keyed by (st_dev, st_ino) on unix and by the canonical path elsewhere. Every call of every `FileDevice` value
/// checks it first, so a value opened before another value's failure is refused from its next call.
#[cfg(feature = "std")]
static FAILED_FILES: std::sync::Mutex<Vec<(FileKey, String)>> = std::sync::Mutex::new(Vec::new());

#[cfg(feature = "std")]
#[derive(Clone, PartialEq, Eq, Debug)]
enum FileKey {
    #[allow(dead_code)]
    Inode(u64, u64),
    #[allow(dead_code)]
    Path(std::path::PathBuf),
}

#[cfg(feature = "std")]
fn file_key(path: &Path, file: &File) -> FileKey {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = path;
        if let Ok(m) = file.metadata() {
            return FileKey::Inode(m.dev(), m.ino());
        }
        FileKey::Path(path.to_path_buf())
    }
    #[cfg(not(unix))]
    {
        let _ = file;
        FileKey::Path(std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()))
    }
}

/// A block device backed by a file on the host OS.
///
/// UNAFSCONTRACT3 (LEDGER SR10250): it keeps the device contract's clause F as far as one process can. The first write or
/// flush that answers an error latches the FILE for the rest of the process: every later call of this value, of any
/// value already open on the file, and of any value opened on it later answers `Io("device failed earlier: ...")`. A
/// file created later in the same process that reuses a failed file's (st_dev, st_ino) is refused too (a spurious
/// refusal, never a false answer). A NEW process that opens a file after a write error is outside the contract: Linux
/// reports a writeback error only to a descriptor that was open when it happened and may serve clean cached pages that
/// never reached the disk.
#[cfg(feature = "std")]
pub struct FileDevice {
    inner: Latch<FileBacking>,
    key: FileKey,
}

#[cfg(feature = "std")]
impl FileDevice {
    /// Open a file as a block device.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, std::io::Error> {
        let b = FileBacking::open(path.as_ref())?;
        let key = file_key(path.as_ref(), &b.file);
        Ok(Self { inner: Latch::new(b), key })
    }

    /// Open a file as a read-only block device (for Sentinel/Diagnostics).
    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Self, std::io::Error> {
        let b = FileBacking::open_read_only(path.as_ref())?;
        let key = file_key(path.as_ref(), &b.file);
        Ok(Self { inner: Latch::new(b), key })
    }

    /// The process-wide latch: a failure recorded for this file by any value refuses this value too; this value's own
    /// failure is recorded for every other.
    fn shared(&mut self) -> Result<(), Error> {
        let reg = FAILED_FILES.lock().unwrap_or_else(|p| p.into_inner());
        if self.inner.failed.is_none() {
            if let Some((_, e)) = reg.iter().find(|(k, _)| *k == self.key) {
                self.inner.failed = Some(e.clone());
            }
        }
        drop(reg);
        self.inner.check()
    }

    fn record<T>(&mut self, r: Result<T, Error>) -> Result<T, Error> {
        if r.is_err() {
            if let Some(e) = self.inner.failed.clone() {
                let mut reg = FAILED_FILES.lock().unwrap_or_else(|p| p.into_inner());
                if !reg.iter().any(|(k, _)| *k == self.key) {
                    reg.push((self.key.clone(), e));
                }
            }
        }
        r
    }
}

#[cfg(feature = "std")]
impl BlockDevice for FileDevice {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), Error> {
        self.shared()?;
        self.inner.read_block(id, buf)
    }

    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), Error> {
        self.shared()?;
        let r = self.inner.write_block(id, buf);
        self.record(r)
    }

    fn block_count(&self) -> u64 {
        self.inner.block_count()
    }

    fn flush(&mut self) -> Result<(), Error> {
        self.shared()?;
        let r = self.inner.flush();
        self.record(r)
    }

    fn write_sector_in_block(&mut self, id: u64, sector: usize, buf: &[u8]) -> Result<(), Error> {
        self.shared()?;
        let r = self.inner.write_sector_in_block(id, sector, buf);
        self.record(r)
    }

    fn set_cipher(&mut self, cipher: Option<VolumeCipher>) -> Result<(), Error> {
        self.inner.set_cipher(cipher)
    }
}

/// An in-memory block device backed by a `Vec<u8>`.
///
/// Useful for testing and temporary filesystems.
#[derive(Clone)]
pub struct MemDevice {
    data: Vec<u8>,
    /// XTS (B689): the volume cipher of a mounted `cipher = 1` volume (`as_bytes` shows the medium: ciphertext).
    cipher: Option<VolumeCipher>,
}

impl Default for MemDevice {
    fn default() -> Self {
        Self::new()
    }
}

impl MemDevice {
    /// Create a new empty `MemDevice`.
    pub fn new() -> Self {
        Self { data: Vec::new(), cipher: None }
    }

    /// UNAFSGROW: a zero-filled device of exactly `blocks` blocks (so
    /// `block_count` reports the full span, not the high-water mark).
    pub fn with_blocks(blocks: u64) -> Self {
        Self { data: alloc::vec![0u8; (blocks * BLOCK_SIZE) as usize], cipher: None }
    }

    /// UNAFSGROW: a device over an existing image (`bytes.len()` should be a
    /// whole number of blocks; a partial tail block is unreadable).
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self { data: bytes, cipher: None }
    }

    /// UNAFSGROW: extend (zero-fill) or truncate the device to `blocks`.
    pub fn resize_blocks(&mut self, blocks: u64) {
        self.data.resize((blocks * BLOCK_SIZE) as usize, 0);
    }

    /// The image bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.data
    }

    /// The image bytes, by value.
    pub fn into_bytes(self) -> Vec<u8> {
        self.data
    }
}

impl BlockDevice for MemDevice {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), Error> {
        if buf.len() as u64 != BLOCK_SIZE {
            return Err(Error::BadBlockSize(buf.len(), BLOCK_SIZE));
        }

        let start = (id * BLOCK_SIZE) as usize;
        let end = start + BLOCK_SIZE as usize;

        if start >= self.data.len() {
            // Reading uninitialized memory - return zeros? Or error?
            // "We define our own reality."
            // Standard behavior for unwritten blocks is usually zeros or error.
            // Let's return zeros for simplicity in a "sparse" like feel,
            // but strict implementation might error.
            // Given "MemDevice (RAM Disk)", usually it has a size.
            // If I try to read beyond the end of the "disk", it should probably be an error or zeros.
            // Let's assume explicit resizing is not in the trait, so write expands, read beyond end returns zeros?
            // Or should read fail if not written?
            // "The file system never hangs."
            // Let's go with: if it's out of bounds of the current vector, we treat it as zeros (sparse)
            // OR we return OutOfBounds.
            // Let's return OutOfBounds for now to be safe, unless we want auto-growth on read (which is weird).
            // Actually, if we want to support "Resizing", maybe we should just error if out of bounds.
            return Err(Error::OutOfBounds(id));
        }

        // partial read handling if data len is not multiple of block size (shouldn't happen if we only write blocks)
        if end > self.data.len() {
            return Err(Error::OutOfBounds(id));
        }

        buf.copy_from_slice(&self.data[start..end]);
        if let Some(c) = &self.cipher {
            c.open(id, 0, buf)?;
        }
        Ok(())
    }

    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), Error> {
        if buf.len() as u64 != BLOCK_SIZE {
            return Err(Error::BadBlockSize(buf.len(), BLOCK_SIZE));
        }

        let buf = match self.cipher.as_mut() {
            Some(c) => c.seal(id, 0, buf)?,
            None => buf,
        };
        let start = (id * BLOCK_SIZE) as usize;
        let end = start + BLOCK_SIZE as usize;

        if end > self.data.len() {
            // Resize to accommodate new block
            self.data.resize(end, 0);
        }

        self.data[start..end].copy_from_slice(buf);
        Ok(())
    }

    fn block_count(&self) -> u64 {
        (self.data.len() as u64) / BLOCK_SIZE
    }

    fn flush(&mut self) -> Result<(), Error> {
        Ok(())
    }

    fn set_cipher(&mut self, cipher: Option<VolumeCipher>) -> Result<(), Error> {
        self.cipher = cipher;
        Ok(())
    }
}
