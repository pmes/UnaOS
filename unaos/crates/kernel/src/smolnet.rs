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
//! x86_64's old way to the network, on the one stack (`netstack/`): the names calls 40 to 48, the shell and the drivers use, the
//! boot's time and name clients, and the tests of `tests sock`, `netlock`, `sockclose`, `sntp`, `dns` and `netclock`.

use core::net::Ipv4Addr;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::drivers::e1000;
use crate::net_dns::Dns;
use crate::netstack::kernel::{self, Socket};
use crate::netstack::{lease, names, old, wire};

pub use old::{generation as sock_gen, free_row as free_row_sockets, free_task as release_dead, in_use as sock_use, reassign as reassign_owner};
pub use old::{AcceptOutcome, ConnectOutcome, RecvOutcome, Refused, Sock, NSOCK, ROW_MAX, TCP_MAX_CHUNK, UDP_MAX_PAYLOAD};

/// QEMU's gateway, the peer of `tests sock`.
const GATEWAY_IP: [u8; 4] = [10, 0, 2, 2];
/// How long the first caller waits for an address.
const DHCP_WAIT_MS: u64 = 2_000;

/// The stack runs, and the card has asked for an address. False: there is no card.
pub fn init() -> bool {
    static WAITED: AtomicBool = AtomicBool::new(false);
    if wire::mac().is_none() {
        return false;
    }
    crate::netstack::begin();
    if !leased() && !WAITED.swap(true, Ordering::AcqRel) && !lease::wait(DHCP_WAIT_MS) {
        serial_println!(":: SOCK-5: smoltcp dhcpv4 no offer in {} ms: no address yet, the client goes on asking ::", DHCP_WAIT_MS);
    }
    true
}

/// One pass of the main loop: the stack hears of a waiting frame at once.
pub fn service_poll() {
    #[cfg(feature = "wifi")]
    if crate::drivers::mt7925::down_take() {
        lease::again(); // S9WATCH: the link under the lease ended
    }
    if e1000::frame_waits() {
        crate::netstack::ring();
    }
}

/// The first IPv4 address of `host`.
pub fn resolve(host: &str) -> Option<[u8; 4]> {
    match names::first_v4(host) {
        Ok(Dns::Resolved(ip)) => Some(ip),
        _ => None,
    }
}

pub fn leased() -> bool {
    lease::address().is_some()
}

pub fn lease_ip() -> Option<[u8; 4]> {
    lease::address().map(|ip| ip.octets())
}

pub fn lease_secs() -> Option<u32> {
    lease::seconds()
}

/// The lease seconds of a DHCP acknowledgement.
#[cfg(feature = "wifi10")]
pub(crate) fn lease_of(payload: &[u8]) -> Option<u32> {
    lease::times_of(payload)?.0
}

/// The router and the name server; 0.0.0.0 is none.
#[cfg(any(feature = "wifi10", feature = "usbnet"))]
pub fn route_view() -> ([u8; 4], [u8; 4]) {
    let octets = |ip: Option<Ipv4Addr>| ip.map_or([0; 4], |ip| ip.octets());
    (octets(lease::gateway()), octets(lease::name_server()))
}

/// The link was made anew: its lease is asked for again.
#[cfg(feature = "wifi")]
pub fn dhcp_reset() -> bool {
    lease::again()
}

/// The stack's line of `ifconfig`.
pub fn info_line() -> alloc::string::String {
    use alloc::string::ToString;
    let Some((_, _, up)) = e1000::hw_addr() else { return "stack: no card".to_string() };
    let or = |ip: Option<Ipv4Addr>, none: &str| ip.map_or(none.to_string(), |ip| ip.to_string());
    let drops = crate::net_phy::tx_drops();
    alloc::format!(
        "stack: address {}  gw {}  dns {}  link {}  sockets {}  tx dropped: busy {} full {}",
        or(lease::address(), "none"), or(lease::gateway(), "none"), or(lease::name_server(), "none"),
        if up { "UP" } else { "DOWN" }, crate::netstack::sockets(), drops.0, drops.1
    )
}

// ---- calls 40 to 48 ----

pub fn stack_open(owner: usize) -> Option<usize> {
    Sock::open(owner, false).ok()
}
pub fn stack_open_tcp(owner: usize) -> Option<usize> {
    Sock::open(owner, true).ok()
}
pub fn stack_bind(s: impl Into<Sock>, port: u16) -> Result<(), ()> {
    s.into().bind(port)
}
pub fn stack_sendto(s: impl Into<Sock>, ip: [u8; 4], port: u16, data: &[u8]) -> Result<usize, ()> {
    s.into().send_to(ip, port, data)
}
pub fn stack_recvfrom(s: impl Into<Sock>, out: &mut [u8]) -> Option<([u8; 4], u16, usize)> {
    s.into().recv_from(out)
}
pub fn stack_connect(s: impl Into<Sock>, ip: [u8; 4], port: u16) -> ConnectOutcome {
    s.into().connect(ip, port)
}
pub fn stack_send(s: impl Into<Sock>, data: &[u8]) -> Result<usize, bool> {
    s.into().send(data)
}
pub fn stack_recv(s: impl Into<Sock>, out: &mut [u8]) -> RecvOutcome {
    s.into().recv(out).unwrap_or(RecvOutcome::Eof)
}
pub fn stack_listen(s: impl Into<Sock>, port: u16) -> Result<(), ()> {
    s.into().listen(port)
}
pub fn stack_accept(s: impl Into<Sock>) -> AcceptOutcome {
    s.into().accept()
}
pub fn stack_close(sid: usize) {
    Sock::from(sid).close();
}
pub fn close_own(s: Sock) -> bool {
    s.close()
}
pub fn sock_valid(row: usize, sid: usize, generation: u32) -> bool {
    Sock::of(row, sid, generation).valid()
}

// --- the boot connectivity witness (M2), driven one-shot from `net-tick` after `tests sock` ---

/// True once the witness has run (one-shot).
static WITNESS_DONE: AtomicBool = AtomicBool::new(false);
/// `net-tick` passes (5 s each) since `tests sock`: one rung a pass, once the link settled.
static WITNESS_TICKS: AtomicU32 = AtomicU32::new(0);
/// Passes to skip before the witness.
const WITNESS_WARMUP: u32 = 2;

/// One-shot smoltcp connectivity witness: knob-on, ping the gateway ×4 through the mature stack and
/// emit the UNCOUNTED witness line. Called from `e1000::witness_ladder` on `net-tick`. No-op once done / no NIC.
pub fn witness_tick() {
    if WITNESS_DONE.load(Ordering::Relaxed) {
        return;
    }
    if WITNESS_TICKS.fetch_add(1, Ordering::Relaxed) < WITNESS_WARMUP {
        return;
    }
    // Only run once the NIC exists (link state isn't a precondition — smoltcp drives its own ARP).
    if e1000::hw_addr().is_none() {
        return;
    }
    WITNESS_DONE.store(true, Ordering::Relaxed);

    init();
    let recv = kernel::ping(GATEWAY_IP.into(), 4, |_, _| ()).map_or(0, |p| p.received);
    serial_println!(
        ":: SOCK-1: smoltcp icmp echo {} {}/4 replies — witness {} ::",
        e1000::fmt_ip(&GATEWAY_IP),
        recv,
        if recv >= 4 { "OK" } else { "INCOMPLETE" }
    );
}

const DNS_IP: [u8; 4] = [10, 0, 2, 3];
const DNS_PORT: u16 = 53;
/// A minimal DNS A-query for "una.os" (txn id 0x5343 = "SC"). slirp forwards it and
/// returns a datagram (an answer or an error) FROM 10.0.2.3:53 — either proves the
/// round-trip. Emitted verbatim by both the kernel witness and the ring-3 fixture.
const DNS_QUERY: &[u8] = &[
    0x53, 0x43, // txn id
    0x01, 0x00, // flags: RD
    0x00, 0x01, // QDCOUNT = 1
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // AN/NS/AR = 0
    0x03, b'u', b'n', b'a', 0x02, b'o', b's', 0x00, // QNAME "una.os"
    0x00, 0x01, // QTYPE = A
    0x00, 0x01, // QCLASS = IN
];

// --- the boot UDP round-trip witness (M1), driven one-shot from `net-tick` after `tests sock` ---

/// True once the SOCK-2 witness has run (one-shot).
static WITNESS2_DONE: AtomicBool = AtomicBool::new(false);
/// `net-tick` passes (5 s each) since `tests sock`: one rung a pass, once the link settled.
static WITNESS2_TICKS: AtomicU32 = AtomicU32::new(0);
/// Warm up a little past SOCK-1's witness so the two don't contend on the first passes.
const WITNESS2_WARMUP: u32 = 3;

/// One-shot kernel-side UDP round-trip witness (M1): open a UDP socket in the PERSISTENT
/// set, bind an ephemeral port, send a DNS query to slirp's resolver, pump, receive the
/// reply, close, and emit the UNCOUNTED witness line. Proves the persistent interface +
/// SocketSet carry a real datagram round-trip end to end from the kernel. No-op once done
/// / no NIC. Runs on `net-tick`.
pub fn witness_tick2() {
    if WITNESS2_DONE.load(Ordering::Relaxed) {
        return;
    }
    if WITNESS2_TICKS.fetch_add(1, Ordering::Relaxed) < WITNESS2_WARMUP {
        return;
    }
    if e1000::hw_addr().is_none() {
        return;
    }
    WITNESS2_DONE.store(true, Ordering::Relaxed);

    let recvd = udp_dns_roundtrip();
    serial_println!(
        ":: SOCK-2: smoltcp udp dns query {}:{} -> {} bytes back — witness {} ::",
        e1000::fmt_ip(&DNS_IP),
        DNS_PORT,
        recvd.map(|(_, _, n)| n).unwrap_or(0),
        if matches!(recvd, Some((ip, DNS_PORT, n)) if ip == DNS_IP && n >= 4) {
            "OK"
        } else {
            "INCOMPLETE"
        }
    );
}

