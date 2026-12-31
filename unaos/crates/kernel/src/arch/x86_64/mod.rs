#[macro_use]
pub mod serial;
pub mod gdt;
pub mod interrupts;
pub mod apic;
pub mod acpi;
pub mod acpi_power;
pub mod percpu;
pub mod smp;
pub mod umem; pub mod sched; pub mod stackguard; pub mod clockcore; // CLOCKCORE (B397): the TSC global clock + named masked sections. SMALLFIX M6 (STACKGUARD, B380): the unmapped guard page under every kernel task stack
pub mod syscall;
pub mod pci;
pub mod memory;
/// WINX-2: the x86_64 ring-3 ELF64 loader (validation + `PT_LOAD` mapping with per-segment W^X).
pub mod elf;

pub fn init() {
    // BPACE HPACE-1: `core-init d=` is the interval from the WC retype to here — on the current
    // ordering that is the `WRITER` seed and its one line; if `set_framebuffer_wc` is ever hoisted
    // ABOVE `fbcon::init` in `kernel_main`, the console's full-surface clear lands in this bucket
    // instead of in `fb-wc`. Which bucket carries the big number therefore SAYS which ordering the
    // build has, without anyone having to read the source. See bootpace.md §11.
    crate::bootpace::record("core-init");
    gdt::init();
    interrupts::init_idt();
    // Pure local-APIC system: silence the legacy 8259 PIC, then software-enable the local
    // APIC (timer heartbeat + spurious vector; LINT0 masked, LINT1=NMI) before enabling
    // interrupts. Input is USB-HID via the xHCI MSI-X path — no PS/2, no PIT, no I/O APIC.
    interrupts::disable_legacy_pic();
    apic::init();
    // Per-CPU data for the BSP (logical CPU 0). Must precede `sti` so the timer/IPI handlers
    // can resolve `this_cpu()` via the GS base.
    percpu::init_cpu(0, apic::apic_id_u32());
    // U1a: SYSCALL/SYSRET MSRs + NX/SMEP for the BSP. After gdt (STAR needs the selectors) and
    // percpu (GS base + KERNEL_GS_BASE); before `sti`.
    syscall::init();
    // WXN-x86 M1: the PDPT-level NX sweep — the first NX bit this kernel puts in its own map. Sits
    // HERE, and only here: after `syscall::init` because with EFER.NXE clear bit 63 is a RESERVED
    // bit (setting it would fault the next translation of ANY kind, not just a fetch), and before
    // `wx_audit_report` so the existing WXAUDIT census line IS the success signature rather than a
    // stale "before" a reader has to reconcile with a second one. Before `wx_probe_report` too, so
    // the WXPROBE `map:` lines are a post-sweep readback whose `e=` fields must be bit-identical to
    // the pre-sweep capture (no leaf is written) while their folded `fx=` fields flip to 0 outside
    // the spared GiBs (the parents did change). Needs no allocator — a PDPT-level sweep creates no
    // tables — which is what lets it run this early, and interrupts are still masked.
    memory::wxn_pdpt_sweep();
    // WXAUDIT: audit the live map now that EFER.NXE and CR4.SMEP are set — before this point an NX
    // bit in a PTE means nothing to the hardware, so an audit here would be reporting on a protection
    // that is not yet armed. Read-only walk; publishes the negative control and the map's W^X census.
    memory::wx_audit_report();
    // WXPROBE: the read-only reconnaissance the WXN-x86 split is designed from — leaf level and raw
    // bits at the six addresses the split must classify, the control registers that decide its flush
    // and its NX semantics, and the kernel's own PT_LOAD layout via `__ehdr_start`. Sits here rather
    // than anywhere else for the same reason the audit does (EFER.NXE/CR4.SMEP are armed, the heap
    // is not yet created, interrupts are still masked) and directly after it so the census and the
    // specific addresses land adjacent in one capture. Writes nothing.
    memory::wx_probe_report();
    // PFWIRE self-test (feature `pfwire_selftest`, `UNAOS_PFWIRE_SELFTEST=1`) — proves the CPL-0
    // fault handlers drain their diagnostics to serial. It deliberately faults and HALTS the boot, so
    // it fires here, still IF=0 with the IDT installed (the M3b fault window), and default-off it
    // vanishes entirely. It diverges, so `sti` below is cfg'd out under it (never reached, no
    // unreachable-code warning). See `serial::pfwire_selftest`.
    #[cfg(feature = "pfwire_selftest")]
    serial::pfwire_selftest();
    #[cfg(not(feature = "pfwire_selftest"))]
    x86_64::instructions::interrupts::enable();
}

