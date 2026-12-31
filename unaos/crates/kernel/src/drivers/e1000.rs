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
// Intel 8254x / e1000e (QEMU `-device e1000e` = 82574L) network driver. Mirrors the
// xHCI/`drivers/block.rs` patterns: a global `NET_DEVICE` registry populated during PCI
// init, drained from the main loop via `service_net()`. DMA structures use the same "heap
// pointer == physical address" identity-map invariant the xHCI rings rely on (the heap is
// initialised directly at `region.phys_start`, and the kernel runs on UEFI's 1:1 page tables).
//
// Scope: PCI BAR map, software reset, MAC read (RAL/RAH, EEPROM fallback), RX + TX legacy-descriptor rings (DMA), promiscuous
// receive, link up. It moves frames; the protocols are the one stack's (`netstack/`), which reads the ring. The RX interrupt is
// an MSI (IDT vector 0x41) that wakes the CPU from `hlt`; the lock-free handler only ACKs + EOIs.
// (We use MSI rather than MSI-X because the e1000e keeps its MSI-X table in BAR3.)
//
// The x86 accessors at the end answer for every card: this one, else USB, else Wi-Fi.

use core::alloc::Layout;
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use crate::drivers::masklock::MaskedMutex;

use crate::drivers::pci::PciScanner;

// --- Register offsets (bytes from BAR0) ---
const REG_CTRL: u32 = 0x0000; // Device Control
const REG_STATUS: u32 = 0x0008; // Device Status
const REG_EERD: u32 = 0x0014; // EEPROM Read
const REG_ICR: u32 = 0x00C0; // Interrupt Cause Read (reading clears the causes)
const REG_IMS: u32 = 0x00D0; // Interrupt Mask Set
const REG_IMC: u32 = 0x00D8; // Interrupt Mask Clear
const REG_RCTL: u32 = 0x0100; // Receive Control
const REG_RDBAL: u32 = 0x2800; // RX Descriptor Base Low
const REG_RDBAH: u32 = 0x2804; // RX Descriptor Base High
const REG_RDLEN: u32 = 0x2808; // RX Descriptor Length (bytes)
const REG_RDH: u32 = 0x2810; // RX Descriptor Head
const REG_RDT: u32 = 0x2818; // RX Descriptor Tail
const REG_MTA: u32 = 0x5200; // Multicast Table Array (128 x u32)
const REG_RAL0: u32 = 0x5400; // Receive Address Low [0]
const REG_RAH0: u32 = 0x5404; // Receive Address High [0] (RA array has an 8-byte stride: RAL +0, RAH +4)
const REG_TCTL: u32 = 0x0400; // Transmit Control
const REG_TIPG: u32 = 0x0410; // Transmit Inter-Packet Gap
const REG_TDBAL: u32 = 0x3800; // TX Descriptor Base Low
const REG_TDBAH: u32 = 0x3804; // TX Descriptor Base High
const REG_TDLEN: u32 = 0x3808; // TX Descriptor Length (bytes)
const REG_TDH: u32 = 0x3810; // TX Descriptor Head
const REG_TDT: u32 = 0x3818; // TX Descriptor Tail

// --- CTRL bits ---
const CTRL_SLU: u32 = 1 << 6; // Set Link Up
const CTRL_ASDE: u32 = 1 << 5; // Auto-Speed Detection Enable
const CTRL_LRST: u32 = 1 << 3; // Link Reset
const CTRL_ILOS: u32 = 1 << 7; // Invert Loss-of-Signal
const CTRL_RST: u32 = 1 << 26; // Device Reset (self-clearing)
const CTRL_PHY_RST: u32 = 1 << 31; // PHY Reset

// --- STATUS bits ---
const STATUS_LU: u32 = 1 << 1; // Link Up

// --- RCTL bits ---
const RCTL_EN: u32 = 1 << 1; // Receiver Enable
const RCTL_UPE: u32 = 1 << 3; // Unicast Promiscuous Enable
const RCTL_MPE: u32 = 1 << 4; // Multicast Promiscuous Enable
const RCTL_BAM: u32 = 1 << 15; // Broadcast Accept Mode
const RCTL_SECRC: u32 = 1 << 26; // Strip Ethernet CRC
// Buffer size 2048 == RCTL.BSIZE bits[17:16]=00 with BSEX(25)=0 (the reset default).