/// Kernel-side one-shot DNS round-trip over the persistent stack: open → bind → sendto →
/// recvfrom → close. Returns the reply `(src_ip, src_port, len)` or `None`. The `owner`
/// row is `SHARED_ROW`-like kernel ownership (`usize::MAX`), never a live ring-3 slot, so
/// `free_row_sockets` for any real task never touches it; it is closed explicitly here.
fn udp_dns_roundtrip() -> Option<([u8; 4], u16, usize)> {
    let sid = stack_open(usize::MAX)?;
    let _ = stack_bind(sid, 49200);
    let _ = stack_sendto(sid, DNS_IP, DNS_PORT, DNS_QUERY);
    let mut buf = [0u8; 64];
    let r = stack_recvfrom(sid, &mut buf);
    stack_close(sid);
    r
}

// --- the boot TCP round-trip witness (SOCK-3 M1), driven one-shot from `net-tick` after `tests sock` ---

/// True once the SOCK-3 witness has run (one-shot).
static WITNESS3_DONE: AtomicBool = AtomicBool::new(false);
/// `net-tick` passes (5 s each) since `tests sock`: one rung a pass, once the link settled.
static WITNESS3_TICKS: AtomicU32 = AtomicU32::new(0);
/// Warm up past SOCK-2's witness so the boot self-test + the two UDP/ICMP witnesses settle first.
const WITNESS3_WARMUP: u32 = 4;

/// slirp forwards a guest TCP connection to its built-in DNS resolver (10.0.2.3:53) out to the host's
/// resolver over TCP, so a DNS-over-TCP query is a genuine hermetic 3-way-handshake + stream round-trip
/// under the DEFAULT `./arroyo test` slirp backend — the TCP analogue of SOCK-2's UDP-DNS medium, no
/// injector and no netdev change. DNS-over-TCP (RFC 7766) prefixes the 24-byte query with its 2-byte
/// big-endian length. The reply is `[len BE][answer]`, ≥ 2 bytes — either proves the stream round-trip.
const DNS_TCP_QUERY: [u8; 26] = {
    let mut q = [0u8; 26];
    q[0] = 0x00;
    q[1] = 24; // DNS_QUERY length (big-endian u16)
    let mut i = 0;
    while i < 24 {
        q[2 + i] = DNS_QUERY[i];
        i += 1;
    }
    q
};

/// One-shot kernel-side TCP round-trip witness (M1): open a TCP socket in the persistent set,
/// active-open to slirp's resolver over TCP (poll-looping `connect` until ESTABLISHED), send a
/// DNS-over-TCP query, receive the reply, close, and emit the UNCOUNTED witness line. Proves the
/// persistent interface + `SocketSet` carry a real byte-stream round-trip end to end from the kernel.
/// No-op once done / no NIC. Runs on `net-tick`.
pub fn witness_tick3() {
    if WITNESS3_DONE.load(Ordering::Relaxed) {
        return;
    }
    if WITNESS3_TICKS.fetch_add(1, Ordering::Relaxed) < WITNESS3_WARMUP {
        return;
    }
    if e1000::hw_addr().is_none() {
        return;
    }
    WITNESS3_DONE.store(true, Ordering::Relaxed);

    let (established, nbytes) = tcp_dns_roundtrip();
    serial_println!(
        ":: SOCK-3: smoltcp tcp connect {}:{} {}, {} bytes back — witness {} ::",
        e1000::fmt_ip(&DNS_IP),
        DNS_PORT,
        if established { "established" } else { "REFUSED" },
        nbytes,
        if established && nbytes > 0 { "OK" } else { "INCOMPLETE" }
    );
}

/// Kernel-side one-shot TCP round-trip over the persistent stack: open → connect (poll) → send →
/// recv → close. Returns `(established, bytes_received)`. The `owner` row is kernel ownership
/// (`usize::MAX`), never a live ring-3 slot, so `free_row_sockets` for a real task never touches it;
/// it is closed explicitly here.
fn tcp_dns_roundtrip() -> (bool, usize) {
    let Some(sid) = stack_open_tcp(usize::MAX) else {
        return (false, 0);
    };
    // Poll-loop the non-blocking connect until ESTABLISHED (each call pumps a bounded chunk).
    let mut established = false;
    for _ in 0..8 {
        match stack_connect(sid, DNS_IP, DNS_PORT) {
            ConnectOutcome::Established => {
                established = true;
                break;
            }
            ConnectOutcome::InProgress => continue,
            ConnectOutcome::Refused => break,
        }
    }
    if !established {
        stack_close(sid);
        return (false, 0);
    }
    let _ = stack_send(sid, &DNS_TCP_QUERY);
    let mut buf = [0u8; 64];
    let n = match stack_recv(sid, &mut buf) {
        RecvOutcome::Data(n) => n,
        _ => 0,
    };
    stack_close(sid);
    (true, n)
}

// --- the TCP SERVER witness (SOCK-6/7 M2), driven STATEFUL from `net-tick` ---
//
// Unlike SOCK-1..3/5 (one-shot, guest-INITIATED round-trips hermetic under slirp), a server witness
// needs a peer to connect INTO the guest — which slirp's NAT will not do. The witness therefore ARMS a
// PERSISTENT listener and stays LISTENING across its passes, awaiting `scripts/net-inject.py`'s
// gateway-side active-opens under `UNAOS_NET=socket`. Under the default (hermetic) slirp backend no peer
// ever connects, so it prints the honest SOCK-6 + SOCK-7 `witness PENDING` notes once and keeps listening
// cheaply (light per-pass pump) — the mission stays green.
//
// SOCK-7 extends the SOCK-6 witness into a TWO-accept machine on ONE persistent listener:
//   * the FIRST inbound connection is accepted + echoed and latches the SOCK-6 `witness OK` line
//     (basic listen/accept still works — the regression);
//   * the listener SURVIVES the accept (the SOCK-7 point), so the SECOND inbound connection to the SAME
//     port is accepted + echoed on the SAME persistent listener and latches the SOCK-7 `witness OK` line.
// The injector's `sock7` verb drives exactly these two sequential connections. Each accept PEELS a fresh
// connection socket-id; the listener socket-id is constant across both.

/// SOCK-6/7 listen port for the server witness (avoids the hand-rolled stack's ports: 7 echo, 7777/7778
/// self-test, 9998/9999 UDP, 53 DNS). `net-inject.py` active-opens here.
pub const SOCK6_LISTEN_PORT: u16 = 8080;
/// Witness state: 0 = idle (arm the persistent listener); 1 = listening for connection #1 (poll accept);
/// 2 = serving #1 (await its probe, echo, latch SOCK-6 OK); 3 = listening for connection #2 on the SAME
/// persistent listener; 4 = serving #2 (echo, latch SOCK-7 OK); 5 = done.
static WITNESS6_STATE: AtomicU32 = AtomicU32::new(0);
/// `net-tick` passes since `tests sock` — past SOCK-3's witness before arming.
static WITNESS6_TICKS: AtomicU32 = AtomicU32::new(0);
/// The PERSISTENT listening socket-id, stored between passes (the socket lives in the persistent set,
/// owned by the kernel `usize::MAX` row so no ring-3 teardown frees it). Constant across both accepts —
/// the SOCK-7 point. `usize::MAX` = none armed yet.
static WITNESS6_SID: AtomicUsize = AtomicUsize::new(usize::MAX);
/// The PEELED connection socket-id currently being served (set by each accept). `usize::MAX` = none.
static WITNESS7_CONN: AtomicUsize = AtomicUsize::new(usize::MAX);
/// The one-shot PENDING notes print exactly once even though the machine may RE-ARM across a
/// frame-stealing-lost attempt (the two RX drains — hand-rolled `poll()` and the smolnet pump — race
/// for inbound frames; a lost handshake/probe just re-arms and retries rather than latching INCOMPLETE).
static WITNESS6_PENDING_SHOWN: AtomicBool = AtomicBool::new(false);
/// Warm up past SOCK-3's witness so the boot self-test + the ICMP/UDP/TCP witnesses settle.
const WITNESS6_WARMUP: u32 = 5;

/// The SOCK-6/7 listener is armed and not yet done.
pub fn witness6_open() -> bool {
    matches!(WITNESS6_STATE.load(Ordering::Relaxed), 1..=4)
}

