// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! INSTALLSOURCE (SR10491): which disk UnaOS is copied from, when the running system was found on none. The machine never
//! decides: a person names the disk. A disk that cannot be read stops the install, because it may be the one they mean.

use alloc::string::String;
use alloc::vec::Vec;

/// What an attached disk holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    /// Both boot files of UnaOS.
    UnaOS,
    /// Read, and no UnaOS on it.
    Other,
    /// It could not be read: never the same as [`Holds::Other`].
    Unreadable,
}

/// One attached disk, not the target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    /// What a person types to choose it: its slot, its volume's serial, its size and (USB) which plug-in it is, so another disk
    /// in the same slot does not match.
    pub token: String,
    /// The slot and the name the disk gives itself.
    pub name: String,
    pub holds: Holds,
}

/// Why there is no source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unreadable(Vec<String>),
    Nothing,
    /// Nobody chose yet; the disks to choose from.
    Choose(Vec<Disk>),
    /// The disk that was chosen is not there any more, or is another one.
    Changed,
}

/// The disks a person can choose from, or why there are none.
pub fn offer(disks: &[Disk]) -> Result<Vec<usize>, Refusal> {
    let bad: Vec<String> = disks.iter().filter(|d| d.holds == Holds::Unreadable).map(|d| d.name.clone()).collect();
    if !bad.is_empty() {
        return Err(Refusal::Unreadable(bad));
    }
    let have: Vec<usize> = (0..disks.len()).filter(|&i| disks[i].holds == Holds::UnaOS).collect();
    if have.is_empty() { Err(Refusal::Nothing) } else { Ok(have) }
}

/// The disk `want` names. With no choice made there is no source, not even when there is only one.
pub fn choose(disks: &[Disk], want: Option<&str>) -> Result<usize, Refusal> {
    let have = offer(disks)?;
    let Some(want) = want else {
        return Err(Refusal::Choose(have.iter().map(|&i| disks[i].clone()).collect()));
    };
    let mut hit = have.into_iter().filter(|&i| disks[i].token == want);
    match (hit.next(), hit.next()) {
        (Some(i), None) => Ok(i),
        _ => Err(Refusal::Changed),
    }
}

/// The sentence the confirm screen, the plan and the shell share.
pub fn copied_from(name: &str) -> String {
    alloc::format!("UnaOS will be copied from {}", name)
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Refusal::Unreadable(names) => write!(f, "cannot be read: {}. Take it out and try again. If it is built in, plug in the UnaOS stick and restart", names.join(", ")),
            Refusal::Nothing => f.write_str("no attached disk carries UnaOS; plug in the UnaOS stick"),
            Refusal::Choose(disks) => {
                f.write_str("choose the disk UnaOS is copied from:")?;
                for (i, d) in disks.iter().enumerate() {
                    write!(f, "{} --from {} ({})", if i == 0 { "" } else { "," }, d.token, d.name)?;
                }
                Ok(())
            }
            Refusal::Changed => f.write_str("the disk chosen to copy UnaOS from is not there any more; choose again"),
        }
    }
}
