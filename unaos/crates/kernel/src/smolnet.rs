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
// SOCK-1 (ROADMAP §1b): the smoltcp 0.13 adapter. A `smoltcp::phy::Device` over the e1000e RX/TX
// rings + an `Interface` (10.0.2.15/24, gw 10.0.2.2) that carries the shell's `ping`/`arp`/`ifconfig`
// and the boot connectivity witness through the mature stack. As of SMOLNET-DEFAULT (2026-07-17)
// smoltcp is the DEFAULT x86 net stack; this module compiles by default and is dropped only under
// `UNAOS_NOSMOLNET=1` (the opt-out to the hand-rolled stack). The hand-rolled `net` engines stay
// compiled and live regardless and still own `nc` / `nc -u` / `curl`, the TCP echo listener, and
// driver DHCP.
//
// Design (see unaos/docs/dev/OS/08_NET/networking.md):
//  * Everything is STATIC / stack-local — no heap growth. Each blocking op (`ping`/`arp`/witness)
//    builds a throwaway `Interface` + one ICMP socket on its own stack, pumps a bounded poll loop,
//    and drops it. smoltcp's neighbor cache re-ARPs per op (that IS the "ARP-triggering poll").
//  * The `Device` reaches the NIC via the additive `e1000::raw_rx`/`raw_tx` accessors, each of which
//    briefly locks `NET_DEVICE`. Tokens never hold that lock across another lock (no reentrancy).
//  * Poll-driven ONLY. Never invoked from the MSI handler. While a blocking op waits (`waiting`),
//    `service_net()`'s hand-rolled `poll()` leaves the RX ring to it, so the two drains do not
//    race. (Residual: a non-ICMP/ARP frame arriving inside a smolnet pump
//    window is dropped by smoltcp rather than served by the hand-rolled listeners — bounded, and no
//    worse than the hand-rolled `ping`'s own pump monopolising the CPU.)
//  * ARP MAC surfacing: smoltcp hides the resolved neighbor MAC, so the Device snoops inbound ARP
//    replies for the target IP (via `net::arp::learn`, a read-only reuse) into `snoop`.

use core::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicUsize, Ordering};

use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet, SocketStorage};
use smoltcp::phy::Device; // the phy::Device impl itself lives in the shared `crate::net_phy` adapter
use smoltcp::socket::{dhcpv4, icmp, tcp, udp};
use smoltcp::time::Instant;
use smoltcp::wire::{
    EthernetAddress, HardwareAddress, Icmpv4Packet, Icmpv4Repr, IpAddress, IpCidr, IpEndpoint,
    IpListenEndpoint, Ipv4Address, Ipv4Cidr,
};
use crate::sync::Mutex as SpinMutex;

use crate::drivers::e1000::{self, PingOutcome};
use crate::net_phy::{RawNic, RxObserver, SmoltcpPhy};

/// slirp's virtual gateway (the default route + the witness's ICMP target). Mirrors `e1000.rs`.
const GATEWAY_IP: [u8; 4] = [10, 0, 2, 2];
/// ICMP identifier stamped on every echo request we originate. ASCII "UN" (matches the hand-rolled
/// stack's `PING_IDENT`), so a shared responder can't confuse the two.
const PING_IDENT: u16 = 0x554E;
/// Payload carried in the echo requests we originate.
const PING_PAYLOAD: &[u8] = b"unaos-ping";
/// ICMP socket ring capacities (packets / payload bytes). Our echoes are ~18 bytes; 512 is ample.
const ICMP_META: usize = 8;
const ICMP_PAYLOAD: usize = 512;

// --- the Device adapter over the e1000e rings (the shared `crate::net_phy` adapter) ---

// The `phy::Device` / `RxToken` / `TxToken` boilerplate now lives ONCE in `crate::net_phy::SmoltcpPhy`
// (shared with the aarch64 net drivers). x86 supplies the two pieces that were e1000-specific: the
// `RawNic` seam over the e1000e ring accessors, and an ARP-snooping `RxObserver` that reproduces the old
// `E1000Phy::receive`'s per-frame ARP snoop. `SmolPhy` is the concrete phy type this module binds — the
// shared adapter parameterized over both. ZERO behavior change from the pre-share `E1000Phy`.

/// The e1000e implementation of the shared [`RawNic`] seam: the ring accessors `crate::net_phy` moves L2
/// frames through. Each briefly locks `NET_DEVICE` (the `raw_rx`/`raw_tx` discipline — never held across a
/// smoltcp poll).
struct E1000Nic;
impl RawNic for E1000Nic {
    fn rx_frame_raw(out: &mut [u8]) -> Option<usize> {
        e1000::raw_rx(out)
    }
    fn transmit(frame: &[u8]) {
        e1000::raw_tx(frame)
    }
    fn mac() -> Option<[u8; 6]> {
        e1000::hw_addr().map(|(mac, _, _)| mac)
    }
    /// NETCLOCK M3: the USB dongle's TX ring is bounded and drained asynchronously; full = back-pressure.
    fn tx_ready() -> bool { #[cfg(feature = "wifi")] if crate::drivers::mt7925::bound() { return crate::drivers::mt7925::tx_room(); } #[cfg(feature = "wifi10")] if crate::wifi::data::bound() { return crate::wifi::data::tx_ready(); } // MT7925S9 (zenbook-ledger Z46): the MT7925 link answers its TX ring 0 room first (else usbnet's room, false with no dongle, would answer for it; LINE-NEUTRAL). STATIONTXGATE (B855): the kept station's asynchronous TX ring answers its own room in EVERY wifi10 image, usbnet or not (STATIONTX B843's fold, moved out of the usbnet cfg; LINE-NEUTRAL)
        #[cfg(feature = "usbnet")]
        if !e1000::nic_present() {
            return crate::drivers::xhci::usbnet::tx_room(); // NETCLOCK M3: the dongle's room (the Wi-Fi station's fold moved to this fn's first line, STATIONTXGATE B855; LINE-NEUTRAL)
        }
        e1000::tx_room().unwrap_or(true) // NETDEVLOCK (SR10339): the e1000 posts and does not wait, so its ring can be full
    }
}

/// The x86 RX observer: snoop an inbound ARP reply for `target`, recording the sender's MAC. smoltcp
/// hides the resolved neighbor MAC, so the `arp`/`ping` shell commands recover it by watching the wire —
/// this observer runs on every received frame (exactly where the pre-share `E1000Phy::receive` snooped).
/// The persistent stack builds it with `target = [0; 4]` (matches no real peer — snoop stays inert), so
/// only the blocking `pump` (which sets a real target and reads back `obs.snoop`) surfaces a MAC.
struct ArpSnoop {
    /// The IP whose ARP reply we want to surface as a MAC (`arp`/`ping` peer).
    target: [u8; 4],
    /// The snooped target MAC, once an ARP reply for `target` is seen on the wire.
    snoop: Option<[u8; 6]>,
}

impl ArpSnoop {
    fn new(target: [u8; 4]) -> Self {
        ArpSnoop { target, snoop: None }
    }
}

impl RxObserver for ArpSnoop {
    fn observe(&mut self, frame: &[u8]) {
        snoop_arp(frame, self.target, &mut self.snoop);
    }
}

/// The concrete phy this module binds: the shared adapter over the e1000e `RawNic` + the ARP-snoop observer.
type SmolPhy = SmoltcpPhy<E1000Nic, ArpSnoop>;

/// Snoop an inbound ARP reply for `target`, recording the sender's MAC. Reuses `net::arp::learn`
/// (read-only) so the parse matches the hand-rolled stack exactly; the `net` crate is untouched.
fn snoop_arp(frame: &[u8], target: [u8; 4], out: &mut Option<[u8; 6]>) {
    if let Some(eth) = net::ethernet::EthernetFrame::new(frame) {
        if eth.ethertype() == net::ethernet::EtherType::Arp {
            if let Some((ip, mac)) = net::arp::learn(eth.payload()) {
                if ip == target {
                    *out = Some(mac);
                }
            }
        }
    }
}

// --- the blocking ICMP pump ---

/// Result of one [`pump`] run.
struct PumpResult {
    mac: Option<[u8; 6]>,
    sent: u16,
    received: u16,
}

/// Build a throwaway interface + ICMP socket and drive `count` echo requests to `target`, pumping a
/// bounded poll loop. `stop_on_arp` returns as soon as the target MAC is resolved (the `arp` path,
/// which doesn't care about the echo reply); otherwise it returns once `count` replies land. All
/// storage is stack-local — no heap growth.
fn pump(mac: [u8; 6], our_ip: [u8; 4], target: [u8; 4], count: u16, stop_on_arp: bool) -> PumpResult {
    let mut dev = SmolPhy::with_observer(ArpSnoop::new(target));

    let mut config = Config::new(HardwareAddress::Ethernet(EthernetAddress(mac)));
    // A fixed seed is fine: ICMP has no port/sequence collision concern (SOCK-2's TCP will want a
    // real seed). ASCII "SCK1".
    config.random_seed = 0x5343_4B31;
    let mut iface = Interface::new(config, &mut dev, Instant::from_millis(0));
    iface.update_ip_addrs(|addrs| {
        let _ = addrs.push(IpCidr::new(
            IpAddress::v4(our_ip[0], our_ip[1], our_ip[2], our_ip[3]),
            24,
        ));
    });
    let _ = iface.routes_mut().add_default_ipv4_route(Ipv4Address::new(
        GATEWAY_IP[0],
        GATEWAY_IP[1],
        GATEWAY_IP[2],
        GATEWAY_IP[3],
    ));

    let mut rx_meta = [icmp::PacketMetadata::EMPTY; ICMP_META];
    let mut rx_payload = [0u8; ICMP_PAYLOAD];
    let mut tx_meta = [icmp::PacketMetadata::EMPTY; ICMP_META];
    let mut tx_payload = [0u8; ICMP_PAYLOAD];
    let rx_buffer = icmp::PacketBuffer::new(&mut rx_meta[..], &mut rx_payload[..]);
    let tx_buffer = icmp::PacketBuffer::new(&mut tx_meta[..], &mut tx_payload[..]);
    let socket = icmp::Socket::new(rx_buffer, tx_buffer);

    let mut storage: [SocketStorage; 1] = Default::default();
    let mut sockets = SocketSet::new(&mut storage[..]);
    let handle = sockets.add(socket);
    if sockets
        .get_mut::<icmp::Socket>(handle)
        .bind(icmp::Endpoint::Ident(PING_IDENT))
        .is_err()
    {
        return PumpResult { mac: None, sent: 0, received: 0 };
    }

    let remote = IpAddress::v4(target[0], target[1], target[2], target[3]);
    let mut sent = 0u16;
    let mut received = 0u16;
    let mut seq = 0u16;
    // NETCLOCK M2: real clock, polled when this interface's `poll_delay` runs out or a frame waits; capped by the wall.
    let deadline = now_ms() + (PING_BASE_MS + PING_PER_MS * count as i64).min(PING_MAX_MS);
    let mut next_poll: i64 = 0;
    let claim = wait_from(deadline);

    loop {
        let now = now_ms();
        if now >= deadline {
            break;
        }
        if now < next_poll && !rx_ready(true) {
            crate::arch::sched::sleep_ticks(1); // NETYIELD (SR10247 round 3): park one tick, never a masked spin — the caller's core runs its other tasks while the reply is awaited (a no-op off a scheduled task: the boot path spins as before)
            continue;
        }
        iface.poll(Instant::from_millis(now), &mut dev, &mut sockets);
        crate::net_tick::note_poll();
        next_poll = now + match iface.poll_delay(Instant::from_millis(now), &sockets) {
            Some(d) => (d.total_millis() as i64).max(MIN_POLL_MS),
            None => IDLE_POLL_MS,
        };

        if stop_on_arp && dev.obs.snoop.is_some() {
            break;
        }

        let sock = sockets.get_mut::<icmp::Socket>(handle);
        if seq < count && sock.can_send() {
            seq += 1;
            let repr = Icmpv4Repr::EchoRequest { ident: PING_IDENT, seq_no: seq, data: PING_PAYLOAD };
            if let Ok(buf) = sock.send(repr.buffer_len(), remote) {
                let mut pkt = Icmpv4Packet::new_unchecked(buf);
                let caps = dev.capabilities().checksum;
                repr.emit(&mut pkt, &caps);
                sent += 1;
                next_poll = 0; // queued: egress on the next pass
            }
        }
        if sock.can_recv() {
            if let Ok((payload, _addr)) = sock.recv() {
                if let Ok(pkt) = Icmpv4Packet::new_checked(payload) {
                    let caps = dev.capabilities().checksum;
                    if let Ok(Icmpv4Repr::EchoReply { .. }) = Icmpv4Repr::parse(&pkt, &caps) {
                        received += 1;
                        if received >= count {
                            break;
                        }
                    }
                }
            }
        }
    }

    wait_over(claim, deadline);
    PumpResult { mac: dev.obs.snoop, sent, received }
}

// --- public entry points (called from the shell net-command region + service_net) ---

/// Blocking smoltcp ICMP ping for the `ping` shell command. Returns the same [`PingOutcome`] shape
/// the hand-rolled path does, so the shell renderer is unchanged. `None` if no NIC.
pub fn ping(ip: [u8; 4], count: u16) -> Option<PingOutcome> {
    let (mac, our_ip, _up) = e1000::hw_addr()?;
    let r = pump(mac, our_ip, ip, count, false);
    Some(PingOutcome {
        // "resolved" mirrors the hand-rolled semantics: an unreachable host (no ARP, no reply)
        // reports unresolved so the shell prints "host unreachable".
        resolved: r.mac.is_some() || r.received > 0,
        mac: r.mac,
        sent: r.sent,
        received: r.received,
    })
}

/// Blocking smoltcp ARP resolve for the `arp` shell command: send one echo (which forces smoltcp to
/// ARP the target) and return the snooped peer MAC. `None` if unresolved / no NIC.
pub fn arp_resolve(ip: [u8; 4]) -> Option<[u8; 6]> {
    let (mac, our_ip, _up) = e1000::hw_addr()?;
    pump(mac, our_ip, ip, 1, true).mac
}

/// A one-line summary of the smolnet interface for `ifconfig` (knob-on).
pub fn info_line() -> alloc::string::String {
    match e1000::hw_addr() {
        Some((_mac, ip, up)) => alloc::format!(
            "smolnet: iface {}/24  gw {}  medium=ethernet  link {}  (smoltcp 0.13.1)  tx dropped: busy {} full {}",
            e1000::fmt_ip(&ip),
            e1000::fmt_ip(&GATEWAY_IP),
            if up { "UP" } else { "DOWN" },
            crate::net_phy::tx_drops().0,
            crate::net_phy::tx_drops().1
        ),
        None => alloc::string::String::from("smolnet: no interface (no NIC)"),
    }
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

    let recv = ping(GATEWAY_IP, 4).map(|o| o.received).unwrap_or(0);
    serial_println!(
        ":: SOCK-1: smoltcp icmp echo {} {}/4 replies — witness {} ::",
        e1000::fmt_ip(&GATEWAY_IP),
        recv,
        if recv >= 4 { "OK" } else { "INCOMPLETE" }
    );
}

// =============================================================================
// SOCK-2 (ROADMAP §1b): the PERSISTENT smoltcp interface + UDP SocketSet backing
// the socket syscall family (`sys_socket`/`sys_bind`/`sys_sendto`/`sys_recvfrom`).
//
// SOCK-1's ICMP path builds a THROWAWAY Interface + one socket per blocking op. A
// UDP socket has to survive BETWEEN `bind` and `recvfrom` (separate syscalls), so
// SOCK-2 promotes the interface + a real `SocketSet` to a persistent, static-backed
// singleton behind `STACK` (a `crate::sync::Mutex<Option<SmolStack>>`, the `NET_DEVICE`
// mirror). EVERYTHING is static / BSS: the socket-set storage, every UDP socket's
// packet buffers, and the device RX/TX scratch (the ~3 KiB of frame buffers live in
// the `SmolStack` field, NOT on any stack — so the ~5-7 KiB smolnet frame budget the
// arc mandate caps never migrates onto a 16 KiB task/AP stack; only smoltcp's own
// ~2 KiB poll frames touch the caller's stack, and only on the BSP-main-loop witness
// path and the IF-masked syscall path — never an AP scheduler stack). Heap reach = STOP.
//
// The syscall handler runs IF-masked (it cannot `hlt`/block), so `stack_recvfrom` is
// NON-BLOCKING: it drives a BOUNDED poll pump (iteration-, not clock-bounded, exactly
// like SOCK-1's `pump`) and returns the datagram if one landed, else `None` (the
// syscall maps that to `-EAGAIN`). Because the pump reads the RX ring directly (not
// interrupt-gated) and runs to completion inside ONE IF-masked syscall, the whole
// ARP → egress → reply round-trip completes without the main-loop `service_net` poll
// racing it for frames (single CPU; the handler holds the core).
// =============================================================================

/// slirp's built-in DNS server (10.0.2.3:53) — the hermetic UDP responder for the
/// round-trip witnesses. slirp answers ARP for it and replies to a DNS query with a
/// real UDP datagram, so a genuine send→receive round-trip works under the default
/// `./arroyo test` slirp backend with NO external injector and NO netdev change. (The
/// `scripts/net-inject.py` gateway UDP echo on port 9998 is the alternate medium when
/// running under `UNAOS_NET=socket`.)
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