// --- TCTL bits ---
const TCTL_EN: u32 = 1 << 1; // Transmit Enable
const TCTL_PSP: u32 = 1 << 3; // Pad Short Packets
const TCTL_CT_SHIFT: u32 = 4; // Collision Threshold
const TCTL_COLD_SHIFT: u32 = 12; // Collision Distance
// Standard IEEE 802.3 inter-packet-gap timing for the 82540 (IPGT=10, IPGR1, IPGR2).
const TIPG_DEFAULT: u32 = 0x0060_200A;

// --- TX descriptor cmd/status bits ---
const TX_CMD_EOP: u8 = 1 << 0; // End Of Packet
const TX_CMD_IFCS: u8 = 1 << 1; // Insert FCS (CRC)
const TX_CMD_RS: u8 = 1 << 3; // Report Status (sets DD when done)
const TX_STATUS_DD: u8 = 1 << 0; // Descriptor Done

// --- Interrupt cause/mask bits ---
const IMS_RXT0: u32 = 1 << 7; // Receiver Timer Interrupt (fires when a packet is received)

// --- EEPROM (EERD) bits, 82540EM layout ---
const EERD_START: u32 = 1 << 0;
const EERD_DONE: u32 = 1 << 4;

// --- RX descriptor status bits ---
const RX_STATUS_DD: u8 = 1 << 0; // Descriptor Done (hardware wrote it)

/// Number of RX descriptors. `NUM_RX * 16` must be a multiple of 128 (RDLEN
/// alignment): 32 * 16 = 512 satisfies this.
const NUM_RX: usize = 32;
/// Per-descriptor packet buffer size. 2048 matches RCTL.BSIZE=2048.
const RX_BUF_SIZE: usize = 2048;

/// Number of TX descriptors (`NUM_TX * 16` must be a 128-byte multiple: 8 * 16 = 128).
const NUM_TX: usize = 8;
/// Per-descriptor transmit buffer size (one full Ethernet frame fits).
const TX_BUF_SIZE: usize = 2048;

/// Legacy receive descriptor (16 bytes). Written by hardware via DMA, so every
/// access goes through `read_volatile`/`write_volatile` on whole-struct copies —
/// the struct is `packed`, so taking a reference to a field would be unaligned UB.
#[repr(C, packed)]
#[derive(Clone, Copy)]
struct RxDesc {
    addr: u64,     // physical address of the packet buffer
    length: u16,   // bytes written by hardware
    checksum: u16,
    status: u8,    // bit0 = DD, bit1 = EOP
    errors: u8,
    special: u16,
}

/// Legacy transmit descriptor (16 bytes). Like `RxDesc`, accessed only via
/// whole-struct volatile reads/writes (it is `packed`).
#[repr(C, packed)]
#[derive(Clone, Copy)]
struct TxDesc {
    addr: u64,   // physical address of the frame buffer
    length: u16, // frame length in bytes
    cso: u8,     // checksum offset
    cmd: u8,     // EOP | IFCS | RS ...
    status: u8,  // bit0 = DD once transmitted
    css: u8,     // checksum start
    special: u16,
}

/// NETDEVLOCK (LEDGER SR10339): the device itself — the registers, the two rings, the counters. Behind [`NET_DEVICE`], held
/// masked for ONE descriptor at a time: no wait for the device, no print, no protocol work.
pub struct Rings {
    mmio_base: usize,
    mac: [u8; 6],
    rx_ring: *mut RxDesc,
    rx_buffers: *mut u8,
    rx_cur: usize,
    rx_count: u64,
    tx_ring: *mut TxDesc,
    tx_buffers: *mut u8,
    tx_cur: usize,
    /// Frames posted on the ring.
    tx_count: u64,
}

// SAFETY: `Rings` owns raw DMA pointers; they are only ever used behind `NET_DEVICE`'s lock.
unsafe impl Send for Rings {}

