// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// NET-PHY — the shared, arch-neutral `smoltcp::phy::Device` adapter.
//
// ## Why this module exists
//
// Three NIC seams bind a `smoltcp` interface over a device's RX/TX rings, and each carried a
// near-identical copy of the `phy::Device` / `RxToken` / `TxToken` boilerplate that sits between smoltcp
// and the driver's raw-frame accessors:
//   * x86 `smolnet.rs`     — the e1000e (SOCK-1..7, the DEFAULT x86 net stack)
//   * aarch64 `rtl8168_tegra.rs` — ORIN-NET-4 (Realtek RTL8168 on Orin)
//   * aarch64 `virtio_net.rs`    — AARCH64-VNET (virtio-net under QEMU virt)
//
// This module hosts that boilerplate ONCE, parameterized over a tiny [`RawNic`] trait
// (`transmit` / `rx_frame_raw` / `mac`) that each driver implements against its own device registry.
// ZERO behavior change: the adapter's datapath, the short-lock discipline, the no-alloc struct-local
// scratch, and the smoltcp capability shape are the exact code the drivers carried — now shared rather
// than duplicated across two arches.
//
// ## Home
//
// This lives at the crate root (`crates/kernel/src/net_phy.rs`), NOT under `arch/`, because it is shared
// by both the x86 default net stack and the aarch64 net drivers. It cannot live in a module named `net`:
// the kernel depends on an EXTERNAL crate `net` (`net::ethernet` / `net::arp`, used by `smolnet.rs`), and
// an internal `crate::net` module would shadow that extern crate inside this crate. A flat top-level file
// next to `smolnet.rs` is the arch-neutral home that avoids the collision.
//
// ## The RX observer seam
//
// x86 `smolnet.rs` additionally snoops inbound ARP replies as they cross `receive()` (smoltcp hides the
// resolved neighbor MAC, so the `arp`/`ping` shell commands recover it by watching the wire). The aarch64
// drivers do not. Rather than fork the adapter, `SmoltcpPhy` is generic over an [`RxObserver`] `O` (default
// `()` — a zero-cost no-op) whose `observe` runs on every received frame BEFORE the tokens are minted.
// aarch64 uses `O = ()` (compiles to the exact pre-share datapath); x86 supplies an ARP-snooping observer,
// reproducing its old `receive()` byte-for-byte.
//
// ## Gating
//
// Compiled only when at least one net feature is on (`any(net4, vnet, smolnet)`) — each of those pulls the
// optional `smoltcp` dep. With none, the module — and the smoltcp dep — vanish. Each driver / stack file
// remains additionally gated on its own feature (and, for smolnet, `target_arch = "x86_64"`), so this
// module compiles under any combination without dead-code warnings.

#![cfg(any(feature = "net4", feature = "vnet", feature = "smolnet", feature = "genet", feature = "net6"))] // NET6 joins the gate: the shared socket surface lives at this file's tail. LINE-NEUTRAL edit of the existing attribute — no line is added above any code, so no `panic::Location` moves and the knob-off images cannot.

use core::marker::PhantomData;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::time::Instant;

/// A full Ethernet frame fits (the drivers' per-descriptor buffers are 2048); the Device scratch is
/// struct-local (no heap growth). Shared by every net adapter.
pub const FRAME_CAP: usize = 1536;

/// The raw-frame seam a driver implements so the shared [`SmoltcpPhy`] can move L2 frames to/from its
/// rings. All three are associated functions (no `self`) because each driver reaches its one registered
/// NIC through a module-static registry (`NET_DEVICE` / `NET4_DEVICE` / `VNET_DEVICE`) behind a short-held
/// lock — the e1000 `raw_rx`/`raw_tx` discipline: never hold the registry lock across a smoltcp poll.
pub trait RawNic {
    /// Pop one raw RX Ethernet frame into `out` (recycling the descriptor), or `None` if the ring is
    /// empty. Length-clamped by the driver so a misbehaving NIC cannot force an out-of-bounds slice.
    fn rx_frame_raw(out: &mut [u8]) -> Option<usize>;
    /// Transmit one raw L2 frame (smoltcp builds the full Ethernet frame).
    fn transmit(frame: &[u8]);
    /// The station MAC, or `None` if no NIC is registered.
    fn mac() -> Option<[u8; 6]>;
    /// NETCLOCK (B335): room for one more frame right now. A NIC whose transmit is asynchronous (the USB
    /// dongle's bounded TX ring) answers `false` while full, and [`SmoltcpPhy`]'s `transmit` then returns
    /// `None` — smoltcp's back-pressure: the packet stays in its socket and goes on a later poll. Default
    /// `true` (the synchronous rings), so every existing NIC compiles to the old datapath.
    #[inline(always)]
    fn tx_ready() -> bool {
        true
    }
}

/// An observer run on every frame the phy receives, BEFORE the RX/TX tokens are minted. The default
/// implementation for `()` is a zero-cost no-op (the aarch64 drivers use it, compiling to the exact
/// pre-share datapath). x86 `smolnet` supplies an ARP-snooping observer so `arp`/`ping` can recover the
/// resolved neighbor MAC that smoltcp hides.
pub trait RxObserver {
    /// Called once per received frame with the raw L2 bytes. Must not block / re-enter the NIC.
    fn observe(&mut self, frame: &[u8]);
}

impl RxObserver for () {
    #[inline(always)]
    fn observe(&mut self, _frame: &[u8]) {}
}

/// A `smoltcp::phy::Device` backed by a [`RawNic`], with an optional [`RxObserver`]. Owns RX/TX scratch so
/// the tokens can borrow disjoint fields (smoltcp hands out both from one `receive()` to build a reply in
/// place). `O` defaults to `()` (no observer) — the aarch64 shape.
pub struct SmoltcpPhy<N: RawNic, O: RxObserver = ()> {
    rx: [u8; FRAME_CAP],
    rlen: usize,
    tx: [u8; FRAME_CAP],
    /// The per-frame RX observer (ARP-snoop on x86; `()` = nothing on aarch64). Public so a caller can
    /// read whatever state the observer accumulated after a poll (e.g. the snooped MAC).
    pub obs: O,
    _nic: PhantomData<N>,
}

impl<N: RawNic> SmoltcpPhy<N, ()> {
    /// A phy with no RX observer (the aarch64 shape). `SmoltcpPhy::<Nic>::new()`.
    pub fn new() -> Self {
        SmoltcpPhy {
            rx: [0; FRAME_CAP],
            rlen: 0,
            tx: [0; FRAME_CAP],
            obs: (),
            _nic: PhantomData,
        }
    }
}

impl<N: RawNic, O: RxObserver> SmoltcpPhy<N, O> {
    /// A phy carrying the given RX observer (the x86 ARP-snoop shape).
    pub fn with_observer(obs: O) -> Self {
        SmoltcpPhy {
            rx: [0; FRAME_CAP],
            rlen: 0,
            tx: [0; FRAME_CAP],
            obs,
            _nic: PhantomData,
        }
    }
}

pub struct PhyRxToken<'a> {
    buf: &'a [u8],
}
pub struct PhyTxToken<'a, N: RawNic> {
    buf: &'a mut [u8],
    _nic: PhantomData<N>,
}

impl RxToken for PhyRxToken<'_> {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(self.buf)
    }
}
impl<N: RawNic> TxToken for PhyTxToken<'_, N> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        let n = len.min(self.buf.len());
        let r = f(&mut self.buf[..n]);
        classify_tx(&self.buf[..n]);
        N::transmit(&self.buf[..n]);
        r
    }
}

// ── NET-ARP-1: TX-emission count witness ─────────────────────────────────────────────────────────
//
// The boot-P7/boot-29 question was "does smoltcp's poll ever get to EMIT?" — these counters answer it
// on the wire side of the seam: every frame smoltcp hands the phy is classified as it crosses
// `TxToken::consume` (i.e. the exact moment it is handed to the NIC TX ring), so the drivers' gated
// `[netarp1] smoltcp emitted N frames (arp-reply=X dhcp=Y)` line is an emission proof, not a poll-loop
// guess. Shared by every adapter (x86 smolnet counts too; only the aarch64 binds print the line today).

static TX_TOTAL: AtomicU32 = AtomicU32::new(0);
static TX_ARP_REPLY: AtomicU32 = AtomicU32::new(0);
static TX_DHCP: AtomicU32 = AtomicU32::new(0);

