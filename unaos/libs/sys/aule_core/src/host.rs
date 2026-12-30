// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! What the core asks of its platform. The core opens nothing and holds no clock.

use alloc::string::String;
use alloc::vec::Vec;

/// A worktree with a runs folder. `key` is the platform's own; `name` is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tree {
    pub key: u32,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Not there.
    Gone,
    /// A link, or a file that is not in the run's own folder.
    Outside,
    /// A pipe, a device, a folder.
    NotAFile,
    Denied,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stat {
    pub len: u64,
    /// Last written, Unix seconds.
    pub written: u64,
    /// Which file it is: another number under the same name is another file.
    pub id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alive {
    Yes,
    No,
    Unknown,
}

/// The process a run says it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    /// `boot id`, `pid namespace`, `start time`: empty when the writer could not tell.
    pub boot: String,
    pub space: String,
    pub started: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Now {
    /// Unix seconds.
    pub wall: Option<u64>,
    /// Hundredths of a second since the machine started, and which start that was.
    pub up: Option<u64>,
    pub boot: String,
    /// Local time less UTC, in seconds.
    pub offset: i32,
}

/// `run` is a name [`crate::board::run_name_ok`] accepted, `file` is `record` or one [`crate::record::log_name_ok`] accepted. The
/// platform still opens only a regular file, without following a link, that is directly in that run's folder.
pub trait Host {
    fn trees(&mut self) -> Vec<Tree>;
    /// Names in a tree's runs folder, in any order.
    fn runs(&mut self, tree: u32) -> Vec<String>;
    fn stat(&mut self, tree: u32, run: &str, file: &str) -> Result<Stat, Refused>;
    /// Bytes from an offset; a short read is an answer.
    fn read(&mut self, tree: u32, run: &str, file: &str, at: u64, buf: &mut [u8]) -> Result<usize, Refused>;
    /// Where that file is, in full, for a person who wants to open it with another program. Only of a file that [`Host::stat`] would take.
    fn place(&mut self, tree: u32, run: &str, file: &str) -> Result<String, Refused>;
    fn alive(&mut self, p: &Process) -> Alive;
    fn now(&mut self) -> Now;
}