impl Rings {
    #[inline]
    fn reg_read(&self, off: u32) -> u32 {
        unsafe { read_volatile((self.mmio_base + off as usize) as *const u32) }
    }

    #[inline]
    fn reg_write(&self, off: u32, val: u32) {
        unsafe { write_volatile((self.mmio_base + off as usize) as *mut u32, val) }
    }

    /// Read a 16-bit EEPROM word (used only as a MAC fallback).
    fn eeprom_read(&self, addr: u8) -> u16 {
        self.reg_write(REG_EERD, EERD_START | ((addr as u32) << 8));
        // Bounded poll — QEMU completes EEPROM reads immediately.
        for _ in 0..100_000 {
            let v = self.reg_read(REG_EERD);
            if v & EERD_DONE != 0 {
                return (v >> 16) as u16;
            }
            core::hint::spin_loop();
        }
        0
    }

    /// Read the station MAC. QEMU reloads RAR[0] from the configured address on
    /// reset, so RAL0/RAH0 are normally valid; fall back to EEPROM words 0..3 if not.
    fn read_mac(&self) -> [u8; 6] {
        let ral = self.reg_read(REG_RAL0);
        let rah = self.reg_read(REG_RAH0);
        let av = (rah & (1 << 31)) != 0;
        if av || ral != 0 || (rah & 0xFFFF) != 0 {
            return [
                ral as u8,
                (ral >> 8) as u8,
                (ral >> 16) as u8,
                (ral >> 24) as u8,
                rah as u8,
                (rah >> 8) as u8,
            ];
        }
        // EEPROM fallback: words 0,1,2 hold the 6 MAC bytes (little-endian per word).
        let mut mac = [0u8; 6];
        for word in 0..3 {
            let w = self.eeprom_read(word as u8);
            mac[word * 2] = w as u8;
            mac[word * 2 + 1] = (w >> 8) as u8;
        }
        mac
    }

    /// Allocate the RX descriptor ring + contiguous packet buffers and point each
    /// descriptor at its buffer. The `arch::memory::dma::ident` address doubles as the bus
    /// address (identity map), the one DMA allocator the xHCI rings use (DMAALLOCXHCI B988).
    fn alloc_rx(&mut self) {
        let ring_layout = Layout::from_size_align(NUM_RX * core::mem::size_of::<RxDesc>(), 4096).unwrap();
        let buf_layout = Layout::from_size_align(NUM_RX * RX_BUF_SIZE, 4096).unwrap();
        self.rx_ring = crate::arch::memory::dma::ident(ring_layout.size(), ring_layout.align()) as *mut RxDesc;
        self.rx_buffers = crate::arch::memory::dma::ident(buf_layout.size(), buf_layout.align()) as *mut u8;

        for i in 0..NUM_RX {
            let buf_phys = (self.rx_buffers as u64) + (i * RX_BUF_SIZE) as u64;
            let desc = RxDesc {
                addr: buf_phys,
                length: 0,
                checksum: 0,
                status: 0,
                errors: 0,
                special: 0,
            };
            unsafe { write_volatile(self.rx_ring.add(i), desc) };
        }
    }

    /// Allocate the TX descriptor ring + contiguous frame buffers. Descriptors start
    /// with DD set so the first `transmit()` doesn't block waiting on a stale slot.
    fn alloc_tx(&mut self) {
        let ring_layout = Layout::from_size_align(NUM_TX * core::mem::size_of::<TxDesc>(), 4096).unwrap();
        let buf_layout = Layout::from_size_align(NUM_TX * TX_BUF_SIZE, 4096).unwrap();
        self.tx_ring = crate::arch::memory::dma::ident(ring_layout.size(), ring_layout.align()) as *mut TxDesc;
        self.tx_buffers = crate::arch::memory::dma::ident(buf_layout.size(), buf_layout.align()) as *mut u8;

        for i in 0..NUM_TX {
            let desc = TxDesc {
                addr: 0,
                length: 0,
                cso: 0,
                cmd: 0,
                status: TX_STATUS_DD, // mark free
                css: 0,
                special: 0,
            };
            unsafe { write_volatile(self.tx_ring.add(i), desc) };
        }
    }

