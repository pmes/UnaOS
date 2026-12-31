// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — kernel-by-ruling (R90, SR10339; NATIVENET: the address the network lends this machine; no policy, no store)
//! The machine's address on the network. One DHCP client for a link: smoltcp's on the card, or the USB driver's own, which
//! hands its lease over ([`given`]); on aarch64 the driver's bring-up settled it before the stack began ([`settled`]).
//!
//! smoltcp renews by itself, at the time the server named. A renewal is said, one that moved the address is applied, and a
//! lease that is lost takes the address away: a connect then answers at once that there is no way.

use alloc::string::String;
use core::net::Ipv4Addr;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};

use smoltcp::socket::dhcpv4;
use smoltcp::time::Duration;

use super::wire::Config;
use super::{kernel, now_ms, ring, with, Stack};

/// What the last lease said, for readers that may not wait: 0 is unknown.
static IP: AtomicU32 = AtomicU32::new(0);
static GATEWAY: AtomicU32 = AtomicU32::new(0);
static DNS: AtomicU32 = AtomicU32::new(0);
/// Seconds: the lease, and when to renew it (DHCP options 51, 58, 59).
static LEASE_S: AtomicU32 = AtomicU32::new(0);
static RENEW_S: AtomicU32 = AtomicU32::new(0);
static REBIND_S: AtomicU32 = AtomicU32::new(0);
/// Renewals so far, and those that moved something.
static RENEWS: AtomicU32 = AtomicU32::new(0);
static MOVED: AtomicU32 = AtomicU32::new(0);
/// Another client asks on this link: smoltcp's does not.
static OTHER: AtomicBool = AtomicBool::new(false);

fn read(a: &AtomicU32) -> Option<Ipv4Addr> {
    match a.load(Relaxed) {
        0 => None,
        ip => Some(ip.into()),
    }
}

/// The address, while there is one.
pub fn address() -> Option<Ipv4Addr> {
    read(&IP)
}

pub fn gateway() -> Option<Ipv4Addr> {
    read(&GATEWAY)
}

/// Whom to ask for names: who the lease named, else the router.
pub fn name_server() -> Option<Ipv4Addr> {
    read(&DNS).or_else(gateway)
}

pub fn seconds() -> Option<u32> {
    match LEASE_S.load(Relaxed) {
        0 => None,
        s => Some(s),
    }
}

pub fn renewals() -> (u32, u32) {
    (RENEWS.load(Relaxed), MOVED.load(Relaxed))
}

/// The lease, its T1 and its T2 of a DHCP payload, if that is an acknowledgement.
pub fn times_of(payload: &[u8]) -> Option<(Option<u32>, Option<u32>, Option<u32>)> {
    use smoltcp::wire::{DhcpMessageType, DhcpPacket, DhcpRepr};
    let p = DhcpPacket::new_checked(payload).ok()?;
    let r = DhcpRepr::parse(&p).ok()?;
    (r.message_type == DhcpMessageType::Ack).then_some((r.lease_duration, r.renew_duration, r.rebind_duration))
}

/// Milliseconds from the acknowledgement to the renewal, by smoltcp's own rule.
pub fn t1_ms(lease_s: Option<u32>, t1: u32, t2: u32, cap_ms: Option<u64>) -> u64 {
    /// smoltcp's lease when the server names none.
    const DEFAULT_S: u64 = 120;
    let lease = (lease_s.map_or(DEFAULT_S, u64::from) * 1000).min(cap_ms.unwrap_or(u64::MAX));
    let ms = |s: u32| (s != 0).then_some(u64::from(s) * 1000);
    match (ms(t1), ms(t2)) {
        (Some(r), Some(b)) if r < b && b < lease => r,
        (Some(r), None) if r < lease => r,
        (None, Some(b)) if b < lease => (lease / 2).min(b),
        _ => lease / 2,
    }
}

impl Stack {
    /// The machine has this address now.
    fn lease(&mut self, c: Option<Config>) {
        let Some(w) = &mut self.wire else { return };
        w.set(c);
        let bits = |ip: Option<Ipv4Addr>| ip.map_or(0, u32::from);
        IP.store(bits(c.map(|c| c.ip)), Relaxed);
        GATEWAY.store(bits(c.and_then(|c| c.gw)), Relaxed);
        DNS.store(bits(c.and_then(|c| c.dns)), Relaxed);
        self.rung = true;
    }

    /// Ask for an address, unless another client does.
    #[cfg(target_arch = "x86_64")]
    pub(super) fn ask_for_lease(&mut self) {
        let Some(w) = &mut self.wire else { return };
        if w.dhcp.is_none() && !OTHER.load(Acquire) {
            let mut s = dhcpv4::Socket::new();
            s.set_receive_packet_buffer(alloc::vec![0; 1_500].leak()); // once: the socket stays
            w.dhcp = Some(w.link.set.add(s));
        }
    }

