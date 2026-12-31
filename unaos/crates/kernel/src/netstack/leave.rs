// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — kernel-by-ruling (B707, SR151; NATIVENET: a program asks the person before it leaves the machine)
//! The door to the network. `fs::apptrust` knows the answers and puts the question on the screen; here is who waits for it.
//!
//! The call asks first. Without an answer yet, the socket keeps the question and is not ready to write, a stream does not
//! dial, and the task asks again when the person answered ([`answered`]). This machine itself is never asked for.

use core::net::Ipv4Addr;

use una_abi::*;

use super::sock::Id;
use super::{ring, Stack};
use crate::handle::Caller;

/// The longest name of a program.
const NAME_MAX: usize = 64;

/// A question. It has no memory of its own: a call may be ended with it.
#[derive(Clone, Copy)]
pub struct Ask {
    name: [u8; NAME_MAX],
    len: usize,
    program: u64,
    owner: u64,
    to: (Ipv4Addr, u16),
    stream: bool,
}

/// May the calling program send to `to`? `Ok(None)`: yes. A question: the person has not said. A program that has no name
/// cannot be asked for, and stays.
pub fn may(c: &Caller, to: (Ipv4Addr, u16), stream: bool) -> Result<Option<Ask>, i64> {
    let (app, owner) = who(c.row).ok_or(EPERM)?;
    let mut name = [0; NAME_MAX];
    let len = app.len();
    name.get_mut(..len).ok_or(EPERM)?.copy_from_slice(app.as_bytes());
    let ask = Ask { name, len, program: crate::arch::sched::program_id(), owner, to, stream };
    Ok(if ask.again()? { None } else { Some(ask) })
}

impl Ask {
    /// True: yes. False: nobody answered yet.
    pub fn again(&self) -> Result<bool, i64> {
        let app = core::str::from_utf8(&self.name[..self.len]).map_err(|_| EPERM)?;
        match decide(app, self.program, self.owner, self.to.0.octets(), self.to.1, self.stream) {
            Ok(()) => Ok(true),
            Err(EPERM) => Err(EPERM),
            Err(_) => Ok(false),
        }
    }
}

/// The person answered a question: whoever waits looks again.
pub fn answered() {
    ring();
}

#[cfg(target_arch = "x86_64")]
use crate::fs::apptrust::{net_gate_for as decide, net_who as who};
#[cfg(all(target_arch = "aarch64", feature = "net6"))]
use crate::fs::apptrust::{net_gate_for as decide, net_who as who};

/// This build has no card for programs, and nobody to ask.
#[cfg(all(target_arch = "aarch64", not(feature = "net6")))]
fn who(_: usize) -> Option<(alloc::string::String, u64)> {
    None
}
#[cfg(all(target_arch = "aarch64", not(feature = "net6")))]
fn decide(_: &str, _: u64, _: u64, _: [u8; 4], _: u16, _: bool) -> Result<(), i64> {
    Err(EPERM)
}

impl Stack {
    /// The questions that have no answer yet.
    pub(super) fn questions(&self) -> alloc::vec::Vec<(Id, Ask)> {
        self.socks.iter().enumerate().filter_map(|(i, s)| s.as_ref().and_then(|s| Some((Id(i, s.serial), s.asking?)))).collect()
    }
}
