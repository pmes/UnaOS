// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — kernel-by-ruling (R90; NATIVENET: the network card's link; no policy, no store)
//! The card: how its frames come and go, the address the network gave this machine, and who was heard there.
//!
//! The task alone reads and writes the card, and never under the stack's lock ([`receive`], [`send`]).
//!
//! **Datagrams** come in through one raw socket of smoltcp and go to whoever hears them ([`Stack::deliver`]): many sockets may
//! share a port, which smoltcp's do not. They go out through a smoltcp socket of the sender's own, so a host that does not
//! answer holds up nobody else.

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::net::{IpAddr, Ipv4Addr, SocketAddr};

use smoltcp::iface::{Interface, SocketHandle, SocketSet};
use smoltcp::phy::ChecksumCapabilities;
use smoltcp::socket::raw;
use smoltcp::time::Instant;
use smoltcp::wire::{
    ArpPacket, ArpRepr, EthernetAddress, EthernetFrame, EthernetProtocol, HardwareAddress, IpCidr, IpProtocol, IpVersion,
    Ipv4Cidr, Ipv4Packet, UdpPacket, UdpRepr,
};
use una_abi::NET_IFACE_WIRE;

use super::{dev, now_ms, Link, Stack};

/// The longest frame a card gives.
const FRAME_MAX: usize = 2_048;
/// The longest datagram that is one frame: 1500 without the headers of IPv4 and UDP.
pub const DATAGRAM_MAX: usize = 1_472;
/// Neighbours that are remembered; the one heard longest ago makes room.
const SEEN_MAX: usize = 256;

/// How a driver moves whole Ethernet frames. Each call holds the driver's own lock for a moment.
pub struct NicOps {
    /// The next received frame, if there is one.
    pub rx: fn(&mut [u8]) -> Option<usize>,
    pub tx: fn(&[u8]),
    /// `None`: there is no card (yet).
    pub mac: fn() -> Option<[u8; 6]>,
    pub link_up: fn() -> bool,
    /// Is a frame waiting? Changes nothing.
    pub rx_ready: fn() -> bool,
    /// Is there room for one more frame?
    pub tx_ready: fn() -> bool,
    /// What kind of card, never which board (R16).
    pub name: &'static str,
}

/// This machine's address on the network.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Config {
    pub ip: Ipv4Addr,
    pub prefix: u8,
    pub gw: Option<Ipv4Addr>,
    pub dns: Option<Ipv4Addr>,
}

impl Config {
    fn mask(&self) -> u32 {
        u32::MAX.checked_shl(32 - u32::from(self.prefix.min(32))).unwrap_or(0)
    }

    fn near(&self, ip: Ipv4Addr) -> bool {
        (u32::from(ip) ^ u32::from(self.ip)) & self.mask() == 0
    }

    pub fn is_broadcast(&self, ip: Ipv4Addr) -> bool {
        self.prefix < 31 && self.near(ip) && u32::from(ip) | self.mask() == u32::MAX
    }

    /// Who takes a packet for `ip`: itself, or the router.
    pub fn next_hop(&self, ip: Ipv4Addr) -> Option<Ipv4Addr> {
        if self.near(ip) { Some(ip) } else { self.gw }
    }
}

/// A neighbour that was heard.
struct Seen {
    ip: Ipv4Addr,
    mac: [u8; 6],
    /// `now_ms`.
    at: u64,
}

pub struct Wire {
    pub(super) link: Link,
    pub config: Option<Config>,
    /// smoltcp's DHCP client (`lease.rs`).
    pub dhcp: Option<SocketHandle>,
    /// Every IPv4 datagram that comes in.
    udp: SocketHandle,
    seen: Vec<Seen>,
}

/// What a frame is to the stack.
enum Frame<'a> {
    /// An IPv4 packet, and the card it came from.
    Ip(&'a [u8], [u8; 6]),
    Arp(Ipv4Addr, [u8; 6]),
    /// Not for this machine, or nothing it knows.
    Other,
}

fn read(p: &[u8]) -> Frame<'_> {
    let Ok(f) = EthernetFrame::new_checked(p) else { return Frame::Other };
    match f.ethertype() {
        EthernetProtocol::Ipv4 => Frame::Ip(f.payload(), f.src_addr().0),
        EthernetProtocol::Arp => match ArpPacket::new_checked(f.payload()).and_then(|a| ArpRepr::parse(&a)) {
            Ok(ArpRepr::EthernetIpv4 { source_hardware_addr, source_protocol_addr, .. }) => Frame::Arp(source_protocol_addr, source_hardware_addr.0),
            _ => Frame::Other,
        },
        _ => Frame::Other, // no IPv6 on the wire yet
    }
}

