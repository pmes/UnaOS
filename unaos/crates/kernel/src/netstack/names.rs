// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — kernel-by-ruling (R90; NATIVENET: the addresses of a name; no policy, no store)
//! `SYS_NET_RESOLVE`: every address of a name, the best first.

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use una_abi::*;

use super::kernel::Socket;
use super::{lease, random};
use crate::handle::Caller;
use crate::net_dns::{Dns, Lookup, DNS_PORT, RESEND_MS};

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

/// The first IPv4 address of `host`, asked of the lease's name server, twice if need be: calls 57 and the shell, until they
/// ask as [`sys_resolve`] does. `Err`: nothing could be asked.
pub fn first_v4(host: &str) -> Result<Dns, i64> {
    let server = lease::name_server().ok_or(ENETUNREACH)?;
    // A port of its own and a number nobody can guess: an answer to somebody else's question is not taken.
    let q = Lookup::new(host, server.octets(), random(0x1_0000) as u16).ok_or(EINVAL)?;
    let s = Socket::datagram()?;
    let to = SocketAddr::from((server, DNS_PORT));
    for _ in 0..2 {
        s.send_to(to, q.query())?;
        let end = super::now_ms() + RESEND_MS as u64;
        while let Some((from, b)) = s.recv_from(end.saturating_sub(super::now_ms())) {
            let IpAddr::V4(ip) = from.ip() else { continue };
            if let Some(d) = q.heard(ip.octets(), from.port(), &b) {
                return Ok(d);
            }
        }
        if crate::arch::sched::current_kill_armed() {
            break;
        }
    }
    Err(ETIMEDOUT)
}
