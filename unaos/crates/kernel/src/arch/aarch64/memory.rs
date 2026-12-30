use unaos_boot_info::BootInfo;
#[cfg(not(feature = "tegra"))]
use unaos_boot_info::MemoryRegionKind;

pub fn init(boot_info: &'static mut BootInfo) {
    serial_println!(":: AARCH64 Memory Init ::");
    
    let regions = unsafe {
        core::slice::from_raw_parts(
            boot_info.memory_regions_addr as *const unaos_boot_info::MemoryRegion,
            boot_info.memory_regions_len,
        )
    };
    
    // ORIN-VUG-RAS: on tegra, place the heap CARVEOUT-AWARE. NVIDIA's UEFI reports firewall-protected
    // DRAM carveouts as ordinary Usable memory, so the naive "first Usable region ≥ HEAP_SIZE" pick
    // below can back the heap with protected DRAM — a cached store into it faults on writeback with an
    // SNOC RAS Uncorrectable "Carveout" abort that powers the cores off (the vug lockup). The tegra
    // selector excludes both the UEFI non-Usable regions AND the DTB /reserved-memory carveouts, prints
    // a HEAP-GUARD witness line, and fails closed if no clean window exists. Gated to tegra so every
    // other aarch64 target (virt, pi) keeps the original selection byte-for-byte.
    #[cfg(feature = "tegra")]
    {
        match super::mmu_tegra::select_heap_region(regions, boot_info.dtb_addr, boot_info.dtb_size) {
            Some((s, sz)) => unsafe { crate::allocator::init_heap_raw(s as *mut u8, sz) },
            None => panic!("tegra: no carveout-clear DRAM window for the kernel heap"),
        }
    }

    #[cfg(not(feature = "tegra"))]
    {
        let mut heap_start = 0;
        let mut heap_size = 0;

        // HEAPSIZE (LEDGER SR10720): the Pi's window comes from the frames pool's own list of what is free (the rule is
        // `frames::pick`). With no RAM figure there is no list, and the boot region below serves, as it always did.
        #[cfg(feature = "baremetal")]
        if let Some((s, l)) = crate::frames::heap_window() {
            heap_start = s;
            heap_size = l;
        }

        for region in regions {
            if heap_size > 0 {
                break;
            }
            if region.kind == MemoryRegionKind::Usable {
                let size = (region.page_count * 4096) as usize;
                if size >= crate::allocator::HEAP_SIZE {
                    heap_start = region.phys_start;
                    heap_size = crate::allocator::HEAP_SIZE;
                    break;
                }
            }
        }

        if heap_size > 0 {
            unsafe {
                crate::allocator::init_heap_raw(heap_start as *mut u8, heap_size);
            }
            crate::frames::heap_say("boot");
        } else {
            panic!("Failed to find usable memory for heap");
        }
    }
}

/// FOCUSARM64 (SR180): the caller's address-space slot, at the path x86 names it (`arch::memory::current_slot`) — `wm::focussteal::note_arm` reads it on both desktops. The body is `xwin`'s (TTBR0_EL1's ASID).
#[cfg(feature = "aarch64_el0")]
pub use super::xwin::current_slot;
// ═══════════════════════════════════════════════════════════════════════════════════════════════
// DMAONEBODY (rmbp-ledger B992) — THE KERNEL'S ONE DMA ALLOCATOR, AARCH64 HOOKS (tail-appended; was DMAALLOCXHCI B988's twin).
// ═══════════════════════════════════════════════════════════════════════════════════════════════
/// The allocator's ONE body is `crate::dma` (DMAONEBODY B992); re-exported here so every driver's `crate::arch::memory::dma::`
/// path names it unchanged on both arches. This file keeps only aarch64's two hooks.
pub use crate::dma;

/// `dma`'s bus address of `[va, va + len)`: `va` itself when the span lies inside the identity-mapped heap (`init` hands
/// the heap to `init_heap_raw` at its PHYSICAL start; tegra: the carveout-clear window's start), `None` otherwise. This
/// half has no page walk.
pub fn dma_bus(va: u64, len: usize) -> Option<u64> {
    let (lo, hi) = crate::allocator::heap_bounds();
    let end = va.checked_add(len as u64)?;
    if va >= lo as u64 && end <= hi as u64 { Some(va) } else { None }
}

/// `dma`'s settle on a fresh zeroed buffer: the BCM2711 PCIe and Tegra XUSB paths do not snoop the data cache, so the
/// zeros are cleaned and invalidated to the PoC here, the ONE place, before any device can see the buffer.
pub fn dma_settle(va: u64, len: usize) {
    super::cache::clean_invalidate_range(va as usize, len);
}

// BIGWIN: the surface region's doors, as `arch::x86_64::memory` names them. The bodies are `xwin`'s; without an EL0 layer
// no surface is ever mapped (`surf_room` 0 refuses the ask before a frame is taken).
#[cfg(feature = "aarch64_el0")]
pub use super::xwin::{surf_behind, surf_ensure, surf_map, surf_page_off, surf_room, surf_unmap, surf_va_free};
#[cfg(not(feature = "aarch64_el0"))]
pub use no_el0::*;
#[cfg(not(feature = "aarch64_el0"))]
mod no_el0 {
    pub fn surf_room(_s: usize) -> u64 { 0 }
    pub fn surf_map(_s: usize, _pa: u64, _pages: u64, _pt: usize) -> Option<(u16, u16)> { None }
    pub fn surf_unmap(_s: usize, _g: u16, _n: u16) -> (bool, u64, u32) { (true, 0, 0) }
    pub fn surf_va_free(_s: usize, _g: u16, _n: u16) {}
    pub fn surf_behind(_missing: u32, _g: u64) -> bool { false }
}