impl Wire {
    pub fn new(mac: [u8; 6], now: Instant) -> Wire {
        let mut dev = dev::Queue::wire();
        let iface = Interface::new(super::seeded(HardwareAddress::Ethernet(EthernetAddress(mac))), &mut dev, now);
        let mut set = SocketSet::new(Vec::new());
        let buffer = |packets, bytes| raw::PacketBuffer::new(alloc::vec![raw::PacketMetadata::EMPTY; packets], alloc::vec![0; bytes]);
        let udp = set.add(raw::Socket::new(Some(IpVersion::Ipv4), Some(IpProtocol::Udp), buffer(4, 2 * FRAME_MAX), buffer(0, 0)));
        Wire { link: Link { iface, set, dev }, config: None, dhcp: None, udp, seen: Vec::new() }
    }

    /// Another card is in the machine's place, or the same.
    pub fn card(&mut self, mac: [u8; 6]) {
        let mac = HardwareAddress::Ethernet(EthernetAddress(mac));
        if self.link.iface.hardware_addr() != mac {
            self.link.iface.set_hardware_addr(mac);
            self.seen.clear();
        }
    }

    /// The machine's address from now on; `None`: it has none.
    pub fn set(&mut self, config: Option<Config>) {
        self.config = config;
        self.link.iface.update_ip_addrs(|a| {
            a.clear();
            if let Some(c) = config {
                let _ = a.push(IpCidr::Ipv4(Ipv4Cidr::new(c.ip, c.prefix)));
            }
        });
        let routes = self.link.iface.routes_mut();
        routes.remove_default_ipv4_route();
        if let Some(gw) = config.and_then(|c| c.gw) {
            let _ = routes.add_default_ipv4_route(gw);
        }
    }

    fn note(&mut self, ip: Ipv4Addr, mac: [u8; 6]) {
        if ip.is_unspecified() || self.config.is_none_or(|c| !c.near(ip)) {
            return;
        }
        let at = now_ms();
        if let Some(s) = self.seen.iter_mut().find(|s| s.ip == ip) {
            (s.mac, s.at) = (mac, at);
            return;
        }
        if self.seen.len() >= SEEN_MAX {
            if let Some(i) = (0..self.seen.len()).min_by_key(|&i| self.seen[i].at) {
                self.seen.swap_remove(i);
            }
        }
        self.seen.push(Seen { ip, mac, at });
    }

    /// The card of neighbour `ip`, and how many milliseconds ago it was heard.
    pub fn neighbour(&self, ip: Ipv4Addr) -> Option<([u8; 6], u64)> {
        self.seen.iter().find(|s| s.ip == ip).map(|s| (s.mac, now_ms().saturating_sub(s.at)))
    }

    /// Who leads to `ip` was asked for since `since` and said nothing.
    pub fn silent(&self, ip: IpAddr, since: u64) -> bool {
        /// smoltcp asks once a second.
        const ASKED_MS: u64 = 3_000;
        /// smoltcp knows a neighbour for a minute after it was heard.
        const KNOWN_MS: u64 = 60_000;
        let IpAddr::V4(ip) = ip else { return true };
        let waited = now_ms().saturating_sub(since);
        waited >= ASKED_MS && self.config.and_then(|c| c.next_hop(ip)).and_then(|hop| self.neighbour(hop)).is_none_or(|(_, ago)| ago > KNOWN_MS + waited)
    }

    /// Look at the next frame before smoltcp does. The IP packet in it; `Err`: it is nobody's here and goes.
    pub fn look(&mut self) -> Option<Result<Option<&[u8]>, ()>> {
        let me = self.config.map(|c| c.ip);
        let (heard, drop) = match read(self.link.dev.rx.front()?) {
            Frame::Arp(ip, mac) => (Some((ip, mac)), false),
            Frame::Ip(p, mac) => {
                let Ok(p) = Ipv4Packet::new_checked(p) else { return Some(Err(())) };
                let from = p.src_addr();
                // These addresses are this machine's alone: a frame that says so lies.
                if from.is_loopback() || p.dst_addr().is_loopback() || Some(from) == me {
                    return Some(Err(()));
                }
                // An address the network did not tell with ARP is not learnt from a packet, only heard again.
                (self.neighbour(from).filter(|n| n.0 == mac).map(|_| (from, mac)), false)
            }
            Frame::Other => (None, true),
        };
        if let Some((ip, mac)) = heard {
            self.note(ip, mac);
        }
        if drop {
            return Some(Err(()));
        }
        Some(Ok(match read(self.link.dev.rx.front()?) {
            Frame::Ip(p, _) => Some(p),
            _ => None,
        }))
    }