/// SOCK-6/7 server witness (M2), STATEFUL across `net-tick` passes: arm a PERSISTENT TCP LISTENER on
/// `SOCK6_LISTEN_PORT`, accept + echo a FIRST inbound connection (SOCK-6 OK), then — the listener having
/// survived — accept + echo a SECOND inbound connection on the SAME listener (SOCK-7 OK). Proves the
/// persistent listen/accept seam carries repeated inbound connections. On an e1000 it listens
/// for one second of each pass (`e1000::witness_ladder`). No-op once both served / no NIC.
/// The ring-3 `sys_listen`/`sys_accept` syscalls wrap this exact seam.
pub fn witness_tick6() {
    let state = WITNESS6_STATE.load(Ordering::Relaxed);
    if state == 5 {
        return; // both connections were accepted + echoed and the SOCK-7 witness latched
    }
    if WITNESS6_TICKS.fetch_add(1, Ordering::Relaxed) < WITNESS6_WARMUP {
        return;
    }
    if e1000::hw_addr().is_none() {
        return;
    }

    if state == 0 {
        // Arm the persistent listener. Kernel ownership (`usize::MAX`) — never a ring-3 slot, so
        // `free_row_sockets` for a real task never frees it; it is closed explicitly below on teardown.
        let Some(sid) = stack_open_tcp(usize::MAX) else {
            return; // no free slot / no NIC yet — retry next pass
        };
        if stack_listen(sid, SOCK6_LISTEN_PORT).is_err() {
            stack_close(sid);
            return;
        }
        WITNESS6_SID.store(sid, Ordering::Relaxed);
        WITNESS6_STATE.store(1, Ordering::Relaxed);
        // Announce the armed persistent listener exactly once (re-arms after a lost attempt stay quiet).
        if !WITNESS6_PENDING_SHOWN.swap(true, Ordering::Relaxed) {
            serial_println!(
                ":: SOCK-6: smoltcp tcp listen :{} armed — awaiting inbound connect (UNAOS_NET=socket injector) — witness PENDING ::",
                SOCK6_LISTEN_PORT
            );
            serial_println!(
                ":: SOCK-7: persistent listener :{} armed — awaiting a SECOND inbound connect (survives accept) — witness PENDING ::",
                SOCK6_LISTEN_PORT
            );
        }
        return;
    }

    let lsid = WITNESS6_SID.load(Ordering::Relaxed);

    // States 1 & 3: LISTENING — poll accept on the persistent listener (a light bounded pump per pass;
    // the injector re-drives). Each accept peels a fresh connection socket-id; the listener survives.
    if state == 1 || state == 3 {
        match stack_accept(lsid) {
            AcceptOutcome::Connected(conn_sid) => {
                // A peer completed the handshake — remember the peeled connection + advance to SERVING.
                // Do NOT recv here: the probe may not have landed yet, so serving gets its own passes.
                WITNESS7_CONN.store(conn_sid, Ordering::Relaxed);
                WITNESS6_STATE.store(if state == 1 { 2 } else { 4 }, Ordering::Relaxed);
            }
            AcceptOutcome::Pending | AcceptOutcome::NoSocket(_) => { /* still listening — poll again next pass */ }
            AcceptOutcome::NotListening => {
                // The listener vanished / never armed — re-arm from scratch on the next pass.
                stack_close(lsid);
                WITNESS6_SID.store(usize::MAX, Ordering::Relaxed);
                WITNESS6_STATE.store(0, Ordering::Relaxed);
            }
        }
        return;
    }

    // States 2 & 4: SERVING — the peeled connection is ESTABLISHED; wait (across passes) for the peer's
    // probe, echo it, close the CONNECTION (never the persistent listener), and latch the OK line. A clean
    // EOF before any probe means the peer closed early — drop the connection and go back to listening.
    let conn = WITNESS7_CONN.load(Ordering::Relaxed);
    let mut buf = [0u8; 64];
    match stack_recv(conn, &mut buf) {
        RecvOutcome::Data(n) => {
            let sent = stack_send(conn, &buf[..n]).unwrap_or(0);
            stack_close(conn); // close the CONNECTION; the listener `lsid` stays armed (persistent)
            WITNESS7_CONN.store(usize::MAX, Ordering::Relaxed);
            if state == 2 {
                WITNESS6_STATE.store(3, Ordering::Relaxed); // first accept done — listen for the second
                serial_println!(
                    ":: SOCK-6: smoltcp tcp accept :{} — received {} bytes, echoed {} back — witness {} ::",
                    SOCK6_LISTEN_PORT, n, sent,
                    if sent == n { "OK" } else { "INCOMPLETE" }
                );
            } else {
                WITNESS6_STATE.store(5, Ordering::Relaxed); // second accept done — latch SOCK-7 OK
                serial_println!(
                    ":: SOCK-7: smoltcp tcp accept :{} #2 — received {} bytes, echoed {} back on a PERSISTENT listener (second inbound connection accepted after the first was consumed) — witness {} ::",
                    SOCK6_LISTEN_PORT, n, sent,
                    if sent == n { "OK" } else { "INCOMPLETE" }
                );
            }
        }
        RecvOutcome::WouldBlock => { /* connected, no probe yet — retry recv next pass */ }
        RecvOutcome::Eof => {
            // The peer closed before sending a probe (a lost/aborted attempt) — drop the connection and
            // go back to LISTENING on the persistent listener, rather than latch a false INCOMPLETE.
            stack_close(conn);
            WITNESS7_CONN.store(usize::MAX, Ordering::Relaxed);
            WITNESS6_STATE.store(if state == 2 { 1 } else { 3 }, Ordering::Relaxed);
        }
    }
}


/// Ask `server` for the time, once, and set the clock by its answer. A random number goes with the question and comes back with
/// the answer (RFC 4330 §5): a datagram that answers another question, or none, never sets the clock.
pub fn sntp_sync_once(server: [u8; 4]) -> Option<(u64, u8)> {
    use crate::net_sntp::{build_request, NTP_PORT, SNTP_LEN};
    const ANSWER_MS: u64 = 2_000;
    let mut req = [0u8; SNTP_LEN];
    build_request(&mut req);
    crate::rand::drbg_fill(&mut req[40..48]);
    req[40] |= 1; // never the empty stamp of a server that copies nothing
    let (s, to) = (Socket::datagram().ok()?, (server, NTP_PORT).into());
    s.send_to(to, &req).ok()?;
    let end = crate::arch::ms() + ANSWER_MS;
    loop {
        let (from, b) = s.recv_from(end.saturating_sub(crate::arch::ms()))?;
        if from == to && b.len() >= SNTP_LEN && b[24..32] == req[40..48] {
            return sntp_apply(&b, &mut crate::clock::LiveClock);
        }
    }
}

/// CONSOLEFIX M1 (B365): THE path from an SNTP datagram to a clock. Parses with the shared
/// `crate::net_sntp` parser and, on a usable reply only, plants `(unix, mono, Sntp{stratum})` on `sink`,
/// capturing the monotonic tick "in the same breath" (the CLOCK-1 seam). KoD / malformed / short plant
/// nothing. The live client passes `clock::LiveClock`; `sntp_x86_gate` passes a `clock::FixtureClock`,
/// so the fixture runs the live code and never touches the live anchor.
pub fn sntp_apply(pkt: &[u8], sink: &mut dyn crate::clock::AnchorSink) -> Option<(u64, u8)> {
    match crate::net_sntp::parse(pkt) {
        crate::net_sntp::Sntp::Ok { unix_secs, stratum } => {
            let mono = crate::clock::mono_ticks().unwrap_or(0);
            sink.plant(unix_secs, mono, crate::clock::ClockSource::Sntp { stratum });
            Some((unix_secs, stratum))
        }
        _ => None,
    }
}

/// True once the SNTP-X86 boot witness has run (one-shot).
static WITNESS_SNTP_DONE: AtomicBool = AtomicBool::new(false);
/// service_net call counter — settle well past the SOCK-1..6 witnesses (and the boot DHCP) before syncing.
static WITNESS_SNTP_TICKS: AtomicU32 = AtomicU32::new(0);
/// Warm up past SOCK-6's witness (WARMUP 56) so the boot self-test, the ICMP/UDP/TCP/server witnesses, and
/// the SOCK-5 DHCP lease all settle — the SNTP client then targets the leased router if DHCP replaced it.
const WITNESS_SNTP_WARMUP: u32 = 2; // SNTPDRV M3: was 72 service_net passes; now counts 5 s clock ticks (net_tick::service_tick), so ~10 s of settle

/// SNTP-X86 boot witness: knob-on, one-shot — sync the shared clock from the live gateway over SNTP and
/// emit the witness line. Runs on the BSP main loop from `service_net`, AFTER the NET_DEVICE guard drops
/// (the pump re-locks NET_DEVICE per ring op). Hermetically the gateway is silent, so this prints the
/// honest `no reply` note once; on real hardware with an NTP-answering router it anchors `time` for real.
/// No-op once done / no NIC.
pub fn witness_tick_sntp() {
    if WITNESS_SNTP_DONE.load(Ordering::Relaxed) {
        return;
    }
    if WITNESS_SNTP_TICKS.fetch_add(1, Ordering::Relaxed) < WITNESS_SNTP_WARMUP {
        return;
    }
    if e1000::hw_addr().is_none() {
        return;
    }
    WITNESS_SNTP_DONE.store(true, Ordering::Relaxed);

    // SOCK-8: prefer a resolved `pool.ntp.org` when DNS is available; fall back to the live gateway if the
    // resolve fails (no lease DNS / no reply). Either way the target is an honest, reachable-or-not IP the
    // witness prints. Under hermetic slirp the resolve may actually succeed (10.0.2.3 forwards to the host),
    // but the SNTP leg then still needs an NTP-answering server on that address to anchor `time`.
    // USBNET4 M3: never a hardcoded 10.0.2.2 on a metal that has no lease. Targets: pool.ntp.org via DNS
    // (only with a lease), then the leased router; no lease -> `none`, no query.
    let mut from = "none";
    let mut server = [0u8; 4];
    if leased() {
        match resolve(SNTP_POOL_HOST) {
            Some(ip) => { server = ip; from = "dns"; }
            None => { server = lease::gateway().map_or([0; 4], |ip| ip.octets()); from = "lease"; }
        }
    }
    static NONE_SAID: AtomicBool = AtomicBool::new(false);
    if from != "none" || !NONE_SAID.swap(true, Ordering::Relaxed) {
        serial_println!("[sntp] target={} from={}", e1000::fmt_ip(&server), from);
    }
    if server == [0; 4] {
        WITNESS_SNTP_DONE.store(false, Ordering::Relaxed); // retry on a later tick once a lease lands
        return;
    }
    match sntp_sync_once(server) {
        Some((unix, stratum)) => {
            let mut iso = [0u8; 24];
            let n = crate::clock::render_iso8601(unix, &mut iso);
            let iso_str = core::str::from_utf8(&iso[..n]).unwrap_or("????");
            serial_println!(
                ":: SMOLNET: [sntp] {} -> {} (stratum {}) ::",
                e1000::fmt_ip(&server),
                iso_str,
                stratum
            );
        }
        None => {
            serial_println!(
                ":: SMOLNET: [sntp] {} no reply — clock unsynced (gateway answers no NTP under hermetic slirp; needs a real NTP server) ::",
                e1000::fmt_ip(&server)
            );
        }
    }
}

// --- SNTP-X86 deterministic gate (witness-feature): the parser + clock-anchor path, canned + hermetic ---