pub fn hlt_loop() -> ! {
    loop {
        x86_64::instructions::hlt(); // a deliberate stop: never the IF-aware `hlt` below
    }
}

/// NETHANG (B327 re-aim, boot 20): the WAIT-LOOP yield. With IF set this is `hlt` exactly as before:
/// sleep until the next interrupt (the 1 kHz APIC tick at worst: a core running a task keeps it under `tickless`, B765).
/// With IF CLEAR, `hlt` wakes only on NMI/SMI/INIT, so a wait loop that yields this way NEVER comes back to check its deadline. That is
/// what froze boot 20: `SYS_RESOLVE` runs IF-masked (SFMASK), the smolnet pump's `usbnet::raw_tx`
/// took the xHCI loan and waited in `pump_until_ftdi_done`, and the first empty event-ring pass hit
/// `hlt` with IF=0. That core stopped for good holding the xHCI loan (so the FTDI console, the wire,
/// went dark) and smolnet's `STACK` lock. With IF clear this now does one `pause` and returns, so every
/// `loop { …; crate::hlt(); if elapsed >= budget { … } }` stays bounded by its TSC deadline. Counted:
/// `masked_hlt_count()` is on the `tests nethang` witness.
pub fn hlt() {
    if x86_64::instructions::interrupts::are_enabled() {
        x86_64::instructions::hlt();
    } else {
        MASKED_HLT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        core::hint::spin_loop();
    }
}

static MASKED_HLT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// NETHANG: how many `hlt()` yields were taken with IF clear and turned into a `pause`.
pub fn masked_hlt_count() -> u64 {
    MASKED_HLT.load(core::sync::atomic::Ordering::Relaxed)
}

/// Counterpart to aarch64's framebuffer cache-clean (`DC CVAC` + `DSB`). VPERF-WC made the x86
/// framebuffer mapping Write-Combining (`memory::set_framebuffer_wc`), so CPU stores to it now
/// buffer in the WC combining buffers and drain only on a store fence / serializing event /
/// buffer pressure (SDM Vol. 3A §11.3.1). A streaming console self-evicts under pressure, but the
/// LAST partial WC buffer before the CPU idles has no eviction trigger — e.g. the tail of the
/// panic screen ahead of `hlt_loop()` — so every present point must drain explicitly. `SFENCE` is
/// exactly that drain: it forces all prior WC stores globally visible. This rides the same seam
/// the Pi's cache-clean uses (`FrameBuffer::flush_range`/`flush_all`, called by fbcon's
/// per-print `flush_dirty`, the panic path's `flush_all`, and `Screen`'s per-frame present), so
/// every existing flush call site is a real drain point. Range-independent (SFENCE drains all WC
/// buffers); negligible cost next to the blit it follows.
#[inline]
pub fn flush_framebuffer_range(_addr: usize, _len: usize) {
    // SAFETY: SFENCE has no preconditions; it only orders/drains stores.
    unsafe { core::arch::asm!("sfence", options(nostack, preserves_flags)) };
}

/// Monotonic tick counter since boot (the local-APIC timer heartbeat). Arch-neutral entry
/// point used by drivers and the scheduler for coarse timing (e.g. TCP retransmission RTO,
/// `sleep_ticks`). Once the timer is calibrated against the ACPI PM timer (see `apic::calibrate`)
/// the tick runs at a real 1 kHz — i.e. one tick per millisecond — on any machine; before
/// calibration it is steady but uncalibrated (~0.8 ms/tick under QEMU).
pub fn ticks() -> u64 {
    apic::ticks()
}

/// Milliseconds since boot. The calibrated APIC tick is 1 kHz, so this is the tick count directly;
/// before calibration it degrades to the raw (~1 ms) tick count. Arch-neutral (mirrors aarch64).
#[inline]
pub fn ms() -> u64 {
    apic::ticks()
}

/// Nanoseconds since boot (SYS_QUERY_NUM).
pub fn boot_ns() -> u64 {
    clockcore::ns()
}