/// Classify one outbound L2 frame for the NET-ARP-1 emission witness: total, ARP replies
/// (ethertype 0x0806, opcode 2) and DHCP client datagrams (IPv4/UDP 68 → 67).
fn classify_tx(frame: &[u8]) {
    TX_TOTAL.fetch_add(1, Ordering::Relaxed);
    if frame.len() < 14 {
        return;
    }
    let et = u16::from_be_bytes([frame[12], frame[13]]);
    if et == 0x0806 {
        // ARP opcode is bytes 6..8 of the ARP payload (offset 20..22 in the frame); reply = 2.
        if frame.len() >= 22 && frame[20] == 0 && frame[21] == 2 {
            TX_ARP_REPLY.fetch_add(1, Ordering::Relaxed);
        }
    } else if et == 0x0800 && frame.len() >= 14 + 20 && frame[23] == 17 {
        // IPv4/UDP: ports sit right after the IHL-sized header.
        let ihl = ((frame[14] & 0x0f) as usize) * 4;
        let udp = 14 + ihl;
        if frame.len() >= udp + 4 {
            let sp = u16::from_be_bytes([frame[udp], frame[udp + 1]]);
            let dp = u16::from_be_bytes([frame[udp + 2], frame[udp + 3]]);
            if sp == 68 && dp == 67 {
                TX_DHCP.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// Snapshot the NET-ARP-1 emission counters: `(total, arp_reply, dhcp)`. Cumulative since boot.
pub fn tx_emission_counts() -> (u32, u32, u32) {
    (
        TX_TOTAL.load(Ordering::Relaxed),
        TX_ARP_REPLY.load(Ordering::Relaxed),
        TX_DHCP.load(Ordering::Relaxed),
    )
}

// NETDEVLOCK (LEDGER SR10339): the frames the stack handed a link and the link dropped, on every link: its lock was held
// elsewhere that instant, or its TX ring was full. TCP sends such a frame again; a datagram is gone, so the drop is counted.
static TX_DROP_BUSY: AtomicU32 = AtomicU32::new(0);
static TX_DROP_FULL: AtomicU32 = AtomicU32::new(0);

/// The link's lock was busy: one frame dropped.
pub fn tx_drop_busy() {
    TX_DROP_BUSY.fetch_add(1, Ordering::Relaxed);
}

/// The link's TX ring was full: one frame dropped.
pub fn tx_drop_full() {
    TX_DROP_FULL.fetch_add(1, Ordering::Relaxed);
}

/// Frames dropped since boot: (busy lock, full ring).
pub fn tx_drops() -> (u32, u32) {
    (TX_DROP_BUSY.load(Ordering::Relaxed), TX_DROP_FULL.load(Ordering::Relaxed))
}

impl<N: RawNic, O: RxObserver> Device for SmoltcpPhy<N, O> {
    type RxToken<'a>
        = PhyRxToken<'a>
    where
        Self: 'a;
    type TxToken<'a>
        = PhyTxToken<'a, N>
    where
        Self: 'a;

    fn receive(&mut self, _t: Instant) -> Option<(Self::RxToken<'_>, Self::TxToken<'_>)> {
        let len = N::rx_frame_raw(&mut self.rx)?;
        // Run the RX observer (ARP-snoop on x86; no-op on aarch64) before minting the tokens, exactly
        // where the x86 `receive()` snooped.
        self.obs.observe(&self.rx[..len]);
        self.rlen = len;
        let SmoltcpPhy { rx, rlen, tx, obs: _, _nic } = self;
        Some((
            PhyRxToken { buf: &rx[..*rlen] },
            PhyTxToken { buf: tx, _nic: PhantomData },
        ))
    }

    fn transmit(&mut self, _t: Instant) -> Option<Self::TxToken<'_>> {
        if !N::tx_ready() {
            return None; // NETCLOCK: the NIC's TX ring is full — smoltcp retries on a later poll
        }
        Some(PhyTxToken { buf: &mut self.tx, _nic: PhantomData })
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut caps = DeviceCapabilities::default();
        caps.medium = Medium::Ethernet;
        caps.max_transmission_unit = 1500;
        caps
    }
}

// ══════════════════════════════════════════════════════════════════════════════════════════════════
// NET-DHCP — a shared, arch-neutral DHCPv4 bring-up helper on the smoltcp seam.
// ══════════════════════════════════════════════════════════════════════════════════════════════════
//
// Both aarch64 NIC seams (virtio-net under QEMU, RTL8168 on Orin metal) previously bound their smoltcp
// `Interface` to a hard-coded STATIC address. That is wrong for a real link whose subnet is a metal
// input (flagged at the ORIN-NET-4 landing). This helper runs smoltcp's `dhcpv4` socket over an already-
// built `Interface` until a lease is acquired or a bounded timeout elapses, then configures the interface
// in place — DHCP-leased on success, the caller's static values on timeout (fallback PRESERVED, so a
// link with no DHCP server still comes up). It is arch-neutral: the caller supplies a monotonic
// millisecond clock (which drives BOTH smoltcp's notion of time and the timeout) and the static
// fallback. x86 `smolnet` could reuse this too (a future fold — it is not wired here).

use smoltcp::iface::{Interface, SocketSet, SocketStorage};
use smoltcp::socket::dhcpv4;
use smoltcp::wire::{IpAddress, IpCidr, Ipv4Address};

/// The IPv4 configuration a [`dhcp_or_static`] bring-up settled on — either DHCP-leased or the static
/// fallback. The caller reads it to drive its own witness (e.g. ping the gateway) against whichever
/// config the interface actually took.
#[derive(Clone, Copy)]
pub struct NetConfig {
    /// `true` if these values came from a DHCP lease; `false` if the static fallback was applied.
    pub leased: bool,
    /// The configured interface address.
    pub ip: [u8; 4],
    /// The configured prefix length (e.g. 24).
    pub prefix_len: u8,
    /// The default gateway / router.
    pub gw: [u8; 4],
    /// The first DHCP-provided DNS server, if the lease carried one. `None` on the static-fallback
    /// path (no DHCP), or when a lease offered no DNS option. Callers that need a resolver use this
    /// when present and fall back to querying the gateway (`gw`) when it is `None`. Populated from
    /// smoltcp's `dhcpv4::Config::dns_servers` (first entry) where the lease is processed.
    pub dns: Option<[u8; 4]>,
}

// ── PI-UI-2: the settled-address snapshot ─────────────────────────────────────────────────────────
//
// A read-only, lock-free snapshot of the interface IPv4 the bring-up settled on, so a consumer that has
// no business reaching into a driver's private `NetService`/socket state — the GUI status strip — can
// display the address. `dhcp_or_static` (the single chokepoint EVERY arch's bring-up funnels through)
// records the settled config here; `settled_ipv4()` reads it. Plain atomics: written once per bring-up
// from the net core, read from the render core, so the strip never takes a net lock in the render path.

/// True once a bring-up has settled and recorded an address (before that the strip shows "no lease").
static NET_IP_PRESENT: AtomicBool = AtomicBool::new(false);
/// The settled IPv4, octets packed big-endian (`a<<24 | b<<16 | c<<8 | d`).
static NET_IP: AtomicU32 = AtomicU32::new(0);
/// Whether the settled address came from a DHCP lease (`true`) or the static fallback (`false`).
static NET_LEASED: AtomicBool = AtomicBool::new(false);

/// Record the settled interface config for the read-only snapshot. Called from `dhcp_or_static` on
/// each bring-up (both the lease and the static-fallback paths).
fn record_settled(cfg: &NetConfig) {
    NET_IP.store(u32::from_be_bytes(cfg.ip), Ordering::Relaxed);
    NET_LEASED.store(cfg.leased, Ordering::Relaxed); record_settled_net6(cfg); // NET6 — the prefix/gateway/DNS half of the SAME snapshot, so the shared socket stack can ADOPT this bring-up's config instead of running a second DHCP client over one wire. ⚠ LINE-NEUTRAL append (body at the file tail, `#[inline(always)]`-empty knob-off, so this statement emits nothing and no line in this file moves).
    NET_IP_PRESENT.store(true, Ordering::Release); // publishes every field above
}

/// PI-UI-2: the settled interface IPv4 and whether it was DHCP-leased (`true`) or the static fallback
/// (`false`), or `None` before any bring-up has completed. A lock-free snapshot for read-only
/// consumers such as the GUI status strip.
pub fn settled_ipv4() -> Option<([u8; 4], bool)> {
    if !NET_IP_PRESENT.load(Ordering::Acquire) {
        return None;
    }
    Some((
        NET_IP.load(Ordering::Relaxed).to_be_bytes(),
        NET_LEASED.load(Ordering::Relaxed),
    ))
}

/// Apply an IPv4 address + default route to `iface` in place (replacing any prior config). Shared by
/// both the DHCP-lease and the static-fallback paths so they configure the interface identically.
fn apply_ipv4(iface: &mut Interface, ip: [u8; 4], prefix_len: u8, gw: [u8; 4]) {
    iface.update_ip_addrs(|addrs| {
        addrs.clear();
        let _ = addrs.push(IpCidr::new(IpAddress::v4(ip[0], ip[1], ip[2], ip[3]), prefix_len));
    });
    iface.routes_mut().remove_default_ipv4_route();
    let _ = iface
        .routes_mut()
        .add_default_ipv4_route(Ipv4Address::new(gw[0], gw[1], gw[2], gw[3]));
}

/// Run a DHCPv4 client over `iface`/`dev` until a lease is acquired or `timeout_ms` elapses, then
/// configure the interface in place and return the settled [`NetConfig`].
///
/// * On lease: applies the leased address + default route, emits
///   `<prefix> NET: DHCP lease ip=<ip>/<prefix> gw=<gw> (server <srv>) => PASS`, returns `leased=true`.
/// * On timeout: emits an honest `no lease within <n>ms — falling back to static <ip>` line, applies
///   the static config (the pre-DHCP behaviour — a DHCP-less link still comes up), returns `leased=false`.
///
/// `now_ms` is a monotonic millisecond clock supplied by the caller (each arch has its own time source);
/// it drives BOTH the smoltcp `Instant` fed to `poll` and the wall-clock timeout, so the bound is real
/// time, not iteration count. The DHCP socket's storage is entirely stack-local (no heap growth): a
/// single-slot `SocketSet` scoped to this call, dropped on return before the caller builds its own.
pub fn dhcp_or_static<D: Device>(
    prefix: &str,
    iface: &mut Interface,
    dev: &mut D,
    now_ms: &dyn Fn() -> i64,
    timeout_ms: i64,
    static_ip: [u8; 4],
    static_prefix: u8,
    static_gw: [u8; 4],
) -> NetConfig {
    // ARMNET (B346): a NIC with no RX-ready probe (genet) polls on a 1 ms cadence floor, not every pass.
    dhcp_or_static_gated(prefix, iface, dev, now_ms, timeout_ms, static_ip, static_prefix, static_gw, None)
}

/// ARMNET (B346): [`dhcp_or_static`] polled on the DHCP socket's own `poll_delay` (smoltcp's DISCOVER/REQUEST
/// retransmit timers, now in real seconds) or when `rx_ready` says a frame is waiting — never once per loop
/// pass. `rx_ready = None` caps the gap at 1 ms (a NIC with no probe still hears its OFFER).
pub fn dhcp_or_static_gated<D: Device>(
    prefix: &str,
    iface: &mut Interface,
    dev: &mut D,
    now_ms: &dyn Fn() -> i64,
    timeout_ms: i64,
    static_ip: [u8; 4],
    static_prefix: u8,
    static_gw: [u8; 4],
    rx_ready: Option<&dyn Fn() -> bool>,
) -> NetConfig {
    let mut storage: [SocketStorage; 1] = Default::default();
    let mut sockets = SocketSet::new(&mut storage[..]);
    let handle = sockets.add(dhcpv4::Socket::new());

    serial_println!("{} NET: DHCP discover (timeout {} ms) ::", prefix, timeout_ms);
    let start = now_ms();
    // NET-4k poll-cadence witness: count how many times we drive `iface.poll` across the window. The
    // Orin RTL8168 no-lease audit put the poll/dispatch cadence under suspicion; this busy loop is the
    // exact seam the QEMU `vnet` path leases through, so surfacing the poll count on BOTH outcomes lets
    // boot-14 compare the metal cadence against the known-good virtio lease directly.
    let mut polls: u64 = 0;
    let mut next_poll: i64 = 0;
    loop {
        let t = now_ms();
        let due = t >= next_poll || rx_ready.map(|f| f()).unwrap_or(false);
        if due {
            iface.poll(Instant::from_millis(t), dev, &mut sockets);
            polls += 1;
            let after = now_ms();
            next_poll = after
                + match (rx_ready, iface.poll_delay(Instant::from_millis(after), &sockets)) {
                    (None, _) => 1,
                    (Some(_), Some(d)) => (d.total_millis() as i64).clamp(1, 1_000),
                    (Some(_), None) => 1_000,
                };
        } else {
            core::hint::spin_loop();
        }

        match if due { sockets.get_mut::<dhcpv4::Socket>(handle).poll() } else { None } {
            Some(dhcpv4::Event::Configured(cfg)) => {
                let ip = cfg.address.address().octets();
                let prefix_len = cfg.address.prefix_len();
                // A lease without a router is honoured, but our witnesses need a gateway; fall back to
                // the static gateway if the server offered none (rare, but keeps the route sane).
                let gw = cfg.router.map(|r| r.octets()).unwrap_or(static_gw);
                let srv = cfg.server.address.octets();
                // Surface the first DHCP-provided DNS server (if any) so a resolver can use the real
                // nameserver instead of falling back to the gateway (NET-14/NET-16 fold).
                let dns = cfg.dns_servers.first().map(|a| a.octets());
                apply_ipv4(iface, ip, prefix_len, gw);
                serial_println!(
                    "{} NET: DHCP lease ip={}.{}.{}.{}/{} gw={}.{}.{}.{} (server {}.{}.{}.{}) after {} polls => PASS ::",
                    prefix,
                    ip[0], ip[1], ip[2], ip[3], prefix_len,
                    gw[0], gw[1], gw[2], gw[3],
                    srv[0], srv[1], srv[2], srv[3],
                    polls,
                );
                let cfg = NetConfig { leased: true, ip, prefix_len, gw, dns };
                record_settled(&cfg); // PI-UI-2: publish the settled address for the GUI status strip
                return cfg;
            }
            Some(dhcpv4::Event::Deconfigured) => {}
            None => {}
        }

        if now_ms().saturating_sub(start) >= timeout_ms {
            apply_ipv4(iface, static_ip, static_prefix, static_gw);
            serial_println!(
                "{} NET: no lease within {} ms ({} polls) — falling back to static {}.{}.{}.{}/{} gw {}.{}.{}.{} ::",
                prefix, timeout_ms, polls,
                static_ip[0], static_ip[1], static_ip[2], static_ip[3], static_prefix,
                static_gw[0], static_gw[1], static_gw[2], static_gw[3],
            );
            let cfg = NetConfig {
                leased: false,
                ip: static_ip,
                prefix_len: static_prefix,
                gw: static_gw,
                dns: None,
            };
            record_settled(&cfg); // PI-UI-2: publish the static-fallback address for the GUI status strip
            return cfg;
        }
    }
}

// ══════════════════════════════════════════════════════════════════════════════════════════════════
// NET-4j — the DHCP no-lease reproducer (witness-gated, self-contained, no NIC required).
// ══════════════════════════════════════════════════════════════════════════════════════════════════
//
// Orin metal boot-11 (R23s1) captured a DHCP OFFER that passed every driver-visible check (xid match,
// unicast to our station MAC, valid yiaddr) yet never produced a lease — the drop was ABOVE the driver,
// in the smoltcp dhcpv4 socket. This reproducer replays that exchange deterministically, with NO network
// backend: it drives a real `smoltcp::socket::dhcpv4::Socket` over a fake in-memory `phy::Device` carrying
// the SAME `DeviceCapabilities` shape the metal seam uses (medium Ethernet, MTU 1500, default checksum
// caps), polls once to emit the DISCOVER, then injects a synthesized OFFER echoing that DISCOVER's xid.
//
// It asserts the integration CONTRACT the metal seam relies on:
//   * a well-formed OFFER (valid checksums, chaddr==MAC, option-54 server-identifier present) makes the
//     socket transition Discovering -> Requesting and EMIT a REQUEST — PASS;
//   * an OFFER identical but for the missing option-54 server-identifier is silently DROPPED and NO
//     REQUEST is emitted — proving that gate is exactly what turns a driver-valid OFFER into a no-lease.
//
// Because the fixed `random_seed` the seams use makes the DISCOVER's xid deterministic, the reproducer's
// xid equals the metal boot-11 xid (0x51fb1e94 under seed 0x4e455434) — it replays the real exchange, not
// an analogue. Runs on the aarch64 `vnet` QEMU gate: `UNAOS_WITNESS=1 UNAOS_VNET=1 ./arroyo test-arm`.
#[cfg(feature = "witness")]
pub mod net4j_repro {
    use super::*;
    use smoltcp::iface::{Config, Interface, SocketSet, SocketStorage};
    use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
    use smoltcp::socket::dhcpv4;
    use smoltcp::time::Instant;
    use smoltcp::wire::{
        DhcpMessageType, DhcpPacket, DhcpRepr, EthernetAddress, EthernetFrame, EthernetProtocol,
        EthernetRepr, HardwareAddress, IpProtocol, Ipv4Address, Ipv4Packet, Ipv4Repr, UdpPacket,
        UdpRepr,
    };

    const OUR_MAC: [u8; 6] = [0x4c, 0xbb, 0x47, 0x25, 0x49, 0xc8];
    const SRV_MAC: [u8; 6] = [0x8a, 0x66, 0x5a, 0x72, 0x49, 0x64];
    const SRV_IP: Ipv4Address = Ipv4Address::new(192, 168, 2, 1);
    const YIADDR: Ipv4Address = Ipv4Address::new(192, 168, 2, 2);
    const CAP: usize = 600;

    /// A fake `phy::Device`: injects one queued inbound frame, captures the LAST outbound frame + its
    /// DHCP message type. No heap; all scratch is struct-local (mirrors `SmoltcpPhy`).
    struct FakeDev {
        inbound: Option<([u8; CAP], usize)>,
        rx: [u8; CAP],
        tx: [u8; CAP],
        /// Last captured outbound frame + length, written through a raw pointer from the TxToken (the
        /// token borrows `tx` disjointly, so the capture cannot alias it). Single-threaded witness path.
        cap_buf: [u8; CAP],
        cap_len: usize,
        cap_mtype: u8,
    }
    impl FakeDev {
        fn new() -> Self {
            FakeDev {
                inbound: None,
                rx: [0; CAP],
                tx: [0; CAP],
                cap_buf: [0; CAP],
                cap_len: 0,
                cap_mtype: 0,
            }
        }
    }
    struct RxTok<'a> {
        buf: &'a [u8],
    }
    struct TxTok<'a> {
        buf: &'a mut [u8],
        cap_buf: *mut [u8; CAP],
        cap_len: *mut usize,
        cap_mtype: *mut u8,
    }
    impl RxToken for RxTok<'_> {
        fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
            f(self.buf)
        }
    }
    impl TxToken for TxTok<'_> {
        fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
            let n = len.min(self.buf.len());
            let r = f(&mut self.buf[..n]);
            // SAFETY: the capture fields are distinct from `tx` (which `buf` borrows); single-threaded.
            // Form the reference by an EXPLICIT deref (never an implicit autoref through the raw pointer).
            unsafe {
                let cap: &mut [u8; CAP] = &mut *self.cap_buf;
                cap[..n].copy_from_slice(&self.buf[..n]);
                *self.cap_len = n;
                *self.cap_mtype = dhcp_mtype_of(&self.buf[..n]);
            }
            r
        }
    }
    impl Device for FakeDev {
        type RxToken<'a>
            = RxTok<'a>
        where
            Self: 'a;
        type TxToken<'a>
            = TxTok<'a>
        where
            Self: 'a;
        fn receive(&mut self, _t: Instant) -> Option<(RxTok<'_>, TxTok<'_>)> {
            let (frame, flen) = self.inbound.take()?;
            let n = flen.min(self.rx.len());
            self.rx[..n].copy_from_slice(&frame[..n]);
            let cap_buf: *mut [u8; CAP] = &mut self.cap_buf;
            let cap_len: *mut usize = &mut self.cap_len;
            let cap_mtype: *mut u8 = &mut self.cap_mtype;
            Some((
                RxTok { buf: &self.rx[..n] },
                TxTok { buf: &mut self.tx[..], cap_buf, cap_len, cap_mtype },
            ))
        }
        fn transmit(&mut self, _t: Instant) -> Option<TxTok<'_>> {
            let cap_buf: *mut [u8; CAP] = &mut self.cap_buf;
            let cap_len: *mut usize = &mut self.cap_len;
            let cap_mtype: *mut u8 = &mut self.cap_mtype;
            Some(TxTok { buf: &mut self.tx[..], cap_buf, cap_len, cap_mtype })
        }
        fn capabilities(&self) -> DeviceCapabilities {
            // The EXACT shape the metal seams advertise (default checksum caps => verify on RX).
            let mut caps = DeviceCapabilities::default();
            caps.medium = Medium::Ethernet;
            caps.max_transmission_unit = 1500;
            caps
        }
    }

    /// Parse a raw L2 frame's DHCP message type (option 53), or `0` if not a DHCP frame.
    fn dhcp_mtype_of(frame: &[u8]) -> u8 {
        let start = 42usize; // eth(14)+ip(20)+udp(8)
        if frame.len() < start + 240 {
            return 0;
        }
        let bootp = &frame[start..];
        if !(bootp[236] == 0x63 && bootp[237] == 0x82 && bootp[238] == 0x53 && bootp[239] == 0x63) {
            return 0;
        }
        let opts = &bootp[240..];
        let mut i = 0usize;
        while i < opts.len() {
            let tag = opts[i];
            if tag == 0xff {
                break;
            }
            if tag == 0x00 {
                i += 1;
                continue;
            }
            if i + 1 >= opts.len() {
                break;
            }
            let l = opts[i + 1] as usize;
            if i + 2 + l > opts.len() {
                break;
            }
            if tag == 53 && l >= 1 {
                return opts[i + 2];
            }
            i += 2 + l;
        }
        0
    }

    /// BOOTP xid of an emitted DISCOVER frame (bytes 4..8 of the BOOTP header).
    fn bootp_xid(frame: &[u8]) -> Option<u32> {
        let b = 42usize;
        if frame.len() < b + 8 {
            return None;
        }
        Some(u32::from_be_bytes([frame[b + 4], frame[b + 5], frame[b + 6], frame[b + 7]]))
    }

    /// Build the synthesized OFFER (echoing `xid`) into `out`; returns its length. `with_server_id`
    /// toggles the option-54 gate. Uses smoltcp's own wire emit so the checksums are always valid.
    fn build_offer(out: &mut [u8; CAP], xid: u32, with_server_id: bool) -> usize {
        let dhcp = DhcpRepr {
            message_type: DhcpMessageType::Offer,
            transaction_id: xid,
            secs: 0,
            client_hardware_address: EthernetAddress(OUR_MAC),
            client_ip: Ipv4Address::UNSPECIFIED,
            your_ip: YIADDR,
            server_ip: SRV_IP,
            router: Some(SRV_IP),
            subnet_mask: Some(Ipv4Address::new(255, 255, 255, 0)),
            relay_agent_ip: Ipv4Address::UNSPECIFIED,
            broadcast: false,
            requested_ip: None,
            client_identifier: None,
            server_identifier: if with_server_id { Some(SRV_IP) } else { None },
            parameter_request_list: None,
            dns_servers: None,
            max_size: None,
            lease_duration: Some(86400),
            renew_duration: None,
            rebind_duration: None,
            additional_options: &[],
        };
        let dhcp_len = dhcp.buffer_len();
        let mut dhcp_buf = [0u8; 400];
        dhcp.emit(&mut DhcpPacket::new_unchecked(&mut dhcp_buf[..dhcp_len])).unwrap();

        let udp_repr = UdpRepr { src_port: 67, dst_port: 68 };
        let ip_repr = Ipv4Repr {
            src_addr: SRV_IP,
            dst_addr: YIADDR,
            next_header: IpProtocol::Udp,
            payload_len: udp_repr.header_len() + dhcp_len,
            hop_limit: 64,
        };
        let caps = DeviceCapabilities::default().checksum;
        let eth = EthernetRepr {
            src_addr: EthernetAddress(SRV_MAC),
            dst_addr: EthernetAddress(OUR_MAC),
            ethertype: EthernetProtocol::Ipv4,
        };
        let eth_hdr = eth.buffer_len();
        let ip_total = ip_repr.buffer_len() + ip_repr.payload_len;
        let total = eth_hdr + ip_total;
        for b in out[..total].iter_mut() {
            *b = 0;
        }
        eth.emit(&mut EthernetFrame::new_unchecked(&mut out[..eth_hdr]));
        {
            let mut ipp = Ipv4Packet::new_unchecked(&mut out[eth_hdr..eth_hdr + ip_total]);
            ip_repr.emit(&mut ipp, &caps);
            let ip_hdr = ip_repr.buffer_len();
            let udp_area = &mut ipp.payload_mut()[..udp_repr.header_len() + dhcp_len];
            let mut up = UdpPacket::new_unchecked(udp_area);
            udp_repr.emit(
                &mut up,
                &SRV_IP.into(),
                &YIADDR.into(),
                dhcp_len,
                |b| b.copy_from_slice(&dhcp_buf[..dhcp_len]),
                &caps,
            );
            let _ = ip_hdr;
        }
        total
    }

    /// Drive one OFFER variant through a fresh smoltcp dhcpv4 socket over the fake device. Returns
    /// `(discover_xid, request_emitted)`.
    fn run_variant(with_server_id: bool) -> (u32, bool) {
        let mut dev = FakeDev::new();
        let mut config = Config::new(HardwareAddress::Ethernet(EthernetAddress(OUR_MAC)));
        config.random_seed = 0x4e45_5434; // "NET4" — the seam's seed => the metal xid.
        let mut iface = Interface::new(config, &mut dev, Instant::from_millis(0));

        let mut storage: [SocketStorage; 1] = Default::default();
        let mut sockets = SocketSet::new(&mut storage[..]);
        let _handle = sockets.add(dhcpv4::Socket::new());

        let mut t = 0i64;
        iface.poll(Instant::from_millis(t), &mut dev, &mut sockets);
        let xid = bootp_xid(&dev.cap_buf[..dev.cap_len]).unwrap_or(0);

        let mut offer = [0u8; CAP];
        let olen = build_offer(&mut offer, xid, with_server_id);
        dev.inbound = Some((offer, olen));
        dev.cap_mtype = 0;

        let mut request = false;
        for _ in 0..8 {
            t += 100;
            iface.poll(Instant::from_millis(t), &mut dev, &mut sockets);
            if dev.cap_mtype == 3 {
                request = true; // a REQUEST was emitted
            }
        }
        (xid, request)
    }

    /// Run the NET-4j reproducer and emit the witness lines. Returns `true` iff both assertions hold
    /// (well-formed OFFER -> REQUEST, server-id-less OFFER -> no REQUEST).
    pub fn run(prefix: &str) -> bool {
        let (xid, req_ok) = run_variant(true);
        let (_, req_missing) = run_variant(false);
        let pass = req_ok && !req_missing;
        serial_println!(
            "{} NET-4j reproducer: DISCOVER xid={:#010x} | well-formed OFFER => REQUEST={} | OFFER w/o server-id => REQUEST={} | {} ::",
            prefix, xid, req_ok, req_missing,
            if pass { "PASS" } else { "FAIL" }
        );
        pass
    }
}

