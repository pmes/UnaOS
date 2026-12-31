// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — kernel-by-ruling (R90; NATIVENET: the addresses of a name; no policy, no store)
//! `SYS_NET_RESOLVE`: every address of a name, the best first.

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use una_abi::*;

use crate::handle::Caller;

/// A name as the DNS has it.
const NAME_MAX: usize = 253;

/// `localhost` and all below it are this machine, and nobody is asked (RFC 6761).
fn is_localhost(name: &str) -> bool {
    let name = name.strip_suffix('.').unwrap_or(name);
    let last = name.rsplit('.').next().unwrap_or(name);
    last.eq_ignore_ascii_case("localhost")
}

pub fn sys_resolve(c: &Caller, va: u64, len: u64, out: u64, count: u64) -> Result<i64, i64> {
    let n = usize::try_from(len).ok().filter(|n| (1..=NAME_MAX + 1).contains(n)).ok_or(EINVAL)?;
    let mut b = [0u8; NAME_MAX + 1];
    (c.copy_in)(&mut b[..n], va)?;
    let name = core::str::from_utf8(&b[..n]).map_err(|_| EINVAL)?;
    if name.parse::<IpAddr>().is_ok() {
        return Err(EINVAL); // the caller reads numbers itself
    }
    if !is_localhost(name) {
        return Err(ENETUNREACH);
    }
    let all = [IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)];
    super::calls::put_addresses(c, out, count, &all)
}