/// Number of concurrent sockets the persistent set holds (process-scoped caps). A slot
/// backs EITHER a UDP or a TCP socket (never both at once — SOCK-3 shares the id space so
/// the handle value word's socket-id maps to one registry, one generation counter).
const NSOCK: usize = 32;
/// SOCKLIMIT (SR10741): sockets one program may hold; its next `SYS_SOCKET` answers -EMFILE. Its handle table has room for 7.
pub const ROW_MAX: usize = 6;
/// Sockets all programs together may hold. Their name lookups come beside them, [`LOOKUP_MAX`] for one program (SR10746), and
/// the last [`KERNEL_MIN`] slots are the kernel's own (its DNS, SNTP), whatever programs do.
const RING3_MAX: usize = NSOCK - 8;
const LOOKUP_MAX: usize = 2;
const KERNEL_MIN: usize = 4;
/// The owner of a socket that carries a lookup for row `r` is `LOOKUP_OWNER + r`: no handle names it, and it is none of the
/// program's six. The kernel's own is `usize::MAX`.
const LOOKUP_OWNER: usize = usize::MAX / 2;
/// SOCKCLOSE (SR10740): places for TCP connections whose socket is closed and whose goodbye is not over (the FIN is out, the
/// peer's answer is awaited), beside a full table. They hold a stream-buffer set and a place in the socket set, never a `reg`
/// slot. A socket that closes brings its own place with it, so any number may close at once; an open looks for room ([`make_room`]).
const NCLOSE: usize = 8;
/// Stream-buffer sets, and the most sockets live and closing together.
const NTCP: usize = NSOCK + NCLOSE;
/// The socket set: every slot, every closing connection, the DHCP client.
const NSET: usize = NTCP + 1;
/// Per-socket packet-buffer capacities (datagrams / payload bytes). A DNS reply is
/// well under 512 B; 1 KiB payload + 8 packets is ample headroom.
const UDP_PKTS: usize = 8;
const UDP_BUF: usize = 1024;
/// Largest datagram payload a `sys_sendto`/`sys_recvfrom` moves (bounds the user copy).
pub const UDP_MAX_PAYLOAD: usize = UDP_BUF;
/// SOCK-3: per-TCP-socket stream ring-buffer capacity (rx / tx), all BSS. 2 KiB each is a
/// modest window that comfortably carries the witness exchange and a small request/response;
/// the id space is shared with UDP so only a slot in one role at a time consumes a role's buffers.
const TCP_BUF: usize = 2048;
/// Largest stream chunk a single `sys_send`/`sys_recv` moves (bounds the user copy per call —
/// a stream is resumable, so ring 3 loops for more).
pub const TCP_MAX_CHUNK: usize = TCP_BUF;
/// NETCLOCK (B335) M2: every pump is bounded by the WALL (`now_ms`), never by an iteration count — an
/// iteration costs a controller pass on the USB dongle, so a count bounded nothing (boot 20: >=1M polls/s).
/// `recv`/`connect` wait up to the NETHANG cap for ARP -> egress -> reply; `send` only kicks one poll (the
/// frame leaves on the next due poll); `accept` is ONE gated poll (ring 3 and the SOCK-6 witness re-drive it).
const RECV_MS: i64 = 2_000;
const CONNECT_MS: i64 = 2_000;
const ACCEPT_MS: i64 = 0;
/// On an e1000 the hand-rolled stack's `nic.poll()` drains the SAME RX ring at the top of every
/// `service_net` pass (the module header's two-drains race), so a zero-length accept would almost never see
/// the injector's SYN; the e1000 listener keeps a short window. Polls inside it are still gated.
const ACCEPT_E1000_MS: i64 = 20;
const SEND_MS: i64 = 0;
/// SOCK-5 / NETCLOCK: one DHCP try waits this long for a lease on the main loop; a lease that lands later
/// (smoltcp retransmits DISCOVER on its own 10 s timer) is applied by `service_poll`.
const DHCP_WAIT_MS: i64 = 2_000;
/// NETCLOCK: the throwaway ICMP pump's cap (`ping`/`arp`/SOCK-1): base + per echo, at most 5 s.
const PING_BASE_MS: i64 = 1_000;
const PING_PER_MS: i64 = 500;
const PING_MAX_MS: i64 = 5_000;

/// SOCK-5: one-shot latch — the DHCP acquisition (and its witness line) runs exactly once, from the
/// first `init()` call (review fix: never from a lazy `ensure_stack` first-touch).
static DHCP_ATTEMPTED: AtomicBool = AtomicBool::new(false);

// --- static socket-set + per-socket packet-buffer storage (all BSS, `&'static mut`) ---
// SOCK-5: NSOCK socket slots + NCLOSE places for closing connections + ONE reserved slot for the kernel-internal DHCP client
// socket (which never appears in `reg`, so `stack_open*` still sees exactly NSOCK free slots).
static mut SOCK_SET_STORAGE: [SocketStorage<'static>; NSET] = [SocketStorage::EMPTY; NSET];
static mut UDP_RX_META: [[udp::PacketMetadata; UDP_PKTS]; NSOCK] =
    [[udp::PacketMetadata::EMPTY; UDP_PKTS]; NSOCK];
static mut UDP_RX_DATA: [[u8; UDP_BUF]; NSOCK] = [[0u8; UDP_BUF]; NSOCK];
static mut UDP_TX_META: [[udp::PacketMetadata; UDP_PKTS]; NSOCK] =
    [[udp::PacketMetadata::EMPTY; UDP_PKTS]; NSOCK];
static mut UDP_TX_DATA: [[u8; UDP_BUF]; NSOCK] = [[0u8; UDP_BUF]; NSOCK];
/// SOCK-3: per-slot TCP stream ring buffers (BSS, borrowed `&'static mut` exactly once when a
/// TCP socket is built into free slot `sid`, released back when it is removed).
static mut TCP_RX_DATA: [[u8; TCP_BUF]; NTCP] = [[0u8; TCP_BUF]; NTCP];
static mut TCP_TX_DATA: [[u8; TCP_BUF]; NTCP] = [[0u8; TCP_BUF]; NTCP];

/// SOCK-3: per-slot GENERATION counter — the recycled-slot fence carried into the socket handle's
/// value word `(gen << 32) | (sid + 1)` (the U11x file-id discipline). Bumped every time a slot is
/// freed (`stack_close` / `free_row_sockets`), so a stale handle carrying an OLD gen fails
/// `socket_desc_validate` after the slot is first-fit-reused by a different socket — no rebind. This
/// is the SOCK-2-review REQUIRED fold: it makes a transferable socket (a future `SYS_CAP`/`SYS_XFER`
/// arc) safe by construction, and closes the UAF the moment a socket outlives its registry slot.
static SOCK_GEN: [AtomicU32; NSOCK] = [const { AtomicU32::new(0) }; NSOCK];

/// NETCLOCK (B335) M2: the stack's clock — REAL milliseconds. It was a counter bumped once per poll
/// ("iteration-driven, clock-free"), so at ~1M polls/s on the USB dongle smoltcp's ARP and DHCP timers ran
/// ~1000x the wall and the link carried a DISCOVER/ARP storm (boot 20: tx=58380, 269/s, nothing received).
/// `clock::uptime_ms` is the TSC-backed monotonic (it advances with IF clear, unlike the APIC tick); the
/// raw TSC over the `hw_wait_budget` rate stands in before calibration. Clamped never to step back.
/// ARMNET (B346): the body moved to `clock::stack_ms`, the one stack clock both arches share.
fn now_ms() -> i64 {
    crate::clock::stack_ms()
}
/// NETCLOCK M2: when smoltcp next asked to be polled (`now_ms` scale; 0 = now). Written by `poll_now`
/// from `Interface::poll_delay`; `kick` brings it forward after a socket enqueue.
static NEXT_POLL_MS: AtomicI64 = AtomicI64::new(0);
/// Nothing scheduled (`poll_delay` = None): look again once a second. Never closer than 1 ms (a TX ring
/// in back-pressure keeps `poll_delay` at 0 until the controller drains it).
const IDLE_POLL_MS: i64 = 1_000;
const MIN_POLL_MS: i64 = 1;

/// Which transport a registry slot backs. A UDP handle handed to a stream syscall (or vice versa)
/// is rejected on this tag BEFORE any `get_mut::<T>` (smoltcp's typed accessor PANICS on a mismatch).
/// SOCK-7: a `Tcp` slot carries the INDEX of the static stream-buffer set its socket was built from —
/// decoupled from the reg-slot index so an accepted connection can be PEELED into a fresh reg slot
/// while keeping the buffers its established smoltcp socket already owns (the persistent-listener seam).
#[derive(Clone, Copy, PartialEq, Eq)]
enum SockKind {
    Udp,
    /// TCP, holding the `TCP_RX_DATA`/`TCP_TX_DATA` buffer-set index the socket was built from.
    Tcp(usize),
}

/// The persistent stack singleton. Its fields (incl. the 3 KiB device RX/TX scratch)
/// live in BSS via this static, so nothing large sits on the caller's stack.
struct SmolStack {
    iface: Interface,
    sockets: SocketSet<'static>,
    dev: SmolPhy,
    /// socket-id (index) → (smoltcp handle, owning HANDLES row, transport kind). `None` = free slot.
    reg: [Option<(SocketHandle, usize, SockKind)>; NSOCK],
    /// SOCK-7: which TCP stream-buffer sets are in use. Decoupled from the reg-slot index so a
    /// re-armed listener can take a FRESH buffer set while the peeled connection keeps the set its
    /// established socket already owns. `true` = the `TCP_RX_DATA`/`TCP_TX_DATA[i]` set is borrowed.
    tcp_buf_used: [bool; NTCP],
    /// SOCKCLOSE (SR10740): the closed connections still saying goodbye.
    closing: [Option<Closing>; NTCP],
    /// SOCK-7: the port each reg slot listens on (recorded by `stack_listen`), so `stack_accept`'s
    /// re-arm knows which port to re-listen on after peeling an accepted connection. `0` = not a listener.
    listen_port: [u16; NSOCK],
    /// SOCK-5: the kernel-internal DHCPv4 client socket (in the reserved storage slot, NOT in `reg`).
    /// `dhcp_acquire` (from `init()`, one-shot, chunked) drives it to a lease that replaces the
    /// build-time static config.
    dhcp: Option<SocketHandle>,
}

/// SOCKCLOSE (SR10740): one closed TCP connection: its smoltcp socket, the stream-buffer set that socket borrows, and when
/// (`now_ms`) the wait for the peer ends.
#[derive(Clone, Copy)]
struct Closing {
    handle: SocketHandle,
    buf: usize,
    until: i64,
    reset: bool,
}
/// How long a peer has to answer a FIN (smoltcp's own TIME-WAIT is as long), and how long a reset then has to leave.
const CLOSE_MS: i64 = 10_000;
const RESET_MS: i64 = 1_000;

static STACK: StackLock = StackLock(SpinMutex::new(None));

/// NETDEVLOCK (LEDGER SR10339): `STACK`'s lock. A hold is one poll of the interface: too long to mask. Its holders are
/// preemptible kernel tasks as well as ring-3 calls (interrupts masked), so a waiter must never spin: it would keep a
/// same-core holder from running. The rule sits in the type: `lock` tries, and SLEEPS one tick between two tries, with the
/// caller's interrupt state given back afterwards. Three duties for callers: never sleep while holding it (a sleeper can be
/// retired, and the lock with it); never call `lock` where sleeping is not allowed — the one such place, a program's
/// teardown, leaves its row in [`ROWS_GONE`] instead; and hold no half-made state across `lock` that only the caller can
/// undo, because a task killed in that sleep never returns.
struct StackLock(SpinMutex<Option<SmolStack>>);

impl StackLock {
    fn lock(&self) -> crate::sync::MutexGuard<'_, Option<SmolStack>> {
        loop {
            if let Some(g) = self.try_lock() {
                return g;
            }
            rest();
        }
    }

    /// Every way in first frees the sockets of the rows that ended, and the kernel-owned ones of reaped tasks, so no caller ever sees a dead owner's socket.
    fn try_lock(&self) -> Option<crate::sync::MutexGuard<'_, Option<SmolStack>>> {
        let mut g = self.0.try_lock()?;
        if self.0.take_poison() {
            stack_broken(&mut g);
        }
        if ROWS_GONE.iter().any(|w| w.load(Ordering::Acquire) != 0) {
            for (i, w) in ROWS_GONE.iter().enumerate() {
                let mut bits = w.swap(0, Ordering::AcqRel);
                while bits != 0 {
                    if let Some(stack) = g.as_mut() {
                        free_row(stack, i * 32 + bits.trailing_zeros() as usize);
                    }
                    bits &= bits - 1;
                }
            }
        }
        for sid in 0..NSOCK {
            if KERNEL_TID[sid].load(Ordering::Acquire) == DEAD {
                if let Some(stack) = g.as_mut() {
                    close_in(stack, sid); // READSIDE13: opened by a kernel exchange whose task was reaped
                }
            }
        }
        Some(g)
    }
}

/// Handle rows whose program ended and whose sockets are not freed yet, one bit per row (`procslot::SHARED_ROW` included).
static ROWS_GONE: [AtomicU32; crate::procslot::SHARED_ROW / 32 + 1] = [const { AtomicU32::new(0) }; crate::procslot::SHARED_ROW / 32 + 1];