/// Format a MAC as `xx:xx:xx:xx:xx:xx` for the boot log (no heap — a fixed stack buffer). Shared by the
/// net drivers' bring-up witnesses.
pub fn fmt_mac(mac: &[u8; 6]) -> [u8; 17] {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = [b':'; 17];
    for i in 0..6 {
        out[i * 3] = HEX[(mac[i] >> 4) as usize];
        out[i * 3 + 1] = HEX[(mac[i] & 0xf) as usize];
    }
    out
}

// ══════════════════════════════════════════════════════════════════════════════════════════════════
// NET6 (ROADMAP §1b SOCK-7) — the SHARED socket surface on the aarch64 smoltcp seam.
// ══════════════════════════════════════════════════════════════════════════════════════════════════
//
// ## What this is, and why it lives HERE
//
// ORIN-NET-4 and AARCH64-VNET each bring a NIC up, bind a THROWAWAY `Interface` over its rings, lease
// an address, ping once, and drop the interface on the floor. That proves the seam and leaves the
// network unusable: the shell's `ping`/`arp` fall through to the x86 `e1000` path and print
// "No network device ready", and EL0 has no socket at all. NET6 is the surface above the seam —
// ONE persistent `Interface` + `SocketSet`, the shell verbs, and the EL0 socket family — written ONCE
// and shared by every aarch64 NIC (ONE OS, Peter 2026-08-13). The arch-specific half is the DEVICE
// ADAPTER and nothing else: a driver registers a [`NicOps`] and is done.
//
// It lives at the tail of `net_phy.rs` — the file that already exists to host exactly this, the
// arch-neutral part of the smoltcp seam — for two reasons. (1) `smolnet.rs` is the x86 DEFAULT stack:
// widening it would put new lines in a file that compiles into the shipped x86 image, and
// `panic::Location` embeds the source line, so `./arroyo knoboff` would (correctly) report the x86
// knob-off image MOVED. (2) A new file is a new module in `lib.rs`, which is the same problem one
// level up. A TAIL append inside an existing module gate adds no line above any existing code, and
// every item here is `all(feature = "net6", target_arch = "aarch64")` — so on x86, and on every
// aarch64 image built without the knob, this block compiles to nothing at all.
//
// ## WHICH STACK OWNS THE LEASE (the SOCK-7 question, answered on the wire)
//
// There is exactly ONE DHCP client on the aarch64 seam: smoltcp 0.13's `dhcpv4::Socket`, driven by
// `dhcp_or_static` above, which every aarch64 bring-up funnels through. The hand-rolled `crates/net`
// DHCP engine (`net::dhcp::DhcpClient`) has NO aarch64 caller — its only call sites are in
// `drivers/e1000.rs`, whose `NET_DEVICE` registry is populated by the x86 PCI bring-up alone, so on
// aarch64 it is compiled, never constructed against a NIC, and leases nothing. That is why
// [`LEASE_OWNER`] is a constant rather than a runtime choice, and why every NET6 witness prints it:
// a reader of a boot log should not have to infer which of two stacks produced an address.
//
// NET6 does NOT run a second DHCP client. `ensure()` ADOPTS the config `dhcp_or_static` settled on
// (`settled_config()`), so the address the sockets use is the address the bring-up witness printed.
//
// ## Storage and blocking discipline (inherited from SOCK-2/3, deliberately)
//
// Everything is static / BSS: the socket-set storage, every socket's packet buffers, and the device
// RX/TX scratch (inside the `Stack` field, not on a caller's stack). No heap. Every operation is
// NON-BLOCKING and ITERATION-BOUNDED: a syscall handler runs IF-masked and cannot sleep, so a recv
// drives a bounded poll pump and returns `-EAGAIN` if nothing landed. The `STACK` lock is released
// between pump chunks so a second CPU's socket syscall is never starved, and it is NEVER held across
// a driver's own device-registry lock for longer than one ring op (the `raw_rx`/`raw_tx` discipline).

/// NET6: which stack owns the lease, as a token for the wire. See the module header. UNGATED (it is a
/// string constant; an arch that never references it emits no bytes for it) so every aarch64 bring-up
/// witness can print the owner whether or not the socket surface itself is built.
pub const LEASE_OWNER: &str = "smoltcp-dhcpv4";

/// NET6: the whole settled config of the last bring-up, or `None` before any completed. The shared
/// socket stack adopts this rather than running a DHCP client of its own (module header).
#[cfg(all(feature = "net6", target_arch = "aarch64"))]
pub fn settled_config() -> Option<NetConfig> {
    if !NET_IP_PRESENT.load(Ordering::Acquire) {
        return None;
    }
    let dns = NET_DNS_SRV.load(Ordering::Relaxed);
    Some(NetConfig {
        leased: NET_LEASED.load(Ordering::Relaxed),
        ip: NET_IP.load(Ordering::Relaxed).to_be_bytes(),
        prefix_len: NET_PREFIX.load(Ordering::Relaxed) as u8,
        gw: NET_GW.load(Ordering::Relaxed).to_be_bytes(),
        dns: if dns == 0 { None } else { Some(dns.to_be_bytes()) },
    })
}

/// NET6: the rest of the settled config, beside `NET_IP`/`NET_LEASED` above. Written by the SAME
/// `record_settled` call (folded onto its existing statements, so no line moves), read by
/// `settled_config`. Prefix length, default gateway and leased DNS server (0 = none), octets
/// packed big-endian like `NET_IP`.
#[cfg(all(feature = "net6", target_arch = "aarch64"))]
static NET_PREFIX: AtomicU32 = AtomicU32::new(0);
#[cfg(all(feature = "net6", target_arch = "aarch64"))]
static NET_GW: AtomicU32 = AtomicU32::new(0);
#[cfg(all(feature = "net6", target_arch = "aarch64"))]
static NET_DNS_SRV: AtomicU32 = AtomicU32::new(0);

/// NET6: record the three extra fields. Called from `record_settled` (a LINE-NEUTRAL fold onto its
/// existing body), `#[inline(always)]` and empty knob-off so the folded call emits nothing.
#[cfg(all(feature = "net6", target_arch = "aarch64"))]
#[inline(always)]
pub(crate) fn record_settled_net6(cfg: &NetConfig) {
    NET_PREFIX.store(cfg.prefix_len as u32, Ordering::Relaxed);
    NET_GW.store(u32::from_be_bytes(cfg.gw), Ordering::Relaxed);
    NET_DNS_SRV.store(cfg.dns.map(u32::from_be_bytes).unwrap_or(0), Ordering::Relaxed);
}
/// Knob-off twin: the folded call compiles to zero instructions.
#[cfg(not(all(feature = "net6", target_arch = "aarch64")))]
#[inline(always)]
pub(crate) fn record_settled_net6(_cfg: &NetConfig) {}

#[cfg(all(feature = "net6", target_arch = "aarch64"))]
pub mod net6 {
    //! The shared NET6 socket surface. See the block comment above this module.