/// The injected wall-clock instant the SNTP gate scripts: 2026-07-22T15:30:45Z. Mirrors pi/genet's NET16
/// fixture so the two arches assert the SAME round-trip anchor. `INJ_UNIX` is its UTC Unix second;
/// `INJ_ISO` the string `crate::clock::render_iso8601` must reproduce from it.
#[cfg(feature = "witness")]
const INJ_UNIX: u64 = 1_784_734_245;
#[cfg(feature = "witness")]
const INJ_ISO: &str = "2026-07-22T15:30:45Z";

/// SNTP-X86 deterministic gate (armed by the `witness` battery feature): drive canned SNTP datagrams
/// through the shared `crate::net_sntp` parser and the `crate::clock` anchor path, asserting each outcome,
/// with NO NIC or network required — so `./arroyo test` proves x86 SNTP correctness in any environment.
/// Prints the self-checking `:: SNTP-X86-GATE: ... PASS [w=0x..] ::` line the x86 battery asserts.
/// Bitmask `w`: 0x01 well-formed reply parses to the exact Unix second AND renders to `INJ_ISO`; 0x02 a
/// short (<48 B) datagram is rejected; 0x04 stratum 0 surfaces as Kiss-o'-Death; 0x08 an LI=3 alarm reply
/// is rejected; 0x10 a live parse anchors `crate::clock` as `Sntp{stratum}` and the anchored ISO is
/// exactly `INJ_ISO`.
#[cfg(feature = "witness")]
pub fn sntp_x86_gate() {
    use crate::net_sntp::{self, Sntp};
    let mut w: u32 = 0;

    // 0x01 — well-formed reply: exact Unix second + ISO round-trip.
    let good = net_sntp::build_reply(INJ_UNIX, 0, 4, 4, 2);
    let parse_ok = match net_sntp::parse(&good) {
        Sntp::Ok { unix_secs, stratum } => {
            let mut iso = [0u8; 24];
            let n = crate::clock::render_iso8601(unix_secs, &mut iso);
            unix_secs == INJ_UNIX
                && stratum == 2
                && core::str::from_utf8(&iso[..n]) == Ok(INJ_ISO)
        }
        _ => false,
    };
    if parse_ok {
        w |= 0x01;
    }
    serial_println!(
        ":: [sntp-x86] parse well-formed => {} ::",
        if parse_ok { "resolved+ISO PASS" } else { "FAIL" }
    );

    // 0x02 — reject a short packet.
    let rej_short = matches!(net_sntp::parse(&good[..40]), Sntp::Malformed);
    if rej_short {
        w |= 0x02;
    }
    serial_println!(
        ":: [sntp-x86] reject short packet => {} ::",
        if rej_short { "malformed PASS" } else { "FAIL" }
    );

    // 0x04 — surface stratum-0 Kiss-o'-Death.
    let kod = net_sntp::build_reply(INJ_UNIX, 0, 4, 4, 0);
    let is_kod = matches!(net_sntp::parse(&kod), Sntp::KissOfDeath);
    if is_kod {
        w |= 0x04;
    }
    serial_println!(
        ":: [sntp-x86] surface KoD (stratum 0) => {} ::",
        if is_kod { "KoD PASS" } else { "FAIL" }
    );

    // 0x08 — reject an LI=3 alarm reply.
    let alarm = net_sntp::build_reply(INJ_UNIX, 3, 4, 4, 2);
    let rej_alarm = matches!(net_sntp::parse(&alarm), Sntp::Malformed);
    if rej_alarm {
        w |= 0x08;
    }
    serial_println!(
        ":: [sntp-x86] reject LI=3 alarm => {} ::",
        if rej_alarm { "malformed PASS" } else { "FAIL" }
    );

    // 0x10 — the anchor path, on a FIXTURE clock (CONSOLEFIX M1, B365). Flight 22: this leg planted its canned
    // July-22 value on the LIVE anchor; the RTC had anchored first, so the old cleanup left the canned value
    // standing for the rest of the boot (stamps 05:13 -> 15:30, the bar "wed 22 jul"). It now plants a
    // `clock::FixtureClock` through `sntp_apply` — the function the live client calls — and asserts the
    // deterministic (non-extrapolated) anchor renders exactly INJ_ISO and is tagged Sntp{2}.
    // 0x20 — the live clock did not move: `raw_anchor` before == after (source and base second).
    let before = crate::clock::raw_anchor();
    let mut fixture = crate::clock::FixtureClock::new();
    let set_ok = match sntp_apply(&good, &mut fixture) {
        Some((unix_secs, 2)) if unix_secs == INJ_UNIX => match fixture.raw_anchor() {
            Some((anchor_unix, crate::clock::ClockSource::Sntp { stratum: 2 })) => {
                let mut iso = [0u8; 24];
                let n = crate::clock::render_iso8601(anchor_unix, &mut iso);
                core::str::from_utf8(&iso[..n]) == Ok(INJ_ISO) && fixture.unix_now().is_some()
            }
            _ => false,
        },
        _ => false,
    };
    // A KoD datagram must plant nothing, on the fixture either.
    let mut kod_clock = crate::clock::FixtureClock::new();
    let kod_inert = sntp_apply(&kod, &mut kod_clock).is_none() && kod_clock.raw_anchor().is_none();
    fixture.clear();
    if set_ok && kod_inert {
        w |= 0x10;
    }
    serial_println!(
        ":: [sntp-x86] canned reply anchors the FIXTURE clock => {} ::",
        if set_ok && kod_inert { "2026-07-22T15:30:45Z PASS" } else { "FAIL" }
    );
    let after = crate::clock::raw_anchor();
    let untouched = before == after;
    if untouched {
        w |= 0x20;
    }
    let src = after.map(|(_, s)| crate::clock::source_word(s)).unwrap_or("unset");
    match (before, after) {
        (Some((b, _)), Some((a, _))) => serial_println!(":: [sntp-x86] live clock untouched source={} before={} after={} => {} ::", src, b, a, if untouched { "PASS" } else { "FAIL" }),
        (None, None) => serial_println!(":: [sntp-x86] live clock untouched source=unset before=none after=none => PASS ::"),
        _ => serial_println!(":: [sntp-x86] live clock untouched source={} before={} after={} => FAIL ::", src, before.is_some() as u8, after.is_some() as u8),
    }

    let pass = w == 0x3f;
    serial_println!(
        ":: SNTP-X86-GATE: x86 sntp client battery {} [w=0x{:x}] (parse-ok+iso|reject-short|kod|reject-alarm|fixture-clock|live-untouched) -> {} ::",
        if pass { "PASS" } else { "FAIL" },
        w,
        if pass { "PASS" } else { "FAIL" }
    );
}

/// The host the SNTP client resolves for its time source (RFC-standard NTP pool name).
const SNTP_POOL_HOST: &str = "pool.ntp.org";
/// The transaction id of the gate's canned datagrams (a lookup draws its own). ASCII "SD" (Sock-Dns).
#[cfg(feature = "witness")]
const DNS_TXID: u16 = 0x5344;


/// True once the SOCK-8 boot DNS witness has run (one-shot).
static WITNESS_DNS_DONE: AtomicBool = AtomicBool::new(false);
/// `net-tick` passes (5 s each) since `tests sock` — settle past the SOCK-5 DHCP lease, so `dns_server()` sees the leased DNS.
static WITNESS_DNS_TICKS: AtomicU32 = AtomicU32::new(0);
const WITNESS_DNS_WARMUP: u32 = 6;

/// SOCK-8 boot DNS witness: knob-on, one-shot — resolve `pool.ntp.org` through the shared DNS client and
/// emit the witness line. Runs on `net-tick` (`e1000::witness_ladder`), never in the usb-pump loop: the
/// lookup sleeps up to 2 s. Under hermetic slirp the resolve may SUCCEED (10.0.2.3
/// forwards to the host resolver) — captured as the live-resolve witness; if it times out, the honest
/// `no answer` line prints instead. Either way the mission stays green. No-op once done / no NIC.
pub fn witness_tick_dns() {
    if WITNESS_DNS_DONE.load(Ordering::Relaxed) {
        return;
    }
    if WITNESS_DNS_TICKS.fetch_add(1, Ordering::Relaxed) < WITNESS_DNS_WARMUP {
        return;
    }
    if e1000::hw_addr().is_none() {
        return;
    }
    WITNESS_DNS_DONE.store(true, Ordering::Relaxed);

    let server = lease::name_server().map_or([0; 4], |ip| ip.octets());
    match resolve(SNTP_POOL_HOST) {
        Some(ip) => serial_println!(
            ":: SMOLNET: [dns] {} -> {} (via {}) ::",
            SNTP_POOL_HOST,
            e1000::fmt_ip(&ip),
            e1000::fmt_ip(&server)
        ),
        None => serial_println!(
            ":: SMOLNET: [dns] {} no answer (via {}) — resolver reachable only where the nameserver replies ::",
            SNTP_POOL_HOST,
            e1000::fmt_ip(&server)
        ),
    }
}

// --- SOCK-8 deterministic gate (witness-feature): the DNS parser, canned + hermetic ---