/// NATIVETHREADS (`progstat`): the clock the time of programs is counted on, on one timeline for all cores, and its ticks in
/// nanoseconds.
pub fn run_clock() -> u64 {
    clockcore::tsc_global()
}
pub fn run_ns(ticks: u64) -> u64 {
    (ticks as u128 * 1_000_000_000 / apic::tsc_hz().max(1) as u128) as u64
}
pub const CORES_MAX: usize = gdt::MAX_CPUS;
/// The slot of a program's row: the same number here.
pub fn row_slot(row: usize) -> usize {
    row
}
/// The other way; `None` for no slot.
pub fn slot_row(slot: usize) -> Option<usize> {
    (slot != crate::usermem::SLOT_NONE).then(|| slot)
}

/// Convert a millisecond duration to local-APIC timer ticks for `sched::sleep_ms`. The heartbeat is
/// calibrated to `apic::TICK_HZ` (1000 Hz), so one tick is one millisecond and this is `ms *
/// TICK_HZ / 1000`. Deriving it from `TICK_HZ` (rather than returning `ms` outright) keeps the
/// conversion honest if the tick rate is ever retuned, and localises the ms<->tick relationship to
/// one place. Before calibration the tick is ~0.8 ms under QEMU, so a `sleep_ms` runs proportionally
/// short — the same graceful degradation `ms()`/`ticks()` already carry. (x86-only, alongside the
/// scheduler it serves; aarch64 has no scheduler yet.)
#[inline]
pub fn ms_to_ticks(ms: u64) -> u64 {
    ms.saturating_mul(apic::TICK_HZ) / 1000
}

