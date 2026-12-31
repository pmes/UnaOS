// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — kernel-by-ruling (R90; NATIVENET: the addresses of a name; no policy, no store)
//! `SYS_NET_RESOLVE`: every address of a name, the best first.

use alloc::vec::Vec;
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use una_abi::*;

use super::kernel::Socket;
use super::{lease, random};
use crate::handle::Caller;
use crate::net_dns::{answers, walk, Dns, Lookup, DNS_PORT, DNS_TYPE_A, DNS_TYPE_AAAA, RESEND_MS};

/// A name as the DNS has it.
const NAME_MAX: usize = 253;

/// How long a program waits for an answer at most.
const PATIENCE_MS: u64 = 30_000;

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
    let all = if is_localhost(name) {
        alloc::vec![IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)]
    } else {
        let all = every(name, &[DNS_TYPE_A, DNS_TYPE_AAAA], PATIENCE_MS)?;
        #[cfg(any(target_arch = "x86_64", feature = "net6"))]
        for ip in &all {
            if let IpAddr::V4(ip) = ip {
                crate::fs::apptrust::net_name_note(name.as_bytes(), ip.octets()); // the question to the person says the name
            }
        }
        all
    };
    super::calls::put_addresses(c, out, count, &all)
}

/// What is known of one question.
struct Asked {
    q: Lookup,
    qtype: u16,
    /// The addresses, or why there are none.
    got: Option<Result<Vec<IpAddr>, i64>>,
    /// The server could not say, once.
    failed: bool,
}

/// The addresses of `host`, of the record types `types` in that order, asked of the lease's name server for at most `ms`. This
/// machine has no IPv6 address on the network, so AAAA belongs last.
fn every(host: &str, types: &[u16], ms: u64) -> Result<Vec<IpAddr>, i64> {
    /// How long a type that stays silent is waited for when another one has answered: some servers never answer for AAAA.
    const OTHER_MS: u64 = 2_000;
    let host = host.strip_suffix('.').unwrap_or(host);
    let server = lease::name_server().ok_or(ENETUNREACH)?;
    let to = SocketAddr::from((server, DNS_PORT));
    let mut asked = Vec::new();
    for &qtype in types {
        // A port of its own and a number nobody can guess: an answer to somebody else's question is not taken.
        let q = Lookup::new(host, server.octets(), random(0x1_0000) as u16).ok_or(EINVAL)?.of_type(qtype);
        asked.push(Asked { q, qtype, got: None, failed: false });
    }
    let s = Socket::datagram()?;
    let mut end = super::now_ms() + ms;
    let mut step = RESEND_MS as u64;
    'all: while super::now_ms() < end && !crate::arch::sched::current_kill_armed() {
        for a in asked.iter().filter(|a| a.got.is_none()) {
            s.send_to(to, a.q.query())?;
        }
        let again = end.min(super::now_ms() + step);
        step = (step * 2).min(8_000);
        while let Some((from, b)) = s.recv_from(again.saturating_sub(super::now_ms())) {
            let Some(a) = asked.iter_mut().find(|a| a.got.is_none() && from == to && answers(&b, a.q.query())) else { continue };
            a.got = match a.read(&b) {
                Ok(_) if b[2] & CUT != 0 => Some(a.longer(to).or_else(|_| a.read(&b))),
                Err(ETIMEDOUT) if !a.failed => {
                    a.failed = true; // it is asked again
                    None
                }
                r => Some(r),
            };
            if matches!(a.got, Some(Err(ENOENT))) {
                return Err(ENOENT); // there is no such name, whatever the type
            }
            if asked.iter().all(|a| a.got.is_some()) {
                break 'all;
            }
            if asked.iter().any(|a| matches!(&a.got, Some(Ok(v)) if !v.is_empty())) {
                end = end.min(super::now_ms() + OTHER_MS);
            }
            if super::now_ms() >= end {
                break 'all;
            }
        }
    }
    let silent = asked.iter().any(|a| !matches!(a.got, Some(Ok(_))));
    let all: Vec<IpAddr> = asked.into_iter().filter_map(|a| a.got?.ok()).flatten().collect();
    match (all.is_empty(), silent) {
        (false, _) => Ok(all),
        (true, true) => Err(ETIMEDOUT),
        (true, false) => Err(ENODATA),
    }
}

/// The header's third byte: the answer did not fit a datagram.
const CUT: u8 = 2;

impl Asked {
    fn read(&self, b: &[u8]) -> Result<Vec<IpAddr>, i64> {
        let mut all = Vec::new();
        let id = u16::from_be_bytes([b[0], b[1]]);
        let r = walk(b, id, |rtype, data| {
            if rtype == self.qtype {
                all.extend(<[u8; 4]>::try_from(data).map(IpAddr::from).ok().or(<[u8; 16]>::try_from(data).map(IpAddr::from).ok()));
            }
            true
        });
        const NO_SUCH_NAME: u8 = 3;
        match r {
            Ok(()) => Ok(all),
            Err(Dns::ServerErr(NO_SUCH_NAME)) => Err(ENOENT),
            // A cut answer may end within a record: what came before it counts.
            Err(Dns::Malformed) if b[2] & CUT != 0 => Ok(all),
            Err(_) => Err(ETIMEDOUT),
        }
    }

    /// The same question over a stream, whose answers may be long (RFC 7766).
    fn longer(&self, to: SocketAddr) -> Result<Vec<IpAddr>, i64> {
        const MS: u64 = 5_000;
        let q = self.q.query();
        let s = Socket::connect(to, MS)?;
        let mut m = Vec::from((q.len() as u16).to_be_bytes());
        m.extend_from_slice(q);
        s.write(&m, MS)?;
        let mut b = Vec::new();
        loop {
            if let Some((n, rest)) = b.split_first_chunk::<2>() {
                let n = usize::from(u16::from_be_bytes(*n));
                if rest.len() >= n {
                    let reply = &rest[..n];
                    return if answers(reply, q) { self.read(reply) } else { Err(ETIMEDOUT) };
                }
            }
            let more = s.read(MS)?;
            if more.is_empty() {
                return Err(ETIMEDOUT);
            }
            b.extend_from_slice(&more);
        }
    }
}

/// The first IPv4 address of `host` within two seconds: call 57 and the shell.
pub fn first_v4(host: &str) -> Result<[u8; 4], i64> {
    match every(host, &[DNS_TYPE_A], 2 * RESEND_MS as u64)?.first() {
        Some(IpAddr::V4(ip)) => Ok(ip.octets()),
        _ => Err(ENODATA),
    }
}