    /// The datagrams that came in with the last frame, as IPv4 packets.
    fn letters(&mut self) -> Vec<Vec<u8>> {
        let s = self.link.set.get_mut::<raw::Socket>(self.udp);
        let mut all = Vec::new();
        while let Ok(p) = s.recv() {
            all.push(p.to_vec());
        }
        all
    }
}

impl Stack {
    /// The datagrams of the last frame go to whoever hears them.
    pub(super) fn hand_out(&mut self) {
        let Some(w) = &mut self.wire else { return };
        let config = w.config;
        for p in w.letters() {
            let Ok(ip) = Ipv4Packet::new_checked(&p[..]) else { continue };
            let (from, to) = (ip.src_addr(), ip.dst_addr());
            let ours = to.is_multicast() || to.is_broadcast() || config.is_some_and(|c| c.ip == to || c.is_broadcast(to));
            let Ok(u) = UdpPacket::new_checked(ip.payload()) else { continue };
            if !ours || UdpRepr::parse(&u, &from.into(), &to.into(), &ChecksumCapabilities::default()).is_err() {
                continue;
            }
            let group = to.is_multicast().then_some(NET_IFACE_WIRE);
            self.deliver(SocketAddr::new(from.into(), u.src_port()), SocketAddr::new(to.into(), u.dst_port()), group, u.payload());
        }
    }
}

// ---- the card, without the stack ----

#[cfg(target_arch = "x86_64")]
pub fn nic() -> Option<&'static NicOps> {
    use crate::drivers::e1000;
    /// The driver module picks the card there is: e1000, USB, Wi-Fi.
    static CARD: NicOps = NicOps {
        rx: e1000::raw_rx,
        tx: e1000::raw_tx,
        mac: || e1000::hw_addr().map(|h| h.0),
        link_up: || e1000::hw_addr().is_some_and(|h| h.2),
        rx_ready: e1000::frame_waits,
        tx_ready: e1000::frame_fits,
        name: "ethernet",
    };
    Some(&CARD)
}

#[cfg(target_arch = "aarch64")]
static NIC: core::sync::atomic::AtomicPtr<NicOps> = core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());

/// The driver of the card is up.
#[cfg(target_arch = "aarch64")]
pub fn register_nic(ops: &'static NicOps) {
    NIC.store((ops as *const NicOps).cast_mut(), core::sync::atomic::Ordering::Release);
    super::ring();
}

#[cfg(target_arch = "aarch64")]
pub fn nic() -> Option<&'static NicOps> {
    // SAFETY: null, or what `register_nic` was given, which lives for ever.
    unsafe { NIC.load(core::sync::atomic::Ordering::Acquire).as_ref() }
}

pub fn mac() -> Option<[u8; 6]> {
    (nic()?.mac)()
}

/// Is a frame waiting in the card?
pub fn waits() -> bool {
    nic().is_some_and(|n| (n.rx_ready)())
}

static RECEIVED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Frames the card gave since boot.
pub fn received() -> u32 {
    RECEIVED.load(core::sync::atomic::Ordering::Relaxed)
}

/// Up to `n` frames out of the card.
pub fn receive(n: usize, buf: &mut Vec<u8>) -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    let Some(nic) = nic() else { return all };
    buf.resize(FRAME_MAX, 0);
    while all.len() < n {
        let Some(len) = (nic.rx)(buf) else { break };
        RECEIVED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        all.push(buf[..len.min(FRAME_MAX)].to_vec());
    }
    all
}

/// Frames into the card, as many as it has room for. False: some are left.
pub fn send(out: &mut VecDeque<Vec<u8>>) -> bool {
    let Some(nic) = nic() else {
        out.clear();
        return true;
    };
    while let Some(p) = out.front() {
        if !(nic.tx_ready)() {
            return false;
        }
        crate::net_phy::classify_tx(p);
        (nic.tx)(p);
        out.pop_front();
    }
    true
}