/// Free-running CPU cycle counter (rdtsc). Invariant on Nehalem and later (incl. the Ivy Bridge
/// MacBookPro10,1): a constant rate across P-/C-/T-states, and — unlike `ticks()` — it advances
/// regardless of EFLAGS.IF or whether the APIC-timer ISR runs. `apic::calibrate` measures its
/// absolute rate against the ACPI PM timer (there is no CPUID leaf 0x15/0x16 before Skylake); use
/// `hw_wait_budget()` for a wall-clock deadline in these units.
#[inline]
pub fn now_cycles() -> u64 {
    // SAFETY: RDTSC has no preconditions at ring 0; it is gated only by CR4.TSD (a ring-3
    // restriction we never set), never by the interrupt flag.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// Wall-clock seconds a hardware busy-wait may burn before it is treated as wedged.
const HW_WAIT_SECONDS: u64 = 2;

/// Fixed fallback busy-wait budget in `now_cycles()` (rdtsc) units, used before/without calibration.
/// 2.5e9 cycles ≈ [0.5 s, 2.5 s] across 1–5 GHz parts (~1.1 s at a 2.3 GHz Ivy Bridge base) and
/// ≈2.5 s under QEMU/TCG: long enough that a healthy controller's µs-scale handshakes never trip
/// it, short enough that a wedged status bit fails fast instead of looking frozen on a serial-less
/// laptop.
pub const HW_WAIT_BUDGET: u64 = 2_500_000_000;

/// Busy-wait budget in `now_cycles()` (rdtsc) units. Once the TSC is calibrated this is an honest
/// wall-clock `HW_WAIT_SECONDS` (`tsc_hz * seconds`); before calibration (or if it failed / no PM
/// timer) it falls back to the fixed `HW_WAIT_BUDGET` guess. Callers pass this to `wait_until`.
#[inline]
pub fn hw_wait_budget() -> u64 {
    let hz = apic::tsc_hz();
    if hz != 0 {
        hz.saturating_mul(HW_WAIT_SECONDS)
    } else {
        HW_WAIT_BUDGET
    }
}

/// WEDGE-7 — the RAII form of [`without_interrupts`], for spans that cannot be expressed as a
/// closure. Twin of the aarch64 `IrqMask`; same save/restore semantics, so an inner guard restores
/// to "still masked" rather than unconditionally re-enabling. Needed because `video/wm.rs` compiles
/// on both arches and must hold the mask exactly as long as a lock guard whose scope the caller
/// owns (see `video::wm::table`).
pub struct IrqMask {
    /// Whether interrupts were enabled at `new()` — i.e. whether this guard owns the OUTERMOST
    /// transition and must re-enable (and, under `rtwit`, time) on drop.
    was_enabled: bool, clk: (u64, u32), site: &'static core::panic::Location<'static>, // CLOCKCORE (B397): the outermost mask's (t0, cpu) token and its call site
    /// R0 / rtwit — TSC at the enabled→disabled transition, for the interrupt-mask span. Only present
    /// when the ruler is armed; the struct is otherwise byte-identical to the old `IrqMask(bool)`.
    #[cfg(feature = "rtwit")]
    t0: u64,
}

/// WEDGE-8 (F3): true when interrupts are masked on this core (`RFLAGS.IF` clear). Twin of the
/// aarch64 `irqs_masked`; the block layer uses it to refuse a masked wait on the xHCI loan.
#[inline]
pub fn irqs_masked() -> bool {
    !x86_64::instructions::interrupts::are_enabled()
}

impl IrqMask {
    #[inline] #[track_caller]
    pub fn new() -> Self {
        let was_enabled = x86_64::instructions::interrupts::are_enabled(); let site = core::panic::Location::caller();
        x86_64::instructions::interrupts::disable(); let clk = if was_enabled { clockcore::mask_enter(site) } else { (0, 0) };
        IrqMask {
            was_enabled, clk, site,
            // R0 / rtwit — stamp the transition only when WE are the outermost mask (interrupts were
            // enabled); a nested mask reads `was_enabled == false` and its span is not timed.
            #[cfg(feature = "rtwit")]
            t0: now_cycles(),
        }
    }
}

impl Default for IrqMask {
    #[inline] #[track_caller]
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for IrqMask {
    #[inline]
    fn drop(&mut self) {
        if self.was_enabled {
            // R0 / rtwit — fold the outermost mask span before re-enabling. Only the guard that
            // masked from an enabled state times anything; nested guards restore to "still masked".
            #[cfg(feature = "rtwit")]
            crate::rtwit::note_mask_span(now_cycles().wrapping_sub(self.t0));
            clockcore::mask_exit(self.clk, self.site); x86_64::instructions::interrupts::enable();
        }
    }
}

#[track_caller] pub fn without_interrupts<F, R>(f: F) -> R
where
    F: FnOnce() -> R,
{
    // R0 / rtwit — MAX interrupt-mask span. Rather than reimplement mask/run/restore (which would
    // drop the crate's UNWIND-SAFE restore — a panic in `f` must not leave IF masked), the timed
    // path reuses `IrqMask`: its `new()` masks and stamps the outermost transition, its `Drop`
    // re-enables AND folds the span, and both happen via RAII so an unwinding `f` still restores and
    // still times. Nesting-aware for free (a nested `IrqMask` finds IF already clear and times
    // nothing). The knob-off path is the plain crate delegation, so a shipped boot is byte-identical.
    #[cfg(feature = "rtwit")]
    {
        let _timed = IrqMask::new();
        f()
    }
    #[cfg(not(feature = "rtwit"))]
    {
        let _named = IrqMask::new(); f() // CLOCKCORE (B397): the same mask/run/restore as the crate's, through `IrqMask` so the outermost span is timed and its call site named
    }
}

/// [`flush_framebuffer_range`]'s STRIDED twin, for a damage-tracked present that wants to drain a
/// RECT rather than the full-width scanlines it sits in. On x86 the two are the same instruction:
/// the drain is `SFENCE`, which is range-INDEPENDENT (it flushes every pending WC store, wherever
/// it was written), so the rect geometry is nothing this arch can act on and every argument is
/// ignored. The parameters exist because the CALLER's question — "make these rows visible to the
/// scan-out" — is arch-neutral; only the answer is not.
///
/// Appended at the file tail for the reason its aarch64 twin states.
#[inline]
pub fn flush_framebuffer_rows(_addr: usize, _row_len: usize, _rows: usize, _stride: usize) {
    // SAFETY: SFENCE has no preconditions; it only orders/drains stores.
    unsafe { core::arch::asm!("sfence", options(nostack, preserves_flags)) };
}

/// BEAM — the scan-out's current raster line and the frame's line count, when this platform can
/// read one. Kepler with `beam` armed (BEAMX86, rmbp A5): `kepler_display::scanout_beam`, which
/// answers `Some` only after `kepler_display::beam_probe` ARMED a head at boot — the head of the
/// `HEAD_STAT` bank whose `VERT` word (`vline[15:0]`, `vblank_count[31:16]`, g80_pdisplay.xml:647)
/// was OBSERVED to climb and to wrap, with `vtotal` SAMPLED as `max(vline) + 1` — and `None` for the
/// whole boot otherwise. Every other x86 build answers `None`: the UEFI GOP publishes no raster
/// position this kernel reads, and QEMU's q35 has no Kepler, so the probe cannot run there.
/// `video::beam` folds to a no-op on `None`, so those present paths are byte-for-byte what they
/// were. The signature is the arch-neutral question ("where is the beam"); only the answer is
/// per-arch, which is why it lives here and not behind a `target_arch` gate in `video/`.
///
/// Appended at the file tail for the reason `flush_framebuffer_rows` states — and the OFF arm stays
/// a CONSTANT `None`, which is what keeps `./arroyo knoboff beam` and `./arroyo knoboff
/// nvidia-kepler` byte-identical.
#[inline]
pub fn scanout_beam() -> Option<(u32, u32)> {
    #[cfg(all(feature = "nvidia-kepler", feature = "beam"))]
    {
        crate::drivers::gpu::kepler_display::scanout_beam()
    }
    #[cfg(not(all(feature = "nvidia-kepler", feature = "beam")))]
    {
        None
    }
}

/// IOAPIC — the I/O APIC redirection table (Intel 82093AA), and the end of "this function offers no
/// usable MSI capability, and there is no IOAPIC in this kernel to route INTx to".
///
/// DECLARED AT THE FILE TAIL, and that is a byte-identity requirement rather than style: a
/// `pub mod` inserted anywhere above shifts every `panic::Location` line below it, and
/// `./arroyo knoboff ioapic` is this arc's stated invariant.
#[cfg(feature = "ioapic")]
pub mod ioapic;
/// IOAPIC rung 3 — route one PCI function's INTx to `vector`, or answer `false`.
///
/// THE TWO-POLARITY WRAPPER, and it is `scanout_beam`'s shape above for `scanout_beam`'s reason.
/// Its caller is a term of an `if` CONDITION in `drivers/gpu/kepler_vblank.rs`, and a condition
/// term cannot carry a `#[cfg]` of its own. So the OFF arm is a CONSTANT `false`, and the module
/// declaration above stays `#[cfg]`-gated, so a knob-off build does not lex `ioapic.rs` at all.
/// The EHCI caller moved to `ioapic_route_intx_why` below (IOAPIC2, rmbp-ledger B191), because a
/// bare `false` could not tell its refusal line WHY — see that function.
///
/// Appended at the file tail for the reason the two functions above state.
#[inline]
pub fn ioapic_route_intx(bus: u8, dev: u8, func: u8, vector: u8) -> bool {
    ioapic_route_intx_why(bus, dev, func, vector).is_ok()
}

/// IOAPIC2 (rmbp-ledger B191) — the same route as `ioapic_route_intx`, answering `Ok(gsi)` or
/// `Err(reason)` where `reason` is the token the `[ioapic]` refusal line printed (`no-intx-pin`,
/// `no-firmware-line`, `pirq-disabled`, `rcba-disabled`, `dnir-unreadable`, the `route_gsi`
/// refusals, `unmask-…`) — or, knob-off, `no-ioapic-in-kernel`, which is the ONE case in
/// which the sentence flight 12 printed ("there is no IOAPIC in this kernel") is true. A caller
/// composes its own refusal from this value and never from a fixed string: flight 12 printed that
/// sentence in the same millisecond as `[ioapic] route … REFUSED reason=no-firmware-line`, on an
/// image that HAD an I/O APIC (`f12-boot1.log`, 5833 ms).
///
/// Appended at the file tail, after `ioapic_route_intx`, so no line above it moves.
#[inline]
pub fn ioapic_route_intx_why(bus: u8, dev: u8, func: u8, vector: u8) -> Result<u32, &'static str> {
    #[cfg(feature = "ioapic")]
    {
        ioapic::route_pci_function(bus, dev, func, vector)
    }
    #[cfg(not(feature = "ioapic"))]
    {
        let _ = (bus, dev, func, vector);
        Err("no-ioapic-in-kernel")
    }
}

/// LINUXABI — the Linux x86_64 syscall-compat layer (static ELF loader + Linux syscall table). Declared at the FILE TAIL so no
/// `panic::Location` above shifts.
#[cfg(feature = "linuxabi")]
pub mod linuxabi;

/// RTCCLOCK (R75) — the CMOS RTC reader/writer + the boot anchor. FILE-TAIL so no `panic::Location` above shifts.
pub mod rtc;
