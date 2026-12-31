// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — kernel-by-ruling (R90; NATIVENET: aarch64's names for the one stack; no policy, no store)
//! aarch64's old way to the network, on the one stack (`netstack/`): the names calls 40 to 48, the shell and the time client
//! use, the verbs' lines on the wire, and the tests of QEMU `virt`. x86_64's is `smolnet.rs`. The address is what the
//! driver's bring-up settled on.

use core::sync::atomic::{AtomicU32, Ordering};

use una_abi::*;

use super::{fmt_mac, LEASE_OWNER};
use crate::netstack::{kernel, names, old, wire};

pub use old::{generation as sock_gen, AcceptOutcome, ConnectOutcome, RecvOutcome, Refused, Sock, NSOCK, ROW_MAX, TCP_MAX_CHUNK, UDP_MAX_PAYLOAD};
pub use wire::{register_nic, NicOps};

/// What every line of this file begins with: the subsystem, never the board (R16).
pub const P6: &str = ":: NET6:";

pub fn nic_name() -> &'static str {
    wire::nic().map_or("none", |n| n.name)
}

/// Real milliseconds (`clock::stack_ms`).
pub fn now_ms() -> i64 {
    crate::clock::stack_ms()
}

/// Begin the stack over the card a driver registered. False: none did.
pub fn init() -> bool {
    crate::netstack::begin();
    let ok = wire::mac().is_some();
    match (ok, super::settled_config()) {
        (true, Some(c)) => {
            let dns = c.dns.unwrap_or(c.gw);
            serial_println!(
                "{} stack UP over {}: {}.{}.{}.{}/{} gw {}.{}.{}.{} dns {}.{}.{}.{} lease-owner={} [{}] sockets={} ::",
                P6, nic_name(), c.ip[0], c.ip[1], c.ip[2], c.ip[3], c.prefix_len, c.gw[0], c.gw[1], c.gw[2], c.gw[3],
                dns[0], dns[1], dns[2], dns[3], LEASE_OWNER, if c.leased { "dhcp" } else { "static" }, NSOCK
            );
        }
        (true, None) => serial_println!("{} stack UP over {} but NO bring-up config settled — no address, no route ::", P6, nic_name()),
        (false, _) => serial_println!("{} stack NOT up — no NIC adapter registered (the driver never called register_nic) ::", P6),
    }
    #[cfg(feature = "sntp6")]
    crate::net_tick::service_tick();
    ok
}

/// The address and the length of its prefix, once there is a card and its bring-up settled.
pub fn ipv4() -> Option<([u8; 4], u8)> {
    wire::nic()?;
    super::settled_config().map(|c| (c.ip, c.prefix_len))
}

pub fn gateway() -> Option<[u8; 4]> {
    super::settled_config().map(|c| c.gw)
}

/// Whom to ask for names: who the lease named, else the router.
pub fn resolver() -> Option<[u8; 4]> {
    super::settled_config().map(|c| c.dns.unwrap_or(c.gw))
}

// ---- calls 40 to 48 ----

/// Address spaces own sockets here; `u64::MAX` is the kernel.
pub fn open_as(owner: u64, stream: bool) -> Result<usize, Refused> {
    Sock::open(owner as usize, stream)
}

pub fn open(owner: u64, stream: bool) -> Option<usize> {
    open_as(owner, stream).ok()
}

pub fn sock_valid(owner: u64, sid: usize, generation: u32) -> bool {
    Sock::of(owner as usize, sid, generation).valid()
}

pub fn close(sid: usize) {
    Sock::from(sid).close();
}

pub fn close_own(s: Sock) -> bool {
    s.close()
}

/// The program of address space `owner` ended.
pub fn free_owner(owner: u64) {
    old::free_row(owner as usize);
}

/// Sockets `owner` has, sockets all programs have, connections that still say goodbye.
pub fn sock_use(owner: u64) -> (usize, usize, usize) {
    old::in_use(owner as usize)
}

pub fn bind(s: impl Into<Sock>, port: u16) -> Result<(), ()> {
    s.into().bind(port)
}

pub fn sendto(s: impl Into<Sock>, ip: [u8; 4], port: u16, data: &[u8]) -> Result<usize, ()> {
    s.into().send_to(ip, port, data)
}