/// SR10439: the last holder was ended in the middle of a poll, so nothing in the stack can be trusted. Every socket goes (its
/// generation moves on, so each old handle is refused) and [`service_poll`] builds a new stack, which asks for its lease again.
fn stack_broken(g: &mut Option<SmolStack>) {
    core::mem::forget(g.take()); // half-changed: its own Drop would walk it
    for i in 0..NSET {
        // SAFETY: under `STACK`, and the only borrower was the stack forgotten above. Written, not assigned: no Drop runs.
        unsafe { core::ptr::write(core::ptr::addr_of_mut!(SOCK_SET_STORAGE).cast::<SocketStorage<'static>>().add(i), SocketStorage::EMPTY) };
    }
    for sid in 0..NSOCK {
        KERNEL_TID[sid].store(0, Ordering::Release);
        LOOKUP[sid].store(0, Ordering::Release);
        SOCK_GEN[sid].fetch_add(1, Ordering::AcqRel);
    }
    LEASED.store(false, Ordering::Relaxed);
    CLOSING_UNTIL_MS.store(0, Ordering::Release);
    NEXT_POLL_MS.store(0, Ordering::Relaxed);
    REBUILD.store(true, Ordering::Release);
    serial_println!("[net] the socket stack was left half-changed by an ended task: all sockets closed, a new stack is built");
}

/// The stack was dropped by [`stack_broken`]: [`service_poll`] builds the next one.
static REBUILD: AtomicBool = AtomicBool::new(false);

/// One tick off the core between two tries. Under a preempt-off span (ZEOLITEHOG SR10256: never a sleep there) and off a task
/// (the boot path) it is one spin.
fn rest() {
    if crate::arch::sched::current_id().is_some() && !crate::arch::sched::preemptoff::witness().0 {
        crate::arch::sched::sleep_ticks(1);
    } else {
        core::hint::spin_loop();
    }
}

/// Build the persistent stack ONCE (idempotent). Constructs the interface + empty
/// `SocketSet` from the static storage and moves them into `STACK`. Called from the
/// BSP-main-loop witness and the launcher (both large-stack, shallow-chain) BEFORE any
/// ring-3 `sys_socket`, so the one-time construction transient never lands on a ring-3
/// task's syscall stack. `false` if there is no NIC yet.
fn ensure_stack(guard: &mut Option<SmolStack>) -> bool {
    if guard.is_some() {
        return true;
    }
    let Some((mac, our_ip, _up)) = e1000::hw_addr() else {
        return false;
    };
    let mut dev = SmolPhy::with_observer(ArpSnoop::new([0; 4]));
    let mut config = Config::new(HardwareAddress::Ethernet(EthernetAddress(mac)));
    config.random_seed = 0x5343_4B32; // "SCK2"
    let iface = Interface::new(config, &mut dev, Instant::from_millis(0));
    // SAFETY: the storage statics are borrowed `&'static mut` EXACTLY ONCE, here, under
    // the `STACK` lock with `guard` proven `None` — no aliasing. `SocketSet::new` retains
    // the borrow for the singleton's life; per-socket buffers are borrowed disjointly in
    // `stack_open` (a free `reg` slot ⇒ its buffer set is unborrowed).
    let storage: &'static mut [SocketStorage<'static>] =
        unsafe { &mut *core::ptr::addr_of_mut!(SOCK_SET_STORAGE) };
    let mut sockets = SocketSet::new(storage);
    // The DHCP socket takes the reserved (last) storage slot and is NOT recorded in `reg`, so
    // it never counts against ring-3 socket allocation and no `stack_open*`/`free_row_sockets` touches it.
    let dhcp_handle = sockets.add(dhcpv4::Socket::new()); { lease_buffer(&mut sockets, dhcp_handle); } // STATIONLEASE (B862): the DHCP socket keeps the last received payload, so the ACK's option 51 is readable (LINE-NEUTRAL). LEASERENEW (B888): every smolnet image, un-gated from wifi10 — smoltcp says a same-config renewal only with this buffer
    let mut stack = SmolStack {
        iface,
        sockets,
        dev,
        reg: [None; NSOCK],
        tcp_buf_used: [false; NTCP],
        closing: [None; NTCP],
        listen_port: [0; NSOCK],
        dhcp: Some(dhcp_handle),
    };
    // The static lease + slirp gateway are applied AT BUILD (review fix): any first-touch —
    // including a lazy ring-3 `sys_socket` on a boot where no launcher pre-built the stack — gets a
    // configured, working interface with NO pump under the lock and nothing on the syscall stack.
    // The DHCP acquisition that REPLACES this config runs only from `init()` (the large-stack boot
    // path), chunked with lock releases — see `dhcp_acquire`.
    apply_ipv4_config(
        &mut stack,
        Ipv4Cidr::new(Ipv4Address::new(our_ip[0], our_ip[1], our_ip[2], our_ip[3]), 24),
        Ipv4Address::new(GATEWAY_IP[0], GATEWAY_IP[1], GATEWAY_IP[2], GATEWAY_IP[3]),
    );
    *guard = Some(stack);
    true
}

/// Apply an IPv4 address + default route to the persistent interface, replacing any prior config
/// (the one config surface — `ensure_stack`'s static build config and `dhcp_acquire`'s lease both
/// route through here).
fn apply_ipv4_config(stack: &mut SmolStack, cidr: Ipv4Cidr, gw: Ipv4Address) {
    stack.iface.update_ip_addrs(|addrs| {
        addrs.clear();
        let _ = addrs.push(IpCidr::Ipv4(cidr));
    });
    let _ = stack.iface.routes_mut().remove_default_ipv4_route();
    let _ = stack.iface.routes_mut().add_default_ipv4_route(gw);
    // SNTP-X86: record the live default gateway so the SNTP client can target it (a DHCP lease's router
    // replaces the static slirp gateway here). Packed big-endian into an atomic (0 = never configured).
    let o = gw.octets();
    CURRENT_GW.store(u32::from_be_bytes([o[0], o[1], o[2], o[3]]), Ordering::Relaxed);
}

/// SNTP-X86: the live default gateway (big-endian octets), updated by every `apply_ipv4_config`. The SNTP
/// client targets it as the time source (slirp's usernet gateway 10.0.2.2 answers as a router; a DHCP
/// lease's router option replaces it). `0` = never configured — the client falls back to `GATEWAY_IP`.
static CURRENT_GW: AtomicU32 = AtomicU32::new(0);
/// USBNET4 M3: true only once a DHCP lease was applied (the static slirp config does not count).
static LEASED: AtomicBool = AtomicBool::new(false);

/// The current SNTP time-source target: the live default gateway, or the static slirp gateway before any
/// config. When DNS is available (SOCK-8), the SNTP client prefers a resolved `pool.ntp.org`; this gateway
/// is the fallback SNTP responder — on real hardware behind a router that runs NTP, or a LAN time server.
fn sntp_target() -> [u8; 4] {
    match CURRENT_GW.load(Ordering::Relaxed) {
        0 => GATEWAY_IP,
        v => v.to_be_bytes(),
    }
}

/// SOCK-8: the DHCP-provided DNS server (big-endian octets), recorded by `dhcp_acquire` from the lease's
/// `dhcpv4::Config::dns_servers` (first entry). `0` = no lease / the lease offered no DNS option — the
/// resolver then falls back to querying the gateway. (slirp's DHCP offers 10.0.2.3, its built-in forwarder.)
static CURRENT_DNS: AtomicU32 = AtomicU32::new(0);

/// SOCK-8: the resolver's nameserver target — the DHCP-provided DNS server if the boot lease carried one,
/// else the live default gateway (`sntp_target`'s gateway). On slirp this resolves to 10.0.2.3 (the lease's
/// DNS option), which forwards to the host resolver; on real hardware it is the LAN/ISP nameserver.
fn dns_server() -> [u8; 4] {
    match CURRENT_DNS.load(Ordering::Relaxed) {
        0 => sntp_target(),
        v => v.to_be_bytes(),
    }
}

/// SOCK-5 (shaped by the review fix): run the interface's DHCPv4 client to a lease and apply it —
/// **chunked**, releasing the `STACK` lock every `TCP_CHUNK` poll iterations (the same SOCK-2-review
/// discipline the TCP connect pump follows) so a concurrent socket syscall on another CPU never spins
/// on the lock for the whole acquisition, and never holding it for more than one chunk on this
/// IF-masked CPU. One-shot (`DHCP_ATTEMPTED`) and called only from `init()` — the large-stack boot
/// path; a lazy ring-3-first-touch `ensure_stack` never runs this (it applies the static config at
/// build), so the acquisition can never land on a 16 KiB syscall stack. On a lease the static config
/// is REPLACED (address + router, `apply_ipv4_config`); on a silent server (budget exhausted) the
/// static fallback simply stands. Emits the SOCK-5 witness line exactly once either way.
fn dhcp_acquire() {
    if DHCP_ATTEMPTED.swap(true, Ordering::AcqRel) {
        return;
    }
    // NETCLOCK: a wall-bounded wait (STACK released between polls); the DISCOVER goes out on the first due
    // poll and is retransmitted on smoltcp's own timer in REAL seconds, not once per 10k loop iterations.
    DHCP_UNTIL_MS.store(now_ms() + DHCP_WAIT_MS, Ordering::Release);
    kick();
    let got = pump_until(DHCP_WAIT_MS, dhcp_event);
    DHCP_UNTIL_MS.store(0, Ordering::Release);

    let mut g = STACK.lock();
    let Some(stack) = g.as_mut() else { return };
    if let Some((cidr, router, dns_srv)) = got {
        dhcp_apply(stack, cidr, router, dns_srv);
    } else {
        // The build-time static config stands untouched; report it honestly.
        let (addr, plen) = match stack.iface.ip_addrs().first() {
            Some(IpCidr::Ipv4(c)) => (c.address().octets(), c.prefix_len()),
            _ => ([0, 0, 0, 0], 0),
        };
        serial_println!(
            ":: SOCK-5: smoltcp dhcpv4 no offer — static fallback stands {}.{}.{}.{}/{} gw {} — witness INCOMPLETE ::",
            addr[0], addr[1], addr[2], addr[3], plen,
            e1000::fmt_ip(&GATEWAY_IP)
        );
    }
}

/// SOCK-5: apply a lease (address + router replace the static config; the DNS server is recorded) and
/// print the lease witness. From `dhcp_acquire`, or from `service_poll` when the lease lands later.
fn dhcp_apply(stack: &mut SmolStack, cidr: Ipv4Cidr, router: Option<Ipv4Address>, dns_srv: Option<Ipv4Address>) {
    let gw = router.unwrap_or(Ipv4Address::new(
        GATEWAY_IP[0],
        GATEWAY_IP[1],
        GATEWAY_IP[2],
        GATEWAY_IP[3],
    ));
    apply_ipv4_config(stack, cidr, gw);
    UNLEASED.store(false, Ordering::Release);
    LEASED.store(true, Ordering::Relaxed); { let o = cidr.address().octets(); LEASE_IP.store(u32::from_be_bytes([o[0], o[1], o[2], o[3]]), Ordering::Relaxed); } // STATUSTRAY (B426): the leased address, for the network item's menu
    // SOCK-8: record the leased DNS server (if any) so the resolver targets the real nameserver.
    if let Some(d) = dns_srv {
        let o = d.octets();
        CURRENT_DNS.store(u32::from_be_bytes([o[0], o[1], o[2], o[3]]), Ordering::Relaxed);
    }
    let addr = cidr.address().octets();
    crate::callout::post(b"system", b"Network connected", alloc::format!("Address {}.{}.{}.{} (DHCP lease)", addr[0], addr[1], addr[2], addr[3]).as_bytes(), b"", 0, b""); // NOTIFY (B418): NETCLOCK's lease is a notification
    serial_println!(
        ":: SOCK-5: smoltcp dhcpv4 lease {}.{}.{}.{}/{} gw {} — witness OK ::",
        addr[0], addr[1], addr[2], addr[3], cidr.prefix_len(),
        e1000::fmt_ip(&gw.octets())
    );
}

/// Until when each waiter waits for a reply through smoltcp on the e1000's one receive ring; 0 = a free place. Times, not a
/// count: a task killed in its wait clears nothing, and its place is free again when its time has passed. One place each
/// (SR10439): a wait that ends clears its own claim, never another's.
static WAIT_UNTIL_MS: [AtomicI64; 16] = [const { AtomicI64::new(0) }; 16];
/// The latest end among waiters that found every place taken: never cleared early.
static WAIT_MORE_MS: AtomicI64 = AtomicI64::new(0);

/// Until when a closed connection waits for its peer's last words (SOCKCLOSE SR10743); 0 = none does.
static CLOSING_UNTIL_MS: AtomicI64 = AtomicI64::new(0);
/// Its share of the ring (SR10748): so much of each second is the closing connections', the rest the other engine's. A peer
/// that never answers, or a program that closes in a loop, no longer shuts that engine out; the last words it takes in its
/// share are sent again.
const CLOSING_SHARE_MS: i64 = 750;

/// The lease is lost and no new one is here (SR11010): the machine has no address, so every frame is the DHCP socket's. The
/// other engine took each offer and dropped it.
static UNLEASED: AtomicBool = AtomicBool::new(false);

/// `e1000::service_net` asks: are the frames in the ring a waiter's?
pub fn waiting() -> bool {
    let now = now_ms();
    UNLEASED.load(Ordering::Acquire) || WAIT_UNTIL_MS.iter().chain([&WAIT_MORE_MS]).any(|w| now < w.load(Ordering::Acquire))
        || (now < CLOSING_UNTIL_MS.load(Ordering::Acquire) && now.rem_euclid(1_000) < CLOSING_SHARE_MS)
}

/// A wait to `deadline` begins; [`wait_over`] ends it with the place this returns.
fn wait_from(deadline: i64) -> Option<usize> {
    let now = now_ms();
    let free = WAIT_UNTIL_MS.iter().position(|w| {
        let had = w.load(Ordering::Acquire);
        had <= now && w.compare_exchange(had, deadline, Ordering::AcqRel, Ordering::Acquire).is_ok()
    });
    if free.is_none() {
        WAIT_MORE_MS.fetch_max(deadline, Ordering::AcqRel);
    }
    free
}

fn wait_over(claim: Option<usize>, deadline: i64) {
    if let Some(i) = claim {
        let _ = WAIT_UNTIL_MS[i].compare_exchange(deadline, 0, Ordering::AcqRel, Ordering::Acquire); // passed and taken again: another's
    }
}

/// NETCLOCK M2: a socket just queued data or opened a connection — the next gated poll is due now.
fn kick() {
    NEXT_POLL_MS.store(0, Ordering::Relaxed);
}

/// NETCLOCK M2: is a received frame waiting? e1000: the next RX descriptor's DD bit. USB: the RX ring, and
/// with `drive` (a pump, where the main loop's controller pass is not running) one paced controller pass first.
fn rx_ready(drive: bool) -> bool {
    if e1000::rx_ready() {
        return true;
    }
    #[cfg(feature = "usbnet")]
    if crate::drivers::xhci::usbnet::rx_ready(drive) {
        return true;
    }
    #[cfg(feature = "wifi10")] if crate::wifi::data::rx_ready() { return true; } #[cfg(feature = "wifi")] if crate::drivers::mt7925::rx_pending() { return true; } let _ = drive; // MT7925S9 (zenbook-ledger Z46): a frame waiting on the MT7925 link's RX ring 2 (LINE-NEUTRAL). WIFIDHCP (B831): a data frame kept by the Wi-Fi station (LINE-NEUTRAL)
    false
}

/// NETCLOCK M2: the poll gate — smoltcp's own `poll_delay` has run out, or a frame arrived.
fn poll_due(drive: bool) -> bool {
    now_ms() >= NEXT_POLL_MS.load(Ordering::Relaxed) || rx_ready(drive)
}

/// NETCLOCK M2: THE poll of the persistent interface: at the real clock, counted, and the next one
/// scheduled from smoltcp's `poll_delay`. Split-borrows the `SmolStack` fields so `iface.poll` gets
/// `&mut dev` + `&mut sockets` disjointly. Callers hold `STACK` and decided the poll is due (or kicked).
fn poll_now(stack: &mut SmolStack) {
    let now = now_ms();
    closing_due(stack, now);
    let SmolStack { iface, sockets, dev, .. } = &mut *stack;
    iface.poll(Instant::from_millis(now), dev, sockets);
    closing_done(stack);
    let SmolStack { iface, sockets, .. } = stack;
    crate::net_tick::note_poll();
    let after = now_ms();
    let delay = match iface.poll_delay(Instant::from_millis(after), sockets) {
        Some(d) => (d.total_millis() as i64).max(MIN_POLL_MS),
        None => IDLE_POLL_MS,
    };
    NEXT_POLL_MS.store(after + delay, Ordering::Relaxed);
}

/// NETCLOCK M2/M4: drive the persistent stack until `check` answers or `budget_ms` of wall time passes.
/// `STACK` is held for ONE gated poll plus the check and RELEASED between iterations (M4: every TCP and UDP
/// pump, not only `stack_recvfrom`), so the main loop's `net_tick` and another core's socket syscall get it
/// between any two polls. `check` runs on the first pass even when no poll is due (a reply may already be
/// buffered), after every poll and after every sleep: another caller's poll may have brought the reply, and the socket may
/// have been closed (NETDEVLOCK; on a quiet wire the next due poll is far off). Between polls the caller PARKS one tick (`sleep_ticks(1)`, NETYIELD) with `STACK` released — legal in the IF-masked syscall
/// handler (SYS_SLEEP_MS's path), a no-op off a scheduled task (the BSP boot path then spins as before); the deadline is the wall clock. `None` = budget spent (or no stack).
/// NETDEVLOCK (SR10339): `None` also when `STACK` stayed busy to the deadline, or when the task is being killed: the caller then
/// cleans up and returns, and the syscall boundary retires it. Nothing in the loop spins for a lock a task on this core may hold.
fn pump_until<T>(budget_ms: i64, check: impl FnMut(&mut SmolStack) -> Option<T>) -> Option<T> {
    let deadline = now_ms() + budget_ms;
    let claim = wait_from(deadline);
    let r = pump_to(deadline, budget_ms, check);
    wait_over(claim, deadline);
    r
}

fn pump_to<T>(deadline: i64, budget_ms: i64, mut check: impl FnMut(&mut SmolStack) -> Option<T>) -> Option<T> {
    let slept = crate::arch::sched::current_id().is_some(); // off a task the sleep below returns at once: gated as before
    let mut first = true;
    loop {
        let due = poll_due(true);
        if first || due || slept {
            if let Some(mut g) = STACK.try_lock() {
                let stack = g.as_mut()?;
                if due {
                    poll_now(stack);
                }
                if let Some(v) = check(stack) {
                    return Some(v);
                }
                first = false;
            }
        }
        if now_ms() >= deadline {
            if budget_ms > ACCEPT_E1000_MS {
                PUMP_CAPPED.fetch_add(1, Ordering::Relaxed); // a real wait ran out (not the per-pass accept window)
            }
            return None;
        }
        if crate::arch::sched::current_kill_armed() {
            return None;
        }
        rest(); // NETYIELD (SR10247 round 3): was a spin, which held the caller's core, IF masked, up to RECV_MS inside SYS_RECVFROM / SYS_RECV / SYS_CONNECT
    }
}

/// NETCLOCK M2: the idle service, once per main-loop pass (`e1000::service_net`). One poll when smoltcp
/// asked for one or a frame is waiting — never per pass — and a DHCP lease that lands after `dhcp_acquire`
/// gave up is applied here. Never spins on `STACK` (another core's syscall may hold it: next pass).
pub fn service_poll() { #[cfg(feature = "wifi")] if crate::drivers::mt7925::down_take() { let _ = dhcp_reset(); } // S9WATCH (zenbook-ledger Z56): the MT7925 link the stack rode ended (deauth, disassoc, beacon loss, a later scan/join): the ONE DHCP socket reset through the existing hook (STATIONREJOIN's), so the held lease is dropped (`dhcp_lost`) — once per loss this waits for STACK (dhcp_reset's lock) (LINE-NEUTRAL)
    if !poll_due(false) {
        return;
    }
    let Some(mut g) = STACK.try_lock() else { return };
    if g.is_none() && REBUILD.load(Ordering::Acquire) && ensure_stack(&mut g) {
        REBUILD.store(false, Ordering::Release);
    }
    let Some(stack) = g.as_mut() else { return };
    poll_now(stack);
    if now_ms() < DHCP_UNTIL_MS.load(Ordering::Relaxed) || !DHCP_ATTEMPTED.load(Ordering::Relaxed) { // LEASERENEW (B888): the drain no longer stops at the first lease (a renewal's Configured, a lost lease's Deconfigured); `dhcp_event`'s `stack.dhcp?` is the check that a socket still answers (LINE-NEUTRAL)
        return;
    }
    if let Some((cidr, router, dns)) = dhcp_event(stack) {
        dhcp_renew(stack, cidr, router, dns); // LEASERENEW (B888): the first lease applies through dhcp_apply as before; a later Configured is a renewal (LINE-NEUTRAL)
    } dhcp_lost(stack); // LEASERENEW (B888): a held lease's Deconfigured drops the address (LINE-NEUTRAL)
}

/// NETCLOCK: until when a `dhcp_acquire` is pumping (it owns the DHCP socket's events until it returns); 0 = none. A time,
/// not a flag (NETDEVLOCK SR10339): the pump sleeps, and a task killed there never clears a flag.
static DHCP_UNTIL_MS: AtomicI64 = AtomicI64::new(0);

/// The DHCP socket's lease event, if one is pending: (address, router, first DNS server).
fn dhcp_event(stack: &mut SmolStack) -> Option<(Ipv4Cidr, Option<Ipv4Address>, Option<Ipv4Address>)> {
    let h = stack.dhcp?;
    match stack.sockets.get_mut::<dhcpv4::Socket>(h).poll() {
        Some(dhcpv4::Event::Configured(cfg)) => { { lease_note(&cfg); } Some((cfg.address, cfg.router, cfg.dns_servers.first().copied())) } // STATIONLEASE (B862): the lease seconds noted from the Config this drain already takes (LINE-NEUTRAL; LEASERENEW B888: every smolnet image)
        Some(dhcpv4::Event::Deconfigured) => { if LEASED.load(Ordering::Relaxed) { DHCP_LOST.store(true, Ordering::Relaxed); } None } None => None, // LEASERENEW (B888): a Deconfigured while a lease is held is a lost lease (LEASED is false at boot, so the fresh socket's first Deconfigured marks nothing)
    }
}

/// Build the persistent stack now (idempotent) on the CALLER's stack — call this from a large-stack,
/// shallow-chain context (the BSP main loop or a launcher task) BEFORE any ring-3 `sys_socket`, so the
/// one-time ~4 KiB construction transient never lands on a ring-3 task's syscall stack. `false` if no NIC.
pub fn init() -> bool {
    let ok = {
        let mut g = STACK.lock();
        ensure_stack(&mut g)
    };
    if ok {
        // SOCK-5 (review fix): the DHCP acquisition runs HERE — the large-stack boot path — one-shot,
        // with the STACK lock released between bounded chunks. Never from ensure_stack.
        dhcp_acquire();
    }
    ok
}

/// SOCKLIMIT (SR10747): why no socket was given. A program can tell its own limit from a full machine from no network.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    NoNetwork,
    Program,
    Machine,
}