    use super::{fmt_mac, RawNic, SmoltcpPhy, LEASE_OWNER};
    // `serial_println!` reaches this nested module through the crate-root textual scope the
    // `#[macro_export]` in `arch/*/serial.rs` installs — no `use` (an absolute path to a
    // macro-expanded `macro_export` macro is not nameable from inside the same crate).
    use core::sync::atomic::{AtomicI64, AtomicPtr, AtomicU32, Ordering};
    use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet, SocketStorage};
    use smoltcp::phy::Device;
    use smoltcp::socket::{icmp, tcp, udp};
    use smoltcp::time::Instant;
    use smoltcp::wire::{
        EthernetAddress, HardwareAddress, Icmpv4Packet, Icmpv4Repr, IpAddress, IpCidr, IpEndpoint,
        IpListenEndpoint, Ipv4Address,
    };

    /// The serial prefix every NET6 witness carries. SUBSYSTEM-named, never board-named (R16): the
    /// same tag is emitted by the QEMU `virt` fixture and by an Orin metal boot.
    pub const P6: &str = ":: NET6:";

    // ── The device adapter seam ───────────────────────────────────────────────────────────────────

    /// The seam an aarch64 NIC driver registers so the shared stack can move L2 frames through its
    /// rings. Function POINTERS, not methods: each driver reaches its one registered NIC through its
    /// own module-static registry behind a short-held lock — the `raw_rx`/`raw_tx` discipline, never
    /// held across a smoltcp poll.
    pub struct NicOps {
        /// Pop one raw RX Ethernet frame into `out` (recycling the descriptor), `None` if empty.
        pub rx: fn(&mut [u8]) -> Option<usize>,
        /// Transmit one raw L2 frame (smoltcp builds the full Ethernet frame).
        pub tx: fn(&[u8]),
        /// The station MAC, or `None` if the driver never registered a NIC.
        pub mac: fn() -> Option<[u8; 6]>,
        /// PHY link state, for the witness lines.
        pub link_up: fn() -> bool,
        /// ARMNET (B346): a received frame is waiting (virtio: used-ring index moved; rtl8168: the descriptor at
        /// `rx_cur` has OWN clear). A pure read with no side effects: the poll gate's RX half.
        pub rx_ready: fn() -> bool,
        /// Room for one more frame now ([`RawNic::tx_ready`]): `false` = smoltcp keeps the packet for a later poll.
        pub tx_ready: fn() -> bool,
        /// A SUBSYSTEM name for the wire (`"virtio-net"`, `"rtl8168"`) — never a board name (R16).
        pub name: &'static str,
    }

    /// The registered adapter (null = none). Lock-free: published Release at bring-up, read Acquire
    /// on the datapath, so a reader that sees the pointer sees the ops behind it.
    static NIC_OPS: AtomicPtr<NicOps> = AtomicPtr::new(core::ptr::null_mut());

    /// Register the live NIC adapter — called ONCE from a driver's bring-up, after its rings are up
    /// and its own registry is populated, and before [`init`].
    pub fn register_nic(ops: &'static NicOps) {
        NIC_OPS.store(ops as *const NicOps as *mut NicOps, Ordering::Release);
    }

    /// The registered adapter, or `None` before any driver registered.
    #[inline]
    fn nic() -> Option<&'static NicOps> {
        let p = NIC_OPS.load(Ordering::Acquire);
        if p.is_null() {
            None
        } else {
            // SAFETY: `register_nic` only ever stores a `&'static NicOps`; nothing clears it.
            Some(unsafe { &*(p as *const NicOps) })
        }
    }

    /// The SUBSYSTEM name of the NIC the stack is bound over, for the wire.
    pub fn nic_name() -> &'static str {
        match nic() {
            Some(n) => n.name,
            None => "none",
        }
    }

    /// The shared [`RawNic`] the NET6 phy binds: every hop routed to whichever adapter registered.
    pub struct Net6Nic;
    impl RawNic for Net6Nic {
        fn rx_frame_raw(out: &mut [u8]) -> Option<usize> {
            match nic() {
                Some(n) => (n.rx)(out),
                None => None,
            }
        }
        fn transmit(frame: &[u8]) {
            if let Some(n) = nic() {
                (n.tx)(frame)
            }
        }
        fn tx_ready() -> bool {
            nic().is_none_or(|n| (n.tx_ready)())
        }
        fn mac() -> Option<[u8; 6]> {
            (nic()?.mac)()
        }
    }

    /// Monotonic milliseconds from the architectural counter. Readable at EL1 and EL2 (both NIC
    /// bring-ups already depend on CNTPCT being live), so it is the one clock every NET6 witness uses
    /// — and it is REAL time, which is why an RTT printed here is a duration and not an iteration
    /// count. `0` if CNTFRQ reads zero (no trustworthy counter), which renders as `rtt_ms=0`.
    /// ARMNET (B346): `clock::stack_ms`, the one stack clock (CNTPCT here), also the smoltcp clock below.
    #[inline]
    pub fn now_ms() -> i64 {
        crate::clock::stack_ms()
    }

    // ── Static storage for the persistent stack (BSS; no heap anywhere in this module) ────────────

    /// Concurrent sockets the persistent set holds. A slot backs EITHER a UDP or a TCP socket — the
    /// id space is shared so one handle value word names one registry row and one generation.
    pub const NSOCK: usize = 32;
    /// SOCKLIMIT (SR10741): sockets one program may hold, and all programs together (`smolnet::ROW_MAX`, `RING3_MAX`).
    pub const ROW_MAX: usize = 6;
    const RING3_MAX: usize = NSOCK - 8;
    /// SR10746: programs' lookups under way at once (`smolnet::LOOKUP_MAX`); the last four slots are the kernel's own.
    const LOOKUP_MAX: usize = 4;
    const _: () = assert!(NSOCK <= 32); // `LOOKUPS` has one bit for each slot
    /// SOCKCLOSE (SR10740): places for closed TCP connections still saying goodbye, beside a full table (`smolnet::NCLOSE`): a
    /// buffer set and a place in the socket set each, never a `reg` slot. [`make_room`] is the rule.
    const NCLOSE: usize = 8;
    /// TCP buffer sets, and the most sockets live and closing together.
    const NTCP: usize = NSOCK + NCLOSE;
    const UDP_PKTS: usize = 8;
    const UDP_BUF: usize = 1024;
    /// The largest datagram `sendto`/`recvfrom` will move (the syscall clamps to this).
    pub const UDP_MAX_PAYLOAD: usize = UDP_BUF;
    const TCP_BUF: usize = 2048;
    /// The largest chunk `send`/`recv` will move in one call.
    pub const TCP_MAX_CHUNK: usize = TCP_BUF;

    static mut SOCK_STORAGE: [SocketStorage<'static>; NTCP] = [SocketStorage::EMPTY; NTCP];
    static mut UDP_RX_META: [[udp::PacketMetadata; UDP_PKTS]; NSOCK] =
        [[udp::PacketMetadata::EMPTY; UDP_PKTS]; NSOCK];
    static mut UDP_RX_DATA: [[u8; UDP_BUF]; NSOCK] = [[0u8; UDP_BUF]; NSOCK];
    static mut UDP_TX_META: [[udp::PacketMetadata; UDP_PKTS]; NSOCK] =
        [[udp::PacketMetadata::EMPTY; UDP_PKTS]; NSOCK];
    static mut UDP_TX_DATA: [[u8; UDP_BUF]; NSOCK] = [[0u8; UDP_BUF]; NSOCK];
    static mut TCP_RX_DATA: [[u8; TCP_BUF]; NTCP] = [[0u8; TCP_BUF]; NTCP];
    static mut TCP_TX_DATA: [[u8; TCP_BUF]; NTCP] = [[0u8; TCP_BUF]; NTCP];

    /// Per-slot generation counter — bumped on every close, so a stale handle carrying the old
    /// `(gen, sid)` can never rebind to a first-fit-reused slot (the SOCK-3 fence, U11x discipline).
    static SOCK_GEN: [AtomicU32; NSOCK] = [const { AtomicU32::new(0) }; NSOCK];
    /// ARMNET (B346): when smoltcp next asked to be polled (`now_ms` scale; 0 = now). Written by
    /// [`poll_now`] from `Interface::poll_delay`; [`kick`] brings it forward. This replaces `POLL_CLOCK`,
    /// the per-poll +1 ms counter that ran smoltcp's ARP/TCP timers as fast as the CPU polled.
    static NEXT_POLL_MS: AtomicI64 = AtomicI64::new(0);
    /// Polls of the persistent interface this boot (`tests netclock`, the census rollup).
    static POLLS: AtomicU32 = AtomicU32::new(0);
    /// Nothing scheduled (`poll_delay` = None): look again once a second. Never closer than 1 ms.
    const IDLE_POLL_MS: i64 = 1_000;
    const MIN_POLL_MS: i64 = 1;
    /// Next ephemeral source port for an active open.
    static EPHEMERAL: AtomicU32 = AtomicU32::new(49152);

    fn next_ephemeral() -> u16 {
        let v = EPHEMERAL.fetch_add(1, Ordering::Relaxed);
        49152u16.wrapping_add((v % 16_000) as u16)
    }

    /// Which transport a registry slot backs. A UDP handle handed to a stream syscall (or the
    /// reverse) is rejected on this tag BEFORE any typed `get_mut::<T>` — smoltcp's typed accessor
    /// PANICS on a mismatch, so the tag is a fail-closed guard, not a convenience.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Udp,
        Tcp,
    }

    /// The persistent stack singleton. Its fields — including the ~3 KiB device RX/TX scratch — live
    /// in BSS through the static below, so nothing large lands on a syscall stack.
    struct Stack {
        iface: Interface,
        sockets: SocketSet<'static>,
        /// Carries the `Learn` observer (SO47): every ARP frame the singleton polls — DHCP bring-up,
        /// EL0 socket traffic, any `pump` — fills the NET6 neighbour table, so `arp` has a warm table
        /// to read whether or not a verb ran first.
        dev: SmoltcpPhy<Net6Nic, Learn>,
        /// socket-id → (smoltcp handle, owning address-space id, transport). `None` = free.
        reg: [Option<(SocketHandle, u64, Kind)>; NSOCK],
        /// ARMRESOLVE (B560): the TCP buffer set a live TCP row's socket borrows (a UDP row uses the UDP set of its own
        /// slot). SOCKCLOSE (SR10740): taken from `buf_used`, no longer a permutation of the slots, because a closing
        /// connection keeps its set after its slot is free.
        buf_of: [usize; NSOCK],
        buf_used: [bool; NTCP],
        closing: [Option<Closing>; NTCP],
        /// SR10746: the slot carries a program's name lookup, which is no socket of its six.
        lookup: [bool; NSOCK],
        /// ARMRESOLVE (B560): the port a TCP row is LISTENING on (0 = not a listener), so `accept` can
        /// re-arm the listener in place after peeling an established connection off it.
        listen_port: [u16; NSOCK],
    }

    /// SOCKCLOSE (SR10740): one closed TCP connection (`smolnet::Closing`): its socket, its buffer set, and when (`now_ms`)
    /// the wait for the peer ends.
    #[derive(Clone, Copy)]
    struct Closing {
        handle: SocketHandle,
        buf: usize,
        until: i64,
        reset: bool,
    }
    /// How long a peer has to answer a FIN (smoltcp's TIME-WAIT is as long), and how long a reset then has to leave.
    const CLOSE_MS: i64 = 10_000;
    const RESET_MS: i64 = 1_000;

    static STACK: StackLock = StackLock(crate::sync::Mutex::new(None));

    /// NETDEVLOCK (LEDGER SR10339): `STACK`'s lock, the rule of x86's (`smolnet::StackLock`). A hold is one poll: too long to
    /// mask, and its holders are preemptible tasks as well as ring-3 calls (interrupts masked). So `lock` tries, and [`rest`]s
    /// between two tries; it never spins for a holder this core has switched out. Never rest while holding it, and never `lock`
    /// where resting is not allowed: a program's teardown marks its address space in [`OWNERS_GONE`] instead.
    struct StackLock(crate::sync::Mutex<Option<Stack>>);

    impl StackLock {
        fn lock(&self) -> crate::sync::MutexGuard<'_, Option<Stack>> {
            loop {
                if let Some(g) = self.try_lock() {
                    return g;
                }
                rest();
            }
        }

        /// Every way in frees the sockets of the address spaces that ended first.
        fn try_lock(&self) -> Option<crate::sync::MutexGuard<'_, Option<Stack>>> {
            let mut g = self.0.try_lock()?;
            for (i, w) in OWNERS_GONE.iter().enumerate() {
                if w.load(Ordering::Acquire) == 0 {
                    continue;
                }
                let mut bits = w.swap(0, Ordering::AcqRel);
                while bits != 0 {
                    let owner = (i * 32) as u64 + bits.trailing_zeros() as u64;
                    if let Some(stack) = g.as_mut() {
                        for sid in 0..NSOCK {
                            if matches!(stack.reg[sid], Some((_, o, _)) if o == owner) {
                                free_slot(stack, sid);
                            }
                        }
                    }
                    bits &= bits - 1;
                }
            }
            Some(g)
        }
    }

    /// Address spaces that ended and whose sockets are not freed yet, one bit per ASID.
    static OWNERS_GONE: [AtomicU32; crate::procslot::ROW_ID_MAX / 32 + 1] = [const { AtomicU32::new(0) }; crate::procslot::ROW_ID_MAX / 32 + 1];

    /// One tick off the core, with the caller's interrupt mask given back (`sleep_ticks` leaves it open, and a system call runs
    /// masked). Where nothing would wake a sleeper — no live tick (QEMU raspi4b), no task (bring-up), preemption held off — it is
    /// one spin; without a tick no holder is switched out either. True = it slept.
    fn rest() -> bool {
        if crate::arch::timer::is_live() && crate::arch::sched::current_id().is_some() && !crate::arch::sched::preemptoff::witness().0 {
            let _mask = crate::arch::IrqMask::new();
            crate::arch::sched::sleep_ticks(1);
            true
        } else {
            core::hint::spin_loop();
            false
        }
    }

    /// One caller's claim on a socket: slot, owner, generation (x86's `smolnet::Sock`). The waits rest with `STACK` free, so
    /// every lookup asks all three again. An EL0 call passes what its handle said; the kernel passes the slot it opened.
    #[derive(Clone, Copy)]
    pub struct Sock {
        pub sid: usize,
        owner: Option<u64>,
        generation: u32,
    }

    impl Sock {
        pub fn of(owner: u64, sid: usize, generation: u32) -> Sock {
            Sock { sid, owner: Some(owner), generation }
        }
    }

    impl From<usize> for Sock {
        fn from(sid: usize) -> Sock {
            Sock { sid, owner: None, generation: sock_gen(sid) }
        }
    }

    /// ARMNET (B346): pump budgets in WALL milliseconds (they were poll counts: 400k polls = 400 smoltcp
    /// seconds). recv/connect = the x86 NETHANG cap. A send flushes until its socket's queue is empty,
    /// capped: aarch64 has no idle service to carry a queued packet out later.
    const SEND_MS: i64 = 200;
    const RECV_MS: i64 = 2_000;
    const CONNECT_MS: i64 = 2_000;

    /// Build the persistent stack once (idempotent), ADOPTING the config the bring-up settled on.
    /// `false` if no adapter registered yet. Called under the `STACK` lock.
    fn ensure(guard: &mut Option<Stack>) -> bool {
        if guard.is_some() {
            return true;
        }
        let Some(mac) = Net6Nic::mac() else { return false };
        let mut dev = SmoltcpPhy::<Net6Nic, Learn>::with_observer(Learn);
        let mut config = Config::new(HardwareAddress::Ethernet(EthernetAddress(mac)));
        config.random_seed = 0x4e45_5436; // ASCII "NET6"
        let mut iface = Interface::new(config, &mut dev, Instant::from_millis(0));
        // ADOPT, never re-lease: `dhcp_or_static` already ran smoltcp's dhcpv4 socket over this NIC
        // and printed the address. A second client for the same MAC could land a different one, and
        // then the sockets and the wire witness would disagree about where this machine lives.
        if let Some(cfg) = super::settled_config() {
            iface.update_ip_addrs(|addrs| {
                addrs.clear();
                let _ = addrs.push(IpCidr::new(
                    IpAddress::v4(cfg.ip[0], cfg.ip[1], cfg.ip[2], cfg.ip[3]),
                    cfg.prefix_len,
                ));
            });
            iface.routes_mut().remove_default_ipv4_route();
            let _ = iface.routes_mut().add_default_ipv4_route(Ipv4Address::new(
                cfg.gw[0], cfg.gw[1], cfg.gw[2], cfg.gw[3],
            ));
        }
        // SAFETY: the storage static is borrowed `&'static mut` EXACTLY ONCE, here, under the `STACK`
        // lock with `guard` proven `None` — no aliasing. `SocketSet::new` retains the borrow for the
        // singleton's life; per-socket buffers are borrowed disjointly in `open` (a free `reg` slot
        // ⇒ its buffer set is unborrowed).
        let storage: &'static mut [SocketStorage<'static>] =
            unsafe { &mut *core::ptr::addr_of_mut!(SOCK_STORAGE) };
        *guard = Some(Stack {
            iface,
            sockets: SocketSet::new(storage),
            dev,
            reg: [None; NSOCK],
            buf_of: [0; NSOCK],
            buf_used: [false; NTCP],
            closing: [None; NTCP],
            lookup: [false; NSOCK],
            listen_port: [0; NSOCK],
        });
        true
    }

    /// Build the persistent stack now (idempotent) and report the shape on the wire. Called from a
    /// driver's bring-up — a large-stack, shallow-chain context — so the one-time construction
    /// transient never lands on a ring-3 task's syscall stack. `false` if no NIC registered.
    pub fn init() -> bool {
        let ok = {
            let mut g = STACK.lock();
            ensure(&mut g)
        };
        let cfg = super::settled_config();
        match (ok, cfg) {
            (true, Some(c)) => serial_println!(
                "{} stack UP over {}: {}.{}.{}.{}/{} gw {}.{}.{}.{} dns {}.{}.{}.{} lease-owner={} [{}] sockets={} ::",
                P6,
                nic_name(),
                c.ip[0], c.ip[1], c.ip[2], c.ip[3], c.prefix_len,
                c.gw[0], c.gw[1], c.gw[2], c.gw[3],
                c.dns.unwrap_or(c.gw)[0], c.dns.unwrap_or(c.gw)[1],
                c.dns.unwrap_or(c.gw)[2], c.dns.unwrap_or(c.gw)[3],
                LEASE_OWNER,
                if c.leased { "dhcp" } else { "static" },
                NSOCK
            ),
            (true, None) => serial_println!(
                "{} stack UP over {} but NO bring-up config settled — no address, no route ::",
                P6, nic_name()
            ),
            (false, _) => serial_println!(
                "{} stack NOT up — no NIC adapter registered (the driver never called register_nic) ::",
                P6
            ),
        }
        #[cfg(feature = "sntp6")] crate::net_tick::service_tick(); ok // SNTPDRV M1: routed through the arch-neutral seam (was a direct net_sntp_client::service_tick call) — SNTP-NET6 DRIVE SEAM — the statement ORINTIME (ad549988) recorded as OWED and could not land, because net_phy.rs was held by executor NETVERB that same session; this fold holds both. Folded ONTO the return line, never a new one: a new statement here shifts every `panic::Location` below it in this file (LEDGER P7 / LAWS §5). This is the surface's own service path, ABOVE every device adapter — the deliberate refusal of the x86 shape, where the client hangs off `drivers/e1000.rs`'s service tick so changing the NIC loses the clock. Idempotent and free before the network exists: the client is LATCHED (one attempt sequence per boot), an operator's existing anchor stands it down rather than being overwritten, and it returns with no line, no packet and no latch until `ipv4()` and `gateway()` both answer.
    }

    /// The address + prefix the persistent interface carries, or `None` before `init`.
    pub fn ipv4() -> Option<([u8; 4], u8)> {
        let g = STACK.lock();
        let stack = g.as_ref()?;
        match stack.iface.ip_addrs().first() {
            Some(IpCidr::Ipv4(c)) => Some((c.address().octets(), c.prefix_len())),
            _ => None,
        }
    }

    /// The default gateway the bring-up settled on (`None` before any bring-up).
    pub fn gateway() -> Option<[u8; 4]> {
        super::settled_config().map(|c| c.gw)
    }

    /// The resolver to query: the DHCP-offered nameserver when the lease carried one, else the
    /// gateway (a home router answers DNS; slirp's 10.0.2.3 arrives in the lease).
    pub fn resolver() -> Option<[u8; 4]> {
        let c = super::settled_config()?;
        Some(c.dns.unwrap_or(c.gw))
    }

    /// ARMNET (B346): is a received frame waiting on the registered NIC? (the adapter's pure probe)
    fn rx_ready() -> bool {
        match nic() {
            Some(n) => (n.rx_ready)(),
            None => false,
        }
    }

    /// ARMNET: the poll gate — smoltcp's own `poll_delay` has run out, or a frame arrived.
    fn poll_due() -> bool {
        now_ms() >= NEXT_POLL_MS.load(Ordering::Relaxed) || rx_ready()
    }

    /// ARMNET: a socket just queued data or opened a connection — the next gated poll is due now.
    fn kick() {
        NEXT_POLL_MS.store(0, Ordering::Relaxed);
    }

    /// ARMNET: THE poll of the persistent interface: at the real clock, counted, the next one scheduled
    /// from smoltcp's `poll_delay`. Split-borrows the fields so `iface.poll` gets `&mut dev` + `&mut
    /// sockets` disjointly. Reads the RX ring through the adapter (no interrupt required).
    fn poll_now(stack: &mut Stack) {
        let now = now_ms();
        closing_due(stack, now);
        let Stack { iface, sockets, dev, .. } = &mut *stack;
        iface.poll(Instant::from_millis(now), dev, sockets);
        closing_done(stack);
        let Stack { iface, sockets, .. } = stack;
        POLLS.fetch_add(1, Ordering::Relaxed);
        let after = now_ms();
        let delay = match iface.poll_delay(Instant::from_millis(after), sockets) {
            Some(d) => (d.total_millis() as i64).max(MIN_POLL_MS),
            None => IDLE_POLL_MS,
        };
        NEXT_POLL_MS.store(after + delay, Ordering::Relaxed);
        census_tick(after);
    }

    /// ARMNET: drive the persistent stack until `check` answers or `budget_ms` of wall time passes.
    /// `STACK` is held for ONE gated poll plus the check and released between iterations, so another
    /// core's socket syscall gets it between any two polls. `check` runs on the first pass even when no
    /// poll is due (a reply may already be buffered), after every poll and after every sleep (another caller's
    /// poll may have brought the reply, and the socket may have been closed). `None` = budget spent / no stack.
    fn pump_until<T>(budget_ms: i64, mut check: impl FnMut(&mut Stack) -> Option<T>) -> Option<T> {
        let deadline = now_ms() + budget_ms;
        let mut first = true;
        loop {
            let due = poll_due();
            if first || due {
                first = false;
                if let Some(mut g) = STACK.try_lock() {
                    let stack = g.as_mut()?;
                    if due {
                        poll_now(stack);
                    }
                    if let Some(v) = check(stack) {
                        return Some(v);
                    }
                } else {
                    first = true;
                }
            }
            if now_ms() >= deadline {
                return None;
            }
            first |= rest(); // NETDEVLOCK (SR10339): was a spin, up to RECV_MS with a system call's interrupts masked
        }
    }

    /// ARMNET: the idle service — one poll when smoltcp asked for one or a frame waits, never per pass.
    /// Never spins on `STACK` (a socket syscall on another core may hold it: next call). `tests netclock`
    /// drives it, and [`service_for`].
    pub fn service_poll() {
        if !poll_due() {
            return;
        }
        let Some(mut g) = STACK.try_lock() else { return };
        let Some(stack) = g.as_mut() else { return };
        poll_now(stack);
    }

    /// SOCKCLOSE (SR10740): the idle service for `ms`, for the `net-tick` task (net_tick.rs): what a program's end or close
    /// left to say is said, and said again when it is lost, whether or not a socket call ever comes. It sleeps where a tick
    /// wakes it, else it gives way (the boot core of Orin and of QEMU `virt`), and then a poll is not switched out, because
    /// [`rest`] does not sleep there and would wait for it for ever.
    pub fn service_for(ms: i64) {
        let end = now_ms() + ms;
        while now_ms() < end {
            if crate::arch::timer::is_live() {
                service_poll();
                rest();
            } else {
                {
                    let _mask = crate::arch::IrqMask::new();
                    service_poll();
                }
                crate::arch::sched::yield_now();
            }
        }
    }

    /// SOCKCLOSE (SR10740): sockets `owner` holds, sockets all programs hold, connections still closing.
    pub fn sock_use(owner: u64) -> (usize, usize, usize) {
        let g = STACK.lock();
        let Some(s) = g.as_ref() else { return (0, 0, 0) };
        (held(s, false, |o| o == owner), held(s, false, |_| true), s.closing.iter().flatten().count())
    }

    /// Polls of the persistent interface so far this boot.
    pub fn polls() -> u32 {
        POLLS.load(Ordering::Relaxed)
    }

    /// ARMNET: a throwaway interface's next-poll delay (the `ping`/`arp` verbs): its `poll_delay`, 1 ms floor,
    /// 1 s when nothing is scheduled. The same rule as [`poll_now`].
    fn gate_delay(iface: &mut Interface, sockets: &SocketSet<'_>, now: i64) -> i64 {
        match iface.poll_delay(Instant::from_millis(now), sockets) {
            Some(d) => (d.total_millis() as i64).max(MIN_POLL_MS),
            None => IDLE_POLL_MS,
        }
    }

    // ── The NET6 neighbour table: the thing `arp` answers from ────────────────────────────────────
    //
    // SO47, and DERIVED rather than assumed. smoltcp 0.13.1 holds its neighbour cache as a PRIVATE
    // field of `InterfaceInner` (`neighbor_cache`, smoltcp-0.13.1/src/iface/interface/mod.rs:134) and
    // publishes no reader for it — `NeighborCache::lookup` is `pub(crate)` (src/iface/neighbor.rs) —
    // so a verb CANNOT ask smoltcp what it has already resolved. Every NET6 verb therefore built a
    // THROWAWAY `Interface` with an EMPTY cache and re-derived the answer from the wire, and `arp`'s
    // ONLY source of truth was one ARP reply captured inside its own 2 s budget.
    //
    // On a clean wire that works — measured, not argued: with the verb UNCHANGED, the QEMU `virt` leg
    // prints `:: NET6: arp 10.0.2.2 -> is-at 52:55:0a:00:02:02 ::` right after a 4/4 ping. On the Orin
    // it does not, because that NIC's inbound payload path drops frames outright (A64; render14 boot4
    // scores six `[net5T] … verdict=NOWHERE — the payload never reached this DRAM at all` in twelve
    // pops, several of them 60-byte, i.e. ARP-reply-sized). So render14 boot4/boot5 show
    // `ping 10.42.0.1 4/4 replies … peer 9c:69:d3:28:6e:f4 -> REPLY` and then, on the same boot and
    // the same address, `arp 10.42.0.1 -> NO REPLY` — the machine HAD the answer and the verb had
    // thrown it away.
    //
    // The defect is therefore in the verb, not under it, and the fix is to stop discarding what the
    // wire already taught us: every ARP frame ANY phy in this module receives is learned here, and
    // `arp` reads this table first, probing only on a miss. Fixed BSS, no heap, one lock that nothing
    // else nests inside.

    /// Neighbours the table holds. A link a shell asks about has a handful of hosts; a fixed ring
    /// means an ARP storm can evict but never grow it.
    const NEIGH_CAP: usize = 8;
    /// How long a learned entry may answer `arp` before the verb goes back to the wire. The age is on
    /// the witness either way, so a cached answer is never passed off as a fresh round trip.
    const NEIGH_TTL_MS: i64 = 120_000;

    #[derive(Clone, Copy)]
    struct Neigh {
        ip: [u8; 4],
        mac: [u8; 6],
        /// `now_ms()` at the last frame that taught us this pairing.
        at_ms: i64,
    }

    /// `(entries, next eviction slot)`. Lock order: nothing takes `STACK` while holding this, and the
    /// learn path runs inside `RxObserver::observe`, which is already forbidden to re-enter the NIC.
    /// NETDEVLOCK (SR10339): held masked, a scan of eight entries: the learn path runs under a system call's poll too.
    static NEIGH: crate::drivers::masklock::MaskedMutex<([Option<Neigh>; NEIGH_CAP], usize)> =
        crate::drivers::masklock::MaskedMutex::new(([None; NEIGH_CAP], 0));

    /// Record `ip -> mac`, refreshing the age if we already knew it.
    fn neigh_learn(ip: [u8; 4], mac: [u8; 6]) {
        // 0.0.0.0 is an ARP PROBE's sender (RFC 5227 §2.1.1) and a group-bit MAC is a broadcast or
        // multicast address, never a station's. Neither is a neighbour, and learning either would
        // poison the table for the address that is.
        if ip == [0, 0, 0, 0] || mac[0] & 1 == 1 {
            return;
        }
        let now = now_ms();
        let mut g = NEIGH.lock();
        let (tbl, next) = &mut *g;
        for slot in tbl.iter_mut() {
            if let Some(n) = slot {
                if n.ip == ip {
                    n.mac = mac;
                    n.at_ms = now;
                    return;
                }
            }
        }
        for slot in tbl.iter_mut() {
            if slot.is_none() {
                *slot = Some(Neigh { ip, mac, at_ms: now });
                return;
            }
        }
        // Full: evict round-robin, so one talkative peer cannot pin every slot.
        tbl[*next] = Some(Neigh { ip, mac, at_ms: now });
        *next = (*next + 1) % NEIGH_CAP;
    }

    /// The MAC learned for `ip` and its age in ms, or `None` if never learned or older than the TTL.
    fn neigh_lookup(ip: [u8; 4]) -> Option<([u8; 6], i64)> {
        let now = now_ms();
        let g = NEIGH.lock();
        for n in g.0.iter().flatten() {
            if n.ip == ip {
                let age = now.saturating_sub(n.at_ms);
                return if age <= NEIGH_TTL_MS { Some((n.mac, age)) } else { None };
            }
        }
        None
    }

    /// How many neighbours the table holds. A CONTROL for the `arp` failure line: `learned=0` says
    /// the learn path never ran at all, which is a different defect from "this one address is
    /// unknown", and the wire must be able to tell the two apart.
    fn neigh_count() -> usize {
        NEIGH.lock().0.iter().flatten().count()
    }

    // ── The shell verbs: ping / arp / dns, each with a witness line the next boot scores ──────────

    /// Learn from one inbound frame if it is an IPv4-over-Ethernet ARP, and surface `target`'s MAC to
    /// the caller's `out` when it is the address we were asked about. Mirrors the x86
    /// `smolnet::snoop_arp` (a read-only reuse of `net::arp::learn`), spelled out here because the
    /// crate-level `net` dependency is not in scope for this module.
    ///
    /// BOTH opcodes are learned, not just replies. An ARP REQUEST carries the sender's IP and MAC in
    /// the same fields a reply does — a host that ARPs us is a host we have just learned, which is the
    /// pairing every neighbour table takes. Scoring only opcode 2 is half of what made the verb depend
    /// on one specific reply landing inside its own budget.
    fn snoop_arp(frame: &[u8], target: [u8; 4], out: &mut Option<[u8; 6]>) {
        if frame.len() < 42 {
            return;
        }
        if u16::from_be_bytes([frame[12], frame[13]]) != 0x0806 {
            return; // not ARP
        }
        let a = &frame[14..42];
        // htype=1 ethernet, ptype=0x0800 IPv4, hlen=6, plen=4
        if a[0] != 0 || a[1] != 1 || a[2] != 0x08 || a[3] != 0 || a[4] != 6 || a[5] != 4 {
            return;
        }
        // oper: 1 = request, 2 = reply; anything else is not an address we may believe.
        if a[6] != 0 || (a[7] != 1 && a[7] != 2) {
            return;
        }
        let sip = [a[14], a[15], a[16], a[17]];
        let smac = [a[8], a[9], a[10], a[11], a[12], a[13]];
        neigh_learn(sip, smac);
        if out.is_none() && sip == target {
            *out = Some(smac);
        }
    }

    /// The RX observer the blocking verbs bind: learn every ARP sender, and capture one target.
    struct Snoop {
        target: [u8; 4],
        mac: Option<[u8; 6]>,
    }
    impl super::RxObserver for Snoop {
        fn observe(&mut self, frame: &[u8]) {
            snoop_arp(frame, self.target, &mut self.mac)
        }
    }

    /// The PERSISTENT stack's observer: learn every ARP sender, capture nothing. The singleton polls
    /// for DHCP, for every EL0 socket call and for every `pump`, so this is what keeps the table warm
    /// between verbs — and it is why a cached `arp` answer does not depend on a verb having run first.
    struct Learn;
    impl super::RxObserver for Learn {
        fn observe(&mut self, frame: &[u8]) {
            // Target 0.0.0.0 matches nothing a sender may legally carry (`neigh_learn` refuses that
            // sender outright), and the sink is dropped on return: this observer exists for its side
            // effect on the table.
            let mut sink = None;
            snoop_arp(frame, [0, 0, 0, 0], &mut sink); RX_FRAMES.fetch_add(1, Ordering::Relaxed); // ARMNET (B346): frames the persistent stack received
        }
    }

    /// Outcome of a [`ping`].
    pub struct PingOutcome {
        /// Echo requests emitted and echo replies matched.
        pub sent: u16,
        pub received: u16,
        /// The peer MAC, if an ARP reply for the target crossed the wire.
        pub mac: Option<[u8; 6]>,
        /// Round-trip of the FIRST reply, in real milliseconds (`0` if none / no counter).
        pub first_rtt_ms: i64,
    }

    /// ICMP identifier stamped on every echo we originate. ASCII "N6".
    const PING_IDENT: u16 = 0x4e36;
    const PING_PAYLOAD: &[u8] = b"unaos-net6";
    /// Real-time bound on a blocking verb, in milliseconds. A verb is a SHELL command and an operator
    /// is waiting on it, so the bound is wall-clock rather than an iteration count: an unreachable
    /// target costs the operator this much and no more, on any clock speed.
    const VERB_BUDGET_MS: i64 = 2_000;

    /// Blocking ICMP ping over the persistent interface's configuration, on a THROWAWAY interface +
    /// ICMP socket (the SOCK-1 shape: a blocking op must not park a socket in the persistent set,
    /// where it would count against ring 3's `NSOCK` budget). Emits one witness line PER SEQUENCE —
    ///
    /// `:: NET6: ping 10.42.0.1 seq=1 rtt_ms=0 -> REPLY ::`
    ///
    /// — so the next boot can score reachability per packet rather than from a summary, then a
    /// closing summary line. All storage is stack-local; no heap growth.
    pub fn ping(target: [u8; 4], count: u16) -> Option<PingOutcome> {
        let mac = Net6Nic::mac()?;
        let (our_ip, plen) = ipv4()?;
        let gw = gateway()?;
        let count = count.clamp(1, 16);

        let mut dev = SmoltcpPhy::<Net6Nic, Snoop>::with_observer(Snoop { target, mac: None });
        let mut config = Config::new(HardwareAddress::Ethernet(EthernetAddress(mac)));
        config.random_seed = 0x4e36_5049; // "N6PI"
        let mut iface = Interface::new(config, &mut dev, Instant::from_millis(0));
        iface.update_ip_addrs(|addrs| {
            let _ = addrs.push(IpCidr::new(
                IpAddress::v4(our_ip[0], our_ip[1], our_ip[2], our_ip[3]),
                plen,
            ));
        });
        let _ = iface
            .routes_mut()
            .add_default_ipv4_route(Ipv4Address::new(gw[0], gw[1], gw[2], gw[3]));

        let mut rx_meta = [icmp::PacketMetadata::EMPTY; 8];
        let mut rx_payload = [0u8; 256];
        let mut tx_meta = [icmp::PacketMetadata::EMPTY; 8];
        let mut tx_payload = [0u8; 256];
        let socket = icmp::Socket::new(
            icmp::PacketBuffer::new(&mut rx_meta[..], &mut rx_payload[..]),
            icmp::PacketBuffer::new(&mut tx_meta[..], &mut tx_payload[..]),
        );
        let mut storage: [SocketStorage; 1] = Default::default();
        let mut sockets = SocketSet::new(&mut storage[..]);
        let handle = sockets.add(socket);
        if sockets
            .get_mut::<icmp::Socket>(handle)
            .bind(icmp::Endpoint::Ident(PING_IDENT))
            .is_err()
        {
            return None;
        }

        let remote = IpAddress::v4(target[0], target[1], target[2], target[3]);
        let (mut sent, mut received, mut seq) = (0u16, 0u16, 0u16);
        let mut first_rtt = 0i64;
        let mut next_poll = 0i64; // ARMNET: this interface's own `poll_delay` gate (was `clock += 1` per pass)
        let t0 = now_ms();
        // One outstanding echo at a time, so a reply's RTT belongs to a KNOWN request. `sent_at` is
        // the real-time stamp of the request in flight; `0` = nothing outstanding.
        let mut sent_at = 0i64;
        while now_ms().saturating_sub(t0) < VERB_BUDGET_MS && received < count {
            let now = now_ms();
            if now >= next_poll || rx_ready() {
                iface.poll(Instant::from_millis(now), &mut dev, &mut sockets);
                POLLS.fetch_add(1, Ordering::Relaxed);
                next_poll = now + gate_delay(&mut iface, &sockets, now);
            } else {
                core::hint::spin_loop();
            }
            let sock = sockets.get_mut::<icmp::Socket>(handle);
            if sent_at == 0 && seq < count && sock.can_send() {
                seq += 1;
                let repr =
                    Icmpv4Repr::EchoRequest { ident: PING_IDENT, seq_no: seq, data: PING_PAYLOAD };
                if let Ok(buf) = sock.send(repr.buffer_len(), remote) {
                    let caps = dev.capabilities().checksum;
                    repr.emit(&mut Icmpv4Packet::new_unchecked(buf), &caps);
                    sent += 1;
                    sent_at = now_ms().max(1);
                    next_poll = 0; // the echo goes out on the next pass
                }
            }
            let sock = sockets.get_mut::<icmp::Socket>(handle);
            if sock.can_recv() {
                if let Ok((payload, _addr)) = sock.recv() {
                    if let Ok(pkt) = Icmpv4Packet::new_checked(payload) {
                        let caps = dev.capabilities().checksum;
                        if let Ok(Icmpv4Repr::EchoReply { seq_no, .. }) =
                            Icmpv4Repr::parse(&pkt, &caps)
                        {
                            let rtt = now_ms().saturating_sub(sent_at.max(t0));
                            received += 1;
                            if received == 1 {
                                first_rtt = rtt;
                            }
                            serial_println!(
                                "{} ping {}.{}.{}.{} seq={} rtt_ms={} -> REPLY ::",
                                P6, target[0], target[1], target[2], target[3], seq_no, rtt
                            );
                            sent_at = 0; // the next echo may go out
                        }
                    }
                }
            }
            // The outstanding echo timed out: say so on the wire (an ABSENCE is only evidence when
            // the producing path ran, so a lost sequence gets its own line) and let the next go.
            if sent_at != 0 && now_ms().saturating_sub(sent_at) > VERB_BUDGET_MS / count as i64 {
                serial_println!(
                    "{} ping {}.{}.{}.{} seq={} rtt_ms=- -> TIMEOUT ::",
                    P6, target[0], target[1], target[2], target[3], seq
                );
                sent_at = 0;
            }
        }
        let peer = dev.obs.mac;
        // `fmt_mac` writes ASCII hex into a fixed stack buffer; an unresolved peer renders as dashes
        // rather than being omitted, so the summary line has the same shape either way.
        let pb = match peer {
            Some(m) => fmt_mac(&m),
            None => [b'-'; 17],
        };
        serial_println!(
            "{} ping {}.{}.{}.{} {}/{} replies over {} peer {} -> {} ::",
            P6,
            target[0], target[1], target[2], target[3],
            received, sent, nic_name(),
            core::str::from_utf8(&pb).unwrap_or("<mac>"),
            if received > 0 { "REPLY" } else { "NO REPLY" }
        );
        Some(PingOutcome { sent, received, mac: peer, first_rtt_ms: first_rtt })
    }

    /// One witness line per `arp` invocation, whatever answered. BOUNDED: this is called on exactly
    /// one path per call, never per packet. ` -> is-at ` is held byte-for-byte (A59's go-red shape and
    /// the artifact certification both count that fragment); `via=` and `age_ms=` are appended after
    /// the MAC so the operator can tell a table answer from a fresh round trip without reading code.
    fn arp_hit(target: [u8; 4], m: [u8; 6], via: &str, age_ms: i64) -> [u8; 6] {
        let b = fmt_mac(&m);
        serial_println!(
            "{} arp {}.{}.{}.{} -> is-at {} via={} age_ms={} ::",
            P6, target[0], target[1], target[2], target[3],
            core::str::from_utf8(&b).unwrap_or("<mac>"), via, age_ms
        );
        m
    }

    /// Resolve `target` to a MAC for the `arp` shell verb: the NEIGHBOUR TABLE first, the wire only on
    /// a miss. Emits `:: NET6: arp <ip> -> is-at <mac> via=cache|wire age_ms=N ::`, or one
    /// `-> NO REPLY (…) ::` naming why.
    ///
    /// Table-first is the standard meaning of `arp <ip>` (R26: standard verbs keep standard
    /// semantics — this is the neighbour table, not a ping), and it is the SO47 fix: the answer the
    /// machine already learned is no longer re-derived across a wire that may drop it. A miss still
    /// probes, so the verb resolves an address nothing has talked to yet; a probe that answers refills
    /// the table through the same observer every other frame goes through.
    pub fn arp(target: [u8; 4]) -> Option<[u8; 6]> {
        if let Some((m, age)) = neigh_lookup(target) {
            return Some(arp_hit(target, m, "cache", age));
        }
        let mac = Net6Nic::mac()?;
        let (our_ip, plen) = ipv4()?;
        let gw = gateway()?;
        let mut dev = SmoltcpPhy::<Net6Nic, Snoop>::with_observer(Snoop { target, mac: None });
        let mut config = Config::new(HardwareAddress::Ethernet(EthernetAddress(mac)));
        config.random_seed = 0x4e36_4152; // "N6AR"
        let mut iface = Interface::new(config, &mut dev, Instant::from_millis(0));
        iface.update_ip_addrs(|addrs| {
            let _ = addrs.push(IpCidr::new(
                IpAddress::v4(our_ip[0], our_ip[1], our_ip[2], our_ip[3]),
                plen,
            ));
        });
        let _ = iface
            .routes_mut()
            .add_default_ipv4_route(Ipv4Address::new(gw[0], gw[1], gw[2], gw[3]));
        let mut rx_meta = [icmp::PacketMetadata::EMPTY; 4];
        let mut rx_payload = [0u8; 128];
        let mut tx_meta = [icmp::PacketMetadata::EMPTY; 4];
        let mut tx_payload = [0u8; 128];
        let socket = icmp::Socket::new(
            icmp::PacketBuffer::new(&mut rx_meta[..], &mut rx_payload[..]),
            icmp::PacketBuffer::new(&mut tx_meta[..], &mut tx_payload[..]),
        );
        let mut storage: [SocketStorage; 1] = Default::default();
        let mut sockets = SocketSet::new(&mut storage[..]);
        let handle = sockets.add(socket);
        let _ = sockets
            .get_mut::<icmp::Socket>(handle)
            .bind(icmp::Endpoint::Ident(PING_IDENT));
        let remote = IpAddress::v4(target[0], target[1], target[2], target[3]);
        let mut next_poll = 0i64; // ARMNET: own `poll_delay` gate (was `clock += 1` per pass)
        let t0 = now_ms();
        let mut armed = false;
        while now_ms().saturating_sub(t0) < VERB_BUDGET_MS && dev.obs.mac.is_none() {
            let now = now_ms();
            if now < next_poll && !rx_ready() {
                core::hint::spin_loop();
                continue;
            }
            iface.poll(Instant::from_millis(now), &mut dev, &mut sockets);
            POLLS.fetch_add(1, Ordering::Relaxed);
            next_poll = now + gate_delay(&mut iface, &sockets, now);
            if !armed {
                let sock = sockets.get_mut::<icmp::Socket>(handle);
                if sock.can_send() {
                    let repr =
                        Icmpv4Repr::EchoRequest { ident: PING_IDENT, seq_no: 1, data: PING_PAYLOAD };
                    if let Ok(buf) = sock.send(repr.buffer_len(), remote) {
                        let caps = dev.capabilities().checksum;
                        repr.emit(&mut Icmpv4Packet::new_unchecked(buf), &caps);
                        armed = true;
                        next_poll = 0;
                    }
                }
            }
        }
        let spent = now_ms().saturating_sub(t0);
        match dev.obs.mac {
            // The observer already called `neigh_learn` for this pairing, so the next `arp` for the
            // same address is a table read even if the wire never answers again.
            Some(m) => Some(arp_hit(target, m, "wire", 0)),
            None => {
                // `learned=` is the control: 0 says the learn path never ran at all (a dead observer,
                // or a NIC delivering no ARP), which is a different defect from "this one address is
                // unknown". A reader must be able to tell those apart from this line alone.
                serial_println!(
                    "{} arp {}.{}.{}.{} -> NO REPLY (cache miss, wire probe {} ms, learned={}) ::",
                    P6, target[0], target[1], target[2], target[3], spent, neigh_count()
                );
                None
            }
        }
    }

    /// Blocking DNS A-record lookup over the persistent stack's own UDP socket, through the SHARED
    /// `crate::net_dns` builder/parser (SOCK-8's arch-neutral half — no second wire format). Queries
    /// the DHCP-offered nameserver where the lease carried one, else the gateway. Emits
    /// `:: NET6: dns <host> -> A a.b.c.d (server s.s.s.s) ::` or a typed failure line.
    pub fn dns(host: &str) -> Option<[u8; 4]> {
        let server = resolver();
        let v = dns_lookup(host, server);
        // ── THE ONE EMISSION POINT ────────────────────────────────────────────────────────────────
        // SO47's second half: `dns google.com` returned a 44-byte `TerminalError` to the midden and
        // printed NOTHING, so the wire could not say whether it had failed to parse, to find a
        // resolver, to send or to wait. The verb now witnesses EVERY path from one place — there is
        // exactly one `serial_println!` for this verb and every arm of `dns_lookup` reaches it — so
        // "witnesses every path" is a property of the SHAPE and not of a reviewer noticing. The
        // resolver is named on every arm that had one to use.
        DNS_WITNESS.fetch_add(1, Ordering::Relaxed);
        match (v, server) {
            (DnsVerdict::NoResolver, _) => {
                serial_println!("{} dns {} -> NO RESOLVER (no lease, no gateway) ::", P6, host)
            }
            (v, Some(s)) => serial_println!(
                "{} dns {} -> {} (server {}.{}.{}.{}) ::",
                P6, host, DnsSay(v), s[0], s[1], s[2], s[3]
            ),
            // Unreachable by construction (`dns_lookup` returns `NoResolver` and nothing else when
            // `server` is `None`), and still WITNESSED rather than silent: a future arm that breaks
            // that invariant prints this instead of vanishing.
            (v, None) => serial_println!("{} dns {} -> {} (server none) ::", P6, host, DnsSay(v)),
        }
        match v {
            DnsVerdict::Resolved(a) => Some(a),
            _ => None,
        }
    }

    /// Every way a [`dns`] lookup can end. One arm per failure MODE, so the wire distinguishes "the
    /// resolver said no" from "nothing came back" from "we never got off the box".
    #[derive(Clone, Copy)]
    enum DnsVerdict {
        /// No lease and no gateway: there is no address to ask.
        NoResolver,
        /// `net_dns::build_query` refused the name (empty/over-long label, over-long encoded name).
        BadName,
        /// Every socket slot is in use.
        NoSocket,
        /// The socket would not take an ephemeral port.
        BindFailed,
        /// The stack refused the datagram.
        SendFailed,
        /// The query went out and nothing came back inside the receive budget.
        NoAnswer,
        /// A well-formed response carrying a non-zero RCODE.
        ServerErr(u8),
        /// RCODE=0 with no usable A record.
        NoRecord,
        /// Structurally invalid — rejected by the parser.
        Malformed,
        Resolved([u8; 4]),
    }

    /// Renders a [`DnsVerdict`] as the wire's verdict phrase. A `Display` adapter rather than a
    /// `&'static str` because two arms carry a value, and the single emission point above must be
    /// able to print every arm through one format slot.
    struct DnsSay(DnsVerdict);
    impl core::fmt::Display for DnsSay {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            match self.0 {
                DnsVerdict::NoResolver => f.write_str("NO RESOLVER (no lease, no gateway)"),
                DnsVerdict::BadName => f.write_str("BAD NAME (unencodable)"),
                DnsVerdict::NoSocket => write!(f, "NO SOCKET (all {} slots in use)", NSOCK),
                DnsVerdict::BindFailed => f.write_str("BIND FAILED (no ephemeral port)"),
                DnsVerdict::SendFailed => f.write_str("SEND FAILED (sendto refused)"),
                DnsVerdict::NoAnswer => f.write_str("NO ANSWER within budget"),
                DnsVerdict::ServerErr(rc) => write!(f, "SERVER ERROR rcode={}", rc),
                DnsVerdict::NoRecord => f.write_str("NO A RECORD"),
                DnsVerdict::Malformed => f.write_str("MALFORMED REPLY"),
                DnsVerdict::Resolved(a) => write!(f, "A {}.{}.{}.{}", a[0], a[1], a[2], a[3]),
            }
        }
    }

    /// Witness emissions from [`dns`] — one per invocation, bumped at the single emission point. The
    /// `virt` fixture asserts it moves by EXACTLY one across a FAILING lookup, which is the mechanical
    /// form of "the verb must witness every path": lose the emission and the counter stops, and the
    /// leg reds. Bounded by construction: one per verb invocation, never one per packet.
    static DNS_WITNESS: AtomicU32 = AtomicU32::new(0);

    /// The lookup itself: all I/O, no printing. Returns the verdict the one emission point renders.
    fn dns_lookup(host: &str, server: Option<[u8; 4]>) -> DnsVerdict {
        let Some(server) = server else { return DnsVerdict::NoResolver };
        // DNSPORTPAIR: the port and the transaction id are this lookup's own, from the random pool (x86's `lookup_open`), and
        // only the server's datagram that echoes the id and the question is taken: a late or foreign one is dropped.
        let mut r = [0u8; 4];
        crate::rand::drbg_fill(&mut r);
        let (p0, txid) = (u16::from_le_bytes([r[0], r[1]]), u16::from_le_bytes([r[2], r[3]]));
        let Some(q) = crate::net_dns::Lookup::new(host, server, txid) else {
            return DnsVerdict::BadName;
        };
        // A kernel-side lookup borrows a ring-3 socket slot for the duration and gives it straight
        // back; its owner is the program the lookup is for, so the teardown frees it if that program is
        // killed inside the wait; `u64::MAX` (no teardown) for a kernel task.
        let owner = match crate::arch::sched::current_task_asid() { 0 => u64::MAX, a => a };
        let end = now_ms() + RECV_MS;
        let sid = loop {
            match open_as(owner, false, owner != u64::MAX) {
                Ok(sid) => break sid,
                // SR10746: every place for a program's lookup is out: one comes free within a lookup's time.
                Err(_) if owner != u64::MAX && now_ms() < end => { rest(); }
                Err(_) => return DnsVerdict::NoSocket,
            }
        };
        // SPLIT, deliberately: `bind` and `sendto` fail for different reasons (no free ephemeral port
        // vs. the stack refusing the datagram) and the old single "SEND FAILED (socket unusable)"
        // could not say which. A witness that cannot name the step it failed at costs a whole boot.
        let s = Sock::from(sid);
        let bound = lookup_bind(s, p0).is_ok();
        let mut sent = false;
        let v = if !bound {
            DnsVerdict::BindFailed
        } else {
            // Asked, and once more after `RESEND_MS` without an answer: the first datagram may have been dropped.
            let mut got = None;
            for _ in 0..2 {
                sent |= sendto(s, server, crate::net_dns::DNS_PORT, q.query()).is_ok();
                if !sent {
                    break;
                }
                let heard = pump_until(crate::net_dns::RESEND_MS, |stack| {
                    let Some(handle) = row(stack, s, Kind::Udp) else { return Some(None) };
                    let sock = stack.sockets.get_mut::<udp::Socket>(handle);
                    while let Ok((data, meta)) = sock.recv() {
                        let IpAddress::Ipv4(v4) = meta.endpoint.addr;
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
            }
            match got {
                Some(crate::net_dns::Dns::Resolved(a)) => DnsVerdict::Resolved(a),
                Some(crate::net_dns::Dns::ServerErr(rc)) => DnsVerdict::ServerErr(rc),
                Some(crate::net_dns::Dns::NoAnswer) => DnsVerdict::NoRecord,
                Some(crate::net_dns::Dns::Malformed) => DnsVerdict::Malformed,
                None if !sent => DnsVerdict::SendFailed,
                None => DnsVerdict::NoAnswer,
            }
        };
        // The slot goes back on EVERY arm above, including the two that never used it.
        close(sid);
        v
    }

    /// The slots that are live lookups, one bit each: no other socket may bind their ports.
    static LOOKUPS: AtomicU32 = AtomicU32::new(0);
    /// The lowest port a lookup takes: above the fixed ones (the NET6 fixture's 49252, genet's 49523).
    const LOOKUP_PORT0: u32 = 50_000;

    /// The local port UDP slot `sid` is bound to.
    fn udp_port(stack: &Stack, sid: usize) -> Option<u16> {
        match stack.reg[sid] {
            Some((h, _, Kind::Udp)) => Some(stack.sockets.get::<udp::Socket>(h).endpoint().port).filter(|p| *p != 0),
            _ => None,
        }
    }

    /// Bind a lookup's socket to a port no other socket holds, the search starting at the random `p0`.
    fn lookup_bind(s: Sock, p0: u16) -> Result<(), ()> {
        let mut g = STACK.lock();
        let stack = g.as_mut().ok_or(())?;
        let handle = row(stack, s, Kind::Udp).ok_or(())?;
        let span = 65_536 - LOOKUP_PORT0;
        // At most NSOCK - 1 others exist, so NSOCK tries find a free one.
        let port = (0..NSOCK as u32)
            .map(|k| (LOOKUP_PORT0 + (p0 as u32 + k) % span) as u16)
            .find(|p| (0..NSOCK).all(|i| i == s.sid || udp_port(stack, i) != Some(*p)))
            .ok_or(())?;
        stack.sockets.get_mut::<udp::Socket>(handle).bind(port).map_err(|_| ())?;
        LOOKUPS.fetch_or(1 << s.sid, Ordering::AcqRel);
        Ok(())
    }

    // ── The socket registry: what the EL0 syscall family drives ───────────────────────────────────

    /// SOCKLIMIT (SR10747): why no socket was given (`smolnet::Refused`).
    #[derive(Clone, Copy)]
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

    /// Programs' sockets, or lookups, whose owner is `mine`.
    fn held(s: &Stack, lookup: bool, mine: impl Fn(u64) -> bool) -> usize {
        (0..NSOCK).filter(|&i| s.lookup[i] == lookup && s.reg[i].is_some_and(|(_, o, _)| o != u64::MAX && mine(o))).count()
    }

    /// SOCKLIMIT (SR10741): a free slot `owner` may have: a program within its limits, the kernel (`u64::MAX`) any.
    fn slot_for(stack: &Stack, owner: u64, lookup: bool) -> Result<usize, Refused> {
        if owner != u64::MAX {
            if !lookup && held(stack, false, |o| o == owner) >= ROW_MAX {
                return Err(Refused::Program);
            }
            if held(stack, lookup, |_| true) >= if lookup { LOOKUP_MAX } else { RING3_MAX } {
                return Err(Refused::Machine);
            }
        }
        stack.reg.iter().position(|s| s.is_none()).ok_or(Refused::Machine)
    }

    /// Allocate a socket owned by address space `owner`. `tcp` selects the transport. Returns the
    /// socket-id (the `reg` index), or `None` if every slot is in use / no NIC.
    pub fn open(owner: u64, tcp_sock: bool) -> Option<usize> {
        open_as(owner, tcp_sock, false).ok()
    }

    /// [`open`], or why not. `lookup`: the socket carries a program's name lookup.
    pub fn open_as(owner: u64, tcp_sock: bool, lookup: bool) -> Result<usize, Refused> {
        if owner != u64::MAX {
            crate::net_tick::service_tick(); // SOCKCLOSE (SR10740): from a program's first socket on, somebody polls
        }
        let mut g = STACK.lock();
        if !ensure(&mut g) {
            return Err(Refused::NoNetwork);
        }
        let stack = g.as_mut().ok_or(Refused::NoNetwork)?;
        let sid = slot_for(stack, owner, lookup)?;
        if !make_room(stack) {
            return Err(Refused::Machine);
        }
        let b = if tcp_sock { alloc_buf(stack).ok_or(Refused::Machine)? } else { sid };
        // SAFETY: `sid` is a FREE `reg` slot, so UDP buffer set `sid` is borrowed by no live socket (a UDP socket is removed
        // when its slot is freed); a TCP set came from `alloc_buf`, which hands each out once.
        // `addr_of_mut!(STATIC[sid])` names the element as a PLACE (no intermediate reference), then
        // `from_raw_parts_mut` re-forms the slice — no autoref through a raw deref. The socket OWNS
        // the borrows until it is removed in `close`, which frees the slot in the same breath.
        let handle = if tcp_sock {
            stack.buf_of[sid] = b;
            // SAFETY: as above — `alloc_buf` just handed out buffer set `b`.
            stack.sockets.add(unsafe { tcp_socket_on(b) })
        } else {
            let (rm, rd, tm, td): (
                &'static mut [udp::PacketMetadata],
                &'static mut [u8],
                &'static mut [udp::PacketMetadata],
                &'static mut [u8],
            ) = unsafe {
                (
                    core::slice::from_raw_parts_mut(
                        core::ptr::addr_of_mut!(UDP_RX_META[b]) as *mut udp::PacketMetadata,
                        UDP_PKTS,
                    ),
                    core::slice::from_raw_parts_mut(
                        core::ptr::addr_of_mut!(UDP_RX_DATA[b]) as *mut u8,
                        UDP_BUF,
                    ),
                    core::slice::from_raw_parts_mut(
                        core::ptr::addr_of_mut!(UDP_TX_META[b]) as *mut udp::PacketMetadata,
                        UDP_PKTS,
                    ),
                    core::slice::from_raw_parts_mut(
                        core::ptr::addr_of_mut!(UDP_TX_DATA[b]) as *mut u8,
                        UDP_BUF,
                    ),
                )
            };
            stack.sockets.add(udp::Socket::new(
                udp::PacketBuffer::new(rm, rd),
                udp::PacketBuffer::new(tm, td),
            ))
        };
        stack.reg[sid] = Some((handle, owner, if tcp_sock { Kind::Tcp } else { Kind::Udp }));
        stack.lookup[sid] = lookup;
        Ok(sid)
    }

    /// The slot's generation, for the handle value word's gen fence.
    pub fn sock_gen(sid: usize) -> u32 {
        if sid < NSOCK { SOCK_GEN[sid].load(Ordering::Acquire) } else { 0 }
    }

    /// Is `(owner, sid, generation)` still the LIVE registry row? The single staleness CHECK: a
    /// handle to a freed+reused slot, or one resolved from another address space, fails here and is
    /// never rebound (the SOCK-3/U11x fence).
    pub fn sock_valid(owner: u64, sid: usize, generation: u32) -> bool {
        if sid >= NSOCK || SOCK_GEN[sid].load(Ordering::Acquire) != generation {
            return false;
        }
        let g = STACK.lock();
        match g.as_ref().and_then(|s| s.reg.get(sid)).and_then(|s| s.as_ref()) {
            Some((_, o, _)) => *o == owner,
            None => false,
        }
    }

    /// Close socket `sid`: a connected TCP socket says goodbye first, and the poll here sends it. Frees the slot and BUMPS
    /// its generation so no stale handle can rebind.
    pub fn close(sid: usize) {
        let mut g = STACK.lock();
        let Some(stack) = g.as_mut() else { return };
        if free_slot(stack, sid) { poll_now(stack); }
    }

    /// SOCKCLOSE (SR10740): `SYS_CLOSE`'s way in: [`close`], if the slot still holds the caller's socket. False: it does not
    /// (closed already, another program's), and nothing was touched.
    pub fn close_own(s: Sock) -> bool {
        let mut g = STACK.lock();
        let Some(stack) = g.as_mut() else { return false };
        if row(stack, s, Kind::Tcp).or_else(|| row(stack, s, Kind::Udp)).is_none() {
            return false;
        }
        if free_slot(stack, s.sid) { poll_now(stack); }
        true
    }

    /// Free slot `sid` at once. True: a TCP connection is still saying goodbye and wants a poll. Waits for nothing.
    fn free_slot(stack: &mut Stack, sid: usize) -> bool {
        let Some(Some((handle, _, kind))) = stack.reg.get(sid).copied() else { return false };
        stack.reg[sid] = None;
        stack.lookup[sid] = false;
        stack.listen_port[sid] = 0;
        SOCK_GEN[sid].fetch_add(1, Ordering::AcqRel);
        LOOKUPS.fetch_and(!(1 << sid), Ordering::AcqRel);
        if kind == Kind::Tcp {
            let buf = stack.buf_of[sid];
            return hang_up(stack, handle, buf);
        }
        stack.sockets.remove(handle);
        false
    }

    fn alloc_buf(stack: &mut Stack) -> Option<usize> {
        let b = stack.buf_used.iter().position(|u| !u)?;
        stack.buf_used[b] = true;
        Some(b)
    }

    /// SOCKCLOSE (SR10740): `smolnet::hang_up`. A FIN for a connected peer, a reset when it sent data nobody read; the socket
    /// then waits in `closing`. False: there was no peer to tell, and the socket is gone.
    fn hang_up(stack: &mut Stack, handle: SocketHandle, buf: usize) -> bool {
        let sock = stack.sockets.get_mut::<tcp::Socket>(handle);
        if matches!(sock.state(), tcp::State::Closed | tcp::State::Listen | tcp::State::SynSent) {
            stack.sockets.remove(handle);
            stack.buf_used[buf] = false;
            return false;
        }
        let reset = sock.recv_queue() > 0;
        if reset { sock.abort() } else { sock.close() }
        let until = now_ms() + if reset { RESET_MS } else { CLOSE_MS };
        // There is a free place: as many places as buffer sets, and this connection's set is in none of them.
        if let Some(c) = stack.closing.iter_mut().find(|c| c.is_none()) {
            *c = Some(Closing { handle, buf, until, reset });
        }
        kick();
        true
    }

    /// SOCKCLOSE (SR10745): room in the socket set for one more, and a free buffer set with it (`smolnet::make_room`): the
    /// closing connection nearest its end goes, one in TIME-WAIT first, any other with a reset sent here.
    fn make_room(stack: &mut Stack) -> bool {
        let full = |s: &Stack| s.reg.iter().flatten().count() + s.closing.iter().flatten().count() >= NTCP;
        if !full(stack) {
            return true;
        }
        let over = |s: &Stack, c: &Closing| s.sockets.get::<tcp::Socket>(c.handle).state() == tcp::State::TimeWait;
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
    fn closing_reset(stack: &mut Stack, i: usize, c: Closing) {
        stack.sockets.get_mut::<tcp::Socket>(c.handle).abort();
        if !c.reset {
            stack.closing[i] = Some(Closing { until: now_ms() + RESET_MS, reset: true, ..c });
        }
    }

    fn closing_drop(stack: &mut Stack, i: usize) {
        if let Some(c) = stack.closing[i].take() {
            stack.sockets.remove(c.handle);
            stack.buf_used[c.buf] = false;
        }
    }

    /// Before a poll: a peer that did not answer in time, or that still sends to a socket nobody reads, gets a reset.
    fn closing_due(stack: &mut Stack, now: i64) {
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
    fn closing_done(stack: &mut Stack) {
        for i in 0..NTCP {
            let Some(c) = stack.closing[i] else { continue };
            let sock = stack.sockets.get::<tcp::Socket>(c.handle);
            if sock.state() == tcp::State::Closed && sock.remote_endpoint().is_none() {
                closing_drop(stack, i);
            }
        }
    }

    /// Close every socket owned by `owner` — the address space's teardown hook, so a process that
    /// exits with sockets open never leaks a registry slot. NETDEVLOCK (SR10339): it runs masked, where nothing may wait: the
    /// address space is marked, and freed here if `STACK` is free, else by the next one to take it.
    pub fn free_owner(owner: u64) {
        if let Some(w) = OWNERS_GONE.get(owner as usize / 32) {
            w.fetch_or(1 << (owner % 32), Ordering::AcqRel);
            kick();
            drop(STACK.try_lock());
        }
    }

    /// Look up a registry row of the expected transport. `None` = free slot or wrong kind — checked
    /// BEFORE smoltcp's typed accessor, which panics on a mismatch.
    fn row(stack: &Stack, s: Sock, want: Kind) -> Option<SocketHandle> {
        match stack.reg.get(s.sid).and_then(|r| r.as_ref()) {
            Some((h, o, k)) if *k == want && sock_gen(s.sid) == s.generation && s.owner.is_none_or(|w| w == *o) => Some(*h),
            _ => None,
        }
    }

    /// Bind UDP socket `sid` to a local port. Refused: the port of a live lookup, whose answers it would take.
    pub fn bind(sock: impl Into<Sock>, port: u16) -> Result<(), ()> {
        let s: Sock = sock.into();
        if port == 0 {
            return Err(());
        }
        let mut g = STACK.lock();
        let stack = g.as_mut().ok_or(())?;
        let handle = row(stack, s, Kind::Udp).ok_or(())?;
        let live = LOOKUPS.load(Ordering::Acquire);
        if (0..NSOCK).any(|i| i != s.sid && live & (1 << i) != 0 && udp_port(stack, i) == Some(port)) {
            return Err(());
        }
        stack.sockets.get_mut::<udp::Socket>(handle).bind(port).map_err(|_| ())
    }

    /// Queue `payload` to `ip:port` on UDP socket `sid`, then a short egress pump to kick ARP + TX.
    pub fn sendto(sock: impl Into<Sock>, ip: [u8; 4], port: u16, payload: &[u8]) -> Result<usize, ()> {
        let s: Sock = sock.into();
        let mut g = STACK.lock();
        let stack = g.as_mut().ok_or(())?;
        let handle = row(stack, s, Kind::Udp).ok_or(())?;
        let ep = IpEndpoint::new(IpAddress::v4(ip[0], ip[1], ip[2], ip[3]), port);
        {
            let sock = stack.sockets.get_mut::<udp::Socket>(handle);
            if !sock.can_send() {
                return Err(());
            }
            sock.send_slice(payload, ep).map_err(|_| ())?;
        }
        drop(g);
        kick();
        // ARMNET: flush until the datagram left (ARP included), bounded by the wall.
        let _ = pump_until(SEND_MS, |stack| {
            let h = row(stack, s, Kind::Udp)?;
            if stack.sockets.get_mut::<udp::Socket>(h).send_queue() == 0 { Some(()) } else { None }
        });
        Ok(payload.len())
    }

    /// Non-blocking receive on UDP socket `sid`: pump a bounded loop, then return the first datagram
    /// `(src_ip, src_port, len)` copied into `out`, or `None` (→ `-EAGAIN`). NEVER blocks.
    pub fn recvfrom(sock: impl Into<Sock>, out: &mut [u8]) -> Option<([u8; 4], u16, usize)> {
        let s: Sock = sock.into();
        // ARMNET: wall-bounded; `pump_until` releases `STACK` between polls. A vanished row ends it.
        let got = pump_until(RECV_MS, |stack| {
            let Some(handle) = row(stack, s, Kind::Udp) else { return Some(None) };
            let sock = stack.sockets.get_mut::<udp::Socket>(handle);
            if sock.can_recv() {
                if let Ok((data, meta)) = sock.recv() {
                    let n = data.len().min(out.len());
                    out[..n].copy_from_slice(&data[..n]);
                    let IpAddress::Ipv4(v4) = meta.endpoint.addr;
                    return Some(Some((v4.octets(), meta.endpoint.port, n)));
                }
            }
            None
        });
        got.flatten()
    }

    /// The ring-3 poll model for an active open.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum ConnectOutcome {
        Established,
        InProgress,
        Refused,
    }

    /// The ring-3 poll model for a stream read.
    pub enum RecvOutcome {
        Data(usize),
        WouldBlock,
        Eof,
        /// Closed under the wait (`smolnet::RecvOutcome::Gone`, SR10747).
        Gone,
    }

    /// Active-open TCP socket `sid` to `ip:port`. NON-BLOCKING: issues the SYN if the socket is
    /// closed (a re-call while SYN-SENT just pumps), then chases the handshake within a bounded
    /// budget, releasing the lock between chunks.
    pub fn connect(sock: impl Into<Sock>, ip: [u8; 4], port: u16) -> ConnectOutcome {
        let s: Sock = sock.into();
        {
            let mut g = STACK.lock();
            let Some(stack) = g.as_mut() else { return ConnectOutcome::Refused };
            let Some(handle) = row(stack, s, Kind::Tcp) else { return ConnectOutcome::Refused };
            let local = next_ephemeral();
            let Stack { iface, sockets, .. } = stack;
            let sock = sockets.get_mut::<tcp::Socket>(handle);
            if !sock.is_open() {
                let remote = IpEndpoint::new(IpAddress::v4(ip[0], ip[1], ip[2], ip[3]), port);
                let le = IpListenEndpoint { addr: None, port: local };
                if sock.connect(iface.context(), remote, le).is_err() {
                    return ConnectOutcome::Refused;
                }
            }
        }
        kick();
        // ARMNET: chase the handshake for at most CONNECT_MS of wall time, `STACK` released between polls.
        pump_until(CONNECT_MS, |stack| {
            let Some(handle) = row(stack, s, Kind::Tcp) else { return Some(ConnectOutcome::Refused) };
            let sock = stack.sockets.get_mut::<tcp::Socket>(handle);
            if sock.state() == tcp::State::Established {
                return Some(ConnectOutcome::Established);
            }
            if !sock.is_active() {
                return Some(ConnectOutcome::Refused); // fell out of SYN-SENT (RST / refused)
            }
            None
        })
        .unwrap_or(ConnectOutcome::InProgress)
    }

    /// Stream-send on TCP socket `sid`. `Ok(n)` = bytes queued; `Err(true)` = would-block (tx ring
    /// full — ring 3 retries, `-EAGAIN`); `Err(false)` = not connected / wrong kind (`-ENOTCONN`).
    pub fn send(sock: impl Into<Sock>, data: &[u8]) -> Result<usize, bool> {
        let s: Sock = sock.into();
        let queued = {
            let mut g = STACK.lock();
            let stack = g.as_mut().ok_or(false)?;
            let handle = row(stack, s, Kind::Tcp).ok_or(false)?;
            let sock = stack.sockets.get_mut::<tcp::Socket>(handle);
            if !sock.may_send() {
                return Err(false);
            }
            match sock.send_slice(data) {
                Ok(0) => return Err(true),
                Ok(n) => n,
                Err(_) => return Err(false),
            }
        };
        kick();
        // ARMNET: flush until the segment left the queue (or was acked), bounded by the wall.
        let _ = pump_until(SEND_MS, |stack| {
            let Some(h) = row(stack, s, Kind::Tcp) else { return Some(()) };
            if stack.sockets.get_mut::<tcp::Socket>(h).send_queue() == 0 { Some(()) } else { None }
        });
        Ok(queued)
    }

    /// Non-blocking stream-recv on TCP socket `sid`.
    pub fn recv(sock: impl Into<Sock>, out: &mut [u8]) -> RecvOutcome {
        let s: Sock = sock.into();
        if STACK.lock().is_none() {
            return RecvOutcome::Gone;
        }
        // ARMNET: wall-bounded (RECV_MS), `STACK` released between polls; WouldBlock at the deadline.
        pump_until(RECV_MS, |stack| {
            let Some(handle) = row(stack, s, Kind::Tcp) else { return Some(RecvOutcome::Gone) };
            let sock = stack.sockets.get_mut::<tcp::Socket>(handle);
            match sock.recv_slice(out) {
                Ok(0) => {
                    if !sock.is_open() {
                        return Some(RecvOutcome::Eof);
                    }
                    None
                }
                Ok(n) => Some(RecvOutcome::Data(n)),
                Err(tcp::RecvError::Finished) => Some(RecvOutcome::Eof),
                Err(tcp::RecvError::InvalidState) => {
                    if !sock.is_open() { Some(RecvOutcome::Eof) } else { None }
                }
            }
        })
        .unwrap_or(RecvOutcome::WouldBlock)
    }

    // ── The QEMU `virt` fixture: the runtime proof that this surface works ────────────────────────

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
        let cached_before = neigh_lookup(gw);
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
                            match recv(sid, &mut r) {
                                RecvOutcome::Data(got) => {
                                    serial_println!(
                                        "{} sock tcp round-trip {}.{}.{}.{}:{} sent={} recv={} -> PASS ::",
                                        P6, server[0], server[1], server[2], server[3],
                                        crate::net_dns::DNS_PORT, n, got
                                    );
                                    ok = true;
                                }
                                RecvOutcome::Eof | RecvOutcome::Gone => serial_println!(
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

    // ── ARMNET (B346) M3: the census rollup and `tests netclock` ──────────────────────────────────

    /// Frames the persistent stack received (counted in the `Learn` observer, every inbound frame).
    static RX_FRAMES: AtomicU32 = AtomicU32::new(0);
    /// The census rollup's last print (`now_ms` scale).
    static CENSUS_LAST_MS: AtomicI64 = AtomicI64::new(0);
    const CENSUS_EVERY_MS: i64 = 5_000;

    /// `census start net6`: `:: NET6: polls= tx= rx= arp_reply= dhcp= nic= ::`, at most once per 5 s, from the
    /// poll site (so an idle stack prints nothing — there is nothing to roll up). Cumulative counters.
    fn census_tick(now: i64) {
        if !crate::census::on(crate::census::NET6) {
            return;
        }
        let last = CENSUS_LAST_MS.load(Ordering::Relaxed);
        if now - last < CENSUS_EVERY_MS
            || CENSUS_LAST_MS.compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed).is_err()
        {
            return;
        }
        let (tx, arp, dhcp) = super::tx_emission_counts();
        serial_println!(
            "{} polls={} tx={} rx={} arp_reply={} dhcp={} nic={} tx_drop_busy={} tx_drop_full={} ::",
            P6, polls(), tx, RX_FRAMES.load(Ordering::Relaxed), arp, dhcp, nic_name(), super::tx_drops().0, super::tx_drops().1
        );
    }

    /// `tests netclock` idle window and bounds — the x86 NETCLOCK numbers (polls <= 50/s, tx <= 5/s).
    const NETCLOCK_WINDOW_MS: i64 = 5_000;
    const NETCLOCK_POLLS_MAX: u64 = 50;
    const NETCLOCK_TX_MAX: u64 = 5;

    /// ARMNET M3 — `tests netclock` on aarch64: 5 s of idle on the persistent stack, driven by
    /// [`service_poll`] the way a main loop would (the shell holds the loop while it runs), counting what
    /// the stack does on its own. `:: NETCLOCK: polls_per_s=<n> tx_per_s=<n> nic=<name> rx_ok=<n> -> PASS|FAIL ::`.
    /// No NIC registered / no PHY link / no stack -> `-> SKIP reason=no-nic|no-link|no-stack`.
    pub fn netclock_selftest() {
        let skip = match nic() {
            None => Some("no-nic"),
            Some(n) if !(n.link_up)() => Some("no-link"),
            _ => None,
        };
        if skip.is_none() && !ensure(&mut STACK.lock()) {
            serial_println!(":: NETCLOCK: polls_per_s=0 tx_per_s=0 nic={} rx_ok=0 -> SKIP reason=no-stack ::", nic_name());
            return;
        }
        if let Some(why) = skip {
            serial_println!(":: NETCLOCK: polls_per_s=0 tx_per_s=0 nic={} rx_ok=0 -> SKIP reason={} ::", nic_name(), why);
            return;
        }
        let p0 = polls() as u64;
        let t0 = super::tx_emission_counts().0 as u64;
        let start = now_ms();
        while now_ms() - start < NETCLOCK_WINDOW_MS {
            service_poll();
            for _ in 0..256 {
                core::hint::spin_loop();
            }
        }
        let el = (now_ms() - start).max(1) as u64;
        let polls_ps = (polls() as u64 - p0) * 1000 / el;
        let tx_ps = (super::tx_emission_counts().0 as u64 - t0) * 1000 / el;
        let ok = polls_ps <= NETCLOCK_POLLS_MAX && tx_ps <= NETCLOCK_TX_MAX;
        serial_println!(
            ":: NETCLOCK: polls_per_s={} tx_per_s={} nic={} rx_ok={} -> {} ::",
            polls_ps, tx_ps, nic_name(), RX_FRAMES.load(Ordering::Relaxed), if ok { "PASS" } else { "FAIL" }
        );
    }

    // ── ARMRESOLVE (rmbp-ledger B560): the resolver SYS_RESOLVE binds, and the passive TCP half ──────

    /// Build a TCP socket over static buffer set `b`.
    ///
    /// SAFETY: the caller holds the `STACK` lock and has proven that buffer set `b` is borrowed by no
    /// live socket (`alloc_buf` just handed it out). The socket then OWNS the borrows until it is removed
    /// and `buf_used` is cleared, in `hang_up` or `closing_drop`.
    unsafe fn tcp_socket_on(b: usize) -> tcp::Socket<'static> {
        // SAFETY: the function's contract (buffer set `b` unborrowed, `STACK` held).
        let (rx, tx): (&'static mut [u8], &'static mut [u8]) = unsafe {
            (
                core::slice::from_raw_parts_mut(core::ptr::addr_of_mut!(TCP_RX_DATA[b]) as *mut u8, TCP_BUF),
                core::slice::from_raw_parts_mut(core::ptr::addr_of_mut!(TCP_TX_DATA[b]) as *mut u8, TCP_BUF),
            )
        };
        tcp::Socket::new(tcp::SocketBuffer::new(rx), tcp::SocketBuffer::new(tx))
    }

    /// What `SYS_RESOLVE` gets back from this lane: the NIC is dark (no adapter, PHY link down, or no
    /// lease and no gateway to ask), the resolver gave no A record, or the address.
    pub enum Lookup {
        Dark,
        /// No socket came free for it, so nothing was asked (`-EAGAIN`).
        Busy,
        NoAnswer,
        A([u8; 4]),
    }

    /// The QUIET lookup behind `SYS_RESOLVE` on aarch64 (netring3.rs): the same `dns_lookup` the `dns`
    /// verb drives, without the verb's witness line (ring 3 resolving a name is not a boot event; x86's
    /// `smolnet::resolve` is quiet too). Every socket failure and every non-answer is `NoAnswer`, the
    /// x86 shape (`-ENOENT`).
    pub fn lookup(host: &str) -> Lookup {
        match nic() {
            Some(n) if (n.link_up)() => {}
            _ => return Lookup::Dark,
        }
        match dns_lookup(host, resolver()) {
            DnsVerdict::NoResolver => Lookup::Dark,
            DnsVerdict::Resolved(a) => Lookup::A(a),
            DnsVerdict::NoSocket => Lookup::Busy,
            _ => Lookup::NoAnswer,
        }
    }

    /// The ring-3 poll model for a passive accept (x86 `smolnet::AcceptOutcome`'s shape).
    pub enum AcceptOutcome {
        /// A peer connected: the connection now lives in this fresh socket-id; the listener is re-armed.
        Connected(usize),
        /// Nothing yet.
        Pending,
        /// A peer is connected and there is no socket for it: the connection stays buffered on the listener.
        NoSocket(Refused),
        /// Not a listening TCP socket (never listened, closed, or UDP).
        NotListening,
    }

    /// One accept pass's wall budget. Short, like x86's `ACCEPT_E1000_MS`: ring 3 re-drives on `-EAGAIN`.
    const ACCEPT_MS: i64 = 20;

    /// Arm TCP socket `sid` as a passive LISTENER on `port`. No I/O.
    pub fn listen(sock: impl Into<Sock>, port: u16) -> Result<(), ()> {
        let s: Sock = sock.into();
        let sid = s.sid;
        if port == 0 {
            return Err(());
        }
        let mut g = STACK.lock();
        let stack = g.as_mut().ok_or(())?;
        let handle = row(stack, s, Kind::Tcp).ok_or(())?;
        stack.sockets.get_mut::<tcp::Socket>(handle).listen(port).map_err(|_| ())?;
        stack.listen_port[sid] = port;
        Ok(())
    }

    /// Non-blocking ACCEPT on listening socket `sid`: a bounded pump (`STACK` released between polls)
    /// chasing an inbound handshake; on ESTABLISHED the connection is PEELED into a fresh socket-id and
    /// the listener re-armed in place, so the listener's id and generation — and the caller's handle —
    /// survive any number of accepts (x86 SOCK-7's persistent listener).
    pub fn accept(sock: impl Into<Sock>) -> AcceptOutcome {
        let s: Sock = sock.into();
        let sid = s.sid;
        if listen_port_of(sid) == 0 {
            return AcceptOutcome::NotListening;
        }
        kick();
        pump_until(ACCEPT_MS, |stack| {
            let Some(handle) = row(stack, s, Kind::Tcp) else { return Some(AcceptOutcome::NotListening) };
            match stack.sockets.get_mut::<tcp::Socket>(handle).state() {
                tcp::State::Listen | tcp::State::SynReceived => None,
                tcp::State::Closed => Some(AcceptOutcome::NotListening),
                _ => Some(peel_and_rearm(stack, sid)),
            }
        })
        .unwrap_or(AcceptOutcome::Pending)
    }

    fn listen_port_of(sid: usize) -> u16 {
        let g = STACK.lock();
        match g.as_ref() {
            Some(stack) if sid < NSOCK => stack.listen_port[sid],
            _ => 0,
        }
    }

    /// Under the `STACK` lock: listener row `lsid` reached ESTABLISHED. Move that established socket to a
    /// FREE row `csid`, arm a fresh listener on the SAME port over a free buffer set into row `lsid`; each
    /// row's `buf_of` names the buffers its socket borrows. `csid`'s generation was bumped at its last close, so no stale handle names the new row.
    fn peel_and_rearm(stack: &mut Stack, lsid: usize) -> AcceptOutcome {
        let Some((estab, owner, Kind::Tcp)) = stack.reg[lsid] else { return AcceptOutcome::NotListening };
        let port = stack.listen_port[lsid];
        if port == 0 {
            return AcceptOutcome::NotListening;
        }
        let csid = match slot_for(stack, owner, false) {
            Ok(csid) => csid,
            Err(why) => return AcceptOutcome::NoSocket(why), // back-pressure: the connection stays on the listener row
        };
        let Some(b) = (if make_room(stack) { alloc_buf(stack) } else { None }) else {
            return AcceptOutcome::NoSocket(Refused::Machine);
        };
        // SAFETY: `alloc_buf` just handed out buffer set `b`; the `STACK` lock is held by our caller
        // (`pump_until`'s check runs under it).
        let mut fresh = unsafe { tcp_socket_on(b) };
        if fresh.listen(port).is_err() {
            stack.buf_used[b] = false;
            return AcceptOutcome::Pending; // dropped unadded: its buffer borrows end here
        }
        // `make_room` left a place, so `add` fits.
        let nh = stack.sockets.add(fresh);
        stack.reg[csid] = Some((estab, owner, Kind::Tcp));
        stack.reg[lsid] = Some((nh, owner, Kind::Tcp));
        stack.buf_of[csid] = stack.buf_of[lsid];
        stack.buf_of[lsid] = b;
        stack.listen_port[csid] = 0;
        AcceptOutcome::Connected(csid)
    }
}