pub fn recvfrom(s: impl Into<Sock>, out: &mut [u8]) -> Option<([u8; 4], u16, usize)> {
    s.into().recv_from(out)
}

pub fn connect(s: impl Into<Sock>, ip: [u8; 4], port: u16) -> ConnectOutcome {
    s.into().connect(ip, port)
}

pub fn send(s: impl Into<Sock>, data: &[u8]) -> Result<usize, bool> {
    s.into().send(data)
}

/// `None`: it is not the caller's socket any more.
pub fn recv(s: impl Into<Sock>, out: &mut [u8]) -> Option<RecvOutcome> {
    s.into().recv(out)
}

pub fn listen(s: impl Into<Sock>, port: u16) -> Result<(), ()> {
    s.into().listen(port)
}

pub fn accept(s: impl Into<Sock>) -> AcceptOutcome {
    s.into().accept()
}

// ---- the shell's verbs, each with its line on the wire ----

pub struct PingOutcome {
    pub sent: u16,
    pub received: u16,
    /// Who took the packets: the host, or the router.
    pub mac: Option<[u8; 6]>,
}

struct Mac(Option<[u8; 6]>);

impl core::fmt::Display for Mac {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let b = self.0.map_or([b'-'; 17], |m| fmt_mac(&m));
        f.write_str(core::str::from_utf8(&b).unwrap_or("<mac>"))
    }
}

pub fn ping(to: [u8; 4], count: u16) -> Option<PingOutcome> {
    let ip = core::net::Ipv4Addr::from(to);
    let p = kernel::ping(ip, count.clamp(1, 16), |seq, ms| match ms {
        Some(ms) => serial_println!("{} ping {} seq={} rtt_ms={} -> REPLY ::", P6, ip, seq, ms),
        None => serial_println!("{} ping {} seq={} rtt_ms=- -> TIMEOUT ::", P6, ip, seq),
    })
    .ok()?;
    serial_println!(
        "{} ping {} {}/{} replies over {} peer {} -> {} ::",
        P6, ip, p.received, p.sent, nic_name(), Mac(p.mac), if p.received > 0 { "REPLY" } else { "NO REPLY" }
    );
    Some(PingOutcome { sent: p.sent, received: p.received, mac: p.mac })
}

/// The card with the address `ip`: known already, or asked for now.
pub fn arp(ip: [u8; 4]) -> Option<[u8; 6]> {
    let ip = core::net::Ipv4Addr::from(ip);
    let known = kernel::known(ip).is_some();
    let t = now_ms();
    match kernel::neighbour(ip) {
        Some((m, age)) => {
            serial_println!("{} arp {} -> is-at {} via={} age_ms={} ::", P6, ip, Mac(Some(m)), if known { "cache" } else { "wire" }, age);
            Some(m)
        }
        None => {
            serial_println!("{} arp {} -> NO REPLY (cache miss, wire probe {} ms) ::", P6, ip, now_ms() - t);
            None
        }
    }
}

/// Lines [`dns`] said: one for each question, whatever came of it.
static DNS_WITNESS: AtomicU32 = AtomicU32::new(0);

pub fn dns(host: &str) -> Option<[u8; 4]> {
    let got = names::first_v4(host);
    DNS_WITNESS.fetch_add(1, Ordering::Relaxed);
    let Some(s) = resolver().map(core::net::Ipv4Addr::from) else {
        serial_println!("{} dns {} -> NO RESOLVER (no lease, no gateway) ::", P6, host);
        return None;
    };
    let why = match got {
        Ok(ip) => {
            serial_println!("{} dns {} -> A {} (server {}) ::", P6, host, core::net::Ipv4Addr::from(ip), s);
            return Some(ip);
        }
        Err(EINVAL) => "BAD NAME (unencodable)",
        Err(ENOENT) => "NO SUCH NAME",
        Err(ENODATA) => "NO A RECORD",
        Err(ETIMEDOUT) => "NO ANSWER within budget",
        Err(ENETUNREACH) => "NO NETWORK",
        Err(_) => "NOT ASKED (no memory for a socket)",
    };
    serial_println!("{} dns {} -> {} (server {}) ::", P6, host, why, s);
    None
}

/// What call 57 hears.
pub enum Lookup {
    /// No card, no link, or nobody to ask.
    Dark,
    /// There was no socket for it, so nothing was asked (`-EAGAIN`).
    Busy,
    NoAnswer,
    A([u8; 4]),
}