impl Refused {
    /// -ENODEV, -EMFILE, -ENFILE.
    pub fn errno(self) -> i64 {
        match self {
            Refused::NoNetwork => una_abi::ENODEV,
            Refused::Program => -24,
            Refused::Machine => -23,
        }
    }
}

/// Sockets in use whose owner is `mine`.
fn held(stack: &SmolStack, mine: impl Fn(usize) -> bool) -> usize {
    stack.reg.iter().flatten().filter(|(_, o, _)| mine(*o)).count()
}

/// SOCKLIMIT (SR10741): a free slot `owner` may have: a program within [`ROW_MAX`] and [`RING3_MAX`], its lookups within
/// [`LOOKUP_MAX`], the kernel any.
fn slot_for(stack: &SmolStack, owner: usize) -> Result<usize, Refused> {
    if owner != usize::MAX {
        let sock = owner < LOOKUP_OWNER;
        if held(stack, |o| o == owner) >= if sock { ROW_MAX } else { LOOKUP_MAX } {
            return Err(Refused::Program);
        }
        if (sock && held(stack, |o| o < LOOKUP_OWNER) >= RING3_MAX) || held(stack, |o| o != usize::MAX) >= NSOCK - KERNEL_MIN {
            return Err(Refused::Machine);
        }
    }
    stack.reg.iter().position(|s| s.is_none()).ok_or(Refused::Machine)
}

/// Allocate a UDP socket in the persistent set, owned by HANDLES row `owner`. Builds the
/// socket from the free slot's STATIC packet buffers and records the smoltcp handle.
/// Returns the socket-id (the `reg` index) or `None` if all `NSOCK` slots are in use, `owner` is at its limit, or there is no NIC.
pub fn stack_open(owner: usize) -> Option<usize> {
    Sock::open(owner, false).ok()
}

fn open_udp(stack: &mut SmolStack, owner: usize) -> Result<usize, Refused> {
    let sid = slot_for(stack, owner)?;
    if !make_room(stack) {
        return Err(Refused::Machine);
    }
    // SAFETY: `sid` is a free `reg` slot, so buffer set `sid` is not borrowed by any live
    // socket; borrow its four static buffers `&'static mut` disjointly (distinct statics,
    // distinct indices) to build the socket, which then OWNS the borrows until removed.
    // `addr_of_mut!(STATIC[sid])` names the element as a PLACE (no intermediate reference),
    // then `from_raw_parts_mut` re-forms the slice — avoiding an autoref through a raw deref.
    let (rx_meta, rx_data, tx_meta, tx_data): (
        &'static mut [udp::PacketMetadata],
        &'static mut [u8],
        &'static mut [udp::PacketMetadata],
        &'static mut [u8],
    ) = unsafe {
        (
            core::slice::from_raw_parts_mut(
                core::ptr::addr_of_mut!(UDP_RX_META[sid]) as *mut udp::PacketMetadata,
                UDP_PKTS,
            ),
            core::slice::from_raw_parts_mut(
                core::ptr::addr_of_mut!(UDP_RX_DATA[sid]) as *mut u8,
                UDP_BUF,
            ),
            core::slice::from_raw_parts_mut(
                core::ptr::addr_of_mut!(UDP_TX_META[sid]) as *mut udp::PacketMetadata,
                UDP_PKTS,
            ),
            core::slice::from_raw_parts_mut(
                core::ptr::addr_of_mut!(UDP_TX_DATA[sid]) as *mut u8,
                UDP_BUF,
            ),
        )
    };
    let socket = udp::Socket::new(
        udp::PacketBuffer::new(rx_meta, rx_data),
        udp::PacketBuffer::new(tx_meta, tx_data),
    );
    let handle = stack.sockets.add(socket);
    stack.reg[sid] = Some((handle, owner, SockKind::Udp)); kernel_owner_note(sid, owner);
    Ok(sid)
}

/// NETDEVLOCK (LEDGER SR10339): one caller's claim on a socket: slot, owning row, generation. Every wait in this file sleeps
/// with `STACK` free, and so does `STACK.lock()` itself, so the slot may have been closed, opened again or handed to another
/// row by the time the caller has the lock: each lookup asks all three again ([`live`]). A ring-3 call passes what its
/// handle said (`syscall::socket_of`); the kernel's own exchanges pass the slot they opened (no row asked).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sock {
    pub sid: usize,
    row: Option<usize>,
    generation: u32,
}

impl Sock {
    pub fn of(row: usize, sid: usize, generation: u32) -> Sock {
        Sock { sid, row: Some(row), generation }
    }

    /// A new socket of `owner`'s (its slot, [`stack_open`] and [`stack_open_tcp`]), or why there is none.
    pub fn open(owner: usize, tcp: bool) -> Result<usize, Refused> {
        let mut g = STACK.lock();
        if !ensure_stack(&mut g) {
            return Err(Refused::NoNetwork);
        }
        let stack = g.as_mut().ok_or(Refused::NoNetwork)?;
        if tcp { open_tcp(stack, owner) } else { open_udp(stack, owner) }
    }

    /// [`stack_recv`] for a program. `None`: the socket was closed under the wait, by another thread or its program's end. That is
    /// no end of stream: the caller would take a cut answer for a whole one (SR10747).
    pub fn recv(self, out: &mut [u8]) -> Option<RecvOutcome> {
        recv_or_gone(self, out)
    }

    /// [`resolve`] for a program.
    pub fn lookup(host: &str) -> Result<Option<[u8; 4]>, ()> {
        lookup(host, true)
    }

    /// SOCKLIMIT (SR10746): may `row` be handed one more socket?
    pub fn room(row: usize) -> bool {
        STACK.lock().as_ref().is_none_or(|stack| held(stack, |o| o == row) < ROW_MAX)
    }
}

impl From<usize> for Sock {
    fn from(sid: usize) -> Sock {
        Sock { sid, row: None, generation: sock_gen(sid) }
    }
}

/// The registry row of `s` if it is still the caller's.
fn live(stack: &SmolStack, s: Sock) -> Option<(SocketHandle, SockKind)> {
    let (handle, owner, kind) = (*stack.reg.get(s.sid)?)?;
    (sock_gen(s.sid) == s.generation && s.row.is_none_or(|r| r == owner)).then_some((handle, kind))
}

/// [`live`], and UDP: a TCP handle routed to a datagram call is rejected here, before smoltcp's typed accessor panics.
fn udp_handle(stack: &SmolStack, s: Sock) -> Option<SocketHandle> {
    live(stack, s).filter(|(_, k)| *k == SockKind::Udp).map(|(h, _)| h)
}

/// Bind socket `sid` to a local UDP `port`. `Ok(())` or `Err(())` (already bound / port 0
/// / unknown sid / the port of a live lookup, whose answers it would take). Idempotent-unfriendly by smoltcp design
/// (rebinding an open socket errors).
pub fn stack_bind(sock: impl Into<Sock>, port: u16) -> Result<(), ()> {
    let s: Sock = sock.into();
    let mut g = STACK.lock();
    let stack = g.as_mut().ok_or(())?;
    let handle = udp_handle(stack, s).ok_or(())?;
    if (0..NSOCK).any(|i| i != s.sid && LOOKUP[i].load(Ordering::Acquire) != 0 && udp_port(stack, i) == Some(port)) {
        return Err(());
    }
    stack.sockets.get_mut::<udp::Socket>(handle).bind(port).map_err(|_| ())
}

/// Queue `payload` to `ip:port` on socket `sid` and pump a short bounded loop to kick ARP
/// + egress. `Ok(len)` once queued (best-effort egress), or `Err(())` (socket can't send /
/// buffer full / unbound / unknown sid) → the syscall maps that to `-EAGAIN`.
pub fn stack_sendto(sock: impl Into<Sock>, ip: [u8; 4], port: u16, payload: &[u8]) -> Result<usize, ()> {
    let s: Sock = sock.into();
    let sid = s.sid;
    let _ = sid;
    #[cfg(feature = "usbdebug")]
    serial_println!("[net] poll enter op=sendto sid={} len={} masked={}", sid, payload.len(), !x86_64::instructions::interrupts::are_enabled() as u8);
    let r = stack_sendto_inner(s, ip, port, payload);
    #[cfg(feature = "usbdebug")]
    serial_println!("[net] poll exit op=sendto sid={} ok={}", sid, r.is_ok() as u8);
    r
}
fn stack_sendto_inner(s: Sock, ip: [u8; 4], port: u16, payload: &[u8]) -> Result<usize, ()> {
    let mut g = STACK.lock();
    let stack = g.as_mut().ok_or(())?;
    let handle = udp_handle(stack, s).ok_or(())?;
    let ep = IpEndpoint::new(IpAddress::v4(ip[0], ip[1], ip[2], ip[3]), port);
    {
        let sock = stack.sockets.get_mut::<udp::Socket>(handle);
        if !sock.can_send() {
            return Err(());
        }
        sock.send_slice(payload, ep).map_err(|_| ())?;
    } crate::net_tick::note_send(idle_own(stack, s.sid)); // IDLENET (B672): one datagram queued (LINE-NEUTRAL append)
    // NETCLOCK: the datagram is queued; one poll now egresses it (or starts ARP). The rest rides the
    // gated polls of `stack_recvfrom` / `service_poll` — no 20k-iteration send pump.
    kick();
    poll_now(stack);
    let _ = SEND_MS;
    Ok(payload.len())
}

/// Non-blocking receive on socket `sid`. Pumps a bounded loop (driving ARP → egress →
/// inbound delivery in this ONE IF-masked call), then returns the first datagram
/// `(src_ip, src_port, len)` copied into `out` (truncated to `out.len()`), or `None` if
/// none arrived within the budget → the syscall maps that to `-EAGAIN`. NEVER blocks.
pub fn stack_recvfrom(sock: impl Into<Sock>, out: &mut [u8]) -> Option<([u8; 4], u16, usize)> {
    let s: Sock = sock.into();
    let sid = s.sid;
    let _ = sid;
    #[cfg(feature = "usbdebug")]
    serial_println!("[net] poll enter op=recvfrom sid={} masked={}", sid, !x86_64::instructions::interrupts::are_enabled() as u8);
    let r = stack_recvfrom_bounded(s, out);
    #[cfg(feature = "usbdebug")]
    serial_println!("[net] poll exit op=recvfrom sid={} got={}", sid, r.is_some() as u8);
    r
}

/// NETHANG: the receive pump with `STACK` released between chunks (the `TCP_CHUNK` rule
/// `dhcp_acquire` already follows) and a wall-clock deadline beside the iteration budget. A dead link
/// costs the caller at most `hw_wait_budget()` (2 s) and then answers `None` (-> -EAGAIN / ENOENT).
/// The BSP main loop's `net_tick` can take `STACK` between two chunks. Before, one IF-masked syscall
/// held it for all `RECV_PUMP` polls.
fn stack_recvfrom_bounded(s: Sock, out: &mut [u8]) -> Option<([u8; 4], u16, usize)> {
    // NETCLOCK M2/M4: `pump_until` — gated polls, `STACK` released between every two, the wall the bound.
    pump_until(RECV_MS, |stack| {
        // Re-validated every pass: the lock was released, so the slot may have been closed.
        let Some(handle) = udp_handle(stack, s) else { return Some(None) }; // gone, another's, or a TCP handle routed to sys_recvfrom
        let sock = stack.sockets.get_mut::<udp::Socket>(handle);
        if sock.can_recv() {
            if let Ok((data, meta)) = sock.recv() {
                let n = data.len().min(out.len());
                out[..n].copy_from_slice(&data[..n]);
                let IpAddress::Ipv4(v4) = meta.endpoint.addr else { return None };
                return Some(Some((v4.octets(), meta.endpoint.port, n)));
            }
        }
        None
    })
    .flatten()
}

/// NETHANG: how many pumps hit the wall-clock cap rather than their iteration budget.
static PUMP_CAPPED: AtomicU32 = AtomicU32::new(0);
pub fn pump_capped() -> u32 {
    PUMP_CAPPED.load(Ordering::Relaxed)
}
/// NETHANG: is `STACK` free right now? (The fixture's `held_locks` count: a call that returned and
/// left this held is the boot-20 shape.)
pub fn stack_lock_free() -> bool {
    STACK.try_lock().is_some()
}

/// Close socket `sid` and free its `reg` slot. A connected TCP socket says goodbye first ([`close_in`]); the poll here sends
/// it. No-op on an unknown/free sid.
pub fn stack_close(sid: usize) {
    let mut g = STACK.lock();
    if let Some(stack) = g.as_mut() {
        if close_in(stack, sid) { poll_now(stack); }
    }
}
/// Close a socket if the slot still holds it: slot, owning row, generation (SR10439). SOCKCLOSE (SR10740): `SYS_CLOSE`'s way
/// in too. False: it is not the caller's (closed already, handed on, another program's), and nothing was touched.
pub fn close_own(s: Sock) -> bool {
    let mut g = STACK.lock();
    let Some(stack) = g.as_mut() else { return false };
    if live(stack, s).is_none() {
        return false;
    }
    if close_in(stack, s.sid) { poll_now(stack); }
    true
}

/// SOCKCLOSE (SR10740): end a TCP connection. True: it goes on in `closing` until the peer answered (the caller polls, or
/// [`kick`] has the idle service do it). False: there is no peer to tell, and the socket is gone. Data the peer sent and the
/// owner never read makes it a reset: a FIN would tell the peer that all of it was taken.
fn hang_up(stack: &mut SmolStack, handle: SocketHandle, buf: usize) -> bool {
    let sock = stack.sockets.get_mut::<tcp::Socket>(handle);
    if matches!(sock.state(), tcp::State::Closed | tcp::State::Listen | tcp::State::SynSent) {
        stack.sockets.remove(handle);
        free_tcp_buf(stack, buf);
        return false;
    }
    let reset = sock.recv_queue() > 0;
    if reset { sock.abort() } else { sock.close() }
    let until = now_ms() + if reset { RESET_MS } else { CLOSE_MS };
    // There is a free place: as many places as buffer sets, and this connection's set is in none of them.
    if let Some(c) = stack.closing.iter_mut().find(|c| c.is_none()) {
        *c = Some(Closing { handle, buf, until, reset });
    }
    closing_claim(stack);
    kick();
    true
}

/// SOCKCLOSE (SR10745): room in the socket set for one more, and with it a free stream-buffer set: `NTCP` places for the live
/// sockets and the closing connections. With none left the closing connection nearest its end goes: one in TIME-WAIT has said
/// and heard everything; any other is reset, and this poll sends the reset. False: the reset could not leave, so nothing was
/// forgotten and there is no room yet.
fn make_room(stack: &mut SmolStack) -> bool {
    let full = |s: &SmolStack| s.reg.iter().flatten().count() + s.closing.iter().flatten().count() >= NTCP;
    if !full(stack) {
        return true;
    }
    let over = |s: &SmolStack, c: &Closing| s.sockets.get::<tcp::Socket>(c.handle).state() == tcp::State::TimeWait;
    let next = (0..NTCP).filter_map(|i| stack.closing[i].map(|c| ((!over(stack, &c), c.until), i))).min();
    let Some(((open, _), i)) = next else { return false };
    if !open {
        closing_drop(stack, i);
    } else if let Some(c) = stack.closing[i] {
        closing_reset(stack, i, c);
        poll_now(stack);
    }
    !full(stack)
}

/// Closing connection `i` is reset; it keeps its place until the reset has left, or for `RESET_MS`.
fn closing_reset(stack: &mut SmolStack, i: usize, c: Closing) {
    stack.sockets.get_mut::<tcp::Socket>(c.handle).abort();
    if !c.reset {
        stack.closing[i] = Some(Closing { until: now_ms() + RESET_MS, reset: true, ..c });
    }
}

fn closing_drop(stack: &mut SmolStack, i: usize) {
    if let Some(c) = stack.closing[i].take() {
        stack.sockets.remove(c.handle);
        free_tcp_buf(stack, c.buf);
    }
}

/// Before a poll: a peer that did not answer in time, or that still sends to a socket nobody reads, gets a reset.
fn closing_due(stack: &mut SmolStack, now: i64) {
    for i in 0..NTCP {
        let Some(c) = stack.closing[i] else { continue };
        let sock = stack.sockets.get::<tcp::Socket>(c.handle);
        let late = now >= c.until;
        if late && (c.reset || sock.state() == tcp::State::TimeWait) {
            closing_drop(stack, i);
        } else if !c.reset && (late || sock.recv_queue() > 0) {
            closing_reset(stack, i, c);
        }
    }
}

/// After a poll: a connection that is over (closed, and a reset it owed has left) gives its place and its buffers back.
fn closing_done(stack: &mut SmolStack) {
    for i in 0..NTCP {
        let Some(c) = stack.closing[i] else { continue };
        let sock = stack.sockets.get::<tcp::Socket>(c.handle);
        if sock.state() == tcp::State::Closed && sock.remote_endpoint().is_none() {
            closing_drop(stack, i);
        }
    }
    closing_claim(stack);
}

/// The frames the closing connections still wait for are theirs, not the hand-rolled engine's, which would take them and drop
/// them. One in TIME-WAIT waits for none.
fn closing_claim(stack: &SmolStack) {
    let open = |c: &&Closing| stack.sockets.get::<tcp::Socket>(c.handle).state() != tcp::State::TimeWait;
    CLOSING_UNTIL_MS.store(stack.closing.iter().flatten().filter(open).map(|c| c.until).max().unwrap_or(0), Ordering::Release);
}

/// SOCKCLOSE (SR10740): sockets `row` holds, sockets all programs hold, connections still closing.
pub fn sock_use(row: usize) -> (usize, usize, usize) {
    let g = STACK.lock();
    let Some(stack) = g.as_ref() else { return (0, 0, 0) };
    (
        held(stack, |o| o == row),
        held(stack, |o| o < LOOKUP_OWNER),
        stack.closing.iter().flatten().count(),
    )
}

