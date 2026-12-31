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
//
//! SOCK-8 (shared, arch-neutral): the DNS A-record query builder + response parser.
//!
//! Ported from pi/genet's PI-NET-14 outbound client (`net14_build_dns_query` / `net14_skip_name` /
//! `net14_parse_a`) into a shared, arch-neutral module so the x86 smolnet resolver (`crate::smolnet`)
//! and — in a later fold — the pi/genet client render ONE parser. The parser is the security surface: it
//! reads a UDP datagram straight off the wire, so EVERY field is bounds-/sanity-checked before use and NO
//! path can panic or loop unbounded. Pure `#![no_std]`, no `alloc`, no I/O.
//!
//! Hardening (carried verbatim from PI-NET-14, with ONE strictly-stricter addition — the total-name cap
//! in `build_query`, see below):
//!  * the header length is checked before any field read;
//!  * the transaction id must match (a mismatch is a stale/spoofed datagram);
//!  * the QR bit must say "response"; a non-zero RCODE surfaces as `ServerErr`;
//!  * the question + answer sections are walked with `skip_name`, which NEVER dereferences a compression
//!    pointer (a pointer is two bytes and terminates the name, so a compression LOOP is immune by
//!    construction — the walk cannot follow it, cannot hang), carries a label hop cap, and rejects the
//!    reserved top-two-length-bit encodings (0x40 / 0x80);
//!  * every fixed RR field is bounds-checked before read and the answer walk ends with the packet.

/// DNS RR/Q TYPE + CLASS codes we handle. Only an A record in the IN class with a 4-byte RDATA is a usable
/// answer; everything else (CNAME, AAAA, ...) is skipped.
pub const DNS_TYPE_A: u16 = 1;
pub const DNS_TYPE_AAAA: u16 = 28;
pub const DNS_CLASS_IN: u16 = 1;
/// The well-known DNS UDP port.
pub const DNS_PORT: u16 = 53;
/// RFC 1035 §2.3.4 hard limits: a label is 1..=63 octets; the whole encoded name (length octets + labels +
/// the root) is at most 255 octets. `build_query` enforces both — the 255-octet TOTAL cap is the one
/// strictly-stricter addition over PI-NET-14 (which capped only per-label), and never rejects a legal name.
pub const MAX_LABEL: usize = 63;
pub const MAX_NAME: usize = 255;
/// The fixed 12-byte DNS header.
pub const HDR_LEN: usize = 12;
/// Typed outcome of parsing a DNS response — a distinct arm per failure mode so the caller can emit an
/// honest, localised witness.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dns {
    /// The first A/IN record's four address octets.
    Resolved([u8; 4]),
    /// Structurally invalid: short header, wrong transaction id, QR=query, a malformed name (reserved
    /// length bits / a truncated label / a truncated RR), or otherwise unparseable — rejected.
    Malformed,
    /// A well-formed response with RCODE=0 that carried no usable A record (only CNAME/AAAA/etc., or an
    /// empty answer section).
    NoAnswer,
    /// The server answered with a non-zero RCODE (NXDOMAIN=3, SERVFAIL=2, REFUSED=5, ...).
    ServerErr(u8),
}

/// Build a minimal DNS A-record query for `host` into `out`, returning its length. RD=1 standard recursive
/// query, one question, QTYPE A / QCLASS IN. HOSTILE-OUTPUT SAFE: never writes past `out`; rejects (`None`)
/// an empty/over-long (> 63 B) label, a total encoded name over `MAX_NAME` octets (the strictly-stricter
/// RFC 1035 total-name cap), or a buffer too small.
pub fn build_query(out: &mut [u8], txid: u16, host: &str) -> Option<usize> {
    if out.len() < HDR_LEN {
        return None;
    }
    out[0..2].copy_from_slice(&txid.to_be_bytes());
    out[2..4].copy_from_slice(&0x0100u16.to_be_bytes()); // flags: RD=1 (standard recursive query)
    out[4..6].copy_from_slice(&1u16.to_be_bytes()); // QDCOUNT = 1
    out[6..12].copy_from_slice(&[0, 0, 0, 0, 0, 0]); // AN/NS/AR = 0
    let mut w = HDR_LEN;
    // The encoded name length so far (length octets + label bytes), root octet included at the end. Capped
    // at MAX_NAME per RFC 1035 §2.3.4 — the one guard tighter than PI-NET-14.
    let mut name_len = 0usize;
    for label in host.split('.') {
        let lb = label.as_bytes();
        if lb.is_empty() || lb.len() > MAX_LABEL {
            return None; // an empty or > 63-byte label is not a legal DNS label
        }
        name_len += 1 + lb.len();
        if name_len + 1 > MAX_NAME {
            return None; // encoded name (with the trailing root octet) would exceed 255 octets
        }
        if w + 1 + lb.len() > out.len() {
            return None;
        }
        out[w] = lb.len() as u8;
        w += 1;
        out[w..w + lb.len()].copy_from_slice(lb);
        w += lb.len();
    }
    if w + 5 > out.len() {
        return None;
    }
    out[w] = 0; #[cfg(all(feature = "sntp6", feature = "net6", target_arch = "aarch64"))] crate::net_tick::note_send(Some(crate::net_tick::Who::Dns)); // IDLENET (B672): on aarch64 (NET6) past the last refusal the query is built — the one the resolver sends (the open scope, e.g. SNTP's pool.ntp.org lookup, wins); x86 counts at smolnet's sockets. LINE-NEUTRAL append, code first. root label
    w += 1;
    out[w..w + 2].copy_from_slice(&DNS_TYPE_A.to_be_bytes()); // QTYPE = A
    w += 2;
    out[w..w + 2].copy_from_slice(&DNS_CLASS_IN.to_be_bytes()); // QCLASS = IN
    w += 2;
    Some(w)
}