/// As [`dns`], without a line: a program's question is no event of the boot.
pub fn lookup(host: &str) -> Lookup {
    if !wire::nic().is_some_and(|n| (n.link_up)()) {
        return Lookup::Dark;
    }
    match names::first_v4(host) {
        Ok(ip) => Lookup::A(ip),
        Err(ENETUNREACH) => Lookup::Dark,
        Err(ENOMEM | ENFILE) => Lookup::Busy,
        Err(_) => Lookup::NoAnswer,
    }
}

// ---- the tests of QEMU `virt` ----

/// Drive the shared socket surface end-to-end against QEMU user-mode networking (slirp) and emit
/// the scored witnesses. This is the RUNNABLE half of NET6: the Orin has no QEMU model, so a
/// jetson green certifies only that this COMPILES AND LINKS — the behaviour is proven here, on
/// `virt`, over `virtio_net.rs`, through the IDENTICAL shared code an Orin boot runs.
///
/// Five legs, each its own witness line:
///   1. `dns`   — a UDP round-trip through the persistent set (`open`/`bind`/`sendto`/`recvfrom`,
///                exactly the syscall bodies) to the leased resolver.
///   2. `tcp`   — an active open to the slirp gateway's DNS-over-TCP port, a write and a read
///                (`open`/`connect`/`send`/`recv`), i.e. the stream half of the family.
///   3. `ping`  — ICMP to the gateway, which also prints the per-sequence RTT lines.
///   4. `arp`   — the VERB, in the operator's own order (ping, then arp, same address): the table
///                must be warm before the call and the verb must answer from it. SO47's go-red.
///   5. `dns` failure path — the VERB must witness a failure it returns no address for, naming
///                the resolver. SO47's other half was a `dns` that printed nothing at all.
///
/// Every leg is bounded; a silent backend makes them print a FAIL line, never hang.
pub fn fixture() {
    serial_println!(
        "{} fixture: shared socket surface over {} (lease-owner={}) ::",
        P6, nic_name(), LEASE_OWNER
    );
    let Some(gw) = gateway() else {
        serial_println!("{} fixture -> FAIL — no bring-up config (no gateway to talk to) ::", P6);
        return;
    };
    let mut legs = 0u32;
    let mut pass = 0u32;

    // Leg 1 — UDP through the persistent set: the sys_socket/bind/sendto/recvfrom bodies, driven
    // as EL0 drives them. What it measures is the datagram ROUND-TRIP, not the answer's content:
    // an address, NXDOMAIN and SERVFAIL all prove the packet went out and came back.
    legs += 1;
    if udp_echo_leg(gw) {
        pass += 1;
    }

    // Leg 2 — TCP client: connect, send, read.
    legs += 1;
    if tcp_leg(gw) {
        pass += 1;
    }

    // Leg 3 — ICMP, with the per-sequence RTT witnesses.
    legs += 1;
    match ping(gw, 4) {
        Some(o) if o.received > 0 => pass += 1,
        _ => {}
    }

    // Leg 4 — the `arp` VERB, run immediately after the ping, which is exactly the order the
    // operator typed on render14 boot4 (`ping 10.42.0.1` then `arp 10.42.0.1`). SO47's go-red: the
    // table must already hold the gateway BEFORE `arp` is called — that is the learn path the
    // defect was missing — and `arp` must then answer from it. If the learn path stops running,
    // `cached_before` is false and this leg reds even though the verb still resolves off the wire.
    legs += 1;
    let cached_before = kernel::known(gw.into());
    match (arp(gw), cached_before) {
        (Some(m), Some((c, _))) if m == c => {
            pass += 1;
            serial_println!(
                "{} fixture arp: answered from the neighbour table the ping filled -> PASS ::",
                P6
            );
        }
        (Some(_), Some(_)) => serial_println!(
            "{} fixture arp -> FAIL — the verb and the table disagree on the gateway MAC ::",
            P6
        ),
        (Some(_), None) => serial_println!(
            "{} fixture arp -> FAIL — resolved, but the table was EMPTY after a 4/4 ping: the learn path did not run ::",
            P6
        ),
        (None, _) => serial_println!(
            "{} fixture arp -> FAIL — no answer from the table and none from the wire ::",
            P6
        ),
    }

    // Leg 5 — the `dns` VERB on a FAILURE path, because SO47's second half is that a failing `dns`
    // printed NOTHING and the wire could not say whether it failed to parse, to find a resolver,
    // to send or to wait. `a..b` carries an empty label, which `net_dns::build_query` refuses
    // (net_dns.rs:86), so this takes the BAD NAME arm deterministically on every platform and
    // proves the witness fires — WITH the resolver named — on a path that returns no address.
    legs += 1;
    let w0 = DNS_WITNESS.load(Ordering::Relaxed);
    let answered = dns("a..b");
    let emitted = DNS_WITNESS.load(Ordering::Relaxed).wrapping_sub(w0);
    match (answered, emitted) {
        (None, 1) => {
            pass += 1;
            serial_println!(
                "{} fixture dns-failpath: witnesses=1 on a path that returned no address, resolver named -> PASS ::",
                P6
            );
        }
        (None, n) => serial_println!(
            "{} fixture dns-failpath -> FAIL — the failing lookup emitted {} witnesses, not 1 ::",
            P6, n
        ),
        (Some(_), _) => serial_println!(
            "{} fixture dns-failpath -> FAIL — an unencodable name RESOLVED ::",
            P6
        ),
    }

    // The `dns` VERB itself, on the same wire — the shell verb an operator types, exercised here
    // so the boot log carries its witness shape even on a headless run.
    let _ = dns("una.os"); #[cfg(feature = "netring3")] crate::netring3::selftest(); // ARMRESOLVE (B560): with `netring3` armed beside the NIC knob (UNAOS_VNET=1 UNAOS_NETRING3=1), the virt boot also runs `tests net` — `:: ENTROPY:` and `:: RESOLVE:` through the SYS_RESOLVE body, now bound to this lane's resolver — so QEMU `virt` proves the aarch64 verb with nobody typing. Same-line fold, code before the `//`.
    serial_println!(
        "{} fixture: {}/{} legs passed -> {} ::",
        P6, pass, legs,
        if pass == legs { "PASS" } else { "FAIL" }
    );
}