/// Free slot `sid` at once: its handle goes stale and the next open may take it. True: a TCP connection is still saying
/// goodbye ([`hang_up`]) and wants a poll. Waits for nothing, so a program's teardown may call it.
fn close_in(stack: &mut SmolStack, sid: usize) -> bool {
    let mut lingers = false;
    if let Some(Some((handle, _, kind))) = stack.reg.get(sid).copied() {
        stack.reg[sid] = None;
        if sid < NSOCK { KERNEL_TID[sid].store(0, Ordering::Release); } // READSIDE13
        // SOCK-7: a TCP socket's stream-buffer set goes back to the free-list when the connection is over.
        match kind {
            SockKind::Tcp(buf) => lingers = hang_up(stack, handle, buf),
            SockKind::Udp => { stack.sockets.remove(handle); }
        }
        if sid < NSOCK {
            stack.listen_port[sid] = 0;
        }
        // SOCK-3: bump the slot generation so a stale handle carrying the old (gen, sid) fails
        // `socket_desc_validate` after this slot is first-fit-reused (no rebind — the U11x fence).
        if sid < NSOCK {
            SOCK_GEN[sid].fetch_add(1, Ordering::AcqRel);
            LOOKUP[sid].store(0, Ordering::Release);
        }
    }
    lingers
}

/// Teardown hook: free every socket OWNED by HANDLES row `row` (the caller exited / was
/// killed). Called from `clear_handle_row` so a dying task leaks no persistent socket and
/// a reused slot inherits none. No-op if the stack was never built. NETDEVLOCK (SR10339): it runs where sleeping is not
/// allowed (`exit` with interrupts masked, the scheduler's reap), so it does not wait: the row is marked, and freed here if
/// `STACK` is free, else by the next one to take it ([`StackLock::try_lock`]) — before a new owner of the row can open one.
pub fn free_row_sockets(row: usize) {
    if let Some(w) = ROWS_GONE.get(row / 32) {
        w.fetch_or(1 << (row % 32), Ordering::AcqRel);
        kick(); // the idle service's next pass takes the lock
        drop(STACK.try_lock());
    }
}
fn free_row(stack: &mut SmolStack, row: usize) {
    for sid in 0..NSOCK {
        if matches!(stack.reg[sid], Some((_, owner, _)) if owner == row) {
            close_in(stack, sid);
        }
    }
}

// =============================================================================
// SOCK-3 (ROADMAP §1b): TCP CLIENT sockets over the SAME persistent stack.
//
// A TCP socket rides the existing `STACK` singleton + `reg` (kind-tagged `Tcp`), with its own static
// stream ring buffers (`TCP_RX_DATA`/`TCP_TX_DATA`, BSS). The three stream syscalls funnel here:
//
//  * `stack_connect` — the ACTIVE open. NON-BLOCKING with a ring-3 poll model: the FIRST call (state
//    Closed) issues the SYN and pumps a bounded loop chasing the 3-way handshake; if the SYN-ACK lands
//    it returns `Established`, else `InProgress`. A ring-3 caller re-invokes `sys_connect` on
//    `-EINPROGRESS`; the re-call sees state SynSent, SKIPS re-issuing the SYN (idempotent), and pumps
//    more. Slirp's RTT is microseconds, so the handshake almost always completes inside the first call
//    — but the poll model means the IF-masked handler NEVER blocks on a slow/lossy peer.
//  * `stack_send` — enqueue into the tx ring (once `may_send`) + a short bounded egress pump.
//  * `stack_recv` — a bounded poll pump returning the first stream bytes, `WouldBlock` (`-EAGAIN`) if
//    none yet, or `Eof` (a clean `0`) once the peer's FIN is delivered and the rx ring is drained.
//
// EVERY TCP pump releases the `STACK` lock BETWEEN chunks (`tcp_pump_chunked`) — the SOCK-2-review
// REQUIRED fold: another CPU's socket syscall never spins on `STACK.lock()` for a whole ~400k-iter
// pump. A chunk re-acquires the lock and re-validates the reg slot, so a concurrent teardown is seen
// as the connection vanishing (returned as `Refused`/`Eof`), never a use-after-free.
// =============================================================================

/// The current generation of registry slot `sid` — packed into a freshly-minted socket handle's value
/// word `(gen << 32) | (sid + 1)` at `sys_socket` time (the U11x file-id discipline). A mint reads the
/// gen the socket is about to live under (no free can intervene between `stack_open*` and this read on
/// the minting task). `0` for an out-of-range id.
pub fn sock_gen(sid: usize) -> u32 {
    if sid >= NSOCK {
        return 0;
    }
    SOCK_GEN[sid].load(Ordering::Acquire)
}

/// Validate a decoded `(sid, gen)` against the LIVE registry under the `STACK` lock: the slot must be
/// present, OWNED by `row`, and its CURRENT generation must equal the handle's packed `gen`. `true` =
/// a live descriptor this caller owns; `false` = stale (freed+reused since the handle was minted),
/// foreign, or free → the syscall maps that to `-EACCES`. This is the recycled-slot fence the SOCK-2
/// review made REQUIRED before any socket becomes transferable (mirrors `file_desc_validate`'s gen check).
pub fn sock_valid(row: usize, sid: usize, generation: u32) -> bool {
    if sid >= NSOCK {
        return false;
    }
    let g = STACK.lock();
    let Some(stack) = g.as_ref() else { return false };
    match stack.reg[sid] {
        Some((_, owner, _)) => owner == row && SOCK_GEN[sid].load(Ordering::Acquire) == generation,
        None => false,
    }
}

/// SOCK-4: MOVE a socket's registry OWNERSHIP to `new_row` — the descriptor migration a transferred
/// socket cap needs. `sock_valid` is owner-scoped, so a socket handed to another row via `SYS_XFER`
/// would fail its owner CHECK there unless the persistent socket's `reg` owner follows the cap. Called
/// from `sys_recv` when it installs a received `KIND_SOCKET` handle. Under the `STACK` lock: iff slot
/// `sid` is present AND its CURRENT generation equals `generation` (the gen the received handle carries)
/// AND its CURRENT owner is `from_row` (the transfer's SENDER — the depositor must still own the socket
/// at delivery), reassign its owner to `new_row` and return `true`. A gen mismatch (the socket was
/// freed+reused since the transfer was deposited), an owner mismatch (the socket already MOVED away —
/// the sender's residual `CAP_GRANT` handle must not re-migrate a socket it no longer owns out from
/// under the current owner), or a free/absent slot returns `false` — the received handle then stays
/// dead (fails `sock_valid`), never rebinding to a DIFFERENT tenant of the slot. Only the owner field
/// moves; the smoltcp handle + its stream/packet buffers are untouched (a MOVE, not a re-open), so an
/// in-flight connection or bound port survives the hand-off. After the move the GRANTOR's original
/// handle is owner-mismatched (dead), so a socket has exactly ONE owner at any instant — the teardown
/// (`free_row_sockets`) and the gen fence both stay single-owner-correct.
///
/// SR10746: `None` when it cannot be done now, and nothing was touched: `STACK` is busy (it never waits, so the caller may hold
/// the deposit), or `new_row` is at its limit, which is asked in the same hold as the move.
pub fn reassign_owner(sid: usize, generation: u32, from_row: usize, new_row: usize) -> Option<bool> {
    if sid >= NSOCK {
        return Some(false);
    }
    let mut g = STACK.try_lock()?;
    let Some(stack) = g.as_mut() else { return Some(false) };
    match stack.reg[sid] {
        Some((handle, owner, kind)) if owner == from_row && SOCK_GEN[sid].load(Ordering::Acquire) == generation => {
            if new_row != from_row && held(stack, |o| o == new_row) >= ROW_MAX {
                return None; // SR10746: the receiver's own limit
            }
            stack.reg[sid] = Some((handle, new_row, kind));
            Some(true)
        }
        _ => Some(false), // free, absent, stale (freed+reused), or already moved away from the sender
    }
}

/// SOCK-3: rotating ephemeral local port for active opens (49152..=65535, the IANA dynamic range),
/// so back-to-back connects on a reused slot never collide in smoltcp's TIME_WAIT.
static TCP_EPHEMERAL: AtomicU32 = AtomicU32::new(49152);
fn next_ephemeral() -> u16 {
    let p = TCP_EPHEMERAL.fetch_add(1, Ordering::Relaxed);
    (49152 + (p % (65535 - 49152 + 1))) as u16
}

/// The outcome of a bounded `stack_connect` pump.
pub enum ConnectOutcome {
    /// The 3-way handshake completed — the socket is ESTABLISHED (ring 3: return 0).
    Established,
    /// Still SYN-SENT at budget exhaustion — the caller re-drives `sys_connect` (ring 3: `-EINPROGRESS`).
    InProgress,
    /// The peer refused / reset, or the socket/stack is gone / wrong-kind (ring 3: `-ECONNREFUSED`).
    Refused,
}

/// The outcome of a bounded `stack_recv` pump.
pub enum RecvOutcome {
    /// `n` stream bytes were copied into the caller's buffer (ring 3: the byte count).
    Data(usize),
    /// No bytes yet, connection still open (ring 3: `-EAGAIN`).
    WouldBlock,
    /// The peer closed its send half (FIN) and the rx ring is drained, or the connection is gone
    /// (ring 3: a clean `0` — end of stream).
    Eof,
}

/// SOCK-7: the outcome of a bounded `stack_accept` pump on a PERSISTENT listener.
pub enum AcceptOutcome {
    /// A peer completed the 3-way handshake. SOCK-7: the established smoltcp socket is PEELED into a
    /// FRESH reg slot (carried here) and the listener slot is RE-ARMED in place on the same port, so the
    /// listener SURVIVES the accept. Ring 3 mints a `KIND_SOCKET` handle for this fresh connection
    /// socket-id and streams on it (`send`/`sock_recv`); the caller's listener handle stays valid.
    Connected(usize),
    /// No inbound connection yet — still LISTENING at budget exhaustion (ring 3: `-EAGAIN`, re-drive
    /// accept).
    Pending,
    /// A peer is connected, and there is no socket for it: the program's own limit, or a full machine (ring 3: `-EMFILE`,
    /// `-ENFILE`). The connection stays buffered in the listener socket and is peeled by a later accept — never lost.
    NoSocket(Refused),
    /// The socket is not armed for listen (never listened / already connected+closed / gone / wrong-kind).
    /// Ring 3: `-EINVAL`.
    NotListening,
}

/// SOCK-7: claim a free TCP stream-buffer set index (decoupled from the reg-slot index). `None` if all
/// `NTCP` sets are in use. INVARIANT: the count of used buffer sets equals the count of TCP sockets, live and closing, so
/// after [`make_room`] a set is free. Under the `STACK` lock (the caller holds it).
fn alloc_tcp_buf(stack: &mut SmolStack) -> Option<usize> {
    let idx = stack.tcp_buf_used.iter().position(|&u| !u)?;
    stack.tcp_buf_used[idx] = true;
    Some(idx)
}

/// SOCK-7: release a TCP stream-buffer set (its owning socket was removed). Under the `STACK` lock.
fn free_tcp_buf(stack: &mut SmolStack, idx: usize) {
    if idx < NTCP {
        stack.tcp_buf_used[idx] = false;
    }
}

/// SOCK-7: build a TCP socket from stream-buffer set `buf` (BSS, borrowed `&'static mut` EXACTLY once —
/// `buf` is a claimed set, so its two static buffers are not borrowed by any live socket). Mirrors the
/// SOCK-2 `stack_open` discipline: `addr_of_mut!(STATIC[buf])` names the element as a PLACE (no
/// intermediate reference), then `from_raw_parts_mut` re-forms the slice (no autoref through a raw deref).
fn build_tcp_socket(buf: usize) -> tcp::Socket<'static> {
    let (rx_data, tx_data): (&'static mut [u8], &'static mut [u8]) = unsafe {
        (
            core::slice::from_raw_parts_mut(
                core::ptr::addr_of_mut!(TCP_RX_DATA[buf]) as *mut u8,
                TCP_BUF,
            ),
            core::slice::from_raw_parts_mut(
                core::ptr::addr_of_mut!(TCP_TX_DATA[buf]) as *mut u8,
                TCP_BUF,
            ),
        )
    };
    tcp::Socket::new(tcp::SocketBuffer::new(rx_data), tcp::SocketBuffer::new(tx_data))
}

/// Allocate a TCP socket in the persistent set, owned by HANDLES row `owner`. Builds the socket from a
/// free STATIC stream-buffer set (SOCK-7: allocated from the buffer free-list, no longer pinned to the
/// reg-slot index) and records the handle kind-tagged `Tcp(buf)`. Returns the socket-id (the `reg`
/// index) or `None` if all slots / buffer sets are in use / no NIC.
pub fn stack_open_tcp(owner: usize) -> Option<usize> {
    Sock::open(owner, true).ok()
}

fn open_tcp(stack: &mut SmolStack, owner: usize) -> Result<usize, Refused> {
    let sid = slot_for(stack, owner)?;
    let buf = if make_room(stack) { alloc_tcp_buf(stack) } else { None }.ok_or(Refused::Machine)?;
    let socket = build_tcp_socket(buf);
    let handle = stack.sockets.add(socket);
    stack.reg[sid] = Some((handle, owner, SockKind::Tcp(buf))); kernel_owner_note(sid, owner);
    Ok(sid)
}

/// Look up a TCP registry slot: the handle iff `sid` is present AND kind-tagged `Tcp`. `None` = free /
/// wrong-kind (a UDP handle routed to a stream syscall — rejected before smoltcp's typed accessor panics).
fn tcp_handle(stack: &SmolStack, s: Sock) -> Option<SocketHandle> {
    match live(stack, s) {
        Some((h, SockKind::Tcp(_))) => Some(h),
        _ => None,
    }
}

/// Pump the persistent interface for `budget` iterations, RELEASING the `STACK` lock between
/// `TCP_CHUNK`-sized chunks (the SOCK-2-review fold: no cross-CPU busy-wait on `STACK.lock()` for a
/// full pump). `check` runs under the lock after each chunk with the TCP socket; returning
/// `Some(outcome)` stops early. Re-validates the reg slot each chunk — if the socket vanished
/// (concurrent teardown), returns `on_gone`.
fn tcp_pump_chunked<T>(
    s: Sock,
    budget_ms: i64,
    on_gone: T,
    mut check: impl FnMut(&mut tcp::Socket) -> Option<T>,
) -> Option<T> {
    // NETCLOCK M4: one gated poll per `STACK` hold (was a 4000-poll chunk), the wall the bound.
    let mut gone = Some(on_gone);
    pump_until(budget_ms, |stack| {
        let Some(handle) = tcp_handle(stack, s) else { return gone.take() };
        check(stack.sockets.get_mut::<tcp::Socket>(handle))
    })
}

/// Active-open TCP socket `sid` to `ip:port`. NON-BLOCKING (ring-3 poll model): issues the SYN if the
/// socket is Closed (idempotent — a re-call while SYN-SENT just pumps), then pumps a bounded loop
/// (lock-released chunks) chasing the handshake. Returns `Established` / `InProgress` / `Refused`.
pub fn stack_connect(sock: impl Into<Sock>, ip: [u8; 4], port: u16) -> ConnectOutcome {
    // SOCKCLOSE (SR10743): the claim on the ring comes before the SYN. The idle service may send it, and the answer be there,
    // before the pump below makes its own.
    let until = now_ms() + CONNECT_MS;
    let claim = wait_from(until);
    let out = connect_in(sock.into(), ip, port);
    wait_over(claim, until);
    out
}

fn connect_in(s: Sock, ip: [u8; 4], port: u16) -> ConnectOutcome {
    let sid = s.sid;
    // (1) Issue the SYN under the lock, but ONLY from state Closed (so a poll re-call is a no-op open).
    {
        let mut g = STACK.lock();
        let Some(stack) = g.as_mut() else { return ConnectOutcome::Refused };
        let Some(handle) = tcp_handle(stack, s) else { return ConnectOutcome::Refused };
        let local = next_ephemeral(); let own = idle_own(stack, sid); // IDLENET (B672): a ring-3 socket's connect is Ring3's; a kernel socket's is its task's starter (LINE-NEUTRAL append)
        let SmolStack { iface, sockets, .. } = stack;
        let sock = sockets.get_mut::<tcp::Socket>(handle);
        if !sock.is_open() {
            // state Closed (fresh, or a prior connection that closed) — issue the active open.
            let remote = IpEndpoint::new(IpAddress::v4(ip[0], ip[1], ip[2], ip[3]), port);
            let le = IpListenEndpoint { addr: None, port: local };
            if sock.connect(iface.context(), remote, le).is_err() {
                return ConnectOutcome::Refused;
            }
            kick(); connect_said(own, ip, port); // IDLENET (B672): the SYN is the connect, counted once (a re-call while SYN-SENT issues none). NETCLOCK: the SYN is queued — poll now. NOTELEMETRY (B697): counted through `connect_said`, which says its cause and dst (LINE-NEUTRAL, code before this comment)
        }
    }
    // (2) Pump chunked (lock released between chunks) chasing ESTABLISHED.
    let out = tcp_pump_chunked(s, CONNECT_MS, ConnectOutcome::Refused, |sock| {
        if sock.state() == tcp::State::Established {
            Some(ConnectOutcome::Established)
        } else if !sock.is_active() {
            // fell out of SYN-SENT without establishing (RST / refused) — Closed again.
            Some(ConnectOutcome::Refused)
        } else {
            None // still SYN-SENT — keep pumping
        }
    });
    out.unwrap_or(ConnectOutcome::InProgress)
}