    /// Full software reset + RX bring-up. Returns once the receiver is enabled.
    fn reset_and_init(&mut self) {
        // Mask every interrupt source (Phase 1 is polled).
        self.reg_write(REG_IMC, 0xFFFF_FFFF);

        // Software reset; RST is self-clearing.
        let ctrl = self.reg_read(REG_CTRL);
        self.reg_write(REG_CTRL, ctrl | CTRL_RST);
        for _ in 0..1_000_000 {
            if self.reg_read(REG_CTRL) & CTRL_RST == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        // Re-mask interrupts (reset re-enables some) and drain any pending causes.
        self.reg_write(REG_IMC, 0xFFFF_FFFF);
        let _ = self.reg_read(REG_ICR);

        // Bring the link up; clear reset/loopback-ish control bits.
        let ctrl = self.reg_read(REG_CTRL);
        self.reg_write(
            REG_CTRL,
            (ctrl | CTRL_SLU | CTRL_ASDE) & !(CTRL_LRST | CTRL_PHY_RST | CTRL_ILOS),
        );

        // Clear the multicast table so stale entries can't reject frames.
        for i in 0..128u32 {
            self.reg_write(REG_MTA + i * 4, 0);
        }

        self.mac = self.read_mac();

        // Program the RX ring registers.
        self.alloc_rx();
        let ring_phys = self.rx_ring as u64;
        self.reg_write(REG_RDBAL, ring_phys as u32);
        self.reg_write(REG_RDBAH, (ring_phys >> 32) as u32);
        self.reg_write(REG_RDLEN, (NUM_RX * core::mem::size_of::<RxDesc>()) as u32);
        self.reg_write(REG_RDH, 0);
        self.reg_write(REG_RDT, (NUM_RX - 1) as u32);

        // Enable the receiver. Promiscuous (UPE|MPE) + broadcast during bring-up so
        // we observe everything on the wire; strip the Ethernet CRC.
        self.reg_write(
            REG_RCTL,
            RCTL_EN | RCTL_UPE | RCTL_MPE | RCTL_BAM | RCTL_SECRC,
        );

        // Program the TX ring and enable the transmitter.
        self.alloc_tx();
        let tring = self.tx_ring as u64;
        self.reg_write(REG_TDBAL, tring as u32);
        self.reg_write(REG_TDBAH, (tring >> 32) as u32);
        self.reg_write(REG_TDLEN, (NUM_TX * core::mem::size_of::<TxDesc>()) as u32);
        self.reg_write(REG_TDH, 0);
        self.reg_write(REG_TDT, 0);
        self.reg_write(REG_TIPG, TIPG_DEFAULT);
        // EN | PSP | CT=0x0F | COLD=0x40 (full-duplex collision distance).
        self.reg_write(
            REG_TCTL,
            TCTL_EN | TCTL_PSP | (0x0F << TCTL_CT_SHIFT) | (0x40 << TCTL_COLD_SHIFT),
        );
    }

    /// Is there room to post one more frame? One slot stays empty, so a full ring never reads as an empty one (TDT == TDH).
    fn tx_room(&self) -> bool {
        let free = |i: usize| unsafe { read_volatile(self.tx_ring.add(i % NUM_TX)) }.status & TX_STATUS_DD != 0;
        free(self.tx_cur) && free(self.tx_cur + 1)
    }

    /// Post one Ethernet frame: copy it into the next TX buffer, write its descriptor (EOP|IFCS|RS), bump the tail. `false` =
    /// no room, nothing written. Never waits for the device: the frame before may still be on its way out.
    fn tx_post(&mut self, frame: &[u8]) -> bool {
        if !self.tx_room() {
            return false;
        }
        let i = self.tx_cur;
        let len = frame.len().min(TX_BUF_SIZE);
        let buf = unsafe { self.tx_buffers.add(i * TX_BUF_SIZE) };
        unsafe { core::ptr::copy_nonoverlapping(frame.as_ptr(), buf, len) };

        let desc = TxDesc {
            addr: (self.tx_buffers as u64) + (i * TX_BUF_SIZE) as u64,
            length: len as u16,
            cso: 0,
            cmd: TX_CMD_EOP | TX_CMD_IFCS | TX_CMD_RS,
            status: 0,
            css: 0,
            special: 0,
        };
        unsafe { write_volatile(self.tx_ring.add(i), desc) };

        self.tx_cur = (self.tx_cur + 1) % NUM_TX;
        self.reg_write(REG_TDT, self.tx_cur as u32);
        self.tx_count += 1;
        true
    }

    fn link_up(&self) -> bool {
        self.reg_read(REG_STATUS) & STATUS_LU != 0
    }

    /// Unmask the receiver-timer interrupt (RXT0) so received packets raise the MSI.
    fn enable_rx_interrupt(&self) {
        let _ = self.reg_read(REG_ICR); // clear any stale causes first
        self.reg_write(REG_IMS, IMS_RXT0);
    }

    /// A received frame waits in the ring (the next descriptor's DD bit); nothing is consumed.
    fn rx_waiting(&self) -> bool {
        unsafe { read_volatile(self.rx_ring.add(self.rx_cur)) }.status & RX_STATUS_DD != 0
    }

    /// Pop one completed RX descriptor's raw Ethernet frame into `out` and recycle the descriptor back to hardware (clear
    /// DD, advance RDT — the standard 8254x head/tail protocol). The copied length, or `None` if the ring is empty.
    /// `length` is written by the device via DMA; clamped so a misbehaving NIC can never make an out-of-bounds slice.
    fn rx_frame_raw(&mut self, out: &mut [u8]) -> Option<usize> {
        let desc = unsafe { read_volatile(self.rx_ring.add(self.rx_cur)) };
        if desc.status & RX_STATUS_DD == 0 {
            return None;
        }
        let len = (desc.length as usize).min(RX_BUF_SIZE).min(out.len());
        unsafe {
            core::ptr::copy_nonoverlapping(
                self.rx_buffers.add(self.rx_cur * RX_BUF_SIZE),
                out.as_mut_ptr(),
                len,
            );
        }
        self.rx_count += 1;
        let mut d = desc;
        d.status = 0;
        unsafe { write_volatile(self.rx_ring.add(self.rx_cur), d) };
        let old = self.rx_cur;
        self.rx_cur = (self.rx_cur + 1) % NUM_RX;
        self.reg_write(REG_RDT, old as u32);
        Some(len)
    }
}

/// SOCK-1: pull one raw L2 frame for the smoltcp Device. Short-locks `NET_DEVICE` (the token-driven
/// smolnet poll must not hold the lock across a transmit, so each ring op locks independently).
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
pub fn raw_rx(out: &mut [u8]) -> Option<usize> {
    let r = NET_DEVICE.lock().as_mut().and_then(|n| n.rx_frame_raw(out)); #[cfg(feature = "usbnet")] let r = r.or_else(|| crate::drivers::xhci::usbnet::raw_rx(out)); #[cfg(feature = "wifi10")] let r = r.or_else(|| crate::wifi::data::raw_rx(out)); #[cfg(feature = "wifi")] let r = r.or_else(|| <crate::drivers::mt7925::MtRadio as crate::net_phy::RawNic>::rx_frame_raw(out)); r // MT7925S9 (zenbook-ledger Z46): then the MT7925 link (the firmware's header-translated frames), bound only when its hw_addr answered. WIFIDHCP (B831): then the kept Wi-Fi station (bound only when neither answered hw_addr). USBNET (SO56): with no e1000 the smoltcp Device reads the USB Ethernet link through this same accessor — the guard is dropped at the `;` before the fallback runs
}

/// SOCK-1: transmit one raw L2 frame from the smoltcp Device. Short-locks `NET_DEVICE`.
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
pub fn raw_tx(frame: &[u8]) {
    let here = NET_DEVICE.lock().as_mut().map(|n| n.tx_post(frame)); // no room = dropped and counted; `tx_room` was asked first
    if here == Some(false) { crate::net_phy::tx_drop_full(); }
    if here.is_none() { #[cfg(feature = "wifi10")] if crate::wifi::data::raw_tx(frame) { return; } #[cfg(feature = "wifi")] if crate::drivers::mt7925::bound() { <crate::drivers::mt7925::MtRadio as crate::net_phy::RawNic>::transmit(frame); return; } #[cfg(feature = "usbnet")] crate::drivers::xhci::usbnet::raw_tx(frame); } // MT7925S9 (zenbook-ledger Z46): the MT7925 link takes the frame when the stack was built on it (802.3 TXD on TX ring 0). WIFIDHCP (B831): the kept Wi-Fi station takes the frame when the stack was built on it. USBNET (SO56): no e1000 -> the frame is queued for the xHCI device-service pass; knob-off the else is empty and folds
}

/// `(MAC, the address its driver knows, link-up)` of the card there is. `None` if there is none.
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
pub fn hw_addr() -> Option<([u8; 6], [u8; 4], bool)> {
    let r = NET_DEVICE.lock().as_ref().map(|n| (n.mac, [0; 4], n.link_up())); #[cfg(feature = "usbnet")] let r = r.or_else(crate::drivers::xhci::usbnet::hw_addr); #[cfg(feature = "wifi10")] let r = r.or_else(crate::wifi::data::hw_addr); #[cfg(feature = "wifi")] let r = r.or_else(crate::drivers::mt7925::hw_addr); r // MT7925S9 (zenbook-ledger Z46): the MT7925 link answers after it (S5's MAC, link up once associated). WIFIDHCP (B831): the kept Wi-Fi station answers last (and is then the stack's link). USBNET (SO56): every smolnet verb and fixture keys on this triple, so the link answering here is what puts DHCP, ping, arp, dns and the ring-3 sockets on the dongle with no stack edit
}

/// Read-only snapshot of the NIC state for the shell.
#[derive(Clone, Copy)]
pub struct NetInfo {
    pub mac: [u8; 6],
    pub link_up: bool,
    pub rx_count: u64,
    pub tx_count: u64,
    pub irq_count: u64,
    pub mmio_base: usize,
}

/// The one registered network device (populated by [`init`]). NETDEVLOCK (SR10339): taken by the preemptible `usb-pump` task
/// AND by ring-3 socket calls, which run with interrupts masked. It was a plain lock held across whole polls, transmits and
/// shell verbs: `usb-pump` was switched out inside a hold, a receive on the same core spun for it masked, and the core was
/// dead. Now every hold is masked and one descriptor long.
pub static NET_DEVICE: MaskedMutex<Option<Rings>> = MaskedMutex::new(None);

/// MMIO base of the NIC, published for the lock-free MSI handler (which must not take the
/// NET_DEVICE lock). Set during [`init`]; 0 means no NIC / interrupts not wired.
static MMIO_BASE: AtomicUsize = AtomicUsize::new(0);

/// Count of NIC interrupts taken (RX MSI). Proves interrupt delivery; bumped from the handler.
pub static IRQ_COUNT: AtomicU64 = AtomicU64::new(0);

/// Lock-free MSI acknowledgement, called from the IDT vector 0x41 handler. Reads ICR (which
/// clears the e1000e's interrupt causes so it can raise again) and bumps the IRQ counter. Must
/// not touch NET_DEVICE — frame processing happens in the polled `service_net`.
pub fn interrupt_ack() {
    let base = MMIO_BASE.load(Ordering::Acquire);
    if base != 0 {
        unsafe {
            let _ = read_volatile((base + REG_ICR as usize) as *const u32);
        }
        IRQ_COUNT.fetch_add(1, Ordering::Relaxed);
    }
}

/// Probe + bring up an Intel 8254x NIC at the given PCI address. Called from the
/// (x86_64) PCI init after the BAR has been located.
pub fn init(bus: u8, slot: u8, func: u8) {
    PciScanner::enable_bus_master(bus, slot, func);
    let bar = PciScanner::get_bar_address(bus, slot, func);
    serial_println!("[e1000] BAR0 = {:#x}; enabling bus master + bringing up RX/TX", bar);

    let mut dev = Rings {
        mmio_base: bar as usize,
        mac: [0; 6],
        rx_ring: core::ptr::null_mut(),
        rx_buffers: core::ptr::null_mut(),
        rx_cur: 0,
        rx_count: 0,
        tx_ring: core::ptr::null_mut(),
        tx_buffers: core::ptr::null_mut(),
        tx_cur: 0,
        tx_count: 0,
    };
    dev.reset_and_init();
    serial_println!(
        "[e1000] up: MAC={} link={} (RX {} / TX {} desc, promiscuous)",
        fmt_mac(&dev.mac),
        if dev.link_up() { "UP" } else { "DOWN" },
        NUM_RX, NUM_TX
    );

    // Publish the MMIO base so the lock-free MSI handler can read/clear ICR. Interrupts
    // themselves are wired by `enable_interrupts`, called from the arch-specific PCI init.
    MMIO_BASE.store(dev.mmio_base, Ordering::Release);
    *NET_DEVICE.lock() = Some(dev);
}

/// Wire the NIC's RX interrupt: enable MSI (delivering `vector` to `msg_addr` — the interrupt
/// controller) then unmask the receiver interrupt. Arch-neutral: the caller supplies the
/// arch-specific message address (on x86, the local APIC) and IDT vector, so this module never
/// references the APIC/IDT directly. Returns true if MSI was enabled (else the NIC stays polled).
pub fn enable_interrupts(bus: u8, slot: u8, func: u8, msg_addr: u32, vector: u32) -> bool {
    let ok = PciScanner::enable_msi(bus, slot, func, msg_addr, vector);
    if ok {
        if let Some(nic) = NET_DEVICE.lock().as_ref() {
            nic.enable_rx_interrupt();
        }
    }
    serial_println!(
        "[e1000] RX interrupt (MSI vector {:#x}): {}",
        vector,
        if ok { "enabled" } else { "unavailable (polled only)" }
    );
    ok
}

/// Main-loop hook: the stack hears of what the card received. NOTHING here may wait for a reply: this pass is the `usb-pump`
/// loop, which also feeds the sound output and reads the keys (LADDERPUMP, SR10339).
pub fn service_net() {
    if !crate::boot::services_gate("net") {
        return; // INSTALLBARE (R86): no network under the setter / the login screen
    }
    #[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
    crate::smolnet::service_poll();
}

/// Snapshot of the current NIC state, if any (used by the `ifconfig` shell command).
pub fn info() -> Option<NetInfo> {
    NET_DEVICE.lock().as_ref().map(|n| NetInfo {
        mac: n.mac,
        link_up: n.link_up(),
        rx_count: n.rx_count,
        tx_count: n.tx_count,
        irq_count: IRQ_COUNT.load(Ordering::Relaxed),
        mmio_base: n.mmio_base,
    })
}

/// Format a MAC address as `xx:xx:xx:xx:xx:xx`.
pub fn fmt_mac(mac: &[u8; 6]) -> alloc::string::String {
    alloc::format!(
        "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
    )
}

/// Format an IPv4 address as `a.b.c.d`.
pub fn fmt_ip(ip: &[u8; 4]) -> alloc::string::String {
    alloc::format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])
}

