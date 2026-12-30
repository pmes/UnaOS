// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! `FileBlock` — a [`Block`] over a host file or device node (the `std` feature only; the kernel
//! builds this crate with `default-features = false` and never sees this module). Opened READ-ONLY
//! unless the caller asks for writes; the size is taken once at open (`seek(End)`, which is also how
//! a Linux block device reports its length) and every access is bounded by it.

extern crate std;

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::block::{check, Block, BlockError};
use crate::gpt::SECTOR;

pub struct FileBlock {
    file: File,
    sectors: u64,
    writable: bool,
    trouble: Option<std::io::Error>,
}

impl FileBlock {
    /// Open read-only.
    pub fn open(path: &Path) -> std::io::Result<Self> {
        Self::with(OpenOptions::new().read(true).open(path)?, false)
    }
    /// Open read-write (the caller has already applied its safety policy).
    pub fn open_rw(path: &Path) -> std::io::Result<Self> {
        Self::with(OpenOptions::new().read(true).write(true).open(path)?, true)
    }
    fn with(mut file: File, writable: bool) -> std::io::Result<Self> {
        let len = file.seek(SeekFrom::End(0))?;
        Ok(Self { file, sectors: len / SECTOR as u64, writable, trouble: None })
    }
    pub fn writable(&self) -> bool {
        self.writable
    }
    /// What the system said of the last access that failed: a [`BlockError::Io`] alone does not tell a full disk from a
    /// broken one.
    pub fn trouble(&self) -> Option<&std::io::Error> {
        self.trouble.as_ref()
    }
    fn told<T>(&mut self, r: std::io::Result<T>) -> Result<T, BlockError> {
        r.map_err(|e| {
            self.trouble = Some(e);
            BlockError::Io
        })
    }
}

impl Block for FileBlock {
    fn sectors(&self) -> u64 {
        self.sectors
    }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        check(self.sectors, lba, buf.len())?;
        let r = self.file.seek(SeekFrom::Start(lba * SECTOR as u64)).and_then(|_| self.file.read_exact(buf));
        self.told(r)
    }
    fn write(&mut self, lba: u64, buf: &[u8]) -> Result<(), BlockError> {
        if !self.writable {
            return Err(BlockError::ReadOnly);
        }
        check(self.sectors, lba, buf.len())?;
        let r = self.file.seek(SeekFrom::Start(lba * SECTOR as u64)).and_then(|_| self.file.write_all(buf));
        self.told(r)
    }
    fn flush(&mut self) -> Result<(), BlockError> {
        if self.writable {
            let r = self.file.sync_all();
            self.told(r)?;
        }
        Ok(())
    }
}

// INSTALLERCARD (LEDGER SR414, the seat's grant): a device whose length `seek(End)` cannot report (macOS
// `/dev/diskN` answers 0) is opened at the size the caller read elsewhere (`diskutil info` Size / 512); every
// access stays bounded by it, exactly as `with` bounds a measured length.
impl FileBlock {
    /// Open read-write at a caller-supplied size (the caller has already applied its safety policy).
    pub fn open_rw_sectors(path: &Path, sectors: u64) -> std::io::Result<Self> {
        Ok(Self { file: OpenOptions::new().read(true).write(true).open(path)?, sectors, writable: true, trouble: None })
    }
    /// INSTALLERAUTHOPEN (LEDGER SR422): a read-write `File` someone else opened (an elevated helper's fd received over
    /// a socket), at `Some(sectors)` or, with `None`, at its measured length (the caller has already applied its policy).
    pub fn from_file(file: File, sectors: Option<u64>) -> std::io::Result<Self> {
        match sectors {
            Some(sectors) => Ok(Self { file, sectors, writable: true, trouble: None }),
            None => Self::with(file, true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;

    #[test]
    fn a_failed_access_leaves_what_the_system_said() {
        let p = std::env::temp_dir().join(std::format!("file-block-{}", std::process::id()));
        std::fs::write(&p, [7u8; 1024]).unwrap();
        // A file shorter than it was said to be, and one that is not open for writing.
        let mut b = FileBlock::from_file(File::open(&p).unwrap(), Some(4)).unwrap();
        let mut buf = vec![0u8; 512];
        assert!(b.read(1, &mut buf).is_ok() && b.trouble().is_none());
        assert_eq!(b.read(3, &mut buf), Err(BlockError::Io));
        assert_eq!(b.trouble().map(|e| e.kind()), Some(std::io::ErrorKind::UnexpectedEof));
        assert_eq!(b.write(0, &buf), Err(BlockError::Io));
        assert_ne!(b.trouble().map(|e| e.kind()), Some(std::io::ErrorKind::UnexpectedEof), "the last one is kept");
        // A refusal of the seam's own is no trouble of the system's.
        let mut b = FileBlock::open(&p).unwrap();
        assert!(b.write(0, &buf).is_err() && b.read(9, &mut buf).is_err() && b.trouble().is_none());
        std::fs::remove_file(&p).unwrap();
    }
}