/// Stream-send on TCP socket `sid`: enqueue `data` into the tx ring (once the connection may send),
/// then a short bounded egress pump. `Ok(n)` = bytes queued (`n < data.len()` if the ring filled);
/// `Err(true)` = would-block (tx ring full right now — ring 3 retries, `-EAGAIN`); `Err(false)` = not
/// connected / wrong-kind / gone (ring 3 `-ENOTCONN`).
pub fn stack_send(sock: impl Into<Sock>, data: &[u8]) -> Result<usize, bool> {
    let s: Sock = sock.into();
    let sid = s.sid;
    let queued = {
        let mut g = STACK.lock();
        let stack = g.as_mut().ok_or(false)?;
        let handle = tcp_handle(stack, s).ok_or(false)?;
        let sock = stack.sockets.get_mut::<tcp::Socket>(handle);
        if !sock.may_send() {
            return Err(false); // not ESTABLISHED (still connecting, or the tx half is closed)
        }
        match sock.send_slice(data) {
            Ok(0) => return Err(true), // tx ring momentarily full — would block
            Ok(n) => { crate::net_tick::note_send(idle_own(stack, sid)); n } // IDLENET (B672): one stream write queued
            Err(_) => return Err(false), // send half closed
        }
    };
    // Kick egress (lock released between chunks); the socket vanishing mid-pump is harmless here.
    kick(); // NETCLOCK: data queued — one poll egresses it
    let _ = tcp_pump_chunked(s, SEND_MS, (), |_sock| None);
    Ok(queued)
}

/// Non-blocking stream-recv on TCP socket `sid`: pump a bounded loop (lock-released chunks) driving the
/// connection, then return the first stream bytes copied into `out`, `WouldBlock` if none arrived
/// within the budget, or `Eof` once the peer's FIN is delivered and the rx ring is drained.
pub fn stack_recv(sock: impl Into<Sock>, out: &mut [u8]) -> RecvOutcome {
    recv_or_gone(sock.into(), out).unwrap_or(RecvOutcome::Eof)
}

/// `None`: `s` is not the caller's socket (any more).
fn recv_or_gone(s: Sock, out: &mut [u8]) -> Option<RecvOutcome> {
    // A closure that tries a dequeue; `Some(outcome)` stops the pump.
    let try_recv = |sock: &mut tcp::Socket, out: &mut [u8]| -> Option<RecvOutcome> {
        match sock.recv_slice(out) {
            Ok(0) => {
                // Established but no data yet — keep pumping unless the connection is fully gone.
                if !sock.is_open() { Some(RecvOutcome::Eof) } else { None }
            }
            Ok(n) => Some(RecvOutcome::Data(n)),
            Err(tcp::RecvError::Finished) => Some(RecvOutcome::Eof), // clean FIN, all data delivered
            Err(tcp::RecvError::InvalidState) => {
                if !sock.is_open() { Some(RecvOutcome::Eof) } else { None }
            }
        }
    };
    // First, a lock-held immediate check (a reply may already be buffered from a prior pump).
    {
        let mut g = STACK.lock();
        if let Some(stack) = g.as_mut() {
            if let Some(handle) = tcp_handle(stack, s) {
                if let Some(o) = try_recv(stack.sockets.get_mut::<tcp::Socket>(handle), out) {
                    return Some(o);
                }
            } else {
                return None; // or the wrong kind
            }
        } else {
            return None;
        }
    }
    // Then pump chunked (lock released between chunks) until data / EOF / budget.
    tcp_pump_chunked(s, RECV_MS, None, |sock| try_recv(sock, out).map(Some))
        .unwrap_or(Some(RecvOutcome::WouldBlock))
}

// =============================================================================
// SOCK-6/7 (ROADMAP §1b): TCP SERVER / LISTEN sockets over the SAME persistent stack.
//
// A ring-3 process turns a TCP socket into a passive server with two syscalls:
//   * `sys_listen(handle, port)` -> `stack_listen`: arm the socket as a LISTENER on a local port
//     (smoltcp `tcp::Socket::listen`). Passive — no pump; the accept pump drives the inbound handshake.
//     SOCK-7 additionally records the port so `stack_accept` can re-arm the listener after an accept.
//   * `sys_accept(handle)` -> `stack_accept`: NON-BLOCKING poll for an inbound connection.
//
// SOCK-7 (PERSISTENT LISTENER). smoltcp has no listen->child model: when a peer completes the handshake
// the LISTENING socket transitions to ESTABLISHED IN PLACE (the listener BECOMES the connection). SOCK-6
// exposed exactly that — single-accept-per-listen: accepting CONSUMED the listener. SOCK-7 makes the
// listener SURVIVE by decoupling the stream buffers from the reg-slot index (the buffer free-list): when
// `stack_accept` finds the listener socket ESTABLISHED it PEELS the connection — the established smoltcp
// socket (which keeps the stream-buffer set it already owns) is MOVED to a FRESH reg slot, and the
// ORIGINAL listener slot is RE-ARMED IN PLACE with a NEW smoltcp socket on a fresh buffer set, listening
// again on the same port. The listener slot keeps its socket-id AND its generation, so the caller's
// listener handle stays valid across unbounded accepts; each accept returns a fresh gen-fenced
// connection socket-id. Bounded by NSOCK: peeling needs a free reg slot + buffer set — the invariant
// "used buffer sets ≤ used reg slots < NSOCK when a slot is free" guarantees a free buffer whenever a
// slot is free, and when NEITHER is free the handshake stays buffered in the listener and is peeled by a
// later accept (Pending / -EAGAIN), never lost. Composes with SOCK-4 — each connection cap can be
// `SYS_XFER`'d to a handler (inetd-style hand-off) while the listener keeps accepting.
//
// Every accept pump releases the `STACK` lock between chunks, the SOCK-2-review fold, so a concurrent
// socket syscall on another CPU never spins on `STACK.lock()` for a whole pump. The PEEL itself happens
// under a single lock hold (it only shuffles reg entries + adds one smoltcp socket — no pump).
// =============================================================================

/// SOCK-6: arm TCP socket `sid` as a passive LISTENER on local `port`. `Ok(())`, or `Err(())` (unknown
/// sid / wrong-kind / port 0 / smoltcp refuses — the socket is already open). No pump: listening is
/// passive descriptor state (the accept pump drives the inbound handshake), so this is IF-masked-safe.
pub fn stack_listen(sock: impl Into<Sock>, port: u16) -> Result<(), ()> {
    let s: Sock = sock.into();
    let sid = s.sid;
    if port == 0 {
        return Err(());
    }
    let mut g = STACK.lock();
    let stack = g.as_mut().ok_or(())?;
    let handle = tcp_handle(stack, s).ok_or(())?;
    stack.sockets.get_mut::<tcp::Socket>(handle).listen(port).map_err(|_| ())?;
    // SOCK-7: remember the port so `stack_accept`'s re-arm re-listens on it after peeling a connection.
    if sid < NSOCK {
        stack.listen_port[sid] = port;
    }
    Ok(())
}

/// SOCK-7: non-blocking ACCEPT on PERSISTENT listening socket `sid`. Pumps a bounded loop (lock released
/// between chunks) driving the inbound handshake; when the listener socket reaches ESTABLISHED it PEELS
/// the connection into a fresh reg slot and RE-ARMS the listener in place (see `peel_and_rearm`), then
/// reports `Connected(conn_sid)`. `Pending` if none arrived within the budget, or if a handshake landed
/// but no slot/buffer was free to peel it (the connection stays buffered; a later accept peels it —
/// ring 3 re-drives `sys_accept`). `NotListening` if the socket is not armed for listen / vanished /
/// wrong-kind. NEVER blocks. The listener socket-id + generation are unchanged, so the caller's listener
/// handle survives across unbounded accepts.
pub fn stack_accept(sock: impl Into<Sock>) -> AcceptOutcome {
    let s: Sock = sock.into();
    let sid = s.sid;
    // NETCLOCK M2: ONE gated poll (the SOCK-6 witness calls this over and over and ring 3
    // re-drives `sys_accept`; it was 40,000 polls = 40 smoltcp-seconds per pass, the boot-20 DISCOVER storm).
    let budget = if e1000::nic_present() { ACCEPT_E1000_MS } else { ACCEPT_MS };
    pump_until(budget, |stack| {
        let Some(handle) = tcp_handle(stack, s) else { return Some(AcceptOutcome::NotListening) };
        match stack.sockets.get_mut::<tcp::Socket>(handle).state() {
            // Still waiting for a SYN, or mid-handshake (SYN received, ACK pending) — keep pumping.
            tcp::State::Listen | tcp::State::SynReceived => None,
            // Never armed / listener closed without connecting — not an accept-able socket.
            tcp::State::Closed => Some(AcceptOutcome::NotListening),
            // ESTABLISHED (or past it) — a peer connected; peel the connection + re-arm the listener.
            _ => Some(peel_and_rearm(stack, sid)),
        }
    })
    .unwrap_or(AcceptOutcome::Pending) // budget spent still LISTENING -> caller re-drives
}

/// SOCK-7: the listener socket at reg slot `lsid` has reached ESTABLISHED — a peer connected. PEEL the
/// established connection into a fresh reg slot and RE-ARM `lsid` as a listener again on the same port, so
/// the listener SURVIVES. Under the `STACK` lock (the caller holds it), no pump. Returns
/// `Connected(conn_sid)` on success, or `Pending` if no free reg slot / buffer set is available to peel
/// into (NSOCK back-pressure): the established connection stays buffered in the listener socket and is
/// peeled by a later accept once a slot frees — never lost, and the listener is NOT consumed.
fn peel_and_rearm(stack: &mut SmolStack, lsid: usize) -> AcceptOutcome {
    // The listener entry: its established smoltcp handle + the buffer set that socket owns + the port.
    let Some((estab_handle, owner, SockKind::Tcp(estab_buf))) = stack.reg[lsid] else {
        return AcceptOutcome::NotListening;
    };
    let port = if lsid < NSOCK { stack.listen_port[lsid] } else { 0 };
    if port == 0 {
        // Established but we never recorded a listen port (shouldn't happen for a real listener) — treat
        // as not-a-listener rather than re-arm on port 0.
        return AcceptOutcome::NotListening;
    }
    // Need a fresh reg slot for the peeled connection...
    let conn_sid = match slot_for(stack, owner) {
        Ok(sid) => sid,
        Err(why) => return AcceptOutcome::NoSocket(why), // back-pressure: buffered, peeled later
    };
    // ...and a fresh buffer set for the re-armed listener.
    let Some(new_buf) = (if make_room(stack) { alloc_tcp_buf(stack) } else { None }) else {
        return AcceptOutcome::NoSocket(Refused::Machine);
    };
    // Build + arm the replacement listener on the SAME port, into a fresh smoltcp socket.
    let new_listener = build_tcp_socket(new_buf);
    // SOCK-7 review NOTE-3 (zeolite rider): `SOCK_SET_STORAGE` is an EXACT fit — `NSOCK` ring-3
    // slots + `NCLOSE` places for closing connections + 1 reserved DHCP socket — and `SocketSet::add` PANICS when full. This `add` is the
    // occupancy PEAK: the re-armed listener is inserted while the established socket is still in
    // the set (about to be repurposed as the peeled connection), so nothing is removed first. The
    // peel guard above ([`make_room`]) keeps it within capacity today;
    // assert the invariant so a future `NSOCK`/reserved-socket change trips HERE in a debug build
    // rather than panicking smoltcp in the field.
    debug_assert!(
        stack.sockets.iter().count() < NSET,
        "zeolite/SOCK-7: SocketSet at capacity before peel_and_rearm add — occupancy invariant broken"
    );
    let new_handle = stack.sockets.add(new_listener);
    if stack.sockets.get_mut::<tcp::Socket>(new_handle).listen(port).is_err() {
        // Could not re-arm — roll back the half-built listener so nothing leaks, and report the
        // connection is still buffered (Pending): the OLD listener slot is untouched, so the next accept
        // sees ESTABLISHED again and retries the peel.
        stack.sockets.remove(new_handle);
        free_tcp_buf(stack, new_buf);
        return AcceptOutcome::Pending;
    }
    // Commit: the established socket becomes the CONNECTION in the fresh slot (keeps its buffer set); the
    // listener slot is RE-ARMED in place with the new listening socket. The listener slot keeps its
    // socket-id AND generation (no bump) so the caller's listener handle stays valid; the connection slot
    // carries whatever generation it currently holds (the mint reads it), like any fresh open.
    stack.reg[conn_sid] = Some((estab_handle, owner, SockKind::Tcp(estab_buf)));
    stack.reg[lsid] = Some((new_handle, owner, SockKind::Tcp(new_buf)));
    // The connection slot is not a listener; the listener slot keeps listening on the same port.
    if conn_sid < NSOCK {
        stack.listen_port[conn_sid] = 0;
    }
    AcceptOutcome::Connected(conn_sid)
}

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

// =============================================================================
// SNTP-X86 (CLOCK-1 x86 follow-up): the x86 smolnet SNTP CLIENT that anchors the shared kernel clock.
//
// The pi/genet stack learns civil time over SNTP (PI-NET-16); CLOCK-1 gave both arches the shared
// `crate::clock` civil service (`set_anchor`/`unix_now`/`iso8601_now`), but x86 had no network writer —
// `time` there stayed `unsynced` until a manual `date -s`. This closes that gap: one RFC 4330 client-mode
// request over the PERSISTENT UDP stack, its reply parsed by the shared, hostile-input-hardened
// `crate::net_sntp` parser, then `crate::clock::set_anchor(unix, mono, Sntp{stratum})`.
//
// Target: UnaOS smolnet has no DNS client yet (SOCK-8+), so the client cannot resolve `pool.ntp.org`. It
// targets the LIVE default gateway (`sntp_target()` — the DHCP-leased router, or slirp's 10.0.2.2). Under
// the hermetic `./arroyo test` slirp backend the gateway does NOT answer :123, so the boot witness prints
// the honest `no reply` one-liner and the clock stays unsynced; the deterministic `sntp_x86_gate` (below,
// `witness`-feature) proves the parser + clock-anchor path with canned datagrams in ANY environment. On
// real hardware behind a router/LAN server that answers NTP, the same client anchors `time` for real.
// =============================================================================

/// SNTP-X86 client ephemeral source port — distinct from the SOCK-2 witness (49200) so a co-resident
/// witness never collides on a bound port.
const SNTP_SPORT: u16 = 49250;