/// SNTPDRV M3: is an e1000 registered (vs. only a USB Ethernet link answering `hw_addr`)? Names the
/// `link=` of the `:: SNTP:` witness; takes the `NET_DEVICE` lock briefly, never across a call out.
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
pub fn nic_present() -> bool {
    NET_DEVICE.lock().is_some()
}

/// NETCLOCK (B335): is a received frame waiting in the RX ring? Reads the next descriptor's DD bit only —
/// nothing is consumed (the smolnet poll gate asks this before deciding to poll). `false` with no e1000.
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
pub fn rx_ready() -> bool {
    NET_DEVICE.lock().as_ref().is_some_and(|n| n.rx_waiting())
}

/// Is a frame waiting in the card there is? The USB link's controller gets a paced pass first.
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
pub fn frame_waits() -> bool {
    if rx_ready() {
        return true;
    }
    #[cfg(feature = "usbnet")]
    if crate::drivers::xhci::usbnet::rx_ready(true) {
        return true;
    }
    #[cfg(feature = "wifi10")]
    if crate::wifi::data::rx_ready() {
        return true;
    }
    #[cfg(feature = "wifi")]
    if crate::drivers::mt7925::rx_pending() {
        return true;
    }
    false
}

/// Has the card there is room for one more frame? The order is [`raw_tx`]'s.
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
pub fn frame_fits() -> bool {
    if let Some(room) = tx_room() {
        return room;
    }
    #[cfg(feature = "wifi10")]
    if crate::wifi::data::bound() {
        return crate::wifi::data::tx_ready();
    }
    #[cfg(feature = "wifi")]
    if crate::drivers::mt7925::bound() {
        return crate::drivers::mt7925::tx_room();
    }
    #[cfg(feature = "usbnet")]
    return crate::drivers::xhci::usbnet::tx_room();
    #[cfg(not(feature = "usbnet"))]
    true
}