/// Return the offset just past the DNS name encoded at `off` in `pkt`. HOSTILE-INPUT HARDENED: every byte
/// is bounds-checked; a compression pointer (top two bits set) is NEVER followed — it is two bytes and
/// terminates the name, so returning `off + 2` is both correct for skipping AND immune to compression loops
/// by construction; a label walk carries a hop cap; the reserved length bits (0x40 / 0x80) are rejected.
/// Returns `None` on any structural violation.
pub fn skip_name(pkt: &[u8], mut off: usize) -> Option<usize> {
    let mut labels = 0usize;
    loop {
        let b = *pkt.get(off)?;
        match b & 0xc0 {
            0x00 => {
                if b == 0 {
                    return Some(off + 1); // root label — end of name
                }
                off = off.checked_add(1 + b as usize)?;
                if off > pkt.len() {
                    return None;
                }
                labels += 1;
                if labels > 127 {
                    return None; // hop cap — a sane name has far fewer than 128 labels
                }
            }
            0xc0 => {
                pkt.get(off + 1)?; // bounds-check the 2nd pointer byte; we do NOT dereference it
                return Some(off + 2);
            }
            _ => return None, // 0x40 / 0x80 reserved in the top two bits — malformed
        }
    }
}

/// Give `each` the records of a DNS response, by type and data, until it answers false; or a typed failure. HOSTILE-INPUT HARDENED: header
/// length checked, transaction id must match (a mismatch is a stale/spoofed datagram), the QR bit must say
/// "response", a non-zero RCODE surfaces as `ServerErr`, the question + answer sections are walked with
/// `skip_name` (compression-loop-immune) and every fixed field is bounds-checked before read. No path can panic or loop unbounded. `pkt` is the raw UDP payload; `txid` the
/// value passed to the matching `build_query`.
pub fn walk(pkt: &[u8], txid: u16, mut each: impl FnMut(u16, &[u8]) -> bool) -> Result<(), Dns> {
    if pkt.len() < HDR_LEN {
        return Err(Dns::Malformed);
    }
    if pkt[0..2] != txid.to_be_bytes() {
        return Err(Dns::Malformed); // not our transaction
    }
    let flags = u16::from_be_bytes([pkt[2], pkt[3]]);
    if flags & 0x8000 == 0 {
        return Err(Dns::Malformed); // QR=0: this is a query, not a response
    }
    let rcode = (flags & 0x000f) as u8;
    if rcode != 0 {
        return Err(Dns::ServerErr(rcode)); // NXDOMAIN (3), SERVFAIL (2), REFUSED (5), ...
    }
    let qd = u16::from_be_bytes([pkt[4], pkt[5]]);
    let an = u16::from_be_bytes([pkt[6], pkt[7]]);
    let mut off = HDR_LEN;
    // Skip the question section: each question is a name + QTYPE(2) + QCLASS(2).
    for _ in 0..qd {
        off = match skip_name(pkt, off) {
            Some(o) => o,
            None => return Err(Dns::Malformed),
        };
        off = match off.checked_add(4) {
            Some(o) if o <= pkt.len() => o,
            _ => return Err(Dns::Malformed),
        };
    }
    // Every record is at least 11 bytes, so the packet's end bounds the walk.
    for _ in 0..an {
        off = match skip_name(pkt, off) {
            Some(o) => o,
            None => return Err(Dns::Malformed),
        };
        // Fixed RR header: TYPE(2) CLASS(2) TTL(4) RDLENGTH(2) = 10 bytes.
        if off + 10 > pkt.len() {
            return Err(Dns::Malformed);
        }
        let rtype = u16::from_be_bytes([pkt[off], pkt[off + 1]]);
        let rclass = u16::from_be_bytes([pkt[off + 2], pkt[off + 3]]);
        let rdlen = u16::from_be_bytes([pkt[off + 8], pkt[off + 9]]) as usize;
        let rdata = off + 10;
        if rdata + rdlen > pkt.len() {
            return Err(Dns::Malformed);
        }
        off = rdata + rdlen;
        if rclass == DNS_CLASS_IN && !each(rtype, &pkt[rdata..off]) {
            break;
        }
    }
    Ok(())
}

/// The first A record of a DNS response, or a typed failure ([`walk`]).
pub fn parse_a(pkt: &[u8], txid: u16) -> Dns {
    let mut got = Dns::NoAnswer;
    let r = walk(pkt, txid, |rtype, data| {
        if let (DNS_TYPE_A, &[a, b, c, d]) = (rtype, data) {
            got = Dns::Resolved([a, b, c, d]);
        }
        got == Dns::NoAnswer
    });
    r.err().unwrap_or(got)
}