/// SNTP-X86: one bounded, non-blocking sync attempt against `server`. Opens a kernel-owned UDP socket in
/// the persistent set (`usize::MAX` owner; [`release_dead`] frees it with its task), binds the
/// ephemeral client port, sends the 48-byte client request to `server:123`, pumps for the reply, and
/// parses it. On a usable reply it anchors `crate::clock` as `Sntp{stratum}` (capturing the monotonic tick
/// in the same breath) and returns `(unix_secs, stratum)`. `None` on no NIC / no reply / KoD / malformed —
/// the caller emits the honest witness. The socket is always closed before returning.
pub fn sntp_sync_once(server: [u8; 4]) -> Option<(u64, u8)> {
    let sid = stack_open(usize::MAX)?;
    let mut req = [0u8; crate::net_sntp::SNTP_LEN];
    crate::net_sntp::build_request(&mut req);
    let _ = stack_bind(sid, SNTP_SPORT);
    let _ = stack_sendto(sid, server, crate::net_sntp::NTP_PORT, &req);
    let mut buf = [0u8; 64];
    let got = stack_recvfrom(sid, &mut buf);
    stack_close(sid);
    let (_src, _port, n) = got?;
    sntp_apply(&buf[..n], &mut crate::clock::LiveClock) // CONSOLEFIX M1: the one datagram -> clock path; THIS caller is the only one that names the live clock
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
    if LEASED.load(Ordering::Relaxed) {
        match resolve(SNTP_POOL_HOST) {
            Some(ip) => { server = ip; from = "dns"; }
            None => { server = sntp_target(); from = "lease"; }
        }
    }
    static NONE_SAID: AtomicBool = AtomicBool::new(false);
    if from != "none" || !NONE_SAID.swap(true, Ordering::Relaxed) {
        serial_println!("[sntp] target={} from={}", e1000::fmt_ip(&server), from);
    }
    if from == "none" {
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

// =============================================================================
// SOCK-8 (ROADMAP §1b): the x86 smolnet DNS CLIENT over the shared, arch-neutral `crate::net_dns`.
//
// Until now smolnet had no way to turn a name into an address, so SNTP-X86 could only target the gateway.
// SOCK-8 gives smolnet a resolver built on the SAME hostile-input-hardened wire logic the pi/genet
// PI-NET-14 client uses — now extracted to `crate::net_dns` (the `net_sntp` sharing pattern), which genet
// migrates onto in a later fold. `resolve()` sends one A-record query over the PERSISTENT UDP stack to the
// DHCP-provided DNS server (`dns_server()` — the lease's DNS option, else the gateway) and parses the reply
// with `net_dns::parse_a`. The SNTP client now prefers a resolved `pool.ntp.org` (see `witness_tick_sntp`).
//
// Under the hermetic `./arroyo test` slirp backend, slirp's DHCP offers 10.0.2.3 as the DNS server AND
// forwards queries to the host resolver, so a live boot resolve may actually SUCCEED — captured as a bonus
// witness. The deterministic `dns_x86_gate` (below, `witness`-feature) proves the parser with canned
// datagrams in ANY environment and NEVER depends on external reachability.
// =============================================================================

/// The host the SNTP client resolves for its time source (RFC-standard NTP pool name).
const SNTP_POOL_HOST: &str = "pool.ntp.org";
/// The transaction id of the gate's canned datagrams (a lookup draws its own, [`lookup_open`]). ASCII "SD" (Sock-Dns).
#[cfg(feature = "witness")]
const DNS_TXID: u16 = 0x5344;

/// SOCK-8: resolve `host` to a single IPv4 A record over UDP to the DHCP-provided DNS server (`dns_server()`, gateway
/// fallback). Opens a kernel-owned UDP socket in the persistent set (`usize::MAX` owner: [`release_dead`] frees it when its task is reaped, so a program killed inside its lookup
/// leaves no socket behind) on a port and a transaction id of its own ([`lookup_open`]), sends the A-record query to
/// `server:53`, and takes only the datagram from there that answers it: a late or foreign one is dropped and the wait goes
/// on. No answer after `net_dns::RESEND_MS`: the query goes out once more. Parsed with the shared, hostile-input-hardened
/// `crate::net_dns::parse_a`. The four address octets, or `None` on no NIC / query-build failure / no reply / a malformed /
/// no-answer / server-error reply. The socket is always closed before returning.
pub fn resolve(host: &str) -> Option<[u8; 4]> {
    lookup(host, false).ok().flatten()
}

/// `ring3` (SR10746): a program asked ([`Sock::lookup`]), so the socket is one of its [`LOOKUP_MAX`], never of the kernel's four; with
/// all of them out it waits for one as long as a lookup may take. `Err`: none came free, and nothing was asked.
fn lookup(host: &str, ring3: bool) -> Result<Option<[u8; 4]>, ()> {
    let server = dns_server();
    let owner = if ring3 { LOOKUP_OWNER + crate::arch::memory::current_slot().unwrap_or(crate::procslot::ROW_ID_MAX + 1) } else { usize::MAX };
    let end = now_ms() + 2 * crate::net_dns::RESEND_MS;
    let (s, txid) = loop {
        if let Some(l) = lookup_open(owner) {
            break l;
        }
        if !ring3 || now_ms() >= end || crate::arch::sched::current_kill_armed() {
            return Err(());
        }
        rest();
    };
    let Some(q) = crate::net_dns::Lookup::new(host, server, txid) else {
        close_own(s);
        return Ok(None);
    };
    let mut got = None;
    for _ in 0..2 {
        let _ = stack_sendto(s, server, crate::net_dns::DNS_PORT, q.query());
        let heard = pump_until(crate::net_dns::RESEND_MS, |stack| {
            let Some(handle) = udp_handle(stack, s) else { return Some(None) };
            let sock = stack.sockets.get_mut::<udp::Socket>(handle);
            while let Ok((data, meta)) = sock.recv() {
                let IpAddress::Ipv4(v4) = meta.endpoint.addr else { return None };
                if let Some(d) = q.heard(v4.octets(), meta.endpoint.port, data) {
                    return Some(Some(d));
                }
            }
            None
        });
        if let Some(d) = heard {
            got = d; // the answer, or the socket is gone
            break;
        }
        if crate::arch::sched::current_kill_armed() {
            break;
        }
    }
    close_own(s);
    Ok(match got {
        Some(crate::net_dns::Dns::Resolved(ip)) => Some(ip),
        _ => None, // malformed / no A record / server error — the caller falls back
    })
}

/// A live lookup's transaction id with bit 16 set (0 = the slot is no lookup).
static LOOKUP: [AtomicU32; NSOCK] = [const { AtomicU32::new(0) }; NSOCK];
/// The lowest port a lookup takes: above the fixed ones (SOCK-2's 49200, SNTP's 49250).
const LOOKUP_PORT0: u32 = 50_000;

/// The local port UDP slot `sid` is bound to.
fn udp_port(stack: &SmolStack, sid: usize) -> Option<u16> {
    match stack.reg[sid] {
        Some((h, _, SockKind::Udp)) => Some(stack.sockets.get::<udp::Socket>(h).endpoint().port).filter(|p| *p != 0),
        _ => None,
    }
}

/// A UDP socket for one lookup, bound to a port no other socket holds, and a transaction id no live lookup has. Both start
/// from the kernel's random pool (READSIDE13's design; two lookups at once used to share one port and one id, and the first
/// socket got both answers).
fn lookup_open(owner: usize) -> Option<(Sock, u16)> {
    let mut r = [0u8; 4];
    crate::rand::drbg_fill(&mut r);
    let (p0, t0) = (u16::from_le_bytes([r[0], r[1]]) as u32, u16::from_le_bytes([r[2], r[3]]));
    let sid = stack_open(owner)?;
    let s = Sock::from(sid);
    let bound = {
        let mut g = STACK.lock();
        let stack = g.as_mut()?;
        let handle = udp_handle(stack, s)?;
        let span = 65_536 - LOOKUP_PORT0;
        // At most NSOCK - 1 others exist, so NSOCK tries find a free one of each.
        let port = (0..NSOCK as u32).map(|k| (LOOKUP_PORT0 + (p0 + k) % span) as u16).find(|p| (0..NSOCK).all(|i| i == sid || udp_port(stack, i) != Some(*p)));
        let txid = (0..NSOCK as u16).map(|k| t0.wrapping_add(k)).find(|t| LOOKUP.iter().all(|l| l.load(Ordering::Acquire) != 0x1_0000 | *t as u32));
        match (port, txid) {
            (Some(p), Some(t)) if stack.sockets.get_mut::<udp::Socket>(handle).bind(p).is_ok() => {
                LOOKUP[sid].store(0x1_0000 | t as u32, Ordering::Release);
                Some(t)
            }
            _ => None,
        }
    };
    if bound.is_none() {
        stack_close(sid);
    }
    bound.map(|t| (s, t))
}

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

    let server = dns_server();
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

/// USBNET6: true once a DHCP lease replaced the static config (the `tests usbnet` census reads it).
pub fn leased() -> bool {
    LEASED.load(Ordering::Relaxed)
}

/// USBNETRX (B545): smoltcp's DHCP client has been taken off the USB link (set once, per boot).
#[cfg(feature = "usbnet")]
static DHCP_LINK_TRIES: AtomicU32 = AtomicU32::new(0);

/// USBNET6 M3 -> USBNETRX (rmbp-ledger B545): ONE DHCP client on the USB Ethernet link. Flight 32 put two on the
/// wire at once — usbnet's tap client (`net::dhcp`, `[dhcp] discover … client=net`, 342 B, broadcast flag) and
/// smoltcp's dhcpv4 socket pumped from here by `dhcp_acquire` every tick (304 B, flag clear, a `SOCK-5 … no offer`
/// line each 7 s), under different xids. The tap keeps the job: it sees EVERY frame the data pass delivers before
/// the 7-frame ring's verdict (flight 32: `qfull=18` of 64 — smoltcp never saw those), it asks for a broadcast
/// reply, and its bound lease already reaches the stack and the status tray through `usb_lease_tick` ->
/// `dhcp_apply` (LEASED + LEASE_IP, read by `video/status.rs`'s `tray_publish` via `lease_ip()`). So once the
/// dongle has link this builds the stack if needed and REMOVES smoltcp's dhcpv4 socket — its DISCOVER never leaves
/// again — and marks the one-shot `dhcp_acquire` attempted so `init()` never pumps it on this link either.
/// The e1000 path is untouched (its DHCP stays where it was).
#[cfg(feature = "usbnet")]
pub fn dhcp_link_tick() {
    use crate::drivers::xhci::usbnet; usb_lease_tick(); // USBNETDHCP (B538): the USB link client's bound lease reaches the stack first (LINE-NEUTRAL: folded onto this cfg(usbnet) fn's first line)
    if LEASED.load(Ordering::Relaxed) || e1000::nic_present() {
        return;
    }
    if !usbnet::is_up() || (usbnet::kind() == usbnet::KIND_AX88179 && !usbnet::link_up()) {
        return;
    }
    if DHCP_LINK_TRIES.load(Ordering::Relaxed) != 0 {
        return;
    }
    let mut g = STACK.lock();
    if !ensure_stack(&mut g) {
        return;
    }
    let Some(stack) = g.as_mut() else { return };
    DHCP_ATTEMPTED.store(true, Ordering::Release);
    let removed = stack.dhcp.take().map(|h| { let _ = stack.sockets.remove(h); }).is_some();
    DHCP_LINK_TRIES.store(1, Ordering::Relaxed);
    serial_println!("[dhcp] link client=net (usbnet tap) smoltcp-dhcp={} -> one client", if removed { "removed" } else { "absent" });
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
const NETCLOCK_WINDOW_MS: i64 = 5_000;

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
    {
        let mut g = STACK.lock();
        if !ensure_stack(&mut g) {
            serial_println!(":: NETCLOCK: polls_per_s=0 tx_per_s=0 loan_held_max_us=0 rx_ok=0 -> SKIP reason=no-stack ::");
            return;
        }
    }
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
    let start = now_ms();
    while now_ms() - start < NETCLOCK_WINDOW_MS {
        usbnet::main_pass();
        service_poll();
        for _ in 0..256 {
            core::hint::spin_loop();
        }
    }
    let el = (now_ms() - start).max(1) as u64;
    let polls_ps = (crate::net_tick::polls() - p0) * 1000 / el;
    let tx_ps = (usbnet::tx_frames() - t0) * 1000 / el;
    let loan = usbnet::loan_held_max_us();
    let ok = polls_ps <= NETCLOCK_POLLS_MAX && tx_ps <= NETCLOCK_TX_MAX && loan <= NETCLOCK_LOAN_MAX_US;
    serial_println!(
        ":: NETCLOCK: polls_per_s={} tx_per_s={} loan_held_max_us={} rx_ok={} lease=yes gw={} dns={} clock={} -> {} ::",
        polls_ps, tx_ps, loan, usbnet::rx_ok(), e1000::fmt_ip(&sntp_target()), e1000::fmt_ip(&dns_server()), crate::clock::source_word(crate::clock::source()), if ok { "PASS" } else { "FAIL" }
    );
}

/// NETFRAME (B368): `tests usbnet7` runs the stack's poll itself (the shell holds the main loop while a fixture
/// runs): build the stack if needed (its DHCP client then retransmits on smoltcp's own timer), one `service_poll`.
#[cfg(feature = "usbnet")]
pub fn usbnet7_poll() -> bool {
    {
        let mut g = STACK.lock();
        if !ensure_stack(&mut g) {
            return false;
        }
    }
    service_poll();
    true
}

/// STATUSTRAY (B426) — the address the DHCP lease applied (0 = none yet). Written in `dhcp_apply` beside `LEASED`.
static LEASE_IP: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// STATUSTRAY (B426) — the leased IPv4 address, or `None` before a lease (the static slirp config is not an address
/// the network item may state: it is a placeholder for the hand-rolled ARP pump, not a fact about the network).
pub fn lease_ip() -> Option<[u8; 4]> {
    if !LEASED.load(Ordering::Relaxed) { return None; }
    match LEASE_IP.load(Ordering::Relaxed) { 0 => None, v => Some(v.to_be_bytes()) }
}

/// USBNETDHCP (rmbp-ledger B538) — TAIL-APPENDED. The USB link's own DHCP client (`usbnet`'s tap, `net::dhcp`)
/// bound a lease inside the controller pass, where STACK may already be held by a pump (`raw_rx -> drive ->
/// deliver`), so it only records it; this applies it from the 5 s net tick (`dhcp_link_tick`, STACK free):
/// through `dhcp_apply` (SOCK-5 lease line, LEASED, LEASE_IP, the DNS server), then smoltcp's dhcpv4 socket
/// is removed — one DHCP client on the link once bound. A lease smoltcp landed first stands; the tap's is
/// reported and not re-applied.
#[cfg(feature = "usbnet")]
fn usb_lease_tick() {
    let Some((ip, mask, gw, dns)) = crate::drivers::xhci::usbnet::lease_pending() else { return };
    if LEASED.load(Ordering::Relaxed) {
        crate::drivers::xhci::usbnet::lease_applied();
        serial_println!("[dhcp] lease ip={}.{}.{}.{} -> not applied (the stack already holds a lease)", ip[0], ip[1], ip[2], ip[3]);
        return;
    }
    let mut g = STACK.lock();
    if !ensure_stack(&mut g) {
        return; // no NIC yet: the lease stays pending for the next tick
    }
    let Some(stack) = g.as_mut() else { return };
    let plen = mask.iter().map(|b| b.count_ones()).sum::<u32>().min(32) as u8;
    let cidr = Ipv4Cidr::new(Ipv4Address::new(ip[0], ip[1], ip[2], ip[3]), if plen == 0 { 24 } else { plen });
    let router = if gw == [0; 4] { None } else { Some(Ipv4Address::new(gw[0], gw[1], gw[2], gw[3])) };
    let dns_srv = if dns == [0; 4] { None } else { Some(Ipv4Address::new(dns[0], dns[1], dns[2], dns[3])) };
    dhcp_apply(stack, cidr, router, dns_srv);
    if let Some(h) = stack.dhcp.take() {
        let _ = stack.sockets.remove(h);
    }
    crate::drivers::xhci::usbnet::lease_applied();
    serial_println!("[dhcp] lease applied ip={}.{}.{}.{}/{} client=net smoltcp-dhcp=removed", ip[0], ip[1], ip[2], ip[3], cidr.prefix_len());
}

/// IDLENET (rmbp-ledger B672): the counting site's own starter for socket `sid` — `Ring3` for a socket a ring-3 row owns,
/// `None` for a kernel-owned one (`usize::MAX` owner), whose event then goes to its task's open `net_tick::scope` or to
/// nobody (the bucket `tests idlenet` must read 0).
fn idle_own(stack: &SmolStack, sid: usize) -> Option<crate::net_tick::Who> {
    match stack.reg.get(sid).and_then(|s| s.as_ref()) {
        Some((_, owner, _)) if *owner != usize::MAX => Some(crate::net_tick::Who::Ring3),
        _ => None,
    }
}

// NOTELEMETRY (rmbp-ledger B697, BP-bar-10, BP-net-11) — TAIL-APPENDED. The one socket-open point (`stack_connect`'s
// SYN, the only `note_connect` caller on x86) says WHY it connects: `[net] connect cause=<c> dst=<ip:port> by=<starter>`.
// The cause is the starter IDLENET's ledger credits (the task's open `net_tick::scope`, else the site's own name, else
// nobody), read back as the one conn slot this call moved — exact, because the SYN is issued and counted under `STACK`
// and no other x86 site counts a connect. Causes: `verb` (a user's command: the fetch verb, a routed shell verb, a
// ring-3 program the user launched, the SOCK ladder `tests sock` arms), `sntp`, `dns` (a lookup outside a verb; one a
// verb starts is the verb's — the outer scope wins), `dhcp`, else `none` — the `uncaused=` `tests notelemetry` must read
// 0. `update` (the A/B stage, B683) has no starter yet: the stage verb is owed, so nothing connects for it. The match
// over `Who` is exhaustive: a new starter does not compile until it is given a cause.

/// The cause and starter name of the one connect a ledger delta `d` holds (`("none", "nobody")` for the unattributed
/// slot, or a delta that moved nothing).
pub fn connect_cause(d: &crate::net_tick::Census) -> (&'static str, &'static str) {
    use crate::net_tick::Who;
    let Some(i) = d.conn.iter().position(|&n| n > 0) else { return ("none", "nobody") };
    for w in [Who::Dhcp, Who::Dns, Who::Sntp, Who::Fetch, Who::Witness, Who::Ring3, Who::Shell] {
        if w as usize == i {
            let cause = match w {
                Who::Fetch | Who::Shell | Who::Ring3 | Who::Witness => "verb",
                Who::Sntp => "sntp",
                Who::Dns => "dns",
                Who::Dhcp => "dhcp",
            };
            return (cause, w.name());
        }
    }
    ("none", "nobody")
}

/// Count one outbound connect on IDLENET's ledger (exactly as `note_connect` did) and say its cause and destination.
/// Called with `STACK` held (`stack_connect` step 1).
fn connect_said(own: Option<crate::net_tick::Who>, ip: [u8; 4], port: u16) {
    let before = crate::net_tick::LEDGER.census();
    crate::net_tick::note_connect(own);
    let (cause, by) = connect_cause(&crate::net_tick::LEDGER.census().since(&before));
    serial_println!("[net] connect cause={} dst={}.{}.{}.{}:{} by={}", cause, ip[0], ip[1], ip[2], ip[3], port, by);
}

/// WIFIDHCP (rmbp-ledger B831) — TAIL-APPENDED. The live default gateway and DNS server (big-endian octets, 0 = none),
/// for `tests wifi`'s S10b line (`wifi/verb.rs::wifidhcp`) after a lease over the kept station.
#[cfg(feature = "wifi10")]
pub fn route_view() -> ([u8; 4], [u8; 4]) {
    (CURRENT_GW.load(Ordering::Relaxed).to_be_bytes(), CURRENT_DNS.load(Ordering::Relaxed).to_be_bytes())
}

// ── STATIONLEASE (rmbp-ledger B862) — TAIL-APPENDED. The lease duration (DHCP option 51, RFC 2132 §9.2) for `tests wifi`'s
// S10b line. smoltcp 0.14's `dhcpv4::Config` carries no lease field, but its `packet` holds the last received DHCP payload
// when the socket was given a receive-packet buffer (`set_receive_packet_buffer`, copied before the state match), so at the
// Requesting -> Ack `Configured` event it is the ACK; smoltcp's own `DhcpRepr::parse` reads option 51. No fork, no second
// parser. Stored under `STACK` (`dhcp_event`'s caller holds it), read lock-free.

/// The lease seconds of the boot's last ACK the drain saw (0 = unread).
static LEASE_S: AtomicU32 = AtomicU32::new(0);

/// From `ensure_stack` (once per boot, under `STACK`): the DHCP socket's receive-packet buffer, 1500 octets leaked for the
/// boot (the socket borrows it `'static`, as `SocketSet<'static>` does its storage).
fn lease_buffer(sockets: &mut SocketSet<'static>, h: SocketHandle) {
    let buf: &'static mut [u8] = alloc::vec![0u8; 1500].leak();
    sockets.get_mut::<dhcpv4::Socket>(h).set_receive_packet_buffer(buf);
}

/// From `dhcp_event`'s `Configured` arm: the payload the socket kept, read for option 51.
fn lease_note(cfg: &dhcpv4::Config<'_>) {
    if let Some(p) = cfg.packet {
        if let Some((lease, t1, t2)) = ack_of(p.into_inner()) {
            if let Some(s) = lease {
                LEASE_S.store(s, Ordering::Relaxed);
            }
            ACK_T1.store(t1.unwrap_or(0), Ordering::Relaxed); // LEASERENEW (B888): the ACK's T1/T2 (options 58/59), 0 = absent
            ACK_T2.store(t2.unwrap_or(0), Ordering::Relaxed);
        }
    }
}

/// The lease seconds of a DHCP payload (the BOOTP message, not the Ethernet frame): `Some` only for a well-formed ACK
/// (RFC 2132 §9.6 type 5) carrying option 51. Pure (`wifi::data::kat`'s `lease` row).
pub(crate) fn lease_of(payload: &[u8]) -> Option<u32> {
    ack_of(payload).and_then(|a| a.0)
}

/// LEASERENEW (B888): the ONE parse of a kept DHCP payload — `Some((lease, T1, T2))` (options 51/58/59) only for a
/// well-formed ACK, through smoltcp's own `DhcpRepr::parse`. `lease_of` is its lease half.
fn ack_of(payload: &[u8]) -> Option<(Option<u32>, Option<u32>, Option<u32>)> {
    let p = smoltcp::wire::DhcpPacket::new_checked(payload).ok()?;
    let r = smoltcp::wire::DhcpRepr::parse(&p).ok()?;
    if !matches!(r.message_type, smoltcp::wire::DhcpMessageType::Ack) {
        return None;
    }
    Some((r.lease_duration, r.renew_duration, r.rebind_duration))
}

/// `wifi/verb.rs::wifidhcp`'s `lease=`: the seconds, or `None` while unread.
pub fn lease_secs() -> Option<u32> {
    match LEASE_S.load(Ordering::Relaxed) {
        0 => None,
        s => Some(s),
    }
}

// ── LEASERENEW (rmbp-ledger B888, BP-net-16) — TAIL-APPENDED. smoltcp 0.14's dhcpv4 socket renews on its own at T1
// (`socket/dhcpv4.rs:679`, a unicast REQUEST to the server) and, with the receive-packet buffer STATIONLEASE gives it,
// raises `Configured` on EVERY renewal ACK (`:419-425`). `service_poll` now drains it after the first lease: a renewal
// is said, a changed one re-applied through the ONE apply fn (`dhcp_apply`), a lost one (`Deconfigured`: expiry, NAK,
// `reset`) drops the address. No timer of our own: the renewal's timing is smoltcp's. All under `STACK` (the drain's
// caller holds it); the counters are read lock-free. Wire: `[net] dhcp renewed lease=<s|unread> ip=<same|changed:<ip>>
// t1_at=<ms>` and `[net] dhcp lease lost`.

/// Renewals said this boot (a smoltcp `Configured` while a lease was held).
static RENEWS: AtomicU32 = AtomicU32::new(0);
/// Of those, renewals whose config moved (address, prefix, router or DNS) and was re-applied.
static RENEW_CHANGED: AtomicU32 = AtomicU32::new(0);
/// Set by `dhcp_event`'s `Deconfigured` arm while a lease is held; taken by `dhcp_lost`.
static DHCP_LOST: AtomicBool = AtomicBool::new(false);
/// The last ACK's T1 / T2 seconds (options 58 / 59; 0 = absent), noted by `lease_note`.
static ACK_T1: AtomicU32 = AtomicU32::new(0);
static ACK_T2: AtomicU32 = AtomicU32::new(0);

/// smoltcp's lease when the ACK carried no option 51 (`socket/dhcpv4.rs:20`, `DEFAULT_LEASE_DURATION`).
const SMOLTCP_DEFAULT_LEASE_S: u64 = 120;

/// From `service_poll`'s drain: a `Configured` event. No lease held -> the first lease, through `dhcp_apply` exactly as
/// before (a late lease after `dhcp_acquire` gave up, or the next one after a loss). A lease held -> a renewal: compared
/// with the live config; re-applied through `dhcp_apply` only when it moved; said either way.
fn dhcp_renew(stack: &mut SmolStack, cidr: Ipv4Cidr, router: Option<Ipv4Address>, dns_srv: Option<Ipv4Address>) {
    if !LEASED.load(Ordering::Relaxed) {
        dhcp_apply(stack, cidr, router, dns_srv);
        return;
    }
    let pack = |a: Ipv4Address| { let o = a.octets(); u32::from_be_bytes([o[0], o[1], o[2], o[3]]) };
    let gw = router.unwrap_or(Ipv4Address::new(GATEWAY_IP[0], GATEWAY_IP[1], GATEWAY_IP[2], GATEWAY_IP[3]));
    let same_addr = matches!(stack.iface.ip_addrs().first(), Some(IpCidr::Ipv4(c)) if *c == cidr);
    let same_gw = CURRENT_GW.load(Ordering::Relaxed) == pack(gw);
    let same_dns = dns_srv.map_or(true, |d| CURRENT_DNS.load(Ordering::Relaxed) == pack(d));
    let same = same_addr && same_gw && same_dns;
    if !same {
        dhcp_apply(stack, cidr, router, dns_srv);
        RENEW_CHANGED.fetch_add(1, Ordering::Relaxed);
    }
    RENEWS.fetch_add(1, Ordering::Relaxed);
    let cap_ms = stack.dhcp.and_then(|h| stack.sockets.get::<dhcpv4::Socket>(h).max_lease_duration()).map(|d| d.total_millis());
    let lease = lease_secs();
    let t1 = t1_ms(lease, ACK_T1.load(Ordering::Relaxed), ACK_T2.load(Ordering::Relaxed), cap_ms);
    let lease_word = match lease { Some(s) => alloc::format!("{}", s), None => alloc::string::String::from("unread") };
    let a = cidr.address().octets();
    if same {
        serial_println!("[net] dhcp renewed lease={} ip=same t1_at={}", lease_word, now_ms() + t1 as i64);
    } else {
        serial_println!("[net] dhcp renewed lease={} ip=changed:{}.{}.{}.{} t1_at={}", lease_word, a[0], a[1], a[2], a[3], now_ms() + t1 as i64);
    }
}

/// From `service_poll`, after the drain: a lost lease (`DHCP_LOST`) drops the address and the default route and clears
/// the lease atomics, so the next `Configured` is a first lease again (the SOCK-5 line).
fn dhcp_lost(stack: &mut SmolStack) {
    if !DHCP_LOST.swap(false, Ordering::AcqRel) {
        return;
    }
    stack.iface.update_ip_addrs(|addrs| addrs.clear());
    let _ = stack.iface.routes_mut().remove_default_ipv4_route();
    UNLEASED.store(true, Ordering::Release);
    LEASED.store(false, Ordering::Relaxed);
    LEASE_IP.store(0, Ordering::Relaxed);
    CURRENT_GW.store(0, Ordering::Relaxed);
    CURRENT_DNS.store(0, Ordering::Relaxed);
    serial_println!("[net] dhcp lease lost");
}

/// T1 in ms after the ACK, by smoltcp 0.14's own rule (`socket/dhcpv4.rs:470-476` the cap, `:512-544` T1/T2): the lease
/// (option 51, else 120 s) capped by the socket's `max_lease_duration`; T1 = option 58 when T1 < T2 < lease (or only T1
/// and T1 < lease), min(lease/2, T2) when only T2 < lease, else lease/2. `t1`/`t2` 0 = absent. Pure.
fn t1_ms(lease_s: Option<u32>, t1: u32, t2: u32, cap_ms: Option<u64>) -> u64 {
    let mut lease = lease_s.map_or(SMOLTCP_DEFAULT_LEASE_S, |s| s as u64) * 1000;
    if let Some(c) = cap_ms {
        lease = lease.min(c);
    }
    let r = if t1 == 0 { None } else { Some(t1 as u64 * 1000) };
    let b = if t2 == 0 { None } else { Some(t2 as u64 * 1000) };
    match (r, b) {
        (Some(r), Some(b)) if r < b && b < lease => r,
        (Some(r), None) if r < lease => r,
        (None, Some(b)) if b < lease => (lease / 2).min(b),
        _ => lease / 2,
    }
}

/// `tests dhcprenew` (tests.rs tail): one renewal driven through smoltcp's PUBLIC socket API on the live lease (slirp's
/// 86400 s lease puts T1 at 12 h): cap the lease at `cap_s` (`set_max_lease_duration`) and `reset()` the socket — the
/// held lease is lost (`[net] dhcp lease lost`), the next ACK is capped, T1 lands cap/2 later and the renewal is said.
/// The shell holds the main loop while a fixture runs, so this runs `service_poll` itself (netclock_selftest's shape)
/// until the lease came back AND a renewal landed, or `budget_ms`; then the cap is lifted, so the next renewal takes the
/// server's full lease. `Ok((reacquired, first lease seconds or 0, renewals, changed))`; `Err` = the SKIP reason.
pub fn renew_probe(cap_s: u64, budget_ms: i64) -> Result<(bool, u32, u32, u32), &'static str> {
    {
        let mut g = STACK.lock();
        let Some(stack) = g.as_mut() else { return Err("no-stack") };
        let Some(h) = stack.dhcp else { return Err("no-dhcp-socket") };
        if !LEASED.load(Ordering::Relaxed) {
            return Err("no-lease");
        }
        let s = stack.sockets.get_mut::<dhcpv4::Socket>(h);
        s.set_max_lease_duration(Some(smoltcp::time::Duration::from_secs(cap_s)));
        s.reset();
    }
    kick();
    let r0 = RENEWS.load(Ordering::Relaxed);
    let c0 = RENEW_CHANGED.load(Ordering::Relaxed);
    let start = now_ms();
    let mut lost = false;
    let mut reacquired = false;
    let mut first = 0u32;
    while now_ms() - start < budget_ms {
        service_poll();
        if !LEASED.load(Ordering::Relaxed) {
            lost = true;
        } else if lost && !reacquired {
            reacquired = true;
            first = lease_secs().unwrap_or(0);
        }
        if reacquired && RENEWS.load(Ordering::Relaxed) != r0 {
            break;
        }
        for _ in 0..256 {
            core::hint::spin_loop();
        }
    }
    {
        let mut g = STACK.lock();
        if let Some(stack) = g.as_mut() {
            if let Some(h) = stack.dhcp {
                stack.sockets.get_mut::<dhcpv4::Socket>(h).set_max_lease_duration(None);
            }
        }
    }
    Ok((reacquired, first, RENEWS.load(Ordering::Relaxed).wrapping_sub(r0), RENEW_CHANGED.load(Ordering::Relaxed).wrapping_sub(c0)))
}

/// STATIONREJOIN (rmbp-ledger B891): the link under the stack re-joined (`wifi/bringup/join.rs::restack`), so the one DHCP
/// socket is reset through smoltcp's PUBLIC `reset()` (`renew_probe`'s call, without its cap): a held lease raises
/// `Deconfigured` on the next poll, `dhcp_lost` drops it, and the next `Configured` is a first lease through `dhcp_apply`.
/// `false` = no stack or no DHCP socket. The caller holds no lock of its own (order: `STACK` first).
pub fn dhcp_reset() -> bool {
    {
        let mut g = STACK.lock();
        let Some(stack) = g.as_mut() else { return false };
        let Some(h) = stack.dhcp else { return false };
        stack.sockets.get_mut::<dhcpv4::Socket>(h).reset();
    }
    kick();
    true
}

// ══════════ READSIDE13 (SR10256) — whose socket a kernel-owned slot is, across a death ══════════
//
// A task can be reaped inside a wait (`reap_killed` runs no drop). A socket the kernel opens for its own exchange (owner
// `usize::MAX`: a lookup, SNTP, a shell verb's fetch) records the task that opened it; when that task is reaped the slot is
// marked, and the next caller to take `STACK` closes it ([`StackLock::try_lock`]), with the sockets of the ended rows.

/// The task that opened each kernel-owned socket (0 = none, or no task), or [`DEAD`]: it was reaped.
static KERNEL_TID: [core::sync::atomic::AtomicU64; NSOCK] = [const { core::sync::atomic::AtomicU64::new(0) }; NSOCK];
const DEAD: u64 = u64::MAX;

/// Called under `STACK` as the slot is filled.
fn kernel_owner_note(sid: usize, owner: usize) {
    let tid = if owner >= LOOKUP_OWNER { crate::arch::sched::current_id().unwrap_or(0) } else { 0 };
    KERNEL_TID[sid].store(tid, Ordering::Release);
}

/// The reap backstop (x86 `reap_killed`, IF=0, scheduler stack): mark the kernel-owned sockets of dead task `tid`. Atomics
/// only: `STACK` may be held by a task this core preempted. Ids are monotonic, so no live socket matches.
pub fn release_dead(tid: u64) {
    if tid != 0 && tid != DEAD {
        for t in KERNEL_TID.iter() {
            let _ = t.compare_exchange(tid, DEAD, Ordering::AcqRel, Ordering::Relaxed);
        }
    }
}

/// NETDEVLOCK (LEDGER SR10339): `tests netlock` — the dead core itself, on the real locks, holder and receiver on ONE core.
/// Device leg: a task keeps [`e1000::NET_DEVICE`] for longer than a time slice, eight times, as `usb-pump` did when it was
/// switched out; the receiver, interrupts masked as in a system call, asks for the same lock and then runs the receive path's
/// own [`rx_ready`]. Stack leg: a task keeps [`STACK`] the same way with interrupts on (its holds are long by design, so it IS
/// switched out); the receiver, masked, first does what a dying program does ([`free_row_sockets`], on a row no program has, with
/// one socket open), which must not wait at all, then waits with the path's own `lock`, which must let the holder run. The
/// real ones waited for ever; here a wait of [`wit::GIVE_UP_MS`] is counted `stuck`. `row_left` = sockets of the ended row
/// still open at the end. Last leg: a receive sleeps on a socket and a
/// second task on its core, which runs only if the receive gives way, closes the socket and opens its slot again: the receive
/// must end then (`gone_ms`, far under `RECV_MS`), not wait on the new owner's socket.
/// `:: NETLOCK: dev_holds=8 dev_asks=<n> switched_out=0 if_in_hold=0 stack_holds=8 stack_waits=<n> teardowns=<n> row_left=0 stuck=0 gone_ms=<n> -> PASS ::`.
#[cfg(feature = "witness")]
pub mod wit {
    use super::{ensure_stack, free_row_sockets, rx_ready, sock_gen, stack_bind, stack_close, stack_open, stack_recvfrom};
    use super::{e1000, AtomicU32, Sock, RECV_MS, STACK};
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
            {
                let _g = STACK.lock();
                keep(&STACK_AT);
            }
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
                        let _ = rx_ready(false); // the line the core died in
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
                drop(STACK.lock());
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
        if !e1000::nic_present() || !stack_built() {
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
        let left = STACK.lock().as_ref().map_or(0, |st| st.reg.iter().flatten().filter(|(_, o, _)| *o == ROW).count());
        let ok = downs > 0 && left == 0 && ENDED.load(Acquire) == 3 && held == 3 && asks > 0 && waits > 0 && stuck == 0 && out == 0 && on == 0 && (gone as i64) < RECV_MS / 2;
        serial_println!(
            ":: NETLOCK: dev_holds={} dev_asks={} switched_out={} if_in_hold={} stack_holds={} stack_waits={} teardowns={} row_left={} stuck={} gone_ms={} -> {} ::",
            if held & 1 != 0 { HOLDS } else { 0 }, asks, out, on, if held & 2 != 0 { HOLDS } else { 0 }, waits, downs, left, stuck,
            if gone == u32::MAX { -1 } else { gone as i64 }, if ok { "PASS" } else { "FAIL" }
        );
    }

    /// The stack exists or can be built now (no DHCP: `init` runs that).
    fn stack_built() -> bool {
        ensure_stack(&mut STACK.lock())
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
    use super::{close_own, e1000, reassign_owner, sock_gen, sock_use, stack_close, stack_connect, stack_open_tcp, ConnectOutcome, Refused, Sock, LOOKUP_MAX, LOOKUP_OWNER, NSOCK, RING3_MAX, ROW_MAX};
    use crate::arch::ms;
    use crate::arch::sched::sleep_ticks;
    use crate::arch::syscall::{bg_kill, bg_poll, spawn_user_image_bg, BgPoll};

    pub const ROUNDS: usize = NSOCK + 8;
    const ENDS: usize = NSOCK / ROW_MAX + 1;
    pub const TURNS: usize = 500;
    /// Programs that hold every socket programs may have.
    const CROWD: usize = RING3_MAX / ROW_MAX;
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

    /// SR10746: a program at its limit of lookups is refused one more, and another program still gets its own.
    fn lookups(mine: usize, other: usize) -> bool {
        let open = |row| Sock::open(LOOKUP_OWNER + row, false);
        let got: alloc::vec::Vec<_> = (0..=LOOKUP_MAX).map(|_| open(mine)).chain([open(other)]).collect();
        got.iter().flatten().for_each(|&sid| stack_close(sid));
        got.iter().enumerate().all(|(i, r)| if i == LOOKUP_MAX { *r == Err(Refused::Program) } else { r.is_ok() })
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
        wait(30_000, || sock_use(0).1 == RING3_MAX);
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

        let (moved, asks) = (handover(mine, other), lookups(mine, other));

        let quiet = wait(15_000, || sock_use(0).2 == 0);
        let (_, used, closing) = sock_use(0);
        let ok = cycled == ROUNDS as i64 && cycle_left == 0 && threads == want && race_left == 0
            && full == RING3_MAX && refused == ENFILE && crowd_left == 0 && together > super::NCLOSE && ends == ENDS && end_left == 0
            && held == ROW_MAX && kill_left == 0 && foreign == "refused" && moved && asks && quiet && used == used0;
        serial_println!(
            ":: SOCKCLOSE: table={} per_program={} cycled={} want={} left={} ended_holding={}/{} last={} left={} killed_holding={} left={} kill=\"{}\" threads={}/{} left={} crowd={} next={} closing={}->{} left={} foreign={} handover={} lookups={} in_use={}->{} closing={} ms={} -> {} ::",
            NSOCK, ROW_MAX, cycled, ROUNDS, cycle_left, ends, ENDS, last, end_left, held, kill_left as isize, said,
            threads, want, race_left, full, refused, before, together, crowd_left, foreign, moved, asks, used0, used, closing,
            ms().saturating_sub(t0), if ok { "PASS" } else { "FAIL" }
        );
    }
}