/// SOCK-8 deterministic gate (armed by the `witness` battery feature): drive canned DNS datagrams through
/// the shared `crate::net_dns` parser, asserting each outcome, with NO NIC or network required — so
/// `./arroyo test` proves x86 DNS parsing correctness in any environment. Prints the self-checking
/// `:: DNS-X86-GATE: ... PASS [w=0x..] ::` line the x86 battery asserts. Bitmask `w`: 0x01 a well-formed A
/// reply (with the universal compression pointer in the answer name, NEVER dereferenced) parses to the
/// exact address; 0x02 a truncated reply (RR cut short) is rejected as `Malformed`; 0x04 a compression LOOP
/// (a QNAME that is a self-pointer) is rejected WITHOUT hanging (loop-immune by construction); 0x08 a
/// non-zero RCODE (NXDOMAIN=3) surfaces as `ServerErr(3)`.
#[cfg(feature = "witness")]
pub fn dns_x86_gate() {
    use crate::net_dns::{self, Dns};
    let mut w: u32 = 0;

    // 0x01 — well-formed A reply parses to the exact address. The answer name is a compression pointer
    // (0xc0 0x0c) exactly as a real resolver emits — `parse_a` accepts it as a name terminator without
    // dereferencing it, and still extracts the A RDATA.
    let mut good = [0u8; 512];
    let gp = net_dns::build_a_reply(&mut good, DNS_TXID, "example.com", [93, 184, 216, 34], 0, 1)
        .unwrap_or(0);
    let parse_ok = matches!(net_dns::parse_a(&good[..gp], DNS_TXID), Dns::Resolved([93, 184, 216, 34]));
    if parse_ok {
        w |= 0x01;
    }
    serial_println!(
        ":: [dns-x86] parse well-formed A => {} ::",
        if parse_ok { "93.184.216.34 PASS" } else { "FAIL" }
    );

    // 0x02 — a truncated reply (the answer RR cut off mid-header) is rejected. Chop the well-formed reply
    // to just past the question so the single claimed answer's fixed header runs off the end.
    let trunc_len = gp.saturating_sub(8); // drop the last 8 bytes of the 16-byte answer RR
    let rej_trunc = matches!(net_dns::parse_a(&good[..trunc_len], DNS_TXID), Dns::Malformed);
    if rej_trunc {
        w |= 0x02;
    }
    serial_println!(
        ":: [dns-x86] reject truncated answer => {} ::",
        if rej_trunc { "malformed PASS" } else { "FAIL" }
    );

    // 0x04 — a compression LOOP is rejected without hanging. The QNAME at offset 12 is a self-referential
    // pointer (0xc0 0x0c → points at itself); `skip_name` treats it as a two-byte terminator and does NOT
    // follow it (loop-immune by construction), so the walk terminates — and because the claimed single
    // answer is absent, the parse is rejected as Malformed rather than looping forever.
    let loop_pkt: [u8; 18] = [
        0x53, 0x44, // txid = DNS_TXID
        0x81, 0x80, // QR=1 RD=1 RA=1, rcode 0
        0x00, 0x01, // QDCOUNT = 1
        0x00, 0x01, // ANCOUNT = 1 (claimed, but absent)
        0x00, 0x00, 0x00, 0x00, // NS/AR = 0
        0xc0, 0x0c, // QNAME = pointer to offset 12 (itself) — a compression loop
        0x00, 0x01, // QTYPE A
        0x00, 0x01, // QCLASS IN
    ];
    let rej_loop = matches!(net_dns::parse_a(&loop_pkt, DNS_TXID), Dns::Malformed);
    if rej_loop {
        w |= 0x04;
    }
    serial_println!(
        ":: [dns-x86] reject compression loop (no hang) => {} ::",
        if rej_loop { "malformed PASS" } else { "FAIL" }
    );

    // 0x08 — a non-zero RCODE surfaces as ServerErr. Build an NXDOMAIN (rcode 3), zero answers.
    let mut nx = [0u8; 64];
    let np = net_dns::build_a_reply(&mut nx, DNS_TXID, "nope.example", [0, 0, 0, 0], 3, 0).unwrap_or(0);
    let is_nx = matches!(net_dns::parse_a(&nx[..np], DNS_TXID), Dns::ServerErr(3));
    if is_nx {
        w |= 0x08;
    }
    serial_println!(
        ":: [dns-x86] surface NXDOMAIN (rcode 3) => {} ::",
        if is_nx { "ServerErr(3) PASS" } else { "FAIL" }
    );

    let pass = w == 0x0f;
    serial_println!(
        ":: DNS-X86-GATE: x86 dns client battery {} [w=0x{:x}] (parse-A|reject-truncated|reject-loop|rcode) ::",
        if pass { "PASS" } else { "FAIL" },
        w
    );
}

/// SNTPDRV M1: true once the SNTP-X86 one-shot has run to its verdict (`net_tick` witnesses on it).
pub fn sntp_done() -> bool {
    WITNESS_SNTP_DONE.load(Ordering::Relaxed)
}

/// The USB link has a DHCP client of its own (`usbnet`'s tap), and one asks: its lease is the stack's.
#[cfg(feature = "usbnet")]
pub fn dhcp_link_tick() {
    use crate::drivers::xhci::usbnet;
    static ONE: AtomicBool = AtomicBool::new(false);
    if let Some((ip, mask, gw, dns)) = usbnet::lease_pending() {
        let some = |ip: [u8; 4]| (ip != [0; 4]).then(|| Ipv4Addr::from(ip));
        let prefix = match u32::from_be_bytes(mask).count_ones() {
            0 => 24,
            n => n as u8,
        };
        if leased() {
            usbnet::lease_applied();
            serial_println!("[dhcp] lease ip={} -> not applied (the stack already holds a lease)", Ipv4Addr::from(ip));
        } else if lease::given(wire::Config { ip: ip.into(), prefix, gw: some(gw), dns: some(dns) }) {
            usbnet::lease_applied();
            serial_println!("[dhcp] lease applied ip={}/{} client=net smoltcp-dhcp=removed", Ipv4Addr::from(ip), prefix);
        }
        return; // no card yet: it waits for the next tick
    }
    let up = usbnet::is_up() && (usbnet::kind() != usbnet::KIND_AX88179 || usbnet::link_up());
    if leased() || e1000::nic_present() || !up || ONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let had = lease::other_client();
    serial_println!("[dhcp] link client=net (usbnet tap) smoltcp-dhcp={} -> one client", if had { "removed" } else { "absent" });
}

// =============================================================================
// NETCLOCK (B335) M5: `tests netclock` — the idle clock on a live USB link, measured.
// =============================================================================

/// Idle bounds (per second, over the 5 s window) and the stack-side loan hold bound.
#[cfg(feature = "usbnet")]
const NETCLOCK_POLLS_MAX: u64 = 50;
#[cfg(feature = "usbnet")]
const NETCLOCK_TX_MAX: u64 = 5;
#[cfg(feature = "usbnet")]
const NETCLOCK_LOAN_MAX_US: u64 = 500;
#[cfg(feature = "usbnet")]
const NETCLOCK_WINDOW_MS: u64 = 5_000;

/// `tests netclock`: 5 s of idle on a live USB link. The shell holds the main loop while a fixture runs, so
/// the fixture runs the main loop's two net calls itself — the xHCI pass (`usbnet::main_pass`: event drain,
/// FTDI drain, the full `service_usbnet`) and `service_poll` — and counts what the stack does on its own:
/// `polls_per_s` (every `iface.poll`), `tx_per_s` (bulk-OUT completions), `loan_held_max_us` (the longest
/// stack-side controller hold, `usbnet::drive`), `rx_ok` (frames received this boot).
/// `:: NETCLOCK: polls_per_s=<n> tx_per_s=<n> loan_held_max_us=<n> rx_ok=<n> -> PASS|FAIL ::`, PASS at
/// polls <= 50/s, tx <= 5/s, loan <= 500 us. No dongle / no PHY link / an e1000 link -> SKIP with the reason.
#[cfg(feature = "usbnet")]
pub fn netclock_selftest() {
    use crate::drivers::xhci::usbnet;
    let skip = if e1000::nic_present() {
        Some("e1000-link")
    } else if !usbnet::is_up() {
        Some("no-dongle")
    } else if usbnet::kind() == usbnet::KIND_AX88179 && !usbnet::link_up() {
        Some("no-link")
    } else {
        None
    };
    if let Some(why) = skip {
        serial_println!(":: NETCLOCK: polls_per_s=0 tx_per_s=0 loan_held_max_us=0 rx_ok={} -> SKIP reason={} ::", usbnet::rx_ok(), why);
        return;
    }
    crate::netstack::begin();
    // CONSOLEFIX M1 (B365): flight 22 PASSed this on a stack that never got a lease (`SOCK-5: dhcpv4 no offer —
    // static fallback stands 10.0.2.15/24`, `[sntp] target=0.0.0.0 from=none`). The poll budget of a stack with
    // no lease says nothing about time arriving: no lease, an honest SKIP.
    if !leased() {
        serial_println!(":: NETCLOCK: polls_per_s=0 tx_per_s=0 loan_held_max_us=0 rx_ok={} lease=none clock={} -> SKIP reason=no-lease ::", usbnet::rx_ok(), crate::clock::source_word(crate::clock::source()));
        return;
    }
    let p0 = crate::net_tick::polls();
    let t0 = usbnet::tx_frames();
    usbnet::loan_reset();
    let start = crate::arch::ms();
    while crate::arch::ms() - start < NETCLOCK_WINDOW_MS {
        usbnet::main_pass();
        service_poll();
        for _ in 0..256 {
            core::hint::spin_loop();
        }
    }
    let el = (crate::arch::ms() - start).max(1);
    let polls_ps = (crate::net_tick::polls() - p0) * 1000 / el;
    let tx_ps = (usbnet::tx_frames() - t0) * 1000 / el;
    let loan = usbnet::loan_held_max_us();
    let ok = polls_ps <= NETCLOCK_POLLS_MAX && tx_ps <= NETCLOCK_TX_MAX && loan <= NETCLOCK_LOAN_MAX_US;
    serial_println!(
        ":: NETCLOCK: polls_per_s={} tx_per_s={} loan_held_max_us={} rx_ok={} lease=yes gw={} dns={} clock={} -> {} ::",
        polls_ps, tx_ps, loan, usbnet::rx_ok(), e1000::fmt_ip(&route_view().0), e1000::fmt_ip(&route_view().1), crate::clock::source_word(crate::clock::source()), if ok { "PASS" } else { "FAIL" }
    );
}

/// `tests usbnet7`: the shell holds the main loop, whose pass this is.
#[cfg(feature = "usbnet")]
pub fn usbnet7_poll() -> bool {
    if wire::mac().is_none() {
        return false;
    }
    crate::netstack::begin();
    service_poll();
    true
}

