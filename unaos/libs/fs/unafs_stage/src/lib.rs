// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Amber Bytes — shared-core
//!
//! unafs_stage (SELFSTAGE, LEDGER SR2226): what a card's UnaFS volume is filled with. `volume`: folders and the FILETYPES registry;
//! `jobs`: the jobs' records; both are no_std, over any `BlockDevice`. `host` (feature `std`): what comes out of a host's
//! folders. tools/unafs, handlers/mica and unaos/builder call one code.
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::boxed::Box;
use alloc::string::String;

macro_rules! err {
    ($t:literal $($rest:tt)*) => { $crate::Error::new(alloc::format!($t $($rest)*)) };
    ($e:expr) => { $crate::Error::new($e) };
}

#[cfg(feature = "std")]
pub mod host;
pub mod jobs;
pub mod volume;

pub use jobs_core;

/// What went wrong, and what that came from.
#[derive(Debug)]
pub struct Error {
    what: String,
    from: Option<Box<dyn core::error::Error + Send + Sync>>,
}

pub type Result<T> = core::result::Result<T, Error>;

impl Error {
    pub fn new(what: impl Into<String>) -> Error {
        Error { what: what.into(), from: None }
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.what)
    }
}

impl core::error::Error for Error {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        self.from.as_ref().map(|e| &**e as _)
    }
}

#[cfg(feature = "std")]
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Error {
        err!("{e}")
    }
}

/// Said of an error, or of a thing that is not there.
pub trait Context<T> {
    fn with_context<W: Into<String>>(self, what: impl FnOnce() -> W) -> Result<T>;
    fn context(self, what: &str) -> Result<T>
    where
        Self: Sized,
    {
        self.with_context(|| what)
    }
}

impl<T, E: core::error::Error + Send + Sync + 'static> Context<T> for core::result::Result<T, E> {
    fn with_context<W: Into<String>>(self, what: impl FnOnce() -> W) -> Result<T> {
        self.map_err(|e| Error { what: what().into(), from: Some(Box::new(e)) })
    }
}