/// Fixture leg 1: a real UDP round-trip on a persistent-set socket, to the leased resolver (slirp
/// answers DNS from 10.0.2.3:53 with no injector and no netdev change). Drives the EXACT
/// functions `sys_socket`/`sys_bind`/`sys_sendto`/`sys_recvfrom` call.
fn udp_echo_leg(gw: [u8; 4]) -> bool {
    let server = resolver().unwrap_or(gw);
    let Some(sid) = open(u64::MAX, false) else {
        serial_println!("{} fixture udp -> FAIL — no free socket slot ::", P6);
        return false;
    };
    let mut q = [0u8; 320];
    let txid = 0x4e36u16;
    let ok = match crate::net_dns::build_query(&mut q, txid, "una.os") {
        Some(qlen) => {
            let bound = bind(sid, 49_252).is_ok();
            let sent = bound
                && sendto(sid, server, crate::net_dns::DNS_PORT, &q[..qlen]).is_ok();
            let mut r = [0u8; 512];
            match (sent, recvfrom(sid, &mut r)) {
                (true, Some((src, sport, n))) => {
                    serial_println!(
                        "{} sock udp round-trip {} bytes from {}.{}.{}.{}:{} -> PASS ::",
                        P6, n, src[0], src[1], src[2], src[3], sport
                    );
                    true
                }
                (true, None) => {
                    serial_println!(
                        "{} sock udp round-trip to {}.{}.{}.{}:{} -> FAIL (no reply in budget) ::",
                        P6, server[0], server[1], server[2], server[3],
                        crate::net_dns::DNS_PORT
                    );
                    false
                }
                (false, _) => {
                    serial_println!("{} sock udp round-trip -> FAIL (bind/send refused) ::", P6);
                    false
                }
            }
        }
        None => {
            serial_println!("{} sock udp round-trip -> FAIL (query build) ::", P6);
            false
        }
    };
    close(sid);
    ok
}