/// Once a boot, when the e1000 has an address: does the router answer?
pub fn link_selftest() {
    static DONE: AtomicBool = AtomicBool::new(false);
    let Some(gw) = lease::gateway().filter(|_| e1000::nic_present()) else { return };
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    match kernel::ping(gw, 3, |_, _| ()) {
        Ok(p) if p.received > 0 => serial_println!("[selftest] gateway {} reachable — {}/{} ICMP echo replies (outbound path OK)", gw, p.received, p.sent),
        Ok(p) if p.mac.is_some() => serial_println!("[selftest] gateway {} is there but no ICMP reply (ok if the backend has no responder)", gw),
        _ => serial_println!("[selftest] gateway {} did not answer ARP", gw),
    }
}

/// `tests sock`'s last rung: a connection, a longer answer and a datagram with `scripts/net-inject.py`'s servers on the router.
pub fn link_probes() {
    /// An echo; a longer answer, then the end; an echo of datagrams.
    const TCP: u16 = 7777;
    const STREAM: u16 = 7778;
    const UDP: u16 = 9998;
    static DONE: AtomicBool = AtomicBool::new(false);
    let Some(gw) = lease::gateway() else { return };
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    match kernel::talk((gw, TCP).into(), b"unaos-tcp", false, 2_048) {
        Ok(t) => {
            serial_println!("[selftest] TCP connect to {}:{} OK — established, {} bytes echoed, closed={}", gw, TCP, t.heard.len(), t.ended);
            match kernel::talk((gw, STREAM).into(), b"GET /unaos\r\n", true, 1 << 20) {
                Ok(t) => serial_println!("[selftest] TCP stream from {}:{} OK — {} bytes received, closed={}", gw, STREAM, t.heard.len(), t.ended),
                Err(_) => serial_println!("[selftest] TCP stream to {}:{} — no streaming server", gw, STREAM),
            }
        }
        Err(_) => serial_println!("[selftest] TCP connect to {}:{} — no server (ok if the backend has none)", gw, TCP),
    }
    match kernel::ask((gw, UDP).into(), b"unaos-udp") {
        Ok(Some(b)) => serial_println!("[selftest] UDP echo from {}:{} OK — {} bytes", gw, UDP, b.len()),
        _ => serial_println!("[selftest] UDP send to {}:{} — no echo (ok if the backend has none)", gw, UDP),
    }
}

/// `tests dhcprenew`: no lease is longer than `cap_s` for a while, and it is asked for anew. Waits for the new lease and one
/// renewal, `budget_ms` at most. (It came back, the seconds the server gave, renewals, those that moved something.)
pub fn renew_probe(cap_s: u64, budget_ms: u64) -> Result<(bool, u32, u32, u32), &'static str> {
    if !leased() {
        return Err("no-lease");
    }
    if !lease::cap(Some(smoltcp::time::Duration::from_secs(cap_s))) {
        return Err("no-dhcp-socket");
    }
    let (r0, c0) = lease::renewals();
    let end = crate::arch::ms() + budget_ms;
    lease::again();
    let (mut lost, mut back, mut first) = (false, false, 0);
    while crate::arch::ms() < end && !(back && lease::renewals().0 != r0) {
        if !leased() {
            lost = true;
        } else if lost && !back {
            (back, first) = (true, lease_secs().unwrap_or(0));
        }
        crate::arch::sched::sleep_ticks(1);
    }
    lease::cap(None);
    let (r, c) = lease::renewals();
    Ok((back, first, r.wrapping_sub(r0), c.wrapping_sub(c0)))
}

/// NETDEVLOCK (LEDGER SR10339): `tests netlock` — the dead core itself, on the real locks, holder and receiver on ONE core.
/// Device leg: a task keeps [`e1000::NET_DEVICE`] for longer than a time slice, eight times, as `usb-pump` did when it was
/// switched out; the receiver, interrupts masked as in a system call, asks for the same lock and then runs the receive path's
/// own [`e1000::frame_waits`]. Stack leg: a task keeps the stack ([`hold`]) the same way with interrupts on (its holds are long by design, so it IS
/// switched out); the receiver, masked, first does what a dying program does ([`free_row_sockets`], on a row no program has, with
/// one socket open), which must not wait at all, then waits with the calls' own [`with`], which must let the holder run. The
/// real ones waited for ever; here a wait of [`wit::GIVE_UP_MS`] is counted `stuck`. `row_left` = sockets of the ended row
/// still open at the end. Last leg: a receive sleeps on a socket and a
/// second task on its core, which runs only if the receive gives way, closes the socket and opens its slot again: the receive
/// must end then (`gone_ms`, far under the 2 s it may look), not wait on the new owner's socket.
/// `:: NETLOCK: dev_holds=8 dev_asks=<n> switched_out=0 if_in_hold=0 stack_holds=8 stack_waits=<n> teardowns=<n> row_left=0 stuck=0 gone_ms=<n> -> PASS ::`.
#[cfg(feature = "witness")]
pub mod wit {
    use super::{e1000, free_row_sockets, sock_gen, sock_use, stack_bind, stack_close, stack_open, stack_recvfrom, AtomicU32, Sock};
    use crate::netstack::{hold, with};
    use crate::arch::sched::{sleep_ticks, spawn, yield_now, PRIO_NORMAL};
    use core::sync::atomic::{AtomicUsize, Ordering::{Acquire, Relaxed, Release}};

    const HOLDS: u32 = 8;
    const HOLD_MS: u64 = 25;
    pub const GIVE_UP_MS: u64 = 200;
    const NONE: usize = usize::MAX;
    /// The handle row the teardown leg ends: the last of the row type, past every program slot.
    const ROW: usize = crate::procslot::ROW_ID_MAX;
    /// The core of the live hold (`NONE` between holds), and which leg's holder is done (bit 0 device, bit 1 stack).
    static DEV_AT: AtomicUsize = AtomicUsize::new(NONE);
    static STACK_AT: AtomicUsize = AtomicUsize::new(NONE);
    static HELD: AtomicU32 = AtomicU32::new(0);
    static ENDED: AtomicU32 = AtomicU32::new(0);
    static ASKS: AtomicU32 = AtomicU32::new(0);
    static OUT: AtomicU32 = AtomicU32::new(0);
    static IF_ON: AtomicU32 = AtomicU32::new(0);
    static WAITS: AtomicU32 = AtomicU32::new(0);
    static DOWNS: AtomicU32 = AtomicU32::new(0);
    static STUCK: AtomicU32 = AtomicU32::new(0);
    static SID: AtomicUsize = AtomicUsize::new(NONE);
    static GONE_MS: AtomicU32 = AtomicU32::new(u32::MAX);

    fn cpu() -> usize {
        crate::arch::percpu::this_cpu().cpu_index as usize
    }

    fn keep(at: &AtomicUsize) {
        at.store(cpu(), Release);
        let end = crate::arch::ms() + HOLD_MS;
        while crate::arch::ms() < end {
            core::hint::spin_loop();
        }
        at.store(NONE, Release);
    }

    fn holder(_: usize) {
        for _ in 0..HOLDS {
            {
                let _g = e1000::NET_DEVICE.lock();
                IF_ON.fetch_add(!crate::arch::irqs_masked() as u32, Relaxed);
                keep(&DEV_AT);
            }
            sleep_ticks(2);
        }
        let _ = stack_open(ROW);
        HELD.fetch_or(1, Release);
        for _ in 0..HOLDS {
            hold(|| keep(&STACK_AT));
            sleep_ticks(2);
        }
        HELD.fetch_or(2, Release);
        ENDED.fetch_add(1, Release);
    }

    fn receiver(_: usize) {
        while HELD.load(Acquire) & 1 == 0 {
            {
                let _syscall = crate::arch::IrqMask::new();
                OUT.fetch_add((DEV_AT.load(Acquire) == cpu()) as u32, Relaxed);
                let t0 = crate::arch::ms();
                loop {
                    if e1000::NET_DEVICE.try_lock().is_some() {
                        let _ = e1000::frame_waits(); // the line the core died in
                        ASKS.fetch_add(1, Relaxed);
                        break;
                    }
                    if crate::arch::ms().saturating_sub(t0) >= GIVE_UP_MS {
                        STUCK.fetch_add(1, Relaxed);
                        break;
                    }
                    core::hint::spin_loop();
                }
            }
            yield_now();
        }
        while HELD.load(Acquire) & 2 == 0 {
            {
                let _syscall = crate::arch::IrqMask::new();
                let held = STACK_AT.load(Acquire) == cpu();
                let t0 = crate::arch::ms();
                if held {
                    free_row_sockets(ROW);
                    DOWNS.fetch_add(1, Relaxed);
                    STUCK.fetch_add((crate::arch::ms().saturating_sub(t0) >= GIVE_UP_MS) as u32, Relaxed);
                }
                let t0 = crate::arch::ms();
                with(|_| ());
                if held {
                    WAITS.fetch_add(1, Relaxed);
                    STUCK.fetch_add((crate::arch::ms().saturating_sub(t0) >= GIVE_UP_MS) as u32, Relaxed);
                }
            }
            yield_now();
        }
        if let Some(sid) = stack_open(crate::procslot::SHARED_ROW) {
            let s = Sock::of(crate::procslot::SHARED_ROW, sid, sock_gen(sid));
            let _ = stack_bind(s, 49_270);
            SID.store(sid, Release);
            let t0 = crate::arch::ms();
            let got = {
                let _syscall = crate::arch::IrqMask::new();
                stack_recvfrom(s, &mut [0u8; 64])
            };
            if got.is_none() {
                GONE_MS.store(crate::arch::ms().saturating_sub(t0) as u32, Release);
            }
        }
        ENDED.fetch_add(1, Release);
    }

    fn closer(_: usize) {
        while SID.load(Acquire) == NONE && ENDED.load(Acquire) < 2 {
            sleep_ticks(1);
        }
        let sid = SID.load(Acquire);
        if sid != NONE {
            sleep_ticks(20);
            stack_close(sid);
            let again = stack_open(crate::procslot::SHARED_ROW);
            let t0 = crate::arch::ms();
            while ENDED.load(Acquire) < 2 && crate::arch::ms().saturating_sub(t0) < 3_000 {
                sleep_ticks(1);
            }
            if let Some(sid) = again {
                stack_close(sid);
            }
        }
        ENDED.fetch_add(1, Release);
    }