    /// There is a card now.
    pub(super) fn first_lease(&mut self) {
        #[cfg(target_arch = "x86_64")]
        self.ask_for_lease();
        #[cfg(target_arch = "aarch64")]
        self.lease(settled());
    }

    /// The task's look at smoltcp's client.
    pub(super) fn lease_turn(&mut self) {
        let Some(w) = &mut self.wire else { return };
        let Some(h) = w.dhcp else { return };
        let had = w.config;
        let s = w.link.set.get_mut::<dhcpv4::Socket>(h);
        let cap = s.max_lease_duration().map(|d| d.total_millis());
        let new = match s.poll() {
            None => return,
            Some(dhcpv4::Event::Deconfigured) => None,
            Some(dhcpv4::Event::Configured(c)) => {
                if let Some((lease, t1, t2)) = c.packet.as_ref().and_then(|p| times_of(p.clone().into_inner())) {
                    if let Some(s) = lease {
                        LEASE_S.store(s, Relaxed);
                    }
                    RENEW_S.store(t1.unwrap_or(0), Relaxed);
                    REBIND_S.store(t2.unwrap_or(0), Relaxed);
                }
                Some(Config { ip: c.address.address(), prefix: c.address.prefix_len(), gw: c.router, dns: c.dns_servers.first().copied() })
            }
        };
        match (had, new) {
            (None, None) => {}
            (Some(_), None) => {
                self.lease(None);
                serial_println!("[net] dhcp lease lost");
            }
            (None, Some(c)) => {
                self.lease(new);
                said(&c);
            }
            (Some(was), Some(c)) => {
                if was != c {
                    self.lease(new);
                    MOVED.fetch_add(1, Relaxed);
                }
                RENEWS.fetch_add(1, Relaxed);
                let at = now_ms() + t1_ms(seconds(), RENEW_S.load(Relaxed), REBIND_S.load(Relaxed), cap);
                let lease = seconds().map_or_else(|| String::from("unread"), |s| alloc::format!("{}", s));
                if was == c {
                    serial_println!("[net] dhcp renewed lease={} ip=same t1_at={}", lease, at);
                } else {
                    serial_println!("[net] dhcp renewed lease={} ip=changed:{} t1_at={}", lease, c.ip, at);
                }
            }
        }
    }
}

/// What the driver's bring-up settled on (`net_phy.rs`).
#[cfg(all(target_arch = "aarch64", feature = "net6"))]
fn settled() -> Option<Config> {
    let c = crate::net_phy::settled_config()?;
    Some(Config { ip: c.ip.into(), prefix: c.prefix_len, gw: Some(c.gw.into()), dns: c.dns.map(Into::into) })
}
/// No driver of this build has a card for the stack.
#[cfg(all(target_arch = "aarch64", not(feature = "net6")))]
fn settled() -> Option<Config> {
    None
}

fn said(c: &Config) {
    crate::callout::post(b"system", b"Network connected", alloc::format!("Address {} (DHCP lease)", c.ip).as_bytes(), b"", 0, b"");
    match c.gw {
        Some(gw) => serial_println!(":: SOCK-5: smoltcp dhcpv4 lease {}/{} gw {} — witness OK ::", c.ip, c.prefix, gw),
        None => serial_println!(":: SOCK-5: smoltcp dhcpv4 lease {}/{} gw none — witness OK ::", c.ip, c.prefix),
    }
}

/// Another DHCP client serves this link: smoltcp's stops. True: it had begun.
pub fn other_client() -> bool {
    OTHER.store(true, Release);
    with(|s| match &mut s.wire {
        Some(w) => w.dhcp.take().map(|h| w.link.set.remove(h)).is_some(),
        None => false,
    })
}

/// The lease another client got, or what a driver's bring-up settled on. False: there is no card, or there is a lease.
pub fn given(c: Config) -> bool {
    super::begin();
    let took = with(|s| {
        let free = s.wire.as_ref().is_some_and(|w| w.config.is_none());
        if free {
            s.lease(Some(c));
        }
        free
    });
    if took {
        said(&c);
    }
    took
}

/// The link was made anew: ask again, as if for the first time. False: smoltcp's client does not run.
pub fn again() -> bool {
    let did = with(|s| dhcp(s).map(|d| d.reset()).is_some());
    ring();
    did
}

fn dhcp(s: &mut Stack) -> Option<&mut dhcpv4::Socket<'static>> {
    let w = s.wire.as_mut()?;
    Some(w.link.set.get_mut::<dhcpv4::Socket>(w.dhcp?))
}

/// Wait for an address, for at most `ms`.
pub fn wait(ms: u64) -> bool {
    kernel::until(ms, |s| s.wire.as_ref()?.config).is_some()
}

/// No lease is taken for longer than this; `None`: as long as the server says. False: smoltcp's client does not run.
pub fn cap(longest: Option<Duration>) -> bool {
    with(|s| dhcp(s).map(|d| d.set_max_lease_duration(longest)).is_some())
}