/// NETDEVLOCK (SR10339): room for one more frame on the TX ring now; `None` with no e1000. The post no longer waits for the
/// frame to leave, so a full ring is answered as back-pressure and smoltcp keeps the packet for a later poll.
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
pub fn tx_room() -> Option<bool> {
    NET_DEVICE.lock().as_ref().map(|n| n.tx_room())
}

/// INPUTSTALL2 M3 (rmbp-ledger B388): the smoltcp boot ladder (SOCK-1/2/3/6, SOCK-8) for a boot with NO e1000
/// (the metal: the USB dongle), driven from the `net-tick` task instead of `service_net`; since LADDERPUMP on every link. Flight 24 card 3:
/// the ladder's `pump_until` spins (`SOCK-2` 12:38:52 … `SOCK-3 … REFUSED` 12:39:08) ran inside the
/// `usb-pump` loop and held its HID step for 16 s after login (`hid_gap_ms=16016`). On an e1000
/// each rung is its own one-shot latch, so the call is idempotent per tick. R80: the ladder is a test and belongs in `tests`; this
/// only takes it off the input path.
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
pub fn witness_ladder() {
    static SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if !crate::boot::services_gate("net") {
        return;
    }
    crate::smolnet::link_selftest();
    if !ladder_armed() {
        return;
    }
    if !SAID.swap(true, core::sync::atomic::Ordering::Relaxed) {
        serial_println!("[net] ladder on=net-tick (INPUTSTALL2: the SOCK witnesses never run inside the usb-pump loop)");
    }
    crate::smolnet::witness_tick();
    crate::smolnet::witness_tick2();
    crate::smolnet::witness_tick3();
    crate::smolnet::witness_tick6();
    // SOCK-6 waits for a peer to call: on an e1000 it listens for one second of each pass, or the call would rarely meet it.
    let end = crate::clock::stack_ms() + 1_000;
    while nic_present() && crate::smolnet::witness6_open() && crate::clock::stack_ms() < end {
        crate::smolnet::witness_tick6();
    }
    crate::smolnet::witness_tick_dns();
    crate::smolnet::link_probes();
}

/// INPUTSTALL2 M4 (rmbp-ledger B388, R80 — the seat's ruling): the SOCK ladder is a TEST, so it never runs at
/// boot. `tests sock` arms it; the next net pass then runs it on the `net-tick` task ([`witness_ladder`]). Each rung keeps
/// its own one-shot latch. The lease (`SOCK-5`) is the stack's service, not a rung, and is untouched.
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
static LADDER_ARMED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// INPUTSTALL2 M4: has `tests sock` armed the ladder?
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
pub fn ladder_armed() -> bool {
    LADDER_ARMED.load(core::sync::atomic::Ordering::Acquire)
}

/// INPUTSTALL2 M4: `tests sock` — arm the SOCK ladder (SOCK-1/2/3/6/8) for the next net pass.
#[cfg(all(feature = "smolnet", target_arch = "x86_64"))]
pub fn sock_selftest() {
    LADDER_ARMED.store(true, core::sync::atomic::Ordering::Release);
    serial_println!(
        "[tests] sock armed path=net-tick (INPUTSTALL2/R80: the SOCK ladder runs only when typed; its lines follow within a minute)"
    );
}