/// Fixture leg 2: the TCP client half — `open`/`connect`/`send`/`recv` against the slirp
/// resolver's DNS-over-TCP port (the one inbound-capable stream service user-mode networking
/// offers without an injector). A byte-stream round-trip is the proof; the answer's content is
/// the resolver's business, not this leg's.
fn tcp_leg(gw: [u8; 4]) -> bool {
    let server = resolver().unwrap_or(gw);
    let Some(sid) = open(u64::MAX, true) else {
        serial_println!("{} fixture tcp -> FAIL — no free socket slot ::", P6);
        return false;
    };
    let mut ok = false;
    match connect(sid, server, crate::net_dns::DNS_PORT) {
        ConnectOutcome::Established => {
            // DNS-over-TCP frames the query with a 2-byte big-endian length prefix.
            let mut q = [0u8; 320];
            if let Some(qlen) = crate::net_dns::build_query(&mut q[2..], 0x4e37, "una.os") {
                q[0] = (qlen >> 8) as u8;
                q[1] = (qlen & 0xff) as u8;
                match send(sid, &q[..qlen + 2]) {
                    Ok(n) => {
                        let mut r = [0u8; 512];
                        match recv(sid, &mut r).unwrap_or(RecvOutcome::Eof) {
                            RecvOutcome::Data(got) => {
                                serial_println!(
                                    "{} sock tcp round-trip {}.{}.{}.{}:{} sent={} recv={} -> PASS ::",
                                    P6, server[0], server[1], server[2], server[3],
                                    crate::net_dns::DNS_PORT, n, got
                                );
                                ok = true;
                            }
                            RecvOutcome::Eof => serial_println!(
                                "{} sock tcp round-trip -> FAIL (peer closed with no data) ::",
                                P6
                            ),
                            RecvOutcome::WouldBlock => serial_println!(
                                "{} sock tcp round-trip -> FAIL (no data in budget) ::",
                                P6
                            ),
                        }
                    }
                    Err(_) => {
                        serial_println!("{} sock tcp round-trip -> FAIL (send refused) ::", P6)
                    }
                }
            }
        }
        ConnectOutcome::InProgress => serial_println!(
            "{} sock tcp connect {}.{}.{}.{}:{} -> FAIL (still SYN-SENT at budget) ::",
            P6, server[0], server[1], server[2], server[3], crate::net_dns::DNS_PORT
        ),
        ConnectOutcome::Refused => serial_println!(
            "{} sock tcp connect {}.{}.{}.{}:{} -> FAIL (refused) ::",
            P6, server[0], server[1], server[2], server[3], crate::net_dns::DNS_PORT
        ),
    }
    close(sid);
    ok
}

/// `tests netclock` idle window and bounds — the x86 NETCLOCK numbers (polls <= 50/s, tx <= 5/s).
const NETCLOCK_WINDOW_MS: i64 = 5_000;
const NETCLOCK_POLLS_MAX: u64 = 50;
const NETCLOCK_TX_MAX: u64 = 5;

/// `tests netclock` on aarch64: 5 s of idle, counting what the stack does on its own. `:: NETCLOCK: polls_per_s=<n> tx_per_s=<n> nic=<name> rx_ok=<n> -> PASS|FAIL ::`.
/// No card / no link: `-> SKIP reason=no-nic|no-link`.
pub fn netclock_selftest() {
    let skip = match wire::nic() {
        None => Some("no-nic"),
        Some(n) if !(n.link_up)() => Some("no-link"),
        _ => None,
    };
    if let Some(why) = skip {
        serial_println!(":: NETCLOCK: polls_per_s=0 tx_per_s=0 nic={} rx_ok=0 -> SKIP reason={} ::", nic_name(), why);
        return;
    }
    let p0 = crate::net_tick::polls();
    let t0 = super::tx_emission_counts().0 as u64;
    let start = now_ms();
    while now_ms() - start < NETCLOCK_WINDOW_MS {
        crate::arch::sched::yield_now();
        core::hint::spin_loop();
    }
    let el = (now_ms() - start).max(1) as u64;
    let polls_ps = (crate::net_tick::polls() - p0) * 1000 / el;
    let tx_ps = (super::tx_emission_counts().0 as u64 - t0) * 1000 / el;
    let ok = polls_ps <= NETCLOCK_POLLS_MAX && tx_ps <= NETCLOCK_TX_MAX;
    serial_println!(
        ":: NETCLOCK: polls_per_s={} tx_per_s={} nic={} rx_ok={} -> {} ::",
        polls_ps, tx_ps, nic_name(), wire::received(), if ok { "PASS" } else { "FAIL" }
    );
}