    pub fn selftest() {
        if !e1000::nic_present()  {
            serial_println!(":: NETLOCK: -> SKIP reason=no-e1000 ::");
            return;
        }
        for a in [&HELD, &ENDED, &ASKS, &OUT, &IF_ON, &WAITS, &DOWNS, &STUCK] {
            a.store(0, Release);
        }
        SID.store(NONE, Release);
        GONE_MS.store(u32::MAX, Release);
        let on = crate::arch::smp::worker_cpu(0).unwrap_or_else(cpu);
        spawn("netlock-recv", receiver, 0, on, PRIO_NORMAL);
        spawn("netlock-hold", holder, 0, on, PRIO_NORMAL);
        spawn("netlock-close", closer, 0, on, PRIO_NORMAL);
        let t0 = crate::arch::ms();
        while ENDED.load(Acquire) < 3 && crate::arch::ms().saturating_sub(t0) < 20_000 {
            sleep_ticks(5);
        }
        let held = HELD.load(Acquire);
        let (asks, waits, stuck) = (ASKS.load(Relaxed), WAITS.load(Relaxed), STUCK.load(Relaxed));
        let (out, on, gone) = (OUT.load(Relaxed), IF_ON.load(Relaxed), GONE_MS.load(Acquire));
        let downs = DOWNS.load(Relaxed);
        let left = sock_use(ROW).0;
        let ok = downs > 0 && left == 0 && ENDED.load(Acquire) == 3 && held == 3 && asks > 0 && waits > 0 && stuck == 0 && out == 0 && on == 0 && gone < 1_000;
        serial_println!(
            ":: NETLOCK: dev_holds={} dev_asks={} switched_out={} if_in_hold={} stack_holds={} stack_waits={} teardowns={} row_left={} stuck={} gone_ms={} -> {} ::",
            if held & 1 != 0 { HOLDS } else { 0 }, asks, out, on, if held & 2 != 0 { HOLDS } else { 0 }, waits, downs, left, stuck,
            if gone == u32::MAX { -1 } else { gone as i64 }, if ok { "PASS" } else { "FAIL" }
        );
    }
}

// SOCKCLOSE (SR10742, SR10749): the three ring-3 programs of `tests sockclose`. One page each, position-independent, entered at the first
// byte. The peer is the lane's stand-in server (`./arroyo test-sockclose`, scripts/sockclose-lane.py): it answers "hi?\n" with
// "yes\n" and then waits for the program to hang up. The first round reads one byte of the answer and closes on the rest (a reset);
// every other round says "bye\n" and closes at once: the server counts them. A failed step ends the program with -(step * 1000 + rounds done).
#[cfg(feature = "witness")]
core::arch::global_asm!(
    r#"
    .balign 16
    .globl unaos_sockclose_cycle
unaos_sockclose_cycle:
    xor r12d, r12d                            // rounds done
.Lsc_round:
    mov eax, 40                               // SYS_SOCKET(AF_INET, SOCK_STREAM, 0)
    mov edi, 2
    mov esi, 1
    xor edx, edx
    syscall
    mov ebx, 1                                // step 1: a socket
    test rax, rax
    js .Lsc_fail
    mov r13, rax
    mov r15d, 16
.Lsc_connect:
    mov eax, 44                               // SYS_CONNECT(handle, peer, 8)
    mov rdi, r13
    lea rsi, [rip + .Lsc_peer]
    mov edx, 8
    syscall
    test rax, rax
    jz .Lsc_send
    mov ebx, 2                                // step 2: connected
    cmp rax, -115
    jne .Lsc_fail
    dec r15d
    jnz .Lsc_connect
    jmp .Lsc_fail
.Lsc_send:
    mov eax, 45                               // SYS_SEND(handle, "hi?\n", 4)
    mov rdi, r13
    lea rsi, [rip + .Lsc_hi]
    mov edx, 4
    syscall
    mov ebx, 3                                // step 3: sent
    cmp rax, 4
    jne .Lsc_fail
    mov r15d, 8
.Lsc_recv:
    mov eax, 46                               // SYS_SOCK_RECV(handle, buf, 64)
    mov rdi, r13
    lea rsi, [rsp - 256]
    mov edx, 1
    test r12d, r12d
    jz .Lsc_take
    mov edx, 64
.Lsc_take:
    syscall
    mov ebx, 4                                // step 4: the answer
    cmp rax, 1
    je .Lsc_close
    cmp rax, 4
    je .Lsc_bye
    cmp rax, -11
    jne .Lsc_fail
    dec r15d
    jnz .Lsc_recv
    jmp .Lsc_fail
.Lsc_bye:
    mov eax, 45                               // SYS_SEND(handle, "bye\n", 4), and no wait
    mov rdi, r13
    lea rsi, [rip + .Lsc_last]
    mov edx, 4
    syscall
    cmp rax, 4
    jne .Lsc_fail
.Lsc_close:
    mov eax, 17                               // SYS_CLOSE(handle)
    mov rdi, r13
    syscall
    mov ebx, 5                                // step 5: closed
    test rax, rax
    jnz .Lsc_fail
    mov eax, 17                               // and once more
    mov rdi, r13
    syscall
    mov ebx, 6                                // step 6: -EBADF
    cmp rax, -9
    jne .Lsc_fail
    inc r12d
    cmp r12d, {rounds}
    jb .Lsc_round
    mov eax, 17                               // step 7: handles that were never given
    mov edi, 77
    syscall
    mov ebx, 7
    cmp rax, -9
    jne .Lsc_fail
    mov eax, 17
    mov rdi, -1
    syscall
    cmp rax, -9
    jne .Lsc_fail
    mov eax, 17                               // step 8: the console handle is no socket and stays
    mov edi, 1
    syscall
    mov ebx, 8
    cmp rax, -22
    jne .Lsc_fail
    movsxd rdi, r12d
    jmp .Lsc_exit
.Lsc_fail:
    imul ebx, ebx, 1000
    add ebx, r12d
    neg ebx
    movsxd rdi, ebx
.Lsc_exit:
    mov eax, 2
    syscall
    ud2
    .balign 8
.Lsc_peer:
    .byte 10, 0, 2, 100, 80, 0, 0, 0
.Lsc_hi:
    .ascii "hi?\n"
.Lsc_last:
    .ascii "bye\n"
    .globl unaos_sockclose_cycle_end
unaos_sockclose_cycle_end:

    // Connect sockets until one is refused and close none. Then end with (held * 256 + the refusal's errno), or, when the last
    // byte of the image is not 0, wait in a receive for an answer that never comes.
    .balign 16
    .globl unaos_sockclose_hold
unaos_sockclose_hold:
    xor r12d, r12d                            // sockets held
.Lsh_open:
    mov eax, 40
    mov edi, 2
    mov esi, 1
    xor edx, edx
    syscall
    test rax, rax
    js .Lsh_full
    mov r13, rax
    mov r15d, 16
.Lsh_connect:
    mov eax, 44
    mov rdi, r13
    lea rsi, [rip + .Lsh_peer]
    mov edx, 8
    syscall
    test rax, rax
    jz .Lsh_next
    cmp rax, -115
    jne .Lsh_fail
    dec r15d
    jnz .Lsh_connect
.Lsh_fail:
    mov rdi, -2000
    sub rdi, r12
    jmp .Lsh_exit
.Lsh_next:
    inc r12d
    jmp .Lsh_open
.Lsh_full:
    cmp byte ptr [rip + .Lsh_mode], 0
    jne .Lsh_wait
    mov rdi, r12
    shl rdi, 8
    sub rdi, rax
.Lsh_exit:
    mov eax, 2
    syscall
    ud2
.Lsh_wait:
    mov eax, 46
    mov rdi, r13
    lea rsi, [rsp - 256]
    mov edx, 64
    syscall
    mov eax, 5                                // SYS_SLEEP_MS(10)
    mov edi, 10
    syscall
    jmp .Lsh_wait
    .balign 8
.Lsh_peer:
    .byte 10, 0, 2, 100, 80, 0, 0, 0
.Lsh_mode:
    .byte 0
    .globl unaos_sockclose_hold_end
unaos_sockclose_hold_end:

    // Two threads of one program, on two cores where there are two, each open, bind and close a datagram socket {turns} times, so
    // that one takes the handle the other just gave back. Then sockets until one is refused: the exit status is (opened * 256 +
    // the refusal's errno), or -(step * 1000 + turns left) of the first failure.
    .balign 16
    .globl unaos_sockclose_race
unaos_sockclose_race:
    and rsp, -16
    lea rbx, [rsp - 1024]                     // the second thread's result
    mov eax, 21                               // SYS_THREAD_SPAWN(entry, sp, arg, a sibling core)
    lea rdi, [rip + .Lsr_thread]
    lea rsi, [rsp - 4096]
    mov rdx, rbx
    mov r10d, 1
    syscall
    mov r14, rax
    mov rdi, -9000
    test rax, rax
    js .Lsr_exit
    call .Lsr_turns
    mov r15, rax
    mov eax, 23                               // SYS_THREAD_JOIN
    mov rdi, r14
    syscall
    test rax, rax
    mov rdi, -8000
    jnz .Lsr_exit
    mov rdi, r15
    test rdi, rdi
    jnz .Lsr_exit
    mov rdi, [rbx]
    test rdi, rdi
    jnz .Lsr_exit
    xor r12d, r12d
.Lsr_open:
    mov eax, 40
    mov edi, 2
    mov esi, 2
    xor edx, edx
    syscall
    test rax, rax
    js .Lsr_full
    inc r12d
    jmp .Lsr_open
.Lsr_full:
    mov rdi, r12
    shl rdi, 8
    sub rdi, rax
.Lsr_exit:
    mov eax, 2
    syscall
    ud2
.Lsr_thread:
    mov r15, rdi
    mov qword ptr [r15], -7000
    call .Lsr_turns
    mov [r15], rax
    mov eax, 22                               // SYS_THREAD_EXIT
    syscall
    ud2
.Lsr_turns:
    mov r12d, {turns}
.Lsr_turn:
    mov eax, 40                               // SYS_SOCKET(AF_INET, SOCK_DGRAM, 0)
    mov edi, 2
    mov esi, 2
    xor edx, edx
    syscall
    mov r8d, 1000                             // step 1: a socket
    test rax, rax
    js .Lsr_bad
    mov r13, rax
    mov eax, 41                               // SYS_BIND(handle, 49300)
    mov rdi, r13
    mov esi, 49300
    syscall
    mov r8d, 2000                             // step 2: its handle still names it
    test rax, rax
    jnz .Lsr_bad
    mov eax, 17
    mov rdi, r13
    syscall
    mov r8d, 3000                             // step 3: closed
    test rax, rax
    jnz .Lsr_bad
    dec r12d
    jnz .Lsr_turn
    xor eax, eax
    ret
.Lsr_bad:
    lea rax, [r8 + r12]
    neg rax
    ret
    .globl unaos_sockclose_race_end
unaos_sockclose_race_end:
"#,
    rounds = const sockclose::ROUNDS,
    turns = const sockclose::TURNS,
);