/// READSIDE13 (SR10256): is `reply` the answer to `query` (a [`build_query`] datagram)? The same transaction id and the one
/// question echoed, its name compared without case. A reply without its question is not taken: nothing says whose it is.
pub fn answers(reply: &[u8], query: &[u8]) -> bool {
    query.len() > HDR_LEN
        && reply.len() >= query.len()
        && reply[..2] == query[..2]
        && reply[2] & 0x80 != 0
        && reply[4..6] == query[4..6]
        && reply[HDR_LEN..query.len()].eq_ignore_ascii_case(&query[HDR_LEN..])
}

/// DNSPORTPAIR (LEDGER SR10339): a lookup waits this long for its answer, sends the same query once more, and waits as long
/// again. The first may have been dropped on the way: a datagram has nobody else to send it twice.
pub const RESEND_MS: i64 = 1_000;

/// One lookup: its query, and the server that may answer it.
pub struct Lookup {
    buf: [u8; 300],
    len: usize,
    server: [u8; 4],
}

impl Lookup {
    /// `None` = the name cannot be encoded.
    pub fn new(host: &str, server: [u8; 4], txid: u16) -> Option<Lookup> {
        let mut buf = [0u8; 300];
        let len = build_query(&mut buf, txid, host)?;
        Some(Lookup { buf, len, server })
    }

    /// The same question for the records of another type.
    pub fn of_type(mut self, qtype: u16) -> Lookup {
        self.buf[self.len - 4..self.len - 2].copy_from_slice(&qtype.to_be_bytes());
        self
    }

    pub fn query(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    /// The answer in a datagram from `ip:port`. `None` = it is not this lookup's (late, foreign): drop it and wait on.
    pub fn heard(&self, ip: [u8; 4], port: u16, data: &[u8]) -> Option<Dns> {
        (ip == self.server && port == DNS_PORT && answers(data, self.query())).then(|| parse_a(data, u16::from_be_bytes([self.buf[0], self.buf[1]])))
    }
}

/// Build a well-formed DNS A-record REPLY for a query whose QNAME is `host`, into `out`, returning its
/// length — the deterministic-gate fixture (mirrors pi/genet's `build_a_response`, but stack-only / no
/// `alloc` so it is arch-neutral and usable from any gate). QR=1 RD=1 RA=1 + `rcode`; `ancount` answer
/// records, each a compression pointer to the question name (offset 12, exactly as a real resolver emits)
/// + A/IN, TTL 300, RDATA = `ip`. Returns `None` if `out` is too small or `host` has an illegal label.
pub fn build_a_reply(
    out: &mut [u8],
    txid: u16,
    host: &str,
    ip: [u8; 4],
    rcode: u8,
    ancount: u16,
) -> Option<usize> {
    if out.len() < HDR_LEN {
        return None;
    }
    out[0..2].copy_from_slice(&txid.to_be_bytes());
    out[2..4].copy_from_slice(&(0x8180u16 | rcode as u16).to_be_bytes()); // QR=1 RD=1 RA=1 + rcode
    out[4..6].copy_from_slice(&1u16.to_be_bytes()); // QDCOUNT = 1
    out[6..8].copy_from_slice(&ancount.to_be_bytes()); // ANCOUNT
    out[8..12].copy_from_slice(&[0, 0, 0, 0]); // NS/AR = 0
    let mut w = HDR_LEN;
    // Question: <host> A IN (name starts at offset 12 — the answer's compression pointer targets it).
    for label in host.split('.') {
        let lb = label.as_bytes();
        if lb.is_empty() || lb.len() > MAX_LABEL || w + 1 + lb.len() > out.len() {
            return None;
        }
        out[w] = lb.len() as u8;
        w += 1;
        out[w..w + lb.len()].copy_from_slice(lb);
        w += lb.len();
    }
    if w + 5 > out.len() {
        return None;
    }
    out[w] = 0; // root
    w += 1;
    out[w..w + 2].copy_from_slice(&DNS_TYPE_A.to_be_bytes()); // QTYPE A
    out[w + 2..w + 4].copy_from_slice(&DNS_CLASS_IN.to_be_bytes()); // QCLASS IN
    w += 4;
    for _ in 0..ancount {
        if w + 16 > out.len() {
            return None;
        }
        out[w..w + 2].copy_from_slice(&[0xc0, 0x0c]); // name = pointer to offset 12
        out[w + 2..w + 4].copy_from_slice(&DNS_TYPE_A.to_be_bytes()); // TYPE A
        out[w + 4..w + 6].copy_from_slice(&DNS_CLASS_IN.to_be_bytes()); // CLASS IN
        out[w + 6..w + 10].copy_from_slice(&300u32.to_be_bytes()); // TTL
        out[w + 10..w + 12].copy_from_slice(&4u16.to_be_bytes()); // RDLENGTH
        out[w + 12..w + 16].copy_from_slice(&ip);
        w += 16;
    }
    Some(w)
}
