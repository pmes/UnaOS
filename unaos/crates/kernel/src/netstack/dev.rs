// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — kernel-by-ruling (R90; NATIVENET: the packets between a link and smoltcp; no policy)
//! What smoltcp sees as a card: packets in memory. No driver runs under the stack's lock.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use smoltcp::phy::{self, ChecksumCapabilities, DeviceCapabilities, Medium};
use smoltcp::time::Instant;

/// The machine itself: IP packets, as long as they can be.
const OWN_MTU: usize = 65_535;
/// An Ethernet frame without its checksum, which the card makes.
const WIRE_MTU: usize = 1_514;
/// Packets that wait to go out; smoltcp keeps what comes after them for a later turn.
const OUT_MAX: usize = 64;

pub struct Queue {
    pub rx: VecDeque<Vec<u8>>,
    pub tx: VecDeque<Vec<u8>>,
    /// Where a packet is written that there is no memory for: it is lost, as on a wire.
    lost: Vec<u8>,
    medium: Medium,
}

impl Queue {
    /// The link to the machine itself: what goes out comes in ([`turn`](Self::turn)).
    pub fn own() -> Queue {
        Queue { rx: VecDeque::new(), tx: VecDeque::new(), lost: alloc::vec![0; OWN_MTU], medium: Medium::Ip }
    }

    /// The card: the task moves what is in the queues (`wire.rs`).
    pub fn wire() -> Queue {
        Queue { rx: VecDeque::new(), tx: VecDeque::new(), lost: alloc::vec![0; WIRE_MTU], medium: Medium::Ethernet }
    }

    /// What went out on the link to the machine itself comes in.
    pub fn turn(&mut self) {
        self.rx.append(&mut self.tx);
    }
}

impl phy::Device for Queue {
    type RxToken<'a> = Rx;
    type TxToken<'a> = Tx<'a>;

    fn capabilities(&self) -> DeviceCapabilities {
        let mut c = DeviceCapabilities::default();
        c.medium = self.medium;
        match self.medium {
            Medium::Ethernet => c.max_transmission_unit = WIRE_MTU,
            _ => {
                c.max_transmission_unit = OWN_MTU;
                c.checksum = ChecksumCapabilities::ignored(); // memory to memory
            }
        }
        c
    }

    fn receive(&mut self, _: Instant) -> Option<(Rx, Tx<'_>)> {
        // An answer always has room: it is one packet for one that is gone.
        self.rx.pop_front().map(|p| (Rx(p), Tx(&mut self.tx, &mut self.lost)))
    }

    fn transmit(&mut self, _: Instant) -> Option<Tx<'_>> {
        (self.tx.len() < OUT_MAX).then_some(Tx(&mut self.tx, &mut self.lost))
    }
}

pub struct Rx(Vec<u8>);
impl phy::RxToken for Rx {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.0)
    }
}

pub struct Tx<'a>(&'a mut VecDeque<Vec<u8>>, &'a mut [u8]);
impl phy::TxToken for Tx<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        let mut p = Vec::new();
        if p.try_reserve_exact(len).is_err() || self.0.try_reserve(1).is_err() {
            return f(&mut self.1[..len]);
        }
        p.resize(len, 0);
        let r = f(&mut p);
        self.0.push_back(p);
        r
    }
}