/// `tests sockclose` (SR10742): ring-3 programs against the lane's server. One opens, uses and closes more sockets in turn than the
/// table has slots; one is killed inside a receive with every socket it may have; several end holding theirs, more in all than
/// the table has; two threads of one open and close through one handle table; programs holding every socket programs may have are
/// killed together, and while they live one more is told that the machine is full (-ENFILE), not that it is at its own limit
/// (-EMFILE). No slot may stay taken, and every connection must be let go. No server there: SKIP, which the lane refuses.
#[cfg(feature = "witness")]
pub mod sockclose {
    use super::{close_own, e1000, reassign_owner, sock_gen, sock_use, stack_close, stack_connect, stack_open_tcp, ConnectOutcome, Sock, NSOCK, ROW_MAX};
    use crate::arch::ms;
    use crate::netstack::old::PROGRAMS_MAX;
    use crate::arch::sched::sleep_ticks;
    use crate::arch::syscall::{bg_kill, bg_poll, spawn_user_image_bg, BgPoll};

    pub const ROUNDS: usize = NSOCK + 8;
    const ENDS: usize = NSOCK / ROW_MAX + 1;
    pub const TURNS: usize = 500;
    /// Programs that hold every socket programs may have.
    const CROWD: usize = PROGRAMS_MAX / ROW_MAX;
    const EMFILE: usize = 24;
    const ENFILE: i64 = 23;

    unsafe extern "C" {
        static unaos_sockclose_cycle: u8;
        static unaos_sockclose_cycle_end: u8;
        static unaos_sockclose_hold: u8;
        static unaos_sockclose_hold_end: u8;
        static unaos_sockclose_race: u8;
        static unaos_sockclose_race_end: u8;
    }

    fn image(from: *const u8, to: *const u8) -> alloc::vec::Vec<u8> {
        // SAFETY: two labels of one assembly block above, in this order; the bytes between them are read-only kernel text.
        unsafe { core::slice::from_raw_parts(from, to as usize - from as usize) }.to_vec()
    }

    fn wait(cap_ms: u64, mut done: impl FnMut() -> bool) -> bool {
        let t0 = ms();
        while !done() {
            if ms().saturating_sub(t0) >= cap_ms {
                return false;
            }
            sleep_ticks(2);
        }
        true
    }

    /// Run to the end: the exit status, and the sockets its row still has afterwards (0 within 2 s, or what is left).
    fn run(image: &[u8], cap_ms: u64) -> (i64, usize) {
        let Ok((pid, slot, _)) = spawn_user_image_bg(image) else { return (-1, 0) };
        let mut status = -2;
        let ended = wait(cap_ms, || match bg_poll(pid, true) {
            BgPoll::Running => false,
            BgPoll::Exited(s) => { status = s as i64; true }
            _ => { status = -3; true }
        });
        if !ended {
            let _ = bg_kill(pid, slot);
        }
        (status, left(slot))
    }

    fn left(slot: u64) -> usize {
        wait(2_000, || sock_use(slot as usize).0 == 0);
        sock_use(slot as usize).0
    }

    fn server() -> bool {
        let Some(sid) = stack_open_tcp(usize::MAX) else { return false };
        let up = matches!(stack_connect(sid, [10, 0, 2, 100], 80), ConnectOutcome::Established);
        stack_close(sid);
        up
    }

    /// SR10746: `mine` has one place left and two sockets are handed to it, as by two of its threads that both asked for room
    /// before: one moves, the other stays its sender's, and moves when a place is free again.
    fn handover(mine: usize, other: usize) -> bool {
        let take = |sid| (0..200).find_map(|_| reassign_owner(sid, sock_gen(sid), other, mine).or_else(|| { sleep_ticks(1); None }));
        let have: alloc::vec::Vec<usize> = (1..ROW_MAX).filter_map(|_| Sock::open(mine, false).ok()).collect();
        let (Ok(a), Ok(b)) = (Sock::open(other, false), Sock::open(other, false)) else { return false };
        let one = take(a) == Some(true) && take(b).is_none() && sock_use(mine).0 == ROW_MAX && sock_use(other).0 == 1;
        have.iter().for_each(|&sid| stack_close(sid));
        let two = take(b) == Some(true) && sock_use(other).0 == 0;
        stack_close(a);
        stack_close(b);
        one && two && sock_use(mine).0 == 0
    }

    pub fn selftest() {
        if !e1000::nic_present() || !super::init() || !server() {
            serial_println!(":: SOCKCLOSE: -> SKIP reason=no-server (./arroyo test-sockclose brings one) ::");
            return;
        }
        let t0 = ms();
        let used0 = sock_use(0).1;
        let cycle = image(&raw const unaos_sockclose_cycle, &raw const unaos_sockclose_cycle_end);
        let mut hold = image(&raw const unaos_sockclose_hold, &raw const unaos_sockclose_hold_end);

        let (cycled, cycle_left) = run(&cycle, 60_000);
        let (threads, race_left) = run(&image(&raw const unaos_sockclose_race, &raw const unaos_sockclose_race_end), 60_000);

        // Ends holding all it may have, again and again: a slot kept once each time would run the table dry.
        let want = (ROW_MAX * 256 + EMFILE) as i64;
        let (mut ends, mut end_left, mut last) = (0, 0, 0);
        for _ in 0..ENDS {
            let (status, n) = run(&hold, 30_000);
            (last, end_left) = (status, end_left + n);
            ends += (status == want) as usize;
        }

        // Killed while it waits in a receive on the last of them.
        if let Some(mode) = hold.last_mut() {
            *mode = 1;
        }
        let (mut held, mut kill_left, mut said) = (0, usize::MAX, "not started");
        if let Ok((pid, slot, _)) = spawn_user_image_bg(&hold) {
            wait(30_000, || sock_use(slot as usize).0 == ROW_MAX);
            sleep_ticks(100);
            held = sock_use(slot as usize).0;
            said = bg_kill(pid, slot);
            kill_left = left(slot);
        }

        // Every socket programs may have, held by CROWD of them: one more program gets none, and is told why. Then all of them are
        // killed: more connections at once than there are places beside a full table.
        let mut crowd = [None; CROWD];
        for c in crowd.iter_mut() {
            *c = spawn_user_image_bg(&hold).ok().map(|(pid, slot, _)| (pid, slot));
        }
        wait(30_000, || sock_use(0).1 == PROGRAMS_MAX);
        let full = sock_use(0).1;
        if let Some(mode) = hold.last_mut() {
            *mode = 0;
        }
        let (refused, _) = run(&hold, 30_000);
        let before = sock_use(0).2;
        let (mut crowd_left, mut together) = (0, 0);
        for &(pid, slot) in crowd.iter().flatten() {
            let _ = bg_kill(pid, slot);
        }
        for &(_, slot) in crowd.iter().flatten() {
            crowd_left += left(slot);
            together = together.max(sock_use(0).2);
        }

        // Another program's socket, and an older generation of the same slot: refused, untouched.
        let mut foreign = "none";
        let (mine, other) = (crate::procslot::ROW_ID_MAX, crate::procslot::ROW_ID_MAX - 1);
        if let Some(sid) = stack_open_tcp(mine) {
            let g = sock_gen(sid);
            let refused = !close_own(Sock::of(other, sid, g)) && !close_own(Sock::of(mine, sid, g.wrapping_sub(1))) && sock_use(mine).0 == 1;
            let own = close_own(Sock::of(mine, sid, g)) && !close_own(Sock::of(mine, sid, g)) && sock_use(mine).0 == 0;
            foreign = if refused && own { "refused" } else { "CLOSED" };
        }

        let moved = handover(mine, other);

        let quiet = wait(15_000, || sock_use(0).2 == 0);
        let (_, used, closing) = sock_use(0);
        let ok = cycled == ROUNDS as i64 && cycle_left == 0 && threads == want && race_left == 0
            && full == PROGRAMS_MAX && refused == ENFILE && crowd_left == 0 && together > 8 && ends == ENDS && end_left == 0
            && held == ROW_MAX && kill_left == 0 && foreign == "refused" && moved && quiet && used == used0;
        serial_println!(
            ":: SOCKCLOSE: table={} per_program={} cycled={} want={} left={} ended_holding={}/{} last={} left={} killed_holding={} left={} kill=\"{}\" threads={}/{} left={} crowd={} next={} closing={}->{} left={} foreign={} handover={} in_use={}->{} closing={} ms={} -> {} ::",
            NSOCK, ROW_MAX, cycled, ROUNDS, cycle_left, ends, ENDS, last, end_left, held, kill_left as isize, said,
            threads, want, race_left, full, refused, before, together, crowd_left, foreign, moved, used0, used, closing,
            ms().saturating_sub(t0), if ok { "PASS" } else { "FAIL" }
        );
    }
}
